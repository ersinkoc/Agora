//! Free helpers of the supervisor: ids, bounds, errors, first reports, worktree writes and hook report tokens.

use super::*;

/// ADR-0060: when the node itself runs inside a Claude Code session (started from one, or from a terminal one opened), it inherits that
/// session's markers (`CLAUDECODE`, `CLAUDE_CODE_CHILD_SESSION`, other `CLAUDE_CODE_*`). An agent started with them takes itself for a
/// child session and Claude Code then saves no transcript, so its session can never be resumed (seen on Claude Code 2.1.319: "Transcript
/// saving is off — inherited CLAUDE_CODE_CHILD_SESSION marker"). Only then are they left out of every terminal agent's environment; a
/// node started normally passes `CLAUDE_CODE_*` settings the user made (`CLAUDE_CODE_USE_BEDROCK`, ...) on as before.
pub(crate) fn inherited_session_markers(
    names: impl Iterator<Item = std::ffi::OsString>,
) -> Vec<String> {
    let inside = names
        .filter_map(|n| n.into_string().ok())
        .any(|n| n == "CLAUDECODE" || n == "CLAUDE_CODE_CHILD_SESSION");
    if inside {
        vec!["CLAUDECODE".into(), "CLAUDE_CODE_*".into()]
    } else {
        Vec::new()
    }
}

/// ADR-0109: local runs end with their node and can use a random identity. A held run can be
/// recovered from its process birth identity, which the same surviving process reports after
/// take-up. A held process whose birth cannot be checked gets no durable handoff identity.
pub(super) fn process_run_id(pid: u32, held: bool) -> Option<[u8; 16]> {
    if held {
        return held_run_of(&agora_platform::process_identity(pid).ok()?);
    }
    let mut id = [0; 16];
    getrandom::getrandom(&mut id).ok()?;
    Some(id)
}

/// ADR-0109: the run of a held process, derived from its birth identity (pid, start time, boot). t-9709: what a held adapter's
/// session is bound to, checked against the process the holder reports at a take-up.
pub(crate) fn held_run_of(process: &agora_platform::ProcessIdentity) -> Option<[u8; 16]> {
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    digest.update(b"agora-task-handoff-run-v1\0");
    digest.update(&process.pid.to_le_bytes());
    digest.update(&process.started.to_le_bytes());
    digest.update(process.boot.as_bytes());
    digest.finish().as_ref()[..16].try_into().ok()
}

/// A random version 4 UUID, lower-case.
pub(super) fn new_session_id() -> Result<String, getrandom::Error> {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b)?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
}

/// The program that runs `acp-bridge` for ACP agents: this node's own binary (`agora`), unless `AGORA_ACP_BRIDGE` names another
/// (tests, packaging).
pub(super) fn bridge_program() -> PathBuf {
    std::env::var_os("AGORA_ACP_BRIDGE")
        .map(PathBuf::from)
        .or_else(|| agora_platform::own_program().ok())
        .unwrap_or_else(|| PathBuf::from("agora"))
}

/// The kind's driver ([`Manifest::driver`]) with the agent's own program resolved as a terminal agent's is (#1262): when neither
/// `agora agent install` nor the node's `PATH` has it, the copy in one of the kind's install folders. The adapter's command is the
/// program itself; an ACP bridge's is `<agora> acp-bridge -- <program> ...`.
pub(super) fn driver_of(
    m: &agora_adapters::manifest::Manifest,
    node_paths: &[PathBuf],
) -> Option<agora_adapters::manifest::AdapterSpec> {
    let mut spec = m.driver(&bridge_program())?;
    // The agent's own program: an adapter's first word, or the first after the bridge's `--` (its flags stand before it).
    let at = if m.adapter.is_some() {
        0
    } else {
        spec.command.iter().position(|a| a == "--")? + 1
    };
    let dirs = crate::manifests::install_dirs(m, node_paths);
    if let Some(program) = spec.command.get_mut(at).filter(|_| !dirs.is_empty()) {
        if crate::doctor::locate_in(&agora_adapters::package::agora_home(), program).is_none() {
            *program = crate::doctor::start_program_with(
                &agora_adapters::package::agora_home(),
                program,
                &dirs,
            );
        }
    }
    Some(spec)
}

/// The most modes or models kept per agent, and the longest id, name and description (ADR-0058). Adapters are untrusted: an option
/// with a longer id is dropped (a cut id would name another option), longer text is cut.
pub(super) const OPTIONS_MAX: usize = 200;
pub(super) const OPTION_ID_MAX: usize = 200;
pub(super) const OPTION_NAME_MAX: usize = 200;
pub(super) const OPTION_DESCRIPTION_MAX: usize = 500;
/// The longest parameter value of an adapter's reason passed on in an error (the bridge's stderr tail is at most about 400 bytes).
pub(super) const REASON_PARAM_MAX: usize = 600;

/// G006 (t-575): `s` with its control characters but a line break and a tab (C0, the carriage return included, DEL, C1 and so ESC) as
/// U+FFFD, as the catalog renders a value: an adapter's words are text wherever they go.
pub(super) fn as_text(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_control() && c != '\n' && c != '\t' {
                char::REPLACEMENT_CHARACTER
            } else {
                c
            }
        })
        .collect()
}

