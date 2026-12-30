//! ADR-0169 decision 1 (t-6002, Flows S2): a flow's TOML (`docs/specs/flows.md`, format 1) read into plain data and checked: one
//! reading for the board's writer (the runner, S3) and the node (a check's `argv`, S4). Pure: no I/O. The bytes are read exactly as given,
//! since they are what the owner signs (through their SHA-256, `agora_protocol::flow`), and nothing here is ever written back.
//!
//! A flow is refused whole with a [`FlowError`]: its [`Code`] is stable, and `at` and `key` say where (a step's id and a key).

use std::collections::{BTreeMap, BTreeSet};

/// The only format this reading knows.
pub const FORMAT: i64 = 1;
/// The longest a flow may be.
pub const MAX_BYTES: usize = 64 * 1024;
/// At most this many steps.
pub const MAX_STEPS: usize = 64;
/// The most cards one flow may have in hand at once (ADR-0169 Amendment G decision 1).
pub const MAX_AT_ONCE: u8 = 16;
/// At most this many words in a check's `argv`.
pub const MAX_ARGV: usize = 64;
/// The longest a note or a message's text may be.
pub const MAX_TEXT: usize = 1024;
/// A check's time limit when the flow gives none, and the longest it may give.
pub const DEFAULT_TIMEOUT_S: u32 = 600;
pub const MAX_TIMEOUT_S: u32 = 3600;
/// How many times a task may take a back edge in one run when the edge gives no `max`, and the most it may give.
pub const DEFAULT_LOOP_MAX: u8 = 3;
pub const MAX_LOOP: u8 = 10;
/// The longest a `wait` may give for its `seconds` (a flow runs at most 24 hours).
pub const MAX_WAIT_S: u32 = 24 * 60 * 60;
/// At most this many variables in a check's `env`, each name and value at most this long.
pub const MAX_ENV: usize = 32;
const MAX_WORD: usize = 4096;
/// The longest a `take` step's label may be (as a board label).
const MAX_LABEL: usize = 32;
/// The longest a metric's `after` text may be.
const MAX_AFTER: usize = 256;

/// Why a flow is refused. Stable: the window says it in the person's words, and a test names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    /// More than [`MAX_BYTES`].
    TooLarge,
    /// Not UTF-8.
    NotText,
    /// Not TOML.
    NotToml,
    /// `format` missing or not one this reading knows.
    Format,
    /// A key this format does not have (a flow for a later format is never half understood).
    UnknownKey,
    /// A key the flow must give.
    Missing,
    /// A value of the wrong type, out of its range or not one of its words.
    Invalid,
    /// Two steps with one id.
    DuplicateId,
    /// An edge to a step that is not there.
    UnknownStep,
    /// A slot that is not in `slots`.
    UnknownSlot,
    /// An edge that goes the wrong way: a forward edge with `max` or `exhausted`, an `exhausted` edge that goes back, or `tail` on an
    /// edge that does not leave a `branch`.
    Edge,
    /// A `check` whose `next` is not a `branch`, or a `branch` reached other than from a check's `next`.
    Branch,
    /// A step the first one never leads to.
    Unreachable,
}

impl Code {
    pub fn as_str(self) -> &'static str {
        match self {
            Code::TooLarge => "too_large",
            Code::NotText => "not_text",
            Code::NotToml => "not_toml",
            Code::Format => "format",
            Code::UnknownKey => "unknown_key",
            Code::Missing => "missing",
            Code::Invalid => "invalid",
            Code::DuplicateId => "duplicate_id",
            Code::UnknownStep => "unknown_step",
            Code::UnknownSlot => "unknown_slot",
            Code::Edge => "edge",
            Code::Branch => "branch",
            Code::Unreachable => "unreachable",
        }
    }
}

/// A refused flow: why, and where. `at` is a step's id (empty for the document's own keys); `key` the key, or for an edge its path
/// (`next`, `if_false.exhausted`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowError {
    pub code: Code,
    pub at: String,
    pub key: String,
}

impl FlowError {
    fn new(code: Code, at: &str, key: &str) -> Self {
        Self {
            code,
            at: at.to_string(),
            key: key.to_string(),
        }
    }
}

/// A flow, read and checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Flow {
    pub name: String,
    pub slots: Vec<String>,
    /// How many cards it may have in hand at once, 1 to [`MAX_AT_ONCE`]; one when the flow does not say (Amendment G decision 1).
    pub at_once: u8,
    /// In order; the first is where a run starts.
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub id: String,
    pub kind: Kind,
}

