//! The actual adapter transport reserved for an ADR-0153 input.

use super::*;

/// ADR-0153: the adapter transport and session captured when the device's input was admitted.
#[derive(Clone)]
pub(crate) struct BoundAdapter {
    caller: Caller,
    session: String,
    epoch: u64,
    pub(crate) kind: String,
}

impl BoundAdapter {
    fn matches(&self, entry: &AdapterEntry) -> bool {
        entry.rich.epoch == self.epoch && entry.session_id == self.session
    }
}

pub(crate) enum BoundAdapterError {
    Changed,
    NotWritten,
    Refused(Error),
    Unconfirmed,
}

impl AdapterCall {
    /// The reviewed input can be called only on the captured adapter. A detached or unanswered call never means
    /// that the adapter acknowledged it, even where an ordinary prompt treats detachment as handed off.
    pub(crate) fn run_bound_prompt(
        self,
        target: &BoundAdapter,
        wait: Duration,
        before_write: impl FnOnce() -> Result<(), Error> + Send + 'static,
    ) -> Result<(), BoundAdapterError> {
        if self.epoch != target.epoch || self.session != target.session {
            return Err(BoundAdapterError::Changed);
        }
        let CallOp::Prompt {
            text,
            from_mesh: false,
            ..
        } = self.op
        else {
            return Err(BoundAdapterError::NotWritten);
        };
        match target.caller.prompt_checked(
            &target.session,
            &text,
            wait.min(ADAPTER_CALL_WAIT),
            before_write,
        ) {
            Ok(()) => Ok(()),
            Err(HostError::Busy) => Err(BoundAdapterError::NotWritten),
            Err(HostError::InputRefused(error)) => Err(BoundAdapterError::Refused(error)),
            Err(_) => Err(BoundAdapterError::Unconfirmed),
        }
    }
}

pub(crate) enum BoundTerminalState {
    Ready,
    Busy,
    Unsupported,
    Changed,
}

impl Supervisor {
    /// Capture the actual adapter session and its writer, not a lookup that can follow an agent ID into a new run.
    pub(crate) fn bound_adapter(&self, id: &AgentId) -> Option<BoundAdapter> {
        let entry = self.adapter_of(id).ok()?;
        if entry.agent.kind == "shell"
            || entry.session_id.is_empty()
            || !entry.capabilities.iter().any(|c| c == "chat")
        {
            return None;
        }
        Some(BoundAdapter {
            caller: entry.adapter.as_ref()?.caller(),
            session: entry.session_id.clone(),
            epoch: entry.rich.epoch,
            kind: entry.agent.kind.clone(),
        })
    }

    pub(crate) fn bound_adapter_ready(
        &self,
        id: &AgentId,
        target: &BoundAdapter,
    ) -> Result<bool, BoundAdapterError> {
        let entry = self
            .adapter_of(id)
            .map_err(|_| BoundAdapterError::Changed)?;
        if !target.matches(entry) {
            return Err(BoundAdapterError::Changed);
        }
        Ok(entry.rich.turn == Turn::Idle
            && entry.rich.queue.is_empty()
            && !matches!(
                entry.agent.state(),
                AgentState::Working | AgentState::Blocked
            ))
    }

    pub(crate) fn verify_bound_adapter(
        &self,
        id: &AgentId,
        run: [u8; 16],
        target: &BoundAdapter,
        turn: u64,
    ) -> Result<(), Error> {
        let changed = || Error::new(ErrorCode::AgentRunChanged);
        if self.live_run_id(id) != Some(run) {
            return Err(changed());
        }
        let entry = self.adapter_of(id).map_err(|_| changed())?;
        if !target.matches(entry) {
            return Err(changed());
        }
        if entry.rich.generation != turn
            || matches!(
                entry.agent.state(),
                AgentState::Working | AgentState::Blocked
            )
        {
            return Err(crate::spawn::StartupRefusal::NotReady.error(id));
        }
        self.prompt_gate(entry).map_err(|error| error.to_protocol())
    }
}

