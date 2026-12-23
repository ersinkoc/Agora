//! Screen rules: evaluate a manifest's rules against the live bottom of a terminal.
//!
//! Detection reads only [`Terminal::title`], [`Terminal::bottom_lines`] and
//! [`Terminal::bottom_non_empty_lines`], which never return scrollback (AGENTS.md). Anchored regions (ADR-0117 decision 3) read one
//! snapshot of the screen's bottom rows per check, taken with `bottom_lines`.

use regex::{Regex, RegexBuilder};
use unicode_width::UnicodeWidthChar;

use agora_core::AgentState;
use agora_vt::Terminal;

use crate::manifest::{Anchor, Condition, Manifest, Rule, RuleState};

/// Which text a rule looks at. An anchored region names its anchors by their place in the manifest's `[[anchor]]` list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Title,
    BottomLines(usize),
    BottomNonEmptyLines(usize),
    /// ADR-0117 decision 3: every row under the lowest row matching the anchor.
    Below(usize),
    /// The `n` non-empty rows right above the lowest row matching the anchor.
    Above(usize, usize),
    /// The rows strictly between the lowest row matching the second anchor and the lowest row matching the first above it.
    Between(usize, usize),
}

impl Region {
    /// A region as a manifest writes it; anchored ones only name `anchors` (empty for `[[ready]]`/`[[typed]]`, which may not use them).
    pub(crate) fn parse(s: &str, anchors: &[Anchor]) -> Option<Self> {
        let s = s.trim();
        if s == "title" {
            return Some(Self::Title);
        }
        let n = |inner: &str| {
            inner
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=200).contains(n))
        };
        let anchor = |id: &str| anchors.iter().position(|a| a.id == id.trim());
        let args = |name: &str| {
            s.strip_prefix(name)
                .and_then(|r| r.strip_prefix('('))
                .and_then(|r| r.strip_suffix(')'))
                .map(|inner| inner.split(',').collect::<Vec<_>>())
        };
        if let Some(a) = args("below") {
            return match a[..] {
                [x] => anchor(x).map(Self::Below),
                _ => None,
            };
        }
        if let Some(a) = args("above") {
            return match a[..] {
                [x, k] => Some(Self::Above(anchor(x)?, n(k)?)),
                _ => None,
            };
        }
        if let Some(a) = args("between") {
            return match a[..] {
                [x, y] => Some(Self::Between(anchor(x)?, anchor(y)?)),
                _ => None,
            };
        }
        if let Some(arg) = s
            .strip_prefix("bottom_lines(")
            .and_then(|r| r.strip_suffix(')'))
        {
            return n(arg).map(Self::BottomLines);
        }
        if let Some(arg) = s
            .strip_prefix("bottom_non_empty_lines(")
            .and_then(|r| r.strip_suffix(')'))
        {
            return n(arg).map(Self::BottomNonEmptyLines);
        }
        None
    }

    /// The region as a manifest writes it (`title`, `bottom_lines(8)`, `between(box_top, box_bottom)`), its anchors named from
    /// `anchors` (the ids of [`Explanation::anchors`]): data, shown by `agora agent explain`.
    pub fn name(self, anchors: &[String]) -> String {
        let id = |i: usize| anchors.get(i).map_or("?", String::as_str);
        match self {
            Self::Title => "title".to_string(),
            Self::BottomLines(n) => format!("bottom_lines({n})"),
            Self::BottomNonEmptyLines(n) => format!("bottom_non_empty_lines({n})"),
            Self::Below(a) => format!("below({})", id(a)),
            Self::Above(a, n) => format!("above({}, {n})", id(a)),
            Self::Between(a, b) => format!("between({}, {})", id(a), id(b)),
        }
    }

    /// The region's text, or `None` for an anchored region whose anchor is not on the screen (no rule reading it can match).
    fn text(self, term: &dyn Terminal, rows: &mut Rows<'_>) -> Option<String> {
        match self {
            Self::Title => Some(term.title().unwrap_or_default()),
            Self::BottomLines(n) => Some(term.bottom_lines(n).join("\n")),
            Self::BottomNonEmptyLines(n) => Some(term.bottom_non_empty_lines(n).join("\n")),
            Self::Below(a) => {
                let (snap, at) = rows.find(term, a)?;
                Some(snap[at + 1..].join("\n"))
            }
            Self::Above(a, n) => {
                let (snap, at) = rows.find(term, a)?;
                let mut v: Vec<String> = snap[..at]
                    .iter()
                    .rev()
                    .filter(|l| !l.is_empty())
                    .take(n)
                    .cloned()
                    .collect();
                // Blank rows above the anchor can leave fewer than `n` non-empty rows in the snapshot: read on up the live screen
                // (never scrollback) for the rest.
                let screen = usize::from(term.size().rows);
                let mut row = screen.saturating_sub(snap.len());
                while v.len() < n && row > 0 {
                    row -= 1;
                    let line = u16::try_from(row).map_or_else(|_| String::new(), |r| term.line(r));
                    if !line.is_empty() {
                        v.push(line);
                    }
                }
                v.reverse();
                Some(v.join("\n"))
            }
            Self::Between(a, b) => {
                let (_, bottom) = rows.find(term, b)?;
                let (snap, top) = rows.find_above(term, a, bottom)?;
                Some(snap[top + 1..bottom].join("\n"))
            }
        }
    }
}

