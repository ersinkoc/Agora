//! Agent supervision: start, stop, resume, and restart agents on this node.
//!
//! The supervisor owns the runtime of every agent (worktree, terminal actor, detector, restart state) and
//! produces plain [`SupervisorEvent`]s. It never talks to a hub and never waits for one: agents keep running
//! when the hub is unreachable and the caller buffers the events (AGENTS.md, nodes are autonomous). Time is
//! passed in, so restart and detection timing is testable without sleeping.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::approvals::{SkipAsk, SkipKind};
use agora_adapters::host::{
    Adapter, AdapterCommand, AdapterConfig, AdapterEvent, Caller, ConfigOption, HostError,
    McpServer, OptionKind, ReportedCut, SessionOption, SessionOptions, CHAT_CUTS,
};
use agora_adapters::perm::{self, Category};
use agora_adapters::{Detector, Manifest, Pacer};
use agora_core::{Agent, AgentId, AgentState, IntegrationLevel, NodeId, StateSource, WorktreeId};
use agora_platform::{spawn, ExitStatus, PtyConfig};
use agora_protocol::{Error, ErrorCode};
use agora_vt::Size;

use crate::folder_place::{Place, Places};
use crate::git::{self, GitError};
use crate::holder::{HolderHub, HolderSession};
use crate::holder_link::{Held, HeldPipe, LinkError, Refusal as HolderRefusal};
use crate::launch_options::{LaunchChoice, Refusal, Requested, SkipPermissions};
use crate::terminal::{TerminalHandle, TerminalOptions};

mod adapter;
mod bound_input;
mod config;
mod helpers;
mod host_launch;
mod kept;
use host_launch::{HostLaunch, HostPlan};
pub use host_launch::{AGENT_BIN_ENV, HOST_ENV, HOST_PROTOCOL_ENV};
mod launch;
pub(crate) mod left_prompt;
mod lifecycle;
mod moved;
pub use lifecycle::Ending;
pub use moved::MovedFact;
mod report;
pub(crate) use config::{hook_journal, hooks_file_agent, remove_hooks_files};
pub use config::{CheckConfinement, HeldAgents};
pub(crate) use kept::kept_start_on;
pub use report::MeshRoot;
mod restart;
pub(crate) use restart::Restarts;
use restart::{Looked, RestartWhat, RestartedTerminal};
mod resume;
mod sign_in;
mod spawn_plan;
pub use sign_in::{is_sign_in_terminal_id, sign_in_terminal_id, SignInRun};
pub(crate) use spawn_plan::SpawnPlan;
use spawn_plan::{AdapterPlan, AdapterPlanned};
mod start;
pub(crate) use start::{start_checkout, DirectoryStep};

pub(crate) use bound_input::{BoundAdapter, BoundAdapterError, BoundTerminalState};
pub(crate) use helpers::held_run_of;
pub(crate) use helpers::inherited_session_markers;
pub(crate) use helpers::log_call_failure;
use helpers::*;
pub use helpers::{
    await_first_reports, AskTerms, FirstReport, HookMailFacts, HookReport, StandFacts, ASK_RATE,
    ASK_WINDOW, FIRST_REPORT_WAIT, HOOK_CALL_ENV, HOOK_TOOL_ENV, MAX_QUOTA_REPORTS,
    OPEN_URL_SOCKET_ENV, OPEN_URL_TOKEN_ENV, QUOTA_REPORT_RATE, REPORT_RATE, REPORT_SOCKET_ENV,
    REPORT_TOKEN_ENV,
};
pub(crate) use launch::launch_temp;
use launch::*;
#[cfg(test)]
pub(crate) use tests::fake_agent_bin;

/// Restart policy for agents that die on their own (crash, non-zero exit, signal). A user stop is never
/// restarted, and a clean exit (code 0) is a finished agent, not a crash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestartPolicy {
    pub max_restarts: u32,
    pub base_delay: Duration,
    pub max_delay: Duration,
}

impl Default for RestartPolicy {
    fn default() -> Self {
        Self {
            max_restarts: 5,
            base_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(60),
        }
    }
}

impl RestartPolicy {
    /// Delay before restart number `attempt` (0-based): exponential from `base_delay`, capped.
    pub fn delay(&self, attempt: u32) -> Duration {
        self.base_delay
            .saturating_mul(1u32.checked_shl(attempt.min(30)).unwrap_or(u32::MAX))
            .min(self.max_delay)
    }
}

/// Limits a node enforces on itself (docs/design/resource-limits.md). `None` means no limit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NodeLimits {
    /// Agents running (or waiting for a restart) at once.
    pub max_agents: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct SupervisorConfig {
    pub node: NodeId,
    pub restart: RestartPolicy,
    pub terminal: TerminalOptions,
    pub limits: NodeLimits,
}

/// What the supervisor tells the node about an agent that is about to launch, so the node can give it a mesh
/// endpoint first.
#[derive(Debug, Clone)]
pub struct Launching {
    pub id: AgentId,
    pub kind: String,
    pub project: String,
    pub node: String,
    pub worktree: PathBuf,
    /// The confined agent's own identity (ADR-0050 Amendment B on Windows), made before its endpoint: the endpoint must admit exactly
    /// this agent. `None` where agents are not confined that way.
    pub identity: Option<String>,
    /// t-12834: it starts confined; `None` for an agent that already runs (taken up from the holder), which keeps the endpoint path it
    /// was given.
    pub starts_confined: Option<bool>,
}

/// Called before an agent's process starts. Returns the endpoint to inject into its MCP configuration, or `None`
/// to start it without one (the mesh is an addition; an agent never fails to start because of it).
pub type LaunchHook = Box<dyn Fn(&Launching) -> Option<agora_adapters::inject::Endpoint> + Send>;

/// ADR-0122: what of the owner's shared items an agent gets at its launch, and where the node writes them (outside its worktree).
#[derive(Default)]
pub struct SharedGiven {
    /// Step 3b: the MCP servers, and their file (readable by this user only).
    pub servers_file: PathBuf,
    pub servers: Vec<agora_adapters::inject::SharedServer>,
    /// Step 5: the skills already written to their folder (empty when none was).
    pub skills_dir: PathBuf,
    pub skills: Vec<(String, agora_protocol::v1::SkillDef)>,
}

/// ADR-0133 decision 2: where the node keeps an agent's shared servers' file and shared skills' folder `(servers file, skills folder)`,
/// for an agent taken up from the holder, whose launch ids came back with it (`SharedItems::recover`) and are not given anew. Given
/// how the agent's kind takes skills, as Codex's are in its own plugin cache (ADR-0122 Amendment B).
pub type KeptSharedHook = Box<
    dyn Fn(&AgentId, Option<agora_adapters::manifest::SkillsLayout>) -> (PathBuf, PathBuf) + Send,
>;

/// ADR-0122: before an agent's process is started again `(agent, project, kind, how its kind takes skills)`: what it was given and
/// may no longer have is taken out of its shared servers' file and skills, and its skills folder is written again with nothing but
/// the skills still given (M8.4).
pub type RestartSharedHook =
    Box<dyn Fn(&AgentId, &str, &str, Option<agora_adapters::manifest::SkillsLayout>) + Send>;

/// ADR-0122: the shared items an agent gets at its launch `(agent, project, kind, takes servers, how it takes skills)`. ADR-0155 point
/// 11 (t-2983): asked for every launch in the mesh, so `None` (a kind that takes no skills) names the skills in its scope as not given.
pub type SharedHook =
    Box<dyn Fn(&AgentId, &str, &str, bool, Option<SkillsAsk>) -> Option<SharedGiven> + Send>;

/// ADR-0122 step 5: how a launching agent's kind takes skills, and whether its tool's version loads them that way (ADR-0122 Amendment
/// B decision 5: a Codex version whose probe failed gets none, said `skills_not_loaded`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillsAsk {
    pub layout: agora_adapters::manifest::SkillsLayout,
    pub loads: bool,
    /// ADR-0134 (t-6641): for a kind that takes skills in the tool's own folder (Codex's plugin cache), the account folder the run
    /// was launched in (its tool's home); `None` for a run in its ordinary configuration, whose home is the node's.
    pub home: Option<PathBuf>,
}

/// ADR-0122 Amendment B decision 5: whether the program a kind starts (`[process] launch[0]`) loads a plugin through `flag` (its
/// `[skills] flag` for the probe's plugin id), probed once per version (`SharedItems::codex_skills_load`).
pub type SkillsProbe = Box<dyn Fn(&str, &[String]) -> bool + Send>;

/// Undoes the launch hook for an agent whose start then failed (its mesh endpoint would otherwise stay registered).
pub type AbortHook = Box<dyn Fn(&AgentId) + Send>;

/// t-19518: whether an id may be an agent the node's ledger forgot ([`crate::ledger::Ledger::may_have_forgotten`]).
pub(crate) type Forgotten = Arc<dyn Fn(&str) -> bool + Send + Sync>;

type RunHook = Box<dyn Fn(&AgentId, &str, Option<[u8; 16]>) + Send>;

/// t-6465: told of every terminal agent's process as it is spawned (the agent, its pid and a time in ms just before the spawn), before
/// the spawn returns, so a node killed before its supervision tick writes the process to the ledger still left a record of it
/// ([`crate::spawn_record`]). Called without the supervisor's lock.
pub type ProcessHook = Arc<dyn Fn(&AgentId, u32, u64) + Send + Sync>;

/// t-10311: told of a forked resume or restart without the supervisor's lock: just before its spawn, so the node writes the id it chose
/// down before the process exists ([`crate::ledger::Ledger::set_launch_fork`]), and again when that spawn failed, so the ledger only
/// ever names an id a process was started with.
pub type ForkHook = Arc<dyn Fn(&AgentId, ForkLaunch<'_>) + Send + Sync>;

/// t-10311: what a [`ForkHook`] is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForkLaunch<'a> {
    /// About to be spawned under `session`, forked from `from`.
    Starting { session: &'a str, from: &'a str },
    /// The spawn under `session` failed: no process runs under it.
    Failed { session: &'a str },
}

/// t-13860: [`Supervisor::held_terminal_start`].
#[derive(Debug, Clone)]
pub struct HeldTerminalStart {
    pub run: [u8; 16],
    pub process: agora_platform::ProcessIdentity,
    /// A time before its process was spawned (ms, rounded up; 0: none is needed), as the supervision tick writes it (#925).
    pub since_ms: u64,
    pub holder: (u32, u64),
    pub launched_level: Option<&'static str>,
    pub next_level: &'static str,
    pub held: Option<(bool, Option<PathBuf>)>,
    pub kept_job: Option<crate::kept::KeptJobName>,
    /// The project of the start grant it was started under (ADR-0170), empty for any other start.
    pub grant_project: String,
    /// The account it was started with ([`AgentView::account`]).
    pub account: Option<String>,
}

impl HeldTerminalStart {
    pub(crate) fn of(
        view: AgentView,
        run: [u8; 16],
        process: agora_platform::ProcessIdentity,
        since_ms: u64,
        holder: (u32, u64),
    ) -> Self {
        Self {
            run,
            process,
            since_ms,
            holder,
            launched_level: view.confinement,
            next_level: view.confinement_next,
            held: view.held_confined,
            kept_job: view.kept_job,
            grant_project: String::new(),
            account: view.account,
        }
    }
}

/// t-9709: [`Supervisor::held_adapter_snapshot`].
#[derive(Debug, Clone)]
pub struct HeldAdapterSnapshot {
    pub run: [u8; 16],
    pub process: agora_platform::ProcessIdentity,
    pub holder: (u32, u64),
    pub session: String,
    pub capabilities: Vec<String>,
    pub launched_level: Option<&'static str>,
    pub next_level: &'static str,
    pub held: Option<(bool, Option<PathBuf>)>,
}

pub(crate) type RestartPromptHook =
    Box<dyn Fn(&AgentId, &str, &str) -> Result<Option<String>, SupervisorError> + Send>;

/// What injection adds to every (re)launch of one agent.
#[derive(Debug, Clone, Default)]
struct Extras {
    prompt: Option<String>,
    read: Vec<PathBuf>,
    argv: Vec<String>,
    env: Vec<(String, String)>,
    /// The agent's identity under confinement, kept for every relaunch so the process and its mesh endpoint stay matched.
    identity: Option<String>,
    /// The agent's own mesh socket: the only unix socket outside its private temp folder it may reach when offline.
    socket: Option<PathBuf>,
    /// ADR-0059: the arguments of the launch options chosen at start, put right after the launch (or resume) command at every
    /// (re)launch, before the injected ones.
    options: Vec<String>,
    /// ADR-0122 decision 5: the shared MCP servers given as flags (`[mcp] server_flag`), after the injected arguments. Made from the
    /// node's own record of what the agent was given (its servers' file), and made again from it before a restart, after what was
    /// revoked since was taken out of it.
    servers: Vec<String>,
    /// t-606 step B: never started through the holder (a sign-in's terminal ends with this node, and must not outlive it under an id).
    not_held: bool,
    /// ADR-0122 Amendment C: for a kind that takes one MCP file (`[mcp] shared_in_config`), what a relaunch needs to name the one
    /// file or the worktree file (`Supervisor::relaunch_one_file`).
    one_file: Option<OneFile>,
    /// ADR-0118 C: the SessionStart commands the node installed for this launch.
    session_hook_commands: Vec<String>,
    native_claude_hooks: Option<spawn_plan::NativeClaudeHooks>,
    /// ADR-0050 Amendment D (t-10581 S3): the hooks file granted by handle to a confined run (Windows), and the arguments in `argv`
    /// that name it, which a run whose grant is refused starts without.
    hook_settings: Option<agora_platform::HookSettings>,
    hook_args: Vec<String>,
    /// ADR-0200 layer 1: the binding of the permission hook entry the node installed with this launch's hooks file, if the kind has one.
    ask_binding: Option<String>,
    /// t-13884: the files of an agent taken up at a node's start that belong in its folder, written beside the start and before a restart.
    owed: Option<Arc<OwedFiles>>,
}

/// ADR-0122 Amendment C: the two forms of a one-file kind's `[mcp] flag`, which lead `Extras::argv`.
#[derive(Debug, Clone)]
struct OneFile {
    /// The endpoint the agent was launched for, whose mesh server the one file holds.
    endpoint: agora_adapters::inject::Endpoint,
    /// The flag naming the worktree file (as written, under confinement where the node put it).
    worktree_args: Vec<String>,
    /// The one file outside the worktree and the flag naming it, when the agent was given shared servers in it.
    file: Option<(PathBuf, Vec<String>)>,
}

/// What to start.
#[derive(Debug, Clone)]
pub struct StartRequest {
    /// Manifest kind, e.g. `claude-code`.
    pub kind: String,
    /// A git checkout of the project.
    pub checkout: PathBuf,
    /// Directory under which the agent's own worktree is created.
    pub worktree_root: PathBuf,
    /// Short name used for the worktree directory and the `agent/<name>` branch.
    pub name: String,
    pub base: Option<String>,
}

/// ADR-0060: an interrupted agent as the node's session ledger holds it, for [`Supervisor::restore`].
#[derive(Debug, Clone)]
pub struct Restore {
    pub id: AgentId,
    pub kind: String,
    pub project: agora_core::ProjectId,
    pub folder: PathBuf,
    /// A selected folder (ADR-0052) rather than a worktree the node made for it.
    pub directory: bool,
    pub branch: String,
    /// The agent's own session to continue; `None` starts a new one.
    pub session: Option<String>,
    /// ADR-0060 Amendment A: this resume is the node's own, of an agent that was working: it carries the kind's one "carry on" message
    /// when the kind's manifest has one (`[resume] continue_argv`).
    pub carry_on: bool,
    /// Where its injected configuration goes when it may not be written into the folder (a directory agent in the user's own folder).
    pub private_config: Option<PathBuf>,
    /// ADR-0134 decision 5 (M3.10): the account its run started with, as the session ledger keeps it (`Some("")`: its ordinary
    /// configuration); `None` from an older node's entry, which resumes with the kind's account as before.
    pub account: Option<String>,
    /// ADR-0154: it was started on a conversation the person picked: a resume that fails at once is never replaced by a new one.
    pub picked: bool,
    /// ADR-0118 Amendment D: `session` is one the node forked, from this id (the session ledger's [`crate::ledger::Entry::fork_of`]).
    pub fork_of: Option<String>,
    /// t-12337: the conversation `session` moved to in place (the session ledger's [`crate::ledger::Entry::moved_of_held`]).
    pub moved: Option<String>,
}

/// What the node read of a kept run's own process before it takes it up ([`Supervisor::adopt_held`]).
#[derive(Debug, Clone, Default)]
pub struct KeptRun {
    /// t-11636 slice 5b: the agent SID in a kept agent's token (`Supervisor::kept_agent_sid`): what its endpoint is made for.
    pub sid: Option<String>,
    /// ADR-0190 Amendment D: the host protocol version the ledger recorded for this very process.
    pub host: Option<u32>,
}

/// Something that happened to an agent. Plain data, ready to become protocol events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SupervisorEvent {
    Started {
        agent: AgentId,
    },
    /// t-15494: a chat agent answered the turn in which it was given the bytes of these images: their files are of no more use.
    ImagesRead {
        agent: AgentId,
        files: Vec<PathBuf>,
    },
    /// Review of #1103 (B1): the chat items a resumed session replayed before it answered its start (ACP `session/load`), in order.
    /// The node keeps them only for an agent whose transcript is empty (it holds the conversation already otherwise).
    ReplayedChat {
        agent: AgentId,
        /// Each item with the places its adapter reported it cut it (ADR-0111; empty from an adapter without `chat.cuts`).
        items: Vec<(
            agora_adapters::host::ChatItem,
            Vec<agora_adapters::host::ReportedCut>,
        )>,
    },
    /// Native session retained across a resumed/restarted process; copied only on a lifecycle transition.
    SessionReported {
        agent: AgentId,
        session: String,
    },
    StateChanged {
        agent: AgentId,
        state: AgentState,
        /// True when the agent itself said this state ([`Supervisor::report_state`], its ACP bridge, its adapter); false when it was
        /// read from the screen or is the node's own fact about the process (a start, a stop, an end, a crash). `AgentStateChanged.reported`.
        reported: bool,
    },
    Exited {
        agent: AgentId,
        status: ExitStatus,
    },
    Restarting {
        agent: AgentId,
        attempt: u32,
        after: Duration,
    },
    /// Its restarts are used up, but it may never have run (it ended at once in its own scope): the check of the scopes decides. `Started`
    /// (once more, outside a scope) or `GaveUp` follows. In the tick of its exit, as `Restarting`: its files stay until then, and the
    /// ledger does not call it ended.
    MayRestart {
        agent: AgentId,
    },
    /// The node stopped restarting the agent. `exit_code` (#902): how its last process ended, as reported (`AgentExited`), when the
    /// node knows it; `None` when it does not (its status could not be read, or the last restart did not start).
    GaveUp {
        agent: AgentId,
        exit_code: Option<i32>,
    },
    Stopped {
        agent: AgentId,
        /// Its process had ended already (it exited and a restart was pending): the exit was said then, so nothing ends now.
        already_ended: bool,
    },
    /// ADR-0094: what a person runs by hand in a plain terminal changed: the kind of the program in its foreground now, or `None`
    /// when no program a manifest names is (it ended). Only the node's process lookup says it.
    RunsInside {
        agent: AgentId,
        kind: Option<String>,
    },
    /// P2-16 (ADR-0090): the node stopped an adapter agent because the mode or a config option it reported in use makes it act without
    /// asking and the node's `skip_permissions` policy refuses that ([`skip_in_use_refused`]). `policy` is the refusing policy
    /// (`forbid`, `confined_only`), `setting` what skipped (`mode`, `model` or `config`). A [`Self::Stopped`] follows.
    SkipRefused {
        agent: AgentId,
        policy: &'static str,
        setting: &'static str,
    },
    /// `native` is true when the agent's own session was resumed, false for the layout-only fallback
    /// (a fresh process in the same worktree).
    Resumed {
        agent: AgentId,
        native: bool,
    },
    /// Something an L3 adapter reported that is not a state change: chat items, an approval request, usage, a
    /// log line. The node turns these into events and the approvals queue.
    Adapter {
        agent: AgentId,
        event: AdapterEvent,
    },
    /// An adapter process died. Its agent is `unknown` until it is started again.
    AdapterCrashed {
        agent: AgentId,
    },
    /// ADR-0090, #908: a prompt that waited behind a turn became the turn and is being sent now, before anything the agent says in
    /// answer can arrive. `tag` is what the caller gave when it queued it (the id of its chat entry); [`Self::PromptDequeued`]
    /// follows with the outcome.
    PromptSending {
        agent: AgentId,
        tag: u64,
    },
    /// ADR-0090: a prompt that waited behind a turn was sent (`sent`), or could not be. `tag` is what the caller gave when it queued
    /// it (the id of its chat entry). `refused` (t-17766): true when `sent` is false and not one word certainly reached the adapter;
    /// false when `sent` is true or when nobody knows whether the adapter received the line (`Exited`/`Io` after write).
    PromptDequeued {
        agent: AgentId,
        tag: u64,
        sent: bool,
        refused: bool,
    },
    /// ADR-0110 decision 6: a prompt that waited behind a turn was sent and its adapter did not answer within the wait
    /// (`adapter.no_answer`): it may hold the prompt, so the prompt stays in the conversation, marked as not confirmed. Counts as
    /// not sent for the turn (as [`Self::PromptDequeued`] with `sent` false does). `kind` and `waited_ms` as in the error.
    PromptUnconfirmed {
        agent: AgentId,
        tag: u64,
        kind: String,
        waited_ms: u64,
    },
    /// ADR-0090: queued prompts that will never be sent, because their adapter ended (the user dropped them through
    /// `AgentCancelTurn` is answered to the caller instead).
    PromptsDropped {
        agent: AgentId,
        tags: Vec<u64>,
    },
    /// ADR-0093: the holder kept only the newest 1 MiB of what an adapter wrote while no node read it; `bytes` were dropped.
    OutputDropped {
        agent: AgentId,
        bytes: u64,
    },
}

