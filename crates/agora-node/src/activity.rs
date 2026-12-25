//! ADR-0161: what each chat agent is doing now, in one line, for the hub (and through it the windows that see the agent's state).
//!
//! The line comes from the agent's chat board, never from a terminal screen ([`crate::chat::ChatBoard::activities`]): the tool call
//! of the current turn that runs (its kind and first path, or an adapter's tool name), else the plan step in progress; nothing while
//! the agent is not in a turn. ADR-0161 Amendment A: beside it, the counts of the plan this turn reported (its steps done and all its
//! steps), which are a line on their own while the turn has a plan and nothing else to say. The line is redacted as a follower is
//! shown the entry it comes from, then cut here to the protocol's limits.
//!
//! ADR-0161 Amendment B: a terminal agent's line is the tool its hooks said still runs ([`crate::tool_calls`]), given by the supervisor
//! through [`Activity::with_tools`]. A running call its transcript already gives wins; a plan's counts stay beside either.
//!
//! The link sends it as a memory-only frame (`AGENT_ACTIVITY`, events stream), never as an event, and only on a link that agreed on
//! `agent.activity.v1`. Each link has its own [`Pacer`]: at most one frame per agent every [`RATE_MS`], carrying the newest line; a
//! line equal to the last one sent on that link is not sent again, and a new link (a welcome) starts with nothing sent, so the first
//! look sends every line there is. The link looks every [`POLL`], off the chat path.
//!
//! Cost (ADR-0022): one look takes the board's lock once and walks back each working agent's ring to its turn's start (at most
//! [`crate::chat::MAX_ENTRIES`] entries), redacting at most two entries per working agent. The supervisor is
//! asked without waiting for it (a launch can hold it): while it is busy the last tools stand.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agora_protocol::v1::AgentActivity;

/// The most often one agent's line is sent on a link.
pub const RATE_MS: u64 = 2_000;
/// How often the link looks at the lines.
pub const POLL: Duration = Duration::from_millis(500);
/// The protocol's limits (`docs/specs/protocol.md`): a path keeps its end, a tool name its start, a plan step its first characters.
pub const MAX_PATH_BYTES: usize = 256;
pub const MAX_TOOL_BYTES: usize = 64;
pub const MAX_STEP_CHARS: usize = 120;

/// One agent's line as its chat board holds it: redacted already, not cut yet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Raw {
    /// `ToolKind` of the running call, `UNSPECIFIED` for a plan step or a call without a kind.
    pub tool_kind: i32,
    pub path: String,
    /// An adapter's tool name, for a call without a kind.
    pub tool: String,
    pub step: String,
    /// When the call started (node clock); 0 for a plan step, whose line starts when it is first seen.
    pub started_ms: u64,
    /// ADR-0161 Amendment A: this turn's plan's steps whose status is COMPLETED, and all its steps (at most
    /// [`crate::chat::MAX_PLAN_STEPS`]); 0 and 0 when the turn reported no plan.
    pub plan_done: u32,
    pub plan_total: u32,
}

/// `raw` within the protocol's limits, each cut on a character boundary and marked `cut`; `agent_id` and `since_ms` unset.
pub fn cut(raw: &Raw) -> AgentActivity {
    let (path, a) = keep_end(&raw.path, MAX_PATH_BYTES);
    let (tool, b) = keep_start(&raw.tool, MAX_TOOL_BYTES);
    let (step, c) = keep_chars(&raw.step, MAX_STEP_CHARS);
    AgentActivity {
        tool_kind: raw.tool_kind,
        path: path.to_string(),
        tool: tool.to_string(),
        step: step.to_string(),
        cut: a || b || c,
        plan_total: raw.plan_total,
        plan_done: raw.plan_done.min(raw.plan_total),
        ..Default::default()
    }
}

/// A line that says nothing: the clear. A plan's counts alone are a line (ADR-0161 Amendment A).
pub fn is_clear(line: &AgentActivity) -> bool {
    line.tool_kind == 0
        && line.path.is_empty()
        && line.tool.is_empty()
        && line.step.is_empty()
        && line.plan_total == 0
}