/// A manifest's anchors compiled, and how many bottom rows one check's snapshot holds: the largest `search` plus the largest
/// `above(_, n)`, so every anchored region is cut from the same rows.
struct Anchors {
    list: Vec<(Regex, usize)>,
    depth: usize,
}

impl Anchors {
    fn new(anchors: &[Anchor], rules: &[CompiledRule]) -> Self {
        let list: Vec<(Regex, usize)> = anchors
            .iter()
            .filter_map(|a| compile(&a.regex).ok().map(|r| (r, a.search)))
            .collect();
        let above = rules
            .iter()
            .filter_map(|r| match r.region {
                Region::Above(_, n) => Some(n),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        let search = list.iter().map(|(_, s)| *s).max().unwrap_or(0);
        Self {
            depth: search + above,
            list,
        }
    }
}

/// One check's snapshot of the bottom rows, taken the first time an anchored region is read, and where each anchor was found in it.
struct Rows<'a> {
    anchors: &'a Anchors,
    snap: Option<Vec<String>>,
    /// Per anchor: not looked for yet, or the lowest matching row (`None`: not on the screen).
    found: Vec<Option<Option<usize>>>,
}

impl<'a> Rows<'a> {
    fn new(anchors: &'a Anchors) -> Self {
        Self {
            anchors,
            snap: None,
            found: vec![None; anchors.list.len()],
        }
    }

    fn snap(&mut self, term: &dyn Terminal) -> &[String] {
        let depth = self.anchors.depth;
        self.snap.get_or_insert_with(|| term.bottom_lines(depth))
    }

    /// The lowest row matching anchor `a` among the bottom `search` rows (before `limit`, a row index of the snapshot), bottom first.
    fn lowest(&mut self, term: &dyn Terminal, a: usize, limit: Option<usize>) -> Option<usize> {
        let anchors: &'a Anchors = self.anchors;
        let (re, search) = anchors.list.get(a)?;
        let search = *search;
        let snap = self.snap(term);
        let end = limit.unwrap_or(snap.len()).min(snap.len());
        let start = snap.len().saturating_sub(search);
        (start..end).rev().find(|&i| re.is_match(&snap[i]))
    }

    fn find(&mut self, term: &dyn Terminal, a: usize) -> Option<(&[String], usize)> {
        let at = match self.found.get(a).copied().flatten() {
            Some(at) => at,
            None => {
                let at = self.lowest(term, a, None);
                if let Some(slot) = self.found.get_mut(a) {
                    *slot = Some(at);
                }
                at
            }
        }?;
        Some((self.snap(term), at))
    }

