//! ADR-0155 (t-2125 slice 2b-2b): the hub's copy of each node-local board's team, from its writer's `TeamChanged` statements.
//!
//! The session keeps a node's `TeamChanged` with its body only on a link that agreed `team.v1` and only when it names that node as the
//! board's writer; this projection then takes it by the rules of `docs/specs/protocol.md` "Project teams": a full statement replaces
//! the copy at its version (the version held too; a lower one is dropped), a delta applies only at the held version + 1 (any other is
//! dropped, and the writer's next full statement repairs the copy). A statement that breaks a rule of the team (a member of another
//! machine, a malformed identity, two leaders, more members than a team holds) is dropped whole.
//!
//! ADR-0155 slice 2 (t-2128 S7a): the copy keeps the grant in force as its writer stated it (`TeamChanged.grant`, `grant_ended`): a
//! full statement says the grant in force, a delta the grant issued or renewed at its version or the end of the one held. A grant that
//! does not name the copy's leader bound to its run, at or before the copy's version, is not kept. It is the owner's alone: the
//! snapshot shows it to the owner's full window only (`server::client`), and a scoped cut never holds it (`Scope::filter_view`).

use std::collections::BTreeMap;
use std::sync::Arc;

use agora_protocol::v1::{
    ProjectTeam, TeamAgentIdentity, TeamChanged, TeamGrant, TeamMember, TeamRole,
};

use super::View;

/// The most members one team holds (the writer's own cap, `agora_mesh::broker::team::MAX_MEMBERS`).
pub(crate) const MAX_MEMBERS: usize = 256;

/// One member's identity as the hub keys it: (node, agent, first run).
type Identity = (String, String, [u8; 16]);

/// One member's role (a `TeamRole` other than unspecified) and the run bound to it, if any.
type Row = (i32, Option<[u8; 16]>);

/// A node-local board's team as its writer last stated it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TeamView {
    pub version: u64,
    /// Each member's role (a `TeamRole` other than unspecified) and the run bound to it, if any.
    pub members: BTreeMap<Identity, Row>,
    /// t-2128 S7a: the leader's grant in force as the writer stated it, if any (the owner's alone).
    pub grant: Option<Box<TeamGrant>>,
}

impl TeamView {
    /// The member `agent` of `node` is: matched on its first run when known, else on the live run bound to it.
    pub(crate) fn member_of(
        &self,
        node: &str,
        agent: &str,
        first_run: Option<[u8; 16]>,
        run: Option<[u8; 16]>,
    ) -> Option<i32> {
        match first_run {
            Some(first) => self
                .members
                .get(&(node.to_string(), agent.to_string(), first))
                .map(|(role, _)| *role),
            None => {
                let run = run?;
                self.members
                    .iter()
                    .find(|((n, a, _), (_, bound))| n == node && a == agent && *bound == Some(run))
                    .map(|(_, (role, _))| *role)
            }
        }
    }

    /// The team as the protocol carries it (`Snapshot.team`).
    pub(crate) fn wire(&self, writer: &str, project: &str) -> ProjectTeam {
        ProjectTeam {
            // t-2128 S7a: the grant in force; the caller clears it for any window but the owner's full one.
            grant: self.grant.clone(),
            // ADR-0174: filled from the hub's refusal events (hub step).
            refused_by: Vec::new(),
            project_id: project.to_string(),
            local_board_node_id: writer.to_string(),
            team_version: self.version,
            members: self
                .members
                .iter()
                .map(|((node, agent, first), (role, bound))| TeamMember {
                    agent: Some(TeamAgentIdentity {
                        node_id: node.clone(),
                        agent_id: agent.clone(),
                        first_run_id: first.to_vec(),
                    }),
                    role: *role,
                    bound_run_id: bound.map(|r| r.to_vec()).unwrap_or_default(),
                })
                .collect(),
        }
    }
}

