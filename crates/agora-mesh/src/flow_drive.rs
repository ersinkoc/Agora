//! ADR-0169 (t-6269 S3d-2a): one step of a flow's run, decided from a board as it was committed, the same for a machine's own board and
//! for the hub's shared one. [`decide`] reads the flow, the owner's statement, the run kept with the board ([`FlowRuntime`]) and the
//! board's cards ([`Mesh`]), asks the pure runner ([`agora_core::flow_run::Runner`]) what comes next and says what to do: nothing yet,
//! write the run (with a card set aside in the same commit, and notices to send after it), make a review task, give a card, or send a
//! check. It holds no lock, writes nothing and sends nothing: the board's owner commits what it decided, under its own locks, and
//! checks before each step that the flow still runs there (the machine's policy, the owner's device).
//!
//! Facts are read from the committed board, never from events or from what an agent wrote, so a restart misses none.

use std::collections::BTreeSet;

use agora_core::flow::{AskFor, Flow, Kind, MessageTo, MoveColumn, TakeColumn, WaitFor};
use agora_core::flow_run::{
    Action, Budget, Done, Early, EndWhy, Facts, FlowUse, GiveTarget, Holder, Idle, Note, Pause,
    Phase, RunState, Runner, TaskFact,
};
use agora_core::team::{AgentIdentity, Role, TeamState};
use agora_core::{AgentId, NodeId, RunId};
use agora_protocol::v1::{self, flow_role_binding::To, FlowState, TaskFlowRunState};

use crate::broker::{Mesh, TaskStatus};
use crate::flow_runs::FlowRuns;
use crate::flow_word::StepWord;

/// The reason a flow's Blocked carries (fixed text: the window shows it as the flow's, ADR-0169).
pub const BLOCKED_REASON: &str = "blocked";
/// The leader's notice when the flow blocks a card (a loop used up, or a card given back with nowhere set to go).
const BLOCKED_NOTICE: &str = "The flow set this task aside and stopped working on it. If its agent gave it back, the reason is on the card. The flow takes it \
     again only when the person moves it to To do: ";
/// t-15675: the same when the work was reported, so its card stays where it is: why the flow stopped, by what the run last met.
const REVIEW_LOST_NOTICE: &str =
    "No reviewer finished the review of this task, so the flow stopped working on it. Its card stays where it is: ";
const NO_WAY_ON_NOTICE: &str =
    "The flow has no way on for this task, so it stopped working on it. Its card stays where it is, for the person to decide: ";
/// t-15894: the same when a reviewer did finish, and sent the work back.
const REVIEW_BACK_NOTICE: &str =
    "A reviewer sent the work on this task back, and the flow has no step for that, so it stopped working on it. The reason is on the \
     review task. Its card stays where it is, for the person to decide: ";
/// t-15681: the agent that held the flow's task handed it to one the flow would not have given it to: the flow is not its task's any more.
const HANDED_ON_NOTICE: &str =
    "This task was handed to an agent outside the flow, so the flow stopped working on it. Nothing it still had to do will happen by itself: ";
/// t-17137: the person took the flow's review card back, marked it done or deleted it.
const REVIEW_WITHDRAWN_NOTICE: &str =
    "The person took over the review of this task, so the flow asks no reviewer for it. The work waits for the person's own decision: ";
/// t-15713: the owner confirmed the flow with fresh pins that do not name the agent of this task.
const NOT_CONFIRMED_NOTICE: &str =
    "The flow was confirmed without the agent that has this task, so the flow stopped working on it. It stays with its agent: ";
/// S3d-3b-2: what a shared project's flow tells its leader when every agent it could give `task` to has its plan limit nearly used.
const SPENT_NOTICE: &str =
    "The flow is waiting to give a task, because every agent it could give it to has its plan limit nearly used. It goes on by itself when \
     one of them has room again: ";

/// t-15895: what the leader hears of a review of `task` that `reviewer` has for [`agora_core::flow_run::LATE_REVIEW_MS`].
fn late_review_notice(task: &str, review: &str, reviewer: &AgentId) -> String {
    let reviewer = reviewer.as_str();
    format!(
        "The review of a task has been with {reviewer} for two hours and is not reported (review task {review}). The flow goes on waiting, \
         and this is said once. Ask {reviewer} whether it can finish the review. If it cannot, the person can decide \
         about the work without it: {task}"
    )
}

/// The posts to `project`'s leader about a `task` whose run ended [`StepWord::AgentNotConfirmed`].
pub fn not_confirmed_notices(
    team: &TeamState,
    statement: &v1::FlowStatement,
    reach: Reach<'_>,
    task: &str,
) -> Vec<Notice> {
    recipients(team, statement, &MessageTo::Leader, reach)
        .into_iter()
        .map(|i| Notice {
            to: i.agent,
            node: i.node,
            flow: statement.name.clone(),
            task: Some(task.to_string()),
            text: format!("{NOT_CONFIRMED_NOTICE}{task}"),
        })
        .collect()
}

/// The flow's post to the leader about `task` whose give waits on plan limits (S3d-3b-2), with the flow's other posts' words.
pub fn spent_notice(task: &str) -> String {
    format!("{SPENT_NOTICE}{task}")
}

/// ADR-0169 Amendment E decision 6: why a run waits as refused, when the board knows more than that. The first three are a machine's own words
/// (`flow.check_refused` `reason`); the others are what the board's writer found out (t-17556).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckRefusal {
    Confinement,
    Checkout,
    Start,
    /// The machine of a check never took the flow, however often it was asked.
    Untaken,
    /// The agent's machine no longer lets the flow give it work.
    NotAllowed,
    /// The agent's machine did not take work back from Review: most likely one of an earlier release.
    Earlier,
    /// The check ran past its time and was ended.
    Timeout,
}

impl CheckRefusal {
    pub const ALL: [Self; 7] = [
        Self::Confinement,
        Self::Checkout,
        Self::Start,
        Self::Untaken,
        Self::NotAllowed,
        Self::Earlier,
        Self::Timeout,
    ];

    /// The word on the card (`TaskFlowRun.paused_why`), and the machine's own.
    pub fn word(self) -> &'static str {
        match self {
            Self::Confinement => "confinement",
            Self::Checkout => "checkout",
            Self::Start => "start",
            Self::Untaken => "untaken",
            Self::NotAllowed => "not_allowed",
            Self::Earlier => "earlier",
            Self::Timeout => "timeout",
        }
    }

    /// The reason a board stored; `None` for any other word, as an earlier release has for one it does not know.
    pub fn of(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.word() == word)
    }

    /// The reason a machine gave for not running a check; `None` for any other word: its text is never carried on, and it does not say for
    /// the board what only the board can know.
    fn said_by_machine(word: &str) -> Option<Self> {
        Self::of(word).filter(|r| matches!(r, Self::Confinement | Self::Checkout | Self::Start))
    }
}

/// What a project's flow has done since it was enabled, as its board keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowRuntime {
    /// The flow this is for (the team's [`agora_core::team::KeptFlow::sha256`]).
    pub sha256: [u8; 32],
    pub state: FlowState,
    pub used: FlowUse,
    /// The task the flow has in hand, if any (one at a time, ADR-0169 phase a).
    pub task: Option<String>,
    /// That task's run (t-6003 S3b-3a): its step, phase, loops and notes.
    pub run: Option<RunState>,
    /// The agent the flow last gave the task (or its review task) to: held by another, the task left the run.
    pub given_agent: Option<String>,
    /// t-6003 Q7(a): the review task the flow made for the task in hand.
    pub review_task: Option<String>,
    /// t-6653 (ADR-0169 decision 7): the tasks whose run the owner stopped under this flow, newest last, at most [`MAX_STOPPED`]. A
    /// `take` passes over them, so a card stopped while still open is not taken again by the same flow until the person puts it in To do
    /// ([`Self::take_again`]).
    pub stopped: Vec<String>,
    /// Amendment E decision 6: while the run is paused over a check its machine refused, the reason when it gave one the card can say.
    /// Never in the stored run, which an older release refuses with a field it does not know: a board keeps it beside.
    pub refused_why: Option<CheckRefusal>,
}

const REFUSED: &str = " refused";
const AFTER: &str = " after ";

/// The most stopped tasks a flow's run keeps ([`FlowRuntime::stopped`]); the oldest goes first.
pub const MAX_STOPPED: usize = 64;

/// What the owner's Stop of one task's run ended ([`FlowRuntime::stop_task`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoppedRun {
    /// The task in hand.
    pub task: String,
    /// The review task the flow made for it, if any.
    pub review_task: Option<String>,
    /// The step the run stood at, and how many times it went back.
    pub step: usize,
    pub went_back: u32,
}

/// Whose work a run's check looks at ([`FlowRuntime::checks_work_of`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksWork<'a> {
    /// The task, given under this claim (`None`: the board kept no number for it).
    Task {
        agent: &'a str,
        claim_revision: Option<u64>,
    },
    /// Its review task, which only this run gives.
    Review { agent: &'a str },
}

impl FlowRuntime {
    /// Amendment F: what the run knows of the report it went on from, for the board to keep beside the stored run, which an older release
    /// refuses with a field it does not know: its number, with ` refused` behind it once a check or the reviewer said no, and ` after ` and
    /// the number of the report the card had when it was given last ([`RunState::seen`]). `None` for a run that knows of none.
    pub fn said_of_report(&self) -> Option<String> {
        let run = self
            .run
            .as_ref()
            .filter(|run| run.report != 0 || run.seen != 0)?;
        let word = if run.refused { REFUSED } else { "" };
        let seen = match run.seen {
            0 => String::new(),
            seen => format!("{AFTER}{seen}"),
        };
        Some(format!("{}{word}{seen}", run.report))
    }

    /// Puts [`Self::said_of_report`] back on the run read with it. One that is not such a text is no word: the card is then not taken back.
    pub fn read_of_report(&mut self, said: &str) {
        let (said, seen) = match said.split_once(AFTER) {
            Some((said, seen)) => (said, seen.parse()),
            None => (said, Ok(0)),
        };
        let (number, refused) = match said.strip_suffix(REFUSED) {
            Some(number) => (number, true),
            None => (said, false),
        };
        if let (Some(run), Ok(number), Ok(seen)) = (self.run.as_mut(), number.parse(), seen) {
            (run.report, run.refused, run.seen) = (number, refused, seen);
        }
    }

    /// A flow just enabled: nothing used, no task in hand.
    pub fn enabled(sha256: [u8; 32]) -> Self {
        Self {
            sha256,
            state: FlowState::Enabled,
            used: FlowUse::default(),
            task: None,
            run: None,
            given_agent: None,
            review_task: None,
            stopped: Vec::new(),
            refused_why: None,
        }
    }

    /// t-6653 (ADR-0169 decision 7): the owner's Stop of the run of `task`, the task in hand or the review task the flow made for it.
    /// The run ends: the flow holds no task, and both are kept in [`Self::stopped`] so its next `take` passes over them. `None` when
    /// the flow holds no such run. The cards are left as they stand (one given stays with its agent); the writer takes back the gives not
    /// typed yet and ends a check out for it.
    pub fn stop_task(&mut self, task: &str) -> Option<StoppedRun> {
        let held = self.task.clone()?;
        if held != task && self.review_task.as_deref() != Some(task) {
            return None;
        }
        let run = self.run.take();
        let review_task = self.review_task.take();
        self.task = None;
        self.given_agent = None;
        self.refused_why = None;
        for id in std::iter::once(held.clone()).chain(review_task.clone()) {
            if !self.stopped.contains(&id) {
                if self.stopped.len() == MAX_STOPPED {
                    self.stopped.remove(0);
                }
                self.stopped.push(id);
            }
        }
        Some(StoppedRun {
            task: held,
            review_task,
            step: run.as_ref().map_or(0, |r| r.step),
            went_back: run.as_ref().map_or(0, |r| r.loop_count),
        })
    }

    /// t-15828: the person put the card `task` in To do: a run of it that was ended before no longer keeps the flow's `take` from it.
    /// t-17210: and a run that has it in hand reads that as the person's newest word. Whether anything changed.
    pub fn take_again(&mut self, task: &str) -> bool {
        let before = self.stopped.len();
        self.stopped.retain(|id| id != task);
        let mut run = self.run.as_mut();
        let run = run.as_mut().filter(|_| self.task.as_deref() == Some(task));
        let told = run.is_some_and(|run| run.put_in_to_do());
        self.stopped.len() != before || told
    }
}

/// t-15828: the card a person's `edit` puts in To do ([`FlowRuntime::take_again`]); `None` for any other edit.
pub fn put_in_to_do(edit: &v1::board_edit::Edit) -> Option<&str> {
    use v1::board_edit::Edit;
    let (task, stage) = match edit {
        Edit::Change(change) => (&change.task_id, change.stage?),
        Edit::Reopen(reopen) => (&reopen.task_id, reopen.stage),
        _ => return None,
    };
    (stage == v1::TaskStage::Todo as i32).then_some(task.as_str())
}

impl FlowRuntime {
    /// ADR-0169 decision 5: the run of a flow just enabled. The same flow enabled again (`same`, what it did before) keeps the task in
    /// hand and where the next take starts, and its paused run goes on (t-6003 Q4), with a fresh budget of tasks and steps; the checks of the
    /// last hour still count, as "in an hour" says (t-15681). Another one starts afresh.
    pub fn enabled_again(sha256: [u8; 32], same: Option<&FlowRuntime>) -> Self {
        let mut runtime = Self::enabled(sha256);
        if let Some(old) = same {
            runtime.used.next_take = old.used.next_take;
            runtime.used.checks = old.used.checks.clone();
            runtime.task = old.task.clone();
            runtime.run = old.run.clone().map(|mut run| {
                run.resume();
                run
            });
            runtime.given_agent = old.given_agent.clone();
            runtime.review_task = old.review_task.clone();
            runtime.stopped = old.stopped.clone();
        }
        runtime
    }

    /// t-15713 (ADR-0185): the owner confirmed the pinned flow, kept as `old`, with the fresh pins of `new`. Whether its run may go on: the
    /// agent that holds or reported the card its run is at is still the one named for each part it had, or nobody has that card. An
    /// agent the new pins do not name takes no step of the flow, with what it did before or after them.
    pub fn confirmed_by(
        &self,
        old: &v1::FlowStatement,
        new: &v1::FlowStatement,
        team: &TeamState,
        reach: Reach<'_>,
        mesh: &Mesh,
        project: &str,
    ) -> bool {
        let (Some(run), Some(task), Some(given)) = (&self.run, &self.task, &self.given_agent)
        else {
            return true;
        };
        let card = match run.given_to {
            Holder::Task => Some(task),
            Holder::Review => self.review_task.as_ref(),
        };
        let open = card.is_some_and(|c| {
            mesh.board_task(project, c)
                .is_ok_and(|e| e.status == TaskStatus::Open)
        });
        if open {
            return true;
        }
        let has = |statement: &v1::FlowStatement, slot: &str| {
            slot_agents(team, statement, slot, reach)
                .iter()
                .any(|i| reach.board_id(i).as_str() == given)
        };
        let mut had = old
            .bindings
            .iter()
            .map(|b| b.slot.as_str())
            .filter(|slot| has(old, slot))
            .peekable();
        had.peek().is_some() && had.all(|slot| has(new, slot))
    }

