//! ADR-0155 (t-2931 slice 3a): a shared board's team in the hub's stored board.
//!
//! The stored board is free-form JSON that a hub reads key by key (`Boards::load_retaining`), so a `team` key is ignored by an older
//! hub: on a downgrade the board is kept and its team is lost. A team is stored only at a positive version (a team keeps its
//! version after every role is cleared, so a statement made against an older version stays refused), and a damaged one is left out
//! without the board.

use agora_core::team::{AgentIdentity, Role, TeamMember, TeamState};
use agora_core::{AgentId, NodeId, RunId};
use serde_json::{json, Value};

/// The most members one stored team holds (the writer's own cap).
const MAX_MEMBERS: usize = 256;

fn hex(bytes: &[u8; 16]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn run(text: &str) -> Option<RunId> {
    if text.len() != 32 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0u8; 16];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(RunId::new(bytes))
}

/// `team` as the stored board keeps it, or `None` for a team at version 0.
pub(crate) fn team_json(team: &TeamState) -> Option<Value> {
    (team.version() > 0).then(|| {
        json!({
            "version": team.version(),
            "members": team
                .members()
                .map(|(identity, member)| json!({
                    "node": identity.node.as_str(),
                    "agent": identity.agent.as_str(),
                    "first_run": hex(identity.first_run.as_bytes()),
                    "role": member.role.as_str(),
                    "binding": member.binding.map(|r| hex(r.as_bytes())),
                }))
                .collect::<Vec<_>>(),
        })
    })
}

