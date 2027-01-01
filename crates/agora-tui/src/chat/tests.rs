#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use agora_protocol::v1::{ErrorInfo, PlanStep, SessionOption};

fn t(id: &str, args: &[(&str, Arg)]) -> String {
    let a: Vec<String> = args
        .iter()
        .map(|(k, v)| match v {
            Arg::Str(s) => format!("{k}={s}"),
            Arg::Num(n) => format!("{k}={n}"),
        })
        .collect();
    if a.is_empty() {
        id.to_string()
    } else {
        format!("{id}[{}]", a.join(","))
    }
}

fn entry(id: u64, kind: ChatKind, text: &str) -> ChatEntry {
    ChatEntry {
        entry_id: id,
        role: ChatRole::Agent as i32,
        kind: kind as i32,
        text: text.into(),
        ..Default::default()
    }
}

fn select(
    id: &str,
    category: SessionConfigCategory,
    current: &str,
    choices: &[(&str, bool)],
) -> SessionConfigOption {
    SessionConfigOption {
        id: id.into(),
        name: format!("{id} name"),
        category: category as i32,
        r#type: SessionConfigType::Select as i32,
        current: current.into(),
        choices: choices
            .iter()
            .map(|(c, skips)| SessionOption {
                id: (*c).into(),
                name: String::new(),
                skips_permissions: *skips,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn a_later_version_replaces_the_entry_and_a_new_one_goes_in_order() {
    let mut entries = Vec::new();
    assert!(merge(
        &mut entries,
        vec![
            entry(1, ChatKind::Text, "hi"),
            entry(3, ChatKind::ToolCall, "{}")
        ],
        true
    ));
    let mut done = entry(3, ChatKind::ToolCall, "{}");
    done.status = ToolStatus::Completed as i32;
    assert!(merge(
        &mut entries,
        vec![done.clone(), entry(2, ChatKind::Text, "late")],
        false
    ));
    assert_eq!(
        entries.iter().map(|e| e.entry_id).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert_eq!(entries[2], done);
    // The same version again changes nothing.
    assert!(!merge(&mut entries, vec![done], false));
}

#[test]
fn a_snapshot_stands_for_everything_and_keeps_the_last_of_a_repeat() {
    let mut entries = vec![entry(9, ChatKind::Text, "old")];
    let mut second = entry(1, ChatKind::Text, "second");
    second.at_ms = 2;
    merge(
        &mut entries,
        vec![entry(1, ChatKind::Text, "first"), second.clone()],
        true,
    );
    assert_eq!(entries, vec![second]);
}

#[test]
fn the_conversation_keeps_at_most_the_nodes_ring() {
    let mut entries = Vec::new();
    let many: Vec<ChatEntry> = (1..=(MAX_ENTRIES as u64 + 20))
        .map(|i| entry(i, ChatKind::Text, "x"))
        .collect();
    merge(&mut entries, many, false);
    assert_eq!(entries.len(), MAX_ENTRIES);
    assert_eq!(entries[0].entry_id, 21);
}

/// F510 (audit): an update for an entry older than a full hold is not a change (it would be trimmed at once); while older pages are
/// held the hold is larger, and such an entry is still taken.
#[test]
fn an_entry_older_than_a_full_hold_is_no_change_but_one_within_the_pages_bound_is_taken() {
    let ring = |from: u64, n: usize| -> Vec<ChatEntry> {
        (from..from + n as u64)
            .map(|i| entry(i, ChatKind::Text, "x"))
            .collect()
    };
    let mut entries = Vec::new();
    merge(&mut entries, ring(10, MAX_ENTRIES), false);
    assert!(!merge(
        &mut entries,
        vec![entry(1, ChatKind::Text, "late")],
        false
    ));
    assert_eq!((entries.len(), entries[0].entry_id), (MAX_ENTRIES, 10));
    // Older pages held: the bound is MAX_ENTRIES + MAX_OLDER, so the same update goes in.
    let mut older = Older::default();
    let mut held = Vec::new();
    merge_live(&mut held, &mut older, ring(100, MAX_ENTRIES), false);
    assert_eq!(prepend_older(&mut held, &mut older, ring(10, 90), true), 90);
    assert!(merge_live(
        &mut held,
        &mut older,
        vec![entry(5, ChatKind::Text, "late")],
        false
    ));
    assert_eq!(held[0].entry_id, 5);
}

#[test]
fn rich_is_what_only_a_rich_node_sends() {
    assert!(!is_rich(&[entry(1, ChatKind::Text, "a")], &[]));
    assert!(is_rich(&[entry(1, ChatKind::Thought, "a")], &[]));
    let mut call = entry(1, ChatKind::ToolCall, "{}");
    call.call_id = "c1".into();
    assert!(is_rich(&[call], &[]));
    assert!(is_rich(
        &[],
        &[select("e", SessionConfigCategory::ThoughtLevel, "", &[])]
    ));
}

fn call_with_output(output: &str) -> ChatEntry {
    let mut e = entry(
        1,
        ChatKind::ToolCall,
        r#"{"tool":"Run","arguments":{"command":"cargo test"}}"#,
    );
    e.status = ToolStatus::Completed as i32;
    e.output = output.into();
    e
}

/// ADR-0090 TUI slice 4: what a call printed is under its line, its first rows with how many more there are; `/output` shows them all.
#[test]
fn a_tool_calls_output_is_folded_under_its_line_and_output_unfolds_it() {
    let rich = View {
        rich: true,
        ..View::default()
    };
    let all = View {
        output: true,
        ..rich
    };
    let ten: String = (1..=10).map(|n| format!("row {n}\n")).collect();
    let e = call_with_output(&ten);
    let folded = body(&e, rich, &t).unwrap();
    let rows: Vec<&str> = folded.split('\n').collect();
    // The call's own line first, six rows, then how many more.
    assert!(rows[0].ends_with("tui-tool-status-done"), "{rows:?}");
    assert_eq!(
        rows[1..=6],
        ["row 1", "row 2", "row 3", "row 4", "row 5", "row 6"]
    );
    assert_eq!(rows[7], "tui-chat-output-more[count=4]");
    assert_eq!(rows.len(), 8);
    let open = body(&e, all, &t).unwrap();
    let rows: Vec<&str> = open.split('\n').collect();
    assert_eq!(rows[1..=10].last(), Some(&"row 10"));
    assert_eq!(rows[11], "tui-chat-output-fold");
    assert_eq!(rows.len(), 12);
    // Six rows or fewer: nothing to fold, nothing said about more; blank rows at the end are not rows.
    let six = call_with_output("a\nb\nc\nd\ne\nf\n\n\n");
    let said = body(&six, rich, &t).unwrap();
    assert_eq!(said.split('\n').count(), 7, "{said}");
    assert!(!said.contains("tui-chat-output"), "{said}");
    assert_eq!(body(&six, all, &t).unwrap(), said);
    // Nothing printed: the line alone, as before. A call kept without the rich form shows no output at all.
    assert_eq!(
        body(&call_with_output(""), rich, &t)
            .unwrap()
            .split('\n')
            .count(),
        1
    );
    assert_eq!(
        body(&call_with_output("  \n\n"), rich, &t)
            .unwrap()
            .split('\n')
            .count(),
        1
    );
    assert_eq!(body(&e, View::default(), &t), None);
    // Cut by the node: say so, folded or not.
    let mut cut = call_with_output("one\ntwo");
    cut.output_truncated = true;
    assert!(body(&cut, rich, &t)
        .unwrap()
        .ends_with("\ntui-chat-output-cut"));
    // Unfolded is bounded too: a node's 16 KiB can be thousands of rows.
    let many: String = (1..=300).map(|n| format!("r{n}\n")).collect();
    let open = body(&call_with_output(&many), all, &t).unwrap();
    let rows: Vec<&str> = open.split('\n').collect();
    assert_eq!(rows.len(), 1 + 200 + 1);
    assert_eq!(rows[201], "tui-chat-output-rest[count=100]");
}

/// What the agent printed is its text: an escape sequence, a bidirectional override or a hidden character is never passed through.
#[test]
fn a_tool_calls_output_is_shown_as_plain_text() {
    let rich = View {
        rich: true,
        ..View::default()
    };
    let e = call_with_output("ok \u{1b}[31mred\u{1b}[0m\u{202e}gnp\u{7}\nnext\u{200b}row");
    let said = body(&e, rich, &t).unwrap();
    for row in said.split('\n').skip(1) {
        assert!(row.chars().all(|c| !c.is_control()), "{row:?}");
        assert!(!row.contains('\u{202e}'), "{row:?}");
    }
    assert!(said.contains("[31mred"), "{said}");
    assert!(!said.contains('\u{200b}'), "{said:?}");
}

#[test]
fn output_is_read_only_from_a_node_that_sends_it() {
    assert_eq!(ask("/output", &[], None, true), Ask::Output);
    assert_eq!(ask("  /output ", &[], None, true), Ask::Output);
    assert_eq!(ask("/output", &[], None, false), Ask::Other);
    assert_eq!(ask("/output now", &[], None, true), Ask::Other);
}

#[test]
fn thinking_is_hidden_until_asked() {
    let e = entry(1, ChatKind::Thought, "secret plan\n");
    assert_eq!(
        body(&e, View::default(), &t).unwrap(),
        "tui-chat-thought-plain"
    );
    let rich = View {
        rich: true,
        ..View::default()
    };
    assert_eq!(body(&e, rich, &t).unwrap(), "tui-chat-thought");
    let shown = View {
        thoughts: true,
        ..View::default()
    };
    assert_eq!(
        body(&e, shown, &t).unwrap(),
        "tui-chat-thought-shown\nsecret plan"
    );
    // Drawn: one hidden line, never the text.
    let lines = crate::render::render_chat(&[e], "a", "", (80, 10), false, &t, false);
    assert!(lines.iter().any(|l| l.contains("tui-chat-thought")));
    assert!(!lines.iter().any(|l| l.contains("secret")));
}

#[test]
fn a_tool_call_says_its_status_and_duration_only_when_kept_rich() {
    let mut e = entry(
        1,
        ChatKind::ToolCall,
        r#"{"tool":"Run","arguments":{"command":"cargo test"}}"#,
    );
    e.status = ToolStatus::Completed as i32;
    e.started_ms = 1_000;
    e.ended_ms = 3_500;
    assert_eq!(body(&e, View::default(), &t), None);
    let rich = View {
        rich: true,
        ..View::default()
    };
    let said = body(&e, rich, &t).unwrap();
    assert!(
        said.ends_with("· tui-tool-status-done tui-tool-seconds[seconds=3]"),
        "{said}"
    );
    e.status = ToolStatus::InProgress as i32;
    e.ended_ms = 0;
    assert!(body(&e, rich, &t)
        .unwrap()
        .ends_with("· tui-tool-status-running"));
    let over = View {
        turn_over: true,
        ..rich
    };
    assert!(body(&e, over, &t)
        .unwrap()
        .ends_with("· tui-tool-status-stopped"));
    e.status = ToolStatus::Failed as i32;
    assert!(body(&e, over, &t)
        .unwrap()
        .ends_with("· tui-tool-status-failed"));
}

#[test]
fn a_plan_lists_its_steps_and_a_permission_its_outcome() {
    let mut plan = entry(1, ChatKind::Plan, "a\nb");
    plan.plan_steps = vec![
        PlanStep {
            text: "read".into(),
            status: ToolStatus::Completed as i32,
            ..Default::default()
        },
        PlanStep {
            text: "write\nit".into(),
            status: ToolStatus::InProgress as i32,
            ..Default::default()
        },
        PlanStep {
            text: "test".into(),
            ..Default::default()
        },
    ];
    let rich = View {
        rich: true,
        ..View::default()
    };
    assert_eq!(
        body(&plan, rich, &t).unwrap(),
        "tui-chat-plan\ntui-plan-step-done[text=read]\ntui-plan-step-now[text=write it]\ntui-plan-step-todo[text=test]"
    );
    let mut p = entry(2, ChatKind::Permission, "");
    p.permission_outcome = PermissionOutcome::Denied as i32;
    assert_eq!(body(&p, rich, &t).unwrap(), "tui-chat-permission-denied");
    // Kept as first sent, the outcome may be stale: not said.
    assert_eq!(
        body(&p, View::default(), &t).unwrap(),
        "tui-chat-permission"
    );
    p.permission_outcome = PermissionOutcome::Approved as i32;
    p.permission_always = true;
    assert_eq!(body(&p, rich, &t).unwrap(), "tui-chat-permission-always");
}

#[test]
fn a_prompt_that_waits_says_so() {
    let mut e = entry(1, ChatKind::Text, "next");
    e.role = ChatRole::User as i32;
    e.queued = true;
    let rich = View {
        rich: true,
        ..View::default()
    };
    assert_eq!(body(&e, rich, &t).unwrap(), "next\ntui-chat-queued");
    assert_eq!(waiting(&[e.clone()]), 1);
    e.queued = false;
    assert_eq!(body(&e, rich, &t), None);
}

#[test]
fn stop_and_thinking_are_read_and_other_lines_are_not() {
    assert_eq!(
        ask("/stop", &[], None, true),
        Ask::Stop { drop_queue: false }
    );
    assert_eq!(
        ask("  /stop all ", &[], None, true),
        Ask::Stop { drop_queue: true }
    );
    assert_eq!(ask("/thinking", &[], None, true), Ask::Thinking);
    assert_eq!(ask("/stop now please", &[], None, true), Ask::Other);
    assert_eq!(ask("/mode plan", &[], None, true), Ask::Other);
    assert_eq!(ask("stop", &[], None, true), Ask::Other);
    assert_eq!(ask("", &[], None, true), Ask::Other);
}

#[test]
fn effort_is_the_thought_level_option() {
    let options = vec![
        select("model", SessionConfigCategory::Model, "a", &[("a", false)]),
        select(
            "effort",
            SessionConfigCategory::ThoughtLevel,
            "low",
            &[("low", false), ("high", false)],
        ),
    ];
    assert_eq!(
        ask("/effort high", &options, None, true),
        Ask::Config(ConfigAsk::Set {
            config_id: "effort".into(),
            value: "high".into(),
            option: "effort name".into(),
            choice: "high".into(),
        })
    );
    assert_eq!(
        ask("/effort low", &options, None, true),
        Ask::Config(ConfigAsk::Current {
            option: "effort name".into(),
            choice: "low".into()
        })
    );
    assert_eq!(
        ask("/effort", &options, None, true),
        Ask::Config(ConfigAsk::UnknownValue {
            option: "effort name".into(),
            value: String::new(),
            offered: vec!["low".into(), "high".into()],
        })
    );
    assert_eq!(
        ask("/effort high", &options[..1], None, true),
        Ask::Config(ConfigAsk::NoEffort)
    );
    assert_eq!(
        effort_part(&options, &t),
        Some("tui-chat-effort[effort=low]".into())
    );
    assert_eq!(effort_part(&options[..1], &t), None);
}

#[test]
fn set_names_an_option_by_id_or_name_and_a_boolean_by_on_or_off() {
    let mut flag = SessionConfigOption {
        id: "web".into(),
        name: "Web search".into(),
        r#type: SessionConfigType::Boolean as i32,
        current: "false".into(),
        ..Default::default()
    };
    let options = vec![flag.clone()];
    assert!(matches!(
        ask("/set web on", &options, None, true),
        Ask::Config(ConfigAsk::Set { ref value, .. }) if value == "true"
    ));
    assert!(matches!(
        ask("/set web maybe", &options, None, true),
        Ask::Config(ConfigAsk::UnknownValue { ref offered, .. }) if offered == &vec!["on".to_string(), "off".to_string()]
    ));
    assert_eq!(
        ask("/set nope on", &options, None, true),
        Ask::Config(ConfigAsk::UnknownOption {
            id: "nope".into(),
            offered: vec!["web".into()]
        })
    );
    assert_eq!(ask("/set web on", &[], None, true), Ask::Other);
    // A boolean that makes the agent act without asking is confirmed by typing the same line again.
    flag.skips_permissions = true;
    let options = vec![flag];
    let line = "/set web on";
    let first = ask(line, &options, None, true);
    assert!(matches!(first, Ask::Config(ConfigAsk::Confirm { .. })));
    assert!(matches!(
        ask(line, &options, Some(line), true),
        Ask::Config(ConfigAsk::Set { .. })
    ));
    // Off never asks.
    let mut on = options;
    on[0].current = "true".into();
    assert!(matches!(
        ask("/set web off", &on, None, true),
        Ask::Config(ConfigAsk::Set { .. })
    ));
}

#[test]
fn a_choice_that_skips_permissions_is_confirmed_first() {
    let options = vec![select(
        "mode",
        SessionConfigCategory::Mode,
        "default",
        &[("default", false), ("yolo", true)],
    )];
    assert!(matches!(
        ask("/set mode yolo", &options, None, true),
        Ask::Config(ConfigAsk::Confirm { .. })
    ));
    assert!(matches!(
        ask("/set mode yolo", &options, Some("/set mode plan"), true),
        Ask::Config(ConfigAsk::Confirm { .. })
    ));
    assert!(matches!(
        ask("/set mode yolo", &options, Some("/set mode yolo"), true),
        Ask::Config(ConfigAsk::Set { .. })
    ));
}

#[test]
fn the_machines_answers_are_said_in_words() {
    assert_eq!(config_answer(Ok(()), &t), "tui-option-switched");
    let wait = ErrorInfo {
        code: "agent.approval_needed".into(),
        ..Default::default()
    };
    assert_eq!(config_answer(Err(&wait), &t), "tui-config-approval-needed");
    let no = ErrorInfo {
        code: "agent.config_unknown".into(),
        ..Default::default()
    };
    assert_eq!(
        config_answer(Err(&no), &t),
        "tui-send-failed[code=agent.config_unknown]"
    );
    let lost = ErrorInfo {
        code: "adapter.crashed".into(),
        ..Default::default()
    };
    assert_eq!(config_answer(Err(&lost), &t), "tui-config-uncertain");
    assert_eq!(stop_answer(Ok(()), true, &t), "tui-turn-stopped-dropped");
    assert_eq!(
        stop_answer(Err("node.offline"), false, &t),
        "tui-turn-uncertain"
    );
    assert_eq!(
        config_note(&ConfigAsk::NoEffort, &t),
        "tui-config-no-effort"
    );
}

#[test]
fn the_head_line_adds_the_effort_and_a_switch_shows_at_once() {
    let a = AgentSnapshot {
        current_mode: "plan".into(),
        ..Default::default()
    };
    let mut options = vec![select(
        "effort",
        SessionConfigCategory::ThoughtLevel,
        "low",
        &[("low", false), ("high", false)],
    )];
    switched(&mut options, "effort", "high");
    assert_eq!(
        session_line(&a, &options, &t).unwrap(),
        "tui-chat-mode[mode=plan] · tui-chat-effort[effort=high]"
    );
    assert_eq!(session_line(&AgentSnapshot::default(), &[], &t), None);
}

#[test]
fn a_rich_view_draws_the_rich_hint_and_statuses() {
    let mut e = entry(
        1,
        ChatKind::ToolCall,
        r#"{"tool":"Run","arguments":{"command":"ls"}}"#,
    );
    e.status = ToolStatus::Pending as i32;
    let view = View {
        rich: true,
        ..View::default()
    };
    let lines = crate::render::render_chat_view(&[e], "a", "", (100, 10), false, &t, false, view);
    assert!(
        lines.iter().any(|l| l.contains("tui-tool-status-pending")),
        "{lines:?}"
    );
    assert!(lines.iter().any(|l| l.contains("tui-chat-hint-rich")));
    let plain_view = crate::render::render_chat(&[], "a", "", (100, 10), false, &t, false);
    assert!(plain_view.iter().any(|l| l == "tui-chat-hint"));
}

/// Review of #1242, F1: an agent waiting for a permission answer is blocked, and one whose state is not known may still be in its turn
/// (the web: in a turn unless idle or finished); its call is not shown stopped. An idle, finished or ended agent's turn is over.
#[test]
fn a_call_waiting_for_a_permission_is_not_shown_stopped() {
    let call = ChatEntry {
        entry_id: 1,
        role: ChatRole::Agent as i32,
        kind: ChatKind::ToolCall as i32,
        text: r#"{"tool":"Run","arguments":{"command":"rm -rf build"}}"#.into(),
        call_id: "c1".into(),
        status: ToolStatus::Pending as i32,
        ..Default::default()
    };
    let agent = |state: AgentState, running: bool| AgentSnapshot {
        running,
        state: state as i32,
        ..Default::default()
    };
    for (a, over) in [
        (agent(AgentState::Blocked, true), false),
        (agent(AgentState::Unspecified, true), false),
        (agent(AgentState::Working, true), false),
        (agent(AgentState::Idle, true), true),
        (agent(AgentState::Done, true), true),
        (agent(AgentState::Working, false), true),
    ] {
        assert_eq!(turn_over(&a), over, "{a:?}");
        let view = View {
            rich: true,
            turn_over: turn_over(&a),
            ..View::default()
        };
        let said = body(&call, view, &t).unwrap();
        assert_eq!(said.contains("tui-tool-status-stopped"), over, "{said}");
    }
}

/// Review of #1242, F3: with no settings reported, `/effort` and `/set` may be the agent's own commands: they go as a request. An older
/// node (not rich) gets `/stop` as a request too, since it cannot end a turn.
#[test]
fn without_settings_or_the_rich_form_the_line_goes_to_the_agent() {
    assert_eq!(ask("/effort high", &[], None, true), Ask::Other);
    assert_eq!(ask("/set foo bar", &[], None, true), Ask::Other);
    assert_eq!(ask("/set", &[], None, true), Ask::Other);
    assert_eq!(ask("/stop", &[], None, false), Ask::Other);
    assert_eq!(ask("/stop all", &[], None, false), Ask::Other);
    assert_eq!(ask("/thinking", &[], None, false), Ask::Thinking);
}

/// Review of #1242, F4: the agent's names for an option and its choices reach one-line notes without a line break, cut to a length.
#[test]
fn agent_names_in_one_line_notes_keep_no_line_break() {
    let options = vec![SessionConfigOption {
        id: "effort".into(),
        name: "Effort\nFAKE: approved".into(),
        category: SessionConfigCategory::ThoughtLevel as i32,
        current: "low".into(),
        choices: vec![
            SessionOption {
                id: "low".into(),
                name: "Low\nx".into(),
                ..Default::default()
            },
            SessionOption {
                id: "x".repeat(200),
                ..Default::default()
            },
        ],
        ..Default::default()
    }];
    for line in ["/effort low", "/effort nope", "/set nope 1"] {
        let Ask::Config(c) = ask(line, &options, None, true) else {
            panic!("{line}")
        };
        let note = config_note(&c, &t);
        assert!(!note.contains('\n'), "{note:?}");
        assert!(note.chars().count() < 400, "{note:?}");
    }
    let mut many = options[0].clone();
    many.choices = (0..40)
        .map(|i| SessionOption {
            id: format!("c{i}"),
            ..Default::default()
        })
        .collect();
    let Ask::Config(ConfigAsk::UnknownValue { offered, .. }) =
        ask("/effort z", &[many], None, true)
    else {
        panic!()
    };
    assert_eq!(offered.len(), LISTED_MAX + 1);
    assert_eq!(
        effort_part(&options, &t).unwrap(),
        "tui-chat-effort[effort=Low x]"
    );
}

fn ids(entries: &[ChatEntry]) -> Vec<u64> {
    entries.iter().map(|e| e.entry_id).collect()
}

fn texts(range: std::ops::RangeInclusive<u64>) -> Vec<ChatEntry> {
    range
        .map(|i| entry(i, ChatKind::Text, &format!("line {i}")))
        .collect()
}

/// M3.3: a conversation whose oldest entry is its first asks nothing; one that starts later asks for the page before its oldest, until
/// the machine says nothing older remains, a page adds nothing, or an ask failed.
#[test]
fn the_page_before_the_oldest_is_asked_only_while_older_ones_can_remain() {
    let mut older = Older::default();
    assert_eq!(older_ask(&[], &older), None, "nothing held");
    assert_eq!(older_ask(&texts(1..=5), &older), None, "ids start at 1");
    let mut entries = texts(301..=310);
    assert_eq!(older_ask(&entries, &older), Some(301));
    // The machine answers newest first; only what is older than the oldest held goes in, in id order.
    let mut page = texts(201..=300);
    page.reverse();
    page.push(entry(305, ChatKind::Text, "already held"));
    assert_eq!(prepend_older(&mut entries, &mut older, page, true), 100);
    assert_eq!(ids(&entries)[..3], [201, 202, 203]);
    assert_eq!(entries.len(), 110);
    assert_eq!(older_ask(&entries, &older), Some(201));
    // `more` false ends it.
    assert_eq!(
        prepend_older(&mut entries, &mut older, texts(150..=200), false),
        51
    );
    assert_eq!(older_ask(&entries, &older), None);
    // A page that adds nothing ends it too, whatever `more` said.
    let mut older = Older::default();
    let mut entries = texts(50..=60);
    assert_eq!(
        prepend_older(&mut entries, &mut older, texts(55..=60), true),
        0
    );
    assert_eq!(older_ask(&entries, &older), None);
    // A failed ask is not repeated until cleared.
    let older = Older {
        failed: true,
        ..Older::default()
    };
    assert_eq!(older_ask(&texts(50..=60), &older), None);
}

/// M3.3: a page loaded on top of a full live conversation stays when the next live entry comes (so it is not asked for again), up to
/// the bound; a snapshot stands for everything, so the pages go and may be asked for again.
#[test]
fn loaded_pages_stay_while_live_entries_come_and_a_snapshot_resets_them() {
    let mut entries = Vec::new();
    let mut older = Older::default();
    let live = texts(1001..=(1000 + MAX_ENTRIES as u64));
    assert!(merge_live(&mut entries, &mut older, live, true));
    assert_eq!(entries.len(), MAX_ENTRIES);
    assert_eq!(
        prepend_older(&mut entries, &mut older, texts(901..=1000), true),
        100
    );
    let next = 1001 + MAX_ENTRIES as u64;
    assert!(merge_live(
        &mut entries,
        &mut older,
        texts(next..=next),
        false
    ));
    assert_eq!(
        entries.first().map(|e| e.entry_id),
        Some(901),
        "the page stays"
    );
    assert_eq!(entries.len(), MAX_ENTRIES + 101, "the cap counts the page");
    assert_eq!(
        older_ask(&entries, &older),
        Some(901),
        "not the same page again"
    );
    // At the bound, the oldest of the pages that would pass it are left out, and nothing more is asked.
    let mut older = Older {
        loaded: MAX_OLDER - 10,
        ..Older::default()
    };
    let mut held = texts(5001..=5010);
    assert_eq!(
        prepend_older(&mut held, &mut older, texts(4901..=5000), true),
        10
    );
    assert_eq!(held.first().map(|e| e.entry_id), Some(4991));
    assert_eq!(older_ask(&held, &older), None);
    // A snapshot after loading: the pages go, the conversation is what it says, and asking starts again.
    assert!(merge_live(
        &mut entries,
        &mut older,
        texts(2001..=2010),
        true
    ));
    assert_eq!(older, Older::default());
    assert_eq!(ids(&entries), (2001..=2010).collect::<Vec<_>>());
    assert_eq!(older_ask(&entries, &older), Some(2001));
}

/// ADR-0090 #908: the order a person reads. The node numbers a prompt that waited behind a turn before the answers of that turn; once it is
/// sent its entry comes again (same id, not queued) with the time it went.
mod order {
    use super::super::ordered;
    use super::*;

    fn at(id: u64, role: ChatRole, text: &str, at_ms: u64) -> ChatEntry {
        ChatEntry {
            entry_id: id,
            role: role as i32,
            kind: ChatKind::Text as i32,
            text: text.into(),
            at_ms,
            ..Default::default()
        }
    }

    fn texts(list: &[&ChatEntry]) -> Vec<String> {
        list.iter().map(|e| e.text.clone()).collect()
    }

    #[test]
    fn a_prompt_sent_after_a_turn_reads_after_that_turns_answers_and_a_waiting_one_last() {
        // First prompt, a turn of two answers; the second prompt waited behind it (id 2) and was sent at 2500 (the answers of the first
        // turn went at 2000 and 2100, the answer to the second at 3000).
        let first = at(1, ChatRole::User, "ask one", 1000);
        let a1 = at(3, ChatRole::Agent, "answer 1a", 2000);
        let a2 = at(4, ChatRole::Agent, "answer 1b", 2100);
        let sent = at(2, ChatRole::User, "ask two", 2500);
        let a3 = at(5, ChatRole::Agent, "answer 2", 3000);
        let all = [first.clone(), sent.clone(), a1, a2, a3];
        assert_eq!(
            texts(&ordered(&all)),
            ["ask one", "answer 1a", "answer 1b", "ask two", "answer 2"]
        );
        // Still waiting: after everything, however many answers came meanwhile.
        let mut waiting = sent;
        waiting.queued = true;
        let all = [first, waiting, all[2].clone(), all[3].clone()];
        assert_eq!(
            texts(&ordered(&all)),
            ["ask one", "answer 1a", "answer 1b", "ask two"]
        );
    }

    /// The rows a person reads follow it (the terminal client drew the entries by number, so a prompt sent after a turn sat before that
    /// turn's answers).
    #[test]
    fn the_drawn_conversation_follows_the_order_a_person_reads() {
        let all = [
            at(1, ChatRole::User, "ask one", 1000),
            at(2, ChatRole::User, "ask two", 2500),
            at(3, ChatRole::Agent, "answer 1a", 2000),
            at(4, ChatRole::Agent, "answer 1b", 2100),
            at(5, ChatRole::Agent, "answer 2", 3000),
        ];
        let rows = crate::render::render_chat(&all, "a", "", (80, 30), false, &super::t, false);
        let at_row = |needle: &str| rows.iter().position(|r| r.contains(needle)).unwrap();
        assert!(at_row("ask one") < at_row("answer 1a"), "{rows:?}");
        assert!(at_row("answer 1b") < at_row("ask two"), "{rows:?}");
        assert!(at_row("ask two") < at_row("answer 2"), "{rows:?}");
    }

    #[test]
    fn what_has_no_time_or_needs_no_moving_keeps_the_nodes_order() {
        // An old node sends no time: nothing moves past an entry without one, so the order is by id as it was.
        let list = [
            at(1, ChatRole::User, "u1", 0),
            at(2, ChatRole::Agent, "a2", 0),
            at(3, ChatRole::User, "u3", 0),
            at(4, ChatRole::Agent, "a4", 0),
        ];
        assert_eq!(texts(&ordered(&list)), ["u1", "a2", "u3", "a4"]);
        // The agent's own entries are never reordered among themselves, whatever times they carry.
        let list = [
            at(1, ChatRole::Agent, "x", 900),
            at(2, ChatRole::Agent, "y", 100),
        ];
        assert_eq!(texts(&ordered(&list)), ["x", "y"]);
        assert!(ordered(&[]).is_empty());
    }

    #[test]
    fn a_prompt_the_node_said_it_will_not_send_is_where_its_number_puts_it() {
        let mut dropped = at(2, ChatRole::User, "never sent", 1500);
        dropped.queued = true;
        let mut note = at(4, ChatRole::Agent, "", 2000);
        note.kind = ChatKind::Notice as i32;
        note.code = "adapter.queue_dropped".into();
        note.params.insert("entries".into(), "2".into());
        let list = [
            at(1, ChatRole::Agent, "hello", 1000),
            dropped.clone(),
            at(3, ChatRole::Agent, "more", 1800),
            note.clone(),
        ];
        // Named by the notice: not waiting (it is not going to be sent), so not drawn last.
        assert_eq!(texts(&ordered(&list)), ["hello", "never sent", "more", ""]);
        // An older node's notice names nothing: it covers every queued prompt before it.
        note.params.clear();
        let list = [
            at(1, ChatRole::Agent, "hello", 1000),
            dropped,
            at(3, ChatRole::Agent, "more", 1800),
            note,
        ];
        assert_eq!(texts(&ordered(&list)), ["hello", "never sent", "more", ""]);
    }
}

mod slash {
    use super::super::slash_matches;
    use agora_protocol::v1::AgentCommand;

    fn cmd(name: &str, description: &str) -> AgentCommand {
        AgentCommand {
            name: name.into(),
            description: description.into(),
            input_hint: String::new(),
        }
    }

    fn names(list: &[&AgentCommand]) -> Vec<String> {
        list.iter().map(|c| c.name.clone()).collect()
    }

    /// The window's `/` menu order: names that start with the word, then those that contain it or whose description does, the agent's
    /// order in each, a repeated name once, at most eight, and nothing when the line is not asking for a command.
    #[test]
    fn the_typed_word_picks_the_agents_commands_as_the_windows_menu_does() {
        let list = vec![
            cmd("compact", "shrink the conversation"),
            cmd("/review", "review the code"),
            cmd("init", "write a CLAUDE.md"),
            cmd("Compact", "a repeat of the first"),
            cmd("recompact", "contains the word"),
            cmd("clear", "compact the screen"),
        ];
        assert_eq!(
            names(&slash_matches(&list, "/comp")),
            ["compact", "recompact", "clear"]
        );
        // `/` alone: everything, once each, in the agent's order.
        assert_eq!(
            names(&slash_matches(&list, "/")),
            ["compact", "/review", "init", "recompact", "clear"]
        );
        // The match ignores case and the leading slash an agent may put on a name.
        assert_eq!(names(&slash_matches(&list, "/REV")), ["/review"]);
        // A space ends the word: the line is a request with arguments, no longer a menu.
        assert!(slash_matches(&list, "/compact now").is_empty());
        assert!(slash_matches(&list, "compact").is_empty());
        assert!(slash_matches(&list, "").is_empty());
        assert!(slash_matches(&list, "/a/b").is_empty());
        assert!(slash_matches(&[], "/x").is_empty());
        // At most eight.
        let many: Vec<AgentCommand> = (0..20).map(|i| cmd(&format!("c{i}"), "")).collect();
        assert_eq!(slash_matches(&many, "/c").len(), 8);
    }

    /// Tab: the first of those matches, as `/name `, whatever the agent's own spelling of the slash; nothing when nothing matches or the
    /// line is not a bare `/word`; and never a name that is not one plain word (the agent's text goes into the line that is sent).
    #[test]
    fn tab_completes_to_the_first_matching_command_and_never_to_odd_text() {
        use super::super::complete_slash;
        let list = vec![
            cmd("recompact", "contains the word"),
            cmd("/compact", "shrink the conversation"),
            cmd("clear", "compact the screen"),
        ];
        // The names that start with the word come first: `/compact` before `recompact`, and its own slash is not doubled.
        assert_eq!(complete_slash(&list, "/comp").as_deref(), Some("/compact "));
        assert_eq!(complete_slash(&list, "/COMP").as_deref(), Some("/compact "));
        // A description is a match too, after the names.
        assert_eq!(complete_slash(&list, "/screen").as_deref(), Some("/clear "));
        // `/` alone takes the agent's first.
        assert_eq!(complete_slash(&list, "/").as_deref(), Some("/recompact "));
        // No match, not a command line, or already past the word: nothing to complete.
        assert_eq!(complete_slash(&list, "/zzz"), None);
        assert_eq!(complete_slash(&list, "comp"), None);
        assert_eq!(complete_slash(&list, ""), None);
        assert_eq!(complete_slash(&list, "/compact now"), None);
        assert_eq!(complete_slash(&[], "/c"), None);
        // An agent's name with a control character or white space is not put in the line (it would send more than a word).
        for odd in ["a\u{1b}[31mb", "a\nb", "a b", "a\tb", "x\u{7f}"] {
            let bad = vec![cmd(odd, "")];
            assert_eq!(complete_slash(&bad, "/a"), None, "{odd:?}");
            assert_eq!(complete_slash(&bad, "/"), None, "{odd:?}");
        }
    }
}

#[test]
fn a_message_of_images_with_no_words_says_what_it_carried() {
    let mut e = entry(1, ChatKind::Text, "");
    e.role = ChatRole::User as i32;
    e.attachments = vec![
        agora_protocol::v1::ChatAttachment {
            attachment_id: vec![1; 16],
            mime: "image/png".into(),
            size: 240 * 1024,
        },
        agora_protocol::v1::ChatAttachment {
            attachment_id: vec![2; 16],
            mime: "image/jpeg".into(),
            size: 1_153_434,
        },
    ];
    let line = "tui-chat-images[count=2,list=tui-chat-image[kind=PNG,size=240 KB], tui-chat-image[kind=JPEG,size=1.1 MB]]";
    assert_eq!(body(&e, View::default(), &t).unwrap(), line);
    let rich = View {
        rich: true,
        ..View::default()
    };
    e.queued = true;
    assert_eq!(
        body(&e, rich, &t).unwrap(),
        format!("{line}\ntui-chat-queued")
    );
    // With words, the words are the message, as before; an agent's empty entry is not a person's.
    e.queued = false;
    e.text = "look".into();
    assert_eq!(body(&e, rich, &t), None);
    e.text.clear();
    e.role = ChatRole::Agent as i32;
    assert_eq!(body(&e, rich, &t), None);
    assert_eq!(image_size(512), "512 B");
    assert_eq!(image_size(9 * 1024 + 512), "9.5 KB");
}