    /// t-15960: the agent the run gave `task` to, while the run's check of that work is out: the run is not paused and `task` is the card
    /// (the task, or its review task) it last gave.
    pub fn checks_work_of(&self, task: &str) -> Option<ChecksWork<'_>> {
        let run = self.run.as_ref().filter(|r| {
            self.state == FlowState::Enabled
                && r.paused.is_none()
                && matches!(r.phase, Phase::CheckSent { .. })
        })?;
        let agent = self.given_agent.as_deref()?;
        match run.given_to {
            Holder::Task if self.task.as_deref() == Some(task) => Some(ChecksWork::Task {
                agent,
                claim_revision: run.task_claim_revision,
            }),
            Holder::Review if self.review_task.as_deref() == Some(task) => {
                Some(ChecksWork::Review { agent })
            }
            _ => None,
        }
    }

    /// t-15681: the same `flow` was enabled again, and the card its run waits for lies open on `mesh` with no reason: no agent said no to
    /// it (the give never reached one, or was taken back when the flow could not go on). The run gives it again, as the owner asks by
    /// enabling. A card the person returned meanwhile is a decision, read as one. So is one they took out of To do (t-16033): the flow
    /// took it from there, so it lets go of it and takes the next one.
    pub fn give_again(&mut self, flow: &Flow, mesh: &Mesh, project: &str) {
        let (Some(task), Some(run)) = (self.task.as_deref(), self.run.as_mut()) else {
            return;
        };
        let since_ms = match run.phase {
            Phase::Waiting { since_ms } => since_ms,
            // Stopped between the give and the wait. Where an earlier release stored the run, when the give was made is not known (0): a
            // card the person ever returned is not given again by itself then; it reads as given back, and the leader hears of it.
            Phase::Given { at_ms, .. } => at_ms,
            // Its give was taken back when its machine no longer allowed it (t-16033), or never went out: it stands at the give already.
            Phase::At => {
                if took_from_to_do(flow, &self.used) && put_back(mesh, project, task) {
                    self.let_go();
                }
                return;
            }
            _ => return,
        };
        if !left_without_a_word(mesh, project, task)
            || returned_since(mesh, project, task, since_ms)
        {
            return;
        }
        if took_from_to_do(flow, &self.used) && put_back(mesh, project, task) {
            self.let_go();
            return;
        }
        agora_core::flow_run::give_again(flow, run);
    }

    /// The flow holds no card any more, and its next `take` finds one.
    fn let_go(&mut self) {
        self.run = None;
        self.task = None;
        self.given_agent = None;
        self.review_task = None;
        self.refused_why = None;
    }

    /// t-15681: the machine slept or its clock was set ([`crate::flow_stand::Awake::parted`]): a run that waits for a card its agent holds
    /// waits that much longer. `None` when no wait counts now.
    pub fn slept(&self, parted_ms: i64, mesh: &Mesh, project: &str) -> Option<Self> {
        let mut after = self.clone();
        let run = after.run.as_mut().filter(|r| r.paused.is_none())?;
        let since = match &mut run.phase {
            Phase::Waiting { since_ms } => {
                let card = match run.given_to {
                    Holder::Task => self.task.as_deref()?,
                    Holder::Review => self.review_task.as_deref()?,
                };
                holder_of(mesh, project, card)?;
                since_ms
            }
            // A check's time counts the machine's hours awake too (t-14364), so its answer is not late for a sleep.
            Phase::CheckSent { at_ms, .. } => at_ms,
            _ => return None,
        };
        *since = since.saturating_add_signed(parted_ms);
        Some(after)
    }

    /// ADR-0169 decision 7: the flow's state moves (the owner's Stop, a spent budget, the expiry). Its run waits where it stands;
    /// enabling the same flow again goes on with it (t-6003 Q4).
    pub fn move_to(&mut self, state: FlowState) {
        self.state = state;
        if let Some(run) = self.run.as_mut().filter(|run| run.paused.is_none()) {
            run.paused = Some(match state {
                FlowState::Expired => Pause::Expired,
                FlowState::BudgetSpent => Pause::TasksSpent,
                _ => Pause::Stopped,
            });
        }
    }

    /// Amendment E decision 6: why the run is paused, as one word of `TaskFlowRun.paused_why`; empty when it is not. What stopped the whole
    /// flow is said before what its run waits for: that is what the person can change.
    pub fn paused_why(&self) -> &'static str {
        let paused = self.run.as_ref().and_then(|r| r.paused);
        match (self.state, paused) {
            (FlowState::Enabled, None) => "",
            (FlowState::Stopped, _) => "stopped",
            (FlowState::Expired, _) => "expired",
            (_, Some(why)) => match why {
                Pause::TasksSpent => "tasks",
                Pause::StepsSpent => "steps",
                Pause::ChecksSpent => "checks",
                Pause::Expired => "expired",
                Pause::CheckLost => "lost",
                Pause::Stopped => "stopped",
                Pause::Inconsistent => "inconsistent",
                Pause::Refused => self.refused_why.map_or("refused", CheckRefusal::word),
            },
            (FlowState::BudgetSpent, None) => "tasks",
            (_, None) => "",
        }
    }

    /// t-19353: only the card and the leader's clock see this give. The stored wait
    /// must still read a person's takeover, and spacing needs the last reviewer's name.
    pub(crate) fn review_give(
        &self,
        flow: &Flow,
        left: impl FnOnce(&str, &str) -> bool,
    ) -> Option<usize> {
        let run = self.run.as_ref()?;
        if self.state != FlowState::Enabled
            || run.paused.is_some()
            || self.given_agent.is_none()
            || run.given_to != Holder::Review
            || !matches!(run.phase, Phase::Waiting { .. })
            || !matches!(
                flow.steps.get(run.step)?.kind,
                Kind::Wait {
                    on: WaitFor::Reported,
                    ..
                }
            )
            || !left(self.review_task.as_deref()?, self.task.as_deref()?)
        {
            return None;
        }
        agora_core::flow_run::review_retry_step(flow, run)
    }

    /// t-6003 S3b-3c (ADR-0169 decision 7): what the card of the task in hand, and of the review task the flow made for it, shows.
    /// Tests use this to inspect the stored step. Board readers need [`Self::card_on_board`] to see a review awaiting reassignment.
    pub fn card(&self, statement: &v1::FlowStatement) -> v1::TaskFlowRun {
        self.card_on_board(statement, |_, _| false)
    }

    /// Show the retry give on both cards while a review has no holder.
    pub fn card_on_board(
        &self,
        statement: &v1::FlowStatement,
        left: impl FnOnce(&str, &str) -> bool,
    ) -> v1::TaskFlowRun {
        let run = self.run.as_ref();
        let flow = run.and_then(|_| agora_core::flow::parse(&statement.flow).ok());
        let step_id = run
            .zip(flow.as_ref())
            .and_then(|(r, flow)| {
                flow.steps
                    .get(self.review_give(flow, left).unwrap_or(r.step))
                    .map(|s| s.id.clone())
            })
            .unwrap_or_default();
        let state = match run {
            _ if self.state != FlowState::Enabled => TaskFlowRunState::Paused,
            Some(r) if r.paused.is_some() => TaskFlowRunState::Paused,
            Some(r) => match r.phase {
                Phase::Given { .. } | Phase::CheckSent { .. } | Phase::Blocking => {
                    TaskFlowRunState::Running
                }
                Phase::At | Phase::Waiting { .. } => TaskFlowRunState::Waiting,
                Phase::Ended(_) => TaskFlowRunState::Ended,
            },
            None => TaskFlowRunState::Waiting,
        };
        let words = run.map_or_else(CardNote::default, |r| {
            let tail = flow.as_ref().and_then(|flow| r.shown_tail(flow));
            CardNote::of(r.last_note.as_deref(), tail)
        });
        v1::TaskFlowRun {
            name: statement.name.clone(),
            flow_sha256: self.sha256.to_vec(),
            step_id,
            loop_count: run.map_or(0, |r| r.loop_count),
            last_note: words.both,
            state: state as i32,
            paused_why: if state == TaskFlowRunState::Paused {
                self.paused_why().to_string()
            } else {
                String::new()
            },
            note: words.note,
            check_output: words.output,
        }
    }
}

/// The most of a card's flow note (`TaskFlowRun.last_note`), and of its two parts together (`note`, `check_output`).
const MAX_CARD_NOTE: usize = 1024;

/// A card's flow note: the last edge's note and, when that edge keeps it for the next give, the check's output tail (untrusted, already
/// redacted by the node).
#[derive(Debug, Default, PartialEq, Eq)]
struct CardNote {
    /// The two in one text, a blank line between them, for a reader that knows no parts.
    both: String,
    /// Each part as `both` holds it (t-13522): a note may have blank lines of its own, so nobody can tell them apart there.
    note: String,
    output: String,
}

impl CardNote {
    /// At most [`MAX_CARD_NOTE`] bytes, cut on a character: the output gives way first.
    fn of(note: Option<&str>, tail: Option<&str>) -> Self {
        let cut = |text: &str, max: usize| text[..text.floor_char_boundary(max)].to_owned();
        let note = cut(note.unwrap_or_default(), MAX_CARD_NOTE);
        let Some(tail) = tail else {
            return Self {
                both: note.clone(),
                note,
                output: String::new(),
            };
        };
        let both = cut(&format!("{note}\n\n{tail}"), MAX_CARD_NOTE);
        let output = both.get(note.len() + 2..).unwrap_or_default().to_owned();
        Self { both, note, output }
    }
}

/// What a board's writer heard of the check its run sent.
#[derive(Debug, Clone, PartialEq)]
pub enum Checked {
    /// The check ran: its outcome, and its output's last part (untrusted, redacted by the machine) when there was any.
    Ran { outcome: bool, tail: Option<String> },
    /// The machine refused it, or it ran past its time there; with the reason when it is one a card can say.
    Refused(Option<CheckRefusal>),
    /// t-15712: the machine cannot run it now and may later: the run asks again after a while.
    NotNow,
    /// t-15829: the machine does not have the flow yet as it was just started: the run asks again soon, for a while.
    NotTaken,
    /// No answer will come (none in time, or the link to its machine went): as after a restart, the check is not sent again by itself.
    Lost,
}

impl Checked {
    /// A machine's refusal, by the reason of its `flow.check_refused` (`None` for any other refusal). `busy`: it runs another check of
    /// that agent.
    pub fn refused(reason: Option<&str>) -> Self {
        match reason {
            Some("busy") => Self::NotNow,
            reason => Self::Refused(reason.and_then(CheckRefusal::said_by_machine)),
        }
    }
}

/// Takes the answer to the check `run_id` into `rt`'s run, only while the flow runs and its run waits on that check, unpaused. A check
/// that ran moves the run along its branch, with the history entry of the check (`passed` or `failed`); a refused one pauses the run
/// (refused), and a lost one pauses it as a restart does ([`agora_core::flow_run::Pause::CheckLost`]). `None` when nothing waits on
/// it (the answer is dropped); else the history to record with the run, the same for a machine's own board and the hub's. `card` is the
/// run's card now: a person's Return since the check was sent decides the way, not the answer (t-17137).
#[allow(clippy::too_many_arguments)]
pub fn check_answered(
    rt: &mut FlowRuntime,
    flow: &Flow,
    statement: &v1::FlowStatement,
    expires_at_ms: u64,
    run_id: [u8; 16],
    answer: Checked,
    card: Option<&crate::broker::TaskEntry>,
    now_ms: u64,
) -> Option<Vec<Taken>> {
    if !waits_on_check(rt) {
        return None;
    }
    let task = rt.task.clone()?;
    let run = rt.run.as_mut()?;
    let Phase::CheckSent {
        run_id: sent,
        at_ms,
    } = run.phase
    else {
        return None;
    };
    if sent != run_id {
        return None;
    }
    let runner = || {
        let b = statement.budget.unwrap_or_default();
        Some(Runner {
            flow,
            budget: Budget::resolve(b.tasks, b.steps_per_task, b.checks_per_hour)?,
            expires_at_ms,
            sends_reported_back: false,
            takes_report_back: false,
        })
    };
    // A decision removes the holder of a report. The watch can therefore stop a
    // running check, or the final checkout check can refuse to start it.
    // The time limit can also arrive before the watch notices the decision.
    if matches!(
        answer,
        Checked::Lost | Checked::Refused(Some(CheckRefusal::Checkout | CheckRefusal::Timeout))
    ) {
        if let Some(card) = card.filter(|c| {
            c.review.as_ref().is_some_and(|r| {
                r.metadata.report_revision > run.seen
                    && r.metadata.decided_at_ms >= at_ms
                    && !r.metadata.reviewer_id.starts_with(Mesh::FLOW_DECIDER)
            })
        }) {
            let returned = returned_at(card, at_ms);
            let accepted = card.status == TaskStatus::Done
                && card
                    .review
                    .as_ref()
                    .is_some_and(|r| r.metadata.state() == v1::TaskReviewState::Accepted);
            if returned || accepted {
                let entry = Taken {
                    task,
                    step_id: flow.steps.get(run.step)?.id.clone(),
                    why: StepWord::DecidedBefore,
                    went_back: run.loop_count,
                };
                if returned {
                    runner()?.returned_while_checked(run, now_ms);
                } else {
                    runner()?.accepted_while_checked(run, now_ms);
                }
                return Some(vec![entry]);
            }
        }
    }
    match answer {
        Checked::Ran { outcome, tail } => {
            let runner = runner()?;
            let entry = Taken {
                task,
                step_id: flow.steps.get(run.step)?.id.clone(),
                why: if outcome {
                    StepWord::Passed
                } else {
                    StepWord::Failed
                },
                went_back: run.loop_count,
            };
            if card.is_some_and(|card| returned_at(card, at_ms)) {
                runner.returned_while_checked(run, now_ms);
                return Some(vec![entry]);
            }
            runner
                .check_result(run, run_id, outcome, tail, &mut rt.used)
                .then(|| vec![entry])
        }
        // Back at the check's step, so the owner's resume sends it again (t-6269).
        Checked::Refused(why) => {
            run.refuse_check();
            rt.refused_why = why;
            Some(Vec::new())
        }
        Checked::NotNow | Checked::NotTaken => {
            run.check_not_begun(&mut rt.used);
            Some(Vec::new())
        }
        Checked::Lost => {
            run.lose_check();
            Some(Vec::new())
        }
    }
}

/// Resolves a restored run still in [`Phase::CheckSent`] against its card and flow using
/// [`check_answered`] with [`Checked::Lost`]. A person's Accept or Return already stored on the
/// card decides the way (`StepWord::DecidedBefore`); otherwise the run pauses as
/// [`agora_core::flow_run::Pause::CheckLost`] just as `lose_check()` did before (t-18437).
pub fn settle_restored_check(
    rt: &mut FlowRuntime,
    statement: Option<(&v1::FlowStatement, &Flow, u64)>,
    card: Option<&crate::broker::TaskEntry>,
    now_ms: u64,
) -> Vec<Taken> {
    let Some(run) = rt.run.as_ref() else {
        return Vec::new();
    };
    let Phase::CheckSent { run_id, .. } = run.phase else {
        return Vec::new();
    };
    if let Some((stmt, flow, expires_at_ms)) = statement {
        if let Some(taken) = check_answered(
            rt,
            flow,
            stmt,
            expires_at_ms,
            run_id,
            Checked::Lost,
            card,
            now_ms,
        ) {
            return taken;
        }
    }
    if let Some(run) = rt.run.as_mut() {
        run.lose_check();
    }
    Vec::new()
}

