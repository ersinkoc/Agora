//! ADR-0169 (t-6269 S3d-2a): one step of a flow's run, decided from a board as it was committed, the same for a machine's own board and
//! for the hub's shared one. [`decide`] reads the flow, the owner's statement, the run kept with the board ([`FlowRuntime`]) and the
//! board's cards ([`Mesh`]), asks the pure runner ([`agora_core::flow_run::Runner`]) what comes next and says what to do: nothing yet,
//! write the run (with a card set aside in the same commit, and notices to send after it), make a review task, give a card, or send a
//! check. It holds no lock, writes nothing and sends nothing: the board's owner commits what it decided, under its own locks, and
//! checks before each step that the flow still runs there (the machine's policy, the owner's device).
//!
//! Facts are read from the committed board, never from events or from what an agent wrote, so a restart misses none.

use agora_core::flow::{AskFor, Flow, Kind, MessageTo, MoveColumn, TakeColumn, WaitFor};
use agora_core::flow_run::{
    Action, Budget, Done, EndWhy, Facts, FlowUse, GiveTarget, Holder, Idle, Note, Pause, Phase,
    RunState, Runner, TaskFact,
};
use agora_core::team::{AgentIdentity, Role, TeamState};
use agora_core::{AgentId, NodeId, RunId};
use agora_protocol::v1::{self, flow_role_binding::To, FlowState, TaskFlowRunState};

use crate::broker::{Mesh, TaskStatus};

/// The reason a flow's Blocked carries (fixed text: the window shows it as the flow's, ADR-0169).
pub const BLOCKED_REASON: &str = "blocked";
/// The leader's notice when the flow blocks a card (a loop used up, or a card given back with nowhere set to go).
const BLOCKED_NOTICE: &str = "The flow moved this task to Blocked and stopped working on it: ";
/// S3d-3b-2: what a shared project's flow tells its leader when every agent it could give `task` to has its plan limit nearly used.
const SPENT_NOTICE: &str =
    "The flow is waiting to give a task, because every agent it could give it to has its plan limit nearly used: ";

/// The flow's post to the leader about `task` whose give waits on plan limits (S3d-3b-2), with the flow's other posts' words.
pub fn spent_notice(task: &str) -> String {
    format!("{SPENT_NOTICE}{task}")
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
}

impl FlowRuntime {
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
        }
    }
}