/// Whether two lines say the same thing apart from the plan's counts: a step marked done does not restart the line's time.
/// Field by field, so the look copies nothing.
/// A new `AgentActivity` field must be added here, unless it may change without restarting the line's time.
fn same_words(a: &AgentActivity, b: &AgentActivity) -> bool {
    a.agent_id == b.agent_id
        && a.node_id == b.node_id
        && a.tool_kind == b.tool_kind
        && a.path == b.path
        && a.tool == b.tool
        && a.step == b.step
        && a.cut == b.cut
}

fn keep_end(s: &str, max: usize) -> (&str, bool) {
    if s.len() <= max {
        return (s, false);
    }
    let mut at = s.len() - max;
    while !s.is_char_boundary(at) {
        at += 1;
    }
    (&s[at..], true)
}

fn keep_start(s: &str, max: usize) -> (&str, bool) {
    if s.len() <= max {
        return (s, false);
    }
    let mut at = max;
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    (&s[..at], true)
}

fn keep_chars(s: &str, max: usize) -> (&str, bool) {
    match s.char_indices().nth(max) {
        Some((at, _)) => (&s[..at], true),
        None => (s, false),
    }
}

/// The terminal agents' running tools, or `None` while the supervisor is busy.
type Tools = Box<dyn Fn() -> Option<Vec<crate::tool_calls::Line>> + Send + Sync>;

/// The node's lines: its chat board, and when each agent's current line was first seen (kept across links, so a plan step's
/// `since_ms` does not move when the link comes back).
pub struct Activity {
    board: Arc<crate::chat::ChatBoard>,
    seen: Mutex<HashMap<String, (AgentActivity, u64)>>,
    tools: Option<Tools>,
    last_tools: Mutex<Vec<crate::tool_calls::Line>>,
}

impl Activity {
    pub fn new(board: Arc<crate::chat::ChatBoard>) -> Self {
        Self {
            board,
            seen: Mutex::new(HashMap::new()),
            tools: None,
            last_tools: Mutex::default(),
        }
    }

    /// ADR-0161 Amendment B: `tools` gives the terminal agents' running tools; it must not wait for a lock.
    pub fn with_tools(
        mut self,
        tools: impl Fn() -> Option<Vec<crate::tool_calls::Line>> + Send + Sync + 'static,
    ) -> Self {
        self.tools = Some(Box::new(tools));
        self
    }

    /// `all` with the terminal agents' tools: a call the board gives is kept, a plan step gives way to the tool as it does to a call.
    fn add_tools(&self, all: &mut Vec<(agora_core::AgentId, Raw)>) {
        let Some(tools) = &self.tools else {
            return;
        };
        let mut last = self.last_tools.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(now) = tools() {
            *last = now;
        }
        for line in last.iter() {
            let at = match all.iter().position(|(agent, _)| *agent == line.agent) {
                Some(at) => at,
                None => {
                    all.push((line.agent.clone(), Raw::default()));
                    all.len() - 1
                }
            };
            let raw = &mut all[at].1;
            if raw.tool_kind == 0 && raw.tool.is_empty() {
                *raw = Raw {
                    tool: self.board.redact_text(&line.tool),
                    started_ms: line.since_ms,
                    plan_done: raw.plan_done,
                    plan_total: raw.plan_total,
                    ..Raw::default()
                };
            }
        }
    }

    /// Every agent on the board that has a line now, with it, cut and with `since_ms`. An agent not listed has none: the [`Pacer`]
    /// sends the clear for an agent it sent a line to.
    pub fn lines(&self, now_ms: u64) -> Vec<AgentActivity> {
        let mut all = self.board.activities();
        self.add_tools(&mut all);
        self.lines_from(all, now_ms)
    }