/// ADR-0093: what a node needs to take up an adapter agent the holder kept, beyond what [`Restore`] says: what the adapter told the
/// node when it started (the node cannot ask again), and the agent's last state.
#[derive(Debug, Clone, Default)]
pub struct Reattach {
    /// The adapter's own session id (`session/start`'s answer).
    pub session_id: String,
    /// The capabilities it declared in `initialize`.
    pub capabilities: Vec<String>,
    /// The state the ledger last saw it in.
    pub state: Option<AgentState>,
    /// #932: what it last reported of its session (modes and models, config options, commands), as the last node recorded it. The
    /// adapter is not initialised again and does not report them again by itself, so they are the agent's until it reports new ones:
    /// a mode or option in use that makes it act without asking keeps it shown so, and checked so (`skips_permissions_now`). A newer
    /// report among the lines the last node had already read replaces its kind on take-up (ADR-0104, `adopt_held_pipe`).
    pub options: SessionOptions,
    pub config: Vec<ConfigOption>,
    pub commands: Vec<AdapterCommand>,
}

/// ADR-0090: the most prompts that wait behind a turn, per agent (`agent.queue_full`).
pub const MAX_PROMPT_QUEUE: usize = 8;

/// ADR-0090: the longest prompt that is queued behind a turn (a longer one is refused with `protocol.invalid_message`, field `text`).
/// A prompt sent at once is not bounded here, as before. The window checks the same bound before it sends (t-13750,
/// `apps/web/src/components/chatActions.ts` `MAX_QUEUED_PROMPT_BYTES`): change both together.
pub const MAX_QUEUED_PROMPT_BYTES: usize = 64 * 1024;

/// How long after a cancelled turn the node waits for the adapter to say it ended before it reads the turn as over (an adapter that
/// ignores `session/cancel` must not hold the agent, and what waits behind its turn, for good).
pub const CANCEL_GRACE: Duration = Duration::from_secs(5);

/// ADR-0110 decision 6 (security review of PR #1190, N1): the most threads that follow an approval answer's adapter call after the
/// node's wait ran out, node-wide; past it a timed-out answer is handled as before decision 6.
pub const LATE_WATCHERS_MAX: usize = 32;
static LATE_WATCHERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How long [`AdapterCall::run`] waits for an adapter's answer. A prompt or an approval answer that runs it out is answered
/// `adapter.no_answer` with this wait (ADR-0110).
const ADAPTER_CALL_WAIT: Duration = Duration::from_secs(10);

/// ADR-0202 decision 1: from here on `agent.keeper_late` also names the way out (`agora down --agents`).
const KEEPER_LATE_LONG: Duration = Duration::from_secs(120);

/// A request to an adapter that is made AFTER the supervisor's lock is let go: [`AdapterCall::run`] waits for the adapter's answer
/// (up to ten seconds), so an adapter that does not answer stalls only its own caller, never the node's tick or another agent's
/// command. Taken under the lock (which checks everything that can be checked without the adapter), run without it.
pub struct AdapterCall {
    caller: Caller,
    /// ADR-0110: the agent's kind, named in `adapter.no_answer`.
    kind: String,
    session: String,
    op: CallOp,
    generation: u64,
    /// ADR-0101 (Codex review of PR #1007): the run of the adapter process this call was made to (`AdapterRich::epoch`).
    epoch: u64,
    /// P2-16: set when the node stops that run for what it has in use; a prompt cut off by that stop is answered with it.
    refusal: Arc<std::sync::OnceLock<SkipVerdict>>,
}

/// What preparing a switch of a running agent's mode or config option came to (ADR-0090 Amendment A).
pub enum Prepared {
    /// Nothing to ask: make this call after the lock is let go.
    Call(AdapterCall),
    /// The choice makes the agent act without asking and the policy allows it: it is NOT applied; the owner's signed decision is.
    Ask(SkipAsk),
}

enum CallOp {
    Prompt {
        text: String,
        from_mesh: bool,
        images: Vec<crate::attachments::Image>,
    },
    Cancel,
    SetConfig {
        id: String,
        value: String,
    },
    SetOption {
        kind: OptionKind,
        value: String,
    },
    /// ADR-0101: `scope` only for an adapter that declared `approval_scopes` (`None`: left out, as before).
    Resolve {
        approval: String,
        approved: bool,
        scope: Option<agora_protocol::v1::ApprovalScope>,
    },
}

impl AdapterCall {
    /// The turn (or restart) this call was made in: what the caller reports back about it names this, so a late report is ignored.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The run of the adapter process this call was made to (a restart, a resume, an exit and a stop each begin another): a result
    /// recorded about the agent's process names this, so one that comes back after the process was replaced is not applied to the
    /// replacement ([`Supervisor::runs`]).
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Makes the request and waits for the answer. A request whose answer the node will not read because it let the adapter go while
    /// waiting (it is stopping, ADR-0104 O2: [`HostError::Detached`]) was given to the adapter and counts as made: the caller records
    /// it as sent, as it would after an answer, and never as failed.
    ///
    /// ADR-0110: a prompt or an approval answer the adapter did not answer within the wait is [`SupervisorError::NoAnswer`]; one it
    /// refused with `adapter.agent_exited` passes that reason on; any other failure of them is internal with the call's reference.
    pub fn run(self) -> Result<(), SupervisorError> {
        self.run_for(ADAPTER_CALL_WAIT, None)
    }

    /// t-17766: [`Self::run`] for a prompt, also reporting whether a failure certainly left nothing with the adapter.
    pub fn run_prompt(self) -> (Result<(), SupervisorError>, bool) {
        let refused = std::cell::Cell::new(false);
        let r = self.run_for_prompt(ADAPTER_CALL_WAIT, None, Some(&refused));
        (r, refused.get())
    }

    /// t-17018: [`Self::run`] for a queued prompt. `never` is set when its line was certainly never written, as the node had let the
    /// adapter go. `refused` (t-17766) is set when a failure certainly left nothing with the adapter.
    fn run_queued(
        self,
        never: &std::cell::Cell<bool>,
        refused: &std::cell::Cell<bool>,
    ) -> Result<(), SupervisorError> {
        self.run_for_prompt(ADAPTER_CALL_WAIT, Some(never), Some(refused))
    }

    /// ADR-0110 decision 6: [`run`](Self::run) for the answer to an approval request, whose adapter may answer after the node's wait.
    /// The call is made on a thread of its own that waits up to `late_wait` (at least twice the node's wait); the caller waits the
    /// node's wait for it. When that runs out, `give_up` runs (the caller keeps the request pending) and the caller gets
    /// [`SupervisorError::NoAnswer`]; the call's own result, when it comes, then goes to `late` instead. `give_up` runs before
    /// `late` can, so a late answer always finds what `give_up` kept. When no thread can be started, or [`LATE_WATCHERS_MAX`] already
    /// wait, the call is made as by [`run`](Self::run) and `give_up` never runs (security review of PR #1190, N1: the threads are
    /// bounded). A request that was never given to the adapter ([`SupervisorError::NoAnswer`] with `given` false) comes back at
    /// once, without `give_up` either.
    pub fn run_keeping_late(
        self,
        late_wait: Duration,
        give_up: impl FnOnce(),
        late: impl FnOnce(Result<(), SupervisorError>) + Send + 'static,
    ) -> Result<(), SupervisorError> {
        #[derive(Default)]
        struct Slot {
            result: Option<Result<(), SupervisorError>>,
            gave_up: bool,
        }
        /// Holds one of the [`LATE_WATCHERS_MAX`] places while a watching thread lives.
        struct Place;
        impl Drop for Place {
            fn drop(&mut self) {
                LATE_WATCHERS.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
            }
        }
        let taken = LATE_WATCHERS.try_update(
            std::sync::atomic::Ordering::AcqRel,
            std::sync::atomic::Ordering::Acquire,
            |n| (n < LATE_WATCHERS_MAX).then_some(n + 1),
        );
        if taken.is_err() {
            return self.run();
        }
        let place = Place;
        let (kind, call) = (self.kind.clone(), self.call_name());
        let shared = Arc::new((Mutex::new(Slot::default()), std::sync::Condvar::new()));
        let theirs = Arc::clone(&shared);
        let wait = late_wait.max(ADAPTER_CALL_WAIT * 2);
        // The call travels to the thread through this cell, so it is still here to make at once if no thread can be started.
        let cell = Arc::new(Mutex::new(Some(self)));
        let their_cell = Arc::clone(&cell);
        let spawned = std::thread::Builder::new()
            .name("agora-approval-answer".into())
            .spawn(move || {
                let _place = place;
                let taken = their_cell.lock().unwrap_or_else(|e| e.into_inner()).take();
                let Some(call) = taken else { return };
                let r = call.run_for(wait, None);
                let (slot, ready) = &*theirs;
                let mut s = slot.lock().unwrap_or_else(|e| e.into_inner());
                if s.gave_up {
                    drop(s);
                    late(r);
                } else {
                    s.result = Some(r);
                    ready.notify_all();
                }
            });
        if spawned.is_err() {
            let taken = cell.lock().unwrap_or_else(|e| e.into_inner()).take();
            return match taken {
                Some(call) => call.run(),
                None => Err(SupervisorError::Approval("no thread".into())),
            };
        }
        let (slot, ready) = &*shared;
        let s = slot.lock().unwrap_or_else(|e| e.into_inner());
        let (mut s, _) = ready
            .wait_timeout_while(s, ADAPTER_CALL_WAIT, |s| s.result.is_none())
            .unwrap_or_else(|e| e.into_inner());
        if let Some(r) = s.result.take() {
            return r;
        }
        // Kept under the slot's lock: the thread hands a late result over only after this.
        s.gave_up = true;
        give_up();
        drop(s);
        Err(SupervisorError::NoAnswer {
            kind,
            call,
            waited_ms: u64::try_from(ADAPTER_CALL_WAIT.as_millis()).unwrap_or(u64::MAX),
            given: true,
        })
    }

