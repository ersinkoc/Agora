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
/// t-15712: how long after its own time limit a check with no answer is counted lost. Longer than a writer's own wait for one.
pub const CHECK_OVERDUE_MS: u64 = 5 * 60 * 1000;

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
    /// An `ask` for `review`, or a `wait` for `review_decided`, on a board without Review: nobody could decide it.
    ReviewOff { step: String },
    /// A `move` to `doing` on a machine's own board: a card is Doing there only by a give (t-6003 Q2).
    MoveDoing { step: String },
    /// A `give` drawn after the person's Accept: the work is done then, and no board gives a done card (t-17137).
    GiveAccepted { step: String },
    /// A `move` drawn right behind a `give`: it takes the card from the agent in the breath it was given in (t-17325).
    MoveGiven { step: String },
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
            }
            | Kind::Wait {
                on: WaitFor::ReviewDecided,
                ..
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

/// t-17137: the first `give` a run reaches after the person accepted the work, before its next `take`. Not told of the `next` of a `wait`
/// for `review_decided`, which a returned card takes too. Asked at enable only: a flow in force stands as it did.
pub fn give_after_accept(flow: &Flow) -> Option<usize> {
    // Also where the `next` goes once a loop drawn there is used up.
    let starts = flow.steps.iter().flat_map(|s| {
        let next = match &s.kind {
            Kind::Ask {
                on: AskFor::Review,
                next,
                ..
            } => Some(next),
            _ => None,
        };
        next.into_iter()
            .flat_map(|e| [Some(e.to), e.exhausted.as_ref().map(|e| e.to)])
            .flatten()
    });
    let seen = reach(flow, starts, |_, kind, _, _| {
        !matches!(kind, Kind::Take { .. } | Kind::Ask { .. })
    });
    flow.steps
        .iter()
        .zip(seen)
        .position(|(s, seen)| seen && matches!(s.kind, Kind::Give { .. }))
}

/// t-17325: the first `move` a run reaches after a `give` with nothing waited for in between. It takes the card from the agent that was just
/// given it, and what the card says then is the flow's own doing: a `wait` or an `ask` behind it read that as somebody's word, and a `take`
/// took the same card again and again. Asked at enable only: a flow in force stands as it did.
pub fn move_after_give(flow: &Flow) -> Option<usize> {
    let gives = |kind: &Kind| matches!(kind, Kind::Give { .. });
    let starts = flow.steps.iter().filter(|s| gives(&s.kind));
    let starts = starts.flat_map(|s| s.kind.edges().into_iter().map(|(_, edge)| edge.to));
    let seen = reach(flow, starts, |_, kind, _, _| {
        matches!(kind, Kind::Message { .. })
    });
    flow.steps
        .iter()
        .zip(seen)
        .position(|(s, seen)| seen && matches!(s.kind, Kind::Move { .. }))
}

/// What a board refuses to enable: [`runnable`], and a card is Doing only by a give, on a machine's own board (t-6003 Q9) and on the hub's.
pub fn runnable_on_node_board(flow: &Flow, review_on: bool) -> Result<(), Unrunnable> {
    runnable(flow, review_on)?;
    if let Some(at) = give_after_accept(flow) {
        return Err(Unrunnable::GiveAccepted {
            step: flow.steps[at].id.clone(),
        });
    }
    if let Some(at) = move_after_give(flow) {
        return Err(Unrunnable::MoveGiven {
            step: flow.steps[at].id.clone(),
        });
    }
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
    /// The leader was told and the card moved to Blocked, unless its work was reported (a given-back task or a used-up loop, by default).
    Blocked,
    /// The task left the run: deleted, archived, finished by a person, or held by an agent the flow did not give it to.
    TaskGone,
    /// The owner stopped this task's run.
    Stopped,
}

/// t-15675: how many times in one run a review task whose agent left it goes to an agent of its slot again by itself.
pub const REVIEW_RETRIES: u8 = 3;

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
        /// When it was made (t-16565); 0 in a run an earlier release stored.
        at_ms: u64,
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
    /// A back edge that judged the work was taken since the last give (t-15675): a give to a reported task puts it back to open first.
    /// Read through [`Runner::sent_back_here`], since a release before t-15675 stored it for a reminder's loop too.
    pub sent_back: bool,
    /// Whose report the next `wait` reads.
    pub given_to: Holder,
    /// The board revision of this run's last claim of the original task, when its writer records it.
    pub task_claim_revision: Option<u64>,
    /// Amendment F: the number of the report the run went on from at the wait for its task; 0 for none, or not known.
    pub report: u64,
    /// Amendment F: the last answer about that report was a no: a check of the flow failed, or its reviewer gave the review back. Never without a
    /// number.
    pub refused: bool,
    /// t-17325: the number of the card's last report when the run gave it, or an agent took it, last; 0 for none, or not known. What the
    /// person said to that one or an older one is no word on the work out now.
    pub seen: u64,
}

/// t-15895: how long a review may be with its agent before the leader is told that nobody reported it.
pub const LATE_REVIEW_MS: u64 = 2 * 60 * 60 * 1000;
/// The mark that it was told, kept with the run's loops under a key no wait has an edge for, so that a restart does not tell it again and
/// an earlier release reads the run.
const LATE_REVIEW: EdgeKey = EdgeKey::Returned;

/// t-17210: the mark of an `ask` or a `wait` that read a decision, or a card given back, since the run's last give, kept as
/// [`LATE_REVIEW`] is, under a key neither has an edge for. Its count says which word that was ([`word_of`]).
const READ: EdgeKey = EdgeKey::IfTrue;

/// Which word the card says: an Accept, a Return, or given back or left. Far above any `max`, so that no count of a branch is taken for one.
fn word_of(task: TaskFact) -> u8 {
    match task {
        TaskFact::ReviewAccepted => 0x81,
        TaskFact::ReviewReturned => 0x82,
        _ => 0x83,
    }
}

/// Whether an entry of the run's loops is that mark.
fn is_read(key: EdgeKey, count: u8) -> bool {
    key == READ && count & 0x80 != 0
}

/// No word was read: the mark says only what [`TO_DO`] does. It stands at the flow's first step, a `take`, which draws no such way: the run
/// may stand at a `branch`, whose count of a way back it would be, here and in an earlier release.
const UNREAD: (usize, EdgeKey) = (0, READ);
const NO_WORD: u8 = 0x80;

/// Added to [`word_of`]: the person put the card in To do since.
const TO_DO: u8 = 4;

impl RunState {
    /// t-15895: whether the review the run waits for, still with its agent, is out for [`LATE_REVIEW_MS`] at `now_ms`, the `away_ms` that
    /// agent's machine could not be reached left out. `true` once for each time the run waits for a review.
    pub fn tell_late_review(&mut self, flow: &Flow, now_ms: u64, away_ms: u64) -> bool {
        let Phase::Waiting { since_ms } = self.phase else {
            return false;
        };
        let waits_for_report = matches!(
            flow.steps.get(self.step).map(|s| &s.kind),
            Some(Kind::Wait { on, .. }) if *on != WaitFor::ReviewDecided
        );
        let late = since_ms
            .saturating_add(LATE_REVIEW_MS)
            .saturating_add(away_ms);
        self.given_to == Holder::Review
            && waits_for_report
            && now_ms >= late
            && self.loops.insert((self.step, LATE_REVIEW), 1).is_none()
    }

    /// Identify the writer's committed claim, retaining the original task's assignment across later steps.
    pub fn record_claim_revision(&mut self, revision: u64) {
        if let Phase::Given { claim_revision, .. } = &mut self.phase {
            *claim_revision = revision;
            if self.given_to == Holder::Task {
                self.task_claim_revision = Some(revision);
            }
        }
    }

    /// t-15701: the prompt of the run's last give never reached its agent (the writer's machine ended first), and its card is open again:
    /// the run stands at that give again. `give` is the give's step in `flow`, `text` and `tail` say what its note carried. `false`,
    /// with nothing changed, when the run does not stand right behind that give, or the give's own edge does more than lead on to the
    /// next step: the card then counts as given back.
    pub fn undelivered(&mut self, flow: &Flow, give: usize, text: bool, tail: bool) -> bool {
        let Some(Kind::Give { next, .. }) = flow.steps.get(give).map(|s| &s.kind) else {
            return false;
        };
        if next.to <= give || next.note.is_some() || next.tail {
            return false;
        }
        match self.phase {
            Phase::Given { .. } if self.step == give => {}
            Phase::At | Phase::Waiting { .. } if self.step == next.to => {
                self.steps_used = self.steps_used.saturating_sub(1);
            }
            _ => return false,
        }
        self.step = give;
        self.phase = Phase::At;
        self.stand_before_task_give();
        if text || tail {
            self.carried = Some(Note {
                text: self.last_note.clone().filter(|_| text),
                tail: self.tail.clone().filter(|_| tail),
            });
        }
        true
    }

    /// F519188: the run stands right before a give of the task itself again, which `Runner::complete` took the sent-back mark of. The task
    /// was given only because nothing said the person had decided it: at a step reached only after the report, the work was sent back
    /// there. The mark goes back, so the card that is open again is given once more, not read as the person's return
    /// ([`Runner::sent_back_here`] still asks for the edge that sent it back). A review task's give leaves it as it is.
    fn stand_before_task_give(&mut self) {
        if self.given_to == Holder::Task {
            self.sent_back = true;
        }
    }

    /// t-17210: step `at` reads the decision, or that the card was given back. Where the run ends when that is the word it read last and
    /// nothing was given since: the flow told of it on the way that led back here, and one word of a person or an agent is read once.
    /// Accepted work is done; a card the person put in To do since is taken anew (a Return was said when it was read); any other goes to
    /// Blocked, since one that stood in To do would be taken again at once (the writer blocks none that the person has in the Backlog).
    /// `None` for another word, which is a new one: the person accepted what they had returned.
    fn read_before(&mut self, at: usize, task: TaskFact) -> Option<Phase> {
        let word = word_of(task);
        let unread = self.loops.remove(&UNREAD).map_or(0, |n| n & TO_DO);
        let last = self.loops.insert((at, READ), word | unread)?;
        (last & !TO_DO == word).then_some(match task {
            TaskFact::ReviewAccepted => Phase::Ended(EndWhy::Next),
            _ if last & TO_DO != 0 => Phase::Ended(EndWhy::TaskGone),
            _ => Phase::Blocking,
        })
    }

    /// t-17210: the person put the run's card in To do. Whether that changed the run.
    ///
    /// t-17325: kept also when the run read no word yet: what it reads next may be what they answered with it.
    pub fn put_in_to_do(&mut self) -> bool {
        let mut changed = false;
        if !self.loops.iter().any(|((_, key), n)| is_read(*key, *n)) {
            self.loops.insert(UNREAD, NO_WORD);
        }
        for ((_, key), word) in &mut self.loops {
            if is_read(*key, *word) && *word & TO_DO == 0 {
                *word |= TO_DO;
                changed = true;
            }
        }
        changed
    }

    /// t-17325: whether the person put the card in To do since an agent had it last ([`Self::put_in_to_do`]).
    pub fn told_to_do(&self) -> bool {
        self.loops
            .iter()
            .any(|((_, key), n)| is_read(*key, *n) && n & TO_DO != 0)
    }

    /// The check's output that belongs under [`Self::last_note`] on the card: the one the next give carries, and, once that give went out, the
    /// same one until the agent reports the work again (t-15780: the flow gives it back by itself, and the person still reads why).
    pub fn shown_tail(&self, flow: &Flow) -> Option<&str> {
        if let Some(note) = &self.carried {
            return note.tail.as_deref();
        }
        let waits = match flow.steps.get(self.step).map(|s| &s.kind) {
            Some(Kind::Give { .. }) => matches!(self.phase, Phase::Given { .. }),
            Some(Kind::Wait { on, .. }) => *on == WaitFor::Reported,
            _ => false,
        };
        if !waits || self.given_to != Holder::Task {
            return None;
        }
        let asked = flow.steps.iter().enumerate().any(|(from, step)| {
            let mut edges = step.kind.edges().into_iter();
            edges.any(|(key, edge)| {
                edge.tail
                    && edge.note == self.last_note
                    && (edge.to > from || self.took(from, &key))
            })
        });
        self.tail.as_deref().filter(|_| asked)
    }

