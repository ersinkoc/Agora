//! The node's local control socket: protocol commands over a local stream (docs/specs/protocol.md §2, §4).
//!
//! Framing is the protocol envelope (`agora_protocol::Frame`). Requests are `CommandRequest` payloads on stream 1
//! (`KIND_REQUEST`); responses are `CommandResponse` payloads on stream 1 (`KIND_RESPONSE`). A terminal stream is
//! opened by the client sending its `TerminalSubscribe` request on a dynamic stream id (3 or higher) of its
//! choosing; after the response, the node writes that terminal's frames on that stream (`KIND_TERM_*`), starting
//! with a snapshot. Input and resize are ordinary commands (`TerminalInput`, `TerminalResize`). The socket is owner-only,
//! so no further authentication is needed locally, except where the system lets a confined agent connect (Linux, ADR-0082): a node
//! that confines agents there requires the control token (`ControlAuth`, first on a connection) from every client; the hub path
//! adds device auth and approvals.
//!
//! Retried requests (same `idempotency_key`) get the stored response and do not repeat their effect.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_platform::{local_connect, local_listen, LocalStream};
use agora_protocol::frame::{DEFAULT_MAX_PAYLOAD, STREAM_CLOSE, STREAM_COMMANDS};
use agora_protocol::v1::{self, command_request::Command as Cmd, command_response::Result as Res};
use agora_protocol::{Decoder, Error, ErrorCode, Frame};
use agora_vt::Size;
use prost::Message;

use crate::approvals::{SkipAsk, SkipKind, SkipRefusal};
use crate::daemon::EventSink;
use crate::git;
use crate::supervisor::{
    Prepared, StartRequest, Submit, Supervisor, SupervisorError, SupervisorEvent,
};
use crate::terminal::{Output, OutputSubscription, Snapshot};

pub const KIND_REQUEST: u8 = 0;
pub const KIND_RESPONSE: u8 = 1;
/// Terminal stream frames, node to client.
pub const KIND_TERM_DATA: u8 = 0;
pub const KIND_TERM_SNAPSHOT: u8 = 1;
/// Payload: cols u16 LE, rows u16 LE.
pub const KIND_TERM_RESIZE: u8 = 2;
/// Payload: exit code i32 LE (negative signal number when killed by a signal, `i32::MIN` if unknown).
pub const KIND_TERM_EXIT: u8 = 3;
/// ADR-0100: history the window asked for (`TerminalSubscribe.history_lines`), ANSI that puts the newest lines into its scrollback;
/// sent only right after the subscription's response, before its first snapshot, never with a resync.
pub const KIND_TERM_HISTORY: u8 = 4;
/// Chat transcript stream (ADR-0038). Payload: an encoded `ChatSnapshot`, sent first.
pub const KIND_CHAT_SNAPSHOT: u8 = 10;
/// Payload: an encoded `ChatEntry`, one for every line added after the snapshot.
pub const KIND_CHAT_ENTRY: u8 = 11;

const POLL: Duration = Duration::from_millis(100);
const IDEMPOTENCY_CACHE: usize = 256;

/// A project registered on this node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectEntry {
    pub id: String,
    pub name: String,
    pub root: PathBuf,
}

/// Everything a connection handler needs.
pub struct ControlContext {
    pub supervisor: Arc<Mutex<Supervisor>>,
    pub projects: Vec<ProjectEntry>,
    pub worktree_root: PathBuf,
    pub node_id: String,
    pub events: Option<Arc<EventSink>>,
    pub mesh: Option<Arc<crate::mesh_server::MeshServer>>,
    pub approvals: Option<Arc<crate::approvals::NodeApprovals>>,
    /// Transcripts of agents without a terminal (ADR-0038).
    pub chat: Arc<crate::chat::ChatBoard>,
    directories: Mutex<crate::directory::Bindings>,
    /// Where the agent manifests live; read again before agents are listed or started.
    manifests_dir: Option<PathBuf>,
    /// ADR-0057: agents that start agents; decisions on their requests come through `ApprovalResolve`.
    spawn: Option<Arc<crate::spawn::Spawner>>,
    /// Set after an agent starts: the node's Git watcher then checks its folder at once instead of on its next round.
    git_wake: Option<Arc<AtomicBool>>,
    /// ADR-0060: the session ledger, which holds the agents `agent.resume` can bring back. `None`: nothing can be resumed.
    ledger: Option<Arc<crate::ledger::Ledger>>,
    /// ADR-0080: the owner's policy `files.show_secret`; off unless the policy file says `true`.
    show_secret: bool,
    /// ADR-0082: when set, a connection must present it (`ControlAuth`) before any other command is answered.
    control_token: Option<(crate::control_token::ControlToken, PathBuf)>,
    names: AtomicU64,
    seen: Mutex<IdempotencyCache>,
    /// Signalled when an attempt claimed in `seen.running` ends (F1360).
    settled: Condvar,
    /// ADR-0104 O2: set when the node is stopping; from then on no command is run (its connections, local and the hub's, outlive the
    /// accept loop for a moment), so nothing new reaches an adapter the stop is letting go.
    stopping: Option<Arc<AtomicBool>>,
    /// ADR-0104 O2: commands being run now, so a node that stops can let them record what they did first ([`Self::commands_running`]).
    running: AtomicU64,
    /// ADR-0088: the preview forwards. Without [`Self::with_previews`] none of the node's own ports is known beyond the probe.
    pub previews: Arc<crate::preview::Previews>,
}

/// Counts one command as running while it lives ([`ControlContext::admit`]).
pub(crate) struct Running<'a>(&'a AtomicU64);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Default)]
struct IdempotencyCache {
    order: VecDeque<String>,
    responses: HashMap<String, v1::CommandResponse>,
    /// Keys whose first attempt is still running (F1360): a retry on another connection waits for its answer instead of repeating it.
    running: HashSet<String>,
}

/// The right to run the attempt for one idempotency key ([`ControlContext::claim`]); let go when dropped, answered or not.
struct Claim<'a> {
    ctx: &'a ControlContext,
    key: &'a str,
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        let mut c = self.ctx.seen.lock().unwrap_or_else(|e| e.into_inner());
        c.running.remove(self.key);
        drop(c);
        self.ctx.settled.notify_all();
    }
}

impl ControlContext {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        supervisor: Arc<Mutex<Supervisor>>,
        projects: Vec<ProjectEntry>,
        worktree_root: PathBuf,
        node_id: String,
        events: Option<Arc<EventSink>>,
        mesh: Option<Arc<crate::mesh_server::MeshServer>>,
        approvals: Option<Arc<crate::approvals::NodeApprovals>>,
        chat: Arc<crate::chat::ChatBoard>,
    ) -> Self {
        Self {
            supervisor,
            projects,
            directories: Mutex::new(crate::directory::Bindings::load(
                worktree_root.join(crate::directory::BINDINGS_FILE),
            )),
            worktree_root,
            node_id,
            events,
            mesh,
            approvals,
            chat,
            names: AtomicU64::new(0),
            manifests_dir: None,
            spawn: None,
            git_wake: None,
            ledger: None,
            show_secret: false,
            control_token: None,
            stopping: None,
            running: AtomicU64::new(0),
            previews: Arc::new(crate::preview::Previews::new(Vec::new())),
            seen: Mutex::new(IdempotencyCache::default()),
            settled: Condvar::new(),
        }
    }

    /// ADR-0082: requires this token from every connection before any command but `ControlAuth` is answered. [`ControlServer::start`]
    /// writes it to `file` once the socket is bound, and removes the file when the server stops.
    #[must_use]
    pub fn with_control_token(
        mut self,
        token: crate::control_token::ControlToken,
        file: PathBuf,
    ) -> Self {
        self.control_token = Some((token, file));
        self
    }

    /// Wakes the node's Git watcher (`daemon::watch_git`) after an agent starts, so the new folder's changes are counted at once and
    /// not up to a poll later.
    #[must_use]
    pub fn with_git_wake(mut self, wake: Arc<AtomicBool>) -> Self {
        self.git_wake = Some(wake);
        self
    }

    /// ADR-0057: who handles decisions on `agent.start` requests and stopping an agent's helpers.
    #[must_use]
    pub fn with_spawner(mut self, spawn: Arc<crate::spawn::Spawner>) -> Self {
        self.spawn = Some(spawn);
        self
    }

    /// ADR-0060: the session ledger `agent.resume` reads.
    #[must_use]
    pub fn with_ledger(mut self, ledger: Arc<crate::ledger::Ledger>) -> Self {
        self.ledger = Some(ledger);
        self
    }

    /// ADR-0088: the node's preview forwards (the daemon makes them with the places its own ports are written).
    #[must_use]
    pub fn with_previews(mut self, previews: Arc<crate::preview::Previews>) -> Self {
        self.previews = previews;
        self
    }

    /// ADR-0080: secret files are shown (the owner's policy `files.show_secret = true`). Set at start from the policy file only.
    #[must_use]
    pub fn with_show_secret(mut self, shown: bool) -> Self {
        self.show_secret = shown;
        self
    }

    /// ADR-0104 O2: how many commands are being run now (one that began before the node's stop flag was set runs to its end).
    pub fn commands_running(&self) -> u64 {
        self.running.load(Ordering::Acquire)
    }

    /// ADR-0104 O2: lets one piece of work in (a command, or an agent the node resumes by itself, #1119 item 3): counted as running
    /// while the result lives, so a stop that waits for the running commands never misses one that began; `None` once the node is
    /// stopping (counted before the flag is read).
    pub(crate) fn admit(&self) -> Option<Running<'_>> {
        self.running.fetch_add(1, Ordering::AcqRel);
        let running = Running(&self.running);
        let stopping = self
            .stopping
            .as_ref()
            .is_some_and(|s| s.load(Ordering::Acquire));
        (!stopping).then_some(running)
    }

    /// ADR-0104 O2: the node's stop flag; once it is set every command is refused with `node.offline`.
    #[must_use]
    pub fn with_stopping(mut self, stopping: Arc<AtomicBool>) -> Self {
        self.stopping = Some(stopping);
        self
    }

    fn wake_git(&self) {
        if let Some(wake) = &self.git_wake {
            wake.store(true, Ordering::Release);
        }
    }

    /// Makes the node read its manifest folder again before it lists or starts agents.
    #[must_use]
    pub fn with_manifests_dir(mut self, dir: PathBuf) -> Self {
        self.manifests_dir = Some(dir);
        self
    }

    /// Registers manifests added or changed since the node started (a kind whose file was deleted stays until restart). A file
    /// that does not parse is skipped; `agora doctor` names it.
    fn reload_manifests(&self) {
        let Some(dir) = &self.manifests_dir else {
            return;
        };
        let (found, _) = crate::daemon::load_manifests(dir);
        let mut sup = self.sup();
        for l in found {
            sup.register_loaded(l);
        }
    }

    fn sup(&self) -> MutexGuard<'_, Supervisor> {
        self.supervisor.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The stored answer for `key`, or the claim to run its attempt. An attempt with the same key that is still running (a retry that
    /// came on another connection before the first answer) is waited for, so its effect is not repeated (F1360).
    fn claim<'a>(&'a self, key: &'a str) -> Result<Claim<'a>, Box<v1::CommandResponse>> {
        let mut c = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(prev) = c.responses.get(key) {
                return Err(Box::new(prev.clone()));
            }
            if c.running.insert(key.to_string()) {
                return Ok(Claim { ctx: self, key });
            }
            c = self.settled.wait(c).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn remember(&self, key: &str, resp: &v1::CommandResponse) {
        let mut c = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if c.responses.insert(key.to_string(), resp.clone()).is_none() {
            c.order.push_back(key.to_string());
            while c.order.len() > IDEMPOTENCY_CACHE {
                if let Some(old) = c.order.pop_front() {
                    c.responses.remove(&old);
                }
            }
        }
    }
}

pub fn terminal_id_of(agent: &AgentId) -> String {
    format!("t-{}", agent.as_str())
}

pub(crate) fn agent_of_terminal(terminal_id: &str) -> Option<AgentId> {
    terminal_id.strip_prefix("t-").map(AgentId::new)
}

/// ADR-0090: the answer to `AgentPrompt` for an adapter agent: whether the prompt was sent or queued, and how many wait.
fn prompt_result(queued: bool, queue_len: usize) -> v1::CommandOk {
    v1::CommandOk {
        result: Some(v1::command_ok::Result::AgentPrompt(v1::AgentPromptResult {
            queued,
            queue_len: u32::try_from(queue_len).unwrap_or(u32::MAX),
        })),
    }
}

/// ADR-0090: a prompt for an adapter agent, through its adapter: sent now, or queued behind the turn that runs (at most 8, shown as
/// queued until it is sent). Takes the supervisor's lock and lets it go before the adapter's answer is waited for. `(queued,
/// queue_len)`; `queue_len` is 0 when it was sent. `on_queued` gets the queued prompt's tag while the lock is held, so nothing can
/// take the prompt out of the queue before the caller knows its tag.
fn submit_to_adapter(
    ctx: &ControlContext,
    sup: MutexGuard<'_, Supervisor>,
    id: &AgentId,
    text: &str,
    on_queued: impl FnOnce(u64),
) -> Result<(bool, usize), Error> {
    submit_to_adapter_inner(ctx, sup, id, text, on_queued).1
}

fn submit_to_adapter_inner(
    ctx: &ControlContext,
    mut sup: MutexGuard<'_, Supervisor>,
    id: &AgentId,
    text: &str,
    on_queued: impl FnOnce(u64),
) -> (bool, Result<(bool, usize), Error>) {
    let now = crate::daemon::now_ms();
    let submitted = sup
        .adapter_submit(id, text, |_| {
            let tag = ctx.chat.push_queued(id, text.to_string(), now);
            on_queued(tag);
            tag
        })
        .map_err(sup_err);
    drop(sup);
    let submitted = match submitted {
        Ok(s) => s,
        Err(e) => return (false, Err(e)),
    };
    match submitted {
        Submit::Queued { queue_len } => (true, Ok((true, queue_len))),
        Submit::Send(call) => {
            // The user's entry is in the conversation BEFORE the agent can answer, so a fast agent's first chunk never comes ahead
            // of the prompt it answers. A prompt that did not go out is taken back.
            let generation = call.generation();
            let entry = ctx.chat.push_user(id, text.to_string(), now);
            match call.run() {
                Ok(()) => (true, Ok((false, 0))),
                Err(e) => {
                    // ADR-0110 decision 6: a prompt the adapter did not answer in time may be held by it: it stays, marked as not
                    // confirmed. Any other failure takes it back.
                    let delivered = if let crate::supervisor::SupervisorError::NoAnswer {
                        kind,
                        waited_ms,
                        given: true,
                        ..
                    } = &e
                    {
                        ctx.chat
                            .unconfirmed(id, entry, kind, *waited_ms, crate::daemon::now_ms());
                        true
                    } else {
                        ctx.chat.retract(id, entry);
                        false
                    };
                    ctx.sup().adapter_send_failed(id, generation);
                    (delivered, Err(sup_err(e)))
                }
            }
        }
    }
}

/// ADR-0095 decisions 3 to 5: give open task `d.task_id` of `d.project_id` to agent `d.agent_id` of this node. The task is claimed
/// for the agent where the project's board is ([`MeshServer::dispatch_claim`]); the prompt built from it is not typed over a running
/// turn (a structured agent queues it; a terminal agent in a turn gets it held, one at most, until it is between turns, and every
/// terminal agent gets it as a bracketed paste); a prompt that does not reach the agent gives a task on the node's own broker back;
/// and `TaskDispatched` records it. Not an approval: nothing about the agent's permissions changes.
///
/// [`MeshServer::dispatch_claim`]: crate::mesh_server::MeshServer::dispatch_claim
fn task_dispatch(ctx: &ControlContext, d: &v1::TaskDispatch) -> Result<v1::CommandOk, Error> {
    use crate::task_dispatch::{Given, Held, Slot};
    let unknown = || Error::new(ErrorCode::MeshRecipientUnknown).with("to", d.agent_id.as_str());
    let gone = || Error::new(ErrorCode::AgentNotFound).with("agent_id", d.agent_id.as_str());
    let Some(mesh) = &ctx.mesh else {
        return Err(unknown());
    };
    let id = AgentId::new(d.agent_id.clone());
    // ADR-0115: the command may name the project in another case of a GitHub, GitLab, Bitbucket or Codeberg path than the agent's own
    // id (an agent that started before this node folded it, or a window that was shown the folded id): the same project. From here
    // on the agent's own id is used, which is the one the node's broker and board calls know it by.
    let (terminal, skips, paste, project, run) = {
        let sup = ctx.sup();
        let view = sup
            .list()
            .into_iter()
            .find(|v| {
                v.id == id && v.running && agora_core::same_project(&v.project, &d.project_id)
            })
            .ok_or_else(unknown)?;
        let paste = sup
            .terminal(&id)
            .map(crate::terminal::TerminalHandle::bracketed_paste);
        (
            view.terminal,
            sup.skips_permissions_now(&id),
            paste,
            view.project.to_string(),
            view.run_id,
        )
    };
    let dispatches = mesh.dispatches();
    // A terminal agent: its program must take a paste (its lines then arrive together, never as several submits), and its one slot is
    // reserved before anything is claimed.
    let token = if terminal {
        match paste {
            None => return Err(gone()),
            Some(false) => return Err(capability_missing("terminal.bracketed_paste")),
            Some(true) => Some(dispatches.reserve(&id, Instant::now())?),
        }
    } else {
        None
    };
    // ADR-0130 Amendment B: the hub's reference goes into the shared board's claim with the agent's run, and nowhere else.
    let dispatch = (!d.dispatch_ref.is_empty())
        .then_some(run)
        .flatten()
        .map(|run| (d.dispatch_ref.as_slice(), run));
    let claim = match mesh.dispatch_claim(&project, &id, &d.task_id, dispatch) {
        Ok(c) => c,
        Err(e) => {
            if let Some(t) = token {
                dispatches.cancel(&id, t);
            }
            return Err(e);
        }
    };
    let given = Given {
        agent: id.clone(),
        task_id: d.task_id.clone(),
        shared: claim.shared,
    };
    let (delivered, sent) = if let Some(token) = token {
        // Decided now, after the claim (which may have waited for the hub), from its live screen read now (never the paced
        // detection's last result): a turn that began meanwhile, or a screen no rule names, gets the prompt held, not pasted over it.
        let fresh = ctx.sup().terminal_readiness(&id);
        let slot = match fresh {
            Some((state, detects)) => dispatches.decide(&id, token, state, detects, Instant::now()),
            None => {
                dispatches.cancel(&id, token);
                None
            }
        };
        (
            false,
            match slot {
                // The reservation went with the agent (it stopped meanwhile).
                None => Err(gone()),
                Some(Slot::PasteNow) => {
                    // The program may have turned bracketed paste off since it was checked: then it is refused as before the claim.
                    let control = ctx
                        .sup()
                        .terminal(&id)
                        .map(|h| (h.bracketed_paste(), h.input_handle().ok()));
                    match control {
                        Some((true, Some(c))) => {
                            crate::task_dispatch::paste_prompt(&c, &claim.prompt)
                                .map(|()| (false, 0))
                                .map_err(|_| gone())
                        }
                        Some((false, _)) => Err(capability_missing("terminal.bracketed_paste")),
                        _ => Err(gone()),
                    }
                }
                Some(Slot::Hold) => {
                    let held = Held {
                        prompt: claim.prompt.clone(),
                        given: given.clone(),
                    };
                    if dispatches.fill(token, held) {
                        Ok((true, crate::task_dispatch::MAX_HELD))
                    } else {
                        Err(gone())
                    }
                }
            },
        )
    } else {
        submit_to_adapter_inner(ctx, ctx.sup(), &id, &claim.prompt, |tag| {
            dispatches.queued(tag, given.clone());
        })
    };
    let prompt_sha256 = crate::task_dispatch::prompt_sha256(&claim.prompt);
    let record = |queued: bool| {
        if let Some(ev) = &ctx.events {
            ev.record_bodies(vec![v1::event::Body::TaskDispatched(v1::TaskDispatched {
                project_id: project.clone(),
                task_id: d.task_id.clone(),
                agent_id: d.agent_id.clone(),
                by_user: d.by_user.clone(),
                prompt_sha256: prompt_sha256.clone(),
                queued,
                agent_skips_permissions: skips,
            })]);
        }
    };
    let (queued, queue_len) = match sent {
        Ok(v) => v,
        Err(e) => {
            // Audit F369: a prompt the adapter took before its answer timed out keeps the task with that agent (it is likely working on
            // it; giving it back would invite a second agent to the same work, and the claim still ends with that run). It is recorded
            // as dispatched, so the record matches the board; the error says only that no answer came in time.
            if delivered {
                record(false);
            } else {
                mesh.give_back(&given);
            }
            return Err(e);
        }
    };
    record(queued);
    Ok(v1::CommandOk {
        result: Some(v1::command_ok::Result::TaskDispatch(
            v1::TaskDispatchResult {
                queued,
                queue_len: u32::try_from(queue_len).unwrap_or(u32::MAX),
                prompt_sha256,
            },
        )),
    })
}

fn ok_empty() -> v1::CommandOk {
    v1::CommandOk {
        result: Some(v1::command_ok::Result::Empty(v1::Empty {})),
    }
}

/// ADR-0090 Amendment A: what a switch of a running agent's mode or config option came to. A call is made (outside the supervisor's lock)
/// and settles the option: a card still waiting for another value of it is withdrawn. `settles` names the option and its twin (F1322: a
/// mode and the config option of category `mode` an agent gives as its mode are one setting). A choice that skips permissions under a
/// policy that allows it is not applied and not refused: the node raises the owner's approval and answers `agent.approval_needed`.
fn switch(
    ctx: &ControlContext,
    agent: &AgentId,
    settles: &[(SkipKind, String)],
    prepared: Result<Prepared, SupervisorError>,
) -> Result<v1::CommandOk, Error> {
    match prepared.map_err(sup_err)? {
        Prepared::Call(call) => {
            call.run().map_err(sup_err)?;
            if let Some(approvals) = &ctx.approvals {
                for (kind, option) in settles {
                    for id in approvals.withdraw_skips(agent, Some((*kind, option))) {
                        if let Some(ev) = &ctx.events {
                            ev.approval_resolved(&id, false, "");
                        }
                    }
                }
            }
            Ok(ok_empty())
        }
        Prepared::Ask(ask) => Err(raise_skip(ctx, ask)),
    }
}

/// Raises the approval for `ask` (or finds the one already waiting) and returns the error that tells the window to show it.
fn raise_skip(ctx: &ControlContext, mut ask: SkipAsk) -> Error {
    // #1147 (audit of #1157): the agent's names for the option and the value, as its card (and the signature over it) shows them,
    // with the node's secret values replaced; the ids the decision applies are kept.
    ask.option_name = ctx.chat.redact_text(&ask.option_name);
    ask.value_name = ctx.chat.redact_text(&ask.value_name);
    let Some(approvals) = &ctx.approvals else {
        // A node without an approvals queue cannot ask anyone: the switch stays refused, as it was before the approval existed.
        let option = match ask.kind {
            SkipKind::Mode => ask.value.clone(),
            SkipKind::Config => ask.option_id.clone(),
        };
        return SupervisorError::OptionUnconfirmed(ask.agent_kind.clone(), option).to_protocol();
    };
    let unsignable_id = match ask.kind {
        SkipKind::Mode => "mode".to_string(),
        SkipKind::Config => crate::approvals::card_text(&ask.option_id, 64),
    };
    let per_agent = |what: usize| {
        Error::new(ErrorCode::NodeResourceLimit)
            .with("resource", "skip_approvals_agent")
            .with("limit", i64::try_from(what).unwrap_or(i64::MAX))
    };
    let limit = |what: usize| {
        Error::new(ErrorCode::NodeResourceLimit)
            .with("resource", "skip_approvals")
            .with("limit", i64::try_from(what).unwrap_or(i64::MAX))
    };
    match approvals.request_skip(&ctx.node_id, ask, crate::daemon::now_ms()) {
        Ok(raised) => {
            if let Some(ev) = &ctx.events {
                for id in &raised.superseded {
                    ev.approval_resolved(id, false, "");
                }
                if raised.fresh {
                    ev.approval_requested(&raised.pending);
                }
            }
            Error::new(ErrorCode::AgentApprovalNeeded)
                .with("approval_id", raised.pending.id.as_str())
        }
        Err(SkipRefusal::TooManyWaiting) => limit(crate::approvals::MAX_SKIP_PENDING),
        Err(SkipRefusal::TooOften) => limit(crate::approvals::MAX_SKIP_PER_WINDOW),
        Err(SkipRefusal::AgentTooMany) => per_agent(crate::approvals::MAX_SKIP_PER_AGENT),
        Err(SkipRefusal::AgentTooOften) => per_agent(crate::approvals::MAX_SKIP_PER_AGENT_WINDOW),
        // An id or a value the card could not show as it is signed: nothing is raised, and the agent is told it has no such setting.
        Err(SkipRefusal::Unsignable) => {
            Error::new(ErrorCode::AgentOptionUnknown).with("id", unsignable_id.as_str())
        }
        Err(SkipRefusal::NoId) => {
            Error::new(ErrorCode::Internal).with("incident_id", "approval-id")
        }
    }
}

/// The verified decision on a skip request: only `approved` applies anything, and only what the node rendered (`resolution.skip`).
fn decide_skip(
    ctx: &ControlContext,
    r: &v1::ApprovalResolve,
    resolution: &crate::approvals::Resolution,
) -> Result<v1::CommandOk, Error> {
    let approved = resolution.verdict == crate::approvals::Verdict::Approved;
    let announce = |approved: bool, signer: &str| {
        if let Some(ev) = &ctx.events {
            ev.approval_resolved(&r.approval_id, approved, signer);
        }
    };
    let Some(ask) = &resolution.skip else {
        announce(false, "");
        return Err(invalid("approval_id"));
    };
    if approved {
        let call = ctx.sup().prepare_skip_apply(ask);
        if let Err(e) = call.and_then(crate::supervisor::AdapterCall::run) {
            // The decision was verified but the agent is no longer what the card named: nothing was applied, and the card is over.
            announce(false, "");
            return Err(sup_err(e));
        }
    }
    announce(approved, &r.signer_device_id);
    Ok(ok_empty())
}

/// ADR-0088: opens a forward. This socket is the owner's, so it needs no signature; an open the hub routed here was verified on the
/// way in (`uplink_client::run_local_on`, `Grants::preview_action`), and the device that signed it is the forward's creator.
fn preview_open(ctx: &ControlContext, o: &v1::PreviewOpen) -> Result<v1::CommandOk, Error> {
    let creator = o
        .authorization
        .as_ref()
        .map(|a| a.device_id.as_str())
        .filter(|d| !d.is_empty())
        .unwrap_or("owner");
    let (forward, changed) =
        ctx.previews
            .open(o.port, o.expires_seconds, creator, crate::daemon::now_ms())?;
    preview_changed(ctx, changed);
    Ok(v1::CommandOk {
        result: Some(v1::command_ok::Result::PreviewOpen(v1::PreviewOpenResult {
            forward: Some(forward),
        })),
    })
}

/// What runs once an answer is written (ADR-0088: a relayed connection starts, or is ended over its budget, after its answer).
type AfterAnswer = Box<dyn FnOnce()>;

/// ADR-0088: accepts one relayed connection to `c.forward_id` on `stream_id`: the forward must be open and its port still allowed,
/// and something must answer on it. The answer, and what to do once it is written (start the relay, or, over the connection caps, end
/// the stream at once with `BUDGET`: the answer is still `ok`, the maintainer's choice of 2026-11-27). The stream's inbox is
/// registered here, before the answer goes out, so a frame the client sends right after the answer is kept.
fn preview_connect(
    ctx: &ControlContext,
    c: &v1::PreviewConnect,
    stream_id: u32,
    writer: &SharedWriter,
    alive: &Arc<AtomicBool>,
    stop: &Arc<AtomicBool>,
    previews: &mut HashMap<u32, Arc<crate::preview_relay::Inbox>>,
) -> Result<(v1::CommandOk, AfterAnswer), Error> {
    let Some(_running) = ctx.admit() else {
        return Err(Error::new(ErrorCode::NodeOffline).with("node_id", ctx.node_id.as_str()));
    };
    let (lease, changed) = ctx.previews.connect(&c.forward_id, crate::daemon::now_ms());
    preview_changed(ctx, changed);
    let lease = lease?;
    let ok = v1::CommandOk {
        result: Some(v1::command_ok::Result::PreviewConnect(
            crate::preview_relay::connect_result(&lease.budgets),
        )),
    };
    let inbox = Arc::new(crate::preview_relay::Inbox::new(&lease.budgets));
    let out: crate::preview_relay::Send = {
        let w = Arc::clone(writer);
        Arc::new(move |kind, payload| send(&w, stream_id, kind, payload))
    };
    if lease.over_budget {
        return Ok((
            ok,
            Box::new(move || {
                crate::preview_relay::refuse_over_budget(&inbox, &out);
                drop(lease);
            }),
        ));
    }
    let Some(tcp) = crate::preview_relay::dial(lease.port) else {
        return Err(Error::new(ErrorCode::PreviewPortRefused)
            .with("port", i64::from(lease.port))
            .with("reason", "not_loopback"));
    };
    previews.insert(stream_id, Arc::clone(&inbox));
    let (alive, stop) = (Arc::clone(alive), Arc::clone(stop));
    Ok((
        ok,
        Box::new(move || {
            if crate::preview_relay::start(lease, tcp, Arc::clone(&inbox), out, alive, stop)
                .is_err()
            {
                inbox.gone();
            }
        }),
    ))
}

/// Records `PreviewChanged` for every forward that opened or ended (the port, never the content).
pub(crate) fn preview_changed(ctx: &ControlContext, changed: crate::preview::Changed) {
    if let Some(events) = &ctx.events {
        for f in changed {
            events.preview_changed(f);
        }
    }
}

fn capability_missing(what: &str) -> Error {
    Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", what)
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

fn resolve_project<'a>(ctx: &'a ControlContext, wanted: &str) -> Result<&'a ProjectEntry, Error> {
    resolve_in(&ctx.projects, wanted)
}

