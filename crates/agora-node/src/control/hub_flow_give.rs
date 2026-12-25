//! ADR-0169 Amendment A decision 2 (t-6269 S3d-3a): a flow's give on a shared project, as the hub carries it to the target's machine
//! (`TaskDispatch.flow_give`). The hub runs the flow and is the board's writer, but this node checks the give itself, against the
//! owner's statement it keeps (decision 1, `hub-teams.json`) and never the hub's text:
//!
//! - the dispatch is a flow's give only: with a leader's give or hand-on beside it, a claim to replace, or a node's own board named, it
//!   is malformed;
//! - this machine's policy `flow` lets a flow give work to its agents (`flow.policy_off`);
//! - the kept flow is the one given under, at the team version this node keeps (`flow.stale_version`; none kept: `flow.not_enabled`),
//!   not expired by this node's clock and still vouched for by one of the owner's devices it trusts (`Grants::flow_statement_vouched`);
//! - the target runs here in the project, under the identity the statement binds to the give's slot (an agent named there, or a member
//!   of the kept team in the slot's role);
//! - one that acts without asking only if the statement includes such agents;
//! - the rates of this machine's flows, asked last.
//!
//! The routed-command gate ran before (`approval.grant_required` where typing is gated: an enabled flow is no person's grant). The give
//! then goes as a flow's give on this node's own board does (`by_user` `flow:<name>`), through the shared board's claim with the hub's
//! reference, and is recorded as delivered (decision 4's holder) while the flow is kept. A flow that ended meanwhile takes it back.

use super::*;

/// The hub's dispatch `d` of a flow's give (`d.flow_give` set), checked here; `now_ms` by this node's clock, `gives` this machine's
/// policy `flow` (it lets a flow give work). `within_rates` is asked last, with the giver (`flow:<name>`) and the project.
pub(crate) fn hub_flow_dispatch(
    ctx: &ControlContext,
    d: &v1::TaskDispatch,
    now_ms: u64,
    gives: bool,
    within_rates: &mut dyn FnMut(&str, &str) -> bool,
) -> Result<v1::CommandOk, Error> {
    let give = d.flow_give.as_ref().ok_or_else(|| invalid("flow_give"))?;
    if d.leader_give.is_some() || d.leader_transfer.is_some() {
        return Err(invalid("flow_give"));
    }
    if d.replace_claim_revision != 0 {
        return Err(invalid("replace_claim_revision"));
    }
    if !d.local_board_node_id.is_empty() {
        return Err(invalid("local_board_node_id"));
    }
    let sha256: [u8; 32] = give
        .flow_sha256
        .as_slice()
        .try_into()
        .map_err(|_| invalid("flow_sha256"))?;
    if !gives {
        return Err(Error::new(ErrorCode::FlowPolicyOff).with("policy", "off"));
    }
    let project = agora_core::fold_project_id(&d.project_id).into_owned();
    let missing = || capability_missing(agora_protocol::handshake::FLOW_SHARED_V1);
    let mesh = ctx.mesh.as_ref().ok_or_else(missing)?;
    let teams = mesh.hub_statements().ok_or_else(missing)?;
    // ADR-0185 step 09a: an ordinary flow is checked as ever; a pinned one in the specialist domain, with the pins the owner signed.
    // ADR-0169 Amendment D (t-11088 b4c): the flow the give names, among the flows kept; with others kept but not that one, the hub's
    // view is stale.
    let (s, team_version, members, pinned) = match teams.shared_flow_by(&project, &sha256) {
        Some(k) => (k.statement, k.team_version, k.members, None),
        None => match teams.shared_specialist_flow_by(&project, &sha256) {
            Some(k) => (k.statement, k.team_version, k.members, Some(k.enable)),
            None if teams.shared_flow(&project).is_some()
                || teams.shared_specialist_flow(&project).is_some() =>
            {
                return Err(Error::new(ErrorCode::FlowStaleVersion))
            }
            None => return Err(Error::new(ErrorCode::FlowNotEnabled)),
        },
    };
    let s = &s;
    if s.flow_sha256.as_slice() != sha256.as_slice() || give.team_version != team_version {
        return Err(Error::new(ErrorCode::FlowStaleVersion));
    }
    // Checked again now (a device's trust can end after the statement was kept), with the expiry by this node's clock.
    let grants = ctx
        .local_review_grants
        .as_ref()
        .ok_or_else(|| Error::new(ErrorCode::FlowNotEnabled))?;
    match &pinned {
        Some(enable) => grants.flow_specialist_vouched(enable, now_ms)?,
        None => grants.flow_statement_vouched(s, now_ms)?,
    }
    let target = AgentId::new(d.agent_id.clone());
    let first_run = ctx
        .ledger
        .as_ref()
        .and_then(|ledger| ledger.get(target.as_str()))
        .and_then(|entry| (!entry.ended).then_some(entry.first_run).flatten())
        .ok_or_else(|| agent_not_found(&target))?;
    let first_run = hex(&first_run);
    // A slot the owner pinned is given to the agent it names and to no other (never by role), and only while that agent runs the
    // pinned run: the node's half of ADR-0185's exact-run rule (the revision is the hub's, docs/specs/specialists.md). A slot without
    // a pin is bound as for an ordinary flow.
    let pin = pinned
        .as_ref()
        .and_then(|e| e.pins.iter().find(|p| p.slot == give.slot));
    if let Some(pin) = pin {
        use v1::flow_role_binding::To;
        let named = s
            .bindings
            .iter()
            .find(|b| b.slot == pin.slot)
            .and_then(|b| match b.to.as_ref() {
                Some(To::Agent(a)) => Some(a),
                _ => None,
            })
            .ok_or_else(|| invalid("slot"))?;
        if named.node_id != ctx.node_id
            || named.agent_id != target.as_str()
            || hex(&named.first_run_id) != first_run
            || !members.iter().any(|m| {
                m.node == ctx.node_id && m.agent == target.as_str() && m.first_run == first_run
            })
        {
            return Err(invalid("agent_id"));
        }
        let live = ctx.sup().list().iter().any(|v| {
            v.id == target
                && v.running
                && agora_core::same_project(&v.project, &project)
                && v.run_id.as_ref().map(|r| r.as_slice()) == Some(pin.run_id.as_slice())
        });
        if !live {
            return Err(Error::new(ErrorCode::FlowStaleVersion));
        }
    } else if !bound_to_slot(s, &members, &give.slot, &ctx.node_id, &target, &first_run) {
        return Err(invalid("agent_id"));
    }
    let skips =
        {
            let sup = ctx.sup();
            if !sup.list().iter().any(|v| {
                v.id == target && v.running && agora_core::same_project(&v.project, &project)
            }) {
                return Err(agent_not_found(&target));
            }
            sup.skips_permissions_now(&target)
        };
    if skips && !s.include_skip_permissions {
        return Err(Error::new(ErrorCode::FlowPolicyOff).with("policy", "skip_permissions"));
    }
    let giver = format!("flow:{}", s.name);
    if !within_rates(&giver, &project) {
        return Err(Error::new(ErrorCode::MeshRateLimited));
    }
    test_pause("claim");
    let ok = super::actions::task_dispatch_as(
        ctx,
        &v1::TaskDispatch {
            by_user: giver,
            flow_give: None,
            ..d.clone()
        },
        Some(crate::task_dispatch::LeaderTag {
            project: project.clone(),
            grant_version: team_version,
            expires_at_ms: s.expires_at_ms,
            flow: Some(sha256),
            run: pin.and_then(|p| <[u8; 16]>::try_from(p.run_id.as_slice()).ok()),
        }),
    )?;
    test_pause("record");
    match teams.record_flow_give(&project, &sha256, &d.task_id, target.as_str()) {
        Ok(true) => {}
        // The flow was dropped while the card was claimed: a give held or queued under it is taken back now; one typed stays.
        Ok(false) => {
            super::flow::withdraw_flow_gives(ctx, &project, &sha256);
            return Err(Error::new(ErrorCode::FlowNotEnabled));
        }
        // Not recorded, so no check of it is taken here (decision 4): said in the log, the give itself stands.
        Err(e) => crate::log_line!(
            "flow: {project} {}: task {}: the give to {} was not recorded ({})",
            s.name,
            d.task_id,
            target.as_str(),
            e.code.as_str()
        ),
    }
    if crate::grants::now_ms() >= s.expires_at_ms {
        super::flow::withdraw_flow_gives(ctx, &project, &sha256);
        return Err(Error::new(ErrorCode::FlowNotEnabled));
    }
    Ok(ok)
}

