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
//! Retried requests (same `idempotency_key`) get the stored response and do not repeat their effect. The answers are kept in memory; that a
//! message to an agent was taken is known over a restart too ([`message_keys`]).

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
use crate::files::is_git_component;
use crate::folder_place::Place;
use crate::git;
use crate::supervisor::{
    Prepared, StartRequest, Submit, Supervisor, SupervisorError, SupervisorEvent,
};
use crate::terminal::{Output, OutputSubscription, Snapshot};

mod actions;
mod bound_delivery;
mod bound_prompt;
mod bound_receipts;
mod bound_terminal;
mod client;
mod execute;
mod flow;
mod hub_flow_give;
mod hub_give;
mod hub_transfer;
mod message_keys;
mod one_run;
pub(crate) mod pausing;
mod server;
mod sessions;
mod sign_in;
mod team;
mod transfer;

use actions::*;
pub(crate) use actions::{preview_changed, run_moved};
pub(crate) use flow::{
    flow_task_dispatch, free_agents, pinned_hold, pinned_state, supervisor_run,
    withdraw_flow_gives, withdraw_flow_task_gives, FlowRounds,
};
pub(crate) use hub_flow_give::hub_flow_dispatch;
pub(crate) use hub_give::hub_leader_dispatch;
pub(crate) use hub_transfer::{hub_leader_transfer_dispatch, hub_leader_transfer_probe};
pub(crate) use team::{
    leader_task_dispatch, take_back_project_gives, withdraw_ended_gives, withdraw_leader_gives,
};
pub(crate) use transfer::{leader_task_transfer, ControlPrompts};
// Only the supervisor's tests call it from outside.
#[cfg(test)]
pub(crate) use actions::record_always_answer;
pub use client::{Client, RequestWriter};
pub(crate) use execute::continuing_project;
#[cfg(test)]
pub(crate) use execute::resume_agent_by_person;
use execute::*;
pub(crate) use execute::{resume_agent, resume_agent_as, NOT_COVERED};
pub(crate) use server::opens_stream;
use server::*;
pub use server::{ControlServer, FrameWriter};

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

/// t-10929: what a manifest reload read, so the next one can tell whether anything changed.
#[derive(PartialEq)]
struct ManifestsSeen {
    files: Vec<(PathBuf, u64, Option<std::time::SystemTime>)>,
    rules: Option<crate::manifests::rule_updates::Kept>,
}