fn resolve_in<'a>(projects: &'a [ProjectEntry], wanted: &str) -> Result<&'a ProjectEntry, Error> {
    if wanted.is_empty() {
        return match projects {
            [only] => Ok(only),
            _ => Err(invalid("project_id")),
        };
    }
    // An id always wins over a name, and a name that two projects share is refused instead of
    // guessed: the hub checks a member's grants against this exact string.
    if let Some(p) = projects.iter().find(|p| p.id == wanted) {
        return Ok(p);
    }
    // ADR-0115: an id in an older spelling (a repository on a case-insensitive host, before this node folded it) names the same
    // project. Two ids never fold to one here: this node folds every id it makes.
    if let Some(p) = projects
        .iter()
        .find(|p| agora_core::same_project(&p.id, wanted))
    {
        return Ok(p);
    }
    let mut named = projects.iter().filter(|p| p.name == wanted);
    match (named.next(), named.next()) {
        (Some(p), None) => Ok(p),
        (Some(_), Some(_)) => Err(invalid("project_id")),
        _ => Err(Error::new(ErrorCode::ProjectNotFound).with("project_id", wanted)),
    }
}

/// ADR-0059: the launch options an agent was started with, as its events carry them.
fn launch_of(v: &crate::supervisor::AgentView) -> crate::launch_options::LaunchChoice {
    crate::launch_options::LaunchChoice {
        ids: v.launch_options.clone(),
        args: Vec::new(),
        skips_permissions: v.skips_permissions,
        settings: v.launch_settings.clone(),
    }
}

fn sup_err(e: SupervisorError) -> Error {
    e.to_protocol()
}

/// ADR-0110 decision 6: the longest a decision's adapter call is followed after the node's wait ran out, so a late answer can still
/// settle the card (a request that expires sooner bounds it).
const LATE_ANSWER_MAX: Duration = Duration::from_secs(30 * 60);

/// What a verified decision the adapter took is recorded as: in the conversation and, for the hub, `ApprovalResolved` (or an always
/// answer the agent now holds). Made at once after the answer, or by the adapter's late answer (ADR-0110 decision 6).
#[derive(Clone)]
struct Settle {
    chat: Arc<crate::chat::ChatBoard>,
    events: Option<Arc<EventSink>>,
    supervisor: Arc<Mutex<Supervisor>>,
    agent: AgentId,
    approval_id: String,
    action: String,
    signer: String,
    approved: bool,
    always: bool,
    run: Option<u64>,
}

impl Settle {
    /// The request ended and no answer reached the agent: the entry shows it cancelled, and the hub is told as for a cancelled turn
    /// (unsigned, not approved), or it would keep showing an approval the node no longer holds.
    fn cancelled(&self) {
        self.chat.set_permission(
            &self.agent,
            &self.approval_id,
            v1::PermissionOutcome::Cancelled,
            crate::daemon::now_ms(),
        );
        if let Some(ev) = &self.events {
            ev.approval_resolved(&self.approval_id, false, "");
        }
    }

    fn settled(&self) {
        // ADR-0090: the entry in the conversation shows the verified decision, never anything the agent said.
        self.chat.set_permission_as(
            &self.agent,
            &self.approval_id,
            if self.approved {
                v1::PermissionOutcome::Approved
            } else {
                v1::PermissionOutcome::Denied
            },
            self.always,
            crate::daemon::now_ms(),
        );
        if let Some(ev) = &self.events {
            if self.always {
                // ADR-0101: only an always answer the adapter delivered is recorded as one the agent holds, and only for the run it
                // was delivered to. Checked and recorded under the supervisor's lock (Codex review of PR #1007): a restart, resume,
                // exit or stop (which begin another run and clear the agent's records with their own events) is ordered either
                // before the check, which then fails, or after the record. A late answer of a former process is audited as given
                // (`ApprovalResolved` with ALWAYS) but never marks its replacement.
                record_always_answer(
                    &self.supervisor.lock().unwrap_or_else(|e| e.into_inner()),
                    ev,
                    &self.agent,
                    self.run,
                    &self.approval_id,
                    &self.action,
                    &self.signer,
                );
            } else {
                ev.approval_resolved(&self.approval_id, self.approved, &self.signer);
            }
        }
    }
}

/// ADR-0101 (Codex review of PR #1007): records an always answer the adapter delivered to the run `run` of `agent`'s process. The
/// caller holds the supervisor's lock (`sup`) for the check and the record together, so a replacement of the process is ordered
/// before the check (which then fails) or after the record. The audit record (`ApprovalResolved`, ALWAYS) is always written; the
/// agent's `AgentAlwaysAllowed` only while that run is still the agent's process. Returns whether it was.
pub(crate) fn record_always_answer(
    sup: &Supervisor,
    events: &crate::daemon::EventSink,
    agent: &AgentId,
    run: Option<u64>,
    approval_id: &str,
    action: &str,
    signer_device_id: &str,
) -> bool {
    let held = run.is_some_and(|run| sup.runs(agent, run));
    events.approval_resolved_always(held.then_some(agent), approval_id, action, signer_device_id);
    held
}