    fn find_above(
        &mut self,
        term: &dyn Terminal,
        a: usize,
        below: usize,
    ) -> Option<(&[String], usize)> {
        let at = self.lowest(term, a, Some(below))?;
        Some((self.snap(term), at))
    }
}

/// G005 (t-570): the most a rule's regex may take compiled. The largest shipped one needs 10.7 KB (claude-code's `input_box`); one
/// Unicode `\w` takes about 50 KB, so this lets a regex hold five (`\w+: \w+` needs 100 KB). At the earlier 1 MiB a `\w{20}` fitted,
/// and 200 such rules cost 336 MiB per agent.
pub const REGEX_SIZE_LIMIT: usize = 256 * 1024;
/// G005: the most one regex's lazy DFA cache may grow to while it matches screens (the default is 2 MiB); past it the engine falls back
/// to a slower search for that match rather than growing. Measured on the shipped screens: no change to a detection tick.
pub const REGEX_CACHE_LIMIT: usize = 256 * 1024;

/// The text of a pattern's first capturing group (`( ... )`, not `(?...)`), skipping escapes and character classes; `None` when it has
/// none or it is not closed.
fn first_capture(pattern: &str) -> Option<&str> {
    let b = pattern.as_bytes();
    let (mut i, mut depth, mut start) = (0, 0usize, None::<(usize, usize)>);
    let mut class = false;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'[' if !class => class = true,
            b']' if class => class = false,
            b'(' if !class => {
                depth += 1;
                if start.is_none() && b.get(i + 1) != Some(&b'?') {
                    start = Some((i + 1, depth));
                }
            }
            b')' if !class => {
                if let Some((from, d)) = start {
                    if d == depth {
                        return pattern.get(from..i);
                    }
                }
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// A pattern's leading flag group (`(?s)`, `(?ms)`), which applies to the capture too.
fn leading_flags(pattern: &str) -> Option<&str> {
    let rest = pattern.strip_prefix("(?")?;
    let end = rest.find(')')?;
    rest[..end]
        .bytes()
        .all(|c| c.is_ascii_alphabetic() || c == b'-')
        .then(|| &pattern[..end + 3])
}

/// Patterns match per line (`^`/`$` are line anchors); size-limited so a manifest cannot make the node
/// allocate without bound (with the manifest's own limits, `manifest::MAX_REGEXES`).
pub(crate) fn compile(pattern: &str) -> Result<Regex, regex::Error> {
    RegexBuilder::new(pattern)
        .multi_line(true)
        .size_limit(REGEX_SIZE_LIMIT)
        .dfa_size_limit(REGEX_CACHE_LIMIT)
        .build()
}

/// The text of a region, and (made only when a rule needs it) the same text with every run of whitespace, line breaks included, as
/// one space. A phrase a terminal user interface wraps at a word ("Yes, I trust this" / "folder" on a narrow screen) is then still
/// found: a wrong Idle is the dangerous direction, an agent waiting for the user would look free.
struct RegionText {
    raw: String,
    /// ADR-0117 decision 3: an anchored region whose anchor is not on the screen; no rule reading it matches.
    absent: bool,
    collapsed: std::cell::OnceCell<String>,
}

impl RegionText {
    fn new(raw: Option<String>) -> Self {
        Self {
            absent: raw.is_none(),
            raw: raw.unwrap_or_default(),
            collapsed: std::cell::OnceCell::new(),
        }
    }

    /// The region's words with every run of whitespace as one space, and one space at each end: the region's edges are boundaries
    /// too (rows are read without their trailing blanks, so a phrase padded at its end still matches at the end of the last row).
    fn collapsed(&self) -> &str {
        self.collapsed.get_or_init(|| {
            let mut out = String::with_capacity(self.raw.len() + 2);
            out.push(' ');
            for word in self.raw.split_whitespace() {
                out.push_str(word);
                out.push(' ');
            }
            out
        })
    }
}

// A phrase's whitespace collapsed, keeping one space for a run at either end as well. A manifest can
// use that space to require a boundary around a phrase, even when the terminal wraps the phrase over
// several rows.
fn collapse_whitespace<'a>(text: &str, words: impl IntoIterator<Item = &'a str>) -> String {
    let mut normalized = String::with_capacity(text.len());
    let mut space = text.starts_with(char::is_whitespace);
    for word in words {
        if space {
            normalized.push(' ');
        }
        normalized.push_str(word);
        space = true;
    }
    if text.ends_with(char::is_whitespace) {
        normalized.push(' ');
    }
    normalized
}

enum Matcher {
    /// The phrase, and the same phrase with its whitespace collapsed when it holds more than one word or has whitespace at an end.
    Contains(String, Option<String>),
    Regex(Regex),
}

impl Matcher {
    fn from(c: &Condition) -> Option<Self> {
        Self::of(c.contains.as_deref(), c.regex.as_deref())
    }

    fn of(contains: Option<&str>, regex: Option<&str>) -> Option<Self> {
        match (contains, regex) {
            (Some(s), None) => {
                let words: Vec<&str> = s.split_whitespace().collect();
                // A phrase of whitespace only has no word to bound: it keeps its raw match only.
                let padded = !words.is_empty()
                    && (s.starts_with(char::is_whitespace) || s.ends_with(char::is_whitespace));
                let collapsed = (words.len() > 1 || padded).then(|| collapse_whitespace(s, words));
                Some(Self::Contains(s.to_string(), collapsed))
            }
            (None, Some(r)) => compile(r).ok().map(Self::Regex),
            _ => None,
        }
    }

    fn is_match(&self, text: &RegionText) -> bool {
        match self {
            Self::Contains(s, collapsed) => {
                text.raw.contains(s.as_str())
                    || collapsed
                        .as_deref()
                        .is_some_and(|c| text.collapsed().contains(c))
            }
            Self::Regex(r) => r.is_match(&text.raw),
        }
    }
}

struct CompiledRule {
    id: String,
    state: AgentState,
    /// ADR-0117: a hold rule (its `state` is `Unknown` and never reported).
    hold: bool,
    priority: i32,
    region: Region,
    own: Option<Matcher>,
    all: Vec<Matcher>,
    any: Vec<Matcher>,
    not: Vec<Matcher>,
}

impl CompiledRule {
    fn matches(&self, text: &RegionText) -> bool {
        !text.absent
            && self.own.as_ref().is_none_or(|m| m.is_match(text))
            && self.all.iter().all(|m| m.is_match(text))
            && (self.any.is_empty() || self.any.iter().any(|m| m.is_match(text)))
            && !self.not.iter().any(|m| m.is_match(text))
    }
}

impl CompiledRule {
    /// The first condition that kept the rule from matching, checked in the order [`CompiledRule::matches`] reads them, or
    /// [`RuleOutcome::Matched`]. Only `agora agent explain` asks; detection uses `matches`.
    fn outcome(&self, text: &RegionText) -> RuleOutcome {
        if text.absent {
            return RuleOutcome::AnchorMissing;
        }
        if self.own.as_ref().is_some_and(|m| !m.is_match(text)) {
            return RuleOutcome::OwnMissing;
        }
        if let Some(i) = self.all.iter().position(|m| !m.is_match(text)) {
            return RuleOutcome::AllMissing(i);
        }
        if !self.any.is_empty() && !self.any.iter().any(|m| m.is_match(text)) {
            return RuleOutcome::AnyMissing;
        }
        if let Some(i) = self.not.iter().position(|m| m.is_match(text)) {
            return RuleOutcome::NotPresent(i);
        }
        RuleOutcome::Matched
    }
}

/// Why one rule did or did not match a screen (`agora agent explain`). Indexes count from 0 in the manifest's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleOutcome {
    /// Every condition held.
    Matched,
    /// The rule's own `contains`/`regex` was not found.
    OwnMissing,
    /// This `all` condition was not found.
    AllMissing(usize),
    /// None of the `any` conditions was found.
    AnyMissing,
    /// This `not` condition was found.
    NotPresent(usize),
    /// ADR-0117 decision 3: an anchor the rule's region reads from is not on the screen.
    AnchorMissing,
}

/// One rule checked against a screen, in the order detection reads them (highest priority first, file order on ties).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleCheck {
    pub id: String,
    pub state: AgentState,
    /// ADR-0117: a hold rule (`state` is then `Unknown`).
    pub hold: bool,
    pub priority: i32,
    pub region: Region,
    pub outcome: RuleOutcome,
}