/// A test seam, compiled into a debug build only (a release build has neither the variable's name nor the code that reads it):
/// `AGORA_TEST_FLOW_GIVE_PAUSE` names a file of lines `<at> <ms>`. A carried flow's give at `claim` (before this node claims the card)
/// or `record` (after the claim, before the record) whose `at` the first line names takes that line off, adds `<at>` to the file
/// `<name>.hit`, and waits `ms` (at most 30 s), so the end-to-end test can restart the hub or stop the flow in between
/// (`crates/agora/tests/shared_flow.rs`).
#[cfg(not(debug_assertions))]
fn test_pause(_at: &str) {}

/// The seam described above, in a debug build.
#[cfg(debug_assertions)]
fn test_pause(at: &str) {
    let Some(file) = std::env::var_os("AGORA_TEST_FLOW_GIVE_PAUSE").map(std::path::PathBuf::from)
    else {
        return;
    };
    let Ok(said) = std::fs::read_to_string(&file) else {
        return;
    };
    let mut lines = said.lines();
    let Some(ms) = lines
        .next()
        .and_then(|l| l.split_once(' '))
        .filter(|(w, _)| *w == at)
        .and_then(|(_, ms)| ms.trim().parse::<u64>().ok())
    else {
        return;
    };
    let rest: String = lines.map(|l| format!("{l}\n")).collect();
    let _ = std::fs::write(&file, rest);
    let mut hit = file.into_os_string();
    hit.push(".hit");
    let mut hits = std::fs::read_to_string(&hit).unwrap_or_default();
    hits.push_str(at);
    hits.push('\n');
    let _ = std::fs::write(&hit, hits);
    std::thread::sleep(std::time::Duration::from_millis(ms.min(30_000)));
}