/// Everything a connection handler needs.
pub struct ControlContext {
    pub supervisor: Arc<Mutex<Supervisor>>,
    /// t-5867: the supervisor's terminals, so input and size never take its lock ([`Supervisor::terminals`]).
    terminals: Arc<crate::terminal::Terminals>,
    pub projects: Vec<ProjectEntry>,
    pub worktree_root: PathBuf,
    pub node_id: String,
    pub events: Option<Arc<EventSink>>,
    pub mesh: Option<Arc<crate::mesh_server::MeshServer>>,
    pub approvals: Option<Arc<crate::approvals::NodeApprovals>>,
    /// ADR-0200 layer 1: the agents' open permission questions: a decision on one goes to its waiting hook, and a key or a prompt
    /// into the agent's terminal ends it. `None`: no question is ever open here.
    pub(crate) hook_asks: Option<Arc<crate::hook_ask::HookAsks>>,
    /// ADR-0190 Amendment C: the version 3 hosts' open approval cards ([`Self::with_host_asks`]).
    pub(crate) host_asks: Option<Arc<crate::host_ask::HostAsks>>,
    default_login: Option<crate::accounts::DefaultLoginProbe>,
    pub(crate) local_review_grants: Option<Arc<crate::grants::Grants>>,
    bound_receipts: bound_receipts::Receipts,
    #[cfg(test)]
    bound_terminal_timing: bound_terminal::TestTiming,
    /// ADR-0150: each live agent's own session files, for `AgentLastReply`. `None`: the command is a missing capability.
    reply_files: Option<Arc<crate::last_reply::ReplyFiles>>,
    /// ADR-0168: a terminal agent's conversation, read from the same files for its Chat view. `None`: `chat.subscribe` answers a
    /// terminal agent with an empty conversation, as before.
    pub(crate) terminal_chats: Option<Arc<crate::terminal_chat::TerminalChats>>,
    github_actions: Option<crate::github::actions::Preparer>,
    /// ADR-0142: installing agent programs from the node's own signed list. `None`: the three commands are a missing capability.
    installs: Option<Arc<crate::agent_installs::Installs>>,
    /// ADR-0166: running an agent's own updater. `None`: the two commands are a missing capability.
    self_updates: Option<Arc<crate::self_updates::SelfUpdates>>,
    agent_versions: Option<Arc<crate::agent_versions::AgentVersions>>,
    /// ADR-0067 Amendment A3: the node's side of a signed turn on or off of a way in.
    pub(crate) remote_access: Option<Arc<crate::remote_access::Service>>,
    pub(crate) remote_proxy: Option<Arc<crate::remote_proxy::Service>>,
    /// ADR-0171: new folders and clones from the Start an agent dialog. `None`: the three commands are a missing capability.
    clones: Option<Arc<crate::clones::Clones>>,
    /// ADR-0210: the node's data folder, with the owner's policy and what the machine does after a pause. `None`: the four commands of a pause
    /// are a missing capability.
    pauses_data: Option<PathBuf>,
    /// ADR-0172: connecting a project's GitHub through the machine's own `gh` login. `None`: not offered here.
    gh_connect: Option<crate::github::connect::GhConnect>,
    /// Transcripts of agents without a terminal (ADR-0038).
    pub chat: Arc<crate::chat::ChatBoard>,
    directories: Mutex<crate::directory::Bindings>,
    /// Where the agent manifests live; read again before agents are listed or started.
    manifests_dir: Option<PathBuf>,
    /// ADR-0117 Amendment A: `<AGORA_HOME>` when the owner's `manifests.updates` is on, so each reload checks the kept detection-rule
    /// list again (one that ran out since leaves the built-in rules); `None`: off.
    rule_updates: Option<PathBuf>,
    /// t-10929: what the last reload that loaded everything cleanly read, so the next one with nothing changed reads nothing again.
    /// Held while a reload loads, so two starts at once load once.
    manifests_seen: Mutex<Option<ManifestsSeen>>,
    /// t-17716: the answer of `AgentKinds`, which looks for every kind's program on the disk: one look at a time, shared by those who
    /// waited for it.
    kinds_run: one_run::OneRun<Vec<v1::AgentKind>>,
    /// ADR-0057: agents that start agents; decisions on their requests come through `ApprovalResolve`.
    spawn: Option<Arc<crate::spawn::Spawner>>,
    /// Set after an agent starts: the node's Git watcher then checks its folder at once instead of on its next round.
    git_wake: Option<Arc<crate::nudge::Nudge>>,
    /// t-14105: the folders whose changes a client asked for; the Git watcher goes on reading them every round.
    git_asked: Arc<crate::git_rest::Asked>,
    /// From receipt of a status or diff request, including folder checks.
    git_time: Duration,
    /// An explicit status request can notice that Git works again before the watcher's next retry.
    pub(crate) git_paused: Arc<AtomicBool>,
    /// ADR-0060: the session ledger, which holds the agents `agent.resume` can bring back. `None`: nothing can be resumed.
    ledger: Option<Arc<crate::ledger::Ledger>>,
    /// t-13898: the helpers a start's own resume refused because their parent did not run; a parent put back readies its own.
    pub(crate) parked_helpers: Option<Arc<crate::parked_helpers::ParkedHelpers>>,
    /// ADR-0080: the owner's policy `files.show_secret`; off unless the policy file says `true`.
    show_secret: bool,
    /// ADR-0082: when set, a connection must present it (`ControlAuth`) before any other command is answered.
    control_token: Option<(crate::control_token::ControlToken, PathBuf)>,
    names: AtomicU64,
    seen: Mutex<IdempotencyCache>,
    /// t-13602: the messages to agents taken before a restart. `None`: known in memory only.
    message_keys: Option<Mutex<message_keys::MessageKeys>>,
    /// Signalled when an attempt claimed in `seen.running` ends (F1360).
    settled: Condvar,
    /// ADR-0104 O2: set when the node is stopping; from then on no command is run (its connections, local and the hub's, outlive the
    /// accept loop for a moment), so nothing new reaches an adapter the stop is letting go.
    stopping: Option<Arc<AtomicBool>>,
    /// ADR-0104 O2: commands being run now, so a node that stops can let them record what they did first ([`Self::commands_running`]).
    running: AtomicU64,
    /// ADR-0088: the preview forwards. Without [`Self::with_previews`] none of the node's own ports is known beyond the probe.
    pub previews: Arc<crate::preview::Previews>,
    /// t-606: the pending sign-ins of ACP agents. `None`: a start that needs signing in is refused as before, and `AgentSignIn` is a
    /// missing capability.
    pub(crate) sign_ins: Option<Arc<crate::sign_ins::SignIns>>,
    /// ADR-0196 (B): the agents' open offers and the data folder whose policy says whether they are offered. `None`: `OpenUrlTake` is a
    /// missing capability.
    pub(crate) open_urls: Option<(Arc<Mutex<crate::open_url::Offers>>, PathBuf)>,
    /// ADR-0196 (D2): the browsers the node said are in its agents' trees. `None`: `BrowserClose` is a missing capability.
    pub(crate) browsers: Option<Arc<Mutex<crate::browser_notice::Browsers>>>,
    /// ADR-0019 Amendment A (t-601): this node's updates from its hub. `None`: `NodeUpdate` is a missing capability.
    pub(crate) updates: Option<Arc<crate::updates::Updates>>,
    /// ADR-0156 slice 1 (t-2154): the owner's quota groups for this machine. `None` (the policy's `quota.share_to_projects` is off):
    /// `QuotaGroupSet` and `QuotaGroupClear` are a missing capability.
    pub(crate) quota_groups: Option<Arc<crate::quota_groups::QuotaGroups>>,
    /// ADR-0156 slice 3 (t-3205 S8b, T119): the projects with a checkpoint probe running now; at most one per project, so a hub
    /// cannot keep more than one git look per project going on this node.
    pub(crate) probes: Mutex<HashSet<String>>,
    /// ADR-0156 slice 3 (t-3205 S4b): a transfer's target fetches the checkpoint its checkout lacks (the policy's `task.checkpoint_fetch`
    /// is on), within the fetch's bounds. `None`: the look reads only what the checkout holds.
    checkpoint_fetch: Option<Arc<crate::git::CheckpointFetch>>,
    /// The context itself, once shared ([`Self::shared`]): a sign-in runs on a thread of its own and starts the agent again with it.
    me: std::sync::OnceLock<std::sync::Weak<ControlContext>>,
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
    running: HashMap<String, Attempt>,
}