pub(super) fn clip(s: &str, max: usize) -> String {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

/// ADR-0093 decision 3 and ADR-0104 decision 1: what a node taking up a held adapter reads from the lines the earlier node had already
/// been given (`seen`), in one pass. The requests still waiting on the person are returned, to be asked again. The newest
/// `session/options`, `session/config` and `session/commands` of the recorded session replace the kept file's copy of that kind (a kind
/// with no report there keeps the file's). Only the adapter's own reports set these, and each replaces the last, so the newest one the
/// holder still has is at least as new as the file's, which misses one the earlier node read and did not record before it stopped
/// (#1080). They are bounded and judged afterwards, with the rest of `reattach`, as a report is.
pub(super) fn newest_reported(reattach: &mut Reattach, seen: &[Vec<u8>]) -> Vec<AdapterEvent> {
    let replay = agora_adapters::host::replay(seen, &reattach.session_id);
    if let Some(options) = replay.options {
        reattach.options = options;
    }
    if let Some(config) = replay.config {
        reattach.config = config;
    }
    if let Some(commands) = replay.commands {
        reattach.commands = commands;
    }
    if let Some(state) = replay.state {
        reattach.state = Some(state);
    }
    replay.approvals
}

/// ADR-0058: an adapter's report, checked and bounded. A current id that is not in its list is dropped too.
pub(super) fn bounded_options(o: SessionOptions) -> SessionOptions {
    let list = |l: Vec<SessionOption>, modes: bool| -> Vec<SessionOption> {
        let mut seen = std::collections::BTreeSet::new();
        l.into_iter()
            .filter(|o| !o.id.is_empty() && o.id.len() <= OPTION_ID_MAX)
            .filter(|o| seen.insert(o.id.clone()))
            .take(OPTIONS_MAX)
            .map(|o| {
                let name = clip(&o.name, OPTION_NAME_MAX);
                let description = clip(&o.description, OPTION_DESCRIPTION_MAX);
                // The adapter's word and the node's own rule (`perm`): either flags it, neither ever clears the other. A model is
                // flagged only by the strong words (a mode that is not clearly one that asks is flagged too).
                let (category, option) = if modes {
                    (Category::Mode, ("mode", "mode"))
                } else {
                    (Category::Model, ("model", "model"))
                };
                SessionOption {
                    skips_permissions: o.skips_permissions
                        || perm::value_skips(category, option, (&o.id, &name, &description)),
                    name,
                    description,
                    id: o.id,
                }
            })
            .collect()
    };
    let (modes, models) = (list(o.modes, true), list(o.models, false));
    let keep = |id: String, l: &[SessionOption]| {
        if l.iter().any(|o| o.id == id) {
            id
        } else {
            String::new()
        }
    };
    SessionOptions {
        current_mode: keep(o.current_mode, &modes),
        current_model: keep(o.current_model, &models),
        modes,
        models,
    }
}

/// P2-16: the longest a start or resume waits, off the supervisor's lock, for the judgement of the agent's first reports
/// ([`await_first_reports`]). The ACP bridge sends them right after it answers the start. An agent whose reports come later stays
/// being judged: it takes no prompt until they came and were judged.
pub const FIRST_REPORT_WAIT: Duration = Duration::from_secs(2);

/// P2-16 (security review of #1244, F1): which first reports a just-launched adapter is judged by before it can take a prompt, under a
/// policy that refuses skipping for this launch (`policy`, `confinement`): its mode (it declared `set_mode` or `set_model`) and its
/// config options (`config`). Any other policy, or an adapter that declares neither: none. Nothing is read or waited for here: the
/// tick reads the reports as they come and judges them (`poll_adapters`).
pub(super) fn first_awaited(
    capabilities: &[String],
    policy: SkipPermissions,
    confinement: Confinement,
) -> (bool, bool) {
    if policy_refusal(policy, confinement).is_none() {
        return (false, false);
    }
    let has = |c: &str| capabilities.iter().any(|x| x == c);
    (has("set_mode") || has("set_model"), has("config"))
}

/// P2-16: where the judgement of an adapter agent's first reports after its launch stands ([`Supervisor::first_report_state`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirstReport {
    /// Not judged yet: the agent takes no prompt.
    Pending,
    /// Judged and allowed, or nothing to judge (any other policy, an adapter that reports nothing, an agent that ended).
    Done,
    /// Refused: the node stopped the agent (its `kind`, and what it had in use).
    Refused(String, SkipVerdict),
}