/// Run one command. Terminal subscription is handled by the connection (it needs the stream).
fn execute(ctx: &ControlContext, cmd: &Cmd) -> Result<v1::CommandOk, Error> {
    use v1::command_ok::Result as Ok_;
    // ADR-0104 O2: a node that is stopping runs nothing more; it is going offline.
    let Some(_running) = ctx.admit() else {
        return Err(Error::new(ErrorCode::NodeOffline).with("node_id", ctx.node_id.as_str()));
    };
    if matches!(
        cmd,
        Cmd::AgentKinds(_) | Cmd::AgentStart(_) | Cmd::AgentLaunch(_) | Cmd::AgentResume(_)
    ) {
        ctx.reload_manifests();
    }
    match cmd {
        Cmd::ProjectList(_) => Ok(v1::CommandOk {
            result: Some(Ok_::ProjectList(v1::ProjectListResult {
                projects: ctx
                    .projects
                    .iter()
                    .map(|p| v1::ProjectSummary {
                        project_id: p.id.clone(),
                        name: p.name.clone(),
                    })
                    .collect(),
            })),
        }),
        Cmd::TaskDispatch(d) => task_dispatch(ctx, d),
        // A mesh message another node's agent sent, routed here by the hub with `origin` set by the hub (ADR-0031).
        Cmd::MeshPost(p) => {
            if p.origin.is_empty() {
                return Err(invalid("origin"));
            }
            let Some(mesh) = &ctx.mesh else {
                return Err(Error::new(ErrorCode::MeshRecipientUnknown).with("to", p.to.as_str()));
            };
            mesh.deliver_remote_linked(
                &p.origin,
                &p.from_agent,
                &AgentId::new(&p.to),
                &p.body,
                &p.refs,
                &agora_mesh::broker::PostLink {
                    message_id: &p.message_id,
                    reply_to: &p.reply_to,
                    reply_to_node: &p.reply_to_node,
                },
                &ctx.node_id,
            )?;
            Ok(v1::CommandOk {
                result: Some(Ok_::Empty(v1::Empty {})),
            })
        }
        // ADR-0039 amendment B: only the hub asks for this, and the uplink answers it where the hub's commands enter; from the
        // local socket it would hand this node's board work to nobody.
        Cmd::BoardJoin(_) => Err(capability_missing("board.join.local")),
        // ADR-0109: only the hub delivers a durable handoff; the uplink takes it where the hub's commands enter, once negotiated
        // and under the node's grant policy. A local client cannot add an entry to an agent's durable inbox.
        Cmd::DeliverTaskAcceptanceNotice(_) => Err(capability_missing(
            agora_protocol::handshake::TASK_ACCEPTANCE_NOTICE_V1,
        )),
        Cmd::DeliverTaskHandoff(_) => Err(capability_missing(
            agora_protocol::handshake::TASK_HANDOFF_V1,
        )),
        // Grants are made and judged where the hub's commands enter the node; the local socket has no use for them
        // (the person at this machine is not routed through the hub, ADR-0041).
        Cmd::GrantCreate(_) | Cmd::GrantList(_) | Cmd::GrantRevoke(_) => {
            Err(Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", "grants.local"))
        }
        Cmd::AgentKinds(_) => {
            let kinds = ctx
                .sup()
                .kinds()
                .into_iter()
                .map(|k| v1::AgentKind {
                    provider: k.provider,
                    kind: k.kind,
                    display_name: k.display_name,
                    level: match k.level {
                        agora_core::IntegrationLevel::L0Generic => v1::IntegrationLevel::L0Generic,
                        agora_core::IntegrationLevel::L1Manifest => {
                            v1::IntegrationLevel::L1Manifest
                        }
                        agora_core::IntegrationLevel::L2Acp => v1::IntegrationLevel::L2Acp,
                        agora_core::IntegrationLevel::L3Adapter => v1::IntegrationLevel::L3Adapter,
                    } as i32,
                    installed: k.installed,
                    // ADR-0069: a bare file name, never a path (a manifest may name its program by path).
                    program: std::path::Path::new(&k.program)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    settings: k
                        .settings
                        .iter()
                        .map(|st| v1::LaunchSettingSpec {
                            id: st.id.clone(),
                            label: st.label.clone(),
                            values: st.values.clone(),
                            default_value: st.default.clone().unwrap_or_default(),
                        })
                        .collect(),
                    launch_options: k
                        .launch_options
                        .iter()
                        .map(|o| v1::LaunchOption {
                            id: o.id.clone(),
                            label: o.label.clone(),
                            skips_permissions: o.skips_permissions,
                        })
                        .collect(),
                })
                .collect();
            Ok(v1::CommandOk {
                result: Some(Ok_::AgentKinds(v1::AgentKindsResult { kinds })),
            })
        }
        Cmd::AgentList(l) => {
            // Only this node's agents: a node answers for itself (the hub merges across nodes).
            if !l.node_id.is_empty() && l.node_id != ctx.node_id {
                return Err(Error::new(ErrorCode::NodeOffline).with("node_id", l.node_id.as_str()));
            }
            // #1120: the agents an earlier process of this node ran that ended and are still kept (ADR-0060), read before the
            // supervisor's lock is taken (never both at once). Listed as that process listed them: stopped, in their folder.
            let kept = ctx
                .ledger
                .as_ref()
                .map(|l| l.ended(crate::daemon::now_ms()))
                .unwrap_or_default();
            // ADR-0107: the agents it found interrupted and still offers (oldest id first), read before the lock as well.
            let found = ctx
                .ledger
                .as_ref()
                .map(|l| l.interrupted())
                .unwrap_or_default();
            // One lock for the whole answer (the mutex is not reentrant).
            let sup = ctx.sup();
            let views = sup.list();
            // An id the supervisor holds (one being resumed or started again) is listed from the supervisor only. Whether Resume is
            // offered is decided here, under the lock, as the node's announcement decides it.
            let interrupted: Vec<(crate::ledger::Entry, bool)> = found
                .into_iter()
                .filter(|e| !views.iter().any(|v| v.id.as_str() == e.agent_id))
                .map(|e| {
                    let resumable = sup.offers_resume(&e);
                    (e, resumable)
                })
                .collect();
            let earlier: Vec<v1::AgentSummary> = kept
                .into_iter()
                .filter(|e| !views.iter().any(|v| v.id.as_str() == e.agent_id))
                .map(|e| v1::AgentSummary {
                    state: crate::ledger::proto_state(&e.last_state) as i32,
                    agent_id: e.agent_id,
                    kind: e.kind,
                    worktree_id: e.folder,
                    terminal_id: String::new(),
                    running: false,
                    restarts: 0,
                })
                .collect();
            let mut agents: Vec<v1::AgentSummary> = earlier
                .into_iter()
                .chain(views.into_iter().map(|v| {
                    let has_terminal = sup.terminal(&v.id).is_some();
                    v1::AgentSummary {
                        agent_id: v.id.as_str().to_string(),
                        kind: v.kind,
                        state: match v.state {
                            agora_core::AgentState::Working => v1::AgentState::Working,
                            agora_core::AgentState::Blocked => v1::AgentState::Blocked,
                            agora_core::AgentState::Idle => v1::AgentState::Idle,
                            agora_core::AgentState::Done => v1::AgentState::Done,
                            agora_core::AgentState::Unknown => v1::AgentState::Unspecified,
                        } as i32,
                        worktree_id: v.worktree.to_string_lossy().into_owned(),
                        terminal_id: if has_terminal {
                            terminal_id_of(&v.id)
                        } else {
                            String::new()
                        },
                        running: v.running,
                        restarts: v.restarts,
                    }
                }))
                .collect();
            // One list in id order (`agent-2` before `agent-10`), whether a row comes from the ledger or the supervisor (#1122 review).
            agents.sort_by_key(|a| {
                (
                    crate::ledger::id_number(&a.agent_id).unwrap_or(u64::MAX),
                    a.agent_id.clone(),
                )
            });
            drop(sup);
            // Each row is the `AgentInterrupted` the node announces for it (the same builder), built after the lock is released: whether
            // its process still runs is a look at the system.
            let interrupted = interrupted
                .iter()
                .map(|(e, resumable)| e.interrupted_event(*resumable))
                .collect();
            Ok(v1::CommandOk {
                result: Some(Ok_::AgentList(v1::AgentListResult {
                    agents,
                    interrupted,
                })),
            })
        }
        Cmd::WorkspaceQuery(q) => {
            let path = q
                .workspace_id
                .strip_prefix("directory:")
                .ok_or_else(|| invalid("workspace_id"))?
                .to_string();
            let cmd = match q.operation.as_str() {
                "list" => Cmd::FilesList(v1::FilesList {
                    worktree_id: path,
                    path: q.path.clone(),
                }),
                "read" => Cmd::FilesRead(v1::FilesRead {
                    worktree_id: path,
                    path: q.path.clone(),
                }),
                "diff" => Cmd::GitDiff(v1::GitDiff {
                    worktree_id: path,
                    path: if q.path.is_empty() {
                        ".".into()
                    } else {
                        q.path.clone()
                    },
                }),
                "status" => Cmd::GitStatus(v1::GitStatus { worktree_id: path }),
                "history" => Cmd::GitLog(v1::GitLog {
                    worktree_id: path,
                    limit: q.limit,
                }),
                _ => return Err(invalid("workspace.operation")),
            };
            execute(ctx, &cmd)
        }
        Cmd::DirectoryInspect(d) => {
            let registered = ctx
                .projects
                .iter()
                .any(|p| p.id == d.path || p.name == d.path);
            let path =
                if registered || (!Path::new(&d.path).is_dir() && !d.path.contains(['/', '\\'])) {
                    resolve_project(ctx, &d.path)?
                        .root
                        .to_string_lossy()
                        .into_owned()
                } else {
                    d.path.clone()
                };
            let (mut info, _) =
                crate::directory::inspect(&path, &ctx.node_id, d.create_project_id)?;
            info.previous_project_id = ctx
                .directories
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .previous(&info);
            Ok(v1::CommandOk {
                result: Some(Ok_::DirectoryInfo(info)),
            })
        }
        Cmd::DirectoryList(d) => {
            // The same folders a launch refuses stay out of the listing (ADR-0053); `node_home` is the folder the worktrees are in.
            // The scope is compared with the listed folder by prefix in `std::fs::canonicalize`'s spelling: when it cannot be
            // canonicalized the listing is refused rather than compared with a raw path that would never match (fail closed).
            let canon = |p: &Path| std::fs::canonicalize(p).map_err(|_| invalid("directory.path"));
            let worktrees = canon(&ctx.worktree_root)?;
            let node_home = worktrees
                .parent()
                .map_or_else(|| worktrees.clone(), Path::to_path_buf);
            let home = match crate::usage_files::home_dir() {
                Some(h) => Some(canon(&h)?),
                None => None,
            };
            let scope = crate::directory::ListScope {
                home: home.as_deref(),
                node_home: &node_home,
                worktree_root: &worktrees,
                budget: LIST_BUDGET,
            };
            Ok(v1::CommandOk {
                result: Some(Ok_::DirectoryEntries(crate::directory::list(
                    &d.path, &scope,
                )?)),
            })
        }
        Cmd::AgentLaunch(a) => {
            // F1012: the folder is held from before it is checked, the start goes into the held folder, and a path that leads to
            // another folder after the check (the folder, or one above it, moved or swapped for a link) is refused.
            let held = agora_platform::HeldFolder::open(Path::new(&a.path));
            let (info, project) = crate::directory::inspect(&a.path, &ctx.node_id, false)?;
            // ADR-0115: a launch signed for the folder's id in an older spelling is the same project.
            if info.path != a.path || !agora_core::same_project(&info.project_id, &a.project_id) {
                return Err(invalid("directory.project_id"));
            }
            let folder = held
                .ok()
                .filter(agora_platform::HeldFolder::in_place)
                .ok_or_else(|| invalid("directory.path"))?;
            if a.separate_worktree && info.git_root.is_empty() {
                return Err(invalid("directory.git_root"));
            }
            let mut bindings = ctx.directories.lock().unwrap_or_else(|e| e.into_inner());
            if !bindings.previous(&info).is_empty() && !a.accept_identity_change {
                return Err(invalid("directory.identity_changed"));
            }
            let n = ctx.names.fetch_add(1, Ordering::SeqCst);
            let stamp = crate::grants::now_ms();
            let req = StartRequest {
                kind: a.kind.clone(),
                checkout: PathBuf::from(&info.path),
                worktree_root: ctx.worktree_root.clone(),
                name: format!("{}-{stamp:x}{n}", a.kind),
                base: None,
            };
            // Record only an explicitly confirmed identity. A failed process never owns or removes the existing directory.
            bindings.confirm(&info)?;
            drop(bindings);
            let mut sup = ctx.sup();
            let id = sup
                .start_selected_with_options(
                    &req,
                    project,
                    Path::new(&info.git_root),
                    a.separate_worktree,
                    &crate::launch_options::Requested {
                        ids: a.launch_options.clone(),
                        confirmed: a.confirmed_launch_options.clone(),
                        // ADR-0066: a launch through the hub with settings was refused where the hub's commands enter (its
                        // signature does not cover them yet); here they come from this machine's own socket.
                        settings: a
                            .settings
                            .iter()
                            .map(|st| (st.id.clone(), st.value.clone()))
                            .collect(),
                    },
                    Instant::now(),
                    Some(folder),
                )
                .map_err(sup_err)?;
            let view = sup
                .list()
                .into_iter()
                .find(|v| v.id == id)
                .ok_or_else(|| invalid("agent.id"))?;
            let has_terminal = sup.terminal(&id).is_some();
            let session = sup.session_of(&id);
            let launch = launch_of(&view);
            let path = view.worktree.to_string_lossy().into_owned();
            let workspace_id = format!("directory:{path}");
            drop(sup);
            // P2-16: under a policy that refuses skipping, the agent's first reports are judged by the tick before it is announced;
            // waited for here, off the supervisor's lock (never in the tick), at most `FIRST_REPORT_WAIT`.
            crate::supervisor::await_first_reports(&ctx.supervisor, &id).map_err(sup_err)?;
            if let Some(ev) = &ctx.events {
                let git_root = if a.separate_worktree {
                    let root = req.worktree_root.join(&req.name);
                    agora_platform::canonicalize_plain(&root)
                        .unwrap_or(root)
                        .to_string_lossy()
                        .into_owned()
                } else {
                    info.git_root.clone()
                };
                ev.directory_agent_launched_with(
                    &id,
                    &v1::WorkspaceRegistered {
                        workspace_id: workspace_id.clone(),
                        node_id: ctx.node_id.clone(),
                        project_id: info.project_id.clone(),
                        path: path.clone(),
                        git_root,
                        branch: if a.separate_worktree {
                            format!("agent/{}", req.name)
                        } else {
                            info.branch.clone()
                        },
                        managed_worktree: a.separate_worktree,
                        // Counted by the Git watcher, woken below, which sends it as this workspace's status right after; a
                        // `status` here (three git processes, seconds on Windows) only made the start answer later.
                        files_changed: 0,
                    },
                    &a.kind,
                    has_terminal,
                    &launch,
                    view.run_id,
                );
                // ADR-0060: a session id the node chose at launch, recorded right after the start.
                if let Some(session) = &session {
                    ev.session_reported(&id, session);
                }
            }
            ctx.wake_git();
            Ok(v1::CommandOk {
                result: Some(Ok_::AgentLaunch(v1::AgentLaunchResult {
                    agent_id: id.as_str().into(),
                    terminal_id: if has_terminal {
                        terminal_id_of(&id)
                    } else {
                        String::new()
                    },
                    workspace_id,
                    path,
                })),
            })
        }
        Cmd::AgentResume(a) => {
            // A person pressed Resume: they are there and can say what they want, so no "carry on" message (ADR-0060 Amendment A).
            resume_agent(ctx, &a.agent_id, a.new_session, false).map(|r| v1::CommandOk {
                result: Some(Ok_::AgentLaunch(r)),
            })
        }
        Cmd::AgentStart(a) => {
            if !a.worktree_id.is_empty() {
                return Err(capability_missing("agent.start.existing_worktree"));
            }
            let project = resolve_project(ctx, &a.project_id)?;
            let n = ctx.names.fetch_add(1, Ordering::SeqCst);
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let req = StartRequest {
                kind: a.kind.clone(),
                checkout: project.root.clone(),
                worktree_root: ctx.worktree_root.clone(),
                name: format!("{}-{stamp:x}{n}", a.kind),
                base: None,
            };
            let mut sup = ctx.sup();
            let id = sup
                .start_with_options(
                    &req,
                    &crate::launch_options::Requested {
                        ids: a.launch_options.clone(),
                        confirmed: a.confirmed_launch_options.clone(),
                        // ADR-0066: from this machine's own socket only (the hub's path refuses a start with settings).
                        settings: a
                            .settings
                            .iter()
                            .map(|st| (st.id.clone(), st.value.clone()))
                            .collect(),
                    },
                    Instant::now(),
                )
                .map_err(sup_err)?;
            let view = sup.list().into_iter().find(|v| v.id == id);
            let launch = view.as_ref().map(launch_of).unwrap_or_default();
            let worktree = view
                .as_ref()
                .map(|v| v.worktree.to_string_lossy().into_owned())
                .unwrap_or_default();
            let branch = view.as_ref().map(|v| v.branch.clone()).unwrap_or_default();
            let has_terminal = sup.terminal(&id).is_some();
            let prompt_term = if !a.prompt.is_empty() {
                sup.terminal(&id).and_then(|h| h.input_handle().ok())
            } else {
                None
            };
            let session = sup.session_of(&id);
            drop(sup);
            // P2-16: under a policy that refuses skipping, the agent's first reports are judged by the tick before it is announced;
            // waited for here, off the supervisor's lock (never in the tick), at most `FIRST_REPORT_WAIT`.
            crate::supervisor::await_first_reports(&ctx.supervisor, &id).map_err(sup_err)?;
            if let Some(ev) = &ctx.events {
                ev.agent_launched_with(
                    &id,
                    &project.id,
                    &ctx.node_id,
                    &project.root,
                    std::path::Path::new(&worktree),
                    &branch,
                    &a.kind,
                    has_terminal,
                    &launch,
                    view.as_ref().and_then(|v| v.run_id),
                );
                if let Some(session) = &session {
                    ev.session_reported(&id, session);
                }
            }
            if !a.prompt.is_empty() {
                if let Some(control) = prompt_term {
                    let _ = crate::task_dispatch::type_prompt(&control, &a.prompt);
                } else if !has_terminal {
                    let _ = submit_to_adapter(ctx, ctx.sup(), &id, &a.prompt, |_| {});
                }
            }
            ctx.wake_git();
            Ok(v1::CommandOk {
                result: Some(Ok_::AgentStart(v1::AgentStartResult {
                    terminal_id: if has_terminal {
                        terminal_id_of(&id)
                    } else {
                        String::new()
                    },
                    agent_id: id.as_str().to_string(),
                    worktree_id: worktree,
                })),
            })
        }
        Cmd::AgentStop(a) => {
            let id = AgentId::new(a.agent_id.clone());
            // ADR-0057: its helpers (and theirs) first, when asked; found before the parent stops.
            let helpers = match (&ctx.spawn, a.stop_helpers) {
                (Some(s), true) => {
                    // ADR-0119: its helpers on other machines stop too.
                    s.release_remote(&id, true);
                    s.running_helpers(&id)
                }
                _ => Vec::new(),
            };
            let stopped_now = ctx.sup().stop(&id);
            // ADR-0060: an interrupted agent whose process outlived the node is stopped by ending exactly that process.
            if let (Err(SupervisorError::NotFound(_)), Some(ledger)) = (&stopped_now, &ctx.ledger) {
                // Also when its old process has ended since it was announced still running: the stop then signals nothing and
                // only says it is interrupted without a process, so Resume and Start again are offered again.
                if ledger.get(&a.agent_id).is_some_and(|e| e.interrupted()) {
                    stop_survivor(ctx, ledger, &a.agent_id)?;
                    // Its helpers that outlived the node too, and theirs, when asked (ADR-0057).
                    if a.stop_helpers {
                        let mut todo = vec![a.agent_id.clone()];
                        let mut seen = std::collections::HashSet::new();
                        while let Some(parent) = todo.pop() {
                            for h in ledger.interrupted() {
                                if h.parent_agent_id == parent && seen.insert(h.agent_id.clone()) {
                                    if h.process().is_some() {
                                        stop_survivor(ctx, ledger, &h.agent_id)?;
                                    }
                                    todo.push(h.agent_id);
                                }
                            }
                        }
                    }
                    return Ok(ok_empty());
                }
            }
            let events = stopped_now.map_err(sup_err)?;
            let mut stopped = vec![(id, events)];
            for h in helpers {
                // One that ended meanwhile is simply not stopped again.
                if let Ok(events) = ctx.sup().stop(&h) {
                    stopped.push((h, events));
                }
            }
            for (id, events) in stopped {
                if let Some(mesh) = &ctx.mesh {
                    mesh.unregister_because(&id, "stopped");
                }
                if let Some(s) = &ctx.spawn {
                    s.agent_ended(&id);
                }
                // ADR-0090: what its adapter still asked permission for is withdrawn, and its entries in the conversation say
                // cancelled (the agent left before anyone decided).
                if let Some(approvals) = &ctx.approvals {
                    // ADR-0090 Amendment A: a card to switch this agent to a mode that skips permission questions named its session,
                    // which ends here; no decision may apply it later.
                    for approval in approvals.withdraw_skips(&id, None) {
                        if let Some(ev) = &ctx.events {
                            ev.approval_resolved(&approval, false, "");
                        }
                    }
                    for approval in approvals.cancel_adapter_requests(&id) {
                        ctx.chat.set_permission(
                            &id,
                            &approval,
                            v1::PermissionOutcome::Cancelled,
                            crate::daemon::now_ms(),
                        );
                        if let Some(ev) = &ctx.events {
                            ev.approval_resolved(&approval, false, "");
                        }
                    }
                }
                for e in &events {
                    if let SupervisorEvent::PromptsDropped { agent, tags } = e {
                        ctx.chat.drop_queued(agent, tags, crate::daemon::now_ms());
                        // ADR-0095: a dispatch prompt that waited in the stopped agent's queue gives its task back.
                        if let Some(mesh) = &ctx.mesh {
                            for g in mesh.dispatches().dropped(agent, tags) {
                                mesh.give_back(&g);
                            }
                        }
                    }
                }
                if let Some(ev) = &ctx.events {
                    ev.supervisor_events(&events, &ctx.sup().list());
                }
            }
            Ok(ok_empty())
        }
        Cmd::AgentPrompt(a) => {
            let id = AgentId::new(a.agent_id.clone());
            // A person's prompt ends the agent's `inbox_wait`, so its turn ends and the prompt is read (a mesh-typed prompt never
            // comes this way: `task_dispatch` types it).
            person_input(ctx, &id);
            let sup = ctx.sup();
            if sup.terminal(&id).is_none() {
                // An adapter agent takes prompts through its adapter; the request is part of its conversation.
                let (queued, queue_len) = submit_to_adapter(ctx, sup, &id, &a.text, |_| {})?;
                return Ok(prompt_result(queued, queue_len));
            }
            let control = sup
                .terminal(&id)
                .and_then(|h| h.input_handle().ok())
                .ok_or_else(|| {
                    Error::new(ErrorCode::AgentNotFound).with("agent_id", a.agent_id.as_str())
                })?;
            // The write happens after the supervisor lock is let go (seen with WrongStack: text and Enter must be two writes).
            drop(sup);
            crate::task_dispatch::type_prompt(&control, &a.text).map_err(|_| {
                Error::new(ErrorCode::AgentNotFound).with("agent_id", a.agent_id.as_str())
            })?;
            Ok(ok_empty())
        }
        // ADR-0058: the user's own switch; the supervisor refuses a terminal agent, an adapter without the switch and an id the
        // agent did not offer.
        // The adapter's answer is waited for after the supervisor's lock is let go (`AdapterCall::run`).
        Cmd::AgentSetMode(a) => {
            let id = AgentId::new(a.agent_id.clone());
            let (prepared, twins) = {
                let sup = ctx.sup();
                let prepared =
                    sup.prepare_set_option(&id, agora_adapters::host::OptionKind::Mode, &a.mode);
                (prepared, sup.mode_config_ids(&id))
            };
            let mut settles = vec![(SkipKind::Mode, "mode".to_string())];
            settles.extend(twins.into_iter().map(|c| (SkipKind::Config, c)));
            switch(ctx, &id, &settles, prepared)
        }
        Cmd::AgentSetModel(a) => {
            let id = AgentId::new(a.agent_id.clone());
            let prepared = ctx.sup().prepare_set_option(
                &id,
                agora_adapters::host::OptionKind::Model,
                &a.model,
            );
            switch(ctx, &id, &[], prepared)
        }
        // ADR-0090: the user's own change of an option the agent reported (the reasoning effort is one). The supervisor checks the id and
        // the value against the report, and the node's `skip_permissions` policy against what the choice does.
        Cmd::AgentSetConfig(a) => {
            let id = AgentId::new(a.agent_id.clone());
            let (prepared, twins) = {
                let sup = ctx.sup();
                let prepared = sup.prepare_set_config(&id, &a.config_id, &a.value);
                (prepared, sup.mode_config_ids(&id))
            };
            let mut settles = vec![(SkipKind::Config, a.config_id.clone())];
            if twins.contains(&a.config_id) {
                settles.push((SkipKind::Mode, "mode".to_string()));
            }
            switch(ctx, &id, &settles, prepared)
        }
        // ADR-0090: ends the agent's current turn; the agent and its process live on (`AgentStop` ends them). Permission requests of
        // the turn are withdrawn and shown as cancelled; queued prompts are kept unless `drop_queue` says to throw them away.
        Cmd::AgentCancelTurn(a) => {
            let id = AgentId::new(a.agent_id.clone());
            let call = ctx.sup().prepare_cancel_turn(&id).map_err(sup_err)?;
            let generation = call.generation();
            call.run().map_err(sup_err)?;
            let dropped = ctx
                .sup()
                .adapter_turn_cancelled(&id, generation, a.drop_queue);
            let now = crate::daemon::now_ms();
            ctx.chat.drop_queued(&id, &dropped, now);
            // ADR-0095: a dropped dispatch prompt gives its task back.
            if let Some(mesh) = &ctx.mesh {
                for g in mesh.dispatches().dropped(&id, &dropped) {
                    mesh.give_back(&g);
                }
            }
            if let Some(approvals) = &ctx.approvals {
                for approval in approvals.cancel_adapter_requests(&id) {
                    ctx.chat
                        .set_permission(&id, &approval, v1::PermissionOutcome::Cancelled, now);
                    if let Some(ev) = &ctx.events {
                        ev.approval_resolved(&approval, false, "");
                    }
                }
            }
            Ok(ok_empty())
        }
        Cmd::TerminalInput(t) => {
            // The write happens after the supervisor lock is let go: a program that does not read its input blocks this
            // call, and nothing else (ticks, stop and shutdown keep going).
            let control = with_terminal(ctx, &t.terminal_id, |h| h.input_handle())?;
            control.write_input(&t.data).map_err(|_| {
                Error::new(ErrorCode::AgentNotFound).with("agent_id", t.terminal_id.as_str())
            })?;
            // Only input the agent takes as a whole (it holds a line until Enter): every key ending the wait would make a model turn
            // of each key while the person types (agora-ac's review of 36ecfd2e).
            if t.data.iter().any(|b| matches!(b, b'\r' | b'\n')) {
                if let Some(id) = agent_of_terminal(&t.terminal_id) {
                    person_input(ctx, &id);
                }
            }
            Ok(ok_empty())
        }
        Cmd::TerminalResize(t) => {
            let cols = u16::try_from(t.cols).map_err(|_| invalid("cols"))?;
            let rows = u16::try_from(t.rows).map_err(|_| invalid("rows"))?;
            // A terminal is at most a few thousand cells wide; the emulator allocates the whole grid.
            if cols == 0 || cols > MAX_TERMINAL_COLS {
                return Err(invalid("cols"));
            }
            // F1361: a bad row count is named as such, as one that does not fit u16 is above.
            if rows == 0 || rows > MAX_TERMINAL_ROWS {
                return Err(invalid("rows"));
            }
            with_terminal(ctx, &t.terminal_id, |h| h.resize(Size { cols, rows }))?;
            Ok(ok_empty())
        }
        Cmd::ApprovalResolve(r) => {
            use crate::approvals::ApprovalError;
            let Some(approvals) = &ctx.approvals else {
                return Err(capability_missing("approval.resolve"));
            };
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
            // ADR-0101: the decision is checked against the node's policy (read from its file at node start) and the launch of the
            // agent the request is routed to, as they are now, before the queue is locked (the supervisor's lock is never taken under
            // it). The run checked is kept: the answer goes only to that run (Codex review of PR #1007).
            let (decide, checked_run) = approvals
                .agent_of(&r.approval_id)
                .map(|agent| {
                    let sup = ctx.sup();
                    (sup.approval_decide(&agent), sup.adapter_epoch(&agent))
                })
                .unwrap_or_default();
            let resolution = approvals
                .resolve_decided(r, now, decide)
                .map_err(|e| match e {
                    ApprovalError::Unknown => invalid("approval_id"),
                    ApprovalError::Expired => Error::new(ErrorCode::ApprovalExpired)
                        .with("approval_id", r.approval_id.as_str()),
                    ApprovalError::BadSignature => Error::new(ErrorCode::ApprovalSignatureInvalid)
                        .with("approval_id", r.approval_id.as_str()),
                    ApprovalError::Forbidden => {
                        Error::new(ErrorCode::AuthForbidden).with("action", "approval.resolve")
                    }
                    ApprovalError::InvalidScope => invalid("scope"),
                    ApprovalError::ScopeUnavailable => {
                        Error::new(ErrorCode::ApprovalScopeUnavailable)
                    }
                    ApprovalError::ScopeForbidden => Error::new(ErrorCode::ApprovalScopeForbidden),
                    ApprovalError::AdapterOutdated => {
                        Error::new(ErrorCode::ApprovalAdapterOutdated)
                    }
                })?;
            // ADR-0057: a start request is the node's own, not an adapter's; its decision (verified above) goes to the spawner,
            // which announces it with the grant that was signed.
            if resolution.request.action == crate::approvals::START_ACTION {
                if let Some(s) = &ctx.spawn {
                    s.decided(&resolution.request, r)?;
                }
                return Ok(ok_empty());
            }
            // ADR-0119: a start another machine asked for, verified over v4 above.
            if resolution.request.action == crate::approvals::REMOTE_START_ACTION {
                if let Some(s) = &ctx.spawn {
                    s.remote_decided(&resolution.request, r, now)?;
                }
                return Ok(ok_empty());
            }
            // ADR-0090 Amendment A: a switch to a mode or option that skips permissions is the node's own request, decided over its own
            // domain; its answer never goes to an adapter.
            if resolution.request.action == crate::approvals::SKIP_ACTION {
                return decide_skip(ctx, r, &resolution);
            }
            let (agent, adapter_id, verdict) = (
                resolution.agent.clone(),
                resolution.adapter_approval_id.clone(),
                resolution.verdict,
            );
            let approved = verdict == crate::approvals::Verdict::Approved;
            let always = resolution.always && approved;
            let call = ctx
                .sup()
                .prepare_resolve_approval_scoped(&agent, &adapter_id, approved, always)
                .and_then(|c| {
                    // The process was replaced since the policy was checked: the request was the former process's.
                    if checked_run.is_some_and(|run| run != c.epoch()) {
                        Err(crate::supervisor::SupervisorError::NotFound(agent.clone()))
                    } else {
                        Ok(c)
                    }
                });
            let run = call
                .as_ref()
                .ok()
                .map(crate::supervisor::AdapterCall::epoch);
            let settle = Settle {
                chat: Arc::clone(&ctx.chat),
                events: ctx.events.clone(),
                supervisor: Arc::clone(&ctx.supervisor),
                agent: agent.clone(),
                approval_id: r.approval_id.clone(),
                action: resolution.request.action.clone(),
                signer: r.signer_device_id.clone(),
                approved,
                always,
                run,
            };
            // ADR-0110 decision 6: a decision whose answer the adapter did not take within the node's wait keeps its card pending
            // (`kept`), and the adapter's late answer, if it comes, settles it. Security review of PR #1190, S2: every answer call of
            // the request is counted (`flight_*`), so the request is recorded once, with the first answer that reached the agent,
            // and as cancelled only when no call that may still deliver one runs.
            let id = r.approval_id.clone();
            let call = match call {
                Ok(c) => c,
                Err(e) => {
                    if approvals.flight_ended(&id) {
                        settle.cancelled();
                    }
                    return Err(sup_err(e));
                }
            };
            let may_watch = approvals.flight_begin(&id);
            // `gave_up`: this call is followed by its thread; `kept`: the card was put back (None: not, or an answer was recorded).
            let (mut gave_up, mut kept): (bool, Option<bool>) = (false, None);
            let delivered = if may_watch {
                let late_wait =
                    Duration::from_millis(resolution.request.expires_ms.saturating_sub(now))
                        .min(LATE_ANSWER_MAX);
                let (late_approvals, late_settle) = (Arc::clone(approvals), settle.clone());
                call.run_keeping_late(
                    late_wait,
                    || {
                        gave_up = true;
                        approvals.flight_watched(&id);
                        kept = approvals.restore_unless_recorded(
                            &resolution,
                            crate::daemon::now_ms(),
                            false,
                        );
                    },
                    move |answered| {
                        let id = late_settle.approval_id.clone();
                        if answered.is_ok() {
                            if late_approvals.flight_delivered(&id, true) {
                                late_approvals.take_pending(&id);
                                late_settle.settled();
                            }
                        } else if late_approvals.flight_undelivered(&id, false, true) {
                            late_settle.cancelled();
                        }
                    },
                )
            } else {
                // N1: another call of this request is already followed: this one is made as before decision 6.
                call.run()
            };
            // The adapter answers only once the answer was written to the agent (the ACP bridge waits for its writer), so a success
            // here means the agent was given it.
            let e = match delivered {
                Ok(()) => {
                    if approvals.flight_delivered(&id, false) {
                        settle.settled();
                    }
                    return Ok(ok_empty());
                }
                Err(e) => e,
            };
            let keep = match (&e, gave_up) {
                // Followed by its thread: the card was put back (or handed to the expiry sweep) under that thread's lock.
                (crate::supervisor::SupervisorError::NoAnswer { .. }, true) => false,
                // B1: never given (the adapter's input is full), or not followed while another call of the request is: nothing
                // can reach the agent from this call, so the card is put back for another answer.
                (crate::supervisor::SupervisorError::NoAnswer { given, .. }, false)
                    if !*given || approvals.flight_is_watched(&id) =>
                {
                    true
                }
                _ => {
                    // The decision was verified but the adapter could not be told (it is gone, or no longer holds the request, as
                    // when an ACP bridge already answered it `cancelled`; or no thread could follow it): the request is over, and
                    // the entry in the conversation must not stay pending for good. Recorded now unless a followed call may still
                    // deliver an answer.
                    if approvals.flight_undelivered(&id, true, false) {
                        settle.cancelled();
                    }
                    return Err(sup_err(e));
                }
            };
            if keep {
                // R3: ends this call and puts the card back in one step, unless the followed call recorded an answer meanwhile.
                kept =
                    approvals.restore_unless_recorded(&resolution, crate::daemon::now_ms(), true);
            }
            // A kept card whose agent's run ended during the wait would never be cancelled by that end (it was not in the queue
            // then): it is ended here, unless an answer took it first.
            if kept == Some(true)
                && !run.is_some_and(|run| ctx.sup().runs(&agent, run))
                && approvals.take_pending(&id)
                && approvals.flight_ended(&id)
            {
                settle.cancelled();
            }
            Err(sup_err(e))
        }
        Cmd::GitStatus(g) => {
            let wt = agent_worktree(ctx, &g.worktree_id)?;
            let st = git::status(&wt).map_err(|e| e.to_protocol())?;
            Ok(v1::CommandOk {
                result: Some(Ok_::GitStatus(v1::GitStatusResult {
                    files_changed: st.files_changed,
                    insertions: st.insertions,
                    deletions: st.deletions,
                    head_commit: st.head_commit,
                })),
            })
        }
        Cmd::GitLog(g) => {
            let wt = agent_worktree(ctx, &g.worktree_id)?;
            let limit = match g.limit {
                0 => 30,
                n => (n as usize).min(200),
            };
            let commits = git::log(&wt, limit)
                .map_err(|e| e.to_protocol())?
                .into_iter()
                .map(|c| v1::GitCommit {
                    id: c.id,
                    subject: c.subject,
                    author: c.author,
                    at_ms: c.at_ms,
                })
                .collect();
            Ok(v1::CommandOk {
                result: Some(Ok_::GitLog(v1::GitLogResult { commits })),
            })
        }
        Cmd::GitDiff(g) => {
            let wt = agent_worktree(ctx, &g.worktree_id)?;
            let path = (!g.path.is_empty()).then_some(g.path.as_str());
            // A path is a path inside the workspace: no absolute paths, no `..`, no git pathspec magic (`:(...)`).
            if path.is_some_and(|p| {
                p.starts_with(['/', ':', '-', '\\'])
                    || p.as_bytes().get(1) == Some(&b':') // a Windows drive (`C:\...`)
                    || p.split(['/', '\\'])
                        .any(|c| c == ".." || is_git_component(c))
            }) {
                return Err(invalid("path"));
            }
            let (mut diff, secret) =
                git::diff_with(&wt, path, ctx.show_secret).map_err(|e| e.to_protocol())?;
            if diff.len() > MAX_DIFF_BYTES {
                let mut end = MAX_DIFF_BYTES;
                while !diff.is_char_boundary(end) {
                    end -= 1;
                }
                diff.truncate(end);
            }
            Ok(v1::CommandOk {
                result: Some(Ok_::GitDiff(v1::GitDiffResult {
                    diff,
                    secret_files: secret
                        .into_iter()
                        .map(|c| v1::SecretFileChange {
                            path: c.path,
                            added: c.added,
                            removed: c.removed,
                        })
                        .collect(),
                })),
            })
        }
        Cmd::FilesList(f) => {
            if is_git_dir(&f.path) {
                return Err(invalid("path"));
            }
            let files = open_files(ctx, &f.worktree_id)?;
            let entries = files
                .list(&f.path)
                .map_err(|e| e.to_protocol())?
                .into_iter()
                .filter(|e| !is_git_component(&e.name)) // git's own directory (a file in a linked worktree) is not project content
                .map(|e| v1::FileEntry {
                    name: e.name,
                    is_dir: e.is_dir,
                    size_bytes: e.size,
                    secret: e.secret && !ctx.show_secret,
                })
                .collect();
            Ok(v1::CommandOk {
                result: Some(Ok_::FilesList(v1::FilesListResult { entries })),
            })
        }
        Cmd::FilesRead(f) => {
            if is_git_dir(&f.path) {
                return Err(invalid("path"));
            }
            let files = open_files(ctx, &f.worktree_id)?;
            let data = files.read(&f.path).map_err(|e| e.to_protocol())?;
            Ok(v1::CommandOk {
                result: Some(Ok_::FilesRead(v1::FilesReadResult { data })),
            })
        }
        Cmd::AgentForget(f) => forget_agent(ctx, &f.agent_id),
        Cmd::PreviewOpen(o) => preview_open(ctx, o),
        Cmd::PreviewClose(c) => {
            let changed = ctx
                .previews
                .close(&c.forward_id, c.all, crate::daemon::now_ms())?;
            preview_changed(ctx, changed);
            Ok(ok_empty())
        }
        Cmd::PreviewList(_) => {
            let (forwards, changed) = ctx.previews.list(crate::daemon::now_ms());
            preview_changed(ctx, changed);
            Ok(v1::CommandOk {
                result: Some(Ok_::PreviewList(v1::PreviewListResult { forwards })),
            })
        }
        // ADR-0119: not offered until build step 2.
        Cmd::HelperStart(_)
        | Cmd::HelperStartResult(_)
        | Cmd::HelperFollow(_)
        | Cmd::HelperRelease(_) => Err(capability_missing(
            agora_protocol::handshake::MESH_SPAWN_REMOTE,
        )),
        // ADR-0122: the hub's (a node asks for an item on its hub link); not offered until the build steps.
        Cmd::ShareItemPublish(_)
        | Cmd::ShareItemList(_)
        | Cmd::ShareItemRemove(_)
        | Cmd::ShareItemGet(_) => Err(capability_missing(agora_protocol::handshake::SHARE_ITEMS)),
        other => Err(capability_missing(command_name(other))),
    }
}

/// ADR-0108: the longest a forget waits for the transcript writer to remove the files (it is woken at once; it may be writing a
/// batch). Well under the uplink's own deadline for a routed command (`ROUTED_DEADLINE`, 25 s).
const FORGET_WAIT: Duration = Duration::from_secs(10);

/// ADR-0108: the person forgot a closed agent in the window and the hub passed it on (capability `agent.forget.local`). Decided from
/// this node's own state, not the hub's view: an agent that runs here (in this node or in the holder, waiting for a restart, its
/// process outliving an earlier node, a resume under way, or running as far as the ledger knows) is refused with `agent.running` and
/// nothing is touched. Otherwise its ring and unsaved marks go, it is no longer offered for Resume, and the transcript writer removes
/// `<id>.jsonl` and `<id>.earlier.jsonl` after any batch it took. An agent this node does not know is fine (a forget is idempotent).
/// The agent tool's own session files, the terminal's scrollback and the worktree stay (ADR-0053).
fn forget_agent(ctx: &ControlContext, agent_id: &str) -> Result<v1::CommandOk, Error> {
    if !crate::transcript::plain_id(agent_id) {
        return Err(invalid("agent_id"));
    }
    let id = AgentId::new(agent_id);
    let running = || Error::new(ErrorCode::AgentRunning).with("agent_id", agent_id);
    let entry = ctx.ledger.as_ref().and_then(|l| l.get(agent_id));
    // Read before the supervisor's lock (it asks the system about a process).
    if entry
        .as_ref()
        .is_some_and(crate::ledger::Entry::still_running)
    {
        return Err(running());
    }
    {
        let sup = ctx.sup();
        let known = sup.list().iter().any(|v| v.id == id);
        let live = sup.live(&id)
            // Started and not ended, and not found interrupted: it runs as far as the ledger knows.
            || entry.as_ref().is_some_and(|e| !e.ended && !e.interrupted())
            // Interrupted, and the supervisor holds it again: a resume is under way.
            || (known && entry.as_ref().is_some_and(crate::ledger::Entry::interrupted));
        if live {
            return Err(running());
        }
        // Under the supervisor's lock, in memory only: a resume checks the ledger again under this lock before it brings the agent
        // back, so one that read the entry before now is refused (`agent.not_interrupted`), and none comes between the check above
        // and this.
        if let Some(ledger) = &ctx.ledger {
            ledger.forget(agent_id);
        }
    };
    // Written, and the files removed, after the lock is let go (no disk work under the supervisor's lock). No take-up comes meanwhile
    // (that happens only as the node starts) and no resume (the ledger no longer offers the agent).
    if let Some(ledger) = &ctx.ledger {
        let _ = ledger.flush_all();
    }
    let answer = ctx.chat.forget(&id);
    match answer.recv_timeout(FORGET_WAIT) {
        Ok(true) => {
            // Operational log (codes only, never the conversation).
            crate::log_line!("agent.forget: {agent_id}: conversation removed");
            Ok(ok_empty())
        }
        Ok(false) => Err(Error::new(ErrorCode::Internal).with("incident_id", "agent.forget")),
        Err(_) => Err(Error::new(ErrorCode::NodeTimeout).with("node_id", ctx.node_id.as_str())),
    }
}

/// ADR-0060: ends the process of an interrupted agent that outlived the node (only when it is still the recorded process: one that has
/// ended, or a pid now used by another process, is not signalled), forgets it, and says the agent is interrupted again, now without
/// `still_running`.
fn stop_survivor(
    ctx: &ControlContext,
    ledger: &crate::ledger::Ledger,
    agent_id: &str,
) -> Result<(), Error> {
    if let Some(p) = ledger.get(agent_id).and_then(|e| e.process()) {
        agora_platform::kill_process_if_same(&p)
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "unassigned"))?;
    }
    ledger.set_process(agent_id, None, 0, crate::daemon::now_ms());
    if let (Some(ev), Some(e)) = (&ctx.events, ledger.get(agent_id)) {
        let resumable = ctx.sup().offers_resume(&e);
        ev.agent_interrupted(&e, resumable);
    }
    Ok(())
}

