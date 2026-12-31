//! Launching, holding and discarding adapters, and applying the states they report.

use super::*;

/// F1012: the folder a launch checked (`checkout`, as the check spelled it): the one the caller held, or held now when it gave none.
/// A path that no longer leads to it (a link swapped in since the check) is refused.
pub(super) fn held(
    checked: Option<agora_platform::HeldFolder>,
    checkout: &Path,
) -> Result<agora_platform::HeldFolder, SupervisorError> {
    if let Some(folder) = checked {
        return if folder.path() == checkout {
            Ok(folder)
        } else {
            Err(SupervisorError::FolderMoved)
        };
    }
    // Held where the path leads now, in the spelling a check would record (a caller that gave none need not have spelled it so: a
    // temporary folder under `/var` on macOS, a short name on Windows).
    agora_platform::canonicalize_plain(checkout)
        .and_then(|plain| agora_platform::HeldFolder::open(&plain))
        .map_err(|e| {
            let gone = matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            );
            if gone || agora_platform::folder_moved(&e) {
                SupervisorError::FolderMoved
            } else {
                SupervisorError::Spawn(e.to_string())
            }
        })
}

/// F1020, F1021: a started agent's selected folder held again by the path its start held it at (`checked`, when the caller held it
/// for its check). Never resolved first: a path that no longer leads to a folder there (one swapped for a link) is refused.
pub(super) fn held_again(
    checked: Option<agora_platform::HeldFolder>,
    path: &Path,
) -> Result<agora_platform::HeldFolder, SupervisorError> {
    if let Some(folder) = checked {
        return if folder.path() == path {
            Ok(folder)
        } else {
            Err(SupervisorError::FolderMoved)
        };
    }
    agora_platform::HeldFolder::open(path).map_err(|e| {
        let gone = matches!(
            e.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
        );
        if gone || agora_platform::folder_moved(&e) {
            SupervisorError::FolderMoved
        } else {
            SupervisorError::Spawn(e.to_string())
        }
    })
}

/// What [`launch_adapter`] started: the adapter, its session id, the capabilities it declared, its launch's Git file and how it was
/// launched (ADR-0101).
pub(super) type Launched = (
    Adapter,
    String,
    Vec<String>,
    Option<crate::gitconfig::LaunchFile>,
    Confinement,
    Vec<AdapterEvent>,
);

/// Spawns an adapter process, initializes it and starts (or resumes) a session. Returns it with the session id and the capabilities
/// it declared. An adapter's stable reason for failing (ADR-0058) becomes [`SupervisorError::Adapter`].
///
/// `folder`: the selected folder the start holds (F1012, F1023). An adapter is started, and given its folder, by path, so the path
/// must lead to the held folder right before the adapter is started and again once its session is open; otherwise nothing is started,
/// or the adapter is ended ([`discard_adapter`]), and the start is refused ([`SupervisorError::FolderMoved`]).
///
/// ADR-0101: also returns how the process was launched: [`Confinement::Confined`] only for one started under `sandbox` while the
/// node's policy is `enforceable` (as every other confinement check reads it): by the node itself, or (ADR-0160 Amendment A, t-6584
/// step 6) by the holder through the start step once the node checked it. One the holder runs unconfined (ADR-0093) never is.
///
/// `hold`: the owner's `sandbox.hold`. A confined adapter then asks the holder to run its start step first
/// ([`launch_held_confined_adapter`]), and is started by the node when the holder cannot.
///
/// `runs`: told the adapter's process once it runs, before its session is asked for, and `None` when it is given up (t-15569).
#[allow(clippy::too_many_arguments)] // each is one part of the start the caller made
pub(super) fn launch_adapter(
    agent: &AgentId,
    holder: Option<&Arc<HolderHub>>,
    spec: &agora_adapters::manifest::AdapterSpec,
    checkout_root: &Path,
    worktree: &Path,
    resume: Option<&str>,
    sandbox: Option<agora_platform::Sandbox>,
    mesh: Option<&agora_adapters::inject::Endpoint>,
    credentials: Vec<(String, String)>,
    folder: Option<&agora_platform::HeldFolder>,
    git_config: Option<crate::gitconfig::LaunchFile>,
    runner: Option<&Path>,
    enforceable: bool,
    hold: bool,
    runs: &dyn Fn(Option<u32>),
) -> Result<Launched, SupervisorError> {
    let mut config = adapter_config(spec, worktree, sandbox, mesh, credentials, runner)?;
    // t-11732: an adapter the node does not confine runs in a scope of its own, as a terminal agent does (`Supervisor::start`'s
    // `in_own_scope`): memory pressure then ends that agent alone, and a stop ends what is left in its scope (t-11702's ending).
    // t-11854: the start as it was is kept, to be tried once more if the scoped one fails at once. Only an unconfined start is put in a
    // scope, so a confined one (the node's own or the holder's, `launch_held_confined_adapter`) never has this second try.
    let mut unscoped = None;
    if config.sandbox.is_none() {
        let before = config.clone();
        if in_own_scope(agent, &mut config) {
            unscoped = Some(before);
        }
    }
    let start = AdapterStart {
        agent,
        holder,
        checkout_root,
        worktree,
        resume,
        mesh,
        folder,
        enforceable,
        hold,
        runs,
        scopes_now: agora_platform::own_scopes_now,
    };
    launch_adapter_with(&start, config, unscoped, git_config)
}

