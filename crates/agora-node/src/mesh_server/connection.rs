//! One agent's connection: reading its calls, asks, inbox waits, helper starts, and routing each line.

use super::*;

pub(super) fn send(w: &mut LocalStream, msg: &Message) -> io::Result<()> {
    let mut line = to_line(msg);
    line.push('\n');
    w.write_all(line.as_bytes())?;
    w.flush()
}

/// Ask IDs owned by one transport, independent of its temporary polling queue. An early return while draining that queue
/// still cancels everything this connection can no longer consume, without affecting the agent's other connections.
pub(super) struct ConnectionAsks<'a> {
    pub(super) mesh: &'a Mutex<Mesh>,
    pub(super) agent: &'a AgentId,
    pub(super) ids: HashSet<String>,
}

impl Drop for ConnectionAsks<'_> {
    fn drop(&mut self) {
        if !self.ids.is_empty() {
            let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            for id in &self.ids {
                mesh.cancel_ask(self.agent, id);
            }
        }
    }
}

pub(super) type WaitingAsk = (Value, String, u64);

/// ADR-0147: how many `inbox_wait` calls of this connection the broker counts as waiting ([`Mesh::in_inbox_wait`]). [`Self::sync`]
/// follows the connection's list; what is still counted when the connection ends (any return of [`serve`]) is taken back.
pub(super) struct WaitsCounted<'a> {
    pub(super) mesh: &'a Mutex<Mesh>,
    pub(super) agent: &'a AgentId,
    pub(super) n: usize,
}

impl WaitsCounted<'_> {
    pub(super) fn sync(&mut self, now: usize) {
        if now == self.n {
            return;
        }
        let mut m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        while self.n < now {
            m.inbox_wait_changed(self.agent, true);
            self.n += 1;
        }
        while self.n > now {
            m.inbox_wait_changed(self.agent, false);
            self.n -= 1;
        }
    }
}

impl Drop for WaitsCounted<'_> {
    fn drop(&mut self) {
        self.sync(0);
    }
}

/// An `inbox_wait` call waiting for a message after `since` until `deadline_ms`.
pub(super) struct InboxWait {
    pub(super) request_id: Value,
    pub(super) since: Option<String>,
    pub(super) limit: usize,
    pub(super) deadline_ms: u64,
    /// [`AgentServer::typed`] when the call began: once it moves, a person wrote to the agent and the wait ends.
    pub(super) typed: u64,
}

/// Answers `inbox_wait` calls that have a message now, or whose time ran out (with an empty list).
pub(super) fn poll_inbox(
    waits: &mut Vec<InboxWait>,
    mesh: &Mutex<Mesh>,
    conn: &McpConnection,
    typed: u64,
    wake: Option<&Arc<(Mutex<bool>, Condvar)>>,
    mut reply: impl FnMut(&Message) -> io::Result<()>,
) -> io::Result<()> {
    if waits.is_empty() {
        return Ok(());
    }
    let now = now_ms();
    let mut answers = Vec::new();
    let mark_moved = {
        let mut m = mesh.lock().unwrap_or_else(|e| e.into_inner());
        let before = m.read_mark(conn.agent());
        waits.retain(|w| {
            match conn.finish_inbox_wait(
                &mut m,
                &w.request_id,
                w.since.as_deref(),
                w.limit,
                if typed != w.typed {
                    agora_mesh::mcp::WaitEnd::PersonWrote
                } else if now >= w.deadline_ms {
                    agora_mesh::mcp::WaitEnd::TimedOut
                } else {
                    agora_mesh::mcp::WaitEnd::Open
                },
            ) {
                Some(msg) => {
                    answers.push(msg);
                    false
                }
                None => true,
            }
        });
        m.read_mark(conn.agent()) != before
    };
    if mark_moved {
        if let Some(wake) = wake {
            *wake.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
            wake.1.notify_one();
        }
    }
    for msg in &answers {
        reply(msg)?;
    }
    Ok(())
}

pub(super) fn poll_asks(
    waiting: &mut Vec<WaitingAsk>,
    owned: &mut ConnectionAsks<'_>,
    conn: &McpConnection,
    mut reply: impl FnMut(&Message) -> io::Result<()>,
) -> io::Result<()> {
    let mut still = Vec::new();
    for (rid, ask_id, deadline) in waiting.drain(..) {
        let (status, estimate) = {
            let mut m = owned.mesh.lock().unwrap_or_else(|e| e.into_inner());
            let now = now_ms();
            // Only for the poll that ends it: `ask_status` forgets the ask.
            let estimate = (now >= deadline).then(|| m.ask_estimate(&ask_id)).flatten();
            (m.ask_status(&ask_id, now), estimate)
        };
        if status == AskStatus::Pending {
            still.push((rid, ask_id, deadline));
        } else {
            owned.ids.remove(&ask_id); // ask_status already consumed or expired it
            reply(&conn.finish_ask(&rid, &status, estimate))?;
        }
    }
    *waiting = still;
    Ok(())
}

/// What a connection reaches besides its broker.
pub(super) struct Links<'a> {
    pub(super) remote: &'a RemoteSlot,
    pub(super) allowed: &'a AtomicBool,
    pub(super) shares: &'a Shares,
    pub(super) renewals: &'a LeaseRenewals,
    pub(super) fleet: &'a Fleet,
    pub(super) subtasks_agreed: &'a AtomicBool,
    /// ADR-0155 (t-3069): whether the hub answers a shared project's team tools (`HUB_TEAM_*`).
    pub(super) team_hub: &'a std::sync::atomic::AtomicU8,
    /// ADR-0131.
    pub(super) take_next: &'a TakeNext,
    pub(super) local_boards: &'a Mutex<Option<local_board::LocalBoards>>,
    pub(super) board_gate: &'a kept_tasks::BoardGate,
    /// t-6599: the projects whose durable board did not open at startup; their board tools are refused.
    pub(super) board_refused: &'a Mutex<std::collections::BTreeSet<String>>,
    pub(super) helpers: Option<Arc<dyn Helpers>>,
    /// ADR-0122 Amendment A: the shared servers' launcher.
    pub(super) launch: Option<Arc<dyn SharedLaunch>>,
    /// ADR-0118: the agents' own state reports.
    pub(super) reports: Option<Arc<dyn StateReports>>,
    /// ADR-0088: the agents' preview suggestions.
    pub(super) preview: Option<Arc<dyn PreviewSuggest>>,
    /// [`AgentServer::typed`].
    pub(super) typed: &'a AtomicU64,
    /// Who wakes this connection while its agent waits in `inbox_wait`.
    pub(super) inbox_wakes: &'a Arc<inbox_wakes::InboxWakes>,
    /// t-16690: wakes `agora-mesh-inboxes` when a read mark advances (keeps mark persistence at 50 ms; marks moved by non-`inbox`
    /// paths such as a hook report or a stand are still persisted within the 1 s safety cap).
    pub(super) inbox_wake: &'a Arc<(Mutex<bool>, Condvar)>,
    /// t-6331: the agent's stands so far ([`StandSignals::stands`]), and when a person last typed ([`StandSignals::typed_at`]).
    pub(super) stands: &'a AtomicU64,
    pub(super) typed_at: &'a AtomicU64,
    /// t-6331: the node's stands open now ([`StandSignals::open`]).
    pub(super) stands_open: &'a AtomicUsize,
    /// ADR-0155: whether this node writes teams, and who each agent is in its ledger.
    pub(super) team_writer: &'a AtomicBool,
    pub(super) identities: Option<Arc<dyn AgentIdentities>>,
    /// ADR-0155 slice 2: who carries out a leader's `task_give`.
    pub(super) leader_gives: Option<Arc<dyn LeaderGives>>,
    /// t-2128 S7c: the hub's team statements this node kept, for a shared project's `task_give`.
    pub(super) hub_statements: Option<Arc<super::hub_team::HubTeams>>,
    /// ADR-0147 Amendment C point 2: a dispatched task the agent completes, releases or hands on is no longer one it runs.
    pub(super) dispatches: &'a crate::task_dispatch::Dispatches,
    /// ADR-0190 decision 3 (slice 4): the host-mode runs' wakes, which this connection writes once each when it is past `initialize`.
    pub(super) host_notices: &'a crate::host_notice::HostNotices,
    /// ADR-0197 (t-11275): what `machine_load` answers from.
    pub(super) machine_load: &'a Mutex<crate::agent_resources::LoadView>,
    pub(super) jobs: &'a Arc<jobs::Jobs>,
}

impl Links<'_> {
    pub(super) fn subtasks_offered(&self) -> bool {
        self.allowed.load(Ordering::Acquire) && self.subtasks_agreed.load(Ordering::Acquire)
    }
}

/// ADR-0169 Amendment K (t-15843): an agent's own `task_complete`, `handoff` or (t-17708) `task_release` of a card of a shared project, as
/// this node keeps a word of it.
struct BoardWord {
    project: String,
    task: String,
    agent: String,
    call: BoardCall,
}

enum BoardCall {
    /// A report, and whether it was noted before the call went on.
    Report {
        noted: bool,
    },
    Handoff,
    /// With the gives known before the call went on: one made after it is a new one.
    Release(super::hub_team::GivesSeen),
}

/// The word this node keeps of call `text` of `s`'s agent on `project`, if it is a `task_complete`, `handoff` or `task_release` of a
/// card on a shared board. A report is noted now, before the call goes on (decision 1), when an ordinary flow kept here binds the agent by its first run.
fn shared_board_word(
    text: &str,
    project: Option<&str>,
    s: &Session<'_>,
    links: &Links<'_>,
) -> Option<BoardWord> {
    let teams = links.hub_statements.as_ref()?;
    // Only a project whose flow the hub keeps here: [`super::hub_team::HubTeams::note_report`] notes nothing for any other.
    let project = project?;
    if !(text.contains("task_complete")
        || text.contains("handoff")
        || text.contains("task_release"))
    {
        return None;
    }
    let Ok(agora_protocol::jsonrpc::Message::Request { method, params, .. }) =
        agora_protocol::jsonrpc::parse_line(text)
    else {
        return None;
    };
    let task = params["arguments"]["task_id"].as_str()?.to_owned();
    let agent = s.conn.agent();
    let call = match (method.as_str(), params["name"].as_str()) {
        ("tools/call", Some("task_complete")) => BoardCall::Report {
            noted: links
                .identities
                .as_ref()
                .and_then(|ids| ids.identity(agent))
                .is_some_and(|id| {
                    teams.note_report_run(project, &task, agent.as_str(), id.first_run.as_bytes())
                }),
        },
        ("tools/call", Some("handoff")) => BoardCall::Handoff,
        ("tools/call", Some(agora_mesh::mcp::TASK_RELEASE_TOOL)) => {
            BoardCall::Release(teams.gives_seen())
        }
        _ => return None,
    };
    Some(BoardWord {
        project: project.to_owned(),
        task,
        agent: agent.as_str().to_owned(),
        call,
    })
}

