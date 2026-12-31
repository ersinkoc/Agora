//! What a permission request says about itself, for the card a person answers (t-13509).
//!
//! ACP lets an agent say a tool call once (`tool_call`) and then name only its id in `session/request_permission`, and lets it put the
//! change in `content` and `locations` instead of `rawInput`. The detail of the approval is what the person reads and what is signed, so
//! it is put together here from all of that. The bridge's own keys stand first, so a cut never takes them away; they are data, and the
//! words around them are the client's.

use super::*;
use std::collections::VecDeque;

/// The most open calls remembered at once; the oldest is forgotten first.
const CALLS_MAX: usize = 32;
/// The most text of the paths kept of one call's diffs (and as much of its locations). A longer list is written as a cut one.
const PATHS_MAX: usize = 8 * 1024;
/// The most text of the choices of one request, as written. A request whose choices do not fit is not asked: a person would choose among part of them.
const CHOICES_MAX: usize = 2 * 1024;

const CHOICES: &str = "choices";
const TAKES: &str = "allow_takes";
const FILES: &str = "files";
const LOCATIONS: &str = "locations";
/// The keys an agent's input names its one file with, in the order a client looks for it.
const PATH_KEYS: [&str; 5] = ["file_path", "filePath", "notebook_path", "path", "abs_path"];
/// The keys a client shows instead of a file, when the input has one.
const BEFORE_PATH: [&str; 6] = ["command", "cmd", "pattern", "query", "url", "uri"];

/// Paths in the order they came, each once.
#[derive(Debug, Default, Clone, PartialEq)]
struct Paths {
    list: Vec<String>,
    bytes: usize,
    /// Some were left out: the list is never shown as a whole one.
    cut: bool,
}

impl Paths {
    /// These and `more`, each once.
    fn and(self, more: Self) -> Self {
        let both = Self::of(self.list.iter().chain(&more.list).map(String::as_str));
        Self {
            cut: both.cut || self.cut || more.cut,
            ..both
        }
    }

    fn of<'a>(paths: impl Iterator<Item = &'a str>) -> Self {
        let mut p = Self::default();
        for path in paths.filter(|p| !p.is_empty()) {
            if p.list.iter().any(|have| have == path) {
                continue;
            }
            if p.bytes + path.len() > PATHS_MAX {
                p.cut = true;
                break;
            }
            p.bytes += path.len();
            p.list.push(path.to_string());
        }
        p
    }
}

/// An agent's raw input as an approval needs it: its JSON text, bounded, and what must be known of the whole of it.
#[derive(Debug, Clone, PartialEq)]
struct Input {
    text: String,
    cut: bool,
    object: bool,
    /// Which of the bridge's own keys it uses itself.
    own_keys: Vec<&'static str>,
    named: Paths,
}

impl Input {
    fn of(v: &Value) -> Self {
        let o = v.as_object();
        let (text, cut) = match o {
            Some(o) => target_first(o),
            None => capped(v, MAX_DETAIL),
        };
        let own_keys = [CHOICES, TAKES, FILES, LOCATIONS]
            .into_iter()
            .filter(|k| o.is_some_and(|o| o.contains_key(*k)))
            .collect();
        // What a person sees named: the one file that is the request's subject, and a list of files, which a client draws whole.
        let one = o
            .filter(|o| !BEFORE_PATH.iter().any(|k| o.contains_key(*k)))
            .and_then(|o| PATH_KEYS.iter().find_map(|k| o.get(*k)))
            .and_then(Value::as_str);
        let many = o.and_then(|o| o.get(FILES)).and_then(Value::as_array);
        let named = one
            .into_iter()
            .chain(many.into_iter().flatten().filter_map(Value::as_str));
        Self {
            text,
            cut,
            object: o.is_some(),
            own_keys,
            named: Paths::of(named),
        }
    }

