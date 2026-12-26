//! ADR-0169 decisions 2–4 and 7 (t-6003 S3a): the runner of a flow, as plain data. The board's writer (a node's broker for a project on
//! one machine, the hub for a shared one) keeps a [`FlowUse`] per enabled flow and a [`RunState`] per task in a run, asks [`Runner::idle`]
//! and [`Runner::advance`] what to do, does it through a command it already has (a give, a check request, a move, a notice), and reports
//! it back with [`Runner::complete`] or [`Runner::check_result`] in the same transaction as the board change. Pure: no I/O, no clock of
//! its own (every call takes `now`), nothing here reads what an agent wrote.
//!
//! - **What may choose a way.** Only a check's outcome (its exit status or declared metric, read on the node) and the board facts the
//!   writer itself committed ([`TaskFact`]). A report's text, a message or a task's text never does (decision 3).
//! - **One task at a time per flow** (phase a): an edge to a `take` step ends the task's run, and the flow takes its next task with that
//!   step.
//! - **A restart repeats nothing committed.** A give is recorded as [`Phase::Given`] with its claim, a check as [`Phase::CheckSent`]
//!   before it leaves; a passive step (a wait, a branch) is read again from the facts. A check whose result was lost in a restart is
//!   never sent again by itself: [`Runner::lost`] pauses the run, and the owner's enabling the same flow again resumes it
//!   ([`Runner::resume`]).
//! - **A give to a reported task.** A forward give gives a review task that names it ([`GiveTarget::Review`], ADR-0155's review
//!   independence). After a back edge, the flow may put the reported task back to open first ([`GiveTarget::Task`] `reopen`) only with
//!   [`Runner::sends_reported_back`], the maintainer's open call (t-6003 Q7(b): the reported task is the flow's until its `ask review`
//!   step); without it the run pauses there. Accepting or returning a Review stays the person's: an `ask` step only waits for it.

use std::collections::BTreeMap;

use crate::flow::{loop_max, AskFor, Edge, Flow, Kind, MessageTo, MoveColumn, TakeColumn, WaitFor};

/// Tasks a flow takes while enabled (ADR-0169 decision 7): the default and the most a statement may give.
pub const DEFAULT_TASKS: u32 = 10;
pub const MAX_TASKS: u32 = 100;
/// Steps per task.
pub const DEFAULT_STEPS_PER_TASK: u32 = 50;
pub const MAX_STEPS_PER_TASK: u32 = 500;
/// Checks per hour per project.
pub const DEFAULT_CHECKS_PER_HOUR: u32 = 20;
pub const MAX_CHECKS_PER_HOUR: u32 = 120;
const HOUR_MS: u64 = 60 * 60 * 1000;

/// A flow's budget with the defaults filled in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub tasks: u32,
    pub steps_per_task: u32,
    pub checks_per_hour: u32,
}

impl Budget {
    /// The budget a statement gives (zero: the default); `None` when one is over its cap.
    pub fn resolve(tasks: u32, steps_per_task: u32, checks_per_hour: u32) -> Option<Self> {
        let pick = |given: u32, default: u32, max: u32| match given {
            0 => Some(default),
            n if n <= max => Some(n),
            _ => None,
        };
        Some(Self {
            tasks: pick(tasks, DEFAULT_TASKS, MAX_TASKS)?,
            steps_per_task: pick(steps_per_task, DEFAULT_STEPS_PER_TASK, MAX_STEPS_PER_TASK)?,
            checks_per_hour: pick(
                checks_per_hour,
                DEFAULT_CHECKS_PER_HOUR,
                MAX_CHECKS_PER_HOUR,
            )?,
        })
    }
}

/// Why a flow cannot run on a board, though it parses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unrunnable {
    /// The first step is not a `take`: a run would have no task.
    FirstNotTake,
    /// An `ask` for `go_on`: the schema has no card for it yet (agent-224, 2026-12-11).
    GoOn { step: String },
    /// An `ask` for `review` on a board without Review: nobody could decide it.
    ReviewOff { step: String },
    /// A `move` to `doing` on a machine's own board: a card is Doing there only by a give (t-6003 Q2).
    MoveDoing { step: String },
}

/// Whether `flow` can run on a board with Review on or off. The writer refuses to enable it otherwise.
pub fn runnable(flow: &Flow, review_on: bool) -> Result<(), Unrunnable> {
    if !matches!(flow.steps.first().map(|s| &s.kind), Some(Kind::Take { .. })) {
        return Err(Unrunnable::FirstNotTake);
    }
    for step in &flow.steps {
        match &step.kind {
            Kind::Ask {
                on: AskFor::GoOn, ..
            } => {
                return Err(Unrunnable::GoOn {
                    step: step.id.clone(),
                })
            }
            Kind::Ask {
                on: AskFor::Review, ..
            } if !review_on => {
                return Err(Unrunnable::ReviewOff {
                    step: step.id.clone(),
                })
            }
            _ => {}
        }
    }
    Ok(())
}

/// [`runnable`] on a machine's own board, which has no To do or Blocked column (t-6003 Q9): there a card is Doing only by a give.
pub fn runnable_on_node_board(flow: &Flow, review_on: bool) -> Result<(), Unrunnable> {
    runnable(flow, review_on)?;
    match flow.steps.iter().find(|s| {
        matches!(
            s.kind,
            Kind::Move {
                column: MoveColumn::Doing,
                ..
            }
        )
    }) {
        Some(step) => Err(Unrunnable::MoveDoing {
            step: step.id.clone(),
        }),
        None => Ok(()),
    }
}

/// What an enabled flow has used, kept by the writer with the flow and committed with each change of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FlowUse {
    /// Tasks taken since the flow was enabled.
    pub tasks_taken: u32,
    /// When each check of the last hour was sent (milliseconds since the Unix epoch), oldest first; older ones are dropped.
    pub checks: Vec<u64>,
    /// The `take` step the flow takes its next task with: the first step, then the one the last run's edge led to.
    pub next_take: usize,
}

// Both the displayed count and the runner use this window. A future timestamp has age zero.
fn in_last_hour(now_ms: u64, sent_ms: u64) -> bool {
    now_ms.saturating_sub(sent_ms) < HOUR_MS
}

impl FlowUse {
    /// ADR-0176: how many of its checks were sent in the hour before `now_ms`, by the rule the runner keeps the budget with (a check
    /// time ahead of `now_ms`, another clock's, still counts).
    pub fn checks_this_hour(&self, now_ms: u64) -> u32 {
        let n = self
            .checks
            .iter()
            .filter(|&&t| in_last_hour(now_ms, t))
            .count();
        u32::try_from(n).unwrap_or(u32::MAX)
    }
}

/// Why a run, or the whole flow, stopped going on. The writer says so to the person; the budget ones pause the flow (decision 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    /// The flow's tasks are used up (`flow.budget_spent` `limit` `tasks`).
    TasksSpent,
    /// This task's steps are used up (`steps_per_task`).
    StepsSpent,
    /// The project's checks of the last hour are used up (`checks_per_hour`).
    ChecksSpent,
    /// The statement's expiry passed, by the writer's clock.
    Expired,
    /// A check was sent and its result was lost (a restart of the writer); it is not sent again by itself.
    CheckLost,
    /// The node refused or timed out the check, or the writer refused a step (the writer keeps the code).
    Refused,
    /// The owner's Stop.
    Stopped,
    /// The run's state does not fit its flow (a stored run of another version); nothing more is done with it.
    Inconsistent,
}

impl Pause {
    /// Whether this pause is the flow's budget or wall time, which pauses the whole flow (`FlowState::BUDGET_SPENT`, `EXPIRED`).
    pub fn of_the_flow(self) -> bool {
        matches!(
            self,
            Pause::TasksSpent | Pause::StepsSpent | Pause::ChecksSpent | Pause::Expired
        )
    }
}