impl Supervisor {
    fn bound_terminal_screen(
        &self,
        id: &AgentId,
        run: [u8; 16],
    ) -> Result<(&Entry, &TerminalHandle), BoundTerminalState> {
        if self.live_run_id(id) != Some(run) {
            return Err(BoundTerminalState::Changed);
        }
        let entry = self.agents.get(id).ok_or(BoundTerminalState::Unsupported)?;
        let terminal = entry.terminal.as_ref().ok_or(BoundTerminalState::Changed)?;
        if terminal.exit_status().is_some() {
            return Err(BoundTerminalState::Changed);
        }
        if entry.agent.kind == "shell"
            || entry.inside.is_some()
            || !self.grantable(&entry.agent.kind)
            || !terminal.bracketed_paste()
        {
            return Err(BoundTerminalState::Unsupported);
        }
        Ok((entry, terminal))
    }

    pub(crate) fn bound_terminal(
        &self,
        id: &AgentId,
        run: [u8; 16],
        text: &str,
    ) -> Result<crate::terminal::InputHandle, BoundTerminalState> {
        let (entry, terminal) = self.bound_terminal_screen(id, run)?;
        let kind = self
            .kinds
            .get(&entry.agent.kind)
            .ok_or(BoundTerminalState::Unsupported)?;
        let pattern = kind
            .manifest
            .input_box
            .as_deref()
            .ok_or(BoundTerminalState::Unsupported)?;
        // A composer that wraps one logical line still does not accept a bound paste containing literal newlines or tabs.
        let accepts_line_breaks = Detector::input_box_spans_lines(pattern)
            && !Detector::input_box_has_plain_alternative(pattern)
            && !Detector::input_box_is_framed(pattern);
        // A manifest must be able to verify both its ready composer and its echo after the paste.
        if kind.manifest.ready.is_empty()
            || kind.manifest.typed.is_empty()
            || self.terminal_detects(id) != Some(true)
            || crate::spawn::carries_marker(text, &self.typed_markers(&entry.agent.kind))
            || (!accepts_line_breaks && text.contains(['\n', '\t']))
            || self.box_room(id).is_some_and(|room| text.len() > room)
        {
            return Err(BoundTerminalState::Unsupported);
        }
        terminal
            .input_handle()
            .map_err(|_| BoundTerminalState::Changed)
    }

    pub(crate) fn bound_terminal_ready(&self, id: &AgentId, run: [u8; 16]) -> BoundTerminalState {
        let (entry, terminal) = match self.bound_terminal_screen(id, run) {
            Ok(found) => found,
            Err(reason) => return reason,
        };
        if entry.notice_typing || entry.startup_prompt {
            return BoundTerminalState::Busy;
        }
        let Some(kind) = self.kinds.get(&entry.agent.kind) else {
            return BoundTerminalState::Unsupported;
        };
        let Some(pattern) = kind.manifest.input_box.as_deref() else {
            return BoundTerminalState::Unsupported;
        };
        let (detected, ready, input) = terminal.inspect(|t| {
            (
                kind.detector.read(t),
                kind.ready.read(t),
                Detector::input_box_text(t),
            )
        });
        match kind.detector.decide(&detected).map(|d| d.state) {
            Some(AgentState::Working | AgentState::Blocked) => BoundTerminalState::Busy,
            Some(AgentState::Idle | AgentState::Done)
                if kind.ready.decide(&ready).is_some()
                    && Detector::input_box_in(pattern, &input)
                        .is_some_and(|text| text.trim().is_empty()) =>
            {
                BoundTerminalState::Ready
            }
            _ => BoundTerminalState::Unsupported,
        }
    }

    pub(crate) fn bound_terminal_echo(
        &self,
        id: &AgentId,
        run: [u8; 16],
        text: &str,
    ) -> BoundTerminalState {
        if let Err(reason) = self.bound_terminal_screen(id, run) {
            return reason;
        }
        match self.screen_check_exact(id, text) {
            Some(check) => match check.state {
                Some(AgentState::Working | AgentState::Blocked) => BoundTerminalState::Unsupported,
                Some(AgentState::Idle | AgentState::Done) if check.shows => {
                    BoundTerminalState::Ready
                }
                _ => BoundTerminalState::Busy,
            },
            None => BoundTerminalState::Unsupported,
        }
    }
}
