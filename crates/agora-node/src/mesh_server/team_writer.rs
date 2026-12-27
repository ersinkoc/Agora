//! ADR-0155 (t-2125 slice 2): the owner's team commands on this node's board, for a project only this node writes.
//!
//! The control layer checks who is named (this node, the ledger's first run, the supervisor's live run) and hands a
//! [`TeamRequest`] here with its run already proven. The change is checked (a dry run) before anything is written: a change refused by
//! that check leaves the store as it was and the project off the board. Only then is the project put on the board (without Review) if it
//! is not there yet, and the change written durably before it is answered. A change that passes the check but is refused at the write (a
//! concurrent owner command moved the version, or the board turned Joining) leaves the project on the board without a team, which is
//! harmless. Lock order: `local_boards`, then the mesh (as in adoption); a run proven at control time can end before the write and stay
//! bound until the run-end sweep clears it.

use agora_core::team::{AgentIdentity, Role, TeamError, TeamState};
use agora_core::{NodeId, RunId};
use agora_mesh::broker::team::{self as writer, ProvenRun, TeamRefusal};
use agora_protocol::{v1, Error, ErrorCode};

use super::local_board::teams::{id_ok, TeamWrite};
use super::*;

/// What the owner asks of a team.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TeamCommand {
    /// `TeamRoleSet`: give the agent `role` (bound to `run` when given), or clear its role with `None`.
    SetRole {
        role: Option<Role>,
        run: Option<ProvenRun>,
    },
    /// `TeamUnbind`: unbind the role's run, only while it is still `bound`.
    Unbind { bound: RunId },
    /// ADR-0155 slice 2: `TeamGrantSet` with a grant the control layer checked (the owner's signature, the leader's live bound run).
    GrantSet {
        grant: agora_core::team::LeaderGrant,
    },
    /// ADR-0155 slice 2: `TeamGrantSet` with `end`.
    GrantEnd,
}

/// One team command, checked by the control layer: `identity` names this node, and a run in it is proven for that identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TeamRequest {
    pub project: String,
    pub expected: u64,
    pub identity: AgentIdentity,
    pub command: TeamCommand,
}

impl MeshServer {
    /// Whether this node writes teams (`team.v1`): off until slice 2 turns it on.
    pub(crate) fn team_writer(&self) -> bool {
        self.team_writer.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub(crate) fn set_team_writer(&self, on: bool) {
        self.team_writer.store(on, Ordering::Release);
    }

    /// ADR-0155 slice 2: the team of a project this node's board writes, as written (empty at version 0 when it writes none).
    pub(crate) fn local_team(&self, project: &str) -> TeamState {
        self.local_boards
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|b| b.has_project(project))
            .map(|b| b.team(project))
            .unwrap_or_default()
    }

