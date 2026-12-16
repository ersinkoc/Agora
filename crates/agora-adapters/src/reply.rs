//! ADR-0150: a terminal agent's last reply, read from the session file it writes itself (the manifest's `[reply]`). The node hands this
//! module the lines of the file its usage reader bound to the agent's run (the newest lines last); it finds the person's last message
//! that has text in it and joins the agent's text after it. Thinking, tool calls and tool output are never part of it.

use serde_json::Value;

use crate::manifest::ReplySpec;

/// The longest reply handed out, in bytes of UTF-8 (ADR-0150).
pub const MAX_REPLY_BYTES: usize = 256 * 1024;

/// The agent's last reply: its text, whether it was cut at [`MAX_REPLY_BYTES`], and the time of the last of it (`None` when the file
/// does not say).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub text: String,
    pub cut: bool,
    pub at_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyState {
    /// There is neither a person turn nor a reply in the part of the file that was read.
    Empty,
    /// There is no reply after the person's turn, or a truncated tail leaves the turn's start unknown.
    Pending,
    Ready(Reply),
}

fn at<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(v, |v, key| v.get(key))
}

/// The text parts of a message, in order: each part whose `type` matches the role's text type, its text at `text_path`. A message
/// whose content is a plain string is one text part.
fn text_parts<'a>(message_parts: &'a Value, text_type: &str, text_path: &str) -> Vec<&'a str> {
    match message_parts {
        Value::String(s) => vec![s.as_str()],
        Value::Array(parts) => parts
            .iter()
            .filter(|p| p.get("type").and_then(Value::as_str) == Some(text_type))
            .filter_map(|p| at(p, text_path).and_then(Value::as_str))
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether a record in the person's role is the person's own: not one `person_origin` names another origin for (a record without
/// that path is the person's, as older versions write none), and not one where a `person_skip_flags` path holds `true`.
fn is_the_persons(record: &Value, spec: &ReplySpec) -> bool {
    let other_origin = spec.person_origin.as_ref().is_some_and(|o| {
        at(record, &o.path).is_some_and(|v| v.as_str() != Some(o.equals.as_str()))
    });
    let flagged = spec
        .person_skip_flags
        .iter()
        .any(|f| at(record, f) == Some(&Value::Bool(true)));
    !other_origin && !flagged
}

/// The record a line holds when it is one `select` names, with its role and content.
fn selected<'a>(record: &'a Value, spec: &ReplySpec) -> Option<(&'a str, &'a Value)> {
    if at(record, &spec.select.path).and_then(Value::as_str) != Some(spec.select.equals.as_str()) {
        return None;
    }
    let role = at(record, &spec.role)
        .and_then(Value::as_str)
        .unwrap_or_default();
    Some((role, at(record, &spec.parts).unwrap_or(&Value::Null)))
}

/// Whether a message's content holds a part of the `person_result_type` the manifest names (engine 30): tool output.
fn holds_results(content: &Value, spec: &ReplySpec) -> bool {
    let Some(result_type) = spec.person_result_type.as_deref() else {
        return false;
    };
    content.as_array().is_some_and(|parts| {
        parts
            .iter()
            .any(|p| p.get("type").and_then(Value::as_str) == Some(result_type))
    })
}

/// Whether a selected record of `role` with `content` starts a turn: the person's own message with text in it. A notice the tool
/// wrote in the person's role (engine 16), one carrying only tool output, or one holding tool output beside a note of the tool's
/// (engine 30) does not.
fn person_turn(record: &Value, role: &str, content: &Value, spec: &ReplySpec) -> bool {
    let person_text_type = spec.person_text_type.as_deref().unwrap_or(&spec.text_type);
    role == spec.person
        && is_the_persons(record, spec)
        && !holds_results(content, spec)
        && text_parts(content, person_text_type, &spec.text)
            .iter()
            .any(|t| !t.trim().is_empty())
}

/// ADR-0168: the record `select` names in a parsed line, with its role and content (`None` for any other record), for the Chat view's
/// readers ([`crate::transcript`]), which read every record of the file by the same rules as the reply.
pub fn selected_record<'a>(record: &'a Value, spec: &ReplySpec) -> Option<(&'a str, &'a Value)> {
    selected(record, spec)
}

