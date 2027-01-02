//! The node daemon: supervisor + control socket + event buffer, running without any hub.
//!
//! Events go to the durable buffer (`event_buffer`) as protocol `Event`s; with no hub connected they are
//! simply retained (size-capped) until one acknowledges them. Agents never depend on any of this succeeding.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agora_adapters::host::AdapterEvent;
use agora_core::{AgentId, AgentState, NodeId};
use agora_protocol::v1::{self, event::Body};
use prost::Message;

use crate::control::{ControlContext, ControlServer, ProjectEntry};
use crate::event_buffer::DiskEventLog;
use crate::git;
use crate::supervisor::{
    AgentView, NodeLimits, RestartPolicy, Supervisor, SupervisorConfig, SupervisorEvent,
};
use crate::terminal::TerminalOptions;

mod events;
mod leader_give;
mod node;
mod pausing;
mod policy;
mod waiting;
mod workers;
#[cfg(test)]
pub(crate) use workers::{chat_event, deliver_held, takes_held};

use policy::*;
pub use policy::{
    policy_of, policy_sandbox_entries, read_policy, FlowPolicy, JobsPolicy, Policy, ResumePolicy,
    SignedUnread, UpdateAuto, POLICY_FILE,
};

/// ADR-0169 decision 6 (t-6003 S3b-3c): this machine's `flow` policy as its file says now. `None` (no data folder): `off`.
pub fn flow_policy_for(data: Option<&std::path::Path>) -> FlowPolicy {
    data.map_or(FlowPolicy::Off, |d| read_policy(&d.join(POLICY_FILE)).flow)
}
use waiting::EventLog;
pub(crate) use workers::ms_after;
use workers::*;
pub use workers::{load_manifests, DRAIN_WAIT, LOCK_RETRY_UNTIL, LOCK_WAIT, LOOP_WAIT};

const TICK: Duration = Duration::from_millis(100);
/// How long a pass of the supervision loop waits for the restarts it began (t-13901); one that takes longer is put back by a later pass.
const RESTART_WAIT: Duration = Duration::from_millis(50);

/// t-13731: rests `time` between two looks of a background thread, in one sleep: a thread that woke every 100 ms only to see `stop`
/// kept an idle laptop's processor from its deep sleep. Whoever sets `stop` unparks the thread after it ([`Node`]'s drop does).
/// Returns whether the thread is to end.
pub(crate) fn rest(time: Duration, stop: &AtomicBool) -> bool {
    let from = Instant::now();
    while !stop.load(Ordering::Acquire) {
        let left = time.saturating_sub(from.elapsed());
        if left.is_zero() {
            return false;
        }
        std::thread::park_timeout(left);
    }
    true
}
/// How often each agent's workspace is checked for uncommitted changes.
const GIT_POLL: Duration = Duration::from_secs(5);
/// In the event buffer's folder: the producer (node id) whose events the log holds.
const PRODUCER_FILE: &str = "producer";
/// ADR-0212: beside the event log, whose it is ([`EventSink::belong_to`]): the fingerprint of the hub's CA on the first line, then the
/// id of each card of this machine's own board that was finished before the log began, one on a line.
pub(crate) const HUB_FILE: &str = "hub-ca";
/// Default size cap of the on-disk event buffer.
pub const EVENT_BUFFER_BYTES: u64 = 64 * 1024 * 1024;

/// How an announcement begins (ADR-0055).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Announce {
    /// With `NodeOnline`: the hub will never see this process's start, so everything it knew of the node before is reset and only
    /// what runs now is said again (ADR-0054 section 3).
    Restart,
    /// Without `NodeOnline`: every agent of this process is stated once, running or ended, with the approvals that wait and those
    /// resolved recently (ADR-0055 section 2).
    Present,
}

/// What a node says about itself again when the hub's record of it cannot be continued (see [`EventSink::announce`] and
/// [`EventSink::resync`]). The announcer records `NodeOnline` too, for [`Announce::Restart`] only.
type Announcer = Box<dyn Fn(&EventSink, Announce) + Send>;

/// The node's announcer (see [`EventSink::announce`]): who it is (only when the hub lost this process's start), its checkouts, and
/// its present. The supervisor's and the ledger's locks are each taken alone, to copy what they hold, and released before anything
/// is recorded. The waiting approvals are not copied: they are recorded under the approval queue's lock
/// ([`NodeApprovals::announce_waiting`](crate::approvals::NodeApprovals::announce_waiting)), so a request decided while the
/// announcement runs is never stated again after its `ApprovalResolved` (#1150, review of #1216, N3). `before_record` runs once the
/// copies are taken and before the first record (a test's pause; nothing in the node).
fn node_announcer(
    node: String,
    sup: Arc<Mutex<Supervisor>>,
    approvals: Arc<crate::approvals::NodeApprovals>,
    ledger: Arc<crate::ledger::Ledger>,
    known_checkouts: Vec<(String, PathBuf)>,
    mesh: Option<std::sync::Weak<crate::mesh_server::MeshServer>>,
    before_record: Box<dyn Fn() + Send>,
) -> Announcer {
    Box::new(move |ev, how| {
        let views = sup.lock().unwrap_or_else(|e| e.into_inner()).list();
        // ADR-0060: the agents still offered to resume, said again after the others.
        let interrupted: Vec<(crate::ledger::Entry, bool)> = {
            let found = ledger.interrupted();
            let s = sup.lock().unwrap_or_else(|e| e.into_inner());
            found
                .into_iter()
                .map(|e| {
                    let resumable = s.offers_resume(&e);
                    (e, resumable)
                })
                .collect()
        };
        before_record();
        if how == Announce::Restart {
            ev.node_online_with_runs(&node, views.iter());
        }
        for (id, root) in &known_checkouts {
            ev.checkout_discovered(&node, id, root);
        }
        ev.announce_present(&views, &[], how);
        // ADR-0147 Amendment A: the `NodeOnline` and the `AgentStarted`s above cleared the hub's counts of these agents: each count that
        // is not 0 is said again right after them (only to a hub that agreed on them).
        if let Some(mesh) = mesh.as_ref().and_then(std::sync::Weak::upgrade) {
            restate_unread(ev, &mesh, &views);
            restate_reach(ev, &mesh, &views);
            mesh.restate_jobs(ev);
        }
        approvals.announce_waiting(|p| ev.approval_requested(p));
        for (e, resumable) in &interrupted {
            ev.agent_interrupted(e, *resumable);
        }
        if let Some(mesh) = mesh.as_ref().and_then(std::sync::Weak::upgrade) {
            mesh.record_local_board_events(true, |events| ev.record_local_board_bodies(events));
        }
    })
}

/// How many resolved approvals a [`Announce::Present`] announcement says again (ADR-0055).
pub const RESOLVED_KEPT: usize = 256;

/// Facts the node reported that its supervisor does not keep, remembered from the events themselves so a resync announcement
/// (ADR-0054, ADR-0055) can say them again: the folders it registered, which agent works in which, each agent's session, terminal
/// and last exit code, and the last [`RESOLVED_KEPT`] resolved approvals.
#[derive(Default, Clone)]
struct Reported {
    workspaces: std::collections::BTreeMap<String, v1::WorkspaceRegistered>,
    bound: std::collections::BTreeMap<String, String>,
    sessions: std::collections::BTreeMap<String, String>,
    exits: std::collections::BTreeMap<String, i32>,
    terminals: std::collections::BTreeSet<String>,
    resolved: std::collections::VecDeque<v1::ApprovalResolved>,
    /// ADR-0210: each pause as it was said last, and the last [`PAUSES_ENDED_KEPT`] that ended: a hub that lost the end of one would
    /// show it for ever.
    pauses: Vec<v1::AgentsPauseChanged>,
}

const PAUSES_ENDED_KEPT: usize = 8;

/// Whether this is the last word about a pause.
fn pause_ended(p: &v1::AgentsPauseChanged) -> bool {
    use v1::AgentsPausePhase as Phase;
    matches!(
        p.phase(),
        Phase::Cancelled | Phase::Unanswered | Phase::Done
    )
}

impl Reported {
    fn keeps(body: &Body) -> bool {
        matches!(
            body,
            Body::WorkspaceRegistered(_)
                | Body::WorkspaceStatusChanged(_)
                | Body::WorktreeRemoved(_)
                | Body::AgentStarted(_)
                | Body::AgentWorkspaceBound(_)
                | Body::AgentSessionReported(_)
                | Body::AgentExited(_)
                | Body::TerminalOpened(_)
                | Body::ApprovalResolved(_)
                | Body::AgentsPauseChanged(_)
        )
    }

    fn note(&mut self, body: &Body) {
        match body {
            Body::WorkspaceRegistered(w) => {
                self.workspaces.insert(w.workspace_id.clone(), w.clone());
            }
            Body::WorkspaceStatusChanged(c) => {
                if let Some(w) = self.workspaces.get_mut(&c.workspace_id) {
                    w.files_changed = c.files_changed;
                }
            }
            // A removal names the folder by its path; its workspace is registered as `directory:<path>` (spawn.rs, control.rs).
            Body::WorktreeRemoved(r) => {
                let id = format!("directory:{}", r.worktree_id);
                self.workspaces.remove(&id);
                self.workspaces.remove(&r.worktree_id);
                self.bound.retain(|_, v| v != &id && v != &r.worktree_id);
            }
            Body::AgentStarted(a) => {
                self.sessions.remove(&a.agent_id);
                self.exits.remove(&a.agent_id);
                self.terminals.remove(&a.agent_id);
            }
            Body::AgentWorkspaceBound(b) => {
                self.bound
                    .insert(b.agent_id.clone(), b.workspace_id.clone());
            }
            Body::AgentSessionReported(r) => {
                self.sessions
                    .insert(r.agent_id.clone(), r.session_id.clone());
            }
            Body::AgentExited(x) => {
                self.exits.insert(x.agent_id.clone(), x.exit_code);
            }
            Body::TerminalOpened(t) if !t.agent_id.is_empty() => {
                self.terminals.insert(t.agent_id.clone());
            }
            Body::AgentsPauseChanged(p) => {
                self.pauses.retain(|k| k.pause_id != p.pause_id);
                self.pauses.push(p.clone());
                let mut ended = self.pauses.iter().filter(|k| pause_ended(k)).count();
                self.pauses.retain(|k| {
                    let drop = pause_ended(k) && ended > PAUSES_ENDED_KEPT;
                    ended -= usize::from(drop);
                    !drop
                });
            }
            // Said again by an announcement, it is already here: the ring keeps its order and never holds one twice.
            Body::ApprovalResolved(r)
                if !self.resolved.iter().any(|k| k.approval_id == r.approval_id) =>
            {
                if self.resolved.len() == RESOLVED_KEPT {
                    self.resolved.pop_front();
                }
                self.resolved.push_back(r.clone());
            }
            _ => {}
        }
    }
}

/// ADR-0119 decision 10: a helper's parent on another machine (the hub-written origin and that machine's agent), and the standing grant
/// it started under (empty when it was asked).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteParent {
    pub node: String,
    pub agent: String,
    pub grant_id: String,
}

