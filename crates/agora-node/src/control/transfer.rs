//! ADR-0156 slice 3 (t-3205 S5): the owner's `TaskTransfer` of a card on this node's own board: the task is handed on to another agent
//! of the project at its holder's checkpoint.
//!
//! The node vouches only for its own facts, as for a team command: the target names this node, the ledger shows it with that first run
//! in that project, and the supervisor runs it under the named run now. Its checkout must hold the checkpoint's commits and branch
//! ([`crate::git::checkpoint_reach`]; with the machine's `task.checkpoint_fetch` on, after one bounded fetch, [`crate::git::checkpoint_look`]).
//! The board's writer ([`crate::mesh_server::MeshServer::transfer_bound`]) then moves the claim in
//! one commit, and the target's prompt is delivered as a dispatch is.

use super::actions::{capability_missing, invalid, task_dispatch_claiming};
use super::*;
use crate::git::CheckpointReach;
use crate::mesh_server::team_writer::{identity_of, run_of};
use crate::mesh_server::{BoundTransfer, DispatchClaim};
use agora_core::task_transfer::TaskCheckpoint;
use std::path::Path;
use v1::command_ok::Result as Ok_;

/// What a look in a checkout found, or why it could not look ([`crate::git::GitError::TimedOut`]: its Git ran out of time).
type Look = Result<CheckpointReach, crate::git::GitError>;

pub(super) fn task_transfer(
    ctx: &ControlContext,
    t: &v1::TaskTransfer,
) -> Result<v1::CommandOk, Error> {
    task_transfer_with(
        ctx,
        t,
        |agent| ctx.sup().live_run_id(agent),
        look(ctx, &t.project_id, &t.task_id),
    )
}

/// The look in the target's checkout for task `task` of `project`: read only, and, when something is missing and the machine's policy
/// `task.checkpoint_fetch` is on, after one bounded fetch from the checkout's own remote ([`crate::git::checkpoint_look`], t-3205 S4b).
/// It runs outside the board lock ([`crate::mesh_server::MeshServer::transfer_bound`]).
fn look<'a>(
    ctx: &'a ControlContext,
    project: &'a str,
    task: &'a str,
) -> impl Fn(&Path, &TaskCheckpoint) -> Look + 'a {
    move |checkout, c| {
        its_folder(ctx, checkout, project)?;
        crate::git::checkpoint_look(
            checkout,
            project,
            task,
            &c.commits,
            &c.branch,
            ctx.checkpoint_fetch.as_deref(),
            crate::grants::now_ms(),
        )
    }
}

/// [`task_transfer`] with `live` (the run the supervisor runs for an agent now) and `reach` (the look in a checkout) named by a test.
fn task_transfer_with(
    ctx: &ControlContext,
    t: &v1::TaskTransfer,
    live: impl Fn(&AgentId) -> Option<[u8; 16]>,
    reach: impl Fn(&Path, &TaskCheckpoint) -> Look,
) -> Result<v1::CommandOk, Error> {
    // The hub's shared board takes transfers in a later step, and a node with no board of its own does not offer them (as its uplink's
    // capabilities say); another node's board is that node's.
    let mesh = own_board(ctx, &t.local_board_node_id, &t.project_id)?;
    if !ctx.has_project(&t.project_id) {
        return Err(invalid("project_id"));
    }
    let id: [u8; 16] = t
        .transfer_id
        .as_slice()
        .try_into()
        .map_err(|_| invalid("transfer_id"))?;
    let wire = t.target.as_ref().ok_or_else(|| invalid("target"))?;
    if wire.node_id != ctx.node_id || wire.agent_id.is_empty() {
        return Err(invalid("target"));
    }
    let identity = identity_of(wire).ok_or_else(|| invalid("target"))?;
    let run = run_of(&t.target_run_id).ok_or_else(|| invalid("target_run_id"))?;
    let now = crate::grants::now_ms();
    let bound = BoundTransfer {
        project: &t.project_id,
        task: &t.task_id,
        id,
        claim_revision: t.claim_revision,
        target: &identity.agent,
        target_identity: identity.clone(),
        target_run: run,
        by: "owner".into(),
        for_owner: String::new(),
        now_ms: now,
        same_checkout: false,
    };
    // The target as this node's ledger shows it, in this project, under the first run named, and run by the supervisor under the
    // named run now: a command's body never proves a run. Checked after a replay is answered.
    let vouch = || -> Result<(), Error> {
        let entry = ctx
            .ledger
            .as_ref()
            .and_then(|ledger| ledger.get(identity.agent.as_str()))
            .ok_or_else(|| invalid("target"))?;
        if !agora_core::same_project(&entry.project_id, &t.project_id)
            || entry.first_run != Some(*identity.first_run.as_bytes())
        {
            return Err(invalid("target"));
        }
        if entry.ended || live(&identity.agent) != Some(*run.as_bytes()) {
            return Err(invalid("target_run_id"));
        }
        Ok(())
    };
    match move_task(ctx, mesh, bound, vouch, &reach, None, String::new())? {
        Moved::Replayed(claim_revision) => Ok(result(claim_revision, true, None, ctx, now)),
        Moved::Done {
            claim_revision,
            checkpoint,
        } => Ok(result(claim_revision, false, Some(&checkpoint), ctx, now)),
    }
}

/// ADR-0156 slice 3 (t-3205 S7): a leader's `task_transfer` on this node's own board, after the mesh found the calling run is the grant's
/// bound run with `move_on_quota` in force. The stored grant is checked again (the owner's device still vouches for it, without renewing
/// its trust); an agent that acts without asking is a target only when the grant says so; the board must be this node's own and
/// writable. The node vouches for the target itself: the agent named, in this project as its ledger shows it, run by the supervisor
/// now. Then the transfer is the owner's (S5's checks, one commit, the prompt delivered as a dispatch's), recorded as the leader's, and
/// its prompt is the grant's: if the grant ends before it is typed, it is dropped and the task given back, open.
pub(crate) fn leader_task_transfer(
    ctx: &ControlContext,
    t: &crate::mesh_server::LeaderTransfer<'_>,
) -> Result<serde_json::Value, Error> {
    leader_task_transfer_with(
        ctx,
        t,
        |agent| ctx.sup().live_run_id(agent),
        look(ctx, t.project, t.task_id),
    )
}