/// P2-16 (security review of #1244, F1): waits, never holding the supervisor's lock (`sup` is taken only for a look, every 20 ms),
/// until the tick judged the first reports of the agent just started or resumed as `id`, at most [`FIRST_REPORT_WAIT`]. Refused:
/// `agent.option_forbidden` (`kind`, the mode, model or config option id in use, the policy); the tick has already stopped the agent
/// and killed its process. Allowed, nothing to judge, or the wait ran out: `Ok` (an agent still being judged then takes no prompt
/// until it has been: `adapter.no_answer`, call `session`). The tick and every other agent go on meanwhile.
pub fn await_first_reports(sup: &Mutex<Supervisor>, id: &AgentId) -> Result<(), SupervisorError> {
    let end = Instant::now() + FIRST_REPORT_WAIT;
    loop {
        let state = sup
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .first_report_state(id);
        match state {
            FirstReport::Refused(kind, v) => {
                return Err(SupervisorError::OptionForbidden(kind, v.option, v.policy));
            }
            FirstReport::Pending if Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => return Ok(()),
        }
    }
}

/// P2-16 (ADR-0090): stops an adapter agent whose mode, model or config option in use skips permissions under a policy that refuses
/// it, as [`Supervisor::stop`] does (no restart, `done`, its waiting prompts dropped), and says why ([`SupervisorEvent::SkipRefused`],
/// then [`SupervisorEvent::Stopped`]). It takes no more prompts from here on (`running` is false), and a prompt call already under
/// way is answered with the refusal (`refusal` is set first). Its process is killed at once, without the graceful stop (security
/// review of #1244), on a thread of its own: this runs in the tick, under the supervisor's lock, and a process the holder runs is
/// waited for there. The launch's Git file goes with the process, once it is ended (#933). What it reported is forgotten, so it is
/// not shown acting freely after its end.
pub(super) fn refuse_skipping(
    id: &AgentId,
    e: &mut AdapterEntry,
    verdict: SkipVerdict,
    events: &mut Vec<SupervisorEvent>,
) {
    // Operational log, not UI text.
    crate::log_line!(
        "agent.skip_refused: agent={} policy={} setting={}",
        id.as_str(),
        verdict.policy,
        verdict.setting
    );
    let (policy, setting) = (verdict.policy, verdict.setting);
    let _ = e.refusal.set(verdict);
    e.verdict = None;
    e.awaiting = (false, false);
    e.restart_at = None;
    let already_ended = !e.running;
    e.running = false;
    let adapter = e.adapter.take();
    let git_config = e.git_config.take();
    if let Some(adapter) = adapter {
        // F2590: what it started is ended first, as in `discard_adapter`. Dropping the adapter kills its process and collects it. A
        // thread that cannot be made drops what it was given: the kill is then made here instead.
        end_processes(&processes_below(&adapter));
        let _ = std::thread::Builder::new()
            .name("agora-skip-refused".into())
            .spawn(move || {
                drop(adapter);
                drop(git_config);
            });
    }
    e.options = SessionOptions::default();
    apply_state(
        &mut e.agent,
        &mut e.state_reported,
        AgentState::Done,
        Origin::Node,
        events,
    );
    e.forget_turns(events);
    events.push(SupervisorEvent::SkipRefused {
        agent: id.clone(),
        policy,
        setting,
    });
    events.push(SupervisorEvent::Stopped {
        agent: id.clone(),
        already_ended,
    });
}

/// A prompt as the agent gets it: its images as they are, or, for one that takes none, their paths behind its words. The conversation
/// keeps the words as they were typed: the node's paths stay out of it.
pub(super) fn delivered(
    capabilities: &[String],
    text: String,
    images: Vec<crate::attachments::Image>,
) -> (String, Vec<crate::attachments::Image>) {
    if images.is_empty() || capabilities.iter().any(|c| c == "prompt_images") {
        return (text, images);
    }
    (crate::attachments::with_paths(&text, &images), Vec::new())
}