/// How long a scoped start that failed waits for its process's end to be seen (t-11854): long enough that a process whose pipes have
/// closed is also collected, short beside the scope check that follows.
const EXITED_AT_ONCE_WAIT: Duration = Duration::from_millis(200);

/// What [`launch_adapter`] starts an adapter with, besides its config and its Git file.
pub(super) struct AdapterStart<'a> {
    pub(super) agent: &'a AgentId,
    pub(super) holder: Option<&'a Arc<HolderHub>>,
    pub(super) checkout_root: &'a Path,
    pub(super) worktree: &'a Path,
    pub(super) resume: Option<&'a str>,
    pub(super) mesh: Option<&'a agora_adapters::inject::Endpoint>,
    pub(super) folder: Option<&'a agora_platform::HeldFolder>,
    pub(super) enforceable: bool,
    pub(super) hold: bool,
    /// Told the adapter's process once it runs, and `None` when it is given up (t-15569).
    pub(super) runs: &'a dyn Fn(Option<u32>),
    /// Whether agents can be given scopes of their own now, checked at once ([`agora_platform::own_scopes_now`]): asked only after a
    /// scoped start failed at once, to tell the helper's failure from the adapter's own.
    pub(super) scopes_now: fn() -> bool,
}

/// [`launch_adapter`] with its config made: `config` as it starts, and `unscoped`, the same start outside a scope, when `config` was put in
/// one ([`in_own_scope`]). A scoped start whose session could not open and whose process already failed may be `systemd-run` failing
/// before it ran the adapter (the user manager went away since the node checked). The scopes are then checked at once
/// (`scopes_now`): when they no longer work the start is tried once more as `unscoped`, in this same call, as a terminal agent's start
/// is restarted (t-11854), and the error the person sees is that start's; when they work the failure was the adapter's own, and it is
/// not started a second time (a second start of a program that failed for its own reasons may repeat what it did: a prompt, a file,
/// a token's use).
pub(super) fn launch_adapter_with(
    start: &AdapterStart<'_>,
    config: AdapterConfig,
    unscoped: Option<AdapterConfig>,
    git_config: Option<crate::gitconfig::LaunchFile>,
) -> Result<Launched, SupervisorError> {
    let AdapterStart {
        agent,
        holder,
        checkout_root,
        worktree,
        resume,
        mesh,
        folder,
        enforceable,
        hold,
        runs,
        scopes_now,
    } = *start;
    let moved = || folder.is_some_and(|f| !f.in_place());
    // Codex review of F1023: checked last before the start, with everything for it made.
    if moved() {
        return Err(SupervisorError::FolderMoved);
    }
    // ADR-0093: an adapter the node does not confine is run by the holder when this node has one (so it outlives the node), and by the
    // node itself when it cannot be: exactly as before.
    // ADR-0202 decision 1: one that would run in the holder is refused while that is late, before a route is chosen and again below.
    let asked = holder.filter(|_| hold || config.sandbox.is_none());
    keeper_answers(asked)?;
    no_copy_in_a_keeper(holder, agent)?;
    let (mut adapter, confinement) = match launch_held_adapter(agent, &config, holder) {
        // The holder takes only an adapter without a sandbox.
        Some(started) => (
            started.map_err(|e| unless_late(asked, e))?,
            Confinement::Unconfined,
        ),
        None => {
            let confined = config.sandbox.is_some() && enforceable;
            let spawn_err =
                |e: std::io::Error| SupervisorError::spawn_in_folder(&e, Some(worktree));
            let through = holder
                .filter(|_| hold && config.sandbox.is_some())
                .map(|hub| launch_held_confined_adapter(agent, &config, hub));
            let adapter = match through {
                Some(HeldConfinedAdapter::Kept(adapter)) => adapter,
                Some(HeldConfinedAdapter::Here(started)) => started
                    .map_err(spawn_err)
                    .map_err(|e| unless_late(asked, e))?,
                Some(HeldConfinedAdapter::NotTried) | None => {
                    keeper_answers(asked)?;
                    Adapter::spawn(&config).map_err(spawn_err)?
                }
            };
            let confinement = if confined {
                Confinement::Confined
            } else {
                Confinement::Unconfined
            };
            (adapter, confinement)
        }
    };
    // An agent may start its mesh server while its session opens, and answer only once that server has (opencode 1.x): the server's
    // connection is judged by this process, not left until the start has ended.
    runs(Some(adapter.pid()));
    let opened = open_session(&adapter, checkout_root, worktree, resume, mesh);
    if opened.is_err() {
        runs(None);
    }
    match opened {
        Ok(_) if moved() => {
            runs(None);
            discard_adapter(adapter, git_config);
            Err(SupervisorError::FolderMoved)
        }
        Ok((session_id, capabilities, replayed)) => Ok((
            adapter,
            session_id,
            capabilities,
            git_config,
            confinement,
            replayed,
        )),
        Err(e) => {
            // t-11732: a start through systemd-run that already ended in failure may be systemd-run failing before it ran the adapter
            // (the user manager went away since the node checked): the scopes are checked again, and later starts run as before until
            // the check says yes, as for a terminal agent. Read with a short wait (t-11854, agent-249's M1): a process closes its pipes
            // before it can be collected, so the session's failure can be seen a moment before its end is; this is the failure path, and
            // only a scoped start waits.
            let failed_at_once = unscoped.is_some()
                && adapter
                    .exit_status(EXITED_AT_ONCE_WAIT)
                    .is_some_and(|status| !status.success());
            // t-11854: checked at once here, where waiting is fine (the start's step without the supervisor's lock), and kept for the
            // next starts. When the scopes no longer work this start is tried once more outside a scope, now, rather than failing the
            // person's start; only once, as the second start has no scope to leave. When they work, the failure was the adapter's.
            if failed_at_once {
                crate::log_line!(
                    "agent {} ended at once in its own scope; checking the user manager again",
                    agent.as_str()
                );
            }
            if let Some(unscoped) = unscoped.filter(|_| failed_at_once && !scopes_now()) {
                crate::log_line!("agent {} starts again outside a scope", agent.as_str());
                // Ended and collected here, before the second start, rather than on a thread as `discard_adapter` does: its process has
                // already ended (its status was read above), so the drop does not wait on it (`kill_and_reap` kills an ended tree; a held
                // one's status is already there, so the holder's wait is skipped, and the reader a lingering descendant may keep open is
                // never waited for). A held adapter is then collected in the holder, which forgets it, so the second start under the same
                // agent id is not refused as one it still has (and if it were, `launch_held_adapter` ends that one and starts again).
                end_processes(&processes_below(&adapter));
                drop(adapter);
                return launch_adapter_with(start, unscoped, None, git_config);
            }
            // t-606: an agent nobody signed in; what the bridge said of its sign-in methods (`auth/required`) came before the refusal.
            let e = match e {
                SupervisorError::Adapter {
                    code: "agent.sign_in_required",
                    params,
                } => match adapter.poll().into_iter().find_map(|ev| match ev {
                    AdapterEvent::AuthRequired { methods } => Some(methods),
                    _ => None,
                }) {
                    // T16: a confined agent that cannot open a browser keeps only its terminal methods; with none, the start is
                    // refused as `agent.sign_in_confined` (F2460: a code of its own, which an older window shows as a start that
                    // failed rather than waiting for a card) and nothing is kept for a sign-in that could not finish.
                    Some(methods) => match crate::sign_ins::plan(
                        methods,
                        confinement == Confinement::Confined,
                        agora_platform::CONFINED_OPENS_URLS,
                    ) {
                        crate::sign_ins::Plan::Keep(methods) => SupervisorError::SignInRequired {
                            agent: agent.clone(),
                            params,
                            methods,
                        },
                        crate::sign_ins::Plan::Confined => SupervisorError::Adapter {
                            code: "agent.sign_in_confined",
                            params: confined_sign_in(params),
                        },
                    },
                    None => SupervisorError::Adapter {
                        code: "agent.sign_in_required",
                        params,
                    },
                },
                e => e,
            };
            discard_adapter(adapter, git_config);
            Err(e)
        }
    }
}

