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
/// The most plan steps a line counts (Amendment A decision 1).
pub const MAX_PLAN_STEPS: u32 = 999;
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

/// A line that says nothing: the clear. A plan's count alone is a line (Amendment A decision 3); steps done of no plan are not.
pub fn is_clear(line: &AgentActivity) -> bool {
    line.tool_kind == 0
        && line.path.is_empty()
        && line.tool.is_empty()
        && line.step.is_empty()
        && line.plan_total == 0
}

/// `line` from `node`, within the protocol's limits: `node_id` set from the link, each text cut on a character boundary (`cut` set
/// when one was), an unknown tool kind read as none, `plan_total` at most [`MAX_PLAN_STEPS`] and `plan_done` at most `plan_total`
/// (`cut` is about the texts only), and `since_ms` no later than `now_ms`. `None`: no agent id, or one too long.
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
    line.plan_total = line.plan_total.min(MAX_PLAN_STEPS);
    line.plan_done = line.plan_done.min(line.plan_total);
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

    /// How long from `now_ms` until a waiting line is due; `None` when none waits.
    pub fn due_in(&self, now_ms: u64) -> Option<std::time::Duration> {
        self.waits()
            .then(|| std::time::Duration::from_millis(self.due_at.saturating_sub(now_ms)))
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

    /// t-19067: the link sleeps as long as this says, so it is never longer than the next waiting line has to wait.
    #[test]
    fn the_link_is_told_how_long_its_next_line_waits() {
        let mut l = LinkLines::default();
        assert_eq!(l.due_in(0), None);
        assert!(l.take(line("a1", "one"), 1_000).is_some());
        assert_eq!(l.due_in(1_000), None, "nothing waits");
        assert!(l.take(line("a1", "two"), 1_010).is_none());
        let wait = l.due_in(1_010).unwrap();
        let due = 1_010 + u64::try_from(wait.as_millis()).unwrap();
        assert_eq!(due, 1_000 + RATE_MS);
        assert!(l.due(due - 1).is_empty());
        assert_eq!(l.due(due).len(), 1);
        assert_eq!(l.due_in(due), None);
        // Overdue is now, never below nothing.
        l.take(line("a1", "three"), due + 1);
        assert_eq!(
            l.due_in(due + 10 * RATE_MS),
            Some(std::time::Duration::ZERO)
        );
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

    #[test]
    fn exact_limits_preserve_the_line_and_an_existing_cut_mark() {
        let full = AgentActivity {
            agent_id: "é".repeat(64),
            node_id: "n".into(),
            path: "é".repeat(128),
            tool: "ü".repeat(32),
            step: "界".repeat(120),
            since_ms: 10,
            ..Default::default()
        };
        for cut in [false, true] {
            let input = AgentActivity {
                cut,
                ..full.clone()
            };
            assert_eq!(bounded(input.clone(), "n", 10), Some(input));
        }
    }

    #[test]
    fn a_single_overlong_field_marks_the_cut_and_keeps_whole_characters() {
        // The byte limit falls inside the first or last two-byte character.
        let tail = "a".repeat(255);
        let head = "b".repeat(63);
        let step = "界".repeat(120);
        for (input, expected) in [
            (
                AgentActivity {
                    path: format!("é{tail}"),
                    ..clear("a")
                },
                AgentActivity {
                    path: tail,
                    ..clear("a")
                },
            ),
            (
                AgentActivity {
                    tool: format!("{head}é"),
                    ..clear("a")
                },
                AgentActivity {
                    tool: head,
                    ..clear("a")
                },
            ),
            (
                AgentActivity {
                    step: format!("{step}!"),
                    ..clear("a")
                },
                AgentActivity { step, ..clear("a") },
            ),
        ] {
            assert_eq!(
                bounded(input, "n", 0),
                Some(AgentActivity {
                    node_id: "n".into(),
                    cut: true,
                    ..expected
                })
            );
        }
    }

    #[test]
    fn a_plans_counts_are_clamped_and_alone_are_a_line() {
        for ((done, total), expected) in [
            ((2, 5), (2, 5)),
            ((0, 1), (0, 1)),
            ((999, 999), (999, 999)),
            ((1_000, 1_000), (999, 999)),
            ((u32::MAX, u32::MAX), (999, 999)),
            ((7, 5), (5, 5)),
        ] {
            let counts = |plan_done, plan_total| AgentActivity {
                plan_done,
                plan_total,
                ..clear("a")
            };
            let got = bounded(counts(done, total), "n", 0).unwrap();
            assert!(!is_clear(&got), "{done} of {total}");
            // No text was cut, so the line does not say one was.
            assert_eq!(
                got,
                AgentActivity {
                    node_id: "n".into(),
                    ..counts(expected.0, expected.1)
                }
            );
        }
        // Steps done of no plan: beside a tool call they are dropped, alone they are the clear.
        let beside = AgentActivity {
            plan_done: 3,
            ..line("a", "p")
        };
        assert_eq!(bounded(beside, "n", 100).unwrap().plan_done, 0);
        let alone = bounded(
            AgentActivity {
                plan_done: 3,
                since_ms: 9,
                ..clear("a")
            },
            "n",
            100,
        )
        .unwrap();
        assert!(is_clear(&alone));
        assert_eq!((alone.plan_done, alone.since_ms), (0, 0));
    }

    #[test]
    fn activity_and_clear_frames_round_trip_without_an_event_sequence() {
        let counted = AgentActivity {
            plan_done: 2,
            plan_total: 5,
            ..clear("a")
        };
        for input in [line("a", ""), counted, clear("a")] {
            let expected = AgentActivity {
                node_id: "n".into(),
                ..input.clone()
            };
            let activity = bounded(input, "n", 100).unwrap();
            assert_eq!(activity, expected);
            let frame = frame_of(&activity);
            assert_eq!(frame.stream_id, STREAM_EVENTS);
            assert_eq!(frame.kind, kinds::AGENT_ACTIVITY);
            assert_eq!(frame.seq, None);
            assert_eq!(
                AgentActivity::decode(frame.payload.as_slice()).unwrap(),
                expected
            );
        }
    }

    #[test]
    fn staggered_turns_keep_the_earliest_deadline_and_the_newest_line() {
        let mut link = LinkLines::default();
        for (agent, at) in [("a", 0), ("b", 100), ("c", 200)] {
            assert!(link.take(line(agent, "first"), at).is_some());
        }
        // Neither the first nor the last arrival has the earliest turn.
        for agent in ["b", "a", "c"] {
            assert_eq!(link.take(line(agent, "next"), 300), None);
        }
        assert!(link.due(1_999).is_empty());
        assert_eq!(link.take(clear("a"), 2_000), None);
        assert_eq!(link.due(2_000), [clear("a")]);
        assert!(link.due(2_099).is_empty());
        assert_eq!(link.due(2_100), [line("b", "next")]);
        assert_eq!(link.due(2_200), [line("c", "next")]);
        assert!(!link.waits());
    }

    #[test]
    fn equal_timestamps_and_the_last_millisecond_still_wait() {
        for at in [0, 1_999] {
            let mut link = LinkLines::default();
            assert!(link.take(line("a", "first"), 0).is_some());
            assert_eq!(link.take(clear("a"), at), None);
            assert_eq!(link.due(2_000), [clear("a")]);
        }
    }

    #[test]
    fn retrying_an_older_line_does_not_replace_a_waiting_clear_or_delay_another_agent() {
        let mut link = LinkLines::default();
        let a = link.take(line("a", "old"), 0).unwrap();
        link.retry(vec![a.clone()], 0);
        let b = link.take(line("b", "late"), 100).unwrap();
        link.retry(vec![b.clone()], 100);
        assert_eq!(link.take(clear("a"), 200), None);
        link.retry(vec![a], 200);
        assert_eq!(link.due(2_000), [clear("a")]);
        assert_eq!(link.due(2_100), [b]);
        assert!(!link.waits());
    }

    #[test]
    fn replacing_a_pending_retry_gives_the_new_line_its_full_retry_count() {
        let mut link = LinkLines::default();
        let old = link.take(line("a", "old"), 0).unwrap();
        link.retry(vec![old], 0);
        let new = line("a", "new");
        assert_eq!(link.take(new.clone(), 1), None);
        assert_eq!(link.due(RATE_MS), std::slice::from_ref(&new));
        for turn in 1..=u64::from(MAX_RETRIES) {
            link.retry(vec![new.clone()], turn * RATE_MS);
            assert_eq!(link.due((turn + 1) * RATE_MS), std::slice::from_ref(&new));
        }
        link.retry(vec![new], (u64::from(MAX_RETRIES) + 1) * RATE_MS);
        assert!(!link.waits());
    }

    #[test]
    fn deadlines_saturate_without_releasing_a_later_agent_early() {
        for retry in [false, true] {
            let mut link = LinkLines::default();
            let start = u64::MAX - 1_999;
            let sent = link.take(line("a", "first"), start).unwrap();
            if retry {
                link.retry(vec![sent], start);
            } else {
                assert!(link.take(line("a", "next"), start + 1).is_none());
            }
            assert!(link.waits());
            assert!(link.due(u64::MAX - 1).is_empty());
            assert_eq!(
                link.due(u64::MAX),
                [line("a", if retry { "first" } else { "next" })]
            );
        }
        let mut link = LinkLines::default();
        for (agent, at) in [("a", u64::MAX - 2_001), ("b", u64::MAX - 1_999)] {
            assert!(link.take(line(agent, "first"), at).is_some());
            assert!(link.take(clear(agent), at + 1).is_none());
        }
        assert_eq!(link.due(u64::MAX - 1), [clear("a")]);
        assert_eq!(link.due(u64::MAX), [clear("b")]);
    }

    #[test]
    fn idle_cleanup_keeps_pending_and_still_paced_agents() {
        let mut link = LinkLines::default();
        for (agent, at) in [("idle", 0), ("pending", 0), ("recent", 1)] {
            assert!(link.take(line(agent, "first"), at).is_some());
        }
        assert!(link.take(clear("pending"), 2).is_none());
        link.forget_idle(2_000);
        assert!(!link.sent_at.contains_key("idle"));
        assert_eq!(link.sent_at.get("pending"), Some(&0));
        assert_eq!(link.sent_at.get("recent"), Some(&1));
        assert_eq!(link.due(2_000), [clear("pending")]);
    }

    #[test]
    fn a_later_retry_keeps_the_first_agents_turn() {
        let mut link = LinkLines::default();
        for (agent, at) in [("a", 0), ("b", 100)] {
            let sent = link.take(line(agent, "retry"), at).unwrap();
            link.retry(vec![sent], at);
        }
        assert_eq!(link.due(2_000), [line("a", "retry")]);
        assert_eq!(link.due(2_100), [line("b", "retry")]);
    }
}