    /// Whether the input itself names `path`, written whole or from the session's folder.
    fn names(&self, path: &str, cwd: &str) -> bool {
        self.named.list.iter().any(|n| {
            n == path
                || path
                    .strip_prefix(cwd)
                    .and_then(|rest| rest.strip_prefix('/'))
                    .is_some_and(|rest| !cwd.is_empty() && rest == n)
        })
    }
}

/// What a `toolCall`, a `tool_call` or a `tool_call_update` says of its call. `None`: it does not say.
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct Call {
    title: Option<String>,
    kind: Option<String>,
    input: Option<Input>,
    files: Option<Paths>,
    locations: Option<Paths>,
}

impl Call {
    fn of(u: &Value) -> Self {
        let text = |k: &str| {
            u.get(k)
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(|s| clip(s, APPROVAL_TEXT_MAX))
        };
        let paths = |k: &str, diffs: bool| {
            let items = u.get(k)?.as_array()?;
            let p = Paths::of(
                items
                    .iter()
                    .filter(|c| !diffs || c.get("type").and_then(Value::as_str) == Some("diff"))
                    .filter_map(|c| c.get("path")?.as_str()),
            );
            (p != Paths::default()).then_some(p)
        };
        Self {
            title: text("title"),
            kind: text("kind"),
            input: u.get("rawInput").filter(|v| !v.is_null()).map(Input::of),
            // A later line without diffs (a tool's output) does not take back the ones it announced.
            files: paths("content", true),
            locations: paths("locations", false),
        }
    }

    /// What a request says itself, and what is known of its call (`self`) where it says nothing. Of the files it takes both: one too many
    /// is the harmless side.
    fn asked(self, request: Self) -> Self {
        let both = |a: Option<Paths>, b: Option<Paths>| match (a, b) {
            (Some(a), Some(b)) => Some(a.and(b)),
            (a, b) => a.or(b),
        };
        Self {
            files: both(self.files.clone(), request.files.clone()),
            locations: both(self.locations.clone(), request.locations.clone()),
            ..self.with(request)
        }
    }

    /// `self` with what `newer` says in its place.
    fn with(self, newer: Self) -> Self {
        Self {
            title: newer.title.or(self.title),
            kind: newer.kind.or(self.kind),
            input: newer.input.or(self.input),
            files: newer.files.or(self.files),
            locations: newer.locations.or(self.locations),
        }
    }

    /// The approval's action: the agent's own title, else the kind of call, else a word that says there is none (the client says so).
    pub(super) fn action(&self) -> String {
        self.title
            .clone()
            .or_else(|| self.kind.clone())
            .unwrap_or_else(|| "permission".to_string())
    }