/// Settles the board's word once, however the call ends, by the last answer seen (t-19503).
struct BoardWordGuard<'a, 'b> {
    word: Option<BoardWord>,
    links: &'a Links<'b>,
    seen: BoardAnswer,
}

impl Drop for BoardWordGuard<'_, '_> {
    fn drop(&mut self) {
        settle_board_word(self.word.as_ref(), self.seen, self.links);
    }
}

/// What the board's answer makes of `word`: a report's note goes when the board refused it or the node's own broker has the project
/// (decision 1; with no answer it stays: the agent did say it), and a handoff or a give-back the board took ends this node's records of
/// that card for that agent (decision 5, t-17708).
fn settle_board_word(word: Option<&BoardWord>, seen: BoardAnswer, links: &Links<'_>) {
    let (Some(word), Some(teams)) = (word, links.hub_statements.as_ref()) else {
        return;
    };
    let (project, task, agent) = (&word.project, &word.task, &word.agent);
    match (&word.call, seen) {
        (BoardCall::Handoff, BoardAnswer::Answered { refused: false }) => {
            teams.forget_handed_on(project, task, agent);
        }
        (BoardCall::Release(gives), BoardAnswer::Answered { refused: false }) => {
            teams.forget_let_go(Some(project), task, agent, false, gives);
        }
        (BoardCall::Handoff | BoardCall::Release(_) | BoardCall::Report { noted: false }, _) => {}
        (_, BoardAnswer::Answered { refused: false } | BoardAnswer::NoAnswer) => {
            teams.report_stands(project, task, agent);
        }
        _ => teams.forget_report(project, task, agent),
    }
}

/// The task a `task_complete`, `task_release` or `handoff` call names (ADR-0147 Amendment C point 2).
fn task_end_call(text: &str) -> Option<String> {
    // Most calls name none of the three: they are not parsed again.
    if !(text.contains("task_complete")
        || text.contains("task_release")
        || text.contains("handoff"))
    {
        return None;
    }
    let Ok(agora_protocol::jsonrpc::Message::Request { method, params, .. }) =
        agora_protocol::jsonrpc::parse_line(text)
    else {
        return None;
    };
    if method != "tools/call" {
        return None;
    }
    match params["name"].as_str() {
        Some("task_complete" | "handoff" | agora_mesh::mcp::TASK_RELEASE_TOOL) => {
            params["arguments"]["task_id"].as_str().map(str::to_owned)
        }
        _ => None,
    }
}

/// The longest `agent_wait`, and the one used when none is given.
pub(super) const WAIT_MAX_MS: u64 = 3_600_000;
pub(super) const WAIT_DEFAULT_MS: u64 = 600_000;
/// `agent_wait` calls one connection may have open at once.
pub(super) const MAX_WAITS: usize = 8;

/// A spawn tool call that waits: a start until the user decides, or a wait until the helper's state.
pub(super) enum SpawnWait {
    Start {
        request_id: Value,
        ticket: u64,
    },
    State {
        request_id: Value,
        helper: String,
        wanted: String,
        deadline_ms: u64,
    },
    /// ADR-0119: `agent_output` of a helper on another machine, until that machine answers ([`Helpers::output_begin`]).
    Output {
        request_id: Value,
        ticket: u64,
    },
}

/// Tickets of starts this connection is waiting for; dropped with it, so a request nobody will read is withdrawn.
pub(super) struct ConnectionStarts {
    pub(super) helpers: Option<Arc<dyn Helpers>>,
    pub(super) tickets: HashSet<u64>,
    /// Tickets of `agent_output` calls waiting for another machine; abandoned with the connection.
    pub(super) outputs: HashSet<u64>,
}

impl Drop for ConnectionStarts {
    fn drop(&mut self) {
        if let Some(h) = &self.helpers {
            for t in &self.tickets {
                h.abandon(*t);
            }
            for t in &self.outputs {
                h.output_abandon(*t);
            }
        }
    }
}

pub(super) fn tool_reply(id: &Value, result: Value) -> Message {
    Message::Response {
        id: id.clone(),
        result,
    }
}

pub(super) fn reached(state: &str, wanted: &str) -> bool {
    // A wait ends at the state asked for, or when the helper exited (it will reach nothing else).
    state == wanted || state == "exited"
}

/// ADR-0057: a call to one of the spawn tools. `None` when the line is not one (or no helpers are offered), so the broker handles it.
pub(super) fn spawn_call(
    conn: &McpConnection,
    line: &str,
    helpers: &Arc<dyn Helpers>,
    waits: &mut Vec<SpawnWait>,
    starts: &mut ConnectionStarts,
) -> Option<Option<Message>> {
    if !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    let name = params.get("name").and_then(Value::as_str)?;
    if method != "tools/call" || !agora_mesh::mcp::SPAWN_TOOLS.contains(&name) {
        return None;
    }
    let args = params.get("arguments").cloned().unwrap_or(json!({}));
    // t-10559: a malformed argument is a tool error naming it (`mesh.bad_argument`, `name`), as the tool's other refusals are. A
    // JSON-RPC error reached the calling agent as the bare word "error": clients show its `message`, never its `data`.
    let bad = |name: &str| {
        Some(Some(tool_reply(
            &id,
            agora_mesh::mcp::protocol_error_result(
                &agora_protocol::Error::new(agora_protocol::ErrorCode::MeshBadArgument)
                    .with("name", name),
            ),
        )))
    };
    if !args.is_object() {
        return bad("arguments");
    }
    let s = |k: &str| args.get(k).and_then(Value::as_str);
    let opt = |k: &str| -> Result<Option<String>, ()> {
        match args.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(v)) => Ok(Some(v.clone())),
            Some(_) => Err(()),
        }
    };
    let me = conn.agent();
    let err = |e: agora_protocol::Error| {
        Some(Some(tool_reply(
            &id,
            agora_mesh::mcp::protocol_error_result(&e),
        )))
    };
    match name {
        "agent_start" => {
            let Some(kind) = s("kind") else {
                return bad("kind");
            };
            let (Ok(prompt), Ok(folder), Ok(node)) = (opt("prompt"), opt("folder"), opt("node"))
            else {
                let field = ["prompt", "folder", "node"]
                    .into_iter()
                    .find(|k| opt(k).is_err())
                    .unwrap_or("arguments");
                return bad(field);
            };
            let worktree = match args.get("worktree") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return bad("worktree"),
            };
            // ADR-0066: `settings` is an object of setting id to value (strings only); anything else is a malformed call. Whether
            // the kind declares them, and the values, are the node's to judge against its manifest.
            let settings = match args.get("settings") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Object(m)) => {
                    let mut out = Vec::with_capacity(m.len());
                    for (id, v) in m {
                        let Some(v) = v.as_str() else {
                            return bad("settings");
                        };
                        out.push((id.clone(), v.to_string()));
                    }
                    out
                }
                Some(_) => return bad("settings"),
            };
            // ADR-0059 decision 5: `options` is a list of option ids (strings only); anything else is a malformed call.
            let options = match args.get("options") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(list)) => {
                    let mut out = Vec::with_capacity(list.len());
                    for v in list {
                        let Some(v) = v.as_str() else {
                            return bad("options");
                        };
                        out.push(v.to_string());
                    }
                    out
                }
                Some(_) => return bad("options"),
            };
            let a = StartArgs {
                kind: kind.to_string(),
                prompt: prompt.unwrap_or_default(),
                folder,
                worktree,
                node,
                settings,
                options,
            };
            match helpers.start(me, &a) {
                Ok(ticket) => {
                    starts.tickets.insert(ticket);
                    waits.push(SpawnWait::Start {
                        request_id: id,
                        ticket,
                    });
                    Some(None)
                }
                Err(e) => err(e),
            }
        }
        "agent_wait" => {
            let Some(helper) = s("agent_id") else {
                return bad("agent_id");
            };
            let Some(wanted) = s("state") else {
                return bad("state");
            };
            if !["idle", "working", "blocked", "done", "exited"].contains(&wanted) {
                return bad("state");
            }
            let timeout = match args.get("timeout_s") {
                None | Some(Value::Null) => WAIT_DEFAULT_MS,
                Some(v) => match v.as_f64() {
                    Some(n) if n.is_finite() && n >= 0.0 => ((n * 1000.0) as u64).min(WAIT_MAX_MS),
                    _ => return bad("timeout_s"),
                },
            };
            let open = waits
                .iter()
                .filter(|w| matches!(w, SpawnWait::State { .. } | SpawnWait::Output { .. }))
                .count();
            if open >= MAX_WAITS {
                return err(
                    agora_protocol::Error::new(agora_protocol::ErrorCode::MeshTooManyAsks)
                        .with("limit", MAX_WAITS as i64),
                );
            }
            let state = helpers
                .states(me, &[helper.to_string()])
                .pop()
                .unwrap_or_else(|| {
                    Err(agora_protocol::Error::new(
                        agora_protocol::ErrorCode::Internal,
                    ))
                });
            match state {
                Ok(state) if reached(&state, wanted) => Some(Some(tool_reply(
                    &id,
                    agora_mesh::mcp::ok_tool_result(&json!({"agent_id": helper, "state": state})),
                ))),
                Ok(_) => {
                    waits.push(SpawnWait::State {
                        request_id: id,
                        helper: helper.to_string(),
                        wanted: wanted.to_string(),
                        deadline_ms: now_ms().saturating_add(timeout),
                    });
                    Some(None)
                }
                Err(e) => err(e),
            }
        }
        "agent_output" => {
            let Some(helper) = s("agent_id") else {
                return bad("agent_id");
            };
            let lines = match args.get("lines") {
                None | Some(Value::Null) => 40,
                Some(v) => match v.as_u64() {
                    Some(n) => usize::try_from(n).unwrap_or(usize::MAX).clamp(1, 200),
                    None => return bad("lines"),
                },
            };
            // ADR-0119: a helper on another machine is asked through the hub; the call waits for the answer like `agent_wait`, so
            // this connection's other calls and a cancel are seen meanwhile.
            let open = waits
                .iter()
                .filter(|w| matches!(w, SpawnWait::State { .. } | SpawnWait::Output { .. }))
                .count();
            match helpers.output_begin(me, helper, lines) {
                Some(Ok(ticket)) => {
                    if open >= MAX_WAITS {
                        helpers.output_abandon(ticket);
                        return err(agora_protocol::Error::new(
                            agora_protocol::ErrorCode::MeshTooManyAsks,
                        )
                        .with("limit", MAX_WAITS as i64));
                    }
                    starts.outputs.insert(ticket);
                    waits.push(SpawnWait::Output {
                        request_id: id,
                        ticket,
                    });
                    Some(None)
                }
                Some(Err(e)) => err(e),
                None => match helpers.output(me, helper, lines) {
                    Ok(v) => Some(Some(tool_reply(&id, agora_mesh::mcp::ok_tool_result(&v)))),
                    Err(e) => err(e),
                },
            }
        }
        _ => None,
    }
}

