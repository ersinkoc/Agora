//! ADR-0161: each agent's activity line, read from its ring (see [`crate::activity`]).
//!
//! ADR-0022 (agora-ac's F1): under the board's lock only each working agent's source is found and copied, cut down to what the line
//! uses (a few short fields, never a call's text, arguments or output); the redaction and the cut run after the lock is let go, so the
//! chat path never waits for them. A board with no agent in a turn costs one pass over its agents and no copy.

use super::*;
use crate::activity::Raw;
use crate::transcript::{redact_entry_tool, Cuts};

impl ChatBoard {
    /// ADR-0161: every agent on this board that is in a turn and has a line, with that line, redacted as a follower is shown the entry
    /// it comes from and not cut yet. An agent not listed has none. Read by the hub link, off the chat path and off the link's loop.
    pub fn activities(&self) -> Vec<(AgentId, Raw)> {
        let found = self.sources();
        if found.is_empty() {
            return Vec::new();
        }
        let sec = self.secrets();
        let sec = sec.as_deref().filter(|s| !s.is_empty());
        found
            .into_iter()
            .filter_map(|(agent, source)| source.raw(sec).map(|raw| (agent, raw)))
            .collect()
    }

    /// The part of [`Self::activities`] done under the board's lock.
    pub(super) fn sources(&self) -> Vec<(AgentId, Source)> {
        self.lock()
            .iter()
            .filter(|(_, t)| t.working)
            .filter_map(|(agent, t)| t.source().map(|s| (agent.clone(), s)))
            .collect()
    }
}

/// What a line is read from, copied under the lock: the entry with only the fields the line uses (its kind, status, times and first
/// path, or the one step in progress), and what the redaction needs beside them (the call's tool name and those fields' cuts); and
/// ADR-0161 Amendment A's counts of this turn's plan, which need no redaction (numbers, no text).
pub(super) struct Source {
    /// None when the turn's plan gives only its counts (no call runs, no step is in progress).
    line: Option<(ChatEntry, Side)>,
    /// This turn's plan: its steps whose status is COMPLETED, and all its steps (0 and 0: the turn reported no plan).
    plan: (u32, u32),
}

impl Source {
    /// The line: redacted as the writer redacts the entry's line (the same function, at the same cuts), then read, with the plan's
    /// counts beside it. Only the counts when the entry gives no line; nothing when there are neither.
    fn raw(self, sec: Option<&Secrets>) -> Option<Raw> {
        let (plan_done, plan_total) = self.plan;
        let line = self
            .line
            .and_then(|(entry, side)| Self::line(entry, side, sec));
        if line.is_none() && plan_total == 0 {
            return None;
        }
        Some(Raw {
            plan_done,
            plan_total,
            ..line.unwrap_or_default()
        })
    }

    fn line(entry: ChatEntry, side: Side, sec: Option<&Secrets>) -> Option<Raw> {
        let (shown, tool) = match sec {
            Some(sec) => redact_entry_tool(&entry, side, sec)?,
            None => (entry, side.tool.map(|(tool, _)| tool)),
        };
        if shown.kind == ChatKind::Plan as i32 {
            let step = shown.plan_steps.into_iter().next()?;
            return Some(Raw {
                step: step.text,
                ..Default::default()
            });
        }
        Some(Raw {
            tool_kind: shown.tool_kind,
            path: shown
                .paths
                .into_iter()
                .next()
                .map(|p| p.path)
                .unwrap_or_default(),
            tool: tool.unwrap_or_default(),
            step: String::new(),
            started_ms: if shown.started_ms > 0 {
                shown.started_ms
            } else {
                shown.at_ms
            },
            ..Default::default()
        })
    }
}

impl Transcript {
    /// The source of this turn's line: the newest tool call that runs (`in_progress`, or `pending` with none of the agent's words
    /// after it: an adapter's call has no status and stays `pending`, so its line ends when the agent says something or makes another
    /// call), else the first step in progress of a plan this turn reported. Entries from before the turn (an earlier turn's, seeded
    /// from the file, or a resumed session's replay) are never read: a call left running there is not this turn's. With it, ADR-0161
    /// Amendment A's counts of that plan, whatever the line is; the counts alone when there is a plan but no line.
    fn source(&self) -> Option<Source> {
        let plan = self.turn_plan().map_or((0, 0), |p| {
            let done = p
                .plan_steps
                .iter()
                .filter(|s| s.status == ToolStatus::Completed as i32)
                .count();
            // At most `MAX_PLAN_STEPS` (64) steps are kept, so both fit; saturate rather than wrap if that ever changed.
            let total = u32::try_from(p.plan_steps.len()).unwrap_or(u32::MAX);
            (u32::try_from(done).unwrap_or(u32::MAX), total)
        });
        let line = self.line_source();
        if line.is_none() && plan.1 == 0 {
            return None;
        }
        Some(Source { line, plan })
    }

