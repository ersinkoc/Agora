//! ADR-0155 decision 8: the teams of the projects this board writes, kept in the same durable file as their cards.
//!
//! One file is one durable result: a team and the cards it leads are read, written and handed over together, so a restart can never take
//! a team back to an older version than its cards, and a V2 hand-over (slice 3) freezes both at once. A store that holds a team is
//! written at [`super::VERSION_2`], which an older node sets aside instead of reading (the board then waits for a release that reads it).

use std::collections::BTreeMap;
use std::sync::Mutex;

use agora_core::team::{AgentIdentity, Role, TeamMember, TeamState};
use agora_core::{AgentId, NodeId, RunId};
use agora_mesh::broker::{Holders, Mesh, MAX_TASK_HOLDERS};
use agora_protocol::v1::LocalTaskBoardState;
use serde::{Deserialize, Serialize};

use super::{invalid, LocalBoards};

/// Most projects with a team on one board, and most members of one team. The store's byte budget bounds them too.
pub(in crate::mesh_server) const MAX_TEAMS: usize = 1024;
pub(in crate::mesh_server) const MAX_MEMBERS: usize = 256;
/// Longest node or agent id kept in a team or a holder list.
const MAX_ID: usize = 256;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredTeam {
    pub(super) project: String,
    pub(super) version: u64,
    pub(super) members: Vec<StoredMember>,
    /// ADR-0155 slice 2: the leader's grant in force, as the owner's signed `TeamGrant` (lowercase hex of its bytes). Only in a store at
    /// [`super::VERSION_3`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) grant: Option<String>,
    /// ADR-0169 (t-6003): the flow the owner enabled, as the owner's signed `FlowStatement` (lowercase hex of its bytes). Only in a store
    /// at [`super::VERSION_5`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) flow: Option<String>,
    /// ADR-0169 Amendment D (t-11088): the other flows in force beside [`Self::flow`] (which is the one enabled last), each the owner's
    /// signed statement in lowercase hex, in the order they were enabled. Only in a store at [`super::VERSION_8`]; a team with one flow
    /// is written as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) flows: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) specialists: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredMember {
    pub(super) node: String,
    pub(super) agent: String,
    pub(super) first_run: String,
    pub(super) role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) binding: Option<String>,
}

/// ADR-0155 decision 5: the agents that ever held a task, as a row keeps them. `overflow`: more than the board remembers, so every agent
/// counts as one (fail closed).
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredHolders {
    agents: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    overflow: bool,
}

impl StoredHolders {
    /// `None` for no holder at all, so a row that never had one says nothing.
    pub(super) fn from_holders(holders: &Holders) -> Option<Self> {
        let agents: Vec<String> = holders.agents().map(|a| a.as_str().to_string()).collect();
        (!agents.is_empty() || holders.overflow()).then_some(Self {
            agents,
            overflow: holders.overflow(),
        })
    }

    pub(super) fn into_holders(self) -> Option<Holders> {
        if self.agents.len() > MAX_TASK_HOLDERS || !self.agents.iter().all(|a| id_ok(a)) {
            return None;
        }
        let count = self.agents.len();
        let holders = Holders::new(self.agents.into_iter().map(AgentId::new), self.overflow);
        // The same agent twice is not a list this node wrote.
        (holders.agents().count() == count).then_some(holders)
    }
}

/// Why a team change was not made.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::mesh_server) enum TeamWrite<E> {
    /// The change itself was refused; nothing was written.
    Refused(E),
    /// The project is being handed to the hub (ADR-0155 `team.joining`), or was: this board no longer writes its team.
    Joining,
    /// The team would pass [`MAX_TEAMS`], [`MAX_MEMBERS`] or the store's byte budget.
    Full,
    /// The disk took no write: the change was not made and the board is as it was.
    NotSaved,
    /// The board cannot write: it is not this project's, or it froze after a write whose outcome is unknown.
    Unavailable,
}

impl StoredTeam {
    /// ADR-0189: the project this team is kept under, which the board's open may fold.
    pub(super) fn project_mut(&mut self) -> &mut String {
        &mut self.project
    }

    /// The project this team is kept under.
    pub(super) fn project(&self) -> &str {
        &self.project
    }