/// Whether `rt`'s run waits on a check it sent.
pub fn waits_on_check(rt: &FlowRuntime) -> bool {
    rt.state == FlowState::Enabled
        && rt
            .run
            .as_ref()
            .is_some_and(|r| r.paused.is_none() && matches!(r.phase, Phase::CheckSent { .. }))
}

/// Where the team's agents a step names may run: on the board's own machine only (a machine's own board: agents of other machines are
/// told by their own node), or on any machine (the hub's shared board).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach<'a> {
    Machine(&'a str),
    Anywhere,
}

impl Reach<'_> {
    fn has(&self, i: &AgentIdentity) -> bool {
        match self {
            Self::Machine(node) => i.node.as_str() == *node,
            Self::Anywhere => true,
        }
    }

    /// t-6624: the id the board holds `i`'s cards by: its own agent id on a machine's own board, `node/agent` on the hub's shared
    /// board, which names its owners so.
    fn board_id(&self, i: &AgentIdentity) -> AgentId {
        match self {
            Self::Machine(_) => i.agent.clone(),
            Self::Anywhere => AgentId::new(format!("{}/{}", i.node.as_str(), i.agent.as_str())),
        }
    }
}

/// A notice to send once the step is committed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub to: AgentId,
    /// The machine the agent runs on (a node's own board tells its own agents only).
    pub node: NodeId,
    /// The flow's name, which the notice names.
    pub flow: String,
    /// The task whose state it tells, in the flow's own words: a newer one for that task takes its place. `None` for the owner's words, which
    /// are all said.
    pub task: Option<String>,
    pub text: String,
}

/// The flow a step is decided for, and the board it runs on.
pub struct StepIn<'a> {
    pub project: &'a str,
    pub flow: &'a Flow,
    pub statement: &'a v1::FlowStatement,
    /// The kept flow's hash and end.
    pub sha256: [u8; 32],
    pub expires_at_ms: u64,
    /// The board's team.
    pub team: &'a TeamState,
    /// Whether the board has Review (ADR-0163).
    pub review_on: bool,
    /// The writer matched the reported card to this run's original assignment, and nothing outside the board waits for that report.
    pub reopen_reported: bool,
    /// t-15681: the board's number for the claim that holds the task in hand now, or that it was reported under (t-15843), so a run
    /// follows its card to an agent of the same slot; `None` when nobody holds or reported it.
    pub claim_revision: Option<u64>,
    pub reach: Reach<'a>,
    pub now_ms: u64,
    /// ADR-0169 Amendment D (t-11088): the cards the runs of the project's flows hold, which this flow's `take` passes over (one task, one
    /// run); with one card at once, its own have none then.
    pub held_elsewhere: &'a [String],
    /// t-15895: how long the machine of the agent the run waits for could not be reached since the wait began, as far as the writer knows.
    pub away_ms: u64,
    /// Amendment G: whose hands are free, on a board with a flow that may have several cards at once. `None` with one card a flow: then a
    /// flow takes its card first and looks for a hand after.
    pub hands: Option<&'a Hands>,
}

/// Amendment G decisions 3 and 4: the agents of a project as its flows see them before one step, by their ids on the board.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hands {
    /// The other cards this flow has in hand.
    pub in_hand: usize,
    /// This flow's runs that wait for a hand.
    pub waits: Vec<WaitsFor>,
    /// Those with a card of one of the project's flows, as developer or as reviewer, also one on its way to them.
    pub carry: BTreeSet<String>,
    /// Those that run now and are not in a turn.
    pub free: BTreeSet<String>,
}

/// A run at a give that is not out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitsFor {
    pub slot: String,
    /// The review card it gives, which the agents that did the work may not have.
    pub review: Option<String>,
}

/// The most of `waits`, each the agents that may serve it, that find one of `free` each, without `but`.
fn served(waits: &[Vec<AgentId>], free: &[AgentId], but: Option<&AgentId>) -> usize {
    fn place(at: usize, may: &[Vec<usize>], by: &mut [Option<usize>], seen: &mut [bool]) -> bool {
        may[at].iter().any(|&agent| {
            let new = !std::mem::replace(&mut seen[agent], true);
            let found = new && by[agent].is_none_or(|other| place(other, may, by, seen));
            if found {
                by[agent] = Some(at);
            }
            found
        })
    }
    let may: Vec<Vec<usize>> = waits
        .iter()
        .map(|agents| {
            (0..free.len())
                .filter(|&i| Some(&free[i]) != but && agents.contains(&free[i]))
                .collect()
        })
        .collect();
    let mut by = vec![None; free.len()];
    (0..may.len())
        .filter(|&at| place(at, &may, &mut by, &mut vec![false; free.len()]))
        .count()
}

impl Hands {
    /// What the board in `mesh` says for a step of the flow `runs` (as `flow`): `all`, that one among them, are the project's flows in force,
    /// `on_the_way` the cards whose give is out and the agent each went to, `free` those that run and are not in a turn.
    pub fn of<'a>(
        mesh: &Mesh,
        project: &str,
        (runs, flow): (&FlowRuns, &Flow),
        all: impl IntoIterator<Item = &'a FlowRuns>,
        on_the_way: impl IntoIterator<Item = (String, String)>,
        free: BTreeSet<String>,
    ) -> Self {
        let (given, asked): (BTreeSet<String>, Vec<String>) = on_the_way.into_iter().unzip();
        let held = all.into_iter().flat_map(|runs| runs.held());
        let holders = held.filter_map(|id| {
            if mesh.is_behind(id) {
                mesh.holder_behind(id).cloned()
            } else {
                holder_of(mesh, project, id)
            }
        });
        let waits = runs.rows().into_iter().filter_map(|rt| {
            // One whose give is out has found its hand.
            let task = rt.task.filter(|task| !given.contains(task))?;
            let run = rt
                .run
                .filter(|r| r.paused.is_none() && r.phase == Phase::At)?;
            let slot = flow.first_give(run.step)?.to_string();
            let review = rt
                .review_task
                .filter(|review| ready_review(mesh, project, review, &task));
            Some(WaitsFor { slot, review })
        });
        Self {
            in_hand: runs.cards(),
            waits: waits.collect(),
            carry: holders
                .map(|id| id.as_str().to_string())
                .chain(asked)
                .collect(),
            free,
        }
    }

    /// Whether a card taken for `slot` would find a hand: an agent of it is free, holds no card, and is needed by none of the runs that wait
    /// already. `of` gives the agents of a slot.
    fn one_free(&self, mesh: &Mesh, slot: &str, of: impl Fn(&str) -> Vec<AgentId>) -> bool {
        let is_free = |id: &AgentId| {
            self.free.contains(id.as_str())
                && !self.carry.contains(id.as_str())
                && !mesh.has_work(id)
        };
        let waits: Vec<Vec<AgentId>> = self
            .waits
            .iter()
            .map(|wait| {
                let mut may = of(&wait.slot);
                may.retain(|id| {
                    is_free(id)
                        && wait
                            .review
                            .as_ref()
                            .is_none_or(|review| mesh.check_task_claim(id, review).is_ok())
                });
                may
            })
            .collect();
        let mut takers = of(slot);
        takers.retain(is_free);
        let mut free = takers.clone();
        free.extend(waits.iter().flatten().cloned());
        free.sort();
        free.dedup();
        let all = served(&waits, &free, None);
        takers
            .iter()
            .any(|id| served(&waits, &free, Some(id)) == all)
    }
}

/// A step the run took on its task, for the task's history (ADR-0169 Amendment A decision 5, `FLOW_STEP`): the step it left by a
/// board fact, or acted at, and why (the fact read, the action, or how the run ended), with the back edges taken in the run so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub task: String,
    pub step_id: String,
    pub why: StepWord,
    pub went_back: u32,
}

impl Taken {
    /// The text of the task's `FLOW_STEP` history line: `<step> · <why> · went back <n>`. The hub's runner and a machine's own board
    /// both write it from here, so the two cannot drift.
    pub fn history_text(&self) -> String {
        format!(
            "{} · {} · went back {}",
            self.step_id,
            self.why.as_str(),
            self.went_back
        )
    }
}

/// t-17069: whether the flow `name` was the last one to have a card before the run that gives it now, by the card's `FLOW_STEP` lines
/// (agent, text), the newest first. `taken` are the steps this give's commit adds, not among the lines yet. When the run's own beginning is
/// not there any more the answer is no.
pub fn had_it_last<'a>(
    lines: impl Iterator<Item = (&'a str, &'a str)>,
    name: &str,
    taken: &[Taken],
) -> bool {
    let is_ours = |agent: &str| agent.strip_prefix("flow:") == Some(name);
    let mut lines = lines.filter(|(agent, _)| agent.starts_with("flow:"));
    if !taken.iter().any(|step| step.why == StepWord::Taken) {
        // This run began in an earlier commit: its lines go back to the one that says it took the card.
        let begins = |text: &str| text.split(" · ").nth(1) == Some(StepWord::Taken.as_str());
        if !lines.any(|(agent, text)| is_ours(agent) && begins(text)) {
            return false;
        }
    }
    lines.next().is_some_and(|(agent, _)| is_ours(agent))
}

/// A run to write, with what goes in its commit.
#[derive(Debug)]
pub struct Write {
    pub runtime: FlowRuntime,
    /// A card the step sets aside in the same commit ([`Mesh::flow_set_aside`]): the task and the reason (Blocked) or none (To do). A
    /// board that refuses it (the card was reported or left meanwhile) pauses the run instead.
    pub set_aside: Option<(String, Option<&'static str>)>,
    /// Sent only after the commit.
    pub notices: Vec<Notice>,
    /// The steps taken, for the task's history (a machine's own board records them with the run, as the hub does).
    pub taken: Vec<Taken>,
    /// ADR-0169 Amendment B: the `message` steps to the person taken, in order, for the board's writer to tell the person who signed
    /// the statement (a machine names each by its step, the hub writes its row). Sent only after the commit.
    pub to_person: Vec<PersonMessage>,
}

/// ADR-0169 Amendment B: a `message` step with `to = "person"` the run took: its task, its step's id and its text, as the signed
/// statement says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonMessage {
    pub task: String,
    pub step_id: String,
    pub text: String,
}

/// A give the step asks for, made by the board's owner outside its locks.
#[derive(Debug)]
pub struct Give {
    /// The card to give: the task itself, or the review task the flow made for it.
    pub task: String,
    /// The team's agents bound to the step's slot, the ones to try first first.
    pub candidates: Vec<AgentIdentity>,
    /// Whether there are none only because each agent of the slot has a card of the project's flows (Amendment G decision 4): the run waits.
    pub all_busy: bool,
    /// The give step's role slot, as the flow's TOML names it (the hub's `FlowGive.slot`).
    pub slot: String,
    pub reopen: bool,
    pub note: Option<Note>,
    /// The run as it is with the give recorded (its claim revision and agent filled in at the commit).
    pub after: FlowRuntime,
    /// The steps the run passed on its way to the give.
    pub taken: Vec<Taken>,
    /// Where the work stood when this was decided: written only while it still stands so.
    pub stood: Stood,
}

/// t-15725: where the work of a run stands: open, held, reported or done, and what the person decided of which report. A give and a
/// check are decided in one moment and written in another; the person may accept or return the work in between, and then neither the
/// review nor the check has a purpose any more, so the writer compares and the next pass decides again. So is an open card the person puts
/// in To do or takes out of it (t-16103).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stood(Option<(TaskStatus, u64, i32, bool)>);

impl Stood {
    /// Of the card `task` as the board has it (`None`: not there).
    pub fn of(task: Option<&crate::broker::TaskEntry>) -> Self {
        Self(task.map(|e| {
            let review = e.review.as_ref().map(|r| &r.metadata);
            (
                e.status,
                review.map_or(0, |r| r.report_revision),
                review.map_or(0, |r| r.state),
                e.status == TaskStatus::Open
                    && e.fields
                        .as_ref()
                        .is_some_and(|f| f.stage == v1::TaskStage::Todo as i32),
            )
        }))
    }

    /// Whether the work of the run `rt` still stands so on `mesh`.
    pub fn still(&self, mesh: &Mesh, project: &str, rt: &FlowRuntime) -> bool {
        *self == Self::here(mesh, project, rt.task.as_deref().unwrap_or_default())
    }

    fn here(mesh: &Mesh, project: &str, task: &str) -> Self {
        Self::of(mesh.board_task(project, task).ok().as_ref())
    }
}

/// A check the step asks for: written as sent, then sent.
#[derive(Debug)]
pub struct Check {
    pub run_id: [u8; 16],
    pub request: v1::FlowCheckRun,
    /// The run with the check recorded as sent.
    pub after: FlowRuntime,
    /// The steps the run passed on its way to the check.
    pub taken: Vec<Taken>,
    /// Where the work stood when this was decided: written only while it still stands so.
    pub stood: Stood,
}

/// What a step of a flow comes to.
#[derive(Debug)]
pub enum Decision {
    /// Nothing to write: the flow waits.
    Wait,
    Write(Write),
    /// t-6003 Q7(a): make the review task of `task` first, alone in its commit with `made`, the run that names it.
    MakeReview {
        made: FlowRuntime,
        task: String,
        step_id: String,
    },
    Give(Box<Give>),
    Check(Box<Check>),
}

/// The state a pause of the whole flow leaves it in.
pub fn flow_state_of(p: Pause) -> Option<FlowState> {
    match p {
        Pause::Expired => Some(FlowState::Expired),
        Pause::TasksSpent => Some(FlowState::BudgetSpent),
        _ => None,
    }
}

/// What the task is to the run, from the board as it was committed (t-6003 Q9 and ADR-0169 "wait").
pub fn fact_of(
    mesh: &Mesh,
    project: &str,
    task: &str,
    given_to: Option<&str>,
    asking_review: bool,
    review_on: bool,
) -> TaskFact {
    let Ok(entry) = mesh.board_task(project, task) else {
        return TaskFact::Gone;
    };
    let fields = entry.fields.as_ref();
    if fields.is_some_and(|f| f.archived) {
        return TaskFact::Gone;
    }
    match entry.status {
        // A returned Review opens the card again. Not the card an agent gave back and said why (t-17210); any other open card is read as before.
        TaskStatus::Open
            if asking_review
                && !fields.is_some_and(|f| {
                    !f.release_reason.is_empty() && f.released_by != Mesh::FLOW_RELEASER
                }) =>
        {
            TaskFact::ReviewReturned
        }
        TaskStatus::Open if fields.is_some_and(|f| !f.release_reason.is_empty()) => {
            TaskFact::GivenBack
        }
        // Open again after the flow gave it, with no reason: its give did not reach the agent, or a person took it back. The run
        // reads it as given back, never as a card to give again by itself (t-6003 S3b-3b).
        TaskStatus::Open if given_to.is_some() => TaskFact::GivenBack,
        TaskStatus::Open => TaskFact::Open,
        TaskStatus::Claimed => match (&entry.owner, given_to) {
            (Some(owner), Some(given)) if owner.as_str() == given => TaskFact::Held,
            _ => TaskFact::Gone,
        },
        TaskStatus::Review if entry.owner.is_none() => TaskFact::SentToReview,
        TaskStatus::Review => TaskFact::Reported,
        // Done by a person's own move (no agent) left the run; otherwise its Review was accepted, or there is none on this board. A card
        // the person sent to Review themselves has no agent either: the Review they asked for says that they accepted it (t-17137).
        TaskStatus::Done => match (&entry.owner, review_on) {
            (None, true) if accepted_by_hand(&entry) => TaskFact::ReviewAccepted,
            (None, _) => TaskFact::Gone,
            (Some(_), true) => TaskFact::ReviewAccepted,
            (Some(_), false) => TaskFact::Reported,
        },
    }
}