/// Every rule of a [`Detector`] checked against one screen, the text of each region they read, and what detection decides: the
/// first matching rule, exactly as [`Detector::detect`] would.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Explanation {
    pub checks: Vec<RuleCheck>,
    /// Each region the rules read, once, in the order first read, with its text.
    pub regions: Vec<(Region, String)>,
    pub decided: Option<Detection>,
    /// ADR-0117: the hold rule detection stopped at (then `decided` is `None` and the state stays as it is).
    pub held: Option<String>,
    /// ADR-0117 decision 3: the manifest's anchor ids, in order, to name anchored regions with ([`Region::name`]).
    pub anchors: Vec<String>,
}

fn state_of(s: RuleState) -> AgentState {
    match s {
        RuleState::Working => AgentState::Working,
        RuleState::Blocked => AgentState::Blocked,
        RuleState::Idle => AgentState::Idle,
        RuleState::Done => AgentState::Done,
        RuleState::Hold => AgentState::Unknown,
    }
}

/// A state found on screen and the rule that proved it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detection {
    pub state: AgentState,
    pub rule_id: String,
}

/// Compiled rules of one manifest. Build once per agent, evaluate on every detection tick.
pub struct Detector {
    rules: Vec<CompiledRule>,
    anchors: Anchors,
    anchor_ids: Vec<String>,
}