    /// Whether the run took the back edge `key` ([`Kind::edges`]) of step `from`.
    fn took(&self, from: usize, key: &str) -> bool {
        let key = match key {
            "next" => EdgeKey::Next,
            "given_back" => EdgeKey::GivenBack,
            "timeout" => EdgeKey::Timeout,
            "if_true" => EdgeKey::IfTrue,
            "if_false" => EdgeKey::IfFalse,
            "returned" => EdgeKey::Returned,
            _ => return false,
        };
        self.loops.contains_key(&(from, key))
    }

    /// The run stands at a give made before, whose note [`Runner::complete`] took: the note goes back, so that the agent reads why it has
    /// the work again (t-16992). It is the last one an edge left, read from the flow: that edge leads to this give. Nothing is carried
    /// when work was also sent back here along an edge that says nothing, since the run does not keep which of them was the last.
    fn carry_again(&mut self, flow: &Flow) {
        if self.carried.is_some() {
            return;
        }
        // Not through a check: its branch leads on along an edge of its own.
        let here = |to: usize| {
            reach(flow, [to], |_, kind, _, _| {
                matches!(
                    kind,
                    Kind::Branch { .. } | Kind::Move { .. } | Kind::Message { .. }
                )
            })
            .get(self.step)
            .is_some_and(|seen| *seen)
        };
        let mut tail = None;
        for (from, step) in flow.steps.iter().enumerate() {
            for (key, edge) in step.kind.edges() {
                let back = edge.to <= from;
                if (back && !self.took(from, &key)) || !here(edge.to) {
                    continue;
                }
                let says = edge.note.is_some() || edge.tail;
                if says && edge.note == self.last_note {
                    tail = Some(tail.unwrap_or(false) || edge.tail);
                } else if back && !says && !matches!(step.kind, Kind::Check(_)) {
                    return;
                }
            }
        }
        if let Some(tail) = tail {
            let note = Note {
                text: self.last_note.clone(),
                tail: self.tail.clone().filter(|_| tail),
            };
            self.carried = (note.text.is_some() || note.tail.is_some()).then_some(note);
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

    /// t-15712: the machine did not begin the check now and may later (it is being paused, or runs another check of that agent): the run
    /// stands at the check's step again, not paused, and the check does not count against the hour.
    pub fn check_not_begun(&mut self, used: &mut FlowUse) {
        if let Phase::CheckSent { at_ms, .. } = self.phase {
            self.phase = Phase::At;
            // Counted at the time it was sent. A sleep moves `at_ms`: then the last one counted goes, which is its own while the flow has
            // one card, and one as good for the hour's number otherwise.
            match used.checks.iter().rposition(|&t| t == at_ms) {
                Some(i) => {
                    used.checks.remove(i);
                }
                None => {
                    used.checks.pop();
                }
            }
        }
    }

    /// t-15713: the machine ended the check that was out (the flow it ran for was confirmed with fresh pins): it is made again, and the
    /// first one stays counted.
    pub fn check_ended(&mut self) {
        if matches!(self.phase, Phase::CheckSent { .. }) {
            self.phase = Phase::At;
        }
    }

    /// t-15712: how often the review given at the step the run stands at was left without a word before.
    pub fn times_left(&self) -> u32 {
        let left = (self.step, EdgeKey::GivenBack);
        self.loops.get(&left).copied().map_or(0, u32::from)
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
            report: 0,
            refused: false,
            seen: 0,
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
    /// The person put it in Review themselves, and nobody decided it yet: no agent reported it (t-17137).
    SentToReview,
    /// Its holder gave it back (blocked) after the run's last give.
    GivenBack,
    /// A review task that is open again with no word: its agent's session ended, or the give never reached it.
    Left,
    /// A review task its person took from the reviewer, marked done or deleted: they look at the work themselves (t-17137).
    ReviewWithdrawn,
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
    /// Amendment F: the number of the report that waits for the person in the task's Review; 0 when none does.
    pub report: u64,
    /// t-17325: whether the board says that the person returned the work since the run's last give. `None` where no board can say it: with
    /// Review off, nobody decides a report.
    pub returned: Option<bool>,
}

impl Facts {
    pub fn task(task: TaskFact) -> Self {
        Self {
            task,
            review: None,
            report: 0,
            returned: None,
        }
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

/// What the person's decision on the work came before ([`Runner::advance_noting`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Early {
    /// The give or the check of this step: left undone.
    Undone(usize),
    /// The review that was out, with the decision: `ReviewAccepted` or `ReviewReturned`. The run waits for it no longer.
    Unreviewed(TaskFact),
    /// The review that was out: the person took it over (t-17137).
    Withdrawn,
}

/// A flow in force, read with what its statement says.
#[derive(Debug, Clone, Copy)]
pub struct Runner<'a> {
    pub flow: &'a Flow,
    pub budget: Budget,
    pub expires_at_ms: u64,
    /// t-6003 Q7(b), the maintainer's call: a back edge may put a reported task back to open before the person is asked.
    pub sends_reported_back: bool,
    /// Amendment F, on a board with Review: the pending report may be taken back once a check or the reviewer said no to it.
    pub takes_report_back: bool,
}

/// t-15681: the owner enabled `flow` again while the card `run` waits for lay open, given back by nobody: its give never reached an
/// agent, or was taken back. The run goes back to the one give that leads to this wait and gives it again. False when the run waits for
/// something else, or several gives lead here; then it goes on as it stood. Also where the run is to stand while it is paused because
/// the machine no longer allowed the give (t-16033).
pub fn give_again(flow: &Flow, run: &mut RunState) -> bool {
    let at = run.step;
    // Stopped between the give and the wait: the run still stands at its give.
    if matches!(run.phase, Phase::Given { .. }) && run.given_to == Holder::Task {
        run.phase = Phase::At;
        run.stand_before_task_give();
        run.carry_again(flow);
        return true;
    }
    if !matches!(run.phase, Phase::Waiting { .. })
        || run.given_to != Holder::Task
        || !matches!(flow.steps.get(at).map(|s| &s.kind), Some(Kind::Wait { .. }))
    {
        return false;
    }
    let gives = gives_to(flow, at);
    let [give] = gives[..] else {
        return false;
    };
    run.step = give;
    run.phase = Phase::At;
    run.stand_before_task_give();
    run.carry_again(flow);
    true
}

/// The flow took the person's return along the edge it draws for it: from there on the card is an open one.
fn take_return(facts: &mut Facts) {
    if facts.task == TaskFact::ReviewReturned {
        facts.task = TaskFact::Open;
    }
}

/// The steps reached from `starts` along the edges `through` lets by.
fn reach(
    flow: &Flow,
    starts: impl IntoIterator<Item = usize>,
    through: impl Fn(usize, &Kind, &str, &Edge) -> bool,
) -> Vec<bool> {
    let mut seen = vec![false; flow.steps.len()];
    let mut todo: Vec<usize> = starts.into_iter().collect();
    while let Some(at) = todo.pop() {
        match seen.get_mut(at) {
            Some(seen) if !*seen => *seen = true,
            _ => continue,
        }
        let kind = &flow.steps[at].kind;
        for (key, edge) in kind.edges() {
            if through(at, kind, &key, edge) {
                todo.push(edge.to);
            }
        }
    }
    seen
}

/// Whether step `from` leads to `to` with nothing waited for in between.
fn leads(flow: &Flow, from: usize, to: usize) -> bool {
    reach(flow, [from], |_, kind, _, _| {
        matches!(
            kind,
            Kind::Check(_) | Kind::Branch { .. } | Kind::Move { .. } | Kind::Message { .. }
        )
    })
    .get(to)
    .is_some_and(|seen| *seen)
}

/// The one give a silent reviewer can be replaced at, while retries remain.
/// Readers may show that step without consuming a try or moving the stored wait.
pub fn review_retry_step(flow: &Flow, run: &RunState) -> Option<usize> {
    let gives = gives_to(flow, run.step);
    let [give] = gives[..] else { return None };
    let tried = run
        .loops
        .get(&(give, EdgeKey::GivenBack))
        .copied()
        .unwrap_or(0);
    (tried < REVIEW_RETRIES).then_some(give)
}

/// The gives that lead to the wait `at`.
pub fn gives_to(flow: &Flow, at: usize) -> Vec<usize> {
    let mut gives = Vec::new();
    for (i, s) in flow.steps.iter().enumerate() {
        if matches!(&s.kind, Kind::Give { next, .. } if leads(flow, next.to, at)) {
            gives.push(i);
        }
    }
    gives
}

/// The first step from `at` on that waits for the person's decision on the work.
fn next_decision(flow: &Flow, at: usize) -> Option<usize> {
    // Along the edges, the nearest first: a step ahead may stand earlier in the text.
    let mut seen = vec![false; flow.steps.len()];
    let mut todo = std::collections::VecDeque::from([at]);
    while let Some(at) = todo.pop_front() {
        let Some(kind) = flow.steps.get(at).map(|s| &s.kind).filter(|_| !seen[at]) else {
            continue;
        };
        seen[at] = true;
        match kind {
            Kind::Ask {
                on: AskFor::Review, ..
            }
            | Kind::Wait {
                on: WaitFor::ReviewDecided,
                ..
            } => return Some(at),
            Kind::Take { .. } => {}
            kind => todo.extend(kind.edges().iter().map(|(_, edge)| edge.to)),
        }
    }
    None
}

/// t-17069: whether a run that stands at step `at` does something with the card once the person returns the work: the way the flow draws
/// from that decision gives or moves the card before its next `take`. Else the run ends there, and the card is nobody's.
pub fn goes_on_returned(flow: &Flow, at: usize) -> bool {
    let after = match next_decision(flow, at).and_then(|ask| flow.steps.get(ask)) {
        Some(step) => match &step.kind {
            Kind::Ask { returned, .. } => returned.as_ref().map(|edge| edge.to),
            Kind::Wait { next, .. } => Some(next.to),
            _ => None,
        },
        None => None,
    };
    acts_on_the_card(flow, after)
}

/// Whether a way that begins at step `from` gives or moves the card before the flow's next `take`.
fn acts_on_the_card(flow: &Flow, from: Option<usize>) -> bool {
    let seen = reach(flow, from, |_, kind, _, _| {
        !matches!(kind, Kind::Take { .. })
    });
    flow.steps
        .iter()
        .zip(seen)
        .any(|(s, seen)| seen && matches!(s.kind, Kind::Give { .. } | Kind::Move { .. }))
}

/// t-17069: the way the flow draws for a card given back while a run at step `at` waits, or is about to wait, for its report. `Err` where
/// the run stands at anything else.
fn given_back_way(flow: &Flow, mut at: usize) -> Result<Option<&Edge>, ()> {
    for _ in 0..flow.steps.len() {
        match flow.steps.get(at).map(|s| &s.kind) {
            Some(
                Kind::Give { next, .. } | Kind::Message { next, .. } | Kind::Move { next, .. },
            ) => at = next.to,
            Some(Kind::Wait {
                on: WaitFor::Reported,
                given_back,
                ..
            }) => return Ok(given_back.as_ref()),
            // Its `next` is the way drawn for a card given back.
            Some(Kind::Wait {
                on: WaitFor::GivenBack,
                next,
                ..
            }) => return Ok(Some(next)),
            _ => return Err(()),
        }
    }
    Err(())
}

/// Whether a run at step `at` waits for a report with a way drawn for a card given back that gives or moves the card to nobody, a `message` for
/// one: it is followed whole, also for a card the person takes back, and the card stays theirs (t-17069).
pub fn only_tells_of_a_give_back(flow: &Flow, at: usize) -> bool {
    matches!(given_back_way(flow, at), Ok(Some(_))) && !goes_on_taken_back(flow, at)
}

/// t-17708: whether `flow` draws a check on the way of a card given back, before it is given again: that check runs in the folder of the
/// agent that gave it back, or from which the person took it.
pub fn checks_what_is_given_back(flow: &Flow) -> bool {
    let ways = flow.steps.iter().filter_map(|s| match &s.kind {
        Kind::Wait {
            on: WaitFor::Reported,
            given_back,
            ..
        } => given_back.as_ref(),
        Kind::Wait {
            on: WaitFor::GivenBack,
            next,
            ..
        } => Some(next),
        _ => None,
    });
    reach(flow, ways.map(|way| way.to), |_, kind, _, _| {
        !matches!(kind, Kind::Give { .. } | Kind::Take { .. })
    })
    .iter()
    .zip(&flow.steps)
    .any(|(seen, step)| *seen && matches!(step.kind, Kind::Check(_)))
}

/// [`goes_on_returned`] for a card the person takes back from its agent, by the way drawn for a card given back.
pub fn goes_on_taken_back(flow: &Flow, at: usize) -> bool {
    let way = given_back_way(flow, at).ok().flatten();
    acts_on_the_card(flow, way.map(|edge| edge.to))
}

impl Runner<'_> {
    fn is_take(&self, at: usize) -> bool {
        matches!(
            self.flow.steps.get(at).map(|s| &s.kind),
            Some(Kind::Take { .. })
        )
    }

    /// What a give at the run's step gives, the board's facts being `facts`: `None` when the flow may not (a reported task sent back
    /// along a back edge, without [`Self::sends_reported_back`] or a no to the very report the run went on from).
    pub fn give_target(&self, run: &RunState, facts: Facts) -> Option<GiveTarget> {
        match facts.task {
            TaskFact::Reported if self.sent_back_here(run) => {
                let refused = run.refused && run.report != 0 && run.report == facts.report;
                (self.sends_reported_back || self.takes_report_back && refused)
                    .then_some(GiveTarget::Task { reopen: true })
            }
            TaskFact::Reported => Some(GiveTarget::Review),
            _ => Some(GiveTarget::Task { reopen: false }),
        }
    }

    /// The edge `key` of step `from`, when the step has one.
    fn edge(&self, from: usize, key: EdgeKey) -> Option<&Edge> {
        match (&self.flow.steps.get(from)?.kind, key) {
            (
                Kind::Take { next, .. }
                | Kind::Give { next, .. }
                | Kind::Wait { next, .. }
                | Kind::Move { next, .. }
                | Kind::Message { next, .. }
                | Kind::Ask { next, .. },
                EdgeKey::Next,
            ) => Some(next),
            (Kind::Check(check), EdgeKey::Next) => Some(&check.next),
            (Kind::Wait { given_back, .. }, EdgeKey::GivenBack) => given_back.as_ref(),
            (Kind::Wait { timeout, .. }, EdgeKey::Timeout) => timeout.as_ref(),
            (Kind::Branch { if_true, .. }, EdgeKey::IfTrue) => Some(if_true),
            (Kind::Branch { if_false, .. }, EdgeKey::IfFalse) => Some(if_false),
            (Kind::Ask { returned, .. }, EdgeKey::Returned) => returned.as_ref(),
            _ => None,
        }
    }

    /// t-15675: whether taking the back edge `key` of step `from` says that the work is to be done again. Time running out judges
    /// nothing: not a wait's `timeout`, and not a message or a move that only timeouts lead to (a reminder on the way back to its wait).
    fn judges(&self, from: usize, key: EdgeKey) -> bool {
        if key == EdgeKey::Timeout {
            return false;
        }
        let mut late: Vec<bool> = self
            .flow
            .steps
            .iter()
            .map(|s| matches!(s.kind, Kind::Message { .. } | Kind::Move { .. }))
            .collect();
        loop {
            let mut changed = false;
            for (at, step) in self.flow.steps.iter().enumerate() {
                for (key, edge) in step.kind.edges() {
                    if !late[at] && !key.starts_with("timeout") && late[edge.to] {
                        late[edge.to] = false;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        !late.get(from).is_some_and(|late| *late)
    }

    /// Whether the run stands at its give because the work was sent back to it: along a back edge it took that judges the work and
    /// leads here with nothing waited for in between. Read from the edges the run counted, so a run an earlier release stored with a
    /// reminder's loop marked as sent back is read right (t-15675).
    pub fn sent_back_here(&self, run: &RunState) -> bool {
        run.sent_back
            && run.loops.keys().any(|&(from, key)| {
                self.edge(from, key)
                    .is_some_and(|edge| leads(self.flow, edge.to, run.step))
                    && self.judges(from, key)
            })
    }

    /// Whether step `at` is only reached once the work was reported, and not by the person's return of it: an open card there is one
    /// the person returned meanwhile.
    pub fn past_report(&self, at: usize) -> bool {
        let starts = self.flow.steps.iter().enumerate().flat_map(|(i, s)| {
            let to: Vec<usize> = match &s.kind {
                Kind::Take { .. } => vec![i],
                Kind::Ask { returned, .. } => returned.iter().map(|e| e.to).collect(),
                Kind::Wait {
                    on: WaitFor::ReviewDecided,
                    next,
                    ..
                } => vec![next.to],
                _ => Vec::new(),
            };
            to
        });
        let before = reach(self.flow, starts, |_, kind, key, _| match kind {
            Kind::Ask { .. } => false,
            Kind::Wait { on, .. } => *on == WaitFor::GivenBack || !key.starts_with("next"),
            _ => true,
        });
        !before.get(at).is_some_and(|seen| *seen)
    }

    /// Whether the flow draws step `at` after the person's Accept.
    fn past_accept(&self, at: usize) -> bool {
        let starts = self.flow.steps.iter().filter_map(|s| match &s.kind {
            Kind::Ask { next, .. }
            | Kind::Wait {
                on: WaitFor::ReviewDecided,
                next,
                ..
            } => Some(next.to),
            _ => None,
        });
        reach(self.flow, starts, |_, kind, _, _| {
            !matches!(kind, Kind::Take { .. })
        })
        .get(at)
        .is_some_and(|seen| *seen)
    }

    /// t-15675: what the person decided about the work before the run asked, seen at a give or a check (`task`, the task's fact):
    /// `ReviewAccepted` or `ReviewReturned`. `None` when nothing was, or the flow goes on with the work here anyway. t-17137: also
    /// `SentToReview`: the person asked for their own look at the work, so no agent is asked to check or review it first.
    fn decided_early(&self, run: &RunState, facts: Facts) -> Option<TaskFact> {
        let task = facts.task;
        match task {
            TaskFact::ReviewAccepted if !self.past_accept(run.step) => {
                Some(TaskFact::ReviewAccepted)
            }
            TaskFact::SentToReview if !self.past_accept(run.step) => Some(TaskFact::SentToReview),
            // Read as returned at a wait: a decision not acted on yet, wherever the flow stands. The step that asks for it takes it.
            // Not again on the way that step took for it (t-17210).
            TaskFact::ReviewReturned
                if !self.sent_back_here(run)
                    && !next_decision(self.flow, run.step)
                        .and_then(|ask| run.loops.get(&(ask, READ)))
                        .is_some_and(|word| word & !TO_DO == word_of(task)) =>
            {
                Some(TaskFact::ReviewReturned)
            }
            // t-17882: returned after a no to the report had already sent the work back, and before the give: the person's word goes first.
            TaskFact::Open | TaskFact::GivenBack if self.returned_after_a_no(run, facts) => {
                Some(TaskFact::ReviewReturned)
            }
            // Only open, and the board cannot say: whether that is the person's return is told by where the flow stands.
            TaskFact::Open | TaskFact::GivenBack
                if facts.returned != Some(false)
                    && self.past_report(run.step)
                    && !self.sent_back_here(run) =>
            {
                Some(TaskFact::ReviewReturned)
            }
            _ => None,
        }
    }

    /// t-17882: whether the person returned the very report that got a no (a failed check, or its reviewer's), with the work not given again
    /// since. The no is forgotten where the run goes to the person's decision, so this is read once.
    pub fn returned_after_a_no(&self, run: &RunState, facts: Facts) -> bool {
        run.refused && facts.returned == Some(true) && self.sent_back_here(run)
    }

    /// The person decided the work (`fact`) before the run asked: nothing more is given or checked for it. The run goes to the first
    /// step ahead that waits for that decision, which reads it, or with none it ends.
    fn go_to_decision(&self, run: &mut RunState, fact: TaskFact, now_ms: u64) {
        run.refused = false;
        match next_decision(self.flow, run.step) {
            Some(ask) => {
                run.step = ask;
                run.phase = Phase::Waiting { since_ms: now_ms };
                run.steps_used = run.steps_used.saturating_add(1);
            }
            None => {
                run.phase = Phase::Ended(match fact {
                    TaskFact::ReviewAccepted => EndWhy::Next,
                    // Nobody decided anything: the card is the person's, in Review.
                    TaskFact::SentToReview => EndWhy::TaskGone,
                    _ => EndWhy::Returned,
                });
            }
        }
    }

    /// t-17137: the check the run waits for answered, and the person had returned the work meanwhile: their word decides the way, not the
    /// check's branch.
    pub fn returned_while_checked(&self, run: &mut RunState, now_ms: u64) {
        self.go_to_decision(run, TaskFact::ReviewReturned, now_ms);
    }

    /// A person's Accept, like a Return, can end the check by taking the report out of Review.
    pub fn accepted_while_checked(&self, run: &mut RunState, now_ms: u64) {
        self.go_to_decision(run, TaskFact::ReviewAccepted, now_ms);
    }

    /// t-15675: the give a review task that was left goes back to from its wait: the one give that leads to it. Counted with the
    /// run's loops, under a key no give has an edge for, so an earlier release reads it; `None` once this give was tried
    /// [`REVIEW_RETRIES`] times (another review step of the run is another job, with its own tries), or when several gives lead here.
    fn retry_review(&self, run: &mut RunState) -> Option<()> {
        let give = review_retry_step(self.flow, run)?;
        *run.loops.entry((give, EdgeKey::GivenBack)).or_insert(0) += 1;
        run.step = give;
        run.phase = Phase::At;
        run.steps_used = run.steps_used.saturating_add(1);
        Some(())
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
        self.advance_noting(run, facts, used, now_ms, &mut None)
    }

    /// [`Self::advance`], with the step the person's decision on the work came before in `early` (t-15675), for the card's history: a
    /// check that never ran is not one that passed.
    pub fn advance_noting(
        &self,
        run: &mut RunState,
        mut facts: Facts,
        used: &mut FlowUse,
        now_ms: u64,
        early: &mut Option<Early>,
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
        // t-17210: an agent has the card again, also one that took it by itself: what the card says after this is a new word.
        if facts.task == TaskFact::Held {
            run.loops.retain(|(_, key), n| !is_read(*key, *n));
        }
        // t-17210: what an open card says is read for the step the run stands at, so a card given back is one for the step the run already
        // waits at, not for one it comes to in this round.
        let waits_at = matches!(run.phase, Phase::Waiting { .. }).then_some(run.step);
        // t-17882: the last no the flow allows was written, and the person decided the work before this pass: their word goes first. Asked
        // here only: a way to Blocked that this pass itself comes to has read the card already.
        if run.phase == Phase::Blocking {
            let decided = self.decided_early(run, facts).filter(|d| match d {
                TaskFact::ReviewAccepted => true,
                TaskFact::ReviewReturned => facts.returned == Some(true),
                _ => false,
            });
            if let Some(fact) = decided {
                facts.task = fact;
                self.go_to_decision(run, fact, now_ms);
            }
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
                (Kind::Give { .. } | Kind::Check(_), Phase::At)
                    if self.decided_early(run, facts).is_some() =>
                {
                    if let Some(fact) = self.decided_early(run, facts) {
                        facts.task = fact;
                        *early = Some(Early::Undone(at));
                        self.go_to_decision(run, fact, now_ms);
                    }
                }
                (Kind::Give { slot, .. }, Phase::At) => {
                    let Some(target) = self.give_target(run, facts) else {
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
                    if matches!(step.kind, Kind::Wait { .. }) {
                        run.loops.remove(&(at, LATE_REVIEW));
                    }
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
                        // t-17325: with no review card any more (the person took the review over, or decided the work while it was out)
                        // nobody will answer for it: what the work says is all there is to read.
                        Holder::Review => facts.review.or(Some(facts.task)),
                    };
                    // The person decided the work itself while its review was out: no reviewer is needed, whether one still writes it
                    // (t-15781), gave it back or left it, or the board closed its card with the decision.
                    if run.given_to == Holder::Review
                        && matches!(
                            fact,
                            Some(
                                TaskFact::Open
                                    | TaskFact::Held
                                    | TaskFact::GivenBack
                                    | TaskFact::Left
                                    | TaskFact::Gone
                                    | TaskFact::ReviewWithdrawn
                            )
                        )
                        && *on != WaitFor::ReviewDecided
                    {
                        if let Some(decided) = self.decided_early(run, facts) {
                            facts.task = decided;
                            *early = Some(Early::Unreviewed(decided));
                            self.go_to_decision(run, decided, now_ms);
                            continue;
                        }
                    }
                    // t-17137: the person looks at the work themselves: nobody else is asked for a review of it.
                    if fact == Some(TaskFact::ReviewWithdrawn) && *on != WaitFor::ReviewDecided {
                        *early = Some(Early::Withdrawn);
                        self.go_to_decision(run, TaskFact::SentToReview, now_ms);
                        continue;
                    }
                    // t-17137: decided, or sent to Review by the person, while the flow waits for a give-back: that comes no more, and
                    // its time is not waited for.
                    if *on == WaitFor::GivenBack && run.given_to == Holder::Task {
                        if let Some(decided) = self.decided_early(run, facts).filter(|d| {
                            *d != TaskFact::ReviewReturned || facts.task == TaskFact::ReviewReturned
                        }) {
                            self.go_to_decision(run, decided, now_ms);
                            continue;
                        }
                    }
                    if matches!(
                        (on, fact),
                        (WaitFor::Reported | WaitFor::GivenBack, Some(TaskFact::Gone))
                    ) {
                        run.phase = Phase::Ended(EndWhy::TaskGone);
                        return Action::End(EndWhy::TaskGone);
                    }
                    if (on, fact) == (&WaitFor::Reported, Some(TaskFact::Left))
                        && self.retry_review(run).is_some()
                    {
                        continue;
                    }
                    let taken = match (on, fact) {
                        // A decision the person made already says it was reported: the steps after this one read which it was.
                        (
                            WaitFor::Reported,
                            Some(
                                TaskFact::Reported
                                | TaskFact::SentToReview
                                | TaskFact::ReviewAccepted
                                | TaskFact::ReviewReturned,
                            ),
                        ) => Some((EdgeKey::Next, Some(next))),
                        (WaitFor::Reported, Some(TaskFact::GivenBack | TaskFact::Left)) => {
                            Some((EdgeKey::GivenBack, given_back.as_ref()))
                        }
                        (WaitFor::GivenBack, Some(TaskFact::GivenBack | TaskFact::Left)) => {
                            Some((EdgeKey::Next, Some(next)))
                        }
                        // Reported while the flow waits only for a give-back: that comes no more, so the leader is told.
                        (
                            WaitFor::GivenBack,
                            Some(
                                TaskFact::Reported
                                | TaskFact::SentToReview
                                | TaskFact::ReviewAccepted
                                | TaskFact::ReviewReturned,
                            ),
                        ) if seconds.is_none() => Some((EdgeKey::GivenBack, None)),
                        // t-17210: no agent has the work any more, and nobody can decide it.
                        (WaitFor::ReviewDecided, _)
                            if facts.task == TaskFact::GivenBack && waits_at == Some(at) =>
                        {
                            Some((EdgeKey::GivenBack, None))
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
                    // What was read is one word: the decision where it waits for one, else that the card was given back.
                    let word = match (on, fact) {
                        (WaitFor::ReviewDecided, _) => Some(facts.task),
                        (_, Some(TaskFact::GivenBack | TaskFact::Left)) => {
                            Some(TaskFact::GivenBack)
                        }
                        _ => None,
                    };
                    if let (Some(word), true) = (word, taken.is_some()) {
                        if let Some(end) = run.read_before(at, word) {
                            run.phase = end;
                            continue;
                        }
                    }
                    // Amendment F: which report the run goes on from, and whether the reviewer it asked said no to it.
                    if taken.is_some() {
                        match (run.given_to, on) {
                            (Holder::Task, WaitFor::Reported) => {
                                run.report = match fact {
                                    Some(TaskFact::Reported) => facts.report,
                                    _ => 0,
                                };
                                run.refused = false;
                            }
                            (Holder::Review, WaitFor::Reported | WaitFor::GivenBack) => {
                                run.refused =
                                    facts.review == Some(TaskFact::GivenBack) && run.report != 0;
                            }
                            // The person's word is read here: the no before it is over, or that word would be read again at the give.
                            (_, WaitFor::ReviewDecided) => run.refused = false,
                            _ => {}
                        }
                    }
                    match taken {
                        Some((key, Some(edge))) => {
                            self.follow(run, used, at, key, edge);
                            if *on == WaitFor::ReviewDecided {
                                take_return(&mut facts);
                            }
                        }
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
                    // t-17210: no agent has the work any more, and nobody can decide it.
                    TaskFact::GivenBack if waits_at == Some(at) => run.phase = Phase::Blocking,
                    TaskFact::ReviewAccepted | TaskFact::ReviewReturned => {
                        let accepted = facts.task == TaskFact::ReviewAccepted;
                        // As at a wait for the decision: the person's word is read, and the no before it is over.
                        run.refused = false;
                        if let Some(end) = run.read_before(at, facts.task) {
                            run.phase = end;
                        } else if accepted {
                            self.follow(run, used, at, EdgeKey::Next, next);
                        } else if let Some(edge) = returned {
                            self.follow(run, used, at, EdgeKey::Returned, edge);
                            take_return(&mut facts);
                        } else {
                            run.phase = Phase::Ended(EndWhy::Returned);
                        }
                    }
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
                (Kind::Check(check), Phase::CheckSent { at_ms, .. }) => {
                    // t-15712: the machine ends a check at its own limit and says so; a check nobody answered long after it is lost.
                    let until = at_ms
                        .saturating_add(u64::from(check.timeout_s) * 1000)
                        .saturating_add(CHECK_OVERDUE_MS);
                    if now_ms < until {
                        return Action::Wait {
                            until_ms: Some(until),
                        };
                    }
                    run.lose_check();
                    return Action::Paused(Pause::CheckLost);
                }
                // A branch is passed through with the check's result ([`Self::check_result`]); a run that stands at one lost it.
                // Back at its check, so that enabling the flow again sends the check again instead of standing here for good (t-15670).
                (Kind::Branch { .. }, _) => {
                    let check = self
                        .flow
                        .steps
                        .iter()
                        .position(|s| matches!(&s.kind, Kind::Check(c) if c.next.to == at));
                    if let Some(check) = check {
                        run.step = check;
                        run.phase = Phase::At;
                    }
                    return self.pause(run, Pause::CheckLost);
                }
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
                run.phase = Phase::Given {
                    claim_revision,
                    at_ms: now_ms,
                };
                run.carried = None;
                run.sent_back = false;
                run.refused = false;
                if to == Holder::Task {
                    run.report = 0;
                }
                run.given_to = to;
                run.loops.retain(|(_, key), n| !is_read(*key, *n));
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
        run.refused = !outcome && run.report != 0;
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
        // t-15587 / t-15905: a branch may stand before its check in the file. The pair counts as sent back when the branch's own edge
        // goes back (including an `if_true` sent back on purpose), or when a failed check lands before the check itself. A passed check
        // whose `if_true` edge moves forward from the branch goes on to the review even when the target sits before the check.
        if matches!(run.phase, Phase::At) {
            run.sent_back = sent_back || run.step <= branch || (!outcome && run.step <= at);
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
            if self.judges(from, key) {
                run.sent_back = true;
            }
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
            takes_report_back: false,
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
            report: 0,
            returned: None,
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

    /// A passed check sends the work back.
    const BACK_ON_PASS: &str = r#"format = 1
name = "pass-goes-back"
slots = ["developer"]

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
id = "tests-passed"
kind = "branch"
if_true = "give-developer"
if_false = "give-developer"

[[steps]]
id = "tests"
kind = "check"
argv = ["cargo", "test"]
next = "tests-passed"
"#;

    /// t-17325: the person puts the card in To do while the run stands at its `branch` (an earlier release left it there, t-15670), and no word
    /// was read yet. The way back the branch draws is still there: here, and for an earlier release that reads the run's counts.
    #[test]
    fn a_card_put_in_to_do_at_a_branch_uses_up_no_way_back() {
        let flow = parse(BACK_ON_PASS.as_bytes()).unwrap();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = at_the_check(&r, &mut used);
        run.phase = Phase::At;
        run.step = flow
            .steps
            .iter()
            .position(|s| matches!(s.kind, Kind::Branch { .. }))
            .unwrap();
        assert!(run.put_in_to_do());
        let reported = || task(TaskFact::Reported);
        assert_eq!(
            r.advance(&mut run, reported(), &mut used, NOW),
            Action::Paused(Pause::CheckLost)
        );
        r.resume(&mut run);
        assert!(matches!(
            r.advance(&mut run, reported(), &mut used, NOW),
            Action::Check { .. }
        ));
        r.complete(&mut run, Done::CheckSent { run_id: ID }, &mut used, NOW);
        assert!(r.check_result(&mut run, ID, true, None, &mut used));
        assert_eq!(
            r.advance(&mut run, reported(), &mut used, NOW),
            give("developer", GiveTarget::Task { reopen: true }, None)
        );
    }

    #[test]
    fn a_passed_check_whose_branch_and_target_stand_before_it_goes_to_review() {
        // t-15905: branch(1) < give-reviewer(2) < give-developer(4) < tests(6).
        let text = r#"format = 1
name = "branch-before-check"
slots = ["developer", "reviewer"]

[[steps]]
id = "take"
kind = "take"
column = "todo"
next = "give-developer"

[[steps]]
id = "tests-passed"
kind = "branch"
if_true = "give-reviewer"
if_false = "give-developer"

[[steps]]
id = "give-reviewer"
kind = "give"
slot = "reviewer"
next = "review"

[[steps]]
id = "review"
kind = "ask"
for = "review"
next = "take"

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
next = "tests-passed"
"#;
        let flow = parse(text.as_bytes()).unwrap();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = at_the_check(&r, &mut used);
        assert!(r.check_result(&mut run, ID, true, None, &mut used));
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            give("reviewer", GiveTarget::Review, None)
        );
        // Same flow with `sends_reported_back = false` must still give the review, not pause refused.
        let r_no_reopen = Runner {
            sends_reported_back: false,
            ..r
        };
        let mut used = FlowUse::default();
        let mut run = at_the_check(&r_no_reopen, &mut used);
        assert!(r_no_reopen.check_result(&mut run, ID, true, None, &mut used));
        assert_eq!(
            r_no_reopen.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            give("reviewer", GiveTarget::Review, None)
        );
        // Opposite case: `if_true` deliberately goes back to `give-developer` (<= branch) must still count as sent back.
        let flow = parse(BACK_ON_PASS.as_bytes()).unwrap();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = at_the_check(&r, &mut used);
        assert!(r.check_result(&mut run, ID, true, None, &mut used));
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            give("developer", GiveTarget::Task { reopen: true }, None)
        );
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
        assert_eq!(run.shown_tail(&flow), Some("3 failed"), "the give is out");
        // t-15701: that give never reached its agent, whether or not the run already waits for its report: it stands there again with
        // the note, and the step it had taken since is not counted.
        let (give, note) = (run.step, run.last_note.clone());
        let mut early = run.clone();
        r.advance(&mut run, task(TaskFact::Held), &mut used, NOW);
        assert!(matches!(run.phase, Phase::Waiting { .. }));
        assert_eq!(run.shown_tail(&flow), Some("3 failed"), "the agent works");
        let mut reported = run.clone();
        r.advance(&mut reported, task(TaskFact::Reported), &mut used, NOW);
        assert_eq!(reported.shown_tail(&flow), None, "the next report");
        // Work that never failed a check has none, though the last check wrote something.
        let mut passed = run.clone();
        (passed.last_note, passed.tail) = (None, Some("3 passed".into()));
        assert_eq!(passed.shown_tail(&flow), None);
        let used_before = early.steps_used;
        for run in [&mut early, &mut run] {
            assert!(!run.clone().undelivered(&flow, give + 1, true, true));
            assert!(run.undelivered(&flow, give, true, true));
            assert_eq!((run.step, &run.phase), (give, &Phase::At));
            assert_eq!(run.steps_used, used_before);
            let carried = run.carried.as_ref().unwrap();
            assert_eq!((&carried.text, &carried.tail), (&note, &run.tail));
        }
        assert_eq!(early, run);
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

    /// Amendment F, on a board with Review: only a no to the very report the run went on from takes it back.
    #[test]
    fn a_failed_check_takes_back_the_report_it_judged_and_no_other() {
        let flow = template();
        let r = Runner {
            sends_reported_back: false,
            takes_report_back: true,
            ..runner(&flow)
        };
        let reported = |report| Facts {
            report,
            ..task(TaskFact::Reported)
        };
        for (report, now, passed, takes) in [
            (3, 3, false, true),
            // A newer report, one whose number is not known, and one the board says nothing of.
            (3, 4, false, false),
            (0, 0, false, false),
            (3, 0, false, false),
        ] {
            let mut used = FlowUse::default();
            let mut run = at_the_check(&r, &mut used);
            run.report = report;
            assert!(r.check_result(&mut run, ID, passed, None, &mut used));
            assert_eq!(run.refused, report != 0);
            let action = r.advance(&mut run, reported(now), &mut used, NOW);
            if takes {
                assert!(
                    matches!(
                        action,
                        Action::Give {
                            target: GiveTarget::Task { reopen: true },
                            ..
                        }
                    ),
                    "{action:?}"
                );
                r.complete(
                    &mut run,
                    Done::Given {
                        claim_revision: 9,
                        to: Holder::Task,
                    },
                    &mut used,
                    NOW,
                );
                assert_eq!((run.report, run.refused), (0, false));
            } else {
                assert_eq!(action, Action::Paused(Pause::Refused), "{report} {now}");
            }
        }
        // A lost or refused check said nothing about the work.
        let mut used = FlowUse::default();
        let mut run = at_the_check(&r, &mut used);
        run.report = 3;
        run.lose_check();
        assert!(!run.refused);
    }

    /// Amendment F: a reviewer's no counts the same whether the flow waits for its report or for the review being given back; a reviewer
    /// that ended without a word said none.
    #[test]
    fn a_reviewers_no_takes_the_report_back_at_either_wait() {
        let start = "format = 1\nname = \"f\"\nslots = [\"dev\", \"rev\"]\n\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"work\"\n\n\
             [[steps]]\nid = \"work\"\nkind = \"give\"\nslot = \"dev\"\nnext = \"done\"\n\n\
             [[steps]]\nid = \"done\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"look\"\n\n\
             [[steps]]\nid = \"look\"\nkind = \"give\"\nslot = \"rev\"\nnext = \"read\"\n\n\
             [[steps]]\nid = \"read\"\nkind = \"wait\"\n";
        for (wait, answer, takes) in [
            (
                "for = \"reported\"\nnext = \"take\"\ngiven_back = { to = \"work\", max = 1 }\n",
                TaskFact::GivenBack,
                true,
            ),
            (
                "for = \"given_back\"\nnext = { to = \"work\", max = 1 }\n",
                TaskFact::GivenBack,
                true,
            ),
            (
                "for = \"given_back\"\nnext = { to = \"work\", max = 1 }\n",
                TaskFact::Left,
                false,
            ),
        ] {
            let flow = parse(format!("{start}{wait}").as_bytes()).unwrap();
            let r = Runner {
                sends_reported_back: false,
                takes_report_back: true,
                ..runner(&flow)
            };
            let mut used = FlowUse::default();
            let mut run = r.start(&mut used);
            let mut facts = task(TaskFact::Open);
            r.advance(&mut run, facts, &mut used, NOW);
            r.complete(&mut run, done_given(Holder::Task), &mut used, NOW);
            r.advance(&mut run, task(TaskFact::Held), &mut used, NOW);
            facts = Facts {
                report: 1,
                ..task(TaskFact::Reported)
            };
            r.advance(&mut run, facts, &mut used, NOW);
            r.complete(&mut run, done_given(Holder::Review), &mut used, NOW);
            facts.review = Some(TaskFact::Held);
            r.advance(&mut run, facts, &mut used, NOW);
            facts.review = Some(answer);
            let mut action = r.advance(&mut run, facts, &mut used, NOW);
            // A review its agent left is given to others first (t-15675).
            for _ in 0..REVIEW_RETRIES {
                if !matches!(
                    action,
                    Action::Give {
                        target: GiveTarget::Review,
                        ..
                    }
                ) {
                    break;
                }
                r.complete(&mut run, done_given(Holder::Review), &mut used, NOW);
                action = r.advance(&mut run, facts, &mut used, NOW);
            }
            let taken = matches!(
                action,
                Action::Give {
                    target: GiveTarget::Task { reopen: true },
                    ..
                }
            );
            assert_eq!(taken, takes, "{wait}{answer:?}: {action:?}");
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

    /// The shipped template with the reminder, on its way to `wait-developer` with the task given.
    const TIMED: &str = include_str!("../../../manifests/flows/timed-dev-review.toml");

    /// The step a decision left undone.
    fn undone(flow: &Flow, early: Option<Early>) -> Option<&str> {
        match early? {
            Early::Undone(step) => flow.steps.get(step).map(|s| s.id.as_str()),
            Early::Unreviewed(_) => None,
            Early::Withdrawn => None,
        }
    }

    fn with_review(flow: &Flow) -> Runner<'_> {
        Runner {
            sends_reported_back: false,
            ..runner(flow)
        }
    }

    fn done_given(to: Holder) -> Done {
        Done::Given {
            claim_revision: 1,
            to,
        }
    }

    fn at_the_developers_wait(r: &Runner<'_>, used: &mut FlowUse) -> RunState {
        let mut run = r.start(used);
        r.advance(&mut run, task(TaskFact::Open), used, NOW);
        r.complete(&mut run, done_given(Holder::Task), used, NOW);
        r.advance(&mut run, task(TaskFact::Held), used, NOW);
        assert_eq!(step_id(r.flow, &run), "wait-developer");
        run
    }

    /// One reminder: the developer's wait ran out at `now`, the leader was told, and the run waits again.
    fn reminded(r: &Runner<'_>, run: &mut RunState, used: &mut FlowUse, now: u64) {
        assert!(matches!(
            r.advance(run, task(TaskFact::Held), used, now),
            Action::Message { .. }
        ));
        r.complete(run, Done::Messaged, used, now);
        assert!(matches!(
            r.advance(run, task(TaskFact::Held), used, now),
            Action::Wait { .. }
        ));
    }

    /// t-15675 (E1): a reminder says nothing about the work. The developer who reports late gets a review as any other, on a board with
    /// Review and without, also from a run an earlier release stored as sent back, and also once it was paused for that and resumed.
    #[test]
    fn a_reminder_never_makes_the_work_that_comes_after_it_sent_back() {
        let flow = parse(TIMED.as_bytes()).unwrap();
        for stored_wrong in [false, true] {
            for r in [runner(&flow), with_review(&flow)] {
                let mut used = FlowUse::default();
                let mut run = at_the_developers_wait(&r, &mut used);
                reminded(&r, &mut run, &mut used, NOW + 7_200_000);
                assert_eq!(run.loop_count, 1);
                assert!(!run.sent_back);
                run.sent_back = stored_wrong;
                let review = give("reviewer", GiveTarget::Review, None);
                let late = NOW + 7_300_000;
                let action = r.advance(&mut run, task(TaskFact::Reported), &mut used, late);
                assert_eq!(action, review, "stored wrong: {stored_wrong}");
                r.pause(&mut run, Pause::Refused);
                r.resume(&mut run);
                let action = r.advance(&mut run, task(TaskFact::Reported), &mut used, late);
                assert_eq!(action, review, "resumed, stored wrong: {stored_wrong}");
            }
        }
    }

    /// What the people and agents of a walk do: how often each check fails first, how often the developer is late, and what the reviewer
    /// and the person do.
    #[derive(Debug, Clone, Copy)]
    struct Way {
        red: usize,
        late: usize,
        reviewer: TaskFact,
        person: TaskFact,
        /// How many times the person returns the work before deciding as `person` (t-17355).
        returns: usize,
    }

    /// The note every shipped flow's Review step sends with returned work (t-17355); the window puts its own words in a new draft.
    const RETURNED_NOTE: &str =
        "The person returned this work. Read the task again: it may have been changed. Say in your report what is different now.";
    /// The `returned` way of every shipped flow's Review step, as written in its file.
    const RETURNED_WAY: &str = "returned = { to = \"give-developer\", max = 2, note = \"The person returned this work. Read the task again: it may have been changed. Say in your report what is different now.\" }\n";

    /// Walks a whole flow with a card as a board keeps it, and says how it ended: the last action, with every give on the way.
    fn walk(flow: &Flow, review_on: bool, way: Way) -> (Action, Vec<GiveTarget>) {
        let (end, gives) = walk_noted(flow, review_on, way);
        (end, gives.into_iter().map(|(target, _)| target).collect())
    }

    /// [`walk`], with the note each give carried (t-17355).
    fn walk_noted(
        flow: &Flow,
        review_on: bool,
        way: Way,
    ) -> (Action, Vec<(GiveTarget, Option<String>)>) {
        let r = Runner {
            sends_reported_back: !review_on,
            takes_report_back: review_on,
            ..runner(flow)
        };
        let mut used = FlowUse::default();
        let mut run = r.start(&mut used);
        let (mut facts, mut gives, mut reports) = (task(TaskFact::Open), Vec::new(), 0);
        let (mut now, mut red, mut late, mut returns) = (NOW, way.red, way.late, way.returns);
        for _ in 0..200 {
            let action = r.advance(&mut run, facts, &mut used, now);
            match &action {
                Action::Give { target, note, .. } => {
                    gives.push((*target, note.as_ref().and_then(|n| n.text.clone())));
                    let to = if *target == GiveTarget::Review {
                        facts.review = Some(TaskFact::Held);
                        Holder::Review
                    } else {
                        facts = task(TaskFact::Held);
                        Holder::Task
                    };
                    r.complete(&mut run, done_given(to), &mut used, now);
                }
                Action::Wait { until_ms } => match (&flow.steps[run.step].kind, run.given_to) {
                    (Kind::Ask { .. }, _) if returns > 0 => {
                        returns -= 1;
                        facts = task(TaskFact::ReviewReturned);
                    }
                    (Kind::Ask { .. }, _) => facts.task = way.person,
                    (_, Holder::Review) => facts.review = Some(way.reviewer),
                    (_, Holder::Task) => match until_ms {
                        Some(until) if late > 0 => {
                            late -= 1;
                            now = *until;
                        }
                        _ => {
                            reports += 1;
                            facts.task = TaskFact::Reported;
                            facts.report = if review_on { reports } else { 0 };
                        }
                    },
                },
                Action::Check { .. } => {
                    r.complete(&mut run, Done::CheckSent { run_id: ID }, &mut used, now);
                    let passed = red == 0;
                    red = red.saturating_sub(1);
                    assert!(r.check_result(&mut run, ID, passed, None, &mut used));
                }
                Action::Message { .. } => {
                    r.complete(&mut run, Done::Messaged, &mut used, now);
                }
                Action::Move { .. } => {
                    r.complete(&mut run, Done::Moved, &mut used, now);
                }
                Action::End(_) | Action::BlockAndTell | Action::Paused(_) => {
                    return (action, gives)
                }
            }
        }
        panic!("{}: walked in a circle ({way:?})", flow.name);
    }

    /// t-17069: a run goes on with returned work only where its flow draws a way that gives or moves the card before the next `take`.
    #[test]
    fn returned_work_goes_on_only_where_the_flow_draws_a_way_for_it() {
        let shipped = include_str!("../../../manifests/flows/dev-review.toml");
        assert_eq!(shipped.matches(RETURNED_WAY).count(), 1, "{shipped}");
        let dev = &shipped.replace(RETURNED_WAY, "");
        let ask = "for = \"review\"\n";
        let ways = [
            (dev.to_owned(), false),
            (
                dev.replace(
                    ask,
                    &format!("{ask}returned = {{ to = \"give-developer\", max = 2 }}\n"),
                ),
                true,
            ),
            (
                dev.replace(ask, &format!("{ask}returned = \"take\"\n")),
                false,
            ),
            (
                dev.replace(ask, &format!("{ask}returned = \"tell-leader\"\n")),
                false,
            ),
            (shipped.to_owned(), true),
            (
                include_str!("../../../manifests/flows/lead-dev-review.toml").to_owned(),
                true,
            ),
        ];
        for (text, goes_on) in ways {
            let flow = parse(text.as_bytes()).unwrap();
            for step in ["wait-developer", "give-reviewer", "wait-reviewer"] {
                let at = flow.steps.iter().position(|s| s.id == step).unwrap();
                assert_eq!(goes_on_returned(&flow, at), goes_on, "{step}: {text}");
            }
        }
    }

    /// t-17069: a card the person takes back stays with a flow only where that draws a way for it that gives or moves the card.
    #[test]
    fn a_card_taken_back_goes_on_only_where_the_flow_draws_a_way_for_it() {
        let dev = include_str!("../../../manifests/flows/dev-review.toml");
        let wait = "id = \"wait-developer\"\nkind = \"wait\"\nfor = \"reported\"\n";
        assert_eq!(dev.matches(wait).count(), 1, "{dev}");
        for (edge, only_told, goes_on) in [
            ("", false, false),
            (
                "given_back = { to = \"give-developer\", max = 2 }\n",
                false,
                true,
            ),
            ("given_back = \"tell-leader\"\n", true, false),
            ("given_back = \"take\"\n", true, false),
        ] {
            let flow = parse(dev.replace(wait, &format!("{wait}{edge}")).as_bytes()).unwrap();
            for step in ["give-developer", "wait-developer"] {
                let at = flow.steps.iter().position(|s| s.id == step).unwrap();
                assert_eq!(
                    only_tells_of_a_give_back(&flow, at),
                    only_told,
                    "{step}: {edge}"
                );
                assert_eq!(goes_on_taken_back(&flow, at), goes_on, "{step}: {edge}");
            }
        }
    }

    /// t-15665: every shipped flow, on both boards it may be enabled on, through every way out: the work passes, comes late, fails its
    /// check once and for good, the reviewer ends or says no, the person returns it. Each way ends with a word for somebody; none stops
    /// for a refusal or walks in a circle.
    #[test]
    fn every_shipped_flow_ends_every_way_it_can_go() {
        let shipped = [
            include_str!("../../../manifests/flows/coverage-review.toml"),
            include_str!("../../../manifests/flows/dev-review.toml"),
            include_str!("../../../manifests/flows/dev-tests.toml"),
            include_str!("../../../manifests/flows/lead-dev-review.toml"),
            include_str!("../../../manifests/flows/timed-dev-review.toml"),
            include_str!("../../../manifests/flows/unblock.toml"),
        ];
        let accepted = Way {
            red: 0,
            late: 0,
            reviewer: TaskFact::Reported,
            person: TaskFact::ReviewAccepted,
            returns: 0,
        };
        for text in shipped {
            let flow = parse(text.as_bytes()).unwrap();
            // The same flow without its question to the person, for a board without Review.
            let unasked = {
                let mut flow = flow.clone();
                let ask = flow
                    .steps
                    .iter()
                    .position(|s| matches!(s.kind, Kind::Ask { .. }))
                    .unwrap();
                let Kind::Ask { next, .. } = flow.steps[ask].kind.clone() else {
                    unreachable!()
                };
                flow.steps[ask].kind = Kind::Message {
                    to: MessageTo::Leader,
                    text: "Done.".into(),
                    next,
                };
                flow
            };
            for (flow, review_on) in [(&flow, true), (&unasked, false)] {
                assert_eq!(runnable(flow, review_on), Ok(()), "{}", flow.name);
                let name = (flow.name.as_str(), review_on);
                let checks = flow.steps.iter().any(|s| matches!(s.kind, Kind::Check(_)));
                let gives = flow
                    .steps
                    .iter()
                    .filter(|s| matches!(s.kind, Kind::Give { .. }));
                let gives = gives.count();
                let (end, made) = walk(flow, review_on, accepted);
                assert_eq!(end, Action::End(EndWhy::Next), "{name:?}");
                assert_eq!(made.len(), gives, "{name:?}: {made:?}");
                // Late once, and late for good: the same work and the same review, or the leader told.
                let (end, late) = walk(
                    flow,
                    review_on,
                    Way {
                        late: 1,
                        ..accepted
                    },
                );
                assert_eq!(
                    (end, late),
                    (Action::End(EndWhy::Next), made),
                    "{name:?}: late"
                );
                let (end, _) = walk(
                    flow,
                    review_on,
                    Way {
                        late: 99,
                        ..accepted
                    },
                );
                assert!(
                    matches!(end, Action::End(EndWhy::Next) | Action::BlockAndTell),
                    "{name:?}: late for good: {end:?}"
                );
                if review_on {
                    // t-17355 (ADR-0125 Amendment E): returned work goes to the developer again with the flow's note, at most twice; each
                    // time the work comes back through the whole flow (its check and its reviewer too); the third Return blocks it.
                    let note = Some(RETURNED_NOTE.to_owned());
                    for returns in 1..=2 {
                        let (end, noted) = walk_noted(
                            flow,
                            review_on,
                            Way {
                                returns,
                                ..accepted
                            },
                        );
                        assert_eq!(
                            end,
                            Action::End(EndWhy::Next),
                            "{name:?}: returned {returns}"
                        );
                        assert_eq!(
                            noted.len(),
                            gives * (returns + 1),
                            "{name:?}: returned {returns}: {noted:?}"
                        );
                        let again: Vec<_> = noted
                            .iter()
                            .skip(gives)
                            .step_by(gives)
                            .map(|(_, n)| n.clone())
                            .collect();
                        assert_eq!(
                            again,
                            vec![note.clone(); returns],
                            "{name:?}: returned {returns}"
                        );
                    }
                    let (end, noted) = walk_noted(
                        flow,
                        review_on,
                        Way {
                            returns: 3,
                            ..accepted
                        },
                    );
                    assert_eq!(end, Action::BlockAndTell, "{name:?}: returned three times");
                    assert_eq!(noted.len(), gives * 3, "{name:?}: returned three times");
                }
                if gives > 1 {
                    let no = Way {
                        reviewer: TaskFact::GivenBack,
                        ..accepted
                    };
                    let (end, _) = walk(flow, review_on, no);
                    assert_eq!(end, Action::BlockAndTell, "{name:?}: the reviewer's no");
                    let gone = Way {
                        reviewer: TaskFact::Left,
                        ..accepted
                    };
                    let (end, made) = walk(flow, review_on, gone);
                    assert_eq!(end, Action::BlockAndTell, "{name:?}: no reviewer");
                    assert_eq!(made.len(), gives + usize::from(REVIEW_RETRIES), "{name:?}");
                }
                if checks {
                    let (end, once) = walk(flow, review_on, Way { red: 1, ..accepted });
                    let (never, _) = walk(
                        flow,
                        review_on,
                        Way {
                            red: 99,
                            ..accepted
                        },
                    );
                    // ADR-0169 Amendment F: with Review on too, a failed check takes its report back.
                    assert_eq!(end, Action::End(EndWhy::Next), "{name:?}: red once");
                    assert_eq!(once.len(), gives + 1, "{name:?}: red once");
                    assert_eq!(never, Action::BlockAndTell, "{name:?}: red for good");
                    // The check's way back and the person's lead to the same give, and each has its own count (t-15780): used up to
                    // the end, neither takes from the other.
                    let red = flow.steps.iter().find_map(|s| match &s.kind {
                        Kind::Branch { if_false, .. } => if_false.max,
                        _ => None,
                    });
                    let red = usize::from(red.unwrap());
                    let both = Way {
                        red,
                        returns: if review_on { 2 } else { 0 },
                        ..accepted
                    };
                    let (end, made) = walk(flow, review_on, both);
                    assert_eq!(end, Action::End(EndWhy::Next), "{name:?}: {both:?}");
                    assert_eq!(made.len(), gives * (both.returns + 1) + red, "{name:?}");
                    let one_more = Way {
                        red: red + 1,
                        ..both
                    };
                    let (end, _) = walk(flow, review_on, one_more);
                    assert_eq!(end, Action::BlockAndTell, "{name:?}: {one_more:?}");
                }
            }
        }
    }

    /// A check loop and a reminder's loop before one give, in both orders: only the check sends back.
    const CHECKED_AND_TIMED: &str = r#"format = 1
name = "f"
slots = ["dev", "rev"]

[[steps]]
id = "take"
kind = "take"
next = "dev"

[[steps]]
id = "dev"
kind = "give"
slot = "dev"
next = "wait-developer"

[[steps]]
id = "wait-developer"
kind = "wait"
for = "reported"
seconds = 7200
next = "tests"
timeout = "nudge"

[[steps]]
id = "tests"
kind = "check"
argv = ["true"]
next = "passed"

[[steps]]
id = "passed"
kind = "branch"
if_true = "rev"
if_false = { to = "dev", max = 3 }

[[steps]]
id = "rev"
kind = "give"
slot = "rev"
next = "wait-rev"

[[steps]]
id = "wait-rev"
kind = "wait"
for = "reported"
next = "ask"

[[steps]]
id = "ask"
kind = "ask"
for = "review"
next = "take"

[[steps]]
id = "nudge"
kind = "message"
to = "leader"
text = "Late."
next = { to = "wait-developer", max = 3 }
"#;

    fn check(r: &Runner<'_>, run: &mut RunState, used: &mut FlowUse, now: u64, passed: bool) {
        assert!(matches!(
            r.advance(run, task(TaskFact::Reported), used, now),
            Action::Check { .. }
        ));
        r.complete(run, Done::CheckSent { run_id: ID }, used, now);
        assert!(r.check_result(run, ID, passed, None, used));
    }

    #[test]
    fn a_check_loop_and_a_reminders_loop_are_told_apart_in_both_orders() {
        let flow = parse(CHECKED_AND_TIMED.as_bytes()).unwrap();
        let r = runner(&flow);
        let again = give("dev", GiveTarget::Task { reopen: true }, None);
        let review = give("rev", GiveTarget::Review, None);
        let late = NOW + 7_200_000;
        // The reminder first, then the check fails: sent back.
        let mut used = FlowUse::default();
        let mut run = at_the_developers_wait(&r, &mut used);
        reminded(&r, &mut run, &mut used, late);
        check(&r, &mut run, &mut used, late, false);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, late),
            again
        );
        // Then the second round is late too and passes: a review, though both loops are counted and the flag was stored wrong.
        r.complete(&mut run, done_given(Holder::Task), &mut used, late);
        r.advance(&mut run, task(TaskFact::Held), &mut used, late);
        reminded(&r, &mut run, &mut used, late + 7_200_000);
        assert_eq!(run.loops.len(), 2);
        run.sent_back = true;
        check(&r, &mut run, &mut used, late + 7_200_000, true);
        assert_eq!(
            r.advance(
                &mut run,
                task(TaskFact::Reported),
                &mut used,
                late + 7_200_000
            ),
            review
        );
    }

    /// t-15675 (E5, E17): the person decided the work before the run asked. The run goes to the step that asks and takes its way; it
    /// gives and checks nothing more, and says which step it left undone.
    #[test]
    fn a_decision_made_before_the_ask_is_read_and_nothing_more_is_given_or_checked() {
        let flow = parse(CHECKED_AND_TIMED.as_bytes()).unwrap();
        let r = with_review(&flow);
        for (fact, end) in [
            (TaskFact::ReviewAccepted, EndWhy::Next),
            (TaskFact::ReviewReturned, EndWhy::Returned),
        ] {
            // At the wait for the report: the check after it is left undone.
            let mut used = FlowUse::default();
            let mut run = at_the_developers_wait(&r, &mut used);
            let mut skipped = None;
            assert_eq!(
                r.advance_noting(&mut run, task(fact), &mut used, NOW, &mut skipped),
                Action::End(end)
            );
            assert_eq!(undone(&flow, skipped), Some("tests"));
            assert!(used.checks.is_empty());
            // At the reviewer's give, which waited for a free reviewer. A returned card is open there, with no fact of its own.
            let facts = if end == EndWhy::Next {
                vec![fact]
            } else {
                vec![TaskFact::Open, TaskFact::GivenBack]
            };
            for seen in facts {
                let mut used = FlowUse::default();
                let mut run = at_the_developers_wait(&r, &mut used);
                check(&r, &mut run, &mut used, NOW, true);
                assert!(matches!(
                    r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
                    Action::Give { .. }
                ));
                let mut skipped = None;
                assert_eq!(
                    r.advance_noting(&mut run, task(seen), &mut used, NOW, &mut skipped),
                    Action::End(end),
                    "{seen:?}"
                );
                assert_eq!(undone(&flow, skipped), Some("rev"));
            }
        }
    }

    /// A give the flow draws for returned work gives the work itself: the return is why it is there.
    #[test]
    fn work_the_person_returned_is_given_along_the_returned_edge() {
        let text = CHECKED_AND_TIMED.replace(
            "for = \"review\"\nnext = \"take\"",
            "for = \"review\"\nnext = \"take\"\nreturned = \"fix\"",
        ) + "\n[[steps]]\nid = \"fix\"\nkind = \"give\"\nslot = \"dev\"\nnext = { to = \"wait-developer\" }\n";
        let flow = parse(text.as_bytes()).unwrap();
        let r = with_review(&flow);
        let mut used = FlowUse::default();
        let mut run = at_the_developers_wait(&r, &mut used);
        check(&r, &mut run, &mut used, NOW, true);
        for seen in [TaskFact::GivenBack, TaskFact::ReviewReturned] {
            assert_eq!(
                r.advance(&mut run, task(seen), &mut used, NOW),
                give("dev", GiveTarget::Task { reopen: false }, None)
            );
        }
    }

    /// t-15781: the person decides the work while a reviewer still has its review, or right as the board closed that card: the run goes
    /// on in the same pass, as it does when the review was given back or left. A review that was reported is read as before.
    #[test]
    fn a_decision_made_while_the_review_is_out_is_read_at_once() {
        let flow = parse(CHECKED_AND_TIMED.as_bytes()).unwrap();
        let r = with_review(&flow);
        for review in [
            TaskFact::Held,
            TaskFact::GivenBack,
            TaskFact::Left,
            TaskFact::Gone,
        ] {
            for (seen, fact, end) in [
                (
                    TaskFact::ReviewAccepted,
                    TaskFact::ReviewAccepted,
                    EndWhy::Next,
                ),
                (
                    TaskFact::GivenBack,
                    TaskFact::ReviewReturned,
                    EndWhy::Returned,
                ),
            ] {
                let mut used = FlowUse::default();
                let mut run = at_the_developers_wait(&r, &mut used);
                check(&r, &mut run, &mut used, NOW, true);
                r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW);
                r.complete(&mut run, done_given(Holder::Review), &mut used, NOW);
                let facts = |task, review| Facts {
                    task,
                    review: Some(review),
                    report: 0,
                    returned: None,
                };
                let held = facts(TaskFact::Reported, TaskFact::Held);
                assert!(matches!(
                    r.advance(&mut run, held, &mut used, NOW),
                    Action::Wait { .. }
                ));
                let mut early = None;
                assert_eq!(
                    r.advance_noting(&mut run, facts(seen, review), &mut used, NOW, &mut early),
                    Action::End(end),
                    "{review:?} {seen:?}"
                );
                assert_eq!(early, Some(Early::Unreviewed(fact)));
            }
        }
    }

    /// t-15675 (E2): a review whose agent left it goes to the give before it again, three times, and then to the leader; one given back
    /// with a reason goes to the leader at once.
    #[test]
    fn a_review_left_by_its_agent_is_given_again_three_times_and_then_the_leader_is_told() {
        let flow = template();
        let r = with_review(&flow);
        let reviewing = |review| Facts {
            task: TaskFact::Reported,
            review: Some(review),
            report: 0,
            returned: None,
        };
        let mut used = FlowUse::default();
        let mut run = at_the_check(&r, &mut used);
        assert!(r.check_result(&mut run, ID, true, None, &mut used));
        r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW);
        r.complete(&mut run, done_given(Holder::Review), &mut used, NOW);
        r.advance(&mut run, reviewing(TaskFact::Held), &mut used, NOW);
        let mut refused = run.clone();
        assert_eq!(
            r.advance(&mut refused, reviewing(TaskFact::GivenBack), &mut used, NOW),
            Action::BlockAndTell
        );
        for _ in 0..REVIEW_RETRIES {
            let shown = review_retry_step(&flow, &run).unwrap();
            assert_eq!(
                r.advance(&mut run, reviewing(TaskFact::Left), &mut used, NOW),
                give("reviewer", GiveTarget::Review, None)
            );
            assert_eq!(run.step, shown);
            r.complete(&mut run, done_given(Holder::Review), &mut used, NOW);
            r.advance(&mut run, reviewing(TaskFact::Held), &mut used, NOW);
        }
        assert_eq!(review_retry_step(&flow, &run), None);
        assert_eq!(
            r.advance(&mut run, reviewing(TaskFact::Left), &mut used, NOW),
            Action::BlockAndTell
        );
        assert_eq!(run.loop_count, 0, "no work went back");
    }

    /// t-15712: a check whose answer never comes ends as lost, five minutes after its own limit, and is sent again when the owner says so.
    #[test]
    fn a_check_nobody_answers_is_lost_after_its_time() {
        let flow = template();
        let r = with_review(&flow);
        let mut used = FlowUse::default();
        let mut run = at_the_check(&r, &mut used);
        let until = NOW + 600_000 + CHECK_OVERDUE_MS;
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, until - 1),
            Action::Wait {
                until_ms: Some(until)
            }
        );
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, until),
            Action::Paused(Pause::CheckLost)
        );
        assert!(
            !r.check_result(&mut run, ID, true, None, &mut used),
            "too late"
        );
        r.resume(&mut run);
        assert!(matches!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, until),
            Action::Check { .. }
        ));
    }

    /// t-17325: the mark of a card the person put in To do stands under no way the flow draws: also a run that stands at a `branch` (its steps
    /// were spent there) still has every way back that the branch draws.
    #[test]
    fn a_card_put_in_to_do_uses_up_no_way_back() {
        let flow = template();
        for at in 0..flow.steps.len() {
            let mut run = with_review(&flow).start(&mut FlowUse::default());
            run.step = at;
            assert!(run.put_in_to_do() && run.told_to_do());
            assert!(!run.put_in_to_do(), "told once");
            let r = with_review(&flow);
            let used: Vec<_> = run
                .loops
                .keys()
                .filter(|(s, k)| r.edge(*s, *k).is_some())
                .collect();
            assert!(used.is_empty(), "at {}: {used:?}", flow.steps[at].id);
        }
    }

    /// Amendment G decision 5: with several cards out a check that did not begin gives back its own place in the hour, not the last one's.
    #[test]
    fn a_check_that_did_not_begin_gives_back_its_own_count() {
        let flow = template();
        let mut run = with_review(&flow).start(&mut FlowUse::default());
        run.phase = Phase::CheckSent {
            run_id: ID,
            at_ms: 10,
        };
        let mut used = FlowUse {
            checks: vec![5, 10, 20],
            ..Default::default()
        };
        run.check_not_begun(&mut used);
        assert_eq!((run.phase, used.checks), (Phase::At, vec![5, 20]));
    }

    /// t-15681: enabled again with its card open and refused by nobody, the run gives the card again; at any other place it stands still.
    #[test]
    fn a_run_enabled_again_gives_an_untaken_card_again() {
        let flow = template();
        let r = with_review(&flow);
        let mut used = FlowUse::default();
        let mut run = at_the_developers_wait(&r, &mut used);
        let loops = run.loops.clone();
        assert!(give_again(&flow, &mut run));
        assert_eq!(step_id(&flow, &run), "give-developer");
        assert_eq!(run.loops, loops);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Open), &mut used, NOW),
            give("developer", GiveTarget::Task { reopen: false }, None)
        );
        let stood = run.clone();
        assert!(!give_again(&flow, &mut run), "not at a wait");
        assert_eq!(run, stood);
    }

