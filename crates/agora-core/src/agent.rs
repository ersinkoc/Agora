//! Agents and terminals.

use crate::ids::{AgentId, NodeId, TerminalId, WorktreeId};
use crate::project::ProjectId;

/// Reported or detected state of an agent. `Done` means finished and not yet seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentState {
    Working,
    Blocked,
    Idle,
    Done,
    Unknown,
}

impl AgentState {
    /// Whether the agent is in a turn or waits for the person: a card given to it now waits behind that. `Unknown` says neither.
    pub fn in_a_turn(self) -> bool {
        match self {
            AgentState::Working | AgentState::Blocked => true,
            AgentState::Idle | AgentState::Done | AgentState::Unknown => false,
        }
    }
}

/// How deeply an agent kind is integrated (ADR-0004).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum IntegrationLevel {
    L0Generic,
    L1Manifest,
    L2Acp,
    L3Adapter,
}

/// Where a state came from. Reported state outranks screen-derived state (architecture §2.2); a terminal agent's hook report sits
/// between the two (ADR-0118 decision 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateSource {
    Screen,
    /// ADR-0118: a terminal agent's own report through its hooks. Fast, and corrected by the screen.
    Hook,
    /// A structured agent's or an adapter's report, or a node fact (exit, stop, crash).
    Reported,
}

/// ADR-0118 decision 4: `[hooks] trust_ms`, how long the screen must read another state on every check before it replaces a hook's.
pub const HOOK_TRUST_MS_DEFAULT: u64 = 5000;
pub const HOOK_TRUST_MS_MIN: u64 = 1000;
pub const HOOK_TRUST_MS_MAX: u64 = 60_000;

/// What the last hook report left for the screen to correct (ADR-0118 decision 4). Plain data; time is the caller's clock in ms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct HookWord {
    /// Input was written to the terminal since the report (ends a hook `blocked` once the screen reads something else).
    input_since: bool,
    /// The other state the screen has read on every check since, and when it first did.
    differ: Option<(AgentState, u64)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub id: AgentId,
    pub project: ProjectId,
    pub node: NodeId,
    /// `None` for non-git directories (L0 terminal without per-agent change tracking).
    pub worktree: Option<WorktreeId>,
    pub kind: String,
    pub level: IntegrationLevel,
    state: AgentState,
    state_source: StateSource,
    /// The agent's own session id, used for resume.
    pub session: Option<String>,
    hook: HookWord,
    hook_trust_ms: u64,
    /// ADR-0175 (t-6520): how many of the run's stands are open now (its `Stop` hook waiting for mail). While one is, a screen
    /// `working` does not replace a hook's `idle` or `done`: the tool's screen shows its hook running, not a turn.
    stands: u32,
    /// The latest time an observation carried, so [`Agent::observe`] (no clock) never lets time pass for the screen.
    last_ms: u64,
}

impl Agent {
    pub fn new(
        id: AgentId,
        project: ProjectId,
        node: NodeId,
        worktree: Option<WorktreeId>,
        kind: impl Into<String>,
        level: IntegrationLevel,
    ) -> Self {
        Self {
            id,
            project,
            node,
            worktree,
            kind: kind.into(),
            level,
            state: AgentState::Unknown,
            state_source: StateSource::Screen,
            session: None,
            hook: HookWord::default(),
            hook_trust_ms: HOOK_TRUST_MS_DEFAULT,
            stands: 0,
            last_ms: 0,
        }
    }

    pub fn state(&self) -> AgentState {
        self.state
    }

    /// Where the current state came from.
    pub fn state_source(&self) -> StateSource {
        self.state_source
    }

    /// ADR-0118: the kind's `[hooks] trust_ms`, clamped to 1000..=60000.
    pub fn set_hook_trust_ms(&mut self, ms: u64) {
        self.hook_trust_ms = ms.clamp(HOOK_TRUST_MS_MIN, HOOK_TRUST_MS_MAX);
    }

    /// ADR-0175 (t-6520): a stand of the run's `Stop` hook began (`true`) or ended (`false`). Every stand that began ends once, whatever
    /// ended it; a new process forgets them all ([`Agent::screen_starts_again`]).
    pub fn stand_changed(&mut self, began: bool) {
        self.stands = if began {
            self.stands.saturating_add(1)
        } else {
            self.stands.saturating_sub(1)
        };
    }

