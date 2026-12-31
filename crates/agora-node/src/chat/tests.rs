use super::*;

/// A test's folder in the temp folder, removed when the test ends. Tests bind it before the store and board that use it (or in the
/// same tuple, first), so those have dropped and hold no file open when it goes. Before, every run left ~110 `agora-live-*`,
/// `agora-review*` and `agora-chat-save-*` folders behind.
struct Scratch(std::path::PathBuf);

impl Scratch {
    /// `<temp>/<name>`, emptied of what an earlier run left.
    fn new(name: String) -> Self {
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        Self(dir)
    }
}

impl std::ops::Deref for Scratch {
    type Target = std::path::PathBuf;
    fn deref(&self) -> &std::path::PathBuf {
        &self.0
    }
}

impl AsRef<std::path::Path> for Scratch {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod board_tests {
    use super::*;
    use agora_adapters::text::{strip_controls, ESCAPE_PAYLOAD_MAX};

    #[test]
    fn closing_subscriptions_removes_their_followers_without_another_entry() {
        let b = ChatBoard::new();
        let a = AgentId::new("agent-1");
        b.push_item(&a, &ChatItem::Text("first".into()), 1);
        let (_, staying) = b.follow(&a);

        for _ in 0..3 {
            let (snapshot, closing) = b.follow(&a);
            assert_eq!(snapshot[0].text, "first");
            assert_eq!(b.lock()[&a].followers.len(), 2);
            drop(closing);
            assert_eq!(b.lock()[&a].followers.len(), 1);
        }

        b.push_item(&a, &ChatItem::Text("second".into()), 2);
        assert_eq!(staying.try_recv().unwrap().text, "second");
        drop(staying);
        assert!(b.lock()[&a].followers.is_empty());
        assert_eq!(b.snapshot(&a).len(), 2);
    }

    #[test]
    fn entries_get_increasing_ids_and_followers_see_exactly_what_comes_after() {
        let b = ChatBoard::new();
        let a = AgentId::new("agent-1");
        b.push_item(&a, &ChatItem::Text("one".into()), 1);
        let (so_far, rx) = b.follow(&a);
        assert_eq!(
            so_far.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(),
            ["one"]
        );
        b.push(
            &a,
            ChatRole::User,
            ChatKind::Text,
            "two".into(),
            String::new(),
            2,
        );
        let e = rx.try_recv().unwrap();
        assert_eq!(
            (e.entry_id, e.text.as_str(), e.role),
            (2, "two", ChatRole::User as i32)
        );
        assert!(rx.try_recv().is_err());
        assert!(b.snapshot(&AgentId::new("other")).is_empty());
    }

    #[test]
    fn the_ring_is_bounded_by_count_and_bytes_and_an_entry_by_size() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        for i in 0..(MAX_ENTRIES + 20) {
            b.push(
                &a,
                ChatRole::Agent,
                ChatKind::Text,
                format!("m{i}"),
                String::new(),
                0,
            );
        }
        let s = b.snapshot(&a);
        assert_eq!(s.len(), MAX_ENTRIES);
        assert_eq!(s[0].text, "m20", "oldest dropped first");
        let big = "é".repeat(MAX_ENTRY_BYTES); // two bytes each: the cut must land on a character boundary
        b.push(&a, ChatRole::Agent, ChatKind::Text, big, String::new(), 0);
        let last = b.snapshot(&a).pop().unwrap();
        assert!(last.text.len() <= MAX_ENTRY_BYTES && last.text.chars().all(|c| c == 'é'));
        let c = AgentId::new("c");
        for _ in 0..40 {
            b.push(
                &c,
                ChatRole::Agent,
                ChatKind::Text,
                "x".repeat(MAX_ENTRY_BYTES),
                String::new(),
                0,
            );
        }
        assert!(b.snapshot(&c).iter().map(|e| e.text.len()).sum::<usize>() <= MAX_BYTES);
    }

    #[test]
    fn items_become_entries_with_their_kind() {
        let (k, t, p) = describe(&ChatItem::Diff {
            path: "a.rs".into(),
            unified_diff: "@@".into(),
        });
        assert_eq!((k, t.as_str(), p.as_str()), (ChatKind::Diff, "@@", "a.rs"));
        let (k, t, _) = describe(&ChatItem::ToolCall {
            tool: "run \"x\"".into(),
            arguments_json: "{\"a\":1}".into(),
        });
        assert_eq!(k, ChatKind::ToolCall);
        assert_eq!(t, "{\"tool\":\"run \\\"x\\\"\",\"arguments\":{\"a\":1}}");
        let (k, t, _) = describe(&ChatItem::Plan(vec!["a".into(), "b".into()]));
        assert_eq!((k, t.as_str()), (ChatKind::Plan, "a\nb"));
    }

    /// #902: the node's own notices about an adapter that ended on its own are notice entries with their code and numbers only.
    #[test]
    fn a_restart_notice_is_a_notice_with_its_code_and_numbers() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        b.restart_notice(&a, "adapter.restarting", &[("attempt", "2".into())], 1);
        b.restart_notice(&a, "adapter.gave_up", &[("exit_code", "3".into())], 2);
        let got: Vec<_> = b
            .snapshot(&a)
            .into_iter()
            .map(|e| {
                (
                    e.kind,
                    e.code,
                    e.params.into_iter().collect::<Vec<_>>(),
                    e.text,
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (
                    ChatKind::Notice as i32,
                    "adapter.restarting".to_string(),
                    vec![("attempt".to_string(), "2".to_string())],
                    String::new()
                ),
                (
                    ChatKind::Notice as i32,
                    "adapter.gave_up".to_string(),
                    vec![("exit_code".to_string(), "3".to_string())],
                    String::new()
                ),
            ]
        );
    }

