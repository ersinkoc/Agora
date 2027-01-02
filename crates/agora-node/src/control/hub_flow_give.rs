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
    // Before the statement is read: a Stop from here on ends this give for good (t-15866).
    let flow_ends = mesh.dispatches().flow_ends(&project, &sha256);
    // ADR-0169 Amendment H decision 6 (t-17356): same guard for a one-card Stop arriving mid-give.
    let flow_task_ends = mesh
        .dispatches()
        .flow_task_ends(&project, &sha256, &d.task_id);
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
    } else if !crate::mesh_server::hub_team::bound_to_slot(
        s,
        &members,
        &give.slot,
        &ctx.node_id,
        target.as_str(),
        &first_run,
    ) {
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
    if as_many_at_work(ctx, mesh, teams, s, &project, &target) {
        // Not now: an agent may still be at a card that is no longer the flow's. The hub asks again.
        return Err(Error::new(ErrorCode::MeshRateLimited));
    }
    let giver = format!("flow:{}", s.name);
    if !within_rates(&giver, &project) {
        return Err(Error::new(ErrorCode::MeshRateLimited));
    }
    test_pause("claim");
    let tag = crate::task_dispatch::LeaderTag {
        with_skips: s.include_skip_permissions,
        flow_ends,
        project: project.clone(),
        grant_version: team_version,
        expires_at_ms: s.expires_at_ms,
        flow: Some(sha256),
        run: pin.and_then(|p| <[u8; 16]>::try_from(p.run_id.as_slice()).ok()),
    };
    // ADR-0130 Amendment B: the hub's reference goes into the claim with the agent's run.
    let mut claim = |project: &str, agent: &AgentId| {
        let run = ctx.sup().live_run_id(agent);
        let reference = run
            .filter(|_| !d.dispatch_ref.is_empty())
            .map(|run| (d.dispatch_ref.as_slice(), run));
        let displaced = note_give(teams, &tag, &d.task_id, agent, &first_run)?;
        let claimed = mesh
            .dispatch_claim_at(project, agent, &d.task_id, reference, 0, Some(sha256))
            .inspect_err(|e| claim_failed(teams, &tag, &d.task_id, agent, displaced, e));
        teams.give_claimed(&tag.project, &d.task_id);
        let claimed = claimed?;
        test_pause("record");
        let given = crate::task_dispatch::Given {
            agent: agent.clone(),
            task_id: d.task_id.clone(),
            shared: claimed.shared,
            anchor: claimed.anchor.clone(),
            leader: Some(tag.clone()),
        };
        // Before its prompt goes anywhere: the flow or this card may have been stopped, or run out, while the card was claimed.
        if !super::flow::flow_give_stands(ctx, mesh, &given, crate::grants::now_ms())
            || mesh
                .dispatches()
                .flow_task_ends(project, &sha256, &d.task_id)
                != flow_task_ends
        {
            mesh.give_back_with_reason(&given, v1::DispatchFailureReason::FlowStopped);
            return Err(Error::new(ErrorCode::FlowNotEnabled));
        }
        Ok(claimed)
    };
    let ok = super::actions::task_dispatch_claiming(
        ctx,
        &v1::TaskDispatch {
            by_user: giver,
            flow_give: None,
            ..d.clone()
        },
        Some(tag.clone()),
        Some(&mut claim),
    )?;
    // t-15866: by the end signed last, if the owner started the flow again meanwhile.
    let ends = mesh
        .flow_statement_kept(true, &project, &sha256)
        .map_or(s.expires_at_ms, |kept| kept.expires_at_ms);
    if crate::grants::now_ms() >= ends {
        super::flow::withdraw_flow_gives(ctx, &project, &sha256);
        return Err(Error::new(ErrorCode::FlowNotEnabled));
    }
    // Stopped between the look above and its prompt being held: a new start since then does not bring it back.
    if mesh.dispatches().flow_ends(&project, &sha256) != flow_ends {
        super::flow::withdraw_lapsed_flow_gives(ctx, &|| true);
    } else if mesh
        .dispatches()
        .flow_task_ends(&project, &sha256, &d.task_id)
        != flow_task_ends
    {
        super::flow::withdraw_flow_task_gives(ctx, &project, &sha256, &d.task_id);
    }
    Ok(ok)
}

/// ADR-0169 Amendment G, build step d: whether as many agents of this machine other than `target` work on cards of the flow `s` as its owner
/// signed at once, by this node's own records and never by the hub's word. An agent counts while its card is not over for it here and it is
/// in a turn or has a prompt on its way; after a restart of the node it counts from its next give on. A flow of one card is as before.
fn as_many_at_work(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    teams: &crate::mesh_server::hub_team::HubTeams,
    s: &v1::FlowStatement,
    project: &str,
    target: &AgentId,
) -> bool {
    let at_once = agora_core::flow::parse(&s.flow).map_or(1, |flow| usize::from(flow.at_once));
    if at_once < 2 {
        return false;
    }
    let given = teams.flow_gives_of(project, &s.flow_sha256);
    let mut others: Vec<AgentId> = mesh
        .dispatches()
        .shared_running()
        .into_iter()
        .filter(|(agent, task)| {
            agent != target && given.iter().any(|(t, a)| t == task && a == agent.as_str())
        })
        .map(|(agent, _)| agent)
        .collect();
    others.dedup();
    let live = ctx.sup().list();
    others.retain(|agent| live.iter().any(|v| v.running && v.id == *agent));
    let at_work = |agent: &&AgentId| !super::flow::free_for_a_give(ctx, mesh, agent);
    others.iter().filter(at_work).count() >= at_once
}

/// t-15678: the give is recorded as this agent's before the card is claimed, since a check of the card runs only for the agent recorded
/// here (decision 4). When it cannot be, nothing is claimed: the hub's run still stands at its give and makes it again
/// (`flow.not_enabled` when the flow is no longer kept, `board.not_saved` when the record was not written). A record whose claim is
/// refused, or that the hub took back because its prompt never went out, is dropped again; a refused claim also puts back what the
/// record took the place of.
fn note_give(
    teams: &crate::mesh_server::hub_team::HubTeams,
    tag: &crate::task_dispatch::LeaderTag,
    task: &str,
    agent: &AgentId,
    first_run: &str,
) -> Result<crate::mesh_server::hub_team::Displaced, Error> {
    let sha256 = tag.flow.ok_or_else(|| invalid("flow_give"))?;
    match teams.note_flow_give(&tag.project, &sha256, task, agent.as_str(), first_run) {
        Ok(Some(displaced)) => Ok(displaced),
        Ok(None) => Err(Error::new(ErrorCode::FlowNotEnabled)),
        Err(_) => {
            Err(Error::new(ErrorCode::BoardNotSaved).with("project_id", tag.project.as_str()))
        }
    }
}

/// The claim of a give this node recorded came back with `e`: a refusal drops the record and puts back what it `displaced`. No answer is
/// no refusal: the hub may have taken the claim, and then asks for this card's checks here.
fn claim_failed(
    teams: &crate::mesh_server::hub_team::HubTeams,
    tag: &crate::task_dispatch::LeaderTag,
    task: &str,
    agent: &AgentId,
    displaced: crate::mesh_server::hub_team::Displaced,
    e: &Error,
) {
    let Some(sha256) = tag.flow.filter(|_| e.code != ErrorCode::BoardUnavailable) else {
        return;
    };
    teams.forget_flow_give(&tag.project, &sha256, task, agent.as_str(), displaced);
}

