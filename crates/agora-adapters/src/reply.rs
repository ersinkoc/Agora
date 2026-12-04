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
    /// The person started a turn and no assistant text followed it yet.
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

/// The last reply in `lines` (oldest first), or whether the tail has a pending turn or no turn. A line that is not JSON, such
/// as a first line cut by reading only the end of a file, is skipped.
pub fn last_reply<'a>(lines: impl IntoIterator<Item = &'a str>, spec: &ReplySpec) -> ReplyState {
    let mut parts: Vec<String> = Vec::new();
    let mut at_ms = None;
    let mut seen_person = false;
    let person_text_type = spec.person_text_type.as_deref().unwrap_or(&spec.text_type);
    for line in lines {
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if at(&record, &spec.select.path).and_then(Value::as_str)
            != Some(spec.select.equals.as_str())
        {
            continue;
        }
        let role = at(&record, &spec.role)
            .and_then(Value::as_str)
            .unwrap_or_default();
        let content = at(&record, &spec.parts).unwrap_or(&Value::Null);
        if role == spec.person {
            // A message of the person's with text starts a new reply; one that carries only tool output (some tools send it as the
            // person's) does not.
            if text_parts(content, person_text_type, &spec.text)
                .iter()
                .any(|t| !t.trim().is_empty())
            {
                seen_person = true;
                parts.clear();
                at_ms = None;
            }
        } else if role == spec.agent {
            let mut added = false;
            for t in text_parts(content, &spec.text_type, &spec.text)
                .into_iter()
                .filter(|t| !t.trim().is_empty())
            {
                parts.push(t.trim_end().to_string());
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
        return if seen_person {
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
        assert_eq!(last_reply(std::iter::empty(), &spec()), ReplyState::Empty);
        let tail = [
            "e\":\"half a line\"}}".to_string(),
            msg("assistant", &format!(r#"{T}"after the cut"}}"#), "x"),
        ];
        let ReplyState::Ready(r) = last_reply(tail.iter().map(String::as_str), &spec()) else {
            panic!("expected a reply");
        };
        assert_eq!((r.text.as_str(), r.at_ms), ("after the cut", None));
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
}