    /// Whether a stand of the run is open now.
    pub fn standing(&self) -> bool {
        self.stands > 0
    }

    /// Apply an observed state with no clock: as [`Agent::observe_at`] at the latest time seen, so a screen reading never builds up
    /// the time that would let it replace a hook's state (only a screen `blocked`, or input then another reading, does).
    pub fn observe(&mut self, state: AgentState, source: StateSource) -> bool {
        self.observe_at(state, source, self.last_ms)
    }

    /// Apply an observed state at `now_ms` (the caller's monotonic clock). Returns true if the state changed.
    /// - A reported state (adapter, structured agent, node fact) always wins, and the screen and hooks are ignored while it holds.
    /// - A hook report (ADR-0118 decision 4) is applied at once. The screen then corrects it: a screen `blocked` replaces it at once;
    ///   a hook `blocked` holds until input was written and the screen reads another state, or the screen read the same other state
    ///   on every check for `trust_ms`; a hook `working`, `idle` or `done` gives way to a different screen reading only after
    ///   `trust_ms` of it. Screen `idle` agrees with a hook's `done`. A screen with no opinion (`Unknown`) keeps the hook's state.
    ///   While a stand is open (ADR-0175), a screen `working` agrees with a hook's `idle` or `done` too.
    /// - Otherwise the screen speaks.
    pub fn observe_at(&mut self, state: AgentState, source: StateSource, now_ms: u64) -> bool {
        self.last_ms = self.last_ms.max(now_ms);
        match (source, self.state_source) {
            (StateSource::Screen | StateSource::Hook, StateSource::Reported) => false,
            (StateSource::Hook, _) => {
                // Decision 5: the same state again changes nothing on the wire, but the source is the hook and its window starts again.
                self.hook = HookWord::default();
                self.set(state, source)
            }
            (StateSource::Screen, StateSource::Hook) => self.screen_over_hook(state, now_ms),
            _ => self.set(state, source),
        }
    }

    fn set(&mut self, state: AgentState, source: StateSource) -> bool {
        let changed = self.state != state;
        self.state = state;
        self.state_source = source;
        changed
    }

    fn screen_over_hook(&mut self, seen: AgentState, now_ms: u64) -> bool {
        let rests = matches!(self.state, AgentState::Idle | AgentState::Done);
        let agrees = seen == self.state
            || (seen == AgentState::Idle && self.state == AgentState::Done)
            || (seen == AgentState::Working && rests && self.standing());
        if agrees || seen == AgentState::Unknown {
            self.hook.differ = None;
            return false;
        }
        if seen == AgentState::Blocked {
            self.hook = HookWord::default();
            return self.set(seen, StateSource::Screen);
        }
        if self.state == AgentState::Blocked && self.hook.input_since {
            self.hook = HookWord::default();
            return self.set(seen, StateSource::Screen);
        }
        let since = match self.hook.differ {
            Some((s, at)) if s == seen => at,
            _ => {
                self.hook.differ = Some((seen, now_ms));
                now_ms
            }
        };
        if now_ms.saturating_sub(since) >= self.hook_trust_ms {
            self.hook = HookWord::default();
            return self.set(seen, StateSource::Screen);
        }
        false
    }

    /// ADR-0118: input was written to the agent's terminal (a person's keys, or the node's typing). A hook `blocked` then ends at the
    /// next screen reading of another state.
    pub fn input_written(&mut self) {
        if self.state_source == StateSource::Hook {
            self.hook.input_since = true;
        }
    }

    /// A new process now backs this agent (restart or resume): forget the old process's state and let
    /// screen detection speak again. The session id is kept. Returns true if the state changed.
    pub fn process_restarted(&mut self) -> bool {
        self.screen_starts_again()
    }

    /// What was read so far no longer holds (a new process, or ADR-0094: the program run by hand in a Shell ended, and its rules
    /// with it): the state is unknown and the screen speaks again, even after a state the node or the agent reported. Returns true
    /// if the state changed.
    pub fn screen_starts_again(&mut self) -> bool {
        let changed = self.state != AgentState::Unknown;
        self.state = AgentState::Unknown;
        self.state_source = StateSource::Screen;
        self.hook = HookWord::default();
        self.stands = 0;
        changed
    }

