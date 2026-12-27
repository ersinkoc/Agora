//! ADR-0147: an idle agent is told when mesh messages wait for it. The broker counts what each run was not handed of its inbox
//! (`agora_mesh::broker::Mesh::unread`); this module decides, from that and what the supervision loop sees, when an agent between turns
//! gets the node's fixed notice, and keeps the bounds: one notice in flight per run, a grace before the first, a repeat only for new
//! messages or after [`Timing::repeat`], and at most one try per [`Timing::retry`]. Plain data and a clock; the delivery itself is
//! [`deliver`], on a thread of its own.
//!
//! The node's notice is one fixed line ([`text`]), with no count (t-2542). Sender identities and message content stay in the inbox.

use std::collections::{BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agora_core::{AgentId, AgentState};
use agora_mesh::broker::Unread;

use crate::spawn::StartupRefusal;
use crate::supervisor::{ScreenCheck, Supervisor};

/// How long the oldest unread message waits before the first notice, so a quick exchange is not interrupted.
pub const GRACE: Duration = Duration::from_secs(20);
/// How long after a notice another one goes to the same run when no message arrived since.
pub const REPEAT: Duration = Duration::from_secs(5 * 60);
/// The shortest time between two tries for one run, whatever their outcome (a terminal agent's screen that was not ready is tried
/// again at a later idle moment, never more than once a minute).
pub const RETRY: Duration = Duration::from_secs(60);
/// ADR-0167: the most standby wakes one run gets in [`STANDBY_WINDOW`] (two enrolled agents answering each other would otherwise
/// wake each other once a minute forever, with no person in the loop).
/// The number while `mesh.wakes_per_hour` is not written; also the most while the agent's plan is nearly or fully used, whatever is
/// written ([`hour_budget`]).
pub const STANDBY_BUDGET: usize = 20;
/// t-15546: what node policy `mesh.wakes_per_hour` may say.
pub const WAKES_PER_HOUR: std::ops::RangeInclusive<usize> = 1..=60;
pub const STANDBY_WINDOW: Duration = Duration::from_secs(60 * 60);
/// ADR-0167 Amendment A: a terminal agent is woken only when no input reached its terminal for this long (the node's own typing
/// included), so a person who just typed or just pressed Enter there is never interrupted.
/// The time while `mesh.wake_quiet` is not written.
pub const QUIET: Duration = Duration::from_secs(120);
/// t-15546: what node policy `mesh.wake_quiet` may say.
pub const WAKE_QUIET: std::ops::RangeInclusive<Duration> =
    Duration::from_secs(30)..=Duration::from_secs(60 * 60);

/// Node policy `mesh.wake_quiet`: whole seconds, minutes or hours (`90s`, `5m`, `1h`) within [`WAKE_QUIET`]; `None` for anything else.
pub fn parse_wake_quiet(value: &str) -> Option<Duration> {
    let (n, unit) = [("s", 1), ("m", 60), ("h", 3600)]
        .into_iter()
        .find_map(|(suffix, unit)| Some((value.strip_suffix(suffix)?, unit)))?;
    let quiet = Duration::from_secs(whole(n)?.checked_mul(unit)?);
    WAKE_QUIET.contains(&quiet).then_some(quiet)
}

/// Node policy `mesh.wakes_per_hour`: a whole number within [`WAKES_PER_HOUR`]; `None` for anything else.
pub fn parse_wakes_per_hour(value: &str) -> Option<usize> {
    let wakes = usize::try_from(whole(value)?).ok()?;
    WAKES_PER_HOUR.contains(&wakes).then_some(wakes)
}

/// Digits only (`parse` alone would take `+5`).
fn whole(n: &str) -> Option<u64> {
    n.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| n.parse().ok())?
}
/// t-15534 (ADR-0167 Amendment E): after a standby wake (or the `leader` hook's line) reached a run, the same newest item still unread
/// is told again once after the first of these, a last time the second after that, and then never: a newer item starts anew.
pub const STANDBY_AGAIN: [Duration; 2] = [
    Duration::from_secs(30 * 60),
    Duration::from_secs(2 * 60 * 60),
];
/// t-15534: a telling again that any guard held this long past its time is dropped, with the one after it: an agent is never woken
/// days later for an old message.
pub const STANDBY_AGAIN_DROP: Duration = Duration::from_secs(24 * 60 * 60);
/// The audit file in the node's data folder, and the size past which it is moved aside (`.1`, replacing an older one).
pub const AUDIT_FILE: &str = "mesh-notices.log";
/// t-6413: the plan windows' numbers last sent, in the node's data folder, so a node's restart keeps the resume for mail's plan gate
/// closed until a reading says otherwise (one line per window: kind, percent, reset time, when it was kept; owner-only).
pub const PLAN_FILE: &str = "plan-windows";
/// t-6413: how long a kept window with no reset time still counts after a restart.
const PLAN_KEPT_WITHOUT_RESET_MS: u64 = 60 * 60 * 1000;
/// t-6472 (F2692): the most of [`PLAN_FILE`] read (64 lines are far less).
const PLAN_FILE_MAX: u64 = 64 * 1024;
/// t-15855: the most plan readings kept for a flow's give; past it the one read longest ago goes.
const MAX_PLAN_READINGS: usize = 256;
const AUDIT_MAX_BYTES: u64 = 1024 * 1024;

/// Node policy `mesh.tell_idle`. ADR-0147 Amendment C: off unless the owner turns it on; the window's unread count is the signal for
/// the agents people work in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum TellIdle {
    #[default]
    Off,
    /// Every agent kind.
    All,
    /// Only these kinds.
    Kinds(BTreeSet<String>),
}

impl TellIdle {
    /// The policy value: `true`/`on`, `false`/`off`, or a list of kinds (`"claude-code, codex"`). `None` for anything else (a name
    /// that is not a kind's word, an empty list), which the caller reads as off.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "true" | "on" => return Some(Self::All),
            "false" | "off" => return Some(Self::Off),
            _ => {}
        }
        let kinds: BTreeSet<String> = value
            .split(',')
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .map(str::to_string)
            .collect();
        let word = |k: &String| {
            k.len() <= 64
                && k.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        };
        (!kinds.is_empty() && kinds.iter().all(word)).then_some(Self::Kinds(kinds))
    }

    pub fn covers(&self, kind: &str) -> bool {
        match self {
            Self::Off => false,
            Self::All => true,
            Self::Kinds(k) => k.contains(kind),
        }
    }

    /// For `agora doctor`: `on`, `off`, or the kinds, comma-separated.
    pub fn shown(&self) -> String {
        match self {
            Self::Off => "off".into(),
            Self::All => "on".into(),
            Self::Kinds(k) => k.iter().cloned().collect::<Vec<_>>().join(", "),
        }
    }
}

/// ADR-0167 Amendment A: node policy `mesh.wake_terminal`, the owner's consent to wake this machine's terminal agents without a
/// per-run enrollment: `off`, `leader` (items addressed to the agent by its project's bound leader) or `any` (any item addressed to
/// it). Read as `off` until the node sets it; the policy file's default is `leader`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WakeTerminal {
    #[default]
    Off,
    Leader,
    Any,
}

impl WakeTerminal {
    /// The policy value; `None` for anything else, which the caller reads as off.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "off" | "false" => Some(Self::Off),
            "leader" => Some(Self::Leader),
            "any" => Some(Self::Any),
            _ => None,
        }
    }

    /// For `agora doctor` and the log: the policy's own word.
    pub fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Leader => "leader",
            Self::Any => "any",
        }
    }
}

/// How a notice reaches an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// An ACP or adapter agent: an ordinary prompt between turns, as `AgentPrompt` sends.
    Structured,
    /// A terminal agent of a kind with `[[ready]]` and `[[typed]]` rules: typed by ADR-0145's startup rule.
    Terminal,
    /// ADR-0190 decision 3 (slice 4): a terminal agent started in host mode: told by a `notifications/agora/unread` its host
    /// acknowledges, never typed into. The owner's consent, the quiet time and the budget are a terminal agent's.
    Host,
}

impl Route {
    /// Whether the route reaches a terminal agent (typed, or through its host): the consent, quiet time and leader rules of a
    /// terminal agent hold for it.
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Terminal | Self::Host)
    }
}

/// What became of a notice, as the audit records it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Typed into a terminal agent and entered.
    Typed,
    /// t-2542: the terminal agent's box already held exactly the notice (typed by an earlier try that got no Enter), so only its
    /// Enter was sent.
    Confirmed,
    /// Sent to a structured agent as a prompt.
    Sent,
    /// Not delivered, and why (t-2311); tried again at the next idle moment, as any skip.
    Skipped(Skip),
    /// ADR-0175 decision 1 (t-6330): said by the agent's own hook: its fixed line added to the model's context, or a stop blocked with
    /// it.
    Hook(crate::hook_mail::Say),
    /// t-6331: the run stood by in its `Stop` hook: parked, or how it ended and after how many seconds (a stand that ended with an
    /// item logs its block as [`Self::Hook`] too).
    Stand(Option<(crate::hook_mail::StandEnd, u64)>),
    /// t-6331: a stand the run's own hook asked for was refused before it parked, and why.
    StandRefused(&'static str),
    /// ADR-0190 decision 3 (slice 4): what became of a host-mode run's wake (audited as `host_notice`).
    Host(HostOutcome),
}

/// ADR-0190 decision 3 (slice 4): what became of a host-mode run's wake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostOutcome {
    /// The host took it (`accepted: true`), whether it started a turn for it, and its reason word (ADR-0190 decision 3).
    Accepted {
        turn_started: bool,
        reason: crate::host_notice::Reason,
    },
    /// The host answered without taking it, and why (`busy`, `approval_pending`, `disabled`, `rate_limited`).
    Declined(crate::host_notice::Reason),
    /// A connection of the run wrote it, and neither it nor its one retry was acknowledged in time.
    Unanswered,
    /// No connection of the run took it: nothing reached the host.
    NoReader,
    /// `unread: 0` after the run read its mail: not a wake, never acknowledged, never counted.
    Cleared,
}

impl HostOutcome {
    /// The words of the `host_notice` audit line (t-11064): `accepted turn_started` (the host took it and started a turn),
    /// `accepted not_started reason=<word>` (the host took it and started no turn, with its reason word), the host's reason
    /// word when it declined, `unreached`, or `cleared`.
    pub fn words(self) -> String {
        match self {
            Self::Accepted {
                turn_started: true, ..
            } => "accepted turn_started".to_owned(),
            Self::Accepted {
                turn_started: false,
                reason,
            } => format!("accepted not_started reason={}", reason.word()),
            Self::Declined(reason) => reason.word().to_owned(),
            Self::Unanswered | Self::NoReader => "unreached".to_owned(),
            Self::Cleared => "cleared".to_owned(),
        }
    }
}

/// Why a notice was not delivered, as the audit records it (`skipped reason=<word>`, t-2311). The screen's part is the rule's last look
/// (`state=` the detected state, `ready=` the `[[ready]]` rules, `shows=` the `[[typed]]` rules and the box holding just the notice);
/// never any text of the screen or of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    /// `busy`: a prompt is being typed into the terminal agent, or it is in its startup window: no look was taken.
    Busy,
    /// `not_ready`: the screen was not idle with the kind's empty input box; nothing was typed.
    NotReady(Option<ScreenCheck>),
    /// A known input box still holds text. Audit only; the wake reason stays `not_ready`.
    OccupiedBox,
    /// `typed`: typed, but the box never showed exactly the notice under the kind's `[[typed]]` rules: no Enter, so the text stays in
    /// the box (and the box is not empty for the next try).
    Typed(Option<ScreenCheck>),
    /// `gone`: the agent ended, or its terminal went away.
    Gone,
    /// `narrow`: the kind's box reads one line and the notice is longer than it has room for (review F2); nothing was typed.
    Narrow,
    /// `in_turn`: a structured agent not between turns (a notice is never queued behind one).
    InTurn,
    /// `failed`: the adapter refused the prompt or did not take it.
    Failed,
    /// `fault`: the delivery's thread did not start or panicked.
    Fault,
    /// `consent` (ADR-0167): a standby wake whose run ended or is no longer enrolled when it was about to be sent; nothing sent.
    Consent,
    /// `budget` (ADR-0167): the run had its [`STANDBY_BUDGET`] standby wakes this hour; noted once, nothing sent until the hour rolls.
    Budget,
    /// `input` (ADR-0167 Amendment A): input reached the terminal within [`QUIET`] when the wake was about to be typed; nothing typed.
    Input,
    /// `no_leader` (t-6321): under `mesh.wake_terminal = leader`, direct items wait but this node knows no bound leader for the run's
    /// project, so none of them can wake it; noted once per newest item.
    NoLeader,
    /// ADR-0180: no first turn on a fresh run.
    FirstTurn,
}

impl Skip {
    /// The skip's word (`skipped reason=<word>`), also the reason a sender is told its items wait (ADR-0175 decision 6).
    pub fn word(self) -> &'static str {
        match self {
            Self::Busy => "busy",
            Self::NotReady(_) | Self::OccupiedBox => "not_ready",
            Self::Typed(_) => "typed",
            Self::Gone => "gone",
            Self::Narrow => "narrow",
            Self::InTurn => "in_turn",
            Self::Failed => "failed",
            Self::Fault => "fault",
            Self::Consent => "consent",
            Self::Budget => "budget",
            Self::Input => "input",
            Self::NoLeader => "no_leader",
            Self::FirstTurn => "first_turn",
        }
    }

    fn from_refusal(refusal: StartupRefusal, seen: Option<ScreenCheck>) -> Self {
        match refusal {
            // t-6193: a screen that waits for the person is not ready for a notice either; the look says what it showed. t-6447: a
            // notice is never refused as `BoxNotEmpty` (only a person's prompt in the startup window is); were it, it is not ready.
            StartupRefusal::NotReady | StartupRefusal::Waits(_) | StartupRefusal::BoxNotEmpty => {
                Self::NotReady(seen)
            }
            StartupRefusal::Typed => Self::Typed(seen),
            StartupRefusal::Gone => Self::Gone,
            StartupRefusal::Narrow => Self::Narrow,
        }
    }
}

/// ADR-0175 decision 6 (t-6332): a route's word in a sender's notice: `typed` (a terminal agent), `prompt` (a structured one), `none`.
fn route_word(route: Option<Route>) -> &'static str {
    match route {
        Some(Route::Terminal) => "typed",
        Some(Route::Structured) => "prompt",
        Some(Route::Host) => "host",
        None => "none",
    }
}

fn state_word(state: Option<AgentState>) -> &'static str {
    match state {
        Some(AgentState::Working) => "working",
        Some(AgentState::Blocked) => "blocked",
        Some(AgentState::Idle) => "idle",
        Some(AgentState::Done) => "done",
        Some(AgentState::Unknown) => "unknown",
        None => "none",
    }
}

fn yes_no(b: bool) -> &'static str {
    if b {
        "yes"
    } else {
        "no"
    }
}

impl Outcome {
    /// The outcome's words on its audit line: `typed`, `sent`, or `skipped reason=<word>` with what the last look saw.
    pub fn words(self) -> String {
        let (reason, seen) = match self {
            Self::Typed => return "typed".into(),
            Self::Confirmed => return "confirmed".into(),
            Self::Sent => return "sent".into(),
            Self::Hook(say) => return format!("hook_{}", say.word()),
            Self::Stand(None) => return "stand parked".into(),
            Self::Stand(Some((end, secs))) => {
                return format!("stand ended={} secs={secs}", end.word())
            }
            Self::StandRefused(word) => return format!("stand refused={word}"),
            Self::Host(host) => return host.words(),
            Self::Skipped(Skip::Busy) => ("busy", None),
            Self::Skipped(Skip::NotReady(c)) => (
                "not_ready",
                c.map(|c| format!(" state={} ready={}", state_word(c.state), yes_no(c.ready))),
            ),
            Self::Skipped(Skip::OccupiedBox) => (
                "not_ready",
                Some(" state=idle ready=no box=occupied".into()),
            ),
            Self::Skipped(Skip::Typed(c)) => (
                "typed",
                c.map(|c| format!(" state={} shows={}", state_word(c.state), yes_no(c.shows))),
            ),
            Self::Skipped(Skip::Gone) => ("gone", None),
            Self::Skipped(Skip::Narrow) => ("narrow", None),
            Self::Skipped(Skip::InTurn) => ("in_turn", None),
            Self::Skipped(Skip::Failed) => ("failed", None),
            Self::Skipped(Skip::Fault) => ("fault", None),
            Self::Skipped(Skip::Consent) => ("consent", None),
            Self::Skipped(Skip::Budget) => ("budget", None),
            Self::Skipped(Skip::Input) => ("input", None),
            Self::Skipped(Skip::NoLeader) => ("no_leader", None),
            Self::Skipped(Skip::FirstTurn) => ("first_turn", None),
        };
        format!("skipped reason={reason}{}", seen.unwrap_or_default())
    }
}

/// ADR-0147's fixed English notice for both delivery paths. t-2542: it carries no count, so a notice left in a box by an earlier try
/// is the same text as every later one, and gets its Enter ([`crate::spawn::confirm_by_rule_seen`]).
fn text() -> String {
    format!(
        "[{}] New messages are waiting in your inbox. Read them with the agora-mesh inbox tool.",
        agora_core::brand::NAME
    )
}

/// The same notice for an input box that reads one line only and has no room for [`text`] now ([`crate::supervisor::Supervisor::box_room`]).
/// Fixed too, so one left in a box is known again whatever width the next try finds.
fn short_text() -> String {
    format!("[{}] Read your agora-mesh inbox.", agora_core::brand::NAME)
}

/// One running agent as the supervision loop saw it, for [`Notices::tick`].
#[derive(Debug, Clone)]
pub struct Seen {
    pub id: AgentId,
    pub run: Option<[u8; 16]>,
    pub kind: String,
    pub state: AgentState,
    /// How a notice would reach it (`None`: it takes none).
    pub route: Option<Route>,
    /// In its startup window (ADR-0145).
    pub starting: bool,
    /// In an `inbox_wait` now.
    pub waiting: bool,
    pub unread: Option<Unread>,
    /// ADR-0147 Amendment C point 2: another agent started it (`agent_start`, ADR-0057: it has a parent), or it runs a task a dispatch
    /// claimed for it. Any other agent a person started (a window's start, the terminal client, `agora agent start`) is never told: a
    /// person may sit at its prompt.
    pub helper: bool,
    /// Amendment C point 3: a first prompt was entered into its current process (ADR-0145's startup rule). With a Working state seen
    /// in the run, this marks a first turn begun; no notice comes before it is over.
    pub turned: bool,
    /// ADR-0180: the project's bound leader is known, and the direct mail is filtered to it. Amendment A: a fresh start counts too.
    pub leader_known: bool,
    /// Direct count and newest number before filtering to the leader.
    pub direct_before_filter: Option<(usize, u64)>,
    /// ADR-0167: the owner enrolled this run in standby (`crate::mesh_standby`). A structured agent so enrolled is woken for messages
    /// addressed to it alone, whatever `mesh.tell_idle` says; Amendment A: a terminal agent too.
    pub enrolled: bool,
    /// ADR-0167 Amendment A: the machine's `mesh.wake_terminal` covers this terminal agent's run (not declined by the owner for the
    /// run). Its `unread`'s direct view then holds only what the policy wakes it for (under `leader`, the leader's items).
    pub machine: bool,
    /// ADR-0167 Amendment A: when input last reached its terminal (`None`: none since the node took it up).
    pub input_at: Option<Instant>,
    /// t-6321: under `mesh.wake_terminal = leader`, the direct items waiting for this covered run (count, newest) while this node knows
    /// no bound leader for its project: nothing can wake it for them, and that is said once per newest item (`skipped
    /// reason=no_leader`), never left silent.
    pub no_leader: Option<(usize, u64)>,
}

/// A notice to deliver now; in flight until [`Notices::finished`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    /// ADR-0167: a standby wake (the run is woken because the owner enrolled it, not by `mesh.tell_idle`): its run and consent are
    /// checked again right before it is sent, and a sent one counts against the run's budget.
    pub standby: bool,
    pub before_first_turn: bool,
    pub agent: AgentId,
    pub run: Option<[u8; 16]>,
    pub text: String,
    pub count: usize,
    pub newest: u64,
    pub route: Route,
    /// t-15534: 1 or 2 for a standby wake that tells the same newest item again ([`STANDBY_AGAIN`]); 0 otherwise.
    pub again: u8,
}

/// The sizes of the rule (the ADR's defaults; a test makes them short).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    pub grace: Duration,
    pub repeat: Duration,
    pub retry: Duration,
    /// ADR-0167 Amendment A: [`QUIET`].
    pub quiet: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            grace: GRACE,
            repeat: REPEAT,
            retry: RETRY,
            quiet: QUIET,
        }
    }
}

/// What the rule remembers of one run.
#[derive(Debug, Clone, Default)]
struct PerRun {
    // The newest inbox number uniquely identifies one sender's batch. Keep only the last wake's batches.
    receipts: HashMap<u64, (usize, HostOutcome)>,
    run: Option<[u8; 16]>,
    /// ADR-0190 decision 3: a host's `busy`, `approval_pending`, `disabled` or `rate_limited`, or no answer at all: no try before
    /// this (the 5 minute gap), not the next idle moment.
    held_until: Option<Instant>,
    /// Since when something has been unread without a break.
    unread_since: Option<Instant>,
    /// Since when a message newer than the last notice's newest has been unread.
    newer_since: Option<Instant>,
    last_try: Option<Instant>,
    /// The last notice delivered: when, and the newest message number it covered.
    told: Option<(Instant, u64)>,
    /// ADR-0190 Amendment E: the newest item the last typed or prompted notice covered. Not [`Self::told`], which a wake the run's host
    /// took and a hook's mail line set too: what the run said of its last typed notice is never said of those.
    given: Option<u64>,
    in_flight: bool,
    /// ADR-0147 Amendment C point 3: this run's first turn has begun (seen working, or its first prompt entered).
    worked: bool,
    /// What the last look said of [`Seen::turned`]: a restart or a resume clears it, and that starts the first turn over even if the
    /// run id stayed the same (none could be made for the new process).
    turned: bool,
    /// ADR-0167: when this run's standby wakes in the current window were sent, oldest first.
    wakes: std::collections::VecDeque<Instant>,
    /// t-15546: the run's agent kind, for its plan in [`hour_budget`] (`None` until the first look).
    kind: Option<String>,
    /// The budget's `skipped reason=budget` was recorded for this window.
    budget_noted: bool,
    /// ADR-0167 Amendment A: when the rule first saw this run (a terminal with no input since the node took it up counts as quiet
    /// only from here).
    seen_at: Option<Instant>,
    // The last tick's terminal quiet check, including the initial wait without any input.
    waiting_for_quiet: bool,
    // ADR-0180. A short-lived observation bound to this run and its exact direct unread batch.
    // ADR-0190 B: only the latest host wake of this run and direct unread batch.
    host_outcome: Option<(u64, agora_protocol::v1::UnreadWakeOutcome)>,
    /// ADR-0190 Amendment E: the last notice typed or prompted, and the senders it was about when it was given, until its run says that
    /// it began a turn.
    awaits_start: Option<(Attempt, Vec<agora_mesh::broker::Overdue>)>,
    wake_observation: Option<(Instant, usize, u64, agora_protocol::v1::UnreadWakeReason)>,
    /// t-14604: what stood in the way of the last notice this idle run was looked at for, and when ([`Notices::unread_box`]).
    in_the_way: Option<(Instant, agora_protocol::v1::UnreadBox)>,
    /// t-6321: the newest direct item a `skipped reason=no_leader` was recorded for (0: none).
    no_leader_noted: u64,
    first_turn_noted: u64,
    // ADR-0180: the hook and terminal take the same lock to claim a leader wake.
    leader_claim: Option<u64>,
    hook_seen: u64,
    /// t-15534: when [`Self::hook_seen`] last rose: the `leader` hook's line told the run of that item then.
    hook_seen_at: Option<Instant>,
    /// t-15534: how often the same newest item was told again after it reached the run (0, 1 or 2; 2: never again).
    again: u8,
    /// ADR-0175 decision 6 (t-6332): how the node last tried to reach the run and why it did not, as the words a sender is told
    /// ([`Notices::tried`]).
    tried: Option<(&'static str, &'static str)>,
    /// ADR-0175 decision 1 (t-6330): what the rule of the run's own hooks keeps ([`crate::hook_mail`]); its blocks count in
    /// [`Self::wakes`].
    hook: crate::hook_mail::HookRun,
}

