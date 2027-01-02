//! The pieces commands are made of: prompts to adapters, task dispatch, skip-permission asks, previews, projects and settling a start.

use super::*;

/// ADR-0090: the answer to `AgentPrompt` for an adapter agent: whether the prompt was sent or queued, and how many wait.
pub(super) fn prompt_result(queued: bool, queue_len: usize) -> v1::CommandOk {
    v1::CommandOk {
        result: Some(v1::command_ok::Result::AgentPrompt(v1::AgentPromptResult {
            queued,
            queue_len: u32::try_from(queue_len).unwrap_or(u32::MAX),
        })),
    }
}

/// ADR-0090: a prompt for an adapter agent, through its adapter: sent now, or queued behind the turn that runs (at most 8, shown as
/// queued until it is sent). Takes the supervisor's lock and lets it go before the adapter's answer is waited for. `(queued,
/// queue_len)`; `queue_len` is 0 when it was sent. `on_queued` gets the queued prompt's tag while the lock is held, so nothing can
/// take the prompt out of the queue before the caller knows its tag.
pub(super) fn submit_to_adapter(
    ctx: &ControlContext,
    sup: MutexGuard<'_, Supervisor>,
    id: &AgentId,
    text: &str,
    on_queued: impl FnOnce(u64),
) -> Result<(bool, usize), Error> {
    submit_to_adapter_inner(ctx, sup, id, text, Vec::new(), Vec::new(), on_queued).1
}

/// t-17766: whether a prompt submission reached the adapter, certainly did not, or nobody knows (`Exited`/`Io` after write).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PromptDelivery {
    Delivered,
    Refused,
    Unknown,
}

/// `attachments` names `images` in the person's entry (ADR-0199 Amendment A), set only once the prompt was given: from the start for
/// a queued prompt, and in place after the call for one sent now (never for one taken back, whose ids the caller releases).
pub(super) fn submit_to_adapter_inner(
    ctx: &ControlContext,
    sup: MutexGuard<'_, Supervisor>,
    id: &AgentId,
    text: &str,
    images: Vec<crate::attachments::Image>,
    attachments: Vec<v1::ChatAttachment>,
    on_queued: impl FnOnce(u64),
) -> (bool, Result<(bool, usize), Error>) {
    let (delivery, res) =
        submit_to_adapter_with_state(ctx, sup, id, text, images, attachments, on_queued);
    (delivery == PromptDelivery::Delivered, res)
}

fn submit_to_adapter_with_state(
    ctx: &ControlContext,
    mut sup: MutexGuard<'_, Supervisor>,
    id: &AgentId,
    text: &str,
    images: Vec<crate::attachments::Image>,
    attachments: Vec<v1::ChatAttachment>,
    on_queued: impl FnOnce(u64),
) -> (PromptDelivery, Result<(bool, usize), Error>) {
    let now = crate::daemon::now_ms();
    let queued_attachments = attachments.clone();
    let submitted = sup
        .adapter_submit_images(id, text, images, |_| {
            let tag = ctx
                .chat
                .push_queued_with(id, text.to_string(), queued_attachments, now);
            on_queued(tag);
            tag
        })
        .map_err(sup_err);
    drop(sup);
    let submitted = match submitted {
        Ok(s) => s,
        Err(e) => return (PromptDelivery::Refused, Err(e)),
    };
    match submitted {
        Submit::Queued { queue_len } => (PromptDelivery::Delivered, Ok((true, queue_len))),
        Submit::Send(call) => {
            // The user's entry is in the conversation BEFORE the agent can answer, so a fast agent's first chunk never comes ahead
            // of the prompt it answers. A prompt that did not go out is taken back.
            let generation = call.generation();
            let entry = ctx.chat.push_user(id, text.to_string(), now);
            let (res, refused) = call.run_prompt();
            match res {
                Ok(()) => {
                    ctx.chat
                        .attach(id, entry, attachments, crate::daemon::now_ms());
                    (PromptDelivery::Delivered, Ok((false, 0)))
                }
                Err(e) => {
                    // ADR-0110 decision 6: a prompt the adapter did not answer in time may be held by it: it stays, marked as not
                    // confirmed. Any other failure takes it back.
                    let delivery = if let crate::supervisor::SupervisorError::NoAnswer {
                        kind,
                        waited_ms,
                        given: true,
                        ..
                    } = &e
                    {
                        ctx.chat
                            .unconfirmed(id, entry, kind, *waited_ms, crate::daemon::now_ms());
                        // The agent may hold it: given, so its images are consumed for good and named.
                        ctx.chat
                            .attach(id, entry, attachments, crate::daemon::now_ms());
                        PromptDelivery::Delivered
                    } else {
                        ctx.chat.retract(id, entry);
                        if refused {
                            PromptDelivery::Refused
                        } else {
                            PromptDelivery::Unknown
                        }
                    };
                    ctx.sup().adapter_send_failed(id, generation);
                    (delivery, Err(sup_err(e)))
                }
            }
        }
    }
}