    fn lines_from(&self, all: Vec<(agora_core::AgentId, Raw)>, now_ms: u64) -> Vec<AgentActivity> {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::with_capacity(all.len());
        for (agent, raw) in all {
            let mut line = cut(&raw);
            if is_clear(&line) {
                continue;
            }
            line.agent_id = agent.as_str().to_string();
            let since = match seen.get(&line.agent_id) {
                _ if raw.started_ms > 0 => raw.started_ms,
                Some((before, since)) if same_words(before, &line) => *since,
                _ => now_ms,
            };
            seen.insert(line.agent_id.clone(), (line.clone(), since));
            line.since_ms = since;
            out.push(line);
        }
        seen.retain(|agent, _| out.iter().any(|l| l.agent_id == *agent));
        out
    }
}

/// What one link sent: each agent's last line and when. A new link starts empty (nothing sent reads as no line).
#[derive(Default)]
pub struct Pacer {
    sent: HashMap<String, (AgentActivity, u64)>,
}

impl Pacer {
    /// The frames due now, given every line there is (`lines`, as [`Activity::lines`] gives them): each agent whose line differs from
    /// the last one sent here, at most once per [`RATE_MS`] (a line not due yet waits for a later look, which carries the newest).
    /// An agent sent a line here that has none now (out of its turn, or gone from the board) gets the clear, at its turn too.
    pub fn due(&mut self, lines: Vec<AgentActivity>, now_ms: u64) -> Vec<AgentActivity> {
        let present: HashSet<String> = lines.iter().map(|l| l.agent_id.clone()).collect();
        let gone: Vec<AgentActivity> = self
            .sent
            .keys()
            .filter(|agent| !present.contains(*agent))
            .map(|agent| AgentActivity {
                agent_id: agent.clone(),
                ..Default::default()
            })
            .collect();
        let mut out = Vec::new();
        for line in lines.into_iter().chain(gone) {
            let last = self.sent.get(&line.agent_id);
            let same = match last {
                Some((before, _)) => *before == line,
                None => is_clear(&line),
            };
            // A clock set back counts as time passed, as the chat's own coalescing does.
            let waits = last.is_some_and(|(_, at)| now_ms >= *at && now_ms - *at < RATE_MS);
            if same || waits {
                continue;
            }
            self.sent
                .insert(line.agent_id.clone(), (line.clone(), now_ms));
            out.push(line);
        }
        self.sent
            .retain(|agent, (line, _)| present.contains(agent) || !is_clear(line));
        out
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::ToolKind;

    fn line(agent: &str, path: &str) -> AgentActivity {
        AgentActivity {
            agent_id: agent.into(),
            tool_kind: ToolKind::Edit as i32,
            path: path.into(),
            since_ms: 1,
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
    fn the_limits_cut_on_character_boundaries_and_say_so() {
        let short = cut(&Raw {
            tool_kind: ToolKind::Read as i32,
            path: "src/a.rs".into(),
            ..Default::default()
        });
        assert_eq!((short.path.as_str(), short.cut), ("src/a.rs", false));
        // A path keeps its end; the cut never splits a character (é is 2 bytes, so 256 bytes from the end fall inside one).
        let path = format!("{}é{}", "x".repeat(10), "y".repeat(255));
        let p = cut(&Raw {
            path: path.clone(),
            ..Default::default()
        });
        assert!(p.cut);
        assert_eq!(p.path, "y".repeat(255));
        let exact = cut(&Raw {
            path: "z".repeat(MAX_PATH_BYTES),
            ..Default::default()
        });
        assert!(!exact.cut);
        // A tool name keeps its start, within 64 bytes.
        let t = cut(&Raw {
            tool: format!("{}ü", "t".repeat(63)),
            ..Default::default()
        });
        assert_eq!((t.tool, t.cut), ("t".repeat(63), true));
        // A step keeps its first 120 characters, however many bytes they are.
        let s = cut(&Raw {
            step: "ş".repeat(121),
            ..Default::default()
        });
        assert_eq!((s.step.chars().count(), s.cut), (120, true));
        let whole = cut(&Raw {
            step: "ş".repeat(120),
            ..Default::default()
        });
        assert!(!whole.cut);
    }

    #[test]
    fn one_frame_per_agent_per_two_seconds_with_the_newest_line() {
        let mut p = Pacer::default();
        assert_eq!(p.due(vec![line("a", "1")], 10_000), vec![line("a", "1")]);
        // Two changes inside the window: nothing yet; the newest goes when the window is over.
        assert!(p.due(vec![line("a", "2")], 10_500).is_empty());
        assert!(p.due(vec![line("a", "3")], 11_000).is_empty());
        assert_eq!(p.due(vec![line("a", "3")], 12_000), vec![line("a", "3")]);
        // A line equal to the last one sent is never sent again.
        assert!(p.due(vec![line("a", "3")], 20_000).is_empty());
        // Each agent has its own window.
        assert_eq!(
            p.due(vec![line("a", "3"), line("b", "x")], 20_100),
            vec![line("b", "x")]
        );
    }

    #[test]
    fn a_clear_waits_its_turn_and_an_agent_gone_from_the_board_is_cleared() {
        let mut p = Pacer::default();
        assert_eq!(p.due(vec![line("a", "1"), line("b", "1")], 1_000).len(), 2);
        // a's line ends inside its window: the clear waits; b leaves the board: its clear waits too.
        assert!(p.due(vec![clear("a")], 1_500).is_empty());
        let mut later = p.due(vec![clear("a")], 3_000);
        later.sort_by(|x, y| x.agent_id.cmp(&y.agent_id));
        assert_eq!(later, vec![clear("a"), clear("b")]);
        // Sent once; a gone agent is then forgotten, and an agent with no line was never told anything.
        assert!(p.due(vec![clear("a")], 9_000).is_empty());
        assert!(!p.sent.contains_key("b"));
        assert!(p.due(vec![clear("c")], 9_000).is_empty());
    }

    #[test]
    fn a_new_link_is_sent_every_line_there_is_and_no_clears() {
        let mut first = Pacer::default();
        first.due(vec![line("a", "1"), clear("b")], 1_000);
        // The welcome of the next link: a new pacer.
        let mut next = Pacer::default();
        assert_eq!(
            next.due(vec![line("a", "1"), clear("b")], 1_100),
            vec![line("a", "1")]
        );
    }

    /// ADR-0161 Amendment B: a terminal agent's tool is a line; the board's running call wins over it, it wins over a plan step and keeps
    /// the plan's counts; while the supervisor is busy the last tools stand.
    #[test]
    fn a_terminal_agents_tool_is_its_line() {
        let tool = |agent: &str, since_ms| crate::tool_calls::Line {
            agent: agora_core::AgentId::new(agent),
            tool: "inbox_wait".into(),
            since_ms,
        };
        let answers = Mutex::new(vec![
            None,
            Some(vec![tool("a", 7), tool("b", 8), tool("c", 9)]),
        ]);
        let a = Activity::new(Arc::new(crate::chat::ChatBoard::new()))
            .with_tools(move || answers.lock().unwrap().pop().unwrap());
        for look in ["given", "busy"] {
            let mut all = vec![
                (
                    agora_core::AgentId::new("b"),
                    Raw {
                        tool_kind: ToolKind::Read as i32,
                        started_ms: 3,
                        ..Default::default()
                    },
                ),
                (
                    agora_core::AgentId::new("c"),
                    Raw {
                        step: "Write tests".into(),
                        plan_done: 2,
                        plan_total: 5,
                        ..Default::default()
                    },
                ),
            ];
            a.add_tools(&mut all);
            let lines = a.lines_from(all, 1_000);
            let of = |id: &str| lines.iter().find(|l| l.agent_id == id).unwrap();
            assert_eq!(
                (of("a").tool.as_str(), of("a").since_ms),
                ("inbox_wait", 7),
                "{look}"
            );
            assert_eq!((of("b").tool.as_str(), of("b").since_ms), ("", 3), "{look}");
            let c = of("c");
            assert_eq!(
                (c.tool.as_str(), c.step.as_str(), c.plan_done, c.plan_total),
                ("inbox_wait", "", 2, 5),
                "{look}"
            );
        }
    }

    #[test]
    fn a_line_without_a_start_keeps_the_time_it_was_first_seen() {
        let a = Activity::new(Arc::new(crate::chat::ChatBoard::new()));
        let agent = agora_core::AgentId::new("agent-1");
        let step = |s: &str| Raw {
            step: s.into(),
            ..Default::default()
        };
        let first = a.lines_from(vec![(agent.clone(), step("Write tests"))], 5_000);
        assert_eq!(first[0].since_ms, 5_000);
        // Seen again: the same start, however late (a new link included).
        let again = a.lines_from(vec![(agent.clone(), step("Write tests"))], 9_000);
        assert_eq!(again[0].since_ms, 5_000);
        // Another step starts now.
        let next = a.lines_from(vec![(agent.clone(), step("Run them"))], 9_500);
        assert_eq!(next[0].since_ms, 9_500);
        // A call says when it started.
        let call = Raw {
            tool_kind: ToolKind::Execute as i32,
            started_ms: 9_700,
            ..Default::default()
        };
        let call = a.lines_from(vec![(agent.clone(), call)], 10_000);
        assert_eq!(call[0].since_ms, 9_700);
        // No line: nothing listed, and the step's start is forgotten.
        assert!(a.lines_from(Vec::new(), 11_000).is_empty());
        let back = a.lines_from(vec![(agent, step("Run them"))], 12_000);
        assert_eq!(back[0].since_ms, 12_000);
    }

    /// ADR-0161 Amendment A: the plan's counts ride on the line, alone they are a line, and the node never sends more done than all.
    #[test]
    fn the_plans_counts_ride_on_the_line_and_alone_are_a_line() {
        let with = cut(&Raw {
            step: "Fix the bug".into(),
            plan_done: 2,
            plan_total: 5,
            ..Default::default()
        });
        assert_eq!((with.plan_done, with.plan_total), (2, 5));
        let only = cut(&Raw {
            plan_done: 9,
            plan_total: 5,
            ..Default::default()
        });
        assert_eq!((only.plan_done, only.plan_total), (5, 5));
        assert!(!is_clear(&only));
        assert!(is_clear(&cut(&Raw {
            plan_done: 0,
            plan_total: 0,
            ..Default::default()
        })));
        // Done without a total is not a plan (agent-249's boundary): a clear, as the hub reads it too.
        assert!(is_clear(&AgentActivity {
            agent_id: "agent-1".into(),
            plan_done: 3,
            ..Default::default()
        }));

        // A step marked done changes the counts, not the line's start; the frame goes out at its turn.
        let a = Activity::new(Arc::new(crate::chat::ChatBoard::new()));
        let agent = agora_core::AgentId::new("agent-1");
        let step = |done: u32| Raw {
            step: "Write tests".into(),
            plan_done: done,
            plan_total: 3,
            ..Default::default()
        };
        let first = a.lines_from(vec![(agent.clone(), step(0))], 5_000);
        let later = a.lines_from(vec![(agent.clone(), step(1))], 9_000);
        assert_eq!((later[0].since_ms, later[0].plan_done), (5_000, 1));
        let mut p = Pacer::default();
        assert_eq!(p.due(first.clone(), 5_000), first);
        assert_eq!(p.due(later.clone(), 9_000), later);
        // Every step done and the agent writing its answer: the counts alone stay listed, so no clear goes.
        let alone = Raw {
            plan_done: 3,
            plan_total: 3,
            ..Default::default()
        };
        let alone = a.lines_from(vec![(agent, alone)], 12_000);
        assert_eq!(alone.len(), 1);
        assert_eq!(p.due(alone.clone(), 12_000), alone);
    }

    #[test]
    fn an_agent_out_of_its_turn_is_cleared_through_the_pacer() {
        let mut p = Pacer::default();
        assert_eq!(p.due(vec![line("a", "1")], 1_000), vec![line("a", "1")]);
        // The agent's turn ends: it is no longer listed, and the clear goes at its turn.
        assert!(p.due(Vec::new(), 1_500).is_empty());
        assert_eq!(p.due(Vec::new(), 3_000), vec![clear("a")]);
        assert!(p.due(Vec::new(), 9_000).is_empty());
    }
}