/// t-15855: a plan reading's kind, login and window ([`State::plan_readings`]).
type PlanKey = (String, Option<String>, String);
/// Its used percent, reset time and when it was read.
type PlanRead = (u32, u64, u64);

#[derive(Default)]
struct State {
    policy: TellIdle,
    /// ADR-0167 Amendment A: node policy `mesh.wake_terminal`.
    wake: WakeTerminal,
    /// ADR-0167 Amendment D: node policy `mesh.peer_mail`; off until the node sets it.
    peer_mail: bool,
    /// ADR-0167 Amendment B (t-6322): node policy `mesh.wake_resume`.
    resume: WakeTerminal,
    /// t-6322: each plan window's last numbers sent, `(kind, used_percent, resets_at_ms)` (`crate::usage_quota::QuotaGate::sent`),
    /// and the kept ones still in force beside them (t-6472).
    plan_windows: Vec<(String, u32, u64)>,
    /// t-6472 (F2690): the windows kept in [`PLAN_FILE`] when the node started, with when each was kept: each counts until its reset
    /// (or [`PLAN_KEPT_WITHOUT_RESET_MS`] with none) unless a reading of the same kind and reset time replaced it.
    plan_kept: Vec<(String, u32, u64, u64)>,
    /// t-15855: the newest reading of each window not reset yet, by kind, login and window, for a flow's give: the used percent, the reset
    /// time and when it was read. Under no login the newest of the kind, whoever's it is; under one (empty: the default login) what
    /// the runs of that account reported. At most [`MAX_PLAN_READINGS`], in memory.
    plan_readings: HashMap<PlanKey, PlanRead>,
    /// t-6322: agents the node resumed for mail whose next run is not seen yet: that run's notice skips Amendment C's first turn.
    for_mail: std::collections::HashSet<AgentId>,
    /// The one mail worker is starting this agent. Keep its previous reach until the start is recorded or fails.
    resuming: Option<(AgentId, Instant)>,
    timing: Timing,
    runs: HashMap<AgentId, PerRun>,
    /// ADR-0167: standby wakes per run and window (`None`: [`STANDBY_BUDGET`] in [`STANDBY_WINDOW`]): node policy
    /// `mesh.wakes_per_hour`; tests shorten it. Read through [`hour_budget`].
    budget: Option<(usize, Duration)>,
}

/// The rule's state for every run on this node.
#[derive(Default)]
pub struct Notices {
    state: Mutex<State>,
    /// Where the audit file is (`None`: not written).
    audit: Mutex<Option<PathBuf>>,
    /// t-2555: the agents whose box holds a counted notice an older node typed and never entered (kept in memory only until
    /// [`Self::set_audit_dir`] names the data folder).
    left: Mutex<crate::notice_box::Left>,
    /// ADR-0167: the owner's standby enrollments, and whether the node's policy `mesh.standby` allows them (off until
    /// [`Self::set_standby`]).
    standby: Mutex<(bool, crate::mesh_standby::Standby)>,
    /// t-15520: the look time of the newest standby answer written for each agent ([`crate::mesh_standby::Answers::write`]).
    standby_answered: Arc<Mutex<std::collections::BTreeMap<AgentId, u64>>>,
    /// t-15520: how long a round of standby answers waits for a held file (`None`: [`crate::mesh_standby::ANSWER_PATIENCE`]); tests
    /// lengthen it.
    standby_patience: Mutex<Option<Duration>>,
    /// ADR-0167 point 4: the enrolled agents as the broker was last told ([`Self::standby_changed`]).
    standby_told: Mutex<std::collections::BTreeSet<AgentId>>,
    /// ADR-0167 Amendment A: the running agents and runs at the last look ([`Self::runs_changed`]).
    runs_seen: Mutex<Vec<(AgentId, Option<[u8; 16]>)>>,
    /// t-6413: where the plan windows are kept ([`PLAN_FILE`]; `None`: in memory only).
    plan_file: Mutex<Option<PathBuf>>,
}