/// ADR-0090: a queued prompt becomes the turn. The send itself is made on a thread of its own, so a hung adapter cannot stall the tick
/// (which holds the supervisor's lock); its outcome comes back through `sent`, with the turn's generation, and the next poll reports
/// it (once) and, when it failed, goes on with the next prompt.
pub(super) fn begin_send(
    e: &AdapterEntry,
    id: &AgentId,
    next: Next,
    sent: &SentResults,
    wake: Option<Arc<crate::wake::SuperviseWake>>,
    kept: Option<Arc<crate::kept_prompts::KeptPrompts>>,
    events: &mut Vec<SupervisorEvent>,
) {
    let (next, generation) = next;
    // #908: said before the send starts, so the conversation marks where this turn begins ahead of anything the agent answers.
    events.push(SupervisorEvent::PromptSending {
        agent: id.clone(),
        tag: next.tag,
    });
    let caller = e
        .adapter
        .as_ref()
        .filter(|_| e.running)
        .map(Adapter::caller);
    let push = |results: &SentResults,
                wake: Option<&Arc<crate::wake::SuperviseWake>>,
                outcome: SendOutcome| {
        {
            results.lock().unwrap_or_else(|e| e.into_inner()).push((
                id.clone(),
                next.tag,
                outcome,
                generation,
            ));
        }
        if let Some(w) = wake {
            w.notify();
        }
    };
    let Some(caller) = caller else {
        return push(sent, wake.as_ref(), SendOutcome::Refused);
    };
    let call = AdapterCall {
        caller,
        kind: e.agent.kind.clone(),
        session: e.session_id.clone(),
        op: CallOp::Prompt {
            text: next.text.clone(),
            images: next.images,
            from_mesh: false,
        },
        generation,
        epoch: e.rich.epoch,
        refusal: Arc::clone(&e.refusal),
    };
    let (results, wake_bg, agent, tag) = (Arc::clone(sent), wake.clone(), id.clone(), next.tag);
    let spawned = std::thread::Builder::new()
        .name("agora-queued-prompt".into())
        .spawn(move || {
            // t-17018: on this thread, so no tick waits for the disk: marked before its line is written. One that can be marked nowhere is
            // not sent, as the next node could send it again.
            let marked = kept.as_ref().map_or(Ok(()), |k| k.going(&agent, tag));
            let (never, refused) = (std::cell::Cell::new(false), std::cell::Cell::new(false));
            let outcome = match marked.map(|()| call.run_queued(&never, &refused)) {
                Err(e) => {
                    crate::log_line!("prompts: {}: not marked, not sent: {e}", agent.as_str());
                    SendOutcome::Refused
                }
                Ok(Ok(())) => SendOutcome::Sent,
                Ok(Err(e)) => {
                    log_call_failure("prompt", &agent, &e);
                    match e {
                        // B1: only a prompt that was given may be held by the adapter.
                        SupervisorError::NoAnswer {
                            kind,
                            waited_ms,
                            given: true,
                            ..
                        } => SendOutcome::NoAnswer { kind, waited_ms },
                        _ if never.get() => SendOutcome::NotGiven,
                        _ if refused.get() => SendOutcome::Refused,
                        _ => SendOutcome::NotSent,
                    }
                }
            };
            // What was not sent leaves the file where it leaves the conversation.
            if let (Some(k), SendOutcome::Sent | SendOutcome::NoAnswer { .. }) = (&kept, &outcome) {
                k.take_out(&agent, &[tag], true);
            }
            {
                results
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push((agent, tag, outcome, generation));
            }
            if let Some(w) = wake_bg {
                w.notify();
            }
        });
    if spawned.is_err() {
        push(sent, wake.as_ref(), SendOutcome::Refused);
    }
}

/// #1150: one line in the node's log for a call to `agent`'s adapter that failed where nobody is answered with the error (`what`:
/// `prompt` for a queued prompt or a helper's first prompt, `approval refusal` for a request the node refuses on its own). Never the
/// prompt's or the request's text, which may hold secrets: only the cause.
pub(crate) fn log_call_failure(what: &str, agent: &AgentId, e: &SupervisorError) {
    match e {
        SupervisorError::Prompt(cause)
        | SupervisorError::Approval(cause)
        | SupervisorError::AdapterCall(_, cause) => {
            crate::log_line!("agent {what} failed: {}: {cause:?}", agent.as_str())
        }
        SupervisorError::NoAnswer { waited_ms, .. } => crate::log_line!(
            "agent {what} failed: {}: the adapter did not answer in {waited_ms} ms",
            agent.as_str()
        ),
        other => crate::log_line!("agent {what} failed: {}: {other:?}", agent.as_str()),
    }
}

/// ADR-0090: the most config options kept per agent, choices per option, commands, and the longest text of each.
pub(super) const CONFIG_OPTIONS_MAX: usize = 64;
pub(super) const CONFIG_CHOICES_MAX: usize = 64;
pub(super) const COMMANDS_MAX: usize = 100;
pub(super) const COMMAND_NAME_MAX: usize = 100;
pub(super) const COMMAND_HINT_MAX: usize = 200;
pub(super) const CONFIG_CATEGORY_MAX: usize = 40;

/// ADR-0090: an adapter's config options, checked and bounded: at most 64 options of 64 choices, an empty, overlong or repeated id
/// dropped (a cut id would name another option), text cut. `skips_permissions` is the adapter's word or the node's own rule
/// (`perm`): an unknown value of a permission option counts as skipping, so the unknown case is never read as safe and the
/// window asks first.
pub(super) fn bounded_config(options: Vec<ConfigOption>) -> Vec<ConfigOption> {
    let mut seen = std::collections::BTreeSet::new();
    options
        .into_iter()
        .filter(|o| !o.id.is_empty() && o.id.len() <= OPTION_ID_MAX)
        .filter(|o| seen.insert(o.id.clone()))
        .take(CONFIG_OPTIONS_MAX)
        .map(|o| {
            let name = clip(&o.name, OPTION_NAME_MAX);
            let description = clip(&o.description, OPTION_DESCRIPTION_MAX);
            let category = Category::from_acp(Some(o.category.as_str()));
            let mut seen = std::collections::BTreeSet::new();
            let choices: Vec<SessionOption> = if o.boolean {
                Vec::new()
            } else {
                o.choices
                    .into_iter()
                    .filter(|c| !c.id.is_empty() && c.id.len() <= OPTION_ID_MAX)
                    .filter(|c| seen.insert(c.id.clone()))
                    .take(CONFIG_CHOICES_MAX)
                    .map(|c| {
                        let (cname, cdesc) = (
                            clip(&c.name, OPTION_NAME_MAX),
                            clip(&c.description, OPTION_DESCRIPTION_MAX),
                        );
                        SessionOption {
                            skips_permissions: c.skips_permissions
                                || perm::value_skips(
                                    category,
                                    (&o.id, &name),
                                    (&c.id, &cname, &cdesc),
                                ),
                            name: cname,
                            description: cdesc,
                            id: c.id,
                        }
                    })
                    .collect()
            };
            // A select's current value that is not one of its choices is dropped; a boolean's is `true` or `false`.
            let current = if o.boolean {
                if o.current == "true" { "true" } else { "false" }.to_string()
            } else if choices.iter().any(|c| c.id == o.current) {
                o.current
            } else {
                String::new()
            };
            ConfigOption {
                skips_permissions: o.boolean
                    && (o.skips_permissions
                        || perm::boolean_skips(category, (&o.id, &name), &description)),
                category: clip(&o.category, CONFIG_CATEGORY_MAX),
                id: o.id,
                name,
                description,
                boolean: o.boolean,
                current,
                choices,
            }
        })
        .collect()
}