/// Writes protocol events to the durable buffer.
pub struct EventSink {
    producer: String,
    log: Mutex<EventLog>,
    /// The hub's last acknowledgement could not be written ([`EventSink::ack`]).
    ack_unkept: AtomicBool,
    /// Held while an acknowledgement is written, before `log` and never while waiting for it: one writer at a time (t-13496).
    acking: Mutex<()>,
    /// How far `log` is, without its lock.
    marks: Arc<crate::event_buffer::Marks>,
    /// Says again what the hub must know about this node, see [`EventSink::announce`].
    announcer: Mutex<Option<Announcer>>,
    /// See [`Reported`]. Taken under `log` (t-17991: noted in the same step as the write), never the other way round.
    reported: Mutex<Reported>,
    /// The `seq` of the last `NodeOnline` recorded, 0 for none (ADR-0055: a resync says `NodeOnline` only when the hub lost it).
    last_online: AtomicU64,
    /// ADR-0039 Amendment D: this process's run, 128 random bits as 32 lowercase hexadecimal characters, made once when the sink
    /// opens (the node opens one per process) and sent in every `NodeOnline` it records, resync announcements included. Empty when
    /// the system gave no random bits: the hub then takes the run as unknown and keeps its fences.
    process_run_id: String,
    /// See [`EventSink::set_aside`].
    set_aside: Option<SetAside>,
    /// ADR-0212: whose log this is. Taken before every other lock of the sink.
    hub: Mutex<LogHub>,
    /// Optional supervision loop wake signal (t-16620 step 2).
    wake: std::sync::OnceLock<Arc<crate::wake::SuperviseWake>>,
    /// ADR-0212: the ids of the finished cards of the boards kept on this machine. Set once.
    finished_cards: std::sync::OnceLock<FinishedCards>,
    /// ADR-0212: the agents of this process that had ended before the log began: not said by a later announcement either. `None`: the
    /// log is new, and its first announcement notes them.
    ended_before: Mutex<Option<std::collections::BTreeSet<String>>>,
    /// ADR-0212: one more each time a new log began while this process ran: an acknowledgement of the log before is not this one's.
    life: AtomicU64,
    /// ADR-0060: learns from every event recorded (see [`crate::ledger::Ledger::observe`]). Never held with another lock.
    ledger: std::sync::OnceLock<Arc<crate::ledger::Ledger>>,
    /// ADR-0122: the shared items each agent was given at its launch (`AgentStarted.shared_items`). Set once.
    shared: std::sync::OnceLock<Arc<crate::shared_items::SharedItems>>,
    /// ADR-0156 slice 1: whether the connected hub agreed on `usage.quota_routes.v1`; set only while `quota.share_to_projects` is on.
    quota_routes: std::sync::OnceLock<Arc<crate::quota_routes::HubAgreement>>,
    /// ADR-0173 (t-5974): whether the connected hub agreed on `workspace.held_notice.v1`; set only while `workspace.held_notice` is on.
    held_notice: std::sync::OnceLock<Arc<crate::quota_routes::HubAgreement>>,
    /// ADR-0146 (t-6185): whether the connected hub agreed on `github.action-receipts.v1`; set once by the daemon.
    github_receipts: std::sync::OnceLock<Arc<crate::quota_routes::HubAgreement>>,
    /// ADR-0118 step 4: the folder of the agents' hooks files, each removed when its agent ends.
    hooks_dir: std::sync::OnceLock<PathBuf>,
    pub(crate) attachments: std::sync::OnceLock<crate::attachments::Store>,
    /// Usage reports gathered before they are logged ([`crate::usage_merge`]). Never held with `log`.
    usage: Mutex<crate::usage_merge::UsageMerge>,
    /// ADR-0190 Amendment A: the provider, model and effort host-mode runs said, and what of them waits for its gap
    /// ([`crate::host_values`]). Never held with `log`.
    host_values: Mutex<crate::host_values::RunValues>,
    /// #1147 (audit of #1157): the node's secret values, replaced in the agent's own words an event carries (see `redact_body`).
    secrets: std::sync::OnceLock<Arc<crate::transcript::Store>>,
    /// F2041: the devices this node last said it trusts, said again by every announcement. Held while that is recorded, so an
    /// announcement never records an older set after a newer one; `log` is taken under it, never the other way round.
    trusted: Mutex<Option<v1::NodeTrustedDevices>>,
    /// ADR-0041 Amendment C (t-3922): how this node last said it gates typing, said again by every announcement. Held while that is
    /// recorded, as `trusted`.
    typing: Mutex<Option<v1::NodeTyping>>,
    /// t-13685: whether this machine could take the hub over, as it was said last, kept and said again as `typing`.
    standby_ready: Mutex<Option<v1::StandbyReadyChanged>>,
    /// ADR-0019 Amendment A (t-645): the update channel this node follows when it takes updates from its hub (`NodeOnline.update_channel`),
    /// empty otherwise.
    update_channel: Mutex<String>,
    /// ADR-0019 Amendment A decision 4 (t-645 step 4): `NodeOnline.update_auto` and `update_auto_off`.
    update_auto: Mutex<(String, String)>,
    /// ADR-0157 Amendment A: `NodeOnline.missing_projects`, the project folders this node could not open at its start.
    missing_projects: Mutex<Vec<String>>,
    /// ADR-0151 Amendment A (t-6046): where `NodeOnline.root_step_build` and `root_step_command` are read, each time it is said.
    root_step: Mutex<Option<crate::root_step::Source>>,
    /// GitHub summaries for reannouncements. The event log is only ever taken under this lock.
    github: Mutex<std::collections::BTreeMap<String, v1::GitHubStateReported>>,
    github_thread: std::sync::OnceLock<std::thread::Thread>,
    github_pending: Mutex<crate::github::Refreshes>,
    /// ADR-0172: a `gh` binding was connected or disconnected here; the poller reads `github.toml`'s gh list again.
    github_reload: std::sync::atomic::AtomicBool,
    /// ADR-0147 Amendment A: the last hub link agreed on `mesh.unread.v1` (both sides offered it), so the node records its agents'
    /// unread counts ([`EventSink::unread_link`]). Set at each welcome; kept while the link is down, since what is recorded meanwhile
    /// is buffered for the same hub, and a count that drops while offline must still reach it.
    unread_link: AtomicBool,
    /// ADR-0147 Amendment B: the last hub link agreed on `mesh.unread_keys.v1` too, so the counts carry their keys
    /// ([`EventSink::unread_keys_link`]). Set and kept as [`Self::unread_link`] is.
    unread_keys_link: AtomicBool,
    /// ADR-0175 decision 6 (t-6332 node step): the last hub link agreed on `mesh.reach.v1`, so the node records how mail reaches its
    /// agents ([`EventSink::reach_link`]). Set and kept as [`Self::unread_link`] is.
    reach_link: AtomicBool,
    /// ADR-0197 (t-11275): the last hub link agreed on `agent.resources.v1`, so the node reads and records what its agents use
    /// ([`EventSink::resources_link`]). Set and kept as [`Self::unread_link`] is.
    resources_link: AtomicBool,
    /// t-11594: the last hub link agreed on `browser.seen.kept.v1`, so the hub keeps each agent's browsers. Set and kept as
    /// [`Self::unread_link`] is.
    browsers_kept_link: AtomicBool,
    /// t-11594: the hub may hold none of the browsers said so far (the link just agreed, or an agent's start or an announcement cleared
    /// them), so the next round says each again ([`EventSink::browsers_renew`]).
    browsers_again: AtomicBool,
    /// t-12005: and on `job.resources.v1`, for what its running jobs use.
    job_resources_link: AtomicBool,
    /// t-10646: the agents whose `AgentStarted` was logged since the last look at the unread counts and reach
    /// ([`EventSink::take_started`]). A launch logs its start on the control thread, after the run is in the supervisor's list, so a
    /// look in between can tell the hub a value before that start, which drops it (the agent is unknown or stopped there) and then
    /// clears it; the feeds tell these agents' values again after it. Never held with `log`.
    started: Mutex<std::collections::BTreeSet<AgentId>>,
    /// ADR-0161: the agents' activity lines the hub link sends (`None` until the node sets its chat board).
    activity: std::sync::OnceLock<Arc<crate::activity::Activity>>,
    /// ADR-0166 step 3: the running updaters' output lines the hub link sends where it agreed `agent.self_update.v1`.
    self_update_lines: crate::self_updates::OutputQueue,
    /// ADR-0171 (t-5890 step 2b): the last hub link agreed on `git.clone.v1`, so the clones' progress lines are kept for it.
    clone_link: AtomicBool,
    /// ADR-0171: the clones' progress lines waiting for the hub link (memory only, at most [`CLONE_LINES`]; `seq` shows a drop).
    clone_lines: Mutex<std::collections::VecDeque<v1::RepoCloneProgress>>,
    /// Whether [`Self::clone_lines`] holds any, so the link's loop looks without taking the lock.
    clone_waiting: AtomicBool,
    /// ADR-0200 layer 1 (D1): the hub link as the uplink loop last said it ([`HubLinkState`], as its `u8`). Set only by that loop;
    /// read when an agent's permission prompt asks, never on the terminal's path.
    hub_link: std::sync::atomic::AtomicU8,
}

/// ADR-0212: which hub the event log belongs to, by its CA's fingerprint ([`EventSink::belong_to`]).
struct LogHub {
    /// [`HUB_FILE`] in the log's folder.
    file: PathBuf,
    /// The fingerprint, from [`HUB_FILE`] or decided here.
    known: Option<String>,
    /// The cards and flows ([`crate::mesh_server::flow_id`]) that were finished before the log began. The hub does not have them, and an
    /// announcement does not say them, until one is opened, or in force, again.
    cards: std::collections::BTreeSet<String>,
    /// What [`HUB_FILE`] does not hold yet.
    owed: Owed,
    /// [`HUB_FILE`] could not be read when the log was opened: what this start said so far may name cards it must not.
    unread: bool,
}

type FinishedCards = Box<dyn Fn() -> Vec<String> + Send + Sync>;

/// ADR-0212: whether the event log in the data folder `data` is another hub's than the one whose CA is `ca_pem`, so the node will set it
/// aside before it dials that one: its folder. For `agora join` and `agora node enroll`, which ask before they save the new link.
pub fn record_of_another_hub(data: &Path, ca_pem: &str) -> Option<PathBuf> {
    let dir = data.join("events");
    let file = dir.join(HUB_FILE);
    let ca = crate::hub_record::fingerprints(ca_pem).into_iter().next()?;
    // Only a look: a damaged file is renamed by the node before its dial, never by this question.
    let another = match agora_platform::read_small_regular_file_no_follow(&file, HUB_FILE_MAX) {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            text.lines().next().unwrap_or_default().trim() != ca
        }
        Err(_) => damaged(&file),
    };
    another.then_some(dir)
}

/// The largest [`HUB_FILE`] read: at most 4,096 cards a board, each id a few bytes.
const HUB_FILE_MAX: u64 = 4 * 1024 * 1024;