/// `notifications/cancelled` (F1040): the client will not read an answer to `request_id`, so a call of it still waiting is dropped as
/// when the connection ends: its ask is discarded, its wait ends and its start request is withdrawn. Nothing is sent for it.
pub(super) fn cancel_request(
    request_id: &Value,
    waiting: &mut Vec<WaitingAsk>,
    owned: &mut ConnectionAsks<'_>,
    waits: &mut Vec<SpawnWait>,
    starts: &mut ConnectionStarts,
) {
    waiting.retain(|(rid, ask_id, _)| {
        if rid != request_id {
            return true;
        }
        owned
            .mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cancel_ask(owned.agent, ask_id);
        owned.ids.remove(ask_id);
        false
    });
    waits.retain(|w| match w {
        SpawnWait::Start {
            request_id: rid,
            ticket,
        } if rid == request_id => {
            if starts.tickets.remove(ticket) {
                if let Some(h) = &starts.helpers {
                    h.abandon(*ticket);
                }
            }
            false
        }
        SpawnWait::State {
            request_id: rid, ..
        } => rid != request_id,
        SpawnWait::Output {
            request_id: rid,
            ticket,
        } if rid == request_id => {
            if starts.outputs.remove(ticket) {
                if let Some(h) = &starts.helpers {
                    h.output_abandon(*ticket);
                }
            }
            false
        }
        SpawnWait::Start { .. } | SpawnWait::Output { .. } => true,
    });
}

/// Answers spawn calls whose start was decided, whose helper reached the state, or whose time ran out.
pub(super) fn poll_spawn(
    waits: &mut Vec<SpawnWait>,
    starts: &mut ConnectionStarts,
    caller: &AgentId,
    mut reply: impl FnMut(&Message) -> io::Result<()>,
) -> io::Result<()> {
    let Some(helpers) = starts.helpers.clone() else {
        return Ok(());
    };
    // Every waiting helper's state from one view of the node, not one per wait.
    let names: Vec<String> = waits
        .iter()
        .filter_map(|w| match w {
            SpawnWait::State { helper, .. } => Some(helper.clone()),
            SpawnWait::Start { .. } | SpawnWait::Output { .. } => None,
        })
        .collect();
    let mut states = if names.is_empty() {
        Vec::new()
    } else {
        helpers.states(caller, &names)
    }
    .into_iter();
    let mut still = Vec::new();
    for w in waits.drain(..) {
        match w {
            SpawnWait::Start { request_id, ticket } => match helpers.started(ticket) {
                None => still.push(SpawnWait::Start { request_id, ticket }),
                Some(outcome) => {
                    starts.tickets.remove(&ticket);
                    let result = match outcome {
                        Ok(agent) => match helpers.skips_permissions(&agent) {
                            Some(skips) => agora_mesh::mcp::ok_tool_result(
                                &json!({"agent_id": agent, "skips_permissions": skips}),
                            ),
                            None => agora_mesh::mcp::ok_tool_result(&json!({"agent_id": agent})),
                        },
                        Err(e) => agora_mesh::mcp::protocol_error_result(&e),
                    };
                    reply(&tool_reply(&request_id, result))?;
                }
            },
            SpawnWait::State {
                request_id,
                helper,
                wanted,
                deadline_ms,
            } => {
                let state = states.next().unwrap_or_else(|| {
                    Err(agora_protocol::Error::new(
                        agora_protocol::ErrorCode::Internal,
                    ))
                });
                let result = match state {
                    Ok(state) if reached(&state, &wanted) => Some(agora_mesh::mcp::ok_tool_result(
                        &json!({"agent_id": helper, "state": state}),
                    )),
                    Ok(_) if now_ms() >= deadline_ms => {
                        Some(agora_mesh::mcp::protocol_error_result(
                            &agora_protocol::Error::new(agora_protocol::ErrorCode::MeshTimeout),
                        ))
                    }
                    Ok(_) => None,
                    Err(e) => Some(agora_mesh::mcp::protocol_error_result(&e)),
                };
                match result {
                    Some(r) => reply(&tool_reply(&request_id, r))?,
                    None => still.push(SpawnWait::State {
                        request_id,
                        helper,
                        wanted,
                        deadline_ms,
                    }),
                }
            }
            SpawnWait::Output { request_id, ticket } => match helpers.output_ready(ticket) {
                None => still.push(SpawnWait::Output { request_id, ticket }),
                Some(answer) => {
                    starts.outputs.remove(&ticket);
                    let result = match answer {
                        Ok(v) => agora_mesh::mcp::ok_tool_result(&v),
                        Err(e) => agora_mesh::mcp::protocol_error_result(&e),
                    };
                    reply(&tool_reply(&request_id, result))?;
                }
            },
        }
    }
    *waits = still;
    Ok(())
}

/// What a connection keeps between lines: the MCP conversation and the calls still waiting for their answer.
pub(super) struct Session<'a> {
    pub(super) conn: McpConnection,
    /// ADR-0190 decision 3 (slice 4): the last host notice this connection wrote ([`crate::host_notice::HostNotices::unwritten`]).
    pub(super) host_seen: u64,
    /// Agent endpoints survive automatic restarts. An existing MCP connection remains tied to its first run.
    pub(super) github_reporting_run: Option<[u8; 16]>,
    /// (request id, ask id, deadline) of asks still waiting for an answer.
    pub(super) waiting: Vec<WaitingAsk>,
    pub(super) owned: ConnectionAsks<'a>,
    pub(super) spawn_waits: Vec<SpawnWait>,
    /// `inbox_wait` calls still waiting for a message (at most [`MAX_WAITS`]).
    pub(super) inbox_waits: Vec<InboxWait>,
    pub(super) job_wait: Option<jobs::Wait>,
    /// The message being routed is one value of a batch: an `inbox_wait` there is refused, so the batch's other answers are never
    /// held for minutes.
    pub(super) in_batch: bool,
    pub(super) starts: ConnectionStarts,
    /// Batches (2025-03-26) with a request still waiting; each is sent whole once the last of them is answered (#981). Every one
    /// holds a waiting call, so the limits on those (open asks, `agent_wait`s, starts) bound how many there are.
    pub(super) batches: Vec<BatchReply>,
    /// ADR-0133: the shared server instances this connection's launcher holds.
    pub(super) launches: LaunchesHeld,
    /// ADR-0155 (t-3069): when this connection's last ask of the hub's board for its project's team got no answer; another waits
    /// [`LOCAL_FOR`], so a slow link does not hold every `tools/list` for [`STATUS_WAIT`].
    pub(super) team_probe_failed: Option<Instant>,
    /// t-15731: the endpoint is closing: nothing more is waited for here.
    pub(super) closing: &'a AtomicBool,
    /// t-15731: the hub's board has answered this agent, or was given its time to hear of the start ([`START_WAIT`]).
    pub(super) start_heard: bool,
}

/// t-15731: sleeps `pause`; whether the run this connection belongs to still goes on then. A busy supervisor says nothing about it, and a
/// closing endpoint ends the wait at once: the supervisor may be what waits for the endpoint.
fn start_awaited(s: &Session<'_>, links: &Links<'_>, pause: Duration) -> bool {
    let Some(run) = s.github_reporting_run else {
        return false;
    };
    let until = Instant::now() + pause;
    loop {
        if s.closing.load(Ordering::Acquire) {
            return false;
        }
        let now = links.take_next.reporting_run(s.conn.agent());
        if now != Ok(run) && now != Err("supervisor_busy") {
            return false;
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return true;
        }
        std::thread::sleep(left.min(POLL));
    }
}

/// What routing one message did.
pub(super) enum Step {
    /// Answer it now.
    Reply(Message),
    /// Nothing to send (a notification or a stray response).
    Silent,
    /// The request waits: its answer comes from `poll_asks` or `poll_spawn`.
    Waits,
    /// The client cancelled the request with this id; its waiting call was dropped.
    Cancelled(Value),
}

/// Routes one message (a line, or one value of a batch) exactly as a line holding it alone: the node's own tools first, then the
/// hub's board for a shared project, then the broker. Limits, rate counts and approvals apply the same however it arrived.
pub(super) fn route(
    text: &str,
    s: &mut Session<'_>,
    mesh: &Arc<Mutex<Mesh>>,
    links: &Links<'_>,
) -> Step {
    let check_mark = text.contains("inbox");
    let mark_before = check_mark.then(|| {
        mesh.lock()
            .unwrap_or_else(|e| e.into_inner())
            .read_mark(s.conn.agent())
    });
    let step = route_inner(text, s, mesh, links);
    if let Some(before) = mark_before {
        let after = mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .read_mark(s.conn.agent());
        if after != before {
            *links.inbox_wake.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
            links.inbox_wake.1.notify_one();
        }
    }
    let agent = s.conn.agent();
    let progress = &links.dispatches.progress;
    // Both boards answer these tools synchronously. Observe only a successful reply on the bound connection.
    if progress.enabled(agent) {
        if let (Some(run), Step::Reply(Message::Response { result, .. })) =
            (s.github_reporting_run, &step)
        {
            if result["isError"] == false {
                if let Some(task) = task_end_call(text) {
                    progress.forget(agent, &task);
                } else if let Some((task, checkpoint)) = progress_call(text, result) {
                    progress.record(agent, run, &task, checkpoint, Instant::now());
                }
            }
        }
    }
    step
}

fn progress_call(text: &str, result: &Value) -> Option<(String, bool)> {
    if !text.contains("task_") {
        return None;
    }
    let Message::Request { method, params, .. } = agora_protocol::jsonrpc::parse_line(text).ok()?
    else {
        return None;
    };
    if method != "tools/call" {
        return None;
    }
    let name = params["name"].as_str()?;
    match name {
        "task_claim" | "task_checkpoint" => Some((
            params["arguments"]["task_id"].as_str()?.to_owned(),
            name == "task_checkpoint",
        )),
        "task_take_next" => {
            let reply: Value = serde_json::from_str(result["content"][0]["text"].as_str()?).ok()?;
            (reply["outcome"] == "claimed")
                .then_some((reply["task"]["task_id"].as_str()?.to_owned(), false))
        }
        _ => None,
    }
}

