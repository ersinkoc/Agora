//! ADR-0185. Common conversions for both team writers. Authorization, liveness
//! and the transaction belong to the caller, as for the base roles.
use crate::flow_drive::{identity_of, role_of};
use agora_core::team::specialists::{Assignment, Change, Definition, Revision, MAX_DEFINITIONS};
use agora_core::team::{AgentIdentity, Role, TeamError, TeamState};
use agora_core::RunId;
use agora_protocol::v1::{self, specialist_request::Action, TeamRole};

pub const MAX_BYTES: usize = 1024 * 1024;

fn wire_revision(r: Revision) -> v1::SpecialistRevision {
    v1::SpecialistRevision {
        id: r.id,
        revision: r.revision,
    }
}

fn revision(r: v1::SpecialistRevision) -> Revision {
    Revision {
        id: r.id,
        revision: r.revision,
    }
}

pub fn catalogue(project: &str, team: &TeamState) -> v1::SpecialistCatalogue {
    v1::SpecialistCatalogue {
        project_id: project.into(),
        team_version: team.version(),
        definitions: team
            .definitions()
            .map(|(r, d)| v1::SpecialistDefinition {
                role: Some(wire_revision(r)),
                name: d.name.clone(),
                icon: d.icon.clone(),
                instructions: d.instructions.clone(),
                base: match d.base {
                    Role::Leader => TeamRole::Leader,
                    Role::Developer => TeamRole::Developer,
                    Role::Reviewer => TeamRole::Reviewer,
                    Role::Communications => TeamRole::Communications,
                    Role::BoardKeeper => TeamRole::BoardKeeper,
                } as i32,
            })
            .collect(),
        assignments: team
            .assignments()
            .map(|(id, a)| v1::SpecialistAssignment {
                agent: Some(v1::TeamAgentIdentity {
                    node_id: id.node.as_str().into(),
                    agent_id: id.agent.as_str().into(),
                    first_run_id: id.first_run.as_bytes().to_vec(),
                }),
                role: Some(wire_revision(a.role)),
                run_id: a.run.as_bytes().to_vec(),
            })
            .collect(),
    }
}

fn definition(d: v1::SpecialistDefinition) -> Option<Definition> {
    Some(Definition {
        name: d.name,
        icon: d.icon,
        instructions: d.instructions,
        base: role_of(d.base)?,
    })
}

fn assignment(a: v1::SpecialistAssignment) -> Option<(AgentIdentity, Assignment)> {
    Some((
        identity_of(a.agent.as_ref()?)?,
        Assignment {
            role: revision(a.role?),
            run: RunId::new(a.run_id.try_into().ok()?),
        },
    ))
}

/// Read only what this writer could have stored. A missing field in a
/// nonempty catalogue cannot silently turn a specialist into a base member.
/// ADR-0189: a catalogue stored under a project's former id (a repository that moved) is that project's.
pub fn restore(project: &str, team: TeamState, c: v1::SpecialistCatalogue) -> Option<TeamState> {
    if !agora_core::same_project(project, &c.project_id)
        || team.version() != c.team_version
        || c.definitions.is_empty()
        || c.definitions.len() > MAX_DEFINITIONS
        || c.assignments.len() > team.members().count()
    {
        return None;
    }
    let definitions = c
        .definitions
        .into_iter()
        .map(|mut d| Some((revision(d.role.take()?), definition(d)?)))
        .collect::<Option<Vec<_>>>()?;
    let assignments = c
        .assignments
        .into_iter()
        .map(assignment)
        .collect::<Option<Vec<_>>>()?;
    team.with_specialists(definitions, assignments).ok()
}

/// Convert a write action only. Reads never go through a mutation transaction.
pub fn change(action: Action) -> Result<Change, TeamError> {
    let invalid = TeamError::InvalidChange;
    Ok(match action {
        Action::Create(d) if d.role.is_none() => Change::Create(definition(d).ok_or(invalid)?),
        Action::Edit(mut d) => Change::Edit(
            revision(d.role.take().ok_or(TeamError::InvalidChange)?),
            definition(d).ok_or(invalid)?,
        ),
        Action::Remove(r) => Change::Delete(revision(r)),
        Action::Assign(a) => {
            let (id, a) = assignment(a).ok_or(invalid)?;
            Change::Assign(id, a)
        }
        Action::Clear(a) => {
            let (id, a) = assignment(a).ok_or(invalid)?;
            Change::Clear(id, a)
        }
        _ => return Err(invalid),
    })
}