/// ADR-0060: brings back an agent the session ledger holds as interrupted, under the same id, in the same folder and project, with its
/// own session (`new_session` false: the kind's `[resume]` argv or the adapter's session load) or a new one ("Start again"). Refused
/// when the ledger does not hold it as interrupted, when Resume is asked without a session the kind can continue, when the folder is
/// gone or changed identity (ADR-0052), for a helper whose parent does not run (ADR-0057; its grants and approvals are not restored),
/// and by the same confinement and limits as a start. The routed path checks the device signature before this (`Grants`).
/// `carry_on` (Amendment A, only for the node's own automatic resume of an agent that was working): the resume carries the kind's one
/// "carry on" message when its manifest has one; the ledger then records that it was sent.
pub(crate) fn resume_agent(
    ctx: &ControlContext,
    agent_id: &str,
    new_session: bool,
    carry_on: bool,
) -> Result<v1::AgentLaunchResult, Error> {
    let ledger = ctx
        .ledger
        .as_ref()
        .ok_or_else(|| capability_missing("agent.resume"))?;
    let not_interrupted = || Error::new(ErrorCode::AgentNotInterrupted).with("agent_id", agent_id);
    let entry = ledger
        .get(agent_id)
        .filter(crate::ledger::Entry::interrupted)
        .ok_or_else(not_interrupted)?;
    let id = AgentId::new(agent_id);
    let folder = PathBuf::from(&entry.folder);
    let folder_changed = || {
        Error::new(ErrorCode::AgentFolderChanged)
            .with("agent_id", agent_id)
            .with("path", entry.folder.as_str())
    };
    // Its process from before the restart still runs: a second one would continue the same conversation.
    if entry.still_running() {
        return Err(Error::new(ErrorCode::AgentStillRunning).with("agent_id", agent_id));
    }
    let parent = (!entry.parent_agent_id.is_empty()).then(|| AgentId::new(&entry.parent_agent_id));
    {
        let sup = ctx.sup();
        let views = sup.list();
        if views.iter().any(|v| v.id == id) {
            return Err(not_interrupted());
        }
        if let Some(p) = &parent {
            if !views.iter().any(|v| v.id == *p && v.running) {
                return Err(Error::new(ErrorCode::AgentParentNotRunning)
                    .with("agent_id", agent_id)
                    .with("parent_agent_id", p.as_str()));
            }
        }
        // The id goes on a command line for a terminal agent: checked here again, whatever the ledger holds.
        if !new_session
            && (!crate::session_files::argv_safe(&entry.session_id) || !sup.resumable(&entry.kind))
        {
            return Err(Error::new(ErrorCode::AgentSessionMissing).with("agent_id", agent_id));
        }
    }
    // The folder must still be the one the agent worked in: there, a directory, with the same project identity (ADR-0052), and for a
    // selected folder the same canonical path and no unconfirmed change of its identity.
    // F1021: a selected folder is held from before it is checked, and the agent is resumed in the held folder: one that the path no
    // longer leads to after the check (it, or a folder above it, moved or swapped for a link) is refused.
    let held = entry
        .directory
        .then(|| agora_platform::HeldFolder::open(&folder));
    let project = if entry.directory {
        let (info, project) = crate::directory::inspect(&entry.folder, &ctx.node_id, false)
            .map_err(|_| folder_changed())?;
        let confirmed = ctx
            .directories
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .previous(&info)
            .is_empty();
        // ADR-0115: an agent recorded before this node folded its project's id resumes in the same project.
        if info.path != entry.folder
            || !agora_core::same_project(&info.project_id, &entry.project_id)
            || !confirmed
        {
            return Err(folder_changed());
        }
        project
    } else {
        let checkout = git::discover_checkout(&folder).map_err(|_| folder_changed())?;
        if !agora_core::same_project(&checkout.project.to_string(), &entry.project_id) {
            return Err(folder_changed());
        }
        checkout.project
    };
    let checked = held
        .map(|h| {
            h.ok()
                .filter(agora_platform::HeldFolder::in_place)
                .ok_or_else(folder_changed)
        })
        .transpose()?;
    // ADR-0089 decision 5, ADR-0104 C1: a resume continues the conversation its file holds, and a fresh start begins a new file,
    // numbering on after the earlier session's ids. Read here, outside the supervisor's lock; applied only once the resume went through
    // (below), so a refused one leaves both as they were.
    let seed = ctx.chat.read_seed(&id, new_session);
    let restore = crate::supervisor::Restore {
        id: id.clone(),
        kind: entry.kind.clone(),
        project,
        folder: folder.clone(),
        directory: entry.directory,
        branch: entry.branch.clone(),
        session: (!new_session).then(|| entry.session_id.clone()),
        carry_on: carry_on && !new_session,
        private_config: (entry.directory && !entry.managed_worktree).then(|| {
            ctx.worktree_root
                .join(".sessions")
                .join(format!("resume-{agent_id}"))
        }),
    };
    let (events, views, has_terminal, carried) = {
        let mut sup = ctx.sup();
        // ADR-0108: checked again under the supervisor's lock, under which a forget drops the agent from the ledger: a forget that came
        // after the check above is not undone by bringing the agent back (with the conversation it removed in its ring).
        if !ledger.get(agent_id).is_some_and(|e| e.interrupted()) {
            return Err(not_interrupted());
        }
        // ADR-0047 decision 1: this agent's own confinement, by its project and kind.
        let sb = sup
            .sandboxes()
            .for_agent(&restore.project.to_string(), &entry.kind);
        if !sb.enforceable() {
            return Err(
                SupervisorError::SandboxUnavailable(entry.kind.clone(), sb.level.name())
                    .to_protocol(),
            );
        }
        if entry.directory && !entry.managed_worktree {
            sup.refuse_protected(
                &restore.project.to_string(),
                &entry.kind,
                &folder,
                &ctx.worktree_root,
            )
            .map_err(sup_err)?;
        }
        sup.restore(restore).map_err(sup_err)?;
        if let Some(p) = &parent {
            sup.set_parent(&id, p);
        }
        match sup.resume_in(&id, Instant::now(), checked) {
            // Still under the supervisor's lock: the new adapter's first words are recorded by the supervision tick, which needs it,
            // so the transcript is seeded before any of them.
            Ok(events) => {
                ctx.chat
                    .resumed(&id, seed, new_session, crate::daemon::now_ms());
                (
                    events,
                    sup.list(),
                    sup.terminal(&id).is_some(),
                    sup.carried_on(&id),
                )
            }
            Err(e) => {
                sup.unrestore(&id);
                return Err(sup_err(e));
            }
        }
    };
    // P2-16: under a policy that refuses skipping, the resumed agent's first reports are judged by the tick before it is announced;
    // waited for here, off the supervisor's lock (never in the tick), at most `FIRST_REPORT_WAIT`.
    crate::supervisor::await_first_reports(&ctx.supervisor, &id).map_err(sup_err)?;
    // Said once for this interruption: the ledger remembers it (so it is not sent again), and the node's log says it was sent.
    if carried {
        ledger.mark_continue_sent(agent_id, crate::daemon::now_ms());
        crate::log_line!("resume: {agent_id} was working when the node stopped; its resume carried the kind's \"carry on\" message");
    }
    if new_session {
        ledger.forget_session(agent_id, crate::daemon::now_ms());
    }
    // A resumed helper may not start helpers of its own: the decision that once allowed it is not restored (ADR-0060, 5).
    if let (Some(p), Some(s)) = (&parent, &ctx.spawn) {
        s.resumed_helper(&id, p);
    }
    let path = views
        .iter()
        .find(|v| v.id == id)
        .map(|v| v.worktree.to_string_lossy().into_owned())
        .unwrap_or_else(|| entry.folder.clone());
    let workspace_id = if entry.directory {
        format!("directory:{path}")
    } else {
        String::new()
    };
    if let Some(ev) = &ctx.events {
        if entry.directory {
            ev.helper_launched(
                &id,
                &v1::WorkspaceRegistered {
                    workspace_id: workspace_id.clone(),
                    node_id: ctx.node_id.clone(),
                    project_id: entry.project_id.clone(),
                    path: path.clone(),
                    git_root: entry.git_root.clone(),
                    branch: entry.branch.clone(),
                    managed_worktree: entry.managed_worktree,
                    files_changed: 0,
                },
                &entry.kind,
                has_terminal,
                &entry.parent_agent_id,
                // The options it was started with (ADR-0059: for its whole life, resumes included), so the badge stays on it.
                &views
                    .iter()
                    .find(|v| v.id == id)
                    .map(|v| crate::launch_options::LaunchChoice {
                        ids: v.launch_options.clone(),
                        args: Vec::new(),
                        skips_permissions: v.skips_permissions,
                        settings: v.launch_settings.clone(),
                    })
                    .unwrap_or_default(),
                views.iter().find(|v| v.id == id).and_then(|v| v.run_id),
            );
            // Its start is said above with its folder; the rest (its state, its session) as usual.
            let rest: Vec<SupervisorEvent> = events
                .into_iter()
                .filter(|e| !matches!(e, SupervisorEvent::Resumed { .. }))
                .collect();
            ev.supervisor_events(&rest, &views);
        } else {
            ev.supervisor_events(&events, &views);
        }
    }
    ctx.wake_git();
    Ok(v1::AgentLaunchResult {
        agent_id: agent_id.to_string(),
        terminal_id: if has_terminal {
            terminal_id_of(&id)
        } else {
            String::new()
        },
        workspace_id,
        path,
    })
}

