//! ADR-0155 (t-2125 slice 2): the owner's `TeamRoleSet` and `TeamUnbind` for a project this node alone writes.
//!
//! The node vouches only for its own facts: the identity must name this node, a role is given only to the agent the ledger shows with
//! that first run, and a run is bound only when the supervisor runs it for that agent now. A command's body never proves a run. The
//! board's writer ([`crate::mesh_server::MeshServer::change_team`]) then judges the change against the team's version.

use super::actions::{capability_missing, invalid};
use super::*;
use crate::mesh_server::team_writer::{identity_of, role_of, run_of};
use crate::mesh_server::{TeamCommand, TeamRequest};
use agora_core::team::AgentIdentity;
use agora_mesh::broker::team::ProvenRun;
use v1::command_ok::Result as Ok_;

pub(super) fn team_command(ctx: &ControlContext, cmd: &Cmd) -> Result<v1::CommandOk, Error> {
    team_command_with(ctx, cmd, |agent| ctx.sup().live_run_id(agent))
}

/// [`team_command`] with `live` saying which run the supervisor runs for an agent now (a test names it).
fn team_command_with(
    ctx: &ControlContext,
    cmd: &Cmd,
    live: impl Fn(&AgentId) -> Option<[u8; 16]>,
) -> Result<v1::CommandOk, Error> {
    let mesh = ctx
        .mesh
        .as_ref()
        .filter(|mesh| mesh.team_writer())
        .ok_or_else(|| capability_missing(agora_protocol::handshake::TEAM_V1))?;
    let request = match cmd {
        Cmd::TeamRoleSet(set) => role_set(ctx, set, live)?,
        Cmd::TeamUnbind(unbind) => {
            let identity = named(ctx, &unbind.project_id, unbind.agent.as_ref())?;
            let bound = run_of(&unbind.expected_bound_run_id)
                .ok_or_else(|| invalid("expected_bound_run_id"))?;
            TeamRequest {
                project: unbind.project_id.clone(),
                expected: unbind.expected_team_version,
                identity,
                command: TeamCommand::Unbind { bound },
            }
        }
        _ => return Err(invalid("command")),
    };
    let team = mesh.change_team(&request, |identity| attested(ctx, identity))?;
    Ok(v1::CommandOk {
        result: Some(Ok_::Team(team)),
    })
}

fn role_set(
    ctx: &ControlContext,
    set: &v1::TeamRoleSet,
    live: impl Fn(&AgentId) -> Option<[u8; 16]>,
) -> Result<TeamRequest, Error> {
    use v1::team_role_set::Change;
    let identity = named(ctx, &set.project_id, set.agent.as_ref())?;
    let role = match set.change {
        Some(Change::Role(value)) => Some(role_of(value).ok_or_else(|| invalid("change"))?),
        Some(Change::Clear(true)) => None,
        Some(Change::Clear(false)) | None => return Err(invalid("change")),
    };
    let command = match role {
        // Clearing names the identity the team holds; the agent may be long gone.
        None if !set.expected_run_id.is_empty() => return Err(invalid("expected_run_id")),
        None => TeamCommand::SetRole { role, run: None },
        Some(_) => {
            // A role goes only to the agent this node's ledger shows with that first run, in that project.
            let entry = ctx
                .ledger
                .as_ref()
                .and_then(|ledger| ledger.get(identity.agent.as_str()))
                .ok_or_else(|| invalid("agent"))?;
            if entry.project_id != set.project_id {
                return Err(invalid("agent"));
            }
            if entry.first_run != Some(*identity.first_run.as_bytes()) {
                return Err(invalid("first_run_id"));
            }
            let run = if set.expected_run_id.is_empty() {
                None
            } else {
                let run = run_of(&set.expected_run_id).ok_or_else(|| invalid("expected_run_id"))?;
                // The run the supervisor runs for that agent now, and nothing a command says.
                let live = live(&identity.agent);
                if entry.ended || live != Some(*run.as_bytes()) {
                    return Err(invalid("expected_run_id"));
                }
                Some(ProvenRun {
                    identity: identity.clone(),
                    run,
                })
            };
            TeamCommand::SetRole { role, run }
        }
    };
    Ok(TeamRequest {
        project: set.project_id.clone(),
        expected: set.expected_team_version,
        identity,
        command,
    })
}