/// ADR-0095 decisions 3 to 5: give open task `d.task_id` of `d.project_id` to agent `d.agent_id` of this node. The task is claimed
/// for the agent where the project's board is ([`MeshServer::dispatch_claim`]); the prompt built from it is not typed over a running
/// turn (a structured agent queues it; a terminal agent in a turn gets it held, one at most, until it is between turns, and every
/// terminal agent gets it as a bracketed paste); a prompt that does not reach the agent gives a task on the node's own broker back;
/// and `TaskDispatched` records it. Not an approval: nothing about the agent's permissions changes.
///
/// [`MeshServer::dispatch_claim`]: crate::mesh_server::MeshServer::dispatch_claim
pub(super) fn task_dispatch(
    ctx: &ControlContext,
    d: &v1::TaskDispatch,
) -> Result<v1::CommandOk, Error> {
    task_dispatch_as(ctx, d, None)
}

/// [`task_dispatch`], for a leader's give when `leader` names the grant it was made under (ADR-0155 slice 2): a give not yet typed when
/// that grant ends or expires is dropped ([`crate::task_dispatch::Dispatches::take_leader_gives`]).
pub(super) fn task_dispatch_as(
    ctx: &ControlContext,
    d: &v1::TaskDispatch,
    leader: Option<crate::task_dispatch::LeaderTag>,
) -> Result<v1::CommandOk, Error> {
    task_dispatch_claiming(ctx, d, leader, None)
}

/// ADR-0185 step 09c-2: whether `id` no longer runs the run a give was pinned to (`pinned`; `None`: not pinned, never moved), read from
/// `sup`, the supervisor the caller then takes the agent's terminal or adapter from under the same guard.
pub(crate) fn run_moved(sup: &Supervisor, id: &AgentId, pinned: Option<[u8; 16]>) -> bool {
    pinned.is_some_and(|run| sup.live_run_id(id) != Some(run))
}

/// A claim made by its caller, for the agent (`&AgentId`) in its project (`&str`), instead of the board's: ADR-0156 slice 3's
/// transfer moves the card and builds the prompt itself, and is then delivered as any dispatch is.
pub(super) type ClaimWith<'a> =
    &'a mut dyn FnMut(&str, &AgentId) -> Result<crate::mesh_server::DispatchClaim, Error>;