/// t-17137: whether the person accepted a Review they sent the card to themselves.
fn accepted_by_hand(entry: &crate::broker::TaskEntry) -> bool {
    entry.review.as_ref().is_some_and(|r| {
        !r.metadata.reported_by_user_id.is_empty()
            && r.metadata.state() == v1::TaskReviewState::Accepted
    })
}

/// t-17137: whether a person put the card `task` in Review or Done: no agent reported it, so no folder has its work.
fn sent_by_hand(mesh: &Mesh, project: &str, task: &str) -> bool {
    mesh.board_task(project, task).is_ok_and(|e| {
        matches!(e.status, TaskStatus::Review | TaskStatus::Done) && e.owner.is_none()
    })
}

/// Whether `review` is a review task of `task` the flow may give now: open, given back by no one, not archived, and still reviewing it.
pub fn ready_review(mesh: &Mesh, project: &str, review: &str, task: &str) -> bool {
    mesh.board_task(project, review).is_ok_and(|e| {
        e.status == TaskStatus::Open
            && e.reviews.as_ref().is_some_and(|r| r.as_str() == task)
            && e.fields
                .as_ref()
                .is_none_or(|f| !f.archived && f.release_reason.is_empty())
    })
}

/// t-15675: whether the open card `task` was returned by the person at `since_ms` or later (when the run's wait for its report began), and
/// not given back: a report returned in an earlier round of the run says nothing of this one.
fn returned_since(mesh: &Mesh, project: &str, task: &str, since_ms: u64) -> bool {
    mesh.board_task(project, task)
        .is_ok_and(|e| returned_at(&e, since_ms))
}

fn returned_at(card: &crate::broker::TaskEntry, since_ms: u64) -> bool {
    card.status == TaskStatus::Open
        && card
            .fields
            .as_ref()
            .is_none_or(|f| f.release_reason.is_empty())
        && card.review.as_ref().is_some_and(|r| {
            // Not one a flow took back itself (Amendment F): the person said nothing.
            r.metadata.state() == v1::TaskReviewState::Returned
                && !r.metadata.reviewer_id.starts_with(Mesh::FLOW_DECIDER)
                && r.metadata.decided_at_ms >= since_ms
        })
}

/// t-17325: the number of the last report on `task`, decided or not; 0 when nobody ever reported it.
fn last_report(mesh: &Mesh, project: &str, task: &str) -> u64 {
    mesh.board_task(project, task)
        .ok()
        .and_then(|e| e.review)
        .map_or(0, |r| r.metadata.report_revision)
}

/// An open review after a give. A person taking it back clears To do;
/// the end of the session or a give that never arrived leaves that mark.
fn open_review_fact(fields: Option<&v1::TaskFields>) -> TaskFact {
    if fields.is_some_and(|f| f.archived) {
        TaskFact::ReviewWithdrawn
    } else if fields.is_some_and(|f| !f.release_reason.is_empty()) {
        TaskFact::GivenBack
    } else if fields.is_some_and(|f| f.stage == v1::TaskStage::Todo as i32) {
        TaskFact::Left
    } else {
        TaskFact::ReviewWithdrawn
    }
}

/// For a board reading the fields of an open review of the task in hand.
pub fn review_left(fields: Option<&v1::TaskFields>) -> bool {
    open_review_fact(fields) == TaskFact::Left
}

/// t-17137: whether the person took over the flow's review card `review` that an agent of the flow had: took it back (which clears the To
/// do a flow's give sets on it, [`Mesh::flow_marks_review`]), marked it done or deleted it.
fn review_departure(mesh: &Mesh, project: &str, review: &str, given: bool) -> Option<TaskFact> {
    let entry = mesh.board_task(project, review).ok()?;
    if entry.fields.as_ref().is_some_and(|f| f.archived)
        || (entry.status == TaskStatus::Done && entry.owner.is_none())
    {
        return Some(TaskFact::ReviewWithdrawn);
    }
    if entry.status != TaskStatus::Open {
        return None;
    }
    match open_review_fact(entry.fields.as_ref()) {
        TaskFact::Left if !given => Some(TaskFact::Open),
        fact => Some(fact),
    }
}

/// t-15675: whether the review task `review` is open again with no reason: its agent's session ended or the give never reached it. An
/// agent that gives it back itself says why.
fn left_without_a_word(mesh: &Mesh, project: &str, review: &str) -> bool {
    mesh.board_task(project, review).is_ok_and(|e| {
        e.status == TaskStatus::Open
            && e.fields
                .as_ref()
                .is_none_or(|f| f.release_reason.is_empty())
    })
}

/// Whether the card in hand came from To do: the take a run began with stays the next one until the run ends.
fn took_from_to_do(flow: &Flow, used: &FlowUse) -> bool {
    matches!(
        flow.steps.get(used.next_take).map(|s| &s.kind),
        Some(Kind::Take {
            column: TakeColumn::Todo,
            ..
        })
    )
}

/// t-16033: whether the open card `task`, which a flow took from To do, stands there no more: only the person moves it out.
fn put_back(mesh: &Mesh, project: &str, task: &str) -> bool {
    mesh.board_task(project, task).is_ok_and(|e| {
        e.status == TaskStatus::Open
            && e.fields
                .as_ref()
                .is_none_or(|f| f.stage != v1::TaskStage::Todo as i32)
    })
}

/// What the board says to `rt`'s `run`, taken out of it, before a step of it. `elsewhere`: the card it waits for is with an agent it does
/// not follow. Notes in `run` which report its card shows while an agent has it.
fn facts_of(
    runner: &Runner<'_>,
    rt: &FlowRuntime,
    run: &mut RunState,
    mesh: &Mesh,
    project: &str,
    review_on: bool,
    elsewhere: bool,
) -> Facts {
    let flow = runner.flow;
    let task = rt.task.as_deref().unwrap_or_default();
    let asking = asks_review(flow, run);
    let given = rt.given_agent.as_deref();
    let mut work = fact_of(mesh, project, task, given, asking, review_on);
    if work == TaskFact::Held {
        run.seen = last_report(mesh, project, task);
    }
    // t-17325: marked done by hand, with a Review the person had accepted before the last give: that Accept was for the round
    // before. A run from before the update knows no number, and any Accept its card shows counts.
    if work == TaskFact::ReviewAccepted
        && run.seen != 0
        && last_report(mesh, project, task) <= run.seen
    {
        work = TaskFact::Gone;
    }
    // t-17325: an open card is one the person returned only when the board says so, of a report made since the last give.
    let returned = review_on.then(|| {
        returned_since(mesh, project, task, 0) && last_report(mesh, project, task) > run.seen
    });
    if work == TaskFact::ReviewReturned && returned == Some(false) {
        work = TaskFact::GivenBack;
    }
    // Counted from this round's wait or, right after the give (one pass long unless the flow was stopped there), from the give:
    // a card returned in an earlier round and left again without a word is not returned now. A run an earlier release stored
    // does not say when it gave (0): that card reads as given back, so the leader hears of it and nothing is decided for the
    // person.
    let since_ms = match run.phase {
        Phase::Waiting { since_ms } => Some(since_ms),
        Phase::Given { at_ms, .. } => Some(at_ms).filter(|at| *at != 0),
        _ => None,
    };
    if let (TaskFact::GivenBack, Holder::Task, Some(since_ms)) = (work, run.given_to, since_ms) {
        if returned != Some(false) && returned_since(mesh, project, task, since_ms) {
            work = TaskFact::ReviewReturned;
        }
    }
    // An open card that a flow took from To do and that stands there no more is the person's: they took it back, returned it or
    // moved it (t-16033, t-16103, t-17069), and where the flow draws a way for that, the card stayed in To do. t-17137: so at
    // every step that does something with the card. A way that only tells of it, for a Return or a take-back, is followed whole.
    let step = flow.steps.get(run.step).map(|s| &s.kind);
    let at = run.phase == Phase::At;
    let read_as_returned = !agora_core::flow_run::goes_on_returned(flow, run.step)
        && returned_since(mesh, project, task, 0)
        && (work == TaskFact::ReviewReturned
            || runner.past_report(run.step) && !runner.sent_back_here(run)
            || run.refused && returned == Some(true));
    let only_told = (at && matches!(step, Some(Kind::Message { .. } | Kind::Branch { .. })))
        || (run.given_to == Holder::Task
            && work == TaskFact::GivenBack
            && !(at && matches!(step, Some(Kind::Give { .. })))
            && agora_core::flow_run::only_tells_of_a_give_back(flow, run.step));
    let taken_out = took_from_to_do(flow, &rt.used)
        && !read_as_returned
        && !only_told
        && left_without_a_word(mesh, project, task)
        && put_back(mesh, project, task);
    if taken_out || (elsewhere && run.given_to == Holder::Task) {
        work = TaskFact::Gone;
    }
    Facts {
        task: work,
        // A review card that is done was reported, also when the person's decision on the work ended it (t-6675).
        review: rt.review_task.as_deref().map(|r| {
            if elsewhere && run.given_to == Holder::Review {
                return TaskFact::Gone;
            }
            // Not of one that waits at its give: that card is open because nobody has it yet.
            let waits = run.phase == Phase::At
                && matches!(
                    flow.steps.get(run.step).map(|s| &s.kind),
                    Some(Kind::Give { .. })
                );
            if run.given_to == Holder::Review && !waits {
                if let Some(fact) = review_departure(mesh, project, r, given.is_some()) {
                    return fact;
                }
            }
            match fact_of(mesh, project, r, given, false, false) {
                TaskFact::GivenBack if left_without_a_word(mesh, project, r) => TaskFact::Left,
                // What the person does to the review card itself is read as before.
                TaskFact::SentToReview => TaskFact::Reported,
                fact => fact,
            }
        }),
        report: mesh.flow_report(project, task).unwrap_or_default(),
        returned,
    }
}

/// Whether the run stands at a step that waits for a person's Review decision.
pub fn asks_review(flow: &Flow, run: &RunState) -> bool {
    matches!(
        flow.steps.get(run.step).map(|s| &s.kind),
        Some(Kind::Ask {
            on: AskFor::Review,
            ..
        }) | Some(Kind::Wait {
            on: WaitFor::ReviewDecided,
            ..
        })
    )
}

/// Whether the flow, enabled and with its run not paused, is the only one that may give card `task` now, so that no other claim of the
/// card is taken: its run stands at a `give` not made yet with that card (or its review task) in hand (t-15677), or a card it gave is open
/// again (given back, returned, taken back, its agent ended) and its next pass goes on with that (t-15921, t-17708), or a check of the flow
/// is out, whose answer moves it. Anybody may claim a card the flow never gave, and one the run would let lie or let go of. A flow that is
/// stopped, paused or over holds nothing.
pub fn keeps_for_its_give(
    flow: &Flow,
    rt: &FlowRuntime,
    mesh: &Mesh,
    project: &str,
    review_on: bool,
    task: &str,
) -> bool {
    let Some(run) = rt.run.as_ref().filter(|r| r.paused.is_none()) else {
        return false;
    };
    if rt.state != FlowState::Enabled
        || (rt.task.as_deref() != Some(task) && rt.review_task.as_deref() != Some(task))
    {
        return false;
    }
    let give = matches!(
        flow.steps.get(run.step).map(|s| &s.kind),
        Some(Kind::Give { .. })
    );
    if give && run.phase == Phase::At {
        return true;
    }
    // The work is the run's also while its review is out; a review card only while the run waits for its reviewer.
    let handed = rt.task.as_deref() == Some(task) || run.given_to == Holder::Review;
    let open = || {
        mesh.board_task(project, task)
            .is_ok_and(|card| card.status == TaskStatus::Open)
    };
    rt.given_agent.is_some()
        && handed
        && open()
        && (matches!(run.phase, Phase::CheckSent { .. })
            || goes_on(flow, rt, run, mesh, project, review_on))
}

/// Whether the next pass moves `run`, by what the board says and not because a time is over.
fn goes_on(
    flow: &Flow,
    rt: &FlowRuntime,
    run: &RunState,
    mesh: &Mesh,
    project: &str,
    review_on: bool,
) -> bool {
    let Some(budget) = Budget::resolve(0, 0, 0) else {
        return false;
    };
    // What the run was allowed says nothing of where it goes from here.
    let runner = Runner {
        flow,
        budget,
        expires_at_ms: u64::MAX,
        sends_reported_back: false,
        takes_report_back: false,
    };
    let (mut rt, mut next) = (rt.clone(), run.clone());
    // A card handed on is read as one inside the slot, as the run follows it then.
    let card = match run.given_to {
        Holder::Task => rt.task.as_deref(),
        Holder::Review => rt.review_task.as_deref(),
    };
    if let Some(holder) = card.and_then(|c| worker_of(mesh, project, c)) {
        rt.given_agent = Some(holder.as_str().to_string());
    }
    let facts = facts_of(&runner, &rt, &mut next, mesh, project, review_on, false);
    match runner.advance(&mut next, facts, &mut rt.used, 0) {
        Action::Wait { .. } => next != *run,
        // The person has the card: nothing of the flow's comes before the next claim of it.
        Action::End(why) => why != EndWhy::TaskGone,
        _ => true,
    }
}

/// t-17069: whether the flow has the card `task` in hand and goes on with it when the person returns the work: the card then stays in To
/// do, where the flow took it from, and is no card of the Backlog. Also while the run is paused or the flow is stopped.
pub fn keeps_returned(flow: &Flow, rt: &FlowRuntime, task: &str) -> bool {
    rt.task.as_deref() == Some(task)
        && rt
            .run
            .as_ref()
            .is_some_and(|run| agora_core::flow_run::goes_on_returned(flow, run.step))
}

/// [`keeps_returned`] for a card the person takes back from its agent.
pub fn keeps_taken_back(flow: &Flow, rt: &FlowRuntime, task: &str) -> bool {
    rt.task.as_deref() == Some(task)
        && rt
            .run
            .as_ref()
            .is_some_and(|run| agora_core::flow_run::goes_on_taken_back(flow, run.step))
}

/// The agent that holds the card `task` now, if one does.
fn holder_of(mesh: &Mesh, project: &str, task: &str) -> Option<AgentId> {
    let entry = mesh.board_task(project, task).ok()?;
    entry.owner.filter(|_| {
        entry.status == TaskStatus::Claimed && !entry.fields.is_some_and(|f| f.archived)
    })
}

/// t-15843: the agent that holds the card `task`, or that reported it: the one whose folder has the work.
fn worker_of(mesh: &Mesh, project: &str, task: &str) -> Option<AgentId> {
    let entry = mesh.board_task(project, task).ok()?;
    entry
        .owner
        .filter(|_| entry.status != TaskStatus::Open && !entry.fields.is_some_and(|f| f.archived))
}