    /// The user looked at a finished agent: `Done` becomes `Idle`.
    pub fn mark_seen(&mut self) {
        if self.state == AgentState::Done {
            self.state = AgentState::Idle;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalPurpose {
    Agent,
    Shell,
    Service,
}

/// A PTY-backed terminal on a node. Runtime handles live elsewhere (agora-node).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terminal {
    pub id: TerminalId,
    pub node: NodeId,
    pub purpose: TerminalPurpose,
    /// Set when `purpose` is `Agent`.
    pub agent: Option<AgentId>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent() -> Agent {
        Agent::new(
            AgentId::new("a"),
            ProjectId::new(None, &"b".repeat(40)).unwrap_or_else(|_| unreachable!()),
            NodeId::new("n"),
            None,
            "claude-code",
            IntegrationLevel::L1Manifest,
        )
    }

    #[test]
    fn starts_unknown() {
        assert_eq!(agent().state(), AgentState::Unknown);
    }

    #[test]
    fn reported_beats_screen() {
        let mut a = agent();
        assert!(a.observe(AgentState::Working, StateSource::Screen));
        assert!(a.observe(AgentState::Blocked, StateSource::Reported));
        assert!(!a.observe(AgentState::Idle, StateSource::Screen));
        assert_eq!(a.state(), AgentState::Blocked);
        assert!(a.observe(AgentState::Idle, StateSource::Reported));
    }

    #[test]
    fn a_new_process_lets_screen_detection_speak_again() {
        let mut a = agent();
        a.observe(AgentState::Done, StateSource::Reported);
        assert!(!a.observe(AgentState::Working, StateSource::Screen));
        assert!(a.process_restarted());
        assert_eq!(a.state(), AgentState::Unknown);
        assert!(a.observe(AgentState::Working, StateSource::Screen));
        assert!(!a.process_restarted() || a.state() == AgentState::Unknown);
    }

    /// M8.7 on Linux: a node fact of `Unknown` (the old way a hand-run program's mark ended) shut the screen out for good; starting the
    /// screen again lets the next program's rules be read, from an unchanged `Unknown` as well.
    #[test]
    fn the_screen_starting_again_is_read_even_after_a_reported_unknown() {
        let mut a = agent();
        a.observe(AgentState::Unknown, StateSource::Reported);
        assert!(!a.observe(AgentState::Idle, StateSource::Screen));
        assert!(!a.screen_starts_again(), "already unknown");
        assert!(a.observe(AgentState::Idle, StateSource::Screen));
        assert_eq!(a.state_source(), StateSource::Screen);
    }

    #[test]
    fn done_becomes_idle_when_seen() {
        let mut a = agent();
        a.observe(AgentState::Done, StateSource::Reported);
        a.mark_seen();
        assert_eq!(a.state(), AgentState::Idle);
        a.observe(AgentState::Working, StateSource::Reported);
        a.mark_seen();
        assert_eq!(a.state(), AgentState::Working);
    }

    const W: AgentState = AgentState::Working;
    const B: AgentState = AgentState::Blocked;
    const I: AgentState = AgentState::Idle;
    const D: AgentState = AgentState::Done;
    const U: AgentState = AgentState::Unknown;
    const SCREEN: StateSource = StateSource::Screen;
    const HOOK: StateSource = StateSource::Hook;

    #[test]
    fn a_hook_report_is_applied_at_once_and_a_screen_blocked_replaces_it_at_once() {
        let mut a = agent();
        assert!(a.observe_at(I, SCREEN, 0));
        assert!(a.observe_at(W, HOOK, 10));
        assert_eq!(a.state_source(), HOOK);
        // The screen still shows the idle box a moment later: the hook's working stays.
        assert!(!a.observe_at(I, SCREEN, 20));
        // A visible question beats the hook.
        assert!(a.observe_at(B, SCREEN, 30));
        assert_eq!((a.state(), a.state_source()), (B, SCREEN));
        for hook in [I, D] {
            a.observe_at(hook, HOOK, 40);
            assert!(
                a.observe_at(B, SCREEN, 41),
                "screen blocked over hook {hook:?}"
            );
        }
    }

    #[test]
    fn a_hook_state_gives_way_only_to_a_screen_that_reads_the_same_other_state_for_trust_ms() {
        let mut a = agent();
        a.observe_at(W, HOOK, 1000);
        assert!(!a.observe_at(I, SCREEN, 1100));
        assert!(!a.observe_at(I, SCREEN, 5000));
        // A reading of another state starts the count again.
        assert!(!a.observe_at(D, SCREEN, 5500));
        assert!(!a.observe_at(I, SCREEN, 6000));
        assert!(!a.observe_at(I, SCREEN, 10_999));
        assert!(a.observe_at(I, SCREEN, 11_000));
        assert_eq!((a.state(), a.state_source()), (I, SCREEN));
        // A hook report in between starts the count again too.
        a.observe_at(W, HOOK, 20_000);
        assert!(!a.observe_at(I, SCREEN, 20_100));
        a.observe_at(W, HOOK, 24_000);
        assert!(!a.observe_at(I, SCREEN, 25_200));
        assert!(a.observe_at(I, SCREEN, 30_200));
        // A screen with no opinion keeps the hook's state and breaks the count.
        a.observe_at(W, HOOK, 40_000);
        assert!(!a.observe_at(I, SCREEN, 40_000));
        assert!(!a.observe_at(U, SCREEN, 43_000));
        assert!(!a.observe_at(I, SCREEN, 45_000));
        assert_eq!(a.state(), W);
        // trust_ms is the kind's, within its bounds.
        a.set_hook_trust_ms(10);
        a.observe_at(W, HOOK, 50_000);
        assert!(!a.observe_at(I, SCREEN, 50_000));
        assert!(!a.observe_at(I, SCREEN, 50_999));
        assert!(a.observe_at(I, SCREEN, 51_000));
    }

    #[test]
    fn screen_idle_agrees_with_a_hook_done() {
        let mut a = agent();
        a.observe_at(D, HOOK, 0);
        assert!(!a.observe_at(I, SCREEN, 1));
        assert!(!a.observe_at(I, SCREEN, 60_000));
        assert_eq!((a.state(), a.state_source()), (D, HOOK));
    }

    #[test]
    fn a_hook_blocked_holds_until_input_then_another_reading_or_trust_ms() {
        let mut a = agent();
        a.observe_at(B, HOOK, 0);
        // A dialog the rules do not know: the screen has no opinion, the hook's blocked stays.
        assert!(!a.observe_at(U, SCREEN, 100));
        assert!(!a.observe_at(W, SCREEN, 200));
        assert_eq!(a.state(), B);
        // The person answers in the terminal: the next reading of another state ends it.
        a.input_written();
        assert!(!a.observe_at(U, SCREEN, 300));
        assert!(!a.observe_at(B, SCREEN, 350));
        assert!(a.observe_at(W, SCREEN, 400));
        assert_eq!((a.state(), a.state_source()), (W, SCREEN));
        // Without input, only trust_ms of the same other state ends it.
        a.observe_at(B, HOOK, 1000);
        assert!(!a.observe_at(I, SCREEN, 1000));
        assert!(!a.observe_at(I, SCREEN, 5999));
        assert!(a.observe_at(I, SCREEN, 6000));
        // Input written before the hook's report does not count for it.
        a.input_written();
        a.observe_at(B, HOOK, 7000);
        assert!(!a.observe_at(W, SCREEN, 7100));
    }

    #[test]
    fn reported_states_outrank_hooks_and_a_new_process_forgets_the_hook() {
        let mut a = agent();
        a.observe_at(W, HOOK, 0);
        assert!(a.observe_at(D, StateSource::Reported, 1));
        assert!(!a.observe_at(W, HOOK, 2));
        assert_eq!(a.state(), D);
        a.process_restarted();
        a.observe_at(B, HOOK, 3);
        a.input_written();
        a.process_restarted();
        assert!(a.observe_at(I, SCREEN, 4));
        assert_eq!(a.state_source(), SCREEN);
    }

    /// ADR-0175 (t-6520): while the run's `Stop` hook stands, the tool's screen shows the hook running; that is no turn.
    #[test]
    fn while_a_stand_is_open_a_screen_working_never_replaces_a_hook_idle() {
        let mut a = agent();
        a.set_hook_trust_ms(5000);
        a.observe_at(I, HOOK, 0);
        a.stand_changed(true);
        assert!(a.standing());
        for t in (0..60_000).step_by(500) {
            assert!(!a.observe_at(W, SCREEN, t));
        }
        assert_eq!((a.state(), a.state_source()), (I, HOOK));
        // A hook done rests too; a screen blocked (a question) still replaces it at once.
        a.observe_at(D, HOOK, 60_000);
        assert!(!a.observe_at(W, SCREEN, 70_000));
        assert!(a.observe_at(B, SCREEN, 70_500));
        assert_eq!((a.state(), a.state_source()), (B, SCREEN));
        // Only a resting hook state is kept: a hook working during a stand gives way as before.
        a.observe_at(W, HOOK, 80_000);
        assert!(!a.observe_at(I, SCREEN, 80_000));
        assert!(a.observe_at(I, SCREEN, 85_000));
        // A reported state (the process ended) outranks the hook and the stand.
        a.observe_at(I, HOOK, 90_000);
        assert!(a.observe_at(D, StateSource::Reported, 90_001));
    }

    /// Every way a stand ends lets the screen speak again: its end, a newer stand's end after its own, and a new process.
    #[test]
    fn a_stand_that_ended_lets_a_screen_working_replace_a_hook_idle_after_trust_ms() {
        let mut a = agent();
        a.set_hook_trust_ms(5000);
        a.observe_at(I, HOOK, 0);
        a.stand_changed(true);
        assert!(!a.observe_at(W, SCREEN, 10_000));
        a.stand_changed(false);
        assert!(!a.standing());
        assert!(!a.observe_at(W, SCREEN, 10_500));
        assert!(a.observe_at(W, SCREEN, 15_500));
        // Two stands open (a newer one began before the older's end was noted): the state rests until both ended.
        a.observe_at(I, HOOK, 20_000);
        a.stand_changed(true);
        a.stand_changed(true);
        a.stand_changed(false);
        assert!(a.standing());
        assert!(!a.observe_at(W, SCREEN, 20_500));
        assert!(!a.observe_at(W, SCREEN, 30_000));
        a.stand_changed(false);
        assert!(!a.observe_at(W, SCREEN, 30_500));
        assert!(a.observe_at(W, SCREEN, 35_500));
        // More ends than beginnings never go below none.
        a.stand_changed(false);
        assert!(!a.standing());
        // A new process forgets an open stand (its end may never be noted).
        a.observe_at(I, HOOK, 40_000);
        a.stand_changed(true);
        a.process_restarted();
        assert!(!a.standing());
        a.observe_at(I, HOOK, 41_000);
        assert!(!a.observe_at(W, SCREEN, 41_000));
        assert!(a.observe_at(W, SCREEN, 46_000));
    }

    #[test]
    fn without_a_clock_the_screen_never_outlasts_a_hook() {
        let mut a = agent();
        a.observe_at(W, HOOK, 100);
        for _ in 0..1000 {
            assert!(!a.observe(I, SCREEN));
        }
        assert!(a.observe(B, SCREEN));
    }

    #[test]
    fn levels_are_ordered() {
        assert!(IntegrationLevel::L2Acp > IntegrationLevel::L1Manifest);
    }

    #[test]
    fn same_observation_does_not_change_state() {
        let mut a = agent();
        assert!(a.observe_at(AgentState::Working, StateSource::Hook, 1));
        assert!(!a.observe_at(AgentState::Working, StateSource::Hook, 2));
        assert!(!a.observe_at(AgentState::Working, StateSource::Screen, 3));
        assert!(!a.observe_at(AgentState::Working, StateSource::Screen, 1_000_000));
        assert_eq!(a.state_source(), StateSource::Hook);
    }

    #[test]
    fn input_does_not_cancel_idle_hook() {
        let mut a = agent();
        assert!(a.observe_at(AgentState::Idle, StateSource::Hook, 1));
        a.input_written();
        assert!(!a.observe_at(AgentState::Working, StateSource::Screen, 2));
        assert_eq!(a.state(), AgentState::Idle);
    }

    #[test]
    fn input_without_a_hook_report_leaves_the_agent_unchanged() {
        for source in [SCREEN, StateSource::Reported] {
            let mut a = agent();
            assert!(a.observe_at(B, source, 1));
            let before = a.clone();
            a.input_written();
            assert_eq!(a, before, "{source:?}");
        }
    }
}
