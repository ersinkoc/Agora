//! The node's mesh server: one MCP endpoint per local agent (ADR-0008), backed by a node-local broker. Agents on the
//! same machine coordinate with no hub (nodes are autonomous); a hub-side broker for agents on different machines
//! comes later, behind the same tools.
//!
//! Each agent gets its own local socket (owner-only). Whatever connects to it *is* that agent as far as the broker
//! is concerned, so the socket is only ever handed to that agent's process (through its MCP configuration); an agent
//! cannot reach another's socket by guessing a name in a tool call, because no call names a sender.

use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agora_core::AgentId;
use agora_mesh::broker::{AgentInfo, AskStatus, Limits, Mesh};
use agora_mesh::mcp::{
    batch_item, read_line, refuse_batch, BatchItem, BatchReply, HandoffArgs, Line, McpConnection,
    Outcome, SendMessageArgs, BOARD_TOOLS, SUBTASK_TOOL,
};
use agora_platform::{local_listen_agent, LocalStream};
use agora_protocol::jsonrpc::{to_line, Message};
use agora_protocol::v1::event::Body;
use serde_json::{json, Value};

use crate::lease_renewal::{self, Outcome as RenewOutcome, Renewals};

mod conn_wait;
mod connection;
pub(crate) mod flow_driver;
pub(crate) mod flow_writer;
pub(crate) mod hub_team;
mod in_order;
mod inbox_wakes;
mod jobs;
mod kept_tasks;
pub use hub_team::{reset_kept, KeptNumbers, ResetKeptRefused};
pub(crate) use kept_tasks::doctor_checks as kept_task_doctor_checks;
mod leases;
mod local_board;
pub(crate) use local_board::{former_keys, rows_aside, team_aside};
mod replies;
mod server;
pub(crate) mod team_writer;
pub(crate) use team_writer::{TeamCommand, TeamRequest};

use conn_wait::{ConnWait, WaitsFor};
use connection::*;
pub(crate) use leases::LeaseRenewals;
use leases::*;
use replies::*;
pub(crate) use server::BoundTransfer;

/// How long an agent's board call waits for the hub before it is treated as unreachable.
const BOARD_WAIT: Duration = Duration::from_secs(10);
/// t-2128 S7c: how long a leader's `task_give` on a shared project waits: past the hub's own wait for the target's machine (30 s) and
/// the uplink's for any request (`uplink_client::POST_DEADLINE`, 40 s), so the leader reads the hub's answer whenever one comes.
const GIVE_WAIT: Duration = Duration::from_secs(45);
/// t-3205 S11b: how long a leader's `task_transfer` on a shared project waits: past the hub's own waits for the target's machine (5 s
/// for the probe, then 30 s for the dispatch) and the uplink's for any request (40 s), as a give waits.
const TRANSFER_WAIT: Duration = Duration::from_secs(45);
/// t-15731: how long an agent's first board call is asked again while the hub has not heard of the agent's start.
const START_WAIT: Duration = Duration::from_secs(3);
/// t-6058: how long a leader's call waits for a busy supervisor before it answers `board.unavailable`.
const LEADER_RUN_WAIT: Duration = Duration::from_secs(2);
/// How long "this project is not shared" is believed before the hub is asked again.
const LOCAL_FOR: Duration = Duration::from_secs(10);
/// t-6321: how long a run of a kind without mesh tools may go without anything connecting to its socket before it is said to have no
/// mail route (a client takes a few seconds to start; a person may also run one by hand inside a plain shell).
const NO_ROUTE_AFTER: Duration = Duration::from_secs(120);
/// A machine and an agent on it, as a team names its leader (`(node, agent)`).
type NodeAgent = (String, String);
/// t-6321: each shared project's leader as the hub's board last said it (`None`: none), and when it was asked.
type HubLeaders = HashMap<String, HubLeader>;

/// One project's entry in [`HubLeaders`].
struct HubLeader {
    asked: Instant,
    leader: Option<NodeAgent>,
    ask: HubAsk,
}

/// t-15390: where the ask for a project's leader stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HubAsk {
    /// The first one is on its way: nothing is known yet, which is not the same as "no leader".
    First,
    /// No answer to the newest one (yet): what was known before stays, and it is asked again after [`HUB_LEADER_AGAIN`].
    Unanswered,
    Answered,
}

impl HubLeader {
    fn fresh(&self) -> bool {
        let keep = if self.ask == HubAsk::Answered {
            HUB_LEADER_FOR
        } else {
            HUB_LEADER_AGAIN
        };
        self.asked.elapsed() < keep
    }
}

/// t-6321: how long a shared project's leader as the hub's board said it is kept ([`MeshServer::hub_leader_of`]).
const HUB_LEADER_FOR: Duration = Duration::from_secs(60);
/// t-15390: how soon it is asked again when no answer came (the link was away, or the answer is late).
const HUB_LEADER_AGAIN: Duration = Duration::from_secs(10);

/// ADR-0155 (t-3069): what the node knows of its hub's board and a shared project's team tools. No hub, or one that did not agree
/// `team.v1`: none. A hub that agreed it may be older than its team tools (a release with `team.v1` answers them `invalid_message`), so
/// the first `tools/list` that could list them asks; the answer holds until the link ends or the next Welcome.
const HUB_TEAM_OFF: u8 = 0;
const HUB_TEAM_UNKNOWN: u8 = 1;
const HUB_TEAM_ON: u8 = 2;
const HUB_TEAM_LACKS: u8 = 3;
const POLL: Duration = Duration::from_millis(100);
/// #1093: how long an agent that joins again waits for its endpoint's lock while something else holds it. A process the node starts
/// holds a copy of every open descriptor from its fork until it runs its program (under load, and with a sandbox set up in between,
/// a while), so the lock of an endpoint that just closed can outlive it for a moment. Waited out under the supervisor's lock (a
/// launch or resume joins the mesh), so short; only a lock that is held is waited for. The same bound covers waiting for a closing
/// of the agent's previous endpoint that is still under way (`MeshServer::leaving`).
const RELISTEN_WAIT: Duration = Duration::from_millis(500);
/// A longer line is a broken or hostile client; the connection is closed.
const MAX_LINE: usize = 1024 * 1024;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Where the monotonic clock of the lease renewals starts: far above zero, so a time before this run (a kept row's grant, reckoned
/// back from its wall-clock age) is still a number on it. 2^40 ms is about 35 years.
const MONO_OFFSET_MS: u64 = 1 << 40;

/// The node's clock in milliseconds for the lease renewals (ADR-0039): it never goes back as the wall clock can. It also moves on while
/// the machine sleeps (`Instant` stops then on Linux and macOS), so a laptop that slept past a lease's TTL finds the lease ended, as the
/// hub did, and does not take it back. A wall clock set forward makes leases end early on the node (they are then not renewed), never
/// late.
fn mono_ms() -> u64 {
    static CLOCK: std::sync::Mutex<Option<LeaseClock>> = std::sync::Mutex::new(None);
    // Both clocks are read under the lock, so two threads never hand it their readings in the wrong order.
    let mut clock = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mono, wall) = (Instant::now(), now_ms());
    clock
        .get_or_insert(LeaseClock {
            at: MONO_OFFSET_MS,
            mono,
            wall,
        })
        .now(mono, wall)
}

/// What [`mono_ms`] saw last.
struct LeaseClock {
    at: u64,
    mono: Instant,
    wall: u64,
}

impl LeaseClock {
    /// The last time plus what passed since, by the clock that ran further. F518221: this used to be the highest time ever seen, reckoned
    /// from the node's start, so after one look at a wall clock that read hours ahead and was set right the time stood still for those
    /// hours: no lease was renewed, the hub ended them, and their agents were not told.
    fn now(&mut self, mono: Instant, wall: u64) -> u64 {
        let ran = u64::try_from(mono.saturating_duration_since(self.mono).as_millis())
            .unwrap_or(u64::MAX);
        self.at = self
            .at
            .saturating_add(ran.max(wall.saturating_sub(self.wall)));
        (self.mono, self.wall) = (mono, wall);
        self.at
    }
}

/// Beside the ledger (`<data>/sessions/lease-renewals.json`): the shared-board leases the node renews, kept across a node restart
/// for the agents it takes up again (ADR-0039).
pub const LEASE_RENEWALS_FILE: &str = "lease-renewals.json";

/// Beside the ledger (`<data>/sessions/mesh-ids`): the end of the ids this node's broker reserved, where the next reservation
/// starts (#965).
pub const MESH_IDS_FILE: &str = "mesh-ids";

/// Ids one reservation covers. The per-agent rate limit (30 messages a minute) keeps even a thousand agents far below it for
/// months; a run that nears the end reserves the next range.
const IDS_PER_RESERVATION: u64 = 1_000_000_000;

/// Reserves the next range of ids for `mesh` in `file` before any of it is handed out (#965), so no run of the broker numbers a
/// message with an id an earlier run used: an agent kept across a restart (ADR-0079) carries its `inbox` cursor over, and a new
/// message numbered at or below it would be hidden from it. The range starts at the largest of the end the last reservation wrote,
/// the clock in microseconds and the broker's next id. When the file cannot be read (other than missing) or written, nothing new is
/// reserved and a broker with no range hands out no id until a later try succeeds: a reused id would be lost silently, a
/// refused message is said (`mesh.unavailable`). Returns whether a range was reserved.
/// The highest first id a reservation starts from: far below the end of the numbers, so a damaged file (or a restored durable
/// handoff's number) can never make the counter overflow.
pub(crate) const MAX_FIRST_ID: u64 = u64::MAX / 2;

fn reserve_ids(mesh: &Mutex<Mesh>, file: &Path) -> bool {
    let lock = || mesh.lock().unwrap_or_else(|e| e.into_inner());
    let floor = match std::fs::read_to_string(file) {
        Ok(text) => text.trim().parse::<u64>().ok(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Some(0),
        Err(_) => None,
    };
    let Some(floor) = floor else {
        lock().hold_unreserved_ids();
        return false;
    };
    let next = lock().next_id();
    // Capped far below the end of the numbers, so a damaged file can never make the counter overflow.
    let first = floor
        .max(now_ms().saturating_mul(1000))
        .max(next)
        .clamp(1, MAX_FIRST_ID);
    let ceiling = first.saturating_add(IDS_PER_RESERVATION);
    if agora_platform::write_private(file, ceiling.to_string().as_bytes()).is_err() {
        lock().hold_unreserved_ids();
        return false;
    }
    lock().reserve_ids(first, ceiling);
    true
}

/// How a mesh message for an agent on another node leaves this node (ADR-0031). The uplink implements it.
pub trait RemoteLink: Send + Sync {
    /// Hands one message to the hub. `done` is called once: `Ok(())` when the target node took it, or the error code
    /// (`node.offline` when there is no hub connection, `node.unknown`, `node.timeout`, `mesh.recipient_unknown`, ...).
    /// Must not block.
    fn post(
        &self,
        from_agent: &str,
        to: &str,
        body: &str,
        refs: &[String],
        done: Box<dyn FnOnce(Result<(), String>) + Send>,
    );

    /// [`Self::post`] with the message's own id and the message it answers (ADR-0074). The default drops them, as an older link would.
    fn post_linked(
        &self,
        from_agent: &str,
        to: &str,
        body: &str,
        refs: &[String],
        _link: &agora_mesh::broker::PostLink<'_>,
        done: Box<dyn FnOnce(Result<(), String>) + Send>,
    ) {
        self.post(from_agent, to, body, refs, done);
    }

    /// ADR-0175 decision 6 (t-6332 B3): hands the hub this node's notice about its agent `from_agent` for `to` (`<node>/<agent>`), as
    /// `MeshPost.node_notice` = `word` with `body` its words ([`agora_mesh::broker::WaitNotice::post_body`]), answering the message
    /// `link` names. Only the node sends one, never an agent's post. `done` as for [`Self::post`]. The default says the link does not
    /// carry notices, as an older link would.
    fn post_notice(
        &self,
        _from_agent: &str,
        _to: &str,
        _word: &str,
        _body: &str,
        _link: &agora_mesh::broker::PostLink<'_>,
        done: Box<dyn FnOnce(Result<(), String>) + Send>,
    ) {
        done(Err("protocol.capability_missing".into()));
    }

    fn shared_task_release(&self) -> bool {
        false
    }

    /// Asks the hub to run a mesh tool on a project's shared board (ADR-0039). `done` is called once. Must not block.
    /// The default says the hub cannot be reached, so a link that does not know boards leaves everything local.
    fn board(
        &self,
        _from_agent: &str,
        _project: &str,
        _tool: &str,
        _arguments_json: &str,
        done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
    ) {
        done(Err(BoardError::Link("node.offline")));
    }

    /// ADR-0155 Amendment A. Only the node can stamp a dispatch failure. Legacy links omit the reason.
    fn release_dispatch(
        &self,
        from_agent: &str,
        project: &str,
        arguments_json: &str,
        _reason: agora_protocol::v1::DispatchFailureReason,
        done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
    ) {
        self.board(
            from_agent,
            project,
            "task_dispatch_release",
            arguments_json,
            done,
        );
    }

    /// ADR-0130 Amendment B: the `task_claim` of a person's dispatch, carrying the hub's reference and the claiming run. The default
    /// drops both and makes the plain claim, as a link that does not know references would. `done` is called once. Must not block.
    fn claim_dispatched(
        &self,
        from_agent: &str,
        project: &str,
        arguments_json: &str,
        _run: [u8; 16],
        _dispatch_ref: &[u8],
        done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
    ) {
        self.board(from_agent, project, "task_claim", arguments_json, done);
    }

    /// ADR-0143: report an investigation and propose a draft with the node's run attestation.
    fn report_github(
        &self,
        _from_agent: &str,
        _project: &str,
        _arguments_json: &str,
        _run: [u8; 16],
        done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
    ) {
        done(Err(BoardError::Link("node.offline")));
    }

    /// ADR-0156 slice 3 (t-3205 S8): the holder's `task_checkpoint` on a shared project's board, stamped with the calling run `run`.
    /// `done` is called once. Must not block.
    fn checkpoint(
        &self,
        _from_agent: &str,
        _project: &str,
        _arguments_json: &str,
        _run: [u8; 16],
        done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
    ) {
        done(Err(BoardError::Link("node.offline")));
    }

    /// ADR-0155 slice 2 (t-2128 S7c): the leader's `task_give` on a shared project's board, stamped with the calling run `run`. `done`
    /// is called once, with the target machine's answer as the hub relays it. Must not block.
    fn give(
        &self,
        _from_agent: &str,
        _project: &str,
        _arguments_json: &str,
        _run: [u8; 16],
        done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
    ) {
        done(Err(BoardError::Link("node.offline")));
    }

    /// t-3205 S11b: the leader's `task_transfer` on a shared project's board, stamped with the calling run `run`. `done` is called once,
    /// with the hub's answer (the hand-on's result, or the hub's or the target machine's refusal). Must not block.
    fn transfer(
        &self,
        _from_agent: &str,
        _project: &str,
        _arguments_json: &str,
        _run: [u8; 16],
        done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
    ) {
        done(Err(BoardError::Link("node.offline")));
    }

    /// ADR-0130 Amendment C (t-6547): an agent's `project_notices` read of its own project `project`, stamped with the calling run `run`.
    /// `done` is called once, with the hub's answer. Must not block.
    fn project_notices(
        &self,
        _from_agent: &str,
        _project: &str,
        _arguments_json: &str,
        _run: [u8; 16],
        done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
    ) {
        done(Err(BoardError::Link("node.offline")));
    }

    /// ADR-0131: asks the hub's board for the next task for run `run` of `from_agent`, with the node's request sequence `seq` (0 asks
    /// only for what the hub committed). `done` is called once. Must not block.
    fn take_next(
        &self,
        _from_agent: &str,
        _project: &str,
        _run: [u8; 16],
        _seq: u64,
        done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
    ) {
        done(Err(BoardError::Link("node.offline")));
    }
}

/// ADR-0131: who says which run an agent is now, and whether it may ask for the next task (the supervisor knows its run and its mode).
pub trait TakeNextGate: Send + Sync {
    /// The run of `agent` now, or why it may not ask (`unknown_run`; `skips_permissions` while its mode acts without asking).
    fn run(&self, agent: &AgentId) -> Result<[u8; 16], &'static str>;

    /// A positive answer rules out unsolicited ADR-0190 notices for this run.
    /// Unknown modes and a busy supervisor keep the short read timeout.
    fn plain_mesh_run(&self, _agent: &AgentId, _run: [u8; 16]) -> bool {
        false
    }

    fn reporting_run(&self, agent: &AgentId) -> Result<[u8; 16], &'static str> {
        self.run(agent)
    }

    fn task_anchor(
        &self,
        _agent: &AgentId,
        _project: &str,
    ) -> Option<agora_protocol::v1::TaskAnchor> {
        None
    }
}