/// Git's own directory (or a file standing in for it in a linked worktree) is bookkeeping, not project content: its config
/// can hold remote URLs with credentials, and a linked worktree's `.git` file names an absolute path elsewhere.
fn is_git_dir(path: &str) -> bool {
    path.split(['/', '\\']).any(is_git_component)
}

/// One path component that names git's own directory: `.git` in any case, and the other spellings Windows opens it by (trailing dots
/// and spaces are dropped: `.git.`, `.git `; a stream names the folder itself: `.git::$INDEX_ALLOCATION`). Elsewhere those are other
/// names, hidden too, which costs nothing. The 8.3 short name (`GIT~1`) is not caught here (follow-ups, Windows).
fn is_git_component(c: &str) -> bool {
    let name = c.split(':').next().unwrap_or(c);
    name.trim_end_matches(['.', ' '])
        .eq_ignore_ascii_case(".git")
}

/// The largest terminal a client may ask for.
const MAX_TERMINAL_COLS: u16 = 1000;
const MAX_TERMINAL_ROWS: u16 = 1000;

/// Longest one `directory.list` spends reading a folder before it answers with what it has (`truncated`); well inside the
/// routed command deadline.
const LIST_BUDGET: Duration = Duration::from_secs(5);

/// Largest file `files.read` returns.
const MAX_READ_BYTES: u64 = 512 * 1024;

fn open_files(ctx: &ControlContext, worktree_id: &str) -> Result<crate::files::Files, Error> {
    let wt = agent_worktree(ctx, worktree_id)?;
    let files = crate::files::Files::open(&wt, MAX_READ_BYTES)
        .map(|f| f.with_secret_shown(ctx.show_secret))
        .map_err(|e| e.to_protocol())?;
    // Judged again on the root `Files` settled on (its own resolution, which every later read and listing is checked against): a
    // link swapped in after the check above is refused too (audit F1011).
    if !still_in_place(ctx, &wt, files.root()) {
        return Err(invalid("worktree_id"));
    }
    Ok(files)
}

/// Whether an agent's folder, recorded as `recorded` when the agent started, is still that folder, `resolved` being where it leads
/// now (audit F1011). A selected folder is recorded canonical (`directory::inspect`), so it must still resolve to itself; a folder
/// below the node's worktree root must resolve to that root (the node's own, resolved) joined with the rest. Otherwise a folder
/// swapped for a link since the start, by anything that can write beside it (another agent of the project), would lead files, diffs
/// and history wherever the link points, and the secret-file names (ADR-0080) would be judged below the link's target.
fn still_in_place(ctx: &ControlContext, recorded: &Path, resolved: &Path) -> bool {
    match recorded.strip_prefix(&ctx.worktree_root) {
        // Both sides in the system's own resolved spelling: the plain one (`canonicalize_plain`) depends on a path's length on
        // Windows, which the root and the folder below it need not share.
        Ok(rest) => match (
            std::fs::canonicalize(&ctx.worktree_root),
            std::fs::canonicalize(resolved),
        ) {
            (Ok(root), Ok(now)) => now == root.join(rest),
            _ => false,
        },
        // Spelled as `directory::inspect` spelled it.
        Err(_) => agora_platform::canonicalize_plain(resolved).is_ok_and(|now| now == recorded),
    }
}

/// Largest diff one answer carries; a bigger one is cut (the file view is for reading, not for patching).
const MAX_DIFF_BYTES: usize = 512 * 1024;

/// The workspace of one of this node's agents, by the id the node reported it under. Only those: a client cannot
/// point a git command at any other directory, nor at one a link put in the place of an agent's folder ([`still_in_place`]).
fn agent_worktree(ctx: &ControlContext, worktree_id: &str) -> Result<PathBuf, Error> {
    let wt = ctx
        .sup()
        .list()
        .into_iter()
        .find(|v| v.worktree.to_string_lossy() == worktree_id)
        .map(|v| v.worktree)
        .ok_or_else(|| invalid("worktree_id"))?;
    if !still_in_place(ctx, &wt, &wt) {
        return Err(invalid("worktree_id"));
    }
    Ok(wt)
}

/// A person wrote to the agent (typed into its terminal or prompted it): its mesh connections' `inbox_wait` calls end at once
/// ([`crate::mesh_server::MeshServer::person_input`]).
fn person_input(ctx: &ControlContext, agent: &AgentId) {
    if let Some(mesh) = &ctx.mesh {
        mesh.person_input(agent);
    }
}

fn with_terminal<R>(
    ctx: &ControlContext,
    terminal_id: &str,
    f: impl FnOnce(&crate::terminal::TerminalHandle) -> io::Result<R>,
) -> Result<R, Error> {
    let not_found = || Error::new(ErrorCode::AgentNotFound).with("agent_id", terminal_id);
    let id = agent_of_terminal(terminal_id).ok_or_else(not_found)?;
    let sup = ctx.sup();
    let h = sup.terminal(&id).ok_or_else(not_found)?;
    f(h).map_err(|_| not_found())
}

pub(crate) fn command_name(c: &Cmd) -> &'static str {
    match c {
        Cmd::ProjectList(_) => "project.list",
        Cmd::AgentStart(_) => "agent.start",
        Cmd::DirectoryInspect(_) => "directory.inspect",
        Cmd::DirectoryList(_) => "directory.list",
        Cmd::AgentForget(_) => "agent.forget",
        Cmd::NodeForget(_) => "node.forget",
        Cmd::AgentLaunch(_) => "agent.launch",
        Cmd::AgentResume(_) => "agent.resume",
        Cmd::WorkspaceQuery(_) => "workspace.query",
        Cmd::AgentStop(_) => "agent.stop",
        Cmd::AgentPrompt(_) => "agent.prompt",
        Cmd::AgentSetMode(_) => "agent.set_mode",
        Cmd::AgentSetModel(_) => "agent.set_model",
        Cmd::AgentSetConfig(_) => "agent.set_config",
        Cmd::AgentCancelTurn(_) => "agent.cancel_turn",
        Cmd::TerminalOpen(_) => "terminal.open",
        Cmd::TerminalInput(_) => "terminal.input",
        Cmd::TerminalResize(_) => "terminal.resize",
        Cmd::TerminalSubscribe(_) => "terminal.subscribe",
        Cmd::ChatSubscribe(_) => "chat.subscribe",
        Cmd::FilesList(_) => "files.list",
        Cmd::FilesRead(_) => "files.read",
        Cmd::FilesWrite(_) => "files.write",
        Cmd::FilesWatch(_) => "files.watch",
        Cmd::GitDiff(_) => "git.diff",
        Cmd::GitStatus(_) => "git.status",
        Cmd::GitLog(_) => "git.log",
        Cmd::WorktreeCreate(_) => "worktree.create",
        Cmd::WorktreeRemove(_) => "worktree.remove",
        Cmd::ApprovalResolve(_) => "approval.resolve",
        Cmd::MeshPost(_) => "mesh.post",
        Cmd::AgentList(_) => "agent.list",
        Cmd::AgentKinds(_) => "agent.kinds",
        Cmd::UsageReport(_) => "usage.report",
        Cmd::Enroll(_) => "enroll",
        Cmd::TaskUpdate(_) => "task.update",
        Cmd::TaskReviewRead(_) => "task.review.read",
        Cmd::TaskReviewDecide(_) => "task.review.decide",
        Cmd::TaskDispatch(_) => "task.dispatch",
        Cmd::BoardCall(_) => "board.call",
        Cmd::BoardJoin(_) => "board.join",
        Cmd::DeliverTaskHandoff(_) => agora_protocol::handshake::TASK_HANDOFF_V1,
        Cmd::DeliverTaskAcceptanceNotice(_) => agora_protocol::handshake::TASK_ACCEPTANCE_NOTICE_V1,
        Cmd::NodePolicyGet(_) => "node.policy.get",
        Cmd::GrantCreate(_) => "grant.create",
        Cmd::GrantList(_) => "grant.list",
        Cmd::GrantRevoke(_) => "grant.revoke",
        Cmd::DeviceRegister(_) => "device.register",
        Cmd::DeviceList(_) => "device.list",
        Cmd::DeviceEndorse(_) => "device.endorse",
        Cmd::DeviceRevoke(_) => "device.revoke",
        Cmd::DeviceAskApproval(_) => "device.ask_approval",
        // ADR-0065: the pairing messages exist in the schema; no node code handles them yet, so they are refused as unsupported.
        Cmd::PairOpen(_) => "pair.open",
        Cmd::PairClose(_) => "pair.close",
        Cmd::PairStatus(_) => "pair.status",
        Cmd::PairApprove(_) => "pair.approve",
        Cmd::PairDeny(_) => "pair.deny",
        Cmd::PairRequest(_) => "pair.request",
        Cmd::PairReveal(_) => "pair.reveal",
        // ADR-0088: open, close and list are answered by `execute`; a connection (`PreviewConnect`) only on a dynamic stream, in
        // `handle_request`, so `execute` never sees one.
        Cmd::PreviewOpen(_) => "preview.open",
        Cmd::PreviewClose(_) => "preview.close",
        Cmd::PreviewList(_) => "preview.list",
        // ADR-0085: renewal is asked of the hub, on the machine's own connection; a node never receives it (refused as unsupported).
        Cmd::Renew(_) => "enroll.renew",
        Cmd::PreviewConnect(_) => "preview.connect",
        // ADR-0119: the cross-machine helper messages exist in the schema; the node does not offer `mesh.spawn.remote` yet, so they are
        // refused as a missing capability.
        Cmd::HelperStart(_) => "helper.start",
        Cmd::HelperStartResult(_) => "helper.start_result",
        Cmd::HelperFollow(_) => "helper.follow",
        Cmd::HelperRelease(_) => "helper.release",
        // ADR-0082: only the local control socket answers it (in `handle_request`); anywhere else it is refused as unsupported.
        Cmd::ControlAuth(_) => "control.auth",
        // ADR-0113 decision 6: the hub answers these itself and never forwards them; a node refuses them as unsupported.
        Cmd::ThemeCatalogList(_) => "theme_catalog.list",
        Cmd::ThemeCatalogGet(_) => "theme_catalog.get",
        // ADR-0114: plugins and their grants are the hub's; a node never receives them (refused as unsupported).
        Cmd::PluginList(_) => "plugin.list",
        Cmd::PluginFetch(_) => "plugin.fetch",
        Cmd::PluginGrantList(_) => "plugin.grant_list",
        Cmd::PluginGrantSet(_) => "plugin.grant_set",
        Cmd::PluginGrantRemove(_) => "plugin.grant_remove",
        Cmd::PluginCatalogList(_) => "plugin_catalog.list",
        Cmd::PluginCatalogScreenshot(_) => "plugin_catalog.screenshot",
        Cmd::AcknowledgeTaskHandoff(_) => "task_handoff.acknowledge",
        Cmd::ShareItemPublish(_) => "share_item.publish",
        Cmd::ShareItemList(_) => "share_item.list",
        Cmd::ShareItemRemove(_) => "share_item.remove",
        Cmd::ShareItemGet(_) => "share_item.get",
        // ADR-0113 decision 6 (step 4): a person's settings are the hub's; a node never receives them (refused as unsupported).
        Cmd::UserSettingsGet(_) => "user_settings.get",
        Cmd::UserSettingsSet(_) => "user_settings.set",
        // ADR-0130: a project's notice settings and pages are the hub's; a node never receives them (refused as unsupported).
        Cmd::ProjectNoticesSettingsSet(_) => "project_notices.settings_set",
        Cmd::ProjectNoticesSettingsGet(_) => "project_notices.settings_get",
        Cmd::ProjectNoticesPage(_) => "project_notices.page",
        Cmd::PersonalNoticesPage(_) => "personal_notices.page",
        Cmd::TaskPickupSettingsSet(_) => "task_pickup.settings_set",
        Cmd::TaskPickupSettingsGet(_) => "task_pickup.settings_get",
        Cmd::TaskPickupEligibleSet(_) => "task_pickup.eligible_set",
    }
}