impl Detector {
    /// Compile a validated manifest. Rules are ordered by descending priority (stable: file order breaks ties).
    pub fn new(manifest: &Manifest) -> Self {
        Self::build(&manifest.rules, &manifest.anchor)
    }

    /// ADR-0057: the manifest's `[[ready]]` rules (the input box is empty and waiting), compiled the same way. Matches nothing when the
    /// manifest has none.
    pub fn ready(manifest: &Manifest) -> Self {
        Self::from_rules(&manifest.ready)
    }

    /// ADR-0057: the manifest's `[[typed]]` rules (typed text in the input box, no dialog or menu).
    pub fn typed(manifest: &Manifest) -> Self {
        Self::from_rules(&manifest.typed)
    }

    fn from_rules(list: &[crate::manifest::Rule]) -> Self {
        Self::build(list, &[])
    }

    fn build(list: &[Rule], anchors: &[Anchor]) -> Self {
        let mut rules: Vec<CompiledRule> = list
            .iter()
            .filter_map(|r| compile_rule(r, anchors))
            .collect();
        rules.sort_by_key(|r| std::cmp::Reverse(r.priority));
        Self {
            anchors: Anchors::new(anchors, &rules),
            anchor_ids: anchors.iter().map(|a| a.id.clone()).collect(),
            rules,
        }
    }

    /// ADR-0057: the text a manifest's `input_box` regex captures on the screen's bottom (its last match), or `None`.
    pub fn input_box(pattern: &str, term: &dyn Terminal) -> Option<String> {
        Self::input_box_in(pattern, &Self::input_box_text(term))
    }

    /// The screen text [`Self::input_box`] reads (its bottom twelve non-empty lines), to be matched without the terminal.
    pub fn input_box_text(term: &dyn Terminal) -> String {
        term.bottom_non_empty_lines(12).join("\n")
    }

    /// t-3275: the startup check's deeper read of the live bottom (never the viewport): every non-empty row of the screen's height, so
    /// a box taller than [`Self::input_box_text`]'s twelve rows is read whole. Per-frame detection keeps its own regions.
    pub fn input_box_text_deep(term: &dyn Terminal) -> String {
        term.bottom_non_empty_lines(usize::from(term.size().rows))
            .join("\n")
    }