/// [`leader_task_transfer`] with `live` and `reach` named by a test.
pub(super) fn leader_task_transfer_with(
    ctx: &ControlContext,
    t: &crate::mesh_server::LeaderTransfer<'_>,
    live: impl Fn(&AgentId) -> Option<[u8; 16]>,
    reach: impl Fn(&Path, &TaskCheckpoint) -> Look,
) -> Result<serde_json::Value, Error> {
    let refused = |reason: &str| {
        Error::new(ErrorCode::TeamGrantRefused)
            .with("project_id", t.project)
            .with("reason", reason)
    };
    let wire = <v1::TeamGrant as prost::Message>::decode(t.grant.statement.as_slice())
        .map_err(|_| refused("signature"))?;
    ctx.local_review_grants
        .as_ref()
        .ok_or_else(|| refused("signature"))?
        .team_grant_vouched(&wire, t.now_ms)
        .map_err(|_| refused("signature"))?;
    // The mesh asked for the grant with this action; a grant without it moves nothing, whoever calls.
    if !t
        .grant
        .actions
        .contains(&agora_core::team::GrantAction::MoveOnQuota)
    {
        return Err(Error::new(ErrorCode::TeamNotLeader).with("project_id", t.project));
    }
    if !t.grant.include_skip_permissions && ctx.sup().skips_permissions_now(t.to) {
        return Err(refused("skip_permissions"));
    }
    let mesh = own_board(ctx, &ctx.node_id, t.project)?;
    if !mesh.team_board_writable(t.project) {
        return Err(Error::new(ErrorCode::TeamJoining).with("project_id", t.project));
    }
    // The target as this node knows it: an agent of this project in its ledger, under its first run, run by the supervisor now.
    let entry = ctx
        .ledger
        .as_ref()
        .and_then(|ledger| ledger.get(t.to.as_str()))
        // ADR-0189: an agent recorded under a former id of the project (a repository that moved) is the project's.
        .filter(|e| agora_core::same_project(&e.project_id, t.project) && !e.ended)
        .ok_or_else(|| invalid("to"))?;
    let first_run = entry.first_run.ok_or_else(|| invalid("to"))?;
    let run = live(t.to).ok_or_else(|| invalid("to"))?;
    let identity = agora_core::team::AgentIdentity {
        node: agora_core::NodeId::new(ctx.node_id.as_str()),
        agent: t.to.clone(),
        first_run: agora_core::RunId::new(first_run),
    };
    let id = match t.transfer_id {
        Some(id) => id,
        None => fresh_transfer_id()?,
    };
    // A first call moves from the card's claim now; a repeat names the one its first answer gave.
    let claim_revision = match t.claim_revision {
        Some(r) => r,
        None => mesh.claim_revision_of(t.project, t.task_id)?.unwrap_or(0),
    };
    let from = claim_revision;
    let now = crate::grants::now_ms();
    let bound = BoundTransfer {
        project: t.project,
        task: t.task_id,
        id,
        claim_revision,
        target: t.to,
        target_identity: identity,
        target_run: agora_core::RunId::new(run),
        by: format!("leader:{}", t.leader.as_str()),
        // A node knows the owner's signing device, not their user id: on a node's own board the record names the leader alone.
        for_owner: String::new(),
        now_ms: now,
        same_checkout: false,
    };
    let tag = crate::task_dispatch::LeaderTag {
        with_skips: t.grant.include_skip_permissions,
        flow_ends: 0,
        project: t.project.to_string(),
        grant_version: t.grant.version,
        expires_at_ms: t.grant.expires_at_ms,
        flow: None,
        run: None,
    };
    let moved = move_task(
        ctx,
        mesh,
        bound,
        || Ok(()),
        &reach,
        Some(tag),
        format!("leader:{}", t.leader.as_str()),
    )?;
    // The grant may have ended while the task moved (t-2128's lesson): a prompt held or queued under it is dropped now and the task given
    // back. One already typed into the agent stays.
    if super::team::drop_if_grant_gone(ctx, t.project, t.grant.version, crate::grants::now_ms()) > 0
    {
        return Err(Error::new(ErrorCode::TeamNotLeader).with("project_id", t.project));
    }
    let (claim_revision, replayed) = match moved {
        Moved::Replayed(r) => (r, true),
        Moved::Done { claim_revision, .. } => (claim_revision, false),
    };
    Ok(serde_json::json!({
        "task_id": t.task_id,
        "to": t.to.as_str(),
        "transfer_id": hex(&id),
        "from_claim_revision": from.to_string(),
        "claim_revision": claim_revision.to_string(),
        "replayed": replayed,
    }))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn fresh_transfer_id() -> Result<[u8; 16], Error> {
    let mut id = [0u8; 16];
    while id == [0; 16] {
        getrandom::getrandom(&mut id).map_err(|_| Error::new(ErrorCode::Internal))?;
    }
    Ok(id)
}

/// This node's own board for a transfer or Take back naming `board` (a node id): `protocol.capability_missing` for the shared board or
/// with no board of its own (it offers none then), `board.unavailable` for another node's.
fn own_board<'a>(
    ctx: &'a ControlContext,
    board: &str,
    project: &str,
) -> Result<&'a crate::mesh_server::MeshServer, Error> {
    let mesh = match &ctx.mesh {
        Some(mesh) if mesh.has_local_boards() && !board.is_empty() => mesh,
        _ => {
            return Err(capability_missing(
                agora_protocol::handshake::TASK_TRANSFER_V1,
            ))
        }
    };
    if board != ctx.node_id {
        return Err(Error::new(ErrorCode::BoardUnavailable).with("project_id", project));
    }
    Ok(mesh)
}

/// What a transfer did: a retry answered from its receipt, or the move made now with the checkpoint it went at.
enum Moved {
    Replayed(u64),
    Done {
        claim_revision: u64,
        checkpoint: TaskCheckpoint,
    },
}

/// `task.checkpoint_unchecked` for task `task_id`: a look in a checkout (or its fetch) that could not be made, `timeout` only when its
/// Git ran out of time.
fn unchecked(task_id: &str, e: &crate::git::GitError) -> Error {
    let reason = if *e == crate::git::GitError::TimedOut {
        "timeout"
    } else {
        "failed"
    };
    Error::new(ErrorCode::TaskCheckpointUnchecked)
        .with("task_id", task_id)
        .with("reason", reason)
}

/// What the target's look at the checkpoint means for the move: `None` (it holds the checkpoint), the private ref its fetch wrote, or why
/// the task is not handed on.
fn reached(task_id: &str, look: Look) -> Result<Option<String>, Error> {
    match look {
        Ok(CheckpointReach::Reachable) => Ok(None),
        // t-3933: the target's prompt names the private ref the look's fetch wrote.
        Ok(CheckpointReach::Fetched(private)) => Ok(Some(private)),
        Ok(CheckpointReach::Missing(missing)) => {
            Err(Error::new(ErrorCode::TaskCheckpointUnreachable)
                .with("task_id", task_id)
                .with("missing", missing.as_str()))
        }
        // t-5325: the fetch was refused for a lock left on the node's private ref: the person removes that file.
        Ok(CheckpointReach::Locked(at)) => Err(Error::new(ErrorCode::TaskCheckpointRefLocked)
            .with("task_id", task_id)
            .with("path", at.display().to_string().as_str())),
        // The look itself failed or ran out of time (or the fetch did): nothing is known to be there or missing.
        Err(e) => Err(unchecked(task_id, &e)),
    }
}

/// The move itself, shared by the owner's and the leader's transfer. A transfer id this board answered with this same request replays
/// its first result, even after the target's run ended (the receipt matched the whole request, vouched for when it ran); then `vouch`
/// checks the target's own facts. The target's checkout must hold the checkpoint ([`crate::mesh_server::MeshServer::transfer_bound`]);
/// the claim moves in one commit and the target's prompt is delivered as a dispatch's (`leader` its grant, `by_user` who gave it); the
/// old holder's untyped prompts for the task are dropped and it gets its notice.
fn move_task(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    mut bound: BoundTransfer<'_>,
    vouch: impl FnOnce() -> Result<(), Error>,
    reach: &impl Fn(&Path, &TaskCheckpoint) -> Look,
    leader: Option<crate::task_dispatch::LeaderTag>,
    by_user: String,
) -> Result<Moved, Error> {
    let (holder, replayed) = mesh.transfer_preview(&bound)?;
    if let Some(claim_revision) = replayed {
        return Ok(Moved::Replayed(claim_revision));
    }
    vouch()?;
    // Where the target works, and whether it is where the holder works (its prompt then says the holder's uncommitted files are there).
    let checkouts = {
        let views = ctx.sup().list();
        let at = |agent: &AgentId| {
            views
                .iter()
                .find(|v| v.id == *agent && agora_core::same_project(&v.project, bound.project))
                .map(|v| v.worktree.clone())
        };
        (at(bound.target), holder.as_ref().and_then(at))
    };
    let (Some(checkout), holder_checkout) = checkouts else {
        return Err(invalid("target"));
    };
    bound.same_checkout = holder_checkout.as_ref() == Some(&checkout);
    let task_id = bound.task.to_owned();
    let mut done = None;
    let mut claim = |_: &str, _: &AgentId| -> Result<DispatchClaim, Error> {
        let moved = mesh.transfer_bound(&bound, |checkpoint| {
            reached(&task_id, reach(&checkout, checkpoint))
        })?;
        // A transfer with this id went through meanwhile: nothing more moves, and the caller asks again (then it replays).
        if moved.replayed {
            return Err(invalid("claim_revision"));
        }
        let claim = DispatchClaim {
            prompt: moved.prompt.clone(),
            shared: false,
            anchor: moved.anchor.clone(),
            asked: None,
        };
        done = Some(moved);
        Ok(claim)
    };
    let dispatch = v1::TaskDispatch {
        project_id: bound.project.to_owned(),
        task_id: bound.task.to_owned(),
        agent_id: bound.target.as_str().to_owned(),
        local_board_node_id: ctx.node_id.clone(),
        by_user,
        ..Default::default()
    };
    let delivered = task_dispatch_claiming(ctx, &dispatch, leader, Some(&mut claim));
    let Some(moved) = done else {
        // Refused before anything moved.
        return Err(delivered.err().unwrap_or_else(|| invalid("claim_revision")));
    };
    if let Some(holder) = &moved.holder {
        withdraw_task_prompts(ctx, mesh, holder, bound.task, false);
        mesh.notify_task_moved(holder, bound.task, bound.now_ms);
    }
    // The card moved whether or not the prompt reached the target: a prompt that could not be sent gave the task back (it is open), as
    // any dispatch's does, and that error is the answer.
    delivered?;
    Ok(Moved::Done {
        claim_revision: moved.claim_revision,
        checkpoint: moved
            .checkpoint
            .ok_or_else(|| Error::new(ErrorCode::Internal))?,
    })
}