fn response(request_id: &str, r: Result<v1::CommandOk, Error>) -> v1::CommandResponse {
    let resp = v1::CommandResponse {
        request_id: request_id.to_string(),
        result: Some(match r {
            Ok(ok) => Res::Ok(ok),
            Err(e) => Res::Err(e.to_info()),
        }),
    };
    // F1680: an answer above the frame limit cannot be written (`send` fails) and the request would get no answer at all: it is
    // refused instead, and that refusal is what an idempotency key stores.
    if resp.encoded_len() > DEFAULT_MAX_PAYLOAD {
        let limit = i64::try_from(DEFAULT_MAX_PAYLOAD).unwrap_or(i64::MAX);
        let e = Error::new(ErrorCode::NodeResourceLimit)
            .with("resource", "response")
            .with("limit", limit);
        return v1::CommandResponse {
            request_id: request_id.to_string(),
            result: Some(Res::Err(e.to_info())),
        };
    }
    resp
}

/// A running control server. Dropping it stops accepting and removes the socket file.
pub struct ControlServer {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    path: PathBuf,
    /// ADR-0082: the control token file this server wrote, removed when it stops.
    token_file: Option<PathBuf>,
}

impl ControlServer {
    pub fn start(path: &Path, ctx: Arc<ControlContext>) -> io::Result<Self> {
        let listener = local_listen(path)?;
        // Non-blocking so the accept after the readiness wait below never waits (a client that left in between).
        listener.set_nonblocking(true)?;
        // After the bind, which holds the node's lock: a second node on the same home fails there and never replaces the token of the
        // running one. Before the accept loop, so every connection that is answered is checked against the token in the file.
        let token_file = match &ctx.control_token {
            Some((token, file)) => {
                token.write(file)?;
                Some(file.clone())
            }
            None => None,
        };
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("agora-control".into())
            .spawn(move || {
                while !stop2.load(Ordering::Acquire) {
                    // A readiness wait, not a sleep between tries (#958): the hub's routed subscriptions each open a connection, and
                    // a fixed poll made every one of them wait up to `POLL` before it was read. The stop is still seen within `POLL`,
                    // and at once when `Drop` wakes the wait.
                    match listener.accept_timeout(POLL) {
                        // The wake-up connection from `Drop`, or a client that came as the server stops: not served.
                        Ok(Some(_)) if stop2.load(Ordering::Acquire) => break,
                        Ok(Some(stream)) => {
                            let (ctx, stop) = (Arc::clone(&ctx), Arc::clone(&stop2));
                            let _ = std::thread::Builder::new()
                                .name("agora-control-conn".into())
                                .spawn(move || handle_connection(stream, &ctx, &stop));
                        }
                        Ok(None) => {}
                        // A failing accept (no descriptors left) must not spin: back off before the next try.
                        Err(_) => std::thread::sleep(POLL),
                    }
                }
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
            path: path.to_path_buf(),
            token_file,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ControlServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            // Best effort: wake the accept wait with a connection of our own, so stopping usually does not wait out `POLL`. Only while
            // the accept thread runs, so something drains the socket's queue (a Unix connect does not wait on a full one). The
            // connect can still take its time: on Windows a busy pipe makes it wait for a free instance up to 5 s (agora-platform's
            // `CONNECT_BUSY_LIMIT`, #974) before it fails; a busy pipe means a client is already there, which wakes the accept anyway.
            // The stop does not depend on it: the accept loop sees the flag within `POLL` either way.
            if !t.is_finished() {
                let _ = local_connect(&self.path);
            }
            let _ = t.join();
        }
        if let Some(f) = &self.token_file {
            let _ = std::fs::remove_file(f);
        }
    }
}

type SharedWriter = Arc<Mutex<LocalStream>>;

fn send(w: &SharedWriter, stream_id: u32, kind: u8, payload: Vec<u8>) -> io::Result<()> {
    let frame = Frame {
        stream_id,
        kind,
        seq: None,
        payload,
    };
    let bytes = frame
        .encode(DEFAULT_MAX_PAYLOAD)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "frame too large"))?;
    let mut g = w.lock().unwrap_or_else(|e| e.into_inner());
    g.write_all(&bytes)
}

fn handle_connection(stream: LocalStream, ctx: &Arc<ControlContext>, stop: &Arc<AtomicBool>) {
    let Ok(reader_side) = stream.try_clone() else {
        return;
    };
    let _ = reader_side.set_read_timeout(Some(POLL));
    let mut reader = reader_side;
    let writer: SharedWriter = Arc::new(Mutex::new(stream));
    let alive = Arc::new(AtomicBool::new(true));
    let mut decoder = Decoder::new(DEFAULT_MAX_PAYLOAD);
    let mut buf = vec![0u8; 16 * 1024];
    // ADR-0082: a node that requires the token answers nothing but `ControlAuth` until it succeeded on this connection.
    let mut authed = ctx.control_token.is_none();
    // ADR-0088: the relayed preview connections of this connection, by stream, for the frames the client sends on them.
    let mut previews: HashMap<u32, Arc<crate::preview_relay::Inbox>> = HashMap::new();
    'conn: while !stop.load(Ordering::Acquire) {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => decoder.push(&buf[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                continue
            }
            Err(_) => break,
        }
        loop {
            match decoder.next_frame() {
                Ok(Some(frame)) => {
                    if frame.kind == KIND_REQUEST {
                        if !handle_request(
                            &frame,
                            ctx,
                            &writer,
                            &alive,
                            stop,
                            &mut authed,
                            &mut previews,
                        ) {
                            break 'conn;
                        }
                    } else if authed
                        && frame.stream_id >= agora_protocol::frame::FIRST_DYNAMIC_STREAM
                    {
                        // ADR-0088: data, credit and the end of a relayed preview connection.
                        // The inbox stays registered until its connection is over (a new connection on the stream seals it first).
                        if let Some(inbox) = previews.get(&frame.stream_id) {
                            inbox.push(frame.kind, &frame.payload);
                        }
                    }
                }
                Ok(None) => break,
                Err(_) => break 'conn,
            }
        }
    }
    alive.store(false, Ordering::Release);
    for inbox in previews.values() {
        inbox.gone();
    }
    let _ = writer.lock().map(|w| w.shutdown());
}

/// Whether `cmd` may arrive on a dynamic stream (3+): the commands that open one (protocol.md, "Terminal relay", "Chat transcript
/// stream", `PreviewConnect`). Every other command belongs on stream 1, where the hub's commands pass the node's routed checks.
pub(crate) fn opens_stream(cmd: &Cmd) -> bool {
    matches!(
        cmd,
        Cmd::TerminalSubscribe(_) | Cmd::ChatSubscribe(_) | Cmd::PreviewConnect(_)
    )
}

fn handle_request(
    frame: &Frame,
    ctx: &Arc<ControlContext>,
    writer: &SharedWriter,
    alive: &Arc<AtomicBool>,
    stop: &Arc<AtomicBool>,
    authed: &mut bool,
    previews: &mut HashMap<u32, Arc<crate::preview_relay::Inbox>>,
) -> bool {
    let Ok(req) = v1::CommandRequest::decode(frame.payload.as_slice()) else {
        return true;
    };
    // ADR-0082. Before anything else, so not even a stored answer (`idempotency_key`) reaches a connection that has not proved itself.
    if let Some(Cmd::ControlAuth(a)) = &req.command {
        let ok = ctx
            .control_token
            .as_ref()
            .is_none_or(|(t, _)| t.verify(&a.token));
        let result = if ok {
            Ok(ok_empty())
        } else {
            Err(Error::new(ErrorCode::AuthUnauthenticated))
        };
        let resp = response(&req.request_id, result);
        let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
        *authed = ok;
        // A wrong token ends the connection: no second guess on it.
        return ok;
    }
    if !*authed {
        let resp = response(
            &req.request_id,
            Err(Error::new(ErrorCode::AuthUnauthenticated)),
        );
        let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
        return true;
    }
    // A dynamic stream carries only a command that opens one, and such a command needs a stream of its own (protocol.md, terminal
    // relay). Before the idempotency claim, so a refused request stores nothing.
    let dynamic = frame.stream_id >= agora_protocol::frame::FIRST_DYNAMIC_STREAM;
    let misplaced = match &req.command {
        Some(c) if opens_stream(c) => !dynamic,
        Some(_) => dynamic,
        None => dynamic,
    };
    if misplaced {
        let resp = response(&req.request_id, Err(invalid("stream_id")));
        let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
        return true;
    }
    // F1360: held until this attempt's answer is stored, so a retry with the same key waits for it instead of running again.
    let _claim = if req.idempotency_key.is_empty() {
        None
    } else {
        match ctx.claim(&req.idempotency_key) {
            Ok(claim) => Some(claim),
            Err(mut prev) => {
                // Same result, addressed to this attempt: the client matches responses by request id.
                prev.request_id.clone_from(&req.request_id);
                let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, prev.encode_to_vec());
                return true;
            }
        }
    };
    let Some(cmd) = &req.command else {
        let resp = response(&req.request_id, Err(invalid("command")));
        let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
        return true;
    };

    // Terminal subscriptions need the stream the request arrived on.
    if let Cmd::TerminalSubscribe(sub) = cmd {
        let outcome = subscribe(ctx, sub, frame.stream_id);
        let resp = response(
            &req.request_id,
            outcome.as_ref().map(|_| ok_empty()).map_err(Clone::clone),
        );
        let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
        if let Ok(Subscribed { history, snap, sub }) = outcome {
            let (writer, alive, stop) = (Arc::clone(writer), Arc::clone(alive), Arc::clone(stop));
            let stream_id = frame.stream_id;
            let _ = std::thread::Builder::new()
                .name("agora-control-term".into())
                .spawn(move || pump(&writer, stream_id, history, &snap, &sub, &alive, &stop));
        }
        return true;
    }

    // ADR-0088: one relayed connection to a preview forward, on the stream the request arrived on.
    if let Cmd::PreviewConnect(c) = cmd {
        previews.retain(|_, i| !i.finished());
        let outcome = match previews.get(&frame.stream_id) {
            // A stream still carrying a connection the client has not ended takes no second one.
            Some(old) if !old.peer_closed() => Err(invalid("stream_id")),
            old => {
                // The client ended the old one: sealed first, so none of its frames can follow on the stream once the new
                // connection is answered (review of d267e547).
                if let Some(old) = old {
                    old.seal();
                }
                previews.remove(&frame.stream_id);
                preview_connect(ctx, c, frame.stream_id, writer, alive, stop, previews)
            }
        };
        let (result, after) = match outcome {
            Ok((ok, after)) => (Ok(ok), Some(after)),
            Err(e) => (Err(e), None),
        };
        let _ = send(
            writer,
            STREAM_COMMANDS,
            KIND_RESPONSE,
            response(&req.request_id, result).encode_to_vec(),
        );
        // After the answer, so the stream's first frame never comes before it.
        if let Some(after) = after {
            after();
        }
        return true;
    }

    // A chat transcript: the snapshot, then every new entry, on the stream the request arrived on.
    if let Cmd::ChatSubscribe(sub) = cmd {
        let agent = AgentId::new(sub.agent_id.clone());
        let known = ctx.sup().list().iter().any(|v| v.id == agent);
        let outcome = if known {
            Ok(ctx.chat.follow(&agent))
        } else {
            Err(Error::new(ErrorCode::AgentNotFound).with("agent_id", sub.agent_id.as_str()))
        };
        let resp = response(
            &req.request_id,
            outcome.as_ref().map(|_| ok_empty()).map_err(Clone::clone),
        );
        let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
        if let Ok((entries, subscription)) = outcome {
            let (writer, alive, stop) = (Arc::clone(writer), Arc::clone(alive), Arc::clone(stop));
            let stream_id = frame.stream_id;
            let _ = std::thread::Builder::new()
                .name("agora-control-chat".into())
                .spawn(move || pump_chat(&writer, stream_id, entries, subscription, &alive, &stop));
        }
        return true;
    }

    let resp = response(&req.request_id, execute(ctx, cmd));
    if !req.idempotency_key.is_empty() {
        ctx.remember(&req.idempotency_key, &resp);
    }
    let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
    true
}

/// An accepted terminal subscription: the history frames the window asked for (ADR-0100), the snapshot they end at,
/// and the live output after it.
struct Subscribed {
    history: Vec<Vec<u8>>,
    snap: Snapshot,
    sub: OutputSubscription,
}

fn subscribe(
    ctx: &ControlContext,
    sub: &v1::TerminalSubscribe,
    stream_id: u32,
) -> Result<Subscribed, Error> {
    if stream_id < agora_protocol::frame::FIRST_DYNAMIC_STREAM {
        return Err(invalid("stream_id"));
    }
    if !sub.format.is_empty() && sub.format != "terminal.raw" {
        return Err(capability_missing(&sub.format));
    }
    let id = agent_of_terminal(&sub.terminal_id).ok_or_else(|| {
        Error::new(ErrorCode::AgentNotFound).with("agent_id", sub.terminal_id.as_str())
    })?;
    let guard = ctx.sup();
    let handle = guard.terminal(&id).ok_or_else(|| {
        Error::new(ErrorCode::AgentNotFound).with("agent_id", sub.terminal_id.as_str())
    })?;
    // ADR-0100: the window's count, capped by what the terminal keeps (and by the replay's byte cap).
    // Subscribed after the supervisor's lock is let go: copying and formatting a history must not hold up other commands.
    let lines = usize::try_from(sub.history_lines).unwrap_or(usize::MAX);
    let watch = handle.watch();
    drop(guard);
    let (history, snap, subscription) = watch.subscribe_with_history(lines);
    Ok(Subscribed {
        history,
        snap,
        sub: subscription,
    })
}

fn exit_payload(st: &agora_platform::ExitStatus) -> Vec<u8> {
    let code = st
        .code
        .or_else(|| st.signal.map(|s| -s))
        .unwrap_or(i32::MIN);
    code.to_le_bytes().to_vec()
}

/// The exit frame of a terminal that ended in a way this subscriber did not see.
fn unknown_exit_payload() -> Vec<u8> {
    i32::MIN.to_le_bytes().to_vec()
}

/// A terminal size as the resize frame carries it: columns, then rows, each a little-endian u16.
fn size_payload(s: agora_vt::Size) -> Vec<u8> {
    let mut p = s.cols.to_le_bytes().to_vec();
    p.extend_from_slice(&s.rows.to_le_bytes());
    p
}

fn pump(
    writer: &SharedWriter,
    stream: u32,
    history: Vec<Vec<u8>>,
    snap: &Snapshot,
    sub: &OutputSubscription,
    alive: &AtomicBool,
    stop: &AtomicBool,
) {
    // ADR-0100: the history the window asked for comes first, then the snapshot it ends at; each frame is let go once sent.
    for frame in history {
        if send(writer, stream, KIND_TERM_HISTORY, frame).is_err() {
            return;
        }
    }
    // Each repaint is followed by the size it was made at, so a client that paints the screen itself (rather than resizing the
    // agent to fit) knows how wide the program thinks its lines are.
    let repaint = |snap: &Snapshot| {
        send(writer, stream, KIND_TERM_SNAPSHOT, snap.to_ansi())
            .and_then(|()| send(writer, stream, KIND_TERM_RESIZE, size_payload(snap.size)))
    };
    if repaint(snap).is_err() {
        return;
    }
    while alive.load(Ordering::Acquire) && !stop.load(Ordering::Acquire) {
        let sent = match sub.recv_timeout(POLL) {
            Ok(Output::Data(b)) => send(writer, stream, KIND_TERM_DATA, b.to_vec()),
            Ok(Output::Resize(s)) => send(writer, stream, KIND_TERM_RESIZE, size_payload(s)),
            Ok(Output::Exited(st)) => {
                let _ = send(writer, stream, KIND_TERM_EXIT, exit_payload(&st));
                return;
            }
            // What was dropped can include the exit: a terminal that has ended says so after its last snapshot, and one that is
            // already gone (or a subscription that ends without its exit) gets the unknown exit, so the client still hears it ended.
            // F1500: always this subscription's own terminal, never the one a restart started for the agent since.
            Ok(Output::Lagged) => match sub.resync().map(|s| (s.exit, s)) {
                Some((None, s)) => repaint(&s),
                Some((Some(st), s)) => {
                    let _ = repaint(&s)
                        .and_then(|()| send(writer, stream, KIND_TERM_EXIT, exit_payload(&st)));
                    return;
                }
                None => {
                    let _ = send(writer, stream, KIND_TERM_EXIT, unknown_exit_payload());
                    return;
                }
            },
            Err(RecvTimeoutError::Timeout) => Ok(()),
            Err(RecvTimeoutError::Disconnected) => {
                let _ = send(writer, stream, KIND_TERM_EXIT, unknown_exit_payload());
                return;
            }
        };
        if sent.is_err() {
            return;
        }
    }
}

