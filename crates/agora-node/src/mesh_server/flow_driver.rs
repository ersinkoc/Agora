//! ADR-0169 (t-6003 S3b-3a): the driver of the flows enabled on this node's own board. A pass reads each flow and its run as the board
//! committed them, asks the pure runner ([`agora_core::flow_run::Runner`]) what comes next, and writes the run with the board change it
//! makes in one durable commit ([`super::local_board::flows`]); a notice goes out only after that commit. Facts are read from the
//! committed board, never from events or from what an agent wrote, so a restart misses none.
//!
//! This step drives `take`, `give` (S3b-3b), `wait`, `branch`, `message`, `move`, the block-and-tell of a spent loop or a give-back,
//! `ask` for a Review, `check` (S3b-3c), the end of a run, a spent budget and the expiry. A give after the task was reported gives a
//! review task the flow makes for it (t-6003 Q7(a), ADR-0155's review independence): made first, with the run that names it, then given
//! as the task itself is.
//!
//! A check is written as sent before it leaves (a restart then pauses its run, never sends it again), and goes to this machine's own
//! [`crate::flow_checks::FlowChecks`] with no lock held. Its answer comes back on the check's thread into a queue the next pass reads:
//! the run takes it only for the check it waits on, once; a refusal or a timeout pauses it (t-6003 Q5).
//!
//! A give is made by the daemon's control layer ([`FlowGives`]) outside the board's lock, since a dispatch claims under it; its claim and
//! the run that records it are one durable commit ([`super::local_board::LocalBoards::give_flow_claim`]), so a restart never gives twice.
//! On a machine's own board (t-6003 Q9) "To do" is an open card with no release reason and "Blocked" one given back with a reason.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use agora_core::flow::{AskFor, Flow, Kind, MessageTo, MoveColumn, TakeColumn, WaitFor};
use agora_core::flow_run::{
    Action, Budget, Done, EndWhy, Facts, GiveTarget, Holder, Idle, Note, Pause, Phase, RunState,
    Runner, TaskFact,
};
use agora_core::team::{AgentIdentity, Role};
use agora_core::AgentId;
use agora_mesh::broker::{Mesh, TaskStatus};
use agora_protocol::v1::{self, flow_role_binding::To, FlowState};

use super::local_board::flows::{BoardChange, FlowRuntime};
use super::{DispatchClaim, MeshServer};

/// How often the driver looks at the flows with nothing to wake it: a wait's `seconds`, the expiry, a card that became ready.
pub(crate) const TICK: std::time::Duration = std::time::Duration::from_secs(1);
/// The most steps one pass takes for one flow, so a busy flow never holds the board's lock for long; the next tick goes on.
const STEPS_PER_PASS: usize = 16;
/// The reason a flow's Blocked carries (fixed text: the window shows it as the flow's, ADR-0169).
pub(crate) const BLOCKED_REASON: &str = "blocked";
/// The leader's notice when the flow blocks a card (a loop used up, or a card given back with nowhere set to go).
const BLOCKED_NOTICE: &str = "The flow moved this task to Blocked and stopped working on it: ";

/// Why a flow's step may not run on this machine now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlowHalt {
    /// The machine's `flow` policy is `off` (ADR-0169 decision 6).
    PolicyOff,
    /// The owner's statement is no longer vouched for here: its signing device was removed or limited, or it was altered.
    Signature,
}

/// The daemon's check of a flow's statement before each step, at a time by this machine's clock. Until it is set, no flow runs.
pub(crate) type FlowGuard =
    Box<dyn Fn(&v1::FlowStatement, u64) -> Result<(), FlowHalt> + Send + Sync>;

/// ADR-0169 decision 3 (t-6003 S3b-3b): a give a flow's step asks for, made by the daemon's control layer outside the board's lock, as
/// a leader's give is (ADR-0155): the machine's `flow` policy, the owner's statement checked again, an agent running now under the
/// identity bound to the slot, `include_skip_permissions`, the give rates, then the dispatch with [`Self::claim`] as its claim.
pub(crate) struct FlowGive<'a> {
    pub(crate) project: &'a str,
    pub(crate) task: &'a str,
    /// The flow's name: the give is by `flow:<name>`, and counted against the rates under it.
    pub(crate) flow: &'a str,
    pub(crate) sha256: [u8; 32],
    pub(crate) team_version: u64,
    pub(crate) expires_at_ms: u64,
    pub(crate) statement: &'a v1::FlowStatement,
    /// The team's agents of this machine bound to the step's slot, the ones that hold no card first.
    pub(crate) candidates: &'a [AgentIdentity],
    pub(crate) now_ms: u64,
    /// Claims the card for an agent with the run that records the give, in one commit: the dispatch's claim.
    pub(crate) claim:
        &'a mut dyn FnMut(&str, &AgentId) -> Result<DispatchClaim, agora_protocol::Error>,
    /// Set once [`Self::claim`] committed: the give is made, whatever its delivery does, and no other agent is tried.
    pub(crate) claimed: &'a std::cell::Cell<bool>,
}

