//! ADR-0154: a kind's earlier conversations in a folder (`AgentSessions`), and the check of one a launch picked
//! (`AgentLaunch.resume_session_id`). The reading itself is [`crate::session_list`]'s; this is where it meets the node's folder checks,
//! accounts, agents and session ledger.

use super::*;
use crate::session_list::{self, Listed};

/// The node's own checker of device signatures, which verifies a list and a picked start (ADR-0154): without it neither is answered.
pub(super) fn grants(ctx: &ControlContext) -> Result<&crate::grants::Grants, Error> {
    ctx.local_review_grants
        .as_deref()
        .ok_or_else(|| super::actions::capability_missing("agent.sessions.v1"))
}

/// The conversations the node's agents hold: its running terminal agents' and the ledger's interrupted ones (whether their process
/// still runs is looked at here, so callers take it off any hot path).
fn held(
    ctx: &ControlContext,
    running: Vec<(String, String)>,
) -> std::collections::HashMap<String, (session_list::Held, String)> {
    let interrupted = ctx
        .ledger
        .as_ref()
        .map(|l| l.interrupted())
        .unwrap_or_default()
        .into_iter()
        .map(|e| {
            let still = e.still_running();
            (e.agent_id, e.session_id, still)
        });
    session_list::held_by(running, interrupted)
}

/// `AgentSessions`: the kind's earlier conversations whose folder is exactly `path` (the folder checks of a launch, ADR-0052), within
/// the account the request names (else the one a start of the kind would use), newest first, each with the agent of the node that
/// holds it. A kind that keeps none answers an empty list. The files are read off the supervisor's lock.
pub(super) fn agent_sessions(
    ctx: &ControlContext,
    q: &v1::AgentSessions,
) -> Result<v1::AgentSessionsResult, Error> {
    let account = crate::accounts::AccountChoice::from_request(&q.account_id).ok_or_else(|| {
        sup_err(SupervisorError::AccountUnavailable(
            q.kind.clone(),
            "invalid",
        ))
    })?;
    let (info, _) = crate::directory::inspect(&q.path, &ctx.node_id, false)?;
    if info.path != q.path {
        return Err(invalid("directory.path"));
    }
    let (source, running) = {
        let sup = ctx.sup();
        if !sup.kinds().iter().any(|k| k.kind == q.kind) {
            return Err(sup_err(SupervisorError::UnknownKind(q.kind.clone())));
        }
        (
            sup.sessions_source(&q.kind, &account).map_err(sup_err)?,
            sup.running_sessions(),
        )
    };
    let Some(source) = source else {
        return Ok(v1::AgentSessionsResult::default());
    };
    let listed = session_list::list(&source.source(), Path::new(&info.path), None);
    let held = held(ctx, running);
    Ok(v1::AgentSessionsResult {
        sessions: session_list::wire(listed, &held, crate::grants::now_ms()),
    })
}

/// A launch's picked conversation, found in the kind's own list for `folder` and the launch's account now; read off the supervisor's
/// lock. `agent.session_not_found` otherwise (also for a kind that keeps none). With it, the account it was found in, as the start must
/// use it: that account by id, or the agent's ordinary configuration (so a change of the kind's chosen account in between cannot list
/// in one account and start in another).
pub(super) fn find_pick(
    ctx: &ControlContext,
    kind: &str,
    account: &crate::accounts::AccountChoice,
    session: &str,
    folder: &Path,
) -> Result<(Listed, crate::accounts::AccountChoice), Error> {
    let not_found = || sup_err(SupervisorError::SessionNotFound(kind.to_string()));
    let source = ctx
        .sup()
        .sessions_source(kind, account)
        .map_err(sup_err)?
        .ok_or_else(not_found)?;
    let found = session_list::list(&source.source(), folder, Some(session))
        .into_iter()
        .find(|l| l.id == session)
        .ok_or_else(not_found)?;
    let frozen = match source.account {
        Some(id) => crate::accounts::AccountChoice::Requested(id),
        None => crate::accounts::AccountChoice::Ordinary,
    };
    Ok((found, frozen))
}

/// Refuses a picked conversation an agent of the node holds (`agent.session_in_use`), checked under the supervisor's lock the start
/// is made under, so no agent can take it between the check and the start.
pub(super) fn refuse_held(
    ctx: &ControlContext,
    sup: &Supervisor,
    found: &Listed,
) -> Result<(), Error> {
    let held = held(ctx, sup.running_sessions());
    match session_list::open_state_of(found, &held, crate::grants::now_ms()) {
        session_list::Open::Held(_, agent) => Err(sup_err(SupervisorError::SessionInUse(agent))),
        _ => Ok(()),
    }
}

/// Only ordinary terminal starts can be reproduced without inheriting a helper's authority,
/// rebuilding a worktree or replacing a sign-in. Call again under the start lock.
pub(super) fn restart_plan(
    ctx: &ControlContext,
    sup: &Supervisor,
    id: &AgentId,
) -> Result<v1::AgentRestartPlan, Error> {
    let unavailable = || invalid("agent.restart");
    let e = ctx
        .ledger
        .as_ref()
        .and_then(|l| l.restartable(id.as_str(), crate::grants::now_ms()))
        .ok_or_else(unavailable)?;
    if ctx.events.is_none()
        || !e.directory
        || e.managed_worktree
        || !e.parent_agent_id.is_empty()
        || !e.parent_node_id.is_empty()
        || !e.parent_node_agent_id.is_empty()
        || !e.start_grant_id.is_empty()
        || e.still_running()
        || sup.live(id)
        || !sup.keeps_sessions(&e.kind)
    {
        return Err(unavailable());
    }
    let options = sup
        .checked_options(&e.project_id, &e.kind, &e.launch_options)
        .map_err(sup_err)?;
    if options.iter().any(|o| o.2) != e.skips_permissions {
        return Err(unavailable());
    }
    let can_continue = (e.launch_options.is_empty() && e.launch_settings.is_empty())
        || sup.picked_session_keeps_options(&e.kind);
    Ok(v1::AgentRestartPlan {
        prompt_revision: e.prompt_revision,
        agent_id: e.agent_id,
        run_id: crate::ledger::run_hex(&e.run.ok_or_else(unavailable)?),
        path: e.folder,
        project_id: e.project_id,
        kind: e.kind,
        account_id: match e.account.ok_or_else(unavailable)? {
            a if a.is_empty() => "none".into(),
            a => a,
        },
        settings: e
            .launch_settings
            .into_iter()
            .map(|(id, value)| v1::LaunchSetting { id, value })
            .collect(),
        launch_options: e.launch_options,
        skips_permissions: e.skips_permissions,
        session_id: if can_continue {
            e.session_id
        } else {
            String::new()
        },
    })
}
