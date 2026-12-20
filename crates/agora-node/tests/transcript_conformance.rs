//! ADR-0168: every synthetic record must contribute a piece or have an explicit omission rule.
//! This target has no session discovery or file arguments. Only the shipped fixtures are inputs.
//! Run with --nocapture for aggregate counts. No record text goes into the report.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet, HashSet};

use agora_adapters::host::ChatItem;
use agora_adapters::transcript::{position, read_line, Format, Said};
use agora_adapters::Manifest;
use agora_node::terminal_chat::MAX_LINE;
use serde_json::Value;

type Counts = BTreeMap<&'static str, usize>;

#[derive(Debug, Default)]
struct Report {
    lines: usize,
    shown: usize,
    pieces: Counts,
    hidden: Counts,
    findings: Counts,
    unexplained_types: BTreeMap<String, usize>,
}

fn only_block(record: &Value, kind: &str) -> bool {
    record["message"]["content"]
        .as_array()
        .is_some_and(|parts| parts.len() == 1 && parts[0]["type"] == kind)
}

fn omitted(format: Format, r: &Value) -> Option<&'static str> {
    use Format::*;
    let kind = r["type"].as_str()?;
    match format {
        ClaudeCodeJsonlV1 => match kind {
            "system" => match r["subtype"].as_str()? {
                "compact_boundary" => Some("compact-boundary"),
                "api_error" => Some("system-error"),
                "local_command" => Some("local-command"),
                _ => None,
            },
            "summary" => Some("summary"),
            "attachment" => Some("attachment-metadata"),
            "queue-operation" => Some("queue-state"),
            "file-history-snapshot" => Some("file-history"),
            "api-request-blob" => Some("request-copy"),
            "user" | "assistant" if r["isSidechain"] == true => Some("sidechain"),
            "user" if r["isMeta"] == true => Some("meta"),
            "user" if r["isCompactSummary"] == true => Some("compact-summary"),
            "user" if only_block(r, "image") => Some("image-only"),
            "assistant" if only_block(r, "redacted_thinking") => Some("redacted-thinking"),
            "assistant" if only_block(r, "server_tool_use") => Some("unrendered-server-tool"),
            "user" if r["origin"]["kind"] == "task-notification" => Some("task-notification"),
            _ => None,
        },
        WrongstackJsonlV1 => match kind {
            "in_flight_start" => Some("turn-state"),
            "file_observation" | "file_event" => Some("file-state"),
            "skill_activated" | "subagent_policy" => Some("runtime-policy"),
            "session_start" | "session_started" => Some("session-header"),
            "llm_request" | "llm_response" => Some("model-event"),
            "tool_call_start" | "tool_call_end" | "tool_result" | "tool_use" => {
                Some("tool-event-copy")
            }
            "message_updated" | "messages_replaced" => Some("history-rewrite"),
            "message_appended" if r["message"]["origin"] == "runtime" => Some("runtime-note"),
            _ => None,
        },
        CodexRolloutV1 => {
            let p = &r["payload"];
            match (kind, p["type"].as_str()) {
                ("compacted", _) => Some("compaction"),
                ("response_item", Some("local_shell_call" | "web_search_call")) => {
                    Some("unrendered-builtin-call")
                }
                ("event_msg", Some("user_message" | "agent_message" | "agent_reasoning")) => {
                    Some("message-event-copy")
                }
                (
                    "event_msg",
                    Some(
                        "exec_command_begin" | "exec_command_end" | "patch_apply_begin"
                        | "patch_apply_end",
                    ),
                ) => Some("tool-event-copy"),
                ("event_msg", Some("turn_aborted")) => Some("turn-state"),
                ("session_meta", _) => Some("session-header"),
                ("turn_context", _) => Some("turn-settings"),
                ("event_msg", Some("token_count")) => Some("usage"),
                ("event_msg", Some("task_complete")) => Some("answer-copy"),
                ("response_item", Some("reasoning")) if p["summary"].as_array()?.is_empty() => {
                    Some("no-summary")
                }
                ("response_item", Some("message")) if p["role"] == "developer" => {
                    Some("developer-context")
                }
                ("response_item", Some("message")) if p["role"] == "user" => {
                    let text = p["content"][0]["text"].as_str()?;
                    if text.starts_with("<environment_context>") {
                        Some("environment-context")
                    } else if text.starts_with("# AGENTS.md instructions") {
                        Some("project-instructions")
                    } else {
                        None
                    }
                }
                _ => None,
            }
        }
    }
}