    fn from_team(project: &str, team: &TeamState) -> Self {
        Self {
            project: project.to_string(),
            version: team.version(),
            specialists: team.definitions().next().map(|_| {
                let wire = agora_mesh::specialists::catalogue(project, team);
                prost::Message::encode_to_vec(&wire)
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect()
            }),
            members: team
                .members()
                .map(|(identity, member)| StoredMember {
                    node: identity.node.as_str().to_string(),
                    agent: identity.agent.as_str().to_string(),
                    first_run: hex(identity.first_run.as_bytes()),
                    role: member.role.as_str().to_string(),
                    binding: member.binding.map(|run| hex(run.as_bytes())),
                })
                .collect(),
            grant: team
                .grant()
                .map(|g| g.statement.iter().map(|b| format!("{b:02x}")).collect()),
            flow: team.flow().map(|f| statement_hex(&f.statement)),
            flows: {
                let all = team.flows();
                all[..all.len().saturating_sub(1)]
                    .iter()
                    .map(|f| statement_hex(&f.statement))
                    .collect()
            },
        }
    }
}

/// Whether any team holds a grant: then the store is written at [`super::VERSION_3`].
pub(super) fn any_grant(teams: &BTreeMap<String, TeamState>) -> bool {
    teams.values().any(|t| t.grant().is_some())
}

/// Whether any team holds a flow: then the store is written at [`super::VERSION_5`].
pub(super) fn any_flow(teams: &BTreeMap<String, TeamState>) -> bool {
    teams.values().any(|t| t.flow().is_some())
}

/// ADR-0169 Amendment D (t-11088): whether any team holds several flows: then the store is written at [`super::VERSION_8`].
pub(super) fn any_flows(teams: &BTreeMap<String, TeamState>) -> bool {
    teams.values().any(|t| t.flows().len() > 1)
}