/// The identity a command names: well-formed, of this node, in a project this node has.
fn named(
    ctx: &ControlContext,
    project: &str,
    agent: Option<&v1::TeamAgentIdentity>,
) -> Result<AgentIdentity, Error> {
    if !ctx.projects.iter().any(|p| p.id == project) {
        return Err(invalid("project_id"));
    }
    let wire = agent.ok_or_else(|| invalid("agent"))?;
    if wire.node_id != ctx.node_id || wire.agent_id.is_empty() {
        return Err(invalid("agent"));
    }
    identity_of(wire).ok_or_else(|| invalid("first_run_id"))
}

/// Whether the agent runs here under that identity now (its ledger entry has that first run), so a notice reaches no other agent that
/// took up its id.
fn attested(ctx: &ControlContext, identity: &AgentIdentity) -> bool {
    ctx.ledger
        .as_ref()
        .and_then(|ledger| ledger.get(identity.agent.as_str()))
        .is_some_and(|entry| entry.first_run == Some(*identity.first_run.as_bytes()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_mesh::broker::team::TEAM_NOTICE;
    use agora_mesh::broker::{AgentInfo, Limits};
    use std::collections::BTreeSet;

    const P: &str = "p";
    const RUN_A: [u8; 16] = [0xa1; 16];
    const RUN_B: [u8; 16] = [0xb1; 16];

    struct Node {
        ctx: ControlContext,
        mesh: Arc<crate::mesh_server::MeshServer>,
        ledger: Arc<crate::ledger::Ledger>,
        dir: PathBuf,
    }

    impl Drop for Node {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// A node `n` with projects `p` and `q`, a ledger and a mesh with the team writer on; agents a (first run 1) and b (first run 2)
    /// started in `p`, c (first run 3) in `q`, all registered with the broker.
    fn node(tag: &str) -> Node {
        let dir = std::env::temp_dir().join(format!("agora-team-cmd-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        let mesh = Arc::new(
            crate::mesh_server::MeshServer::new(&dir.join("m"), Limits::default()).unwrap(),
        );
        mesh.open_local_boards(&dir.join("data"), "n", &BTreeSet::new());
        mesh.set_team_writer(true);
        let ledger = Arc::new(crate::ledger::Ledger::in_memory());
        for (agent, project, first) in [("a", P, 1), ("b", P, 2), ("c", "q", 3)] {
            ledger.observe(
                &agora_protocol::v1::event::Body::AgentStarted(v1::AgentStarted {
                    agent_id: agent.into(),
                    project_id: project.into(),
                    worktree_id: format!("/wt/{agent}"),
                    kind: "fake".into(),
                    run_id: vec![first; 16],
                    ..Default::default()
                }),
                1,
            );
            mesh.mesh().lock().unwrap().register(AgentInfo {
                id: AgentId::new(agent),
                kind: "fake".into(),
                node: "n".into(),
                project: project.into(),
                label: agent.into(),
                worktree: String::new(),
                state: "idle".into(),
            });
        }
        let projects = [P, "q"]
            .into_iter()
            .map(|id| ProjectEntry {
                id: id.into(),
                name: id.into(),
                root: dir.join(id),
            })
            .collect();
        let ctx = ControlContext::new(
            Arc::new(Mutex::new(Supervisor::new(
                crate::supervisor::SupervisorConfig {
                    node: agora_core::NodeId::new("n"),
                    restart: crate::supervisor::RestartPolicy::default(),
                    terminal: crate::terminal::TerminalOptions::default(),
                    limits: crate::supervisor::NodeLimits::default(),
                },
            ))),
            projects,
            dir.join("worktrees"),
            "n".into(),
            None,
            Some(Arc::clone(&mesh)),
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        )
        .with_ledger(Arc::clone(&ledger));
        Node {
            ctx,
            mesh,
            ledger,
            dir,
        }
    }

    impl Node {
        /// Runs `cmd` while a runs `RUN_A` and b runs `RUN_B`.
        fn run(&self, cmd: Cmd) -> Result<v1::ProjectTeam, Error> {
            let live = |agent: &AgentId| match agent.as_str() {
                "a" => Some(RUN_A),
                "b" => Some(RUN_B),
                _ => None,
            };
            match team_command_with(&self.ctx, &cmd, live)?.result {
                Some(Ok_::Team(team)) => Ok(team),
                other => panic!("not a team: {other:?}"),
            }
        }

        fn store(&self) -> Option<Vec<u8>> {
            std::fs::read(self.dir.join("data").join("local-task-boards.json")).ok()
        }

        fn notices(&self, agent: &str) -> usize {
            let mesh = self.mesh.mesh();
            let mesh = mesh.lock().unwrap();
            mesh.inbox(&AgentId::new(agent), None, 100)
                .unwrap()
                .iter()
                .filter(|m| m.kind == "team" && m.body == TEAM_NOTICE)
                .count()
        }
    }

    fn who(agent: &str, first: u8) -> v1::TeamAgentIdentity {
        v1::TeamAgentIdentity {
            node_id: "n".into(),
            agent_id: agent.into(),
            first_run_id: vec![first; 16],
        }
    }

    fn set(version: u64, agent: v1::TeamAgentIdentity, run: &[u8], role: v1::TeamRole) -> Cmd {
        Cmd::TeamRoleSet(v1::TeamRoleSet {
            project_id: P.into(),
            expected_team_version: version,
            agent: Some(agent),
            expected_run_id: run.to_vec(),
            change: Some(v1::team_role_set::Change::Role(role as i32)),
        })
    }

    fn clear(version: u64, agent: v1::TeamAgentIdentity) -> Cmd {
        Cmd::TeamRoleSet(v1::TeamRoleSet {
            project_id: P.into(),
            expected_team_version: version,
            agent: Some(agent),
            expected_run_id: Vec::new(),
            change: Some(v1::team_role_set::Change::Clear(true)),
        })
    }

    fn unbind(version: u64, agent: v1::TeamAgentIdentity, bound: &[u8]) -> Cmd {
        Cmd::TeamUnbind(v1::TeamUnbind {
            project_id: P.into(),
            expected_team_version: version,
            agent: Some(agent),
            expected_bound_run_id: bound.to_vec(),
        })
    }

    /// The refusal's code and its `field` (or `project_id`).
    fn refused(r: Result<v1::ProjectTeam, Error>) -> (String, String) {
        let e = r.expect_err("refused");
        let field = ["field", "capability"]
            .iter()
            .find_map(|k| match e.params.get(*k) {
                Some(agora_protocol::ParamValue::Str(v)) => Some(v.clone()),
                _ => None,
            })
            .unwrap_or_default();
        (e.code.as_str().to_string(), field)
    }

    fn invalid(field: &str) -> (String, String) {
        ("protocol.invalid_message".into(), field.into())
    }

    #[test]
    fn with_the_writer_off_a_team_command_is_a_missing_capability_and_writes_nothing() {
        let n = node("off");
        n.mesh.set_team_writer(false);
        for cmd in [
            set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader),
            unbind(0, who("a", 1), &RUN_A),
        ] {
            assert_eq!(
                refused(n.run(cmd)),
                (
                    "protocol.capability_missing".to_string(),
                    "team.v1".to_string()
                )
            );
        }
        assert_eq!(n.store(), None);
    }

    #[test]
    fn the_first_leader_puts_the_project_on_the_board_bound_to_its_run_and_tells_it() {
        let n = node("leader");
        let team = n
            .run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        assert_eq!(
            (
                team.project_id.as_str(),
                team.local_board_node_id.as_str(),
                team.team_version
            ),
            (P, "n", 1)
        );
        assert_eq!(
            team.members,
            vec![v1::TeamMember {
                agent: Some(who("a", 1)),
                role: v1::TeamRole::Leader as i32,
                bound_run_id: RUN_A.to_vec(),
            }]
        );
        let store = String::from_utf8(n.store().expect("written before the answer")).unwrap();
        assert!(store.contains("\"leader\""), "{store}");
        assert_eq!((n.notices("a"), n.notices("b")), (1, 0));
    }

    #[test]
    fn a_refused_first_change_leaves_no_store_and_the_project_off_the_board() {
        let n = node("refused-first");
        for (cmd, field) in [
            // A leader without its run.
            (
                set(0, who("a", 1), &[], v1::TeamRole::Leader),
                "expected_run_id",
            ),
            // Against a version the team does not have.
            (
                set(1, who("a", 1), &RUN_A, v1::TeamRole::Developer),
                "team_version",
            ),
            // A role the agent does not have.
            (clear(0, who("a", 1)), "change"),
            (unbind(0, who("a", 1), &RUN_A), "expected_bound_run_id"),
        ] {
            assert_eq!(refused(n.run(cmd)), invalid(field));
        }
        assert_eq!(n.store(), None);
        assert_eq!(n.notices("a"), 0);
    }

    #[test]
    fn a_role_goes_only_to_the_agent_the_ledger_shows_with_that_first_run_and_a_run_it_runs_now() {
        let n = node("identity");
        let other_node = v1::TeamAgentIdentity {
            node_id: "m".into(),
            ..who("a", 1)
        };
        let short_first = v1::TeamAgentIdentity {
            first_run_id: vec![1; 15],
            ..who("a", 1)
        };
        for (cmd, field) in [
            (set(0, other_node, &RUN_A, v1::TeamRole::Leader), "agent"),
            // Another agent that once had the id (another first run).
            (
                set(0, who("a", 9), &RUN_A, v1::TeamRole::Leader),
                "first_run_id",
            ),
            (
                set(0, short_first, &RUN_A, v1::TeamRole::Leader),
                "first_run_id",
            ),
            // c is in another project; d is not in the ledger.
            (set(0, who("c", 3), &[], v1::TeamRole::Developer), "agent"),
            (set(0, who("d", 4), &[], v1::TeamRole::Developer), "agent"),
            // b's run, or no live run at all, is not a's.
            (
                set(0, who("a", 1), &RUN_B, v1::TeamRole::Leader),
                "expected_run_id",
            ),
            (
                set(0, who("a", 1), &[0xa1; 17], v1::TeamRole::Leader),
                "expected_run_id",
            ),
        ] {
            assert_eq!(refused(n.run(cmd)), invalid(field));
        }
        let mut unknown = set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader);
        if let Cmd::TeamRoleSet(s) = &mut unknown {
            s.project_id = "elsewhere".into();
        }
        assert_eq!(refused(n.run(unknown)), invalid("project_id"));
        assert_eq!(n.store(), None);
    }

    #[test]
    fn an_ended_agent_keeps_no_run_to_bind_but_can_still_be_given_an_unbound_role() {
        let n = node("ended");
        n.ledger.observe(
            &agora_protocol::v1::event::Body::AgentExited(v1::AgentExited {
                agent_id: "b".into(),
                ..Default::default()
            }),
            2,
        );
        assert!(n.ledger.get("b").unwrap().ended);
        assert_eq!(
            refused(n.run(set(0, who("b", 2), &RUN_B, v1::TeamRole::Developer))),
            invalid("expected_run_id")
        );
        let team = n
            .run(set(0, who("b", 2), &[], v1::TeamRole::Developer))
            .unwrap();
        assert_eq!(
            (team.team_version, team.members[0].bound_run_id.is_empty()),
            (1, true)
        );
    }

    #[test]
    fn a_change_arm_that_says_nothing_is_refused_as_the_change() {
        let n = node("arms");
        let with = |change| {
            Cmd::TeamRoleSet(v1::TeamRoleSet {
                project_id: P.into(),
                expected_team_version: 0,
                agent: Some(who("a", 1)),
                expected_run_id: RUN_A.to_vec(),
                change,
            })
        };
        use v1::team_role_set::Change;
        for change in [
            None,
            Some(Change::Clear(false)),
            Some(Change::Role(v1::TeamRole::Unspecified as i32)),
            Some(Change::Role(99)),
        ] {
            assert_eq!(refused(n.run(with(change))), invalid("change"));
        }
        // Clearing binds nothing.
        let mut clear_with_run = clear(0, who("a", 1));
        if let Cmd::TeamRoleSet(s) = &mut clear_with_run {
            s.expected_run_id = RUN_A.to_vec();
        }
        assert_eq!(refused(n.run(clear_with_run)), invalid("expected_run_id"));
        assert_eq!(n.store(), None);
    }

    #[test]
    fn versions_unbind_and_clear_follow_the_writer_and_the_version_stays_positive() {
        let n = node("versions");
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Developer))
            .unwrap();
        // Stale, unchanged, a run bound elsewhere.
        assert_eq!(
            refused(n.run(set(0, who("b", 2), &[], v1::TeamRole::Reviewer))),
            invalid("team_version")
        );
        assert_eq!(
            refused(n.run(set(1, who("a", 1), &RUN_A, v1::TeamRole::Developer))),
            invalid("change")
        );
        // Unbinding another run than the bound one; then the bound one: the role stays.
        assert_eq!(
            refused(n.run(unbind(1, who("a", 1), &RUN_B))),
            invalid("expected_bound_run_id")
        );
        let team = n.run(unbind(1, who("a", 1), &RUN_A)).unwrap();
        assert_eq!(
            (
                team.team_version,
                team.members.len(),
                team.members[0].bound_run_id.is_empty()
            ),
            (2, 1, true)
        );
        let team = n.run(clear(2, who("a", 1))).unwrap();
        assert_eq!((team.team_version, team.members.len()), (3, 0));
        assert_eq!(n.notices("a"), 3);
        // A statement against an older version stays refused after every role is cleared.
        assert_eq!(
            refused(n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))),
            invalid("team_version")
        );
    }

    #[test]
    fn a_new_leader_takes_the_old_leaders_place_and_both_are_told() {
        let n = node("new-leader");
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        let team = n
            .run(set(1, who("b", 2), &RUN_B, v1::TeamRole::Leader))
            .unwrap();
        assert_eq!(team.team_version, 2);
        assert_eq!(team.members.len(), 1);
        assert_eq!(team.members[0].agent, Some(who("b", 2)));
        assert_eq!((n.notices("a"), n.notices("b")), (2, 1));
    }

    #[test]
    fn an_agent_that_took_up_a_members_id_is_not_told() {
        let n = node("reused");
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Developer))
            .unwrap();
        assert_eq!(n.notices("a"), 1);
        // The ledger now shows another agent under the id (another first run); clearing the old identity's role tells nobody.
        n.ledger.forget("a");
        n.ledger.observe(
            &agora_protocol::v1::event::Body::AgentStarted(v1::AgentStarted {
                agent_id: "a".into(),
                project_id: P.into(),
                worktree_id: "/wt/a2".into(),
                kind: "fake".into(),
                run_id: vec![7; 16],
                ..Default::default()
            }),
            3,
        );
        n.run(clear(1, who("a", 1))).unwrap();
        assert_eq!(n.notices("a"), 1);
    }

    #[test]
    fn a_shared_project_is_the_hubs_to_write() {
        let n = node("shared");
        n.mesh.mark_shared_for_test(P);
        assert_eq!(
            refused(n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))),
            invalid("project_id")
        );
        assert_eq!(n.store(), None);
    }

    fn identity(agent: &str, first: u8) -> AgentIdentity {
        AgentIdentity {
            node: agora_core::NodeId::new("n"),
            agent: AgentId::new(agent),
            first_run: agora_core::RunId::new([first; 16]),
        }
    }

    impl Node {
        /// The binding of `agent` in `p`'s team as the broker holds it, and the team's version.
        fn bound(&self, agent: &str, first: u8) -> (Option<[u8; 16]>, u64) {
            let mesh = self.mesh.mesh();
            let mesh = mesh.lock().unwrap();
            let team = mesh.team(P);
            let bound = team
                .member(&identity(agent, first))
                .and_then(|m| m.binding)
                .map(|r| *r.as_bytes());
            (bound, team.version())
        }

        /// Sweeps with `live` as the supervisor's runs and the fixture's ledger as who still runs here.
        fn sweep(&self, live: impl Fn(&AgentId) -> Option<[u8; 16]>) {
            self.mesh.sweep_ended_runs(live, |i| attested(&self.ctx, i));
        }
    }

    /// ADR-0155 (t-2125 slice 2a-3): a role bound to a run that ended is unbound at the next version, written before it is put in the
    /// broker; the role stays, a live run's binding is kept, the agent is told, and a second sweep changes nothing.
    #[test]
    fn a_role_bound_to_a_run_that_ended_is_unbound_and_its_agent_told() {
        let n = node("sweep");
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        n.run(set(1, who("b", 2), &RUN_B, v1::TeamRole::Developer))
            .unwrap();
        assert_eq!((n.notices("a"), n.notices("b")), (1, 1));
        let only_b = |a: &AgentId| (a.as_str() == "b").then_some(RUN_B);
        n.sweep(only_b);
        assert_eq!(n.bound("a", 1), (None, 3));
        assert_eq!(n.bound("b", 2), (Some(RUN_B), 3));
        assert_eq!(
            n.mesh
                .mesh()
                .lock()
                .unwrap()
                .team(P)
                .leader()
                .map(|(i, _)| i.clone()),
            Some(identity("a", 1))
        );
        assert_eq!((n.notices("a"), n.notices("b")), (2, 1));
        let store = String::from_utf8(n.store().unwrap()).unwrap();
        assert!(!store.contains(&"a1".repeat(16)), "{store}");
        n.sweep(only_b);
        assert_eq!(n.bound("a", 1), (None, 3));
        assert_eq!(n.notices("a"), 2);
    }

    /// The bindings are read before the runs: a run bound while the sweep asks the supervisor is no candidate, and the binding the
    /// sweep found ended is cleared only while it still names that run.
    #[test]
    fn a_run_bound_while_the_sweep_looks_is_kept() {
        let n = node("sweep-race");
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        const RUN_A2: [u8; 16] = [0xa2; 16];
        let rebound = std::cell::Cell::new(false);
        n.sweep(|a| {
            if a.as_str() == "a" && !rebound.replace(true) {
                // The owner binds a's new run now, proven live then.
                team_command_with(
                    &n.ctx,
                    &set(1, who("a", 1), &RUN_A2, v1::TeamRole::Leader),
                    |_| Some(RUN_A2),
                )
                .unwrap();
            }
            None
        });
        assert!(rebound.get());
        assert_eq!(n.bound("a", 1), (Some(RUN_A2), 2));
    }

    #[test]
    fn a_sweep_tells_no_agent_that_took_up_the_members_id() {
        let n = node("sweep-reused");
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        n.ledger.forget("a");
        n.ledger.observe(
            &agora_protocol::v1::event::Body::AgentStarted(v1::AgentStarted {
                agent_id: "a".into(),
                project_id: P.into(),
                worktree_id: "/wt/a2".into(),
                kind: "fake".into(),
                run_id: vec![7; 16],
                ..Default::default()
            }),
            3,
        );
        n.sweep(|_| Some([7; 16]));
        assert_eq!(n.bound("a", 1), (None, 2));
        assert_eq!(n.notices("a"), 1);
    }

    #[test]
    fn with_the_writer_off_the_sweep_changes_nothing() {
        let n = node("sweep-off");
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        n.mesh.set_team_writer(false);
        n.sweep(|_| None);
        assert_eq!(n.bound("a", 1), (Some(RUN_A), 1));
    }

    /// agent-113's 2a-1 answer 3: a board started by an adoption records its changes as events (none before it), and the adoption does
    /// not start offering Review.
    #[test]
    fn an_adopted_board_records_its_changes_and_offers_no_review() {
        let n = node("adopt-records");
        let mut said = None;
        n.mesh.record_local_board_events(true, |b| {
            said = Some(b);
            Ok(())
        });
        assert_eq!(said, None, "no board, nothing recorded");
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        assert!(!n.mesh.has_local_boards());
        let mut said = Vec::new();
        n.mesh.record_local_board_events(true, |b| {
            said = b;
            Ok(())
        });
        assert!(
            said.iter().any(|b| matches!(
                b,
                agora_protocol::v1::event::Body::LocalTaskBoardChanged(c) if c.project_id == P
            )),
            "{said:?}"
        );
    }

    impl Node {
        /// The team changes the board would tell the hub now (`full`: every team whole).
        fn told(&self, full: bool) -> Vec<v1::TeamChanged> {
            let mut said = Vec::new();
            self.mesh.record_local_board_events(full, |bodies| {
                said = bodies;
                Ok(())
            });
            said.into_iter()
                .filter_map(|b| match b {
                    agora_protocol::v1::event::Body::TeamChanged(c) => Some(c),
                    _ => None,
                })
                .collect()
        }
    }

    /// ADR-0155 (t-2125 slice 2b-3a): each team change the writer makes is told to the hub as the delta at its version (only what
    /// changed), and a full take states every team whole with nothing removed; a delta once told is not told again.
    #[test]
    fn each_team_change_is_told_as_its_delta_and_a_full_take_states_the_team() {
        let n = node("told");
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        n.run(set(1, who("b", 2), &RUN_B, v1::TeamRole::Developer))
            .unwrap();
        let deltas = n.told(false);
        assert_eq!(
            deltas
                .iter()
                .map(|c| (c.team_version, c.full, c.upserted.len(), c.removed.len()))
                .collect::<Vec<_>>(),
            vec![(1, false, 1, 0), (2, false, 1, 0)]
        );
        assert!(deltas
            .iter()
            .all(|c| c.project_id == P && c.local_board_node_id == "n"));
        assert_eq!(deltas[1].upserted[0].agent, Some(who("b", 2)));
        assert!(n.told(false).is_empty(), "a told delta is told again");
        n.run(clear(2, who("a", 1))).unwrap();
        let cleared = n.told(false);
        assert_eq!(cleared.len(), 1);
        assert_eq!(
            (
                cleared[0].team_version,
                cleared[0].upserted.len(),
                cleared[0].removed.clone()
            ),
            (3, 0, vec![who("a", 1)])
        );
        let whole = n.told(true);
        assert_eq!(whole.len(), 1);
        assert!(whole[0].full && whole[0].removed.is_empty());
        assert_eq!(whole[0].team_version, 3);
        assert_eq!(
            whole[0]
                .upserted
                .iter()
                .map(|m| m.agent.clone())
                .collect::<Vec<_>>(),
            vec![Some(who("b", 2))]
        );
        // A sweep's unbinding is a change like any other: the agent's member again, with no run.
        n.sweep(|_| None);
        let swept = n.told(false);
        assert_eq!(swept.len(), 1);
        assert_eq!(swept[0].team_version, 4);
        assert!(swept[0].upserted[0].bound_run_id.is_empty());
    }
}