fn route_inner(
    text: &str,
    s: &mut Session<'_>,
    mesh: &Arc<Mutex<Mesh>>,
    links: &Links<'_>,
) -> Step {
    let (remote, allowed, shares) = (links.remote, links.allowed, links.shares);
    // ADR-0112: what the node offers now (the hub may have reconnected since the last line).
    let fleet = links.fleet.offered(allowed);
    s.conn.set_fleet(fleet);
    // ADR-0156 slice 2 (t-2155): the plan-limit tools, while the hub offers them and messages may cross nodes.
    let quota = links.fleet.quota.load(Ordering::Acquire) && allowed.load(Ordering::Acquire);
    s.conn.set_quota(quota);
    // ADR-0130 Amendment C (t-6547): `project_notices` is listed while messages may cross nodes, and sent only to a hub that agreed.
    let notices = allowed.load(Ordering::Acquire);
    s.conn.set_project_notices(notices);
    // ADR-0197 (t-11275): `machine_load` is always listed; the node answers it from what its supervision tick last read.
    s.conn.set_machine_load(true);
    let notices_agreed = links.fleet.notices.load(Ordering::Acquire);
    // Subtasks come with Review; where the project's tasks are written is its durable board, with or without Review (ADR-0155).
    let (local_review, local_durable, project) = {
        let mesh = mesh.lock().unwrap_or_else(|e| e.into_inner());
        mesh.agent_info(s.conn.agent())
            .map_or((false, false, None), |agent| {
                (
                    mesh.review_enabled(&agent.project),
                    mesh.durable_board(&agent.project),
                    Some(agent.project.clone()),
                )
            })
    };
    let offer_jobs = project.is_some() && links.jobs.enabled();
    s.conn.set_jobs(offer_jobs);
    if offer_jobs && s.conn.initialized() {
        if let Some(step) = links.jobs.route(text, s) {
            return step;
        }
    }
    // ADR-0155: the team tools (and `task_create`'s review links) for a project whose team this node writes: the node writes teams,
    // and the project is on its board and not shared (the hub writes a shared project's team). The caller is who the ledger says;
    // the hub's board proves it on its own for a shared project.
    let shared =
        |p: &str| links.shares.is_promoted(p) || links.shares.get(p).is_some_and(|(s, _)| s);
    let on_board = |p: &str| {
        links
            .local_boards
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|b| b.has_project(p))
    };
    let local_team = links.team_writer.load(Ordering::Acquire)
        && project
            .as_deref()
            .is_some_and(|p| !shared(p) && on_board(p));
    // ADR-0155 (t-3069): a shared project's team is the hub's (it writes it), so its tools are listed while the hub answers them and
    // are answered by the hub's board (`board_reply`). A `tools/list` asks the board first when the node does not yet know whether this
    // hub answers them, or whether a project not on its own board is shared, so an agent of a shared project is listed them at its
    // first list and a hub without them never has them listed.
    let hub_team = !local_team
        && project.as_deref().is_some_and(|p| {
            let mut ask = || {
                (tools_list(text) || team_tool_call(text))
                    && !s
                        .team_probe_failed
                        .is_some_and(|at| at.elapsed() < LOCAL_FOR)
                    && match shared_for_list(&s.conn, p, remote, shares, links.team_hub) {
                        Some(shared) => shared,
                        None => {
                            s.team_probe_failed = Some(Instant::now());
                            false
                        }
                    }
            };
            match links.team_hub.load(Ordering::Acquire) {
                HUB_TEAM_ON => shared(p) || (!on_board(p) && ask()),
                HUB_TEAM_UNKNOWN => (shared(p) || !on_board(p)) && ask(),
                _ => false,
            }
        });
    let team = local_team || hub_team;
    let identity = if team {
        links
            .identities
            .as_ref()
            .and_then(|i| i.identity(s.conn.agent()))
    } else {
        None
    };
    // ADR-0155 slice 2: `task_give` for the leader the grant in force names, while it carries `give` and has not expired (a call checks the
    // calling run again). Only where a give can be carried out.
    let leader_give = links.leader_gives.is_some()
        && identity.as_ref().is_some_and(|me| {
            project.as_deref().is_some_and(|p| {
                links
                    .local_boards
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .and_then(|b| b.team(p).grant().cloned())
                    .is_some_and(|g| {
                        g.leader == *me
                            && g.actions.contains(&agora_core::team::GrantAction::Give)
                            && now_ms() < g.expires_at_ms
                    })
            })
        });
    // t-2128 S7c: on a shared project, `task_give` for the leader the hub's statement this node kept names, while it carries `give`, and
    // only while the hub agreed on carrying gives (`team.leader_give.target.v1`). Listed while the grant has not expired by this
    // machine's clock and this machine's policy lets its leaders give (`team.leader_give` not `off`); a call under an expired grant is
    // answered `team.grant_expired` here, and one this machine's policy refuses `team.grant_refused` `reason` `policy`.
    let shared_give = (hub_team && links.fleet.give.load(Ordering::Acquire))
        .then(|| {
            let (me, p, statements) = (
                identity.as_ref()?,
                project.as_deref().filter(|p| shared(p))?,
                links.hub_statements.as_ref()?,
            );
            let (_, grant) = statements.grant_in_force(p)?;
            (grant.leader == *me && grant.actions.contains(&agora_core::team::GrantAction::Give))
                .then_some((p.to_owned(), grant))
        })
        .flatten();
    // t-3205 S11b: on a shared project, `task_transfer` for the leader the hub's statement this node kept names, while it carries
    // `move_on_quota`, and only while the hub agreed on carrying hand-ons (`team.move_on_quota.target.v1`). Listed as a give is: while
    // the grant has not expired by this machine's clock and this machine's policy lets its leaders give.
    let shared_transfer = (hub_team && links.fleet.transfer.load(Ordering::Acquire))
        .then(|| {
            let (me, p, statements) = (
                identity.as_ref()?,
                project.as_deref().filter(|p| shared(p))?,
                links.hub_statements.as_ref()?,
            );
            let (_, grant) = statements.grant_in_force(p)?;
            (grant.leader == *me
                && grant
                    .actions
                    .contains(&agora_core::team::GrantAction::MoveOnQuota))
            .then_some((p.to_owned(), grant))
        })
        .flatten();
    // Kept for `task_transfer`'s listing below.
    s.conn.set_team(team, identity.clone());
    // Endpoint reuse must not let yesterday's connection read a replacement
    // run's assignment. Do not query the supervisor on ordinary tool calls.
    if team && identity.is_some() && text.contains("include_specialist") && team_tool_call(text) {
        if let Some(run) = s
            .github_reporting_run
            .filter(|r| links.take_next.github_reporting_run(s.conn.agent()) == Ok(*r))
        {
            s.conn.set_specialist_run(run);
        }
    }
    let gives_from_here = links
        .leader_gives
        .as_ref()
        .is_some_and(|g| g.gives_from_here());
    s.conn.set_leader_give(
        leader_give
            || (gives_from_here
                && shared_give
                    .as_ref()
                    .is_some_and(|(_, g)| now_ms() < g.expires_at_ms)),
    );
    if let Some((p, grant)) = &shared_give {
        if let Some(msg) = shared_give_reply(
            &s.conn,
            text,
            remote,
            links.take_next,
            p,
            grant,
            gives_from_here,
        ) {
            return Step::Reply(msg);
        }
    }
    if let Some((p, grant)) = &shared_transfer {
        if let Some(msg) = shared_transfer_reply(
            &s.conn,
            text,
            remote,
            links.take_next,
            p,
            grant,
            gives_from_here,
        ) {
            return Step::Reply(msg);
        }
    }
    if let Some(msg) = leader_give_reply(
        &s.conn,
        text,
        links,
        team.then_some(project.as_deref()).flatten(),
    ) {
        return Step::Reply(msg);
    }
    // ADR-0156 slice 3 (t-3205 S3): `task_checkpoint` on a project whose tasks this node's own board writes (not shared). The hub's
    // board takes it from S8.
    let checkpoint_project = project
        .as_deref()
        .filter(|p| local_durable && !shared(p) && on_board(p));
    // S8: on a shared project the hub's board takes it, from the holder's run as it runs now (this connection's).
    let shared_checkpoint = project.as_deref().filter(|p| {
        checkpoint_project.is_none() && shared(p) && links.fleet.checkpoint.load(Ordering::Acquire)
    });
    s.conn
        .set_checkpoint(checkpoint_project.is_some() || shared_checkpoint.is_some());
    if let Some(p) = shared_checkpoint {
        if let Some(msg) = shared_checkpoint_reply(
            &s.conn,
            text,
            remote,
            links.take_next,
            s.github_reporting_run,
            p,
        ) {
            return Step::Reply(msg);
        }
    }
    // On a shared project whose hub does not take it, the call is answered as not taken; on any other it is not a tool here.
    if checkpoint_project.is_some() || project.as_deref().is_some_and(shared) {
        if let Some(msg) = checkpoint_reply(&s.conn, text, mesh, links, checkpoint_project) {
            return Step::Reply(msg);
        }
    }
    // ADR-0156 slice 3 (t-3205 S7): `task_transfer` for the leader the grant in force names, while it carries `move_on_quota` and has
    // not expired (a call checks the calling run again), on a project this node's own board writes (the hub's board takes it later).
    let leader_transfer = links.leader_gives.is_some()
        && checkpoint_project.is_some_and(|p| {
            identity.as_ref().is_some_and(|me| {
                links
                    .local_boards
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .and_then(|b| b.team(p).grant().cloned())
                    .is_some_and(|g| {
                        g.leader == *me
                            && g.actions
                                .contains(&agora_core::team::GrantAction::MoveOnQuota)
                            && now_ms() < g.expires_at_ms
                    })
            })
        });
    s.conn.set_leader_transfer(
        leader_transfer
            || (gives_from_here
                && shared_transfer
                    .as_ref()
                    .is_some_and(|(_, g)| now_ms() < g.expires_at_ms)),
    );
    if let Some(msg) = leader_transfer_reply(&s.conn, text, links, checkpoint_project) {
        return Step::Reply(msg);
    }
    s.conn
        .set_subtasks(local_review || links.subtasks_offered());
    // ADR-0155: a project on the node's board for its team keeps the pickup a one-machine project has (listed, answered `not_shared`
    // by the node itself); only Review takes it away.
    s.conn
        .set_take_next(!local_review && links.take_next.offered(allowed));
    if let Some(msg) = take_next_reply(&s.conn, text, mesh, links) {
        return Step::Reply(msg);
    }
    s.conn.set_preview(links.preview.is_some());
    if let Some(p) = &links.preview {
        if let Some(msg) = preview_reply(&s.conn, text, p.as_ref()) {
            return Step::Reply(msg);
        }
    }
    // ADR-0122 Amendment A: the node's own launcher asks for a shared server's program; never the broker's, never a tool.
    if let Some(l) = &links.launch {
        if let Some(msg) = launch_reply(text, s.conn.agent(), l.as_ref(), &mut s.launches.held) {
            return Step::Reply(msg);
        }
        let agent = s.conn.agent().clone();
        if launch_notice(text, &agent, &mut s.launches) {
            return Step::Silent;
        }
    }
    // ADR-0057: starting and following helpers is the node's, not the broker's.
    if let Some(h) = &links.helpers {
        if let Some(answer) = spawn_call(&s.conn, text, h, &mut s.spawn_waits, &mut s.starts) {
            return answer.map_or(Step::Waits, Step::Reply);
        }
    }
    if let Some(msg) = status_reply(&s.conn, text, mesh, remote, shares)
        .or_else(|| list_reply(&s.conn, text, mesh, remote, shares, fleet))
        .or_else(|| machines_reply(&s.conn, text, mesh, remote, fleet))
        .or_else(|| machine_load_reply(&s.conn, text, mesh, links.machine_load))
        .or_else(|| quota_reply(&s.conn, text, mesh, remote, quota))
        .or_else(|| {
            notices_reply(
                &s.conn,
                text,
                mesh,
                remote,
                (notices, notices_agreed),
                s.github_reporting_run,
            )
        })
        .or_else(|| {
            github_report_reply(
                &s.conn,
                text,
                mesh,
                remote,
                links.take_next,
                s.github_reporting_run,
            )
        })
    {
        return Step::Reply(msg);
    }
    // ADR-0147 Amendment C point 2: a task the agent completes, releases or hands on, on either board, ends a dispatched run of it
    // (forgotten when asked: a call that then fails only makes the node tell it less).
    // Not while a one-machine board takes no change: the call is refused below, and after a shutdown that is called off the run goes on.
    let refused_below =
        !local_durable && !project.as_deref().is_some_and(shared) && links.board_gate.closed();
    if let Some(task) = task_end_call(text).filter(|_| !refused_below) {
        links.dispatches.task_over(s.conn.agent(), &task);
    }
    // t-6599: a project whose durable board did not open at startup has no board this run, not an empty one in memory.
    if let Some(msg) = refused_board_reply(&s.conn, text, mesh, links.board_refused) {
        return Step::Reply(msg);
    }
    // A shared project's tasks, leases and handoffs are decided on the hub's board (ADR-0039).
    let began = Instant::now();
    let mut pause = Duration::from_millis(50);
    // ADR-0169 Amendment K (t-15843): this node's own record of what its agent says of a card on a shared board.
    // Settled once on drop with the last answer observed (including a fresh re-ask on local task.not_found, t-19503 part 2).
    let mut board_word = BoardWordGuard {
        word: shared_board_word(text, project.as_deref(), s, links),
        links,
        seen: BoardAnswer::NotAsked,
    };
    let seen = std::cell::Cell::new(BoardAnswer::NotAsked);
    while let Some(msg) = board_reply_seen(
        &s.conn,
        text,
        mesh,
        remote,
        shares,
        links.renewals,
        links.team_hub,
        Some(&seen),
    ) {
        board_word.seen = seen.get();
        // t-15731: an agent's first call can reach the hub before the news of its start. The refused call changed nothing there, so it
        // is asked again for a moment, while this very run goes on.
        if s.start_heard || !caller_unknown(&msg, s.conn.agent()) {
            s.start_heard |= answered_well(&msg);
            return Step::Reply(msg);
        }
        if began.elapsed() >= START_WAIT || !start_awaited(s, links, pause) {
            s.start_heard = true;
            return Step::Reply(msg);
        }
        pause *= 2;
    }
    board_word.seen = seen.get();
    let sent_at_ms = mono_ms();
    let local_request = (local_durable && s.conn.initialized())
        .then(|| agora_protocol::jsonrpc::parse_line(text).ok())
        .flatten();
    let lease_id = local_request.as_ref().and_then(|request| match request {
        Message::Request { id, method, params }
            if method == "tools/call"
                && matches!(
                    params["name"].as_str(),
                    Some("lease_acquire" | "lease_release")
                ) =>
        {
            Some(id.clone())
        }
        _ => None,
    });
    let durable_call = match local_request {
        Some(Message::Request { id, method, params }) if method == "tools/call" => {
            match params["name"].as_str() {
                Some(
                    "task_create"
                    | SUBTASK_TOOL
                    | "task_complete"
                    | agora_mesh::mcp::TASK_RELEASE_TOOL,
                ) => Some((id, false, None)),
                Some("task_claim") => {
                    let assignment = params["arguments"]["task_id"].as_str().and_then(|task| {
                        let owner = s.conn.agent();
                        mesh.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .check_task_claim(owner, task)
                            .ok()?;
                        Some((task.to_owned(), owner.clone()))
                    });
                    Some((id, false, assignment))
                }
                Some("handoff") if params["arguments"]["task_id"].is_string() => {
                    let assignment =
                        agora_mesh::mcp::handoff_args(&params["arguments"]).and_then(|args| {
                            let task = args.task_id?;
                            let owner = mesh
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .task_handoff_recipient(
                                    s.conn.agent(),
                                    args.to,
                                    task,
                                    args.summary,
                                    &args.refs,
                                    now_ms(),
                                )?;
                            Some((task.to_owned(), owner))
                        });
                    Some((id, true, assignment))
                }
                _ => None,
            }
        }
        _ => None,
    };
    let agent = s.conn.agent().clone();
    let initialized = s.conn.initialized();
    let mut run = |m: &mut Mesh| s.conn.handle(text, m, now_ms());
    let outcome = if let Some(id) = lease_id {
        let boards = links.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let mut mesh = mesh.lock().unwrap_or_else(|e| e.into_inner());
        let project = mesh
            .agent_info(&agent)
            .map_or("", |info| info.project.as_str());
        if !boards
            .as_ref()
            .is_some_and(|board| board.project_writable(project))
        {
            return Step::Reply(tool_reply(
                &id,
                agora_mesh::mcp::protocol_error_result(&board_unavailable(project)),
            ));
        }
        run(&mut mesh)
    } else if let Some((id, handoff, assignment)) = durable_call {
        let project = {
            let mesh = mesh.lock().unwrap_or_else(|e| e.into_inner());
            mesh.agent_info(&agent)
                .map(|agent| agent.project.clone())
                .unwrap_or_default()
        };
        let assignment = assignment.map(|(task, owner)| {
            let anchor = links.take_next.capture_task_anchor(&owner, &project);
            (task, owner, anchor)
        });
        let mut boards = links.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(boards) = boards.as_mut() {
            // t-15677: a card a flow is about to give is claimed only by that give, read under the lock the claim is written in.
            if let Some((task, ..)) = assignment.as_ref().filter(|_| !handoff) {
                if let Err(error) = boards.free_of_a_flows_give(mesh, &project, task) {
                    return Step::Reply(tool_reply(
                        &id,
                        agora_mesh::mcp::protocol_error_result(&error),
                    ));
                }
            }
            let assignment = assignment.map(|(task, owner, anchor)| {
                let anchor = anchor.filter(|a| links.take_next.task_anchor_is_current(&owner, a));
                local_board::AnchorEdit::Assign {
                    task,
                    owner,
                    anchor,
                }
            });
            let change = |m: &mut Mesh| Ok(run(m));
            let result = if handoff {
                boards.mutate_handoff(mesh, &project, &agent, assignment.as_ref(), change)
            } else {
                boards.mutate_with_anchor(mesh, &project, assignment.as_ref(), change)
            };
            match result {
                Ok(outcome) => outcome,
                Err(error) => {
                    return Step::Reply(tool_reply(
                        &id,
                        agora_mesh::mcp::protocol_error_result(&error),
                    ))
                }
            }
        } else {
            run(&mut mesh.lock().unwrap_or_else(|e| e.into_inner()))
        }
    } else {
        let mut mesh = mesh.lock().unwrap_or_else(|e| e.into_inner());
        // Asked under the lock: the board's last write takes it after the gate was closed. Nothing is changed, so the agent simply asks
        // again when the node is back.
        if links.board_gate.closed() && initialized {
            if let Some(id) = kept_tasks::board_change(text) {
                return Step::Reply(tool_reply(
                    &id,
                    agora_mesh::mcp::protocol_error_result(&agora_protocol::Error::new(
                        agora_protocol::ErrorCode::MeshUnavailable,
                    )),
                ));
            }
        }
        run(&mut mesh)
    };
    dispatch_outbound(mesh, remote, allowed);
    if let Outcome::Reply(msg) = &outcome {
        // t-19503 part 2: if a non-durable local broker answered task.not_found for an agent's
        // task_claim, task_complete, or task_release:
        // - asked and no answer -> return board.unavailable at once (never ask a second time);
        // - not asked (negative cache) -> ask the hub once;
        // - asked and freshly "not shared" -> keep task.not_found.
        if !local_durable && is_task_not_found(msg) && is_task_action(text) {
            if seen.get() == BoardAnswer::NoAnswer {
                let id = match agora_protocol::jsonrpc::parse_line(text) {
                    Ok(Message::Request { id, .. }) => id,
                    _ => json!(null),
                };
                let msg = tool_reply(
                    &id,
                    agora_mesh::mcp::protocol_error_result(&board_unavailable(
                        project.as_deref().unwrap_or(""),
                    )),
                );
                return Step::Reply(msg);
            }
            if seen.get() == BoardAnswer::NotAsked
                && remote.lock().unwrap_or_else(|e| e.into_inner()).is_some()
            {
                let fresh_seen = std::cell::Cell::new(BoardAnswer::NotAsked);
                let fresh = board_reply_fresh(
                    &s.conn,
                    text,
                    mesh,
                    remote,
                    shares,
                    links.renewals,
                    links.team_hub,
                    Some(&fresh_seen),
                );
                board_word.seen = fresh_seen.get();
                if let Some(fresh_msg) = fresh {
                    s.start_heard |= answered_well(&fresh_msg);
                    return Step::Reply(fresh_msg);
                }
            }
        }
        note_local_lease(links.renewals, mesh, s.conn.agent(), text, msg, sent_at_ms);
    }
    match outcome {
        Outcome::Reply(msg) => Step::Reply(msg),
        Outcome::Silent => Step::Silent,
        Outcome::Waiting {
            request_id,
            ask_id,
            deadline_ms,
        } => {
            s.owned.ids.insert(ask_id.clone());
            s.waiting.push((request_id, ask_id, deadline_ms));
            Step::Waits
        }
        Outcome::InboxWait {
            request_id,
            since,
            limit,
            deadline_ms,
        } => {
            if s.in_batch {
                return Step::Reply(Message::ErrorResponse {
                    id: request_id,
                    code: agora_mesh::mcp::invalid_params_error(),
                    data: Some(json!({"field": "batch"})),
                });
            }
            if s.inbox_waits.len() >= MAX_WAITS {
                let e = agora_protocol::Error::new(agora_protocol::ErrorCode::MeshTooManyAsks)
                    .with("limit", MAX_WAITS as i64);
                return Step::Reply(tool_reply(
                    &request_id,
                    agora_mesh::mcp::protocol_error_result(&e),
                ));
            }
            s.inbox_waits.push(InboxWait {
                request_id,
                since,
                limit,
                deadline_ms,
                typed: links.typed.load(Ordering::Acquire),
            });
            Step::Waits
        }
        Outcome::Cancelled { request_id } => {
            s.inbox_waits.retain(|w| w.request_id != request_id);
            if s.job_wait
                .as_ref()
                .is_some_and(|w| w.request_id == request_id)
            {
                s.job_wait = None;
            }
            cancel_request(
                &request_id,
                &mut s.waiting,
                &mut s.owned,
                &mut s.spawn_waits,
                &mut s.starts,
            );
            Step::Cancelled(request_id)
        }
    }
}

