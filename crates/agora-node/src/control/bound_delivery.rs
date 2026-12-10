//! ADR-0153: dispatch an admitted receipt to the same adapter that was captured at admission.

use super::bound_prompt::{authenticate_submit, capability_missing, CAPABILITY};
use super::bound_receipts::{Outcome, Ticket, Turn};
use super::*;
use crate::supervisor::{BoundAdapter, BoundAdapterError, BoundTerminalState};

pub(super) enum Target {
    Adapter(BoundAdapter),
    Terminal(crate::terminal::InputHandle),
}

impl Target {
    pub(super) fn capture(
        sup: &Supervisor,
        agent: &AgentId,
        run: [u8; 16],
        text: &str,
    ) -> Result<Self, Error> {
        if sup.live_run_id(agent) != Some(run) {
            return Err(run_changed());
        }
        if sup.terminal(agent).is_some() {
            if matches!(
                sup.bound_terminal_ready(agent, run),
                BoundTerminalState::Unsupported
            ) {
                return Err(Error::new(ErrorCode::AgentPromptUnsupported));
            }
            return sup
                .bound_terminal(agent, run, text)
                .map(Self::Terminal)
                .map_err(|why| match why {
                    BoundTerminalState::Changed => run_changed(),
                    _ => Error::new(ErrorCode::AgentPromptUnsupported),
                });
        }
        sup.bound_adapter(agent)
            .map(Self::Adapter)
            .ok_or_else(|| Error::new(ErrorCode::AgentPromptUnsupported))
    }
}

pub(super) fn schedule(
    ctx: Arc<ControlContext>,
    ticket: Ticket,
    request: v1::AgentPromptBound,
    run: [u8; 16],
    target: Target,
) {
    let worker_ctx = Arc::clone(&ctx);
    let worker_ticket = ticket.clone();
    if std::thread::Builder::new()
        .name("agora-bound-feedback".into())
        .spawn(move || {
            let outcome = match target {
                Target::Adapter(adapter) => {
                    deliver(&worker_ctx, &worker_ticket, request, run, &adapter)
                }
                Target::Terminal(input) => super::bound_terminal::deliver(
                    &worker_ctx,
                    &worker_ticket,
                    request,
                    run,
                    &input,
                ),
            };
            worker_ctx
                .bound_receipts
                .finish(&worker_ticket, outcome, crate::grants::now_ms());
        })
        .is_err()
    {
        ctx.bound_receipts.finish(
            &ticket,
            Outcome::Cancelled(Error::new(ErrorCode::Internal).with("incident_id", CAPABILITY)),
            crate::grants::now_ms(),
        );
    }
}

