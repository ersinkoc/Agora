//! ADR-0169 Amendment A (t-6269 S3d-1a): the owner's flow on a shared project, which the hub keeps as the writer of its board.
//!
//! The unscoped owner enables a flow with a statement signed by one of their devices registered on this hub, and stops it. The hub
//! takes the statement as a node's board takes one for its own project (`control/flow.rs`): the statement's shape, the flow read and
//! runnable on a board with To do and Blocked, every slot bound, each named agent a member of the team, the next team version, and the
//! signature. The flow is set on the team at that version and stored with the board (`board/teams.rs`), and `FlowChanged` is recorded
//! as the hub's own event, so the window's `Snapshot.flows` shows it. Nothing runs it yet (S3d-2), and no machine is told of it yet
//! (S3d-1b): no `flow.v1` is offered for a shared project before then.

use agora_core::team::{AgentIdentity, KeptFlow, TeamChange, TeamError};
use agora_core::{AgentId, NodeId, RunId};
use agora_protocol::v1::{self, command_request::Command as C, CommandRequest, FlowState};
use agora_protocol::{Error, ErrorCode};

use super::*;

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

fn flow_invalid() -> Error {
    invalid("flow")
}

fn signature_invalid() -> Error {
    Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "flow")
}

fn not_enabled() -> Error {
    Error::new(ErrorCode::FlowNotEnabled)
}

/// What a flow's `FlowInfo` says of the flow `kept` for `project` in `state` (the node's `flow_info`).
pub(crate) fn flow_info(project: &str, kept: &KeptFlow, state: FlowState) -> v1::FlowInfo {
    let name = <v1::FlowStatement as prost::Message>::decode(kept.statement.as_slice())
        .map(|s| s.name)
        .unwrap_or_default();
    v1::FlowInfo {
        project_id: project.to_string(),
        name,
        flow_sha256: kept.sha256.to_vec(),
        team_version: kept.version,
        state: state as i32,
        expires_at_ms: kept.expires_at_ms,
    }
}

/// The hub's record of a flow's change on its shared board (the node's `flow_changed`): the statement and the signing device go with
/// `ENABLED` only, and the person who asked with every change the owner made (`actor`; empty for the hub's own).
fn flow_changed(project: &str, kept: &KeptFlow, state: FlowState, actor: &str) -> v1::FlowChanged {
    let statement = <v1::FlowStatement as prost::Message>::decode(kept.statement.as_slice())
        .unwrap_or_default();
    let enabled = state == FlowState::Enabled;
    v1::FlowChanged {
        project_id: project.to_string(),
        name: statement.name.clone(),
        flow_sha256: kept.sha256.to_vec(),
        state: state as i32,
        team_version: kept.version,
        actor_person_id: actor.to_string(),
        actor_device_id: if enabled {
            statement.signer_device_id.clone()
        } else {
            String::new()
        },
        statement: enabled.then_some(statement),
    }
}

/// The owner's statement as the hub takes it before it looks at the team: the exact next version, the flow read (its name the
/// statement's), and every slot bound; then its shape, its hash and the signature of a device `user` registered on this hub and did not
/// revoke (a device the hub does not know as `user`'s is refused as a bad signature, so the answer names no device). The answers are the
/// node's for its own board.
fn statement_checked(
    store: &crate::store::SqliteStore,
    user: &str,
    expected: u64,
    s: &v1::FlowStatement,
    now_ms: u64,
) -> Result<(KeptFlow, agora_core::flow::Flow), Error> {
    use agora_protocol::flow::{message_of, shape, FlowShape};
    if expected.checked_add(1) != Some(s.team_version) {
        return Err(invalid("statement"));
    }
    let flow = agora_core::flow::parse(&s.flow).map_err(|_| flow_invalid())?;
    if flow.name != s.name {
        return Err(flow_invalid());
    }
    // Every slot bound, and only the flow's: the shape checks the bindings are sorted and without repeats.
    let mut slots = flow.slots.clone();
    slots.sort();
    if s.bindings.iter().map(|b| &b.slot).ne(slots.iter()) {
        return Err(flow_invalid());
    }
    match shape(s, now_ms) {
        Ok(()) => {}
        Err(FlowShape::Invalid) => return Err(flow_invalid()),
        Err(FlowShape::Expired) => return Err(not_enabled()),
        Err(FlowShape::Signature) => return Err(signature_invalid()),
    }
    let statement = prost::Message::encode_to_vec(s);
    let kept = crate::board::teams::flow_from_statement(&statement).ok_or_else(flow_invalid)?;
    let key = crate::devices::Devices::new(store)
        .trusted_key_of(user, &s.signer_device_id)
        .map_err(|_| signature_invalid())?;
    if !crate::devices::verifies(&key, &message_of(s), &s.signature) {
        return Err(signature_invalid());
    }
    Ok((kept, flow))
}

