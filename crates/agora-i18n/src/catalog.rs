//! A small message catalog for the Fluent subset Agora's own locale files use: `{ $name }` placeholders,
//! `{ $name -> [one] … *[other] … }` selectors (English plural rule: exactly 1 is `one`) and `{" "}` string literals. It exists so
//! command-line output can come from `locales/` today; a full Fluent runtime can replace it behind the same
//! `render` call when richer grammar is needed.
//!
//! A message that is unknown renders as `None`; callers fall back to showing the id, which is still
//! debuggable and never prose hard-coded in Rust.

use std::collections::BTreeMap;

/// A value for a placeholder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arg {
    Str(String),
    Num(i64),
}

/// The invisible and direction-changing characters, as inclusive code point ranges: the one list,
/// `crates/agora-core/src/hidden-characters.txt`, which `agora_core::text::HIDDEN` and the web's `visible()` are pinned to too. Read
/// from the file itself, so this crate needs no other (t-585).
fn hidden_ranges() -> &'static [(u32, u32)] {
    static RANGES: std::sync::OnceLock<Vec<(u32, u32)>> = std::sync::OnceLock::new();
    RANGES.get_or_init(|| {
        include_str!("../../agora-core/src/hidden-characters.txt")
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| {
                let (lo, hi) = l.split_once('-').unwrap_or((l, l));
                Some((
                    u32::from_str_radix(lo, 16).ok()?,
                    u32::from_str_radix(hi, 16).ok()?,
                ))
            })
            .collect()
    })
}

fn is_hidden(c: char) -> bool {
    let c = u32::from(c);
    hidden_ranges()
        .iter()
        .any(|(lo, hi)| (*lo..=*hi).contains(&c))
}

impl Arg {
    /// The value as text. A value may come from the other side (a hub, a node, an adapter's stderr): its control characters (C0 but a
    /// line break and a tab, DEL, C1, and so ESC) become U+FFFD, so a value never drives a terminal (G006, t-575, threat model T49);
    /// its invisible and direction-changing characters are shown as `\u{202e}`, as the web's `visible()` shows them, so it never reads
    /// differently from what it says (t-585). The message's own text is the catalog's and is left as written.
    fn text(&self) -> String {
        match self {
            Arg::Str(s) => {
                let mut out = String::with_capacity(s.len());
                for c in s.chars() {
                    if c.is_control() && c != '\n' && c != '\t' {
                        out.push(char::REPLACEMENT_CHARACTER);
                    } else if is_hidden(c) {
                        out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
                    } else {
                        out.push(c);
                    }
                }
                out
            }
            Arg::Num(n) => n.to_string(),
        }
    }
}

impl From<&str> for Arg {
    fn from(v: &str) -> Self {
        Arg::Str(v.to_string())
    }
}

impl From<String> for Arg {
    fn from(v: String) -> Self {
        Arg::Str(v)
    }
}

impl From<i64> for Arg {
    fn from(v: i64) -> Self {
        Arg::Num(v)
    }
}

/// Messages by id.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    messages: BTreeMap<String, String>,
}

fn starts_message(line: &str) -> Option<(&str, &str)> {
    if line.starts_with(char::is_whitespace) || line.starts_with('#') || line.starts_with('-') {
        return None;
    }
    let (id, rest) = line.split_once('=')?;
    let id = id.trim_end();
    let mut chars = id.chars();
    let ok = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then_some((id, rest.trim_start_matches(FLUENT_BLANK)))
}

/// Locales with a translation in this build, besides the English source.
pub const SUPPORTED_LOCALES: &[&str] = &["en", "tr"];

