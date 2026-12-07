//! ADR-0161: what a running agent is doing now, in one line, as its machine last said it: `AgentSnapshot.activity` in the snapshot,
//! then the `AGENT_ACTIVITY` frames (events stream, kind 7) that set, replace or clear it until the next snapshot. The line lives in
//! the snapshot the console holds (`apply`), so every surface reads it from there; render only reads it (`shown`, `words`).
//!
//! `path`, `tool` and `step` are the agent's own words: untrusted, cut to the protocol's bounds again here, shown as plain text, and
//! nothing decides on them.

use agora_i18n::{key, Arg};
use agora_protocol::v1::{AgentActivity, AgentSnapshot, AgentState, Snapshot, ToolKind};

use crate::render::{plain, Text};

/// The protocol's bounds, held again here (as the hub cuts them): 256 bytes of path (its end kept), 64 bytes of tool, 120 characters of
/// step (its start kept). An id longer than [`MAX_ID`] is no agent's.
const MAX_PATH_BYTES: usize = 256;
const MAX_TOOL_BYTES: usize = 64;
const MAX_STEP_CHARS: usize = 120;
pub const MAX_ID: usize = 300;

/// A line that says nothing (the agent named, nothing else) clears the agent's line.
pub fn is_clear(line: &AgentActivity) -> bool {
    line.tool_kind == 0 && line.path.is_empty() && line.tool.is_empty() && line.step.is_empty()
}

/// `line` cut to the protocol's bounds, or `None` when its agent id is empty or too long to be one.
pub fn bounded(mut line: AgentActivity) -> Option<AgentActivity> {
    if line.agent_id.is_empty() || line.agent_id.len() > MAX_ID {
        return None;
    }
    if line.path.len() > MAX_PATH_BYTES {
        let mut at = line.path.len() - MAX_PATH_BYTES;
        while !line.path.is_char_boundary(at) {
            at += 1;
        }
        line.path.drain(..at);
        line.cut = true;
    }
    if line.tool.len() > MAX_TOOL_BYTES {
        let mut at = MAX_TOOL_BYTES;
        while !line.tool.is_char_boundary(at) {
            at -= 1;
        }
        line.tool.truncate(at);
        line.cut = true;
    }
    if let Some((at, _)) = line.step.char_indices().nth(MAX_STEP_CHARS) {
        line.step.truncate(at);
        line.cut = true;
    }
    Some(line)
}

/// Sets, replaces or clears the line of the agent `line` names in `s` (by its hub-wide id); whether anything changed. A line for an
/// agent the snapshot does not hold is dropped: the snapshot that brings the agent carries its line.
pub fn apply(s: &mut Snapshot, line: AgentActivity) -> bool {
    let Some(a) = s.agents.iter_mut().find(|a| a.agent_id == line.agent_id) else {
        return false;
    };
    if is_clear(&line) {
        return a.activity.take().is_some();
    }
    if a.activity.as_ref() == Some(&line) {
        return false;
    }
    a.activity = Some(line);
    true
}

/// The line a surface shows for `a`, as the web window decides it: only while it runs and works on a machine that is reached, and only
/// when it holds no task on the board (the task says what it does).
pub fn shown<'a>(s: &Snapshot, a: &'a AgentSnapshot) -> Option<&'a AgentActivity> {
    let working = AgentState::try_from(a.state) == Ok(AgentState::Working);
    let reached = !s.nodes.iter().any(|n| n.node_id == a.node_id && !n.online);
    let local = a.agent_id.split_once('/').map_or("", |(_, l)| l);
    let has_task = s.tasks.iter().any(|t| {
        !t.done
            && !t.claimed_by_agent_id.is_empty()
            && (t.claimed_by_agent_id == a.agent_id || t.claimed_by_agent_id == local)
            && !t.title.trim().is_empty()
    });
    if !a.running || !working || !reached || has_task {
        return None;
    }
    a.activity.as_ref().filter(|l| !is_clear(l))
}

/// The agent's text as one plain line: controls dropped, hidden characters shown, line breaks made spaces.
fn one_line(text: &str) -> String {
    plain(text).replace('\n', " ")
}

/// A path in at most `max` characters: its end kept (the file name), "…" before it when cut here or by the node.
fn short_path(path: &str, cut: bool, max: usize) -> String {
    let count = path.chars().count();
    if count <= max {
        return if cut {
            format!("…{path}")
        } else {
            path.to_string()
        };
    }
    let tail: String = path.chars().skip(count - (max - 1)).collect();
    // From the next folder on, so the line does not start mid-name.
    let tail = match tail.find(['/', '\\']) {
        Some(at) if at + 1 < tail.len() => tail[at + 1..].to_string(),
        _ => tail,
    };
    format!("…{tail}")
}