/// ADR-0131: the node's side of `task_take_next`: its policy (`mesh.take_next`), whether the hub's link agreed on
/// `board.take_next.v1`, who names the run, and each run's next request sequence (none until the hub's committed one is known: a
/// run asks with 0 first, after a node restart or a reattachment too). One request at a time per agent: another while one is under way
/// is answered `rate.limited` at once, never queued (agora-ac's read of 933356be).
#[derive(Default)]
pub struct TakeNext {
    allowed: AtomicBool,
    agreed: AtomicBool,
    gate: Mutex<RunSources>,
    seqs: Mutex<HashMap<AgentId, ([u8; 16], u64)>>,
    under_way: Mutex<HashSet<AgentId>>,
}

/// A kept agent can reconnect while the supervisor is still taking up other agents.
/// Only connection setup reads these ids. Tool calls still require the live gate.
#[derive(Default)]
struct RunSources {
    live: Option<Arc<dyn TakeNextGate>>,
    starting: HashMap<AgentId, [u8; 16]>,
}

/// An agent's request under way; it is no longer when this goes.
struct UnderWay<'a>(&'a TakeNext, AgentId);

impl Drop for UnderWay<'_> {
    fn drop(&mut self) {
        self.0
            .under_way
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.1);
    }
}

impl TakeNext {
    fn live_gate(&self) -> Option<Arc<dyn TakeNextGate>> {
        self.gate
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .live
            .clone()
    }

    fn starting_run(&self, agent: &AgentId, run: Option<[u8; 16]>) {
        let mut sources = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        if sources.live.is_none() {
            if let Some(run) = run {
                sources.starting.insert(agent.clone(), run);
            } else {
                sources.starting.remove(agent);
            }
        }
    }

    fn capture_task_anchor(
        &self,
        agent: &AgentId,
        project: &str,
    ) -> Option<agora_protocol::v1::TaskAnchor> {
        let gate = self.live_gate()?;
        let anchor = gate.task_anchor(agent, project);
        if anchor.is_none() {
            crate::log_line!("local board: assignment context unavailable from the active run");
        }
        anchor
    }

    fn task_anchor_is_current(
        &self,
        agent: &AgentId,
        anchor: &agora_protocol::v1::TaskAnchor,
    ) -> bool {
        let current = anchor.context.as_ref().is_some_and(|ctx| {
            self.reporting_run(agent)
                .is_ok_and(|observed| observed.as_slice() == ctx.run_id)
        });
        if !current {
            crate::log_line!("local board: assignment context no longer matches an attested run");
        }
        current
    }

    fn reporting_run(&self, agent: &AgentId) -> Result<[u8; 16], &'static str> {
        let gate = self.live_gate().ok_or("unknown_run")?;
        gate.reporting_run(agent)
    }

    fn github_reporting_run(&self, agent: &AgentId) -> Result<[u8; 16], &'static str> {
        self.reporting_run_within(agent, Duration::from_millis(250))
    }

    /// t-6058: the calling run of a leader's call (`task_give`, `task_transfer`), as the supervisor runs it now, asked again while the
    /// supervisor is busy for up to [`LEADER_RUN_WAIT`]: a launch or a stop holds it for a moment, more under load, and a leader's call
    /// that met it answered `board.unavailable` at once (hub_dial adr_0155, e2e-task-handon). Called on the tool call's own thread with
    /// no lock held; it never blocks on the supervisor (`reporting_run` only tries it), so a launch that closes this endpoint while it
    /// holds the supervisor cannot wait on it. Past the wait it is still `supervisor_busy`.
    pub(super) fn leader_reporting_run(&self, agent: &AgentId) -> Result<[u8; 16], &'static str> {
        self.reporting_run_within(agent, LEADER_RUN_WAIT)
    }

    /// The supervisor's answer, tried again every 10 ms while it is busy, until `wait` has passed; sleeps only between tries.
    fn reporting_run_within(
        &self,
        agent: &AgentId,
        wait: Duration,
    ) -> Result<[u8; 16], &'static str> {
        let deadline = Instant::now() + wait;
        loop {
            let run = self.reporting_run(agent);
            if run != Err("supervisor_busy") {
                return run;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return run;
            }
            std::thread::sleep(remaining.min(Duration::from_millis(10)));
        }
    }

    fn bind_github_reporting_run(
        &self,
        agent: &AgentId,
        stop: &AtomicBool,
        wait: &mut ConnWait,
    ) -> Option<[u8; 16]> {
        // The supervisor announces the kept process before reopening its endpoint. Bind once,
        // never to whatever run happens to be current on the connection's first tool call.
        {
            let sources = self.gate.lock().unwrap_or_else(|e| e.into_inner());
            if sources.live.is_none() {
                return sources
                    .starting
                    .get(agent)
                    .copied()
                    .filter(|_| !stop.load(Ordering::Acquire));
            }
        }
        // The MCP bridge can connect before its launch releases the supervisor. If the
        // launch fails instead, unregister sets stop before waiting on this connection.
        // t-16953: start at 1 ms and back off exponentially to POLL (100 ms) so a brief
        // microsecond supervisor lock hold never adds 100-200 ms to a hook report.
        wait.begin();
        Self::bind_github_reporting_run_with(
            stop,
            || self.reporting_run(agent),
            || wait.still(agent, WaitsFor::Supervisor),
        )
    }

    fn bind_github_reporting_run_with(
        stop: &AtomicBool,
        mut reporting_run: impl FnMut() -> Result<[u8; 16], &'static str>,
        mut busy: impl FnMut(),
    ) -> Option<[u8; 16]> {
        let mut backoff = Duration::from_millis(1);
        while !stop.load(Ordering::Acquire) {
            match reporting_run() {
                Err("supervisor_busy") => {
                    busy();
                    std::thread::sleep(backoff);
                    backoff = (backoff * 2).min(POLL);
                }
                run => return run.ok(),
            }
        }
        None
    }

    /// Whether the node offers it to the hub: its policy allows it, its mesh reaches the hub, and something names runs.
    fn may_offer(&self, remote_allowed: &AtomicBool) -> bool {
        self.allowed.load(Ordering::Acquire)
            && remote_allowed.load(Ordering::Acquire)
            && self.live_gate().is_some()
    }

    /// Whether agents are offered the tool now: as above, and the hub's link agreed.
    fn offered(&self, remote_allowed: &AtomicBool) -> bool {
        self.may_offer(remote_allowed) && self.agreed.load(Ordering::Acquire)
    }
}

/// What an agent asked `agent_start` for (ADR-0057), parsed; the node decides everything else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartArgs {
    pub kind: String,
    pub prompt: String,
    pub folder: Option<String>,
    pub worktree: bool,
    pub node: Option<String>,
    /// ADR-0066: the launch settings asked for (`(id, value)`, at most one per id); the node checks them against its manifest.
    pub settings: Vec<(String, String)>,
    /// ADR-0059 decision 5: the launch options asked for by id (`skip-permissions`, ...); the node checks them against its manifest and
    /// its owner's policy, and only the user's signed decision naming them gives them to the helper.
    pub options: Vec<String>,
}

/// The helper a start produced, or why it did not.
pub type StartOutcome = Result<String, agora_protocol::Error>;

/// The node's side of the spawn tools (ADR-0057), implemented by `crate::spawn::Spawner`. Calls must not block: a start waits for the
/// user, so it returns a ticket the connection polls.
pub trait Helpers: Send + Sync {
    /// Checks the request and either starts the helper under a grant or asks the user. The ticket is polled with [`Self::started`].
    fn start(&self, caller: &AgentId, args: &StartArgs) -> Result<u64, agora_protocol::Error>;
    /// `None` while the user has not decided.
    fn started(&self, ticket: u64) -> Option<StartOutcome>;
    /// The connection that asked went away: the ticket is dropped and its request, if still waiting, withdrawn.
    fn abandon(&self, ticket: u64);
    /// ADR-0170 (agent-224's note 3): for a helper a start grant just started, whether it skips permissions (said once, in the
    /// asker's reply); `None` for any other start.
    fn skips_permissions(&self, _agent: &str) -> Option<bool> {
        None
    }
    /// The state words of helpers `caller` started (`idle`, `working`, `blocked`, `done`, `unknown`, or `exited` once it ended), one
    /// per name, read from one view of the node.
    fn states(
        &self,
        caller: &AgentId,
        helpers: &[String],
    ) -> Vec<Result<String, agora_protocol::Error>>;
    /// The last `lines` of a helper `caller` started, as the tool result's JSON.
    fn output(
        &self,
        caller: &AgentId,
        helper: &str,
        lines: usize,
    ) -> Result<Value, agora_protocol::Error>;
    /// ADR-0119: `agent_output` for a helper whose lines must be fetched (one on another machine), as a waiting call: `Some(Ok(ticket))`
    /// is polled with [`Self::output_ready`]; `None`: answer at once with [`Self::output`].
    fn output_begin(
        &self,
        _caller: &AgentId,
        _helper: &str,
        _lines: usize,
    ) -> Option<Result<u64, agora_protocol::Error>> {
        None
    }
    /// The answer for an [`Self::output_begin`] ticket once it came or its time ran out; `None` while it is on its way.
    fn output_ready(&self, _ticket: u64) -> Option<Result<Value, agora_protocol::Error>> {
        None
    }
    /// The call waiting on the ticket went away: its answer, if it comes, is dropped.
    fn output_abandon(&self, _ticket: u64) {}
}

type HelpersSlot = Mutex<Option<Arc<dyn Helpers>>>;

/// ADR-0122 Amendment A: the node's launcher for a shared MCP server that names a secret asks over the agent's own mesh socket, with
/// this JSON-RPC method (never a tool: no agent's tool list names it), for what to start.
pub const SHARED_LAUNCH_METHOD: &str = "agora/shared_launch";
/// ADR-0133: the launcher's notices on the same connection: it started the server (`{item, launch_id, pid}`), the server ended
/// (`{item, launch_id, code}`); and the node's notice to it to close the server now (`{item}`).
pub const SHARED_LAUNCH_STARTED: &str = "agora/shared_launch_started";
pub const SHARED_LAUNCH_ENDED: &str = "agora/shared_launch_ended";
pub const SHARED_LAUNCH_CLOSE: &str = "agora/shared_launch_close";

/// What a launcher starts: the item's program, its arguments and its environment with the secrets filled; or, for the bridge
/// (ADR-0133 decision 4), the server's URL and its headers with the secrets filled.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LaunchPlan {
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// ADR-0133: the generation of the instance this grant is (notices about another change nothing).
    pub instance: u64,
}

/// Who answers [`SHARED_LAUNCH_METHOD`] (the node's shared items). `Err` is a stable reason (`unknown_launch`, `secret_missing`, ...).
pub trait SharedLaunch: Send + Sync {
    fn launch(
        &self,
        agent: &AgentId,
        item: &str,
        launch_id: &str,
    ) -> Result<LaunchPlan, &'static str>;
    /// ADR-0133: the launcher started the server of grant `generation` as process `pid`.
    fn started(
        &self,
        _agent: &AgentId,
        _item: &str,
        _launch_id: &str,
        _generation: u64,
        _pid: u32,
    ) {
    }
    /// ADR-0133: the launcher said the server of grant `generation` ended (`clean`: exit code 0).
    fn ended(
        &self,
        _agent: &AgentId,
        _item: &str,
        _launch_id: &str,
        _generation: u64,
        _clean: bool,
    ) {
    }
    /// ADR-0133: the launcher's connection ended without saying the server of grant `generation` ended.
    fn dropped(&self, _agent: &AgentId, _item: &str, _launch_id: &str, _generation: u64) {}
    /// ADR-0133: whether the launcher should close its server now (the item was removed or changed, the agent ended).
    fn revoked(&self, _agent: &AgentId, _item: &str, _launch_id: &str) -> bool {
        false
    }
}

/// ADR-0133: one server instance a connection's launcher was granted.
struct Held {
    item: String,
    launch_id: String,
    generation: u64,
    /// The launcher was told to close it.
    told: bool,
}

/// ADR-0133: the server instances a connection's launcher holds. When the connection ends, each one still held is said dropped,
/// however the connection ended.
struct LaunchesHeld {
    launcher: Option<Arc<dyn SharedLaunch>>,
    agent: AgentId,
    held: Vec<Held>,
}

impl Drop for LaunchesHeld {
    fn drop(&mut self) {
        if let Some(l) = &self.launcher {
            for h in self.held.drain(..) {
                l.dropped(&self.agent, &h.item, &h.launch_id, h.generation);
            }
        }
    }
}

/// ADR-0133: the launcher's notice that it started or ended a server; `true` when the line was one.
fn launch_notice(text: &str, agent: &AgentId, held: &mut LaunchesHeld) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    let method = v.get("method").and_then(Value::as_str);
    if method != Some(SHARED_LAUNCH_STARTED) && method != Some(SHARED_LAUNCH_ENDED) {
        return false;
    }
    let Some(launcher) = held.launcher.clone() else {
        return true;
    };
    let p = v.get("params").cloned().unwrap_or(Value::Null);
    let (item, id) = (
        p.get("item").and_then(Value::as_str).unwrap_or(""),
        p.get("launch_id").and_then(Value::as_str).unwrap_or(""),
    );
    // Only an instance this connection was given, as the grant it was: a notice about another is ignored.
    let Some(at) = held
        .held
        .iter()
        .position(|h| h.item == item && h.launch_id == id)
    else {
        return true;
    };
    let generation = held.held[at].generation;
    if method == Some(SHARED_LAUNCH_STARTED) {
        if let Some(pid) = p
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|x| u32::try_from(x).ok())
        {
            launcher.started(agent, item, id, generation, pid);
        }
    } else {
        let clean = p.get("code").and_then(Value::as_i64) == Some(0);
        launcher.ended(agent, item, id, generation, clean);
        held.held.remove(at);
    }
    true
}

type LaunchSlot = Mutex<Option<Arc<dyn SharedLaunch>>>;

/// What every JSON-RPC method the node answers itself on an agent's socket begins with (the `*_METHOD` names here): a call under it
/// waits during a start like any other the agent's conversation knows (t-16052).
pub const NODE_METHOD_PREFIX: &str = "agora/";

/// ADR-0118: a terminal agent's hooks report its state with this JSON-RPC method on its own socket (never a tool: no tool list names
/// it), as the first line of a fresh connection, which is answered and closed.
pub const REPORT_STATE_METHOD: &str = "agora/report_state";
/// ADR-0118 decision 3: the longest report line.
pub const MAX_REPORT_LINE: usize = 4096;
/// ADR-0091 step 4: a tool's status line reporter (`agora agent statusline`) reports the plan windows the tool gave it with this method,
/// the same way: the first line of a fresh connection, with the run's token, answered and closed. Only numbers: per window its
/// length in minutes, share used and reset time.
pub const REPORT_QUOTA_METHOD: &str = "agora/report_quota";

/// ADR-0200 layer 1: a terminal agent's permission hook (`agora agent ask`) asks the person with this method: the first line of a
/// connection of its own on the agent's socket, held until the answer ([`ask_wait`]) and closed. Never a tool.
pub const REQUEST_PERMISSION_METHOD: &str = "agora/request_permission";
/// ADR-0200 layer 1: the longest [`REQUEST_PERMISSION_METHOD`] line; a longer one is refused (`input`) without being parsed.
pub const MAX_ASK_LINE: usize = 80 * 1024;

/// A [`REQUEST_PERMISSION_METHOD`] line as it was read: the run's `token`, the report order `seq` (not checked: a question changes no
/// state), the `binding` of the hook entry that asks (`hook`), the tool's name and input object, and the conversation it names.
#[derive(Debug, Clone, Copy)]
pub struct PermissionAsk<'a> {
    pub token: &'a str,
    pub seq: u64,
    pub binding: &'a str,
    pub tool: &'a str,
    pub input: &'a Value,
    pub session: Option<&'a str>,
    /// How long the node held the connection before it read the line: the hook counts its wait from the connection's start.
    pub held: Duration,
}