/// t-11732: `cfg`'s program and arguments behind `systemd-run --user --scope` in a unit named for `agent`
/// ([`agora_platform::in_own_scope`]), with what that helper needs of the node's environment to reach the user's manager (the adapter's
/// own environment is a clean one: [`agora_platform::own_scope_env`]). Unchanged where there is no such scope, for a program whose path
/// is not UTF-8, and for an adapter whose own environment sets one of [`agora_platform::OWN_SCOPE_VARIABLES`]; whether it was put in
/// one.
pub(super) fn in_own_scope(agent: &AgentId, cfg: &mut AdapterConfig) -> bool {
    // t-11894: an adapter whose own environment (its manifest's, its secrets) already names the way to the user's manager is not put
    // in a scope. Whether that way reaches the manager is not known: the node's check of the scopes uses its own, so a start that
    // failed there would be taken for the adapter's own failure, and that agent would fail at every start.
    if cfg
        .env
        .iter()
        .any(|(k, _)| agora_platform::OWN_SCOPE_VARIABLES.contains(&k.as_str()))
    {
        return false;
    }
    let Some(program) = cfg.program.to_str() else {
        return false;
    };
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut argv = vec![program.to_string()];
    argv.extend(cfg.args.iter().cloned());
    let argv = agora_platform::in_own_scope(
        argv,
        &super::lifecycle::own_scope_name(agent.as_str(), nanos),
    );
    if !argv
        .first()
        .is_some_and(|p| agora_platform::is_scope_helper(p))
    {
        return false;
    }
    let mut argv = argv.into_iter();
    if let Some(helper) = argv.next() {
        cfg.program = helper.into();
    }
    cfg.args = argv.collect();
    for (name, value) in agora_platform::own_scope_env() {
        if !cfg.env.iter().any(|(k, _)| *k == name) {
            cfg.env.push((name, value));
        }
    }
    true
}

