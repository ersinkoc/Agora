//! ADR-0169 (t-6003 S3b-2): the owner's `FlowEnable` and `FlowStop` on this node's board, for a project only this node writes. The control
//! layer checks the statement (its project, the version it makes, the flow it carries and the owner's signature); the board takes it at
//! the next team version and keeps what the flow does since, in one durable commit. A shared project's flow is the hub's.

use std::sync::Arc;

use agora_core::team::{KeptFlow, TeamError};
use agora_protocol::flow::Enables;
use agora_protocol::v1::{self, FlowState};
use agora_protocol::{Error, ErrorCode};

use super::local_board::teams::TeamWrite;
use super::MeshServer;

fn board_error(project: &str, e: TeamWrite<TeamError>) -> Error {
    match e {
        // ADR-0169 Amendment D: a flow replaced that is not in force (or added while in force) is a stale view of the flows.
        TeamWrite::Refused(TeamError::StaleVersion { .. } | TeamError::FlowNotInForce) => {
            Error::new(ErrorCode::FlowStaleVersion)
        }
        TeamWrite::Refused(TeamError::FlowTooMany) => Error::new(ErrorCode::FlowTooMany)
            .with("limit", agora_core::team::MAX_FLOWS.to_string().as_str()),
        TeamWrite::Refused(_) => {
            Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "flow")
        }
        TeamWrite::Joining => Error::new(ErrorCode::TeamJoining).with("project_id", project),
        TeamWrite::Full => {
            Error::board_full_cause(project, agora_protocol::board_limit::TEAM_STORAGE)
        }
        TeamWrite::NotSaved => super::board_not_saved(project),
        TeamWrite::Unavailable => {
            Error::new(ErrorCode::BoardUnavailable).with("project_id", project)
        }
    }
}

/// What enabling a flow did. A run that ended because its agent was not confirmed (t-15713) has ended also when the flow itself could not
/// be stored, so its gives and its check are taken back either way.
pub(crate) struct EnabledFlow {
    /// The flows that left the team for this one.
    pub(crate) left: Result<Vec<[u8; 32]>, Error>,
    pub(crate) ended: Vec<agora_mesh::flow_drive::StoppedRun>,
}

impl MeshServer {
    /// Whether this node's board writes `project` without Review (a board adopted for its team): an `ask review` step could never be
    /// decided there (t-6003 Q8). `None` when the board does not write it.
    pub(crate) fn flow_board_review(&self, project: &str) -> Option<bool> {
        if self.is_shared(project) {
            return None;
        }
        let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let board = boards.as_ref().filter(|b| b.has_project(project))?;
        Some(!board.without_review(project))
    }

    /// The team as this node's board keeps it, for a flow's bindings to be checked against.
    pub(crate) fn flow_team(&self, project: &str) -> agora_core::team::TeamState {
        self.local_team(project)
    }