/// ADR-0090: an adapter's slash commands, bounded (100, a nameless one dropped, text cut).
pub(super) fn bounded_commands(commands: Vec<AdapterCommand>) -> Vec<AdapterCommand> {
    commands
        .into_iter()
        .filter(|c| !c.name.is_empty() && c.name.len() <= COMMAND_NAME_MAX)
        .take(COMMANDS_MAX)
        .map(|c| AdapterCommand {
            description: clip(&c.description, OPTION_DESCRIPTION_MAX),
            input_hint: clip(&c.input_hint, COMMAND_HINT_MAX),
            name: c.name,
        })
        .collect()
}

/// An adapter's error answer as a supervisor error: one of the stable reasons the node passes on (ADR-0058), with only the
/// parameters that code has, as strings, bounded; anything else is internal (the text goes to logs only).
pub(super) fn adapter_error(e: HostError) -> SupervisorError {
    adapter_reason(e).unwrap_or_else(|e| match e {
        HostError::Io(e) => SupervisorError::at_start(&e),
        e => SupervisorError::Spawn(e.to_string()),
    })
}

/// #1150: [`adapter_error`] for a call made to a running agent (`call`: `cancel`, `set_config`, `set_option`): what has no stable
/// reason is internal as before, but the node's log names the call instead of a failed start.
pub(super) fn call_error(call: &'static str) -> impl Fn(HostError) -> SupervisorError {
    move |e| adapter_reason(e).unwrap_or_else(|e| SupervisorError::AdapterCall(call, e.to_string()))
}

/// ADR-0110: the error of a call made for a client (`call`: `prompt` or `approval`) that the adapter did not take. No answer within
/// `wait` is [`SupervisorError::NoAnswer`]; `adapter.agent_exited` is passed on with its parameters, as for a start; anything else
/// is internal with the call's reference (#1150).
pub(super) fn client_call_error<'a>(
    kind: &'a str,
    call: &'static str,
    wait: Duration,
) -> impl Fn(HostError) -> SupervisorError + 'a {
    move |e| match e {
        HostError::Timeout => SupervisorError::NoAnswer {
            kind: kind.to_string(),
            call,
            waited_ms: u64::try_from(wait.as_millis()).unwrap_or(u64::MAX),
            given: true,
        },
        // Security review of PR #1190, B1: the adapter's input is full, so the request was never written; said at once.
        HostError::Busy => SupervisorError::NoAnswer {
            kind: kind.to_string(),
            call,
            waited_ms: 0,
            given: false,
        },
        // The same number also covers invalid options. Only accept the explicit reason, never a peer's card id.
        e @ HostError::Rpc { code: -32602, .. }
            if call == "approval"
                && matches!(e.reason(), Some(("approval.answered_elsewhere", _))) =>
        {
            SupervisorError::Adapter {
                code: "approval.answered_elsewhere",
                params: Vec::new(),
            }
        }
        e => {
            reason_among(e, &[agora_protocol::ErrorCode::AdapterAgentExited]).unwrap_or_else(|e| {
                if call == "prompt" {
                    SupervisorError::Prompt(e.to_string())
                } else {
                    SupervisorError::Approval(e.to_string())
                }
            })
        }
    }
}

/// The node's log name of a client call ([`SupervisorError::NoAnswer`]), as its other lines about these calls say it.
pub(super) fn call_name(call: &str) -> &'static str {
    if call == "prompt" {
        "prompt"
    } else {
        "approval answer"
    }
}

/// One of the stable reasons the node passes on, or the error itself when it has none.
pub(super) fn adapter_reason(e: HostError) -> Result<SupervisorError, HostError> {
    reason_among(
        e,
        &[
            agora_protocol::ErrorCode::AdapterAgentExited,
            agora_protocol::ErrorCode::AdapterAgentRefused,
            agora_protocol::ErrorCode::AdapterOptionRefused,
            // ADR-0092 decision 4 (t-591): an ACP agent nobody signed in on this machine; the bridge says how it signs in.
            agora_protocol::ErrorCode::AgentSignInRequired,
        ],
    )
}

