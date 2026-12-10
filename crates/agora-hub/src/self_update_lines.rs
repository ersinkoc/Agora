//! ADR-0166 step 3: a running updater's output lines, relayed from the node that runs it to the owner's windows only, memory only.
//!
//! A line arrives as an `AGENT_SELF_UPDATE_OUTPUT` frame on a node link that agreed `agent.self_update.v1`. The node is not trusted
//! with it: the line is bounded again here ([`bounded`]), named after the link's node, never the frame's, and a link may pass only so
//! many ([`LinkGate`]). What passes goes to every owner window that is connected now ([`Relay`]); a window that reads too slowly
//! loses lines, never holds the node up. Nothing here reaches the event store: the run's outcome is the stored
//! `AgentSelfUpdateFinished`.

use std::collections::HashMap;
use std::sync::Arc;

use agora_protocol::frame::{kinds, Frame, STREAM_EVENTS};
use agora_protocol::v1;
use prost::Message;

/// Lines the relay holds for its windows; a window further behind loses the oldest.
pub const RELAY_DEPTH: usize = 512;
/// The longest line passed on, in bytes (the node's own bound; a node that sends more is cut here).
pub const MAX_LINE: usize = 512;
/// The most lines one update passes (the node's own bound).
pub const MAX_LINES: u64 = 400;
/// The longest update id taken (the node's own are `su-<ms>-<n>`).
const MAX_ID: usize = 64;
/// One link's pace: this many lines at once, then [`PER_SECOND`].
const BURST: f64 = 100.0;
const PER_SECOND: f64 = 50.0;
/// Updates of one link counted at a time; past it the oldest count is forgotten.
const UPDATES_COUNTED: usize = 8;
/// Lines one window is sent per pass of its loop.
pub const PER_PASS: usize = 64;

/// The line as the hub passes it on: `node_id` the link's own node, the id checked, the text cleaned and at most [`MAX_LINE`] bytes
/// (cut on a character, `cut` then set). `None` for a line with no usable id or no text.
pub fn bounded(
    mut line: v1::AgentSelfUpdateOutput,
    node: &str,
) -> Option<v1::AgentSelfUpdateOutput> {
    let id_ok = !line.update_id.is_empty()
        && line.update_id.len() <= MAX_ID
        && line
            .update_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if !id_ok || line.seq == 0 || line.seq > MAX_LINES {
        return None;
    }
    let mut text: String = line
        .line
        .chars()
        .filter(|c| *c == '\t' || !c.is_control())
        .collect();
    if text.len() > MAX_LINE {
        let mut end = MAX_LINE;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        line.cut = true;
    }
    if text.trim().is_empty() {
        return None;
    }
    line.line = text;
    line.node_id = node.to_string();
    Some(line)
}

/// One node link's allowance: a token bucket ([`BURST`], [`PER_SECOND`]) and at most [`MAX_LINES`] for each of its last
/// [`UPDATES_COUNTED`] updates. A node that ignores its own bounds is cut off here, never relayed past them.
#[derive(Debug)]
pub struct LinkGate {
    tokens: f64,
    at_ms: u64,
    counts: HashMap<String, (u64, u64)>,
    order: u64,
}

impl LinkGate {
    pub fn new(now_ms: u64) -> Self {
        Self {
            tokens: BURST,
            at_ms: now_ms,
            counts: HashMap::new(),
            order: 0,
        }
    }

    /// Whether `line` may pass now; counts it if so.
    pub fn admit(&mut self, line: &v1::AgentSelfUpdateOutput, now_ms: u64) -> bool {
        let elapsed = now_ms.saturating_sub(self.at_ms) as f64 / 1000.0;
        self.tokens = (self.tokens + elapsed * PER_SECOND).min(BURST);
        self.at_ms = now_ms.max(self.at_ms);
        if self.tokens < 1.0 {
            return false;
        }
        if !self.counts.contains_key(&line.update_id) && self.counts.len() >= UPDATES_COUNTED {
            if let Some(oldest) = self
                .counts
                .iter()
                .min_by_key(|(_, (_, order))| *order)
                .map(|(id, _)| id.clone())
            {
                self.counts.remove(&oldest);
            }
        }
        self.order += 1;
        let order = self.order;
        let (count, _) = self
            .counts
            .entry(line.update_id.clone())
            .or_insert((0, order));
        if *count >= MAX_LINES {
            return false;
        }
        *count += 1;
        self.tokens -= 1.0;
        true
    }
}