/// ADR-0156 slice 3 (t-3205 S6): the owner's `TaskTakeBack` of a card on this node's own board, at its claim revision: the holder's
/// claim ends and the card is open again ([`crate::mesh_server::MeshServer::take_back_bound`]); the holder gets a fixed notice. Gated
/// as a transfer is: a node with no board of its own offers no `task.transfer.v1`, and another node's board is that node's. A retry
/// after it went through is refused, as on the hub's board: the card is open (`task_state`) or claimed again at another revision
/// (`claim_revision`).
pub(super) fn task_take_back(
    ctx: &ControlContext,
    t: &v1::TaskTakeBack,
) -> Result<v1::CommandOk, Error> {
    let mesh = own_board(ctx, &t.local_board_node_id, &t.project_id)?;
    if !ctx.has_project(&t.project_id) {
        return Err(invalid("project_id"));
    }
    let holder = mesh.take_back_bound(&t.project_id, &t.task_id, t.claim_revision)?;
    withdraw_task_prompts(ctx, mesh, &holder, &t.task_id, false);
    mesh.notify_task_taken_back(&holder, &t.task_id, crate::grants::now_ms());
    Ok(super::actions::ok_empty())
}

/// ADR-0163 (t-6186): the owner's `BoardEdit` of a card on this node's own board ([`crate::mesh_server::MeshServer::edit_own_board`]).
/// A node with no board of its own offers no `board.stage.v1`; a project this node does not hold, or whose board it does not write, is
/// refused. The node's grant policy gates it as that project's (under `signed_commands`). A person's Mark done or Send to review is
/// taken only signed by one of the owner's devices (ADR-0163 Amendment B, [`crate::grants::Grants::board_finish`]). ADR-0208: a new card
/// asked for under `key` (empty: none) is made once.
pub(super) fn board_edit(
    ctx: &ControlContext,
    e: &v1::BoardEdit,
    key: &str,
) -> Result<v1::CommandOk, Error> {
    let mesh = match &ctx.mesh {
        Some(mesh) if mesh.has_local_boards() => mesh,
        _ => {
            return Err(capability_missing(
                if matches!(e.edit, Some(v1::board_edit::Edit::Finish(_))) {
                    agora_protocol::handshake::BOARD_FINISH_V1
                } else {
                    agora_protocol::handshake::BOARD_STAGE_V1
                },
            ))
        }
    };
    if e.project_id.is_empty() || !ctx.has_project(&e.project_id) {
        return Err(invalid("project_id"));
    }
    let edit = e.edit.clone().ok_or_else(|| invalid("edit"))?;
    let now_ms = crate::grants::now_ms();
    // ADR-0163 Amendment B: a person's Mark done or Send to review here is signed by one of the owner's devices, whoever sent it (the
    // hub alone cannot finish a card). An agent's own report (`task_complete`) reaches the board through the mesh, not this path.
    if let v1::board_edit::Edit::Finish(finish) = &edit {
        let grants = ctx
            .local_review_grants
            .as_ref()
            .ok_or_else(|| capability_missing(agora_protocol::handshake::BOARD_FINISH_SIGNED_V1))?;
        grants.board_finish(&e.project_id, finish, now_ms)?;
    }
    let (task_id, released_holder) = match edit {
        v1::board_edit::Edit::Create(create) if !key.is_empty() => (
            mesh.create_on_own_board_once(&e.project_id, create, key, now_ms)?,
            None,
        ),
        edit => mesh.edit_own_board_with_release(&e.project_id, edit, now_ms)?,
    };
    if let Some(holder) = released_holder {
        withdraw_task_prompts(ctx, mesh, &holder, &task_id, false);
        mesh.notify_task_taken_back(&holder, &task_id, now_ms);
    }
    Ok(v1::CommandOk {
        result: Some(Ok_::BoardEdit(v1::BoardEditResult { task_id })),
    })
}

/// ADR-0163 (t-6381, #1279): a window's read of a card on this node's own board ([`crate::mesh_server::MeshServer::read_own_board`]),
/// forwarded by the hub for the owner or a window whose grant holds the project here. The detail is the agent's text: shown as plain
/// text, with this node's secrets taken out, as its other answers are. A node with no board of its own offers no
/// `task.read.local.v1`; a project this node does not hold is refused. The node's grant policy gates it as that project's.
pub(super) fn task_read(ctx: &ControlContext, r: &v1::TaskRead) -> Result<v1::CommandOk, Error> {
    let mesh = match &ctx.mesh {
        Some(mesh) if mesh.has_local_boards() => mesh,
        _ => {
            return Err(capability_missing(
                agora_protocol::handshake::TASK_READ_LOCAL_V1,
            ))
        }
    };
    if r.project_id.is_empty() || !ctx.has_project(&r.project_id) {
        return Err(invalid("project_id"));
    }
    let mut read = mesh.read_own_board(&r.project_id, &r.task_id)?;
    read.detail = ctx.chat.redact_text(&read.detail);
    Ok(v1::CommandOk {
        result: Some(Ok_::TaskRead(read)),
    })
}

/// agora-ac F1 (t-3205 S6): a dispatch prompt for `task` that has not reached `holder` yet (held while it is busy, or queued behind a
/// structured agent's turn) is dropped, so nothing tells an agent to start a task it no longer holds after its notice said to stop.
/// The board already moved on, so nothing is given back. A queued prompt the queue is sending meanwhile reached the agent and stays
/// with the queue's own report. Returns how many were dropped.
fn withdraw_task_prompts(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    holder: &AgentId,
    task: &str,
    shared: bool,
) -> usize {
    let (held, queued) = mesh.dispatches().take_task_prompts(holder, task, shared);
    // The claim is another agent's by now: nothing is left to give back at the node's next start.
    for given in held.iter().chain(queued.iter().map(|(_, given)| given)) {
        mesh.dispatches().kept.settled(given);
    }
    // ADR-0147 Amendment C: the holder no longer runs it.
    mesh.dispatches().task_over(holder, task);
    let mut dropped = held.len();
    let now = crate::grants::now_ms();
    for (tag, given) in queued {
        // Out of the agent's queue first; only then forgotten here.
        if ctx.sup().adapter_unqueue(&given.agent, tag) {
            ctx.chat.drop_queued_on_purpose(&given.agent, &[tag], now);
            dropped += mesh.dispatches().dropped(&given.agent, &[tag]).len();
        }
    }
    if dropped > 0 {
        crate::log_line!(
            "task {task}: {dropped} prompt(s) for {} dropped: it no longer holds the task",
            holder.as_str()
        );
    }
    dropped
}

/// ADR-0156 slice 3 (t-3205 S8b step 2c-2): the hub's shared board handed `task` on from `holder`, an agent of this node, and said so
/// with its fixed notice ([`crate::mesh_server::TaskPrompts`]): the shared-board prompts for it that have not reached `holder` are
/// dropped, as a node's own board drops them at its move. Nothing is given back: the hub's board already moved the task.
fn withdraw_shared_task_prompts(ctx: &ControlContext, holder: &AgentId, task: &str) -> usize {
    match ctx.mesh.as_ref() {
        Some(mesh) => withdraw_task_prompts(ctx, mesh, holder, task, true),
        None => 0,
    }
}