/// t-6413: a kept plan window's kind as the node writes them: 1 to 64 of `A-Za-z0-9._-`.
fn plan_kind_ok(kind: &str) -> bool {
    !kind.is_empty()
        && kind.len() <= 64
        && kind
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// t-6413: whether a kept window still counts at `now_ms`: before its reset time, or, with none, kept within
/// [`PLAN_KEPT_WITHOUT_RESET_MS`].
fn plan_live(resets: u64, kept: u64, now_ms: u64) -> bool {
    if resets == 0 {
        now_ms.saturating_sub(kept) < PLAN_KEPT_WITHOUT_RESET_MS
    } else {
        resets > now_ms
    }
}

/// t-6413: the kept plan windows of `text` still in force at `now_ms` ([`plan_live`]), with when each was kept. A line that does not
/// read is left out.
fn read_plan_windows(text: &str, now_ms: u64) -> Vec<(String, u32, u64, u64)> {
    text.lines()
        .filter_map(|line| {
            let mut w = line.split('\t');
            let kind = w.next().filter(|k| plan_kind_ok(k))?;
            let percent = w.next()?.parse::<u32>().ok().filter(|p| *p <= 1000)?;
            let resets = w.next()?.parse::<u64>().ok()?;
            let kept = w.next()?.parse::<u64>().ok()?;
            (w.next().is_none() && plan_live(resets, kept, now_ms))
                .then(|| (kind.to_string(), percent, resets, kept))
        })
        .take(64)
        .collect()
}

impl Notices {
    fn s(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Node policy `mesh.tell_idle`.
    pub fn set_policy(&self, policy: TellIdle) {
        self.s().policy = policy;
    }

    pub fn policy(&self) -> TellIdle {
        self.s().policy.clone()
    }

    /// ADR-0167 Amendment A: whether the running agents or their runs changed since the last call (the reach of a new run is then
    /// worked out once, though nothing waits for it). Plain data, never the supervisor.
    pub fn runs_changed(&self, runs: impl Iterator<Item = (AgentId, Option<[u8; 16]>)>) -> bool {
        let now: Vec<_> = runs.collect();
        let mut seen = self.runs_seen.lock().unwrap_or_else(|e| e.into_inner());
        if *seen == now {
            return false;
        }
        *seen = now;
        true
    }

    /// ADR-0167 Amendment A: how long a terminal must have had no input before a wake is typed ([`QUIET`], or node policy
    /// `mesh.wake_quiet`; tests shorten it).
    pub fn quiet(&self) -> Duration {
        self.s().timing.quiet
    }

    /// t-15546: node policy `mesh.wake_quiet`.
    pub fn set_wake_quiet(&self, quiet: Duration) {
        self.s().timing.quiet = quiet;
    }

    /// t-15546: node policy `mesh.wakes_per_hour`.
    pub fn set_wakes_per_hour(&self, wakes: usize) {
        self.s().budget = Some((wakes, STANDBY_WINDOW));
    }

    /// ADR-0167 Amendment A: node policy `mesh.wake_terminal`.
    pub fn set_wake_terminal(&self, wake: WakeTerminal) {
        self.s().wake = wake;
    }

    /// ADR-0167 Amendment D: node policy `mesh.peer_mail`.
    pub fn set_peer_mail(&self, on: bool) {
        self.s().peer_mail = on;
    }

    /// ADR-0167 Amendment D: whether a turn that runs is told of items from others than the leader while the machine's line is `leader`.
    pub fn peer_mail(&self) -> bool {
        self.s().peer_mail
    }

    /// t-6322: the plan windows' numbers as last sent (all this run's readings, `QuotaGate::sent`). t-6413: kept in [`PLAN_FILE`] too,
    /// when the node named its data folder. t-6472 (F2690): with the windows kept when the node started that are still in force and
    /// that no reading of the same kind and reset time replaced, each written back with when it was kept: a reading of another kind
    /// or window does not drop them.
    pub fn set_plan_windows(&self, windows: Vec<(String, u32, u64)>) {
        // Held throughout, so two writes of the file never cross.
        let file = self.plan_file.lock().unwrap_or_else(|e| e.into_inner());
        let now = crate::daemon::now_ms();
        let (all, text) = {
            let mut s = self.s();
            s.plan_kept.retain(|(k, _, r, kept)| {
                plan_live(*r, *kept, now) && !windows.iter().any(|(k2, _, r2)| k2 == k && r2 == r)
            });
            let lines = windows
                .iter()
                .map(|(k, p, r)| (k, p, r, &now))
                .chain(s.plan_kept.iter().map(|(k, p, r, kept)| (k, p, r, kept)));
            let text: String = lines
                .filter(|(k, _, _, _)| plan_kind_ok(k))
                .map(|(k, p, r, kept)| format!("{k}\t{p}\t{r}\t{kept}\n"))
                .collect();
            let mut all = windows;
            all.extend(s.plan_kept.iter().map(|(k, p, r, _)| (k.clone(), *p, *r)));
            (all, text)
        };
        if let Some(path) = file.as_ref() {
            let _ = agora_platform::write_private(path, text.as_bytes());
        }
        self.s().plan_windows = all;
    }

    /// t-6413: where the plan windows are kept, `<data_dir>/`[`PLAN_FILE`]. Those kept by the node before it started, still in force,
    /// hold the resume for mail's plan gate until a reading of the same window replaces them or they reset: a node's restart does not
    /// open the user's plan. t-6472 (F2692): read as the node's other small private files are, never through a link, a FIFO or a device
    /// and at most [`PLAN_FILE_MAX`]; a file refused so is none kept (as a missing one), with a log line.
    pub fn set_plan_file(&self, data_dir: &Path) {
        let path = data_dir.join(PLAN_FILE);
        let now = crate::daemon::now_ms();
        let kept = match agora_platform::read_small_regular_file_no_follow(&path, PLAN_FILE_MAX) {
            Ok(bytes) => read_plan_windows(&String::from_utf8_lossy(&bytes), now),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                crate::log_line!("notices: {PLAN_FILE} not read: {:?}", e.kind());
                Vec::new()
            }
        };
        *self.plan_file.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
        let mut s = self.s();
        let read: Vec<(String, u32, u64)> = std::mem::take(&mut s.plan_windows);
        s.plan_kept = kept;
        s.plan_kept
            .retain(|(k, _, r, _)| !read.iter().any(|(k2, _, r2)| k2 == k && r2 == r));
        let mut all = read;
        all.extend(s.plan_kept.iter().map(|(k, p, r, _)| (k.clone(), *p, *r)));
        s.plan_windows = all;
    }

    /// t-6322 (ADR-0167 Amendment B point 5): `critical` or `exhausted` when a window of `kind` not reset by `now_ms` says so (the
    /// worst of them). Per kind: a machine with several accounts of a kind holds back for any of them.
    pub fn plan_limit(&self, kind: &str, now_ms: u64) -> Option<&'static str> {
        plan_level(&self.s().plan_windows, kind, now_ms)
    }

    /// t-15855: what the node read of its agents' plans in this round: the tools' own files and commands, which do not say whose login they
    /// are of, and the runs' status lines, each of the account its run was launched with.
    pub(crate) fn note_plans_read(
        &self,
        files: &[(String, agora_adapters::usage::QuotaRaw)],
        commands: &[(String, agora_adapters::usage::QuotaRaw)],
        status_lines: &[crate::supervisor::QuotaReport],
        now_ms: u64,
    ) {
        let tools = files.iter().chain(commands);
        let tools = tools.map(|(kind, raw)| (kind.as_str(), None, raw));
        let lines = status_lines.iter();
        let lines = lines.map(|r| (r.kind.as_str(), r.account.as_deref(), &r.raw));
        self.note_plan_readings(tools.chain(lines), now_ms);
    }

    /// t-15855: the plan windows read in this round, `(kind, account, reading)`: an account is named only for what the status line of a run
    /// this node launched with it said.
    pub(crate) fn note_plan_readings<'a>(
        &self,
        read: impl IntoIterator<
            Item = (
                &'a str,
                Option<&'a str>,
                &'a agora_adapters::usage::QuotaRaw,
            ),
        >,
        now_ms: u64,
    ) {
        let mut read = read.into_iter().peekable();
        if read.peek().is_none() {
            return;
        }
        let mut s = self.s();
        let kept = &mut s.plan_readings;
        for (kind, account, raw) in read {
            let Some(q) = raw.bound(now_ms) else {
                continue;
            };
            let at = raw.line_ms.map_or(now_ms, |t| t.min(now_ms));
            // Whole percents, cut off as for the hub's levels.
            let percent = raw.percent.clamp(0.0, 100.0) as u32;
            for login in std::iter::once(None).chain(account.map(|a| Some(a.to_string()))) {
                let key = (kind.to_string(), login, q.window.clone());
                if kept.get(&key).is_none_or(|had| at >= had.2) {
                    kept.insert(key, (percent, q.resets_at_ms, at));
                }
            }
        }
        kept.retain(|_, (_, resets, _)| *resets > now_ms);
        while kept.len() > MAX_PLAN_READINGS {
            let Some(oldest) = kept.iter().min_by_key(|(_, r)| r.2).map(|(k, _)| k.clone()) else {
                break;
            };
            kept.remove(&oldest);
        }
    }

    /// t-15855: whether a flow passes over an agent of `kind` on `account` (`None`: this node cannot say which) at `now_ms`, by the rule
    /// of a shared board ([`agora_mesh::plan_limit::spent`]). With one login of the kind on the machine every reading of the kind is its
    /// own, and until the first one the windows kept from before the node started; with several (`several`, asked only when it matters) only
    /// the readings of its own account count, and nothing known is not spent.
    pub fn plan_spent_for(
        &self,
        kind: &str,
        account: Option<&str>,
        now_ms: u64,
        several: impl FnOnce() -> bool,
    ) -> bool {
        use agora_mesh::plan_limit;
        let (own, any) = {
            let s = self.s();
            let spent = |login: Option<&str>| {
                s.plan_readings
                    .iter()
                    .filter(|((k, l, _), _)| k == kind && l.as_deref() == login)
                    .any(|((_, _, window), (percent, resets, _))| {
                        let level = crate::quota_routes::level(*percent);
                        plan_limit::spent(window, level, *resets, now_ms)
                    })
            };
            // The file names no window; what it says holds until its reset all the same.
            let kept = s.plan_kept.iter().any(|(k, percent, resets, _)| {
                let level = crate::quota_routes::level(*percent);
                k == kind && plan_limit::spent("five_hour", level, *resets, now_ms)
            });
            (account.is_some_and(|a| spent(Some(a))), kept || spent(None))
        };
        if own == any {
            return own;
        }
        if several() {
            own
        } else {
            any
        }
    }

    /// The mail worker resumes one agent at a time. Never hold the notice lock over a spawn.
    pub(crate) fn with_mail_resume<T>(
        &self,
        id: &AgentId,
        now: Instant,
        start: impl FnOnce() -> T,
    ) -> T {
        struct Clear<'a>(&'a Notices);
        impl Drop for Clear<'_> {
            fn drop(&mut self) {
                self.0.s().resuming = None;
            }
        }
        self.s().resuming = Some((id.clone(), now));
        let _clear = Clear(self);
        start()
    }

    /// Bound a stuck start to one mail grace interval plus ten seconds for process startup.
    pub(crate) fn resuming_for_mail(&self, now: Instant) -> Option<AgentId> {
        let s = self.s();
        let (id, since) = s.resuming.as_ref()?;
        (now.saturating_duration_since(*since)
            < crate::mail_resume::GRACE + Duration::from_secs(10))
        .then(|| id.clone())
    }

    /// t-6322 (ADR-0167 Amendment B point 4): the node resumed `agent` for mail; its next run's first notice does not wait for a first
    /// turn (no person opened that session), the other gates hold.
    pub fn resumed_for_mail(&self, agent: &AgentId) {
        self.s().for_mail.insert(agent.clone());
    }

    /// ADR-0167 Amendment B (t-6322): node policy `mesh.wake_resume`.
    pub fn set_wake_resume(&self, resume: WakeTerminal) {
        self.s().resume = resume;
    }

    /// t-6322: the record of a resume for mail tried ([`audit_resume`]), where the notices' record goes.
    pub fn audit_resume(&self, agent: &AgentId, count: usize, outcome: &str) {
        let path = self.audit.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(path) = path {
            audit_resume(&path, crate::daemon::now_ms(), agent, count, outcome);
        }
    }

    /// ADR-0167 Amendment B (t-6322): the machine's consent to resume an agent whose run ended by itself for mail.
    pub fn wake_resume(&self) -> WakeTerminal {
        self.s().resume
    }

    /// ADR-0167 Amendment A: the machine's consent to wake its terminal agents, as it holds now: `off` too while `mesh.standby` is
    /// off (the machine line is a standby enrollment).
    pub fn wake_terminal(&self) -> WakeTerminal {
        let wake = self.s().wake;
        if self.standby().0 {
            wake
        } else {
            WakeTerminal::Off
        }
    }

    /// ADR-0167 Amendment A: whether the owner turned standby off for `id`'s run `run` (`agora agent standby ID off`), which keeps
    /// the machine's `mesh.wake_terminal` from covering it.
    pub fn standby_declined(&self, id: &AgentId, run: Option<[u8; 16]>) -> bool {
        self.standby().1.declined(id, run)
    }

    /// ADR-0167 and Amendment A: whether a standby wake of `id`'s run `run` still has the owner's consent: the run enrolled, or a
    /// terminal run the machine's line covers and the owner did not decline. Checked right before the notice goes.
    pub fn standby_consents(&self, id: &AgentId, run: Option<[u8; 16]>, route: Route) -> bool {
        self.standby_enrolled(id, run)
            || (route.is_terminal()
                && self.wake_terminal() != WakeTerminal::Off
                && !self.standby_declined(id, run))
    }

    /// The rule's sizes (the ADR's by default). For tests that cannot wait minutes.
    pub fn set_timing(&self, timing: Timing) {
        self.s().timing = timing;
    }

    /// Writes the audit to `<data_dir>/`[`AUDIT_FILE`].
    pub fn set_audit_dir(&self, data_dir: &Path) {
        *self.audit.lock().unwrap_or_else(|e| e.into_inner()) = Some(data_dir.join(AUDIT_FILE));
        *self.left() = crate::notice_box::Left::at(data_dir);
    }

    /// ADR-0167: node policy `mesh.standby`, and the data folder that holds the owner's requests and the bound runs (`None`: in
    /// memory only).
    pub fn set_standby(&self, allowed: bool, data_dir: Option<&Path>) {
        *self.standby() = (allowed, crate::mesh_standby::Standby::open(data_dir));
    }

    fn standby(&self) -> std::sync::MutexGuard<'_, (bool, crate::mesh_standby::Standby)> {
        self.standby.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// ADR-0167: one look at the running agents for standby: bindings of runs that ended are dropped and the owner's requests taken
    /// up. Returns what was done with each request.
    pub fn standby_look(
        &self,
        live: &std::collections::BTreeMap<AgentId, crate::mesh_standby::Live>,
        now_ms: u64,
    ) -> Vec<(AgentId, crate::mesh_standby::Outcome)> {
        let (done, answers) = {
            let mut g = self.standby();
            let allowed = g.0;
            g.1.look_unanswered(allowed, live, now_ms)
        };
        // t-15520: written outside the standby lock and off the supervising thread that looks, so a result file another program
        // holds for a moment (on Windows a virus scanner, an indexer, a backup) is waited for without holding up anything else.
        if !answers.is_empty() {
            let answered = Arc::clone(&self.standby_answered);
            let patience = self
                .standby_patience
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .unwrap_or(crate::mesh_standby::ANSWER_PATIENCE);
            let spare = answers.clone();
            let spawned = std::thread::Builder::new()
                .name("agora-standby-answer".into())
                .spawn(move || answers.write(&answered, patience));
            if spawned.is_err() {
                // No thread: one try each, at once, and none while another round writes (this thread may not wait for it).
                spare.try_write(&self.standby_answered);
            }
        }
        done
    }

    /// ADR-0167: the live runs, noted at every look (when each was first seen), without the supervisor.
    pub fn standby_note_runs(&self, runs: impl Iterator<Item = [u8; 16]> + Clone, now_ms: u64) {
        self.standby().1.note_runs(runs, now_ms);
    }

    /// t-15520: how long a round of standby answers waits for a held result file, for tests on a loaded machine.
    pub fn set_standby_answer_patience(&self, patience: Duration) {
        *self
            .standby_patience
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(patience);
    }

    /// ADR-0167: the standby budget, for tests that cannot wait an hour.
    pub fn set_standby_budget(&self, wakes: usize, window: Duration) {
        self.s().budget = Some((wakes, window));
    }

    /// ADR-0167 point 4: the enrolled agents, with (Amendment A) the terminal agents the machine's line covers, when they differ
    /// from what this last returned (the node then tells its broker).
    pub fn standby_changed(
        &self,
        covered: &std::collections::BTreeSet<AgentId>,
    ) -> Option<std::collections::BTreeSet<AgentId>> {
        let mut now: std::collections::BTreeSet<AgentId> =
            self.standby().1.bound().map(|(id, _)| id.clone()).collect();
        now.extend(covered.iter().cloned());
        let mut told = self.standby_told.lock().unwrap_or_else(|e| e.into_inner());
        (*told != now).then(|| {
            told.clone_from(&now);
            now
        })
    }

    /// ADR-0167 point 4: how each agent of this node is reached now ([`crate::mesh_standby::Standby::note_reach`]).
    pub fn standby_reach(
        &self,
        reach: std::collections::BTreeMap<AgentId, &'static str>,
    ) -> Vec<(AgentId, &'static str)> {
        self.standby().1.note_reach(reach)
    }

    /// t-12464: the runs no wake reaches since this node started ([`crate::mesh_standby::Standby::note_host_restarted`]).
    pub fn note_host_restarted(&self, agents: std::collections::BTreeSet<AgentId>) {
        self.standby().1.note_host_restarted(agents);
    }

    /// ADR-0167: whether any run is enrolled in standby (the notice look then goes on with `mesh.tell_idle` off).
    pub fn standby_any(&self) -> bool {
        self.standby().1.bound().next().is_some()
    }

    /// ADR-0167: whether a standby look has anything to do (a binding, or a request folder that changed: one `stat`).
    pub fn standby_wanted(&self) -> bool {
        self.standby().1.wanted()
    }

    /// ADR-0167: whether `id`'s run `run` is enrolled in standby by the owner.
    pub fn standby_enrolled(&self, id: &AgentId, run: Option<[u8; 16]>) -> bool {
        self.standby().1.enrolled(id, run)
    }

    fn left(&self) -> std::sync::MutexGuard<'_, crate::notice_box::Left> {
        self.left.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// t-2555: what a skipped try's extra look saw in `agent`'s box: an old counted notice (noted, for status and doctor) or not.
    fn old_notice_seen(&self, agent: &AgentId, old: bool) {
        if old {
            self.left().mark(agent, crate::daemon::now_ms());
        } else {
            self.left().clear(agent);
        }
    }

    /// t-2555: whether `agent` is noted as having an old notice left in its box.
    /// ADR-0175 decision 6 (t-6332): how this node last tried to reach `agent`'s current run with a notice and why it did not reach
    /// it (`typed`, `prompt` or `none`, and a skip's word, or `not_read` when it reached it), `None` when it has not tried yet.
    pub fn tried(&self, agent: &AgentId) -> Option<(&'static str, &'static str)> {
        self.s().runs.get(agent).and_then(|r| r.tried)
    }

    pub fn old_notice_left(&self, agent: &AgentId) -> bool {
        self.left().holds(agent)
    }

    /// ADR-0175 decision 1 (t-6330): the answer to a hook of `agent`'s run `run` ([`crate::hook_mail::judge`]), kept with the run's
    /// notice state: a block counts against the run's hourly wakes and is the run's last notice (so a typed wake does not follow it for
    /// the same items). With `commit` false nothing is kept: the node asks first, to report a blocked stop as `working`, and keeps the
    /// answer only once the report was accepted. A kept answer is written to the audit file.
    pub fn hook_mail(
        &self,
        agent: &AgentId,
        run: Option<[u8; 16]>,
        seen: &crate::hook_mail::Seen,
        now: Instant,
        now_ms: u64,
        commit: bool,
    ) -> Option<crate::hook_mail::Verdict> {
        let mut s = self.s();
        let State {
            runs,
            budget,
            plan_windows,
            ..
        } = &mut *s;
        let r = runs.entry(agent.clone()).or_default();
        if r.run != run {
            *r = PerRun {
                run,
                ..PerRun::default()
            };
        }
        let budget = hour_budget(*budget, plan_windows, r.kind.as_deref(), now_ms);
        let mut input = *seen;
        if r.leader_claim.is_some_and(|newest| input.newest <= newest) {
            input.direct = 0;
        }
        let seen = &input;
        if !commit {
            let (mut hook, mut wakes) = (r.hook, r.wakes.clone());
            return crate::hook_mail::judge(&mut hook, &mut wakes, budget, seen, now);
        }
        let verdict = crate::hook_mail::judge(&mut r.hook, &mut r.wakes, budget, seen, now);
        if let Some(v) = verdict {
            if v.newest > r.hook_seen {
                r.hook_seen = v.newest;
                r.hook_seen_at = Some(now);
                r.again = 0;
            }
        }
        if let Some(v) = verdict.filter(|v| v.say == crate::hook_mail::Say::Block) {
            if r.told.is_none_or(|(_, n)| n < v.newest) {
                r.again = 0;
            }
            r.told = Some((now, v.newest));
        }
        drop(s);
        if let Some(v) = verdict {
            let path = self.audit.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some(path) = path {
                audit(&path, now_ms, agent, v.count, Outcome::Hook(v.say));
            }
        }
        verdict
    }

    /// A stop of `agent`'s run that was answered too late to be judged: it was let through ([`crate::hook_mail::let_through`]).
    pub fn hook_stop_late(&self, agent: &AgentId, run: Option<[u8; 16]>) {
        let mut s = self.s();
        let r = s.runs.entry(agent.clone()).or_default();
        if r.run != run {
            *r = PerRun {
                run,
                ..PerRun::default()
            };
        }
        crate::hook_mail::let_through(&mut r.hook);
    }

    /// t-6331: whether `agent`'s run may stand by in its `Stop` hook now ([`crate::hook_mail::stand_refusal`]'s word when not). A look:
    /// nothing is kept.
    pub fn stand_refusal(
        &self,
        agent: &AgentId,
        run: Option<[u8; 16]>,
        seen: &crate::hook_mail::Seen,
    ) -> Option<&'static str> {
        let s = self.s();
        let hook = s
            .runs
            .get(agent)
            .filter(|r| r.run == run)
            .map(|r| r.hook)
            .unwrap_or_default();
        crate::hook_mail::stand_refusal(&hook, seen)
    }

    /// t-6331: the rule for `agent`'s run standing by ([`crate::hook_mail::judge_stand`]), kept with the run's hook state and its wake
    /// budget as [`Self::hook_mail`] keeps them. Without `commit` a look only; a committed block is audited as a hook block.
    pub fn hook_stand(
        &self,
        agent: &AgentId,
        run: Option<[u8; 16]>,
        seen: &crate::hook_mail::Seen,
        now: Instant,
        now_ms: u64,
        commit: bool,
    ) -> Option<crate::hook_mail::Verdict> {
        let mut s = self.s();
        let State {
            runs,
            budget,
            plan_windows,
            ..
        } = &mut *s;
        let r = runs.entry(agent.clone()).or_default();
        if r.run != run {
            *r = PerRun {
                run,
                ..PerRun::default()
            };
        }
        let budget = hour_budget(*budget, plan_windows, r.kind.as_deref(), now_ms);
        let mut input = *seen;
        if r.leader_claim.is_some_and(|newest| input.newest <= newest) {
            input.direct = 0;
        }
        let seen = &input;
        if !commit {
            let (mut hook, mut wakes) = (r.hook, r.wakes.clone());
            return crate::hook_mail::judge_stand(&mut hook, &mut wakes, budget, seen, now);
        }
        let verdict = crate::hook_mail::judge_stand(&mut r.hook, &mut r.wakes, budget, seen, now);
        if let Some(v) = verdict {
            r.told = Some((now, v.newest));
        }
        drop(s);
        if let Some(v) = verdict {
            self.audit_line(now_ms, agent, v.count, Outcome::Hook(v.say));
        }
        verdict
    }

    /// t-6331: the audit line of a stand refused before it parked.
    pub fn stand_refused_audit(&self, now_ms: u64, agent: &AgentId, word: &'static str) {
        self.audit_line(now_ms, agent, 0, Outcome::StandRefused(word));
    }

    /// t-6331: a stand's audit line (parked, or how it ended).
    pub fn stand_audit(
        &self,
        now_ms: u64,
        agent: &AgentId,
        count: usize,
        end: Option<(crate::hook_mail::StandEnd, u64)>,
    ) {
        self.audit_line(now_ms, agent, count, Outcome::Stand(end));
    }

    fn audit_line(&self, now_ms: u64, agent: &AgentId, count: usize, outcome: Outcome) {
        let path = self.audit.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(path) = path {
            audit(&path, now_ms, agent, count, outcome);
        }
    }

    /// One look at the running agents: who gets a notice now. Each [`Attempt`] returned is in flight until [`Self::finished`]; runs
    /// not seen are forgotten.
    pub fn tick(&self, seen: &[Seen], now: Instant, now_ms: u64) -> Vec<Attempt> {
        // t-2555: an agent stays noted only while it runs, between turns, with messages waiting: an Enter the person pressed there
        // (it works, then reads its inbox) or its end lets it go without another try.
        self.left().keep(|id| {
            seen.iter().any(|v| {
                &v.id == id
                    && matches!(v.state, AgentState::Idle | AgentState::Done)
                    && v.unread.as_ref().is_some_and(|u| u.count > 0)
            })
        });
        let mut s = self.s();
        let State {
            policy,
            wake,
            resume: _,
            plan_windows,
            plan_kept: _,
            plan_readings: _,
            for_mail,
            resuming: _,
            timing,
            runs,
            budget,
            peer_mail: _,
        } = &mut *s;
        runs.retain(|id, _| seen.iter().any(|v| &v.id == id));
        let mut out = Vec::new();
        let mut over_budget = Vec::new();
        let mut skipped = Vec::new();
        for v in seen {
            let r = runs.entry(v.id.clone()).or_default();
            if r.run != v.run {
                *r = PerRun {
                    run: v.run,
                    ..PerRun::default()
                };
                // t-6322: a run the node resumed for mail counts as having had its first turn.
                if v.run.is_some() && for_mail.remove(&v.id) {
                    r.worked = true;
                }
            }
            if r.kind.as_deref() != Some(v.kind.as_str()) {
                r.kind = Some(v.kind.clone());
            }
            if r.turned && !v.turned {
                r.worked = false;
            }
            r.turned = v.turned;
            r.worked |= v.turned || v.state == AgentState::Working;
            // t-14604: someone is at the box, or the agent works: what the last look saw there no longer holds.
            if r.in_the_way.is_some_and(|(at, _)| {
                !matches!(v.state, AgentState::Idle | AgentState::Done)
                    || v.input_at.is_some_and(|input| input > at)
            }) {
                r.in_the_way = None;
            }
            let seen_at = *r.seen_at.get_or_insert(now);
            // ADR-0147 Amendment C: a helper or an agent running a dispatched task, of a kind the policy covers. ADR-0167: or a
            // structured agent whose run the owner enrolled in standby, woken only for what is addressed to it. Amendment A: or a
            // terminal agent enrolled, or covered by the machine's `mesh.wake_terminal`.
            let told_by_policy = policy.covers(&v.kind) && v.helper;
            let standby = !told_by_policy
                && match v.route {
                    Some(Route::Structured) => v.enrolled,
                    Some(Route::Terminal | Route::Host) => v.enrolled || v.machine,
                    None => false,
                };
            // Amendment A: a terminal is woken only when no input reached it for `quiet` (none since the node took it up: counted
            // from the rule's first look at the run).
            let quiet = !v.route.is_some_and(Route::is_terminal)
                || !standby
                || now.saturating_duration_since(v.input_at.unwrap_or(seen_at)) >= timing.quiet;
            r.waiting_for_quiet = !quiet;
            let direct = |u: &Unread| Unread {
                count: u.direct,
                newest: u.direct_newest,
                oldest_at_ms: u.direct_oldest_at_ms,
                ..Unread::default()
            };
            let unread = if standby {
                v.unread.as_ref().map(direct)
            } else {
                v.unread.clone()
            };
            // t-6321: a run only the machine's line covers, with direct items it can't be woken for (no leader known here).
            match v.no_leader.filter(|_| standby && v.machine && !v.enrolled) {
                Some((count, newest)) if count > 0 && newest > r.no_leader_noted => {
                    r.no_leader_noted = newest;
                    r.tried = Some((route_word(v.route), Skip::NoLeader.word()));
                    skipped.push((v.id.clone(), count, Skip::NoLeader));
                }
                Some(_) => {}
                None => r.no_leader_noted = 0,
            }
            // What is unread is followed whatever the agent does, so the grace counts while it works too.
            let Some(unread) = unread.as_ref().filter(|u| u.count > 0) else {
                // ADR-0190 decision 3: a host told of mail it has now read is told once that nothing waits (`unread: 0`), so it can
                // drop what it showed. Not a wake: no budget, no answer waited for.
                if v.route == Some(Route::Host) && r.told.is_some() && !r.in_flight {
                    r.in_flight = true;
                    out.push(Attempt {
                        standby: false,
                        before_first_turn: false,
                        agent: v.id.clone(),
                        run: v.run,
                        text: String::new(),
                        count: 0,
                        newest: 0,
                        route: Route::Host,
                        again: 0,
                    });
                }
                r.host_outcome = None;
                r.receipts.clear();
                r.unread_since = None;
                r.newer_since = None;
                r.told = None;
                r.given = None;
                r.held_until = None;
                r.again = 0;
                continue;
            };
            r.unread_since.get_or_insert(now);
            let told_newest = r.told.map_or(0, |(_, n)| n);
            if unread.newest > told_newest {
                r.newer_since.get_or_insert(now);
            } else {
                r.newer_since = None;
            }
            let between_turns = matches!(v.state, AgentState::Idle | AgentState::Done);
            let Some(route) = v.route else {
                continue;
            };
            // ADR-0180 and its Amendment A: the bound leader may begin a run's first turn. All other gates still apply.
            let early = !r.worked
                && standby
                && v.leader_known
                && v.machine
                && !v.enrolled
                && route.is_terminal()
                && v.run.is_some()
                && v.state == AgentState::Idle;
            if standby
                && !r.worked
                && !early
                && !v.waiting
                && !v.starting
                && unread.newest > r.first_turn_noted
            {
                r.first_turn_noted = unread.newest;
                r.tried = Some((route_word(v.route), Skip::FirstTurn.word()));
                skipped.push((v.id.clone(), unread.count, Skip::FirstTurn));
            }
            // A context hook records hook_seen without a terminal delivery. Do not retry
            // the same leader item every minute while it remains unread.
            let leader_only = standby && v.machine && !v.enrolled && *wake == WakeTerminal::Leader;
            // t-15534 (ADR-0167 Amendment E): the newest item already reached the run (a wake, or the `leader` hook's line), so it is
            // told again only after STANDBY_AGAIN, at most twice, and never while the kind's plan window is spent.
            let told_at = r
                .told
                .filter(|(_, n)| *n >= unread.newest)
                .map(|(at, _)| at);
            let hook_at = r
                .hook_seen_at
                .filter(|_| (early || leader_only) && r.hook_seen >= unread.newest);
            let last_told = match (told_at, hook_at) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            // Held past its time by more than STANDBY_AGAIN_DROP: these items are not told again at all.
            if standby
                && usize::from(r.again) < STANDBY_AGAIN.len()
                && last_told.is_some_and(|at| {
                    now.duration_since(at)
                        > STANDBY_AGAIN[usize::from(r.again)] + STANDBY_AGAIN_DROP
                })
            {
                r.again = 2;
            }
            let again = standby
                && usize::from(r.again) < STANDBY_AGAIN.len()
                && last_told.is_some_and(|at| {
                    now.duration_since(at) >= STANDBY_AGAIN[usize::from(r.again)]
                })
                && !plan_spent(plan_windows, &v.kind, now_ms);
            if !(told_by_policy || standby)
                || (!r.worked && !early)
                || ((early || leader_only) && r.hook_seen >= unread.newest && !again)
                || !between_turns
                || v.starting
                || v.waiting
                || !quiet
                || r.in_flight
                || r.held_until.is_some_and(|t| now < t)
                || r.last_try
                    .is_some_and(|t| now.duration_since(t) < timing.retry)
            {
                continue;
            }
            let held = |since: Option<Instant>| {
                since.is_some_and(|t| now.duration_since(t) >= timing.grace)
            };
            let due = again
                || match r.told {
                    // The first notice: the oldest unread is past the grace, by its own time and by the node's (a hub's clock may differ).
                    None => {
                        held(r.unread_since)
                            && Duration::from_millis(now_ms.saturating_sub(unread.oldest_at_ms))
                                >= timing.grace
                    }
                    // Messages came since the last notice: they get the grace too.
                    Some(_) if unread.newest > told_newest => held(r.newer_since),
                    // ADR-0167: a standby wake is not repeated for the same messages before STANDBY_AGAIN (above); a newer one wakes the
                    // run again.
                    Some(_) if standby => false,
                    Some((at, _)) => now.duration_since(at) >= timing.repeat,
                };
            if !due {
                continue;
            }
            if standby {
                let (budget, window) = hour_budget(*budget, plan_windows, Some(&v.kind), now_ms);
                while r
                    .wakes
                    .front()
                    .is_some_and(|t| now.duration_since(*t) >= window)
                {
                    r.wakes.pop_front();
                }
                if r.wakes.len() >= budget {
                    // Recorded once for the window; nothing is tried until a wake leaves it.
                    if !r.budget_noted {
                        r.budget_noted = true;
                        r.tried = Some((route_word(v.route), Skip::Budget.word()));
                        over_budget.push((v.id.clone(), unread.count));
                    }
                    continue;
                }
                r.budget_noted = false;
            }
            r.in_flight = true;
            r.last_try = Some(now);
            out.push(Attempt {
                standby,
                before_first_turn: early,
                agent: v.id.clone(),
                run: v.run,
                text: text(),
                count: unread.count,
                newest: unread.newest,
                route,
                again: if again { r.again + 1 } else { 0 },
            });
        }
        drop(s);
        if !over_budget.is_empty() || !skipped.is_empty() {
            let path = self.audit.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some(path) = path {
                for (id, count) in over_budget {
                    audit(&path, now_ms, &id, count, Outcome::Skipped(Skip::Budget));
                }
                for (id, count, reason) in skipped {
                    audit(&path, now_ms, &id, count, Outcome::Skipped(reason));
                }
            }
        }
        out
    }

    /// Reuse this tick's first-turn state. Waiting hooks and inbox waits take precedence in the broker.
    pub(crate) fn describe_wakes(
        &self,
        seen: &[Seen],
        rules: &mut std::collections::BTreeMap<AgentId, agora_mesh::broker::WakeRule>,
    ) {
        use agora_protocol::v1::UnreadWakeReason as Why;
        let mut s = self.s();
        let State { policy, runs, .. } = &mut *s;
        let now = Instant::now();
        for v in seen {
            let Some(run) = runs.get_mut(&v.id).filter(|r| r.run == v.run) else {
                continue;
            };
            run.wake_observation = None;
            if v.route.is_none()
                || !(v.enrolled || v.machine || (v.helper && policy.covers(&v.kind)))
            {
                continue;
            }
            let rule = rules.entry(v.id.clone()).or_default();
            if v.enrolled || (policy.covers(&v.kind) && v.helper) {
                rule.leader_only = false;
            }
            rule.first_turn = !(run.worked
                || (rule.leader_only
                    && v.leader_known
                    && v.run.is_some()
                    && v.state == AgentState::Idle));
            rule.busy = v.starting
                || !matches!(v.state, AgentState::Idle | AgentState::Done)
                || run.waiting_for_quiet;
            let filtered = v
                .unread
                .as_ref()
                .map_or((0, 0), |u| (u.direct, u.direct_newest));
            let (count, newest) = v.direct_before_filter.unwrap_or(filtered);
            if count == 0
                || v.waiting
                || run.hook_seen >= newest
                || run.told.is_some_and(|(_, n)| n >= newest)
            {
                continue;
            }
            // ADR-0192: with no leader known, the owner's message to every agent that asked to wake still wakes the run (`filtered`).
            let reason = if rule.leader_only && rule.leader.is_none() && filtered.0 == 0 {
                Why::NoLeader
            } else if rule.leader_only && filtered.0 == 0 {
                Why::DifferentLeader
            } else if rule.first_turn {
                Why::FirstTurn
            } else if rule.busy {
                Why::Busy
            } else {
                continue;
            };
            run.wake_observation = Some((now, count, newest, reason));
        }
    }

    /// Only affirm a disabled wake when neither the machine nor enrollment nor a helper rule can wake it.
    pub(crate) fn wake_disabled(&self, id: &AgentId, run: Option<[u8; 16]>) -> bool {
        let off = {
            let s = self.s();
            if s.policy != TellIdle::Off {
                return false;
            }
            s.wake == WakeTerminal::Off
        };
        let standby = self.standby();
        !standby.1.enrolled(id, run) && (off || standby.1.declined(id, run))
    }

    /// Discard stale evidence, including a new batch with the same count and a hook winning after the tick.
    pub(crate) fn unread_reason(
        &self,
        id: &AgentId,
        run: Option<[u8; 16]>,
        direct: usize,
        newest: u64,
        now: Instant,
    ) -> agora_protocol::v1::UnreadWakeReason {
        let s = self.s();
        s.runs
            .get(id)
            .filter(|r| {
                r.run == run && r.hook_seen < newest && r.told.is_none_or(|(_, n)| n < newest)
            })
            .and_then(|r| r.wake_observation)
            .filter(|(at, count, n, _)| {
                direct == *count
                    && newest == *n
                    && now.saturating_duration_since(*at) < Duration::from_secs(10)
            })
            .map(|(_, _, _, reason)| reason)
            .unwrap_or_default()
    }

    /// t-14604: what kept the notice from this idle run at the last look, for as long as `agora doctor` says it ([`REPEAT`]): text in
    /// its input box, or a terminal too narrow. Unspecified: nothing did, or it is not known any more. Never any text of the box.
    pub(crate) fn unread_box(
        &self,
        id: &AgentId,
        run: Option<[u8; 16]>,
        now: Instant,
    ) -> agora_protocol::v1::UnreadBox {
        let s = self.s();
        let repeat = s.timing.repeat;
        s.runs
            .get(id)
            .filter(|r| r.run == run)
            .and_then(|r| r.in_the_way)
            .filter(|(at, _)| now.saturating_duration_since(*at) < repeat)
            .map(|(_, what)| what)
            .unwrap_or_default()
    }

    pub(crate) fn unread_outcome(
        &self,
        id: &AgentId,
        run: Option<[u8; 16]>,
        newest: u64,
    ) -> agora_protocol::v1::UnreadWakeOutcome {
        self.s()
            .runs
            .get(id)
            .filter(|r| r.run == run)
            .and_then(|r| r.host_outcome)
            .filter(|(n, _)| *n == newest)
            .map(|(_, outcome)| outcome)
            .unwrap_or_default()
    }

    /// ADR-0190 Amendment E: the last notice given to this run covered the direct item `newest` and was typed or prompted.
    ///
    /// `given` also holds a notice whose Enter was only sent (`Typed`: the node saw its text in the box, not the box emptied). That is
    /// enough here only because the caller also asks [`crate::supervisor::AgentView::wake_started`]: the run's own report, with that
    /// Enter the only write since. On its own it says nothing about a turn.
    pub(crate) fn told_of(&self, id: &AgentId, run: Option<[u8; 16]>, newest: u64) -> bool {
        self.s()
            .runs
            .get(id)
            .filter(|r| r.run == run)
            .is_some_and(|r| r.given == Some(newest))
    }

    /// ADR-0190 Amendment E: `attempt` is being given (`None`) or was (`Some`, its senders as they were right before it).
    fn awaits_start(&self, attempt: &Attempt, senders: Option<Vec<agora_mesh::broker::Overdue>>) {
        if let Some(r) = self
            .s()
            .runs
            .get_mut(&attempt.agent)
            .filter(|r| r.run == attempt.run)
        {
            r.awaits_start = senders.map(|senders| (attempt.clone(), senders));
        }
    }

    /// ADR-0190 Amendment E: the run said that its last notice began a turn: the senders to tell, once, and the notice's route. A sender
    /// told the same of the same items before (a repeated notice) is left out.
    pub(crate) fn take_started(
        &self,
        id: &AgentId,
        run: Option<[u8; 16]>,
    ) -> Option<(Vec<agora_mesh::broker::Overdue>, &'static str)> {
        let (attempt, senders) = self
            .s()
            .runs
            .get_mut(id)
            .filter(|r| r.run == run)?
            .awaits_start
            .take()?;
        let started = HostOutcome::Accepted {
            turn_started: true,
            reason: crate::host_notice::Reason::Ok,
        };
        let route = route_word(Some(attempt.route));
        Some((self.changed_receipts(&attempt, senders, started), route))
    }

    /// Repeating a failed wake must not fill a sender's inbox. A new item, a partial read
    /// or a change to the acknowledgement gives that sender one more outcome.
    fn changed_receipts(
        &self,
        attempt: &Attempt,
        mut senders: Vec<agora_mesh::broker::Overdue>,
        outcome: HostOutcome,
    ) -> Vec<agora_mesh::broker::Overdue> {
        let mut state = self.s();
        let Some(run) = state
            .runs
            .get_mut(&attempt.agent)
            .filter(|r| r.run == attempt.run)
        else {
            return Vec::new();
        };
        let mut next = HashMap::new();
        senders.retain(|sender| {
            let value = (sender.count, outcome);
            next.insert(sender.newest, value);
            run.receipts.get(&sender.newest) != Some(&value)
        });
        run.receipts = next;
        senders
    }

    // Per-run enrollment has its own consent. The early exception always needs the leader.
    fn needs_leader(&self, attempt: &Attempt) -> bool {
        attempt.before_first_turn
            || (attempt.standby
                && attempt.route.is_terminal()
                && self.wake_terminal() == WakeTerminal::Leader
                && !self.standby_enrolled(&attempt.agent, attempt.run))
    }

    // Called at the last consent check. Hooks that already claimed the item take precedence.
    fn claim_leader(&self, attempt: &Attempt) -> bool {
        if self.standby_enrolled(&attempt.agent, attempt.run)
            || self.standby_declined(&attempt.agent, attempt.run)
        {
            return false;
        }
        let mut state = self.s();
        if state.wake != WakeTerminal::Leader {
            return false;
        }
        let Some(r) = state.runs.get_mut(&attempt.agent) else {
            return false;
        };
        if !r.in_flight
            || r.run != attempt.run
            || r.worked == attempt.before_first_turn
            || r.told.is_some_and(|(_, newest)| newest >= attempt.newest)
            || r.hook_seen >= attempt.newest
            || r.leader_claim
                .is_some_and(|newest| newest >= attempt.newest)
        {
            return false;
        }
        r.leader_claim = Some(attempt.newest);
        true
    }

    /// A notice [`Self::tick`] gave is over: recorded in the audit, and a delivered one starts the repeat time.
    pub fn finished(&self, attempt: &Attempt, outcome: Outcome, now: Instant) {
        // ADR-0190 decision 3: a host's `unread: 0` is not a wake: it says nothing to senders (`tried` stays as it was) and is never
        // audited, however it ended.
        let clearing = attempt.count == 0 && attempt.route == Route::Host;
        {
            let mut s = self.s();
            let repeat = s.timing.repeat;
            if let Some(r) = s
                .runs
                .get_mut(&attempt.agent)
                .filter(|r| r.run == attempt.run)
            {
                r.in_flight = false;
                if let Outcome::Host(host) = outcome {
                    use agora_protocol::v1::UnreadWakeOutcome;
                    r.host_outcome = match host {
                        HostOutcome::Accepted { turn_started, .. } if !clearing => Some((
                            attempt.newest,
                            if turn_started {
                                UnreadWakeOutcome::Started
                            } else {
                                UnreadWakeOutcome::AcceptedWaiting
                            },
                        )),
                        _ => None,
                    };
                }
                if matches!(outcome, Outcome::Skipped(_)) && r.leader_claim == Some(attempt.newest)
                {
                    r.leader_claim = None;
                }
                match outcome {
                    Outcome::Skipped(Skip::OccupiedBox) => {
                        r.in_the_way = Some((now, agora_protocol::v1::UnreadBox::HoldsText));
                    }
                    Outcome::Skipped(Skip::Narrow) => {
                        r.in_the_way = Some((now, agora_protocol::v1::UnreadBox::TooNarrow));
                    }
                    // No look at the box was taken: what the last one saw stays.
                    Outcome::Skipped(
                        Skip::Busy
                        | Skip::Input
                        | Skip::Consent
                        | Skip::Budget
                        | Skip::NoLeader
                        | Skip::FirstTurn
                        | Skip::Fault,
                    ) => {}
                    _ => r.in_the_way = None,
                }
                if !clearing {
                    r.tried = Some((
                        route_word(Some(attempt.route)),
                        match outcome {
                            Outcome::Skipped(skip) => skip.word(),
                            // Reached it: what still waits was not read. (`Hook` and a stand's lines are only audited, never a
                            // finished try.)
                            Outcome::Typed
                            | Outcome::Confirmed
                            | Outcome::Sent
                            | Outcome::Hook(_)
                            | Outcome::Stand(_)
                            | Outcome::StandRefused(_)
                            | Outcome::Host(HostOutcome::Accepted { .. } | HostOutcome::Cleared) => {
                                "not_read"
                            }
                            Outcome::Host(HostOutcome::Declined(reason)) => reason.word(),
                            Outcome::Host(HostOutcome::Unanswered | HostOutcome::NoReader) => {
                                "unreached"
                            }
                        },
                    ));
                }
                if matches!(outcome, Outcome::Typed | Outcome::Confirmed | Outcome::Sent)
                    || matches!(outcome, Outcome::Host(HostOutcome::Accepted { .. }))
                {
                    r.told = Some((now, attempt.newest));
                    // t-15534: a telling again counts; any other telling that reached the run starts the count anew.
                    r.again = attempt.again;
                    r.given = (!matches!(outcome, Outcome::Host(_))).then_some(attempt.newest);
                    r.newer_since = None;
                    r.held_until = None;
                }
                // ADR-0190 decision 3: a host wake that reached the host counts in the budget whether it took it or not; one that
                // reached no connection does not.
                let sent = matches!(outcome, Outcome::Typed | Outcome::Confirmed | Outcome::Sent)
                    || matches!(
                        outcome,
                        Outcome::Host(
                            HostOutcome::Accepted { .. }
                                | HostOutcome::Declined(_)
                                | HostOutcome::Unanswered
                        )
                    );
                if sent && attempt.standby {
                    r.wakes.push_back(now);
                }
                // A host that is busy, waits for an approval, is off or rate-limited, or did not answer: the 5 minute gap, not the
                // next idle moment (never typed instead).
                if matches!(
                    outcome,
                    Outcome::Host(
                        HostOutcome::Declined(_) | HostOutcome::Unanswered | HostOutcome::NoReader
                    )
                ) {
                    r.held_until = Some(now + repeat);
                }
            }
        }
        if matches!(outcome, Outcome::Typed | Outcome::Confirmed | Outcome::Sent)
            || matches!(outcome, Outcome::Host(HostOutcome::Accepted { .. }))
        {
            self.left().clear(&attempt.agent);
        }
        let path = self.audit.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(path) = path.filter(|_| !clearing) {
            match outcome {
                // ADR-0190 decision 3, t-11064: `host_notice <agent> count=<n> <accepted turn_started|accepted not_started
                // reason=<word>|reason|unreached>`; `unread: 0` is not a wake.
                Outcome::Host(HostOutcome::Cleared) => {}
                Outcome::Host(host) => {
                    let words = again_words(host.words(), attempt.again);
                    audit_line(
                        &path,
                        crate::daemon::now_ms(),
                        "host_notice",
                        &attempt.agent,
                        attempt.count,
                        &words,
                    );
                }
                outcome => audit_line(
                    &path,
                    crate::daemon::now_ms(),
                    "mesh_notice",
                    &attempt.agent,
                    attempt.count,
                    &again_words(outcome.words(), attempt.again),
                ),
            }
        }
    }
}

