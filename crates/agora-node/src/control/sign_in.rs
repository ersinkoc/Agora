//! t-606 (ADR-0092 decision 4, option A): keeping a start an ACP agent's sign-in stopped, and signing it in at the owner's word.

use super::execute::{launch_in_folder, NeedsSignIn};
use super::*;

/// How long a sign-in may take, by either kind of method: a browser or a terminal sign-in waits for the person. A terminal sign-in still
/// running then is ended.
const AUTHENTICATE_WAIT: Duration = Duration::from_secs(10 * 60);
/// How often a terminal sign-in's program is looked at to see whether it ended.
const TERMINAL_POLL: Duration = Duration::from_millis(200);

/// Keeps the refused start `a` as a pending sign-in (when this node keeps them and can run one of its methods), and ends it after
/// [`crate::sign_ins::PENDING_FOR_MS`] (the supervision tick, [`crate::sign_ins::SignIns::expire_due`]) unless a sign-in ends it first.
pub(super) fn keep(ctx: &ControlContext, a: &v1::AgentLaunch, n: NeedsSignIn) {
    let Some(sign_ins) = ctx.sign_ins.clone() else {
        return;
    };
    if ctx.me().is_none() {
        return;
    }
    let agent = n.agent.as_str().to_string();
    sign_ins.keep(
        &agent,
        a.clone(),
        &n.project_id,
        &n.methods,
        crate::grants::now_ms(),
    );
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
    // t-606 step B: a terminal method's program starts now, in a terminal of its own, so the window can open it with the answer.
    let terminal = if begun.method.terminal {
        match start_terminal(ctx, &agent, &begun) {
            Ok(t) => Some(t),
            Err(e) => {
                crate::log_line!("agent sign-in of {} could not start: {e:?}", agent.as_str());
                sign_ins.finish(&s.agent_id, v1::SignInOutcome::Failed);
                return Err(e.to_protocol());
            }
        }
    } else {
        None
    };
    let terminal_id = terminal.as_ref().map(terminal_id_of).unwrap_or_default();
    let runs = Arc::clone(&sign_ins);
    let spawned = std::thread::Builder::new()
        .name("agora-sign-in".into())
        .spawn(move || run(&me, &runs, &agent, &begun, terminal.as_ref()));
    if spawned.is_err() {
        sign_ins.finish(&s.agent_id, v1::SignInOutcome::Failed);
        return Err(Error::new(ErrorCode::Internal).with("incident_id", "agent.sign_in"));
    }
    Ok(v1::AgentSignInAccepted { terminal_id })
}

/// Starts a terminal sign-in's program ([`Supervisor::start_sign_in_terminal`]) in the start's folder and says its terminal opened (no
/// agent named: the owner's alone). Its id (`signin-agent-N`).
fn start_terminal(
    ctx: &ControlContext,
    agent: &AgentId,
    begun: &crate::sign_ins::Begun,
) -> Result<AgentId, SupervisorError> {
    let (info, project) = crate::directory::inspect(&begun.launch.path, &ctx.node_id, false)
        .map_err(|e| SupervisorError::Spawn(format!("{e:?}")))?;
    let id = in_launch_account(ctx, &begun.launch, |sup| {
        sup.start_sign_in_terminal(
            agent,
            &begun.launch.kind,
            &project.to_string(),
            Path::new(&info.path),
            &begun.method.args,
            &begun.method.env,
        )
    })?;
    if let Some(ev) = &ctx.events {
        ev.record_bodies(vec![v1::event::Body::TerminalOpened(v1::TerminalOpened {
            terminal_id: terminal_id_of(&id),
            node_id: ctx.node_id.clone(),
            purpose: v1::TerminalPurpose::Service.into(),
            agent_id: String::new(),
        })]);
    }
    Ok(id)
}

/// Waits for a terminal sign-in's program to end (at most [`AUTHENTICATE_WAIT`], then it is ended), ends its terminal and says so.
/// Signed in when it exited 0.
fn terminal_ended(ctx: &ControlContext, id: &AgentId) -> Result<(), SupervisorError> {
    let end = std::time::Instant::now() + AUTHENTICATE_WAIT;
    loop {
        let done = ctx
            .sup()
            .sign_in_terminal(id)
            .is_none_or(|t| t.exit_status().is_some());
        if done || std::time::Instant::now() >= end {
            break;
        }
        std::thread::sleep(TERMINAL_POLL);
    }
    let status = ctx.sup().end_sign_in_terminal(id);
    if let Some(ev) = &ctx.events {
        ev.record_bodies(vec![v1::event::Body::TerminalClosed(v1::TerminalClosed {
            terminal_id: terminal_id_of(id),
        })]);
    }
    match status {
        Some(s) if s.code == Some(0) => Ok(()),
        other => Err(SupervisorError::Spawn(format!(
            "sign-in program ended: {other:?}"
        ))),
    }
}

/// The sign-in itself, off every lock: the agent signs in with the method, then the start runs once again under its id. Its outcome
/// ends the pending sign-in; a start that still needs signing in is kept again (a new `AgentSignInRequired`), never tried again here.
fn run(
    ctx: &ControlContext,
    sign_ins: &crate::sign_ins::SignIns,
    agent: &AgentId,
    begun: &crate::sign_ins::Begun,
    terminal: Option<&AgentId>,
) {
    use v1::SignInOutcome as O;
    let signed = match terminal {
        Some(t) => terminal_ended(ctx, t),
        None => signed_in(ctx, agent, begun),
    };
    if let Err(e) = &signed {
        crate::log_line!("agent sign-in of {} failed: {e:?}", agent.as_str());
        sign_ins.finish(agent.as_str(), O::Failed);
        return;
    }
    let mut needs = None;
    let started = launch_in_folder(ctx, &begun.launch, Some(agent), &mut needs);
    // t-10692: the start's row is on disk before its outcome is said (this thread answers no command).
    crate::spawn_record::flush_noted();
    match started {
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
    let run = in_launch_account(ctx, &begun.launch, |sup| {
        sup.sign_in_run(
            agent,
            &begun.launch.kind,
            &project.to_string(),
            Path::new(&info.path),
        )
    })?;
    run.authenticate(&begun.method_id, AUTHENTICATE_WAIT)
}

/// ADR-0134 decision 4 (M3.10): a sign-in runs in the account its start chose (`launch.account_id`), as the start will, never the
/// kind's when the window named another.
fn in_launch_account<T>(
    ctx: &ControlContext,
    launch: &v1::AgentLaunch,
    f: impl FnOnce(&mut crate::supervisor::Supervisor) -> Result<T, SupervisorError>,
) -> Result<T, SupervisorError> {
    let choice = crate::accounts::AccountChoice::from_request(&launch.account_id)
        .ok_or_else(|| SupervisorError::AccountUnavailable(launch.kind.clone(), "invalid"))?;
    let mut sup = ctx.sup();
    sup.account_for_next_start(choice);
    let r = f(&mut sup);
    sup.forget_next_account();
    r
}
