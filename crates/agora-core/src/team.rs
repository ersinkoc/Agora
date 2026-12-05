//! A project's team (ADR-0155): which agents hold which role, the one leader, and the run each role is bound to.
//!
//! Plain data for the team's one writer (the hub for a shared project, the node's broker for a project on one machine). Every change is a
//! statement at the next team version, and a refused statement leaves the team exactly as it was. Who may make a change, signatures,
//! grants, notices, storage and transport belong to the writer, not here.
//!
//! A role is keyed on an [`AgentIdentity`]: the node, its agent id and the run of the agent's first start. An agent id alone is a node's
//! counter and can come back (a recreated agent, another node folder), so the same id with another first run is another agent with no
//! role. A role outlives runs; its binding does not.

use std::collections::BTreeMap;

use crate::ids::{AgentId, NodeId, RunId};

/// What an agent is for in its project. A role grants nothing (ADR-0155 decision 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    /// The one agent the others and the person look to. A project has at most one.
    Leader,
    Developer,
    Reviewer,
    Communications,
    BoardKeeper,
}

impl Role {
    pub const ALL: [Role; 5] = [
        Role::Leader,
        Role::Developer,
        Role::Reviewer,
        Role::Communications,
        Role::BoardKeeper,
    ];

    /// The role's stable word (an identifier, not display text).
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Leader => "leader",
            Role::Developer => "developer",
            Role::Reviewer => "reviewer",
            Role::Communications => "communications",
            Role::BoardKeeper => "board_keeper",
        }
    }

    /// The role a stable word names, exactly as [`Role::as_str`] writes it.
    pub fn parse(word: &str) -> Option<Role> {
        Role::ALL.into_iter().find(|role| role.as_str() == word)
    }
}

/// The node's own record of an agent, from its authenticated events: the node, the agent id and the run of the agent's first start.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AgentIdentity {
    pub node: NodeId,
    pub agent: AgentId,
    pub first_run: RunId,
}

/// One agent's place in the team.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamMember {
    pub role: Role,
    /// The run the role is bound to, if any. A run that ended, or a new run the owner has not bound yet, leaves this empty.
    pub binding: Option<RunId>,
}

/// A statement for the team's writer, made against the version it expects. Each one is applied at the next team version or not at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamChange {
    /// Give `identity` a role, or clear its role with `None`. `run` binds the role to that run in the same version; `None` keeps the
    /// binding the agent has. [`Role::Leader`] is single: the new leader must come with its run, and the old leader keeps no role.
    SetRole {
        identity: AgentIdentity,
        role: Option<Role>,
        run: Option<RunId>,
    },
    /// Bind the agent's role to `run` (the owner confirms a new run after a restart or resume).
    Bind { identity: AgentIdentity, run: RunId },
    /// The owner unbinds the agent's run. The role stays.
    Unbind { identity: AgentIdentity },
    /// The writer saw `run` end. The role stays; the binding is cleared only while it is still that run.
    RunEnded { identity: AgentIdentity, run: RunId },
}

/// Why a statement was refused. The team did not change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamError {
    /// The statement was made against another version than `current`: another change came first, or it names a later one.
    StaleVersion { current: u64 },
    /// The version counter is spent.
    VersionExhausted,
    /// A leader is chosen together with the run it is bound to.
    LeaderNeedsRun,
    /// A role is cleared without a run.
    InvalidChange,
    /// The agent has no role in this team.
    NoRole,
    /// The agent's role is not bound to that run (or to any).
    NotBound,
    /// The run is bound to another agent's role.
    RunBoundElsewhere,
    /// The statement would change nothing.
    Unchanged,
    /// [`TeamState::restore`] was given a team no writer produces: two leaders, one run bound twice, or members at version 0.
    Inconsistent,
}

/// What an applied statement did: the new version and the agents whose role or binding changed, in a fixed order (an old leader that
/// lost its role first, then the statement's own agent).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamApplied {
    pub version: u64,
    pub changed: Vec<AgentIdentity>,
}