/// `writer` empty: the hub's shared board, whose members may be on any machine (t-2931 slice 3c).
fn identity(writer: &str, wire: Option<&TeamAgentIdentity>) -> Option<Identity> {
    let wire = wire?;
    let first: [u8; 16] = wire.first_run_id.as_slice().try_into().ok()?;
    (!wire.node_id.is_empty()
        && (writer.is_empty() || wire.node_id == writer)
        && super::plain_agent_id(&wire.agent_id))
    .then(|| (wire.node_id.clone(), wire.agent_id.clone(), first))
}

fn member(writer: &str, wire: &TeamMember) -> Option<(Identity, Row)> {
    let identity = identity(writer, wire.agent.as_ref())?;
    let role = TeamRole::try_from(wire.role).ok()?;
    if role == TeamRole::Unspecified {
        return None;
    }
    let bound = match wire.bound_run_id.len() {
        0 => None,
        _ => Some(wire.bound_run_id.as_slice().try_into().ok()?),
    };
    Some((identity, (wire.role, bound)))
}

/// The rules a statement keeps whatever team the hub holds (agora-ac's F1 on 2b-2b): the session keeps a statement whole only when it
/// keeps them, so one that breaks them never reaches a window or a standby. Two leaders after a delta depends on the held team and is
/// [`next`]'s to refuse.
pub(crate) fn valid_team_change(writer: &str, change: &TeamChanged) -> bool {
    change.local_board_node_id == writer
        && !change.project_id.is_empty()
        && change.team_version > 0
        && change.upserted.len() <= MAX_MEMBERS
        && change.removed.len() <= MAX_MEMBERS
        && (!change.full || change.removed.is_empty())
        && change.upserted.iter().all(|m| member(writer, m).is_some())
        && change
            .removed
            .iter()
            .all(|i| identity(writer, Some(i)).is_some())
        && change
            .upserted
            .iter()
            .filter(|m| m.role == TeamRole::Leader as i32)
            .count()
            <= 1
}

/// `change` applied to `held` by the rules above, or `None` when it is dropped.
fn next(writer: &str, held: Option<&TeamView>, change: &TeamChanged) -> Option<TeamView> {
    let held_version = held.map_or(0, |t| t.version);
    if change.team_version == 0 || change.upserted.len() > MAX_MEMBERS {
        return None;
    }
    let mut team = if change.full {
        if change.team_version < held_version || !change.removed.is_empty() {
            return None;
        }
        TeamView::default()
    } else {
        if change.team_version != held_version.checked_add(1)? {
            return None;
        }
        held.cloned().unwrap_or_default()
    };
    for removed in &change.removed {
        team.members.remove(&identity(writer, Some(removed))?);
    }
    for upserted in &change.upserted {
        let (identity, row) = member(writer, upserted)?;
        team.members.insert(identity, row);
    }
    let leaders = team
        .members
        .values()
        .filter(|(role, _)| *role == TeamRole::Leader as i32)
        .count();
    if leaders > 1 || team.members.len() > MAX_MEMBERS {
        return None;
    }
    team.version = change.team_version;
    if change.full {
        team.grant = change.grant.clone();
    } else {
        if change.grant_ended {
            team.grant = None;
        }
        if change.grant.is_some() {
            team.grant = change.grant.clone();
        }
    }
    // A grant holds only while its leader leads, bound to its run (`TeamState::holds`), made at or before this version; one that does
    // not is not kept, the statement taken.
    if team.grant.as_ref().is_some_and(|g| !grant_holds(&team, g)) {
        team.grant = None;
    }
    Some(team)
}

fn grant_holds(team: &TeamView, grant: &TeamGrant) -> bool {
    let Some(leader) = grant.leader.as_ref() else {
        return false;
    };
    let Ok(first) = <[u8; 16]>::try_from(leader.first_run_id.as_slice()) else {
        return false;
    };
    let bound = <[u8; 16]>::try_from(grant.bound_run_id.as_slice()).ok();
    grant.team_version > 0
        && grant.team_version <= team.version
        && !grant.actions.is_empty()
        && bound.is_some()
        && team
            .members
            .get(&(leader.node_id.clone(), leader.agent_id.clone(), first))
            .is_some_and(|(role, run)| *role == TeamRole::Leader as i32 && *run == bound)
}