/// Whether the [`HUB_FILE`] `file` is something this node never writes, whatever its rights.
fn damaged(file: &Path) -> bool {
    std::fs::symlink_metadata(file).is_ok_and(|m| !m.is_file() || m.len() > HUB_FILE_MAX)
}

impl LogHub {
    fn open(dir: &Path) -> Self {
        let mut hub = Self {
            file: dir.join(HUB_FILE),
            known: None,
            cards: Default::default(),
            owed: Owed::Nothing,
            unread: false,
        };
        hub.unread = hub.read().is_err();
        hub
    }

    /// Takes what [`HUB_FILE`] holds; none: `known` stays `None`.
    fn read(&mut self) -> io::Result<()> {
        let read = agora_platform::read_small_regular_file_no_follow(&self.file, HUB_FILE_MAX);
        let bytes = match crate::if_there::none_if_missing(read) {
            Ok(None) => return Ok(()),
            Ok(Some(bytes)) => bytes,
            // Damaged for good (a folder, a link, far too long): waiting would keep the machine off its hub for ever. It is kept under
            // another name and names no hub, so a new log begins. Any other error (rights, the disk) may pass: the caller waits.
            Err(e) if damaged(&self.file) => {
                let secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let to = self
                    .file
                    .with_file_name(format!("{HUB_FILE}.damaged-{secs}"));
                std::fs::rename(&self.file, &to)?;
                crate::log_line!(
                    "events: whose log this is cannot be told ({e}); that file is kept as {}",
                    to.display()
                );
                Vec::new()
            }
            Err(e) => return Err(e),
        };
        let text = String::from_utf8_lossy(&bytes);
        let mut lines = text.lines().map(str::trim);
        self.known = Some(lines.next().unwrap_or_default().to_string());
        self.cards = lines.filter(|l| !l.is_empty()).map(String::from).collect();
        Ok(())
    }

    fn write(&self) -> io::Result<()> {
        let mut text = self.known.clone().unwrap_or_default();
        for card in &self.cards {
            text.push('\n');
            text.push_str(card);
        }
        agora_platform::write_private(&self.file, text.as_bytes())
    }
}

/// ADR-0212: whether [`HUB_FILE`] holds what [`LogHub::known`] says.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Owed {
    Nothing,
    /// To be written when there is room; the hub may be dialled meanwhile (the log was this hub's before, too).
    Later,
    /// The file still names another hub than this new log's: nothing is dialled before it is written.
    First,
}

/// ADR-0200 layer 1 (D1): the node's hub link, as the uplink loop says it. A permission prompt is brought to the window only while it
/// is up; otherwise nobody could answer, and the tool's own dialog decides at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HubLinkState {
    /// The node has no hub link (none set up, or its loop has not started).
    None,
    /// The link is set up and is not taken by the hub just now (dialling, refused, or ended).
    Down,
    /// The hub took the link.
    Up,
}

impl HubLinkState {
    fn of(v: u8) -> Self {
        match v {
            1 => Self::Down,
            2 => Self::Up,
            _ => Self::None,
        }
    }

    fn byte(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Down => 1,
            Self::Up => 2,
        }
    }
}

/// ADR-0171: most clone progress lines kept for the hub link.
pub const CLONE_LINES: usize = 64;

impl Drop for EventSink {
    /// When the sink is dropped in-process, the usage still being gathered is logged. A node that stops cleanly logs it before
    /// (`Node::drop`, which `agora node` runs on `SIGTERM`, ADR-0104 O2); one ended outright (a crash, `SIGKILL`, `TerminateProcess`)
    /// does not unwind, so up to [`crate::usage_merge::WINDOW_MS`] of each agent's usage is lost then (#522 review).
    fn drop(&mut self) {
        self.flush_all_usage();
    }
}

/// An event log found at start whose unacknowledged events name another producer (for example `local`, from runs before the node
/// was enrolled). It was renamed, never deleted, and is not sent to the hub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetAside {
    /// The producer its events name.
    pub old_id: String,
    /// Where the old log is now.
    pub path: PathBuf,
}

/// ADR-0058: an adapter's currency as an upper-case three-letter code, or `None` for anything else.
fn currency_code(c: &str) -> Option<String> {
    (c.len() == 3 && c.bytes().all(|b| b.is_ascii_alphabetic())).then(|| c.to_ascii_uppercase())
}

/// ADR-0069: this node's executable, only when the folder it is in is not on its PATH (so a client can say to run `agora` from there);
/// empty otherwise, or when it cannot be told.
fn binary_off_path() -> String {
    agora_platform::own_program()
        .ok()
        .and_then(|exe| {
            off_path(
                &exe,
                std::env::var_os("PATH").as_deref(),
                std::env::current_dir().ok().as_deref(),
            )
        })
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `exe` when its folder is none of the folders in `path_var`, compared as the file system resolves them (links, `.`, case on
/// Windows); `None` when it is on PATH or has no folder. An empty entry is the current folder `cwd`, as a shell reads it
/// (`PATH=:/usr/bin`).
fn off_path(exe: &Path, path_var: Option<&std::ffi::OsStr>, cwd: Option<&Path>) -> Option<PathBuf> {
    let dir = exe.parent()?;
    let resolve =
        |p: &Path| agora_platform::canonicalize_plain(p).unwrap_or_else(|_| p.to_path_buf());
    let dir = resolve(dir);
    let on_path = path_var.is_some_and(|v| {
        std::env::split_paths(v).any(|d| {
            let d = if d.as_os_str().is_empty() {
                match cwd {
                    Some(c) => c.to_path_buf(),
                    None => return false,
                }
            } else {
                d
            };
            resolve(&d) == dir
        })
    });
    (!on_path).then(|| exe.to_path_buf())
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Stable id of a checkout on this node: a hash of its path (the same path always gives the same id).
pub fn checkout_id(root: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in root.to_string_lossy().bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("co-{h:016x}")
}

/// The kind of a chat agent's item in the fixed words other agents see (`agora_mesh::awareness`); `None` for an item that says
/// nothing about what it is doing (a notice).
fn activity_word(item: &agora_adapters::host::ChatItem) -> Option<&'static str> {
    use agora_adapters::host::ChatItem;
    match item {
        ChatItem::Text(_) => Some("writing a reply"),
        ChatItem::ToolCall { tool, .. } => Some(agora_mesh::awareness::tool_word(tool)),
        ChatItem::Plan(_) => Some("planning"),
        ChatItem::Diff { .. } => Some("editing files"),
        ChatItem::Notice { .. } => None,
        // ADR-0090: thinking is never routed to the mesh, not even as a word; a tool call with an id says what kind of tool it is.
        ChatItem::Thought(_) => None,
        ChatItem::Tool(t) => t.tool.as_deref().map(agora_mesh::awareness::tool_word),
        ChatItem::PlanSteps(_) => Some("planning"),
    }
}

/// ADR-0090: a config option as the protocol carries it. The category word is the agent's: one this build does not know is
/// `UNSPECIFIED` (a name starting with `_` is the agent's own, `CUSTOM`).
fn config_option(o: &agora_adapters::host::ConfigOption) -> v1::SessionConfigOption {
    use v1::SessionConfigCategory as C;
    v1::SessionConfigOption {
        id: o.id.clone(),
        name: o.name.clone(),
        description: o.description.clone(),
        category: match o.category.as_str() {
            "mode" => C::Mode,
            "model" => C::Model,
            "model_config" => C::ModelConfig,
            "thought_level" => C::ThoughtLevel,
            c if c.starts_with('_') => C::Custom,
            _ => C::Unspecified,
        } as i32,
        r#type: if o.boolean {
            v1::SessionConfigType::Boolean
        } else {
            v1::SessionConfigType::Select
        } as i32,
        current: o.current.clone(),
        choices: o
            .choices
            .iter()
            .map(|c| v1::SessionOption {
                id: c.id.clone(),
                name: c.name.clone(),
                description: c.description.clone(),
                skips_permissions: c.skips_permissions,
            })
            .collect(),
        skips_permissions: o.skips_permissions,
    }
}

/// How a process's end is reported (`AgentExited.exit_code`): its exit code, or on Unix the signal that ended it as a negative number;
/// -1 when neither is known.
fn exit_code(status: &agora_platform::ExitStatus) -> i32 {
    status
        .code
        .or_else(|| status.signal.map(|s| -s))
        .unwrap_or(-1)
}

/// ADR-0060 Amendment C: the agent's kind can continue a session of its own, as the supervisor said in `views`.
fn kind_resumes(views: &[AgentView], agent: &AgentId) -> bool {
    views.iter().any(|v| v.id == *agent && v.resumable_kind)
}

/// A chat agent (an adapter's or an ACP agent's, ADR-0038), not one in a terminal. By its level: `AgentView::terminal` says only whether
/// a terminal is open now, which is false for a terminal agent that just ended too.
fn is_chat(views: &[AgentView], agent: &AgentId) -> bool {
    views.iter().any(|v| {
        v.id == *agent
            && matches!(
                v.level,
                agora_core::IntegrationLevel::L2Acp | agora_core::IntegrationLevel::L3Adapter
            )
    })
}

/// #902 (RM-13): a chat agent whose adapter ended on its own: its conversation says that the node starts it again (`adapter.restarting`,
/// `attempt`), or that it gave up on it (`adapter.gave_up`, with `restarts`, and `exit_code` only when the node knows how the last
/// process ended). Nothing for a terminal agent (its screen says it) or for any other event.
fn restart_notice(
    chat: &crate::chat::ChatBoard,
    e: &SupervisorEvent,
    views: &[AgentView],
    now: u64,
) {
    match e {
        SupervisorEvent::Restarting { agent, attempt, .. } if is_chat(views, agent) => {
            chat.restart_notice(
                agent,
                "adapter.restarting",
                &[("attempt", attempt.to_string())],
                now,
            );
        }
        SupervisorEvent::GaveUp { agent, exit_code } if is_chat(views, agent) => {
            let restarts = views
                .iter()
                .find(|v| v.id == *agent)
                .map_or(0, |v| v.restarts);
            let mut params = vec![("restarts", restarts.to_string())];
            params.extend(exit_code.map(|c| ("exit_code", c.to_string())));
            chat.restart_notice(agent, "adapter.gave_up", &params, now);
        }
        _ => {}
    }
}

fn state_word(s: AgentState) -> &'static str {
    match s {
        AgentState::Working => "working",
        AgentState::Blocked => "blocked",
        AgentState::Idle => "idle",
        AgentState::Done => "done",
        AgentState::Unknown => "unknown",
    }
}

fn proto_state(s: AgentState) -> v1::AgentState {
    match s {
        AgentState::Working => v1::AgentState::Working,
        AgentState::Blocked => v1::AgentState::Blocked,
        AgentState::Idle => v1::AgentState::Idle,
        AgentState::Done => v1::AgentState::Done,
        AgentState::Unknown => v1::AgentState::Unspecified,
    }
}

/// ADR-0123: `(id, value)` launch settings as `AgentStarted` carries them.
fn settings_of(settings: &[(String, String)]) -> Vec<v1::LaunchSetting> {
    settings
        .iter()
        .map(|(id, value)| v1::LaunchSetting {
            id: id.clone(),
            value: value.clone(),
        })
        .collect()
}