/// The [`PermissionAsk`] of a [`REQUEST_PERMISSION_METHOD`] line's params; `Err("input")` when its `input` is not a JSON object or is
/// over [`crate::hook_ask::MAX_ASK_INPUT`] as compact JSON. Missing words are empty, and refused where they are checked.
pub fn permission_ask_of(p: Option<&Value>) -> Result<PermissionAsk<'_>, &'static str> {
    let p = p.ok_or("input")?;
    let str_of = |k: &str| p.get(k).and_then(Value::as_str);
    let input = p.get("input").filter(|v| v.is_object()).ok_or("input")?;
    if input.to_string().len() > crate::hook_ask::MAX_ASK_INPUT {
        return Err("input");
    }
    Ok(PermissionAsk {
        token: str_of("token").unwrap_or(""),
        seq: p.get("seq").and_then(Value::as_u64).unwrap_or(0),
        binding: str_of("hook").unwrap_or(""),
        tool: str_of("tool").unwrap_or(""),
        input,
        session: str_of("session_id"),
        held: Duration::ZERO,
    })
}

/// A permission question the taker opened: its card, where the answer comes, and how long the hook may wait for it (the card's own
/// time, counted from the connection's start).
pub struct AskTicket {
    pub approval_id: String,
    pub answer: std::sync::mpsc::Receiver<crate::hook_ask::AskDecision>,
    /// Signalled once `answer` holds something; `None` when the system has no handle left.
    pub wake: Option<Arc<agora_platform::LocalWake>>,
    pub wait: Duration,
}

/// Why a permission question was not opened: refused (`agent.ask_refused` with this reason), or answered at once with no decision
/// (the tool's own dialog decides).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskNot {
    Refused(&'static str),
    Ended(crate::hook_ask::AskEnd),
}

/// ADR-0196 (B): `agora open-url` asks to open an address with this method, the first line of a connection of its own on the agent's
/// socket with the run's token, answered and closed. The address is offered in the window; it is never opened on this machine.
pub const OPEN_URL_METHOD: &str = "agora/open_url";

/// ADR-0190 decision 3 (slice 4): a host's acknowledgement of a wake, the first line of a connection of its own on the report socket
/// (token first, no `initialize`), as a report is.
pub const REPORT_NOTIFY_ACK_METHOD: &str = "agora/notify_ack";

/// An [`REPORT_NOTIFY_ACK_METHOD`] line as it was read: the run's token, the wake's `notice_id`, and what the host did with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotifyAck<'a> {
    pub token: &'a str,
    pub notice_id: &'a str,
    pub accepted: bool,
    pub turn_started: bool,
    pub reason: &'a str,
}

/// Who takes [`REPORT_STATE_METHOD`] (the node's supervisor). `Err` is the stable reason of `agent.report_refused`. `peer` is the
/// process that connected (the system's word, `None` when it could not be read): T80 takes a report only from inside the agent's own
/// process tree.
pub trait StateReports: Send + Sync {
    fn report(
        &self,
        agent: &AgentId,
        peer: Option<u32>,
        token: &str,
        state: &str,
        seq: u64,
        session: Option<&str>,
    ) -> Result<(), &'static str>;

    /// ADR-0175 decision 1 (t-6330): a state report that also asks what the node has to say of the run's unread mesh mail (the hook's
    /// event named it). `Ok(None)`: the report was taken and there is nothing to say; any refusal says nothing of the mail. A taker
    /// that does not follow mail takes the report alone.
    fn report_mail(
        &self,
        agent: &AgentId,
        peer: Option<u32>,
        report: &crate::supervisor::HookReport<'_>,
        _ask: &MailAsk<'_>,
    ) -> Result<Option<crate::hook_mail::Verdict>, &'static str> {
        self.report(
            agent,
            peer,
            report.token,
            report.state,
            report.seq,
            report.session,
        )
        .map(|()| None)
    }

    /// t-6331: one look for a run standing by in its `Stop` hook ([`stand_wait`]). `after` is `None` at the stand's first look, which
    /// checks the process that connected (T80) and the run's token as a report does; later looks pass the report `seq` the first one
    /// found, and only follow the run: a hook report after it that says the agent works is [`StandLook::Working`]. The first look judges
    /// no block. Without `commit` a look only; with it a block is kept and counted. `Err` refuses the stand as a report is refused. A taker that does not follow mail
    /// refuses it as `disabled`.
    fn stand_look(
        &self,
        _agent: &AgentId,
        _peer: Option<u32>,
        _ask: &StandAsk<'_>,
        _after: Option<u64>,
        _commit: bool,
    ) -> Result<StandLook, &'static str> {
        Err("disabled")
    }

    /// t-6331: a stand of `agent` was parked (`end` `None`) or ended after `secs` seconds, for the audit.
    fn stand_noted(&self, _agent: &AgentId, _end: Option<(crate::hook_mail::StandEnd, u64)>) {}

    /// t-6331 S4: a stand of `agent` parked (`true`) or ended (`false`), so its reach says `waiting` meanwhile. Each `true` is
    /// followed by one `false`, also when the stand's thread unwinds.
    fn stand_reach(&self, _agent: &AgentId, _began: bool) {}

    /// t-15546: how long a person must have been away for a stand to park ([`crate::mesh_notice::Notices::quiet`]).
    fn quiet(&self) -> Duration {
        crate::mesh_notice::QUIET
    }

    /// t-6331: a stand that its first look found the run's own was refused before it parked, and why (a word of
    /// [`crate::hook_mail::stand_refusal`], or `person`), for the audit.
    fn stand_refused(&self, _agent: &AgentId, _word: &'static str) {}

    /// ADR-0200 layer 1: a permission hook asks the person ([`REQUEST_PERMISSION_METHOD`]): the question is opened and its card raised,
    /// or not. A taker that does not follow questions refuses them as `disabled`.
    fn ask_permission(
        &self,
        _agent: &AgentId,
        _peer: Option<u32>,
        _ask: &PermissionAsk<'_>,
    ) -> Result<AskTicket, AskNot> {
        Err(AskNot::Refused("disabled"))
    }

    /// ADR-0200 layer 1: whether the card `approval_id` still waits for a decision (looked at each time a waiting hook polls).
    fn ask_pending(&self, _approval_id: &str) -> bool {
        false
    }

    /// ADR-0200 layer 1: the waiting hook's question ended without the person's answer reaching it (`end`): closed, its card withdrawn.
    fn ask_close(&self, _approval_id: &str, _end: crate::hook_ask::AskEnd) {}

    /// ADR-0196 (B): a program of the agent asks to open `url` ([`OPEN_URL_METHOD`]). `Err` is the stable reason of
    /// `open_url.refused`. A taker that does not offer opens refuses them as `disabled`.
    fn open_url(
        &self,
        _agent: &AgentId,
        _peer: Option<u32>,
        _token: &str,
        _url: &str,
    ) -> Result<(), &'static str> {
        Err("disabled")
    }

    /// ADR-0091 step 4: the plan windows the agent's status line reporter said ([`REPORT_QUOTA_METHOD`]). `Err` is the stable reason
    /// of `agent.report_refused`. A taker that does not follow plan limits refuses them as `disabled`.
    fn quota(
        &self,
        _agent: &AgentId,
        _peer: Option<u32>,
        _token: &str,
        _windows: &[agora_adapters::usage::QuotaRaw],
    ) -> Result<(), &'static str> {
        Err("disabled")
    }

    /// ADR-0190 decision 3 (slice 4): a host's acknowledgement of a wake ([`REPORT_NOTIFY_ACK_METHOD`]). `Err` is the stable reason of
    /// `agent.report_refused`. A taker that does not follow host runs refuses it as `disabled`.
    fn notify_ack(
        &self,
        _agent: &AgentId,
        _peer: Option<u32>,
        _ack: &NotifyAck<'_>,
    ) -> Result<(), &'static str> {
        Err("disabled")
    }

    /// ADR-0190 Amendment A: the provider, model and effort a report said (`said`, unchecked), handed on only once the report itself
    /// was taken (its process, token and `seq`). The taker keeps them only from a run in host mode at version 2 and only from its own
    /// process. A taker that does not follow host runs drops them.
    fn host_values(
        &self,
        _agent: &AgentId,
        _peer: Option<u32>,
        _said: crate::host_values::Said<'_>,
    ) {
    }

    /// ADR-0190 Amendment C: whether `agent`'s current run speaks host protocol version 3, so a prompt line of up to
    /// [`crate::host_ask::MAX_PROMPT_LINE`] with `params.request` is read as one. A taker that does not follow host runs says no.
    fn host_answers(&self, _agent: &AgentId) -> bool {
        false
    }

    /// ADR-0190 Amendment C decisions 2 to 4: a version 3 prompt line's `request`, once its report (stripped of it) was taken and
    /// acknowledged `accepted`: the card raised, and the connection's side of it to hold ([`crate::host_ask::serve_held`]), or `None`
    /// (no card: the connection closes after the acknowledgement). `event` is the line's (`approval_request` or `input_request`). The
    /// request's content is never logged or kept, but as the card's detail.
    fn host_prompt(
        &self,
        _agent: &AgentId,
        _event: &str,
        _request: &Value,
    ) -> Option<crate::host_ask::Held> {
        None
    }

    /// ADR-0190 Amendment C decision 3: a host's taken report of `event` (`approval_resolved`, `input_resolved`) with `params`; a
    /// version 3 run's that names its open card's request closes the card.
    fn host_resolved(&self, _agent: &AgentId, _event: &str, _params: &Value) {}

    /// ADR-0190 Amendment C decision 3: the held connection `conn` of `agent`'s card ended without its answer (closed, failed, other
    /// bytes, the endpoint stopping): the card is withdrawn.
    fn host_held_gone(&self, _agent: &AgentId, _conn: u64) {}

    /// ADR-0158: whether the process `peer` (the one that connected, `None` when it cannot be read) may speak as `agent` on its
    /// socket: the agent's own process (a terminal agent's terminal process, an adapter or ACP agent's adapter process) or one below
    /// it, by the rule of the reports (T80). An endpoint for an agent the supervisor does not hold admits any. `None` for an agent
    /// whose process is not there just now (a terminal between runs, an adapter waiting for a restart, a kept agent before its
    /// take-up), and while the supervisor is busy (a launch holds it while the agent's bridge connects): the connection asks again,
    /// never waits on it, until it can be judged or its endpoint stops. A taker that knows no processes admits every peer.
    fn admits(&self, _agent: &AgentId, _peer: Option<u32>) -> Option<bool> {
        Some(true)
    }

    /// t-15569: [`Self::admits`] for a connection that may come while its agent's session is still being opened: then `peer` is judged
    /// by the same rule against the adapter that start runs, and may shake hands only ([`Door::Handshake`]).
    fn door(&self, agent: &AgentId, peer: Option<u32>) -> Door {
        self.admits(agent, peer).map_or(Door::Wait, Door::Judged)
    }
}

/// What a connection on an agent's mesh socket may do now ([`StateReports::door`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Door {
    /// Judged for good: served (`true`), or refused as `mesh.outside_agent`.
    Judged(bool),
    /// The supervisor holds no agent of this name: any peer is served (ADR-0158 point 2).
    Unheld,
    /// Not judged yet, the agent's process is not there: it asks again.
    Wait,
    /// Not judged yet, the supervisor is busy: it asks again.
    Busy,
    /// t-15569: the agent's session is being opened by an adapter, and the peer is that process or one below it. An agent may answer
    /// `session/new` only once its mesh server has answered (opencode 1.x), so the handshake is served; nothing else is.
    Handshake,
}

/// ADR-0175 decision 1 (t-6330): what a [`REPORT_STATE_METHOD`] line asks of the run's mail, when it names its hook event (`event`, a
/// word of `A-Za-z0-9_`) and, at the end of a turn, whether the tool says its stop hook is already active (`stop_hook_active`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MailAsk<'a> {
    pub event: &'a str,
    pub session_start: Option<SessionStart<'a>>,
    pub stop_hook_active: bool,
    /// ADR-0161 Amendment B: the tool's name (`tool`) and the call's id (`call`) the hook's input gave.
    pub call: crate::tool_calls::Said<'a>,
    /// t-6388: when the report's connection began, so a verdict is given only while the hook still waits
    /// ([`crate::hook_mail::ANSWER_WITHIN`]); the node may hold the connection before it reads the line.
    pub arrived: Instant,
    /// How long after `arrived` the report's client still waits for its answer: [`crate::hook_mail::ANSWER_WITHIN`] for a plain report,
    /// the stand's own limit for one that stands by (t-6331). A verdict counts only within it.
    pub within: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionStart<'a> {
    pub source: &'a str,
    pub cwd: &'a str,
}

/// The [`MailAsk`] of a report's params; `None` without an `event` that is a plain word (a hook event's name, as the manifest allows).
fn mail_ask(p: Option<&Value>, arrived: Instant, within: Duration) -> Option<MailAsk<'_>> {
    let p = p?;
    let event = p.get("event")?.as_str()?;
    let word = !event.is_empty()
        && event.len() <= agora_adapters::manifest::MAX_HOOK_TEXT
        && event
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_');
    word.then(|| MailAsk {
        event,
        session_start: (event == "SessionStart")
            .then(|| p.get("session_start"))
            .flatten()
            .and_then(|start| {
                let source = start.get("source")?.as_str()?;
                let cwd = start.get("cwd")?.as_str()?;
                (matches!(source, "resume" | "clear") && !cwd.is_empty() && cwd.len() <= 4096)
                    .then_some(SessionStart { source, cwd })
            }),
        stop_hook_active: p.get("stop_hook_active").and_then(Value::as_bool) == Some(true),
        call: crate::tool_calls::Said {
            tool: p.get("tool").and_then(Value::as_str),
            call: p.get("call").and_then(Value::as_str),
        },
        arrived,
        within,
    })
}

/// ADR-0190 Amendment A: the `provider`, `model` and `effort` of a report's params, each only when it is a string.
fn host_said(p: Option<&Value>) -> crate::host_values::Said<'_> {
    let str_of = |k: &str| p.and_then(|p| p.get(k)).and_then(Value::as_str);
    crate::host_values::Said {
        provider: str_of("provider"),
        model: str_of("model"),
        effort: str_of("effort"),
    }
}

/// t-6331: a [`REPORT_STATE_METHOD`] line that asks to stand by in the run's `Stop` hook for `secs` seconds (`stand_s`): after its
/// report (`reported`: the line has a `state`, as Codex's one `Stop` entry sends it), or alone (Claude Code's background entry, which
/// reports nothing and whose turn's own `Stop` report runs beside it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandAsk<'a> {
    pub token: &'a str,
    pub session: Option<&'a str>,
    pub event: &'a str,
    pub secs: u64,
    pub reported: bool,
    /// How long the node held the report's connection before it read the line: the stand's client counts its limit from the
    /// connection's start, so the stand ends that much sooner.
    pub held: Duration,
}

/// What one look of a standing run finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandLook {
    /// Nothing for it yet: it stays parked. The run it is, and the `seq` of the run's last hook report.
    Park(Option<[u8; 16]>, u64),
    /// It may not stand by (the word of [`crate::hook_mail::stand_refusal`]).
    Refused(&'static str),
    /// A direct item for it: the stop is blocked.
    Block(crate::hook_mail::Verdict),
    /// The run is working again.
    Working,
    /// The run is not there any more.
    Gone,
}

/// The [`StandAsk`] of a report line, when it asks to stand by (`stand_s`, with an `event` and the run's `token`).
pub fn stand_of(v: &Value) -> Option<StandAsk<'_>> {
    let p = v.get("params")?;
    let secs = p.get("stand_s")?.as_u64()?;
    // Only the event's word is taken here; the time a verdict counts is set where the report is answered.
    let ask = mail_ask(Some(p), Instant::now(), crate::hook_mail::ANSWER_WITHIN)?;
    Some(StandAsk {
        token: p.get("token").and_then(Value::as_str).unwrap_or(""),
        session: p.get("session_id").and_then(Value::as_str),
        event: ask.event,
        secs,
        reported: p.get("state").is_some(),
        held: Duration::ZERO,
    })
}

/// A stand-only line waits this long before its first look, so the turn's own `Stop` report, sent beside it, is taken first.
pub const STAND_GRACE: Duration = Duration::from_secs(2);
/// How often a standing run is looked at (the broker and the supervisor are asked). A person's key, a newer stand, the endpoint closing
/// and the hook going away wake it in between (t-19198), or are seen every [`POLL`] on a system with no handle left.
pub const STAND_LOOK: Duration = Duration::from_secs(1);