/// The agent whose work on the card `task` was sent back: it reported it, or did so last on a card open again. `None` for one an agent gave
/// back with a reason of its own.
fn author_of(mesh: &Mesh, project: &str, task: &str) -> Option<AgentId> {
    worker_of(mesh, project, task).or_else(|| {
        let entry = mesh.board_task(project, task).ok()?;
        let gave_back = |f: &v1::TaskFields| !f.release_reason.is_empty();
        let reported = entry.review?.metadata.reporting_agent_id;
        (!reported.is_empty() && !entry.fields.as_ref().is_some_and(gave_back))
            .then(|| AgentId::new(reported))
    })
}

/// t-15681: whether `holder` has the card in the place of `given`, whom the flow gave it to: both are bound to one and the same slot of a
/// give that leads to the run's wait. A pinned flow (ADR-0185) needs no look at its pins here: a pinned slot names exactly one agent, so nobody else is of it
/// unless pinned to a slot of its own, and every pin is looked at before each step; a slot bound to a role is one the owner left unpinned.
fn same_slot(s: &StepIn<'_>, run: &RunState, given: &str, holder: &AgentId) -> bool {
    let gives = match run.phase {
        Phase::Given { .. } => vec![run.step],
        _ => agora_core::flow_run::gives_to(s.flow, run.step),
    };
    gives.into_iter().any(|at| {
        let Some(Kind::Give { slot, .. }) = s.flow.steps.get(at).map(|step| &step.kind) else {
            return false;
        };
        let of_slot: Vec<AgentId> = slot_agents(s.team, s.statement, slot, s.reach)
            .iter()
            .map(|i| s.reach.board_id(i))
            .collect();
        of_slot.iter().any(|i| i.as_str() == given) && of_slot.contains(holder)
    })
}

/// The agents a flow's message reaches within `reach`: the project's leader, or the team's agents bound to a slot (a role's, or the one
/// named).
pub fn recipients(
    team: &TeamState,
    statement: &v1::FlowStatement,
    to: &MessageTo,
    reach: Reach<'_>,
) -> Vec<AgentIdentity> {
    match to {
        MessageTo::Person => Vec::new(),
        MessageTo::Leader => team
            .leader()
            .filter(|(i, _)| reach.has(i))
            .map(|(i, _)| vec![i.clone()])
            .unwrap_or_default(),
        MessageTo::Slot(slot) => slot_agents(team, statement, slot, reach),
    }
}

/// The flow's own words `text` about `task` to the project's leader within reach.
fn leader_notices(s: &StepIn<'_>, task: &str, text: String) -> Vec<Notice> {
    recipients(s.team, s.statement, &MessageTo::Leader, s.reach)
        .into_iter()
        .map(|i| Notice {
            to: i.agent,
            node: i.node,
            flow: s.statement.name.clone(),
            task: Some(task.to_string()),
            text: text.clone(),
        })
        .collect()
}

/// The team's agents within `reach` bound to `slot`: a role's members, in the team's order, or the one agent named.
pub fn slot_agents(
    team: &TeamState,
    statement: &v1::FlowStatement,
    slot: &str,
    reach: Reach<'_>,
) -> Vec<AgentIdentity> {
    let Some(binding) = statement.bindings.iter().find(|b| b.slot == slot) else {
        return Vec::new();
    };
    match &binding.to {
        Some(To::Role(role)) => {
            let role = role_of(*role);
            team.members()
                .filter(|(i, m)| reach.has(i) && Some(m.role) == role)
                .map(|(i, _)| i.clone())
                .collect()
        }
        Some(To::Agent(agent)) => identity_of(agent)
            .filter(|i| reach.has(i) && team.member(i).is_some())
            .into_iter()
            .collect(),
        None => Vec::new(),
    }
}

/// [`slot_agents`] of `slot` that a give may go to: without those that have a card of the project's flows already (Amendment G decision 4),
/// and whether it waits for one of those. While one of the slot `may` have the card, those who may not (a review's own authors) are left out
/// too: the give waits for that one and is not refused by them.
fn free_of_flows(
    s: &StepIn<'_>,
    slot: &str,
    may: impl Fn(&AgentId) -> bool,
) -> (Vec<AgentIdentity>, bool) {
    let mut agents = slot_agents(s.team, s.statement, slot, s.reach);
    let Some(hands) = s.hands else {
        return (agents, false);
    };
    if agents.iter().any(|i| may(&s.reach.board_id(i))) {
        agents.retain(|i| may(&s.reach.board_id(i)));
    }
    let any = !agents.is_empty();
    agents.retain(|i| !hands.carry.contains(s.reach.board_id(i).as_str()));
    let all_busy = any && agents.is_empty();
    (agents, all_busy)
}

/// A role from the wire.
pub(crate) fn role_of(value: i32) -> Option<Role> {
    match v1::TeamRole::try_from(value).ok()? {
        v1::TeamRole::Unspecified => None,
        v1::TeamRole::Leader => Some(Role::Leader),
        v1::TeamRole::Developer => Some(Role::Developer),
        v1::TeamRole::Reviewer => Some(Role::Reviewer),
        v1::TeamRole::Communications => Some(Role::Communications),
        v1::TeamRole::BoardKeeper => Some(Role::BoardKeeper),
    }
}

/// An agent's identity from the wire.
pub(crate) fn identity_of(wire: &v1::TeamAgentIdentity) -> Option<AgentIdentity> {
    Some(AgentIdentity {
        node: NodeId::new(wire.node_id.as_str()),
        agent: AgentId::new(wire.agent_id.as_str()),
        first_run: <[u8; 16]>::try_from(wire.first_run_id.as_slice())
            .ok()
            .map(RunId::new)?,
    })
}

/// One step of `s`'s flow from `before`, the run as its board committed it. `run_id` draws a new check's id; `log` gets the lines the
/// step's owner logs. A step that changes nothing is [`Decision::Wait`].
pub fn decide(
    s: &StepIn<'_>,
    before: &FlowRuntime,
    mesh: &Mesh,
    run_id: &mut dyn FnMut() -> Option<[u8; 16]>,
    log: &mut Vec<String>,
) -> Decision {
    decide_step(s, before, mesh, run_id, log).unwrap_or(Decision::Wait)
}