    /// The plan this turn reported, if any (the one its step in progress is read from).
    fn turn_plan(&self) -> Option<&ChatEntry> {
        self.plan
            .filter(|_| self.plan_turn == Some(self.turns))
            .and_then(|id| self.index(id))
            .map(|i| &self.entries[i])
    }

    /// The entry the line is read from: the running call, else the plan's step in progress.
    fn line_source(&self) -> Option<(ChatEntry, Side)> {
        let from = self.closed_upto.max(self.replayed_upto);
        let mut said = false;
        for e in self.entries.iter().rev().take_while(|e| e.entry_id > from) {
            if in_run(e) {
                said = true;
                continue;
            }
            if e.role != ChatRole::Agent as i32 || e.kind != ChatKind::ToolCall as i32 {
                continue;
            }
            let runs = e.status == ToolStatus::InProgress as i32
                || (e.status == ToolStatus::Pending as i32 && !said);
            if !runs {
                continue;
            }
            // A call without a kind is named by its tool (an adapter's word).
            let tool = (e.tool_kind == ToolKind::Unspecified as i32)
                .then(|| self.calls.get(&e.call_id))
                .flatten()
                .filter(|c| c.entry == e.entry_id)
                .map(|c| c.tool.clone());
            if e.tool_kind == 0 && e.paths.is_empty() && tool.as_ref().is_none_or(String::is_empty)
            {
                continue;
            }
            let cuts = self.cuts.get(&e.entry_id);
            return Some((
                ChatEntry {
                    entry_id: e.entry_id,
                    at_ms: e.at_ms,
                    role: e.role,
                    kind: e.kind,
                    call_id: e.call_id.clone(),
                    tool_kind: e.tool_kind,
                    status: e.status,
                    paths: e.paths.first().cloned().into_iter().collect(),
                    started_ms: e.started_ms,
                    ..Default::default()
                },
                Side {
                    tool: tool.map(|t| (t, String::new())),
                    plan: false,
                    cuts: Box::new(Cuts {
                        tool: cuts.map(|c| c.tool.clone()).unwrap_or_default(),
                        paths: cuts
                            .and_then(|c| c.paths.first().cloned())
                            .into_iter()
                            .collect(),
                        ..Default::default()
                    }),
                },
            ));
        }
        let plan = self.turn_plan()?;
        let (i, step) = plan
            .plan_steps
            .iter()
            .enumerate()
            .find(|(_, s)| s.status == ToolStatus::InProgress as i32 && !s.text.is_empty())?;
        let cuts = self.cuts.get(&plan.entry_id);
        Some((
            ChatEntry {
                entry_id: plan.entry_id,
                at_ms: plan.at_ms,
                role: plan.role,
                kind: plan.kind,
                plan_steps: vec![step.clone()],
                ..Default::default()
            },
            Side {
                tool: None,
                plan: true,
                cuts: Box::new(Cuts {
                    steps: cuts
                        .and_then(|c| c.steps.get(i).cloned())
                        .into_iter()
                        .collect(),
                    ..Default::default()
                }),
            },
        ))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_adapters::host::{ChatItem, PlanItem, ToolItem};

    fn call(id: &str, kind: &str, status: &str, path: Option<&str>) -> ChatItem {
        ChatItem::Tool(ToolItem {
            call_id: id.into(),
            tool: Some("Edit".into()),
            arguments_json: Some("{}".into()),
            kind: kind.into(),
            status: status.into(),
            locations: path.map(|p| vec![(p.to_string(), 0)]),
            output: None,
        })
    }

    fn adapter_call(id: &str, tool: &str) -> ChatItem {
        ChatItem::Tool(ToolItem {
            call_id: id.into(),
            tool: Some(tool.into()),
            arguments_json: Some("{}".into()),
            ..Default::default()
        })
    }

    fn plan(steps: &[(&str, &str)]) -> ChatItem {
        ChatItem::PlanSteps(
            steps
                .iter()
                .map(|(text, status)| PlanItem {
                    text: (*text).into(),
                    status: (*status).into(),
                    priority: String::new(),
                })
                .collect(),
        )
    }

    fn text(t: &str) -> ChatItem {
        ChatItem::Text(t.into())
    }

    fn line(board: &ChatBoard, agent: &AgentId) -> Option<Raw> {
        board
            .activities()
            .into_iter()
            .find(|(a, _)| a == agent)
            .map(|(_, raw)| raw)
    }

    #[test]
    fn a_running_call_then_the_plan_step_then_nothing() {
        let board = ChatBoard::new();
        let a = AgentId::new("agent-1");
        board.set_working(&a, true);
        board.push_item(
            &a,
            &plan(&[
                ("Read the code", "completed"),
                ("Fix the bug", "in_progress"),
            ]),
            10,
        );
        board.push_item(
            &a,
            &call("c1", "edit", "in_progress", Some("src/auth.rs")),
            20,
        );
        let l = line(&board, &a).unwrap();
        assert_eq!(
            (l.tool_kind, l.path.as_str(), l.tool.as_str(), l.started_ms),
            (ToolKind::Edit as i32, "src/auth.rs", "", 20)
        );
        // The call ends: the plan's step in progress.
        board.push_item(&a, &call("c1", "", "completed", None), 30);
        assert_eq!(line(&board, &a).map(|l| l.step), Some("Fix the bug".into()));
        // Out of the turn: nothing.
        board.set_working(&a, false);
        assert_eq!(line(&board, &a), None);
    }

    /// ADR-0161 Amendment A: this turn's plan is counted whatever the line says, and its counts alone are a line.
    #[test]
    fn the_turns_plan_is_counted_beside_the_line_and_alone() {
        let board = ChatBoard::new();
        let a = AgentId::new("agent-1");
        board.set_working(&a, true);
        // No plan: no counts, and a call's line as before.
        board.push_item(&a, &call("c0", "read", "in_progress", Some("a.rs")), 5);
        let l = line(&board, &a).unwrap();
        assert_eq!((l.path.as_str(), l.plan_done, l.plan_total), ("a.rs", 0, 0));
        board.push_item(&a, &call("c0", "", "completed", None), 6);
        board.push_item(
            &a,
            &plan(&[
                ("Read the code", "completed"),
                ("Fix the bug", "in_progress"),
                ("Write a test", "pending"),
            ]),
            10,
        );
        let l = line(&board, &a).unwrap();
        assert_eq!(
            (l.step.as_str(), l.plan_done, l.plan_total),
            ("Fix the bug", 1, 3)
        );
        // A call runs: its line, with the plan's counts.
        board.push_item(
            &a,
            &call("c1", "edit", "in_progress", Some("src/auth.rs")),
            20,
        );
        let l = line(&board, &a).unwrap();
        assert_eq!(
            (l.path.as_str(), l.step.as_str(), l.plan_done, l.plan_total),
            ("src/auth.rs", "", 1, 3)
        );
        // Every step done and the agent writing its answer: no call, no step in progress, the counts alone.
        board.push_item(&a, &call("c1", "", "completed", None), 30);
        board.push_item(
            &a,
            &plan(&[
                ("Read the code", "completed"),
                ("Fix the bug", "completed"),
                ("Write a test", "completed"),
            ]),
            40,
        );
        board.push_item(&a, &text("Done: the bug is fixed."), 50);
        assert_eq!(
            line(&board, &a),
            Some(Raw {
                plan_done: 3,
                plan_total: 3,
                ..Default::default()
            })
        );
        // Out of the turn: nothing. The next turn does not count the last turn's plan.
        board.set_working(&a, false);
        assert_eq!(line(&board, &a), None);
        board.set_working(&a, true);
        assert_eq!(line(&board, &a), None);
        board.push_item(&a, &call("c2", "read", "in_progress", Some("b.rs")), 60);
        let l = line(&board, &a).unwrap();
        assert_eq!((l.path.as_str(), l.plan_total), ("b.rs", 0));
    }

    /// ADR-0161 Amendment A: the counts are those of the plan as it stands: one replaced by a shorter one counts the shorter one, and an
    /// emptied one counts nothing, so with no call running there is no line.
    #[test]
    fn a_plan_replaced_or_emptied_in_the_turn_is_counted_as_it_stands() {
        let board = ChatBoard::new();
        let a = AgentId::new("agent-1");
        board.set_working(&a, true);
        let long = [
            ("One", "completed"),
            ("Two", "completed"),
            ("Three", "completed"),
            ("Four", "pending"),
            ("Five", "pending"),
        ];
        board.push_item(&a, &plan(&long), 10);
        let l = line(&board, &a).unwrap();
        assert_eq!((l.plan_done, l.plan_total), (3, 5));
        board.push_item(
            &a,
            &plan(&[("New one", "pending"), ("New two", "pending")]),
            20,
        );
        let l = line(&board, &a).unwrap();
        assert_eq!((l.plan_done, l.plan_total), (0, 2));
        board.push_item(&a, &plan(&[]), 30);
        assert_eq!(line(&board, &a), None);
    }

    /// ADR-0168: a terminal agent's todo list read from its session file (Claude Code's `TodoWrite`) is counted as an ACP plan is.
    #[test]
    fn a_terminal_agents_file_plan_is_counted() {
        use agora_adapters::transcript::{position, Piece, Said};
        let board = ChatBoard::new();
        let a = AgentId::new("agent-cc");
        board.set_working(&a, true);
        let piece = |at: u64, steps: &[(&str, &str)]| Piece {
            id: position(1, at).unwrap_or_default(),
            at_ms: None,
            said: Said::Agent(plan(steps)),
        };
        board.push_piece(
            &a,
            &piece(
                100,
                &[
                    ("Read", "completed"),
                    ("Edit", "completed"),
                    ("Test", "in_progress"),
                    ("Docs", "pending"),
                    ("Push", "pending"),
                ],
            ),
            1,
        );
        let l = line(&board, &a).unwrap();
        assert_eq!((l.step.as_str(), l.plan_done, l.plan_total), ("Test", 2, 5));
    }

    #[test]
    fn the_newest_running_call_wins() {
        let board = ChatBoard::new();
        let a = AgentId::new("agent-1");
        board.set_working(&a, true);
        board.push_item(&a, &call("c1", "read", "in_progress", Some("a.rs")), 10);
        board.push_item(&a, &call("c2", "execute", "pending", None), 20);
        assert_eq!(
            line(&board, &a).map(|l| l.tool_kind),
            Some(ToolKind::Execute as i32)
        );
        board.push_item(&a, &call("c2", "", "completed", None), 30);
        assert_eq!(line(&board, &a).map(|l| l.path), Some("a.rs".into()));
    }

    #[test]
    fn an_adapter_call_says_its_tool_until_the_agent_says_something() {
        let board = ChatBoard::new();
        let a = AgentId::new("agent-1");
        board.set_working(&a, true);
        board.push_item(&a, &adapter_call("x1", "grep"), 10);
        let l = line(&board, &a).unwrap();
        assert_eq!((l.tool_kind, l.tool.as_str()), (0, "grep"));
        board.push_item(&a, &text("Found it."), 20);
        assert_eq!(line(&board, &a), None);
        board.push_item(&a, &adapter_call("x2", "cargo"), 30);
        assert_eq!(line(&board, &a).map(|l| l.tool), Some("cargo".into()));
    }

    #[test]
    fn nothing_from_before_the_turn_is_read() {
        let board = ChatBoard::new();
        let a = AgentId::new("agent-1");
        board.set_working(&a, true);
        board.push_item(&a, &plan(&[("Old step", "in_progress")]), 5);
        board.push_item(&a, &call("c1", "edit", "in_progress", Some("old.rs")), 10);
        board.set_working(&a, false);
        // The next turn: the call left running and the plan of the last turn are not this turn's.
        board.set_working(&a, true);
        assert_eq!(line(&board, &a), None);
        // The plan reported again in this turn counts.
        board.push_item(&a, &plan(&[("New step", "in_progress")]), 20);
        assert_eq!(line(&board, &a).map(|l| l.step), Some("New step".into()));
    }

    #[test]
    fn a_replayed_conversation_is_not_this_turn() {
        let board = ChatBoard::new();
        let a = AgentId::new("agent-1");
        let items = vec![
            (
                call("c1", "edit", "in_progress", Some("old.rs")),
                Vec::new(),
            ),
            (plan(&[("Old step", "in_progress")]), Vec::new()),
        ];
        assert!(board.replayed(&a, &items, 5));
        board.set_working(&a, true);
        assert_eq!(line(&board, &a), None);
        board.push_item(&a, &call("c2", "read", "in_progress", Some("new.rs")), 20);
        assert_eq!(line(&board, &a).map(|l| l.path), Some("new.rs".into()));
    }

    #[test]
    fn the_line_is_redacted_as_a_follower_is_shown_the_entry() {
        use crate::credentials::{Secret, SecretStore};
        let dir = std::env::temp_dir().join(format!("agt-activity-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        SecretStore::in_data(&dir)
            .set("TOKEN", &Secret::new("s3cr3t-value-0123").unwrap())
            .unwrap();
        let store = Arc::new(Store::new(
            &dir,
            crate::transcript::Limits::default(),
            Some(SecretStore::in_data(&dir)),
        ));
        let board = ChatBoard::saving(store);
        let a = AgentId::new("agent-1");
        board.set_working(&a, true);
        board.push_item(
            &a,
            &call(
                "c1",
                "edit",
                "in_progress",
                Some("/keys/s3cr3t-value-0123/id.rs"),
            ),
            10,
        );
        let l = line(&board, &a).unwrap();
        assert!(!l.path.contains("s3cr3t"), "{}", l.path);
        assert!(l.path.ends_with("/id.rs"), "{}", l.path);
        board.push_item(&a, &call("c1", "", "completed", None), 20);
        board.push_item(&a, &adapter_call("x1", "s3cr3t-value-0123"), 30);
        let t = line(&board, &a).unwrap();
        assert!(!t.tool.contains("s3cr3t"), "{}", t.tool);
        board.push_item(
            &a,
            &plan(&[("Use s3cr3t-value-0123 here", "in_progress")]),
            40,
        );
        board.push_item(&a, &text("done"), 50);
        let s = line(&board, &a).unwrap();
        assert!(!s.step.contains("s3cr3t"), "{}", s.step);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0022 (agora-ac's F1): the cost of one look, and of its part under the board's lock, at the worst this node allows: 16
    /// agents in a turn, each ring full (500 entries) with the running call at the turn's start (so the look walks the whole ring), a
    /// call with 16 KiB of output and arguments, a plan of 64 steps, and a secret store holding a value. Run with
    /// `cargo test --release -p agora-node --lib activity_look_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn activity_look_cost() {
        use crate::credentials::{Secret, SecretStore};
        let dir = std::env::temp_dir().join(format!("agt-activity-bench-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        SecretStore::in_data(&dir)
            .set("TOKEN", &Secret::new("s3cr3t-value-0123456789").unwrap())
            .unwrap();
        let store = Arc::new(Store::new(
            &dir,
            crate::transcript::Limits::default(),
            Some(SecretStore::in_data(&dir)),
        ));
        let board = ChatBoard::saving(store);
        let big = "x".repeat(16 * 1024);
        let steps: Vec<(String, &str)> = (0..64)
            .map(|i| {
                (
                    format!("Step {i} of the plan, in a few words"),
                    if i == 40 { "in_progress" } else { "completed" },
                )
            })
            .collect();
        for n in 0..16 {
            let a = AgentId::new(format!("agent-{n}"));
            board.set_working(&a, true);
            board.push_item(
                &a,
                &ChatItem::Tool(ToolItem {
                    call_id: "first".into(),
                    tool: Some("Bash".into()),
                    arguments_json: Some(big.clone()),
                    kind: "execute".into(),
                    status: "in_progress".into(),
                    locations: Some(vec![(
                        format!("/home/user/project/src/module/file-{n}.rs"),
                        1,
                    )]),
                    output: Some(big.clone()),
                }),
                1,
            );
            let plan_steps: Vec<(&str, &str)> =
                steps.iter().map(|(t, s)| (t.as_str(), *s)).collect();
            board.push_item(&a, &plan(&plan_steps), 2);
            for i in 0..498u64 {
                let item = if i % 2 == 0 {
                    text("Some words of the agent, about one line long, as it works through the task at hand.")
                } else {
                    call(&format!("c{i}"), "read", "completed", Some("src/lib.rs"))
                };
                board.push_item(&a, &item, 3 + i);
            }
        }
        assert_eq!(board.sources().len(), 16);
        let time = |f: &dyn Fn()| {
            let mut ns: Vec<u128> = (0..200)
                .map(|_| {
                    let at = std::time::Instant::now();
                    f();
                    at.elapsed().as_nanos()
                })
                .collect();
            ns.sort_unstable();
            (ns[100], ns[190])
        };
        let (lock_p50, lock_p95) = time(&|| {
            std::hint::black_box(board.sources());
        });
        let (look_p50, look_p95) = time(&|| {
            std::hint::black_box(board.activities());
        });
        eprintln!(
            "activity look, 16 working agents, full rings: under the lock p50 {} us p95 {} us; whole look p50 {} us p95 {} us",
            lock_p50 / 1000,
            lock_p95 / 1000,
            look_p50 / 1000,
            look_p95 / 1000
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