/// Why a pin of an installed specialist flow no longer holds. Stable names for the writers' error codes, never text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinStale {
    /// No flow is installed, or its team version, digest or expiry is not the signed statement's: it was replaced or expired.
    Flow,
    /// The installed record is not exactly this signed enable (a competing or stripped statement).
    Record,
    /// The enable carries no pins.
    NoPins,
    /// The pin's slot is not an agent binding of the signed statement.
    Slot(String),
    /// The member no longer holds this exact specialist revision for this run (edited, deleted, reassigned, role or run changed).
    Assignment(String),
    /// The bound run is not live.
    NotLive(String),
}

/// The one rule both team writers run before every step of a specialist flow, against the committed team.
/// Use the flow's own version: unrelated team edits may advance the team, and a replacement can have the same TOML hash. `run_live`
/// answers whether the member's pinned run is running now (the writer's own view of its processes). The caller still checks expiry
/// against its clock, reachability, policy and reviewer independence. A stale pin needs the owner's confirmation: never substitute
/// another member by base role.
pub fn check_pins(
    team: &TeamState,
    enable: &v1::SpecialistFlowEnable,
    run_live: impl Fn(&AgentIdentity, RunId) -> bool,
) -> Result<(), PinStale> {
    // ADR-0169 Amendment D (t-11088 b3a): the flow in force of the enable's own hash, wherever it stands among the project's flows
    // (with one flow, the flow in force as before).
    let Some(s) = &enable.statement else {
        return Err(PinStale::Flow);
    };
    let Some(kept) = team
        .flows()
        .iter()
        .find(|kept| s.flow_sha256 == kept.sha256)
    else {
        return Err(PinStale::Flow);
    };
    if enable.expected_team_version.checked_add(1) != Some(s.team_version)
        || s.team_version != kept.version
        || s.flow_sha256 != kept.sha256
        || s.expires_at_ms != kept.expires_at_ms
    {
        return Err(PinStale::Flow);
    }
    if kept.statement != agora_protocol::flow::specialist_record(enable) {
        return Err(PinStale::Record);
    }
    pin_assignments(team, s, &enable.pins, run_live)
}

/// The pins half of [`check_pins`], for a writer that has not installed the flow yet (the enable itself): nonempty, each slot an agent
/// binding of `s`, each member holding exactly that specialist revision for that run in `team`, each run live.
pub fn pin_assignments(
    team: &TeamState,
    s: &v1::FlowStatement,
    pins: &[v1::SpecialistFlowBinding],
    run_live: impl Fn(&AgentIdentity, RunId) -> bool,
) -> Result<(), PinStale> {
    if pins.is_empty() {
        return Err(PinStale::NoPins);
    }
    for pin in pins {
        let slot = || pin.slot.clone();
        let Some(v1::flow_role_binding::To::Agent(wire)) = s
            .bindings
            .iter()
            .find(|b| b.slot == pin.slot)
            .and_then(|b| b.to.as_ref())
        else {
            return Err(PinStale::Slot(slot()));
        };
        let (Some(id), Some(r), Ok(run)) = (
            identity_of(wire),
            pin.role.as_ref(),
            <[u8; 16]>::try_from(pin.run_id.as_slice()),
        ) else {
            return Err(PinStale::Slot(slot()));
        };
        let run = RunId::new(run);
        let held = Assignment {
            role: revision(*r),
            run,
        };
        if !team.holds_specialist(&id, &held) {
            return Err(PinStale::Assignment(slot()));
        }
        if !run_live(&id, run) {
            return Err(PinStale::NotLive(slot()));
        }
    }
    Ok(())
}

