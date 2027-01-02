//! The node's session ledger (ADR-0060): what it must remember about its agents across its own restart, so an agent that was
//! running when the node stopped can be offered again (Resume, or Start again in the same folder).
//!
//! One file, `<data>/sessions/ledger.json`, readable by the owner only (file `0600` in a `0700` folder on Unix, an owner-only ACL on
//! Windows, both through `agora-platform`), replaced whole on every write (a temporary file in the same folder, then a rename). It holds
//! per agent: id, kind, project, folder (its workspace or its own worktree), parent agent, the agent's own session id when one was
//! reported, start time, last state, and whether it ended. Never terminal contents, prompts, or secrets. Beside it, `kept-<id>.pb` holds
//! what an adapter agent last reported of its session (modes and models, config options, commands, as the node recorded them), for a
//! node that takes the agent up from the holder (ADR-0093, #932); removed when the agent ends, restarts, or is not taken up.
//!
//! The ledger learns from the events the node records (see [`Ledger::observe`]), so every way an agent starts, reports its session,
//! or ends is covered without a call at each place. It writes when an agent starts, when its session id is reported, and when it
//! ends; a state change is kept in memory and written with the next write (and when the node stops cleanly, [`Ledger::flush`]).
//! An agent the node stops with itself does not end: that is exactly what makes it interrupted at the next start. Nor does one whose
//! end the node sees once its own stop began: an OS shutdown or reboot signals the node, its terminal holder and its agents
//! at once, and those ends are the shutdown's, so the agents are interrupted at the next start and offered to Resume. A stop someone
//! asked for ([`STOPPED_ON_REQUEST`]) is an end whenever it is recorded. t-6322: each end keeps why ([`Entry::end`]): the run's own end
//! (`self`) or a stop someone asked for (`request`); only the first may ever be resumed for mail (ADR-0167 Amendment B).
//!
//! ADR-0079 Amendment A: `ledger-last.json` beside it is a second copy, written right after the ledger. It is read only at a start whose
//! ledger is missing or is not a ledger, and an entry read from it ([`Entry::from_copy`]) counts only for the very process it names.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use agora_protocol::v1::{self, event::Body};
use serde_json::{json, Value};

/// The exit code an `AgentExited` carries for an agent stopped on request (`SupervisorEvent::Stopped`; its own code is not known).
pub const STOPPED_ON_REQUEST: i32 = i32::MIN;
/// t-6322: [`Entry::end`] of a run whose process ended by itself.
pub const END_SELF: &str = "self";
/// t-6322: [`Entry::end`] of a run stopped on request.
pub const END_REQUEST: &str = "request";
/// t-15523 (ADR-0060, build note of 2026-12-26): [`Entry::end`] of a run that is NOT ended: its own end came in the moments before the
/// operating system's session end was heard ([`Ledger::take_back_session_ends`]), so it is offered as an interrupted one, never brought
/// back by itself (nobody knows whether the person closed it). A new run clears it. An older node drops the word and sees a plain
/// interrupted agent.
pub const END_SESSION: &str = "session";
/// t-15523: how long before the session end was heard an end by itself is taken back: the moments in which Windows' own end of a
/// program (its console closing, about 5 s for one that does not answer) can come before the node hears it.
pub const SESSION_END_TAKE_BACK_MS: u64 = 10_000;
/// t-6413 (F2651): a resume for mail of this ended run was tried and failed (its folder gone, its kind not resumable): it is off the mesh
/// for good, as after a stop, but no one asked for that. Never resumed for mail, never restored dormant.
pub const END_RESUME_FAILED: &str = "resume_failed";
/// ADR-0210: most agents one machine keeps paused, and most bytes of the ledger they take: half of what it holds, so the entries that
/// are never dropped always leave room for the agents that run. A pause that would go above is refused ([`Ledger::pause_fits`]).
pub const MAX_PAUSED: usize = MAX_ENTRIES / 2;
const MAX_PAUSED_BYTES: usize = MAX_FILE_BYTES as usize / 2;
/// Longest pause id and boot id kept.
const MAX_PAUSE_ID: usize = 64;
/// The ledger's folder in the node's data folder.
pub const LEDGER_DIR: &str = "sessions";
/// The ledger file in [`LEDGER_DIR`].
pub const LEDGER_FILE: &str = "ledger.json";
/// ADR-0079 Amendment A: the second copy of [`LEDGER_FILE`] beside it.
pub const LEDGER_COPY_FILE: &str = "ledger-last.json";
/// ADR-0060 Amendment D: made while there is room, and renamed to [`LATE_FILE`] when the ledger cannot be written, which needs none.
const NOT_LATE_FILE: &str = "ledger-kept";
/// There from a ledger write that failed until one succeeded: a node that finds it at its start read a ledger that may be behind.
const LATE_FILE: &str = "ledger-late";
/// The copy follows at once when who runs, or whose stop was asked for, changed; else it is at most this old once the ledger was written.
const COPY_AGE: std::time::Duration = std::time::Duration::from_secs(5 * 60);
/// How long an interrupted agent is offered, and an ended one kept (ADR-0060: 14 days).
pub const KEEP_MS: u64 = 14 * 24 * 60 * 60 * 1000;
/// Most entries kept; the oldest ended ones go first.
pub const MAX_ENTRIES: usize = 512;
/// The byte limit a ledger snapshot must fit for the next open to read it.
const MAX_FILE_BYTES: u64 = 4 << 20;
/// Longest text kept in one field; a longer one is not something the node wrote and is dropped.
const MAX_FIELD: usize = 4096;
/// Folders remembered between `WorkspaceRegistered` and the `AgentStarted` that uses them.
const MAX_WORKSPACES: usize = 1024;
const VERSION: u64 = 1;
/// Session ids held for agents whose start is not recorded yet.
const MAX_EARLY: usize = 64;

/// ADR-0093: what is kept of an adapter's session id and capabilities, on write and on read alike.
const ADAPTER_SESSION_MAX: usize = 256;
const ADAPTER_CAPS_MAX: usize = 64;
const ADAPTER_CAP_MAX: usize = 64;

/// t-9709: which run an adapter's kept session belongs to ([`Entry::adapter_run`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AdapterRun {
    /// No key: a session written by a node from before, or none (a new run clears it).
    #[default]
    Absent,
    /// The run it was written for.
    Bound([u8; 16]),
    /// A key that does not read as a run: never taken up on it.
    Malformed,
}

/// ADR-0210: what a person's pause leaves in the entry of an agent it stopped ([`Entry::pause`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pause {
    /// The pause's id, chosen by who asked for it ([`Pause::id_ok`]).
    pub id: String,
    /// It goes on by itself once the machine was restarted; otherwise it waits for a person.
    pub go_on: bool,
    /// It was in the middle of something when it was told of the pause or stopped, so it gets the "carry on" sentence.
    pub busy: bool,
    /// The boot it was stopped in ([`agora_platform::boot_id`]); empty: not known, so it never goes on by itself.
    pub boot: String,
    /// The error code of the last try to bring it back; empty: not tried, or it came back.
    pub code: String,
}

impl Pause {
    /// Whether `id` may name a pause: letters, digits and `-`, 1 to 64 of them.
    pub fn id_ok(id: &str) -> bool {
        (1..=MAX_PAUSE_ID).contains(&id.len())
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }

    /// As [`Entry::to_json`] writes it. An id that is none is no pause: the entry is then a plain stop, which only a person takes back.
    fn from_json(v: &Value) -> Option<Self> {
        let id = field(v, "pause_id");
        let short = |name: &str| {
            let text = Some(field(v, name)).filter(|t| t.len() <= MAX_PAUSE_ID);
            text.unwrap_or_default()
        };
        Self::id_ok(&id).then(|| Self {
            id,
            go_on: flag(v, "pause_go_on"),
            busy: flag(v, "pause_busy"),
            boot: short("pause_boot"),
            code: short("pause_code"),
        })
    }
}

/// ADR-0205: why a node's start did not bring an interrupted agent back by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotBroughtBack {
    /// The `resume` policy covers neither its kind nor its folder, or brings nothing back.
    NotCovered,
    /// It has no session id to continue.
    NoSession,
    /// It was brought back by itself a short while ago (`AUTO_RESUME_COOLDOWN_MS`).
    Cooldown,
    /// More waited than one start brings back (`AUTO_RESUME_TOTAL`).
    OverLimit,
    /// The node tried, and was refused with this code.
    Refused(agora_protocol::ErrorCode),
}

impl NotBroughtBack {
    /// `AgentInterrupted.not_brought_back` and `not_brought_back_code`.
    pub fn said(&self) -> (String, String) {
        let (word, code) = match self {
            Self::NotCovered => ("not_covered", ""),
            Self::NoSession => ("no_session", ""),
            Self::Cooldown => ("cooldown", ""),
            Self::OverLimit => ("over_limit", ""),
            Self::Refused(code) => ("refused", code.as_str()),
        };
        (word.to_string(), code.to_string())
    }
}

/// One agent in the ledger.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    pub agent_id: String,
    pub kind: String,
    pub project_id: String,
    /// The folder it works in: its workspace path (ADR-0052) or its own worktree.
    pub folder: String,
    /// Started in a selected folder (ADR-0052) rather than in a worktree the node made for it (`AgentStart`).
    pub directory: bool,
    /// For a directory agent: the folder is a separate worktree the node made, and its Git root and branch.
    pub managed_worktree: bool,
    pub git_root: String,
    pub branch: String,
    /// ADR-0057: the agent on this node that started it; empty when the user did.
    pub parent_agent_id: String,
    /// ADR-0119 decision 10: for a helper another machine asked for, that machine and the agent there (from `AgentStarted`), kept so
    /// that a restart, a resume or an interruption still names whose helper it is.
    pub parent_node_id: String,
    pub parent_node_agent_id: String,
    /// ADR-0170 (t-5861): the start grant it was started under, from the `AgentStarted` that started it; empty for any other start. A
    /// later `AgentStarted` that does not say it (a restart, a resume, a take-up) keeps it, so the stop and the grant's count still find
    /// the agent after the node restarts. Read back as empty from a file written before it.
    pub start_grant_id: String,
    /// ADR-0170 (t-6180 F1): the project whose start grant that was (the asking agent's project, which a helper's own folder need not
    /// be), written from the supervisor's record once it runs, so "Stop the agents started by agents" still finds it after the node
    /// restarts when its asker is no longer in this ledger (an asker on another machine, or one removed). Empty for any other start or
    /// a file from before.
    pub start_grant_project: String,
    /// ADR-0170 (t-5916): the asking agent's run when an agent on this node started it, from the `AgentStarted` that started it, kept
    /// as `start_grant_id` is (a later `AgentStarted` that does not say it keeps it). `None` for any other start or a file from before.
    pub parent_run: Option<[u8; 16]>,
    /// The agent's own session id (`claude --resume`, `codex resume`, an ACP session), empty until one is reported.
    pub session_id: String,
    /// ADR-0059: the launch option IDs the node applied. A cold resume revalidates the explicit choice (ADR-0060 Amendment B).
    pub launch_options: Vec<String>,
    /// ADR-0059: one of `launch_options` made the agent act without asking (the node's word at the launch, from `AgentStarted`). An
    /// agent the holder kept is still that process, so the next node shows it the same way (#907).
    pub skips_permissions: bool,
    pub resume_permission_reason: Option<&'static str>,
    /// ADR-0123: the launch settings it was started with, `(id, value)`, from `AgentStarted` (re-stated after a take-up).
    pub launch_settings: Vec<(String, String)>,
    /// ADR-0122 decision 7: the shared items its run was started with, `(name, item hash)`, from `AgentStarted` (at most
    /// [`MAX_KEPT_SHARED`]), so a node that takes the run up from the holder says them again.
    pub shared_items: Vec<(String, String)>,
    /// ADR-0122 Amendment B decision 7: the skills in its scope its start said it was not given, `(name, item hash, why)`, from
    /// `AgentStarted` (at most [`MAX_KEPT_SHARED`]), so a node that takes the run up says them again, never as given.
    pub shared_not_given: Vec<(String, String, String)>,
    pub started_at_ms: u64,
    pub updated_at_ms: u64,
    /// `working`, `blocked`, `idle`, `done` or `unknown`.
    pub last_state: String,
    /// It ended while the node ran (exited, stopped, given up). One that did not was interrupted by the node stopping.
    pub ended: bool,
    /// t-6322 (ADR-0167 Amendment B): why it ended, once it did: [`END_SELF`] (its process ended by itself, or the node gave up
    /// restarting it: its own exit, a crash), [`END_REQUEST`] (a stop someone asked for: a person, an agent stopping its helper, a
    /// grant's end, the node's own policy), or empty (not ended, or an entry from before this was kept). Only `self` may ever be
    /// resumed for mail.
    pub end: String,
    /// t-14149: a stop of this run was asked for ([`Ledger::ask_stop`]), written before the node waits for its process to end. A node
    /// that ended within that wait left it: the next one never takes such a run up nor brings it back, and records the end that was
    /// asked for ([`Ledger::stops_left`]). Cleared by the end and by a new run; absent in an older entry, and an older node ignores it.
    pub stop_asked: bool,
    /// t-13863: the numbers of the run's folder when it was last known to be the agent's ([`crate::folder_place`]); empty before the
    /// first look, and an older node writes the entry without them.
    pub folder_numbers: String,
    /// ADR-0210: a person's pause asked for that stop ([`Ledger::pause_stop`]), written with [`Self::stop_asked`] before the process
    /// ends and kept after the end ([`Self::paused`]). Cleared by a new run and by a person's own stop. An older node ignores it and
    /// writes the entry without it: a plain stop, which a person may take back.
    pub pause: Option<Pause>,
    /// When the node found it interrupted; 0 while it runs or after it ended.
    pub interrupted_at_ms: u64,
    /// ADR-0205: why this start of the node did not bring it back, with the interruption ([`Self::interrupted_at_ms`]) it is about.
    /// Kept in memory only: every start decides again.
    pub not_brought_back: Option<(u64, NotBroughtBack)>,
    /// The agent's top process (its terminal's program, or its adapter) while it runs: pid, process group and start time
    /// (`agora_platform::ProcessIdentity`), so that one that outlived a crashed node is recognised, and a reused pid is not. 0: none.
    pub pid: u32,
    pub process_group: u32,
    pub process_started: u64,
    /// The boot it started in (Linux) and its program's name: a process is the recorded one only when both match too.
    pub process_boot: String,
    pub process_name: String,
    /// A time before that process started (ms since the epoch), taken before it was spawned, written with the process
    /// ([`Ledger::set_process`]): what a node that takes the agent up from the holder knows of when it started, for session discovery
    /// (#925). 0: not known (never a time the node only saw it at).
    pub process_since_ms: u64,
    /// ADR-0190 Amendment D (t-12464): the host protocol version the node started that process to speak ([`Ledger::set_run_host`]); 0:
    /// not in host mode, or not known (an entry from before). Holds for the recorded process only: a new process or an end clears it, and
    /// a node that takes the run up uses it only after checking that the process is that one. No secret: a small number.
    pub host_protocol: u32,
    /// ADR-0062 item 4: when the node last brought it back by itself (0: never), so an agent interrupted again soon after (a crash
    /// loop) is not brought back again by itself.
    pub auto_resumed_at_ms: u64,
    /// t-6413 (F2650, ADR-0167 Amendment B point 5): when the node resumed it for mail within the last hour (wall clock, oldest first,
    /// at most [`crate::mail_resume::PER_AGENT`]), so the resume bounds hold across a node's restart.
    pub mail_resumes_ms: Vec<u64>,
    /// ADR-0060 Amendment A: when the node last gave this agent its one "carry on" message after bringing it back by itself (0: never).
    /// One for each interruption: it is sent only while this is older than `interrupted_at_ms`.
    pub continue_sent_ms: u64,
    /// ADR-0079 decision 9: the terminal holder whose process the agent is while it runs (the holder's pid and start time); 0: the node's
    /// own. A node that starts and finds that holder alive attaches to the agent instead of reporting it interrupted.
    pub holder_pid: u32,
    pub holder_started: u64,
    /// ADR-0093: for an agent an adapter hosts that runs in the holder: what a node that takes it up later must know and cannot ask
    /// (the adapter's own session id, and the capabilities it declared in `initialize`). Empty otherwise.
    pub adapter_session: String,
    pub adapter_capabilities: Vec<String>,
    /// t-9709: the run [`Self::adapter_session`] belongs to, written with it ([`Ledger::set_adapter_state`],
    /// [`Ledger::record_held_adapter`]) and cleared with it when a new run starts. A node that takes a held adapter up adopts it only when
    /// this names the entry's run and the run of the process the holder reports.
    pub adapter_run: AdapterRun,
    /// t-574 (ADR-0134 decision 5): the account its current run started with (`Some("")`: none, the agent's ordinary configuration),
    /// written by the node that launched it ([`Ledger::set_account`]); `None` when not known (an entry from before, or not written yet),
    /// which `agora node account remove` treats as possibly any account of the kind. Never leaves the machine.
    pub account: Option<String>,
    /// t-577 (ADR-0047): the confinement level its current run was launched with (`off`, `worktree` or `worktree-offline`), written by
    /// the node that launched it; `None` when not known (an entry from before, or a run this node took up without one).
    pub confinement: Option<String>,
    /// t-577: the level a launch of this agent would get now, under the policy of the node that runs it (read when that node started).
    /// Stricter than [`Self::confinement`] means a restart applies more confinement than the run has.
    pub confinement_next: Option<String>,
    /// t-6584 step 5 (ADR-0160 Amendment A): how the holder confined its current run, when the node started it confined through the
    /// holder (`step`, the Linux confinement step); empty otherwise, and in an entry from before. A node that takes the agent up from
    /// the holder keeps [`Self::confinement`] only when the process still checks out as this says; a run the holder kept with no such
    /// record, or one that no longer checks out, counts as unconfined (`off`).
    pub confined_by: String,
    /// t-6584 step 5: whether that run's own user and mount namespaces were planned (checked at the take-up too).
    pub namespaced: bool,
    /// t-6584 step 5: that run's generated Git file (ADR-0078), which the node that takes it up removes when it ends there; empty: none.
    /// Only a path in a node's `git-config` folder named as the node names them is kept on read.
    pub git_config: String,
    /// t-11636 slice 4b: a kept start's job (`confined_by` is [`agora_platform::CONFINED_BY_TOKEN`]), for the node that takes it up
    /// (slice 5). Never printed ([`crate::kept::KeptJobName`]); empty: none.
    pub kept_job: crate::kept::KeptJobName,
    /// ADR-0154: it was started on an earlier conversation the person picked, so a resume that fails at once is never replaced by a new
    /// conversation (`[resume] fresh_argv`), after a restart of the node too. Absent in an older entry: false.
    pub picked: bool,
    /// A valid hook for this run reported a different conversation. Do not retain its unverified id.
    pub session_mismatch: bool,
    /// ADR-0118 Amendment D: the run continues under the id the node chose for it (`fork_session`), forked from `fork_of`, the id it
    /// was resumed from. Read through [`Self::fork_of`], which holds only while `fork_session` is still the held id. Both empty when
    /// there is none, and in an entry from before.
    pub fork_session: String,
    pub fork_of: String,
    /// t-10311: the id the node chose for a forked resume or restart (`launch_fork`) and the id it forks (`launch_fork_of`), written
    /// before that run's spawn, so a node that ended before its tick wrote the run still left it. Read only through
    /// [`Self::launch_fork_of_held`]: a node that takes the run up accepts that id from the run's own reports. Never moves the held id
    /// by itself. Both empty when there is none, and in an entry from before.
    pub launch_fork: String,
    pub launch_fork_of: String,
    /// t-12337: the conversation the agent's own tool moved the held one to in place (`moved_session`; Claude Code forks a running
    /// session into a new file at a login change, its rows still naming the launch id) and the held id it moved from (`moved_of`),
    /// recorded from the usage reader's facts. Read only through [`Self::moved_of_held`]: a later resume of the held id continues the
    /// moved one. Both empty when there is none, and in an entry from before; a node from before ignores them.
    pub moved_session: String,
    pub moved_of: String,
    /// ADR-0182. The digest of a locally retained signed prompt revision, never its instructions.
    pub prompt_revision: String,
    /// Saved conversation associations survive a fresh restart with the same agent id.
    pub prior_prompts: Vec<(String, String)>,
    /// ADR-0155 decision 1: the run of this agent's first start in this ledger, the third part of its team identity. Set only when the
    /// entry is made by a first start (never by a restatement of a process the node takes up, never from a later run), and kept through
    /// restarts and resumes. `None` in an entry from before: such an agent can hold no role until it is started anew.
    pub first_run: Option<[u8; 16]>,
    /// t-6322 (ADR-0167 Amendment B): the run of its latest start (a restatement of the same process included), kept after it ended:
    /// the durable inbox of a dormant agent is that run's. `None` when no start said one, and in an entry from before.
    pub run: Option<[u8; 16]>,
    /// ADR-0079 Amendment A: read from the ledger's second copy, which may be a few minutes old, and not seen running since. Such an
    /// agent is taken up only as the very process this entry names. Kept in the file, for a node that ends before it took them up.
    pub from_copy: bool,
    /// ADR-0060 Amendment D: the ledger was late when the node that ran it died, so it may have been stopped since: not brought back by
    /// itself, until a person resumed it or started it again, or it was found running.
    pub state_late: bool,
}

#[derive(Debug, Clone)]
struct Workspace {
    path: String,
    git_root: String,
    branch: String,
    managed: bool,
}

/// t-13332: how long after a write that failed the ledger tries again by itself.
const RETRY_WRITE_MS: u64 = 1_000;
/// F518981: how long an agent's last state may stand unwritten when nothing else writes the ledger. States change often, so changes within
/// this time share one write.
const STATE_WRITE_AFTER: std::time::Duration = std::time::Duration::from_secs(5);

/// ADR-0079 Amendment A: what the second copy holds, beside what the ledger does.
#[derive(Default)]
struct Copied {
    /// [`who_runs`] as the copy says it; `None` before this node wrote one.
    who: Option<u64>,
    /// When it was written; the ledger was written since (`behind`).
    at: Option<std::time::Instant>,
    behind: bool,
    /// When its last write failed, if it did; [`Ledger::tick`] tries again.
    failed: Option<std::time::Instant>,
}

impl Copied {
    fn due(&self, who: u64, now: bool) -> bool {
        self.behind
            && (now || self.who != Some(who) || self.at.is_none_or(|at| at.elapsed() >= COPY_AGE))
    }
}

/// t-15661: each agent's process as `st` names it (pid, start time, boot), for [`State::copy_named`].
fn named_processes(st: &State) -> HashMap<String, (u32, u64, String)> {
    let named = st.entries.values().filter(|e| e.pid > 1);
    named
        .map(|e| {
            let id = (e.pid, e.process_started, e.process_boot.clone());
            (e.agent_id.clone(), id)
        })
        .collect()
}

/// What the second copy must not be behind in: which process each agent is and where, and whether its stop was asked for or done.
fn who_runs(st: &State) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for e in st.entries.values() {
        (&e.agent_id, e.pid, e.process_started, &e.process_boot).hash(&mut h);
        (e.holder_pid, e.holder_started, e.stop_asked, e.ended, e.run).hash(&mut h);
    }
    h.finish()
}

#[derive(Default)]
struct State {
    /// t-15661 (ADR-0079 Amendments A and C): each agent's process as the last second copy that was WRITTEN names it (pid, start time,
    /// boot): what lets a spawn record's row go ([`Ledger::copy_names`]). Not what the ledger holds in memory, nor a write that failed.
    copy_named: HashMap<String, (u32, u64, String)>,
    /// ADR-0079 Amendment A: made from the second copy at some start, so an agent it does not list may still be one of this node's.
    partial: bool,
    /// t-19518: the boot ([`agora_platform::boot_id`]) in which a start last found that the ledger may miss an agent. Empty: it misses none,
    /// or the boot could not be told.
    lost_boot: String,
    copied: Copied,
    /// ADR-0060 Amendment D: the folder has [`LATE_FILE`]; it did not take that name when it should have, said in the log once.
    late: bool,
    late_refused: bool,
    /// Whether the clock may be trusted for an entry's age (F517953).
    sweep: crate::steady_clock::AgedSweep,
    next_id: u64,
    entries: BTreeMap<String, Entry>,
    /// t-15523: when this node recorded each run's end by itself, on the clock the event carried. Memory only: the take-back at a
    /// session end runs in the same process, and `updated_at_ms` is moved by other writes too, so it cannot say when a run ended.
    ended_by_itself_at: BTreeMap<String, u64>,
    workspaces: BTreeMap<String, Workspace>,
    bound: BTreeMap<String, String>,
    /// Session ids reported before their agent's `AgentStarted` was recorded (an adapter reports its session while it starts, and the
    /// node's tick can record that before the start is recorded): applied when the start comes.
    early_sessions: BTreeMap<String, String>,
    /// The same for the last state: a state change can be recorded (by the supervision tick) before the control thread records the
    /// agent's `AgentStarted`, and an idle agent reports no further change, so a dropped one would leave `last_state` empty for good.
    early_states: BTreeMap<String, String>,
    /// F1620: the same for an exit (a process that ended at once, its exit recorded by the tick before its start): the start then
    /// records an agent that ended, not one that runs, which the next open would offer as interrupted. Oldest first: at
    /// [`MAX_EARLY`] the oldest goes (exits of agents whose start never comes would otherwise keep a new one out for good; review of
    /// #1221), as the newest is the one whose start is due.
    early_exits: VecDeque<(String, &'static str)>,
    /// ADR-0154: agents whose start is on a conversation the person picked, said before their `AgentStarted` is recorded, so the
    /// entry that start makes is marked in the same write (never on disk unmarked). At most [`MAX_EARLY`].
    early_picked: BTreeSet<String>,
    /// t-13860: what the holder runs for agents whose `AgentStarted` is about to be recorded ([`Ledger::held_at_start`]).
    /// At most [`MAX_EARLY`]; the oldest goes, as in `early_exits`.
    early_held: VecDeque<(String, crate::supervisor::HeldTerminalStart)>,
    early_prompt: BTreeMap<String, String>,
    /// Successful terminal starts awaiting publication under a reused id (true for a new conversation).
    restarting: BTreeMap<String, bool>,
    /// A fast exit must follow the start and terminal open in the event stream too.
    publishing: BTreeMap<String, Option<i32>>,
    /// ADR-0093 (#932): what each adapter agent last reported of its session, as the node recorded it, in `kept-<id>.pb` beside the
    /// ledger (not in it: a full set of config options is larger than the ledger may be). Filled as the node records, or from the file
    /// when an agent is taken up from the holder.
    kept: BTreeMap<String, KeptSession>,
    /// Agents whose kept session file is not written as `kept` says yet, each with the number of its latest change (written off the
    /// recording thread by one writer, and by `flush_all`). A mark goes only after the file was written or removed, and only when no
    /// newer change came meanwhile: while it is there, `kept` is the truth and the file is not read.
    kept_pending: BTreeMap<String, u64>,
    /// Numbers the changes in `kept_pending`.
    kept_seq: u64,
    /// The writer thread runs (one at a time: changes that come while it runs are written by it).
    kept_writer: bool,
    /// Something changed that is not on disk yet.
    dirty: bool,
    /// t-13332: when the last write failed, if it did; [`Ledger::tick`] tries again.
    unsaved_ms: Option<u64>,
    /// F518981: the oldest change of an agent's last state not on disk yet; [`Ledger::tick`] writes it after [`STATE_WRITE_AFTER`].
    state_waits: Option<std::time::Instant>,
    /// The thread that writes it runs (one at a time, however long the disk takes).
    state_writer: bool,
    /// Shutdown safety: the node's stop began ([`Ledger::stopping`]), or [`Ledger::stops_when`]'s check says it did.
    stopping: bool,
    stops_when: Option<fn() -> bool>,
}

impl State {
    /// Shutdown safety: whether the node is stopping. An OS shutdown (a login session's end, launchd's, a reboot) signals the node, its
    /// terminal holder and its agents at once: an agent's end the node sees then is the shutdown's doing, not the agent's, and is not
    /// recorded as an end, so the next start finds the agent interrupted and offers it to Resume. A stop someone asked for still is.
    fn stopping(&self) -> bool {
        self.stopping || self.stops_when.is_some_and(|f| f())
    }

    /// Whether the second copy must be written though the ledger need not be: it became too old, or its last write failed a moment ago.
    fn copy_waits(&self) -> bool {
        let c = &self.copied;
        c.behind
            && match c.failed {
                Some(at) => at.elapsed().as_millis() >= u128::from(RETRY_WRITE_MS),
                None => c.at.is_none_or(|at| at.elapsed() >= COPY_AGE),
            }
    }

    /// ADR-0060 Amendment D: gives the file beside the ledger at `path` the name that says whether the ledger is late. Tried at every
    /// write until it has it. When it cannot take it, all goes on as before and the log says so.
    fn say_late(&mut self, path: &Path, late: bool) {
        if self.late == late {
            return;
        }
        let (from, to) = if late {
            (NOT_LATE_FILE, LATE_FILE)
        } else {
            (LATE_FILE, NOT_LATE_FILE)
        };
        match std::fs::rename(path.with_file_name(from), path.with_file_name(to)) {
            Ok(()) => (self.late, self.late_refused) = (late, false),
            Err(e) => {
                if !std::mem::replace(&mut self.late_refused, true) {
                    crate::log_line!("ledger: {from} could not be renamed to {to}: {e}");
                }
            }
        }
    }

    fn mark_kept_pending(&mut self, agent: String) {
        self.kept_seq += 1;
        self.kept_pending.insert(agent, self.kept_seq);
    }
}

/// ADR-0093 (#932): the last `AgentSessionOptions`, `AgentSessionConfig` and `AgentCommands` the node recorded for an agent: an adapter
/// agent's, or the provider, model and effort a host-mode terminal reported (ADR-0190 Amendment A). Neither reports them again after
/// the holder kept it (an adapter is not initialised again; a run taken up says them only when they change), so a node that takes it up shows them
/// from here: its modes and settings, and whether one in use makes it act without asking.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeptSession {
    pub options: Option<v1::AgentSessionOptions>,
    pub config: Option<v1::AgentSessionConfig>,
    pub commands: Option<v1::AgentCommands>,
    /// ADR-0101: the "always" answers the agent's process holds (`AgentAlwaysAllowed`, at most [`MAX_KEPT_ALWAYS`], newest last), so a
    /// node that takes a kept agent up says them again. Never the agent's own rule: the action, approval id, signer and time.
    pub always: Vec<v1::AgentAlwaysAllowed>,
}

/// ADR-0101: how many "always" answers are kept per agent (the hub shows as many).
pub const MAX_KEPT_ALWAYS: usize = 16;

impl KeptSession {
    /// The events, in the order the node records them.
    pub fn bodies(&self) -> Vec<Body> {
        let mut out = Vec::new();
        if let Some(o) = &self.options {
            out.push(Body::AgentSessionOptions(o.clone()));
        }
        if let Some(c) = &self.config {
            out.push(Body::AgentSessionConfig(c.clone()));
        }
        if let Some(c) = &self.commands {
            out.push(Body::AgentCommands(c.clone()));
        }
        out.extend(self.always.iter().cloned().map(Body::AgentAlwaysAllowed));
        out
    }

    fn encode(&self) -> Vec<u8> {
        use prost::Message;
        let mut out = Vec::new();
        for body in self.bodies() {
            let ev = v1::Event {
                body: Some(body),
                ..Default::default()
            };
            out.extend(ev.encode_length_delimited_to_vec());
        }
        out
    }

    /// What `encode` wrote for `agent`; anything else in the file is left out.
    fn decode(mut bytes: &[u8], agent: &str) -> Self {
        use prost::Message;
        let mut kept = Self::default();
        while !bytes.is_empty() {
            let Ok(ev) = v1::Event::decode_length_delimited(&mut bytes) else {
                break;
            };
            match ev.body {
                Some(Body::AgentSessionOptions(o)) if o.agent_id == agent => kept.options = Some(o),
                Some(Body::AgentSessionConfig(c)) if c.agent_id == agent => kept.config = Some(c),
                Some(Body::AgentCommands(c)) if c.agent_id == agent => kept.commands = Some(c),
                Some(Body::AgentAlwaysAllowed(a))
                    if a.agent_id == agent && kept.always.len() < MAX_KEPT_ALWAYS =>
                {
                    kept.always.push(a);
                }
                _ => {}
            }
        }
        kept
    }
}

/// The largest report kept, encoded: the hub's own bound for a config or command list (`agora-hub` `MAX_CONFIG_BYTES`), so what is
/// put back is never more than a window could have been shown, and a write stays small. A larger report is not kept, and the one before
/// it is dropped, as it was replaced (as on the hub).
const MAX_KEPT_REPORT: usize = 64 * 1024;
/// A kept session file larger than this (three reports, the always answers, and the framing the file adds around each of them, about
/// 7 bytes a part: 256 is room for the 19 parts, ADR-0101, F2744) is not read.
const MAX_KEPT_BYTES: u64 = 3 * MAX_KEPT_REPORT as u64 + 256 + MAX_KEPT_ALWAYS as u64 * 1024;

/// The file a kept session of `agent` is written to, in the ledger's folder; `None` for an id that is not a plain node-made id.
fn kept_file(dir: &Path, agent: &str) -> Option<PathBuf> {
    (!agent.is_empty()
        && agent.len() <= 64
        && agent
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    .then(|| dir.join(format!("kept-{agent}.pb")))
}

fn remove_kept_file(path: &Path) -> bool {
    match std::fs::remove_file(path) {
        Ok(()) => true,
        Err(e) => e.kind() == io::ErrorKind::NotFound,
    }
}

/// Attempts each pending change under the write lock and returns the last change number in the snapshot. A failed write or removal
/// retains its mark for the next batch; a reader cannot recover an old report from a file whose removal failed.
fn write_kept_pending(state: &Mutex<State>, write: &Mutex<()>, dir: Option<&Path>) -> u64 {
    let _writing = write.lock().unwrap_or_else(|e| e.into_inner());
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let Some(dir) = dir else {
        let mut st = lock();
        st.kept_pending.clear();
        return st.kept_seq;
    };
    let (through, mut batch) = {
        let st = lock();
        let batch: Vec<_> = st
            .kept_pending
            .iter()
            .map(|(a, n)| (a.clone(), *n, st.kept.get(a).map(KeptSession::encode)))
            .collect();
        (st.kept_seq, batch)
    };
    batch.retain(|(agent, _, bytes)| {
        let Some(file) = kept_file(dir, agent) else {
            return true;
        };
        match bytes {
            Some(b) => agora_platform::write_private(&file, b).is_ok(),
            None => remove_kept_file(&file),
        }
    });
    let mut st = lock();
    for (agent, n, _) in batch {
        if st.kept_pending.get(&agent) == Some(&n) {
            st.kept_pending.remove(&agent);
        }
    }
    through
}

/// The writer retries when a newer change arrives while it is working. With no newer change it stops, leaving failures for the next
/// change or a clean flush, so a persistent I/O error does not keep the writer running.
fn kept_writer(state: &Mutex<State>, write: &Mutex<()>, dir: Option<&Path>) {
    loop {
        let through = write_kept_pending(state, write, dir);
        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
        if st.kept_seq == through {
            st.kept_writer = false;
            return;
        }
    }
}

/// What `body` changes in the kept sessions: the agent whose file must be written again (or removed), if any. A report may be recorded
/// before its agent's `AgentStarted` (the supervision tick records it while the control thread is still recording the start), so it is
/// kept without an entry, up to [`MAX_ENTRIES`] agents.
fn keep(st: &mut State, body: &Body, dir: Option<&Path>) -> Option<String> {
    use prost::Message;
    let room = |st: &State, id: &str| st.kept.contains_key(id) || st.kept.len() < MAX_ENTRIES;
    // What is kept of a report: itself, or nothing when it is too large.
    fn fit<M: Message + Clone>(m: &M) -> Option<M> {
        (m.encoded_len() <= MAX_KEPT_REPORT).then(|| m.clone())
    }
    match body {
        Body::AgentSessionOptions(o) if room(st, &o.agent_id) => {
            let k = st.kept.entry(o.agent_id.clone()).or_default();
            let next = fit(o);
            (k.options != next).then(|| {
                k.options = next;
                o.agent_id.clone()
            })
        }
        Body::AgentSessionConfig(c) if room(st, &c.agent_id) => {
            let k = st.kept.entry(c.agent_id.clone()).or_default();
            let next = fit(c);
            (k.config != next).then(|| {
                k.config = next;
                c.agent_id.clone()
            })
        }
        // ADR-0101: an always answer the agent's process now holds (an announcement's repeat of one is not learned here). Bounded,
        // newest kept, never twice.
        Body::AgentAlwaysAllowed(a) if room(st, &a.agent_id) && a.encoded_len() <= 1024 => {
            let k = st.kept.entry(a.agent_id.clone()).or_default();
            if k.always.iter().any(|x| x.approval_id == a.approval_id) {
                return None;
            }
            if k.always.len() == MAX_KEPT_ALWAYS {
                k.always.remove(0);
            }
            k.always.push(a.clone());
            Some(a.agent_id.clone())
        }
        Body::AgentCommands(c) if room(st, &c.agent_id) => {
            let k = st.kept.entry(c.agent_id.clone()).or_default();
            let next = fit(c);
            (k.commands != next).then(|| {
                k.commands = next;
                c.agent_id.clone()
            })
        }
        // A new process of an agent that runs (a restart after a crash, recorded by the tick before the new process can report)
        // reports its own. A first start keeps what was reported before it; a resume follows an end or an interruption, which already
        // removed the old one, and keeps what the new process may have reported before its start was recorded.
        Body::AgentStarted(v1::AgentStarted { agent_id, .. })
            if st
                .entries
                .get(agent_id)
                .is_some_and(|e| !e.ended && !e.interrupted()) =>
        {
            drop_kept(st, agent_id, dir)
        }
        // An agent that ended or was interrupted has none to keep. The file goes too when only the file has it (a ledger opened by a
        // later node has not read it).
        // t-18809: one that runs on in its keeper keeps it for the start that takes it up; its resume, should it end before, drops it
        // ([`Ledger::drop_kept_session`]).
        Body::AgentInterrupted(i) if i.kept == v1::KeptThroughRestart::Yes as i32 => None,
        Body::AgentExited(v1::AgentExited { agent_id, .. })
        | Body::AgentInterrupted(v1::AgentInterrupted { agent_id, .. }) => {
            drop_kept(st, agent_id, dir)
        }
        _ => None,
    }
}

/// Drops what is kept of `agent`; the agent when its file must go too: it was kept, a write of it is pending, or its file is on disk
/// (looked at under the state lock, so no reader can bring the file back in between). An agent with nothing kept anywhere (a terminal
/// agent) needs no writer.
fn drop_kept(st: &mut State, agent: &str, dir: Option<&Path>) -> Option<String> {
    let had = st.kept.remove(agent).is_some() || st.kept_pending.contains_key(agent);
    let on_disk = || {
        dir.and_then(|d| kept_file(d, agent))
            .is_some_and(|f| f.exists())
    };
    (had || on_disk()).then(|| agent.to_string())
}

/// See the module documentation. Every method takes the ledger's own lock alone and never another one while holding it.
pub struct Ledger {
    /// `None`: kept in memory only (tests, a node without a data folder).
    path: Option<PathBuf>,
    /// See [`Self::knows_all`].
    whole: bool,
    /// t-19518: not whole, and the machine was not surely restarted since the loss was found: an agent it forgot may still run.
    may_forget: Arc<std::sync::atomic::AtomicBool>,
    /// Opened with no ledger and no sign that there was one.
    new_home: bool,
    state: Arc<Mutex<State>>,
    /// Held through a whole write (snapshot, temporary file, rename): two writers never share the temporary file, and the newer
    /// snapshot is always the one left on disk. Taken before `state`, never after it.
    write: Arc<Mutex<()>>,
}

fn field(v: &Value, k: &str) -> String {
    v.get(k)
        .and_then(Value::as_str)
        .filter(|s| s.len() <= MAX_FIELD && !s.contains('\0'))
        .unwrap_or_default()
        .to_string()
}

/// t-6584 step 5: [`Entry::confined_by`] for a run the Linux confinement step started through the holder.
pub const CONFINED_BY_STEP: &str = "step";

/// t-6584 step 7: [`Entry::confined_by`] for a run the macOS holder started from the node's Seatbelt argv. A node writes the word of its
/// own system ([`agora_platform::CONFINED_BY`]) and takes up only that word as confined; the other counts as unconfined. A reader from
/// before this word reads it as no record (it reads only `step`), so a run it takes up is unconfined to it: the strict side.
pub const CONFINED_BY_SEATBELT: &str = "seatbelt";

/// ADR-0118 Amendment D: the fork pair as written, both ids safe on a command line, or neither.
fn fork_pair(v: &Value) -> (String, String) {
    pair_of(v, "fork_session", "fork_of")
}

/// A pair of ids as written under `session` and `of`, both safe on a command line and not the same, or neither.
fn pair_of(v: &Value, session: &str, of: &str) -> (String, String) {
    let (session, of) = (field(v, session), field(v, of));
    if crate::session_files::argv_safe(&session)
        && crate::session_files::argv_safe(&of)
        && session != of
    {
        (session, of)
    } else {
        (String::new(), String::new())
    }
}

/// A Git file path as a node writes them: absolute, in a folder named `git-config`, named `agent-` and more. Where exactly is checked
/// when the file is taken over ([`crate::gitconfig::LaunchFile::take_over`]); anything else is not kept.
fn git_config_named(path: &str) -> bool {
    let p = Path::new(path);
    p.is_absolute()
        && p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("agent-"))
        && p.parent()
            .and_then(Path::file_name)
            .is_some_and(|n| n == "git-config")
}