    /// t-6016: whether this node's board has `project` (its tasks or its team), as given or folded (ADR-0115).
    pub(crate) fn board_writes_project(&self, project: &str) -> bool {
        let folded = agora_core::fold_project_id(project);
        self.local_boards
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|b| b.has_project(project) || b.has_project(&folded))
    }

    /// ADR-0167 Amendment A: `project`'s leader bound to a run, `(node, agent)` (ADR-0155): by the team this node's board writes, else
    /// by the hub's newest statement this node kept. No team known, or a leader not bound: none.
    pub(crate) fn bound_leader_of(&self, project: &str) -> Option<(String, String)> {
        let local = self.local_team(project);
        if local.version() > 0 {
            return local
                .leader()
                .filter(|(_, m)| m.binding.is_some())
                .map(|(id, _)| (id.node.as_str().to_string(), id.agent.as_str().to_string()));
        }
        self.hub_statements()
            .and_then(|t| t.bound_leader(project))
            .map(|(n, a, _)| (n, a))
    }

    /// ADR-0170 (t-5861): whether `agent` of this node (`node`), running as `run`, is `project`'s leader bound to that run (ADR-0155): by the
    /// team this node's board writes, else by the hub's newest statement this node kept. No team known: no leader.
    pub(crate) fn is_bound_leader(
        &self,
        project: &str,
        node: &str,
        agent: &agora_core::AgentId,
        run: [u8; 16],
    ) -> bool {
        let local = self.local_team(project);
        if local.version() > 0 {
            return local.leader().is_some_and(|(id, m)| {
                id.node.as_str() == node
                    && id.agent == *agent
                    && m.binding.as_ref().map(|r| *r.as_bytes()) == Some(run)
            });
        }
        self.hub_statements()
            .and_then(|t| t.bound_leader(project))
            .is_some_and(|(n, a, r)| n == node && a == agent.as_str() && r == run)
    }

    /// ADR-0155 slice 2 (t-2128 S3, agora-ac's F1): whether this node's board writes the project's team now and may take a leader's action
    /// on it: on the board, writable (not frozen or promoted by a hand-over), and not shared. Otherwise a leader action answers
    /// `team.joining` (ADR-0155 point 8).
    pub(crate) fn team_board_writable(&self, project: &str) -> bool {
        !self.is_shared(project)
            && self
                .local_boards
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .is_some_and(|b| {
                    b.has_project(project)
                        && b.board_state(project) == v1::LocalTaskBoardState::Writable
                        && !b.handing_over(project)
                })
    }

    /// ADR-0155 slice 2 (t-2128 S4): tells who carries out leader gives that the grant of `project` made at `version` ended.
    fn leader_grant_ended(&self, project: &str, version: u64) {
        let gives = self
            .leader_gives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(gives) = gives {
            gives.grant_ended(project, version);
        }
    }

    /// ADR-0155 slice 2: the supervision round at `now_ms`: leader gives whose grant expired and that are not typed yet are dropped.
    pub(crate) fn expire_leader_gives(&self, now_ms: u64) {
        let gives = self
            .leader_gives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(gives) = gives {
            gives.expire(now_ms);
        }
    }

    /// t-15678: the supervision round, before a prompt may be typed: the flows' gives that no longer stand and are not typed yet are
    /// dropped. Costs a look at the policy only while a flow's give waits. The agents whose give must not be typed in this round.
    pub(crate) fn drop_lapsed_flow_gives(&self) -> Vec<agora_core::AgentId> {
        let gives = self
            .leader_gives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        gives.map(|gives| gives.lapsed_flows()).unwrap_or_default()
    }

    /// t-15678: `agent` could take the flow's give that this round kept back.
    pub(crate) fn flow_give_ready(&self, agent: &agora_core::AgentId) {
        let gives = self
            .leader_gives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(gives) = gives {
            gives.flow_give_ready(agent);
        }
    }

    /// The hub said the project is shared.
    #[cfg(test)]
    pub(crate) fn mark_shared_for_test(&self, project: &str) {
        self.shares.set(project, true);
    }

    /// ADR-0185. Use the existing project's writer, version, durable commit
    /// and TeamChanged invalidation. Assignment was proven by control.
    pub(crate) fn specialist_request(
        &self,
        c: &v1::SpecialistRequest,
        is_current: impl Fn(&AgentIdentity) -> bool,
    ) -> Result<v1::SpecialistCatalogue, Error> {
        use agora_mesh::specialists::{catalogue, change};
        let project = c.project_id.as_str();
        let unavailable = || Error::new(ErrorCode::BoardUnavailable).with("project_id", project);
        if !self.team_writer() || self.is_shared(project) {
            return Err(unavailable());
        }
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let board = boards
            .as_mut()
            .filter(|b| b.has_project(project))
            .ok_or_else(unavailable)?;
        let action = c.action.clone().ok_or_else(|| invalid("change"))?;
        let mut changed = Vec::new();
        if !matches!(action, v1::specialist_request::Action::Read(true)) {
            let change = change(action).map_err(|_| invalid("change"))?;
            changed = board
                .change_team(&self.mesh, project, |team| {
                    team.apply_specialist(c.expected_team_version, change)
                })
                .map_err(|e| match e {
                    TeamWrite::Refused(TeamError::StaleVersion { .. }) => invalid("team_version"),
                    TeamWrite::Refused(_) => invalid("change"),
                    TeamWrite::Joining => {
                        Error::new(ErrorCode::TeamJoining).with("project_id", project)
                    }
                    TeamWrite::Full => {
                        Error::board_full_cause(project, agora_protocol::board_limit::TEAM_STORAGE)
                    }
                    TeamWrite::NotSaved => super::board_not_saved(project),
                    TeamWrite::Unavailable => unavailable(),
                })?
                .changed;
        }
        let answer = catalogue(project, &board.team(project));
        let node = board.node().to_string();
        drop(boards);
        // Notify after the durable write and outside both locks, as for base roles.
        for id in changed {
            if id.node.as_str() == node && is_current(&id) {
                let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
                mesh.team_notice(&id.agent, now_ms());
            }
        }
        Ok(answer)
    }

    /// Makes `request` to the team of a project this node alone writes, and answers with the team as written. Each agent whose role or
    /// binding changed and that `is_current` says still runs here under that identity is told with the fixed team notice.
    pub(crate) fn change_team(
        &self,
        request: &TeamRequest,
        is_current: impl Fn(&AgentIdentity) -> bool,
    ) -> Result<v1::ProjectTeam, Error> {
        let project = request.project.as_str();
        if !self.team_writer() {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::TEAM_V1));
        }
        // A team is stored as this node writes it, so an id the store would refuse to read back is refused here.
        if !id_ok(request.identity.node.as_str()) || !id_ok(request.identity.agent.as_str()) {
            return Err(invalid("agent"));
        }
        if self.is_shared(project) {
            // The hub writes a shared project's team.
            return Err(invalid("project_id"));
        }
        // Judged against the team as it is now (an empty one at version 0 before the first change), before anything is written.
        let on_board = {
            let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let on_board = boards.as_ref().is_some_and(|b| b.has_project(project));
            let mut team = boards
                .as_ref()
                .filter(|_| on_board)
                .map(|b| b.team(project))
                .unwrap_or_default();
            apply(&mut team, request).map_err(|e| refusal(&request.command, e))?;
            on_board
        };
        if !on_board {
            match self.adopt_local_board_without_review(project) {
                Ok(()) => {}
                // Another change put it on the board meanwhile: the write below judges this one against that team.
                Err(e)
                    if e.kind() == io::ErrorKind::AlreadyExists
                        && self.board_has_project(project) => {}
                // Shared meanwhile, as the adoption asked under the mesh lock.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && self.is_shared(project) => {
                    return Err(invalid("project_id"))
                }
                Err(e) if e.kind() == io::ErrorKind::StorageFull => {
                    return Err(Error::board_full_cause(
                        project,
                        agora_protocol::board_limit::TEAM_STORAGE,
                    ))
                }
                Err(e) => {
                    // The answer has no word of why.
                    crate::log_line!("local board: project {project} could not be put on it: {e}");
                    return Err(Error::new(ErrorCode::BoardUnavailable).with("project_id", project));
                }
            }
        }
        let (applied, team, node) = {
            let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let Some(board) = boards.as_mut() else {
                return Err(Error::new(ErrorCode::BoardUnavailable).with("project_id", project));
            };
            let applied = board
                .change_team(&self.mesh, project, |team| apply(team, request))
                .map_err(|e| match e {
                    TeamWrite::Refused(e) => refusal(&request.command, e),
                    TeamWrite::Joining => {
                        Error::new(ErrorCode::TeamJoining).with("project_id", project)
                    }
                    TeamWrite::Full => {
                        Error::board_full_cause(project, agora_protocol::board_limit::TEAM_STORAGE)
                    }
                    TeamWrite::NotSaved => super::board_not_saved(project),
                    TeamWrite::Unavailable => {
                        Error::new(ErrorCode::BoardUnavailable).with("project_id", project)
                    }
                })?;
            (applied, board.team(project), board.node().to_string())
        };
        // ADR-0155 slice 2 (t-2128 S4): a change that ended the leader's grant drops that grant's gives not typed yet.
        if let Some(version) = applied.grant_ended {
            self.leader_grant_ended(project, version);
        }
        // Asked before the broker lock is taken: `is_current` reads the ledger.
        let told: Vec<_> = applied
            .changed
            .iter()
            .filter(|i| i.node.as_str() == node && is_current(i))
            .map(|i| i.agent.clone())
            .collect();
        let now = now_ms();
        let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        for agent in &told {
            mesh.team_notice(agent, now);
        }
        drop(mesh);
        Ok(project_team(project, &node, &team))
    }

    /// ADR-0155 (t-2125 slice 2a-3): clears each binding on this node's board whose run is no longer the agent's live run (`live`:
    /// the supervisor's), at the next team version, and tells the agents whose binding went that `is_current` says still run here
    /// under that identity. The bindings are read before the runs, so a run bound after this look is no candidate: a binding is
    /// cleared only while it still names the run found ended (`run_ended`). A change the board cannot take now (joining, frozen) is
    /// tried again at the next sweep.
    pub(crate) fn sweep_ended_runs(
        &self,
        live: impl Fn(&agora_core::AgentId) -> Option<[u8; 16]>,
        is_current: impl Fn(&AgentIdentity) -> bool,
    ) {
        if !self.team_writer() {
            return;
        }
        let bound = match self
            .local_boards
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            Some(board) => board.bindings(),
            None => return,
        };
        let ended: Vec<_> = bound
            .into_iter()
            .filter(|(_, identity, run)| live(&identity.agent) != Some(*run.as_bytes()))
            .collect();
        if ended.is_empty() {
            return;
        }
        let (changed, node, ended_grants) = {
            let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let Some(board) = boards.as_mut() else {
                return;
            };
            let mut changed = Vec::new();
            let mut ended_grants = Vec::new();
            for (project, identity, run) in &ended {
                // Refused when it was bound to another run meanwhile or lost its role: nothing to clear.
                if let Ok(applied) = board.change_team(&self.mesh, project, |team| {
                    writer::run_ended(team, identity, run).ok_or(())
                }) {
                    changed.extend(applied.changed);
                    if let Some(version) = applied.grant_ended {
                        ended_grants.push((project.clone(), version));
                    }
                }
            }
            (changed, board.node().to_string(), ended_grants)
        };
        // ADR-0155 slice 2: the leader's run ended, so did its grant: its gives not typed yet are dropped (outside the board's lock).
        for (project, version) in &ended_grants {
            self.leader_grant_ended(project, *version);
        }
        // Asked before the broker lock is taken: `is_current` reads the ledger.
        let told: Vec<_> = changed
            .iter()
            .filter(|i| i.node.as_str() == node && is_current(i))
            .map(|i| i.agent.clone())
            .collect();
        if told.is_empty() {
            return;
        }
        let now = now_ms();
        let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        for agent in &told {
            mesh.team_notice(agent, now);
        }
    }

    pub(super) fn is_shared(&self, project: &str) -> bool {
        self.shares.is_promoted(project) || self.shares.get(project).is_some_and(|(s, _)| s)
    }

    fn board_has_project(&self, project: &str) -> bool {
        self.local_boards
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|b| b.has_project(project))
    }
}