    /// The name of this call in `adapter.no_answer` (`prompt` or `approval`; the others are not made for a client's answer).
    fn call_name(&self) -> &'static str {
        match self.op {
            CallOp::Prompt { .. } => "prompt",
            CallOp::Resolve { .. } => "approval",
            CallOp::Cancel => "cancel",
            CallOp::SetConfig { .. } => "set_config",
            CallOp::SetOption { .. } => "set_option",
        }
    }

    fn run_for(
        self,
        wait: Duration,
        never: Option<&std::cell::Cell<bool>>,
    ) -> Result<(), SupervisorError> {
        self.run_for_prompt(wait, never, None)
    }

    fn run_for_prompt(
        self,
        wait: Duration,
        never: Option<&std::cell::Cell<bool>>,
        refused: Option<&std::cell::Cell<bool>>,
    ) -> Result<(), SupervisorError> {
        let given = |r: Result<(), HostError>| match r {
            Err(HostError::Detached) => Ok(()),
            other => other,
        };
        let session = self.session.as_str();
        match &self.op {
            CallOp::Prompt {
                text,
                from_mesh,
                images,
            } => {
                given(if images.is_empty() {
                    self.caller.prompt(session, text, *from_mesh, wait)
                } else {
                    self.caller.prompt_images(session, text, images, wait)
                })
                .map_err(|e| {
                    if let (HostError::Exited, Some(said)) = (&e, never) {
                        said.set(self.caller.never_given());
                    }
                    if let Some(said) = refused {
                        said.set(prompt_error_refused(&e, self.caller.never_given()));
                    }
                    // P2-16: the node stopped the agent for what it has in use while this prompt waited: said as that refusal.
                    match (&e, self.refusal.get()) {
                        (HostError::Exited | HostError::Io(_), Some(v)) => {
                            SupervisorError::OptionForbidden(
                                self.kind.clone(),
                                v.option.clone(),
                                v.policy,
                            )
                        }
                        _ => client_call_error(&self.kind, "prompt", wait)(e),
                    }
                })
            }
            CallOp::Cancel => {
                given(self.caller.cancel(session, wait)).map_err(call_error("cancel"))
            }
            CallOp::SetConfig { id, value } => {
                given(self.caller.set_config(session, id, value, wait))
                    .map_err(call_error("set_config"))
            }
            CallOp::SetOption { kind, value } => {
                given(self.caller.set_option(session, *kind, value, wait))
                    .map_err(call_error("set_option"))
            }
            CallOp::Resolve {
                approval,
                approved,
                scope,
            } => given(
                self.caller
                    .resolve_approval_scoped(session, approval, *approved, *scope, wait),
            )
            .map_err(client_call_error(&self.kind, "approval", wait)),
        }
    }
}

/// What [`Supervisor::adapter_submit`] decided about a prompt.
pub enum Submit {
    /// The agent is free: make this call now (outside the lock). If it fails, tell [`Supervisor::adapter_send_failed`].
    Send(AdapterCall),
    /// A turn runs: it waits, with this many waiting in all (this one included).
    Queued { queue_len: usize },
}

/// t-17766: true only when a failed `session/prompt` certainly left not one word with the agent (`Refused`);
/// false when nobody knows (`Unspecified`). For `Rpc`, only codes that answer before the agent has the prompt
/// count: `adapter.busy`, `adapter.image_unavailable`, or `adapter.agent_exited` with `params.stage == "start"`.
fn prompt_error_refused(e: &HostError, never_given: bool) -> bool {
    match e {
        HostError::Busy | HostError::InputRefused(_) => true,
        HostError::Exited => never_given,
        HostError::Rpc { .. } => {
            matches!(
                e.reason(),
                Some(("adapter.busy" | "adapter.image_unavailable", _))
            ) || matches!(
                e.reason(),
                Some(("adapter.agent_exited", params))
                    if params.get("stage").and_then(serde_json::Value::as_str) == Some("start")
            )
        }
        HostError::Io(_)
        | HostError::Timeout
        | HostError::Detached
        | HostError::BadResponse(_)
        | HostError::StartTooLarge => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SupervisorError {
    UnknownKind(String),
    WindowsPathLimit {
        length: i64,
        limit: i64,
    },
    DirectoryUnsupported(String),
    /// The adapter of this kind came from a registry publisher that was revoked (ADR-0044): `(kind, publisher)`.
    PublisherRevoked(String, String),
    /// The node confines agents and this one cannot be confined here: `(kind, level)`. Nothing was started.
    SandboxUnavailable(String, &'static str),
    /// The node confines agents and a folder this agent would be given cannot be kept closed (ADR-0050 Amendment B): `(kind, level,
    /// reason)`, the reason a stable token (`broad_write_grant`, `label_failed`). Nothing was started.
    SandboxRefused(String, &'static str, &'static str),
    /// t-12416: [`Self::SandboxRefused`] where the check named the file or folder it refused (Windows: `label_failed`,
    /// `broad_write_grant`), with where that lies for the agent. Sent only in the answer to the start.
    SandboxRefusedAt(String, &'static str, &'static str, RefusedPlace),
    /// The node confines agents and the selected folder is one they may never be launched in (a root, the home folder, a secret
    /// folder, the node's own folder).
    ProtectedDirectory,
    /// F1012: the selected folder is no longer at the path that was checked (it, or a folder above it, was moved or swapped for a link
    /// between the check and the start). Nothing was started.
    FolderMoved,
    /// t-5219 F2560 (Unix): the folder the node makes agents' worktrees in belongs to another user (or cannot be opened to check),
    /// so no copy of a project is put there. Nothing was started.
    WorktreesNotOwned,
    /// Windows: an argument to a `.bat`/`.cmd` agent holds a line break or NUL, which `cmd.exe` cannot carry safely. Nothing was started.
    BatchArgumentRefused,
    NotFound(AgentId),
    /// The agent is still running (resume applies to stopped agents).
    StillRunning(AgentId),
    Git(GitError),
    /// Starting the process failed; the text is for logs only.
    Spawn(String),
    /// #1150: an adapter was not given a prompt (it exited, or it answered with an error without a reason the node passes on); the
    /// text is for logs only. Not a failed start: the node's log says a prompt failed, and the caller gets `internal` with the
    /// reference `agent.prompt`. ADR-0110: no answer in time is [`Self::NoAnswer`], `adapter.agent_exited` is [`Self::Adapter`].
    Prompt(String),
    /// #1150: an adapter was not given the answer to one of its approval requests (as for [`Self::Prompt`]); the text is for logs
    /// only. The caller gets `internal` with the reference `approval.resolve`.
    Approval(String),
    /// ADR-0110: the adapter of an agent of `kind` did not answer a call made for a client (`call`: `prompt` or `approval`) within
    /// `waited_ms`. The caller gets `adapter.no_answer`. `given` (security review of PR #1190, B1): the request was written to the
    /// adapter, which may act on it; false when its input was full ([`HostError::Busy`]), so it was never given (`waited_ms` 0).
    NoAnswer {
        kind: String,
        call: &'static str,
        waited_ms: u64,
        given: bool,
    },
    /// #1150: a cancel or a switch (`call`: `cancel`, `set_config`, `set_option`) failed without one of the adapter's stable reasons;
    /// the text is for logs only. The node's log names the call; the caller gets `internal`, as before.
    AdapterCall(&'static str, String),
    /// RM-19 (#903): the start failed and this machine cannot find the kind's program: `(kind, program)`. Nothing was started.
    ProgramMissing(String, String),
    /// t-4575: a confined start with namespaces failed while this node's own program file was replaced since it started: `kind`.
    /// Nothing was started.
    NodeRestartNeeded(String),
    /// ADR-0202 decision 1: the holder has owed an answer for this long, so nothing is started or stopped through it. Its agents run on.
    KeeperLate(Duration),
    /// t-5903: the node began to stop while a start made its worktree without the lock (`node`): nothing was started, and the
    /// worktree was given back.
    ShuttingDown(String),
    /// ADR-0058: the adapter answered with one of the stable reasons the node passes on (`adapter.agent_exited`,
    /// `adapter.agent_refused`, `adapter.option_refused`), with its parameters already checked and bounded.
    Adapter {
        code: &'static str,
        params: Vec<(&'static str, String)>,
    },
    /// t-606: the start was refused as `agent.sign_in_required` (`params` as for [`Self::Adapter`]) and the ACP bridge said how the
    /// agent signs in (`auth/required`): `agent` is the id the start had. Nothing was started; the caller may keep the start as a
    /// pending sign-in. Said to a client exactly as the refusal it is.
    SignInRequired {
        agent: AgentId,
        params: Vec<(&'static str, String)>,
        methods: Vec<agora_adapters::host::AuthMethod>,
    },
    /// ADR-0058: the agent has no such switch (a terminal agent, or an adapter that did not declare it). The capability's name.
    OptionUnsupported(&'static str),
    /// ADR-0058: the agent did not offer this id; the field (`mode`, `model`).
    OptionUnknown(&'static str),
    /// ADR-0090: the agent did not report this config option or this value of it (`agent.option_unknown`); the id that is not known.
    ConfigUnknown(String),
    /// ADR-0090: eight prompts already wait behind the agent's turn (`agent.queue_full`).
    QueueFull(usize),
    /// ADR-0059: a launch option the node's policy refuses: `(kind, option, policy)`. Nothing was started.
    OptionForbidden(String, String, &'static str),
    /// ADR-0059: a launch option id that is malformed, unknown, repeated or too many: `(kind, option)`.
    OptionInvalid(String, String),
    /// ADR-0059: an option that skips permissions without the user's signed confirmation: `(kind, option)`.
    OptionUnconfirmed(String, String),
    /// ADR-0066: a setting the kind does not declare (or named twice): `(kind, setting)`.
    SettingUnknown(String, String),
    /// ADR-0066: a value the setting does not take: `(kind, setting)`.
    SettingInvalid(String, String),
    /// #1133: the owner's `agents.registry` policy switches this registry kind off: `(kind, rule)`, the rule `registry_off` or
    /// `registry_denied`. Nothing was started.
    RegistryRefused(String, &'static str),
    /// ADR-0047 decision 1: the node's policy file exists and could not be read, so it may confine this agent and no agent is started:
    /// `(kind)`, said as `node.policy_denied {rule: policy_unreadable}`.
    PolicyUnreadable(String),
    /// ADR-0134: the account the owner chose for this kind cannot be used for this launch: `(kind, reason)`. Nothing was started and
    /// no other account was used.
    AccountUnavailable(String, &'static str),
    /// ADR-0154: the earlier conversation a start picked is not in the kind's list for its folder (and account) now, or the kind cannot
    /// continue one there: `(kind)`. Nothing was started; never a new conversation instead.
    SessionNotFound(String),
    /// ADR-0154: an agent of the node holds the earlier conversation a start picked: `(agent)`. Nothing was started.
    SessionInUse(String),
    /// The node is at one of its limits; `resource` is `agents` or `terminals`.
    ResourceLimit {
        resource: &'static str,
        limit: u64,
    },
    /// ADR-0210: a pause of the machine or the project is open: nothing new starts.
    Pausing,
}

impl SupervisorError {
    fn spawn_in_folder(e: &std::io::Error, folder: Option<&Path>) -> Self {
        match folder.and_then(|dir| agora_platform::start_path_limit(dir, e)) {
            Some((length, limit)) => {
                crate::log_line!("agent start failed: {e}");
                Self::WindowsPathLimit { length, limit }
            }
            None => Self::at_start(e),
        }
    }

    /// A step of an agent's start failed with `e`. Where the node cannot open one more file that is what it says, as for Git
    /// ([`crate::git::GitError::NoRoom`]): which step takes the last one is chance. Anything else is the cause in the node's log.
    pub(crate) fn at_start(e: &std::io::Error) -> Self {
        if agora_platform::out_of_open_files(e) {
            // The answer cannot say whether this node or the whole machine has no more; the system's words do.
            crate::log_line!("agent start failed: {e}");
            return Self::Git(crate::git::GitError::NoRoom { files: true });
        }
        Self::Spawn(e.to_string())
    }

    pub fn to_protocol(&self) -> Error {
        match self {
            Self::DirectoryUnsupported(k) => Error::new(ErrorCode::AgentModeUnsupported)
                .with("kind", k.as_str())
                .with("mode", "directory"),
            Self::UnknownKind(k) => {
                Error::new(ErrorCode::AgentKindUnknown).with("kind", k.as_str())
            }
            Self::RegistryRefused(k, rule) => Error::new(ErrorCode::NodePolicyDenied)
                .with("node_id", "")
                .with("rule", *rule)
                .with("kind", k.as_str()),
            Self::AccountUnavailable(k, r) => Error::new(ErrorCode::AgentAccountUnavailable)
                .with("kind", k.as_str())
                .with("reason", *r),
            Self::SessionNotFound(k) => {
                Error::new(ErrorCode::AgentSessionNotFound).with("kind", k.as_str())
            }
            Self::SessionInUse(a) => {
                Error::new(ErrorCode::AgentSessionInUse).with("agent_id", a.as_str())
            }
            Self::PolicyUnreadable(k) => Error::new(ErrorCode::NodePolicyDenied)
                .with("node_id", "")
                .with("rule", "policy_unreadable")
                .with("kind", k.as_str()),
            Self::PublisherRevoked(k, p) => Error::new(ErrorCode::AgentPublisherRevoked)
                .with("kind", k.as_str())
                .with("publisher", p.as_str()),
            Self::SandboxUnavailable(k, l) => Error::new(ErrorCode::AgentSandboxUnavailable)
                .with("kind", k.as_str())
                .with("level", *l)
                .with("reason", "unsupported"),
            Self::SandboxRefusedAt(k, l, r, place) => {
                let e = Error::new(ErrorCode::AgentSandboxUnavailable)
                    .with("kind", k.as_str())
                    .with("level", *l)
                    .with("reason", *r)
                    .with("where", place.word());
                match place {
                    RefusedPlace::Inside(path) => e.with("path", path.as_str()),
                    RefusedPlace::Folder | RefusedPlace::Elsewhere => e,
                }
            }
            Self::SandboxRefused(k, l, r) => Error::new(ErrorCode::AgentSandboxUnavailable)
                .with("kind", k.as_str())
                .with("level", *l)
                .with("reason", *r),
            Self::ProtectedDirectory => {
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "directory.protected")
            }
            Self::FolderMoved => {
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "directory.path")
            }
            Self::WorktreesNotOwned => Error::new(ErrorCode::NodePolicyDenied)
                .with("node_id", "")
                .with("rule", "worktrees_not_owned"),
            Self::BatchArgumentRefused => {
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "argv")
            }
            Self::NotFound(id) => {
                Error::new(ErrorCode::AgentNotFound).with("agent_id", id.as_str())
            }
            Self::StillRunning(id) => {
                Error::new(ErrorCode::AgentBlocked).with("agent_id", id.as_str())
            }
            Self::Git(e) => e.to_protocol(),
            Self::Spawn(text) => {
                // The client gets only the stable code; the cause (an OS error text, never a secret) goes to the node's stderr, which
                // the supervisor's log keeps, so a start that failed is not silent. `{:?}` escapes control characters.
                crate::log_line!("agent start failed: {text:?}");
                Error::new(ErrorCode::Internal).with("incident_id", "unassigned")
            }
            Self::Prompt(text) => {
                // As for a failed start: only the reference goes to the caller, the cause to the node's log (`{:?}` escapes it).
                crate::log_line!("agent prompt failed: {text:?}");
                Error::new(ErrorCode::Internal).with("incident_id", "agent.prompt")
            }
            Self::Approval(text) => {
                crate::log_line!("agent approval answer failed: {text:?}");
                Error::new(ErrorCode::Internal).with("incident_id", "approval.resolve")
            }
            Self::NoAnswer {
                kind,
                call,
                waited_ms,
                ..
            } => {
                // The node's log names the call, as for the failures above.
                crate::log_line!(
                    "agent {} failed: the adapter did not answer in {waited_ms} ms",
                    call_name(call)
                );
                Error::new(ErrorCode::AdapterNoAnswer)
                    .with("kind", kind.as_str())
                    .with("call", *call)
                    .with("waited_ms", i64::try_from(*waited_ms).unwrap_or(i64::MAX))
            }
            Self::AdapterCall(call, text) => {
                crate::log_line!("agent {call} failed: {text:?}");
                Error::new(ErrorCode::Internal).with("incident_id", "unassigned")
            }
            Self::ProgramMissing(k, p) => Error::new(ErrorCode::AgentProgramMissing)
                .with("kind", k.as_str())
                .with("program", p.as_str()),
            Self::NodeRestartNeeded(k) => {
                Error::new(ErrorCode::AgentNodeRestartNeeded).with("kind", k.as_str())
            }
            Self::KeeperLate(since) => Error::new(ErrorCode::AgentKeeperLate).with(
                "since",
                if *since >= KEEPER_LATE_LONG {
                    "long"
                } else {
                    "short"
                },
            ),
            Self::ShuttingDown(node) => {
                Error::new(ErrorCode::NodeOffline).with("node_id", node.as_str())
            }
            Self::Adapter { code, params } => params
                .iter()
                .fold(Error::new(ErrorCode::parse(code)), |e, (k, v)| {
                    e.with(k, v.as_str())
                }),
            Self::SignInRequired { params, .. } => params
                .iter()
                .fold(Error::new(ErrorCode::AgentSignInRequired), |e, (k, v)| {
                    e.with(k, v.as_str())
                }),
            Self::OptionUnsupported(c) => {
                Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", *c)
            }
            Self::OptionUnknown(f) => {
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", *f)
            }
            Self::ConfigUnknown(id) => {
                Error::new(ErrorCode::AgentOptionUnknown).with("id", id.as_str())
            }
            Self::QueueFull(limit) => Error::new(ErrorCode::AgentQueueFull)
                .with("limit", i64::try_from(*limit).unwrap_or(i64::MAX)),
            Self::OptionInvalid(k, o) => Error::new(ErrorCode::AgentOptionInvalid)
                .with("kind", k.as_str())
                .with("option", o.as_str()),
            Self::OptionUnconfirmed(k, o) => Error::new(ErrorCode::AgentOptionUnconfirmed)
                .with("kind", k.as_str())
                .with("option", o.as_str()),
            Self::SettingUnknown(k, st) => Error::new(ErrorCode::AgentSettingUnknown)
                .with("kind", k.as_str())
                .with("setting", st.as_str()),
            Self::SettingInvalid(k, st) => Error::new(ErrorCode::AgentSettingInvalid)
                .with("kind", k.as_str())
                .with("setting", st.as_str()),
            Self::OptionForbidden(k, o, p) => Error::new(ErrorCode::AgentOptionForbidden)
                .with("kind", k.as_str())
                .with("option", o.as_str())
                .with("policy", *p),
            Self::WindowsPathLimit { length, limit } => Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", "windows_path")
                .with("limit", *limit)
                .with("length", *length),
            Self::ResourceLimit { resource, limit } => Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", *resource)
                .with("limit", i64::try_from(*limit).unwrap_or(i64::MAX)),
            Self::Pausing => Error::new(ErrorCode::AgentPausing),
        }
    }
}

/// t-12416: where the file or folder a confined start was refused at lies for the agent: its own folder itself, something inside it
/// (that thing's folder, relative to the agent's folder, its hidden and control characters made visible and cut to
/// [`REFUSED_PATH_MAX`] characters: a name from the repository is untrusted text), or a folder it is given besides its own (an account
/// or Git settings folder), whose path is not shown.
#[derive(Clone, PartialEq, Eq)]
pub enum RefusedPlace {
    Folder,
    Inside(String),
    Elsewhere,
}

/// The longest path a refusal shows, in characters.
pub const REFUSED_PATH_MAX: usize = 160;

impl RefusedPlace {
    /// The `where` parameter's word.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::Inside(_) => "inside",
            Self::Elsewhere => "elsewhere",
        }
    }

    /// Where `item` (a file stands for its folder) lies against the agent's own folder `own`, the folder its launch was made with (the
    /// checkout or worktree it works in). Never against every folder the agent may write (`Sandbox::reopen` also holds its account
    /// folder and an ACP runner's, agent-305's M1 of the t-12416 read): those are `elsewhere`, with no path. The preflight walks from
    /// the profile's own spelling of that folder; a spelling that still differs (case, a `\\?\` prefix) is compared as the system
    /// resolves both, so the agent's own folder is never read as `elsewhere`.
    pub fn of(item: &std::path::Path, is_file: bool, own: Option<&std::path::Path>) -> Self {
        let folder = if is_file {
            item.parent().unwrap_or(item)
        } else {
            item
        };
        let Some(own) = own else {
            return Self::Elsewhere;
        };
        let rest = folder
            .strip_prefix(own)
            .map(std::path::Path::to_path_buf)
            .or_else(|_| {
                let folder = std::fs::canonicalize(folder)?;
                let own = std::fs::canonicalize(own)?;
                folder
                    .strip_prefix(&own)
                    .map(std::path::Path::to_path_buf)
                    .map_err(|_| std::io::Error::from(std::io::ErrorKind::NotFound))
            });
        let Ok(rest) = rest else {
            return Self::Elsewhere;
        };
        if rest.as_os_str().is_empty() {
            return Self::Folder;
        }
        let shown = agora_core::text::visible(&rest.to_string_lossy());
        let mut cut: String = shown.chars().take(REFUSED_PATH_MAX).collect();
        if cut.len() < shown.len() {
            cut.pop();
            cut.push('\u{2026}');
        }
        Self::Inside(cut)
    }
}

/// Never the path (t-12416, agent-305's M3): a log line that prints the error names only where.
impl std::fmt::Debug for RefusedPlace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.word())
    }
}

impl std::fmt::Display for SupervisorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_protocol())
    }
}

