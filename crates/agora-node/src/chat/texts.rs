//! What a chat item says: its text, a notice's parameters, where text was cut, and the tidying of what is seeded from a file.

use super::*;

/// [`cap_end`] at the longest text of one entry, the place dropped.
pub(super) fn cut(text: String) -> String {
    cap_end(text, MAX_ENTRY_BYTES).0
}

/// [`cap_end`] at the longest text of one entry.
pub(super) fn cut_at(text: String) -> (String, Option<usize>) {
    cap_end(text, MAX_ENTRY_BYTES)
}

/// The text of a tool call entry: the tool and its arguments as JSON (what an old client shows). The transcript writer makes it
/// again from the redacted tool and arguments, so it is redacted exactly as they are.
pub(crate) fn tool_text(tool: &str, arguments_json: &str) -> String {
    cut(format!(
        "{{\"tool\":{},\"arguments\":{}}}",
        json_string(tool),
        if arguments_json.is_empty() {
            "null"
        } else {
            arguments_json
        }
    ))
}

/// The text of a plan entry: its steps' lines joined (what an old client shows). The transcript writer makes it again from the
/// redacted steps.
pub(crate) fn plan_text(steps: &[PlanStep]) -> String {
    cut(steps
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join("\n"))
}

/// What an adapter's chat item looks like as an entry (kind, text, path).
pub fn describe(item: &ChatItem) -> (ChatKind, String, String) {
    match item {
        ChatItem::Text(t) => (ChatKind::Text, t.clone(), String::new()),
        ChatItem::ToolCall {
            tool,
            arguments_json,
        } => (
            ChatKind::ToolCall,
            format!(
                "{{\"tool\":{},\"arguments\":{}}}",
                json_string(tool),
                if arguments_json.is_empty() {
                    "null"
                } else {
                    arguments_json
                }
            ),
            String::new(),
        ),
        ChatItem::Plan(lines) => (ChatKind::Plan, lines.join("\n"), String::new()),
        ChatItem::Diff { path, unified_diff } => {
            // ADR-0080: what a secret file's change says is not shown, only that it changed and where.
            let text = if is_secret_file(path) {
                String::new()
            } else {
                unified_diff.clone()
            };
            (ChatKind::Diff, text, path.clone())
        }
        // The code and parameters travel in their own fields (`notice`).
        ChatItem::Notice { .. } => (ChatKind::Notice, String::new(), String::new()),
        ChatItem::Thought(t) => (ChatKind::Thought, t.clone(), String::new()),
        // These two have entries of their own (`upsert_tool`, `upsert_plan`); this is only what an old reader would show.
        ChatItem::Tool(t) => (
            ChatKind::ToolCall,
            tool_text(t.tool.as_deref().unwrap_or("tool"), ""),
            String::new(),
        ),
        ChatItem::PlanSteps(steps) => (
            ChatKind::Plan,
            steps
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            String::new(),
        ),
    }
}