fn decide_step(
    s: &StepIn<'_>,
    before: &FlowRuntime,
    mesh: &Mesh,
    run_id: &mut dyn FnMut() -> Option<[u8; 16]>,
    log: &mut Vec<String>,
) -> Option<Decision> {
    let (project, flow, statement, now_ms) = (s.project, s.flow, s.statement, s.now_ms);
    let b = statement.budget.unwrap_or_default();
    let budget = Budget::resolve(b.tasks, b.steps_per_task, b.checks_per_hour)?;
    let runner = Runner {
        flow,
        budget,
        expires_at_ms: s.expires_at_ms,
        sends_reported_back: !s.review_on && s.reopen_reported,
        takes_report_back: s.review_on && s.reopen_reported,
    };
    let mut rt = before.clone();
    let mut set_aside = None;
    let mut notices = Vec::new();
    let mut taken = Vec::new();
    let mut to_person = Vec::new();
    let name = statement.name.as_str();
    let id_of = |step: usize| {
        flow.steps
            .get(step)
            .map(|s| s.id.clone())
            .unwrap_or_default()
    };
    match rt.run.take() {
        None => match runner.idle(&rt.used, now_ms) {
            // Amendment G decision 6: no more is taken, and the cards in hand go on; the last of them ends the flow.
            Idle::Paused(_) if s.hands.is_some_and(|h| h.in_hand > 0) => return None,
            Idle::Paused(p) => {
                rt.state = flow_state_of(p)?;
                log.push(format!("flow: {project} {name}: paused ({p:?})"));
            }
            Idle::Take { column, label } => {
                // Amendment G decision 3: with none free the card stays in To do, where a person sees it and an agent may take it.
                let many = s.hands.filter(|_| flow.at_once > 1);
                if let Some((hands, slot)) = many.zip(flow.first_give(rt.used.next_take)) {
                    let of = |slot: &str| {
                        let agents = slot_agents(s.team, statement, slot, s.reach);
                        agents.iter().map(|i| s.reach.board_id(i)).collect()
                    };
                    if !hands.one_free(mesh, slot, of) {
                        return None;
                    }
                }
                let skip: Vec<String> =
                    rt.stopped.iter().chain(s.held_elsewhere).cloned().collect();
                let found = mesh.flow_next_task_but(
                    project,
                    column == TakeColumn::Blocked,
                    label.as_deref(),
                    &skip,
                )?;
                log.push(format!(
                    "flow: {project} {name}: took task {}",
                    found.as_str()
                ));
                taken.push(Taken {
                    task: found.as_str().to_string(),
                    step_id: id_of(rt.used.next_take),
                    why: StepWord::Taken,
                    went_back: 0,
                });
                let mut run = runner.start(&mut rt.used);
                run.seen = last_report(mesh, project, found.as_str());
                rt.run = Some(run);
                rt.task = Some(found.as_str().to_string());
                rt.given_agent = None;
                rt.review_task = None;
            }
        },
        Some(mut run) => {
            let task = rt.task.clone()?;
            // t-15681: the card the run waits for went from its agent to another one of the same slot (a handover, a transfer): the run
            // goes on with it. The claim the board holds now is the run's, so a check or a no still finds its report. t-15843: also when the
            // new agent reported it before the run looked.
            let card = match run.given_to {
                Holder::Task => Some(task.as_str()),
                Holder::Review => rt.review_task.as_deref(),
            };
            let held_by = card.and_then(|c| worker_of(mesh, project, c));
            let reported = card.is_some_and(|c| holder_of(mesh, project, c).is_none());
            let by_hand = card.is_some_and(|c| sent_by_hand(mesh, project, c));
            if let (Phase::Waiting { .. } | Phase::Given { .. }, Some(given), Some(holder)) =
                (&run.phase, rt.given_agent.as_deref(), &held_by)
            {
                if holder.as_str() != given
                    && run.paused.is_none()
                    && same_slot(s, &run, given, holder)
                {
                    // The claim's number is not there yet (a hub's board and its log may differ for a moment): without it the agent's
                    // report would never count as this run's, so the run looks again at the next pass. A card reported already may have
                    // none for good (in Review on a machine's own board, where the report's own number says which it is): the run goes on.
                    if run.given_to == Holder::Task && s.claim_revision.is_none() && !reported {
                        return None;
                    }
                    log.push(format!(
                        "flow: {project} {name}: task {task}: handed on inside its slot"
                    ));
                    taken.push(Taken {
                        task: task.clone(),
                        step_id: id_of(run.step),
                        why: StepWord::HandedOn,
                        went_back: run.loop_count,
                    });
                    rt.given_agent = Some(holder.as_str().to_string());
                    if run.given_to == Holder::Task {
                        run.task_claim_revision = s.claim_revision;
                    }
                }
            }
            // t-17882: handed on and back before the run looked: the same agent, under a newer claim. That one is the run's now. An older
            // number is a log that is behind its board.
            if matches!(run.phase, Phase::Waiting { .. } | Phase::Given { .. })
                && run.paused.is_none()
                && run.given_to == Holder::Task
                && held_by.as_ref().map(AgentId::as_str) == rt.given_agent.as_deref()
                && run
                    .task_claim_revision
                    .is_some_and(|ours| s.claim_revision > Some(ours))
            {
                run.task_claim_revision = s.claim_revision;
            }
            // t-18359: while the flow stood, an agent of the slot took the card the run is about to give: the run goes on with it, as with one
            // handed on. Told by the newer claim, so a give of a card its agent still has is none of this. Nor is a give of the review, where
            // a run is stored too: a reviewer that took the work itself would be read as having reviewed it.
            let of_the_work = !runner.past_report(run.step) || runner.sent_back_here(&run);
            if let (Some(Kind::Give { slot, .. }), Phase::At, None, Some(ours), Some(claim)) = (
                flow.steps.get(run.step).map(|step| &step.kind),
                &run.phase,
                run.paused,
                run.task_claim_revision,
                s.claim_revision,
            ) {
                let taker = holder_of(mesh, project, &task).filter(|holder| {
                    of_the_work
                        && claim > ours
                        && slot_agents(s.team, statement, slot, s.reach)
                            .iter()
                            .any(|i| s.reach.board_id(i) == *holder)
                });
                if let Some(taker) = taker {
                    let given = Done::Given {
                        claim_revision: claim,
                        to: Holder::Task,
                    };
                    taken.push(Taken {
                        task: task.clone(),
                        step_id: id_of(run.step),
                        why: StepWord::HandedOn,
                        went_back: run.loop_count,
                    });
                    runner.complete(&mut run, given, &mut rt.used, now_ms);
                    run.task_claim_revision = Some(claim);
                    run.seen = last_report(mesh, project, &task);
                    rt.given_agent = Some(taker.as_str().to_string());
                    rt.run = Some(run);
                    return Some(Decision::Write(Write {
                        runtime: rt,
                        set_aside,
                        notices,
                        taken,
                        to_person,
                    }));
                }
            }
            // t-17882: on a board without Review its writer takes a reported card back only under the claim the kept run names. So a claim
            // read together with its report is kept first, and the next look goes on from the report.
            let kept = before.run.as_ref().and_then(|r| r.task_claim_revision);
            if reported && !s.review_on && run.task_claim_revision != kept {
                rt.run = Some(run);
                return Some(Decision::Write(Write {
                    runtime: rt,
                    set_aside,
                    notices,
                    taken,
                    to_person,
                }));
            }
            // t-15843: reported by an agent the run does not follow: that card left the run, as one such an agent holds has.
            let elsewhere = held_by
                .as_ref()
                .zip(rt.given_agent.as_deref())
                .is_some_and(|(by, given)| by.as_str() != given);
            let facts = facts_of(
                &runner,
                &rt,
                &mut run,
                mesh,
                project,
                s.review_on,
                elsewhere,
            );
            let step_id = id_of(run.step);
            let at = run.step;
            // The history names what moved the run: the review card's fact at a wait for the reviewer (t-15681).
            let reviewed = run.given_to == Holder::Review
                && matches!(run.phase, Phase::Waiting { .. })
                && matches!(
                    flow.steps.get(at).map(|s| &s.kind),
                    Some(Kind::Wait { on, .. }) if *on != WaitFor::ReviewDecided
                );
            let mut early = None;
            let action = runner.advance_noting(&mut run, facts, &mut rt.used, now_ms, &mut early);
            // t-15781: the person decided the work while its review was out. That moved the run, not the review; its card says so too.
            let decided = match early {
                Some(Early::Unreviewed(fact)) => Some(fact),
                _ => None,
            };
            if let (Some(fact), Some(review)) = (decided, rt.review_task.clone()) {
                taken.push(Taken {
                    task: review,
                    step_id: step_id.clone(),
                    why: fact.into(),
                    went_back: run.loop_count,
                });
                // A reviewer still at work keeps the card, and nothing it says moves the run any more: the run forgets it, so a give of
                // it that is not typed yet stands no longer. One that was given back stays named, for the give that sends the work back.
                if facts.review == Some(TaskFact::Held) {
                    rt.review_task = None;
                }
            }
            let withdrawn = (early == Some(Early::Withdrawn)).then_some(TaskFact::ReviewWithdrawn);
            if withdrawn.is_some() {
                notices = leader_notices(s, &task, format!("{REVIEW_WITHDRAWN_NOTICE}{task}"));
                rt.review_task = None;
            }
            // The step the run left by a board fact on its way (one record for the edges it followed in this pass).
            // A decision on work under review is said also when it ends the run: the flow did not wait for the reviewer.
            if decided.or(withdrawn).is_some()
                || (run.step != at && !matches!(action, Action::End(_)))
            {
                taken.push(Taken {
                    task: task.clone(),
                    step_id: step_id.clone(),
                    why: decided
                        .or(withdrawn)
                        .or(facts.review.filter(|_| reviewed))
                        .unwrap_or(facts.task)
                        .into(),
                    went_back: run.loop_count,
                });
            }
            // A give or a check the person's decision came before: said as not done, never as passed (t-15675). One left out for a card the
            // person sent to Review was named above when the run stood at it.
            let named = facts.task == TaskFact::SentToReview;
            if let Some(Early::Undone(step)) = early.filter(|e| !(named && *e == Early::Undone(at)))
            {
                taken.push(Taken {
                    task: task.clone(),
                    step_id: id_of(step),
                    why: match facts.task {
                        TaskFact::SentToReview => StepWord::SentToReview,
                        _ => StepWord::DecidedBefore,
                    },
                    went_back: run.loop_count,
                });
            }
            let acted = |why: StepWord, run: &RunState| Taken {
                task: task.clone(),
                step_id: id_of(run.step),
                why,
                went_back: run.loop_count,
            };
            // t-17137: a check runs in the folder of the agent that reported the card, and nobody reported one a person sent to Review:
            // the runner asks for none of the work; this holds for a review card, and for a check the flow draws past the Accept.
            let action = match action {
                Action::Check { .. } if by_hand => Action::End(EndWhy::TaskGone),
                // t-17210: an open card that a flow took from To do and that stands there no more is the person's, with an agent's reason on it
                // or without, and wherever the run is: no step does anything with it. Where a way is drawn for their Return or take-back, the
                // card stayed in To do.
                Action::Give { .. }
                | Action::Check { .. }
                | Action::Move { .. }
                | Action::BlockAndTell
                    if took_from_to_do(flow, &rt.used) && put_back(mesh, project, &task) =>
                {
                    let returned = returned_since(mesh, project, &task, 0)
                        && last_report(mesh, project, &task) > run.seen;
                    Action::End(if returned {
                        EndWhy::Returned
                    } else {
                        EndWhy::TaskGone
                    })
                }
                // t-17325: the person put the open card in To do since an agent had it: it is taken anew, not blocked for what was before.
                Action::BlockAndTell
                    if run.told_to_do()
                        && left_without_a_word(mesh, project, &task)
                        && !put_back(mesh, project, &task) =>
                {
                    Action::End(EndWhy::TaskGone)
                }
                action => action,
            };
            match action {
                // The task itself: given outside the lock, the run that records it with its claim.
                Action::Give {
                    slot,
                    target: GiveTarget::Task { reopen },
                    note,
                } => {
                    // t-18359: what brought the run here (the person's decision, a no, a card given back) is kept before anybody is asked:
                    // the give may wait for its agent, and the card says meanwhile where it stands. The next step makes the give.
                    if before.run.as_ref() != Some(&run) {
                        rt.run = Some(run);
                        return Some(Decision::Write(Write {
                            runtime: rt,
                            set_aside,
                            notices,
                            taken,
                            to_person,
                        }));
                    }
                    let mut given = run.clone();
                    let mut after = rt.clone();
                    runner.complete(
                        &mut given,
                        Done::Given {
                            claim_revision: 0,
                            to: Holder::Task,
                        },
                        &mut after.used,
                        now_ms,
                    );
                    given.seen = last_report(mesh, project, &task);
                    after.run = Some(given);
                    let (mut candidates, all_busy) = free_of_flows(s, &slot, |_| true);
                    // With several cards at once its author may have another one by now; one that is free goes on with its own work.
                    let author = s.hands.and_then(|_| author_of(mesh, project, &task));
                    candidates.sort_by_key(|i| {
                        let id = s.reach.board_id(i);
                        (mesh.has_work(&id), author.as_ref() != Some(&id))
                    });
                    // Recorded with the claim that makes the give (the hub's and a machine's own board's history, t-6661).
                    if reopen {
                        taken.push(acted(StepWord::Reopened, &run));
                    }
                    taken.push(acted(StepWord::Given, &run));
                    return Some(Decision::Give(Box::new(Give {
                        stood: Stood::here(mesh, project, &task),
                        task,
                        candidates,
                        all_busy,
                        slot,
                        reopen,
                        note,
                        after,
                        taken,
                    })));
                }
                // t-6003 Q7(a): the task was reported; a review task the flow made for it, open and given to no one, is given now;
                // none yet, it is made first, alone in its commit with the run that names it.
                Action::Give {
                    slot,
                    target: GiveTarget::Review,
                    note,
                } => {
                    let ready = rt
                        .review_task
                        .clone()
                        .filter(|r| ready_review(mesh, project, r, &task));
                    let Some(review) = ready else {
                        let mut made = rt.clone();
                        made.run = Some(run);
                        return Some(Decision::MakeReview {
                            made,
                            task,
                            step_id,
                        });
                    };
                    let mut given = run.clone();
                    let mut after = rt.clone();
                    runner.complete(
                        &mut given,
                        Done::Given {
                            claim_revision: 0,
                            to: Holder::Review,
                        },
                        &mut after.used,
                        now_ms,
                    );
                    after.run = Some(given);
                    let may = |id: &AgentId| mesh.check_task_claim(id, &review).is_ok();
                    let (mut candidates, all_busy) = free_of_flows(s, &slot, may);
                    // One that held the task may not review it (the claim refuses it): the others first, and the one the review was
                    // given to before, which left it, after them (t-15675).
                    candidates.sort_by_key(|i| {
                        let id = s.reach.board_id(i);
                        (
                            mesh.check_task_claim(&id, &review).is_err(),
                            rt.given_agent.as_deref() == Some(id.as_str()),
                            mesh.has_work(&id),
                        )
                    });
                    taken.push(acted(StepWord::Given, &run));
                    return Some(Decision::Give(Box::new(Give {
                        stood: Stood::here(mesh, project, &task),
                        task: review,
                        candidates,
                        all_busy,
                        slot,
                        reopen: false,
                        note,
                        after,
                        taken,
                    })));
                }
                // t-6003 S3b-3c: in the checkout of the agent the run last gave its task (or its review task) to.
                Action::Check { step_id } => {
                    let checked = match run.given_to {
                        Holder::Task => Some(task.clone()),
                        Holder::Review => rt.review_task.clone(),
                    };
                    let run_id = run_id()?;
                    let mut sent = run.clone();
                    let mut after = rt.clone();
                    runner.complete(
                        &mut sent,
                        Done::CheckSent { run_id },
                        &mut after.used,
                        now_ms,
                    );
                    after.run = Some(sent);
                    return Some(Decision::Check(Box::new(Check {
                        stood: Stood::here(mesh, project, &task),
                        run_id,
                        request: v1::FlowCheckRun {
                            project_id: project.to_string(),
                            flow_sha256: s.sha256.to_vec(),
                            step_id,
                            task_id: checked.unwrap_or_default(),
                            agent_id: rt.given_agent.clone().unwrap_or_default(),
                            run_id: run_id.to_vec(),
                            statement: Some(statement.clone()),
                        },
                        after,
                        taken,
                    })));
                }
                Action::Wait { .. } => {
                    // t-15895: nothing is taken away and the card does not move; the leader hears once that the review is still out.
                    if let (Some(TaskFact::Held), Some(holder)) = (facts.review, &held_by) {
                        if run.tell_late_review(flow, now_ms, s.away_ms) {
                            log.push(format!(
                                "flow: {project} {name}: task {task}: its review is not reported"
                            ));
                            let review = rt.review_task.as_deref().unwrap_or_default();
                            notices =
                                leader_notices(s, &task, late_review_notice(&task, review, holder));
                        }
                    }
                    rt.run = Some(run);
                }
                Action::Move { column } => {
                    let reason = match column {
                        MoveColumn::Blocked => Some(BLOCKED_REASON),
                        // Refused at enable on a machine's own board (`runnable_on_node_board`); a give makes a card Doing.
                        MoveColumn::Todo | MoveColumn::Doing => None,
                    };
                    // t-15675: Doing is where a give puts a card, so this move changes nothing: a held card stays with its agent.
                    if column != MoveColumn::Doing {
                        set_aside = Some((task.clone(), reason));
                    }
                    let word = if column == MoveColumn::Blocked {
                        StepWord::SetAside
                    } else {
                        StepWord::Moved
                    };
                    taken.push(acted(word, &run));
                    log.push(format!(
                        "flow: {project} {name}: task {task} step {step_id}: moved to {column:?}"
                    ));
                    runner.complete(&mut run, Done::Moved, &mut rt.used, now_ms);
                    rt.run = Some(run);
                }
                Action::Message { to, text } => {
                    notices = recipients(s.team, statement, &to, s.reach)
                        .into_iter()
                        .map(|i| Notice {
                            to: i.agent,
                            node: i.node,
                            flow: name.to_string(),
                            task: None,
                            // t-15894: the owner's words are fixed, so the task they are about is said after them.
                            text: format!("{text} (task {task})"),
                        })
                        .collect();
                    if to == MessageTo::Person {
                        // The board's owner's log keeps it as before; ADR-0169 Amendment B: the writer also tells the person who
                        // signed the statement (`Write::to_person`).
                        log.push(format!(
                            "flow: {project} {name}: task {task}: to the person: {text}"
                        ));
                        to_person.push(PersonMessage {
                            task: task.clone(),
                            // The message step itself (the run is at it until `complete`), as `acted` names it.
                            step_id: id_of(run.step),
                            text: text.clone(),
                        });
                    }
                    taken.push(acted(StepWord::Messaged, &run));
                    runner.complete(&mut run, Done::Messaged, &mut rt.used, now_ms);
                    rt.run = Some(run);
                }
                Action::BlockAndTell => {
                    // A reported card is the person's (ADR-0163): it stays in Review or Done, and the leader is told all the same.
                    let reported = matches!(
                        facts.task,
                        TaskFact::Reported | TaskFact::SentToReview | TaskFact::ReviewAccepted
                    );
                    let told = if !reported {
                        set_aside = Some((task.clone(), Some(BLOCKED_REASON)));
                        BLOCKED_NOTICE
                    } else if facts.review == Some(TaskFact::GivenBack) {
                        REVIEW_BACK_NOTICE
                    } else if facts.review == Some(TaskFact::Left) {
                        REVIEW_LOST_NOTICE
                    } else {
                        NO_WAY_ON_NOTICE
                    };
                    notices = leader_notices(s, &task, format!("{told}{task}"));
                    taken.push(acted(StepWord::Blocked, &run));
                    log.push(format!(
                        "flow: {project} {name}: task {task} step {step_id}: blocked"
                    ));
                    runner.complete(&mut run, Done::Blocked, &mut rt.used, now_ms);
                    rt.run = Some(run);
                }
                Action::End(why) => {
                    taken.push(acted(why.into(), &run));
                    log.push(format!(
                        "flow: {project} {name}: task {task}: run ended ({why:?})"
                    ));
                    // Handed to an agent outside the slot: the work goes on without the flow, and the leader hears it. Not when the
                    // agent the flow gave the card to still has it (the work card is gone while its reviewer holds the review).
                    if why == EndWhy::TaskGone
                        && held_by.is_some_and(|holder| {
                            rt.given_agent
                                .as_deref()
                                .is_some_and(|given| given != holder.as_str())
                        })
                    {
                        notices = leader_notices(s, &task, format!("{HANDED_ON_NOTICE}{task}"));
                    }
                    rt.task = None;
                    rt.given_agent = None;
                    rt.review_task = None;
                }
                Action::Paused(p) => {
                    if let Some(state) = flow_state_of(p) {
                        rt.state = state;
                    }
                    if before.run.as_ref().and_then(|r| r.paused).is_none() {
                        log.push(format!(
                            "flow: {project} {name}: task {task} step {step_id}: paused ({p:?})"
                        ));
                    }
                    rt.run = Some(run);
                }
            }
            // A run that just ended frees the flow for its next take.
            if let Some(Phase::Ended(why)) = rt.run.as_ref().map(|r| &r.phase) {
                let why: EndWhy = *why;
                // The step that blocked it said so already: the card's history says it once.
                if let Some(run) = rt.run.as_ref().filter(|_| why != EndWhy::Blocked) {
                    taken.push(acted(why.into(), run));
                }
                log.push(format!(
                    "flow: {project} {name}: task {task}: run ended ({why:?})"
                ));
                rt.run = None;
                rt.task = None;
                rt.given_agent = None;
                rt.review_task = None;
            }
        }
    }
    if rt == *before {
        return None;
    }
    Some(Decision::Write(Write {
        runtime: rt,
        set_aside,
        notices,
        taken,
        to_person,
    }))
}

/// ADR-0176: the least time between two `FlowUseChanged` of one flow; the last count is always sent once it passes.
pub const USE_EVERY_MS: u64 = 5_000;

/// ADR-0176: a flow's use as its writer tells it: the tasks it took since it was enabled and its checks of the last hour at `now_ms`.
pub fn wire_use(used: &FlowUse, now_ms: u64) -> v1::FlowUse {
    v1::FlowUse {
        tasks_taken: used.tasks_taken,
        checks_this_hour: used.checks_this_hour(now_ms),
    }
}

/// ADR-0176: what a board's writer last told of each flow's use, so it tells a change at most every [`USE_EVERY_MS`] and always the
/// last one. Kept in memory: after a restart the first pass tells each count once again.
#[derive(Debug, Default)]
pub struct UseTold {
    /// By project and flow (ADR-0169 Amendment D: several flows a project, each told on its own).
    told: std::collections::BTreeMap<(String, [u8; 32]), Told>,
}

#[derive(Debug, Clone, PartialEq)]
struct Told {
    sha256: [u8; 32],
    used: v1::FlowUse,
    at_ms: u64,
}

impl UseTold {
    /// The `FlowUseChanged` to tell for `project`'s flow in force `sha256`, whose use at `now_ms` is `used`: `Some` when it differs
    /// from the last told (another flow, or another count) and [`USE_EVERY_MS`] passed since that one, which it then becomes.
    pub fn due(
        &mut self,
        project: &str,
        sha256: [u8; 32],
        used: v1::FlowUse,
        now_ms: u64,
    ) -> Option<v1::FlowUseChanged> {
        let key = (project.to_string(), sha256);
        if let Some(last) = self.told.get(&key) {
            if last.sha256 == sha256 && last.used == used {
                return None;
            }
            if now_ms < last.at_ms.saturating_add(USE_EVERY_MS) && now_ms >= last.at_ms {
                return None;
            }
        }
        self.told.insert(
            key,
            Told {
                sha256,
                used,
                at_ms: now_ms,
            },
        );
        Some(use_changed(project, sha256, used))
    }

    /// The `FlowUseChanged` to say again for `project`'s flow `sha256` right after its `FlowChanged` is stated again (a reader starts a
    /// flow's count again on each enable it is told): its use now, zero included, whatever was told before, which it becomes.
    pub fn restated(
        &mut self,
        project: &str,
        sha256: [u8; 32],
        used: v1::FlowUse,
        now_ms: u64,
    ) -> v1::FlowUseChanged {
        self.told.insert(
            (project.to_string(), sha256),
            Told {
                sha256,
                used,
                at_ms: now_ms,
            },
        );
        use_changed(project, sha256, used)
    }

