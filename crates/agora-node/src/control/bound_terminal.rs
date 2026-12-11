//! ADR-0153: a terminal receives an exact bracketed paste only through a verified empty agent composer.

use super::bound_prompt::{authenticate_submit, capability_missing, signature_invalid, CAPABILITY};
use super::bound_receipts::{Outcome, Ticket, Turn};
use super::*;
use crate::supervisor::BoundTerminalState;
use crate::terminal::{InputHandle, LineError, PendingInput, LINE_JOBS};
use std::sync::mpsc::Receiver;

const PASTE_SETTLE: Duration = Duration::from_millis(150);
const ECHO_WAIT: Duration = Duration::from_millis(500);
const WRITER_RECHECK_MS: u64 = 25;

#[cfg(test)]
#[derive(Default)]
pub(super) struct TestTiming {
    pub(super) echo_wait: Option<Duration>,
    now_floor_ms: AtomicU64,
}

#[cfg(test)]
impl TestTiming {
    pub(super) fn advance_to(&self, now: u64) {
        self.now_floor_ms.fetch_max(now, Ordering::Relaxed);
    }
}

fn now_ms(_ctx: &ControlContext) -> u64 {
    let now = crate::grants::now_ms();
    #[cfg(test)]
    let now = now.max(
        _ctx.bound_terminal_timing
            .now_floor_ms
            .load(Ordering::Relaxed),
    );
    now
}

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
    let Some(authorization) = request.authorization.as_ref() else {
        return Outcome::Cancelled(signature_invalid());
    };
    let deadline = authorization.expires_at_ms;
    let agent = AgentId::new(request.agent_id.as_str());
    loop {
        if ctx.admit().is_none() {
            return Outcome::Cancelled(offline(ctx));
        }
        match ctx.bound_receipts.turn(ticket, now_ms(ctx)) {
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
        agent: agent.clone(),
        run,
    };
    let (result, completed) = std::sync::mpsc::sync_channel(1);
    let callback_ticket = ticket.clone();
    let framed = crate::task_dispatch::paste_bytes(&request.text);
    match input.then_cancellable(framed.len() + 1, move |input| {
        let outcome = write(&typing, &callback_ticket, request, input, &framed, deadline);
        drop(framed);
        drop(typing);
        drop(callback_ticket);
        let _ = result.send(outcome);
    }) {
        Ok(pending) => wait_for_line(ctx, &agent, run, deadline, pending, completed),
        Err(LineError::Full) => Outcome::Cancelled(
            Error::new(ErrorCode::AgentQueueFull).with("limit", LINE_JOBS as i64),
        ),
        Err(LineError::NoThread(_)) => {
            Outcome::Cancelled(Error::new(ErrorCode::Internal).with("incident_id", CAPABILITY))
        }
    }
}

fn wait_for_line(
    ctx: &ControlContext,
    agent: &AgentId,
    run: [u8; 16],
    deadline: u64,
    pending: PendingInput,
    completed: Receiver<Outcome>,
) -> Outcome {
    loop {
        let until_expiry = deadline.saturating_sub(now_ms(ctx));
        match completed.recv_timeout(Duration::from_millis(until_expiry.min(100))) {
            Ok(outcome) => return outcome,
            Err(RecvTimeoutError::Disconnected) => return uncertain(),
            Err(RecvTimeoutError::Timeout) => {}
        }
        let Some(cancellation) = cancellation(ctx, agent, run, deadline) else {
            continue;
        };
        return if pending.cancel() {
            Outcome::Cancelled(cancellation)
        } else {
            // The input line already took the job. Its pre-write checks and actual write settle the receipt.
            completed.recv().unwrap_or_else(|_| uncertain())
        };
    }
}

fn cancellation(
    ctx: &ControlContext,
    agent: &AgentId,
    run: [u8; 16],
    deadline: u64,
) -> Option<Error> {
    if deadline <= now_ms(ctx) {
        Some(expired())
    } else if ctx.admit().is_none() {
        Some(offline(ctx))
    } else if ctx.sup().live_run_id(agent) != Some(run) {
        Some(Error::new(ErrorCode::AgentRunChanged))
    } else {
        None
    }
}

fn write(
    typing: &Typing,
    ticket: &Ticket,
    request: v1::AgentPromptBound,
    input: &InputHandle,
    framed: &[u8],
    deadline: u64,
) -> Outcome {
    let Typing { ctx, agent, run } = typing;
    let before = loop {
        if let Some(generation) = input.try_write_generation() {
            break generation;
        }
        if let Some(error) = cancellation(ctx, agent, *run, deadline) {
            return Outcome::Cancelled(error);
        }
        let remaining = deadline.saturating_sub(now_ms(ctx));
        std::thread::sleep(Duration::from_millis(remaining.min(WRITER_RECHECK_MS)));
    };
    let cmd = Cmd::AgentPromptBound(request);
    let Cmd::AgentPromptBound(request) = &cmd else {
        return Outcome::Cancelled(invalid("command"));
    };
    let permitted = || {
        let at = now_ms(ctx);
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
    // Keep the receipt cancellable while waiting for the writer. Once it owns the writer, reserve
    // the first write only at the point where bytes can actually reach the terminal.
    let paste = match input.write_if_unchanged(before, framed, || {
        ctx.bound_receipts.begin(ticket, now_ms(ctx))
    }) {
        Ok(Some(generation)) => generation,
        Ok(None) if deadline <= now_ms(ctx) => return Outcome::Cancelled(expired()),
        Ok(None) => return Outcome::Cancelled(not_ready(agent)),
        Err(_) => return uncertain(),
    };
    // Both looks must see the same idle composer. Direct keys can proceed while the agent draws it. Their
    // write generation, a modal, or a changed run or framing leaves the outcome unconfirmed.
    let settle = Instant::now();
    let echo_wait = ECHO_WAIT;
    #[cfg(test)]
    let echo_wait = ctx.bound_terminal_timing.echo_wait.unwrap_or(echo_wait);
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
        if settle.elapsed() >= echo_wait {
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
    match input.write_if_unchanged(paste, b"\r", || now_ms(ctx) < deadline) {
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