/// A word of lowercase letters, digits and `_`.
pub(super) fn word(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// ADR-0058: a notice's code and parameters as an entry keeps them, or `None` when the code is not a dotted lowercase code
/// (`adapter.turn_failed`). Clients turn the code into a message id, so nothing else is let through; parameters with other keys are
/// dropped and long values cut.
pub fn notice(
    code: &str,
    params: &[(String, String)],
) -> Option<(String, std::collections::HashMap<String, String>)> {
    notice_cuts(code, params).map(|(code, params, _)| (code, params))
}

/// The parameters a notice keeps, by key.
pub(super) type Params = std::collections::HashMap<String, String>;

/// Where each of a notice's parameters was cut, by key.
pub(super) type ParamCuts = Vec<(String, Vec<usize>)>;

/// [`notice`], and where each parameter was cut (review of #1103, round 4).
pub(super) fn notice_cuts(
    code: &str,
    params: &[(String, String)],
) -> Option<(String, Params, ParamCuts)> {
    if code.len() > MAX_CODE || !code.contains('.') || !code.split('.').all(word) {
        return None;
    }
    let mut cuts = Vec::new();
    let params = params
        .iter()
        .filter(|(k, _)| k.len() <= MAX_PARAM_KEY && word(k))
        .take(MAX_PARAMS)
        .map(|(k, v)| {
            let (v, end) = cap_end(v.clone(), MAX_PARAM_BYTES);
            if let Some(end) = end {
                cuts.push((k.clone(), vec![end]));
            }
            (k.clone(), v)
        })
        .collect();
    Some((code.to_string(), params, cuts))
}

/// ADR-0111: the places an adapter reported in one of an item's strings.
pub(super) fn reported(cuts: &[ReportedCut], field: &CutField) -> Vec<usize> {
    cuts.iter()
        .filter(|c| c.field == *field)
        .map(|c| c.at)
        .collect()
}

/// ADR-0111: where the places an adapter reported in a call's tool name or arguments, or in a plan's steps, land in the text
/// [`describe`] makes of the item (`{"tool":<the name as JSON>,"arguments":<the arguments>}`; the steps joined by line breaks). One
/// pass over the name or the steps, however many places there are; a place past the longest entry is left out (the text is cut
/// before it, and its end is a place then).
pub(super) fn composed_text_cuts(item: &ChatItem, cuts: &[ReportedCut]) -> Vec<usize> {
    const HEAD: usize = "{\"tool\":".len();
    const ARGS: usize = ",\"arguments\":".len();
    let mut out = Vec::new();
    match item {
        ChatItem::ToolCall {
            tool,
            arguments_json,
        } => {
            let mut name: Vec<usize> = cuts
                .iter()
                .filter(|c| c.field == CutField::Tool && c.at <= MAX_ENTRY_BYTES)
                .map(|c| c.at)
                .collect();
            name.sort_unstable();
            let args: Vec<usize> = cuts
                .iter()
                .filter(|c| c.field == CutField::Arguments && c.at <= MAX_ENTRY_BYTES)
                .map(|c| c.at)
                .collect();
            if name.is_empty() && (args.is_empty() || arguments_json.is_empty()) {
                return out;
            }
            // The name's characters before each place, escaped as JSON, after its opening quote; the whole name only when a place
            // in the arguments needs its length.
            let mut escaped = 0;
            let mut k = 0;
            for (i, ch) in tool.char_indices() {
                while k < name.len() && name[k] <= i {
                    out.push(HEAD + 1 + escaped);
                    k += 1;
                }
                if k == name.len() && (args.is_empty() || arguments_json.is_empty()) {
                    break;
                }
                escaped += json_len(ch);
            }
            out.extend(name[k..].iter().map(|_| HEAD + 1 + escaped));
            if !arguments_json.is_empty() {
                out.extend(args.iter().map(|a| HEAD + escaped + 2 + ARGS + a));
            }
        }
        ChatItem::Plan(lines) => {
            let mut steps: Vec<(usize, usize)> = cuts
                .iter()
                .filter_map(|c| match c.field {
                    CutField::Step(i) if c.at <= MAX_ENTRY_BYTES => Some((i, c.at)),
                    _ => None,
                })
                .collect();
            steps.sort_unstable();
            let mut k = 0;
            let mut start = 0;
            for (i, line) in lines.iter().enumerate() {
                if k == steps.len() || start > MAX_ENTRY_BYTES {
                    break;
                }
                while k < steps.len() && steps[k].0 == i {
                    out.push(start + steps[k].1);
                    k += 1;
                }
                start += line.len() + 1;
            }
        }
        _ => {}
    }
    out
}

/// The length of a character as [`json_string`] writes it.
pub(super) fn json_len(c: char) -> usize {
    match c {
        '"' | '\\' | '\n' | '\r' | '\t' => 2,
        c if (c as u32) < 0x20 => 6,
        c => c.len_utf8(),
    }
}

pub(super) fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A text from an adapter made safe and bounded: at most `PRE_BOUND` bytes of it are looked at (head and tail), control characters and
/// escape sequences are removed, and it is cut to `max` bytes. `true` when something was cut. Done before any lock is taken.
/// ADR-0080: whether `path` names a secret file, also with each of its parts trimmed: cleaning turns a line break or a tab into a
/// space (`cfg/.env\n` becomes `cfg/.env `), and the name is still the secret one (review of #1221).
pub(super) fn is_secret_file(path: &str) -> bool {
    agora_core::secrets::is_secret_path(path)
        || agora_core::secrets::is_secret_path(
            &path
                .split(['/', '\\'])
                .map(str::trim)
                .collect::<Vec<_>>()
                .join("/"),
        )
}

pub(super) fn tidy(text: &str, max: usize, style: Style) -> (String, bool) {
    let (out, cut, _) = tidy_cuts(text, max, style);
    (out, cut)
}

/// [`tidy`], and the places in the result where something was cut out (review of #1103, N1): the transcript writer looks for a
/// piece of a secret on each side of them. The `PRE_BOUND` cut is made first and each side cleaned apart, so where it lands is
/// known however much cleaning took away; then the `max` cut. The isolates are balanced last, in each part between two places
/// apart, so the places recorded are exact.
pub(super) fn tidy_cuts(text: &str, max: usize, style: Style) -> (String, bool, Vec<usize>) {
    tidy_cuts_at(text, max, style, &[])
}

/// [`tidy_cuts`], with the places an adapter reported it cut `text` (ADR-0111: byte offsets in `text` as sent, character boundaries,
/// its end included). The text is cleaned as without them; each lands where cleaning puts the text around it
/// (`agora_adapters::text::strip_core_at`) and is recorded like the node's own places (also at the very end of the result, where the
/// node's are not). One in the middle a cut dropped is gone with it (that cut is a place itself). The `bool` says only whether the
/// node cut something.
pub(super) fn tidy_cuts_at(
    text: &str,
    max: usize,
    style: Style,
    reported: &[usize],
) -> (String, bool, Vec<usize>) {
    let (bounded, first) = cap_middle(text.to_string(), PRE_BOUND);
    // The reported places in `bounded`, in order. One in the middle the first cut dropped is gone (that cut is a place itself).
    let mut places: Vec<usize> = reported
        .iter()
        .filter_map(|&r| match first {
            Some((h, tail)) if r > h && r < tail => None,
            Some((h, tail)) if r >= tail => Some(r - tail + h),
            _ => Some(r),
        })
        .filter(|&r| bounded.is_char_boundary(r))
        .collect();
    places.sort_unstable();
    places.dedup();
    // Where each place is in the cleaned text, and whether an adapter reported it. The text is cleaned apart only at the node's own
    // first cut; a reported place never splits the cleaning (inside an escape sequence or a `\r\n` it lands where cleaning the whole
    // puts it), so it never changes what is kept.
    let mut seams: Vec<(usize, bool)> = Vec::with_capacity(places.len() + 2);
    let cleaned = match first {
        Some((h, _)) => {
            let split = places.partition_point(|&p| p <= h);
            let (head, at) = strip_core_at(&bounded[..h], style, &places[..split]);
            seams.extend(at.into_iter().map(|a| (a, true)));
            let seam = head.len();
            seams.push((seam, false));
            let tail_places: Vec<usize> = places[split..].iter().map(|p| p - h).collect();
            let (tail, at) = strip_core_at(&bounded[h..], style, &tail_places);
            seams.extend(at.into_iter().map(|a| (a + seam, true)));
            head + &tail
        }
        None => {
            let (cleaned, at) = strip_core_at(&bounded, style, &places);
            seams.extend(at.into_iter().map(|a| (a, true)));
            cleaned
        }
    };
    let (out, last) = cap_middle(cleaned, max);
    if let Some((h, dropped)) = last {
        // A place in the dropped middle is gone; one in the kept tail moves with it.
        seams = seams
            .into_iter()
            .filter_map(|(s, r)| match s {
                s if s < h => Some((s, r)),
                s if s >= dropped => Some((s - dropped + h, r)),
                _ => None,
            })
            .chain(std::iter::once((h, false)))
            .collect();
    }
    seams.sort_unstable();
    seams.dedup_by(|b, a| {
        a.0 == b.0 && {
            a.1 |= b.1;
            true
        }
    });
    // Isolates are balanced last, in each part between two places apart (review of #1103, B6): what the balance removes cannot move a
    // place, and the whole is balanced as each part is.
    let node_cut = first.is_some() || last.is_some();
    if seams.is_empty() {
        return (balanced(out, style), node_cut, Vec::new());
    }
    let mut joined = String::with_capacity(out.len());
    let mut kept = Vec::with_capacity(seams.len());
    let mut at = 0;
    for (seam, reported) in seams.into_iter().chain(std::iter::once((out.len(), false))) {
        joined.push_str(&balanced(out[at..seam].to_string(), style));
        // The node's own place at the very end is no place (the text goes on nowhere); a reported one there is (an end dropped).
        if seam < out.len() || reported {
            kept.push(joined.len());
        }
        at = seam;
    }
    (joined, node_cut, kept)
}

/// ACP `ToolKind` as the protocol's; a word this build does not know is `UNSPECIFIED`.
pub(super) fn tool_kind(word: &str) -> ToolKind {
    match word {
        "read" => ToolKind::Read,
        "edit" => ToolKind::Edit,
        "delete" => ToolKind::Delete,
        "move" => ToolKind::Move,
        "search" => ToolKind::Search,
        "execute" => ToolKind::Execute,
        "think" => ToolKind::Think,
        "fetch" => ToolKind::Fetch,
        "switch_mode" => ToolKind::SwitchMode,
        "other" => ToolKind::Other,
        _ => ToolKind::Unspecified,
    }
}

/// ACP `ToolCallStatus` (and a plan entry's status) as the protocol's.
pub(super) fn tool_status(word: &str) -> ToolStatus {
    match word {
        "pending" => ToolStatus::Pending,
        "in_progress" => ToolStatus::InProgress,
        "completed" => ToolStatus::Completed,
        "failed" => ToolStatus::Failed,
        _ => ToolStatus::Unspecified,
    }
}

pub(super) fn plan_status(word: &str) -> ToolStatus {
    // A plan step is never failed.
    match tool_status(word) {
        ToolStatus::Failed => ToolStatus::Unspecified,
        s => s,
    }
}

pub(super) fn plan_priority(word: &str) -> PlanPriority {
    match word {
        "high" => PlanPriority::High,
        "medium" => PlanPriority::Medium,
        "low" => PlanPriority::Low,
        _ => PlanPriority::Unspecified,
    }
}

pub(super) fn finished(status: i32) -> bool {
    status == ToolStatus::Completed as i32 || status == ToolStatus::Failed as i32
}
