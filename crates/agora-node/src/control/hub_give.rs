//! ADR-0155 slice 2 (t-2128 S8): a leader's give on a shared project, as the hub carries it to the target's machine
//! (`TaskDispatch.leader_give`). The node checks the give itself and trusts the carrier for nothing past the owner's grant:
//!
//! - the grant is the one in force in the hub's statement this node kept (`hub-teams.json`, C2): the same signed bytes, and the give's
//!   team version is the version it kept;
//! - one of the owner's devices this node trusts still vouches for it, renewing no trust (C1);
//! - it carries `give` and has not expired by this node's clock;
//! - the stamped run is the grant's bound run, and when the leader runs on this machine, the run it runs now;
//! - the target acts without asking only if the grant includes such agents.
//!
//! This machine's policy `team.leader_give` and the rates are checked before ([`crate::mesh_server::LeaderGives::receive`]). The give
//! then goes as a local leader's give does: held until it reaches its agent, and dropped with its task given back if the grant ends or
//! expires first.

use super::*;
use agora_core::team::GrantAction;

fn refused(project: &str, reason: &str) -> Error {
    Error::new(ErrorCode::TeamGrantRefused)
        .with("project_id", project)
        .with("reason", reason)
}

/// The hub's dispatch `d` of a leader's give (`d.leader_give` set), checked here; `now_ms` by this node's clock. `within_rates` is asked
/// last, with the leader named by its machine (`node/agent`) and the project, so only a give that holds counts against them.
pub(crate) fn hub_leader_dispatch(
    ctx: &ControlContext,
    d: &v1::TaskDispatch,
    now_ms: u64,
    within_rates: &mut dyn FnMut(&str, &str) -> bool,
) -> Result<v1::CommandOk, Error> {
    let project = agora_core::fold_project_id(&d.project_id).into_owned();
    let give = d.leader_give.as_ref().ok_or_else(|| {
        Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "leader_give")
    })?;
    let wire = give.grant.as_ref().ok_or_else(|| {
        Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "leader_give")
    })?;
    // A give names this machine's shared project by its writer, the hub; one bound to a node's own board is a local give.
    if !d.local_board_node_id.is_empty() {
        return Err(
            Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "local_board_node_id")
        );
    }
    // A give claims an open task; it never moves one another agent holds.
    if d.replace_claim_revision != 0 {
        return Err(
            Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "replace_claim_revision")
        );
    }
    let mesh = ctx.mesh.as_ref().ok_or_else(|| {
        Error::new(ErrorCode::ProtocolCapabilityMissing).with(
            "capability",
            agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1,
        )
    })?;
    let teams = mesh.hub_statements().ok_or_else(|| {
        Error::new(ErrorCode::ProtocolCapabilityMissing).with(
            "capability",
            agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1,
        )
    })?;
    // C2: the grant in force at the version this node kept, and the give made at that version with those very bytes.
    let Some((kept_version, grant)) = teams.grant_in_force(&project) else {
        // No grant kept only because no device this machine trusts vouched for it (C2's signature case): said as such.
        let waits = teams.kept(&project).is_some_and(|k| {
            k.grant.is_none() && k.newest_grant == wire.team_version && k.newest_grant > k.last_end
        });
        return Err(refused(
            &project,
            if waits { "signature" } else { "version" },
        ));
    };
    if give.team_version != kept_version || prost::Message::encode_to_vec(wire) != grant.statement {
        return Err(refused(&project, "version"));
    }
    let not_leader = || Error::new(ErrorCode::TeamNotLeader).with("project_id", project.as_str());
    if now_ms >= grant.expires_at_ms {
        return Err(Error::new(ErrorCode::TeamGrantExpired).with("project_id", project.as_str()));
    }
    if !grant.actions.contains(&GrantAction::Give)
        || give.from_run_id.as_slice() != grant.bound_run.as_bytes()
    {
        return Err(not_leader());
    }
    // C1: checked again now (a device's trust can end after the statement was kept), with no renewal.
    ctx.local_review_grants
        .as_ref()
        .ok_or_else(|| refused(&project, "signature"))?
        .team_grant_vouched(wire, now_ms)
        .map_err(|_| refused(&project, "signature"))?;
    let target = AgentId::new(d.agent_id.clone());
    let leader_here = grant.leader.node.as_str() == ctx.node_id;
    {
        let sup = ctx.sup();
        // A leader on this machine: this node stamped the run itself, so it checks it whole, never trusting the hub's word for it.
        if leader_here
            && !sup.list().into_iter().any(|v| {
                v.id == grant.leader.agent
                    && v.running
                    && v.run_id.as_ref().map(|r| r.as_slice()) == Some(give.from_run_id.as_slice())
            })
        {
            return Err(not_leader());
        }
        if !grant.include_skip_permissions && sup.skips_permissions_now(&target) {
            return Err(refused(&project, "skip_permissions"));
        }
    }
    let named = format!(
        "{}/{}",
        grant.leader.node.as_str(),
        grant.leader.agent.as_str()
    );
    if !within_rates(&named, &project) {
        return Err(Error::new(ErrorCode::MeshRateLimited));
    }
    let leader = if leader_here {
        grant.leader.agent.as_str().to_string()
    } else {
        named
    };
    let ok = super::actions::task_dispatch_as(
        ctx,
        &v1::TaskDispatch {
            by_user: format!("leader:{leader}"),
            leader_give: None,
            ..d.clone()
        },
        Some(crate::task_dispatch::LeaderTag {
            project: project.clone(),
            grant_version: grant.version,
            expires_at_ms: grant.expires_at_ms,
        }),
    )?;
    // The statement may have ended the grant while the task was claimed: a give held or queued under it is dropped now. One already
    // typed into its agent stays (ADR-0155 point 4).
    let stands = teams.grant_in_force(&project).is_some_and(|(_, g)| {
        g.version == grant.version && crate::grants::now_ms() < g.expires_at_ms
    });
    if !stands
        && super::withdraw_leader_gives(ctx, |t| {
            t.project == project && t.grant_version == grant.version
        }) > 0
    {
        return Err(not_leader());
    }
    Ok(ok)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
    use std::path::PathBuf;

    const P: &str = "p";
    const NOW: u64 = 1_800_000_000_000;

    struct Nobody;
    impl crate::approvals::Verifier for Nobody {
        fn verify(&self, _device: &str, _message: &[u8], _signature: &[u8]) -> bool {
            false
        }
    }

    struct Node {
        ctx: ControlContext,
        mesh: Arc<crate::mesh_server::MeshServer>,
        dir: PathBuf,
        owner: EcdsaKeyPair,
    }

    impl Drop for Node {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn supervisor() -> crate::supervisor::Supervisor {
        crate::supervisor::Supervisor::new(crate::supervisor::SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        })
    }

    fn dir_of(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("agora-hub-give-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// Node `n` with project `p`, the owner's device `dev-1` trusted, and the hub's statements kept; no agent runs.
    fn node(tag: &str) -> Node {
        let dir = dir_of(tag);
        let root = dir.join(P);
        node_with(dir, supervisor(), root)
    }

    /// [`node`], with `sup` and the project's checkout at `root`.
    fn node_with(dir: PathBuf, sup: crate::supervisor::Supervisor, root: PathBuf) -> Node {
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let rng = ring::rand::SystemRandom::new();
        let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
        let owner = EcdsaKeyPair::from_pkcs8(alg, pkcs8.as_ref(), &rng).unwrap();
        let trust = data.join(crate::approvals::TRUSTED_DEVICES_FILE);
        crate::device_trust::confirm(&trust, "dev-1", owner.public_key().as_ref(), true).unwrap();
        let approvals = Arc::new(crate::approvals::NodeApprovals::new("n", Box::new(Nobody)));
        let grants = Arc::new(
            crate::grants::Grants::new("n", approvals, crate::grants::SignedCommands::default())
                .with_owner_file(trust),
        );
        let mesh = Arc::new(
            crate::mesh_server::MeshServer::new(
                &dir.join("m"),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap(),
        );
        mesh.set_hub_statements(Arc::new(crate::mesh_server::hub_team::HubTeams::open(
            &data,
            Arc::clone(&grants),
            [P],
        )));
        let ctx = ControlContext::new(
            Arc::new(Mutex::new(sup)),
            vec![ProjectEntry {
                id: P.into(),
                name: P.into(),
                root,
            }],
            dir.join("worktrees"),
            "n".into(),
            None,
            Some(Arc::clone(&mesh)),
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        )
        .with_local_review_grants(grants);
        Node {
            ctx,
            mesh,
            dir,
            owner,
        }
    }

    fn lead(node: &str) -> v1::TeamAgentIdentity {
        v1::TeamAgentIdentity {
            node_id: node.into(),
            agent_id: "lead".into(),
            first_run_id: vec![1; 16],
        }
    }

    /// The owner's grant to `lead` on `node`, bound to run 2, made at version 3; `nonce` tells two grants apart.
    fn grant(key: &EcdsaKeyPair, node: &str, nonce: char) -> v1::TeamGrant {
        let mut g = v1::TeamGrant {
            project_id: P.into(),
            leader: Some(lead(node)),
            bound_run_id: vec![2; 16],
            team_version: 3,
            actions: vec!["give".into()],
            issued_at_ms: NOW,
            expires_at_ms: NOW + agora_protocol::team_grant::DEFAULT_GRANT_MS,
            nonce: std::iter::repeat_n(nonce, 32).collect(),
            signer_device_id: "dev-1".into(),
            ..Default::default()
        };
        g.signature = key
            .sign(
                &ring::rand::SystemRandom::new(),
                &agora_protocol::team_grant::message_of(&g),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        g
    }

    /// The hub's statement at version 3 with `grant` in force (its leader bound to run 2).
    fn statement(node: &str, grant: Option<v1::TeamGrant>) -> v1::TeamChanged {
        v1::TeamChanged {
            project_id: P.into(),
            team_version: 3,
            upserted: vec![v1::TeamMember {
                agent: Some(lead(node)),
                role: v1::TeamRole::Leader as i32,
                bound_run_id: vec![2; 16],
            }],
            full: true,
            grant: grant.map(Box::new),
            ..Default::default()
        }
    }

    fn give(version: u64, run: u8, grant: Option<v1::TeamGrant>) -> v1::TaskDispatch {
        v1::TaskDispatch {
            project_id: P.into(),
            task_id: "t-1".into(),
            agent_id: "b".into(),
            leader_give: Some(Box::new(v1::TeamLeaderGive {
                team_version: version,
                from_run_id: vec![run; 16],
                grant,
            })),
            ..Default::default()
        }
    }

    fn code(r: Result<v1::CommandOk, Error>) -> (String, String) {
        let e = r.unwrap_err();
        let reason = match e.params.get("reason").or_else(|| e.params.get("field")) {
            Some(agora_protocol::ParamValue::Str(s)) => s.clone(),
            _ => String::new(),
        };
        (e.code.as_str().to_string(), reason)
    }

    /// t-2128 S8: a leader's give the hub carries is checked against the grant this node kept from the hub's statement, never trusted
    /// from the carrier: another version, other bytes, another run, an expired grant, a grant no trusted device vouches for any more,
    /// and a give bound to a node's own board are refused. One that passes every check goes on to the same give as a person's, which
    /// here finds no running agent to give it to.
    #[test]
    fn a_carried_give_is_held_to_the_grant_this_node_kept() {
        let n = node("checks");
        let kept = grant(&n.owner, "n2", 'a');
        let r =
            |d: &v1::TaskDispatch, now: u64| hub_leader_dispatch(&n.ctx, d, now, &mut |_, _| true);
        // The command never runs a carried give as a person's dispatch: with no carrier of gives here it is a missing capability.
        let e = super::super::execute::execute(
            &n.ctx,
            &Cmd::TaskDispatch(give(3, 2, Some(kept.clone()))),
        )
        .unwrap_err();
        assert_eq!(
            (e.code.as_str(), e.params.get("capability")),
            (
                "protocol.capability_missing",
                Some(&agora_protocol::ParamValue::Str(
                    agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1.into()
                ))
            )
        );
        // No statement kept yet: no grant in force here.
        assert_eq!(
            code(r(&give(3, 2, Some(kept.clone())), NOW + 1)),
            ("team.grant_refused".into(), "version".into())
        );
        n.mesh
            .take_team_statement(&statement("n2", Some(kept.clone())))
            .unwrap();
        assert_eq!(
            code(r(&give(3, 2, Some(kept.clone())), NOW + 1)).0,
            "mesh.recipient_unknown",
            "every check passed"
        );
        // A give never moves a task another agent holds.
        let mut moving = give(3, 2, Some(kept.clone()));
        moving.replace_claim_revision = 4;
        assert_eq!(
            code(r(&moving, NOW + 1)),
            (
                "protocol.invalid_message".into(),
                "replace_claim_revision".into()
            )
        );
        // The rates are asked last, for the leader by its machine: a give that does not hold never spends them, and one over them stops.
        let mut asked = Vec::new();
        let mut count = |leader: &str, project: &str| {
            asked.push(format!("{leader} {project}"));
            false
        };
        assert_eq!(
            code(hub_leader_dispatch(
                &n.ctx,
                &give(3, 9, Some(kept.clone())),
                NOW + 1,
                &mut count
            ))
            .0,
            "team.not_leader"
        );
        assert_eq!(
            code(hub_leader_dispatch(
                &n.ctx,
                &give(3, 2, Some(kept.clone())),
                NOW + 1,
                &mut count
            ))
            .0,
            "mesh.rate_limited"
        );
        assert_eq!(asked, vec!["n2/lead p".to_string()]);
        assert_eq!(
            code(r(&give(2, 2, Some(kept.clone())), NOW + 1)),
            ("team.grant_refused".into(), "version".into())
        );
        let other = grant(&n.owner, "n2", 'b');
        assert_eq!(
            code(r(&give(3, 2, Some(other)), NOW + 1)),
            ("team.grant_refused".into(), "version".into()),
            "another grant than the one kept, even one the owner signed"
        );
        let rng = ring::rand::SystemRandom::new();
        let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let stranger = EcdsaKeyPair::from_pkcs8(
            alg,
            EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap().as_ref(),
            &rng,
        )
        .unwrap();
        assert_eq!(
            code(r(&give(3, 2, Some(grant(&stranger, "n2", 'a'))), NOW + 1)),
            ("team.grant_refused".into(), "version".into()),
            "a forged grant is not the one kept"
        );
        assert_eq!(
            code(r(&give(3, 9, Some(kept.clone())), NOW + 1)).0,
            "team.not_leader"
        );
        assert_eq!(
            code(r(&give(3, 2, Some(kept.clone())), kept.expires_at_ms)).0,
            "team.grant_expired"
        );
        let mut bound = give(3, 2, Some(kept.clone()));
        bound.local_board_node_id = "n".into();
        assert_eq!(
            code(r(&bound, NOW + 1)),
            (
                "protocol.invalid_message".into(),
                "local_board_node_id".into()
            )
        );
        assert_eq!(
            code(r(&give(3, 2, None), NOW + 1)),
            ("protocol.invalid_message".into(), "leader_give".into())
        );
        // The owner's device is no longer trusted here: the kept grant gives nothing.
        std::fs::remove_file(
            n.dir
                .join("data")
                .join(crate::approvals::TRUSTED_DEVICES_FILE),
        )
        .unwrap();
        assert_eq!(
            code(r(&give(3, 2, Some(kept.clone())), NOW + 1)),
            ("team.grant_refused".into(), "signature".into())
        );
        // agora-ac's C: the same give again after the hub's statement ended its grant is refused, never delivered from a copy.
        let mut ended = statement("n2", None);
        ended.team_version = 4;
        n.mesh.take_team_statement(&ended).unwrap();
        assert_eq!(
            code(r(&give(3, 2, Some(kept.clone())), NOW + 1)),
            ("team.grant_refused".into(), "version".into())
        );
        assert_eq!(
            code(r(&give(4, 2, Some(kept)), NOW + 1)),
            ("team.grant_refused".into(), "version".into()),
            "nor at the hub's newer version"
        );
    }

    /// t-2128 S8: a leader that runs on this machine is checked whole here: the stamped run must be the one it runs now, whatever the
    /// hub carried.
    #[test]
    fn a_give_from_a_leader_of_this_machine_needs_its_running_run() {
        let n = node("here");
        let kept = grant(&n.owner, "n", 'a');
        n.mesh
            .take_team_statement(&statement("n", Some(kept.clone())))
            .unwrap();
        assert_eq!(
            code(hub_leader_dispatch(
                &n.ctx,
                &give(3, 2, Some(kept)),
                NOW + 1,
                &mut |_, _| true
            ))
            .0,
            "team.not_leader",
            "the leader does not run here now"
        );
    }

    /// t-2128 S8: a carried give to an agent that acts without asking is refused unless the grant includes such agents, whatever the
    /// hub says (a real agent, started here with a launch option that skips permissions).
    #[test]
    fn a_carried_give_to_an_agent_that_skips_permissions_needs_the_grant_to_say_so() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
            return;
        }
        if !std::process::Command::new("sh")
            .args(["-c", "true"])
            .status()
            .is_ok_and(|s| s.success())
        {
            crate::log_line!("skipped: no `sh` on PATH");
            return;
        }
        let dir = dir_of("skips");
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "init",
            ][..],
        ] {
            assert!(std::process::Command::new("git")
                .args(args)
                .current_dir(&repo)
                .status()
                .unwrap()
                .success());
        }
        let mut sup = supervisor();
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = [\"sh\"]\n\
                 [[launch.option]]\nid = \"skip\"\nlabel = \"option-skip\"\nargs = [\"-s\"]\nskips_permissions = true\n",
            )
            .unwrap(),
        );
        let n = node_with(dir, sup, repo);
        let started = super::super::execute::execute(
            &n.ctx,
            &Cmd::AgentStart(v1::AgentStart {
                project_id: P.into(),
                kind: "shell".into(),
                launch_options: vec!["skip".into()],
                confirmed_launch_options: vec!["skip".into()],
                ..Default::default()
            }),
        )
        .unwrap();
        let Some(v1::command_ok::Result::AgentStart(started)) = started.result else {
            panic!("not a start");
        };
        let target = started.agent_id;
        let kept = grant(&n.owner, "n2", 'a');
        n.mesh
            .take_team_statement(&statement("n2", Some(kept.clone())))
            .unwrap();
        let mut d = give(3, 2, Some(kept));
        d.agent_id.clone_from(&target);
        assert_eq!(
            code(hub_leader_dispatch(&n.ctx, &d, NOW + 1, &mut |_, _| true)),
            ("team.grant_refused".into(), "skip_permissions".into())
        );
        let _ = super::super::execute::execute(
            &n.ctx,
            &Cmd::AgentStop(v1::AgentStop {
                agent_id: target,
                ..Default::default()
            }),
        );
    }

    /// t-2128 S8: a grant this node did not keep only because no device it trusts vouched for it is refused as `signature`, so the
    /// leader's window can say a device must be trusted here, not that the give was stale.
    #[test]
    fn a_give_under_a_grant_kept_out_for_its_signature_says_so() {
        let n = node("signature");
        let rng = ring::rand::SystemRandom::new();
        let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let stranger = EcdsaKeyPair::from_pkcs8(
            alg,
            EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap().as_ref(),
            &rng,
        )
        .unwrap();
        let g = grant(&stranger, "n2", 'a');
        n.mesh
            .take_team_statement(&statement("n2", Some(g.clone())))
            .unwrap();
        let kept = n.mesh.hub_statements().unwrap().kept(P).unwrap();
        assert_eq!(
            (kept.grant.is_none(), kept.newest_grant, kept.last_end),
            (true, 3, 2)
        );
        assert_eq!(
            code(hub_leader_dispatch(
                &n.ctx,
                &give(3, 2, Some(g.clone())),
                NOW + 1,
                &mut |_, _| true
            )),
            ("team.grant_refused".into(), "signature".into())
        );
        // A give at another version than the grant kept out is stale, whatever its signature.
        let mut older = g;
        older.team_version = 2;
        assert_eq!(
            code(hub_leader_dispatch(
                &n.ctx,
                &give(3, 2, Some(older)),
                NOW + 1,
                &mut |_, _| true
            )),
            ("team.grant_refused".into(), "version".into())
        );
    }

    /// t-2128 S8 (agora-ac's F1, agent-191's decision): on a machine whose `signed_commands` gates typing (here the recommended
    /// `terminal.input`, which gates `task.dispatch` too, ADR-0041 Amendment A), a carried give also needs a live person grant covering
    /// its target; the owner's team grant does not stand in for it. With one, the give goes on to this module's checks.
    #[test]
    fn a_carried_give_needs_a_person_grant_where_typing_is_gated() {
        struct Signed;
        impl crate::approvals::Verifier for Signed {
            fn verify(&self, device: &str, _message: &[u8], signature: &[u8]) -> bool {
                device == "dev-1" && signature == b"signed"
            }
        }
        let n = node("gated");
        let kept = grant(&n.owner, "n2", 'a');
        let gated = crate::grants::Grants::new(
            "n",
            Arc::new(crate::approvals::NodeApprovals::new("n", Box::new(Signed))),
            crate::grants::SignedCommands(vec!["terminal.input".into()]),
        );
        let carried = Cmd::TaskDispatch(give(3, 2, Some(kept.clone())));
        assert_eq!(
            gated.gate(&carried, NOW).unwrap_err().code,
            ErrorCode::ApprovalGrantRequired,
            "the team grant is no person grant"
        );
        gated
            .create(
                &v1::GrantCreate {
                    grant_id: "g-1".into(),
                    scope: "agent:b".into(),
                    commands: vec!["task.dispatch".into()],
                    expires_at_ms: NOW + 3_600_000,
                    signer_device_id: "dev-1".into(),
                    signature: b"signed".to_vec(),
                },
                NOW,
            )
            .unwrap();
        gated.gate(&carried, NOW).unwrap();
        n.mesh
            .take_team_statement(&statement("n2", Some(kept.clone())))
            .unwrap();
        assert_eq!(
            code(hub_leader_dispatch(
                &n.ctx,
                &give(3, 2, Some(kept)),
                NOW + 1,
                &mut |_, _| true
            ))
            .0,
            "mesh.recipient_unknown",
            "past the gate, every check passed"
        );
    }
}