/// ADR-0122 decision 7: `(name, item hash)` shared items as `AgentStarted` carries them.
fn shared_refs(items: &[(String, String)]) -> Vec<v1::SharedItemRef> {
    items
        .iter()
        .map(|(name, item_hash)| v1::SharedItemRef {
            name: name.clone(),
            item_hash: item_hash.clone(),
            not_given_code: String::new(),
        })
        .collect()
}

/// ADR-0122 Amendment B decision 7: `(name, item hash, why)` items a start was not given, as `AgentStarted` carries them.
fn not_given_refs(items: &[(String, String, String)]) -> Vec<v1::SharedItemRef> {
    items
        .iter()
        .map(|(name, item_hash, why)| v1::SharedItemRef {
            name: name.clone(),
            item_hash: item_hash.clone(),
            not_given_code: why.clone(),
        })
        .collect()
}

/// What the ledger kept of a run's start, as `AgentStarted.shared_items` says it: what it was given, then what it was not given and
/// why, an item never both (as [`crate::shared_items::SharedItems::started_with`] says a launch's).
fn ledger_started_with(e: &crate::ledger::Entry) -> Vec<v1::SharedItemRef> {
    let mut items = shared_refs(&e.shared_items);
    let extra: Vec<_> = not_given_refs(&e.shared_not_given)
        .into_iter()
        .filter(|n| !items.iter().any(|i| i.name == n.name))
        .collect();
    items.extend(extra);
    items
}

/// Where a node keeps things and what it serves.
#[derive(Debug, Clone)]
pub struct NodeConfig {
    pub node_id: String,
    pub socket: PathBuf,
    /// Event buffer and other node state.
    pub data_dir: PathBuf,
    /// Parent directory of agent worktrees.
    pub worktree_root: PathBuf,
    /// Directory of `*.toml` agent manifests.
    pub manifests_dir: PathBuf,
    /// Git checkouts to register as projects.
    pub projects: Vec<PathBuf>,
    pub limits: NodeLimits,
    /// ADR-0062 item 4: at start, bring back every interrupted agent that can continue its own session, whatever its kind and folder
    /// (`agora node run --resume auto`, which `agora` passes unless the owner said no). The policy file's `resume = auto` with its
    /// kinds and folders works as before.
    pub resume_all: bool,
}

/// The node's home, when it has one of its own: the folder holding its data beside its worktrees or its control socket, as `agora node`
/// lays it out (also with `--worktrees` elsewhere). Only a folder that is the node's own: never the user's home or a folder above it
/// (`--data ~/x --socket ~/y` would close all of `~` and drop every owner write entry), never a root, never one holding a project the
/// node serves. ADR-0134 Amendment A keeps agent accounts' folders there (`<home>/accounts`).
pub fn node_home(cfg: &NodeConfig) -> Option<PathBuf> {
    let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let (data, worktrees, socket) = (
        abs(&cfg.data_dir),
        abs(&cfg.worktree_root),
        abs(&cfg.socket),
    );
    let user_home = crate::usage_files::home_dir().map(|h| abs(&h));
    data.parent()
        .filter(|h| {
            (Some(*h) == worktrees.parent() || Some(*h) == socket.parent())
                && h.parent().is_some()
                && !user_home.as_ref().is_some_and(|u| u.starts_with(h))
                && !cfg.projects.iter().any(|p| abs(p).starts_with(h))
        })
        .map(Path::to_path_buf)
}

/// What no confined agent may read, write or connect to, whatever its profile opens (#475, and the security reviews of #477).
/// When the node has a home of its own (data beside its worktrees or beside its control socket, as `agora node` lays it out, also
/// with `--worktrees` elsewhere) that is the **whole home**: data (trusted devices, policy, ledger), identity, hub, logs, locks,
/// manifests, adapters, publishers, the registry's keys, the control socket and the agents' mesh sockets, and anything added there
/// later. The profile opens the agent's own worktree and mesh socket again (an allow-list, not a list of what to close that has to
/// grow). Otherwise what is known to be the node's: its data, its control socket and the mesh sockets' folder, and its manifests.
/// Relative paths are made absolute first (a relative home would otherwise resolve to nothing and close nothing).
pub fn node_private_paths(cfg: &NodeConfig) -> Vec<PathBuf> {
    let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let (data, socket, manifests) = (
        abs(&cfg.data_dir),
        abs(&cfg.socket),
        abs(&cfg.manifests_dir),
    );
    if let Some(h) = node_home(cfg).as_deref() {
        let mut out = vec![h.to_path_buf()];
        for p in [
            Some(socket.clone()),
            socket.parent().map(|d| d.join("m")),
            Some(manifests.clone()),
        ]
        .into_iter()
        .flatten()
        {
            if !p.starts_with(h) {
                out.push(p);
            }
        }
        return out;
    }
    let mut out = vec![data, socket.clone(), manifests];
    if let Some(dir) = socket.parent() {
        out.push(dir.join("m"));
    }
    out
}

/// ADR-0062 item 4: the most agents a node brings back by itself at a time; the others wait for the next round.
pub const AUTO_RESUME_MAX: usize = 8;
/// ADR-0062 item 4: the most agents a node brings back by itself at one start; any more stay offered (Resume in the window).
pub const AUTO_RESUME_TOTAL: usize = 16;
/// ADR-0062 item 4: an agent the node brought back by itself less than this long ago is not brought back by itself again (a crash
/// loop restarts the node at most 5 times in 10 minutes).
pub const AUTO_RESUME_COOLDOWN_MS: u64 = 10 * 60 * 1000;
/// ADR-0062 item 4: the time between two rounds of agents brought back by themselves.
pub const AUTO_RESUME_GAP: Duration = Duration::from_secs(5);
/// How long the resume worker waits for the first of those rounds before letting the next go on. The control socket is already serving.
const FIRST_ROUND_WAIT: Duration = Duration::from_secs(10);
/// How long a later round is waited for before the next one goes ahead of it.
const LATER_ROUND_WAIT: Duration = Duration::from_secs(30);
/// How long a stop waits for a resume under way: one that starts an agent ends well within it, one that hangs in its folder never does.
/// Only a node dropped in-process waits at all ([`Node::stop_keeping_agents`]).
const STOP_ROUND_WAIT: Duration = Duration::from_secs(5);
/// t-6322 (ADR-0167 Amendment B): how often the resume for mail looks at what came for dormant agents.
const MAIL_RESUME_EVERY: Duration = Duration::from_secs(1);