impl std::error::Error for SupervisorError {}

impl From<GitError> for SupervisorError {
    fn from(e: GitError) -> Self {
        Self::Git(e)
    }
}

/// A read-only view of one agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentView {
    /// ADR-0060 Amendment C: the agent's kind can continue a session of its own ([`Supervisor::resumable`]).
    pub resumable_kind: bool,
    pub directory: bool,
    pub terminal: bool,
    pub level: IntegrationLevel,
    pub id: AgentId,
    pub kind: String,
    pub state: AgentState,
    /// Where `state` came from, as [`SupervisorEvent::StateChanged`] last said it: true when the agent itself reported it.
    pub reported: bool,
    pub worktree: PathBuf,
    pub branch: String,
    pub project: String,
    pub running: bool,
    /// ADR-0190 Amendment E: the last mesh notice given to this run began a turn (said by the run itself, never by its screen).
    pub wake_started: bool,
    pub restarts: u32,
    /// ADR-0109: the identity of the process currently running, when available.
    pub run_id: Option<[u8; 16]>,
    /// ADR-0057: the agent on this node that started this one through the mesh.
    pub parent: Option<AgentId>,
    /// ADR-0059: the launch options it was started with, and whether one of them skips permissions.
    pub launch_options: Vec<String>,
    pub skips_permissions: bool,
    pub resume_permission_reason: Option<&'static str>,
    /// ADR-0123: the launch settings it was started with, `(id, value)` (kept for its whole life, as the options are).
    pub launch_settings: Vec<(String, String)>,
    /// ADR-0094: the kind of the program a person runs by hand in this plain terminal, found by its foreground program.
    pub runs_inside: Option<String>,
    /// t-574 (ADR-0134): the account the current run started with (`Some("")`: none, its ordinary configuration). A run taken up from
    /// the holder has the one the ledger keeps from the node before (t-6641); `None` only when neither this node nor that entry knows.
    pub account: Option<String>,
    /// t-577 (ADR-0047): the confinement level the current run was launched with, when this node launched it (`None` for a run taken
    /// up from the holder: the ledger keeps what the node before wrote).
    pub confinement: Option<&'static str>,
    /// t-577: the level a launch of this agent would get now, under this node's policy.
    pub confinement_next: &'static str,
    /// ADR-0202 decision 3: a holder runs it, so it goes on when this node restarts.
    pub held: bool,
    /// t-6584 step 5 (ADR-0160 Amendment A): the holder runs it confined, as this node checked when it started it or took it up:
    /// whether its own namespaces were planned, and its Git file. `None`: not confined through the holder (or not running).
    pub held_confined: Option<(bool, Option<PathBuf>)>,
    /// t-11636 slice 4b: the kept job's name of a kept start (Windows), recorded with `held_confined`. Never printed.
    pub kept_job: Option<crate::kept::KeptJobName>,
    /// t-11636 slice 5c: the kept job's name of a kept agent that counts as unconfined (its take-up check failed), recorded without
    /// a word so the next node start's sweep keeps its grants. `held_confined` and `kept_job` are `None` for it. Never printed.
    pub unconfined_kept_job: Option<crate::kept::KeptJobName>,
    /// ADR-0154: it runs a conversation the person picked (kept in the session ledger for a later resume).
    pub picked: bool,
    /// ADR-0118 Amendment D: its session is one the node forked, `(session, from)` (kept in the session ledger for a later resume).
    pub fork: Option<(String, String)>,
    /// t-12337: its held conversation moved in place, `(the moved id, the held id)` (kept in the session ledger for a later resume).
    pub moved: Option<(String, String)>,
    /// t-6321: its kind is given the mesh tools (a terminal kind with `[mcp]`; an adapter agent always is).
    pub mesh_tools: bool,
    /// t-12464: a `[host]` kind's run started before this node did ([`Supervisor::notice_route`] gives it none).
    pub host_restarted: bool,
    /// t-13437: its screen has been blank for [`BLANK_AFTER`]: nothing can be typed into it, and its state is unknown.
    pub blank: bool,
}

/// ADR-0095: whether an agent started with `launch_skips` (a launch option that skips permissions) and with these options in use acts
/// without asking now: the launch option, the current mode when it skips, or a config option in use that skips (a boolean that is on,
/// or a select whose current choice skips).
pub fn skips_now(launch_skips: bool, options: &SessionOptions, config: &[ConfigOption]) -> bool {
    launch_skips || mode_skips(options) || config_skips(config)
}

/// The current mode is one that makes the agent act without asking.
fn mode_skips(options: &SessionOptions) -> bool {
    options
        .modes
        .iter()
        .any(|m| m.id == options.current_mode && m.skips_permissions)
}

/// A config option in use makes the agent act without asking: a boolean that is on, or a select whose current choice skips.
fn config_skips(config: &[ConfigOption]) -> bool {
    config.iter().any(|o| {
        if o.boolean {
            o.skips_permissions && o.current == "true"
        } else {
            o.choices
                .iter()
                .any(|c| c.id == o.current && c.skips_permissions)
        }
    })
}

/// P2-16 (ADR-0090): what the node's `skip_permissions` policy refuses an adapter agent for: the mode, model or config option in use
/// (`setting` `mode`, `model` or `config`, `option` its id: the mode or model id, or the config option's id) that makes it act without
/// asking, and the refusing policy (`forbid`, `confined_only`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkipVerdict {
    pub policy: &'static str,
    pub setting: &'static str,
    pub option: String,
}

/// P2-16: the mode or model in use, as reported, that a switch to would be held to the policy for (`adapter_set_option`): `(setting,
/// id)`. Judged on the report as it came, not as bounded (security review of #1244, F2): an id in use that is not in the list (or not
/// kept of it: past the caps, a duplicate, too long) is judged on the id alone, and the node's rule (`perm`) is applied to a listed
/// one's words as well as the adapter's flag. A mode id the rule cannot place counts as skipping; a model counts only by the strong
/// words, as a model switch does.
fn options_in_use_skip(o: &SessionOptions) -> Option<(&'static str, String)> {
    let judged = |current: &str, list: &[SessionOption], category, option| {
        if current.is_empty() {
            return false;
        }
        match list.iter().find(|m| m.id == current) {
            Some(m) => {
                m.skips_permissions
                    || perm::value_skips(category, option, (&m.id, &m.name, &m.description))
            }
            None => perm::value_skips(category, option, (current, "", "")),
        }
    };
    if judged(&o.current_mode, &o.modes, Category::Mode, ("mode", "mode")) {
        return Some(("mode", o.current_mode.clone()));
    }
    if judged(
        &o.current_model,
        &o.models,
        Category::Model,
        ("model", "model"),
    ) {
        return Some(("model", o.current_model.clone()));
    }
    None
}

/// P2-16: the config option whose value in use a switch to would be held to the policy for (`adapter_set_config`), by its id: a
/// select's choice that skips (a value that is not one of its choices is judged on the value alone, F2), or a boolean's value that
/// `perm::boolean_value_skips` judges risky. A boolean whose words say which value protects is judged by that (`ask_for_approval` off
/// skips, on does not); one whose words do not say counts as skipping at either value, as a switch of it does. Judged on the report as
/// it came, so an option past the caps or repeated is judged too.
fn config_in_use_skip(config: &[ConfigOption]) -> Option<String> {
    config.iter().find_map(|o| {
        let category = Category::from_acp(Some(o.category.as_str()));
        let skips = if o.boolean {
            let flagged = o.skips_permissions
                || perm::boolean_skips(category, (&o.id, &o.name), &o.description);
            perm::boolean_value_skips(
                category,
                (&o.id, &o.name),
                &o.description,
                flagged,
                o.current == "true",
            )
        } else if o.current.is_empty() {
            false
        } else {
            match o.choices.iter().find(|c| c.id == o.current) {
                Some(c) => {
                    c.skips_permissions
                        || perm::value_skips(
                            category,
                            (&o.id, &o.name),
                            (&c.id, &c.name, &c.description),
                        )
                }
                None => perm::value_skips(category, (&o.id, &o.name), (&o.current, "", "")),
            }
        };
        skips.then(|| o.id.clone())
    })
}

/// P2-16 (ADR-0090): whether the node's `skip_permissions` policy refuses an adapter agent for what it reported in use: its current
/// mode or model, or a config option's value, that a switch to would be held to the policy for (`adapter_set_option`,
/// `adapter_set_model`, `adapter_set_config`; [`policy_refusal`] by how its process was launched). `None` when the policy allows it
/// or nothing in use skips. A launch option is not judged here: a start is decided before any process exists (`launch_choice`).
pub fn skip_in_use_refused(
    policy: SkipPermissions,
    confinement: Confinement,
    options: &SessionOptions,
    config: &[ConfigOption],
) -> Option<SkipVerdict> {
    let policy = policy_refusal(policy, confinement)?;
    let (setting, option) = options_in_use_skip(options)
        .or_else(|| config_in_use_skip(config).map(|id| ("config", id)))?;
    Some(SkipVerdict {
        policy,
        setting,
        option,
    })
}

/// ADR-0057: whether `program` is a shell, a wrapper or an interpreter, which runs whatever it is given. Compared by its file name,
/// lower-cased, without `.exe`, `.cmd`, `.bat` or `.com` and without a version (`python3.12` is `python`, `pypy3` is `pypy`).
fn runs_anything(program: &str) -> bool {
    const ANY: &[&str] = &[
        "sh",
        "bash",
        "zsh",
        "fish",
        "dash",
        "ksh",
        "csh",
        "tcsh",
        "nu",
        "pwsh",
        "powershell",
        "cmd",
        "busybox",
        "wsl",
        "env",
        "nice",
        "nohup",
        "setsid",
        "timeout",
        "stdbuf",
        "xargs",
        "sudo",
        "doas",
        "su",
        "ssh",
        "docker",
        "podman",
        "python",
        "pypy",
        "perl",
        "ruby",
        "node",
        "deno",
        "bun",
        "npx",
        "uvx",
        "bunx",
        "php",
        "lua",
    ];
    let base = program
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(program)
        .to_ascii_lowercase();
    let base = [".exe", ".cmd", ".bat", ".com"]
        .iter()
        .find_map(|x| base.strip_suffix(x))
        .unwrap_or(&base);
    let name =
        base.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-' || c == '_');
    ANY.contains(&name) || ANY.contains(&base)
}

/// One startable agent kind, as reported by [`Supervisor::kinds`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindInfo {
    pub kind: String,
    pub display_name: String,
    pub level: IntegrationLevel,
    pub installed: bool,
    /// The program looked for in the node's `PATH` (or the path the manifest names); empty when the manifest names none. Only the
    /// name: never the node's `PATH` itself.
    pub program: String,
    /// ADR-0059: the kind's `[[launch.option]]`s, in the manifest's order.
    pub launch_options: Vec<agora_adapters::manifest::LaunchOption>,
    /// ADR-0066: the kind's `[[launch.setting]]`s, in the manifest's order.
    pub settings: Vec<agora_adapters::manifest::LaunchSetting>,
    /// ADR-0123: who serves the kind's models (the manifest's `provider`); empty when it does not say.
    pub provider: String,
    /// ADR-0134 decision 4 (M3.10): the manifest has `[accounts] config_dir_env`, so the kind can launch in an account of its own.
    pub accounts: bool,
    /// ADR-0150: the manifest has `[reply]`, so the node can answer `AgentLastReply` for an agent of the kind.
    pub last_reply: bool,
    /// ADR-0168: the manifest's `[transcript]` names a format this node reads, so a terminal agent of the kind has a Chat view.
    pub transcript: bool,
    /// ADR-0166 Amendment A: this node would plan the kind's own update ([`Supervisor::self_update_view`]'s and the plan's rule).
    pub self_update: bool,
    /// ADR-0166 Amendment A: `self_update`, and its `[update] check` would not be refused for want of one.
    pub update_check: bool,
    /// ADR-0199: the manifest's `[paste] image` (`path`, `acp` or `none`), and the prefix typed before a `path`; empty when it says nothing.
    pub paste_image: String,
    pub paste_image_prefix: String,
}

#[cfg(test)]
thread_local! {
    /// Called as this thread starts to look for the kinds' programs ([`UnlookedKinds::look`]).
    pub(crate) static AT_KIND_LOOK: std::cell::RefCell<Option<Box<dyn FnMut()>>> = const { std::cell::RefCell::new(None) };
}

/// t-17716: the kinds of [`Supervisor::kinds`] before their programs were looked for. It holds nothing of the supervisor, so
/// [`Self::look`] runs after its lock is let go.
pub(crate) struct UnlookedKinds {
    kinds: Vec<(KindInfo, Manifest)>,
    node_paths: Vec<PathBuf>,
}

impl UnlookedKinds {
    /// Each kind as known without the disk.
    pub(crate) fn known(&self) -> impl Iterator<Item = &KindInfo> {
        self.kinds.iter().map(|(info, _)| info)
    }

