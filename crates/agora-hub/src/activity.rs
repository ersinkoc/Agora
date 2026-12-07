//! ADR-0161 (the hub step): an agent's one-line activity, from its node to the windows that see the agent's state.
//!
//! A node sends `AgentActivity` as a memory-only frame (`AGENT_ACTIVITY`, events stream) on a link that agreed on
//! `agent.activity.v1`. The hub:
//! - takes it only on such a link, sets `node_id` from the link and re-applies the protocol's limits ([`bounded`]): a node is not
//!   trusted to have cut;
//! - paces it per link, at most one line per agent every [`RATE_MS`]: a line over the rate replaces the one waiting, so the newest
//!   (a clear included) always goes through at its turn ([`LinkLines`]);
//! - keeps the last line in the projection beside the agent's state (`AgentView::activity`), for a running agent of that node only.
//!   It is never an event, never in the store and never replicated: a hub restart or a takeover starts with none;
//! - clears it at the agent's `AgentStarted`, `AgentExited` and `AgentInterrupted`, at its node's start, and at the end of the link
//!   that set it (a newer link of the same node keeps its own lines);
//! - sends it to each window that sees the agent's state ([`Feed`]), and in `AgentSnapshot.activity` (63).
//!
//! `since_ms` stays the node's clock, as the protocol says; the hub only clamps it to its own now, so a node clock ahead of the hub's
//! never shows a line that started in the future.
//!
//! Cost (ADR-0022): a window's loop reads one atomic per [`LOOK`] while nothing changed; on a change it takes the hub's lock once and
//! walks the agents' versions (no allocation for agents whose line did not change). A node's frames reach the hub's lock at most once
//! per agent per [`RATE_MS`].

use std::collections::HashMap;
use std::time::Duration;

use agora_protocol::frame::{kinds, Frame, STREAM_EVENTS};
use agora_protocol::v1::{AgentActivity, ToolKind};
use prost::Message;

/// The most often one agent's line moves on the hub (the node paces the same way; the hub does not trust it to).
pub const RATE_MS: u64 = 2_000;
/// The protocol's limits (`docs/specs/protocol.md`, "An agent's activity line").
pub const MAX_PATH_BYTES: usize = 256;
pub const MAX_TOOL_BYTES: usize = 64;
pub const MAX_STEP_CHARS: usize = 120;
/// A local agent id longer than this is no agent of the node: the frame is dropped.
pub const MAX_AGENT_ID_BYTES: usize = 128;
/// The most agents one link keeps a pace for (a node runs far fewer); a frame for one more is dropped.
pub const MAX_LINK_AGENTS: usize = 4_096;
/// How often a window looks for changed lines.
pub const LOOK: Duration = Duration::from_millis(250);
/// How many turns a line the hub could not keep yet is tried again (its agent's `AgentStarted` may still be in a later batch, or in
/// the replay after a gap): about 30 s.
pub const MAX_RETRIES: u8 = 15;
/// How many looks a window defers a line for an agent its scope has not met yet (its `AgentStarted` not read yet): about 2 s.
pub const MAX_DEFERRED_LOOKS: u32 = 8;

/// A line that says nothing: the clear.
pub fn is_clear(line: &AgentActivity) -> bool {
    line.tool_kind == 0 && line.path.is_empty() && line.tool.is_empty() && line.step.is_empty()
}

/// `line` from `node`, within the protocol's limits: `node_id` set from the link, each text cut on a character boundary (`cut` set
/// when one was), an unknown tool kind read as none, and `since_ms` no later than `now_ms`. `None`: no agent id, or one too long.
pub fn bounded(mut line: AgentActivity, node: &str, now_ms: u64) -> Option<AgentActivity> {
    if line.agent_id.is_empty() || line.agent_id.len() > MAX_AGENT_ID_BYTES {
        return None;
    }
    line.node_id = node.to_string();
    if ToolKind::try_from(line.tool_kind).is_err() {
        line.tool_kind = ToolKind::Unspecified as i32;
    }
    let a = keep_end(&mut line.path, MAX_PATH_BYTES);
    let b = keep_start(&mut line.tool, MAX_TOOL_BYTES);
    let c = keep_chars(&mut line.step, MAX_STEP_CHARS);
    line.cut |= a || b || c;
    line.since_ms = line.since_ms.min(now_ms);
    if is_clear(&line) {
        // A clear says nothing else.
        return Some(AgentActivity {
            agent_id: line.agent_id,
            node_id: line.node_id,
            ..Default::default()
        });
    }
    Some(line)
}