/// ADR-0118 step 4: removes every `<agent>.json` in `dir` but those of `keep`, and every `<agent>.<16 hex>.json` (a confined Windows
/// run's, ADR-0050 Amendment D) but those of `keep` the same way. A file a grant still holds stays, and goes with a later removal.
fn sweep_hooks_files(dir: &Path, keep: &[&str]) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let agent = stem
            .rsplit_once('.')
            .filter(|(_, hex)| hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .map_or(stem, |(agent, _)| agent);
        if path.extension().is_some_and(|x| x == "json") && !keep.contains(&agent) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// t-14134: removes the folders in `sessions` (an agent's own mesh settings, `<name>.<agent>` or `resume-<agent>`) of agents this node
/// no longer knows. One it still knows may be resumed, so it keeps its folder. A folder that does not say whose it is stays (older
/// starts named it without the agent).
fn sweep_session_folders(sessions: &Path, known: impl Fn(&str) -> bool) {
    for e in std::fs::read_dir(sessions).into_iter().flatten().flatten() {
        let name = e.file_name();
        let agent = name.to_str().and_then(|n| {
            n.strip_prefix("resume-")
                .or_else(|| n.rsplit_once('.').map(|(_, agent)| agent))
                .filter(|a| crate::agent_socket::is_agent_id(a))
        });
        // A link is not a folder here, and none inside is followed.
        if e.file_type().is_ok_and(|t| t.is_dir()) && agent.is_some_and(|a| !known(a)) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// t-6088 B: how long an agent's report waits for its start's put-back ([`HookReports::check_inside`]).
const STARTING_REPORT_WAIT: Duration = Duration::from_secs(2);

/// ADR-0118: the agents' own state reports, judged by the supervisor and told as its other state changes are.
struct HookReports {
    chat: Arc<crate::chat::ChatBoard>,
    data_dir: PathBuf,
    /// Shared with the node's loop, which audits a conversation moved in place (t-12337) in the same file.
    switch_audit: Arc<Mutex<()>>,
    supervisor: Arc<Mutex<Supervisor>>,
    events: Arc<EventSink>,
    /// ADR-0175 decision 1 (t-6330): the node's mesh, for the mail step of a hook's report.
    mesh: std::sync::Weak<crate::mesh_server::MeshServer>,
    /// ADR-0190 slice 6: the unknown host event words already audited, per agent and run (at most [`HOST_WORDS_MAX`]).
    host_words: Mutex<std::collections::HashSet<HostWord>>,
    /// t-13516: the reasons a run's reports were refused for, each logged once.
    refusals: Mutex<std::collections::HashSet<HostWord>>,
    /// ADR-0196 (B): the agents' open offers, shared with the hub's `OpenUrlTake`.
    open_urls: Arc<Mutex<crate::open_url::Offers>>,
    /// ADR-0200 layer 1: the node's approvals (whether any device is trusted) and the agents' open permission questions.
    approvals: Arc<crate::approvals::NodeApprovals>,
    asks: Arc<crate::hook_ask::HookAsks>,
    /// ADR-0190 Amendment C: the version 3 hosts' open approval cards and their held connections.
    host_asks: Arc<crate::host_ask::HostAsks>,
}

/// ADR-0190 slice 6: one unknown host event word already audited: the agent, its run and the word as the audit keeps it.
type HostWord = (AgentId, Option<[u8; 16]>, String);

/// ADR-0190 slice 6: the most unknown host event words kept as audited at once; past it the set starts again (a word may then be
/// audited once more, never more than once per run and word while it holds).
const HOST_WORDS_MAX: usize = 1024;

/// ADR-0190 slice 6 (agent-249's read, F1): the most unknown event words audited for one run. A report of one is admitted from any
/// process inside the agent (it carries no mail), so a child tool holding the token could otherwise write a line per new word, 20 a
/// second, and push the node's own notice lines out of the audit file; past this, a run's further unknown words are not written.
const HOST_WORDS_PER_RUN: usize = 8;

/// ADR-0190 slice 6: whether `word` (an agent, its run and the word as the audit keeps it) is to be audited now: not yet audited for
/// that run, and fewer than [`HOST_WORDS_PER_RUN`] audited for it so far. Kept in `seen` when it is.
fn admit_host_word(seen: &mut std::collections::HashSet<HostWord>, word: HostWord) -> bool {
    if seen.contains(&word) {
        return false;
    }
    let of_run = seen
        .iter()
        .filter(|(agent, run, _)| *agent == word.0 && *run == word.1)
        .count();
    if of_run >= HOST_WORDS_PER_RUN {
        return false;
    }
    if seen.len() >= HOST_WORDS_MAX {
        seen.clear();
    }
    seen.insert(word)
}

/// ADR-0175 decision 1 (t-6330): what the mail rule sees of `agent` when its hook reports ([`crate::hook_mail::Seen`]), with the
/// owner's consent of decision 4 (the machine's `mesh.wake_terminal`, not declined for the run, or the run enrolled in standby) and,
/// under `leader` for a run only the machine's line covers, only the project's leader's items. ADR-0167 Amendment D: a line added to a
/// turn that runs (`context`) counts every direct item under `leader` too, unless `mesh.peer_mail` is off; a stop and a stand never do,
/// so no peer keeps a turn going. A host's events (ADR-0190) stay with the leader's items. One look under the broker's lock; the
/// supervisor's is not held.
pub(crate) fn mail_seen(
    mesh: &crate::mesh_server::MeshServer,
    agent: &AgentId,
    facts: &crate::supervisor::HookMailFacts,
    ask: &crate::mesh_server::MailAsk<'_>,
    now: Instant,
) -> crate::hook_mail::Seen {
    use crate::mesh_notice::WakeTerminal;
    let notices = mesh.notices();
    let enrolled = notices.standby_enrolled(agent, facts.run);
    let wake = notices.wake_terminal();
    let covered =
        enrolled || (wake != WakeTerminal::Off && !notices.standby_declined(agent, facts.run));
    let peers = facts.role == crate::hook_mail::Role::Context && !facts.host && notices.peer_mail();
    let (direct, newest) = if !covered {
        (0, 0)
    } else if !enrolled && wake == WakeTerminal::Leader && !peers {
        // With no leader known here only a person's message to every agent that asked to wake is said (ADR-0192; the notice look logs
        // `no_leader` for the run).
        let (count, newest, _) = match mesh.leaders_of(std::slice::from_ref(agent)).pop().flatten()
        {
            Some(leader) => mesh.unread_from_leader(agent, &leader),
            None => mesh.unread_wake_broadcasts(agent),
        };
        (count, newest)
    } else {
        mesh.unread_of(std::slice::from_ref(agent))
            .pop()
            .and_then(|(_, unread)| unread)
            .map_or((0, 0), |u| (u.direct, u.direct_newest))
    };
    crate::hook_mail::Seen {
        role: facts.role,
        covered,
        direct,
        newest,
        stop_hook_active: ask.stop_hook_active,
        person_started: !facts.started_by_agent && !mesh.dispatches().runs_dispatched(agent),
        // No input since the node took the terminal up counts as quiet, as the typed wake's first look does.
        quiet: facts
            .last_input
            .is_none_or(|at| now.saturating_duration_since(at) >= notices.quiet()),
    }
}

impl HookReports {
    /// t-13516: logs the first refused report of a run for each reason: an agent goes on without its reports, and nothing else would say
    /// so. The reason word only. The supervisor logs `stale` itself.
    fn note_refused(&self, agent: &AgentId, reason: &'static str) {
        if reason == "stale" {
            return;
        }
        let run = self
            .supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .live_run_id(agent);
        let first = admit_host_word(
            &mut self.refusals.lock().unwrap_or_else(|e| e.into_inner()),
            (agent.clone(), run, reason.to_string()),
        );
        if first {
            // Operational log, not UI text: no token, no session.
            crate::log_line!(
                "report: {} refused: {reason} (the first of this run)",
                agent.as_str()
            );
        }
    }

    /// ADR-0190 slice 6: audits an event word a host reported and this node does not know, once per run and word, for `agora doctor`.
    /// Called only for a report the node took (its process and token).
    fn note_unknown_host_event(&self, agent: &AgentId, event: &str) {
        let run = self
            .supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .live_run_id(agent);
        let word = crate::mesh_notice::host_event_word(event);
        let admitted = admit_host_word(
            &mut self.host_words.lock().unwrap_or_else(|e| e.into_inner()),
            (agent.clone(), run, word),
        );
        if !admitted {
            return;
        }
        crate::mesh_notice::audit_host_event(
            &self.data_dir.join(crate::mesh_notice::AUDIT_FILE),
            now_ms(),
            agent,
            event,
        );
    }

    fn note_mismatch(&self, agent: &AgentId, run: Option<[u8; 16]>) {
        if let (Some(run), Some(ledger)) = (run, self.events.ledger.get()) {
            if ledger.note_session_mismatch(agent.as_str(), run) {
                self.chat
                    .restart_notice(agent, "agent.session_mismatch", &[], now_ms());
            }
        }
    }

    fn accept_report(
        &self,
        agent: &AgentId,
        report: &crate::supervisor::HookReport<'_>,
        now: Instant,
    ) -> Result<(), &'static str> {
        self.accept_report_of(agent, report, None, Default::default(), now)
    }

    /// [`Self::accept_report`] of a report that names its hook `event`, and with it the tool call it is about (ADR-0161 Amendment B).
    fn accept_report_of(
        &self,
        agent: &AgentId,
        report: &crate::supervisor::HookReport<'_>,
        event: Option<&str>,
        call: crate::tool_calls::Said<'_>,
        now: Instant,
    ) -> Result<(), &'static str> {
        let mut sup = self.supervisor.lock().unwrap_or_else(|e| e.into_inner());
        let events = match sup.report_hook(agent, report, now) {
            Ok(events) => {
                sup.note_tool_call(agent, event, call, now, now_ms());
                sup.note_wake_report(agent, event);
                events
            }
            Err("session") => {
                let run = sup.mismatched_run(agent, report.session, Some(report.seq));
                drop(sup);
                self.note_mismatch(agent, run);
                return Err("session");
            }
            Err(other) => return Err(other),
        };
        if !events.is_empty() {
            let views = sup.list();
            drop(sup);
            // ADR-0200 layer 1: a report that moves the agent on from waiting ends its open question (answered at the terminal).
            for (agent, end) in events.iter().filter_map(crate::hook_ask::ends_ask) {
                self.asks.close_agent(agent, end);
            }
            self.events.supervisor_events(&events, &views);
        }
        Ok(())
    }

    fn accept_session_start(
        &self,
        agent: &AgentId,
        peer: Option<u32>,
        report: &crate::supervisor::HookReport<'_>,
        start: crate::mesh_server::SessionStart<'_>,
        deadline: Instant,
    ) -> Result<(), &'static str> {
        let cwd = Path::new(start.cwd);
        let (previous, folder, source) = self
            .supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .session_switch_candidate(agent, report, peer, cwd)?;
        let session = report.session.ok_or("session")?;
        if session == previous {
            return self.accept_report(agent, report, Instant::now());
        }
        let belongs = if start.source == "clear" {
            // Claude has not written a transcript at SessionStart on /clear.
            crate::session_list::definitely_missing(&source.glob, session)
        } else {
            // A resumed transcript must already exist in this run's account and project.
            let mut index = source.source();
            index.reply = None;
            crate::session_list::list(&index, &folder, Some(session))
                .iter()
                .any(|listed| listed.id == session)
        };
        if !belongs || Instant::now() >= deadline {
            return Err("session");
        }
        self.audit_session_candidate(agent, start.source, &previous)
            .map_err(|_| "session")?;
        let mut sup = self.supervisor.lock().unwrap_or_else(|e| e.into_inner());
        let (held, _, current_source) = sup.session_switch_candidate(agent, report, peer, cwd)?;
        if held != previous
            || current_source.account != source.account
            || current_source.glob != source.glob
        {
            return Err("session");
        }
        let now = Instant::now();
        if now >= deadline
            || self
                .events
                .ledger
                .get()
                .is_some_and(|ledger| ledger.other_interrupted_session(agent.as_str(), session))
        {
            return Err("session");
        }
        let events = sup.report_verified_session_switch(agent, report, now, &previous)?;
        let views = sup.list();
        drop(sup);
        self.events.supervisor_events(&events, &views);
        Ok(())
    }

    /// ADR-0175 decision 1 (t-6330): the report, with what the run's hook says of its mail. The rule is asked first (nothing kept), so
    /// a stop it blocks is reported `working` (the turn goes on: no false idle for a parent's `agent_wait` or the typed wake); its
    /// answer is kept, and given, only once the supervisor took the report. Any refusal says nothing of the mail.
    fn take_report(
        &self,
        agent: &AgentId,
        peer: Option<u32>,
        report: &crate::supervisor::HookReport<'_>,
        ask: &crate::mesh_server::MailAsk<'_>,
    ) -> Result<Option<crate::hook_mail::Verdict>, &'static str> {
        // t-6388: the hook waits only so long; a verdict is judged, kept and given only while it still does.
        // t-6331: as long as its client waits: 1 s for a plain report, the stand's limit for one that stands by.
        let in_time = || ask.arrived.elapsed() < ask.within;
        let host = self.check_reporter(agent, peer, Some(ask.event))?;
        // ADR-0190 decision 2: a host's known event says the run's state; an unknown one is a plain report of the state it sends. A
        // host has no stop hook that loops: its stops are judged as one already blocked, so the same items never block twice; and its
        // `session_start` is a plain report.
        let host_report;
        let host_ask;
        let (report, ask) = match host {
            Some(meaning) => {
                host_report = crate::supervisor::HookReport {
                    state: meaning.and_then(|m| m.state).unwrap_or(report.state),
                    ..*report
                };
                host_ask = crate::mesh_server::MailAsk {
                    session_start: None,
                    stop_hook_active: true,
                    ..*ask
                };
                (&host_report, &host_ask)
            }
            None => (report, ask),
        };
        if let Some(start) = ask.session_start {
            self.accept_session_start(agent, peer, report, start, ask.arrived + ask.within)?;
            return Ok(None);
        }
        if host.is_some()
            && ask.event == "session_start"
            && self.host_switched(agent, peer, report)?
        {
            return Ok(None);
        }
        let facts = self
            .supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .hook_mail_facts(agent, ask.event);
        let mesh = self.mesh.upgrade();
        let now = Instant::now();
        let judged = facts
            .zip(mesh.as_deref())
            .map(|(facts, mesh)| (facts.run, mail_seen(mesh, agent, &facts, ask, now)));
        let ask_rule = |commit: bool| {
            judged
                .as_ref()
                .zip(mesh.as_deref())
                .and_then(|((run, seen), mesh)| {
                    mesh.notices()
                        .hook_mail(agent, *run, seen, now, now_ms(), commit)
                })
        };
        // Mail wins. A task reminder belongs only to a synchronous Stop on a selected run.
        let progress = |commit: bool, eligible: bool| {
            let Some(((Some(run), seen), mesh)) = judged.as_ref().zip(mesh.as_deref()) else {
                return false;
            };
            ask.event == "Stop"
                && seen.role == crate::hook_mail::Role::Stop
                && mesh.dispatches().progress.block(
                    agent,
                    *run,
                    eligible && seen.quiet && !seen.stop_hook_active && seen.direct == 0,
                    now,
                    commit,
                )
        };
        let mail_blocks =
            in_time() && ask_rule(false).is_some_and(|v| v.say == crate::hook_mail::Say::Block);
        let remind = !mail_blocks && in_time() && progress(false, true);
        let blocks = mail_blocks || remind;
        let report = crate::supervisor::HookReport {
            state: if blocks { "working" } else { report.state },
            ..*report
        };
        self.accept_report_of(agent, &report, Some(ask.event), ask.call, now)?;
        if host == Some(None) {
            self.note_unknown_host_event(agent, ask.event);
        }
        // ADR-0200 layer 1: a report of an event the kind marks `ask = "end"` (Claude Code's `PostToolUse`, `Stop`) ends the run's open
        // question: it was answered at the terminal, or it is over.
        if self
            .supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .ask_ends_on(agent, ask.event)
        {
            self.asks
                .close_agent(agent, crate::hook_ask::AskEnd::Elsewhere);
        }
        if !mail_blocks && in_time() && progress(true, remind) {
            return Ok(Some(crate::hook_mail::Verdict {
                say: crate::hook_mail::Say::Progress,
                count: 0,
                newest: 0,
            }));
        }
        let verdict = if in_time() {
            ask_rule(true)
        } else {
            // No verdict of it is kept, but a stop it was: without this a person's run could not stand by until its next turn ended.
            if let (Some((run, seen)), Some(mesh)) = (&judged, mesh.as_deref()) {
                if seen.role == crate::hook_mail::Role::Stop {
                    mesh.notices().hook_stop_late(agent, *run);
                }
            }
            None
        };
        // ADR-0175 decision 6 (t-6332): a verdict gives the model the fixed mail line, as context or a blocked Stop, for the items up
        // to its newest: they are `delivered` until read.
        if let (Some(v), Some(mesh)) = (&verdict, mesh.as_deref()) {
            mesh.told(agent, v.newest);
        }
        Ok(verdict)
    }

    /// ADR-0190 Amendment F: whether `report`, a host's `session_start`, changed the run's conversation and was taken so. A session whose
    /// file names another folder, one not found out about in time and every report [`crate::supervisor::Supervisor::host_switch`] does
    /// not allow change nothing: the report is then judged as any other (and refused as `session`). An open card of the earlier
    /// conversation is withdrawn.
    fn host_switched(
        &self,
        agent: &AgentId,
        peer: Option<u32>,
        report: &crate::supervisor::HookReport<'_>,
    ) -> Result<bool, &'static str> {
        use crate::session_list::{placed, Placed};
        let lock = || self.supervisor.lock().unwrap_or_else(|e| e.into_inner());
        let (Some(asked), Some(session)) =
            (lock().host_switch(agent, report, peer), report.session)
        else {
            return Ok(false);
        };
        let place = asked
            .store
            .as_ref()
            .map(|store| placed(&store.source(), &asked.folder, session, HOST_SESSION_LOOK));
        if matches!(place, Some(Placed::Elsewhere | Placed::Unknown)) {
            return Ok(false);
        }
        if self
            .audit_session_candidate(agent, "host", &asked.previous)
            .is_err()
        {
            return Ok(false);
        }
        let mut sup = lock();
        // The run may have ended, or changed again, while its session was looked for.
        if sup
            .host_switch(agent, report, peer)
            .is_none_or(|now| now.previous != asked.previous)
            || self
                .events
                .ledger
                .get()
                .is_some_and(|ledger| ledger.other_interrupted_session(agent.as_str(), session))
        {
            return Ok(false);
        }
        let events =
            sup.report_verified_session_switch(agent, report, Instant::now(), &asked.previous)?;
        let views = sup.list();
        drop(sup);
        self.host_asks.supersede(agent, None);
        self.events.supervisor_events(&events, &views);
        Ok(true)
    }

    /// Persist the prior id before adoption, outside the supervisor lock. The line
    /// records a verified candidate, since the final ownership check can still refuse it.
    fn audit_session_candidate(
        &self,
        agent: &AgentId,
        source: &str,
        previous: &str,
    ) -> io::Result<()> {
        crate::moved_sessions::audit_session_switch(
            &self.data_dir,
            &self.switch_audit,
            agent,
            source,
            previous,
        )
    }

    /// ADR-0118 T80: a report is taken only from a process inside the agent's own tree, climbing from the one that connected to the
    /// agent's process within [`agora_platform::ANCESTRY_DEPTH`] parents, before its token is looked at (so an outsider learns
    /// nothing of it). A reporter whose parent ended before it connected was reparented and is refused: the accepted cost. An agent
    /// with no process here (an adapter, or none running) is left to the supervisor, which refuses it with its own reason. The walk
    /// runs with the supervisor unlocked.
    ///
    /// t-6088 B: an agent started without the supervisor's lock runs before it is put in its place, and a hook may report at once
    /// (Claude Code's SessionStart): its report waits for the put-back, at most [`STARTING_REPORT_WAIT`], then is refused as one for
    /// an agent the supervisor does not hold.
    fn check_inside(&self, agent: &AgentId, peer: Option<u32>) -> Result<(), &'static str> {
        self.check_reporter(agent, peer, None).map(|_| ())
    }

    /// [`Self::check_inside`] for a report naming `event`, which also says what the event means to a run in host mode
    /// ([`crate::supervisor::Supervisor::host_report_of`]). ADR-0190 decision 6: a host run's report whose answer may carry mail is
    /// taken only from the process the node started (its root itself, never one below it), so a child the host runs cannot ask for,
    /// or block on, the run's mail; any other report keeps the rule above.
    fn check_reporter(
        &self,
        agent: &AgentId,
        peer: Option<u32>,
        event: Option<&str>,
    ) -> Result<Option<Option<crate::host_events::HostEvent>>, &'static str> {
        self.check_reporter_as(agent, peer, event, false)
    }

    /// [`Self::check_reporter`]; with `own_only`, any line (a host's acknowledgement, ADR-0190 decision 6) is taken only from the process
    /// the node started.
    fn check_reporter_as(
        &self,
        agent: &AgentId,
        peer: Option<u32>,
        event: Option<&str>,
        own_only: bool,
    ) -> Result<Option<Option<crate::host_events::HostEvent>>, &'static str> {
        let until = Instant::now() + STARTING_REPORT_WAIT;
        let (root, host) = loop {
            let sup = self.supervisor.lock().unwrap_or_else(|e| e.into_inner());
            if !sup.still_starting(agent) {
                break (sup.report_root(agent), sup.host_report_of(agent, event));
            }
            drop(sup);
            if Instant::now() >= until {
                return Err("token");
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let own_only =
            own_only || host.is_some_and(|meaning| meaning.is_some_and(|m| m.mail.is_some()));
        let admitted = if own_only {
            root.is_some() && peer == root
        } else {
            inside(root, peer)
        };
        admitted.then_some(host).ok_or("process")
    }
}