    /// Looks for each kind's program on the disk and tells whether it is installed.
    pub(crate) fn look(self) -> Vec<KindInfo> {
        #[cfg(test)]
        AT_KIND_LOOK.with_borrow_mut(|f| {
            if let Some(f) = f.as_mut() {
                f();
            }
        });
        let home = agora_adapters::package::agora_home();
        self.kinds
            .into_iter()
            .map(|(mut info, manifest)| {
                info.installed = crate::manifests::program(&manifest).is_some_and(|p| {
                    crate::doctor::locate_with(
                        &home,
                        p,
                        &crate::manifests::install_dirs(&manifest, &self.node_paths),
                    )
                    .is_some()
                });
                info
            })
            .collect()
    }
}

struct KindEntry {
    manifest: Manifest,
    built_in_shell: bool,
    /// ADR-0094: [`Manifest::program_names`], worked out once.
    names: Vec<String>,
    detector: Detector,
    /// ADR-0057: the manifest's `[[ready]]` rules (an empty input box).
    ready: Detector,
    /// ADR-0057: the manifest's `[[typed]]` rules and `input_box` pattern (typed text in the box, nothing else on screen).
    typed: Detector,
    /// ADR-0117: the manifest's `[detection]` timings (none: every reading applies at once).
    timing: agora_adapters::Timing,
}

impl KindEntry {
    /// Builds the kind's detectors: the costly part of registering one (its rules compiled), so it can run off the lock.
    fn new(manifest: Manifest, built_in_shell: bool) -> Self {
        let detector = Detector::new(&manifest);
        let ready = Detector::ready(&manifest);
        let typed = Detector::typed(&manifest);
        let timing = manifest.detection.map(|d| d.timing()).unwrap_or_default();
        Self {
            names: manifest.program_names(),
            manifest,
            built_in_shell,
            detector,
            ready,
            typed,
            timing,
        }
    }
}

/// t-10929: a loaded kind with its detectors already built, so [`Supervisor::register_prepared`] holds the supervisor's lock only
/// to put it in (building the 48 kinds' detectors took 4.6 ms of a release start under the lock).
pub struct PreparedKind {
    entry: KindEntry,
    from_registry: bool,
}

impl PreparedKind {
    /// What [`Supervisor::register_loaded`] registers, by where the description came from.
    pub fn new(loaded: crate::manifests::Loaded) -> Self {
        let from_registry = loaded.source == crate::manifests::Source::Registry;
        let built_in_shell = loaded.source == crate::manifests::Source::BuiltIn
            && loaded.manifest.kind == crate::manifests::SHELL_KIND;
        Self {
            entry: KindEntry::new(loaded.manifest, built_in_shell),
            from_registry,
        }
    }
}

/// What a terminal agent's live screen shows right now (ADR-0057), read when asked rather than from the paced detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenCheck {
    /// What the kind's rules detect on the live bottom of the screen now (`None`: no rule matches).
    pub state: Option<AgentState>,
    /// The `[[ready]]` rules match: the input box is empty and waiting.
    pub ready: bool,
    /// The `[[typed]]` rules match and the input box (`input_box`) holds exactly the text asked about and nothing else (whitespace
    /// ignored, so a wrapped line still counts). Keys someone else typed into the box make it false.
    pub shows: bool,
    /// t-3275: `shows` holds for a box scrolled past its first rows (`[box_scroll]`), whose prompt row is gone, so the kind's state rules
    /// may read no state at all. Only then may Enter follow an unknown state; every other box still needs the idle state.
    pub scrolled: bool,
    /// t-6193: the screen waiting for the person that decided the state (the kind's `[waits]`), if any: a first-run screen or the
    /// tool's own update offer. Nothing is typed into it, and a prompt given up on says which.
    pub waits: Option<agora_adapters::manifest::WaitScreen>,
    /// t-6193: how long the empty box must keep showing before a prompt is typed into it (`[waits] ready_after_ms`); zero for most kinds.
    pub ready_after: Duration,
    /// t-6447: the `[[typed]]` rules match: the input box holds typed text (any, not only the text asked about; a kind's rules leave out
    /// its placeholder and dialogs). Read only when the look was asked about a text, as `shows` is.
    pub holds: bool,
    /// t-6520: how many characters other than whitespace the input box held at this look (0 when it was not read). A count only, for
    /// the node's log of a prompt it typed but did not enter; the text is never kept.
    pub shown: usize,
}

/// An agent driven through an L3 adapter process instead of a terminal.
/// A prompt waiting behind a turn (ADR-0090). `tag` is the caller's, the id of its chat entry.
struct Queued {
    images: Vec<crate::attachments::Image>,
    text: String,
    tag: u64,
}

/// ADR-0090: the outcomes of sends of queued prompts, `(agent, tag, outcome, generation)`, written by the threads that made them.
type SentResults = Arc<Mutex<Vec<(AgentId, u64, SendOutcome, u64)>>>;

/// How the send of a queued prompt ended.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SendOutcome {
    Sent,
    /// t-17766: failed and nobody knows whether the line reached the adapter (`Exited`/`Io` after write).
    NotSent,
    /// t-17018: its line was never written, as the node had let the adapter go: it waits for the next node.
    NotGiven,
    /// t-17766: certainly never written or refused before running (`Busy`, `InputRefused`, `Rpc`, no caller, unmarked, no thread).
    Refused,
    /// ADR-0110: its adapter did not answer within the wait; it may hold the prompt.
    NoAnswer {
        kind: String,
        waited_ms: u64,
    },
}

/// ADR-0090: how long an adapter that reports `idle` but never `working` may take before its `idle` counts as the end of the turn
/// (an `idle` sooner than this after a prompt is the stray one of the turn before).
pub const IDLE_ONLY_GRACE: Duration = Duration::from_secs(3);

/// ADR-0090: whether an adapter agent that reports its turns has one open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Turn {
    #[default]
    Idle,
    /// A prompt was sent (or the adapter began a turn by itself) at `since`. `seen_working`: the adapter has said `working` or
    /// `blocked` since, so an `idle` now ends this turn. `idle_seen`: it said `idle` without that (a stray one, or an adapter that
    /// never says `working`): it counts as the end once [`IDLE_ONLY_GRACE`] has passed. `cancel_by`: the turn was cancelled and is
    /// read as over at that time if the adapter has not said so.
    Busy {
        since: Instant,
        seen_working: bool,
        idle_seen: bool,
        cancel_by: Option<Instant>,
    },
}

/// What [`AdapterRich::route`] decided. The number is the turn's generation.
#[derive(Debug, PartialEq, Eq)]
enum Route {
    Send(u64),
    Queued(usize),
}

/// A prompt that became the turn, with the generation of that turn.
type Next = (Queued, u64);

fn image_files(images: &[crate::attachments::Image]) -> Vec<PathBuf> {
    images.iter().map(|i| i.path.clone()).collect()
}

#[derive(Default)]
struct AdapterRich {
    config: Vec<ConfigOption>,
    commands: Vec<AdapterCommand>,
    turn: Turn,
    /// Counts the turns and the restarts of this adapter. Everything that was started in one turn (a send, a cancel) carries the
    /// generation it began in and is ignored when it comes back to another: a late answer cannot touch a newer turn.
    generation: u64,
    /// ADR-0090 Amendment A: counts the runs of this adapter (a restart, a resume): a switch the user approved for one run is never
    /// applied to another.
    epoch: u64,
    queue: VecDeque<Queued>,
    /// Audit F2020: a waiting prompt that became the turn when a prompt sent at once failed ([`Supervisor::adapter_send_failed`],
    /// outside the tick); the next poll sends it.
    due: Option<Next>,
    /// t-15494: the files of the images the running turn was given as bytes ([`Self::read_images`]).
    images: Vec<PathBuf>,
    /// ADR-0147 Amendment C point 3: a turn began in this run (cleared by a restart or a resume).
    turned: bool,
    /// ADR-0190 Amendment E: the turn the last mesh notice was sent as, and whether the adapter said `working` in it.
    wake: Option<(u64, bool)>,
}

impl AdapterRich {
    /// ADR-0155 slice 2: takes the waiting prompt with `tag` out of the queue, if it still waits there or is due (nothing of it reached the
    /// adapter; the next one waiting follows). One that went out is not taken.
    fn unqueue(&mut self, tag: u64, now: Instant) -> bool {
        if self.due.as_ref().is_some_and(|n| n.0.tag == tag) {
            self.due = self.finish(now);
            return true;
        }
        let before = self.queue.len();
        self.queue.retain(|q| q.tag != tag);
        self.queue.len() != before
    }

    fn busy(&mut self, now: Instant, seen_working: bool) {
        self.generation += 1;
        self.turned = true;
        self.images.clear();
        self.turn = Turn::Busy {
            since: now,
            seen_working,
            idle_seen: false,
            cancel_by: None,
        };
    }

    /// A user's prompt: sent now (the turn becomes busy), or queued behind the turn (also while others wait, to keep their order).
    /// `turns`: the adapter reports its turns; one that does not is never queued for. `tag` runs only for a queued prompt.
    fn route(
        &mut self,
        turns: bool,
        text: &str,
        images: &[crate::attachments::Image],
        now: Instant,
        tag: impl FnOnce(usize) -> u64,
    ) -> Result<Route, SupervisorError> {
        if turns && (self.turn != Turn::Idle || !self.queue.is_empty()) {
            if text.len() > MAX_QUEUED_PROMPT_BYTES {
                return Err(SupervisorError::OptionUnknown("text"));
            }
            if self.queue.len() >= MAX_PROMPT_QUEUE {
                return Err(SupervisorError::QueueFull(MAX_PROMPT_QUEUE));
            }
            let len = self.queue.len() + 1;
            self.queue.push_back(Queued {
                images: images.to_vec(),
                text: text.to_string(),
                tag: tag(len),
            });
            return Ok(Route::Queued(len));
        }
        if turns {
            self.busy(now, false);
            self.images = image_files(images);
        }
        Ok(Route::Send(self.generation))
    }

    /// t-15494 (ADR-0199): the adapter reported `state` with its `reason`. When that ends the running turn with the agent's own answer,
    /// the images of that turn, whose bytes it had: a turn that failed, stopped, was cancelled or says nothing of how it ended
    /// gives none. Asked before [`Self::observe`].
    fn read_images(&mut self, state: AgentState, reason: &str) -> Vec<PathBuf> {
        let answered = state == AgentState::Idle
            && reason.is_empty()
            && matches!(
                self.turn,
                Turn::Busy {
                    seen_working: true,
                    cancel_by: None,
                    ..
                }
            );
        if answered {
            std::mem::take(&mut self.images)
        } else {
            Vec::new()
        }
    }

    /// A notice of the adapter's. One about how a prompt ended (`adapter.turn_…`) leaves the turn's images where they are: with two
    /// prompts in one turn it cannot be told whose it is.
    fn noticed(&mut self, code: &str) {
        if code.starts_with("adapter.turn_") {
            self.images.clear();
        }
    }

    /// The adapter reported a state. Returns the prompt to send next when this ended the turn. `working` or `blocked` marks the
    /// turn as really running; `idle` ends it after that, and without it only once [`IDLE_ONLY_GRACE`] has passed since the prompt
    /// (a stray or repeated `idle` ends nothing and never sends a prompt into a running turn); `done` and `unknown` end it
    /// whatever came before.
    fn observe(&mut self, state: AgentState, now: Instant) -> Option<Next> {
        match state {
            AgentState::Working | AgentState::Blocked => {
                if let Some((turn, began)) = &mut self.wake {
                    *began |= state == AgentState::Working && *turn == self.generation;
                }
                match &mut self.turn {
                    Turn::Busy { seen_working, .. } => *seen_working = true,
                    // The adapter began a turn of its own (a mesh prompt).
                    Turn::Idle => self.busy(now, true),
                }
                None
            }
            AgentState::Idle => match &mut self.turn {
                Turn::Busy {
                    seen_working: true, ..
                } => self.finish(now),
                Turn::Busy {
                    since, idle_seen, ..
                } => {
                    *idle_seen = true;
                    if now.saturating_duration_since(*since) >= IDLE_ONLY_GRACE {
                        self.finish(now)
                    } else {
                        None
                    }
                }
                Turn::Idle => None,
            },
            _ => self.finish(now),
        }
    }

    /// t-17018: the agent was taken up from the holder in `state`, the last it reported. A turn it was in goes on, so what is typed now
    /// waits behind it, until the agent says that it ended or the person stops it ([`Self::cancelled`]). Any other state is not proof that
    /// none runs: the earlier node may have sent a prompt that the agent has not said `working` to yet. So it counts as a turn that ends
    /// once [`IDLE_ONLY_GRACE`] has passed, unless `working` comes. An adapter that does not report its turns (`turns`) has none here
    /// either: nothing would ever end one.
    fn taken_up(&mut self, state: Option<AgentState>, turns: bool, now: Instant) {
        if !turns {
            return;
        }
        if matches!(state, Some(AgentState::Working | AgentState::Blocked)) {
            self.busy(now, true);
        } else {
            self.generation += 1;
            self.turn = Turn::Busy {
                since: now,
                seen_working: false,
                idle_seen: true,
                cancel_by: None,
            };
        }
    }

    /// The turn is over: the next waiting prompt, if any, becomes the turn.
    fn finish(&mut self, now: Instant) -> Option<Next> {
        self.turn = Turn::Idle;
        let next = self.queue.pop_front()?;
        self.busy(now, false);
        self.images = image_files(&next.images);
        Some((next, self.generation))
    }

    /// The outcome of the send of a prompt that became the turn at `generation`. Returns whether it was sent (what its entry shows)
    /// and the prompt to send next. A failed send ends its turn, and only that one: when the generation is no longer the current one
    /// (the adapter restarted, another turn began) the failure changes nothing here.
    fn send_result(&mut self, ok: bool, generation: u64, now: Instant) -> (bool, Option<Next>) {
        if ok {
            return (true, None);
        }
        if generation != self.generation {
            return (false, None);
        }
        self.images.clear();
        let next = match self.turn {
            Turn::Busy {
                seen_working: false,
                ..
            } => self.finish(now),
            _ => None,
        };
        (false, next)
    }

    /// The adapter took `session/cancel` for the turn of `generation`: that turn is read as over at `now + CANCEL_GRACE` if the
    /// adapter has not said so. A cancel that comes back to another turn, or to a restarted adapter, does nothing.
    fn cancelled(&mut self, generation: u64, now: Instant) {
        if generation != self.generation {
            return;
        }
        if let Turn::Busy { cancel_by, .. } = &mut self.turn {
            *cancel_by = Some(now + CANCEL_GRACE);
        }
    }

    /// A turn that ends by a clock: a cancelled one the adapter did not end in time, or one whose adapter only ever says `idle`.
    /// Returns the prompt to send next.
    fn expire(&mut self, now: Instant) -> Option<Next> {
        match self.turn {
            Turn::Busy {
                cancel_by: Some(t), ..
            } if now >= t => self.finish(now),
            Turn::Busy {
                since,
                seen_working: false,
                idle_seen: true,
                ..
            } if now.saturating_duration_since(since) >= IDLE_ONLY_GRACE => self.finish(now),
            _ => None,
        }
    }

    /// The report of a restarted adapter is the only truth: what the old process said is forgotten, so a choice it offered cannot be
    /// used against the new one, and no prompt waits for a turn that ended with the process. Anything still in flight from the old
    /// process is stale from now on (the generation changed).
    fn forget(&mut self) -> Vec<u64> {
        self.config.clear();
        self.commands.clear();
        self.turn = Turn::Idle;
        self.images.clear();
        self.generation += 1;
        self.epoch += 1;
        self.turned = false;
        self.wake = None;
        let due = self.due.take().map(|(q, _)| q.tag);
        due.into_iter()
            .chain(self.queue.drain(..).map(|q| q.tag))
            .collect()
    }
}

/// ADR-0101 (Codex review of PR #1007): how the adapter process that runs now was launched, recorded on every launch path. A decision
/// that depends on confinement (`skip_permissions = confined_only`) reads this, never the node's current sandbox setting: an adapter
/// the holder runs is unconfined by design (`launch_held_adapter` takes none with a sandbox), also after a node that confines agents
/// took it up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Confinement {
    /// Started by the node under a sandbox the platform enforces in full.
    Confined,
    /// Started without a sandbox (or with one the platform cannot enforce in full), or run by the holder.
    Unconfined,
    /// Nothing recorded (no process launched yet): read as not confined.
    #[default]
    Unknown,
}

impl Confinement {
    /// Only a launch recorded as confined counts as confined (an unknown one fails closed).
    pub fn confined(self) -> bool {
        self == Self::Confined
    }
}