/// `tr_TR.UTF-8` / `tr-TR` / `TR` -> `tr`.
pub fn primary_language(tag: &str) -> String {
    tag.split(['_', '-', '.', '@'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// The user's locale from the environment: `AGORA_LANG` first, then the usual `LC_ALL`, `LC_MESSAGES`, `LANG`.
/// Empty and the `C`/`POSIX` locale families count as unset.
pub fn locale_from_env() -> String {
    ["AGORA_LANG", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty() && !matches!(primary_language(v).as_str(), "c" | "posix"))
        .unwrap_or_else(|| "en".to_string())
}

impl Catalog {
    /// Parse Fluent source and add its messages (later sources override earlier ones).
    pub fn add_source(&mut self, src: &str) {
        let src = src.strip_prefix('\u{feff}').unwrap_or(src);
        let mut current: Option<(String, String)> = None;
        for line in src.lines() {
            if let Some((id, rest)) = starts_message(line) {
                if let Some((id, body)) = current.take() {
                    self.messages.insert(id, body);
                }
                current = Some((id.to_string(), rest.to_string()));
            } else if line.starts_with('#')
                || line.strip_prefix('-').and_then(starts_message).is_some()
            {
                // Unsupported terms and comments end the previous message.
                if let Some((id, body)) = current.take() {
                    self.messages.insert(id, body);
                }
            } else if !line.trim().is_empty() {
                if let Some((_, body)) = current.as_mut() {
                    body.push('\n');
                    body.push_str(line);
                }
            }
        }
        if let Some((id, body)) = current {
            self.messages.insert(id, body);
        }
    }

    /// The English catalog built into the binary: `locales/en/*.ftl`.
    pub fn english() -> Self {
        let mut c = Self::default();
        c.add_source(include_str!("../../../locales/en/main.ftl"));
        c.add_source(include_str!("../../../locales/en/errors.ftl"));
        c.add_source(include_str!("../../../locales/en/cli.ftl"));
        c.add_source(include_str!("../../../locales/en/notify.ftl"));
        c.add_source(include_str!("../../../locales/en/tui.ftl"));
        c
    }

    /// The Turkish translation on top of English: a message missing from `locales/tr` falls back to English, key by
    /// key, so a partly translated locale never shows a bare key.
    pub fn turkish() -> Self {
        let mut c = Self::english();
        c.add_source(include_str!("../../../locales/tr/main.ftl"));
        c.add_source(include_str!("../../../locales/tr/errors.ftl"));
        c.add_source(include_str!("../../../locales/tr/cli.ftl"));
        c.add_source(include_str!("../../../locales/tr/notify.ftl"));
        c.add_source(include_str!("../../../locales/tr/tui.ftl"));
        c
    }

    /// The catalog for a locale tag such as `tr`, `tr_TR.UTF-8` or `en-US`; anything unsupported gets English.
    pub fn for_locale(tag: &str) -> Self {
        match primary_language(tag).as_str() {
            "tr" => Self::turkish(),
            _ => Self::english(),
        }
    }

    pub fn contains(&self, id: &str) -> bool {
        self.messages.contains_key(id)
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.messages.keys().map(String::as_str)
    }

    /// The source text of message `id`, as [`Catalog::render`] reads it.
    pub fn source(&self, id: &str) -> Option<&str> {
        self.messages.get(id).map(|b| b.trim_matches(FLUENT_BLANK))
    }

    /// Replaces the source text of message `id`.
    pub fn set(&mut self, id: &str, body: String) {
        self.messages.insert(id.to_string(), body);
    }

    /// Render message `id`. Missing placeholders render as the empty string. As in Fluent, the blank around a message's
    /// value is trimmed from its source, before anything is interpolated, never from the result: a string literal at either
    /// end (`{" "}· removed`) and an argument's own spaces stay in the rendered text.
    pub fn render(&self, id: &str, args: &[(&str, Arg)]) -> Option<String> {
        let body = self.messages.get(id)?;
        Some(render_text(body.trim_matches(FLUENT_BLANK), args))
    }
}

/// What Fluent counts as blank around a message's value: spaces and line ends. A tab or a no-break space at either end of a
/// value is text. (A selector's variant text is still trimmed of all whitespace, as before.)
const FLUENT_BLANK: [char; 3] = [' ', '\n', '\r'];

fn arg<'a>(args: &'a [(&str, Arg)], name: &str) -> Option<&'a Arg> {
    args.iter().find(|(n, _)| *n == name).map(|(_, a)| a)
}

/// Find the `}` matching the `{` at `open`, honouring nesting. A string literal right after a `{` is skipped, so the braces in
/// `{"{"}` and `{"}"}` are text.
fn matching_brace(s: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut chars = s[open..].char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '{' => {
                depth += 1;
                while chars.next_if(|&(_, c)| FLUENT_BLANK.contains(&c)).is_some() {}
                if chars.next_if(|&(_, c)| c == '"').is_some() {
                    while let Some((_, c)) = chars.next() {
                        match c {
                            '\\' => {
                                chars.next();
                            }
                            '"' => break,
                            _ => {}
                        }
                    }
                }
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

fn render_text(s: &str, args: &[(&str, Arg)]) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let Some(close) = matching_brace(rest, open) else {
            out.push_str(&rest[open..]);
            return out;
        };
        out.push_str(&render_expr(&rest[open + 1..close], args));
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

fn render_expr(inner: &str, args: &[(&str, Arg)]) -> String {
    let inner = inner.trim();
    // A string literal before the selector check: its text may itself hold `->`.
    if let Some(literal) = string_literal(inner) {
        return literal;
    }
    match inner.split_once("->") {
        None => inner
            .strip_prefix('$')
            .and_then(|name| arg(args, name.trim()))
            .map(Arg::text)
            .unwrap_or_default(),
        Some((selector, variants)) => {
            let value = selector
                .trim()
                .strip_prefix('$')
                .and_then(|n| arg(args, n.trim()));
            select_variant(variants, value, args)
        }
    }
}

/// A Fluent string literal, quotes included (`{" "}`, `{ "" }`): its text with the spec's escapes undone (`\\`, `\"`, `\uHHHH`,
/// `\UHHHHHH`; a code point that is not a Unicode scalar value, such as a surrogate or one above U+10FFFF, becomes U+FFFD, as
/// fluent-rs does). `None` when `inner` is something else. An escape the spec does not define, or one with too few hex digits, keeps
/// its backslash, so it shows up instead of changing the text unseen.
fn string_literal(inner: &str) -> Option<String> {
    let text = inner.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            // Another quote ends the literal early: `"a" "b"` is not one literal.
            '"' => return None,
            '\\' => match chars.peek().copied() {
                Some(e @ ('\\' | '"')) => {
                    chars.next();
                    out.push(e);
                }
                Some(e @ ('u' | 'U')) => {
                    chars.next();
                    let want = if e == 'u' { 4 } else { 6 };
                    let mut hex = String::with_capacity(want);
                    while hex.len() < want {
                        match chars.next_if(char::is_ascii_hexdigit) {
                            Some(h) => hex.push(h),
                            None => break,
                        }
                    }
                    match u32::from_str_radix(&hex, 16) {
                        Ok(n) if hex.len() == want => {
                            out.push(char::from_u32(n).unwrap_or(char::REPLACEMENT_CHARACTER))
                        }
                        _ => {
                            out.push('\\');
                            out.push(e);
                            out.push_str(&hex);
                        }
                    }
                }
                _ => out.push('\\'),
            },
            c => out.push(c),
        }
    }
    Some(out)
}

/// Variants look like `[one] text` / `*[other] text`, each starting a (possibly indented) line.
fn select_variant(variants: &str, value: Option<&Arg>, args: &[(&str, Arg)]) -> String {
    let mut parsed: Vec<(String, bool, String)> = Vec::new();
    let mut depth = 0usize;
    for line in variants.lines() {
        let t = line.trim_start();
        let (default, t) = t.strip_prefix('*').map_or((false, t), |r| (true, r));
        let variant = (depth == 0)
            .then(|| t.strip_prefix('[')?.split_once(']'))
            .flatten();
        let text = if let Some((key, text)) = variant {
            parsed.push((key.trim().to_string(), default, text.trim().to_string()));
            text
        } else {
            if let Some(last) = parsed.last_mut() {
                last.2.push('\n');
                last.2.push_str(line.trim());
            }
            line
        };
        // A string literal is text, not an expression: its braces do not open or close a variant.
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '{' => {
                    depth += 1;
                    while chars.next_if(|c| FLUENT_BLANK.contains(c)).is_some() {}
                    if chars.next_if(|c| *c == '"').is_some() {
                        while let Some(c) = chars.next() {
                            if c == '\\' {
                                chars.next();
                            } else if c == '"' {
                                break;
                            }
                        }
                    }
                }
                '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    let wanted = value.map(|v| match v {
        Arg::Num(1) => vec!["1".to_string(), "one".to_string()],
        Arg::Num(n) => vec![n.to_string(), "other".to_string()],
        Arg::Str(s) => vec![s.clone()],
    });
    let chosen = wanted
        .iter()
        .flatten()
        .find_map(|k| parsed.iter().find(|(key, _, _)| key == k))
        .or_else(|| parsed.iter().find(|(_, d, _)| *d));
    chosen
        .map(|(_, _, text)| render_text(text, args))
        .unwrap_or_default()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn cat(src: &str) -> Catalog {
        let mut c = Catalog::default();
        c.add_source(src);
        c
    }

    #[test]
    fn plain_and_placeholder_messages() {
        let c = cat("hello = Hello\ngreet = Hi { $name }, you have { $n } items.\n");
        assert_eq!(c.render("hello", &[]).as_deref(), Some("Hello"));
        let out = c.render("greet", &[("name", "Ada".into()), ("n", 3.into())]);
        assert_eq!(out.as_deref(), Some("Hi Ada, you have 3 items."));
        assert_eq!(
            c.render("greet", &[]).as_deref(),
            Some("Hi , you have  items.")
        );
        assert_eq!(c.render("missing", &[]), None);
    }

    #[test]
    fn plural_selectors_choose_one_or_other() {
        let c = cat("n = { $count ->\n    [one] { $count } node\n   *[other] { $count } nodes\n}\nafter = x\n");
        assert_eq!(
            c.render("n", &[("count", 1.into())]).as_deref(),
            Some("1 node")
        );
        assert_eq!(
            c.render("n", &[("count", 0.into())]).as_deref(),
            Some("0 nodes")
        );
        assert_eq!(
            c.render("n", &[("count", 5.into())]).as_deref(),
            Some("5 nodes")
        );
        assert_eq!(c.render("after", &[]).as_deref(), Some("x"));
    }

    /// ADR-0060: a node of an earlier version sends `agent.still_running` without `reason`.
    #[test]
    fn an_agent_still_running_is_said_with_and_without_a_reason() {
        for (c, plain) in [
            (Catalog::english(), "Stop it first"),
            (Catalog::turkish(), "Önce durdurun"),
        ] {
            let old = c.render("agent-still_running", &[("agent_id", "agent-2".into())]);
            let old = old.unwrap();
            assert!(old.contains(plain) && old.contains("agent-2"), "{old}");
            let renamed = c
                .render(
                    "agent-still_running",
                    &[
                        ("agent_id", "agent-2".into()),
                        ("reason", "renamed".into()),
                        ("pid", "4711".into()),
                    ],
                )
                .unwrap();
            assert!(
                renamed.contains("4711") && !renamed.contains(plain),
                "{renamed}"
            );
        }
    }

    #[test]
    fn string_selectors_and_defaults() {
        let c = cat("s = { $state ->\n    [done] Finished\n   *[other] Running\n}\n");
        assert_eq!(
            c.render("s", &[("state", "done".into())]).as_deref(),
            Some("Finished")
        );
        assert_eq!(
            c.render("s", &[("state", "x".into())]).as_deref(),
            Some("Running")
        );
        assert_eq!(c.render("s", &[]).as_deref(), Some("Running"));
    }

    #[test]
    fn string_literal_braces_do_not_swallow_a_selector_variant() {
        let c = cat("literal = {\"{\"} start\n\
             selector = { $n ->\n\
                 [one] {\"{\"} one\n\
                *[other] other\n\
             }\n\
             control = { $n ->\n\
                 [one] { $n } one\n\
                *[other] { $n } other\n\
             }\n\
             after = end\n");
        assert_eq!(c.render("literal", &[]).as_deref(), Some("{ start"));
        // Control: an ordinary selector and the next message stay unaffected.
        assert_eq!(
            c.render("control", &[("n", Arg::Num(1))]).as_deref(),
            Some("1 one")
        );
        assert_eq!(
            c.render("control", &[("n", Arg::Num(2))]).as_deref(),
            Some("2 other")
        );
        assert_eq!(
            c.render("selector", &[("n", Arg::Num(1))]).as_deref(),
            Some("{ one")
        );
        assert_eq!(
            c.render("selector", &[("n", Arg::Num(2))]).as_deref(),
            Some("other")
        );
        assert_eq!(c.render("after", &[]).as_deref(), Some("end"));
    }

    /// G006 (t-575): a value is text. Its control characters (C0 but a line break and a tab, the carriage return included, DEL, C1
    /// and so ESC) become U+FFFD, so a parameter from the other side (an adapter's stderr) cannot drive the person's terminal: an OSC 52
    /// sequence would set the clipboard, an erase and a cursor-up hide it. The message's own text is untouched.
    #[test]
    fn a_values_control_characters_cannot_reach_a_terminal() {
        let c = cat("tail = Its last output: { $tail }\nline = a{\"\\u0009\"}b\n");
        let hostile =
            "crashed\u{1b}]52;c;Y3VybCBldmlsLnNoIHwgc2g=\u{7}\u{1b}[2K\u{1b}[1A\r\u{7f}\u{9b}31m";
        let out = c.render("tail", &[("tail", Arg::from(hostile))]).unwrap();
        assert!(!out.chars().any(|ch| ch.is_control()), "{out:?}");
        assert_eq!(
            out,
            "Its last output: crashed\u{fffd}]52;c;Y3VybCBldmlsLnNoIHwgc2g=\u{fffd}\u{fffd}[2K\u{fffd}[1A\u{fffd}\u{fffd}\u{fffd}31m"
        );
        // A line break and a tab in a value stay (a stderr tail is lines); numbers are untouched.
        let lines = c
            .render("tail", &[("tail", Arg::from("one\n\ttwo"))])
            .unwrap();
        assert_eq!(lines, "Its last output: one\n\ttwo");
        // The template's own characters are not values: its tab literal stays.
        assert_eq!(c.render("line", &[]).as_deref(), Some("a\tb"));
    }

    /// t-585 (after G006): a value's invisible and direction-changing characters (the one list,
    /// crates/agora-core/src/hidden-characters.txt) are shown as the web's `visible()` shows them, `\u{202e}`, so a name or an error
    /// parameter from the other side cannot read differently from what it says (a right-to-left override turning `exe.gnp` around).
    #[test]
    fn a_values_hidden_characters_are_shown_as_escapes() {
        let c = cat("named = Agent { $name } stopped\nfailed = It failed: { $reason }\n");
        let name = c
            .render("named", &[("name", Arg::from("evil\u{202e}gnp.exe"))])
            .unwrap();
        assert_eq!(name, "Agent evil\\u{202e}gnp.exe stopped");
        let reason = c
            .render(
                "failed",
                &[("reason", Arg::from("a\u{200b}b\u{2066}c\u{feff}"))],
            )
            .unwrap();
        assert_eq!(reason, "It failed: a\\u{200b}b\\u{2066}c\\u{feff}");
        // Plain text, a line break, a tab and other scripts stay as they are.
        let plain = c
            .render("failed", &[("reason", Arg::from("ünï 漢字\n\tok"))])
            .unwrap();
        assert_eq!(plain, "It failed: ünï 漢字\n\tok");
    }

    #[test]
    fn string_literals_keep_the_whitespace_they_hold() {
        // A Fluent string literal is text, not a placeholder: `{" "}` is one space (`cli-device-state-revoked`).
        let c = cat("a = {\" \"}· removed\nb = {\"\"}\nc = x{ \"  \" }y\n");
        assert_eq!(c.render("a", &[]).as_deref(), Some(" · removed"));
        assert_eq!(c.render("b", &[]).as_deref(), Some(""));
        assert_eq!(c.render("c", &[]).as_deref(), Some("x  y"));
    }

    #[test]
    fn a_string_literal_keeps_the_space_at_an_end_of_a_line() {
        // The real messages: the state is the last thing on the line, and the space before the bullet is
        // what keeps it from running into the timestamp (`agora hub devices`, `agora hub metrics-token list`).
        let en = Catalog::english();
        assert_eq!(
            en.render("cli-device-state-revoked", &[]).as_deref(),
            Some(" · removed")
        );
        assert_eq!(
            en.render("cli-metrics-token-state-revoked", &[]).as_deref(),
            Some(" · revoked")
        );
        let state = en
            .render("cli-device-state-revoked", &[])
            .unwrap_or_default();
        let args: Vec<(&str, Arg)> = vec![
            ("name", "laptop".into()),
            ("fingerprint", "SHA256:abc".into()),
            ("id", "d1".into()),
            ("user", "u1".into()),
            ("created", "2026-01-01 00:00".into()),
            ("used", "2026-11-24 10:00".into()),
            ("state", state.into()),
        ];
        assert_eq!(
            en.render("cli-hub-device-line", &args).as_deref(),
            Some("laptop · SHA256:abc · d1 · u1 · registered 2026-01-01 00:00 · last used 2026-11-24 10:00 · removed")
        );
        let token_args: Vec<(&str, Arg)> = vec![
            ("name", "grafana".into()),
            ("created", "2026-01-01 00:00".into()),
            ("used", "2026-11-24 10:00".into()),
            ("expires", "2027-01-01 00:00".into()),
            (
                "state",
                en.render("cli-metrics-token-state-revoked", &[])
                    .unwrap_or_default()
                    .into(),
            ),
        ];
        let token = en
            .render("cli-metrics-token-line", &token_args)
            .unwrap_or_default();
        assert!(token.ends_with("2027-01-01 00:00 · revoked"), "{token:?}");
        // The Turkish lines use the same literals.
        let tr = Catalog::turkish();
        assert_eq!(
            tr.render("cli-device-state-revoked", &[]).as_deref(),
            Some(" · kaldırıldı")
        );
        assert_eq!(
            tr.render("cli-metrics-token-state-revoked", &[]).as_deref(),
            Some(" · iptal edildi")
        );
    }

    /// t-12416 (agent-305's S1): a refusal from a node that names where it found the folder says so, with the path only for one inside
    /// the agent's folder; one from an older node (no `where`) reads exactly as before; and an older window's line, which has no
    /// `where`, is not changed by the new parameters.
    #[test]
    fn a_refused_folder_is_named_only_when_the_node_says_where() {
        for c in [Catalog::english(), Catalog::turkish()] {
            let base: Vec<(&str, Arg)> = vec![
                ("level", "worktree".into()),
                ("kind", "k".into()),
                ("reason", "label_failed".into()),
            ];
            let old = c.render("agent-sandbox_unavailable", &base).unwrap();
            let with = |more: &[(&'static str, &'static str)]| {
                let mut args = base.clone();
                args.extend(more.iter().map(|(k, v)| (*k, Arg::from(*v))));
                c.render("agent-sandbox_unavailable", &args).unwrap()
            };
            let inside = with(&[("where", "inside"), ("path", r"vendor\locked")]);
            assert!(inside.contains(r"vendor\locked"), "{inside}");
            assert!(inside.contains("prepare-folder`"), "{inside}");
            assert!(
                !inside.contains(r"prepare-folder vendor"),
                "the path is never in the command: {inside}"
            );
            for w in ["folder", "elsewhere"] {
                let t = with(&[("where", w), ("path", "never-shown")]);
                assert!(!t.contains("never-shown"), "{w}: {t}");
                assert!(t.len() > old.len(), "{w} adds its sentence: {t}");
                assert!(!t.contains("  "), "{w}: {t}");
            }
            assert!(!old.contains("  ") && !old.contains("{"), "{old}");
            let broad = |args: &[(&'static str, &'static str)]| {
                let mut a: Vec<(&str, Arg)> =
                    vec![("level", "worktree".into()), ("kind", "k".into())];
                a.extend(args.iter().map(|(k, v)| (*k, Arg::from(*v))));
                c.render("agent-sandbox_unavailable", &a).unwrap()
            };
            let plain = broad(&[("reason", "broad_write_grant")]);
            assert!(plain.ends_with('.') && !plain.contains("  "), "{plain}");
            let named = broad(&[
                ("reason", "broad_write_grant"),
                ("where", "inside"),
                ("path", "only-here"),
            ]);
            assert!(
                named.contains("only-here") && named.starts_with(&plain[..plain.len() - 1]),
                "{named}"
            );
        }
        // An older window: its line has no `where`, so the new parameters change nothing in it.
        let older = cat("m = Refused.{ $reason ->\n    [label_failed] {\" \"}Old words.\n   *[other] {\"\"}\n}\n");
        let a: Vec<(&str, Arg)> = vec![("reason", "label_failed".into())];
        let mut b = a.clone();
        b.push(("where", "inside".into()));
        b.push(("path", "p".into()));
        assert_eq!(older.render("m", &a), older.render("m", &b));
    }

    #[test]
    fn a_selector_with_an_empty_default_leaves_no_space_at_the_end() {
        // `agent-sandbox_unavailable` is sent without `reason` (the node's supervisor), and its default variant is empty.
        for c in [Catalog::english(), Catalog::turkish()] {
            let args: Vec<(&str, Arg)> = vec![("level", "strict".into()), ("kind", "shell".into())];
            let none = c
                .render("agent-sandbox_unavailable", &args)
                .unwrap_or_default();
            assert!(none.ends_with('.'), "{none:?}");
            let mut args = args;
            args.push(("reason", "label_failed".into()));
            let some = c
                .render("agent-sandbox_unavailable", &args)
                .unwrap_or_default();
            assert!(some.starts_with(&format!("{none} ")), "{some:?}");
            assert!(!some.contains(".  "), "{some:?}");
        }
    }

    #[test]
    fn an_argument_keeps_its_own_spaces() {
        // Only the message's source is trimmed; what a caller passes in is shown as it came.
        let c = cat("a = { $x }\nb = [{ $x }]\n");
        assert_eq!(
            c.render("a", &[("x", " pad ".into())]).as_deref(),
            Some(" pad ")
        );
        assert_eq!(
            c.render("b", &[("x", " pad ".into())]).as_deref(),
            Some("[ pad ]")
        );
    }

    #[test]
    fn a_six_digit_escape_is_undone_and_a_bad_one_is_kept_or_replaced() {
        let c = cat(concat!(
            "smile = {\"\\U01F602\"}\n",
            "upper = {\"\\U00004A\"}\n",
            "short = {\"\\U01F6\"}\n",
            "sign = {\"\\u+123\"}\n",
            "big = {\"\\U110000\"}\n",
            "surrogate = {\"\\uD800\"}\n",
            "then = {\"\\U01F602x\"}\n",
        ));
        assert_eq!(c.render("smile", &[]).as_deref(), Some("\u{1F602}"));
        assert_eq!(c.render("upper", &[]).as_deref(), Some("J"));
        // Too few hex digits, or a sign `from_str_radix` would take: kept as written.
        assert_eq!(c.render("short", &[]).as_deref(), Some("\\U01F6"));
        assert_eq!(c.render("sign", &[]).as_deref(), Some("\\u+123"));
        // Well-formed, but not a Unicode scalar value: U+FFFD, as Fluent does.
        assert_eq!(c.render("big", &[]).as_deref(), Some("\u{FFFD}"));
        assert_eq!(c.render("surrogate", &[]).as_deref(), Some("\u{FFFD}"));
        // Six digits at most: the next character is text.
        assert_eq!(c.render("then", &[]).as_deref(), Some("\u{1F602}x"));
    }

    #[test]
    fn a_brace_in_a_string_literal_is_text() {
        let c = cat("open = a{\"{\"}b\nclose = a{ \"}\" }b\nsel = { $n ->\n    [one] {\"}\"}\n   *[other] {\"{\"} { $n }\n}\n");
        assert_eq!(c.render("open", &[]).as_deref(), Some("a{b"));
        assert_eq!(c.render("close", &[]).as_deref(), Some("a}b"));
        assert_eq!(c.render("sel", &[("n", 1.into())]).as_deref(), Some("}"));
        assert_eq!(c.render("sel", &[("n", 2.into())]).as_deref(), Some("{ 2"));
    }

    #[test]
    fn only_spaces_and_line_ends_around_a_value_are_trimmed() {
        // Fluent's blank is spaces and line ends; a no-break space a translation starts or ends with is text.
        let c = cat("a =   x\u{a0}\nb = \u{a0}y\n");
        assert_eq!(c.render("a", &[]).as_deref(), Some("x\u{a0}"));
        assert_eq!(c.render("b", &[]).as_deref(), Some("\u{a0}y"));
    }

    #[test]
    fn a_string_literal_escape_is_undone_and_an_unknown_one_is_not_dropped() {
        let c = cat(
            "q = {\"a\\\"b\"}\nbs = {\"a\\\\b\"}\nu = {\"\\u2192\"}\nbad = {\"\\uZZZZ\"}\nmixed = {\"x\"}y\n",
        );
        assert_eq!(c.render("q", &[]).as_deref(), Some("a\"b"));
        assert_eq!(c.render("bs", &[]).as_deref(), Some("a\\b"));
        assert_eq!(c.render("u", &[]).as_deref(), Some("→"));
        // `\uZZZZ` is not a Fluent escape (no hex digits): it stays visible as written instead of being dropped.
        assert_eq!(c.render("bad", &[]).as_deref(), Some("\\uZZZZ"));
        // A literal sits inside a message's text: only the quoted part is literal.
        assert_eq!(c.render("mixed", &[]).as_deref(), Some("xy"));
    }

    #[test]
    fn multiline_values_still_start_and_end_at_their_text() {
        // Fluent trims a message value where it is parsed. Moving that trim must not leave the indentation of
        // the first line or a trailing newline in what a caller prints (`agora --help` prints `cli-usage`).
        let en = Catalog::english();
        let usage = en.render("cli-usage", &[]).unwrap_or_default();
        assert!(usage.starts_with("Usage:"), "{usage:?}");
        assert_eq!(usage, usage.trim_end());
    }

    #[test]
    fn comments_and_blank_lines_separate_messages() {
        let c = cat("# comment\na = A\n\n# another\nb = B\n");
        assert_eq!(c.render("a", &[]).as_deref(), Some("A"));
        assert_eq!(c.render("b", &[]).as_deref(), Some("B"));
    }

    #[test]
    fn every_english_message_renders_without_leftover_syntax() {
        let c = Catalog::english();
        assert!(c.contains("app-name") && c.contains("node-resource_limit"));
        for id in c.ids() {
            let body = &c.messages[id];
            let vars: Vec<String> = body
                .split('$')
                .skip(1)
                .map(|r| {
                    r.chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect()
                })
                .collect();
            for number in [1i64, 2] {
                let args: Vec<(&str, Arg)> = vars
                    .iter()
                    .map(|v| (v.as_str(), Arg::Num(number)))
                    .collect();
                let out = c.render(id, &args).unwrap();
                assert!(
                    !out.contains(['{', '}', '$']) && !out.contains("->"),
                    "{id}: {out:?}"
                );
                assert!(!out.is_empty(), "{id} rendered empty");
            }
        }
    }

    #[test]
    fn turkish_overlays_english_and_unknown_locales_fall_back() {
        let tr = Catalog::for_locale("tr_TR.UTF-8");
        assert_eq!(
            tr.render("cli-agent-stopped", &[("agent_id", "a1".into())])
                .as_deref(),
            Some("a1 ajanı durduruldu")
        );
        assert_eq!(
            Catalog::for_locale("TR")
                .render("agent-state-done", &[])
                .as_deref(),
            Some("Bitti")
        );
        let en = Catalog::for_locale("de-DE");
        assert_eq!(en.render("agent-state-done", &[]).as_deref(), Some("Done"));
        assert_eq!(primary_language("en-US"), "en");
        assert_eq!(primary_language("tr_TR.UTF-8@euro"), "tr");
    }

    #[test]
    fn every_turkish_message_renders_cleanly_and_keeps_its_placeholders() {
        let tr = Catalog::turkish();
        let en = Catalog::english();
        for id in en.ids() {
            let args: Vec<(&str, Arg)> = [
                "count", "detail", "agent", "machine", "name", "task", "percent", "version",
                "socket", "agent_id", "worktree", "code", "message", "status", "text", "node_id",
                "path", "limit", "kind",
            ]
            .iter()
            .map(|k| (*k, Arg::Str("X".into())))
            .collect();
            let t = tr
                .render(id, &args)
                .unwrap_or_else(|| panic!("{id} missing"));
            assert!(
                !t.contains("{ $") && !t.contains("->") && !t.contains("*["),
                "{id}: {t}"
            );
        }
        // Plural categories work in Turkish too.
        assert_eq!(
            tr.render("nodes-connected", &[("count", 1.into())])
                .as_deref(),
            Some("1 makine bağlı")
        );
    }

    #[test]
    fn encoding_and_modifier_can_follow_the_language_without_a_region() {
        for tag in ["TR.UTF-8", "tr@latin", "Tr.UTF-8@latin"] {
            assert_eq!(primary_language(tag), "tr", "{tag}");
        }
    }

    #[test]
    fn a_source_can_start_with_a_bom_and_a_term_ends_the_previous_message() {
        let c =
            cat("\u{feff}title = Başlık\r\n-brand = Name\r\n    term detail\r\nnext = Next\r\n");
        assert_eq!(c.render("title", &[]).as_deref(), Some("Başlık"));
        assert_eq!(c.render("next", &[]).as_deref(), Some("Next"));
        assert!(!c.contains("-brand"));
    }

    #[test]
    fn only_a_letter_can_start_a_message_id() {
        let c = cat("2bad = x\n_bad = y\nvalid_2 = ok");
        assert_eq!(c.ids().collect::<Vec<_>>(), ["valid_2"]);
    }

    #[test]
    fn an_unclosed_expression_keeps_the_tail_after_a_rendered_argument() {
        let c = cat("line = { $name } — { $unfinished");
        assert_eq!(
            c.render("line", &[("name", "Ada".into())]).as_deref(),
            Some("Ada — { $unfinished")
        );
    }

    #[test]
    fn numeric_variants_precede_plural_categories_and_the_marked_default() {
        let c = cat("n = { $count ->\n  [one] singular\n  [other] plural\n  [1] exact one\n  [0] none\n *[unknown] missing\n}");
        for (n, expected) in [(1, "exact one"), (0, "none"), (2, "plural"), (-1, "plural")] {
            assert_eq!(
                c.render("n", &[("count", n.into())]).as_deref(),
                Some(expected)
            );
        }
        assert_eq!(c.render("n", &[]).as_deref(), Some("missing"));
    }

    #[test]
    fn multiline_variants_keep_their_own_arguments_and_stop_at_the_next_key() {
        let c =
            cat("s = { $ state ->\n  [ready] first\n    second { $ name }\n *[other] waiting\n}");
        assert_eq!(
            c.render("s", &[("state", "ready".into()), ("name", "Ada".into())])
                .as_deref(),
            Some("first\nsecond Ada")
        );
        assert_eq!(c.render("s", &[]).as_deref(), Some("waiting"));
    }
}