/// The clock a stand waits on: the real one, or a test's.
pub trait StandClock {
    fn now(&self) -> Instant;
    /// The same moment in Unix ms.
    fn now_ms(&self) -> u64;
    /// Waits up to `d` for something that may end the stand, and says whether the hook went away ([`HungUp`]).
    fn rest(&self, d: Duration, hung_up: &mut HungUp<'_>) -> bool;
}

/// Whether the hook at the other end went away. It waits up to the given time for that, for more bytes or for a wake, whichever is first.
pub type HungUp<'a> = dyn FnMut(Duration) -> bool + 'a;

/// The system's clock.
pub struct RealClock;

impl StandClock for RealClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn now_ms(&self) -> u64 {
        now_ms()
    }
    fn rest(&self, d: Duration, hung_up: &mut HungUp<'_>) -> bool {
        hung_up(d)
    }
}

/// Where a stand waits: what ends it from outside its run.
pub struct StandSignals<'a> {
    /// The node's endpoint for the agent is closing.
    pub stop: &'a AtomicBool,
    /// [`AgentServer::typed`]: a person typed into the agent or prompted it.
    pub typed: &'a AtomicU64,
    /// [`AgentServer::typed_at`]: when a person last did (Unix ms, 0 before any).
    pub typed_at: &'a AtomicU64,
    /// The agent's stands so far: a stand that is no longer the last one was replaced.
    pub stands: &'a AtomicU64,
    /// Wakes the agent's other stand, once `stands` says that it was replaced.
    pub replaced: &'a dyn Fn(),
    /// The node's stands open now, of every agent: at most [`MAX_STANDS`].
    pub open: &'a AtomicUsize,
}

/// The most stands a node holds at once (each holds its connection's thread): one more is answered `busy` at once, so its stop happens.
pub const MAX_STANDS: usize = 32;

/// One of the node's [`MAX_STANDS`] places, given back when the stand ends whichever way.
struct OpenStand<'a>(&'a AtomicUsize);

impl Drop for OpenStand<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// t-6331 (ADR-0175 decision 1, third bullet): a run stands by in its `Stop` hook until a direct item for it comes (the stop is
/// blocked with the fixed line, as at the end of a turn), its time runs out, a person types into its terminal or prompts it, the run
/// works again or ends, a newer stand of the agent takes its place, the hook goes away (`hung_up`) or the endpoint closes. The
/// answer: the mail verdict, or `{"accepted":true,"stood":<word>}`; a first look refused is refused as a report is. The first look
/// checks the stand at once; a stand-only line ([`StandAsk::reported`] false) judges no block, no working state and no missing first
/// turn within [`STAND_GRACE`], so the turn's own `Stop` report, sent beside it, is taken first. Called on the connection's own thread, which it
/// holds until then.
#[allow(clippy::too_many_arguments)]
pub fn stand_wait(
    id: Value,
    agent: &AgentId,
    peer: Option<u32>,
    reports: &dyn StateReports,
    ask: &StandAsk<'_>,
    signals: &StandSignals<'_>,
    hung_up: &mut HungUp<'_>,
    clock: &dyn StandClock,
) -> Message {
    use crate::hook_mail::StandEnd;
    let start = clock.now();
    let stood = |end: StandEnd| Message::Response {
        id: id.clone(),
        result: json!({"accepted": true, "stood": end.word()}),
    };
    let Some(parked) = crate::hook_mail::stand_for(ask.secs) else {
        return stood(StandEnd::Refused("short"));
    };
    if signals
        .open
        .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            (n < MAX_STANDS).then_some(n + 1)
        })
        .is_err()
    {
        return stood(StandEnd::Refused("busy"));
    }
    let _place = OpenStand(signals.open);
    // Its client counts the limit from the connection's start (t-6388's `arrived`), so the time the node held it is taken off.
    let deadline = start + parked.saturating_sub(ask.held);
    let settled = if ask.reported {
        start
    } else {
        start + STAND_GRACE
    };
    let typed_then = signals.typed.load(Ordering::Acquire);
    let mine = signals.stands.fetch_add(1, Ordering::AcqRel) + 1;
    (signals.replaced)();
    let mut next_look = start;
    let mut gone = hung_up(Duration::ZERO);
    // The run and its last report's seq at the first look.
    let mut run: Option<(Option<[u8; 16]>, u64)> = None;
    // t-6331 S4: while it is parked its reach says `waiting`; given back however the stand ends.
    let mut _reach: Option<StandReach<'_>> = None;
    let end = loop {
        if signals.stop.load(Ordering::Acquire) || gone {
            break StandEnd::Closed;
        }
        if signals.typed.load(Ordering::Acquire) != typed_then {
            break StandEnd::Person;
        }
        if signals.stands.load(Ordering::Acquire) != mine {
            break StandEnd::Replaced;
        }
        let now = clock.now();
        if now >= deadline {
            break StandEnd::Deadline;
        }
        if now >= next_look {
            let first = run.is_none();
            let after = run.map(|(_, seq)| seq);
            let look = match reports.stand_look(agent, peer, ask, after, false) {
                // Within the grace the turn's own report may not be in yet: no block and no working state is judged.
                Ok(StandLook::Block(_) | StandLook::Working) if now < settled && !first => Ok(
                    StandLook::Park(run.and_then(|(r, _)| r), after.unwrap_or(0)),
                ),
                look => look,
            };
            match look {
                // Nor may the first turn's end be recorded yet: it is looked at again, not refused.
                Ok(StandLook::Refused("first_turn")) if first && now < settled => {}
                Err(reason) if first => {
                    return Message::ErrorResponse {
                        id,
                        code: -32001,
                        data: Some(json!({"code": "agent.report_refused", "reason": reason})),
                    };
                }
                // The first look only checks and parks (a taker judges no block there); one that did is looked at again.
                Ok(StandLook::Block(_) | StandLook::Working) if first => {}
                Err(_) | Ok(StandLook::Gone) => break StandEnd::Gone,
                Ok(StandLook::Working) => break StandEnd::Resumed,
                Ok(StandLook::Refused(word)) => {
                    // Before it parked, a trace of why the run did not stand by (t-6331 S3); after it, its end is noted below.
                    if first {
                        reports.stand_refused(agent, word);
                    }
                    break StandEnd::Refused(word);
                }
                // A person typed into the agent or prompted it within the quiet time: it does not stand by now (ADR-0147
                // Amendment C). Judged once the stand was checked, so nobody else learns when a person typed.
                Ok(StandLook::Park(..))
                    if first && typed_lately(signals, clock, reports.quiet()) =>
                {
                    reports.stand_refused(agent, "person");
                    break StandEnd::Refused("person");
                }
                Ok(StandLook::Park(r, seq)) => match run {
                    None => {
                        run = Some((r, seq));
                        // The reach says `waiting` before the park is audited, so whoever reads " stand parked" reads it too.
                        reports.stand_reach(agent, true);
                        reports.stand_noted(agent, None);
                        _reach = Some(StandReach { reports, agent });
                    }
                    // Another run of the agent (a run id first seen unknown is taken as it becomes known).
                    Some((was, _)) if was.is_some() && was != r => break StandEnd::Gone,
                    Some((_, seq0)) => run = Some((r, seq0)),
                },
                Ok(StandLook::Block(_)) => {
                    // t-16690: re-check hangup right before committing so a client that went away
                    // during the wait is never told a message was delivered (nothing lost, nothing marked read).
                    if signals.stop.load(Ordering::Acquire) || hung_up(Duration::ZERO) {
                        break StandEnd::Closed;
                    }
                    // Kept only if the commit still finds it (another hook of the run may have told it meanwhile).
                    if let Ok(StandLook::Block(v)) =
                        reports.stand_look(agent, peer, ask, after, true)
                    {
                        let secs = clock.now().saturating_duration_since(start).as_secs();
                        reports.stand_noted(agent, Some((StandEnd::Item, secs)));
                        return Message::Response {
                            id,
                            result: json!({"accepted": true, "mail": {"say": v.say.word(), "count": v.count}}),
                        };
                    }
                }
            }
            next_look = now + STAND_LOOK;
        }
        let until = next_look.min(deadline);
        gone = clock.rest(until.saturating_duration_since(clock.now()), hung_up);
    };
    if run.is_some() {
        let secs = clock.now().saturating_duration_since(start).as_secs();
        reports.stand_noted(agent, Some((end, secs)));
    }
    stood(end)
}

/// ADR-0200 layer 1: a permission hook waits on its own connection for the person's answer ([`REQUEST_PERMISSION_METHOD`]). The
/// question is opened by the taker (or refused: `agent.ask_refused`, or answered at once with no decision); then the hook waits until
/// the answer comes, the question is closed elsewhere (a key at the terminal, the agent moving on or ending), its card is no longer
/// waiting, its time runs out (`expired`), the hook goes away (`hung_up`) or the endpoint closes. Any end other than an answer
/// closes the question first; whatever reached the question's channel by then is the answer given (an answer taken just before the
/// close still is). Answers: `{"decision":"allow"|"deny"}` or `{"decision":null,"ended":<word>}`. Called on the connection's own
/// thread, which it holds until then.
pub fn ask_wait(
    id: Value,
    agent: &AgentId,
    peer: Option<u32>,
    reports: &dyn StateReports,
    ask: &PermissionAsk<'_>,
    stop: &AtomicBool,
    hung_up: &mut dyn FnMut(Option<&agora_platform::LocalWake>, Duration) -> bool,
) -> Message {
    use crate::hook_ask::{AskDecision, AskEnd};
    use std::sync::mpsc::TryRecvError;
    let start = Instant::now();
    let reply = |d: AskDecision| Message::Response {
        id: id.clone(),
        result: match d {
            AskDecision::Allow => json!({"decision": "allow"}),
            AskDecision::Deny => json!({"decision": "deny"}),
            AskDecision::Ended(end) => json!({"decision": null, "ended": end.word()}),
        },
    };
    let ticket = match reports.ask_permission(agent, peer, ask) {
        Ok(t) => t,
        Err(AskNot::Ended(end)) => return reply(AskDecision::Ended(end)),
        Err(AskNot::Refused(reason)) => {
            return Message::ErrorResponse {
                id,
                code: -32001,
                data: Some(json!({"code": "agent.ask_refused", "reason": reason})),
            };
        }
    };
    // Closed however this ends, an unwind included; an answer leaves nothing to close.
    let mut open = OpenQuestion {
        reports,
        approval_id: &ticket.approval_id,
        armed: true,
    };
    let deadline = start + ticket.wait.saturating_sub(ask.held);
    let mut gone = false;
    loop {
        let end = match ticket.answer.try_recv() {
            Ok(decision) => {
                open.armed = false;
                return reply(decision);
            }
            Err(TryRecvError::Disconnected) => AskEnd::Closed,
            Err(TryRecvError::Empty) => {
                if stop.load(Ordering::Acquire) || gone {
                    AskEnd::Closed
                } else if Instant::now() >= deadline {
                    AskEnd::Expired
                } else if !reports.ask_pending(&ticket.approval_id) {
                    AskEnd::Closed
                } else {
                    // t-19198: the answer, the hook going away and the endpoint closing wake it. A card that went without its question
                    // being closed is seen at the next look.
                    let left = deadline.saturating_duration_since(Instant::now());
                    gone = hung_up(ticket.wake.as_deref(), left.min(inbox_wakes::NET));
                    continue;
                }
            }
        };
        open.armed = false;
        reports.ask_close(&ticket.approval_id, end);
        return reply(ticket.answer.try_recv().unwrap_or(AskDecision::Ended(end)));
    }
}

/// ADR-0200 layer 1: a waiting hook's question, closed if its wait ends without an answer by a way [`ask_wait`] does not see (an
/// unwind).
struct OpenQuestion<'a> {
    reports: &'a dyn StateReports,
    approval_id: &'a str,
    armed: bool,
}

impl Drop for OpenQuestion<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.reports
                .ask_close(self.approval_id, crate::hook_ask::AskEnd::Closed);
        }
    }
}

/// t-6331 S4: a parked stand's `waiting` reach, given back when it is dropped.
struct StandReach<'a> {
    reports: &'a dyn StateReports,
    agent: &'a AgentId,
}

impl Drop for StandReach<'_> {
    fn drop(&mut self) {
        self.reports.stand_reach(self.agent, false);
    }
}

/// Whether a person typed into the agent or prompted it within `quiet`.
fn typed_lately(signals: &StandSignals<'_>, clock: &dyn StandClock, quiet: Duration) -> bool {
    let at = signals.typed_at.load(Ordering::Acquire);
    let quiet = u64::try_from(quiet.as_millis()).unwrap_or(u64::MAX);
    at != 0 && clock.now_ms().saturating_sub(at) < quiet
}

/// ADR-0158: the one answer a connection from outside the agent's own processes gets before it is closed; nothing of it was served.
fn outside_agent() -> Message {
    Message::ErrorResponse {
        id: Value::Null,
        code: -32001,
        data: Some(json!({"code": agora_protocol::ErrorCode::MeshOutsideAgent.as_str()})),
    }
}

/// t-15569: how long a call made while its agent's session is still being opened waits for that start to end; then it is answered
/// `mesh.timeout`. An agent that makes a call before it answers `session/new` would otherwise hold its own start for as long.
const START_CALL_WAIT: Duration = Duration::from_secs(20);

/// ADR-0158: asks `reports` what `peer` may do as `agent`, again while it cannot be judged, until `stop` (then it is refused); and
/// whether it had to ask again. Never [`Door::Wait`] or [`Door::Busy`].
fn at_the_door(
    reports: Option<&dyn StateReports>,
    agent: &AgentId,
    peer: Option<u32>,
    stop: &AtomicBool,
    wait: &mut ConnWait,
) -> (Door, bool) {
    let Some(reports) = reports else {
        return (Door::Judged(true), false);
    };
    let mut waited = false;
    wait.begin();
    while !stop.load(Ordering::Acquire) {
        match reports.door(agent, peer) {
            Door::Wait => wait.still(agent, WaitsFor::Process),
            Door::Busy => wait.still(agent, WaitsFor::Supervisor),
            door => return (door, waited),
        }
        waited = true;
        std::thread::sleep(POLL);
    }
    (Door::Judged(false), waited)
}

/// The windows of a [`REPORT_QUOTA_METHOD`] line: at most [`agora_adapters::manifest::MAX_STATUS_WINDOWS`], each exactly `minutes` (a
/// whole number), `percent` (a finite number) and `resets_ms` (a whole number); `None` for anything else, which is refused whole.
fn quota_windows(p: Option<&Value>) -> Option<Vec<agora_adapters::usage::QuotaRaw>> {
    let list = p?.get("windows")?.as_array()?;
    if list.len() > agora_adapters::manifest::MAX_STATUS_WINDOWS {
        return None;
    }
    list.iter()
        .map(|w| {
            let o = w.as_object()?;
            if o.len() != 3 {
                return None;
            }
            Some(agora_adapters::usage::QuotaRaw {
                minutes: o.get("minutes")?.as_u64()?,
                percent: o.get("percent")?.as_f64().filter(|f| f.is_finite())?,
                resets_ms: o.get("resets_ms")?.as_u64()?,
                line_ms: None,
            })
        })
        .collect()
}

type ReportSlot = Mutex<Option<Arc<dyn StateReports>>>;

/// The answer to an [`OPEN_URL_METHOD`] line on `agent`'s socket; `None` when the line is not one. A refusal is a JSON-RPC error
/// (-32001) whose data is `open_url.refused` with its reason; nothing of the address is echoed, taken or refused.
fn open_url_reply(
    text: &str,
    agent: &AgentId,
    peer: Option<u32>,
    reports: Option<&dyn StateReports>,
) -> Option<Message> {
    // A line over the limit is refused unread (the address's limit is half of it): only a look for the method's name decides it is one.
    let outcome = if text.len() > MAX_REPORT_LINE {
        if !text.contains(OPEN_URL_METHOD) {
            return None;
        }
        (Value::Null, Err("address"))
    } else {
        let v: Value = serde_json::from_str(text).ok()?;
        if v.get("method").and_then(Value::as_str) != Some(OPEN_URL_METHOD) {
            return None;
        }
        let id = v.get("id").cloned().unwrap_or(Value::Null);
        let p = v.get("params");
        let str_of = |k: &str| p.and_then(|p| p.get(k)).and_then(Value::as_str);
        let outcome = match (reports, str_of("url")) {
            (None, _) => Err("disabled"),
            (Some(_), None) => Err("address"),
            (Some(r), Some(url)) => r.open_url(agent, peer, str_of("token").unwrap_or(""), url),
        };
        (id, outcome)
    };
    Some(match outcome {
        (id, Ok(())) => Message::Response {
            id,
            result: json!({"offered": true}),
        },
        (id, Err(reason)) => Message::ErrorResponse {
            id,
            code: -32001,
            data: Some(
                json!({"code": agora_protocol::ErrorCode::OpenUrlRefused.as_str(), "reason": reason}),
            ),
        },
    })
}