/// ADR-0101 and #1009: why the `skip_permissions` policy refuses something that makes a RUNNING agent act without asking, judged by
/// how its process was launched (`forbid`: always, `confined_only`: unless the launch was recorded as confined, an unknown one
/// included), or `None` when it allows it. The one rule for "always" ([`always_by_policy`]) and for a switch of its mode, config
/// option or model (and the approved switch applied later); a start is decided before any process exists, by the confinement it
/// will get (`launch_choice`).
pub fn policy_refusal(policy: SkipPermissions, confinement: Confinement) -> Option<&'static str> {
    policy.refusal(confinement.confined())
}

/// ADR-0101: whether the `skip_permissions` policy lets an agent launched with `confinement` be allowed always (`forbid`: never,
/// `confined_only`: only a launch recorded as confined, `allow`: always), [`policy_refusal`].
pub fn always_by_policy(policy: SkipPermissions, confinement: Confinement) -> bool {
    policy_refusal(policy, confinement).is_none()
}

impl AdapterEntry {
    fn skip_policy(&self, default: SkipPermissions) -> SkipPermissions {
        self.launch.resume_skip_policy.unwrap_or(default)
    }

    /// The prompts that wait and of which nothing reached the adapter, in the order they would go.
    fn waiting(&self) -> Vec<u64> {
        let held = self.settling.as_ref().map(|(next, _)| next);
        held.into_iter()
            .chain(&self.rich.due)
            .map(|(q, _)| q.tag)
            .chain(self.rich.queue.iter().map(|q| q.tag))
            .collect()
    }

    /// Takes the prompt with `tag` from where it waits, if it still does; the next one waiting follows where its turn had come.
    fn unqueue(&mut self, tag: u64, now: Instant) -> bool {
        if self.settling.as_ref().is_some_and(|(n, _)| n.0.tag == tag) {
            self.settling = self.rich.finish(now).map(|next| (next, now + TURN_SETTLE));
            return true;
        }
        self.rich.unqueue(tag, now)
    }

    /// Whether the prompt with `tag` is the next one: it settles or is due.
    fn has_its_turn(&self, tag: u64) -> bool {
        let settling = self.settling.as_ref().map(|(next, _)| next);
        let mut next = settling.into_iter().chain(&self.rich.due);
        next.any(|n| n.0.tag == tag)
    }

    /// The cancel that was to throw `waiting` away is over: what of them waits still may go again.
    fn drop_over(&mut self, waiting: &[u64]) {
        for tag in waiting {
            if let Some(n) = self.dropping.get_mut(tag) {
                *n -= 1;
                if *n == 0 {
                    self.dropping.remove(tag);
                }
            }
        }
    }

    /// Return every waiting prompt, including one held for its settle (P2-16). A restart usually follows an exit that
    /// already returned them. Without that exit the same notice gives dispatch tasks back to the board (t-17689).
    fn forget_turns(&mut self, events: &mut Vec<SupervisorEvent>) {
        // A late cancel has no prompt left to hold in this run.
        self.dropping.clear();
        let mut tags = self.rich.forget();
        tags.extend(self.settling.take().map(|(next, _)| next.0.tag));
        if !tags.is_empty() {
            events.push(SupervisorEvent::PromptsDropped {
                agent: self.agent.id.clone(),
                tags,
            });
        }
    }

    /// ADR-0101: the adapter declared `approval_scopes`: its requests' `scopes` are read, and it never answers a single Allow with a
    /// remembered option.
    fn strict_scopes(&self) -> bool {
        self.capabilities.iter().any(|c| c == "approval_scopes")
    }

    /// ADR-0111: the places the adapter reported it cut an item's text, kept only when it declared `chat.cuts` (an adapter without
    /// it is read as before ADR-0111). Ignored entries are logged once per agent: a stable code and the count, never the text.
    /// Takes the fields it reads (`capabilities`, `cuts_logged`) apart, so it can run while the adapter is borrowed.
    fn reported_cuts(
        capabilities: &[String],
        cuts_logged: &mut bool,
        id: &AgentId,
        cuts: Vec<ReportedCut>,
        ignored: usize,
    ) -> Vec<ReportedCut> {
        if !capabilities.iter().any(|c| c == CHAT_CUTS) {
            return Vec::new();
        }
        if ignored > 0 && !std::mem::replace(cuts_logged, true) {
            crate::log_line!(
                "adapter.cuts_ignored: agent={} ignored={ignored}",
                id.as_str()
            );
        }
        cuts
    }

    /// ADR-0101: the process runs the node's ACP bridge (`<agora> acp-bridge [flags] -- <agent>`, [`Manifest::driver`]; ADR-0154
    /// Amendment A's `--strict-resume` may stand before the `--`). Read from the command it was started with, since every adapter
    /// agent's `agent.level` is `L3Adapter`.
    fn behind_acp_bridge(&self) -> bool {
        self.spec.command.get(1).map(String::as_str) == Some("acp-bridge")
            && self.spec.command.iter().skip(2).any(|a| a == "--")
    }
}

/// ADR-0197 (t-11275): how each agent's jobs get their environment, by the run it belongs to. A launch notes its recipe (`pending`);
/// the run it starts takes it once the node tells that run (`notify_run`), and, while jobs are on, keeps it in the node's data. A run
/// told without one (an agent taken up after a node restart) takes the one kept for that very run, if any, and drops an earlier run's;
/// a run's end drops its own from memory (never from the data: a node that stops lets its held agents go, and the next one takes them
/// up). So a recipe never serves a run it was not made for: a held run's id is its process's birth (ADR-0109), the same at its launch
/// and at every take-up, and never another process's.
#[derive(Default)]
pub(super) struct JobEnvs {
    pending: BTreeMap<AgentId, crate::jobs::env::Recipe>,
    bound: BTreeMap<AgentId, ([u8; 16], crate::jobs::env::Recipe)>,
}

impl JobEnvs {
    pub(super) fn note(&mut self, id: &AgentId, recipe: crate::jobs::env::Recipe) {
        self.pending.insert(id.clone(), recipe);
    }

    /// A launch that failed after noting leaves its recipe pending; it is never bound to a run it was not made for: the next launch of
    /// the agent notes its own over it, and a run told without a launch (a take-up) happens only at a node's start, when nothing is
    /// pending yet.
    /// `store`: the node's data while jobs are on (the recipe kept there and taken from there); `logins`: the node's current login
    /// names for the agent's kind, asked only when a kept recipe is read.
    pub(super) fn told(
        &mut self,
        id: &AgentId,
        run: Option<[u8; 16]>,
        store: Option<&std::path::Path>,
        logins: &dyn Fn() -> Vec<String>,
    ) {
        let Some(run) = run else {
            self.bound.remove(id);
            return;
        };
        if let Some(recipe) = self.pending.remove(id) {
            if let Some(data) = store {
                if let Err(e) = crate::jobs::env::keep(data, id.as_str(), &run, &recipe) {
                    crate::log_line!(
                        "jobs: the recipe of {}'s run was not kept: {:?}",
                        id.as_str(),
                        e.kind()
                    );
                }
            }
            self.bound.insert(id.clone(), (run, recipe));
            return;
        }
        match self.bound.get(id) {
            Some((r, _)) if *r == run => return,
            Some(_) => {
                self.bound.remove(id);
            }
            None => {}
        }
        let Some(data) = store else {
            return;
        };
        match crate::jobs::env::kept(data, id.as_str(), &run, &logins()) {
            Ok(Some(recipe)) => {
                self.bound.insert(id.clone(), (run, recipe));
            }
            Ok(None) => {}
            Err(why) => {
                crate::log_line!("jobs: {}'s kept recipe was not taken: {why:?}", id.as_str());
                crate::jobs::env::forget_kept(data, id.as_str());
            }
        }
    }

    /// t-12146: `id`'s run `run` really ended (a stop, its process's own end; never a node letting its held agents go, which
    /// [`Self::told`] sees alike): its recipe goes from memory and, while jobs are on (`store`), from the node's data; a later run's
    /// recipe stays in both.
    pub(super) fn ended(&mut self, id: &AgentId, run: &[u8; 16], store: Option<&std::path::Path>) {
        if self.bound.get(id).is_some_and(|(r, _)| r == run) {
            self.bound.remove(id);
        }
        if let Some(data) = store {
            crate::jobs::env::forget_kept_of(data, id.as_str(), run);
        }
    }

    /// The agents whose run has a recipe now.
    pub(super) fn bound_agents(&self) -> Vec<String> {
        self.bound.keys().map(|a| a.as_str().to_string()).collect()
    }

    pub(super) fn of(&self, id: &AgentId) -> Option<&crate::jobs::env::Recipe> {
        self.bound.get(id).map(|(_, r)| r)
    }
}

struct AdapterEntry {
    agent: Agent,
    /// ADR-0154 Amendment A: it runs a conversation the person picked (kept in the session ledger, so a later resume loads it or
    /// none).
    picked: bool,
    /// The agent's current state is one it reported itself (see [`Origin`]).
    state_reported: bool,
    run_id: Option<[u8; 16]>,
    /// `None` once a user stop has ended the adapter process.
    adapter: Option<Adapter>,
    session_id: String,
    worktree: PathBuf,
    branch: String,
    running: bool,
    /// What starts the adapter process again, and the checkout its session belongs to. `None` for an agent put back at a node's start
    /// (t-13884): its launch looks for it then ([`spawn_plan::AdapterPlan::start`]), so the start waits for no folder.
    spec: agora_adapters::manifest::AdapterSpec,
    checkout_root: Option<PathBuf>,
    restarts: u32,
    restart_at: Option<Instant>,
    /// What the adapter declared in `initialize` (ADR-0058: `set_mode`, `set_model`).
    capabilities: Vec<String>,
    /// The modes and models the adapter last reported (ADR-0058), checked and bounded.
    options: SessionOptions,
    /// ADR-0090: what the adapter reports beyond modes and models, and the prompts waiting behind its turn.
    rich: AdapterRich,
    /// ADR-0111: the node's log already says this agent's adapter sent `cuts` entries that were ignored (said once per agent).
    cuts_logged: bool,
    /// The agent's own mesh endpoint, passed in `session/start` (`mcp_servers`). Kept across restarts after a crash, as a terminal
    /// agent's is; a stopped agent left the mesh and gets a fresh one when resumed.
    mesh: Option<agora_adapters::inject::Endpoint>,
    /// ADR-0059: the options it was started with (their arguments are already in `spec.command`).
    launch: LaunchChoice,
    /// A selected folder (ADR-0052): its path as its start held it; a restart after a crash holds it again (F1023). `None` for a
    /// worktree the node made.
    folder: Option<PathBuf>,
    /// #933: the generated Git configuration of the adapter process that runs now (ADR-0098), removed when it ends, is stopped or is
    /// replaced by a restart (which writes its own). `None` when it is not confined or nothing runs.
    git_config: Option<crate::gitconfig::LaunchFile>,
    /// ADR-0101: how the adapter process that runs now (or ran last) was launched; set by every launch path.
    confinement: Confinement,
    /// Review of #1103 (B1): what a resumed session said before it answered its start (see `open_session`), read by the next tick
    /// before anything newer.
    replayed: Vec<AdapterEvent>,
    /// P2-16: under a policy that refuses skipping, the first report of the mode (`.0`) or the config options (`.1`) after this launch
    /// has not been judged yet: the agent is being judged, and no prompt is sent to it until it has been ([`first_awaited`]).
    awaiting: (bool, bool),
    /// P2-16: what the node holds in use is refused by its policy and the agent is to be stopped by the next tick (an agent taken up from
    /// the holder, whose recorded mode no report repeats). No prompt is sent meanwhile.
    verdict: Option<SkipVerdict>,
    /// P2-16 (security review of #1244, F1): set when the node stops this run for what it has in use, before its process is ended, so
    /// a prompt call cut off by that end is answered with the refusal (`agent.option_forbidden`), not as a failure.
    refusal: Arc<std::sync::OnceLock<SkipVerdict>>,
    /// P2-16: the queued prompt that became due when a turn ended, held until [`TURN_SETTLE`] has passed, so a report the agent sent in
    /// the same burst as the turn's end (the mode it switched to) is judged first even when it is read by a later tick.
    settling: Option<(Next, Instant)>,
    /// t-17692: the waiting prompts a cancel that is out now throws away, by tag, each with how many such cancels name it. None of them goes
    /// out meanwhile, also when the turn's end is read before the cancel's answer.
    dropping: BTreeMap<u64, u32>,
}

/// P2-16: how long a queued prompt waits after the turn that frees it ends. An adapter writes a turn's end and a report of what it now
/// has in use one line after the other, and the node may read them in two ticks (a pipe hands them over apart); the prompt goes out only
/// after the reports of at least one more tick were judged. A report sent later than this is judged after the prompt went, as any report
/// is judged when it comes.
const TURN_SETTLE: Duration = Duration::from_millis(250);

/// ADR-0094: how often a plain terminal's foreground program is looked at. All of them in the same tick (t-14068): on Windows one look
/// costs a list of the machine's processes, which the terminals of one tick share.
const FOREGROUND_EVERY: Duration = Duration::from_secs(2);
/// ADR-0094: every how many of those rounds a plain terminal nobody watches and that is quiet is looked at (10 s), so the list still learns
/// of an agent started in it without a window open (typed by `agora agent prompt`, the mesh, or in a tab in the background). One
/// `tcgetpgrp` and one short read of the process's name on Unix; on Windows the snapshot is shared by every terminal of the tick.
const FOREGROUND_QUIET_ROUNDS: u64 = 5;

/// t-14068: when a plain terminal's foreground program is looked at. A plain terminal's own state never says that it rests (a quiet `sh`
/// stays `Unknown`), so what counts is whether anything was typed or drawn since the round before: whoever starts a program by hand
/// does both.
#[derive(Default)]
struct FrontLook {
    /// The terminal's counts of screen changes and of input at the last round; `None` before the first look at this process.
    seen: Option<(u64, u64)>,
    /// How many rounds in a row found neither changed.
    quiet: u32,
}

impl FrontLook {
    /// Whether to look in this tick. `round`: the number of the round that is due, `None` between rounds. `read`, called once a round only:
    /// whether the terminal is lively (somebody watches it, a program runs inside, or its state says work), and its two counts.
    fn due(&mut self, round: Option<u64>, read: impl FnOnce() -> (bool, (u64, u64))) -> bool {
        // A new process, or one taken up from the holder, in which a program may run already: at once.
        if self.seen.is_none() {
            self.seen = Some(read().1);
            return true;
        }
        let Some(round) = round else {
            return false;
        };
        let (lively, marks) = read();
        let now = Some(marks);
        self.quiet = if now == self.seen {
            self.quiet.saturating_add(1)
        } else {
            0
        };
        self.seen = now;
        // The first quiet round still looks: a shell may start the program a moment after the round that saw the key.
        lively || self.quiet <= 1 || round % FOREGROUND_QUIET_ROUNDS == 0
    }
}

/// t-13437: a terminal taken up from the holder with no screen, or a blank one, is made one row shorter and gets its own size back a moment later, so its program sees
/// two sizes and draws its screen again. Not sooner than this (20 ms was enough for Codex 0.179 on an idle machine), then once the
/// program wrote something, and at [`NUDGE_LAST`] whatever it did.
const NUDGE_BACK: Duration = Duration::from_millis(250);
const NUDGE_LAST: Duration = Duration::from_secs(1);

/// t-13437: how long an agent's whole screen is blank before the node stops saying what it last knew of its state. Long enough for a
/// program that clears its screen and draws it again, or is suspended for a moment.
pub(super) const BLANK_AFTER: Duration = Duration::from_secs(60);

/// The half of a take-up's nudge still to come: when it began, and the terminal's output count then.
#[derive(Debug, Clone, Copy)]
struct Nudge {
    at: Instant,
    seq: u64,
}

impl Nudge {
    /// Whether the terminal's own size is due now, its output count being `seq`.
    fn back(self, now: Instant, seq: u64) -> bool {
        let since = now.saturating_duration_since(self.at);
        since >= NUDGE_LAST || (since >= NUDGE_BACK && seq != self.seq)
    }

    /// The second resize, at the size the terminal has now: a window may have changed it since.
    fn give_back(terminal: &TerminalHandle) {
        if let Ok(ctl) = terminal.input_handle() {
            let size = terminal.vt_size();
            let _ = ctl.resize(size.cols, size.rows);
        }
    }
}

/// ADR-0118 Amendment D: the longest the restarts of one tick look, all together, for forked sessions' conversations under the
/// supervisor's lock (one directory read per project folder of the kind's sessions; far less on a usual machine). A restart whose look
/// ran out waits for the next tick's.
const FORK_LOOK: Duration = Duration::from_millis(50);