/// One line of the node's own record, `<ms> mesh_notice <agent> count=<n> <outcome>` (owner-only, best effort: a full disk does not
/// stop a notice). Never any text of a message. Past [`AUDIT_MAX_BYTES`] the file is moved aside first (one older file kept). The line
/// is written whole in one write on a file opened for appending, so lines of notices finishing at once never interleave (t-2311).
pub fn audit(path: &Path, now_ms: u64, agent: &AgentId, count: usize, outcome: Outcome) {
    audit_line(path, now_ms, "mesh_notice", agent, count, &outcome.words());
}

/// t-6322 (ADR-0167 Amendment B point 5): one line of a resume for mail tried, `<ms> mesh_resume <agent> count=<n> <outcome>`
/// (`resumed senders=<n> fresh=<0|1>`, or `skipped reason=<why>`), in the same file and under the same rules as [`audit`].
pub fn audit_resume(path: &Path, now_ms: u64, agent: &AgentId, count: usize, outcome: &str) {
    audit_line(path, now_ms, "mesh_resume", agent, count, outcome);
}

/// ADR-0213: `mesh.unasked_tools` changed on this machine (`agent` `None`), or `agent` was started with its rules.
pub fn audit_unasked(path: &Path, now_ms: u64, agent: Option<&AgentId>, on: bool) {
    let machine = AgentId::new("machine");
    let outcome = if on { "messages" } else { "off" };
    audit_line(
        path,
        now_ms,
        "unasked_tools",
        agent.unwrap_or(&machine),
        0,
        outcome,
    );
}

/// ADR-0213: whether the last change the audit file holds turned `mesh.unasked_tools` on; `false` when it holds none.
pub fn last_unasked(path: &Path) -> bool {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .rev()
        .find_map(|l| l.split_once(' ')?.1.strip_prefix("unasked_tools machine "))
        .is_some_and(|rest| rest.ends_with(" messages"))
}

fn audit_line(path: &Path, now_ms: u64, tag: &str, agent: &AgentId, count: usize, outcome: &str) {
    let id = agent.as_str();
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'))
    {
        return;
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() > AUDIT_MAX_BYTES) {
        let mut old = path.as_os_str().to_owned();
        old.push(".1");
        let _ = std::fs::rename(path, PathBuf::from(old));
    }
    let line = format!("{now_ms} {tag} {id} count={count} {outcome}\n");
    if let Ok(mut f) = agora_platform::open_append_owner_created(path) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// t-15534: an audit line's outcome words, with `again=<n>` for a telling again ([`STANDBY_AGAIN`]).
fn again_words(words: String, again: u8) -> String {
    if again == 0 {
        words
    } else {
        format!("{words} again={again}")
    }
}

/// t-6322: `critical` or `exhausted` when a window of `kind` in `windows` not reset by `now_ms` says so (the worst of them).
fn plan_level(windows: &[(String, u32, u64)], kind: &str, now_ms: u64) -> Option<&'static str> {
    windows
        .iter()
        .filter(|(k, _, resets)| k == kind && (*resets == 0 || *resets > now_ms))
        .map(|(_, p, _)| *p)
        .max()
        .map(crate::quota_routes::level)
        .filter(|l| matches!(*l, "critical" | "exhausted"))
}

/// t-15534: whether `kind`'s plan window is spent now ([`plan_level`]): a telling again waits for its reset.
fn plan_spent(windows: &[(String, u32, u64)], kind: &str, now_ms: u64) -> bool {
    plan_level(windows, kind, now_ms).is_some()
}

/// t-15546: how many wakes a run of `kind` may get in which time: the machine's number, but never more than [`STANDBY_BUDGET`] while
/// its plan is nearly or fully used, or its kind is not known yet. So a number the owner raised never wakes such an agent.
fn hour_budget(
    set: Option<(usize, Duration)>,
    windows: &[(String, u32, u64)],
    kind: Option<&str>,
    now_ms: u64,
) -> (usize, Duration) {
    let (wakes, window) = set.unwrap_or((STANDBY_BUDGET, STANDBY_WINDOW));
    // Only a raised number asks for the plan.
    if wakes > STANDBY_BUDGET && kind.is_none_or(|k| plan_spent(windows, k, now_ms)) {
        return (STANDBY_BUDGET, window);
    }
    (wakes, window)
}

/// The outcome words of a `host_notice` audit line (`<ms> host_notice <agent> count=<n> <outcome...>`, t-11064).
fn host_notice_outcome(line: &str) -> Option<&str> {
    line.split(' ').nth(4)
}

/// Whether a `host_notice` line names an accepted wake: `accepted`, `accepted turn_started` or
/// `accepted not_started reason=<word>` (the first two and the old `accepted` line all start with this outcome word).
fn host_notice_accepted(line: &str) -> bool {
    host_notice_outcome(line) == Some("accepted")
}

/// Whether a `host_notice` line names an unreached wake.
fn host_notice_unreached(line: &str) -> bool {
    host_notice_outcome(line) == Some("unreached")
}

/// ADR-0167, for `agora doctor`: the agents whose standby wakes stopped at the budget within the last [`STANDBY_WINDOW`] before
/// `now_ms` and that have had no notice sent (`sent`, or for a terminal agent `confirmed`) since, read from the audit file in `data_dir`, sorted.
pub fn over_budget(data_dir: &Path, now_ms: u64) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(data_dir.join(AUDIT_FILE)) else {
        return Vec::new();
    };
    let since =
        now_ms.saturating_sub(u64::try_from(STANDBY_WINDOW.as_millis()).unwrap_or(u64::MAX));
    let mut held = std::collections::BTreeSet::new();
    for line in text.lines() {
        let mut words = line.split(' ');
        let (Some(at), Some(tag @ ("mesh_notice" | "host_notice")), Some(id)) =
            (words.next(), words.next(), words.next())
        else {
            continue;
        };
        if at.parse::<u64>().map_or(true, |at| at < since) {
            continue;
        }
        if tag == "mesh_notice" && line.ends_with(" skipped reason=budget") {
            held.insert(id.to_string());
        } else if line.ends_with(" sent")
            || line.ends_with(" confirmed")
            // ADR-0190: a host-mode run's wake its host took (`accepted`, `accepted turn_started` or
            // `accepted not_started reason=<word>`, t-11064).
            || (tag == "host_notice" && host_notice_accepted(line))
        {
            held.remove(id);
        }
    }
    held.into_iter().collect()
}

/// ADR-0190 (the maintainer's answer 4), for `agora doctor`: the host-mode runs whose last wake within [`STANDBY_WINDOW`] before
/// `now_ms` reached no host (`host_notice … unreached`: no connection took it, or the host never answered), read from the audit file
/// in `data_dir`, sorted. Their mail is never typed into them instead; a later wake the host takes clears it.
pub fn host_unreached(data_dir: &Path, now_ms: u64) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(data_dir.join(AUDIT_FILE)) else {
        return Vec::new();
    };
    let since =
        now_ms.saturating_sub(u64::try_from(STANDBY_WINDOW.as_millis()).unwrap_or(u64::MAX));
    let mut last = std::collections::BTreeMap::new();
    for line in text.lines() {
        let mut words = line.split(' ');
        let (Some(at), Some("host_notice"), Some(id)) = (words.next(), words.next(), words.next())
        else {
            continue;
        };
        if at.parse::<u64>().is_ok_and(|at| at >= since) {
            last.insert(id.to_string(), host_notice_unreached(line));
        }
    }
    last.into_iter()
        .filter_map(|(id, unreached)| unreached.then_some(id))
        .collect()
}

/// ADR-0190 slice 6: the longest unknown host event word kept in the audit; a longer one is cut.
pub const HOST_EVENT_WORD_MAX: usize = 32;

/// ADR-0190 slice 6: `event` as the audit keeps it: lowercase letters, digits, `_`, `.` and `-` only (anything else becomes `?`), at most
/// [`HOST_EVENT_WORD_MAX`] characters. The word is the host's own, untrusted: it never brings a space, a line break or a control
/// character into the file, and stays short.
pub fn host_event_word(event: &str) -> String {
    event
        .chars()
        .take(HOST_EVENT_WORD_MAX)
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '-') {
                c
            } else {
                '?'
            }
        })
        .collect()
}

/// ADR-0190 slice 6: one line for an event word a host reported that this node does not know, `<ms> host_event <agent> count=1
/// unknown event=<word>` ([`host_event_word`]), in the same file and under the same rules as [`audit`]. The caller writes it once per
/// run and word, and only for a report the node took.
pub fn audit_host_event(path: &Path, now_ms: u64, agent: &AgentId, event: &str) {
    let outcome = format!("unknown event={}", host_event_word(event));
    audit_line(path, now_ms, "host_event", agent, 1, &outcome);
}

/// ADR-0190 slice 6, for `agora doctor`: how many unknown host event lines ([`audit_host_event`]) the audit file in `data_dir` holds
/// within [`STANDBY_WINDOW`] before `now_ms`, and the newest word. `None` when there are none.
pub fn host_unknown_events(data_dir: &Path, now_ms: u64) -> Option<(usize, String)> {
    let text = std::fs::read_to_string(data_dir.join(AUDIT_FILE)).ok()?;
    let since =
        now_ms.saturating_sub(u64::try_from(STANDBY_WINDOW.as_millis()).unwrap_or(u64::MAX));
    let mut found = None;
    let mut count = 0;
    for line in text.lines() {
        let mut words = line.split(' ');
        let (Some(at), Some("host_event"), Some(_id)) = (words.next(), words.next(), words.next())
        else {
            continue;
        };
        let Some(word) = line.rsplit_once(" unknown event=").map(|(_, w)| w) else {
            continue;
        };
        if at.parse::<u64>().is_ok_and(|at| at >= since) {
            count += 1;
            found = Some(word.to_string());
        }
    }
    found.map(|word| (count, word))
}

/// For `agora doctor`: the agents whose latest recorded wake attempt, within [`REPEAT`] before `now_ms`, found their input box
/// already holding text, sorted.
pub(crate) fn recent_occupied_boxes(data_dir: &Path, now_ms: u64) -> Vec<String> {
    recent_skips(
        data_dir,
        now_ms,
        " skipped reason=not_ready state=idle ready=no box=occupied",
    )
}

/// [`recent_occupied_boxes`] for the agents whose box had no room even for the short notice ([`short_text`]).
pub(crate) fn recent_narrow_boxes(data_dir: &Path, now_ms: u64) -> Vec<String> {
    recent_skips(data_dir, now_ms, " skipped reason=narrow")
}

/// The agents whose latest recorded wake attempt within [`REPEAT`] before `now_ms` has a line that ends with `ending`, sorted.
fn recent_skips(data_dir: &Path, now_ms: u64, ending: &str) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(data_dir.join(AUDIT_FILE)) else {
        return Vec::new();
    };
    let since = now_ms.saturating_sub(u64::try_from(REPEAT.as_millis()).unwrap_or(u64::MAX));
    let mut found = std::collections::BTreeSet::new();
    for line in text.lines() {
        let mut words = line.split(' ');
        let (Some(at), Some("mesh_notice"), Some(id), Some(count), Some(outcome)) = (
            words.next(),
            words.next(),
            words.next(),
            words.next(),
            words.next(),
        ) else {
            continue;
        };
        if !count.starts_with("count=")
            || !at
                .parse::<u64>()
                .is_ok_and(|at| (since..=now_ms).contains(&at))
        {
            continue;
        }
        if line.ends_with(ending) {
            found.insert(id.to_string());
        } else if matches!(
            outcome,
            "skipped" | "typed" | "confirmed" | "sent" | "hook_context" | "hook_block"
        ) {
            found.remove(id);
        }
    }
    found.into_iter().collect()
}

/// t-6331, for `agora doctor`: the agents standing by in their `Stop` hook now, read from the audit file in `data_dir`: those whose
/// last stand line within [`crate::hook_mail::STAND_MAX`] before `now_ms` says `stand parked` (a node that ended with a stand open
/// leaves its line, which drops out of the window), sorted.
pub fn standing(data_dir: &Path, now_ms: u64) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(data_dir.join(AUDIT_FILE)) else {
        return Vec::new();
    };
    let since = now_ms
        .saturating_sub(u64::try_from(crate::hook_mail::STAND_MAX.as_millis()).unwrap_or(u64::MAX));
    let mut open = std::collections::BTreeSet::new();
    for line in text.lines() {
        let mut words = line.split(' ');
        let (Some(at), Some("mesh_notice"), Some(id)) = (words.next(), words.next(), words.next())
        else {
            continue;
        };
        if at.parse::<u64>().map_or(true, |at| at < since) {
            continue;
        }
        if line.ends_with(" stand parked") {
            open.insert(id.to_string());
        } else if line.contains(" stand ended=") {
            open.remove(id);
        }
    }
    open.into_iter().collect()
}

/// t-6322 (ADR-0167 Amendment B point 7), for `agora doctor`: the resumes for mail the record holds ([`audit_resume`]).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ResumeRecord {
    /// The latest `resumed` within the last day: the agent and when.
    pub last: Option<(String, u64)>,
    /// The agents a bound held back within the last hour (`resume_budget`, `machine_budget`, `plan_limit`) and not resumed since,
    /// sorted.
    pub held: Vec<String>,
}

/// t-6322: reads [`ResumeRecord`] from the audit file in `data_dir` as of `now_ms`.
pub fn resume_record(data_dir: &Path, now_ms: u64) -> ResumeRecord {
    let Ok(text) = std::fs::read_to_string(data_dir.join(AUDIT_FILE)) else {
        return ResumeRecord::default();
    };
    let day = now_ms.saturating_sub(24 * 60 * 60 * 1000);
    let hour = now_ms.saturating_sub(60 * 60 * 1000);
    let mut out = ResumeRecord::default();
    let mut held = std::collections::BTreeSet::new();
    for line in text.lines() {
        let mut words = line.split(' ');
        let (Some(at), Some("mesh_resume"), Some(id)) = (words.next(), words.next(), words.next())
        else {
            continue;
        };
        let Ok(at) = at.parse::<u64>() else {
            continue;
        };
        let outcome = words.nth(1).unwrap_or("");
        if outcome == "resumed" {
            held.remove(id);
            if at >= day && out.last.as_ref().is_none_or(|(_, t)| at >= *t) {
                out.last = Some((id.to_string(), at));
            }
        } else if at >= hour
            && [
                " skipped reason=resume_budget",
                " skipped reason=machine_budget",
                " skipped reason=plan_limit",
            ]
            .iter()
            .any(|w| line.ends_with(w))
        {
            held.insert(id.to_string());
        }
    }
    out.held = held.into_iter().collect();
    out
}

/// Delivers `attempt` on a thread of its own (a terminal agent's looks pause; an adapter's answer is waited for), then tells
/// `notices`. A structured agent gets it as a prompt only while it is between turns (never queued behind one), shown in the
/// conversation as the node's notice (ADR-0167); a terminal agent by the startup rule ([`crate::spawn::deliver_by_rule`]). Neither
/// counts as a person's input (it does not end an `inbox_wait`: an agent in one gets no notice).
pub fn deliver(
    supervisor: &Arc<Mutex<Supervisor>>,
    chat: &Arc<crate::chat::ChatBoard>,
    notices: &Arc<Notices>,
    mesh: &Arc<crate::mesh_server::MeshServer>,
    attempt: Attempt,
) {
    let (sup, chat, done) = (
        Arc::clone(supervisor),
        Arc::clone(chat),
        Arc::clone(notices),
    );
    let spawned = std::thread::Builder::new()
        .name("agora-mesh-notice".into())
        .spawn({
            let attempt = attempt.clone();
            let mesh = Arc::downgrade(mesh);
            move || {
                done.awaits_start(&attempt, None);
                let mut senders = Vec::new();
                // A panic on the way is a skipped try: the run is never left with a notice in flight for good.
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    // Recheck the leader and unread item outside the supervisor lock. A hook or
                    // inbox_wait may already have taken it since the scheduler made this attempt.
                    let leader_checked = done.needs_leader(&attempt);
                    let mut leader = None;
                    if leader_checked {
                        let still_waiting = mesh.upgrade().is_some_and(|mesh| {
                            let agent = &attempt.agent;
                            // ADR-0192: with no leader known, only the owner's message to every agent that asked to wake.
                            leader = mesh.leaders_of(std::slice::from_ref(agent)).pop().flatten();
                            let (count, newest, _) = match &leader {
                                Some(leader) => mesh.unread_from_leader(agent, leader),
                                None => mesh.unread_wake_broadcasts(agent),
                            };
                            count > 0
                                && newest == attempt.newest
                                && mesh.reach_of(std::slice::from_ref(agent)).get(agent)
                                    == Some(&agora_mesh::broker::REACH_WAKE)
                        });
                        if !still_waiting {
                            return Outcome::Skipped(Skip::Consent);
                        }
                    }
                    // ADR-0190 Amendment E: taken before the notice, as the agent may read its mail at once.
                    if attempt.route != Route::Host && (!leader_checked || leader.is_some()) {
                        if let Some(mesh) = mesh.upgrade() {
                            senders =
                                mesh.turn_senders(&attempt.agent, attempt.newest, leader.as_ref());
                        }
                    }
                    match attempt.route {
                        Route::Terminal => terminal(&sup, &attempt, &done, leader_checked),
                        Route::Structured => structured(&sup, &chat, &done, &attempt),
                        Route::Host => host(
                            &sup,
                            mesh.upgrade().as_deref(),
                            &attempt,
                            &done,
                            leader_checked,
                            leader.as_ref(),
                        ),
                    }
                }))
                .unwrap_or(Outcome::Skipped(Skip::Fault));
                done.finished(&attempt, outcome, Instant::now());
                if matches!(outcome, Outcome::Typed | Outcome::Confirmed | Outcome::Sent) {
                    done.awaits_start(&attempt, Some(senders));
                }
            }
        });
    if spawned.is_err() {
        notices.finished(&attempt, Outcome::Skipped(Skip::Fault), Instant::now());
    }
}

/// ADR-0190 decision 3 (slice 4): the host path. The wake is posted for every connection of the run past `initialize` to write
/// (counts and words only, never text), and its acknowledgement is waited for: 5 s from the first write, then once more under the
/// same `notice_id`, then unreached. A run whose mode is no longer host mode (it ended, or was started again in screen mode) is gone.
/// `unread: 0` is posted and not waited for. Right before it is posted the checks a typed wake makes are made again (agent-249's S4
/// read): the run is still the one the attempt was made for, and a standby wake still has the owner's consent, the leader rule's
/// answer and the quiet time (a person's key in the host's own screen is input).
fn host(
    sup: &Mutex<Supervisor>,
    mesh: Option<&crate::mesh_server::MeshServer>,
    attempt: &Attempt,
    notices: &Notices,
    leader_checked: bool,
    leader: Option<&(String, String)>,
) -> Outcome {
    use crate::host_notice::{self, Waited};
    let Some(mesh) = mesh else {
        return Outcome::Skipped(Skip::Gone);
    };
    let refused = {
        let s = sup.lock().unwrap_or_else(|e| e.into_inner());
        host_refusal(
            attempt,
            notices,
            leader_checked,
            HostRun {
                host_mode: s.host_protocol(&attempt.agent).is_some(),
                run: s.live_run_id(&attempt.agent),
                last_input: s.terminal_last_input(&attempt.agent),
            },
        )
    };
    if let Some(skip) = refused {
        return Outcome::Skipped(skip);
    }
    // A leader-only wake with no known leader counted only a person’s broadcast.
    let senders = if attempt.count > 0 && (!leader_checked || leader.is_some()) {
        mesh.wake_senders(&attempt.agent, attempt.newest, leader)
    } else {
        Vec::new()
    };
    let tell = |outcome| {
        let changed = notices.changed_receipts(attempt, senders, outcome);
        mesh.tell_wake_senders(&changed, outcome);
    };
    let notices = mesh.host_notices();
    let notice_id = host_notice::new_notice_id();
    if attempt.count == 0 {
        let line = host_notice::unread_line(0, 0, &[], &notice_id);
        notices.post(
            &attempt.agent,
            attempt.run,
            &notice_id,
            line,
            false,
            Instant::now(),
        );
        return Outcome::Host(HostOutcome::Cleared);
    }
    let unread = mesh
        .unread_of(std::slice::from_ref(&attempt.agent))
        .pop()
        .and_then(|(_, unread)| unread)
        .unwrap_or_default();
    // The count is the attempt's (what the audit and the budget name); `direct` and `kinds` are from the look right before, so
    // `direct` is held to the count: the line never says more direct items than items.
    let line = host_notice::unread_line(
        attempt.count,
        unread.direct.min(attempt.count),
        &unread.kinds,
        &notice_id,
    );
    for _ in 0..2 {
        let generation = notices.post(
            &attempt.agent,
            attempt.run,
            &notice_id,
            line.clone(),
            true,
            Instant::now(),
        );
        let waited = notices.wait(
            &attempt.agent,
            generation,
            host_notice::WRITE_WAIT,
            host_notice::ACK_WAIT,
        );
        let outcome = match waited {
            Waited::Unanswered => continue,
            Waited::Acked(ack) if ack.accepted => HostOutcome::Accepted {
                turn_started: ack.turn_started,
                reason: ack.reason,
            },
            Waited::Acked(ack) => HostOutcome::Declined(ack.reason),
            Waited::NoReader => HostOutcome::NoReader,
            Waited::Replaced => return Outcome::Skipped(Skip::Gone),
        };
        notices.clear(&attempt.agent, Some(generation));
        tell(outcome);
        return Outcome::Host(outcome);
    }
    notices.clear(&attempt.agent, None);
    tell(HostOutcome::Unanswered);
    Outcome::Host(HostOutcome::Unanswered)
}