/// A confinement level as the node writes it (`off`, `worktree`, `worktree-offline`); anything else is not known.
fn level_word(v: &Value, k: &str) -> Option<String> {
    v.get(k)
        .and_then(Value::as_str)
        .filter(|w| matches!(*w, "off" | "worktree" | "worktree-offline"))
        .map(str::to_string)
}

/// t-6584 step 5: how [`Ledger::set_held_confinement`] writes `held`: `confined_by`, `namespaced` and a Git file named as the node
/// names them (anything else is not kept).
fn held_record(held: Option<(bool, Option<&Path>)>) -> (String, bool, String) {
    match held {
        Some((ns, git)) => (
            agora_platform::CONFINED_BY.to_string(),
            ns,
            git.and_then(Path::to_str)
                .filter(|p| git_config_named(p))
                .unwrap_or_default()
                .to_string(),
        ),
        None => (String::new(), false, String::new()),
    }
}

/// ADR-0093: an adapter's session and capabilities as the file is read back: a value that would read back empty or cut is not written
/// at all (an empty session makes the next node end the agent instead of taking it up with something it was never told).
fn adapter_bounded<'a>(session: &'a str, capabilities: &'a [String]) -> (&'a str, &'a [String]) {
    if session.len() <= ADAPTER_SESSION_MAX
        && capabilities.len() <= ADAPTER_CAPS_MAX
        && capabilities.iter().all(|c| c.len() <= ADAPTER_CAP_MAX)
    {
        (session, capabilities)
    } else {
        ("", &[])
    }
}

/// t-9709: what [`Ledger::record_held_adapter`] writes, from one supervisor snapshot.
#[derive(Debug, Clone)]
pub struct HeldAdapterRecord<'a> {
    /// The run of the snapshot, derived from `process` (a held run's id is its process's, ADR-0109).
    pub run: [u8; 16],
    pub holder: (u32, u64),
    pub process: agora_platform::ProcessIdentity,
    pub since_ms: u64,
    pub session: &'a str,
    pub capabilities: &'a [String],
    pub launched_level: Option<&'a str>,
    pub next_level: &'a str,
    pub held: Option<(bool, Option<&'a Path>)>,
}

impl Entry {
    /// t-13860: what the supervision tick writes of a held terminal agent (`record_running`, `record_new_processes`), as its start saw it.
    fn held_start(&mut self, s: crate::supervisor::HeldTerminalStart) {
        (self.holder_pid, self.holder_started) = s.holder;
        self.pid = s.process.pid;
        self.process_group = s.process.group;
        self.process_started = s.process.started;
        self.process_boot = bounded(&s.process.boot);
        self.process_name = bounded(&s.process.name);
        self.process_since_ms = s.since_ms;
        self.host_protocol = 0;
        if let Some(level) = s.launched_level {
            self.confinement = Some(level.to_string());
        }
        self.confinement_next = Some(s.next_level.to_string());
        (self.confined_by, self.namespaced, self.git_config) =
            held_record(s.held.as_ref().map(|(ns, git)| (*ns, git.as_deref())));
        self.kept_job = crate::kept::KeptJobName::default();
        if let (Some(job), true) = (s.kept_job, s.held.is_some()) {
            self.confined_by = agora_platform::CONFINED_BY_TOKEN.to_string();
            self.kept_job = job;
        }
        // ADR-0170: as `Ledger::set_start_grant_project` writes it.
        if !self.start_grant_id.is_empty() {
            self.start_grant_project = bounded(&s.grant_project);
        }
        // t-574: as [`Ledger::set_account`] writes it; one not known leaves what is there.
        if s.account.is_some() {
            self.account = s.account;
        }
    }
}

/// t-13632: whether the entry names a run other than `run`. An entry with no run (a node from before wrote it, and a take-up does not
/// add one) is not known to be another's: what the loop sees of the agent is still written to it.
fn of_other_run(e: &Entry, run: Option<[u8; 16]>) -> bool {
    run.is_some() && e.run.is_some() && e.run != run
}

fn number(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

/// A run id as the ledger writes it: 32 lowercase hex digits.
pub(crate) fn run_hex(run: &[u8; 16]) -> String {
    run.iter().map(|b| format!("{b:02x}")).collect()
}

/// A run id [`run_hex`] wrote; anything else is not known.
pub(crate) fn hex_run(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut run = [0u8; 16];
    for (i, byte) in run.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(run)
}

fn flag(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

/// ADR-0122 decision 7: how many of a run's shared items the ledger keeps (as many as the hub shows).
pub const MAX_KEPT_SHARED: usize = 32;

/// A shared item reference worth keeping: a name the shared rules allow and a hash of at most 128 visible ASCII characters.
fn shared_ref_ok(name: &str, hash: &str) -> bool {
    agora_protocol::share::valid_name(name, agora_protocol::share::MAX_NAME)
        && !hash.is_empty()
        && hash.len() <= 128
        && hash.bytes().all(|b| b.is_ascii_graphic())
}

/// ADR-0122 Amendment B decision 7: why an item was not given, worth keeping: a reason word of at most 64 lowercase letters, digits,
/// `_` and `.`, as `share.refused` reasons are (the hub keeps no other).
fn not_given_code_ok(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 64
        && code
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
}

fn bounded(s: &str) -> String {
    if s.len() <= MAX_FIELD && !s.contains('\0') {
        s.to_string()
    } else {
        String::new()
    }
}

impl Entry {
    /// The project the node recorded for this agent when it started it, as a [`agora_core::ProjectId`] again: a Git identity
    /// (`host/path#root`, `#root`) or a portable one (`id:…`), only when it prints back as the same project. `None` for anything else
    /// (a folder identity, an empty or foreign id). The ledger is the node's own and owner-only, written before the agent ran.
    pub fn recorded_project(&self) -> Option<agora_core::ProjectId> {
        let id = self.project_id.as_str();
        let parsed = if let Some(uuid) = id.strip_prefix("id:") {
            agora_core::ProjectId::portable(uuid).ok()?
        } else {
            let (remote, root) = id.rsplit_once('#')?;
            // A remote is kept as `host/path`; any scheme puts it back through the same normalisation.
            let remote = (!remote.is_empty()).then(|| format!("https://{remote}"));
            agora_core::ProjectId::new(remote.as_deref(), root).ok()?
        };
        agora_core::same_project(&parsed.to_string(), id).then_some(parsed)
    }

    fn is_in(&self, folder: &Path, project: &str) -> bool {
        Path::new(&self.folder) == folder && agora_core::same_project(&self.project_id, project)
    }

    fn to_json(&self) -> Value {
        let mut v = self.to_json_base();
        // Keep the normal entry within its existing byte budget.
        if let Some(o) = v.as_object_mut() {
            if self.session_mismatch {
                o.insert("session_mismatch".into(), json!(true));
            }
            if !self.prior_prompts.is_empty() {
                o.insert("prior_prompts".into(), json!(self.prior_prompts));
            }
            if !self.prompt_revision.is_empty() {
                o.insert("prompt_revision".into(), json!(self.prompt_revision));
            }
            // ADR-0118 Amendment D: only for a run the node forked, so every other entry stays as long as before.
            if !self.fork_of.is_empty() {
                o.insert("fork_session".into(), json!(self.fork_session));
                o.insert("fork_of".into(), json!(self.fork_of));
            }
            // t-12337: only while the held conversation moved.
            if !self.moved_session.is_empty() {
                o.insert("moved_session".into(), json!(self.moved_session));
                o.insert("moved_of".into(), json!(self.moved_of));
            }
            // t-10311: only while a forked launch is not yet confirmed by the run it started.
            if !self.launch_fork.is_empty() {
                o.insert("launch_fork".into(), json!(self.launch_fork));
                o.insert("launch_fork_of".into(), json!(self.launch_fork_of));
            }
            if let Some(reason) = self.resume_permission_reason {
                o.insert("resume_permission_reason".into(), json!(reason));
            }
        }
        // t-14149: only while a stop that was asked for is not done, for the same reason.
        if let (true, Some(o)) = (self.stop_asked, v.as_object_mut()) {
            o.insert("stop_asked".into(), json!(true));
        }
        if let (false, Some(o)) = (self.folder_numbers.is_empty(), v.as_object_mut()) {
            o.insert("folder_numbers".into(), json!(self.folder_numbers));
        }
        if let (true, Some(o)) = (self.from_copy, v.as_object_mut()) {
            o.insert("from_copy".into(), json!(true));
        }
        if let (true, Some(o)) = (self.state_late, v.as_object_mut()) {
            o.insert("state_late".into(), json!(true));
        }
        // ADR-0210: only for a paused agent, for the same reason.
        if let (Some(p), Some(o)) = (&self.pause, v.as_object_mut()) {
            o.insert("pause_id".into(), json!(p.id));
            o.insert("pause_go_on".into(), json!(p.go_on));
            o.insert("pause_busy".into(), json!(p.busy));
            o.insert("pause_boot".into(), json!(p.boot));
            if !p.code.is_empty() {
                o.insert("pause_code".into(), json!(p.code));
            }
        }
        // t-6322: only for an ended run, and only for a start that said its run, for the same reason (the file's budget).
        if let (false, Some(o)) = (self.end.is_empty(), v.as_object_mut()) {
            o.insert("end".into(), json!(self.end));
        }
        if let (Some(run), Some(o)) = (self.run, v.as_object_mut()) {
            o.insert("run".into(), json!(run_hex(&run)));
        }
        // ADR-0170: only for an agent a start grant started, so every other entry stays as long as before (the file's budget).
        if let (false, Some(o)) = (self.start_grant_id.is_empty(), v.as_object_mut()) {
            o.insert("start_grant_id".into(), json!(self.start_grant_id));
        }
        if let (false, Some(o)) = (self.start_grant_project.is_empty(), v.as_object_mut()) {
            o.insert(
                "start_grant_project".into(),
                json!(self.start_grant_project),
            );
        }
        // t-5916: only for an agent another agent started, for the same reason.
        if let (Some(r), Some(o)) = (self.parent_run, v.as_object_mut()) {
            o.insert("parent_run".into(), json!(run_hex(&r)));
        }
        // t-6584 step 5: only for a run the holder confined, for the same reason. A reader from before ignores these keys, and one
        // that writes the entry again drops them: the run then counts as unconfined at the next take-up, the strict side.
        if let (false, Some(o)) = (self.confined_by.is_empty(), v.as_object_mut()) {
            o.insert("confined_by".into(), json!(self.confined_by));
            o.insert("namespaced".into(), json!(self.namespaced));
            if !self.git_config.is_empty() {
                o.insert("git_config".into(), json!(self.git_config));
            }
        }
        // t-11636 slice 4b: a kept start's job; slice 5c: also one that counts as unconfined, without the word, for the sweep.
        if let (false, Some(o)) = (self.kept_job.is_empty(), v.as_object_mut()) {
            o.insert("kept_job".into(), json!(self.kept_job.as_str()));
        }
        // t-12464: only for a run in host mode, for the same reason.
        if let (true, Some(o)) = (self.host_protocol != 0, v.as_object_mut()) {
            o.insert("host_protocol".into(), json!(self.host_protocol));
        }
        // t-9709: only for a kept adapter session, for the same reason. One that did not read stays one that does not read.
        if let Some(o) = v.as_object_mut() {
            match self.adapter_run {
                AdapterRun::Absent => {}
                AdapterRun::Bound(r) => {
                    o.insert("adapter_run".into(), json!(run_hex(&r)));
                }
                AdapterRun::Malformed => {
                    o.insert("adapter_run".into(), json!(""));
                }
            }
        }
        // t-6413: only while it was resumed for mail within the hour, for the same reason.
        if let (false, Some(o)) = (self.mail_resumes_ms.is_empty(), v.as_object_mut()) {
            o.insert("mail_resumes_ms".into(), json!(self.mail_resumes_ms));
        }
        v
    }

    fn to_json_base(&self) -> Value {
        json!({
            "agent_id": self.agent_id,
            "kind": self.kind,
            "project_id": self.project_id,
            "folder": self.folder,
            "directory": self.directory,
            "managed_worktree": self.managed_worktree,
            "git_root": self.git_root,
            "branch": self.branch,
            "parent_agent_id": self.parent_agent_id,
            "parent_node_id": self.parent_node_id,
            "parent_node_agent_id": self.parent_node_agent_id,
            "session_id": self.session_id,
            "launch_options": self.launch_options,
            "skips_permissions": self.skips_permissions,
            "launch_settings": self.launch_settings,
            "shared_items": self.shared_items,
            "shared_not_given": self.shared_not_given,
            "started_at_ms": self.started_at_ms,
            "updated_at_ms": self.updated_at_ms,
            "last_state": self.last_state,
            "ended": self.ended,
            "interrupted_at_ms": self.interrupted_at_ms,
            "pid": self.pid,
            "process_group": self.process_group,
            "process_started": self.process_started,
            "process_boot": self.process_boot,
            "process_name": self.process_name,
            "process_since_ms": self.process_since_ms,
            "auto_resumed_at_ms": self.auto_resumed_at_ms,
            "continue_sent_ms": self.continue_sent_ms,
            "holder_pid": self.holder_pid,
            "holder_started": self.holder_started,
            "adapter_session": self.adapter_session,
            "adapter_capabilities": self.adapter_capabilities,
            "account": self.account,
            "confinement": self.confinement,
            "confinement_next": self.confinement_next,
            "picked": self.picked,
            "first_run": self.first_run.map(|r| run_hex(&r)),
        })
    }

    fn from_json(v: &Value) -> Option<Self> {
        let e = Self {
            agent_id: field(v, "agent_id"),
            kind: field(v, "kind"),
            project_id: field(v, "project_id"),
            folder: field(v, "folder"),
            directory: flag(v, "directory"),
            managed_worktree: flag(v, "managed_worktree"),
            git_root: field(v, "git_root"),
            branch: field(v, "branch"),
            parent_agent_id: field(v, "parent_agent_id"),
            parent_node_id: field(v, "parent_node_id"),
            parent_node_agent_id: field(v, "parent_node_agent_id"),
            stop_asked: flag(v, "stop_asked"),
            folder_numbers: field(v, "folder_numbers"),
            from_copy: flag(v, "from_copy"),
            state_late: flag(v, "state_late"),
            not_brought_back: None,
            pause: Pause::from_json(v),
            start_grant_id: field(v, "start_grant_id"),
            start_grant_project: field(v, "start_grant_project"),
            parent_run: v
                .get("parent_run")
                .and_then(Value::as_str)
                .and_then(hex_run),
            // A file someone else wrote must not put an option on the agent's command line: such an id is dropped and the agent
            // is offered Start again only.
            session_id: Some(field(v, "session_id"))
                .filter(|s| crate::session_files::argv_safe(s))
                .unwrap_or_default(),
            launch_options: v
                .get("launch_options")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .filter(|s| s.len() <= 200)
                        .take(32)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
            skips_permissions: flag(v, "skips_permissions"),
            resume_permission_reason: v
                .get("resume_permission_reason")
                .and_then(Value::as_str)
                .and_then(crate::launch_options::permission_resume_reason),
            launch_settings: v
                .get("launch_settings")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|p| match p.as_array().map(Vec::as_slice) {
                            Some([Value::String(id), Value::String(value)])
                                if id.len() <= 32 && value.len() <= 64 =>
                            {
                                Some((id.clone(), value.clone()))
                            }
                            _ => None,
                        })
                        .take(8)
                        .collect()
                })
                .unwrap_or_default(),
            shared_items: v
                .get("shared_items")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|p| match p.as_array().map(Vec::as_slice) {
                            Some([Value::String(name), Value::String(hash)])
                                if shared_ref_ok(name, hash) =>
                            {
                                Some((name.clone(), hash.clone()))
                            }
                            _ => None,
                        })
                        .take(MAX_KEPT_SHARED)
                        .collect()
                })
                .unwrap_or_default(),
            shared_not_given: v
                .get("shared_not_given")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|p| match p.as_array().map(Vec::as_slice) {
                            Some(
                                [Value::String(name), Value::String(hash), Value::String(why)],
                            ) if shared_ref_ok(name, hash) && not_given_code_ok(why) => {
                                Some((name.clone(), hash.clone(), why.clone()))
                            }
                            _ => None,
                        })
                        .take(MAX_KEPT_SHARED)
                        .collect()
                })
                .unwrap_or_default(),
            started_at_ms: number(v, "started_at_ms"),
            updated_at_ms: number(v, "updated_at_ms"),
            last_state: field(v, "last_state"),
            ended: flag(v, "ended"),
            // Only the words this node writes; anything else (or a file from before) is not known.
            end: Some(field(v, "end"))
                .filter(|w| {
                    w == END_SELF || w == END_REQUEST || w == END_RESUME_FAILED || w == END_SESSION
                })
                .unwrap_or_default(),
            interrupted_at_ms: number(v, "interrupted_at_ms"),
            pid: u32::try_from(number(v, "pid")).unwrap_or(0),
            process_group: u32::try_from(number(v, "process_group")).unwrap_or(0),
            process_started: number(v, "process_started"),
            process_boot: field(v, "process_boot"),
            process_name: field(v, "process_name"),
            process_since_ms: number(v, "process_since_ms"),
            host_protocol: u32::try_from(number(v, "host_protocol")).unwrap_or(0),
            auto_resumed_at_ms: number(v, "auto_resumed_at_ms"),
            mail_resumes_ms: v
                .get("mail_resumes_ms")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_u64)
                        .take(crate::mail_resume::PER_AGENT)
                        .collect()
                })
                .unwrap_or_default(),
            continue_sent_ms: number(v, "continue_sent_ms"),
            holder_pid: u32::try_from(number(v, "holder_pid")).unwrap_or(0),
            holder_started: number(v, "holder_started"),
            adapter_session: Some(field(v, "adapter_session"))
                .filter(|s| s.len() <= ADAPTER_SESSION_MAX)
                .unwrap_or_default(),
            adapter_capabilities: v
                .get("adapter_capabilities")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .filter(|s| s.len() <= ADAPTER_CAP_MAX)
                        .take(ADAPTER_CAPS_MAX)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
            adapter_run: match v.get("adapter_run") {
                None => AdapterRun::Absent,
                Some(r) => r
                    .as_str()
                    .and_then(hex_run)
                    .map_or(AdapterRun::Malformed, AdapterRun::Bound),
            },
            // An account id as the node makes them (`acct-` and 16 hex digits) or empty; anything else is not known.
            account: v
                .get("account")
                .and_then(Value::as_str)
                .filter(|a| a.is_empty() || crate::accounts::is_account_id(a))
                .map(str::to_string),
            confinement: level_word(v, "confinement"),
            confinement_next: level_word(v, "confinement_next"),
            confined_by: v
                .get("confined_by")
                .and_then(Value::as_str)
                .filter(|w| {
                    matches!(*w, CONFINED_BY_STEP | CONFINED_BY_SEATBELT)
                        || *w == agora_platform::CONFINED_BY_TOKEN
                })
                .map(str::to_string)
                .unwrap_or_default(),
            namespaced: flag(v, "namespaced"),
            git_config: Some(field(v, "git_config"))
                .filter(|p| git_config_named(p))
                .unwrap_or_default(),
            kept_job: v
                .get("kept_job")
                .and_then(Value::as_str)
                .and_then(crate::kept::KeptJobName::new)
                .unwrap_or_default(),
            picked: flag(v, "picked"),
            session_mismatch: flag(v, "session_mismatch"),
            // ADR-0118 Amendment D: both ids go on a command line at a resume, so both must be safe there, or neither is kept.
            fork_session: fork_pair(v).0,
            fork_of: fork_pair(v).1,
            launch_fork: pair_of(v, "launch_fork", "launch_fork_of").0,
            launch_fork_of: pair_of(v, "launch_fork", "launch_fork_of").1,
            moved_session: pair_of(v, "moved_session", "moved_of").0,
            moved_of: pair_of(v, "moved_session", "moved_of").1,
            prompt_revision: field(v, "prompt_revision"),
            prior_prompts: v
                .get("prior_prompts")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .take(16)
                .filter_map(|pair| {
                    let session = pair.get(0)?.as_str()?;
                    let revision = pair.get(1)?.as_str()?;
                    (crate::session_files::argv_safe(session)
                        && revision.len() == 64
                        && revision.bytes().all(|b| b.is_ascii_hexdigit()))
                    .then(|| (session.to_owned(), revision.to_owned()))
                })
                .collect(),
            first_run: v.get("first_run").and_then(Value::as_str).and_then(hex_run),
            run: v.get("run").and_then(Value::as_str).and_then(hex_run),
        };
        (!e.agent_id.is_empty() && !e.kind.is_empty()).then_some(e)
    }

    /// ADR-0118 Amendment D: the id the held session was forked from, while the held session is still the one the node forked
    /// (a session switch since, ADR-0118 Amendment B, leaves the pair behind it).
    pub fn fork_of(&self) -> Option<&str> {
        (!self.fork_of.is_empty()
            && self.fork_session == self.session_id
            && self.fork_of != self.fork_session)
            .then_some(self.fork_of.as_str())
    }

    /// t-12337: the conversation the held one moved to, while the held id is still the one it moved from: what a resume of the held id
    /// continues instead.
    pub fn moved_of_held(&self) -> Option<&str> {
        (!self.moved_session.is_empty()
            && self.moved_of == self.session_id
            && self.moved_session != self.session_id)
            .then_some(self.moved_session.as_str())
    }

    /// t-10311: the id a forked resume or restart of the held session was launched under, while the held session is still the one it
    /// forked (the run's own record, the tick's, would have moved it): what a node taking that run up accepts from the run's reports.
    pub fn launch_fork_of_held(&self) -> Option<&str> {
        (!self.launch_fork.is_empty()
            && self.launch_fork_of == self.session_id
            && self.launch_fork != self.session_id)
            .then_some(self.launch_fork.as_str())
    }

    /// When it stops being offered or kept.
    fn last_touched(&self) -> u64 {
        self.updated_at_ms
            .max(self.started_at_ms)
            .max(self.interrupted_at_ms)
    }

    pub fn interrupted(&self) -> bool {
        !self.ended && self.interrupted_at_ms != 0
    }

    /// Only a person may bring it back, never the node by itself (its own resume at a start, a resume for mail): its last state may
    /// not have been written (ADR-0060 Amendment D), or its end came just before the session's end (t-15523, [`END_SESSION`]).
    pub fn never_by_itself(&self) -> bool {
        self.state_late || self.end == END_SESSION
    }

    /// ADR-0210: the pause that stopped this agent, while it waits to go on: its process has ended as the pause asked.
    pub fn paused(&self) -> Option<&Pause> {
        self.pause
            .as_ref()
            .filter(|_| self.ended && self.end == END_REQUEST)
    }

    /// When it ended, for what a clean-up may take after that (its folder, its saved conversation). `None` while it runs, waits for
    /// Resume, or is paused (ADR-0210): it goes on with both.
    pub fn ended_for_good(&self) -> Option<u64> {
        (self.ended && self.paused().is_none()).then_some(self.updated_at_ms)
    }

    /// Whether it is still kept at `now_ms`: [`KEEP_MS`] from its last change, and a paused one until a person says otherwise.
    fn kept_at(&self, now_ms: u64) -> bool {
        self.pause.is_some() || now_ms.saturating_sub(self.last_touched()) <= KEEP_MS
    }

    /// Forgets the process it ran as (its exit, or a crash whose restart waits), so a next start never takes another process for it.
    fn clear_process(&mut self) {
        (self.pid, self.process_group, self.process_started) = (0, 0, 0);
        self.process_since_ms = 0;
        self.host_protocol = 0;
        self.process_boot.clear();
        self.process_name.clear();
    }

    /// ADR-0060: the `AgentInterrupted` the node says for this entry, the one builder for the event announced to the hub and the row
    /// `agent.list` gives (ADR-0107), so the two never differ. `resumable`: [`Supervisor::offers_resume`](crate::supervisor::Supervisor::offers_resume).
    /// Reads whether its process still runs (a look at the system): callers build it outside the supervisor's lock.
    pub fn interrupted_event(&self, resumable: bool) -> v1::AgentInterrupted {
        // ADR-0205: only about this interruption, and not once a person stopped what was left of it.
        let (not_brought_back, not_brought_back_code) = self
            .not_brought_back
            .as_ref()
            .filter(|(at, _)| *at == self.interrupted_at_ms && !self.stop_asked)
            .map(|(_, why)| why.said())
            .unwrap_or_default();
        let still_running = self.still_running();
        v1::AgentInterrupted {
            agent_id: self.agent_id.clone(),
            kind: self.kind.clone(),
            project_id: self.project_id.clone(),
            folder: self.folder.clone(),
            parent_agent_id: self.parent_agent_id.clone(),
            resumable,
            started_at_ms: self.started_at_ms,
            interrupted_at_ms: self.interrupted_at_ms,
            last_state: proto_state(&self.last_state) as i32,
            still_running,
            parent_node_id: self.parent_node_id.clone(),
            parent_node_agent_id: self.parent_node_agent_id.clone(),
            not_brought_back,
            not_brought_back_code,
            kept: crate::launch_options::kept_word(
                (still_running && self.keeper_runs()).then_some(true),
            ),
        }
    }

    /// ADR-0202 decision 3: the holder the agent was in runs on, so the agent does too and the next start of this node takes it up.
    fn keeper_runs(&self) -> bool {
        self.holder_pid > 1
            && self.holder_started != 0
            && agora_platform::process_start_time(self.holder_pid) == Some(self.holder_started)
    }

    /// t-18809: this node's start could not take it up, as its keeper said nothing, and it runs on there: the next start takes it up, and
    /// needs what its run keeps in the data folder. Not one whose stop was asked for, and not one without a keeper, which no start can
    /// take up.
    fn waits_for_next_start(&self) -> bool {
        self.still_running() && !self.stop_asked && self.keeper_runs()
    }

    /// The process it ran as, when one was recorded.
    pub fn process(&self) -> Option<agora_platform::ProcessIdentity> {
        (self.pid > 1 && self.process_started != 0).then(|| agora_platform::ProcessIdentity {
            pid: self.pid,
            group: self.process_group,
            started: self.process_started,
            boot: self.process_boot.clone(),
            name: self.process_name.clone(),
        })
    }

    /// ADR-0060: its process outlived the node that started it (a node killed with `kill -9`: terminal agents lead their own
    /// process group and do not die with it) and still runs: the same pid with the same start time. Not its name, which a launcher that
    /// hands over to the agent's program changes after it was written down.
    pub fn still_running(&self) -> bool {
        self.interrupted()
            && self.process().is_some_and(|p| {
                matches!(
                    crate::spawn_record::runs_as(&p, &agora_platform::process_identity),
                    Ok(Some(_))
                )
            })
    }

    /// Whether the process it ran as is surely gone: no process has its number, or another one does. `false` when the ledger knows no
    /// process of it, or the system does not say (no access).
    pub fn process_gone(&self) -> bool {
        self.process()
            .is_some_and(|was| match agora_platform::process_identity(was.pid) {
                Ok(now) => !crate::spawn_record::same_process(&was, &now),
                Err(e) => {
                    e.kind() == io::ErrorKind::NotFound || !agora_platform::process_exists(was.pid)
                }
            })
    }

    /// t-13472: this node did not take it up, and it still runs as process `pid` in the holder `(pid, start time)` it was recorded in.
    pub fn left_in(&self, holder: (u32, u64), pid: u32) -> bool {
        (self.holder_pid, self.holder_started) == holder && self.pid == pid && self.still_running()
    }
}

/// The number in a node's agent id (`agent-7` is 7).
pub(crate) fn id_number(id: &str) -> Option<u64> {
    id.strip_prefix("agent-")?.parse().ok()
}

fn state_word(s: i32) -> &'static str {
    match v1::AgentState::try_from(s) {
        Ok(v1::AgentState::Working) => "working",
        Ok(v1::AgentState::Blocked) => "blocked",
        Ok(v1::AgentState::Idle) => "idle",
        Ok(v1::AgentState::Done) => "done",
        _ => "unknown",
    }
}

/// The protocol state for a word [`Ledger`] wrote.
pub fn proto_state(word: &str) -> v1::AgentState {
    match word {
        "working" => v1::AgentState::Working,
        "blocked" => v1::AgentState::Blocked,
        "idle" => v1::AgentState::Idle,
        "done" => v1::AgentState::Done,
        _ => v1::AgentState::Unspecified,
    }
}

/// The entries of the ledger in `data_dir` as last written, read without changing anything: `agora workspaces` (ADR-0064) reads it
/// while the node may run. No ledger yet: none. A file that is not a ledger is an error (nothing can be said of who is where).
pub fn read_entries(data_dir: &Path) -> io::Result<Vec<Entry>> {
    let path = data_dir.join(LEDGER_DIR).join(LEDGER_FILE);
    let bytes = match agora_platform::read_small_regular_file_no_follow(&path, MAX_FILE_BYTES) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let v = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .filter(|v| number(v, "version") == VERSION)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
    Ok(v.get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Entry::from_json)
        .collect())
}

/// What a file of the ledger's folder holds: `None` when it was read and is not a ledger. One that cannot be read now (a disk error, no
/// permission) is an error, and so is a missing one.
fn read_ledger(path: &Path) -> io::Result<Option<Value>> {
    if std::fs::metadata(path)?.len() > MAX_FILE_BYTES {
        return Ok(None);
    }
    Ok(serde_json::from_slice::<Value>(&std::fs::read(path)?)
        .ok()
        .filter(|v| number(v, "version") == VERSION))
}

/// Whether `data_dir`'s ledger is there and is not one, so the next start sets it aside ([`Ledger::open`]). One that cannot be read now
/// is not said to be broken. For the doctor.
pub(crate) fn broken(data_dir: &Path) -> Option<PathBuf> {
    let path = data_dir.join(LEDGER_DIR).join(LEDGER_FILE);
    matches!(read_ledger(&path), Ok(None)).then_some(path)
}

/// A boot of this system before this one, as [`agora_platform::boot_id`] writes them; `None` where it cannot say this one.
#[cfg(test)]
pub(crate) fn earlier_boot() -> Option<String> {
    let now = agora_platform::boot_id()?;
    let (system, value) = now.split_once(':')?;
    let value = match value.parse::<u32>() {
        Ok(n) => n.checked_sub(1)?.to_string(),
        Err(_) => "0b1f3c52-9f0e-4c55-8d2a-3e6f0a7c1d11".into(),
    };
    Some(format!("{system}:{value}"))
}

/// Takes in what `v` holds; whether every row of it was read, and none is known to be missing.
fn take_in(state: &mut State, v: &Value) -> bool {
    state.next_id = state.next_id.max(number(v, "next_id"));
    state.partial |= flag(v, "partial");
    state.lost_boot = field(v, "lost_boot");
    let rows = v.get("entries").and_then(Value::as_array);
    for e in rows.into_iter().flatten().filter_map(Entry::from_json) {
        state.entries.insert(e.agent_id.clone(), e);
    }
    !state.partial && rows.is_some_and(|rows| rows.len() == state.entries.len())
}

impl Ledger {
    pub(crate) fn data_dir(&self) -> Option<&Path> {
        // The ledger lives under a private subdirectory of the node's data directory.
        self.path.as_deref()?.parent()?.parent()
    }

    /// A ledger that never touches the disk.
    pub fn in_memory() -> Self {
        Self {
            path: None,
            whole: false,
            may_forget: Arc::default(),
            new_home: false,
            state: Arc::new(Mutex::new(State {
                next_id: 1,
                ..State::default()
            })),
            write: Arc::new(Mutex::new(())),
        }
    }

    /// Opens the ledger in `data_dir` (made owner-only), as the node starts. Every entry that had not ended was running when the
    /// node last stopped: it is interrupted from `now_ms` on. At most [`MAX_ENTRIES`]
    /// are kept; those older than [`KEEP_MS`] go once the clock may be trusted ([`Self::tick`]), so never at the start itself. A file
    /// that cannot be read as a ledger is set aside (renamed, never deleted) and a new one starts, from the second copy when there is one
    /// (ADR-0079 Amendment A), as it does when the ledger is missing.
    pub fn open(data_dir: &Path, now_ms: u64) -> io::Result<Self> {
        let dir = data_dir.join(LEDGER_DIR);
        std::fs::create_dir_all(&dir)?;
        agora_platform::restrict_to_owner(&dir)?;
        let path = dir.join(LEDGER_FILE);
        let mut state = State {
            next_id: 1,
            ..State::default()
        };
        let mut complete = false;
        let aside = format!("{LEDGER_FILE}.unreadable-");
        let mut lost = false;
        // No ledger and no sign that there was one: a new home, unless a keeper runs there ([`Self::keeper_runs_here`]).
        let mut new_home = false;
        match read_ledger(&path) {
            Ok(Some(v)) => complete = take_in(&mut state, &v),
            Ok(None) => {
                agora_platform::set_aside(&path, &format!("unreadable-{now_ms}"))?;
                // The ids it gave are not known any more: start above any id a node could have given until now (one a
                // second at most), so no agent id is given twice.
                state.next_id = now_ms / 1000;
                lost = true;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                new_home = true;
                // Stopped after an unreadable one was set aside and before the new one was written: the ids it gave are not known here.
                for f in std::fs::read_dir(&dir)? {
                    if f?.file_name().to_string_lossy().starts_with(&aside) {
                        state.next_id = now_ms / 1000;
                        new_home = false;
                    }
                }
                lost = true;
            }
            Err(e) => return Err(e),
        }
        if lost {
            from_the_copy(&dir.join(LEDGER_COPY_FILE), &mut state, now_ms)?;
            new_home &= !state.partial;
        }
        let whole = complete
            && std::fs::read_dir(&dir)?
                .all(|f| f.is_ok_and(|f| !f.file_name().to_string_lossy().starts_with(&aside)));
        // A loss found at this start is of this boot. So is one whose note is neither this boot nor surely an earlier one: none (an older
        // Agora's ledger), one that does not read, or a count the system began anew.
        let boot = agora_platform::boot_id().unwrap_or_default();
        if whole || new_home {
            state.lost_boot.clear();
        } else if lost
            || (!complete && !state.partial)
            || (!boot.is_empty()
                && state.lost_boot != boot
                && !agora_platform::restarted_since(&state.lost_boot, &boot))
        {
            state.lost_boot.clone_from(&boot);
        }
        let may_forget =
            !whole && !new_home && !agora_platform::restarted_since(&state.lost_boot, &boot);
        // The file goes back to its other name once the marks are written (the flush below).
        state.late = std::fs::symlink_metadata(dir.join(LATE_FILE)).is_ok();
        let late = state.late;
        for e in state.entries.values_mut() {
            e.state_late |= late && !e.ended;
            if let Some(n) = id_number(&e.agent_id) {
                state.next_id = state.next_id.max(n.saturating_add(1));
            }
            if !e.ended && e.interrupted_at_ms == 0 {
                e.interrupted_at_ms = now_ms;
            }
        }
        prune(&mut state, now_ms);
        state.dirty = true;
        let ledger = Self {
            path: Some(path),
            whole,
            may_forget: Arc::new(may_forget.into()),
            new_home,
            state: Arc::new(Mutex::new(state)),
            write: Arc::new(Mutex::new(())),
        };
        ledger.flush()?;
        let not_late = dir.join(NOT_LATE_FILE);
        if std::fs::symlink_metadata(&not_late).is_err() {
            if let Err(e) = agora_platform::write_private(&not_late, b"") {
                crate::log_line!("ledger: {NOT_LATE_FILE} not made: {e}");
            }
        }
        // Before accepting any launches, and only after successfully reading and persisting the ledger.
        if complete {
            crate::shared_items::sweep_prompt_pins(data_dir, &ledger.entries());
        }
        Ok(ledger)
    }