    /// t-3275: where the bottom-most `input_box` match in `text` starts (its top rule), with the text it captures, as [`Self::input_box_in`].
    pub fn input_box_span(pattern: &str, text: &str) -> Option<(usize, String)> {
        let start = compile(pattern).ok()?.find_iter(text).last()?.start();
        Some((start, Self::input_box_in(pattern, &text[start..])?))
    }

    /// ADR-0147: whether an `input_box` pattern reads a box of several lines: its first capture group (with the pattern's leading flags,
    /// such as `(?s)`) matches a text that holds a line break, asked of the compiled regex. False for a capture that cannot cross a line
    /// (`[^\n]*?`, `.*` without `s`) and for a pattern whose capture cannot be found or compiled: one line, the stricter reading.
    pub fn input_box_spans_lines(pattern: &str) -> bool {
        if Self::input_box_is_framed(pattern) || Self::input_box_has_plain_alternative(pattern) {
            return true;
        }
        let Some(inner) = first_capture(pattern) else {
            return false;
        };
        let flags = leading_flags(pattern).unwrap_or("");
        RegexBuilder::new(&format!("{flags}\\A(?:{inner})\\z"))
            .size_limit(REGEX_SIZE_LIMIT)
            .dfa_size_limit(REGEX_CACHE_LIMIT)
            .build()
            .is_ok_and(|re| re.is_match("a\nb"))
    }

    /// An alternative for a one-line composer in a kind that can also draw a multiline composer.
    pub fn input_box_has_plain_alternative(pattern: &str) -> bool {
        pattern.contains("(?P<agora_plain>") || pattern.contains("(?<agora_plain>")
    }

    /// A ready screen matches the multiline arm of an input box that also has a single-line arm.
    pub fn input_box_uses_multiline_alternative(pattern: &str, text: &str) -> bool {
        compile(pattern).is_ok_and(|re| {
            re.captures_iter(text)
                .last()
                .is_some_and(|c| c.get(1).is_some() && c.name("agora_plain").is_none())
        })
    }

    /// The pattern describes a bordered composer whose full interior must also be checked before typing.
    pub fn input_box_is_framed(pattern: &str) -> bool {
        pattern.contains("(?P<agora_frame_rows>") || pattern.contains("(?<agora_frame_rows>")
    }

    /// [`Self::input_box`] on text read before ([`Self::input_box_text`]).
    pub fn input_box_in(pattern: &str, text: &str) -> Option<String> {
        let re = compile(pattern).ok()?;
        let captured = re.captures_iter(text).last()?;
        if Self::input_box_is_framed(pattern) {
            return framed_input_box(&captured);
        }
        captured
            .name("agora_plain")
            .or_else(|| captured.get(1))
            .map(|m| m.as_str().to_string())
    }

    /// The state the highest-priority matching rule reports, or `None` when no rule matches or the first match is a hold rule (ADR-0117:
    /// the caller keeps the previous state, drops a pending change, and treats the screen as not ready for typing). [`Self::read`] then
    /// [`Self::decide`].
    pub fn detect(&self, term: &dyn Terminal) -> Option<Detection> {
        self.decide(&self.read(term))
    }

    /// ADR-0117 step 4: the text of every region this detector's rules read, taken from `term` in one pass (each distinct region once,
    /// anchors found once in one snapshot of the bottom rows). The only part of detection that needs the terminal: the node takes it
    /// under the terminal's lock and matches the rules after letting the lock go ([`Self::decide`]).
    pub fn read(&self, term: &dyn Terminal) -> ScreenRead {
        let mut rows = Rows::new(&self.anchors);
        let mut regions: Vec<(Region, RegionText)> = Vec::new();
        for rule in &self.rules {
            if !regions.iter().any(|(r, _)| *r == rule.region) {
                regions.push((
                    rule.region,
                    RegionText::new(rule.region.text(term, &mut rows)),
                ));
            }
        }
        ScreenRead { regions }
    }