fn apply(
    team: &mut TeamState,
    request: &TeamRequest,
) -> Result<agora_core::team::TeamApplied, TeamRefusal> {
    match &request.command {
        TeamCommand::SetRole { role, run } => writer::set_role(
            team,
            request.expected,
            &request.identity,
            *role,
            run.as_ref(),
        ),
        TeamCommand::Unbind { bound } => {
            writer::unbind(team, request.expected, &request.identity, bound)
        }
        TeamCommand::GrantSet { grant } => team
            .apply(
                request.expected,
                &agora_core::team::TeamChange::GrantSet {
                    grant: grant.clone(),
                },
            )
            .map_err(TeamRefusal::Team),
        TeamCommand::GrantEnd => team
            .apply(request.expected, &agora_core::team::TeamChange::GrantEnd)
            .map_err(TeamRefusal::Team),
    }
}

/// ADR-0169 (t-6003): what a signed `FlowStatement` says, for the team: its flow's hash (checked against the flow's bytes), the version it
/// makes and its expiry (`None` for one whose hash does not match or that makes no version). The statement is kept as received.
pub(crate) fn flow_of(s: &v1::FlowStatement) -> Option<agora_core::team::KeptFlow> {
    let sha256: [u8; 32] = s.flow_sha256.as_slice().try_into().ok()?;
    if s.team_version == 0
        || ring::digest::digest(&ring::digest::SHA256, &s.flow).as_ref() != sha256.as_slice()
    {
        return None;
    }
    Some(agora_core::team::KeptFlow {
        sha256,
        version: s.team_version,
        expires_at_ms: s.expires_at_ms,
        statement: prost::Message::encode_to_vec(s),
    })
}