/// ADR-0168: the person's text in a parsed record of the person's role when it starts a turn ([`starts_turn`]'s rules), its text
/// parts joined by a line break, as the Chat view shows the person's message.
pub fn person_message(
    record: &Value,
    role: &str,
    content: &Value,
    spec: &ReplySpec,
) -> Option<String> {
    if !person_turn(record, role, content, spec) {
        return None;
    }
    let person_text_type = spec.person_text_type.as_deref().unwrap_or(&spec.text_type);
    Some(text_parts(content, person_text_type, &spec.text).join("\n"))
}

/// Whether `line` holds a message that starts a turn, by the reader's own rules: the node looks for the last one further back than
/// the tail it reads at once, so a long turn's reply is still read from its start.
pub fn starts_turn(line: &str, spec: &ReplySpec) -> bool {
    let Ok(record) = serde_json::from_str::<Value>(line) else {
        return false;
    };
    selected(&record, spec).is_some_and(|(role, content)| person_turn(&record, role, content, spec))
}

/// ADR-0154: the person's text in `line` when it holds a message that starts a turn (by [`starts_turn`]'s rules), its text parts
/// joined by a space; a session's first such message is its title.
pub fn person_text(line: &str, spec: &ReplySpec) -> Option<String> {
    let record = serde_json::from_str::<Value>(line).ok()?;
    let (role, content) = selected(&record, spec)?;
    if !person_turn(&record, role, content, spec) {
        return None;
    }
    let person_text_type = spec.person_text_type.as_deref().unwrap_or(&spec.text_type);
    Some(text_parts(content, person_text_type, &spec.text).join(" "))
}

/// The last reply in a session's lines (oldest first), or whether there is a pending turn or no turn.
pub fn last_reply<S: AsRef<str>>(
    lines: impl IntoIterator<Item = S>,
    spec: &ReplySpec,
) -> ReplyState {
    last_reply_in_tail(lines, spec, false)
}