/// A first attempt that runs ([`ControlContext::repeat_goes_on`]).
#[derive(Default)]
struct Attempt {
    /// Its prompt has its place on the agent's input line.
    placed: bool,
    /// A repeat waits for its answer off its connection's reader.
    waited: bool,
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
        let terminals = supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .terminals();
        Self {
            supervisor,
            terminals,
            projects,
            directories: Mutex::new(crate::directory::Bindings::load(
                worktree_root.join(crate::directory::BINDINGS_FILE),
            )),
            worktree_root,
            node_id,
            events,
            mesh,
            approvals,
            default_login: None,
            local_review_grants: None,
            bound_receipts: bound_receipts::Receipts::default(),
            #[cfg(test)]
            bound_terminal_timing: bound_terminal::TestTiming::default(),
            reply_files: None,
            terminal_chats: None,
            chat,
            names: AtomicU64::new(0),
            manifests_dir: None,
            rule_updates: None,
            manifests_seen: Mutex::new(None),
            kinds_run: one_run::OneRun::default(),
            spawn: None,
            git_wake: None,
            git_asked: Default::default(),
            git_time: git::WINDOW_GIT_TIME,
            git_paused: Arc::default(),
            ledger: None,
            parked_helpers: None,
            show_secret: false,
            control_token: None,
            stopping: None,
            running: AtomicU64::new(0),
            previews: Arc::new(crate::preview::Previews::new(Vec::new())),
            github_actions: None,
            installs: None,
            hook_asks: None,
            host_asks: None,
            self_updates: None,
            agent_versions: None,
            remote_access: None,
            remote_proxy: None,
            clones: None,
            pauses_data: None,
            gh_connect: None,
            seen: Mutex::new(IdempotencyCache::default()),
            message_keys: None,
            settled: Condvar::new(),
            sign_ins: None,
            open_urls: None,
            browsers: None,
            updates: None,
            quota_groups: None,
            probes: Mutex::new(HashSet::new()),
            checkpoint_fetch: None,
            me: std::sync::OnceLock::new(),
        }
    }

    #[must_use]
    pub(crate) fn with_local_review_grants(mut self, grants: Arc<crate::grants::Grants>) -> Self {
        self.local_review_grants = Some(grants);
        self
    }

    /// t-13602: a message to an agent sent again after this machine restarted is not typed twice (`<data>/message-keys.log`).
    #[must_use]
    pub(crate) fn with_message_keys(mut self, data: &Path) -> Self {
        self.message_keys = Some(Mutex::new(message_keys::MessageKeys::open(
            data,
            crate::daemon::now_ms(),
        )));
        self
    }

    /// ADR-0149: enables signed default-login queries for this node.
    #[must_use]
    pub(crate) fn with_default_login(
        mut self,
        data: PathBuf,
        grants: Arc<crate::grants::Grants>,
    ) -> Self {
        self.default_login = Some(crate::accounts::DefaultLoginProbe::new(data, grants));
        self
    }

    /// t-606: keeps the starts of ACP agents nobody signed in as pending sign-ins ([`crate::sign_ins`]).
    #[must_use]
    /// t-6016: whether `project` is this node's, for the owner's team and transfer commands: a project it was started with
    /// (`node_projects`), one its own board has, or one the owner confirmed a folder of here (a project its agents were launched in from
    /// a chosen folder, ADR-0052, whose node has no `node_projects`). Compared folded (ADR-0115). The commands' other checks (the
    /// ledger's project for the agent, its first run, its live run) are unchanged.
    pub(crate) fn has_project(&self, project: &str) -> bool {
        let folded = agora_core::fold_project_id(project);
        self.projects
            .iter()
            .any(|p| agora_core::fold_project_id(&p.id) == folded)
            || self
                .mesh
                .as_ref()
                .is_some_and(|m| m.board_writes_project(project))
            || self
                .directories
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .has_project(&folded)
    }

    /// ADR-0150: answers `AgentLastReply` from the session files the supervision thread keeps in `files`.
    pub fn with_reply_files(mut self, files: Arc<crate::last_reply::ReplyFiles>) -> Self {
        // ADR-0168: the Chat view of a terminal agent reads the same files, while someone watches it.
        let chats =
            crate::terminal_chat::TerminalChats::new(Arc::clone(&self.chat), Arc::clone(&files));
        crate::terminal_chat::TerminalChats::spawn_ticker(&chats);
        self.terminal_chats = Some(chats);
        self.reply_files = Some(files);
        self
    }

    pub fn with_sign_ins(mut self, sign_ins: Arc<crate::sign_ins::SignIns>) -> Self {
        self.sign_ins = Some(sign_ins);
        self
    }

    /// ADR-0019 Amendment A (t-601): this node takes `NodeUpdate`, from the hub and the local socket alike, at a person's signature.
    pub fn with_updates(mut self, updates: Arc<crate::updates::Updates>) -> Self {
        self.updates = Some(updates);
        self
    }

    /// ADR-0156 slice 3 (t-3205 S4b): a transfer's target may fetch the checkpoint its checkout lacks (the policy's
    /// `task.checkpoint_fetch = on`). Set at start from the policy file only.
    #[must_use]
    pub fn with_checkpoint_fetch(mut self, on: bool, data_dir: PathBuf) -> Self {
        self.checkpoint_fetch =
            on.then(|| Arc::new(crate::git::CheckpointFetch::new().in_data_dir(data_dir)));
        self
    }

    /// ADR-0156 slice 1 (t-2154): this node takes the owner's signed quota groups (only while its `quota.share_to_projects` is on).
    pub fn with_quota_groups(mut self, groups: Arc<crate::quota_groups::QuotaGroups>) -> Self {
        self.quota_groups = Some(groups);
        self
    }

    /// The context, shared: what the control server and the uplink take. A context shared any other way runs no sign-in
    /// (`AgentSignIn` answers `internal`).
    pub fn shared(self) -> Arc<Self> {
        let me = Arc::new(self);
        let _ = me.me.set(Arc::downgrade(&me));
        me
    }

    /// This context as shared ([`Self::shared`]), for work that outlives the command that started it.
    pub(crate) fn me(&self) -> Option<Arc<Self>> {
        self.me.get().and_then(std::sync::Weak::upgrade)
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
    pub fn with_git_wake(mut self, wake: Arc<crate::nudge::Nudge>) -> Self {
        self.git_wake = Some(wake);
        self
    }

    /// t-14105: where a client's question for a folder's changes is noted for the node's Git watcher.
    #[must_use]
    pub fn with_git_asked(mut self, asked: Arc<crate::git_rest::Asked>) -> Self {
        self.git_asked = asked;
        self
    }

    /// ADR-0057: who handles decisions on `agent.start` requests and stopping an agent's helpers.
    #[must_use]
    pub fn with_spawner(mut self, spawn: Arc<crate::spawn::Spawner>) -> Self {
        self.spawn = Some(spawn);
        self
    }

    /// t-6413: the node's session ledger, for the mail resume's second guard (`daemon::workers::mail_resume_round`).
    pub(crate) fn ledger(&self) -> Option<&Arc<crate::ledger::Ledger>> {
        self.ledger.as_ref()
    }

    /// ADR-0060: the session ledger `agent.resume` reads.
    #[must_use]
    pub fn with_ledger(mut self, ledger: Arc<crate::ledger::Ledger>) -> Self {
        self.ledger = Some(ledger);
        self
    }

    /// t-13898: the helpers that wait for their parent after the start ([`crate::parked_helpers`]).
    #[must_use]
    pub(crate) fn with_parked_helpers(
        mut self,
        parked: Arc<crate::parked_helpers::ParkedHelpers>,
    ) -> Self {
        self.parked_helpers = Some(parked);
        self
    }

    /// ADR-0088: the node's preview forwards (the daemon makes them with the places its own ports are written).
    #[must_use]
    pub fn with_previews(mut self, previews: Arc<crate::preview::Previews>) -> Self {
        self.previews = previews;
        self
    }

    /// ADR-0196 (B): answers `OpenUrlTake` from `offers` while the policy in `data` sends opens to the window.
    #[must_use]
    pub fn with_open_urls(
        mut self,
        offers: Arc<Mutex<crate::open_url::Offers>>,
        data: PathBuf,
    ) -> Self {
        self.open_urls = Some((offers, data));
        self
    }

    /// ADR-0196 (D2): answers `BrowserClose` from the browsers the node said.
    #[must_use]
    pub fn with_browsers(mut self, browsers: Arc<Mutex<crate::browser_notice::Browsers>>) -> Self {
        self.browsers = Some(browsers);
        self
    }

    /// ADR-0143; ADR-0146: `receipts` is the hub link's record of whether the hub agreed on `github.action-receipts.v1`.
    #[must_use]
    pub(crate) fn with_github_actions(
        mut self,
        data: PathBuf,
        stop: Arc<AtomicBool>,
        receipts: Arc<crate::quota_routes::HubAgreement>,
    ) -> Self {
        self.github_actions =
            Some(crate::github::actions::Preparer::new(data, stop).with_receipts(receipts));
        self
    }

    /// ADR-0142: the node's agent installs.
    #[must_use]
    pub fn with_installs(mut self, installs: Arc<crate::agent_installs::Installs>) -> Self {
        self.installs = Some(installs);
        self
    }

    /// ADR-0166: the node's runs of an agent's own updater.
    #[must_use]
    pub fn with_self_updates(mut self, updates: Arc<crate::self_updates::SelfUpdates>) -> Self {
        self.self_updates = Some(updates);
        self
    }

    pub(crate) fn with_remote_proxy(mut self, s: Arc<crate::remote_proxy::Service>) -> Self {
        self.remote_proxy = Some(s);
        self
    }

    pub(crate) fn with_remote_access(mut self, s: Arc<crate::remote_access::Service>) -> Self {
        self.remote_access = Some(s);
        self
    }

    pub(crate) fn with_agent_versions(
        mut self,
        versions: Arc<crate::agent_versions::AgentVersions>,
    ) -> Self {
        self.agent_versions = Some(versions);
        self
    }

    /// ADR-0171: the node's new folders and clones.
    #[must_use]
    pub fn with_clones(mut self, clones: Arc<crate::clones::Clones>) -> Self {
        self.clones = Some(clones);
        self
    }

    /// ADR-0210: a person may pause this machine's agents.
    #[must_use]
    pub fn with_pauses(mut self, data: &Path) -> Self {
        self.pauses_data = Some(data.to_path_buf());
        self
    }

    /// ADR-0172: the plan, connect and disconnect of a read-only GitHub binding, under the policy file at `policy` (read again at each
    /// command).
    #[must_use]
    pub fn with_gh_connect(mut self, data: &Path, policy: PathBuf) -> Self {
        self.gh_connect = Some(crate::github::connect::GhConnect::new(
            &self.node_id,
            data,
            Some(policy),
        ));
        self
    }

    /// t-19118: the projects the owner confirmed a folder of here by a start ([`crate::directory::Bindings::projects`]).
    pub(crate) fn confirmed_projects(&self) -> std::collections::BTreeSet<String> {
        self.directories
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .projects()
    }

    /// ADR-0172: the folders this node holds of `project`: a project it was started with, and folders the owner confirmed for it.
    pub(crate) fn project_folders(&self, project: &str) -> Vec<PathBuf> {
        let folded = agora_core::fold_project_id(project);
        let mut folders: Vec<PathBuf> = self
            .projects
            .iter()
            .filter(|p| agora_core::fold_project_id(&p.id) == folded)
            .map(|p| p.root.clone())
            .collect();
        folders.extend(
            self.directories
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .folders_of(&folded),
        );
        folders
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
            wake.give();
        }
    }

    /// ADR-0200 layer 1: the agents' open permission questions ([`Self::hook_asks`]).
    #[must_use]
    pub fn with_hook_asks(mut self, asks: Arc<crate::hook_ask::HookAsks>) -> Self {
        self.hook_asks = Some(asks);
        self
    }

    /// ADR-0190 Amendment C: the version 3 hosts' open approval cards, whose decisions go to the host over the prompt's held
    /// connection ([`Self::host_asks`]).
    #[must_use]
    pub fn with_host_asks(mut self, asks: Arc<crate::host_ask::HostAsks>) -> Self {
        self.host_asks = Some(asks);
        self
    }

    /// Makes the node read its manifest folder again before it lists or starts agents.
    #[must_use]
    pub fn with_manifests_dir(mut self, dir: PathBuf) -> Self {
        self.manifests_dir = Some(dir);
        self
    }

    /// ADR-0117 Amendment A: the `<AGORA_HOME>` whose kept detection-rule list each reload checks again (`None`: the policy is off).
    #[must_use]
    pub fn with_rule_updates(mut self, home: Option<PathBuf>) -> Self {
        self.rule_updates = home;
        self
    }

    /// Registers manifests added or changed since the node started (a kind whose file was deleted stays until restart). A file
    /// that does not parse is skipped; `agora doctor` names it.
    ///
    /// t-10929: only when something changed since the last reload: a folder file's name, size or modified time, or the kept
    /// detection-rule list (checked again each time, so one that ran out since still leaves the built-in rules). Every kind used to
    /// be parsed again and its detectors built under the supervisor's lock before each start: 12 ms of a release start, 4.6 ms of it
    /// holding the lock, and about 90% of a debug start's time under load. A load with a problem (a file that cannot be read or does
    /// not parse, a rule entry not used) is not remembered, so the next reload tries again, as every reload did before. The detectors
    /// are built before the supervisor's lock is taken. Whether it loaded.
    fn reload_manifests(&self) -> bool {
        let Some(dir) = &self.manifests_dir else {
            return false;
        };
        let seen = ManifestsSeen {
            files: crate::manifests::folder_stamp(dir),
            rules: self.rule_updates.as_ref().map(|home| {
                crate::manifests::rule_updates::kept(true, home, crate::grants::now_ms())
            }),
        };
        let mut last = self
            .manifests_seen
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if last.as_ref() == Some(&seen) {
            return false;
        }
        let (found, problems) =
            crate::daemon::load_manifests(dir, seen.rules.as_ref().and_then(|k| k.list()));
        let prepared: Vec<_> = found
            .into_iter()
            .map(crate::supervisor::PreparedKind::new)
            .collect();
        {
            let mut sup = self.sup();
            for p in prepared {
                sup.register_prepared(p);
            }
        }
        *last = problems.is_empty().then_some(seen);
        true
    }

    /// t-13780 (ADR-0089): an agent the supervisor does not have, because it ended or was interrupted before this node started, whose
    /// conversation is on the disk. Asked only after the grants and the limits let the command through, and from the ledger alone: an
    /// agent it does not name (never had, forgotten) is unknown whatever file lies there. A terminal agent has none. Gives when the
    /// agent first started: what the file holds from before that is another agent's, of a ledger that was removed.
    pub(crate) fn ended_chat(&self, agent_id: &str) -> Option<u64> {
        let entry = self.ledger.as_ref().and_then(|l| l.get(agent_id))?;
        if !(entry.ended || entry.interrupted()) {
            return None;
        }
        let adapter = self.sup().adapter_kind(&entry.kind);
        // A kind this node no longer has: only an adapter agent's conversation is ever saved.
        adapter
            .unwrap_or_else(|| self.chat.saved(&AgentId::new(agent_id)))
            .then_some(entry.started_at_ms)
    }

    pub(crate) fn sup(&self) -> MutexGuard<'_, Supervisor> {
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
            if !c.running.contains_key(key) {
                c.running.insert(key.to_string(), Attempt::default());
                return Ok(Claim { ctx: self, key });
            }
            c = self.settled.wait(c).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// The attempt with `key` has its place on the agent's input line.
    fn placed(&self, key: &str) {
        let mut c = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(run) = c.running.get_mut(key) {
            run.placed = true;
        }
        drop(c);
        self.settled.notify_all();
    }

    /// For a repeat of a prompt that runs: whether the commands behind it on its connection may go on before its answer. Only once the
    /// first attempt has its place, so they stay behind it, and only for one repeat of a key: any other holds its connection, as a
    /// repeat always did, so a key sent again and again starts no pile of threads. `false` at once when no attempt runs.
    fn repeat_goes_on(&self, key: &str) -> bool {
        let mut c = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            match c.running.get_mut(key) {
                None => return false,
                Some(run) if run.placed => return !std::mem::replace(&mut run.waited, true),
                Some(_) => {}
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
        Cmd::AgentPromptBound(_) => "agent.prompt_bound",
        Cmd::AgentPromptBoundStatus(_) => "agent.prompt_bound_status",
        Cmd::TeamRoleSet(_) => "team.role_set",
        Cmd::SpecialistRequest(_) => "team.specialists",
        Cmd::TeamUnbind(_) => "team.unbind",
        Cmd::TeamGrantSet(_) => "team.grant_set",
        Cmd::TaskTransfer(_) => "task.transfer",
        Cmd::TaskCheckpointProbe(_) => "task.checkpoint_probe",
        Cmd::TeamStatement(_) => "team.statement",
        Cmd::TeamChatPost(_) => "team_chat.post",
        // ADR-0192: the hub's own, never forwarded to a node.
        Cmd::BroadcastPost(_) => "mesh.broadcast",
        // ADR-0157 Amendment B (t-6195): the hub's own record of a machine's folder, never forwarded to a node.
        Cmd::KnownFolderForget(_) => "known_folder.forget",
        Cmd::QuotaGroupSet(_) => "quota.group_set",
        Cmd::QuotaGroupClear(_) => "quota.group_clear",
        Cmd::ProjectQuotaSettingsSet(_) => "quota.project_settings_set",
        Cmd::ProjectQuotaSettingsGet(_) => "quota.project_settings_get",
        Cmd::ProjectQuotaViewGet(_) => "quota.view_get",
        Cmd::TaskRouteAdviceGet(_) => "quota.route_advice_get",
        Cmd::QuotaGroupsGet(_) => "quota.groups_get",
        Cmd::AgentSetMode(_) => "agent.set_mode",
        Cmd::AgentSetModel(_) => "agent.set_model",
        Cmd::AgentSetConfig(_) => "agent.set_config",
        Cmd::AgentCancelTurn(_) => "agent.cancel_turn",
        Cmd::TerminalOpen(_) => "terminal.open",
        Cmd::TerminalInput(_) => "terminal.input",
        Cmd::TerminalResize(_) => "terminal.resize",
        Cmd::TerminalSubscribe(_) => "terminal.subscribe",
        Cmd::ChatSubscribe(_) => "chat.subscribe",
        // ADR-0199 Amendment C: a picture of the conversation needs what the conversation needs.
        Cmd::ChatHistory(_)
        | Cmd::ChatEarlierHistory(_)
        | Cmd::TaskAnchorConversationRead(_)
        | Cmd::AgentImageRead(_) => "chat.history",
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
        Cmd::BoardJoinV2(_) | Cmd::BoardJoinCommit(_) => "board.join.v2",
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
        Cmd::Clipboard(_) => "clipboard",
        // ADR-0130: a project's notice settings and pages are the hub's; a node never receives them (refused as unsupported).
        Cmd::ProjectNoticesSettingsSet(_) => "project_notices.settings_set",
        Cmd::TaskReviewSet(_) => "task_review.set",
        Cmd::ProjectNoticesSettingsGet(_) => "project_notices.settings_get",
        Cmd::ProjectNoticesPage(_) => "project_notices.page",
        Cmd::PersonalNoticesPage(_) => "personal_notices.page",
        Cmd::ProjectGithubGet(_) => "github.project_get",
        Cmd::ProjectGithubInvestigate(_) => "github.investigate",
        Cmd::ProjectGithubDrafts(_) => "github.drafts",
        Cmd::ProjectGithubActionPrepare(_) | Cmd::GithubActionPrepare(_) => "github.action_prepare",
        Cmd::GithubActionExecute(_) => "github.action_execute",
        Cmd::GithubActionStatuses(_) => "github.action_statuses",
        Cmd::GithubPollNow(_) => "github.poll_now",
        Cmd::WorkspacesList(_) => "workspaces.list",
        Cmd::WorkspacesClean(_) => "workspaces.clean",
        Cmd::TaskPickupSettingsSet(_) => "task_pickup.settings_set",
        Cmd::TaskPickupSettingsGet(_) => "task_pickup.settings_get",
        Cmd::TaskPickupEligibleSet(_) => "task_pickup.eligible_set",
        // ADR-0142: answered once the node can install from its signed list (t-397 step 2).
        Cmd::AgentPackageList(_) => "agent.package_list",
        Cmd::AgentInstallPlan(_) => "agent.install_plan",
        Cmd::AgentInstall(_) => "agent.install",
        // ADR-0166.
        Cmd::AgentSelfUpdatePlan(_) => "agent.self_update_plan",
        Cmd::AgentSelfUpdate(_) => "agent.self_update",
        Cmd::AgentVersions(_) => "agent.versions",
        // ADR-0067 Amendment A3: answered once the node verifies and runs it (t-6760 node step).
        Cmd::RemoteAccess(_) => "remote.access",
        Cmd::RemoteProxy(_) => "remote.proxy",
        // ADR-0170: answered once the node keeps start grants (t-5861 step 2).
        Cmd::StartGrantSet(_) => "agent.start_grant_set",
        Cmd::StartGrantEnd(_) => "agent.start_grant_end",
        Cmd::StartedAgentsStop(_) => "agent.started_agents_stop",
        // ADR-0171: answered once the node makes folders and clones (t-5890 step 2).
        Cmd::FolderCreate(_) => "files.folder_create",
        Cmd::RepoClone(_) => "git.clone",
        Cmd::RepoCloneCancel(_) => "git.clone_cancel",
        // ADR-0172: answered once the node reads through its own `gh` login (t-6009 node step).
        Cmd::ProjectGithubConnectPlan(_) => "github.connect_plan",
        Cmd::ProjectGithubConnect(_) => "github.connect",
        Cmd::ProjectGithubDisconnect(_) => "github.disconnect",
        // t-606: answered once the node keeps pending sign-ins (the node step).
        Cmd::AgentSignIn(_) => "agent.sign_in",
        // ADR-0019 Amendment A (t-601): answered once the node and hub steps are built.
        Cmd::ReleaseList(_) => "release.list",
        Cmd::ReleaseFetch(_) => "release.fetch",
        Cmd::NodeUpdate(_) => "node.update",
        // ADR-0019 Amendment C (t-5509): the hub's own, never forwarded to a node.
        Cmd::ReleaseKeep(_) => "release.keep",
        Cmd::HubRestart(_) => "hub.restart",
        // ADR-0019 Amendment D (t-6172): taken from the node step; the plain restart and a machine's name are the hub's own.
        Cmd::NodeRestart(_) => "node.restart",
        Cmd::HubRestartPlain(_) => "hub.restart_plain",
        Cmd::NodeRename(_) => "node.rename",
        // ADR-0169 (t-6001): a node's own board answers the first two (t-6003 S3b-2); the check once it runs them (t-6004 S4b).
        Cmd::FlowEnable(_) => "flow.enable",
        Cmd::SpecialistFlowEnable(_) => "flow.specialists.enable",
        Cmd::FlowStop(_) => "flow.stop",
        Cmd::FlowCheckRun(_) => "flow.check_run",
        // ADR-0191: the writer's end of a check it asked for; taken from the hub's link only (the node step).
        Cmd::FlowCheckEnd(_) => "flow.check_end",
        // ADR-0197: the owner's cancel of a job and a person's read of its tail; answered once the node runs jobs (the runner's step).
        Cmd::JobCancel(_) => "job.cancel",
        Cmd::JobTailRead(_) => "job.tail_read",
        // ADR-0199: one chunk of an image for an agent; answered once the node keeps attachments (the node step).
        Cmd::AgentAttach(_) => "agent.attach",
        // ADR-0210: a person's pause of all agents before a restart; answered from the node step.
        Cmd::AgentsPausePreview(_) => "agents.pause_preview",
        Cmd::AgentsPause(_) => "agents.pause",
        Cmd::AgentsPauseChange(_) => "agents.pause_change",
        Cmd::AgentsResume(_) => "agents.resume",
        // ADR-0196: an agent's offered address and a browser in its tree; answered from the node steps.
        Cmd::OpenUrlTake(_) => "open_url.take",
        Cmd::BrowserClose(_) => "browser.close",
        // ADR-0134 decision 4 (M3.10): answered once the node keeps its accounts' status for a window (step 2).
        Cmd::AgentAccounts(_) => "agent.accounts",
        Cmd::AgentDefaultLogin(_) => "agent.default_login",
        // ADR-0150: answered once the node reads replies (step 2 of t-946).
        Cmd::AgentLastReply(_) => "agent.last_reply",
        // ADR-0154: answered once the node lists sessions (its next step).
        Cmd::AgentPromptLaunch(_) => "agent.prompt_launch",
        Cmd::AgentPromptReview(_) => "agent.prompt_review",
        Cmd::AgentRestart(_) => "agent.restart",
        Cmd::AgentSessions(_) => "agent.sessions",
        Cmd::BoardEdit(_) => "task.board_edit",
        Cmd::TaskRead(_) => "task.read",
        Cmd::TaskTakeBack(_) => "task.take_back",
        Cmd::LocalTaskReviewRead(_) => "board.local_review.read",
        Cmd::LocalTaskReviewDecide(_) => "board.local_review.decide",
        // ADR-0086 step 2 (M3.9): the window's draft and publish are the hub's; the offer is answered once the node keeps a record.
        Cmd::HubRecordDraft(_) => "hub.record_draft",
        Cmd::HubRecordPublish(_) => "hub.record_publish",
        Cmd::StandbyGrantDraft(_) => "hub.standby_grant_draft",
        Cmd::StandbyGrantSet(_) => "hub.standby_grant_set",
        Cmd::StandbyFlush(_) => "hub.standby_flush",
        Cmd::BoardRecover(_) => "hub.board_recover",
        Cmd::HubRecordOffer(_) => "hub.record_offer",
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

#[cfg(test)]
mod tests;