pub(super) fn send_line(w: &mut LocalStream, line: &str) -> io::Result<()> {
    w.write_all(line.as_bytes())?;
    w.write_all(b"\n")?;
    w.flush()
}

/// Sends a later answer, or keeps it for the batch that waits for it and sends that batch once it is complete.
pub(super) fn deliver(
    w: &mut LocalStream,
    batches: &mut Vec<BatchReply>,
    msg: &Message,
) -> io::Result<()> {
    let id = match msg {
        Message::Response { id, .. } | Message::ErrorResponse { id, .. } => id,
        _ => return send(w, msg),
    };
    let Some(i) = batches.iter().position(|b| b.waits_for(id)) else {
        return send(w, msg);
    };
    batches[i].take(msg.clone());
    finish_batch(w, batches, i)
}

/// Sends batch `i` and forgets it once every request in it has its answer.
pub(super) fn finish_batch(
    w: &mut LocalStream,
    batches: &mut Vec<BatchReply>,
    i: usize,
) -> io::Result<()> {
    if !batches[i].complete() {
        return Ok(());
    }
    let batch = batches.remove(i);
    match batch.line() {
        Some(line) => send_line(w, &line),
        None => Ok(()),
    }
}

/// A cancelled request gets no answer: a batch that waited for it is sent without it once nothing else is waiting.
pub(super) fn cancel_in_batches(
    w: &mut LocalStream,
    batches: &mut Vec<BatchReply>,
    id: &Value,
) -> io::Result<()> {
    match batches.iter().position(|b| b.waits_for(id)) {
        Some(i) => {
            batches[i].cancel(id);
            finish_batch(w, batches, i)
        }
        None => Ok(()),
    }
}