/// F2460: the parameters of `agent.sign_in_confined`: only the methods the agent offers (no `how`, and no command: none of them can run
/// there).
fn confined_sign_in(params: Vec<(&'static str, String)>) -> Vec<(&'static str, String)> {
    params
        .into_iter()
        .filter(|(k, _)| *k == "methods")
        .collect()
}

/// ADR-0202 decision 1: the refusal of a start through `hub` while its holder owes an answer.
pub(super) fn keeper_answers(hub: Option<&Arc<HolderHub>>) -> Result<(), SupervisorError> {
    match hub.and_then(|h| h.late()) {
        Some(late) => Err(SupervisorError::KeeperLate(late)),
        None => Ok(()),
    }
}

/// Before `agent` starts, wherever that is ([`HolderHub::make_free`]).
pub(super) fn no_copy_in_a_keeper(
    hub: Option<&Arc<HolderHub>>,
    agent: &AgentId,
) -> Result<(), SupervisorError> {
    use crate::holder::NotFree;
    match hub.map_or(Ok(()), |h| h.make_free(agent.as_str())) {
        Ok(()) => Ok(()),
        Err(NotFree::Late(late)) => Err(SupervisorError::KeeperLate(late)),
        Err(NotFree::Refused) => Err(SupervisorError::Spawn("holder kept the agent".into())),
    }
}

/// The reason of a start that failed with `e`: the holder that became late meanwhile, where `e` has no reason of its own.
pub(super) fn unless_late(hub: Option<&Arc<HolderHub>>, e: SupervisorError) -> SupervisorError {
    match &e {
        SupervisorError::Spawn(_) => keeper_answers(hub).err().unwrap_or(e),
        _ => e,
    }
}

/// ADR-0160 Amendment A (t-6584 step 6): what [`launch_held_confined_adapter`] did.
pub(super) enum HeldConfinedAdapter {
    /// The holder runs it, checked and kept, attached through the holder.
    Kept(Adapter),
    /// The holder could not (`NotHere`), and the node started it in the same start; or the start failed (never a second one).
    Here(std::io::Result<Adapter>),
    /// Not asked: a holder below link version 7, an id the link cannot carry, a node that does not start through the step.
    NotTried,
}

/// ADR-0160 Amendment A (t-6584 step 6): a confined adapter's start that asks `hub`'s holder to run its start step on pipes, as
/// [`super::Supervisor::launch_held_confined`] does for a terminal. The holder keeps it once the node checked it
/// ([`HeldConfinedAdapter::Kept`]); a holder that cannot (`NotHere`) has the node start it in the same start, with the same
/// [`agora_platform::PipedStart`] ([`Adapter::spawn_through_holder`]). A start the holder ran that the node does not keep (its step
/// refused, the check failed, the link failed, it could not be read) is ended there (`Stop` and `Release`), and its start fails.
pub(super) fn launch_held_confined_adapter(
    agent: &AgentId,
    cfg: &AdapterConfig,
    hub: &Arc<HolderHub>,
) -> HeldConfinedAdapter {
    if !crate::holder_link::agent_id_fits(agent.as_str()) {
        return HeldConfinedAdapter::NotTried;
    }
    let Some(session) = hub.session() else {
        return HeldConfinedAdapter::NotTried;
    };
    // Only a holder that runs the confining step starts a confined adapter (Linux): a macOS holder starts terminal agents only.
    if !session.runs_step() {
        return HeldConfinedAdapter::NotTried;
    }
    let id = agent.as_str();
    let mut asked = false;
    let mut spawned = None;
    let mut link_failed = false;
    let started = {
        let mut retried = false;
        let mut ask = |beside: &[&agora_platform::TerminalHandle]| -> std::io::Result<agora_platform::HeldSpawn> {
            asked = true;
            loop {
                match session.start_step_pipes(id, beside) {
                    Ok(pid) => {
                        spawned = Some(pid);
                        return Ok(agora_platform::HeldSpawn::Spawned(pid));
                    }
                    Err(LinkError::Refused(HolderRefusal::NotHere, _)) => {
                        return Ok(agora_platform::HeldSpawn::NotHere)
                    }
                    // An earlier run of this id is still in the holder: ended, and asked once more only after its `Stop` and `Release`
                    // were answered, so two copies never run.
                    Err(LinkError::Refused(HolderRefusal::AgentExists, _)) if !retried => {
                        retried = true;
                        // agent-246 (t-6584 step 6): an end that failed leaves the earlier run unresolved: no second start, and the same
                        // reconciliation below as for an answer that was lost (a broken session is left to the new one).
                        if let Err(e) = session.end_starting(id) {
                            link_failed = true;
                            return Err(std::io::Error::other(e.to_string()));
                        }
                    }
                    // `Failed` (its spawn failed: never a second start), `BadRequest` and the rest: the start fails.
                    Err(LinkError::Refused(code, _)) => {
                        return Err(std::io::Error::other(format!(
                            "the holder refused the confined start: {code:?}"
                        )))
                    }
                    // The frame may have reached it: whatever it started is ended below.
                    Err(e) => {
                        link_failed = true;
                        return Err(std::io::Error::other(e.to_string()));
                    }
                }
            }
        };
        Adapter::spawn_through_holder(cfg, &mut ask)
    };
    // As for a terminal (`launch_held_confined`): a live session is asked to end it first; one that broke leaves it to the new session,
    // which ends what it kept that this node no longer tracks.
    let end = || {
        if !session.gone() && session.end_starting(id).is_ok() {
            return;
        }
        if session.gone() {
            hub.reopen(&session);
        }
    };
    let failed = |why: &str| HeldConfinedAdapter::Here(Err(std::io::Error::other(why.to_string())));
    match started {
        Err(e) if !asked && e.kind() == std::io::ErrorKind::Unsupported => {
            HeldConfinedAdapter::NotTried
        }
        Err(e) => {
            if spawned.is_some() || link_failed {
                end();
            }
            HeldConfinedAdapter::Here(Err(e))
        }
        Ok(agora_adapters::host::ConfinedSpawn::Here(adapter)) => {
            HeldConfinedAdapter::Here(Ok(adapter))
        }
        Ok(agora_adapters::host::ConfinedSpawn::Held(pid)) => {
            // The process the holder answered for, checked before anything trusts it: its parent is this holder, `NoNewPrivs` is set,
            // and it is the same process throughout (its start time). An adapter gets no namespaces of its own.
            if spawned != Some(pid) || !agora_platform::confined_as_planned(pid, session.pid, false)
            {
                end();
                return failed("the adapter the holder started is not confined as planned");
            }
            if session.keep_pipes(id).is_err() {
                end();
                return failed("the holder did not keep the confined adapter");
            }
            let io = session.pipe_io(id, Vec::new(), 0, pid);
            match Adapter::attach_held(io, Vec::new()) {
                Ok(adapter) => HeldConfinedAdapter::Kept(adapter),
                Err(_) => {
                    end();
                    failed("the confined adapter's pipes could not be read")
                }
            }
        }
    }
}

/// ADR-0093: starts `cfg` through the holder, on pipes. `None` means "not through the holder": the caller runs it itself (a confined
/// adapter, no holder or an older one, a program or id the holder refuses, an id longer than the link carries, a variable that is not
/// text). The environment is complete (the holder passes nothing of its own).
/// A start in a scope of its own that fails sooner than this may have been systemd-run failing (see `tick_agent`).
pub(super) const SCOPED_FAILS_AT_ONCE: Duration = Duration::from_secs(2);

pub(super) fn launch_held_adapter(
    agent: &AgentId,
    cfg: &AdapterConfig,
    holder: Option<&Arc<HolderHub>>,
) -> Option<Result<Adapter, SupervisorError>> {
    let hub = holder?;
    if cfg.sandbox.is_some() || !crate::holder_link::agent_id_fits(agent.as_str()) {
        return None;
    }
    let cwd = cfg.cwd.as_ref()?.to_str()?.to_string();
    let env = Adapter::held_env(cfg)?;
    let mut argv = vec![cfg.program.to_str()?.to_string()];
    argv.extend(cfg.args.iter().cloned());
    let request = crate::holder::StartPipeRequest {
        agent: agent.as_str().to_string(),
        argv,
        cwd: Some(cwd),
        env,
    };
    // A second try with a fresh session: the holder may have ended between the check and the start (it ends with its last agent).
    for _ in 0..2 {
        let session = hub.session()?;
        // A holder without pipe agents (link version 1) is refused at its hello since t-6783, so a session always has them; kept as
        // a guard.
        if !session.pipes {
            return None;
        }
        let pid = match session.start_pipe(&request) {
            Ok(pid) => pid,
            // It does not know how to start this (a program that is not there) or keeps all the agents it can (`MAX_HELD_AGENTS`,
            // #983): the node's own start runs it or says why.
            Err(LinkError::Refused(HolderRefusal::Failed, _)) => return None,
            // An earlier run of this agent is still in the holder (its end was not collected): it is ended, then started again.
            Err(LinkError::Refused(HolderRefusal::AgentExists, _)) => {
                if session.end_agent(agent.as_str()).is_ok() {
                    continue;
                }
                return None;
            }
            Err(LinkError::Refused(..)) => continue,
            // The link failed: the holder may have started it all the same. Ask before anything else is done: one it has is ended and
            // only then is another start made, so two copies never run; when that cannot be settled the start fails, unless the holder
            // itself is gone.
            Err(e) => {
                if session.end_agent(agent.as_str()).is_ok() || session.ended_after(&e) {
                    continue;
                }
                return Some(Err(SupervisorError::Spawn("holder link failed".into())));
            }
        };
        let io = session.pipe_io(agent.as_str(), Vec::new(), 0, pid);
        return match Adapter::attach_held(io, Vec::new()) {
            Ok(adapter) => Some(Ok(adapter)),
            Err(_) => {
                // It runs in the holder but the node cannot read it: ended, and the node runs it itself.
                let _ = session.stop(agent.as_str(), true);
                None
            }
        };
    }
    None
}

/// Every process found below the adapter now, by its identity (ADR-0060; Unix and Windows, where a process's identity is read; elsewhere
/// none, and the adapter alone is ended). One read of the system's process table, nothing waited for.
pub(super) fn processes_below(adapter: &Adapter) -> Vec<agora_platform::ProcessIdentity> {
    agora_platform::process_tree(adapter.pid())
        .unwrap_or_default()
        .iter()
        .skip(1)
        .filter_map(|p| agora_platform::process_identity(p.pid).ok())
        .collect()
}

/// Ends each process of `below`, only while it is still the process found (its identity carries its start time, so a pid given to
/// another process meanwhile is left alone); one the adapter's exit reparented in between is still ended. Nothing is waited for.
pub(super) fn end_processes(below: &[agora_platform::ProcessIdentity]) {
    for p in below {
        let _ = agora_platform::kill_process_if_same(p);
    }
}

/// F2590: ends a kept adapter as a stop does, with what it started, as a terminal agent's stop ends its process group: `shutdown` is
/// asked for (up to `grace`), the processes below it are read again, every process of `before` (read by the caller before it asked the
/// session to stop: an adapter that ends meanwhile leaves its children out of its tree) and of that second read is ended, and only
/// then is the adapter killed and collected, as in [`discard_adapter`] (a process below it can hold its output open). A process
/// started after the second read whose parent has ended is not found (the residual).
pub(super) fn end_adapter(
    adapter: Adapter,
    mut before: Vec<agora_platform::ProcessIdentity>,
    grace: Duration,
) {
    let _ = adapter.call("shutdown", serde_json::Value::Null, grace);
    before.extend(processes_below(&adapter));
    end_processes(&before);
    drop(adapter);
}

/// Ends an adapter that is not kept (its start failed or was refused after the process began): the processes below it first, then the
/// adapter itself, whose last wait (for its output to close) runs on a thread of its own. A process below it that outlived the kill
/// would keep that output open, and the caller (which holds the supervisor) must not wait for it (Codex review of F1023).
///
/// #933: its launch's Git file (`git_config`) is removed only once the adapter is ended and collected, on that same thread.
pub(super) fn discard_adapter(adapter: Adapter, git_config: Option<crate::gitconfig::LaunchFile>) {
    let below = processes_below(&adapter);
    end_processes(&below);
    // When no thread can be started the adapter is ended here, as before.
    let _ = std::thread::Builder::new()
        .name("agora-adapter-end".into())
        .spawn(move || {
            drop(adapter);
            drop(git_config);
        });
}

/// The adapter's `initialize` and its session's start (or resume): the session id, the capabilities it declared and, for a resume,
/// everything the adapter said before it answered the session's start. Review of #1103 (B1): an agent that loads its session replays
/// the conversation then (ACP `session/load`, passed on by the bridge as chat), and the adapter's reader hands every line on in order,
/// so all of that is waiting in its events when the answer is in. The tick reads them first and reports their chat items as one
/// [`SupervisorEvent::ReplayedChat`], for the node to keep only when its transcript does not already hold the conversation.
pub(super) fn open_session(
    adapter: &Adapter,
    checkout_root: &Path,
    worktree: &Path,
    resume: Option<&str>,
    mesh: Option<&agora_adapters::inject::Endpoint>,
) -> Result<(String, Vec<String>, Vec<AdapterEvent>), SupervisorError> {
    // A real agent can be slow to answer: opencode 2.x took 2 to 5 s to initialize and 9.5 to 12 s to open a session (seen on Windows), so
    // the old 10 s ended such a start as a bare `internal` error.
    const INIT: Duration = Duration::from_secs(30);
    const SESSION: Duration = Duration::from_secs(60);
    let init = adapter
        // t-606: the bridge says how an agent nobody signed in signs in (`auth/required`) to a node that keeps pending sign-ins.
        .initialize(
            &["chat", "chat.rich", crate::sign_ins::CAPABILITY],
            "en",
            INIT,
        )
        .map_err(adapter_error)?;
    // The agent's own mesh server, described as for a terminal agent (`inject`): `agora mesh stdio --socket <its socket>`.
    let servers: Vec<McpServer> = mesh
        .map(|m| McpServer {
            name: "agora-mesh".into(),
            command: m.command.to_string_lossy().into_owned(),
            args: vec![
                "mesh".into(),
                "stdio".into(),
                "--socket".into(),
                m.socket.to_string_lossy().into_owned(),
            ],
        })
        .into_iter()
        .collect();
    let session_id = adapter
        .start_session_with(
            &checkout_root.to_string_lossy(),
            &worktree.to_string_lossy(),
            resume,
            &servers,
            SESSION,
        )
        .map_err(adapter_error)?;
    let replayed = if resume.is_some() {
        adapter.poll()
    } else {
        Vec::new()
    };
    Ok((session_id, init.capabilities, replayed))
}

/// The agent's own mesh socket joins the unix sockets a confined agent may reach (#475, ADR-0083): it lies in a folder of the node's,
/// which is closed to every agent but this one's socket. Other agents' sockets and the node's are not added.
/// t-12834: one in a folder of its own is given as that folder, so the socket a later node binds there is given too.
pub(super) fn own_socket(profile: &mut agora_platform::Sandbox, socket: Option<&Path>) {
    profile
        .sockets
        .extend(socket.map(|s| crate::agent_socket::granted(s).to_path_buf()));
}

/// After an adapter died on its own: wait out the backoff and try again, or give up for good. `last` is how its process ended, when
/// the node could read it (`None` for a restart that could not start).
///
/// #902 (RM-13): giving up ends the agent: it is reported as exited ([`gave_up_status`]) before [`SupervisorEvent::GaveUp`], as a
/// terminal agent's last crash is, so a window shows it ended with an error and takes no more prompts instead of keeping it unknown.
pub(super) fn schedule_adapter_restart(
    id: &AgentId,
    e: &mut AdapterEntry,
    now: Instant,
    policy: &RestartPolicy,
    last: Option<ExitStatus>,
    events: &mut Vec<SupervisorEvent>,
) {
    if e.restarts < policy.max_restarts {
        let after = policy.delay(e.restarts);
        e.restart_at = Some(now + after);
        events.push(SupervisorEvent::Restarting {
            agent: id.clone(),
            attempt: e.restarts + 1,
            after,
        });
    } else {
        let (status, known) = gave_up_status(last);
        events.push(SupervisorEvent::Exited {
            agent: id.clone(),
            status,
        });
        events.push(SupervisorEvent::GaveUp {
            agent: id.clone(),
            exit_code: known,
        });
    }
}

/// #902: the end reported for an adapter the node gave up on, and the exit code it may say (`None`: not known). An adapter that ended by
/// itself with status 0 is finished and never given up on (t-6430), so this end is always a failure and must read as one wherever an end
/// is shown, whatever ended the last process:
/// - its own non-zero exit code is kept;
/// - a signal is reported as an exit code the way a shell reports it, 128 + the signal (SIGKILL 137), because a window reads only some
///   signals (a crash) as a failure and the others (a stop) as a plain end; this mapping is only for an agent the node gave up on, so an
///   agent a person ends keeps being shown as before;
/// - exit code 1 goes on the wire when the status is not known or was 0 (so it is never a success), and is not said as its exit code.
pub(super) fn gave_up_status(last: Option<ExitStatus>) -> (ExitStatus, Option<i32>) {
    let code = match last {
        Some(ExitStatus {
            signal: Some(sig), ..
        }) => Some(sig.saturating_add(128)),
        Some(ExitStatus { code: Some(c), .. }) if c != 0 => Some(c),
        _ => None,
    };
    (
        ExitStatus {
            code: Some(code.unwrap_or(1)),
            signal: None,
        },
        code,
    )
}

/// Where a state the supervisor applies came from. It decides both its precedence ([`Agent::observe`]: anything but the screen
/// outranks the screen) and the `reported` flag it is told with ([`SupervisorEvent::StateChanged`], `AgentStateChanged.reported`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    /// Read from the terminal's screen.
    Screen,
    /// The agent itself said it: [`Supervisor::report_state`], its ACP bridge, its adapter.
    Agent,
    /// The node's own fact about the process (a stop, an end, a crash): it outranks the screen as a report does, but the agent did not
    /// say it.
    Node,
    /// ADR-0118: a terminal agent's hook report ([`Supervisor::report_hook`]): applied at once, corrected by the screen.
    Hook,
}