/// Where an edge leads, with its note and, for a back edge, how often it may be taken.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    /// The target step's index in [`Flow::steps`].
    pub to: usize,
    pub note: Option<String>,
    /// Adds the failing check's output tail after the note (an edge leaving a `branch` only).
    pub tail: bool,
    /// For a back edge only: how many times a task may take it in one run ([`DEFAULT_LOOP_MAX`] when the flow gives none).
    pub max: Option<u8>,
    /// For a back edge only: where to go once `max` is used up. `None`: the runner's default (the card to Blocked, the leader told).
    pub exhausted: Option<Box<Edge>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakeColumn {
    Todo,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitFor {
    Reported,
    GivenBack,
    ReviewDecided,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveColumn {
    Todo,
    Doing,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageTo {
    Leader,
    Person,
    Slot(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskFor {
    Review,
    GoOn,
}

/// How a check's metric is compared.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bound {
    AtLeast(f64),
    AtMost(f64),
}

/// The number that follows the last `after` text in a check's output, within `bound`.
#[derive(Debug, Clone, PartialEq)]
pub struct Metric {
    pub after: String,
    pub bound: Bound,
}

/// A `check` step: what a node runs (ADR-0169 decision 4).
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    /// The program and its arguments, no shell: 1 to [`MAX_ARGV`] words, the program's not empty.
    pub argv: Vec<String>,
    /// Relative to the checkout, `/`-separated, never leaving it (no `..`, no root, no `\` or `:`); `.` by default.
    pub dir: String,
    pub timeout_s: u32,
    /// Added to the clean environment, sorted by name.
    pub env: Vec<(String, String)>,
    pub metric: Option<Metric>,
    /// Always to a `branch`.
    pub next: Edge,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Take {
        column: TakeColumn,
        label: Option<String>,
        next: Edge,
    },
    Give {
        slot: String,
        next: Edge,
    },
    Wait {
        on: WaitFor,
        seconds: Option<u32>,
        next: Edge,
        /// While waiting for `reported` only.
        given_back: Option<Edge>,
        /// With `seconds` only, and then needed.
        timeout: Option<Edge>,
    },
    Check(Check),
    Branch {
        if_true: Edge,
        if_false: Edge,
    },
    Move {
        column: MoveColumn,
        next: Edge,
    },
    Message {
        to: MessageTo,
        text: String,
        next: Edge,
    },
    Ask {
        on: AskFor,
        /// With `go_on` only, and then needed.
        text: Option<String>,
        next: Edge,
        returned: Option<Edge>,
    },
}

impl Kind {
    /// The step's edges with their keys, `exhausted` ones included, in a fixed order.
    pub fn edges(&self) -> Vec<(String, &Edge)> {
        let mut top: Vec<(&str, &Edge)> = Vec::new();
        match self {
            Kind::Take { next, .. }
            | Kind::Give { next, .. }
            | Kind::Move { next, .. }
            | Kind::Message { next, .. } => top.push(("next", next)),
            Kind::Check(c) => top.push(("next", &c.next)),
            Kind::Wait {
                next,
                given_back,
                timeout,
                ..
            } => {
                top.push(("next", next));
                top.extend(given_back.as_ref().map(|e| ("given_back", e)));
                top.extend(timeout.as_ref().map(|e| ("timeout", e)));
            }
            Kind::Branch { if_true, if_false } => {
                top.push(("if_true", if_true));
                top.push(("if_false", if_false));
            }
            Kind::Ask { next, returned, .. } => {
                top.push(("next", next));
                top.extend(returned.as_ref().map(|e| ("returned", e)));
            }
        }
        let mut out = Vec::new();
        for (key, edge) in top {
            out.push((key.to_string(), edge));
            if let Some(ex) = &edge.exhausted {
                out.push((format!("{key}.exhausted"), &**ex));
            }
        }
        out
    }
}

impl Flow {
    /// The step with this id.
    pub fn step(&self, id: &str) -> Option<&Step> {
        self.steps.iter().find(|s| s.id == id)
    }

    /// The slot of the first `give` a card taken at the step `take` comes to, before anything it would wait for: whose free hand that take
    /// needs (Amendment G decision 3). `None` when a `wait`, a `check` or an `ask` stands before it, or no `give` comes.
    pub fn first_give(&self, take: usize) -> Option<&str> {
        let mut at = take;
        // As many steps as there are: edges between messages may lead round.
        for _ in 0..self.steps.len() {
            at = match &self.steps.get(at)?.kind {
                Kind::Take { next, .. } if at == take => next.to,
                Kind::Move { next, .. } | Kind::Message { next, .. } => next.to,
                Kind::Give { slot, .. } => return Some(slot),
                _ => return None,
            };
        }
        None
    }

    /// The `check` step with this id, as a node runs it.
    pub fn check(&self, id: &str) -> Option<&Check> {
        match &self.step(id)?.kind {
            Kind::Check(c) => Some(c),
            _ => None,
        }
    }
}

/// A name as the format has it: 1 to 64 of `a-z 0-9 . _ -`, starting with a letter or digit.
pub fn name_ok(name: &str) -> bool {
    let b = name.as_bytes();
    (1..=64).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-')
        })
}

/// Reads and checks a flow's bytes.
pub fn parse(bytes: &[u8]) -> Result<Flow, FlowError> {
    if bytes.len() > MAX_BYTES {
        return Err(FlowError::new(Code::TooLarge, "", ""));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| FlowError::new(Code::NotText, "", ""))?;
    let doc: toml::Table = text
        .parse()
        .map_err(|_| FlowError::new(Code::NotToml, "", ""))?;
    let top = Keys::new(&doc, "");
    top.only(&["format", "name", "slots", "at_once", "steps"])?;
    match doc.get("format") {
        Some(toml::Value::Integer(FORMAT)) => {}
        _ => return Err(FlowError::new(Code::Format, "", "format")),
    }
    let name = top.string("name")?.ok_or_else(|| top.missing("name"))?;
    if !name_ok(&name) {
        return Err(top.invalid("name"));
    }
    let mut slots = Vec::new();
    for v in top.array("slots")?.unwrap_or_default() {
        match &v {
            toml::Value::String(s) if name_ok(s) && !slots.contains(s) => slots.push(s.clone()),
            _ => return Err(top.invalid("slots")),
        }
    }
    let at_once = top
        .number("at_once", 1, i64::from(MAX_AT_ONCE))?
        .map_or(1, |n| n as u8);
    let raw = top.array("steps")?.ok_or_else(|| top.missing("steps"))?;
    if raw.is_empty() || raw.len() > MAX_STEPS {
        return Err(top.invalid("steps"));
    }
    // The ids first, so an edge can name a later step.
    let mut ids: BTreeMap<String, usize> = BTreeMap::new();
    let mut tables = Vec::new();
    for (i, v) in raw.iter().enumerate() {
        let toml::Value::Table(t) = v else {
            return Err(top.invalid("steps"));
        };
        let id = match t.get("id") {
            Some(toml::Value::String(id)) if name_ok(id) => id.clone(),
            Some(_) => return Err(FlowError::new(Code::Invalid, "", "id")),
            None => return Err(FlowError::new(Code::Missing, "", "id")),
        };
        if ids.insert(id.clone(), i).is_some() {
            return Err(FlowError::new(Code::DuplicateId, &id, "id"));
        }
        tables.push((id, t));
    }
    let mut steps = Vec::new();
    for (id, t) in &tables {
        let k = Keys::new(t, id);
        let reader = EdgeReader { ids: &ids, at: id };
        let kind = k.string("kind")?.ok_or_else(|| k.missing("kind"))?;
        let kind = match kind.as_str() {
            "take" => {
                k.only(&["id", "kind", "column", "label", "next"])?;
                let column = match k.string("column")?.as_deref() {
                    None | Some("todo") => TakeColumn::Todo,
                    Some("blocked") => TakeColumn::Blocked,
                    Some(_) => return Err(k.invalid("column")),
                };
                let label = k.string("label")?;
                if label.as_deref().is_some_and(|l| {
                    l.is_empty() || l.len() > MAX_LABEL || l.chars().any(char::is_control)
                }) {
                    return Err(k.invalid("label"));
                }
                Kind::Take {
                    column,
                    label,
                    next: reader.needed(t, "next")?,
                }
            }
            "give" => {
                k.only(&["id", "kind", "slot", "next"])?;
                let slot = k.string("slot")?.ok_or_else(|| k.missing("slot"))?;
                if !slots.contains(&slot) {
                    return Err(FlowError::new(Code::UnknownSlot, id, "slot"));
                }
                Kind::Give {
                    slot,
                    next: reader.needed(t, "next")?,
                }
            }
            "wait" => {
                k.only(&[
                    "id",
                    "kind",
                    "for",
                    "seconds",
                    "next",
                    "given_back",
                    "timeout",
                ])?;
                let on = match k.string("for")?.as_deref() {
                    Some("reported") => WaitFor::Reported,
                    Some("given_back") => WaitFor::GivenBack,
                    Some("review_decided") => WaitFor::ReviewDecided,
                    Some(_) => return Err(k.invalid("for")),
                    None => return Err(k.missing("for")),
                };
                let seconds = k.number("seconds", 1, i64::from(MAX_WAIT_S))?;
                let given_back = reader.optional(t, "given_back")?;
                if given_back.is_some() && on != WaitFor::Reported {
                    return Err(k.invalid("given_back"));
                }
                let timeout = reader.optional(t, "timeout")?;
                match (seconds, &timeout) {
                    (Some(_), None) => return Err(k.missing("timeout")),
                    (None, Some(_)) => return Err(k.missing("seconds")),
                    _ => {}
                }
                Kind::Wait {
                    on,
                    seconds: seconds.map(|s| s as u32),
                    next: reader.needed(t, "next")?,
                    given_back,
                    timeout,
                }
            }
            "check" => {
                k.only(&[
                    "id",
                    "kind",
                    "argv",
                    "dir",
                    "timeout_s",
                    "env",
                    "metric",
                    "next",
                ])?;
                Kind::Check(Check {
                    argv: argv(&k)?,
                    dir: dir(&k)?,
                    timeout_s: k
                        .number("timeout_s", 1, i64::from(MAX_TIMEOUT_S))?
                        .map_or(DEFAULT_TIMEOUT_S, |s| s as u32),
                    env: env(&k)?,
                    metric: metric(&k)?,
                    next: reader.needed(t, "next")?,
                })
            }
            "branch" => {
                k.only(&["id", "kind", "if_true", "if_false"])?;
                Kind::Branch {
                    if_true: reader.needed(t, "if_true")?,
                    if_false: reader.needed(t, "if_false")?,
                }
            }
            "move" => {
                k.only(&["id", "kind", "column", "next"])?;
                let column = match k.string("column")?.as_deref() {
                    Some("todo") => MoveColumn::Todo,
                    Some("doing") => MoveColumn::Doing,
                    Some("blocked") => MoveColumn::Blocked,
                    Some(_) => return Err(k.invalid("column")),
                    None => return Err(k.missing("column")),
                };
                Kind::Move {
                    column,
                    next: reader.needed(t, "next")?,
                }
            }
            "message" => {
                k.only(&["id", "kind", "to", "text", "next"])?;
                let to = match k.string("to")?.as_deref() {
                    Some("leader") => MessageTo::Leader,
                    Some("person") => MessageTo::Person,
                    Some(slot) if slots.iter().any(|s| s == slot) => MessageTo::Slot(slot.into()),
                    Some(_) => return Err(FlowError::new(Code::UnknownSlot, id, "to")),
                    None => return Err(k.missing("to")),
                };
                Kind::Message {
                    to,
                    text: k.text("text")?.ok_or_else(|| k.missing("text"))?,
                    next: reader.needed(t, "next")?,
                }
            }
            "ask" => {
                k.only(&["id", "kind", "for", "text", "next", "returned"])?;
                let on = match k.string("for")?.as_deref() {
                    Some("review") => AskFor::Review,
                    Some("go_on") => AskFor::GoOn,
                    Some(_) => return Err(k.invalid("for")),
                    None => return Err(k.missing("for")),
                };
                let text = k.text("text")?;
                match (on, &text) {
                    (AskFor::GoOn, None) => return Err(k.missing("text")),
                    (AskFor::Review, Some(_)) => return Err(k.invalid("text")),
                    _ => {}
                }
                Kind::Ask {
                    on,
                    text,
                    next: reader.needed(t, "next")?,
                    returned: reader.optional(t, "returned")?,
                }
            }
            _ => return Err(k.invalid("kind")),
        };
        steps.push(Step {
            id: id.clone(),
            kind,
        });
    }
    let flow = Flow {
        name,
        slots,
        at_once,
        steps,
    };
    edges_ok(&flow)?;
    reachable(&flow)?;
    Ok(flow)
}

/// The edges' directions, loop limits, tails, and the check/branch pairs.
fn edges_ok(flow: &Flow) -> Result<(), FlowError> {
    let is_take = |to: usize| matches!(flow.steps[to].kind, Kind::Take { .. });
    let is_branch = |to: usize| matches!(flow.steps[to].kind, Kind::Branch { .. });
    for (i, step) in flow.steps.iter().enumerate() {
        let branch = matches!(step.kind, Kind::Branch { .. });
        for (key, edge) in step.kind.edges() {
            let err = |code| Err(FlowError::new(code, &step.id, &key));
            let exhausted = key.ends_with(".exhausted");
            let back = edge.to <= i && !is_take(edge.to);
            if back && exhausted {
                return err(Code::Edge);
            }
            if !back && (edge.max.is_some() || edge.exhausted.is_some()) {
                return err(Code::Edge);
            }
            if edge.tail && !branch {
                return err(Code::Edge);
            }
            let from_check_next = key == "next" && matches!(step.kind, Kind::Check(_));
            if from_check_next != is_branch(edge.to) {
                return err(Code::Branch);
            }
        }
    }
    Ok(())
}

/// Every step is reached from the first.
fn reachable(flow: &Flow) -> Result<(), FlowError> {
    let mut seen = BTreeSet::from([0usize]);
    let mut todo = vec![0usize];
    while let Some(i) = todo.pop() {
        for (_, edge) in flow.steps[i].kind.edges() {
            if seen.insert(edge.to) {
                todo.push(edge.to);
            }
        }
    }
    match flow
        .steps
        .iter()
        .enumerate()
        .find(|(i, _)| !seen.contains(i))
    {
        Some((_, s)) => Err(FlowError::new(Code::Unreachable, &s.id, "")),
        None => Ok(()),
    }
}

/// A check's `argv`: 1 to [`MAX_ARGV`] words without NUL, at most [`MAX_WORD`] bytes each, the program's not empty.
fn argv(k: &Keys) -> Result<Vec<String>, FlowError> {
    let raw = k.array("argv")?.ok_or_else(|| k.missing("argv"))?;
    if raw.is_empty() || raw.len() > MAX_ARGV {
        return Err(k.invalid("argv"));
    }
    let mut out = Vec::new();
    for v in raw {
        match v {
            toml::Value::String(w) if w.len() <= MAX_WORD && !w.contains('\0') => {
                out.push(w.clone())
            }
            _ => return Err(k.invalid("argv")),
        }
    }
    if out[0].is_empty() {
        return Err(k.invalid("argv"));
    }
    Ok(out)
}

/// A check's `dir`: `/`-separated parts, none empty but a lone `.`, none `..`, no root, no `\`, `:` or NUL (so it reads the same on
/// every system and never leaves the checkout by its words; the node checks it again on the folder itself).
fn dir(k: &Keys) -> Result<String, FlowError> {
    let Some(d) = k.string("dir")? else {
        return Ok(".".into());
    };
    let ok = !d.is_empty()
        && d.len() <= MAX_WORD
        && !d.contains(['\\', ':', '\0'])
        && !d.starts_with('/')
        && d.split('/').all(|p| !p.is_empty() && p != "..");
    if ok {
        Ok(d)
    } else {
        Err(k.invalid("dir"))
    }
}

/// A check's `env`: at most [`MAX_ENV`] names of `A-Z 0-9 _` (not starting with a digit), never `PATH`, `HOME` or `SYSTEMROOT` (the
/// clean environment's own), each with a string value without NUL.
fn env(k: &Keys) -> Result<Vec<(String, String)>, FlowError> {
    let Some(v) = k.table.get("env") else {
        return Ok(Vec::new());
    };
    let toml::Value::Table(t) = v else {
        return Err(k.invalid("env"));
    };
    if t.len() > MAX_ENV {
        return Err(k.invalid("env"));
    }
    let mut out = Vec::new();
    for (name, value) in t {
        let b = name.as_bytes();
        let name_ok = !b.is_empty()
            && b.len() <= 128
            && !b[0].is_ascii_digit()
            && b.iter()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'_')
            && !matches!(name.as_str(), "PATH" | "HOME" | "SYSTEMROOT");
        match value {
            toml::Value::String(s) if name_ok && s.len() <= MAX_WORD && !s.contains('\0') => {
                out.push((name.clone(), s.clone()));
            }
            _ => return Err(FlowError::new(Code::Invalid, &k.at, "env")),
        }
    }
    out.sort();
    Ok(out)
}