/// The adapter's reason when it is one of `known` (with only that code's parameters, as strings cut at [`REASON_PARAM_MAX`]), or
/// the error itself.
pub(super) fn reason_among(
    e: HostError,
    known: &[agora_protocol::ErrorCode],
) -> Result<SupervisorError, HostError> {
    if let Some((code, params)) = e.reason() {
        if let Some(c) = known.iter().find(|c| c.as_str() == code) {
            let code = match c {
                agora_protocol::ErrorCode::AdapterAgentExited => "adapter.agent_exited",
                agora_protocol::ErrorCode::AdapterAgentRefused => "adapter.agent_refused",
                agora_protocol::ErrorCode::AgentSignInRequired => "agent.sign_in_required",
                _ => "adapter.option_refused",
            };
            let params = c
                .params()
                .iter()
                .map(|k| {
                    let v = params.get(*k).and_then(serde_json::Value::as_str);
                    // The one parameter an adapter may leave out: an agent killed by a signal has no exit code.
                    // G006 (t-575, T49): text, so no control character of the adapter's reaches a terminal, a log or the audit.
                    let v = match (v, *k) {
                        (Some(v), _) => clip(&as_text(v), REASON_PARAM_MAX),
                        (None, "exit_code") => "?".to_string(),
                        (None, _) => String::new(),
                    };
                    (*k, v)
                })
                .collect();
            return Ok(SupervisorError::Adapter { code, params });
        }
    }
    Err(e)
}

/// The project root an adapter's session is told for an agent in `folder`: its checkout's, or the folder itself outside one. A start and
/// a take-up both ask here, so they name the same root for one agent (t-13820).
pub(super) fn adapter_root(folder: &Path) -> PathBuf {
    git::checkout_root(folder).unwrap_or_else(|| folder.to_path_buf())
}

/// t-13884: the files a launch puts in an agent's folder, for an agent a node's start took up: written by a thread of their own, so the
/// start waits for no drive. A restart launches only once they are written ([`Self::settled`]): its command line names them, and a file
/// the node did not write there may be the repository's own.
#[derive(Debug)]
pub(super) struct OwedFiles {
    worktree: PathBuf,
    /// Whose folder it is to be (t-13863): it may have been made again as another project while no node ran.
    its: (Places, String),
    files: Vec<(PathBuf, String)>,
    pub(super) state: std::sync::Mutex<Owed>,
    changed: std::sync::Condvar,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Owed {
    /// Not written, and why (the last try's error).
    Not(String),
    Writing,
    Written,
}

/// How long a restart waits for the files its agent is owed. Its next attempt comes with the usual backoff.
const OWED_WAIT: Duration = Duration::from_secs(1);

impl OwedFiles {
    /// Owes `files` and starts writing them.
    pub(super) fn beside(
        id: &AgentId,
        worktree: &Path,
        its: (Places, String),
        files: Vec<(PathBuf, String)>,
    ) -> Arc<Self> {
        let owed = Arc::new(Self {
            worktree: worktree.to_path_buf(),
            its,
            files,
            state: std::sync::Mutex::new(Owed::Not(String::new())),
            changed: std::sync::Condvar::new(),
        });
        owed.begin(id);
        owed
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Owed> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Starts writing them on a thread of its own (a drive that does not answer keeps only that thread), unless they are written or
    /// being written.
    fn begin(self: &Arc<Self>, id: &AgentId) {
        let mut state = self.lock();
        if !matches!(*state, Owed::Not(_)) {
            return;
        }
        let (owed, id) = (Arc::clone(self), id.clone());
        let started = std::thread::Builder::new()
            .name("agent-files".into())
            .spawn(move || {
                let (places, project) = &owed.its;
                let done = match places.look(&owed.worktree, project) {
                    Place::Another | Place::NoAnswer => Err(std::io::Error::other(
                        "its folder is another project's, or git gave no answer for it",
                    )),
                    Place::Its | Place::Gone => owed.files.iter().try_for_each(|(p, contents)| {
                        write_in_worktree(&owed.worktree, p, contents)
                    }),
                };
                if let Err(e) = &done {
                    // Operational log, not UI text.
                    crate::log_line!(
                        "mesh: {}: its launch configuration is not written, its next restart tries again: {e}",
                        id.as_str()
                    );
                }
                *owed.lock() = done.map_or_else(|e| Owed::Not(e.to_string()), |()| Owed::Written);
                owed.changed.notify_all();
            });
        *state = match started {
            Ok(_) => Owed::Writing,
            Err(e) => Owed::Not(e.to_string()),
        };
    }

    /// Before a launch that names them: written now if they are not yet. Refused, as a launch is, when they cannot be written, or not
    /// within [`OWED_WAIT`]. Never called with the supervisor's lock.
    pub(super) fn settled(self: &Arc<Self>, id: &AgentId) -> Result<(), SupervisorError> {
        self.begin(id);
        let (state, _) = self
            .changed
            .wait_timeout_while(self.lock(), OWED_WAIT, |s| *s == Owed::Writing)
            .unwrap_or_else(|e| e.into_inner());
        match &*state {
            Owed::Written => Ok(()),
            Owed::Not(e) => Err(SupervisorError::Spawn(format!("mcp injection: {e}"))),
            Owed::Writing => Err(SupervisorError::Spawn(
                "mcp injection: its folder does not answer".into(),
            )),
        }
    }
}

/// Writes `contents` at `path`, which must be inside `worktree`, without ever following a symlink: a repository can
/// contain `.mcp.json -> ~/.ssh/authorized_keys`, and writing "through" it would let a checkout overwrite the user's
/// files. Every directory between the worktree and the file must be a real directory (created if missing), and an
/// existing file is replaced, not written into.
pub(super) fn write_in_worktree(
    worktree: &std::path::Path,
    path: &std::path::Path,
    contents: &str,
) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind, Write};
    let rel = path
        .strip_prefix(worktree)
        .map_err(|_| Error::new(ErrorKind::InvalidInput, "path is outside the worktree"))?;
    let mut dir = worktree.to_path_buf();
    let parts: Vec<_> = rel.components().collect();
    let Some((file, dirs)) = parts.split_last() else {
        return Err(Error::new(ErrorKind::InvalidInput, "empty path"));
    };
    for d in dirs {
        dir.push(d);
        match std::fs::symlink_metadata(&dir) {
            Ok(m) if m.file_type().is_symlink() => {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    "a directory on the path is a symlink",
                ));
            }
            Ok(m) if !m.is_dir() => {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    "a path component is not a directory",
                ));
            }
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => std::fs::create_dir(&dir)?,
            Err(e) => return Err(e),
        }
    }
    let target = dir.join(file);
    match std::fs::symlink_metadata(&target) {
        // Replace whatever is there (a symlink is removed, not followed).
        Ok(_) => std::fs::remove_file(&target)?,
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)?;
    f.write_all(contents.as_bytes())?;
    // Keep the injected file out of `git status`: it is the node's, not the agent's work.
    // Exclude patterns are anchored at the Git root, even when the session starts in a nested folder.
    if let Some(root) = git::checkout_root(worktree) {
        if let (Ok(root), Ok(file)) = (
            agora_platform::canonicalize_plain(&root),
            agora_platform::canonicalize_plain(&target),
        ) {
            if let Ok(relative) = file.strip_prefix(&root) {
                git::exclude_locally(&root, relative);
            }
        }
    }
    Ok(())
}