fn keep_end(s: &mut String, max: usize) -> bool {
    if s.len() <= max {
        return false;
    }
    let mut at = s.len() - max;
    while !s.is_char_boundary(at) {
        at += 1;
    }
    s.drain(..at);
    true
}

fn keep_start(s: &mut String, max: usize) -> bool {
    if s.len() <= max {
        return false;
    }
    let mut at = max;
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    s.truncate(at);
    true
}

fn keep_chars(s: &mut String, max: usize) -> bool {
    match s.char_indices().nth(max) {
        Some((at, _)) => {
            s.truncate(at);
            true
        }
        None => false,
    }
}

/// One link's pace: when each agent's line last went to the hub, and the newest line waiting for its turn. Lives in the link's own
/// task, so a node's frames never contend for the hub's lock more than once per agent per [`RATE_MS`].
#[derive(Default)]
pub struct LinkLines {
    sent_at: HashMap<String, u64>,
    waiting: HashMap<String, AgentActivity>,
    /// Lines the hub could not keep yet: the tries each agent's has left ([`LinkLines::retry`]).
    retries: HashMap<String, u8>,
    /// The earliest time a waiting line is due; 0 when none waits.
    due_at: u64,
}

impl LinkLines {
    /// A line the link just read (already [`bounded`]): `Some` when it goes to the hub now, else it waits (replacing an older waiting
    /// one), or is dropped when the link already paces [`MAX_LINK_AGENTS`] other agents.
    pub fn take(&mut self, line: AgentActivity, now_ms: u64) -> Option<AgentActivity> {
        // A new line from the node: whatever was being tried again for the agent is older.
        self.retries.remove(&line.agent_id);
        let last = self.sent_at.get(&line.agent_id).copied();
        // A clock set back counts as time passed.
        let waits = last.is_some_and(|at| now_ms >= at && now_ms - at < RATE_MS);
        if !waits && !self.waiting.contains_key(&line.agent_id) {
            if last.is_none() && self.sent_at.len() >= MAX_LINK_AGENTS {
                self.forget_idle(now_ms);
                if self.sent_at.len() >= MAX_LINK_AGENTS {
                    return None;
                }
            }
            self.sent_at.insert(line.agent_id.clone(), now_ms);
            return Some(line);
        }
        if !self.waiting.contains_key(&line.agent_id) && self.waiting.len() >= MAX_LINK_AGENTS {
            return None;
        }
        let at = last.map_or(now_ms, |at| at.saturating_add(RATE_MS));
        self.due_at = if self.due_at == 0 {
            at
        } else {
            self.due_at.min(at)
        };
        self.waiting.insert(line.agent_id.clone(), line);
        None
    }

    /// Whether a line waits (cheap: the link asks on every turn of its loop, and reads its clock only then).
    pub fn waits(&self) -> bool {
        self.due_at != 0
    }

    /// The lines the hub could not keep yet ([`crate::hub::Hub::take_activity`] gives them back: their agent is not known or not
    /// running there yet, as when its `AgentStarted` is still in a later batch). The node sends a line once per link, so the hub
    /// tries each again at its agent's next turn, at most [`MAX_RETRIES`] times, unless a newer line for the agent waits already.
    pub fn retry(&mut self, unkept: Vec<AgentActivity>, now_ms: u64) {
        for line in unkept {
            if self.waiting.contains_key(&line.agent_id) || self.waiting.len() >= MAX_LINK_AGENTS {
                continue;
            }
            if !self.retries.contains_key(&line.agent_id) && self.retries.len() >= MAX_LINK_AGENTS {
                // The tries of agents whose line was kept, or that went quiet: only a waiting line's count still matters.
                let waiting = &self.waiting;
                self.retries.retain(|agent, _| waiting.contains_key(agent));
            }
            let left = self
                .retries
                .entry(line.agent_id.clone())
                .or_insert(MAX_RETRIES);
            if *left == 0 {
                self.retries.remove(&line.agent_id);
                continue;
            }
            *left -= 1;
            let at = now_ms.saturating_add(RATE_MS);
            self.due_at = if self.due_at == 0 {
                at
            } else {
                self.due_at.min(at)
            };
            self.waiting.insert(line.agent_id.clone(), line);
        }
    }

