//! ADR-0161 Amendment B: the tool calls a terminal agent's hooks said it started and has not said ended, so an agent whose tool only
//! waits says which one. Plain data beside the agent, in memory only; a name is the agent's own word, shown and never judged.
//!
//! The line is the newest call that has run for [`SHOWN_AFTER`]: a short call sends nothing. An "after" event that names no call (the
//! tool gives no id, or its input was cut before it) ends every call: saying nothing is safer than naming one that is over.

use std::time::{Duration, Instant};

/// How long a call runs before it is said (decision 4).
pub const SHOWN_AFTER: Duration = Duration::from_secs(10);
/// The most calls kept per agent; the oldest goes first.
pub const MAX_CALLS: usize = 16;
/// The longest name and call id taken, in bytes.
pub const MAX_NAME: usize = crate::activity::MAX_TOOL_BYTES;
pub const MAX_CALL_ID: usize = 128;

/// What a hook's report says of the call it is about: the two words of its input, nothing else of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Said<'a> {
    pub tool: Option<&'a str>,
    pub call: Option<&'a str>,
}

impl<'a> Said<'a> {
    /// The call's id, when it is one the node keeps.
    fn id(&self) -> Option<&'a str> {
        self.call
            .filter(|id| !id.is_empty() && id.len() <= MAX_CALL_ID)
    }
}

/// `name` as it is shown, hidden characters escaped; `None` when it is no tool's name (empty, over [`MAX_NAME`] bytes, more than one
/// line).
fn shown(name: &str) -> Option<String> {
    let line = !name.trim().is_empty()
        && name.len() <= MAX_NAME
        && !name.chars().any(|c| matches!(c, '\n' | '\r' | '\t'));
    line.then(|| agora_core::text::visible(name))
}

/// An agent's line ([`crate::supervisor::Supervisor::tool_lines`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub agent: agora_core::AgentId,
    pub tool: String,
    pub since_ms: u64,
}

#[derive(Debug, Clone)]
struct Call {
    id: Option<String>,
    tool: String,
    at: Instant,
    at_ms: u64,
}

/// One agent's open calls, oldest first, of the process `launch`.
#[derive(Debug, Clone, Default)]
pub struct OpenCalls {
    launch: u64,
    calls: Vec<Call>,
}

impl OpenCalls {
    pub fn clear(&mut self) {
        self.calls.clear();
    }

    /// The event before a call. It ends a call that has no id, whose own "after" may have been lost (decision 3).
    pub fn start(&mut self, launch: u64, said: Said<'_>, now: Instant, now_ms: u64) {
        self.of(launch);
        let id = said.id();
        self.calls
            .retain(|c| c.id.is_some() && c.id.as_deref() != id);
        let Some(tool) = said.tool.and_then(shown) else {
            return;
        };
        if self.calls.len() >= MAX_CALLS {
            self.calls.remove(0);
        }
        self.calls.push(Call {
            id: id.map(str::to_string),
            tool,
            at: now,
            at_ms: now_ms,
        });
    }

    /// The event after a call.
    pub fn end(&mut self, launch: u64, said: Said<'_>) {
        self.of(launch);
        match said.id() {
            Some(id) => self.calls.retain(|c| c.id.as_deref() != Some(id)),
            None => self.calls.clear(),
        }
    }

    /// The newest call of `launch` that has run for [`SHOWN_AFTER`]: its name, and when it began on the node's clock.
    pub fn line(&self, launch: u64, now: Instant) -> Option<(&str, u64)> {
        if self.launch != launch {
            return None;
        }
        self.calls
            .iter()
            .rev()
            .find(|c| now.saturating_duration_since(c.at) >= SHOWN_AFTER)
            .map(|c| (c.tool.as_str(), c.at_ms))
    }

    /// Another process of the agent starts with no call.
    fn of(&mut self, launch: u64) {
        if self.launch != launch {
            self.launch = launch;
            self.calls.clear();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn said<'a>(tool: &'a str, call: &'a str) -> Said<'a> {
        Said {
            tool: Some(tool),
            call: (!call.is_empty()).then_some(call),
        }
    }

    const S: Duration = Duration::from_secs(1);

    #[test]
    fn the_newest_call_that_ran_ten_seconds_is_the_line() {
        let (mut o, t) = (OpenCalls::default(), Instant::now());
        o.start(1, said("inbox_wait", "a"), t, 1_000);
        assert_eq!(o.line(1, t + 9 * S), None);
        assert_eq!(o.line(1, t + 10 * S), Some(("inbox_wait", 1_000)));
        // A call beside it takes the line once it ran as long, and gives it back at its end.
        o.start(1, said("Bash", "b"), t + 20 * S, 21_000);
        assert_eq!(o.line(1, t + 25 * S), Some(("inbox_wait", 1_000)));
        assert_eq!(o.line(1, t + 30 * S), Some(("Bash", 21_000)));
        o.end(1, said("Bash", "b"));
        assert_eq!(o.line(1, t + 40 * S), Some(("inbox_wait", 1_000)));
        // An end of a call that is not known ends no other.
        o.end(1, said("Read", "z"));
        assert!(o.line(1, t + 40 * S).is_some());
        o.end(1, said("inbox_wait", "a"));
        assert_eq!(o.line(1, t + 40 * S), None);
    }

    #[test]
    fn a_call_without_an_id_goes_at_the_next_start_and_an_end_without_one_ends_all() {
        let (mut o, t) = (OpenCalls::default(), Instant::now());
        o.start(1, said("One", ""), t, 1);
        o.start(1, said("Two", "b"), t, 2);
        o.end(1, said("Two", "b"));
        assert_eq!(o.line(1, t + 60 * S), None, "One went at Two's start");
        o.start(1, said("One", "a"), t, 1);
        o.start(1, said("Two", "b"), t, 2);
        o.end(1, Said::default());
        assert_eq!(o.line(1, t + 60 * S), None);
    }

    #[test]
    fn at_most_sixteen_calls_are_kept_and_another_process_starts_with_none() {
        let (mut o, t) = (OpenCalls::default(), Instant::now());
        let ids: Vec<String> = (0..40).map(|i| format!("c{i}")).collect();
        for id in &ids {
            o.start(1, said("Read", id), t, 1);
        }
        assert_eq!(o.calls.len(), MAX_CALLS);
        assert_eq!(o.calls[0].id.as_deref(), Some("c24"));
        assert_eq!(o.line(2, t + 60 * S), None);
        o.start(2, Said::default(), t, 1);
        assert!(o.calls.is_empty());
    }

    #[test]
    fn only_a_short_single_line_is_a_tools_name() {
        let (mut o, t) = (OpenCalls::default(), Instant::now());
        for bad in ["", " ", "a\nb", "a\tb", &"x".repeat(65)] {
            o.start(1, said(bad, "a"), t, 1);
            assert!(o.calls.is_empty(), "{bad:?}");
        }
        o.start(1, said("Ba\u{202e}sh", &"i".repeat(129)), t, 1);
        assert_eq!(o.line(1, t + 10 * S), Some(("Ba\\u{202e}sh", 1)));
        assert_eq!(o.calls[0].id, None, "an id too long is none");
    }
}