/// The mesh's hook for [`withdraw_shared_task_prompts`] (it hears the hub's notice; this context holds the agents' queues).
pub(crate) struct ControlPrompts {
    pub(crate) ctx: std::sync::Weak<ControlContext>,
}

impl crate::mesh_server::TaskPrompts for ControlPrompts {
    fn moved(&self, holder: &AgentId, task: &str) {
        if let Some(ctx) = self.ctx.upgrade() {
            withdraw_shared_task_prompts(&ctx, holder, task);
        }
    }
}

/// ADR-0156 slice 3 (t-3205 S8b): the hub's `TaskCheckpointProbe` before it hands a shared-board task on to `agent_id` here: whether
/// the checkout that agent works in holds the checkpoint's commits and branch. Read only ([`crate::git::checkpoint_reach`]: no fetch,
/// one 3 s deadline). The node vouches only for its own facts: the agent is this node's, in that project as its ledger shows it, not
/// ended, run by the supervisor now, with a checkout. A look that fails (a git error, its deadline) is `NOT_REACHABLE` with nothing
/// named missing, as on this node's own board: nothing is known to be there. Clients never send one (the hub refuses theirs).
pub(super) fn task_checkpoint_probe(
    ctx: &ControlContext,
    p: &v1::TaskCheckpointProbe,
) -> Result<v1::CommandOk, Error> {
    task_checkpoint_probe_with(
        ctx,
        p,
        |agent| ctx.sup().live_run_id(agent).is_some(),
        |agent| {
            ctx.sup()
                .list()
                .into_iter()
                .find(|v| v.id == *agent && agora_core::same_project(&v.project, &p.project_id))
                .map(|v| v.worktree)
        },
        |checkout, commits, branch| {
            its_folder(ctx, checkout, &p.project_id)?;
            crate::git::checkpoint_reach(checkout, commits, branch)
        },
    )
}

/// t-13863: nothing is looked for, nor fetched into, a folder that is no longer the project's.
fn its_folder(
    ctx: &ControlContext,
    checkout: &Path,
    project: &str,
) -> Result<(), crate::git::GitError> {
    let places = ctx.sup().places();
    match places.look(checkout, project) {
        Place::Another | Place::NoAnswer => {
            Err(crate::git::GitError::NotARepository(checkout.to_path_buf()))
        }
        Place::Its | Place::Gone => Ok(()),
    }
}

/// [`task_checkpoint_probe`] with `running` (whether the supervisor runs an agent now), `checkout` (where it works in the project) and
/// `reach` (the look in a checkout) named by a test.
fn task_checkpoint_probe_with(
    ctx: &ControlContext,
    p: &v1::TaskCheckpointProbe,
    running: impl Fn(&AgentId) -> bool,
    checkout: impl Fn(&AgentId) -> Option<PathBuf>,
    reach: impl Fn(&Path, &[String], &str) -> Look,
) -> Result<v1::CommandOk, Error> {
    if !ctx.has_project(&p.project_id) {
        return Err(invalid("project_id"));
    }
    let checkpoint = p.checkpoint.as_ref().ok_or_else(|| invalid("checkpoint"))?;
    if checkpoint.commits.len() > agora_core::task_transfer::MAX_COMMITS
        || (checkpoint.commits.is_empty() && checkpoint.branch.is_empty())
    {
        return Err(invalid("checkpoint"));
    }
    if p.agent_id.is_empty() || p.agent_id.contains('/') {
        return Err(invalid("agent_id"));
    }
    let agent = AgentId::new(p.agent_id.as_str());
    let entry = ctx
        .ledger
        .as_ref()
        .and_then(|ledger| ledger.get(agent.as_str()))
        .ok_or_else(|| invalid("agent_id"))?;
    if !agora_core::same_project(&entry.project_id, &p.project_id)
        || entry.ended
        || !running(&agent)
    {
        return Err(invalid("agent_id"));
    }
    let at = checkout(&agent).ok_or_else(|| invalid("agent_id"))?;
    // T119: one look per project at a time; a second while one runs is refused before it looks, and the hub may ask again.
    let _running =
        Probing::start(ctx, &p.project_id).ok_or_else(|| Error::new(ErrorCode::MeshRateLimited))?;
    let (reach, missing) = match reach(&at, &checkpoint.commits, &checkpoint.branch) {
        Ok(CheckpointReach::Reachable | CheckpointReach::Fetched(_)) => {
            (v1::TaskCheckpointReach::Reachable, String::new())
        }
        Ok(CheckpointReach::Missing(missing)) => (v1::TaskCheckpointReach::NotReachable, missing),
        Ok(CheckpointReach::Locked(_)) => (v1::TaskCheckpointReach::NotReachable, String::new()),
        // The look could not be made: the refusal says why, the hub names the task (the probe carries none).
        Err(e) => return Err(unchecked("", &e)),
    };
    Ok(v1::CommandOk {
        result: Some(Ok_::TaskCheckpointCheck(v1::TaskCheckpointCheck {
            node_id: ctx.node_id.clone(),
            checked_at_ms: crate::grants::now_ms(),
            reach: reach as i32,
            missing,
        })),
    })
}

/// The answer: the claim revision the target holds the task at and, for a transfer that ran now, the checkpoint it went at with this
/// node's check of the target's checkout.
fn result(
    claim_revision: u64,
    replayed: bool,
    checkpoint: Option<&TaskCheckpoint>,
    ctx: &ControlContext,
    now: u64,
) -> v1::CommandOk {
    let checkpoint = checkpoint.map(|c| v1::TaskCheckpoint {
        summary: c.summary.clone(),
        commits: c.commits.clone(),
        branch: c.branch.clone(),
        paths: c.paths.clone(),
        claim_revision: c.claim_revision,
        written_at_ms: c.written_at_ms,
        holder_agent_id: format!("{}/{}", ctx.node_id, c.holder.as_str()),
        leases_released: true,
        check: Some(v1::TaskCheckpointCheck {
            node_id: ctx.node_id.clone(),
            checked_at_ms: now,
            reach: v1::TaskCheckpointReach::Reachable as i32,
            missing: String::new(),
        }),
    });
    v1::CommandOk {
        result: Some(Ok_::TaskTransfer(v1::TaskTransferResult {
            claim_revision,
            replayed,
            checkpoint,
        })),
    }
}

/// A checkpoint probe running for a project on this node ([`ControlContext::probes`]); the project is free again when this goes.
struct Probing<'a> {
    ctx: &'a ControlContext,
    project: String,
}

impl<'a> Probing<'a> {
    /// The right to look for `project`, or `None` while another probe for it runs.
    fn start(ctx: &'a ControlContext, project: &str) -> Option<Self> {
        let mut running = ctx.probes.lock().unwrap_or_else(|e| e.into_inner());
        running.insert(project.to_owned()).then(|| Probing {
            ctx,
            project: project.to_owned(),
        })
    }
}