    /// The waiting lines whose turn has come, each the newest for its agent. Cheap when none is due.
    pub fn due(&mut self, now_ms: u64) -> Vec<AgentActivity> {
        if self.due_at == 0 || now_ms < self.due_at {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut next = 0u64;
        let sent_at = &mut self.sent_at;
        self.waiting.retain(|agent, line| {
            let at = sent_at
                .get(agent)
                .map_or(now_ms, |at| at.saturating_add(RATE_MS));
            if now_ms >= at {
                sent_at.insert(agent.clone(), now_ms);
                out.push(std::mem::take(line));
                false
            } else {
                next = if next == 0 { at } else { next.min(at) };
                true
            }
        });
        self.due_at = next;
        out
    }

    /// Lets go of the agents whose last line is older than [`RATE_MS`] and that have none waiting: their next line goes at once anyway.
    fn forget_idle(&mut self, now_ms: u64) {
        let waiting = &self.waiting;
        self.sent_at.retain(|agent, at| {
            waiting.contains_key(agent) || (now_ms >= *at && now_ms - *at < RATE_MS)
        });
    }
}

/// The frame a window gets for one agent's line (or its clear: the agent named, nothing else).
pub fn frame_of(line: &AgentActivity) -> Frame {
    Frame {
        stream_id: STREAM_EVENTS,
        kind: kinds::AGENT_ACTIVITY,
        seq: None,
        payload: line.encode_to_vec(),
    }
}

/// Whether a window is sent an agent's line: the agent's state goes to it, or not, or its scope has not met the agent yet (the
/// window has not read the agent's `AgentStarted`, which the hub published before it kept the line).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sees {
    Yes,
    No,
    NotMetYet,
}

/// What a window was sent of the lines: the version it read up to. A window that got a snapshot starts at the version of the view
/// the snapshot was made from ([`Feed::after_snapshot`]), so what changed after it (a clear included) is sent and nothing before it
/// again. A window with no snapshot of that view (one that resumed from its position, or got a kept legacy refresh) starts at 0
/// ([`Feed::default`]): it is sent every line and every clear there is (at most one per agent the hub knows), so no line it held
/// stays. A line for an agent the window's scope has not met yet is looked at again, for at most [`MAX_DEFERRED_LOOKS`] looks (the
/// lines that changed after it are sent again with it: a window takes a repeat as it is).
#[derive(Debug, Default)]
pub struct Feed {
    seen: u64,
    next_look: Option<tokio::time::Instant>,
    deferred_looks: u32,
}

impl Feed {
    /// The feed of a window just sent a snapshot of a view whose lines were at `version` (`View::activity_version`).
    pub fn after_snapshot(version: u64) -> Self {
        Self {
            seen: version,
            ..Self::default()
        }
    }