/// The agent a binding names, as the team keeps its members (`None`: a first run not of 16 bytes).
fn bound_agent(agent: &v1::TeamAgentIdentity) -> Option<AgentIdentity> {
    Some(AgentIdentity {
        node: NodeId::new(agent.node_id.as_str()),
        agent: AgentId::new(agent.agent_id.as_str()),
        first_run: RunId::new(agent.first_run_id.as_slice().try_into().ok()?),
    })
}

impl Hub {
    /// ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): what the hub relays of `project`'s flow to its machines after the team
    /// statement: the owner's own `FlowEnable` (the signed statement, at the version it made) while the flow is enabled or paused with its
    /// budget spent, and the owner's `FlowStop` of it once stopped or expired. `None` when the team keeps no flow.
    pub(super) fn flow_relay(&self, project: &str) -> Option<CommandRequest> {
        let (kept, state) = self.boards.flow(project)?;
        let command = match state {
            FlowState::Enabled | FlowState::BudgetSpent => {
                let statement: v1::FlowStatement =
                    prost::Message::decode(kept.statement.as_slice()).ok()?;
                C::FlowEnable(v1::FlowEnable {
                    expected_team_version: kept.version.saturating_sub(1),
                    statement: Some(statement),
                })
            }
            _ => C::FlowStop(v1::FlowStop {
                project_id: project.to_string(),
                flow_sha256: kept.sha256.to_vec(),
                task_id: String::new(),
            }),
        };
        Some(CommandRequest {
            command: Some(command),
            ..Default::default()
        })
    }

    /// ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): whether `req` is a `FlowEnable` or `FlowStop` for a project the hub's shared
    /// board writes (loaded or stored). A client's that names a machine is refused (`target_node`): only the hub relays a shared
    /// project's flow to its machines, so a node never keeps one the hub did not take.
    pub(crate) fn names_a_shared_flow(&self, req: &CommandRequest) -> bool {
        let spelled = match req.command.as_ref() {
            Some(C::FlowEnable(e)) => e.statement.as_ref().map_or("", |s| s.project_id.as_str()),
            Some(C::FlowStop(s)) => s.project_id.as_str(),
            _ => return false,
        };
        let project = agora_core::fold_project_id(spelled).into_owned();
        !project.is_empty()
            && (self.boards.has(&project)
                || self
                    .store
                    .setting(&format!("board.{project}"))
                    .ok()
                    .flatten()
                    .is_some())
    }

    /// ADR-0169 Amendment A (t-6269 S3d-1a): the unscoped owner's `FlowEnable` or `FlowStop` that names no machine, answered by the hub
    /// for a project its shared board writes. `None` for another command, or a project the hub's board does not write (the caller says
    /// `protocol.capability_missing` `flow.v1`, as before). The caller has checked the person is the unscoped owner (`dispatch::route`).
    pub(crate) fn shared_flow_command(
        &self,
        req: &CommandRequest,
        user: &str,
        now_ms: u64,
    ) -> Option<Result<v1::FlowInfo, Error>> {
        let spelled = match req.command.as_ref()? {
            C::FlowEnable(e) => e.statement.as_ref().map_or("", |s| s.project_id.as_str()),
            C::FlowStop(s) => s.project_id.as_str(),
            _ => return None,
        };
        let project = agora_core::fold_project_id(spelled).into_owned();
        if project.is_empty() {
            return None;
        }
        let mut g = self.lock();
        let stored = self
            .store
            .setting(&format!("board.{project}"))
            .ok()
            .flatten()
            .is_some();
        if !self.boards.has(&project) && !stored {
            return None;
        }
        Some(match req.command.as_ref()? {
            C::FlowEnable(enable) => {
                self.shared_flow_enable(&mut g, &project, enable, user, now_ms)
            }
            C::FlowStop(stop) => self.shared_flow_stop(&mut g, &project, stop, user, now_ms),
            _ => return None,
        })
    }