/// Whether the state the ledger last saw a held adapter agent in, put back when it is taken up, was the adapter's own report. The
/// ledger keeps no source, but only the adapter sets the state of a running adapter agent: the node's own facts (a stop, an end, a
/// crash) end it, and its start and restarts leave `Unknown`. So a state other than `Unknown` is one it reported (and an `Unknown` is
/// never said to be, as [`apply_state`] never keeps one so after a fact of the node's own).
pub(super) fn held_state_reported(state: AgentState) -> bool {
    state != AgentState::Unknown
}

/// [`apply_state`] for a terminal agent.
/// ADR-0095: whether a kind's screen rules can say the agent is between turns: a rule that says idle or done, or (ADR-0117) a hold
/// rule, whose screen must never be taken for "no detection at all" (a held prompt would then be pasted into the view it holds).
pub(super) fn detects_rest(manifest: &Manifest) -> bool {
    manifest.rules.iter().any(|r| {
        matches!(
            r.state,
            agora_adapters::manifest::RuleState::Idle
                | agora_adapters::manifest::RuleState::Done
                | agora_adapters::manifest::RuleState::Hold
        )
    })
}

pub(super) fn set_state(
    entry: &mut Entry,
    state: AgentState,
    origin: Origin,
    events: &mut Vec<SupervisorEvent>,
) -> bool {
    // ADR-0117: a node fact or the agent's own report leaves nothing of the screen's timing gate waiting.
    if origin != Origin::Screen {
        entry.gate.clear();
    }
    let changed = apply_state(
        &mut entry.agent,
        &mut entry.state_reported,
        state,
        origin,
        events,
    );
    // ADR-0161 Amendment B: whatever ends the work ends what was said of its calls.
    if entry.agent.state() != AgentState::Working {
        entry.calls.clear();
    }
    changed
}