/// [`task_dispatch_as`], with the claim made by `claim_with` when given.
pub(super) fn task_dispatch_claiming(
    ctx: &ControlContext,
    d: &v1::TaskDispatch,
    leader: Option<crate::task_dispatch::LeaderTag>,
    claim_with: Option<ClaimWith<'_>>,
) -> Result<v1::CommandOk, Error> {
    use crate::task_dispatch::{Given, Held, Slot};
    // ADR-0095 Amendment A (t-2315): a dispatch bound to a node-local board's writer gives only that board's card: the writer must be
    // this node, and the claim is made on its own writable board or not at all (never resolved against the project's current board,
    // which may be the hub's after a promotion and hold another card with the same ID). Checked before anything is reserved, and again
    // under the board lock by the claim. It replaces no claim and carries no shared-board reference.
    let bound = (!d.local_board_node_id.is_empty()).then_some(d.local_board_node_id.as_str());
    if bound.is_some_and(|writer| writer != ctx.node_id || d.replace_claim_revision != 0) {
        return Err(
            Error::new(ErrorCode::BoardUnavailable).with("project_id", d.project_id.as_str())
        );
    }
    let unknown = || Error::new(ErrorCode::MeshRecipientUnknown).with("to", d.agent_id.as_str());
    let gone = || Error::new(ErrorCode::AgentNotFound).with("agent_id", d.agent_id.as_str());
    let Some(mesh) = &ctx.mesh else {
        return Err(unknown());
    };
    let id = AgentId::new(d.agent_id.clone());
    // ADR-0115: the command may name the project in another case of a GitHub, GitLab, Bitbucket or Codeberg path than the agent's own
    // id (an agent that started before this node folded it, or a window that was shown the folded id): the same project. From here
    // on the agent's own id is used, which is the one the node's broker and board calls know it by.
    let (terminal, skips, paste, project, run) = {
        let sup = ctx.sup();
        let view = sup
            .list()
            .into_iter()
            .find(|v| {
                v.id == id && v.running && agora_core::same_project(&v.project, &d.project_id)
            })
            .ok_or_else(unknown)?;
        let paste = sup
            .terminal(&id)
            .map(crate::terminal::TerminalHandle::bracketed_paste);
        (
            view.terminal,
            sup.skips_permissions_now(&id),
            paste,
            view.project.to_string(),
            view.run_id,
        )
    };
    // ADR-0185 step 09c-2: a give pinned to a run is started only for an agent that runs exactly that run now (read here, with the
    // list the dispatch goes on with).
    if leader
        .as_ref()
        .and_then(|tag| tag.run)
        .is_some_and(|pinned| run != Some(pinned))
    {
        return Err(unknown());
    }
    let pinned_run = leader.as_ref().and_then(|tag| tag.run);
    // ADR-0210: an agent that is to wrap up gets no new task; the card stays where it is.
    if ctx.sup().pauses().holds_agent(id.as_str()) {
        return Err(Error::new(ErrorCode::AgentPausing));
    }
    let dispatches = mesh.dispatches();
    // t-15709: from before the claim until the prompt is held, queued or given back, a hand-over of the board waits for this dispatch.
    let _claiming = dispatches.claiming();
    // A terminal agent: its program must take a paste (its lines then arrive together, never as several submits), and its one slot is
    // reserved before anything is claimed.
    let token = if terminal {
        match paste {
            None => return Err(gone()),
            Some(false) => return Err(capability_missing("terminal.bracketed_paste")),
            Some(true) => Some(dispatches.reserve(&id, Instant::now())?),
        }
    } else {
        None
    };
    // ADR-0130 Amendment B: the hub's reference goes into the shared board's claim with the agent's run, and nowhere else.
    let dispatch = (!d.dispatch_ref.is_empty() && bound.is_none())
        .then_some(run)
        .flatten()
        .map(|run| (d.dispatch_ref.as_slice(), run));
    // A one-card Stop can race the claim, before a direct paste can be registered.
    let stops = leader.as_ref().and_then(|tag| {
        tag.flow
            .map(|hash| dispatches.flow_task_ends(&tag.project, &hash, &d.task_id))
    });
    let claimed = match (claim_with, bound) {
        (Some(claim), _) => claim(&project, &id),
        (None, Some(writer)) => mesh.dispatch_claim_bound(&project, &id, &d.task_id, writer),
        (None, None) => mesh.dispatch_claim_at(
            &project,
            &id,
            &d.task_id,
            dispatch,
            d.replace_claim_revision,
            leader.as_ref().and_then(|tag| tag.flow),
        ),
    };
    let claim = match claimed {
        Ok(c) => c,
        Err(e) => {
            if let Some(t) = token {
                dispatches.cancel(&id, t);
            }
            return Err(e);
        }
    };
    // t-19468: the row that gives the claim back should the node end here. Any way out below takes it off; a prompt only follows once it is
    // handed over, or the next start would give away again what the agent works on.
    let asked = claim.asked;
    let given = Given {
        agent: id.clone(),
        task_id: d.task_id.clone(),
        shared: claim.shared,
        anchor: claim.anchor,
        leader,
    };
    let hand_over = |asked: Option<crate::task_dispatch::kept::Asked>, queued: Option<bool>| {
        let now = queued.map(|queued| (&given, run, queued));
        if asked.is_none_or(|asked| asked.handed_over(now)) {
            return Ok(());
        }
        crate::log_line!(
            "task {}: not given to {}: the row that would give it away again after a restart could not be taken off the disk",
            given.task_id,
            given.agent.as_str()
        );
        mesh.give_back_with_reason(&given, v1::DispatchFailureReason::Refused);
        Err(Error::new(ErrorCode::BoardNotSaved).with("project_id", project.as_str()))
    };
    if let Some((e, reason)) = super::team::lapsed_in_claim(ctx, &given, crate::grants::now_ms()) {
        if let Some(t) = token {
            dispatches.cancel(&id, t);
        }
        // Counted: the flow chooses again at its next look, and must not claim and give back for ever.
        mesh.give_back_at_its_give(&given, reason, true);
        return Err(e);
    }
    // ADR-0147 Amendment C point 2: the agent now runs a dispatched task (forgotten when the task is given back or ends for it).
    dispatches.claimed(&given.agent, &given.task_id, given.shared);
    if let Some(run) = run {
        dispatches
            .progress
            .record(&id, run, &given.task_id, false, Instant::now());
    }
    let (delivery, sent) = if let Some(token) = token {
        // Decided now, after the claim (which may have waited for the hub), from its live screen read now (never the paced
        // detection's last result): a turn that began meanwhile, or a screen no rule names, gets the prompt held, not pasted over it.
        // ADR-0147 (review F3): a notice being typed into it counts as a turn: the prompt is held, never pasted into its box.
        let fresh = {
            let sup = ctx.sup();
            sup.terminal_readiness(&id).map(|(state, detects)| {
                if sup.notice_typing(&id) || sup.box_holds_task(&id) {
                    (agora_core::AgentState::Working, detects)
                } else {
                    (state, detects)
                }
            })
        };
        let slot = match fresh {
            Some((state, detects)) => dispatches.decide(&id, token, state, detects, Instant::now()),
            None => {
                dispatches.cancel(&id, token);
                None
            }
        };
        (
            PromptDelivery::Refused,
            match slot {
                // The reservation went with the agent (it stopped meanwhile).
                None => Err(gone()),
                Some(Slot::PasteNow) => {
                    // The program may have turned bracketed paste off since it was checked: then it is refused as before the claim.
                    // A give pinned to a run: the claim may have waited, so the run is read again in the same guard that yields the
                    // terminal's input (a restart meanwhile would hand over the new run's).
                    let control = {
                        let sup = ctx.sup();
                        if run_moved(&sup, &id, pinned_run) {
                            None
                        } else {
                            sup.terminal(&id)
                                .map(|h| (h.bracketed_paste(), h.input_handle().ok()))
                        }
                    };
                    match control {
                        // Pasted on the terminal's input line, as a held prompt is (`deliver_held`): the write blocks until the
                        // program reads its input, and a terminal's input queue is small (about 1 KiB on macOS, 4 KiB on Linux), so
                        // a program that does not read now would hold this call open until it does or ends (0.3.51 macOS check).
                        // A paste that fails there gives the task back.
                        Some((true, Some(c))) => {
                            let held = Held {
                                prompt: claim.prompt.clone(),
                                given: given.clone(),
                            };
                            hand_over(asked, Some(false))?;
                            // t-15701: until its Enter is written, which a program that does not read can put off.
                            dispatches.kept.unmarked(&given, run);
                            let start = dispatches.track_direct(&given);
                            if let Some(tag) = given.leader.as_ref() {
                                if let Some(hash) = tag.flow {
                                    if dispatches.flow_ends(&tag.project, &hash) != tag.flow_ends
                                        || Some(dispatches.flow_task_ends(
                                            &tag.project,
                                            &hash,
                                            &d.task_id,
                                        )) != stops
                                    {
                                        if start.take() {
                                            mesh.give_back_with_reason(
                                                &given,
                                                v1::DispatchFailureReason::FlowStopped,
                                            );
                                        }
                                        return Err(Error::new(ErrorCode::FlowNotEnabled));
                                    }
                                }
                            }
                            let (mesh, paste) = (Arc::clone(mesh), dispatches.paste());
                            // A full line takes nothing: refused as `agent.queue_full`, and the task given back below.
                            match start.enqueue(|job| {
                                c.then(held.prompt.len(), move |c| {
                                    mesh.paste_given_if(c, &held, &job);
                                    drop(paste);
                                })
                            }) {
                                Ok(true) => Ok((false, 0)),
                                Ok(false) => return Err(Error::new(ErrorCode::FlowNotEnabled)),
                                Err(crate::terminal::LineError::Full) => Err(line_full()),
                                Err(crate::terminal::LineError::NoThread(_)) => Err(gone()),
                            }
                        }
                        Some((false, _)) => Err(capability_missing("terminal.bracketed_paste")),
                        _ => Err(gone()),
                    }
                }
                Some(Slot::Hold) => {
                    let held = Held {
                        prompt: claim.prompt.clone(),
                        given: given.clone(),
                    };
                    if let Err(e) = hand_over(asked, Some(true)) {
                        dispatches.cancel(&id, token);
                        return Err(e);
                    }
                    // t-15701: known to the node's next start before it waits.
                    dispatches.kept.waits(&given, run);
                    if dispatches.fill(token, held) {
                        Ok((true, crate::task_dispatch::MAX_HELD))
                    } else {
                        Err(gone())
                    }
                }
            },
        )
    } else {
        // t-15701: a prompt that will wait in the agent's queue is known to the node's next start before it does, one that goes out now
        // is not. Which of the two it is may change while the disk is written, with the supervisor's lock let go.
        if asked.is_some() {
            let waits = !ctx.sup().adapter_free(&id);
            hand_over(asked, waits.then_some(false))?;
        }
        let mut sup = ctx.sup();
        let mut agreed = false;
        for _ in 0..3 {
            let waits = !sup.adapter_free(&id);
            agreed = waits == dispatches.kept.has(&given);
            if agreed {
                break;
            }
            drop(sup);
            if waits {
                dispatches.kept.unmarked(&given, run);
            } else {
                dispatches.kept.settled(&given);
            }
            sup = ctx.sup();
        }
        if !agreed {
            crate::log_line!(
                "task {}: {} turned busy and free too fast; a restart now may not know of its prompt",
                given.task_id,
                id.as_str()
            );
        }
        if run_moved(&sup, &id, pinned_run) {
            (PromptDelivery::Refused, Err(unknown()))
        } else {
            submit_to_adapter_with_state(
                ctx,
                sup,
                &id,
                &claim.prompt,
                Vec::new(),
                Vec::new(),
                |tag| {
                    dispatches.queued(tag, given.clone());
                },
            )
        }
    };
    let prompt_sha256 = crate::task_dispatch::prompt_sha256(&claim.prompt);
    let record = |queued: bool| {
        if let Some(ev) = &ctx.events {
            ev.record_bodies(vec![v1::event::Body::TaskDispatched(v1::TaskDispatched {
                project_id: project.clone(),
                task_id: d.task_id.clone(),
                agent_id: d.agent_id.clone(),
                by_user: d.by_user.clone(),
                prompt_sha256: prompt_sha256.clone(),
                queued,
                agent_skips_permissions: skips,
            })]);
        }
    };
    let (queued, queue_len) = match sent {
        Ok(v) => v,
        Err(e) => {
            // Audit F369: a prompt the adapter took before its answer timed out keeps the task with that agent (it is likely working on
            // it; giving it back would invite a second agent to the same work, and the claim still ends with that run). It is recorded
            // as dispatched, so the record matches the board; the error says only that no answer came in time.
            match delivery {
                PromptDelivery::Delivered => record(false),
                PromptDelivery::Refused => {
                    // t-17766: not one word reached the agent; Refused puts a shared flow back at its give (leader told after 10 min, 1 try/min).
                    mesh.give_back_with_reason(&given, v1::DispatchFailureReason::Refused);
                }
                PromptDelivery::Unknown => {
                    // t-17766: the adapter or its link ended after the line was written (or an I/O error left it unknown);
                    // keep Unspecified so the card stops for a person instead of handing half-changed files to another agent.
                    mesh.give_back(&given);
                }
            }
            return Err(e);
        }
    };
    // A terminal's paste is still on its way: its line takes the row off ([`crate::mesh_server::MeshServer::paste_given_if`]).
    if !queued && !terminal {
        dispatches.kept.settled(&given);
    }
    record(queued);
    Ok(v1::CommandOk {
        result: Some(v1::command_ok::Result::TaskDispatch(
            v1::TaskDispatchResult {
                queued,
                queue_len: u32::try_from(queue_len).unwrap_or(u32::MAX),
                prompt_sha256,
            },
        )),
    })
}