/// Recreate an untracked selected folder only inside the new worktree; never follow restored symlinks.
pub(super) fn selected_worktree_directory(
    root: &Path,
    relative: &Path,
) -> std::io::Result<PathBuf> {
    use std::io::{Error, ErrorKind};
    let root = agora_platform::canonicalize_plain(root)?;
    let mut directory = root.clone();
    for component in relative.components() {
        if !matches!(component, std::path::Component::Normal(_)) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "invalid worktree subdirectory",
            ));
        }
        directory.push(component);
        match std::fs::symlink_metadata(&directory) {
            Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    "worktree subdirectory is not a real directory",
                ))
            }
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => std::fs::create_dir(&directory)?,
            Err(e) => return Err(e),
        }
    }
    let directory = agora_platform::canonicalize_plain(&directory)?;
    if !directory.starts_with(root) {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "worktree subdirectory leaves its root",
        ));
    }
    Ok(directory)
}

/// Session identifiers are lifecycle data; ordinary supervisor ticks/listing need no extra allocation.
/// ADR-0118 decision 2: the variables a terminal agent with hooks is given: its mesh socket and its run's report token.
pub const REPORT_SOCKET_ENV: &str = "AGORA_AGENT_SOCKET";
pub const REPORT_TOKEN_ENV: &str = "AGORA_REPORT_TOKEN";
/// ADR-0161 Amendment B: where the hook's input holds the tool's name and the call's id (`[hooks] tool` and `call`). In the environment,
/// so the hook's command line stays the one the person reviewed (Codex).
pub const HOOK_TOOL_ENV: &str = "AGORA_HOOK_TOOL";
pub const HOOK_CALL_ENV: &str = "AGORA_HOOK_CALL";
/// The variables of a run whose hooks report: never taken from the node's own environment.
pub(super) const REPORT_ENV: [&str; 4] = [
    REPORT_SOCKET_ENV,
    REPORT_TOKEN_ENV,
    HOOK_TOOL_ENV,
    HOOK_CALL_ENV,
];
/// ADR-0196: a tool may pass these to children without sharing its reporting identity.
pub const OPEN_URL_SOCKET_ENV: &str = "AGORA_OPEN_URL_SOCKET";
pub const OPEN_URL_TOKEN_ENV: &str = "AGORA_OPEN_URL_TOKEN";
/// ADR-0118 decision 3: reports taken per agent per second.
pub const REPORT_RATE: u32 = 20;
/// ADR-0091 step 4: plan-limit reports taken per agent per second (a status line runs at most every 300 ms), counted apart from the
/// state reports.
pub const QUOTA_REPORT_RATE: u32 = 5;
/// ADR-0200 layer 1: permission questions taken per run in each [`ASK_WINDOW`], counted once the process, token, binding, tool and
/// session were taken.
pub const ASK_RATE: u32 = 6;
pub const ASK_WINDOW: Duration = Duration::from_secs(60);
/// ADR-0091 step 4: plan-limit reports kept for the node's next tick, over all agents.
pub const MAX_QUOTA_REPORTS: usize = 64;

