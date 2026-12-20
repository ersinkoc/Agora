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

use crate::host::{ChatItem, PlanItem, ToolItem};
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
    /// Claude Code's JSON lines (`~/.claude/projects/<folder>/<session>.jsonl`; keys checked on 2.1.341, keys only; its `TodoWrite`
    /// input's from the published Agent SDK reference).
    ClaudeCodeJsonlV1,
    /// Codex's rollout files (`~/.codex/sessions/<y>/<m>/<d>/rollout-*.jsonl`; keys checked on 0.164 to 0.175, keys only).
    CodexRolloutV1,
    /// WrongStack's session files (`~/.wrongstack/projects/<project>/sessions/<id>/*.jsonl`; keys checked on 1.8.7, keys only).
    WrongstackJsonlV1,
}

impl Format {
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "claude-code.jsonl.v1" => Some(Self::ClaudeCodeJsonlV1),
            "codex.rollout.v1" => Some(Self::CodexRolloutV1),
            "wrongstack.jsonl.v1" => Some(Self::WrongstackJsonlV1),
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
        Format::CodexRolloutV1 => codex(&record, spec),
        Format::WrongstackJsonlV1 => wrongstack(&record, spec),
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
///   content (a string or text parts), is_error}`, each the end of its call (`failed` when `is_error`, `completed` otherwise). A
///   record of one result that holds Claude Code's own record of an edit (`toolUseResult`) also gives the edit's diff
///   ([`edit_diff`]);
/// - the agent's role: one content block per line in current versions (several in older ones): `text`, `thinking` (with its text; one
///   holding only a signature gives nothing) and `tool_use {id, name, input}`, a call that starts `pending`.
///
/// A helper's own conversation (`isSidechain`) and every other record (the API's copies, modes, titles, file history) give nothing.
///
/// A `TodoWrite` call is a step like any call (its result ends it) and also gives its list as the agent's plan ([`todo_plan`]), after the
/// line's own parts.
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
        let mut said = tool_results(content);
        let results = parts(content)
            .filter(|(_, p)| p.get("type").and_then(Value::as_str) == Some("tool_result"))
            .count();
        let after = match (said.as_slice(), results) {
            ([(i, _)], 1) => Some(i + 1),
            _ => None,
        };
        if let Some((after, diff)) = after.zip(edit_diff(record)) {
            said.push((after, Said::Agent(diff)));
        }
        return said;
    }
    if role != spec.agent {
        return Vec::new();
    }
    let mut said = agent_blocks(content, tool_kind);
    let count = parts(content).count() as u64;
    said.extend(
        parts(content)
            .filter(|(_, p)| {
                p.get("type").and_then(Value::as_str) == Some("tool_use")
                    && p.get("name").and_then(Value::as_str) == Some("TodoWrite")
            })
            .filter_map(|(i, p)| Some((count + i, Said::Agent(todo_plan(p.get("input")?)?)))),
    );
    said
}

/// The most steps a todo list gives; the node keeps 64 of a plan.
const MAX_TODOS: usize = 64;