    /// The lines that changed since the last call, as frames, for the agents `visible` lets through (the window's scope, by the
    /// agent's hub-wide key). Empty, after one atomic read and without the hub's lock, while nothing changed; empty too when the last
    /// look was less than [`LOOK`] ago.
    pub fn poll(&mut self, hub: &crate::hub::Hub, visible: impl Fn(&str) -> Sees) -> Vec<Frame> {
        let bell = hub.activity_bell();
        if bell == self.seen {
            return Vec::new();
        }
        let now = tokio::time::Instant::now();
        if self.next_look.is_some_and(|at| now < at) {
            return Vec::new();
        }
        self.next_look = Some(now + LOOK);
        if bell < self.seen {
            // Never expected (the version only grows); read every line again rather than miss one.
            self.seen = 0;
        }
        let (lines, version, deferred) = hub.activity_after(self.seen, visible);
        match deferred {
            Some(oldest) if self.deferred_looks < MAX_DEFERRED_LOOKS => {
                self.deferred_looks += 1;
                self.seen = oldest.saturating_sub(1);
            }
            _ => {
                self.deferred_looks = 0;
                self.seen = version;
            }
        }
        lines.iter().map(frame_of).collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn line(agent: &str, path: &str) -> AgentActivity {
        AgentActivity {
            agent_id: agent.into(),
            tool_kind: ToolKind::Edit as i32,
            path: path.into(),
            since_ms: 100,
            ..Default::default()
        }
    }

    fn clear(agent: &str) -> AgentActivity {
        AgentActivity {
            agent_id: agent.into(),
            ..Default::default()
        }
    }

    #[test]
    fn the_hub_sets_the_node_and_cuts_again_on_character_boundaries() {
        let mut l = line("a1", &format!("{}é/src/lib.rs", "x".repeat(300)));
        l.node_id = "someone-else".into();
        l.tool = "ü".repeat(40);
        l.step = "ş".repeat(130);
        l.since_ms = 9_000;
        let b = bounded(l, "n1", 5_000).unwrap();
        assert_eq!(b.node_id, "n1", "the link decides the node, not the body");
        assert!(b.path.len() <= MAX_PATH_BYTES && b.path.ends_with("/src/lib.rs"));
        assert!(b.tool.len() <= MAX_TOOL_BYTES && b.tool.chars().all(|c| c == 'ü'));
        assert_eq!(b.step.chars().count(), MAX_STEP_CHARS);
        assert!(b.cut);
        assert_eq!(
            b.since_ms, 5_000,
            "a start ahead of the hub's clock is clamped to now"
        );
        // Within the limits nothing is cut; an unknown kind reads as none.
        let mut ok = line("a1", "src/lib.rs");
        ok.tool_kind = 999;
        let b = bounded(ok, "n1", 5_000).unwrap();
        assert!(!b.cut && b.path == "src/lib.rs" && b.tool_kind == 0 && b.since_ms == 100);
        // No agent, or an id too long to be one: dropped.
        assert!(bounded(line("", "p"), "n1", 1).is_none());
        assert!(bounded(line(&"a".repeat(MAX_AGENT_ID_BYTES + 1), "p"), "n1", 1).is_none());
        // A clear carries nothing but the agent and the node.
        let mut c = clear("a1");
        c.since_ms = 7;
        c.cut = true;
        assert_eq!(
            bounded(c, "n1", 9),
            Some(AgentActivity {
                agent_id: "a1".into(),
                node_id: "n1".into(),
                ..Default::default()
            })
        );
    }

    #[test]
    fn one_line_per_agent_per_two_seconds_and_the_newest_waits_its_turn() {
        let mut l = LinkLines::default();
        assert_eq!(l.take(line("a", "1"), 1_000), Some(line("a", "1")));
        // Over the rate: it waits, and a newer one replaces it.
        assert_eq!(l.take(line("a", "2"), 1_500), None);
        assert_eq!(l.take(line("a", "3"), 1_800), None);
        // Another agent has its own turn.
        assert_eq!(l.take(line("b", "1"), 1_900), Some(line("b", "1")));
        assert!(l.due(2_999).is_empty(), "not due yet");
        assert_eq!(l.due(3_000), vec![line("a", "3")]);
        assert!(l.due(3_001).is_empty());
        // A line that comes after its turn passed goes at once; one right after it waits again.
        assert_eq!(l.take(line("a", "4"), 5_000), Some(line("a", "4")));
        assert_eq!(l.take(line("a", "5"), 5_001), None);
        assert_eq!(l.due(7_000), vec![line("a", "5")]);
    }

    #[test]
    fn a_clear_over_the_rate_is_never_lost() {
        let mut l = LinkLines::default();
        assert!(l.take(line("a", "1"), 1_000).is_some());
        assert_eq!(l.take(clear("a"), 1_100), None);
        assert_eq!(l.due(3_000), vec![clear("a")]);
        // A line that comes while one waits does not jump the queue: the newest waiting wins at the turn.
        assert!(l.take(line("a", "2"), 3_100).is_none());
        assert!(l.take(clear("a"), 3_200).is_none());
        assert_eq!(l.due(5_000), vec![clear("a")]);
    }

    #[test]
    fn a_clock_set_back_counts_as_time_passed() {
        let mut l = LinkLines::default();
        assert!(l.take(line("a", "1"), 10_000).is_some());
        assert!(l.take(line("a", "2"), 5_000).is_some());
        assert!(l.take(line("a", "3"), 5_100).is_none());
        assert_eq!(l.due(7_000), vec![line("a", "3")]);
    }

    #[test]
    fn a_link_paces_a_bounded_number_of_agents() {
        let mut l = LinkLines::default();
        for i in 0..MAX_LINK_AGENTS {
            assert!(l.take(line(&format!("a{i}"), "p"), 1_000).is_some());
        }
        // One more while every other one is within its turn: dropped.
        assert!(l.take(line("late", "p"), 1_500).is_none());
        assert!(l.due(10_000).is_empty());
        // Once their turns passed, the idle ones are let go and a new agent fits.
        assert!(l.take(line("late", "p"), 5_000).is_some());
    }
}