fn pump_chat(
    writer: &SharedWriter,
    stream: u32,
    entries: Vec<v1::ChatEntry>,
    subscription: crate::chat::ChatSubscription,
    alive: &AtomicBool,
    stop: &AtomicBool,
) {
    let snapshot = v1::ChatSnapshot { entries };
    if send(writer, stream, KIND_CHAT_SNAPSHOT, snapshot.encode_to_vec()).is_err() {
        return;
    }
    while alive.load(Ordering::Acquire) && !stop.load(Ordering::Acquire) {
        match subscription.recv_timeout(POLL) {
            Ok(e) => {
                if send(writer, stream, KIND_CHAT_ENTRY, e.encode_to_vec()).is_err() {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            // The follower was dropped: the transcript changed faster than this client read it (ADR-0090). The stream is ended
            // explicitly (a close frame), never left silent, so the client (and the uplink relay in front of it) subscribes again and
            // gets the ring as a fresh snapshot instead of keeping a transcript with a hole in it.
            Err(RecvTimeoutError::Disconnected) => {
                let _ = send(writer, stream, STREAM_CLOSE, Vec::new());
                return;
            }
        }
    }
}

/// A blocking client for the control socket (used by the CLI and tests).
/// Writes frames on a control connection ([`Client::writer`]).
pub struct FrameWriter(LocalStream);

impl FrameWriter {
    pub fn send(&mut self, frame: &Frame) -> io::Result<()> {
        let bytes = frame
            .encode(DEFAULT_MAX_PAYLOAD)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "frame too large"))?;
        self.0.write_all(&bytes)
    }
}

pub struct Client {
    stream: LocalStream,
    decoder: Decoder,
    next_request: u64,
    /// Frames that arrived while waiting for a response (terminal output).
    pub pending: VecDeque<Frame>,
}

impl Client {
    /// Opens the node's control socket. When the token file beside the socket holds a token (a node that confines agents on Linux
    /// requires it, ADR-0082) it is presented first, so every caller keeps its own contract; a node that does not know the command (an
    /// older one) or does not require the token carries on. `PermissionDenied` when the node refuses the token.
    pub fn connect(path: &Path) -> io::Result<Self> {
        let mut c = Self::open(path)?;
        let mut tried = None;
        loop {
            let Some(token) =
                crate::control_token::read_token(&crate::control_token::token_path(path))
            else {
                return Ok(c);
            };
            if tried.as_ref() == Some(&token) {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "the node refused the control token",
                ));
            }
            match c.call(Cmd::ControlAuth(v1::ControlAuth {
                token: token.clone(),
            }))? {
                Ok(_) => return Ok(c),
                Err(e) if e.code == ErrorCode::AuthUnauthenticated.as_str() => {
                    // A node starting at this moment may not have replaced the file yet: once more, on a new connection, if the
                    // file changed since.
                    tried = Some(token);
                    c = Self::open(path)?;
                }
                // A node that does not know the command: no token needed.
                Err(_) => return Ok(c),
            }
        }
    }

    /// Opens the socket and presents no token, as a client that does not know the token (an old one, a script, a confined agent) does. A
    /// node that requires the token answers every command but `ControlAuth` with `auth.unauthenticated`; tests use this to prove it.
    pub fn connect_unauthenticated(path: &Path) -> io::Result<Self> {
        Self::open(path)
    }

    fn open(path: &Path) -> io::Result<Self> {
        let stream = local_connect(path)?;
        Ok(Self {
            stream,
            decoder: Decoder::new(DEFAULT_MAX_PAYLOAD),
            next_request: 1,
            pending: VecDeque::new(),
        })
    }

    /// The connection itself, for a caller that carries its bytes on (`agora node stdio`). Whatever was proved at connect stays proved.
    pub fn into_stream(self) -> LocalStream {
        self.stream
    }

    /// A second handle for writing from another thread (for example forwarding keystrokes).
    pub fn writer(&self) -> io::Result<RequestWriter> {
        Ok(RequestWriter {
            stream: Arc::new(Mutex::new(self.stream.try_clone()?)),
            next_request: Arc::new(AtomicU64::new(1_000_000)),
        })
    }

    /// Send a command on the commands stream and wait for its response.
    pub fn call(&mut self, cmd: Cmd) -> io::Result<Result<v1::CommandOk, v1::ErrorInfo>> {
        self.call_on(STREAM_COMMANDS, cmd)
    }

    /// Like [`call`](Self::call), sending the request on `stream_id` (opens a terminal stream for
    /// `TerminalSubscribe`).
    pub fn call_on(
        &mut self,
        stream_id: u32,
        cmd: Cmd,
    ) -> io::Result<Result<v1::CommandOk, v1::ErrorInfo>> {
        self.call_full(stream_id, "", cmd)
    }

    /// Like [`call`](Self::call) with an idempotency key: a retry with the same key gets the first response
    /// and does not repeat the effect.
    pub fn call_with_key(
        &mut self,
        key: &str,
        cmd: Cmd,
    ) -> io::Result<Result<v1::CommandOk, v1::ErrorInfo>> {
        self.call_full(STREAM_COMMANDS, key, cmd)
    }

    fn call_full(
        &mut self,
        stream_id: u32,
        key: &str,
        cmd: Cmd,
    ) -> io::Result<Result<v1::CommandOk, v1::ErrorInfo>> {
        let id = self.next_request;
        self.next_request += 1;
        let req = v1::CommandRequest {
            request_id: id.to_string(),
            idempotency_key: key.to_string(),
            command: Some(cmd),
            target_node: String::new(),
        };
        self.send_request(stream_id, &req)?;
        loop {
            // From the wire, not `pending`: frames set aside below must not be read back in this loop.
            let frame = self.read_wire_frame(None)?.ok_or_else(|| {
                io::Error::new(io::ErrorKind::UnexpectedEof, "node closed the connection")
            })?;
            if frame.stream_id == STREAM_COMMANDS && frame.kind == KIND_RESPONSE {
                let resp = v1::CommandResponse::decode(frame.payload.as_slice())
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
                if resp.request_id == id.to_string() {
                    return match resp.result {
                        Some(Res::Ok(ok)) => Ok(Ok(ok)),
                        Some(Res::Err(e)) => Ok(Err(e)),
                        None => Err(io::Error::new(io::ErrorKind::InvalidData, "empty response")),
                    };
                }
            } else {
                self.pending.push_back(frame);
            }
        }
    }

    /// Sends a request as it is (keeping its request id and idempotency key) and waits for its answer, up to `limit`.
    pub fn request(
        &mut self,
        req: &v1::CommandRequest,
        limit: Duration,
    ) -> io::Result<v1::CommandResponse> {
        self.request_on(STREAM_COMMANDS, req, limit)
    }

    /// Like [`request`](Self::request), sending on `stream_id` (a dynamic stream for `TerminalSubscribe`). Frames that
    /// arrive before the answer are kept in `pending`.
    pub fn request_on(
        &mut self,
        stream_id: u32,
        req: &v1::CommandRequest,
        limit: Duration,
    ) -> io::Result<v1::CommandResponse> {
        self.send_request(stream_id, req)?;
        let end = std::time::Instant::now() + limit;
        loop {
            let left = end.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "no answer in time"));
            }
            let Some(frame) = self.read_wire_frame(Some(left))? else {
                continue;
            };
            if frame.stream_id == STREAM_COMMANDS && frame.kind == KIND_RESPONSE {
                let resp = v1::CommandResponse::decode(frame.payload.as_slice())
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
                if resp.request_id == req.request_id {
                    return Ok(resp);
                }
            } else {
                self.pending.push_back(frame);
            }
        }
    }

    /// A second handle on this connection for writing frames from another thread while this one reads (ADR-0088: the hub link's
    /// preview bridge writes what the hub sends while it reads what the node sends).
    pub fn frame_writer(&self) -> io::Result<FrameWriter> {
        Ok(FrameWriter(self.stream.try_clone()?))
    }

    /// Sends one frame that is not a request on `stream_id`: the data, credit and end of a relayed preview connection (ADR-0088).
    pub fn send_frame(&mut self, stream_id: u32, kind: u8, payload: Vec<u8>) -> io::Result<()> {
        let bytes = Frame {
            stream_id,
            kind,
            seq: None,
            payload,
        }
        .encode(DEFAULT_MAX_PAYLOAD)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "frame too large"))?;
        self.stream.write_all(&bytes)
    }

    fn send_request(&mut self, stream_id: u32, req: &v1::CommandRequest) -> io::Result<()> {
        let bytes = Frame {
            stream_id,
            kind: KIND_REQUEST,
            seq: None,
            payload: req.encode_to_vec(),
        }
        .encode(DEFAULT_MAX_PAYLOAD)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "request too large"))?;
        self.stream.write_all(&bytes)
    }

    /// Next frame: from the pending queue, else from the socket. `Ok(None)` when the timeout passed;
    /// `Err(UnexpectedEof)` when the node closed the connection.
    pub fn read_frame(&mut self, timeout: Option<Duration>) -> io::Result<Option<Frame>> {
        if let Some(f) = self.pending.pop_front() {
            return Ok(Some(f));
        }
        self.read_wire_frame(timeout)
    }

    /// Next frame from the socket only (never from `pending`).
    fn read_wire_frame(&mut self, timeout: Option<Duration>) -> io::Result<Option<Frame>> {
        self.stream.set_read_timeout(timeout)?;
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            match self.decoder.next_frame() {
                Ok(Some(f)) => return Ok(Some(f)),
                Ok(None) => {}
                Err(e) => return Err(io::Error::new(io::ErrorKind::InvalidData, e.to_string())),
            }
            match self.stream.read(&mut buf) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "node closed the connection",
                    ))
                }
                Ok(n) => self.decoder.push(&buf[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(None)
                }
                Err(e) => return Err(e),
            }
        }
    }
}

/// Fire-and-forget request sender for a [`Client`] connection (responses are read by the client).
pub struct RequestWriter {
    stream: Arc<Mutex<LocalStream>>,
    next_request: Arc<AtomicU64>,
}

impl RequestWriter {
    pub fn send(&self, cmd: Cmd) -> io::Result<()> {
        let id = self.next_request.fetch_add(1, Ordering::SeqCst);
        let req = v1::CommandRequest {
            request_id: id.to_string(),
            idempotency_key: String::new(),
            command: Some(cmd),
            target_node: String::new(),
        };
        let bytes = Frame {
            stream_id: STREAM_COMMANDS,
            kind: KIND_REQUEST,
            seq: None,
            payload: req.encode_to_vec(),
        }
        .encode(DEFAULT_MAX_PAYLOAD)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "request too large"))?;
        let mut g = self.stream.lock().unwrap_or_else(|e| e.into_inner());
        g.write_all(&bytes)
    }
}

#[cfg(test)]
mod resolve_tests {
    use super::*;

    fn entries(list: &[(&str, &str)]) -> Vec<ProjectEntry> {
        list.iter()
            .map(|(id, name)| ProjectEntry {
                id: (*id).into(),
                name: (*name).into(),
                root: PathBuf::from("/x"),
            })
            .collect()
    }