/// The line in this terminal's words ("Editing …/src/main.rs"), the path or step cut to about `max` characters.
pub fn words(line: &AgentActivity, max: usize, t: Text<'_>) -> String {
    let max = max.max(12);
    let kind = ToolKind::try_from(line.tool_kind).unwrap_or(ToolKind::Unspecified);
    let pair = match kind {
        ToolKind::Read => Some((key!("tui-activity-read"), key!("tui-activity-read-none"))),
        ToolKind::Edit => Some((key!("tui-activity-edit"), key!("tui-activity-edit-none"))),
        ToolKind::Delete => Some((
            key!("tui-activity-delete"),
            key!("tui-activity-delete-none"),
        )),
        ToolKind::Move => Some((key!("tui-activity-move"), key!("tui-activity-move-none"))),
        ToolKind::Search => Some((
            key!("tui-activity-search"),
            key!("tui-activity-search-none"),
        )),
        ToolKind::Execute => Some((key!("tui-activity-run"), key!("tui-activity-run-none"))),
        ToolKind::Think => Some((key!("tui-activity-think"), key!("tui-activity-think-none"))),
        ToolKind::Fetch => Some((key!("tui-activity-fetch"), key!("tui-activity-fetch-none"))),
        ToolKind::SwitchMode | ToolKind::Other => {
            Some((key!("tui-activity-other"), key!("tui-activity-other-none")))
        }
        ToolKind::Unspecified => None,
    };
    if let Some((with_path, none)) = pair {
        let path = one_line(&line.path);
        return if path.is_empty() {
            t(none, &[])
        } else {
            t(
                with_path,
                &[("path", Arg::Str(short_path(&path, line.cut, max)))],
            )
        };
    }
    let tool = one_line(&line.tool);
    if !tool.is_empty() {
        let tool = if line.cut && line.step.is_empty() {
            format!("{tool}…")
        } else {
            tool
        };
        return t(key!("tui-activity-tool"), &[("tool", Arg::Str(tool))]);
    }
    let step = one_line(&line.step);
    let step = if step.chars().count() > max {
        let kept: String = step.chars().take(max - 1).collect();
        format!("{}…", kept.trim_end())
    } else if line.cut {
        format!("{step}…")
    } else {
        step
    };
    t(key!("tui-activity-step"), &[("step", Arg::Str(step))])
}

