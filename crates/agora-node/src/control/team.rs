//! ADR-0155 (t-2125 slice 2): the owner's `TeamRoleSet` and `TeamUnbind` for a project this node alone writes.
//!
//! The node vouches only for its own facts: the identity must name this node, a role is given only to the agent the ledger shows with
//! that first run, and a run is bound only when the supervisor runs it for that agent now. A command's body never proves a run. The
//! board's writer ([`crate::mesh_server::MeshServer::change_team`]) then judges the change against the team's version.

use super::actions::{capability_missing, invalid};
use super::*;
use crate::mesh_server::team_writer::{grant_of, identity_of, role_of, run_of};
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
    // ADR-0155 slice 2: the leader's grant needs the team writer too, and is named by its own capability.
    let missing = if matches!(cmd, Cmd::TeamGrantSet(_)) {
        agora_protocol::handshake::TEAM_LEADER_GIVE_V1
    } else {
        agora_protocol::handshake::TEAM_V1
    };
    let mesh = ctx
        .mesh
        .as_ref()
        .filter(|mesh| mesh.team_writer())
        .ok_or_else(|| capability_missing(missing))?;
    if let Cmd::SpecialistRequest(c) = cmd {
        if !ctx.has_project(&c.project_id) {
            return Err(invalid("project_id"));
        }
        if let Some(v1::specialist_request::Action::Assign(a)) = &c.action {
            let id = named(ctx, &c.project_id, a.agent.as_ref())?;
            let run = run_of(&a.run_id).ok_or_else(|| invalid("expected_run_id"))?;
            if !attested(ctx, &id) || live(&id.agent) != Some(*run.as_bytes()) {
                return Err(invalid("expected_run_id"));
            }
        }
        return Ok(v1::CommandOk {
            result: Some(Ok_::SpecialistCatalogue(
                mesh.specialist_request(c, |id| attested(ctx, id))?,
            )),
        });
    }
    let request = match cmd {
        Cmd::TeamRoleSet(set) => role_set(ctx, set, live)?,
        Cmd::TeamGrantSet(set) => grant_set(ctx, mesh, set, live, crate::grants::now_ms())?,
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
            // ADR-0189: an agent recorded under a former id of the project (a repository that moved) is the project's.
            if !agora_core::same_project(&entry.project_id, &set.project_id) {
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
/// ADR-0155 slice 2 (t-2128 S2b): the owner's `TeamGrantSet` for a project this node's board writes. A grant is taken only when it is for
/// this project (its folded id), made at the next version, names the leader as this node's ledger shows it (this node, the first run
/// it recorded, an agent of this project) bound to the run the supervisor runs it under now, and carries the signature of one of the
/// owner's own trusted devices ([`crate::grants::Grants::team_grant_action`], which also checks its actions, times and nonce). The team
/// itself checks that it is still the leader's bound run at the write. An end is the owner's command alone (it only narrows).
fn grant_set(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    set: &v1::TeamGrantSet,
    live: impl Fn(&AgentId) -> Option<[u8; 16]>,
    now: u64,
) -> Result<TeamRequest, Error> {
    use v1::team_grant_set::Change;
    if !ctx.has_project(&set.project_id) {
        return Err(invalid("project_id"));
    }
    let g = match &set.change {
        Some(Change::Grant(g)) => g,
        Some(Change::End(true)) => {
            // The grant in force names who it ended for; without one there is nothing to end.
            let team = mesh.local_team(&set.project_id);
            let leader = team
                .grant()
                .map(|g| g.leader.clone())
                .ok_or_else(|| invalid("change"))?;
            return Ok(TeamRequest {
                project: set.project_id.clone(),
                expected: set.expected_team_version,
                identity: leader,
                command: TeamCommand::GrantEnd,
            });
        }
        Some(Change::End(false)) | None => return Err(invalid("change")),
    };
    // ADR-0189 (A): a grant the owner signed under a former id of the project is the project's (its signature is checked as signed).
    if !agora_core::same_project(&g.project_id, &set.project_id)
        || set.expected_team_version.checked_add(1) != Some(g.team_version)
    {
        return Err(invalid("grant"));
    }
    let grant = grant_of(g).ok_or_else(|| invalid("grant"))?;
    if grant.leader.node.as_str() != ctx.node_id {
        return Err(invalid("grant"));
    }
    let entry = ctx
        .ledger
        .as_ref()
        .and_then(|ledger| ledger.get(grant.leader.agent.as_str()))
        .ok_or_else(|| invalid("grant"))?;
    if !agora_core::same_project(&entry.project_id, &set.project_id)
        || entry.first_run != Some(*grant.leader.first_run.as_bytes())
        || entry.ended
        || live(&grant.leader.agent) != Some(*grant.bound_run.as_bytes())
    {
        return Err(invalid("grant"));
    }
    let grants = ctx
        .local_review_grants
        .as_ref()
        .ok_or_else(|| capability_missing(agora_protocol::handshake::TEAM_LEADER_GIVE_V1))?;
    grants.team_grant_action(g, now)?;
    Ok(TeamRequest {
        project: set.project_id.clone(),
        expected: set.expected_team_version,
        identity: grant.leader.clone(),
        command: TeamCommand::GrantSet { grant },
    })
}

/// ADR-0155 slice 2 (t-2128 S3): a leader's give on this node, after the mesh found the calling run is the grant's bound run with `give` in
/// force: the stored grant is checked again (the owner's device still vouches for it, without renewing its trust), an agent that acts
/// without asking takes it only when the grant says so, and then it is given as a person's Give is (`TaskDispatch`, the same claim,
/// delivery and `TaskDispatched`), `by_user` naming the leader (`leader:<agent_id>`).
pub(crate) fn leader_task_dispatch(
    ctx: &ControlContext,
    give: &crate::mesh_server::LeaderGive<'_>,
) -> Result<serde_json::Value, Error> {
    let refused = |reason: &str| {
        Error::new(ErrorCode::TeamGrantRefused)
            .with("project_id", give.project)
            .with("reason", reason)
    };
    let wire = <v1::TeamGrant as prost::Message>::decode(give.grant.statement.as_slice())
        .map_err(|_| refused("signature"))?;
    ctx.local_review_grants
        .as_ref()
        .ok_or_else(|| refused("signature"))?
        .team_grant_vouched(&wire, give.now_ms)
        .map_err(|_| refused("signature"))?;
    if !give.grant.include_skip_permissions && ctx.sup().skips_permissions_now(give.agent) {
        return Err(refused("skip_permissions"));
    }
    // The grant is this node's board's: the give is made there or not at all (agora-ac's F1). While a hand-over freezes the board, or once
    // the project is shared, a leader action is `team.joining`; the bound dispatch checks the board again under its lock.
    if !ctx
        .mesh
        .as_ref()
        .is_some_and(|m| m.team_board_writable(give.project))
    {
        return Err(Error::new(ErrorCode::TeamJoining).with("project_id", give.project));
    }
    let ok = super::actions::task_dispatch_as(
        ctx,
        &v1::TaskDispatch {
            project_id: give.project.to_string(),
            task_id: give.task_id.to_string(),
            agent_id: give.agent.as_str().to_string(),
            by_user: format!("leader:{}", give.leader.as_str()),
            local_board_node_id: ctx.node_id.clone(),
            ..Default::default()
        },
        Some(crate::task_dispatch::LeaderTag {
            with_skips: give.grant.include_skip_permissions,
            flow_ends: 0,
            project: give.project.to_string(),
            grant_version: give.grant.version,
            expires_at_ms: give.grant.expires_at_ms,
            flow: None,
            run: None,
        }),
    )?;
    // The grant may have ended while the task was claimed (agora-ac's F2): a give held or queued under it is dropped now. One already
    // typed into the agent stays, as ADR-0155 point 4 says.
    if drop_if_grant_gone(
        ctx,
        give.project,
        give.grant.version,
        crate::grants::now_ms(),
    ) > 0
    {
        return Err(Error::new(ErrorCode::TeamNotLeader).with("project_id", give.project));
    }
    let r = match ok.result {
        Some(Ok_::TaskDispatch(r)) => r,
        _ => v1::TaskDispatchResult::default(),
    };
    Ok(serde_json::json!({
        "task_id": give.task_id,
        "agent": give.agent.as_str(),
        "queued": r.queued,
        "queue_len": r.queue_len,
    }))
}

/// ADR-0155 slice 2 (t-2128 S4, agora-ac's F2): after a leader's give, the grant it was made under is checked again: if it is no longer the
/// one in force on this node's board, or it expired, the gives under it that are not typed yet are dropped. Returns how many.
pub(super) fn drop_if_grant_gone(
    ctx: &ControlContext,
    project: &str,
    version: u64,
    now: u64,
) -> usize {
    if grant_stands(ctx, project, version, now) {
        return 0;
    }
    withdraw_leader_gives(ctx, |t| {
        t.flow.is_none() && t.project == project && t.grant_version == version
    })
}

/// Whether the grant in force on this node's own board of `project` is still the one of `version`, and not expired at `now`.
fn grant_stands(ctx: &ControlContext, project: &str, version: u64, now: u64) -> bool {
    ctx.mesh.as_ref().is_some_and(|m| {
        m.local_team(project)
            .grant()
            .is_some_and(|g| g.version == version && now < g.expires_at_ms)
    })
}

/// t-15769: what the giver of `given`, whose claim just went through, may no longer do, though it could when the give was checked: give
/// under that grant at all, or to an agent that acts without asking now. The claim takes a write to disk or an answer of the hub, and a free
/// agent gets its prompt right after it. With the refusal comes the reason the card is given back with. What stays open are the few
/// instructions between this look and the prompt: no lock spans the grant, the agent's mode and its terminal. A flow's own end is asked by
/// [`super::flow`].
pub(super) fn lapsed_in_claim(
    ctx: &ControlContext,
    given: &crate::task_dispatch::Given,
    now: u64,
) -> Option<(Error, v1::DispatchFailureReason)> {
    use v1::DispatchFailureReason::{Expired, FlowStopped, LeaderChanged};
    let tag = given.leader.as_ref()?;
    let project = tag.project.as_str();
    if tag.flow.is_none() {
        let stands = if given.shared {
            super::hub_give::shared_grant_stands
        } else {
            grant_stands
        };
        if !stands(ctx, project, tag.grant_version, now) {
            let why = if tag.expires_at_ms <= now {
                Expired
            } else {
                LeaderChanged
            };
            let e = Error::new(ErrorCode::TeamNotLeader).with("project_id", project);
            return Some((e, why));
        }
    }
    if !ctx.sup().skips_permissions_now(&given.agent) {
        return None;
    }
    let mesh = ctx.mesh.as_ref();
    let included = mesh.and_then(|mesh| flow_includes_unasking(mesh, given));
    if included.unwrap_or(tag.with_skips) {
        return None;
    }
    Some(if tag.flow.is_some() {
        let e = Error::new(ErrorCode::FlowPolicyOff).with("policy", "skip_permissions");
        (e, FlowStopped)
    } else {
        let e = Error::new(ErrorCode::TeamGrantRefused)
            .with("project_id", project)
            .with("reason", "skip_permissions");
        (e, LeaderChanged)
    })
}

/// t-15769: the gives that wait in the queue of a structured agent that began to act without asking, and whose grant or flow does not
/// include such agents, are dropped and their cards given back. For a flow the statement in force says it (t-15866), so its give held for
/// a terminal agent is asked too. Returns how many.
pub(super) fn withdraw_from_unasking(ctx: &ControlContext) -> usize {
    let Some(mesh) = ctx.mesh.as_ref() else {
        return 0;
    };
    let mut lapsed = mesh.dispatches().queued_for_asking();
    lapsed.extend(mesh.dispatches().untyped_flow_gives());
    if lapsed.is_empty() {
        return 0;
    }
    {
        let sup = ctx.sup();
        lapsed.retain(|g| sup.skips_permissions_now(&g.agent));
    }
    lapsed.retain(|g| flow_includes_unasking(mesh, g) != Some(true));
    let taken = mesh.dispatches().take_gives(&lapsed);
    let cause = v1::DispatchFailureReason::LeaderChanged;
    // t-16050: put back at a flow's give, uncounted: the flow does not choose this agent again while it acts without asking.
    give_back_taken(ctx, mesh, taken, cause, |given, reason| {
        mesh.give_back_at_its_give(given, reason, false);
    })
}

/// ADR-0155 slice 2 (t-2128 S4): drops every leader give `ended` says no longer stands that has not reached its agent: a terminal agent's
/// held prompt, and a structured agent's prompt that still waits in its queue (taken out, with its chat entry); each one's task is given
/// back, open again ("leader changed"). A queued prompt already sent reached the agent and stays. Returns how many were dropped.
pub(crate) fn withdraw_leader_gives(
    ctx: &ControlContext,
    ended: impl Fn(&crate::task_dispatch::LeaderTag) -> bool,
) -> usize {
    let Some(mesh) = ctx.mesh.as_ref() else {
        return 0;
    };
    let taken = mesh.dispatches().take_leader_gives(ended);
    give_back_untyped(ctx, mesh, taken, v1::DispatchFailureReason::LeaderChanged)
}

/// The supervision round at `now`: the gives whose time is over and that have not reached their agents are dropped. Returns how many.
pub(crate) fn withdraw_ended_gives(ctx: &ControlContext, now: u64) -> usize {
    let ended = withdraw_leader_gives(ctx, |t| t.flow.is_none() && t.expires_at_ms <= now);
    let Some(mesh) = ctx.mesh.as_ref() else {
        return ended;
    };
    let mut flows = mesh.dispatches().untyped_flow_gives();
    flows.retain(|g| flow_ends_at(mesh, g).is_some_and(|ends| ends <= now));
    if flows.is_empty() {
        return ended;
    }
    let taken = mesh.dispatches().take_gives(&flows);
    ended + give_back_untyped(ctx, mesh, taken, v1::DispatchFailureReason::Expired)
}

/// t-15866: when the time of the flow's give `g` is over: the end the owner signed last for that flow, or, for a flow this node no longer
/// keeps, the one it was given under. `None` for every other give.
fn flow_ends_at(
    mesh: &crate::mesh_server::MeshServer,
    g: &crate::task_dispatch::Given,
) -> Option<u64> {
    let tag = g.leader.as_ref()?;
    let kept = mesh.flow_statement_kept(g.shared, &tag.project, tag.flow.as_ref()?);
    Some(kept.map_or(tag.expires_at_ms, |s| s.expires_at_ms))
}

/// t-15866: whether the owner's statement in force for the flow of `g` includes agents that act without asking. `None` when `g` is no flow's.
fn flow_includes_unasking(
    mesh: &crate::mesh_server::MeshServer,
    g: &crate::task_dispatch::Given,
) -> Option<bool> {
    let tag = g.leader.as_ref()?;
    let kept = mesh.flow_statement_kept(g.shared, &tag.project, tag.flow.as_ref()?);
    Some(kept.is_some_and(|s| s.include_skip_permissions))
}

/// t-15709: before this node hands `project`'s board to the hub (the board still writable, no give starting): every give there that has
/// not reached its agent, a flow's, a leader's or a person's, is taken out of its agent's queue and its card released on this board, so
/// the card goes to the hub open, never claimed by an agent whose prompt would name a card that is no longer here. A prompt already
/// being sent stays with its agent, as typed. A flow's run is put back at its give in the release's own write, not counted as a failed
/// delivery; any other card is given back as an undelivered one (`Unspecified`: the hand-over may still be refused). Returns how many.
pub(crate) fn take_back_project_gives(ctx: &ControlContext, project: &str) -> usize {
    let Some(mesh) = ctx.mesh.as_ref() else {
        return 0;
    };
    take_back_project_gives_with(mesh, &ctx.supervisor, &ctx.chat, project)
}

/// [`take_back_project_gives`] with the parts of the control context it uses, each taken alone and let go at once.
pub(crate) fn take_back_project_gives_with(
    mesh: &crate::mesh_server::MeshServer,
    supervisor: &std::sync::Mutex<crate::supervisor::Supervisor>,
    chat: &crate::chat::ChatBoard,
    project: &str,
) -> usize {
    let (held, queued) = mesh.dispatches().take_project_gives(project);
    let now = crate::grants::now_ms();
    let mut back = held;
    for (tag, given) in queued {
        // Out of the agent's queue first; one the queue is sending stays with the queue's own report.
        let unqueued = supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .adapter_unqueue(&given.agent, tag);
        if unqueued {
            chat.drop_queued_on_purpose(&given.agent, &[tag], now);
            back.extend(mesh.dispatches().dropped(&given.agent, &[tag]));
        }
    }
    for given in &back {
        mesh.give_back_at_hand_over(given);
    }
    if !back.is_empty() {
        crate::log_line!(
            "hand-over: {project}: {} card(s) given here and not typed taken back before the board goes to the hub",
            back.len()
        );
    }
    back.len()
}

/// The gives `taken` (held, and queued with their tags) given back: out of each agent's queue first, then their cards released. Returns
/// how many. A grant that expired before withdrawal takes the expiry reason.
pub(crate) fn give_back_untyped(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    taken: Taken,
    cause: v1::DispatchFailureReason,
) -> usize {
    give_back_taken(ctx, mesh, taken, cause, |given, reason| {
        // t-16103: the time of a flow being over is no agent's no to the card.
        if reason == v1::DispatchFailureReason::Expired {
            mesh.give_back_at_its_give(given, reason, false);
        } else {
            mesh.give_back_with_reason(given, reason);
        }
    })
}

/// The gives taken out: held, and queued with their tags.
type Taken = (
    Vec<crate::task_dispatch::Given>,
    Vec<(u64, crate::task_dispatch::Given)>,
);

/// [`give_back_untyped`], each card released by `release`.
fn give_back_taken(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    (held, queued): Taken,
    cause: v1::DispatchFailureReason,
    release: impl Fn(&crate::task_dispatch::Given, v1::DispatchFailureReason),
) -> usize {
    let now = crate::grants::now_ms();
    let mut back: Vec<crate::task_dispatch::Given> = held;
    for (tag, given) in queued {
        // Out of the agent's queue first; only then forgotten here. One the queue is sending stays with the queue's own report.
        if ctx.sup().adapter_unqueue(&given.agent, tag) {
            ctx.chat.drop_queued_on_purpose(&given.agent, &[tag], now);
            back.extend(mesh.dispatches().dropped(&given.agent, &[tag]));
        }
    }
    for given in &back {
        let reason = match &given.leader {
            Some(tag) if flow_ends_at(mesh, given).unwrap_or(tag.expires_at_ms) <= now => {
                v1::DispatchFailureReason::Expired
            }
            Some(tag) if tag.flow.is_some() && cause != v1::DispatchFailureReason::Expired => {
                v1::DispatchFailureReason::FlowStopped
            }
            _ => cause,
        };
        release(given, reason);
    }
    back.len()
}

fn named(
    ctx: &ControlContext,
    project: &str,
    agent: Option<&v1::TeamAgentIdentity>,
) -> Result<AgentIdentity, Error> {
    if !ctx.has_project(project) {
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
pub(super) fn attested(ctx: &ControlContext, identity: &AgentIdentity) -> bool {
    ctx.ledger
        .as_ref()
        .and_then(|ledger| ledger.get(identity.agent.as_str()))
        .is_some_and(|entry| entry.first_run == Some(*identity.first_run.as_bytes()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
// ADR-0169 (t-6003): the flow commands' tests use this node too.
pub(super) mod tests {
    use super::*;
    use agora_mesh::broker::team::TEAM_NOTICE;
    use agora_mesh::broker::{AgentInfo, Limits};
    use std::collections::BTreeSet;

    pub(in crate::control) const P: &str = "p";
    pub(in crate::control) const RUN_A: [u8; 16] = [0xa1; 16];
    const RUN_B: [u8; 16] = [0xb1; 16];

    pub(in crate::control) struct Node {
        pub(in crate::control) ctx: ControlContext,
        pub(in crate::control) mesh: Arc<crate::mesh_server::MeshServer>,
        ledger: Arc<crate::ledger::Ledger>,
        pub(in crate::control) dir: PathBuf,
        /// ADR-0155 slice 2: the owner's device `dev-1`, trusted on this node as one of the owner's own.
        pub(in crate::control) owner: ring::signature::EcdsaKeyPair,
    }

    /// The approvals' own verifier is not what a grant is checked with (the owner-marked trust file is), so it refuses everything.
    struct Nobody;
    impl crate::approvals::Verifier for Nobody {
        fn verify(&self, _device: &str, _message: &[u8], _signature: &[u8]) -> bool {
            false
        }
    }

    /// A key pair; when `trusted_as` names a data folder, the key is trusted there as `id` (an owner device when `owner`).
    pub(in crate::control) fn device_key(
        trusted_as: Option<(&std::path::Path, &str, bool)>,
    ) -> ring::signature::EcdsaKeyPair {
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
        let rng = ring::rand::SystemRandom::new();
        let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(alg, pkcs8.as_ref(), &rng).unwrap();
        if let Some((data, id, owner)) = trusted_as {
            let file = data.join(crate::approvals::TRUSTED_DEVICES_FILE);
            crate::device_trust::confirm(&file, id, key.public_key().as_ref(), owner).unwrap();
        }
        key
    }

    impl Drop for Node {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// A node `n` with projects `p` and `q`, a ledger and a mesh with the team writer on; agents a (first run 1) and b (first run 2)
    /// started in `p`, c (first run 3) in `q`, all registered with the broker.
    fn node(tag: &str) -> Node {
        node_with(tag, &BTreeSet::new())
    }

    /// [`node`], with `review` the projects whose board has Review on (a board the hub can take in a hand-over).
    pub(in crate::control) fn node_with(tag: &str, review: &BTreeSet<String>) -> Node {
        node_from(tag, review, true, false)
    }

    /// [`node_with`]; `configured`: `p` and `q` are the node's own projects (`node_projects`); `bound`: the owner confirmed a folder of
    /// each here instead, as for agents launched from a chosen folder (t-6016).
    fn node_from(tag: &str, review: &BTreeSet<String>, configured: bool, bound: bool) -> Node {
        node_at(tag, review, configured, bound, P, P)
    }

    /// [`node_from`] with `project` for `p`, whose agents a and b the ledger recorded under `recorded` (ADR-0189: an id from before the
    /// project's repository moved).
    fn node_at(
        tag: &str,
        review: &BTreeSet<String>,
        configured: bool,
        bound: bool,
        project_p: &str,
        recorded: &str,
    ) -> Node {
        let dir = std::env::temp_dir().join(format!("agora-team-cmd-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        if bound {
            std::fs::create_dir_all(dir.join("worktrees")).unwrap();
            std::fs::write(
                dir.join("worktrees").join(crate::directory::BINDINGS_FILE),
                serde_json::json!({ "/f/p": project_p, "/f/q": "q" }).to_string(),
            )
            .unwrap();
        }
        let mesh = Arc::new(
            crate::mesh_server::MeshServer::new(&dir.join("m"), Limits::default()).unwrap(),
        );
        mesh.open_local_boards(&dir.join("data"), "n", review);
        mesh.set_team_writer(true);
        let ledger = Arc::new(crate::ledger::Ledger::in_memory());
        for (agent, project, first) in [("a", project_p, 1), ("b", project_p, 2), ("c", "q", 3)] {
            ledger.observe(
                &agora_protocol::v1::event::Body::AgentStarted(v1::AgentStarted {
                    agent_id: agent.into(),
                    project_id: if project == project_p {
                        recorded.into()
                    } else {
                        project.into()
                    },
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
        let projects = [project_p, "q"]
            .into_iter()
            .filter(|_| configured)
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
        // ADR-0155 slice 2: the owner's device, and the grants the node checks a leader's grant with.
        let owner = device_key(Some((&dir.join("data"), "dev-1", true)));
        let _stranger = device_key(Some((&dir.join("data"), "dev-2", false)));
        let approvals = Arc::new(crate::approvals::NodeApprovals::new("n", Box::new(Nobody)));
        let grants =
            crate::grants::Grants::new("n", approvals, crate::grants::SignedCommands::default())
                .with_owner_file(
                    dir.join("data")
                        .join(crate::approvals::TRUSTED_DEVICES_FILE),
                );
        let ctx = ctx.with_local_review_grants(Arc::new(grants));
        Node {
            ctx,
            mesh,
            ledger,
            dir,
            owner,
        }
    }

    impl Node {
        /// Runs `cmd` while a runs `RUN_A` and b runs `RUN_B`.
        pub(in crate::control) fn run(&self, cmd: Cmd) -> Result<v1::ProjectTeam, Error> {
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

        pub(in crate::control) fn store(&self) -> Option<Vec<u8>> {
            std::fs::read(self.dir.join("data").join("local-task-boards.json")).ok()
        }

        /// How many team notices `agent` was told, as it reads its inbox: reading marks them read, so the next change tells it again
        /// (an unread one is not filed twice).
        fn notices(&self, agent: &str) -> usize {
            let mesh = self.mesh.mesh();
            let mut mesh = mesh.lock().unwrap();
            let id = AgentId::new(agent);
            let told = mesh
                .inbox(&id, None, 100)
                .unwrap()
                .iter()
                .filter(|m| m.kind == "team" && m.body == TEAM_NOTICE)
                .count();
            let newest = mesh.inbox_newest(&id).unwrap_or(0);
            mesh.mark_read_upto(&id, newest);
            told
        }
    }

    pub(in crate::control) fn who(agent: &str, first: u8) -> v1::TeamAgentIdentity {
        v1::TeamAgentIdentity {
            node_id: "n".into(),
            agent_id: agent.into(),
            first_run_id: vec![first; 16],
        }
    }

    pub(in crate::control) fn set(
        version: u64,
        agent: v1::TeamAgentIdentity,
        run: &[u8],
        role: v1::TeamRole,
    ) -> Cmd {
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
    fn specialist_assignments_check_live_runs_and_refuse_stale_retries() {
        use v1::specialist_request::Action;
        let n = node("specialist");
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Developer))
            .unwrap();
        let ask = |expected, action| {
            team_command_with(
                &n.ctx,
                &Cmd::SpecialistRequest(v1::SpecialistRequest {
                    project_id: P.into(),
                    expected_team_version: expected,
                    action: Some(action),
                }),
                |_| Some(RUN_A),
            )
        };
        let create = Action::Create(v1::SpecialistDefinition {
            name: "Design".into(),
            icon: "palette".into(),
            base: v1::TeamRole::Developer as i32,
            instructions: "Check focus".into(),
            role: None,
        });
        ask(1, create.clone()).unwrap();
        assert!(ask(1, create).is_err());
        let assign = |run| {
            Action::Assign(v1::SpecialistAssignment {
                agent: Some(who("a", 1)),
                run_id: run,
                role: Some(v1::SpecialistRevision { id: 2, revision: 2 }),
            })
        };
        assert!(ask(2, assign(RUN_B.to_vec())).is_err());
        let before = n.notices("a");
        ask(2, assign(RUN_A.to_vec())).unwrap();
        assert_eq!(n.notices("a"), before + 1);
        let Some(Ok_::SpecialistCatalogue(data)) = ask(0, Action::Read(true)).unwrap().result
        else {
            panic!()
        };
        assert_eq!((data.team_version, data.assignments.len()), (3, 1));
        assert!(n
            .run(set(3, who("a", 1), &RUN_A, v1::TeamRole::Reviewer))
            .is_err());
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

    /// t-6016: on a node with no `node_projects`, a project the owner confirmed a folder of (its agents were launched from it) takes
    /// every team command: a leader bound to its run, another role, unbind, binding again, and the owner's grant. A project only on
    /// the board takes them too. The other checks hold: an agent of another project is still `agent`, and a project the node neither
    /// has nor writes is still `project_id`.
    #[test]
    fn a_folder_launched_project_takes_every_team_command_and_the_other_checks_hold() {
        let n = node_from("folders", &BTreeSet::new(), false, true);
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        n.run(set(1, who("b", 2), &[], v1::TeamRole::Developer))
            .unwrap();
        n.run(unbind(2, who("a", 1), &RUN_A)).unwrap();
        n.run(set(3, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        let team = n
            .run(grant_with(
                &n.owner,
                "dev-1",
                P,
                4,
                who("a", 1),
                &RUN_A,
                NONCE,
                crate::grants::now_ms(),
            ))
            .unwrap();
        assert_eq!(team.team_version, 5);
        assert_eq!(
            refused(n.run(set(5, who("c", 3), &[], v1::TeamRole::Developer))),
            invalid("agent"),
            "c is in q"
        );
        let mut unknown = set(5, who("a", 1), &RUN_A, v1::TeamRole::Developer);
        if let Cmd::TeamRoleSet(s) = &mut unknown {
            s.project_id = "elsewhere".into();
        }
        assert_eq!(refused(n.run(unknown)), invalid("project_id"));
        // Neither configured nor confirmed: only a project the board has is the node's.
        let n = node_from("board-only", &[P.to_owned()].into(), false, false);
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        let mut q = set(0, who("c", 3), &[], v1::TeamRole::Developer);
        if let Cmd::TeamRoleSet(s) = &mut q {
            s.project_id = "q".into();
        }
        assert_eq!(
            refused(n.run(q)),
            invalid("project_id"),
            "q is not on the board"
        );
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
        assert_eq!(n.notices("a"), 1);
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
        assert_eq!(n.notices("a"), 2);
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
        assert_eq!(n.notices("a"), 1);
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

    /// ADR-0155 slice 2: a grant to `leader` bound to `bound`, made at `expected + 1`, signed by `key` as `device` at `issued` for 4 hours.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::control) fn grant_with(
        key: &ring::signature::EcdsaKeyPair,
        device: &str,
        project: &str,
        expected: u64,
        leader: v1::TeamAgentIdentity,
        bound: &[u8],
        nonce: &str,
        issued: u64,
    ) -> Cmd {
        let mut g = v1::TeamGrant {
            project_id: project.into(),
            leader: Some(leader),
            bound_run_id: bound.to_vec(),
            team_version: expected + 1,
            actions: vec!["create".into(), "give".into()],
            include_skip_permissions: false,
            issued_at_ms: issued,
            expires_at_ms: issued + agora_protocol::team_grant::DEFAULT_GRANT_MS,
            nonce: nonce.into(),
            signer_device_id: device.into(),
            signature: Vec::new(),
        };
        let rng = ring::rand::SystemRandom::new();
        g.signature = key
            .sign(&rng, &agora_protocol::team_grant::message_of(&g))
            .unwrap()
            .as_ref()
            .to_vec();
        Cmd::TeamGrantSet(v1::TeamGrantSet {
            project_id: P.into(),
            expected_team_version: expected,
            change: Some(v1::team_grant_set::Change::Grant(g)),
        })
    }

    const NONCE: &str = "00112233445566778899aabbccddeeff";

    /// ADR-0189 (A): after a project's repository moved, its agents recorded under the old id take a role, and the owner's grant signed
    /// under the old id is taken (its signature checked as signed); a grant signed for another repository is not.
    #[test]
    fn a_moved_projects_agents_and_a_grant_signed_under_its_old_id_take_team_commands() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        let n = node_at("moved", &BTreeSet::new(), true, false, &new, &old);
        let in_new = |cmd: Cmd| match cmd {
            Cmd::TeamRoleSet(mut s) => {
                s.project_id = new.clone();
                Cmd::TeamRoleSet(s)
            }
            Cmd::TeamGrantSet(mut s) => {
                s.project_id = new.clone();
                Cmd::TeamGrantSet(s)
            }
            other => other,
        };
        n.run(in_new(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader)))
            .unwrap();
        n.run(in_new(set(1, who("b", 2), &[], v1::TeamRole::Developer)))
            .unwrap();
        let now = crate::grants::now_ms();
        for other in [
            format!("github.com/ersinkoc/agora#{}", "1".repeat(40)),
            format!("github.com/agorawing/other#{root}"),
        ] {
            let g = grant_with(
                &n.owner,
                "dev-1",
                &other,
                2,
                who("a", 1),
                &RUN_A,
                NONCE,
                now,
            );
            assert_eq!(refused(n.run(in_new(g))), invalid("grant"), "{other}");
        }
        let team = n
            .run(in_new(grant_with(
                &n.owner,
                "dev-1",
                &old,
                2,
                who("a", 1),
                &RUN_A,
                "ffeeddccbbaa99887766554433221100",
                now,
            )))
            .unwrap();
        assert_eq!(team.team_version, 3);
    }

    fn end(expected: u64, end: bool) -> Cmd {
        Cmd::TeamGrantSet(v1::TeamGrantSet {
            project_id: P.into(),
            expected_team_version: expected,
            change: Some(v1::team_grant_set::Change::End(end)),
        })
    }

    /// ADR-0155 slice 2 (t-2128 S2b): the owner's grant to the leader is taken at the next version, kept on disk with the team (the store
    /// then at version 3) and read back after a restart; Remove ends it, and so does choosing another leader.
    #[test]
    fn the_owners_grant_to_the_bound_leader_is_kept_with_the_team_and_ends_with_it() {
        let n = node("grant-ok");
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        let now = crate::grants::now_ms();
        let team = n
            .run(grant_with(
                &n.owner,
                "dev-1",
                P,
                1,
                who("a", 1),
                &RUN_A,
                NONCE,
                now,
            ))
            .unwrap();
        assert_eq!(team.team_version, 2);
        let kept = n.mesh.local_team(P);
        let g = kept.grant().expect("a grant in force");
        assert_eq!((g.version, g.bound_run.as_bytes()), (2, &RUN_A));
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(
            stored["version"], 3,
            "a store holding a grant is at version 3"
        );
        assert!(stored["teams"][0]["grant"]
            .as_str()
            .is_some_and(|h| !h.is_empty()));
        // A restart reads the grant back exactly.
        let again = Arc::new(
            crate::mesh_server::MeshServer::new(&n.dir.join("m2"), Limits::default()).unwrap(),
        );
        again.open_local_boards(&n.dir.join("data"), "n", &BTreeSet::new());
        again.set_team_writer(true);
        assert_eq!(again.local_team(P).grant(), Some(g));
        // A store that says version 2 but holds a grant is not one this node wrote: it is not read (no board, so no grant).
        let older = n.dir.join("data-older");
        std::fs::create_dir_all(&older).unwrap();
        let text = String::from_utf8(n.store().unwrap()).unwrap();
        assert!(text.contains("\"version\":3"));
        std::fs::write(
            older.join("local-task-boards.json"),
            text.replace("\"version\":3", "\"version\":2"),
        )
        .unwrap();
        let other = Arc::new(
            crate::mesh_server::MeshServer::new(&n.dir.join("m3"), Limits::default()).unwrap(),
        );
        other.open_local_boards(&older, "n", &BTreeSet::new());
        assert_eq!(other.local_team(P).grant(), None);
        assert_eq!(other.local_team(P).version(), 0);
        // Remove ends it; another end has nothing to end, and `end` false is no command.
        assert_eq!(refused(n.run(end(2, false))), invalid("change"));
        assert_eq!(n.run(end(2, true)).unwrap().team_version, 3);
        assert_eq!(n.mesh.local_team(P).grant(), None);
        assert_eq!(refused(n.run(end(3, true))), invalid("change"));
        // A new grant, then another leader: the grant ends in that version.
        n.run(grant_with(
            &n.owner,
            "dev-1",
            P,
            3,
            who("a", 1),
            &RUN_A,
            NONCE,
            now,
        ))
        .unwrap();
        n.run(set(4, who("b", 2), &RUN_B, v1::TeamRole::Leader))
            .unwrap();
        assert_eq!(n.mesh.local_team(P).grant(), None);
    }

    /// Each check the writer makes before it takes a grant refuses it with nothing changed: another project's id, another version, an
    /// agent that does not lead, a run that is not the leader's live bound run, the ledger's first run, a malformed nonce, a key that is
    /// not one of the owner's trusted devices, a device that is not the owner's, an expired grant; and with the writer off it is a
    /// missing capability.
    #[test]
    fn a_grant_the_writer_cannot_take_is_refused_and_nothing_changes() {
        let n = node("grant-refused");
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        n.run(set(1, who("b", 2), &RUN_B, v1::TeamRole::Developer))
            .unwrap();
        let now = crate::grants::now_ms();
        let before = n.store();
        let ok = |n: &Node, cmd: Cmd| refused(n.run(cmd));
        let stranger = device_key(None);
        for (cmd, expected) in [
            (
                grant_with(&n.owner, "dev-1", "q", 2, who("a", 1), &RUN_A, NONCE, now),
                invalid("grant"),
            ),
            (
                grant_with(&n.owner, "dev-1", P, 1, who("a", 1), &RUN_A, NONCE, now),
                invalid("team_version"),
            ),
            (
                grant_with(&n.owner, "dev-1", P, 2, who("b", 2), &RUN_B, NONCE, now),
                invalid("grant"),
            ),
            (
                grant_with(&n.owner, "dev-1", P, 2, who("a", 1), &RUN_B, NONCE, now),
                invalid("grant"),
            ),
            (
                grant_with(&n.owner, "dev-1", P, 2, who("a", 9), &RUN_A, NONCE, now),
                invalid("grant"),
            ),
            (
                grant_with(
                    &n.owner,
                    "dev-1",
                    P,
                    2,
                    who("a", 1),
                    &RUN_A,
                    "00112233445566778899AABBCCDDEEFF",
                    now,
                ),
                ("approval.signature_invalid".into(), String::new()),
            ),
            (
                grant_with(&stranger, "dev-1", P, 2, who("a", 1), &RUN_A, NONCE, now),
                ("approval.signature_invalid".into(), String::new()),
            ),
            (
                grant_with(
                    &n.owner,
                    "dev-1",
                    P,
                    2,
                    who("a", 1),
                    &RUN_A,
                    NONCE,
                    now - 20 * 60 * 1000,
                ),
                ("approval.signature_invalid".into(), String::new()),
            ),
            (
                grant_with(
                    &n.owner,
                    "dev-1",
                    P,
                    2,
                    who("a", 1),
                    &RUN_A,
                    NONCE,
                    now - agora_protocol::team_grant::DEFAULT_GRANT_MS - 1,
                ),
                ("team.grant_expired".into(), String::new()),
            ),
        ] {
            assert_eq!(ok(&n, cmd.clone()), expected, "{cmd:?}");
        }
        // A trusted device that is not one of the owner's own signs no grant.
        let not_owner = device_key(Some((&n.dir.join("data"), "dev-3", false)));
        assert_eq!(
            ok(
                &n,
                grant_with(&not_owner, "dev-3", P, 2, who("a", 1), &RUN_A, NONCE, now)
            )
            .0,
            "auth.forbidden"
        );
        assert_eq!(n.store(), before, "nothing was written");
        assert_eq!(n.mesh.local_team(P).version(), 2);
        n.mesh.set_team_writer(false);
        assert_eq!(
            ok(
                &n,
                grant_with(&n.owner, "dev-1", P, 2, who("a", 1), &RUN_A, NONCE, now)
            ),
            (
                "protocol.capability_missing".into(),
                agora_protocol::handshake::TEAM_LEADER_GIVE_V1.into()
            )
        );
    }

    /// ADR-0155 slice 2 (t-2128 S3): the control layer re-checks a stored grant before a leader's give: a statement the owner's device
    /// does not vouch for is refused (`team.grant_refused`, `signature`); one it vouches for goes on to the same give as a person's,
    /// which here finds no running agent to give it to.
    #[test]
    fn a_leaders_give_is_refused_unless_the_owners_device_still_vouches_for_the_grant() {
        // A Review board, which the hub can take in a hand-over.
        let n = node_with("leader-give", &[P.to_string()].into_iter().collect());
        // The project on this node's board, with a as its leader.
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        let now = crate::grants::now_ms();
        let statement = |key: &ring::signature::EcdsaKeyPair| {
            let Cmd::TeamGrantSet(v1::TeamGrantSet {
                change: Some(v1::team_grant_set::Change::Grant(g)),
                ..
            }) = grant_with(key, "dev-1", P, 1, who("a", 1), &RUN_A, NONCE, now)
            else {
                unreachable!()
            };
            crate::mesh_server::team_writer::grant_of(&g).unwrap()
        };
        let give = |grant: &agora_core::team::LeaderGrant| {
            leader_task_dispatch(
                &n.ctx,
                &crate::mesh_server::LeaderGive {
                    project: P,
                    task_id: "t-1",
                    agent: &AgentId::new("b"),
                    leader: &AgentId::new("a"),
                    grant,
                    now_ms: now,
                },
            )
        };
        let forged = give(&statement(&device_key(None))).unwrap_err();
        assert_eq!(
            (forged.code.as_str(), forged.params.get("reason")),
            (
                "team.grant_refused",
                Some(&agora_protocol::ParamValue::Str("signature".into()))
            )
        );
        let vouched = give(&statement(&n.owner)).unwrap_err();
        assert_eq!(
            vouched.code.as_str(),
            "mesh.recipient_unknown",
            "{vouched:?}"
        );
        // While a hand-over to the hub freezes the board, a leader's give is `team.joining`, never made on the hub's board (agora-ac's
        // F1); nothing is claimed.
        n.mesh.set_remote_allowed(true);
        n.mesh
            .hub_welcomed(&[agora_protocol::handshake::TEAM_V1.to_string()]);
        n.mesh
            .prepare_local_promotion(
                &v1::BoardJoinV2 {
                    project_id: P.into(),
                    transfer_id: vec![1; 16],
                },
                [9; 32],
                |_: &mut String, _: usize| {},
            )
            .unwrap();
        let joining = give(&statement(&n.owner)).unwrap_err();
        assert_eq!(
            (joining.code.as_str(), joining.params.get("project_id")),
            (
                "team.joining",
                Some(&agora_protocol::ParamValue::Str(P.into()))
            )
        );
    }

    /// ADR-0155 slice 2 (t-2128 S4): a leader's give held for its agent, whose grant ended, is dropped and its slot freed; a give of
    /// another grant is not.
    #[test]
    fn a_held_give_whose_grant_ended_is_dropped() {
        let n = node("withdraw");
        let dispatches = n.mesh.dispatches();
        let now = std::time::Instant::now();
        let hold = |agent: &str, version: u64| {
            let t = dispatches.reserve(&AgentId::new(agent), now).unwrap();
            assert!(dispatches.fill(
                t,
                crate::task_dispatch::Held {
                    prompt: "t".into(),
                    given: crate::task_dispatch::Given {
                        agent: AgentId::new(agent),
                        task_id: format!("t-{agent}"),
                        shared: false,
                        anchor: None,
                        leader: Some(crate::task_dispatch::LeaderTag {
                            with_skips: true,
                            flow_ends: 0,
                            project: P.into(),
                            grant_version: version,
                            expires_at_ms: u64::MAX,
                            flow: None,
                            run: None,
                        }),
                    },
                }
            ));
        };
        hold("a", 3);
        hold("b", 4);
        assert_eq!(withdraw_leader_gives(&n.ctx, |t| t.grant_version == 3), 1);
        assert!(
            dispatches.reserve(&AgentId::new("a"), now).is_ok(),
            "a's slot is free"
        );
        assert!(
            dispatches.reserve(&AgentId::new("b"), now).is_err(),
            "b's give stays"
        );
        assert_eq!(withdraw_leader_gives(&n.ctx, |t| t.grant_version == 3), 0);
    }

    /// agora-ac's F2: a give held under a grant that ended while its task was being claimed is dropped by the re-check after the give;
    /// one under the grant still in force stays.
    #[test]
    fn a_give_held_after_its_grant_ended_is_dropped_by_the_check_after_the_give() {
        let n = node("recheck");
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        let now = crate::grants::now_ms();
        n.run(grant_with(
            &n.owner,
            "dev-1",
            P,
            1,
            who("a", 1),
            &RUN_A,
            NONCE,
            now,
        ))
        .unwrap();
        let dispatches = n.mesh.dispatches();
        let instant = std::time::Instant::now();
        let hold = |agent: &str, version: u64| {
            let t = dispatches.reserve(&AgentId::new(agent), instant).unwrap();
            assert!(dispatches.fill(
                t,
                crate::task_dispatch::Held {
                    prompt: "t".into(),
                    given: crate::task_dispatch::Given {
                        agent: AgentId::new(agent),
                        task_id: format!("t-{agent}"),
                        shared: false,
                        anchor: None,
                        leader: Some(crate::task_dispatch::LeaderTag {
                            with_skips: true,
                            flow_ends: 0,
                            project: P.into(),
                            grant_version: version,
                            expires_at_ms: u64::MAX,
                            flow: None,
                            run: None,
                        }),
                    },
                }
            ));
        };
        // Under the grant in force (version 2): it stands, nothing is dropped.
        hold("b", 2);
        assert_eq!(drop_if_grant_gone(&n.ctx, P, 2, now), 0);
        // The grant ends (Remove), as if while the task was claimed: the held give goes.
        n.run(end(2, true)).unwrap();
        assert_eq!(drop_if_grant_gone(&n.ctx, P, 2, now), 1);
        assert!(dispatches.reserve(&AgentId::new("b"), instant).is_ok());
    }

    /// ADR-0189: after a project's repository moved, a leader's transfer (under a grant signed under the old id) to an agent the ledger
    /// recorded under the old id passes the ledger's check (here it then stops at the checkout, `target`); an agent recorded under
    /// another repository is not one (`to`).
    #[test]
    fn a_leaders_transfer_to_an_agent_recorded_under_a_moved_projects_old_id_passes_the_ledger() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        let n = node_at(
            "leader-xfer-moved",
            &[new.clone()].into_iter().collect(),
            true,
            false,
            &new,
            &old,
        );
        for (agent, project, first) in [
            (
                "e",
                format!("github.com/ersinkoc/agora#{}", "1".repeat(40)),
                5u8,
            ),
            ("f", format!("github.com/agorawing/other#{root}"), 6),
        ] {
            n.ledger.observe(
                &agora_protocol::v1::event::Body::AgentStarted(v1::AgentStarted {
                    agent_id: agent.into(),
                    project_id: project,
                    worktree_id: format!("/wt/{agent}"),
                    kind: "fake".into(),
                    run_id: vec![first; 16],
                    ..Default::default()
                }),
                1,
            );
        }
        let Cmd::TeamRoleSet(mut lead) = set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader) else {
            unreachable!()
        };
        lead.project_id = new.clone();
        n.run(Cmd::TeamRoleSet(lead)).unwrap();
        let (task, _) = n.mesh.checkpointed_card_in_for_test(&new, "a");
        let now = crate::grants::now_ms();
        let Cmd::TeamGrantSet(v1::TeamGrantSet {
            change: Some(v1::team_grant_set::Change::Grant(mut g)),
            ..
        }) = grant_with(&n.owner, "dev-1", &old, 1, who("a", 1), &RUN_A, NONCE, now)
        else {
            unreachable!()
        };
        g.actions = vec!["give".into(), "move_on_quota".into()];
        g.signature = n
            .owner
            .sign(
                &ring::rand::SystemRandom::new(),
                &agora_protocol::team_grant::message_of(&g),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        let moves = crate::mesh_server::team_writer::grant_of(&g).unwrap();
        let leader = AgentId::new("a");
        let field = |to: &str| {
            let to = AgentId::new(to);
            let e = super::super::transfer::leader_task_transfer_with(
                &n.ctx,
                &crate::mesh_server::LeaderTransfer {
                    project: &new,
                    task_id: &task,
                    to: &to,
                    leader: &leader,
                    grant: &moves,
                    claim_revision: None,
                    transfer_id: None,
                    now_ms: now,
                },
                |_: &AgentId| Some([0xee; 16]),
                |_: &std::path::Path, _: &agora_core::task_transfer::TaskCheckpoint| {
                    Ok(crate::git::CheckpointReach::Reachable)
                },
            )
            .unwrap_err();
            match e.params.get("field") {
                Some(agora_protocol::ParamValue::Str(f)) => f.clone(),
                _ => format!("{e:?}"),
            }
        };
        assert_eq!(
            field("b"),
            "target",
            "b, recorded under the old id, is the project's"
        );
        assert_eq!(field("e"), "to", "another root");
        assert_eq!(field("f"), "to", "another repository");
    }

    /// ADR-0156 slice 3 (t-3205 S7): the control layer's checks on a leader's `task_transfer` before anything moves: the owner's device
    /// must still vouch for the grant (`team.grant_refused`, `signature`), the grant must carry `move_on_quota` (`team.not_leader`), the
    /// target must be an agent of this project in this node's ledger, not ended, run by the supervisor now (field `to`), with a checkout
    /// (field `target`); a refused one moves nothing. A repeat with the first call's transfer id and claim revision replays its answer,
    /// whoever made the move; while a hand-over freezes the board it is `team.joining`.
    #[test]
    fn a_leaders_transfer_needs_move_on_quota_and_a_target_this_node_runs() {
        const RUN_D: [u8; 16] = [0xd1; 16];
        let n = node_with("leader-xfer", &[P.to_string()].into_iter().collect());
        // d (first run 4) started in p too; a leads.
        n.ledger.observe(
            &agora_protocol::v1::event::Body::AgentStarted(v1::AgentStarted {
                agent_id: "d".into(),
                project_id: P.into(),
                worktree_id: "/wt/d".into(),
                kind: "fake".into(),
                run_id: vec![4; 16],
                ..Default::default()
            }),
            1,
        );
        n.mesh.mesh().lock().unwrap().register(AgentInfo {
            id: AgentId::new("d"),
            kind: "fake".into(),
            node: "n".into(),
            project: P.into(),
            label: "d".into(),
            worktree: String::new(),
            state: "idle".into(),
        });
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        let (task, revision) = n.mesh.checkpointed_card_for_test("b");
        let now = crate::grants::now_ms();
        let grant = |key: &ring::signature::EcdsaKeyPair, actions: &[&str]| {
            let Cmd::TeamGrantSet(v1::TeamGrantSet {
                change: Some(v1::team_grant_set::Change::Grant(mut g)),
                ..
            }) = grant_with(key, "dev-1", P, 1, who("a", 1), &RUN_A, NONCE, now)
            else {
                unreachable!()
            };
            g.actions = actions.iter().map(|a| a.to_string()).collect();
            let rng = ring::rand::SystemRandom::new();
            g.signature = key
                .sign(&rng, &agora_protocol::team_grant::message_of(&g))
                .unwrap()
                .as_ref()
                .to_vec();
            crate::mesh_server::team_writer::grant_of(&g).unwrap()
        };
        let moves = grant(&n.owner, &["give", "move_on_quota"]);
        let leader = AgentId::new("a");
        let transfer = |g: &agora_core::team::LeaderGrant,
                        to: &str,
                        live: &dyn Fn(&AgentId) -> Option<[u8; 16]>,
                        repeat: Option<([u8; 16], u64)>| {
            let to = AgentId::new(to);
            super::super::transfer::leader_task_transfer_with(
                &n.ctx,
                &crate::mesh_server::LeaderTransfer {
                    project: P,
                    task_id: &task,
                    to: &to,
                    leader: &leader,
                    grant: g,
                    claim_revision: repeat.map(|(_, r)| r),
                    transfer_id: repeat.map(|(id, _)| id),
                    now_ms: now,
                },
                live,
                |_: &std::path::Path, _: &agora_core::task_transfer::TaskCheckpoint| {
                    Ok(crate::git::CheckpointReach::Reachable)
                },
            )
        };
        let runs = |agent: &AgentId| match agent.as_str() {
            "b" => Some(RUN_B),
            "c" => Some([0xc1; 16]),
            "d" => Some(RUN_D),
            _ => None,
        };
        let code = |r: Result<serde_json::Value, Error>| {
            let e = r.unwrap_err();
            let param = |k: &str| match e.params.get(k) {
                Some(agora_protocol::ParamValue::Str(v)) => v.clone(),
                _ => String::new(),
            };
            (e.code.as_str().to_owned(), param("field"), param("reason"))
        };
        let field = |f: &str| {
            (
                "protocol.invalid_message".to_owned(),
                f.to_owned(),
                String::new(),
            )
        };

        let forged = grant(&device_key(None), &["give", "move_on_quota"]);
        assert_eq!(
            code(transfer(&forged, "d", &runs, None)),
            (
                "team.grant_refused".into(),
                String::new(),
                "signature".into()
            )
        );
        assert_eq!(
            code(transfer(&grant(&n.owner, &["give"]), "d", &runs, None)).0,
            "team.not_leader",
            "a grant without move_on_quota moves nothing"
        );
        assert_eq!(
            code(transfer(&moves, "c", &runs, None)),
            field("to"),
            "another project's agent"
        );
        assert_eq!(
            code(transfer(&moves, "z", &runs, None)),
            field("to"),
            "no agent of this node"
        );
        assert_eq!(
            code(transfer(&moves, "d", &|_| None, None)),
            field("to"),
            "not run by the supervisor now"
        );
        // Everything the node vouches for is right, but the supervisor shows no checkout of d's: there is nowhere to look.
        assert_eq!(code(transfer(&moves, "d", &runs, None)), field("target"));
        assert_eq!(
            n.mesh.transfer_preview_for_test(P, &task),
            (Some(AgentId::new("b")), revision),
            "nothing moved"
        );

        // A repeat of a move this board made (here the owner's, with the same request) answers from its receipt.
        let id = [4; 16];
        let moved = n.mesh.transfer_for_test(&task, revision, id, "d", 4, RUN_D);
        let again = transfer(&moves, "d", &runs, Some((id, revision))).unwrap();
        assert_eq!(again["replayed"], true);
        assert_eq!(again["transfer_id"], "04".repeat(16));
        assert_eq!(again["from_claim_revision"], revision.to_string());
        assert_eq!(again["claim_revision"], moved.to_string());
        assert_eq!(
            code(transfer(&moves, "b", &runs, Some((id, revision)))).0,
            "task.transfer_reused",
            "the same id for another target"
        );

        // While a hand-over to the hub freezes the board: `team.joining`, nothing moved.
        n.mesh.set_remote_allowed(true);
        n.mesh
            .hub_welcomed(&[agora_protocol::handshake::TEAM_V1.to_string()]);
        n.mesh
            .prepare_local_promotion(
                &v1::BoardJoinV2 {
                    project_id: P.into(),
                    transfer_id: vec![1; 16],
                },
                [9; 32],
                |_: &mut String, _: usize| {},
            )
            .unwrap();
        assert_eq!(code(transfer(&moves, "b", &runs, None)).0, "team.joining");
    }
}