    /// The approval's detail: the agent's input as JSON, with what the bridge must add before it. Without anything to add it is the input
    /// as it came. An input that uses one of the added keys itself, or is no object, stands whole under `request`, so nothing the agent
    /// wrote can stand in the place of what the bridge says.
    pub(super) fn detail(&self, choices: Option<&Choices>, cwd: &str) -> String {
        let head_len = choices.map_or(0, |c| c.text.len() + 1);
        // An input that will be cut cannot be relied on to name anything.
        let whole = |i: &Input| !i.cut && i.text.len() + head_len <= MAX_DETAIL;
        let named = |p: &String| {
            self.input
                .as_ref()
                .is_some_and(|i| whole(i) && i.names(p, cwd))
        };
        let files = self
            .files
            .as_ref()
            .filter(|f| f.cut || !f.list.iter().all(named));
        let of_files = |p: &String| self.files.as_ref().is_some_and(|f| f.list.contains(p));
        let locations = self.locations.as_ref().map(|l| Paths {
            list: l
                .list
                .iter()
                .filter(|p| !named(p) && !of_files(p))
                .cloned()
                .collect(),
            ..l.clone()
        });
        let locations = locations.filter(|l| l.cut || !l.list.is_empty());

        let mut head: Vec<String> = Vec::new();
        let mut adds: Vec<&str> = Vec::new();
        if let Some(c) = choices {
            head.push(c.text.clone());
            adds.extend([CHOICES, TAKES]);
        }
        if let Some(f) = files {
            let list = json!(f.list).to_string();
            if f.cut {
                // The rest of the list is unknown, so the text ends inside it, as every cut detail does.
                head.push(format!(
                    "\"{FILES}\":{}",
                    list.strip_suffix(']').unwrap_or(&list)
                ));
                return cut_at(format!("{{{}", head.join(",")), MAX_DETAIL, true);
            }
            head.push(format!("\"{FILES}\":{list}"));
            adds.push(FILES);
        }
        if locations.is_some() {
            adds.push(LOCATIONS);
        }
        let input = self.input.as_ref();
        // `allow_takes` in an agent's own input would read as the bridge's word.
        let clash =
            input.is_some_and(|i| i.own_keys.iter().any(|k| *k == TAKES || adds.contains(k)));
        if adds.is_empty() && !clash {
            return input
                .map(|i| cut_at(i.text.clone(), MAX_DETAIL, i.cut))
                .unwrap_or_default();
        }
        let mut whole = true;
        if let Some(i) = input {
            whole = !i.cut;
            if clash || !i.object {
                head.push(format!("\"request\":{}", i.text));
            } else {
                let inside = i.text.strip_prefix('{').unwrap_or(&i.text);
                let inside = if i.cut {
                    inside
                } else {
                    inside.strip_suffix('}').unwrap_or(inside)
                };
                if !inside.is_empty() {
                    head.push(inside.to_string());
                }
            }
        }
        // A location may only be looked at, so it stands last: a long input takes its place before a file that changes loses its own.
        if let Some(l) = locations.filter(|_| whole) {
            let list = json!(l.list).to_string();
            whole = !l.cut;
            head.push(format!(
                "\"{LOCATIONS}\":{}",
                if whole {
                    list.as_str()
                } else {
                    list.strip_suffix(']').unwrap_or(&list)
                }
            ));
        }
        let end = if whole { "}" } else { "" };
        cut_at(format!("{{{}{end}", head.join(",")), MAX_DETAIL, !whole)
    }
}

/// The open calls of the running turn, by their id.
#[derive(Debug, Default)]
pub(super) struct Calls {
    open: VecDeque<(String, Call)>,
    /// The session's folder, as the node gave it to the agent.
    pub(super) cwd: String,
}

impl Calls {
    /// Whether a call the running turn made has not ended.
    pub(super) fn any(&self) -> bool {
        !self.open.is_empty()
    }

    /// A `tool_call` or `tool_call_update` of the running session.
    pub(super) fn note(&mut self, u: &Value) {
        let Some(id) = call_id(u) else { return };
        let had = self.open.iter().position(|(k, _)| k == id);
        if matches!(
            u.get("status").and_then(Value::as_str),
            Some("completed" | "failed")
        ) {
            if let Some(at) = had {
                self.open.remove(at);
            }
            return;
        }
        let now = Call::of(u);
        if let Some((_, call)) = had.and_then(|at| self.open.get_mut(at)) {
            *call = std::mem::take(call).with(now);
            return;
        }
        if self.open.len() == CALLS_MAX {
            self.open.pop_front();
        }
        self.open.push_back((id.to_string(), now));
    }

    /// What is known of the call a permission request is about; the request's own words win.
    pub(super) fn asked(&self, call: &Value) -> Call {
        let now = Call::of(call);
        let known = call_id(call).and_then(|id| self.open.iter().find(|(k, _)| k == id));
        match known {
            Some((_, before)) => before.clone().asked(now),
            None => now,
        }
    }

    pub(super) fn clear(&mut self) {
        self.open.clear();
    }

    /// Ends the open call with this exact id (t-17598: when a `session/update` line that ended it was too long to read).
    pub(super) fn end(&mut self, id: &str) {
        if let Some(at) = self.open.iter().position(|(k, _)| k == id) {
            self.open.remove(at);
        }
    }
}