/// Why a flow's give was not made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlowGiveRefusal {
    /// Not now (no bound agent running, the rates, every agent busy): the run waits and tries again.
    Wait(&'static str),
    /// Not here (the machine's policy, the statement, an agent that skips permissions): the run pauses for the owner.
    Refused(&'static str),
}

/// Who makes a flow's gives: the daemon's control layer, set once.
pub(crate) trait FlowGives: Send + Sync {
    /// The agent the card was given to.
    fn flow_give(&self, give: &mut FlowGive<'_>) -> Result<AgentId, FlowGiveRefusal>;
}

/// The flows the driver has read, by their hash: a flow's bytes never change under one hash, so each is read once. It also keeps
/// which flows it found halted, and why each give waits, so a reason is written once.
#[derive(Default)]
pub(crate) struct FlowCache {
    flows: HashMap<[u8; 32], Option<Arc<Flow>>>,
    halted: HashMap<String, FlowHalt>,
    waiting: HashMap<String, &'static str>,
}

impl FlowCache {
    fn get(&mut self, sha256: [u8; 32], bytes: &[u8]) -> Option<Arc<Flow>> {
        if self.flows.len() > 64 {
            self.flows.clear();
        }
        self.flows
            .entry(sha256)
            .or_insert_with(|| agora_core::flow::parse(bytes).ok().map(Arc::new))
            .clone()
    }
}

/// A notice to send once the step is committed.
struct Notice {
    to: agora_core::AgentId,
    /// The flow's name, which the notice names.
    flow: String,
    text: String,
}

/// What a step of a flow came to.
enum Step {
    /// Written, with the notices to send after the commit.
    Wrote(Vec<Notice>),
    /// A give to make outside the board's lock.
    Give(Box<PendingGive>),
    /// A check to write as sent, then send outside the board's lock.
    Check(Box<PendingCheck>),
}

/// A check the driver read under the board's lock.
struct PendingCheck {
    project: String,
    name: String,
    run_id: [u8; 16],
    request: v1::FlowCheckRun,
    /// The flow's runtime as it was read, and with the check recorded as sent.
    before: FlowRuntime,
    after: FlowRuntime,
}

/// A check's answer, for the flow of `project` whose run waits on `run_id`.
pub(crate) struct CheckAnswer {
    project: String,
    run_id: [u8; 16],
    result: Result<v1::FlowCheckResult, agora_protocol::Error>,
}

/// Whether `rt`'s run waits on a check it sent.
fn waits_on_check(rt: &FlowRuntime) -> bool {
    rt.state == FlowState::Enabled
        && rt
            .run
            .as_ref()
            .is_some_and(|r| r.paused.is_none() && matches!(r.phase, Phase::CheckSent { .. }))
}

/// A give the driver read under the board's lock, to be made after it is let go.
struct PendingGive {
    project: String,
    task: String,
    statement: v1::FlowStatement,
    sha256: [u8; 32],
    expires_at_ms: u64,
    candidates: Vec<AgentIdentity>,
    note: Option<Note>,
    /// The flow's runtime as it was read, and as it is with the give recorded (its claim revision and agent filled in at the commit).
    before: FlowRuntime,
    after: FlowRuntime,
}

/// The state a pause of the whole flow leaves it in.
fn flow_state_of(p: Pause) -> Option<FlowState> {
    match p {
        Pause::Expired => Some(FlowState::Expired),
        Pause::TasksSpent => Some(FlowState::BudgetSpent),
        _ => None,
    }
}

/// What the task is to the run, from the board as it was committed (t-6003 Q9 and ADR-0169 "wait").
fn fact_of(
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
fn ready_review(mesh: &Mesh, project: &str, review: &str, task: &str) -> bool {
    mesh.board_task(project, review).is_ok_and(|e| {
        e.status == TaskStatus::Open
            && e.reviews.as_ref().is_some_and(|r| r.as_str() == task)
            && e.fields
                .as_ref()
                .is_none_or(|f| !f.archived && f.release_reason.is_empty())
    })
}

/// Whether the run stands at a step that waits for a person's Review decision.
fn asks_review(flow: &Flow, run: &RunState) -> bool {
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

impl MeshServer {
    /// Starts the driver's thread: a pass every [`TICK`] until the mesh server stops or is gone.
    pub(crate) fn spawn_flow_driver(self: &Arc<Self>) -> std::io::Result<()> {
        let me: Weak<Self> = Arc::downgrade(self);
        let stop = Arc::clone(&self.stop);
        std::thread::Builder::new()
            .name("agora-flows".into())
            .spawn(move || {
                let mut cache = FlowCache::default();
                while !stop.load(std::sync::atomic::Ordering::Acquire) {
                    std::thread::sleep(TICK);
                    let Some(me) = me.upgrade() else {
                        return;
                    };
                    me.drive_flows(crate::grants::now_ms(), &mut cache);
                }
            })
            .map(|_| ())
    }

    /// Sets what each flow's step is checked against (the daemon, once).
    pub(crate) fn set_flow_guard(&self, guard: FlowGuard) {
        let _ = self.flow_guard.set(guard);
    }

    /// Sets who makes a flow's gives (the daemon, once).
    pub(crate) fn set_flow_gives(&self, gives: Arc<dyn FlowGives>) {
        let _ = self.flow_gives.set(gives);
    }

    /// One pass over the flows enabled on this node's board, at `now_ms`. Returns how many steps it wrote.
    ///
    /// Each step takes the board's lock for itself and lets it go (agent-224 on S3b-3a), so a busy flow never holds agents' claims back
    /// for more than one durable write. Lock order, as everywhere in the mesh server: the local boards first, then the broker (`mesh`);
    /// the broker's lock is never held when the boards' is taken.
    pub(crate) fn drive_flows(&self, now_ms: u64, cache: &mut FlowCache) -> usize {
        let projects = {
            let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            match boards.as_ref() {
                Some(board) => board.enabled_flows(),
                None => return 0,
            }
        };
        let mut written = self.take_check_answers(cache);
        for project in projects {
            // A shared project's flow is the hub's (S3d).
            if self.is_shared(&project) {
                continue;
            }
            for _ in 0..STEPS_PER_PASS {
                match self.flow_step(&project, now_ms, cache) {
                    Some(Step::Wrote(notices)) => {
                        written += 1;
                        let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
                        for n in notices {
                            mesh.flow_notice(&n.to, &n.flow, &n.text, now_ms);
                        }
                    }
                    // Made with no lock of the mesh server held (the dispatch takes them).
                    Some(Step::Give(give)) => {
                        if !self.give_flow(*give, now_ms, cache) {
                            break;
                        }
                        written += 1;
                    }
                    Some(Step::Check(check)) => {
                        if !self.send_check(*check, cache) {
                            break;
                        }
                        written += 1;
                    }
                    None => break,
                }
            }
        }
        written
    }

    /// One step of `project`'s flow: `Some` when it wrote one or has a give to make, `None` when the flow waits.
    fn flow_step(&self, project: &str, now_ms: u64, cache: &mut FlowCache) -> Option<Step> {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let board = boards.as_mut().filter(|b| b.has_project(project))?;
        let (kept, before) = board.flow(project)?;
        if before.state != FlowState::Enabled {
            return None;
        }
        let statement =
            <v1::FlowStatement as prost::Message>::decode(kept.statement.as_slice()).ok()?;
        let flow = cache.get(kept.sha256, &statement.flow)?;
        // Before each step (agent-224 on S3b-3a): the owner's statement still vouched for here and the machine's policy not off. Past
        // its end the runner itself expires the flow. A halt pauses the run in hand, its reason written once; with none in hand the
        // flow takes nothing.
        if now_ms < kept.expires_at_ms {
            // No guard yet (a node still starting): nothing runs and nothing is paused.
            let guard = self.flow_guard.get()?;
            let halt = guard(&statement, now_ms).err();
            match halt {
                Some(halt) => {
                    if cache.halted.insert(project.to_string(), halt) != Some(halt) {
                        crate::log_line!(
                            "flow: {project} {}: halted here ({halt:?})",
                            statement.name
                        );
                    }
                    let mut paused = before.clone();
                    let run = paused.run.as_mut().filter(|r| r.paused.is_none())?;
                    run.paused = Some(Pause::Refused);
                    board
                        .write_flow(&self.mesh, project, paused.clone(), None)
                        .ok()?;
                    self.end_left_check(project, &before, &paused);
                    return Some(Step::Wrote(Vec::new()));
                }
                None => {
                    cache.halted.remove(project);
                }
            }
        }
        let b = statement.budget.unwrap_or_default();
        let budget = Budget::resolve(b.tasks, b.steps_per_task, b.checks_per_hour)?;
        let runner = Runner {
            flow: &flow,
            budget,
            expires_at_ms: kept.expires_at_ms,
            sends_reported_back: false,
        };
        let review_on = !board.without_review(project);
        let team = board.team(project);
        let node = board.writer().to_string();
        let mut rt = before.clone();
        let mut change: Option<Box<BoardChange<'static>>> = None;
        let mut notices = Vec::new();
        let mut moved_task = None;
        let name = statement.name.as_str();
        match rt.run.take() {
            None => match runner.idle(&rt.used, now_ms) {
                Idle::Paused(p) => {
                    rt.state = flow_state_of(p)?;
                    crate::log_line!("flow: {project} {name}: paused ({p:?})");
                }
                Idle::Take { column, label } => {
                    let found = self
                        .mesh
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .flow_next_task(project, column == TakeColumn::Blocked, label.as_deref())?;
                    crate::log_line!("flow: {project} {name}: took task {}", found.as_str());
                    rt.run = Some(runner.start(&mut rt.used));
                    rt.task = Some(found.as_str().to_string());
                    rt.given_agent = None;
                    rt.review_task = None;
                }
            },
            Some(mut run) => {
                let task = rt.task.clone()?;
                let facts = {
                    let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
                    let asking = asks_review(&flow, &run);
                    let given = rt.given_agent.as_deref();
                    Facts {
                        task: fact_of(&mesh, project, &task, given, asking, review_on),
                        review: rt
                            .review_task
                            .as_deref()
                            .map(|r| fact_of(&mesh, project, r, given, false, review_on)),
                    }
                };
                let step_id = flow
                    .steps
                    .get(run.step)
                    .map(|s| s.id.clone())
                    .unwrap_or_default();
                match runner.advance(&mut run, facts, &mut rt.used, now_ms) {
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
                        let candidates = {
                            let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
                            let mut c = slot_agents(&team, &statement, &slot, &node);
                            c.sort_by_key(|i| mesh.claimed_task(&i.agent).is_some());
                            c
                        };
                        return Some(Step::Give(Box::new(PendingGive {
                            project: project.to_string(),
                            task,
                            sha256: kept.sha256,
                            expires_at_ms: kept.expires_at_ms,
                            statement,
                            candidates,
                            note,
                            before,
                            after,
                        })));
                    }
                    // t-6003 Q7(a): the task was reported; a review task the flow made for it, open and given to no one, is given now;
                    // none yet, it is made first, alone in its commit with the run that names it.
                    Action::Give {
                        slot,
                        target: GiveTarget::Review,
                        note,
                    } => {
                        let ready = {
                            let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
                            rt.review_task
                                .clone()
                                .filter(|r| ready_review(&mesh, project, r, &task))
                        };
                        let Some(review) = ready else {
                            let mut made = rt.clone();
                            made.run = Some(run);
                            return match board
                                .write_flow_review(&self.mesh, project, made, &task, now_ms)
                            {
                                Ok(review) => {
                                    crate::log_line!("flow: {project} {name}: task {task} step {step_id}: review task {review} made");
                                    Some(Step::Wrote(Vec::new()))
                                }
                                Err(error) => self
                                    .give_refused_here(board, project, name, &task, before, &error),
                            };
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
                        let candidates = {
                            let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
                            let mut c = slot_agents(&team, &statement, &slot, &node);
                            // One that held the task may not review it (the claim refuses it): the others first.
                            c.sort_by_key(|i| {
                                (
                                    mesh.check_task_claim(&i.agent, &review).is_err(),
                                    mesh.claimed_task(&i.agent).is_some(),
                                )
                            });
                            c
                        };
                        return Some(Step::Give(Box::new(PendingGive {
                            project: project.to_string(),
                            task: review,
                            sha256: kept.sha256,
                            expires_at_ms: kept.expires_at_ms,
                            statement,
                            candidates,
                            note,
                            before,
                            after,
                        })));
                    }
                    // t-6003 S3b-3c: in the checkout of the agent the run last gave its task (or its review task) to.
                    Action::Check { step_id } => {
                        let checked = match run.given_to {
                            Holder::Task => Some(task.clone()),
                            Holder::Review => rt.review_task.clone(),
                        };
                        let mut run_id = [0u8; 16];
                        ring::rand::SecureRandom::fill(
                            &ring::rand::SystemRandom::new(),
                            &mut run_id,
                        )
                        .ok()?;
                        let mut sent = run.clone();
                        let mut after = rt.clone();
                        runner.complete(
                            &mut sent,
                            Done::CheckSent { run_id },
                            &mut after.used,
                            now_ms,
                        );
                        after.run = Some(sent);
                        return Some(Step::Check(Box::new(PendingCheck {
                            project: project.to_string(),
                            name: name.to_string(),
                            run_id,
                            request: v1::FlowCheckRun {
                                project_id: project.to_string(),
                                flow_sha256: kept.sha256.to_vec(),
                                step_id,
                                task_id: checked.unwrap_or_default(),
                                agent_id: rt.given_agent.clone().unwrap_or_default(),
                                run_id: run_id.to_vec(),
                                statement: Some(statement.clone()),
                            },
                            before,
                            after,
                        })));
                    }
                    // A reported task sent back is never given here (Q7(b) is off).
                    Action::Wait { .. } | Action::Give { .. } => rt.run = Some(run),
                    Action::Move { column } => {
                        let reason = match column {
                            MoveColumn::Blocked => Some(BLOCKED_REASON),
                            // Refused at enable on this board (`runnable_on_node_board`); a give makes a card Doing.
                            MoveColumn::Todo | MoveColumn::Doing => None,
                        };
                        let (p, t) = (project.to_string(), task.clone());
                        change = Some(Box::new(move |m: &mut Mesh| {
                            m.flow_set_aside(&p, &t, reason)
                        }));
                        crate::log_line!("flow: {project} {name}: task {task} step {step_id}: moved to {column:?}");
                        moved_task = Some(task.clone());
                        runner.complete(&mut run, Done::Moved, &mut rt.used, now_ms);
                        rt.run = Some(run);
                    }
                    Action::Message { to, text } => {
                        notices = recipients(&team, &statement, &to, &node)
                            .into_iter()
                            .map(|to| Notice {
                                to,
                                flow: name.to_string(),
                                text: text.clone(),
                            })
                            .collect();
                        if to == MessageTo::Person {
                            // A machine's own board has no inbox for the person: the node's log keeps it (S5 shows it).
                            crate::log_line!(
                                "flow: {project} {name}: task {task}: to the person: {text}"
                            );
                        }
                        runner.complete(&mut run, Done::Messaged, &mut rt.used, now_ms);
                        rt.run = Some(run);
                    }
                    Action::BlockAndTell => {
                        let (p, t) = (project.to_string(), task.clone());
                        change = Some(Box::new(move |m: &mut Mesh| {
                            m.flow_set_aside(&p, &t, Some(BLOCKED_REASON))
                        }));
                        notices = recipients(&team, &statement, &MessageTo::Leader, &node)
                            .into_iter()
                            .map(|to| Notice {
                                to,
                                flow: name.to_string(),
                                text: format!("{BLOCKED_NOTICE}{task}"),
                            })
                            .collect();
                        crate::log_line!(
                            "flow: {project} {name}: task {task} step {step_id}: blocked"
                        );
                        moved_task = Some(task.clone());
                        runner.complete(&mut run, Done::Blocked, &mut rt.used, now_ms);
                        rt.run = Some(run);
                    }
                    Action::End(why) => {
                        crate::log_line!(
                            "flow: {project} {name}: task {task}: run ended ({why:?})"
                        );
                        rt.task = None;
                        rt.given_agent = None;
                        rt.review_task = None;
                    }
                    Action::Paused(p) => {
                        if let Some(state) = flow_state_of(p) {
                            rt.state = state;
                        }
                        if before.run.as_ref().and_then(|r| r.paused).is_none() {
                            crate::log_line!("flow: {project} {name}: task {task} step {step_id}: paused ({p:?})");
                        }
                        rt.run = Some(run);
                    }
                }
                // A run that just ended frees the flow for its next take.
                if matches!(
                    rt.run.as_ref().map(|r| &r.phase),
                    Some(agora_core::flow_run::Phase::Ended(_))
                ) {
                    let why = match rt.run.as_ref().map(|r| &r.phase) {
                        Some(agora_core::flow_run::Phase::Ended(why)) => *why,
                        _ => EndWhy::Next,
                    };
                    crate::log_line!("flow: {project} {name}: task {task}: run ended ({why:?})");
                    rt.run = None;
                    rt.task = None;
                    rt.given_agent = None;
                    rt.review_task = None;
                }
            }
        }
        if rt == before {
            return None;
        }
        let mesh = &self.mesh;
        let written = match change.as_mut() {
            Some(c) => board.write_flow(mesh, project, rt.clone(), Some(&mut **c)),
            None => board.write_flow(mesh, project, rt.clone(), None),
        };
        match written {
            Ok(()) => {
                self.end_left_check(project, &before, &rt);
                Some(Step::Wrote(notices))
            }
            Err(error) => {
                // The board refused the move (the card was reported or left meanwhile): the run waits for the person, refused, and
                // the refusal is written alone. A board that cannot be written waits for the next pass.
                let refused = moved_task.is_some()
                    && error.code != agora_protocol::ErrorCode::BoardUnavailable
                    && error.code != agora_protocol::ErrorCode::BoardFull;
                crate::log_line!(
                    "flow: {project} {name}: step not written ({:?})",
                    error.code
                );
                if !refused {
                    return None;
                }
                let mut paused = before;
                if let Some(run) = paused.run.as_mut() {
                    run.paused = Some(Pause::Refused);
                }
                board
                    .write_flow(mesh, project, paused, None)
                    .ok()
                    .map(|()| Step::Wrote(Vec::new()))
            }
        }
    }

    /// ADR-0169 decision 7: a check the run waited on and no longer does (the run paused, ended, or the whole flow did) is ended; its
    /// answer, if one still comes, is dropped.
    fn end_left_check(&self, project: &str, before: &FlowRuntime, after: &FlowRuntime) {
        if waits_on_check(before) && !waits_on_check(after) {
            if let Some(checks) = self.flow_checks.get() {
                checks.end(project, &before.sha256, None);
            }
        }
    }

    /// Writes check `c` as sent, then sends it to this machine's checks, with no lock held. Returns whether it wrote. With no checks
    /// on this node yet, the run waits.
    fn send_check(&self, c: PendingCheck, cache: &mut FlowCache) -> bool {
        let (project, name) = (c.project.as_str(), c.name.as_str());
        let Some(checks) = self.flow_checks.get().cloned() else {
            if cache.waiting.insert(project.to_string(), "checks") != Some("checks") {
                crate::log_line!("flow: {project} {name}: the check waits (checks)");
            }
            return false;
        };
        {
            let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let Some(board) = boards.as_mut().filter(|b| b.has_project(project)) else {
                return false;
            };
            if board.flow(project).map(|(_, rt)| rt) != Some(c.before)
                || board
                    .write_flow(&self.mesh, project, c.after, None)
                    .is_err()
            {
                return false;
            }
        }
        cache.waiting.remove(project);
        crate::log_line!(
            "flow: {project} {name}: task {} step {}: check sent to {}",
            c.request.task_id,
            c.request.step_id,
            c.request.agent_id
        );
        let answers = Arc::clone(&self.flow_answers);
        let (p, run_id) = (c.project.clone(), c.run_id);
        let done: crate::flow_checks::Done = Box::new(move |result| {
            answers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(CheckAnswer {
                    project: p,
                    run_id,
                    result,
                });
        });
        if let Err(error) = checks.start(&c.request, done) {
            self.flow_answers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(CheckAnswer {
                    project: c.project,
                    run_id,
                    result: Err(error),
                });
        }
        true
    }

    /// The checks' answers since the last pass, each taken by its run under the board's lock and written alone: only for the check the
    /// run waits on, once. An outcome moves the run along its branch; a refusal or a timeout pauses it (refused). Returns how many it
    /// wrote.
    fn take_check_answers(&self, cache: &mut FlowCache) -> usize {
        let answers =
            std::mem::take(&mut *self.flow_answers.lock().unwrap_or_else(|e| e.into_inner()));
        let mut written = 0;
        for a in answers {
            let project = a.project.as_str();
            let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let Some(board) = boards.as_mut().filter(|b| b.has_project(project)) else {
                continue;
            };
            let Some((kept, mut rt)) = board.flow(project) else {
                continue;
            };
            let waited = rt.run.as_ref().is_some_and(|r| {
                r.paused.is_none()
                    && matches!(r.phase, Phase::CheckSent { run_id, .. } if run_id == a.run_id)
            });
            let Some(mut run) = rt.run.take().filter(|_| waited) else {
                crate::log_line!("flow: {project}: a check's answer no run waits on, dropped");
                continue;
            };
            match a.result {
                Ok(r) => {
                    let Some(statement) =
                        <v1::FlowStatement as prost::Message>::decode(kept.statement.as_slice())
                            .ok()
                    else {
                        continue;
                    };
                    let Some(flow) = cache.get(kept.sha256, &statement.flow) else {
                        continue;
                    };
                    let b = statement.budget.unwrap_or_default();
                    let Some(budget) =
                        Budget::resolve(b.tasks, b.steps_per_task, b.checks_per_hour)
                    else {
                        continue;
                    };
                    let runner = Runner {
                        flow: &flow,
                        budget,
                        expires_at_ms: kept.expires_at_ms,
                        sends_reported_back: false,
                    };
                    let tail = (!r.output_tail.is_empty()).then_some(r.output_tail);
                    if !runner.check_result(&mut run, a.run_id, r.outcome, tail, &mut rt.used) {
                        continue;
                    }
                    crate::log_line!(
                        "flow: {project} {}: check answered ({})",
                        statement.name,
                        if r.outcome { "true" } else { "false" }
                    );
                }
                Err(error) => {
                    // The code and its parameters (the node's own words, such as `reason`), so the log says which refusal it was.
                    crate::log_line!(
                        "flow: {project}: check not run ({:?} {:?}): the run waits for the owner",
                        error.code,
                        error.params
                    );
                    run.paused = Some(Pause::Refused);
                }
            }
            rt.run = Some(run);
            if board.write_flow(&self.mesh, project, rt, None).is_ok() {
                written += 1;
            }
        }
        written
    }

    /// A review task the board would not make for a give: a board that cannot be written waits for the next pass; any other refusal
    /// pauses the run (refused), written alone.
    fn give_refused_here(
        &self,
        board: &mut super::local_board::LocalBoards,
        project: &str,
        name: &str,
        task: &str,
        before: FlowRuntime,
        error: &agora_protocol::Error,
    ) -> Option<Step> {
        use agora_protocol::ErrorCode;
        crate::log_line!(
            "flow: {project} {name}: task {task}: no review task made ({:?})",
            error.code
        );
        if matches!(
            error.code,
            ErrorCode::BoardUnavailable | ErrorCode::BoardFull | ErrorCode::FlowNotEnabled
        ) {
            return None;
        }
        let mut paused = before;
        paused.run.as_mut()?.paused = Some(Pause::Refused);
        board
            .write_flow(&self.mesh, project, paused, None)
            .ok()
            .map(|()| Step::Wrote(Vec::new()))
    }

    /// Makes the give `g` read under the board's lock: through the daemon's [`FlowGives`], with [`Self::flow_give_claim`] as its claim.
    /// Returns whether it wrote: the claim with the run, or the run paused because the give was refused here. A give that waits is
    /// tried again at the next pass, its reason logged once.
    fn give_flow(&self, g: PendingGive, now_ms: u64, cache: &mut FlowCache) -> bool {
        let name = g.statement.name.as_str();
        let project = g.project.as_str();
        let refusal = match self.flow_gives.get() {
            None => FlowGiveRefusal::Wait("starting"),
            Some(gives) => {
                let claimed = std::cell::Cell::new(false);
                let mut last_claim: Option<agora_protocol::Error> = None;
                let mut claim = |_: &str, agent: &AgentId| {
                    let r = self.flow_give_claim(&g, agent);
                    match &r {
                        Ok(_) => claimed.set(true),
                        Err(e) => last_claim = Some(e.clone()),
                    }
                    r
                };
                let given = gives.flow_give(&mut FlowGive {
                    project,
                    task: &g.task,
                    flow: name,
                    sha256: g.sha256,
                    team_version: g.statement.team_version,
                    expires_at_ms: g.expires_at_ms,
                    statement: &g.statement,
                    candidates: &g.candidates,
                    now_ms,
                    claim: &mut claim,
                    claimed: &claimed,
                });
                if claimed.get() {
                    cache.waiting.remove(project);
                    match given {
                        Ok(agent) => crate::log_line!(
                            "flow: {project} {name}: task {} given to {}",
                            g.task,
                            agent.as_str()
                        ),
                        // The dispatch gives a card that did not reach its agent back; the run reads it so.
                        Err(_) => crate::log_line!(
                            "flow: {project} {name}: task {}: given, not delivered",
                            g.task
                        ),
                    }
                    return true;
                }
                match (given, last_claim.map(|e| e.code)) {
                    // The flow moved on meanwhile (stopped, replaced, another step): read again at the next pass.
                    (_, Some(agora_protocol::ErrorCode::FlowNotEnabled)) => return false,
                    (_, Some(agora_protocol::ErrorCode::BoardUnavailable))
                    | (_, Some(agora_protocol::ErrorCode::BoardFull)) => {
                        FlowGiveRefusal::Wait("board")
                    }
                    (_, Some(agora_protocol::ErrorCode::MeshRecipientUnknown)) => {
                        FlowGiveRefusal::Wait("agent")
                    }
                    // The board refused the claim (the card is not open, it waits on another, the agent may not review it).
                    (_, Some(_)) => FlowGiveRefusal::Refused("board"),
                    (Err(refusal), None) => refusal,
                    (Ok(_), None) => FlowGiveRefusal::Wait("agent"),
                }
            }
        };
        match refusal {
            FlowGiveRefusal::Wait(why) => {
                if cache.waiting.insert(project.to_string(), why) != Some(why) {
                    crate::log_line!(
                        "flow: {project} {name}: task {}: the give waits ({why})",
                        g.task
                    );
                }
                false
            }
            FlowGiveRefusal::Refused(why) => {
                cache.waiting.remove(project);
                crate::log_line!(
                    "flow: {project} {name}: task {}: the give was refused here ({why})",
                    g.task
                );
                let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
                let Some(board) = boards.as_mut().filter(|b| b.has_project(project)) else {
                    return false;
                };
                if board.flow(project).map(|(_, rt)| rt) != Some(g.before.clone()) {
                    return false;
                }
                let mut paused = g.before;
                let Some(run) = paused.run.as_mut() else {
                    return false;
                };
                run.paused = Some(Pause::Refused);
                board.write_flow(&self.mesh, project, paused, None).is_ok()
            }
        }
    }

    /// The claim of a flow's give of card `g.task` for `agent`, as [`Self::dispatch_claim_bound`] makes one on this node's own board
    /// (the same anchor and checks), with the run that records the give in the same commit.
    fn flow_give_claim(
        &self,
        g: &PendingGive,
        agent: &AgentId,
    ) -> Result<DispatchClaim, agora_protocol::Error> {
        let (project, task) = (g.project.as_str(), g.task.as_str());
        let limits = {
            let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            if m.agent_info(agent).is_none_or(|a| a.project != project) {
                return Err(agora_mesh::broker::MeshError::RecipientUnknown(
                    agent.as_str().to_string(),
                )
                .to_error(&m.limits()));
            }
            if !m.durable_board(project) {
                return Err(super::board_unavailable(project));
            }
            m.check_task_claim(agent, task)
                .map_err(|e| e.to_error(&m.limits()))?;
            m.limits()
        };
        let anchor = self.take_next.capture_task_anchor(agent, project);
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(boards) = boards.as_mut() else {
            return Err(super::board_unavailable(project));
        };
        if !boards.project_writable(project) {
            return Err(super::board_unavailable(project));
        }
        let anchor = anchor.filter(|a| self.take_next.task_anchor_is_current(agent, a));
        let edit = super::local_board::AnchorEdit::Assign {
            task: task.to_owned(),
            owner: agent.clone(),
            anchor,
        };
        let (revision, previous) = boards.previous_assignment(task);
        let mut after = g.after.clone();
        after.given_agent = Some(agent.as_str().to_string());
        let note = g.note.as_ref().and_then(|n| n.text.as_deref());
        let tail = g.note.as_ref().and_then(|n| n.tail.as_deref());
        let prompt =
            boards.give_flow_claim(&self.mesh, project, &g.before, after, Some(&edit), |m| {
                m.flow_dispatch(project, agent, task, note, tail)
                    .map_err(|e| e.to_error(&limits))
            })?;
        Ok(DispatchClaim {
            prompt,
            shared: false,
            anchor: Some(crate::task_dispatch::DispatchAnchor {
                project: project.to_owned(),
                revision,
                previous,
            }),
        })
    }
}

/// The agents of this node a flow's message reaches: the project's leader, or the team's agents bound to a slot (a role's, or the one
/// named). Agents of other machines are told by their own node, never from here.
fn recipients(
    team: &agora_core::team::TeamState,
    statement: &v1::FlowStatement,
    to: &MessageTo,
    node: &str,
) -> Vec<agora_core::AgentId> {
    let here = |i: &agora_core::team::AgentIdentity| i.node.as_str() == node;
    match to {
        MessageTo::Person => Vec::new(),
        MessageTo::Leader => team
            .leader()
            .filter(|(i, _)| here(i))
            .map(|(i, _)| vec![i.agent.clone()])
            .unwrap_or_default(),
        MessageTo::Slot(slot) => slot_agents(team, statement, slot, node)
            .into_iter()
            .map(|i| i.agent)
            .collect(),
    }
}

/// The team's agents of this node bound to `slot`: a role's members, in the team's order, or the one agent named.
fn slot_agents(
    team: &agora_core::team::TeamState,
    statement: &v1::FlowStatement,
    slot: &str,
    node: &str,
) -> Vec<AgentIdentity> {
    let here = |i: &AgentIdentity| i.node.as_str() == node;
    let Some(binding) = statement.bindings.iter().find(|b| b.slot == slot) else {
        return Vec::new();
    };
    match &binding.to {
        Some(To::Role(role)) => {
            let role: Option<Role> = super::team_writer::role_of(*role);
            team.members()
                .filter(|(i, m)| here(i) && Some(m.role) == role)
                .map(|(i, _)| i.clone())
                .collect()
        }
        Some(To::Agent(agent)) => super::team_writer::identity_of(agent)
            .filter(|i| here(i) && team.member(i).is_some())
            .into_iter()
            .collect(),
        None => Vec::new(),
    }
}

#[cfg(test)]
impl MeshServer {
    /// A change to `project`'s cards through the board's own commit, as an agent's tool call makes one.
    pub(crate) fn board_change_for_test<T>(
        &self,
        project: &str,
        change: impl FnOnce(&mut Mesh) -> Result<T, agora_protocol::Error>,
    ) -> Result<T, agora_protocol::Error> {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        match boards.as_mut() {
            Some(board) => board.mutate(&self.mesh, project, change),
            None => Err(super::board_unavailable(project)),
        }
    }

    /// The flows the board would tell the hub now (`full`: as when it is told everything again).
    pub(crate) fn board_flows_for_test(&self, full: bool) -> Vec<v1::FlowChanged> {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(board) = boards.as_mut() else {
            return Vec::new();
        };
        board
            .take_public_events(full)
            .into_iter()
            .filter_map(|body| match body {
                agora_protocol::v1::event::Body::FlowChanged(c) => Some(c),
                _ => None,
            })
            .collect()
    }

    /// The cards the board would send the hub now (`full`: all of them; else those changed since the last call).
    pub(crate) fn board_rows_for_test(&self, full: bool) -> Vec<v1::LocalTaskBoardRow> {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(board) = boards.as_mut() else {
            return Vec::new();
        };
        board
            .take_public_events(full)
            .into_iter()
            .filter_map(|body| match body {
                agora_protocol::v1::event::Body::LocalTaskBoardChanged(c) => match c.task {
                    Some(agora_protocol::v1::local_task_board_changed::Task::Upsert(row)) => {
                        Some(row)
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }
}