/// [`route`] for one value of a batch: `inbox_wait` is refused there.
pub(super) fn routed_in_batch(
    text: &str,
    s: &mut Session<'_>,
    mesh: &Arc<Mutex<Mesh>>,
    links: &Links<'_>,
) -> Step {
    // G022: refused before it is routed, whether or not messages are waiting (they stay for the next `inbox` or `inbox_wait`), so
    // the same call never flips between a result and a refusal with what the inbox holds.
    if let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(text) {
        if method == "tools/call"
            && params.get("name").and_then(Value::as_str) == Some("inbox_wait")
        {
            return Step::Reply(Message::ErrorResponse {
                id,
                code: agora_mesh::mcp::invalid_params_error(),
                data: Some(json!({"field": "batch"})),
            });
        }
    }
    s.in_batch = true;
    let step = route(text, s, mesh, links);
    s.in_batch = false;
    step
}

/// One line from the client: one message, a batch, or something to refuse (#981, #984). `Err` when the client is gone.
pub(super) fn serve_line(
    text: &str,
    w: &mut LocalStream,
    s: &mut Session<'_>,
    mesh: &Arc<Mutex<Mesh>>,
    links: &Links<'_>,
) -> io::Result<()> {
    let items = match read_line(text) {
        Line::Batch(items) => items,
        Line::Refuse(err) => return send(w, &err),
        Line::One(_) | Line::Ignore => {
            return match route(text, s, mesh, links) {
                Step::Reply(msg) => send(w, &msg),
                Step::Cancelled(id) => cancel_in_batches(w, &mut s.batches, &id),
                Step::Silent | Step::Waits => Ok(()),
            };
        }
    };
    if !s.conn.batches() {
        for err in refuse_batch(&items) {
            send(w, &err)?;
        }
        return Ok(());
    }
    let mut batch = BatchReply::default();
    for item in &items {
        match batch_item(item) {
            BatchItem::Answer(msg) => batch.answer(msg),
            BatchItem::Skip => {}
            BatchItem::Handle { msg, text } => match routed_in_batch(&text, s, mesh, links) {
                Step::Reply(msg) => batch.answer(msg),
                Step::Silent => {}
                Step::Waits => {
                    if let Message::Request { id, .. } = msg {
                        batch.wait(id);
                    }
                }
                Step::Cancelled(id) => {
                    if !batch.cancel(&id) {
                        cancel_in_batches(w, &mut s.batches, &id)?;
                    }
                }
            },
        }
    }
    s.batches.push(batch);
    let last = s.batches.len() - 1;
    finish_batch(w, &mut s.batches, last)
}

/// Whether the hook at the other end of `reader` went away, after waiting up to `d` for that, for more bytes or for `wake`. With no handle
/// the read waits its own [`POLL`], however long `d` is.
pub(super) fn hook_gone(
    reader: &mut BufReader<LocalStream>,
    wake: Option<&agora_platform::LocalWake>,
    d: Duration,
) -> bool {
    if !reader.buffer().is_empty() {
        // It wrote more than its line, which nobody reads: the end of its stream cannot be seen past that.
        std::thread::sleep(d.min(POLL));
        return false;
    }
    if let Some(wake) = wake {
        let mut seen = reader.get_ref().wait_read(wake, d);
        // A wake hides what else there is: a message that comes as the hook goes away must not be handed to nobody.
        while matches!(seen, Ok(agora_platform::WakeWait::Signalled)) {
            seen = reader.get_ref().wait_read(wake, Duration::ZERO);
        }
        if matches!(seen, Ok(agora_platform::WakeWait::TimedOut)) {
            return false;
        }
    }
    match reader.fill_buf() {
        Ok(b) => b.is_empty(),
        Err(e) => !matches!(
            e.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
        ),
    }
}

/// t-6331: the answer to a first line that asks to stand by ([`stand_of`]); `None` when it does not (or no taker follows reports), and
/// [`report_reply`] answers it. A line with a `state` is reported first: a refusal or a mail verdict is its answer, and only a plain
/// acceptance goes on to stand. The hook going away is seen as the end of its stream.
fn stand_reply(
    text: &str,
    agent: &AgentId,
    peer: Option<u32>,
    links: &Links<'_>,
    stop: &AtomicBool,
    reader: &mut BufReader<LocalStream>,
    arrived: Instant,
) -> Option<Message> {
    if text.len() > MAX_REPORT_LINE {
        return None;
    }
    let reports = links.reports.as_deref()?;
    let v: Value = serde_json::from_str(text).ok()?;
    if v.get("method").and_then(Value::as_str) != Some(REPORT_STATE_METHOD) {
        return None;
    }
    let mut ask = stand_of(&v)?;
    ask.held = arrived.elapsed();
    if ask.reported {
        // Its client waits the stand's limit, not a plain report's second (t-6388): a verdict given late in it still reaches the hook.
        let within =
            crate::hook_mail::stand_for(ask.secs).unwrap_or(crate::hook_mail::ANSWER_WITHIN);
        let answer = report_reply_within(text, agent, peer, Some(reports), arrived, within)?;
        let plain = matches!(&answer, Message::Response { result, .. } if result.get("mail").is_none() && result.get("progress").is_none());
        if !plain {
            return Some(answer);
        }
    }
    let id = v.get("id").cloned().unwrap_or(Value::Null);
    let signals = StandSignals {
        stop,
        typed: links.typed,
        typed_at: links.typed_at,
        stands: links.stands,
        replaced: &|| links.inbox_wakes.wake(agent),
        open: links.stands_open,
    };
    let wake = links.inbox_wakes.enter(agent);
    let mut hung_up =
        |d: Duration| hook_gone(reader, wake.as_ref().map(inbox_wakes::Entered::handle), d);
    Some(stand_wait(
        id,
        agent,
        peer,
        reports,
        &ask,
        &signals,
        &mut hung_up,
        &RealClock,
    ))
}

/// ADR-0200 layer 1: the answer to a first line that asks the person ([`REQUEST_PERMISSION_METHOD`]); `None` for any other line. A
/// line over [`MAX_ASK_LINE`] that names the method is refused (`input`) without being parsed. The hook going away is seen as the
/// end of its stream, as a stand's is.
fn ask_reply(
    text: &str,
    agent: &AgentId,
    peer: Option<u32>,
    links: &Links<'_>,
    stop: &AtomicBool,
    reader: &mut BufReader<LocalStream>,
    arrived: Instant,
) -> Option<Message> {
    let refused = |id: Value, reason: &str| Message::ErrorResponse {
        id,
        code: -32001,
        data: Some(json!({"code": "agent.ask_refused", "reason": reason})),
    };
    if !text.contains(REQUEST_PERMISSION_METHOD) {
        return None;
    }
    if text.len() > MAX_ASK_LINE {
        return Some(refused(Value::Null, "input"));
    }
    let v: Value = serde_json::from_str(text).ok()?;
    if v.get("method").and_then(Value::as_str) != Some(REQUEST_PERMISSION_METHOD) {
        return None;
    }
    let id = v.get("id").cloned().unwrap_or(Value::Null);
    let Some(reports) = links.reports.as_deref() else {
        return Some(refused(id, "disabled"));
    };
    let mut ask = match permission_ask_of(v.get("params")) {
        Ok(ask) => ask,
        Err(reason) => return Some(refused(id, reason)),
    };
    ask.held = arrived.elapsed();
    let mut hung_up =
        |wake: Option<&agora_platform::LocalWake>, d: Duration| hook_gone(reader, wake, d);
    Some(ask_wait(id, agent, peer, reports, &ask, stop, &mut hung_up))
}