pub(super) fn ok_empty() -> v1::CommandOk {
    v1::CommandOk {
        result: Some(v1::command_ok::Result::Empty(v1::Empty {})),
    }
}

/// ADR-0090 Amendment A: what a switch of a running agent's mode or config option came to. A call is made (outside the supervisor's lock)
/// and settles the option: a card still waiting for another value of it is withdrawn. `settles` names the option and its twin (F1322: a
/// mode and the config option of category `mode` an agent gives as its mode are one setting). A choice that skips permissions under a
/// policy that allows it is not applied and not refused: the node raises the owner's approval and answers `agent.approval_needed`.
pub(super) fn switch(
    ctx: &ControlContext,
    agent: &AgentId,
    settles: &[(SkipKind, String)],
    prepared: Result<Prepared, SupervisorError>,
) -> Result<v1::CommandOk, Error> {
    match prepared.map_err(sup_err)? {
        Prepared::Call(call) => {
            call.run().map_err(sup_err)?;
            if let Some(approvals) = &ctx.approvals {
                for (kind, option) in settles {
                    for id in approvals.withdraw_skips(agent, Some((*kind, option))) {
                        if let Some(ev) = &ctx.events {
                            ev.approval_resolved(&id, false, "");
                        }
                    }
                }
            }
            Ok(ok_empty())
        }
        Prepared::Ask(ask) => Err(raise_skip(ctx, ask)),
    }
}

