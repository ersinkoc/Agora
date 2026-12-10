//! ADR-0168: a terminal agent's conversation, read from the session file its tool writes (the manifest's `[transcript]`), for the
//! agent's Chat view. The node hands this module one line of the file at a time, with the line's position; it gives back what the
//! line says, as the person's message or as the same chat items an adapter reports ([`ChatItem`]), so the node keeps them with every
//! cap, cleaning and redaction of its chat path. Nothing here reads a file, and nothing is kept between lines: a tool result names
//! its call (`call_id`), and the node changes that call's entry in place (ADR-0090).
//!
//! **Formats.** Each format is one reader here, chosen by the name the manifest gives ([`Format::named`]): no code is written per
//! agent, only per file format. The person's turns are told from the tool's own notices by the kind's `[reply]` rules
//! ([`crate::reply`]), so the Chat view and **Copy last reply** agree on what the person said. A record a format does not know, a
//! line that does not parse and a part of a kind it does not read give nothing: never a guess.
//!
//! **Positions.** An entry's id is where it sits in the file ([`position`]): the ordinal of the run's bound file (from 1) above bit
//! 40 and the byte offset of its line below, plus the part's index within the line (a line of N parts is longer than N bytes, so the
//! ids of one line stay below the next line's). Reading a file again gives the same ids, ids increase through a file and from one
//! bound file to the next, and they stay below 2^52 (the highest id the node keeps, exact in a JavaScript number).

use serde_json::Value;

use crate::host::{ChatItem, ToolItem};
use crate::manifest::ReplySpec;
use crate::reply::{person_message, selected_record};
use crate::usage::parse_rfc3339_ms;

/// The bits of an id that hold the byte offset of its line (1 TiB of file).
pub const OFFSET_BITS: u32 = 40;
/// The highest byte offset a position holds.
pub const MAX_OFFSET: u64 = (1 << OFFSET_BITS) - 1;
/// The highest ordinal of a run's bound file a position holds, so every id stays below 2^52.
pub const MAX_ORDINAL: u64 = (1 << (52 - OFFSET_BITS)) - 1;
/// The most pieces one line gives: a line with more parts gives its first ones (a record of a known format has a handful).
pub const MAX_PIECES: usize = 256;

/// The id of what starts at `offset` in the run's bound file `ordinal` (from 1); `None` past [`MAX_ORDINAL`] or [`MAX_OFFSET`].
pub fn position(ordinal: u64, offset: u64) -> Option<u64> {
    (1..=MAX_ORDINAL)
        .contains(&ordinal)
        .then_some(())
        .filter(|()| offset <= MAX_OFFSET)
        .map(|()| (ordinal << OFFSET_BITS) | offset)
}

/// The bound file's ordinal and the byte offset an id names (the start of its line, or within it for a later part of the line).
pub fn place(id: u64) -> (u64, u64) {
    (id >> OFFSET_BITS, id & MAX_OFFSET)
}

/// A session file format this engine reads (`[transcript] format`, [`crate::manifest::TRANSCRIPT_FORMATS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Claude Code's JSON lines (`~/.claude/projects/<folder>/<session>.jsonl`; keys checked on 2.1.341, keys only).
    ClaudeCodeJsonlV1,
}

impl Format {
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "claude-code.jsonl.v1" => Some(Self::ClaudeCodeJsonlV1),
            _ => None,
        }
    }
}

/// Who said what in one piece of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// The person's own message (by the kind's `[reply]` rules), its text parts joined by a line break.
    Person(String),
    /// What the agent or its tools said, as an adapter reports it. A [`ChatItem::Tool`] with only a status and output is the result
    /// of an earlier call, changed in place by its `call_id`.
    Agent(ChatItem),
}

/// One piece of a line: its id ([`position`] plus its index in the line), the line's time when the file says it, and what was said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub id: u64,
    pub at_ms: Option<u64>,
    pub said: Said,
}

/// What one line of a session file says (`id`: the line's [`position`]). Untrusted: the agent's tool, a model and its tools wrote it.
pub fn read_line(format: Format, line: &str, id: u64, spec: &ReplySpec) -> Vec<Piece> {
    let Ok(record) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    let at_ms = (!spec.time.is_empty())
        .then(|| at(&record, &spec.time).and_then(Value::as_str))
        .flatten()
        .and_then(parse_rfc3339_ms);
    let said = match format {
        Format::ClaudeCodeJsonlV1 => claude_code(&record, spec),
    };
    said.into_iter()
        .take(MAX_PIECES)
        .map(|(index, said)| Piece {
            id: id.saturating_add(index),
            at_ms,
            said,
        })
        .collect()
}

fn at<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(v, |v, key| v.get(key))
}