/// The answer to a [`REPORT_STATE_METHOD`] line on `agent`'s socket; `None` when the line is not one. A refusal is a JSON-RPC error
/// (-32001) whose data is `agent.report_refused` with its reason; nothing of the report is echoed.
/// `arrived`: when the connection began (t-6388).
fn report_reply(
    text: &str,
    agent: &AgentId,
    peer: Option<u32>,
    reports: Option<&dyn StateReports>,
    arrived: Instant,
) -> Option<Message> {
    report_reply_within(
        text,
        agent,
        peer,
        reports,
        arrived,
        crate::hook_mail::ANSWER_WITHIN,
    )
}

/// The parts of an [`REPORT_NOTIFY_ACK_METHOD`] line: a `notice_id` of 1 to 64 letters, digits or `-`, both flags, and a reason word;
/// `None` when one is missing or of another shape.
fn notify_ack_of(p: Option<&Value>) -> Option<NotifyAck<'_>> {
    let p = p?;
    let notice_id = p.get("notice_id")?.as_str()?;
    if !(1..=64).contains(&notice_id.len())
        || !notice_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return None;
    }
    Some(NotifyAck {
        token: p.get("token").and_then(Value::as_str).unwrap_or(""),
        notice_id,
        accepted: p.get("accepted")?.as_bool()?,
        turn_started: p.get("turn_started")?.as_bool()?,
        reason: p.get("reason")?.as_str()?,
    })
}

/// [`report_reply`] for a client that waits `within` after `arrived` (t-6331: a report that stands by waits its stand's limit).
fn report_reply_within(
    text: &str,
    agent: &AgentId,
    peer: Option<u32>,
    reports: Option<&dyn StateReports>,
    arrived: Instant,
    within: Duration,
) -> Option<Message> {
    // A report line over the limit is refused unread (never parsed): only a look for the method's name decides it is one.
    if text.len() > MAX_REPORT_LINE {
        let reason = if text.contains(REPORT_QUOTA_METHOD) {
            "quota"
        } else if text.contains(REPORT_NOTIFY_ACK_METHOD) {
            "ack"
        } else {
            "state"
        };
        return (text.contains(REPORT_STATE_METHOD)
            || text.contains(REPORT_QUOTA_METHOD)
            || text.contains(REPORT_NOTIFY_ACK_METHOD))
        .then(|| Message::ErrorResponse {
            id: Value::Null,
            code: -32001,
            data: Some(json!({"code": "agent.report_refused", "reason": reason})),
        });
    }
    let v: Value = serde_json::from_str(text).ok()?;
    let method = v.get("method").and_then(Value::as_str);
    if method != Some(REPORT_STATE_METHOD)
        && method != Some(REPORT_QUOTA_METHOD)
        && method != Some(REPORT_NOTIFY_ACK_METHOD)
    {
        return None;
    }
    let id = v.get("id").cloned().unwrap_or(Value::Null);
    let p = v.get("params");
    let str_of = |k: &str| p.and_then(|p| p.get(k)).and_then(Value::as_str);
    let outcome = match reports {
        None => Err("disabled"),
        // ADR-0091 step 4: numbers only; the tool they belong to is the agent's kind, the taker's to know.
        // ADR-0190 decision 3: `{"accepted": true}` once taken; a stale `notice_id`, another run's or one already answered is `stale`.
        Some(r) if method == Some(REPORT_NOTIFY_ACK_METHOD) => match notify_ack_of(p) {
            None => Err("ack"),
            Some(ack) => r.notify_ack(agent, peer, &ack).map(|()| None),
        },
        Some(r) if method == Some(REPORT_QUOTA_METHOD) => match quota_windows(p) {
            None => Err("quota"),
            Some(windows) => r
                .quota(agent, peer, str_of("token").unwrap_or(""), &windows)
                .map(|()| None),
        },
        Some(r) => match p.and_then(|p| p.get("seq")).and_then(Value::as_u64) {
            None => Err("stale"),
            Some(seq) => {
                let report = crate::supervisor::HookReport {
                    token: str_of("token").unwrap_or(""),
                    state: str_of("state").unwrap_or(""),
                    seq,
                    session: str_of("session_id"),
                };
                match mail_ask(p, arrived, within) {
                    // ADR-0175 decision 1: only the count and what to do with it; never a body, a sender or a subject.
                    Some(ask) => {
                        let taken = r.report_mail(agent, peer, &report, &ask);
                        // ADR-0190 Amendment A: a host's values, only once its report was taken.
                        let said = host_said(p);
                        if taken.is_ok() && !said.is_empty() {
                            r.host_values(agent, peer, said);
                        }
                        // ADR-0190 Amendment C: a host's resolution, only once its report was taken.
                        if let (true, Some(p)) = (
                            taken.is_ok()
                                && matches!(ask.event, "approval_resolved" | "input_resolved"),
                            p,
                        ) {
                            r.host_resolved(agent, ask.event, p);
                        }
                        taken
                    }
                    None => r
                        .report(
                            agent,
                            peer,
                            report.token,
                            report.state,
                            report.seq,
                            report.session,
                        )
                        .map(|()| None),
                }
            }
        },
    };
    Some(match outcome {
        Ok(None) => Message::Response {
            id,
            result: json!({"accepted": true}),
        },
        Ok(Some(v)) if v.say == crate::hook_mail::Say::Progress => Message::Response {
            id,
            result: json!({"accepted": true, "progress": true}),
        },
        Ok(Some(v)) => Message::Response {
            id,
            result: json!({"accepted": true, "mail": {"say": v.say.word(), "count": v.count}}),
        },
        Err(reason) => Message::ErrorResponse {
            id,
            code: -32001,
            data: Some(json!({"code": "agent.report_refused", "reason": reason})),
        },
    })
}

/// ADR-0155: who an agent is in the node's own record of it (its ledger): the node, the agent id and the run of its first start.
/// `None` for an agent the record does not show with a first run (one started before the ledger kept it, or not started here).
pub trait AgentIdentities: Send + Sync {
    fn identity(&self, agent: &AgentId) -> Option<agora_core::team::AgentIdentity>;
}

type IdentitiesSlot = Mutex<Option<Arc<dyn AgentIdentities>>>;

/// ADR-0155 slice 2 (t-2128): a leader's `task_give` the mesh found to come from the grant's bound run, with `give` in force: what the node
/// does with it (`LeaderGives::give`).
pub struct LeaderGive<'a> {
    pub project: &'a str,
    pub task_id: &'a str,
    /// The agent given the task, on this machine.
    pub agent: &'a AgentId,
    /// The leader, the caller.
    pub leader: &'a AgentId,
    pub grant: &'a agora_core::team::LeaderGrant,
    pub now_ms: u64,
}

/// ADR-0156 slice 3 (t-3205 S7): a leader's `task_transfer` as the mesh read it: the calling run was the grant's bound run with
/// `move_on_quota` in force, and what the node's control layer does with it (`LeaderGives::transfer`).
pub struct LeaderTransfer<'a> {
    pub project: &'a str,
    pub task_id: &'a str,
    /// The agent the task is handed to, on this machine.
    pub to: &'a AgentId,
    /// The leader, the caller.
    pub leader: &'a AgentId,
    pub grant: &'a agora_core::team::LeaderGrant,
    /// The claim revision it moves from, when the call named one (a repeat of an earlier call); else the card's current one.
    pub claim_revision: Option<u64>,
    /// The transfer's id, when the call named one; else the node makes one.
    pub transfer_id: Option<[u8; 16]>,
    pub now_ms: u64,
}

/// ADR-0155 slice 2: who carries out a leader's give (the node's control layer): it checks again what only it can (the owner's signature
/// without renewing any trust, the machine's policy and rates, a target that acts without asking), then gives the task as a person's
/// Give does. `Ok` is the tool's result.
pub trait LeaderGives: Send + Sync {
    fn give(&self, give: &LeaderGive<'_>) -> Result<Value, agora_protocol::Error>;

    /// ADR-0156 slice 3 (t-3205 S7): a leader's `task_transfer`, after the mesh found the calling run is the grant's bound run with
    /// `move_on_quota` in force. A carrier that does not take transfers answers `protocol.capability_missing`.
    fn transfer(&self, _transfer: &LeaderTransfer<'_>) -> Result<Value, agora_protocol::Error> {
        Err(
            agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::TASK_TRANSFER_V1),
        )
    }

    /// t-2128 S7c: whether this machine's policy lets a leader that runs here give at all (its `team.leader_give` is not `off`): a shared
    /// project's `task_give` goes through the hub, never through [`Self::give`], and is offered only when this says yes. No by default.
    fn gives_from_here(&self) -> bool {
        false
    }

    /// ADR-0155 slice 2 (t-2128 S8): a leader's give on a shared project as the hub carried it (`TaskDispatch.leader_give`): this
    /// machine's policy and rates, then the control layer's checks of the grant. A carrier that takes none answers
    /// `protocol.capability_missing` `team.leader_give.target.v1`.
    fn receive(
        &self,
        _dispatch: &agora_protocol::v1::TaskDispatch,
    ) -> Result<agora_protocol::v1::CommandOk, agora_protocol::Error> {
        Err(
            agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolCapabilityMissing).with(
                "capability",
                agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1,
            ),
        )
    }

    /// ADR-0156 slice 3 (t-3205 S11a): a leader's hand-on of a shared-board task as the hub carried it, first its probe
    /// (`TaskCheckpointProbe.leader_transfer`): this machine's policy, then the control layer's checks of the grant before the look. A
    /// carrier that takes none answers `protocol.capability_missing` `team.move_on_quota.target.v1`.
    fn probe_transfer(
        &self,
        _probe: &agora_protocol::v1::TaskCheckpointProbe,
    ) -> Result<agora_protocol::v1::CommandOk, agora_protocol::Error> {
        Err(
            agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolCapabilityMissing).with(
                "capability",
                agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1,
            ),
        )
    }

    /// ADR-0169 Amendment A decision 2 (t-6269 S3d-3a): a flow's give on a shared project as the hub carried it (`TaskDispatch.flow_give`):
    /// this machine's policy `flow`, then the control layer's checks against the statement it kept. A carrier that takes none answers
    /// `protocol.capability_missing` `flow.shared.v1`.
    fn receive_flow(
        &self,
        _dispatch: &agora_protocol::v1::TaskDispatch,
    ) -> Result<agora_protocol::v1::CommandOk, agora_protocol::Error> {
        Err(
            agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::FLOW_SHARED_V1),
        )
    }

    /// t-3205 S11a: then its replacing dispatch (`TaskDispatch.leader_transfer`): the policy again, the grant again, the rates.
    fn receive_transfer(
        &self,
        _dispatch: &agora_protocol::v1::TaskDispatch,
    ) -> Result<agora_protocol::v1::CommandOk, agora_protocol::Error> {
        Err(
            agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolCapabilityMissing).with(
                "capability",
                agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1,
            ),
        )
    }

    /// ADR-0155 slice 2 (t-2128 S4): the grant of `project` made at `grant_version` ended (a leader change, unbind, Remove, a renewal): its
    /// gives not yet typed into their agents are dropped and their tasks given back.
    fn grant_ended(&self, _project: &str, _grant_version: u64) {}

    /// ADR-0155 slice 2: the supervision round at `now_ms`: the gives of grants that expired by then and are not typed yet are dropped.
    fn expire(&self, _now_ms: u64) {}

    /// t-15678: the shared flow `sha256` of `project` ended here (its Stop, another flow in its place): its gives not yet typed into
    /// their agents are dropped and their tasks given back.
    fn flow_ended(&self, _project: &str, _sha256: &[u8]) {}

    /// ADR-0169 Amendment H (t-17356): one card of the shared flow `sha256` of `project` was stopped:
    /// drop only that card's untyped prompts for that flow, keep the flow, and release with `FlowStopped`.
    fn flow_task_ended(&self, _project: &str, _sha256: &[u8], _task_id: &str) {}

    /// t-15709: every give of `project` on this node's own board that has not reached its agent is taken back and its card released
    /// there, before the board is handed over to the hub. Returns how many.
    fn take_back_project(&self, _project: &str) -> usize {
        0
    }

    /// t-15678: the supervision round: the flows' gives that no longer stand and are not typed yet are dropped. The agents whose
    /// give must not be typed in this round: it was not asked, or the policy cannot be read for sure.
    fn lapsed_flows(&self) -> Vec<AgentId> {
        Vec::new()
    }

    /// t-15678: terminal agent `agent` could take its flow's give now, which was kept back in this round: asked in the next one.
    fn flow_give_ready(&self, _agent: &AgentId) {}
}

type LeaderGivesSlot = Mutex<Option<Arc<dyn LeaderGives>>>;

/// ADR-0156 slice 3 (t-3205 S8b step 2c-2): who drops the prompts an agent of this node no longer holds the task for (the node's
/// control layer), once the hub's shared board said, with its fixed notice, that the task was handed on from that agent.
pub trait TaskPrompts: Send + Sync {
    /// The hub's board handed `task` on from `holder`: its shared-board prompts for it that have not reached `holder` are dropped.
    fn moved(&self, holder: &AgentId, task: &str);
}

type TaskPromptsSlot = Mutex<Option<Arc<dyn TaskPrompts>>>;

/// ADR-0088: who raises `PreviewSuggested` for an agent's `preview_suggest` (the node, with its limits). `Err` is a stable code.
pub trait PreviewSuggest: Send + Sync {
    fn suggest(
        &self,
        agent: &AgentId,
        port: u32,
        note: &str,
    ) -> Result<(), agora_protocol::ErrorCode>;
}

type SuggestSlot = Mutex<Option<Arc<dyn PreviewSuggest>>>;

/// The answer to an agent's `preview_suggest`; `None` when the line is not one.
fn preview_reply(
    conn: &McpConnection,
    line: &str,
    suggest: &dyn PreviewSuggest,
) -> Option<Message> {
    if !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    if method != "tools/call"
        || params.get("name").and_then(Value::as_str) != Some(agora_mesh::mcp::PREVIEW_TOOL)
    {
        return None;
    }
    let args = params.get("arguments").cloned().unwrap_or(json!({}));
    let port = args
        .get("port")
        .and_then(Value::as_u64)
        .filter(|p| (1..=65535).contains(p));
    let note = args.get("note").map_or(Some(""), Value::as_str);
    let (Some(port), Some(note)) = (port, note) else {
        return Some(Message::ErrorResponse {
            id,
            code: agora_mesh::mcp::invalid_params_error(),
            data: None,
        });
    };
    // The note is the agent's words: shown as text only, without control or hidden format characters, at most 200 bytes, cut at a
    // character boundary.
    let clean: String = note
        .chars()
        .filter(|c| !c.is_control() && !agora_core::text::is_hidden(*c))
        .collect();
    let mut end = clean.len().min(200);
    while !clean.is_char_boundary(end) {
        end -= 1;
    }
    let result = match suggest.suggest(conn.agent(), port as u32, &clean[..end]) {
        Ok(()) => agora_mesh::mcp::ok_tool_result(&json!({"suggested": true, "port": port})),
        Err(code) => agora_mesh::mcp::protocol_error_result(&agora_protocol::Error::new(code)),
    };
    Some(Message::Response { id, result })
}

/// The answer to one [`SHARED_LAUNCH_METHOD`] request on `agent`'s socket; `None` when the line is not one. The answer to a refusal
/// is a JSON-RPC error (-32001) whose data names the reason; never the secret's value in either.
fn launch_reply(
    text: &str,
    agent: &AgentId,
    launcher: &dyn SharedLaunch,
    granted: &mut Vec<Held>,
) -> Option<Message> {
    let v: Value = serde_json::from_str(text).ok()?;
    if v.get("method").and_then(Value::as_str) != Some(SHARED_LAUNCH_METHOD) {
        return None;
    }
    let id = v.get("id").cloned().unwrap_or(Value::Null);
    let param = |k: &str| {
        v.get("params")
            .and_then(|p| p.get(k))
            .and_then(Value::as_str)
            .unwrap_or("")
    };
    let (item, launch_id) = (param("item"), param("launch_id"));
    Some(match launcher.launch(agent, item, launch_id) {
        Ok(plan) => {
            granted.push(Held {
                item: item.to_string(),
                launch_id: launch_id.to_string(),
                generation: plan.instance,
                told: false,
            });
            Message::Response {
                id,
                result: if plan.url.is_empty() {
                    json!({
                        "command": plan.command,
                        "args": plan.args,
                        "env": plan.env.into_iter().map(|(k, v)| (k, Value::String(v))).collect::<serde_json::Map<String, Value>>(),
                    })
                } else {
                    json!({
                        "url": plan.url,
                        "headers": plan.headers.into_iter().map(|(k, v)| json!([k, v])).collect::<Vec<Value>>(),
                    })
                },
            }
        }
        Err(reason) => Message::ErrorResponse {
            id,
            code: -32001,
            data: Some(json!({"code": "share.refused", "reason": reason})),
        },
    })
}