/// A project's team at one version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TeamState {
    version: u64,
    members: BTreeMap<AgentIdentity, TeamMember>,
}

impl TeamState {
    /// An empty team at version 0.
    pub fn new() -> Self {
        Self::default()
    }

    /// A team as the writer stored it, checked the way [`TeamState::apply`] keeps it.
    pub fn restore(
        version: u64,
        members: impl IntoIterator<Item = (AgentIdentity, TeamMember)>,
    ) -> Result<Self, TeamError> {
        let mut team = Self {
            version,
            members: BTreeMap::new(),
        };
        for (identity, member) in members {
            if team.members.insert(identity, member).is_some() {
                return Err(TeamError::Inconsistent);
            }
        }
        let leaders = team
            .members
            .values()
            .filter(|m| m.role == Role::Leader)
            .count();
        let mut runs: Vec<&RunId> = team
            .members
            .values()
            .filter_map(|m| m.binding.as_ref())
            .collect();
        let bound = runs.len();
        runs.sort();
        runs.dedup();
        if leaders > 1 || runs.len() != bound || (version == 0 && !team.members.is_empty()) {
            return Err(TeamError::Inconsistent);
        }
        Ok(team)
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn member(&self, identity: &AgentIdentity) -> Option<&TeamMember> {
        self.members.get(identity)
    }

    /// Every member, in a fixed order.
    pub fn members(&self) -> impl Iterator<Item = (&AgentIdentity, &TeamMember)> {
        self.members.iter()
    }

    /// The project's leader, bound or not ("Leader not running" when its binding is empty).
    pub fn leader(&self) -> Option<(&AgentIdentity, &TeamMember)> {
        self.members.iter().find(|(_, m)| m.role == Role::Leader)
    }

    /// The member whose role is bound to `run`.
    pub fn bound_to(&self, run: &RunId) -> Option<(&AgentIdentity, &TeamMember)> {
        self.members
            .iter()
            .find(|(_, m)| m.binding.as_ref() == Some(run))
    }

    /// Apply `change`, a statement made against version `expected`, which must be the team's version now; the change is made at the
    /// next version. On any error the team is unchanged.
    pub fn apply(&mut self, expected: u64, change: &TeamChange) -> Result<TeamApplied, TeamError> {
        let next = self
            .version
            .checked_add(1)
            .ok_or(TeamError::VersionExhausted)?;
        if expected != self.version {
            return Err(TeamError::StaleVersion {
                current: self.version,
            });
        }
        // Every check runs before the first write, so a refusal changes nothing.
        let changed = match change {
            TeamChange::SetRole {
                identity,
                role,
                run,
            } => self.set_role(identity, *role, run.as_ref())?,
            TeamChange::Bind { identity, run } => {
                let member = self.members.get(identity).ok_or(TeamError::NoRole)?;
                if member.binding.as_ref() == Some(run) {
                    return Err(TeamError::Unchanged);
                }
                self.check_run_free(run, identity)?;
                self.bind(identity, Some(*run));
                vec![identity.clone()]
            }
            TeamChange::Unbind { identity } => {
                let member = self.members.get(identity).ok_or(TeamError::NoRole)?;
                if member.binding.is_none() {
                    return Err(TeamError::NotBound);
                }
                self.bind(identity, None);
                vec![identity.clone()]
            }
            TeamChange::RunEnded { identity, run } => {
                let member = self.members.get(identity).ok_or(TeamError::NoRole)?;
                if member.binding.as_ref() != Some(run) {
                    return Err(TeamError::NotBound);
                }
                self.bind(identity, None);
                vec![identity.clone()]
            }
        };
        self.version = next;
        Ok(TeamApplied {
            version: next,
            changed,
        })
    }

    fn set_role(
        &mut self,
        identity: &AgentIdentity,
        role: Option<Role>,
        run: Option<&RunId>,
    ) -> Result<Vec<AgentIdentity>, TeamError> {
        let current = self.members.get(identity);
        let Some(role) = role else {
            if run.is_some() {
                return Err(TeamError::InvalidChange);
            }
            if current.is_none() {
                return Err(TeamError::NoRole);
            }
            self.members.remove(identity);
            return Ok(vec![identity.clone()]);
        };
        if role == Role::Leader && run.is_none() {
            return Err(TeamError::LeaderNeedsRun);
        }
        if let Some(run) = run {
            self.check_run_free(run, identity)?;
        }
        let binding = match run {
            Some(run) => Some(*run),
            None => current.and_then(|m| m.binding),
        };
        let member = TeamMember { role, binding };
        if current == Some(&member) {
            return Err(TeamError::Unchanged);
        }
        let mut changed = Vec::with_capacity(2);
        if role == Role::Leader {
            let old = self
                .leader()
                .map(|(old, _)| old.clone())
                .filter(|old| old != identity);
            if let Some(old) = old {
                // The old leader keeps no role (ADR-0155 decision 2).
                self.members.remove(&old);
                changed.push(old);
            }
        }
        self.members.insert(identity.clone(), member);
        changed.push(identity.clone());
        Ok(changed)
    }

    /// `run` is not bound to any agent other than `identity`.
    fn check_run_free(&self, run: &RunId, identity: &AgentIdentity) -> Result<(), TeamError> {
        match self.bound_to(run) {
            Some((holder, _)) if holder != identity => Err(TeamError::RunBoundElsewhere),
            _ => Ok(()),
        }
    }

    fn bind(&mut self, identity: &AgentIdentity, binding: Option<RunId>) {
        if let Some(member) = self.members.get_mut(identity) {
            member.binding = binding;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn agent(node: &str, agent: &str, first_run: u8) -> AgentIdentity {
        AgentIdentity {
            node: NodeId::new(node),
            agent: AgentId::new(agent),
            first_run: run(first_run),
        }
    }

    /// A run id whose 16 bytes are all `n`.
    fn run(n: u8) -> RunId {
        RunId::new([n; 16])
    }

    fn set(identity: &AgentIdentity, role: Option<Role>, bound: Option<u8>) -> TeamChange {
        TeamChange::SetRole {
            identity: identity.clone(),
            role,
            run: bound.map(run),
        }
    }

    /// Applies `change` against version `expected`, expects `error`, and checks the team did not change at all.
    fn refused(team: &mut TeamState, expected: u64, change: TeamChange, error: TeamError) {
        let before = team.clone();
        assert_eq!(team.apply(expected, &change), Err(error), "{change:?}");
        assert_eq!(team, &before, "a refused {change:?} changed the team");
    }

    fn next(team: &mut TeamState, change: TeamChange) -> TeamApplied {
        let expected = team.version();
        team.apply(expected, &change).unwrap()
    }

    #[test]
    fn role_words_round_trip() {
        for role in Role::ALL {
            assert_eq!(Role::parse(role.as_str()), Some(role));
        }
        assert_eq!(Role::parse("board_keeper"), Some(Role::BoardKeeper));
        for word in ["", "Leader", "board-keeper", "owner", " leader"] {
            assert_eq!(Role::parse(word), None, "{word:?}");
        }
    }

    #[test]
    fn choosing_the_leader_binds_its_run_at_the_next_version() {
        let mut team = TeamState::new();
        assert_eq!((team.version(), team.leader()), (0, None));
        let a = agent("n1", "agent-1", 1);
        let applied = next(&mut team, set(&a, Some(Role::Leader), Some(1)));
        assert_eq!(
            applied,
            TeamApplied {
                version: 1,
                changed: vec![a.clone()]
            }
        );
        let (leader, member) = team.leader().unwrap();
        assert_eq!(leader, &a);
        assert_eq!(member.binding, Some(run(1)));
        assert_eq!(team.bound_to(&run(1)).map(|(id, _)| id), Some(&a));
    }

    #[test]
    fn a_statement_against_another_version_changes_nothing() {
        let mut team = TeamState::new();
        let (a, b) = (agent("n1", "agent-1", 1), agent("n1", "agent-2", 2));
        // A version the team has not reached.
        refused(
            &mut team,
            1,
            set(&a, Some(Role::Leader), Some(1)),
            TeamError::StaleVersion { current: 0 },
        );
        team.apply(0, &set(&a, Some(Role::Leader), Some(1)))
            .unwrap();
        // Two windows raced against version 1: the first wins, the second is stale and the first one's leader stands.
        team.apply(1, &set(&b, Some(Role::Reviewer), Some(2)))
            .unwrap();
        refused(
            &mut team,
            1,
            set(&b, Some(Role::Leader), Some(2)),
            TeamError::StaleVersion { current: 2 },
        );
        refused(
            &mut team,
            0,
            set(&b, Some(Role::Leader), Some(2)),
            TeamError::StaleVersion { current: 2 },
        );
        assert_eq!(team.leader().map(|(id, _)| id), Some(&a));
        assert_eq!(team.version(), 2);
    }

    #[test]
    fn replacing_the_leader_moves_the_one_role_in_one_version() {
        let mut team = TeamState::new();
        let (a, b, c) = (
            agent("n1", "agent-1", 1),
            agent("n2", "agent-2", 2),
            agent("n2", "agent-3", 3),
        );
        next(&mut team, set(&a, Some(Role::Leader), Some(1)));
        next(&mut team, set(&b, Some(Role::Reviewer), Some(2)));
        next(&mut team, set(&c, Some(Role::Developer), None));
        let applied = next(&mut team, set(&b, Some(Role::Leader), Some(2)));
        assert_eq!(
            applied,
            TeamApplied {
                version: 4,
                changed: vec![a.clone(), b.clone()]
            }
        );
        // The old leader keeps no role, the new one's reviewer role became leader, and the others are untouched.
        assert_eq!(team.member(&a), None);
        assert_eq!(
            team.member(&b),
            Some(&TeamMember {
                role: Role::Leader,
                binding: Some(run(2))
            })
        );
        assert_eq!(team.member(&c).map(|m| m.role), Some(Role::Developer));
        let leaders = team
            .members()
            .filter(|(_, m)| m.role == Role::Leader)
            .count();
        assert_eq!(leaders, 1);
        // The same replacements in the same order give the same team on any writer.
        let mut again = TeamState::new();
        for change in [
            set(&a, Some(Role::Leader), Some(1)),
            set(&b, Some(Role::Reviewer), Some(2)),
            set(&c, Some(Role::Developer), None),
            set(&b, Some(Role::Leader), Some(2)),
        ] {
            next(&mut again, change);
        }
        assert_eq!(again, team);
        // Choosing the leader again with its new run rebinds it: one member changed, still one leader.
        let applied = next(&mut team, set(&b, Some(Role::Leader), Some(5)));
        assert_eq!(
            applied,
            TeamApplied {
                version: 5,
                changed: vec![b.clone()]
            }
        );
        assert_eq!(
            team.leader().map(|(id, m)| (id, m.binding)),
            Some((&b, Some(run(5))))
        );
        assert_eq!(team.members().count(), 2);
    }

    #[test]
    fn invalid_and_empty_statements_are_refused_without_a_version() {
        let mut team = TeamState::new();
        let (a, b) = (agent("n1", "agent-1", 1), agent("n1", "agent-2", 2));
        refused(
            &mut team,
            0,
            set(&a, Some(Role::Leader), None),
            TeamError::LeaderNeedsRun,
        );
        refused(&mut team, 0, set(&a, None, None), TeamError::NoRole);
        refused(
            &mut team,
            0,
            set(&a, None, Some(1)),
            TeamError::InvalidChange,
        );
        refused(
            &mut team,
            0,
            TeamChange::Bind {
                identity: a.clone(),
                run: run(1),
            },
            TeamError::NoRole,
        );
        refused(
            &mut team,
            0,
            TeamChange::Unbind {
                identity: a.clone(),
            },
            TeamError::NoRole,
        );
        next(&mut team, set(&a, Some(Role::Leader), Some(1)));
        next(&mut team, set(&b, Some(Role::Developer), None));
        // The same role and binding again, and a re-bind to the bound run, change nothing.
        refused(
            &mut team,
            2,
            set(&a, Some(Role::Leader), Some(1)),
            TeamError::Unchanged,
        );
        refused(
            &mut team,
            2,
            set(&b, Some(Role::Developer), None),
            TeamError::Unchanged,
        );
        refused(
            &mut team,
            2,
            TeamChange::Bind {
                identity: a.clone(),
                run: run(1),
            },
            TeamError::Unchanged,
        );
        refused(
            &mut team,
            2,
            TeamChange::Unbind {
                identity: b.clone(),
            },
            TeamError::NotBound,
        );
        // One run is bound to one agent's role only, whatever the statement.
        refused(
            &mut team,
            2,
            TeamChange::Bind {
                identity: b.clone(),
                run: run(1),
            },
            TeamError::RunBoundElsewhere,
        );
        refused(
            &mut team,
            2,
            set(&b, Some(Role::Reviewer), Some(1)),
            TeamError::RunBoundElsewhere,
        );
        refused(
            &mut team,
            2,
            set(&b, Some(Role::Leader), Some(1)),
            TeamError::RunBoundElsewhere,
        );
        assert_eq!(team.version(), 2);
    }

    #[test]
    fn a_role_outlives_its_run_and_a_new_run_waits_to_be_bound() {
        let mut team = TeamState::new();
        let a = agent("n1", "agent-1", 1);
        next(&mut team, set(&a, Some(Role::Leader), Some(1)));
        // An end of a run that is not the bound one (an older run, reported late) is stale.
        refused(
            &mut team,
            1,
            TeamChange::RunEnded {
                identity: a.clone(),
                run: run(0),
            },
            TeamError::NotBound,
        );
        let applied = next(
            &mut team,
            TeamChange::RunEnded {
                identity: a.clone(),
                run: run(1),
            },
        );
        assert_eq!(applied.changed, vec![a.clone()]);
        // "Leader not running": still the leader, with no binding and no run that acts as it.
        assert_eq!(
            team.leader(),
            Some((
                &a,
                &TeamMember {
                    role: Role::Leader,
                    binding: None
                }
            ))
        );
        assert_eq!(team.bound_to(&run(1)), None);
        refused(
            &mut team,
            2,
            TeamChange::RunEnded {
                identity: a.clone(),
                run: run(1),
            },
            TeamError::NotBound,
        );
        // The restarted agent's new run is bound only when the owner binds it.
        next(
            &mut team,
            TeamChange::Bind {
                identity: a.clone(),
                run: run(2),
            },
        );
        assert_eq!(team.member(&a).unwrap().binding, Some(run(2)));
        next(
            &mut team,
            TeamChange::Unbind {
                identity: a.clone(),
            },
        );
        assert_eq!(
            team.member(&a).map(|m| (m.role, m.binding)),
            Some((Role::Leader, None))
        );
        // A role changed without a run keeps the binding the agent has.
        next(
            &mut team,
            TeamChange::Bind {
                identity: a.clone(),
                run: run(3),
            },
        );
        next(&mut team, set(&a, Some(Role::Reviewer), None));
        assert_eq!(team.member(&a).unwrap().binding, Some(run(3)));
        assert_eq!(team.leader(), None);
    }

    #[test]
    fn a_reused_agent_id_does_not_inherit_the_role() {
        let mut team = TeamState::new();
        let first = agent("n1", "agent-2", 1);
        next(&mut team, set(&first, Some(Role::Leader), Some(1)));
        next(
            &mut team,
            TeamChange::RunEnded {
                identity: first.clone(),
                run: run(1),
            },
        );
        // The agent was forgotten and recreated: the node counts agent-2 again, with another first run. Another node's agent-2 also
        // differs.
        let recreated = agent("n1", "agent-2", 9);
        let other_node = agent("n2", "agent-2", 1);
        for stranger in [&recreated, &other_node] {
            assert_eq!(team.member(stranger), None);
            refused(
                &mut team,
                2,
                TeamChange::Bind {
                    identity: stranger.clone(),
                    run: run(9),
                },
                TeamError::NoRole,
            );
            refused(
                &mut team,
                2,
                TeamChange::RunEnded {
                    identity: stranger.clone(),
                    run: run(9),
                },
                TeamError::NoRole,
            );
            refused(
                &mut team,
                2,
                TeamChange::Unbind {
                    identity: stranger.clone(),
                },
                TeamError::NoRole,
            );
        }
        assert_eq!(team.leader().map(|(id, _)| id), Some(&first));
        // Choosing the recreated agent is a leader replacement like any other: the first agent-2 keeps no role.
        let applied = next(&mut team, set(&recreated, Some(Role::Leader), Some(9)));
        assert_eq!(applied.changed, vec![first.clone(), recreated.clone()]);
        assert_eq!(team.member(&first), None);
    }

    #[test]
    fn clearing_a_role_removes_only_that_agent() {
        let mut team = TeamState::new();
        let (a, b) = (agent("n1", "agent-1", 1), agent("n1", "agent-2", 2));
        next(&mut team, set(&a, Some(Role::Leader), Some(1)));
        next(&mut team, set(&b, Some(Role::Reviewer), Some(2)));
        let applied = next(&mut team, set(&a, None, None));
        assert_eq!(
            applied,
            TeamApplied {
                version: 3,
                changed: vec![a.clone()]
            }
        );
        assert_eq!((team.leader(), team.member(&a)), (None, None));
        assert_eq!(team.member(&b).map(|m| m.role), Some(Role::Reviewer));
        // The cleared agent's run is free for another role.
        next(&mut team, set(&b, Some(Role::Leader), Some(2)));
        next(&mut team, set(&a, Some(Role::Developer), Some(1)));
        assert_eq!(team.bound_to(&run(1)).map(|(id, _)| id), Some(&a));
    }

    #[test]
    fn restore_accepts_only_a_team_a_writer_produces() {
        let mut team = TeamState::new();
        let (a, b) = (agent("n1", "agent-1", 1), agent("n1", "agent-2", 2));
        next(&mut team, set(&a, Some(Role::Leader), Some(1)));
        next(&mut team, set(&b, Some(Role::Developer), None));
        let stored: Vec<_> = team
            .members()
            .map(|(id, m)| (id.clone(), m.clone()))
            .collect();
        assert_eq!(
            TeamState::restore(team.version(), stored.clone()),
            Ok(team.clone())
        );
        assert_eq!(TeamState::restore(0, []), Ok(TeamState::new()));

        let leader = |binding: Option<u8>| TeamMember {
            role: Role::Leader,
            binding: binding.map(run),
        };
        let developer = |binding: Option<u8>| TeamMember {
            role: Role::Developer,
            binding: binding.map(run),
        };
        for (version, members) in [
            (
                2,
                vec![(a.clone(), leader(Some(1))), (b.clone(), leader(None))],
            ),
            (
                2,
                vec![
                    (a.clone(), leader(Some(1))),
                    (b.clone(), developer(Some(1))),
                ],
            ),
            (
                2,
                vec![(a.clone(), leader(None)), (a.clone(), developer(None))],
            ),
            (0, vec![(a.clone(), developer(None))]),
        ] {
            assert_eq!(
                TeamState::restore(version, members.clone()),
                Err(TeamError::Inconsistent),
                "{members:?}"
            );
        }
    }

    #[test]
    fn the_last_version_refuses_further_statements() {
        let a = agent("n1", "agent-1", 1);
        let mut team = TeamState::restore(
            u64::MAX,
            [(
                a.clone(),
                TeamMember {
                    role: Role::Developer,
                    binding: None,
                },
            )],
        )
        .unwrap();
        refused(
            &mut team,
            u64::MAX,
            set(&a, None, None),
            TeamError::VersionExhausted,
        );
        refused(
            &mut team,
            0,
            set(&a, None, None),
            TeamError::VersionExhausted,
        );
    }
}