/// [`check_pins`] without a liveness question: the flow, record and assignments only.
pub fn pins_match(team: &TeamState, enable: &v1::SpecialistFlowEnable) -> bool {
    check_pins(team, enable, |_, _| true).is_ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_core::team::{KeptFlow, TeamChange, TeamMember};
    #[test]
    fn only_the_bound_agent_and_revision_satisfy_the_pin() {
        let id = AgentIdentity {
            agent: agora_core::AgentId::new("agent"),
            node: agora_core::NodeId::new("node"),
            first_run: RunId::new([1; 16]),
        };
        let bare = |version| {
            TeamState::restore(
                version,
                [(
                    id.clone(),
                    TeamMember {
                        role: Role::Developer,
                        binding: Some(RunId::new([2; 16])),
                    },
                )],
            )
            .unwrap()
        };
        let mut team = bare(1);
        let d = v1::SpecialistDefinition {
            name: "UX".into(),
            icon: "palette".into(),
            instructions: "Check focus".into(),
            base: TeamRole::Developer as i32,
            role: None,
        };
        team.apply_specialist(1, change(Action::Create(d)).unwrap())
            .unwrap();
        let role = Revision { id: 2, revision: 2 };
        team.apply_specialist(
            2,
            Change::Assign(
                id.clone(),
                Assignment {
                    role,
                    run: RunId::new([2; 16]),
                },
            ),
        )
        .unwrap();
        let wire = catalogue("p", &team);
        assert!(restore("other", bare(3), wire.clone()).is_none());
        assert!(restore("p", bare(4), wire.clone()).is_none());
        assert_eq!(restore("p", bare(3), wire.clone()).unwrap(), team);
        // ADR-0189: stored under a moved repository's old id, it is the project's under the new one; never another repository's.
        let root = "0123456789abcdef0123456789abcdef01234567";
        let at = |id: &str| catalogue(id, &team);
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        assert_eq!(restore(&new, bare(3), at(&old)).unwrap(), team);
        for other in [
            format!("github.com/ersinkoc/agora#{}", "1".repeat(40)),
            format!("github.com/ersinkoc/agora2#{root}"),
            format!("github.com/agorawing/other#{root}"),
        ] {
            assert!(restore(&new, bare(3), at(&other)).is_none(), "{other}");
            assert!(restore(&other, bare(3), at(&new)).is_none(), "{other}");
        }
        let mut enable = v1::SpecialistFlowEnable {
            statement: Some(v1::FlowStatement {
                team_version: 4,
                signature: vec![7; 64],
                flow_sha256: vec![7; 32],
                expires_at_ms: 1000,
                bindings: vec![v1::FlowRoleBinding {
                    slot: "design".into(),
                    to: Some(v1::flow_role_binding::To::Agent(
                        wire.assignments[0].agent.clone().unwrap(),
                    )),
                }],
                ..Default::default()
            }),
            pins: vec![v1::SpecialistFlowBinding {
                slot: "design".into(),
                role: Some(wire_revision(role)),
                run_id: vec![2; 16],
            }],
            expected_team_version: 3,
        };
        assert!(!pins_match(&team, &enable));
        let install = |team: &mut TeamState, version, signed: &v1::SpecialistFlowEnable| {
            let flow = KeptFlow {
                version,
                sha256: [7; 32],
                expires_at_ms: 1000,
                statement: agora_protocol::flow::specialist_record(signed),
            };
            team.apply(team.version(), &TeamChange::FlowSet { flow })
                .unwrap();
        };
        install(&mut team, 4, &enable);
        assert!(pins_match(&team, &enable));
        let mut competing = enable.clone();
        let other_statement = competing.statement.as_mut().unwrap();
        other_statement.bindings.push(v1::FlowRoleBinding {
            slot: "review".into(),
            to: Some(v1::flow_role_binding::To::Role(TeamRole::Reviewer as i32)),
        });
        other_statement.signature = vec![8; 64];
        assert!(
            !pins_match(&team, &competing),
            "runtime accepted a competing binding"
        );
        // A later team's signed enable must not run on an older snapshot,
        // even if the same specialist is present at the same revision.
        let mut future = enable.clone();
        future.expected_team_version = 4;
        future.statement.as_mut().unwrap().team_version = 5;
        assert!(
            !pins_match(&team, &future),
            "runtime accepted a pin ahead of the team snapshot"
        );
        let mut replaced = team.clone();
        install(&mut replaced, 5, &future);
        assert!(!pins_match(&replaced, &enable));
        assert!(pins_match(&replaced, &future));
        let mut wrong_hash = enable.clone();
        wrong_hash.statement.as_mut().unwrap().flow_sha256[0] ^= 1;
        assert!(!pins_match(&team, &wrong_hash));
        let mut wrong_expiry = enable.clone();
        wrong_expiry.statement.as_mut().unwrap().expires_at_ms += 1;
        assert!(!pins_match(&team, &wrong_expiry));
        let mut wrong_version = enable.clone();
        wrong_version.expected_team_version = u64::MAX;
        assert!(!pins_match(&team, &wrong_version));
        enable.pins[0].run_id[0] = 3;
        assert!(!pins_match(&team, &enable));
        enable.pins[0].run_id[0] = 2;
        let mut other = team.definition(role).unwrap().clone();
        other.name = "Accessibility".into();
        team.apply_specialist(4, Change::Create(other.clone()))
            .unwrap();
        assert!(pins_match(&team, &enable));
        let mut edited = team.clone();
        other.name = "Updated UX".into();
        edited
            .apply_specialist(5, Change::Edit(role, other))
            .unwrap();
        edited
            .apply_specialist(
                6,
                Change::Assign(
                    id,
                    Assignment {
                        role: Revision { id: 2, revision: 6 },
                        run: RunId::new([2; 16]),
                    },
                ),
            )
            .unwrap();
        assert!(!pins_match(&edited, &enable));
        team.apply_specialist(5, Change::Delete(role)).unwrap();
        assert!(!pins_match(&team, &enable));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pin_vectors {
    //! t-8305 (ADR-0185 step 02): the vectors both writers' step checks must agree on.
    use super::*;
    use agora_core::team::{KeptFlow, TeamChange, TeamMember};

    fn who(n: &str) -> AgentIdentity {
        AgentIdentity {
            agent: agora_core::AgentId::new(n),
            node: agora_core::NodeId::new("node"),
            first_run: RunId::new([1; 16]),
        }
    }

    fn def(name: &str) -> v1::SpecialistDefinition {
        v1::SpecialistDefinition {
            name: name.into(),
            icon: "palette".into(),
            instructions: "Check it".into(),
            base: TeamRole::Developer as i32,
            role: None,
        }
    }

    struct Setup {
        /// The team before any flow is installed.
        before: TeamState,
        team: TeamState,
        enable: v1::SpecialistFlowEnable,
        ux: Revision,
        a11y: Revision,
    }

    /// Two developers, two specialists on the same base role, one pinned slot each, flow installed at the team's version.
    fn setup() -> Setup {
        let members = [("ann", 2u8), ("bob", 3u8)].map(|(n, r)| {
            (
                who(n),
                TeamMember {
                    role: Role::Developer,
                    binding: Some(RunId::new([r; 16])),
                },
            )
        });
        let mut team = TeamState::restore(1, members).unwrap();
        team.apply_specialist(1, change(Action::Create(def("UX"))).unwrap())
            .unwrap();
        team.apply_specialist(2, change(Action::Create(def("Accessibility"))).unwrap())
            .unwrap();
        let ux = Revision { id: 2, revision: 2 };
        let a11y = Revision { id: 3, revision: 3 };
        for (v, n, r, run) in [(3, "ann", ux, 2u8), (4, "bob", a11y, 3u8)] {
            team.apply_specialist(
                v,
                Change::Assign(
                    who(n),
                    Assignment {
                        role: r,
                        run: RunId::new([run; 16]),
                    },
                ),
            )
            .unwrap();
        }
        let agent = |n: &str| {
            let c = catalogue("p", &team);
            c.assignments
                .iter()
                .find(|a| a.agent.as_ref().is_some_and(|w| w.agent_id == n))
                .and_then(|a| a.agent.clone())
                .unwrap()
        };
        let enable = v1::SpecialistFlowEnable {
            statement: Some(v1::FlowStatement {
                team_version: 6,
                signature: vec![7; 64],
                flow_sha256: vec![7; 32],
                expires_at_ms: 1000,
                bindings: vec![
                    v1::FlowRoleBinding {
                        slot: "design".into(),
                        to: Some(v1::flow_role_binding::To::Agent(agent("ann"))),
                    },
                    v1::FlowRoleBinding {
                        slot: "review".into(),
                        to: Some(v1::flow_role_binding::To::Agent(agent("bob"))),
                    },
                ],
                ..Default::default()
            }),
            pins: vec![
                v1::SpecialistFlowBinding {
                    slot: "design".into(),
                    role: Some(wire_revision(ux)),
                    run_id: vec![2; 16],
                },
                v1::SpecialistFlowBinding {
                    slot: "review".into(),
                    role: Some(wire_revision(a11y)),
                    run_id: vec![3; 16],
                },
            ],
            expected_team_version: 5,
        };
        let before = team.clone();
        install(&mut team, 6, &enable);
        Setup {
            before,
            team,
            enable,
            ux,
            a11y,
        }
    }

    fn install(team: &mut TeamState, version: u64, e: &v1::SpecialistFlowEnable) {
        let flow = KeptFlow {
            version,
            sha256: [7; 32],
            expires_at_ms: 1000,
            statement: agora_protocol::flow::specialist_record(e),
        };
        team.apply(team.version(), &TeamChange::FlowSet { flow })
            .unwrap();
    }

    fn live(_: &AgentIdentity, _: RunId) -> bool {
        true
    }

    #[test]
    fn the_installed_flow_with_its_assignments_and_live_runs_passes() {
        let s = setup();
        assert_eq!(check_pins(&s.team, &s.enable, live), Ok(()));
        assert!(pins_match(&s.team, &s.enable));
    }

    #[test]
    fn a_pin_must_name_the_assigned_specialist_not_another_with_the_same_base_role() {
        let mut s = setup();
        s.enable.pins[0].role = Some(wire_revision(s.a11y));
        assert_eq!(
            check_pins(&s.team, &s.enable, live),
            Err(PinStale::Record),
            "a changed pin is not the record that was signed and installed"
        );
        // The record is installed with the swapped pin too: the assignment still says UX.
        let mut team = s.before.clone();
        install(&mut team, 6, &s.enable);
        assert_eq!(
            check_pins(&team, &s.enable, live),
            Err(PinStale::Assignment("design".into()))
        );
    }

    #[test]
    fn an_edit_a_deletion_or_a_run_change_stales_only_the_pin_it_touches() {
        let s = setup();
        let mut edited = s.team.clone();
        let mut d = edited.definition(s.ux).unwrap().clone();
        d.instructions = "Check more".into();
        edited
            .apply_specialist(edited.version(), Change::Edit(s.ux, d))
            .unwrap();
        assert_eq!(
            check_pins(&edited, &s.enable, live),
            Err(PinStale::Assignment("design".into())),
            "an edit clears the assignment to the old revision"
        );
        let mut deleted = s.team.clone();
        deleted
            .apply_specialist(deleted.version(), Change::Delete(s.a11y))
            .unwrap();
        assert_eq!(
            check_pins(&deleted, &s.enable, live),
            Err(PinStale::Assignment("review".into()))
        );
        let bob_stopped = |_: &AgentIdentity, run: RunId| run != RunId::new([3; 16]);
        assert_eq!(
            check_pins(&s.team, &s.enable, bob_stopped),
            Err(PinStale::NotLive("review".into())),
            "a stopped run is a stale pin, never another member"
        );
    }

    #[test]
    fn an_unrelated_team_edit_keeps_the_pins_and_a_reused_toml_does_not() {
        let s = setup();
        let mut later = s.team.clone();
        later
            .apply_specialist(
                later.version(),
                change(Action::Create(def("Docs"))).unwrap(),
            )
            .unwrap();
        assert!(later.version() > s.team.version());
        assert_eq!(check_pins(&later, &s.enable, live), Ok(()));
        // The same TOML (same hash and expiry) replaced at a later team version, with a fresh signed record: old pins are stale.
        let mut replaced = later.clone();
        let mut again = s.enable.clone();
        again.expected_team_version = later.version();
        again.statement.as_mut().unwrap().team_version = later.version() + 1;
        again.statement.as_mut().unwrap().signature = vec![9; 64];
        install(&mut replaced, later.version() + 1, &again);
        assert_eq!(check_pins(&replaced, &s.enable, live), Err(PinStale::Flow));
        assert_eq!(check_pins(&replaced, &again, live), Ok(()));
    }

    #[test]
    fn a_pin_without_its_slot_or_a_flow_without_pins_is_refused_by_name() {
        let s = setup();
        let mut no_slot = s.enable.clone();
        no_slot.pins[1].slot = "ghost".into();
        let mut team = s.before.clone();
        install(&mut team, 6, &no_slot);
        assert_eq!(
            check_pins(&team, &no_slot, live),
            Err(PinStale::Slot("ghost".into()))
        );
        let mut unpinned = s.enable.clone();
        unpinned.pins.clear();
        let mut team = s.before.clone();
        install(&mut team, 6, &unpinned);
        assert_eq!(check_pins(&team, &unpinned, live), Err(PinStale::NoPins));
        assert_eq!(
            check_pins(&s.team, &unpinned, live),
            Err(PinStale::Record),
            "pins stripped from the signed enable are not the installed record"
        );
        let bare = TeamState::restore(1, []).unwrap();
        assert_eq!(
            check_pins(&bare, &setup().enable, live),
            Err(PinStale::Flow)
        );
    }
}
