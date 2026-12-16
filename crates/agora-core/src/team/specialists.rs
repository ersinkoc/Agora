//! ADR-0185. Definitions and assignments belong to the same writer and version
//! as the base team. A slot never falls back to another agent of the base role.
use super::{AgentIdentity, Role, RunId, TeamApplied, TeamError, TeamState};
use crate::text::is_hidden;
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::UnicodeNormalization;

pub const MAX_DEFINITIONS: usize = 32;
pub const ICONS: &[&str] = &[
    "code", "check", "board", "chat", "stack", "palette", "search", "branch", "pencil", "gauge",
    "flow", "files",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Revision {
    /// Team version at creation. Never recycled, including after deletion.
    pub id: u64,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    pub name: String,
    pub icon: String,
    pub base: Role,
    pub instructions: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assignment {
    pub role: Revision,
    pub run: RunId,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Catalogue {
    definitions: BTreeMap<u64, (u64, Definition)>,
    pub(super) assignments: BTreeMap<AgentIdentity, Assignment>,
}

pub enum Change {
    Create(Definition),
    Edit(Revision, Definition),
    Delete(Revision),
    Assign(AgentIdentity, Assignment),
    Clear(AgentIdentity, Assignment),
}

fn folded(name: &str) -> String {
    name.nfkc()
        .map(|c| if matches!(c, 'İ' | 'ı') { 'i' } else { c })
        .flat_map(char::to_lowercase)
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_')
        .collect()
}

impl Catalogue {
    fn validate(&self, id: u64, definition: &Definition) -> Result<(), TeamError> {
        let name = &definition.name;
        if name.chars().take(49).count() > 48 || definition.instructions.len() > 8192 {
            return Err(TeamError::InvalidChange);
        }
        let key = folded(name);
        let text = &definition.instructions;
        if definition.base == Role::Leader
            || !ICONS.contains(&definition.icon.as_str())
            || name.trim() != name
            || key.is_empty()
            || name.chars().any(|c| c.is_control() || is_hidden(c))
            || text.trim().is_empty()
            || text
                .chars()
                .any(|c| (c.is_control() && !matches!(c, '\n' | '\t')) || is_hidden(c))
            || include_str!("specialist-reserved.txt")
                .lines()
                .any(|alias| alias == key)
            || Role::ALL.iter().any(|r| folded(r.as_str()) == key)
            || self
                .definitions
                .iter()
                .any(|(other, (_, d))| *other != id && folded(&d.name) == key)
            || (self.definitions.len() >= MAX_DEFINITIONS && !self.definitions.contains_key(&id))
        {
            return Err(TeamError::InvalidChange);
        }
        Ok(())
    }
}

impl TeamState {
    pub fn definitions(&self) -> impl Iterator<Item = (Revision, &Definition)> {
        self.specialists
            .definitions
            .iter()
            .map(|(&id, (revision, d))| {
                (
                    Revision {
                        id,
                        revision: *revision,
                    },
                    d,
                )
            })
    }

    pub fn assignments(&self) -> impl Iterator<Item = (&AgentIdentity, &Assignment)> {
        self.specialists.assignments.iter()
    }

    pub fn definition(&self, role: Revision) -> Option<&Definition> {
        self.specialists
            .definitions
            .get(&role.id)
            .filter(|(rev, _)| *rev == role.revision)
            .map(|(_, d)| d)
    }

    /// The caller still checks run liveness, project, permissions and reviewer independence.
    pub fn holds_specialist(&self, identity: &AgentIdentity, assignment: &Assignment) -> bool {
        self.specialists.assignments.get(identity) == Some(assignment)
            && self.matches_specialist(identity, assignment)
    }

    fn matches_specialist(&self, identity: &AgentIdentity, assignment: &Assignment) -> bool {
        self.definition(assignment.role).is_some_and(|d| {
            self.member(identity)
                .is_some_and(|m| m.role == d.base && m.binding == Some(assignment.run))
        })
    }

    /// Restore a complete, validated snapshot. Reject duplicate or dangling records.
    pub fn with_specialists(
        mut self,
        definitions: impl IntoIterator<Item = (Revision, Definition)>,
        assignments: impl IntoIterator<Item = (AgentIdentity, Assignment)>,
    ) -> Result<Self, TeamError> {
        if !self.specialists.definitions.is_empty() {
            return Err(TeamError::Inconsistent);
        }
        let mut versions = BTreeSet::new();
        for (r, d) in definitions {
            if r.id == 0
                || r.id > r.revision
                || r.revision > self.version
                || !versions.insert(r.id)
                || (r.revision != r.id && !versions.insert(r.revision))
            {
                return Err(TeamError::Inconsistent);
            }
            self.specialists.validate(r.id, &d)?;
            self.specialists.definitions.insert(r.id, (r.revision, d));
        }
        for (id, a) in assignments {
            if a.role.revision >= self.version
                || !self.matches_specialist(&id, &a)
                || self.specialists.assignments.insert(id, a).is_some()
            {
                return Err(TeamError::Inconsistent);
            }
        }
        Ok(self)
    }

    pub fn apply_specialist(
        &mut self,
        expected: u64,
        change: Change,
    ) -> Result<TeamApplied, TeamError> {
        if expected != self.version {
            return Err(TeamError::StaleVersion {
                current: self.version,
            });
        }
        let next = expected.checked_add(1).ok_or(TeamError::VersionExhausted)?;
        let mut changed = Vec::new();
        match change {
            Change::Create(d) => {
                self.specialists.validate(next, &d)?;
                self.specialists.definitions.insert(next, (next, d));
            }
            Change::Edit(r, _) | Change::Delete(r) => {
                let current = self.definition(r).ok_or(TeamError::InvalidChange)?;
                if let Change::Edit(_, d) = change {
                    if current == &d {
                        return Err(TeamError::Unchanged);
                    }
                    self.specialists.validate(r.id, &d)?;
                    self.specialists.definitions.insert(r.id, (next, d));
                } else {
                    self.specialists.definitions.remove(&r.id);
                }
                self.specialists.assignments.retain(|id, a| {
                    if a.role == r {
                        changed.push(id.clone());
                        return false;
                    }
                    true
                });
            }
            Change::Assign(id, a) => {
                if !self.matches_specialist(&id, &a) {
                    return Err(TeamError::InvalidChange);
                }
                if self.specialists.assignments.get(&id) == Some(&a) {
                    return Err(TeamError::Unchanged);
                }
                self.specialists.assignments.insert(id.clone(), a);
                changed.push(id);
            }
            Change::Clear(id, a) => {
                if !self.holds_specialist(&id, &a) {
                    return Err(TeamError::InvalidChange);
                }
                self.specialists.assignments.remove(&id);
                changed.push(id);
            }
        }
        self.version = next;
        Ok(TeamApplied {
            version: next,
            changed,
            grant_ended: None,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{AgentId, NodeId, TeamChange};

    fn holder(n: u8) -> AgentIdentity {
        AgentIdentity {
            node: NodeId::new("n"),
            agent: AgentId::new(n.to_string()),
            first_run: RunId::new([n; 16]),
        }
    }

    fn design() -> Definition {
        Definition {
            name: "Designer".into(),
            icon: "palette".into(),
            base: Role::Developer,
            instructions: "Check both themes.".into(),
        }
    }

    fn ready() -> (TeamState, Assignment) {
        let mut team = TeamState::new();
        for n in [1, 2] {
            let id = holder(n);
            team.apply(
                team.version(),
                &TeamChange::SetRole {
                    run: Some(id.first_run),
                    identity: id,
                    role: Some(Role::Developer),
                },
            )
            .unwrap();
        }
        team.apply_specialist(2, Change::Create(design())).unwrap();
        let assignment = Assignment {
            role: Revision { id: 3, revision: 3 },
            run: holder(1).first_run,
        };
        team.apply_specialist(3, Change::Assign(holder(1), assignment.clone()))
            .unwrap();
        (team, assignment)
    }

    #[test]
    fn only_the_pinned_specialist_and_run_match_after_restore() {
        let (team, a) = ready();
        let restored = TeamState::restore(
            team.version(),
            team.members().map(|(i, m)| (i.clone(), m.clone())),
        )
        .unwrap()
        .with_specialists(
            team.definitions().map(|(r, d)| (r, d.clone())),
            team.assignments().map(|(i, a)| (i.clone(), a.clone())),
        )
        .unwrap();
        assert_eq!(team, restored);
        assert!(restored.holds_specialist(&holder(1), &a));
        assert!(!restored.holds_specialist(
            &holder(2),
            &Assignment {
                role: a.role,
                run: holder(2).first_run
            }
        ));
        assert!(!restored.holds_specialist(
            &holder(1),
            &Assignment {
                role: a.role,
                run: holder(2).first_run
            }
        ));
    }

    #[test]
    fn an_edit_or_run_end_invalidates_the_slot_and_a_legacy_change_cannot_clear_it() {
        let (mut team, a) = ready();
        let original = team.clone();
        assert!(team
            .apply(
                4,
                &TeamChange::SetRole {
                    identity: holder(1),
                    role: Some(Role::Leader),
                    run: Some(a.run)
                }
            )
            .is_err());
        assert_eq!(team, original);
        team.apply(
            4,
            &TeamChange::RunEnded {
                identity: holder(1),
                run: a.run,
            },
        )
        .unwrap();
        assert!(!team.holds_specialist(&holder(1), &a));
        let mut team = original;
        let mut d = design();
        d.name = "UX".into();
        assert_eq!(
            team.apply_specialist(4, Change::Edit(a.role, d))
                .unwrap()
                .changed,
            vec![holder(1)]
        );
        assert!(!team.holds_specialist(&holder(1), &a));
        assert!(team.apply_specialist(5, Change::Delete(a.role)).is_err());
        team.apply_specialist(5, Change::Delete(Revision { id: 3, revision: 5 }))
            .unwrap();
        team.apply_specialist(6, Change::Create(design())).unwrap();
        assert_eq!(team.definitions().next().unwrap().0.id, 7);
    }

    #[test]
    fn rejects_duplicate_reserved_hidden_invalid_and_stale_changes_atomically() {
        let (mut team, a) = ready();
        let before = team.clone();
        for name in [
            "LİDER",
            "Geliştirici",
            "İNCELEYEN",
            "İletişim",
            "Pano sorumlusu",
            "deSIGNer",
            "De-signer",
            " Planner",
            "Planner ",
            "Board keeper",
            "Ｌｅａｄｅｒ",
            "a\u{202e}b",
            "",
        ] {
            assert!(team
                .apply_specialist(
                    4,
                    Change::Create(Definition {
                        name: name.into(),
                        ..design()
                    })
                )
                .is_err());
        }
        for d in [
            Definition {
                base: Role::Leader,
                ..design()
            },
            Definition {
                icon: "foo".into(),
                ..design()
            },
            Definition {
                instructions: "x".repeat(8193),
                ..design()
            },
        ] {
            assert!(team.apply_specialist(4, Change::Edit(a.role, d)).is_err());
        }
        assert!(team
            .apply_specialist(3, Change::Clear(holder(1), a))
            .is_err());
        assert_eq!(team, before);
    }

    fn refuse(team: &mut TeamState, change: Change, error: TeamError) {
        let before = team.clone();
        assert_eq!(team.apply_specialist(team.version(), change), Err(error));
        assert_eq!(*team, before);
    }

    #[test]
    fn names_count_scalars_but_instructions_count_utf8_bytes() {
        let mut team = TeamState::new();
        let limit = Definition {
            name: "ü".repeat(48),
            instructions: "ş".repeat(4096),
            ..design()
        };
        team.apply_specialist(0, Change::Create(limit.clone()))
            .unwrap();
        let role = Revision { id: 1, revision: 1 };
        assert_eq!(team.definition(role), Some(&limit));
        for d in [
            Definition {
                name: "ü".repeat(49),
                ..design()
            },
            Definition {
                instructions: limit.instructions + "a",
                ..design()
            },
        ] {
            refuse(&mut team, Change::Create(d), TeamError::InvalidChange);
        }
    }

    #[test]
    fn a_full_catalogue_accepts_edits_and_reuses_space_but_never_ids() {
        let mut team = TeamState::new();
        for i in 0..32 {
            let d = Definition {
                name: format!("Design {i}"),
                ..design()
            };
            team.apply_specialist(i, Change::Create(d)).unwrap();
        }
        refuse(
            &mut team,
            Change::Create(design()),
            TeamError::InvalidChange,
        );
        let role = Revision { id: 1, revision: 1 };
        team.apply_specialist(32, Change::Edit(role, design()))
            .unwrap();
        let edited = Revision {
            id: 1,
            revision: 33,
        };
        assert_eq!(team.definition(edited), Some(&design()));
        team.apply_specialist(33, Change::Delete(edited)).unwrap();
        team.apply_specialist(34, Change::Create(design())).unwrap();
        assert_eq!(team.definitions().count(), 32);
        assert_eq!(team.definition(edited), None);
        assert_eq!(
            team.definition(Revision {
                id: 35,
                revision: 35
            }),
            Some(&design())
        );
    }

    #[test]
    fn duplicate_edits_and_assignments_keep_the_version_and_binding() {
        let (mut team, a) = ready();
        refuse(
            &mut team,
            Change::Edit(a.role, design()),
            TeamError::Unchanged,
        );
        refuse(
            &mut team,
            Change::Assign(holder(1), a.clone()),
            TeamError::Unchanged,
        );
        // Same name, new brief: editing one's own definition is allowed.
        let d = Definition {
            instructions: "Check contrast.".into(),
            ..design()
        };
        let result = team
            .apply_specialist(4, Change::Edit(a.role, d.clone()))
            .unwrap();
        assert_eq!(result.changed, [holder(1)]);
        assert_eq!(team.definition(Revision { id: 3, revision: 5 }), Some(&d));
        assert!(!team.holds_specialist(&holder(1), &a));
    }

    #[test]
    fn an_assignment_needs_both_the_base_role_and_the_members_own_run() {
        let (mut team, a) = ready();
        refuse(
            &mut team,
            Change::Assign(holder(2), a),
            TeamError::InvalidChange,
        );
        let d = Definition {
            name: "Proofreader".into(),
            base: Role::Reviewer,
            ..design()
        };
        team.apply_specialist(4, Change::Create(d)).unwrap();
        let assignment = Assignment {
            role: Revision { id: 5, revision: 5 },
            run: holder(2).first_run,
        };
        refuse(
            &mut team,
            Change::Assign(holder(2), assignment),
            TeamError::InvalidChange,
        );
    }

    #[test]
    fn editing_or_deleting_one_definition_preserves_other_assignments() {
        let (mut team, a) = ready();
        let d = Definition {
            name: "Planner".into(),
            ..design()
        };
        team.apply_specialist(4, Change::Create(d)).unwrap();
        let b = Assignment {
            role: Revision { id: 5, revision: 5 },
            run: holder(2).first_run,
        };
        team.apply_specialist(5, Change::Assign(holder(2), b.clone()))
            .unwrap();
        let edited = Definition {
            name: "Layout".into(),
            ..design()
        };
        for change in [Change::Edit(a.role, edited), Change::Delete(a.role)] {
            let mut copy = team.clone();
            let result = copy.apply_specialist(6, change).unwrap();
            assert_eq!(result.changed, [holder(1)]);
            assert_eq!(copy.assignments().count(), 1);
            assert!(copy.holds_specialist(&holder(2), &b));
        }
    }

    #[test]
    fn restored_revisions_are_ordered_and_cannot_share_a_team_version() {
        let (team, a) = ready();
        let snapshot = |version| {
            TeamState::restore(version, team.members().map(|(i, m)| (i.clone(), m.clone())))
                .unwrap()
        };
        for (id, revision) in [(0, 3), (4, 3), (3, 5)] {
            let role = Revision { id, revision };
            assert_eq!(
                snapshot(4).with_specialists([(role, design())], []),
                Err(TeamError::Inconsistent)
            );
        }
        let edited = Revision { id: 3, revision: 4 };
        let other = Definition {
            name: "Planner".into(),
            ..design()
        };
        assert_eq!(
            snapshot(4).with_specialists(
                [(edited, design()), (Revision { id: 4, revision: 4 }, other)],
                []
            ),
            Err(TeamError::Inconsistent)
        );
        // A definition can be the latest change, but assigning it takes another version.
        let latest = snapshot(3)
            .with_specialists([(a.role, design())], [])
            .unwrap();
        assert_eq!(latest.definition(a.role), Some(&design()));
        assert_eq!(
            snapshot(3).with_specialists([(a.role, design())], [(holder(1), a)]),
            Err(TeamError::Inconsistent)
        );
    }
}