    /// The state the highest-priority rule matching `read` reports (see [`Self::detect`]). No terminal and no lock: only the text read.
    pub fn decide(&self, read: &ScreenRead) -> Option<Detection> {
        for rule in &self.rules {
            // A read always holds every region of the detector that made it; one made by another detector would miss some. Such a
            // rule is skipped, never taken as a hold (which would drop every rule after it).
            let Some((_, text)) = read.regions.iter().find(|(r, _)| *r == rule.region) else {
                debug_assert!(false, "a region this detector's read did not take");
                continue;
            };
            if rule.matches(text) {
                if rule.hold {
                    return None;
                }
                return Some(Detection {
                    state: rule.state,
                    rule_id: rule.id.clone(),
                });
            }
        }
        None
    }
}

impl Detector {
    /// t-3275: the state the highest-priority `[[ready]]` or `[[typed]]` rule reports on a box found in the startup check's deep read:
    /// its own text and its `all`/`any` conditions read only `input` (the box, from its top rule down), so text above it (an old box,
    /// earlier output) cannot satisfy them; its `not` conditions read all of `screen`, the safer side. Only for rules read from the
    /// bottom of the screen; a rule with another region does not match here.
    pub fn decide_box(&self, input: &str, screen: &str) -> Option<Detection> {
        let (input, screen) = (
            RegionText::new(Some(input.to_owned())),
            RegionText::new(Some(screen.to_owned())),
        );
        for rule in &self.rules {
            if !matches!(
                rule.region,
                Region::BottomLines(_) | Region::BottomNonEmptyLines(_)
            ) {
                continue;
            }
            if rule.own.as_ref().is_none_or(|m| m.is_match(&input))
                && rule.all.iter().all(|m| m.is_match(&input))
                && (rule.any.is_empty() || rule.any.iter().any(|m| m.is_match(&input)))
                && !rule.not.iter().any(|m| m.is_match(&screen))
            {
                if rule.hold {
                    return None;
                }
                return Some(Detection {
                    state: rule.state,
                    rule_id: rule.id.clone(),
                });
            }
        }
        None
    }
}

/// ADR-0117 step 4: what a detector's rules read from one screen ([`Detector::read`]), so they can be matched without the terminal.
pub struct ScreenRead {
    regions: Vec<(Region, RegionText)>,
}

impl ScreenRead {
    /// t-13437: nothing but blanks in any row the rules read (the title says nothing of the screen). `false` for a detector that reads
    /// no rows. The rows it did not read may hold text: the caller looks at those.
    pub fn blank(&self) -> bool {
        let mut rows = self
            .regions
            .iter()
            .filter(|(r, _)| *r != Region::Title)
            .peekable();
        rows.peek().is_some() && rows.all(|(_, text)| text.raw.trim().is_empty())
    }
}

impl Detector {
    /// Every rule checked against `term`, not only up to the first match, with the reason each one failed. For `agora agent explain`
    /// and manifest authors; detection calls [`Detector::detect`], which stops at the first match.
    pub fn explain(&self, term: &dyn Terminal) -> Explanation {
        let mut regions: Vec<(Region, RegionText)> = Vec::new();
        let mut checks = Vec::with_capacity(self.rules.len());
        let mut decided = None;
        let mut held = None;
        let mut rows = Rows::new(&self.anchors);
        for rule in &self.rules {
            let idx = match regions.iter().position(|(r, _)| *r == rule.region) {
                Some(i) => i,
                None => {
                    regions.push((
                        rule.region,
                        RegionText::new(rule.region.text(term, &mut rows)),
                    ));
                    regions.len() - 1
                }
            };
            let outcome = rule.outcome(&regions[idx].1);
            if outcome == RuleOutcome::Matched && decided.is_none() && held.is_none() {
                if rule.hold {
                    held = Some(rule.id.clone());
                } else {
                    decided = Some(Detection {
                        state: rule.state,
                        rule_id: rule.id.clone(),
                    });
                }
            }
            checks.push(RuleCheck {
                id: rule.id.clone(),
                state: rule.state,
                hold: rule.hold,
                priority: rule.priority,
                region: rule.region,
                outcome,
            });
        }
        Explanation {
            checks,
            regions: regions.into_iter().map(|(r, t)| (r, t.raw)).collect(),
            decided,
            held,
            anchors: self.anchor_ids.clone(),
        }
    }
}