/// Raises the approval for `ask` (or finds the one already waiting) and returns the error that tells the window to show it.
pub(super) fn raise_skip(ctx: &ControlContext, mut ask: SkipAsk) -> Error {
    // #1147 (audit of #1157): the agent's names for the option and the value, as its card (and the signature over it) shows them,
    // with the node's secret values replaced; the ids the decision applies are kept.
    ask.option_name = ctx.chat.redact_text(&ask.option_name);
    ask.value_name = ctx.chat.redact_text(&ask.value_name);
    let Some(approvals) = &ctx.approvals else {
        // A node without an approvals queue cannot ask anyone: the switch stays refused, as it was before the approval existed.
        let option = match ask.kind {
            SkipKind::Mode => ask.value.clone(),
            SkipKind::Config => ask.option_id.clone(),
        };
        return SupervisorError::OptionUnconfirmed(ask.agent_kind.clone(), option).to_protocol();
    };
    let unsignable_id = match ask.kind {
        SkipKind::Mode => "mode".to_string(),
        SkipKind::Config => crate::approvals::card_text(&ask.option_id, 64),
    };
    let per_agent = |what: usize| {
        Error::new(ErrorCode::NodeResourceLimit)
            .with("resource", "skip_approvals_agent")
            .with("limit", i64::try_from(what).unwrap_or(i64::MAX))
    };
    let limit = |what: usize| {
        Error::new(ErrorCode::NodeResourceLimit)
            .with("resource", "skip_approvals")
            .with("limit", i64::try_from(what).unwrap_or(i64::MAX))
    };
    match approvals.request_skip(&ctx.node_id, ask, crate::daemon::now_ms()) {
        Ok(raised) => {
            if let Some(ev) = &ctx.events {
                for id in &raised.superseded {
                    ev.approval_resolved(id, false, "");
                }
                if raised.fresh {
                    ev.approval_requested(&raised.pending);
                }
            }
            Error::new(ErrorCode::AgentApprovalNeeded)
                .with("approval_id", raised.pending.id.as_str())
        }
        Err(SkipRefusal::TooManyWaiting) => limit(crate::approvals::MAX_SKIP_PENDING),
        Err(SkipRefusal::TooOften) => limit(crate::approvals::MAX_SKIP_PER_WINDOW),
        Err(SkipRefusal::AgentTooMany) => per_agent(crate::approvals::MAX_SKIP_PER_AGENT),
        Err(SkipRefusal::AgentTooOften) => per_agent(crate::approvals::MAX_SKIP_PER_AGENT_WINDOW),
        // An id or a value the card could not show as it is signed: nothing is raised, and the agent is told it has no such setting.
        Err(SkipRefusal::Unsignable) => {
            Error::new(ErrorCode::AgentOptionUnknown).with("id", unsignable_id.as_str())
        }
        Err(SkipRefusal::NoId) => {
            Error::new(ErrorCode::Internal).with("incident_id", "approval-id")
        }
    }
}