    /// ADR-0169 decision 5: the owner's checked flow, taken at the next team version (`expected` + 1) on this node's board, as
    /// `meaning` says (ADR-0169 Amendment D: replacing every flow in force, added beside them, or replacing one). Returns the hashes of the
    /// flows that left the team with it, whose work the caller takes back. A flow added or replacing one is refused with `flow.overlap`
    /// when one of its `take` steps could take a card another flow staying in force takes.
    pub(crate) fn enable_flow(
        &self,
        project: &str,
        expected: u64,
        flow: KeptFlow,
        meaning: Enables,
    ) -> Result<EnabledFlow, Error> {
        if self.is_shared(project) {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "project_id"));
        }
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(board) = boards.as_mut().filter(|b| b.has_project(project)) else {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "project_id"));
        };
        if meaning != Enables::ReplacesAll {
            let parsed = |kept: &KeptFlow| {
                let (statement, _) = agora_protocol::flow::record_parts(&kept.statement)?;
                let parsed = agora_core::flow::parse(&statement.flow).ok()?;
                Some((statement.name, parsed))
            };
            let (_, new) = parsed(&flow).ok_or_else(|| {
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "flow")
            })?;
            let ended = board.ended_flows(project, meaning);
            // The flow it replaces, the ended ones and the same flow in force (which the team refuses as stale) are no others.
            let others: Vec<(String, agora_core::flow::Flow)> = board
                .runs_of(project)
                .iter()
                .filter(|(kept, _)| {
                    Enables::Replaces(kept.sha256) != meaning
                        && !ended.contains(&kept.sha256)
                        && kept.sha256 != flow.sha256
                })
                .filter_map(|(kept, _)| parsed(kept))
                .collect();
            if let Some((other, step)) = agora_core::flow::overlap(
                &new,
                others.iter().map(|(name, flow)| (name.as_str(), flow)),
            ) {
                return Err(Error::new(ErrorCode::FlowOverlap)
                    .with("flow", other.as_str())
                    .with("step", step.as_str()));
            }
        }
        let ended = board.end_unconfirmed(&self.mesh, project, expected, &flow)?;
        let left = board.enable_flow(&self.mesh, project, expected, flow.clone(), meaning);
        let team = board.team(project);
        let node = board.node().to_string();
        drop(boards);
        let parts = agora_protocol::flow::record_parts(&flow.statement);
        for (run, (statement, _)) in ended.iter().zip(parts.iter().cycle()) {
            let now_ms = super::now_ms();
            let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            for n in agora_mesh::flow_drive::not_confirmed_notices(
                &team,
                statement,
                agora_mesh::flow_drive::Reach::Machine(&node),
                &run.task,
            ) {
                mesh.flow_notice(&n.to, &n.flow, &n.text, now_ms);
            }
        }
        Ok(EnabledFlow {
            left: left.map_err(|e| board_error(project, e)),
            ended,
        })
    }

    /// ADR-0169 decision 7: the owner's Stop of a flow in force (`sha256` names it). `flow.not_enabled` when it is not a flow in force
    /// for the project or it is not enabled. One task's run is stopped by the runner (S3b-3). ADR-0169 Amendment D (t-11088 b4a, as the
    /// hub's): with no hash (an older window's), every flow in force is stopped, one paused at its budget included. Returns the flows
    /// stopped, in the order enabled, as the window reads each.
    pub(crate) fn stop_flow(
        &self,
        project: &str,
        sha256: &[u8],
    ) -> Result<Vec<v1::FlowInfo>, Error> {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(board) = boards.as_mut().filter(|b| b.has_project(project)) else {
            return Err(Error::new(ErrorCode::FlowNotEnabled));
        };
        let unwritten = |e: TeamWrite<()>| match e {
            TeamWrite::Full => {
                Error::board_full_cause(project, agora_protocol::board_limit::TEAM_STORAGE)
            }
            TeamWrite::NotSaved => super::board_not_saved(project),
            _ => Error::new(ErrorCode::BoardUnavailable).with("project_id", project),
        };
        let stopped: Vec<KeptFlow> = if sha256.is_empty() {
            board
                .stop_every_flow(&self.mesh, project)
                .map_err(unwritten)?
        } else {
            let named = <[u8; 32]>::try_from(sha256).ok();
            let stopped = board
                .set_flow_state(&self.mesh, project, sha256, FlowState::Stopped)
                .map_err(unwritten)?;
            named
                .filter(|_| stopped)
                .and_then(|sha| board.flow_by(project, &sha))
                .map(|(kept, _)| kept)
                .into_iter()
                .collect()
        };
        drop(boards);
        if stopped.is_empty() {
            return Err(Error::new(ErrorCode::FlowNotEnabled));
        }
        Ok(stopped
            .iter()
            .map(|kept| flow_info(project, kept, FlowState::Stopped))
            .collect())
    }

    /// t-6653 (ADR-0169 decision 7): the owner's Stop of the run of `task` under the flow `sha256` in force on this node's board for
    /// `project`; the flow goes on. `flow.not_enabled` when it holds no such run.
    pub(crate) fn stop_flow_run(
        &self,
        project: &str,
        sha256: &[u8],
        task: &str,
    ) -> Result<agora_mesh::flow_drive::StoppedRun, Error> {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(board) = boards.as_mut().filter(|b| b.has_project(project)) else {
            return Err(Error::new(ErrorCode::FlowNotEnabled));
        };
        board.stop_flow_run(&self.mesh, project, sha256, task)
    }

    /// The flow kept for `project` as the window reads it, if one is (ADR-0169 Amendment D: the one enabled last).
    #[allow(dead_code)] // The runner (S3b-3) and the snapshot read it.
    pub(crate) fn flow_info(&self, project: &str) -> Option<v1::FlowInfo> {
        let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let (kept, runtime) = boards.as_ref()?.flow(project)?;
        Some(flow_info(project, &kept, runtime.state))
    }

    /// ADR-0169 Amendment D (t-11088 b4a): `flow` added beside the flows in force on this node's board, for tests of several flows.
    #[cfg(test)]
    pub(crate) fn add_flow_for_test(&self, project: &str, expected: u64, flow: KeptFlow) -> bool {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        boards
            .as_mut()
            .is_some_and(|b| b.add_flow_for_test(&self.mesh, project, expected, flow))
    }

    /// ADR-0169 Amendment D (t-11088 b4a): the flow of hash `sha256` in force for `project` as the window reads it, if it is one.
    pub(crate) fn flow_info_by(&self, project: &str, sha256: &[u8]) -> Option<v1::FlowInfo> {
        let sha256 = <[u8; 32]>::try_from(sha256).ok()?;
        let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let (kept, runtime) = boards.as_ref()?.flow_by(project, &sha256)?;
        Some(flow_info(project, &kept, runtime.state))
    }

    /// t-15678: the kept record of the flow `sha256` on this node's own board while it gives `task` to `agent`: enabled, its run not
    /// paused, that card (the task or its review task) in hand and given to that agent. `None` otherwise.
    pub(crate) fn flow_gives_now(
        &self,
        project: &str,
        sha256: &[u8; 32],
        task: &str,
        agent: &str,
    ) -> Option<Vec<u8>> {
        let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let board = boards.as_ref()?;
        let (kept, _) = board.flow_by(project, sha256)?;
        let rt = board.runs_by(project, sha256)?.lane_of(task)?;
        (rt.state == FlowState::Enabled
            && rt.run.as_ref().is_some_and(|r| r.paused.is_none())
            && rt.given_agent.as_deref() == Some(agent))
        .then_some(kept.statement)
    }

    /// t-15866: the statement this node keeps now for the flow `sha256` of `project`, ordinary or pinned, on the hub's shared board when
    /// `shared` and on this node's own otherwise: its end and what it includes are what counts for a give made under an earlier one of
    /// the same flow. `None`: that flow is not kept.
    pub(crate) fn flow_statement_kept(
        &self,
        shared: bool,
        project: &str,
        sha256: &[u8; 32],
    ) -> Option<v1::FlowStatement> {
        if shared {
            return self.hub_statements()?.give_statement(project, sha256);
        }
        let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let (kept, _) = boards.as_ref()?.flow_by(project, sha256)?;
        Some(agora_protocol::flow::record_parts(&kept.statement)?.0)
    }

    /// ADR-0169 Amendment K (t-15843): whether `agent` is the holder a check of `task_id` of `project` under the flow `flow` (its hash)
    /// runs for. A shared project asks this node's own records ([`super::hub_team::HubTeams::holds`]): the give, or the agent's own report
    /// under that very flow; a project this node's board writes asks the board, as [`Self::flow_task_holder`] does.
    pub(crate) fn flow_holder_is(
        &self,
        project: &str,
        task_id: &str,
        agent: &str,
        flow: &[u8],
    ) -> bool {
        if self.hub_writes_team(project) {
            return self
                .hub_statements()
                .is_some_and(|teams| teams.holds(project, task_id, agent, flow));
        }
        self.flow_task_holder(project, task_id)
            .is_some_and(|held| held.as_str() == agent)
    }

    /// ADR-0169 (t-6003): the agent of this node's board that holds `task_id` of `project`, or reported it with no decision yet (S3b-3c:
    /// a check after a `wait` for the report runs in that agent's checkout), for a node's own checks (t-6004 S4b's `holder`). On a board
    /// without Review the report finishes the task: then it is the agent that reported it, while the check of the run that gave it the
    /// task is out (t-15960). `None` for a project this node's board does not write. A shared project's holder is the agent this node
    /// recorded giving the task to under the flow it keeps (ADR-0169 Amendment A decision 4, t-6269 S3d-4a), never the hub's board.
    pub(crate) fn flow_task_holder(
        &self,
        project: &str,
        task_id: &str,
    ) -> Option<agora_core::AgentId> {
        if self.hub_writes_team(project) {
            return self
                .hub_statements()?
                .flow_given_to(project, task_id)
                .map(agora_core::AgentId::new);
        }
        self.flow_board_review(project)?;
        {
            let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(holder) = mesh.flow_check_holder(project, task_id) {
                return Some(holder.clone());
            }
        }
        let given: Vec<String> = {
            use agora_mesh::flow_drive::ChecksWork;
            let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let board = boards.as_ref().filter(|b| b.without_review(project))?;
            let flows = board.flows_of(project);
            let given = flows
                .iter()
                .filter_map(|(_, rt)| match rt.checks_work_of(task_id)? {
                    ChecksWork::Task {
                        agent,
                        claim_revision,
                    } => board
                        .flow_report_is_current(project, task_id, claim_revision?)
                        .then(|| agent.to_string()),
                    ChecksWork::Review { agent } => Some(agent.to_string()),
                });
            given.collect()
        };
        let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        mesh.task_finisher(project, task_id)
            .filter(|by| given.iter().any(|g| g == by.as_str()))
            .cloned()
    }

    /// The flow in force on this node's board for a project, as the team version it was enabled at and the owner's statement this
    /// node kept, for a node's own checks to vouch for and read its steps from ([`crate::flow_checks::InForce`], t-6004 S4b). `None`
    /// when no flow is kept, or the one kept is stopped, paused at its budget or expired. A shared project's is the owner's statement
    /// this node keeps from the hub's relay (ADR-0169 Amendment A decisions 1 and 4, t-6269 S3d-4a); the check vouches for it again
    /// and refuses it once expired.
    /// ADR-0169 Amendment D (t-11088 b4c): the flow of the hash asked for, among several in force; with none of that hash, the one
    /// enabled last, which the check then finds stale (`flow.stale_version`, as for another flow before several were kept).
    pub(crate) fn flows_in_force(self: &Arc<Self>) -> crate::flow_checks::InForce {
        let me = Arc::downgrade(self);
        Box::new(move |project: &str, sha256: &[u8]| {
            let me = me.upgrade()?;
            if me.hub_writes_team(project) {
                let teams = me.hub_statements()?;
                // ADR-0185 step 09b: a pinned flow of a hub-written project is in force too (its check vouches in the specialist domain).
                let by_hash = teams
                    .shared_flow_by(project, sha256)
                    .map(|kept| kept.statement)
                    .or_else(|| {
                        teams
                            .shared_specialist_flow_by(project, sha256)
                            .map(|kept| kept.statement)
                    });
                let statement = match by_hash {
                    Some(statement) => statement,
                    None => match teams.shared_flow(project) {
                        Some(kept) => kept.statement,
                        None => teams.shared_specialist_flow(project)?.statement,
                    },
                };
                return Some((statement.team_version, statement));
            }
            if me.is_shared(project) {
                return None;
            }
            let boards = me.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let board = boards.as_ref()?;
            let (kept, runtime) = <[u8; 32]>::try_from(sha256)
                .ok()
                .and_then(|sha| board.flow_by(project, &sha))
                .or_else(|| board.flow(project))?;
            if runtime.state != FlowState::Enabled {
                return None;
            }
            // A pinned flow (ADR-0185 step 09c) is in force too: its checks are sent only while its pins hold (the driver), vouched in
            // the specialist domain (`vouch_flow`).
            let (statement, _) = agora_protocol::flow::record_parts(&kept.statement)?;
            Some((kept.version, statement))
        })
    }
}

/// The answer to `FlowEnable` and `FlowStop`.
pub(crate) fn flow_info(project: &str, kept: &KeptFlow, state: FlowState) -> v1::FlowInfo {
    // ADR-0185: a pinned flow's record starts with a zero byte; its name is the statement inside the enable. Others are read as before.
    let name = if kept.statement.first() == Some(&0) {
        match agora_protocol::flow::decode_record(&kept.statement) {
            Some(agora_protocol::flow::StoredFlow::Specialist(e)) => {
                e.statement.map(|s| s.name).unwrap_or_default()
            }
            _ => String::new(),
        }
    } else {
        <v1::FlowStatement as prost::Message>::decode(kept.statement.as_slice())
            .map(|s| s.name)
            .unwrap_or_default()
    };
    v1::FlowInfo {
        project_id: project.to_string(),
        name,
        flow_sha256: kept.sha256.to_vec(),
        team_version: kept.version,
        state: state as i32,
        expires_at_ms: kept.expires_at_ms,
    }
}