fn call_id(u: &Value) -> Option<&str> {
    u.get("toolCallId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && id.len() <= 256)
}

/// The answers of a request that offers more than one way to allow it once, and the one an Allow takes, as they stand in the detail.
#[derive(Debug, PartialEq)]
pub(super) struct Choices {
    text: String,
}

impl Choices {
    /// `names`: of every `allow_once` option, in order; Allow takes the first. `Ok(None)`: there is nothing to choose. `Err`: the choice
    /// cannot be told truthfully (a name is empty, reads the same as another or holds a control character, or they do not all fit), so
    /// the request must not be asked.
    pub(super) fn of(names: &[&str]) -> Result<Option<Self>, ()> {
        let (Some(first), true) = (names.first(), names.len() > 1) else {
            return Ok(None);
        };
        let mut seen: Vec<String> = Vec::new();
        for name in names {
            let read = name.split_whitespace().collect::<Vec<_>>().join(" ");
            let plain = crate::text::strip_controls(name, crate::text::Style::Label) == **name;
            if !plain || read.is_empty() || seen.contains(&read) {
                return Err(());
            }
            seen.push(read);
        }
        let text = format!(
            "\"{CHOICES}\":{},\"{TAKES}\":{}",
            json!(names),
            json!(first)
        );
        // Measured as written: an escape is up to six times its character, and the first name stands twice.
        if text.len() > CHOICES_MAX {
            return Err(());
        }
        Ok(Some(Self { text }))
    }
}

/// An object as [`capped`] writes it, with what it is aimed at (its command and its file) before the rest: a cut takes the end, and a new
/// file's text must not push out where it goes.
fn target_first(o: &serde_json::Map<String, Value>) -> (String, bool) {
    let first = || PATH_KEYS.iter().chain(&BEFORE_PATH).copied();
    let rest = o
        .iter()
        .filter(|(k, _)| !first().any(|f| f == k.as_str()))
        .map(|(k, v)| (k.as_str(), v));
    let all = first()
        .filter_map(|k| o.get_key_value(k))
        .map(|(k, v)| (k.as_str(), v))
        .chain(rest);
    let mut text = String::from("{");
    for (k, v) in all {
        if text.len() > 1 {
            text.push(',');
        }
        let (key, long) = capped(&json!(k), MAX_DETAIL);
        text.push_str(&key);
        if long {
            return (text, true);
        }
        text.push(':');
        let (value, cut) = capped(v, MAX_DETAIL);
        text.push_str(&value);
        if cut || text.len() > MAX_DETAIL {
            return (text, true);
        }
    }
    text.push('}');
    (text, false)
}

/// `v` as JSON text of at most `max` bytes, and whether it was longer. No more than that is ever written, however large `v` is.
fn capped(v: &Value, max: usize) -> (String, bool) {
    struct Room {
        kept: Vec<u8>,
        left: usize,
    }
    impl Write for Room {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            let n = b.len().min(self.left);
            if n == 0 && !b.is_empty() {
                return Err(io::ErrorKind::WriteZero.into());
            }
            self.kept.extend_from_slice(&b[..n]);
            self.left -= n;
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut room = Room {
        kept: Vec::new(),
        left: max,
    };
    let cut = serde_json::to_writer(&mut room, v).is_err();
    let text = match String::from_utf8(room.kept) {
        Ok(s) => s,
        Err(e) => {
            let end = e.utf8_error().valid_up_to();
            let mut b = e.into_bytes();
            b.truncate(end);
            String::from_utf8(b).unwrap_or_default()
        }
    };
    (text, cut)
}

/// `s` in at most `max` bytes, ending with "…" when it was longer or `cut` says it is already a part.
pub(super) fn cut_at(mut s: String, max: usize, cut: bool) -> String {
    if !cut && s.len() <= max {
        return s;
    }
    s.truncate(s.floor_char_boundary(max - '…'.len_utf8()));
    s.push('…');
    s
}