/// The verified decision on a skip request: only `approved` applies anything, and only what the node rendered (`resolution.skip`).
pub(super) fn decide_skip(
    ctx: &ControlContext,
    r: &v1::ApprovalResolve,
    resolution: &crate::approvals::Resolution,
) -> Result<v1::CommandOk, Error> {
    let approved = resolution.verdict == crate::approvals::Verdict::Approved;
    let announce = |approved: bool, signer: &str| {
        if let Some(ev) = &ctx.events {
            ev.approval_resolved(&r.approval_id, approved, signer);
        }
    };
    let Some(ask) = &resolution.skip else {
        announce(false, "");
        return Err(invalid("approval_id"));
    };
    if approved {
        let call = ctx.sup().prepare_skip_apply(ask);
        if let Err(e) = call.and_then(crate::supervisor::AdapterCall::run) {
            // The decision was verified but the agent is no longer what the card named: nothing was applied, and the card is over.
            announce(false, "");
            return Err(sup_err(e));
        }
    }
    announce(approved, &r.signer_device_id);
    Ok(ok_empty())
}

/// ADR-0088: opens a forward. This socket is the owner's, so it needs no signature; an open the hub routed here was verified on the
/// way in (`uplink_client::run_local_on`, `Grants::preview_action`), and the device that signed it is the forward's creator.
pub(super) fn preview_open(
    ctx: &ControlContext,
    o: &v1::PreviewOpen,
) -> Result<v1::CommandOk, Error> {
    let creator = o
        .authorization
        .as_ref()
        .map(|a| a.device_id.as_str())
        .filter(|d| !d.is_empty())
        .unwrap_or("owner");
    let (forward, changed) =
        ctx.previews
            .open(o.port, o.expires_seconds, creator, crate::daemon::now_ms())?;
    preview_changed(ctx, changed);
    Ok(v1::CommandOk {
        result: Some(v1::command_ok::Result::PreviewOpen(v1::PreviewOpenResult {
            forward: Some(forward),
        })),
    })
}

