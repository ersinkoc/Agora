//! ADR-0169 (t-6003 S3b-3a): the driver of the flows enabled on this node's own board. A pass reads each flow and its run as the board
//! committed them, asks the pure runner ([`agora_core::flow_run::Runner`]) what comes next, and writes the run with the board change it
//! makes in one durable commit ([`super::local_board::flows`]); a notice goes out only after that commit. Facts are read from the
//! committed board, never from events or from what an agent wrote, so a restart misses none.
//!
//! This step drives `take`, `wait`, `branch`, `message`, `move`, the block-and-tell of a spent loop or a give-back, `ask` for a Review,
//! the end of a run, a spent budget and the expiry. A run at a `give` or a `check` waits there: the give is S3b-3b, the check S3b-3c.
//! On a machine's own board (t-6003 Q9) "To do" is an open card with no release reason and "Blocked" one given back with a reason.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use agora_core::flow::{AskFor, Flow, Kind, MessageTo, MoveColumn, TakeColumn, WaitFor};
use agora_core::flow_run::{
    Action, Budget, Done, EndWhy, Facts, Idle, Pause, RunState, Runner, TaskFact,
};
use agora_core::team::Role;
use agora_mesh::broker::{Mesh, TaskStatus};
use agora_protocol::v1::{self, flow_role_binding::To, FlowState};

use super::local_board::flows::BoardChange;
use super::MeshServer;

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

/// The flows the driver has read, by their hash: a flow's bytes never change under one hash, so each is read once. It also keeps
/// which flows it found halted, so the reason is written once.
#[derive(Default)]
pub(crate) struct FlowCache {
    flows: HashMap<[u8; 32], Option<Arc<Flow>>>,
    halted: HashMap<String, FlowHalt>,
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
        let mut written = 0;
        for project in projects {
            // A shared project's flow is the hub's (S3d).
            if self.is_shared(&project) {
                continue;
            }
            for _ in 0..STEPS_PER_PASS {
                match self.flow_step(&project, now_ms, cache) {
                    Some(notices) => {
                        written += 1;
                        let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
                        for n in notices {
                            mesh.flow_notice(&n.to, &n.flow, &n.text, now_ms);
                        }
                    }
                    None => break,
                }
            }
        }
        written
    }

    /// One step of `project`'s flow: `Some(notices to send)` when it wrote one, `None` when the flow waits.
    fn flow_step(&self, project: &str, now_ms: u64, cache: &mut FlowCache) -> Option<Vec<Notice>> {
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
                    return board
                        .write_flow(&self.mesh, project, paused, None)
                        .ok()
                        .map(|()| Vec::new());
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
                    // A give (S3b-3b) and a check (S3b-3c) wait here for their steps.
                    Action::Wait { .. } | Action::Give { .. } | Action::Check { .. } => {
                        rt.run = Some(run)
                    }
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
            Ok(()) => Some(notices),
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
                    .map(|()| Vec::new())
            }
        }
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
        MessageTo::Slot(slot) => {
            let Some(binding) = statement.bindings.iter().find(|b| &b.slot == slot) else {
                return Vec::new();
            };
            match &binding.to {
                Some(To::Role(role)) => {
                    let role: Option<Role> = super::team_writer::role_of(*role);
                    team.members()
                        .filter(|(i, m)| here(i) && Some(m.role) == role)
                        .map(|(i, _)| i.agent.clone())
                        .collect()
                }
                Some(To::Agent(agent)) => super::team_writer::identity_of(agent)
                    .filter(|i| here(i) && team.member(i).is_some())
                    .map(|i| vec![i.agent])
                    .unwrap_or_default(),
                None => Vec::new(),
            }
        }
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
}