/// The hub's answer to a board call (ADR-0039): not shared (run it locally) or the tool's MCP result as JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardReply {
    pub shared: bool,
    pub result_json: String,
}

/// Why a board call has no result (t-3146): the hub refused it, with its error as it sent it, or the link gave none (no hub, no
/// answer in time, an answer of another kind), named by a code of the node's own. Only the hub's refusals may reach an agent as they
/// are, and only those it can act on (`replies::hub_refusal`); the link's never do.
#[derive(Debug, Clone, PartialEq)]
pub enum BoardError {
    Hub(agora_protocol::Error),
    Link(&'static str),
}

impl BoardError {
    /// The hub's refusal as it sent it: its code (one this node does not know stays as it came) and its parameters.
    pub fn hub(e: &agora_protocol::v1::ErrorInfo) -> Self {
        use agora_protocol::v1::param_value::Value;
        let mut out = agora_protocol::Error::new(agora_protocol::ErrorCode::parse(&e.code));
        for (name, value) in &e.params {
            out = match &value.value {
                Some(Value::Str(s)) => out.with(name, s.as_str()),
                Some(Value::Int(i)) => out.with(name, *i),
                None => out,
            };
        }
        BoardError::Hub(out)
    }

    /// The error code, whichever side it came from.
    pub fn code(&self) -> &str {
        match self {
            BoardError::Hub(e) => e.code.as_str(),
            BoardError::Link(code) => code,
        }
    }
}

type RemoteSlot = Mutex<Option<Arc<dyn RemoteLink>>>;

/// Sends what the broker queued for other nodes. Called after every tool call, outside the broker's lock; a failure
/// comes back to the sending agent as a notice in its inbox.
fn dispatch_outbound(mesh: &Arc<Mutex<Mesh>>, remote: &RemoteSlot, allowed: &AtomicBool) {
    let out = mesh
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take_outbound();
    if out.is_empty() {
        return;
    }
    let link = remote.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let denied_or_offline = if allowed.load(Ordering::Acquire) {
        "node.offline"
    } else {
        "node.policy_denied"
    };
    for o in out {
        let to = format!("{}/{}", o.to_node, o.to_agent);
        let failed = {
            let (mesh, from, id, to) = (
                Arc::clone(mesh),
                o.from.clone(),
                o.message_id.clone(),
                to.clone(),
            );
            move |code: String| {
                mesh.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .delivery_failed(&from, &id, &to, &code, now_ms());
            }
        };
        match &link {
            Some(l) => {
                let failed = failed.clone();
                l.post_linked(
                    o.from.as_str(),
                    &to,
                    &o.body,
                    &o.refs,
                    &agora_mesh::broker::PostLink {
                        message_id: &o.message_id,
                        reply_to: &o.reply_to,
                        reply_to_node: &o.reply_to_node,
                        // ADR-0147 Amendment B: only the hub writes a post id.
                        post_id: "",
                    },
                    Box::new(move |r| {
                        if let Err(code) = r {
                            failed(code);
                        }
                    }),
                );
            }
            None => failed(denied_or_offline.to_string()),
        }
    }
}

/// ADR-0112: whether this node offers the hub-wide view to its agents (`machines_list`, `agents_list {scope: "hub"}`).
struct Fleet {
    /// Node policy `mesh.fleet` (default true). The hub cannot change it.
    allowed: AtomicBool,
    /// The hub agreed on `mesh.fleet_status.v1` in its last `Welcome`.
    hub: AtomicBool,
    /// ADR-0156 slice 2 (t-2155): the hub agreed on `usage.quota_view.v1` in its last `Welcome`: the node lists `quota_status` and
    /// `task_route_advice` (while its messages may cross nodes) and answers them by asking the hub.
    quota: AtomicBool,
    /// ADR-0130 Amendment C (t-6547): the hub agreed on `board.project_notices.v1` in its last `Welcome`: the node sends an agent's
    /// `project_notices` to it; otherwise it answers the tool `protocol.capability_missing` and sends nothing.
    notices: AtomicBool,
    /// ADR-0156 slice 3 (t-3205 S8): the hub agreed on `task.checkpoint.shared.v1` in its last `Welcome`: its board takes the holder's
    /// `task_checkpoint` on a shared project, so the node lists it there and forwards it, stamped with the calling run.
    checkpoint: AtomicBool,
    /// ADR-0155 slice 2 (t-2128 S7c): the hub agreed on `team.leader_give.target.v1` in its last `Welcome`: its board takes the leader's
    /// `task_give` on a shared project and carries it only to machines that check it, so the node lists it there for the leader the
    /// statement it kept names, and forwards it stamped with the calling run.
    give: AtomicBool,
    /// t-3205 S11b: the hub agreed on `team.move_on_quota.target.v1` in its last `Welcome`: its board takes the leader's `task_transfer`
    /// on a shared project and carries it only to machines that check it, so the node lists it there for the leader the statement it
    /// kept names, and forwards it stamped with the calling run.
    transfer: AtomicBool,
}

impl Fleet {
    /// Offered only when the policy allows it, messages may cross nodes (`mesh.remote`), and the hub has the capability.
    fn offered(&self, remote_allowed: &AtomicBool) -> bool {
        self.allowed.load(Ordering::Acquire)
            && remote_allowed.load(Ordering::Acquire)
            && self.hub.load(Ordering::Acquire)
    }
}

struct AgentServer {
    // Whoever sets stop must then signal accept_stop to wake an idle listener before joining.
    stop: Arc<AtomicBool>,
    accept_stop: Option<agora_platform::LocalAcceptStop>,
    thread: Option<JoinHandle<()>>,
    path: PathBuf,
    /// How many times a person typed into the agent or prompted it ([`MeshServer::person_input`]); its connections' `inbox_wait`
    /// calls end when it moves.
    typed: Arc<AtomicU64>,
    /// t-6331: when a person last did (Unix ms, 0 before any): no stand begins within the quiet time after it.
    typed_at: Arc<AtomicU64>,
}

/// The longest `task_id`, `sender_node` or `sender_agent_id` a durable handoff may carry, as for an
/// agent id the holder keeps (`holder_link::MAX_AGENT_ID`). The frame limit alone would let one
/// record grow far beyond its summary and refs.
const MAX_HANDOFF_ID_BYTES: usize = crate::holder_link::MAX_AGENT_ID;

type AcceptanceNotice = agora_protocol::v1::DeliverTaskAcceptanceNotice;
type AcceptanceReceipt = agora_protocol::v1::TaskAcceptanceNoticeReceipt;

/// t-6322 (ADR-0167 Amendment B, step 2b-2b): an agent's ADR-0109 records (cross-machine handoffs, task acceptances) are keyed by the
/// run they were sent to. A dormant agent's records name the run that ended; resumed, it runs as a new one. The run that ended is
/// carried with the agent (at most [`MAX_CARRIED_RUNS`], the oldest dropped), so its records stay in its inbox and live for the
/// store's prune, until the agent leaves for good (a stop, a forget). Kept in a small file beside the stores, so a node restart after
/// the resume keeps them; no record is rewritten (a hub's retry still names the run it was sent to).
#[derive(Default)]
pub(crate) struct CarriedRuns {
    /// A dormant agent and the run that ended: its records are its own while it is dormant.
    dormant: HashMap<AgentId, crate::handoff_store::Id>,
    /// The earlier runs an agent carries since a resume for mail.
    older: HashMap<AgentId, Vec<crate::handoff_store::Id>>,
    /// Where [`Self::older`] is kept (`<data>/handoff-carried-runs`); none before the stores open.
    path: Option<PathBuf>,
}

/// t-6322: how many earlier runs an agent carries.
pub(crate) const MAX_CARRIED_RUNS: usize = 4;

impl CarriedRuns {
    /// Whether `run` is one of `agent`'s carried or dormant runs.
    fn holds(&self, agent: &AgentId, run: &[u8]) -> bool {
        self.dormant.get(agent).is_some_and(|r| r.as_slice() == run)
            || self
                .older
                .get(agent)
                .is_some_and(|runs| runs.iter().any(|r| r.as_slice() == run))
    }

    /// Reads the kept file (`<agent> <run hex>…` a line); a line that does not read is skipped.
    fn load(path: PathBuf) -> Self {
        let mut older = HashMap::new();
        let read = crate::if_there::text(&path);
        if let Err(e) = &read {
            crate::log_line!(
                "mesh: the carried runs cannot be read ({e}); the file is left as it is"
            );
        }
        // Never written over by a node that could not read it.
        let path = read.is_ok().then_some(path);
        for line in read.ok().flatten().unwrap_or_default().lines() {
            let mut words = line.split(' ');
            let Some(agent) = words
                .next()
                .filter(|a| !a.is_empty() && a.len() <= MAX_HANDOFF_ID_BYTES)
            else {
                continue;
            };
            let runs: Vec<crate::handoff_store::Id> = words
                .filter_map(crate::ledger::hex_run)
                .take(MAX_CARRIED_RUNS)
                .collect();
            if !runs.is_empty() {
                older.insert(AgentId::new(agent), runs);
            }
        }
        Self {
            dormant: HashMap::new(),
            older,
            path,
        }
    }

    /// Writes [`Self::older`] (owner-only, through a temporary file and a rename); best effort, a failed write is logged.
    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let mut text = String::new();
        let mut agents: Vec<_> = self.older.iter().collect();
        agents.sort_by(|a, b| a.0.cmp(b.0));
        for (agent, runs) in agents {
            text.push_str(agent.as_str());
            for r in runs {
                text.push(' ');
                text.push_str(&crate::ledger::run_hex(r));
            }
            text.push('\n');
        }
        if agora_platform::write_private(path, text.as_bytes()).is_err() {
            crate::log_line!("mesh: the carried runs could not be written");
        }
    }

    /// `agent` runs as `run` now: a run that ended while it was dormant is carried.
    fn resumed(&mut self, agent: &AgentId, run: crate::handoff_store::Id) {
        let Some(ended) = self.dormant.remove(agent) else {
            return;
        };
        if ended == run {
            return;
        }
        let runs = self.older.entry(agent.clone()).or_default();
        if !runs.contains(&ended) {
            runs.push(ended);
        }
        while runs.len() > MAX_CARRIED_RUNS {
            runs.remove(0);
        }
        self.save();
    }

    /// `agent` left for good: nothing of it is carried any more.
    fn forget(&mut self, agent: &AgentId) {
        self.dormant.remove(agent);
        if self.older.remove(agent).is_some() {
            self.save();
        }
    }
}

struct Handoffs<D = agora_protocol::v1::DeliverTaskHandoff> {
    store: crate::handoff_store::Store<D>,
    runs: HashMap<AgentId, (String, crate::handoff_store::Id)>,
}

/// t-10672: how many durable record writes ended ([`MeshServer::write_durable`]), told to whoever waits for one. Its lock is taken
/// with no other held.
#[derive(Default)]
struct DurableWrites {
    ended: Mutex<u64>,
    told: Condvar,
}

impl DurableWrites {
    fn seen(&self) -> u64 {
        *self.ended.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A write ended (stored, failed or given up). Called with no lock held.
    fn done(&self) {
        *self.ended.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        self.told.notify_all();
    }

    /// Waits until a write ended after `seen` was read; `false` when none did before `deadline` (a stuck disk: the retry is
    /// answered as unavailable, and the hub tries again later).
    fn wait_past(&self, seen: u64, deadline: Instant) -> bool {
        let ended = self.ended.lock().unwrap_or_else(|e| e.into_inner());
        let left = deadline.saturating_duration_since(Instant::now());
        let (ended, _) = self
            .told
            .wait_timeout_while(ended, left, |ended| *ended == seen)
            .unwrap_or_else(|e| e.into_inner());
        *ended != seen
    }
}

/// t-10672: how long a retry of a delivery being written waits for that write (all its attempts together).
const DURABLE_RETRY_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// t-10672: the records a delivery's prune took out of a store ([`crate::handoff_store::Store::take_expired`]). Made before the
/// delivery takes its locks, so it is dropped after them on every way out (a refusal, a stored record, a panic): it removes their
/// files with no lock held, then tells the store which are gone. Without it a refused delivery would leave them counted for good.
struct Pruned<'a, D> {
    slot: &'a Mutex<Option<Handoffs<D>>>,
    root: PathBuf,
    ids: Vec<crate::handoff_store::Id>,
}

impl<'a, D> Pruned<'a, D> {
    fn new(slot: &'a Mutex<Option<Handoffs<D>>>) -> Self {
        Self {
            slot,
            root: PathBuf::new(),
            ids: Vec::new(),
        }
    }

    fn take(&mut self, root: &Path, ids: Vec<crate::handoff_store::Id>) {
        self.root = root.to_path_buf();
        self.ids = ids;
    }
}

impl<D> Drop for Pruned<'_, D> {
    fn drop(&mut self) {
        if self.ids.is_empty() {
            return;
        }
        let gone = crate::handoff_store::remove_files(&self.root, &self.ids);
        if let Some(held) = self.slot.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            held.store.removed(&gone);
        }
    }
}

/// t-10672: a durable record being written outside the locks ([`MeshServer::write_durable`]). Dropped while still armed (a panic on
/// the way), it abandons the reservation and ends the broker's hold on the record's number, so one agent's inbox is never held back
/// for longer than the write.
struct DurableWrite<'a, D: crate::handoff_store::Delivery> {
    server: &'a MeshServer,
    slot: &'a Mutex<Option<Handoffs<D>>>,
    agent: &'a AgentId,
    number: u64,
    id: crate::handoff_store::Id,
    armed: bool,
}

impl<D: crate::handoff_store::Delivery> Drop for DurableWrite<'_, D> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let mut mesh = self.server.mesh.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(held) = self.slot.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            held.store.abandon(&self.id);
        }
        mesh.release_durable(self.agent, self.number);
        drop(mesh);
        self.server.durable_writes.done();
    }
}

fn handoff_message(record: &crate::handoff_store::Record) -> agora_mesh::broker::Message {
    use agora_mesh::broker::{Message, Provenance};
    let d = &record.delivery;
    Message {
        id: format!("m-{}", record.number),
        provenance: Provenance {
            from: AgentId::new(format!("{}/{}", d.sender_node, d.sender_agent_id)),
            kind: String::new(),
            node: d.sender_node.clone(),
            project: d.project_id.clone(),
            name: String::new(),
        },
        to: d.agent_id.clone(),
        body: d.summary.clone(),
        refs: d
            .refs
            .iter()
            .map(|r| format!("{}:{r}", d.sender_node))
            .collect(),
        at_ms: record.accepted_at_ms,
        reply_to: None,
        kind: "handoff",
        task_acceptance: None,
        remote: None,
        post_id: None,
        broadcast: None,
    }
}

fn acceptance_message(
    record: &crate::handoff_store::Record<AcceptanceNotice>,
) -> agora_mesh::broker::Message {
    use agora_mesh::broker::{Message, Provenance, TaskAcceptance};
    let notice = &record.delivery;
    Message {
        id: format!("m-{}", record.number),
        provenance: Provenance {
            from: AgentId::new("hub/board"),
            kind: String::new(),
            node: "hub".into(),
            project: notice.project_id.clone(),
            name: String::new(),
        },
        to: notice.agent_id.clone(),
        body: String::new(),
        refs: Vec::new(),
        at_ms: record.accepted_at_ms,
        reply_to: None,
        kind: "task_accepted",
        task_acceptance: Some(Box::new(TaskAcceptance {
            project_id: notice.project_id.clone(),
            task_id: notice.task_id.clone(),
            report_revision: notice.report_revision,
            accepted_at_ms: notice.accepted_at_ms,
        })),
        remote: None,
        post_id: None,
        broadcast: None,
    }
}

/// t-6452: the "gone" notices (ADR-0167 Amendment B point 6) for senders on other machines that are not told yet, because the hub link
/// carried no notices then, or the hub or the sender's machine could not be reached. Each holds what its notice needs (the recipient
/// may be dropped meanwhile), when it was first left untold and when it may be posted again (at once for one left while the link was
/// down, [`UNTOLD_GONE_AGAIN_MS`] after the hub could not take it); posted again by [`MeshServer::retell_gone`] while the link carries
/// notices. At most [`UNTOLD_GONE_MAX`] (the oldest go first), the newest per recipient and sender, each for [`UNTOLD_GONE_FOR_MS`]. Kept
/// in memory only: a node's restart loses them, as it loses the told marks.
pub(crate) type UntoldGone = std::collections::VecDeque<UntoldNotice>;