    #[test]
    fn an_id_beats_a_name_and_a_shared_name_is_refused() {
        let c = entries(&[("a", "b"), ("b", "a"), ("c", "same"), ("d", "same")]);
        assert_eq!(resolve_in(&c, "a").map(|p| p.id.as_str()).ok(), Some("a"));
        assert_eq!(resolve_in(&c, "b").map(|p| p.id.as_str()).ok(), Some("b"));
        assert!(resolve_in(&c, "same").is_err());
        assert!(resolve_in(&c, "nope").is_err());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod idempotency_tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "git {args:?}");
    }

    /// Whether `sh` (the test agent) can be found on `PATH`, as in `crates/agora/tests/cli.rs`.
    fn sh_on_path() -> bool {
        std::env::var_os("PATH").is_some_and(|p| {
            std::env::split_paths(&p).any(|d| d.join("sh").is_file() || d.join("sh.exe").is_file())
        })
    }

    fn agent_of(r: io::Result<Result<v1::CommandOk, v1::ErrorInfo>>) -> String {
        match r {
            Ok(Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::AgentStart(s)),
            })) => s.agent_id,
            other => panic!("not a start: {other:?}"),
        }
    }

    #[test]
    fn a_retry_that_overlaps_its_first_attempt_waits_for_its_answer() {
        // Audit F1360: the cache was checked before and filled after the command ran, so a retry on another connection while the first
        // attempt still ran (a client that timed out and reconnected) ran it again. Gated: the supervisor lock holds the first attempt
        // inside `execute` (it has taken its name number, `names`); the retry is sent; then the lock is let go.
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
            return;
        }
        // The test agent is `sh` (#972): Git for Windows puts it on PATH only with its `usr\bin`.
        if !sh_on_path() {
            crate::log_line!("skipped: no `sh` on PATH (on Windows, add Git's usr\\bin to PATH)");
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-ctl-idem-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let mut sup = Supervisor::new(crate::supervisor::SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        });
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let ctx = Arc::new(ControlContext::new(
            Arc::new(Mutex::new(sup)),
            vec![ProjectEntry {
                id: "p".into(),
                name: "proj".into(),
                root: repo,
            }],
            dir.join("worktrees"),
            "n".into(),
            None,
            None,
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        ));
        let sock = dir.join("c.sock");
        let server = ControlServer::start(&sock, Arc::clone(&ctx)).unwrap();
        let attempt = |sock: PathBuf| {
            std::thread::spawn(move || {
                let mut c = Client::connect(&sock).unwrap();
                let start = Cmd::AgentStart(v1::AgentStart {
                    kind: "shell".into(),
                    ..Default::default()
                });
                c.call_with_key("k", start)
            })
        };
        let names_reach = |want: u64, limit: Duration| {
            let end = Instant::now() + limit;
            while ctx.names.load(Ordering::SeqCst) < want {
                if Instant::now() >= end {
                    return false;
                }
                std::thread::yield_now();
            }
            true
        };
        let held = ctx.supervisor.lock().unwrap();
        let first = attempt(sock.clone());
        assert!(
            names_reach(1, Duration::from_secs(20)),
            "the first attempt never ran"
        );
        let retry = attempt(sock.clone());
        // Unfixed, the retry reaches `execute` too; fixed, it waits for the first answer and this times out.
        let _ = names_reach(2, Duration::from_secs(3));
        drop(held);
        let (a, b) = (
            agent_of(first.join().unwrap()),
            agent_of(retry.join().unwrap()),
        );
        let started = ctx.sup().list();
        for v in &started {
            let _ = ctx.sup().stop(&v.id);
        }
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(started.len(), 1, "the retry started a second agent");
        assert_eq!(a, b, "both attempts get the one answer");
    }

    /// ADR-0108: a node with a ledger and a saving chat board, its transcript writer running.
    struct Forgetting {
        ctx: ControlContext,
        ledger: Arc<crate::ledger::Ledger>,
        store: Arc<crate::transcript::Store>,
        stop: Arc<AtomicBool>,
        writer: Option<JoinHandle<()>>,
        dir: PathBuf,
    }

    impl Forgetting {
        fn new(
            tag: &str,
            sup: Supervisor,
            projects: Vec<ProjectEntry>,
            ledger: crate::ledger::Ledger,
            dir: PathBuf,
        ) -> Self {
            let data = dir.join("data");
            let store = Arc::new(crate::transcript::Store::new(
                &data,
                crate::transcript::Limits::default(),
                None,
            ));
            let chat = Arc::new(crate::chat::ChatBoard::saving(Arc::clone(&store)));
            let stop = Arc::new(AtomicBool::new(false));
            let writer = crate::transcript::spawn_writer(
                Arc::clone(&chat),
                Box::new(|_: &[String]| HashMap::new()),
                Arc::clone(&stop),
            )
            .unwrap();
            let ledger = Arc::new(ledger);
            let ctx = ControlContext::new(
                Arc::new(Mutex::new(sup)),
                projects,
                dir.join(format!("worktrees-{tag}")),
                "n".into(),
                None,
                None,
                None,
                chat,
            )
            .with_ledger(Arc::clone(&ledger));
            Self {
                ctx,
                ledger,
                store,
                stop,
                writer,
                dir,
            }
        }

        /// The agent's two files, written as a node that ran it left them.
        fn files(&self, agent: &str) -> (PathBuf, PathBuf) {
            let path = self.store.path(agent).unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"{\"format\":\"chat-transcript\",\"version\":1}\n").unwrap();
            let earlier = path.with_file_name(format!("{agent}.earlier.jsonl"));
            std::fs::write(&earlier, b"{}\n").unwrap();
            (path, earlier)
        }

        fn forget(&self, agent: &str) -> Result<v1::CommandOk, Error> {
            execute(
                &self.ctx,
                &Cmd::AgentForget(v1::AgentForget {
                    agent_id: agent.into(),
                }),
            )
        }
    }

    impl Drop for Forgetting {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            if let Some(w) = self.ctx.chat.wake() {
                w.notify();
            }
            if let Some(w) = self.writer.take() {
                let _ = w.join();
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn bare_supervisor() -> Supervisor {
        Supervisor::new(crate::supervisor::SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        })
    }

    fn forget_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("agora-ctl-forget-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn started(id: &str) -> v1::event::Body {
        v1::event::Body::AgentStarted(v1::AgentStarted {
            agent_id: id.into(),
            project_id: "p".into(),
            node_id: "n".into(),
            worktree_id: "/wt/x".into(),
            kind: "fake".into(),
            level: 2,
            ..Default::default()
        })
    }

    /// ADR-0108: forgetting an interrupted agent removes both of its files, empties its ring and drops its Resume offer; a batch the
    /// writer had not written yet never brings the file back.
    /// ADR-0119 schema step: the cross-machine helper requests are named but not offered, so each is refused as `mesh.spawn.remote`.
    #[test]
    fn the_cross_machine_helper_requests_wait_for_their_capability() {
        let dir = forget_dir("helpers");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let n = Forgetting::new("helpers", bare_supervisor(), Vec::new(), ledger, dir);
        for cmd in [
            Cmd::HelperStart(v1::HelperStart::default()),
            Cmd::HelperStartResult(v1::HelperStartResult::default()),
            Cmd::HelperFollow(v1::HelperFollow::default()),
            Cmd::HelperRelease(v1::HelperRelease::default()),
        ] {
            let e = execute(&n.ctx, &cmd).unwrap_err();
            assert_eq!(e.code, ErrorCode::ProtocolCapabilityMissing, "{cmd:?}");
            assert_eq!(
                e.params.get("capability"),
                Some(&agora_protocol::ParamValue::Str(
                    agora_protocol::handshake::MESH_SPAWN_REMOTE.into()
                ))
            );
        }
    }

    #[test]
    fn a_forget_removes_the_conversation_and_the_resume_offer() {
        use agora_adapters::host::ChatItem;
        let dir = forget_dir("ok");
        let data = dir.join("data");
        let ledger = crate::ledger::Ledger::open(&data, 1).unwrap();
        ledger.observe(&started("agent-3"), 1);
        drop(ledger);
        // The node started again: agent-3 is interrupted, offered for Resume.
        let ledger = crate::ledger::Ledger::open(&data, 20).unwrap();
        assert!(ledger.get("agent-3").is_some_and(|e| e.interrupted()));
        let n = Forgetting::new("ok", bare_supervisor(), Vec::new(), ledger, dir);
        let (path, earlier) = n.files("agent-3");
        let id = AgentId::new("agent-3");
        n.ctx
            .chat
            .push_item(&id, &ChatItem::Text("not written yet".into()), 30);
        assert!(!n.ctx.chat.snapshot(&id).is_empty());

        let r = n.forget("agent-3");
        assert!(r.is_ok(), "{r:?}");
        assert!(!path.exists(), "the conversation is gone");
        assert!(!earlier.exists(), "the earlier session's too");
        assert!(n.ctx.chat.snapshot(&id).is_empty(), "the ring is empty");
        assert!(n.ledger.get("agent-3").is_none());
        assert!(n.ledger.interrupted().is_empty(), "no longer offered");
        let resume = execute(
            &n.ctx,
            &Cmd::AgentResume(v1::AgentResume {
                agent_id: "agent-3".into(),
                ..Default::default()
            }),
        );
        assert_eq!(
            resume.err().map(|e| e.code),
            Some(ErrorCode::AgentNotInterrupted)
        );
        // Longer than a batch interval: nothing writes the file again.
        std::thread::sleep(crate::transcript::BATCH_INTERVAL * 2);
        assert!(!path.exists(), "no later batch brings it back");
        // Forgetting it again, or an agent this node never knew, is fine and touches nothing.
        assert!(n.forget("agent-3").is_ok());
        assert!(n.forget("agent-77").is_ok());
    }

    /// ADR-0108: the node decides from its own state: an agent that runs as far as its ledger knows (whatever the hub thinks) is
    /// refused with `agent.running`, and nothing of it is touched.
    #[test]
    fn a_forget_of_an_agent_the_ledger_holds_as_running_is_refused_and_touches_nothing() {
        use agora_adapters::host::ChatItem;
        let dir = forget_dir("ledger-running");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        ledger.observe(&started("agent-2"), 1);
        let n = Forgetting::new("lr", bare_supervisor(), Vec::new(), ledger, dir);
        let (path, earlier) = n.files("agent-2");
        let id = AgentId::new("agent-2");
        n.ctx
            .chat
            .push_item(&id, &ChatItem::Text("hello".into()), 2);
        let e = n.forget("agent-2").unwrap_err();
        assert_eq!(e.code, ErrorCode::AgentRunning);
        assert!(path.exists() && earlier.exists());
        assert_eq!(n.ctx.chat.snapshot(&id).len(), 1);
        assert!(n.ledger.get("agent-2").is_some());
    }

    /// ADR-0108: an agent the supervisor runs is refused, its file kept; once it is stopped the forget goes through.
    #[test]
    fn a_forget_of_a_running_agent_is_refused_until_it_has_stopped() {
        if !agora_platform::PTY_SUPPORTED || !sh_on_path() {
            return;
        }
        let dir = forget_dir("running");
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let mut sup = bare_supervisor();
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let projects = vec![ProjectEntry {
            id: "p".into(),
            name: "proj".into(),
            root: repo,
        }];
        let n = Forgetting::new(
            "run",
            sup,
            projects,
            crate::ledger::Ledger::in_memory(),
            dir,
        );
        let started = execute(
            &n.ctx,
            &Cmd::AgentStart(v1::AgentStart {
                kind: "shell".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
            panic!("not a start");
        };
        let (path, _) = n.files(&s.agent_id);
        let e = n.forget(&s.agent_id).unwrap_err();
        assert_eq!(e.code, ErrorCode::AgentRunning);
        assert!(path.exists());
        n.ctx.sup().stop(&AgentId::new(&s.agent_id)).unwrap();
        assert!(n.forget(&s.agent_id).is_ok());
        assert!(!path.exists());
    }

    #[test]
    fn f346_agent_start_sends_prompt_to_terminal() {
        if !agora_platform::PTY_SUPPORTED || !sh_on_path() {
            return;
        }
        let dir = forget_dir("f346-start-prompt");
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let mut sup = bare_supervisor();
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let projects = vec![ProjectEntry {
            id: "p".into(),
            name: "proj".into(),
            root: repo,
        }];
        let n = Forgetting::new(
            "f346",
            sup,
            projects,
            crate::ledger::Ledger::in_memory(),
            dir.clone(),
        );
        let started = execute(
            &n.ctx,
            &Cmd::AgentStart(v1::AgentStart {
                kind: "shell".into(),
                prompt: "echo f346-ok".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
            panic!("not a start");
        };
        let id = AgentId::new(&s.agent_id);
        // The prompt reached the program: its output is on the terminal (the shell echoes the line, then runs it).
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let ran = loop {
            let screen = n
                .ctx
                .sup()
                .terminal(&id)
                .map(|t| t.snapshot().lines.join("\n"))
                .unwrap_or_default();
            if screen.lines().any(|l| l.trim() == "f346-ok") || std::time::Instant::now() > end {
                break screen;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        assert!(
            ran.lines().any(|l| l.trim() == "f346-ok"),
            "the prompt never ran:\n{ran}"
        );
        n.ctx.sup().stop(&id).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0108: a resume that read the agent's ledger entry before a forget dropped it is refused when it takes the supervisor's lock
    /// (`agent.not_interrupted`), so it never brings back an agent whose conversation the forget removed. The resume is held at the
    /// lock while the forget's ledger change is made (as `forget_agent` makes it, under that lock).
    #[test]
    fn a_resume_that_read_the_entry_before_a_forget_is_refused() {
        if !agora_platform::PTY_SUPPORTED || !sh_on_path() {
            return;
        }
        let dir = forget_dir("race");
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let project = git::discover_checkout(&repo).unwrap().project.to_string();
        let data = dir.join("data");
        let ledger = crate::ledger::Ledger::open(&data, 1).unwrap();
        ledger.observe(
            &v1::event::Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-6".into(),
                project_id: project,
                node_id: "n".into(),
                worktree_id: repo.to_string_lossy().into_owned(),
                kind: "shell".into(),
                level: 1,
                ..Default::default()
            }),
            1,
        );
        drop(ledger);
        let ledger = crate::ledger::Ledger::open(&data, 20).unwrap();
        let mut sup = bare_supervisor();
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let n = Arc::new(Forgetting::new("race", sup, Vec::new(), ledger, dir));
        let held = n.ctx.supervisor.lock().unwrap();
        let resuming = {
            let n = Arc::clone(&n);
            // "Start again" (a new session), so no session of the kind's own is needed.
            std::thread::spawn(move || resume_agent(&n.ctx, "agent-6", true, false))
        };
        // Long enough for the resume to have read the entry and checked the folder, and to wait for the lock.
        std::thread::sleep(Duration::from_millis(1500));
        assert!(n.ledger.forget("agent-6"));
        drop(held);
        let r = resuming.join().unwrap();
        let running: Vec<AgentId> = n.ctx.sup().list().into_iter().map(|v| v.id).collect();
        for id in &running {
            let _ = n.ctx.sup().stop(id);
        }
        assert_eq!(
            r.err().map(|e| e.code),
            Some(ErrorCode::AgentNotInterrupted)
        );
        assert!(running.is_empty(), "nothing was brought back: {running:?}");
    }

    /// ADR-0108: an id that is not a plain name is refused before anything is touched.
    #[test]
    fn a_forget_with_an_invalid_id_is_refused_and_touches_nothing() {
        let dir = forget_dir("invalid");
        let n = Forgetting::new(
            "inv",
            bare_supervisor(),
            Vec::new(),
            crate::ledger::Ledger::in_memory(),
            dir,
        );
        let (path, _) = n.files("x");
        for bad in ["", "../x", "a/b", "x.earlier", "x y"] {
            let e = n.forget(bad).unwrap_err();
            assert_eq!(e.code, ErrorCode::ProtocolInvalidMessage, "{bad:?}");
        }
        assert!(path.exists());
    }

    /// F1500: a subscriber that fell behind a process that crashed is resynced from that process's terminal, never repainted with the
    /// screen of the process the restart started since (it gets the unknown exit: the crashed terminal is gone).
    ///
    /// The lag is made by output the subscribers never read. On Unix a 6 MB flood does it; through ConPTY that flood took minutes on a
    /// Windows runner (#1176), but a pseudoconsole hands its output over in many small chunks, so a few seconds of output fill the
    /// subscriber queue there.
    #[test]
    fn a_lagged_subscriber_of_a_crashed_process_is_never_repainted_with_the_restarted_one() {
        if !agora_platform::PTY_SUPPORTED
            || !agora_platform::LOCAL_SOCKETS_SUPPORTED
            || !sh_on_path()
        {
            return;
        }
        let dir = forget_dir("f1500");
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        // Quoted and with forward slashes, so `sh` reads the same folder on every platform.
        let d = format!("'{}'", dir.to_string_lossy().replace('\\', "/"));
        // First run: waits for `go`, floods (more than 256 chunks, so a subscriber that reads nothing lags), then crashes. The
        // restarted run prints a marker and stays. Unix: 6 MB, in chunks of at most 16 KiB. Windows: 8 s of output, since the
        // pseudoconsole sends what changed on its screen tens of times a second.
        let flood = if std::env::consts::OS == "windows" {
            "timeout 8 yes 0123456789abcdef"
        } else {
            "yes 0123456789abcdef | head -c 6000000"
        };
        let script = format!(
            "if [ -f {d}/second ]; then echo NEWPROC; exec cat; fi; : > {d}/second; \
             until [ -f {d}/go ]; do sleep 0.02; done; {flood}; exit 3"
        );
        let manifest = format!(
            "kind = \"crashy\"\ndisplay_name = \"C\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\", \"-c\", '''{script}''']\n"
        );
        let mut sup = bare_supervisor();
        sup.register(agora_adapters::Manifest::parse(&manifest).unwrap());
        let projects = vec![ProjectEntry {
            id: "p".into(),
            name: "proj".into(),
            root: repo,
        }];
        let n = Forgetting::new(
            "f1500",
            sup,
            projects,
            crate::ledger::Ledger::in_memory(),
            dir.clone(),
        );
        let started = execute(
            &n.ctx,
            &Cmd::AgentStart(v1::AgentStart {
                kind: "crashy".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
            panic!("not a start");
        };
        let id = AgentId::new(&s.agent_id);
        let req = v1::TerminalSubscribe {
            terminal_id: terminal_id_of(&id),
            ..Default::default()
        };
        // Two subscribers of the first process, neither reading: one relayed before the restart, one after it.
        let control = subscribe(&n.ctx, &req, 3).unwrap();
        let case = subscribe(&n.ctx, &req, 5).unwrap();
        std::fs::write(dir.join("go"), b"").unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let ev = n.ctx.sup().tick(Instant::now());
            if ev
                .iter()
                .any(|e| matches!(e, SupervisorEvent::Exited { .. }))
            {
                break;
            }
            assert!(Instant::now() < deadline, "the first process never ended");
            std::thread::sleep(Duration::from_millis(10));
        }

        // Runs `pump` for one subscription on this thread and returns the frames it wrote.
        let relay = |s: &Subscribed, stream: u32| -> Vec<Frame> {
            // The case needs a subscriber that fell behind: say so instead of relaying (and blocking on) a queue that did not
            // overflow on this platform. Looking does not take the lag away.
            assert_eq!(
                s.sub.recv_timeout(Duration::ZERO),
                Ok(Output::Lagged),
                "the subscriber did not fall behind"
            );
            let sock = dir.join(format!("p{stream}.sock"));
            let listener = local_listen(&sock).unwrap();
            let mut client = local_connect(&sock).unwrap();
            let served = listener.accept().unwrap();
            let writer: SharedWriter = Arc::new(Mutex::new(served));
            let (alive, stop) = (AtomicBool::new(true), AtomicBool::new(false));
            pump(&writer, stream, Vec::new(), &s.snap, &s.sub, &alive, &stop);
            let _ = writer.lock().map(|w| w.shutdown());
            drop(writer);
            let mut bytes = Vec::new();
            let _ = client.read_to_end(&mut bytes);
            let mut dec = Decoder::new(DEFAULT_MAX_PAYLOAD);
            dec.push(&bytes);
            let mut frames = Vec::new();
            while let Ok(Some(f)) = dec.next_frame() {
                frames.push(f);
            }
            frames
        };
        let has = |p: &[u8], m: &[u8]| p.windows(m.len()).any(|w| w == m);
        let describe = |frames: &[Frame]| -> String {
            frames
                .iter()
                .map(|f| match f.kind {
                    KIND_TERM_SNAPSHOT if has(&f.payload, b"NEWPROC") => {
                        "snapshot(next process)".to_string()
                    }
                    KIND_TERM_SNAPSHOT => "snapshot".to_string(),
                    KIND_TERM_RESIZE => "resize".to_string(),
                    KIND_TERM_DATA => "data".to_string(),
                    KIND_TERM_EXIT => format!(
                        "exit({})",
                        i32::from_le_bytes(f.payload[..4].try_into().unwrap())
                    ),
                    k => format!("kind{k}"),
                })
                .collect::<Vec<_>>()
                .join(", ")
        };

        // Lagged, its terminal ended and not restarted yet: the unknown exit, nothing of another process.
        let frames = relay(&control, 3);
        let ok = frames.last().is_some_and(|f| f.kind == KIND_TERM_EXIT)
            && !frames.iter().any(|f| has(&f.payload, b"NEWPROC"));
        assert!(ok, "{}", describe(&frames));

        // The restart starts the next process (its screen shows the marker) before this subscriber is relayed.
        let ev = n.ctx.sup().tick(Instant::now() + Duration::from_secs(3600));
        assert!(
            ev.iter()
                .any(|e| matches!(e, SupervisorEvent::Started { .. })),
            "no restart: {ev:?}"
        );
        let deadline = Instant::now() + Duration::from_secs(30);
        while !n
            .ctx
            .sup()
            .terminal(&id)
            .is_some_and(|h| h.snapshot().lines.iter().any(|l| l.contains("NEWPROC")))
        {
            assert!(
                Instant::now() < deadline,
                "the restarted process printed nothing"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let frames = relay(&case, 5);
        let _ = n.ctx.sup().stop(&id);
        assert_eq!(
            describe(&frames),
            "snapshot, resize, exit(-2147483648)",
            "nothing of the next process"
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod accept_tests {
    use super::*;

    fn server(name: &str) -> (ControlServer, PathBuf) {
        // Short: Unix socket paths are limited to about 100 bytes.
        let dir = std::env::temp_dir().join(format!("agora-ctl-acc-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sup = Supervisor::new(crate::supervisor::SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        });
        let ctx = Arc::new(ControlContext::new(
            Arc::new(Mutex::new(sup)),
            Vec::new(),
            dir.join("worktrees"),
            "n".into(),
            None,
            None,
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        ));
        let sock = dir.join("c.sock");
        (ControlServer::start(&sock, ctx).unwrap(), dir)
    }

    fn list(c: &mut Client) {
        let r = c
            .call(Cmd::ProjectList(v1::ProjectList::default()))
            .unwrap();
        assert!(r.is_ok(), "{r:?}");
    }

    fn p95(mut v: Vec<Duration>) -> Duration {
        v.sort();
        v[(v.len() * 95).div_ceil(100) - 1]
    }

    #[test]
    fn a_new_connection_is_served_without_waiting_for_a_poll() {
        // #958: the accept loop slept 100 ms after every empty try, so a command on a new connection (the uplink opens one for each
        // subscription the hub routes) waited 0-100 ms before it was read: p95 about 95 ms. Measured against the same command on a
        // connection already open, so a slow runner moves both and only the accept wait is left in the difference.
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let (server, dir) = server("new");
        let sock = server.path().to_path_buf();
        let mut kept = Client::connect(&sock).unwrap();
        list(&mut kept);
        let (mut open, mut new) = (Vec::new(), Vec::new());
        for _ in 0..60 {
            let t = Instant::now();
            list(&mut kept);
            open.push(t.elapsed());
            let t = Instant::now();
            let mut c = Client::connect(&sock).unwrap();
            list(&mut c);
            new.push(t.elapsed());
        }
        let (open, new) = (p95(open), p95(new));
        drop(kept);
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            new < open + Duration::from_millis(40),
            "a new connection p95 {new:?}, an open one p95 {open:?}"
        );
    }

    #[test]
    fn stopping_the_server_ends_its_accept_thread_at_once() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let mut took = Vec::new();
        for round in 0..10 {
            let (server, dir) = server(&format!("stop{round}"));
            let sock = server.path().to_path_buf();
            list(&mut Client::connect(&sock).unwrap());
            let t = Instant::now();
            drop(server);
            took.push(t.elapsed());
            // The thread has ended and dropped the listener: nothing answers any more.
            assert!(
                Client::connect(&sock).is_err(),
                "a stopped server still accepts"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
        // Woken rather than waiting out the poll (that took 0-100 ms, about 50 ms in the middle; woken it is under a millisecond
        // here). Generous for a loaded runner.
        let mut sorted = took.clone();
        sorted.sort();
        assert!(
            sorted[sorted.len() / 2] < Duration::from_millis(50),
            "{took:?}"
        );
        assert!(p95(took.clone()) < Duration::from_secs(2), "{took:?}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod answer_size_tests {
    use super::*;

    fn code_of(r: &v1::CommandResponse) -> (String, Vec<(String, String)>) {
        match &r.result {
            Some(Res::Err(e)) => (
                e.code.clone(),
                e.params
                    .iter()
                    .map(|(k, v)| (k.clone(), format!("{v:?}")))
                    .collect(),
            ),
            other => panic!("not an error: {other:?}"),
        }
    }

    #[test]
    fn an_answer_above_the_frame_limit_is_refused_not_dropped() {
        // Audit F1680: an answer that encodes above the frame limit could not be written, the write's error was dropped and the
        // request got no answer at all (a `files.list` of a big folder; `Client::call` then waits for good). Gated by order: a
        // connection's requests are served one after the other, so the small request's answer must come after the big one's.
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-ctl-size-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sup = Supervisor::new(crate::supervisor::SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        });
        let ctx = Arc::new(ControlContext::new(
            Arc::new(Mutex::new(sup)),
            vec![ProjectEntry {
                id: "p".into(),
                // The project list answer is then above the 1 MiB frame limit.
                name: "n".repeat(DEFAULT_MAX_PAYLOAD + 1),
                root: dir.clone(),
            }],
            dir.join("worktrees"),
            "n".into(),
            None,
            None,
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        ));
        let sock = dir.join("c.sock");
        let server = ControlServer::start(&sock, ctx).unwrap();
        let mut c = Client::connect(&sock).unwrap();
        let w = c.writer().unwrap();
        w.send(Cmd::ProjectList(v1::ProjectList {})).unwrap();
        w.send(Cmd::AgentList(v1::AgentList::default())).unwrap();
        let mut order = Vec::new();
        let mut big = None;
        while order.last().map(String::as_str) != Some("1000001") {
            let f = c
                .read_frame(Some(Duration::from_secs(60)))
                .unwrap()
                .expect("no answer to agent.list");
            if f.stream_id == STREAM_COMMANDS && f.kind == KIND_RESPONSE {
                let r = v1::CommandResponse::decode(f.payload.as_slice()).unwrap();
                if r.request_id == "1000000" {
                    big = Some(r.clone());
                }
                order.push(r.request_id);
            }
        }
        assert_eq!(order, ["1000000", "1000001"], "the big answer was dropped");
        let (code, params) = code_of(&big.unwrap());
        assert_eq!(code, "node.resource_limit");
        assert!(
            params
                .iter()
                .any(|(k, v)| k == "resource" && v.contains("response")),
            "{params:?}"
        );
        // With an idempotency key: the refusal is what is stored, and a retry gets it too (addressed to the retry).
        for id in ["7", "8"] {
            let r = c
                .request(
                    &v1::CommandRequest {
                        request_id: id.into(),
                        idempotency_key: "k".into(),
                        command: Some(Cmd::ProjectList(v1::ProjectList {})),
                        target_node: String::new(),
                    },
                    Duration::from_secs(60),
                )
                .unwrap();
            assert_eq!(r.request_id, id);
            assert_eq!(code_of(&r).0, "node.resource_limit");
        }
        drop(c);
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f397_is_git_dir_case_insensitive() {
        assert!(is_git_dir(".git/config"));
        assert!(is_git_dir(".GIT/HEAD"));
        assert!(is_git_dir("sub/.Git/config"));
        assert!(!is_git_dir("src/main.rs"));
        // The spellings Windows opens the same folder by (review of round 10): trailing dots and spaces, and a stream.
        assert!(is_git_dir("sub/.git./config"));
        assert!(is_git_dir("sub/.git /config"));
        assert!(is_git_dir(".git::$INDEX_ALLOCATION/config"));
        assert!(is_git_dir(".GIT. ./HEAD"));
        assert!(!is_git_dir(".github/workflows/ci.yml"));
        assert!(!is_git_dir(".gitignore"));
    }
}