/// ADR-0190 Amendment F: how long the node looks for the file of a session a host changed to, before it answers the report.
const HOST_SESSION_LOOK: Duration = Duration::from_millis(500);

/// ADR-0118 T80 and ADR-0158: whether `peer` is the agent's process `root` or runs below it; an agent with no process here (`root`
/// `None`) admits any. A peer that cannot be read is never inside. The walk climbs parents, never lists the tree.
fn inside(root: Option<u32>, peer: Option<u32>) -> bool {
    match root {
        None => true,
        Some(root) => peer.is_some_and(|pid| {
            agora_platform::descends_from(pid, root, agora_platform::ANCESTRY_DEPTH)
        }),
    }
}

impl crate::mesh_server::StateReports for HookReports {
    /// ADR-0200 layer 1: a permission hook's question, in order: the process (T80, before the token), the supervisor's checks (token,
    /// binding, tool, session, rate), then whether anyone could answer (D1: the hub link up and a trusted device; else `no_one` at
    /// once, no card), the card's text (D2 `cut`, D5 `secret`: no card), then one open question per agent and its card.
    fn ask_permission(
        &self,
        agent: &AgentId,
        peer: Option<u32>,
        ask: &crate::mesh_server::PermissionAsk<'_>,
    ) -> Result<crate::mesh_server::AskTicket, crate::mesh_server::AskNot> {
        use crate::hook_ask::{AskEnd, Rendered};
        use crate::mesh_server::AskNot;
        self.check_inside(agent, peer).map_err(AskNot::Refused)?;
        let terms = self
            .supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .ask_check(
                agent,
                ask.token,
                ask.binding,
                ask.tool,
                ask.session,
                Instant::now(),
            )
            .map_err(AskNot::Refused)?;
        if self.events.hub_link() != HubLinkState::Up || !self.approvals.any_trusted() {
            return Err(AskNot::Ended(AskEnd::NoOne));
        }
        let (action, detail) =
            match crate::hook_ask::render(ask.tool, ask.input, |t| self.chat.redact_text(t)) {
                Rendered::Card { action, detail } => (action, detail),
                Rendered::Cut => return Err(AskNot::Ended(AskEnd::Cut)),
                Rendered::Secret => return Err(AskNot::Ended(AskEnd::Secret)),
            };
        // The card waits the hook's own limit, never past the node's expiry.
        let ttl_ms = terms
            .ask_max_s
            .saturating_mul(1000)
            .min(crate::approvals::DEFAULT_TTL_MS);
        let opened = self
            .asks
            .open(agent, &action, &detail, now_ms(), ttl_ms)
            .map_err(AskNot::Ended)?;
        Ok(crate::mesh_server::AskTicket {
            approval_id: opened.approval_id,
            answer: opened.answer,
            wake: opened.wake,
            wait: Duration::from_millis(ttl_ms),
        })
    }

    fn ask_pending(&self, approval_id: &str) -> bool {
        self.approvals.is_pending(approval_id)
    }

    fn ask_close(&self, approval_id: &str, end: crate::hook_ask::AskEnd) {
        self.asks.close(approval_id, end);
    }