fn text_of(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

/// Claude Code (`claude-code.jsonl.v1`). The records `[reply] select` names (`userType = "external"`) hold one message each:
/// - the person's role: the person's message ([`person_message`]), or tool results: parts `{type: "tool_result", tool_use_id,
///   content (a string or text parts), is_error}`, each the end of its call (`failed` when `is_error`, `completed` otherwise);
/// - the agent's role: one content block per line in current versions (several in older ones): `text`, `thinking` (with its text; one
///   holding only a signature gives nothing) and `tool_use {id, name, input}`, a call that starts `pending`.
///
/// A helper's own conversation (`isSidechain`) and every other record (the API's copies, modes, titles, file history) give nothing.
fn claude_code(record: &Value, spec: &ReplySpec) -> Vec<(u64, Said)> {
    if record.get("isSidechain") == Some(&Value::Bool(true)) {
        return Vec::new();
    }
    let Some((role, content)) = selected_record(record, spec) else {
        return Vec::new();
    };
    if role == spec.person {
        if let Some(text) = person_message(record, role, content, spec) {
            return vec![(0, Said::Person(text))];
        }
        return parts(content)
            .filter(|(_, p)| p.get("type").and_then(Value::as_str) == Some("tool_result"))
            .filter_map(|(i, p)| {
                let call_id = text_of(p, "tool_use_id")?;
                let failed = p.get("is_error") == Some(&Value::Bool(true));
                let output = p.get("content").map(result_text).filter(|t| !t.is_empty());
                let status = if failed { "failed" } else { "completed" };
                Some((
                    i,
                    Said::Agent(ChatItem::Tool(ToolItem {
                        call_id,
                        status: status.into(),
                        output,
                        ..ToolItem::default()
                    })),
                ))
            })
            .collect();
    }
    if role != spec.agent {
        return Vec::new();
    }
    if let Value::String(text) = content {
        return (!text.trim().is_empty())
            .then(|| (0, Said::Agent(ChatItem::Text(text.clone()))))
            .into_iter()
            .collect();
    }
    parts(content)
        .filter_map(|(i, p)| {
            let item = match p.get("type").and_then(Value::as_str)? {
                "text" => ChatItem::Text(text_of(p, "text")?),
                "thinking" => ChatItem::Thought(text_of(p, "thinking")?),
                "tool_use" => {
                    let call_id = text_of(p, "id")?;
                    let tool = text_of(p, "name")?;
                    let input = p.get("input").unwrap_or(&Value::Null);
                    let path = ["file_path", "notebook_path", "path"]
                        .iter()
                        .find_map(|k| text_of(input, k));
                    ChatItem::Tool(ToolItem {
                        call_id,
                        kind: tool_kind(&tool).into(),
                        tool: Some(tool),
                        arguments_json: Some(input.to_string()),
                        status: "pending".into(),
                        locations: path.map(|p| vec![(p, 0)]),
                        output: None,
                    })
                }
                _ => return None,
            };
            Some((i, Said::Agent(item)))
        })
        .collect()
}

/// A message's content parts with their index: a list's objects (a plain string has none).
fn parts(content: &Value) -> impl Iterator<Item = (u64, &Value)> {
    content
        .as_array()
        .into_iter()
        .flatten()
        .zip(0u64..)
        .map(|(p, i)| (i, p))
}

/// A tool result's text: a string as it is, or its text parts joined by a line break (an image part has no text, and is left out).
fn result_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// The ACP `ToolKind` word of a Claude Code tool, by its name; a tool not listed (an MCP server's, a helper) is `other`.
fn tool_kind(name: &str) -> &'static str {
    match name {
        "Bash" | "BashOutput" | "KillShell" | "bash" => "execute",
        "Read" | "NotebookRead" => "read",
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => "edit",
        "Grep" | "Glob" | "LS" => "search",
        "WebFetch" | "WebSearch" => "fetch",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::manifest::Manifest;

    /// The `[reply]` rules of the Claude Code manifest the node ships, so the reader and the manifest agree.
    fn spec() -> ReplySpec {
        let m = Manifest::parse(include_str!("../../../manifests/agents/claude-code.toml"))
            .expect("claude-code manifest");
        m.reply.expect("claude-code [reply]")
    }

    fn read(line: &str) -> Vec<Piece> {
        read_line(
            Format::ClaudeCodeJsonlV1,
            line,
            position(1, 1000).unwrap(),
            &spec(),
        )
    }

    const AT: &str = r#""timestamp":"2026-12-10T10:00:00.000Z""#;

    #[test]
    fn positions_hold_the_file_and_the_offset_and_stay_exact_in_a_window() {
        assert_eq!(position(1, 0), Some(1 << 40));
        assert_eq!(place(position(3, 77).unwrap()), (3, 77));
        assert_eq!(position(0, 0), None, "ordinals start at 1");
        assert_eq!(position(MAX_ORDINAL + 1, 0), None);
        assert_eq!(position(1, MAX_OFFSET + 1), None);
        assert!(position(MAX_ORDINAL, MAX_OFFSET).unwrap() < 1 << 52);
        assert!(position(1, MAX_OFFSET).unwrap() < position(2, 0).unwrap());
        assert_eq!(
            Format::named("claude-code.jsonl.v1"),
            Some(Format::ClaudeCodeJsonlV1)
        );
        assert_eq!(Format::named("codex.rollout.v1"), None);
    }

    #[test]
    fn the_persons_message_is_theirs_and_the_tools_own_notices_are_not() {
        let person = format!(
            r#"{{"type":"user","userType":"external",{AT},"origin":{{"kind":"human"}},"message":{{"role":"user","content":"Fix the parser"}}}}"#
        );
        let got = read(&person);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].said, Said::Person("Fix the parser".into()));
        assert_eq!(got[0].id, position(1, 1000).unwrap());
        assert_eq!(got[0].at_ms, Some(1_796_896_800_000));
        // Text parts are joined by a line break.
        let parts = r#"{"type":"user","userType":"external","message":{"role":"user","content":[{"type":"text","text":"one"},{"type":"text","text":"two"}]}}"#;
        assert_eq!(read(parts)[0].said, Said::Person("one\ntwo".into()));
        for notice in [
            r#"{"type":"user","userType":"external","origin":{"kind":"task-notification"},"message":{"role":"user","content":"done"}}"#,
            r#"{"type":"user","userType":"external","isMeta":true,"message":{"role":"user","content":"skill text"}}"#,
            r#"{"type":"user","userType":"external","isCompactSummary":true,"message":{"role":"user","content":"summary"}}"#,
        ] {
            assert!(read(notice).is_empty(), "{notice}");
        }
    }

    #[test]
    fn the_agents_blocks_are_text_thinking_and_calls_and_its_tools_results_end_them() {
        let text = format!(
            r#"{{"type":"assistant","userType":"external",{AT},"message":{{"id":"msg_1","role":"assistant","content":[{{"type":"text","text":"Reading it."}}]}}}}"#
        );
        assert_eq!(
            read(&text)[0].said,
            Said::Agent(ChatItem::Text("Reading it.".into()))
        );
        let thinking = r#"{"type":"assistant","userType":"external","message":{"role":"assistant","content":[{"type":"thinking","thinking":"Look first.","signature":"sig"}]}}"#;
        assert_eq!(
            read(thinking)[0].said,
            Said::Agent(ChatItem::Thought("Look first.".into()))
        );
        // Thinking whose text the file does not hold (a signature only) gives nothing.
        let hidden = r#"{"type":"assistant","userType":"external","message":{"role":"assistant","content":[{"type":"thinking","thinking":"","signature":"sig"}]}}"#;
        assert!(read(hidden).is_empty());
        let call = r#"{"type":"assistant","userType":"external","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"Read","input":{"file_path":"/w/src/parser.rs"},"caller":{"type":"direct"}}]}}"#;
        let Said::Agent(ChatItem::Tool(t)) = &read(call)[0].said else {
            panic!("a call");
        };
        assert_eq!(t.call_id, "toolu_1");
        assert_eq!(t.tool.as_deref(), Some("Read"));
        assert_eq!(t.kind, "read");
        assert_eq!(t.status, "pending");
        assert_eq!(
            t.arguments_json.as_deref(),
            Some(r#"{"file_path":"/w/src/parser.rs"}"#)
        );
        assert_eq!(t.locations, Some(vec![("/w/src/parser.rs".into(), 0)]));
        assert!(t.output.is_none());
        let done = r#"{"type":"user","userType":"external","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"fn main() {}"}]},"toolUseResult":{"type":"text"}}"#;
        let Said::Agent(ChatItem::Tool(r)) = &read(done)[0].said else {
            panic!("a result");
        };
        assert_eq!(
            (r.call_id.as_str(), r.status.as_str(), r.output.as_deref()),
            ("toolu_1", "completed", Some("fn main() {}"))
        );
        assert!(r.tool.is_none() && r.arguments_json.is_none() && r.kind.is_empty());
        let failed = r#"{"type":"user","userType":"external","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_2","is_error":true,"content":[{"type":"text","text":"exit 1"},{"type":"image","source":{}}]}]}}"#;
        let Said::Agent(ChatItem::Tool(f)) = &read(failed)[0].said else {
            panic!("a failed result");
        };
        assert_eq!(
            (f.status.as_str(), f.output.as_deref()),
            ("failed", Some("exit 1"))
        );
        // A result of only an image has no output to show.
        let image = r#"{"type":"user","userType":"external","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_3","content":[{"type":"image","source":{}}]}]}}"#;
        let Said::Agent(ChatItem::Tool(i)) = &read(image)[0].said else {
            panic!("an image result");
        };
        assert!(i.output.is_none() && i.status == "completed");
    }

    #[test]
    fn several_parts_of_a_line_get_ids_in_order_below_the_next_line() {
        let line = r#"{"type":"assistant","userType":"external","message":{"role":"assistant","content":[{"type":"thinking","thinking":"a"},{"type":"text","text":"b"},{"type":"tool_use","id":"t","name":"Bash","input":{"command":"ls"}}]}}"#;
        let got = read(line);
        let base = position(1, 1000).unwrap();
        assert_eq!(
            got.iter().map(|p| p.id).collect::<Vec<_>>(),
            [base, base + 1, base + 2]
        );
        assert!(base + 2 < base + line.len() as u64);
        let Said::Agent(ChatItem::Tool(t)) = &got[2].said else {
            panic!("a call");
        };
        assert_eq!((t.kind.as_str(), t.locations.as_ref()), ("execute", None));
    }

    #[test]
    fn what_the_format_does_not_know_gives_nothing() {
        for line in [
            // The API's copy of a message (no `userType`), and the tool's own records.
            r#"{"type":"api-request-blob","message":{"role":"assistant","content":[{"type":"text","text":"copy"}]}}"#,
            r#"{"type":"mode","mode":"normal","sessionId":"s"}"#,
            r#"{"type":"ai-title","aiTitle":"t","sessionId":"s"}"#,
            r#"{"type":"system","subtype":"turn_duration","userType":"external"}"#,
            // A helper's own conversation.
            r#"{"type":"assistant","userType":"external","isSidechain":true,"message":{"role":"assistant","content":[{"type":"text","text":"inner"}]}}"#,
            // Parts of kinds this reader does not know, empty text, a call without an id, and lines that do not parse.
            r#"{"type":"assistant","userType":"external","message":{"role":"assistant","content":[{"type":"server_tool_use"},{"type":"text","text":"  "},{"type":"tool_use","name":"Read","input":{}}]}}"#,
            r#"{"type":"user","userType":"external","message":{"role":"user","content":[{"type":"tool_result","content":"no id"}]}}"#,
            "{\"type\":\"assistant\",\"userType\":\"ext",
            "not json",
            "",
        ] {
            assert!(read(line).is_empty(), "{line}");
        }
    }

    /// One line per piece of a session file: its place, its time, who and what (tool fields as `name` `kind` `status`), the text as
    /// JSON.
    fn render(file: &str) -> String {
        let spec = spec();
        let mut out = String::new();
        let mut offset = 0u64;
        for line in file.split_inclusive('\n') {
            let id = position(1, offset).unwrap();
            for p in read_line(Format::ClaudeCodeJsonlV1, line.trim_end(), id, &spec) {
                let (o, off) = place(p.id);
                let what = match &p.said {
                    Said::Person(t) => format!("person {t:?}"),
                    Said::Agent(ChatItem::Text(t)) => format!("text {t:?}"),
                    Said::Agent(ChatItem::Thought(t)) => format!("thought {t:?}"),
                    Said::Agent(ChatItem::Tool(t)) => format!(
                        "tool {} {} {} {} {:?} {:?}",
                        t.call_id,
                        t.tool.as_deref().unwrap_or("-"),
                        if t.kind.is_empty() { "-" } else { &t.kind },
                        t.status,
                        t.arguments_json.as_deref().unwrap_or(""),
                        t.output.as_deref().unwrap_or("")
                    ),
                    Said::Agent(other) => format!("{other:?}"),
                };
                out.push_str(&format!("{o}:{off} {} {what}\n", p.at_ms.unwrap_or(0)));
            }
            offset += line.len() as u64;
        }
        out
    }

    /// The synthetic Claude Code session of ADR-0150's fixture, read whole: the expected pieces are
    /// `manifests/agents/fixtures/claude-code/transcript.pieces` (`AGORA_WRITE_FIXTURES=1` writes it when it is missing).
    #[test]
    fn the_synthetic_session_reads_as_its_expected_pieces() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../manifests/agents/fixtures/claude-code");
        let got = render(&std::fs::read_to_string(dir.join("reply.jsonl")).unwrap());
        let expected = dir.join("transcript.pieces");
        if std::env::var_os("AGORA_WRITE_FIXTURES").is_some() && !expected.exists() {
            std::fs::write(&expected, &got).unwrap();
        }
        assert_eq!(got, std::fs::read_to_string(expected).unwrap());
    }

    #[test]
    fn a_line_gives_at_most_its_bound_of_pieces() {
        let parts = vec![r#"{"type":"text","text":"x"}"#; MAX_PIECES + 10].join(",");
        let line = format!(
            r#"{{"type":"assistant","userType":"external","message":{{"role":"assistant","content":[{parts}]}}}}"#
        );
        assert_eq!(read(&line).len(), MAX_PIECES);
    }
}