/// What [`host`] reads of the run under the supervisor's lock right before a wake is posted.
struct HostRun {
    host_mode: bool,
    run: Option<[u8; 16]>,
    last_input: Option<Instant>,
}

/// Why a host wake is not posted now, as a typed wake is not typed: the run is not the attempt's any more, or not in host mode
/// (`Gone`: another run's acknowledgement could only be stale); a standby wake lost the owner's consent or the leader rule's answer
/// (`Consent`: an owner's off between the tick and now holds), or input reached the run within the quiet time (`Input`). An
/// `unread: 0` needs no consent.
fn host_refusal(
    attempt: &Attempt,
    notices: &Notices,
    leader_checked: bool,
    now: HostRun,
) -> Option<Skip> {
    if !now.host_mode || now.run != attempt.run {
        return Some(Skip::Gone);
    }
    if !attempt.standby || attempt.count == 0 {
        return None;
    }
    if !notices.standby_consents(&attempt.agent, attempt.run, Route::Host)
        || leader_checked != notices.needs_leader(attempt)
        || (leader_checked && !notices.claim_leader(attempt))
    {
        return Some(Skip::Consent);
    }
    now.last_input
        .is_some_and(|at| at.elapsed() < notices.quiet())
        .then_some(Skip::Input)
}

/// Runs its closure when dropped: at the end of its scope, or while a panic unwinds through it.
struct OnDrop<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f();
        }
    }
}

/// The terminal path: the startup rule, with the agent marked as having a notice typed into it from the first look until the Enter
/// (review F3: a person's `AgentPrompt` waits for it and a held dispatch prompt is not pasted, so neither lands in the box with it).
fn terminal(
    sup: &Mutex<Supervisor>,
    attempt: &Attempt,
    notices: &Notices,
    leader_checked: bool,
) -> Outcome {
    let lock = || sup.lock().unwrap_or_else(|e| e.into_inner());
    {
        let mut s = lock();
        // ADR-0167 Amendment A: a standby wake is typed only into the run the owner consented to (enrolled, or covered by the
        // machine's line and not declined), and only while no input reached the terminal for the quiet time; both checked again
        // under the lock the typing is marked under. Only the notices' own state is read here, never the mesh's or a team's.
        if attempt.standby {
            if s.live_run_id(&attempt.agent) != attempt.run
                || !notices.standby_consents(&attempt.agent, attempt.run, Route::Terminal)
                || leader_checked != notices.needs_leader(attempt)
                || (leader_checked && !notices.claim_leader(attempt))
            {
                return Outcome::Skipped(Skip::Consent);
            }
            let quiet = notices.quiet();
            if s.terminal_last_input(&attempt.agent)
                .is_some_and(|at| at.elapsed() < quiet)
            {
                return Outcome::Skipped(Skip::Input);
            }
        }
        if !s.notice_begin(&attempt.agent) {
            return Outcome::Skipped(Skip::Busy);
        }
    }
    // Ended however the rule ends, a panic included, so the agent is never left marked as having a notice typed into it.
    let (delivered, seen) = {
        let _typing = OnDrop(Some(|| lock().notice_end(&attempt.agent)));
        let short = short_text();
        let type_in = |text: &str| {
            let (typed, seen) =
                crate::spawn::deliver_by_rule_seen(sup, &attempt.agent, text, true, || {});
            (typed.map(|()| Outcome::Typed), seen)
        };
        // The box reads one line and has no room for the notice now: nothing was typed, and the short one is, by the same rule. That
        // one measures again, and gets its Enter only while the box shows exactly it.
        let (delivered, seen) = match type_in(&attempt.text) {
            (Err(StartupRefusal::Narrow), _) => type_in(&short),
            other => other,
        };
        match (delivered, seen) {
            (Err(StartupRefusal::NotReady), Some(c)) if c.state == Some(AgentState::Idle) => {
                confirm_left(sup, attempt, notices, [&attempt.text, &short])
                    .unwrap_or((Err(StartupRefusal::NotReady), Some(c)))
            }
            other => other,
        }
    };
    // One look at the idle box supplies both the audit and the old counted notice's status (t-2555). Nothing in the box is entered.
    if let (Err(StartupRefusal::NotReady), Some(c)) = (&delivered, seen) {
        if c.state == Some(AgentState::Idle) && !c.shows {
            let box_state = lock().inspect_input_box(&attempt.agent, |text| {
                (
                    !text.trim().is_empty(),
                    crate::notice_box::is_old_notice(text),
                )
            });
            if let Some((occupied, old)) = box_state {
                notices.old_notice_seen(&attempt.agent, old);
                if occupied && !c.ready {
                    return Outcome::Skipped(Skip::OccupiedBox);
                }
            }
        }
    }
    match delivered {
        Ok(outcome) => outcome,
        Err(refusal) => Outcome::Skipped(Skip::from_refusal(refusal, seen)),
    }
}

/// The Enter of a notice an earlier try left in the idle agent's box: whichever of `texts` (the node's own two notices; the pane may
/// have had another width then) the box holds exactly. `None` when it holds neither: any other text in the box gets nothing.
fn confirm_left(
    sup: &Mutex<Supervisor>,
    attempt: &Attempt,
    notices: &Notices,
    texts: [&str; 2],
) -> Option<(Result<Outcome, StartupRefusal>, Option<ScreenCheck>)> {
    let lock = || sup.lock().unwrap_or_else(|e| e.into_inner());
    // t-2542: the `[[typed]]` rules see it there: only its Enter, by the rule's own looks.
    let shown = texts.into_iter().find(|text| {
        lock()
            .screen_check(&attempt.agent, text)
            .is_some_and(|c| c.state == Some(AgentState::Idle) && c.shows)
    });
    if let Some(text) = shown {
        let (confirmed, seen) = crate::spawn::confirm_by_rule_seen(sup, &attempt.agent, text);
        return Some((confirmed.map(|()| Outcome::Confirmed), seen));
    }
    // t-6321: the `[[typed]]` rules do not see it (a screen they do not know): its Enter all the same, by the box as `input_box` reads
    // it, so one unconfirmed try never leaves the agent unreachable. Never within the quiet time after input reached the terminal (a
    // person's key, checked again here for every try, not only a standby wake's), so a box someone is working in gets no Enter.
    if lock()
        .terminal_last_input(&attempt.agent)
        .is_some_and(|at| at.elapsed() < notices.quiet())
    {
        return None;
    }
    let text = texts.into_iter().find(|text| {
        lock().inspect_input_box(&attempt.agent, |t| {
            crate::notice_box::is_own_notice(t, text)
        }) == Some(true)
    })?;
    let seen = lock().screen_check(&attempt.agent, text);
    let confirmed = crate::spawn::confirm_own_box(sup, &attempt.agent, text);
    Some((confirmed.map(|()| Outcome::Confirmed), seen))
}

/// The structured path: the prompt, sent only between turns. The adapter is told it comes from the mesh (`INPUT_SOURCE_MESH`,
/// ADR-0167), and the conversation shows the node's notice (`mesh.inbox_notice`), never a prompt entry the person did not send.
fn structured(
    sup: &Mutex<Supervisor>,
    chat: &crate::chat::ChatBoard,
    notices: &Notices,
    attempt: &Attempt,
) -> Outcome {
    let call = {
        let mut s = sup.lock().unwrap_or_else(|e| e.into_inner());
        // ADR-0167: a standby wake goes only to the run the owner enrolled, checked again under the lock it is prepared under; the
        // call it makes is bound to that adapter, so a restart after this check cannot redirect it.
        if attempt.standby
            && (s.live_run_id(&attempt.agent) != attempt.run
                || !notices.standby_enrolled(&attempt.agent, attempt.run))
        {
            return Outcome::Skipped(Skip::Consent);
        }
        let call = s.adapter_submit_between_turns(&attempt.agent, &attempt.text, true);
        if let Ok(Some(call)) = &call {
            s.adapter_wake(&attempt.agent, call);
        }
        call
    };
    let call = match call {
        Ok(Some(call)) => call,
        Ok(None) => return Outcome::Skipped(Skip::InTurn),
        Err(crate::supervisor::SupervisorError::NotFound(_)) => {
            return Outcome::Skipped(Skip::Gone)
        }
        Err(_) => return Outcome::Skipped(Skip::Failed),
    };
    match tell(sup, chat, &attempt.agent, call, crate::chat::INBOX_NOTICE) {
        true => Outcome::Sent,
        false => Outcome::Skipped(Skip::Failed),
    }
}