/// ADR-0185: what a stored pinned-flow record says, for the team: the digest, version and expiry of the statement inside the complete
/// verified enable, the record itself kept as it is. `None` for anything that is not exactly such a record (it starts with a zero byte,
/// which no ordinary statement does); an ordinary statement is read by [`flow_of`] as before.
pub(crate) fn flow_of_record(record: &[u8]) -> Option<agora_core::team::KeptFlow> {
    let agora_protocol::flow::StoredFlow::Specialist(enable) =
        agora_protocol::flow::decode_record(record)?
    else {
        return None;
    };
    let mut kept = flow_of(enable.statement.as_ref()?)?;
    kept.statement = record.to_vec();
    Some(kept)
}

/// ADR-0155 slice 2: what a signed `TeamGrant` says, for the team (`None` for a grant this node does not take: an unknown action, a run
/// or first run not of 16 bytes, no leader). The statement is kept as received.
pub(crate) fn grant_of(g: &v1::TeamGrant) -> Option<agora_core::team::LeaderGrant> {
    let leader = identity_of(g.leader.as_ref()?)?;
    let actions = g
        .actions
        .iter()
        .map(|a| agora_core::team::GrantAction::parse(a))
        .collect::<Option<std::collections::BTreeSet<_>>>()?;
    Some(agora_core::team::LeaderGrant {
        leader,
        bound_run: run_of(&g.bound_run_id)?,
        version: g.team_version,
        actions,
        include_skip_permissions: g.include_skip_permissions,
        expires_at_ms: g.expires_at_ms,
        statement: prost::Message::encode_to_vec(g),
    })
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

/// The refusal as the window words it (ADR-0155; the table agent-182's Team view maps): which field of the command was wrong.
fn refusal(command: &TeamCommand, refusal: TeamRefusal) -> Error {
    let unbind = matches!(command, TeamCommand::Unbind { .. });
    let error = match refusal {
        TeamRefusal::RunUnproven => return invalid("expected_run_id"),
        TeamRefusal::Team(e) => e,
    };
    match error {
        TeamError::StaleVersion { .. } | TeamError::VersionExhausted => invalid("team_version"),
        TeamError::LeaderNeedsRun | TeamError::RunBoundElsewhere => invalid("expected_run_id"),
        TeamError::NoRole | TeamError::NotBound if unbind => invalid("expected_bound_run_id"),
        // A role cleared that the agent does not have, or a binding kept that it does not have: nothing to change.
        TeamError::NoRole | TeamError::NotBound => invalid("change"),
        TeamError::InvalidChange | TeamError::Unchanged => invalid("change"),
        // Never from a statement: only a restored team can be inconsistent, and the store checks that when it reads it.
        TeamError::Inconsistent => invalid("change"),
        // ADR-0155 slice 2: a grant that does not name the leader, its bound run or its own version; an end with no grant in force.
        TeamError::GrantMismatch => invalid("grant"),
        TeamError::NoGrant => invalid("change"),
        // ADR-0169 (t-6003): a flow statement that does not name the version it makes.
        TeamError::FlowMismatch => invalid("flow"),
        // ADR-0169 Amendment D (t-11088): a 9th flow beside 8 in force; a replacement of a flow not in force, or a flow already in force.
        TeamError::FlowTooMany => {
            Error::new(ErrorCode::FlowTooMany).with("limit", agora_core::team::MAX_FLOWS as i64)
        }
        TeamError::FlowNotInForce => Error::new(ErrorCode::FlowStaleVersion),
    }
}

/// The team as the protocol carries it (`CommandOk.team`, `Snapshot.team`).
pub(crate) fn project_team(project: &str, node: &str, team: &TeamState) -> v1::ProjectTeam {
    v1::ProjectTeam {
        // ADR-0155 slice 2 supplement (t-2128): filled by the grant's build steps (S7, S8).
        grant: None,
        // ADR-0174: the hub's alone (machines refusing its shared team); a node-local board has none.
        refused_by: Vec::new(),
        project_id: project.to_string(),
        local_board_node_id: node.to_string(),
        team_version: team.version(),
        members: team
            .members()
            .map(|(identity, member)| wire_member(identity, member))
            .collect(),
    }
}

/// One member as the protocol carries it.
pub(crate) fn wire_member(
    identity: &AgentIdentity,
    member: &agora_core::team::TeamMember,
) -> v1::TeamMember {
    v1::TeamMember {
        agent: Some(wire_identity(identity)),
        role: wire_role(member.role) as i32,
        bound_run_id: member
            .binding
            .map(|run| run.as_bytes().to_vec())
            .unwrap_or_default(),
    }
}

pub(crate) fn wire_identity(identity: &AgentIdentity) -> v1::TeamAgentIdentity {
    v1::TeamAgentIdentity {
        node_id: identity.node.as_str().to_string(),
        agent_id: identity.agent.as_str().to_string(),
        first_run_id: identity.first_run.as_bytes().to_vec(),
    }
}

pub(crate) fn wire_role(role: Role) -> v1::TeamRole {
    match role {
        Role::Leader => v1::TeamRole::Leader,
        Role::Developer => v1::TeamRole::Developer,
        Role::Reviewer => v1::TeamRole::Reviewer,
        Role::Communications => v1::TeamRole::Communications,
        Role::BoardKeeper => v1::TeamRole::BoardKeeper,
    }
}

/// A role the command names: `None` for `UNSPECIFIED` or a number no release knows.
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

/// A 16-byte run id from the wire.
pub(crate) fn run_of(bytes: &[u8]) -> Option<RunId> {
    <[u8; 16]>::try_from(bytes).ok().map(RunId::new)
}

/// The identity a command names, with its node and first run well-formed.
pub(crate) fn identity_of(wire: &v1::TeamAgentIdentity) -> Option<AgentIdentity> {
    Some(AgentIdentity {
        node: NodeId::new(wire.node_id.as_str()),
        agent: agora_core::AgentId::new(wire.agent_id.as_str()),
        first_run: run_of(&wire.first_run_id)?,
    })
}