/// ADR-0118: one state report as the agent's mesh socket received it.
#[derive(Debug, Clone, Copy)]
pub struct HookReport<'a> {
    pub token: &'a str,
    pub state: &'a str,
    pub seq: u64,
    pub session: Option<&'a str>,
}

/// ADR-0190 Amendment F: a change of conversation a host-mode run asks for ([`Supervisor::host_switch`]).
pub(crate) struct HostSwitch {
    /// The session id held until then.
    pub previous: String,
    /// The agent's folder.
    pub folder: std::path::PathBuf,
    /// Where the kind keeps its sessions, when it says so.
    pub store: Option<crate::session_list::Owned>,
}

/// ADR-0175 decision 1 (t-6330): what [`Supervisor::hook_mail_facts`] gives of an agent for the mail step of its hook's report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookMailFacts {
    pub role: crate::hook_mail::Role,
    /// The run is in host mode (ADR-0190): the event is its host's, not a hook's.
    pub host: bool,
    pub run: Option<[u8; 16]>,
    /// Another agent started it (ADR-0057's parent).
    pub started_by_agent: bool,
    pub last_input: Option<Instant>,
}

/// t-6331: what [`Supervisor::stand_facts`] gives of an agent standing by in its `Stop` hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StandFacts {
    pub mail: HookMailFacts,
    /// The `seq` of the last hook report the run's process sent (0 before any).
    pub seq: u64,
    /// That report, or a later stand's block, said the agent works.
    pub hook_working: bool,
}

/// ADR-0118: the order and rate of one process's reports (`launch` is the process's; another one starts afresh).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct ReportRun {
    pub(super) launch: Option<u64>,
    pub(super) last_seq: u64,
    /// The start of the current one-second window and the reports taken in it.
    pub(super) window: Option<(Instant, u32)>,
    /// The same for plan-limit reports (ADR-0091 step 4).
    pub(super) quota_window: Option<(Instant, u32)>,
    /// ADR-0200 layer 1: the start of the current [`ASK_WINDOW`] and the permission questions taken in it.
    pub(super) ask_window: Option<(Instant, u32)>,
    /// ADR-0118 Amendment E: whether this run's first `stale` refusal was logged (once a run, so a clock that stepped back across a
    /// take-up is not silent).
    pub(super) stale_told: bool,
}

/// ADR-0200 layer 1: what [`Supervisor::ask_check`] gives of a permission question it took.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AskTerms {
    /// The kind's `[hooks] ask_max_s`: the longest its hook waits.
    pub ask_max_s: u64,
}

/// ADR-0118 Amendment E: the first sequence a run taken up with its report token may report above: the take-up's wall-clock time in
/// microseconds, what `agora agent report` sends when no `--seq` is given. A clock before 1970 gives 0 (no floor).
pub(super) fn take_up_floor() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX))
}

/// 32 random bytes as hex: a run's report token.
pub(super) fn new_report_token() -> Result<String, getrandom::Error> {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b)?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// ADR-0200 layer 1: 16 random bytes as hex, the binding the node writes into a run's permission hook entry. It names the hook the
/// node installed; it is no secret (it sits in the hooks file and the hook's command line).
pub(super) fn new_ask_binding() -> Result<String, getrandom::Error> {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b)?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// The two tokens are the same, compared in time that does not depend on where they differ.
pub(super) fn same_token(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// The clock hook precedence is measured on (ms since the first call in this process; ADR-0118 `trust_ms`).
pub(super) fn hook_clock_ms() -> u64 {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    u64::try_from(EPOCH.get_or_init(Instant::now).elapsed().as_millis()).unwrap_or(u64::MAX)
}

pub(super) fn session_report(agent: &Agent) -> Option<SupervisorEvent> {
    agent
        .session
        .as_ref()
        .map(|session| SupervisorEvent::SessionReported {
            agent: agent.id.clone(),
            session: session.clone(),
        })
}

impl Supervisor {
    /// Inspect the input box the kind's rule finds in the live bottom of the terminal. The rule matches after the terminal's lock
    /// is released. Returns `None` if there is no terminal, rule or matching box.
    pub(crate) fn inspect_input_box<T>(
        &self,
        id: &AgentId,
        inspect: impl FnOnce(&str) -> T,
    ) -> Option<T> {
        let e = self.agents.get(id)?;
        let term = e.terminal.as_ref()?;
        let pattern = self
            .kinds
            .get(&e.agent.kind)?
            .manifest
            .input_box
            .as_deref()?;
        let text = term.inspect(Detector::input_box_text);
        Detector::input_box_in(pattern, &text).map(|got| inspect(&got))
    }
}