fn framed_input_box(captures: &regex::Captures<'_>) -> Option<String> {
    let columns = |s: &str| s.chars().try_fold(0, |col, ch| Some(col + ch.width()?));
    let top = columns(captures.name("agora_frame_top")?.as_str())?;
    let bottom = columns(captures.name("agora_frame_bottom")?.as_str())?;
    let prompt = captures.name("agora_frame_prompt")?.as_str();
    if top != bottom {
        return None;
    }
    let edge = top.checked_sub(1)?;
    let mut rows = captures.name("agora_frame_rows")?.as_str().lines();
    let first = framed_input_row(rows.next()?, edge)?.trim();
    let mut text = first.strip_prefix(prompt)?.trim_start().to_owned();
    for row in rows {
        text.push('\n');
        text.push_str(framed_input_row(row, edge)?.trim());
    }
    Some(text)
}

/// Keep every character inside the border, even a literal `│` in the draft. Anything drawn to its right belongs to another panel.
fn framed_input_row(row: &str, edge: usize) -> Option<&str> {
    let mut col = 0;
    for (byte, ch) in row.char_indices() {
        if col == edge {
            return row[..byte].strip_prefix('│').filter(|_| ch == '│');
        }
        col += ch.width()?;
    }
    None
}

fn compile_rule(r: &Rule, anchors: &[Anchor]) -> Option<CompiledRule> {
    let list = |v: &[Condition]| v.iter().map(Matcher::from).collect::<Option<Vec<_>>>();
    Some(CompiledRule {
        id: r.id.clone(),
        state: state_of(r.state),
        hold: r.state == RuleState::Hold,
        priority: r.priority,
        region: Region::parse(&r.region, anchors)?,
        own: if r.contains.is_some() || r.regex.is_some() {
            Some(Matcher::of(r.contains.as_deref(), r.regex.as_deref())?)
        } else {
            None
        },
        all: list(&r.all)?,
        any: list(&r.any)?,
        not: list(&r.not)?,
    })
}

#[cfg(test)]
mod input_box_lines_tests {
    use super::*;

    /// ADR-0147 (verification 5): the compiled regex says whether a box reads several lines, whatever the spelling: the shipped kinds,
    /// a leading or combined `s` flag, `[\s\S]`; and a capture that cannot cross a line, or none, is one line.
    #[test]
    fn a_box_of_several_lines_is_told_by_the_regex_itself() {
        let manifest_box = |file: &str| {
            let text = std::fs::read_to_string(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../manifests/agents")
                    .join(file),
            )
            .unwrap_or_default();
            let line = text
                .lines()
                .find(|l| l.starts_with("input_box"))
                .unwrap_or_default()
                .to_string();
            let start = line.find('\'').map_or(0, |i| i + 1);
            let end = line.rfind('\'').unwrap_or(line.len());
            line.get(start..end).unwrap_or_default().to_string()
        };
        assert!(Detector::input_box_spans_lines(&manifest_box(
            "claude-code.toml"
        )));
        assert!(Detector::input_box_spans_lines(&manifest_box("codex.toml")));
        assert!(Detector::input_box_spans_lines(&manifest_box(
            "wrongstack.toml"
        )));
        for multi in [
            r"^>\s*((?s:.*))$",
            r"(?s)^>\s*(.*)$",
            r"(?ms)^>\s*(.*)$",
            r"(?sm)^>\s*(.*)$",
            r"^>\s*([\s\S]*?)\s*$",
            r"^\[x\(\)\]>\s*((?s:.*))$",
        ] {
            assert!(Detector::input_box_spans_lines(multi), "{multi}");
        }
        for one in [
            r"^>[^\S\n]*([^\n]*?)[^\S\n]*$",
            r"^>\s*(.*)$",
            r"^>\s*(?:x)$",
            r"^>\s*(",
            "",
        ] {
            assert!(!Detector::input_box_spans_lines(one), "{one}");
        }
    }
}