    fn shared_flow_enable(
        &self,
        g: &mut Inner,
        project: &str,
        enable: &v1::FlowEnable,
        user: &str,
        now_ms: u64,
    ) -> Result<v1::FlowInfo, Error> {
        let s = enable
            .statement
            .as_ref()
            .ok_or_else(|| invalid("statement"))?;
        // The statement names the project as the owner signed it: folded, as every writer keys it.
        if s.project_id != project {
            return Err(invalid("project_id"));
        }
        let (kept, flow) =
            statement_checked(&self.store, user, enable.expected_team_version, s, now_ms)?;
        if self.superseded().is_some() {
            return Err(Error::new(ErrorCode::BoardUnavailable).with("project_id", project));
        }
        let (key, notices) = self.restore_board(g, project, now_ms)?;
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        if self.boards.joining(project, now_ms) {
            return Err(Error::new(ErrorCode::TeamJoining).with("project_id", project));
        }
        // The hub's shared board has To do and Blocked: a flow runs there as `runnable` says, with Review as the project has it.
        let review_on = g.view.review_projects.contains(project);
        if agora_core::flow_run::runnable(&flow, review_on).is_err() {
            return Err(flow_invalid());
        }
        // A slot bound to one agent names a member of the team as the hub keeps it, on any machine.
        let team = self.boards.team(project);
        for binding in &s.bindings {
            if let Some(v1::flow_role_binding::To::Agent(agent)) = &binding.to {
                let identity = bound_agent(agent).ok_or_else(flow_invalid)?;
                if team.member(&identity).is_none() {
                    return Err(flow_invalid());
                }
            }
        }
        let old = self.boards.flow(project).map(|(old, _)| old);
        let state_before = self.boards.flow_state_saved(project);
        let checkpoint = self.boards.checkpoint(project);
        let (before, after, _) = self
            .boards
            .change_team(project, |team| {
                team.apply(
                    enable.expected_team_version,
                    &TeamChange::FlowSet { flow: kept.clone() },
                )
            })
            .map_err(|e| match e {
                TeamError::StaleVersion { .. } | TeamError::VersionExhausted => {
                    invalid("team_version")
                }
                _ => flow_invalid(),
            })?;
        self.boards
            .set_flow_state(project, Some((kept.sha256, FlowState::Enabled)));
        // The team's new version is said as the hub's other team changes are; the flow's change beside it.
        let mut bodies = vec![Body::TeamChanged(crate::board::teams::delta(
            project, &before, &after,
        ))];
        if let Some(old) = old.filter(|o| o.sha256 != kept.sha256) {
            bodies.push(Body::FlowChanged(flow_changed(
                project,
                &old,
                FlowState::Replaced,
                user,
            )));
        }
        bodies.push(Body::FlowChanged(flow_changed(
            project,
            &kept,
            FlowState::Enabled,
            user,
        )));
        if let Err(e) = self.store_board(g, project, &key, bodies, (&[], None), now_ms) {
            self.boards.restore(project, checkpoint);
            self.boards.set_flow_state(project, state_before);
            crate::log_line!("flow: shared board {project} not stored: {e:?}");
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "board.store"));
        }
        self.carry_team_statement(g, project, None);
        Ok(flow_info(project, &kept, FlowState::Enabled))
    }

    /// The owner's Stop (ADR-0169 decision 7): `flow.not_enabled` when `flow_sha256` is not the flow kept for the project or it is not
    /// enabled; one task's run is the runner's to stop (S3d-2), so until then there is none.
    fn shared_flow_stop(
        &self,
        g: &mut Inner,
        project: &str,
        stop: &v1::FlowStop,
        user: &str,
        now_ms: u64,
    ) -> Result<v1::FlowInfo, Error> {
        if stop.flow_sha256.len() != 32 {
            return Err(invalid("flow_sha256"));
        }
        if !stop.task_id.is_empty() {
            return Err(not_enabled());
        }
        if self.superseded().is_some() {
            return Err(Error::new(ErrorCode::BoardUnavailable).with("project_id", project));
        }
        let (key, notices) = self.restore_board(g, project, now_ms)?;
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        let Some((kept, FlowState::Enabled)) = self.boards.flow(project) else {
            return Err(not_enabled());
        };
        if kept.sha256.as_slice() != stop.flow_sha256.as_slice() {
            return Err(not_enabled());
        }
        let state_before = self.boards.flow_state_saved(project);
        self.boards
            .set_flow_state(project, Some((kept.sha256, FlowState::Stopped)));
        let body = Body::FlowChanged(flow_changed(project, &kept, FlowState::Stopped, user));
        if let Err(e) = self.store_board(g, project, &key, vec![body], (&[], None), now_ms) {
            self.boards.set_flow_state(project, state_before);
            crate::log_line!("flow: shared board {project} not stored: {e:?}");
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "board.store"));
        }
        // The machines keep the flow from the owner's statement: they are told it is stopped (S3d-1b), after the team statement.
        self.carry_team_statement(g, project, None);
        Ok(flow_info(project, &kept, FlowState::Stopped))
    }
}