fn note_types(coverage: &mut BTreeSet<String>, format: Format, v: &Value) {
    let Some(ty) = v["type"].as_str() else {
        return;
    };
    let kind = match format {
        Format::ClaudeCodeJsonlV1 => "claude",
        Format::CodexRolloutV1 => "codex",
        Format::WrongstackJsonlV1 => "wrongstack",
    };
    coverage.insert(format!("{kind}.{ty}"));
    if kind == "claude" {
        for flag in ["isMeta", "isSidechain"] {
            if v[flag] == true {
                coverage.insert(format!("claude.{flag}"));
            }
        }
        if let Some(subtype) = v["subtype"].as_str() {
            coverage.insert(format!("claude.{ty}.{subtype}"));
        }
        if let Some(parts) = v["message"]["content"].as_array() {
            for part in parts {
                let Some(block) = part["type"].as_str() else {
                    continue;
                };
                coverage.insert(format!("claude.{ty}.{block}"));
                if block == "tool_result" && part["is_error"] == true {
                    coverage.insert("claude.user.tool_error".into());
                }
            }
        } else if v["message"]["content"].is_string() {
            coverage.insert(format!("claude.{ty}.text"));
        }
    } else if kind == "codex" {
        let p = &v["payload"];
        if let Some(name) = p["type"].as_str() {
            coverage.insert(format!("codex.{ty}.{name}"));
            if let Some(role) = p["role"].as_str() {
                coverage.insert(format!("codex.{ty}.{name}.{role}"));
            }
        }
    }
}

// A type is a short fixture tag. Never include a payload, a record id or free text.
fn record_type(record: &Value) -> String {
    fn tag(v: &Value) -> &str {
        v.as_str()
            .filter(|s| {
                (1..=64).contains(&s.len())
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            })
            .unwrap_or("unknown")
    }
    let kind = tag(&record["type"]);
    match kind {
        "response_item" | "event_msg" => format!("{kind}.{}", tag(&record["payload"]["type"])),
        "system" => format!("{kind}.{}", tag(&record["subtype"])),
        _ => kind.to_owned(),
    }
}

fn check(manifest: &str, session: &str, coverage: &mut BTreeSet<String>) -> Report {
    let m = Manifest::parse(manifest).unwrap();
    let format = Format::named(&m.transcript.unwrap().format).unwrap();
    let spec = m.reply.unwrap();
    let mut report = Report::default();
    let mut ids = HashSet::new();
    let mut previous_seq = None;
    let mut previous_piece = None;
    let mut previous_time = None;
    let mut offset = 0;
    for raw in session.split_inclusive('\n') {
        report.lines += 1;
        let start = position(1, offset).unwrap();
        offset += raw.len() as u64;
        let line = raw.trim_end_matches(['\r', '\n']);
        if line.len() > MAX_LINE {
            *report.findings.entry("oversized").or_default() += 1;
            continue;
        }
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            *report.findings.entry("parse").or_default() += 1;
            continue;
        };
        note_types(coverage, format, &record);
        if let Some(seq) = record["seq"].as_u64() {
            if previous_seq.replace(seq).is_some_and(|last| last > seq) {
                *report.findings.entry("sequence-order").or_default() += 1;
            }
        }
        // A tool's call_id is shared with its result, never a unique record id.
        let key = match format {
            Format::ClaudeCodeJsonlV1 => &record["uuid"],
            Format::CodexRolloutV1 => &record["payload"]["id"],
            Format::WrongstackJsonlV1 => &record["seq"],
        };
        if (key.is_string() || key.is_u64()) && !ids.insert(key.clone()) {
            *report.findings.entry("duplicate-id").or_default() += 1;
        }
        let pieces = read_line(format, line, start, &spec);
        let rule = omitted(format, &record);
        if pieces.is_empty() {
            if let Some(rule) = rule {
                *report.hidden.entry(rule).or_default() += 1;
            } else {
                *report
                    .unexplained_types
                    .entry(record_type(&record))
                    .or_default() += 1;
                *report.findings.entry("unexplained").or_default() += 1;
            }
            continue;
        }
        if rule.is_some() {
            *report.findings.entry("unexpected-display").or_default() += 1;
        }
        report.shown += 1;
        for piece in pieces {
            if previous_piece
                .replace(piece.id)
                .is_some_and(|last| last >= piece.id)
            {
                *report.findings.entry("piece-order").or_default() += 1;
            }
            if let Some(time) = piece.at_ms {
                if previous_time.replace(time).is_some_and(|last| last > time) {
                    *report.findings.entry("time-order").or_default() += 1;
                }
            }
            let category = match piece.said {
                Said::Person(_) => "person",
                Said::Agent(ChatItem::Text(_)) => "agent",
                Said::Agent(ChatItem::Thought(_)) => "thinking",
                Said::Agent(ChatItem::Tool(t)) if t.tool.is_none() => "result",
                Said::Agent(ChatItem::Tool(_) | ChatItem::ToolCall { .. }) => "call",
                Said::Agent(ChatItem::Diff { .. }) => "diff",
                Said::Agent(ChatItem::Plan(_) | ChatItem::PlanSteps(_)) => "plan",
                Said::Agent(ChatItem::Notice { .. }) => "notice",
                Said::Tasks(_) => "tasks",
            };
            *report.pieces.entry(category).or_default() += 1;
        }
    }
    report
}