/// Takes `change` from `producer` into the view's teams: a node's statement of its own board's team (the session checked that it
/// names its producer as the writer), or the hub's statement of its shared board's team (no writer; t-2931 slice 3c). The hub's
/// restatement of a node's team names that node and is not taken (the hub is never a writer).
pub(super) fn apply(view: &mut View, producer: &str, change: &TeamChanged) {
    let shared = producer == crate::ca::RESERVED_HUB_ID && change.local_board_node_id.is_empty();
    let writer = if shared { "" } else { producer };
    if change.local_board_node_id != writer || change.project_id.is_empty() {
        return;
    }
    let project = agora_core::fold_project_id(&change.project_id).into_owned();
    // t-2931 slice 3d-2: a machine that handed its board of the project to the hub (its local board `Promoted`, which is final)
    // writes no team of it any more: a statement it still sends cannot move the copy, at any version. Another machine's own team of
    // the project is not touched.
    if !shared && handed_over(view, writer, &project) {
        return;
    }
    let key = (writer.to_string(), project);
    let held = view.teams.get(&key).map(Arc::as_ref);
    if let Some(team) = next(writer, held, change) {
        Arc::make_mut(&mut view.teams).insert(key, Arc::new(team));
    }
}

/// t-2931 slice 3d-2: whether machine `writer` handed its board of `project` to the hub (`LocalTaskBoardState::Promoted`, final), so
/// its own statements of that project's team are not taken nor shown.
/// t-6375 (RM-66): whether `writer` (any machine, when empty) keeps a node-local board of `project` it has not handed to this hub. Such
/// a machine writes the project's team, and the view shows its copy (not [`handed_over`]), so the owner's change to that team goes to
/// it, even when this hub has a board of the project too (a Review turned on with `agora hub task-review enable`, or a project shared
/// before): [`crate::hub::Hub::shared_team_command`] leaves it alone.
pub(crate) fn kept_by_a_machine(view: &View, writer: &str, project: &str) -> bool {
    let project = agora_core::fold_project_id(project);
    view.local_boards.iter().any(|((w, p), board)| {
        p.as_str() == project.as_ref()
            && (writer.is_empty() || w == writer)
            && board.state != agora_protocol::v1::LocalTaskBoardState::Promoted
    })
}