/// A check's `metric = { after = "...", at_least = N }` (or `at_most`): exactly one bound, a finite number.
fn metric(k: &Keys) -> Result<Option<Metric>, FlowError> {
    let Some(v) = k.table.get("metric") else {
        return Ok(None);
    };
    let toml::Value::Table(t) = v else {
        return Err(k.invalid("metric"));
    };
    let bad = || FlowError::new(Code::Invalid, &k.at, "metric");
    if let Some(key) = t
        .keys()
        .find(|key| !["after", "at_least", "at_most"].contains(&key.as_str()))
    {
        return Err(FlowError::new(
            Code::UnknownKey,
            &k.at,
            &format!("metric.{key}"),
        ));
    }
    let after = match t.get("after") {
        Some(toml::Value::String(a)) if !a.is_empty() && a.len() <= MAX_AFTER => a.clone(),
        _ => return Err(bad()),
    };
    let number = |v: &toml::Value| match v {
        toml::Value::Integer(n) => Some(*n as f64),
        toml::Value::Float(f) if f.is_finite() => Some(*f),
        _ => None,
    };
    let bound = match (t.get("at_least"), t.get("at_most")) {
        (Some(v), None) => Bound::AtLeast(number(v).ok_or_else(bad)?),
        (None, Some(v)) => Bound::AtMost(number(v).ok_or_else(bad)?),
        _ => return Err(bad()),
    };
    Ok(Some(Metric { after, bound }))
}