/// Why a task's run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndWhy {
    /// An edge to a `take` step: the flow takes its next task.
    Next,
    /// The person returned the task's Review and the `ask` step has no `returned` edge.
    Returned,
    /// The card was moved to Blocked and the leader told (a given-back task or a used-up loop, by default).
    Blocked,
    /// The task left the run: deleted, archived, finished by a person, or held by an agent the flow did not give it to.
    TaskGone,
    /// The owner stopped this task's run.
    Stopped,
}

/// Whose report a `wait` reads: the task itself, or the review task the flow gave for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Holder {
    #[default]
    Task,
    Review,
}

/// Where a task's run is in its current step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    /// At the step, nothing of it done yet.
    At,
    /// The step's give was committed with this claim (of the task or of its review task).
    Given {
        claim_revision: u64,
    },
    /// The step's check was sent with this id; its result is taken once.
    CheckSent {
        run_id: [u8; 16],
        at_ms: u64,
    },
    /// A `wait` or an `ask` waits, since this time.
    Waiting {
        since_ms: u64,
    },
    /// The card is to be moved to Blocked and the leader told, which ends the run.
    Blocking,
    Ended(EndWhy),
}

/// The note an edge carries to the next give: the flow's fixed text, and a check's output tail (untrusted) when the edge asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub text: Option<String>,
    pub tail: Option<String>,
}

/// Which edge of a step was taken, for counting a loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EdgeKey {
    Next,
    GivenBack,
    Timeout,
    IfTrue,
    IfFalse,
    Returned,
    Exhausted,
}

/// One task's run of a flow, kept by the writer with the task and committed with each change of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunState {
    /// The current step's index in [`Flow::steps`].
    pub step: usize,
    pub phase: Phase,
    /// Set while the run waits for the owner (the step and phase stay as they were, so nothing committed is done again).
    pub paused: Option<Pause>,
    /// How many times each back edge was taken in this run, by the step it leaves and its key.
    pub loops: BTreeMap<(usize, EdgeKey), u8>,
    /// All back edges taken in this run (what the card shows).
    pub loop_count: u32,
    /// Steps entered in this run.
    pub steps_used: u32,
    /// The last edge's note (the flow's text).
    pub last_note: Option<String>,
    /// The last check's output tail (untrusted), kept for an edge that asks for it.
    pub tail: Option<String>,
    /// The note for the next give, if an edge left one.
    pub carried: Option<Note>,
    /// A back edge was taken since the last give: a give to a reported task puts it back to open first.
    pub sent_back: bool,
    /// Whose report the next `wait` reads.
    pub given_to: Holder,
    /// The board revision of this run's last claim of the original task, when its writer records it.
    pub task_claim_revision: Option<u64>,
}

impl RunState {
    /// Identify the writer's committed claim, retaining the original task's assignment across later steps.
    pub fn record_claim_revision(&mut self, revision: u64) {
        if let Phase::Given { claim_revision } = &mut self.phase {
            *claim_revision = revision;
            if self.given_to == Holder::Task {
                self.task_claim_revision = Some(revision);
            }
        }
    }

    /// [`Runner::lost`], for a writer that reads its runs back before it has the flow at hand.
    pub fn lose_check(&mut self) {
        self.end_check(Pause::CheckLost);
    }

    /// [`Runner::refused`], for a writer that met the refusal without the flow at hand.
    pub fn refuse_check(&mut self) {
        self.end_check(Pause::Refused);
    }

    /// A check sent that no result will settle: the run stands at the check's step again, paused `why`, so only the owner's resume
    /// sends it, once more.
    fn end_check(&mut self, why: Pause) {
        if matches!(self.phase, Phase::CheckSent { .. }) {
            self.phase = Phase::At;
            self.paused = Some(why);
        }
    }

    /// [`Runner::resume`]: the owner enabled the same flow again.
    pub fn resume(&mut self) {
        if self.paused.take().is_some() {
            self.steps_used = 0;
            // ADR-0169 decision 7 (t-6451 F2670): a pause ends a check still out, and its result is dropped. Resumed, the run stands
            // at the check's step again, so the check is sent again with a new id; before, it waited for good on the ended one.
            if matches!(self.phase, Phase::CheckSent { .. }) {
                self.phase = Phase::At;
            }
        }
    }

    fn at(step: usize) -> Self {
        Self {
            step,
            phase: Phase::At,
            paused: None,
            loops: BTreeMap::new(),
            loop_count: 0,
            steps_used: 0,
            last_note: None,
            tail: None,
            carried: None,
            sent_back: false,
            given_to: Holder::Task,
            task_claim_revision: None,
        }
    }
}

/// A board fact about a task, as the writer committed it, relative to the run's last give.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskFact {
    /// Open, and not given back since the run's last give.
    Open,
    /// Held under the run's last give, nothing reported yet.
    Held,
    /// Its holder reported it (Review, or Done on a board without Review), and no person decided it.
    Reported,
    /// Its holder gave it back (blocked) after the run's last give.
    GivenBack,
    /// A person accepted its Review.
    ReviewAccepted,
    /// A person returned its Review.
    ReviewReturned,
    /// It left the run: deleted, archived, finished by a person, or held by an agent the flow did not give it to.
    Gone,
}

/// The facts a step may read: the task's, and its review task's while the flow gave one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    pub task: TaskFact,
    pub review: Option<TaskFact>,
}

impl Facts {
    pub fn task(task: TaskFact) -> Self {
        Self { task, review: None }
    }
}

/// What a give gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GiveTarget {
    /// The task itself; with `reopen`, the flow first puts it back to open (it was reported and a back edge sends it back).
    Task { reopen: bool },
    /// A review task that names the task (`reviews`), made by the flow and given (ADR-0155: never to an agent that held the task).
    Review,
}

/// What the writer does next for a task's run.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Nothing until the board changes, or until `until_ms` (a `wait`'s `seconds`).
    Wait {
        until_ms: Option<u64>,
    },
    /// Give to the agent bound to `slot`, with the carried note.
    Give {
        slot: String,
        target: GiveTarget,
        note: Option<Note>,
    },
    /// Ask the holder's machine to run the check `step_id` of the signed flow.
    Check {
        step_id: String,
    },
    Move {
        column: MoveColumn,
    },
    Message {
        to: MessageTo,
        text: String,
    },
    /// Move the card to Blocked and tell the leader; then [`Runner::complete`] with [`Done::Blocked`] ends the run.
    BlockAndTell,
    /// The run is over.
    End(EndWhy),
    Paused(Pause),
}

/// What a flow with no task in hand does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Idle {
    /// Take the next task of `column` (with `label`), by the board's order; none there: wait for a board change.
    Take {
        column: TakeColumn,
        label: Option<String>,
    },
    Paused(Pause),
}

/// What the writer did for an [`Action`], committed with the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    /// The give was committed with this claim, to this holder.
    Given {
        claim_revision: u64,
        to: Holder,
    },
    /// The check request is on its way with this id.
    CheckSent {
        run_id: [u8; 16],
    },
    Moved,
    Messaged,
    /// The card is in Blocked and the leader was told.
    Blocked,
}

/// A flow in force, read with what its statement says.
#[derive(Debug, Clone, Copy)]
pub struct Runner<'a> {
    pub flow: &'a Flow,
    pub budget: Budget,
    pub expires_at_ms: u64,
    /// t-6003 Q7(b), the maintainer's call: a back edge may put a reported task back to open before the person is asked.
    pub sends_reported_back: bool,
}