    #[test]
    fn a_notice_keeps_its_code_and_bounded_params_and_a_bad_code_is_dropped() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        let mut params = vec![
            ("stderr_tail".to_string(), "é".repeat(MAX_PARAM_BYTES)),
            ("Bad Key".to_string(), "x".to_string()),
        ];
        params.extend((0..20).map(|i| (format!("k{i}"), "v".to_string())));
        b.push_item(
            &a,
            &ChatItem::Notice {
                code: "adapter.agent_exited".into(),
                params,
            },
            1,
        );
        for bad in [
            "",
            "adapter",
            "Adapter.x",
            "a..b",
            "a.b c",
            &"a.b".repeat(30),
            "notice-x.y",
        ] {
            b.push_item(
                &a,
                &ChatItem::Notice {
                    code: bad.into(),
                    params: vec![],
                },
                2,
            );
        }
        let s = b.snapshot(&a);
        assert_eq!(s.len(), 1, "{s:?}");
        let n = &s[0];
        assert_eq!(
            (n.kind, n.code.as_str(), n.text.as_str()),
            (ChatKind::Notice as i32, "adapter.agent_exited", "")
        );
        assert_eq!(n.params.len(), MAX_PARAMS);
        assert!(!n.params.contains_key("Bad Key"));
        assert!(n.params["stderr_tail"].len() <= MAX_PARAM_BYTES);
    }

    // ---- ADR-0090 ----

    fn tool(call: &str) -> ToolItem {
        ToolItem {
            call_id: call.into(),
            ..ToolItem::default()
        }
    }

    /// The bytes the transcript counts equal what its entries add up to: updates in place never drift the ring's accounting.
    fn accounted(b: &ChatBoard, a: &AgentId) {
        let g = b.lock();
        let t = g.get(a).unwrap();
        assert_eq!(
            t.bytes,
            t.entries.iter().map(Transcript::size).sum::<usize>()
        );
    }

    #[test]
    fn a_tool_call_is_one_entry_that_changes_in_place_with_its_duration_measured_by_the_node() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        let (_, rx) = b.follow(&a);
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                tool: Some("read a.rs".into()),
                arguments_json: Some("{\"p\":1}".into()),
                kind: "read".into(),
                status: "pending".into(),
                locations: Some(vec![("a.rs".into(), 3)]),
                ..tool("t1")
            }),
            1000,
        );
        // Later versions carry less: a field the update leaves out is kept.
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                status: "in_progress".into(),
                ..tool("t1")
            }),
            1500,
        );
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                status: "completed".into(),
                output: Some("file text".into()),
                ..tool("t1")
            }),
            2600,
        );
        let s = b.snapshot(&a);
        assert_eq!(s.len(), 1, "{s:?}");
        let e = &s[0];
        assert_eq!(e.kind, ChatKind::ToolCall as i32);
        assert_eq!(e.call_id, "t1");
        assert_eq!(e.tool_kind, ToolKind::Read as i32);
        assert_eq!(e.status, ToolStatus::Completed as i32);
        assert_eq!(e.text, "{\"tool\":\"read a.rs\",\"arguments\":{\"p\":1}}");
        assert_eq!((e.paths[0].path.as_str(), e.paths[0].line), ("a.rs", 3));
        assert_eq!(e.output, "file text");
        // The node's clock: first seen at 1000, finished at 2600.
        assert_eq!((e.at_ms, e.started_ms, e.ended_ms), (1000, 1000, 2600));
        // Followers saw every version under the same entry id (the middle one was inside 150 ms of the first: held, see below).
        let seen: Vec<ChatEntry> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(seen.iter().all(|x| x.entry_id == e.entry_id));
        assert_eq!(seen.first().unwrap().status, ToolStatus::Pending as i32);
        assert_eq!(seen.last().unwrap().status, ToolStatus::Completed as i32);
        accounted(&b, &a);
    }

    #[test]
    fn an_update_for_a_call_that_left_the_ring_or_was_never_seen_makes_a_new_entry() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                tool: Some("x".into()),
                ..tool("t1")
            }),
            0,
        );
        for i in 0..MAX_ENTRIES {
            b.push(
                &a,
                ChatRole::Agent,
                ChatKind::Text,
                format!("{i}"),
                String::new(),
                0,
            );
        }
        assert!(
            b.snapshot(&a).iter().all(|e| e.call_id != "t1"),
            "t1 was evicted"
        );
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                status: "completed".into(),
                ..tool("t1")
            }),
            5,
        );
        let s = b.snapshot(&a);
        assert_eq!(s.iter().filter(|e| e.call_id == "t1").count(), 1);
        assert_eq!(s.len(), MAX_ENTRIES);
        // The ring's index forgot the evicted call; it did not grow with it.
        assert!(b.lock().get(&a).unwrap().calls.len() <= 1);
        accounted(&b, &a);
    }

    #[test]
    fn updates_in_place_do_not_grow_the_ring_and_keep_its_byte_accounting() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        for i in 0..2000u64 {
            b.push_item(
                &a,
                &ChatItem::Tool(ToolItem {
                    output: Some("y".repeat(((i % 7) as usize) * 4096)),
                    status: "in_progress".into(),
                    ..tool("t1")
                }),
                i * 1000,
            );
        }
        assert_eq!(b.snapshot(&a).len(), 1);
        accounted(&b, &a);
        // Many calls with big output stay under the byte bound.
        for i in 0..100 {
            b.push_item(
                &a,
                &ChatItem::Tool(ToolItem {
                    output: Some("z".repeat(MAX_OUTPUT_BYTES * 2)),
                    ..tool(&format!("c{i}"))
                }),
                0,
            );
        }
        let total: usize = b.snapshot(&a).iter().map(Transcript::size).sum();
        assert!(total <= MAX_BYTES && b.snapshot(&a).len() <= MAX_ENTRIES);
        accounted(&b, &a);
    }

    #[test]
    fn every_size_cap_of_the_protocol_spec_is_enforced_before_the_entry_exists() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        // Output: 16 KiB, head and tail kept, the flag says it was cut, on character boundaries.
        let long = format!("HEAD{}TAIL", "é".repeat(MAX_OUTPUT_BYTES));
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                output: Some(long),
                ..tool("o")
            }),
            0,
        );
        // Thought: 8 KiB.
        b.push_item(&a, &ChatItem::Thought("t".repeat(MAX_THOUGHT_BYTES * 3)), 0);
        // Paths: 64, each cut.
        let many: Vec<(String, u32)> = (0..200)
            .map(|i| (format!("{}{i}", "p".repeat(2000)), 1))
            .collect();
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                locations: Some(many),
                ..tool("p")
            }),
            0,
        );
        // A call id too long to keep is dropped, not cut into another call's id.
        b.push_item(&a, &ChatItem::Tool(tool(&"i".repeat(MAX_CALL_ID + 1))), 0);
        // Plan: 64 steps of 512 bytes.
        let steps: Vec<PlanItem> = (0..200)
            .map(|i| PlanItem {
                text: format!("{i}{}", "s".repeat(2000)),
                ..PlanItem::default()
            })
            .collect();
        b.push_item(&a, &ChatItem::PlanSteps(steps), 0);
        let s = b.snapshot(&a);
        assert_eq!(
            s.len(),
            4,
            "the call id of {} bytes was dropped",
            MAX_CALL_ID + 1
        );
        let o = &s[0];
        assert!(o.output.len() <= MAX_OUTPUT_BYTES && o.output_truncated);
        assert!(
            o.output.starts_with("HEAD") && o.output.ends_with("TAIL"),
            "head and tail kept"
        );
        assert!(s[1].text.len() <= MAX_THOUGHT_BYTES && s[1].kind == ChatKind::Thought as i32);
        assert_eq!(s[2].paths.len(), MAX_PATHS);
        assert!(s[2].paths.iter().all(|p| p.path.len() <= MAX_PATH_BYTES));
        assert_eq!(s[3].plan_steps.len(), MAX_PLAN_STEPS);
        assert!(s[3]
            .plan_steps
            .iter()
            .all(|p| p.text.len() <= MAX_PLAN_STEP_BYTES));
        // An output that fits is passed whole and not flagged.
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                output: Some("ok".into()),
                ..tool("o")
            }),
            0,
        );
        let o = b
            .snapshot(&a)
            .into_iter()
            .find(|e| e.call_id == "o")
            .unwrap();
        assert!(!o.output_truncated && o.output == "ok");
    }

    /// Audit F1660: a diff's path is untrusted like a tool call's: cleaned and cut to `MAX_PATH_BYTES` before the entry exists (one
    /// long path does not empty the ring), and a secret file is known by the cleaned path, so its change keeps no text.
    #[test]
    fn a_diffs_path_is_cleaned_and_cut_before_the_entry_exists() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        b.push_item(&a, &ChatItem::Text("kept".into()), 0);
        let diff = |path: String, text: &str| ChatItem::Diff {
            path,
            unified_diff: text.into(),
        };
        b.push_item(&a, &diff("p".repeat(MAX_BYTES + 1), "+x"), 0);
        b.push_item(
            &a,
            &diff("src/\u{1b}]0;t\u{7}b.rs\u{1b}[2J".into(), "+y"),
            0,
        );
        b.push_item(&a, &diff("cfg/.env\u{7}".into(), "+KEY=v"), 0);
        let s = b.snapshot(&a);
        assert_eq!(s.len(), 4, "one long path does not empty the ring");
        assert_eq!(s[0].text, "kept");
        assert!(s[1].path.len() <= MAX_PATH_BYTES && s[1].text == "+x");
        assert_eq!(s[2].path, "src/b.rs");
        assert_eq!((s[3].path.as_str(), s[3].text.as_str()), ("cfg/.env", ""));
    }

    #[test]
    fn at_most_one_version_of_an_entry_is_sent_per_150_ms_and_the_last_is_never_lost() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                status: "pending".into(),
                ..tool("t")
            }),
            1000,
        );
        let (_, rx) = b.follow(&a);
        // A burst of 50 updates in 100 ms: none is sent now (the first version went out at 1000).
        for i in 1..=50u64 {
            b.push_item(
                &a,
                &ChatItem::Tool(ToolItem {
                    output: Some(format!("line {i}")),
                    status: "in_progress".into(),
                    ..tool("t")
                }),
                1000 + i * 2,
            );
        }
        assert!(rx.try_recv().is_err(), "held back inside the window");
        // The ring holds the newest version already (a new subscriber sees it).
        assert_eq!(b.snapshot(&a)[0].output, "line 50");
        // Not yet due at 1149; due at 1150: one version with the newest content.
        b.flush_due(1149);
        assert!(rx.try_recv().is_err());
        b.flush_due(1150);
        let sent = rx.try_recv().unwrap();
        assert_eq!(sent.output, "line 50");
        assert!(rx.try_recv().is_err(), "one version for the burst");
        b.flush_due(5000);
        assert!(rx.try_recv().is_err(), "nothing is sent twice");
        // A final status is never held back, even inside the window.
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                output: Some("a".into()),
                status: "in_progress".into(),
                ..tool("t")
            }),
            1151,
        );
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                status: "completed".into(),
                ..tool("t")
            }),
            1152,
        );
        let last = std::iter::from_fn(|| rx.try_recv().ok()).last().unwrap();
        assert_eq!(last.status, ToolStatus::Completed as i32);
        assert_eq!(
            last.output, "a",
            "the held change rides along with the final version"
        );
        // A clock that moved back does not stall an entry.
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                output: Some("b".into()),
                status: "in_progress".into(),
                ..tool("t")
            }),
            10,
        );
        b.flush_due(10);
        assert_eq!(rx.try_recv().unwrap().output, "b");
    }

    #[test]
    fn a_plan_is_replaced_in_the_same_entry_with_its_step_status() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        let step = |t: &str, s: &str, p: &str| PlanItem {
            text: t.into(),
            status: s.into(),
            priority: p.into(),
        };
        b.push_item(
            &a,
            &ChatItem::PlanSteps(vec![
                step("one", "in_progress", "high"),
                step("two", "pending", "low"),
            ]),
            0,
        );
        b.push_item(&a, &ChatItem::Text("between".into()), 1);
        b.push_item(
            &a,
            &ChatItem::PlanSteps(vec![
                step("one", "completed", "high"),
                step("two", "in_progress", "weird"),
            ]),
            2000,
        );
        let s = b.snapshot(&a);
        assert_eq!(s.len(), 2, "one plan entry and the text");
        let p = &s[0];
        assert_eq!(p.text, "one\ntwo", "old clients read the lines");
        assert_eq!(p.plan_steps[0].status, ToolStatus::Completed as i32);
        assert_eq!(p.plan_steps[1].status, ToolStatus::InProgress as i32);
        assert_eq!(p.plan_steps[0].priority, PlanPriority::High as i32);
        assert_eq!(
            p.plan_steps[1].priority,
            PlanPriority::Unspecified as i32,
            "an unknown word is unspecified"
        );
        // A plan step is never failed.
        assert_eq!(plan_status("failed"), ToolStatus::Unspecified);
        accounted(&b, &a);
    }

    /// Review of #1221: a path whose end is a line break or a tab is cleaned to a trailing space, and is still known as a secret file's:
    /// a diff of it keeps no text, and a tool call naming it keeps no output (in one piece, or with the output after the location).
    #[test]
    fn a_secret_path_with_trailing_whitespace_is_still_secret() {
        for (i, path) in ["cfg/.env\n", "cfg/.env\t", "cfg/id_rsa\r\n"]
            .into_iter()
            .enumerate()
        {
            let b = ChatBoard::new();
            let a = AgentId::new("a");
            b.push_item(
                &a,
                &ChatItem::Diff {
                    path: path.into(),
                    unified_diff: "+KEY=v".into(),
                },
                0,
            );
            b.push_item(
                &a,
                &ChatItem::Tool(ToolItem {
                    locations: Some(vec![(path.into(), 1)]),
                    output: Some("KEY=v".into()),
                    ..tool(&format!("one-{i}"))
                }),
                0,
            );
            b.push_item(
                &a,
                &ChatItem::Tool(ToolItem {
                    locations: Some(vec![(path.into(), 1)]),
                    ..tool(&format!("two-{i}"))
                }),
                0,
            );
            b.push_item(
                &a,
                &ChatItem::Tool(ToolItem {
                    output: Some("KEY=v".into()),
                    ..tool(&format!("two-{i}"))
                }),
                0,
            );
            let s = b.snapshot(&a);
            assert_eq!(s.len(), 3, "{path:?}");
            assert_eq!(s[0].text, "", "{path:?}: {:?}", s[0].path);
            assert!(s.iter().all(|e| e.output.is_empty()), "{path:?}: {s:?}");
        }
    }

    #[test]
    fn what_a_tool_printed_about_a_secret_file_is_not_kept() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                locations: Some(vec![("/w/.env".into(), 1)]),
                output: Some("API_KEY=hunter2".into()),
                status: "completed".into(),
                ..tool("s")
            }),
            0,
        );
        // The output may arrive before the location does, too.
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                output: Some("TOKEN=abc".into()),
                ..tool("s2")
            }),
            0,
        );
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                locations: Some(vec![("id_rsa".into(), 0)]),
                ..tool("s2")
            }),
            0,
        );
        let s = b.snapshot(&a);
        assert!(s.iter().all(|e| e.output.is_empty()), "{s:?}");
        // An ordinary file's output is kept.
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                locations: Some(vec![("src/a.rs".into(), 1)]),
                output: Some("fn a() {}".into()),
                ..tool("n")
            }),
            0,
        );
        assert!(b.snapshot(&a).iter().any(|e| e.output == "fn a() {}"));
        // And a diff of a secret file shows its name only.
        b.push_item(
            &a,
            &ChatItem::Diff {
                path: ".env".into(),
                unified_diff: "+KEY=1".into(),
            },
            0,
        );
        let d = b.snapshot(&a).pop().unwrap();
        assert_eq!((d.path.as_str(), d.text.as_str()), (".env", ""));
    }

    #[test]
    fn thinking_is_its_own_kind_and_an_unknown_word_is_unspecified() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        b.push_item(&a, &ChatItem::Thought("hm".into()), 5);
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                kind: "teleport".into(),
                status: "weird".into(),
                ..tool("w")
            }),
            5,
        );
        let s = b.snapshot(&a);
        assert_eq!(
            (s[0].kind, s[0].role),
            (ChatKind::Thought as i32, ChatRole::Agent as i32)
        );
        assert_eq!(s[1].tool_kind, ToolKind::Unspecified as i32);
        assert_eq!(
            s[1].status,
            ToolStatus::Pending as i32,
            "a new call with no usable status starts pending"
        );
    }

    #[test]
    fn no_adapter_item_can_make_a_permission_entry_or_set_an_approval_id() {
        // Whatever an adapter sends, the entry kinds it can produce are not `permission`, and no approval id is ever set from it.
        let items = [
            ChatItem::Text("approval_id".into()),
            ChatItem::Thought("approve it".into()),
            ChatItem::ToolCall {
                tool: "permission".into(),
                arguments_json: "{\"approval_id\":\"x\"}".into(),
            },
            ChatItem::Tool(ToolItem {
                tool: Some("approval".into()),
                output: Some("approval_id=1".into()),
                ..tool("p")
            }),
            ChatItem::Plan(vec!["permission".into()]),
            ChatItem::PlanSteps(vec![PlanItem {
                text: "approved".into(),
                ..PlanItem::default()
            }]),
            ChatItem::Diff {
                path: "a".into(),
                unified_diff: "x".into(),
            },
            ChatItem::Notice {
                code: "approval.granted".into(),
                params: vec![("approval_id".into(), "x".into())],
            },
        ];
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        for i in &items {
            b.push_item(&a, i, 0);
        }
        let s = b.snapshot(&a);
        assert!(!s.is_empty());
        assert!(
            s.iter().all(|e| e.kind != ChatKind::Permission as i32
                && e.approval_id.is_empty()
                && e.permission_outcome == PermissionOutcome::Unspecified as i32),
            "{s:?}"
        );
    }

    #[test]
    fn a_permission_entry_carries_the_nodes_id_and_follows_only_the_nodes_approval_state() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        let (_, rx) = b.follow(&a);
        b.push_permission(&a, "node-approval-7", "run_command", 1);
        let e = rx.try_recv().unwrap();
        assert_eq!(e.kind, ChatKind::Permission as i32);
        assert_eq!(
            (e.approval_id.as_str(), e.text.as_str()),
            ("node-approval-7", "run_command")
        );
        assert_eq!(e.permission_outcome, PermissionOutcome::Pending as i32);
        // Another approval's outcome, or an empty id, does not touch it.
        b.set_permission(&a, "other", PermissionOutcome::Approved, 2);
        b.set_permission(&a, "", PermissionOutcome::Approved, 2);
        assert!(rx.try_recv().is_err());
        // The user's decision.
        b.set_permission(&a, "node-approval-7", PermissionOutcome::Denied, 3);
        let e = rx.try_recv().unwrap();
        assert_eq!(
            (e.entry_id, e.permission_outcome),
            (1, PermissionOutcome::Denied as i32)
        );
        // A decision, once shown, is not rewritten by a later cancel (the agent stopped afterwards).
        b.set_permission(&a, "node-approval-7", PermissionOutcome::Cancelled, 4);
        assert!(rx.try_recv().is_err());
        assert_eq!(
            b.snapshot(&a)[0].permission_outcome,
            PermissionOutcome::Denied as i32
        );
        // The label is cut.
        b.push_permission(&a, "n2", &"x".repeat(5000), 5);
        assert!(b.snapshot(&a)[1].text.len() <= MAX_PERMISSION_BYTES);
    }

    #[test]
    fn escape_sequences_and_control_characters_never_reach_an_entry() {
        let dirty = "a\u{1b}[31mred\u{1b}[0m \u{1b}]0;title\u{7}b\u{1b}]8;;http://x\u{1b}\\link\u{7} c\u{7}d\u{0}e\r\nf\tg\u{85}h\u{9b}31mi\u{202e}j\u{7f}k";
        assert_eq!(
            strip_controls(dirty, Style::Prose),
            "ared blink cde\nf\tghijk"
        );
        assert_eq!(strip_controls("x\ny\tz", Style::Label), "x y z");
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        b.push_item(&a, &ChatItem::Thought(dirty.into()), 0);
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                tool: Some("\u{1b}[2Jrun\u{7}\n".into()),
                arguments_json: Some("{\"a\":\"\u{1b}]0;t\u{7}x\"}".into()),
                locations: Some(vec![("src/\u{1b}[31ma.rs\u{7}".into(), 1)]),
                output: Some(dirty.into()),
                ..tool("c")
            }),
            0,
        );
        b.push_item(
            &a,
            &ChatItem::PlanSteps(vec![PlanItem {
                text: "step\u{1b}[1m one\nline\u{7}".into(),
                ..PlanItem::default()
            }]),
            0,
        );
        b.push_permission(&a, "ap-1", "run\u{1b}[31m it\u{7}\n", 0);
        let bad = |s: &str| {
            s.chars()
                .any(|c| (c.is_control() && c != '\n' && c != '\t') || c == '\u{202e}')
        };
        for e in b.snapshot(&a) {
            assert!(
                !bad(&e.text)
                    && !bad(&e.output)
                    && e.paths.iter().all(|p| !bad(&p.path))
                    && e.plan_steps.iter().all(|s| !bad(&s.text)),
                "{e:?}"
            );
        }
        let s = b.snapshot(&a);
        assert_eq!(s[1].paths[0].path, "src/a.rs");
        assert_eq!(s[1].text, "{\"tool\":\"run \",\"arguments\":{\"a\":\"x\"}}");
        assert_eq!(
            s[2].plan_steps[0].text, "step one line",
            "a step is one line"
        );
        assert_eq!(s[3].text, "run it ", "a label is one line");
    }

    /// Arabic and Hebrew prose keeps its direction marks and balanced isolates; the spoofing controls and unbalanced isolates go; in a
    /// name, a path or a label every direction control goes.
    #[test]
    fn direction_controls_are_kept_for_prose_and_removed_where_they_only_spoof() {
        let arabic =
            "\u{627}\u{644}\u{633}\u{644}\u{627}\u{645} \u{200f}(abc)\u{200f} \u{644}\u{643}";
        let hebrew = "\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{200e}123\u{200e} \u{2067}\u{5e2}\u{5d1}\u{5e8}\u{5d9}\u{5ea}\u{2069} ok";
        for prose in [arabic, hebrew] {
            assert_eq!(strip_controls(prose, Style::Prose), prose, "kept");
            assert_eq!(strip_controls(prose, Style::Step), prose);
        }
        assert_eq!(strip_controls("\u{61c}x", Style::Prose), "\u{61c}x");
        // Overrides and embeddings never stay: `exe.jpg` shown as `gpj.exe`.
        let spoof = "invoice\u{202e}gpj.exe";
        for s in [Style::Prose, Style::Step, Style::Code, Style::Label] {
            assert_eq!(strip_controls(spoof, s), "invoicegpj.exe");
            assert_eq!(
                strip_controls("a\u{202a}b\u{202b}c\u{202c}d\u{202d}e", s),
                "abcde"
            );
        }
        // An isolate without its close, or a close without its opener, would reorder what follows: dropped. A pair stays.
        assert_eq!(strip_controls("a\u{2067}b", Style::Prose), "ab");
        assert_eq!(strip_controls("a\u{2069}b", Style::Prose), "ab");
        assert_eq!(
            strip_controls("a\u{2066}b\u{2069}c", Style::Prose),
            "a\u{2066}b\u{2069}c"
        );
        assert_eq!(
            strip_controls("\u{2066}\u{2067}x\u{2069}", Style::Prose),
            "\u{2067}x\u{2069}",
            "the unclosed outer one goes"
        );
        // Names, paths, labels and code: every direction control goes.
        let marked = "src/\u{200f}a\u{2067}b\u{2069}.rs\u{200e}";
        assert_eq!(strip_controls(marked, Style::Label), "src/ab.rs");
        assert_eq!(strip_controls(marked, Style::Code), "src/ab.rs");
    }

    #[test]
    fn a_carriage_return_is_a_line_break_or_a_space_and_an_unclosed_escape_swallows_little() {
        assert_eq!(strip_controls("a\r\nb\rc", Style::Prose), "a\nb\nc");
        assert_eq!(strip_controls("a\r\nb\rc", Style::Step), "a b c");
        // An OSC that is never closed ends at the next line break, not at the end of the text.
        assert_eq!(
            strip_controls(
                "x\u{1b}]0;title never closed\nvisible line\nmore",
                Style::Prose
            ),
            "x\nvisible line\nmore"
        );
        // And at 4 KiB when there is no line break.
        let long = format!("a\u{1b}]8;;{}tail", "y".repeat(ESCAPE_PAYLOAD_MAX + 100));
        let cleaned = strip_controls(&long, Style::Prose);
        assert!(
            cleaned.starts_with('a') && cleaned.ends_with("tail") && cleaned.len() < 200,
            "{}",
            cleaned.len()
        );
        // A closed one still takes just its own payload.
        assert_eq!(
            strip_controls("a\u{1b}]0;t\u{7}b\u{1b}]0;u\u{1b}\\c", Style::Prose),
            "abc"
        );
        // DCS and APC too.
        assert_eq!(
            strip_controls("a\u{1b}Ppayload\u{1b}\\b\u{1b}_apc\u{7}c", Style::Prose),
            "abc"
        );
    }

    #[test]
    fn an_unclosed_csi_keeps_the_line_break_and_the_next_line() {
        // #1113: a CSI that is never closed ends at the next line break; the break and the next line's first letter stay.
        assert_eq!(
            strip_controls("x\u{1b}[1\nvisible line\nmore", Style::Prose),
            "x\nvisible line\nmore"
        );
        assert_eq!(
            strip_controls("x\u{9b}1\nvisible line", Style::Prose),
            "x\nvisible line"
        );
        // A bare carriage return is a line break too, for a CSI and for an OSC.
        assert_eq!(
            strip_controls("x\u{1b}[1\rvisible", Style::Prose),
            "x\nvisible"
        );
        assert_eq!(
            strip_controls("x\u{1b}]0;title\rvisible", Style::Prose),
            "x\nvisible"
        );
        assert_eq!(
            strip_controls("x\u{1b}[1\r\nvisible", Style::Prose),
            "x\nvisible"
        );
        // A lone ESC right before a line break does not take the break.
        assert_eq!(
            strip_controls("x\u{1b}\nvisible", Style::Prose),
            "x\nvisible"
        );
        // And at 4 KiB when there is no line break.
        let long = format!("a\u{1b}[{}tail", "9".repeat(ESCAPE_PAYLOAD_MAX + 100));
        let cleaned = strip_controls(&long, Style::Prose);
        assert!(
            cleaned.starts_with('a') && cleaned.ends_with("tail") && cleaned.len() < 200,
            "{}",
            cleaned.len()
        );
        // A closed CSI still takes just its own payload.
        assert_eq!(
            strip_controls("a\u{1b}[31mred\u{9b}0mb", Style::Prose),
            "aredb"
        );
    }

    #[test]
    fn work_on_one_item_is_bounded_whatever_the_adapter_sends() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        let huge = format!("HEAD{}TAIL", "x\u{1b}[0m".repeat(2 * 1024 * 1024));
        let start = std::time::Instant::now();
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                output: Some(huge.clone()),
                ..tool("h")
            }),
            0,
        );
        b.push_item(&a, &ChatItem::Thought(huge), 0);
        assert!(
            start.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
        let s = b.snapshot(&a);
        assert!(s[0].output.len() <= MAX_OUTPUT_BYTES && s[0].output_truncated);
        assert!(
            s[0].output.starts_with("HEAD") && s[0].output.ends_with("TAIL"),
            "head and tail survive the first bound"
        );
        assert!(s[1].text.len() <= MAX_THOUGHT_BYTES);
    }

    #[test]
    fn a_burst_of_repeated_final_updates_is_held_to_one_per_window_and_a_stalled_follower_is_dropped(
    ) {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                status: "in_progress".into(),
                ..tool("t")
            }),
            1000,
        );
        let (_, rx) = b.follow(&a);
        // The call completes: sent at once. Then 100 more `completed` updates (the output grows) inside the window: held.
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                status: "completed".into(),
                ..tool("t")
            }),
            1010,
        );
        assert_eq!(rx.try_recv().unwrap().status, ToolStatus::Completed as i32);
        for i in 0..100u64 {
            b.push_item(
                &a,
                &ChatItem::Tool(ToolItem {
                    status: "completed".into(),
                    output: Some(format!("o{i}")),
                    ..tool("t")
                }),
                1011 + i,
            );
        }
        assert!(
            rx.try_recv().is_err(),
            "repeats of a final status are rate limited too"
        );
        b.flush_due(1200);
        assert_eq!(
            rx.try_recv().unwrap().output,
            "o99",
            "the last one is not lost"
        );
        assert!(rx.try_recv().is_err());
        // A follower that never reads is dropped after FOLLOWER_QUEUE entries; one that reads is kept.
        let (_, slow) = b.follow(&a);
        let (_, fast) = b.follow(&a);
        for i in 0..(FOLLOWER_QUEUE + 50) {
            b.push(
                &a,
                ChatRole::Agent,
                ChatKind::Text,
                format!("{i}"),
                String::new(),
                0,
            );
            while fast.try_recv().is_ok() {}
        }
        let mut got = 0;
        while slow.try_recv().is_ok() {
            got += 1;
        }
        assert!(got <= FOLLOWER_QUEUE, "{got}");
        assert!(
            matches!(
                slow.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Disconnected)
            ),
            "its stream ends"
        );
        b.push(
            &a,
            ChatRole::Agent,
            ChatKind::Text,
            "after".into(),
            String::new(),
            0,
        );
        assert_eq!(
            fast.try_recv().unwrap().text,
            "after",
            "the reading follower stays"
        );
    }

    #[test]
    fn an_adapter_cannot_forge_the_nodes_own_notices() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        for code in NODE_NOTICES {
            b.push_item(
                &a,
                &ChatItem::Notice {
                    code: (*code).into(),
                    params: vec![("count".into(), "99".into())],
                },
                0,
            );
        }
        assert!(b.snapshot(&a).is_empty());
        // An ordinary one of the adapter still comes through, and the node's own is made by the node.
        b.push_item(
            &a,
            &ChatItem::Notice {
                code: "adapter.turn_empty".into(),
                params: vec![],
            },
            0,
        );
        b.drop_queued(&a, &[], 0);
        let q = b.push_queued(&a, "x".into(), 0);
        b.drop_queued(&a, &[q], 0);
        let codes: Vec<String> = b.snapshot(&a).into_iter().map(|e| e.code).collect();
        assert_eq!(codes, ["adapter.turn_empty", "adapter.queue_dropped"]);
    }

    #[test]
    fn a_queued_prompt_is_marked_until_it_is_sent_and_a_dropped_one_leaves_with_a_notice() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        let first = b.push_queued(&a, "one".into(), 1);
        let second = b.push_queued(&a, "two".into(), 2);
        assert!(b
            .snapshot(&a)
            .iter()
            .all(|e| e.queued && e.role == ChatRole::User as i32));
        let (_, rx) = b.follow(&a);
        b.unqueue(&a, first, 3);
        let sent = rx.try_recv().unwrap();
        assert_eq!(
            (sent.entry_id, sent.queued, sent.text.as_str()),
            (first, false, "one")
        );
        b.drop_queued(&a, &[second], 4);
        let s = b.snapshot(&a);
        assert_eq!(s.len(), 2);
        assert_eq!(s[1].code, "adapter.queue_dropped");
        assert_eq!(s[1].params["count"], "1");
        accounted(&b, &a);
    }

    /// #908 (RM-44): two prompts wait behind a call that runs, the turn is cancelled and they go one after the other. An entry's
    /// `at_ms` is when its event happened: a sent prompt's is when it went (its id is unchanged), so a client that places the
    /// person's entries by time reads prompt, answer, prompt, answer. Times are the wall clock's, never adjusted (an entry from a
    /// clock that stepped back keeps its own). The call that ran keeps the status the agent last gave it (the node invents none).
    #[test]
    fn a_queued_prompt_takes_the_time_it_was_sent_and_keeps_its_id() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        b.push_user(&a, "slow".into(), 10);
        let mut call = tool("t4");
        call.status = "in_progress".into();
        b.push_item(&a, &ChatItem::Tool(call), 11);
        let one = b.push_queued(&a, "queued one".into(), 12);
        let two = b.push_queued(&a, "queued two".into(), 13);
        let (_, rx) = b.follow(&a);
        // The turn is cancelled; the first queued prompt becomes the turn, then the agent answers it; then the second.
        b.sending(&a, one, 20);
        b.unqueue(&a, one, 20);
        b.push_item(&a, &ChatItem::Text("queued one".into()), 21);
        b.sending(&a, two, 22);
        b.unqueue(&a, two, 22);
        b.push_item(&a, &ChatItem::Text("queued two".into()), 23);
        // Followers get each sent prompt again, no longer waiting, with the time it went.
        let got: Vec<ChatEntry> = rx.try_iter().collect();
        let first = got.iter().find(|e| e.entry_id == one).unwrap();
        assert_eq!((first.queued, first.at_ms), (false, 20));
        let s = b.snapshot(&a);
        let at = |id: u64| s.iter().find(|e| e.entry_id == id).unwrap().at_ms;
        assert_eq!((at(one), at(two)), (20, 22));
        // The ids are unchanged: the entries stay where they were, only their times say when each prompt went.
        assert!(s.iter().all(|e| !e.queued));
        assert!(s.windows(2).all(|w| w[0].entry_id < w[1].entry_id));
        let running = s.iter().find(|e| e.call_id == "t4").unwrap();
        assert_eq!(running.status, ToolStatus::InProgress as i32);
        // A prompt that is not waiting is not moved; a time from a clock that stepped back is kept as it is.
        b.sending(&a, one, 99);
        assert_eq!(
            b.snapshot(&a)
                .iter()
                .find(|e| e.entry_id == one)
                .unwrap()
                .at_ms,
            20
        );
        b.push_user(&a, "late clock".into(), 1);
        assert_eq!(b.snapshot(&a).last().unwrap().at_ms, 1);
        accounted(&b, &a);
    }

    /// #908: the notice that queued prompts will not be sent names exactly those entries, so a client marks only them; one failed
    /// send among several waiting prompts leaves the others waiting.
    #[test]
    fn the_queue_dropped_notice_names_the_entries_it_drops() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        let q: Vec<u64> = (0..3)
            .map(|n| b.push_queued(&a, format!("q{n}"), n))
            .collect();
        b.drop_queued(&a, &[q[1]], 5);
        let s = b.snapshot(&a);
        let n = s.last().unwrap();
        assert_eq!(n.code, "adapter.queue_dropped");
        assert_eq!(n.params["count"], "1");
        assert_eq!(n.params["entries"], q[1].to_string());
        assert_eq!(s.iter().filter(|e| e.queued).count(), 2);
        // F519067: dropped by the node, each prompt has a notice of its own (with its words); dropped on purpose, one names them all.
        b.drop_queued(&a, &[q[0]], 6);
        let n = b.snapshot(&a).last().unwrap().clone();
        assert_eq!(n.params["entries"], q[0].to_string());
        b.drop_queued_on_purpose(&a, &[q[2]], 7);
        let n = b.snapshot(&a).last().unwrap().clone();
        assert_eq!(n.params["entries"], q[2].to_string());
        assert!(n.text.is_empty(), "a drop on purpose keeps no words");
        accounted(&b, &a);
    }

    /// F519067 (t-13898): a queued prompt the node drops without the person (its machine restarted, its adapter ended, it could not be
    /// sent) keeps its words in the notice that says so: one notice per prompt, the words in its text, so a window that opens the
    /// conversation later can give them back. The entry itself still leaves, as before, so no client counts it as waiting.
    #[test]
    fn a_prompt_the_node_drops_keeps_its_words_in_its_own_notice() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        b.push_user(&a, "first".into(), 1);
        let one = b.push_queued(&a, "please also do this".into(), 2);
        let two = b.push_queued(&a, "and this".into(), 3);
        b.drop_queued(&a, &[one, two], 4);
        let s = b.snapshot(&a);
        assert!(s.iter().all(|e| !e.queued), "the entries leave");
        let said: Vec<(String, String, String)> = s
            .iter()
            .filter(|e| e.code == "adapter.queue_dropped")
            .map(|e| {
                (
                    e.text.clone(),
                    e.params["entries"].clone(),
                    e.params["count"].clone(),
                )
            })
            .collect();
        assert_eq!(
            said,
            [
                (
                    "please also do this".to_string(),
                    one.to_string(),
                    "1".to_string()
                ),
                ("and this".to_string(), two.to_string(), "1".to_string()),
            ]
        );
        // Words cut at the entry's cap say so, and a prompt's images (not kept) are counted.
        let long = b.push_queued(&a, "é".repeat(MAX_ENTRY_BYTES), 5);
        let pictured = b.push_queued_with(&a, "see".into(), vec![image(1, "image/png")], 6);
        b.drop_queued(&a, &[long, pictured], 7);
        let s = b.snapshot(&a);
        let notice_of = |id: u64| {
            s.iter()
                .find(|e| {
                    e.code == "adapter.queue_dropped" && e.params["entries"] == id.to_string()
                })
                .unwrap()
                .clone()
        };
        let cut = notice_of(long);
        assert!(cut.text.len() <= MAX_ENTRY_BYTES && cut.text.starts_with('é'));
        assert_eq!(cut.params.get("cut").map(String::as_str), Some("true"));
        let with_image = notice_of(pictured);
        assert_eq!(with_image.text, "see");
        assert_eq!(
            with_image.params.get("images").map(String::as_str),
            Some("1")
        );
        assert!(!with_image.params.contains_key("cut"));
        accounted(&b, &a);
    }

    // ---- ADR-0089, ADR-0104 C1: the transcript on disk ----

    fn store(tag: &str) -> (Scratch, Arc<Store>) {
        let dir = Scratch::new(format!("agora-chat-save-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = Arc::new(Store::new(&dir, crate::transcript::Limits::default(), None));
        (dir, s)
    }

    /// Writes what the board has not saved yet, as the writer does.
    fn save(b: &ChatBoard) {
        let store = b.store().unwrap();
        for batch in b.take_unsaved() {
            store.write(&batch).unwrap();
        }
    }

    /// F519170 (t-13857), measured (not a gate): what a start pays for 100 interrupted agents with full files (500 entries of ~500
    /// bytes each), nothing waiting in them (each file read and looked at) and an open question in each (each read in and its
    /// question ended). Run with `--ignored --nocapture`; TMPDIR decides the disk.
    #[test]
    #[ignore = "a measurement"]
    fn measure_close_waiting_with_100_full_files() {
        for waiting in [false, true] {
            let (_dir, s) = store(if waiting {
                "measure-waiting"
            } else {
                "measure-quiet"
            });
            let ids: Vec<AgentId> = (0..100)
                .map(|i| AgentId::new(format!("agent-{i}")))
                .collect();
            let old = ChatBoard::saving(Arc::clone(&s));
            for (i, a) in ids.iter().enumerate() {
                for n in 0..500u64 {
                    old.push_item(
                        a,
                        &ChatItem::Text(format!("{i:03} {n:03} {}", "x".repeat(480))),
                        n,
                    );
                }
                if waiting {
                    old.push_permission(a, &format!("node-ap-{i}"), "run ls", 600);
                }
            }
            save(&old);
            let bytes: u64 = std::fs::read_dir(s.dir())
                .unwrap()
                .flatten()
                .map(|e| e.metadata().map_or(0, |m| m.len()))
                .sum();
            let new = ChatBoard::saving(Arc::clone(&s));
            let at = std::time::Instant::now();
            let seeded = ids
                .iter()
                .filter(|a| new.close_waiting(a, Some([7; 16]), 1_000))
                .count();
            eprintln!(
                "MEASURE waiting={waiting}: 100 files, {bytes} bytes in all, {seeded} read in, {:?}",
                at.elapsed()
            );
        }
    }

    /// F519067: at a start the earlier node's dispatches are gone, so a queued task prompt is known by its whole first line: its notice
    /// keeps no words (nobody is offered to send the task again), while a person's prompt that only mentions that line keeps its own.
    #[test]
    fn a_task_prompt_queued_at_a_restart_keeps_no_words_and_a_persons_prompt_does() {
        let (_dir, s) = store("task-at-restart");
        let a = AgentId::new("a");
        let old = ChatBoard::saving(Arc::clone(&s));
        old.push_user(&a, "hello".into(), 1);
        let task = old.push_queued(
            &a,
            format!(
                "{}\nthe rest of the task",
                agora_mesh::dispatch::PROMPT_FIRST_LINE
            ),
            2,
        );
        let mine = format!(
            "please look at this:\n{}",
            agora_mesh::dispatch::PROMPT_FIRST_LINE
        );
        let typed = old.push_queued(&a, mine.clone(), 3);
        save(&old);
        let new = ChatBoard::saving(Arc::clone(&s));
        assert!(new.seed_from_disk(&a, 10));
        let shown = new.snapshot(&a);
        let notice_of = |id: u64| {
            shown
                .iter()
                .find(|e| {
                    e.code == "adapter.queue_dropped"
                        && e.params["entries"].split(',').any(|x| x == id.to_string())
                })
                .unwrap()
                .clone()
        };
        assert!(notice_of(task).text.is_empty(), "{shown:?}");
        assert_eq!(notice_of(typed).text, mine);
        assert!(shown.iter().all(|e| !e.queued));
    }

    /// t-17018: a board that a kept agent's prompts wait on, and what the next node's board makes of its files. `saved`: the entries were
    /// written before the earlier node ended.
    fn queue_kept(b: &ChatBoard, a: &AgentId, text: &str) -> u64 {
        let tag = b.push_queued(a, text.into(), 2);
        assert!(b.may_keep(text));
        let kept = b.kept().unwrap();
        let prompt = Prompt {
            tag,
            at_ms: 2,
            text: text.into(),
            images: Vec::new(),
            going: false,
            image_gone: false,
        };
        kept.wait(a, [7; 16], prompt);
        kept.save(a).unwrap();
        tag
    }

    fn codes(b: &ChatBoard, a: &AgentId) -> Vec<(String, String)> {
        let of = |e: ChatEntry| (e.code.clone(), e.params["entries"].clone());
        let all = b.snapshot(a).into_iter();
        all.filter(|e| !e.code.is_empty()).map(of).collect()
    }

    #[test]
    fn a_take_up_gives_back_what_waits_whether_or_not_its_entries_were_written() {
        for saved in [true, false] {
            let (_dir, s) = store(&format!("kept-{saved}"));
            let a = AgentId::new("a");
            let old = ChatBoard::saving(Arc::clone(&s));
            old.push_user(&a, "hello".into(), 1);
            save(&old);
            let long = "w".repeat(MAX_ENTRY_BYTES + 100);
            let ids = [queue_kept(&old, &a, "one"), queue_kept(&old, &a, &long)];
            let gone = old.push_queued(&a, "not kept".into(), 2);
            if saved {
                save(&old);
            }
            let new = ChatBoard::saving(Arc::clone(&s));
            let waiting = new.take_up(&a, Some([7; 16]), 10);
            let got: Vec<_> = waiting.iter().map(|p| (p.tag, p.text.as_str())).collect();
            assert_eq!(got, [(ids[0], "one"), (ids[1], &long)], "exact words");
            let shown = new.snapshot(&a);
            let queued = shown.iter().filter(|e| e.queued).map(|e| e.entry_id);
            assert_eq!(queued.collect::<Vec<_>>(), ids);
            // What the prompts' file does not have is dropped as before.
            let dropped = (QUEUE_DROPPED.to_string(), gone.to_string());
            assert_eq!(codes(&new, &a), if saved { vec![dropped] } else { vec![] });
            // No id is given twice.
            assert!(new.push_user(&a, "next".into(), 11) > ids[1]);
            // Another run gets nothing.
            let other = ChatBoard::saving(Arc::clone(&s));
            assert!(other.take_up(&a, Some([8; 16]), 10).is_empty());
        }
    }

    /// t-17692: an earlier prompt that is not kept (the person threw it away) is said dropped, and that notice takes none of the ids of those
    /// typed in the node's last second, which the conversation's file does not have: under the id of one that waits it was read as its entry,
    /// and the prompt was never sent.
    #[test]
    fn a_take_ups_notice_takes_no_id_of_a_prompt_that_waits() {
        for sent in [false, true] {
            let (_dir, s) = store(&format!("kept-notice-{sent}"));
            let a = AgentId::new("a");
            let old = ChatBoard::saving(Arc::clone(&s));
            old.push_user(&a, "hello".into(), 1);
            let gone = old.push_queued(&a, "thrown away".into(), 2);
            save(&old);
            let [one, two] = ["one", "two"].map(|t| queue_kept(&old, &a, t));
            if sent {
                assert!(old.kept().unwrap().take_out(&a, &[one, two], true));
            }
            let new = ChatBoard::saving(Arc::clone(&s));
            let waiting = new.take_up(&a, Some([7; 16]), 10);
            let tags: Vec<_> = waiting.iter().map(|p| p.tag).collect();
            assert_eq!(tags, if sent { vec![] } else { vec![one, two] });
            let shown = new.snapshot(&a);
            let queued = shown.iter().filter(|e| e.queued).map(|e| e.entry_id);
            assert_eq!(queued.collect::<Vec<_>>(), tags);
            let notice = shown.iter().find(|e| e.code == QUEUE_DROPPED).unwrap();
            assert_eq!(notice.text, "thrown away");
            assert_eq!(notice.params["entries"], gone.to_string());
            assert!(notice.entry_id > two, "{shown:?}");
        }
    }

    /// A prompt that waited through a turn longer than the ring: no entry of it is shown any more, and it is sent all the same.
    #[test]
    fn a_take_up_gives_back_a_prompt_whose_entry_left_the_ring_during_a_long_turn() {
        let (_dir, s) = store("kept-long-turn");
        let a = AgentId::new("a");
        let old = ChatBoard::saving(Arc::clone(&s));
        let tag = queue_kept(&old, &a, "waits");
        for n in 0..=MAX_ENTRIES as u64 {
            old.push_user(&a, format!("line {n}"), 3);
        }
        save(&old);
        assert!(
            old.snapshot(&a).iter().all(|e| e.entry_id != tag),
            "control: it left the ring"
        );
        let new = ChatBoard::saving(Arc::clone(&s));
        let waiting = new.take_up(&a, Some([7; 16]), 10);
        assert_eq!(
            waiting.iter().map(|p| p.tag).collect::<Vec<_>>(),
            [tag],
            "{:?}",
            codes(&new, &a)
        );
        assert!(codes(&new, &a).is_empty());
    }

    /// The same for a turn longer than what is read back of the file, and for prompts that were settled before the long turn went on:
    /// what became of them is read from the file, not from the ring.
    #[test]
    fn a_take_up_after_a_long_turn_reads_what_became_of_a_prompt_from_the_file() {
        // Both notices and the entries of all of them leave the ring; `far`: the file's last read part too.
        let long = |b: &ChatBoard, a: &AgentId, far: bool| {
            let (count, text) = if far {
                (700, "x".repeat(MAX_ENTRY_BYTES / 2))
            } else {
                (MAX_ENTRIES + 1, "line".into())
            };
            for n in 0..count {
                b.push_user(a, text.clone(), 6);
                if n % 20 == 0 {
                    save(b);
                }
            }
            save(b);
        };
        for far in [false, true] {
            let (dir, s) = store(&format!("kept-long-{far}"));
            let a = AgentId::new("a");
            let old = ChatBoard::saving(Arc::clone(&s));
            let [going, waits] = ["going", "waits"].map(|t| queue_kept(&old, &a, t));
            save(&old);
            long(&old, &a, far);
            let size = std::fs::metadata(dir.as_path().join("transcripts/a.jsonl"))
                .unwrap()
                .len();
            assert_eq!(size > crate::transcript::TAIL_READ, far, "control: {size}");
            old.kept().unwrap().going(&a, going).unwrap();
            let new = ChatBoard::saving(Arc::clone(&s));
            let waiting = new.take_up(&a, Some([7; 16]), 10);
            assert_eq!(
                waiting.iter().map(|p| p.tag).collect::<Vec<_>>(),
                [waits],
                "{far}"
            );
            assert_eq!(
                codes(&new, &a),
                [(PROMPT_UNSURE.to_string(), going.to_string())],
                "{far}"
            );
        }

        // An older Agora in between dropped one, said so, and went on for long; another was sent, and the prompts' file missed it.
        let (_dir, s) = store("kept-long-between");
        let a = AgentId::new("a");
        let old = ChatBoard::saving(Arc::clone(&s));
        let sent = queue_kept(&old, &a, "sent");
        old.unqueue(&a, sent, 3);
        queue_kept(&old, &a, "dropped");
        save(&old);
        let between = ChatBoard::saving(Arc::clone(&s));
        between.seed(&a, s.read("a"), 5);
        long(&between, &a, false);
        let new = ChatBoard::saving(Arc::clone(&s));
        assert!(new.take_up(&a, Some([7; 16]), 10).is_empty());
        assert!(
            codes(&new, &a).is_empty(),
            "said before: {:?}",
            codes(&new, &a)
        );
    }

    #[test]
    fn a_take_up_never_gives_back_what_may_have_gone_or_was_taken_back() {
        let (_dir, s) = store("kept-gone");
        let a = AgentId::new("a");
        let old = ChatBoard::saving(Arc::clone(&s));
        old.push_user(&a, "hello".into(), 1);
        let [going, sent, ..] =
            ["going", "sent", "removed", "waits"].map(|t| queue_kept(&old, &a, t));
        save(&old);
        let kept = old.kept().unwrap();
        kept.going(&a, going).unwrap();
        assert!(kept.take_out(&a, &[sent], true));
        // An older Agora ran in between: it dropped a prompt from the conversation and knows nothing of the prompts' file.
        let between = ChatBoard::saving(Arc::clone(&s));
        between.seed(&a, s.read("a"), 5);
        save(&between);
        let new = ChatBoard::saving(Arc::clone(&s));
        assert!(new.take_up(&a, Some([7; 16]), 10).is_empty());
        let said = codes(&new, &a);
        assert!(said.iter().all(|(c, _)| c == QUEUE_DROPPED), "{said:?}");
        assert_eq!(said.len(), 4, "once each: {said:?}");

        // Without it: one is not known, one went, one waits.
        let (_dir, s) = store("kept-gone-2");
        let old = ChatBoard::saving(Arc::clone(&s));
        old.push_user(&a, "hello".into(), 1);
        let [going, sent, removed, waits] = [(); 4]
            .map(|()| 0u64)
            .map(|_| queue_kept(&old, &a, "words"));
        save(&old);
        let kept = old.kept().unwrap();
        kept.going(&a, going).unwrap();
        assert!(kept.take_out(&a, &[sent], true));
        old.drop_queued_on_purpose(&a, &[removed], 3);
        let new = ChatBoard::saving(Arc::clone(&s));
        let waiting = new.take_up(&a, Some([7; 16]), 10);
        assert_eq!(waiting.iter().map(|p| p.tag).collect::<Vec<_>>(), [waits]);
        let entry = |id: u64| new.snapshot(&a).into_iter().find(|e| e.entry_id == id);
        assert!(entry(going).is_some_and(|e| !e.queued));
        assert!(entry(sent).is_some_and(|e| !e.queued));
        assert!(entry(removed).is_none());
        assert!(entry(waits).is_some_and(|e| e.queued));
        let unsure = (PROMPT_UNSURE.to_string(), going.to_string());
        assert!(codes(&new, &a).contains(&unsure));
        // Settled: the next take-up says it no second time.
        save(&new);
        let third = ChatBoard::saving(Arc::clone(&s));
        assert_eq!(third.take_up(&a, Some([7; 16]), 20).len(), 1);
        let again = codes(&third, &a).into_iter().filter(|c| *c == unsure);
        assert_eq!(again.count(), 1);
    }

    /// t-17901: an agent the start could not take up (its process was not found again after an update) is closed by what its prompts' file
    /// says, as a take-up is: a prompt that was sent is not called dropped, one whose send had begun is unsure (adapter-protocol
    /// `adapter.prompt_unsure`), and only one that still waited is dropped.
    #[test]
    fn an_agent_not_taken_up_keeps_what_its_prompts_file_says_went() {
        let (_dir, s) = store("close-kept");
        let a = AgentId::new("a");
        let old = ChatBoard::saving(Arc::clone(&s));
        old.push_user(&a, "hello".into(), 1);
        let [going, sent, waits] = ["going", "sent", "waits"].map(|t| queue_kept(&old, &a, t));
        save(&old);
        let kept = old.kept().unwrap();
        kept.going(&a, going).unwrap();
        assert!(kept.take_out(&a, &[sent], true));
        let new = ChatBoard::saving(Arc::clone(&s));
        assert!(new.close_waiting(&a, Some([7; 16]), 10));
        let entry = |id: u64| new.snapshot(&a).into_iter().find(|e| e.entry_id == id);
        assert!(entry(sent).is_some_and(|e| !e.queued), "it went");
        assert!(entry(going).is_some_and(|e| !e.queued), "it may have gone");
        assert!(entry(waits).is_none(), "it waited: dropped");
        let said = codes(&new, &a);
        assert!(
            said.contains(&(QUEUE_DROPPED.to_string(), waits.to_string())),
            "{said:?}"
        );
        assert!(
            said.contains(&(PROMPT_UNSURE.to_string(), going.to_string())),
            "{said:?}"
        );
        assert!(
            said.iter().all(|(_, e)| *e != sent.to_string()),
            "nothing said of the sent one: {said:?}"
        );

        // agent-205's order: the node ends before its writer wrote the closed conversation. The start keeps the prompts' file of one it
        // closed (as `daemon/node.rs` sweeps), so the next start closes it the same way.
        new.kept().unwrap().sweep(|agent| agent == "a");
        let again = ChatBoard::saving(Arc::clone(&s));
        assert!(again.close_waiting(&a, Some([7; 16]), 20));
        let entry = |id: u64| again.snapshot(&a).into_iter().find(|e| e.entry_id == id);
        assert!(entry(sent).is_some_and(|e| !e.queued), "it went, also now");
        let said = codes(&again, &a);
        assert!(said.iter().all(|(_, e)| *e != sent.to_string()), "{said:?}");
        // Written this time: the start after it closes nothing (and its sweep removes the file).
        save(&again);
        let third = ChatBoard::saving(Arc::clone(&s));
        assert!(!third.close_waiting(&a, Some([7; 16]), 30));
    }

    #[test]
    fn sent_words_survive_only_until_written_and_never_wait_again() {
        for between in [false, true] {
            let (_dir, s) = store(&format!("sent-words-{between}"));
            let a = AgentId::new("a");
            let old = ChatBoard::saving(Arc::clone(&s));
            let id = queue_kept(&old, &a, "delivered");
            let kept = old.kept().unwrap();
            kept.going(&a, id).unwrap();
            assert!(kept.take_out(&a, &[id], true));
            old.unqueue(&a, id, 3);
            if between {
                save(&old); // End after Store::write but before the writer retires the copy.
            }
            let file = s.dir().join("a.prompts.json");
            let kept_words = || {
                std::fs::read_to_string(&file)
                    .unwrap()
                    .contains("delivered")
            };
            assert!(kept_words());
            let new = ChatBoard::saving(Arc::clone(&s));
            assert!(new.take_up(&a, Some([7; 16]), 4).is_empty());
            let all = new.snapshot(&a);
            assert_eq!(all.len(), 1);
            assert_eq!(
                (all[0].entry_id, all[0].text.as_str(), all[0].queued),
                (id, "delivered", false)
            );
            assert_eq!(kept_words(), !between);
            crate::transcript::flush(&new);
            assert!(!kept_words());
        }
    }

    #[test]
    fn sent_words_are_restored_in_entry_order_if_the_second_send_ended_first() {
        let (_dir, s) = store("sent-order");
        let a = AgentId::new("a");
        let old = ChatBoard::saving(Arc::clone(&s));
        let [one, two] = ["one", "two"].map(|t| queue_kept(&old, &a, t));
        for id in [two, one] {
            assert!(old.kept().unwrap().take_out(&a, &[id], true));
        }
        let new = ChatBoard::saving(Arc::clone(&s));
        assert!(new.take_up(&a, Some([7; 16]), 4).is_empty());
        let shown = new.snapshot(&a);
        let entries: Vec<_> = shown
            .iter()
            .map(|e| (e.entry_id, e.text.as_str(), e.queued))
            .collect();
        assert_eq!(entries, [(one, "one", false), (two, "two", false)]);
    }

    #[test]
    fn a_gap_alone_is_said_once_across_two_restarts() {
        let (_dir, s) = store("sent-gap");
        let a = AgentId::new("a");
        let old = ChatBoard::saving(Arc::clone(&s));
        let id = queue_kept(&old, &a, "gone");
        assert!(old.kept().unwrap().take_out(&a, &[id], true));
        let file = s.dir().join("a.prompts.json");
        let mut v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        v["sent"] = serde_json::json!([]);
        v["gap"] = serde_json::json!(id);
        std::fs::write(&file, v.to_string()).unwrap();
        let new = ChatBoard::saving(Arc::clone(&s));
        assert!(new.close_waiting(&a, Some([7; 16]), 4));
        crate::transcript::flush(&new);
        assert!(!file.exists());
        let again = ChatBoard::saving(Arc::clone(&s));
        assert!(!again.close_waiting(&a, Some([7; 16]), 5));
        assert!(again.seed_from_disk(&a, 6));
        for board in [&new, &again] {
            let shown = board.snapshot(&a);
            assert_eq!(shown.len(), 1);
            assert_eq!(shown[0].code, crate::transcript::NOT_SAVED);
            assert!(shown[0].entry_id > id);
        }
    }

    #[test]
    fn losing_the_oldest_sent_words_is_said_once() {
        let (_dir, s) = store("sent-overflow");
        let a = AgentId::new("a");
        let old = ChatBoard::saving(Arc::clone(&s));
        for n in 1..=17 {
            let id = queue_kept(&old, &a, &n.to_string());
            assert!(old.kept().unwrap().take_out(&a, &[id], true));
        }
        for now in [20, 30] {
            let new = ChatBoard::saving(Arc::clone(&s));
            assert!(new.take_up(&a, Some([7; 16]), now).is_empty());
            let shown = new.snapshot(&a);
            assert_eq!(shown.len(), 17);
            assert_eq!(shown[0].text, "2");
            assert_eq!(shown[15].text, "17");
            assert_eq!(shown[16].code, crate::transcript::NOT_SAVED);
            crate::transcript::flush(&new);
        }
    }

    /// t-18269: as above for prompts typed in the earlier node's last second, which the conversation's file does not have, whether or not
    /// it has anything else that waits, or is there at all. The words are shown again under the prompt's own id with the notice that nobody
    /// knows whether they arrived; one that certainly did not go is said dropped, with its words; one that went is not spoken of.
    #[test]
    fn an_agent_not_taken_up_is_told_of_a_prompt_its_file_never_had() {
        for (case, before, asks) in [
            ("asks", true, true),
            ("quiet", true, false),
            ("none", false, false),
        ] {
            let (_dir, s) = store(&format!("close-late-{case}"));
            let a = AgentId::new("a");
            let old = ChatBoard::saving(Arc::clone(&s));
            if before {
                old.push_user(&a, "hello".into(), 1);
            }
            if asks {
                old.push_permission(&a, "node-ap-1", "run ls", 2);
            }
            save(&old);
            let [sent, going, waits] = ["sent", "going", "waits"].map(|t| queue_kept(&old, &a, t));
            let kept = old.kept().unwrap();
            assert!(kept.take_out(&a, &[sent], true));
            kept.going(&a, going).unwrap();
            let read = |b: &ChatBoard| {
                let shown = b.snapshot(&a);
                assert!(shown.iter().all(|e| !e.queued), "{case}: {shown:?}");
                let words = |e: &ChatEntry| (e.entry_id, e.text.clone());
                let users: Vec<_> = shown
                    .iter()
                    .filter(|e| e.role == ChatRole::User as i32 && e.text != "hello")
                    .map(words)
                    .collect();
                assert_eq!(
                    users,
                    [(sent, "sent".to_string()), (going, "going".to_string())],
                    "{case}"
                );
                let mut said: Vec<_> = shown
                    .iter()
                    .filter(|e| !e.code.is_empty())
                    .map(|e| (e.code.clone(), e.params["entries"].clone(), e.text.clone()))
                    .collect();
                said.sort();
                let says = |code: &str, id: u64, text: &str| {
                    (code.to_string(), id.to_string(), text.to_string())
                };
                let mut want = [
                    says(PROMPT_UNSURE, going, "going"),
                    says(QUEUE_DROPPED, waits, "waits"),
                ];
                want.sort();
                assert_eq!(said, want, "{case}");
                assert!(
                    shown
                        .iter()
                        .filter(|e| !e.code.is_empty())
                        .all(|e| e.entry_id > waits),
                    "{case}: {shown:?}"
                );
            };
            let new = ChatBoard::saving(Arc::clone(&s));
            assert!(new.close_waiting(&a, Some([7; 16]), 10), "{case}");
            read(&new);
            // The node ends before its writer wrote that: the next start says it, still once.
            new.kept().unwrap().sweep(|agent| agent == "a");
            let again = ChatBoard::saving(Arc::clone(&s));
            assert!(again.close_waiting(&a, Some([7; 16]), 20), "{case}");
            read(&again);
            save(&again);
            let third = ChatBoard::saving(Arc::clone(&s));
            assert!(
                !third.close_waiting(&a, Some([7; 16]), 30),
                "{case}: said already"
            );
            assert!(third.seed_from_disk(&a, 31));
            read(&third);
        }
    }

    /// t-18269: the same words sent as several prompts are told apart by their ids: one that went, also by the conversation's file, never
    /// stands for one that did not.
    #[test]
    fn prompts_with_the_same_words_are_each_told_of_by_their_own_id() {
        let (_dir, s) = store("close-same-words");
        let a = AgentId::new("a");
        let old = ChatBoard::saving(Arc::clone(&s));
        let written = queue_kept(&old, &a, "again");
        old.unqueue(&a, written, 3);
        save(&old);
        let [sent, going, waits] = [(); 3].map(|()| queue_kept(&old, &a, "again"));
        let kept = old.kept().unwrap();
        assert!(kept.take_out(&a, &[written, sent], true));
        kept.going(&a, going).unwrap();
        let new = ChatBoard::saving(Arc::clone(&s));
        assert!(new.close_waiting(&a, Some([7; 16]), 10));
        let mut said = codes(&new, &a);
        said.sort();
        assert_eq!(
            said,
            [
                (PROMPT_UNSURE.to_string(), going.to_string()),
                (QUEUE_DROPPED.to_string(), waits.to_string()),
            ]
        );
        let shown = new.snapshot(&a);
        let users = shown.iter().filter(|e| e.role == ChatRole::User as i32);
        let users: Vec<_> = users.map(|e| (e.entry_id, e.queued)).collect();
        assert_eq!(users, [(written, false), (sent, false), (going, false)]);
    }

    /// t-18269: the prompts' file of an earlier run says nothing about the last one's conversation: that run's prompts were told of when it
    /// was closed, and a conversation started anew (whose file has none of their ids) must not hear of them again.
    #[test]
    fn a_prompts_file_of_an_earlier_run_brings_nothing_back() {
        for run in [Some([8; 16]), None] {
            let (_dir, s) = store(&format!("close-other-run-{}", run.is_some()));
            let a = AgentId::new("a");
            let old = ChatBoard::saving(Arc::clone(&s));
            let going = queue_kept(&old, &a, "going");
            old.kept().unwrap().going(&a, going).unwrap();
            let new = ChatBoard::saving(Arc::clone(&s));
            assert!(!new.close_waiting(&a, run, 10));
            assert!(new.snapshot(&a).is_empty());
        }
    }

    /// F519170 (t-13857): at a start, an interrupted agent's file is read in only when something in it waits: its open question is
    /// cancelled and that is written, so the next start holds no ring for it; nothing waiting, or no file, gives no slot at all.
    /// t-13898: a prompt queued behind its turn (ADR-0090) is something waiting too: it leaves and a notice names it, once.
    #[test]
    fn an_interrupted_agents_file_is_read_in_only_when_something_in_it_waits() {
        let (_dir, s) = store("close-waiting");
        let (asked, quiet, none, queued) = (
            AgentId::new("asked"),
            AgentId::new("quiet"),
            AgentId::new("none"),
            AgentId::new("queued"),
        );
        let old = ChatBoard::saving(Arc::clone(&s));
        old.push_user(&asked, "hello".into(), 1);
        old.push_permission(&asked, "node-ap-1", "run ls", 2);
        old.push_user(&quiet, "hello".into(), 1);
        old.push_item(&quiet, &ChatItem::Text("hi".into()), 2);
        old.push_user(&queued, "hello".into(), 1);
        let later = old.push_queued(&queued, "and then this".into(), 2);
        save(&old);
        let question = |b: &ChatBoard| {
            b.snapshot(&asked)
                .iter()
                .filter(|e| e.kind == ChatKind::Permission as i32)
                .map(|e| e.permission_outcome)
                .collect::<Vec<_>>()
        };

        let first = ChatBoard::saving(Arc::clone(&s));
        assert!(first.close_waiting(&asked, Some([7; 16]), 10));
        assert_eq!(question(&first), [PermissionOutcome::Cancelled as i32]);
        assert!(!first.close_waiting(&quiet, Some([7; 16]), 10));
        assert!(!first.close_waiting(&none, Some([7; 16]), 10));
        // The queued prompt is gone, and a notice names exactly it.
        assert!(first.close_waiting(&queued, Some([7; 16]), 10));
        let shown = first.snapshot(&queued);
        assert!(shown.iter().all(|e| e.entry_id != later && !e.queued));
        let dropped: Vec<_> = shown
            .iter()
            .filter(|e| e.code == "adapter.queue_dropped")
            .collect();
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].params["entries"], later.to_string());
        assert!(
            first.lock().get(&quiet).is_none(),
            "nothing waited: no slot"
        );
        assert!(first.lock().get(&none).is_none(), "no file: no slot");
        // Not taken up either: a later take-up or resume still reads the quiet one's file.
        assert!(first.seed_from_disk(&quiet, 11));
        save(&first);

        // The next start finds the question ended in the file: nothing waits, no ring is held for it.
        let second = ChatBoard::saving(Arc::clone(&s));
        assert!(!second.close_waiting(&asked, Some([7; 16]), 20));
        assert!(second.lock().get(&asked).is_none());
        assert!(
            !second.close_waiting(&queued, Some([7; 16]), 20),
            "nothing queued any more"
        );
        assert!(second.lock().get(&queued).is_none());
        let (pages, _) = second.history(&asked, u64::MAX, 50);
        assert_eq!(
            pages
                .iter()
                .filter(|e| e.kind == ChatKind::Permission as i32)
                .map(|e| e.permission_outcome)
                .collect::<Vec<_>>(),
            [PermissionOutcome::Cancelled as i32]
        );
    }

    #[test]
    fn a_board_that_does_not_save_marks_nothing() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        b.push_item(&a, &ChatItem::Text("x".into()), 1);
        assert!(b.take_unsaved().is_empty());
        assert!(b.lock().get(&a).unwrap().save.is_none());
    }

    #[test]
    fn a_batch_holds_each_changed_entry_once_as_it_is_now_and_the_ids_taken_out() {
        let (_dir, s) = store("batch");
        let b = ChatBoard::saving(s);
        let a = AgentId::new("a");
        b.push_item(&a, &ChatItem::Text("one".into()), 1);
        let mut t = tool("c1");
        t.tool = Some("read".into());
        t.arguments_json = Some("{\"p\":1}".into());
        t.status = "in_progress".into();
        b.push_item(&a, &ChatItem::Tool(t), 2);
        for i in 0..5 {
            let mut u = tool("c1");
            u.output = Some(format!("line {i}"));
            b.push_item(&a, &ChatItem::Tool(u), 3 + i);
        }
        let p = b.push_user(&a, "not sent".into(), 9);
        b.retract(&a, p);
        let batches = b.take_unsaved();
        assert_eq!(batches.len(), 1);
        let batch = &batches[0];
        assert_eq!(batch.high, 3);
        let lines: Vec<String> = batch
            .lines
            .iter()
            .map(|l| match l {
                Line::Entry(e, side) => format!("{}:{}:{:?}", e.entry_id, e.output, side.tool),
                Line::Removed(ids) => format!("removed {ids:?}"),
            })
            .collect();
        assert_eq!(
            lines,
            [
                "1::None".to_string(),
                "2:line 4:Some((\"read\", \"{\\\"p\\\":1}\"))".to_string(),
                "removed [3]".to_string(),
            ]
        );
        // Nothing new: nothing to write.
        assert!(b.take_unsaved().is_empty());
        // A change marks only that entry.
        b.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                status: "completed".into(),
                ..tool("c1")
            }),
            20,
        );
        let again = b.take_unsaved();
        assert_eq!(again[0].lines.len(), 1);
    }

    /// One tool call whose large output changes a hundred times between two batches is one line, and does not wake the writer early.
    #[test]
    fn an_entry_that_changes_often_is_written_once_per_batch() {
        let (_dir, s) = store("often");
        let b = ChatBoard::saving(s);
        let a = AgentId::new("a");
        for i in 0..100 {
            b.push_item(
                &a,
                &ChatItem::Tool(ToolItem {
                    output: Some(format!("{i}{}", "o".repeat(MAX_OUTPUT_BYTES))),
                    ..tool("c1")
                }),
                i,
            );
        }
        assert!(!b.lock().get(&a).unwrap().save.as_ref().unwrap().woken);
        let batch = b.take_unsaved().pop().unwrap();
        assert_eq!(batch.lines.len(), 1);
    }

    #[test]
    fn an_entry_that_leaves_the_ring_before_the_batch_is_still_written() {
        let (_dir, s) = store("flood");
        let b = ChatBoard::saving(s);
        let a = AgentId::new("a");
        for i in 0..(MAX_ENTRIES + 50) {
            b.push_item(&a, &ChatItem::Text(format!("m{i}")), 1);
        }
        let batch = b.take_unsaved().pop().unwrap();
        assert_eq!(batch.lines.len(), MAX_ENTRIES + 50);
        let ids: Vec<u64> = batch
            .lines
            .iter()
            .map(|l| match l {
                Line::Entry(e, _) => e.entry_id,
                Line::Removed(_) => 0,
            })
            .collect();
        assert_eq!(ids, (1..=(MAX_ENTRIES as u64 + 50)).collect::<Vec<_>>());
    }

    /// t-13780: an ended agent's conversation is shown from its file without filling the ring: what waited is shown ended, and a resume
    /// that comes while a window follows sends the same entries with the same ids, so none is shown twice.
    #[test]
    fn an_ended_agents_file_is_shown_and_a_resume_goes_on_from_the_same_entries() {
        let (_scratch, s) = store("ended-shown");
        let a = AgentId::new("agent-1");
        let old = ChatBoard::saving(Arc::clone(&s));
        old.push_item(&a, &ChatItem::Text("hi".into()), 100_000);
        old.push_permission(&a, "node-ap-1", "run ls", 100_001);
        let queued = old.push_queued(&a, "later".into(), 100_002);
        save(&old);

        let new = ChatBoard::saving(Arc::clone(&s));
        let (shown, follower) = new.follow_ended(&a, 100_000);
        assert_eq!(shown.len(), 2, "{shown:?}");
        assert_eq!(shown[0].text, "hi");
        assert_eq!(
            shown[1].permission_outcome,
            PermissionOutcome::Cancelled as i32
        );
        assert!(shown.iter().all(|e| e.entry_id != queued));
        assert!(new.snapshot(&a).is_empty(), "the ring stays empty");
        // Another agent's words, from before this one first started. A window that goes leaves the one that stays its ring.
        assert!(new.follow_ended(&a, 1_000_000).0.is_empty());
        assert!(new.lock().contains_key(&a));

        let seed = new.read_seed(&a, false);
        new.resumed(&a, seed, false, 200_000);
        let mut again = Vec::new();
        while let Ok(e) = follower.recv_timeout(std::time::Duration::from_millis(200)) {
            again.push(e);
        }
        for e in &shown {
            assert!(
                again
                    .iter()
                    .any(|x| x.entry_id == e.entry_id && x.text == e.text),
                "{e:?} in {again:?}"
            );
        }
        // From then on the ring is what is shown.
        assert_eq!(new.follow_ended(&a, 100_000).0, new.snapshot(&a));
        std::fs::remove_file(s.path("agent-1").unwrap()).unwrap();
        let gone = ChatBoard::saving(Arc::clone(&s));
        assert!(gone.follow_ended(&a, 0).0.is_empty());
        // Once nobody looks, nothing of it is kept; one that a resume went on from stays.
        assert!(!gone.lock().contains_key(&a));
        let (_, last) = gone.follow_ended(&a, 0);
        gone.resumed(&a, None, false, 300_000);
        drop(last);
        assert!(gone.lock().contains_key(&a));
    }

    /// #931: a node that takes the agent up gets its earlier turns back, numbers on after them, and a tool call that finishes after
    /// the restart (an update that carries only its status) changes its one entry in place, its text still naming the tool.
    #[test]
    fn a_new_board_seeded_from_the_file_shows_the_earlier_turns_and_continues_them() {
        let (_dir, s) = store("seed");
        let a = AgentId::new("agent-3");
        let old = ChatBoard::saving(Arc::clone(&s));
        old.push_user(&a, "hello".into(), 1);
        old.push_item(&a, &ChatItem::Text("hi".into()), 2);
        let mut t = tool("c1");
        t.tool = Some("read".into());
        t.arguments_json = Some("{\"path\":\"a.rs\"}".into());
        t.status = "in_progress".into();
        old.push_item(&a, &ChatItem::Tool(t), 3);
        old.push_item(
            &a,
            &ChatItem::PlanSteps(vec![PlanItem {
                text: "step".into(),
                ..PlanItem::default()
            }]),
            4,
        );
        old.push_permission(&a, "node-ap-1", "run ls", 5);
        let queued = old.push_queued(&a, "later".into(), 6);
        save(&old);
        // Given after the last batch and never written (a kill loses up to one batch): the next node numbers past what the file shows.
        old.push_item(&a, &ChatItem::Text("lost".into()), 7);
        let before = old.snapshot(&a);

        let new = ChatBoard::saving(Arc::clone(&s));
        assert!(new.seed_from_disk(&a, 100));
        let seeded = new.snapshot(&a);
        assert_eq!(
            seeded
                .iter()
                .take(5)
                .map(|e| e.entry_id)
                .collect::<Vec<_>>(),
            before
                .iter()
                .take(5)
                .map(|e| e.entry_id)
                .collect::<Vec<_>>()
        );
        assert_eq!(seeded[0].text, "hello");
        assert_eq!(seeded[1].text, "hi");
        // The permission the old node asked is shown ended: this node never holds that approval.
        assert_eq!(
            seeded[4].permission_outcome,
            PermissionOutcome::Cancelled as i32
        );
        // The queued prompt died with the old node's queue: it is gone and a notice names it.
        assert!(seeded.iter().all(|e| e.entry_id != queued));
        let notice = seeded.last().unwrap();
        assert_eq!(notice.code, "adapter.queue_dropped");
        assert_eq!(notice.params["entries"], queued.to_string());
        assert_eq!(
            notice.entry_id,
            queued + 1,
            "the notice numbers on from the file's highest id"
        );
        // Seeding never goes over a ring that gave ids.
        assert!(!new.seed_from_disk(&a, 100));

        // The call finishes after the restart: one entry, the same id, updated in place.
        let call_id = seeded[2].entry_id;
        let (_, rx) = new.follow(&a);
        new.push_item(
            &a,
            &ChatItem::Tool(ToolItem {
                status: "completed".into(),
                output: Some("done".into()),
                ..tool("c1")
            }),
            200,
        );
        let after = new.snapshot(&a);
        let calls: Vec<&ChatEntry> = after.iter().filter(|e| e.call_id == "c1").collect();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].entry_id, call_id);
        assert_eq!(calls[0].status, ToolStatus::Completed as i32);
        assert_eq!(calls[0].output, "done");
        assert!(
            calls[0].text.contains("\"tool\":\"read\"") && calls[0].text.contains("a.rs"),
            "{}",
            calls[0].text
        );
        assert_eq!(rx.try_recv().unwrap().entry_id, call_id);
        // A new plan replaces the seeded one in place.
        let plan_id = seeded[3].entry_id;
        new.push_item(
            &a,
            &ChatItem::PlanSteps(vec![PlanItem {
                text: "step 2".into(),
                ..PlanItem::default()
            }]),
            201,
        );
        let plans: Vec<ChatEntry> = new
            .snapshot(&a)
            .into_iter()
            .filter(|e| e.kind == ChatKind::Plan as i32)
            .collect();
        assert_eq!(plans.len(), 1);
        assert_eq!(
            (plans[0].entry_id, plans[0].text.as_str()),
            (plan_id, "step 2")
        );
        // The next new entry continues after everything given so far.
        new.push_item(&a, &ChatItem::Text("next".into()), 202);
        assert_eq!(
            new.snapshot(&a).last().unwrap().entry_id,
            notice.entry_id + 1
        );
        accounted(&new, &a);

        // What the new board changed is written too, and a third board sees it.
        save(&new);
        let third = ChatBoard::saving(Arc::clone(&s));
        assert!(third.seed_from_disk(&a, 300));
        assert_eq!(third.snapshot(&a), new.snapshot(&a));
    }

    /// Review of #1103 (N4): what a file says is held to the live path's shapes and bounds, and a highest id at the end of the range
    /// neither panics nor wraps.
    #[test]
    fn a_seed_is_held_to_the_live_paths_bounds() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        let e = |id: u64, role: ChatRole, kind: ChatKind, text: String| ChatEntry {
            entry_id: id,
            role: role as i32,
            kind: kind as i32,
            text,
            ..Default::default()
        };
        let mut bad_role = e(1, ChatRole::Agent, ChatKind::Text, "x".into());
        bad_role.role = 99;
        let mut bad_code = e(4, ChatRole::Agent, ChatKind::Notice, String::new());
        bad_code.code = "Not A Code".into();
        let mut good_code = e(5, ChatRole::Agent, ChatKind::Notice, String::new());
        good_code.code = crate::transcript::NOT_SAVED.into();
        let mut thought = e(6, ChatRole::Agent, ChatKind::Thought, "t\u{1b}[31mx".into());
        thought.output = "o".repeat(100_000);
        let seed = Seed {
            removed: Default::default(),
            conversation: None,
            entries: vec![
                (bad_role, Side::default()),
                (
                    e(2, ChatRole::User, ChatKind::ToolCall, "{}".into()),
                    Side::default(),
                ),
                (
                    e(3, ChatRole::Agent, ChatKind::Text, "y".repeat(100_000)),
                    Side::default(),
                ),
                (bad_code, Side::default()),
                (good_code, Side::default()),
                (
                    thought,
                    Side {
                        tool: Some(("t".into(), "a".into())),
                        plan: true,
                        ..Side::default()
                    },
                ),
            ],
            high: u64::MAX,
        };
        assert!(b.seed(&a, seed, 1));
        let got = b.snapshot(&a);
        assert_eq!(
            got.iter().map(|e| e.entry_id).collect::<Vec<_>>(),
            [3, 5, 6]
        );
        assert_eq!(got[0].text.len(), MAX_ENTRY_BYTES);
        assert_eq!(got[2].text, "tx");
        assert!(got[2].output.len() <= MAX_OUTPUT_BYTES && got[2].output_truncated);
        {
            let g = b.lock();
            let t = g.get(&a).unwrap();
            assert!(
                t.calls.is_empty() && t.plan.is_none(),
                "side state only where it belongs"
            );
        }
        b.push_item(&a, &ChatItem::Text("next".into()), 2);
        assert_eq!(b.snapshot(&a).last().unwrap().entry_id, MAX_SEEDED_ID + 1);
    }

    fn image(first: u8, mime: &str) -> ChatAttachment {
        ChatAttachment {
            attachment_id: (first..first + 16).collect(),
            mime: mime.into(),
            size: 1000 + u64::from(first),
        }
    }

    /// ADR-0199 Amendment A: a given prompt's images are set on its entry in place (same id, the text untouched), a queued prompt's from
    /// the start, and nothing is set on an entry taken back or with no images.
    #[test]
    fn a_given_prompts_images_are_set_on_its_entry_in_place() {
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        let sent = b.push_user(&a, "look".into(), 1);
        assert!(
            b.snapshot(&a)[0].attachments.is_empty(),
            "none before the call"
        );
        b.attach(
            &a,
            sent,
            vec![image(0, "image/png"), image(16, "image/gif")],
            2,
        );
        let got = b.snapshot(&a);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].entry_id, got[0].text.as_str()), (sent, "look"));
        assert_eq!(
            got[0].attachments,
            vec![image(0, "image/png"), image(16, "image/gif")]
        );
        accounted(&b, &a);
        // Taken back (a prompt that did not go out): there is nothing to set it on.
        let failed = b.push_user(&a, "again".into(), 3);
        b.retract(&a, failed);
        b.attach(&a, failed, vec![image(32, "image/png")], 4);
        assert_eq!(b.snapshot(&a).len(), 1);
        // No images: the entry is left as it is.
        let plain = b.push_user(&a, "plain".into(), 5);
        b.attach(&a, plain, Vec::new(), 6);
        assert!(b.snapshot(&a)[1].attachments.is_empty());
        let queued = b.push_queued_with(&a, "later".into(), vec![image(48, "image/webp")], 7);
        let q = b
            .snapshot(&a)
            .into_iter()
            .find(|e| e.entry_id == queued)
            .unwrap();
        assert!(q.queued);
        assert_eq!(q.attachments, vec![image(48, "image/webp")]);
    }

    /// ADR-0199 Amendment A: what the file says goes back as it was written (a restart and a later subscriber see the same images), and
    /// a seeded entry keeps at most 6 images, each with a 16-byte id and one of the four types, and only on words or an agent's tool call.
    #[test]
    fn a_seed_keeps_at_most_six_well_formed_images_on_a_persons_text_entry() {
        let (_dir, s) = store("images");
        let a = AgentId::new("agent-4");
        let old = ChatBoard::saving(Arc::clone(&s));
        let sent = old.push_user(&a, "look".into(), 1);
        old.attach(
            &a,
            sent,
            vec![image(0, "image/png"), image(16, "image/jpeg")],
            2,
        );
        save(&old);
        let new = ChatBoard::saving(Arc::clone(&s));
        assert!(new.seed_from_disk(&a, 10));
        assert_eq!(new.snapshot(&a), old.snapshot(&a));

        let b = ChatBoard::new();
        let e =
            |id: u64, role: ChatRole, kind: ChatKind, attachments: Vec<ChatAttachment>| ChatEntry {
                entry_id: id,
                role: role as i32,
                kind: kind as i32,
                text: "x".into(),
                attachments,
                ..Default::default()
            };
        let mut short = image(100, "image/png");
        short.attachment_id.pop();
        let mut many = vec![short, image(120, "image/svg+xml")];
        many.extend((0..7).map(|n| image(n * 16, "image/gif")));
        let seed = Seed {
            removed: Default::default(),
            conversation: None,
            entries: vec![
                (e(1, ChatRole::User, ChatKind::Text, many), Side::default()),
                (
                    e(
                        2,
                        ChatRole::Agent,
                        ChatKind::Text,
                        vec![image(0, "image/png")],
                    ),
                    Side::default(),
                ),
                (
                    e(
                        3,
                        ChatRole::Agent,
                        ChatKind::ToolCall,
                        vec![image(0, "image/png")],
                    ),
                    Side::default(),
                ),
                (
                    e(
                        4,
                        ChatRole::Agent,
                        ChatKind::Thought,
                        vec![image(0, "image/png")],
                    ),
                    Side::default(),
                ),
            ],
            high: 4,
        };
        assert!(b.seed(&a, seed, 1));
        let got = b.snapshot(&a);
        assert_eq!(
            got[0].attachments,
            (0..6)
                .map(|n| image(n * 16, "image/gif"))
                .collect::<Vec<_>>(),
            "the short id and the unknown type go, then the first six"
        );
        // ADR-0199 Amendment C: an agent's words and its tool calls may name images too, nothing else.
        assert_eq!(got[1].attachments, vec![image(0, "image/png")]);
        assert_eq!(got[2].attachments, vec![image(0, "image/png")]);
        assert!(got[3].attachments.is_empty(), "a thought names no image");
    }

    /// Review of #1103 (B1): a resumed session's replay is shown only to an agent whose transcript holds nothing.
    #[test]
    fn a_replay_is_shown_only_when_the_transcript_is_empty() {
        let b = ChatBoard::new();
        let (fresh, kept) = (AgentId::new("fresh"), AgentId::new("kept"));
        let replay = [
            (ChatItem::Text("one".into()), Vec::new()),
            (ChatItem::Text("two".into()), Vec::new()),
        ];
        assert!(b.replayed(&fresh, &replay, 1));
        assert_eq!(b.snapshot(&fresh).len(), 2);
        b.push_item(&kept, &ChatItem::Text("one".into()), 1);
        assert!(!b.replayed(&kept, &replay, 2));
        assert_eq!(b.snapshot(&kept).len(), 1);
    }

    #[test]
    fn a_window_that_already_follows_a_resumed_agent_gets_the_earlier_entries() {
        let (_dir, s) = store("follow");
        let a = AgentId::new("a");
        let old = ChatBoard::saving(Arc::clone(&s));
        old.push_item(&a, &ChatItem::Text("x".into()), 1);
        save(&old);
        let new = ChatBoard::saving(Arc::clone(&s));
        let (so_far, rx) = new.follow(&a);
        assert!(so_far.is_empty());
        assert!(new.seed_from_disk(&a, 2));
        assert_eq!(rx.try_recv().unwrap().text, "x");
    }

    /// ADR-0089 decision 5 (M3.3): a resume and a fresh start each leave a marker in the conversation, after what was seeded and before
    /// the new session's first words.
    #[test]
    fn a_resume_and_a_fresh_start_mark_where_the_conversation_goes_on() {
        let (_dir, s) = store("marker");
        let a = AgentId::new("a");
        let old = ChatBoard::saving(Arc::clone(&s));
        old.push_item(&a, &ChatItem::Text("before".into()), 1);
        save(&old);
        let resumed = ChatBoard::saving(Arc::clone(&s));
        let seed = resumed.read_seed(&a, false);
        resumed.resumed(&a, seed, false, 2);
        resumed.resume_marker(&a, false, 2);
        resumed.push_item(&a, &ChatItem::Text("after".into()), 3);
        let shown = resumed.snapshot(&a);
        let codes: Vec<(&str, &str)> = shown
            .iter()
            .map(|e| (e.text.as_str(), e.code.as_str()))
            .collect();
        assert_eq!(
            codes,
            [("before", ""), ("", "agent.resumed"), ("after", "")]
        );
        let fresh = ChatBoard::default();
        fresh.resume_marker(&a, true, 4);
        assert_eq!(fresh.snapshot(&a)[0].code, "agent.started_again");
        assert_eq!(fresh.snapshot(&a)[0].kind, ChatKind::Notice as i32);
    }

    #[test]
    fn a_fresh_start_begins_a_new_file_and_numbers_after_the_earlier_session() {
        let (_dir, s) = store("fresh");
        let a = AgentId::new("a");
        let old = ChatBoard::saving(Arc::clone(&s));
        old.push_item(&a, &ChatItem::Text("x".into()), 1);
        old.push_item(&a, &ChatItem::Text("y".into()), 1);
        save(&old);
        let new = ChatBoard::saving(Arc::clone(&s));
        let seed = new.read_seed(&a, true);
        // A refused fresh start changes nothing: a later Resume still finds the conversation.
        assert_eq!(new.read_seed(&a, false).unwrap().entries.len(), 2);
        new.resumed(&a, seed, true, 2);
        assert!(new.snapshot(&a).is_empty());
        // Review of #1103 (N5, N8): no file is touched there (that runs under the supervisor's lock); the writer moves it, before
        // anything of the new session, even when nothing new was said yet.
        assert_eq!(s.read("a").entries.len(), 2);
        let batches = new.take_unsaved();
        assert_eq!(
            (batches.len(), batches[0].fresh, batches[0].lines.len()),
            (1, Some(2), 0)
        );
        s.write(&batches[0]).unwrap();
        assert!(s.read("a").entries.is_empty());
        assert_eq!(s.read("a").high, 2);
        new.push_item(&a, &ChatItem::Text("z".into()), 3);
        assert_eq!(new.snapshot(&a)[0].entry_id, 3);
        save(&new);
        let seed = s.read("a");
        assert_eq!(seed.entries.len(), 1);
        assert_eq!(seed.entries[0].0.text, "z");
    }

    /// ADR-0089 decision 1: a history that cannot be written (here a folder where the file would be, as a full disk would refuse it)
    /// never touches the agent: its entries stay in the ring, and its conversation says so once, however many batches fail.
    #[test]
    fn a_write_that_fails_says_so_once_and_keeps_the_ring() {
        let (dir, s) = store("fail");
        let a = AgentId::new("a");
        std::fs::create_dir_all(s.path("a").unwrap()).unwrap();
        let b = Arc::new(ChatBoard::saving(Arc::clone(&s)));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let writer = crate::transcript::spawn_writer(
            Arc::clone(&b),
            Box::new(|_: &[String]| HashMap::new()),
            Arc::clone(&stop),
        )
        .unwrap()
        .unwrap();
        let notices = || {
            b.snapshot(&a)
                .iter()
                .filter(|e| e.code == crate::transcript::NOT_SAVED)
                .count()
        };
        for i in 0..3 {
            b.push_item(&a, &ChatItem::Text(format!("m{i}")), i);
            let end = std::time::Instant::now() + Duration::from_secs(10);
            while b
                .lock()
                .get(&a)
                .is_some_and(|t| t.save.as_ref().is_some_and(|s| !s.dirty.is_empty()))
            {
                assert!(
                    std::time::Instant::now() < end,
                    "the writer never took the batch"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        // Give the writer one more round with the notice itself to write.
        std::thread::sleep(crate::transcript::BATCH_INTERVAL + Duration::from_millis(300));
        assert_eq!(notices(), 1);
        let texts: Vec<String> = b
            .snapshot(&a)
            .iter()
            .filter(|e| e.kind == ChatKind::Text as i32)
            .map(|e| e.text.clone())
            .collect();
        assert_eq!(texts, ["m0", "m1", "m2"]);
        stop.store(true, Ordering::Release);
        b.wake().unwrap().notify();
        writer.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Review of #1103, round 2: the reviewer's probes (secrets reaching the transcript file), as regression tests.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod review2 {
    use super::*;
    use crate::credentials::{Secret, SecretStore};
    use crate::transcript::{Limits, Store, REDACTED};

    const SECRET: &str = "sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";

    fn board(tag: &str, secret: &str) -> (Scratch, Arc<Store>, ChatBoard) {
        let dir = Scratch::new(format!("agora-review2-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        SecretStore::in_data(&dir)
            .set("TOKEN", &Secret::new(secret).unwrap())
            .unwrap();
        let s = Arc::new(Store::new(
            &dir,
            Limits::default(),
            Some(SecretStore::in_data(&dir)),
        ));
        (dir, Arc::clone(&s), ChatBoard::saving(s))
    }

    fn save(b: &ChatBoard) {
        let store = b.store().unwrap();
        for batch in b.take_unsaved() {
            store.write(&batch).unwrap();
        }
    }

    fn save_due(b: &ChatBoard, now: u64) {
        let store = b.store().unwrap();
        for batch in b.take_due(now) {
            store.write(&batch).unwrap();
        }
    }

    fn body(s: &Store, a: &str) -> String {
        std::fs::read_to_string(s.path(a).unwrap()).unwrap_or_default()
    }

    fn text(t: &str) -> ChatItem {
        ChatItem::Text(t.into())
    }

    /// F519067: a queued prompt the node drops keeps its words in its notice; a secret in them is kept out of the file and away from
    /// every follower, as in any entry: the notice carries the mark in its place.
    #[test]
    fn a_dropped_prompts_words_keep_a_secret_out_of_the_file_and_the_followers() {
        let (_d, s, b) = board("dropped-secret", SECRET);
        let a = AgentId::new("a");
        b.push_user(&a, "hello".into(), 1);
        let queued = b.push_queued(&a, format!("use {SECRET} for it"), 2);
        let (_, rx) = b.follow(&a);
        b.drop_queued(&a, &[queued], 3);
        let sent: Vec<ChatEntry> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        let notice = sent
            .iter()
            .find(|e| e.code == "adapter.queue_dropped")
            .expect("the notice reaches the follower");
        assert!(!notice.text.contains(SECRET), "{notice:?}");
        assert!(notice.text.contains(REDACTED), "{notice:?}");
        save(&b);
        let f = body(&s, "a");
        assert!(!f.contains(SECRET), "the secret on disk: {f}");
        let kept = s
            .read("a")
            .entries
            .into_iter()
            .map(|(e, _)| e)
            .find(|e| e.code == "adapter.queue_dropped")
            .expect("the notice in the file");
        assert!(
            kept.text.contains(REDACTED) && !kept.text.contains(SECRET),
            "{kept:?}"
        );
    }

    /// Probe 1: a value streamed in three pieces; the middle one is neither the value's start nor its end.
    #[test]
    fn a_value_split_in_three_pieces_never_reaches_the_file() {
        let (_d, s, b) = board("p1", SECRET);
        let a = AgentId::new("a");
        b.push_item(&a, &text("my key is sk-ant-api03-AbCd"), 1);
        b.push_item(&a, &text("EfGhIjKlMnOpQrSt"), 2);
        b.push_item(&a, &text("UvWxYz0123456789 ok"), 3);
        save(&b);
        let f = body(&s, "a");
        for piece in ["sk-ant-api03-AbCd", "EfGhIjKlMnOpQrSt", "UvWxYz0123456789"] {
            assert!(!f.contains(piece), "{piece} on disk: {f}");
        }
        let texts: Vec<String> = s
            .read("a")
            .entries
            .into_iter()
            .map(|(e, _)| e.text)
            .collect();
        assert_eq!(
            texts,
            [
                format!("my key is {REDACTED}"),
                REDACTED.to_string(),
                format!("{REDACTED} ok")
            ]
        );
    }

    /// Probe 1b: edge pieces shorter than 4 bytes: every byte of the value is still kept off the disk.
    #[test]
    fn a_value_split_with_tiny_edge_pieces_never_reaches_the_file() {
        let (_d, s, b) = board("p1b", SECRET);
        let a = AgentId::new("a");
        b.push_item(&a, &text("my key is sk-"), 1);
        b.push_item(&a, &text(&SECRET[3..SECRET.len() - 1]), 2);
        b.push_item(&a, &text(&format!("{} ok", &SECRET[SECRET.len() - 1..])), 3);
        save(&b);
        let texts: Vec<String> = s
            .read("a")
            .entries
            .into_iter()
            .map(|(e, _)| e.text)
            .collect();
        assert_eq!(
            texts,
            [
                format!("my key is {REDACTED}"),
                REDACTED.to_string(),
                format!("{REDACTED} ok")
            ]
        );
    }

    /// The writer drains while the pieces still come (a slow model): the newest pieces are held back until the value is whole, so no
    /// piece of it is written early; once the turn ends the last one goes too.
    #[test]
    fn pieces_written_while_a_value_still_streams_are_held_until_it_is_whole() {
        let (_d, s, b) = board("hold", SECRET);
        let a = AgentId::new("a");
        let (p1, p2, p3) = (&SECRET[..20], &SECRET[20..40], &SECRET[40..]);
        b.set_working(&a, true);
        b.push_item(&a, &text(&format!("key: {p1}")), 1_000);
        save_due(&b, 1_100);
        b.push_item(&a, &text(p2), 1_200);
        save_due(&b, 1_300);
        assert!(
            !body(&s, "a").contains(p1),
            "the first piece was written before the value was whole"
        );
        b.push_item(&a, &text(&format!("{p3} and more words after it")), 1_400);
        save_due(&b, 1_500);
        // Still in the turn: the pieces within a value's length of the stream's end wait (the last two); the first went, redacted.
        let f = body(&s, "a");
        assert!(!f.contains(p1) && !f.contains(p2), "{f}");
        assert_eq!(s.read("a").entries.len(), 1);
        // However long it stays quiet: nothing is released by time.
        save_due(&b, 1_000_000);
        assert_eq!(s.read("a").entries.len(), 1);
        // The turn ends: the rest is written.
        b.set_working(&a, false);
        save_due(&b, 1_000_001);
        let f = body(&s, "a");
        assert!(!f.contains(p3) && !f.contains(p2) && !f.contains(p1), "{f}");
        assert_eq!(s.read("a").entries.len(), 3);
        // A board whose node holds no value holds nothing back.
        let dir = Scratch::new(format!("agora-review2-none-{}", std::process::id()));
        let none = ChatBoard::saving(Arc::new(Store::new(&dir, Limits::default(), None)));
        none.push_item(&a, &text("anything"), 1_000);
        assert_eq!(none.take_due(1_001).len(), 1);
    }

    /// Probe 2 (and 2c, a value the bridge's own shape checks miss): an escape-heavy tool output the bridge cut. The bridge now
    /// removes the escapes before its cut, so the node never keeps the place it joined.
    #[test]
    fn a_value_on_the_bridges_cut_never_reaches_the_file() {
        for (tag, value) in [("p2", SECRET), ("p2c", "Tr0ub4dor&3-horse!battery#staple")] {
            let (_d, s, b) = board(tag, value);
            let a = AgentId::new("a");
            let esc = "\u{1b}[0m";
            // Raw output 6 bytes over the bridge's 64 KiB: a cut of the raw text keeps its first and last 32 KiB and drops 6 bytes
            // from inside the value, so the head ends with the value's first 12 bytes and the tail starts with its rest.
            let (n, d) = (12, 6);
            let half = 32 * 1024;
            // Spaces, not letters: the bridge replaces long runs of token characters by itself.
            let head = format!(
                "{}{}{}",
                esc.repeat(8000),
                " ".repeat(half - 32_000 - n),
                &value[..n]
            );
            let rest = format!("{} ZZZZ", &value[n + d..]);
            let tail = format!(
                "{rest}{}{}",
                " ".repeat(half - rest.len() - 32_000),
                esc.repeat(8000)
            );
            let raw = format!("{head}{}{tail}", &value[n..n + d]);
            assert_eq!((head.len(), tail.len()), (half, half));
            let mut t = ToolItem {
                call_id: "c1".into(),
                ..ToolItem::default()
            };
            t.tool = Some("sh".into());
            t.status = "completed".into();
            t.output = Some(agora_adapters::acp::bounded_output(&raw));
            b.push_item(&a, &ChatItem::Tool(t), 1);
            save(&b);
            let f = body(&s, "a");
            assert!(
                !f.contains(&value[..n]) && !f.contains(&value[n + d..]),
                "{tag}: a piece of the value on disk"
            );
        }
    }

    /// Probe 2b: an output over 64 KiB reaching the node (an adapter that does not cut it), its escapes taken out after the node's
    /// first cut: the place that cut joined is found.
    #[test]
    fn a_value_on_the_nodes_first_cut_never_reaches_the_file() {
        let (_d, s, b) = board("p2b", SECRET);
        let a = AgentId::new("a");
        let esc = "\u{1b}[0m";
        let head = format!("{}xx{}", esc.repeat(8184), &SECRET[..30]);
        let tail = format!("ZZZZ{}", esc.repeat(8191));
        let mut t = ToolItem {
            call_id: "c1".into(),
            ..ToolItem::default()
        };
        t.tool = Some("sh".into());
        t.output = Some(format!("{head}{}{tail}", "M".repeat(1000)));
        b.push_item(&a, &ChatItem::Tool(t), 1);
        save(&b);
        assert!(!body(&s, "a").contains(&SECRET[..30]));
    }

    /// Probe 3: arguments over 16 KiB are cut in their middle, and the call's text holds them too.
    #[test]
    fn a_value_on_the_cut_of_a_calls_arguments_is_out_of_its_text_too() {
        let (_d, s, b) = board("p3", SECRET);
        let a = AgentId::new("a");
        let half = MAX_ENTRY_BYTES / 2;
        let args = format!(
            "{{\"content\":\"{}{}{}{}\"}}",
            "a".repeat(half - 12 - 30),
            &SECRET[..30],
            "m".repeat(5000),
            "b".repeat(half)
        );
        let mut t = ToolItem {
            call_id: "c1".into(),
            ..ToolItem::default()
        };
        t.tool = Some("write".into());
        t.arguments_json = Some(args);
        b.push_item(&a, &ChatItem::Tool(t), 1);
        // #1147: what a follower is shown is redacted as the file is.
        assert!(!b.snapshot(&a)[0].text.contains(&SECRET[..30]));
        save(&b);
        assert_eq!(body(&s, "a").matches(&SECRET[..30]).count(), 0);
    }

    /// Probe 4: a word that only begins like a value is left (a value counts only whole, or as a piece at a place the node cut).
    #[test]
    fn a_word_that_begins_like_a_value_is_left() {
        let (_d, s, b) = board("p4", "postgres");
        let a = AgentId::new("a");
        b.push_item(&a, &text("I will write the blog post"), 1);
        b.push_item(&a, &text("ress the button"), 2);
        save(&b);
        let texts: Vec<String> = s
            .read("a")
            .entries
            .into_iter()
            .map(|(e, _)| e.text)
            .collect();
        assert_eq!(texts, ["I will write the blog post", "ress the button"]);
    }

    /// Probe 5: Start again while the earlier session's last words are not written yet: they go to that session's file; and a Start
    /// again before any file exists still begins a new one.
    #[test]
    fn a_fresh_start_writes_the_earlier_sessions_last_words_to_its_own_file() {
        let (_d, s, b) = board("p5", "unused-secret-value");
        let a = AgentId::new("a");
        b.push_item(&a, &text("old one"), 1);
        save(&b);
        b.push_item(&a, &text("old two, not yet written"), 2);
        let seed = b.read_seed(&a, true);
        b.resumed(&a, seed, true, 3);
        b.push_item(&a, &text("new one"), 4);
        save(&b);
        let new: Vec<String> = s
            .read("a")
            .entries
            .into_iter()
            .map(|(e, _)| e.text)
            .collect();
        assert_eq!(new, ["new one"]);
        let earlier = std::fs::read_to_string(s.dir().join("a.earlier.jsonl")).unwrap();
        assert!(earlier.contains("old one") && earlier.contains("old two, not yet written"));
        // No file yet: the earlier session's words still go to their own file.
        let c = AgentId::new("c");
        b.push_item(&c, &text("first session"), 1);
        assert!(b.read_seed(&c, true).is_none());
        b.resumed(&c, None, true, 2);
        b.push_item(&c, &text("second session"), 3);
        save(&b);
        let new: Vec<String> = s
            .read("c")
            .entries
            .into_iter()
            .map(|(e, _)| e.text)
            .collect();
        assert_eq!(new, ["second session"]);
        assert!(std::fs::read_to_string(s.dir().join("c.earlier.jsonl"))
            .unwrap()
            .contains("first session"));
    }

    /// Probe 6: a value split between text and thinking, and a multibyte value split on a character boundary.
    #[test]
    fn a_value_split_between_text_and_thinking_or_in_multibyte_text_never_reaches_the_file() {
        let (_d, s, b) = board("p6", SECRET);
        let a = AgentId::new("a");
        b.push_item(&a, &text(&format!("key {}", &SECRET[..20])), 1);
        b.push_item(&a, &ChatItem::Thought(format!("{} hmm", &SECRET[20..])), 2);
        save(&b);
        let f = body(&s, "a");
        assert!(
            !f.contains(&SECRET[..20]) && !f.contains(&SECRET[20..]),
            "{f}"
        );
        let mb = "çok-gizli-anahtar-ğüşİö";
        let (_d2, s2, b2) = board("p6b", mb);
        let cut = mb.char_indices().nth(10).unwrap().0;
        b2.push_item(&a, &text(&format!("x {}", &mb[..cut])), 1);
        b2.push_item(&a, &text(&format!("{} y", &mb[cut..])), 2);
        save(&b2);
        let f2 = body(&s2, "a");
        assert!(!f2.contains(&mb[..cut]) && !f2.contains(&mb[cut..]), "{f2}");
    }
}

/// Review of #1103, round 3 (advisor): after a take-up, the start of the next words stays an edge while the carry reaches back to it,
/// not only for the first batch.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod take_up_edge {
    use super::*;
    use crate::credentials::{Secret, SecretStore};
    use crate::transcript::{Limits, Store};

    #[test]
    fn a_value_cut_by_a_stop_and_finished_over_two_batches_after_the_take_up_stays_off_the_disk() {
        let v = "SK-ANT-API-ABCDEFGHIJKLMNOPQRSTUVWXYZ-QWERTY";
        let dir = std::env::temp_dir().join(format!("agora-take-up-edge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        SecretStore::in_data(&dir)
            .set("T", &Secret::new(v).unwrap())
            .unwrap();
        let open = || {
            let s = Arc::new(Store::new(
                &dir,
                Limits::default(),
                Some(SecretStore::in_data(&dir)),
            ));
            (Arc::clone(&s), ChatBoard::saving(s))
        };
        let write = |s: &Store, b: &ChatBoard, full: bool| {
            let batches = if full {
                b.take_unsaved()
            } else {
                b.take_due(0)
            };
            for x in batches {
                s.write(&x).unwrap();
            }
        };
        let a = AgentId::new("a");
        let (s, b) = open();
        b.push_item(&a, &ChatItem::Text(format!("key {}", &v[..25])), 1);
        write(&s, &b, true);
        let (s, b) = open();
        assert!(b.seed_from_disk(&a, 2));
        b.push_item(&a, &ChatItem::Text(v[25..35].to_string()), 3);
        write(&s, &b, false);
        b.push_item(&a, &ChatItem::Text(format!("{} done", &v[35..])), 4);
        write(&s, &b, false);
        let f = std::fs::read_to_string(s.path("a").unwrap()).unwrap();
        for piece in [&v[..25], &v[25..35], &v[35..]] {
            assert!(!f.contains(piece), "{piece} on disk: {f}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Review of #1103, round 3: the reviewer's probes, as regression tests (adapted: no quiet timer any more, so its `HOLD_MS` is a
/// plain 5 s; the bridge and pre-bound cases assert instead of printing; the measurements are ignored by default).
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod review3 {
    use super::*;
    use crate::credentials::{Secret, SecretStore};
    use crate::transcript::{Limits, Store};

    const SECRET: &str = "sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";

    fn board(tag: &str, secrets: &[&str]) -> (Scratch, Arc<Store>, ChatBoard) {
        let dir = Scratch::new(format!("agora-review3-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (i, v) in secrets.iter().enumerate() {
            SecretStore::in_data(&dir)
                .set(&format!("T{i}"), &Secret::new(v).unwrap())
                .unwrap();
        }
        let s = Arc::new(Store::new(
            &dir,
            Limits::default(),
            Some(SecretStore::in_data(&dir)),
        ));
        (dir, Arc::clone(&s), ChatBoard::saving(s))
    }
    fn save(b: &ChatBoard) {
        let store = b.store().unwrap();
        for batch in b.take_unsaved() {
            store.write(&batch).unwrap();
        }
    }
    fn save_due(b: &ChatBoard, now: u64) {
        let store = b.store().unwrap();
        for batch in b.take_due(now) {
            store.write(&batch).unwrap();
        }
    }
    fn body(s: &Store, a: &str) -> String {
        std::fs::read_to_string(s.path(a).unwrap()).unwrap_or_default()
    }
    fn text(t: &str) -> ChatItem {
        ChatItem::Text(t.into())
    }
    /// The longest piece (>= 6 bytes) of `v` that appears in `f`.
    fn leaked(f: &str, v: &str) -> Option<String> {
        let b = v.as_bytes();
        for n in (6..=b.len()).rev() {
            for i in 0..=b.len() - n {
                if let Ok(p) = std::str::from_utf8(&b[i..i + n]) {
                    if f.contains(p) {
                        return Some(p.to_string());
                    }
                }
            }
        }
        None
    }

    #[test]
    fn r3_queued_prompt_mid_value() {
        let (_d, s, b) = board("queued", &[SECRET]);
        let a = AgentId::new("a");
        b.push_item(&a, &text(&format!("the key is {}", &SECRET[..25])), 1_000);
        save_due(&b, 1_100);
        b.push_queued(&a, "and then run the tests".into(), 1_150);
        b.push_item(&a, &text(&format!("{} done", &SECRET[25..])), 1_200);
        save_due(&b, 1_300);
        save_due(&b, 9_000);
        let f = body(&s, "a");
        assert_eq!(leaked(&f, SECRET), None, "{f}");
    }

    #[test]
    fn r3_quiet_release_mid_value() {
        let (_d, s, b) = board("quiet", &[SECRET]);
        let a = AgentId::new("a");
        b.push_item(&a, &text(&format!("the key is {}", &SECRET[..25])), 1_000);
        save_due(&b, 1_000 + 5_000);
        b.push_item(&a, &text(&format!("{} done", &SECRET[25..])), 7_000);
        save_due(&b, 13_000);
        let f = body(&s, "a");
        assert_eq!(leaked(&f, SECRET), None, "{f}");
    }

    #[test]
    fn r3_stop_flush_mid_value_then_continue() {
        let (dir, s, b) = board("stop", &[SECRET]);
        let a = AgentId::new("a");
        b.push_item(&a, &text(&format!("the key is {}", &SECRET[..25])), 1_000);
        save(&b); // the stop's flush: take_unsaved
                  // a new node takes the agent up and the rest arrives
        let s2 = Arc::new(Store::new(
            &dir,
            Limits::default(),
            Some(SecretStore::in_data(&dir)),
        ));
        let b2 = ChatBoard::saving(Arc::clone(&s2));
        assert!(b2.seed_from_disk(&a, 2_000));
        b2.push_item(&a, &text(&format!("{} done", &SECRET[25..])), 2_100);
        save(&b2);
        let f = body(&s, "a");
        assert_eq!(leaked(&f, SECRET), None, "{f}");
    }

    #[test]
    fn r3_many_way_split_with_writer_ticks() {
        for step in [1usize, 2, 3, 7] {
            let (_d, s, b) = board(&format!("many{step}"), &[SECRET]);
            let a = AgentId::new("a");
            let mut t = 1_000;
            b.push_item(&a, &text("pre "), t);
            let mut i = 0;
            while i < SECRET.len() {
                let j = (i + step).min(SECRET.len());
                t += 200;
                b.push_item(&a, &text(&SECRET[i..j]), t);
                save_due(&b, t + 100);
                i = j;
            }
            t += 200;
            b.push_item(&a, &text(" post"), t);
            save_due(&b, t + 100);
            save_due(&b, t + 5_000 + 1);
            let f = body(&s, "a");
            // pieces < 6 bytes are allowed by the checker; ensure no 6+ byte piece
            assert_eq!(leaked(&f, SECRET), None, "step {step}: {f}");
            assert_eq!(s.read("a").entries.len(), SECRET.len().div_ceil(step) + 2);
        }
    }

    #[test]
    fn r3_substring_secret_and_overlaps() {
        let short = &SECRET[13..35];
        let (_d, s, b) = board("sub", &[SECRET, short]);
        let a = AgentId::new("a");
        b.push_item(&a, &text(&format!("x {}", &SECRET[..20])), 1_000);
        b.push_item(
            &a,
            &ChatItem::Thought(format!("{} y {}", &SECRET[20..], &short[..10])),
            1_100,
        );
        b.push_item(&a, &text(&format!("{} z", &short[10..])), 1_200);
        save_due(&b, 1_300);
        save_due(&b, 1_200 + 5_000);
        let f = body(&s, "a");
        assert_eq!(leaked(&f, SECRET), None, "{f}");
        assert_eq!(leaked(&f, short), None, "{f}");
        // periodic secret, overlapping occurrences
        let per = "abcabcabcabc";
        let (_d, s, b) = board("per", &[per]);
        b.push_item(&a, &text("abcabcab"), 1_000);
        b.push_item(&a, &text("cabcabcab"), 1_100);
        save(&b);
        let f = body(&s, "a");
        // Overlapping occurrences: every one is found, so no piece of the value is left beside a replaced one.
        assert_eq!(leaked(&f, per), None, "{f}");
    }

    #[test]
    fn r3_multibyte_many_way() {
        let mb = "çok-gizli-anahtar-ğüşİö-ışık";
        let (_d, s, b) = board("mb", &[mb]);
        let a = AgentId::new("a");
        let mut t = 1_000;
        for (k, c) in mb.chars().enumerate() {
            t += 100;
            b.push_item(&a, &text(&c.to_string()), t);
            if k % 3 == 0 {
                save_due(&b, t);
            }
        }
        b.push_item(&a, &text(" end"), t + 100);
        save_due(&b, t + 100 + 5_000);
        let f = body(&s, "a");
        assert_eq!(leaked(&f, mb), None, "{f}");
    }

    #[test]
    fn r3_json_escaped_on_args_cut() {
        let v = "pa\"ss\\word-abcdefghij-0123456789";
        let (_d, s, b) = board("esc", &[v]);
        let a = AgentId::new("a");
        let esc = serde_json::to_string(v).unwrap();
        let esc = &esc[1..esc.len() - 1];
        let half = MAX_ENTRY_BYTES / 2;
        let pre = "a".repeat(half - 12 - 15);
        let args = format!(
            "{{\"content\":\"{pre}{esc}{}\"}}",
            "b".repeat(MAX_ENTRY_BYTES)
        );
        let mut t = ToolItem {
            call_id: "c1".into(),
            ..ToolItem::default()
        };
        t.tool = Some("write".into());
        t.arguments_json = Some(args);
        b.push_item(&a, &ChatItem::Tool(t), 1);
        save(&b);
        let f = body(&s, "a");
        assert_eq!(leaked(&f, esc), None, "{}", &f[..200.min(f.len())]);
    }

    #[test]
    fn r3_permission_label_cut() {
        let (_d, s, b) = board("perm", &[SECRET]);
        let a = AgentId::new("a");
        let half = MAX_PERMISSION_BYTES / 2;
        let action = format!("curl -H 'Authorization: Bearer {}' {}", "", "");
        let _ = action;
        let pre = format!("curl {} -H 'Authorization: Bearer ", "-s ".repeat(100));
        let pre = &pre[pre.len() - (half - 20)..];
        let action = format!("{pre}{SECRET}' {}", "https://example.com/x ".repeat(30));
        b.push_permission(&a, "ap1", &action, 1);
        save(&b);
        let f = body(&s, "a");
        assert_eq!(leaked(&f, SECRET), None, "{f}");
    }

    #[test]
    fn r3_intermediate_tool_output_version() {
        let (_d, s, b) = board("outv", &[SECRET]);
        let a = AgentId::new("a");
        let mut t = ToolItem {
            call_id: "c1".into(),
            ..ToolItem::default()
        };
        t.tool = Some("sh".into());
        t.status = "in_progress".into();
        t.output = Some(format!("TOKEN={}", &SECRET[..30]));
        b.push_item(&a, &ChatItem::Tool(t.clone()), 1_000);
        save_due(&b, 1_100);
        t.status = "completed".into();
        t.output = Some(format!("TOKEN={}\n", SECRET));
        b.push_item(&a, &ChatItem::Tool(t), 2_000);
        save_due(&b, 2_100);
        let f = body(&s, "a");
        assert_eq!(leaked(&f, SECRET), None, "{f}");
    }

    #[test]
    fn r3_bridge_seam_with_unclosed_isolates() {
        let value = "Tr0ub4dor&3-horse!battery#staple";
        for (tag, filler) in [("ctl-space", " "), ("iso", "\u{2066}")] {
            let (_d, s, b) = board(&format!("iso-{tag}"), &[value]);
            let a = AgentId::new("a");
            let half = 32 * 1024;
            let (n, d) = (12, 6);
            let count = (half - n) / filler.len();
            let head = format!(
                "{}{}{}",
                filler.repeat(count),
                " ".repeat(half - n - count * filler.len()),
                &value[..n]
            );
            let rest = format!("{} ZZZZ", &value[n + d..]);
            let tail = format!("{rest}{}", " ".repeat(half - rest.len()));
            let raw = format!("{head}{}{tail}", &value[n..n + d]);
            let mut t = ToolItem {
                call_id: "c1".into(),
                ..ToolItem::default()
            };
            t.tool = Some("sh".into());
            t.status = "completed".into();
            t.output = Some(agora_adapters::acp::bounded_output(&raw));
            b.push_item(&a, &ChatItem::Tool(t), 1);
            save(&b);
            let f = body(&s, "a");
            assert_eq!(leaked(&f, value), None, "bridge {tag}");
        }
    }

    #[test]
    fn r3_prebound_seam_moved_by_isolates() {
        for lris in [0usize, 1, 2, 20] {
            let (_d, s, b) = board(&format!("pbiso{lris}"), &[SECRET]);
            let a = AgentId::new("a");
            let esc = "\u{1b}[0m";
            // p2b exactly, with `lris` unclosed isolates in place of escapes' bytes before the value
            let n_esc = (32 * 1024 - 2 - 30 - lris * 3) / 4;
            let pad = 32 * 1024 - 2 - 30 - lris * 3 - n_esc * 4;
            let head = format!(
                "{}{}{}xx{}",
                esc.repeat(n_esc),
                " ".repeat(pad),
                "\u{2066}".repeat(lris),
                &SECRET[..30]
            );
            assert_eq!(head.len(), 32 * 1024);
            let tail = format!("ZZZZ{}", esc.repeat(8191));
            let mut t = ToolItem {
                call_id: "c1".into(),
                ..ToolItem::default()
            };
            t.tool = Some("sh".into());
            t.output = Some(format!("{head}{}{tail}", "M".repeat(1000)));
            b.push_item(&a, &ChatItem::Tool(t), 1);
            save(&b);
            let f = body(&s, "a");
            assert_eq!(leaked(&f, SECRET), None, "prebound lris={lris}");
        }
    }

    #[test]
    fn r3_intermediate_output_via_bridge_and_growing_args() {
        let value = "Tr0ub4dor&3-horse!battery#staple";
        let (_d, s, b) = board("outv2", &[value]);
        let a = AgentId::new("a");
        let mut t = ToolItem {
            call_id: "c1".into(),
            ..ToolItem::default()
        };
        t.tool = Some("sh".into());
        t.status = "in_progress".into();
        t.output = Some(agora_adapters::acp::bounded_output(&format!(
            "PASSWORD={}",
            &value[..20]
        )));
        t.arguments_json = Some(format!("{{\"command\":\"login --password {}", &value[..18]));
        b.push_item(&a, &ChatItem::Tool(t.clone()), 1_000);
        save_due(&b, 1_100);
        t.status = "completed".into();
        t.output = Some(agora_adapters::acp::bounded_output(&format!(
            "PASSWORD={value}\n"
        )));
        t.arguments_json = Some(format!("{{\"command\":\"login --password {value}\"}}"));
        b.push_item(&a, &ChatItem::Tool(t), 2_000);
        save_due(&b, 2_100);
        let f = body(&s, "a");
        crate::log_line!("outv2 file:\n{f}");
        assert_eq!(leaked(&f, value), None);
    }

    #[test]
    #[ignore = "a measurement (review of #1103, round 3): cargo test -- --ignored r3_perf"]
    fn r3_perf_long_stream() {
        let (_d, s, b) = board("perf", &[SECRET, "another-secret-value-xyz"]);
        let a = AgentId::new("a");
        let start = std::time::Instant::now();
        let mut t = 1_000u64;
        let mut written = 0usize;
        for i in 0..20_000u64 {
            t += 10;
            b.push_item(&a, &text(&format!("word{i} ")), t);
            if i % 100 == 0 {
                save_due(&b, t);
                written += 1;
            }
        }
        save_due(&b, t + 5_000);
        let el = start.elapsed();
        crate::log_line!(
            "perf: 20k pieces, {written} batches: {el:?}, file {} bytes",
            body(&s, "a").len()
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod review3perf {
    use super::*;
    use crate::credentials::{Secret, SecretStore};
    use crate::transcript::{Limits, Store};

    fn run(tag: &str, secrets: Vec<String>, piece: usize, n: u64, every: u64) {
        let dir = std::env::temp_dir().join(format!("agora-review3p-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (i, v) in secrets.iter().enumerate() {
            SecretStore::in_data(&dir)
                .set(&format!("T{i}"), &Secret::new(v).unwrap())
                .unwrap();
        }
        let s = Arc::new(Store::new(
            &dir,
            Limits::default(),
            Some(SecretStore::in_data(&dir)),
        ));
        let b = ChatBoard::saving(Arc::clone(&s));
        let a = AgentId::new("a");
        let chunk = "w".repeat(piece - 1) + " ";
        let mut t = 1_000u64;
        let mut take = std::time::Duration::ZERO;
        let mut write = std::time::Duration::ZERO;
        let start = std::time::Instant::now();
        for i in 0..n {
            t += 10;
            b.push_item(&a, &ChatItem::Text(chunk.clone()), t);
            if i % every == 0 {
                let t0 = std::time::Instant::now();
                let batches = b.take_due(t);
                take += t0.elapsed();
                let t1 = std::time::Instant::now();
                for x in batches {
                    s.write(&x).unwrap();
                }
                write += t1.elapsed();
            }
        }
        crate::log_line!(
            "{tag}: total {:?} take {:?} write {:?}",
            start.elapsed(),
            take,
            write
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "a measurement (review of #1103, round 3): cargo test -- --ignored r3p"]
    fn r3p() {
        run("none", vec![], 40, 20_000, 10);
        run(
            "small",
            vec!["sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789".into()],
            40,
            20_000,
            10,
        );
        run(
            "pem4k",
            vec!["Q".to_string() + &"abcdefghij".repeat(400)],
            40,
            20_000,
            10,
        );
        run(
            "pem8k",
            vec!["Q".to_string() + &"abcdefghij".repeat(800)],
            40,
            20_000,
            10,
        );
        run("aaaa8k", vec!["a".repeat(8_000)], 40, 5_000, 10);
        run(
            "tiny-pieces",
            vec!["sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789".into()],
            2,
            50_000,
            1,
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod review3b {
    use super::*;
    use crate::credentials::{Secret, SecretStore};
    use crate::transcript::{Limits, Store};

    /// Round 3, B2: the bridge's own shape check replaces only part of a value; the node finds the rest beside its mark.
    #[test]
    fn r3_bridge_redact_splits_value() {
        for (v, line) in [
            (
                "Tr0ub4dor&3-horse!battery#staple",
                "PASSWORD=Tr0ub4dor&3-horse!battery#staple\n",
            ),
            (
                "Tr0ub4dor&3-horse!battery#staple",
                "export DB_PASSWORD='Tr0ub4dor&3-horse!battery#staple'\n",
            ),
            (
                "ghp_AbCdEfGhIj0123456789xyzXYZ_abcdefgh",
                "token: ghp_AbCdEfGhIj0123456789xyzXYZ_abcdefgh\n",
            ),
            (
                "correct horse battery staple 42!",
                "password = correct horse battery staple 42!\n",
            ),
        ] {
            let out = agora_adapters::acp::bounded_output(line);
            let dir = Scratch::new(format!("agora-review3b-{}-{}", v.len(), std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            SecretStore::in_data(&dir)
                .set("T", &Secret::new(v).unwrap())
                .unwrap();
            let s = Arc::new(Store::new(
                &dir,
                Limits::default(),
                Some(SecretStore::in_data(&dir)),
            ));
            let b = ChatBoard::saving(Arc::clone(&s));
            let a = AgentId::new("a");
            let mut t = ToolItem {
                call_id: "c1".into(),
                ..ToolItem::default()
            };
            t.tool = Some("sh".into());
            t.status = "completed".into();
            t.output = Some(out.clone());
            b.push_item(&a, &ChatItem::Tool(t), 1);
            for batch in b.take_unsaved() {
                s.write(&batch).unwrap();
            }
            let f = std::fs::read_to_string(s.path("a").unwrap()).unwrap();
            for n in (4..v.len()).rev() {
                for i in 0..=v.len() - n {
                    if let Some(p) = v.get(i..i + n) {
                        assert!(!f.contains(p), "{line:?} -> {out:?}: {p:?} on disk");
                    }
                }
            }
        }
    }
}

/// Review of #1103, round 3: the acceptance gate for ADR-0089 decision 7. Seeded random cases through the real path (adapter items
/// into the board, the bridge's `bounded_output` for some tool outputs, the writer's timed and full takes into the file, restarts
/// that seed a new board from it), with secrets drawn from an alphabet the rest of the text never uses (upper case, punctuation,
/// quotes, backslashes, Turkish capitals; no digits or lower case), so any piece of a secret in the file came from the secret. The
/// check: no piece of 4 bytes or more of any secret, raw or as JSON escapes it, in any field of any line, nor in the agent's words
/// joined in order; and every case's own marker word reached the file (nothing is simply held back for ever).
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod property {
    use super::*;
    use crate::credentials::{Secret, SecretStore};
    use crate::transcript::{decode_line, Limits, Line as FileLine, Store};
    use std::collections::BTreeMap;

    /// The cases run (each a few dozen to a few hundred steps); `AGORA_PROPERTY_CASES` sets another number.
    const CASES: u64 = 600;

    /// How many cases reached each scenario (reported by the test).
    const SCENARIOS: [&str; N] = [
        "words in pieces",
        "a stop's flush mid-words",
        "a take-up mid-words",
        "a turn begins or ends mid-words",
        "Start again mid-words",
        "a tool call in versions",
        "an output over 64 KiB through the bridge",
        "a secret in a tool name or path",
        "a permission label",
        "a plan step",
        "a user prompt or a notice parameter with a secret",
        "a writer batch mid-words",
        "a stderr tail cut at its front (through the bridge)",
        "a notice parameter over 1 KiB",
        "a flood that drops words from the evicted buffer",
        "a kill, then a take-up (perhaps with no file)",
        "a text over 16 KiB or a thought over 8 KiB",
        "a legacy tool call, plan or diff",
        "a secret of digits",
        "a text cut at 16 KiB inside a value the next piece continues",
    ];
    const N: usize = 20;
    const PARTS: u64 = 6;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n.max(1) as u64) as usize
        }
        fn chance(&mut self, percent: usize) -> bool {
            self.below(100) < percent
        }
        fn pick(&mut self, of: &[char]) -> char {
            of[self.below(of.len())]
        }
    }

    const TOKEN: &[char] = &[
        'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'J', 'K', 'L', 'M', 'N', 'P', 'Q', 'R', 'S', 'T',
        'U', 'V', 'W', 'X', 'Y', 'Z', '_', '-',
    ];
    const PUNCT: &[char] = &[
        'A', 'B', 'C', 'X', 'Y', 'Z', '!', '#', '&', '%', '"', '\\', '-', '*', '@',
    ];
    const WIDE: &[char] = &['Ç', 'Ğ', 'İ', 'Ö', 'Ş', 'Ü', 'K', 'M', 'R'];
    const FILLER: &[char] = &[
        'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'k', 'l', 'm', 'n', 'o', 'p', 'r', 's', 't',
        'u', 'v', 'w', ' ', ' ', '.',
    ];

    const DIGITS: &[char] = &['0', '1', '2', '3', '4', '5', '6', '7', '8', '9'];

    fn secret(r: &mut Rng) -> String {
        let (alphabet, len) = match r.below(4) {
            0 => (TOKEN, 24 + r.below(30)),
            1 => (PUNCT, 10 + r.below(16)),
            2 => (WIDE, 8 + r.below(10)),
            _ => (DIGITS, 10 + r.below(10)),
        };
        (0..len).map(|_| r.pick(alphabet)).collect()
    }

    fn filler(r: &mut Rng, len: usize) -> String {
        (0..len).map(|_| r.pick(FILLER)).collect()
    }

    /// Splits `s` into pieces of 1 to `most` characters.
    fn pieces(r: &mut Rng, s: &str, most: usize) -> Vec<String> {
        let chars: Vec<char> = s.chars().collect();
        let mut out = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let n = 1 + r.below(most);
            out.push(chars[i..(i + n).min(chars.len())].iter().collect());
            i += n;
        }
        out
    }

    /// A text with secrets in it: filler, a secret, filler, ...
    fn message(r: &mut Rng, secrets: &[String]) -> String {
        let n = 1 + r.below(30);
        let mut m = filler(r, n);
        for _ in 0..1 + r.below(2) {
            m.push_str(&secrets[r.below(secrets.len())]);
            let n = r.below(25);
            m.push_str(&filler(r, n));
        }
        m
    }

    /// The shortest pieces of `v` of `min` bytes or more from each character (on character boundaries): any longer piece holds one,
    /// so finding none of these finds none at all.
    fn pieces_of(v: &str, min: usize) -> Vec<&str> {
        let bounds: Vec<usize> = v.char_indices().map(|(i, _)| i).chain([v.len()]).collect();
        let mut out = Vec::new();
        for (x, &a) in bounds.iter().enumerate() {
            if let Some(&z) = bounds[x + 1..].iter().find(|&&z| z - a >= min) {
                out.push(&v[a..z]);
            }
        }
        out
    }

    struct Case {
        dir: std::path::PathBuf,
        store: Arc<Store>,
        board: ChatBoard,
        /// #1147: every follower of every board of the case, and what it was sent.
        followers: Vec<Follower>,
    }

    /// #1147: one follower: its snapshot, then every version of every entry sent to it, and whether an id ever went back (a new id
    /// below one it already had).
    struct Follower {
        sub: ChatSubscription,
        got: Vec<ChatEntry>,
        high: u64,
        seen: BTreeSet<u64>,
        backwards: Option<String>,
    }

    impl Follower {
        fn drain(&mut self) {
            for e in self.sub.try_iter() {
                if e.entry_id <= self.high
                    && !self.seen.contains(&e.entry_id)
                    && self.backwards.is_none()
                {
                    self.backwards = Some(format!("id {} after {}", e.entry_id, self.high));
                }
                self.high = self.high.max(e.entry_id);
                self.seen.insert(e.entry_id);
                self.got.push(e);
            }
        }

        /// Every field of every version it got, and its agent's words joined by id.
        fn shown(&self) -> (Vec<String>, String) {
            let mut fields = Vec::new();
            let mut words: BTreeMap<u64, String> = BTreeMap::new();
            for e in &self.got {
                if in_run(e) {
                    words.insert(e.entry_id, e.text.clone());
                }
                fields.extend([e.text.clone(), e.output.clone(), e.path.clone()]);
                fields.extend(
                    e.params
                        .iter()
                        .filter(|(k, _)| *k != "bytes" && *k != "entries")
                        .map(|(_, v)| v.clone()),
                );
                fields.extend(e.paths.iter().map(|p| p.path.clone()));
                fields.extend(e.plan_steps.iter().map(|s| s.text.clone()));
            }
            (fields, words.into_values().collect())
        }
    }

    impl Case {
        /// A new follower of the board as it is now (its snapshot first).
        fn follow(&mut self, a: &AgentId) {
            let (got, sub) = self.board.follow(a);
            let seen: BTreeSet<u64> = got.iter().map(|e| e.entry_id).collect();
            let high = seen.last().copied().unwrap_or(0);
            self.followers.push(Follower {
                sub,
                got,
                high,
                seen,
                backwards: None,
            });
        }

        fn drain(&mut self) {
            for f in &mut self.followers {
                f.drain();
            }
        }

        fn write(&self, full: bool) {
            let batches = if full {
                self.board.take_unsaved()
            } else {
                self.board.take_due(0)
            };
            for b in batches {
                self.store.write(&b).unwrap();
            }
        }
    }

    /// What the files hold: every string of every line, and the agent's words joined in order (per file).
    fn on_disk(dir: &std::path::Path) -> (Vec<String>, Vec<String>, String) {
        let mut fields = Vec::new();
        let mut streams = Vec::new();
        let mut raw = String::new();
        for item in std::fs::read_dir(dir.join("transcripts"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let text = std::fs::read_to_string(item.path()).unwrap_or_default();
            raw.push_str(&text);
            let mut words: BTreeMap<u64, String> = BTreeMap::new();
            for line in text.lines() {
                let Some((_, FileLine::Entry(e, side))) = decode_line(line) else {
                    continue;
                };
                if in_run(&e) {
                    words.insert(e.entry_id, e.text.clone());
                }
                fields.extend([e.text, e.output, e.path, e.approval_id, e.call_id]);
                // The node's own numbers (`bytes`, `entries`) are not the agent's text.
                fields.extend(
                    e.params
                        .into_iter()
                        .filter(|(k, _)| k != "bytes" && k != "entries")
                        .map(|(_, v)| v),
                );
                fields.extend(e.paths.into_iter().map(|p| p.path));
                fields.extend(e.plan_steps.into_iter().map(|s| s.text));
                if let Some((tool, args)) = side.tool {
                    fields.extend([tool, args]);
                }
            }
            streams.push(words.into_values().collect::<String>());
        }
        (fields, streams, raw)
    }

    fn run_case(seed: u64, hits: &mut [usize; N]) -> Result<(), String> {
        let mut hit = |seen: &mut [bool; N], i: usize| {
            if !seen[i] {
                seen[i] = true;
                hits[i] += 1;
            }
        };
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let dir =
            std::env::temp_dir().join(format!("agora-property-{}-{seed}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let secrets: Vec<String> = (0..1 + r.below(3)).map(|_| secret(&mut r)).collect();
        for (i, v) in secrets.iter().enumerate() {
            SecretStore::in_data(&dir)
                .set(&format!("S{i}"), &Secret::new(v).unwrap())
                .unwrap();
        }
        let open = |dir: &std::path::Path| {
            let store = Arc::new(Store::new(
                dir,
                Limits::default(),
                Some(SecretStore::in_data(dir)),
            ));
            let board = ChatBoard::saving(Arc::clone(&store));
            (store, board)
        };
        let (store, board) = open(&dir);
        let mut c = Case {
            dir: dir.clone(),
            store,
            board,
            followers: Vec::new(),
        };
        let a = AgentId::new("agent-1");
        // #1147: what the live path does is drawn from a second generator, so the file's cases are the ones they always were.
        let mut live = Rng(seed.wrapping_mul(0xD1B5_4A32_D192_ED03) | 1);
        c.follow(&a);
        // A word only this case writes, in lower case, said last in a turn: it must reach the file once the turn ends (a Start again
        // replaces an older earlier session's file, so it is said at the end).
        let marker = format!("marker{}", filler(&mut r, 6).replace([' ', '.'], "q"));
        let mut calls = 0;
        let mut seen = [false; N];
        if secrets
            .iter()
            .any(|v| v.chars().all(|c| c.is_ascii_digit()))
        {
            hit(&mut seen, 18);
        }
        for _ in 0..10 + r.below(40) {
            match r.below(17) {
                // The agent's words, in pieces, with other entries, the writer, stops, take-ups, turns and Start again between them.
                0..=4 => {
                    hit(&mut seen, 0);
                    let m = message(&mut r, &secrets);
                    let most = [1, 3, 8, 20][r.below(4)];
                    for p in pieces(&mut r, &m, most) {
                        let item = if r.chance(20) {
                            ChatItem::Thought(p)
                        } else {
                            ChatItem::Text(p)
                        };
                        c.board.push_item(&a, &item, 1);
                        match r.below(24) {
                            0 | 1 => {
                                c.board.push_queued(&a, filler(&mut r, 12), 1);
                            }
                            2 => c.board.output_dropped(&a, 7, 1),
                            3..=6 => {
                                hit(&mut seen, 11);
                                c.write(false);
                            }
                            7 => {
                                c.board.push_user(&a, filler(&mut r, 9), 1);
                            }
                            8 => {
                                hit(&mut seen, 1);
                                c.write(true);
                            }
                            9 => {
                                hit(&mut seen, 2);
                                c.write(true);
                                let (store, board) = open(&dir);
                                board.seed_from_disk(&a, 1);
                                c.drain();
                                c.store = store;
                                c.board = board;
                                c.follow(&a);
                            }
                            10 | 11 => {
                                hit(&mut seen, 3);
                                c.board.set_working(&a, r.chance(50));
                            }
                            12 => {
                                hit(&mut seen, 4);
                                let seed = c.board.read_seed(&a, true);
                                c.board.resumed(&a, seed, true, 1);
                            }
                            13 => {
                                // Killed: nothing more is written; the next node takes the agent up from whatever file there is.
                                hit(&mut seen, 15);
                                let (store, board) = open(&dir);
                                board.seed_from_disk(&a, 1);
                                c.drain();
                                c.store = store;
                                c.board = board;
                                c.follow(&a);
                            }
                            14 if r.chance(1) => {
                                // A flood of other entries: words not written yet leave the ring and the evicted buffer.
                                hit(&mut seen, 14);
                                let big = filler(&mut r, MAX_OUTPUT_BYTES);
                                for i in 0..80 {
                                    let item = ToolItem {
                                        call_id: format!("flood{i}"),
                                        tool: Some("sh".into()),
                                        status: "completed".into(),
                                        output: Some(big.clone()),
                                        ..ToolItem::default()
                                    };
                                    c.board.push_item(&a, &ChatItem::Tool(item), 1);
                                }
                            }
                            _ => {}
                        }
                        if live.chance(10) {
                            c.board.flush_due(1 + LIVE_HOLD_MS);
                        }
                        if live.chance(3) {
                            c.follow(&a);
                        }
                        c.drain();
                    }
                }
                // A stderr tail the bridge cut at its front, or a notice parameter over 1 KiB, holding a secret.
                13 => {
                    let m = message(&mut r, &secrets);
                    let value = if r.chance(50) {
                        hit(&mut seen, 12);
                        let n = r.below(500);
                        let pre = filler(&mut r, n);
                        let n = 300 + r.below(200);
                        let post = filler(&mut r, n);
                        agora_adapters::acp::stderr_tail(format!("{pre}{m}{post}").as_bytes(), None)
                    } else {
                        hit(&mut seen, 13);
                        let n = MAX_PARAM_BYTES.saturating_sub(r.below(40));
                        format!("{}{m}", filler(&mut r, n))
                    };
                    c.board.push_item(
                        &a,
                        &ChatItem::Notice {
                            code: "adapter.turn_failed".into(),
                            params: vec![("stderr_tail".into(), value)],
                        },
                        1,
                    );
                }
                // A text over 16 KiB or a thought over 8 KiB, with a secret where the node cuts it.
                14 => {
                    hit(&mut seen, 16);
                    let m = message(&mut r, &secrets);
                    let (item, n) = if r.chance(50) {
                        (0, MAX_ENTRY_BYTES.saturating_sub(r.below(40)))
                    } else {
                        (1, MAX_THOUGHT_BYTES / 2 - r.below(40))
                    };
                    let pre = filler(&mut r, n);
                    if item == 0 && r.chance(50) {
                        // One chunk over 16 KiB that ends inside a value, and the next that goes on with it (review of #1103,
                        // round 5): the node cuts the first, and the value's end is in the second.
                        hit(&mut seen, 19);
                        let bounds: Vec<usize> = m.char_indices().map(|(i, _)| i).collect();
                        let k = bounds[r.below(bounds.len())];
                        c.board
                            .push_item(&a, &ChatItem::Text(format!("{pre}{}", &m[..k])), 1);
                        if r.chance(50) {
                            c.write(false);
                        }
                        let n = r.below(40);
                        let post = filler(&mut r, n);
                        c.board
                            .push_item(&a, &ChatItem::Text(format!("{}{post}", &m[k..])), 1);
                    } else {
                        let post = filler(&mut r, MAX_ENTRY_BYTES);
                        let text = format!("{pre}{m}{post}");
                        let item = if item == 0 {
                            ChatItem::Text(text)
                        } else {
                            ChatItem::Thought(text)
                        };
                        c.board.push_item(&a, &item, 1);
                    }
                }
                // The legacy items: a tool call without an id, a plan of lines, a diff.
                15 => {
                    hit(&mut seen, 17);
                    let m = message(&mut r, &secrets);
                    let item = match r.below(3) {
                        0 => ChatItem::ToolCall {
                            tool: "sh".into(),
                            arguments_json: serde_json::to_string(&m).unwrap(),
                        },
                        1 => ChatItem::Plan(vec![m.clone(), filler(&mut r, 20)]),
                        _ => {
                            let n = MAX_ENTRY_BYTES.saturating_sub(r.below(40));
                            ChatItem::Diff {
                                path: "src/a.rs".into(),
                                unified_diff: format!("{}{m}", filler(&mut r, n)),
                            }
                        }
                    };
                    c.board.push_item(&a, &item, 1);
                }
                // A user prompt or an adapter's notice holding a secret.
                12 | 16 => {
                    hit(&mut seen, 10);
                    if r.chance(50) {
                        let m = message(&mut r, &secrets);
                        c.board.push_user(&a, m, 1);
                    } else {
                        let m = message(&mut r, &secrets);
                        c.board.push_item(
                            &a,
                            &ChatItem::Notice {
                                code: "adapter.turn_failed".into(),
                                params: vec![("stderr_tail".into(), m)],
                            },
                            1,
                        );
                    }
                }
                // A tool call in versions: the output and arguments growing, then final; some through the bridge, some long.
                5 | 6 => {
                    hit(&mut seen, 5);
                    calls += 1;
                    let id = format!("c{calls}");
                    let mut out = message(&mut r, &secrets);
                    let mut big = false;
                    if r.chance(15) {
                        let n = 9_000 + r.below(9_000);
                        let pad = filler(&mut r, n);
                        out = format!("{pad}{out}{pad}");
                    } else if r.chance(5) {
                        // Over the bridge's 64 KiB, with a secret where its cut falls.
                        big = true;
                        let pad = filler(&mut r, 32 * 1024 - 7);
                        let more = filler(&mut r, 2_000);
                        out = format!("{pad}{out}{pad}{more}");
                    }
                    let named = r.chance(15);
                    if named {
                        hit(&mut seen, 7);
                    }
                    let tool = if named {
                        message(&mut r, &secrets)
                    } else {
                        "sh".to_string()
                    };
                    let path = if named {
                        Some(vec![(message(&mut r, &secrets), 1)])
                    } else {
                        None
                    };
                    let args = format!(
                        "{{\"cmd\":{}}}",
                        serde_json::to_string(&message(&mut r, &secrets)).unwrap()
                    );
                    let bridge = big || r.chance(40);
                    if big {
                        hit(&mut seen, 6);
                    }
                    let versions = 1 + r.below(4);
                    for v in 1..=versions {
                        let last = v == versions;
                        let cut = |s: &str, r: &mut Rng| {
                            if last {
                                return s.to_string();
                            }
                            let mut n = r.below(s.len() + 1);
                            while !s.is_char_boundary(n) {
                                n -= 1;
                            }
                            s[..n].to_string()
                        };
                        let o = cut(&out, &mut r);
                        let o = if bridge {
                            agora_adapters::acp::bounded_output(&o)
                        } else {
                            o
                        };
                        let item = ToolItem {
                            call_id: id.clone(),
                            tool: Some(tool.clone()),
                            locations: path.clone(),
                            arguments_json: Some(cut(&args, &mut r)),
                            status: if last { "completed" } else { "in_progress" }.into(),
                            output: Some(o),
                            ..ToolItem::default()
                        };
                        c.board.push_item(&a, &ChatItem::Tool(item), 1);
                        if r.chance(50) {
                            c.write(false);
                        }
                    }
                }
                // A permission whose label holds a secret, sometimes where the node cuts it.
                7 => {
                    hit(&mut seen, 8);
                    let mut label = message(&mut r, &secrets);
                    if r.chance(50) {
                        label = format!("{}{label}{}", filler(&mut r, 240), filler(&mut r, 400));
                    }
                    c.board
                        .push_permission(&a, &format!("ap{}", r.below(1000)), &label, 1);
                }
                // A plan whose step holds a secret.
                8 => {
                    hit(&mut seen, 9);
                    let step = PlanItem {
                        text: message(&mut r, &secrets),
                        ..PlanItem::default()
                    };
                    c.board.push_item(&a, &ChatItem::PlanSteps(vec![step]), 1);
                }
                // The agent's turn begins or ends.
                9 => {
                    hit(&mut seen, 3);
                    c.board.set_working(&a, r.chance(60));
                }
                // The writer, or a stop's full flush.
                10 => c.write(r.chance(20)),
                // A restart: the node stops (its flush), and the next one takes the agent up from the file.
                _ => {
                    c.write(true);
                    let (store, board) = open(&dir);
                    board.seed_from_disk(&a, 1);
                    c.drain();
                    c.store = store;
                    c.board = board;
                    c.follow(&a);
                }
            }
            // #1147: a window that subscribes now (a snapshot mid-stream), the node's tick (the hold's deadline, or not yet), and
            // every follower reading what it was sent.
            if live.chance(15) {
                c.follow(&a);
            }
            if live.chance(30) {
                c.board
                    .flush_due(if live.chance(50) { 1 } else { 1 + LIVE_HOLD_MS });
            }
            c.drain();
        }
        c.board.set_working(&a, true);
        c.board
            .push_item(&a, &ChatItem::Text(format!(" {marker}")), 1);
        c.board.set_working(&a, false);
        // #1147: a turn that ended leaves nothing held: its last words reached the follower that followed all along.
        c.drain();
        let newest = c.followers.last().map(Follower::shown).unwrap_or_default();
        if !newest.1.contains(&marker) {
            return Err(format!(
                "seed {seed}: the words of a turn that ended did not reach a follower"
            ));
        }
        let mut late = c.board.snapshot(&a);
        c.follow(&a);
        c.drain();
        if let Some(f) = c.followers.iter().find(|f| f.backwards.is_some()) {
            return Err(format!(
                "seed {seed}: a follower's ids went back: {}",
                f.backwards.as_deref().unwrap_or_default()
            ));
        }
        c.write(false);
        let (_, _, before_stop) = on_disk(&c.dir);
        c.write(true);
        let (fields, streams, raw) = on_disk(&c.dir);
        if !before_stop.contains(&marker) {
            return Err(format!(
                "seed {seed}: the words of a turn that ended were not written before a stop"
            ));
        }
        let _ = std::fs::remove_dir_all(&c.dir);
        if !raw.contains(&marker) {
            return Err(format!(
                "seed {seed}: the case's own words never reached the file"
            ));
        }
        // #1147: what every follower was sent (every version, its words joined), and the snapshot `snapshot` gives.
        let sent: Vec<(Vec<String>, String)> = c.followers.iter().map(Follower::shown).collect();
        let snapshot: Vec<String> = late
            .drain(..)
            .flat_map(|e| {
                let mut f = vec![e.text, e.output, e.path];
                f.extend(
                    e.params
                        .into_iter()
                        .filter(|(k, _)| k != "bytes" && k != "entries")
                        .map(|(_, v)| v),
                );
                f.extend(e.paths.into_iter().map(|p| p.path));
                f.extend(e.plan_steps.into_iter().map(|s| s.text));
                f
            })
            .collect();
        for v in &secrets {
            let escaped = serde_json::to_string(v).unwrap();
            let escaped = escaped[1..escaped.len() - 1].to_string();
            for form in [v.as_str(), escaped.as_str()] {
                for piece in pieces_of(form, 4) {
                    for (i, (fields, words)) in sent.iter().enumerate() {
                        if let Some(f) = fields.iter().find(|f| f.contains(piece)) {
                            return Err(format!(
                                "seed {seed}: {piece:?} of {v:?} sent to follower {i}: {f:?}"
                            ));
                        }
                        if words.contains(piece) {
                            return Err(format!(
                                "seed {seed}: {piece:?} of {v:?} in follower {i}'s joined words: {words:?}"
                            ));
                        }
                    }
                    if let Some(f) = snapshot.iter().find(|f| f.contains(piece)) {
                        return Err(format!(
                            "seed {seed}: {piece:?} of {v:?} in a snapshot: {f:?}"
                        ));
                    }
                    if let Some(f) = fields.iter().find(|f| f.contains(piece)) {
                        return Err(format!("seed {seed}: {piece:?} of {v:?} in a field: {f:?}"));
                    }
                    if let Some(w) = streams.iter().find(|w| w.contains(piece)) {
                        return Err(format!(
                            "seed {seed}: {piece:?} of {v:?} in the joined words: {w:?}"
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    // Each seed has its own directory, board and two random streams. Spread the remainder
    // over the first parts so small runs and non-multiples of PARTS still visit each seed once.
    fn seeds(base: u64, cases: u64, part: u64) -> impl Iterator<Item = u64> {
        let width = cases / PARTS;
        let extra = cases % PARTS;
        let start = part * width + part.min(extra);
        let len = width + u64::from(part < extra);
        (start..start + len).map(move |offset| base + (offset + 1))
    }

    #[test]
    fn the_parts_cover_exactly_the_requested_seeds_in_order() {
        for (base, cases) in [
            (0, 0),
            (17, 1),
            (12, 5),
            (0, CASES),
            (37, 607),
            (u64::MAX - 7, 7),
        ] {
            let actual = (0..PARTS).flat_map(|part| seeds(base, cases, part));
            assert!(actual.eq((1..=cases).map(|n| base + n)));
        }
    }

    fn property(part: u64) {
        let cases = std::env::var("AGORA_PROPERTY_CASES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(CASES);
        // `AGORA_PROPERTY_BASE` starts the seeds elsewhere (another set of cases).
        let base: u64 = std::env::var("AGORA_PROPERTY_BASE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        assert!(base.checked_add(cases).is_some(), "seed range exceeds u64");
        let mut hits = [0; N];
        let failed: Vec<String> = seeds(base, cases, part)
            .filter_map(|seed| run_case(seed, &mut hits).err())
            .collect();
        for (name, n) in SCENARIOS.iter().zip(hits) {
            crate::log_line!("property part {}: {name}: {n} cases", part + 1);
        }
        assert!(
            failed.is_empty(),
            "{} failed in part {} of {PARTS}; first: {}",
            failed.len(),
            part + 1,
            failed.first().map_or("", String::as_str)
        );
    }

    #[test]
    fn no_piece_of_a_secret_reaches_the_file_or_a_follower_1() {
        property(0);
    }

    #[test]
    fn no_piece_of_a_secret_reaches_the_file_or_a_follower_2() {
        property(1);
    }

    #[test]
    fn no_piece_of_a_secret_reaches_the_file_or_a_follower_3() {
        property(2);
    }

    #[test]
    fn no_piece_of_a_secret_reaches_the_file_or_a_follower_4() {
        property(3);
    }

    #[test]
    fn no_piece_of_a_secret_reaches_the_file_or_a_follower_5() {
        property(4);
    }

    #[test]
    fn no_piece_of_a_secret_reaches_the_file_or_a_follower_6() {
        property(5);
    }
}

/// Review of #1103, rounds 3 and 4: every cut of an agent's text says where it cut (`agora_adapters::text::cap_end`, `cap_middle`,
/// and `tidy_cuts`, which record the place for the transcript writer), or is listed here with why its place needs no record. A line
/// cuts when it truncates, drains or splits (`.truncate(`, `.drain(`, `.split_off(`, `.split_at(`, `.replace_range(`), takes a range
/// with or without brackets (`[a..b]`, `.get(a..b)`), or names a cutting helper (called or passed by
/// name). A new one in the node's chat code, its transcript writer, the bridge or the cut helpers fails this test until it is
/// recorded or listed.
#[cfg(test)]
mod every_cut {
    const HELPERS: &[&str] = &[
        "cut",
        "cap_end",
        "cap_middle",
        "tidy",
        "head_tail",
        "cut_kept",
        "clip",
        "short",
        "tail_of",
    ];

    fn code(src: &str) -> &str {
        src.split("\n#[cfg(test)]").next().unwrap_or(src)
    }

    fn word(c: Option<char>) -> bool {
        c.is_some_and(|c| c.is_alphanumeric() || c == '_')
    }

    /// Whether a line (trimmed, not a comment) cuts text.
    pub(super) fn cutting(line: &str) -> bool {
        const DROPPING: &[&str] = &[
            ".truncate(",
            ".split_off(",
            ".split_at(",
            ".drain(",
            ".replace_range(",
        ];
        if DROPPING.iter().any(|d| line.contains(d)) {
            return true;
        }
        // `.get(a..b)`: a range taken without brackets.
        for (i, m) in line.match_indices(".get(") {
            let mut depth = 0usize;
            for (j, c) in line[i + m.len()..].char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' if depth == 0 => {
                        if line[i + m.len()..i + m.len() + j].contains("..") {
                            return true;
                        }
                        break;
                    }
                    ')' => depth -= 1,
                    _ => {}
                }
            }
        }
        let mut open = None;
        for (i, c) in line.char_indices() {
            match c {
                '[' => open = Some(i),
                // A `]` closes the `[` before it either way.
                ']' if open.take().is_some_and(|o| line[o..i].contains("..")) => return true,
                _ => {}
            }
        }
        HELPERS.iter().any(|h| {
            line.match_indices(h).any(|(i, m)| {
                !word(line[..i].chars().next_back()) && !word(line[i + m.len()..].chars().next())
            })
        })
    }

    fn check(name: &str, src: &str, allowed: &[(&str, &str)]) {
        let unlisted: Vec<&str> = code(src)
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with("//") && cutting(l))
            .filter(|l| !allowed.iter().any(|(a, _)| a == l))
            .collect();
        assert!(
            unlisted.is_empty(),
            "{name}: cuts that do not say where they cut: {unlisted:#?}"
        );
    }

    #[test]
    fn the_predicate_finds_a_truncation_a_slice_and_a_helper_passed_by_name() {
        assert!(cutting("s.truncate(3);"));
        assert!(cutting("let x = s[..3].to_string();"));
        assert!(cutting("let x = &tail[start..];"));
        assert!(cutting(".map(short)"));
        assert!(cutting("let x = s.get(..3);"));
        assert!(cutting("let x = b.get(e - k..e) == m.get(f(1)..);"));
        assert!(cutting("let rest = s.split_off(3);"));
        assert!(cutting("let (a, _) = s.split_at(3);"));
        assert!(cutting("s.drain(..3);"));
        assert!(!cutting("let x = map.get(&key);"));
        assert!(!cutting("let x = insert_cut(a);"));
        assert!(!cutting("let y = v[3];"));
    }

    #[test]
    fn every_cut_of_agent_text_says_where_it_cut_or_is_listed() {
        check(
            "chat/",
            // The chat's files, `mod.rs` last (`code` stops at its `#[cfg(test)]`), without the `pub(super)` their split added.
            &[
                include_str!("texts.rs"),
                include_str!("entries.rs"),
                include_str!("board.rs"),
                include_str!("mod.rs"),
            ]
            .concat()
            .replace("pub(super) ", ""),
            &[
                ("use agora_adapters::text::{balanced, cap_end, cap_middle, strip_core_at, Style};", "an import"),
                ("let params: Vec<(String, String)> = e.params.drain().collect();", "a map's whole items moved out: nothing of a text is dropped"),
                ("n.params.insert(\"cut\".to_string(), \"true\".to_string());", "F519067: a notice parameter's name, nothing is cut"),
                ("fn cut(text: String) -> String {", "only texts the writer makes again from redacted parts (a call's, a plan's) and seeding"),
                ("cap_end(text, MAX_ENTRY_BYTES).0", "only texts the writer makes again from redacted parts (a call's, a plan's) and seeding"),
                ("cap_end(text, MAX_ENTRY_BYTES)", "the place is recorded"),
                ("cut(format!(", "only texts the writer makes again from redacted parts (a call's, a plan's) and seeding"),
                ("cut(steps", "only texts the writer makes again from redacted parts (a call's, a plan's) and seeding"),
                ("let (v, end) = cap_end(v.clone(), MAX_PARAM_BYTES);", "the place is recorded"),
                ("fn tidy(text: &str, max: usize, style: Style) -> (String, bool) {", "the seeding helper"),
                ("let (out, cut, _) = tidy_cuts(text, max, style);", "the place is recorded"),
                ("(out, cut)", "the seeding helper"),
                ("let (bounded, first) = cap_middle(text.to_string(), PRE_BOUND);", "the place is recorded"),
                ("let (head, at) = strip_core_at(&bounded[..h], style, &places[..split]);", "the place is recorded"),
                ("let tail_places: Vec<usize> = places[split..].iter().map(|p| p - h).collect();", "ADR-0111: a list of places, not a text"),
                ("out.extend(name[k..].iter().map(|_| HEAD + 1 + escaped));", "ADR-0111: a list of places, not a text"),
                ("let (tail, at) = strip_core_at(&bounded[h..], style, &tail_places);", "the place is recorded"),
                ("let (out, last) = cap_middle(cleaned, max);", "the place is recorded"),
                ("joined.push_str(&balanced(out[at..seam].to_string(), style));", "the place is recorded"),
                ("self.carry = tail_of(&written, agora_adapters::text::MAX_SECRET_SPAN);", "the carry: kept in memory, never written"),
                ("fn tail_of(s: &str, keep: usize) -> String {", "the carry: kept in memory, never written"),
                ("s[from..].to_string()", "the carry: kept in memory, never written"),
                ("ChatKind::Thought => tidy(&e.text, MAX_THOUGHT_BYTES, Style::Prose).0,", "seeding: the file's text, redacted already (or a list: whole items go)"),
                ("ChatKind::Permission => tidy(&e.text, MAX_PERMISSION_BYTES, Style::Label).0,", "seeding: the file's text, redacted already (or a list: whole items go)"),
                ("self.say_words(PROMPT_UNSURE, p.tag, cut(p.text), p.images.len(), now_ms);", "a person's prompt: `say_words` says that it was cut"),
                ("self.say_words(QUEUE_DROPPED, p.tag, cut(p.text), p.images.len(), now_ms);", "a person's prompt: `say_words` says that it was cut"),
                ("let words = cut(p.text.clone());", "t-17901: a person's prompt: `say_words` says that it was cut"),
                ("_ => cut(std::mem::take(&mut e.text)),", "seeding: the file's text, redacted already (or a list: whole items go)"),
                ("e.path = tidy(&e.path, MAX_PATH_BYTES, Style::Label).0;", "seeding: the file's text, redacted already (or a list: whole items go)"),
                ("let (output, cut_now) = tidy(&e.output, MAX_OUTPUT_BYTES, Style::Prose);", "seeding: the file's text, redacted already (or a list: whole items go)"),
                ("e.paths.truncate(MAX_PATHS);", "seeding: the file's text, redacted already (or a list: whole items go)"),
                ("p.path = tidy(&p.path, MAX_PATH_BYTES, Style::Label).0;", "seeding: the file's text, redacted already (or a list: whole items go)"),
                ("e.plan_steps.truncate(MAX_PLAN_STEPS);", "seeding: the file's text, redacted already (or a list: whole items go)"),
                ("e.attachments.truncate(crate::attachments::PER_MESSAGE);", "seeding: a list of images, whole items go (ADR-0199 Amendment A)"),
                ("st.text = tidy(&st.text, MAX_PLAN_STEP_BYTES, Style::Step).0;", "seeding: the file's text, redacted already (or a list: whole items go)"),
                ("e.approval_id = cap_end(std::mem::take(&mut e.approval_id), MAX_CALL_ID).0;", "seeding: the file's text, redacted already (or a list: whole items go)"),
                ("tidy(&tool, MAX_PATH_BYTES, Style::Label).0,", "seeding: the file's text, redacted already (or a list: whole items go)"),
                ("tidy(&args, MAX_ENTRY_BYTES, Style::Code).0,", "seeding: the file's text, redacted already (or a list: whole items go)"),
                ("None => vec![(0..=u64::MAX, None, t.next_id)],", "a range of entry ids"),
                ("t.carry = tail_of(&run.text[..written], reach);", "the carry: kept in memory, never written"),
                ("self.live.carry = tail_of(&run.text[..written], reach);", "#1147: the live carry: kept in memory, never sent"),
            ],
        );
        check(
            "acp/",
            // The bridge's files; `mod.rs` last, since `code` stops at its `#[cfg(test)]`.
            &[
                include_str!("../../../agora-adapters/src/acp/fit.rs"),
                include_str!("../../../agora-adapters/src/acp/redact.rs"),
                include_str!("../../../agora-adapters/src/acp/node.rs"),
                include_str!("../../../agora-adapters/src/acp/agent.rs"),
                include_str!("../../../agora-adapters/src/acp/mod.rs"),
            ]
            .concat(),
            &[
                ("fn short(v: &Value) -> String {", "an approval's detail, not chat text"),
                ("let (head, tail) = rest.split_at(i + 3);", "the bridge's shape check: copies its text and drops nothing (its marks are edges)"),
                ("self.buf.drain(..over);", "stderr bytes collected, the oldest dropped: what stays begins the tail, and a notice parameter's start is an edge"),
                ("let mut delivering: Vec<(u64, Delivering)> = self.delivering.drain().collect();", "a map's whole items moved out: nothing of a text is dropped"),
                ("let mut waiting: Vec<(u64, Waiting)> = self.waiting.drain().collect();", "a map's whole items moved out: nothing of a text is dropped"),
                ("format!(\"{}…\", &s[..end])", "an approval's detail, not chat text"),
                ("fn clip(s: &str, max: usize) -> String {", "ids, names and words, not chat text"),
                ("s[..end].to_string()", "ids, names and words, not chat text"),
                ("|o: &Value, k: &str, max: usize| clip(o.get(k).and_then(Value::as_str).unwrap_or(\"\"), max);", "ids, names and words, not chat text"),
                (".map(|c| clip(c, 40));", "ids, names and words, not chat text"),
                ("v[\"current\"] = json!(clip(", "ids, names and words, not chat text"),
                ("clip(s.trim(), max)", "t-591: a sign-in method's name, one line, not chat text"),
                ("cut_kept(redact(&clean), OUTPUT_MAX)", "ADR-0111: the place is reported (cleaned, and redacted, first: the node does not keep it either)"),
                ("cut_kept(", "ADR-0111: the place is reported (cleaned, and redacted, first: the node does not keep it either)"),
                ("pub(super) fn cut_kept(text: String, max: usize) -> (String, Option<usize>) {", "ADR-0111: the place is reported (cleaned, and redacted, first: the node does not keep it either)"),
                ("let (kept, place) = crate::text::cap_middle(text, max);", "ADR-0111: the place is reported (cleaned, and redacted, first: the node does not keep it either)"),
                ("let (kept, place) = crate::text::cap_middle(std::mem::take(s), max);", "`fit_line`'s halving: the place is reported (ADR-0111)"),
                ("a.truncate(keep);", "`fit_line`'s halving: whole elements of a list dropped, with the places in them (ADR-0111)"),
                ("at.truncate(base);", "ADR-0111: a JSON pointer being built, not a text"),
                ("match tail[..end].rfind('@') {", "the bridge's shape check: copies its text and drops nothing (its marks are edges)"),
                ("out.push_str(&tail[at..end]);", "the bridge's shape check: copies its text and drops nothing (its marks are edges)"),
                ("None => out.push_str(&tail[..end]),", "the bridge's shape check: copies its text and drops nothing (its marks are edges)"),
                ("rest = &tail[end..];", "the bridge's shape check: copies its text and drops nothing (its marks are edges)"),
                ("rest = &rest[c.len_utf8()..];", "the bridge's shape check: copies its text and drops nothing (its marks are edges)"),
                ("let run = &rest[..end];", "the bridge's shape check: copies its text and drops nothing (its marks are edges)"),
                ("rest = &rest[end..];", "the bridge's shape check: copies its text and drops nothing (its marks are edges)"),
                ("let word = &rest[..end];", "the bridge's shape check: copies its text and drops nothing (its marks are edges)"),
                ("(format!(\"…{}\", &tail[start..]), moved)", "a stderr tail's front cut: reported (ADR-0111), and the node counts the place after `…` as an edge"),
                ("let seg = &rest[..sep];", "the bridge's shape check: copies its text and drops nothing (its marks are edges)"),
                ("let at = &lower[i..];", "the stderr tail's home path, spliced to `~`: a residual (T61)"),
                ("&& (at[1..].starts_with(\":\\\\users\\\\\") || at[1..].starts_with(\":/users/\"));", "the stderr tail's home path, spliced to `~`: a residual (T61)"),
                ("&& at[2..].starts_with(\"/users/\");", "the stderr tail's home path, spliced to `~`: a residual (T61)"),
                ("let name = user_name_len(&line[i + len..], spaces);", "the stderr tail's home path, spliced to `~`: a residual (T61)"),
                ("let c = line[i..].chars().next().unwrap_or(' ');", "the stderr tail's home path, spliced to `~`: a residual (T61)"),
                ("let digits: String = line[at + key.len()..]", "reading a log line's status"),
                ("home[..1].to_ascii_lowercase(),", "the stderr tail's home path, spliced to `~`: a residual (T61)"),
                ("home[2..].replace('\\\\', \"/\")", "the stderr tail's home path, spliced to `~`: a residual (T61)"),
                ("&& t[i..i + n.len()].eq_ignore_ascii_case(n)", "the stderr tail's home path, spliced to `~`: a residual (T61)"),
                ("let step = text[i..].chars().next().map_or(1, char::len_utf8);", "the stderr tail's home path, spliced to `~`: a residual (T61)"),
                ("out.push_str(&text[i..i + step]);", "the stderr tail's home path, spliced to `~`: a residual (T61)"),
                ("&self.buf[self.buf.len().saturating_sub(new)..]", "stderr bytes being collected, not chat text"),
                ("match pipe.take(&mut chunk[..room]) {", "stderr bytes being collected, not chat text (the room to read into: the rest waits in the pipe)"),
                ("echo.extend_from_slice(&chunk[..n]);", "stderr bytes being collected, not chat text"),
                ("self.buf.extend_from_slice(&chunk[..n]);", "stderr bytes being collected, not chat text"),
                ("state.model = clip(o[\"current\"].as_str().unwrap_or(\"\"), MODEL_MAX);", "ids, names and words, not chat text"),
                ("\"name\": clip(name, OPTION_ID_MAX),", "ids, names and words, not chat text"),
                ("\"description\": clip(c.get(\"description\").and_then(Value::as_str).unwrap_or(\"\"), OPTION_DESCRIPTION_MAX),", "ids, names and words, not chat text"),
                ("\"inputHint\": clip(c.pointer(\"/input/hint\").and_then(Value::as_str).unwrap_or(\"\"), OPTION_NAME_MAX),", "ids, names and words, not chat text"),
                ("\"status\": clip(e.get(\"status\").and_then(Value::as_str).unwrap_or(\"\"), 40),", "ids, names and words, not chat text"),
                ("\"priority\": clip(e.get(\"priority\").and_then(Value::as_str).unwrap_or(\"\"), 40)}));", "ids, names and words, not chat text"),
                ("let (path, place) = cut_kept(", "ADR-0111: the place is reported (cleaned, and redacted, first: the node does not keep it either)"),
                ("let (diff, place) = cut_kept(replace_diff(path, old, new), DIFF_MAX);", "ADR-0111: the place is reported (the node keeps a diff's first 16 KiB only, so not this place either)"),
                ("let detail = call.get(\"rawInput\").map(short).unwrap_or_default();", "an approval's detail, not chat text"),
                ("let action = clip(", "an approval's action, a tool's title: not chat text (the node's card keeps 512 bytes of it)"),
                ("(clip(name, APPROVAL_TEXT_MAX), id.clone())", "an approval's always label: not chat text"),
                ("state.model = clip(m, MODEL_MAX);", "ids, names and words, not chat text"),
                ("state.model = clip(&id, MODEL_MAX);", "ids, names and words, not chat text"),
            ],
        );
        check(
            "transcript.rs",
            include_str!("../transcript.rs"),
            &[
                (
                    ".push(n.sam.run((0, 0), b.get(from..).unwrap_or_default()));",
                    "#1147: only read, to find the part of a value the stream ends in; nothing is kept or sent",
                ),
                (
                    "let by = self.by.get(a..z)?;",
                    "the matcher's own table of moves, not a text",
                ),
                (
                    ".find(|&k| e >= k && b.get(e - k..e) == m.get(..k))",
                    "bytes beside an edge compared with a bridge mark's: nothing is cut",
                ),
                (
                    ".find(|&k| b.get(e..e + k) == m.get(m.len() - k..))",
                    "bytes beside an edge compared with a bridge mark's: nothing is cut",
                ),
                (
                    "let e = e.get(1..e.len() - 1)?.to_string();",
                    "a secret value's JSON form without its quotes: a needle, not written",
                ),
                (
                    "while let Some(i) = s[from..].find(head) {",
                    "searching a text for a value's first bytes: nothing of a text is dropped",
                ),
                (
                    "let head = k.get(..lead).unwrap_or(k);",
                    "#1147: a value's first bytes, only searched for: nothing kept or sent",
                ),
                (
                    "if s.as_bytes().get(at..at + k.len()) == Some(k.as_bytes()) {",
                    "#1147: only compared with the value: nothing kept or sent",
                ),
                (
                    "from = at + s[at..].chars().next().map_or(1, char::len_utf8);",
                    "copying whole texts or reading the file's tail: nothing of a text is dropped",
                ),
                (
                    "out.push_str(&s[at..start]);",
                    "copying whole texts or reading the file's tail: nothing of a text is dropped",
                ),
                (
                    "out.push_str(&s[at..]);",
                    "copying whole texts or reading the file's tail: nothing of a text is dropped",
                ),
                (
                    "out.extend_from_slice(&tail[from..]);",
                    "copying whole texts or reading the file's tail: nothing of a text is dropped",
                ),
                (
                    "Ok(fold(&String::from_utf8_lossy(&bytes[from..])))",
                    "copying whole texts or reading the file's tail: nothing of a text is dropped",
                ),
            ],
        );
        check(
            "text.rs",
            include_str!("../../../agora-adapters/src/text.rs"),
            &[
                ("pub fn cap_end(mut text: String, max: usize) -> (String, Option<usize>) {", "the cut helpers themselves"),
                ("text.truncate(end);", "the cut helpers themselves"),
                ("pub fn cap_middle(text: String, max: usize) -> (String, Option<(usize, usize)>) {", "the cut helpers themselves"),
                ("format!(\"{}{}\", &text[..head], &text[tail..]),", "the cut helpers themselves"),
            ],
        );
    }
}

/// Review of #1103, round 4: the audit's probes, as regression tests.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod review4 {
    use super::*;
    use crate::credentials::{Secret, SecretStore};
    use crate::transcript::{Limits, Store};

    fn board(tag: &str, secret: &str) -> (std::path::PathBuf, Arc<Store>, ChatBoard) {
        let dir = std::env::temp_dir().join(format!("agora-review4-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        SecretStore::in_data(&dir)
            .set("T", &Secret::new(secret).unwrap())
            .unwrap();
        let s = Arc::new(Store::new(
            &dir,
            Limits::default(),
            Some(SecretStore::in_data(&dir)),
        ));
        (dir, Arc::clone(&s), ChatBoard::saving(s))
    }

    fn write(s: &Store, b: &ChatBoard, full: bool) {
        let batches = if full {
            b.take_unsaved()
        } else {
            b.take_due(0)
        };
        for x in batches {
            s.write(&x).unwrap();
        }
    }

    /// No piece of `v` of 4 bytes or more in `f`.
    fn clean_of(f: &str, v: &str) -> Result<(), String> {
        let bounds: Vec<usize> = v.char_indices().map(|(i, _)| i).chain([v.len()]).collect();
        for (x, &a) in bounds.iter().enumerate() {
            if let Some(&z) = bounds[x + 1..].iter().find(|&&z| z - a >= 4) {
                if f.contains(&v[a..z]) {
                    return Err(format!("{:?} on disk", &v[a..z]));
                }
            }
        }
        Ok(())
    }

    /// B1: the bridge's stderr tail starts with `…` where it cut; that place is an edge.
    #[test]
    fn a_value_cut_at_the_front_of_a_stderr_tail_is_masked() {
        let v = "hunter2!hunter2!xy";
        let (dir, s, b) = board("stderr", v);
        let raw = format!("Error: {}{v}{}", "ab ".repeat(100), "cd ".repeat(130));
        let tail = agora_adapters::acp::stderr_tail(raw.as_bytes(), None);
        let a = AgentId::new("a");
        b.push_item(
            &a,
            &ChatItem::Notice {
                code: "adapter.turn_failed".into(),
                params: vec![("stderr_tail".into(), tail)],
            },
            1,
        );
        write(&s, &b, true);
        let f = std::fs::read_to_string(s.path("a").unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(dir);
        clean_of(&f, v).unwrap();
    }

    /// B2: a take-up with no file still makes the start of the next words an edge.
    #[test]
    fn a_take_up_with_no_file_makes_the_next_words_start_an_edge() {
        let v = "hunter2!hunter2!xy";
        let (dir, s, b) = board("nofile", v);
        let a = AgentId::new("a");
        b.set_working(&a, true);
        b.push_item(&a, &ChatItem::Text("hello hunter2!hun".into()), 1);
        drop(b); // killed: nothing written
        let b = ChatBoard::saving(Arc::clone(&s));
        assert!(!b.seed_from_disk(&a, 2));
        b.push_item(&a, &ChatItem::Text("ter2!xy and the rest of it".into()), 3);
        write(&s, &b, false);
        let f = std::fs::read_to_string(s.path("a").unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(dir);
        clean_of(&f, v).unwrap();
    }

    /// A notice parameter cut at 1 KiB is an edge there, also for one made of digits.
    #[test]
    fn a_digits_parameter_cut_at_its_cap_is_masked() {
        let v = "9876543210123456";
        let (dir, s, b) = board("digits", v);
        let a = AgentId::new("a");
        let value = format!("{}{v}", "0".repeat(MAX_PARAM_BYTES - 8));
        b.push_item(
            &a,
            &ChatItem::Notice {
                code: "adapter.turn_failed".into(),
                params: vec![("rpc_code".into(), value)],
            },
            1,
        );
        write(&s, &b, true);
        let f = std::fs::read_to_string(s.path("a").unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(dir);
        clean_of(&f, v).unwrap();
    }

    /// Words dropped from the evicted buffer are never written: the next words start with an edge.
    #[test]
    fn words_after_a_gap_in_the_evicted_buffer_start_with_an_edge() {
        let v = "hunter2!hunter2!xy";
        let (dir, s, b) = board("evicted", v);
        let a = AgentId::new("a");
        b.set_working(&a, true);
        b.push_item(&a, &ChatItem::Text("x hunter2!h".into()), 1);
        // A flood of other entries (they do not end the agent's words): far more than the ring and the evicted buffer hold, before
        // any batch, so the words before are dropped unwritten.
        let big = "z".repeat(MAX_OUTPUT_BYTES);
        for i in 0..(EVICTED_MAX / MAX_OUTPUT_BYTES + MAX_BYTES / MAX_OUTPUT_BYTES + 8) {
            let item = ToolItem {
                call_id: format!("f{i}"),
                tool: Some("sh".into()),
                status: "completed".into(),
                output: Some(big.clone()),
                ..ToolItem::default()
            };
            b.push_item(&a, &ChatItem::Tool(item), 2);
        }
        b.push_item(&a, &ChatItem::Text("unter2!xy rest".into()), 3);
        b.set_working(&a, false);
        write(&s, &b, false);
        write(&s, &b, true);
        let f = std::fs::read_to_string(s.path("a").unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(dir);
        clean_of(&f, v).unwrap();
    }

    /// Property seed 1003545: a cut (the bridge's, at a stderr tail's front, or the node's) through a bridge mark that replaced part of
    /// a value leaves a piece of the mark between the edge and the rest of the value; the mark's far side is an edge too.
    #[test]
    fn a_value_beside_a_bridge_mark_that_a_cut_went_through_is_masked() {
        let v = "hunter2!hunter2!xy";
        let (dir, s, b) = board("cutmark", v);
        let a = AgentId::new("a");
        let front = format!("…ted]{} and more", &v[2..]);
        let back = format!("and more {}[reda…", &v[..16]);
        b.push_item(
            &a,
            &ChatItem::Notice {
                code: "adapter.turn_failed".into(),
                params: vec![("stderr_tail".into(), front), ("detail".into(), back)],
            },
            1,
        );
        write(&s, &b, true);
        let f = std::fs::read_to_string(s.path("a").unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(dir);
        assert!(f.contains("and more"), "{f}");
        clean_of(&f, v).unwrap();
    }

    /// Round 5: a text cut at 16 KiB inside a value, whose dropped end the next piece continues. The cut is a place in the stream,
    /// in or out of a turn, with or without a batch between the two pieces.
    #[test]
    fn the_piece_after_a_text_cut_at_16_kib_starts_at_an_edge() {
        let v = "hunter2!hunter2!xy";
        for (n, (working, between)) in [(false, false), (false, true), (true, false), (true, true)]
            .into_iter()
            .enumerate()
        {
            let (dir, s, b) = board(&format!("cut16-{n}"), v);
            let a = AgentId::new("a");
            b.set_working(&a, working);
            b.push_item(
                &a,
                &ChatItem::Text(format!("{}hunter2!h", "a ".repeat(8191))),
                1,
            );
            if between {
                write(&s, &b, false);
            }
            b.push_item(&a, &ChatItem::Text("unter2!xy and the rest".into()), 2);
            b.set_working(&a, false);
            write(&s, &b, false);
            write(&s, &b, true);
            let f = std::fs::read_to_string(s.path("a").unwrap()).unwrap();
            let _ = std::fs::remove_dir_all(dir);
            assert!(f.contains("and the rest"), "variant {n}");
            clean_of(&f, v).unwrap_or_else(|e| panic!("variant {n}: {e}"));
        }
    }

    /// The agent's words in the file, joined in order.
    fn joined_words(f: &str) -> String {
        let mut words = std::collections::BTreeMap::new();
        for line in f.lines() {
            if let Some((_, crate::transcript::Line::Entry(e, _))) =
                crate::transcript::decode_line(line)
            {
                if in_run(&e) {
                    words.insert(e.entry_id, e.text);
                }
            }
        }
        words.into_values().collect()
    }

    /// Property seed 2461: a kill loses the words between a value's first letters (written) and its last ones (after the take-up),
    /// and those letters, each under 4 bytes, make a part of the value where they meet.
    #[test]
    fn letters_that_meet_across_lost_words_are_masked() {
        let v = "Ab#Cd%AbCd";
        let (dir, s, b) = board("cross", v);
        let a = AgentId::new("a");
        b.push_item(&a, &ChatItem::Text("hello Ab".into()), 1);
        b.set_working(&a, false);
        write(&s, &b, false);
        b.set_working(&a, true);
        b.push_item(&a, &ChatItem::Text("#Cd%Ab".into()), 2);
        drop(b); // killed: those words are lost
        let b = ChatBoard::saving(Arc::clone(&s));
        assert!(b.seed_from_disk(&a, 3));
        b.push_item(&a, &ChatItem::Text("Cd there".into()), 4);
        b.set_working(&a, false);
        write(&s, &b, true);
        let f = std::fs::read_to_string(s.path("a").unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(dir);
        let words = joined_words(&f);
        assert!(words.contains("there"), "{words:?}");
        clean_of(&words, v).unwrap();
    }

    /// Performance: text dense with edges (the bridge's marks), with an 8 KiB value held, is written in near-linear time.
    #[test]
    fn text_dense_with_edges_is_written_quickly() {
        let v = format!("Q{}", "abcdefghij".repeat(800));
        let (dir, s, b) = board("dense", &v);
        let a = AgentId::new("a");
        for dense in ["[redacted]".repeat(1600), "[redacted] ".repeat(1480)] {
            let item = ToolItem {
                call_id: "c1".into(),
                tool: Some("sh".into()),
                status: "completed".into(),
                output: Some(dense),
                ..ToolItem::default()
            };
            b.push_item(&a, &ChatItem::Tool(item), 1);
            let start = std::time::Instant::now();
            write(&s, &b, true);
            let took = start.elapsed();
            assert!(took < std::time::Duration::from_secs(3), "{took:?}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// #1147: what followers are sent (the live stream and a new follower's snapshot) holds no piece of the node's own secret values,
/// and the agent's words are not delayed when nothing can hide one.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod live {
    use super::*;
    use crate::credentials::{Secret, SecretStore};
    use crate::transcript::Limits;
    use std::collections::BTreeMap;

    const SECRET: &str = "sk-LIVE-0123456789ABCDEFGHIJKLMNOPQRSTUV";
    /// The hold's deadline (`LIVE_HOLD_MS`, 300 ms), written out so these tests also build against a node without it.
    const DEADLINE: u64 = 300;

    fn board(tag: &str, secrets: &[&str], limits: Limits) -> (Scratch, Arc<Store>, ChatBoard) {
        let dir = Scratch::new(format!("agora-live-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (i, v) in secrets.iter().enumerate() {
            SecretStore::in_data(&dir)
                .set(&format!("S{i}"), &Secret::new(v).unwrap())
                .unwrap();
        }
        let store = Arc::new(Store::new(&dir, limits, Some(SecretStore::in_data(&dir))));
        let board = ChatBoard::saving(Arc::clone(&store));
        (dir, store, board)
    }

    /// One follower: its snapshot, then every entry sent to it.
    struct Follower {
        sub: ChatSubscription,
        got: Vec<ChatEntry>,
    }

    impl Follower {
        fn of(b: &ChatBoard, a: &AgentId) -> Self {
            let (snapshot, sub) = b.follow(a);
            Self { sub, got: snapshot }
        }

        fn drain(&mut self) -> &[ChatEntry] {
            self.got.extend(self.sub.try_iter());
            &self.got
        }

        /// The agent's words it holds, by id, joined.
        fn words(&mut self) -> String {
            let mut w: BTreeMap<u64, String> = BTreeMap::new();
            for e in self.drain() {
                if in_run(e) {
                    w.insert(e.entry_id, e.text.clone());
                }
            }
            w.into_values().collect()
        }
    }

    fn fields(e: &ChatEntry) -> Vec<&str> {
        let mut f = vec![e.text.as_str(), e.output.as_str(), e.path.as_str()];
        f.extend(e.params.values().map(String::as_str));
        f.extend(e.paths.iter().map(|p| p.path.as_str()));
        f.extend(e.plan_steps.iter().map(|s| s.text.as_str()));
        f
    }

    /// The shortest pieces of `v` of 4 bytes or more from each character: finding none of them finds no longer one.
    fn pieces_of(v: &str) -> Vec<&str> {
        let bounds: Vec<usize> = v.char_indices().map(|(i, _)| i).chain([v.len()]).collect();
        bounds
            .iter()
            .enumerate()
            .filter_map(|(x, &a)| {
                bounds[x + 1..]
                    .iter()
                    .find(|&&z| z - a >= 4)
                    .map(|&z| &v[a..z])
            })
            .collect()
    }

    /// A piece of `v` in any field of any version the follower got, or in its words joined.
    fn leak(f: &mut Follower, v: &str) -> Option<String> {
        let words = f.words();
        for p in pieces_of(v) {
            if let Some(e) = f
                .got
                .iter()
                .find(|e| fields(e).iter().any(|x| x.contains(p)))
            {
                return Some(format!("{p:?} in entry {}: {:?}", e.entry_id, fields(e)));
            }
            if words.contains(p) {
                return Some(format!("{p:?} in the joined words: {words:?}"));
            }
        }
        None
    }

    fn text(t: &str) -> ChatItem {
        ChatItem::Text(t.into())
    }

    /// Splits `s` at the given byte offsets.
    fn split<'a>(s: &'a str, at: &[usize]) -> Vec<&'a str> {
        let mut out = Vec::new();
        let mut from = 0;
        for &k in at.iter().chain([&s.len()]) {
            out.push(&s[from..k]);
            from = k;
        }
        out
    }

    /// A value streamed in pieces of 1 to 7 bytes inside a turn, with a follower from the start and one that joins in its middle.
    #[test]
    fn a_value_streamed_in_pieces_never_reaches_a_follower() {
        for cuts in [
            vec![1, 2, 3],
            vec![3, 4, 5, 20, 21],
            vec![7, 14, 21, 28, 35],
            (1..SECRET.len()).collect::<Vec<_>>(),
        ] {
            let (_d, _s, b) = board("pieces", &[SECRET], Limits::default());
            let a = AgentId::new("a");
            b.set_working(&a, true);
            let mut first = Follower::of(&b, &a);
            b.push_item(&a, &text("the key is "), 10);
            let mut late = None;
            let parts = split(SECRET, &cuts);
            for (i, p) in parts.iter().enumerate() {
                b.push_item(&a, &text(p), 10 + i as u64);
                if i == parts.len() / 2 {
                    late = Some(Follower::of(&b, &a));
                }
            }
            b.push_item(&a, &text(" and that is all."), 100);
            b.set_working(&a, false);
            let mut late = late.unwrap();
            for f in [&mut first, &mut late] {
                assert_eq!(leak(f, SECRET), None, "split at {cuts:?}");
                assert!(f.words().ends_with(" and that is all."), "{:?}", f.words());
            }
            assert!(first.words().contains(REDACTED_MARK));
        }
    }

    const REDACTED_MARK: &str = "<redacted>";

    /// The words go before a tool call, at the turn's end and at the hold's deadline while a value is half said: what was sent of it
    /// is replaced at that end (an edge), and the rest when it comes; and ids never go back on the stream.
    #[test]
    fn a_value_cut_by_a_tool_call_a_turns_end_or_the_deadline_never_reaches_a_follower() {
        for (how, k) in [
            ("tool", 9),
            ("turn", 12),
            ("deadline", 20),
            ("tool", 4),
            ("deadline", 5),
        ] {
            let (_d, _s, b) = board("forced", &[SECRET], Limits::default());
            let a = AgentId::new("a");
            b.set_working(&a, true);
            let mut f = Follower::of(&b, &a);
            b.push_item(&a, &text(&format!("say {}", &SECRET[..k])), 1_000);
            match how {
                "tool" => b.push_item(
                    &a,
                    &ChatItem::Tool(ToolItem {
                        call_id: "c1".into(),
                        tool: Some("sh".into()),
                        status: "in_progress".into(),
                        ..ToolItem::default()
                    }),
                    1_001,
                ),
                "turn" => {
                    b.set_working(&a, false);
                    b.set_working(&a, true);
                }
                _ => {
                    b.flush_due(1_000 + DEADLINE - 1);
                    assert_eq!(
                        f.words(),
                        "",
                        "{how} {k}: the end is part of the value: it waits"
                    );
                    b.flush_due(1_000 + DEADLINE);
                }
            }
            // Whatever made them go, the words are out now.
            assert!(f.words().starts_with("say "), "{how} {k}: {:?}", f.words());
            b.push_item(&a, &text(&format!("{} done", &SECRET[k..])), 2_000);
            b.set_working(&a, false);
            assert_eq!(leak(&mut f, SECRET), None, "{how} at {k}");
            assert!(f.words().ends_with(" done"));
            let mut high = 0;
            let mut seen = BTreeSet::new();
            for e in f.drain() {
                assert!(
                    e.entry_id > high || seen.contains(&e.entry_id),
                    "{how}: id {} after {high}",
                    e.entry_id
                );
                high = high.max(e.entry_id);
                seen.insert(e.entry_id);
            }
        }
    }

    /// A text over 16 KiB that the node cuts inside a value, the next piece going on with it; then a stop, a take-up by a new node
    /// in the middle of another value, and a follower of the new node.
    #[test]
    fn a_value_on_a_16_kib_cut_or_across_a_take_up_never_reaches_a_follower() {
        let (dir, store, b) = board("cut", &[SECRET], Limits::default());
        let a = AgentId::new("a");
        b.set_working(&a, true);
        let mut f = Follower::of(&b, &a);
        let pre = "w".repeat(MAX_ENTRY_BYTES - 10);
        b.push_item(&a, &text(&format!("{pre}{}", &SECRET[..25])), 1);
        b.push_item(&a, &text(&format!("{} next ", &SECRET[25..])), 2);
        b.push_item(&a, &text(&format!("then {}", &SECRET[..14])), 3);
        assert_eq!(leak(&mut f, SECRET), None);
        // The node stops (its flush writes all), and the next one takes the agent up and hears the rest.
        for batch in b.take_unsaved() {
            store.write(&batch).unwrap();
        }
        drop(b);
        let b = ChatBoard::saving(Arc::new(Store::new(
            &dir,
            Limits::default(),
            Some(SecretStore::in_data(&dir)),
        )));
        b.seed_from_disk(&a, 10);
        b.set_working(&a, true);
        let mut g = Follower::of(&b, &a);
        b.push_item(&a, &text(&format!("{} end", &SECRET[14..])), 11);
        b.set_working(&a, false);
        assert_eq!(leak(&mut g, SECRET), None);
        assert!(g.words().ends_with(" end"));
        let mut late = Follower::of(&b, &a);
        assert_eq!(leak(&mut late, SECRET), None);
    }

    /// Everything else a follower is sent is redacted too: a tool call's output, arguments and text in every version, a notice's
    /// parameters, a plan step, a permission label and the person's own prompt; also with no history kept on disk.
    #[test]
    fn every_entry_a_follower_is_sent_is_redacted_also_with_no_history_kept() {
        for limits in [
            Limits::default(),
            Limits {
                max_bytes: 0,
                days: 0,
            },
        ] {
            let (_d, _s, b) = board("fields", &[SECRET], limits);
            let a = AgentId::new("a");
            let mut f = Follower::of(&b, &a);
            for (i, out) in [&SECRET[..10], &SECRET[..30], SECRET].iter().enumerate() {
                b.push_item(
                    &a,
                    &ChatItem::Tool(ToolItem {
                        call_id: "c1".into(),
                        tool: Some("sh".into()),
                        // Arguments that grow as the call is streamed: a version not final ends where it was cut.
                        arguments_json: Some(if i == 2 {
                            format!("{{\"cmd\":\"echo {out}\"}}")
                        } else {
                            format!("{{\"cmd\":\"echo {out}")
                        }),
                        status: if i == 2 { "completed" } else { "in_progress" }.into(),
                        output: Some(format!("printed {out}")),
                        ..ToolItem::default()
                    }),
                    1_000 * i as u64,
                );
            }
            b.push_item(
                &a,
                &ChatItem::Notice {
                    code: "adapter.turn_failed".into(),
                    params: vec![("stderr_tail".into(), format!("…{}", &SECRET[6..]))],
                },
                5_000,
            );
            b.push_item(
                &a,
                &ChatItem::PlanSteps(vec![PlanItem {
                    text: format!("use {SECRET}"),
                    ..PlanItem::default()
                }]),
                5_001,
            );
            b.push_permission(&a, "ap-1", &format!("run with {SECRET}"), 5_002);
            b.push_user(&a, format!("my key is {SECRET}"), 5_003);
            b.flush_due(1_000_000);
            assert_eq!(leak(&mut f, SECRET), None, "{limits:?}");
            let mut late = Follower::of(&b, &a);
            assert_eq!(leak(&mut late, SECRET), None, "{limits:?}");
            assert!(b
                .snapshot(&a)
                .iter()
                .all(|e| fields(e).iter().all(|x| !x.contains(&SECRET[..12]))));
        }
    }

    /// ADR-0022: with no secret value held, every word reaches a follower at once, as it is; with one held, words whose end cannot
    /// be part of it are not delayed either, and only an end that is part of it (4 bytes or more) waits.
    #[test]
    fn words_reach_a_follower_at_once_unless_their_end_is_part_of_a_secret() {
        let (_d, _s, none) = board("none", &[], Limits::default());
        let memory = ChatBoard::new();
        let (_d2, _s2, held) = board("held", &[SECRET], Limits::default());
        let a = AgentId::new("a");
        for b in [&none, &memory, &held] {
            b.set_working(&a, true);
            let (_, sub) = b.follow(&a);
            for w in [
                "Let me look ",
                "at the file",
                ". It says sk",
                "-L and more.",
            ] {
                b.push_item(&a, &text(w), 1);
                let e = sub.try_recv().expect("sent at once");
                assert_eq!(e.text, w);
            }
        }
        held.set_working(&a, true);
        let (_, sub) = held.follow(&a);
        held.push_item(&a, &text("the key: sk-LIVE"), 1);
        assert!(
            sub.try_recv().is_err(),
            "an end that is part of the value waits"
        );
        held.push_item(&a, &text(" was wrong"), 2);
        assert_eq!(sub.try_recv().unwrap().text, "the key: sk-LIVE");
        assert_eq!(sub.try_recv().unwrap().text, " was wrong");
    }

    /// Letters only a value holds (upper case), never the words around it (lower case).
    fn value(seed: u64, len: usize) -> String {
        let mut x = seed | 1;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                char::from(b'A' + (x % 26) as u8)
            })
            .collect()
    }

    /// A value of 2 KiB streamed a byte at a time fills the ring (500 entries) before it is whole: the words held at its front go,
    /// their end an edge, so the ring stays bounded, and no piece of the value reaches a follower.
    #[test]
    fn words_held_at_the_rings_bound_go_with_the_value_replaced() {
        let v = value(7, 2048);
        let (_d, _s, b) = board("ring", &[&v], Limits::default());
        let a = AgentId::new("a");
        b.set_working(&a, true);
        let mut f = Follower::of(&b, &a);
        b.push_item(&a, &text("start "), 1);
        for c in v.chars() {
            b.push_item(&a, &text(&c.to_string()), 1);
            f.drain();
        }
        assert!(f.got.len() > 400, "the words at the ring's front went");
        assert!(b.snapshot(&a).len() <= MAX_ENTRIES);
        b.push_item(&a, &text(" end"), 2);
        b.set_working(&a, false);
        assert_eq!(leak(&mut f, &v), None);
        assert!(f.words().starts_with("start "));
        assert!(f.words().ends_with(" end"));
        let late = b.snapshot(&a);
        assert!(late.len() <= MAX_ENTRIES);
        assert!(late
            .iter()
            .all(|e| !e.text.chars().any(|c| c.is_ascii_uppercase())));
    }

    /// A value over 16 KiB (one the node passes from its environment) has no automaton: the words within its length of the stream's
    /// end wait, so it is whole before any of it goes, and it is replaced whole.
    #[test]
    fn a_value_over_16_kib_waits_until_it_is_whole() {
        let name = format!("AGORA_TEST_LIVE_LONG_{}", std::process::id());
        let v = value(11, 20_000);
        std::env::set_var(&name, &v);
        let dir = Scratch::new(format!("agora-live-long-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store =
            Arc::new(Store::new(&dir, Limits::default(), None).with_env_secrets([name.as_str()]));
        std::env::remove_var(&name);
        let b = ChatBoard::saving(store);
        let a = AgentId::new("a");
        b.set_working(&a, true);
        let mut f = Follower::of(&b, &a);
        b.push_item(&a, &text("the key "), 1);
        for chunk in v.as_bytes().chunks(4096) {
            b.push_item(&a, &text(std::str::from_utf8(chunk).unwrap()), 1);
        }
        b.push_item(&a, &text(" ok"), 1);
        assert_eq!(
            f.words(),
            "the key ",
            "within the value's length of the end: waits"
        );
        b.set_working(&a, false);
        assert!(f.words().ends_with(" ok"));
        assert!(f
            .got
            .iter()
            .all(|e| !e.text.chars().any(|c| c.is_ascii_uppercase())));
    }

    /// Audit of #1157: words shown before a value was added to the store (with another value held, or with none) are redacted again
    /// in every later snapshot, also when the value lies across two of them; only masks are added.
    #[test]
    fn a_value_added_after_words_were_shown_is_out_of_every_later_snapshot() {
        let added = "ADDED-VALUE-0123456789-XYZ";
        for held in [vec![SECRET], vec![]] {
            let (dir, store, b) = board("added", &held, Limits::default());
            let a = AgentId::new("a");
            b.push_item(&a, &text(&format!("first {added} then ")), 1);
            b.push_item(&a, &text(&format!("split {}", &added[..10])), 2);
            b.push_item(&a, &text(&format!("{} end", &added[10..])), 3);
            assert!(
                b.snapshot(&a).iter().any(|e| e.text.contains(added)),
                "shown before it was a secret"
            );
            SecretStore::in_data(&dir)
                .set("ADDED", &Secret::new(added).unwrap())
                .unwrap();
            // The node's tick (or the writer) reads the values again.
            store.refresh_if_older(std::time::Duration::ZERO);
            let mut late = Follower::of(&b, &a);
            assert_eq!(leak(&mut late, added), None, "{held:?}");
            assert!(late.words().starts_with("first <redacted> then "));
            assert!(b.snapshot(&a).iter().all(|e| !e.text.contains(&added[..8])));
        }
    }

    /// Audit of #1157, round 2: a value whose start left the ring before the value was added to the store: the ring's first word
    /// holds only its tail, and a later snapshot still masks it (the start of that word is an edge).
    #[test]
    fn a_value_whose_start_left_the_ring_is_masked_once_it_is_added() {
        let added = "ADDED-KEY-0123456789-9876";
        let (dir, store, b) = board("evicted", &[SECRET], Limits::default());
        let a = AgentId::new("a");
        b.push_item(&a, &text(&format!("the key is {}", &added[..12])), 1);
        for _ in 0..MAX_ENTRIES {
            b.output_dropped(&a, 7, 1);
        }
        b.push_item(&a, &text(&format!("{} ok", &added[12..])), 2);
        assert!(
            b.snapshot(&a)
                .iter()
                .all(|e| !e.text.starts_with("the key")),
            "the start left the ring"
        );
        SecretStore::in_data(&dir)
            .set("ADDED", &Secret::new(added).unwrap())
            .unwrap();
        store.refresh_if_older(std::time::Duration::ZERO);
        let mut late = Follower::of(&b, &a);
        assert_eq!(leak(&mut late, added), None);
        assert_eq!(late.words(), "<redacted> ok");
    }

    /// A follower's snapshot never holds the words still held, and gets them on its stream once they go.
    #[test]
    fn a_snapshot_leaves_out_the_words_held_and_the_stream_brings_them() {
        let (_d, _s, b) = board("snap", &[SECRET], Limits::default());
        let a = AgentId::new("a");
        b.set_working(&a, true);
        b.push_item(&a, &text("before "), 1);
        b.push_item(&a, &text(&SECRET[..20]), 2);
        let (snap, sub) = b.follow(&a);
        assert_eq!(
            snap.iter().map(|e| e.text.as_str()).collect::<String>(),
            "before "
        );
        b.set_working(&a, false);
        let e = sub.try_recv().unwrap();
        assert_eq!(e.text, REDACTED_MARK);
        assert!(b
            .snapshot(&a)
            .iter()
            .all(|e| !e.text.contains(&SECRET[..8])));
    }

    /// ADR-0111: a value an adapter cuts in the middle of one of an item's strings (letters only, so no number the file holds
    /// matches a piece of it by chance).
    const CUT_VALUE: &str = "sk-CUTS-qwertyuiopASDFGHJKLzxcvbnmPOIUYT";

    /// `whole` with 6 bytes taken out of the middle of [`CUT_VALUE`] in it, and where they were.
    fn cut_value(whole: &str) -> (String, usize) {
        let at = whole.find(CUT_VALUE).unwrap() + CUT_VALUE.len() / 2 - 3;
        (format!("{}{}", &whole[..at], &whole[at + 6..]), at)
    }

    /// Each string of each item an adapter may report a cut in, as the adapter sends it once cut, with that cut.
    fn cut_items() -> Vec<(&'static str, ChatItem, ReportedCut)> {
        let whole = format!("the key is {CUT_VALUE} and more words");
        let (kept, at) = cut_value(&whole);
        let rc = |field| ReportedCut { field, at };
        let tool = |t: ToolItem| {
            ChatItem::Tool(ToolItem {
                call_id: "c1".into(),
                status: "completed".into(),
                ..t
            })
        };
        let k = || kept.clone();
        vec![
            ("text", ChatItem::Text(k()), rc(CutField::Text)),
            ("thought", ChatItem::Thought(k()), rc(CutField::Text)),
            (
                "output",
                tool(ToolItem {
                    tool: Some("sh".into()),
                    output: Some(k()),
                    ..ToolItem::default()
                }),
                rc(CutField::Output),
            ),
            (
                "arguments",
                tool(ToolItem {
                    tool: Some("sh".into()),
                    arguments_json: Some(k()),
                    ..ToolItem::default()
                }),
                rc(CutField::Arguments),
            ),
            (
                "tool",
                tool(ToolItem {
                    tool: Some(k()),
                    ..ToolItem::default()
                }),
                rc(CutField::Tool),
            ),
            (
                "path",
                tool(ToolItem {
                    tool: Some("sh".into()),
                    locations: Some(vec![("a.rs".into(), 1), (k(), 2)]),
                    ..ToolItem::default()
                }),
                rc(CutField::Path(1)),
            ),
            (
                "step",
                ChatItem::PlanSteps(vec![
                    PlanItem {
                        text: "first".into(),
                        ..PlanItem::default()
                    },
                    PlanItem {
                        text: k(),
                        ..PlanItem::default()
                    },
                ]),
                rc(CutField::Step(1)),
            ),
            (
                "planline",
                ChatItem::Plan(vec!["first".into(), k()]),
                rc(CutField::Step(1)),
            ),
            (
                "callargs",
                ChatItem::ToolCall {
                    tool: "sh".into(),
                    arguments_json: k(),
                },
                rc(CutField::Arguments),
            ),
            (
                "callname",
                ChatItem::ToolCall {
                    tool: k(),
                    arguments_json: "{}".into(),
                },
                rc(CutField::Tool),
            ),
            (
                "diff",
                ChatItem::Diff {
                    path: "a.rs".into(),
                    unified_diff: k(),
                },
                rc(CutField::Text),
            ),
            (
                "diffpath",
                ChatItem::Diff {
                    path: k(),
                    unified_diff: "+x".into(),
                },
                rc(CutField::DiffPath),
            ),
            (
                "notice",
                ChatItem::Notice {
                    code: "adapter.turn_failed".into(),
                    params: vec![("detail".into(), k())],
                },
                rc(CutField::Param("detail".into())),
            ),
        ]
    }

    /// A piece of `v` (4 bytes or more) in any field of the entries the file holds, or in a call's tool name and arguments.
    fn saved_leak(store: &Store, agent: &str, v: &str) -> Option<String> {
        for (e, side) in store.read(agent).entries {
            let mut f = fields(&e);
            if let Some((tool, args)) = &side.tool {
                f.extend([tool.as_str(), args.as_str()]);
            }
            for p in pieces_of(v) {
                if let Some(x) = f.iter().find(|x| x.contains(p)) {
                    return Some(format!("{p:?} in entry {}: {x:?}", e.entry_id));
                }
            }
        }
        None
    }

    /// ADR-0111: an adapter cuts a held value in the middle of each kind of string it sends and reports the cut: neither a follower
    /// nor the file holds a piece of it (4 bytes or more). The same cut not reported leaves pieces in both: the residual of an
    /// adapter without `chat.cuts` (and of one that declared it but did not report), which this test documents.
    #[test]
    fn a_value_an_adapter_cut_and_reported_never_reaches_a_follower_or_the_file() {
        for (name, item, cut) in cut_items() {
            for report in [true, false] {
                let (_d, store, b) = board(
                    &format!("adr0111-{name}-{report}"),
                    &[CUT_VALUE],
                    Limits::default(),
                );
                let a = AgentId::new("a");
                let mut f = Follower::of(&b, &a);
                let cuts = if report {
                    std::slice::from_ref(&cut)
                } else {
                    &[]
                };
                b.push_item_cut(&a, &item, cuts, 1);
                for batch in b.take_unsaved() {
                    store.write(&batch).unwrap();
                }
                let (live, file) = (leak(&mut f, CUT_VALUE), saved_leak(&store, "a", CUT_VALUE));
                if report {
                    assert_eq!((&live, &file), (&None, &None), "{name}");
                    // A window that follows only now gets a snapshot redacted again from the places kept beside the ring.
                    let mut late = Follower::of(&b, &a);
                    assert_eq!(leak(&mut late, CUT_VALUE), None, "{name}: snapshot");
                } else {
                    assert!(
                        live.is_some() && file.is_some(),
                        "{name}: an unreported cut leaves a piece ({live:?}, {file:?})"
                    );
                }
            }
        }
    }

    /// ADR-0111: a cut reported on an update of a running call (how an adapter mostly sends output): the update's places replace
    /// the earlier version's, in the live stream, a late snapshot and the file.
    #[test]
    fn a_cut_reported_on_an_update_of_a_call_is_kept_with_that_version() {
        let (_d, store, b) = board("adr0111-update", &[CUT_VALUE], Limits::default());
        let a = AgentId::new("a");
        let mut f = Follower::of(&b, &a);
        let call = |status: &str, output: Option<String>| {
            ChatItem::Tool(ToolItem {
                call_id: "c1".into(),
                tool: Some("sh".into()),
                status: status.into(),
                output,
                ..ToolItem::default()
            })
        };
        b.push_item(&a, &call("in_progress", Some("starting".into())), 1);
        for batch in b.take_unsaved() {
            store.write(&batch).unwrap();
        }
        let (kept, at) = cut_value(&format!("the key is {CUT_VALUE} and more words"));
        let cut = ReportedCut {
            field: CutField::Output,
            at,
        };
        b.push_item_cut(&a, &call("completed", Some(kept)), &[cut], 2);
        for batch in b.take_unsaved() {
            store.write(&batch).unwrap();
        }
        assert_eq!(leak(&mut f, CUT_VALUE), None);
        assert_eq!(saved_leak(&store, "a", CUT_VALUE), None);
        let mut late = Follower::of(&b, &a);
        assert_eq!(leak(&mut late, CUT_VALUE), None);
        assert!(late
            .drain()
            .iter()
            .any(|e| e.output.ends_with("more words")));
    }

    /// ADR-0111: a reported cut in the agent's words is a place in their stream too: the next piece, which goes on with the value,
    /// starts at no edge of its own, but the cut before it is one.
    #[test]
    fn a_reported_cut_in_the_agents_words_is_an_edge_of_their_stream() {
        let (_d, store, b) = board("adr0111-stream", &[CUT_VALUE], Limits::default());
        let a = AgentId::new("a");
        b.set_working(&a, true);
        let mut f = Follower::of(&b, &a);
        // The adapter dropped 6 bytes inside the value at the end of one piece; the next piece goes on with the rest.
        let head = format!("say {}", &CUT_VALUE[..12]);
        let cut = ReportedCut {
            field: CutField::Text,
            at: head.len(),
        };
        b.push_item_cut(&a, &ChatItem::Text(head.clone()), &[cut], 1);
        b.push_item(&a, &ChatItem::Text(format!("{} done", &CUT_VALUE[18..])), 2);
        b.set_working(&a, false);
        for batch in b.take_unsaved() {
            store.write(&batch).unwrap();
        }
        assert_eq!(leak(&mut f, CUT_VALUE), None);
        assert_eq!(saved_leak(&store, "a", CUT_VALUE), None);
        assert!(f.words().ends_with(" done"), "{:?}", f.words());
    }

    /// ADR-0111: where a reported place lands through the node's own cleaning and cuts: it moves with what cleaning removes before
    /// it, one in a dropped middle is gone, one at the very end is kept (the node's own is not), and a place reported alone does
    /// not make the text count as cut by the node.
    #[test]
    fn reported_places_move_through_cleaning_and_the_nodes_cuts() {
        let esc = "\u{1b}[31m";
        let text = format!("ab{esc}cd{esc}ef");
        let at = 2 + esc.len() + 2;
        let (out, node_cut, places) = tidy_cuts_at(&text, 100, Style::Prose, &[at, 0, text.len()]);
        assert_eq!((out.as_str(), node_cut), ("abcdef", false));
        assert_eq!(places, [0, 4, 6]);
        // Without a report the result is the node's alone, as before.
        assert_eq!(
            tidy_cuts_at(&text, 100, Style::Prose, &[]),
            tidy_cuts(&text, 100, Style::Prose)
        );
        assert_eq!(tidy_cuts(&text, 100, Style::Prose).2, Vec::<usize>::new());
        // The node keeps 4 + 4 of 20 bytes: a place in the dropped middle is gone, one in the kept tail moves with it.
        let long = "abcdefghijklmnopqrst";
        let (out, node_cut, places) = tidy_cuts_at(long, 8, Style::Prose, &[2, 10, 18]);
        assert_eq!((out.as_str(), node_cut), ("abcdqrst", true));
        assert_eq!(places, [2, 4, 6]);
        // A place inside a character (never from the host, which checks) is left out rather than cut through.
        let (out, _, places) = tidy_cuts_at("aé", 100, Style::Prose, &[2]);
        assert_eq!((out.as_str(), places), ("aé", Vec::new()));
    }

    /// ADR-0111 (review of #1187): a place reported inside an escape sequence, or between `\r` and `\n`, never splits the cleaning:
    /// a value the escape sat in is whole once cleaned, and is replaced whole, exactly as without the place. (Cleaning apart at the
    /// place left `31m` in the text, so the value's second half stood away from every edge.)
    #[test]
    fn a_place_inside_an_escape_sequence_masks_no_less_than_none() {
        let half = CUT_VALUE.len() / 2;
        for (tag, mid) in [
            ("esc", "\u{1b}[31m"),
            ("osc", "\u{1b}]0;t\u{7}"),
            ("crlf", ""),
        ] {
            let (out, at) = if mid.is_empty() {
                // The place between `\r` and `\n`, the value after them.
                let out = format!("the key is\r\n{CUT_VALUE} and more words");
                let at = out.find('\n').unwrap();
                (out, at)
            } else {
                let out = format!(
                    "the key is {}{mid}{} and more words",
                    &CUT_VALUE[..half],
                    &CUT_VALUE[half..]
                );
                // Just after the sequence's first two characters.
                let at = out.find('\u{1b}').unwrap() + 2;
                (out, at)
            };
            let mut outputs = Vec::new();
            for report in [false, true] {
                let (_d, store, b) = board(
                    &format!("adr0111-inside-{tag}-{report}"),
                    &[CUT_VALUE],
                    Limits::default(),
                );
                let a = AgentId::new("a");
                let mut f = Follower::of(&b, &a);
                let item = ChatItem::Tool(ToolItem {
                    call_id: "c1".into(),
                    tool: Some("sh".into()),
                    status: "completed".into(),
                    output: Some(out.clone()),
                    ..ToolItem::default()
                });
                let cut = ReportedCut {
                    field: CutField::Output,
                    at,
                };
                let cuts = if report {
                    std::slice::from_ref(&cut)
                } else {
                    &[]
                };
                b.push_item_cut(&a, &item, cuts, 1);
                for batch in b.take_unsaved() {
                    store.write(&batch).unwrap();
                }
                assert_eq!(leak(&mut f, CUT_VALUE), None, "{tag} {report}");
                assert_eq!(saved_leak(&store, "a", CUT_VALUE), None, "{tag} {report}");
                outputs.push(store.read("a").entries[0].0.output.clone());
            }
            assert_eq!(
                outputs[0], outputs[1],
                "{tag}: the place changed what is kept"
            );
        }
        // Where such places land: where the sequence was, and before the line break `\r\n` makes.
        let (out, at) = strip_core_at("ab\u{1b}[31mcd", Style::Prose, &[4, 6]);
        assert_eq!((out.as_str(), at), ("abcd", vec![2, 2]));
        let (out, at) = strip_core_at("a\r\nb", Style::Prose, &[2, 4]);
        assert_eq!((out.as_str(), at), ("a\nb", vec![1, 3]));
    }

    /// ADR-0111: places that never come from the host (past the end, inside a character, an index past the list) go straight to the
    /// board: nothing panics and every item is kept as without them.
    #[test]
    fn hostile_places_on_the_board_change_nothing_and_never_panic() {
        for (name, item, _) in cut_items() {
            let hostile: Vec<ReportedCut> = [
                CutField::Text,
                CutField::Tool,
                CutField::Arguments,
                CutField::Output,
                CutField::Path(usize::MAX),
                CutField::Step(usize::MAX),
                CutField::Step(1),
                CutField::DiffPath,
                CutField::Param("detail".into()),
            ]
            .into_iter()
            .flat_map(|field| {
                [usize::MAX, MAX_ENTRY_BYTES + 1, 1_000_000].map(|at| ReportedCut {
                    field: field.clone(),
                    at,
                })
            })
            .collect();
            let a = AgentId::new("a");
            let (_d, _s, plain) = board(
                &format!("adr0111-plain-{name}"),
                &[CUT_VALUE],
                Limits::default(),
            );
            plain.push_item(&a, &item, 1);
            let (_d, store, b) = board(
                &format!("adr0111-hostile-{name}"),
                &[CUT_VALUE],
                Limits::default(),
            );
            b.push_item_cut(&a, &item, &hostile, 1);
            for batch in b.take_unsaved() {
                store.write(&batch).unwrap();
            }
            let shown = |b: &ChatBoard| -> Vec<Vec<String>> {
                b.snapshot(&a)
                    .iter()
                    .map(|e| fields(e).into_iter().map(str::to_string).collect())
                    .collect()
            };
            assert_eq!(shown(&b), shown(&plain), "{name}");
        }
    }

    /// ADR-0111: a resumed session's replay keeps its reported places.
    #[test]
    fn a_replayed_item_keeps_its_reported_places() {
        let (_d, store, b) = board("adr0111-replay", &[CUT_VALUE], Limits::default());
        let a = AgentId::new("a");
        let (_, item, cut) = cut_items()
            .into_iter()
            .find(|(n, _, _)| *n == "output")
            .unwrap();
        assert!(b.replayed(&a, &[(item, vec![cut])], 1));
        for batch in b.take_unsaved() {
            store.write(&batch).unwrap();
        }
        let mut late = Follower::of(&b, &a);
        assert_eq!(leak(&mut late, CUT_VALUE), None);
        assert_eq!(saved_leak(&store, "a", CUT_VALUE), None);
    }

    /// ADR-0111 (review of #1187): places in a plan of very many steps cost one pass, however many there are.
    #[test]
    #[ignore = "a measurement (ADR-0111): cargo test -p agora-node --lib -- --ignored adr0111_many_steps"]
    fn adr0111_many_steps() {
        let lines = vec![String::new(); 1_400_000];
        let cuts: Vec<ReportedCut> = (0..64)
            .map(|k| ReportedCut {
                field: CutField::Step(lines.len() - 1 - k),
                at: 0,
            })
            .collect();
        let b = ChatBoard::new();
        let a = AgentId::new("a");
        let item = ChatItem::Plan(lines);
        let start = std::time::Instant::now();
        b.push_item_cut(&a, &item, &cuts, 1);
        crate::log_line!("plan of 1.4M steps, 64 places: {:?}", start.elapsed());
        let start = std::time::Instant::now();
        b.push_item(&a, &item, 2);
        crate::log_line!("the same without places: {:?}", start.elapsed());
    }

    /// ADR-0111 (ADR-0022): the cost of reported places on the chat path: a 128 KiB tool output cleaned and capped with none and with
    /// 64, and a board taking the item and writing it with the value held.
    #[test]
    #[ignore = "a measurement (ADR-0111): cargo test -p agora-node --lib -- --ignored adr0111_perf"]
    fn adr0111_perf() {
        let raw: String = (0..1600)
            .map(|i| format!("line {i} \u{1b}[32mok\u{1b}[0m words\n"))
            .collect::<String>()
            .chars()
            .take(64 * 1024)
            .collect();
        // Twice that: over the node's first bound (`PRE_BOUND`), so its own seam is split and cleaned apart too.
        let raw = raw.repeat(2);
        let none: Vec<usize> = Vec::new();
        let many: Vec<usize> = (1..=64)
            .map(|i| i * raw.len() / 65)
            .filter(|&i| raw.is_char_boundary(i))
            .collect();
        for (label, cuts) in [("0 places", &none), ("64 places", &many)] {
            let n = 2_000u32;
            let start = std::time::Instant::now();
            for _ in 0..n {
                std::hint::black_box(tidy_cuts_at(
                    std::hint::black_box(&raw),
                    MAX_OUTPUT_BYTES,
                    Style::Prose,
                    cuts,
                ));
            }
            crate::log_line!(
                "tidy 128 KiB output, {label}: {:?} each",
                start.elapsed() / n
            );
        }
        for (label, cuts) in [("0 places", &none), ("64 places", &many)] {
            let (_d, store, b) = board(
                &format!("adr0111-perf-{}", cuts.len()),
                &[CUT_VALUE],
                Limits::default(),
            );
            let a = AgentId::new("a");
            let reported: Vec<ReportedCut> = cuts
                .iter()
                .map(|&at| ReportedCut {
                    field: CutField::Output,
                    at,
                })
                .collect();
            let n = 500u32;
            let start = std::time::Instant::now();
            for i in 0..n {
                let item = ChatItem::Tool(ToolItem {
                    call_id: format!("c{i}"),
                    tool: Some("sh".into()),
                    status: "completed".into(),
                    output: Some(raw.clone()),
                    ..ToolItem::default()
                });
                b.push_item_cut(&a, &item, &reported, u64::from(i));
                for batch in b.take_unsaved() {
                    store.write(&batch).unwrap();
                }
            }
            crate::log_line!(
                "push + redact + write, {label}: {:?} each",
                start.elapsed() / n
            );
        }
    }
}

/// t-12009 (agent-249's S1): the file plans the ring keeps are the newest [`MAX_FILE_PLANS`], and the list of them agrees with the
/// ring whatever took an older one out (the ring's own cap here).
#[test]
fn file_plans_stay_the_newest_few_and_agree_with_the_ring() {
    use agora_adapters::transcript::{position, Piece, Said};
    let b = ChatBoard::new();
    let a = AgentId::new("agent-plans");
    let plan = |at: u64, text: &str| Piece {
        id: position(1, at).unwrap_or_default(),
        at_ms: None,
        said: Said::Agent(ChatItem::PlanSteps(vec![PlanItem {
            text: text.into(),
            status: "pending".into(),
            priority: String::new(),
        }])),
    };
    let step = |at: u64| Piece {
        id: position(1, at).unwrap_or_default(),
        at_ms: None,
        said: Said::Agent(ChatItem::Tool(ToolItem {
            call_id: format!("call-{at}"),
            tool: Some("Read".into()),
            status: "completed".into(),
            ..ToolItem::default()
        })),
    };
    let plans_in_ring = |b: &ChatBoard| -> Vec<u64> {
        b.snapshot(&a)
            .into_iter()
            .filter(|e| e.kind == ChatKind::Plan as i32)
            .map(|e| e.entry_id)
            .collect()
    };
    let mut at = 0;
    for i in 0..12 {
        b.push_piece(&a, &plan(at, &format!("plan {i}")), 1);
        at += 100;
    }
    assert_eq!(plans_in_ring(&b).len(), MAX_FILE_PLANS);
    let listed: Vec<u64> = b.lock()[&a].file_plans.iter().copied().collect();
    assert_eq!(listed, plans_in_ring(&b));
    // The ring's own cap takes the plans out with the oldest entries: the list forgets them too.
    for _ in 0..MAX_ENTRIES {
        b.push_piece(&a, &step(at), 1);
        at += 100;
    }
    assert!(plans_in_ring(&b).is_empty());
    let listed = b.lock()[&a].file_plans.len();
    assert_eq!(listed, 0);
    // New plans fill it again, and the list and the ring agree.
    for i in 0..10 {
        b.push_piece(&a, &plan(at, &format!("new {i}")), 1);
        at += 100;
    }
    assert_eq!(plans_in_ring(&b).len(), MAX_FILE_PLANS);
    let listed: Vec<u64> = b.lock()[&a].file_plans.iter().copied().collect();
    assert_eq!(listed, plans_in_ring(&b));
}

/// t-12009 (agent-249's S1): the cap takes out only a plan. An id in the list of file plans whose place now holds another entry (a
/// replaced file gives a piece an old plan's place) leaves the list, and that entry stays.
#[test]
fn the_file_plan_cap_takes_out_only_a_plan() {
    use agora_adapters::transcript::{position, Piece, Said};
    let b = ChatBoard::new();
    let a = AgentId::new("agent-plans-guard");
    let piece = |at: u64, item: ChatItem| Piece {
        id: position(1, at).unwrap_or_default(),
        at_ms: None,
        said: Said::Agent(item),
    };
    let plan = |text: &str| {
        ChatItem::PlanSteps(vec![PlanItem {
            text: text.into(),
            status: "pending".into(),
            priority: String::new(),
        }])
    };
    b.push_piece(&a, &piece(0, ChatItem::Text("kept words".into())), 1);
    let words = b.snapshot(&a)[0].entry_id;
    if let Some(t) = b.lock().get_mut(&a) {
        t.file_plans.push_back(words);
    }
    for i in 0..MAX_FILE_PLANS {
        b.push_piece(
            &a,
            &piece(100 * (i as u64 + 1), plan(&format!("plan {i}"))),
            1,
        );
    }
    let shown = b.snapshot(&a);
    assert!(shown
        .iter()
        .any(|e| e.entry_id == words && e.text == "kept words"));
    assert_eq!(
        shown
            .iter()
            .filter(|e| e.kind == ChatKind::Plan as i32)
            .count(),
        MAX_FILE_PLANS
    );
    let listed: Vec<u64> = b.lock()[&a].file_plans.iter().copied().collect();
    assert!(!listed.contains(&words));
}