/// t-13886: the notices about deleted mail ([`crate::lost_mail`]), held here from the start's plan on, so a round with nothing to do
/// touches no file: the list, its file (written only when the list changes), the notices handed to the hub and not answered yet (the
/// link always answers, a dropped post as `node.offline`), and when one the hub could not take may be handed again
/// ([`UNTOLD_GONE_AGAIN_MS`] later). `writes` counts the file's writes, for the tests.
#[derive(Default)]
pub(crate) struct LostMail {
    path: Option<std::path::PathBuf>,
    list: Vec<crate::lost_mail::Lost>,
    in_flight: std::collections::HashSet<String>,
    next_try: HashMap<String, u64>,
    writes: u64,
}

impl LostMail {
    /// Writes the list (none when it is empty) to its file; a failure is logged and tried again at the next change.
    fn save(&mut self) {
        let Some(path) = &self.path else {
            return;
        };
        self.writes += 1;
        if let Err(e) = crate::lost_mail::save(path, &self.list) {
            // Operational log, not UI text.
            crate::log_line!("mesh: {} not written ({e})", path.display());
        }
    }
}

/// ADR-0211: the inboxes kept for agents that may resume the same conversation ([`crate::inbox_kept`]): the list and its file, and the
/// resumes under way, each launch with the one token it was given ([`MeshServer::begin_kept_resume`]): two launches of the same agent may
/// run side by side (t-17901), and the first that started the agent takes the mail. The list, the arm and the drop are decided under this
/// one lock, so a drop never takes a file whose resume is under way.
#[derive(Default)]
pub(crate) struct KeptMail {
    path: Option<std::path::PathBuf>,
    list: Vec<crate::inbox_kept::Kept>,
    resuming: HashMap<AgentId, std::collections::BTreeSet<u64>>,
    next_token: u64,
}

impl KeptMail {
    /// Writes the list (none when it is empty); a failure is logged, and the next change writes it again.
    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        if let Err(e) = crate::inbox_kept::save(path, &self.list) {
            // Operational log, not UI text.
            crate::log_line!("mesh: {} not written ({e})", path.display());
        }
    }

    /// The kept runs of `agent` (one conversation's), oldest first.
    fn runs_of(&self, agent: &AgentId) -> Vec<[u8; 16]> {
        self.list
            .iter()
            .filter(|k| k.agent == agent.as_str())
            .filter_map(crate::inbox_kept::Kept::run)
            .collect()
    }

    /// The runs whose files a start keeps.
    fn runs(&self) -> Vec<[u8; 16]> {
        self.list
            .iter()
            .filter_map(crate::inbox_kept::Kept::run)
            .collect()
    }
}

/// t-6452: one of [`UntoldGone`]: the sender's look, its notice, when first left untold and when it may be posted again (ms).
pub(crate) type UntoldNotice = (
    agora_mesh::broker::Overdue,
    agora_mesh::broker::WaitNotice,
    u64,
    u64,
);

/// t-6452: how long after the hub could not take an untold "gone" notice it is posted again.
pub(crate) const UNTOLD_GONE_AGAIN_MS: u64 = 60_000;

/// t-6452: how many untold "gone" notices a node keeps.
pub(crate) const UNTOLD_GONE_MAX: usize = 256;

/// t-6452: how long an untold "gone" notice is kept: a day.
pub(crate) const UNTOLD_GONE_FOR_MS: u64 = 24 * 60 * 60 * 1000;

/// t-6452: keeps `item`'s notice in `batch`: an older one for the same recipient and sender gives way to it, and it gives way to a newer
/// one already kept.
pub(crate) fn keep_untold_gone(batch: &Mutex<UntoldGone>, item: UntoldNotice) {
    let mut b = batch.lock().unwrap_or_else(|e| e.into_inner());
    let o = &item.0;
    let same = |k: &agora_mesh::broker::Overdue| {
        k.recipient == o.recipient && k.sender_node == o.sender_node && k.sender == o.sender
    };
    if b.iter().any(|(k, ..)| same(k) && k.newest > o.newest) {
        return;
    }
    b.retain(|(k, ..)| !same(k));
    b.push_back(item);
    while b.len() > UNTOLD_GONE_MAX {
        b.pop_front();
    }
}

/// A give-back this node's own board could not write, including the flow whose queued prompt was dropped, if any.
type Unreleased = (
    AgentId,
    String,
    crate::task_dispatch::DispatchAnchor,
    agora_protocol::v1::DispatchFailureReason,
    Option<[u8; 32]>,
);

pub struct MeshServer {
    /// ADR-0057: answers `agent_start`, `agent_wait` and `agent_output`; without it those tools are not listed.
    helpers: Arc<HelpersSlot>,
    shared_launch: Arc<LaunchSlot>,
    /// ADR-0118: who takes the agents' own state reports.
    state_reports: Arc<ReportSlot>,
    preview_suggest: Arc<SuggestSlot>,
    /// ADR-0155: the node's record of who each agent is, for the team tools.
    identities: Arc<IdentitiesSlot>,
    /// ADR-0155 slice 2: who carries out a leader's `task_give`; without it the tool is not listed.
    leader_gives: Arc<LeaderGivesSlot>,
    /// ADR-0156 slice 3 (t-3205 S8b): who drops the prompts of a task the hub's board handed on from an agent here.
    task_prompts: TaskPromptsSlot,
    /// Whether messages may cross to and from other nodes (node policy `mesh.remote`, ADR-0031).
    remote_allowed: Arc<AtomicBool>,
    remote: Arc<RemoteSlot>,
    /// ADR-0112: node policy `mesh.fleet` and whether the hub offers `fleet_status`.
    fleet: Arc<Fleet>,
    subtasks_agreed: Arc<AtomicBool>,
    /// t-13368: the connections whose agents wait in `inbox_wait`.
    inbox_wakes: Arc<inbox_wakes::InboxWakes>,
    /// t-6331: the stands open now, of every agent ([`MAX_STANDS`]).
    stands_open: Arc<AtomicUsize>,
    /// ADR-0175 decision 6 (t-6332 B3): the hub agreed on `mesh.notice.v1` in its last `Welcome`: it carries this node's notices to a
    /// sender's machine, and other machines' to here.
    notice_link: Arc<AtomicBool>,
    wake_notice_link: Arc<AtomicBool>,
    /// ADR-0190 Amendment E: the hub agreed on `mesh.wake_turn.v1`.
    wake_turn_link: AtomicBool,
    /// t-6452: the "gone" notices for senders on other machines not told yet ([`MeshServer::retell_gone`]).
    untold_gone: Arc<Mutex<UntoldGone>>,
    /// t-13886: where the notices about mail a start deleted are kept, and which of them the hub has now.
    lost_mail: Arc<Mutex<LostMail>>,
    kept_mail: Arc<Mutex<KeptMail>>,
    /// ADR-0155 (t-3069): whether the hub answers a shared project's team tools on its board (`HUB_TEAM_*`).
    team_hub: Arc<std::sync::atomic::AtomicU8>,
    /// t-6321: each shared project's bound leader as the hub's board last said it (`None`: none bound), and when, for a node that
    /// keeps no statement of that team ([`Self::leaders_of`]); asked again after [`HUB_LEADER_FOR`].
    hub_leaders: Arc<Mutex<HubLeaders>>,
    /// t-6321: when [`MeshServer::look_for_no_route`] first saw each running agent.
    first_seen: Mutex<HashMap<AgentId, Instant>>,
    /// ADR-0131.
    take_next: Arc<TakeNext>,
    shares: Arc<Shares>,
    /// ADR-0039: the shared-board leases renewed for running agents (a leaf lock).
    renewals: Arc<LeaseRenewals>,
    mesh: Arc<Mutex<Mesh>>,
    /// Serializes local writers. Take it before the broker lock when both are needed.
    /// A command acknowledges a local board change only after this store commits.
    local_boards: Arc<Mutex<Option<local_board::LocalBoards>>>,
    kept_tasks: Arc<Mutex<Option<kept_tasks::KeptTasks>>>,
    /// Closed right before the one-machine board is written for the last time.
    board_gate: Arc<kept_tasks::BoardGate>,
    join_overflow: Mutex<HashMap<String, usize>>,
    /// Whether this node offers local Review boards: a board opened at startup with at least one project whose Review is on. A
    /// project adopted for its team (ADR-0155) is written on the board with its Review off, so adoption alone never sets it.
    local_review_available: AtomicBool,
    /// Whether this node keeps a durable local board at all (opened at startup, or started by an adoption), so its changes are recorded
    /// as events whatever the Review offer says (ADR-0155, agent-113's 2a-1 answer 3).
    local_board_records: AtomicBool,
    /// ADR-0155: whether this node writes teams (`team.v1`); [`local_board::TEAM_WRITER`] until a test turns it off. Shared with the
    /// agents' connections, which list the team tools only while it is on.
    team_writer: Arc<AtomicBool>,
    /// ADR-0155 (t-2931 slice 3d-3): whether the connected hub agreed on `team.v1`; only then does a board join carry a team.
    hub_teams: Arc<AtomicBool>,
    /// ADR-0155 slice 2 (t-2128 S7b): the hub's team statements of shared projects as this node keeps them, set once at startup and
    /// taken only on the hub link. Unset: a statement is a missing capability.
    /// Shared with the agents' connections, which list a shared project's `task_give` from it (S7c).
    hub_statements: Arc<std::sync::OnceLock<Arc<hub_team::HubTeams>>>,
    /// Where the local board lives and whose it is, from startup: a team adoption starts the board there if the node has none (ADR-0155).
    local_board_at: Mutex<Option<(PathBuf, String)>>,
    /// t-6599: the projects whose durable board did not open at startup because cards it cannot read could not be kept beside it
    /// ([`local_board::AsideNotKept`]): their board calls are refused (`board.unavailable`) for this run, never answered by an empty
    /// board in memory whose tasks the next start would not have.
    local_board_refused: Arc<Mutex<std::collections::BTreeSet<String>>>,
    /// Serializes live deltas and restatements. The timestamp is the next full retry after a log error.
    local_board_events: Mutex<Option<Instant>>,
    dir: PathBuf,
    // When both locks are needed, take the broker before the handoff store. A durable record is written with neither held
    // (t-10672): the broker holds back its agent's newer items until it is published ([`agora_mesh::broker::Mesh::hold_durable`]),
    // which keeps it in order with MCP cursors; the commit rechecks the agent's run under both locks.
    handoffs: Mutex<Option<Handoffs>>,
    acceptance_notices: Mutex<Option<Handoffs<AcceptanceNotice>>>,
    /// t-10672: counts the durable record writes that ended, for a retry of a delivery being written to wait on.
    durable_writes: DurableWrites,
    /// t-6322 (step 2b-2b): the runs whose ADR-0109 records still belong to an agent besides its current one ([`CarriedRuns`]). Taken
    /// after the handoff stores when both are held.
    carried: Mutex<CarriedRuns>,
    /// ADR-0079: the durable copy of each run's ordinary inbox ([`crate::inbox_store`]). Taken before the broker when both are held
    /// (the writer thread); a run's binding takes it alone, then the broker.
    inbox_store: Arc<Mutex<Option<crate::inbox_store::InboxStore>>>,
    /// Writes new inbox items to [`Self::inbox_store`] every [`INBOX_FLUSH_EVERY`] (started by [`Self::open_inboxes`]).
    inbox_writer: Mutex<Option<JoinHandle<()>>>,
    /// t-16690: wakes `agora-mesh-inboxes` when something may be unwritten (1 wake/s safety cap instead of 20/s).
    /// Read marks moved by paths outside `inbox` tool calls (e.g., a hook report or stand) still persist within 1 s.
    inbox_wake: Arc<(Mutex<bool>, Condvar)>,
    inbox_flush_passes: Arc<std::sync::atomic::AtomicU64>,
    /// ADR-0147 Amendment B: the salt of the unread items' keys ([`crate::unread_keys`]), set by [`Self::open_unread_salt`].
    unread_salt: std::sync::OnceLock<crate::unread_keys::Salt>,
    agents: Mutex<HashMap<AgentId, AgentServer>>,
    /// #1093: agents whose endpoint is closing (an `unregister` between taking it out of `agents` and its broker `leave`), with how
    /// many closings are under way. Taken before `agents` wherever both are held. A registration of the agent waits until none is
    /// (`left` is told), so a closing that is still under way never removes the socket file or the broker entry of a newer endpoint.
    leaving: Mutex<HashMap<AgentId, u32>>,
    left: Condvar,
    /// A test holds a closing here, after its endpoint thread ended and before it removes the socket file: it says it got there,
    /// then waits to be let go.
    #[cfg(test)]
    pause_leaving: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>>,
    stop: Arc<AtomicBool>,
    /// ADR-0169 (t-6003): what a flow's step is checked against before it runs (the owner's statement still vouched for, the machine's
    /// `flow` policy not off), set by the daemon; none set, no flow runs here.
    flow_guard: std::sync::OnceLock<flow_driver::FlowGuard>,
    /// t-6003 S3b-3b: who makes a flow's gives (the daemon's control layer); none set, a run at a give waits.
    flow_gives: std::sync::OnceLock<Arc<dyn flow_driver::FlowGives>>,
    /// t-6003 S3b-3c: the answers of the checks the driver sent, queued by their threads for its next pass.
    flow_answers: Arc<Mutex<Vec<flow_driver::CheckAnswer>>>,
    ticker: Option<JoinHandle<()>>,
    /// ADR-0039: writes the renewal table to its file when it changed (started by [`Self::open_lease_renewals`]).
    renewal_writer: Mutex<Option<JoinHandle<()>>>,
    /// Where this node reserves its broker's ids (#965); the ticker reserves again when a range nears its end or none was had.
    ids_file: Arc<Mutex<Option<PathBuf>>>,
    /// ADR-0095: the dispatches that have not reached their agent yet.
    dispatches: Arc<crate::task_dispatch::Dispatches>,
    failed_dispatches: Arc<Mutex<Vec<FailedDispatch>>>,
    /// t-18337: the claims of flows' gives that got no answer in time, given back like [`Self::failed_dispatches`].
    unanswered_claims: Arc<Mutex<Vec<UnansweredClaim>>>,
    /// Whether the hub of the link that is up takes [`Self::failed_dispatches`] (`board.history.v1`).
    release_link: AtomicBool,
    /// t-15677: give-backs on this node's own boards that could not be written: the agent, its task and the claim they undo.
    unreleased: Mutex<Vec<Unreleased>>,
    /// ADR-0190 decision 3 (slice 4): the host-mode runs' wakes, written by their connections and answered on the report socket.
    host_notices: Arc<crate::host_notice::HostNotices>,
    /// ADR-0197 (t-11275): what `machine_load` answers from, written by the node's supervision tick.
    machine_load: Arc<Mutex<crate::agent_resources::LoadView>>,
    jobs: Arc<jobs::Jobs>,
    /// ADR-0147: when an idle agent is told that messages wait for it.
    notices: Arc<crate::mesh_notice::Notices>,
    /// ADR-0169 decision 4 (t-6004 S4b-2): this machine's flow checks, set once by the node; the broker's runner and the hub's
    /// requests start them, and a flow's Stop, replacement or expiry ends them.
    flow_checks: std::sync::OnceLock<Arc<crate::flow_checks::FlowChecks>>,
    /// t-6454: the claimed cards this node's board set aside at start, by the agent that held each: it is told when it registers that
    /// it holds the card no longer.
    aside_claims: Mutex<Vec<(AgentId, String)>>,
}

/// ADR-0095: a task claimed for an agent and the prompt that gives it the task.
#[derive(Debug)]
pub struct DispatchClaim {
    pub prompt: String,
    /// Claimed on the hub's shared board (ADR-0039), which has no release: it cannot be given back.
    pub shared: bool,
    pub(crate) anchor: Option<crate::task_dispatch::DispatchAnchor>,
    /// t-19468: its row from before the hub was asked, to be handed over before the prompt goes anywhere.
    pub(crate) asked: Option<crate::task_dispatch::kept::Asked>,
}

/// Where a board call went: the node's own broker answers it, the hub's board answered it (its MCP tool result), or the project is
/// shared and the hub cannot be asked.
enum BoardRoute {
    Local,
    Shared(Value),
    Unavailable,
}

