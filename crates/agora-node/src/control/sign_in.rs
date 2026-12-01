//! t-606 (ADR-0092 decision 4, option A): keeping a start an ACP agent's sign-in stopped, and signing it in at the owner's word.

use super::execute::{launch_in_folder, NeedsSignIn};
use super::*;

/// How long an agent method's sign-in may take: a browser sign-in waits for the person.
const AUTHENTICATE_WAIT: Duration = Duration::from_secs(10 * 60);

/// Keeps the refused start `a` as a pending sign-in (when this node keeps them and can run one of its methods), and ends it after
/// [`crate::sign_ins::PENDING_FOR_MS`] unless a sign-in ends it first.
pub(super) fn keep(ctx: &ControlContext, a: &v1::AgentLaunch, n: NeedsSignIn) {
    let Some(sign_ins) = ctx.sign_ins.clone() else {
        return;
    };
    if ctx.me().is_none() {
        return;
    }
    let agent = n.agent.as_str().to_string();
    if !sign_ins.keep(
        &agent,
        a.clone(),
        &n.project_id,
        &n.methods,
        crate::grants::now_ms(),
    ) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("agora-sign-in-expiry".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_millis(crate::sign_ins::PENDING_FOR_MS));
            sign_ins.expire(&agent, crate::grants::now_ms());
        });
}

/// `AgentSignIn`, its signature already checked where the hub's command entered (`grants::agent_sign_in`; the local socket is the
/// owner): checked against the pending sign-in ([`crate::sign_ins::SignIns::begin`]), answered at once, and run on a thread of its
/// own: the agent signs in with the method, then its start is tried once again under the same id.
pub(super) fn sign_in(
    ctx: &ControlContext,
    s: &v1::AgentSignIn,
) -> Result<v1::AgentSignInAccepted, Error> {
    let sign_ins = ctx
        .sign_ins
        .clone()
        .ok_or_else(|| capability_missing(crate::sign_ins::CAPABILITY))?;
    let me = ctx
        .me()
        .ok_or_else(|| Error::new(ErrorCode::Internal).with("incident_id", "agent.sign_in"))?;
    let begun = sign_ins.begin(
        &s.agent_id,
        &s.method_id,
        &s.method_hash,
        crate::grants::now_ms(),
    )?;
    let agent = AgentId::new(s.agent_id.clone());
    let runs = Arc::clone(&sign_ins);
    let spawned = std::thread::Builder::new()
        .name("agora-sign-in".into())
        .spawn(move || run(&me, &runs, &agent, &begun));
    if spawned.is_err() {
        sign_ins.finish(&s.agent_id, v1::SignInOutcome::Failed);
        return Err(Error::new(ErrorCode::Internal).with("incident_id", "agent.sign_in"));
    }
    Ok(v1::AgentSignInAccepted {
        terminal_id: String::new(),
    })
}

/// The sign-in itself, off every lock: the agent signs in with the method, then the start runs once again under its id. Its outcome
/// ends the pending sign-in; a start that still needs signing in is kept again (a new `AgentSignInRequired`), never tried again here.
fn run(
    ctx: &ControlContext,
    sign_ins: &crate::sign_ins::SignIns,
    agent: &AgentId,
    begun: &crate::sign_ins::Begun,
) {
    use v1::SignInOutcome as O;
    let signed = signed_in(ctx, agent, begun);
    if let Err(e) = &signed {
        crate::log_line!("agent sign-in of {} failed: {e:?}", agent.as_str());
        sign_ins.finish(agent.as_str(), O::Failed);
        return;
    }
    let mut needs = None;
    match launch_in_folder(ctx, &begun.launch, Some(agent), &mut needs) {
        Ok(_) => {
            ctx.wake_git();
            sign_ins.finish(agent.as_str(), O::Started);
        }
        Err(_) => match needs {
            Some(n) => {
                sign_ins.finish(agent.as_str(), O::StillRequired);
                keep(ctx, &begun.launch, n);
            }
            None => sign_ins.finish(agent.as_str(), O::Failed),
        },
    }
}

/// Signs the agent of pending sign-in `agent` in with `begun.method_id`: its kind's bridge, made as its start makes it, in the
/// start's folder.
fn signed_in(
    ctx: &ControlContext,
    agent: &AgentId,
    begun: &crate::sign_ins::Begun,
) -> Result<(), SupervisorError> {
    let (info, project) = crate::directory::inspect(&begun.launch.path, &ctx.node_id, false)
        .map_err(|e| SupervisorError::Spawn(format!("{e:?}")))?;
    let run = ctx.sup().sign_in_run(
        agent,
        &begun.launch.kind,
        &project.to_string(),
        Path::new(&info.path),
    )?;
    run.authenticate(&begun.method_id, AUTHENTICATE_WAIT)
}
