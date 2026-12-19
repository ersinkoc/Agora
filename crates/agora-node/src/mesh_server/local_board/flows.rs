//! ADR-0169 (t-6003 S3b-2): the flow the owner enabled for a project this node's board writes, beside its team. The team keeps the
//! owner's signed statement ([`agora_core::team::KeptFlow`], at the team version it made); this board keeps what the flow has done since:
//! its state (enabled, stopped, paused at its budget, expired), what it used of its budget ([`agora_core::flow_run::FlowUse`]) and the
//! task in hand. Both are written in the same durable commit, so a restart finds the flow as it was answered.

use super::*;
use agora_core::flow_run::FlowUse;
use agora_core::team::{KeptFlow, TeamChange, TeamError};
use agora_protocol::v1::{self, FlowState, LocalTaskBoardRow};

use super::history::StepsTaken;
use super::teams::TeamWrite;

/// The most checks of the last hour a store keeps (the most a statement may allow).
const MAX_CHECKS: usize = agora_core::flow_run::MAX_CHECKS_PER_HOUR as usize;

/// What a project's flow has done since it was enabled, as the board keeps it: shared with the hub's runner (t-6269 S3d-2a).
pub(in crate::mesh_server) use agora_mesh::flow_drive::FlowRuntime;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredFlow {
    project: String,
    /// Lowercase hex of the flow's SHA-256.
    sha256: String,
    /// `enabled`, `stopped`, `budget_spent`, `expired`.
    state: String,
    #[serde(default)]
    tasks_taken: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    checks: Vec<u64>,
    #[serde(default)]
    next_take: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    run: Option<agora_mesh::flow_store::StoredRun>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    given_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    review_task: Option<String>,
    /// t-6653: the tasks whose run the owner stopped (written only once there is one).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    stopped: Vec<String>,
}

impl StoredFlow {
    /// ADR-0189: the project this flow is kept under, which the board's open may fold.
    pub(super) fn project_mut(&mut self) -> &mut String {
        &mut self.project
    }

    /// The project this flow is kept under.
    pub(super) fn project(&self) -> &str {
        &self.project
    }
}

fn state_word(state: FlowState) -> &'static str {
    match state {
        FlowState::Stopped => "stopped",
        FlowState::BudgetSpent => "budget_spent",
        FlowState::Expired => "expired",
        // A replaced flow is not kept: the new one is.
        FlowState::Enabled | FlowState::Replaced | FlowState::Unspecified => "enabled",
    }
}

fn state_of(word: &str) -> Option<FlowState> {
    Some(match word {
        "enabled" => FlowState::Enabled,
        "stopped" => FlowState::Stopped,
        "budget_spent" => FlowState::BudgetSpent,
        "expired" => FlowState::Expired,
        _ => return None,
    })
}