    /// ADR-0190 decisions 3 and 6 (slice 4): a host's acknowledgement of a wake, taken only from the process the node started (checked
    /// before the token, as a report's process is), with the run's token, at most [`crate::host_notice::ACKS_PER_SECOND`] a second
    /// (counted after those checks), for the wake waiting now (another run's, an old one, or one already answered is `stale`).
    fn notify_ack(
        &self,
        agent: &AgentId,
        peer: Option<u32>,
        ack: &crate::mesh_server::NotifyAck<'_>,
    ) -> Result<(), &'static str> {
        let mesh = self.mesh.upgrade().ok_or("disabled")?;
        self.check_reporter_as(agent, peer, None, true)?;
        let run = self
            .supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .host_ack_check(agent, ack.token)?;
        // Counted only once the line came from the run's own process with its token (agent-249's read): a foreign process that can
        // reach the socket never spends the host's own budget, as a state report's rate is counted after its token.
        if !mesh.host_notices().admit_ack(agent, Instant::now()) {
            return Err("rate");
        }
        let reason = crate::host_notice::Reason::parse(ack.reason).ok_or("ack")?;
        mesh.host_notices()
            .ack(
                agent,
                run,
                ack.notice_id,
                crate::host_notice::Ack {
                    accepted: ack.accepted,
                    turn_started: ack.turn_started,
                    reason,
                },
            )
            .map_err(|_| "stale")
    }

    /// ADR-0190 Amendment A point 2: a run in host mode at version 2 or above, from the process the node started (its root itself,
    /// never one below it: a child's report keeps its state and its values are dropped). Each value that is not plain is dropped
    /// alone. Never logged or audited.
    fn host_values(&self, agent: &AgentId, peer: Option<u32>, said: crate::host_values::Said<'_>) {
        let (root, protocol, run) = {
            let sup = self.supervisor.lock().unwrap_or_else(|e| e.into_inner());
            (
                sup.report_root(agent),
                sup.host_protocol(agent),
                sup.live_run_id(agent),
            )
        };
        if protocol.is_none_or(|p| p < 2) || root.is_none() || peer != root {
            return;
        }
        self.events.host_values(agent, run, said.checked());
    }

    fn host_answers(&self, agent: &AgentId) -> bool {
        self.supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .host_protocol(agent)
            == Some(crate::host_probe::HOST_PROTOCOL_ANSWERS)
    }

    /// ADR-0190 Amendment C decisions 2 to 4, after the line's report was taken (its process, token, session and state): the run's
    /// open card for another request is withdrawn first (a new prompt line supersedes it); then a card only for an `approval_request`
    /// whose request is well formed and not `truncated`, while the run speaks version 3 and is within its rate, the hub link is up and
    /// a device is trusted (D1), and the card can show it whole (D2, D4) with nothing the node's redaction changes (D5). Any other line
    /// raises none, counted by its word in the node's log. The card waits the node's expiry, or the host's `expires_ms` when that is
    /// above 0 and shorter.
    fn host_prompt(
        &self,
        agent: &AgentId,
        event: &str,
        request: &serde_json::Value,
    ) -> Option<crate::host_ask::Held> {
        use crate::host_ask::NoCard;
        let not = |why: NoCard| {
            self.host_asks.note_no_card(agent, why);
            None
        };
        let req = crate::host_ask::approval_request_of(request);
        let keep = req.as_ref().ok().map(|r| r.id.as_str());
        self.host_asks.supersede(agent, keep);
        if event != "approval_request" {
            return not(NoCard::Form);
        }
        let req = match req {
            Ok(req) => req,
            Err(why) => return not(why),
        };
        // ADR-0190 Amendment C decision 4: WrongStack refuses a remote Allow of a cut input; a Deny-only card is the window's step.
        if req.truncated {
            return not(NoCard::Cut);
        }
        let session = match self
            .supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .host_ask_check(agent, Instant::now())
        {
            Ok(permitted) => req.session && permitted,
            Err(_) => return not(NoCard::Rate),
        };
        if self.events.hub_link() != HubLinkState::Up || !self.approvals.any_trusted() {
            return not(NoCard::NoOne);
        }
        let (action, detail) = match crate::host_ask::render(&req, |t| self.chat.redact_text(t)) {
            crate::hook_ask::Rendered::Card { action, detail } => (action, detail),
            crate::hook_ask::Rendered::Cut => return not(NoCard::Cut),
            crate::hook_ask::Rendered::Secret => return not(NoCard::Secret),
        };
        let ttl_ms = match req.expires_ms {
            0 => crate::approvals::DEFAULT_TTL_MS,
            left => left.min(crate::approvals::DEFAULT_TTL_MS),
        };
        match self
            .host_asks
            .open(agent, &req.id, &action, &detail, session, now_ms(), ttl_ms)
        {
            Ok(held) => Some(held),
            Err(why) => not(why),
        }
    }

    /// ADR-0190 Amendment C decision 3: a version 3 run's resolution naming its open card's request withdraws the card (any `by`).
    fn host_resolved(&self, agent: &AgentId, event: &str, params: &serde_json::Value) {
        if self.host_asks.open_count() == 0 {
            return;
        }
        let protocol = self
            .supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .host_protocol(agent)
            .unwrap_or(0);
        if let Some(id) = crate::host_events::resolved_id(event, protocol, params) {
            self.host_asks.resolved(agent, id);
        }
    }

    fn host_held_gone(&self, agent: &AgentId, conn: u64) {
        self.host_asks.close_conn(agent, conn);
    }

    /// ADR-0158: the rule of the reports, asked without waiting on the supervisor (a launch holds it while the agent's bridge
    /// connects): busy, `None`, and the connection asks again.
    fn admits(&self, agent: &AgentId, peer: Option<u32>) -> Option<bool> {
        match self.door(agent, peer) {
            crate::mesh_server::Door::Judged(ok) => Some(ok),
            crate::mesh_server::Door::Unheld => Some(true),
            crate::mesh_server::Door::Wait
            | crate::mesh_server::Door::Busy
            | crate::mesh_server::Door::Handshake => None,
        }
    }

    fn door(&self, agent: &AgentId, peer: Option<u32>) -> crate::mesh_server::Door {
        use crate::mesh_server::Door;
        // Read under the lock, judged after it is let go: a waiting connection asks again and again, and the judging reads processes.
        let root = match self.supervisor.try_lock() {
            Ok(sup) => sup.mesh_root(agent),
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner().mesh_root(agent),
            Err(std::sync::TryLockError::WouldBlock) => return Door::Busy,
        };
        match root {
            crate::supervisor::MeshRoot::Process(root) => Door::Judged(inside(Some(root), peer)),
            // ADR-0158 point 2: an endpoint for an agent the supervisor does not hold is unchanged and admits any.
            crate::supervisor::MeshRoot::Any => Door::Unheld,
            // An agent the supervisor holds whose process is not there just now (a terminal between runs, an adapter that waits for a
            // restart or a resume, a kept agent before its take-up attaches it): not judged yet. The connection waits unserved and is
            // judged once the agent has its root again, or ends with the endpoint; so nothing gets in between runs and stays in, and
            // the agent's own bridge (which would stop for good on a refusal) is not refused for a moment's gap (agent-192's review).
            crate::supervisor::MeshRoot::NotNow => Door::Wait,
            // t-15569: its adapter runs and its session is being opened. The adapter is still the process the start named (a pid alone
            // may be another process's by now), and the peer is judged against it by the same rule. One outside it is not refused for
            // good here: it waits, as before, for the agent's root.
            crate::supervisor::MeshRoot::Starting(adapter) => {
                // Its name and group may change as it starts (a scope's helper becomes the adapter), its pid and start do not.
                let same = agora_platform::process_identity(adapter.pid).is_ok_and(|p| {
                    (p.pid, p.started, p.boot) == (adapter.pid, adapter.started, adapter.boot)
                });
                if same && inside(Some(adapter.pid), peer) {
                    Door::Handshake
                } else {
                    Door::Wait
                }
            }
        }
    }

    fn report(
        &self,
        agent: &AgentId,
        peer: Option<u32>,
        token: &str,
        state: &str,
        seq: u64,
        session: Option<&str>,
    ) -> Result<(), &'static str> {
        let report = crate::supervisor::HookReport {
            token,
            state,
            seq,
            session,
        };
        self.check_inside(agent, peer)
            .and_then(|()| self.accept_report(agent, &report, Instant::now()))
            .inspect_err(|reason| self.note_refused(agent, reason))
    }

    fn report_mail(
        &self,
        agent: &AgentId,
        peer: Option<u32>,
        report: &crate::supervisor::HookReport<'_>,
        ask: &crate::mesh_server::MailAsk<'_>,
    ) -> Result<Option<crate::hook_mail::Verdict>, &'static str> {
        self.take_report(agent, peer, report, ask)
            .inspect_err(|reason| self.note_refused(agent, reason))
    }

    /// t-6331: the first look checks the process (T80) and the run's token and session, and parks; later looks follow the run and judge
    /// its mail as its stop does ([`crate::mesh_notice::Notices::hook_stand`]). A kept block reports the agent working.
    fn stand_look(
        &self,
        agent: &AgentId,
        peer: Option<u32>,
        ask: &crate::mesh_server::StandAsk<'_>,
        after: Option<u64>,
        commit: bool,
    ) -> Result<crate::mesh_server::StandLook, &'static str> {
        use crate::mesh_server::StandLook;
        if after.is_none() {
            self.check_inside(agent, peer)?;
        }
        let check = after.is_none().then_some((ask.token, ask.session));
        let facts = {
            let sup = self.supervisor.lock().unwrap_or_else(|e| e.into_inner());
            match sup.stand_facts(agent, check, ask.event) {
                Err("session") if after.is_none() => {
                    let run = sup
                        .hook_mail_facts(agent, ask.event)
                        .filter(|f| f.role == crate::hook_mail::Role::Stop)
                        .and_then(|_| sup.mismatched_run(agent, ask.session, None));
                    drop(sup);
                    self.note_mismatch(agent, run);
                    return Err("session");
                }
                Ok(f) => f,
                Err(e) if after.is_none() => return Err(e),
                Err(_) => return Ok(StandLook::Gone),
            }
        };
        let Some(mesh) = self.mesh.upgrade() else {
            return Ok(StandLook::Gone);
        };
        let now = Instant::now();
        // Only `event` and `stop_hook_active` are read for what the run has seen; a stand's look is in time by its own deadline.
        let mail_ask = crate::mesh_server::MailAsk {
            event: ask.event,
            session_start: None,
            stop_hook_active: false,
            call: Default::default(),
            arrived: now,
            within: crate::hook_mail::ANSWER_WITHIN,
        };
        let seen = mail_seen(&mesh, agent, &facts.mail, &mail_ask, now);
        let notices = mesh.notices();
        if let Some(word) = notices.stand_refusal(agent, facts.mail.run, &seen) {
            return Ok(StandLook::Refused(word));
        }
        let Some(since) = after else {
            return Ok(StandLook::Park(facts.mail.run, facts.seq));
        };
        if facts.hook_working && facts.seq > since {
            return Ok(StandLook::Working);
        }
        match notices.hook_stand(agent, facts.mail.run, &seen, now, now_ms(), commit) {
            None => Ok(StandLook::Park(facts.mail.run, facts.seq)),
            Some(v) => {
                if commit {
                    let (events, views) = {
                        let mut sup = self.supervisor.lock().unwrap_or_else(|e| e.into_inner());
                        let events = sup.stand_blocked(agent);
                        let views = if events.is_empty() {
                            Vec::new()
                        } else {
                            sup.list()
                        };
                        (events, views)
                    };
                    if !events.is_empty() {
                        self.events.supervisor_events(&events, &views);
                    }
                }
                Ok(StandLook::Block(v))
            }
        }
    }

    fn stand_refused(&self, agent: &AgentId, word: &'static str) {
        if let Some(mesh) = self.mesh.upgrade() {
            mesh.notices().stand_refused_audit(now_ms(), agent, word);
        }
    }

    fn stand_reach(&self, agent: &AgentId, began: bool) {
        // t-6520: the agent's state rests while it stands, whatever its screen shows of the hook.
        self.supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stand_changed(agent, began);
        if let Some(mesh) = self.mesh.upgrade() {
            mesh.stand_changed(agent, began);
        }
    }

    fn quiet(&self) -> Duration {
        self.mesh
            .upgrade()
            .map_or(crate::mesh_notice::QUIET, |mesh| mesh.notices().quiet())
    }

    fn stand_noted(&self, agent: &AgentId, end: Option<(crate::hook_mail::StandEnd, u64)>) {
        if let Some(mesh) = self.mesh.upgrade() {
            mesh.notices().stand_audit(now_ms(), agent, 0, end);
        }
    }

    /// ADR-0196 (B): from inside the agent (T80) with its run's token, both checked before anything else; then only while this
    /// machine sends opens to the window; counted only once taken as an address; never opened here. The address stays in the offer table alone.
    fn open_url(
        &self,
        agent: &AgentId,
        peer: Option<u32>,
        token: &str,
        url: &str,
    ) -> Result<(), &'static str> {
        self.check_inside(agent, peer)?;
        self.supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .open_url_token(agent, token)?;
        // Read after the checks, so only the agent's own run makes the node read its policy.
        if !crate::open_url::offered_for(Some(&self.data_dir)) {
            return Err("disabled");
        }
        let address = crate::open_url::parse(url)?;
        let offered = self
            .open_urls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .offer(agent.as_str(), address, Instant::now(), now_ms())?;
        self.events.open_url_offered(&offered);
        Ok(())
    }

    fn quota(
        &self,
        agent: &AgentId,
        peer: Option<u32>,
        token: &str,
        windows: &[agora_adapters::usage::QuotaRaw],
    ) -> Result<(), &'static str> {
        self.check_inside(agent, peer)?;
        self.supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .report_quota(agent, token, windows, Instant::now())
    }
}

