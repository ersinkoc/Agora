//! ADR-0169 (t-6003 S3b-2): the flow the owner enabled for a project this node's board writes, beside its team. The team keeps the
//! owner's signed statement ([`agora_core::team::KeptFlow`], at the team version it made); this board keeps what the flow has done since:
//! its state (enabled, stopped, paused at its budget, expired), what it used of its budget ([`agora_core::flow_run::FlowUse`]) and the
//! task in hand. Both are written in the same durable commit, so a restart finds the flow as it was answered.

use super::*;
use agora_core::flow_run::FlowUse;
use agora_core::team::{KeptFlow, TeamChange, TeamError};
use agora_mesh::flow_word::StepWord;
use agora_protocol::flow::Enables;
use agora_protocol::v1::{self, FlowState, LocalTaskBoardRow};

use super::history::StepsTaken;
use super::teams::TeamWrite;

/// The most checks of the last hour a store keeps (the most a statement may allow).
const MAX_CHECKS: usize = agora_core::flow_run::MAX_CHECKS_PER_HOUR as usize;

/// What a project's flow has done since it was enabled, as the board keeps it: shared with the hub's runner (t-6269 S3d-2a).
pub(in crate::mesh_server) use agora_mesh::flow_drive::FlowRuntime;
pub(in crate::mesh_server) use agora_mesh::flow_runs::FlowRuns;

/// ADR-0169 Amendment D (t-11088 b4a): a project's flows in force, each with what it has done, by its hash. One task, one run: a card
/// one flow's run holds is passed over by the others' (`held_by_flows`).
pub(in crate::mesh_server) type ProjectFlows = BTreeMap<[u8; 32], FlowRuns>;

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
    /// ADR-0169 Amendment G (t-15782): the cards in hand beside `task`, the oldest. Written only while there is one, at a store version of
    /// its own ([`several_cards`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    others: Vec<agora_mesh::flow_store::StoredCard>,
}

impl StoredFlow {
    pub(super) fn has_others(&self) -> bool {
        !self.others.is_empty()
    }

    /// The individual cards actually present in this commit. A synthetic empty lane
    /// would also match a step that has not committed yet.
    pub(super) fn each_card(&self) -> Vec<Self> {
        let alone = Self {
            others: Vec::new(),
            ..self.clone()
        };
        if self.others.is_empty() {
            return vec![alone];
        }
        let others = self.others.iter().map(|card| Self {
            task: Some(card.task.clone()),
            run: card.run.clone(),
            given_agent: card.given_agent.clone(),
            review_task: card.review_task.clone(),
            ..alone.clone()
        });
        others.chain([alone.clone()]).collect()
    }

    /// ADR-0189: the project this flow is kept under, which the board's open may fold.
    pub(super) fn project_mut(&mut self) -> &mut String {
        &mut self.project
    }