/// ADR-0190 Amendment C decision 2: the answer to a version 3 host's prompt line (an `approval_request` or `input_request` report
/// carrying `params.request`, at most [`crate::host_ask::MAX_PROMPT_LINE`] with its newline), and the connection's side of its card
/// when one was raised; `None` for any other line, and for a run that does not speak version 3 (its line is a report as before, and
/// one over [`MAX_REPORT_LINE`] is refused). The line is checked and its state applied as a report is, with `request` taken out
/// first, so nothing else of the report path changes; only an `accepted` report goes on to the card. The request is never logged.
fn prompt_reply(
    text: &str,
    agent: &AgentId,
    peer: Option<u32>,
    links: &Links<'_>,
    arrived: Instant,
) -> Option<(Message, Option<crate::host_ask::Held>)> {
    // The cheap looks first (agent-249's S2): no line is parsed unless it could be a version 3 prompt of a run that speaks version 3,
    // so a line over [`MAX_REPORT_LINE`] from any other run is still refused by its length alone, unread.
    if text.len() + 1 > crate::host_ask::MAX_PROMPT_LINE
        || !text.contains(REPORT_STATE_METHOD)
        || !(text.contains("approval_request") || text.contains("input_request"))
        || !text.contains("\"request\"")
    {
        return None;
    }
    let reports = links.reports.as_deref()?;
    if !reports.host_answers(agent) {
        return None;
    }
    let mut v: Value = serde_json::from_str(text).ok()?;
    if v.get("method").and_then(Value::as_str) != Some(REPORT_STATE_METHOD) {
        return None;
    }
    let params = v.get_mut("params")?.as_object_mut()?;
    let event = match params.get("event").and_then(Value::as_str) {
        Some(e @ ("approval_request" | "input_request")) => e.to_string(),
        _ => return None,
    };
    if !params.contains_key("request") {
        return None;
    }
    let request = params.remove("request")?;
    let answer = report_reply(&v.to_string(), agent, peer, Some(reports), arrived)?;
    let taken = matches!(&answer, Message::Response { result, .. } if result.get("accepted") == Some(&Value::Bool(true)));
    let held = if taken {
        reports.host_prompt(agent, &event, &request)
    } else {
        None
    };
    Some((answer, held))
}

/// How long an agent that waits in `inbox_wait` or for the answer to an `ask` may sleep: until the first of its calls runs out, at most
/// [`inbox_wakes::NET`].
fn until_deadline(waits: &[InboxWait], asks: &[WaitingAsk]) -> Duration {
    let calls = waits.iter().map(|w| w.deadline_ms);
    let first = calls.chain(asks.iter().map(|a| a.2)).min();
    first.map_or(inbox_wakes::NET, |at| {
        Duration::from_millis(at.saturating_sub(now_ms())).min(inbox_wakes::NET)
    })
}

impl Session<'_> {
    /// No call is open but `inbox_wait`s and `ask`s: the answer to an `ask` comes into the asker's inbox too, so it wakes the same way.
    fn only_mail_awaited(&self) -> bool {
        self.conn.initialized()
            && self.owned.ids.len() == self.waiting.len()
            && self.spawn_waits.is_empty()
            && self.job_wait.is_none()
            && self.batches.is_empty()
            && self.starts.tickets.is_empty()
            && self.starts.outputs.is_empty()
            && self.launches.held.iter().all(|h| h.told)
    }
}

/// t-15569: the client asks for the tools again: the list it got during its agent's start had only what every agent is offered.
fn list_changed() -> Message {
    Message::Notification {
        method: "notifications/tools/list_changed".into(),
        params: json!({}),
    }
}

/// t-15569: a connection made while its agent's session is being opened ([`Door::Handshake`]). `initialize`, `ping` and `tools/list`
/// are answered from a conversation and a broker of its own, both empty: nothing of the project is read, and nothing says the agent is
/// connected. So is a request for a method nobody here answers (t-16052: opencode 2.x asks `server/discover` before `initialize`, and
/// waits for the answer): method not found at once, from the conversation's own list ([`agora_mesh::mcp::METHODS`]). Any other call,
/// one the conversation or the node ([`super::NODE_METHOD_PREFIX`]) answers, waits for the start's end, at most [`START_CALL_WAIT`].
struct Early {
    agent: AgentId,
    conn: McpConnection,
    empty: Mesh,
}

/// What a connection did before its agent was there: its `initialize`, whether it listed the tools, and the line still to be served.
struct Shaken {
    initialize: Option<String>,
    listed: bool,
    held: Option<String>,
}

impl Early {
    fn new(agent: &AgentId, spawn: bool) -> Self {
        let mut conn = McpConnection::new(agent.clone());
        if spawn {
            conn.enable_spawn();
        }
        Self {
            agent: agent.clone(),
            conn,
            empty: Mesh::new(Limits::default()),
        }
    }

    /// Serves the connection from its first line `text` until its agent is there and the peer is judged again, against the agent's own
    /// process. `None`: the connection ends (the client went away, the start failed, the endpoint stops, or it is refused).
    #[allow(clippy::too_many_arguments)] // each is one part of the connection its caller holds
    fn serve(
        mut self,
        text: String,
        reader: &mut BufReader<LocalStream>,
        line: &mut Vec<u8>,
        writer: &mut LocalStream,
        peer: Option<u32>,
        links: &Links<'_>,
        stop: &AtomicBool,
        wait: &mut ConnWait,
    ) -> Option<Shaken> {
        let reports = links.reports.as_deref()?;
        let mut shaken = Shaken {
            initialize: None,
            listed: false,
            held: None,
        };
        let mut since = Instant::now();
        let mut next = Some(text);
        while !stop.load(Ordering::Acquire) {
            // Judged before each line: one that comes once the agent is there is answered by the agent's own conversation.
            let door = reports.door(&self.agent, peer);
            match door {
                Door::Judged(true) => {
                    shaken.held = next.or(shaken.held);
                    return Some(shaken);
                }
                Door::Judged(false) => {
                    let _ = send(writer, &outside_agent());
                    return None;
                }
                // The start failed and its agent is gone: what was allowed under it ends with it.
                Door::Unheld => return None,
                Door::Handshake => wait.begin(),
                Door::Wait => wait.still(&self.agent, WaitsFor::Process),
                Door::Busy => wait.still(&self.agent, WaitsFor::Supervisor),
            }
            // While the supervisor is busy it is not known whether the start still runs: the line waits.
            if door == Door::Handshake {
                if let Some(text) = next.take() {
                    if !self.answered(&text, writer, &mut shaken)? {
                        since = Instant::now();
                        shaken.held = Some(text);
                    }
                    continue;
                }
            }
            if next.is_some() {
                std::thread::sleep(POLL);
                continue;
            }
            // Nothing is read while a line waits, so a client that goes away meanwhile is seen only after the wait, which is bounded.
            if let Some(held) = &shaken.held {
                if since.elapsed() >= START_CALL_WAIT {
                    send(writer, &too_early(held)?).ok()?;
                    shaken.held = None;
                }
                std::thread::sleep(POLL);
                continue;
            }
            let room = (MAX_LINE + 1).saturating_sub(line.len()) as u64;
            match read_mesh_line(reader, line, room, false, &mut false) {
                Ok(0) => return None,
                Ok(_) if line.len() > MAX_LINE => return None,
                Ok(_) if line.ends_with(b"\n") => {
                    let read = std::str::from_utf8(line).ok()?.trim().to_string();
                    line.clear();
                    next = Some(read).filter(|t| !t.is_empty());
                }
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => return None,
            }
        }
        None
    }

    /// Whether `text` was dealt with here (`false`: it waits for the agent); `None` when the client is gone.
    fn answered(
        &mut self,
        text: &str,
        writer: &mut LocalStream,
        shaken: &mut Shaken,
    ) -> Option<bool> {
        let method = match read_line(text) {
            Line::One(Message::Request { method, .. }) => method,
            // A notification has no answer; none of them changes anything here.
            Line::One(_) | Line::Ignore => return Some(true),
            Line::Refuse(err) => return send(writer, &err).ok().map(|()| true),
            Line::Batch(_) => return Some(false),
        };
        let unknown = !agora_mesh::mcp::knows_method(&method)
            && !method.starts_with(super::NODE_METHOD_PREFIX);
        if !unknown && !matches!(method.as_str(), "initialize" | "ping" | "tools/list") {
            return Some(false);
        }
        let Outcome::Reply(mut msg) = self.conn.handle(text, &mut self.empty, now_ms()) else {
            return Some(false);
        };
        if let Message::Response { result, .. } = &mut msg {
            match method.as_str() {
                "initialize" => {
                    result["capabilities"]["tools"]["listChanged"] = json!(true);
                    shaken.initialize = Some(text.to_string());
                }
                "tools/list" => shaken.listed = true,
                _ => {}
            }
        }
        send(writer, &msg).ok().map(|()| true)
    }
}

/// The answer to a call that waited [`START_CALL_WAIT`] for its agent's start; `None` for a batch, whose connection ends instead.
fn too_early(line: &str) -> Option<Message> {
    let error = agora_protocol::Error::new(agora_protocol::ErrorCode::MeshTimeout);
    match read_line(line) {
        Line::One(Message::Request { id, method, .. }) if method == "tools/call" => Some(
            tool_reply(&id, agora_mesh::mcp::protocol_error_result(&error)),
        ),
        Line::One(Message::Request { id, .. }) => Some(Message::ErrorResponse {
            id,
            code: -32001,
            data: Some(json!({"code": error.code.as_str()})),
        }),
        _ => None,
    }
}

/// A long timeout only for the first bytes of a new line. read_until can
/// issue multiple reads, so a fragment needs POLL again before it continues.
fn read_mesh_line(
    reader: &mut BufReader<LocalStream>,
    line: &mut Vec<u8>,
    room: u64,
    idle: bool,
    long: &mut bool,
) -> io::Result<usize> {
    if idle && !*long {
        *long = reader
            .get_ref()
            .set_read_timeout(Some(Duration::from_secs(5)))
            .is_ok();
    }
    if *long && (!idle || !reader.fill_buf()?.contains(&b'\n')) {
        // A client that wrote and closed: what it wrote is still read (macOS refuses the timeout then).
        reader.get_ref().set_read_timeout_or_closed(Some(POLL))?;
        *long = false;
    }
    reader.take(room).read_until(b'\n', line)
}