/// ADR-0131: the supervisor says which run an agent is now, and whether its mode acts without asking.
struct RunGate {
    supervisor: Arc<Mutex<Supervisor>>,
    spawner: std::sync::Weak<crate::spawn::Spawner>,
}

impl crate::mesh_server::TakeNextGate for RunGate {
    fn task_anchor(&self, agent: &AgentId, project: &str) -> Option<v1::TaskAnchor> {
        self.spawner.upgrade()?.local_owner_anchor(agent, project)
    }

    fn run(&self, agent: &AgentId) -> Result<[u8; 16], &'static str> {
        let sup = self.supervisor.lock().unwrap_or_else(|e| e.into_inner());
        let run = sup.live_run_id(agent).ok_or("unknown_run")?;
        if sup.skips_permissions_now(agent) {
            return Err("skips_permissions");
        }
        Ok(run)
    }

    fn plain_mesh_run(&self, agent: &AgentId, run: [u8; 16]) -> bool {
        // Never wait on a launch that may itself be waiting on unregister.
        self.supervisor
            .try_lock()
            .is_ok_and(|sup| sup.plain_mesh_run(agent, run))
    }

    fn reporting_run(&self, agent: &AgentId) -> Result<[u8; 16], &'static str> {
        // A failed launch can close the MCP endpoint while the supervisor lock is held.
        let sup = match self.supervisor.try_lock() {
            Ok(sup) => sup,
            Err(std::sync::TryLockError::Poisoned(err)) => err.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return Err("supervisor_busy"),
        };
        sup.live_run_id(agent).ok_or("unknown_run")
    }
}

#[derive(Debug)]
pub enum NodeError {
    Io(io::Error),
}

impl std::fmt::Display for NodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for NodeError {}

impl From<io::Error> for NodeError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// A running node. Dropping it stops the control socket and the supervision loop (agents are killed).
pub struct Node {
    // Field order matters for drop: stop serving before the supervisor goes away.
    server: Option<ControlServer>,
    stop: Arc<AtomicBool>,
    /// t-16620: wait-free wakeup signal for `agora-supervise` (process exits, stop, hold toggle).
    supervise_wake: Arc<crate::wake::SuperviseWake>,
    /// t-9709, tests: the supervision loop takes nothing while this is set ([`Node::hold_supervision`]); with the iterations it held.
    supervision_held: Arc<(AtomicBool, std::sync::atomic::AtomicU64)>,
    /// t-13632, tests: the supervision loop stops between its list and what it writes from it ([`Node::hold_after_list`]): 0 not asked, 1
    /// asked, 2 held there.
    list_held: Arc<std::sync::atomic::AtomicU8>,
    /// t-10692, tests: the spawn record, whose writes a test can hold ([`Node::hold_spawn_writes`]).
    spawn_record: Arc<crate::spawn_record::SpawnRecord>,
    ticker: Option<JoinHandle<()>>,
    /// ADR-0062 item 4: brings back, a round at a time, the agents still waiting after the first round.
    resume_wait: Option<JoinHandle<()>>,
    /// t-13898: the helpers that wait for their parent; told at the stop, so the resume thread ends.
    parked_helpers: Arc<crate::parked_helpers::ParkedHelpers>,
    /// t-6322 (ADR-0167 Amendment B): resumes dormant agents their mail came for.
    mail_resume: Option<JoinHandle<()>>,
    git_watch: Option<JoinHandle<()>>,
    /// ADR-0173 (t-5974): the held-work watch, only while `workspace.held_notice` is on.
    held_watch: Option<JoinHandle<()>>,
    github_watch: Option<JoinHandle<()>>,
    github_webhook: Option<JoinHandle<()>>,
    /// ADR-0064: the workspace clean-up.
    workspace_clean: Option<JoinHandle<()>>,
    /// ADR-0088 Amendment B: the node's notice of the ports agents listen on, unless the owner turned it off.
    preview_notice: Option<JoinHandle<()>>,
    /// ADR-0196 (D2): the node's notice of the browsers in its agents' trees, where this system can read a process's arguments.
    browser_notice: Option<JoinHandle<()>>,
    pub supervisor: Arc<Mutex<Supervisor>>,
    pub events: Arc<EventSink>,
    /// Per-agent mesh endpoints (messages, tasks, leases between the agents on this node).
    pub mesh: Arc<crate::mesh_server::MeshServer>,
    /// Sensitive actions waiting for a user's signed decision (ADR-0020).
    pub approvals: Arc<crate::approvals::NodeApprovals>,
    /// User-signed grants for commands the hub routes here (ADR-0041).
    pub grants: Arc<crate::grants::Grants>,
    /// Agents that start agents (ADR-0057).
    pub spawner: Arc<crate::spawn::Spawner>,
    /// ADR-0122: the owner's shared skills and MCP servers this node verified and gives its agents.
    pub shared: Arc<crate::shared_items::SharedItems>,
    /// ADR-0160 Amendment A decision 7 (t-6584 step 8): whether this node keeps its confined agents through a restart, for the hub link's
    /// `node.holder.confined.v1`.
    pub holder_confined: Arc<crate::holder::HolderConfined>,
    /// ADR-0019 Amendment A (t-601): updates from the hub (its link is set when the hub connection is made).
    pub updates: Arc<crate::updates::Updates>,
    /// The conversations of the agents without a terminal (ADR-0038, ADR-0090).
    pub chat: Arc<crate::chat::ChatBoard>,
    /// The devices this machine trusts and the endorsements and revocations the hub carries (ADR-0061).
    pub devices: Arc<crate::device_trust::DeviceTrust>,
    devices_watch: Option<JoinHandle<()>>,
    /// ADR-0088: the preview forwards (the binary adds the places its own ports are written, [`crate::preview::Previews::add_sources`]).
    pub previews: Arc<crate::preview::Previews>,
    /// ADR-0197: the agents' heavy jobs, which end with the node (t-12903).
    jobs: Arc<crate::jobs::Runner>,
    /// ADR-0088: ends each forward at its expiry and says so.
    preview_watch: Option<JoinHandle<()>>,
    /// ADR-0089: writes the chat history of structured agents (`crate::transcript`).
    transcript_writer: Option<JoinHandle<()>>,
    node_id: String,
    /// Manifests that could not be loaded, as `(path, reason)` for the log.
    pub manifest_problems: Vec<(PathBuf, String)>,
    /// The `--project` folders that are not a git checkout the node can open, so it runs without them, for the log; each
    /// `NodeOnline` says them too (ADR-0157 Amendment A).
    pub missing_projects: Vec<PathBuf>,
    /// Policy file lines the node did not understand (see [`Policy::problems`]), for the log: they forbid launch options that skip
    /// permissions until they are fixed.
    pub policy_problems: Vec<String>,
    /// Line numbers (and safe setting names, never values) for [`Self::policy_problems`] (t-19230).
    pub policy_problem_locs: Vec<(usize, Option<String>)>,
    /// The event log found at start that named another node and was set aside instead of being sent to the hub, for the log.
    pub events_set_aside: Option<SetAside>,
    /// ADR-0060: the session ledger.
    pub ledger: Arc<crate::ledger::Ledger>,
    /// See [`Node::crash`].
    crashed: bool,
    /// See [`Node::stop_keeping_agents`].
    keep_agents: bool,
    /// The control commands' context, for the stop to wait for the commands it lets finish (ADR-0104 O2).
    commands: Arc<ControlContext>,
    /// F2040: the lock on [`HOME_LOCK_FILE`] that makes the data folder this node's; last, so it is let go after everything else.
    _home_lock: fs::File,
}

/// In the node's data folder: the file a running node holds locked (F2040), so a second node on the same folder fails before it acts.
/// Not the front door's `run/node.lock`, which names the node's supervisor and is not taken by `agora node run` itself.
pub const HOME_LOCK_FILE: &str = "data.lock";

/// F2040: how long a start waits for [`HOME_LOCK_FILE`]. A process forked from one whose node held it keeps that lock until it runs its
/// own program (a moment), so a node started right after another stopped may find it still held; a running node holds it for good.
const HOME_LOCK_WAIT: Duration = Duration::from_secs(1);

/// Takes the lock of an open [`HOME_LOCK_FILE`] for a command that works on a stopped node's data folder; `WouldBlock` while a node
/// runs. Tried again for a moment: a command that only looks whether a node runs holds it for an instant (t-13471).
pub fn try_lock_data(file: &fs::File) -> Result<(), fs::TryLockError> {
    let until = Instant::now() + Duration::from_millis(200);
    loop {
        match file.try_lock() {
            Err(fs::TryLockError::WouldBlock) if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(10));
            }
            tried => return tried,
        }
    }
}

/// Whether a running node holds the data folder `data`, told by its lock there. Reads only: a missing lock file is not made.
pub fn node_holds_data(data: &Path) -> bool {
    fs::File::open(data.join(HOME_LOCK_FILE)).is_ok_and(|lock| {
        // Shared, and let go at once: a node that starts meanwhile waits a second for it (`own_data_dir`), a command that needs the
        // folder of a stopped node a moment (`try_lock_data`).
        matches!(lock.try_lock_shared(), Err(fs::TryLockError::WouldBlock))
    })
}

/// F2040: locks [`HOME_LOCK_FILE`] in `data_dir` for this node; `AddrInUse` while another node holds it (as a second bind of the control
/// socket fails).
fn own_data_dir(data_dir: &Path) -> io::Result<fs::File> {
    let file = agora_platform::open_lock_private(&data_dir.join(HOME_LOCK_FILE))?;
    let until = Instant::now() + HOME_LOCK_WAIT;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(10));
            }
            // Operational text, not UI text.
            Err(fs::TryLockError::WouldBlock) => {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    "the node's data folder is in use by another node",
                ))
            }
            Err(fs::TryLockError::Error(e)) => return Err(e),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod another_hub_tests;
#[cfg(test)]
pub(crate) mod startup_drive_tests;
#[cfg(test)]
mod tests;