    /// The hash of the flow this is the run of.
    pub(super) fn sha256(&self) -> Option<[u8; 32]> {
        unhex32(&self.sha256)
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

pub(super) fn store_one(project: &str, f: &FlowRuntime) -> StoredFlow {
    StoredFlow {
        project: project.to_string(),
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
        others: Vec::new(),
    }
}

/// Whether a flow has more than one card in hand: only then is the store written at the version an older release does not read.
pub(super) fn several_cards(flows: &BTreeMap<String, ProjectFlows>) -> bool {
    flows
        .values()
        .flat_map(BTreeMap::values)
        .any(|runs| runs.cards() > 1)
}

pub(super) fn store(flows: &BTreeMap<String, ProjectFlows>) -> Vec<StoredFlow> {
    flows
        .iter()
        .flat_map(|(project, runs)| runs.values().map(move |f| (project, f)))
        .map(|(project, f)| StoredFlow {
            others: agora_mesh::flow_store::store_others(f),
            ..store_one(project, &f.oldest())
        })
        .collect()
}

/// The flows a store kept, each for a team of this board that holds that very flow (ADR-0169 Amendment D: one for each flow in force);
/// anything else refuses the store.
pub(super) fn restore(
    stored: Vec<StoredFlow>,
    teams: &BTreeMap<String, agora_core::team::TeamState>,
) -> io::Result<BTreeMap<String, ProjectFlows>> {
    restore_with(stored, teams, true)
}

/// [`restore`], keeping any [`agora_core::flow_run::Phase::CheckSent`] intact so open can settle
/// it against the imported cards (t-18437).
pub(super) fn restore_keeping_check(
    stored: Vec<StoredFlow>,
    teams: &BTreeMap<String, agora_core::team::TeamState>,
) -> io::Result<BTreeMap<String, ProjectFlows>> {
    restore_with(stored, teams, false)
}

fn restore_with(
    stored: Vec<StoredFlow>,
    teams: &BTreeMap<String, agora_core::team::TeamState>,
    lose_check: bool,
) -> io::Result<BTreeMap<String, ProjectFlows>> {
    let mut flows: BTreeMap<String, ProjectFlows> = BTreeMap::new();
    for f in stored {
        let sha256 = unhex32(&f.sha256).ok_or_else(invalid)?;
        let kept = teams.get(&f.project).and_then(|t| t.flow_of(&sha256));
        if kept.is_none()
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
            || flows
                .get(&f.project)
                .is_some_and(|runs| runs.contains_key(&sha256))
        {
            return Err(invalid());
        }
        let run = match f.run {
            // A check out when the node stopped is lost unless a stored decision already ended it (t-6003 Q4, t-18437).
            Some(run) => {
                Some(agora_mesh::flow_store::restore(run).ok_or_else(invalid)?).map(|mut r| {
                    if lose_check {
                        r.lose_check();
                    }
                    r
                })
            }
            None => None,
        };
        let runtime = FlowRuntime {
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
            // Set from the file beside the store ([`super::pauses`]).
            refused_why: None,
        };
        let runs = if lose_check {
            agora_mesh::flow_store::restore_others(runtime, f.others)
        } else {
            agora_mesh::flow_store::restore_others_keeping_check(runtime, f.others)
        }
        .ok_or_else(invalid)?;
        flows.entry(f.project).or_default().insert(sha256, runs);
    }
    // Every kept flow has its runtime: a store that dropped one is not this node's.
    if teams.iter().any(|(p, t)| {
        t.flows().iter().any(|k| {
            !flows
                .get(p)
                .is_some_and(|runs| runs.contains_key(&k.sha256))
        })
    }) {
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
fn in_force(runs: &FlowRuns) -> bool {
    matches!(runs.state(), FlowState::Enabled | FlowState::BudgetSpent)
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
    /// The flow kept for `project` and what it has done, if one is (ADR-0169 Amendment D: the one enabled last).
    pub(in crate::mesh_server) fn flow(&self, project: &str) -> Option<(KeptFlow, FlowRuntime)> {
        let sha256 = self.teams.get(project)?.flow()?.sha256;
        self.flow_by(project, &sha256)
    }

    /// ADR-0169 Amendment D (t-11088 b4a): the flow of hash `sha256` in force for `project` and what it has done, if it is one: the runtime of
    /// its oldest card.
    pub(in crate::mesh_server) fn flow_by(
        &self,
        project: &str,
        sha256: &[u8; 32],
    ) -> Option<(KeptFlow, FlowRuntime)> {
        let kept = self.teams.get(project)?.flow_of(sha256)?.clone();
        let runtime = self.flows.get(project)?.get(sha256)?.oldest();
        Some((kept, runtime))
    }

    /// The flow of hash `sha256` in force for `project`, with every card it has in hand.
    pub(in crate::mesh_server) fn runs_by(
        &self,
        project: &str,
        sha256: &[u8; 32],
    ) -> Option<FlowRuns> {
        self.teams.get(project)?.flow_of(sha256)?;
        self.flows.get(project)?.get(sha256).cloned()
    }

    /// Whether the run that `before` was read from has not moved since ([`FlowRuns::stands`]).
    pub(in crate::mesh_server) fn flow_stands(&self, project: &str, before: &FlowRuntime) -> bool {
        self.runs_by(project, &before.sha256)
            .is_some_and(|runs| runs.stands(before).is_some())
    }

    /// t-15709: the hashes of the flows `project` keeps on this board.
    pub(in crate::mesh_server) fn flow_hashes(&self, project: &str) -> Vec<[u8; 32]> {
        self.runs_of(project)
            .into_iter()
            .map(|(kept, _)| kept.sha256)
            .collect()
    }

    /// ADR-0169 Amendment D (t-11088 b4a): each flow in force for `project` and what it has done, in the order enabled (the last last): a
    /// row for each card it has in hand, one without a card when it has none.
    pub(in crate::mesh_server) fn flows_of(&self, project: &str) -> Vec<(KeptFlow, FlowRuntime)> {
        self.runs_of(project)
            .into_iter()
            .flat_map(|(kept, runs)| runs.rows().into_iter().map(move |rt| (kept.clone(), rt)))
            .collect()
    }

    /// [`Self::flows_of`], one row for each flow with all its cards.
    pub(in crate::mesh_server) fn runs_of(&self, project: &str) -> Vec<(KeptFlow, FlowRuns)> {
        let (Some(team), Some(runs)) = (self.teams.get(project), self.flows.get(project)) else {
            return Vec::new();
        };
        team.flows()
            .iter()
            .filter_map(|kept| Some((kept.clone(), runs.get(&kept.sha256)?.clone())))
            .collect()
    }

    /// t-15677, t-15921: whether a flow of `project` is the only one that may give card `task` now, as on the hub's board
    /// ([`agora_mesh::flow_drive::keeps_for_its_give`]).
    pub(in crate::mesh_server) fn flow_gives_next(
        &self,
        mesh: &Mutex<Mesh>,
        project: &str,
        task: &str,
    ) -> bool {
        let review_on = !self.without_review(project);
        let keeps = |flow: &agora_core::flow::Flow, rt: &FlowRuntime| {
            let mesh = mesh.lock().unwrap_or_else(|e| e.into_inner());
            agora_mesh::flow_drive::keeps_for_its_give(flow, rt, &mesh, project, review_on, task)
        };
        self.flows_of(project).iter().any(|(kept, rt)| {
            (rt.task.as_deref() == Some(task) || rt.review_task.as_deref() == Some(task))
                && agora_protocol::flow::record_parts(&kept.statement)
                    .and_then(|(s, _)| agora_core::flow::parse(&s.flow).ok())
                    .is_some_and(|f| keeps(&f, rt))
        })
    }

    /// t-17069: whether a flow of `project` goes on with card `task` when the person returns its work, as on the hub's board
    /// ([`agora_mesh::flow_drive::keeps_returned`]).
    pub(in crate::mesh_server) fn flow_keeps_returned(&self, project: &str, task: &str) -> bool {
        self.flows_of(project).iter().any(|(kept, rt)| {
            rt.task.as_deref() == Some(task)
                && agora_protocol::flow::record_parts(&kept.statement)
                    .and_then(|(s, _)| agora_core::flow::parse(&s.flow).ok())
                    .is_some_and(|f| agora_mesh::flow_drive::keeps_returned(&f, rt, task))
        })
    }

    /// t-17069: whether a flow of `project` goes on with card `task` when the person takes it back from its agent, as on the hub's board
    /// ([`agora_mesh::flow_drive::keeps_taken_back`]).
    pub(in crate::mesh_server) fn flow_keeps_taken_back(&self, project: &str, task: &str) -> bool {
        self.flows_of(project).iter().any(|(kept, rt)| {
            rt.task.as_deref() == Some(task)
                && agora_protocol::flow::record_parts(&kept.statement)
                    .and_then(|(s, _)| agora_core::flow::parse(&s.flow).ok())
                    .is_some_and(|f| agora_mesh::flow_drive::keeps_taken_back(&f, rt, task))
        })
    }

    /// [`Self::flow_gives_next`] as the refusal of any other claim of the card.
    pub(in crate::mesh_server) fn free_of_a_flows_give(
        &self,
        mesh: &Mutex<Mesh>,
        project: &str,
        task: &str,
    ) -> Result<(), agora_protocol::Error> {
        if self.flow_gives_next(mesh, project, task) {
            return Err(
                agora_protocol::Error::new(agora_protocol::ErrorCode::FlowNotEnabled)
                    .with("reason", "giving"),
            );
        }
        Ok(())
    }

    /// ADR-0169 Amendment D (t-11088 b4a): the cards the runs of `project`'s flows hold (the tasks in hand and the review tasks made for
    /// them), which every flow's `take` passes over: one task, one run.
    pub(in crate::mesh_server) fn held_by_flows(&self, project: &str) -> Vec<String> {
        self.flows
            .get(project)
            .into_iter()
            .flat_map(|runs| runs.values())
            .flat_map(|runs| runs.held().cloned())
            .collect()
    }

    /// ADR-0169 Amendment D (t-11088 b4b): the flows in force for `project` that a statement adding or replacing one (`meaning`) ends:
    /// those whose run was stopped or expired, other than the one it replaces. One paused at its budget is not ended: it
    /// waits for the owner to enable it again (t-15681). None for a statement that replaces them all.
    pub(in crate::mesh_server) fn ended_flows(
        &self,
        project: &str,
        meaning: Enables,
    ) -> Vec<[u8; 32]> {
        if meaning == Enables::ReplacesAll {
            return Vec::new();
        }
        self.runs_of(project)
            .into_iter()
            .filter(|(kept, runs)| {
                Enables::Replaces(kept.sha256) != meaning
                    && matches!(runs.state(), FlowState::Stopped | FlowState::Expired)
            })
            .map(|(kept, _)| kept.sha256)
            .collect()
    }

    /// ADR-0169 decision 5: the owner's flow, taken at the next team version and written with a fresh budget in one commit. The same
    /// flow enabled again keeps the task in hand and where the next take starts (its paused runs go on); another one starts afresh.
    /// ADR-0169 Amendment D (t-11088 b4b): as `meaning` says, every other flow in force leaves the team with it (`FlowSet`), or it is
    /// added beside them (`FlowAdd`) or replaces one (`FlowReplace`), the ended ones ([`Self::ended_flows`]) leaving in the same version.
    /// Each flow that left is told `REPLACED`, before the new one is told `ENABLED`. Returns the hashes of the flows that left, whose
    /// work the caller takes back.
    pub(in crate::mesh_server) fn enable_flow(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        expected: u64,
        flow: KeptFlow,
        meaning: Enables,
    ) -> Result<Vec<[u8; 32]>, TeamWrite<TeamError>> {
        let in_force = self.runs_of(project);
        // The same flow enabled again: its paused runs go on (t-6003 Q4).
        // ADR-0185: fresh pins confirm the same flow ([`Self::end_unconfirmed`] came first); a pinned flow over an ordinary one is another.
        let same = in_force.iter().find(|(kept, _)| {
            kept.sha256 == flow.sha256
                && agora_protocol::flow::same_flow(&kept.statement, &flow.statement)
        });
        let mut enabled = FlowRuns::enabled_again(flow.sha256, same.map(|(_, runs)| runs));
        if let Some(read) = agora_protocol::flow::record_parts(&flow.statement)
            .and_then(|(statement, _)| agora_core::flow::parse(&statement.flow).ok())
        {
            let mesh = mesh.lock().unwrap_or_else(|e| e.into_inner());
            enabled.each_run(|rt| rt.give_again(&read, &mesh, project));
        }
        let ended = self.ended_flows(project, meaning);
        let leaves = |sha: &[u8; 32]| match meaning {
            Enables::ReplacesAll => true,
            Enables::AddsBeside => ended.contains(sha),
            Enables::Replaces(replaced) => *sha == replaced || ended.contains(sha),
        };
        let left: Vec<KeptFlow> = in_force
            .iter()
            .map(|(kept, _)| kept.clone())
            .filter(|kept| kept.sha256 != flow.sha256 && leaves(&kept.sha256))
            .collect();
        let mut runs: ProjectFlows = in_force
            .iter()
            .filter(|(kept, _)| !leaves(&kept.sha256))
            .map(|(kept, runs)| (kept.sha256, runs.clone()))
            .collect();
        runs.insert(flow.sha256, enabled);
        let previous = self.flows.insert(project.to_string(), runs);
        let change = match meaning {
            Enables::ReplacesAll => TeamChange::FlowSet { flow: flow.clone() },
            Enables::AddsBeside => TeamChange::FlowAdd {
                flow: flow.clone(),
                ended,
            },
            Enables::Replaces(replaces) => TeamChange::FlowReplace {
                flow: flow.clone(),
                replaces,
                ended,
            },
        };
        match self.change_team(mesh, project, |team| team.apply(expected, &change)) {
            Ok(_) => {
                for old in &left {
                    self.tell_flow(flow_changed(project, old, FlowState::Replaced));
                }
                self.tell_flow(flow_changed(project, &flow, FlowState::Enabled));
                Ok(left.iter().map(|k| k.sha256).collect())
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
    /// answered. `false` when `sha256` is not a flow in force for `project`, or it is not enabled (nothing to stop).
    pub(in crate::mesh_server) fn set_flow_state(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        sha256: &[u8],
        state: FlowState,
    ) -> Result<bool, TeamWrite<()>> {
        let moved = self.move_flows(
            mesh,
            project,
            |runs| {
                runs.sha256().as_slice() == sha256
                    && (runs.state() == FlowState::Enabled
                        // t-15715: one paused at its budget is still in force, so the owner's Stop ends it too.
                        || (state == FlowState::Stopped && runs.state() == FlowState::BudgetSpent))
            },
            state,
        )?;
        Ok(!moved.is_empty())
    }

    /// ADR-0169 Amendment D (t-11088 b4a, as the hub's b3a): the owner's Stop with no hash (an older window's) stops every flow in
    /// force, one paused at its budget included ("stop" means every one), in one durable write.
    /// Returns the flows stopped, in the order enabled (empty when none was in force).
    pub(in crate::mesh_server) fn stop_every_flow(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
    ) -> Result<Vec<KeptFlow>, TeamWrite<()>> {
        self.move_flows(mesh, project, in_force, FlowState::Stopped)
    }

    /// Moves each of `project`'s flows in force that `pick` takes to `state`, written durably in one commit, then tells each. Returns
    /// the flows it moved, in the order enabled. Nothing changes on an error.
    fn move_flows(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        pick: impl Fn(&FlowRuns) -> bool,
        state: FlowState,
    ) -> Result<Vec<KeptFlow>, TeamWrite<()>> {
        if !self.projects.contains(project) || self.failed {
            return Err(TeamWrite::Unavailable);
        }
        let moving: Vec<KeptFlow> = self
            .runs_of(project)
            .into_iter()
            .filter(|(_, runs)| pick(runs))
            .map(|(kept, _)| kept)
            .collect();
        if moving.is_empty() {
            return Ok(moving);
        }
        let previous = self.flows.get(project).cloned();
        if let Some(runs) = self.flows.get_mut(project) {
            for kept in &moving {
                if let Some(r) = runs.get_mut(&kept.sha256) {
                    r.move_to(state);
                }
            }
        }
        let next = mesh.lock().unwrap_or_else(|e| e.into_inner()).next_id();
        let rows = self.committed_rows.values().cloned().collect();
        if let Err(error) = self.commit_rows(next, rows) {
            if let Some(previous) = previous {
                self.flows.insert(project.to_string(), previous);
            }
            return Err(if self.not_saved(&error) {
                TeamWrite::NotSaved
            } else if !self.failed && error.kind() == io::ErrorKind::StorageFull {
                TeamWrite::Full
            } else {
                TeamWrite::Unavailable
            });
        }
        for kept in &moving {
            self.tell_flow(flow_changed(project, kept, state));
        }
        Ok(moving)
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
        let sha256 = <[u8; 32]>::try_from(sha256).map_err(|_| not_enabled())?;
        let run = self.runs_by(project, &sha256);
        let run = run.and_then(|runs| runs.lane_of(task));
        let Some(((kept, _), before)) = self.flow_by(project, &sha256).zip(run) else {
            return Err(not_enabled());
        };
        if before.state != FlowState::Enabled {
            return Err(not_enabled());
        }
        self.end_flow_run(mesh, project, &kept, before, task, StepWord::Stopped)
    }

    /// t-15713 (ADR-0185): before the pinned `flow` takes the place of the same flow with other pins at version `expected` + 1: a run of it
    /// ends when the agent that has its card is not one the new pins name ([`FlowRuntime::confirmed_by`]). Each written first and alone, so
    /// a node that stops here has no run that goes on for an agent nobody confirmed. Returns the runs it ended.
    pub(in crate::mesh_server) fn end_unconfirmed(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        expected: u64,
        flow: &KeptFlow,
    ) -> Result<Vec<agora_mesh::flow_drive::StoppedRun>, agora_protocol::Error> {
        use agora_protocol::flow::{record_parts, record_pins, same_flow};
        let team = self.team(project);
        let runs = self.runs_by(project, &flow.sha256);
        let Some(((kept, _), runs)) = self.flow_by(project, &flow.sha256).zip(runs) else {
            return Ok(Vec::new());
        };
        if team.version() != expected
            || !same_flow(&kept.statement, &flow.statement)
            || record_pins(&kept.statement) == record_pins(&flow.statement)
        {
            return Ok(Vec::new());
        }
        let (Some((old, _)), Some((new, _))) =
            (record_parts(&kept.statement), record_parts(&flow.statement))
        else {
            return Ok(Vec::new());
        };
        let mut ended = Vec::new();
        for before in runs.rows() {
            let Some(task) = before.task.clone() else {
                continue;
            };
            let reach = agora_mesh::flow_drive::Reach::Machine(&self.node);
            let goes_on = {
                let mesh = mesh.lock().unwrap_or_else(|e| e.into_inner());
                before.confirmed_by(&old, &new, &team, reach, &mesh, project)
            };
            if !goes_on {
                let why = StepWord::AgentNotConfirmed;
                ended.push(self.end_flow_run(mesh, project, &kept, before, &task, why)?);
            }
        }
        Ok(ended)
    }

    /// Ends the run `before` of the flow `kept` that holds `task`, and says `why` in the history of its cards.
    fn end_flow_run(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        kept: &KeptFlow,
        before: FlowRuntime,
        task: &str,
        why: StepWord,
    ) -> Result<agora_mesh::flow_drive::StoppedRun, agora_protocol::Error> {
        let not_enabled = || agora_protocol::Error::new(agora_protocol::ErrorCode::FlowNotEnabled);
        let mut next = before.clone();
        let stopped = next.stop_task(task).ok_or_else(not_enabled)?;
        // The hub's runner writes the same lines for a shared project: one for the task, one for its review task (t-6661).
        let statement =
            agora_protocol::flow::record_parts(&kept.statement).map(|(statement, _)| statement);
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
                why,
                went_back: stopped.went_back,
            })
            .collect();
        let steps = StepsTaken {
            flow: &name,
            taken: &taken,
            now_ms: super::super::now_ms(),
        };
        self.write_flow_taken(mesh, project, &before, next, None, Some(&steps))?;
        Ok(stopped)
    }
}

impl LocalBoards {
    /// A person's edit of this node's own board ([`Self::mutate_readable`]). t-15828: one that puts the card `to_do` in To do gives it back
    /// to the flows whose run of it was ended, in the same write.
    pub(in crate::mesh_server) fn mutate_by_person<T>(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        to_do: Option<&str>,
        change: impl FnOnce(&mut Mesh) -> Result<T, agora_protocol::Error>,
    ) -> Result<T, agora_protocol::Error> {
        let mut again = self.flows.get(project).cloned().unwrap_or_default();
        let mut cleared = false;
        for runs in again.values_mut() {
            cleared |= to_do.is_some_and(|task| runs.take_again(task));
        }
        if !cleared {
            return self.mutate_readable(mesh, project, change);
        }
        let before = self.flows.insert(project.to_string(), again);
        let made = self.mutate_readable(mesh, project, change);
        if made.is_err() {
            if let Some(before) = before {
                self.flows.insert(project.to_string(), before);
            }
        }
        made
    }
}

/// A board change a flow's step makes, applied to the staged broker of its project.
pub(in crate::mesh_server) type BoardChange<'a> =
    dyn FnMut(&mut Mesh) -> Result<(), agora_protocol::Error> + 'a;

impl LocalBoards {
    /// t-6003 S3b-3a: the driver's write. `after`, the step decided from `before` (one card's runtime of a flow in force for `project`, as
    /// the driver read it), is written with `change` to the board, when there is one, in one durable commit: a run never records a step its
    /// board change did not make, nor the other way round. `flow.not_enabled` when that run is `before` no longer. A state other than the
    /// one kept is told to the hub. Nothing changes on an error.
    pub(in crate::mesh_server) fn write_flow(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        before: &FlowRuntime,
        after: FlowRuntime,
        change: Option<&mut BoardChange<'_>>,
    ) -> Result<(), agora_protocol::Error> {
        self.write_flow_taken(mesh, project, before, after, change, None)
    }

    /// [`Self::write_flow`] with the steps the run took, which go into their cards' histories in the same commit (t-6661).
    #[allow(clippy::too_many_arguments)] // the run's two states, the board change and its history lines
    pub(in crate::mesh_server) fn write_flow_taken(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        before: &FlowRuntime,
        after: FlowRuntime,
        change: Option<&mut BoardChange<'_>>,
        steps: Option<&StepsTaken<'_>>,
    ) -> Result<(), agora_protocol::Error> {
        let unavailable = || super::super::board_unavailable(project);
        let Some((kept, _)) = self.flow_by(project, &before.sha256) else {
            return Err(agora_protocol::Error::new(
                agora_protocol::ErrorCode::FlowNotEnabled,
            ));
        };
        if !self.project_writable(project) || self.failed {
            return Err(unavailable());
        }
        let state = after.state;
        let previous = self.step_flow(project, before, &after)?;
        let undo = steps.map(|steps| self.record_steps(steps));
        let revision = self.revision;
        let written = match change {
            Some(change) => self.mutate(mesh, project, |m| change(m)).and_then(|()| {
                // The change left the board as it was: the run is written alone.
                if self.revision == revision {
                    self.commit_flows_alone(mesh)
                        .map_err(|e| self.unwritten(project, &e))
                } else {
                    Ok(())
                }
            }),
            None => self
                .commit_flows_alone(mesh)
                .map_err(|e| self.unwritten(project, &e)),
        };
        if let Err(e) = written {
            self.put_flow(project, previous);
            if let Some(undo) = undo {
                self.undo_history(undo);
            }
            return Err(e);
        }
        if state != before.state {
            self.tell_flow(flow_changed(project, &kept, state));
        }
        Ok(())
    }

    /// ADR-0169 Amendment D (t-11088 b4a): `flow` added beside the flows in force at the next team version, with a fresh run, as the
    /// owner's add will be (b4b); for tests of several flows until then.
    #[cfg(test)]
    pub(in crate::mesh_server) fn add_flow_for_test(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        expected: u64,
        flow: KeptFlow,
    ) -> bool {
        self.put_flow(project, FlowRuns::enabled(flow.sha256));
        let change = TeamChange::FlowAdd {
            flow: flow.clone(),
            ended: Vec::new(),
        };
        let added = self
            .change_team(mesh, project, |team| team.apply(expected, &change))
            .is_ok();
        if added {
            self.tell_flow(flow_changed(project, &flow, FlowState::Enabled));
        }
        added
    }

    /// Sets what a flow in force for `project` has done (under its own hash).
    fn put_flow(&mut self, project: &str, runs: FlowRuns) {
        self.flows
            .entry(project.to_string())
            .or_default()
            .insert(runs.sha256(), runs);
    }

    /// Takes the step from `before` to `after` of one card of a flow kept for `project`, in memory ([`FlowRuns::step`]). Returns what the
    /// flow was, to put back when the write fails.
    fn step_flow(
        &mut self,
        project: &str,
        before: &FlowRuntime,
        after: &FlowRuntime,
    ) -> Result<FlowRuns, agora_protocol::Error> {
        let runs = self
            .flows
            .get_mut(project)
            .and_then(|runs| runs.get_mut(&before.sha256));
        runs.and_then(|runs| {
            let next = runs.step(before, after).ok()?;
            Some(std::mem::replace(runs, next))
        })
        .ok_or_else(|| agora_protocol::Error::new(agora_protocol::ErrorCode::FlowNotEnabled))
    }

    /// t-17166: stages owed notices for `runtime` in the sidecar before `write_flow_taken` commits. No filesystem I/O if `notices` is
    /// empty.
    pub(in crate::mesh_server) fn stage_flow_notices(
        &mut self,
        project: &str,
        before: &FlowRuntime,
        runtime: &FlowRuntime,
        notices: &[agora_mesh::flow_drive::Notice],
        now_ms: u64,
    ) -> Vec<super::flow_notices::OwedNotice> {
        // A final step leaves no row for its card. Bind it to the actual set
        // of remaining cards, using the same transition as the pending commit.
        let finished = if runtime.task.is_none() {
            self.flows
                .get(project)
                .and_then(|flows| flows.get(&before.sha256))
                .and_then(|runs| runs.step(before, runtime).ok())
                .map(|runs| StoredFlow {
                    others: agora_mesh::flow_store::store_others(&runs),
                    ..store_one(project, &runs.oldest())
                })
        } else {
            None
        };
        super::flow_notices::stage(
            &self.path,
            &mut self.flow_notices,
            project,
            runtime,
            finished.as_ref(),
            notices,
            now_ms,
        )
    }

    pub(in crate::mesh_server) fn mark_flow_notices_committed(&mut self) {
        self.flow_notices.committed(&self.path);
    }

    pub(in crate::mesh_server) fn clear_flow_notices(&mut self, ids: &[String]) {
        self.flow_notices.remove(&self.path, ids);
    }

    /// Hide notices after an uncertain write. Keep them on disk for the next opening snapshot.
    pub(in crate::mesh_server) fn forget_flow_notices_in_memory(&mut self, ids: &[String]) {
        self.flow_notices.defer(ids);
    }

    /// t-17166: whether a previous write left this board frozen (`BoardUnavailable`, outcome unknown).
    pub(in crate::mesh_server) fn is_failed(&self) -> bool {
        self.failed
    }

    /// t-18437: resolves any restored runs still in `CheckSent` against the imported `tasks`
    /// and kept flows, so a person's Accept or Return already stored before restart is followed.
    /// History lines are added in memory only; the `commit` that follows open writes them via
    /// `history::keep_read` once the board write succeeds.
    pub(super) fn settle_restored_checks(
        &mut self,
        tasks: &[agora_mesh::broker::TaskEntry],
        now_ms: u64,
    ) {
        let mut recorded: Vec<(String, Vec<agora_mesh::flow_drive::Taken>)> = Vec::new();
        for (project, project_flows) in &mut self.flows {
            let team = self.teams.get(project);
            for (sha256, runs) in project_flows {
                let parsed = team.and_then(|t| t.flow_of(sha256)).and_then(|kept| {
                    let (stmt, _) = agora_protocol::flow::record_parts(&kept.statement)?;
                    let flow = agora_core::flow::parse(&stmt.flow).ok()?;
                    Some((stmt, flow, kept.expires_at_ms))
                });
                let flow_name = parsed
                    .as_ref()
                    .map(|(s, _, _)| s.name.clone())
                    .unwrap_or_default();
                runs.each_run(|rt| {
                    let card = rt.task.as_deref().and_then(|id| {
                        tasks
                            .iter()
                            .find(|t| t.project == *project && t.id.as_str() == id)
                    });
                    let taken = agora_mesh::flow_drive::settle_restored_check(
                        rt,
                        parsed.as_ref().map(|(s, f, e)| (s, f, *e)),
                        card,
                        now_ms,
                    );
                    if !taken.is_empty() {
                        recorded.push((flow_name.clone(), taken));
                    }
                });
            }
        }
        for (flow_name, taken) in &recorded {
            let steps = StepsTaken {
                flow: flow_name,
                taken,
                now_ms,
            };
            self.record_steps(&steps);
        }
        self.flow_runs = self.flow_runs_now();
    }

    /// t-17166: the owed notices currently waiting in the sidecar (reloading first if an earlier read failed).
    pub(in crate::mesh_server) fn pending_flow_notices(
        &mut self,
    ) -> Vec<super::flow_notices::OwedNotice> {
        self.flow_notices.pending(&self.path)
    }

    /// t-6003 S3b-3b: a flow's give. `claim` (the card claimed for the agent, under `anchor`) is written with `after`, the run that
    /// records the give, in one durable commit, and only while that flow in force for `project` is still `before` (`flow.not_enabled`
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
        if !self.flow_stands(project, before)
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
        let assignee = after.given_agent.clone();
        let previous = self.step_flow(project, before, &after)?;
        let undo = steps.map(|steps| self.record_steps_for(steps, assignee.as_deref()));
        let written = self.mutate_with_anchor(mesh, project, anchor, claim);
        let written = match written {
            // A claim always changes the board; one that did not leaves nothing to record.
            Ok(_) if self.revision == revision => Err(super::super::board_unavailable(project)),
            other => other,
        };
        if written.is_err() {
            self.put_flow(project, previous);
            if let Some(undo) = undo {
                self.undo_history(undo);
            }
        }
        written
    }

    /// t-6003 Q7(a): the review task a flow makes for its task `reviews` before it gives it, written with `made`, the step from `before` (one
    /// card's runtime of a flow in force for `project`, as the driver read it), which then names it as its `review_task`, in one durable
    /// commit: a restart finds the review task the run made and gives that one, never a second. Returns its id. Nothing changes on an error.
    pub(in crate::mesh_server) fn write_flow_review(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        before: &FlowRuntime,
        mut made: FlowRuntime,
        reviews: &str,
        now: u64,
    ) -> Result<String, agora_protocol::Error> {
        let not_enabled = || agora_protocol::Error::new(agora_protocol::ErrorCode::FlowNotEnabled);
        let previous = self
            .flows
            .get(project)
            .and_then(|runs| runs.get(&before.sha256))
            .filter(|runs| runs.step(before, &made).is_ok())
            .cloned()
            .ok_or_else(not_enabled)?;
        if self.failed {
            return Err(super::super::board_unavailable(project));
        }
        let id_made = std::cell::RefCell::new(None::<String>);
        let written = self.mutate_and_commit(
            mesh,
            project,
            None,
            |m| {
                let id = m.flow_create_review(project, reviews, now)?;
                *id_made.borrow_mut() = Some(id.as_str().to_string());
                Ok(id.as_str().to_string())
            },
            |board, candidate| {
                made.review_task = id_made.borrow().clone();
                board
                    .step_flow(project, before, &made)
                    .map_err(|_| invalid())?;
                board.commit_project(project, candidate, None)
            },
        );
        if written.is_err() {
            self.put_flow(project, previous);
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
    pub(in crate::mesh_server) fn flow_runs_now(&self) -> BTreeMap<String, v1::TaskFlowRun> {
        let mut runs = BTreeMap::new();
        for (project, rt) in self.flows.iter().flat_map(|(p, runs)| {
            runs.values()
                .flat_map(FlowRuns::rows)
                .map(move |rt| (p, rt))
        }) {
            let Some(task) = rt.task.as_ref() else {
                continue;
            };
            let Some(kept) = self.teams.get(project).and_then(|t| t.flow_of(&rt.sha256)) else {
                continue;
            };
            let Some((statement, _)) = agora_protocol::flow::record_parts(&kept.statement) else {
                continue;
            };
            let view = rt.card_on_board(&statement, |review, task| {
                self.committed_rows.get(review).is_some_and(|row| {
                    row.project == *project
                        && row.state == State::Open
                        && row.reviews.as_deref() == Some(task)
                        && row
                            .task_fields()
                            .is_ok_and(|f| agora_mesh::flow_drive::review_left(f.as_ref()))
                })
            });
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
    /// the hub when it is told everything again or the flows' changes were dropped with the teams'. ADR-0169 Amendment D: each of a
    /// project's flows in force, in the order enabled, so the one enabled last is told last (the hub's view reads that one as the board's
    /// flow).
    pub(super) fn flows_stated(&self) -> Vec<Body> {
        self.flows
            .keys()
            .flat_map(|project| {
                self.runs_of(project)
                    .into_iter()
                    .map(move |(kept, runs)| flow_changed(project, &kept, runs.state()))
            })
            .collect()
    }

    /// ADR-0212: the flows [`Self::flows_stated`] says that are no longer in force.
    pub(super) fn flow_ids_over(&self) -> impl Iterator<Item = String> + '_ {
        let runs = self.flows.values().flat_map(|runs| runs.values());
        runs.filter(|rt| !in_force(rt))
            .map(|rt| super::super::flow_id(&rt.sha256()))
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
        self.use_told.retain_flows(|p, sha| {
            flows
                .get(p)
                .and_then(|runs| runs.get(sha))
                .is_some_and(in_force)
                && !shared(p)
        });
        let due: Vec<Body> = flows
            .iter()
            .flat_map(|(p, runs)| runs.values().map(move |rt| (p, rt)))
            .filter(|(p, rt)| in_force(rt) && !shared(p))
            .filter_map(|(p, rt)| {
                let used = agora_mesh::flow_drive::wire_use(rt.used(), now_ms);
                self.use_told.due(p, rt.sha256(), used, now_ms)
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
            .flat_map(|(p, runs)| runs.values().map(move |rt| (p, rt)))
            .filter(|(p, rt)| in_force(rt) && !shared.contains(*p))
            .map(|(p, rt)| {
                let used = agora_mesh::flow_drive::wire_use(rt.used(), now_ms);
                Body::FlowUseChanged(use_told.restated(p, rt.sha256(), used, now_ms))
            })
            .collect()
    }

    /// ADR-0176: the projects that keep a flow's run, whatever its state.
    pub(in crate::mesh_server) fn flow_projects(&self) -> Vec<String> {
        self.flows.keys().cloned().collect()
    }

    /// The flows that are enabled, each by its project and hash (ADR-0169 Amendment D: several a project, in the order enabled), for the
    /// driver to look at.
    pub(in crate::mesh_server) fn enabled_flows(&self) -> Vec<(String, [u8; 32])> {
        self.flows
            .keys()
            .flat_map(|project| {
                self.runs_of(project)
                    .into_iter()
                    .filter(|(_, runs)| runs.state() == FlowState::Enabled)
                    .map(move |(kept, _)| (project.clone(), kept.sha256))
            })
            .collect()
    }
}