/// A test seam, compiled into a debug build only (a release build has neither the variable's name nor the code that reads it):
/// `AGORA_TEST_FLOW_GIVE_PAUSE` names a file of lines `<at> <ms>`. A carried flow's give at `claim` (before this node claims the card)
/// or `record` (after the record and the claim, before the prompt) whose `at` the first line names takes that line off, adds `<at>` to the file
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
    /// Far ahead of any computer's clock (the year 2096): some of these tests ask what reads the real one, and nothing here may have
    /// ended by then (t-17803).
    const NOW: u64 = 4_000_000_000_000;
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

    /// A daemon that pauses, or not, and gives nothing.
    #[derive(Default)]
    struct Pauses(std::sync::atomic::AtomicBool);

    impl crate::mesh_server::flow_driver::FlowGives for Pauses {
        fn flow_give(
            &self,
            _: &mut crate::mesh_server::flow_driver::FlowGive<'_>,
        ) -> Result<AgentId, crate::mesh_server::flow_driver::FlowGiveRefusal> {
            Err(crate::mesh_server::flow_driver::FlowGiveRefusal::Wait(
                "agent",
            ))
        }
        fn pins_hold(&self, _: &str, _: &v1::SpecialistFlowEnable) -> bool {
            true
        }
        fn pausing(&self, _: &str, _: &str) -> bool {
            self.0.load(std::sync::atomic::Ordering::SeqCst)
        }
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

    /// ADR-0169 Amendment G, build step d: a machine counts for itself. With two cards at once signed and two of its agents at work for the flow,
    /// a give to a third waits, whatever the hub thinks; not once one of the two is through, and not for a card of another flow.
    #[test]
    #[cfg(unix)]
    fn a_machine_takes_no_more_cards_at_once_than_the_owner_signed() {
        for (tag, at_once, third) in [
            ("two", "at_once = 2\n", false),
            ("three", "at_once = 3\n", true),
            ("one", "", true),
        ] {
            let dir = dir_of(&format!("at-once-{tag}"));
            let repo = dir.join("proj");
            std::fs::create_dir_all(&repo).unwrap();
            let project = agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap();
            let mut sup = supervisor();
            let manifest = "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = [\"sh\"]\n";
            sup.register(agora_adapters::Manifest::parse(manifest).unwrap());
            let mut agents = Vec::new();
            for name in ["one", "two", "three"] {
                let request = crate::supervisor::StartRequest {
                    kind: "shell".into(),
                    checkout: repo.clone(),
                    worktree_root: repo.clone(),
                    name: name.into(),
                    base: None,
                };
                let at = std::time::Instant::now();
                agents.push(
                    sup.start_in_directory(&request, project.clone(), at)
                        .unwrap(),
                );
            }
            let project = project.to_string();
            let n = node_with(dir, sup, repo);
            statements(&n, &project);
            for agent in &agents {
                started(&n, &project, agent.as_str(), 7);
            }
            let mut team = team(&project, agents[0].as_str());
            for agent in &agents[1..] {
                let mut member = team.upserted[1].clone();
                member.agent = Some(identity("n", agent.as_str(), 7));
                team.upserted.push(member);
            }
            n.mesh.take_team_statement(&team).unwrap();
            let text = |at_once: &str| {
                format!(
                "format = 1\n{at_once}name = \"triage\"\nslots = [\"developer\"]\n\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n\
                 [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"take\"\n"
            )
            };
            let target = agents[0].as_str();
            let signed = |at_once: &str| {
                let s = flow(&n.owner, &project, target, NOW + HOUR, true);
                with_flow(&n.owner, s, text(at_once).into_bytes())
            };
            let teams = n.mesh.hub_statements().unwrap();
            // Whether the give got as far as the rates, which are asked last.
            let let_in = |s: &v1::FlowStatement| {
                let mut asked = false;
                let mut rates = |_: &str, _: &str| {
                    asked = true;
                    false
                };
                let mut d = give(s, "developer", target);
                d.task_id = "t-9".into();
                let given = hub_flow_dispatch(&n.ctx, &d, NOW, true, &mut rates);
                assert_eq!(code(given), pair("mesh.rate_limited", ""));
                asked
            };
            let s = signed(at_once);
            teams.take_flow(&s, NOW).unwrap();
            assert!(let_in(&s), "{at_once}: nobody works for it yet");
            let mut on_the_way = Vec::new();
            for (agent, task) in agents[1..].iter().zip(["t-1", "t-2"]) {
                let noted = teams.record_flow_give(&project, &s.flow_sha256, task, agent.as_str());
                assert!(noted.unwrap());
                n.mesh.dispatches().claimed(agent, task, true);
                // Its prompt is on its way.
                let now = std::time::Instant::now();
                on_the_way.push(n.mesh.dispatches().reserve(agent, now).unwrap());
            }
            assert_eq!(let_in(&s), third, "{at_once}");
            // The owner stops one card (Amendment H): its agent works on, but no longer for the flow. The other card counts as before.
            let stop = v1::CommandRequest {
                command: Some(Cmd::FlowStop(v1::FlowStop {
                    project_id: project.clone(),
                    flow_sha256: s.flow_sha256.clone(),
                    task_id: "t-1".into(),
                })),
                ..Default::default()
            };
            n.mesh.take_shared_flow(&stop).unwrap();
            assert!(let_in(&s), "{at_once}: one is stopped");
            let still = n.mesh.dispatches().shared_running();
            assert!(still.contains(&(agents[1].clone(), "t-1".into())));
            let given = |teams: &crate::mesh_server::hub_team::HubTeams| {
                teams.flow_gives_of(&project, &s.flow_sha256)
            };
            let other = [("t-2".to_string(), agents[2].as_str().to_string())];
            assert_eq!(given(teams), other);
            // Given again after the person's To do, it counts again.
            let again = agents[1].as_str();
            let noted = teams.record_flow_give(&project, &s.flow_sha256, "t-1", again);
            assert!(noted.unwrap());
            assert_eq!(let_in(&s), third, "{at_once}: given again");
            n.mesh.dispatches().task_over(&agents[1], "t-1");
            assert!(let_in(&s), "{at_once}: one is through");
            n.mesh.dispatches().task_over(&agents[2], "t-2");
            for (agent, token) in agents[1..].iter().zip(on_the_way) {
                n.mesh.dispatches().cancel(agent, token);
            }
        }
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
                    holder: Box::new(move |agent, project, task, _flow| {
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
                    holds: Box::new(|_, _, _, _| true),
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

    /// ADR-0169 Amendment K (t-15843): the flow gave card `t-1` to agent `a` of this node; `a` handed it on to `b`, bound to the same slot,
    /// and `b` reported it itself through this node. The hub's check of the card then runs for `b` (before Amendment K it was refused as
    /// `checkout`, and the run paused). After the board took `a`'s handoff a check for `a` is refused; handed back and reported by `a`, it
    /// runs for `a` again.
    #[test]
    fn a_shared_flows_check_runs_for_the_agent_that_reported_the_card_it_was_handed() {
        let n = node("k-handed");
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
        let s = with_flow(&n.owner, flow(&n.owner, P, "a", NOW + HOUR, false), bytes);
        // Both agents are developers of the team the hub stated: a (first run 7) and b (first run 8).
        let mut statement = team(P, "a");
        statement.upserted.push(v1::TeamMember {
            agent: Some(identity("n", "b", 8)),
            role: v1::TeamRole::Developer as i32,
            bound_run_id: Vec::new(),
        });
        n.mesh.take_team_statement(&statement).unwrap();
        let teams = n.mesh.hub_statements().unwrap();
        teams.take_flow(&s, NOW).unwrap();
        let checkout = n.dir.join("checkout");
        std::fs::create_dir_all(&checkout).unwrap();
        let (mesh, grants) = (Arc::downgrade(&n.mesh), Arc::clone(&n.grants));
        n.mesh
            .set_flow_checks(Arc::new(crate::flow_checks::FlowChecks::new(
                crate::flow_checks::Sources {
                    policy: Box::new(|| "give_and_check"),
                    in_force: n.mesh.flows_in_force(),
                    vouched: Box::new(move |s, now| grants.flow_statement_vouched(s, now)),
                    // As the node's own (daemon/node.rs): the holder is judged by this node's records, for the check's flow.
                    holder: Box::new(move |agent, project, task, flow| {
                        if !mesh
                            .upgrade()
                            .is_some_and(|m| m.flow_holder_is(project, task, agent, flow))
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
                    holds: Box::new(|_, _, _, _| true),
                    spend: Box::new(|_, _| Ok(())),
                    redact: Box::new(|t| t.to_string()),
                    path: std::env::var_os("PATH"),
                    home: std::env::var_os("HOME"),
                },
                crate::grants::now_ms,
            )));
        let run = |agent: &str, id: u8| {
            let req = v1::CommandRequest {
                command: Some(Cmd::FlowCheckRun(v1::FlowCheckRun {
                    project_id: P.into(),
                    flow_sha256: s.flow_sha256.clone(),
                    step_id: "tests".into(),
                    task_id: "t-1".into(),
                    agent_id: agent.into(),
                    run_id: vec![id; 16],
                    statement: Some(s.clone()),
                })),
                ..Default::default()
            };
            let (tx, rx) = std::sync::mpsc::channel();
            n.mesh
                .take_shared_flow_check(&req, Box::new(move |r| tx.send(r).unwrap()))
                .map(|()| rx)
        };
        let passes = |agent: &str, id: u8| {
            let answer = run(agent, id)
                .unwrap_or_else(|e| panic!("{agent}: {e:?}"))
                .recv_timeout(std::time::Duration::from_secs(20))
                .unwrap()
                .unwrap();
            assert_eq!(
                (answer.run_id, answer.outcome),
                (vec![id; 16], true),
                "{agent}"
            );
        };
        let refused = |agent: &str, id: u8| {
            let e = run(agent, id).expect_err(agent);
            assert_eq!(
                (e.code.as_str(), e.params.get("reason")),
                (
                    "flow.check_refused",
                    Some(&agora_protocol::ParamValue::Str("checkout".into()))
                ),
                "{agent}"
            );
        };
        teams
            .note_flow_give(P, &s.flow_sha256, "t-1", "a", &hex(&[7; 16]))
            .unwrap()
            .unwrap();
        passes("a", 1);
        refused("b", 2);
        // b reported the card it was handed, itself, through this node.
        assert!(teams.note_report(P, "t-1", "b", &hex(&[8; 16])));
        passes("b", 3);
        // The board took a's handoff: no check of the card for a here any more.
        teams.forget_handed_on(P, "t-1", "a");
        refused("a", 4);
        passes("b", 5);
        // Handed back to a, which reports it: the check runs in a's place again.
        assert!(teams.note_report(P, "t-1", "a", &hex(&[7; 16])));
        passes("a", 6);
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
                holder: Box::new(move |_, _, _, _| {
                    Ok(crate::flow_checks::Holder {
                        checkout: checkout.clone(),
                        sandbox: None,
                        git_file: None,
                        run: Some([7; 16]),
                    })
                }),
                holds: Box::new(|_, _, _, _| true),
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
        // t-15712: while the agent is being paused the check does not begin, and the hub hears it as "not now".
        let gives = Arc::new(Pauses::default());
        n.mesh.set_flow_gives(Arc::clone(&gives) as Arc<_>);
        gives.0.store(true, std::sync::atomic::Ordering::SeqCst);
        let e = n
            .mesh
            .take_shared_flow_check(&req, Box::new(|_| ()))
            .expect_err("being paused");
        assert_eq!(e.code, ErrorCode::AgentPausing);
        assert_eq!(checks.running(), 0);
        gives.0.store(false, std::sync::atomic::Ordering::SeqCst);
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

    /// t-15678: a shared flow's held give is asked again before it is typed: it stands while this node keeps the flow and its signer is
    /// trusted, and is taken back under a policy that lets no flow in, and once the hub said that the flow was stopped.
    #[test]
    fn a_shared_flows_held_give_is_taken_back_once_the_flow_is_stopped_or_not_let_in() {
        use super::super::flow::withdraw_lapsed_flow_gives_at as lapsed;
        let n = node("held-shared");
        let s = flow(&n.owner, P, "b", NOW + HOUR, false);
        keep(&n, "b", &s);
        let b = AgentId::new("b");
        let hold = || {
            let d = n.mesh.dispatches();
            let token = d.reserve(&b, std::time::Instant::now()).unwrap();
            let given = crate::task_dispatch::Given {
                agent: b.clone(),
                task_id: "t-1".into(),
                shared: true,
                anchor: None,
                leader: Some(crate::task_dispatch::LeaderTag {
                    with_skips: true,
                    flow_ends: 0,
                    project: P.into(),
                    grant_version: 3,
                    expires_at_ms: NOW + HOUR,
                    flow: Some(s.flow_sha256.as_slice().try_into().unwrap()),
                    run: None,
                }),
            };
            let prompt = "t".into();
            assert!(d.fill(token, crate::task_dispatch::Held { prompt, given }));
        };
        hold();
        assert_eq!(lapsed(&n.ctx, &|| true, NOW), 0, "it stands");
        assert_eq!(lapsed(&n.ctx, &|| false, NOW), 1);
        assert!(n.mesh.dispatches().is_empty());
        hold();
        n.mesh
            .take_shared_flow(&v1::CommandRequest {
                command: Some(Cmd::FlowStop(v1::FlowStop {
                    project_id: P.into(),
                    flow_sha256: s.flow_sha256.clone(),
                    task_id: String::new(),
                })),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(lapsed(&n.ctx, &|| true, NOW), 1);
        assert!(n.mesh.dispatches().is_empty());
    }

    /// ADR-0169 Amendment H decisions 3 & 6 (t-17356): a one-card Stop withdraws only that card's
    /// untyped give, keeps the flow and other cards' gives, leaves already-typed claims alone, and
    /// catches a stop recorded between claim and hold via `flow_task_ends`.
    #[test]
    fn a_one_card_stop_withdraws_only_that_untyped_give_and_leaves_typed_and_other_cards() {
        let n = node("one-card-stop");
        let s = flow(&n.owner, P, "b", NOW + HOUR, false);
        keep(&n, "b", &s);
        let sha: [u8; 32] = s.flow_sha256.as_slice().try_into().unwrap();
        let b = AgentId::new("b");
        let c = AgentId::new("c");
        let hold = |agent: &AgentId, task_id: &str, flow_ends: u64| {
            let d = n.mesh.dispatches();
            let token = d.reserve(agent, std::time::Instant::now()).unwrap();
            let given = crate::task_dispatch::Given {
                agent: agent.clone(),
                task_id: task_id.into(),
                shared: true,
                anchor: None,
                leader: Some(crate::task_dispatch::LeaderTag {
                    with_skips: true,
                    flow_ends,
                    project: P.into(),
                    grant_version: 3,
                    expires_at_ms: NOW + HOUR,
                    flow: Some(sha),
                    run: None,
                }),
            };
            assert!(d.fill(
                token,
                crate::task_dispatch::Held {
                    prompt: "p".into(),
                    given
                }
            ));
        };

        // 1. Two cards waiting: stopping t-1 withdraws only t-1, keeps t-2 and the flow.
        hold(&b, "t-1", 0);
        hold(&c, "t-2", 0);
        let dropped = super::super::flow::withdraw_flow_task_gives(&n.ctx, P, &sha, "t-1");
        assert_eq!(dropped, 1);
        assert!(n.mesh.flow_statement_kept(true, P, &sha).is_some());
        assert!(!n.mesh.dispatches().is_empty(), "t-2 must remain waiting");

        // 2. Already-typed card (no held/queued prompt, only running claim): nothing withdrawn, claim stands.
        n.mesh.dispatches().claimed(&b, "t-typed", true);
        let dropped_typed =
            super::super::flow::withdraw_flow_task_gives(&n.ctx, P, &sha, "t-typed");
        assert_eq!(dropped_typed, 0);
        assert!(
            n.mesh.dispatches().runs_dispatched(&b),
            "typed claim must stay"
        );

        // 3. Decision 6: stop recorded between claim and hold is caught by the `flow_task_ends` check.
        let before = n.mesh.dispatches().flow_task_ends(P, &sha, "t-mid");
        hold(&b, "t-mid", 0);
        n.mesh.dispatches().flow_task_ended(P, &sha, "t-mid");
        assert_ne!(n.mesh.dispatches().flow_task_ends(P, &sha, "t-mid"), before);
        assert_eq!(
            super::super::flow::withdraw_flow_task_gives(&n.ctx, P, &sha, "t-mid"),
            1
        );
    }

    /// t-15866: the owner starts a shared project's flow again with a nearer end, or a later one, while its give waits: the give waits until
    /// the end signed last by this machine's clock. A check asked for after the node started again has that end too.
    #[test]
    fn a_shared_flows_waiting_give_ends_with_the_statement_in_force() {
        use super::super::flow::withdraw_lapsed_flow_gives_at as lapsed;
        for (name, ends) in [("nearer", NOW + HOUR / 2), ("later", NOW + 2 * HOUR)] {
            let n = node(&format!("shared-again-{name}"));
            let first = flow(&n.owner, P, "b", NOW + HOUR, false);
            keep(&n, "b", &first);
            let b = AgentId::new("b");
            let d = n.mesh.dispatches();
            let token = d.reserve(&b, std::time::Instant::now()).unwrap();
            let given = crate::task_dispatch::Given {
                agent: b.clone(),
                task_id: "t-1".into(),
                shared: true,
                anchor: None,
                leader: Some(crate::task_dispatch::LeaderTag {
                    with_skips: false,
                    flow_ends: 0,
                    project: P.into(),
                    grant_version: 3,
                    expires_at_ms: NOW + HOUR,
                    flow: Some(first.flow_sha256.as_slice().try_into().unwrap()),
                    run: None,
                }),
            };
            let prompt = "t".into();
            assert!(d.fill(token, crate::task_dispatch::Held { prompt, given }));
            let mut moved = team(P, "b");
            moved.team_version = 4;
            n.mesh.take_team_statement(&moved).unwrap();
            let again = v1::FlowStatement {
                team_version: 4,
                issued_at_ms: NOW,
                expires_at_ms: ends,
                nonce: "fedcba9876543210fedcba9876543210".into(),
                ..first.clone()
            };
            let again = with_flow(&n.owner, again, first.flow.clone());
            n.mesh
                .hub_statements()
                .unwrap()
                .take_flow(&again, NOW)
                .unwrap();
            let look = |now: u64| {
                super::super::team::withdraw_ended_gives(&n.ctx, now);
                lapsed(&n.ctx, &|| true, now);
                !n.mesh.dispatches().is_empty()
            };
            assert!(look(ends - 1), "{name}: within its time");
            assert!(!look(ends), "{name}: its time is over");
            // A check asked for after a restart of the node has that same end: its statements are read from disk again.
            statements(&n, P);
            let read = n.mesh.flows_in_force()(P, &first.flow_sha256).unwrap().1;
            assert_eq!(read.expires_at_ms, ends);
        }
    }

    /// t-15678: a give whose record cannot be written is refused, for a check of the card could never run here; once the disk takes the
    /// record it stands. That nothing is claimed for it: `crates/agora/tests/shared_flow.rs`.
    #[test]
    fn a_shared_give_that_cannot_be_recorded_is_refused() {
        let n = node("unrecorded");
        let s = flow(&n.owner, P, "b", NOW + HOUR, false);
        keep(&n, "b", &s);
        let teams = n.mesh.hub_statements().unwrap();
        let tag = crate::task_dispatch::LeaderTag {
            with_skips: true,
            flow_ends: 0,
            project: P.into(),
            grant_version: 3,
            expires_at_ms: NOW + HOUR,
            flow: Some(s.flow_sha256.as_slice().try_into().unwrap()),
            run: None,
        };
        let note = || {
            note_give(teams, &tag, "t-1", &AgentId::new("b"), "")
                .map(|_| ())
                .map_err(|e| e.code)
        };
        // A folder where the file was: nothing can take its place.
        let file = n.dir.join("data").join("hub-teams.json");
        std::fs::rename(&file, n.dir.join("aside")).unwrap();
        std::fs::create_dir_all(file.join("in the way")).unwrap();
        assert_eq!(note(), Err(ErrorCode::BoardNotSaved));
        assert!(teams.kept(P).unwrap().flow_given.is_empty());
        std::fs::remove_dir_all(&file).unwrap();
        std::fs::rename(n.dir.join("aside"), &file).unwrap();
        assert_eq!(note(), Ok(()));
        assert_eq!(n.mesh.flow_task_holder(P, "t-1"), Some(AgentId::new("b")));
        // Its prompt never went out: the record goes once the hub has the card back, not before, and only that give's.
        let given = crate::task_dispatch::Given {
            agent: AgentId::new("b"),
            task_id: "t-1".into(),
            shared: true,
            anchor: Some(crate::task_dispatch::DispatchAnchor {
                project: P.into(),
                revision: 7,
                previous: None,
            }),
            leader: Some(tag.clone()),
        };
        let holder = || n.mesh.flow_task_holder(P, "t-1");
        let b = || Some(AgentId::new("b"));
        n.mesh.give_back(&given);
        assert_eq!(holder(), b(), "no hub");
        let hub = Arc::new(ReleaseLink::default());
        n.mesh.set_remote(hub.clone());
        let refused = |code| {
            let e = Error::new(code).with("task_id", "t-1");
            agora_mesh::mcp::protocol_error_result(&e)
        };
        let gone = Err(crate::mesh_server::BoardError::Link("node.offline"));
        for answer in [
            gone,
            Ok(refused(ErrorCode::TaskNotFound)),
            Ok(refused(ErrorCode::TaskNotOwner)),
            Ok(serde_json::json!("no tool result")),
        ] {
            *hub.answer.lock().unwrap() = Some(answer);
            n.mesh.give_back(&given);
            assert_eq!(holder(), b(), "the hub did not take it back");
        }
        // Given to it again while the answer is out: that give's record stays.
        let yes = || {
            Ok(agora_mesh::mcp::ok_tool_result(
                &serde_json::json!({"ok": true}),
            ))
        };
        n.mesh.give_back(&given);
        assert_eq!(note(), Ok(()));
        hub.say(yes());
        assert_eq!(holder(), b(), "the newer give");
        // Its paste fails while the node runs on: released. One cut off by the node's end is not; the next start knows of it.
        let kept = &n.mesh.dispatches().kept;
        kept.open(&n.dir.join("data"));
        kept.waits(&given, None);
        let e = std::io::Error::from(std::io::ErrorKind::BrokenPipe);
        n.mesh.paste_failed(&given, &e);
        assert!(kept.has(&given), "not answered yet");
        assert!(hub.waiting.lock().unwrap().take().is_some());
        n.mesh.dispatches().cut_pastes_off();
        n.mesh.paste_failed(&given, &e);
        assert!(hub.waiting.lock().unwrap().is_none());
        assert_eq!(holder(), b(), "cut off by the stop");
        assert!(kept.has(&given), "for the next start");
        *hub.answer.lock().unwrap() = Some(yes());
        n.mesh.give_back(&given);
        assert_eq!(holder(), None);
        assert!(!kept.has(&given), "taken back");
        // A card the hub does not find is asked for again at the next links, however many come at once.
        assert_eq!(note(), Ok(()));
        *hub.answer.lock().unwrap() = Some(Ok(refused(ErrorCode::TaskNotFound)));
        n.mesh.give_back(&given);
        for link in 1..=8 {
            assert!(kept.has(&given), "{link}");
            *hub.answer.lock().unwrap() = Some(Ok(refused(ErrorCode::TaskNotFound)));
            n.mesh
                .hub_welcomed(&[agora_protocol::handshake::BOARD_HISTORY_V1.to_string()]);
        }
        assert!(kept.has(&given) && holder() == b(), "nobody took it back");
        // A claim whose answer was lost may stand at the hub: only a refused one takes its record back.
        let sha256 = tag.flow.unwrap();
        teams.forget_flow_give(P, &sha256, "t-1", "b", Default::default());
        for (code, left) in [
            (ErrorCode::TaskNotOpen, None),
            (ErrorCode::BoardUnavailable, b()),
        ] {
            let agent = AgentId::new("b");
            let e = Error::new(code);
            let displaced = note_give(teams, &tag, "t-1", &agent, "").unwrap();
            claim_failed(teams, &tag, "t-1", &agent, displaced, &e);
            assert_eq!(holder(), left, "{e:?}");
        }
        let other = crate::task_dispatch::LeaderTag {
            with_skips: true,
            flow_ends: 0,
            flow: Some([9; 32]),
            ..tag.clone()
        };
        let refused = note_give(teams, &other, "t-1", &AgentId::new("b"), "");
        assert_eq!(
            refused.map(|_| ()).map_err(|e| e.code),
            Err(ErrorCode::FlowNotEnabled)
        );
    }

    type Done = Box<
        dyn FnOnce(Result<crate::mesh_server::BoardReply, crate::mesh_server::BoardError>) + Send,
    >;
    type Said = Result<serde_json::Value, crate::mesh_server::BoardError>;

    /// A hub that answers a release with `answer`, or keeps it waiting for [`Self::say`] when there is none.
    #[derive(Default)]
    struct ReleaseLink {
        answer: std::sync::Mutex<Option<Said>>,
        waiting: std::sync::Mutex<Option<Done>>,
    }

    impl ReleaseLink {
        fn say(&self, said: Said) {
            let done = self.waiting.lock().unwrap().take().unwrap();
            done(said.map(|v| crate::mesh_server::BoardReply {
                shared: true,
                result_json: v.to_string(),
            }));
        }
    }

    impl crate::mesh_server::RemoteLink for ReleaseLink {
        fn post(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: &[String],
            done: Box<dyn FnOnce(Result<(), String>) + Send>,
        ) {
            done(Err("node.offline".into()));
        }

        fn release_dispatch(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: v1::DispatchFailureReason,
            done: Done,
        ) {
            *self.waiting.lock().unwrap() = Some(done);
            let answer = self.answer.lock().unwrap().take();
            if let Some(answer) = answer {
                self.say(answer);
            }
        }
    }

    /// A hub with the open card `t-1` titled `title`: it hands the claim out and takes the card back, noting why.
    struct CardLink {
        title: &'static str,
        released: Mutex<Vec<v1::DispatchFailureReason>>,
    }

    impl CardLink {
        fn answer(done: Done, v: &serde_json::Value) {
            done(Ok(crate::mesh_server::BoardReply {
                shared: true,
                result_json: agora_mesh::mcp::ok_tool_result(v).to_string(),
            }));
        }
    }

    impl crate::mesh_server::RemoteLink for CardLink {
        fn post(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: &[String],
            done: Box<dyn FnOnce(Result<(), String>) + Send>,
        ) {
            done(Err("node.offline".into()));
        }

        fn board(&self, _: &str, _: &str, tool: &str, _: &str, done: Done) {
            let said = match tool {
                "task_list" => serde_json::json!([
                    {"task_id": "t-1", "title": self.title, "detail": "", "status": "open"}
                ]),
                _ => serde_json::json!({"ok": true, "claim_revision": "7"}),
            };
            Self::answer(done, &said);
        }

        fn release_dispatch(
            &self,
            _: &str,
            _: &str,
            _: &str,
            why: v1::DispatchFailureReason,
            done: Done,
        ) {
            self.released.lock().unwrap().push(why);
            Self::answer(done, &serde_json::json!({"ok": true}));
        }
    }

    /// t-17766, the whole way of a shared flow's give whose prompt fails, sent at once and out of the agent's queue: the card goes back as
    /// `Refused`, for another agent, only when not a word can have reached this one. An adapter that ended on reading the prompt, or that
    /// answered with an error after its turn began, leaves nobody knowing: `Unspecified`, so a person looks before anybody goes on.
    #[test]
    fn a_shared_give_whose_prompt_fails_says_refused_only_when_no_word_reached_the_agent() {
        use v1::DispatchFailureReason::{Refused, Unspecified};
        for (title, why) in [
            ("crash-before-reply", Unspecified),
            ("error-in-turn", Unspecified),
            ("busy-reply", Refused),
        ] {
            for queued in [false, true] {
                let what = format!("{title}, queued {queued}");
                let dir = dir_of(&format!("prompt-fails-{title}-{queued}"));
                let repo = dir.join("proj");
                std::fs::create_dir_all(&repo).unwrap();
                let project = agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap();
                let fake =
                    serde_json::to_string(&crate::supervisor::fake_agent_bin::path()).unwrap();
                let mut sup = supervisor();
                sup.register(
                    agora_adapters::Manifest::parse(&format!(
                        "kind = \"chat\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n\
                         [adapter]\ncommand = [{fake}, \"--adapter\", \"--turns\"]\n"
                    ))
                    .unwrap(),
                );
                let request = crate::supervisor::StartRequest {
                    kind: "chat".into(),
                    checkout: repo.clone(),
                    worktree_root: repo.clone(),
                    name: "chat".into(),
                    base: None,
                };
                let at = std::time::Instant::now();
                let agent = sup
                    .start_in_directory(&request, project.clone(), at)
                    .unwrap();
                let project = project.to_string();
                let n = node_with(dir, sup, repo.clone());
                statements(&n, &project);
                started(&n, &project, agent.as_str(), 7);
                n.mesh
                    .take_team_statement(&team(&project, agent.as_str()))
                    .unwrap();
                n.mesh
                    .mesh()
                    .lock()
                    .unwrap()
                    .register(agora_mesh::broker::AgentInfo {
                        id: agent.clone(),
                        kind: "chat".into(),
                        node: "n".into(),
                        project: project.clone(),
                        label: "chat".into(),
                        worktree: String::new(),
                        state: "idle".into(),
                    });
                // By this computer's clock: the give is asked again by it before its prompt goes out.
                let now = crate::grants::now_ms();
                let s = flow(&n.owner, &project, agent.as_str(), now + HOUR, true);
                n.mesh.hub_statements().unwrap().take_flow(&s, now).unwrap();
                let hub = Arc::new(CardLink {
                    title,
                    released: Mutex::default(),
                });
                n.mesh.set_remote(hub.clone());
                if queued {
                    let (_, sent) = super::super::actions::submit_to_adapter_inner(
                        &n.ctx,
                        n.ctx.sup(),
                        &agent,
                        "hold:x",
                        Vec::new(),
                        Vec::new(),
                        |_| (),
                    );
                    assert_eq!(sent.map_err(|e| e.code), Ok((false, 0)), "{what}");
                }
                let d = give(&s, "developer", agent.as_str());
                let given = hub_flow_dispatch(&n.ctx, &d, now, true, &mut |_, _| true);
                assert_eq!(given.is_ok(), queued, "{what}: {given:?}");
                if queued {
                    assert!(hub.released.lock().unwrap().is_empty(), "{what}: it waits");
                    let holder = n.mesh.flow_task_holder(&project, "t-1");
                    assert_eq!(holder.as_ref(), Some(&agent), "{what}");
                    std::fs::write(repo.join("go.txt"), "").unwrap();
                }
                let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
                while hub.released.lock().unwrap().is_empty() {
                    assert!(std::time::Instant::now() < end, "{what}: never given back");
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    // As the node's loop does.
                    let events = n.ctx.sup().tick(std::time::Instant::now());
                    for e in &events {
                        crate::daemon::chat_event(&n.ctx.chat, &n.mesh, e, crate::grants::now_ms());
                    }
                }
                assert_eq!(*hub.released.lock().unwrap(), [why], "{what}");
                assert!(n.mesh.dispatches().is_empty(), "{what}");
                let holder = n.mesh.flow_task_holder(&project, "t-1");
                assert_eq!(holder, None, "{what}: the give's record went with it");
            }
        }
    }

    /// A hub whose answer to the claim is lost (`answer` `None`: its link was cut) or refused; it notes what is given back.
    #[derive(Default)]
    struct LostLink {
        refuses: bool,
        released: Mutex<Vec<(String, v1::DispatchFailureReason)>>,
        found: std::sync::atomic::AtomicBool,
        /// Runs just before the hub's yes to a give-back is read.
        meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    }

    impl crate::mesh_server::RemoteLink for LostLink {
        fn post(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: &[String],
            done: Box<dyn FnOnce(Result<(), String>) + Send>,
        ) {
            done(Err("node.offline".into()));
        }

        fn board(&self, _: &str, _: &str, _: &str, _: &str, done: Done) {
            let card = serde_json::json!([
                {"task_id": "t-1", "title": "a card", "detail": "", "status": "open"}
            ]);
            CardLink::answer(done, &card);
        }

        fn claim_dispatched(&self, _: &str, _: &str, _: &str, _: [u8; 16], _: &[u8], done: Done) {
            if self.refuses {
                let no = Error::new(ErrorCode::TaskNotOpen);
                let no = agora_mesh::mcp::protocol_error_result(&no).to_string();
                return done(Ok(crate::mesh_server::BoardReply {
                    shared: true,
                    result_json: no,
                }));
            }
            done(Err(crate::mesh_server::BoardError::Link("node.offline")));
        }

        fn release_dispatch(
            &self,
            _: &str,
            _: &str,
            args: &str,
            why: v1::DispatchFailureReason,
            done: Done,
        ) {
            self.released.lock().unwrap().push((args.into(), why));
            if self.found.load(std::sync::atomic::Ordering::Relaxed) {
                if let Some(first) = self.meanwhile.lock().unwrap().take() {
                    first();
                }
                return CardLink::answer(done, &serde_json::json!({"ok": true}));
            }
            let no = Error::new(ErrorCode::TaskNotFound);
            done(Ok(crate::mesh_server::BoardReply {
                shared: true,
                result_json: agora_mesh::mcp::protocol_error_result(&no).to_string(),
            }));
        }
    }

    /// t-18337: a claim whose answer is lost may be stored at the hub. The machine types nothing, and gives the claim back by the digest
    /// of the give's reference once a link is up, again while the hub does not find it, until it took it. A refused claim is not given back,
    /// and the record of a give made since stays.
    #[test]
    fn a_claim_whose_answer_was_lost_is_given_back_by_its_digest() {
        for (refuses, given_since) in [(false, false), (false, true), (true, false)] {
            let dir = dir_of(&format!("lost-claim-{refuses}-{given_since}"));
            let repo = dir.join("proj");
            std::fs::create_dir_all(&repo).unwrap();
            let project = agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap();
            let fake = serde_json::to_string(&crate::supervisor::fake_agent_bin::path()).unwrap();
            let mut sup = supervisor();
            sup.register(
                agora_adapters::Manifest::parse(&format!(
                    "kind = \"chat\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n\
                     [adapter]\ncommand = [{fake}, \"--adapter\", \"--turns\"]\n"
                ))
                .unwrap(),
            );
            let request = crate::supervisor::StartRequest {
                kind: "chat".into(),
                checkout: repo.clone(),
                worktree_root: repo.clone(),
                name: "chat".into(),
                base: None,
            };
            let agent = sup
                .start_in_directory(&request, project.clone(), std::time::Instant::now())
                .unwrap();
            let project = project.to_string();
            let n = node_with(dir, sup, repo);
            statements(&n, &project);
            started(&n, &project, agent.as_str(), 7);
            n.mesh
                .take_team_statement(&team(&project, agent.as_str()))
                .unwrap();
            n.mesh
                .mesh()
                .lock()
                .unwrap()
                .register(agora_mesh::broker::AgentInfo {
                    id: agent.clone(),
                    kind: "chat".into(),
                    node: "n".into(),
                    project: project.clone(),
                    label: "chat".into(),
                    worktree: String::new(),
                    state: "idle".into(),
                });
            let now = crate::grants::now_ms();
            let s = flow(&n.owner, &project, agent.as_str(), now + HOUR, true);
            n.mesh.hub_statements().unwrap().take_flow(&s, now).unwrap();
            let hub = Arc::new(LostLink {
                refuses,
                ..Default::default()
            });
            n.mesh.set_remote(hub.clone());
            let d = give(&s, "developer", agent.as_str());
            let given = hub_flow_dispatch(&n.ctx, &d, now, true, &mut |_, _| true);
            let refused = if refuses {
                ErrorCode::TaskNotOpen
            } else {
                ErrorCode::BoardUnavailable
            };
            assert_eq!(given.map(|_| ()).map_err(|e| e.code), Err(refused));
            assert!(n.mesh.dispatches().is_empty(), "nothing waits to be typed");
            assert!(hub.released.lock().unwrap().is_empty(), "no link yet");
            let link = [agora_protocol::handshake::BOARD_HISTORY_V1.to_string()];
            n.mesh.hub_welcomed(&link);
            if refuses {
                assert!(hub.released.lock().unwrap().is_empty());
                continue;
            }
            let digest = ring::digest::digest(&ring::digest::SHA256, &d.dispatch_ref);
            let digest = hex(digest.as_ref());
            let by_digest = (
                serde_json::json!({"task_id": "t-1", "dispatch_digest": digest}).to_string(),
                v1::DispatchFailureReason::Refused,
            );
            assert_eq!(
                *hub.released.lock().unwrap(),
                std::slice::from_ref(&by_digest)
            );
            let holder = || n.mesh.flow_task_holder(&project, "t-1");
            assert_eq!(holder().as_ref(), Some(&agent), "the claim may stand");
            hub.found.store(true, std::sync::atomic::Ordering::Relaxed);
            if given_since {
                let teams = Arc::clone(n.mesh.hub_statements().unwrap());
                let (project, sha256, agent) =
                    (project.clone(), s.flow_sha256.clone(), agent.clone());
                *hub.meanwhile.lock().unwrap() = Some(Box::new(move || {
                    let again = teams.record_flow_give(&project, &sha256, "t-1", agent.as_str());
                    assert!(matches!(again, Ok(true)));
                }));
            }
            n.mesh.retry_releases();
            assert_eq!(hub.released.lock().unwrap().len(), 2, "asked again");
            assert_eq!(hub.released.lock().unwrap()[1], by_digest);
            let left = given_since.then_some(&agent);
            assert_eq!(holder().as_ref(), left, "given since: {given_since}");
            n.mesh.retry_releases();
            assert_eq!(hub.released.lock().unwrap().len(), 2, "and then no more");
        }
    }

    /// A hub that takes the claim, and reads the node's file of untyped gives while it does: what a node that ends there leaves behind.
    #[derive(Default)]
    struct SeesFile {
        file: std::path::PathBuf,
        seen: Mutex<Vec<String>>,
        /// Once it has read the file, nothing can replace or remove it any more.
        stuck: bool,
        released: Mutex<Vec<v1::DispatchFailureReason>>,
    }

    impl crate::mesh_server::RemoteLink for SeesFile {
        fn post(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: &[String],
            done: Box<dyn FnOnce(Result<(), String>) + Send>,
        ) {
            done(Err("node.offline".into()));
        }

        fn board(&self, _: &str, _: &str, _: &str, _: &str, done: Done) {
            let card = serde_json::json!([
                {"task_id": "t-1", "title": "a card", "detail": "", "status": "open"}
            ]);
            CardLink::answer(done, &card);
        }

        fn claim_dispatched(&self, _: &str, _: &str, _: &str, _: [u8; 16], _: &[u8], done: Done) {
            let now = std::fs::read_to_string(&self.file).unwrap_or_default();
            self.seen.lock().unwrap().push(now);
            if self.stuck {
                let _ = std::fs::remove_file(&self.file);
                std::fs::create_dir_all(self.file.join("in the way")).unwrap();
            }
            CardLink::answer(
                done,
                &serde_json::json!({"ok": true, "claim_revision": "7"}),
            );
        }

        fn release_dispatch(
            &self,
            _: &str,
            _: &str,
            _: &str,
            why: v1::DispatchFailureReason,
            done: Done,
        ) {
            self.released.lock().unwrap().push(why);
            CardLink::answer(done, &serde_json::json!({"ok": true}));
        }
    }

    /// A node with one agent of its own, structured or in a terminal, and a flow that gives it card `t-1`; its data folder, and the give.
    fn one_give(name: &str, terminal: bool) -> (Node, PathBuf, v1::TaskDispatch) {
        let dir = dir_of(name);
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        let project = agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap();
        let program = if terminal {
            // It takes a paste, and reads what it is given.
            "[process]\nlaunch = [\"sh\", \"-c\", \"printf '\\\\033[?2004h'; exec cat\"]\n"
                .to_string()
        } else {
            let fake = serde_json::to_string(&crate::supervisor::fake_agent_bin::path()).unwrap();
            format!("[adapter]\ncommand = [{fake}, \"--adapter\", \"--turns\"]\n")
        };
        let mut sup = supervisor();
        sup.register(
            agora_adapters::Manifest::parse(&format!(
                "kind = \"chat\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 2\n{program}"
            ))
            .unwrap(),
        );
        let request = crate::supervisor::StartRequest {
            kind: "chat".into(),
            checkout: repo.clone(),
            worktree_root: repo.clone(),
            name: "chat".into(),
            base: None,
        };
        let agent = sup
            .start_in_directory(&request, project.clone(), std::time::Instant::now())
            .unwrap();
        let project = project.to_string();
        let n = node_with(dir, sup, repo);
        statements(&n, &project);
        started(&n, &project, agent.as_str(), 7);
        n.mesh
            .take_team_statement(&team(&project, agent.as_str()))
            .unwrap();
        n.mesh
            .mesh()
            .lock()
            .unwrap()
            .register(agora_mesh::broker::AgentInfo {
                id: agent.clone(),
                kind: "chat".into(),
                node: "n".into(),
                project: project.clone(),
                label: "chat".into(),
                worktree: String::new(),
                state: "idle".into(),
            });
        let data = n.dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        n.mesh.dispatches().kept.open(&data);
        let now = crate::grants::now_ms();
        let s = flow(&n.owner, &project, agent.as_str(), now + HOUR, true);
        n.mesh.hub_statements().unwrap().take_flow(&s, now).unwrap();
        let d = give(&s, "developer", agent.as_str());
        let takes_a_paste = || {
            let sup = n.ctx.sup();
            sup.terminal(&agent).is_some_and(|t| t.bracketed_paste())
        };
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while terminal && !takes_a_paste() {
            assert!(std::time::Instant::now() < end, "it never took a paste");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        (n, data, d)
    }

    fn gives(n: &Node, d: &v1::TaskDispatch) -> Result<(), ErrorCode> {
        let given = hub_flow_dispatch(&n.ctx, d, crate::grants::now_ms(), true, &mut |_, _| true);
        given.map(|_| ()).map_err(|e| e.code)
    }

    /// t-19468: what names the claim cannot be taken off the disk any more: its prompt does not go out, or the next start would give away
    /// again what its agent works on. The card goes back. A disk that took nothing from the start holds no prompt back.
    #[test]
    fn a_claims_row_that_cannot_go_gives_the_card_back_and_a_full_disk_stops_no_give() {
        // A structured agent, a terminal that takes the prompt now, and one whose prompt would be held: it was given one just now.
        for (terminal, held) in [(false, false), (true, false), (true, true)] {
            if terminal && !agora_platform::PTY_SUPPORTED {
                continue;
            }
            let what = format!("terminal {terminal}, held {held}");
            let (n, data, d) = one_give(&format!("claim-row-stuck-{terminal}-{held}"), terminal);
            let agent = AgentId::new(d.agent_id.clone());
            let dispatches = n.mesh.dispatches();
            if held {
                let now = std::time::Instant::now();
                let token = dispatches.reserve(&agent, now).unwrap();
                let first =
                    dispatches.decide(&agent, token, agora_core::AgentState::Unknown, false, now);
                assert_eq!(first, Some(crate::task_dispatch::Slot::PasteNow));
            }
            let hub = Arc::new(SeesFile {
                file: data.join("untyped-gives.json"),
                stuck: true,
                ..Default::default()
            });
            n.mesh.set_remote(hub.clone());
            assert_eq!(gives(&n, &d), Err(ErrorCode::BoardNotSaved), "{what}");
            let refused = [v1::DispatchFailureReason::Refused];
            assert_eq!(*hub.released.lock().unwrap(), refused, "{what}");
            assert!(dispatches.is_empty(), "{what}: nothing waits");
            let now = std::time::Instant::now();
            assert!(
                dispatches.reserve(&agent, now).is_ok(),
                "{what}: its place is free"
            );
        }

        let (n, data, d) = one_give("claim-row-full", false);
        // A folder in the file's place from the start: no row gets to the disk.
        std::fs::create_dir_all(data.join("untyped-gives.json").join("in the way")).unwrap();
        let hub = Arc::new(SeesFile::default());
        n.mesh.set_remote(hub.clone());
        assert_eq!(gives(&n, &d), Ok(()));
        assert!(hub.released.lock().unwrap().is_empty());
    }

    /// t-19468: a node that ends between its question and the hub's answer knows nothing of the claim but what it wrote before it asked.
    /// Its next start gives that claim back by the digest; once the prompt went out, nothing on the disk names the claim any more.
    #[test]
    fn a_node_that_ends_before_the_claims_answer_gives_it_back_at_its_next_start() {
        let (n, data, d) = one_give("claim-crash", false);
        let file = data.join("untyped-gives.json");
        let hub = Arc::new(SeesFile {
            file: file.clone(),
            ..Default::default()
        });
        n.mesh.set_remote(hub.clone());
        assert_eq!(gives(&n, &d), Ok(()));

        let digest = ring::digest::digest(&ring::digest::SHA256, &d.dispatch_ref);
        let digest = hex(digest.as_ref());
        let left = std::fs::read_to_string(&file).unwrap_or_default();
        assert!(!left.contains(&digest), "its prompt went out: {left}");
        let seen = hub.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 1, "asked once");
        assert!(
            seen[0].contains(&digest),
            "before the question: {}",
            seen[0]
        );

        // The node ended there: a new one over the file as it was at the question.
        let after = n.dir.join("after");
        std::fs::create_dir_all(&after).unwrap();
        std::fs::write(after.join("untyped-gives.json"), &seen[0]).unwrap();
        let again = crate::mesh_server::MeshServer::new(
            &n.dir.join("m2"),
            agora_mesh::broker::Limits::default(),
        )
        .unwrap();
        again.give_back_untyped_of_last_run(&after, |_| Some([7; 16]));
        let lost = Arc::new(LostLink::default());
        lost.found.store(true, std::sync::atomic::Ordering::Relaxed);
        again.set_remote(lost.clone());
        again.hub_welcomed(&[agora_protocol::handshake::BOARD_HISTORY_V1.to_string()]);
        let args = serde_json::json!({"task_id": "t-1", "dispatch_digest": digest}).to_string();
        assert_eq!(
            *lost.released.lock().unwrap(),
            [(args, v1::DispatchFailureReason::Refused)]
        );
        let left = std::fs::read_to_string(after.join("untyped-gives.json")).unwrap_or_default();
        assert!(!left.contains(&digest), "given back once: {left}");
    }

    /// t-17692: when a person cancels an agent's turn and throws its queue away (`drop_queue: true`), a queued shared-flow dispatch
    /// goes back as `Unspecified` on purpose (so it stops for the person), unlike an agent that merely ended (`Refused`).
    #[test]
    fn a_dropped_queue_dispatch_gives_the_card_back_as_unspecified() {
        #[derive(Default)]
        struct DropLink {
            released: Mutex<Vec<v1::DispatchFailureReason>>,
        }
        impl DropLink {
            fn answer(done: Done, v: &serde_json::Value) {
                done(Ok(crate::mesh_server::BoardReply {
                    shared: true,
                    result_json: agora_mesh::mcp::ok_tool_result(v).to_string(),
                }));
            }
        }
        impl crate::mesh_server::RemoteLink for DropLink {
            fn post(
                &self,
                _: &str,
                _: &str,
                _: &str,
                _: &[String],
                done: Box<dyn FnOnce(Result<(), String>) + Send>,
            ) {
                done(Err("node.offline".into()));
            }
            fn board(&self, _: &str, _: &str, tool: &str, _: &str, done: Done) {
                let said = match tool {
                    "task_list" => serde_json::json!([
                        {"task_id": "t-1", "title": "queued-card", "detail": "", "status": "open"}
                    ]),
                    _ => serde_json::json!({"ok": true, "claim_revision": "7"}),
                };
                Self::answer(done, &said);
            }
            fn release_dispatch(
                &self,
                _: &str,
                _: &str,
                _: &str,
                why: v1::DispatchFailureReason,
                done: Done,
            ) {
                self.released.lock().unwrap().push(why);
                Self::answer(done, &serde_json::json!({"ok": true}));
            }
        }
        let dir = dir_of("drop-queue-unspecified");
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        let project = agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap();
        let fake = serde_json::to_string(&crate::supervisor::fake_agent_bin::path()).unwrap();
        let mut sup = supervisor();
        sup.register(
            agora_adapters::Manifest::parse(&format!(
                "kind = \"chat\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n\
                 [adapter]\ncommand = [{fake}, \"--adapter\", \"--turns\"]\n"
            ))
            .unwrap(),
        );
        let request = crate::supervisor::StartRequest {
            kind: "chat".into(),
            checkout: repo.clone(),
            worktree_root: repo.clone(),
            name: "chat".into(),
            base: None,
        };
        let agent = sup
            .start_in_directory(&request, project.clone(), std::time::Instant::now())
            .unwrap();
        let project = project.to_string();
        let n = node_with(dir, sup, repo);
        statements(&n, &project);
        started(&n, &project, agent.as_str(), 7);
        n.mesh
            .take_team_statement(&team(&project, agent.as_str()))
            .unwrap();
        n.mesh
            .mesh()
            .lock()
            .unwrap()
            .register(agora_mesh::broker::AgentInfo {
                id: agent.clone(),
                kind: "chat".into(),
                node: "n".into(),
                project: project.clone(),
                label: "chat".into(),
                worktree: String::new(),
                state: "idle".into(),
            });
        let now = crate::grants::now_ms();
        let s = flow(&n.owner, &project, agent.as_str(), now + HOUR, true);
        n.mesh.hub_statements().unwrap().take_flow(&s, now).unwrap();
        let hub = Arc::new(DropLink::default());
        n.mesh.set_remote(hub.clone());
        let (_, sent) = super::super::actions::submit_to_adapter_inner(
            &n.ctx,
            n.ctx.sup(),
            &agent,
            "stay:x",
            Vec::new(),
            Vec::new(),
            |_| (),
        );
        assert_eq!(sent.map_err(|e| e.code), Ok((false, 0)));
        let d = give(&s, "developer", agent.as_str());
        assert!(hub_flow_dispatch(&n.ctx, &d, now, true, &mut |_, _| true).is_ok());
        assert!(hub.released.lock().unwrap().is_empty(), "waits in queue");
        super::super::execute::execute(
            &n.ctx,
            &v1::command_request::Command::AgentCancelTurn(v1::AgentCancelTurn {
                agent_id: agent.as_str().to_string(),
                drop_queue: true,
            }),
        )
        .unwrap();
        assert_eq!(
            *hub.released.lock().unwrap(),
            [v1::DispatchFailureReason::Unspecified]
        );
        assert!(n.mesh.dispatches().is_empty());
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
                    holder: Box::new(move |agent, project, task, _flow| {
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
                    holds: Box::new(|_, _, _, _| true),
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

    /// The flow whose `tests` step runs `argv` (TOML), with one slot, `developer`.
    fn checking(argv: &str) -> Vec<u8> {
        let bytes = format!(
            "format = 1\nname = \"triage\"\nslots = [\"developer\"]\n\n\
             [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n\
             [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"tests\"\n\n\
             [[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = {argv}\ntimeout_s = 60\nnext = \"passed\"\n\n\
             [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"take\"\nif_false = \"take\"\n"
        )
        .into_bytes();
        assert!(agora_core::flow::parse(&bytes).is_ok());
        bytes
    }

    /// The node's checks as the daemon asks for their holder, at the start and while they run: the agent this node gave the card to, on
    /// the pinned run if it is pinned. `running` is the run (its byte) every agent runs now.
    fn checks_as_the_daemon(n: &Node, running: &Arc<std::sync::atomic::AtomicU8>) {
        let checkout = n.dir.join("checkout");
        std::fs::create_dir_all(&checkout).unwrap();
        let mesh = Arc::downgrade(&n.mesh);
        let now_running = Arc::clone(running);
        let holds = Arc::new(move |agent: &str, project: &str, task: &str| {
            let run = [now_running.load(std::sync::atomic::Ordering::SeqCst); 16];
            mesh.upgrade().is_some_and(|m| {
                m.flow_task_holder(project, task)
                    .is_some_and(|held| held.as_str() == agent)
                    && m.holds_pinned_run(project, "n", agent, Some(run))
            })
        });
        let at_the_start = Arc::clone(&holds);
        let (vouch_mesh, grants) = (Arc::downgrade(&n.mesh), Arc::clone(&n.grants));
        n.mesh
            .set_flow_checks(Arc::new(crate::flow_checks::FlowChecks::new(
                crate::flow_checks::Sources {
                    policy: Box::new(|| "give_and_check"),
                    in_force: n.mesh.flows_in_force(),
                    vouched: Box::new(move |s, now| match vouch_mesh.upgrade() {
                        Some(m) => m.vouch_flow(&grants, s, now),
                        None => grants.flow_statement_vouched(s, now),
                    }),
                    holder: Box::new(move |agent, project, task, _flow| {
                        if !at_the_start(agent, project, task) {
                            return Err("checkout");
                        }
                        Ok(crate::flow_checks::Holder {
                            checkout: checkout.clone(),
                            sandbox: None,
                            git_file: None,
                            run: Some([7; 16]),
                        })
                    }),
                    holds: Box::new(move |agent, project, task, _flow| holds(agent, project, task)),
                    spend: Box::new(|_, _| Ok(())),
                    redact: Box::new(|t| t.to_string()),
                    path: std::env::var_os("PATH"),
                    home: std::env::var_os("HOME"),
                },
                crate::grants::now_ms,
            )));
    }

    type CheckAnswer = std::sync::mpsc::Receiver<Result<v1::FlowCheckResult, Error>>;

    /// The hub asks for the check of `t-1`, held by `b`, under `statement`; `id` is the check's own run id. A refusal is said as its code
    /// and its reason.
    fn ask_for_the_check(
        n: &Node,
        statement: &v1::FlowStatement,
        id: u8,
    ) -> Result<CheckAnswer, (String, String)> {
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
            .map_err(|e| {
                let reason = match e.params.get("reason") {
                    Some(agora_protocol::ParamValue::Str(s)) => s.clone(),
                    _ => String::new(),
                };
                (e.code.as_str().to_string(), reason)
            })
    }

    /// t-15835: the owner's enable, at `version`, that names `b` (first run `first`) for the developer's part and pins its run `run`.
    fn enable_with_pins(
        n: &Node,
        flow: &v1::FlowStatement,
        version: u64,
        first: u8,
        run: u8,
    ) -> v1::SpecialistFlowEnable {
        let mut s = flow.clone();
        s.team_version = version;
        s.nonce = format!("{version:032x}");
        s.bindings = vec![v1::FlowRoleBinding {
            slot: "developer".into(),
            to: Some(To::Agent(identity("n", "b", first))),
        }];
        let mut enable = v1::SpecialistFlowEnable {
            statement: Some(s.clone()),
            pins: vec![v1::SpecialistFlowBinding {
                slot: "developer".into(),
                role: Some(v1::SpecialistRevision { id: 1, revision: 1 }),
                run_id: vec![run; 16],
            }],
            expected_team_version: version - 1,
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
        enable.statement = Some(s);
        enable
    }

    /// t-15835 (ADR-0185, "pauses affected steps for confirmation"): an agent restarted while it works on a pinned flow's card holds its
    /// check again once the owner confirmed it with fresh pins. The pins in force judge the run: the run before them, a run nobody
    /// pinned, the owner's older statement and an agent with another first run are refused.
    #[test]
    fn fresh_pins_confirm_a_restarted_agent_for_the_check_of_the_card_it_has() {
        use std::sync::atomic::{AtomicU8, Ordering};
        let n = node("fresh-pins");
        let argv = if cfg!(windows) {
            r#"["cmd", "/C", "exit 0"]"#
        } else {
            r#"["sh", "-c", "exit 0"]"#
        };
        let flow = with_flow(
            &n.owner,
            flow(&n.owner, P, "b", NOW + HOUR, false),
            checking(argv),
        );
        let running = Arc::new(AtomicU8::new(4));
        checks_as_the_daemon(&n, &running);
        n.mesh
            .take_team_statement(&v1::TeamChanged {
                team_version: 5,
                ..team(P, "b")
            })
            .unwrap();
        let teams = n.mesh.hub_statements().unwrap();
        let first = enable_with_pins(&n, &flow, 3, 7, 4);
        teams.take_specialist_flow(&first, NOW).unwrap();
        let first = first.statement.unwrap();
        teams
            .note_flow_give(P, &first.flow_sha256, "t-1", "b", &"07".repeat(16))
            .unwrap()
            .expect("noted");
        let no_holder = pair("flow.check_refused", "checkout");
        // Restarted: nobody confirmed the new run yet.
        running.store(9, Ordering::SeqCst);
        assert_eq!(ask_for_the_check(&n, &first, 1).unwrap_err(), no_holder);
        // The owner confirms it.
        let again = enable_with_pins(&n, &flow, 4, 7, 9);
        teams.take_specialist_flow(&again, NOW).unwrap();
        let again = again.statement.unwrap();
        let answer = ask_for_the_check(&n, &again, 2)
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap();
        assert!(answer.outcome, "the confirmed agent's check runs");
        for (run, what) in [(4, "the run before"), (5, "a run nobody pinned")] {
            running.store(run, Ordering::SeqCst);
            let said = ask_for_the_check(&n, &again, 3).unwrap_err();
            assert_eq!(said, no_holder, "{what}");
        }
        running.store(9, Ordering::SeqCst);
        assert_eq!(
            ask_for_the_check(&n, &first, 4).unwrap_err(),
            pair("flow.stale_version", ""),
            "the older statement"
        );
        let other = enable_with_pins(&n, &flow, 5, 8, 9);
        teams.take_specialist_flow(&other, NOW).unwrap();
        assert_eq!(
            ask_for_the_check(&n, &other.statement.unwrap(), 5).unwrap_err(),
            no_holder,
            "the same id with another first run is another agent"
        );
    }

    /// t-15835: a check that runs is ended, as lost, when the owner enables the same flow again without the agent it runs for; the same
    /// agents named again leave it running.
    #[test]
    fn a_running_check_ends_when_the_flow_is_enabled_again_without_its_agent() {
        let n = node("bindings-changed");
        let argv = if cfg!(windows) {
            r#"["ping", "-n", "30", "127.0.0.1"]"#
        } else {
            r#"["sleep", "30"]"#
        };
        checks_as_the_daemon(&n, &Arc::new(std::sync::atomic::AtomicU8::new(7)));
        n.mesh
            .take_team_statement(&v1::TeamChanged {
                team_version: 5,
                ..team(P, "b")
            })
            .unwrap();
        let teams = n.mesh.hub_statements().unwrap();
        let enabled = |version: u64, agent: &str| {
            let mut s = flow(&n.owner, P, "b", NOW + HOUR, false);
            s.team_version = version;
            s.nonce = format!("{version:032x}");
            s.bindings = vec![v1::FlowRoleBinding {
                slot: "developer".into(),
                to: Some(To::Agent(identity("n", agent, 7))),
            }];
            let s = with_flow(&n.owner, s, checking(argv));
            teams.take_flow(&s, NOW).unwrap();
            s
        };
        let s = enabled(3, "b");
        teams
            .note_flow_give(P, &s.flow_sha256, "t-1", "b", &"07".repeat(16))
            .unwrap()
            .expect("noted");
        let answer = ask_for_the_check(&n, &s, 1).unwrap();
        enabled(4, "b");
        // Longer than the looks in a row that end a check.
        assert!(
            answer
                .recv_timeout(std::time::Duration::from_secs(2))
                .is_err(),
            "the agent is still named: its check goes on"
        );
        enabled(5, "c");
        let said = answer
            .recv_timeout(std::time::Duration::from_secs(15))
            .expect("ended long before its own time");
        assert!(said.is_err(), "never an outcome: {said:?}");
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
                        holder: Box::new(move |agent, project, task, _flow| {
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
                        holds: Box::new(|_, _, _, _| true),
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
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = [\"sh\", \"-c\", \"printf '\\\\033[?2004h'; exec sh\"]\n",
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
        // t-15678: every check passes and the claim is refused (the board here does not know the agent): what was recorded before the give is what stands after
        // it, for the card given here to another agent, to this very one, and to none.
        let sha = &good.statement.as_ref().unwrap().flow_sha256;
        let d = at("pinned", &target, &good);
        let takes_a_paste = || {
            let id = AgentId::new(target.clone());
            n.ctx.sup().terminal(&id).unwrap().bracketed_paste()
        };
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !takes_a_paste() {
            assert!(std::time::Instant::now() < end, "it never took a paste");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        for before in [None, Some("c"), Some(target.as_str())] {
            if let Some(agent) = before {
                assert!(teams
                    .record_flow_give(&project, sha, &d.task_id, agent)
                    .unwrap());
            }
            let refused = hub_flow_dispatch(&n.ctx, &d, NOW, true, &mut |_, _| true);
            assert_eq!(refused.unwrap_err().code, ErrorCode::MeshRecipientUnknown);
            assert_eq!(teams.flow_given_to(&project, &d.task_id).as_deref(), before);
        }
        let _ = super::super::execute::execute(
            &n.ctx,
            &Cmd::AgentStop(v1::AgentStop {
                agent_id: target,
                ..Default::default()
            }),
        );
    }

    #[test]
    fn t18338_hub_stop_takes_back_the_due_paste() {
        let n = node("shared-stop-due");
        let s = flow(&n.owner, P, "b", NOW + HOUR, false);
        keep(&n, "b", &s);
        let b = AgentId::new("b");
        let sha: [u8; 32] = s.flow_sha256.as_slice().try_into().unwrap();
        let d = n.mesh.dispatches();
        let now = std::time::Instant::now();
        let token = d.reserve(&b, now).unwrap();
        d.claimed(&b, "t-1", true);
        let given = crate::task_dispatch::Given {
            agent: b.clone(),
            task_id: "t-1".into(),
            shared: true,
            anchor: None,
            leader: Some(crate::task_dispatch::LeaderTag {
                with_skips: true,
                flow_ends: 0,
                project: P.into(),
                grant_version: 3,
                expires_at_ms: NOW + HOUR,
                flow: Some(sha),
                run: None,
            }),
        };
        assert!(d.fill(
            token,
            crate::task_dispatch::Held {
                prompt: "work".into(),
                given
            }
        ));
        let seen = crate::task_dispatch::Seen {
            id: b.clone(),
            running: true,
            terminal: true,
            run_id: None,
        };
        let mut due = false;
        let back = d.tick(
            &[seen],
            now,
            now,
            |_| (true, std::time::Duration::ZERO),
            |_| {
                due = true;
                let stop = || super::super::flow::withdraw_flow_task_gives(&n.ctx, P, &sha, "t-1");
                assert_eq!(stop(), 1, "the hub's Stop must take the unwritten paste");
                assert_eq!(stop(), 0, "a repeated Stop takes nothing");
                assert!(!d.is_running(&b, "t-1", true));
                true
            },
        );
        assert!(due && back.is_empty());
    }

    /// t-18985: even if a hub can retain the digest identity of a legacy claim, a node that heard its answer and delivered the prompt
    /// never fabricates an unanswered-claim release on a periodic retry or reconnect.
    #[test]
    fn a_received_claim_and_delivered_prompt_are_not_given_back_on_retry() {
        let dir = dir_of("t18985-received-claim");
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        let project = agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap();
        let fake = serde_json::to_string(&crate::supervisor::fake_agent_bin::path()).unwrap();
        let mut sup = supervisor();
        sup.register(
            agora_adapters::Manifest::parse(&format!(
                "kind = \"chat\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n\
                 [adapter]\ncommand = [{fake}, \"--adapter\", \"--turns\"]\n"
            ))
            .unwrap(),
        );
        let request = crate::supervisor::StartRequest {
            kind: "chat".into(),
            checkout: repo.clone(),
            worktree_root: repo.clone(),
            name: "chat".into(),
            base: None,
        };
        let agent = sup
            .start_in_directory(&request, project.clone(), std::time::Instant::now())
            .unwrap();
        let project = project.to_string();
        let n = node_with(dir, sup, repo);
        statements(&n, &project);
        started(&n, &project, agent.as_str(), 7);
        n.mesh
            .take_team_statement(&team(&project, agent.as_str()))
            .unwrap();
        n.mesh
            .mesh()
            .lock()
            .unwrap()
            .register(agora_mesh::broker::AgentInfo {
                id: agent.clone(),
                kind: "chat".into(),
                node: "n".into(),
                project: project.clone(),
                label: "chat".into(),
                worktree: String::new(),
                state: "idle".into(),
            });
        let now = crate::grants::now_ms();
        let statement = flow(&n.owner, &project, agent.as_str(), now + HOUR, true);
        n.mesh
            .hub_statements()
            .unwrap()
            .take_flow(&statement, now)
            .unwrap();
        let hub = Arc::new(CardLink {
            title: "received work",
            released: Mutex::default(),
        });
        n.mesh.set_remote(hub.clone());
        let mut given = give(&statement, "developer", agent.as_str());
        given.dispatch_ref = vec![71; 24];
        let response = hub_flow_dispatch(&n.ctx, &given, now, true, &mut |_, _| true).unwrap();
        let Some(v1::command_ok::Result::TaskDispatch(receipt)) = response.result else {
            panic!("a dispatch receipt");
        };
        assert!(
            !receipt.queued,
            "the fake adapter accepted the actual prompt immediately"
        );
        assert_eq!(
            n.mesh.flow_task_holder(&project, "t-1"),
            Some(agent.clone())
        );
        for _ in 0..3 {
            n.mesh
                .hub_welcomed(&[agora_protocol::handshake::BOARD_HISTORY_V1.to_string()]);
            n.mesh.retry_releases();
        }
        assert!(
            hub.released.lock().unwrap().is_empty(),
            "no revision or digest release after acknowledged delivery"
        );
        assert_eq!(n.mesh.flow_task_holder(&project, "t-1"), Some(agent));
    }
}