    /// Forgets `project`'s flows, out of force: the next one is told from its first count.
    pub fn forget(&mut self, project: &str) {
        self.told.retain(|(p, _), _| p != project);
    }

    /// Keeps only the projects whose flow is in force.
    pub fn retain(&mut self, mut in_force: impl FnMut(&str) -> bool) {
        self.told.retain(|(project, _), _| in_force(project));
    }

    /// ADR-0169 Amendment D (t-11088 b4a): keeps only the flows in force, each by its project and hash.
    pub fn retain_flows(&mut self, mut in_force: impl FnMut(&str, &[u8; 32]) -> bool) {
        self.told
            .retain(|(project, sha256), _| in_force(project, sha256));
    }
}

fn use_changed(project: &str, sha256: [u8; 32], used: v1::FlowUse) -> v1::FlowUseChanged {
    v1::FlowUseChanged {
        project_id: project.to_string(),
        flow_sha256: sha256.to_vec(),
        r#use: Some(used),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod use_told_tests {
    use super::*;

    const HOUR: u64 = 60 * 60 * 1000;

    fn counts(taken: u32, checks: u32) -> v1::FlowUse {
        v1::FlowUse {
            tasks_taken: taken,
            checks_this_hour: checks,
        }
    }

    // ADR-0176: the checks of the last hour, by the runner's own rule; one leaving the hour lowers the count with nothing else done.
    #[test]
    fn the_wire_use_counts_the_checks_of_the_last_hour() {
        let used = FlowUse {
            tasks_taken: 2,
            checks: vec![1_000, 2_000, 3_000],
            next_take: 0,
        };
        assert_eq!(wire_use(&used, 3_000), counts(2, 3));
        assert_eq!(wire_use(&used, 1_000 + HOUR), counts(2, 2));
        assert_eq!(wire_use(&used, 3_000 + HOUR), counts(2, 0));
        // A time ahead of the writer's clock still counts.
        assert_eq!(wire_use(&used, 500), counts(2, 3));
    }

    // ADR-0176: a change at most every 5 s, the last one always told, another flow at once after the 5 s; what was told is said again.
    #[test]
    fn a_flows_use_is_told_on_a_change_at_most_every_five_seconds_and_always_the_last() {
        let mut told = UseTold::default();
        let sha = [1; 32];
        let first = told
            .due("p", sha, counts(0, 0), 10_000)
            .expect("first count");
        assert_eq!(
            (
                first.project_id.as_str(),
                first.flow_sha256.clone(),
                first.r#use
            ),
            ("p", sha.to_vec(), Some(counts(0, 0)))
        );
        assert!(
            told.due("p", sha, counts(0, 0), 20_000).is_none(),
            "unchanged"
        );
        assert!(told.due("p", sha, counts(1, 0), 21_000).is_some());
        // Within 5 s of the last told: held, then the latest one goes once they pass.
        assert!(told.due("p", sha, counts(1, 1), 22_000).is_none());
        assert!(told.due("p", sha, counts(1, 2), 25_999).is_none());
        let late = told
            .due("p", sha, counts(1, 2), 26_000)
            .expect("the last count");
        assert_eq!(late.r#use, Some(counts(1, 2)));
        // Another project is its own; another flow of the project is a change.
        assert!(told.due("q", sha, counts(1, 2), 26_000).is_some());
        assert!(told.due("p", [2; 32], counts(0, 0), 31_000).is_some());
        // Stated again: the count now, whatever was told, which then holds the next change for 5 s.
        let again = told.restated("p", [2; 32], counts(0, 1), 31_500);
        assert_eq!(again.r#use, Some(counts(0, 1)));
        assert!(told.due("p", [2; 32], counts(0, 1), 31_600).is_none());
        assert!(told.due("p", [2; 32], counts(0, 2), 36_499).is_none());
        // Out of force: forgotten, told again from its first count.
        told.forget("p");
        told.retain(|project| project != "q");
        assert!(told.due("q", [1; 32], counts(1, 2), 36_500).is_some());
        assert!(told.due("p", [2; 32], counts(0, 0), 31_001).is_some());
        // A clock that went back does not hold a change for good.
        assert!(told.due("p", [2; 32], counts(1, 0), 1_000).is_some());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod stop_tests {
    use super::*;

    /// ADR-0169 Amendment E decision 6: each pause has its one word, a state that stopped the whole flow goes before it, and a run that
    /// goes on has none. A refused check's reason is the machine's word only when it is one of the three, and is gone once the flow is
    /// enabled again or the run is stopped, so a second pause never says the first one's.
    #[test]
    fn a_paused_run_says_why_in_one_word() {
        let paused = |state, why| {
            let mut rt = FlowRuntime::enabled([3; 32]);
            rt.state = state;
            rt.task = Some("t-1".into());
            rt.run = Some(run_paused(why));
            rt
        };
        for (why, word) in [
            (Pause::TasksSpent, "tasks"),
            (Pause::StepsSpent, "steps"),
            (Pause::ChecksSpent, "checks"),
            (Pause::Expired, "expired"),
            (Pause::CheckLost, "lost"),
            (Pause::Stopped, "stopped"),
            (Pause::Inconsistent, "inconsistent"),
            (Pause::Refused, "refused"),
        ] {
            assert_eq!(paused(FlowState::Enabled, Some(why)).paused_why(), word);
            assert_eq!(
                paused(FlowState::Stopped, Some(why)).paused_why(),
                "stopped"
            );
            assert_eq!(
                paused(FlowState::Expired, Some(why)).paused_why(),
                "expired"
            );
        }
        assert_eq!(paused(FlowState::Enabled, None).paused_why(), "");
        assert_eq!(
            paused(FlowState::BudgetSpent, Some(Pause::StepsSpent)).paused_why(),
            "steps"
        );
        let mut rt = paused(FlowState::Enabled, Some(Pause::Refused));
        for why in CheckRefusal::ALL {
            assert_eq!(CheckRefusal::of(why.word()), Some(why));
            rt.refused_why = Some(why);
            assert_eq!(rt.paused_why(), why.word());
        }
        for other in ["", "Confinement", "busy", "refused", "<b>"] {
            assert_eq!(CheckRefusal::of(other), None);
        }
        // What only the board can know is never taken from a machine's answer.
        for own in ["untaken", "not_allowed", "earlier", "timeout"] {
            assert_eq!(Checked::refused(Some(own)), Checked::Refused(None));
        }
        assert_eq!(
            Checked::refused(Some("checkout")),
            Checked::Refused(Some(CheckRefusal::Checkout))
        );
        assert_eq!(
            FlowRuntime::enabled_again([3; 32], Some(&rt)).refused_why,
            None
        );
        assert!(rt.stop_task("t-1").is_some());
        assert_eq!(rt.refused_why, None);
    }

    fn run_paused(why: Option<Pause>) -> RunState {
        let flow = agora_core::flow::parse(
            b"format = 1\nname = \"f\"\nslots = [\"d\"]\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n[[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"d\"\nnext = \"take\"\n",
        )
        .unwrap();
        let runner = Runner {
            flow: &flow,
            budget: Budget::resolve(0, 0, 0).unwrap(),
            expires_at_ms: u64::MAX,
            sends_reported_back: false,
            takes_report_back: false,
        };
        let mut run = runner.start(&mut FlowUse::default());
        run.paused = why;
        run
    }

    /// t-15681: the card goes from its agent to another one of the slot while the run waits for the report: the run waits on, for the new
    /// one, with the claim the board holds now. One outside the slot ends it.
    #[test]
    fn a_card_handed_on_inside_its_slot_stays_with_its_run() {
        use crate::broker::{AgentInfo, Limits};
        use agora_protocol::v1::{board_edit::Edit, BoardTaskCreate};
        let flow = agora_core::flow::parse(
            b"format = 1\nname = \"f\"\nslots = [\"d\"]\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n[[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"d\"\nnext = \"wait\"\n[[steps]]\nid = \"wait\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n",
        )
        .unwrap();
        let statement = v1::FlowStatement {
            name: "f".into(),
            bindings: vec![v1::FlowRoleBinding {
                slot: "d".into(),
                to: Some(To::Role(v1::TeamRole::Developer as i32)),
            }],
            ..Default::default()
        };
        let mut team = TeamState::default();
        for (at, name) in ["a", "b"].into_iter().enumerate() {
            let identity = AgentIdentity {
                node: NodeId::new("n"),
                agent: AgentId::new(name),
                first_run: RunId::new([at as u8 + 1; 16]),
            };
            crate::broker::team::set_role(
                &mut team,
                at as u64,
                &identity,
                Some(Role::Developer),
                None,
            )
            .unwrap();
        }
        for (to, goes_on) in [("b", true), ("x", false)] {
            let mut mesh = Mesh::new(Limits::default());
            for name in ["a", "b", "x"] {
                mesh.register(AgentInfo {
                    id: AgentId::new(name),
                    kind: "fixture".into(),
                    node: "n".into(),
                    project: "p".into(),
                    label: name.into(),
                    worktree: String::new(),
                    state: "idle".into(),
                });
            }
            let create = Edit::Create(BoardTaskCreate {
                title: "work".into(),
                ..Default::default()
            });
            let id = mesh.edit_board("p", "owner", create, 0).unwrap();
            mesh.task_claim(&AgentId::new("a"), id.as_str()).unwrap();
            mesh.handoff(&AgentId::new("a"), to, Some(id.as_str()), "s", &[], 0)
                .unwrap();
            let mut run = run_paused(None);
            run.step = 2;
            run.phase = Phase::Waiting { since_ms: 1 };
            run.task_claim_revision = Some(4);
            let mut rt = FlowRuntime::enabled([1; 32]);
            rt.task = Some(id.as_str().into());
            rt.given_agent = Some("a".into());
            rt.run = Some(run);
            let step = StepIn {
                project: "p",
                flow: &flow,
                statement: &statement,
                sha256: [1; 32],
                expires_at_ms: u64::MAX,
                team: &team,
                review_on: false,
                reopen_reported: false,
                claim_revision: Some(7),
                reach: Reach::Machine("n"),
                now_ms: 1000,
                held_elsewhere: &[],
                away_ms: 0,
                hands: None,
            };
            if goes_on {
                // The claim's number is not known yet: the run neither follows without it nor ends; it looks again.
                let early = StepIn {
                    claim_revision: None,
                    ..step
                };
                let seen = decide(&early, &rt, &mesh, &mut || None, &mut Vec::new());
                assert!(matches!(seen, Decision::Wait), "{seen:?}");
            }
            let decided = decide(&step, &rt, &mesh, &mut || None, &mut Vec::new());
            let Decision::Write(w) = decided else {
                panic!("{to}: {decided:?}");
            };
            let after = w.runtime;
            if goes_on {
                assert_eq!(after.given_agent.as_deref(), Some("b"));
                assert_eq!(after.run.as_ref().unwrap().task_claim_revision, Some(7));
                assert_eq!(after.run.as_ref().unwrap().step, 2);
                let said: Vec<_> = w.taken.iter().map(|t| t.why.as_str()).collect();
                assert_eq!(said, ["handed_on"]);
                let again = decide(&step, &after, &mesh, &mut || None, &mut Vec::new());
                assert!(matches!(again, Decision::Wait), "{again:?}");
                // t-15712: neither a wait nor a check that is out counts the time its machine slept.
                let mut out = after.clone();
                out.run.as_mut().unwrap().phase = Phase::CheckSent {
                    run_id: [9; 16],
                    at_ms: 100,
                };
                for (rt, moved) in [(&after, 501), (&out, 600)] {
                    let slept = rt.slept(500, &mesh, "p").unwrap().run.unwrap();
                    let (Phase::Waiting { since_ms: at } | Phase::CheckSent { at_ms: at, .. }) =
                        slept.phase
                    else {
                        panic!("{slept:?}");
                    };
                    assert_eq!(at, moved);
                }
            } else {
                assert_eq!((after.task, after.run), (None, None));
            }
        }
    }

    /// t-15843: the card was handed on and reported before the flow looked. Reported by another agent of the slot, the run goes on with
    /// that agent, so the check is asked of its machine; by one outside the slot the card left the run. Never a check in the folder of the
    /// agent that handed the card on. The same for a review card, whose reviewer may hand it on.
    #[test]
    fn a_check_runs_only_for_the_agent_that_reported_the_card() {
        use crate::broker::{AgentInfo, Limits};
        use agora_protocol::v1::{board_edit::Edit, BoardTaskCreate};
        let flow = agora_core::flow::parse(
            b"format = 1\nname = \"f\"\nslots = [\"d\"]\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n[[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"d\"\nnext = \"wait\"\n[[steps]]\nid = \"wait\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"tests\"\n[[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = [\"true\"]\nnext = \"result\"\n[[steps]]\nid = \"result\"\nkind = \"branch\"\nif_true = \"take\"\nif_false = { to = \"give\", max = 1 }\n",
        )
        .unwrap();
        let statement = v1::FlowStatement {
            name: "f".into(),
            bindings: vec![v1::FlowRoleBinding {
                slot: "d".into(),
                to: Some(To::Role(v1::TeamRole::Developer as i32)),
            }],
            ..Default::default()
        };
        let mut team = TeamState::default();
        for (at, name) in ["a", "b"].into_iter().enumerate() {
            let identity = AgentIdentity {
                node: NodeId::new("n"),
                agent: AgentId::new(name),
                first_run: RunId::new([at as u8 + 1; 16]),
            };
            let role = Some(Role::Developer);
            crate::broker::team::set_role(&mut team, at as u64, &identity, role, None).unwrap();
        }
        for review_on in [false, true] {
            for given_to in [Holder::Task, Holder::Review] {
                for (to, goes_on) in [("a", true), ("b", true), ("x", false)] {
                    let case = format!("review {review_on}, {given_to:?}, reported by {to}");
                    let mut mesh = Mesh::new(Limits::default());
                    if review_on {
                        mesh.enable_review("p");
                    }
                    for name in ["a", "b", "x", "w"] {
                        mesh.register(AgentInfo {
                            id: AgentId::new(name),
                            kind: "fixture".into(),
                            node: "n".into(),
                            project: "p".into(),
                            label: name.into(),
                            worktree: String::new(),
                            state: "idle".into(),
                        });
                    }
                    let mut card = || {
                        let create = Edit::Create(BoardTaskCreate {
                            title: "work".into(),
                            ..Default::default()
                        });
                        mesh.edit_board("p", "owner", create, 0).unwrap()
                    };
                    let (work, review) = (card(), card());
                    let given = match given_to {
                        Holder::Task => &work,
                        Holder::Review => {
                            let worker = AgentId::new("w");
                            mesh.task_claim(&worker, work.as_str()).unwrap();
                            mesh.task_complete(&worker, work.as_str(), "done").unwrap();
                            &review
                        }
                    };
                    let first = AgentId::new("a");
                    mesh.task_claim(&first, given.as_str()).unwrap();
                    if to != "a" {
                        mesh.handoff(&first, to, Some(given.as_str()), "s", &[], 0)
                            .unwrap();
                    }
                    mesh.task_complete(&AgentId::new(to), given.as_str(), "done")
                        .unwrap();
                    let mut run = run_paused(None);
                    run.step = 2;
                    run.phase = Phase::Waiting { since_ms: 1 };
                    run.task_claim_revision = Some(4);
                    run.given_to = given_to;
                    let mut rt = FlowRuntime::enabled([1; 32]);
                    rt.task = Some(work.as_str().into());
                    rt.review_task = (given_to == Holder::Review).then(|| review.as_str().into());
                    rt.given_agent = Some("a".into());
                    rt.run = Some(run);
                    let step = StepIn {
                        project: "p",
                        flow: &flow,
                        statement: &statement,
                        sha256: [1; 32],
                        expires_at_ms: u64::MAX,
                        team: &team,
                        review_on,
                        reopen_reported: false,
                        // A machine's own board numbers no claim of a card in Review.
                        claim_revision: (!review_on).then_some(7),
                        reach: Reach::Machine("n"),
                        now_ms: 1000,
                        held_elsewhere: &[],
                        away_ms: 0,
                        hands: None,
                    };
                    // The step before the check is written first; what follows from it is the check, or the end.
                    let mut asked = None;
                    for _ in 0..4 {
                        match decide(&step, &rt, &mesh, &mut || Some([5; 16]), &mut Vec::new()) {
                            Decision::Write(w) => rt = w.runtime,
                            Decision::Check(c) => {
                                asked = Some(*c);
                                break;
                            }
                            _ => break,
                        }
                    }
                    match (goes_on, asked) {
                        (true, Some(c)) => {
                            assert_eq!(c.request.agent_id, to, "{case}");
                            assert_eq!(c.request.task_id, given.as_str(), "{case}");
                            let run = c.after.run.unwrap();
                            // The board's number is newer than the run's: also the same agent's is the run's now (t-17882).
                            let claim = match (given_to, review_on) {
                                (Holder::Task, false) => Some(7),
                                (Holder::Task, true) if to == "b" => None,
                                _ => Some(4),
                            };
                            assert_eq!(run.task_claim_revision, claim, "{case}");
                        }
                        (false, None) => assert_eq!((rt.task, rt.run), (None, None), "{case}"),
                        (_, asked) => panic!("{case}: {asked:?}"),
                    }
                }
            }
        }
    }

    /// t-15681: who has a card in another's place is judged by one and the same slot: two slots that meet at one wait never mix, and a
    /// message on the way to the wait changes nothing.
    #[test]
    fn a_card_is_handed_on_only_inside_one_slot_of_a_give_that_leads_to_the_wait() {
        let flow = agora_core::flow::parse(
            b"format = 1\nname = \"f\"\nslots = [\"d\", \"e\"]\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n[[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"d\"\nnext = \"tell\"\n[[steps]]\nid = \"tell\"\nkind = \"message\"\nto = \"leader\"\ntext = \"given\"\nnext = \"wait\"\n[[steps]]\nid = \"wait\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\ngiven_back = \"second\"\n[[steps]]\nid = \"second\"\nkind = \"give\"\nslot = \"e\"\nnext = { to = \"wait\", max = 1 }\n",
        )
        .unwrap();
        let bound = |slot: &str, role: v1::TeamRole| v1::FlowRoleBinding {
            slot: slot.into(),
            to: Some(To::Role(role as i32)),
        };
        let statement = v1::FlowStatement {
            name: "f".into(),
            bindings: vec![
                bound("d", v1::TeamRole::Developer),
                bound("e", v1::TeamRole::Reviewer),
            ],
            ..Default::default()
        };
        let mut team = TeamState::default();
        for (at, (name, role)) in [
            ("a", Role::Developer),
            ("b", Role::Developer),
            ("c", Role::Reviewer),
        ]
        .into_iter()
        .enumerate()
        {
            let identity = AgentIdentity {
                node: NodeId::new("n"),
                agent: AgentId::new(name),
                first_run: RunId::new([at as u8 + 1; 16]),
            };
            crate::broker::team::set_role(&mut team, at as u64, &identity, Some(role), None)
                .unwrap();
        }
        let step = StepIn {
            project: "p",
            flow: &flow,
            statement: &statement,
            sha256: [1; 32],
            expires_at_ms: u64::MAX,
            team: &team,
            review_on: false,
            reopen_reported: false,
            claim_revision: Some(7),
            reach: Reach::Machine("n"),
            now_ms: 1000,
            held_elsewhere: &[],
            away_ms: 0,
            hands: None,
        };
        let mut run = run_paused(None);
        run.step = 3;
        run.phase = Phase::Waiting { since_ms: 1 };
        let to = |run: &RunState, who: &str| same_slot(&step, run, "a", &AgentId::new(who));
        assert!(
            to(&run, "b"),
            "a message stands between the give and the wait"
        );
        assert!(!to(&run, "c"), "of the other slot only");
        // Stopped right after the give: the run stands at it.
        run.step = 1;
        run.phase = Phase::Given {
            claim_revision: 7,
            at_ms: 0,
        };
        assert!(to(&run, "b"));
        assert!(!to(&run, "c"));
    }

    /// Amendment G decision 3: a card in hand that waits for an agent comes before a new one: only a free agent more than such cards lets the
    /// flow take. One that is paused, whose give is out, or that an agent works on waits for nobody.
    #[test]
    fn a_card_that_waits_for_an_agent_comes_before_a_new_one() {
        let flow = agora_core::flow::parse(
            b"format = 1\nat_once = 4\nname = \"f\"\nslots = [\"d\"]\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n[[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"d\"\nnext = \"wait\"\n[[steps]]\nid = \"wait\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n",
        )
        .unwrap();
        let card = |task: &str, run: RunState| {
            let mut rt = FlowRuntime::enabled([1; 32]);
            (rt.task, rt.run) = (Some(task.into()), Some(run));
            rt
        };
        let mut works = run_paused(None);
        works.step = 2;
        works.phase = Phase::Waiting { since_ms: 1 };
        let runs = FlowRuns::of_cards(
            card("t-1", works),
            &[
                card("t-2", run_paused(Some(Pause::Refused))),
                card("t-3", run_paused(None)),
                card("t-4", run_paused(None)),
            ],
        )
        .unwrap();
        let mesh = Mesh::new(crate::broker::Limits::default());
        let hands = |given: Option<(String, String)>, n: usize| {
            let free = ["a", "b", "c"].into_iter().take(n).map(str::to_string);
            Hands::of(&mesh, "p", (&runs, &flow), [&runs], given, free.collect())
        };
        // a, b and c are of the slot d, and x is of e alone.
        let of = |slot: &str| -> Vec<AgentId> {
            let ids: &[&str] = if slot == "d" {
                &["a", "b", "c"]
            } else {
                &["x"]
            };
            ids.iter().copied().map(AgentId::new).collect()
        };
        let slots: Vec<String> = hands(None, 2).waits.into_iter().map(|w| w.slot).collect();
        assert_eq!(slots, ["d", "d"]);
        assert!(!hands(None, 2).one_free(&mesh, "d", of));
        assert!(hands(None, 3).one_free(&mesh, "d", of));
        let mut other = hands(None, 1);
        other.free.insert("x".into());
        assert!(other.one_free(&mesh, "e", of), "of another slot");
        // One give is out to a: b is for the other card, c for a new one.
        let out = || Some(("t-3".to_string(), "a".to_string()));
        assert!(!hands(out(), 2).one_free(&mesh, "d", of));
        assert!(hands(out(), 3).one_free(&mesh, "d", of));
    }

    /// Each waiting run counts for one agent that may serve it, whichever way round they are looked at.
    #[test]
    fn as_many_waiting_runs_as_can_be_find_an_agent() {
        let ids = |s: &str| -> Vec<AgentId> { s.chars().map(AgentId::new).collect() };
        for (waits, free, but, want) in [
            (vec!["ab", "a"], "ab", None, 2),
            (vec!["ab", "a"], "ab", Some("b"), 1),
            (vec!["", "a"], "ab", Some("b"), 1),
            (vec!["abc", "ab", "a"], "abc", None, 3),
            (vec!["a", "a"], "ab", None, 1),
            (vec![], "a", None, 0),
        ] {
            let of: Vec<Vec<AgentId>> = waits.iter().map(|w| ids(w)).collect();
            let but = but.map(AgentId::new);
            assert_eq!(served(&of, &ids(free), but.as_ref()), want, "{waits:?}");
        }
    }

    /// t-15675: a flow's move to Doing leaves a card its agent holds with that agent; a move to To do takes it back, as before.
    #[test]
    fn a_move_to_doing_never_takes_a_held_card_from_its_agent() {
        use crate::broker::{AgentInfo, Limits};
        use agora_protocol::v1::{board_edit::Edit, BoardTaskCreate};
        let mut mesh = Mesh::new(Limits::default());
        let a = AgentId::new("node/a");
        mesh.register(AgentInfo {
            id: a.clone(),
            kind: "fixture".into(),
            node: "node".into(),
            project: "p".into(),
            label: "a".into(),
            worktree: String::new(),
            state: "idle".into(),
        });
        let create = Edit::Create(BoardTaskCreate {
            title: "work".into(),
            ..Default::default()
        });
        let id = mesh.edit_board("p", "owner", create, 0).unwrap();
        mesh.task_claim(&a, id.as_str()).unwrap();
        for (column, aside) in [("doing", false), ("todo", true), ("blocked", true)] {
            let text = format!(
                "format = 1\nname = \"f\"\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"move\"\n[[steps]]\nid = \"move\"\nkind = \
                 \"move\"\ncolumn = \"{column}\"\nnext = \"take\"\n"
            );
            let flow = agora_core::flow::parse(text.as_bytes()).unwrap();
            let mut run = run_paused(None);
            run.step = 1;
            let mut rt = FlowRuntime::enabled([1; 32]);
            rt.task = Some(id.as_str().into());
            rt.given_agent = Some("node/a".into());
            rt.run = Some(run);
            let step = StepIn {
                project: "p",
                flow: &flow,
                statement: &v1::FlowStatement::default(),
                sha256: [1; 32],
                expires_at_ms: u64::MAX,
                team: &TeamState::default(),
                review_on: true,
                reopen_reported: false,
                claim_revision: None,
                reach: Reach::Anywhere,
                now_ms: 1000,
                held_elsewhere: &[],
                away_ms: 0,
                hands: None,
            };
            let decided = decide(&step, &rt, &mesh, &mut || Some([7; 16]), &mut Vec::new());
            let Decision::Write(w) = decided else {
                panic!("{column}: {decided:?}");
            };
            assert_eq!(w.set_aside.is_some(), aside, "{column}");
            let moved = w.taken.iter().find(|t| t.step_id == "move").unwrap();
            assert_eq!(
                moved.why.as_str(),
                if column == "blocked" {
                    "set_aside"
                } else {
                    "moved"
                }
            );
            if column == "blocked" {
                assert!(BLOCKED_NOTICE.starts_with("The flow set this task aside"));
            }
        }
    }

    /// t-6653: the owner's Stop of one task's run ends that run, by the task or by the review task the flow made for it; both are kept
    /// for the next take to pass over, at most [`MAX_STOPPED`], the oldest first out; a task the flow does not hold stops nothing.
    #[test]
    fn a_stop_of_one_tasks_run_ends_it_and_keeps_the_task_out_of_the_next_take() {
        let mut rt = FlowRuntime::enabled([3; 32]);
        assert_eq!(rt.stop_task("t-1"), None, "nothing in hand");
        rt.task = Some("t-1".into());
        rt.review_task = Some("t-2".into());
        rt.given_agent = Some("dev".into());
        assert_eq!(rt.stop_task("t-9"), None, "not this flow's run");
        let stopped = rt.stop_task("t-2").unwrap();
        assert_eq!(
            (stopped.task.as_str(), stopped.review_task.as_deref()),
            ("t-1", Some("t-2"))
        );
        assert_eq!(
            (rt.task.clone(), rt.run.clone(), rt.review_task.clone()),
            (None, None, None)
        );
        assert_eq!(rt.given_agent, None);
        assert_eq!(rt.stopped, vec!["t-1".to_string(), "t-2".to_string()]);
        // The same flow enabled again keeps them; another flow starts without.
        assert_eq!(
            FlowRuntime::enabled_again([3; 32], Some(&rt)).stopped,
            rt.stopped
        );
        assert!(FlowRuntime::enabled_again([4; 32], None).stopped.is_empty());
        // t-15681: the checks of the last hour count on, so "in an hour" stays true; tasks start afresh.
        rt.used = FlowUse {
            tasks_taken: 4,
            checks: vec![1, 2],
            next_take: 0,
        };
        let again = FlowRuntime::enabled_again([3; 32], Some(&rt)).used;
        assert_eq!((again.tasks_taken, again.checks), (0, vec![1, 2]));
        for n in 3..(3 + MAX_STOPPED) {
            rt.task = Some(format!("t-{n}"));
            rt.stop_task(&format!("t-{n}")).unwrap();
        }
        assert_eq!(rt.stopped.len(), MAX_STOPPED);
        assert!(
            !rt.stopped.contains(&"t-1".to_string()),
            "the oldest went first"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{had_it_last, CardNote, StepWord, Taken, MAX_CARD_NOTE};

    /// t-17069: the last flow that had a card before this run, by the card's lines, the newest first.
    #[test]
    fn the_flow_that_had_a_card_last_is_the_one_before_this_run() {
        let ours = "flow:triage";
        let taken = Taken {
            task: "t-1".into(),
            step_id: "take".into(),
            why: StepWord::Taken,
            went_back: 0,
        };
        let ended = (ours, "read · blocked · went back 0");
        let took = (ours, "take · taken · went back 0");
        let other = ("flow:other", "take · blocked · went back 0");
        let person = ("", "take · taken · went back 0");
        let had = |lines: &[(&str, &str)], new: bool| {
            let taken = if new {
                std::slice::from_ref(&taken)
            } else {
                &[]
            };
            had_it_last(lines.iter().copied(), "triage", taken)
        };
        assert!(had(&[ended, took], true));
        assert!(had(&[person, ended, took], true), "a person's line is none");
        assert!(!had(&[], true), "the first run");
        assert!(!had(&[other, ended, took], true));
        assert!(had(&[took, ended, took], false), "taken a pass earlier");
        assert!(!had(&[took, other, ended], false));
        assert!(!had(&[took], false), "the first run");
        assert!(!had(&[ended], false), "its beginning is not there any more");
    }

    /// t-13522: a card says the note and the check's output apart, and both in one as before; the three agree when they are cut.
    #[test]
    fn a_cards_note_and_its_checks_output_are_said_apart() {
        let of = |note, tail| {
            let c = CardNote::of(note, tail);
            (c.both, c.note, c.output)
        };
        let words = |a: &str, b: &str, c: &str| (a.to_owned(), b.to_owned(), c.to_owned());
        assert_eq!(of(None, None), words("", "", ""));
        assert_eq!(of(Some("a\n\nb"), None), words("a\n\nb", "a\n\nb", ""));
        assert_eq!(
            of(Some("a\n\nb"), Some("c")),
            words("a\n\nb\n\nc", "a\n\nb", "c")
        );
        assert_eq!(of(None, Some("c")), words("\n\nc", "", "c"));
        let e = "é".repeat(MAX_CARD_NOTE);
        for note in ["", "a", "ab", &e[..MAX_CARD_NOTE - 2], &e] {
            let (both, note, output) = of(Some(note), Some(&e));
            assert!(both.len() <= MAX_CARD_NOTE);
            assert!(note.len() + output.len() <= MAX_CARD_NOTE);
            assert!(format!("{note}\n\n{output}").starts_with(&both));
            assert!(e.starts_with(&output));
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod person_table;
