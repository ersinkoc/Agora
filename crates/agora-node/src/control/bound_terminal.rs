//! ADR-0153: a terminal receives an exact bracketed paste only through a verified empty agent composer.

use super::bound_prompt::{authenticate_submit, capability_missing, CAPABILITY};
use super::bound_receipts::{Outcome, Ticket, Turn};
use super::*;
use crate::supervisor::BoundTerminalState;
use crate::terminal::{InputHandle, LineError, LINE_JOBS};

const PASTE_SETTLE: Duration = Duration::from_millis(150);
const ECHO_WAIT: Duration = Duration::from_millis(500);

struct Typing {
    ctx: Arc<ControlContext>,
    agent: AgentId,
    run: [u8; 16],
}

impl Drop for Typing {
    fn drop(&mut self) {
        // The counter lives on the agent entry across restarts. Balance this hold after a run change too.
        self.ctx.sup().prompt_typing_end(&self.agent);
    }
}

pub(super) fn deliver(
    ctx: &Arc<ControlContext>,
    ticket: &Ticket,
    request: v1::AgentPromptBound,
    run: [u8; 16],
    input: &InputHandle,
) -> Outcome {
    let agent = AgentId::new(request.agent_id.as_str());
    loop {
        if ctx.admit().is_none() {
            return Outcome::Cancelled(offline(ctx));
        }
        match ctx.bound_receipts.turn(ticket, crate::grants::now_ms()) {
            Turn::Gone => return Outcome::Cancelled(expired()),
            Turn::Wait => std::thread::sleep(Duration::from_millis(100)),
            Turn::Ready => {
                let (state, interval) = {
                    let mut sup = ctx.sup();
                    let state = sup.bound_terminal_ready(&agent, run);
                    if matches!(state, BoundTerminalState::Ready) {
                        sup.prompt_typing_begin(&agent);
                    }
                    (
                        state,
                        sup.detection_interval(&agent)
                            .unwrap_or(Duration::from_millis(100)),
                    )
                };
                match state {
                    BoundTerminalState::Ready => break,
                    BoundTerminalState::Busy => {
                        std::thread::sleep(interval.max(Duration::from_millis(100)))
                    }
                    BoundTerminalState::Changed => {
                        return Outcome::Cancelled(Error::new(ErrorCode::AgentRunChanged))
                    }
                    BoundTerminalState::Unsupported => {
                        return Outcome::Cancelled(Error::new(ErrorCode::AgentPromptUnsupported))
                    }
                }
            }
        }
    }

    let typing = Typing {
        ctx: Arc::clone(ctx),
        agent,
        run,
    };
    let (result, completed) = std::sync::mpsc::sync_channel(1);
    let callback_ticket = ticket.clone();
    let framed = crate::task_dispatch::paste_bytes(&request.text);
    match input.then(framed.len() + 1, move |input| {
        let outcome = write(&typing, &callback_ticket, request, input, &framed);
        drop(typing);
        let _ = result.send(outcome);
    }) {
        Ok(()) => completed.recv().unwrap_or_else(|_| uncertain()),
        Err(LineError::Full) => Outcome::Cancelled(
            Error::new(ErrorCode::AgentQueueFull).with("limit", LINE_JOBS as i64),
        ),
        Err(LineError::NoThread(_)) => {
            Outcome::Cancelled(Error::new(ErrorCode::Internal).with("incident_id", CAPABILITY))
        }
    }
}

fn write(
    typing: &Typing,
    ticket: &Ticket,
    request: v1::AgentPromptBound,
    input: &InputHandle,
    framed: &[u8],
) -> Outcome {
    let Typing { ctx, agent, run } = typing;
    let cmd = Cmd::AgentPromptBound(request);
    let Cmd::AgentPromptBound(request) = &cmd else {
        return Outcome::Cancelled(invalid("command"));
    };
    let permitted = || {
        let at = crate::grants::now_ms();
        authenticate_submit(ctx, request, at)?;
        ctx.local_review_grants
            .as_ref()
            .ok_or_else(capability_missing)?
            .gate(&cmd, at)
    };
    let Some(_running) = ctx.admit() else {
        return Outcome::Cancelled(offline(ctx));
    };
    if let Err(error) = permitted() {
        return Outcome::Cancelled(error);
    }
    let before = input.write_generation();
    match ctx.sup().bound_terminal_ready(agent, *run) {
        BoundTerminalState::Ready => {}
        BoundTerminalState::Changed => {
            return Outcome::Cancelled(Error::new(ErrorCode::AgentRunChanged));
        }
        BoundTerminalState::Busy => return Outcome::Cancelled(not_ready(agent)),
        BoundTerminalState::Unsupported => {
            return Outcome::Cancelled(Error::new(ErrorCode::AgentPromptUnsupported));
        }
    }
    if !ctx.bound_receipts.begin(ticket, crate::grants::now_ms()) {
        return Outcome::Cancelled(expired());
    }
    let paste = match input.write_if_unchanged(before, framed) {
        Ok(Some(generation)) => generation,
        Ok(None) => return Outcome::Cancelled(not_ready(agent)),
        Err(_) => return uncertain(),
    };
    // Both looks must see the same idle composer. Direct keys can proceed while the agent draws it. Their
    // write generation, a modal, or a changed run or framing leaves the outcome unconfirmed.
    let settle = Instant::now();
    std::thread::sleep(PASTE_SETTLE);
    let mut verified = false;
    loop {
        let state = ctx.sup().bound_terminal_echo(agent, *run, &request.text);
        match state {
            BoundTerminalState::Ready if verified => break,
            BoundTerminalState::Ready => verified = true,
            BoundTerminalState::Busy => verified = false,
            BoundTerminalState::Unsupported | BoundTerminalState::Changed => return uncertain(),
        }
        if settle.elapsed() >= ECHO_WAIT {
            return uncertain();
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    if permitted().is_err()
        || !matches!(
            ctx.sup().bound_terminal_echo(agent, *run, &request.text),
            BoundTerminalState::Ready
        )
    {
        return uncertain();
    }
    match input.write_if_unchanged(paste, b"\r") {
        Ok(Some(_)) => Outcome::Delivered,
        _ => uncertain(),
    }
}

fn uncertain() -> Outcome {
    Outcome::Unconfirmed(Error::new(ErrorCode::AgentInputUnknown))
}

fn expired() -> Error {
    Error::new(ErrorCode::ApprovalExpired).with("approval_id", CAPABILITY)
}

fn offline(ctx: &ControlContext) -> Error {
    Error::new(ErrorCode::NodeOffline).with("node_id", ctx.node_id.as_str())
}

fn not_ready(agent: &AgentId) -> Error {
    crate::spawn::StartupRefusal::NotReady.error(agent)
}