/// Whether `agent` of node `node`, first run `first_run` (hex), is bound to `slot` in statement `s`: named there, or a member of the kept
/// team in the slot's role. A slot the statement does not bind binds no one.
fn bound_to_slot(
    s: &v1::FlowStatement,
    members: &[crate::mesh_server::hub_team::KeptMember],
    slot: &str,
    node: &str,
    agent: &AgentId,
    first_run: &str,
) -> bool {
    use v1::flow_role_binding::To;
    let member = |m: &&crate::mesh_server::hub_team::KeptMember| {
        m.node == node && m.agent == agent.as_str() && m.first_run == first_run
    };
    match s
        .bindings
        .iter()
        .find(|b| b.slot == slot)
        .and_then(|b| b.to.as_ref())
    {
        Some(To::Role(role)) => {
            *role != v1::TeamRole::Unspecified as i32
                && members.iter().filter(member).any(|m| m.role == *role)
        }
        Some(To::Agent(named)) => {
            named.node_id == node
                && named.agent_id == agent.as_str()
                && hex(&named.first_run_id) == first_run
                && members.iter().any(|m| member(&m))
        }
        None => false,
    }
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

fn agent_not_found(agent: &AgentId) -> Error {
    Error::new(ErrorCode::AgentNotFound).with("agent_id", agent.as_str())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use v1::flow_role_binding::To;

    const P: &str = "p";
    const NOW: u64 = 1_800_000_000_000;
    const HOUR: u64 = 60 * 60 * 1000;

    struct Nobody;
    impl crate::approvals::Verifier for Nobody {
        fn verify(&self, _device: &str, _message: &[u8], _signature: &[u8]) -> bool {
            false
        }
    }

    struct Node {
        ctx: ControlContext,
        mesh: Arc<crate::mesh_server::MeshServer>,
        grants: Arc<crate::grants::Grants>,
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
        let dir =
            std::env::temp_dir().join(format!("agora-flow-give-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// Node `n` with project `p` checked out at `root`, the owner's device `dev-1` trusted and a ledger; the hub's statements of
    /// `project` are kept once [`statements`] opens them.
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
        let ctx = ControlContext::new(
            Arc::new(Mutex::new(sup)),
            vec![crate::control::ProjectEntry {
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
        .with_local_review_grants(Arc::clone(&grants))
        .with_ledger(Arc::new(crate::ledger::Ledger::in_memory()));
        Node {
            ctx,
            mesh,
            grants,
            dir,
            owner,
        }
    }

    /// The hub's statements of `project` (its folded id, as the agents here name it) are kept from now on.
    fn statements(n: &Node, project: &str) {
        n.mesh
            .set_hub_statements(Arc::new(crate::mesh_server::hub_team::HubTeams::open(
                &n.dir.join("data"),
                Arc::clone(&n.grants),
                [project],
            )));
    }

    fn node(tag: &str) -> Node {
        let dir = dir_of(tag);
        let root = dir.join(P);
        let n = node_with(dir, supervisor(), root);
        statements(&n, P);
        n
    }

    fn identity(node: &str, agent: &str, run: u8) -> v1::TeamAgentIdentity {
        v1::TeamAgentIdentity {
            node_id: node.into(),
            agent_id: agent.into(),
            first_run_id: vec![run; 16],
        }
    }

    /// The ledger's record of `agent`, first run `run`.
    fn started(n: &Node, project: &str, agent: &str, run: u8) {
        n.ctx.ledger.as_ref().unwrap().observe(
            &v1::event::Body::AgentStarted(v1::AgentStarted {
                agent_id: agent.into(),
                run_id: vec![run; 16],
                project_id: project.into(),
                kind: "shell".into(),
                ..Default::default()
            }),
            NOW,
        );
    }

    /// The hub's statement at version 3: a leader on `n2`, and `agent` (first run 7) of this node as a developer.
    fn team(project: &str, agent: &str) -> v1::TeamChanged {
        v1::TeamChanged {
            project_id: project.into(),
            team_version: 3,
            upserted: vec![
                v1::TeamMember {
                    agent: Some(identity("n2", "lead", 1)),
                    role: v1::TeamRole::Leader as i32,
                    bound_run_id: vec![2; 16],
                },
                v1::TeamMember {
                    agent: Some(identity("n", agent, 7)),
                    role: v1::TeamRole::Developer as i32,
                    bound_run_id: Vec::new(),
                },
            ],
            full: true,
            ..Default::default()
        }
    }

    /// The owner's flow at version 3, signed by `dev-1` an hour before it ends at `expires`: `developer` is the role, `named` names
    /// `agent` of this node (first run 7), `stranger` names it with another first run, and `reviewer` is a role it does not have.
    fn flow(
        key: &EcdsaKeyPair,
        project: &str,
        agent: &str,
        expires: u64,
        skips: bool,
    ) -> v1::FlowStatement {
        let bytes = b"format = 1\nname = \"triage\"\n".to_vec();
        let role = |slot: &str, role: v1::TeamRole| v1::FlowRoleBinding {
            slot: slot.into(),
            to: Some(To::Role(role as i32)),
        };
        let named = |slot: &str, run: u8| v1::FlowRoleBinding {
            slot: slot.into(),
            to: Some(To::Agent(identity("n", agent, run))),
        };
        let mut s = v1::FlowStatement {
            project_id: project.into(),
            name: "triage".into(),
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, &bytes)
                .as_ref()
                .to_vec(),
            flow: bytes,
            bindings: vec![
                role("developer", v1::TeamRole::Developer),
                named("named", 7),
                role("reviewer", v1::TeamRole::Reviewer),
                named("stranger", 8),
            ],
            include_skip_permissions: skips,
            team_version: 3,
            issued_at_ms: expires - HOUR,
            expires_at_ms: expires,
            nonce: "0123456789abcdef0123456789abcdef".into(),
            signer_device_id: "dev-1".into(),
            ..Default::default()
        };
        s.signature = key
            .sign(
                &ring::rand::SystemRandom::new(),
                &agora_protocol::flow::message_of(&s),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        s
    }

    /// `n` keeps the team of [`team`] and the flow `s`.
    fn keep(n: &Node, agent: &str, s: &v1::FlowStatement) {
        n.mesh
            .take_team_statement(&team(&s.project_id, agent))
            .unwrap();
        n.mesh.hub_statements().unwrap().take_flow(s, NOW).unwrap();
    }

    fn give(s: &v1::FlowStatement, slot: &str, agent: &str) -> v1::TaskDispatch {
        v1::TaskDispatch {
            project_id: s.project_id.clone(),
            task_id: "t-1".into(),
            agent_id: agent.into(),
            by_user: "flow:anything".into(),
            dispatch_ref: vec![0xAB; 24],
            flow_give: Some(v1::FlowGive {
                flow_sha256: s.flow_sha256.clone(),
                slot: slot.into(),
                team_version: 3,
            }),
            ..Default::default()
        }
    }

    fn code(r: Result<v1::CommandOk, Error>) -> (String, String) {
        let e = r.unwrap_err();
        let said = ["field", "policy", "agent_id"]
            .iter()
            .find_map(|k| match e.params.get(*k) {
                Some(agora_protocol::ParamValue::Str(s)) => Some(s.clone()),
                _ => None,
            })
            .unwrap_or_default();
        (e.code.as_str().to_string(), said)
    }

    fn pair(code: &str, said: &str) -> (String, String) {
        (code.into(), said.into())
    }

    /// ADR-0169 Amendment A decision 2 (t-6269 S3d-3a): a flow's give the hub carries is checked against the flow this node kept from
    /// the owner's statement, never trusted from the carrier. Malformed beside a leader's give or hand-on, a claim to replace or a node's
    /// own board; refused under the policy `flow = off`, with no flow kept, under another flow or team version, after the flow's end, for
    /// an agent this node has no record of, one not bound to the slot (another role, another first run, a slot the flow does not bind),
    /// and one that does not run. The rates are asked only after every check.
    #[test]
    fn a_carried_flow_give_is_held_to_the_flow_this_node_kept() {
        let n = node("checks");
        let s = flow(&n.owner, P, "b", NOW + HOUR, false);
        let asked = std::cell::Cell::new(0);
        let r = |d: &v1::TaskDispatch, now: u64, gives: bool| {
            hub_flow_dispatch(&n.ctx, d, now, gives, &mut |giver, project| {
                assert_eq!((giver, project), ("flow:triage", P));
                asked.set(asked.get() + 1);
                true
            })
        };
        let plain = give(&s, "developer", "b");
        let mut beside_leader = plain.clone();
        beside_leader.leader_give = Some(Box::new(v1::TeamLeaderGive::default()));
        let mut beside_hand_on = plain.clone();
        beside_hand_on.leader_transfer = Some(Box::default());
        let mut replacing = plain.clone();
        replacing.replace_claim_revision = 4;
        let mut bound = plain.clone();
        bound.local_board_node_id = "n".into();
        let mut short = plain.clone();
        short.flow_give.as_mut().unwrap().flow_sha256.pop();
        for (d, said) in [
            (beside_leader, "flow_give"),
            (beside_hand_on, "flow_give"),
            (replacing, "replace_claim_revision"),
            (bound, "local_board_node_id"),
            (short, "flow_sha256"),
        ] {
            assert_eq!(
                code(r(&d, NOW, true)),
                pair("protocol.invalid_message", said)
            );
        }
        assert_eq!(code(r(&plain, NOW, false)), pair("flow.policy_off", "off"));
        assert_eq!(
            code(r(&plain, NOW, true)),
            pair("flow.not_enabled", ""),
            "none kept"
        );
        started(&n, P, "b", 7);
        keep(&n, "b", &s);
        let mut other_flow = plain.clone();
        other_flow.flow_give.as_mut().unwrap().flow_sha256 = vec![9; 32];
        let mut other_version = plain.clone();
        other_version.flow_give.as_mut().unwrap().team_version = 2;
        for d in [other_flow, other_version] {
            assert_eq!(code(r(&d, NOW, true)), pair("flow.stale_version", ""));
        }
        assert_eq!(
            code(r(&plain, NOW + HOUR, true)),
            pair("flow.not_enabled", ""),
            "ended by this node's clock"
        );
        assert_eq!(
            code(r(&give(&s, "developer", "c"), NOW, true)),
            pair("agent.not_found", "c"),
            "no record of the agent here"
        );
        for slot in ["reviewer", "stranger", "nobody"] {
            assert_eq!(
                code(r(&give(&s, slot, "b"), NOW, true)),
                pair("protocol.invalid_message", "agent_id"),
                "{slot}"
            );
        }
        for slot in ["developer", "named"] {
            assert_eq!(
                code(r(&give(&s, slot, "b"), NOW, true)),
                pair("agent.not_found", "b"),
                "{slot}: bound, and not running"
            );
        }
        assert_eq!(asked.get(), 0, "no rate spent on a give that fails a check");
        assert!(n
            .mesh
            .hub_statements()
            .unwrap()
            .kept(P)
            .unwrap()
            .flow_given
            .is_empty());
    }

    /// `s` with `bytes` as its flow, hashed and signed again by `key`.
    fn with_flow(
        key: &EcdsaKeyPair,
        mut s: v1::FlowStatement,
        bytes: Vec<u8>,
    ) -> v1::FlowStatement {
        s.flow_sha256 = ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .to_vec();
        s.flow = bytes;
        s.signature = key
            .sign(
                &ring::rand::SystemRandom::new(),
                &agora_protocol::flow::message_of(&s),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        s
    }

    /// ADR-0169 Amendment A decision 4 (t-6269 S3d-4a): the hub's check of a shared project's flow runs only for the holder this node
    /// recorded giving the task to under the flow it keeps, and only with that flow's statement; then it runs and answers once.
    #[test]
    fn a_shared_flows_check_runs_only_for_the_agent_this_node_gave_the_task_to() {
        let n = node("check");
        let argv = if cfg!(windows) {
            r#"["cmd", "/C", "exit 0"]"#
        } else {
            r#"["sh", "-c", "exit 0"]"#
        };
        let bytes = format!(
            "format = 1\nname = \"triage\"\nslots = [\"developer\"]\n\n\
             [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n\
             [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"tests\"\n\n\
             [[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = {argv}\ntimeout_s = 60\nnext = \"passed\"\n\n\
             [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"take\"\nif_false = \"take\"\n"
        )
        .into_bytes();
        if let Err(e) = agora_core::flow::parse(&bytes) {
            panic!("{e:?}");
        }
        let s = with_flow(&n.owner, flow(&n.owner, P, "b", NOW + HOUR, false), bytes);
        let checkout = n.dir.join("checkout");
        std::fs::create_dir_all(&checkout).unwrap();
        let (mesh, grants) = (Arc::downgrade(&n.mesh), Arc::clone(&n.grants));
        n.mesh
            .set_flow_checks(Arc::new(crate::flow_checks::FlowChecks::new(
                crate::flow_checks::Sources {
                    policy: Box::new(|| "give_and_check"),
                    in_force: n.mesh.flows_in_force(),
                    vouched: Box::new(move |s, now| grants.flow_statement_vouched(s, now)),
                    holder: Box::new(move |agent, project, task| {
                        let held = mesh
                            .upgrade()
                            .and_then(|m| m.flow_task_holder(project, task))
                            .ok_or("checkout")?;
                        if held.as_str() != agent {
                            return Err("checkout");
                        }
                        Ok(crate::flow_checks::Holder {
                            checkout: checkout.clone(),
                            sandbox: None,
                            git_file: None,
                            run: Some([7; 16]),
                        })
                    }),
                    holds: Box::new(|_, _, _| true),
                    spend: Box::new(|_, _| Ok(())),
                    redact: Box::new(|t| t.to_string()),
                    path: std::env::var_os("PATH"),
                    home: std::env::var_os("HOME"),
                },
                crate::grants::now_ms,
            )));
        let run = |project: &str, agent: &str, statement: &v1::FlowStatement, id: u8| {
            let req = v1::CommandRequest {
                command: Some(Cmd::FlowCheckRun(v1::FlowCheckRun {
                    project_id: project.into(),
                    flow_sha256: statement.flow_sha256.clone(),
                    step_id: "tests".into(),
                    task_id: "t-1".into(),
                    agent_id: agent.into(),
                    run_id: vec![id; 16],
                    statement: Some(statement.clone()),
                })),
                ..Default::default()
            };
            let (tx, rx) = std::sync::mpsc::channel();
            n.mesh
                .take_shared_flow_check(&req, Box::new(move |r| tx.send(r).unwrap()))
                .map(|()| rx)
        };
        let refused = |r: Result<std::sync::mpsc::Receiver<_>, Error>| {
            let e = r.expect_err("refused");
            let reason = match e.params.get("reason").or_else(|| e.params.get("field")) {
                Some(agora_protocol::ParamValue::Str(s)) => s.clone(),
                _ => String::new(),
            };
            (e.code.as_str().to_string(), reason)
        };
        assert_eq!(
            refused(run("elsewhere", "b", &s, 1)),
            pair("protocol.invalid_message", "project_id"),
            "not a project whose team the hub writes"
        );
        assert_eq!(
            refused(run(P, "b", &s, 1)),
            pair("flow.not_enabled", ""),
            "no flow kept"
        );
        keep(&n, "b", &s);
        assert_eq!(
            refused(run(P, "b", &s, 1)),
            pair("flow.check_refused", "checkout"),
            "nothing given here"
        );
        let teams = n.mesh.hub_statements().unwrap();
        assert!(teams
            .record_flow_give(P, &s.flow_sha256, "t-1", "c")
            .unwrap());
        assert_eq!(
            refused(run(P, "b", &s, 1)),
            pair("flow.check_refused", "checkout"),
            "the hub cannot aim it at another agent than the one given the task"
        );
        assert!(teams
            .record_flow_give(P, &s.flow_sha256, "t-1", "b")
            .unwrap());
        let other = with_flow(
            &n.owner,
            s.clone(),
            b"format = 1\nname = \"other\"\n".to_vec(),
        );
        assert_eq!(
            refused(run(P, "b", &other, 1)),
            pair("flow.stale_version", ""),
            "only with the statement this node keeps"
        );
        let answer = run(P, "b", &s, 2)
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap();
        assert_eq!(
            (answer.run_id, answer.outcome, answer.exit_status),
            (vec![2; 16], true, 0)
        );
        teams.drop_flow(P, &s.flow_sha256).unwrap();
        assert_eq!(
            refused(run(P, "b", &s, 3)),
            pair("flow.not_enabled", ""),
            "stopped"
        );
    }

    /// ADR-0191 (t-11005): the hub's `FlowCheckEnd` for a shared project ends exactly the check it asked for, with no answer (so never a
    /// pass), and is answered with an empty `CommandOk`; one for a project whose team the hub does not write is refused, and one for
    /// another run leaves the check running.
    #[test]
    fn the_hubs_end_of_a_shared_check_ends_exactly_that_check_with_no_answer() {
        let n = node("check-end");
        let argv = if cfg!(windows) {
            r#"["cmd", "/C", "ping -n 30 127.0.0.1 >NUL"]"#
        } else {
            r#"["sh", "-c", "sleep 30"]"#
        };
        let bytes = format!(
            "format = 1\nname = \"triage\"\nslots = [\"developer\"]\n\n\
             [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n\
             [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"tests\"\n\n\
             [[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = {argv}\ntimeout_s = 60\nnext = \"passed\"\n\n\
             [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"take\"\nif_false = \"take\"\n"
        )
        .into_bytes();
        if let Err(e) = agora_core::flow::parse(&bytes) {
            panic!("{e:?}");
        }
        let s = with_flow(&n.owner, flow(&n.owner, P, "b", NOW + HOUR, false), bytes);
        let checkout = n.dir.join("checkout");
        std::fs::create_dir_all(&checkout).unwrap();
        let grants = Arc::clone(&n.grants);
        let checks = Arc::new(crate::flow_checks::FlowChecks::new(
            crate::flow_checks::Sources {
                policy: Box::new(|| "give_and_check"),
                in_force: n.mesh.flows_in_force(),
                vouched: Box::new(move |s, now| grants.flow_statement_vouched(s, now)),
                holder: Box::new(move |_, _, _| {
                    Ok(crate::flow_checks::Holder {
                        checkout: checkout.clone(),
                        sandbox: None,
                        git_file: None,
                        run: Some([7; 16]),
                    })
                }),
                holds: Box::new(|_, _, _| true),
                spend: Box::new(|_, _| Ok(())),
                redact: Box::new(|t| t.to_string()),
                path: std::env::var_os("PATH"),
                home: std::env::var_os("HOME"),
            },
            crate::grants::now_ms,
        ));
        n.mesh.set_flow_checks(Arc::clone(&checks));
        keep(&n, "b", &s);
        let req = v1::CommandRequest {
            command: Some(Cmd::FlowCheckRun(v1::FlowCheckRun {
                project_id: P.into(),
                flow_sha256: s.flow_sha256.clone(),
                step_id: "tests".into(),
                task_id: "t-1".into(),
                agent_id: "b".into(),
                run_id: vec![7; 16],
                statement: Some(s.clone()),
            })),
            ..Default::default()
        };
        let (tx, rx) = std::sync::mpsc::channel();
        n.mesh
            .take_shared_flow_check(&req, Box::new(move |r| tx.send(r).unwrap()))
            .unwrap();
        assert_eq!(checks.running(), 1);
        let end = |project: &str, run: u8| {
            n.mesh.take_shared_flow(&v1::CommandRequest {
                command: Some(Cmd::FlowCheckEnd(v1::FlowCheckEnd {
                    project_id: project.into(),
                    flow_sha256: s.flow_sha256.clone(),
                    run_id: vec![run; 16],
                })),
                ..Default::default()
            })
        };
        let e = end("elsewhere", 7).expect_err("not a shared project");
        assert_eq!(e.code.as_str(), "protocol.invalid_message");
        let empty = v1::CommandOk {
            result: Some(v1::command_ok::Result::Empty(v1::Empty {})),
        };
        assert_eq!(end(P, 8).unwrap(), empty, "another run: a no-op");
        assert_eq!(checks.running(), 1, "another run's end leaves it running");
        assert!(rx.try_recv().is_err());
        assert_eq!(end(P, 7).unwrap(), empty);
        // Ended with no answer: the answer's sender is dropped with the check's thread, so it never reads as a pass.
        assert!(matches!(
            rx.recv_timeout(std::time::Duration::from_secs(15)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        ));
        assert_eq!(checks.running(), 0);
    }

    /// ADR-0185 step 09b: the check of a pinned flow's task runs for the agent this node gave it to, the statement vouched in the
    /// specialist domain (the one of what this node keeps), and only while that agent runs the pinned run; a restarted agent holds no
    /// check, and a statement other than the one kept is refused as for any flow.
    #[test]
    fn a_pinned_flows_check_runs_only_for_the_pinned_agent_still_running_the_pinned_run() {
        let n = node("pinned-check");
        let argv = if cfg!(windows) {
            r#"["cmd", "/C", "exit 0"]"#
        } else {
            r#"["sh", "-c", "exit 0"]"#
        };
        let bytes = format!(
            "format = 1\nname = \"triage\"\nslots = [\"developer\"]\n\n\
             [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n\
             [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"tests\"\n\n\
             [[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = {argv}\ntimeout_s = 60\nnext = \"passed\"\n\n\
             [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"take\"\nif_false = \"take\"\n"
        )
        .into_bytes();
        assert!(agora_core::flow::parse(&bytes).is_ok());
        // The owner's pinned enable: the developer slot is the agent `b` (first run 7), pinned to run 4, signed in the specialist domain.
        let mut s = with_flow(&n.owner, flow(&n.owner, P, "b", NOW + HOUR, false), bytes);
        s.bindings = vec![v1::FlowRoleBinding {
            slot: "developer".into(),
            to: Some(To::Agent(identity("n", "b", 7))),
        }];
        let mut enable = v1::SpecialistFlowEnable {
            statement: Some(s.clone()),
            pins: vec![v1::SpecialistFlowBinding {
                slot: "developer".into(),
                role: Some(v1::SpecialistRevision { id: 1, revision: 1 }),
                run_id: vec![4; 16],
            }],
            expected_team_version: 2,
        };
        s.signature = n
            .owner
            .sign(
                &ring::rand::SystemRandom::new(),
                &agora_protocol::flow::specialist_message(&enable, s.issued_at_ms).unwrap(),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        enable.statement = Some(s.clone());
        let checkout = n.dir.join("checkout");
        std::fs::create_dir_all(&checkout).unwrap();
        // The run `b` runs now, as the supervisor would say it.
        let running = Arc::new(std::sync::atomic::AtomicU8::new(4));
        let (mesh, grants, vouch_mesh, vouch_grants, now_running) = (
            Arc::downgrade(&n.mesh),
            Arc::clone(&n.grants),
            Arc::downgrade(&n.mesh),
            Arc::clone(&n.grants),
            Arc::clone(&running),
        );
        n.mesh
            .set_flow_checks(Arc::new(crate::flow_checks::FlowChecks::new(
                crate::flow_checks::Sources {
                    policy: Box::new(|| "give_and_check"),
                    in_force: n.mesh.flows_in_force(),
                    vouched: Box::new(move |s, now| match vouch_mesh.upgrade() {
                        Some(m) => m.vouch_flow(&vouch_grants, s, now),
                        None => grants.flow_statement_vouched(s, now),
                    }),
                    holder: Box::new(move |agent, project, task| {
                        let m = mesh.upgrade().ok_or("checkout")?;
                        let held = m.flow_task_holder(project, task).ok_or("checkout")?;
                        let run = [now_running.load(std::sync::atomic::Ordering::SeqCst); 16];
                        if held.as_str() != agent
                            || !m.holds_pinned_run(project, "n", agent, Some(run))
                        {
                            return Err("checkout");
                        }
                        Ok(crate::flow_checks::Holder {
                            checkout: checkout.clone(),
                            sandbox: None,
                            git_file: None,
                            run: Some([7; 16]),
                        })
                    }),
                    holds: Box::new(|_, _, _| true),
                    spend: Box::new(|_, _| Ok(())),
                    redact: Box::new(|t| t.to_string()),
                    path: std::env::var_os("PATH"),
                    home: std::env::var_os("HOME"),
                },
                crate::grants::now_ms,
            )));
        let run = |statement: &v1::FlowStatement, id: u8| {
            let req = v1::CommandRequest {
                command: Some(Cmd::FlowCheckRun(v1::FlowCheckRun {
                    project_id: P.into(),
                    flow_sha256: statement.flow_sha256.clone(),
                    step_id: "tests".into(),
                    task_id: "t-1".into(),
                    agent_id: "b".into(),
                    run_id: vec![id; 16],
                    statement: Some(statement.clone()),
                })),
                ..Default::default()
            };
            let (tx, rx) = std::sync::mpsc::channel();
            n.mesh
                .take_shared_flow_check(&req, Box::new(move |r| tx.send(r).unwrap()))
                .map(|()| rx)
        };
        let refused = |r: Result<std::sync::mpsc::Receiver<_>, Error>| {
            let e = r.expect_err("refused");
            let reason = match e.params.get("reason").or_else(|| e.params.get("field")) {
                Some(agora_protocol::ParamValue::Str(s)) => s.clone(),
                _ => String::new(),
            };
            (e.code.as_str().to_string(), reason)
        };
        n.mesh.take_team_statement(&team(P, "b")).unwrap();
        let teams = n.mesh.hub_statements().unwrap();
        teams.take_specialist_flow(&enable, NOW).unwrap();
        assert!(teams
            .record_flow_give(P, &s.flow_sha256, "t-1", "b")
            .unwrap());
        // The agent was restarted since the pin: no holder.
        running.store(9, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            refused(run(&s, 1)),
            pair("flow.check_refused", "checkout"),
            "a restarted agent"
        );
        running.store(4, std::sync::atomic::Ordering::SeqCst);
        let other = with_flow(
            &n.owner,
            s.clone(),
            b"format = 1\nname = \"other\"\n".to_vec(),
        );
        assert_eq!(
            refused(run(&other, 1)),
            pair("flow.stale_version", ""),
            "only with the statement this node keeps"
        );
        let answer = run(&s, 2)
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap();
        assert_eq!(
            (answer.run_id, answer.outcome, answer.exit_status),
            (vec![2; 16], true, 0),
            "the pinned run, vouched in the specialist domain"
        );
        teams.drop_flow(P, &s.flow_sha256).unwrap();
        assert_eq!(refused(run(&s, 3)), pair("flow.not_enabled", ""), "stopped");
    }

    /// ADR-0169 Amendment A decision 2: on a machine whose `signed_commands` gates typing, a flow's give also needs a live person grant
    /// covering its target, as any routed dispatch does; the owner's flow does not stand in for it.
    #[test]
    fn a_carried_flow_give_needs_a_person_grant_where_typing_is_gated() {
        let n = node("gated");
        let s = flow(&n.owner, P, "b", NOW + HOUR, false);
        let gated = crate::grants::Grants::new(
            "n",
            Arc::new(crate::approvals::NodeApprovals::new("n", Box::new(Nobody))),
            crate::grants::SignedCommands(vec!["terminal.input".into()]),
        );
        assert_eq!(
            gated
                .gate(&Cmd::TaskDispatch(give(&s, "developer", "b")), NOW)
                .unwrap_err()
                .code,
            ErrorCode::ApprovalGrantRequired
        );
    }

    /// ADR-0169 Amendment A decision 2: a running agent that acts without asking is given the flow's work only when the statement
    /// includes such agents; with it, the give passes every check and asks the rates (here spent).
    #[test]
    fn a_carried_flow_give_to_an_agent_that_skips_permissions_needs_the_statement_to_say_so() {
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
        for skips in [false, true] {
            let dir = dir_of(if skips { "skips-yes" } else { "skips-no" });
            let repo = dir.join("proj");
            std::fs::create_dir_all(&repo).unwrap();
            for args in [
                &["init", "-q", "-b", "main"][..],
                &[
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "maintenance.auto=false",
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
            let begun = super::super::execute::execute(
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
            let Some(v1::command_ok::Result::AgentStart(begun)) = begun.result else {
                panic!("not a start");
            };
            let target = begun.agent_id;
            // The agent names the project by its checkout's id, as the hub's statements do.
            let project = n
                .ctx
                .sup()
                .list()
                .into_iter()
                .find(|v| v.id.as_str() == target)
                .unwrap()
                .project;
            statements(&n, &project);
            started(&n, &project, &target, 7);
            let s = flow(&n.owner, &project, &target, NOW + HOUR, skips);
            keep(&n, &target, &s);
            let given = hub_flow_dispatch(
                &n.ctx,
                &give(&s, "developer", &target),
                NOW,
                true,
                &mut |_, _| false,
            );
            let expected = if skips {
                pair("mesh.rate_limited", "")
            } else {
                pair("flow.policy_off", "skip_permissions")
            };
            assert_eq!(code(given), expected, "include_skip_permissions = {skips}");
            let _ = super::super::execute::execute(
                &n.ctx,
                &Cmd::AgentStop(v1::AgentStop {
                    agent_id: target,
                    ..Default::default()
                }),
            );
        }
    }

    /// `s` with `bytes` as its flow and `nonce`, signed by `key` in the domain of a flow enabled beside the others (ADR-0169 Amendment D:
    /// it replaces none).
    fn added(
        key: &EcdsaKeyPair,
        mut s: v1::FlowStatement,
        bytes: Vec<u8>,
        nonce: &str,
    ) -> v1::FlowStatement {
        s.flow_sha256 = ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .to_vec();
        s.flow = bytes;
        s.nonce = nonce.into();
        s.replaces_flow_sha256 = Vec::new();
        s.signature = key
            .sign(
                &ring::rand::SystemRandom::new(),
                &agora_protocol::flow::message_v2_of(&s),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        s
    }

    /// ADR-0169 Amendment D (t-11088 b4c, t-11855): on a node that keeps several flows of a project, a give and a check of a flow other
    /// than the one enabled last are each held to their own flow: the give passes every check of this node and reaches the rates, and
    /// the check runs with that flow's statement and answers. On a node that keeps only the last (a later statement replaced every
    /// flow), the same give and check are refused `flow.stale_version`, with no rate asked.
    #[test]
    fn a_give_and_a_check_of_a_flow_not_enabled_last_are_held_to_their_own_flow() {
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
        for several in [true, false] {
            let dir = dir_of(if several {
                "several-flows"
            } else {
                "last-flow"
            });
            let repo = dir.join("proj");
            std::fs::create_dir_all(&repo).unwrap();
            for args in [
                &["init", "-q", "-b", "main"][..],
                &[
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "maintenance.auto=false",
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
                    "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = [\"sh\"]\n",
                )
                .unwrap(),
            );
            let n = node_with(dir, sup, repo.clone());
            let begun = super::super::execute::execute(
                &n.ctx,
                &Cmd::AgentStart(v1::AgentStart {
                    project_id: P.into(),
                    kind: "shell".into(),
                    ..Default::default()
                }),
            )
            .unwrap();
            let Some(v1::command_ok::Result::AgentStart(begun)) = begun.result else {
                panic!("not a start");
            };
            let target = begun.agent_id;
            let project = n
                .ctx
                .sup()
                .list()
                .into_iter()
                .find(|v| v.id.as_str() == target)
                .unwrap()
                .project;
            statements(&n, &project);
            started(&n, &project, &target, 7);
            // Two flows of one project, each with a check; they differ in the check's time limit only.
            let bytes = |timeout_s: u32| {
                format!(
                    "format = 1\nname = \"triage\"\nslots = [\"developer\"]\n\n\
                     [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n\
                     [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"tests\"\n\n\
                     [[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = [\"sh\", \"-c\", \"exit 0\"]\ntimeout_s = {timeout_s}\nnext = \"passed\"\n\n\
                     [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"take\"\nif_false = \"take\"\n"
                )
                .into_bytes()
            };
            let first = with_flow(
                &n.owner,
                flow(&n.owner, &project, &target, NOW + HOUR, false),
                bytes(60),
            );
            keep(&n, &target, &first);
            let teams = n.mesh.hub_statements().unwrap();
            // One statement makes one team version: the team moves to 4, and the later flow is enabled at it.
            let mut moved = team(&project, &target);
            moved.team_version = 4;
            n.mesh.take_team_statement(&moved).unwrap();
            let at_4 = |mut s: v1::FlowStatement| {
                s.team_version = 4;
                s
            };
            let last = if several {
                added(
                    &n.owner,
                    at_4(first.clone()),
                    bytes(61),
                    "fedcba9876543210fedcba9876543210",
                )
            } else {
                // A statement in the first domain replaces every flow kept: this node keeps the last one only.
                let mut s = at_4(first.clone());
                s.nonce = "fedcba9876543210fedcba9876543210".into();
                with_flow(&n.owner, s, bytes(61))
            };
            teams.take_flow(&last, NOW).unwrap();
            assert_eq!(
                teams.shared_flow_by(&project, &first.flow_sha256).is_some(),
                several,
                "the first flow is kept beside the last: {several}"
            );
            assert!(teams.shared_flow_by(&project, &last.flow_sha256).is_some());
            // The give names its flow and the team version kept now.
            let mut under_first = give(&first, "developer", &target);
            under_first.flow_give.as_mut().unwrap().team_version = 4;
            let asked = std::cell::Cell::new(0);
            let given = hub_flow_dispatch(&n.ctx, &under_first, NOW, true, &mut |giver, _| {
                assert_eq!(giver, "flow:triage");
                asked.set(asked.get() + 1);
                false
            });
            if several {
                assert_eq!(
                    code(given),
                    pair("mesh.rate_limited", ""),
                    "every check passed"
                );
                assert_eq!(asked.get(), 1);
            } else {
                assert_eq!(code(given), pair("flow.stale_version", ""));
                assert_eq!(asked.get(), 0, "no rate spent on a refused give");
            }
            // The check: as the hub asks for it once the give is recorded here (decision 4's holder).
            let (mesh, grants) = (Arc::downgrade(&n.mesh), Arc::clone(&n.grants));
            let checkout = repo.clone();
            n.mesh
                .set_flow_checks(Arc::new(crate::flow_checks::FlowChecks::new(
                    crate::flow_checks::Sources {
                        policy: Box::new(|| "give_and_check"),
                        in_force: n.mesh.flows_in_force(),
                        vouched: Box::new(move |s, now| grants.flow_statement_vouched(s, now)),
                        holder: Box::new(move |agent, project, task| {
                            let held = mesh
                                .upgrade()
                                .and_then(|m| m.flow_task_holder(project, task))
                                .ok_or("checkout")?;
                            if held.as_str() != agent {
                                return Err("checkout");
                            }
                            Ok(crate::flow_checks::Holder {
                                checkout: checkout.clone(),
                                sandbox: None,
                                git_file: None,
                                run: Some([7; 16]),
                            })
                        }),
                        holds: Box::new(|_, _, _| true),
                        spend: Box::new(|_, _| Ok(())),
                        redact: Box::new(|t| t.to_string()),
                        path: std::env::var_os("PATH"),
                        home: std::env::var_os("HOME"),
                    },
                    crate::grants::now_ms,
                )));
            // Decision 4's holder: the give is recorded under the first flow where that flow is kept. Where only the last is kept the
            // first records nothing, so the task's give is recorded under the last: the holder look would pass, and the refusal below is
            // the flow in force, never a missing record (which is `flow.check_refused` `checkout`).
            assert_eq!(
                teams
                    .record_flow_give(&project, &first.flow_sha256, "t-1", &target)
                    .unwrap(),
                several
            );
            if !several {
                assert!(teams
                    .record_flow_give(&project, &last.flow_sha256, "t-1", &target)
                    .unwrap());
            }
            let req = v1::CommandRequest {
                command: Some(Cmd::FlowCheckRun(v1::FlowCheckRun {
                    project_id: project.clone(),
                    flow_sha256: first.flow_sha256.clone(),
                    step_id: "tests".into(),
                    task_id: "t-1".into(),
                    agent_id: target.clone(),
                    run_id: vec![5; 16],
                    statement: Some(first.clone()),
                })),
                ..Default::default()
            };
            let (tx, rx) = std::sync::mpsc::channel();
            let taken = n
                .mesh
                .take_shared_flow_check(&req, Box::new(move |r| tx.send(r).unwrap()));
            if several {
                taken.unwrap();
                let answer = rx
                    .recv_timeout(std::time::Duration::from_secs(20))
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    (answer.run_id, answer.outcome, answer.exit_status),
                    (vec![5; 16], true, 0)
                );
            } else {
                assert_eq!(taken.unwrap_err().code, ErrorCode::FlowStaleVersion);
            }
            let _ = super::super::execute::execute(
                &n.ctx,
                &Cmd::AgentStop(v1::AgentStop {
                    agent_id: target,
                    ..Default::default()
                }),
            );
        }
    }

    /// ADR-0185 step 09a: a pinned flow's give the hub carries is checked by this node in the specialist domain, with the pins the owner
    /// signed: a pinned slot is given to the agent the statement names and to no one else of its role, and only while that agent runs
    /// the pinned run; a slot without a pin is bound as for an ordinary flow. Every refusal comes before the rates, and an agent that
    /// passes every check reaches them (here spent), as in the ordinary case.
    #[test]
    fn a_carried_pinned_give_goes_only_to_the_pinned_agent_running_the_pinned_run() {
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
        let dir = dir_of("pinned");
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "maintenance.auto=false",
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
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let n = node_with(dir, sup, repo);
        let begun = super::super::execute::execute(
            &n.ctx,
            &Cmd::AgentStart(v1::AgentStart {
                project_id: P.into(),
                kind: "shell".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let Some(v1::command_ok::Result::AgentStart(begun)) = begun.result else {
            panic!("not a start");
        };
        let target = begun.agent_id;
        let view = n
            .ctx
            .sup()
            .list()
            .into_iter()
            .find(|v| v.id.as_str() == target)
            .unwrap();
        let (project, run) = (view.project, view.run_id.unwrap());
        assert_eq!(
            crate::control::supervisor_run(&n.ctx, &AgentId::new(target.clone())),
            Some(run),
            "the run the supervisor says is the one the pins are held to"
        );
        statements(&n, &project);
        started(&n, &project, &target, 7);
        started(&n, &project, "c", 8);
        // Two developers of this node in the team: the pinned agent and `c`, who is not pinned.
        let mut team = team(&project, &target);
        team.upserted.push(v1::TeamMember {
            agent: Some(identity("n", "c", 8)),
            role: v1::TeamRole::Developer as i32,
            bound_run_id: Vec::new(),
        });
        n.mesh.take_team_statement(&team).unwrap();
        let ordinary = flow(&n.owner, &project, &target, NOW + HOUR, false);
        let mut pinned = ordinary.clone();
        pinned.bindings = vec![
            v1::FlowRoleBinding {
                slot: "developer".into(),
                to: Some(To::Role(v1::TeamRole::Developer as i32)),
            },
            v1::FlowRoleBinding {
                slot: "pinned".into(),
                to: Some(To::Agent(identity("n", &target, 7))),
            },
            v1::FlowRoleBinding {
                slot: "reviewer".into(),
                to: Some(To::Role(v1::TeamRole::Reviewer as i32)),
            },
        ];
        // ADR-0169 Amendment D (t-11088 b4c): at team version `version`; a flow told stopped comes back only newer.
        let sign_at = |version: u64, run: [u8; 16], domain_ordinary: bool| {
            let mut s = pinned.clone();
            s.team_version = version;
            let mut e = v1::SpecialistFlowEnable {
                statement: Some(s.clone()),
                pins: vec![v1::SpecialistFlowBinding {
                    slot: "pinned".into(),
                    role: Some(v1::SpecialistRevision { id: 1, revision: 1 }),
                    run_id: run.to_vec(),
                }],
                expected_team_version: version - 1,
            };
            let message = if domain_ordinary {
                agora_protocol::flow::message_of(&s)
            } else {
                agora_protocol::flow::specialist_message(&e, s.issued_at_ms).unwrap()
            };
            s.signature = n
                .owner
                .sign(&ring::rand::SystemRandom::new(), &message)
                .unwrap()
                .as_ref()
                .to_vec();
            e.statement = Some(s);
            e
        };
        let teams = n.mesh.hub_statements().unwrap();
        let spent = std::cell::Cell::new(0);
        let r = |d: &v1::TaskDispatch| {
            hub_flow_dispatch(&n.ctx, d, NOW, true, &mut |_, _| {
                spent.set(spent.get() + 1);
                false
            })
        };
        // A give at the team version the hub keeps, the one each enable was made at here.
        let at = |slot: &str, agent: &str, e: &v1::SpecialistFlowEnable| {
            let s = e.statement.as_ref().unwrap();
            let mut d = give(s, slot, agent);
            if let Some(g) = d.flow_give.as_mut() {
                g.team_version = s.team_version;
            }
            d
        };
        // Another run than the one the agent runs: refused for the run, with nothing spent.
        let sign = |run: [u8; 16], domain_ordinary: bool| sign_at(3, run, domain_ordinary);
        let moved = sign([9; 16], false);
        teams.take_specialist_flow(&moved, NOW).unwrap();
        assert_eq!(
            code(r(&at("pinned", &target, &moved))),
            pair("flow.stale_version", ""),
            "the pinned run is not the one running"
        );
        // The run it runs: every check passes and the rates are asked.
        let good = sign_at(4, run, false);
        assert!(teams
            .drop_flow(&project, &moved.statement.as_ref().unwrap().flow_sha256)
            .unwrap());
        team.team_version = 4;
        n.mesh.take_team_statement(&team).unwrap();
        teams.take_specialist_flow(&good, NOW + 1).unwrap();
        let mut same = good.clone();
        assert_eq!(
            code(r(&at("pinned", &target, &good))),
            pair("mesh.rate_limited", ""),
            "pinned agent, pinned run"
        );
        assert_eq!(spent.get(), 1);
        // Another developer of the same role is never given a pinned slot: the identity is the statement's, not the role's.
        assert_eq!(
            code(r(&at("pinned", "c", &good))),
            pair("protocol.invalid_message", "agent_id"),
            "no role fallback for a pinned slot"
        );
        // A slot the owner did not pin is bound as for an ordinary flow, by role: the other developer passes the slot (it does not
        // run here, so it stops at that), the reviewer slot binds no one.
        assert_eq!(
            code(r(&at("developer", "c", &good))),
            pair("agent.not_found", "c"),
            "an unpinned slot goes by its role"
        );
        assert_eq!(
            code(r(&at("developer", &target, &good))),
            pair("mesh.rate_limited", "")
        );
        assert_eq!(
            code(r(&at("reviewer", &target, &good))),
            pair("protocol.invalid_message", "agent_id")
        );
        assert_eq!(spent.get(), 2, "only the two that passed every check");
        // The statement signed in the ordinary domain is not a pinned flow's: this node does not keep it, and the give stays as it was.
        same.statement = sign_at(4, run, true).statement;
        assert!(teams.take_specialist_flow(&same, NOW + 2).is_err());
        assert_eq!(
            code(r(&at("pinned", &target, &good))),
            pair("mesh.rate_limited", ""),
            "the flow kept is unchanged"
        );
        // Ended by this node's clock.
        assert_eq!(
            code(hub_flow_dispatch(
                &n.ctx,
                &at("pinned", &target, &good),
                NOW + HOUR,
                true,
                &mut |_, _| true
            )),
            pair("flow.not_enabled", "")
        );
        assert!(teams.kept(&project).unwrap().flow_given.is_empty());
        let _ = super::super::execute::execute(
            &n.ctx,
            &Cmd::AgentStop(v1::AgentStop {
                agent_id: target,
                ..Default::default()
            }),
        );
    }
}