fn hex32(bytes: &[u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex32(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

pub(super) fn store(flows: &BTreeMap<String, FlowRuntime>) -> Vec<StoredFlow> {
    flows
        .iter()
        .map(|(project, f)| StoredFlow {
            project: project.clone(),
            sha256: hex32(&f.sha256),
            state: state_word(f.state).to_string(),
            tasks_taken: f.used.tasks_taken,
            checks: f.used.checks.clone(),
            next_take: f.used.next_take,
            task: f.task.clone(),
            run: f.run.as_ref().map(agora_mesh::flow_store::store),
            given_agent: f.given_agent.clone(),
            review_task: f.review_task.clone(),
            stopped: f.stopped.clone(),
        })
        .collect()
}

/// The flows a store kept, each for a team of this board that holds that very flow; anything else refuses the store.
pub(super) fn restore(
    stored: Vec<StoredFlow>,
    teams: &BTreeMap<String, agora_core::team::TeamState>,
) -> io::Result<BTreeMap<String, FlowRuntime>> {
    let mut flows = BTreeMap::new();
    for f in stored {
        let sha256 = unhex32(&f.sha256).ok_or_else(invalid)?;
        let kept = teams.get(&f.project).and_then(|t| t.flow());
        if kept.map(|k| k.sha256) != Some(sha256)
            || f.checks.len() > MAX_CHECKS
            || f.next_take >= agora_core::flow::MAX_STEPS
            || f.task.as_ref().is_some_and(|t| task_number(t).is_none())
            || f.review_task
                .as_ref()
                .is_some_and(|t| task_number(t).is_none())
            || f.given_agent
                .as_ref()
                .is_some_and(|a| a.is_empty() || a.len() > 256)
            || (f.run.is_some() && f.task.is_none())
            || f.stopped.len() > agora_mesh::flow_drive::MAX_STOPPED
            || f.stopped.iter().any(|t| task_number(t).is_none())
            || flows.contains_key(&f.project)
        {
            return Err(invalid());
        }
        let run = match f.run {
            // A check out when the node stopped is lost, never sent again by itself (t-6003 Q4).
            Some(run) => {
                Some(agora_mesh::flow_store::restore(run).ok_or_else(invalid)?).map(|mut r| {
                    r.lose_check();
                    r
                })
            }
            None => None,
        };
        flows.insert(
            f.project,
            FlowRuntime {
                sha256,
                state: state_of(&f.state).ok_or_else(invalid)?,
                used: FlowUse {
                    tasks_taken: f.tasks_taken,
                    checks: f.checks,
                    next_take: f.next_take,
                },
                task: f.task,
                run,
                given_agent: f.given_agent,
                review_task: f.review_task,
                stopped: f.stopped,
            },
        );
    }
    // Every kept flow has its runtime: a store that dropped one is not this node's.
    if teams
        .iter()
        .any(|(p, t)| t.flow().is_some() && !flows.contains_key(p))
    {
        return Err(invalid());
    }
    Ok(flows)
}

/// ADR-0169 decision 7: the writer's audit of a flow's change, told to the hub with the team's changes. The statement goes with
/// `ENABLED` only (the hub scopes its signature to the owner's windows).
fn flow_changed(project: &str, kept: &KeptFlow, state: FlowState) -> Body {
    // ADR-0185: a pinned flow's record (a zero byte first) gives the statement inside its enable, and its pins go with `ENABLED`.
    let pinned = (kept.statement.first() == Some(&0))
        .then(|| agora_protocol::flow::decode_record(&kept.statement))
        .flatten()
        .and_then(|r| match r {
            agora_protocol::flow::StoredFlow::Specialist(e) => Some(e),
            agora_protocol::flow::StoredFlow::Ordinary(_) => None,
        });
    let statement = match &pinned {
        Some(e) => e.statement.clone().unwrap_or_default(),
        None => {
            <agora_protocol::v1::FlowStatement as prost::Message>::decode(kept.statement.as_slice())
                .unwrap_or_default()
        }
    };
    Body::FlowChanged(agora_protocol::v1::FlowChanged {
        specialist_pins: pinned
            .filter(|_| state == FlowState::Enabled)
            .map(|e| e.pins)
            .unwrap_or_default(),
        project_id: project.to_string(),
        name: statement.name.clone(),
        flow_sha256: kept.sha256.to_vec(),
        state: state as i32,
        team_version: kept.version,
        actor_person_id: String::new(),
        actor_device_id: if state == FlowState::Enabled {
            statement.signer_device_id.clone()
        } else {
            String::new()
        },
        statement: (state == FlowState::Enabled).then_some(statement),
    })
}

/// ADR-0176: a flow whose use is told: enabled, or paused with its budget spent (its checks still leave the hour).
fn in_force(rt: &FlowRuntime) -> bool {
    matches!(rt.state, FlowState::Enabled | FlowState::BudgetSpent)
}

impl LocalBoards {
    /// ADR-0169 Amendment B (t-6526 step 3): tells the hub, after the step's commit, that `project`'s flow `sha256` took the `message`
    /// step `step` to the person for `task` (`FlowPersonMessage`: the step only, never its text or a recipient; the hub reads both from
    /// the owner's statement). A link whose hub did not agree on `flow.person_message.v1` carries it without its body. It goes with the
    /// team's events and is kept through a restate, which does not say it again; past their bound a new one is dropped (the node's log
    /// still has it).
    pub(in crate::mesh_server) fn tell_person(
        &mut self,
        project: &str,
        sha256: [u8; 32],
        task: &str,
        step: &str,
        now_ms: u64,
    ) {
        self.tell_flow(Body::FlowPersonMessage(
            agora_protocol::v1::FlowPersonMessage {
                project_id: project.to_string(),
                flow_sha256: sha256.to_vec(),
                task_id: task.to_string(),
                step_id: step.to_string(),
                at_ms: now_ms,
            },
        ));
    }

    /// Tell the hub a flow's change with the team's changes (as many as the board keeps; past that it states the teams and flows again).
    fn tell_flow(&mut self, body: Body) {
        let person = |e: &Body| matches!(e, Body::FlowPersonMessage(_));
        if self.team_events.len() < teams::MAX_TEAM_EVENTS {
            self.team_events.push(body);
        } else {
            // t-6003 S3b-3c: dropped, as a team's change is: the next take states every team and flow again. ADR-0169 Amendment B: a
            // flow's message to the person is not stated again, so those are kept, and a new one past the bound is dropped (the node's
            // log still has it).
            self.team_events.retain(person);
            self.team_restate = true;
            if person(&body) && self.team_events.len() < teams::MAX_TEAM_EVENTS {
                self.team_events.push(body);
            }
        }
    }
}

impl LocalBoards {
    /// The flow kept for `project` and what it has done, if one is.
    pub(in crate::mesh_server) fn flow(&self, project: &str) -> Option<(KeptFlow, FlowRuntime)> {
        let kept = self.teams.get(project)?.flow()?.clone();
        let runtime = self.flows.get(project)?.clone();
        Some((kept, runtime))
    }

    /// ADR-0169 decision 5: the owner's flow, taken at the next team version and written with a fresh budget in one commit. The same
    /// flow enabled again keeps the task in hand and where the next take starts (its paused runs go on); another one starts afresh.
    pub(in crate::mesh_server) fn enable_flow(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        expected: u64,
        flow: KeptFlow,
    ) -> Result<(), TeamWrite<TeamError>> {
        // The same flow enabled again: its paused runs go on (t-6003 Q4).
        // ADR-0185: the same digest with other pins (or a pinned flow over an ordinary one) is another flow.
        let resumed = self.flow(project).map(|(kept, _)| {
            (
                kept.sha256,
                agora_protocol::flow::record_pins(&kept.statement),
            )
        }) == Some((
            flow.sha256,
            agora_protocol::flow::record_pins(&flow.statement),
        ));
        let runtime =
            FlowRuntime::enabled_again(flow.sha256, self.flows.get(project).filter(|_| resumed));
        let old = self.flow(project).map(|(kept, _)| kept);
        let previous = self.flows.insert(project.to_string(), runtime);
        let change = TeamChange::FlowSet { flow: flow.clone() };
        match self.change_team(mesh, project, |team| team.apply(expected, &change)) {
            Ok(_) => {
                if let Some(old) = old.filter(|o| o.sha256 != flow.sha256) {
                    self.tell_flow(flow_changed(project, &old, FlowState::Replaced));
                }
                self.tell_flow(flow_changed(project, &flow, FlowState::Enabled));
                Ok(())
            }
            Err(e) => {
                match previous {
                    Some(p) => self.flows.insert(project.to_string(), p),
                    None => self.flows.remove(project),
                };
                Err(e)
            }
        }
    }

    /// ADR-0169 decision 7: the flow's state moves (the owner's Stop, a spent budget, the expiry), written durably before it is
    /// answered. `false` when `sha256` is not the flow kept for `project`, or it is not enabled (nothing to stop).
    pub(in crate::mesh_server) fn set_flow_state(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        sha256: &[u8],
        state: FlowState,
    ) -> Result<bool, TeamWrite<()>> {
        if !self.projects.contains(project) || self.failed {
            return Err(TeamWrite::Unavailable);
        }
        let Some(runtime) = self.flows.get(project) else {
            return Ok(false);
        };
        if runtime.sha256.as_slice() != sha256 || runtime.state != FlowState::Enabled {
            return Ok(false);
        }
        let Some(kept) = self.teams.get(project).and_then(|t| t.flow()).cloned() else {
            return Ok(false);
        };
        let previous = runtime.clone();
        if let Some(r) = self.flows.get_mut(project) {
            r.move_to(state);
        }
        let next = mesh.lock().unwrap_or_else(|e| e.into_inner()).next_id();
        let rows = self.committed_rows.values().cloned().collect();
        if let Err(error) = self.commit_rows(next, rows) {
            self.flows.insert(project.to_string(), previous);
            return Err(
                if !self.failed && error.kind() == io::ErrorKind::StorageFull {
                    TeamWrite::Full
                } else {
                    TeamWrite::Unavailable
                },
            );
        }
        self.tell_flow(flow_changed(project, &kept, state));
        Ok(true)
    }
}

impl LocalBoards {
    /// t-6653 (ADR-0169 decision 7): the owner's Stop of one task's run of the flow `sha256` in force for `project`, written durably
    /// before it is answered. `flow.not_enabled` when that flow is not the one kept, not enabled, or holds no run of `task`. The cards
    /// are not touched here: the caller takes back the gives not typed yet and ends a check out for the task.
    pub(in crate::mesh_server) fn stop_flow_run(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        sha256: &[u8],
        task: &str,
    ) -> Result<agora_mesh::flow_drive::StoppedRun, agora_protocol::Error> {
        let not_enabled = || agora_protocol::Error::new(agora_protocol::ErrorCode::FlowNotEnabled);
        let Some(before) = self.flows.get(project) else {
            return Err(not_enabled());
        };
        if before.sha256.as_slice() != sha256 || before.state != FlowState::Enabled {
            return Err(not_enabled());
        }
        let mut next = before.clone();
        let stopped = next.stop_task(task).ok_or_else(not_enabled)?;
        // The hub's runner writes the same lines for a shared project: one for the task, one for its review task (t-6661).
        let statement = self
            .teams
            .get(project)
            .and_then(|t| t.flow())
            .and_then(|kept| {
                agora_protocol::flow::record_parts(&kept.statement).map(|(statement, _)| statement)
            });
        let step_id = statement
            .as_ref()
            .and_then(|s| agora_core::flow::parse(&s.flow).ok())
            .and_then(|f| f.steps.get(stopped.step).map(|s| s.id.clone()))
            .unwrap_or_default();
        let name = statement.map(|s| s.name).unwrap_or_default();
        let taken: Vec<agora_mesh::flow_drive::Taken> = std::iter::once(stopped.task.clone())
            .chain(stopped.review_task.clone())
            .map(|task| agora_mesh::flow_drive::Taken {
                task,
                step_id: step_id.clone(),
                why: "stopped",
                went_back: stopped.went_back,
            })
            .collect();
        let steps = StepsTaken {
            flow: &name,
            taken: &taken,
            now_ms: super::super::now_ms(),
        };
        self.write_flow_taken(mesh, project, next, None, Some(&steps))?;
        Ok(stopped)
    }
}

/// A board change a flow's step makes, applied to the staged broker of its project.
pub(in crate::mesh_server) type BoardChange<'a> =
    dyn FnMut(&mut Mesh) -> Result<(), agora_protocol::Error> + 'a;

impl LocalBoards {
    /// t-6003 S3b-3a: the driver's write. `runtime` (for the flow kept for `project`, the same one it read) is written with `change` to
    /// the board, when there is one, in one durable commit: a run never records a step its board change did not make, nor the other way
    /// round. A state other than the one kept is told to the hub. Nothing changes on an error.
    pub(in crate::mesh_server) fn write_flow(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        runtime: FlowRuntime,
        change: Option<&mut BoardChange<'_>>,
    ) -> Result<(), agora_protocol::Error> {
        self.write_flow_taken(mesh, project, runtime, change, None)
    }

    /// [`Self::write_flow`] with the steps the run took, which go into their cards' histories in the same commit (t-6661).
    pub(in crate::mesh_server) fn write_flow_taken(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        runtime: FlowRuntime,
        change: Option<&mut BoardChange<'_>>,
        steps: Option<&StepsTaken<'_>>,
    ) -> Result<(), agora_protocol::Error> {
        let unavailable = || super::super::board_unavailable(project);
        let Some(kept) = self.teams.get(project).and_then(|t| t.flow()).cloned() else {
            return Err(agora_protocol::Error::new(
                agora_protocol::ErrorCode::FlowNotEnabled,
            ));
        };
        let Some(previous) = self.flows.get(project).cloned() else {
            return Err(agora_protocol::Error::new(
                agora_protocol::ErrorCode::FlowNotEnabled,
            ));
        };
        if previous.sha256 != runtime.sha256 || kept.sha256 != runtime.sha256 {
            return Err(agora_protocol::Error::new(
                agora_protocol::ErrorCode::FlowNotEnabled,
            ));
        }
        if !self.project_writable(project) || self.failed {
            return Err(unavailable());
        }
        let moved = previous.state != runtime.state;
        self.flows.insert(project.to_string(), runtime);
        let undo = steps.map(|steps| self.record_steps(steps));
        let revision = self.revision;
        let written = match change {
            Some(change) => self.mutate(mesh, project, |m| change(m)).and_then(|()| {
                // The change left the board as it was: the run is written alone.
                if self.revision == revision {
                    self.commit_flows_alone(mesh).map_err(|_| unavailable())
                } else {
                    Ok(())
                }
            }),
            None => self.commit_flows_alone(mesh).map_err(|_| unavailable()),
        };
        if let Err(e) = written {
            self.flows.insert(project.to_string(), previous);
            if let Some(undo) = undo {
                self.undo_history(undo);
            }
            return Err(e);
        }
        if moved {
            let state = self
                .flows
                .get(project)
                .map_or(FlowState::Enabled, |r| r.state);
            self.tell_flow(flow_changed(project, &kept, state));
        }
        Ok(())
    }

    /// t-6003 S3b-3b: a flow's give. `claim` (the card claimed for the agent, under `anchor`) is written with `after`, the run that
    /// records the give, in one durable commit, and only while the flow kept for `project` is still `before` (`flow.not_enabled`
    /// otherwise: stopped, replaced or moved on meanwhile). `after`'s give takes that commit's revision as its claim revision. Nothing
    /// changes on an error: the give is never recorded without its claim, nor the other way round.
    #[allow(clippy::too_many_arguments)] // the run's two states, the claim's anchor and its history lines, and the claim itself
    pub(in crate::mesh_server) fn give_flow_claim<T>(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        before: &FlowRuntime,
        mut after: FlowRuntime,
        anchor: Option<&AnchorEdit>,
        steps: Option<&StepsTaken<'_>>,
        claim: impl FnOnce(&mut Mesh) -> Result<T, agora_protocol::Error>,
    ) -> Result<T, agora_protocol::Error> {
        let kept = self
            .teams
            .get(project)
            .and_then(|t| t.flow())
            .map(|k| k.sha256);
        if self.flows.get(project) != Some(before)
            || kept != Some(before.sha256)
            || after.sha256 != before.sha256
            || after.state != before.state
        {
            return Err(agora_protocol::Error::new(
                agora_protocol::ErrorCode::FlowNotEnabled,
            ));
        }
        if let Some(run) = after.run.as_mut() {
            run.record_claim_revision(self.revision.saturating_add(1));
        }
        let revision = self.revision;
        let previous = self.flows.insert(project.to_string(), after);
        let undo = steps.map(|steps| self.record_steps(steps));
        let written = self.mutate_with_anchor(mesh, project, anchor, claim);
        let written = match written {
            // A claim always changes the board; one that did not leaves nothing to record.
            Ok(_) if self.revision == revision => Err(super::super::board_unavailable(project)),
            other => other,
        };
        if written.is_err() {
            if let Some(previous) = previous {
                self.flows.insert(project.to_string(), previous);
            }
            if let Some(undo) = undo {
                self.undo_history(undo);
            }
        }
        written
    }

    /// t-6003 Q7(a): the review task a flow makes for its task `reviews` before it gives it, written with `runtime` (the flow kept for
    /// `project`, as the driver read it), which then names it as its `review_task`, in one durable commit: a restart finds the review
    /// task the run made and gives that one, never a second. Returns its id. Nothing changes on an error.
    pub(in crate::mesh_server) fn write_flow_review(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        mut runtime: FlowRuntime,
        reviews: &str,
        now: u64,
    ) -> Result<String, agora_protocol::Error> {
        let not_enabled = || agora_protocol::Error::new(agora_protocol::ErrorCode::FlowNotEnabled);
        let kept = self
            .teams
            .get(project)
            .and_then(|t| t.flow())
            .map(|k| k.sha256);
        let previous = self.flows.get(project).cloned().ok_or_else(not_enabled)?;
        if kept != Some(runtime.sha256) || previous.sha256 != runtime.sha256 {
            return Err(not_enabled());
        }
        if self.failed {
            return Err(super::super::board_unavailable(project));
        }
        let made = std::cell::RefCell::new(None::<String>);
        let written = self.mutate_and_commit(
            mesh,
            project,
            None,
            |m| {
                let id = m.flow_create_review(project, reviews, now)?;
                *made.borrow_mut() = Some(id.as_str().to_string());
                Ok(id.as_str().to_string())
            },
            |board, candidate| {
                runtime.review_task = made.borrow().clone();
                board.flows.insert(project.to_string(), runtime);
                board.commit_project(project, candidate, None)
            },
        );
        if written.is_err() {
            self.flows.insert(project.to_string(), previous);
        }
        written
    }

    fn commit_flows_alone(&mut self, mesh: &Mutex<Mesh>) -> io::Result<()> {
        let next = mesh.lock().unwrap_or_else(|e| e.into_inner()).next_id();
        let rows = self.committed_rows.values().cloned().collect();
        self.commit_rows(next, rows)
    }

    /// t-6003 S3b-3c (`LocalTaskBoardRow.flow_run`, ADR-0169 decision 7): what each card in a flow shows, by task id: the task in
    /// hand and the review task the flow made for it, as this board holds them now.
    pub(super) fn flow_runs_now(&self) -> BTreeMap<String, v1::TaskFlowRun> {
        let mut runs = BTreeMap::new();
        for (project, rt) in &self.flows {
            let Some(task) = rt.task.as_ref() else {
                continue;
            };
            let Some(kept) = self.teams.get(project).and_then(|t| t.flow()) else {
                continue;
            };
            let Some((statement, _)) = agora_protocol::flow::record_parts(&kept.statement) else {
                continue;
            };
            if kept.sha256 != rt.sha256 {
                continue;
            }
            let view = rt.card(&statement);
            if let Some(review) = &rt.review_task {
                runs.insert(review.clone(), view.clone());
            }
            runs.insert(task.clone(), view);
        }
        runs
    }

    /// After a commit: the cards whose flow run shows otherwise now are sent again.
    pub(super) fn note_flow_runs(&mut self) {
        let now = self.flow_runs_now();
        let before = std::mem::take(&mut self.flow_runs);
        for (task, view) in &now {
            if before.get(task) != Some(view) {
                self.dirty_rows.insert(task.clone());
            }
        }
        for task in before.keys() {
            if !now.contains_key(task) {
                self.dirty_rows.insert(task.clone());
            }
        }
        self.flow_runs = now;
    }

    /// A card as the hub gets it, with its flow run.
    pub(super) fn public_row(&self, row: &super::Row) -> LocalTaskBoardRow {
        let mut public = row.public(&self.node);
        public.flow_run = self.flow_runs.get(&row.id).cloned();
        // ADR-0163 (t-6186): whether the card waits on a card that is neither done nor (ADR-0195) waiting in Review, as the board's
        // keeper reads it (`Mesh::waits`, the same rule `task_claim` keeps): the window's Blocked. A card it depends on that retention
        // removed is not done here either. ADR-0195: one that does not wait but depends on a card in Review can be started, and is
        // not accepted before that card is done (`waits_on_review`).
        let state = |dep: &String| self.committed_rows.get(dep).map(|dep| dep.state);
        let waits = row
            .dependencies
            .iter()
            .any(|dep| !matches!(state(dep), Some(super::State::Done | super::State::Review)));
        let waits_on_review = !waits
            && row
                .dependencies
                .iter()
                .any(|dep| state(dep) == Some(super::State::Review));
        if waits || waits_on_review {
            let fields = public.fields.get_or_insert_with(Default::default);
            fields.waits = waits;
            fields.waits_on_review = waits_on_review;
        }
        public
    }

    /// t-6003 S3b-3c (ADR-0169 decision 7): each kept flow in its state now, as `FlowChanged` (the statement with `ENABLED` only), for
    /// the hub when it is told everything again or the flows' changes were dropped with the teams'.
    pub(super) fn flows_stated(&self) -> Vec<Body> {
        self.flows
            .iter()
            .filter_map(|(project, rt)| {
                let kept = self.teams.get(project)?.flow()?;
                (kept.sha256 == rt.sha256).then(|| flow_changed(project, kept, rt.state))
            })
            .collect()
    }

    /// ADR-0176: tells the hub, with the teams' and flows' changes, the use of each flow in force (enabled, or paused with its budget
    /// spent, whose checks still leave the hour) that is due ([`agora_mesh::flow_drive::UseTold::due`]). `shared`: a project whose flow
    /// is the hub's. Returns how many it told.
    pub(in crate::mesh_server) fn tell_uses(
        &mut self,
        now_ms: u64,
        shared: impl Fn(&str) -> bool,
    ) -> usize {
        let flows = &self.flows;
        self.use_shared = flows.keys().filter(|p| shared(p)).cloned().collect();
        self.use_told
            .retain(|p| flows.get(p).is_some_and(in_force) && !shared(p));
        let due: Vec<Body> = flows
            .iter()
            .filter(|(p, rt)| in_force(rt) && !shared(p))
            .filter_map(|(p, rt)| {
                let used = agora_mesh::flow_drive::wire_use(&rt.used, now_ms);
                self.use_told.due(p, rt.sha256, used, now_ms)
            })
            .map(Body::FlowUseChanged)
            .collect();
        let told = due.len();
        for body in due {
            self.tell_flow(body);
        }
        told
    }

    /// ADR-0176: each flow in force's use at `now_ms` (zero included), to state right after the flows a restate states; what is told
    /// is then that. A project the driver last saw shared is left out.
    pub(super) fn uses_restated(&mut self, now_ms: u64) -> Vec<Body> {
        let flows = &self.flows;
        let shared = &self.use_shared;
        let use_told = &mut self.use_told;
        flows
            .iter()
            .filter(|(p, rt)| in_force(rt) && !shared.contains(*p))
            .map(|(p, rt)| {
                let used = agora_mesh::flow_drive::wire_use(&rt.used, now_ms);
                Body::FlowUseChanged(use_told.restated(p, rt.sha256, used, now_ms))
            })
            .collect()
    }

    /// ADR-0176: the projects that keep a flow's run, whatever its state.
    pub(in crate::mesh_server) fn flow_projects(&self) -> Vec<String> {
        self.flows.keys().cloned().collect()
    }

    /// The projects whose flow is enabled, for the driver to look at.
    pub(in crate::mesh_server) fn enabled_flows(&self) -> Vec<String> {
        self.flows
            .iter()
            .filter(|(_, r)| r.state == FlowState::Enabled)
            .map(|(p, _)| p.clone())
            .collect()
    }
}