/// The most looks of one restart that may run out, and the longest it waits for its turn to look behind others: then it resumes the
/// agent's own session without an answer.
const FORK_LOOKS: u8 = 5;
const FORK_WAIT: Duration = Duration::from_secs(5);

/// The look of the restart due at `due` for a conversation under the forked `session`; it holds for that restart and session only.
#[derive(Clone)]
struct ForkWait {
    due: Instant,
    session: String,
    since: Instant,
    /// Its looks that ran out of time.
    ran_out: u8,
    /// The answer: whether the session was proved never written.
    missing: Option<bool>,
}

/// What becomes of a terminal agent that ended at once in its own scope once the check of the scopes has answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ScopeDoubt {
    /// It starts again either way, as its restarts allow.
    Restarts,
    /// Its restarts are used up. A no means that it never ran: it starts once more, outside a scope. A yes: it is given up, with this
    /// exit code.
    GivenUp(Option<i32>),
}

/// What a run's session is once its process started (ADR-0060, ADR-0118 Amendment D).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NextSession {
    /// The session it resumed (or started from nothing under its own id) stays its session.
    Kept,
    /// Not a native resume: this one is its session now (a new id the node chose, or none).
    Replaced(Option<String>),
    /// A native resume the node forked: it continues under `session`, which holds the conversation of `from` from its first turn.
    Forked { session: String, from: String },
}

impl NextSession {
    /// Applied once the process started.
    fn apply(self, entry: &mut Entry) {
        match self {
            NextSession::Kept => {}
            NextSession::Replaced(session) => {
                entry.agent.session = session;
                entry.moved = None;
            }
            NextSession::Forked { session, from } => {
                entry.fork = Some((session.clone(), from));
                entry.agent.session = Some(session);
                entry.moved = None;
            }
        }
    }
}

struct Entry {
    agent: Agent,
    /// The agent's current state is one it reported itself (see [`Origin`]).
    state_reported: bool,
    run_id: Option<[u8; 16]>,
    worktree: PathBuf,
    branch: String,
    terminal: Option<TerminalHandle>,
    pacer: Pacer,
    /// ADR-0117: what a screen reading waits for before it changes the state, and the terminal's input count at the last check.
    gate: agora_adapters::Gate,
    inputs_seen: u64,
    /// ADR-0118: the order and rate of the current process's own state reports.
    report_run: ReportRun,
    /// ADR-0161 Amendment B: the tool calls its hooks said are open; none outside `Working`.
    calls: crate::tool_calls::OpenCalls,
    next_check: Instant,
    /// ADR-0094: the kind of the program a person runs by hand in this plain terminal (a `shell` agent), found by its foreground
    /// program's name; its screen rules read the terminal while it runs. Only the node's process lookup sets it.
    inside: Option<String>,
    /// When the foreground program is looked at ([`FOREGROUND_EVERY`]).
    front: FrontLook,
    /// t-13437: since when every check found the whole screen blank ([`BLANK_AFTER`]).
    blank_since: Option<Instant>,
    /// It has been so for [`BLANK_AFTER`], as the last check found it.
    blank: bool,
    /// A terminal taken up from the holder is one row shorter until this is done ([`Nudge`]).
    nudge: Option<Nudge>,
    restarts: u32,
    restart_at: Option<Instant>,
    /// Its last run ended at once in its own scope: whether scopes still work is asked before it starts again.
    scope_doubt: Option<ScopeDoubt>,
    gave_up: bool,
    extras: Extras,
    private_config: Option<PathBuf>,
    /// ADR-0060 Amendment A: the next resume carries the kind's "carry on" message ([`Restore::carry_on`]); said by `restore`, used once.
    carry_on: bool,
    /// The last resume did carry it (read by [`carried_on`](Supervisor::carried_on)).
    carried_on: bool,
    /// When a native resume of this agent's own session last started, until it ended (see `[resume] fresh_argv`).
    native_since: Option<Instant>,
    /// Original node-chosen id and launch time, never restored or inferred from a missing transcript.
    unspoken: Option<(String, Instant)>,
    /// A resume failed at once and the kind has `[resume] fresh_argv`: the next restart starts the session from nothing.
    fresh_next: bool,
    /// ADR-0154: this run continues an earlier conversation the start picked, which exists, so a resume that fails at once never
    /// starts it from nothing (`[resume] fresh_argv`); its restarts resume it, or fail.
    picked: bool,
    /// ADR-0118 Amendment D: the node resumed this agent under an id it chose, `(that id, the id it was resumed from)`. It holds only
    /// while that id is still the agent's session ([`Entry::fork_of`]).
    fork: Option<(String, String)>,
    /// What is known of `fork`'s conversation for the restart that is due.
    fork_wait: Option<ForkWait>,
    /// t-12337: the agent's own tool moved its held conversation in place (Claude Code forks a running session into a new file at a
    /// login change, the rows still naming the launch id): `(the moved id, the held id it moved from)`, from the usage reader's facts
    /// ([`Supervisor::note_moved_sessions`]) or the session ledger. Only a resume of the held id uses it ([`Entry::resume_id`]); the
    /// live run keeps the held id, whatever its hooks report.
    moved: Option<(String, String)>,
    /// t-10311: a run taken up from the holder that the node before launched forked, under this id, from the session the ledger holds,
    /// and ended before it recorded: `(that id, the terminal's launch)`. The run's own report naming it moves the held id there, as
    /// the earlier node's tick would have ([`Supervisor::take_launch_fork`]).
    launch_fork: Option<(String, u64)>,
    /// ADR-0059: the options it was started with (their arguments are in `extras.options`).
    launch: LaunchChoice,
    /// A selected folder (ADR-0052): its path as its start held it. A restart or resume holds it again and starts in it, or not at all
    /// when the path no longer leads to a folder there (F1020, F1021). `None` for a worktree the node made.
    folder: Option<PathBuf>,
    /// ADR-0145: when its current process started (a start, a restart or a resume; never a take-up from the holder), until a prompt
    /// was entered by the startup rule or [`crate::spawn::PROMPT_WAIT`] passed: meanwhile an `AgentPrompt` waits for its ready screen.
    startup: Option<Instant>,
    /// t-15390: the prompts the startup rule refused in one startup window, none entered since: one line in the node's log once that
    /// window is over ([`Supervisor::startup_unsent`]).
    refused: Option<StartupRefused>,
    /// ADR-0145: a prompt is being delivered by the startup rule now; another one meanwhile is refused (`not_ready`).
    startup_prompt: bool,
    /// ADR-0147 Amendment C point 3: a prompt was entered into its current process by the startup rule (or it was taken up from the
    /// holder, long past its start): its first turn has begun.
    entered: bool,
    /// ADR-0147 (review F3): the node is typing a notice of waiting mesh messages into it by the startup rule now, from its first look
    /// until its Enter: a person's `AgentPrompt` waits for it, and a held dispatch prompt is not pasted meanwhile.
    notice_typing: bool,
    /// ADR-0190 Amendment E: whether the last mesh notice typed here began a turn, as far as it is known.
    wake_turn: crate::wake_turn::WakeTurn,
    /// ADR-0147 (verification 3): a person's prompts queued on its input line and not yet entered: no notice begins meanwhile.
    prompts_typing: u32,
    /// t-17908: the prompt typed last, while its text may still stand in the input box.
    left: Option<left_prompt::LeftPrompt>,
}

impl Entry {
    /// t-12337: the moved conversation, while the held id is still the one it moved from.
    fn moved_of_held(&self) -> Option<&str> {
        self.moved
            .as_ref()
            .filter(|(moved, from)| {
                self.agent.session.as_deref() == Some(from.as_str()) && moved != from
            })
            .map(|(moved, _)| moved.as_str())
    }

    /// t-12337 (agent-249's M2): the id a resume of `session` continues: the moved conversation when `session` is the held id it moved
    /// from, else `session` as it is (an earlier conversation the person picked is never replaced).
    fn resume_id(&self, session: Option<String>) -> Option<String> {
        match (self.moved_of_held(), &session) {
            (Some(moved), Some(s)) if self.agent.session.as_deref() == Some(s.as_str()) => {
                Some(moved.to_string())
            }
            _ => session,
        }
    }

    /// ADR-0118 Amendment D: the id its session was forked from, while that session is still the one the node forked.
    fn fork_of(&self) -> Option<&str> {
        self.fork
            .as_ref()
            .filter(|(session, from)| {
                self.agent.session.as_deref() == Some(session.as_str()) && from != session
            })
            .map(|(_, from)| from.as_str())
    }
}

/// t-15390: what is kept of the prompts refused in the startup window that began at `since`, in counts and rule names only.
struct StartupRefused {
    since: Instant,
    times: u32,
    /// How long after `since` the last one was refused, why, and what its last look saw.
    after: Duration,
    reason: &'static str,
    last: Option<ScreenCheck>,
}

/// ADR-0145: how an `AgentPrompt` for an agent is delivered now ([`Supervisor::startup_gate`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupGate {
    /// As always: typed at once (or, for a chat agent, its adapter's).
    Open,
    /// In its startup window, with another prompt being delivered by the rule right now.
    Busy,
    /// In its startup window: delivered by the startup rule; [`Supervisor::startup_done`] must follow.
    Gated,
}

pub struct Supervisor {
    supervise_wake: Option<Arc<crate::wake::SuperviseWake>>,
    cfg: SupervisorConfig,
    kinds: BTreeMap<String, KindEntry>,
    agents: BTreeMap<AgentId, Entry>,
    /// Terminal agents that ended and still owe one last usage read, with their process's start (their terminal is gone by then).
    ended_usage: Vec<(AgentId, Option<std::time::SystemTime>)>,
    next_id: u64,
    /// t-606: the id the next start takes instead of a new one: a pending sign-in's, started again once it is signed in (its id was
    /// given out when the start was first refused, and the ledger keeps it reserved). Taken by that start, whatever its outcome.
    reuse_id: Option<AgentId>,
    /// t-606 step B: the terminals of running terminal sign-ins, by their own id (`signin-agent-N`). Not agents: nothing but the
    /// terminal's stream, its input and its size reaches them ([`Self::sign_in_terminal`]), never a prompt or a task.
    sign_in_terminals: BTreeMap<AgentId, TerminalHandle>,
    /// t-5867: every terminal above and in `agents`, for input and size without this supervisor's lock ([`Self::terminals`]).
    terminals: Arc<crate::terminal::Terminals>,
    hook: Option<LaunchHook>,
    shared_hook: Option<SharedHook>,
    /// ADR-0122 Amendment B decision 5: the probe of a Codex version; without it no such kind gets a skill.
    skills_probe: Option<SkillsProbe>,
    abort_hook: Option<AbortHook>,
    run_hook: Option<RunHook>,
    process_hook: Option<ProcessHook>,
    fork_hook: Option<ForkHook>,
    /// ADR-0047: reached only per agent ([`crate::sandbox::Sandboxes::for_agent`]): an agent's level depends on its project and kind.
    sandbox: crate::sandbox::Sandboxes,
    /// ADR-0084: the secrets this node holds and which kind may receive which.
    credentials: crate::credentials::Credentials,
    /// ADR-0134: the accounts the owner made on this node and the one each kind launches with (`None`: no account store, as in
    /// most tests: every launch keeps the agent's ordinary configuration).
    accounts: Option<crate::accounts::AccountStore>,
    /// ADR-0134 Amendment A: the data folder whose session ledger says which runs started with which account (an account they may
    /// use is never moved under them).
    account_ledger: Option<std::path::PathBuf>,
    /// t-12031: the modes last written for each held terminal's run (its process, run id, modes).
    modes_kept: BTreeMap<AgentId, (u32, [u8; 16], crate::terminal_modes::Kept)>,
    /// ADR-0201: the process a terminal's modes were last written (or could not be) for, and when: it is left alone for a second.
    modes_rest: BTreeMap<AgentId, (u32, Instant)>,
    modes_first: Option<Instant>,
    modes_swept: bool,
    /// t-18809: [`Supervisor::spare_left`].
    left_running: std::collections::BTreeSet<String>,
    /// t-19518: whether an id may be an agent the node's ledger forgot ([`Supervisor::spare_left`]).
    forgotten: Forgotten,
    /// t-574: the account each agent's current launch uses (`""`: none), as [`Self::note_account`] records it; read into [`AgentView`].
    launched_accounts: std::sync::Mutex<BTreeMap<AgentId, String>>,
    /// ADR-0134 decision 4 (M3.10): the account the start being made uses, set and cleared around it by the caller.
    next_account: Option<crate::accounts::AccountChoice>,
    /// ADR-0154: the earlier conversation the start being made continues (the tool's own id, checked by the caller against the kind's
    /// list for the folder), set and cleared around it by the caller.
    next_session: Option<String>,
    next_prompt: Option<String>,
    /// ADR-0134 decision 3 (M3.10): the accounts' statuses a window's list was given.
    account_status: std::sync::Arc<crate::accounts::StatusCache>,
    /// t-577: the confinement level each agent's current launch got, as [`Self::note_level`] records it; read into [`AgentView`].
    launched_levels: std::sync::Mutex<BTreeMap<AgentId, &'static str>>,
    /// ADR-0197 (t-11275): how a job of each agent's current launch gets its environment ([`crate::jobs::env::Recipe`]); in memory only.
    job_env: std::sync::Mutex<JobEnvs>,
    adapters: BTreeMap<AgentId, AdapterEntry>,
    /// ADR-0090: the outcome of sends of queued prompts, made on threads of their own (a hung adapter must not stall the tick): `(agent,
    /// tag, sent)`. The next poll reads them.
    sent: SentResults,
    /// ADR-0057: helper -> the agent that started it.
    parents: BTreeMap<AgentId, AgentId>,
    /// ADR-0170: an agent started under a start grant -> that grant's id and the project it was the grant of (the asking agent's).
    start_grants: BTreeMap<AgentId, (String, String)>,
    /// ADR-0059: the owner's `skip_permissions` policy.
    skip_permissions: SkipPermissions,
    /// ADR-0092 (#1133): the owner's `agents.registry` policy; a registry kind it switches off is neither listed nor started.
    registry: crate::manifests::RegistryPolicy,
    /// The kinds registered from the ACP registry's converted manifests (by origin, not by name).
    registry_kinds: BTreeSet<String>,
    /// ADR-0190 decision 2: host reports whose event this node does not know ([`Supervisor::host_unknown_events`]).
    host_unknown_events: std::sync::atomic::AtomicU64,
    /// #1150: the folder below which a registry kind that starts through a package runner gets an empty working folder of its own
    /// (`runner_folder`); set by the node (`<data>/runner`). `None` refuses such a start.
    runner_root: Option<PathBuf>,
    /// ADR-0079: the terminal holder agents are started through, when this node has one (Unix); `None` runs every agent in the node.
    holder: Option<std::sync::Arc<HolderHub>>,
    /// Agents taken up from the holder whose launch options came from the ledger without their arguments (`set_kept_launch`): their
    /// next process (a restart after a crash) runs without them, so it is not shown with them.
    kept_launch: BTreeSet<AgentId>,
    /// Agents taken up from the holder whose next process (a restart) is given the shared servers and skills kept for them on disk
    /// (`kept_shared_hook`), not new ones: the process the holder kept was given those, and their launch ids came back with it.
    kept_shared: BTreeSet<AgentId>,
    kept_shared_hook: Option<KeptSharedHook>,
    restart_shared_hook: Option<RestartSharedHook>,
    pub(crate) restart_prompt_hook: Option<RestartPromptHook>,
    /// ADR-0064: the record of the worktrees this node makes, and the clean-up's claims; `None` records nothing (tests).
    workspaces: Option<Arc<crate::workspaces::Workspaces>>,
    /// ADR-0210: the machine's pauses: while one covers a project, no agent of it is started or resumed.
    pauses: Arc<crate::pause_run::PauseRun>,
    /// t-5903: starts making their worktree without the lock, counted among the limits (`StartSlot`).
    pending_starts: Arc<std::sync::atomic::AtomicUsize>,
    /// t-6088: stops whose process ending runs without the lock (`Ending`), still open; [`Supervisor::shutdown`] waits for them.
    endings: Arc<std::sync::atomic::AtomicUsize>,
    /// t-6088: the agents whose old process an open `Ending` is still ending: none of them is resumed until it is done. Lock order: this
    /// mutex is taken only for a moment, either under the supervisor's lock (an ending opened in `stop_detached`, `still_ending`, an
    /// ending finished inline by `stop`) or with no lock held (an ending finished after the supervisor was let go), and never held while
    /// the supervisor's lock is waited for: supervisor, then this one, never the reverse.
    ending_agents: Arc<Mutex<BTreeSet<AgentId>>>,
    /// t-5903 (tests): run as a start's worktree begins to be made, without the lock.
    worktree_hook: Option<Arc<dyn Fn() + Send + Sync>>,
    /// t-6088 B (tests): run right after a start's process was spawned, before its put-back, without the lock.
    spawn_hook: Option<Arc<dyn Fn() + Send + Sync>>,
    /// t-6088 B: the agents whose process is started (or being started) without the lock and not yet put in their place: their mesh
    /// connections and reports wait for that. Lock order as `ending_agents`: taken for a moment under the supervisor's lock or with
    /// none, never held while the supervisor's lock is waited for.
    starting_agents: Arc<Mutex<BTreeMap<AgentId, Option<agora_platform::ProcessIdentity>>>>,
    /// ADR-0154 Amendment A: the conversations a start picked and is loading without the lock, by the agent it starts
    /// ([`start::PickMark`]); held as a running agent's are, until the agent is put back or the start is given up.
    picks: Arc<Mutex<BTreeMap<String, AgentId>>>,
    /// t-6088 B: starts spawning their process without the lock just now; [`Supervisor::shutdown`] waits for them.
    spawning: Arc<std::sync::atomic::AtomicUsize>,
    /// t-6088 B3: resumes a stop cancelled while they started ([`Supervisor::cancel_starting`]); their put-back ends the new process.
    cancelled_starts: BTreeSet<AgentId>,
    /// t-6088 B3b: the node's loop starts the restarts the tick plans ([`Supervisor::set_defer_restarts`]); these are the last tick's.
    defer_restarts: bool,
    /// t-15678: the queued prompts not to be sent now ([`Supervisor::hold_prompts`]), by agent and tag.
    held_prompts: std::collections::BTreeSet<(AgentId, u64)>,
    /// t-17018: the file of the prompts that wait, marked before one is sent.
    kept_prompts: Option<Arc<crate::kept_prompts::KeptPrompts>>,
    /// t-13901: the looks at the folders of agents due to restart, and how one is opened (a test gives one that does not answer).
    folder_looks: BTreeMap<AgentId, restart::FolderLook>,
    folder_opener: fn(&Path) -> Result<agora_platform::HeldFolder, SupervisorError>,
    /// t-13863: whether each agent's folder is still its own.
    places: Places,
    /// ADR-0118 Amendment D: until when this tick's restarts may still look for forked sessions' conversations ([`FORK_LOOK`] in all,
    /// from the tick's first look), so a storm of restarts never holds the lock longer than that. `None` before the first.
    fork_look_until: Option<Instant>,
    /// [`FORK_LOOK`]; a test sets its own ([`Supervisor::set_fork_look`]).
    fork_look: Duration,
    /// ADR-0094: when the next round of looks at plain terminals is due, how many there were, and this tick's, when it is one.
    front_next: Instant,
    front_rounds: u64,
    front_round: Option<u64>,
    /// Tests: how many ticks looked at any plain terminal's foreground program (on Windows, each costs one list of all processes).
    #[cfg(test)]
    front_looks: std::collections::BTreeSet<Instant>,
    restarts_due: Vec<restart::RestartStep>,
    /// t-5903: [`Supervisor::shutdown`] ran; a start that made its worktree without the lock meanwhile launches nothing.
    shut_down: bool,
    /// ADR-0196: installed by this node only for the window policy.
    pub(crate) browser: Option<agora_platform::BrowserLauncher>,
    /// ADR-0118: the owner's `agents.self_report = off`: no report token is given and every report is refused.
    self_report_off: bool,
    /// ADR-0213: the owner's `mesh.unasked_tools = messages`.
    unasked_tools: Arc<std::sync::atomic::AtomicBool>,
    unasked_audit: Option<PathBuf>,
    /// ADR-0190 slice 2: the host protocol probes' answers, kept per program file ([`crate::host_probe::Probes`]); warmed on a thread of its
    /// own, never run under this supervisor's lock.
    host_probes: Arc<crate::host_probe::Probes>,
    /// ADR-0118 step 4: the folder of the agents' hooks files (`<data>/hooks`); `None` writes none (tests).
    hooks_root: Option<PathBuf>,
    pub(crate) attachments_data: Option<PathBuf>,
    /// ADR-0197 (t-11275): the data folder whose `jobs/<agent>/` a confined agent may read (its jobs' logs); `None` while this node
    /// runs no jobs.
    pub(crate) jobs_data: Option<PathBuf>,
    /// ADR-0091 step 4: plan windows the agents' status line reporters said, with each agent's kind, waiting for the node's tick
    /// (at most [`MAX_QUOTA_REPORTS`]; the oldest go).
    quota_reports: Vec<QuotaReport>,
}