/// A table's keys, read for one place (`at`: a step's id, empty for the document).
struct Keys<'a> {
    table: &'a toml::Table,
    at: String,
}

impl<'a> Keys<'a> {
    fn new(table: &'a toml::Table, at: &str) -> Self {
        Self {
            table,
            at: at.to_string(),
        }
    }

    fn only(&self, known: &[&str]) -> Result<(), FlowError> {
        match self.table.keys().find(|key| !known.contains(&key.as_str())) {
            Some(key) => Err(FlowError::new(Code::UnknownKey, &self.at, key)),
            None => Ok(()),
        }
    }

    fn missing(&self, key: &str) -> FlowError {
        FlowError::new(Code::Missing, &self.at, key)
    }

    fn invalid(&self, key: &str) -> FlowError {
        FlowError::new(Code::Invalid, &self.at, key)
    }

    fn string(&self, key: &str) -> Result<Option<String>, FlowError> {
        match self.table.get(key) {
            None => Ok(None),
            Some(toml::Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(self.invalid(key)),
        }
    }

    /// A text of 1 to [`MAX_TEXT`] bytes.
    fn text(&self, key: &str) -> Result<Option<String>, FlowError> {
        match self.string(key)? {
            Some(t) if t.is_empty() || t.len() > MAX_TEXT || t.contains('\0') => {
                Err(self.invalid(key))
            }
            other => Ok(other),
        }
    }

    fn array(&self, key: &str) -> Result<Option<Vec<toml::Value>>, FlowError> {
        match self.table.get(key) {
            None => Ok(None),
            Some(toml::Value::Array(a)) => Ok(Some(a.clone())),
            Some(_) => Err(self.invalid(key)),
        }
    }

    /// An integer in `min..=max`.
    fn number(&self, key: &str, min: i64, max: i64) -> Result<Option<i64>, FlowError> {
        match self.table.get(key) {
            None => Ok(None),
            Some(toml::Value::Integer(n)) if (min..=max).contains(n) => Ok(Some(*n)),
            Some(_) => Err(self.invalid(key)),
        }
    }
}

/// Reads one step's edges.
struct EdgeReader<'a> {
    ids: &'a BTreeMap<String, usize>,
    at: &'a str,
}

impl EdgeReader<'_> {
    fn needed(&self, t: &toml::Table, key: &str) -> Result<Edge, FlowError> {
        self.optional(t, key)?
            .ok_or_else(|| FlowError::new(Code::Missing, self.at, key))
    }

    fn optional(&self, t: &toml::Table, key: &str) -> Result<Option<Edge>, FlowError> {
        t.get(key).map(|v| self.edge(v, key, true)).transpose()
    }

    /// An edge: a step's id, or `{ to, note, tail, max, exhausted }` (`exhausted` itself an edge with neither `max` nor `exhausted`).
    fn edge(&self, v: &toml::Value, key: &str, top: bool) -> Result<Edge, FlowError> {
        let invalid = || FlowError::new(Code::Invalid, self.at, key);
        let target = |id: &str| {
            self.ids
                .get(id)
                .copied()
                .ok_or_else(|| FlowError::new(Code::UnknownStep, self.at, key))
        };
        match v {
            toml::Value::String(id) => Ok(Edge {
                to: target(id)?,
                note: None,
                tail: false,
                max: None,
                exhausted: None,
            }),
            toml::Value::Table(t) => {
                let known: &[&str] = if top {
                    &["to", "note", "tail", "max", "exhausted"]
                } else {
                    &["to", "note", "tail"]
                };
                if let Some(k) = t.keys().find(|k| !known.contains(&k.as_str())) {
                    return Err(FlowError::new(
                        Code::UnknownKey,
                        self.at,
                        &format!("{key}.{k}"),
                    ));
                }
                let to = match t.get("to") {
                    Some(toml::Value::String(id)) => target(id)?,
                    Some(_) => return Err(invalid()),
                    None => {
                        return Err(FlowError::new(Code::Missing, self.at, &format!("{key}.to")))
                    }
                };
                let note = match t.get("note") {
                    None => None,
                    Some(toml::Value::String(n))
                        if !n.is_empty() && n.len() <= MAX_TEXT && !n.contains('\0') =>
                    {
                        Some(n.clone())
                    }
                    Some(_) => return Err(invalid()),
                };
                let tail = match t.get("tail") {
                    None => false,
                    Some(toml::Value::Boolean(b)) => *b,
                    Some(_) => return Err(invalid()),
                };
                let max = match t.get("max") {
                    None => None,
                    Some(toml::Value::Integer(n)) if (1..=i64::from(MAX_LOOP)).contains(n) => {
                        Some(*n as u8)
                    }
                    Some(_) => return Err(invalid()),
                };
                let exhausted = t
                    .get("exhausted")
                    .map(|e| self.edge(e, &format!("{key}.exhausted"), false))
                    .transpose()?
                    .map(Box::new);
                Ok(Edge {
                    to,
                    note,
                    tail,
                    max,
                    exhausted,
                })
            }
            _ => Err(invalid()),
        }
    }
}

/// ADR-0169 Amendment D (t-11088): the first `take` step of `new` that could take a card a `take` step of one of `others` (each with
/// the name it runs under) could take: the same column, and the same label or either without one. `None`: the two never compete for a
/// card, so the board's order never decides silently which flow gets it. Labels are compared as the board compares a card's with a take
/// step's, without case or outer spaces (t-15681). Every take step of each side is compared, not only the
/// first. The writer and each node refuse such a flow with `flow.overlap` (`flow`, the other's name; `step`, `new`'s step id); a flow
/// it replaces is left out of `others`.
pub fn overlap<'a>(
    new: &Flow,
    others: impl IntoIterator<Item = (&'a str, &'a Flow)>,
) -> Option<(String, String)> {
    fn takes(f: &Flow) -> impl Iterator<Item = (&str, TakeColumn, Option<&str>)> {
        f.steps.iter().filter_map(|s| match &s.kind {
            Kind::Take { column, label, .. } => Some((s.id.as_str(), *column, label.as_deref())),
            _ => None,
        })
    }
    let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
    let others: Vec<(&str, &Flow)> = others.into_iter().collect();
    for (step, column, label) in takes(new) {
        for (name, other) in &others {
            let clash = takes(other).any(|(_, c, l)| {
                c == column && l.zip(label).is_none_or(|(theirs, ours)| same(theirs, ours))
            });
            if clash {
                return Some(((*name).to_string(), step.to_string()));
            }
        }
    }
    None
}