impl Drop for Probing<'_> {
    fn drop(&mut self) {
        self.ctx
            .probes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.project);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_mesh::broker::{AgentInfo, Limits};

    const RUN_B: [u8; 16] = [0xb1; 16];

    struct Node {
        ctx: ControlContext,
        mesh: Arc<crate::mesh_server::MeshServer>,
        ledger: Arc<crate::ledger::Ledger>,
        dir: PathBuf,
        /// The owner's device `dev-1`, trusted by this node (ADR-0163 Amendment B: a person's finish is signed by it).
        owner: ring::signature::EcdsaKeyPair,
    }

    impl Drop for Node {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// A node `n` with project `p` on its own board, a ledger showing a (first run 1) and b (first run 2) started in `p`, both
    /// registered with the broker.
    fn node(tag: &str) -> Node {
        node_with(tag, true)
    }

    /// [`node`]; `configured`: `p` is also one of the node's own projects (`node_projects`). Without it `p` is only on the board, as a
    /// project whose agents were launched from a chosen folder is (t-6016).
    fn node_with(tag: &str, configured: bool) -> Node {
        node_in(tag, configured, "p", "p")
    }

    /// [`node_with`] with `project` for `p`, whose agents the ledger recorded under `recorded` (ADR-0189: an id from before the
    /// project's repository moved).
    fn node_in(tag: &str, configured: bool, project: &str, recorded: &str) -> Node {
        let dir = std::env::temp_dir().join(format!("agora-xfer-cmd-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        let mesh = Arc::new(
            crate::mesh_server::MeshServer::new(&dir.join("m"), Limits::default()).unwrap(),
        );
        mesh.open_local_boards(&dir.join("data"), "n", &[project.to_owned()].into());
        let rng = ring::rand::SystemRandom::new();
        let alg = &ring::signature::ECDSA_P256_SHA256_FIXED_SIGNING;
        let pkcs8 = ring::signature::EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
        let owner = ring::signature::EcdsaKeyPair::from_pkcs8(alg, pkcs8.as_ref(), &rng).unwrap();
        let trust = dir
            .join("data")
            .join(crate::approvals::TRUSTED_DEVICES_FILE);
        {
            use ring::signature::KeyPair;
            crate::device_trust::confirm(&trust, "dev-1", owner.public_key().as_ref(), true)
                .unwrap();
        }
        let grants = Arc::new(
            crate::grants::Grants::new(
                "n",
                Arc::new(crate::approvals::NodeApprovals::new(
                    "n",
                    Box::new(crate::approvals::DenyAll),
                )),
                crate::grants::SignedCommands::default(),
            )
            .with_owner_file(trust),
        );
        let ledger = Arc::new(crate::ledger::Ledger::in_memory());
        for (agent, first) in [("a", 1), ("b", 2)] {
            ledger.observe(
                &v1::event::Body::AgentStarted(v1::AgentStarted {
                    agent_id: agent.into(),
                    project_id: recorded.into(),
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
        let ctx = ControlContext::new(
            Arc::new(Mutex::new(Supervisor::new(
                crate::supervisor::SupervisorConfig {
                    node: agora_core::NodeId::new("n"),
                    restart: crate::supervisor::RestartPolicy::default(),
                    terminal: crate::terminal::TerminalOptions::default(),
                    limits: crate::supervisor::NodeLimits::default(),
                },
            ))),
            if configured {
                vec![ProjectEntry {
                    id: project.into(),
                    name: "p".into(),
                    root: dir.join("p"),
                }]
            } else {
                Vec::new()
            },
            dir.join("worktrees"),
            "n".into(),
            None,
            Some(Arc::clone(&mesh)),
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        )
        .with_ledger(Arc::clone(&ledger))
        .with_local_review_grants(grants);
        Node {
            ctx,
            mesh,
            ledger,
            dir,
            owner,
        }
    }

    /// ADR-0163 Amendment B: `finish` signed by the owner's device `dev-1` for machine `writer`'s board of `project`, with a fresh
    /// nonce, expiring in two minutes.
    fn signed(
        node: &Node,
        writer: &str,
        project: &str,
        finish: v1::BoardTaskFinish,
    ) -> v1::BoardTaskFinish {
        let mut nonce = [0u8; 16];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut nonce).unwrap();
        let mut finish = v1::BoardTaskFinish {
            authorization: Some(v1::DirectoryAuthorization {
                device_id: "dev-1".into(),
                nonce: nonce.iter().map(|b| format!("{b:02x}")).collect(),
                expires_at_ms: crate::grants::now_ms() + 120_000,
                signature: Vec::new(),
            }),
            ..finish
        };
        let message =
            agora_protocol::board_finish::signed_message(writer, project, &finish).unwrap();
        finish.authorization.as_mut().unwrap().signature = node
            .owner
            .sign(&ring::rand::SystemRandom::new(), &message)
            .unwrap()
            .as_ref()
            .to_vec();
        finish
    }

    fn finish_edit(finish: v1::BoardTaskFinish) -> v1::BoardEdit {
        v1::BoardEdit {
            project_id: "p".into(),
            edit: Some(v1::board_edit::Edit::Finish(finish)),
        }
    }

    /// The owner's transfer of `task` at `revision` to b (first run 2) under run `RUN_B`, with transfer id `id`.
    fn request(task: &str, revision: u64, id: u8) -> v1::TaskTransfer {
        v1::TaskTransfer {
            project_id: "p".into(),
            task_id: task.into(),
            transfer_id: vec![id; 16],
            claim_revision: revision,
            target: Some(v1::TeamAgentIdentity {
                node_id: "n".into(),
                agent_id: "b".into(),
                first_run_id: vec![2; 16],
            }),
            target_run_id: RUN_B.to_vec(),
            local_board_node_id: "n".into(),
        }
    }

    /// Runs `t` while b runs `RUN_B`; the look in a checkout finds everything.
    fn run(node: &Node, t: &v1::TaskTransfer) -> Result<v1::TaskTransferResult, Error> {
        let live = |agent: &AgentId| (agent.as_str() == "b").then_some(RUN_B);
        let reach = |_: &Path, _: &TaskCheckpoint| Ok(CheckpointReach::Reachable);
        match task_transfer_with(&node.ctx, t, live, reach)?.result {
            Some(Ok_::TaskTransfer(r)) => Ok(r),
            other => panic!("not a transfer: {other:?}"),
        }
    }

    fn refusal(r: Result<v1::TaskTransferResult, Error>) -> (ErrorCode, String) {
        let e = r.unwrap_err();
        let field = match e.params.get("field") {
            Some(agora_protocol::ParamValue::Str(f)) => f.clone(),
            _ => String::new(),
        };
        (e.code, field)
    }

    /// ADR-0189: after a project's repository moved, the hub's probe looks in the checkout of an agent the ledger recorded under the old
    /// id; one for another repository is refused.
    #[test]
    fn a_probe_finds_an_agent_recorded_under_a_moved_projects_old_id() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        let node = node_in("probe-moved", true, &new, &old);
        let probe = |project: &str| v1::TaskCheckpointProbe {
            leader_transfer: None,
            project_id: project.into(),
            checkpoint: Some(v1::TaskCheckpoint {
                summary: "half".into(),
                commits: vec!["c".repeat(40)],
                branch: "work".into(),
                ..Default::default()
            }),
            agent_id: "b".into(),
        };
        let ask = |p: &v1::TaskCheckpointProbe| {
            task_checkpoint_probe_with(
                &node.ctx,
                p,
                |agent: &AgentId| agent.as_str() == "b",
                |_: &AgentId| Some(PathBuf::from("/wt/b")),
                |_: &Path, _: &[String], _: &str| Ok(CheckpointReach::Reachable),
            )
        };
        assert!(ask(&probe(&new)).is_ok());
        for other in [
            format!("github.com/ersinkoc/agora#{}", "1".repeat(40)),
            format!("github.com/agorawing/other#{root}"),
        ] {
            assert!(ask(&probe(&other)).is_err(), "{other}");
        }
    }

    /// ADR-0189: after a project's repository moved, the owner's transfer to an agent the ledger recorded under the old id passes the
    /// ledger's check (here it then stops at the run it names, `target_run_id`); an agent recorded under another repository is not a
    /// target (`target`).
    #[test]
    fn a_transfer_to_an_agent_recorded_under_a_moved_projects_old_id_passes_the_ledger() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        let node = node_in("xfer-moved", true, &new, &old);
        for (agent, project, first) in [
            (
                "e",
                format!("github.com/ersinkoc/agora#{}", "1".repeat(40)),
                5u8,
            ),
            ("f", format!("github.com/agorawing/other#{root}"), 6),
        ] {
            node.ledger.observe(
                &v1::event::Body::AgentStarted(v1::AgentStarted {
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
        let (task, revision) = node.mesh.checkpointed_card_in_for_test(&new, "a");
        let ask = |agent: &str, first: u8| {
            let mut t = request(&task, revision, 1);
            t.project_id = new.clone();
            let target = t.target.as_mut().unwrap();
            target.agent_id = agent.into();
            target.first_run_id = vec![first; 16];
            t.target_run_id = vec![0xee; 16];
            refusal(run(&node, &t))
        };
        let invalid = |field: &str| (ErrorCode::ProtocolInvalidMessage, field.to_owned());
        assert_eq!(
            ask("b", 2),
            invalid("target_run_id"),
            "b, recorded under the old id, is the project's"
        );
        assert_eq!(ask("e", 5), invalid("target"), "another root");
        assert_eq!(ask("f", 6), invalid("target"), "another repository");
    }

    /// t-3205 S8b: the hub's probe looks in the checkout of an agent this node runs in that project, and says what it found; the
    /// node names no agent it does not run there, and a failed look is `NOT_REACHABLE` with nothing named.
    #[test]
    fn a_probe_looks_in_the_checkout_of_an_agent_this_node_runs() {
        a_probe_looks_in_the_checkout_of_an_agent_this_node_runs_on(node("probe"));
        // t-6016: and in a project only on the board (launched from a chosen folder).
        a_probe_looks_in_the_checkout_of_an_agent_this_node_runs_on(node_with(
            "probe-folder",
            false,
        ));
    }

    fn a_probe_looks_in_the_checkout_of_an_agent_this_node_runs_on(node: Node) {
        let probe = |agent: &str| v1::TaskCheckpointProbe {
            leader_transfer: None,
            project_id: "p".into(),
            checkpoint: Some(v1::TaskCheckpoint {
                summary: "half".into(),
                commits: vec!["c".repeat(40)],
                branch: "work".into(),
                ..Default::default()
            }),
            agent_id: agent.into(),
        };
        let looked = std::cell::RefCell::new(Vec::new());
        let ask = |p: &v1::TaskCheckpointProbe, found: Look| {
            let running = |agent: &AgentId| agent.as_str() == "b";
            let checkout = |agent: &AgentId| {
                (agent.as_str() != "c").then(|| PathBuf::from(format!("/wt/{}", agent.as_str())))
            };
            let reach = |at: &Path, commits: &[String], branch: &str| {
                looked
                    .borrow_mut()
                    .push((at.to_owned(), commits.to_vec(), branch.to_owned()));
                found.clone()
            };
            task_checkpoint_probe_with(&node.ctx, p, running, checkout, reach).map(|ok| {
                match ok.result {
                    Some(Ok_::TaskCheckpointCheck(c)) => {
                        let reach = c.reach();
                        (c.node_id, reach, c.missing, c.checked_at_ms > 0)
                    }
                    other => panic!("not a check: {other:?}"),
                }
            })
        };
        let field = |e: Error| match e.params.get("field") {
            Some(agora_protocol::ParamValue::Str(f)) => f.clone(),
            _ => String::new(),
        };

        assert_eq!(
            ask(&probe("b"), Ok(CheckpointReach::Reachable)).unwrap(),
            (
                "n".into(),
                v1::TaskCheckpointReach::Reachable,
                String::new(),
                true
            )
        );
        assert_eq!(
            looked.borrow().as_slice(),
            &[(
                PathBuf::from("/wt/b"),
                vec!["c".repeat(40)],
                "work".to_owned()
            )]
        );
        assert_eq!(
            ask(&probe("b"), Ok(CheckpointReach::Missing("work".into()))).unwrap(),
            (
                "n".into(),
                v1::TaskCheckpointReach::NotReachable,
                "work".into(),
                true
            )
        );
        // A look that could not be made is a refusal that says why, never "not reachable" with nothing named missing; only a Git that
        // ran out of time says "in time". The hub names the task.
        let refused = |e: crate::git::GitError| {
            let e = ask(&probe("b"), Err(e)).unwrap_err();
            assert_eq!(e.code, ErrorCode::TaskCheckpointUnchecked);
            assert_eq!(e.params.get("task_id"), Some(&"".into()));
            e.params.get("reason").cloned()
        };
        assert_eq!(
            refused(crate::git::GitError::TimedOut),
            Some("timeout".into())
        );
        assert_eq!(
            refused(crate::git::GitError::Io("not read".into())),
            Some("failed".into())
        );

        // T119 (agora-ac F1): one probe per project at a time. A second while the first looks is refused before it looks; once the
        // first is done the project is free again.
        let inner = std::cell::RefCell::new(None);
        let overlapping = task_checkpoint_probe_with(
            &node.ctx,
            &probe("b"),
            |_| true,
            |_| Some(PathBuf::from("/wt/b")),
            |_: &Path, _: &[String], _: &str| {
                let second = task_checkpoint_probe_with(
                    &node.ctx,
                    &probe("b"),
                    |_| true,
                    |_| Some(PathBuf::from("/wt/b")),
                    |_: &Path, _: &[String], _: &str| -> Look { panic!("the second probe looked") },
                );
                *inner.borrow_mut() = Some(second.map(|_| ()).unwrap_err().code);
                Ok(CheckpointReach::Reachable)
            },
        );
        assert!(overlapping.is_ok());
        assert_eq!(*inner.borrow(), Some(ErrorCode::MeshRateLimited));
        assert!(ask(&probe("b"), Ok(CheckpointReach::Reachable)).is_ok());

        // Refused before any look: a's not running, nobody named, another node's id, a stranger, another project, no checkpoint.
        looked.borrow_mut().clear();
        for (p, expected) in [
            (probe("a"), "agent_id"),
            (probe(""), "agent_id"),
            (probe("m/b"), "agent_id"),
            (probe("z"), "agent_id"),
            (
                v1::TaskCheckpointProbe {
                    project_id: "q".into(),
                    ..probe("b")
                },
                "project_id",
            ),
            (
                v1::TaskCheckpointProbe {
                    checkpoint: None,
                    ..probe("b")
                },
                "checkpoint",
            ),
            (
                v1::TaskCheckpointProbe {
                    checkpoint: Some(v1::TaskCheckpoint::default()),
                    ..probe("b")
                },
                "checkpoint",
            ),
        ] {
            assert_eq!(
                field(ask(&p, Ok(CheckpointReach::Reachable)).unwrap_err()),
                expected,
                "{p:?}"
            );
        }
        assert!(looked.borrow().is_empty());
    }

    /// t-3205 S5: the node vouches only for its own facts: the board is its own, the target is this node's agent with that first run in
    /// that project, run under the named run now, with a checkout the supervisor shows; a refused transfer moves nothing.
    #[test]
    fn a_transfer_names_this_nodes_board_and_an_agent_it_runs_now() {
        a_transfer_names_this_nodes_board_and_an_agent_it_runs_now_on(node("refuse"));
        // t-6016: a project only on the board (its agents launched from a chosen folder, no `node_projects`) is the node's too.
        a_transfer_names_this_nodes_board_and_an_agent_it_runs_now_on(node_with(
            "refuse-folder",
            false,
        ));
    }

    fn a_transfer_names_this_nodes_board_and_an_agent_it_runs_now_on(node: Node) {
        let (task, revision) = node.mesh.checkpointed_card_for_test("a");
        let invalid = |field: &str| (ErrorCode::ProtocolInvalidMessage, field.to_owned());
        let with = |f: &dyn Fn(&mut v1::TaskTransfer)| {
            let mut t = request(&task, revision, 1);
            f(&mut t);
            refusal(run(&node, &t))
        };
        assert_eq!(
            with(&|t| t.local_board_node_id.clear()).0,
            ErrorCode::ProtocolCapabilityMissing,
            "the hub's board takes transfers in a later step"
        );
        assert_eq!(
            with(&|t| t.local_board_node_id = "m".into()).0,
            ErrorCode::BoardUnavailable
        );
        assert_eq!(with(&|t| t.project_id = "q".into()), invalid("project_id"));
        assert_eq!(
            with(&|t| t.transfer_id.pop().map(drop).unwrap()),
            invalid("transfer_id")
        );
        assert_eq!(
            with(&|t| t.target.as_mut().unwrap().node_id = "m".into()),
            invalid("target")
        );
        assert_eq!(
            with(&|t| t.target.as_mut().unwrap().first_run_id = vec![9; 16]),
            invalid("target"),
            "not the first run the ledger shows"
        );
        assert_eq!(
            with(&|t| t.target.as_mut().unwrap().agent_id = "z".into()),
            invalid("target")
        );
        assert_eq!(
            with(&|t| t.target_run_id = vec![0xb2; 16]),
            invalid("target_run_id"),
            "not the run the supervisor runs now"
        );
        // Everything named is right, but the supervisor shows no checkout of b's: there is nowhere to look for the checkpoint.
        assert_eq!(with(&|_| {}), invalid("target"));
        let view = node.mesh.transfer_preview_for_test("p", &task);
        assert_eq!(view, (Some(AgentId::new("a")), revision), "nothing moved");
    }

    /// t-3205 S6: the owner's Take back names this node's own board and the card's claim revision; then the claim ends, with no
    /// checkpoint needed (the holder could not yield), and the old holder gets the fixed notice. A refused one moves nothing.
    #[test]
    fn a_take_back_names_this_nodes_board_and_the_cards_claim_revision() {
        a_take_back_names_this_nodes_board_and_the_cards_claim_revision_on(node("take-back"));
        // t-6016: and of a project only on the board (launched from a chosen folder).
        a_take_back_names_this_nodes_board_and_the_cards_claim_revision_on(node_with(
            "take-back-folder",
            false,
        ));
    }

    fn a_take_back_names_this_nodes_board_and_the_cards_claim_revision_on(node: Node) {
        let (task, revision) = node.mesh.claimed_card_for_test("a");
        let take = |f: &dyn Fn(&mut v1::TaskTakeBack)| {
            let mut t = v1::TaskTakeBack {
                project_id: "p".into(),
                task_id: task.clone(),
                claim_revision: revision,
                local_board_node_id: "n".into(),
            };
            f(&mut t);
            task_take_back(&node.ctx, &t)
        };
        let code = |r: Result<v1::CommandOk, Error>| {
            let e = r.unwrap_err();
            let field = match e.params.get("field") {
                Some(agora_protocol::ParamValue::Str(f)) => f.clone(),
                _ => String::new(),
            };
            (e.code, field)
        };
        let invalid = |field: &str| (ErrorCode::ProtocolInvalidMessage, field.to_owned());
        assert_eq!(
            code(take(&|t| t.local_board_node_id.clear())).0,
            ErrorCode::ProtocolCapabilityMissing,
            "the shared board's Take back is the hub's"
        );
        assert_eq!(
            code(take(&|t| t.local_board_node_id = "m".into())).0,
            ErrorCode::BoardUnavailable
        );
        assert_eq!(
            code(take(&|t| t.project_id = "q".into())),
            invalid("project_id")
        );
        assert_eq!(
            code(take(&|t| t.claim_revision = revision + 1)),
            invalid("claim_revision")
        );
        assert_eq!(
            code(take(&|t| t.claim_revision = 0)),
            invalid("claim_revision")
        );
        assert_eq!(
            node.mesh.transfer_preview_for_test("p", &task),
            (Some(AgentId::new("a")), revision),
            "nothing moved"
        );

        // A's own dispatch prompt for the task still waits for it to come back between turns (agora-ac F1).
        let a = AgentId::new("a");
        let token = node
            .mesh
            .dispatches()
            .reserve(&a, std::time::Instant::now())
            .unwrap();
        assert!(node.mesh.dispatches().fill(
            token,
            crate::task_dispatch::Held {
                prompt: "write the parser".into(),
                given: crate::task_dispatch::Given {
                    agent: a.clone(),
                    task_id: task.clone(),
                    shared: false,
                    anchor: None,
                    leader: None,
                },
            }
        ));
        let done = take(&|_| {}).unwrap();
        assert!(
            node.mesh.dispatches().is_empty(),
            "the held prompt is dropped, never typed"
        );
        assert!(
            matches!(done.result, Some(Ok_::Empty(_))),
            "an empty success, as the hub's board answers"
        );
        let notices = node
            .mesh
            .mesh()
            .lock()
            .unwrap()
            .inbox(&AgentId::new("a"), None, 10)
            .unwrap();
        assert!(
            notices.iter().any(|m| m.kind == "task"
                && m.refs == vec![task.clone()]
                && m.body.contains("taken back by the project's owner")),
            "{notices:?}"
        );
        assert_eq!(code(take(&|_| {})), invalid("task_state"), "it is open now");
    }

    /// t-5325: a fetch refused for a lock left on the node's private ref is not "missing": the refusal names the lock file, and
    /// a status look says only that the checkpoint is not reachable.
    #[test]
    fn a_lock_on_the_private_ref_is_named_to_the_person() {
        use agora_protocol::ParamValue;
        let at = std::path::PathBuf::from("/w/.git/refs/agora/checkpoint/742d31/branch.lock");
        let e = reached("t-1", Ok(CheckpointReach::Locked(at.clone()))).unwrap_err();
        assert_eq!(e.code, ErrorCode::TaskCheckpointRefLocked);
        assert_eq!(
            e.params.get("task_id"),
            Some(&ParamValue::Str("t-1".into()))
        );
        assert_eq!(
            e.params.get("path"),
            Some(&ParamValue::Str(at.display().to_string()))
        );
        let e = reached("t-1", Ok(CheckpointReach::Missing("abc".into()))).unwrap_err();
        assert_eq!(e.code, ErrorCode::TaskCheckpointUnreachable);
        assert_eq!(
            reached("t-1", Ok(CheckpointReach::Reachable)).unwrap(),
            None
        );
        assert_eq!(
            reached("t-1", Ok(CheckpointReach::Fetched("refs/agora/x".into()))).unwrap(),
            Some("refs/agora/x".into())
        );
    }

    /// A hand-on whose look (or fetch) could not be made says why, with its task, never "does not have  yet": `timeout` only for a Git
    /// that ran out of time.
    #[test]
    fn a_look_that_could_not_be_made_says_why() {
        use agora_protocol::ParamValue;
        for (e, reason) in [
            (crate::git::GitError::TimedOut, "timeout"),
            (crate::git::GitError::Io("not read".into()), "failed"),
            (crate::git::GitError::NoRoom { files: true }, "failed"),
        ] {
            let e = reached("t-1", Err(e)).unwrap_err();
            assert_eq!(e.code, ErrorCode::TaskCheckpointUnchecked);
            assert_eq!(
                e.params.get("task_id"),
                Some(&ParamValue::Str("t-1".into()))
            );
            assert_eq!(
                e.params.get("reason"),
                Some(&ParamValue::Str(reason.into()))
            );
            assert_eq!(e.params.get("missing"), None);
        }
    }

    /// t-3205 S5: a retried transfer replays its first result (with no checkpoint: it went with the claim) without looking again.
    #[test]
    fn a_retried_transfer_replays_its_first_result() {
        let node = node("replay");
        let (task, revision) = node.mesh.checkpointed_card_for_test("a");
        let moved = node
            .mesh
            .transfer_for_test(&task, revision, [4; 16], "b", 2, RUN_B);
        let again = run(&node, &request(&task, revision, 4)).unwrap();
        assert!(again.replayed);
        assert_eq!(again.claim_revision, moved);
        assert!(again.checkpoint.is_none());
        // Even after the target's run ended: the receipt matched the whole request, vouched for when it ran.
        let ended = |_: &AgentId| None;
        let reach = |_: &Path, _: &TaskCheckpoint| Ok(CheckpointReach::Reachable);
        match task_transfer_with(&node.ctx, &request(&task, revision, 4), ended, reach)
            .unwrap()
            .result
        {
            Some(Ok_::TaskTransfer(r)) => assert!(r.replayed && r.claim_revision == moved),
            other => panic!("not a transfer: {other:?}"),
        }
        let mut other = request(&task, revision, 4);
        other.target_run_id = vec![0xb2; 16];
        let live = |_: &AgentId| Some([0xb2; 16]);
        let reach = |_: &Path, _: &TaskCheckpoint| Ok(CheckpointReach::Reachable);
        assert_eq!(
            task_transfer_with(&node.ctx, &other, live, reach)
                .unwrap_err()
                .code,
            ErrorCode::TaskTransferReused
        );
    }

    /// ADR-0156 slice 3 (t-3205 S8b step 2c-2): the hub's board handed a shared task on from `a` ([`ControlPrompts`]): a's prompt
    /// for that task that has not reached it is dropped; a node-board prompt of the same id, and another agent's, stay.
    #[test]
    fn the_hubs_hand_on_drops_the_old_holders_shared_prompts_only() {
        let c = node("shared-moved-own");
        let node = node("shared-moved");
        let fill = |agent: &str, shared: bool| {
            let agent = AgentId::new(agent);
            let d = node.mesh.dispatches();
            let token = d.reserve(&agent, std::time::Instant::now()).unwrap();
            assert!(d.fill(
                token,
                crate::task_dispatch::Held {
                    prompt: "write the parser".into(),
                    given: crate::task_dispatch::Given {
                        agent,
                        task_id: "t-9".into(),
                        shared,
                        anchor: None,
                        leader: None,
                    },
                }
            ));
        };
        fill("a", true);
        fill("b", true);
        assert_eq!(
            withdraw_shared_task_prompts(&node.ctx, &AgentId::new("a"), "t-9"),
            1
        );
        let d = node.mesh.dispatches();
        assert!(
            d.reserve(&AgentId::new("a"), std::time::Instant::now())
                .is_ok(),
            "a's prompt is dropped"
        );
        assert!(
            d.reserve(&AgentId::new("b"), std::time::Instant::now())
                .is_err(),
            "b's stays"
        );
        // A node-board prompt with the task's id is not the shared board's.
        let agent = AgentId::new("a");
        let token = c
            .mesh
            .dispatches()
            .reserve(&agent, std::time::Instant::now())
            .unwrap();
        assert!(c.mesh.dispatches().fill(
            token,
            crate::task_dispatch::Held {
                prompt: "p".into(),
                given: crate::task_dispatch::Given {
                    agent: agent.clone(),
                    task_id: "t-9".into(),
                    shared: false,
                    anchor: None,
                    leader: None,
                },
            }
        ));
        assert_eq!(withdraw_shared_task_prompts(&c.ctx, &agent, "t-9"), 0);
        assert!(!c.mesh.dispatches().is_empty());
    }

    /// t-6360: finishing a claimed card via `board_edit` withdraws any untyped prompt and sends the taken-back notice to the holder.
    #[test]
    fn board_edit_finish_withdraws_held_prompt_and_notifies_holder() {
        let node = node("board-edit-finish");
        let (task, revision) = node.mesh.claimed_card_for_test("a");
        let a = AgentId::new("a");
        let token = node
            .mesh
            .dispatches()
            .reserve(&a, std::time::Instant::now())
            .unwrap();
        assert!(node.mesh.dispatches().fill(
            token,
            crate::task_dispatch::Held {
                prompt: "write the parser".into(),
                given: crate::task_dispatch::Given {
                    agent: a.clone(),
                    task_id: task.clone(),
                    shared: false,
                    anchor: None,
                    leader: None,
                },
            }
        ));
        let finish = v1::BoardTaskFinish {
            task_id: task.clone(),
            target: v1::TaskFinishTarget::Done as i32,
            reason: "done".into(),
            claim_revision: revision,
            authorization: None,
        };
        let ok = board_edit(&node.ctx, &finish_edit(signed(&node, "n", "p", finish)), "").unwrap();
        assert!(matches!(
            ok.result,
            Some(Ok_::BoardEdit(v1::BoardEditResult { ref task_id })) if task_id == &task
        ));
        assert!(node.mesh.dispatches().is_empty());
        let notices = node
            .mesh
            .mesh()
            .lock()
            .unwrap()
            .inbox(&a, None, 10)
            .unwrap();
        assert!(
            notices.iter().any(|m| m.kind == "task"
                && m.refs == vec![task.clone()]
                && m.body.contains("taken back by the project's owner")),
            "{notices:?}"
        );
    }

    /// ADR-0208: over the control socket, a new card's key goes to the board and not to the answers kept for every other command: those
    /// are found by the key alone, and would give the first refusal again.
    #[test]
    fn a_new_cards_key_reaches_the_board_and_a_refusal_is_not_kept_for_it() {
        let node = node("bk");
        let ctx = ControlContext::new(
            Arc::clone(&node.ctx.supervisor),
            node.ctx.projects.clone(),
            node.dir.join("worktrees"),
            "n".into(),
            None,
            Some(Arc::clone(&node.mesh)),
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        );
        let sock = node.dir.join("c.sock");
        let server = super::super::ControlServer::start(&sock, Arc::new(ctx)).unwrap();
        let mut c = super::super::Client::connect(&sock).unwrap();
        let mut create = |project: &str| {
            let edit = v1::board_edit::Edit::Create(v1::BoardTaskCreate {
                title: "once".into(),
                ..Default::default()
            });
            c.call_with_key(
                "k",
                v1::command_request::Command::BoardEdit(v1::BoardEdit {
                    project_id: project.into(),
                    edit: Some(edit),
                }),
            )
            .unwrap()
            .map(|ok| match ok.result {
                Some(Ok_::BoardEdit(made)) => made.task_id,
                other => panic!("{other:?}"),
            })
        };
        assert!(create("elsewhere").is_err());
        let made = create("p").unwrap();
        assert_eq!(create("p").unwrap(), made);
        drop(c);
        drop(server);
    }

    /// ADR-0163 Amendment B: a person's Mark done here is taken only signed by the owner's device, for this machine and this project,
    /// once; each refusal leaves the card with its holder. An agent's own report reaches the board through the mesh and needs none.
    #[test]
    fn a_persons_finish_is_taken_only_signed_and_an_agents_report_needs_none() {
        let node = node("board-edit-finish-signed");
        let (task, revision) = node.mesh.claimed_card_for_test("a");
        let finish = v1::BoardTaskFinish {
            task_id: task.clone(),
            target: v1::TaskFinishTarget::Done as i32,
            reason: "done".into(),
            claim_revision: revision,
            authorization: None,
        };
        let refused = |edit: v1::BoardEdit, code: ErrorCode| {
            assert_eq!(board_edit(&node.ctx, &edit, "").unwrap_err().code, code);
            assert_eq!(
                node.mesh.transfer_preview_for_test("p", &task),
                (Some(AgentId::new("a")), revision),
                "the card stays with its holder"
            );
        };
        refused(
            finish_edit(finish.clone()),
            ErrorCode::ApprovalSignatureInvalid,
        );
        refused(
            finish_edit(signed(&node, "m", "p", finish.clone())),
            ErrorCode::ApprovalSignatureInvalid,
        );
        refused(
            finish_edit(signed(&node, "n", "q", finish.clone())),
            ErrorCode::ApprovalSignatureInvalid,
        );
        let mut other = signed(&node, "n", "p", finish.clone());
        other.reason = "something else".into();
        refused(finish_edit(other), ErrorCode::ApprovalSignatureInvalid);
        // A device this machine has never trusted signs nothing (an untrusted one it knows is `auth.forbidden`, in the grants test).
        let mut unknown = signed(&node, "n", "p", finish.clone());
        unknown.authorization.as_mut().unwrap().device_id = "dev-2".into();
        refused(finish_edit(unknown), ErrorCode::ApprovalSignatureInvalid);
        // Without the node's grants it cannot check a signature, so it takes no finish at all.
        let bare = ControlContext::new(
            Arc::clone(&node.ctx.supervisor),
            node.ctx.projects.clone(),
            node.dir.join("worktrees"),
            "n".into(),
            None,
            Some(Arc::clone(&node.mesh)),
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        );
        assert_eq!(
            board_edit(
                &bare,
                &finish_edit(signed(&node, "n", "p", finish.clone())),
                ""
            )
            .unwrap_err()
            .code,
            ErrorCode::ProtocolCapabilityMissing
        );

        // The agent's own report needs no signature.
        node.mesh.complete_for_test("a", &task).unwrap();

        // A second card: signed, it is done; the same signature again is refused before the board is read.
        let (second, second_revision) = node.mesh.claimed_card_for_test("b");
        let ok = finish_edit(signed(
            &node,
            "n",
            "p",
            v1::BoardTaskFinish {
                task_id: second.clone(),
                claim_revision: second_revision,
                ..finish
            },
        ));
        board_edit(&node.ctx, &ok, "").unwrap();
        assert_eq!(node.mesh.holder_for_test("p", &second), None);
        assert_eq!(
            board_edit(&node.ctx, &ok, "").unwrap_err().code,
            ErrorCode::ApprovalSignatureInvalid
        );
    }
}
