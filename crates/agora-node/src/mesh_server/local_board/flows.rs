//! ADR-0169 (t-6003 S3b-2): the flow the owner enabled for a project this node's board writes, beside its team. The team keeps the
//! owner's signed statement ([`agora_core::team::KeptFlow`], at the team version it made); this board keeps what the flow has done since:
//! its state (enabled, stopped, paused at its budget, expired), what it used of its budget ([`agora_core::flow_run::FlowUse`]) and the
//! task in hand. Both are written in the same durable commit, so a restart finds the flow as it was answered.

use super::*;
use agora_core::flow_run::{FlowUse, Pause, Phase, RunState};
use agora_core::team::{KeptFlow, TeamChange, TeamError};
use agora_protocol::v1::{self, FlowState, LocalTaskBoardRow, TaskFlowRunState};

use super::teams::TeamWrite;

/// The most checks of the last hour a store keeps (the most a statement may allow).
const MAX_CHECKS: usize = agora_core::flow_run::MAX_CHECKS_PER_HOUR as usize;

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

/// What a project's flow has done since it was enabled, as the board keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::mesh_server) struct FlowRuntime {
    /// The flow this is for (the team's [`KeptFlow::sha256`]).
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
    fn enabled(sha256: [u8; 32]) -> Self {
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
    run: Option<super::run_store::StoredRun>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    given_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    review_task: Option<String>,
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
            run: f.run.as_ref().map(super::run_store::store),
            given_agent: f.given_agent.clone(),
            review_task: f.review_task.clone(),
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
            || flows.contains_key(&f.project)
        {
            return Err(invalid());
        }
        let run = match f.run {
            // A check out when the node stopped is lost, never sent again by itself (t-6003 Q4).
            Some(run) => Some(super::run_store::restore(run).ok_or_else(invalid)?).map(|mut r| {
                r.lose_check();
                r
            }),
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
    let statement =
        <agora_protocol::v1::FlowStatement as prost::Message>::decode(kept.statement.as_slice())
            .unwrap_or_default();
    Body::FlowChanged(agora_protocol::v1::FlowChanged {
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

impl LocalBoards {
    /// Tell the hub a flow's change with the team's changes (as many as the board keeps; past that it states the teams and flows again).
    fn tell_flow(&mut self, body: Body) {
        if self.team_events.len() < teams::MAX_TEAM_EVENTS {
            self.team_events.push(body);
        } else {
            // t-6003 S3b-3c: dropped, as a team's change is: the next take states every team and flow again.
            self.team_events.clear();
            self.team_restate = true;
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
        let resumed = self.flow(project).map(|(kept, _)| kept.sha256) == Some(flow.sha256);
        let mut runtime = FlowRuntime::enabled(flow.sha256);
        if let (true, Some(old)) = (resumed, self.flows.get(project)) {
            runtime.used.next_take = old.used.next_take;
            runtime.task = old.task.clone();
            runtime.run = old.run.clone().map(|mut run| {
                run.resume();
                run
            });
            runtime.given_agent = old.given_agent.clone();
            runtime.review_task = old.review_task.clone();
        }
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
            r.state = state;
            // Its run waits where it stands; enabling the same flow again goes on with it (t-6003 Q4).
            if let Some(run) = r.run.as_mut().filter(|run| run.paused.is_none()) {
                run.paused = Some(match state {
                    FlowState::Expired => Pause::Expired,
                    FlowState::BudgetSpent => Pause::TasksSpent,
                    _ => Pause::Stopped,
                });
            }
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
    pub(in crate::mesh_server) fn give_flow_claim<T>(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        before: &FlowRuntime,
        mut after: FlowRuntime,
        anchor: Option<&AnchorEdit>,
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
        if let Some(agora_core::flow_run::Phase::Given { claim_revision }) =
            after.run.as_mut().map(|r| &mut r.phase)
        {
            *claim_revision = self.revision.saturating_add(1);
        }
        let revision = self.revision;
        let previous = self.flows.insert(project.to_string(), after);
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
            let Ok(statement) = v1::FlowStatement::decode(kept.statement.as_slice()) else {
                continue;
            };
            if kept.sha256 != rt.sha256 {
                continue;
            }
            let run = rt.run.as_ref();
            let step_id = run
                .and_then(|r| {
                    let flow = agora_core::flow::parse(&statement.flow).ok()?;
                    flow.steps.get(r.step).map(|s| s.id.clone())
                })
                .unwrap_or_default();
            let state = match run {
                _ if rt.state != FlowState::Enabled => TaskFlowRunState::Paused,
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
            let view = v1::TaskFlowRun {
                name: statement.name,
                flow_sha256: rt.sha256.to_vec(),
                step_id,
                loop_count: run.map_or(0, |r| r.loop_count),
                last_note: run.map(card_note).unwrap_or_default(),
                state: state as i32,
            };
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

    /// The projects whose flow is enabled, for the driver to look at.
    pub(in crate::mesh_server) fn enabled_flows(&self) -> Vec<String> {
        self.flows
            .iter()
            .filter(|(_, r)| r.state == FlowState::Enabled)
            .map(|(p, _)| p.clone())
            .collect()
    }
}