/// The hub's relay of lines to the owner's windows: one sender, a receiver per owner window.
pub struct Relay {
    tx: tokio::sync::broadcast::Sender<Arc<Vec<u8>>>,
}

impl Default for Relay {
    fn default() -> Self {
        Self {
            tx: tokio::sync::broadcast::channel(RELAY_DEPTH).0,
        }
    }
}

impl Relay {
    /// Passes a bounded line to every owner window connected now (none: it is dropped).
    pub fn publish(&self, line: &v1::AgentSelfUpdateOutput) {
        let _ = self.tx.send(Arc::new(line.encode_to_vec()));
    }

    /// A feed for one owner window, from now on.
    pub fn feed(&self) -> WindowFeed {
        WindowFeed {
            rx: self.tx.subscribe(),
        }
    }
}

/// One owner window's lines.
pub struct WindowFeed {
    rx: tokio::sync::broadcast::Receiver<Arc<Vec<u8>>>,
}

impl WindowFeed {
    /// The frames waiting, at most [`PER_PASS`]; lines the window fell behind on are skipped.
    pub fn poll(&mut self) -> Vec<Frame> {
        let mut out = Vec::new();
        while out.len() < PER_PASS {
            match self.rx.try_recv() {
                Ok(payload) => out.push(Frame {
                    stream_id: STREAM_EVENTS,
                    kind: kinds::AGENT_SELF_UPDATE_OUTPUT,
                    seq: None,
                    payload: payload.as_ref().clone(),
                }),
                Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
        out
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn line(id: &str, seq: u64, text: &str) -> v1::AgentSelfUpdateOutput {
        v1::AgentSelfUpdateOutput {
            update_id: id.into(),
            node_id: "forged".into(),
            seq,
            stderr: false,
            line: text.into(),
            cut: false,
        }
    }

    #[test]
    fn a_line_is_named_after_its_link_cleaned_and_bounded() {
        let l = bounded(line("su-1-0", 1, "ok\u{1b}[31m red\u{7}"), "laptop").unwrap();
        assert_eq!(
            (l.node_id.as_str(), l.line.as_str(), l.cut),
            ("laptop", "ok[31m red", false)
        );
        let long = bounded(line("su-1-0", 2, &"é".repeat(400)), "laptop").unwrap();
        assert!(long.cut && long.line.len() <= MAX_LINE && long.line.chars().all(|c| c == 'é'));
        for bad in [
            line("", 1, "x"),
            line("su 1", 1, "x"),
            line(&"a".repeat(65), 1, "x"),
            line("su-1-0", 0, "x"),
            line("su-1-0", MAX_LINES + 1, "x"),
            line("su-1-0", 3, "\u{1b}\u{7}  "),
        ] {
            assert!(bounded(bad, "laptop").is_none());
        }
    }

    #[test]
    fn a_link_passes_its_burst_then_its_pace_and_at_most_its_lines_per_update() {
        let mut g = LinkGate::new(0);
        let passed = (0..1000)
            .filter(|i| g.admit(&line("su-1-0", *i + 1, "x"), 0))
            .count();
        assert_eq!(passed, BURST as usize);
        // One second later: the pace's worth.
        let passed = (0..1000)
            .filter(|_| g.admit(&line("su-1-0", 1, "x"), 1000))
            .count();
        assert_eq!(passed, PER_SECOND as usize);
        // Never more than MAX_LINES for one update, however slowly they come.
        let mut g = LinkGate::new(0);
        let passed = (0..1000u64)
            .filter(|i| g.admit(&line("su-2-0", 1, "x"), i * 1000))
            .count();
        assert_eq!(passed as u64, MAX_LINES);
        assert!(g.admit(&line("su-3-0", 1, "x"), 2_000_000));
    }

    #[test]
    fn a_window_gets_lines_from_its_start_and_a_slow_one_skips_what_it_missed() {
        let relay = Relay::default();
        relay.publish(&line("su-1-0", 1, "before"));
        let mut feed = relay.feed();
        assert!(feed.poll().is_empty());
        for seq in 1..=(RELAY_DEPTH as u64 + 20) {
            relay.publish(&line("su-1-0", seq, "x"));
        }
        let mut got = 0;
        loop {
            let frames = feed.poll();
            assert!(frames.len() <= PER_PASS);
            if frames.is_empty() {
                break;
            }
            assert!(
                frames
                    .iter()
                    .all(|f| f.stream_id == STREAM_EVENTS
                        && f.kind == kinds::AGENT_SELF_UPDATE_OUTPUT)
            );
            got += frames.len();
        }
        assert!(got <= RELAY_DEPTH && got > 0);
    }
}