// Embedded samples only. Keep the fixture inventory separate from what the parser reports.
const CLAUDE: &str = include_str!("../../../manifests/agents/claude-code.toml");
const CODEX: &str = include_str!("../../../manifests/agents/codex.toml");
const WRONGSTACK: &str = include_str!("../../../manifests/agents/wrongstack.toml");

#[test]
fn every_fixture_line_is_accounted_for() {
    let mut coverage = BTreeSet::new();
    for (name, manifest, data) in [
        (
            "claude-code",
            CLAUDE,
            include_str!("../../../manifests/agents/fixtures/claude-code/reply.jsonl"),
        ),
        (
            "claude-edits",
            CLAUDE,
            include_str!("../../../manifests/agents/fixtures/claude-code/edits.jsonl"),
        ),
        (
            "codex",
            CODEX,
            include_str!("../../../manifests/agents/fixtures/codex/transcript.jsonl"),
        ),
        (
            "wrongstack",
            WRONGSTACK,
            include_str!("../../../manifests/agents/fixtures/wrongstack/transcript.jsonl"),
        ),
        (
            "live-claude",
            CLAUDE,
            include_str!("fixtures/chat-claude.jsonl"),
        ),
        (
            "live-codex",
            CODEX,
            include_str!("fixtures/chat-codex.jsonl"),
        ),
        (
            "live-wrongstack",
            WRONGSTACK,
            include_str!("fixtures/chat-wrongstack.jsonl"),
        ),
        (
            "coverage-claude",
            CLAUDE,
            include_str!("fixtures/coverage-claude.jsonl"),
        ),
        (
            "coverage-codex",
            CODEX,
            include_str!("fixtures/coverage-codex.jsonl"),
        ),
        (
            "coverage-wrongstack",
            WRONGSTACK,
            include_str!("fixtures/coverage-wrongstack.jsonl"),
        ),
    ] {
        let r = check(manifest, data, &mut coverage);
        println!("{name}: {r:?}");
        assert!(r.lines > 0 && r.findings.is_empty(), "{name}: {r:?}");
        assert_eq!(r.lines, r.shown + r.hidden.values().sum::<usize>());
    }
    // An inventory independent of the omission rules. A removed sample must fail the check.
    for (prefix, required) in [
        (
            "claude",
            "user.text user.image user.tool_result user.tool_error assistant.text \
            assistant.thinking assistant.redacted_thinking assistant.tool_use \
            assistant.server_tool_use system.compact_boundary system.api_error \
            system.local_command summary attachment queue-operation isSidechain isMeta \
            file-history-snapshot",
        ),
        ("codex", "session_meta turn_context compacted"),
        (
            "codex.response_item",
            "message.user message.assistant message.developer reasoning function_call \
            function_call_output custom_tool_call custom_tool_call_output local_shell_call \
            web_search_call",
        ),
        (
            "codex.event_msg",
            "user_message agent_message agent_reasoning token_count exec_command_begin \
            exec_command_end patch_apply_begin patch_apply_end turn_aborted",
        ),
        (
            "wrongstack",
            "session_start session_started messages_replaced message_appended message_updated \
            in_flight_start llm_request llm_response tool_call_start tool_call_end tool_result \
            tool_use file_observation file_event skill_activated subagent_policy",
        ),
    ] {
        for name in required.split_whitespace() {
            assert!(
                coverage.contains(&format!("{prefix}.{name}")),
                "missing synthetic record {prefix}.{name}"
            );
        }
    }
}

#[test]
fn failures_are_counted_without_echoing_input() {
    let records = concat!(
        "{bad\n",
        "{\"type\":\"new_event\"}\n",
        "{\"type\":\"session_started\",\"seq\":2}\n",
        "{\"type\":\"llm_request\",\"seq\":1}\n",
        "{\"type\":\"llm_response\",\"seq\":2}\n",
    );
    let r = check(
        WRONGSTACK,
        &format!("{records}{}", "x".repeat(MAX_LINE + 1)),
        &mut BTreeSet::new(),
    );
    assert_eq!(
        r.unexplained_types,
        BTreeMap::from([("new_event".into(), 1)])
    );
    assert_eq!(
        record_type(&serde_json::json!({"type":"not a tag"})),
        "unknown"
    );
    assert_eq!(
        r.findings,
        Counts::from([
            ("parse", 1),
            ("unexplained", 1),
            ("sequence-order", 1),
            ("duplicate-id", 1),
            ("oversized", 1)
        ])
    );
}