/// Makes `call`, a prompt of the node's own to a structured agent between turns; its conversation shows the notice `code` in place of a
/// prompt entry. Whether it went out: when not, nothing of it stays.
pub(crate) fn tell(
    sup: &Mutex<Supervisor>,
    chat: &crate::chat::ChatBoard,
    agent: &AgentId,
    call: crate::supervisor::AdapterCall,
    code: &'static str,
) -> bool {
    let failed = |generation| {
        sup.lock()
            .unwrap_or_else(|e| e.into_inner())
            .adapter_send_failed(agent, generation);
    };
    let generation = call.generation();
    let entry = chat.push_told_notice(agent, code, crate::daemon::now_ms());
    match call.run() {
        Ok(()) => true,
        Err(crate::supervisor::SupervisorError::NoAnswer {
            kind,
            waited_ms,
            given: true,
            ..
        }) => {
            // ADR-0110 decision 6: a prompt the adapter did not answer in time may be held by it: it stays, marked as not confirmed.
            chat.unconfirmed(agent, entry, &kind, waited_ms, crate::daemon::now_ms());
            failed(generation);
            true
        }
        Err(_) => {
            chat.retract(agent, entry);
            failed(generation);
            false
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn unread(count: usize, newest: u64, at_ms: u64) -> Option<Unread> {
        Some(Unread {
            count,
            newest,
            oldest_at_ms: at_ms,
            ..Default::default()
        })
    }

    fn seen(state: AgentState, unread: Option<Unread>) -> Seen {
        Seen {
            id: AgentId::new("agent-1"),
            run: Some([1; 16]),
            kind: "codex".into(),
            state,
            route: Some(Route::Structured),
            starting: false,
            waiting: false,
            unread,
            helper: true,
            turned: true,
            leader_known: false,
            direct_before_filter: None,
            enrolled: false,
            machine: false,
            input_at: None,
            no_leader: None,
        }
    }

    /// The rule with the policy on (Amendment C: off unless the owner turns it on).
    fn on() -> Notices {
        let n = Notices::default();
        n.set_policy(TellIdle::All);
        n
    }

    const SEC: Duration = Duration::from_secs(1);

    /// t-15520: a standby answer whose result file another program holds is written later, on a thread of its own: the look (on
    /// the node's supervising thread) does not wait for it. Windows only: elsewhere nothing holds a file.
    #[cfg(windows)]
    #[test]
    fn a_held_standby_answer_holds_up_no_look() {
        use crate::mesh_standby::{prepare, request_path, result_path, Live, Outcome, Request};
        let tmp =
            std::env::temp_dir().join(format!("agora-notice-standby-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let n = Notices::default();
        n.set_standby(true, Some(&tmp));
        n.set_standby_answer_patience(Duration::from_secs(60));
        let run = [7; 16];
        let live: std::collections::BTreeMap<AgentId, Live> = [(
            AgentId::new("agent-1"),
            Live {
                run,
                structured: true,
                terminal: false,
            },
        )]
        .into();
        assert!(n.standby_look(&live, 1_000).is_empty());
        prepare(&tmp).unwrap();
        let result = result_path(&tmp, "agent-1");
        agora_platform::write_private(&result, Outcome::Off.line(500).as_bytes()).unwrap();
        agora_platform::write_private(
            &request_path(&tmp, "agent-1"),
            Request::On(1_100).line().as_bytes(),
        )
        .unwrap();
        // Held as a virus scanner may: shared for read only (a plain `std::fs::File` shares delete and keeps nobody out).
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&result)
                .unwrap()
        };
        let start = Instant::now();
        let done = n.standby_look(&live, 1_200);
        let took = start.elapsed();
        assert_eq!(done, [(AgentId::new("agent-1"), Outcome::Bound(run))]);
        // Held for 3 s: a look that waited for it would take that long.
        std::thread::sleep(Duration::from_secs(3).saturating_sub(start.elapsed()));
        drop(held);
        assert!(took < Duration::from_millis(2_500), "{took:?}");
        let end = Instant::now() + Duration::from_secs(30);
        let answer = loop {
            let answer = std::fs::read_to_string(&result)
                .ok()
                .and_then(|t| Outcome::parse(&t));
            if answer.is_some_and(|(_, at)| at == 1_200) || Instant::now() > end {
                break answer;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(answer, Some((Outcome::Bound(run), 1_200)));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn neither_notice_route_carries_a_sender_id() {
        for route in [Route::Terminal, Route::Structured] {
            let notices = on();
            let start = Instant::now();
            let mut agent = seen(AgentState::Idle, unread(2, 8, 0));
            agent.route = Some(route);
            assert!(notices.tick(&[agent.clone()], start, 1_000).is_empty());
            let mut rules = std::collections::BTreeMap::new();
            notices.describe_wakes(std::slice::from_ref(&agent), &mut rules);
            assert!(!rules[&agent.id].first_turn);
            let attempts = notices.tick(&[agent], start + 21 * SEC, 21_000);
            let [attempt] = attempts.as_slice() else {
                panic!("expected one notice for {route:?}");
            };
            assert_eq!(attempt.count, 2);
            assert_eq!(attempt.route, route);
            // t-2542: no count in the text (the audit keeps it), so an earlier notice left in a box equals this one.
            assert_eq!(
                attempt.text,
                "[Agora] New messages are waiting in your inbox. Read them with the agora-mesh inbox tool."
            );
        }
    }

    /// Verification read, item 2: the end of a notice being typed runs when the rule ends and when it panics.
    #[test]
    fn the_end_of_a_notice_runs_on_a_panic_too() {
        let ended = std::cell::Cell::new(0);
        {
            let _g = OnDrop(Some(|| ended.set(ended.get() + 1)));
        }
        assert_eq!(ended.get(), 1);
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _g = OnDrop(Some(|| ended.set(ended.get() + 1)));
            panic!("the rule failed");
        }));
        assert!(panicked.is_err());
        assert_eq!(ended.get(), 2);
    }

    /// ADR-0147 Amendment C point 1: the rule is off until the owner turns it on (`mesh.tell_idle = true`).
    #[test]
    fn the_rule_is_off_by_default() {
        assert_eq!(TellIdle::default(), TellIdle::Off);
        let n = Notices::default();
        assert_eq!(n.policy(), TellIdle::Off);
        let t0 = Instant::now();
        let agent = seen(AgentState::Idle, unread(2, 8, 0));
        n.tick(std::slice::from_ref(&agent), t0, 0);
        assert!(n.tick(&[agent], t0 + 60 * SEC, 60_000).is_empty());
    }

    /// Amendment C point 2: an agent a person started is never told, whatever the policy and however long messages wait.
    #[test]
    fn an_agent_a_person_started_is_never_told() {
        let n = on();
        let t0 = Instant::now();
        let mut person = seen(AgentState::Idle, unread(3, 9, 0));
        person.helper = false;
        for later in [0u32, 21, 120, 400, 1_000] {
            assert!(
                n.tick(
                    &[person.clone()],
                    t0 + later * SEC,
                    u64::from(later) * 1_000
                )
                .is_empty(),
                "{later} s"
            );
        }
        // The same agent started by another agent is told.
        person.helper = true;
        assert_eq!(n.tick(&[person], t0 + 1_100 * SEC, 1_100_000).len(), 1);
    }

    /// Amendment C point 3: not before the agent's first turn is over. A run whose first prompt was not entered and that was never
    /// seen working gets nothing; once seen working and back between turns it is told, and a new run starts over.
    #[test]
    fn nothing_before_the_first_finished_turn() {
        let n = on();
        let t0 = Instant::now();
        let mut fresh = seen(AgentState::Idle, unread(1, 4, 0));
        fresh.turned = false;
        n.tick(&[fresh.clone()], t0, 0);
        assert!(n.tick(&[fresh.clone()], t0 + 30 * SEC, 30_000).is_empty());
        // Its first turn: working, then idle again.
        let mut working = fresh.clone();
        working.state = AgentState::Working;
        assert!(n.tick(&[working], t0 + 31 * SEC, 31_000).is_empty());
        assert_eq!(n.tick(&[fresh.clone()], t0 + 32 * SEC, 32_000).len(), 1);
        // A restart is a new run: nothing again until its own first turn.
        let mut restarted = fresh;
        restarted.run = Some([2; 16]);
        n.tick(&[restarted.clone()], t0 + 40 * SEC, 40_000);
        assert!(n
            .tick(&[restarted.clone()], t0 + 100 * SEC, 100_000)
            .is_empty());
        // A first prompt entered by the startup rule counts as the turn begun.
        restarted.turned = true;
        assert_eq!(n.tick(&[restarted], t0 + 101 * SEC, 101_000).len(), 1);
    }

    /// ADR-0190 decision 3 (slice 4): a host-mode run is told through its host. A host that declines (or does not answer) is tried
    /// again only after the 5 minute gap, never at the next idle moment; one that took the notice is told `unread: 0` once, when the
    /// run has read its mail. The audit says `host_notice <agent> count=<n> <accepted turn_started|accepted not_started
    /// reason=<word>|reason|unreached>`, and `unread: 0` writes none.
    #[test]
    fn a_host_wake_is_not_posted_to_another_run_a_declined_standby_run_or_one_a_person_types_in() {
        let n = Notices::default();
        n.set_standby(true, None);
        n.set_wake_terminal(WakeTerminal::Any);
        let id = AgentId::new("agent-1");
        let attempt = Attempt {
            standby: true,
            before_first_turn: false,
            agent: id.clone(),
            run: Some([1; 16]),
            text: String::new(),
            count: 2,
            newest: 4,
            route: Route::Host,
            again: 0,
        };
        let run = |run: Option<[u8; 16]>, last_input: Option<Instant>| HostRun {
            host_mode: true,
            run,
            last_input,
        };
        assert_eq!(
            host_refusal(&attempt, &n, false, run(Some([1; 16]), None)),
            None
        );
        assert_eq!(
            host_refusal(&attempt, &n, false, run(Some([2; 16]), None)),
            Some(Skip::Gone),
            "the agent was started again: another run"
        );
        let screen = HostRun {
            host_mode: false,
            ..run(Some([1; 16]), None)
        };
        assert_eq!(host_refusal(&attempt, &n, false, screen), Some(Skip::Gone));
        assert_eq!(
            host_refusal(
                &attempt,
                &n,
                false,
                run(Some([1; 16]), Some(Instant::now()))
            ),
            Some(Skip::Input),
            "a person's key in the host's screen"
        );
        assert_eq!(
            host_refusal(&attempt, &n, true, run(Some([1; 16]), None)),
            Some(Skip::Consent),
            "the leader rule's answer changed since the tick"
        );
        // The owner turns standby off for this run between the tick and the delivery: nothing is posted.
        let live = std::collections::BTreeMap::from([(
            id.clone(),
            crate::mesh_standby::Live {
                run: [1; 16],
                structured: false,
                terminal: true,
            },
        )]);
        n.standby().1.decide(
            true,
            &live,
            &id,
            Some(crate::mesh_standby::Request::Off(0)),
            0,
        );
        assert_eq!(
            host_refusal(&attempt, &n, false, run(Some([1; 16]), None)),
            Some(Skip::Consent)
        );
        // `unread: 0` needs no consent, and a wake by `mesh.tell_idle` is not a standby one.
        let cleared = Attempt {
            count: 0,
            ..attempt.clone()
        };
        assert_eq!(
            host_refusal(&cleared, &n, false, run(Some([1; 16]), None)),
            None
        );
        let told = Attempt {
            standby: false,
            ..attempt
        };
        assert_eq!(
            host_refusal(&told, &n, false, run(Some([1; 16]), None)),
            None
        );
    }

    /// ADR-0190 slice 6: an unknown host event word is kept bounded (charset and length), and `agora doctor` counts the lines of the
    /// last hour and names the newest word.
    #[test]
    fn unknown_host_event_words_are_bounded_and_counted_for_the_doctor() {
        assert_eq!(host_event_word("route_changed"), "route_changed");
        assert_eq!(host_event_word("Bad Word\n\u{1b}x"), "?ad??ord??x");
        assert_eq!(host_event_word(&"a".repeat(100)).len(), HOST_EVENT_WORD_MAX);
        let dir = std::env::temp_dir().join(format!("agora-host-word-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(AUDIT_FILE);
        let hour = u64::try_from(STANDBY_WINDOW.as_millis()).unwrap();
        let now = 10 * hour;
        assert_eq!(host_unknown_events(&dir, now), None);
        let a = AgentId::new("agent-1");
        audit_host_event(&path, now - hour - 1, &a, "too_old");
        assert_eq!(host_unknown_events(&dir, now), None, "older than the hour");
        audit_host_event(&path, now - 5, &a, "first");
        audit_host_event(&path, now - 1, &AgentId::new("agent-2"), "Second word");
        assert_eq!(
            host_unknown_events(&dir, now),
            Some((2, "?econd?word".to_string()))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0190 Amendment E: which notice a run's "started" is about is kept here: the newest one given to that run, its senders once.
    #[test]
    fn a_started_notice_names_its_own_senders_once_and_only_for_its_run() {
        let n = on();
        let now = Instant::now();
        let agent = seen(AgentState::Idle, unread(2, 4, 0));
        n.tick(std::slice::from_ref(&agent), now, 0);
        let attempt = n.tick(std::slice::from_ref(&agent), now + 30 * SEC, 30_000)[0].clone();
        let sender = agora_mesh::broker::Overdue {
            recipient: agent.id.clone(),
            sender: AgentId::new("sender"),
            sender_node: "n".into(),
            local: true,
            count: 2,
            newest: 4,
            newest_id: "m-4".into(),
            newest_remote: None,
            told_before: 0,
        };
        let (id, run) = (&agent.id, agent.run);
        // Given, but not said to have gone in yet.
        n.awaits_start(&attempt, None);
        assert!(n.take_started(id, run).is_none() && !n.told_of(id, run, 4));
        n.finished(&attempt, Outcome::Typed, now + 31 * SEC);
        n.awaits_start(&attempt, Some(vec![sender.clone()]));
        assert!(n.told_of(id, run, 4));
        assert!(!n.told_of(id, run, 5) && !n.told_of(id, Some([9; 16]), 4));
        assert!(n.take_started(id, Some([9; 16])).is_none(), "another run");
        let (told, route) = n.take_started(id, run).unwrap();
        assert_eq!((told.len(), route), (1, route_word(Some(attempt.route))));
        assert!(n.take_started(id, run).is_none(), "once");
        // The same items told of again, and that notice began a turn too: the sender knows.
        n.awaits_start(&attempt, Some(vec![sender.clone()]));
        assert!(n.take_started(id, run).unwrap().0.is_empty());
        // A run that goes into host mode after that: a wake its host took says for itself whether a turn began, and what the run said of
        // an older, typed notice is never said of it.
        let host = Attempt {
            route: Route::Host,
            newest: 5,
            ..attempt.clone()
        };
        let waiting = HostOutcome::Accepted {
            turn_started: false,
            reason: crate::host_notice::Reason::Busy,
        };
        n.finished(&host, Outcome::Host(waiting), now + 35 * SEC);
        assert!(!n.told_of(id, run, 5));
        // Nor of an item only a hook's line told the run of.
        n.finished(&attempt, Outcome::Confirmed, now + 36 * SEC);
        n.s().runs.get_mut(id).unwrap().told = Some((now + 37 * SEC, 6));
        assert!(!n.told_of(id, run, 6));
        assert!(n.told_of(id, run, 4));
        // A newer notice on its way takes the older one's place, whatever the run reports meanwhile.
        n.awaits_start(&attempt, Some(vec![sender]));
        n.awaits_start(&attempt, None);
        assert!(n.take_started(id, run).is_none());
        // The inbox read: nothing is told of any more.
        let read = seen(AgentState::Idle, None);
        n.tick(std::slice::from_ref(&read), now + 40 * SEC, 40_000);
        assert!(!n.told_of(id, run, 4));
    }

    #[test]
    fn only_a_changed_host_receipt_reaches_the_sender_again() {
        let n = on();
        let now = Instant::now();
        let mut agent = seen(AgentState::Idle, unread(2, 4, 0));
        agent.route = Some(Route::Host);
        n.tick(std::slice::from_ref(&agent), now, 0);
        let got = n.tick(std::slice::from_ref(&agent), now + 30 * SEC, 30_000);
        let attempt = &got[0];
        let busy = HostOutcome::Declined(crate::host_notice::Reason::Busy);
        let senders = |newest, count| {
            vec![agora_mesh::broker::Overdue {
                recipient: agent.id.clone(),
                sender: AgentId::new("sender"),
                sender_node: "n".into(),
                local: true,
                count,
                newest,
                newest_id: format!("m-{newest}"),
                newest_remote: None,
                told_before: 0,
            }]
        };
        assert_eq!(n.changed_receipts(attempt, senders(4, 2), busy).len(), 1);
        assert!(n.changed_receipts(attempt, senders(4, 2), busy).is_empty());
        assert_eq!(n.changed_receipts(attempt, senders(5, 3), busy).len(), 1);
        assert_eq!(n.changed_receipts(attempt, senders(5, 2), busy).len(), 1);
        assert_eq!(
            n.changed_receipts(attempt, senders(5, 2), HostOutcome::NoReader)
                .len(),
            1
        );
        assert!(n
            .changed_receipts(attempt, senders(5, 2), HostOutcome::NoReader)
            .is_empty());
    }

    #[test]
    fn a_host_run_is_told_through_its_host_held_after_a_refusal_and_cleared_once() {
        let dir = std::env::temp_dir().join(format!("agora-host-notice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let n = on();
        n.set_audit_dir(&dir);
        let t0 = Instant::now();
        let mut agent = seen(AgentState::Idle, unread(2, 4, 0));
        agent.route = Some(Route::Host);
        n.tick(std::slice::from_ref(&agent), t0, 0);
        let got = n.tick(std::slice::from_ref(&agent), t0 + 30 * SEC, 30_000);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].route, Route::Host);
        let busy = t0 + 31 * SEC;
        n.finished(
            &got[0],
            Outcome::Host(HostOutcome::Declined(crate::host_notice::Reason::Busy)),
            busy,
        );
        assert_eq!(n.tried(&agent.id), Some(("host", "busy")));
        assert_eq!(
            n.unread_outcome(&agent.id, agent.run, 4),
            Default::default()
        );
        // Past the retry, not past the gap: nothing; past the gap: tried again.
        let at = busy + RETRY + SEC;
        assert!(n.tick(std::slice::from_ref(&agent), at, 0).is_empty());
        let at = busy + REPEAT + SEC;
        let got = n.tick(std::slice::from_ref(&agent), at, 400_000);
        assert_eq!(got.len(), 1);
        n.finished(
            &got[0],
            Outcome::Host(HostOutcome::Accepted {
                turn_started: true,
                reason: crate::host_notice::Reason::Ok,
            }),
            at,
        );
        assert_eq!(n.tried(&agent.id), Some(("host", "not_read")));
        assert_eq!(
            n.unread_outcome(&agent.id, agent.run, 4),
            agora_protocol::v1::UnreadWakeOutcome::Started
        );
        assert_eq!(
            n.unread_outcome(&agent.id, agent.run, 5),
            Default::default()
        );
        // The run read its mail: one `unread: 0`, then nothing.
        agent.unread = None;
        let cleared = n.tick(std::slice::from_ref(&agent), at + SEC, 401_000);
        assert_eq!(
            n.unread_outcome(&agent.id, agent.run, 4),
            Default::default()
        );
        assert_eq!(cleared.len(), 1);
        assert_eq!((cleared[0].count, cleared[0].route), (0, Route::Host));
        n.finished(&cleared[0], Outcome::Host(HostOutcome::Cleared), at + SEC);
        assert!(n
            .tick(std::slice::from_ref(&agent), at + 2 * SEC, 402_000)
            .is_empty());
        let audit = std::fs::read_to_string(dir.join(AUDIT_FILE)).unwrap();
        let lines: Vec<&str> = audit
            .lines()
            .map(|l| l.split_once(' ').unwrap().1)
            .collect();
        assert_eq!(
            lines,
            [
                "host_notice agent-1 count=2 busy",
                "host_notice agent-1 count=2 accepted turn_started"
            ]
        );
        // A run that is not in host mode is never told so: the other routes are untouched.
        assert!(Route::Host.is_terminal() && Route::Terminal.is_terminal());
        assert!(!Route::Structured.is_terminal());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-11064: a host that takes a wake without starting a turn is audited with its reason word.
    #[test]
    fn a_host_wake_accepted_without_a_turn_is_audited_with_its_reason() {
        let dir = std::env::temp_dir().join(format!("agora-host-waiting-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let n = on();
        n.set_audit_dir(&dir);
        let t0 = Instant::now();
        let mut agent = seen(AgentState::Idle, unread(1, 4, 0));
        agent.route = Some(Route::Host);
        n.tick(std::slice::from_ref(&agent), t0, 0);
        let got = n.tick(std::slice::from_ref(&agent), t0 + 30 * SEC, 30_000);
        assert_eq!(got.len(), 1);
        n.finished(
            &got[0],
            Outcome::Host(HostOutcome::Accepted {
                turn_started: false,
                reason: crate::host_notice::Reason::Busy,
            }),
            t0 + 31 * SEC,
        );
        let audit = std::fs::read_to_string(dir.join(AUDIT_FILE)).unwrap();
        assert_eq!(
            n.unread_outcome(&agent.id, agent.run, 4),
            agora_protocol::v1::UnreadWakeOutcome::AcceptedWaiting
        );
        let line = audit.lines().last().unwrap();
        assert_eq!(
            line.split_once(' ').unwrap().1,
            "host_notice agent-1 count=1 accepted not_started reason=busy"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0190 (the maintainer's answer 4): the doctor names a host run whose last wake in the hour was unreached, until a later one
    /// is taken; a host wake its host took also lets a run held at the budget go.
    #[test]
    fn an_unreached_host_run_is_named_until_its_host_takes_a_wake() {
        let dir = std::env::temp_dir().join(format!("agora-host-unreached-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let write = |text: &str| std::fs::write(dir.join(AUDIT_FILE), text).unwrap();
        write(
            "1000 host_notice agent-2 count=1 unreached\n1000 host_notice agent-3 count=1 busy\n",
        );
        assert_eq!(host_unreached(&dir, 2_000), ["agent-2"]);
        write("1000 host_notice agent-2 count=1 unreached\n1500 host_notice agent-2 count=2 accepted turn_started\n");
        assert!(host_unreached(&dir, 2_000).is_empty());
        write("1000 host_notice agent-2 count=1 unreached\n1500 host_notice agent-2 count=2 accepted not_started reason=busy\n");
        assert!(host_unreached(&dir, 2_000).is_empty());
        write("1000 host_notice agent-2 count=1 unreached\n1500 host_notice agent-2 count=2 accepted\n");
        assert!(host_unreached(&dir, 2_000).is_empty());
        // Older than the window: no longer named.
        write("1000 host_notice agent-2 count=1 unreached\n");
        let later = 1000 + u64::try_from(STANDBY_WINDOW.as_millis()).unwrap() + 1;
        assert!(host_unreached(&dir, later).is_empty());
        write("1000 mesh_notice agent-4 count=3 skipped reason=budget\n1200 host_notice agent-4 count=3 accepted turn_started\n");
        assert!(over_budget(&dir, 2_000).is_empty());
        write("1000 mesh_notice agent-4 count=3 skipped reason=budget\n1200 host_notice agent-4 count=3 accepted not_started reason=ok\n");
        assert!(over_budget(&dir, 2_000).is_empty());
        write("1000 mesh_notice agent-4 count=3 skipped reason=budget\n1200 host_notice agent-4 count=3 accepted\n");
        assert!(over_budget(&dir, 2_000).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0190 decision 3: a host wake that reached no connection costs no budget and is held for the gap; the words are the ADR's.
    #[test]
    fn a_host_wake_without_a_reader_is_unreached_and_held() {
        assert_eq!(HostOutcome::NoReader.words(), "unreached");
        assert_eq!(HostOutcome::Unanswered.words(), "unreached");
        assert_eq!(
            HostOutcome::Declined(crate::host_notice::Reason::RateLimited).words(),
            "rate_limited"
        );
        assert_eq!(
            HostOutcome::Accepted {
                turn_started: true,
                reason: crate::host_notice::Reason::Ok,
            }
            .words(),
            "accepted turn_started"
        );
        assert_eq!(
            HostOutcome::Accepted {
                turn_started: false,
                reason: crate::host_notice::Reason::Busy,
            }
            .words(),
            "accepted not_started reason=busy"
        );
        let n = on();
        let t0 = Instant::now();
        let mut agent = seen(AgentState::Idle, unread(1, 4, 0));
        agent.route = Some(Route::Host);
        n.tick(std::slice::from_ref(&agent), t0, 0);
        let got = n.tick(std::slice::from_ref(&agent), t0 + 30 * SEC, 30_000);
        n.finished(&got[0], Outcome::Host(HostOutcome::NoReader), t0 + 31 * SEC);
        assert_eq!(n.tried(&agent.id), Some(("host", "unreached")));
        assert!(n
            .tick(std::slice::from_ref(&agent), t0 + 31 * SEC + RETRY + SEC, 0)
            .is_empty());
    }

    /// ADR-0175 decision 6 (t-6332): the rule keeps how it last tried a run, in the words a sender is told: the route and the skip's
    /// word, or `not_read` once it reached it; each skip's word is the one its audit line says.
    #[test]
    fn the_last_try_is_kept_in_a_senders_words() {
        let n = on();
        let t0 = Instant::now();
        let agent = seen(AgentState::Idle, unread(1, 4, 0));
        assert_eq!(n.tried(&agent.id), None, "not tried yet");
        n.tick(std::slice::from_ref(&agent), t0, 0);
        let got = n.tick(std::slice::from_ref(&agent), t0 + 30 * SEC, 30_000);
        assert_eq!(got.len(), 1);
        n.finished(
            &got[0],
            Outcome::Skipped(Skip::NotReady(None)),
            t0 + 31 * SEC,
        );
        let route = match got[0].route {
            Route::Terminal => "typed",
            Route::Structured => "prompt",
            Route::Host => "host",
        };
        assert_eq!(n.tried(&agent.id), Some((route, "not_ready")));
        n.finished(&got[0], Outcome::Sent, t0 + 32 * SEC);
        assert_eq!(n.tried(&agent.id), Some((route, "not_read")));
        for skip in [
            Skip::Busy,
            Skip::NotReady(None),
            Skip::Typed(None),
            Skip::Gone,
            Skip::Narrow,
            Skip::InTurn,
            Skip::Failed,
            Skip::Fault,
            Skip::Consent,
            Skip::Budget,
            Skip::Input,
            Skip::NoLeader,
        ] {
            assert_eq!(
                Outcome::Skipped(skip).words(),
                format!("skipped reason={}", skip.word())
            );
            assert!(agora_mesh::broker::notice_word_ok(skip.word()), "{skip:?}");
        }
    }

    /// A resume whose new process got the same run id (none could be made for it, review of t-4524): the cleared first prompt starts
    /// the first turn over all the same.
    #[test]
    fn a_resume_with_the_same_run_id_waits_for_its_own_first_turn() {
        let n = on();
        let t0 = Instant::now();
        let mut agent = seen(AgentState::Idle, unread(1, 4, 0));
        agent.run = None;
        n.tick(std::slice::from_ref(&agent), t0, 0);
        let got = n.tick(std::slice::from_ref(&agent), t0 + 30 * SEC, 30_000);
        assert_eq!(got.len(), 1);
        n.finished(&got[0], Outcome::Sent, t0 + 31 * SEC);
        // Resumed: same (absent) run id, its first prompt not entered yet; a newer message waits.
        agent.turned = false;
        agent.unread = unread(2, 9, 0);
        n.tick(std::slice::from_ref(&agent), t0 + 40 * SEC, 40_000);
        assert!(n
            .tick(std::slice::from_ref(&agent), t0 + 200 * SEC, 200_000)
            .is_empty());
        agent.turned = true;
        assert_eq!(
            n.tick(std::slice::from_ref(&agent), t0 + 201 * SEC, 201_000)
                .len(),
            1
        );
    }

    #[test]
    fn a_panicking_mail_resume_does_not_keep_reach_deferred() {
        let notices = on();
        let now = Instant::now();
        let failure = std::panic::catch_unwind(|| {
            notices.with_mail_resume(&AgentId::new("x"), now, || panic!("spawn failed"));
        });
        assert!(failure.is_err());
        assert_eq!(notices.resuming_for_mail(now), None);
    }

    #[test]
    fn reach_is_deferred_only_until_the_resume_returns_or_times_out() {
        let notices = on();
        let id = AgentId::new("x");
        let now = Instant::now();
        let deadline = now + crate::mail_resume::GRACE + Duration::from_secs(10);
        let result = notices.with_mail_resume(&id, now, || {
            assert_eq!(notices.resuming_for_mail(now), Some(id.clone()));
            assert_eq!(
                notices.resuming_for_mail(deadline - Duration::from_millis(1)),
                Some(id.clone())
            );
            assert_eq!(notices.resuming_for_mail(deadline), None);
            Err::<(), _>("spawn failed")
        });
        assert_eq!(result, Err("spawn failed"));
        assert_eq!(notices.resuming_for_mail(now), None);
    }

    /// t-6322 (ADR-0167 Amendment B point 4): a run the node resumed for mail gets its notice without a first turn (no person opened
    /// that session); any other new run still waits for its first turn, and the mark is used by one run only.
    #[test]
    fn a_run_resumed_for_mail_is_not_held_for_its_first_turn() {
        let t0 = Instant::now();
        let mut agent = seen(AgentState::Idle, unread(1, 4, 0));
        agent.turned = false;
        let plain = on();
        plain.tick(std::slice::from_ref(&agent), t0, 0);
        assert!(plain
            .tick(std::slice::from_ref(&agent), t0 + 30 * SEC, 30_000)
            .is_empty());
        let n = on();
        n.resumed_for_mail(&agent.id);
        n.tick(std::slice::from_ref(&agent), t0, 0);
        assert_eq!(
            n.tick(std::slice::from_ref(&agent), t0 + 30 * SEC, 30_000)
                .len(),
            1
        );
        // Its next run is an ordinary one again.
        agent.run = Some([2; 16]);
        agent.unread = unread(2, 9, 0);
        n.tick(std::slice::from_ref(&agent), t0 + 40 * SEC, 40_000);
        assert!(n
            .tick(std::slice::from_ref(&agent), t0 + 90 * SEC, 90_000)
            .is_empty());
    }

    /// t-6322 (ADR-0167 Amendment B point 5): a kind's plan holds a resume back at `critical` or `exhausted` in a window not reset yet.
    /// t-6413: the plan windows are kept in the data folder and hold the plan gate after a node's restart until their reset time; one
    /// with no reset time counts for an hour, and a line that does not read is left out.
    /// t-6472 (F2690): a window kept across a restart counts until its reset, whatever is read meanwhile of another kind or of
    /// another window of its kind; only a reading of the same window replaces it, and the file keeps it with when it was kept.
    #[test]
    fn a_kept_plan_limit_holds_until_its_own_window_is_read_again_or_resets() {
        let dir = std::env::temp_dir().join(format!("agora-plan-merge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = crate::daemon::now_ms();
        let (hour, week) = (now + 3_600_000, now + 7 * 24 * 3_600_000);
        let before = Notices::default();
        before.set_plan_file(&dir);
        before.set_plan_windows(vec![("once".into(), 100, hour), ("calm".into(), 10, hour)]);
        let after = Notices::default();
        after.set_plan_file(&dir);
        assert_eq!(after.plan_limit("once", now), Some("exhausted"));
        // Another kind is read, then another window of the same kind: the kept limit holds, and is kept in the file.
        after.set_plan_windows(vec![("other".into(), 10, hour)]);
        assert_eq!(
            after.plan_limit("once", now),
            Some("exhausted"),
            "another kind"
        );
        after.set_plan_windows(vec![("other".into(), 10, hour), ("once".into(), 20, week)]);
        assert_eq!(
            after.plan_limit("once", now),
            Some("exhausted"),
            "another window"
        );
        let third = Notices::default();
        third.set_plan_file(&dir);
        assert_eq!(
            third.plan_limit("once", now),
            Some("exhausted"),
            "kept again"
        );
        assert_eq!(third.plan_limit("calm", now), None);
        // The same window read again replaces it; past its reset it counts no more.
        third.set_plan_windows(vec![("once".into(), 50, hour)]);
        assert_eq!(third.plan_limit("once", now), None, "read again");
        assert_eq!(after.plan_limit("once", hour + 1), None, "its reset passed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The table the window and the terminal client show the wait by (t-15884), through the percent a tool says.
    #[test]
    fn a_plan_is_spent_by_the_shared_table() {
        let table = include_str!("../../agora-mesh/tests/fixtures/plan-spent.json");
        let table: serde_json::Value = serde_json::from_str(table).unwrap();
        let now = 1_800_000_000_000_u64;
        let at = |v: &serde_json::Value| v.as_i64().map(|ms| now.checked_add_signed(ms).unwrap());
        let rows = table["rows"].as_array().unwrap();
        for row in rows {
            let window = row["window"].as_str().unwrap();
            let resets = at(&row["resets"]).unwrap_or(0);
            let percent = u32::try_from(row["percent"].as_u64().unwrap()).unwrap();
            let level = crate::quota_routes::level(percent);
            let spent = agora_mesh::plan_limit::spent(window, level, resets, now);
            assert_eq!(spent, row["holds"].as_bool().unwrap(), "{row}");
        }
        assert!(rows.len() > 5);
    }

    /// t-15855: whose reading decides whether a flow passes over an agent: with several logins of a kind on the machine only the one of the
    /// agent's own account, else every reading of the kind.
    #[test]
    fn a_spent_account_passes_over_its_own_agents_only() {
        let now = 1_800_000_000_000;
        let hour = now + 3_600_000;
        let reading = |percent: f64, line_ms: Option<u64>| agora_adapters::usage::QuotaRaw {
            percent,
            minutes: 300,
            resets_ms: hour,
            line_ms,
        };
        let n = Notices::default();
        let note = |account: Option<&str>, percent, line_ms, at| {
            n.note_plan_readings([("k", account, &reading(percent, line_ms))], at);
        };
        note(Some("work"), 98.0, None, now);
        note(Some(""), 10.0, None, now);
        note(None, 100.0, None, now);
        let spent = |account, at, several: bool| n.plan_spent_for("k", account, at, || several);
        assert!(spent(Some("work"), now, true));
        assert!(!spent(Some(""), now, true), "another login's limit");
        assert!(!spent(Some("new"), now, true), "nothing known of it");
        assert!(!spent(None, now, true), "nor whose it is");
        assert!(spent(Some(""), now, false), "the one login of the kind");
        assert!(spent(None, now, false));
        assert!(!spent(Some("work"), hour, true), "reset");
        assert!(!spent(Some("work"), hour, false), "reset");
        assert!(!n.plan_spent_for("other", Some("work"), now, || true));
        // A last reading that shows room hides no other account's limit.
        note(Some(""), 10.0, None, now);
        assert!(spent(Some("work"), now, true));
        // An older line changes nothing, a newer one does.
        note(Some("work"), 5.0, Some(now - 60_000), now);
        assert!(spent(Some("work"), now, true));
        note(Some("work"), 94.9, None, now + 1);
        assert!(!spent(Some("work"), now + 1, true));
        // t-15867: 96 % read two hours ago holds until its reset, or until a newer reading of that window shows room.
        let n = Notices::default();
        let spent = |at| n.plan_spent_for("k", None, at, || false);
        let old = reading(96.0, Some(now - 7_200_000));
        n.note_plan_readings([("k", None, &old)], now);
        assert!(spent(now) && spent(hour - 1) && !spent(hour));
        n.note_plan_readings([("k", None, &reading(40.0, None))], now);
        assert!(!spent(now));
        // As the node's round hands them in: a file names no login, a status line its run's.
        let full = reading(100.0, None);
        let line = |account: Option<&str>| crate::supervisor::QuotaReport {
            kind: "k".into(),
            raw: full,
            account: account.map(str::to_string),
        };
        let n = Notices::default();
        let spent = |account, several: bool| n.plan_spent_for("k", account, now, || several);
        n.note_plans_read(&[("k".into(), full)], &[], &[line(None)], now);
        assert!(spent(Some("work"), false) && !spent(Some("work"), true));
        n.note_plans_read(&[], &[], &[line(Some("work"))], now);
        assert!(spent(Some("work"), true) && !spent(Some(""), true));
        let n = Notices::default();
        n.note_plans_read(&[], &[("k".into(), full)], &[], now);
        assert!(n.plan_spent_for("k", None, now, || false), "a command's");
    }

    /// t-15855: a limit read before the node started holds a flow's give back after it, until its window resets.
    #[test]
    fn a_spent_plan_holds_a_flows_give_across_a_restart() {
        let dir = std::env::temp_dir().join(format!("agora-plan-flow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = crate::daemon::now_ms();
        let resets = now + 600_000;
        let before = Notices::default();
        before.set_plan_file(&dir);
        before.set_plan_windows(vec![
            ("full".into(), 100, resets),
            ("near".into(), 96, resets),
        ]);
        let after = Notices::default();
        after.set_plan_file(&dir);
        let spent = |kind, at, several: bool| after.plan_spent_for(kind, Some(""), at, || several);
        assert!(spent("full", now, false) && spent("near", now, false));
        assert!(!spent("full", now, true), "nobody knows whose it was");
        assert!(!spent("full", resets, false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-6472 (F2692): the kept plan windows are never read through a FIFO (which would hold the node's start) or a link.
    #[cfg(unix)]
    #[test]
    fn the_plan_file_is_never_read_through_a_fifo_or_a_link() {
        let dir = std::env::temp_dir().join(format!("agora-plan-fifo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(PLAN_FILE);
        assert!(std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success());
        let (tx, rx) = std::sync::mpsc::channel();
        let d = dir.clone();
        std::thread::spawn(move || {
            let n = Notices::default();
            n.set_plan_file(&d);
            let _ = tx.send(n.plan_limit("once", 0));
        });
        let got = rx.recv_timeout(Duration::from_secs(5));
        if got.is_err() {
            // Let the stuck reader go before failing.
            let _ = std::fs::OpenOptions::new().write(true).open(&path);
        }
        assert_eq!(got, Ok(None), "a FIFO is refused at once");
        std::fs::remove_file(&path).unwrap();
        let elsewhere = dir.join("elsewhere");
        let now = crate::daemon::now_ms();
        std::fs::write(
            &elsewhere,
            format!("once\t100\t{}\t{now}\n", now + 3_600_000),
        )
        .unwrap();
        std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
        let n = Notices::default();
        n.set_plan_file(&dir);
        assert_eq!(n.plan_limit("once", now), None, "a link is not followed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn kept_plan_windows_hold_the_gate_across_a_restart() {
        let dir = std::env::temp_dir().join(format!("agora-plan-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = crate::daemon::now_ms();
        let before = Notices::default();
        before.set_plan_file(&dir);
        before.set_plan_windows(vec![
            ("once".into(), 100, now + 3_600_000),
            ("calm".into(), 10, now + 3_600_000),
            ("bad kind!".into(), 100, now + 3_600_000),
        ]);
        let after = Notices::default();
        after.set_plan_file(&dir);
        assert_eq!(after.plan_limit("once", now), Some("exhausted"));
        assert_eq!(after.plan_limit("calm", now), None);
        assert_eq!(
            after.plan_limit("once", now + 3_600_001),
            None,
            "its reset time passed"
        );
        let text = |t: &str| super::read_plan_windows(t, 10_000_000);
        assert_eq!(
            text("k\t95\t0\t9999000\n"),
            vec![("k".to_string(), 95, 0, 9999000)],
            "no reset time: within the hour"
        );
        assert!(
            text("k\t95\t0\t1\n").is_empty(),
            "no reset time: past the hour"
        );
        assert!(
            text("k\t95\t20000000\n").is_empty(),
            "a line that does not read"
        );
        assert!(text("k\t95\t20000000\t1\textra\n").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_plan_limit_is_the_worst_window_not_reset_yet() {
        let n = Notices::default();
        assert_eq!(n.plan_limit("codex", 1_000), None);
        n.set_plan_windows(vec![
            ("codex".into(), 50, 0),
            ("codex".into(), 96, 5_000),
            ("claude-code".into(), 100, 0),
        ]);
        assert_eq!(n.plan_limit("codex", 1_000), Some("critical"));
        assert_eq!(n.plan_limit("codex", 5_000), None, "that window was reset");
        assert_eq!(n.plan_limit("claude-code", 1_000), Some("exhausted"));
        assert_eq!(n.plan_limit("gemini", 1_000), None);
    }

    #[test]
    fn the_policy_value_is_on_off_or_kinds_and_a_typo_is_none() {
        assert_eq!(TellIdle::parse("true"), Some(TellIdle::All));
        assert_eq!(TellIdle::parse("off"), Some(TellIdle::Off));
        let kinds = TellIdle::parse("codex, claude-code").unwrap();
        assert!(kinds.covers("codex") && kinds.covers("claude-code") && !kinds.covers("gemini"));
        assert_eq!(kinds.shown(), "claude-code, codex");
        assert_eq!(TellIdle::parse(""), None);
        assert_eq!(TellIdle::parse("codex, $x"), None);
        assert!(!TellIdle::Off.covers("codex"));
    }

    /// Exactly one notice for an idle agent with unread messages once the grace passed; none while it works, needs you, waits in
    /// `inbox_wait`, starts, or before the grace; one in flight at most.
    #[test]
    fn one_notice_after_the_grace_and_only_between_turns() {
        let n = on();
        let t0 = Instant::now();
        let u = unread(2, 8, 0);
        // Inside the grace: nothing.
        assert!(n
            .tick(&[seen(AgentState::Idle, u.clone())], t0, 1_000)
            .is_empty());
        let later = t0 + 21 * SEC;
        for state in [
            AgentState::Working,
            AgentState::Blocked,
            AgentState::Unknown,
        ] {
            assert!(
                n.tick(&[seen(state, u.clone())], later, 21_000).is_empty(),
                "{state:?}"
            );
        }
        let mut waiting = seen(AgentState::Idle, u.clone());
        waiting.waiting = true;
        assert!(n.tick(&[waiting], later, 21_000).is_empty());
        let mut starting = seen(AgentState::Idle, u.clone());
        starting.starting = true;
        assert!(n.tick(&[starting], later, 21_000).is_empty());
        // A message posted just now (by its own time) is inside the grace though the node saw unread for longer.
        assert!(n
            .tick(
                &[seen(AgentState::Idle, unread(2, 8, 15_000))],
                later,
                21_000
            )
            .is_empty());
        let got = n.tick(&[seen(AgentState::Done, u.clone())], later, 21_000);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].count, 2);
        assert_eq!(got[0].text, text());
        // In flight: no second one.
        assert!(n
            .tick(
                &[seen(AgentState::Idle, u.clone())],
                later + 90 * SEC,
                111_000
            )
            .is_empty());
        n.finished(&got[0], Outcome::Sent, later);
        // Delivered: nothing more for the same messages until the repeat time.
        assert!(n
            .tick(
                &[seen(AgentState::Idle, u.clone())],
                later + 120 * SEC,
                141_000
            )
            .is_empty());
        assert_eq!(
            n.tick(&[seen(AgentState::Idle, u)], later + 301 * SEC, 322_000)
                .len(),
            1,
            "five minutes later"
        );
    }

    /// New messages after a notice get one more notice once they are past the grace (and a minute after the last try); a run that read
    /// everything starts over; a skipped try is tried again a minute later; another run of the same agent starts over.
    #[test]
    fn new_messages_bring_one_more_notice_and_a_skip_is_tried_again() {
        let n = on();
        let t0 = Instant::now();
        let first = unread(1, 5, 0);
        n.tick(&[seen(AgentState::Idle, first.clone())], t0, 0);
        let got = n.tick(
            &[seen(AgentState::Idle, first.clone())],
            t0 + 20 * SEC,
            20_000,
        );
        assert_eq!(got.len(), 1);
        n.finished(&got[0], Outcome::Skipped(Skip::Busy), t0 + 20 * SEC);
        assert!(
            n.tick(
                &[seen(AgentState::Idle, first.clone())],
                t0 + 50 * SEC,
                50_000
            )
            .is_empty(),
            "a minute between tries"
        );
        let got = n.tick(&[seen(AgentState::Idle, first)], t0 + 80 * SEC, 80_000);
        assert_eq!(got.len(), 1, "tried again");
        n.finished(&got[0], Outcome::Typed, t0 + 80 * SEC);
        let more = unread(2, 9, 0);
        assert!(
            n.tick(
                &[seen(AgentState::Idle, more.clone())],
                t0 + 150 * SEC,
                150_000
            )
            .is_empty(),
            "new: its grace first"
        );
        let got = n.tick(&[seen(AgentState::Idle, more)], t0 + 171 * SEC, 171_000);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].count, 2);
        n.finished(&got[0], Outcome::Sent, t0 + 171 * SEC);
        // Read everything: the next message starts over with the grace.
        n.tick(&[seen(AgentState::Idle, None)], t0 + 200 * SEC, 200_000);
        let next = unread(1, 12, 200_000);
        assert!(n
            .tick(
                &[seen(AgentState::Idle, next.clone())],
                t0 + 240 * SEC,
                240_000
            )
            .is_empty());
        assert_eq!(
            n.tick(
                &[seen(AgentState::Idle, next.clone())],
                t0 + 261 * SEC,
                261_000
            )
            .len(),
            1
        );
        // Another run of the agent (a restart) starts over.
        let mut other = seen(AgentState::Idle, next);
        other.run = Some([2; 16]);
        assert!(n.tick(&[other], t0 + 262 * SEC, 262_000).is_empty());
    }

    #[test]
    fn the_policy_and_the_route_decide_who_gets_one() {
        let n = on();
        let t0 = Instant::now();
        let u = unread(1, 3, 0);
        n.tick(&[seen(AgentState::Idle, u.clone())], t0, 0);
        n.set_policy(TellIdle::Off);
        assert!(n
            .tick(&[seen(AgentState::Idle, u.clone())], t0 + 30 * SEC, 30_000)
            .is_empty());
        n.set_policy(TellIdle::parse("claude-code").unwrap());
        assert!(n
            .tick(&[seen(AgentState::Idle, u.clone())], t0 + 30 * SEC, 30_000)
            .is_empty());
        n.set_policy(TellIdle::All);
        let mut no_route = seen(AgentState::Idle, u.clone());
        no_route.route = None;
        assert!(
            n.tick(&[no_route], t0 + 30 * SEC, 30_000).is_empty(),
            "a kind without the rules"
        );
        assert_eq!(
            n.tick(&[seen(AgentState::Idle, u)], t0 + 30 * SEC, 30_000)
                .len(),
            1
        );
    }

    /// ADR-0167: an unread view with `direct` of the `count` items addressed to the agent itself.
    fn mixed(count: usize, newest: u64, direct: usize, direct_newest: u64) -> Option<Unread> {
        Some(Unread {
            count,
            newest,
            oldest_at_ms: 0,
            direct,
            direct_newest,
            direct_oldest_at_ms: 0,
            ..Default::default()
        })
    }

    /// A structured run the owner enrolled in standby (not a helper: `mesh.tell_idle` would never reach it).
    fn enrolled(unread: Option<Unread>) -> Seen {
        Seen {
            helper: false,
            enrolled: true,
            ..seen(AgentState::Idle, unread)
        }
    }

    #[test]
    fn a_run_in_standby_is_woken_for_direct_items_only_whatever_tell_idle_says() {
        let n = Notices::default();
        assert_eq!(n.policy(), TellIdle::Off);
        let t0 = Instant::now();
        // Only a #project post: nothing, however long it waits.
        n.tick(&[enrolled(mixed(1, 5, 0, 0))], t0, 0);
        assert!(n
            .tick(&[enrolled(mixed(1, 5, 0, 0))], t0 + 600 * SEC, 600_000)
            .is_empty());
        // A direct message too: one wake, counting the direct items only, sent as a standby wake.
        let u = mixed(2, 6, 1, 6);
        n.tick(&[enrolled(u.clone())], t0 + 600 * SEC, 600_000);
        let woke = n.tick(&[enrolled(u.clone())], t0 + 630 * SEC, 630_000);
        assert_eq!(woke.len(), 1);
        assert!(woke[0].standby && woke[0].count == 1 && woke[0].newest == 6);
        n.finished(&woke[0], Outcome::Sent, t0 + 631 * SEC);
        // Not repeated for the same items within STANDBY_AGAIN's first time, though long past the classic repeat (t-15534).
        assert!(n
            .tick(&[enrolled(u)], t0 + 2400 * SEC, 2_400_000)
            .is_empty());
        // One not enrolled is not woken this way, nor (Amendment A) a structured one the machine's terminal line would cover.
        let mut not_enrolled = enrolled(mixed(1, 9, 1, 9));
        not_enrolled.enrolled = false;
        not_enrolled.id = AgentId::new("agent-3");
        let mut line_only = not_enrolled.clone();
        line_only.machine = true;
        line_only.id = AgentId::new("agent-4");
        for t in [0u64, 30, 300] {
            assert!(n
                .tick(
                    &[not_enrolled.clone(), line_only.clone()],
                    t0 + Duration::from_secs(7300 + t),
                    (7300 + t) * 1000
                )
                .is_empty());
        }
    }

    /// t-15534 (ADR-0167 Amendment E): after a standby wake reached the run, the same newest item still unread is told again once
    /// after 30 minutes and a last time 2 hours after that, then never; a newer item starts anew; a telling again waits while the
    /// kind's plan window is spent, and comes once it is reset.
    #[test]
    fn a_standby_wake_is_told_again_twice_then_never() {
        let n = Notices::default();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let tick = |u: &Option<Unread>, s: u64| n.tick(&[enrolled(u.clone())], at(s), s * 1000);
        let u = mixed(1, 6, 1, 6);
        tick(&u, 0);
        let woke = tick(&u, 30);
        assert_eq!((woke.len(), woke[0].again), (1, 0));
        n.finished(&woke[0], Outcome::Sent, at(31));
        // Inside the first 30 minutes: nothing.
        assert!(tick(&u, 31 + 29 * 60).is_empty());
        // Past them: told again, the first time.
        let woke = tick(&u, 31 + 30 * 60 + 1);
        assert_eq!(woke.len(), 1, "{woke:?}");
        assert!(woke[0].standby && woke[0].newest == 6 && woke[0].again == 1);
        let first = 31 + 30 * 60 + 2;
        n.finished(&woke[0], Outcome::Sent, at(first));
        // Two hours from that telling, not from the first wake.
        assert!(tick(&u, first + 2 * 3600 - 60).is_empty());
        // The kind's plan window is spent: the telling waits ...
        n.set_plan_windows(vec![("codex".into(), 100, (first + 3 * 3600) * 1000)]);
        assert!(tick(&u, first + 2 * 3600 + 1).is_empty());
        // ... and comes once the window is reset.
        let last = first + 3 * 3600 + 1;
        let woke = tick(&u, last);
        assert_eq!(woke.len(), 1, "{woke:?}");
        assert_eq!(woke[0].again, 2);
        n.finished(&woke[0], Outcome::Sent, at(last));
        // Then never again for these items.
        for later in [3600, 3 * 3600, 24 * 3600] {
            assert!(tick(&u, last + later).is_empty());
        }
        // A newer item starts anew: a first wake after its grace, and its own telling again later.
        let newer = mixed(2, 7, 2, 7);
        let s = last + 24 * 3600 + 60;
        tick(&newer, s);
        let woke = tick(&newer, s + 30);
        assert_eq!((woke.len(), woke[0].newest, woke[0].again), (1, 7, 0));
        n.finished(&woke[0], Outcome::Sent, at(s + 31));
        let woke = tick(&newer, s + 31 + 30 * 60 + 1);
        assert_eq!((woke.len(), woke[0].again), (1, 1));
    }

    /// t-15534: a telling again held by a guard (here the plan) for more than 24 hours past its time is dropped with the one after it.
    #[test]
    fn a_telling_again_held_past_a_day_is_dropped() {
        let n = Notices::default();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let tick = |u: &Option<Unread>, s: u64| n.tick(&[enrolled(u.clone())], at(s), s * 1000);
        let u = mixed(1, 6, 1, 6);
        tick(&u, 0);
        let woke = tick(&u, 30);
        n.finished(&woke[0], Outcome::Sent, at(31));
        let reset = 31 + 30 * 60 + 25 * 3600;
        n.set_plan_windows(vec![("codex".into(), 100, reset * 1000)]);
        assert!(tick(&u, 31 + 30 * 60 + 1).is_empty());
        assert!(tick(&u, 31 + 30 * 60 + 24 * 3600 + 60).is_empty());
        // The plan is free again past the day: nothing, then or later.
        for later in [1, 3 * 3600, 48 * 3600] {
            assert!(tick(&u, reset + later).is_empty());
        }
        // A newer item is told as always.
        let newer = mixed(2, 7, 2, 7);
        n.set_plan_windows(Vec::new());
        tick(&newer, reset + 49 * 3600);
        assert_eq!(tick(&newer, reset + 49 * 3600 + 30).len(), 1);
    }

    /// t-15534: a telling again that does not reach the run (nothing sent) does not count: the next try is another first telling again.
    #[test]
    fn a_telling_again_that_did_not_reach_the_run_is_tried_again() {
        let n = Notices::default();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let tick = |u: &Option<Unread>, s: u64| n.tick(&[enrolled(u.clone())], at(s), s * 1000);
        let u = mixed(1, 6, 1, 6);
        tick(&u, 0);
        let woke = tick(&u, 30);
        n.finished(&woke[0], Outcome::Sent, at(31));
        let woke = tick(&u, 31 + 30 * 60 + 1);
        assert_eq!(woke[0].again, 1);
        n.finished(&woke[0], Outcome::Skipped(Skip::Busy), at(31 + 30 * 60 + 2));
        let woke = tick(&u, 31 + 30 * 60 + 120);
        assert_eq!((woke.len(), woke[0].again), (1, 1), "{woke:?}");
    }

    /// ADR-0167 Amendment A: a terminal agent enrolled for its run, or covered by the machine's `mesh.wake_terminal`, is woken for
    /// direct items by the terminal route, but only once no input reached its terminal for the quiet time (counted from the rule's
    /// first look when none came since the node took it up); one neither enrolled nor covered is not.
    #[test]
    fn a_terminal_agent_enrolled_or_covered_is_woken_only_after_its_terminal_was_quiet() {
        let n = Notices::default();
        let t0 = Instant::now();
        let terminal = |id: &str, enrolled: bool, machine: bool, input_at: Option<Instant>| Seen {
            id: AgentId::new(id),
            route: Some(Route::Terminal),
            enrolled,
            machine,
            input_at,
            helper: false,
            ..seen(AgentState::Idle, mixed(2, 8, 1, 8))
        };
        // A person typed into agent-1 just now; agent-2 had no input since the node took it up; agent-3 is not covered.
        let look = |typed: Instant| {
            vec![
                terminal("agent-1", true, false, Some(typed)),
                terminal("agent-2", false, true, None),
                terminal("agent-3", false, false, None),
            ]
        };
        n.tick(&look(t0), t0, 0);
        // Past the grace but inside the quiet time: nothing.
        assert!(n.tick(&look(t0), t0 + 30 * SEC, 30_000).is_empty());
        let at = |s: u64| t0 + Duration::from_secs(s);
        // Past the quiet time from the first look: agent-2 is woken; agent-1 typed again at 100 s, so it waits.
        let woke = n.tick(&look(at(100)), at(121), 121_000);
        assert_eq!(woke.len(), 1, "{woke:?}");
        assert_eq!(
            (
                woke[0].agent.as_str(),
                woke[0].route,
                woke[0].standby,
                woke[0].count
            ),
            ("agent-2", Route::Terminal, true, 1)
        );
        n.finished(&woke[0], Outcome::Typed, at(122));
        // agent-1 once quiet for the quiet time after its last input.
        let woke = n.tick(&look(at(100)), at(221), 221_000);
        assert_eq!(woke.len(), 1, "{woke:?}");
        assert_eq!(woke[0].agent.as_str(), "agent-1");
    }

    /// ADR-0167 Amendment A: the machine's line holds only while `mesh.standby` allows standby, and a run the owner turned off is not
    /// covered by it: the consent checked right before the notice is typed says so.
    #[test]
    fn the_machines_line_needs_standby_and_yields_to_the_owners_off_for_a_run() {
        let n = Notices::default();
        let id = AgentId::new("agent-1");
        let run = Some([1; 16]);
        n.set_wake_terminal(WakeTerminal::Any);
        // Standby not allowed (the default until the node sets it): the line is off.
        assert_eq!(n.wake_terminal(), WakeTerminal::Off);
        assert!(!n.standby_consents(&id, run, Route::Terminal));
        n.set_standby(true, None);
        assert_eq!(n.wake_terminal(), WakeTerminal::Any);
        assert!(n.standby_consents(&id, run, Route::Terminal));
        assert!(
            !n.standby_consents(&id, run, Route::Structured),
            "the line covers terminal agents only"
        );
        // The owner's off for this run.
        let live = std::collections::BTreeMap::from([(
            id.clone(),
            crate::mesh_standby::Live {
                run: [1; 16],
                structured: false,
                terminal: true,
            },
        )]);
        n.standby().1.decide(
            true,
            &live,
            &id,
            Some(crate::mesh_standby::Request::Off(0)),
            0,
        );
        assert!(n.standby_declined(&id, run));
        assert!(!n.standby_consents(&id, run, Route::Terminal));
        assert!(!n.standby_declined(&id, Some([2; 16])), "another run");
        for (word, w) in [
            ("off", WakeTerminal::Off),
            ("leader", WakeTerminal::Leader),
            ("any", WakeTerminal::Any),
        ] {
            assert_eq!(WakeTerminal::parse(word), Some(w));
            assert_eq!(w.word(), word);
        }
        assert_eq!(WakeTerminal::parse("on"), None);
        assert_eq!(WakeTerminal::parse("Leader"), None);
    }

    #[test]
    fn a_burst_of_direct_items_is_one_wake_and_a_newer_one_wakes_again() {
        let n = Notices::default();
        let t0 = Instant::now();
        // Three messages and a handoff arrive together: one wake for the four.
        let burst = mixed(4, 4, 4, 4);
        n.tick(&[enrolled(burst.clone())], t0, 0);
        let woke = n.tick(&[enrolled(burst.clone())], t0 + 30 * SEC, 30_000);
        assert_eq!(woke.len(), 1);
        assert_eq!(woke[0].count, 4);
        n.finished(&woke[0], Outcome::Sent, t0 + 31 * SEC);
        assert!(n
            .tick(&[enrolled(burst)], t0 + 120 * SEC, 120_000)
            .is_empty());
        // A newer direct item: after its own grace, one more wake.
        let newer = mixed(5, 5, 5, 5);
        n.tick(&[enrolled(newer.clone())], t0 + 130 * SEC, 130_000);
        assert_eq!(n.tick(&[enrolled(newer)], t0 + 160 * SEC, 160_000).len(), 1);
    }

    #[test]
    fn owner_evidence_follows_the_direct_batch_run_and_leader() {
        use agora_protocol::v1::UnreadWakeReason as Why;
        let n = Notices::default();
        n.set_wake_terminal(WakeTerminal::Leader);
        let mut view = Seen {
            machine: true,
            helper: false,
            route: Some(Route::Terminal),
            direct_before_filter: Some((2, 8)),
            ..seen(AgentState::Idle, mixed(2, 8, 0, 0))
        };
        let now = Instant::now();
        assert!(!n.wake_disabled(&view.id, view.run));
        n.set_wake_terminal(WakeTerminal::Off);
        assert!(n.wake_disabled(&view.id, view.run));
        n.set_wake_terminal(WakeTerminal::Leader);
        let refresh = |v: &Seen, leader: bool| {
            let seen = std::slice::from_ref(v);
            n.tick(seen, now, 0);
            let mut rules = [(
                v.id.clone(),
                agora_mesh::broker::WakeRule {
                    leader_only: true,
                    leader: leader.then(|| ("n".into(), "a".into())),
                    ..Default::default()
                },
            )]
            .into();
            n.describe_wakes(seen, &mut rules);
            n.unread_reason(&v.id, v.run, 2, 8, Instant::now())
        };
        assert_eq!(refresh(&view, false), Why::NoLeader);
        assert_eq!(n.unread_reason(&view.id, None, 2, 8, now), Why::Unspecified);
        assert_eq!(
            n.unread_reason(&view.id, view.run, 2, 9, now),
            Why::Unspecified
        );
        assert_eq!(
            n.unread_reason(&view.id, view.run, 2, 8, now + 20 * SEC),
            Why::Unspecified
        );
        assert_eq!(refresh(&view, true), Why::DifferentLeader);
        view.unread = mixed(2, 8, 1, 7);
        assert_eq!(refresh(&view, true), Why::Busy);
        view.waiting = true;
        assert_eq!(refresh(&view, true), Why::Unspecified);
    }

    /// t-14604: a look that found text in the box, or no room for the notice, is said of that run until the notice reaches it, someone
    /// types there, it works, another run takes its place, or the look is older than the repeat time.
    #[test]
    fn what_stands_in_the_way_of_a_notice_is_said_until_it_no_longer_holds() {
        use agora_protocol::v1::UnreadBox;
        let start = Instant::now();
        let view = Seen {
            route: Some(Route::Terminal),
            ..seen(AgentState::Idle, unread(1, 1, 1))
        };
        let tried = |outcome| {
            let n = on();
            n.tick(std::slice::from_ref(&view), start, 100_000);
            let at = start + GRACE;
            let attempt = n
                .tick(std::slice::from_ref(&view), at, 100_000)
                .pop()
                .expect("a notice is due");
            n.finished(&attempt, outcome, at);
            (n, at)
        };
        let says = |n: &Notices, at| n.unread_box(&view.id, view.run, at);
        for (skip, word) in [
            (Skip::OccupiedBox, UnreadBox::HoldsText),
            (Skip::Narrow, UnreadBox::TooNarrow),
        ] {
            let (n, at) = tried(Outcome::Skipped(skip));
            assert_eq!(says(&n, at), word);
            assert_eq!(
                n.unread_box(&view.id, Some([9; 16]), at),
                UnreadBox::Unspecified,
                "another run"
            );
            assert_eq!(says(&n, at + REPEAT), UnreadBox::Unspecified, "too old");
            // A look that was not taken changes nothing; one that found the box free clears it.
            let next = n
                .tick(std::slice::from_ref(&view), at + RETRY, 100_000)
                .pop()
                .expect("tried again");
            n.finished(&next, Outcome::Skipped(Skip::Busy), at + RETRY);
            assert_eq!(says(&n, at + RETRY), word);
            let typed = Seen {
                input_at: Some(at + RETRY),
                ..view.clone()
            };
            n.tick(&[typed], at + RETRY, 100_000);
            assert_eq!(says(&n, at + RETRY), UnreadBox::Unspecified, "typed");

            let (n, at) = tried(Outcome::Skipped(skip));
            let works = Seen {
                state: AgentState::Working,
                ..view.clone()
            };
            n.tick(&[works], at + SEC, 100_000);
            assert_eq!(says(&n, at + SEC), UnreadBox::Unspecified, "works");

            let (n, at) = tried(Outcome::Skipped(skip));
            let next = n
                .tick(std::slice::from_ref(&view), at + RETRY, 100_000)
                .pop()
                .expect("tried again");
            n.finished(&next, Outcome::Typed, at + RETRY);
            assert_eq!(says(&n, at + RETRY), UnreadBox::Unspecified, "delivered");
        }
        let (n, at) = tried(Outcome::Skipped(Skip::NotReady(None)));
        assert_eq!(says(&n, at), UnreadBox::Unspecified);
    }

    #[test]
    fn wake_estimate_observes_quiet_even_without_unread_mail() {
        let n = Notices::default();
        n.set_wake_terminal(WakeTerminal::Any);
        let start = Instant::now();
        let view = Seen {
            machine: true,
            helper: false,
            route: Some(Route::Terminal),
            ..seen(AgentState::Idle, None)
        };
        let busy = |at, input_at| {
            let seen = [Seen {
                input_at,
                ..view.clone()
            }];
            n.tick(&seen, at, 0);
            let mut rules = std::collections::BTreeMap::new();
            n.describe_wakes(&seen, &mut rules);
            rules[&view.id].busy
        };
        assert!(busy(start, None));
        let later = start + n.quiet();
        assert!(!busy(later, None));
        assert!(busy(later, Some(later)));
        assert!(!busy(later + n.quiet(), Some(later)));
    }

    #[test]
    fn only_the_leaders_message_may_wake_before_the_first_turn_after_quiet() {
        let n = Notices::default();
        let start = Instant::now();
        let view = |leader_known, state, input_at| Seen {
            route: Some(Route::Terminal),
            helper: false,
            machine: true,
            turned: false,
            leader_known,
            input_at,
            ..seen(state, mixed(1, 8, 1, 8))
        };
        let fresh = view(false, AgentState::Idle, None);
        n.tick(std::slice::from_ref(&fresh), start, 0);
        assert!(n
            .tick(std::slice::from_ref(&fresh), start + 121 * SEC, 121000)
            .is_empty());
        assert_eq!(n.tried(&fresh.id).unwrap().1, "first_turn");
        let later = start + 122 * SEC;
        assert!(n
            .tick(&[view(true, AgentState::Idle, Some(later))], later, 122000)
            .is_empty());
        assert!(n
            .tick(&[view(true, AgentState::Done, None)], later, 122000)
            .is_empty());
        let attempts = n.tick(
            &[view(true, AgentState::Idle, Some(later))],
            later + 121 * SEC,
            243000,
        );
        assert_eq!(attempts.len(), 1);
        assert!(attempts[0].before_first_turn);
    }

    #[test]
    fn leader_delivery_rechecks_policy_and_only_one_route_claims_the_item() {
        for turned in [false, true] {
            leader_delivery_race(turned);
        }
    }

    fn leader_delivery_race(turned: bool) {
        let start = Instant::now();
        let view = Seen {
            route: Some(Route::Terminal),
            helper: false,
            machine: true,
            turned,
            leader_known: !turned,
            ..seen(AgentState::Idle, mixed(1, 8, 1, 8))
        };
        let hook = crate::hook_mail::Seen {
            role: crate::hook_mail::Role::Context,
            covered: true,
            direct: 1,
            newest: 8,
            stop_hook_active: false,
            person_started: true,
            quiet: true,
        };
        for hook_first in [true, false] {
            let n = Notices::default();
            n.set_standby(true, None);
            n.set_wake_terminal(WakeTerminal::Leader);
            n.tick(std::slice::from_ref(&view), start, 0);
            let now = start + 121 * SEC;
            let a = n.tick(std::slice::from_ref(&view), now, 121000).remove(0);
            assert_eq!(a.before_first_turn, !turned);
            assert!(n.needs_leader(&a));
            let report = || n.hook_mail(&a.agent, a.run, &hook, now, 121000, true);
            n.set_wake_terminal(WakeTerminal::Any);
            assert_eq!(n.needs_leader(&a), !turned);
            assert!(!n.claim_leader(&a));
            n.set_wake_terminal(WakeTerminal::Leader);
            if hook_first {
                assert!(report().is_some());
                assert!(!n.claim_leader(&a));
                n.finished(&a, Outcome::Skipped(Skip::Consent), now);
                assert!(n
                    .tick(std::slice::from_ref(&view), now + 121 * SEC, 242000)
                    .is_empty());
                let newer = Seen {
                    unread: mixed(2, 9, 2, 9),
                    ..view.clone()
                };
                let next = n.tick(&[newer], now + 122 * SEC, 243000);
                assert_eq!(next.len(), 1);
                assert_eq!(next[0].newest, 9);
            } else {
                assert!(n.claim_leader(&a));
                assert!(report().is_none());
                n.finished(&a, Outcome::Skipped(Skip::Busy), now);
                assert!(report().is_some());
            }
        }
    }

    /// t-15534: under `leader`, an item the hook showed inside a turn is not woken for at once, but told again after 30 minutes from
    /// the hook's own telling and a last time 2 hours after that, then never, as a wake is.
    #[test]
    fn under_leader_the_hooks_line_is_told_again_twice_then_never() {
        let start = Instant::now();
        let view = Seen {
            route: Some(Route::Terminal),
            helper: false,
            machine: true,
            turned: true,
            leader_known: false,
            ..seen(AgentState::Idle, mixed(1, 8, 1, 8))
        };
        let hook = crate::hook_mail::Seen {
            role: crate::hook_mail::Role::Context,
            covered: true,
            direct: 1,
            newest: 8,
            stop_hook_active: false,
            person_started: true,
            quiet: true,
        };
        let n = Notices::default();
        n.set_standby(true, None);
        n.set_wake_terminal(WakeTerminal::Leader);
        let tick = |s: u64| {
            n.tick(
                std::slice::from_ref(&view),
                start + Duration::from_secs(s),
                s * 1000,
            )
        };
        tick(0);
        let a = tick(121).remove(0);
        // The hook shows the item inside a turn first; the terminal's try is given up.
        assert!(n
            .hook_mail(&a.agent, a.run, &hook, start + 121 * SEC, 121_000, true)
            .is_some());
        n.finished(&a, Outcome::Skipped(Skip::Consent), start + 121 * SEC);
        assert!(tick(242).is_empty());
        assert!(tick(121 + 29 * 60).is_empty());
        let again = tick(121 + 30 * 60 + 1);
        assert_eq!(again.len(), 1, "{again:?}");
        assert_eq!((again[0].newest, again[0].again), (8, 1));
        let first = 121 + 30 * 60 + 2;
        n.finished(
            &again[0],
            Outcome::Typed,
            start + Duration::from_secs(first),
        );
        assert!(tick(first + 2 * 3600 - 60).is_empty());
        let last = tick(first + 2 * 3600 + 1);
        assert_eq!((last.len(), last[0].again), (1, 2), "{last:?}");
        n.finished(
            &last[0],
            Outcome::Typed,
            start + Duration::from_secs(first + 2 * 3600 + 2),
        );
        for later in [3600, 24 * 3600] {
            assert!(tick(first + 2 * 3600 + later).is_empty());
        }
    }

    /// t-6321: a terminal run only the machine's `leader` line covers, with direct items but no leader known on this node, is never
    /// woken for them (its direct view holds none) and that is said once per newest item, not left silent.
    #[test]
    fn a_covered_run_without_a_known_leader_is_logged_once_per_newest_item() {
        let d = std::env::temp_dir().join(format!("agora-notice-noleader-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let n = Notices::default();
        n.set_audit_dir(&d);
        let covered = |direct: usize, newest: u64| Seen {
            route: Some(Route::Terminal),
            helper: false,
            machine: true,
            // The leader's items only: none, as no leader is known.
            no_leader: Some((direct, newest)),
            ..seen(AgentState::Idle, mixed(direct, newest, 0, 0))
        };
        let t0 = Instant::now();
        for (i, (direct, newest)) in [(1, 5), (1, 5), (2, 7), (2, 7)].into_iter().enumerate() {
            let at = 600 * (i as u64 + 1);
            assert!(n
                .tick(
                    &[covered(direct, newest)],
                    t0 + Duration::from_secs(at),
                    at * 1000
                )
                .is_empty());
        }
        let log = std::fs::read_to_string(d.join(AUDIT_FILE)).unwrap();
        let lines: Vec<&str> = log
            .lines()
            .filter(|l| l.ends_with("skipped reason=no_leader"))
            .collect();
        assert_eq!(lines.len(), 2, "once for item 5, once for item 7: {log}");
        assert!(
            lines[0].contains(" agent-1 count=1 ") && lines[1].contains(" count=2 "),
            "{log}"
        );
        // A run the owner enrolled is woken for any direct item: no such line for it.
        let enrolled_run = Seen {
            enrolled: true,
            ..covered(1, 9)
        };
        n.tick(&[enrolled_run], t0 + 3000 * SEC, 3_000_000);
        let after = std::fs::read_to_string(d.join(AUDIT_FILE)).unwrap();
        assert_eq!(
            after.lines().filter(|l| l.ends_with("no_leader")).count(),
            2,
            "{after}"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-6322: the record of resumes for mail reads the latest one within a day and the agents a bound held back within the hour and
    /// not resumed since; a line of the notices is not one of them.
    #[test]
    fn the_resume_record_reads_the_last_resume_and_the_held_agents() {
        let d = std::env::temp_dir().join(format!("agora-resume-record-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(resume_record(&d, 0), ResumeRecord::default(), "no file");
        let hour = 60 * 60 * 1000;
        let now = 100 * hour;
        let path = d.join(AUDIT_FILE);
        let id = |s: &str| AgentId::new(s);
        audit_resume(
            &path,
            now - 30 * hour,
            &id("agent-1"),
            1,
            "resumed senders=1 fresh=0",
        );
        audit_resume(
            &path,
            now - 2 * hour,
            &id("agent-2"),
            2,
            "resumed senders=1 fresh=1",
        );
        audit_resume(
            &path,
            now - 2 * hour,
            &id("agent-3"),
            1,
            "skipped reason=resume_budget",
        );
        audit_resume(
            &path,
            now - 10_000,
            &id("agent-4"),
            1,
            "skipped reason=plan_limit",
        );
        audit_resume(
            &path,
            now - 9_000,
            &id("agent-5"),
            1,
            "skipped reason=machine_budget",
        );
        audit_resume(
            &path,
            now - 8_000,
            &id("agent-5"),
            1,
            "resumed senders=1 fresh=0",
        );
        audit_resume(
            &path,
            now - 7_000,
            &id("agent-6"),
            1,
            "skipped reason=no_leader",
        );
        audit(
            &path,
            now - 6_000,
            &id("agent-7"),
            1,
            Outcome::Skipped(Skip::Budget),
        );
        assert_eq!(
            resume_record(&d, now),
            ResumeRecord {
                last: Some(("agent-5".into(), now - 8_000)),
                held: vec!["agent-4".into()],
            }
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn standby_wakes_stop_at_the_budget_until_the_window_rolls() {
        let d = std::env::temp_dir().join(format!("agora-notice-budget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let n = Notices::default();
        n.set_audit_dir(&d);
        n.set_standby_budget(2, 600 * SEC);
        let t0 = Instant::now();
        let mut at = 0u64;
        let mut wakes = 0;
        // Two agents answering each other: a new direct item every 91 s, for about 30 minutes; the run is looked at twice a cycle.
        for i in 1..=20u64 {
            let u = mixed(i as usize, i, i as usize, i);
            for step in [61, 30] {
                at += step;
                let now = t0 + Duration::from_secs(at);
                for w in n.tick(&[enrolled(u.clone())], now, at * 1000) {
                    wakes += 1;
                    n.finished(&w, Outcome::Sent, now);
                }
                if at < 600 {
                    assert!(wakes <= 2, "at most the budget in a window");
                }
            }
        }
        // 20 items over about 30 minutes: two wakes per 10-minute window, never more.
        assert!((4..=6).contains(&wakes), "{wakes}");
        let log = std::fs::read_to_string(d.join(AUDIT_FILE)).unwrap();
        let budget = log
            .lines()
            .filter(|l| l.ends_with("skipped reason=budget"))
            .count();
        assert!((1..=3).contains(&budget), "noted once per window: {log}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-15546: the owner's number holds, but a raised one never wakes an agent whose plan is nearly used: neither by a notice nor by
    /// its own hooks, which share the count.
    #[test]
    fn a_raised_number_of_wakes_never_wakes_an_agent_whose_plan_is_nearly_used() {
        let wakes = |per_hour: Option<usize>, used: u32| {
            let n = Notices::default();
            if let Some(w) = per_hour {
                n.set_wakes_per_hour(w);
            }
            n.set_plan_windows(vec![("codex".into(), used, 0)]);
            let t0 = Instant::now();
            let mut woken = 0;
            // A new item every 61 s for 50 minutes, each looked at once its grace is over.
            for i in 1..=49u64 {
                for at in [i * 61, i * 61 + 25] {
                    let now = t0 + Duration::from_secs(at);
                    let u = mixed(i as usize, i, i as usize, i);
                    for w in n.tick(&[enrolled(u)], now, at * 1000) {
                        woken += 1;
                        n.finished(&w, Outcome::Sent, now);
                    }
                }
            }
            // The run's own stop hook, asked at the end of that hour.
            let hook = crate::hook_mail::Seen {
                role: crate::hook_mail::Role::Stop,
                covered: true,
                direct: 60,
                newest: 60,
                stop_hook_active: false,
                person_started: false,
                quiet: true,
            };
            let at = 50 * 61;
            let v = n.hook_mail(
                &AgentId::new("agent-1"),
                Some([1; 16]),
                &hook,
                t0 + Duration::from_secs(at),
                at * 1000,
                false,
            );
            (woken, v.is_some())
        };
        assert_eq!(wakes(None, 10), (20, false), "nothing written: as before");
        assert_eq!(wakes(None, 100), (20, false));
        assert_eq!(wakes(Some(5), 10), (5, false));
        assert_eq!(wakes(Some(60), 10), (49, true));
        for used in [95, 100] {
            assert_eq!(wakes(Some(60), used), (20, false), "{used}% used");
        }
        assert_eq!(wakes(Some(5), 100), (5, false), "a lower number stays");
    }

    /// t-15546: a hook that asks before the node looked at the run: its plan is not known, so a raised number does not count yet.
    #[test]
    fn a_kind_not_known_yet_gets_no_raised_number() {
        let set = Some((60, STANDBY_WINDOW));
        assert_eq!(hour_budget(set, &[], None, 0).0, STANDBY_BUDGET);
        assert_eq!(hour_budget(set, &[], Some("codex"), 0).0, 60);
    }

    #[test]
    fn the_quiet_time_and_the_wakes_an_hour_take_their_bounds_only() {
        let s = Duration::from_secs;
        for (v, want) in [
            ("30s", Some(s(30))),
            ("90s", Some(s(90))),
            ("5m", Some(s(300))),
            ("1h", Some(s(3600))),
            ("60m", Some(s(3600))),
            ("29s", None),
            ("61m", None),
            ("2h", None),
            ("0m", None),
            ("120", None),
            ("m", None),
            ("+5m", None),
            ("5 m", None),
            ("1.5m", None),
            ("99999999999999999999h", None),
            ("9999999999999999999h", None),
            ("", None),
        ] {
            assert_eq!(parse_wake_quiet(v), want, "{v:?}");
        }
        for (v, want) in [
            ("1", Some(1)),
            ("60", Some(60)),
            ("0", None),
            ("61", None),
            ("+5", None),
            ("-1", None),
            ("many", None),
            ("", None),
        ] {
            assert_eq!(parse_wakes_per_hour(v), want, "{v:?}");
        }
    }

    /// t-15546: `mesh.wake_quiet` is the time a terminal must have been left alone before a wake is typed there.
    #[test]
    fn a_terminal_is_woken_after_the_quiet_time_the_owner_wrote() {
        for (quiet, woken_at_60) in [(30, true), (300, false)] {
            let n = Notices::default();
            n.set_wake_quiet(Duration::from_secs(quiet));
            let t0 = Instant::now();
            let look = |at: u64| {
                let v = Seen {
                    route: Some(Route::Terminal),
                    input_at: Some(t0),
                    ..enrolled(mixed(1, 1, 1, 1))
                };
                n.tick(&[v], t0 + Duration::from_secs(at), at * 1000).len()
            };
            assert_eq!(look(1), 0);
            assert_eq!(look(60) == 1, woken_at_60, "{quiet} s");
            if !woken_at_60 {
                assert_eq!(look(299), 0);
                assert_eq!(look(301), 1);
            }
        }
    }

    #[test]
    fn doctor_names_the_runs_held_at_the_budget_within_the_hour() {
        let d = std::env::temp_dir().join(format!("agora-notice-over-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(over_budget(&d, 0).is_empty(), "no audit file");
        let hour = 3_600_000;
        std::fs::write(
            d.join(AUDIT_FILE),
            [
                "1000 mesh_notice old-1 count=3 skipped reason=budget",
                "5000000 mesh_notice agent-2 count=3 skipped reason=budget",
                "5000001 mesh_notice agent-3 count=3 skipped reason=budget",
                "5000002 mesh_notice agent-3 count=4 sent",
                "5000003 mesh_notice agent-4 count=1 skipped reason=budget",
                "not a line",
                "",
            ]
            .join("\n"),
        )
        .unwrap();
        assert_eq!(over_budget(&d, 5_000_010), ["agent-2", "agent-4"]);
        assert_eq!(over_budget(&d, 5_000_003 + hour), ["agent-4"]);
        assert!(over_budget(&d, 5_000_004 + hour).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A terminal agent's wake that got through (the Enter was sent and the box showed it taken) ends with `confirmed`, not `sent`: the
    /// run is no longer held at the budget, however its notice was delivered ("no notice sent since").
    #[test]
    fn doctor_does_not_name_a_terminal_run_whose_wake_got_through() {
        let d = std::env::temp_dir().join(format!("agora-notice-over-t-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join(AUDIT_FILE),
            [
                "5000000 mesh_notice sent-run count=3 skipped reason=budget",
                "5000001 mesh_notice sent-run count=4 sent",
                "5000002 mesh_notice term-run count=3 skipped reason=budget",
                "5000003 mesh_notice term-run count=4 confirmed",
                "5000004 mesh_notice held-run count=3 skipped reason=budget",
            ]
            .join("\n"),
        )
        .unwrap();
        assert_eq!(over_budget(&d, 5_000_010), ["held-run"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-6331: doctor names the agents whose last stand within thirty minutes is parked.
    #[test]
    fn doctor_names_the_agents_standing_by_now() {
        let d = std::env::temp_dir().join(format!("agora-notice-stand-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(standing(&d, 0).is_empty(), "no audit file");
        let half = 1_800_000;
        std::fs::write(
            d.join(AUDIT_FILE),
            [
                "1000 mesh_notice old-1 count=0 stand parked",
                "5000000 mesh_notice agent-2 count=0 stand parked",
                "5000001 mesh_notice agent-3 count=0 stand parked",
                "5000002 mesh_notice agent-3 count=1 hook_block",
                "5000002 mesh_notice agent-3 count=0 stand ended=item secs=0",
                "5000003 mesh_notice agent-4 count=0 stand parked",
                "5000004 mesh_notice agent-5 count=0 stand ended=busy secs=0",
                "not a line",
                "",
            ]
            .join("\n"),
        )
        .unwrap();
        assert_eq!(standing(&d, 5_000_010), ["agent-2", "agent-4"]);
        assert_eq!(
            standing(&d, 5_000_001 + half),
            ["agent-4"],
            "a parked line older than a stand's time"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_audit_line_holds_the_agent_the_count_and_the_outcome_only() {
        let d = std::env::temp_dir().join(format!("agora-notice-audit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join(AUDIT_FILE);
        audit(&path, 7, &AgentId::new("agent-3"), 2, Outcome::Typed);
        audit(&path, 8, &AgentId::new("bad id\n"), 2, Outcome::Sent);
        audit(&path, 9, &AgentId::new("agent-3"), 4, Outcome::Confirmed);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "7 mesh_notice agent-3 count=2 typed\n9 mesh_notice agent-3 count=4 confirmed\n"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-2311: a skip says which refusal it was, with what the rule's last look saw, and nothing of the screen's text.
    #[test]
    fn a_skip_says_why() {
        let look = |state, ready, shows| {
            Some(ScreenCheck {
                state,
                ready,
                shows,
                scrolled: false,
                waits: None,
                ready_after: Duration::ZERO,
                holds: false,
                shown: 0,
            })
        };
        let cases = [
            (Outcome::Skipped(Skip::Busy), "skipped reason=busy"),
            (
                Outcome::Skipped(Skip::NotReady(look(Some(AgentState::Idle), false, false))),
                "skipped reason=not_ready state=idle ready=no",
            ),
            (
                Outcome::Skipped(Skip::NotReady(look(Some(AgentState::Working), true, false))),
                "skipped reason=not_ready state=working ready=yes",
            ),
            (
                Outcome::Skipped(Skip::NotReady(look(None, false, false))),
                "skipped reason=not_ready state=none ready=no",
            ),
            (
                Outcome::Skipped(Skip::NotReady(None)),
                "skipped reason=not_ready",
            ),
            (
                Outcome::Skipped(Skip::Typed(look(Some(AgentState::Idle), false, false))),
                "skipped reason=typed state=idle shows=no",
            ),
            (Outcome::Skipped(Skip::Gone), "skipped reason=gone"),
            (Outcome::Skipped(Skip::NoLeader), "skipped reason=no_leader"),
            (Outcome::Skipped(Skip::Narrow), "skipped reason=narrow"),
            (Outcome::Skipped(Skip::InTurn), "skipped reason=in_turn"),
            (Outcome::Skipped(Skip::Failed), "skipped reason=failed"),
            (Outcome::Skipped(Skip::Fault), "skipped reason=fault"),
            (Outcome::Typed, "typed"),
            (Outcome::Sent, "sent"),
            (Outcome::Stand(None), "stand parked"),
            (
                Outcome::Stand(Some((crate::hook_mail::StandEnd::Deadline, 1790))),
                "stand ended=deadline secs=1790",
            ),
            (
                Outcome::Stand(Some((crate::hook_mail::StandEnd::Refused("row"), 3))),
                "stand ended=row secs=3",
            ),
            (Outcome::StandRefused("person"), "stand refused=person"),
        ];
        for (outcome, words) in cases {
            assert_eq!(outcome.words(), words);
        }
        assert_eq!(
            Skip::from_refusal(StartupRefusal::Typed, None),
            Skip::Typed(None)
        );
        assert_eq!(
            Skip::from_refusal(StartupRefusal::Narrow, None),
            Skip::Narrow
        );
    }

    /// t-2311: notices finishing at once each leave one whole line (blackview's file had lines run into each other).
    #[test]
    fn lines_written_at_once_never_interleave() {
        let d =
            std::env::temp_dir().join(format!("agora-notice-audit-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join(AUDIT_FILE);
        let (threads, each) = (8, 200);
        std::thread::scope(|s| {
            for t in 0..threads {
                let path = &path;
                s.spawn(move || {
                    let agent = AgentId::new(format!("agent-{t}"));
                    for i in 0..each {
                        let outcome = Outcome::Skipped(Skip::NotReady(Some(ScreenCheck {
                            state: Some(AgentState::Idle),
                            ready: false,
                            shows: false,
                            scrolled: false,
                            waits: None,
                            ready_after: Duration::ZERO,
                            holds: false,
                            shown: 0,
                        })));
                        audit(path, 1_796_000_000_000 + i, &agent, 1, outcome);
                    }
                });
            }
        });
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), threads * each as usize);
        for line in lines {
            let w: Vec<&str> = line.split(' ').collect();
            assert!(
                w.len() == 8
                    && w[0].len() == 13
                    && w[1] == "mesh_notice"
                    && w[2].starts_with("agent-")
                    && w[3..]
                        == [
                            "count=1",
                            "skipped",
                            "reason=not_ready",
                            "state=idle",
                            "ready=no"
                        ],
                "a line run into another: {line:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