    fn st(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether an agent that is not in the ledger is one the node forgot: the file was read whole as the node started, and no earlier
    /// one lies beside it that could not be read (damaged, or a newer Agora's), whose agents nobody here knows.
    pub(crate) fn knows_all(&self) -> bool {
        self.whole
    }

    /// t-19518: whether an agent that is not in the ledger may still run, in a keeper that did not answer: the ledger is not whole
    /// ([`Self::knows_all`]) and that was found since the machine last started. What ran before that start runs no more, so a loss does not
    /// keep what is left of forgotten agents for good. A home with no ledger and no sign of one is a new one, which forgot nobody.
    pub(crate) fn may_forget(&self) -> bool {
        self.may_forget.load(std::sync::atomic::Ordering::Acquire)
    }

    /// A keeper from before this start keeps agents in this home, so a home that looked new is not: its ledger was lost without a trace, and is
    /// treated as one that could not be read, also in where its agents' numbers go on. Before anything is swept or any number given.
    pub(crate) fn keeper_runs_here(&self, now_ms: u64) {
        if !self.new_home {
            return;
        }
        {
            let mut st = self.st();
            st.partial = true;
            st.lost_boot = agora_platform::boot_id().unwrap_or_default();
            st.next_id = st.next_id.max(now_ms / 1000);
            st.dirty = true;
        }
        self.may_forget
            .store(true, std::sync::atomic::Ordering::Release);
        if let Err(e) = self.flush() {
            // Operational log, not UI text. Tried again with the next write.
            crate::log_line!("ledger: its loss is not noted yet: {e}");
        }
    }

    /// Whether `id` may be such an agent ([`Self::may_forget`]): what is kept under its name is left alone.
    pub(crate) fn may_have_forgotten(&self, id: &str) -> bool {
        self.may_forget() && crate::agent_socket::is_agent_id(id) && self.get(id).is_none()
    }

    /// The number the node's next agent id must start from, so an id is never given twice across restarts (an interrupted
    /// `agent-3` keeps its id, and the hub keys agents by it).
    pub fn next_id(&self) -> u64 {
        self.st().next_id
    }

    /// One agent's entry.
    pub fn get(&self, agent_id: &str) -> Option<Entry> {
        self.st().entries.get(agent_id).cloned()
    }

    /// ADR-0169 Amendment E, ADR-0197: the run `agent_id` runs and the confinement level it was launched with, for a check or a job of a
    /// run this node took up from the holder. `None` when the entry names no run or no level, has ended, or was asked to stop: such a
    /// run gets nothing new.
    pub fn launched_level(&self, agent_id: &str) -> Option<([u8; 16], String)> {
        let st = self.st();
        let e = st
            .entries
            .get(agent_id)
            .filter(|e| !e.ended && !e.stop_asked)?;
        Some((e.run?, e.confinement.clone()?))
    }

    /// ADR-0060 Amendment C: what `AgentExited.restartable` and `resumable` say for an agent that just ended: `Some(resumable)` while a
    /// person may bring it back (the ledger keeps its run, it did not end for a reason no one may undo), `resumable` being whether the
    /// node holds its own session id. Read when the exit is said, before the ledger learns the exit itself.
    pub fn restart_offer(&self, agent_id: &str) -> Option<bool> {
        let st = self.st();
        let e = st.entries.get(agent_id)?;
        let may = !e.ended || e.end == END_SELF || e.end == END_REQUEST;
        // The id is one the node would put on a command line (`session_files::argv_safe`). Whether the agent's kind can continue a
        // session at all is the supervisor's to say ([`Supervisor::resumable`]); the caller ands it in.
        may.then_some(!e.session_id.is_empty() && crate::session_files::argv_safe(&e.session_id))
    }

    /// ADR-0155: the run of an agent's first start, copied alone under the lock (the mesh asks for it on every line of an agent whose
    /// project has a team, so not the whole entry).
    pub fn first_run(&self, agent_id: &str) -> Option<[u8; 16]> {
        self.st().entries.get(agent_id)?.first_run
    }

    /// Every entry (ADR-0064: who works in which folder, for the workspace clean-up).
    pub fn entries(&self) -> Vec<Entry> {
        self.st().entries.values().cloned().collect()
    }

    /// t-6322 (ADR-0167 Amendment B): the agents whose last run ended by itself, with that run known, and ended after `since_ms`:
    /// those a node may keep dormant for mail. t-11462 (Amendment C point 1): never a plain shell, even one an older node recorded
    /// as `self`.
    pub fn ended_by_itself(&self, since_ms: u64) -> Vec<Entry> {
        self.st()
            .entries
            .values()
            .filter(|e| {
                e.ended
                    && e.end == END_SELF
                    && e.run.is_some()
                    && e.updated_at_ms > since_ms
                    && e.kind != crate::manifests::SHELL_KIND
            })
            .cloned()
            .collect()
    }

    /// The ledger also holds sessions whose interrupted agents have not yet been restored
    /// into the supervisor.
    pub(crate) fn other_interrupted_session(&self, agent: &str, session: &str) -> bool {
        self.st().entries.values().any(|entry| {
            entry.agent_id != agent
                && entry.session_id.eq_ignore_ascii_case(session)
                && entry.interrupted()
        })
    }

    /// The agents found interrupted and still offered, oldest id first.
    pub fn interrupted(&self) -> Vec<Entry> {
        let mut v: Vec<Entry> = self
            .st()
            .entries
            .values()
            .filter(|e| e.interrupted())
            .cloned()
            .collect();
        v.sort_by_key(|e| {
            (
                id_number(&e.agent_id).unwrap_or(u64::MAX),
                e.agent_id.clone(),
            )
        });
        v
    }

    /// #1120: the agents that ended and are still kept ([`KEEP_MS`] from `now_ms`), oldest id first. A restarted node lists them in
    /// `agent.list` as its previous process did, whatever folder they ran in.
    pub fn ended(&self, now_ms: u64) -> Vec<Entry> {
        let mut v: Vec<Entry> = self
            .st()
            .entries
            .values()
            .filter(|e| e.ended && e.kept_at(now_ms))
            .cloned()
            .collect();
        v.sort_by_key(|e| {
            (
                id_number(&e.agent_id).unwrap_or(u64::MAX),
                e.agent_id.clone(),
            )
        });
        v
    }

    /// The process an agent runs as now (`None`: it has none any more). Written when it changed. `false` when the ledger does not hold
    /// the agent (yet): nothing was written, and the caller must ask again later (the entry is made by `AgentStarted`, which the
    /// node records just after the supervisor has started the process). `since_ms` is a time before it was spawned, 0 when not known
    /// (`Entry::process_since_ms`, #925), written in the same write.
    pub fn set_process(
        &self,
        agent_id: &str,
        p: Option<agora_platform::ProcessIdentity>,
        since_ms: u64,
        now_ms: u64,
    ) -> bool {
        self.set_process_in(agent_id, None, p, since_ms, now_ms)
    }

    /// As a node that found its ledger late marks an agent (ADR-0060 Amendment D).
    #[cfg(test)]
    pub(crate) fn mark_state_late(&self, agent_id: &str, late: bool) {
        if let Some(e) = self.st().entries.get_mut(agent_id) {
            e.state_late = late;
        }
    }

    /// The entry as a version from before runs were recorded left it.
    #[cfg(test)]
    pub(crate) fn forget_run_for_test(&self, agent_id: &str) {
        if let Some(e) = self.st().entries.get_mut(agent_id) {
            e.run = None;
        }
    }

    /// t-13637: [`Self::set_process`] unless the entry names another run than `run`: `false` then too, so the caller asks again.
    pub fn set_process_in(
        &self,
        agent_id: &str,
        run: Option<[u8; 16]>,
        p: Option<agora_platform::ProcessIdentity>,
        since_ms: u64,
        now_ms: u64,
    ) -> bool {
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        if of_other_run(e, run) {
            return false;
        }
        let (pid, group, started, boot, name) =
            p.map_or((0, 0, 0, String::new(), String::new()), |p| {
                (
                    p.pid,
                    p.group,
                    p.started,
                    bounded(&p.boot),
                    bounded(&p.name),
                )
            });
        let now = (pid, group, started, boot, name);
        let was = (
            e.pid,
            e.process_group,
            e.process_started,
            e.process_boot.clone(),
            e.process_name.clone(),
        );
        if was == now {
            return true;
        }
        (
            e.pid,
            e.process_group,
            e.process_started,
            e.process_boot,
            e.process_name,
        ) = now;
        e.process_since_ms = if e.pid == 0 { 0 } else { since_ms };
        e.host_protocol = 0;
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    /// ADR-0190 Amendment D (t-12464): the process recorded for `agent_id` was started in host mode speaking `protocol`. Written when it
    /// changed, and only while the recorded process is `pid`: `false` when it is not (yet, or any more), so the caller asks again at its
    /// next look. A node that goes before the write leaves a run that no wake reaches after its take-up, as one from before this was kept.
    pub fn set_run_host(&self, agent_id: &str, pid: u32, protocol: u32, now_ms: u64) -> bool {
        let mut st = self.st();
        let Some(e) = st
            .entries
            .get_mut(agent_id)
            .filter(|e| pid > 1 && e.pid == pid)
        else {
            return false;
        };
        if e.host_protocol == protocol {
            return true;
        }
        e.host_protocol = protocol;
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    /// ADR-0079 decision 9: the terminal holder the agent runs in now (`None`: the node's own). Written when it changed. `false` when the
    /// ledger does not hold the agent yet (try again later), as [`Self::set_process`].
    pub fn set_holder(&self, agent_id: &str, holder: Option<(u32, u64)>, now_ms: u64) -> bool {
        self.set_holder_in(agent_id, None, holder, now_ms)
    }

    /// t-9709: [`Self::set_holder`] unless the entry names another run than `run` (a later launch), so a write from an earlier snapshot
    /// never overwrites a newer launch's. `None`: any run.
    pub fn set_holder_in(
        &self,
        agent_id: &str,
        run: Option<[u8; 16]>,
        holder: Option<(u32, u64)>,
        now_ms: u64,
    ) -> bool {
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        if of_other_run(e, run) {
            return true;
        }
        let (pid, started) = holder.unwrap_or((0, 0));
        if (e.holder_pid, e.holder_started) == (pid, started) {
            return true;
        }
        (e.holder_pid, e.holder_started) = (pid, started);
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    /// t-574: the account the agent's current run started with (`""`: none). Written when it changed. `false` when the ledger does not
    /// hold the agent yet (try again later), as [`Self::set_process`].
    pub fn set_account(&self, agent_id: &str, account: &str, now_ms: u64) -> bool {
        self.set_account_in(agent_id, None, account, now_ms)
    }

    /// t-13632: [`Self::set_account`] unless the entry names another run than `run`.
    pub fn set_account_in(
        &self,
        agent_id: &str,
        run: Option<[u8; 16]>,
        account: &str,
        now_ms: u64,
    ) -> bool {
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        if of_other_run(e, run) {
            return true;
        }
        if e.account.as_deref() == Some(account) {
            return true;
        }
        e.account = Some(account.to_string());
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    /// ADR-0170 (t-6180 F1): the project of the start grant `agent_id` was started under, as the supervisor recorded it at the start.
    /// Written once; an entry without a start grant id, or not in the ledger, is left alone.
    pub fn set_start_grant_project(&self, agent_id: &str, project: &str, now_ms: u64) -> bool {
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        if e.start_grant_id.is_empty() || e.start_grant_project == project {
            return true;
        }
        e.start_grant_project = bounded(project);
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    /// One diagnostic per run. A late report cannot mark another run or restore a forgotten row.
    pub(crate) fn note_session_mismatch(&self, id: &str, run: [u8; 16]) -> bool {
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(id) else {
            return false;
        };
        if e.ended || e.run != Some(run) || e.session_mismatch {
            return false;
        }
        e.session_mismatch = true;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    pub(crate) fn prompt_has_room(&self) -> bool {
        self.st().early_prompt.len() < MAX_EARLY
    }

    pub(crate) fn prompt_at_start(&self, id: &str, revision: String) {
        let mut st = self.st();
        if st.early_prompt.len() < MAX_EARLY {
            st.early_prompt.insert(id.into(), revision);
        }
    }

    pub(crate) fn restartable(&self, id: &str, now: u64) -> Option<Entry> {
        let st = self.st();
        st.entries
            .get(id)
            .filter(|e| e.ended && e.kept_at(now) && !st.publishing.contains_key(id))
            .cloned()
    }

    pub(crate) fn restarting(&self, id: &str) -> bool {
        self.st().publishing.contains_key(id)
    }

    /// The caller still holds the supervisor lock after a successful spawn. No disk IO here.
    pub(crate) fn restart_spawned(&self, id: &str, fresh: bool) {
        let mut st = self.st();
        st.restarting.insert(id.into(), fresh);
        st.publishing.insert(id.into(), None);
    }

    /// t-13524 (F518835): `id` exited and the node starts it again after a wait (`SupervisorEvent::Restarting` in the same tick). It is
    /// not ended: its process is gone (the fields go, so a next start never takes another process for it), but the agent runs on for
    /// the node, so a node stopped, killed or cut off inside the wait finds it interrupted and offers it to Resume. Its
    /// `AgentExited` still reaches the hub as it did; only this ledger does not read it as an end.
    pub(crate) fn crash_wait(&self, id: &str, now_ms: u64) {
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(id).filter(|e| !e.ended) else {
            return;
        };
        e.clear_process();
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        // Written at once, as an exit is: a node killed or cut off inside the wait reads the file as it lies.
        let _ = self.flush();
    }

    /// t-15523: the operating system's session end was heard at `now_ms` and is certain. A run that ended by itself in the
    /// [`SESSION_END_TAKE_BACK_MS`] before was most likely ended by it (Windows may end a program before the node hears, though the node
    /// asks to be told first): it is taken back, not ended, its end [`END_SESSION`], so the next start offers it as interrupted and
    /// never brings it back by itself. Nothing a person or the node asked for is taken back (a stop, a pause, an end asked for), and an
    /// end the clock puts after `now_ms` or longer before takes nothing back (a clock that jumped). Returns the agents taken back.
    pub fn take_back_session_ends(&self, now_ms: u64) -> Vec<String> {
        let mut st = self.st();
        let st = &mut *st;
        let mut back = Vec::new();
        for e in st.entries.values_mut() {
            // When this node recorded the end by itself, not `updated_at_ms`, which other writes move too.
            let recent = st
                .ended_by_itself_at
                .get(&e.agent_id)
                .and_then(|at| now_ms.checked_sub(*at))
                .is_some_and(|ago| ago <= SESSION_END_TAKE_BACK_MS);
            if e.ended && e.end == END_SELF && !e.stop_asked && e.pause.is_none() && recent {
                e.ended = false;
                e.end = END_SESSION.to_string();
                back.push(e.agent_id.clone());
            }
        }
        if !back.is_empty() {
            st.dirty = true;
        }
        back.sort();
        back
    }

    /// t-13524: `id`, whose exit [`Self::crash_wait`] did not count as an end, ends while it waits for its restart: the node gave up on
    /// it (a restart that could not even start, `stopped` false: the run's own end) or someone stopped it (`stopped` true, a stop on
    /// request). One already ended stays as it is.
    pub(crate) fn end_in_wait(&self, id: &str, stopped: bool, now_ms: u64) {
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(id).filter(|e| !e.ended) else {
            return;
        };
        e.ended = true;
        e.end = if stopped || e.stop_asked || e.kind == crate::manifests::SHELL_KIND {
            END_REQUEST
        } else {
            END_SELF
        }
        .to_string();
        e.stop_asked = false;
        e.interrupted_at_ms = 0;
        e.clear_process();
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        // Written at once, as an exit is: a stop that a kill or a power cut follows must never come back as an agent to resume.
        let _ = self.flush();
    }

    pub(crate) fn defer_restart_exit(&self, id: &str, code: i32) -> bool {
        let mut st = self.st();
        let Some(slot) = st.publishing.get_mut(id) else {
            return false;
        };
        slot.get_or_insert(code);
        true
    }

    pub(crate) fn restart_published(&self, id: &str) -> Option<i32> {
        let mut st = self.st();
        // Successful publication consumed these in AgentStarted. A refused start must not affect a retry.
        st.early_prompt.remove(id);
        st.restarting.remove(id);
        st.publishing.remove(id).flatten()
    }

    /// ADR-0154: the start of `agent_id` that is about to be recorded is on a conversation the person picked: the entry its
    /// `AgentStarted` makes or updates is marked in that same write.
    pub fn picked_at_start(&self, agent_id: &str) {
        let mut st = self.st();
        if st.early_picked.len() < MAX_EARLY {
            st.early_picked.insert(agent_id.to_string());
        }
    }

    /// ADR-0154: whether the agent's current run is on a conversation the person picked (a resume on a new conversation is not).
    /// Written when it changed. `false` when the ledger does not hold the agent yet (try again later), as [`Self::set_process`].
    pub fn set_picked(&self, agent_id: &str, picked: bool, now_ms: u64) -> bool {
        self.set_picked_in(agent_id, None, picked, now_ms)
    }

    /// t-13632: [`Self::set_picked`] unless the entry names another run than `run`.
    pub fn set_picked_in(
        &self,
        agent_id: &str,
        run: Option<[u8; 16]>,
        picked: bool,
        now_ms: u64,
    ) -> bool {
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        if of_other_run(e, run) {
            return true;
        }
        if e.picked == picked {
            return true;
        }
        e.picked = picked;
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    /// ADR-0118 Amendment D: the current run continues under `session`, which the node forked from `from`. Written when it changed.
    /// `false` when the ledger does not hold the agent yet (try again later), as [`Self::set_process`]; ids that may not go on a
    /// command line are never kept.
    pub fn set_fork(&self, agent_id: &str, session: &str, from: &str, now_ms: u64) -> bool {
        self.set_fork_in(agent_id, None, session, from, now_ms)
    }

    /// t-13632: [`Self::set_fork`] unless the entry names another run than `run`.
    pub fn set_fork_in(
        &self,
        agent_id: &str,
        run: Option<[u8; 16]>,
        session: &str,
        from: &str,
        now_ms: u64,
    ) -> bool {
        // A session is never its own fork (the pair would send a resume back to the same id).
        if !crate::session_files::argv_safe(session)
            || !crate::session_files::argv_safe(from)
            || session == from
        {
            return true;
        }
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        if of_other_run(e, run) {
            return true;
        }
        // t-10311: the run's own record confirms the launch's.
        let confirmed = e.launch_fork == session;
        if confirmed {
            e.launch_fork.clear();
            e.launch_fork_of.clear();
        }
        if e.fork_session == session && e.fork_of == from && !confirmed {
            return true;
        }
        e.fork_session = session.to_string();
        e.fork_of = from.to_string();
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    /// t-13863: the numbers kept for `folder` by an agent of `project` in it, the newest first.
    pub(crate) fn folder_numbers(&self, folder: &Path, project: &str) -> Option<String> {
        self.st()
            .entries
            .values()
            .filter(|e| !e.folder_numbers.is_empty() && e.is_in(folder, project))
            .max_by_key(|e| e.updated_at_ms)
            .map(|e| e.folder_numbers.clone())
    }

    /// t-13863: `folder` is known to be `project`'s with these numbers, for each of its agents there. Written when they changed.
    pub(crate) fn set_folder_numbers(&self, folder: &Path, project: &str, numbers: &str) {
        let mut st = self.st();
        let mut changed = false;
        for e in st.entries.values_mut() {
            if e.folder_numbers != numbers && e.is_in(folder, project) {
                e.folder_numbers = numbers.to_string();
                changed = true;
            }
        }
        if changed {
            st.dirty = true;
            drop(st);
            let _ = self.flush();
        }
    }

    /// t-12337: the held conversation `from` of `agent_id` moved to `session` (`None`: no move known). Written when it changed; `false`
    /// when the ledger does not hold the agent yet, as [`Self::set_fork`]. A pair that may not go on a command line, or names the
    /// same id twice, is never kept; a pair whose `from` is no longer the held id is not written.
    pub fn set_moved(&self, agent_id: &str, moved: Option<(&str, &str)>, now_ms: u64) -> bool {
        self.set_moved_in(agent_id, None, moved, now_ms)
    }

    /// t-13632: [`Self::set_moved`] unless the entry names another run than `run`.
    pub fn set_moved_in(
        &self,
        agent_id: &str,
        run: Option<[u8; 16]>,
        moved: Option<(&str, &str)>,
        now_ms: u64,
    ) -> bool {
        let (session, from) = match moved {
            Some((session, from))
                if crate::session_files::argv_safe(session)
                    && crate::session_files::argv_safe(from)
                    && session != from =>
            {
                (session, from)
            }
            Some(_) => return true,
            None => ("", ""),
        };
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        if of_other_run(e, run) {
            return true;
        }
        if !from.is_empty() && e.session_id != from {
            return true;
        }
        if e.moved_session == session && e.moved_of == from {
            return true;
        }
        e.moved_session = session.to_string();
        e.moved_of = from.to_string();
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    /// t-10311: a forked resume or restart of `agent_id` is about to be spawned under `session`, forked from `from`: written, and the
    /// ledger flushed, before the spawn, without the supervisor's lock, so a node that ends before its tick records the run leaves the
    /// id behind for the next ([`Entry::launch_fork_of_held`]). `false` when the ledger does not hold the agent yet (a first start, which
    /// is never taken up by its fork); an id that could be read as an option, or a session that is its own fork, is not written.
    pub fn set_launch_fork(&self, agent_id: &str, session: &str, from: &str, now_ms: u64) -> bool {
        if !crate::session_files::argv_safe(session)
            || !crate::session_files::argv_safe(from)
            || session == from
        {
            return true;
        }
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        if e.launch_fork == session && e.launch_fork_of == from {
            return true;
        }
        e.launch_fork = session.to_string();
        e.launch_fork_of = from.to_string();
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    /// t-10311: the spawn under `session` failed: its launch id goes (only that one; a later launch's stays), so the ledger names only
    /// ids a process was started with.
    pub fn clear_launch_fork(&self, agent_id: &str, session: &str, now_ms: u64) {
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return;
        };
        if session.is_empty() || e.launch_fork != session {
            return;
        }
        e.launch_fork.clear();
        e.launch_fork_of.clear();
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
    }

    /// t-577: the confinement level the agent's current run was launched with (`None`: this node did not launch it, so what was written
    /// stays) and the one a launch would get now. Written when it changed. `false` when the ledger does not hold the agent yet (try
    /// again later), as [`Self::set_process`].
    pub fn set_confinement(
        &self,
        agent_id: &str,
        launched: Option<&str>,
        next: &str,
        now_ms: u64,
    ) -> bool {
        self.set_confinement_in(agent_id, None, launched, next, now_ms)
    }

    /// t-9709: [`Self::set_confinement`] unless the entry names another run than `run`, as [`Self::set_holder_in`].
    pub fn set_confinement_in(
        &self,
        agent_id: &str,
        run: Option<[u8; 16]>,
        launched: Option<&str>,
        next: &str,
        now_ms: u64,
    ) -> bool {
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        if of_other_run(e, run) {
            return true;
        }
        let launched = launched
            .map(str::to_string)
            .or_else(|| e.confinement.clone());
        if e.confinement == launched && e.confinement_next.as_deref() == Some(next) {
            return true;
        }
        e.confinement = launched;
        e.confinement_next = Some(next.to_string());
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    /// t-6584 step 5 (ADR-0160 Amendment A): how the holder confined the agent's current run (`Some((namespaced, git file))`) or that
    /// it did not (`None`), for a run this node checked: one it started, or one it took up and found confined as recorded. Written
    /// when it changed. `false` when the ledger does not hold the agent yet, as [`Self::set_confinement`], and (0.3.86 freeze, CI
    /// 50328009281) for a confined record while the entry holds no level yet: the next node takes up a run as confined only with both
    /// ([`crate::daemon`]'s `confined_take_up`), so a node that stopped between the two writes would have taken a confined run up as
    /// unconfined. The record waits for the level, which the caller writes first ([`Self::set_confinement_in`]).
    pub fn set_held_confinement(
        &self,
        agent_id: &str,
        held: Option<(bool, Option<&Path>)>,
        now_ms: u64,
    ) -> bool {
        self.set_held_confinement_in(agent_id, None, held, None, now_ms)
    }

    /// t-9709: [`Self::set_held_confinement`] unless the entry names another run than `run`, as [`Self::set_holder_in`].
    pub fn set_held_confinement_in(
        &self,
        agent_id: &str,
        run: Option<[u8; 16]>,
        held: Option<(bool, Option<&Path>)>,
        kept: Option<&crate::kept::KeptJobName>,
        now_ms: u64,
    ) -> bool {
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        if of_other_run(e, run) {
            return true;
        }
        if held.is_some() && e.confinement.is_none() {
            return false;
        }
        let (mut by, namespaced, git) = held_record(held);
        // t-11636 slice 4b: a kept start (Windows) is recorded with its own word and its job's name.
        let kept = match kept.filter(|_| held.is_some()) {
            Some(job) => {
                by = agora_platform::CONFINED_BY_TOKEN.to_string();
                job.clone()
            }
            None => crate::kept::KeptJobName::default(),
        };
        if (
            e.confined_by.as_str(),
            e.namespaced,
            e.git_config.as_str(),
            &e.kept_job,
        ) == (by.as_str(), namespaced, git.as_str(), &kept)
        {
            return true;
        }
        (e.confined_by, e.namespaced, e.git_config, e.kept_job) = (by, namespaced, git, kept);
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    /// t-6584 step 5 (ADR-0160 decision 5): the run a node took up from the holder does not check out as confined (no record of how
    /// the holder confined it, or a process that no longer matches it), so it counts as unconfined from now on: its level is `off`
    /// and the record goes. Its next launch writes a level again.
    pub fn set_unconfined(&self, agent_id: &str, now_ms: u64) -> bool {
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        e.confinement = Some("off".to_string());
        (e.confined_by, e.namespaced, e.git_config) = (String::new(), false, String::new());
        e.kept_job = crate::kept::KeptJobName::default();
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    /// t-11636 slice 5c (agent-249's condition 2 of the 5c plan): [`Self::set_unconfined`] for a kept agent whose take-up check failed:
    /// its level is `off` and its record goes as there, but its kept job's name stays, so the next node start's sweep of the holder's
    /// ACL ledgers knows the job still holds its SID (`daemon::workers`'s `sweep_kept_ledgers`). Without the word, no take-up checks
    /// the run as confined again.
    pub fn set_unconfined_kept(
        &self,
        agent_id: &str,
        job: &crate::kept::KeptJobName,
        now_ms: u64,
    ) -> bool {
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        e.confinement = Some("off".to_string());
        (e.confined_by, e.namespaced, e.git_config) = (String::new(), false, String::new());
        e.kept_job = job.clone();
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    /// t-11636 slice 5c: the tick's record of a run that counts as unconfined but runs in a kept job (a kept agent whose take-up
    /// check failed: `TerminalHandle::unconfined_kept_job`): no word, no Git file, the job's name kept for the sweep. Not written when
    /// the entry names another run than `run`, as [`Self::set_held_confinement_in`], which this replaces for such a run; nothing is written when it is so
    /// already.
    pub fn set_kept_job_unconfined_in(
        &self,
        agent_id: &str,
        run: Option<[u8; 16]>,
        job: &crate::kept::KeptJobName,
        now_ms: u64,
    ) -> bool {
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        if of_other_run(e, run) {
            return true;
        }
        if (
            e.confined_by.as_str(),
            e.namespaced,
            e.git_config.as_str(),
            &e.kept_job,
        ) == ("", false, "", job)
        {
            return true;
        }
        (e.confined_by, e.namespaced, e.git_config) = (String::new(), false, String::new());
        e.kept_job = job.clone();
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    /// ADR-0093: what a later node needs to take up an adapter agent that runs in the holder. Written when it changed. `false` when the
    /// ledger does not hold the agent yet (try again later), as [`Self::set_process`].
    ///
    /// t-9709: written for the run `run` only (the run of the same supervisor snapshot the session was read in), and bound to it
    /// ([`Entry::adapter_run`]): nothing is written once the entry's run is another, so an earlier snapshot never overwrites a newer
    /// launch's session.
    pub fn set_adapter_state(
        &self,
        agent_id: &str,
        run: [u8; 16],
        session: &str,
        capabilities: &[String],
        now_ms: u64,
    ) -> bool {
        let (session, capabilities) = adapter_bounded(session, capabilities);
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        if e.run != Some(run) {
            return true;
        }
        let bound = AdapterRun::Bound(run);
        if e.adapter_session == session
            && e.adapter_capabilities == capabilities
            && e.adapter_run == bound
        {
            return true;
        }
        e.adapter_session = session.to_string();
        e.adapter_capabilities = capabilities.to_vec();
        e.adapter_run = bound;
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
        true
    }

    /// t-9709, tests: the entry as a node from before left it, with no binding of its adapter session (for the take-up's tests,
    /// which are Unix's).
    #[cfg(all(test, unix))]
    pub(crate) fn forget_adapter_run_for_test(&self, agent_id: &str) {
        if let Some(e) = self.st().entries.get_mut(agent_id) {
            e.adapter_run = AdapterRun::Absent;
        }
    }

    /// t-13860: what the holder runs for `agent_id`, told before its `AgentStarted` is recorded: the entry that makes is written with it,
    /// in the same write, so a node that goes before the supervision tick leaves the agent as it was started, confined or not. Given
    /// to that start only while it names the same run; of more than [`MAX_EARLY`] that wait for one, the oldest goes.
    pub fn held_at_start(&self, agent_id: &str, start: crate::supervisor::HeldTerminalStart) {
        let mut st = self.st();
        st.early_held.retain(|(id, _)| id != agent_id);
        if st.early_held.len() >= MAX_EARLY {
            st.early_held.pop_front();
        }
        st.early_held.push_back((agent_id.to_string(), start));
    }

    /// t-9709: right after a held adapter's `AgentStarted` (and an automatic restart's), what the supervision tick would write for it,
    /// in one write, so a node that goes before that tick leaves an agent the next node takes up rather than ends: its holder, its
    /// process, its session and capabilities bound to the run, and its level and how the holder confined it. Written only while
    /// `r.run` is the entry's run. `false` when nothing was written (the entry is not there, or is another run's now).
    pub fn record_held_adapter(
        &self,
        agent_id: &str,
        r: &HeldAdapterRecord<'_>,
        now_ms: u64,
    ) -> bool {
        let (session, capabilities) = adapter_bounded(r.session, r.capabilities);
        let (by, namespaced, git) = held_record(r.held);
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        if e.run != Some(r.run) {
            return false;
        }
        (e.holder_pid, e.holder_started) = r.holder;
        let p = &r.process;
        (
            e.pid,
            e.process_group,
            e.process_started,
            e.process_boot,
            e.process_name,
        ) = (
            p.pid,
            p.group,
            p.started,
            bounded(&p.boot),
            bounded(&p.name),
        );
        e.process_since_ms = r.since_ms;
        e.host_protocol = 0;
        e.adapter_session = session.to_string();
        e.adapter_capabilities = capabilities.to_vec();
        e.adapter_run = AdapterRun::Bound(r.run);
        if let Some(level) = r.launched_level {
            e.confinement = Some(level.to_string());
        }
        e.confinement_next = Some(r.next_level.to_string());
        (e.confined_by, e.namespaced, e.git_config) = (by, namespaced, git);
        e.kept_job = crate::kept::KeptJobName::default();
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        self.flush().is_ok()
    }

    /// ADR-0079 decision 9: an agent whose holder is alive was found running in it: it is not interrupted. `true` when `agent_id` was
    /// interrupted, held by exactly this holder, and now is not (the caller then attaches it). t-13860: it is not written here; the
    /// caller calls [`Self::flush`] once, after the last agent it takes up. Until then the file still says "interrupted", held by that
    /// holder, which is what a node that ends in between must leave: the next one then finds and takes up the same agents.
    pub fn reclaim(&self, agent_id: &str, holder: (u32, u64), now_ms: u64) -> bool {
        let mut st = self.st();
        let Some(e) = st.entries.get_mut(agent_id) else {
            return false;
        };
        if !e.interrupted() || (e.holder_pid, e.holder_started) != holder || holder.0 == 0 {
            return false;
        }
        e.interrupted_at_ms = 0;
        e.from_copy = false;
        e.state_late = false;
        e.updated_at_ms = now_ms;
        st.dirty = true;
        true
    }

    /// t-14149: a stop of these agents was asked for, and is on disk when this returns: called before the node waits for their
    /// processes to end (an adapter that does not answer takes up to 6 s). Ended ones are left as they are. ADR-0210: a person's own
    /// stop wins over a pause that asked for the same.
    pub fn ask_stop(&self, agents: &[&str], now_ms: u64) {
        {
            let mut st = self.st();
            for id in agents {
                if let Some(e) = st
                    .entries
                    .get_mut(*id)
                    .filter(|e| !e.ended && (!e.stop_asked || e.pause.is_some()))
                {
                    e.stop_asked = true;
                    e.pause = None;
                    e.updated_at_ms = now_ms;
                    st.dirty = true;
                }
            }
        }
        // One that cannot be written is tried again by the tick; the stop goes on.
        let _ = self.flush();
    }

    /// ADR-0210 section 4: `agent` is stopped by `pause`: on disk when this returns `Ok(true)`, and only then may the caller end its
    /// process. An error: it could not be written, nothing is marked, and the agent runs on. `Ok(false)`: there is nothing to pause (not
    /// in the ledger, ended already, or a person's own stop is on its way), and the caller leaves it alone too. Asked again for the
    /// same pause it marks nothing anew, and an error of that second write leaves the mark: whoever set it may be ending the process.
    ///
    /// From here on the entry is that of a stop asked for: a node that ends before the process does leaves it to the next one, which
    /// ends the process and records it paused ([`Self::stops_left`], [`Self::end_stop_left`]).
    pub fn pause_stop(&self, agent_id: &str, pause: &Pause, now_ms: u64) -> io::Result<bool> {
        if !Pause::id_ok(&pause.id) || pause.boot.len() > MAX_PAUSE_ID {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let marked = {
            let mut st = self.st();
            let Some(e) = st.entries.get_mut(agent_id).filter(|e| !e.ended) else {
                return Ok(false);
            };
            if e.stop_asked && e.pause.as_ref() != Some(pause) {
                return Ok(false);
            }
            // Asked again: the write below still waits for the one under way.
            let fresh = !e.stop_asked;
            if fresh {
                e.stop_asked = true;
                e.pause = Some(pause.clone());
                e.updated_at_ms = now_ms;
                st.dirty = true;
            }
            fresh
        };
        let written = self.flush();
        if written.is_err() && marked {
            let mut st = self.st();
            // Unless the agent ended or a person stopped it meanwhile: that stands.
            if let Some(e) = st
                .entries
                .get_mut(agent_id)
                .filter(|e| !e.ended && e.pause.as_ref() == Some(pause))
            {
                e.stop_asked = false;
                e.pause = None;
                st.dirty = true;
            }
        }
        written.map(|()| true)
    }

    /// ADR-0210: the stop [`Self::pause_stop`] marked did not happen and the agent runs on: its mark goes, so no start ends it later.
    pub fn take_back_pause(&self, agent_id: &str, pause: &Pause, now_ms: u64) {
        let mut st = self.st();
        let entry = st.entries.get_mut(agent_id);
        let Some(e) = entry.filter(|e| !e.ended && e.pause.as_ref() == Some(pause)) else {
            return;
        };
        e.stop_asked = false;
        e.pause = None;
        e.updated_at_ms = now_ms;
        st.dirty = true;
        drop(st);
        let _ = self.flush();
    }

    /// ADR-0210 section 6: `agent_id`, paused by `pause` to go on by itself, is brought back by the node now. On disk when this returns
    /// `Ok(true)`: it is not tried by itself again, also when the machine fails in the middle. `Ok(false)`: it does not wait for that.
    /// An error: nothing is changed.
    pub fn go_on_once(&self, agent_id: &str, pause: &str, now_ms: u64) -> io::Result<bool> {
        let before = {
            let mut st = self.st();
            let waits = |p: &Pause| p.id == pause && p.go_on;
            let entry = st.entries.get_mut(agent_id);
            let Some(e) = entry.filter(|e| e.paused().is_some_and(waits)) else {
                return Ok(false);
            };
            if let Some(p) = &mut e.pause {
                p.go_on = false;
            }
            let before = std::mem::replace(&mut e.auto_resumed_at_ms, now_ms);
            st.dirty = true;
            before
        };
        let written = self.flush();
        if written.is_err() {
            let mut st = self.st();
            let entry = st.entries.get_mut(agent_id);
            if let Some(e) = entry.filter(|e| e.paused().is_some_and(|p| p.id == pause)) {
                if let Some(p) = &mut e.pause {
                    p.go_on = true;
                }
                e.auto_resumed_at_ms = before;
                st.dirty = true;
            }
        }
        written.map(|()| true)
    }

    /// ADR-0210: why `agent_id` did not come back from `pause`; empty: it is tried now.
    pub fn set_pause_code(&self, agent_id: &str, pause: &str, code: &str) {
        let mut st = self.st();
        let entry = st.entries.get_mut(agent_id).filter(|e| e.ended);
        let Some(p) = entry
            .and_then(|e| e.pause.as_mut())
            .filter(|p| p.id == pause && p.code != code && code.len() <= MAX_PAUSE_ID)
        else {
            return;
        };
        p.code = code.to_string();
        st.dirty = true;
        drop(st);
        let _ = self.flush();
    }

    /// ADR-0210: why a paused agent did not come back when that was tried; empty: not tried, or not paused.
    pub fn pause_code(&self, agent_id: &str) -> String {
        let entry = self.get(agent_id);
        let paused = entry.as_ref().and_then(Entry::paused);
        paused.map(|p| p.code.clone()).unwrap_or_default()
    }

    /// ADR-0210: whether `agents` can be paused beside those paused already, within [`MAX_PAUSED`] and the bytes kept for them. Asked
    /// before any agent is told, so a pause never stops half way for want of room.
    pub fn pause_fits(&self, agents: &[&str]) -> bool {
        let st = self.st();
        let (mut count, mut bytes) = (0, 0);
        for e in st.entries.values() {
            let asked = agents.contains(&e.agent_id.as_str());
            if e.pause.is_none() && !asked {
                continue;
            }
            let mut e = e.clone();
            // As long as an entry can get by the pause.
            e.stop_asked = true;
            e.pause = Some(Pause {
                id: "x".repeat(MAX_PAUSE_ID),
                go_on: false,
                busy: false,
                boot: "x".repeat(MAX_PAUSE_ID),
                code: "x".repeat(MAX_PAUSE_ID),
            });
            count += 1;
            bytes += serde_json::to_vec(&e.to_json()).map_or(MAX_PAUSED_BYTES, |b| b.len() + 1);
        }
        count <= MAX_PAUSED && bytes <= MAX_PAUSED_BYTES
    }

    /// ADR-0210: the agents that are paused, oldest id first (an agent before the helpers it started).
    pub fn paused(&self) -> Vec<Entry> {
        let mut v: Vec<Entry> = self
            .st()
            .entries
            .values()
            .filter(|e| e.paused().is_some())
            .cloned()
            .collect();
        v.sort_by_key(|e| {
            (
                id_number(&e.agent_id).unwrap_or(u64::MAX),
                e.agent_id.clone(),
            )
        });
        v
    }

    /// t-14149: the agents an earlier node was asked to stop and did not see end.
    pub fn stops_left(&self) -> Vec<Entry> {
        let mut left = self.interrupted();
        left.retain(|e| e.stop_asked);
        left
    }

    /// t-14149: the process of one of [`Self::stops_left`] is gone: it ended because that was asked for.
    pub fn end_stop_left(&self, agent_id: &str, now_ms: u64) {
        {
            let mut st = self.st();
            let Some(e) = st.entries.get_mut(agent_id).filter(|e| !e.ended) else {
                return;
            };
            e.ended = true;
            e.end = END_REQUEST.to_string();
            // As the exit of an agent whose node saw it end; the turn it was in is over.
            e.last_state = "done".to_string();
            e.stop_asked = false;
            e.interrupted_at_ms = 0;
            e.clear_process();
            e.updated_at_ms = now_ms;
            st.dirty = true;
        }
        let _ = self.flush();
    }

    /// t-6413 (ADR-0167 Amendment B decisions 2 and 3): the owner said no to this ended agent after its end (a person's stop, or
    /// `agora agent standby ID off`): its end is recorded as asked for ([`END_REQUEST`]), so it is never kept dormant again, never
    /// restored at a node's start and never resumed for mail. Only an ended entry changes; `true` when one did.
    pub fn end_by_request(&self, agent_id: &str, now_ms: u64) -> bool {
        self.set_end(agent_id, END_REQUEST, now_ms)
    }

    /// t-6413 (F2651): a resume for mail of this ended agent failed: its end is recorded as [`END_RESUME_FAILED`], so it is never kept
    /// dormant again nor resumed. Only an ended entry changes, and a person's no ([`END_REQUEST`]) is kept as it is; `true` when one
    /// changed.
    pub fn end_by_failed_resume(&self, agent_id: &str, now_ms: u64) -> bool {
        if self.get(agent_id).is_some_and(|e| e.end == END_REQUEST) {
            return false;
        }
        self.set_end(agent_id, END_RESUME_FAILED, now_ms)
    }

    /// An ended entry's end word set to `word` (when it is not already); `true` when one changed, then flushed.
    fn set_end(&self, agent_id: &str, word: &str, now_ms: u64) -> bool {
        let mut st = self.st();
        let changed = match st.entries.get_mut(agent_id) {
            // ADR-0210: also a paused one, which ended on request already: this no is the person's own, and nothing brings it back.
            Some(e) if e.ended && (e.end != word || e.pause.is_some()) => {
                e.end = word.to_string();
                e.pause = None;
                e.updated_at_ms = now_ms;
                true
            }
            _ => false,
        };
        if changed {
            st.dirty = true;
        }
        drop(st);
        if changed {
            let _ = self.flush();
        }
        changed
    }

    /// t-6413 (F2650): the node resumes this agent for mail now. Its times within the bounds' window are kept (at most
    /// [`crate::mail_resume::PER_AGENT`]), so a node's restart does not forget them. t-6472: written before the resume starts, and
    /// the write's result returned: a resume whose time could not be written is not made (a crash after it would not count it).
    pub fn note_mail_resume(&self, agent_id: &str, now_ms: u64) -> io::Result<()> {
        let window = u64::try_from(crate::mail_resume::WINDOW.as_millis()).unwrap_or(u64::MAX);
        let mut st = self.st();
        if let Some(e) = st.entries.get_mut(agent_id) {
            e.mail_resumes_ms
                .retain(|t| now_ms.saturating_sub(*t) < window);
            e.mail_resumes_ms.push(now_ms);
            let over = e
                .mail_resumes_ms
                .len()
                .saturating_sub(crate::mail_resume::PER_AGENT);
            e.mail_resumes_ms.drain(..over);
            st.dirty = true;
        }
        drop(st);
        self.flush()
    }

    /// t-6413 (F2650): each agent's resumes for mail at or after `since_ms`, for the bounds at a node's start
    /// ([`crate::mail_resume::MailResume::seed`]).
    pub fn mail_resumes_since(&self, since_ms: u64) -> Vec<(String, Vec<u64>)> {
        self.st()
            .entries
            .values()
            .filter_map(|e| {
                let times: Vec<u64> = e
                    .mail_resumes_ms
                    .iter()
                    .copied()
                    .filter(|t| *t >= since_ms)
                    .collect();
                (!times.is_empty()).then(|| (e.agent_id.clone(), times))
            })
            .collect()
    }

    /// ADR-0205: why this start did not bring `agent_id` back, for its interruption as it stands; nothing for one that is not interrupted.
    /// In memory only, so nothing is written.
    pub fn set_not_brought_back(&self, agent_id: &str, why: NotBroughtBack) {
        if let Some(e) = self
            .st()
            .entries
            .get_mut(agent_id)
            .filter(|e| e.interrupted())
        {
            e.not_brought_back = Some((e.interrupted_at_ms, why));
        }
    }

    /// ADR-0062 item 4: the node brought this agent back by itself now.
    pub fn mark_auto_resumed(&self, agent_id: &str, now_ms: u64) {
        let mut st = self.st();
        if let Some(e) = st.entries.get_mut(agent_id) {
            e.auto_resumed_at_ms = now_ms;
            e.updated_at_ms = now_ms;
            st.dirty = true;
        }
        drop(st);
        let _ = self.flush();
    }

    /// ADR-0060 Amendment A: the agent was given its "carry on" message now, so it is not given another for this interruption.
    pub fn mark_continue_sent(&self, agent_id: &str, now_ms: u64) {
        let mut st = self.st();
        if let Some(e) = st.entries.get_mut(agent_id) {
            e.continue_sent_ms = now_ms;
            e.updated_at_ms = now_ms;
            st.dirty = true;
        }
        drop(st);
        let _ = self.flush();
    }

    /// Whether an automatic resume of this agent should carry its "carry on" message: it was working when the node stopped (not
    /// waiting for a person, idle, finished or unknown) and has not had one for this interruption (Amendment A, 1, 2 and 5).
    pub fn wants_continue(&self, agent_id: &str) -> bool {
        self.get(agent_id)
            .is_some_and(|e| e.last_state == "working" && e.continue_sent_ms < e.interrupted_at_ms)
    }

    /// Start again (ADR-0060): the agent's next run is a new session, so the old session id is no longer its own.
    pub fn forget_session(&self, agent_id: &str, now_ms: u64) {
        let mut st = self.st();
        if let Some(e) = st.entries.get_mut(agent_id) {
            if !e.session_id.is_empty() {
                e.session_id.clear();
                e.updated_at_ms = now_ms;
                st.dirty = true;
            }
        }
        drop(st);
        let _ = self.flush();
    }

    /// ADR-0108: the person forgot the agent in the window: it is no longer offered for Resume (by hand, or by `resume = auto` at the
    /// next start) and no longer kept, and the session it kept for a take-up goes with it. The ids already given stay given
    /// ([`Self::next_id`] is not lowered), so the id is never used again. In memory only (the caller may hold the supervisor's lock):
    /// the ledger and the kept session's file are written by the next [`Self::flush_all`]. Returns whether the ledger held it.
    pub fn forget(&self, agent_id: &str) -> bool {
        let mut st = self.st();
        let held = st.entries.remove(agent_id).is_some();
        st.early_sessions.remove(agent_id);
        st.early_states.remove(agent_id);
        take_early_exit(&mut st.early_exits, agent_id);
        st.bound.remove(agent_id);
        if st.kept.remove(agent_id).is_some() || held {
            st.mark_kept_pending(agent_id.to_string());
        }
        if held {
            st.dirty = true;
        }
        held
    }

    /// The node's supervision tick: entries older than [`KEEP_MS`] go once an hour, and never before the clock may be trusted
    /// ([`crate::steady_clock`]). The file is written only when one went, or when its last write failed (t-13332: an agent a person
    /// stopped while the disk was full must be known as stopped as soon as there is room, or a node that starts would bring it back), or
    /// when the second copy is due. An agent's last state that waited for [`STATE_WRITE_AFTER`] is written on a thread of its own.
    pub fn tick(&self, now_ms: u64) {
        let write = {
            let mut st = self.st();
            let before = st.entries.len();
            if st.sweep.due(now_ms, std::time::Duration::from_secs(3600)) == Some(true) {
                prune_aged(&mut st, now_ms, true);
            }
            st.unsaved_ms
                .is_some_and(|at| now_ms.abs_diff(at) >= RETRY_WRITE_MS)
                || st.entries.len() < before
                || st.copy_waits()
        };
        if write {
            let _ = self.flush();
        }
        self.write_waiting_state();
    }

    /// F518981: states change often, and the supervision thread, which also reads the agents' screens, must not wait for a disk for them.
    fn write_waiting_state(&self) {
        {
            let mut st = self.st();
            let due = st
                .state_waits
                .is_some_and(|at| at.elapsed() >= STATE_WRITE_AFTER);
            if !due || std::mem::replace(&mut st.state_writer, true) {
                return;
            }
        }
        let ledger = Ledger {
            path: self.path.clone(),
            whole: self.whole,
            may_forget: Arc::clone(&self.may_forget),
            new_home: self.new_home,
            state: Arc::clone(&self.state),
            write: Arc::clone(&self.write),
        };
        let spawned = std::thread::Builder::new()
            .name("agora-ledger-state".into())
            .spawn(move || {
                let _ = ledger.flush();
                ledger.st().state_writer = false;
            });
        if spawned.is_err() {
            // Tried again at the next tick: the change still waits.
            self.st().state_writer = false;
        }
    }

    /// Learns from one event the node records. Writes the file when an agent started, reported its session, or ended; a failed
    /// write is retried with the next one and on the next [`Self::tick`] (a full disk must never stop agents).
    pub fn observe(&self, body: &Body, now_ms: u64) {
        let dir = self.dir();
        let (write, start_writer) = {
            let mut st = self.st();
            // The kept copy changes and its write is marked pending in one step: a reader never finds neither (and reads the file).
            let mut start_writer = false;
            if let Some(agent) = keep(&mut st, body, dir.as_deref()) {
                st.mark_kept_pending(agent);
                start_writer = !std::mem::replace(&mut st.kept_writer, true);
            }
            let write = apply(&mut st, body, now_ms);
            if write {
                prune(&mut st, now_ms);
            }
            (write, start_writer)
        };
        if write {
            let _ = self.flush();
        }
        if start_writer {
            // One writer on a thread of its own: a report is recorded on the supervision thread, which must not wait for a disk, and
            // a flood of reports is written by the one writer as it goes (it writes what the ledger holds when it runs).
            let (state, write) = (Arc::clone(&self.state), Arc::clone(&self.write));
            let thread_dir = dir.clone();
            let spawned = std::thread::Builder::new()
                .name("agora-ledger-kept".into())
                .spawn(move || kept_writer(&state, &write, thread_dir.as_deref()));
            if spawned.is_err() {
                kept_writer(&self.state, &self.write, dir.as_deref());
            }
        }
    }

    fn dir(&self) -> Option<PathBuf> {
        self.path
            .as_ref()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
    }

    /// ADR-0093 (#932): what `agent` last reported of its session, as the last node recorded it (read from its file the first time),
    /// for a node that takes the agent up from the holder.
    pub fn kept_session(&self, agent: &str) -> KeptSession {
        {
            let st = self.st();
            if let Some(k) = st.kept.get(agent) {
                return k.clone();
            }
            // A change is not on disk yet (its file is about to be removed): what is kept here is the truth.
            if st.kept_pending.contains_key(agent) {
                return KeptSession::default();
            }
        }
        let file = self
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .and_then(|d| kept_file(d, agent));
        let Some(file) = file else {
            return KeptSession::default();
        };
        // Read under the write lock, so no writer removes or replaces the file meanwhile; what was read is taken in only when no change
        // came for the agent while it was read (a change marks it pending under the state lock, which is taken after the read).
        let _writing = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let read = std::fs::metadata(&file)
            .ok()
            .filter(|m| m.len() <= MAX_KEPT_BYTES)
            .and_then(|_| std::fs::read(&file).ok());
        let kept = read.map_or_else(KeptSession::default, |b| KeptSession::decode(&b, agent));
        let mut st = self.st();
        if let Some(k) = st.kept.get(agent) {
            return k.clone();
        }
        if st.kept_pending.contains_key(agent) {
            return KeptSession::default();
        }
        if kept != KeptSession::default() {
            st.kept.insert(agent.to_string(), kept.clone());
        }
        kept
    }

    /// t-18809: a new run of `agent` is about to start, which knows nothing of what an earlier one reported or was always allowed: an
    /// interruption that left the agent running kept that. In memory only, as [`Self::forget`]: no reader finds it from here on, and
    /// the next write removes the file.
    pub fn drop_kept_session(&self, agent: &str) {
        let dir = self.dir();
        let mut st = self.st();
        if let Some(agent) = drop_kept(&mut st, agent, dir.as_deref()) {
            st.mark_kept_pending(agent);
        }
    }

    /// t-18809: the agents the start that just took up what it could left running in a keeper that did not answer.
    pub fn left_running(&self) -> std::collections::BTreeSet<String> {
        let mut left = self.entries();
        left.retain(Entry::waits_for_next_start);
        left.into_iter().map(|e| e.agent_id).collect()
    }

    /// Removes kept session files from earlier processes at startup, keeping those of agents just taken up from the holder and those of
    /// agents it may have forgotten ([`Self::may_have_forgotten`]).
    /// Failed removals stay pending while this node runs, so those files cannot be read back.
    pub fn forget_kept_except(&self, keep: &[&str]) {
        let Some(dir) = self.path.as_ref().and_then(|p| p.parent()) else {
            return;
        };
        let _writing = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(list) = std::fs::read_dir(dir) else {
            return;
        };
        for f in list.flatten() {
            let name = f.file_name();
            // A write that never finished (the node ended between the temporary file and the rename) is swept too.
            if name
                .to_str()
                .is_some_and(|n| n.starts_with("kept-") && n.contains(".pb.tmp-"))
            {
                let _ = std::fs::remove_file(f.path());
                continue;
            }
            let Some(agent) = name
                .to_str()
                .and_then(|n| n.strip_prefix("kept-"))
                .and_then(|n| n.strip_suffix(".pb"))
            else {
                continue;
            };
            if !keep.contains(&agent) && !self.may_have_forgotten(agent) {
                let removed = remove_kept_file(&f.path());
                let mut st = self.st();
                st.kept.remove(agent);
                if !removed {
                    st.mark_kept_pending(agent.to_string());
                }
            }
        }
    }

    /// Shutdown safety: the node's stop began. From now on an agent's end is not recorded as one (see the module documentation).
    pub fn stopping(&self) {
        self.st().stopping = true;
    }

    /// Shutdown safety: `check` says the node's stop began, from the moment the stop request came (`agora_platform::stop_requested`, which
    /// the signal handler itself sets), before the node acts on it: an agent's end it records meanwhile counts as [`Self::stopping`].
    pub fn stops_when(&self, check: fn() -> bool) {
        self.st().stops_when = Some(check);
    }

    /// Writes what changed since the last write, if anything, and then the second copy when it is due (ADR-0079 Amendment A). A copy that
    /// cannot be written is no error: the ledger is what counts, and the next write or tick tries again.
    pub fn flush(&self) -> io::Result<()> {
        self.write_out(false)
    }

    /// [`Self::flush`]; with `copy_now` the copy is brought up to date whatever its age.
    fn write_out(&self, copy_now: bool) -> io::Result<()> {
        let _writing = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let Some(path) = &self.path else {
            let mut st = self.st();
            (st.dirty, st.state_waits) = (false, None);
            // A ledger without a folder keeps nothing on disk: what it holds is all there is to name.
            st.copy_named = named_processes(&st);
            return Ok(());
        };
        let (bytes, who, changed, named) = {
            let mut st = self.st();
            let who = who_runs(&st);
            if !st.dirty && !st.copied.due(who, copy_now) {
                return Ok(());
            }
            let bytes = ledger_bytes(&st)?;
            // Taken with the bytes: a write that fails is tried again as `unsaved_ms` says.
            st.state_waits = None;
            // t-15661: the processes these very bytes name, kept as proof only once the copy that holds them is written.
            let named = named_processes(&st);
            (bytes, who, std::mem::take(&mut st.dirty), named)
        };
        if changed {
            let written = agora_platform::write_private(path, &bytes);
            let mut st = self.st();
            st.dirty |= written.is_err();
            let unsaved = st.unsaved_ms.is_some();
            st.unsaved_ms = written.is_err().then(crate::grants::now_ms);
            st.copied.behind |= written.is_ok();
            st.say_late(path, written.is_err());
            drop(st);
            // Operational log, not UI text: once when it begins and once when it ends.
            match &written {
                Err(e) if !unsaved => crate::log_line!("ledger: not written, tried again: {e}"),
                Ok(()) if unsaved => crate::log_line!("ledger: written again"),
                _ => {}
            }
            written?;
        }
        if self.st().copied.due(who, copy_now) {
            let written =
                agora_platform::write_private(&path.with_file_name(LEDGER_COPY_FILE), &bytes);
            let now = std::time::Instant::now();
            let mut st = self.st();
            match written {
                Ok(()) => {
                    st.copied = Copied {
                        who: Some(who),
                        at: Some(now),
                        ..Copied::default()
                    };
                    st.copy_named = named;
                }
                Err(e) => {
                    if st.copied.failed.replace(now).is_none() {
                        crate::log_line!("ledger: second copy not written, tried again: {e}");
                    }
                }
            }
        }
        Ok(())
    }

    /// t-15661 (ADR-0079 Amendments A and C): whether the last second copy that was WRITTEN names `process` as `agent`'s (pid, start
    /// time and boot alike). A copy that failed, or one that names an older or another process of the agent, is no proof. Writes are
    /// ordered by one lock, so a late write never stands for a newer one.
    pub fn copy_names(&self, agent: &str, process: &agora_platform::ProcessIdentity) -> bool {
        self.st()
            .copy_named
            .get(agent)
            .is_some_and(|(pid, started, boot)| {
                process.pid > 1
                    && *pid == process.pid
                    && *started == process.started
                    && *boot == process.boot
            })
    }

    /// [`Self::flush`], and the kept session files a report changed that are not written yet (their writer threads may not have run):
    /// what the node calls when it stops cleanly, so what a kept agent reported last is on disk for the next node.
    pub fn flush_all(&self) -> io::Result<()> {
        let written = self.write_out(true);
        write_kept_pending(&self.state, &self.write, self.dir().as_deref());
        written
    }
}

/// Encodes one snapshot the reader can reopen. If it hits the byte limit before the count limit,
/// omit entries in the same order as count pruning, keeping the next id for every entry we saw.
fn ledger_bytes(st: &State) -> io::Result<Vec<u8>> {
    let head = b"{\"entries\":[";
    // ADR-0079 Amendment A: said only when it is so, so every other ledger stays as it was.
    let partial = if st.partial { "\"partial\":true," } else { "" };
    let lost = if st.lost_boot.is_empty() {
        String::new()
    } else {
        format!("\"lost_boot\":{},", Value::from(st.lost_boot.as_str()))
    };
    let tail = format!(
        "],\"next_id\":{},{partial}{lost}\"version\":{VERSION}}}",
        st.next_id
    );
    let mut entries = st
        .entries
        .values()
        .map(|e| serde_json::to_vec(&e.to_json()).map(|bytes| (e, bytes)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(io::Error::other)?;
    // Count a comma with each entry, then subtract the unused last comma when there are entries.
    let mut payload: usize = entries.iter().map(|(_, bytes)| bytes.len() + 1).sum();
    let size = |payload: usize| head.len() + payload.saturating_sub(1) + tail.len();
    let mut first = 0;
    if size(payload) > MAX_FILE_BYTES as usize {
        // The paused ones last (ADR-0210): they take at most half of the file, so none of them is ever reached.
        entries.sort_by_key(|(e, _)| {
            (
                e.pause.is_some(),
                !e.ended,
                e.last_touched(),
                e.agent_id.as_str(),
            )
        });
        for (_, bytes) in &entries {
            if size(payload) <= MAX_FILE_BYTES as usize {
                break;
            }
            payload -= bytes.len() + 1;
            first += 1;
        }
    }
    let mut out = Vec::with_capacity(size(payload));
    out.extend_from_slice(head);
    for (i, (_, bytes)) in entries[first..].iter().enumerate() {
        if i != 0 {
            out.push(b',');
        }
        out.extend_from_slice(bytes);
    }
    out.extend_from_slice(tail.as_bytes());
    debug_assert_eq!(out.len(), size(payload));
    Ok(out)
}

/// Folds one event in; true when the change must be written now.
fn apply(st: &mut State, body: &Body, now: u64) -> bool {
    match body {
        // t-606: a pending sign-in holds the id its refused start had (`agent-N`); it is never given to another start, also after a
        // restart, so a signature for that pending sign-in can never name another one.
        Body::AgentSignInRequired(a) => match id_number(&a.agent_id) {
            Some(n) if n >= st.next_id => {
                st.next_id = n.saturating_add(1);
                st.dirty = true;
                true
            }
            _ => false,
        },
        Body::WorkspaceRegistered(w) => {
            if st.workspaces.len() >= MAX_WORKSPACES && !st.workspaces.contains_key(&w.workspace_id)
            {
                // Only the ones bound to a known agent matter after their start; the rest can go.
                let keep: BTreeSet<String> = st.bound.values().cloned().collect();
                st.workspaces.retain(|k, _| keep.contains(k));
                if st.workspaces.len() >= MAX_WORKSPACES {
                    return false;
                }
            }
            st.workspaces.insert(
                w.workspace_id.clone(),
                Workspace {
                    path: bounded(&w.path),
                    git_root: bounded(&w.git_root),
                    branch: bounded(&w.branch),
                    managed: w.managed_worktree,
                },
            );
            // t-17968: a folder registered again with another branch (a `git switch` in its terminal): every agent of that folder
            // resumes on that branch's name, not on the one it started with. Found by its folder, not by `bound`, which a restart of the
            // node does not bring back: one that resumes later would announce the old branch for the folder again. Written with the
            // next write, as a registration is.
            let (path, branch) = (bounded(&w.path), bounded(&w.branch));
            for e in st.entries.values_mut() {
                if e.directory && e.folder == path && e.branch != branch {
                    e.branch = branch.clone();
                    st.dirty = true;
                }
            }
            false
        }
        Body::AgentWorkspaceBound(b) => {
            if st.bound.len() < MAX_WORKSPACES || st.bound.contains_key(&b.agent_id) {
                st.bound.insert(b.agent_id.clone(), b.workspace_id.clone());
            }
            false
        }
        Body::AgentStarted(a) => {
            if a.agent_id.is_empty() || a.agent_id.len() > MAX_FIELD {
                return false;
            }
            if let Some(n) = id_number(&a.agent_id) {
                st.next_id = st.next_id.max(n.saturating_add(1));
            }
            let workspace = if a.worktree_id.is_empty() {
                st.bound
                    .get(&a.agent_id)
                    .and_then(|w| st.workspaces.get(w))
                    .cloned()
            } else {
                None
            };
            let fresh = !st.entries.contains_key(&a.agent_id);
            let e = st.entries.entry(a.agent_id.clone()).or_default();
            let before = e.clone();
            let new_run = !a.same_process
                && (st.restarting.contains_key(&a.agent_id)
                    || <[u8; 16]>::try_from(a.run_id.as_slice()).is_ok_and(|r| e.run != Some(r)));
            if new_run {
                e.session_mismatch = false;
            }
            if !a.same_process {
                e.stop_asked = false;
                e.pause = None;
            }
            // t-9709: a new run never keeps the earlier run's adapter session, also in an entry from before (no `adapter_run`): until
            // this run's own is written, a node that takes it up finds none and ends it rather than giving it another run's. Kept only
            // for the same process, or a start that names the entry's own run (agent-246: one with no run, or one that does not read,
            // is another run as far as this can tell).
            if !a.same_process
                && (st.restarting.contains_key(&a.agent_id)
                    || !<[u8; 16]>::try_from(a.run_id.as_slice()).is_ok_and(|r| e.run == Some(r)))
            {
                e.adapter_session.clear();
                e.adapter_capabilities.clear();
                e.adapter_run = AdapterRun::Absent;
            }
            if let Some(new_session) = st.restarting.remove(&a.agent_id) {
                e.run = None;
                if new_session {
                    if !e.session_id.is_empty() && !e.prompt_revision.is_empty() {
                        e.prior_prompts
                            .retain(|(session, _)| session != &e.session_id);
                        e.prior_prompts
                            .insert(0, (e.session_id.clone(), e.prompt_revision.clone()));
                        e.prior_prompts.truncate(16);
                    }
                    e.session_id.clear();
                    e.picked = false;
                }
            }
            if fresh {
                e.agent_id = a.agent_id.clone();
                e.started_at_ms = now;
                // ADR-0155: only a first start names the first run. A process the node takes up or re-states (`same_process`) without
                // an entry is not a first start: its identity is not known, and none is made up from the run it has now.
                if !a.same_process {
                    e.first_run = <[u8; 16]>::try_from(a.run_id.as_slice()).ok();
                }
            }
            // t-6322: a start that says no run keeps the one it had (its process is the same).
            if let Ok(run) = <[u8; 16]>::try_from(a.run_id.as_slice()) {
                e.run = Some(run);
            }
            e.from_copy = false;
            e.state_late = false;
            e.kind = bounded(&a.kind);
            e.project_id = bounded(&a.project_id);
            e.parent_agent_id = bounded(&a.parent_agent_id);
            // ADR-0119: said by the start that launched it; a later `AgentStarted` of the same agent (a restart, a resume, a take-up)
            // that does not say it keeps it.
            if fresh || !a.parent_node_id.is_empty() {
                e.parent_node_id = bounded(&a.parent_node_id);
                e.parent_node_agent_id = bounded(&a.parent_node_agent_id);
            }
            if !a.start_grant_id.is_empty() {
                e.start_grant_id = bounded(&a.start_grant_id);
            }
            if let Ok(run) = <[u8; 16]>::try_from(a.parent_run_id.as_slice()) {
                e.parent_run = Some(run);
            }
            // ADR-0059: record the effective options, including the ones a cold resume reapplied.
            e.launch_options = a
                .launch_options
                .iter()
                .filter(|o| o.len() <= 32)
                .take(8)
                .cloned()
                .collect();
            e.skips_permissions = a.skips_permissions;
            e.resume_permission_reason = a
                .resume_permission_reason
                .as_deref()
                .and_then(crate::launch_options::permission_resume_reason);
            // ADR-0123: as the node applied them (bounded as the protocol says).
            e.launch_settings = a
                .launch_settings
                .iter()
                .filter(|s| s.id.len() <= 32 && s.value.len() <= 64)
                .take(8)
                .map(|s| (s.id.clone(), s.value.clone()))
                .collect();
            // ADR-0122 decision 7: what this run was given; a take-up says it again from here. An item it was not given (Amendment B
            // decision 7) is kept apart with its reason, so a take-up says it again as not given and never as given.
            e.shared_items = a
                .shared_items
                .iter()
                .filter(|i| i.not_given_code.is_empty() && shared_ref_ok(&i.name, &i.item_hash))
                .take(MAX_KEPT_SHARED)
                .map(|i| (i.name.clone(), i.item_hash.clone()))
                .collect();
            e.shared_not_given = a
                .shared_items
                .iter()
                .filter(|i| {
                    not_given_code_ok(&i.not_given_code) && shared_ref_ok(&i.name, &i.item_hash)
                })
                .take(MAX_KEPT_SHARED)
                .map(|i| {
                    (
                        i.name.clone(),
                        i.item_hash.clone(),
                        i.not_given_code.clone(),
                    )
                })
                .collect();
            match workspace {
                Some(w) => {
                    e.directory = true;
                    e.folder = w.path;
                    e.git_root = w.git_root;
                    e.branch = w.branch;
                    e.managed_worktree = w.managed;
                }
                None if !a.worktree_id.is_empty() => {
                    e.directory = false;
                    e.folder = bounded(&a.worktree_id);
                }
                // A directory agent said again without its folder (a resync of an agent the node knows) keeps what it had.
                None => {}
            }
            if let Some(session) = st.early_sessions.remove(&a.agent_id) {
                e.session_id = session;
            }
            if let Some(state) = st.early_states.remove(&a.agent_id) {
                e.last_state = state;
            }
            if let Some(revision) = st.early_prompt.remove(&a.agent_id) {
                e.prompt_revision = revision;
            }
            if st.early_picked.remove(&a.agent_id) {
                e.picked = true;
            }
            // F518970: the `done` of the run that ended says nothing of this one, which has said no state of its own yet.
            if (new_run || before.ended) && e.last_state == "done" {
                e.last_state = String::new();
            }
            // Running again (a restart after a crash, a resume): neither ended nor interrupted. Unless its exit was recorded first.
            let early = take_early_exit(&mut st.early_exits, &a.agent_id);
            e.ended = early.is_some();
            e.end = match early {
                // t-11462: a plain shell's end is never its own (see `AgentExited` below).
                Some(_) if e.kind == crate::manifests::SHELL_KIND => END_REQUEST,
                other => other.unwrap_or_default(),
            }
            .to_string();
            e.interrupted_at_ms = 0;
            // t-13860: one that ended before its start was recorded has no process to name.
            let waiting = st.early_held.iter().position(|(id, _)| id == &a.agent_id);
            if let Some((_, held)) = waiting.and_then(|i| st.early_held.remove(i)) {
                if e.run == Some(held.run) && !e.ended {
                    e.held_start(held);
                }
            }
            let changed = *e != before;
            if changed {
                e.updated_at_ms = now;
                st.dirty = true;
            }
            changed
        }
        Body::AgentSessionReported(r) => match if st.restarting.contains_key(&r.agent_id) {
            None
        } else {
            st.entries.get_mut(&r.agent_id)
        } {
            None if crate::session_files::argv_safe(&r.session_id)
                && (st.early_sessions.len() < MAX_EARLY
                    || st.early_sessions.contains_key(&r.agent_id)) =>
            {
                st.early_sessions
                    .insert(r.agent_id.clone(), r.session_id.clone());
                false
            }
            Some(e) if e.session_id != r.session_id => {
                // Only an id that may go on a command line is kept for a resume after a restart (an adapter's own id may be any
                // string in its JSON, but such an agent is then offered Start again only).
                e.session_id = if crate::session_files::argv_safe(&r.session_id) {
                    r.session_id.clone()
                } else {
                    String::new()
                };
                // The doctor audit (2026-12-17): a mismatch says the saved conversation is unchanged; once the held id changed (a
                // verified switch, ADR-0118 Amendment B) that is no longer so, and the doctor stops naming the agent.
                e.session_mismatch = false;
                e.updated_at_ms = now;
                st.dirty = true;
                true
            }
            _ => false,
        },
        Body::AgentStateChanged(s) => {
            let word = state_word(s.state);
            match st.entries.get_mut(&s.agent_id) {
                Some(e) => {
                    if e.last_state != word {
                        e.last_state = word.to_string();
                        st.dirty = true;
                        // F518981: a node that is killed, or a power loss, would otherwise leave the state of whatever wrote last.
                        st.state_waits.get_or_insert_with(std::time::Instant::now);
                    }
                }
                // Before the agent's start is recorded: held for it, never creating an entry (an entry is a running agent).
                None if !s.agent_id.is_empty()
                    && s.agent_id.len() <= MAX_FIELD
                    && (st.early_states.len() < MAX_EARLY
                        || st.early_states.contains_key(&s.agent_id)) =>
                {
                    st.early_states.insert(s.agent_id.clone(), word.to_string());
                }
                None => {}
            }
            false
        }
        // Shutdown safety: see `State::stopping`. A stop someone asked for (`STOPPED_ON_REQUEST`: the person, an agent stopping its helper)
        // is an end whenever it comes, so it is never resumed by itself.
        Body::AgentExited(x) if x.exit_code != STOPPED_ON_REQUEST && st.stopping() => false,
        Body::AgentExited(x) => match st.entries.get_mut(&x.agent_id) {
            Some(e) if !e.ended => {
                e.ended = true;
                // t-11462 (ADR-0167 Amendment C point 1): a plain shell has no agent to read mail, so its end is never its own.
                e.end = if e.kind == crate::manifests::SHELL_KIND || e.stop_asked {
                    END_REQUEST
                } else {
                    end_of(x.exit_code)
                }
                .to_string();
                e.stop_asked = false;
                e.interrupted_at_ms = 0;
                e.clear_process();
                e.updated_at_ms = now;
                let by_itself = e.end == END_SELF;
                st.dirty = true;
                if by_itself {
                    st.ended_by_itself_at.insert(x.agent_id.clone(), now);
                }
                true
            }
            // Before the agent's start is recorded: held for it (F1620), as a state is.
            None if !x.agent_id.is_empty() && x.agent_id.len() <= MAX_FIELD => {
                if !st.early_exits.iter().any(|(id, _)| id == &x.agent_id) {
                    if st.early_exits.len() >= MAX_EARLY {
                        st.early_exits.pop_front();
                    }
                    st.early_exits
                        .push_back((x.agent_id.clone(), end_of(x.exit_code)));
                }
                false
            }
            _ => false,
        },
        _ => false,
    }
}

/// Removes `agent_id`'s held exit (F1620), with its [`Entry::end`] word; `None` when there was none.
fn take_early_exit(
    exits: &mut VecDeque<(String, &'static str)>,
    agent_id: &str,
) -> Option<&'static str> {
    let i = exits.iter().position(|(x, _)| x == agent_id)?;
    exits.remove(i).map(|(_, end)| end)
}

/// t-6322: the [`Entry::end`] word of an `AgentExited`'s code: a stop someone asked for, or the run's own end.
fn end_of(exit_code: i32) -> &'static str {
    if exit_code == STOPPED_ON_REQUEST {
        END_REQUEST
    } else {
        END_SELF
    }
}

/// ADR-0079 Amendment A: the ledger is gone or was not one; what its second copy at `copy` knows, each entry marked. One that is not a
/// ledger either is set aside too. The copy may miss agents, so from here on the ledger is not whole, also at later starts.
fn from_the_copy(copy: &Path, state: &mut State, now_ms: u64) -> io::Result<()> {
    match read_ledger(copy) {
        Ok(Some(v)) => {
            take_in(state, &v);
            for e in state.entries.values_mut() {
                e.from_copy = true;
            }
            // Operational log, not UI text.
            crate::log_line!(
                "ledger: lost or not readable; {} agents known from its second copy",
                state.entries.len()
            );
        }
        Ok(None) => {
            agora_platform::set_aside(copy, &format!("unreadable-{now_ms}"))?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        // The ledger is lost and this may be the last word on who runs: the error names the file a person has to look at.
        Err(e) => return Err(io::Error::new(e.kind(), format!("{}: {e}", copy.display()))),
    }
    state.partial = true;
    // Above any id a node could have given until now, as for a ledger that was not one.
    state.next_id = state.next_id.max(now_ms / 1000);
    Ok(())
}

/// Drops entries older than [`KEEP_MS`] when the clock may be trusted, then the oldest ended ones (and then the oldest of any) above
/// [`MAX_ENTRIES`]. Running agents are never dropped by age, and paused ones (ADR-0210, at most [`MAX_PAUSED`]) neither way.
fn prune(st: &mut State, now: u64) {
    let aged = st.sweep.now(now);
    prune_aged(st, now, aged);
}

fn prune_aged(st: &mut State, now: u64, aged: bool) {
    let mut removed = Vec::new();
    st.entries.retain(|id, e| {
        let running = !e.ended && e.interrupted_at_ms == 0;
        let keep = running || !aged || e.kept_at(now);
        if !keep {
            removed.push(id.clone());
        }
        keep
    });
    if st.entries.len() > MAX_ENTRIES {
        let mut order: Vec<(bool, u64, String)> = st
            .entries
            .values()
            .filter(|e| e.pause.is_none())
            .map(|e| (!e.ended, e.last_touched(), e.agent_id.clone()))
            .collect();
        order.sort();
        let extra = st.entries.len() - MAX_ENTRIES;
        for (_, _, id) in order.into_iter().take(extra) {
            st.entries.remove(&id);
            removed.push(id);
        }
    }
    // Only the bindings of the entries dropped here go: a binding whose agent's start is not recorded yet (another agent's
    // write can land between `AgentWorkspaceBound` and `AgentStarted`) is still needed for its folder.
    for id in &removed {
        st.bound.remove(id);
    }
    if !removed.is_empty() {
        st.dirty = true;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_project_reads_back_as_the_same_project() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let entry = |id: &str| Entry {
            project_id: id.into(),
            ..Entry::default()
        };
        for p in [
            agora_core::ProjectId::new(Some("https://github.com/Owner/Repo.git"), root).unwrap(),
            agora_core::ProjectId::new(Some("git@example.com:a/b/c"), root).unwrap(),
            agora_core::ProjectId::new(None, root).unwrap(),
            agora_core::ProjectId::portable("0f8fad5b-d9cb-469f-a165-70867728950e").unwrap(),
        ] {
            assert_eq!(entry(&p.to_string()).recorded_project(), Some(p));
        }
        // ADR-0115: an id an older node wrote before folding names the same project.
        let older = entry(&format!("github.com/Owner/Repo#{root}")).recorded_project();
        assert_eq!(
            older.map(|p| p.to_string()),
            Some(format!("github.com/owner/repo#{root}"))
        );
        for id in ["", "folder:n:/x", "#nothex", "example.com/a", "id:nope"] {
            assert_eq!(entry(id).recorded_project(), None, "{id}");
        }
    }

    /// A test's folder, removed when the test ends (before, every run left one `agora-ledger-*` folder per test). Each test binds it
    /// before the ledger it opens there, so that has dropped by then.
    struct Temp(PathBuf);

    impl std::ops::Deref for Temp {
        type Target = PathBuf;
        fn deref(&self) -> &PathBuf {
            &self.0
        }
    }

    impl AsRef<Path> for Temp {
        fn as_ref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temp(name: &str) -> Temp {
        let p = std::env::temp_dir().join(format!("agora-ledger-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Temp(p)
    }

    fn started(id: &str, worktree: &str, parent: &str) -> Body {
        Body::AgentStarted(v1::AgentStarted {
            agent_id: id.into(),
            project_id: "p".into(),
            node_id: "n".into(),
            worktree_id: worktree.into(),
            kind: "fake".into(),
            level: 2,
            parent_agent_id: parent.into(),
            ..Default::default()
        })
    }

    fn state_event(id: &str, state: v1::AgentState) -> Body {
        Body::AgentStateChanged(v1::AgentStateChanged {
            agent_id: id.into(),
            state: state as i32,
            reported: false,
        })
    }

    /// t-15523: at a certain session end, an end by itself in the 10 s before is taken back (interrupted at the next start, `end`
    /// "session", never brought back by itself); an older end, an end asked for, and an end the clock puts after the session end are
    /// not. A new run clears the mark. An older node, which knows no such word, reads a plain interrupted agent.
    #[test]
    fn an_end_by_itself_just_before_the_session_end_is_taken_back() {
        let dir = temp("session-end");
        let l = Ledger::open(&dir, 1).unwrap();
        let ids = ["agent-1", "agent-2", "agent-3", "agent-4", "agent-5"];
        for id in ids {
            l.observe(&started(id, "/wt/a", ""), 1_000);
        }
        let exited = |id: &str, code: i32, at: u64| {
            l.observe(
                &Body::AgentExited(v1::AgentExited {
                    agent_id: id.into(),
                    exit_code: code,
                    ..Default::default()
                }),
                at,
            );
        };
        // The session's end is heard at 20_000.
        exited("agent-1", 0, 17_000); // 3 s before: taken back
        exited("agent-2", 0, 9_000); // 11 s before: stays ended
        exited("agent-3", STOPPED_ON_REQUEST, 19_000); // a stop someone asked for: stays
        exited("agent-4", 0, 25_000); // after it on this clock (a clock that jumped): stays
                                      // agent-5 runs on: not ended, nothing to take back.
        assert_eq!(l.take_back_session_ends(20_000), ["agent-1"]);
        let one = l.get("agent-1").unwrap();
        assert_eq!((one.ended, one.end.as_str()), (false, END_SESSION));
        assert!(one.never_by_itself());
        assert_eq!(l.get("agent-2").unwrap().end, END_SELF);
        assert_eq!(l.get("agent-3").unwrap().end, END_REQUEST);
        assert_eq!(l.get("agent-4").unwrap().end, END_SELF);
        // Taken back once: a second look takes nothing more.
        assert!(l.take_back_session_ends(20_100).is_empty());
        l.flush().unwrap();
        drop(l);

        // An older node keeps only the words it knows: to it "session" is such an unknown word, and the entry reads as a plain
        // interrupted one (brought back by itself under `resume = "auto"`: the downgrade case the build note names).
        let file = dir.join(LEDGER_DIR).join(LEDGER_FILE);
        let text = std::fs::read_to_string(&file).unwrap();
        let older = text
            .replacen("\"end\":\"session\"", "\"end\":\"a-later-word\"", 1)
            .replacen("\"end\": \"session\"", "\"end\": \"a-later-word\"", 1);
        assert_ne!(older, text, "the word is on disk");
        let older_dir = temp("session-end-older");
        std::fs::create_dir_all(older_dir.join(LEDGER_DIR)).unwrap();
        std::fs::write(older_dir.join(LEDGER_DIR).join(LEDGER_FILE), older).unwrap();
        let o = Ledger::open(&older_dir, 60_000).unwrap();
        let one = o.get("agent-1").unwrap();
        assert!(one.interrupted());
        assert_eq!(one.end, "");
        assert!(!one.never_by_itself());
        drop(o);

        // The next start: interrupted, its word kept, never by itself; the ended ones stay ended.
        let l = Ledger::open(&dir, 60_000).unwrap();
        let one = l.get("agent-1").unwrap();
        assert!(one.interrupted());
        assert_eq!(one.end, END_SESSION);
        assert!(one.never_by_itself());
        for id in ["agent-2", "agent-3", "agent-4"] {
            assert!(l.get(id).unwrap().ended, "{id}");
        }
        assert!(l.get("agent-5").unwrap().interrupted());
        assert!(!l.get("agent-5").unwrap().never_by_itself());
        // A new run clears the mark.
        l.observe(&started("agent-1", "/wt/a", ""), 61_000);
        let one = l.get("agent-1").unwrap();
        assert_eq!((one.ended, one.end.as_str()), (false, ""));
        assert!(!one.never_by_itself());
    }

    /// t-14149: a stop that was asked for is on disk before the agent's process ended. The next node finds it, records the end that was
    /// asked for, and a new run of the agent starts without it. An ended agent is not marked.
    #[test]
    fn a_stop_that_was_asked_for_is_kept_until_the_end_or_a_new_run() {
        let dir = temp("stop-asked");
        let l = Ledger::open(&dir, 1).unwrap();
        for id in ["agent-1", "agent-2", "agent-3", "agent-4"] {
            l.observe(&started(id, "/wt/a", ""), 1);
        }
        l.observe(
            &Body::AgentExited(v1::AgentExited {
                agent_id: "agent-3".into(),
                ..Default::default()
            }),
            2,
        );
        l.ask_stop(&["agent-1", "agent-2", "agent-3", "agent-9"], 3);
        // The node ends here, without a flush of its own.
        drop(l);

        let l = Ledger::open(&dir, 4).unwrap();
        let ids = |l: &Ledger| -> Vec<String> {
            l.stops_left().into_iter().map(|e| e.agent_id).collect()
        };
        assert_eq!(ids(&l), ["agent-1", "agent-2"]);
        l.end_stop_left("agent-1", 5);
        l.observe(&started("agent-2", "/wt/a", ""), 5);
        drop(l);

        let l = Ledger::open(&dir, 6).unwrap();
        assert!(ids(&l).is_empty());
        let one = l.get("agent-1").unwrap();
        assert_eq!((one.ended, one.end.as_str()), (true, END_REQUEST));
        assert_eq!(l.get("agent-3").unwrap().end, END_SELF);
        assert!(l.get("agent-2").unwrap().interrupted());
        assert!(l.get("agent-4").unwrap().interrupted());
        // An end that comes while the stop is on its way was asked for, whatever its code.
        l.ask_stop(&["agent-4"], 7);
        l.observe(
            &Body::AgentExited(v1::AgentExited {
                agent_id: "agent-4".into(),
                ..Default::default()
            }),
            8,
        );
        let four = l.get("agent-4").unwrap();
        assert_eq!((four.end.as_str(), four.stop_asked), (END_REQUEST, false));
        // So is one that comes inside the wait before a restart, also when the node gave up on it in that moment.
        l.observe(&started("agent-5", "/wt/a", ""), 9);
        l.crash_wait("agent-5", 10);
        l.ask_stop(&["agent-5"], 11);
        l.end_in_wait("agent-5", false, 12);
        let five = l.get("agent-5").unwrap();
        assert_eq!((five.end.as_str(), five.stop_asked), (END_REQUEST, false));
    }

    fn pause(id: &str) -> Pause {
        Pause {
            id: id.into(),
            go_on: true,
            busy: true,
            boot: "windows:7".into(),
            code: String::new(),
        }
    }

    fn exit(id: &str, code: i32) -> Body {
        Body::AgentExited(v1::AgentExited {
            agent_id: id.into(),
            exit_code: code,
            ..Default::default()
        })
    }

    /// ADR-0210 section 4: the mark is on disk before the process ends. A node killed right after it leaves the agent to the next one,
    /// which records it paused; one that ended meanwhile, whatever its code, is paused too. A new run is not.
    #[test]
    fn a_pause_is_on_disk_before_the_stop_and_kept_after_it() {
        let dir = temp("pause");
        let l = Ledger::open(&dir, 1).unwrap();
        for id in ["agent-10", "agent-2", "agent-3", "agent-4"] {
            l.observe(&started(id, "/wt/a", ""), 1);
        }
        l.observe(&exit("agent-4", 0), 2);
        assert!(l.pause_stop("agent-2", &pause("p-1"), 3).unwrap());
        assert!(l.pause_stop("agent-10", &pause("p-1"), 3).unwrap());
        assert!(l.pause_stop("agent-10", &pause("p-1"), 3).unwrap(), "again");
        // Ended already, or never held: nothing to pause.
        assert!(!l.pause_stop("agent-4", &pause("p-1"), 3).unwrap());
        assert!(!l.pause_stop("agent-9", &pause("p-1"), 3).unwrap());
        // Marked, but its process has not ended yet.
        assert!(l.paused().is_empty());
        l.observe(&exit("agent-10", 0), 4);
        // The node is killed here.
        drop(l);

        let l = Ledger::open(&dir, 5).unwrap();
        let left: Vec<String> = l.stops_left().into_iter().map(|e| e.agent_id).collect();
        assert_eq!(left, ["agent-2"]);
        l.end_stop_left("agent-2", 6);
        drop(l);
        let l = Ledger::open(&dir, 7).unwrap();
        let ids: Vec<String> = l.paused().into_iter().map(|e| e.agent_id).collect();
        assert_eq!(ids, ["agent-2", "agent-10"], "by number");
        let two = l.get("agent-2").unwrap();
        assert_eq!(two.paused(), Some(&pause("p-1")));
        assert_eq!((two.end.as_str(), two.stop_asked), (END_REQUEST, false));
        assert!(l.get("agent-3").unwrap().interrupted(), "not in the pause");
        l.observe(&started("agent-2", "/wt/a", ""), 8);
        drop(l);
        let l = Ledger::open(&dir, 9).unwrap();
        assert_eq!(l.get("agent-2").unwrap().pause, None);
        assert!(l.get("agent-2").unwrap().interrupted());
    }

    /// ADR-0210 section 4: a mark that cannot be written is an error, and no mark stays: the agent runs on, also in the file that is
    /// written once there is room.
    #[test]
    fn an_agent_whose_pause_cannot_be_written_is_not_paused() {
        let dir = temp("pause-refused");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        let path = dir.join(LEDGER_DIR).join(LEDGER_FILE);
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(l.pause_stop("agent-1", &pause("p-1"), 2).is_err());
        let one = l.get("agent-1").unwrap();
        assert_eq!((one.stop_asked, one.pause, one.ended), (false, None, false));
        std::fs::remove_dir(&path).unwrap();
        l.flush().unwrap();
        drop(l);
        let l = Ledger::open(&dir, 3).unwrap();
        assert!(l.stops_left().is_empty());
        assert!(l.get("agent-1").unwrap().interrupted());
        // And with room it is paused.
        l.observe(&started("agent-1", "/wt/a", ""), 4);
        assert!(l.pause_stop("agent-1", &pause("p-2"), 5).unwrap());
        // Asked again while the disk refuses: an error, but the mark of the first call stands, whose caller may be ending the process.
        l.observe(&state_event("agent-1", v1::AgentState::Idle), 6);
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(l.pause_stop("agent-1", &pause("p-2"), 6).is_err());
        let one = l.get("agent-1").unwrap();
        assert_eq!((one.stop_asked, one.pause), (true, Some(pause("p-2"))));
        std::fs::remove_dir(&path).unwrap();
        // An id that could not be read back is refused, not written.
        assert!(l.pause_stop("agent-1", &pause(""), 6).is_err());
        assert!(l.pause_stop("agent-1", &pause("a b"), 6).is_err());
    }

    /// ADR-0210: a person's own stop wins, whichever of the two comes first, and after the end too: such an agent is not paused.
    #[test]
    fn a_persons_stop_wins_over_a_pause() {
        let l = Ledger::in_memory();
        for id in ["agent-1", "agent-2", "agent-3"] {
            l.observe(&started(id, "/wt/a", ""), 1);
        }
        l.ask_stop(&["agent-1"], 2);
        assert!(!l.pause_stop("agent-1", &pause("p-1"), 3).unwrap());
        assert!(l.pause_stop("agent-2", &pause("p-1"), 3).unwrap());
        l.ask_stop(&["agent-2"], 4);
        assert!(l.pause_stop("agent-3", &pause("p-1"), 4).unwrap());
        for id in ["agent-1", "agent-2", "agent-3"] {
            l.observe(&exit(id, STOPPED_ON_REQUEST), 5);
        }
        let paused = || -> Vec<String> { l.paused().into_iter().map(|e| e.agent_id).collect() };
        assert_eq!(paused(), ["agent-3"]);
        assert_eq!(l.get("agent-2").unwrap().end, END_REQUEST);
        // A resume for mail that failed is no person's word; `agora agent standby ID off` and a stop are.
        assert!(!l.end_by_failed_resume("agent-3", 6));
        assert_eq!(paused(), ["agent-3"]);
        assert!(l.end_by_request("agent-3", 7));
        assert!(paused().is_empty());
        assert!(!l.end_by_request("agent-3", 8), "nothing left to change");
    }

    /// ADR-0210 section 6: the one try to go on by itself is on disk before the agent is started; not written, it is not taken.
    #[test]
    fn a_paused_agent_goes_on_by_itself_once() {
        let dir = temp("go-on-once");
        let mut l = Ledger::open(&dir, 1).unwrap();
        let with = |go_on| Pause {
            go_on,
            ..pause("p-1")
        };
        let on = with(true);
        for (id, p) in [("agent-1", &on), ("agent-2", &with(false))] {
            l.observe(&started(id, "/wt/a", ""), 1);
            assert!(l.pause_stop(id, p, 2).unwrap());
            assert!(!l.go_on_once(id, "p-1", 3).unwrap(), "it runs still");
            l.observe(&exit(id, STOPPED_ON_REQUEST), 2);
        }
        let file = l.path.replace(dir.join("no/such/folder/ledger.json"));
        l.go_on_once("agent-1", "p-1", 3).unwrap_err();
        l.path = file;
        assert_eq!(l.get("agent-1").unwrap().paused(), Some(&on));
        assert_eq!(l.get("agent-1").unwrap().auto_resumed_at_ms, 0);
        assert!(!l.go_on_once("agent-1", "p-2", 3).unwrap());
        assert!(!l.go_on_once("agent-2", "p-1", 3).unwrap(), "it waits");
        assert!(l.go_on_once("agent-1", "p-1", 3).unwrap());
        assert!(!l.go_on_once("agent-1", "p-1", 4).unwrap());
        drop(l);
        let e = Ledger::open(&dir, 5).unwrap().get("agent-1").unwrap();
        assert!(!e.paused().unwrap().go_on && e.auto_resumed_at_ms == 3);
    }

    /// ADR-0210 section 4: a paused agent is not dropped by age, by count or by the file's size, and stays offered; a stopped one goes.
    #[test]
    fn a_paused_agent_is_never_dropped() {
        let dir = temp("pause-kept");
        let l = Ledger::open(&dir, 1).unwrap();
        for id in ["agent-1", "agent-2"] {
            l.observe(&started(id, "/wt/a", ""), 1);
        }
        assert!(l.pause_stop("agent-1", &pause("p-1"), 2).unwrap());
        for id in ["agent-1", "agent-2"] {
            l.observe(&exit(id, STOPPED_ON_REQUEST), 2);
        }
        let late = 2 + KEEP_MS + 1;
        let ids = |v: Vec<Entry>| -> Vec<String> { v.into_iter().map(|e| e.agent_id).collect() };
        assert_eq!(ids(l.ended(late)), ["agent-1"]);
        // Nor does a clean-up take its folder or its saved conversation, as it may those of the one that ended.
        assert_eq!(l.get("agent-1").unwrap().ended_for_good(), None);
        assert_eq!(l.get("agent-2").unwrap().ended_for_good(), Some(2));
        assert!(l.restartable("agent-1", late).is_some());
        assert!(l.restartable("agent-2", late).is_none());
        prune_aged(&mut l.st(), late, true);
        assert!(l.get("agent-1").is_some() && l.get("agent-2").is_none());
        drop(l);
        // By count: it is the oldest of more ended ones than are kept.
        let mut l = Ledger::open(&dir, 3).unwrap();
        l.path = None;
        for i in 0..(MAX_ENTRIES + 5) {
            let id = format!("agent-{}", i + 10);
            l.observe(&started(&id, "/wt/x", ""), 100 + i as u64);
            l.observe(&exit(&id, 0), 100 + i as u64);
        }
        assert_eq!(l.st().entries.len(), MAX_ENTRIES);
        assert_eq!(ids(l.paused()), ["agent-1"]);
        // By size: entries that do not fit in the file together.
        let folder = format!("/{}", vec!["p".repeat(248); 16].join("/"));
        for i in 0..MAX_ENTRIES {
            let id = format!("agent-{}", i + 1_000);
            directory_start(&l, &id, &folder, 10_000 + i as u64);
        }
        let bytes = ledger_bytes(&l.st()).unwrap();
        let file: Value = serde_json::from_slice(&bytes).unwrap();
        let rows = file["entries"].as_array().unwrap();
        assert!(rows.len() < MAX_ENTRIES, "nothing had to go");
        let one = rows.iter().find(|r| r["agent_id"] == "agent-1").unwrap();
        assert_eq!(Entry::from_json(one).unwrap().paused(), Some(&pause("p-1")));
    }

    /// ADR-0210: "Resume all" goes by this order, so an agent comes before the helpers it started, whose ids are always higher; and why one
    /// did not come back is still known after a restart of the node.
    #[test]
    fn paused_agents_are_in_the_order_they_were_started_and_keep_the_reason() {
        let dir = temp("pause-order");
        let l = Ledger::open(&dir, 1).unwrap();
        for id in ["agent-10", "agent-9", "agent-100"] {
            l.observe(&started(id, "/wt/a", ""), 1);
            assert!(l.pause_stop(id, &pause("p-1"), 2).unwrap());
            l.observe(&exit(id, STOPPED_ON_REQUEST), 3);
        }
        l.set_pause_code("agent-9", "p-1", "agent.folder_changed");
        l.set_pause_code("agent-10", "p-2", "agent.folder_changed");
        drop(l);
        let l = Ledger::open(&dir, 4).unwrap();
        let of = |e: Entry| (e.agent_id.clone(), e.paused().unwrap().code.clone());
        let all: Vec<_> = l.paused().into_iter().map(of).collect();
        let row = |id: &str, code: &str| (id.to_string(), code.to_string());
        assert_eq!(
            all,
            [
                row("agent-9", "agent.folder_changed"),
                row("agent-10", ""),
                row("agent-100", "")
            ]
        );
        l.set_pause_code("agent-9", "p-1", "");
        assert_eq!(l.get("agent-9").unwrap().paused(), Some(&pause("p-1")));
    }

    /// ADR-0210: what is never dropped is bounded, by count and by size, and asked for before anyone is told.
    #[test]
    fn a_pause_that_would_not_fit_is_refused_before_it_begins() {
        let l = Ledger::in_memory();
        let ids: Vec<String> = (1..=MAX_PAUSED + 1).map(|i| format!("agent-{i}")).collect();
        for id in &ids {
            l.observe(&started(id, "/wt/a", ""), 1);
        }
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        assert!(l.pause_fits(&ids[1..]));
        assert!(!l.pause_fits(&ids));
        // The ones paused already count, and are not counted twice.
        assert!(l.pause_stop(ids[0], &pause("p-1"), 2).unwrap());
        assert!(!l.pause_fits(&ids[1..]));
        assert!(l.pause_fits(&ids[..MAX_PAUSED]));
        // Fewer, with entries too large: each folder is written twice (the folder and its Git root), about 8 KiB for one agent.
        let l = Ledger::in_memory();
        let folder = format!("/{}", vec!["p".repeat(248); 16].join("/"));
        let ids: Vec<String> = (1..=MAX_PAUSED).map(|i| format!("agent-{i}")).collect();
        for id in &ids {
            directory_start(&l, id, &folder, 1);
            l.st().entries.get_mut(id).unwrap().git_root = folder.clone();
        }
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        assert!(l.pause_fits(&ids[..MAX_PAUSED / 2]));
        assert!(!l.pause_fits(&ids));
        assert!(
            l.paused().is_empty() && l.stops_left().is_empty(),
            "only asked"
        );
    }

    /// ADR-0210 section 4: a node from before the pause knows only the stop: it writes the entry without these fields, and nothing
    /// brings the agent back by itself. A pause that does not read well is a plain stop too.
    #[test]
    fn a_pause_an_older_node_wrote_over_is_a_plain_stop() {
        let l = Ledger::in_memory();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        assert!(l.pause_stop("agent-1", &pause("p-1"), 2).unwrap());
        l.observe(&exit("agent-1", STOPPED_ON_REQUEST), 3);
        let whole = l.get("agent-1").unwrap().to_json();
        assert_eq!(whole["end"], END_REQUEST, "all an older node reads");
        assert_eq!(whole["ended"], true);
        let with = |k: &str, to: Option<Value>| {
            let mut v = whole.clone();
            let o = v.as_object_mut().unwrap();
            match to {
                Some(to) => o.insert(k.into(), to),
                None => o.remove(k),
            };
            Entry::from_json(&v).unwrap()
        };
        for e in [
            with("pause_id", None),
            with("pause_id", Some(json!("../x"))),
            with("pause_id", Some(json!(7))),
        ] {
            assert_eq!((e.paused(), e.end.as_str()), (None, END_REQUEST));
        }
        // Without its boot or the person's word it stays paused, and waits.
        assert_eq!(with("pause_boot", None).paused().unwrap().boot, "");
        assert!(!with("pause_go_on", None).paused().unwrap().go_on);
    }

    /// t-6413 (F2650): the resumes for mail of the last hour are kept, at most three per agent, through a restart of the node, and
    /// read back from a given time.
    #[test]
    fn resumes_for_mail_are_kept_within_the_hour_through_a_restart() {
        let dir = temp("mail-resumes");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        let hour = 3_600_000;
        for t in [10, 20, 30, 40] {
            l.note_mail_resume("agent-1", t).unwrap();
        }
        assert_eq!(
            l.get("agent-1").unwrap().mail_resumes_ms,
            vec![20, 30, 40],
            "at most three"
        );
        l.note_mail_resume("agent-1", 40 + hour).unwrap();
        assert_eq!(
            l.get("agent-1").unwrap().mail_resumes_ms,
            vec![40 + hour],
            "the hour's only"
        );
        l.note_mail_resume("agent-9", 5).unwrap();
        drop(l);
        let again = Ledger::open(&dir, 2).unwrap();
        assert_eq!(
            again.mail_resumes_since(41),
            vec![("agent-1".to_string(), vec![40 + hour])]
        );
        assert!(again.mail_resumes_since(41 + hour).is_empty());
    }

    /// t-6472: a resume for mail whose time cannot be written says so, so the node does not make it.
    #[cfg(unix)]
    #[test]
    fn a_mail_resume_that_cannot_be_written_says_so() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("mail-resume-unwritten");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        assert!(l.note_mail_resume("agent-1", 10).is_ok());
        let ledger_dir = dir.join(LEDGER_DIR);
        std::fs::set_permissions(&ledger_dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        // Root writes through the mode: nothing to show there.
        let probe = std::fs::write(ledger_dir.join("probe"), b"x").is_err();
        let refused = l.note_mail_resume("agent-1", 20);
        std::fs::set_permissions(&ledger_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        if probe {
            assert!(refused.is_err());
        }
    }

    /// t-6413: the owner's no after a run's own end (a person's stop of an ended agent, standby off) is written as a stop asked for,
    /// kept through a restart of the node, and only for an ended entry: a running one, an unknown one and one already so are left.
    #[test]
    fn a_no_after_its_own_end_is_kept_as_a_stop_asked_for() {
        let exited = |id: &str, code: i32| {
            Body::AgentExited(v1::AgentExited {
                agent_id: id.into(),
                exit_code: code,
                ..Default::default()
            })
        };
        let dir = temp("end-by-request");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        l.observe(&started("agent-2", "/wt/b", ""), 1);
        l.observe(&exited("agent-1", 0), 2);
        assert_eq!(l.get("agent-1").unwrap().end, END_SELF);
        assert!(l.end_by_request("agent-1", 3));
        assert_eq!(l.get("agent-1").unwrap().end, END_REQUEST);
        assert!(!l.end_by_request("agent-1", 4), "already so");
        assert!(!l.end_by_request("agent-2", 4), "still running");
        assert_eq!(l.get("agent-2").unwrap().end, "");
        assert!(!l.end_by_request("agent-9", 4), "unknown");
        // F2651: a failed resume is its own word, and never turns a person's no into it.
        assert!(
            !l.end_by_failed_resume("agent-1", 4),
            "a person's no is kept"
        );
        l.observe(&started("agent-3", "/wt/c", ""), 4);
        l.observe(&exited("agent-3", 0), 5);
        assert!(l.end_by_failed_resume("agent-3", 6));
        assert_eq!(l.get("agent-3").unwrap().end, END_RESUME_FAILED);
        drop(l);
        let again = Ledger::open(&dir, 5).unwrap();
        assert_eq!(
            again.get("agent-1").unwrap().end,
            END_REQUEST,
            "kept through a restart"
        );
        assert_eq!(again.get("agent-3").unwrap().end, END_RESUME_FAILED);
    }

    /// t-13332: a stop the disk refused to keep (here a folder stands where the file goes) is written by itself once there is room, so a
    /// node killed after that never takes the agent for an interrupted one it may bring back. Before, only the next start or end of
    /// any agent wrote it.
    #[test]
    fn a_stop_the_disk_refused_is_kept_as_soon_as_there_is_room() {
        let dir = temp("refused");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        let path = dir.join(LEDGER_DIR).join(LEDGER_FILE);
        let kept = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        l.observe(
            &Body::AgentExited(v1::AgentExited {
                agent_id: "agent-1".into(),
                exit_code: STOPPED_ON_REQUEST,
                ..Default::default()
            }),
            2,
        );
        let now = crate::grants::now_ms();
        l.tick(now + 2_000);
        // Room again: the file as it was before the stop.
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(&path, kept).unwrap();
        l.tick(now + 4_000);
        drop(l);
        let again = Ledger::open(&dir, 3).unwrap();
        assert!(again.get("agent-1").unwrap().ended);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// ADR-0060 Amendment D: the node dies while the disk still refuses the ledger. The next one marks every agent the ledger has as not
    /// ended, once, and a mark goes only when the agent runs again.
    #[test]
    fn a_node_that_died_with_its_ledger_late_marks_who_was_running() {
        let dir = temp("late");
        let l = Ledger::open(&dir, 1).unwrap();
        let folder = dir.join(LEDGER_DIR);
        let is_late = || {
            (
                folder.join(LATE_FILE).exists(),
                folder.join(NOT_LATE_FILE).exists(),
            )
        };
        assert_eq!(is_late(), (false, true));
        for id in ["agent-1", "agent-2", "agent-3"] {
            l.observe(&started(id, "/wt/a", ""), 1);
        }
        let exit = |id: &str| {
            Body::AgentExited(v1::AgentExited {
                agent_id: id.into(),
                exit_code: STOPPED_ON_REQUEST,
                ..Default::default()
            })
        };
        l.observe(&exit("agent-3"), 2);
        // The disk refuses the ledger: here a folder stands where it goes.
        let path = folder.join(LEDGER_FILE);
        let kept = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        l.observe(&exit("agent-1"), 3);
        assert_eq!(is_late(), (true, false));
        drop(l);
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(&path, &kept).unwrap();

        let l = Ledger::open(&dir, 4).unwrap();
        let marks =
            |l: &Ledger| -> Vec<bool> { l.entries().iter().map(|e| e.state_late).collect() };
        assert_eq!(marks(&l), [true, true, false], "agent-3 had ended");
        assert_eq!(is_late(), (false, true), "written: not late any more");
        assert!(l.get("agent-1").unwrap().interrupted(), "still offered");
        // The mark is the agent's, not that one start's.
        drop(l);
        let l = Ledger::open(&dir, 5).unwrap();
        assert_eq!(marks(&l), [true, true, false]);
        l.observe(&started("agent-1", "/wt/a", ""), 6);
        drop(l);
        let l = Ledger::open(&dir, 7).unwrap();
        assert_eq!(marks(&l), [false, true, false]);
    }

    /// ADR-0060 Amendment D: a write that failed and then succeeded marks nobody, and neither does a home from before.
    #[test]
    fn a_ledger_that_was_late_for_a_while_marks_nobody() {
        let dir = temp("late-while");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        let folder = dir.join(LEDGER_DIR);
        let path = folder.join(LEDGER_FILE);
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        l.observe(&started("agent-2", "/wt/a", ""), 2);
        assert!(folder.join(LATE_FILE).exists());
        std::fs::remove_dir(&path).unwrap();
        l.flush().unwrap();
        assert!(!folder.join(LATE_FILE).exists());
        drop(l);
        // As an earlier Agora left it: neither file there.
        std::fs::remove_file(folder.join(NOT_LATE_FILE)).unwrap();
        let l = Ledger::open(&dir, 3).unwrap();
        assert_eq!(l.entries().len(), 2);
        assert!(l.entries().iter().all(|e| !e.state_late));
        // The name cannot be changed: the ledger goes on as before.
        std::fs::remove_file(folder.join(NOT_LATE_FILE)).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        l.observe(&started("agent-3", "/wt/a", ""), 4);
        std::fs::remove_dir(&path).unwrap();
        l.flush().unwrap();
        assert_eq!(read_entries(&dir).unwrap().len(), 3);
    }

    /// ADR-0060 Amendment C: what the node says an ended agent offers a person: a restart while the ledger keeps the run, unless it
    /// failed to resume; resumable when the node holds its session id.
    #[test]
    fn the_restart_an_ended_agent_offers_follows_its_end_and_its_session() {
        let exited = |id: &str, code: i32| {
            Body::AgentExited(v1::AgentExited {
                agent_id: id.into(),
                exit_code: code,
                ..Default::default()
            })
        };
        let l = Ledger::open(&temp("restart-offer"), 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        assert_eq!(l.restart_offer("agent-1"), Some(false), "no session id yet");
        l.observe(&exited("agent-1", 0), 2);
        assert_eq!(l.restart_offer("agent-1"), Some(false), "ended by itself");
        assert!(l.end_by_request("agent-1", 3));
        assert_eq!(
            l.restart_offer("agent-1"),
            Some(false),
            "stopped on request"
        );
        l.observe(&started("agent-3", "/wt/c", ""), 4);
        l.observe(&exited("agent-3", 0), 5);
        assert!(l.end_by_failed_resume("agent-3", 6));
        assert_eq!(l.restart_offer("agent-3"), None, "failed to resume");
        assert_eq!(l.restart_offer("agent-9"), None, "never held");
    }

    /// t-11462 (ADR-0167 Amendment C point 1): a plain shell's end is never its own, whatever its exit code, even an exit held before
    /// its start; and a shell an older node recorded as `self` is never offered for dormancy.
    #[test]
    fn a_plain_shells_end_is_never_its_own() {
        let shell = |id: &str, run: u8| {
            Body::AgentStarted(v1::AgentStarted {
                agent_id: id.into(),
                project_id: "p".into(),
                node_id: "n".into(),
                worktree_id: "/wt/s".into(),
                kind: crate::manifests::SHELL_KIND.into(),
                run_id: vec![run; 16],
                ..Default::default()
            })
        };
        let exited = |id: &str, code: i32| {
            Body::AgentExited(v1::AgentExited {
                agent_id: id.into(),
                exit_code: code,
                ..Default::default()
            })
        };
        let l = Ledger::in_memory();
        l.observe(&shell("agent-1", 1), 1);
        l.observe(&exited("agent-1", 0), 2);
        assert_eq!(l.get("agent-1").unwrap().end, END_REQUEST, "a typed exit");
        l.observe(&shell("agent-2", 2), 1);
        l.observe(&exited("agent-2", 1), 2);
        assert_eq!(l.get("agent-2").unwrap().end, END_REQUEST, "any code");
        // The exit came before the start was recorded (F1620).
        l.observe(&exited("agent-3", 0), 1);
        l.observe(&shell("agent-3", 3), 2);
        assert_eq!(l.get("agent-3").unwrap().end, END_REQUEST, "held exit");
        // An agent's own end is still its own.
        l.observe(&started("agent-4", "/wt/a", ""), 1);
        l.observe(&exited("agent-4", 0), 2);
        assert_eq!(l.get("agent-4").unwrap().end, END_SELF);
        // A shell an older node wrote as `self`.
        l.observe(&shell("agent-5", 5), 1);
        l.observe(&exited("agent-5", 0), 2);
        l.st().entries.get_mut("agent-5").unwrap().end = END_SELF.into();
        let offered: Vec<String> = l
            .ended_by_itself(0)
            .into_iter()
            .map(|e| e.agent_id)
            .collect();
        assert!(!offered.contains(&"agent-5".to_string()), "{offered:?}");
        assert!(!offered.iter().any(|id| id != "agent-4"), "{offered:?}");
    }

    /// ADR-0169 Amendment E, ADR-0197: the level of a run is said with the run it is of; never for an
    /// entry without a level or a run (an older node's), for one that ended, or for one whose stop was asked for.
    #[test]
    fn a_runs_launched_level_is_said_only_while_that_run_goes_on() {
        let dir = temp("launched-level");
        let l = Ledger::open(&dir, 1).unwrap();
        assert_eq!(l.launched_level("agent-1"), None, "no entry");
        for id in ["agent-1", "agent-2"] {
            l.observe(&started(id, "/wt/a", ""), 1);
        }
        let set = |id: &str, run: Option<[u8; 16]>, level: Option<&str>| {
            let mut st = l.st();
            let e = st.entries.get_mut(id).unwrap();
            (e.run, e.confinement) = (run, level.map(str::to_string));
        };
        set("agent-1", None, Some("off"));
        assert_eq!(l.launched_level("agent-1"), None, "no run");
        set("agent-1", Some([1; 16]), None);
        assert_eq!(l.launched_level("agent-1"), None, "no level");
        set("agent-1", Some([1; 16]), Some("off"));
        set("agent-2", Some([2; 16]), Some("worktree"));
        assert_eq!(l.launched_level("agent-1"), Some(([1; 16], "off".into())));
        l.st().entries.get_mut("agent-1").unwrap().stop_asked = true;
        assert_eq!(l.launched_level("agent-1"), None, "its stop was asked for");
        l.observe(
            &Body::AgentExited(v1::AgentExited {
                agent_id: "agent-2".into(),
                ..Default::default()
            }),
            2,
        );
        assert_eq!(l.launched_level("agent-2"), None, "it ended");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-6322 (ADR-0167 Amendment B): why a run ended is kept: `self` for its own exit, `request` for a stop someone asked for; an exit
    /// held before the start keeps its word; a restart clears it; it is kept through a restart of the node, and an entry from before
    /// (no word, or one this node does not write) is not known.
    #[test]
    fn why_a_run_ended_is_kept_and_a_new_run_clears_it() {
        let exited = |id: &str, code: i32| {
            Body::AgentExited(v1::AgentExited {
                agent_id: id.into(),
                exit_code: code,
                ..Default::default()
            })
        };
        let dir = temp("end-cause");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        l.observe(&started("agent-2", "/wt/b", ""), 1);
        assert_eq!(l.get("agent-1").unwrap().end, "", "running");
        l.observe(&exited("agent-1", 0), 2);
        l.observe(&exited("agent-2", STOPPED_ON_REQUEST), 2);
        assert_eq!(l.get("agent-1").unwrap().end, END_SELF);
        assert_eq!(l.get("agent-2").unwrap().end, END_REQUEST);
        // An exit recorded before its start keeps its word.
        l.observe(&exited("agent-3", STOPPED_ON_REQUEST), 3);
        l.observe(&started("agent-3", "/wt/c", ""), 4);
        assert_eq!(
            (
                l.get("agent-3").unwrap().ended,
                l.get("agent-3").unwrap().end.as_str()
            ),
            (true, END_REQUEST)
        );
        l.flush().unwrap();
        drop(l);
        let l = Ledger::open(&dir, 10).unwrap();
        assert_eq!(
            l.get("agent-1").unwrap().end,
            END_SELF,
            "kept through a restart of the node"
        );
        // Running again (a resume): not ended, no word.
        l.observe(&started("agent-1", "/wt/a", ""), 11);
        assert_eq!(
            (
                l.get("agent-1").unwrap().ended,
                l.get("agent-1").unwrap().end.as_str()
            ),
            (false, "")
        );
        l.flush().unwrap();
        drop(l);
        // A word this node does not write, or none (a file from before), is not known.
        let file = dir.join(LEDGER_DIR).join(LEDGER_FILE);
        let text = std::fs::read_to_string(&file)
            .unwrap()
            .replace("\"request\"", "\"later\"");
        std::fs::write(&file, text).unwrap();
        let l = Ledger::open(&dir, 20).unwrap();
        assert_eq!(l.get("agent-2").unwrap().end, "");
    }

    /// t-577: the level a run was launched with and the one a launch would get now are kept through a restart of the node; a take-up
    /// (no level of its own) keeps what was written, and a word the node does not write is not known.
    #[test]
    fn a_runs_confinement_and_the_next_launchs_are_kept_and_a_take_up_keeps_the_launched_one() {
        let dir = temp("confinement");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        assert!(l.set_confinement("agent-1", Some("off"), "off", 2));
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        // The next node's policy confines more; it took the run up, so it says only the next level.
        assert!(l.set_confinement("agent-1", None, "worktree", 21));
        let e = l.get("agent-1").unwrap();
        assert_eq!(
            (e.confinement.as_deref(), e.confinement_next.as_deref()),
            (Some("off"), Some("worktree"))
        );
        drop(l);
        let file = dir.join(LEDGER_DIR).join(LEDGER_FILE);
        let text = std::fs::read_to_string(&file)
            .unwrap()
            .replace("\"worktree\"", "\"anything\"");
        std::fs::write(&file, text).unwrap();
        let l = Ledger::open(&dir, 30).unwrap();
        let e = l.get("agent-1").unwrap();
        assert_eq!(
            (e.confinement.as_deref(), e.confinement_next),
            (Some("off"), None)
        );
    }

    /// t-11636 slice 4b (agent-249's M3 of the B+C plan): a kept start is recorded with its own word and its job's name, which is kept
    /// through a restart, read back only when it is a kept job's name, cleared with the record, and never printed (`Debug`).
    #[test]
    fn a_kept_start_is_recorded_with_its_job_and_the_name_is_never_printed() {
        let name = "Local\\agora-keep-0123456789abcdef0123456789abcdef";
        let job = crate::kept::KeptJobName::new(name).unwrap();
        let dir = temp("kept-job");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        assert!(l.set_confinement("agent-1", Some("worktree"), "worktree", 2));
        // No record of the holder's confinement: no job either.
        assert!(l.set_held_confinement_in("agent-1", None, None, Some(&job), 3));
        assert!(l.get("agent-1").unwrap().kept_job.is_empty());
        assert!(l.set_held_confinement_in("agent-1", None, Some((false, None)), Some(&job), 4));
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        let e = l.get("agent-1").unwrap();
        assert_eq!(
            (e.confined_by.as_str(), e.kept_job.as_str()),
            (agora_platform::CONFINED_BY_TOKEN, name)
        );
        assert!(
            !format!("{e:?}").contains("0123456789abcdef"),
            "the entry's Debug printed the job's name"
        );
        // Written in the ledger's file, and only there.
        let file = dir.join(LEDGER_DIR).join(LEDGER_FILE);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("0123456789abcdef0123456789abcdef"));
        // A name that is not a kept job's is not read back; the word stays (the take-up then finds no job: slice 5).
        drop(l);
        std::fs::write(
            &file,
            text.replace("0123456789abcdef0123456789abcdef", "notakeptjob"),
        )
        .unwrap();
        let l = Ledger::open(&dir, 30).unwrap();
        assert!(l.get("agent-1").unwrap().kept_job.is_empty());
        // Cleared with the record.
        assert!(l.set_held_confinement_in("agent-1", None, Some((false, None)), Some(&job), 31));
        assert!(l.set_unconfined("agent-1", 32));
        let e = l.get("agent-1").unwrap();
        assert!(e.kept_job.is_empty() && e.confined_by.is_empty());
    }

    /// ADR-0190 Amendment D (t-12464): the mode of a host run is kept for the recorded process only, through a restart; a new process, an
    /// end and an entry from before have none, and an entry without one stays as long as it was.
    #[test]
    fn a_host_runs_mode_is_kept_for_its_own_process_only() {
        let p = |pid: u32| agora_platform::ProcessIdentity {
            pid,
            group: pid,
            started: 7,
            boot: "b".into(),
            name: "k".into(),
        };
        let dir = temp("run-host");
        let file = dir.join(LEDGER_DIR).join(LEDGER_FILE);
        let said = |l: &Ledger| l.get("agent-1").unwrap().host_protocol;
        let l = Ledger::open(&dir, 1).unwrap();
        assert!(!l.set_run_host("agent-1", 100, 2, 1), "no entry yet");
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        assert!(!l.set_run_host("agent-1", 100, 2, 2), "no process yet");
        assert!(l.set_process("agent-1", Some(p(100)), 0, 2));
        assert!(!std::fs::read_to_string(&file)
            .unwrap()
            .contains("host_protocol"));
        assert!(!l.set_run_host("agent-1", 101, 2, 3), "another process");
        assert_eq!(said(&l), 0);
        assert!(l.set_run_host("agent-1", 100, 2, 3));
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        assert_eq!(said(&l), 2);
        // The same process written again (the next node's tick) keeps it; a new one, with the same pid too, does not.
        assert!(l.set_process("agent-1", Some(p(100)), 0, 21));
        assert_eq!(said(&l), 2);
        let again = agora_platform::ProcessIdentity {
            started: 8,
            ..p(100)
        };
        assert!(l.set_process("agent-1", Some(again), 0, 22));
        assert_eq!(said(&l), 0);
        assert!(l.set_run_host("agent-1", 100, 3, 23));
        l.observe(
            &Body::AgentExited(v1::AgentExited {
                agent_id: "agent-1".into(),
                exit_code: 0,
                ..Default::default()
            }),
            24,
        );
        assert_eq!(said(&l), 0);
    }

    /// t-11636 slice 5c (agent-249's condition 2): a kept agent whose take-up check failed counts as unconfined (no word, level `off`)
    /// and keeps its kept job's name for the sweep, through a restart and the tick's own write; the old path still clears it.
    #[test]
    fn a_failed_kept_take_up_keeps_its_job_name_and_nothing_else() {
        let name = "Local\\agora-keep-0123456789abcdef0123456789abcdef";
        let job = crate::kept::KeptJobName::new(name).unwrap();
        let dir = temp("kept-unconfined");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        assert!(l.set_confinement("agent-1", Some("worktree"), "worktree", 2));
        assert!(l.set_held_confinement_in("agent-1", None, Some((false, None)), Some(&job), 3));
        assert!(l.set_unconfined_kept("agent-1", &job, 4));
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        let e = l.get("agent-1").unwrap();
        assert_eq!(
            (
                e.confinement.as_deref(),
                e.confined_by.as_str(),
                e.kept_job.as_str()
            ),
            (Some("off"), "", name)
        );
        // The tick's write keeps it so, and writes nothing when it is so already.
        let before = l.get("agent-1").unwrap().updated_at_ms;
        assert!(l.set_kept_job_unconfined_in("agent-1", None, &job, 21));
        assert_eq!(l.get("agent-1").unwrap().updated_at_ms, before);
        assert_eq!(l.get("agent-1").unwrap().kept_job.as_str(), name);
        // The old path (a run that was never kept) still clears the name.
        assert!(l.set_unconfined("agent-1", 22));
        assert!(l.get("agent-1").unwrap().kept_job.is_empty());
        // The tick's write for another run changes nothing.
        assert!(l.set_kept_job_unconfined_in("agent-1", Some([9; 16]), &job, 23));
    }

    /// t-6584 step 5: how the holder confined a run is kept through a restart; an entry from before (none of the keys) reads as
    /// before; a word, a Git file name or a folder the node does not write is not kept; `set_unconfined` makes the level `off`.
    /// Agent-224's condition: what this writes stays readable by a reader that knows none of the keys (they are ignored, the version
    /// is the same, and the rest of the entry is what it was), so a rollback to 0.3.80 or 0.3.81 reads the ledger.
    #[test]
    fn how_the_holder_confined_a_run_is_kept_and_an_older_reader_still_reads_the_entry() {
        let dir = temp("held-confined");
        // An absolute path on every system (a Unix path is not one on Windows, which then keeps no such file): the test's folder.
        let git_path = dir
            .join("node")
            .join("git-config")
            .join("agent-0123456789abcdef0123456789abcdef");
        let git = git_path.to_str().unwrap();
        let l = Ledger::open(&dir, 1).unwrap();
        assert!(
            !l.set_held_confinement("agent-1", Some((true, None)), 1),
            "not in the ledger yet"
        );
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        l.observe(&started("agent-2", "/wt/b", ""), 1);
        assert!(l.set_confinement("agent-1", Some("worktree"), "worktree", 2));
        assert!(l.set_confinement("agent-2", Some("worktree"), "worktree", 2));
        let before = read_entries(&dir).unwrap();
        assert!(l.set_held_confinement("agent-1", Some((true, Some(Path::new(git)))), 3));
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        let e = l.get("agent-1").unwrap();
        assert_eq!(
            (e.confined_by.as_str(), e.namespaced, e.git_config.as_str()),
            (agora_platform::CONFINED_BY, true, git)
        );
        // An entry without the keys: as before.
        let e2 = l.get("agent-2").unwrap();
        assert_eq!(
            (
                e2.confined_by.as_str(),
                e2.namespaced,
                e2.git_config.as_str()
            ),
            ("", false, "")
        );
        drop(l);
        // A reader that knows none of the keys: the file's version is the one it reads, and each entry without them is the entry it
        // was before they were written (this reader drops unknown keys exactly as one from before does: it reads by name).
        let file = dir.join(LEDGER_DIR).join(LEDGER_FILE);
        let v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(number(&v, "version"), VERSION);
        let mut older = v.clone();
        for e in older["entries"].as_array_mut().unwrap() {
            let o = e.as_object_mut().unwrap();
            assert_eq!(o.contains_key("confined_by"), o["agent_id"] == "agent-1");
            for k in ["confined_by", "namespaced", "git_config"] {
                o.remove(k);
            }
        }
        let stripped: Vec<Entry> = older["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Entry::from_json)
            .collect();
        let mut was: Vec<Entry> = before.clone();
        // (The open marked them interrupted, and the write after `before` touched agent-1: both as read now.)
        for e in &mut was {
            let now = stripped.iter().find(|s| s.agent_id == e.agent_id).unwrap();
            e.interrupted_at_ms = now.interrupted_at_ms;
            e.updated_at_ms = stripped
                .iter()
                .find(|s| s.agent_id == e.agent_id)
                .unwrap()
                .updated_at_ms;
        }
        assert_eq!(stripped, was);
        // Keys a reader does not know are ignored, not a refusal of the entry.
        let mut unknown = v["entries"][0].clone();
        unknown["a_key_from_later"] = json!({"x": [1, 2]});
        assert!(Entry::from_json(&unknown).is_some());
        // Words, names and folders the node does not write.
        for (k, bad) in [
            ("confined_by", json!("seatbelt-later")),
            ("git_config", json!("relative/git-config/agent-1")),
            ("git_config", json!("/data/node/other/agent-1")),
            ("git_config", json!("/data/node/git-config/notes")),
        ] {
            let mut e = v["entries"][0].clone();
            e[k] = bad;
            let read = Entry::from_json(&e).unwrap();
            assert!(
                if k == "confined_by" {
                    read.confined_by.is_empty()
                } else {
                    read.git_config.is_empty()
                },
                "{k}"
            );
        }
        // A run that no longer checks out: `off`, and the record goes.
        let l = Ledger::open(&dir, 30).unwrap();
        assert!(l.set_unconfined("agent-1", 31));
        let e = l.get("agent-1").unwrap();
        assert_eq!(
            (
                e.confinement.as_deref(),
                e.confined_by.as_str(),
                e.git_config.as_str()
            ),
            (Some("off"), "", "")
        );
        // A launch that was not confined through the holder clears it.
        assert!(l.set_held_confinement("agent-2", Some((false, None)), 32));
        assert!(l.set_held_confinement("agent-2", None, 33));
        assert_eq!(l.get("agent-2").unwrap().confined_by, "");
    }

    /// 0.3.86 freeze (CI 50328009281, the linux-namespaces job): how the holder confined a run is never written before the run's level.
    /// The node's tick writes the level, then the record; an entry the control thread logs between those two calls got the record
    /// without the level, and a node stopped before the next tick left a confined run that the next node takes up as unconfined.
    #[test]
    fn how_the_holder_confined_a_run_waits_for_its_level() {
        let dir = temp("held-before-level");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        assert!(
            !l.set_held_confinement("agent-1", Some((true, None)), 2),
            "no level yet: the record waits"
        );
        let e = l.get("agent-1").unwrap();
        assert_eq!(
            (e.confinement.as_deref(), e.confined_by.as_str()),
            (None, "")
        );
        // Clearing never waits.
        assert!(l.set_held_confinement("agent-1", None, 3));
        // The next tick: the level first, then the record.
        assert!(l.set_confinement("agent-1", Some("worktree"), "worktree", 4));
        assert!(l.set_held_confinement("agent-1", Some((true, None)), 5));
        let e = l.get("agent-1").unwrap();
        assert_eq!(
            (e.confinement.as_deref(), e.confined_by.as_str()),
            (Some("worktree"), agora_platform::CONFINED_BY)
        );
    }

    /// t-6584 step 7: the macOS word reads back as written, and a word of no system (or of a later one) is not a record. The step's
    /// word still reads (a home copied across systems is judged by `confined_take_up`, which takes up only this system's word).
    #[test]
    fn the_seatbelt_word_is_a_record_and_other_words_are_not() {
        let dir = temp("seatbelt-word");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        assert!(l.set_confinement("agent-1", Some("worktree"), "worktree", 2));
        assert!(l.set_held_confinement("agent-1", Some((false, None)), 3));
        drop(l);
        let file = dir.join(LEDGER_DIR).join(LEDGER_FILE);
        let v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(v["entries"][0]["confined_by"], agora_platform::CONFINED_BY);
        for (word, kept) in [
            ("seatbelt", true),
            ("step", true),
            ("Seatbelt", false),
            ("seatbelt ", false),
            ("", false),
        ] {
            let mut e = v["entries"][0].clone();
            e["confined_by"] = json!(word);
            let read = Entry::from_json(&e).unwrap();
            assert_eq!(!read.confined_by.is_empty(), kept, "{word:?}");
        }
    }

    /// ADR-0154: an agent started on a picked conversation stays marked through a restart of the node; an entry without the mark (one
    /// from before) is not. A pick said before the start is recorded is in the start's own write: the entry is never on disk unmarked.
    #[test]
    fn a_picked_conversation_stays_marked_through_a_restart() {
        let dir = temp("picked");
        let l = Ledger::open(&dir, 1).unwrap();
        l.picked_at_start("agent-3");
        l.observe(&started("agent-3", "/wt/c", ""), 1);
        assert!(read_entries(&dir)
            .unwrap()
            .iter()
            .any(|e| e.agent_id == "agent-3" && e.picked));
        assert!(!l.set_picked("agent-1", true, 1), "not in the ledger yet");
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        l.observe(&started("agent-2", "/wt/b", ""), 1);
        assert!(l.set_picked("agent-1", true, 2));
        assert!(l.set_picked("agent-2", true, 2));
        assert!(
            l.set_picked("agent-2", false, 3),
            "a resume on a new conversation unmarks it"
        );
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        assert!(l.get("agent-1").unwrap().picked);
        assert!(!l.get("agent-2").unwrap().picked);
        drop(l);
        let file = dir.join(LEDGER_DIR).join(LEDGER_FILE);
        let text = std::fs::read_to_string(&file)
            .unwrap()
            .replace("\"picked\":true", "\"x\":true");
        std::fs::write(&file, text).unwrap();
        assert!(
            !Ledger::open(&dir, 30)
                .unwrap()
                .get("agent-1")
                .unwrap()
                .picked
        );
    }

    /// ADR-0118 Amendment D: the id a run was forked from is kept with the id it was forked into, through a restart of the node, and
    /// holds only while that id is still the agent's session; an entry from before has none, and an id that could be read as an option
    /// is never kept.
    #[test]
    fn a_moved_conversation_is_kept_while_the_held_id_is_the_one_it_moved_from() {
        let dir = temp("moved");
        let l = Ledger::open(&dir, 1).unwrap();
        let report = |id: &str, session: &str| {
            Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: id.into(),
                session_id: session.into(),
            })
        };
        assert!(
            !l.set_moved("agent-1", Some(("c", "a")), 1),
            "not in the ledger yet"
        );
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        l.observe(&report("agent-1", "a"), 2);
        assert!(
            l.set_moved("agent-1", Some(("c", "z")), 3),
            "not the held id: not written"
        );
        assert_eq!(l.get("agent-1").unwrap().moved_of_held(), None);
        assert!(
            l.set_moved("agent-1", Some(("-c", "a")), 3),
            "refused, not retried"
        );
        assert!(
            l.set_moved("agent-1", Some(("a", "a")), 3),
            "never its own move"
        );
        assert_eq!(l.get("agent-1").unwrap().moved_of_held(), None);
        assert!(l.set_moved("agent-1", Some(("c", "a")), 4));
        assert_eq!(l.get("agent-1").unwrap().moved_of_held(), Some("c"));
        drop(l);
        // Kept across a restart of the node, and dropped by a node that learns the move is gone.
        let l = Ledger::open(&dir, 10).unwrap();
        assert_eq!(l.get("agent-1").unwrap().moved_of_held(), Some("c"));
        assert!(l.set_moved("agent-1", None, 11));
        assert_eq!(l.get("agent-1").unwrap().moved_of_held(), None);
        assert!(l.set_moved("agent-1", Some(("c", "a")), 12));
        // A new held id (a resume forked from the moved one) leaves the pair behind it.
        l.observe(&report("agent-1", "b"), 13);
        assert_eq!(l.get("agent-1").unwrap().moved_of_held(), None);
        drop(l);
        // agent-249's S1: a reader from before the field still reads the entry (its reader takes the keys it knows), and an entry with
        // an unsafe id in the pair drops the pair whole.
        let file = dir.join(LEDGER_DIR).join(LEDGER_FILE);
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text.matches("\"moved_of\":\"a\"").count(), 1, "{text}");
        let doc: Value = serde_json::from_str(&text).unwrap();
        let value = doc["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e.get("moved_of").is_some())
            .unwrap()
            .clone();
        let mut old = value.clone();
        if let Some(o) = old.as_object_mut() {
            o.remove("moved_session");
            o.remove("moved_of");
        }
        let (new, before) = (
            Entry::from_json(&value).unwrap(),
            Entry::from_json(&old).unwrap(),
        );
        assert_eq!(new.session_id, before.session_id);
        assert_eq!(before.moved_of_held(), None);
        std::fs::write(
            &file,
            text.replace("\"moved_of\":\"a\"", "\"moved_of\":\"--a\""),
        )
        .unwrap();
        let l = Ledger::open(&dir, 30).unwrap();
        let e = l.get("agent-1").unwrap();
        assert_eq!((e.moved_of_held(), e.moved_session.as_str()), (None, ""));
    }

    #[test]
    fn a_forked_session_keeps_the_id_it_was_forked_from_while_it_is_held() {
        let dir = temp("fork");
        let l = Ledger::open(&dir, 1).unwrap();
        let report = |id: &str, session: &str| {
            Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: id.into(),
                session_id: session.into(),
            })
        };
        assert!(!l.set_fork("agent-1", "b", "a", 1), "not in the ledger yet");
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        l.observe(&started("agent-2", "/wt/b", ""), 1);
        l.observe(&report("agent-1", "b"), 2);
        l.observe(&report("agent-2", "d"), 2);
        assert!(l.set_fork("agent-1", "b", "a", 3));
        assert!(l.set_fork("agent-2", "d", "-c", 3), "refused, not retried");
        assert!(l.set_fork("agent-2", "d", "d", 3), "never its own fork");
        assert_eq!(l.get("agent-1").unwrap().fork_of(), Some("a"));
        assert_eq!(l.get("agent-2").unwrap().fork_of(), None);
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        assert_eq!(l.get("agent-1").unwrap().fork_of(), Some("a"));
        // A session switch since (ADR-0118 Amendment B) leaves the pair behind it.
        l.observe(&report("agent-1", "e"), 21);
        assert_eq!(l.get("agent-1").unwrap().fork_of(), None);
        l.observe(&report("agent-1", "b"), 22);
        assert_eq!(l.get("agent-1").unwrap().fork_of(), Some("a"));
        drop(l);
        // Written only for a forked run; a pair with an id that is not safe on a command line is dropped whole.
        let file = dir.join(LEDGER_DIR).join(LEDGER_FILE);
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text.matches("\"fork_of\"").count(), 1, "{text}");
        std::fs::write(
            &file,
            text.replace("\"fork_of\":\"a\"", "\"fork_of\":\"--a\""),
        )
        .unwrap();
        let l = Ledger::open(&dir, 30).unwrap();
        let e = l.get("agent-1").unwrap();
        assert_eq!((e.fork_of(), e.fork_session.as_str()), (None, ""));
    }

    /// t-10311: a forked launch's id is kept, through a restart of the node, until the run's own record (the tick's pair) confirms it.
    /// It is inert: it never moves the held id or makes a pair, it holds only while the session it forks is still the held one, and
    /// an id that could be read as an option is never kept.
    #[test]
    fn a_forked_launch_is_written_before_its_run_and_moves_nothing_by_itself() {
        let dir = temp("launch-fork");
        let l = Ledger::open(&dir, 1).unwrap();
        let report = |id: &str, session: &str| {
            Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: id.into(),
                session_id: session.into(),
            })
        };
        assert!(
            !l.set_launch_fork("agent-1", "b", "a", 1),
            "not in the ledger yet"
        );
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        l.observe(&report("agent-1", "a"), 2);
        assert!(l.set_launch_fork("agent-1", "b", "a", 3));
        assert!(
            l.set_launch_fork("agent-1", "-b", "a", 3),
            "refused, not retried"
        );
        assert!(
            l.set_launch_fork("agent-1", "a", "a", 3),
            "never its own fork"
        );
        drop(l);
        // Written before the spawn: a node that ends now leaves it for the next.
        let l = Ledger::open(&dir, 10).unwrap();
        let e = l.get("agent-1").unwrap();
        assert_eq!(e.launch_fork_of_held(), Some("b"));
        assert_eq!(
            (e.session_id.as_str(), e.fork_of()),
            ("a", None),
            "it moves nothing"
        );
        // Another session held since: it no longer holds.
        l.observe(&report("agent-1", "c"), 11);
        assert_eq!(l.get("agent-1").unwrap().launch_fork_of_held(), None);
        l.observe(&report("agent-1", "a"), 12);
        assert_eq!(l.get("agent-1").unwrap().launch_fork_of_held(), Some("b"));
        // The run's own record (the tick's pair) confirms it: the launch's id goes, the pair stays.
        l.observe(&report("agent-1", "b"), 13);
        assert_eq!(l.get("agent-1").unwrap().launch_fork_of_held(), None);
        assert!(l.set_fork("agent-1", "b", "a", 14));
        let e = l.get("agent-1").unwrap();
        assert_eq!((e.fork_of(), e.launch_fork.as_str()), (Some("a"), ""));
        drop(l);
        let file = dir.join(LEDGER_DIR).join(LEDGER_FILE);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("launch_fork"), "{text}");
        // A failed spawn takes back only its own launch id.
        let l = Ledger::open(&dir, 15).unwrap();
        l.observe(&report("agent-1", "a"), 15);
        assert!(l.set_launch_fork("agent-1", "f", "a", 16));
        l.clear_launch_fork("agent-1", "g", 17);
        assert_eq!(l.get("agent-1").unwrap().launch_fork_of_held(), Some("f"));
        l.clear_launch_fork("agent-1", "f", 18);
        let e = l.get("agent-1").unwrap();
        assert_eq!(
            (e.launch_fork.as_str(), e.launch_fork_of.as_str()),
            ("", "")
        );
        drop(l);
        // An id that could be read as an option is dropped with its pair.
        let l = Ledger::open(&dir, 20).unwrap();
        l.observe(&report("agent-1", "a"), 21);
        assert!(l.set_launch_fork("agent-1", "d", "a", 22));
        drop(l);
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(
            &file,
            text.replace("\"launch_fork\":\"d\"", "\"launch_fork\":\"--d\""),
        )
        .unwrap();
        let l = Ledger::open(&dir, 30).unwrap();
        let e = l.get("agent-1").unwrap();
        assert_eq!(
            (e.launch_fork_of_held(), e.launch_fork_of.as_str()),
            (None, "")
        );
    }

    /// ADR-0155: only a first start names the first run; restarts, resumes and a restart of the node keep it, a process taken up without
    /// an entry gets none, and an entry from before (or with a value the ledger does not write) has none.
    #[test]
    fn only_a_first_start_names_the_first_run_and_it_is_kept() {
        let dir = temp("first-run");
        let run = |n: u8, same_process: bool, id: &str| {
            Body::AgentStarted(v1::AgentStarted {
                agent_id: id.into(),
                project_id: "p".into(),
                worktree_id: "/wt/a".into(),
                kind: "fake".into(),
                run_id: vec![n; 16],
                same_process,
                ..Default::default()
            })
        };
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&run(0xab, false, "agent-1"), 1);
        assert_eq!(l.get("agent-1").unwrap().first_run, Some([0xab; 16]));
        assert_eq!(l.get("agent-1").unwrap().run, Some([0xab; 16]));
        // A restart (a new run) and a restatement keep it; t-6322: the latest run is the new one.
        l.observe(&run(2, false, "agent-1"), 2);
        l.observe(&run(2, true, "agent-1"), 3);
        assert_eq!(l.get("agent-1").unwrap().first_run, Some([0xab; 16]));
        assert_eq!(l.get("agent-1").unwrap().run, Some([2; 16]));
        // A process taken up with no entry is not a first start.
        l.observe(&run(5, true, "agent-2"), 4);
        assert_eq!(l.get("agent-2").unwrap().first_run, None);
        // The accessor the mesh asks on each line says the same, without the entry.
        assert_eq!(l.first_run("agent-1"), Some([0xab; 16]));
        assert_eq!(l.first_run("agent-2"), None);
        assert_eq!(l.first_run("nobody"), None);
        // A start without a 16-byte run names none.
        l.observe(&started("agent-3", "/wt/c", ""), 5);
        assert_eq!(l.get("agent-3").unwrap().first_run, None);
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        assert_eq!(l.get("agent-1").unwrap().first_run, Some([0xab; 16]));
        assert_eq!(l.get("agent-1").unwrap().run, Some([2; 16]), "t-6322: kept");
        assert_eq!(l.get("agent-3").unwrap().run, None);
        drop(l);
        let file = dir.join(LEDGER_DIR).join(LEDGER_FILE);
        let text = std::fs::read_to_string(&file).unwrap();
        let hex = "ab".repeat(16);
        assert!(text.contains(&hex));
        for bad in [hex.to_uppercase(), "ab".repeat(15), String::new()] {
            std::fs::write(&file, text.replace(&hex, &bad)).unwrap();
            assert_eq!(
                Ledger::open(&dir, 30)
                    .unwrap()
                    .get("agent-1")
                    .unwrap()
                    .first_run,
                None,
                "{bad}"
            );
        }
        // An entry from before has no field at all.
        std::fs::write(
            &file,
            text.replace(&format!(",\"first_run\":\"{hex}\""), ""),
        )
        .unwrap();
        let l = Ledger::open(&dir, 40).unwrap();
        assert_eq!(l.get("agent-1").unwrap().first_run, None);
        // Its next restart does not make one up from the run it has then.
        l.observe(&run(7, false, "agent-1"), 41);
        assert_eq!(l.get("agent-1").unwrap().first_run, None);
    }

    /// t-574: the account a run started with is kept through a restart of the node; an entry with none written, or with a value that is
    /// not an account id, is not known (`None`), which removal treats as any account of the kind.
    #[test]
    fn the_account_a_run_started_with_is_kept_and_an_unknown_one_stays_unknown() {
        let dir = temp("account");
        let l = Ledger::open(&dir, 1).unwrap();
        assert!(
            !l.set_account("agent-1", "acct-0123456789abcdef", 1),
            "not in the ledger yet"
        );
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        l.observe(&started("agent-2", "/wt/b", ""), 1);
        l.observe(&started("agent-3", "/wt/c", ""), 1);
        assert!(l.set_account("agent-1", "acct-0123456789abcdef", 2));
        assert!(l.set_account("agent-2", "", 2));
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        assert_eq!(
            l.get("agent-1").unwrap().account.as_deref(),
            Some("acct-0123456789abcdef")
        );
        assert_eq!(l.get("agent-2").unwrap().account.as_deref(), Some(""));
        assert_eq!(l.get("agent-3").unwrap().account, None);
        drop(l);
        // A value no node writes is not taken for an account.
        let file = dir.join(LEDGER_DIR).join(LEDGER_FILE);
        let text = std::fs::read_to_string(&file)
            .unwrap()
            .replace("acct-0123456789abcdef", "../../etc");
        std::fs::write(&file, text).unwrap();
        let l = Ledger::open(&dir, 30).unwrap();
        assert_eq!(l.get("agent-1").unwrap().account, None);
        assert_eq!(
            read_entries(&dir)
                .unwrap()
                .iter()
                .find(|e| e.agent_id == "agent-2")
                .unwrap()
                .account
                .as_deref(),
            Some("")
        );
    }

    /// ADR-0108: a forgotten agent is no longer offered for Resume, also after the node starts again, its kept session goes, and its
    /// id is never given again.
    /// t-606: a pending sign-in's id (its refused start's) stays given across a restart, so a signature for it never names another
    /// start's; a lower one changes nothing.
    #[test]
    fn a_pending_sign_ins_id_is_never_given_again() {
        let dir = temp("sign-in");
        let l = Ledger::open(&dir, 1).unwrap();
        let pending = |id: &str| {
            Body::AgentSignInRequired(v1::AgentSignInRequired {
                agent_id: id.into(),
                ..Default::default()
            })
        };
        l.observe(&pending("agent-7"), 1);
        assert_eq!(l.next_id(), 8);
        l.observe(&pending("agent-3"), 1);
        assert_eq!(l.next_id(), 8);
        drop(l);
        assert_eq!(Ledger::open(&dir, 2).unwrap().next_id(), 8);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_forgotten_agent_is_not_offered_again_and_its_id_stays_given() {
        let dir = temp("forget");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-4", "/wt/a", ""), 1);
        l.observe(&started("agent-5", "/wt/b", ""), 1);
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        assert_eq!(l.interrupted().len(), 2);
        let kept = dir.join(LEDGER_DIR).join("kept-agent-5.pb");
        std::fs::write(&kept, b"x").unwrap();
        assert!(l.forget("agent-5"));
        assert!(l.get("agent-5").is_none());
        l.flush_all().unwrap();
        assert!(!kept.exists(), "its kept session goes too");
        assert!(!l.forget("agent-5"), "a second forget finds nothing");
        drop(l);
        let l = Ledger::open(&dir, 30).unwrap();
        let offered: Vec<String> = l.interrupted().into_iter().map(|e| e.agent_id).collect();
        assert_eq!(offered, vec!["agent-4".to_string()]);
        assert_eq!(l.next_id(), 6, "agent-5 is never given again");
    }

    /// ADR-0170 (t-5861): the start grant an agent was started under survives a restart of the node and a later `AgentStarted` that
    /// does not say it; a file written before the field reads it as empty.
    #[test]
    fn the_start_grant_an_agent_started_under_is_kept_through_a_restart() {
        let dir = temp("start-grant");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-2".into(),
                project_id: "p".into(),
                node_id: "n".into(),
                kind: "fake".into(),
                parent_agent_id: "agent-1".into(),
                start_grant_id: "0123456789abcdef0123456789abcdef".into(),
                ..Default::default()
            }),
            1,
        );
        l.observe(&started("agent-2", "/wt/a", ""), 2);
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        let e = l.get("agent-2").unwrap();
        assert_eq!(e.start_grant_id, "0123456789abcdef0123456789abcdef");
        assert_eq!(e.start_grant_project, "", "a file from before");
        l.observe(&started("agent-3", "/wt/b", ""), 21);
        assert_eq!(l.get("agent-3").unwrap().start_grant_id, "");
        // t-6180 F1: the project of the grant, kept for an agent a grant started and only for one.
        assert!(l.set_start_grant_project("agent-2", "q", 22));
        assert!(l.set_start_grant_project("agent-3", "q", 22));
        assert!(!l.set_start_grant_project("agent-9", "q", 22));
        drop(l);
        let l = Ledger::open(&dir, 30).unwrap();
        assert_eq!(l.get("agent-2").unwrap().start_grant_project, "q");
        assert_eq!(l.get("agent-3").unwrap().start_grant_project, "");
    }

    /// t-5916: the run that asked for an agent survives a restart of the node and a later `AgentStarted` that does not say it; a
    /// start no agent asked for keeps none.
    #[test]
    fn the_run_that_asked_for_an_agent_is_kept_through_a_restart() {
        let dir = temp("parent-run");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-2".into(),
                project_id: "p".into(),
                node_id: "n".into(),
                kind: "fake".into(),
                parent_agent_id: "agent-1".into(),
                parent_run_id: vec![0x5a; 16],
                ..Default::default()
            }),
            1,
        );
        l.observe(&started("agent-2", "/wt/a", ""), 2);
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        assert_eq!(l.get("agent-2").unwrap().parent_run, Some([0x5a; 16]));
        l.observe(&started("agent-3", "/wt/b", ""), 21);
        assert_eq!(l.get("agent-3").unwrap().parent_run, None);
    }

    /// ADR-0119 decision 10: a helper another machine asked for names it in its `AgentInterrupted`, through the ledger's file, and a
    /// later `AgentStarted` of the same agent that does not say it (a restart, a resume) does not drop it.
    #[test]
    fn a_helper_from_another_machine_keeps_naming_it_through_a_restart_and_an_interruption() {
        let dir = temp("remote-parent");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-2".into(),
                project_id: "p".into(),
                node_id: "n".into(),
                kind: "fake".into(),
                parent_node_id: "node-mac".into(),
                parent_node_agent_id: "agent-7".into(),
                ..Default::default()
            }),
            1,
        );
        l.observe(&started("agent-2", "/wt/a", ""), 2);
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        let e = l.get("agent-2").unwrap();
        assert_eq!(
            (e.parent_node_id.as_str(), e.parent_node_agent_id.as_str()),
            ("node-mac", "agent-7")
        );
        let said = e.interrupted_event(false);
        assert_eq!(
            (
                said.parent_node_id.as_str(),
                said.parent_node_agent_id.as_str()
            ),
            ("node-mac", "agent-7")
        );
        assert!(
            said.parent_agent_id.is_empty(),
            "the local parent stays empty"
        );
    }

    #[test]
    fn a_state_recorded_before_the_agent_started_is_kept_for_it() {
        let l = Ledger::in_memory();
        l.observe(&state_event("agent-1", v1::AgentState::Working), 10);
        l.observe(&state_event("agent-1", v1::AgentState::Idle), 11);
        assert!(l.get("agent-1").is_none(), "a state alone made an entry");
        l.observe(&started("agent-1", "/wt/a", ""), 12);
        assert_eq!(l.get("agent-1").unwrap().last_state, "idle");
        // After the start, changes apply as before.
        l.observe(&state_event("agent-1", v1::AgentState::Blocked), 13);
        assert_eq!(l.get("agent-1").unwrap().last_state, "blocked");
        // The held state is used once: a later start of the same id does not bring it back.
        l.observe(&started("agent-1", "/wt/a", ""), 14);
        assert_eq!(l.get("agent-1").unwrap().last_state, "blocked");
    }

    /// F518970: an agent stopped and started again kept the `done` of the run that ended. Its new run says no state while nothing is
    /// known of it, so after the node's next restart the running agent was taken up as finished.
    #[test]
    fn a_new_run_does_not_keep_the_done_of_the_run_that_ended() {
        let state = |l: &Ledger| l.get("agent-1").unwrap().last_state;
        let stopped = Body::AgentExited(v1::AgentExited {
            agent_id: "agent-1".into(),
            exit_code: STOPPED_ON_REQUEST,
            ..Default::default()
        });
        let l = Ledger::in_memory();
        l.observe(&started("agent-1", "/wt/a", ""), 10);
        l.observe(&state_event("agent-1", v1::AgentState::Done), 11);
        // Said again while it runs (a resync, a take-up): its turn is over, and that stays known.
        l.observe(&started("agent-1", "/wt/a", ""), 12);
        assert_eq!(state(&l), "done");
        l.observe(&stopped, 13);
        l.observe(&started("agent-1", "/wt/a", ""), 14);
        assert_eq!(state(&l), "");
        // Interrupted while its turn was over, then resumed or started again: a new run too. The same run said again is not.
        let run = |n: u8, same_process: bool| {
            let Body::AgentStarted(mut a) = started("agent-1", "/wt/a", "") else {
                unreachable!()
            };
            (a.run_id, a.same_process) = (vec![n; 16], same_process);
            Body::AgentStarted(a)
        };
        let done = |l: &Ledger| {
            l.observe(&state_event("agent-1", v1::AgentState::Done), 14);
        };
        l.observe(&run(1, false), 14);
        done(&l);
        l.observe(&run(1, false), 14);
        assert_eq!(state(&l), "done", "the same run said again");
        l.st().entries.get_mut("agent-1").unwrap().interrupted_at_ms = 14;
        l.observe(&run(2, true), 14);
        assert_eq!(state(&l), "done", "the same process, taken up");
        l.st().entries.get_mut("agent-1").unwrap().interrupted_at_ms = 14;
        l.observe(&run(3, false), 14);
        assert_eq!(state(&l), "", "a new run after an interruption");
        // A new run's state can be recorded before its start is: that one is kept.
        l.observe(&state_event("agent-1", v1::AgentState::Done), 15);
        l.observe(&stopped, 16);
        l.observe(&state_event("agent-1", v1::AgentState::Idle), 17);
        l.observe(&started("agent-1", "/wt/a", ""), 18);
        assert_eq!(state(&l), "idle");
    }

    /// Shutdown safety: an OS shutdown signals the node and its agents at once. An agent's end the node sees once its stop began (the stop
    /// request caught, before the node acts on it, or the stop itself) is the shutdown's doing: the agent is interrupted at the next
    /// open and offered to Resume. One that ended before is still an end.
    #[test]
    fn an_end_seen_once_the_node_is_stopping_is_an_interruption_not_an_end() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static REQUESTED: AtomicBool = AtomicBool::new(false);
        let exited = |id: &str| {
            Body::AgentExited(v1::AgentExited {
                agent_id: id.into(),
                exit_code: 143,
                ..Default::default()
            })
        };
        let dir = temp("stopping");
        let l = Ledger::open(&dir, 1).unwrap();
        l.stops_when(|| REQUESTED.load(Ordering::SeqCst));
        for (n, id) in ["agent-1", "agent-2", "agent-3"].into_iter().enumerate() {
            l.observe(&started(id, &format!("/wt/{n}"), ""), 2);
        }
        l.observe(&exited("agent-1"), 3);
        assert!(l.get("agent-1").unwrap().ended);
        // The stop request reached the process: the node has not acted on it yet.
        REQUESTED.store(true, Ordering::SeqCst);
        l.observe(&exited("agent-2"), 4);
        assert!(!l.get("agent-2").unwrap().ended);
        REQUESTED.store(false, Ordering::SeqCst);
        // The node's own stop.
        l.stopping();
        l.observe(&exited("agent-3"), 5);
        l.observe(&exited("agent-4"), 5);
        l.observe(&started("agent-4", "/wt/4", ""), 5);
        // A stop the person asked for, recorded while the node stops (a stop that was already running): an end all the same, never
        // offered to Resume or resumed by itself after the restart.
        l.observe(&started("agent-6", "/wt/6", ""), 5);
        l.observe(
            &Body::AgentExited(v1::AgentExited {
                agent_id: "agent-6".into(),
                exit_code: STOPPED_ON_REQUEST,
                ..Default::default()
            }),
            6,
        );
        assert!(l.get("agent-6").unwrap().ended);
        l.flush_all().unwrap();
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        let offered: Vec<String> = l.interrupted().into_iter().map(|e| e.agent_id).collect();
        assert_eq!(offered, ["agent-2", "agent-3", "agent-4"]);
        assert!(l.get("agent-1").unwrap().ended);
        assert!(l.get("agent-6").unwrap().ended);
        // A reopened ledger is not stopping: an end is an end again.
        l.observe(&started("agent-5", "/wt/5", ""), 21);
        l.observe(&exited("agent-5"), 22);
        assert!(l.get("agent-5").unwrap().ended);
    }

    /// F1620: a process that ended at once can have its exit recorded by the tick before the control thread records its start; the
    /// agent ended all the same, so the next open lists it as ended and never offers it for Resume.
    #[test]
    fn an_exit_recorded_before_the_agent_started_ends_it() {
        let exited = |id: &str| {
            Body::AgentExited(v1::AgentExited {
                agent_id: id.into(),
                exit_code: 1,
                ..Default::default()
            })
        };
        let dir = temp("exit-first");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&exited("agent-1"), 10);
        assert!(l.get("agent-1").is_none(), "an exit alone made an entry");
        l.observe(&started("agent-1", "/wt/a", ""), 11);
        assert!(l.get("agent-1").unwrap().ended);
        l.observe(&started("agent-2", "/wt/b", ""), 12);
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        let offered: Vec<String> = l.interrupted().into_iter().map(|e| e.agent_id).collect();
        assert_eq!(offered, vec!["agent-2".to_string()]);
        assert!(l.get("agent-1").unwrap().ended);
        // The held exit is used once: a later start of the id (a resume) runs.
        l.observe(&started("agent-1", "/wt/a", ""), 21);
        let e = l.get("agent-1").unwrap();
        assert!(!e.ended && !e.interrupted(), "a resume after it runs");
    }

    /// #907: what the launch said of acting without asking is kept with the agent and written, so a node that takes the agent up from
    /// the holder shows it the same way; a later start of the id (a resume, which gets no option back) replaces it.
    #[test]
    fn a_launch_that_skips_permissions_is_kept_across_a_reopen() {
        let dir = temp("skips");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-1".into(),
                kind: "fake".into(),
                worktree_id: "/wt/a".into(),
                launch_options: vec!["skip".into()],
                skips_permissions: true,
                ..Default::default()
            }),
            2,
        );
        l.flush().unwrap();
        let again = Ledger::open(&dir, 3).unwrap();
        let e = again.get("agent-1").unwrap();
        assert!(e.skips_permissions);
        assert_eq!(e.launch_options, vec!["skip".to_string()]);
        again.observe(&started("agent-1", "/wt/a", ""), 4);
        assert!(!again.get("agent-1").unwrap().skips_permissions);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0123: the launch settings an agent was started with are kept through a reopen (a take-up re-states them), bounded as the
    /// protocol says, and the next start of the agent says its own.
    #[test]
    fn launch_settings_are_kept_across_a_reopen() {
        let dir = temp("settings");
        let l = Ledger::open(&dir, 1).unwrap();
        let setting = |id: &str, value: &str| v1::LaunchSetting {
            id: id.into(),
            value: value.into(),
        };
        l.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-1".into(),
                kind: "fake".into(),
                worktree_id: "/wt/a".into(),
                launch_settings: vec![
                    setting("model", "opus"),
                    setting("effort", &"x".repeat(65)),
                    setting("effort", "high"),
                ],
                ..Default::default()
            }),
            2,
        );
        l.flush().unwrap();
        let again = Ledger::open(&dir, 3).unwrap();
        assert_eq!(
            again.get("agent-1").unwrap().launch_settings,
            [
                ("model".to_string(), "opus".to_string()),
                ("effort".to_string(), "high".to_string())
            ]
        );
        again.observe(&started("agent-1", "/wt/a", ""), 4);
        assert!(again.get("agent-1").unwrap().launch_settings.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0122 decision 7: the shared items a run was started with are kept through a reopen (a take-up says them again), only
    /// references the shared rules allow and at most [`MAX_KEPT_SHARED`], and the next start of the agent says its own. The items it
    /// was not given (Amendment B decision 7) are kept apart with their reason word, never among the given.
    #[test]
    fn shared_items_are_kept_across_a_reopen() {
        let dir = temp("shared");
        let l = Ledger::open(&dir, 1).unwrap();
        let item = |name: String, hash: &str| v1::SharedItemRef {
            name,
            item_hash: hash.into(),
            not_given_code: String::new(),
        };
        let mut items = vec![
            item("docs".into(), "h1"),
            item("bad name".into(), "h2"),
            item("x".repeat(65), "h3"),
            item("empty".into(), ""),
            item("long".into(), &"a".repeat(129)),
            // ADR-0122 Amendment B decision 7: an item it was not given is never kept as given, so a take-up cannot say it so.
            v1::SharedItemRef {
                not_given_code: "skills_not_loaded".into(),
                ..item("review".into(), "h4")
            },
            // A reason that is not a plain word is not kept at all.
            v1::SharedItemRef {
                not_given_code: "Not Loaded".into(),
                ..item("style".into(), "h5")
            },
        ];
        items.extend((0..40).map(|i| item(format!("s{i}"), "h")));
        l.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-1".into(),
                kind: "fake".into(),
                worktree_id: "/wt/a".into(),
                shared_items: items,
                ..Default::default()
            }),
            2,
        );
        l.flush().unwrap();
        let again = Ledger::open(&dir, 3).unwrap();
        let kept = again.get("agent-1").unwrap().shared_items;
        assert_eq!(kept.len(), MAX_KEPT_SHARED);
        assert_eq!(kept[0], ("docs".to_string(), "h1".to_string()));
        assert_eq!(kept[1], ("s0".to_string(), "h".to_string()));
        assert_eq!(
            again.get("agent-1").unwrap().shared_not_given,
            vec![(
                "review".to_string(),
                "h4".to_string(),
                "skills_not_loaded".to_string()
            )]
        );
        again.observe(&started("agent-1", "/wt/a", ""), 4);
        assert!(again.get("agent-1").unwrap().shared_items.is_empty());
        assert!(again.get("agent-1").unwrap().shared_not_given.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #932: what an adapter agent last reported of its session is written beside the ledger (also when it came before the agent's
    /// start), read back by a later node, replaced by a newer report, and removed when the agent ends or is not taken up.
    #[test]
    /// ADR-0101: a kept agent's always answers are written beside its session, read back by a later node (which says them again after
    /// it takes the agent up), bounded and never twice; a new process, an end or an interruption drops them.
    fn a_kept_agents_always_answers_survive_a_node_restart_and_end_with_its_process() {
        let dir = temp("kept-always");
        let l = Ledger::open(&dir, 1).unwrap();
        let always = |id: &str| {
            Body::AgentAlwaysAllowed(v1::AgentAlwaysAllowed {
                agent_id: "agent-1".into(),
                approval_id: id.into(),
                action: "run_command".into(),
                signer_device_id: "phone".into(),
                at_ms: 2,
            })
        };
        l.observe(&started("agent-1", "/wt/a", ""), 2);
        l.observe(&always("ap-1"), 3);
        l.observe(&always("ap-1"), 4);
        for i in 0..20 {
            l.observe(&always(&format!("x-{i}")), 5);
        }
        l.flush_all().unwrap();
        let again = Ledger::open(&dir, 6).unwrap();
        let kept = again.kept_session("agent-1");
        assert_eq!(kept.always.len(), MAX_KEPT_ALWAYS);
        assert_eq!(kept.always.last().unwrap().approval_id, "x-19");
        assert!(kept
            .bodies()
            .iter()
            .any(|b| matches!(b, Body::AgentAlwaysAllowed(a) if a.approval_id == "x-19")));
        // A new process of the running agent (a restart after a crash, on the node that ran it) holds none of them.
        l.observe(&started("agent-1", "/wt/a", ""), 7);
        assert!(l.kept_session("agent-1").always.is_empty());
        l.observe(&always("ap-2"), 8);
        assert_eq!(l.kept_session("agent-1").always.len(), 1);
        l.observe(
            &Body::AgentInterrupted(v1::AgentInterrupted {
                agent_id: "agent-1".into(),
                ..Default::default()
            }),
            9,
        );
        assert!(l.kept_session("agent-1").always.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F2744: a kept session file is never refused by the reader's own size bound while every part of it is within what is kept: the
    /// three reports at their largest and the sixteen always answers at theirs, with the framing the file adds around each.
    #[test]
    fn a_kept_session_of_the_largest_parts_is_read_back() {
        use prost::Message;
        let dir = temp("kept-largest");
        let l = Ledger::open(&dir, 1).unwrap();
        // Strings grown one byte at a time until the message is exactly as large as is kept.
        let fill = |max: usize, make: &dyn Fn(String) -> usize| {
            let mut n = 0;
            while make("a".repeat(n)) < max {
                n += 1;
            }
            "a".repeat(n)
        };
        let options = |pad: String| v1::AgentSessionOptions {
            agent_id: "agent-1".into(),
            current_mode: pad,
            ..Default::default()
        };
        let config = |pad: String| v1::AgentSessionConfig {
            agent_id: "agent-1".into(),
            options: vec![v1::SessionConfigOption {
                description: pad,
                ..Default::default()
            }],
        };
        let commands = |pad: String| v1::AgentCommands {
            agent_id: "agent-1".into(),
            commands: vec![v1::AgentCommand {
                description: pad,
                ..Default::default()
            }],
        };
        let always = |i: usize, pad: String| v1::AgentAlwaysAllowed {
            agent_id: "agent-1".into(),
            approval_id: format!("ap-{i:02}"),
            action: pad,
            ..Default::default()
        };
        let o = options(fill(MAX_KEPT_REPORT, &|p| options(p).encoded_len()));
        let c = config(fill(MAX_KEPT_REPORT, &|p| config(p).encoded_len()));
        let m = commands(fill(MAX_KEPT_REPORT, &|p| commands(p).encoded_len()));
        let a = fill(1024, &|p| always(0, p).encoded_len());
        assert_eq!(
            o.encoded_len(),
            MAX_KEPT_REPORT,
            "control: as large as is kept"
        );
        l.observe(&started("agent-1", "/wt/a", ""), 2);
        l.observe(&Body::AgentSessionOptions(o), 3);
        l.observe(&Body::AgentSessionConfig(c), 3);
        l.observe(&Body::AgentCommands(m), 3);
        for i in 0..MAX_KEPT_ALWAYS {
            l.observe(&Body::AgentAlwaysAllowed(always(i, a.clone())), 4);
        }
        let kept_here = l.kept_session("agent-1");
        assert!(
            kept_here.options.is_some()
                && kept_here.config.is_some()
                && kept_here.commands.is_some()
        );
        assert_eq!(kept_here.always.len(), MAX_KEPT_ALWAYS);
        l.flush_all().unwrap();
        let file = dir.join(LEDGER_DIR).join("kept-agent-1.pb");
        let size = std::fs::metadata(&file).unwrap().len();
        let again = Ledger::open(&dir, 5).unwrap();
        let back = again.kept_session("agent-1");
        assert_eq!(
            back,
            kept_here,
            "a kept session of the largest parts was not read back: the file is {size} bytes, the reader's bound is {MAX_KEPT_BYTES}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_kept_session_is_written_read_back_and_removed() {
        let dir = temp("kept");
        let l = Ledger::open(&dir, 1).unwrap();
        let options = |mode: &str| {
            Body::AgentSessionOptions(v1::AgentSessionOptions {
                agent_id: "agent-1".into(),
                current_mode: mode.into(),
                ..Default::default()
            })
        };
        l.observe(&options("plan"), 2);
        l.observe(&started("agent-1", "/wt/a", ""), 3);
        l.observe(&options("bypassPermissions"), 4);
        l.flush_all().unwrap();
        let file = dir.join(LEDGER_DIR).join("kept-agent-1.pb");
        assert!(file.is_file());
        let again = Ledger::open(&dir, 5).unwrap();
        let kept = again.kept_session("agent-1");
        assert_eq!(kept.options.unwrap().current_mode, "bypassPermissions");
        assert!(kept.config.is_none());
        again.forget_kept_except(&["agent-1"]);
        assert!(file.is_file());
        again.observe(
            &Body::AgentExited(v1::AgentExited {
                agent_id: "agent-1".into(),
                exit_code: 0,
                ..Default::default()
            }),
            6,
        );
        assert_eq!(again.kept_session("agent-1"), KeptSession::default());
        again.flush_all().unwrap();
        assert!(!file.exists(), "an ended agent kept its session");
        again.observe(&options("plan"), 7);
        again.flush_all().unwrap();
        assert!(file.is_file());
        again.flush_all().unwrap();
        again.forget_kept_except(&[]);
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Codex review of #928: a kept session only on disk (a later node opened the ledger and has not read it) is an earlier process's
    /// once the agent is interrupted, and must not come back for the agent's next process. A restart of a running agent drops it too;
    /// a resume keeps what its new process reported before the start was recorded.
    #[test]
    fn a_kept_session_only_on_disk_goes_when_the_agent_is_interrupted_or_restarted() {
        let dir = temp("kept-stale");
        let options = |mode: &str| {
            Body::AgentSessionOptions(v1::AgentSessionOptions {
                agent_id: "agent-1".into(),
                current_mode: mode.into(),
                ..Default::default()
            })
        };
        let file = dir.join(LEDGER_DIR).join("kept-agent-1.pb");
        let old = Ledger::open(&dir, 1).unwrap();
        old.observe(&started("agent-1", "/wt/a", ""), 2);
        old.observe(&options("bypassPermissions"), 3);
        old.flush_all().unwrap();
        drop(old);
        let current = Ledger::open(&dir, 4).unwrap();
        current.observe(
            &Body::AgentInterrupted(v1::AgentInterrupted {
                agent_id: "agent-1".into(),
                ..Default::default()
            }),
            5,
        );
        assert_eq!(current.kept_session("agent-1"), KeptSession::default());
        current.flush_all().unwrap();
        assert!(
            !file.exists(),
            "an interrupted agent kept its session on disk"
        );
        // The resumed process reports before its start is recorded: that report is its own and stays.
        current.observe(&options("plan"), 6);
        current.observe(&started("agent-1", "/wt/a", ""), 7);
        assert_eq!(
            current
                .kept_session("agent-1")
                .options
                .map(|o| o.current_mode),
            Some("plan".to_string())
        );
        current.flush_all().unwrap();
        drop(current);
        // A restart of the running agent (after a crash) is a new process: what the old one reported goes, from disk too.
        let later = Ledger::open(&dir, 8).unwrap();
        // As if it were running again (taken up, or this node's own).
        let mut st = later.st();
        if let Some(e) = st.entries.get_mut("agent-1") {
            e.interrupted_at_ms = 0;
        }
        drop(st);
        later.observe(&started("agent-1", "/wt/a", ""), 10);
        assert_eq!(later.kept_session("agent-1"), KeptSession::default());
        later.flush_all().unwrap();
        assert!(
            !file.exists(),
            "a restarted agent kept the old process's session"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-18809: what such an agent's session last said stays for the start that takes it up, until a resume: the new run never has the
    /// modes and the always answers of the one before.
    #[test]
    fn a_kept_session_outlives_an_interruption_that_left_the_agent_running_but_no_resume() {
        let dir = temp("kept-left");
        let mode = |mode: &str| {
            Body::AgentSessionOptions(v1::AgentSessionOptions {
                agent_id: "agent-1".into(),
                current_mode: mode.into(),
                ..Default::default()
            })
        };
        let interrupted = Body::AgentInterrupted(v1::AgentInterrupted {
            agent_id: "agent-1".into(),
            kept: v1::KeptThroughRestart::Yes as i32,
            ..Default::default()
        });
        let file = dir.join(LEDGER_DIR).join("kept-agent-1.pb");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 2);
        l.observe(&mode("bypassPermissions"), 3);
        l.observe(
            &Body::AgentAlwaysAllowed(v1::AgentAlwaysAllowed {
                agent_id: "agent-1".into(),
                approval_id: "p1".into(),
                ..Default::default()
            }),
            3,
        );
        l.flush_all().unwrap();
        drop(l);
        // Two starts in a row that could not take it up.
        for at in [4, 5] {
            let l = Ledger::open(&dir, at).unwrap();
            l.forget_kept_except(&["agent-1"]);
            l.observe(&interrupted, at);
            l.flush_all().unwrap();
            assert!(file.exists());
            let kept = l.kept_session("agent-1");
            assert_eq!(kept.options.unwrap().current_mode, "bypassPermissions");
            assert_eq!(kept.always.len(), 1);
        }
        // One that ended before the next start: that start says so, and a resume by itself finds nothing either.
        let whole = std::fs::read(&file).unwrap();
        let l = Ledger::open(&dir, 6).unwrap();
        let mut over = interrupted.clone();
        if let Body::AgentInterrupted(i) = &mut over {
            i.kept = v1::KeptThroughRestart::Unspecified as i32;
        }
        l.observe(&over, 6);
        l.flush_all().unwrap();
        assert!(!file.exists());
        assert_eq!(l.kept_session("agent-1"), KeptSession::default());
        drop(l);
        std::fs::write(&file, whole).unwrap();
        let l = Ledger::open(&dir, 6).unwrap();
        l.observe(&interrupted, 6);
        assert_eq!(l.kept_session("agent-1").always.len(), 1);
        l.drop_kept_session("agent-1");
        assert_eq!(l.kept_session("agent-1"), KeptSession::default());
        // What the new process says before its start is recorded is its own.
        l.observe(&mode("plan"), 7);
        l.observe(&started("agent-1", "/wt/a", ""), 8);
        l.flush_all().unwrap();
        drop(l);
        let kept = Ledger::open(&dir, 9).unwrap().kept_session("agent-1");
        assert_eq!(kept.options.unwrap().current_mode, "plan");
        assert!(kept.always.is_empty(), "an old always answer came back");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Independent review of #928: a report larger than the hub keeps is not kept (and the one before it goes, as it was replaced),
    /// and an unfinished write is swept at the next start.
    #[test]
    fn a_kept_report_is_bounded_and_unfinished_writes_are_swept() {
        let dir = temp("kept-bound");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 2);
        let commands = |n: usize| {
            Body::AgentCommands(v1::AgentCommands {
                agent_id: "agent-1".into(),
                commands: (0..n)
                    .map(|i| v1::AgentCommand {
                        name: format!("c{i}"),
                        description: "d".repeat(1000),
                        input_hint: String::new(),
                    })
                    .collect(),
            })
        };
        l.observe(&commands(2), 3);
        assert!(l.kept_session("agent-1").commands.is_some());
        l.observe(&commands(100), 4);
        assert!(
            l.kept_session("agent-1").commands.is_none(),
            "a report larger than the hub keeps was kept"
        );
        let sessions = dir.join(LEDGER_DIR);
        let stray = sessions.join("kept-agent-1.pb.tmp-99999");
        std::fs::write(&stray, b"half").unwrap();
        l.forget_kept_except(&["agent-1"]);
        assert!(!stray.exists(), "an unfinished write was left behind");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Independent verification of #928: a reader (a resync announcement on the uplink thread) that looks for a kept session while the
    /// agent's end is recorded must never bring the old file back, in memory or on disk. The file is only on disk (a later node opened
    /// the ledger), and the reader loops while `AgentExited` is observed; 200 rounds.
    #[test]
    fn a_reader_never_brings_back_the_session_of_an_agent_that_ended() {
        let dir = temp("kept-race");
        let file = dir.join(LEDGER_DIR).join("kept-agent-1.pb");
        for round in 0..200u64 {
            let _ = std::fs::remove_dir_all(&dir);
            {
                let old = Ledger::open(&dir, 1).unwrap();
                old.observe(&started("agent-1", "/wt/a", ""), 2);
                old.observe(
                    &Body::AgentSessionOptions(v1::AgentSessionOptions {
                        agent_id: "agent-1".into(),
                        current_mode: "bypassPermissions".into(),
                        ..Default::default()
                    }),
                    3,
                );
                old.flush_all().unwrap();
            }
            assert!(file.is_file(), "round {round}: setup");
            let l = std::sync::Arc::new(Ledger::open(&dir, 4).unwrap());
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let reader = {
                let (l, stop) = (std::sync::Arc::clone(&l), std::sync::Arc::clone(&stop));
                std::thread::spawn(move || {
                    while !stop.load(std::sync::atomic::Ordering::Acquire) {
                        let _ = l.kept_session("agent-1");
                    }
                })
            };
            l.observe(
                &Body::AgentExited(v1::AgentExited {
                    agent_id: "agent-1".into(),
                    exit_code: 0,
                    ..Default::default()
                }),
                5,
            );
            stop.store(true, std::sync::atomic::Ordering::Release);
            reader.join().unwrap();
            l.flush_all().unwrap();
            assert_eq!(
                l.kept_session("agent-1"),
                KeptSession::default(),
                "round {round}: an ended agent's session came back in memory"
            );
            assert!(
                !file.exists(),
                "round {round}: an ended agent's session came back on disk"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ending a terminal agent (nothing kept anywhere) starts no writer.
    #[test]
    fn an_agent_with_nothing_kept_starts_no_writer() {
        let dir = temp("kept-none");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 2);
        l.observe(
            &Body::AgentExited(v1::AgentExited {
                agent_id: "agent-1".into(),
                exit_code: 0,
                ..Default::default()
            }),
            3,
        );
        let st = l.st();
        assert!(!st.kept_writer && st.kept_pending.is_empty());
        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_kept_removal_hides_the_old_report_and_can_be_retried() {
        let dir = temp("kept-remove-failed");
        let sessions = dir.join(LEDGER_DIR);
        let file = sessions.join("kept-agent-1.pb");
        let backup = sessions.join("original.pb");
        let options = |agent_id: &str| {
            Body::AgentSessionOptions(v1::AgentSessionOptions {
                agent_id: agent_id.into(),
                current_mode: "bypassPermissions".into(),
                ..Default::default()
            })
        };
        let start = started("agent-1", "/wt/a", "");
        let old = Ledger::open(&dir, 1).unwrap();
        old.observe(&start, 2);
        old.observe(&options("agent-1"), 3);
        old.flush_all().unwrap();
        drop(old);

        // A directory at the sidecar path makes remove_file fail on every platform. Restore the sidecar itself after the attempt.
        std::fs::rename(&file, &backup).unwrap();
        std::fs::create_dir(&file).unwrap();
        let ledger = Ledger::open(&dir, 4).unwrap();
        // Drive the single writer ourselves so both pending changes are in its batch.
        ledger.st().kept_writer = true;
        ledger.observe(
            &Body::AgentInterrupted(v1::AgentInterrupted {
                agent_id: "agent-1".into(),
                ..Default::default()
            }),
            5,
        );
        ledger.observe(&start, 6);
        ledger.observe(&options("agent-2"), 7);
        kept_writer(&ledger.state, &ledger.write, Some(&sessions));
        assert!(!ledger.st().kept_writer);
        assert!(sessions.join("kept-agent-2.pb").is_file());
        std::fs::remove_dir(&file).unwrap();
        std::fs::rename(&backup, &file).unwrap();

        let report = ledger.kept_session("agent-1");
        let still_on_disk = file.is_file();
        ledger.flush_all().unwrap();
        let removed_on_retry = !file.exists();
        drop(ledger);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(still_on_disk);
        assert_eq!(report, KeptSession::default());
        assert!(removed_on_retry);
    }

    #[test]
    fn a_failed_startup_sweep_hides_the_previous_processs_report() {
        let dir = temp("kept-sweep-failed");
        let sessions = dir.join(LEDGER_DIR);
        let file = sessions.join("kept-agent-1.pb");
        let backup = sessions.join("original.pb");
        let start = started("agent-1", "/wt/a", "");
        let old = Ledger::open(&dir, 1).unwrap();
        old.observe(&start, 2);
        old.observe(
            &Body::AgentSessionOptions(v1::AgentSessionOptions {
                agent_id: "agent-1".into(),
                current_mode: "bypassPermissions".into(),
                ..Default::default()
            }),
            3,
        );
        old.flush_all().unwrap();
        drop(old);

        std::fs::rename(&file, &backup).unwrap();
        std::fs::create_dir(&file).unwrap();
        let ledger = Ledger::open(&dir, 4).unwrap();
        ledger.forget_kept_except(&[]);
        std::fs::remove_dir(&file).unwrap();
        std::fs::rename(&backup, &file).unwrap();
        ledger.observe(&start, 5);

        let report = ledger.kept_session("agent-1");
        ledger.flush_all().unwrap();
        let removed_on_retry = !file.exists();
        drop(ledger);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(report, KeptSession::default());
        assert!(removed_on_retry);
    }

    #[test]
    fn states_held_for_agents_not_yet_started_are_bounded() {
        let l = Ledger::in_memory();
        for n in 0..(MAX_EARLY + 10) {
            l.observe(&state_event(&format!("agent-{n}"), v1::AgentState::Idle), 1);
        }
        assert_eq!(l.st().early_states.len(), MAX_EARLY);
    }

    #[test]
    fn prompt_publication_is_bounded_and_a_failed_restart_leaves_no_pending_state() {
        let l = Ledger::in_memory();
        for n in 0..MAX_EARLY + 1 {
            l.prompt_at_start(&format!("agent-{n}"), "a".repeat(64));
        }
        assert_eq!(l.st().early_prompt.len(), MAX_EARLY);
        let id = "agent-0";
        l.restart_spawned(id, true);
        l.restart_published(id);
        assert!(!l.restarting(id));
        assert!(!l.st().restarting.contains_key(id));
        assert!(!l.st().early_prompt.contains_key(id));
    }

    #[test]
    fn prompt_snapshots_are_swept_on_open_except_current_and_prior_conversations() {
        let d = temp("prompt-sweep");
        let l = Ledger::open(&d, 1).unwrap();
        let id = "agent-1";
        let current = "a".repeat(64);
        let previous = "b".repeat(64);
        let orphan = "c".repeat(64);
        let dir = d.as_ref().join(crate::shared_items::DIR);
        std::fs::create_dir_all(&dir).unwrap();
        let pin = |r: &str| dir.join(format!("{r}.prompt"));
        for r in [&current, &previous, &orphan] {
            std::fs::write(pin(r), b"fixture").unwrap();
        }
        std::fs::write(pin("other"), b"keep").unwrap();
        l.prompt_at_start(id, previous.clone());
        l.observe(&started(id, "/wt/a", ""), 2);
        l.observe(
            &Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: id.into(),
                session_id: "prior".into(),
            }),
            3,
        );
        l.restart_spawned(id, true);
        l.prompt_at_start(id, current.clone());
        l.observe(&started(id, "/wt/a", ""), 4);
        l.restart_published(id);
        l.flush().unwrap();
        drop(l);
        let l = Ledger::open(&d, 5).unwrap();
        assert_eq!(l.get(id).unwrap().prompt_revision, current);
        assert!(pin(&current).exists());
        assert!(pin(&previous).exists());
        assert!(pin("other").exists());
        assert!(!pin(&orphan).exists());
    }

    #[test]
    fn fresh_restart_keeps_the_old_conversations_prompt_across_reopen() {
        let l = Ledger::in_memory();
        let id = "agent-1";
        let old = "a".repeat(64);
        let new = "b".repeat(64);
        l.prompt_at_start(id, old.clone());
        l.observe(&started(id, "/wt/a", ""), 1);
        l.observe(
            &Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: id.into(),
                session_id: "original".into(),
            }),
            2,
        );
        l.prompt_at_start(id, new.clone());
        l.restart_spawned(id, true);
        l.observe(&started(id, "/wt/a", ""), 3);
        let e = Entry::from_json(&l.get(id).unwrap().to_json()).unwrap();
        assert_eq!(e.prompt_revision, new);
        assert_eq!(e.prior_prompts, vec![("original".into(), old)]);
    }

    #[test]
    fn mismatch_is_recorded_once_for_its_run_and_does_not_change_the_session() {
        let l = Ledger::in_memory();
        let id = "agent-1";
        let Body::AgentStarted(mut a) = started(id, "/wt/a", "") else {
            unreachable!()
        };
        a.run_id = vec![7; 16];
        l.observe(&Body::AgentStarted(a.clone()), 1);
        l.observe(
            &Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: id.into(),
                session_id: "original".into(),
            }),
            2,
        );
        assert!(!l.note_session_mismatch(id, [8; 16]));
        assert!(l.note_session_mismatch(id, [7; 16]));
        assert!(!l.note_session_mismatch(id, [7; 16]));
        let e = Entry::from_json(&l.get(id).unwrap().to_json()).unwrap();
        assert!(e.session_mismatch);
        assert_eq!(e.session_id, "original");
        a.run_id = vec![8; 16];
        l.observe(&Body::AgentStarted(a), 3);
        assert!(!l.get(id).unwrap().session_mismatch);
    }

    /// The doctor audit (2026-12-17, agent-32 on gmktec-ubuntu): a verified switch changes the held id in the same run, and the
    /// mismatch noted before it ("the saved conversation is unchanged") no longer holds. The same id said again keeps it.
    #[test]
    fn a_change_of_the_held_conversation_clears_the_mismatch() {
        let l = Ledger::in_memory();
        let id = "agent-1";
        let Body::AgentStarted(mut a) = started(id, "/wt/a", "") else {
            unreachable!()
        };
        a.run_id = vec![7; 16];
        l.observe(&Body::AgentStarted(a), 1);
        let report = |session: &str| {
            Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: id.into(),
                session_id: session.into(),
            })
        };
        l.observe(&report("original"), 2);
        assert!(l.note_session_mismatch(id, [7; 16]));
        l.observe(&report("original"), 3);
        assert!(l.get(id).unwrap().session_mismatch, "the same id");
        l.observe(&report("switched"), 4);
        let e = Entry::from_json(&l.get(id).unwrap().to_json()).unwrap();
        assert_eq!(e.session_id, "switched");
        assert!(!e.session_mismatch);
    }

    #[test]
    fn new_conversation_invalidates_old_identity_and_defers_fast_exit() {
        let l = Ledger::in_memory();
        let id = "agent-1";
        let report = |session: &str| {
            Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: id.into(),
                session_id: session.into(),
            })
        };
        let exit = Body::AgentExited(v1::AgentExited {
            agent_id: id.into(),
            exit_code: 1,
            ..Default::default()
        });
        l.picked_at_start(id);
        l.observe(&started(id, "/wt/a", ""), 1);
        l.observe(&report("old"), 2);
        l.observe(&exit, 3);
        l.st().entries.get_mut(id).unwrap().run = Some([3; 16]);
        assert!(l.restartable(id, 4).is_some());
        assert!(l.restartable(id, KEEP_MS + 4).is_none());
        l.restart_spawned(id, true);
        assert!(l.restartable(id, 5).is_none());
        assert!(l.defer_restart_exit(id, 1));
        l.observe(&report("new"), 6);
        l.observe(&started(id, "/wt/a", ""), 7);
        let e = l.get(id).unwrap();
        assert_eq!(e.run, None);
        assert_eq!(e.session_id, "new");
        assert!(!e.picked);
        assert!(l.restarting(id));
        assert_eq!(l.restart_published(id), Some(1));
        assert!(!l.defer_restart_exit(id, 1));
        l.observe(&exit, 8);
        assert!(l.get(id).unwrap().ended);
    }

    /// t-13860: what the holder runs for an agent is written with the entry its start makes, and only for the run it was seen of.
    #[test]
    fn a_start_writes_what_the_holder_runs_in_the_same_write() {
        let dir = temp("held-at-start");
        let l = Ledger::open(&dir, 1_000).unwrap();
        let start = |run: [u8; 16]| crate::supervisor::HeldTerminalStart {
            run,
            process: agora_platform::ProcessIdentity {
                pid: 41,
                group: 41,
                started: 7,
                boot: "b".into(),
                name: "probe".into(),
            },
            since_ms: 900,
            holder: (5, 6),
            launched_level: Some("worktree"),
            next_level: "worktree",
            held: Some((true, None)),
            kept_job: None,
            grant_project: "p".into(),
            account: Some("acct-0123456789abcdef".into()),
        };
        let started = |id: &str, run: u8| {
            Body::AgentStarted(v1::AgentStarted {
                agent_id: id.into(),
                kind: "probe".into(),
                worktree_id: "/x".into(),
                run_id: vec![run; 16],
                ..Default::default()
            })
        };
        let file = || std::fs::read_to_string(dir.join(LEDGER_DIR).join(LEDGER_FILE)).unwrap();
        l.held_at_start("agent-1", start([1; 16]));
        assert!(!file().contains("agent-1"));
        l.observe(&started("agent-1", 1), 2_000);
        // One write: the file already has it all, with no second flush.
        let v: Value = serde_json::from_str(&file()).unwrap();
        let e = &v["entries"][0];
        assert_eq!((&e["pid"], &e["process_started"]), (&json!(41), &json!(7)));
        assert_eq!(e["process_since_ms"], 900);
        assert_eq!(
            (&e["holder_pid"], &e["holder_started"]),
            (&json!(5), &json!(6))
        );
        assert_eq!(e["confinement"], "worktree");
        assert_eq!(e["confined_by"], agora_platform::CONFINED_BY);
        assert_eq!(e["namespaced"], true);
        // Its account too: a node that goes now leaves it known, for `account remove` and for a later resume.
        assert_eq!(e["account"], "acct-0123456789abcdef");
        assert_eq!(
            l.get("agent-1").unwrap().start_grant_project,
            "",
            "no grant"
        );
        // One started under a grant is written with the grant's project (ADR-0170), so a node that goes now leaves it to be found.
        l.held_at_start("agent-5", start([8; 16]));
        l.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-5".into(),
                run_id: vec![8; 16],
                start_grant_id: "0123456789abcdef0123456789abcdef".into(),
                ..Default::default()
            }),
            2_050,
        );
        assert_eq!(l.get("agent-5").unwrap().start_grant_project, "p");
        // Another run's start takes nothing of it, and it does not wait for a later one.
        l.held_at_start("agent-2", start([2; 16]));
        l.observe(&started("agent-2", 3), 2_100);
        l.observe(&started("agent-2", 2), 2_200);
        let e = l.get("agent-2").unwrap();
        assert_eq!((e.pid, e.holder_pid), (0, 0));
        // Many whose start never came keep no new one out.
        for n in 0..MAX_EARLY + 10 {
            l.held_at_start(&format!("agent-{}", 100 + n), start([5; 16]));
        }
        assert_eq!(l.st().early_held.len(), MAX_EARLY);
        l.held_at_start("agent-4", start([6; 16]));
        l.observe(&started("agent-4", 6), 2_250);
        assert_eq!(l.get("agent-4").unwrap().pid, 41);
        // One whose exit was recorded before its start names no process.
        l.held_at_start("agent-3", start([4; 16]));
        l.observe(
            &Body::AgentExited(v1::AgentExited {
                agent_id: "agent-3".into(),
                ..Default::default()
            }),
            2_300,
        );
        l.observe(&started("agent-3", 4), 2_400);
        let e = l.get("agent-3").unwrap();
        assert!(e.ended);
        assert_eq!((e.pid, e.holder_pid), (0, 0));
    }

    /// Review of #1221 (F1620): exits held for agents whose start never comes (more than [`MAX_EARLY`] of them) do not keep a new
    /// one out: the oldest goes, and an agent whose exit is recorded just before its start still ends.
    #[test]
    fn an_early_exit_is_held_after_many_orphaned_ones() {
        let exited = |id: &str| {
            Body::AgentExited(v1::AgentExited {
                agent_id: id.into(),
                exit_code: 1,
                ..Default::default()
            })
        };
        let l = Ledger::in_memory();
        for n in 0..(MAX_EARLY + 10) {
            l.observe(&exited(&format!("orphan-{n}")), 1);
        }
        assert_eq!(l.st().early_exits.len(), MAX_EARLY);
        l.observe(&exited("agent-1"), 2);
        assert_eq!(l.st().early_exits.len(), MAX_EARLY);
        l.observe(&started("agent-1", "/wt/a", ""), 3);
        assert!(l.get("agent-1").unwrap().ended);
        assert_eq!(l.st().early_exits.len(), MAX_EARLY - 1);
    }

    fn directory_start(l: &Ledger, id: &str, path: &str, now: u64) {
        l.observe(
            &Body::WorkspaceRegistered(v1::WorkspaceRegistered {
                workspace_id: format!("directory:{path}"),
                node_id: "n".into(),
                project_id: "p".into(),
                path: path.into(),
                git_root: path.into(),
                branch: "main".into(),
                managed_worktree: false,
                files_changed: 0,
            }),
            now,
        );
        l.observe(
            &Body::AgentWorkspaceBound(v1::AgentWorkspaceBound {
                agent_id: id.into(),
                workspace_id: format!("directory:{path}"),
            }),
            now,
        );
        l.observe(&started(id, "", ""), now);
    }

    /// t-17968: the folder registered again with another branch moves every agent bound to it to that branch, and only those, also
    /// through a restart of the node.
    #[test]
    fn a_folder_registered_again_with_another_branch_moves_its_agents_and_is_kept() {
        let dir = temp("branch-switch");
        let l = Ledger::open(&dir, 1_000).unwrap();
        directory_start(&l, "agent-1", "/work/a", 1_000);
        directory_start(&l, "agent-2", "/work/a", 1_000);
        directory_start(&l, "agent-3", "/work/b", 1_000);
        l.flush().unwrap();
        l.observe(
            &Body::WorkspaceRegistered(v1::WorkspaceRegistered {
                workspace_id: "directory:/work/a".into(),
                node_id: "n".into(),
                project_id: "p".into(),
                path: "/work/a".into(),
                git_root: "/work/a".into(),
                branch: "feature".into(),
                managed_worktree: false,
                files_changed: 0,
            }),
            1_100,
        );
        assert!(l.st().dirty, "written with the next write");
        assert_eq!(l.get("agent-1").unwrap().branch, "feature");
        assert_eq!(l.get("agent-2").unwrap().branch, "feature");
        assert_eq!(l.get("agent-3").unwrap().branch, "main", "another folder");
        l.flush().unwrap();
        drop(l);
        let l = Ledger::open(&dir, 2_000).unwrap();
        assert_eq!(l.get("agent-1").unwrap().branch, "feature");
        assert_eq!(l.get("agent-3").unwrap().branch, "main");
    }

    /// t-17968 (agent-335): after a restart of the node the folders agents were bound to are not known again, yet a switch moves every
    /// agent of that folder, so one that resumes later does not announce the old branch for it.
    #[test]
    fn a_branch_switched_after_a_restart_moves_the_agents_that_have_not_resumed() {
        let dir = temp("branch-after-restart");
        let l = Ledger::open(&dir, 1_000).unwrap();
        directory_start(&l, "agent-1", "/work/a", 1_000);
        directory_start(&l, "agent-2", "/work/a", 1_000);
        l.flush().unwrap();
        drop(l);
        let l = Ledger::open(&dir, 2_000).unwrap();
        // Only agent-1 is taken up again; its folder is registered and then switched.
        directory_start(&l, "agent-1", "/work/a", 2_000);
        l.observe(
            &Body::WorkspaceRegistered(v1::WorkspaceRegistered {
                workspace_id: "directory:/work/a".into(),
                node_id: "n".into(),
                project_id: "p".into(),
                path: "/work/a".into(),
                git_root: "/work/a".into(),
                branch: "feature".into(),
                managed_worktree: false,
                files_changed: 0,
            }),
            2_100,
        );
        assert_eq!(l.get("agent-1").unwrap().branch, "feature");
        assert_eq!(
            l.get("agent-2").unwrap().branch,
            "feature",
            "not bound since the restart, and moved all the same"
        );
    }

    #[test]
    fn an_agent_that_did_not_end_is_interrupted_at_the_next_open_with_its_folder_and_session() {
        let dir = temp("interrupted");
        let l = Ledger::open(&dir, 1_000).unwrap();
        directory_start(&l, "agent-1", "/work/a", 1_000);
        l.observe(
            &Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: "agent-1".into(),
                session_id: "s-9".into(),
            }),
            1_100,
        );
        l.observe(&started("agent-2", "/wt/b", "agent-1"), 1_200);
        l.observe(
            &Body::AgentExited(v1::AgentExited {
                agent_id: "agent-2".into(),
                exit_code: 0,
                ..Default::default()
            }),
            1_300,
        );
        l.observe(
            &Body::AgentStateChanged(v1::AgentStateChanged {
                agent_id: "agent-1".into(),
                state: v1::AgentState::Working as i32,
                reported: false,
            }),
            1_400,
        );
        // The node stops (no end recorded for agent-1); a clean stop writes the last state.
        l.flush().unwrap();
        drop(l);
        let again = Ledger::open(&dir, 5_000).unwrap();
        let found = again.interrupted();
        assert_eq!(found.len(), 1);
        let e = &found[0];
        assert_eq!(e.agent_id, "agent-1");
        assert_eq!(e.folder, "/work/a");
        assert!(e.directory);
        assert_eq!(e.session_id, "s-9");
        assert_eq!(e.last_state, "working");
        assert_eq!(e.started_at_ms, 1_000);
        assert_eq!(e.interrupted_at_ms, 5_000);
        assert!(again.get("agent-2").is_some_and(|e| e.ended));
        // Ids are never given twice.
        assert_eq!(again.next_id(), 3);
        // Resumed: running again, not interrupted any more, same start time and session.
        again.observe(&started("agent-1", "", ""), 6_000);
        let e = again.get("agent-1").unwrap();
        assert!(!e.interrupted() && !e.ended);
        assert_eq!(
            (e.folder.as_str(), e.session_id.as_str()),
            ("/work/a", "s-9")
        );
        assert_eq!(e.started_at_ms, 1_000);
    }

    #[cfg(unix)]
    #[test]
    fn the_ledger_is_owner_only_and_replaced_whole() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("private");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 2);
        let folder = dir.join(LEDGER_DIR);
        let file = folder.join(LEDGER_FILE);
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&folder), 0o700);
        assert_eq!(mode(&file), 0o600);
        // Nothing but the ledger, its copy and the file that says it is not late in its folder: no temporary file left behind.
        let mut names: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, [NOT_LATE_FILE, LEDGER_COPY_FILE, LEDGER_FILE]);
    }

    #[test]
    fn the_ledger_round_trips_when_its_entries_exceed_the_file_budget() {
        let dir = temp("byte-budget");
        let mut l = Ledger::in_memory();
        let folder = format!("/{}", vec!["p".repeat(248); 16].join("/"));
        for i in 1..=MAX_ENTRIES {
            let id = format!("agent-{i}");
            directory_start(&l, &id, &folder, 100 + i as u64);
            if i > 1 && i <= 32 {
                l.observe(
                    &Body::AgentExited(v1::AgentExited {
                        agent_id: id,
                        exit_code: 0,
                        ..Default::default()
                    }),
                    100 + i as u64,
                );
            }
        }
        let sessions = dir.join(LEDGER_DIR);
        std::fs::create_dir(&sessions).unwrap();
        let path = sessions.join(LEDGER_FILE);
        // Write one snapshot of the same events an on-disk ledger receives.
        l.path = Some(path.clone());
        l.st().dirty = true;
        l.flush().unwrap();
        let size = std::fs::metadata(&path).unwrap().len();
        drop(l);
        let l = Ledger::open(&dir, 1_000).unwrap();
        let first_active = l.get("agent-1");
        let latest = l.get(&format!("agent-{MAX_ENTRIES}"));
        let first_ended = l.get("agent-2");
        let next = l.next_id();
        drop(l);
        std::fs::remove_dir_all(dir).unwrap();

        assert!(size <= MAX_FILE_BYTES, "{size} bytes");
        assert!(
            first_ended.is_none(),
            "oldest ended entry kept ahead of a running one"
        );
        for active in [first_active, latest] {
            let active = active.expect("running agent survived the write");
            assert!(active.interrupted());
            assert_eq!(active.folder, folder);
        }
        assert_eq!(next, MAX_ENTRIES as u64 + 1);
    }

    #[test]
    fn old_entries_go_after_fourteen_days_and_the_count_is_bounded() {
        let dir = temp("prune");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        drop(l);
        // Interrupted at 10, offered for 14 days from then.
        let l = Ledger::open(&dir, 10).unwrap();
        assert_eq!(l.interrupted().len(), 1);
        drop(l);
        let l = Ledger::open(&dir, 10 + KEEP_MS + 1).unwrap();
        // One look at the clock drops nothing (F517953).
        assert_eq!(l.interrupted().len(), 1);
        prune_aged(&mut l.st(), 10 + KEEP_MS + 1, true);
        assert!(l.interrupted().is_empty());
        assert!(l.get("agent-1").is_none());
        // The id is still not given again.
        assert_eq!(l.next_id(), 2);
        // In memory: the same rules, without a thousand writes.
        let l = Ledger::in_memory();
        for i in 0..(MAX_ENTRIES + 20) {
            let id = format!("agent-{}", i + 10);
            let t = 100 + i as u64;
            l.observe(&started(&id, "/wt/x", ""), t);
            l.observe(
                &Body::AgentExited(v1::AgentExited {
                    agent_id: id,
                    exit_code: 0,
                    ..Default::default()
                }),
                t,
            );
        }
        assert_eq!(l.st().entries.len(), MAX_ENTRIES);
        assert!(l.get("agent-10").is_none());
    }

    /// #1120: a reopened ledger offers the agents that ended, directory agents as well as worktree ones, for 14 days from their end;
    /// an interrupted one is not among them (it is offered to resume instead).
    #[test]
    fn the_agents_that_ended_are_read_back_after_a_reopen_whatever_their_folder() {
        let dir = temp("ended");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-2", "/wt/a", ""), 1);
        directory_start(&l, "agent-1", "/work/repo", 2);
        l.observe(&started("agent-3", "/wt/c", ""), 3);
        for id in ["agent-1", "agent-2"] {
            l.observe(&state_event(id, v1::AgentState::Done), 5);
            l.observe(
                &Body::AgentExited(v1::AgentExited {
                    agent_id: id.into(),
                    exit_code: 0,
                    ..Default::default()
                }),
                10,
            );
        }
        drop(l);
        let l = Ledger::open(&dir, 20).unwrap();
        let ended = l.ended(20);
        let rows: Vec<_> = ended
            .iter()
            .map(|e| {
                (
                    e.agent_id.as_str(),
                    e.folder.as_str(),
                    e.directory,
                    e.last_state.as_str(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            vec![
                ("agent-1", "/work/repo", true, "done"),
                ("agent-2", "/wt/a", false, "done"),
            ]
        );
        assert!(ended.iter().all(|e| !e.managed_worktree));
        assert_eq!(l.interrupted().len(), 1, "agent-3 did not end");
        assert_eq!(l.ended(10 + KEEP_MS).len(), 2);
        assert!(l.ended(10 + KEEP_MS + 1).is_empty(), "kept 14 days only");
    }

    #[test]
    fn a_session_id_that_could_be_an_option_never_survives_into_the_ledger() {
        let long = "a".repeat(129);
        let bad = [
            "--dangerously-bypass-approvals-and-sandbox",
            "-x",
            "a b",
            "a;b",
            "ünï",
            "",
            long.as_str(),
        ];
        // Reported at run time (a hook, an adapter): not kept.
        let l = Ledger::in_memory();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        for id in bad {
            l.observe(
                &Body::AgentSessionReported(v1::AgentSessionReported {
                    agent_id: "agent-1".into(),
                    session_id: id.into(),
                }),
                2,
            );
            assert!(l.get("agent-1").unwrap().session_id.is_empty(), "{id:?}");
        }
        // Written into the file by someone else: dropped when it is read; the agent is offered Start again.
        let dir = temp("planted");
        std::fs::create_dir_all(dir.join(LEDGER_DIR)).unwrap();
        let entries: Vec<Value> = bad
            .iter()
            .enumerate()
            .map(|(i, id)| json!({"agent_id": format!("agent-{}", i + 1), "kind": "codex", "session_id": id, "started_at_ms": 1}))
            .chain([json!({"agent_id": "agent-9", "kind": "codex", "session_id": "0199aaaa-0000-4000-8000-000000000001", "started_at_ms": 1})])
            .collect();
        std::fs::write(
            dir.join(LEDGER_DIR).join(LEDGER_FILE),
            serde_json::to_vec(&json!({"version": 1, "next_id": 10, "entries": entries})).unwrap(),
        )
        .unwrap();
        let l = Ledger::open(&dir, 5).unwrap();
        let found = l.interrupted();
        assert_eq!(found.len(), bad.len() + 1);
        for e in &found {
            let ok = e.agent_id == "agent-9";
            assert_eq!(e.session_id.is_empty(), !ok, "{e:?}");
        }
    }

    #[test]
    fn concurrent_writes_leave_a_whole_ledger_with_every_agent() {
        let dir = temp("race");
        let l = std::sync::Arc::new(Ledger::open(&dir, 1).unwrap());
        let threads: Vec<_> = (0..8)
            .map(|t| {
                let l = std::sync::Arc::clone(&l);
                std::thread::spawn(move || {
                    for i in 0..10 {
                        l.observe(
                            &started(&format!("agent-{}", t * 100 + i + 1), "/wt/a", ""),
                            2,
                        );
                        l.flush().unwrap();
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        let again = Ledger::open(&dir, 3).unwrap();
        assert_eq!(again.interrupted().len(), 80);
        let mut names: Vec<_> = std::fs::read_dir(dir.join(LEDGER_DIR))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, [NOT_LATE_FILE, LEDGER_COPY_FILE, LEDGER_FILE]);
    }

    #[test]
    fn a_session_reported_before_its_start_is_recorded_is_kept() {
        let l = Ledger::in_memory();
        l.observe(
            &Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: "agent-1".into(),
                session_id: "native-s-1".into(),
            }),
            1,
        );
        l.observe(&started("agent-1", "/wt/a", ""), 2);
        assert_eq!(l.get("agent-1").unwrap().session_id, "native-s-1");
    }

    #[test]
    fn a_write_for_another_agent_between_binding_and_start_keeps_the_folder() {
        // The daemon records `AgentWorkspaceBound` and `AgentStarted` in two calls; another thread's write can land in between
        // and prune. Forced here by call order.
        let dir = temp("bound-race");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/one", ""), 1);
        l.observe(
            &Body::WorkspaceRegistered(v1::WorkspaceRegistered {
                workspace_id: "directory:/work/two".into(),
                node_id: "n".into(),
                project_id: "p".into(),
                path: "/work/two".into(),
                git_root: "/work/two".into(),
                branch: "main".into(),
                managed_worktree: false,
                files_changed: 0,
            }),
            2,
        );
        l.observe(
            &Body::AgentWorkspaceBound(v1::AgentWorkspaceBound {
                agent_id: "agent-2".into(),
                workspace_id: "directory:/work/two".into(),
            }),
            2,
        );
        l.observe(
            &Body::AgentExited(v1::AgentExited {
                agent_id: "agent-1".into(),
                exit_code: 0,
                ..Default::default()
            }),
            3,
        );
        l.observe(&started("agent-2", "", ""), 4);
        let e = l.get("agent-2").unwrap();
        assert_eq!((e.folder.as_str(), e.directory), ("/work/two", true));
        drop(l);
        // And after a restart, where it is offered again in that folder.
        let l = Ledger::open(&dir, 10).unwrap();
        assert!(l.knows_all());
        let e = l.get("agent-2").unwrap();
        assert!(e.interrupted());
        assert_eq!((e.folder.as_str(), e.directory), ("/work/two", true));
    }

    /// F518043: a node stopped after it set an unreadable ledger aside and before it wrote the new one gives no agent id twice.
    #[test]
    fn a_stop_after_an_unreadable_ledger_was_set_aside_gives_no_id_twice() {
        let d = std::env::temp_dir().join(format!("agora-f518043-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(LEDGER_DIR)).unwrap();
        let file = d.join(LEDGER_DIR).join(LEDGER_FILE);
        std::fs::write(&file, "not a ledger").unwrap();
        agora_platform::set_aside(&file, "unreadable-1700000000000").unwrap();
        let now = 1_700_000_005_000;
        assert_eq!(Ledger::open(&d, now).unwrap().next_id(), now / 1000);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_unreadable_ledger_is_set_aside_not_deleted() {
        let dir = temp("unreadable");
        std::fs::create_dir_all(dir.join(LEDGER_DIR)).unwrap();
        std::fs::write(dir.join(LEDGER_DIR).join(LEDGER_FILE), b"{not json").unwrap();
        let l = Ledger::open(&dir, 1_800_000_000_000).unwrap();
        assert!(l.interrupted().is_empty());
        // t-14134: it knows nobody, so nothing of an agent it does not list may go; nor at any later start while that file lies there.
        assert!(!l.knows_all());
        drop(l);
        let l = Ledger::open(&dir, 1_800_000_000_000).unwrap();
        assert!(!l.knows_all());
        // Ids continue from a floor no earlier run can have reached, not from 1.
        assert_eq!(l.next_id(), 1_800_000_000);
        assert!(dir
            .join(LEDGER_DIR)
            .join(format!("{LEDGER_FILE}.unreadable-1800000000000"))
            .exists());
        // One that cannot be read just now (here: a folder where the file should be) is an error, never set aside.
        let dir = temp("unreadable-now");
        std::fs::create_dir_all(dir.join(LEDGER_DIR).join(LEDGER_FILE)).unwrap();
        assert!(Ledger::open(&dir, 1_800_000_000_000).is_err());
        assert!(dir.join(LEDGER_DIR).join(LEDGER_FILE).is_dir());
        assert!(!dir
            .join(LEDGER_DIR)
            .join(format!("{LEDGER_FILE}.unreadable-1800000000000"))
            .exists());
    }

    /// ADR-0079 Amendment A: a node with two agents of known processes, one of them asked to stop, whose files a test then harms.
    fn with_two_agents(dir: &Path) -> Ledger {
        let me = agora_platform::process_identity(std::process::id()).unwrap();
        let l = Ledger::open(dir, 1).unwrap();
        for id in ["agent-1", "agent-2"] {
            l.observe(&started(id, "/wt/a", ""), 2);
            l.set_process(id, Some(me.clone()), 3, 4);
            l.set_holder(id, Some((4242, 99)), 5);
        }
        l.ask_stop(&["agent-2"], 6);
        l
    }

    fn sessions(dir: &Path, name: &str) -> PathBuf {
        dir.join(LEDGER_DIR).join(name)
    }

    #[test]
    fn a_lost_ledger_is_read_from_its_second_copy() {
        let now = 1_800_000_000_000;
        for damaged in [true, false] {
            let dir = temp(if damaged {
                "copy-damaged"
            } else {
                "copy-missing"
            });
            drop(with_two_agents(&dir));
            let file = sessions(&dir, LEDGER_FILE);
            if damaged {
                std::fs::write(&file, b"{not json").unwrap();
            } else {
                std::fs::remove_file(&file).unwrap();
            }
            let l = Ledger::open(&dir, now).unwrap();
            let one = l.get("agent-1").unwrap();
            assert!(one.interrupted() && one.from_copy && !one.stop_asked);
            assert_eq!((one.holder_pid, one.pid), (4242, std::process::id()));
            let two = l.get("agent-2").unwrap();
            assert!(two.stop_asked, "a stop asked for right before counts");
            assert_eq!(l.next_id(), now / 1000);
            assert!(!l.knows_all(), "it may miss an agent");
            drop(l);
            // A node that ended before it took anyone up: the next one still knows where the entries come from, and that some may miss.
            let l = Ledger::open(&dir, now).unwrap();
            assert!(l.get("agent-1").unwrap().from_copy && !l.knows_all());
            // Seen running, or started again: an entry like any other.
            assert!(l.reclaim("agent-1", (4242, 99), now));
            assert!(!l.get("agent-1").unwrap().from_copy);
            l.observe(&started("agent-2", "/wt/a", ""), now);
            assert!(!l.get("agent-2").unwrap().from_copy);
        }
    }

    /// t-19518: an agent a lost ledger forgot may run on only until the machine starts again: the boot of the loss is kept with it.
    #[test]
    fn a_lost_ledger_may_have_forgotten_an_agent_only_within_the_boot_of_the_loss() {
        let now = 1_800_000_000_000;
        let forgot = |l: &Ledger| (l.knows_all(), l.may_have_forgotten("agent-7"));
        for copy in [true, false] {
            let dir = temp(&format!("lost-boot-{copy}"));
            drop(with_two_agents(&dir));
            assert_eq!(forgot(&Ledger::open(&dir, now).unwrap()), (true, false));
            let file = sessions(&dir, LEDGER_FILE);
            std::fs::write(&file, b"{not json").unwrap();
            if !copy {
                std::fs::remove_file(sessions(&dir, LEDGER_COPY_FILE)).unwrap();
            }
            let l = Ledger::open(&dir, now).unwrap();
            assert_eq!(forgot(&l), (false, true));
            assert_eq!(l.may_have_forgotten("agent-1"), !copy, "one it lists");
            assert!(!l.may_have_forgotten("notes"), "no agent's name");
            drop(l);
            assert_eq!(forgot(&Ledger::open(&dir, now).unwrap()), (false, true));
            let set = |boot: Option<&str>| {
                let mut v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
                match boot {
                    Some(b) => v["lost_boot"] = b.into(),
                    None => drop(v.as_object_mut().unwrap().remove("lost_boot")),
                }
                std::fs::write(&file, v.to_string()).unwrap();
            };
            // An older Agora's, which did not note it, or a note that does not read: from this boot on.
            for bad in [None, Some("another boot"), Some("other:1")] {
                set(bad);
                assert_eq!(forgot(&Ledger::open(&dir, now).unwrap()), (false, true));
                let v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
                assert_eq!(
                    field(&v, "lost_boot"),
                    agora_platform::boot_id().unwrap_or_default()
                );
            }
            // The machine started again since: none of its agents can run, now or at any later start.
            let Some(earlier) = earlier_boot() else {
                continue;
            };
            set(Some(&earlier));
            for _ in 0..2 {
                assert_eq!(forgot(&Ledger::open(&dir, now).unwrap()), (false, false));
            }
            // Another loss counts anew.
            std::fs::write(&file, b"{not json").unwrap();
            assert_eq!(forgot(&Ledger::open(&dir, now + 1).unwrap()), (false, true));
        }
        // No ledger and no sign of one: a new home, which forgot nobody.
        let dir = temp("lost-boot-new");
        assert_eq!(forgot(&Ledger::open(&dir, now).unwrap()), (false, false));
        assert_eq!(forgot(&Ledger::open(&dir, now).unwrap()), (true, false));
        // But not where a keeper runs: that ledger was lost, at later starts too, and no number is given twice.
        let dir = temp("lost-boot-keeper");
        let l = Ledger::open(&dir, now).unwrap();
        l.keeper_runs_here(now);
        assert_eq!((forgot(&l), l.next_id()), ((false, true), now / 1000));
        drop(l);
        assert_eq!(forgot(&Ledger::open(&dir, now).unwrap()), (false, true));
        // A whole ledger stays one.
        let dir = temp("lost-boot-whole");
        drop(with_two_agents(&dir));
        let l = Ledger::open(&dir, now).unwrap();
        l.keeper_runs_here(now);
        assert_eq!((forgot(&l), l.next_id()), ((true, false), 3));
    }

    #[test]
    fn a_ledger_that_reads_counts_and_its_copy_does_not() {
        let dir = temp("copy-unused");
        let l = with_two_agents(&dir);
        l.forget("agent-2");
        l.flush().unwrap();
        drop(l);
        std::fs::write(sessions(&dir, LEDGER_COPY_FILE), b"{not json").unwrap();
        let l = Ledger::open(&dir, 20).unwrap();
        assert!(l.knows_all() && !l.get("agent-1").unwrap().from_copy);
        // The start wrote it anew. A forgotten agent does not come back from it.
        drop(l);
        std::fs::remove_file(sessions(&dir, LEDGER_FILE)).unwrap();
        let l = Ledger::open(&dir, 30).unwrap();
        assert!(l.get("agent-1").unwrap().from_copy);
        assert!(l.get("agent-2").is_none());
    }

    #[test]
    fn a_copy_that_does_not_read_either_is_set_aside_and_a_missing_one_changes_nothing() {
        let now = 1_800_000_000_000;
        let dir = temp("copy-both");
        drop(with_two_agents(&dir));
        std::fs::write(sessions(&dir, LEDGER_FILE), b"{not json").unwrap();
        // A newer Agora's, which this one does not know.
        std::fs::write(
            sessions(&dir, LEDGER_COPY_FILE),
            br#"{"entries":[],"next_id":9,"version":2}"#,
        )
        .unwrap();
        let l = Ledger::open(&dir, now).unwrap();
        assert!(l.entries().is_empty() && !l.knows_all());
        assert_eq!(l.next_id(), now / 1000);
        for f in [LEDGER_FILE, LEDGER_COPY_FILE] {
            assert!(sessions(&dir, &format!("{f}.unreadable-{now}")).exists());
        }
        // A home without either file is a new one, whose ids start at 1.
        assert_eq!(Ledger::open(&temp("copy-none"), now).unwrap().next_id(), 1);
    }

    /// t-15661: what lets a spawn record's row go is a second copy that was WRITTEN and names that very process; a copy the disk
    /// refused proves nothing, nor does one that names an older process of the agent.
    #[test]
    fn only_a_written_copy_names_a_process() {
        let dir = temp("copy-names");
        let me = agora_platform::process_identity(std::process::id()).unwrap();
        let l = with_two_agents(&dir);
        l.flush().unwrap();
        assert!(l.copy_names("agent-1", &me));
        // The copy cannot be written now (a folder in its place), and agent-1 runs as another process.
        std::fs::remove_file(sessions(&dir, LEDGER_COPY_FILE)).unwrap();
        std::fs::create_dir(sessions(&dir, LEDGER_COPY_FILE)).unwrap();
        let mut next = me.clone();
        next.started += 1;
        assert!(l.set_process("agent-1", Some(next.clone()), 7, 8));
        let _ = l.flush();
        assert!(
            !l.copy_names("agent-1", &next),
            "in memory only, not in a written copy"
        );
        assert!(
            l.copy_names("agent-1", &me),
            "the copy on disk still names the older one"
        );
        // Once the copy is written again, it names the new process and no longer the old one.
        std::fs::remove_dir(sessions(&dir, LEDGER_COPY_FILE)).unwrap();
        l.flush().unwrap();
        assert!(l.copy_names("agent-1", &next));
        assert!(!l.copy_names("agent-1", &me));
        assert!(!l.copy_names("agent-3", &next));
    }

    #[test]
    fn a_copy_that_cannot_be_read_now_is_an_error_that_names_it() {
        let dir = temp("copy-held");
        drop(with_two_agents(&dir));
        std::fs::remove_file(sessions(&dir, LEDGER_FILE)).unwrap();
        // A folder in its place: there, and not to be read.
        std::fs::remove_file(sessions(&dir, LEDGER_COPY_FILE)).unwrap();
        std::fs::create_dir(sessions(&dir, LEDGER_COPY_FILE)).unwrap();
        let e = Ledger::open(&dir, 9)
            .err()
            .expect("the node does not start");
        assert!(e.to_string().contains(LEDGER_COPY_FILE), "{e}");
    }

    #[test]
    fn the_copy_follows_who_runs_at_once_and_the_rest_at_a_clean_stop() {
        let dir = temp("copy-when");
        let l = with_two_agents(&dir);
        let copy = || {
            let v = read_ledger(&sessions(&dir, LEDGER_COPY_FILE))
                .unwrap()
                .unwrap();
            let mut st = State::default();
            take_in(&mut st, &v);
            st.entries
        };
        assert_eq!(copy()["agent-1"].holder_pid, 4242);
        assert!(copy()["agent-2"].stop_asked);
        // A report of the session is written to the ledger alone; the copy is younger than five minutes.
        l.observe(
            &Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: "agent-1".into(),
                session_id: "s-1".into(),
            }),
            7,
        );
        assert_eq!(read_entries(&dir).unwrap()[0].session_id, "s-1");
        assert_eq!(copy()["agent-1"].session_id, "");
        l.tick(8);
        assert_eq!(copy()["agent-1"].session_id, "", "not yet");
        // The node stops cleanly: nothing new for the ledger, and the copy is brought up to date.
        l.flush_all().unwrap();
        assert_eq!(copy()["agent-1"].session_id, "s-1");
        l.forget("agent-1");
        l.flush().unwrap();
        assert!(!copy().contains_key("agent-1"));
    }

    /// Lets the waiting state's time pass, ticks, and waits for its writer.
    fn state_write_due(l: &Ledger, now_ms: u64) {
        l.st().state_waits = std::time::Instant::now().checked_sub(STATE_WRITE_AFTER);
        assert!(l.st().state_waits.is_some());
        l.tick(now_ms);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while l.st().state_writer {
            assert!(std::time::Instant::now() < end, "the writer did not end");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// F518981: a disk that refuses the state is asked again as after any write it refused: once a [`RETRY_WRITE_MS`], not at every tick.
    #[test]
    fn a_last_state_the_disk_refused_is_tried_again_and_not_at_every_tick() {
        let dir = temp("last-state-refused");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 2);
        let path = sessions(&dir, LEDGER_FILE);
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        l.observe(&state_event("agent-1", v1::AgentState::Working), 3);
        // Not a time that would make the first tick a retry of its own.
        state_write_due(&l, crate::grants::now_ms());
        let failed = l.st().unsaved_ms.expect("the write failed");
        assert!(l.st().dirty);
        std::fs::remove_dir(&path).unwrap();
        for _ in 0..20 {
            l.tick(failed + RETRY_WRITE_MS - 1);
            assert!(!l.st().state_writer, "no writer of its own either");
        }
        assert!(!path.exists(), "nothing was written before the time");
        l.tick(failed + RETRY_WRITE_MS);
        assert_eq!(read_entries(&dir).unwrap()[0].last_state, "working");
        assert!(l.st().unsaved_ms.is_none());
    }

    /// F518981: a state change alone never reached the disk, so a node that was killed left the state of whatever wrote the ledger last:
    /// an agent that had finished was taken up as working (and told to carry on), one that had begun was not told to.
    #[test]
    fn the_last_state_reaches_the_disk_by_itself_and_changes_share_a_write() {
        let dir = temp("last-state");
        let l = Ledger::open(&dir, 1).unwrap();
        let on_disk = || read_entries(&dir).unwrap()[0].last_state.clone();
        l.observe(&started("agent-1", "/wt/a", ""), 2);
        l.observe(&state_event("agent-1", v1::AgentState::Working), 3);
        l.tick(4);
        assert_eq!(
            on_disk(),
            "",
            "a change waits for others to share its write"
        );
        let first = l.st().state_waits.expect("the change waits");
        l.observe(&state_event("agent-1", v1::AgentState::Idle), 5);
        assert_eq!(
            l.st().state_waits,
            Some(first),
            "a later change does not put the write off"
        );
        state_write_due(&l, 6);
        assert_eq!(on_disk(), "idle");
        assert!(l.st().state_waits.is_none(), "written: nothing waits");
        // The same state said again changes nothing, so an idle machine writes nothing.
        l.observe(&state_event("agent-1", v1::AgentState::Idle), 7);
        assert!(l.st().state_waits.is_none());
        // Any other write takes a waiting state along.
        l.observe(&state_event("agent-1", v1::AgentState::Blocked), 8);
        l.observe(&started("agent-2", "/wt/b", ""), 9);
        assert!(l.st().state_waits.is_none());
        assert!(read_entries(&dir)
            .unwrap()
            .iter()
            .any(|e| e.last_state == "blocked"));
    }

    #[test]
    fn a_copy_that_cannot_be_written_stops_nothing_and_is_tried_again() {
        let dir = temp("copy-refused");
        drop(Ledger::open(&dir, 1).unwrap());
        std::fs::remove_file(sessions(&dir, LEDGER_COPY_FILE)).unwrap();
        std::fs::create_dir_all(sessions(&dir, LEDGER_COPY_FILE).join("in-the-way")).unwrap();
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 2);
        assert_eq!(read_entries(&dir).unwrap().len(), 1);
        assert!(l.flush().is_ok());
        std::fs::remove_dir_all(sessions(&dir, LEDGER_COPY_FILE)).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(RETRY_WRITE_MS + 50));
        l.tick(3);
        assert!(sessions(&dir, LEDGER_COPY_FILE).is_file());
    }

    #[test]
    fn no_prompt_or_terminal_text_reaches_the_ledger() {
        let dir = temp("contents");
        let l = Ledger::open(&dir, 1).unwrap();
        l.observe(&started("agent-1", "/wt/a", ""), 1);
        // Events that carry text other people or agents wrote are not kept.
        l.observe(
            &Body::MessagePosted(v1::MessagePosted {
                message_id: "m".into(),
                from_agent_id: "agent-1".into(),
                to: "x".into(),
                body: "secret prompt".into(),
            }),
            2,
        );
        l.observe(
            &Body::ApprovalRequested(v1::ApprovalRequested {
                approval_id: "a".into(),
                agent_id: "agent-1".into(),
                action: "run_command".into(),
                detail: "echo TOKEN".into(),
                expires_at_ms: 9,
                ..Default::default()
            }),
            3,
        );
        l.flush().unwrap();
        let text = std::fs::read_to_string(dir.join(LEDGER_DIR).join(LEDGER_FILE)).unwrap();
        assert!(!text.contains("secret prompt") && !text.contains("TOKEN"));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod carry_on_tests {
    use super::*;

    fn state(l: &Ledger, id: &str, s: v1::AgentState, now: u64) {
        l.observe(
            &Body::AgentStateChanged(v1::AgentStateChanged {
                agent_id: id.into(),
                state: s as i32,
                reported: false,
            }),
            now,
        );
    }

    fn agent(l: &Ledger, id: &str, now: u64) {
        agent_run(l, id, Vec::new(), false, now);
    }

    /// t-9709: a start of `id` in the run `run` (`same_process`: a take-up's or a re-statement's).
    fn agent_run(l: &Ledger, id: &str, run: Vec<u8>, same_process: bool, now: u64) {
        l.observe(
            &Body::AgentStarted(v1::AgentStarted {
                first_run_id: Vec::new(),
                start_grant_id: String::new(),
                parent_run_id: Vec::new(),
                account_id: String::new(),
                confinement: String::new(),
                confinement_on_restart: String::new(),
                resume_permission_reason: None,
                shared_items: Vec::new(),
                launch_settings: Vec::new(),
                run_id: run,
                agent_id: id.into(),
                project_id: "p".into(),
                node_id: "n".into(),
                worktree_id: "w".into(),
                kind: "claude-code".into(),
                level: 1,
                parent_agent_id: String::new(),
                same_process,
                launch_options: Vec::new(),
                skips_permissions: false,
                grant_id: String::new(),
                parent_node_id: String::new(),
                parent_node_agent_id: String::new(),
                // The schema step of 2026-12-25: not said before its own build step.
                kept: 0,
            }),
            now,
        );
    }

    /// ADR-0093: what is written is what reads back: a session id or capability list beyond the bounds is not written (never half).
    #[test]
    fn an_adapter_state_beyond_the_bounds_is_not_written_and_one_within_them_is() {
        let l = Ledger::in_memory();
        agent_run(&l, "a1", vec![7; 16], false, 1_000);
        let caps = vec!["chat".to_string(), "approvals".to_string()];
        assert!(l.set_adapter_state("a1", [7; 16], "s-1", &caps, 1_100));
        let e = l.get("a1").unwrap();
        assert_eq!(
            (e.adapter_session.as_str(), e.adapter_capabilities.clone()),
            ("s-1", caps.clone())
        );
        let long = "s".repeat(ADAPTER_SESSION_MAX + 1);
        assert!(l.set_adapter_state("a1", [7; 16], &long, &caps, 1_200));
        let e = l.get("a1").unwrap();
        assert!(e.adapter_session.is_empty() && e.adapter_capabilities.is_empty());
        let many: Vec<String> = (0..=ADAPTER_CAPS_MAX).map(|i| i.to_string()).collect();
        assert!(l.set_adapter_state("a1", [7; 16], "s-1", &many, 1_300));
        assert!(l.get("a1").unwrap().adapter_session.is_empty());
        // And what is written survives the file.
        let e = Entry::from_json(&e.to_json()).unwrap();
        assert_eq!(e.adapter_session, "");
    }

    fn held_record<'a>(run: u8, session: &'a str, caps: &'a [String]) -> HeldAdapterRecord<'a> {
        HeldAdapterRecord {
            run: [run; 16],
            holder: (4242, 99),
            process: agora_platform::ProcessIdentity {
                pid: 777,
                group: 777,
                started: 12_345,
                boot: "boot-1".into(),
                name: "fake".into(),
            },
            since_ms: 0,
            session,
            capabilities: caps,
            launched_level: Some("worktree"),
            next_level: "worktree",
            held: Some((false, None)),
        }
    }

    /// t-13472: an agent keeps its holder from being cleared only while this node has not taken it up and its very process runs in that
    /// very holder. One whose process ended, or whose number another process has now, keeps nothing.
    #[test]
    fn only_a_living_agent_not_taken_up_is_left_in_its_holder() {
        let me = agora_platform::process_identity(std::process::id()).unwrap();
        let left = Entry {
            interrupted_at_ms: 1,
            holder_pid: 4242,
            holder_started: 99,
            pid: me.pid,
            process_group: me.group,
            process_started: me.started,
            process_boot: me.boot.clone(),
            process_name: me.name.clone(),
            ..Entry::default()
        };
        let holder = (4242, 99);
        assert!(left.left_in(holder, me.pid));
        assert!(!left.left_in((4242, 100), me.pid), "another holder");
        assert!(!left.left_in(holder, me.pid + 1), "another process");
        for change in [
            |e: &mut Entry| e.process_started += 1,
            |e: &mut Entry| e.interrupted_at_ms = 0,
            |e: &mut Entry| e.ended = true,
        ] {
            let mut e = left.clone();
            change(&mut e);
            assert!(!e.left_in(holder, me.pid), "{e:?}");
        }
    }

    /// t-18809: the start's sweeps spare an agent only while it runs on in a living keeper and nobody asked for its stop.
    #[test]
    fn only_an_agent_that_runs_on_in_its_keeper_waits_for_the_next_start() {
        let me = agora_platform::process_identity(std::process::id()).unwrap();
        let left = Entry {
            agent_id: "agent-1".into(),
            interrupted_at_ms: 1,
            // Any living process stands for the keeper here.
            holder_pid: me.pid,
            holder_started: me.started,
            pid: me.pid,
            process_group: me.group,
            process_started: me.started,
            process_boot: me.boot.clone(),
            process_name: me.name.clone(),
            ..Entry::default()
        };
        assert!(left.waits_for_next_start());
        for change in [
            |e: &mut Entry| e.process_started += 1,
            |e: &mut Entry| e.holder_started += 1,
            |e: &mut Entry| (e.holder_pid, e.holder_started) = (0, 0),
            |e: &mut Entry| e.interrupted_at_ms = 0,
            |e: &mut Entry| e.stop_asked = true,
            |e: &mut Entry| e.ended = true,
        ] {
            let mut e = left.clone();
            change(&mut e);
            assert!(!e.waits_for_next_start(), "{e:?}");
        }
        let l = Ledger::in_memory();
        l.st().entries.insert("agent-1".into(), left);
        l.st().entries.insert("agent-2".into(), Entry::default());
        assert_eq!(Vec::from_iter(l.left_running()), ["agent-1"]);
    }

    /// t-13632: what the supervision loop saw of the run before is not written over a newer run's record; the run's own is, and so is one
    /// whose run is not known.
    #[test]
    fn a_look_at_an_earlier_run_writes_none_of_its_values() {
        let l = Ledger::in_memory();
        agent_run(&l, "a1", vec![2; 16], false, 1_000);
        l.st().entries.get_mut("a1").unwrap().session_id = "s-1".into();
        let write = |run: Option<[u8; 16]>, at: u64| {
            assert!(l.set_account_in("a1", run, "acct-0123456789abcdef", at));
            assert!(l.set_picked_in("a1", run, true, at));
            assert!(l.set_fork_in("a1", run, "s-1", "s-0", at));
            assert!(l.set_moved_in("a1", run, Some(("s-2", "s-1")), at));
        };
        let seen = || {
            let e = l.get("a1").unwrap();
            (e.account, e.picked, e.fork_session, e.moved_session)
        };
        let before = seen();
        write(Some([1; 16]), 1_100);
        assert_eq!(seen(), before, "the earlier run's");
        write(Some([2; 16]), 1_200);
        let own = (
            Some("acct-0123456789abcdef".to_string()),
            true,
            "s-1".to_string(),
            "s-2".to_string(),
        );
        assert_eq!(seen(), own);
        assert!(l.set_moved_in("a1", Some([1; 16]), None, 1_300));
        assert_eq!(seen(), own, "nor cleared by it");
        assert!(l.set_picked_in("a1", None, false, 1_400));
        assert!(!l.get("a1").unwrap().picked);
        // An entry with no run, as a node from before wrote it: written as before.
        l.st().entries.get_mut("a1").unwrap().run = None;
        assert!(l.set_picked_in("a1", Some([1; 16]), true, 1_500));
        assert!(l.get("a1").unwrap().picked);
    }

    /// t-9709: a held adapter's start is recorded in one write, holder, process, session bound to its run and how the holder confined
    /// it, and only for the entry's own run; it survives the file, and an older reader still reads the entry.
    #[test]
    fn a_held_adapter_is_recorded_whole_for_its_own_run_only() {
        let l = Ledger::in_memory();
        agent_run(&l, "a1", vec![1; 16], false, 1_000);
        let caps = vec!["chat".to_string()];
        assert!(!l.record_held_adapter("a1", &held_record(2, "s-2", &caps), 1_050));
        assert_eq!(
            l.get("a1").unwrap().holder_pid,
            0,
            "another run's record was written"
        );
        assert!(l.record_held_adapter("a1", &held_record(1, "s-1", &caps), 1_100));
        let e = l.get("a1").unwrap();
        assert_eq!((e.holder_pid, e.holder_started), (4242, 99));
        assert_eq!(
            (e.pid, e.process_started, e.process_boot.as_str()),
            (777, 12_345, "boot-1")
        );
        assert_eq!(
            (e.adapter_session.as_str(), e.adapter_capabilities.clone()),
            ("s-1", caps.clone())
        );
        assert_eq!(e.adapter_run, AdapterRun::Bound([1; 16]));
        assert_eq!(e.confinement.as_deref(), Some("worktree"));
        assert_eq!(e.confined_by, agora_platform::CONFINED_BY);
        let back = Entry::from_json(&e.to_json()).unwrap();
        assert_eq!(back.adapter_run, AdapterRun::Bound([1; 16]));
        let mut old = e.to_json();
        old.as_object_mut().unwrap().remove("adapter_run");
        let old = Entry::from_json(&old).unwrap();
        assert_eq!(
            (old.adapter_run, old.adapter_session.as_str()),
            (AdapterRun::Absent, "s-1")
        );
        // A key that does not read stays one that does not read.
        let mut bad = e.to_json();
        bad.as_object_mut()
            .unwrap()
            .insert("adapter_run".into(), json!("not-a-run"));
        let bad = Entry::from_json(&bad).unwrap();
        assert_eq!(bad.adapter_run, AdapterRun::Malformed);
        assert_eq!(
            Entry::from_json(&bad.to_json()).unwrap().adapter_run,
            AdapterRun::Malformed
        );
    }

    /// t-9709: a new run drops the earlier run's adapter state (also one an older node wrote with no binding), and a write read for the
    /// earlier run that comes late changes nothing; a re-statement of the same process keeps it.
    #[test]
    fn a_new_run_drops_the_earlier_runs_adapter_state_and_a_late_write_for_it_changes_nothing() {
        let l = Ledger::in_memory();
        agent_run(&l, "a1", vec![1; 16], false, 1_000);
        let caps = vec!["chat".to_string()];
        assert!(l.set_adapter_state("a1", [1; 16], "s-1", &caps, 1_100));
        // As a node from before left it: no binding.
        l.st().entries.get_mut("a1").unwrap().adapter_run = AdapterRun::Absent;
        agent_run(&l, "a1", vec![2; 16], false, 1_200);
        let e = l.get("a1").unwrap();
        assert!(
            e.adapter_session.is_empty() && e.adapter_capabilities.is_empty(),
            "{e:?}"
        );
        assert_eq!(e.adapter_run, AdapterRun::Absent);
        // A tick or a record of the earlier run, late.
        assert!(l.set_adapter_state("a1", [1; 16], "s-1", &caps, 1_300));
        assert!(l.set_holder_in("a1", Some([1; 16]), Some((5, 5)), 1_300));
        assert!(l.set_held_confinement_in("a1", Some([1; 16]), Some((false, None)), None, 1_300));
        assert!(!l.record_held_adapter("a1", &held_record(1, "s-1", &caps), 1_300));
        let e = l.get("a1").unwrap();
        assert!(e.adapter_session.is_empty());
        assert_eq!((e.holder_pid, e.confined_by.as_str()), (0, ""));
        // The new run's own, then a re-statement of the same process (a take-up), which keeps it.
        assert!(l.set_adapter_state("a1", [2; 16], "s-2", &caps, 1_400));
        agent_run(&l, "a1", vec![2; 16], true, 1_500);
        let e = l.get("a1").unwrap();
        assert_eq!(
            (e.adapter_session.as_str(), e.adapter_run),
            ("s-2", AdapterRun::Bound([2; 16]))
        );
        // A start that names the entry's own run keeps it too; one with no run, or one that does not read, is another run (agent-246).
        agent_run(&l, "a1", vec![2; 16], false, 1_600);
        assert_eq!(l.get("a1").unwrap().adapter_session, "s-2");
        for (n, run) in [Vec::new(), vec![2; 15]].into_iter().enumerate() {
            agent_run(&l, "a1", vec![2; 16], false, 1_700);
            assert!(l.set_adapter_state("a1", [2; 16], "s-2", &caps, 1_700));
            assert_eq!(l.get("a1").unwrap().adapter_session, "s-2");
            agent_run(&l, "a1", run, false, 1_800 + n as u64);
            let e = l.get("a1").unwrap();
            assert!(
                e.adapter_session.is_empty(),
                "kept for a start with run {n}: {e:?}"
            );
            assert_eq!(e.adapter_run, AdapterRun::Absent);
        }
    }

    /// ADR-0060 Amendment A: the "carry on" message is for an agent that was working, once for each interruption.
    #[test]
    fn only_a_working_agent_wants_the_message_and_only_once_for_each_interruption() {
        let dir = std::env::temp_dir().join(format!("agora-carry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let l = Ledger::open(&dir, 1_000).unwrap();
        for (id, s) in [
            ("w", v1::AgentState::Working),
            ("b", v1::AgentState::Blocked),
            ("i", v1::AgentState::Idle),
            ("u", v1::AgentState::Unspecified),
        ] {
            agent(&l, id, 1_100);
            state(&l, id, s, 1_200);
        }
        drop(l);
        // The node stops and starts again: every one of them is found interrupted at 5_000.
        let l = Ledger::open(&dir, 5_000).unwrap();
        assert!(l.wants_continue("w"));
        for id in ["b", "i", "u", "nobody"] {
            assert!(!l.wants_continue(id), "{id}");
        }
        // Said once: not again for this interruption; the field survives a restart of the node.
        l.mark_continue_sent("w", 5_100);
        assert!(!l.wants_continue("w"));
        drop(l);
        let l = Ledger::open(&dir, 5_200).unwrap();
        assert_eq!(l.get("w").unwrap().continue_sent_ms, 5_100);
        assert!(!l.wants_continue("w"));
        // It was brought back (a start is seen again), works again, and is interrupted by a later stop: a new interruption.
        agent(&l, "w", 5_250);
        assert!(!l.get("w").unwrap().interrupted());
        state(&l, "w", v1::AgentState::Working, 5_300);
        drop(l);
        let l = Ledger::open(&dir, 9_000).unwrap();
        assert!(l.wants_continue("w"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