/// A signed statement as the store keeps it: lowercase hex of its bytes.
fn statement_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Lowercase hex of at most `max` bytes, read back.
fn unhex(text: &str, max: usize) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || text.len() > max * 2 {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

/// ADR-0169 (t-6003): a stored flow read back: the owner's statement decoded and read as the writer took it (its signature was checked
/// when it was taken). A flow of 64 KiB and its statement's other fields fit in 80 KiB.
pub(super) fn stored_flow(text: &str) -> Option<agora_core::team::KeptFlow> {
    let bytes = unhex(text, 80 * 1024)?;
    // ADR-0185: a pinned flow's complete enable record (a zero byte first, never an ordinary statement); everything else as before.
    if bytes.first() == Some(&0) {
        return crate::mesh_server::team_writer::flow_of_record(&bytes);
    }
    let wire =
        <agora_protocol::v1::FlowStatement as prost::Message>::decode(bytes.as_slice()).ok()?;
    let flow = crate::mesh_server::team_writer::flow_of(&wire)?;
    (flow.statement == bytes).then_some(flow)
}

/// ADR-0155 slice 2: a stored grant read back: the owner's statement decoded and read as the writer took it (its signature was checked
/// when it was taken; the team checks that it still holds).
fn stored_grant(text: &str) -> Option<agora_core::team::LeaderGrant> {
    let bytes = unhex(text, 32 * 1024)?;
    let wire = <agora_protocol::v1::TeamGrant as prost::Message>::decode(bytes.as_slice()).ok()?;
    let grant = crate::mesh_server::team_writer::grant_of(&wire)?;
    // Read back exactly as it was written.
    (grant.statement == bytes).then_some(grant)
}

/// t-15500: the stored catalogue `text` without the assignments of agents that are not among `members`; `None` when it cannot be read.
pub(super) fn specialists_of_members(text: &str, members: &[StoredMember]) -> Option<String> {
    let bytes = unhex(text, agora_mesh::specialists::MAX_BYTES)?;
    let mut wire: agora_protocol::v1::SpecialistCatalogue =
        prost::Message::decode(bytes.as_slice()).ok()?;
    // Read back exactly as it was written, as `restore` asks: nothing it does not know is dropped unseen.
    if prost::Message::encode_to_vec(&wire) != bytes {
        return None;
    }
    wire.assignments.retain(|a| {
        a.agent.as_ref().is_some_and(|agent| {
            members.iter().any(|m| {
                m.node == agent.node_id
                    && m.agent == agent.agent_id
                    && m.first_run == statement_hex(&agent.first_run_id)
            })
        })
    });
    Some(statement_hex(&prost::Message::encode_to_vec(&wire)))
}

/// The teams a store kept, checked as this node writes them: a positive version, members within bounds, one team per project.
pub(super) fn restore(stored: Vec<StoredTeam>) -> std::io::Result<BTreeMap<String, TeamState>> {
    if stored.len() > MAX_TEAMS {
        return Err(invalid());
    }
    let mut teams = BTreeMap::new();
    for team in stored {
        if team.version == 0
            || team.members.len() > MAX_MEMBERS
            || teams.contains_key(&team.project)
        {
            return Err(invalid());
        }
        let members = team
            .members
            .into_iter()
            .map(member)
            .collect::<Option<Vec<_>>>()
            .ok_or_else(invalid)?;
        let grant = match &team.grant {
            Some(text) => Some(stored_grant(text).ok_or_else(invalid)?),
            None => None,
        };
        // The other flows first, in the order they were enabled, then the one enabled last; several only beside it.
        if !team.flows.is_empty() && team.flow.is_none() {
            return Err(invalid());
        }
        let flows = team
            .flows
            .iter()
            .chain(&team.flow)
            .map(|text| stored_flow(text))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(invalid)?;
        let state = TeamState::restore_with_grant(team.version, members, grant)
            .and_then(|t| t.with_flows(flows))
            .map_err(|_| invalid())?;
        // Read back exactly as it was written: the one enabled last is the one kept as `flow`, the others in the order enabled.
        let back = StoredTeam::from_team(&team.project, &state);
        if back.flow != team.flow || back.flows != team.flows {
            return Err(invalid());
        }
        let state = if let Some(text) = team.specialists {
            let bytes = unhex(&text, agora_mesh::specialists::MAX_BYTES).ok_or_else(invalid)?;
            let wire: agora_protocol::v1::SpecialistCatalogue =
                prost::Message::decode(bytes.as_slice()).map_err(|_| invalid())?;
            if prost::Message::encode_to_vec(&wire) != bytes {
                return Err(invalid());
            }
            agora_mesh::specialists::restore(&team.project, state, wire).ok_or_else(invalid)?
        } else {
            state
        };
        teams.insert(team.project, state);
    }
    Ok(teams)
}

pub(super) fn store(teams: &BTreeMap<String, TeamState>) -> Vec<StoredTeam> {
    teams
        .iter()
        .map(|(project, team)| StoredTeam::from_team(project, team))
        .collect()
}

impl LocalBoards {
    /// The project's team as this board last wrote it (an empty team at version 0 before its first change).
    pub(in crate::mesh_server) fn team(&self, project: &str) -> TeamState {
        self.teams.get(project).cloned().unwrap_or_default()
    }

    /// Each run bound on this board's teams to an agent of this node, with its project and identity.
    pub(in crate::mesh_server) fn bindings(&self) -> Vec<(String, AgentIdentity, RunId)> {
        self.teams
            .iter()
            .flat_map(|(project, team)| {
                team.members()
                    .filter(|(identity, _)| identity.node.as_str() == self.node)
                    .filter_map(move |(identity, member)| {
                        member
                            .binding
                            .map(|run| (project.clone(), identity.clone(), run))
                    })
            })
            .collect()
    }

    /// Whether this board writes `project` (with Review or without).
    pub(in crate::mesh_server) fn has_project(&self, project: &str) -> bool {
        self.projects.contains(project)
    }

    /// The node whose board this is.
    pub(in crate::mesh_server) fn node(&self) -> &str {
        &self.node
    }

    /// Makes `change` to `project`'s team, writes it durably with the board and only then puts it in `mesh` and answers. A change that
    /// spends no version writes nothing. The project must be on this board, written here (not handed over) and not being handed over.
    /// A failed write freezes the board as every failed commit does, and the team stays as it was in memory and in the broker.
    pub(in crate::mesh_server) fn change_team<T, E>(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        change: impl FnOnce(&mut TeamState) -> Result<T, E>,
    ) -> Result<T, TeamWrite<E>> {
        if !self.projects.contains(project) || self.failed {
            return Err(TeamWrite::Unavailable);
        }
        if self.board_state(project) != LocalTaskBoardState::Writable {
            return Err(TeamWrite::Joining);
        }
        let mut team = self.team(project);
        let before = team.version();
        let answer = change(&mut team).map_err(TeamWrite::Refused)?;
        if team.version() == before {
            return Ok(answer);
        }
        if team.members().count() > MAX_MEMBERS
            || (!self.teams.contains_key(project) && self.teams.len() >= MAX_TEAMS)
        {
            return Err(TeamWrite::Full);
        }
        let previous = self.teams.insert(project.to_string(), team.clone());
        let next = mesh.lock().unwrap_or_else(|e| e.into_inner()).next_id();
        let rows = self.committed_rows.values().cloned().collect();
        if let Err(error) = self.commit_rows(next, rows) {
            match previous {
                Some(previous) => self.teams.insert(project.to_string(), previous),
                None => self.teams.remove(project),
            };
            // Only a refusal before writing is "full": a write the disk refused says so, or froze the board.
            return Err(if self.not_saved(&error) {
                TeamWrite::NotSaved
            } else if !self.failed && error.kind() == std::io::ErrorKind::StorageFull {
                TeamWrite::Full
            } else {
                TeamWrite::Unavailable
            });
        }
        // ADR-0155 (t-2125 slice 2b-3a): the hub is told the change as a delta at its version (the next take states it).
        if self.team_events.len() < MAX_TEAM_EVENTS {
            let before = previous.unwrap_or_default();
            self.team_events
                .push(team_event(project, &self.node, Some(&before), &team));
        } else {
            self.team_events.clear();
            self.team_restate = true;
        }
        mesh.lock()
            .unwrap_or_else(|e| e.into_inner())
            .install_team(project, team);
        Ok(answer)
    }
}

fn member(m: StoredMember) -> Option<(AgentIdentity, TeamMember)> {
    if !id_ok(&m.node) || !id_ok(&m.agent) {
        return None;
    }
    let binding = match m.binding {
        Some(text) => Some(run(&text)?),
        None => None,
    };
    Some((
        AgentIdentity {
            node: NodeId::new(m.node),
            agent: AgentId::new(m.agent),
            first_run: run(&m.first_run)?,
        },
        TeamMember {
            role: Role::parse(&m.role)?,
            binding,
        },
    ))
}

/// ADR-0155 (t-2125 slice 2b-3a): at most this many team changes wait for the hub; past it each team is stated in full instead.
pub(super) const MAX_TEAM_EVENTS: usize = 1024;

/// ADR-0155 (t-2125 slice 2b-3a): `project`'s team as this node states it to its hub (`local_board_node_id` = this node): the delta
/// from `before` to `after` at `after`'s version (members added or changed, identities gone), or with no `before` the whole team
/// (`full`).
pub(super) fn team_event(
    project: &str,
    node: &str,
    before: Option<&TeamState>,
    after: &TeamState,
) -> agora_protocol::v1::event::Body {
    use crate::mesh_server::team_writer::{wire_identity, wire_member};
    // Every member of `after` for a full statement, else those new or changed since `before`.
    let upserted = after
        .members()
        .filter(|(identity, member)| before.is_none_or(|b| b.member(identity) != Some(*member)))
        .map(|(identity, member)| wire_member(identity, member))
        .collect();
    let removed = before.map_or_else(Vec::new, |before| {
        before
            .members()
            .filter(|(identity, _)| after.member(identity).is_none())
            .map(|(identity, _)| wire_identity(identity))
            .collect()
    });
    agora_protocol::v1::event::Body::TeamChanged(agora_protocol::v1::TeamChanged {
        project_id: project.to_string(),
        local_board_node_id: node.to_string(),
        team_version: after.version(),
        upserted,
        removed,
        full: before.is_none(),
        ..Default::default()
    })
}

pub(in crate::mesh_server) fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_ID && !id.chars().any(char::is_control)
}

pub(super) fn hex(bytes: &[u8; 16]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A run id as [`hex`] writes it: exactly 32 lowercase hex digits.
pub(super) fn run(text: &str) -> Option<RunId> {
    if text.len() != 32 || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut bytes = [0u8; 16];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(RunId::new(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_ids_are_exactly_32_lowercase_hex_digits() {
        let id = RunId::new([0xab; 16]);
        assert_eq!(run(&hex(id.as_bytes())), Some(id));
        for bad in [
            "",
            "AB".repeat(16).as_str(),
            &"ab".repeat(15),
            &"ab".repeat(17),
            &format!("{}zz", "ab".repeat(15)),
        ] {
            assert_eq!(run(bad), None, "{bad}");
        }
    }
}