/// One connection: newline-delimited JSON-RPC in, replies out. Questions that wait for an answer are polled each
/// time the read times out, so a pending `ask` never blocks the agent's other calls.
pub(super) fn serve(
    stream: LocalStream,
    agent: &AgentId,
    mesh: &Arc<Mutex<Mesh>>,
    links: &Links<'_>,
    stop: &AtomicBool,
) {
    // t-6388: a report's hook waits only so long, counted from here (the session below may wait on the supervisor before a line is read).
    let arrived = Instant::now();
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let _ = read_half.set_read_timeout(Some(POLL));
    let mut reader = BufReader::new(read_half);
    let mut writer = stream;
    let mut conn = McpConnection::new(agent.clone());
    if links.helpers.is_some() {
        conn.enable_spawn();
    }
    let mut wait = ConnWait::default();
    let mut s = Session {
        conn,
        github_reporting_run: links
            .take_next
            .bind_github_reporting_run(agent, stop, &mut wait),
        waiting: Vec::new(),
        owned: ConnectionAsks {
            mesh,
            agent,
            ids: HashSet::new(),
        },
        spawn_waits: Vec::new(),
        inbox_waits: Vec::new(),
        job_wait: None,
        in_batch: false,
        starts: ConnectionStarts {
            helpers: links.helpers.clone(),
            tickets: HashSet::new(),
            outputs: HashSet::new(),
        },
        batches: Vec::new(),
        host_seen: 0,
        launches: LaunchesHeld {
            launcher: links.launch.clone(),
            agent: agent.clone(),
            held: Vec::new(),
        },
        team_probe_failed: None,
        closing: stop,
        start_heard: false,
    };
    let mut counted = WaitsCounted { mesh, agent, n: 0 };
    let mut line: Vec<u8> = Vec::new();
    let mut first = true;
    let mut long = false;
    let mut plain = false;
    let mut checked: Option<Instant> = None;
    let mut woken: Option<inbox_wakes::Entered> = None;
    while !stop.load(Ordering::Acquire) {
        counted.sync(s.inbox_waits.len());
        // At most one byte past the limit is read into the line: a client that keeps sending without a newline is cut off
        // there, instead of growing the line (and holding this loop) for as long as it sends.
        let room = (MAX_LINE + 1).saturating_sub(line.len()) as u64;
        // F518450: unregister shuts the stream down even just before the read.
        // Do not infer the run's mode from the absence of a pending notice.
        let mail_only = line.is_empty() && reader.buffer().is_empty() && s.only_mail_awaited();
        let waits = !s.inbox_waits.is_empty() || !s.waiting.is_empty();
        let quiet = mail_only && (waits || cfg!(unix));
        if quiet && !plain && checked.is_none_or(|last| last.elapsed() >= Duration::from_secs(5)) {
            // A busy supervisor can give a temporary negative at startup.
            checked = Some(Instant::now());
            plain = s.github_reporting_run.is_some_and(|run| {
                links
                    .take_next
                    .live_gate()
                    .is_some_and(|gate| gate.plain_mesh_run(agent, run))
            });
        }
        // t-13368: with nothing open but `inbox_wait` and `ask` it sleeps until mail, a person's input, the call's end or the client
        // wakes it.
        let read = if quiet && plain && waits {
            match &woken {
                Some(w) => {
                    if w.wait(reader.get_ref(), until_deadline(&s.inbox_waits, &s.waiting)) {
                        read_mesh_line(&mut reader, &mut line, room, false, &mut long)
                    } else {
                        Err(io::ErrorKind::WouldBlock.into())
                    }
                }
                None => {
                    woken = links.inbox_wakes.enter(agent);
                    if woken.is_some() {
                        // One look first: what came before the handle was there gave it no signal.
                        Err(io::ErrorKind::WouldBlock.into())
                    } else {
                        read_mesh_line(&mut reader, &mut line, room, false, &mut long)
                    }
                }
            }
        } else {
            let idle = quiet && plain && !waits;
            read_mesh_line(&mut reader, &mut line, room, idle, &mut long)
        };
        match read {
            Ok(0) => break,
            Ok(_) if line.len() > MAX_LINE => break,
            Ok(_) if line.ends_with(b"\n") => {
                // MCP's stdio transport is UTF-8: a line that is not is a parse error, never read with replacement characters.
                let Ok(mut text) = std::str::from_utf8(&line).map(|t| t.trim().to_string()) else {
                    line.clear();
                    let err = Message::ErrorResponse {
                        id: Value::Null,
                        code: agora_mesh::mcp::PARSE_ERROR,
                        data: None,
                    };
                    if send(&mut writer, &err).is_err() {
                        break;
                    }
                    continue;
                };
                line.clear();
                if text.is_empty() {
                    continue;
                }
                // ADR-0118: a state report is the first line of a connection of its own: answered, then the connection ends.
                let opening = std::mem::take(&mut first);
                if opening {
                    // T80: the process that connected, which the node checks is inside the agent's own tree.
                    let peer = writer.peer().ok().map(|p| p.pid);
                    // ADR-0200 layer 1: a permission hook's question holds this thread until it is answered or ends.
                    if let Some(answer) =
                        ask_reply(&text, agent, peer, links, stop, &mut reader, arrived)
                    {
                        let _ = send(&mut writer, &answer);
                        break;
                    }
                    // ADR-0190 Amendment C: a version 3 host's prompt line is acknowledged as a report; when it raised a card, this
                    // thread then holds the connection as the card's answer channel until its one answer, its card's close, or its end.
                    if let Some((answer, held)) = prompt_reply(&text, agent, peer, links, arrived) {
                        let sent = send(&mut writer, &answer).is_ok();
                        if let (Some(held), Some(reports)) = (held, links.reports.as_deref()) {
                            let end = if sent {
                                crate::host_ask::serve_held(&held, &mut writer, &mut reader, stop)
                            } else {
                                crate::host_ask::HeldEnd::Gone
                            };
                            if matches!(
                                end,
                                crate::host_ask::HeldEnd::Gone | crate::host_ask::HeldEnd::Stopped
                            ) {
                                reports.host_held_gone(agent, held.conn);
                            }
                        }
                        break;
                    }
                    // t-6331: a report that asks to stand by in the run's `Stop` hook holds this thread until the stand ends.
                    if let Some(answer) =
                        stand_reply(&text, agent, peer, links, stop, &mut reader, arrived)
                    {
                        let _ = send(&mut writer, &answer);
                        break;
                    }
                    // ADR-0196 (B): an open is checked by the taker (the run's token, the process inside the agent) as a report is.
                    if let Some(answer) =
                        open_url_reply(&text, agent, peer, links.reports.as_deref())
                    {
                        let _ = send(&mut writer, &answer);
                        break;
                    }
                    if let Some(answer) =
                        report_reply(&text, agent, peer, links.reports.as_deref(), arrived)
                    {
                        let _ = send(&mut writer, &answer);
                        break;
                    }
                    // ADR-0158: any other first line is served only from the agent's own process or one below it. The rest of the
                    // connection is never judged again: it is the same process.
                    match at_the_door(links.reports.as_deref(), agent, peer, stop, &mut wait) {
                        (Door::Judged(true) | Door::Unheld, waited) => {
                            // It came before the run it now belongs to was there to be bound.
                            if waited && s.github_reporting_run.is_none() {
                                s.github_reporting_run = links
                                    .take_next
                                    .bind_github_reporting_run(agent, stop, &mut wait);
                            }
                        }
                        (Door::Judged(false) | Door::Wait | Door::Busy, _) => {
                            let _ = send(&mut writer, &outside_agent());
                            break;
                        }
                        (Door::Handshake, _) => {
                            let early = Early::new(agent, links.helpers.is_some());
                            let Some(shaken) = early.serve(
                                text,
                                &mut reader,
                                &mut line,
                                &mut writer,
                                peer,
                                links,
                                stop,
                                &mut wait,
                            ) else {
                                break;
                            };
                            s.github_reporting_run = links
                                .take_next
                                .bind_github_reporting_run(agent, stop, &mut wait);
                            // The connection's own conversation starts now: what it answers to `initialize` was already said.
                            wait.for_locks(agent, mesh, links.local_boards, stop);
                            if let Some(init) = &shaken.initialize {
                                let _ = route(init, &mut s, mesh, links);
                            }
                            if shaken.listed && send(&mut writer, &list_changed()).is_err() {
                                break;
                            }
                            match shaken.held {
                                Some(held) => text = held,
                                None => continue,
                            }
                        }
                    }
                }
                if opening {
                    wait.for_locks(agent, mesh, links.local_boards, stop);
                }
                if serve_line(&text, &mut writer, &mut s, mesh, links).is_err() {
                    break;
                }
            }
            // A partial line (the read timed out mid-line): keep what arrived and wait for the rest.
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(_) => break,
        }
        if line.len() > MAX_LINE {
            break;
        }
        // Answer asks whose reply arrived or whose time ran out.
        let batches = &mut s.batches;
        if poll_asks(&mut s.waiting, &mut s.owned, &s.conn, |msg| {
            deliver(&mut writer, batches, msg)
        })
        .is_err()
        {
            return;
        }
        if poll_spawn(&mut s.spawn_waits, &mut s.starts, agent, |msg| {
            deliver(&mut writer, batches, msg)
        })
        .is_err()
        {
            return;
        }
        if let Some(msg) = jobs::poll(&mut s.job_wait) {
            if deliver(&mut writer, batches, &msg).is_err() {
                return;
            }
        }
        // ADR-0133: a server whose item was removed or changed, or whose agent ended, is told to close (once).
        if let Some(l) = s.launches.launcher.clone() {
            for h in s.launches.held.iter_mut().filter(|h| !h.told) {
                if l.revoked(agent, &h.item, &h.launch_id) {
                    h.told = true;
                    let notice = json!({"jsonrpc": "2.0", "method": SHARED_LAUNCH_CLOSE, "params": {"item": h.item}});
                    if writeln!(writer, "{notice}").is_err() {
                        return;
                    }
                }
            }
        }
        // ADR-0190 decision 3 (slice 4): a host-mode run's wake, written once by each of its connections that is past `initialize`
        // (the one `agora mesh stdio` holds), never by a report connection (it ends after its first line). The bridge passes it on
        // to the host's MCP client as it is.
        if s.conn.initialized() {
            if let Some(line) = links.host_notices.unwritten(
                agent,
                s.github_reporting_run,
                &mut s.host_seen,
                std::time::Instant::now(),
            ) {
                if writeln!(writer, "{line}").is_err() {
                    return;
                }
            }
        }
        if poll_inbox(
            &mut s.inbox_waits,
            s.owned.mesh,
            &s.conn,
            links.typed.load(Ordering::Acquire),
            Some(links.inbox_wake),
            |msg| deliver(&mut writer, batches, msg),
        )
        .is_err()
        {
            return;
        }
        counted.sync(s.inbox_waits.len());
    }
    // ADR-0133: the agent ended or the node stops: every server this connection's launcher still holds is told to close before the
    // connection goes (the launcher also closes its server when the connection ends).
    for h in s.launches.held.iter().filter(|h| !h.told) {
        let notice =
            json!({"jsonrpc": "2.0", "method": SHARED_LAUNCH_CLOSE, "params": {"item": h.item}});
        let _ = writeln!(writer, "{notice}");
    }
    let _ = writer.shutdown();
}