/// The loop limit a back edge has: its own `max`, or [`DEFAULT_LOOP_MAX`].
pub fn loop_max(edge: &Edge) -> u8 {
    edge.max.unwrap_or(DEFAULT_LOOP_MAX)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// The template of `docs/specs/flows.md`, as shipped.
    const TEMPLATE: &str = r#"format = 1
name = "lead-dev-review"
slots = ["developer", "reviewer"]

[[steps]]
id = "take"
kind = "take"
column = "todo"
next = "give-developer"

[[steps]]
id = "give-developer"
kind = "give"
slot = "developer"
next = "wait-developer"

[[steps]]
id = "wait-developer"
kind = "wait"
for = "reported"
next = "tests"

[[steps]]
id = "tests"
kind = "check"
argv = ["cargo", "test"]
timeout_s = 600
next = "tests-passed"

[[steps]]
id = "tests-passed"
kind = "branch"
if_true = "give-reviewer"
if_false = { to = "give-developer", note = "The tests failed. Their output is below.", tail = true, max = 3 }

[[steps]]
id = "give-reviewer"
kind = "give"
slot = "reviewer"
next = "wait-reviewer"

[[steps]]
id = "wait-reviewer"
kind = "wait"
for = "reported"
next = "review"

[[steps]]
id = "review"
kind = "ask"
for = "review"
next = "tell-leader"

[[steps]]
id = "tell-leader"
kind = "message"
to = "leader"
text = "A task passed its review."
next = "take"
"#;

    fn err(text: &str) -> (Code, String, String) {
        let e = parse(text.as_bytes()).expect_err("refused");
        (e.code, e.at, e.key)
    }

    /// A small flow around one step under test: `take` first, the step, then a `message` back to `take`.
    fn around(step: &str) -> String {
        format!(
            "format = 1\nname = \"t\"\nslots = [\"dev\"]\n\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"s\"\n\n[[steps]]\nid = \"s\"\n{step}\n\n[[steps]]\nid = \"end\"\nkind = \"message\"\nto = \"leader\"\ntext = \"done\"\nnext = \"take\"\n"
        )
    }

    #[test]
    fn the_template_reads_as_the_spec_draws_it() {
        let f = parse(TEMPLATE.as_bytes()).unwrap();
        assert_eq!(f.name, "lead-dev-review");
        assert_eq!(f.slots, ["developer", "reviewer"]);
        assert_eq!(f.steps.len(), 9);
        let check = f.check("tests").unwrap();
        assert_eq!(check.argv, ["cargo", "test"]);
        assert_eq!((check.dir.as_str(), check.timeout_s), (".", 600));
        assert_eq!(f.steps[check.next.to].id, "tests-passed");
        let Kind::Branch { if_true, if_false } = &f.step("tests-passed").unwrap().kind else {
            panic!("a branch")
        };
        assert_eq!(f.steps[if_true.to].id, "give-reviewer");
        assert_eq!(f.steps[if_false.to].id, "give-developer");
        assert!(if_false.tail);
        assert_eq!(if_false.max, Some(3));
        assert_eq!(
            if_false.note.as_deref(),
            Some("The tests failed. Their output is below.")
        );
        assert!(f.check("tests-passed").is_none(), "a branch is no check");
        // The spec's own copy is this template, byte for byte.
        let spec = include_str!("../../../docs/specs/flows.md").replace("\r\n", "\n");
        assert!(
            spec.contains(TEMPLATE),
            "docs/specs/flows.md's template changed"
        );
    }

    #[test]
    fn every_step_kind_reads() {
        let f = parse(
            br#"format = 1
name = "all.kinds_1"
slots = ["dev", "rev"]

[[steps]]
id = "take"
kind = "take"
column = "blocked"
label = "parser"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "dev"
next = "wait"

[[steps]]
id = "wait"
kind = "wait"
for = "reported"
seconds = 3600
next = "check"
given_back = "move"
timeout = { to = "msg", note = "Took too long." }

[[steps]]
id = "check"
kind = "check"
argv = ["npm", "test", ""]
dir = "web/app"
timeout_s = 1200
env = { CI = "1", NODE_ENV = "test" }
metric = { after = "coverage:", at_least = 80.5 }
next = "branch"

[[steps]]
id = "branch"
kind = "branch"
if_true = "move"
if_false = { to = "give", max = 10, exhausted = { to = "msg", note = "Gave up." } }

[[steps]]
id = "move"
kind = "move"
column = "doing"
next = "msg"

[[steps]]
id = "msg"
kind = "message"
to = "rev"
text = "Look at it."
next = "ask"

[[steps]]
id = "ask"
kind = "ask"
for = "go_on"
text = "Go on?"
next = "take"
returned = "take"
"#,
        )
        .unwrap();
        assert!(matches!(
            f.steps[0].kind,
            Kind::Take {
                column: TakeColumn::Blocked,
                label: Some(_),
                ..
            }
        ));
        let Kind::Wait {
            on,
            seconds,
            given_back,
            timeout,
            ..
        } = &f.steps[2].kind
        else {
            panic!()
        };
        assert_eq!((*on, *seconds), (WaitFor::Reported, Some(3600)));
        assert_eq!(f.steps[given_back.as_ref().unwrap().to].id, "move");
        assert_eq!(
            timeout.as_ref().unwrap().note.as_deref(),
            Some("Took too long.")
        );
        let c = f.check("check").unwrap();
        assert_eq!(c.argv, ["npm", "test", ""]);
        assert_eq!((c.dir.as_str(), c.timeout_s), ("web/app", 1200));
        assert_eq!(
            c.env,
            [
                ("CI".to_string(), "1".to_string()),
                ("NODE_ENV".into(), "test".into())
            ]
        );
        assert_eq!(
            c.metric,
            Some(Metric {
                after: "coverage:".into(),
                bound: Bound::AtLeast(80.5)
            })
        );
        let Kind::Branch { if_false, .. } = &f.steps[4].kind else {
            panic!()
        };
        assert_eq!(if_false.max, Some(10));
        let ex = if_false.exhausted.as_ref().unwrap();
        assert_eq!(
            (f.steps[ex.to].id.as_str(), ex.note.as_deref()),
            ("msg", Some("Gave up."))
        );
        assert!(matches!(
            f.steps[5].kind,
            Kind::Move {
                column: MoveColumn::Doing,
                ..
            }
        ));
        assert!(
            matches!(&f.steps[6].kind, Kind::Message { to: MessageTo::Slot(s), .. } if s == "rev")
        );
        assert!(matches!(
            &f.steps[7].kind,
            Kind::Ask {
                on: AskFor::GoOn,
                text: Some(_),
                returned: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn a_loop_without_max_takes_the_default_and_more_than_ten_is_refused() {
        let flow = |edge: &str| {
            around(&format!(
                "kind = \"give\"\nslot = \"dev\"\nnext = \"c\"\n\n[[steps]]\nid = \"c\"\nkind = \"check\"\nargv = [\"true\"]\nnext = \"b\"\n\n[[steps]]\nid = \"b\"\nkind = \"branch\"\nif_true = \"end\"\nif_false = {edge}"
            ))
        };
        let f = parse(flow("\"s\"").as_bytes()).unwrap();
        let Kind::Branch { if_false, .. } = &f.step("b").unwrap().kind else {
            panic!()
        };
        assert_eq!((if_false.max, loop_max(if_false)), (None, DEFAULT_LOOP_MAX));
        assert_eq!(
            err(&flow("{ to = \"s\", max = 11 }")),
            (Code::Invalid, "b".into(), "if_false".into())
        );
        assert_eq!(err(&flow("{ to = \"s\", max = 0 }")).0, Code::Invalid);
        assert_eq!(
            loop_max(
                &parse(flow("{ to = \"s\", max = 10 }").as_bytes())
                    .unwrap()
                    .steps[3]
                    .kind
                    .edges()[1]
                    .1
                    .clone()
            ),
            10
        );
        // A back edge's `exhausted` must not go back itself.
        assert_eq!(
            err(&flow("{ to = \"s\", exhausted = \"c\" }")),
            (Code::Edge, "b".into(), "if_false.exhausted".into())
        );
        assert_eq!(
            err(&flow(
                "{ to = \"s\", exhausted = { to = \"end\", max = 2 } }"
            ))
            .0,
            Code::UnknownKey
        );
        // A forward edge has no `max` and no `exhausted`.
        assert_eq!(
            err(&flow("{ to = \"end\", max = 2 }")),
            (Code::Edge, "b".into(), "if_false".into())
        );
        // An edge to a `take` ends the run: not a loop, so no `max`.
        assert_eq!(err(&flow("{ to = \"take\", max = 2 }")).0, Code::Edge);
        assert!(parse(flow("\"take\"").as_bytes()).is_ok());
    }

    #[test]
    fn edges_go_where_the_format_lets_them() {
        // An edge to a step that is not there.
        assert_eq!(
            err(&around(
                "kind = \"give\"\nslot = \"dev\"\nnext = \"nowhere\""
            )),
            (Code::UnknownStep, "s".into(), "next".into())
        );
        // `tail` only on an edge that leaves a branch.
        assert_eq!(
            err(&around(
                "kind = \"give\"\nslot = \"dev\"\nnext = { to = \"end\", tail = true }"
            )),
            (Code::Edge, "s".into(), "next".into())
        );
        // A check's next is a branch, and a branch comes only after a check.
        assert_eq!(
            err(&around(
                "kind = \"check\"\nargv = [\"true\"]\nnext = \"end\""
            )),
            (Code::Branch, "s".into(), "next".into())
        );
        let lone_branch = around("kind = \"branch\"\nif_true = \"end\"\nif_false = \"end\"");
        assert_eq!(
            err(&lone_branch),
            (Code::Branch, "take".into(), "next".into())
        );
        // An edge table with no `to`, or a key it does not have.
        assert_eq!(
            err(&around(
                "kind = \"give\"\nslot = \"dev\"\nnext = { note = \"x\" }"
            )),
            (Code::Missing, "s".into(), "next.to".into())
        );
        assert_eq!(
            err(&around(
                "kind = \"give\"\nslot = \"dev\"\nnext = { to = \"end\", why = 1 }"
            )),
            (Code::UnknownKey, "s".into(), "next.why".into())
        );
    }

    #[test]
    fn a_step_nothing_leads_to_is_refused() {
        let mut text = around("kind = \"give\"\nslot = \"dev\"\nnext = \"end\"");
        text.push_str(
            "\n[[steps]]\nid = \"orphan\"\nkind = \"move\"\ncolumn = \"todo\"\nnext = \"take\"\n",
        );
        assert_eq!(
            err(&text),
            (Code::Unreachable, "orphan".into(), String::new())
        );
    }

    #[test]
    fn ids_names_and_slots_are_checked() {
        let dup = around("kind = \"give\"\nslot = \"dev\"\nnext = \"end\"")
            .replace("id = \"end\"", "id = \"s\"");
        assert_eq!(err(&dup), (Code::DuplicateId, "s".into(), "id".into()));
        assert_eq!(
            err(&around("kind = \"give\"\nslot = \"qa\"\nnext = \"end\"")),
            (Code::UnknownSlot, "s".into(), "slot".into())
        );
        assert_eq!(
            err(&around(
                "kind = \"message\"\nto = \"qa\"\ntext = \"x\"\nnext = \"end\""
            ))
            .0,
            Code::UnknownSlot
        );
        let ok = around("kind = \"give\"\nslot = \"dev\"\nnext = \"end\"");
        assert_eq!(
            err(&ok.replace("name = \"t\"", "name = \"Bad\"")),
            (Code::Invalid, String::new(), "name".into())
        );
        assert_eq!(
            err(&ok.replace("name = \"t\"", "")),
            (Code::Missing, String::new(), "name".into())
        );
        assert_eq!(
            err(&ok.replace("slots = [\"dev\"]", "slots = [\"dev\", \"dev\"]")).0,
            Code::Invalid
        );
        assert_eq!(
            err(&ok.replace("id = \"s\"", "id = \"-s\"")),
            (Code::Invalid, String::new(), "id".into())
        );
        assert!(
            name_ok("a")
                && name_ok("0.x_y-z")
                && !name_ok("")
                && !name_ok("_a")
                && !name_ok(&"a".repeat(65))
        );
    }

    /// Amendment G decision 1: the owner signs how many cards at once, 1 to 16; a flow that does not say it has one.
    #[test]
    fn a_flow_says_how_many_cards_it_has_at_once() {
        let one = around("kind = \"give\"\nslot = \"dev\"\nnext = \"end\"");
        let with = |n: &str| one.replace("format = 1", &format!("format = 1\nat_once = {n}"));
        assert_eq!(parse(one.as_bytes()).unwrap().at_once, 1);
        for n in [1u8, 3, 16] {
            assert_eq!(parse(with(&n.to_string()).as_bytes()).unwrap().at_once, n);
        }
        for bad in ["0", "17", "-1", "\"3\"", "3.0"] {
            assert_eq!(
                err(&with(bad)),
                (Code::Invalid, String::new(), "at_once".into()),
                "{bad}"
            );
        }
    }

    /// Amendment G decision 3: a take looks for a free hand of the slot its card goes to first.
    #[test]
    fn a_take_knows_the_slot_its_card_goes_to_first() {
        let first = |step: &str| {
            let f = parse(around(step).as_bytes()).unwrap();
            f.first_give(0).map(str::to_string)
        };
        let give = "kind = \"give\"\nslot = \"dev\"\nnext = \"end\"";
        assert_eq!(first(give).as_deref(), Some("dev"));
        let told = format!(
            "kind = \"message\"\nto = \"leader\"\ntext = \"taken\"\nnext = \"g\"\n\n[[steps]]\nid = \"g\"\n{give}"
        );
        assert_eq!(first(&told).as_deref(), Some("dev"));
        let asked = format!(
            "kind = \"wait\"\nfor = \"reported\"\nnext = \"g\"\n\n[[steps]]\nid = \"g\"\n{give}"
        );
        assert_eq!(first(&asked), None);
        assert_eq!(
            first("kind = \"move\"\ncolumn = \"blocked\"\nnext = \"end\""),
            None,
            "round to the next take, with no give"
        );
    }

    #[test]
    fn unknown_keys_and_formats_are_refused() {
        let ok = around("kind = \"give\"\nslot = \"dev\"\nnext = \"end\"");
        assert!(parse(ok.as_bytes()).is_ok());
        assert_eq!(
            err(&format!("extra = 1\n{ok}")),
            (Code::UnknownKey, String::new(), "extra".into())
        );
        assert_eq!(
            err(&around(
                "kind = \"give\"\nslot = \"dev\"\nnext = \"end\"\nwhen = \"now\""
            )),
            (Code::UnknownKey, "s".into(), "when".into())
        );
        assert_eq!(err(&ok.replace("format = 1", "format = 2")).0, Code::Format);
        assert_eq!(
            err(&ok.replace("format = 1", "format = \"1\"")).0,
            Code::Format
        );
        assert_eq!(err(&ok.replace("format = 1\n", "")).0, Code::Format);
        assert_eq!(
            err(&around("kind = \"loop\"\nnext = \"end\"")),
            (Code::Invalid, "s".into(), "kind".into())
        );
        assert_eq!(err("format = 1\nname = ").0, Code::NotToml);
        assert_eq!(parse(&[0xff, 0xfe]).unwrap_err().code, Code::NotText);
        assert_eq!(
            err("format = 1\nname = \"t\"\nsteps = []\n"),
            (Code::Invalid, String::new(), "steps".into())
        );
    }

    #[test]
    fn a_too_large_flow_is_refused_before_it_is_read() {
        let mut text = around("kind = \"give\"\nslot = \"dev\"\nnext = \"end\"");
        text.push('#');
        text.push_str(&"x".repeat(MAX_BYTES));
        assert_eq!(parse(text.as_bytes()).unwrap_err().code, Code::TooLarge);
        let steps: String = (0..=MAX_STEPS)
            .map(|i| format!("\n[[steps]]\nid = \"m{i}\"\nkind = \"move\"\ncolumn = \"todo\"\nnext = \"m{}\"\n", i + 1))
            .collect();
        assert_eq!(
            err(&format!("format = 1\nname = \"t\"\n{steps}")),
            (Code::Invalid, String::new(), "steps".into())
        );
    }

    #[test]
    fn a_checks_words_folder_environment_and_metric_are_checked() {
        let check = |extra: &str| {
            around(&format!("kind = \"check\"\n{extra}\nnext = \"b\"\n\n[[steps]]\nid = \"b\"\nkind = \"branch\"\nif_true = \"end\"\nif_false = \"end\""))
        };
        let ok =
            |extra: &str| parse(check(extra).as_bytes()).map(|f| f.check("s").cloned().unwrap());
        let bad = |extra: &str| parse(check(extra).as_bytes()).unwrap_err();
        assert_eq!(bad("").key, "argv");
        assert_eq!(bad("argv = []").code, Code::Invalid);
        assert_eq!(bad("argv = [\"\"]").code, Code::Invalid);
        assert_eq!(bad("argv = \"cargo test\"").code, Code::Invalid);
        assert_eq!(
            bad(&format!(
                "argv = [{}]",
                vec!["\"x\""; MAX_ARGV + 1].join(",")
            ))
            .code,
            Code::Invalid
        );
        assert_eq!(ok("argv = [\"a\"]").unwrap().timeout_s, DEFAULT_TIMEOUT_S);
        assert_eq!(
            ok("argv = [\"a\"]\ntimeout_s = 3600").unwrap().timeout_s,
            3600
        );
        assert_eq!(bad("argv = [\"a\"]\ntimeout_s = 3601").key, "timeout_s");
        assert_eq!(bad("argv = [\"a\"]\ntimeout_s = 0").key, "timeout_s");
        for d in ["..", "a/../..", "/etc", "a//b", "a\\b", "C:/x", "a/..", ""] {
            assert_eq!(
                bad(&format!("argv = [\"a\"]\ndir = {d:?}")).key,
                "dir",
                "{d}"
            );
        }
        for d in [".", "a", "a/b", "./a", "a/./b", "a.b/c-d"] {
            assert_eq!(ok(&format!("argv = [\"a\"]\ndir = {d:?}")).unwrap().dir, d);
        }
        for e in [
            "{ path = \"x\" }",
            "{ PATH = \"x\" }",
            "{ HOME = \"x\" }",
            "{ SYSTEMROOT = \"x\" }",
            "{ 1A = \"x\" }",
            "{ A = 1 }",
            "\"A=1\"",
        ] {
            assert_eq!(bad(&format!("argv = [\"a\"]\nenv = {e}")).key, "env", "{e}");
        }
        assert_eq!(
            ok("argv = [\"a\"]\nenv = { B_2 = \"y\", A = \"x\" }")
                .unwrap()
                .env,
            [
                ("A".to_string(), "x".to_string()),
                ("B_2".into(), "y".into())
            ]
        );
        assert_eq!(
            ok("argv = [\"a\"]\nmetric = { after = \"lines:\", at_most = 3 }")
                .unwrap()
                .metric
                .unwrap()
                .bound,
            Bound::AtMost(3.0)
        );
        for m in [
            "{ after = \"x\" }",
            "{ after = \"x\", at_least = 1, at_most = 2 }",
            "{ after = \"\", at_least = 1 }",
            "{ at_least = 1 }",
            "{ after = \"x\", at_least = \"1\" }",
            "{ after = \"x\", at_least = nan }",
            "{ after = \"x\", at_least = inf }",
        ] {
            assert_eq!(
                bad(&format!("argv = [\"a\"]\nmetric = {m}")).key,
                "metric",
                "{m}"
            );
        }
        assert_eq!(
            bad("argv = [\"a\"]\nmetric = { after = \"x\", at_least = 1, over = 2 }").key,
            "metric.over"
        );
    }

    #[test]
    fn wait_and_ask_take_their_edges_only_as_they_should() {
        assert_eq!(err(&around("kind = \"wait\"\nnext = \"end\"")).1, "s");
        assert_eq!(
            err(&around("kind = \"wait\"\nfor = \"done\"\nnext = \"end\"")).2,
            "for"
        );
        assert_eq!(
            err(&around(
                "kind = \"wait\"\nfor = \"reported\"\nseconds = 60\nnext = \"end\""
            ))
            .2,
            "timeout"
        );
        assert_eq!(
            err(&around(
                "kind = \"wait\"\nfor = \"reported\"\ntimeout = \"end\"\nnext = \"end\""
            ))
            .2,
            "seconds"
        );
        assert_eq!(
            err(&around(
                "kind = \"wait\"\nfor = \"review_decided\"\ngiven_back = \"end\"\nnext = \"end\""
            ))
            .2,
            "given_back"
        );
        assert_eq!(err(&around("kind = \"wait\"\nfor = \"reported\"\nseconds = 0\ntimeout = \"end\"\nnext = \"end\"")).2, "seconds");
        assert_eq!(
            err(&around("kind = \"ask\"\nfor = \"go_on\"\nnext = \"end\"")).2,
            "text"
        );
        assert_eq!(
            err(&around(
                "kind = \"ask\"\nfor = \"review\"\ntext = \"x\"\nnext = \"end\""
            ))
            .2,
            "text"
        );
        assert_eq!(
            err(&around(
                "kind = \"move\"\ncolumn = \"done\"\nnext = \"end\""
            ))
            .2,
            "column"
        );
        assert_eq!(
            err(&around(
                "kind = \"take\"\ncolumn = \"doing\"\nnext = \"end\""
            ))
            .2,
            "column"
        );
        assert_eq!(
            err(&around(
                "kind = \"message\"\nto = \"leader\"\ntext = \"\"\nnext = \"end\""
            ))
            .2,
            "text"
        );
        let long = "x".repeat(MAX_TEXT + 1);
        assert_eq!(
            err(&around(&format!(
                "kind = \"message\"\nto = \"leader\"\ntext = \"{long}\"\nnext = \"end\""
            )))
            .2,
            "text"
        );
    }

    // Use fixed format limits so changing the implementation's constants cannot move the expectations.
    // An odd byte length ends in ASCII, keeping the whole string valid UTF-8.
    fn word(bytes: usize) -> String {
        "ü".repeat(bytes / 2) + if bytes % 2 == 1 { "x" } else { "" }
    }

    fn accepts_through(key: &str, limit: usize, make: impl Fn(usize) -> String) {
        for n in [limit - 1, limit, limit + 1] {
            let result = parse(make(n).as_bytes());
            if n <= limit {
                assert!(result.is_ok(), "{key} at {n}: {:?}", result.err());
            } else {
                let error = result.expect_err("one over the limit");
                assert_eq!(
                    (error.code, error.key.as_str()),
                    (Code::Invalid, key),
                    "{key} at {n}"
                );
            }
        }
    }

    #[test]
    fn the_document_fits_exactly_64_kib_and_64_steps() {
        let header = "format=1\nname='f'\n";
        let base = format!("{header}[[steps]]\nid='t'\nkind='take'\nnext='t'\n#");
        for n in [65_535, 65_536, 65_537] {
            let doc = base.clone() + &"x".repeat(n - base.len());
            assert_eq!(
                parse(doc.as_bytes()).err().map(|e| e.code),
                (n > 65_536).then_some(Code::TooLarge),
                "{n}"
            );
        }
        accepts_through("steps", 64, |n| {
            let mut s = header.to_owned();
            for i in 0..n {
                s += &format!(
                    "[[steps]]\nid='s{i}'\nkind='take'\nnext='s{}'\n",
                    (i + 1) % n
                );
            }
            s
        });
    }

    #[test]
    fn label_message_and_note_limits_count_bytes() {
        accepts_through("label", 32, |n| {
            around(&format!("kind='take'\nlabel='{}'\nnext='end'", word(n)))
        });
        accepts_through("text", 1024, |n| {
            around(&format!(
                "kind='message'\nto='person'\ntext='{}'\nnext='end'",
                word(n)
            ))
        });
        accepts_through("next", 1024, |n| {
            around(&format!(
                "kind='take'\nnext={{to='end',note='{}'}}",
                word(n)
            ))
        });
    }

    #[test]
    fn checks_accept_the_last_argument_and_variable_and_the_last_byte_of_each_field() {
        let check = |fields: String| {
            around(&format!("kind='check'\n{fields}\nnext='b'\n[[steps]]\nid='b'\nkind='branch'\nif_true='end'\nif_false='end'"))
        };
        accepts_through("argv", 64, |n| {
            check(format!("argv=[{}]", vec!["'x'"; n].join(",")))
        });
        accepts_through("argv", 4096, |n| check(format!("argv=['x','{}']", word(n))));
        accepts_through("dir", 4096, |n| {
            check(format!("argv=['x']\ndir='{}'", word(n)))
        });
        accepts_through("env", 32, |n| {
            let entries = (0..n)
                .map(|i| format!("N{i}='x'"))
                .collect::<Vec<_>>()
                .join(",");
            check(format!("argv=['x']\nenv={{{entries}}}"))
        });
        accepts_through("env", 128, |n| {
            check(format!("argv=['x']\nenv={{{}='x'}}", "X".repeat(n)))
        });
        accepts_through("env", 4096, |n| {
            check(format!("argv=['x']\nenv={{A='{}'}}", word(n)))
        });
        accepts_through("metric", 256, |n| {
            check(format!(
                "argv=['x']\nmetric={{after='{}',at_most=1}}",
                word(n)
            ))
        });
    }

    #[test]
    fn a_check_loop_can_exit_to_a_non_branch_step() {
        let flow = around(
            "kind='check'\nargv=['x']\nnext='b'\n\
             [[steps]]\nid='b'\nkind='branch'\nif_true='c'\nif_false='end'\n\
             [[steps]]\nid='c'\nkind='check'\nargv=['x']\nnext={to='b',max=1,exhausted='end'}",
        );
        assert!(parse(flow.as_bytes()).is_ok());
        let bad = flow.replace("exhausted='end'", "exhausted='another'")
            + "\n[[steps]]\nid='another'\nkind='branch'\nif_true='end'\nif_false='end'";
        assert_eq!(
            err(&bad),
            (Code::Branch, "c".into(), "next.exhausted".into())
        );
    }

    /// A flow of one `take` step per (column, label) given, then a message back to the first take, for [`overlap`].
    fn takes_flow(name: &str, takes: &[(&str, Option<&str>)]) -> Flow {
        let mut text = format!("format = 1\nname = \"{name}\"\nslots = []\n");
        for (i, (column, label)) in takes.iter().enumerate() {
            let next = if i + 1 < takes.len() {
                format!("take-{}", i + 1)
            } else {
                "tell".into()
            };
            text += &format!("\n[[steps]]\nid = \"take-{i}\"\nkind = \"take\"\ncolumn = \"{column}\"\nnext = \"{next}\"\n");
            if let Some(l) = label {
                text += &format!("label = \"{l}\"\n");
            }
        }
        text += "\n[[steps]]\nid = \"tell\"\nkind = \"message\"\nto = \"leader\"\ntext = \"t\"\nnext = \"take-0\"\n";
        parse(text.as_bytes()).unwrap()
    }

    /// ADR-0169 Amendment D (t-11088): two flows overlap when a take step of each reads the same column with the same label or either
    /// without one, whichever of their take steps it is; different labels, or different columns, never do.
    #[test]
    fn flows_overlap_only_where_their_take_steps_could_take_the_same_card() {
        let bug = takes_flow("bugs", &[("todo", Some("bug"))]);
        let any = takes_flow("any", &[("todo", None)]);
        let feature = takes_flow("features", &[("todo", Some("feature"))]);
        let blocked_bug = takes_flow("unblock", &[("blocked", Some("bug"))]);
        let late = takes_flow("late", &[("blocked", Some("x")), ("todo", Some("bug"))]);
        let clash = |new: &Flow, other: &Flow| overlap(new, [(other.name.as_str(), other)]);

        assert_eq!(
            clash(&bug, &bug),
            Some(("bugs".into(), "take-0".into())),
            "equal labels"
        );
        assert!(clash(&bug, &any).is_some(), "the other takes any label");
        assert!(clash(&any, &bug).is_some(), "the new one takes any label");
        assert!(clash(&any, &any).is_some(), "both take any label");
        assert_eq!(
            clash(&bug, &feature),
            None,
            "different labels in one column"
        );
        assert_eq!(
            clash(&bug, &blocked_bug),
            None,
            "one label in different columns"
        );
        // t-15681: as the board reads labels, or both flows would take the same cards.
        let shouted = takes_flow("shouted", &[("todo", Some(" BUG "))]);
        assert!(clash(&bug, &shouted).is_some());
        assert!(clash(&shouted, &bug).is_some());
        // A later take step counts: checking only the first would miss these.
        assert_eq!(clash(&late, &bug), Some(("bugs".into(), "take-1".into())));
        assert_eq!(clash(&bug, &late), Some(("late".into(), "take-0".into())));
        // Several flows in force: the first that clashes is named; none clash, none named.
        assert_eq!(
            overlap(&any, [("features", &feature), ("bugs", &bug)]),
            Some(("features".into(), "take-0".into()))
        );
        assert_eq!(
            overlap(&bug, [("features", &feature), ("unblock", &blocked_bug)]),
            None
        );
        assert_eq!(overlap(&bug, []), None);
    }
}