/// What `agent` is doing now in words, when a surface shows it ([`shown`]); `None` otherwise.
pub fn line_of(s: &Snapshot, agent: &str, max: usize, t: Text<'_>) -> Option<String> {
    let a = s.agents.iter().find(|a| a.agent_id == agent)?;
    shown(s, a).map(|l| words(l, max, t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use agora_protocol::v1::{NodeSnapshot, TaskSnapshot};

    fn text(id: &str, args: &[(&str, Arg)]) -> String {
        let mut out = id.to_string();
        for (name, value) in args {
            match value {
                Arg::Str(v) => out.push_str(&format!(" {name}={v}")),
                Arg::Num(v) => out.push_str(&format!(" {name}={v}")),
            }
        }
        out
    }

    fn agent(id: &str, state: AgentState) -> AgentSnapshot {
        AgentSnapshot {
            agent_id: id.into(),
            node_id: id.split_once('/').map_or("", |(n, _)| n).into(),
            kind: "claude-code".into(),
            state: state as i32,
            running: true,
            ..Default::default()
        }
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            nodes: vec![NodeSnapshot {
                node_id: "mac".into(),
                online: true,
                ..Default::default()
            }],
            agents: vec![
                agent("mac/agent-1", AgentState::Working),
                agent("mac/agent-2", AgentState::Working),
            ],
            ..Default::default()
        }
    }

    fn edit(agent: &str, path: &str) -> AgentActivity {
        AgentActivity {
            agent_id: agent.into(),
            node_id: "mac".into(),
            tool_kind: ToolKind::Edit as i32,
            path: path.into(),
            since_ms: 5,
            ..Default::default()
        }
    }

    #[test]
    fn a_frame_sets_replaces_and_clears_the_agents_line_in_the_snapshot() {
        let mut s = snapshot();
        assert!(apply(&mut s, edit("mac/agent-1", "src/main.rs")));
        assert!(!apply(&mut s, edit("mac/agent-1", "src/main.rs")));
        assert_eq!(
            line_of(&s, "mac/agent-1", 44, &text).as_deref(),
            Some("tui-activity-edit path=src/main.rs")
        );
        assert_eq!(line_of(&s, "mac/agent-2", 44, &text), None);
        assert!(apply(&mut s, edit("mac/agent-1", "src/lib.rs")));
        assert_eq!(
            line_of(&s, "mac/agent-1", 44, &text).as_deref(),
            Some("tui-activity-edit path=src/lib.rs")
        );
        let clear = AgentActivity {
            agent_id: "mac/agent-1".into(),
            node_id: "mac".into(),
            ..Default::default()
        };
        assert!(apply(&mut s, clear.clone()));
        assert!(!apply(&mut s, clear));
        assert_eq!(s.agents[0].activity, None);
        // An agent the snapshot does not hold: the snapshot that brings it carries its line.
        assert!(!apply(&mut s, edit("mac/agent-9", "a.rs")));
    }

    #[test]
    fn only_a_running_working_agent_without_a_task_on_a_reached_machine_says_it() {
        let mut s = snapshot();
        apply(&mut s, edit("mac/agent-1", "src/main.rs"));
        let says = |s: &Snapshot| line_of(s, "mac/agent-1", 44, &text).is_some();
        assert!(says(&s));
        for state in [AgentState::Idle, AgentState::Blocked, AgentState::Done] {
            let mut other = s.clone();
            other.agents[0].state = state as i32;
            assert!(!says(&other), "{state:?}");
        }
        let mut ended = s.clone();
        ended.agents[0].running = false;
        assert!(!says(&ended));
        let mut offline = s.clone();
        offline.nodes[0].online = false;
        assert!(!says(&offline));
        // A task it holds says what it does; one done, or another agent's, does not.
        for (by, done, shows) in [
            ("mac/agent-1", false, false),
            ("agent-1", false, false),
            ("mac/agent-1", true, true),
            ("mac/agent-2", false, true),
        ] {
            let mut tasked = s.clone();
            tasked.tasks.push(TaskSnapshot {
                task_id: "t-1".into(),
                title: "Fix the login".into(),
                claimed_by_agent_id: by.into(),
                done,
                ..Default::default()
            });
            assert_eq!(says(&tasked), shows, "{by} {done}");
        }
    }

    #[test]
    fn the_words_follow_the_web_kind_path_tool_then_step() {
        let w = |l: AgentActivity, max| words(&l, max, &text);
        let base = AgentActivity {
            agent_id: "mac/agent-1".into(),
            ..Default::default()
        };
        assert_eq!(
            w(
                AgentActivity {
                    tool_kind: ToolKind::Execute as i32,
                    ..base.clone()
                },
                44
            ),
            "tui-activity-run-none"
        );
        assert_eq!(
            w(
                AgentActivity {
                    tool_kind: ToolKind::Read as i32,
                    path: "src/a.rs".into(),
                    cut: true,
                    ..base.clone()
                },
                44
            ),
            "tui-activity-read path=…src/a.rs"
        );
        // A long path keeps its end, from a folder on.
        assert_eq!(
            w(edit("mac/agent-1", "crates/agora-tui/src/activity.rs"), 20),
            "tui-activity-edit path=…src/activity.rs"
        );
        assert_eq!(
            w(
                AgentActivity {
                    tool: "grep".into(),
                    step: "ignored".into(),
                    ..base.clone()
                },
                44
            ),
            "tui-activity-tool tool=grep"
        );
        assert_eq!(
            w(
                AgentActivity {
                    step: "Write the tests for the parser".into(),
                    ..base.clone()
                },
                16
            ),
            "tui-activity-step step=Write the tests…"
        );
        // The agent's words never reach the terminal raw: no escape, no line break.
        assert_eq!(
            w(
                AgentActivity {
                    step: "a\x1b]0;owned\x07\nb\u{202e}c".into(),
                    ..base
                },
                44
            ),
            "tui-activity-step step=a]0;owned bc"
        );
    }

    #[test]
    fn a_line_is_cut_to_the_protocols_bounds_and_a_bad_id_is_refused() {
        let long = edit("mac/agent-1", &format!("{}/é.rs", "x".repeat(400)));
        let Some(b) = bounded(AgentActivity {
            tool: "t".repeat(100),
            step: "s".repeat(200),
            ..long
        }) else {
            panic!("a line with an agent is kept");
        };
        assert!(b.path.len() <= MAX_PATH_BYTES && b.path.ends_with("/é.rs"));
        assert_eq!(b.tool.len(), MAX_TOOL_BYTES);
        assert_eq!(b.step.chars().count(), MAX_STEP_CHARS);
        assert!(b.cut);
        assert!(bounded(edit("", "a")).is_none());
        assert!(bounded(edit(&"a".repeat(MAX_ID + 1), "a")).is_none());
        assert!(bounded(edit("mac/agent-1", "a.rs")).is_some_and(|l| !l.cut));
    }
}