impl FlowRuntime {
    /// ADR-0169 decision 5: the run of a flow just enabled. The same flow enabled again (`same`, what it did before) keeps the task in
    /// hand and where the next take starts, and its paused run goes on (t-6003 Q4); another one starts afresh, with a fresh budget.
    pub fn enabled_again(sha256: [u8; 32], same: Option<&FlowRuntime>) -> Self {
        let mut runtime = Self::enabled(sha256);
        if let Some(old) = same {
            runtime.used.next_take = old.used.next_take;
            runtime.task = old.task.clone();
            runtime.run = old.run.clone().map(|mut run| {
                run.resume();
                run
            });
            runtime.given_agent = old.given_agent.clone();
            runtime.review_task = old.review_task.clone();
        }
        runtime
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

    /// t-6003 S3b-3c (ADR-0169 decision 7): what the card of the task in hand, and of the review task the flow made for it, shows.
    pub fn card(&self, statement: &v1::FlowStatement) -> v1::TaskFlowRun {
        let run = self.run.as_ref();
        let step_id = run
            .and_then(|r| {
                let flow = agora_core::flow::parse(&statement.flow).ok()?;
                flow.steps.get(r.step).map(|s| s.id.clone())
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
        v1::TaskFlowRun {
            name: statement.name.clone(),
            flow_sha256: self.sha256.to_vec(),
            step_id,
            loop_count: run.map_or(0, |r| r.loop_count),
            last_note: run.map(card_note).unwrap_or_default(),
            state: state as i32,
        }
    }
}

/// The most of a card's flow note (`TaskFlowRun.last_note`).
const MAX_CARD_NOTE: usize = 1024;

/// A card's flow note: the last edge's note and, when that edge keeps it for the next give, the check's output tail after a blank line
/// (untrusted, already redacted by the node; the window shows what follows the first blank line as the output), at most
/// [`MAX_CARD_NOTE`] bytes cut on a character.
fn card_note(run: &RunState) -> String {
    let mut note = run.last_note.clone().unwrap_or_default();
    if let Some(tail) = run.carried.as_ref().and_then(|c| c.tail.as_deref()) {
        note.push_str("\n\n");
        note.push_str(tail);
    }
    let end = note.floor_char_boundary(MAX_CARD_NOTE);
    note.truncate(end);
    note
}

/// What a board's writer heard of the check its run sent.
#[derive(Debug, Clone, PartialEq)]
pub enum Checked {
    /// The check ran: its outcome, and its output's last part (untrusted, redacted by the machine) when there was any.
    Ran { outcome: bool, tail: Option<String> },
    /// The machine refused it, or it ran past its time there.
    Refused,
    /// No answer will come (none in time, or the link to its machine went): as after a restart, the check is not sent again by itself.
    Lost,
}

/// Takes the answer to the check `run_id` into `rt`'s run, only while the flow runs and its run waits on that check, unpaused. A check
/// that ran moves the run along its branch, with the history entry of the check (`passed` or `failed`); a refused one pauses the run
/// (refused), and a lost one pauses it as a restart does ([`agora_core::flow_run::Pause::CheckLost`]). `None` when nothing waits on
/// it (the answer is dropped); else the history to record with the run, the same for a machine's own board and the hub's.
pub fn check_answered(
    rt: &mut FlowRuntime,
    flow: &Flow,
    statement: &v1::FlowStatement,
    expires_at_ms: u64,
    run_id: [u8; 16],
    answer: Checked,
) -> Option<Vec<Taken>> {
    if !waits_on_check(rt) {
        return None;
    }
    let task = rt.task.clone()?;
    let run = rt.run.as_mut()?;
    if !matches!(run.phase, Phase::CheckSent { run_id: sent, .. } if sent == run_id) {
        return None;
    }
    match answer {
        Checked::Ran { outcome, tail } => {
            let b = statement.budget.unwrap_or_default();
            let runner = Runner {
                flow,
                budget: Budget::resolve(b.tasks, b.steps_per_task, b.checks_per_hour)?,
                expires_at_ms,
                sends_reported_back: false,
            };
            let entry = Taken {
                task,
                step_id: flow.steps.get(run.step)?.id.clone(),
                why: if outcome { "passed" } else { "failed" },
                went_back: run.loop_count,
            };
            runner
                .check_result(run, run_id, outcome, tail, &mut rt.used)
                .then(|| vec![entry])
        }
        // Back at the check's step, so the owner's resume sends it again (t-6269).
        Checked::Refused => {
            run.refuse_check();
            Some(Vec::new())
        }
        Checked::Lost => {
            run.lose_check();
            Some(Vec::new())
        }
    }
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
}

/// A notice to send once the step is committed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub to: AgentId,
    /// The machine the agent runs on (a node's own board tells its own agents only).
    pub node: NodeId,
    /// The flow's name, which the notice names.
    pub flow: String,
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
    pub reach: Reach<'a>,
    pub now_ms: u64,
}

/// A step the run took on its task, for the task's history (ADR-0169 Amendment A decision 5, `FLOW_STEP`): the step it left by a
/// board fact, or acted at, and why (the fact read, the action, or how the run ended), with the back edges taken in the run so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub task: String,
    pub step_id: String,
    pub why: &'static str,
    pub went_back: u32,
}

/// The word a history entry says for a fact the run read.
fn fact_word(fact: TaskFact) -> &'static str {
    match fact {
        TaskFact::Open => "open",
        TaskFact::Held => "held",
        TaskFact::Reported => "reported",
        TaskFact::GivenBack => "given_back",
        TaskFact::ReviewAccepted => "review_accepted",
        TaskFact::ReviewReturned => "review_returned",
        TaskFact::Gone => "gone",
    }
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
    /// The steps taken, for the task's history (a node's own board does not record them yet).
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
    /// The give step's role slot, as the flow's TOML names it (the hub's `FlowGive.slot`).
    pub slot: String,
    pub note: Option<Note>,
    /// The run as it is with the give recorded (its claim revision and agent filled in at the commit).
    pub after: FlowRuntime,
    /// The steps the run passed on its way to the give.
    pub taken: Vec<Taken>,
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
        // A returned Review opens the card again.
        TaskStatus::Open if asking_review => TaskFact::ReviewReturned,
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
        TaskStatus::Review => TaskFact::Reported,
        // Done by a person's own move (no agent) left the run; otherwise its Review was accepted, or there is none on this board.
        TaskStatus::Done => match (&entry.owner, review_on) {
            (None, _) => TaskFact::Gone,
            (Some(_), true) => TaskFact::ReviewAccepted,
            (Some(_), false) => TaskFact::Reported,
        },
    }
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