impl Runner<'_> {
    fn is_take(&self, at: usize) -> bool {
        matches!(
            self.flow.steps.get(at).map(|s| &s.kind),
            Some(Kind::Take { .. })
        )
    }

    /// What a give at the run's step gives, the task's board fact being `task`: `None` when the flow may not (a reported task sent back
    /// along a back edge, without [`Self::sends_reported_back`]).
    pub fn give_target(&self, run: &RunState, task: TaskFact) -> Option<GiveTarget> {
        match task {
            TaskFact::Reported if run.sent_back => self
                .sends_reported_back
                .then_some(GiveTarget::Task { reopen: true }),
            TaskFact::Reported => Some(GiveTarget::Review),
            _ => Some(GiveTarget::Task { reopen: false }),
        }
    }

    /// What the flow does with no task in hand.
    pub fn idle(&self, used: &FlowUse, now_ms: u64) -> Idle {
        if now_ms >= self.expires_at_ms {
            return Idle::Paused(Pause::Expired);
        }
        if used.tasks_taken >= self.budget.tasks {
            return Idle::Paused(Pause::TasksSpent);
        }
        match self.flow.steps.get(used.next_take).map(|s| &s.kind) {
            Some(Kind::Take { column, label, .. }) => Idle::Take {
                column: *column,
                label: label.clone(),
            },
            _ => Idle::Paused(Pause::Inconsistent),
        }
    }

    /// The run of a task just taken with `used.next_take` (the take committed): it counts against the budget and goes on along the
    /// take's edge.
    pub fn start(&self, used: &mut FlowUse) -> RunState {
        used.tasks_taken = used.tasks_taken.saturating_add(1);
        let take = used.next_take;
        let mut run = RunState::at(take);
        match self.flow.steps.get(take).map(|s| &s.kind) {
            Some(Kind::Take { next, .. }) => self.follow(&mut run, used, take, EdgeKey::Next, next),
            _ => run.paused = Some(Pause::Inconsistent),
        }
        run
    }

    /// What to do next for `run`, given the board's facts now. A passive step (a give already committed, a wait whose fact came, a
    /// branch) moves `run` on by itself; the writer commits `run` when it changed, with the action's board change when there is one.
    pub fn advance(
        &self,
        run: &mut RunState,
        facts: Facts,
        used: &mut FlowUse,
        now_ms: u64,
    ) -> Action {
        if let Phase::Ended(why) = run.phase {
            return Action::End(why);
        }
        if let Some(p) = run.paused {
            return Action::Paused(p);
        }
        if facts.task == TaskFact::Gone {
            run.phase = Phase::Ended(EndWhy::TaskGone);
            return Action::End(EndWhy::TaskGone);
        }
        if now_ms >= self.expires_at_ms {
            return self.pause(run, Pause::Expired);
        }
        // Every pass either answers or follows an edge, which counts a step: the steps budget ends the loop. The bound is a guard.
        for _ in 0..=MAX_STEPS_PER_TASK as usize + self.flow.steps.len() {
            if let Phase::Ended(why) = run.phase {
                return Action::End(why);
            }
            if let Some(p) = run.paused {
                return Action::Paused(p);
            }
            if run.phase == Phase::Blocking {
                return Action::BlockAndTell;
            }
            if run.phase == Phase::At && run.steps_used > self.budget.steps_per_task {
                return self.pause(run, Pause::StepsSpent);
            }
            let at = run.step;
            let Some(step) = self.flow.steps.get(at) else {
                return self.pause(run, Pause::Inconsistent);
            };
            match (&step.kind, run.phase.clone()) {
                // An edge to a take ends the run before it gets here; a stored run at one is not this flow's.
                (Kind::Take { .. }, _) => return self.pause(run, Pause::Inconsistent),
                (Kind::Give { slot, .. }, Phase::At) => {
                    let Some(target) = self.give_target(run, facts.task) else {
                        return self.pause(run, Pause::Refused);
                    };
                    return Action::Give {
                        slot: slot.clone(),
                        target,
                        note: run.carried.clone(),
                    };
                }
                (Kind::Give { next, .. }, Phase::Given { .. }) => {
                    self.follow(run, used, at, EdgeKey::Next, next);
                }
                (Kind::Wait { .. } | Kind::Ask { .. }, Phase::At) => {
                    run.phase = Phase::Waiting { since_ms: now_ms };
                }
                (
                    Kind::Wait {
                        on,
                        seconds,
                        next,
                        given_back,
                        timeout,
                    },
                    Phase::Waiting { since_ms },
                ) => {
                    let fact = match run.given_to {
                        Holder::Task => Some(facts.task),
                        Holder::Review => facts.review,
                    };
                    if matches!(
                        (on, fact),
                        (WaitFor::Reported | WaitFor::GivenBack, Some(TaskFact::Gone))
                    ) {
                        run.phase = Phase::Ended(EndWhy::TaskGone);
                        return Action::End(EndWhy::TaskGone);
                    }
                    let taken = match (on, fact) {
                        (WaitFor::Reported, Some(TaskFact::Reported)) => {
                            Some((EdgeKey::Next, Some(next)))
                        }
                        (WaitFor::Reported, Some(TaskFact::GivenBack)) => {
                            Some((EdgeKey::GivenBack, given_back.as_ref()))
                        }
                        (WaitFor::GivenBack, Some(TaskFact::GivenBack)) => {
                            Some((EdgeKey::Next, Some(next)))
                        }
                        (WaitFor::ReviewDecided, _)
                            if matches!(
                                facts.task,
                                TaskFact::ReviewAccepted | TaskFact::ReviewReturned
                            ) =>
                        {
                            Some((EdgeKey::Next, Some(next)))
                        }
                        _ => None,
                    };
                    match taken {
                        Some((key, Some(edge))) => self.follow(run, used, at, key, edge),
                        // Given back with no `given_back` edge: the card to Blocked and the leader told.
                        Some((_, None)) => run.phase = Phase::Blocking,
                        None => {
                            let Some(s) = seconds else {
                                return Action::Wait { until_ms: None };
                            };
                            let until = since_ms.saturating_add(u64::from(*s) * 1000);
                            match timeout {
                                Some(edge) if now_ms >= until => {
                                    self.follow(run, used, at, EdgeKey::Timeout, edge)
                                }
                                _ => {
                                    return Action::Wait {
                                        until_ms: Some(until),
                                    }
                                }
                            }
                        }
                    }
                }
                (
                    Kind::Ask {
                        on: AskFor::Review,
                        next,
                        returned,
                        ..
                    },
                    Phase::Waiting { .. },
                ) => match facts.task {
                    TaskFact::ReviewAccepted => self.follow(run, used, at, EdgeKey::Next, next),
                    TaskFact::ReviewReturned => match returned {
                        Some(edge) => self.follow(run, used, at, EdgeKey::Returned, edge),
                        None => run.phase = Phase::Ended(EndWhy::Returned),
                    },
                    _ => return Action::Wait { until_ms: None },
                },
                (
                    Kind::Ask {
                        on: AskFor::GoOn, ..
                    },
                    _,
                ) => return self.pause(run, Pause::Inconsistent),
                (Kind::Check(_), Phase::At) => {
                    // The same hour as `FlowUse::checks_this_hour`.
                    used.checks.retain(|&t| in_last_hour(now_ms, t));
                    if used.checks.len() >= self.budget.checks_per_hour as usize {
                        return self.pause(run, Pause::ChecksSpent);
                    }
                    return Action::Check {
                        step_id: step.id.clone(),
                    };
                }
                (Kind::Check(_), Phase::CheckSent { .. }) => {
                    return Action::Wait { until_ms: None }
                }
                // A branch is passed through with the check's result ([`Self::check_result`]); a run that stands at one lost it.
                (Kind::Branch { .. }, _) => return self.pause(run, Pause::CheckLost),
                (Kind::Move { column, .. }, Phase::At) => return Action::Move { column: *column },
                (Kind::Message { to, text, .. }, Phase::At) => {
                    return Action::Message {
                        to: to.clone(),
                        text: text.clone(),
                    }
                }
                _ => return self.pause(run, Pause::Inconsistent),
            }
        }
        self.pause(run, Pause::Inconsistent)
    }

    /// The writer did `done` for the action [`Self::advance`] asked; committed with the run.
    pub fn complete(&self, run: &mut RunState, done: Done, used: &mut FlowUse, now_ms: u64) {
        let at = run.step;
        let next = |kind: &Kind| match kind {
            Kind::Move { next, .. } | Kind::Message { next, .. } => Some(next.clone()),
            _ => None,
        };
        match done {
            Done::Given { claim_revision, to } => {
                run.phase = Phase::Given { claim_revision };
                run.carried = None;
                run.sent_back = false;
                run.given_to = to;
            }
            Done::CheckSent { run_id } => {
                run.phase = Phase::CheckSent {
                    run_id,
                    at_ms: now_ms,
                };
                used.checks.push(now_ms);
            }
            Done::Moved | Done::Messaged => {
                match self.flow.steps.get(at).and_then(|s| next(&s.kind)) {
                    Some(edge) => self.follow(run, used, at, EdgeKey::Next, &edge),
                    None => run.paused = Some(Pause::Inconsistent),
                }
            }
            Done::Blocked => run.phase = Phase::Ended(EndWhy::Blocked),
        }
    }

    /// A check's result. Taken only for the request the run is waiting on, once: `false` for any other (a forged, late or repeated one).
    /// The run goes on through the check's branch, on `outcome`; `tail` is kept for an edge that asks for it.
    pub fn check_result(
        &self,
        run: &mut RunState,
        run_id: [u8; 16],
        outcome: bool,
        tail: Option<String>,
        used: &mut FlowUse,
    ) -> bool {
        let waiting = matches!(run.phase, Phase::CheckSent { run_id: sent, .. } if sent == run_id);
        if !waiting || run.paused.is_some() {
            return false;
        }
        let Some(Kind::Check(check)) = self.flow.steps.get(run.step).map(|s| &s.kind) else {
            return false;
        };
        let branch = check.next.to;
        let Some(Kind::Branch { if_true, if_false }) = self.flow.steps.get(branch).map(|s| &s.kind)
        else {
            run.paused = Some(Pause::Inconsistent);
            return true;
        };
        run.tail = tail;
        // The check's own edge to its branch goes through the same `follow` as every other edge, so a back edge's loop budget
        // (`max`, `exhausted`) applies to it too and its note travels on. When the budget is used up the run blocks here, before
        // the branch, and the branch's own way is not taken.
        let at = run.step;
        let sent_back = run.sent_back;
        self.follow(run, used, at, EdgeKey::Next, &check.next);
        // The check's edge must have arrived at the branch: when that edge is a back edge past its budget, its `exhausted` edge
        // goes on to another step instead, and that step is the run's next (the branch is no longer where the run stands).
        if !matches!(run.phase, Phase::At) || run.step != branch {
            return true;
        }
        // The branch's own edge takes it from here; a note on it takes precedence over the check edge's.
        let (key, edge) = if outcome {
            (EdgeKey::IfTrue, if_true)
        } else {
            (EdgeKey::IfFalse, if_false)
        };
        self.follow(run, used, branch, key, edge);
        // t-15587: a branch may stand before its check in the file. Whether the task goes back is told by where the two edges led
        // together, seen from the later of the two, not by the way over the branch: a passed check goes on to the review.
        if matches!(run.phase, Phase::At) {
            run.sent_back = sent_back || run.step <= at.max(branch);
        }
        true
    }

    /// The writer restarted while the run's check was out: its result is lost and the check is not sent again by itself.
    pub fn lost(&self, run: &mut RunState) {
        run.lose_check();
    }

    /// The machine that was to run the run's check refused it (t-6269): the run pauses refused at the check's step, and the owner's
    /// resume sends the check again (before, it went on waiting for a result nobody would send).
    pub fn refused(&self, run: &mut RunState) {
        run.refuse_check();
    }

    /// Pause the run (the owner's Stop, or a refusal the writer met): its step and phase stay, so nothing committed is done again.
    pub fn pause(&self, run: &mut RunState, why: Pause) -> Action {
        run.paused = Some(why);
        Action::Paused(why)
    }

    /// The owner enabled the same flow again: a paused run goes on where it stood, with a new budget of steps.
    pub fn resume(&self, run: &mut RunState) {
        run.resume();
    }

    /// Take `edge` from step `from`: a loop counts, past its `max` the edge's `exhausted` way (by default: Blocked and the leader told);
    /// an edge to a `take` ends the run.
    fn follow(
        &self,
        run: &mut RunState,
        used: &mut FlowUse,
        from: usize,
        key: EdgeKey,
        edge: &Edge,
    ) {
        if self.is_take(edge.to) {
            used.next_take = edge.to;
            run.phase = Phase::Ended(EndWhy::Next);
            return;
        }
        if edge.to <= from {
            let taken = run.loops.entry((from, key)).or_insert(0);
            if *taken >= loop_max(edge) {
                match &edge.exhausted {
                    // Never a back edge itself (the parser's rule), so this goes no further than one step.
                    Some(other) => self.follow(run, used, from, EdgeKey::Exhausted, other),
                    None => run.phase = Phase::Blocking,
                }
                return;
            }
            *taken += 1;
            run.loop_count = run.loop_count.saturating_add(1);
            run.sent_back = true;
        }
        if edge.note.is_some() || edge.tail {
            let tail = if edge.tail { run.tail.clone() } else { None };
            run.last_note = edge.note.clone();
            run.carried = Some(Note {
                text: edge.note.clone(),
                tail,
            });
        }
        run.step = edge.to;
        run.phase = Phase::At;
        run.steps_used = run.steps_used.saturating_add(1);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::flow::parse;

    const TEMPLATE: &str = r#"format = 1
name = "lead-dev-review"
slots = ["developer", "reviewer"]

[[steps]]
id = "take"
kind = "take"
column = "todo"
next = "give-developer"

[[steps]]
id = "give-developer"
kind = "give"
slot = "developer"
next = "wait-developer"

[[steps]]
id = "wait-developer"
kind = "wait"
for = "reported"
next = "tests"

[[steps]]
id = "tests"
kind = "check"
argv = ["cargo", "test"]
timeout_s = 600
next = "tests-passed"

[[steps]]
id = "tests-passed"
kind = "branch"
if_true = "give-reviewer"
if_false = { to = "give-developer", note = "The tests failed. Their output is below.", tail = true, max = 3 }

[[steps]]
id = "give-reviewer"
kind = "give"
slot = "reviewer"
next = "wait-reviewer"

[[steps]]
id = "wait-reviewer"
kind = "wait"
for = "reported"
next = "review"

[[steps]]
id = "review"
kind = "ask"
for = "review"
next = "tell-leader"

[[steps]]
id = "tell-leader"
kind = "message"
to = "leader"
text = "A task passed its review."
next = "take"
"#;

    const NOW: u64 = 1_000_000;
    const ID: [u8; 16] = [7; 16];

    fn template() -> Flow {
        parse(TEMPLATE.as_bytes()).unwrap()
    }

    fn runner(flow: &Flow) -> Runner<'_> {
        Runner {
            flow,
            budget: Budget::resolve(0, 0, 0).unwrap(),
            expires_at_ms: NOW + 24 * HOUR_MS,
            sends_reported_back: true,
        }
    }

    fn step_id(flow: &Flow, run: &RunState) -> String {
        flow.steps[run.step].id.clone()
    }

    fn task(f: TaskFact) -> Facts {
        Facts::task(f)
    }

    fn give(slot: &str, target: GiveTarget, note: Option<Note>) -> Action {
        Action::Give {
            slot: slot.into(),
            target,
            note,
        }
    }

    /// A run of the template up to its check, sent: the task given to the developer and reported.
    fn at_the_check(r: &Runner<'_>, used: &mut FlowUse) -> RunState {
        let mut run = r.start(used);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Open), used, NOW),
            give("developer", GiveTarget::Task { reopen: false }, None)
        );
        r.complete(
            &mut run,
            Done::Given {
                claim_revision: 1,
                to: Holder::Task,
            },
            used,
            NOW,
        );
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Held), used, NOW),
            Action::Wait { until_ms: None }
        );
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), used, NOW),
            Action::Check {
                step_id: "tests".into()
            }
        );
        r.complete(&mut run, Done::CheckSent { run_id: ID }, used, NOW);
        run
    }

    #[test]
    fn the_template_runs_from_take_to_the_leaders_notice_and_takes_the_next_task() {
        let flow = template();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        assert_eq!(
            r.idle(&used, NOW),
            Idle::Take {
                column: TakeColumn::Todo,
                label: None
            }
        );
        let mut run = at_the_check(&r, &mut used);
        assert_eq!(used.tasks_taken, 1);
        assert_eq!(used.checks, vec![NOW]);
        assert!(r.check_result(&mut run, ID, true, Some("ok".into()), &mut used));
        // The developer's report is in front of the flow, not the person: a forward give makes a review task.
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            give("reviewer", GiveTarget::Review, None)
        );
        r.complete(
            &mut run,
            Done::Given {
                claim_revision: 1,
                to: Holder::Review,
            },
            &mut used,
            NOW,
        );
        let reviewing = |review| Facts {
            task: TaskFact::Reported,
            review: Some(review),
        };
        assert_eq!(
            r.advance(&mut run, reviewing(TaskFact::Held), &mut used, NOW),
            Action::Wait { until_ms: None }
        );
        // The reviewer reported: the run waits for the person's decision on the task, and never makes it.
        assert_eq!(
            r.advance(&mut run, reviewing(TaskFact::Reported), &mut used, NOW),
            Action::Wait { until_ms: None }
        );
        assert_eq!(step_id(&flow, &run), "review");
        assert_eq!(
            r.advance(&mut run, task(TaskFact::ReviewAccepted), &mut used, NOW),
            Action::Message {
                to: MessageTo::Leader,
                text: "A task passed its review.".into()
            }
        );
        r.complete(&mut run, Done::Messaged, &mut used, NOW);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::ReviewAccepted), &mut used, NOW),
            Action::End(EndWhy::Next)
        );
        assert_eq!(used.next_take, 0);
        assert_eq!(run.loop_count, 0);
    }

    #[test]
    fn a_check_result_cannot_wrap_restored_counters_and_reopen_the_step_budget() {
        let flow = template();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = at_the_check(&r, &mut used);
        // Model out-of-range stored counts while a check is outstanding.
        run.steps_used = u32::MAX;
        run.loop_count = u32::MAX;
        assert!(r.check_result(&mut run, ID, false, None, &mut used));
        assert_eq!(run.loop_count, u32::MAX);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            Action::Paused(Pause::StepsSpent)
        );
    }

    #[test]
    fn a_failed_check_sends_the_task_back_with_the_note_and_its_tail() {
        let flow = template();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = at_the_check(&r, &mut used);
        assert!(r.check_result(&mut run, ID, false, Some("3 failed".into()), &mut used));
        let note = Note {
            text: Some("The tests failed. Their output is below.".into()),
            tail: Some("3 failed".into()),
        };
        // The task was reported: the flow puts it back to open before giving it again, which it may since nobody asked the person.
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            give("developer", GiveTarget::Task { reopen: true }, Some(note))
        );
        assert_eq!(run.loop_count, 1);
        assert_eq!(
            run.last_note.as_deref(),
            Some("The tests failed. Their output is below.")
        );
        r.complete(
            &mut run,
            Done::Given {
                claim_revision: 2,
                to: Holder::Task,
            },
            &mut used,
            NOW,
        );
        assert_eq!(run.carried, None);
        assert!(!run.sent_back);
    }

    /// t-15587: wherever the branch stands, passed goes on to the review and failed goes back: above its check, and below it with the
    /// step for a failed task between the two.
    #[test]
    fn a_check_sends_only_a_failed_task_back_wherever_its_branch_stands() {
        let step = |id: &str, rest: &str| format!("[[steps]]\nid = \"{id}\"\n{rest}\n");
        let decide = |failed: &str| {
            step(
                "decide",
                &format!("kind = \"branch\"\nif_true = \"rev\"\nif_false = \"{failed}\""),
            )
        };
        let give = |id: &str, next: &str| {
            step(
                id,
                &format!("kind = \"give\"\nslot = \"{id}\"\nnext = \"{next}\""),
            )
        };
        let head = "format = 1\nname = \"f\"\nslots = [\"dev\", \"fix\", \"rev\"]\n".to_string()
            + &step("take", "kind = \"take\"\nnext = \"dev\"");
        let work = give("dev", "wait")
            + &step(
                "wait",
                "kind = \"wait\"\nfor = \"reported\"\nnext = \"check\"",
            )
            + &step(
                "check",
                "kind = \"check\"\nargv = [\"true\"]\nnext = \"decide\"",
            );
        let end = give("rev", "done")
            + &step("done", "kind = \"ask\"\nfor = \"review\"\nnext = \"take\"");
        let above = format!("{head}{}{work}{end}", decide("dev"));
        let below = format!("{head}{work}{}{}{end}", give("fix", "wait"), decide("fix"));
        for (text, back) in [(above, "dev"), (below, "fix")] {
            let flow = parse(text.as_bytes()).unwrap();
            let r = runner(&flow);
            for (passed, slot, target) in [
                (true, "rev", GiveTarget::Review),
                (false, back, GiveTarget::Task { reopen: true }),
            ] {
                let mut used = FlowUse::default();
                let mut run = r.start(&mut used);
                r.advance(&mut run, task(TaskFact::Open), &mut used, NOW);
                let given = Done::Given {
                    claim_revision: 1,
                    to: Holder::Task,
                };
                r.complete(&mut run, given, &mut used, NOW);
                r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW);
                r.complete(&mut run, Done::CheckSent { run_id: ID }, &mut used, NOW);
                assert!(r.check_result(&mut run, ID, passed, None, &mut used));
                assert_eq!(
                    r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
                    self::give(slot, target, None),
                    "{back}, passed: {passed}"
                );
            }
        }
    }

    #[test]
    fn without_the_maintainers_word_a_reported_task_sent_back_pauses_instead_of_reopening() {
        let flow = template();
        let r = Runner {
            sends_reported_back: false,
            ..runner(&flow)
        };
        let mut used = FlowUse::default();
        let mut run = at_the_check(&r, &mut used);
        assert!(r.check_result(&mut run, ID, false, None, &mut used));
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            Action::Paused(Pause::Refused)
        );
        assert_eq!(step_id(&flow, &run), "give-developer");
        // A task the person returned is open again: the flow gives it as any open task.
        r.resume(&mut run);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::ReviewReturned), &mut used, NOW),
            give(
                "developer",
                GiveTarget::Task { reopen: false },
                run.carried.clone()
            )
        );
    }

    #[test]
    fn a_used_up_loop_moves_the_card_to_blocked_and_ends_the_run() {
        let flow = template();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = at_the_check(&r, &mut used);
        for round in 0..4u8 {
            assert!(r.check_result(&mut run, ID, false, None, &mut used));
            if round == 3 {
                break;
            }
            assert!(matches!(
                r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
                Action::Give { .. }
            ));
            r.complete(
                &mut run,
                Done::Given {
                    claim_revision: 2 + u64::from(round),
                    to: Holder::Task,
                },
                &mut used,
                NOW,
            );
            assert_eq!(
                r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
                Action::Check {
                    step_id: "tests".into()
                }
            );
            r.complete(&mut run, Done::CheckSent { run_id: ID }, &mut used, NOW);
        }
        assert_eq!(run.loop_count, 3);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            Action::BlockAndTell
        );
        r.complete(&mut run, Done::Blocked, &mut used, NOW);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            Action::End(EndWhy::Blocked)
        );
    }

    /// A small flow: take, give, a wait with the given keys, a message, and a move to Blocked (`stop`) that the wait's edges may name.
    fn waiting_flow(wait: &str) -> Flow {
        let toml = format!(
            r#"format = 1
name = "w"
slots = ["dev"]

[[steps]]
id = "take"
kind = "take"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "dev"
next = "wait"

[[steps]]
id = "wait"
kind = "wait"
{wait}

[[steps]]
id = "tell"
kind = "message"
to = "leader"
text = "done"
next = "stop"

[[steps]]
id = "stop"
kind = "move"
column = "blocked"
next = "take"
"#
        );
        parse(toml.as_bytes()).unwrap()
    }

    fn given(r: &Runner<'_>, used: &mut FlowUse) -> RunState {
        let mut run = r.start(used);
        assert!(matches!(
            r.advance(&mut run, task(TaskFact::Open), used, NOW),
            Action::Give { .. }
        ));
        r.complete(
            &mut run,
            Done::Given {
                claim_revision: 1,
                to: Holder::Task,
            },
            used,
            NOW,
        );
        run
    }

    #[test]
    fn a_task_given_back_while_the_flow_waits_for_a_report_goes_to_blocked_or_along_its_edge() {
        let flow = waiting_flow("for = \"reported\"\nnext = \"tell\"\ngiven_back = \"stop\"");
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = given(&r, &mut used);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::GivenBack), &mut used, NOW),
            Action::Move {
                column: MoveColumn::Blocked
            }
        );

        let flow = waiting_flow("for = \"reported\"\nnext = \"tell\"");
        let r = runner(&flow);
        let mut run = given(&r, &mut used);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::GivenBack), &mut used, NOW),
            Action::BlockAndTell
        );
    }

    #[test]
    fn a_wait_with_seconds_takes_its_timeout_edge_by_the_writers_clock() {
        let flow =
            waiting_flow("for = \"reported\"\nseconds = 60\nnext = \"tell\"\ntimeout = \"stop\"");
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = given(&r, &mut used);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Held), &mut used, NOW),
            Action::Wait {
                until_ms: Some(NOW + 60_000)
            }
        );
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Held), &mut used, NOW + 59_999),
            Action::Wait {
                until_ms: Some(NOW + 60_000)
            }
        );
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Held), &mut used, NOW + 60_000),
            Action::Move {
                column: MoveColumn::Blocked
            }
        );
    }

    #[test]
    fn a_wait_deadline_cannot_wrap_and_trigger_an_early_timeout() {
        let flow =
            waiting_flow("for = \"reported\"\nseconds = 60\nnext = \"tell\"\ntimeout = \"stop\"");
        let r = Runner {
            expires_at_ms: u64::MAX,
            ..runner(&flow)
        };
        let mut used = FlowUse::default();
        let mut run = given(&r, &mut used);
        for now in [u64::MAX - 30_000, u64::MAX - 1] {
            assert_eq!(
                r.advance(&mut run, task(TaskFact::Held), &mut used, now),
                Action::Wait {
                    until_ms: Some(u64::MAX)
                }
            );
        }
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Held), &mut used, u64::MAX),
            Action::Paused(Pause::Expired)
        );
    }

    #[test]
    fn what_an_agent_writes_never_moves_a_wait_only_the_board_fact_does() {
        let flow = waiting_flow("for = \"review_decided\"\nnext = \"tell\"");
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = given(&r, &mut used);
        // A report is not a decision: only a person's accept or return of the Review moves on.
        for fact in [TaskFact::Held, TaskFact::Reported, TaskFact::Open] {
            assert_eq!(
                r.advance(&mut run, task(fact), &mut used, NOW),
                Action::Wait { until_ms: None }
            );
        }
        assert!(matches!(
            r.advance(&mut run, task(TaskFact::ReviewReturned), &mut used, NOW),
            Action::Message { .. }
        ));
    }

    #[test]
    fn a_review_returned_by_the_person_ends_the_run_or_takes_the_returned_edge() {
        let flow = template();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = r.start(&mut used);
        run.step = flow.steps.iter().position(|s| s.id == "review").unwrap();
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            Action::Wait { until_ms: None }
        );
        assert_eq!(
            r.advance(&mut run, task(TaskFact::ReviewReturned), &mut used, NOW),
            Action::End(EndWhy::Returned)
        );
    }

    #[test]
    fn a_check_result_is_taken_once_and_only_for_the_request_sent() {
        let flow = template();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = at_the_check(&r, &mut used);
        assert!(!r.check_result(&mut run, [8; 16], true, None, &mut used));
        assert_eq!(step_id(&flow, &run), "tests");
        assert!(r.check_result(&mut run, ID, true, None, &mut used));
        assert!(!r.check_result(&mut run, ID, false, None, &mut used));
        assert_eq!(step_id(&flow, &run), "give-reviewer");
    }

    #[test]
    fn the_budget_pauses_the_flow_before_the_step_that_would_pass_it() {
        let flow = template();
        // Checks per hour: one, so the second check waits for the owner, and an hour later one may go again.
        let r = Runner {
            budget: Budget::resolve(1, 0, 1).unwrap(),
            ..runner(&flow)
        };
        let mut used = FlowUse::default();
        let mut run = at_the_check(&r, &mut used);
        assert!(r.check_result(&mut run, ID, false, None, &mut used));
        r.complete(
            &mut run,
            Done::Given {
                claim_revision: 2,
                to: Holder::Task,
            },
            &mut used,
            NOW,
        );
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            Action::Paused(Pause::ChecksSpent)
        );
        assert!(Pause::ChecksSpent.of_the_flow());
        r.resume(&mut run);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW + HOUR_MS),
            Action::Check {
                step_id: "tests".into()
            }
        );
        // Tasks: one, so the flow takes no second task.
        assert_eq!(r.idle(&used, NOW), Idle::Paused(Pause::TasksSpent));

        // Steps per task: two (the give and the wait), so the check, the third, pauses and stays where it is.
        let r = Runner {
            budget: Budget::resolve(0, 2, 0).unwrap(),
            ..runner(&flow)
        };
        let mut used = FlowUse::default();
        let mut run = r.start(&mut used);
        assert!(matches!(
            r.advance(&mut run, task(TaskFact::Open), &mut used, NOW),
            Action::Give { .. }
        ));
        r.complete(
            &mut run,
            Done::Given {
                claim_revision: 1,
                to: Holder::Task,
            },
            &mut used,
            NOW,
        );
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Held), &mut used, NOW),
            Action::Wait { until_ms: None }
        );
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            Action::Paused(Pause::StepsSpent)
        );
        assert_eq!(step_id(&flow, &run), "tests");
    }

    #[test]
    fn past_its_expiry_a_flow_takes_nothing_and_a_run_does_nothing() {
        let flow = template();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = r.start(&mut used);
        let late = r.expires_at_ms;
        assert_eq!(r.idle(&used, late), Idle::Paused(Pause::Expired));
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Open), &mut used, late),
            Action::Paused(Pause::Expired)
        );
    }

    #[test]
    fn a_restart_repeats_no_committed_give_and_no_check_that_was_sent() {
        let flow = template();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        // Paused right after a committed give (the owner's Stop): resuming goes on to the wait, it does not give again.
        let mut run = r.start(&mut used);
        assert!(matches!(
            r.advance(&mut run, task(TaskFact::Open), &mut used, NOW),
            Action::Give { .. }
        ));
        r.complete(
            &mut run,
            Done::Given {
                claim_revision: 1,
                to: Holder::Task,
            },
            &mut used,
            NOW,
        );
        r.pause(&mut run, Pause::Stopped);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Held), &mut used, NOW),
            Action::Paused(Pause::Stopped)
        );
        r.resume(&mut run);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Held), &mut used, NOW),
            Action::Wait { until_ms: None }
        );
        // A check out at the restart: its result is lost, the run pauses, and only the owner's resume sends the check again.
        let mut run = at_the_check(&r, &mut used);
        r.lost(&mut run);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            Action::Paused(Pause::CheckLost)
        );
        assert!(!r.check_result(&mut run, ID, true, None, &mut used));
        r.resume(&mut run);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            Action::Check {
                step_id: "tests".into()
            }
        );
        // A check its machine refused: the run pauses refused, takes no result, and the owner's resume sends the check again.
        let mut run = at_the_check(&r, &mut used);
        r.refused(&mut run);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            Action::Paused(Pause::Refused)
        );
        assert!(!r.check_result(&mut run, ID, true, None, &mut used));
        r.resume(&mut run);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            Action::Check {
                step_id: "tests".into()
            }
        );
        // t-6451 F2670: the owner's Stop, the expiry or a spent budget while a check is out ends it (ADR-0169 decision 7): its result is
        // not taken, and the resume sends the check again (before, the run waited for good on the ended check).
        for why in [Pause::Stopped, Pause::Expired, Pause::TasksSpent] {
            let mut run = at_the_check(&r, &mut used);
            let _ = r.pause(&mut run, why);
            assert!(!r.check_result(&mut run, ID, true, None, &mut used));
            r.resume(&mut run);
            assert_eq!(
                r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
                Action::Check {
                    step_id: "tests".into()
                },
                "{why:?}"
            );
        }
    }

    #[test]
    fn a_task_that_left_the_board_ends_its_run() {
        let flow = template();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = r.start(&mut used);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Gone), &mut used, NOW),
            Action::End(EndWhy::TaskGone)
        );
    }

    #[test]
    fn a_flow_runs_only_from_a_take_without_go_on_and_with_review_where_it_asks_for_one() {
        assert_eq!(runnable(&template(), true), Ok(()));
        assert_eq!(
            runnable(&template(), false),
            Err(Unrunnable::ReviewOff {
                step: "review".into()
            })
        );
        let go_on = TEMPLATE.replace(
            "kind = \"ask\"\nfor = \"review\"",
            "kind = \"ask\"\nfor = \"go_on\"\ntext = \"Go on?\"",
        );
        assert_eq!(
            runnable(&parse(go_on.as_bytes()).unwrap(), true),
            Err(Unrunnable::GoOn {
                step: "review".into()
            })
        );
        let first = r#"format = 1
name = "m"
slots = []

[[steps]]
id = "tell"
kind = "message"
to = "leader"
text = "hi"
next = "take"

[[steps]]
id = "take"
kind = "take"
next = "tell"
"#;
        assert_eq!(
            runnable(&parse(first.as_bytes()).unwrap(), true),
            Err(Unrunnable::FirstNotTake)
        );
        // t-6003 Q9: on a machine's own board a card is Doing only by a give.
        let doing = r#"format = 1
name = "doing"
slots = []

[[steps]]
id = "take"
kind = "take"
next = "start"

[[steps]]
id = "start"
kind = "move"
column = "doing"
next = "take"
"#;
        let doing = parse(doing.as_bytes()).unwrap();
        assert_eq!(runnable(&doing, true), Ok(()));
        assert_eq!(
            runnable_on_node_board(&doing, true),
            Err(Unrunnable::MoveDoing {
                step: "start".into()
            })
        );
        assert_eq!(runnable_on_node_board(&template(), true), Ok(()));
    }

    #[test]
    fn a_budget_takes_its_defaults_and_refuses_one_past_its_cap() {
        assert_eq!(
            Budget::resolve(0, 0, 0),
            Some(Budget {
                tasks: 10,
                steps_per_task: 50,
                checks_per_hour: 20
            })
        );
        assert_eq!(Budget::resolve(100, 500, 120).map(|b| b.tasks), Some(100));
        assert_eq!(Budget::resolve(101, 0, 0), None);
        assert_eq!(Budget::resolve(0, 501, 0), None);
        assert_eq!(Budget::resolve(0, 0, 121), None);
    }

    #[test]
    fn waiting_on_gone_review_task_ends_run_instead_of_wedging_f2763() {
        let flow = template();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = r.start(&mut used);
        let _ = r.advance(&mut run, Facts::task(TaskFact::Open), &mut used, NOW);
        r.complete(
            &mut run,
            Done::Given {
                claim_revision: 1,
                to: Holder::Task,
            },
            &mut used,
            NOW,
        );
        let _ = r.advance(&mut run, Facts::task(TaskFact::Reported), &mut used, NOW);
        r.complete(&mut run, Done::CheckSent { run_id: ID }, &mut used, NOW);
        assert!(r.check_result(&mut run, ID, true, None, &mut used));
        let a = r.advance(&mut run, Facts::task(TaskFact::Reported), &mut used, NOW);
        assert!(matches!(
            a,
            Action::Give {
                target: GiveTarget::Review,
                ..
            }
        ));
        r.complete(
            &mut run,
            Done::Given {
                claim_revision: 1,
                to: Holder::Review,
            },
            &mut used,
            NOW,
        );
        let w = r.advance(
            &mut run,
            Facts {
                task: TaskFact::Reported,
                review: Some(TaskFact::Held),
            },
            &mut used,
            NOW,
        );
        assert_eq!(w, Action::Wait { until_ms: None });

        let ended = r.advance(
            &mut run,
            Facts {
                task: TaskFact::Reported,
                review: Some(TaskFact::Gone),
            },
            &mut used,
            NOW + 100,
        );
        assert_eq!(ended, Action::End(EndWhy::TaskGone));
        assert_eq!(run.phase, Phase::Ended(EndWhy::TaskGone));
    }

    #[test]
    fn a_step_pointing_to_itself_uses_one_loop_per_return() {
        let flow = parse(
            br#"format = 1
name = "self-loop"
[[steps]]
id = "take"
kind = "take"
next = "say"
[[steps]]
id = "say"
kind = "message"
to = "person"
text = "ok"
next = { to = "say", max = 2 }
"#,
        )
        .unwrap();
        let r = runner(&flow);
        let mut u = FlowUse::default();
        let mut run = r.start(&mut u);
        // The first visit is free, followed by two returns to the same step.
        for _ in 0..3 {
            assert!(matches!(
                r.advance(&mut run, task(TaskFact::Open), &mut u, NOW),
                Action::Message { .. }
            ));
            r.complete(&mut run, Done::Messaged, &mut u, NOW);
        }
        assert_eq!(run.loop_count, 2);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Open), &mut u, NOW),
            Action::BlockAndTell
        );
    }

    #[test]
    fn review_claim_keeps_the_original_task_revision() {
        let f = template();
        let r = runner(&f);
        let mut u = FlowUse::default();
        let mut run = r.start(&mut u);
        run.phase = Phase::Given { claim_revision: 1 };
        run.given_to = Holder::Task;
        run.record_claim_revision(7);
        assert_eq!(run.task_claim_revision, Some(7));
        run.given_to = Holder::Review;
        run.record_claim_revision(8);
        assert_eq!(run.task_claim_revision, Some(7));
        assert_eq!(run.phase, Phase::Given { claim_revision: 8 });
    }

    #[test]
    fn a_check_still_counts_against_the_budget_when_the_clock_moves_back() {
        let flow = template();
        let r = Runner {
            budget: Budget::resolve(1, 0, 1).unwrap(),
            ..runner(&flow)
        };
        let mut used = FlowUse::default();
        let mut run = at_the_check(&r, &mut used);
        assert!(r.check_result(&mut run, ID, false, None, &mut used));
        r.complete(
            &mut run,
            Done::Given {
                claim_revision: 2,
                to: Holder::Task,
            },
            &mut used,
            NOW,
        );
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW - 1),
            Action::Paused(Pause::ChecksSpent)
        );
    }

    #[test]
    fn hourly_usage_counts_future_checks_but_not_one_exactly_an_hour_old() {
        // Use an independent clock so a change to the window moves the boundary under test.
        let now = 3_600_011;
        for (at, count) in [(10, 0), (11, 0), (12, 1), (now, 1), (now + 1, 1)] {
            let used = FlowUse {
                checks: vec![at],
                ..FlowUse::default()
            };
            assert_eq!(used.checks_this_hour(now), count, "at {at}");
        }
    }

    #[test]
    fn a_lower_step_budget_does_not_interrupt_a_check_already_sent() {
        let flow = template();
        let mut used = FlowUse::default();
        let mut run = at_the_check(&runner(&flow), &mut used);
        let reduced = Runner {
            budget: Budget::resolve(1, 1, 1).unwrap(),
            ..runner(&flow)
        };
        assert!(run.steps_used > reduced.budget.steps_per_task);
        assert_eq!(
            reduced.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            Action::Wait { until_ms: None }
        );
        assert!(reduced.check_result(&mut run, ID, true, None, &mut used));
        assert_eq!(
            reduced.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            Action::Paused(Pause::StepsSpent)
        );
    }

    #[test]
    fn the_runner_keeps_exactly_the_checks_counted_against_the_hourly_budget() {
        let flow = template();
        let r = Runner {
            budget: Budget::resolve(1, 0, 3).unwrap(),
            ..runner(&flow)
        };
        let mut used = FlowUse::default();
        let mut run = at_the_check(&r, &mut used);
        assert!(r.check_result(&mut run, ID, false, None, &mut used));
        r.complete(
            &mut run,
            Done::Given {
                claim_revision: 2,
                to: Holder::Task,
            },
            &mut used,
            NOW,
        );
        let now = NOW + HOUR_MS;
        used.checks = vec![NOW - 1, NOW, NOW + 1, now, u64::MAX];
        assert_eq!(used.checks_this_hour(now), 3);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, now),
            Action::Paused(Pause::ChecksSpent)
        );
        assert_eq!(used.checks, [NOW + 1, now, u64::MAX]);
    }

    #[test]
    fn a_note_on_a_checks_next_edge_reaches_the_next_give() {
        let src = r#"format = 1
name = "check-note"
slots = ["dev"]

[[steps]]
id = "take"
kind = "take"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "dev"
next = "check"

[[steps]]
id = "check"
kind = "check"
argv = ["true"]
next = { to = "branch", note = "CHECKNOTE" }

[[steps]]
id = "branch"
kind = "branch"
if_true = "give2"
if_false = "give2"

[[steps]]
id = "give2"
kind = "give"
slot = "dev"
next = "take"
"#;
        let flow = parse(src.as_bytes()).unwrap();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = r.start(&mut used);
        assert!(matches!(
            r.advance(&mut run, task(TaskFact::Open), &mut used, NOW),
            Action::Give { .. }
        ));
        r.complete(
            &mut run,
            Done::Given {
                claim_revision: 1,
                to: Holder::Task,
            },
            &mut used,
            NOW,
        );
        assert!(matches!(
            r.advance(&mut run, task(TaskFact::Open), &mut used, NOW),
            Action::Check { .. }
        ));
        r.complete(&mut run, Done::CheckSent { run_id: ID }, &mut used, NOW);
        assert!(r.check_result(&mut run, ID, true, None, &mut used));
        match r.advance(&mut run, task(TaskFact::Open), &mut used, NOW) {
            Action::Give { note, .. } => {
                assert_eq!(note.and_then(|n| n.text).as_deref(), Some("CHECKNOTE"))
            }
            other => panic!("expected Give, got {other:?}"),
        }
    }

    #[test]
    fn a_check_back_to_an_earlier_branch_respects_its_loop_budget() {
        let src = r#"format = 1
name = "check-back"
slots = ["dev"]

[[steps]]
id = "take"
kind = "take"
next = "check"

[[steps]]
id = "br"
kind = "branch"
if_true = "check"
if_false = "fin"

[[steps]]
id = "check"
kind = "check"
argv = ["true"]
next = { to = "br", max = 1 }

[[steps]]
id = "fin"
kind = "message"
to = "person"
text = "done"
next = "take"
"#;
        let flow = parse(src.as_bytes()).unwrap();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = r.start(&mut used);
        // First pass: the check's back edge to the earlier branch is taken once, and the branch passes the run on.
        assert!(matches!(
            r.advance(&mut run, task(TaskFact::Open), &mut used, NOW),
            Action::Check { .. }
        ));
        r.complete(&mut run, Done::CheckSent { run_id: ID }, &mut used, NOW);
        assert!(r.check_result(&mut run, ID, true, None, &mut used));
        assert!(matches!(run.phase, Phase::At));
        // Second pass: the edge's `max` of one is used up, so the run blocks before the branch (Blocked, the leader told).
        assert!(matches!(
            r.advance(&mut run, task(TaskFact::Open), &mut used, NOW),
            Action::Check { .. }
        ));
        r.complete(&mut run, Done::CheckSent { run_id: ID }, &mut used, NOW);
        assert!(r.check_result(&mut run, ID, true, None, &mut used));
        assert!(
            matches!(run.phase, Phase::Blocking),
            "the back edge's max must end in Blocked"
        );
    }

    /// A check's `next` edge to an earlier branch that has used its `max`: its `exhausted` edge goes on to a
    /// later step, and that step is the run's next. The branch's outcome edge is not applied on the exhausted step.
    #[test]
    fn a_check_back_edge_past_its_max_takes_its_exhausted_step_not_the_branch() {
        let src = r#"format = 1
name = "loop-exhausted-check"
slots = ["developer"]

[[steps]]
id = "take"
kind = "take"
column = "todo"
next = "check"

[[steps]]
id = "br"
kind = "branch"
if_true = "check"
if_false = "fin"

[[steps]]
id = "check"
kind = "check"
argv = ["true"]
next = { to = "br", max = 1, exhausted = "fin" }

[[steps]]
id = "fin"
kind = "message"
to = "leader"
text = "done"
next = "take"
"#;
        let flow = parse(src.as_bytes()).unwrap();
        let r = runner(&flow);
        for outcome in [false, true] {
            let mut used = FlowUse::default();
            let mut run = r.start(&mut used);
            assert!(matches!(
                r.advance(&mut run, task(TaskFact::Open), &mut used, NOW),
                Action::Check { .. }
            ));
            r.complete(&mut run, Done::CheckSent { run_id: ID }, &mut used, NOW);
            assert!(r.check_result(&mut run, ID, outcome, None, &mut used));
            // A false outcome reaches `fin` through the branch; a true one goes round the loop once.
            if outcome {
                assert_eq!(step_id(&flow, &run), "check");
                r.complete(&mut run, Done::CheckSent { run_id: ID }, &mut used, NOW);
                assert!(r.check_result(&mut run, ID, true, None, &mut used));
            }
            assert_eq!(step_id(&flow, &run), "fin", "{outcome}");
            assert_eq!(
                r.advance(&mut run, task(TaskFact::Open), &mut used, NOW),
                Action::Message {
                    to: MessageTo::Leader,
                    text: "done".into()
                },
                "{outcome}"
            );
        }
    }
}