fn deliver(
    ctx: &Arc<ControlContext>,
    ticket: &Ticket,
    request: v1::AgentPromptBound,
    run: [u8; 16],
    adapter: &BoundAdapter,
) -> Outcome {
    let cmd = Arc::new(Cmd::AgentPromptBound(request));
    let Cmd::AgentPromptBound(request) = cmd.as_ref() else {
        return Outcome::Cancelled(invalid("command"));
    };
    let id = AgentId::new(request.agent_id.as_str());
    let Some(auth) = request.authorization.as_ref() else {
        return Outcome::Cancelled(super::bound_prompt::signature_invalid());
    };
    let Some(grants) = &ctx.local_review_grants else {
        return Outcome::Cancelled(capability_missing());
    };
    loop {
        let now = crate::grants::now_ms();
        let Some(_running) = ctx.admit() else {
            return Outcome::Cancelled(
                Error::new(ErrorCode::NodeOffline).with("node_id", ctx.node_id.as_str()),
            );
        };
        let ready = {
            let sup = ctx.sup();
            if sup.live_run_id(&id) != Some(run) {
                return Outcome::Cancelled(run_changed());
            }
            match sup.bound_adapter_ready(&id, adapter) {
                Ok(ready) => ready,
                Err(_) => return Outcome::Cancelled(run_changed()),
            }
        };
        match ctx.bound_receipts.turn(ticket, now) {
            Turn::Gone => return Outcome::Cancelled(expired()),
            Turn::Wait => {}
            Turn::Ready if ready => {
                if let Err(error) =
                    authenticate_submit(ctx, request, now).and_then(|_| grants.gate(&cmd, now))
                {
                    return Outcome::Cancelled(error);
                }
                let call = {
                    let mut sup = ctx.sup();
                    if sup.live_run_id(&id) != Some(run) {
                        return Outcome::Cancelled(run_changed());
                    }
                    match sup.bound_adapter_ready(&id, adapter) {
                        Err(_) => return Outcome::Cancelled(run_changed()),
                        Ok(false) => None,
                        Ok(true) => {
                            match sup.adapter_submit_between_turns(&id, &request.text, false) {
                                Ok(call) => call,
                                Err(_) => {
                                    return Outcome::Cancelled(Error::new(
                                        ErrorCode::AgentPromptUnsupported,
                                    ))
                                }
                            }
                        }
                    }
                };
                if let Some(call) = call {
                    let generation = call.generation();
                    let row =
                        ctx.chat
                            .push_user(&id, request.text.clone(), crate::grants::now_ms());
                    let wait = auth.expires_at_ms.saturating_sub(crate::grants::now_ms());
                    if wait == 0 {
                        ctx.chat.retract(&id, row);
                        send_failed(ctx, &id, run, generation);
                        return Outcome::Cancelled(expired());
                    }
                    let check = before_write(
                        ctx,
                        ticket,
                        Arc::clone(&cmd),
                        id.clone(),
                        run,
                        adapter,
                        generation,
                    );
                    let refused =
                        match call.run_bound_prompt(adapter, Duration::from_millis(wait), check) {
                            Ok(()) => return Outcome::Delivered,
                            Err(BoundAdapterError::Changed) => run_changed(),
                            Err(BoundAdapterError::NotWritten) => {
                                crate::spawn::StartupRefusal::NotReady.error(&id)
                            }
                            Err(BoundAdapterError::Refused(error)) => error,
                            Err(BoundAdapterError::Unconfirmed) => {
                                ctx.chat.unconfirmed(
                                    &id,
                                    row,
                                    &adapter.kind,
                                    wait.min(10_000),
                                    crate::grants::now_ms(),
                                );
                                return Outcome::Unconfirmed(Error::new(
                                    ErrorCode::AgentInputUnknown,
                                ));
                            }
                        };
                    ctx.chat.retract(&id, row);
                    send_failed(ctx, &id, run, generation);
                    return Outcome::Cancelled(refused);
                }
            }
            Turn::Ready => {}
        }
        drop(_running);
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn before_write(
    ctx: &Arc<ControlContext>,
    ticket: &Ticket,
    command: Arc<Cmd>,
    agent: AgentId,
    run: [u8; 16],
    adapter: &BoundAdapter,
    generation: u64,
) -> impl FnOnce() -> Result<(), Error> + Send + 'static {
    let ctx = Arc::clone(ctx);
    let ticket = ticket.clone();
    let adapter = adapter.clone();
    move || {
        let Some(_running) = ctx.admit() else {
            return Err(Error::new(ErrorCode::NodeOffline).with("node_id", ctx.node_id.as_str()));
        };
        let Cmd::AgentPromptBound(request) = command.as_ref() else {
            return Err(invalid("command"));
        };
        let at = crate::grants::now_ms();
        authenticate_submit(&ctx, request, at)?;
        ctx.local_review_grants
            .as_ref()
            .ok_or_else(capability_missing)?
            .gate(&command, at)?;
        ctx.sup()
            .verify_bound_adapter(&agent, run, &adapter, generation)?;
        if !ctx.bound_receipts.begin(&ticket, crate::grants::now_ms()) {
            return Err(expired());
        }
        Ok(())
    }
}

fn send_failed(ctx: &ControlContext, id: &AgentId, run: [u8; 16], generation: u64) {
    let mut sup = ctx.sup();
    if sup.live_run_id(id) == Some(run) {
        sup.adapter_send_failed(id, generation);
    }
}

fn expired() -> Error {
    Error::new(ErrorCode::ApprovalExpired).with("approval_id", CAPABILITY)
}

fn run_changed() -> Error {
    Error::new(ErrorCode::AgentRunChanged)
}