/// Applies `state` from `origin` to `agent`, whose current state it reported itself when `reported`. A [`SupervisorEvent::StateChanged`]
/// says so when the state or where it came from changed: the agent's own report of the state the screen already showed is news too.
/// A screen reading never changes where the state came from: either it is taken (the state was not the agent's own) or it is not. A
/// fact of the node's own that leaves the state as it was (a stop of an agent that said it was done) changes nothing either: the state
/// is still the agent's word, and a second `Done` or `Blocked` would be news to the hub's notifications. Except for `Unknown` (never a
/// notification): an agent that said it did not know and then crashed or was given up on is not left showing its own word for an
/// ended process. Returns whether the state changed.
pub(super) fn apply_state(
    agent: &mut Agent,
    reported: &mut bool,
    state: AgentState,
    origin: Origin,
    events: &mut Vec<SupervisorEvent>,
) -> bool {
    let source = match origin {
        Origin::Screen => StateSource::Screen,
        Origin::Hook => StateSource::Hook,
        Origin::Agent | Origin::Node => StateSource::Reported,
    };
    let changed = agent.observe_at(state, source, hook_clock_ms());
    let now = match origin {
        Origin::Agent => true,
        // ADR-0118 decision 5: a hook report of the state the agent is in sends nothing and leaves the flag as it was.
        Origin::Hook if changed => true,
        // A screen reading that took over from a hook is the screen's.
        Origin::Screen if changed => false,
        Origin::Node if changed || state == AgentState::Unknown => false,
        Origin::Screen | Origin::Node | Origin::Hook => *reported,
    };
    if changed || now != *reported {
        *reported = now;
        events.push(SupervisorEvent::StateChanged {
            agent: agent.id.clone(),
            state: agent.state(),
            reported: now,
        });
    }
    changed
}