pub(crate) fn handed_over(view: &View, writer: &str, project: &str) -> bool {
    let project = agora_core::fold_project_id(project);
    view.local_boards
        .get(&(writer.to_owned(), project.into_owned()))
        .is_some_and(|board| board.state == agora_protocol::v1::LocalTaskBoardState::Promoted)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn who(node: &str, agent: &str, first: u8) -> TeamAgentIdentity {
        TeamAgentIdentity {
            node_id: node.into(),
            agent_id: agent.into(),
            first_run_id: vec![first; 16],
        }
    }

    fn row(node: &str, agent: &str, first: u8, role: TeamRole, bound: &[u8]) -> TeamMember {
        TeamMember {
            agent: Some(who(node, agent, first)),
            role: role as i32,
            bound_run_id: bound.to_vec(),
        }
    }

    fn change(
        version: u64,
        full: bool,
        upserted: Vec<TeamMember>,
        removed: Vec<TeamAgentIdentity>,
    ) -> TeamChanged {
        TeamChanged {
            project_id: "p".into(),
            local_board_node_id: "n1".into(),
            team_version: version,
            upserted,
            removed,
            full,
            ..Default::default()
        }
    }

    fn team(view: &View) -> Option<(u64, Vec<String>)> {
        view.teams
            .get(&("n1".to_string(), "p".to_string()))
            .map(|t| {
                (
                    t.version,
                    t.members
                        .keys()
                        .map(|(_, agent, _)| agent.clone())
                        .collect(),
                )
            })
    }

    /// A grant for n1/a (first run 1) bound to `bound`, made at `version`.
    fn signed(version: u64, bound: u8) -> TeamGrant {
        TeamGrant {
            project_id: "p".into(),
            leader: Some(who("n1", "a", 1)),
            bound_run_id: vec![bound; 16],
            team_version: version,
            actions: vec!["give".into()],
            signature: vec![9; 64],
            ..Default::default()
        }
    }

    fn grant_version(v: &View) -> Option<u64> {
        v.teams
            .get(&("n1".to_string(), "p".to_string()))
            .and_then(|t| t.grant.as_ref())
            .map(|g| g.team_version)
    }

    /// t-2128 S7a: the copy keeps the grant its writer stated: issued or renewed by a delta, ended by `grant_ended`, said whole by a full
    /// statement; one that does not name the copy's leader bound to its run, or names a later version, is not kept. The wire carries it.
    #[test]
    fn the_copy_keeps_the_grant_its_writer_stated() {
        let mut v = View::default();
        let lead = row("n1", "a", 1, TeamRole::Leader, &[7; 16]);
        let dev = row("n1", "b", 2, TeamRole::Developer, &[]);
        apply(&mut v, "n1", &change(1, false, vec![lead.clone()], vec![]));
        let with = |mut c: TeamChanged, g: Option<TeamGrant>, ended: bool| {
            c.grant = g.map(Box::new);
            c.grant_ended = ended;
            c
        };
        apply(
            &mut v,
            "n1",
            &with(change(2, false, vec![], vec![]), Some(signed(2, 7)), false),
        );
        assert_eq!(grant_version(&v), Some(2));
        // A change elsewhere keeps it; a renewal replaces it.
        apply(&mut v, "n1", &change(3, false, vec![dev.clone()], vec![]));
        assert_eq!(grant_version(&v), Some(2));
        apply(
            &mut v,
            "n1",
            &with(change(4, false, vec![], vec![]), Some(signed(4, 7)), false),
        );
        assert_eq!(grant_version(&v), Some(4));
        let t = v.teams.get(&("n1".to_string(), "p".to_string())).unwrap();
        assert_eq!(t.wire("n1", "p").grant.as_deref(), Some(&signed(4, 7)));
        apply(
            &mut v,
            "n1",
            &with(change(5, false, vec![], vec![]), None, true),
        );
        assert_eq!(grant_version(&v), None);
        // A grant for another run, or made after its statement's version, is not kept; the statement is.
        apply(
            &mut v,
            "n1",
            &with(change(6, false, vec![], vec![]), Some(signed(6, 8)), false),
        );
        assert_eq!((team(&v).unwrap().0, grant_version(&v)), (6, None));
        apply(
            &mut v,
            "n1",
            &with(change(7, false, vec![], vec![]), Some(signed(8, 7)), false),
        );
        assert_eq!((team(&v).unwrap().0, grant_version(&v)), (7, None));
        // A full statement says the grant in force, or none.
        apply(
            &mut v,
            "n1",
            &with(
                change(8, true, vec![lead.clone(), dev.clone()], vec![]),
                Some(signed(6, 7)),
                false,
            ),
        );
        assert_eq!(grant_version(&v), Some(6));
        apply(
            &mut v,
            "n1",
            &with(
                change(8, true, vec![lead.clone(), dev.clone()], vec![]),
                None,
                false,
            ),
        );
        assert_eq!(grant_version(&v), None);
        // A delta that moves the leader without saying the end does not keep the grant.
        apply(
            &mut v,
            "n1",
            &with(change(9, false, vec![], vec![]), Some(signed(9, 7)), false),
        );
        assert_eq!(grant_version(&v), Some(9));
        apply(
            &mut v,
            "n1",
            &change(10, false, vec![], vec![who("n1", "a", 1)]),
        );
        assert_eq!(grant_version(&v), None);
    }

    /// Deltas apply only at the next version; a full statement replaces the copy at its version or a later one, never an earlier.
    #[test]
    fn deltas_apply_at_the_next_version_and_a_full_statement_replaces() {
        let mut v = View::default();
        let lead = row("n1", "a", 1, TeamRole::Leader, &[7; 16]);
        let dev = row("n1", "b", 2, TeamRole::Developer, &[]);
        apply(&mut v, "n1", &change(2, false, vec![lead.clone()], vec![]));
        assert_eq!(team(&v), None, "a first delta must be version 1");
        apply(&mut v, "n1", &change(1, false, vec![lead.clone()], vec![]));
        apply(&mut v, "n1", &change(2, false, vec![dev.clone()], vec![]));
        assert_eq!(team(&v), Some((2, vec!["a".into(), "b".into()])));
        apply(
            &mut v,
            "n1",
            &change(4, false, vec![], vec![who("n1", "a", 1)]),
        );
        assert_eq!(
            team(&v),
            Some((2, vec!["a".into(), "b".into()])),
            "a skipped version"
        );
        // The writer's full statement repairs it, at a later version or the same one (another history after a takeover).
        apply(&mut v, "n1", &change(4, true, vec![dev.clone()], vec![]));
        assert_eq!(team(&v), Some((4, vec!["b".into()])));
        apply(
            &mut v,
            "n1",
            &change(4, true, vec![lead.clone(), dev.clone()], vec![]),
        );
        assert_eq!(team(&v), Some((4, vec!["a".into(), "b".into()])));
        apply(&mut v, "n1", &change(3, true, vec![dev.clone()], vec![]));
        assert_eq!(team(&v).unwrap().0, 4, "an older full statement");
        apply(
            &mut v,
            "n1",
            &change(5, false, vec![], vec![who("n1", "a", 1)]),
        );
        assert_eq!(team(&v), Some((5, vec!["b".into()])));
        let t = v.teams.get(&("n1".to_string(), "p".to_string())).unwrap();
        assert_eq!(
            t.member_of("n1", "b", Some([2; 16]), None),
            Some(TeamRole::Developer as i32)
        );
        assert_eq!(
            t.member_of("n1", "b", Some([3; 16]), None),
            None,
            "another agent under the id"
        );
        assert_eq!(t.wire("n1", "p").members.len(), 1);
    }

    /// A statement that breaks a rule of the team is dropped whole (and the session does not keep it: `valid_team_change`); one naming
    /// another writer is not taken.
    #[test]
    fn a_statement_that_breaks_the_teams_rules_is_dropped_whole() {
        let mut v = View::default();
        let lead = |agent: &str, first: u8| row("n1", agent, first, TeamRole::Leader, &[]);
        for bad in [
            change(
                1,
                false,
                vec![row("n2", "a", 1, TeamRole::Developer, &[])],
                vec![],
            ),
            change(
                1,
                false,
                vec![row("n1", "a", 1, TeamRole::Unspecified, &[])],
                vec![],
            ),
            change(
                1,
                false,
                vec![row("n1", "a", 1, TeamRole::Developer, &[1; 15])],
                vec![],
            ),
            change(
                1,
                false,
                vec![row("n1", "a/b", 1, TeamRole::Developer, &[])],
                vec![],
            ),
            change(1, false, vec![lead("a", 1), lead("b", 2)], vec![]),
            change(1, true, vec![lead("a", 1)], vec![who("n1", "b", 2)]),
            change(0, true, vec![lead("a", 1)], vec![]),
            TeamChanged {
                local_board_node_id: "n2".into(),
                ..change(1, true, vec![lead("a", 1)], vec![])
            },
        ] {
            assert!(!valid_team_change("n1", &bad), "{bad:?}");
            apply(&mut v, "n1", &bad);
            assert_eq!(team(&v), None, "{bad:?}");
        }
        let many = (0..=MAX_MEMBERS)
            .map(|i| row("n1", &format!("a{i}"), 1, TeamRole::Developer, &[]))
            .collect();
        let many = change(1, true, many, vec![]);
        assert!(!valid_team_change("n1", &many));
        apply(&mut v, "n1", &many);
        assert_eq!(team(&v), None, "more members than a team holds");
        // Two leaders after a delta depend on the held team: a statement the session keeps, the projection drops.
        apply(&mut v, "n1", &change(1, false, vec![lead("a", 1)], vec![]));
        let second = change(2, false, vec![lead("b", 2)], vec![]);
        assert!(valid_team_change("n1", &second));
        apply(&mut v, "n1", &second);
        assert_eq!(team(&v), Some((1, vec!["a".into()])));
    }

    /// t-2931 slice 3c: the hub's statement of its shared board's team (no writer) is kept under no writer, with members of any
    /// machine; a node cannot state one, and the hub's restatement of a node's team is not taken.
    #[test]
    fn the_hubs_statement_of_a_shared_team_is_kept_without_a_writer() {
        let mut v = View::default();
        let shared = |version: u64, upserted: Vec<TeamMember>| TeamChanged {
            local_board_node_id: String::new(),
            ..change(version, false, upserted, vec![])
        };
        let members = vec![
            row("n1", "a", 1, TeamRole::Leader, &[]),
            row("n2", "b", 2, TeamRole::Reviewer, &[]),
        ];
        apply(&mut v, "n1", &shared(1, members.clone()));
        assert!(v.teams.is_empty(), "a node states no shared team");
        apply(
            &mut v,
            crate::ca::RESERVED_HUB_ID,
            &change(1, true, members.clone(), vec![]),
        );
        assert!(v.teams.is_empty(), "the hub's restatement of n1's team");
        apply(&mut v, crate::ca::RESERVED_HUB_ID, &shared(1, members));
        let t = v.teams.get(&(String::new(), "p".to_string())).unwrap();
        assert_eq!((t.version, t.members.len()), (1, 2));
        assert_eq!(t.wire("", "p").local_board_node_id, "");
    }

    /// t-2931 slice 3d-2 (agora-ac's F1): the hub's shared team does not hide any machine's own team; a machine that handed its
    /// board of the project to the hub (`Promoted`) loses its team from the copy, and a later statement of it is not taken, at any
    /// version, while another machine of the project still writing its own local team keeps it.
    #[test]
    fn only_the_machine_that_handed_over_loses_its_team_and_its_later_statements() {
        use agora_protocol::v1::{event::Body, Event, LocalTaskBoardChanged, LocalTaskBoardState};
        let mut v = View::default();
        for writer in ["n1", "n2"] {
            v.checkouts
                .insert(writer.into(), (writer.into(), "p".into(), "/proj".into()));
        }
        let lead = |node: &str| row(node, "a", 1, TeamRole::Leader, &[]);
        let own = |node: &str, version: u64| TeamChanged {
            local_board_node_id: node.into(),
            ..change(version, true, vec![lead(node)], vec![])
        };
        apply(&mut v, "n1", &own("n1", 1));
        apply(&mut v, "n2", &own("n2", 1));
        let installed = TeamChanged {
            local_board_node_id: String::new(),
            ..change(1, true, vec![lead("n1")], vec![])
        };
        apply(&mut v, crate::ca::RESERVED_HUB_ID, &installed);
        let key = |w: &str| (w.to_string(), "p".to_string());
        assert!(v.teams.contains_key(&key("n1")) && v.teams.contains_key(&key("n2")));
        assert!(!handed_over(&v, "n1", "p"));
        v.apply(&Event {
            producer_id: "n1".into(),
            seq: 1,
            body: Some(Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
                team_only: false,
                project_id: "p".into(),
                revision: 1,
                state: LocalTaskBoardState::Promoted as i32,
                task: None,
            })),
            ..Default::default()
        });
        assert!(handed_over(&v, "n1", "p"));
        assert!(
            !v.teams.contains_key(&key("n1")),
            "its team went with its board"
        );
        // A full statement, which a machine with no team held here would otherwise have taken.
        apply(&mut v, "n1", &own("n1", 2));
        assert!(
            !v.teams.contains_key(&key("n1")),
            "a handed-over machine's statement"
        );
        apply(
            &mut v,
            "n2",
            &TeamChanged {
                local_board_node_id: "n2".into(),
                ..change(
                    2,
                    false,
                    vec![row("n2", "b", 2, TeamRole::Developer, &[])],
                    vec![],
                )
            },
        );
        assert_eq!(
            v.teams[&key("n2")].version,
            2,
            "another machine still writes its own"
        );
        assert_eq!(v.teams[&(String::new(), "p".to_string())].version, 1);
    }
}