fn board_unavailable(project: &str) -> agora_protocol::Error {
    agora_protocol::Error::new(agora_protocol::ErrorCode::BoardUnavailable)
        .with("project_id", project)
}

/// ADR-0212: how a flow is named beside the finished cards' ids. Its hash is of the owner's signed statement, so it is one enabling of it.
pub(crate) fn flow_id(sha256: &[u8]) -> String {
    sha256.iter().fold(String::from("flow:"), |mut id, b| {
        let _ = std::fmt::Write::write_fmt(&mut id, format_args!("{b:02x}"));
        id
    })
}

/// The machine could not write its board: the change was not made and the board is as it was.
fn board_not_saved(project: &str) -> agora_protocol::Error {
    agora_protocol::Error::new(agora_protocol::ErrorCode::BoardNotSaved).with("project_id", project)
}

/// The text of an MCP tool result and whether it is a tool error; `None` for a result of another shape.
fn tool_text(result: &Value) -> Option<(&str, bool)> {
    let text = result.get("content")?.get(0)?.get("text")?.as_str()?;
    Some((
        text,
        result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    ))
}

/// What the hub's answer to a give-back says of the claim.
enum Released {
    /// The card is open again.
    Yes,
    /// Refused for good: the claim is over, or another's.
    No,
    /// The hub does not know the card, or has not heard of its agent since the link is up: asked again, a few times.
    NotFound,
    /// No answer, or one that says nothing of the claim (its store failed, it cannot be read): asked again.
    Unknown,
}

fn released(answer: &Result<BoardReply, BoardError>) -> Released {
    use agora_protocol::ErrorCode;
    let Ok(reply) = answer else {
        return Released::Unknown;
    };
    let result: Value = serde_json::from_str(&reply.result_json).unwrap_or_default();
    match tool_text(&result) {
        Some((text, true)) => match tool_error(text).map(|e| e.code) {
            Some(ErrorCode::TaskNotOwner | ErrorCode::ProtocolInvalidMessage) => Released::No,
            Some(ErrorCode::TaskNotFound) => Released::NotFound,
            _ => Released::Unknown,
        },
        Some((_, false)) => Released::Yes,
        None => Released::Unknown,
    }
}

/// A board tool error (`{"error": {"code", "params"}}`) as the protocol error it carries; `None` when it is not one.
fn tool_error(text: &str) -> Option<agora_protocol::Error> {
    let v: Value = serde_json::from_str(text).ok()?;
    let err = v.get("error")?;
    let mut e =
        agora_protocol::Error::new(agora_protocol::ErrorCode::parse(err.get("code")?.as_str()?));
    if let Some(params) = err.get("params").and_then(Value::as_object) {
        for (k, v) in params {
            if let Some(s) = v.as_str() {
                e = e.with(k, s);
            } else if let Some(i) = v.as_i64() {
                e = e.with(k, i);
            }
        }
    }
    Some(e)
}

#[cfg(test)]
mod ask_tests;
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod bound_dispatch_tests;
#[cfg(test)]
mod checkpoint_tools_tests;
#[cfg(test)]
mod early_method_tests;
#[cfg(test)]
mod first_call_tests;
#[cfg(test)]
mod host_prompt_tests;
#[cfg(test)]
mod hub_refusal_tests;
#[cfg(test)]
mod met_project_tests;
#[cfg(test)]
mod own_board_edit_tests;
#[cfg(test)]
mod run_end_inbox_tests;
#[cfg(test)]
mod stand_tests;
#[cfg(test)]
mod team_tools_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod transfer_tests;

/// Preserve the original cause across retries, even when the grant expires while offline.
#[derive(Clone, PartialEq, Eq)]
struct FailedDispatch {
    given: crate::task_dispatch::Given,
    reason: agora_protocol::v1::DispatchFailureReason,
    /// The hub's answers so far that it does not find the card or its agent.
    lost: Option<NotFound>,
}

/// t-18337: a flow's give whose claim got no answer in time, so nothing was typed; the hub may have stored the claim. `given` has the
/// claim's revision when a late answer brought it, and 0 otherwise: then the hub is asked by the `digest` of the give's reference.
#[derive(Clone)]
struct UnansweredClaim {
    given: crate::task_dispatch::Given,
    digest: String,
    /// The give's record ([`hub_team::HubTeams::noted_give`]): one made since stays.
    noted: Option<u64>,
    lost: Option<NotFound>,
}

impl UnansweredClaim {
    /// Keeps it for the next try, on disk too.
    fn wait_for_the_hub(
        self,
        queue: &Mutex<Vec<Self>>,
        dispatches: &crate::task_dispatch::Dispatches,
    ) {
        const MAX: usize = 128;
        if self.revision() == 0 {
            dispatches.kept.unanswered(&self.given, &self.digest);
        } else {
            let refused = agora_protocol::v1::DispatchFailureReason::Refused;
            dispatches.kept.not_taken(&self.given, refused);
        }
        let mut rows = queue.lock().unwrap_or_else(|e| e.into_inner());
        if rows.len() == MAX {
            // Its row on disk stays: the node's next start tries it again.
            let oldest = rows.remove(0);
            crate::log_line!(
                "task {}: the give-back of its unanswered claim waits for the node's next start, too many wait for the hub",
                oldest.given.task_id
            );
        }
        rows.push(self);
    }

    fn settled(&self, dispatches: &crate::task_dispatch::Dispatches) {
        if self.revision() == 0 {
            let kept = &dispatches.kept;
            kept.unanswered_settled(&self.given, &self.digest);
        } else {
            dispatches.kept.settled(&self.given);
        }
    }

    fn revision(&self) -> u64 {
        self.given.anchor.as_ref().map_or(0, |a| a.revision)
    }
}

/// What the hub said of such a claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClaimSaid {
    Made(u64),
    /// Nothing, or nothing that can be read: it may be stored.
    Nothing,
    Refused,
}

impl ClaimSaid {
    fn of(answer: &Result<BoardReply, BoardError>) -> Self {
        let Ok(reply) = answer else {
            return Self::Nothing;
        };
        if !reply.shared {
            return Self::Refused;
        }
        let result: Value = serde_json::from_str(&reply.result_json).unwrap_or_default();
        match tool_text(&result) {
            Some((_, true)) => Self::Refused,
            Some((text, false)) => serde_json::from_str::<Value>(text)
                .ok()
                .and_then(|v| v["claim_revision"].as_str()?.parse().ok())
                .map_or(Self::Nothing, Self::Made),
            None => Self::Nothing,
        }
    }
}

/// The wait for the answer to such a claim. The hub's answer and the end of the wait come from two threads, in either order; `settle`
/// runs once, when both came. A call that never ends (its link never took it) asks for nothing.
struct ClaimWatch {
    /// What names the claim: the give, and the digest of its reference.
    asked: (crate::task_dispatch::Given, String),
    dispatches: Arc<crate::task_dispatch::Dispatches>,
    state: Mutex<(bool, Option<ClaimSaid>)>,
    settle: Box<dyn Fn(ClaimSaid) + Send + Sync>,
}

impl ClaimWatch {
    /// The hub is asked next (t-19468).
    fn asking(&self) {
        let (given, digest) = &self.asked;
        self.dispatches.kept.asking(given, digest);
    }

    /// The caller heard the answer and sees to the row from here on.
    fn heard(&self) -> crate::task_dispatch::kept::Asked {
        let (given, digest) = self.asked.clone();
        crate::task_dispatch::kept::Asked::new(Arc::clone(&self.dispatches), given, digest)
    }

    fn answered(&self, said: ClaimSaid) {
        self.step(|state| state.1 = Some(said));
    }

    fn given_up(&self) {
        self.step(|state| state.0 = true);
    }

    fn step(&self, change: impl FnOnce(&mut (bool, Option<ClaimSaid>))) {
        let said = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            change(&mut state);
            state.1.filter(|_| state.0)
        };
        if let Some(said) = said {
            (self.settle)(said);
        }
    }
}

/// t-15701: how often, and for how long, the hub did not find a give-back's card or agent. It says the same of a card that is gone and
/// of an agent it has not heard of yet, so only its staying so tells: a bad line can bring many links in a minute.
#[derive(Clone, Copy, PartialEq, Eq)]
struct NotFound {
    times: u32,
    first: std::time::Instant,
    last: std::time::Instant,
}

impl NotFound {
    const TIMES: u32 = 5;
    const FOR: std::time::Duration = std::time::Duration::from_secs(10 * 60);

    fn once_more(before: Option<Self>, now: std::time::Instant) -> Self {
        Self {
            times: before.map_or(0, |b| b.times).saturating_add(1),
            first: before.map_or(now, |b| b.first),
            last: now,
        }
    }

    fn for_good(self) -> bool {
        self.times >= Self::TIMES && self.last.duration_since(self.first) >= Self::FOR
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod claim_watch_tests {
    use super::*;

    #[test]
    fn a_claim_given_up_is_settled_once_by_whatever_the_hub_says_of_it() {
        let reply = |shared, result: Value| {
            Ok(BoardReply {
                shared,
                result_json: result.to_string(),
            })
        };
        let no = agora_protocol::Error::new(agora_protocol::ErrorCode::TaskNotOpen);
        for (answer, said) in [
            (
                reply(
                    true,
                    agora_mesh::mcp::ok_tool_result(&json!({"claim_revision": "7"})),
                ),
                ClaimSaid::Made(7),
            ),
            (reply(true, json!({})), ClaimSaid::Nothing),
            (Err(BoardError::Link("node.offline")), ClaimSaid::Nothing),
            (
                reply(true, agora_mesh::mcp::protocol_error_result(&no)),
                ClaimSaid::Refused,
            ),
            (reply(false, json!({})), ClaimSaid::Refused),
        ] {
            assert_eq!(ClaimSaid::of(&answer), said);
        }
        for late in [false, true] {
            let settled = Arc::new(Mutex::new(Vec::new()));
            let seen = Arc::clone(&settled);
            let watch = ClaimWatch {
                asked: (
                    crate::task_dispatch::Given {
                        agent: AgentId::new("a"),
                        task_id: "t-1".into(),
                        shared: true,
                        anchor: None,
                        leader: None,
                    },
                    String::new(),
                ),
                dispatches: Arc::default(),
                state: Mutex::default(),
                settle: Box::new(move |said| seen.lock().unwrap().push(said)),
            };
            if late {
                watch.given_up();
            } else {
                watch.answered(ClaimSaid::Made(7));
            }
            assert!(settled.lock().unwrap().is_empty(), "late {late}");
            if late {
                watch.answered(ClaimSaid::Made(7));
            } else {
                watch.given_up();
            }
            assert_eq!(*settled.lock().unwrap(), [ClaimSaid::Made(7)]);
        }
    }

    /// A node of its own with agent `a` in project `p`, and the claims it still has to give back.
    fn node(tag: &str) -> (MeshServer, impl Fn(&MeshServer) -> usize) {
        let dir = std::env::temp_dir().join(format!("claim-watch-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let server = MeshServer::new(&dir.join("m"), Limits::default()).unwrap();
        server.mesh.lock().unwrap().register(AgentInfo {
            id: AgentId::new("a"),
            node: "n".into(),
            project: "p".into(),
            kind: "fixture".into(),
            label: "a".into(),
            worktree: String::new(),
            state: "idle".into(),
        });
        (server, |s: &MeshServer| {
            s.unanswered_claims.lock().unwrap().len()
        })
    }

    /// The hub's answer comes after this node gave up on the claim: one that may be stored is given back, a refused one is not.
    #[test]
    fn a_claim_refused_after_the_wait_is_not_given_back() {
        let (server, waits) = node("late");
        for (said, kept) in [
            (ClaimSaid::Refused, 0),
            (ClaimSaid::Nothing, 1),
            (ClaimSaid::Made(7), 2),
        ] {
            let watch =
                server.watch_claim("p", &AgentId::new("a"), "t-1", Some([1; 32]), b"reference");
            watch.given_up();
            watch.answered(said);
            assert_eq!(waits(&server), kept, "{said:?}");
        }
    }

    /// t-19468: what was written down before the question is on the disk until the hub's last word, and then names what is known.
    #[test]
    fn a_claims_row_follows_an_answer_that_comes_after_the_wait() {
        let dir = std::env::temp_dir().join(format!("claim-row-{}", std::process::id()));
        for (said, rows) in [
            (ClaimSaid::Refused, 0),
            (ClaimSaid::Nothing, 1),
            (ClaimSaid::Made(7), 1),
        ] {
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let (server, _) = node("row");
            let left = || crate::task_dispatch::kept::Kept::default().open(&dir);
            let _ = server.dispatches().kept.open(&dir);
            let (agent, digest) = (AgentId::new("a"), Some([1; 32]));
            let watch = server.watch_claim("p", &agent, "t-1", digest, b"reference");
            watch.asking();
            watch.given_up();
            assert!(left()[0].digest().is_some(), "{said:?}: no answer yet");
            watch.answered(said);
            let left = left();
            assert_eq!(left.len(), rows, "{said:?}");
            let by_digest = left.iter().filter(|r| r.digest().is_some()).count();
            assert_eq!(
                by_digest,
                usize::from(said == ClaimSaid::Nothing),
                "{said:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-18528: a person's or a leader's give has a reference and no flow. Its claim is watched as a flow's is: given up on and not
    /// refused, it waits to be given back by the digest of its reference, with no flow named.
    #[test]
    fn a_persons_give_is_given_back_as_a_flows_is() {
        let (server, waits) = node("person");
        for (said, kept) in [
            (ClaimSaid::Refused, 0),
            (ClaimSaid::Nothing, 1),
            (ClaimSaid::Made(7), 2),
        ] {
            let watch = server.watch_claim("p", &AgentId::new("a"), "t-1", None, b"reference");
            watch.given_up();
            watch.answered(said);
            assert_eq!(waits(&server), kept, "{said:?}");
        }
        let claims = server.unanswered_claims.lock().unwrap();
        assert!(claims
            .iter()
            .all(|c| c.given.leader.is_none() && c.noted.is_none()));
    }

    /// A hub that takes the claim at once.
    struct Takes;

    impl RemoteLink for Takes {
        fn post(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: &[String],
            done: Box<dyn FnOnce(Result<(), String>) + Send>,
        ) {
            done(Err("node.offline".into()));
        }

        fn board(
            &self,
            _: &str,
            _: &str,
            tool: &str,
            _: &str,
            done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
        ) {
            let answer = if tool == "task_list" {
                json!([{"task_id": "t-1", "title": "a card", "detail": "", "status": "open"}])
            } else {
                json!({"claim_revision": "7"})
            };
            done(Ok(BoardReply {
                shared: true,
                result_json: agora_mesh::mcp::ok_tool_result(&answer).to_string(),
            }));
        }
    }

    /// A claim whose answer came in time stands: nothing gives it back.
    #[test]
    fn a_claim_answered_in_time_is_not_given_back() {
        let (server, waits) = node("in-time");
        server.set_remote(Arc::new(Takes));
        let reference: Option<(&[u8], [u8; 16])> = Some((b"reference", [2; 16]));
        let claim = server
            .dispatch_claim_at("p", &AgentId::new("a"), "t-1", reference, 0, Some([1; 32]))
            .unwrap();
        assert_eq!(claim.anchor.map(|a| a.revision), Some(7));
        assert_eq!(waits(&server), 0);
    }
}

#[cfg(test)]
mod bind_backoff_tests {
    use super::*;

    #[test]
    fn bind_github_reporting_run_backs_off_from_1ms_not_100ms() {
        let stop = AtomicBool::new(false);
        let run = [7u8; 16];
        // Best of five tries so an occasional ~500 ms process pause on a busy test machine does not flake:
        // 2 busy replies sleep 1 + 2 = 3 ms with backoff vs >= 200 ms (2 * POLL) at fixed POLL.
        let mut best = Duration::MAX;
        for _ in 0..5 {
            let mut calls = 0usize;
            let t0 = Instant::now();
            let got = TakeNext::bind_github_reporting_run_with(
                &stop,
                || {
                    calls += 1;
                    if calls <= 2 {
                        Err("supervisor_busy")
                    } else {
                        Ok(run)
                    }
                },
                || {},
            );
            let took = t0.elapsed();
            assert_eq!(got, Some(run));
            assert_eq!(calls, 3);
            best = best.min(took);
        }
        assert!(
            best < 2 * POLL,
            "best of 5 took {best:?}, expected < {:?}",
            2 * POLL
        );

        // `stop` still ends the wait immediately.
        stop.store(true, Ordering::Release);
        assert_eq!(
            TakeNext::bind_github_reporting_run_with(&stop, || Err("supervisor_busy"), || {}),
            None
        );
    }
}