/// Claude Code's todo list, as its `TodoWrite` call states it whole (`input.todos: [{content, status: pending | in_progress |
/// completed, activeForm}]`; keys from Anthropic's published Agent SDK reference, `TodoWriteInput`, as no session on the project's
/// machines holds one), as the agent's plan with each step's status: a step's text is its `content`, and a status the reference does
/// not name is left out. A list that is not one, an empty one or a step without its text gives no plan, and the call stays a step
/// alone. Claude Code's Task tools (`TaskCreate`, `TaskUpdate`) change one task per call and give none.
fn todo_plan(input: &Value) -> Option<ChatItem> {
    let todos = input.get("todos")?.as_array()?;
    if todos.is_empty() {
        return None;
    }
    let steps = todos
        .iter()
        .take(MAX_TODOS)
        .map(|todo| {
            let status = todo
                .get("status")
                .and_then(Value::as_str)
                .filter(|s| matches!(*s, "pending" | "in_progress" | "completed"))
                .unwrap_or_default();
            Some(PlanItem {
                text: text_of(todo, "content")?,
                status: status.into(),
                priority: String::new(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(ChatItem::PlanSteps(steps))
}

/// Claude Code's own record of an edit, beside the one result in its record: `toolUseResult {filePath, structuredPatch: [{oldStart,
/// oldLines, newStart, newLines, lines}]}` (Edit, and Write over a file that was there), as a diff of that file, each hunk under its
/// `@@` header. Only when every hunk's numbers are numbers and each of its lines is one line with a diff prefix (` `, `+`, `-`, `\`);
/// a file Write made (no hunks), a failed edit (its record is a string) or anything else gives none, and the call is shown without
/// it. The node bounds and redacts the diff as it does every agent's (ADR-0090).
fn edit_diff(record: &Value) -> Option<ChatItem> {
    let edit = record.get("toolUseResult")?;
    let path = text_of(edit, "filePath")?;
    let hunks = edit.get("structuredPatch")?.as_array()?;
    if hunks.is_empty() {
        return None;
    }
    let mut unified_diff = String::new();
    for hunk in hunks {
        let n = |key: &str| hunk.get(key).and_then(Value::as_u64);
        let (old_start, old_lines) = (n("oldStart")?, n("oldLines")?);
        let (new_start, new_lines) = (n("newStart")?, n("newLines")?);
        unified_diff.push_str(&format!(
            "@@ -{old_start},{old_lines} +{new_start},{new_lines} @@\n"
        ));
        for line in hunk.get("lines")?.as_array()? {
            let line = line.as_str()?;
            if !line.starts_with([' ', '+', '-', '\\']) || line.contains(['\n', '\r']) {
                return None;
            }
            unified_diff.push_str(line);
            unified_diff.push('\n');
        }
    }
    Some(ChatItem::Diff { path, unified_diff })
}

/// A message's `tool_result` parts `{tool_use_id, content (a string or text parts), is_error}`, each the end of its call (`failed`
/// when `is_error`, `completed` otherwise).
fn tool_results(content: &Value) -> Vec<(u64, Said)> {
    parts(content)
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
        .collect()
}

/// An agent's message: a string as one text, or its blocks: `text`, `thinking` (with its text; one holding only a signature gives
/// nothing) and `tool_use {id, name, input}`, a call that starts `pending`, of the kind `kind` gives its name.
fn agent_blocks(content: &Value, kind: fn(&str) -> &'static str) -> Vec<(u64, Said)> {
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
                        kind: kind(&tool).into(),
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

/// WrongStack (`wrongstack.jsonl.v1`). Its `message_appended` records (the ones `[reply] select` names) hold one message each, in
/// Claude's shape:
/// - the person's role: tool results (`tool_result` parts, each the end of its call), when the message has any; WrongStack's own
///   notes beside them (text parts) give nothing. Otherwise the person's message ([`person_message`]; the manifest's
///   `person_origin` leaves out the notes WrongStack writes in the person's role, `origin = "runtime"`);
/// - the agent's role: `text`, `thinking` and `tool_use` blocks, its tools named in lower case ([`wrongstack_tool_kind`]).
///
/// Every other record gives nothing: the tool and model events (WrongStack's own copies), and the rewrites of earlier messages
/// (`message_updated`, `messages_replaced`), which add WrongStack's notes or compact the history.
fn wrongstack(record: &Value, spec: &ReplySpec) -> Vec<(u64, Said)> {
    let Some((role, content)) = selected_record(record, spec) else {
        return Vec::new();
    };
    if role == spec.person {
        let has_results = parts(content)
            .any(|(_, p)| p.get("type").and_then(Value::as_str) == Some("tool_result"));
        if has_results {
            return tool_results(content);
        }
        return person_message(record, role, content, spec)
            .map(|text| vec![(0, Said::Person(text))])
            .unwrap_or_default();
    }
    if role != spec.agent {
        return Vec::new();
    }
    agent_blocks(content, wrongstack_tool_kind)
}

/// The ACP `ToolKind` word of a WrongStack tool, by its name; a tool not listed (a skill, the board, memory) is `other`.
fn wrongstack_tool_kind(name: &str) -> &'static str {
    match name {
        "bash" | "exec" | "git" => "execute",
        "read" | "codebase-read-symbol" | "codebase-skeleton" => "read",
        "edit" | "write" => "edit",
        "grep" | "glob" | "search" | "codebase-search" | "tool_search" | "memory_search" => {
            "search"
        }
        "fetch" => "fetch",
        "todo" => "think",
        _ => "other",
    }
}

/// Codex (`codex.rollout.v1`). Each line is `{timestamp, type, payload}`, and only `type = "response_item"` is read, by its
/// `payload.type`:
/// - `message` (the records `[reply] select` names): the person's role gives the person's message ([`person_message`]) unless it is
///   one of Codex's own notices ([`codex_notice`]); the agent's role gives each `[reply] text_type` part (`output_text`, in both its
///   `commentary` and `final_answer` phases) as text; any other role (`developer`) gives nothing;
/// - `reasoning`: its `summary` parts' text as a thought (most hold only `encrypted_content`, and give nothing);
/// - `function_call {name, arguments, call_id}` and `custom_tool_call {name, input, call_id}`: a call that starts `pending`
///   ([`codex_call`]);
/// - `function_call_output` and `custom_tool_call_output {call_id, output}`: the end of that call, `completed`, its output a string
///   or text parts.
///
/// Every other record (the session's and the turn's settings, token counts, events, compactions) gives nothing.
fn codex(record: &Value, spec: &ReplySpec) -> Vec<(u64, Said)> {
    if record.get("type").and_then(Value::as_str) != Some("response_item") {
        return Vec::new();
    }
    let Some(payload) = record.get("payload") else {
        return Vec::new();
    };
    let item = match payload.get("type").and_then(Value::as_str) {
        Some("message") => return codex_message(record, spec),
        Some("reasoning") => {
            let summary = parts(payload.get("summary").unwrap_or(&Value::Null))
                .filter(|(_, p)| p.get("type").and_then(Value::as_str) == Some("summary_text"))
                .filter_map(|(_, p)| text_of(p, "text"))
                .collect::<Vec<_>>();
            if summary.is_empty() {
                return Vec::new();
            }
            ChatItem::Thought(summary.join("\n\n"))
        }
        Some(call @ ("function_call" | "custom_tool_call")) => {
            let Some(call) = codex_call(payload, call == "custom_tool_call") else {
                return Vec::new();
            };
            call
        }
        Some("function_call_output" | "custom_tool_call_output") => {
            let Some(call_id) = text_of(payload, "call_id") else {
                return Vec::new();
            };
            let output = payload
                .get("output")
                .map(codex_output)
                .filter(|t| !t.is_empty());
            ChatItem::Tool(ToolItem {
                call_id,
                status: "completed".into(),
                output,
                ..ToolItem::default()
            })
        }
        _ => return Vec::new(),
    };
    vec![(0, Said::Agent(item))]
}

/// A Codex message: the person's (unless a notice of Codex's own) or the agent's text parts, each a piece.
fn codex_message(record: &Value, spec: &ReplySpec) -> Vec<(u64, Said)> {
    let Some((role, content)) = selected_record(record, spec) else {
        return Vec::new();
    };
    if role == spec.person {
        return person_message(record, role, content, spec)
            .filter(|text| !codex_notice(text))
            .map(|text| (0, Said::Person(text)))
            .into_iter()
            .collect();
    }
    if role != spec.agent {
        return Vec::new();
    }
    parts(content)
        .filter(|(_, p)| p.get("type").and_then(Value::as_str) == Some(spec.text_type.as_str()))
        .filter_map(|(i, p)| Some((i, Said::Agent(ChatItem::Text(text_of(p, &spec.text)?)))))
        .collect()
}

/// Text Codex writes in the person's role that the person did not type: its context blocks (`<environment_context>`, `<skill>` and
/// the like, each opening with a tag) and the project's instructions (`# AGENTS.md instructions`); the same prefixes its `[sessions]
/// title_skip` names.
fn codex_notice(text: &str) -> bool {
    let text = text.trim_start();
    text.starts_with('<') || text.starts_with("# AGENTS.md")
}

/// A Codex call. A `function_call`'s `arguments` (JSON text) are kept as they came. A `custom_tool_call`'s `input` is free text:
/// `apply_patch`'s is a patch (the files it names are the call's locations), and `exec`'s is a JavaScript cell that calls Codex's
/// tools as `tools.<name>(…)` ([`codex_cell`]). Nothing is run or evaluated: the text is only read for what the window can name.
fn codex_call(payload: &Value, custom: bool) -> Option<ChatItem> {
    let call_id = text_of(payload, "call_id")?;
    let name = text_of(payload, "name")?;
    let kind = codex_tool_kind(&name);
    let input = payload.get("input").and_then(Value::as_str).unwrap_or("");
    let (tool, kind, arguments, locations): CallShape = if !custom {
        let arguments = payload
            .get("arguments")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .map(str::to_string);
        (name, kind, arguments, None)
    } else if name == "exec" {
        codex_cell(input)
    } else if name == "apply_patch" {
        let (arguments, locations) = patch_arguments(input);
        (name, kind, arguments, locations)
    } else {
        let arguments =
            (!input.trim().is_empty()).then(|| serde_json::json!({ "input": input }).to_string());
        (name, kind, arguments, None)
    };
    Some(ChatItem::Tool(ToolItem {
        call_id,
        kind: kind.into(),
        tool: Some(tool),
        arguments_json: arguments,
        status: "pending".into(),
        locations,
        output: None,
    }))
}

/// What a Codex call shows: the tool's name, its ACP `ToolKind` word, its arguments (JSON text) and the files it names.
type CallShape = (
    String,
    &'static str,
    Option<String>,
    Option<Vec<(String, u32)>>,
);

/// An `exec` cell, read for the window: a cell that calls one tool is shown as that tool (`exec_command` with its command, when the
/// cell gives it as a plain string; `apply_patch` with its files); a cell that runs only commands, each a plain string, is shown as
/// `exec` with those commands, one per line; any other cell as `exec` with its code.
fn codex_cell(code: &str) -> CallShape {
    let calls = tool_calls(code);
    // Each call's own text: from its `(` to the next call (a property it does not give is never taken from the next one).
    let ends = calls.iter().skip(1).map(|(_, at)| *at).chain([code.len()]);
    let commands = calls
        .iter()
        .zip(ends)
        .filter(|((name, _), _)| *name == "exec_command")
        .map(|((_, at), end)| js_property_string(&code[*at..end], "cmd"))
        .collect::<Option<Vec<_>>>()
        .filter(|c| !c.is_empty() && c.len() == calls.len());
    if let [(name, _)] = calls.as_slice() {
        match *name {
            "exec_command" => {
                if let Some([command]) = commands.as_deref() {
                    let arguments = serde_json::json!({ "cmd": command }).to_string();
                    return ("exec_command".into(), "execute", Some(arguments), None);
                }
            }
            "apply_patch" => {
                let (arguments, locations) = patch_arguments(code);
                return ("apply_patch".into(), "edit", arguments, locations);
            }
            other => {
                let arguments = serde_json::json!({ "code": code }).to_string();
                return (other.into(), codex_tool_kind(other), Some(arguments), None);
            }
        }
    }
    if let Some(commands) = commands {
        let arguments = serde_json::json!({ "cmd": commands.join("\n") }).to_string();
        return ("exec".into(), "execute", Some(arguments), None);
    }
    let arguments =
        (!code.trim().is_empty()).then(|| serde_json::json!({ "code": code }).to_string());
    ("exec".into(), codex_tool_kind("exec"), arguments, None)
}

/// The `tools.<name>(` calls in a cell, in order, each with the byte offset just past its `(`. A name is an identifier, and a `tools`
/// that ends a longer name (`mytools.x(`) or follows a dot is not Codex's.
fn tool_calls(code: &str) -> Vec<(&str, usize)> {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(found) = code[from..].find("tools.") {
        let start = from + found;
        from = start + "tools.".len();
        if code[..start]
            .chars()
            .next_back()
            .is_some_and(|c| ident(c) || c == '.')
        {
            continue;
        }
        let rest = &code[from..];
        let len = rest.find(|c: char| !ident(c)).unwrap_or(rest.len());
        if len == 0 {
            continue;
        }
        let after = rest[len..].trim_start();
        if after.starts_with('(') {
            let open = code.len() - after.len() + 1;
            out.push((&rest[..len], open));
        }
    }
    out
}

/// The value of `key` when it is the first such property after `from` and a plain string literal (`"…"`, `'…'`, or a template with
/// no `${…}`), with its escapes read; `None` for anything else (a variable, an expression, a template with a placeholder).
fn js_property_string(from: &str, key: &str) -> Option<String> {
    let mut at = 0;
    loop {
        let found = from[at..].find(key)? + at;
        at = found + key.len();
        let before = from[..found].chars().next_back();
        if before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$') {
            continue;
        }
        let mut rest = &from[at..];
        if let Some(quote) = before.filter(|c| matches!(c, '"' | '\'')) {
            match rest.strip_prefix(quote) {
                Some(after) => rest = after,
                None => continue,
            }
        }
        let Some(value) = rest.trim_start().strip_prefix(':') else {
            continue;
        };
        return js_string(value.trim_start());
    }
}

/// A JavaScript string literal at the start of `text`, its escapes read.
fn js_string(text: &str) -> Option<String> {
    let mut chars = text.chars();
    let quote = chars.next().filter(|q| matches!(q, '"' | '\'' | '`'))?;
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            c if c == quote => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                '0' => out.push('\0'),
                'x' => {
                    let hex: String = chars.by_ref().take(2).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                'u' => {
                    let hex: String = if chars.clone().next() == Some('{') {
                        chars.next();
                        chars.by_ref().take_while(|&c| c != '}').collect()
                    } else {
                        chars.by_ref().take(4).collect()
                    };
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                '\n' => {}
                other => out.push(other),
            },
            '$' if quote == '`' && chars.clone().next() == Some('{') => return None,
            '\n' if quote != '`' => return None,
            c => out.push(c),
        }
    }
    None
}

/// A patch's files (`*** Add File:`, `*** Update File:`, `*** Delete File:` and `*** Move to:` lines) as the call's locations, and
/// its arguments for the window: the first file and the whole patch.
fn patch_arguments(patch: &str) -> (Option<String>, Option<Vec<(String, u32)>>) {
    let files = patch
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            [
                "*** Add File:",
                "*** Update File:",
                "*** Delete File:",
                "*** Move to:",
            ]
            .iter()
            .find_map(|head| line.strip_prefix(*head))
            .map(|path| path.trim().to_string())
            .filter(|path| !path.is_empty())
        })
        .collect::<Vec<_>>();
    let arguments = match files.first() {
        Some(first) => serde_json::json!({ "patch": patch, "path": first }),
        None if patch.trim().is_empty() => return (None, None),
        None => serde_json::json!({ "patch": patch }),
    };
    let locations = (!files.is_empty()).then(|| files.into_iter().map(|f| (f, 0)).collect());
    (Some(arguments.to_string()), locations)
}

/// A Codex call's output: a string as it is, or its text parts joined by a line break (an image part is left out).
fn codex_output(output: &Value) -> String {
    match output {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter(|p| {
                matches!(
                    p.get("type").and_then(Value::as_str),
                    Some("input_text" | "output_text" | "text")
                )
            })
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// The ACP `ToolKind` word of a Codex tool, by its name; a tool not listed (an MCP server's, a helper's) is `other`.
fn codex_tool_kind(name: &str) -> &'static str {
    match name {
        "exec_command" | "shell" | "local_shell" | "write_stdin" | "exec" => "execute",
        "apply_patch" => "edit",
        "view_image" => "read",
        "web_search" | "web__run" => "fetch",
        "update_plan" => "think",
        _ => "other",
    }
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
        "TodoWrite" => "think",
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
        assert_eq!(
            Format::named("codex.rollout.v1"),
            Some(Format::CodexRolloutV1)
        );
        assert_eq!(
            Format::named("wrongstack.jsonl.v1"),
            Some(Format::WrongstackJsonlV1)
        );
        assert_eq!(Format::named("opencode.v1"), None);
        // Every format the manifest takes has its reader here.
        for (name, _) in crate::manifest::TRANSCRIPT_FORMATS {
            assert!(Format::named(name).is_some(), "{name}");
        }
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

    /// t-12000: a `TodoWrite` call is its step (a `think`, its result ends it) and its whole list the agent's plan, numbered after the
    /// line's parts; a list that is not one gives the step alone (keys: the Agent SDK's published `TodoWriteInput`, synthetic here).
    #[test]
    fn a_todo_list_is_the_agents_plan_beside_its_step() {
        let todo = |todos: &str| {
            format!(
                r#"{{"type":"assistant","userType":"external","message":{{"role":"assistant","content":[{{"type":"tool_use","id":"toolu_9","name":"TodoWrite","input":{{"todos":{todos}}}}}]}}}}"#
            )
        };
        let line = todo(
            r#"[{"content":"Read the parser","status":"completed","activeForm":"Reading the parser"},{"content":"Fix the off-by-one","status":"in_progress","activeForm":"Fixing it"},{"content":"Run the tests","status":"pending","activeForm":"Running the tests"},{"content":"Ship it","status":"blocked","activeForm":"Shipping"}]"#,
        );
        let got = read(&line);
        assert_eq!(got.len(), 2, "{got:?}");
        let Said::Agent(ChatItem::Tool(t)) = &got[0].said else {
            panic!("the step first: {got:?}");
        };
        assert_eq!((t.call_id.as_str(), t.kind.as_str()), ("toolu_9", "think"));
        let step = |text: &str, status: &str| PlanItem {
            text: text.into(),
            status: status.into(),
            priority: String::new(),
        };
        assert_eq!(
            got[1].said,
            Said::Agent(ChatItem::PlanSteps(vec![
                step("Read the parser", "completed"),
                step("Fix the off-by-one", "in_progress"),
                step("Run the tests", "pending"),
                step("Ship it", ""),
            ]))
        );
        assert_eq!(got[1].id, got[0].id + 1, "after the line's one part");
        // Its result ends the step, as any call's does.
        let result = r#"{"type":"user","userType":"external","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_9","content":"Todos have been modified"}]}}"#;
        let Said::Agent(ChatItem::Tool(t)) = &read(result)[0].said else {
            panic!("a result");
        };
        assert_eq!(
            (t.call_id.as_str(), t.status.as_str()),
            ("toolu_9", "completed")
        );
        // A list that is not one, an empty one or a step with no text gives the step alone.
        for todos in [
            r#""Read the parser""#,
            "[]",
            r#"[{"content":"Read it","status":"pending"},{"status":"pending"}]"#,
            r#"[{"content":"  ","status":"pending"}]"#,
            r#"[{"content":7}]"#,
        ] {
            let got = read(&todo(todos));
            assert_eq!(got.len(), 1, "{todos}: {got:?}");
            assert!(
                matches!(got[0].said, Said::Agent(ChatItem::Tool(_))),
                "{todos}"
            );
        }
        // A list longer than a plan keeps its first 64 steps.
        let long = (0..100)
            .map(|i| format!(r#"{{"content":"step {i}","status":"pending"}}"#))
            .collect::<Vec<_>>()
            .join(",");
        let Said::Agent(ChatItem::PlanSteps(steps)) = &read(&todo(&format!("[{long}]")))[1].said
        else {
            panic!("a plan");
        };
        assert_eq!(steps.len(), 64);
        // Another tool's list (a helper's own todo, a Task tool) is no plan.
        let task = r#"{"type":"assistant","userType":"external","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_8","name":"TaskCreate","input":{"subject":"Run the tests","description":"all of them"}}]}}"#;
        assert_eq!(read(task).len(), 1);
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
    fn render(format: Format, spec: &ReplySpec, file: &str) -> String {
        let mut out = String::new();
        let mut offset = 0u64;
        for line in file.split_inclusive('\n') {
            let id = position(1, offset).unwrap();
            for p in read_line(format, line.trim_end(), id, spec) {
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
                    Said::Agent(ChatItem::Diff { path, unified_diff }) => {
                        format!("diff {path:?} {unified_diff:?}")
                    }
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
        let got = render(
            Format::ClaudeCodeJsonlV1,
            &spec(),
            &std::fs::read_to_string(dir.join("reply.jsonl")).unwrap(),
        );
        let expected = dir.join("transcript.pieces");
        if std::env::var_os("AGORA_WRITE_FIXTURES").is_some() && !expected.exists() {
            std::fs::write(&expected, &got).unwrap();
        }
        assert_eq!(got, std::fs::read_to_string(expected).unwrap());
    }

    /// t-5520 (3): a synthetic Claude Code session of edits: an Edit of two hunks and a Write over a file give their diffs after the
    /// call's end; a Write that made the file, a hunk whose numbers are not numbers, a line with no diff prefix, a failed edit, two
    /// results in one record and a helper's edit give none. The expected pieces are `manifests/agents/fixtures/claude-code/edits.pieces`
    /// (`AGORA_WRITE_FIXTURES=1` writes it when it is missing).
    #[test]
    fn a_synthetic_session_of_edits_reads_with_its_diffs() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../manifests/agents/fixtures/claude-code");
        let got = render(
            Format::ClaudeCodeJsonlV1,
            &spec(),
            &std::fs::read_to_string(dir.join("edits.jsonl")).unwrap(),
        );
        let expected = dir.join("edits.pieces");
        if std::env::var_os("AGORA_WRITE_FIXTURES").is_some() && !expected.exists() {
            std::fs::write(&expected, &got).unwrap();
        }
        assert_eq!(got, std::fs::read_to_string(expected).unwrap());
        assert_eq!(got.matches(" diff ").count(), 2, "{got}");
    }

    /// The `[reply]` rules of the Codex manifest the node ships.
    fn codex_spec() -> ReplySpec {
        let m = Manifest::parse(include_str!("../../../manifests/agents/codex.toml"))
            .expect("codex manifest");
        assert_eq!(
            m.transcript.expect("codex [transcript]").format,
            "codex.rollout.v1"
        );
        m.reply.expect("codex [reply]")
    }

    fn codex(line: &str) -> Vec<Piece> {
        read_line(
            Format::CodexRolloutV1,
            line,
            position(1, 1000).unwrap(),
            &codex_spec(),
        )
    }

    /// A synthetic Codex session, read whole: the person's message after Codex's own notices, a reasoning summary, text, and calls
    /// in each shape (a one-command cell, a patch cell, a function call, a cell of two commands, a command built at run time) with
    /// their outputs. The expected pieces are `manifests/agents/fixtures/codex/transcript.pieces` (`AGORA_WRITE_FIXTURES=1` writes it
    /// when it is missing).
    #[test]
    fn the_synthetic_codex_session_reads_as_its_expected_pieces() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../manifests/agents/fixtures/codex");
        let got = render(
            Format::CodexRolloutV1,
            &codex_spec(),
            &std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap(),
        );
        let expected = dir.join("transcript.pieces");
        if std::env::var_os("AGORA_WRITE_FIXTURES").is_some() && !expected.exists() {
            std::fs::write(&expected, &got).unwrap();
        }
        assert_eq!(got, std::fs::read_to_string(expected).unwrap());
    }

    /// A synthetic WrongStack session, read whole with the shipped manifest's rules: the person's message (WrongStack's own note in
    /// the person's role aside, and one from an older version without `origin` kept), thinking (one holding only a signature gives
    /// nothing), text, calls by their lower-case names with their results (one failed; a note beside results gives nothing), and
    /// the records that give nothing (tool and model events, `message_updated`, `messages_replaced`). The expected pieces are
    /// `manifests/agents/fixtures/wrongstack/transcript.pieces` (`AGORA_WRITE_FIXTURES=1` writes it when it is missing).
    #[test]
    fn the_synthetic_wrongstack_session_reads_as_its_expected_pieces() {
        let m = Manifest::parse(include_str!("../../../manifests/agents/wrongstack.toml"))
            .expect("wrongstack manifest");
        assert_eq!(
            m.transcript.expect("wrongstack [transcript]").format,
            "wrongstack.jsonl.v1"
        );
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../manifests/agents/fixtures/wrongstack");
        let got = render(
            Format::WrongstackJsonlV1,
            &m.reply.expect("wrongstack [reply]"),
            &std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap(),
        );
        let expected = dir.join("transcript.pieces");
        if std::env::var_os("AGORA_WRITE_FIXTURES").is_some() && !expected.exists() {
            std::fs::write(&expected, &got).unwrap();
        }
        assert_eq!(got, std::fs::read_to_string(expected).unwrap());
    }

    #[test]
    fn codex_notices_and_other_roles_and_records_give_nothing() {
        let user = |text: &str| {
            format!(
                r#"{{"timestamp":"2026-12-10T10:00:00.000Z","type":"response_item","payload":{{"type":"message","role":"user","content":[{{"type":"input_text","text":{}}}]}}}}"#,
                serde_json::Value::String(text.into())
            )
        };
        assert_eq!(
            codex(&user("Fix it"))[0].said,
            Said::Person("Fix it".into())
        );
        for notice in [
            "<environment_context>\n</environment_context>",
            "  <skill>\nname</skill>",
            "<codex_internal_context source=\"x\">y</codex_internal_context>",
            "# AGENTS.md instructions for /w",
        ] {
            assert!(codex(&user(notice)).is_empty(), "{notice}");
        }
        for line in [
            r#"{"type":"response_item","payload":{"type":"message","role":"developer","content":[{"type":"input_text","text":"rules"}]}}"#,
            r#"{"type":"response_item","payload":{"type":"reasoning","summary":[],"encrypted_content":"x"}}"#,
            r#"{"type":"response_item","payload":{"type":"function_call","name":"shell","arguments":"{}"}}"#,
            r#"{"type":"response_item","payload":{"type":"function_call_output","output":"no id"}}"#,
            r#"{"type":"event_msg","payload":{"type":"agent_message","message":"copy"}}"#,
            r#"{"type":"session_meta","payload":{"cwd":"/w"}}"#,
            r#"{"type":"response_item"}"#,
            "not json",
        ] {
            assert!(codex(line).is_empty(), "{line}");
        }
    }

    #[test]
    fn a_codex_cell_is_read_never_run() {
        let call = |input: &str| {
            let line = format!(
                r#"{{"type":"response_item","payload":{{"type":"custom_tool_call","name":"exec","call_id":"c","input":{}}}}}"#,
                serde_json::Value::String(input.into())
            );
            let Said::Agent(ChatItem::Tool(t)) = codex(&line).remove(0).said else {
                panic!("a call");
            };
            (
                t.tool.unwrap_or_default(),
                t.kind,
                t.arguments_json.unwrap_or_default(),
            )
        };
        let shown = |tool: &str, kind: &str, arguments: serde_json::Value| {
            (tool.to_string(), kind.to_string(), arguments.to_string())
        };
        // A plain string's escapes are read.
        assert_eq!(
            call(r#"text(await tools.exec_command({cmd: "printf 'a\tb\n' \"q\" A \x42 \u{43}"}))"#),
            shown(
                "exec_command",
                "execute",
                serde_json::json!({ "cmd": "printf 'a\tb\n' \"q\" A B C" })
            )
        );
        // A four-digit `\u` escape (built here, so this file holds none).
        let four = format!(r#"tools.exec_command({{cmd: "\u{}"}})"#, "0041");
        assert_eq!(call(&four).2, serde_json::json!({ "cmd": "A" }).to_string());
        // A shorthand `cmd` in one call never takes the next call's.
        let shorthand =
            "const cmd = 'ls'; await tools.exec_command({cmd}); await tools.exec_command({cmd: 'pwd'});";
        assert_eq!(
            call(shorthand),
            shown("exec", "execute", serde_json::json!({ "code": shorthand }))
        );
        // One other tool is shown by its name; `mytools.` and `x.tools.` are not Codex's tools.
        let mesh = "text(await tools.mcp__agora_mesh__inbox({}));";
        assert_eq!(
            call(mesh),
            shown(
                "mcp__agora_mesh__inbox",
                "other",
                serde_json::json!({ "code": mesh })
            )
        );
        assert_eq!(
            call("mytools.exec_command({cmd: 'ls'}); x.tools.run();").0,
            "exec"
        );
        // An unterminated string, or one that runs past its line, is no command; an escaped line break is one.
        assert_eq!(call("tools.exec_command({cmd: 'ls})").0, "exec");
        assert_eq!(call("tools.exec_command({cmd: 'l\ns'})").0, "exec");
        assert_eq!(
            call(r"tools.exec_command({cmd: 'l\ns'})").2,
            serde_json::json!({ "cmd": "l\ns" }).to_string()
        );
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