/// Read a session tail. When the prefix was omitted, a reply needs a person turn within the tail.
/// A first line cut by reading only the end of a file is skipped if it is not JSON.
pub fn last_reply_in_tail<S: AsRef<str>>(
    lines: impl IntoIterator<Item = S>,
    spec: &ReplySpec,
    prefix_missing: bool,
) -> ReplyState {
    let mut parts: Vec<String> = Vec::new();
    // The joined length of `parts` (with their separators). Once it is past the cap the rest of the turn's text is not kept: the reply
    // is cut there anyway, so a turn of tens of MiB holds the reply and one line, not every part and then their join (F2416).
    let mut joined = 0usize;
    let mut at_ms = None;
    let mut seen_person = false;
    for line in lines {
        let Ok(record) = serde_json::from_str::<Value>(line.as_ref()) else {
            continue;
        };
        let Some((role, content)) = selected(&record, spec) else {
            continue;
        };
        if role == spec.person {
            // A message of the person's with text starts a new reply; a notice the tool wrote in the person's role (engine 16) or
            // one carrying only tool output (some tools send it as the person's) neither starts one nor ends one.
            if person_turn(&record, role, content, spec) {
                seen_person = true;
                parts.clear();
                joined = 0;
                at_ms = None;
            }
        } else if role == spec.agent && (!prefix_missing || seen_person) {
            let mut added = false;
            for t in text_parts(content, &spec.text_type, &spec.text)
                .into_iter()
                .filter(|t| !t.trim().is_empty())
            {
                if joined <= MAX_REPLY_BYTES {
                    let t = t.trim_end();
                    joined += t.len() + if parts.is_empty() { 0 } else { 2 };
                    parts.push(t.to_string());
                }
                added = true;
            }
            if added && !spec.time.is_empty() {
                at_ms = at(&record, &spec.time)
                    .and_then(Value::as_str)
                    .and_then(crate::usage::parse_rfc3339_ms)
                    .or(at_ms);
            }
        }
    }
    if parts.is_empty() {
        return if seen_person || prefix_missing {
            ReplyState::Pending
        } else {
            ReplyState::Empty
        };
    }
    let mut text = parts.join("\n\n");
    let cut = text.len() > MAX_REPLY_BYTES;
    if cut {
        let mut end = MAX_REPLY_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    ReplyState::Ready(Reply { text, cut, at_ms })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::manifest::UsageSelect;

    fn spec() -> ReplySpec {
        ReplySpec {
            select: UsageSelect {
                path: "type".into(),
                equals: "message_appended".into(),
            },
            role: "message.role".into(),
            person: "user".into(),
            agent: "assistant".into(),
            parts: "message.content".into(),
            text_type: "text".into(),
            person_text_type: None,
            text: "text".into(),
            time: "ts".into(),
            person_origin: None,
            person_skip_flags: Vec::new(),
            person_result_type: None,
        }
    }

    fn msg(role: &str, parts: &str, ts: &str) -> String {
        format!(
            r#"{{"type":"message_appended","ts":"{ts}","message":{{"role":"{role}","content":[{parts}]}}}}"#
        )
    }
    const T: &str = r#"{"type":"text","text":"#;

    /// The agent's text after the person's last message with text, joined in order; thinking, tool calls and tool output are left
    /// out, a tool result sent as the person's does not start a new reply, and the time is that of the last text.
    #[test]
    fn the_last_reply_is_the_agents_text_after_the_persons_last_words() {
        let lines = [
            msg(
                "user",
                &format!(r#"{T}"first question"}}"#),
                "2026-12-03T10:00:00.000Z",
            ),
            msg(
                "assistant",
                &format!(r#"{T}"old answer"}}"#),
                "2026-12-03T10:00:01.000Z",
            ),
            msg(
                "user",
                &format!(r#"{T}"fix the parser"}}"#),
                "2026-12-03T10:01:00.000Z",
            ),
            msg(
                "assistant",
                &format!(
                    r#"{{"type":"thinking","thinking":"secret plan"}},{T}"Looking at it."}},{{"type":"tool_use","id":"t1","name":"read","input":{{}}}}"#
                ),
                "2026-12-03T10:01:01.000Z",
            ),
            msg(
                "user",
                r#"{"type":"tool_result","tool_use_id":"t1","content":"file text"}"#,
                "2026-12-03T10:01:02.000Z",
            ),
            r#"{"type":"tool_call_end","id":"t1"}"#.to_string(),
            msg(
                "assistant",
                &format!(r#"{T}"Done: the parser reads --verbose.\n"}}"#),
                "2026-12-03T10:01:05.000Z",
            ),
        ];
        let ReplyState::Ready(r) = last_reply(lines.iter().map(String::as_str), &spec()) else {
            panic!("expected a reply");
        };
        assert_eq!(
            r.text,
            "Looking at it.\n\nDone: the parser reads --verbose."
        );
        assert!(!r.cut);
        assert_eq!(
            r.at_ms,
            crate::usage::parse_rfc3339_ms("2026-12-03T10:01:05.000Z")
        );
        assert!(
            !r.text.contains("secret plan")
                && !r.text.contains("file text")
                && !r.text.contains("old answer")
        );
    }

    /// No reply yet (the person spoke last), nothing at all, and a first line cut by a tail read: none, none, and the rest still read.
    #[test]
    fn there_is_no_reply_until_the_agent_wrote_text_after_the_person() {
        let asked = [
            msg("assistant", &format!(r#"{T}"hi"}}"#), "x"),
            msg("user", &format!(r#"{T}"now this"}}"#), "x"),
        ];
        assert_eq!(
            last_reply(asked.iter().map(String::as_str), &spec()),
            ReplyState::Pending
        );
        assert_eq!(
            last_reply(std::iter::empty::<&str>(), &spec()),
            ReplyState::Empty
        );
        let tail = [
            "e\":\"half a line\"}}".to_string(),
            msg("assistant", &format!(r#"{T}"after the cut"}}"#), "x"),
        ];
        let ReplyState::Ready(r) = last_reply(tail.iter().map(String::as_str), &spec()) else {
            panic!("expected a reply");
        };
        assert_eq!((r.text.as_str(), r.at_ms), ("after the cut", None));
    }

    /// Engine 30 (t-5520 S4b): a message of the person's role holding tool output with a note of the tool's beside it (WrongStack's
    /// shape, no origin) neither starts a reply nor ends one; without `person_result_type` it still does, as before.
    #[test]
    fn a_note_beside_tool_output_does_not_start_a_reply() {
        let lines = [
            msg("user", &format!(r#"{T}"go"}}"#), "x"),
            msg("assistant", &format!(r#"{T}"First."}}"#), "x"),
            msg(
                "user",
                &format!(r#"{{"type":"tool_result","content":"ok"}},{T}"[2 matches]"}}"#),
                "x",
            ),
            msg("assistant", &format!(r#"{T}"Done."}}"#), "x"),
        ];
        let read = |spec: &ReplySpec| last_reply(lines.iter().map(String::as_str), spec);
        let told = ReplySpec {
            person_result_type: Some("tool_result".into()),
            ..spec()
        };
        let ReplyState::Ready(r) = read(&told) else {
            panic!("expected a reply");
        };
        assert_eq!(r.text, "First.\n\nDone.");
        assert!(!starts_turn(&lines[2], &told) && starts_turn(&lines[0], &told));
        let ReplyState::Ready(r) = read(&spec()) else {
            panic!("expected a reply");
        };
        assert_eq!(r.text, "Done.", "without the rule the note starts a turn");
    }

    /// A reply over 256 KiB is cut on a character boundary and says so.
    #[test]
    fn a_long_reply_is_cut_on_a_character_boundary() {
        let long = "é".repeat(MAX_REPLY_BYTES);
        let lines = [
            msg("user", &format!(r#"{T}"go"}}"#), "x"),
            msg("assistant", &format!(r#"{T}"{long}"}}"#), "x"),
        ];
        let ReplyState::Ready(r) = last_reply(lines.iter().map(String::as_str), &spec()) else {
            panic!("expected a reply");
        };
        assert!(r.cut && r.text.len() <= MAX_REPLY_BYTES && r.text.chars().all(|c| c == 'é'));
    }

    /// Engine 16: a tool's own notices in the person's role (Claude Code's shapes: a background task's end, a helper's report marked
    /// `isMeta`, a skill's text marked `isMeta` without an origin, a compaction summary) neither start a reply nor end one; the
    /// person's own message does, and so does one without an origin (older versions write none) unless it is flagged.
    #[test]
    fn notices_the_tool_writes_as_the_person_do_not_start_a_reply() {
        let told = ReplySpec {
            select: UsageSelect {
                path: "userType".into(),
                equals: "external".into(),
            },
            role: "message.role".into(),
            parts: "message.content".into(),
            time: "timestamp".into(),
            person_origin: Some(UsageSelect {
                path: "origin.kind".into(),
                equals: "human".into(),
            }),
            person_skip_flags: vec!["isMeta".into(), "isCompactSummary".into()],
            ..spec()
        };
        let person = |extra: &str, text: &str| {
            format!(
                r#"{{"type":"user","userType":"external"{extra},"message":{{"role":"user","content":"{text}"}}}}"#
            )
        };
        let agent = |text: &str| {
            format!(
                r#"{{"type":"assistant","userType":"external","message":{{"role":"assistant","content":[{{"type":"text","text":"{text}"}}]}}}}"#
            )
        };
        let read =
            |lines: &[String], spec: &ReplySpec| last_reply(lines.iter().map(String::as_str), spec);
        let human = r#","origin":{"kind":"human"}"#;
        for notice in [
            r#","origin":{"kind":"task-notification","producer":"session-task"}"#,
            r#","isMeta":true,"origin":{"kind":"peer","name":"general-purpose"}"#,
            r#","isMeta":true,"origin":{"kind":"auto-continuation"}"#,
            r#","isMeta":true"#,
            r#","isCompactSummary":true,"isVisibleInTranscriptOnly":true"#,
        ] {
            let lines = [
                person(human, "check the build"),
                agent("Started the build."),
                person(notice, "the tool's notice"),
                agent("The build passed."),
            ];
            let ReplyState::Ready(r) = read(&lines, &told) else {
                panic!("expected a reply past {notice}");
            };
            assert_eq!(
                r.text, "Started the build.\n\nThe build passed.",
                "{notice}"
            );
            // Without the engine 16 keys the notice starts a new reply: what they are for.
            let ReplyState::Ready(plain) = read(&lines, &spec_with_select(&told)) else {
                panic!("expected a reply");
            };
            assert_eq!(plain.text, "The build passed.", "{notice}");
            // A notice after the person's question is no reply and does not end the wait for one.
            assert_eq!(
                read(
                    &lines[..1]
                        .iter()
                        .chain([&lines[2]])
                        .cloned()
                        .collect::<Vec<_>>(),
                    &told
                ),
                ReplyState::Pending
            );
        }
        // The person's own words start a new reply, with an origin or (an older version) without one; a flagged one does not, and a
        // flag that is not `true` leaves the record the person's.
        for own in [human, "", r#","isMeta":false"#] {
            let lines = [
                person(human, "first"),
                agent("old"),
                person(own, "second"),
                agent("new"),
            ];
            let ReplyState::Ready(r) = read(&lines, &told) else {
                panic!("expected a reply");
            };
            assert_eq!(r.text, "new", "{own}");
        }
        // Tool output in the person's role and the agent's thinking stay out, as for every kind.
        let lines = [
            person(human, "go"),
            r#"{"type":"assistant","userType":"external","message":{"role":"assistant","content":[{"type":"thinking","thinking":"plan"},{"type":"tool_use","id":"t","name":"Bash","input":{}}]}}"#.to_string(),
            r#"{"type":"user","userType":"external","origin":{"kind":"human"},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t","content":"out"}]}}"#.to_string(),
            r#"{"type":"api-request-blob","message":{"role":"user","content":"a copy of the request"}}"#.to_string(),
            agent("Done."),
        ];
        let ReplyState::Ready(r) = read(&lines, &told) else {
            panic!("expected a reply");
        };
        assert_eq!(r.text, "Done.");
    }

    fn spec_with_select(told: &ReplySpec) -> ReplySpec {
        ReplySpec {
            person_origin: None,
            person_skip_flags: Vec::new(),
            ..told.clone()
        }
    }

    #[test]
    fn tail_with_missing_prefix_skips_broken_first_line_and_pre_turn_agent_text() {
        let s = spec();
        let lines = [
            "{\"type\":\"message_appended\", broken_json",
            &msg(
                "assistant",
                r#"{"type":"text","text":"stale"}"#,
                "2026-12-15T10:00:00Z",
            ),
        ];
        // With prefix_missing=true and no person turn in the tail, stale assistant text must not be returned.
        assert_eq!(last_reply_in_tail(lines, &s, true), ReplyState::Pending);
        // With no messages at all and prefix_missing=false, the state is Empty.
        assert_eq!(last_reply_in_tail::<&str>([], &s, false), ReplyState::Empty);
    }

    #[test]
    fn whitespace_only_agent_reply_stays_pending_and_bad_later_timestamp_keeps_earlier_at_ms() {
        let s = spec();
        let ws_only = [
            msg(
                "user",
                r#"{"type":"text","text":"hi"}"#,
                "2026-12-15T10:00:00Z",
            ),
            msg(
                "assistant",
                r#"{"type":"text","text":"   \n\t  "}"#,
                "2026-12-15T10:00:01Z",
            ),
        ];
        assert_eq!(last_reply(&ws_only, &s), ReplyState::Pending);

        let lines = [
            msg(
                "user",
                r#"{"type":"text","text":"hi"}"#,
                "2026-12-15T10:00:00Z",
            ),
            msg(
                "assistant",
                r#"{"type":"text","text":"part1"}"#,
                "2026-12-15T10:00:01Z",
            ),
            msg(
                "assistant",
                r#"{"type":"text","text":"part2"}"#,
                "not-a-timestamp",
            ),
        ];
        let ReplyState::Ready(r) = last_reply(&lines, &s) else {
            panic!("expected Ready");
        };
        assert_eq!(r.text, "part1\n\npart2");
        assert!(r.at_ms.is_some());
    }
}