/// What runs once an answer is written (ADR-0088: a relayed connection starts, or is ended over its budget, after its answer).
pub(super) type AfterAnswer = Box<dyn FnOnce()>;

/// ADR-0088: accepts one relayed connection to `c.forward_id` on `stream_id`: the forward must be open and its port still allowed,
/// and something must answer on it. The answer, and what to do once it is written (start the relay, or, over the connection caps, end
/// the stream at once with `BUDGET`: the answer is still `ok`, the maintainer's choice of 2026-11-27). The stream's inbox is
/// registered here, before the answer goes out, so a frame the client sends right after the answer is kept.
pub(super) fn preview_connect(
    ctx: &ControlContext,
    c: &v1::PreviewConnect,
    stream_id: u32,
    writer: &SharedWriter,
    alive: &Arc<AtomicBool>,
    stop: &Arc<AtomicBool>,
    previews: &mut HashMap<u32, Arc<crate::preview_relay::Inbox>>,
) -> Result<(v1::CommandOk, AfterAnswer), Error> {
    let Some(_running) = ctx.admit() else {
        return Err(Error::new(ErrorCode::NodeOffline).with("node_id", ctx.node_id.as_str()));
    };
    let (lease, changed) = ctx.previews.connect(&c.forward_id, crate::daemon::now_ms());
    preview_changed(ctx, changed);
    let lease = lease?;
    let ok = v1::CommandOk {
        result: Some(v1::command_ok::Result::PreviewConnect(
            crate::preview_relay::connect_result(&lease.budgets),
        )),
    };
    let inbox = Arc::new(crate::preview_relay::Inbox::new(&lease.budgets));
    let out: crate::preview_relay::Send = {
        let w = Arc::clone(writer);
        Arc::new(move |kind, payload| send(&w, stream_id, kind, payload))
    };
    if lease.over_budget {
        return Ok((
            ok,
            Box::new(move || {
                crate::preview_relay::refuse_over_budget(&inbox, &out);
                drop(lease);
            }),
        ));
    }
    let Some(tcp) = crate::preview_relay::dial(lease.port) else {
        return Err(Error::new(ErrorCode::PreviewPortRefused)
            .with("port", i64::from(lease.port))
            .with("reason", "not_loopback"));
    };
    previews.insert(stream_id, Arc::clone(&inbox));
    let (alive, stop) = (Arc::clone(alive), Arc::clone(stop));
    Ok((
        ok,
        Box::new(move || {
            if crate::preview_relay::start(lease, tcp, Arc::clone(&inbox), out, alive, stop)
                .is_err()
            {
                inbox.gone();
            }
        }),
    ))
}

/// Records `PreviewChanged` for every forward that opened or ended (the port, never the content).
pub(crate) fn preview_changed(ctx: &ControlContext, changed: crate::preview::Changed) {
    if let Some(events) = &ctx.events {
        for f in changed {
            events.preview_changed(f);
        }
    }
}

pub(super) fn capability_missing(what: &str) -> Error {
    Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", what)
}

pub(super) fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

pub(super) fn resolve_project<'a>(
    ctx: &'a ControlContext,
    wanted: &str,
) -> Result<&'a ProjectEntry, Error> {
    resolve_in(&ctx.projects, wanted)
}

pub(super) fn resolve_in<'a>(
    projects: &'a [ProjectEntry],
    wanted: &str,
) -> Result<&'a ProjectEntry, Error> {
    if wanted.is_empty() {
        return match projects {
            [only] => Ok(only),
            _ => Err(invalid("project_id")),
        };
    }
    // An id always wins over a name, and a name that two projects share is refused instead of
    // guessed: the hub checks a member's grants against this exact string.
    if let Some(p) = projects.iter().find(|p| p.id == wanted) {
        return Ok(p);
    }
    // ADR-0115: an id in an older spelling (a repository on a case-insensitive host, before this node folded it) names the same
    // project. Two ids never fold to one here: this node folds every id it makes.
    if let Some(p) = projects
        .iter()
        .find(|p| agora_core::same_project(&p.id, wanted))
    {
        return Ok(p);
    }
    let mut named = projects.iter().filter(|p| p.name == wanted);
    match (named.next(), named.next()) {
        (Some(p), None) => Ok(p),
        (Some(_), Some(_)) => Err(invalid("project_id")),
        _ => Err(Error::new(ErrorCode::ProjectNotFound).with("project_id", wanted)),
    }
}