/// The private temporary folder an agent in `worktree` that runs under `sandbox` is given, where it is granted one: a terminal agent's
/// launch, an adapter's ([`adapter_config`]) and its jobs' recipe (ADR-0197) all take it from here.
pub(crate) fn launch_temp(
    sandbox: Option<&agora_platform::Sandbox>,
    worktree: &Path,
) -> Option<String> {
    crate::sandbox::granted_temp(sandbox?, worktree).map(|temp| temp.display().to_string())
}

/// One line for the log at each confined start that gets no private temp folder where the platform gives one: the agent then works in the
/// node's own, if it may. `agora doctor` says it too where there is no place for one (`private-temp-missing`).
pub(super) fn log_missing_temp(confined: bool, temp: Option<&str>, worktree: &Path) {
    if confined && agora_platform::PRIVATE_TEMP && temp.is_none() {
        crate::log_line!(
            "sandbox: no private temp folder for the agent in {}: other confined agents may open the one it uses",
            worktree.display()
        );
    }
}

/// The adapter's process as the node starts it for an agent in `worktree` (`launch_adapter`), and for a sign-in of its kind (t-606):
/// the driver's command (a registry kind's package runner in its own folder, `runner`, behind the ACP bridge only), the manifest's
/// variables with the kind's secrets (`credentials`), its own mesh socket reachable when confined, and a private temporary folder.
pub(super) fn adapter_config(
    spec: &agora_adapters::manifest::AdapterSpec,
    worktree: &Path,
    mut sandbox: Option<agora_platform::Sandbox>,
    mesh: Option<&agora_adapters::inject::Endpoint>,
    credentials: Vec<(String, String)>,
    runner: Option<&Path>,
) -> Result<AdapterConfig, SupervisorError> {
    let (program, args) = spec
        .command
        .split_first()
        .ok_or_else(|| SupervisorError::Spawn("empty adapter command".into()))?;
    let mut args = args.to_vec();
    // #1150: a registry kind's package runner starts in its own empty folder (`Supervisor::runner_folder`), never in the worktree;
    // the bridge stays in the worktree and tells the agent its session's folder. Only the ACP bridge can do that: a registry kind
    // whose runner is its own adapter command (the conversion never writes one) is not started.
    if let Some(dir) = runner {
        let dir_text = dir
            .to_str()
            .ok_or_else(|| SupervisorError::Spawn("package runner folder is not UTF-8".into()))?;
        if Path::new(program) != bridge_program()
            || args.first().map(String::as_str) != Some("acp-bridge")
        {
            return Err(SupervisorError::Spawn(
                "a package runner of a registry kind runs only behind the ACP bridge".into(),
            ));
        }
        args.splice(
            1..1,
            [
                agora_adapters::acp::RUNNER_CWD_FLAG.to_string(),
                dir_text.to_string(),
            ],
        );
        // Confined: the folder is opened as the worktree is (on macOS it lies below the node's closed home, `reopen`). It is a write
        // below the node's data folder, which `first_protected_reachable` refuses for anything but a folder like this one below the
        // runner root, so the grant holds wherever the check runs.
        if let Some(profile) = &mut sandbox {
            profile.write.push(dir.to_path_buf());
            profile.reopen.push(dir.to_path_buf());
        }
    }
    let mut env: Vec<(String, String)> = spec
        .env
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    // ADR-0084: the secrets listed for this kind (the adapter's environment is otherwise clean, so no other kind's reach it).
    env.retain(|(k, _)| !credentials.iter().any(|(n, _)| n == k));
    env.extend(credentials);
    // The agent's mesh server runs below the adapter, inside its confinement: offline, it may reach its own mesh socket and no other.
    if let Some(profile) = &mut sandbox {
        own_socket(profile, mesh.map(|m| m.socket.as_path()));
    }
    // A confined adapter works in its own private temporary folder, as a confined terminal agent does.
    let temp = launch_temp(sandbox.as_ref(), worktree);
    log_missing_temp(sandbox.is_some(), temp.as_deref(), worktree);
    if let Some(temp) = temp {
        env.push(("TMPDIR".into(), temp.clone()));
        env.push(("TEMP".into(), temp.clone()));
        env.push(("TMP".into(), temp));
    }
    Ok(AdapterConfig {
        program: program.into(),
        args,
        env,
        cwd: Some(worktree.to_path_buf()),
        sandbox,
    })
}

#[cfg(test)]
mod tests {
    /// F2460: a confined agent with no sign-in method it can run is refused as `agent.sign_in_confined`, naming the methods the agent
    /// offers and nothing else; protocol-side it is that code with only `methods`.
    #[test]
    fn a_confined_sign_in_refusal_has_its_own_code_and_names_only_the_methods() {
        let p = super::confined_sign_in(vec![
            ("methods", "Browser, API key".into()),
            ("how", "agent".into()),
            ("command", "fake --login".into()),
        ]);
        assert_eq!(p, vec![("methods", "Browser, API key".to_string())]);
        let e = super::SupervisorError::Adapter {
            code: "agent.sign_in_confined",
            params: p,
        }
        .to_protocol();
        assert_eq!(e.code, agora_protocol::ErrorCode::AgentSignInConfined);
        assert_eq!(e.code.as_str(), "agent.sign_in_confined");
        assert_eq!(e.params.len(), 1);
    }
}