/// A role from the wire.
fn role_of(value: i32) -> Option<Role> {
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
fn identity_of(wire: &v1::TeamAgentIdentity) -> Option<AgentIdentity> {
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
        sends_reported_back: false,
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
            Idle::Paused(p) => {
                rt.state = flow_state_of(p)?;
                log.push(format!("flow: {project} {name}: paused ({p:?})"));
            }
            Idle::Take { column, label } => {
                let found =
                    mesh.flow_next_task(project, column == TakeColumn::Blocked, label.as_deref())?;
                log.push(format!(
                    "flow: {project} {name}: took task {}",
                    found.as_str()
                ));
                taken.push(Taken {
                    task: found.as_str().to_string(),
                    step_id: id_of(rt.used.next_take),
                    why: "taken",
                    went_back: 0,
                });
                rt.run = Some(runner.start(&mut rt.used));
                rt.task = Some(found.as_str().to_string());
                rt.given_agent = None;
                rt.review_task = None;
            }
        },
        Some(mut run) => {
            let task = rt.task.clone()?;
            let facts = {
                let asking = asks_review(flow, &run);
                let given = rt.given_agent.as_deref();
                Facts {
                    task: fact_of(mesh, project, &task, given, asking, s.review_on),
                    review: rt
                        .review_task
                        .as_deref()
                        .map(|r| fact_of(mesh, project, r, given, false, s.review_on)),
                }
            };
            let step_id = id_of(run.step);
            let at = run.step;
            let action = runner.advance(&mut run, facts, &mut rt.used, now_ms);
            // The step the run left by a board fact on its way (one record for the edges it followed in this pass).
            if run.step != at && !matches!(action, Action::End(_)) {
                taken.push(Taken {
                    task: task.clone(),
                    step_id: step_id.clone(),
                    why: fact_word(facts.task),
                    went_back: run.loop_count,
                });
            }
            let acted = |why: &'static str, run: &RunState| Taken {
                task: task.clone(),
                step_id: id_of(run.step),
                why,
                went_back: run.loop_count,
            };
            match action {
                // The task itself: given outside the lock, the run that records it with its claim.
                Action::Give {
                    slot,
                    target: GiveTarget::Task { reopen: false },
                    note,
                } => {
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
                    after.run = Some(given);
                    let mut candidates = slot_agents(s.team, statement, &slot, s.reach);
                    candidates.sort_by_key(|i| mesh.claimed_task(&i.agent).is_some());
                    // Recorded with the claim that makes the give (the hub's history; a node's own board writes none yet).
                    taken.push(acted("given", &run));
                    return Some(Decision::Give(Box::new(Give {
                        task,
                        candidates,
                        slot,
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
                    let mut candidates = slot_agents(s.team, statement, &slot, s.reach);
                    // One that held the task may not review it (the claim refuses it): the others first.
                    candidates.sort_by_key(|i| {
                        (
                            mesh.check_task_claim(&i.agent, &review).is_err(),
                            mesh.claimed_task(&i.agent).is_some(),
                        )
                    });
                    taken.push(acted("given", &run));
                    return Some(Decision::Give(Box::new(Give {
                        task: review,
                        candidates,
                        slot,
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
                // A reported task sent back is never given here (Q7(b) is off).
                Action::Wait { .. } | Action::Give { .. } => rt.run = Some(run),
                Action::Move { column } => {
                    let reason = match column {
                        MoveColumn::Blocked => Some(BLOCKED_REASON),
                        // Refused at enable on a machine's own board (`runnable_on_node_board`); a give makes a card Doing.
                        MoveColumn::Todo | MoveColumn::Doing => None,
                    };
                    set_aside = Some((task.clone(), reason));
                    taken.push(acted("moved", &run));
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
                            text: text.clone(),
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
                    taken.push(acted("messaged", &run));
                    runner.complete(&mut run, Done::Messaged, &mut rt.used, now_ms);
                    rt.run = Some(run);
                }
                Action::BlockAndTell => {
                    set_aside = Some((task.clone(), Some(BLOCKED_REASON)));
                    notices = recipients(s.team, statement, &MessageTo::Leader, s.reach)
                        .into_iter()
                        .map(|i| Notice {
                            to: i.agent,
                            node: i.node,
                            flow: name.to_string(),
                            text: format!("{BLOCKED_NOTICE}{task}"),
                        })
                        .collect();
                    taken.push(acted("blocked", &run));
                    log.push(format!(
                        "flow: {project} {name}: task {task} step {step_id}: blocked"
                    ));
                    runner.complete(&mut run, Done::Blocked, &mut rt.used, now_ms);
                    rt.run = Some(run);
                }
                Action::End(why) => {
                    taken.push(acted(crate::flow_store::end_word(why), &run));
                    log.push(format!(
                        "flow: {project} {name}: task {task}: run ended ({why:?})"
                    ));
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
                if let Some(run) = rt.run.as_ref() {
                    taken.push(acted(crate::flow_store::end_word(why), run));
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
    told: std::collections::BTreeMap<String, Told>,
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
        if let Some(last) = self.told.get(project) {
            if last.sha256 == sha256 && last.used == used {
                return None;
            }
            if now_ms < last.at_ms.saturating_add(USE_EVERY_MS) && now_ms >= last.at_ms {
                return None;
            }
        }
        self.told.insert(
            project.to_string(),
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
            project.to_string(),
            Told {
                sha256,
                used,
                at_ms: now_ms,
            },
        );
        use_changed(project, sha256, used)
    }

    /// Forgets `project`'s flow, out of force: the next one is told from its first count.
    pub fn forget(&mut self, project: &str) {
        self.told.remove(project);
    }

    /// Keeps only the projects whose flow is in force.
    pub fn retain(&mut self, mut in_force: impl FnMut(&str) -> bool) {
        self.told.retain(|project, _| in_force(project));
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