/// ADR-0059: the launch options an agent was started with, as its events carry them.
pub(super) fn launch_of(v: &crate::supervisor::AgentView) -> crate::launch_options::LaunchChoice {
    let (confinement, confinement_on_restart) =
        crate::launch_options::confinement_words(v.confinement, v.confinement_next);
    crate::launch_options::LaunchChoice {
        ids: v.launch_options.clone(),
        args: Vec::new(),
        skips_permissions: v.skips_permissions,
        settings: v.launch_settings.clone(),
        confinement,
        confinement_on_restart,
        kept: v.running.then_some(v.held),
        account: v.account.clone().unwrap_or_default(),
        // Said once, by the start; the ledger keeps it (an `AgentStarted` without it changes nothing there).
        start_grant: String::new(),
        parent_run: Vec::new(),
        resume_permission_reason: v.resume_permission_reason,
        resume_skip_policy: None,
    }
}

pub(super) fn sup_err(e: SupervisorError) -> Error {
    e.to_protocol()
}

/// ADR-0110 decision 6: the longest a decision's adapter call is followed after the node's wait ran out, so a late answer can still
/// settle the card (a request that expires sooner bounds it).
pub(super) const LATE_ANSWER_MAX: Duration = Duration::from_secs(30 * 60);

/// What a verified decision the adapter took is recorded as: in the conversation and, for the hub, `ApprovalResolved` (or an always
/// answer the agent now holds). Made at once after the answer, or by the adapter's late answer (ADR-0110 decision 6).
#[derive(Clone)]
pub(super) struct Settle {
    pub(super) chat: Arc<crate::chat::ChatBoard>,
    pub(super) events: Option<Arc<EventSink>>,
    pub(super) supervisor: Arc<Mutex<Supervisor>>,
    pub(super) agent: AgentId,
    pub(super) approval_id: String,
    pub(super) action: String,
    pub(super) signer: String,
    pub(super) approved: bool,
    pub(super) always: bool,
    pub(super) run: Option<u64>,
}

impl Settle {
    /// The request ended and no answer reached the agent: the entry shows it cancelled, and the hub is told as for a cancelled turn
    /// (unsigned, not approved), or it would keep showing an approval the node no longer holds.
    pub(super) fn cancelled(&self) {
        self.chat.set_permission(
            &self.agent,
            &self.approval_id,
            v1::PermissionOutcome::Cancelled,
            crate::daemon::now_ms(),
        );
        if let Some(ev) = &self.events {
            ev.approval_resolved(&self.approval_id, false, "");
        }
    }

    pub(super) fn settled(&self) {
        // ADR-0090: the entry in the conversation shows the verified decision, never anything the agent said.
        self.chat.set_permission_as(
            &self.agent,
            &self.approval_id,
            if self.approved {
                v1::PermissionOutcome::Approved
            } else {
                v1::PermissionOutcome::Denied
            },
            self.always,
            crate::daemon::now_ms(),
        );
        if let Some(ev) = &self.events {
            if self.always {
                // ADR-0101: only an always answer the adapter delivered is recorded as one the agent holds, and only for the run it
                // was delivered to. Checked and recorded under the supervisor's lock (Codex review of PR #1007): a restart, resume,
                // exit or stop (which begin another run and clear the agent's records with their own events) is ordered either
                // before the check, which then fails, or after the record. A late answer of a former process is audited as given
                // (`ApprovalResolved` with ALWAYS) but never marks its replacement.
                record_always_answer(
                    &self.supervisor.lock().unwrap_or_else(|e| e.into_inner()),
                    ev,
                    &self.agent,
                    self.run,
                    &self.approval_id,
                    &self.action,
                    &self.signer,
                );
            } else {
                ev.approval_resolved(&self.approval_id, self.approved, &self.signer);
            }
        }
    }
}

/// ADR-0101 (Codex review of PR #1007): records an always answer the adapter delivered to the run `run` of `agent`'s process. The
/// caller holds the supervisor's lock (`sup`) for the check and the record together, so a replacement of the process is ordered
/// before the check (which then fails) or after the record. The audit record (`ApprovalResolved`, ALWAYS) is always written; the
/// agent's `AgentAlwaysAllowed` only while that run is still the agent's process. Returns whether it was.
pub(crate) fn record_always_answer(
    sup: &Supervisor,
    events: &crate::daemon::EventSink,
    agent: &AgentId,
    run: Option<u64>,
    approval_id: &str,
    action: &str,
    signer_device_id: &str,
) -> bool {
    let held = run.is_some_and(|run| sup.runs(agent, run));
    events.approval_resolved_always(held.then_some(agent), approval_id, action, signer_device_id);
    held
}
