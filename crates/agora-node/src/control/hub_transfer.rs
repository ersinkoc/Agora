//! ADR-0156 slice 3 (t-3205 S11a): the leader's hand-on of a shared-board task, as the hub carries it to the target's machine
//! (`TaskCheckpointProbe.leader_transfer`, then `TaskDispatch.leader_transfer`). The node checks it as it checks a carried give
//! ([`super::hub_give::check_carried_grant`]), with `move_on_quota` in place of `give`, and trusts the carrier for nothing past the
//! owner's grant: at the probe before it looks in the checkout or fetches anything, and again at the dispatch before it claims.
//!
//! This machine's policy `team.leader_give` is checked before, at each probe and each dispatch
//! ([`crate::mesh_server::LeaderGives::probe_transfer`] and [`crate::mesh_server::LeaderGives::receive_transfer`]). The claim then goes
//! as the owner's hand-on does (S8b: under the hub's transfer reference, the checkpoint in the prompt), stamped as the leader's, held
//! until it reaches its agent and dropped with its task given back if the grant ends or expires first.

use super::hub_give::{check_carried_grant, dropped_if_grant_gone, Carried};
use super::*;
use agora_core::team::GrantAction;

fn invalid() -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "leader_transfer")
}

/// The hand-on's own shape, before any grant is looked at: a grant, a 16-byte run, a task, a claim it replaces and a 16-byte transfer id
/// that is not all zero.
fn shape(t: &v1::TeamLeaderTransfer) -> Result<&v1::TeamGrant, Error> {
    let wire = t.grant.as_ref().ok_or_else(invalid)?;
    if t.from_run_id.len() != 16
        || t.task_id.is_empty()
        || t.replace_claim_revision == 0
        || t.transfer_id.len() != 16
        || t.transfer_id.iter().all(|b| *b == 0)
    {
        return Err(invalid());
    }
    Ok(wire)
}

fn checked(
    ctx: &ControlContext,
    project: &str,
    t: &v1::TeamLeaderTransfer,
    agent_id: &str,
    now_ms: u64,
) -> Result<Carried, Error> {
    let wire = shape(t)?;
    check_carried_grant(
        ctx,
        project,
        t.team_version,
        &t.from_run_id,
        wire,
        GrantAction::MoveOnQuota,
        &AgentId::new(agent_id),
        agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1,
        now_ms,
    )
}

/// The hub's probe `p` for a leader's hand-on (`p.leader_transfer` set), checked here before the look; `now_ms` by this node's clock. A
/// refusal is answered as a refusal, never as a check, so nothing about the checkout is told for a hand-on this node does not take.
pub(crate) fn hub_leader_transfer_probe(
    ctx: &ControlContext,
    p: &v1::TaskCheckpointProbe,
    now_ms: u64,
) -> Result<v1::CommandOk, Error> {
    let project = agora_core::fold_project_id(&p.project_id).into_owned();
    let t = p.leader_transfer.as_deref().ok_or_else(invalid)?;
    checked(ctx, &project, t, &p.agent_id, now_ms)?;
    super::transfer::task_checkpoint_probe(
        ctx,
        &v1::TaskCheckpointProbe {
            leader_transfer: None,
            ..p.clone()
        },
    )
}

/// The hub's replacing dispatch `d` of a leader's hand-on (`d.leader_transfer` set), checked here; `now_ms` by this node's clock.
/// `within_rates` is asked last, as for a carried give (the hand-on moves work as a give does), so only one that holds counts.
pub(crate) fn hub_leader_transfer_dispatch(
    ctx: &ControlContext,
    d: &v1::TaskDispatch,
    now_ms: u64,
    within_rates: &mut dyn FnMut(&str, &str) -> bool,
) -> Result<v1::CommandOk, Error> {
    let project = agora_core::fold_project_id(&d.project_id).into_owned();
    let t = d.leader_transfer.as_deref().ok_or_else(invalid)?;
    // The supplement's refusals: never beside a give, the replaced claim only inside the hand-on, always under the hub's transfer
    // reference, for its own task, and on the shared board (a node's own board takes a leader's `task_transfer` from its mesh).
    if d.leader_give.is_some()
        || d.replace_claim_revision != 0
        || d.dispatch_ref.is_empty()
        || t.task_id != d.task_id
        || !d.local_board_node_id.is_empty()
    {
        return Err(invalid());
    }
    let Carried {
        grant,
        leader_here,
        named,
    } = checked(ctx, &project, t, &d.agent_id, now_ms)?;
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
            replace_claim_revision: t.replace_claim_revision,
            leader_transfer: None,
            flow_give: None,
            ..d.clone()
        },
        Some(crate::task_dispatch::LeaderTag {
            with_skips: grant.include_skip_permissions,
            flow_ends: 0,
            project: project.clone(),
            grant_version: grant.version,
            expires_at_ms: grant.expires_at_ms,
            flow: None,
            run: None,
        }),
    )?;
    if dropped_if_grant_gone(ctx, &project, grant.version) {
        return Err(Error::new(ErrorCode::TeamNotLeader).with("project_id", project.as_str()));
    }
    Ok(ok)
}