/// The team a stored board holds (`team`), or `None` when it holds none or a damaged one.
pub(crate) fn team_of(stored: &Value) -> Option<(u64, Vec<(AgentIdentity, TeamMember)>)> {
    let team = stored.get("team")?;
    let version = team["version"].as_u64().filter(|v| *v > 0)?;
    let rows = team["members"].as_array()?;
    if rows.len() > MAX_MEMBERS {
        return None;
    }
    let members = rows
        .iter()
        .map(|row| {
            // The rule every agent id the hub keeps follows (no control character either).
            let id = |key: &str| {
                row[key]
                    .as_str()
                    .filter(|s| crate::projection::plain_agent_id(s))
            };
            let binding = match &row["binding"] {
                Value::Null => None,
                v => Some(run(v.as_str()?)?),
            };
            Some((
                AgentIdentity {
                    node: NodeId::new(id("node")?),
                    agent: AgentId::new(id("agent")?),
                    first_run: run(row["first_run"].as_str()?)?,
                },
                TeamMember {
                    role: Role::parse(row["role"].as_str()?)?,
                    binding,
                },
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    // What a writer could not have written (two leaders, one identity twice) is refused here too.
    TeamState::restore(version, members.clone()).ok()?;
    Some((version, members))
}

/// ADR-0115: of several stored boards of one project, the team at the highest version (a damaged one is left out), and the versions
/// of the teams left out beside it, so the merge can say which roles were dropped. At the same version the first in `boards`'
/// order wins (the board's own record first, then the other spellings' in sorted order, as `restore_board` reads them), and the
/// tie is among the dropped versions the merge logs.
pub(crate) fn merged_team(boards: &[Value]) -> (Option<Value>, Vec<u64>) {
    let mut teams: Vec<(u64, Value)> = boards
        .iter()
        .filter_map(|b| team_of(b).map(|(version, _)| (version, b["team"].clone())))
        .collect();
    // A stable sort: at one version the order of `boards` decides.
    teams.sort_by_key(|(version, _)| std::cmp::Reverse(*version));
    let mut teams = teams.into_iter();
    let kept = teams.next().map(|(_, team)| team);
    (kept, teams.map(|(version, _)| version).collect())
}

fn wire_identity(identity: &AgentIdentity) -> agora_protocol::v1::TeamAgentIdentity {
    agora_protocol::v1::TeamAgentIdentity {
        node_id: identity.node.as_str().to_string(),
        agent_id: identity.agent.as_str().to_string(),
        first_run_id: identity.first_run.as_bytes().to_vec(),
    }
}

fn wire_role(role: Role) -> agora_protocol::v1::TeamRole {
    use agora_protocol::v1::TeamRole as W;
    match role {
        Role::Leader => W::Leader,
        Role::Developer => W::Developer,
        Role::Reviewer => W::Reviewer,
        Role::Communications => W::Communications,
        Role::BoardKeeper => W::BoardKeeper,
    }
}

fn wire_member(identity: &AgentIdentity, member: &TeamMember) -> agora_protocol::v1::TeamMember {
    agora_protocol::v1::TeamMember {
        agent: Some(wire_identity(identity)),
        role: wire_role(member.role) as i32,
        bound_run_id: member
            .binding
            .map(|r| r.as_bytes().to_vec())
            .unwrap_or_default(),
    }
}

/// ADR-0155 (t-2931 slice 3b): a shared board's team as the protocol carries it (`CommandOk.team`, `Snapshot.team`): no writer.
pub(crate) fn project_team(project: &str, team: &TeamState) -> agora_protocol::v1::ProjectTeam {
    agora_protocol::v1::ProjectTeam {
        // ADR-0155 slice 2 supplement (t-2128): filled by the grant's build steps (S7, S8).
        grant: None,
        project_id: project.to_string(),
        local_board_node_id: String::new(),
        team_version: team.version(),
        members: team.members().map(|(i, m)| wire_member(i, m)).collect(),
    }
}

/// ADR-0155 (t-2931 slice 3b): the hub's statement of a change to a shared board's team: the delta from `before` to `after` at
/// `after`'s version (members new or changed, identities gone), no writer.
pub(crate) fn delta(
    project: &str,
    before: &TeamState,
    after: &TeamState,
) -> agora_protocol::v1::TeamChanged {
    agora_protocol::v1::TeamChanged {
        project_id: project.to_string(),
        local_board_node_id: String::new(),
        team_version: after.version(),
        upserted: after
            .members()
            .filter(|(i, m)| before.member(i) != Some(*m))
            .map(|(i, m)| wire_member(i, m))
            .collect(),
        removed: before
            .members()
            .filter(|(i, _)| after.member(i).is_none())
            .map(|(i, _)| wire_identity(i))
            .collect(),
        ..Default::default()
    }
}

impl super::Boards {
    /// ADR-0155 (t-2931 slice 3b): `change` on `project`'s team on this board, put in place when it spends a version; the team before
    /// and after it, and what it changed (the identities to tell, t-3156). The caller stores the board, and puts its checkpoint back if
    /// that fails.
    pub(crate) fn change_team<E>(
        &self,
        project: &str,
        change: impl FnOnce(&mut TeamState) -> Result<agora_core::team::TeamApplied, E>,
    ) -> Result<(TeamState, TeamState, agora_core::team::TeamApplied), E> {
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = boards.entry(project.to_owned()).or_insert_with(|| {
            agora_mesh::broker::Mesh::new(agora_mesh::broker::Limits::default())
        });
        let before = mesh.team(project);
        let mut after = before.clone();
        let applied = change(&mut after)?;
        mesh.install_team(project, after.clone());
        Ok((before, after, applied))
    }

    /// `project`'s team on this board now.
    pub(crate) fn team(&self, project: &str) -> TeamState {
        self.by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .map(|mesh| mesh.team(project))
            .unwrap_or_default()
    }
}

/// ADR-0155 (t-2931 slice 3d-2): a team a machine hands over with its board (`BoardJoinV2Result.team`): every member an identity of
/// that machine, well formed, at most one leader and the member cap, at a positive version (`TeamState::restore`). `None` refuses the
/// join.
pub(crate) fn joined_team(
    source: &str,
    team: &agora_protocol::v1::ProjectTeam,
) -> Option<TeamState> {
    if team.team_version == 0
        || team.members.len() > MAX_MEMBERS
        || !(team.local_board_node_id.is_empty() || team.local_board_node_id == source)
    {
        return None;
    }
    let members = team
        .members
        .iter()
        .map(|m| {
            let wire = m.agent.as_ref()?;
            if wire.node_id != source || !crate::projection::plain_agent_id(&wire.agent_id) {
                return None;
            }
            let role = match agora_protocol::v1::TeamRole::try_from(m.role).ok()? {
                agora_protocol::v1::TeamRole::Leader => Role::Leader,
                agora_protocol::v1::TeamRole::Developer => Role::Developer,
                agora_protocol::v1::TeamRole::Reviewer => Role::Reviewer,
                agora_protocol::v1::TeamRole::Communications => Role::Communications,
                agora_protocol::v1::TeamRole::BoardKeeper => Role::BoardKeeper,
                agora_protocol::v1::TeamRole::Unspecified => return None,
            };
            let binding = match m.bound_run_id.len() {
                0 => None,
                _ => Some(RunId::new(m.bound_run_id.as_slice().try_into().ok()?)),
            };
            Some((
                AgentIdentity {
                    node: NodeId::new(wire.node_id.as_str()),
                    agent: AgentId::new(wire.agent_id.as_str()),
                    first_run: RunId::new(wire.first_run_id.as_slice().try_into().ok()?),
                },
                TeamMember { role, binding },
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    TeamState::restore(team.team_version, members).ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_core::team::TeamChange;

    fn identity(node: &str, agent: &str, first: u8) -> AgentIdentity {
        AgentIdentity {
            node: NodeId::new(node),
            agent: AgentId::new(agent),
            first_run: RunId::new([first; 16]),
        }
    }

    fn team() -> TeamState {
        TeamState::restore(
            3,
            [
                (
                    identity("n1", "a", 1),
                    TeamMember {
                        role: Role::Leader,
                        binding: Some(RunId::new([0xab; 16])),
                    },
                ),
                (
                    identity("n2", "b", 2),
                    TeamMember {
                        role: Role::Reviewer,
                        binding: None,
                    },
                ),
            ],
        )
        .unwrap()
    }

    /// A team goes into the stored board and comes back as it was; a team at version 0 is not stored.
    #[test]
    fn a_team_comes_back_from_the_stored_board_as_it_was() {
        let stored = json!({"team": team_json(&team()).unwrap()});
        let (version, members) = team_of(&stored).unwrap();
        assert_eq!(TeamState::restore(version, members).unwrap(), team());
        assert!(team_json(&TeamState::default()).is_none());
        // A team whose every role was cleared keeps its version.
        let mut cleared = team();
        for (id, _) in team().members() {
            let v = cleared.version();
            cleared
                .apply(
                    v,
                    &TeamChange::SetRole {
                        identity: id.clone(),
                        role: None,
                        run: None,
                    },
                )
                .unwrap();
        }
        let stored = json!({"team": team_json(&cleared).unwrap()});
        assert_eq!(team_of(&stored).map(|(v, m)| (v, m.len())), Some((5, 0)));
    }

    /// A damaged team is left out: a wrong run, an unknown role, two leaders, a qualified agent id, version 0.
    #[test]
    fn a_damaged_team_is_left_out() {
        let good = team_json(&team()).unwrap();
        let mut bad = Vec::new();
        for (path, value) in [
            (("members", 0, "first_run"), json!("ab")),
            (("members", 1, "role"), json!("boss")),
            (("members", 1, "role"), json!("leader")),
            (("members", 0, "agent"), json!("n1/a")),
            (("members", 0, "binding"), json!(7)),
            (("members", 0, "node"), json!("n\u{7}1")),
        ] {
            let mut t = good.clone();
            t[path.0][path.1][path.2] = value;
            bad.push(t);
        }
        let mut zero = good.clone();
        zero["version"] = json!(0);
        bad.push(zero);
        for t in bad {
            assert!(team_of(&json!({ "team": t })).is_none(), "{t}");
        }
        assert!(team_of(&json!({})).is_none());
    }

    /// Of several stored boards, the team at the highest version is kept; a damaged one does not count.
    #[test]
    fn a_merge_keeps_the_team_at_the_highest_version() {
        let three = team_json(&team()).unwrap();
        let mut seven = three.clone();
        seven["version"] = json!(7);
        let mut broken = three.clone();
        broken["version"] = json!(9);
        broken["members"][0]["role"] = json!("boss");
        let merged = merged_team(&[
            json!({"team": three}),
            json!({"team": broken}),
            json!({"team": seven.clone()}),
            json!({}),
        ]);
        assert_eq!(merged, (Some(seven), vec![3]));
        assert_eq!(merged_team(&[json!({})]), (None, Vec::new()));
    }
}