    /// t-15681: the flow was stopped in the moment between its give and the wait. The run still stands at the give, and gives again.
    #[test]
    fn a_run_stopped_right_after_its_give_gives_again_too() {
        let flow = template();
        let r = with_review(&flow);
        let mut used = FlowUse::default();
        let mut run = r.start(&mut used);
        r.advance(&mut run, task(TaskFact::Open), &mut used, NOW);
        r.complete(&mut run, done_given(Holder::Task), &mut used, NOW);
        assert!(matches!(run.phase, Phase::Given { .. }));
        assert!(give_again(&flow, &mut run));
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Open), &mut used, NOW),
            give("developer", GiveTarget::Task { reopen: false }, None)
        );
    }

    /// t-15681: the report and the time running out lead to the same check. The person returned the work before the run read the report:
    /// that decision is taken at once, and no check is made for work that is sent back.
    #[test]
    fn a_return_seen_at_a_wait_skips_the_check_its_timeout_leads_to_as_well() {
        for late in ["tests", "tell"] {
            let tell = "[[steps]]\nid = \"tell\"\nkind = \"message\"\nto = \"leader\"\ntext = \"late\"\nnext = \"tests\"\n";
            let tell = if late == "tell" { tell } else { "" };
            let src = format!(
                r#"format = 1
name = "f"
slots = ["d"]

[[steps]]
id = "take"
kind = "take"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "d"
next = "wait"

[[steps]]
id = "wait"
kind = "wait"
for = "reported"
seconds = 600
timeout = "{late}"
next = "tests"

{tell}
[[steps]]
id = "tests"
kind = "check"
argv = ["true"]
next = "br"

[[steps]]
id = "br"
kind = "branch"
if_true = "ask"
if_false = "take"

[[steps]]
id = "ask"
kind = "ask"
for = "review"
next = "take"
returned = "fix"

[[steps]]
id = "fix"
kind = "give"
slot = "d"
next = "take"
"#
            );
            let flow = parse(src.as_bytes()).unwrap();
            let r = with_review(&flow);
            let mut used = FlowUse::default();
            let mut run = r.start(&mut used);
            r.advance(&mut run, task(TaskFact::Open), &mut used, NOW);
            r.complete(&mut run, done_given(Holder::Task), &mut used, NOW);
            r.advance(&mut run, task(TaskFact::Held), &mut used, NOW);
            assert_eq!(
                r.advance(&mut run, task(TaskFact::ReviewReturned), &mut used, NOW),
                give("d", GiveTarget::Task { reopen: false }, None),
                "timeout to {late}"
            );
            assert_eq!(step_id(&flow, &run), "fix");
            assert!(used.checks.is_empty());
        }
    }

    /// t-17882: a failed check sent the work back and its card is open again. Only a board that says the person returned it sends the run
    /// their way: on one that cannot say, or that says nobody did, the card is open because of that no, and the give is made.
    #[test]
    fn only_a_return_the_board_names_goes_before_the_give_a_no_led_to() {
        let src = r#"format = 1
name = "f"
slots = ["d", "e"]

[[steps]]
id = "take"
kind = "take"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "d"
next = "wait"

[[steps]]
id = "wait"
kind = "wait"
for = "reported"
next = "tests"

[[steps]]
id = "tests"
kind = "check"
argv = ["true"]
next = "br"

[[steps]]
id = "br"
kind = "branch"
if_true = "ask"
if_false = { to = "give", max = 2 }

[[steps]]
id = "ask"
kind = "ask"
for = "review"
next = "take"
returned = "other"

[[steps]]
id = "other"
kind = "give"
slot = "e"
next = "take"
"#;
        let flow = parse(src.as_bytes()).unwrap();
        let r = Runner {
            sends_reported_back: false,
            takes_report_back: true,
            ..runner(&flow)
        };
        for (returned, slot) in [(None, "d"), (Some(false), "d"), (Some(true), "e")] {
            let mut used = FlowUse::default();
            let mut run = r.start(&mut used);
            r.advance(&mut run, task(TaskFact::Open), &mut used, NOW);
            r.complete(&mut run, done_given(Holder::Task), &mut used, NOW);
            r.advance(&mut run, task(TaskFact::Held), &mut used, NOW);
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW);
            r.complete(&mut run, Done::CheckSent { run_id: ID }, &mut used, NOW);
            run.report = 3;
            assert!(r.check_result(&mut run, ID, false, None, &mut used));
            let open = Facts {
                returned,
                ..task(TaskFact::Open)
            };
            let action = r.advance(&mut run, open, &mut used, NOW);
            assert!(
                matches!(&action, Action::Give { slot: to, .. } if to == slot),
                "{returned:?}: {action:?}"
            );
        }
    }

    /// t-17882: the flow asks the person after a failed check, and they return the work: that word is read once, at the step that asks, and the
    /// give it leads to is made.
    #[test]
    fn a_return_asked_for_after_a_failed_check_is_read_once() {
        for asks in [
            r#"kind = "ask"
for = "review"
next = "take"
returned = { to = "give", max = 2 }"#,
            r#"kind = "wait"
for = "review_decided"
next = { to = "give", max = 2 }"#,
        ] {
            let src = format!(
                r#"format = 1
name = "f"
slots = ["d"]

[[steps]]
id = "take"
kind = "take"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "d"
next = "wait"

[[steps]]
id = "wait"
kind = "wait"
for = "reported"
next = "tests"

[[steps]]
id = "tests"
kind = "check"
argv = ["true"]
next = "br"

[[steps]]
id = "br"
kind = "branch"
if_true = "take"
if_false = "ask"

[[steps]]
id = "ask"
{asks}
"#
            );
            let flow = parse(src.as_bytes()).unwrap();
            let r = Runner {
                sends_reported_back: false,
                takes_report_back: true,
                ..runner(&flow)
            };
            let mut used = FlowUse::default();
            let mut run = r.start(&mut used);
            r.advance(&mut run, task(TaskFact::Open), &mut used, NOW);
            r.complete(&mut run, done_given(Holder::Task), &mut used, NOW);
            r.advance(&mut run, task(TaskFact::Held), &mut used, NOW);
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW);
            r.complete(&mut run, Done::CheckSent { run_id: ID }, &mut used, NOW);
            run.report = 3;
            assert!(r.check_result(&mut run, ID, false, None, &mut used));
            assert!(run.refused);
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW);
            let returned = Facts {
                returned: Some(true),
                ..task(TaskFact::ReviewReturned)
            };
            let action = r.advance(&mut run, returned, &mut used, NOW);
            assert!(matches!(action, Action::Give { .. }), "{asks}: {action:?}");
        }
    }

    /// t-15681: the step that asks for the decision is ahead, but the branch on the way to it stands earlier in the text.
    #[test]
    fn a_decision_made_early_finds_its_step_through_a_branch_that_stands_earlier() {
        let src = r#"format = 1
name = "f"
slots = ["d"]

[[steps]]
id = "take"
kind = "take"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "d"
next = "wait"

[[steps]]
id = "wait"
kind = "wait"
for = "reported"
next = "check"

[[steps]]
id = "br"
kind = "branch"
if_true = "ask"
if_false = "take"

[[steps]]
id = "check"
kind = "check"
argv = ["true"]
next = { to = "br", max = 2 }

[[steps]]
id = "ask"
kind = "ask"
for = "review"
next = "yes"
returned = "no"

[[steps]]
id = "yes"
kind = "message"
to = "leader"
text = "yes"
next = "take"

[[steps]]
id = "no"
kind = "message"
to = "leader"
text = "no"
next = "take"
"#;
        let flow = parse(src.as_bytes()).unwrap();
        let r = with_review(&flow);
        for (fact, says) in [
            (TaskFact::ReviewReturned, "no"),
            (TaskFact::ReviewAccepted, "yes"),
        ] {
            let mut used = FlowUse::default();
            let mut run = r.start(&mut used);
            r.advance(&mut run, task(TaskFact::Open), &mut used, NOW);
            r.complete(&mut run, done_given(Holder::Task), &mut used, NOW);
            r.advance(&mut run, task(TaskFact::Held), &mut used, NOW);
            let action = r.advance(&mut run, task(fact), &mut used, NOW);
            assert!(
                matches!(&action, Action::Message { text, .. } if text == says),
                "{fact:?}: {action:?}"
            );
        }
    }

    /// t-15675 (E5): a wait for a give-back whose card is reported tells the leader; a wait for the person's decision runs only where a
    /// person can decide.
    #[test]
    fn a_wait_that_nothing_can_end_is_told_or_refused() {
        let flow = waiting_flow("for = \"given_back\"\nnext = \"tell\"");
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = r.start(&mut used);
        r.advance(&mut run, task(TaskFact::Open), &mut used, NOW);
        r.complete(&mut run, done_given(Holder::Task), &mut used, NOW);
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW),
            Action::BlockAndTell
        );
        let flow = waiting_flow("for = \"review_decided\"\nnext = \"tell\"");
        assert_eq!(runnable(&flow, true), Ok(()));
        assert!(matches!(
            runnable(&flow, false),
            Err(Unrunnable::ReviewOff { .. })
        ));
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
                report: 0,
                returned: None,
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
                report: 0,
                returned: None,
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
        run.phase = Phase::Given {
            claim_revision: 1,
            at_ms: 5,
        };
        run.given_to = Holder::Task;
        run.record_claim_revision(7);
        assert_eq!(run.task_claim_revision, Some(7));
        run.given_to = Holder::Review;
        run.record_claim_revision(8);
        assert_eq!(run.task_claim_revision, Some(7));
        assert_eq!(
            run.phase,
            Phase::Given {
                claim_revision: 8,
                at_ms: 5
            }
        );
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
            Action::Wait {
                until_ms: Some(NOW + 600_000 + CHECK_OVERDUE_MS)
            }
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

    /// F519188: a give a failed check sent the work back to, at a step only reached after the report, whose prompt never reached its
    /// agent (t-15701) or whose flow was enabled again before it did, at the give or at its own wait (t-15681), stands at that give
    /// again: the open card is given once more, never read as the person's return.
    #[test]
    fn a_sent_back_give_that_never_arrived_is_given_again_not_read_as_returned() {
        let flow = parse(
            br#"format = 1
name = "fix-give"
slots = ["developer"]

[[steps]]
id = "take"
kind = "take"
column = "todo"
next = "give-dev"

[[steps]]
id = "give-fix"
kind = "give"
slot = "developer"
next = "wait-fix"

[[steps]]
id = "wait-fix"
kind = "wait"
for = "reported"
next = "tests"

[[steps]]
id = "give-dev"
kind = "give"
slot = "developer"
next = "wait-dev"

[[steps]]
id = "wait-dev"
kind = "wait"
for = "reported"
next = "tests"

[[steps]]
id = "tests"
kind = "check"
argv = ["true"]
next = "tests-passed"

[[steps]]
id = "tests-passed"
kind = "branch"
if_true = "take"
if_false = { to = "give-fix", max = 3, note = "The check failed.", tail = true }
"#,
        )
        .unwrap();
        let r = runner(&flow);
        let fix = flow.steps.iter().position(|s| s.id == "give-fix").unwrap();
        let mut used = FlowUse::default();
        let mut run = r.start(&mut used);
        r.advance(&mut run, task(TaskFact::Open), &mut used, 1);
        r.complete(&mut run, done_given(Holder::Task), &mut used, 1);
        r.advance(&mut run, task(TaskFact::Held), &mut used, 2);
        assert!(matches!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, 3),
            Action::Check { .. }
        ));
        r.complete(&mut run, Done::CheckSent { run_id: [7; 16] }, &mut used, 3);
        assert!(r.check_result(&mut run, [7; 16], false, Some("2 failed".into()), &mut used));
        let note = Note {
            text: Some("The check failed.".into()),
            tail: Some("2 failed".into()),
        };
        assert_eq!(
            r.advance(&mut run, task(TaskFact::Reported), &mut used, 4),
            give(
                "developer",
                GiveTarget::Task { reopen: true },
                Some(note.clone())
            )
        );
        r.complete(&mut run, done_given(Holder::Task), &mut used, 4);
        let undelivered = {
            let mut run = run.clone();
            assert!(run.undelivered(&flow, fix, true, true));
            run
        };
        let enabled_at_give = {
            let mut run = run.clone();
            assert!(give_again(&flow, &mut run));
            run
        };
        let enabled_at_wait = {
            let mut run = run.clone();
            r.advance(&mut run, task(TaskFact::Held), &mut used.clone(), 5);
            assert!(matches!(run.phase, Phase::Waiting { .. }));
            assert!(give_again(&flow, &mut run));
            run
        };
        let mut wrong = Vec::new();
        for (way, run) in [
            ("undelivered", undelivered),
            ("enabled again at the give", enabled_at_give),
            ("enabled again at its wait", enabled_at_wait),
        ] {
            for fact in [TaskFact::Open, TaskFact::GivenBack] {
                let mut run = run.clone();
                let action = r.advance(&mut run, task(fact), &mut used.clone(), 6);
                if action
                    != give(
                        "developer",
                        GiveTarget::Task { reopen: false },
                        Some(note.clone()),
                    )
                    || run.step != fix
                {
                    wrong.push(format!("{way}, {fact:?}: {action:?}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// t-16992: a give made again says only what its own last edge said: nothing at the first give, and nothing when the work also came back
    /// along an edge without a note, which may have been the last one.
    #[test]
    fn a_give_made_again_never_says_what_another_edge_said() {
        let flow = parse(
            br#"format = 1
name = "two-ways"
slots = ["developer"]

[[steps]]
id = "take"
kind = "take"
column = "todo"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "developer"
next = "wait"

[[steps]]
id = "wait"
kind = "wait"
for = "reported"
next = "tests"
given_back = { to = "give", max = 2 }

[[steps]]
id = "tests"
kind = "check"
argv = ["true"]
next = "passed"

[[steps]]
id = "passed"
kind = "branch"
if_true = "take"
if_false = { to = "give", max = 3, note = "The check failed." }
"#,
        )
        .unwrap();
        let r = runner(&flow);
        let mut used = FlowUse::default();
        let mut run = r.start(&mut used);
        let given = |run: &mut RunState, used: &mut FlowUse, fact| {
            r.advance(run, task(fact), used, 1);
            r.complete(run, done_given(Holder::Task), used, 1);
            r.advance(run, task(TaskFact::Held), used, 1);
            let mut again = run.clone();
            assert!(give_again(&flow, &mut again));
            again.carried.and_then(|n| n.text)
        };
        assert_eq!(given(&mut run, &mut used, TaskFact::Open), None, "first");
        r.advance(&mut run, task(TaskFact::Reported), &mut used, 2);
        r.complete(&mut run, Done::CheckSent { run_id: ID }, &mut used, 2);
        assert!(r.check_result(&mut run, ID, false, None, &mut used));
        assert_eq!(
            given(&mut run, &mut used, TaskFact::Reported).as_deref(),
            Some("The check failed.")
        );
        r.advance(&mut run, task(TaskFact::GivenBack), &mut used, 3);
        assert_eq!(
            given(&mut run, &mut used, TaskFact::GivenBack),
            None,
            "given back since"
        );
    }

    mod told_and_given;
}