/// ADR-0091 step 4: one plan window a run's status line reporter said. ADR-0156 implementation note 9: the account the run was launched
/// with is pinned here, when the report arrives (`Some("")` the default login, `Some(id)` a named account; `None` when this node has no
/// record of the run's launch: a run the holder kept through a node restart has the ledger's, ADR-0134 t-6641, and only one from an
/// older node's entry has none), so a later run or restart never moves it.
#[derive(Debug, Clone, PartialEq)]
pub struct QuotaReport {
    /// The agent's kind (never anything the report says).
    pub kind: String,
    pub raw: agora_adapters::usage::QuotaRaw,
    pub account: Option<String>,
}

impl Supervisor {
    /// t-16620: register the node's supervision wakeup signal on `Terminals` and the supervisor so exits and adapter queues wake the loop.
    pub(crate) fn set_exit_wake(&mut self, wake: Arc<crate::wake::SuperviseWake>) {
        self.terminals.set_exit_wake(Arc::clone(&wake));
        for e in self.adapters.values() {
            if let Some(a) = &e.adapter {
                let w = Arc::clone(&wake);
                a.set_on_event(Arc::new(move || w.notify_paced()));
            }
        }
        self.supervise_wake = Some(wake);
    }

    /// t-16620 M2: attach the supervision wakeup callback to an adapter's event queue.
    pub(super) fn attach_adapter_wake(&self, adapter: &Adapter) {
        if let Some(wake) = &self.supervise_wake {
            let w = Arc::clone(wake);
            adapter.set_on_event(Arc::new(move || w.notify_paced()));
        }
    }

    /// t-16620 step 2: earliest time the supervision loop must wake again (capped at `max_wait`).
    /// Takes `entry.next_check`, `entry.restart_at`, `entry.nudge`, `front_next` (if any shell runs),
    /// and adapter `restart_at` / `settling` / queued prompts into account.
    /// Any deadline already due (still waiting on a late holder, scopes, folder check, fork look, or missing kind)
    /// waits `TICK` (100 ms), and the result has a `MIN_WAKE_GAP` floor so no field can ever spin the loop.
    pub(crate) fn next_wait(&self, now: Instant, max_wait: Duration) -> Duration {
        let busy_cap = Duration::from_millis(100);
        let due_wait = |at: Instant| {
            let d = at.saturating_duration_since(now);
            if d.is_zero() {
                busy_cap
            } else {
                d
            }
        };
        let mut wait = max_wait;
        let mut any_shell = false;
        for entry in self.agents.values() {
            if let Some(at) = entry.restart_at {
                wait = wait.min(due_wait(at));
            }
            if entry.nudge.is_some() {
                wait = wait.min(busy_cap);
            }
            if entry.terminal.is_some() {
                if entry.agent.kind == crate::manifests::SHELL_KIND {
                    any_shell = true;
                }
                wait = wait.min(due_wait(entry.next_check));
            }
        }
        if any_shell {
            wait = wait.min(due_wait(self.front_next));
        }
        for e in self.adapters.values() {
            if let Some(at) = e.restart_at {
                wait = wait.min(due_wait(at));
            }
            if e.settling.is_some() || e.rich.due.is_some() || !e.rich.queue.is_empty() {
                wait = wait.min(busy_cap);
            }
        }
        if !self
            .sent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
        {
            wait = wait.min(busy_cap);
        }
        wait.max(crate::wake::MIN_WAKE_GAP.min(max_wait))
    }
    pub fn new(cfg: SupervisorConfig) -> Self {
        // Whether agents can have scopes of their own is learned off the start path, before the first start.
        agora_platform::prepare_own_scopes();
        let places = Places::new(cfg.node.as_str(), None);
        Self {
            supervise_wake: None,
            shared_hook: None,
            skills_probe: None,
            cfg,
            kinds: BTreeMap::new(),
            agents: BTreeMap::new(),
            ended_usage: Vec::new(),
            next_id: 1,
            reuse_id: None,
            sign_in_terminals: BTreeMap::new(),
            terminals: Arc::default(),
            hook: None,
            abort_hook: None,
            run_hook: None,
            process_hook: None,
            fork_hook: None,
            sandbox: Default::default(),
            credentials: Default::default(),
            accounts: None,
            account_ledger: None,
            modes_kept: BTreeMap::new(),
            modes_rest: BTreeMap::new(),
            modes_first: None,
            modes_swept: false,
            left_running: std::collections::BTreeSet::new(),
            forgotten: Arc::new(|_| false),
            launched_accounts: std::sync::Mutex::default(),
            next_account: None,
            next_session: None,
            next_prompt: None,
            account_status: std::sync::Arc::default(),
            launched_levels: std::sync::Mutex::default(),
            job_env: std::sync::Mutex::default(),
            adapters: BTreeMap::new(),
            sent: Arc::default(),
            parents: BTreeMap::new(),
            start_grants: BTreeMap::new(),
            skip_permissions: SkipPermissions::default(),
            registry: crate::manifests::RegistryPolicy::default(),
            registry_kinds: BTreeSet::new(),
            host_unknown_events: std::sync::atomic::AtomicU64::new(0),
            runner_root: None,
            holder: None,
            kept_launch: BTreeSet::new(),
            kept_shared: BTreeSet::new(),
            kept_shared_hook: None,
            restart_shared_hook: None,
            restart_prompt_hook: None,
            workspaces: None,
            pauses: Arc::default(),
            pending_starts: Arc::default(),
            endings: Arc::default(),
            ending_agents: Arc::default(),
            worktree_hook: None,
            spawn_hook: None,
            starting_agents: Arc::default(),
            picks: Arc::default(),
            spawning: Arc::default(),
            cancelled_starts: BTreeSet::new(),
            defer_restarts: false,
            held_prompts: Default::default(),
            kept_prompts: None,
            folder_looks: BTreeMap::new(),
            folder_opener: |p| held_again(None, p),
            places,
            fork_look_until: None,
            fork_look: FORK_LOOK,
            front_next: Instant::now(),
            front_rounds: 0,
            front_round: None,
            #[cfg(test)]
            front_looks: Default::default(),
            restarts_due: Vec::new(),
            shut_down: false,
            browser: None,
            self_report_off: false,
            unasked_tools: Arc::default(),
            unasked_audit: None,
            host_probes: Arc::default(),
            hooks_root: None,
            attachments_data: None,
            jobs_data: None,
            quota_reports: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod refused_place_tests {
    use super::*;
    use std::path::PathBuf;

    fn rel(parts: &[&str]) -> String {
        parts
            .iter()
            .collect::<PathBuf>()
            .to_string_lossy()
            .into_owned()
    }

    /// t-12416 (agent-305's M1-M3): where a refusal's item lies for the agent, against its own folder alone. That folder; a folder
    /// inside it as a relative path, a file as its folder; anything outside it with no path; a name's hidden characters made visible
    /// and a long one cut.
    #[test]
    fn a_refused_item_is_placed_against_the_agents_folder() {
        let wt = std::env::temp_dir().join("agora-t12416").join("repo");
        let own = Some(wt.as_path());
        assert_eq!(RefusedPlace::of(&wt, false, own), RefusedPlace::Folder);
        assert_eq!(
            RefusedPlace::of(&wt.join("vendor").join("locked"), false, own),
            RefusedPlace::Inside(rel(&["vendor", "locked"]))
        );
        assert_eq!(
            RefusedPlace::of(&wt.join("vendor").join("a.txt"), true, own),
            RefusedPlace::Inside("vendor".into())
        );
        assert_eq!(
            RefusedPlace::of(&wt.join("a.txt"), true, own),
            RefusedPlace::Folder
        );
        assert_eq!(
            RefusedPlace::of(&std::env::temp_dir().join("accounts"), false, own),
            RefusedPlace::Elsewhere
        );
        assert_eq!(RefusedPlace::of(&wt, false, None), RefusedPlace::Elsewhere);
        // A name from the repository is untrusted: a bidi override and a control character are shown, never acted on.
        let RefusedPlace::Inside(odd) = RefusedPlace::of(&wt.join("a\u{202e}b\u{7}c"), false, own)
        else {
            panic!("inside")
        };
        assert_eq!(odd, r"a\u{202e}b\u{7}c");
        let RefusedPlace::Inside(long) = RefusedPlace::of(&wt.join("x".repeat(400)), false, own)
        else {
            panic!("inside")
        };
        assert_eq!(long.chars().count(), REFUSED_PATH_MAX);
        assert!(long.ends_with('\u{2026}'));
        // A log line that prints it names only where.
        assert_eq!(
            format!("{:?}", RefusedPlace::Inside("secret-name".into())),
            "inside"
        );
    }

    /// agent-305's M1: the account's folder is one the agent may write (`grant_account` puts it in `write` and `reopen`), but it is
    /// not the agent's own: a refusal there, or below it, is `elsewhere` with no path.
    #[test]
    fn a_refusal_in_the_account_folder_is_elsewhere_with_no_path() {
        let base = std::env::temp_dir().join("agora-t12416");
        let wt = base.join("repo");
        let account = base.join("accounts").join("k");
        let mut profile = agora_platform::Sandbox {
            write: vec![wt.clone()],
            reopen: vec![wt.clone()],
            ..Default::default()
        };
        let launch: config::AccountLaunch = ("k".into(), account.clone(), "work".into());
        config::grant_account(&mut profile, Some(&launch));
        assert!(
            profile.reopen.contains(&account),
            "the account folder is one the agent writes"
        );
        for item in [account.clone(), account.join("settings")] {
            assert_eq!(
                RefusedPlace::of(&item, false, Some(wt.as_path())),
                RefusedPlace::Elsewhere,
                "{item:?}"
            );
        }
        assert_eq!(
            RefusedPlace::of(&account.join("token.json"), true, Some(wt.as_path())),
            RefusedPlace::Elsewhere
        );
    }

    /// The refusal's parameters: `where` always, `path` only inside the agent's folder.
    #[test]
    fn prompt_error_refused_names_only_certain_pre_delivery_errors() {
        let rpc = |data| HostError::Rpc { code: -32000, data };
        assert!(prompt_error_refused(&HostError::Busy, false));
        assert!(prompt_error_refused(&HostError::Exited, true));
        assert!(!prompt_error_refused(&HostError::Exited, false));
        assert!(!prompt_error_refused(&HostError::Timeout, false));
        assert!(!prompt_error_refused(
            &HostError::Io(std::io::Error::other("broken")),
            false
        ));
        assert!(prompt_error_refused(
            &rpc(Some(serde_json::json!({"code": "adapter.busy"}))),
            false
        ));
        assert!(prompt_error_refused(
            &rpc(Some(
                serde_json::json!({"code": "adapter.image_unavailable"})
            )),
            false
        ));
        assert!(prompt_error_refused(
            &rpc(Some(serde_json::json!({
                "code": "adapter.agent_exited",
                "params": {"stage": "start"}
            }))),
            false
        ));
        assert!(!prompt_error_refused(
            &rpc(Some(serde_json::json!({
                "code": "adapter.agent_exited",
                "params": {"stage": "turn"}
            }))),
            false
        ));
        assert!(!prompt_error_refused(
            &rpc(Some(serde_json::json!({"code": "adapter.other"}))),
            false
        ));
        assert!(!prompt_error_refused(&rpc(None), false));
    }

    #[test]
    fn a_refusal_sends_where_and_a_path_only_from_inside() {
        let params = |place: RefusedPlace| {
            let e =
                SupervisorError::SandboxRefusedAt("k".into(), "worktree", "label_failed", place)
                    .to_protocol();
            (
                e.params.get("where").map(|v| format!("{v:?}")),
                e.params.get("path").map(|v| format!("{v:?}")),
                e.params.get("reason").map(|v| format!("{v:?}")),
            )
        };
        let (w, p, r) = params(RefusedPlace::Inside("vendor".into()));
        assert!(
            w.unwrap().contains("inside")
                && p.unwrap().contains("vendor")
                && r.unwrap().contains("label_failed")
        );
        for place in [RefusedPlace::Folder, RefusedPlace::Elsewhere] {
            let (w, p, _) = params(place.clone());
            assert!(w.unwrap().contains(place.word()));
            assert_eq!(p, None);
        }
    }
}
