//! ADR-0200 layer 1: a terminal agent's permission prompt, asked by its waiting hook on the agent's own socket
//! (`agora/request_permission`), shown as a card and answered by a person's signed decision.
//!
//! The node renders the card from the tool's input itself ([`render`]), raises it with the single answer only
//! ([`crate::approvals::NodeApprovals::request_hook`]) and keeps one open question per agent ([`HookAsks`]). A verified answer is
//! handed to the waiting hook as a word (`allow` or `deny`) only while the question is still open; anything that ends it first (a
//! key at the terminal, the agent moving on, the hook giving up, the agent ending, the hub link going down) closes it, withdraws the
//! card and leaves the tool's own dialog to decide. A late answer is refused (`approval.answered_elsewhere`) and spends nothing.
//!
//! Lock order: [`HookAsks`]' own lock, then the approvals' routes, then their queue (as [`crate::approvals::NodeApprovals`] takes
//! them), then the event log. Nothing under the approvals' locks or the event log ever takes [`HookAsks`]' lock.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};

use agora_core::{AgentId, AgentState};
use serde_json::{json, Value};

use crate::approvals::{
    agent_card_words, words_cut, ApprovalError, NodeApprovals, Pending, Resolution, Verdict,
    HOOK_ROUTE, MAX_AGENT_ACTION_BYTES, MAX_AGENT_DETAIL_BYTES,
};
use crate::supervisor::SupervisorEvent;

/// The most questions open on a node at once, over all agents (each holds its hook's connection and thread). One more is answered
/// `busy` at once, and the tool's own dialog decides.
pub const MAX_OPEN_ASKS: usize = 32;
/// The longest tool input a request may carry (its compact JSON, bytes).
pub const MAX_ASK_INPUT: usize = 64 * 1024;
/// How many closed question ids are remembered, so a late answer is told it came too late rather than that the id is unknown.
const CLOSED_MEMORY: usize = 1024;

/// Why a question ended without the person's answer from the window: the closed set of words the hook is told (`ended`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskEnd {
    /// Nobody could answer: the hub link is down or not set up, or no device is trusted (D1), and no card was raised; or the hub link
    /// went down while the card was open ([`HookAsks::close_all`]), and it was withdrawn.
    NoOne,
    /// Another question of the agent is open, or the node holds [`MAX_OPEN_ASKS`]. No card was raised.
    Busy,
    /// The rendered input was cut, or is over the card's limit (D2). No card was raised.
    Cut,
    /// Replacing the node's secret values changed the input, so the card could not show what the tool runs (D5). No card was raised.
    Secret,
    /// The card's or the hook's time ran out.
    Expired,
    /// It was answered at the terminal: a key reached it, a prompt was typed, the agent moved on or reported the end.
    Elsewhere,
    /// The hook went away, the endpoint closed, or the agent stopped, ended or was restarted.
    Closed,
}

impl AskEnd {
    /// The word the hook is told.
    pub fn word(self) -> &'static str {
        match self {
            Self::NoOne => "no_one",
            Self::Busy => "busy",
            Self::Cut => "cut",
            Self::Secret => "secret",
            Self::Expired => "expired",
            Self::Elsewhere => "elsewhere",
            Self::Closed => "closed",
        }
    }
}

/// What the waiting hook is handed: the person's verified decision as a word, or why the question ended (D6: no text of the node's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskDecision {
    Allow,
    Deny,
    Ended(AskEnd),
}

/// What a card shows of a permission prompt ([`render`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rendered {
    /// The card's action (the tool's name) and detail (what the tool runs), exactly what the signature covers.
    Card { action: String, detail: String },
    /// Too long to show whole (D2).
    Cut,
    /// It holds one of the node's secret values (D5).
    Secret,
}

/// The card for `tool` asked with `input` (the tool's input object): for `Bash`, its `command` as it is; for any other tool, the
/// input's compact JSON. Shown only whole: a text over [`MAX_AGENT_DETAIL_BYTES`], or one that reads as cut, is [`Rendered::Cut`].
/// `redact` replaces the node's secret values; a text it changes is [`Rendered::Secret`], so the person never signs a text other than
/// the one the tool runs.
pub fn render(tool: &str, input: &Value, redact: impl Fn(&str) -> String) -> Rendered {
    render_text(tool, input_text(tool, input), redact)
}

/// What a card shows of `tool`'s `input` ([`render`]): for `Bash`, its `command` as it is; for any other tool, the input's compact
/// JSON. A client reads a detail that is an object by its keys, so two inputs are not shown bare:
/// - a `Bash` command that itself begins with `{` would read as an object's fields and not as the command: its whole input is shown;
/// - an input with a key `allow_takes` would read as the node's own word on what Allow takes: it stands whole under `request`, as the
///   ACP bridge writes it (`docs/specs/adapter-protocol.md`).
pub fn input_text(tool: &str, input: &Value) -> String {
    // What a client trims before it looks for the `{` (JavaScript's `trim`, which takes U+FEFF too).
    let object = |s: &str| {
        s.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
            .starts_with('{')
    };
    match (tool, input.get("command").and_then(Value::as_str)) {
        ("Bash", Some(command)) if !object(command) => command.to_string(),
        _ if input.get("allow_takes").is_some() => json!({ "request": input }).to_string(),
        _ => input.to_string(),
    }
}

/// [`render`] for a text already made: shown only whole (at most [`MAX_AGENT_DETAIL_BYTES`], never read as cut), and never one the
/// node's redaction changes (ADR-0190 Amendment C's host card renders more than the input, by the same rules).
pub fn render_text(tool: &str, text: String, redact: impl Fn(&str) -> String) -> Rendered {
    if text.len() > MAX_AGENT_DETAIL_BYTES || tool.len() > MAX_AGENT_ACTION_BYTES {
        return Rendered::Cut;
    }
    if redact(&text) != text || redact(tool) != tool {
        return Rendered::Secret;
    }
    let action = agent_card_words(tool.to_string(), MAX_AGENT_ACTION_BYTES);
    let detail = agent_card_words(text, MAX_AGENT_DETAIL_BYTES);
    if words_cut(&action) || words_cut(&detail) {
        return Rendered::Cut;
    }
    Rendered::Card { action, detail }
}

/// Whether `tool` is a tool's name as a hook names it: a plain word of `A-Za-z0-9_.-`, at most [`MAX_AGENT_ACTION_BYTES`] (an MCP
/// tool's `mcp__<server>__<tool>` included).
pub fn tool_word(tool: &str) -> bool {
    !tool.is_empty()
        && tool.len() <= MAX_AGENT_ACTION_BYTES
        && tool
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// ADR-0200 layer 1 (agent-249's M1): whether terminal input `data` holds something a person typed, once the reports the window's
/// terminal sends on its own are taken out: focus in/out (`ESC [ I`, `ESC [ O`), mouse reports (SGR `ESC [ < … M|m`, X10
/// `ESC [ M` and three bytes, urxvt `ESC [ b;x;y M`), and replies to the program's queries (cursor position `ESC [ r;c R`, device
/// attributes `ESC [ ? … c` / `ESC [ > … c`, status `ESC [ 0 n` / `ESC [ 3 n`, dark or light `ESC [ ? 997 ; 1|2 n`, the keyboard's
/// flags `ESC [ ? … u`, window reports `ESC [ … ; … t`, mode reports `ESC [ ? … $ y`, and OSC/DCS strings ended by BEL or `ESC \`).
/// Several may come in one write. Anything else (a lone `Esc`, a digit, Enter, an arrow, a Ctrl key, pasted text, a sequence cut short)
/// is a person's. A key whose bytes read as a report (Shift-F3's `ESC [ 1 ; 2 R`) leaves the question open: the tool ends its hook on the
/// key, and the node sees the hook go.
pub fn typed_by_person(data: &[u8]) -> bool {
    let mut at = 0;
    while at < data.len() {
        match terminal_report_len(&data[at..]) {
            Some(n) => at += n,
            None => return true,
        }
    }
    false
}

/// The length of the terminal-generated report `d` starts with, if it starts with one ([`typed_by_person`]).
fn terminal_report_len(d: &[u8]) -> Option<usize> {
    if d.first() != Some(&0x1b) {
        return None;
    }
    match d.get(1)? {
        b'[' => csi_report_len(d),
        b']' => string_report_len(d, true),
        b'P' => string_report_len(d, false),
        _ => None,
    }
}

/// An `ESC [` report's length ([`typed_by_person`]).
fn csi_report_len(d: &[u8]) -> Option<usize> {
    let rest = d.get(2..)?;
    match rest.first()? {
        b'I' | b'O' => return Some(3),
        b'M' => return (d.len() >= 6).then_some(6),
        _ => {}
    }
    let marker = matches!(rest[0], b'<' | b'?' | b'>').then_some(rest[0]);
    let start = usize::from(marker.is_some());
    let mut end = start;
    while rest
        .get(end)
        .is_some_and(|b| b.is_ascii_digit() || *b == b';')
    {
        end += 1;
    }
    let params = &rest[start..end];
    let fields = params.iter().filter(|b| **b == b';').count();
    let (last, len) = match rest.get(end)? {
        b'$' => (rest.get(end + 1).map(|b| (b'$', *b)), end + 2),
        b => (Some((0, *b)), end + 1),
    };
    let report = match (marker, last?) {
        (Some(b'<'), (0, b'M' | b'm')) => true,
        (Some(b'?' | b'>'), (0, b'c')) => true,
        (Some(b'?') | None, (0, b'R')) => fields >= 1,
        (None, (0, b'n')) => params == b"0" || params == b"3",
        (Some(b'?'), (0, b'n')) => params == b"997;1" || params == b"997;2",
        (Some(b'?'), (0, b'u')) => !params.is_empty() && fields == 0,
        (None, (0, b'M')) => fields == 2,
        (None, (0, b't')) => fields >= 1,
        (Some(b'?') | None, (b'$', b'y')) => fields == 1,
        _ => false,
    };
    report.then_some(2 + len)
}

/// An OSC (`bel` allowed as its end) or DCS string's length, through its end; `None` when it does not end in `d`.
fn string_report_len(d: &[u8], bel: bool) -> Option<usize> {
    let mut i = 2;
    while i < d.len() {
        match d[i] {
            0x07 if bel => return Some(i + 1),
            0x1b => return (d.get(i + 1) == Some(&b'\\')).then_some(i + 2),
            _ => i += 1,
        }
    }
    None
}

/// Whether supervisor event `e` ends `agent`'s open question, and how: the agent moved on from waiting ([`AskEnd::Elsewhere`]), or its
/// process stopped, ended, crashed or was replaced ([`AskEnd::Closed`]).
pub fn ends_ask(e: &SupervisorEvent) -> Option<(&AgentId, AskEnd)> {
    match e {
        SupervisorEvent::StateChanged { agent, state, .. } if *state != AgentState::Blocked => {
            Some((agent, AskEnd::Elsewhere))
        }
        SupervisorEvent::Started { agent }
        | SupervisorEvent::Stopped { agent, .. }
        | SupervisorEvent::Exited { agent, .. }
        | SupervisorEvent::Restarting { agent, .. }
        | SupervisorEvent::GaveUp { agent, .. }
        | SupervisorEvent::SkipRefused { agent, .. }
        | SupervisorEvent::AdapterCrashed { agent } => Some((agent, AskEnd::Closed)),
        _ => None,
    }
}

/// Where a hook card's raising and withdrawal are told (the node's event log: `ApprovalRequested`, and `ApprovalResolved` unsigned and
/// not approved, as every withdrawn card is). Called under [`HookAsks`]' lock, so a card is never said withdrawn before it was said
/// raised.
pub trait CardEvents: Send + Sync {
    fn raised(&self, p: &Pending);
    fn withdrawn(&self, approval_id: &str);
}

impl CardEvents for crate::daemon::EventSink {
    fn raised(&self, p: &Pending) {
        self.approval_requested(p);
    }

    fn withdrawn(&self, approval_id: &str) {
        self.approval_resolved(approval_id, false, "");
    }
}

/// An open question: its card and the hook waiting for it.
struct OpenAsk {
    approval_id: String,
    sender: SyncSender<AskDecision>,
    /// Wakes the hook's connection, after the message is in its channel.
    wake: Option<Arc<agora_platform::LocalWake>>,
}

impl OpenAsk {
    fn tell(&self, decision: AskDecision) {
        // Never full: one message is ever sent, and only as the question leaves the map.
        let _ = self.sender.try_send(decision);
        if let Some(wake) = &self.wake {
            wake.signal();
        }
    }
}

#[derive(Default)]
struct Inner {
    open: HashMap<AgentId, OpenAsk>,
    /// The ids of questions closed lately, oldest first (at most [`CLOSED_MEMORY`]).
    closed: VecDeque<String>,
}

/// A question opened: its card's id and where the hook's answer comes.
pub struct Opened {
    pub approval_id: String,
    pub answer: Receiver<AskDecision>,
    /// Signalled once `answer` holds something; `None` when the system has no handle left.
    pub wake: Option<Arc<agora_platform::LocalWake>>,
}

/// Why [`HookAsks::answer`] gave no answer to the hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotAnswered {
    /// The decision was refused as any decision is (its signature, its scope, its device, its time); the question stays open and
    /// nothing was spent.
    Refused(ApprovalError),
    /// The question was closed before the answer came (`approval.answered_elsewhere`); nothing was spent.
    Closed,
    /// No question of this node's has that id.
    NotOurs,
}

/// The node's open permission questions: one per agent, at most [`MAX_OPEN_ASKS`] in all.
pub struct HookAsks {
    inner: Mutex<Inner>,
    /// How many are open, read without the lock on a key's way to the terminal.
    count: AtomicUsize,
    approvals: Arc<NodeApprovals>,
    events: Arc<dyn CardEvents>,
}

impl HookAsks {
    pub fn new(approvals: Arc<NodeApprovals>, events: Arc<dyn CardEvents>) -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            count: AtomicUsize::new(0),
            approvals,
            events,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Opens `agent`'s question and raises its card (`action`, `detail`, waiting `ttl_ms`), told as raised under this lock. `Busy`
    /// when the agent has one open or the node holds [`MAX_OPEN_ASKS`]; `NoOne` when no card could be raised (no safe id).
    pub fn open(
        &self,
        agent: &AgentId,
        action: &str,
        detail: &str,
        now_ms: u64,
        ttl_ms: u64,
    ) -> Result<Opened, AskEnd> {
        let mut inner = self.lock();
        if inner.open.contains_key(agent) || inner.open.len() >= MAX_OPEN_ASKS {
            return Err(AskEnd::Busy);
        }
        let p = self
            .approvals
            .request_hook(agent, action, detail, now_ms, ttl_ms)
            .ok_or(AskEnd::NoOne)?;
        // One message ever goes through it: the answer, or why it ended, sent as the question leaves the map.
        let (sender, answer) = sync_channel(1);
        let wake = agora_platform::LocalWake::new().map(Arc::new);
        inner.open.insert(
            agent.clone(),
            OpenAsk {
                approval_id: p.id.clone(),
                sender,
                wake: wake.clone(),
            },
        );
        self.count.store(inner.open.len(), Ordering::Release);
        self.events.raised(&p);
        Ok(Opened {
            approval_id: p.id,
            answer,
            wake,
        })
    }

    /// Whether `approval_id` is a question of this node's, open or closed lately: its decision goes through [`Self::answer`], never
    /// to an adapter.
    pub fn owns(&self, approval_id: &str) -> bool {
        let inner = self.lock();
        inner.open.values().any(|a| a.approval_id == approval_id)
            || inner.closed.iter().any(|id| id == approval_id)
    }

    /// A person's decision on `approval_id`: `resolve` verifies and takes it (the approvals' own checks), run under this lock only
    /// while the question is open, so it is never taken for a question already closed. Taken, the hook is handed its word and the
    /// question closes; refused, the question stays open.
    pub fn answer(
        &self,
        approval_id: &str,
        resolve: impl FnOnce(&NodeApprovals) -> Result<Resolution, ApprovalError>,
    ) -> Result<Resolution, NotAnswered> {
        let mut inner = self.lock();
        let Some(agent) = inner
            .open
            .iter()
            .find(|(_, a)| a.approval_id == approval_id)
            .map(|(agent, _)| agent.clone())
        else {
            return Err(if inner.closed.iter().any(|id| id == approval_id) {
                NotAnswered::Closed
            } else {
                NotAnswered::NotOurs
            });
        };
        let resolution = resolve(&self.approvals).map_err(NotAnswered::Refused)?;
        let decision = match resolution.verdict {
            Verdict::Approved => AskDecision::Allow,
            Verdict::Denied => AskDecision::Deny,
        };
        if let Some(ask) = inner.open.remove(&agent) {
            ask.tell(decision);
        }
        self.forget(&mut inner, approval_id);
        Ok(resolution)
    }

    /// Closes the question of card `approval_id`, if it is open: the hook is told `end`, the card withdrawn. Whether it was open.
    pub fn close(&self, approval_id: &str, end: AskEnd) -> bool {
        let mut inner = self.lock();
        let Some(agent) = inner
            .open
            .iter()
            .find(|(_, a)| a.approval_id == approval_id)
            .map(|(agent, _)| agent.clone())
        else {
            return false;
        };
        self.close_locked(&mut inner, &agent, end)
    }

    /// Closes `agent`'s open question, if it has one, as [`Self::close`] does. Cheap when none is open on the node.
    pub fn close_agent(&self, agent: &AgentId, end: AskEnd) -> bool {
        if self.count.load(Ordering::Acquire) == 0 {
            return false;
        }
        let mut inner = self.lock();
        self.close_locked(&mut inner, agent, end)
    }

    /// Closes every open question as [`Self::close`] does, each hook told `end` and each card withdrawn: the node's hub link went down,
    /// so no one can answer from the window (agent-249's rule: `no_one`, and the tool's own dialog decides). How many were open. Cheap
    /// when none is open on the node.
    pub fn close_all(&self, end: AskEnd) -> usize {
        if self.count.load(Ordering::Acquire) == 0 {
            return 0;
        }
        let mut inner = self.lock();
        let agents: Vec<AgentId> = inner.open.keys().cloned().collect();
        agents
            .iter()
            .filter(|agent| self.close_locked(&mut inner, agent, end))
            .count()
    }

    fn close_locked(&self, inner: &mut Inner, agent: &AgentId, end: AskEnd) -> bool {
        let Some(ask) = inner.open.remove(agent) else {
            return false;
        };
        ask.tell(AskDecision::Ended(end));
        // Told withdrawn only when this close took it out: a stop or a cancelled turn may have withdrawn and told it already.
        let waiting = self.approvals.is_pending(&ask.approval_id);
        self.approvals.withdraw(&ask.approval_id);
        if waiting {
            self.events.withdrawn(&ask.approval_id);
        }
        self.forget(inner, &ask.approval_id);
        true
    }

    /// The approvals' expiry sweep took card `approval_id` (routed `route`) out of the queue. A hook card ([`HOOK_ROUTE`]): its
    /// question is closed (`expired`) and the card said withdrawn, once, here; `true`, so the sweep tells no adapter of it. Any other
    /// card is the sweep's own (`false`).
    pub fn expired(&self, approval_id: &str, route: &str) -> bool {
        if route != HOOK_ROUTE {
            return false;
        }
        let mut inner = self.lock();
        if let Some(agent) = inner
            .open
            .iter()
            .find(|(_, a)| a.approval_id == approval_id)
            .map(|(agent, _)| agent.clone())
        {
            // The card is out of the queue already, so this close tells nothing itself.
            self.close_locked(&mut inner, &agent, AskEnd::Expired);
        }
        self.events.withdrawn(approval_id);
        true
    }

    /// The question `approval_id` left the map: counted and remembered as closed.
    fn forget(&self, inner: &mut Inner, approval_id: &str) {
        self.count.store(inner.open.len(), Ordering::Release);
        inner.closed.push_back(approval_id.to_string());
        while inner.closed.len() > CLOSED_MEMORY {
            inner.closed.pop_front();
        }
    }

    /// How many questions are open now.
    pub fn open_count(&self) -> usize {
        self.count.load(Ordering::Acquire)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::approvals::{signed_message, Decide, Verifier};
    use agora_protocol::v1::{ApprovalResolve, ApprovalScope};

    /// A device "signs" by prefixing `key` to the message.
    struct Fake;

    impl Verifier for Fake {
        fn verify(&self, device: &str, message: &[u8], signature: &[u8]) -> bool {
            device == "phone" && signature.strip_prefix(b"key".as_slice()) == Some(message)
        }
    }

    #[derive(Default)]
    struct Told(Mutex<Vec<String>>);

    impl CardEvents for Told {
        fn raised(&self, p: &Pending) {
            self.0.lock().unwrap().push(format!("raised {}", p.id));
        }
        fn withdrawn(&self, approval_id: &str) {
            self.0
                .lock()
                .unwrap()
                .push(format!("withdrawn {approval_id}"));
        }
    }

    fn asks() -> (HookAsks, Arc<NodeApprovals>, Arc<Told>) {
        let approvals = Arc::new(NodeApprovals::new("node-1", Box::new(Fake)));
        let told = Arc::new(Told::default());
        (
            HookAsks::new(
                Arc::clone(&approvals),
                Arc::clone(&told) as Arc<dyn CardEvents>,
            ),
            approvals,
            told,
        )
    }

    fn resolve(id: &str, approved: bool, scope: ApprovalScope) -> ApprovalResolve {
        let mut signature = b"key".to_vec();
        signature.extend(signed_message("node-1", id, approved));
        ApprovalResolve {
            approval_id: id.into(),
            approved,
            signer_device_id: "phone".into(),
            signature,
            scope: scope as i32,
            ..Default::default()
        }
    }

    fn take(a: &HookAsks, r: &ApprovalResolve) -> Result<Resolution, NotAnswered> {
        a.answer(&r.approval_id, |q| {
            q.resolve_decided(r, 1_000, Decide::default())
        })
    }

    fn plain(t: &str) -> String {
        t.to_string()
    }

    #[test]
    fn render_shows_a_bash_command_as_it_is_and_any_other_tool_as_its_json() {
        let bash = json!({"command": "ls -la /tmp", "description": "List files"});
        assert_eq!(
            render("Bash", &bash, plain),
            Rendered::Card {
                action: "Bash".into(),
                detail: "ls -la /tmp".into()
            }
        );
        let write = json!({"file_path": "/w/a.txt", "content": "hi"});
        assert_eq!(
            render("Write", &write, plain),
            Rendered::Card {
                action: "Write".into(),
                detail: r#"{"content":"hi","file_path":"/w/a.txt"}"#.into()
            }
        );
        // A Bash input without a command string is shown whole, as any other tool's.
        assert_eq!(
            render("Bash", &json!({"command": 7}), plain),
            Rendered::Card {
                action: "Bash".into(),
                detail: r#"{"command":7}"#.into()
            }
        );
    }

    #[test]
    fn a_command_that_begins_like_an_object_is_shown_as_the_command_it_is() {
        // A client reads a detail that is an object by its keys: as it came, this one would read as `ls`.
        for command in [
            r#"{"command":"ls","x":"$(id)"}"#,
            " \t{echo,hi}",
            "\u{feff}{\"command\":\"ls\"}",
        ] {
            let input = json!({"command": command, "description": "List"});
            let text = input_text("Bash", &input);
            assert_eq!(text, input.to_string());
            let read: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(read["command"], command);
        }
        // The same text stands in the window's own test (`tool.test.ts`), which reads the whole command from it.
        assert_eq!(
            input_text(
                "Bash",
                &json!({"command": r#"{"command":"ls","x":"$(id)"}"#, "description": "List"})
            ),
            r#"{"command":"{\"command\":\"ls\",\"x\":\"$(id)\"}","description":"List"}"#
        );
        assert_eq!(
            input_text("Bash", &json!({"command": "echo {a,b}"})),
            "echo {a,b}"
        );
    }

    #[test]
    fn an_agents_own_choices_never_read_as_the_nodes_word() {
        let input = json!({"allow_takes": "Yes", "choices": ["Yes", "No"], "file_path": "/w/a"});
        assert_eq!(
            input_text("Write", &input),
            json!({ "request": input }).to_string()
        );
        let bash = json!({"allow_takes": "a", "choices": ["a", "b"], "command": "{ls,}"});
        assert_eq!(
            input_text("Bash", &bash),
            json!({ "request": bash }).to_string()
        );
        // Without `allow_takes` no client draws a choice, so the input stays as it is, as the ACP bridge leaves it.
        let plain = json!({"choices": ["a", "b"]});
        assert_eq!(input_text("Ask", &plain), plain.to_string());
    }

    #[test]
    fn render_raises_no_card_for_a_text_too_long_to_show_whole() {
        let at_limit = "x".repeat(MAX_AGENT_DETAIL_BYTES);
        assert!(matches!(
            render("Bash", &json!({"command": at_limit}), plain),
            Rendered::Card { .. }
        ));
        let over = "x".repeat(MAX_AGENT_DETAIL_BYTES + 1);
        assert_eq!(
            render("Bash", &json!({"command": over}), plain),
            Rendered::Cut
        );
        // A text that reads as cut is taken as cut (K13's cautious reading).
        assert_eq!(
            render("Bash", &json!({"command": "rm -rf a\u{2026}"}), plain),
            Rendered::Cut
        );
        let long_tool = "t".repeat(MAX_AGENT_ACTION_BYTES + 1);
        assert_eq!(render(&long_tool, &json!({}), plain), Rendered::Cut);
    }

    #[test]
    fn render_raises_no_card_for_a_text_holding_a_node_secret() {
        let redact = |t: &str| t.replace("hunter2", "[secret]");
        assert_eq!(
            render("Bash", &json!({"command": "curl -u me:hunter2 x"}), redact),
            Rendered::Secret
        );
        assert_eq!(
            render("Bash", &json!({"command": "curl -u me x"}), redact),
            Rendered::Card {
                action: "Bash".into(),
                detail: "curl -u me x".into()
            }
        );
        assert_eq!(
            render("Write", &json!({"content": "hunter2"}), redact),
            Rendered::Secret
        );
    }

    #[test]
    fn a_tool_name_is_a_plain_word() {
        for ok in ["Bash", "WebFetch", "mcp__my-server__do.it"] {
            assert!(tool_word(ok), "{ok}");
        }
        for bad in ["", "Ba sh", "a\nb", "a/b", "é"] {
            assert!(!tool_word(bad), "{bad}");
        }
        assert!(!tool_word(&"t".repeat(MAX_AGENT_ACTION_BYTES + 1)));
    }

    #[test]
    fn one_question_per_agent_and_a_raised_card_for_each() {
        let (a, approvals, told) = asks();
        let agent = AgentId::new("agent-1");
        let opened = a.open(&agent, "Bash", "ls", 0, 60_000).unwrap();
        assert!(approvals.is_pending(&opened.approval_id));
        assert_eq!(
            a.open(&agent, "Bash", "pwd", 0, 60_000).err(),
            Some(AskEnd::Busy)
        );
        assert_eq!(approvals.pending_count(), 1, "the second raised no card");
        let other = a
            .open(&AgentId::new("agent-2"), "Bash", "pwd", 0, 60_000)
            .unwrap();
        assert_ne!(other.approval_id, opened.approval_id);
        assert_eq!(a.open_count(), 2);
        assert_eq!(
            *told.0.lock().unwrap(),
            vec![
                format!("raised {}", opened.approval_id),
                format!("raised {}", other.approval_id)
            ]
        );
        let waiting = approvals.waiting();
        let card = waiting.iter().find(|p| p.id == opened.approval_id).unwrap();
        assert_eq!((card.action.as_str(), card.detail.as_str()), ("Bash", "ls"));
        assert!(card.offer.scopes().is_empty(), "the single answer only");
        assert_eq!(card.expires_ms, 60_000);
    }

    #[test]
    fn the_node_holds_at_most_32_open() {
        let (a, approvals, _) = asks();
        for n in 0..MAX_OPEN_ASKS {
            a.open(&AgentId::new(format!("agent-{n}")), "Bash", "ls", 0, 60_000)
                .unwrap();
        }
        assert_eq!(
            a.open(&AgentId::new("agent-x"), "Bash", "ls", 0, 60_000)
                .err(),
            Some(AskEnd::Busy)
        );
        assert_eq!(approvals.pending_count(), MAX_OPEN_ASKS);
        assert!(a.close_agent(&AgentId::new("agent-0"), AskEnd::Closed));
        assert!(a
            .open(&AgentId::new("agent-x"), "Bash", "ls", 0, 60_000)
            .is_ok());
    }

    #[test]
    fn an_answer_reaches_the_hook_once_and_closes_the_question() {
        let (a, approvals, _) = asks();
        let agent = AgentId::new("agent-1");
        let opened = a.open(&agent, "Bash", "ls", 0, 60_000).unwrap();
        assert!(a.owns(&opened.approval_id));
        let r = resolve(&opened.approval_id, true, ApprovalScope::Once);
        let resolution = take(&a, &r).unwrap();
        assert_eq!(resolution.verdict, Verdict::Approved);
        assert_eq!(opened.answer.try_recv(), Ok(AskDecision::Allow));
        assert!(!approvals.is_pending(&opened.approval_id));
        assert_eq!(a.open_count(), 0);
        // Answered again: the question is closed, nothing is taken.
        assert_eq!(take(&a, &r).err(), Some(NotAnswered::Closed));
        // A deny of the next one.
        let opened = a.open(&agent, "Bash", "pwd", 0, 60_000).unwrap();
        take(
            &a,
            &resolve(&opened.approval_id, false, ApprovalScope::Once),
        )
        .unwrap();
        assert_eq!(opened.answer.try_recv(), Ok(AskDecision::Deny));
    }

    #[test]
    fn a_refused_decision_leaves_the_question_open() {
        let (a, approvals, _) = asks();
        let opened = a
            .open(&AgentId::new("agent-1"), "Bash", "ls", 0, 60_000)
            .unwrap();
        let mut bad = resolve(&opened.approval_id, true, ApprovalScope::Once);
        bad.signature = b"nope".to_vec();
        assert_eq!(
            take(&a, &bad).err(),
            Some(NotAnswered::Refused(ApprovalError::BadSignature))
        );
        // ALWAYS is never offered on a hook card: refused, nothing spent.
        let always = resolve(&opened.approval_id, true, ApprovalScope::Always);
        assert!(matches!(take(&a, &always), Err(NotAnswered::Refused(_))));
        assert!(approvals.is_pending(&opened.approval_id));
        assert!(opened.answer.try_recv().is_err());
        assert_eq!(a.open_count(), 1);
        assert!(take(&a, &resolve(&opened.approval_id, true, ApprovalScope::Once)).is_ok());
    }

    #[test]
    fn an_answer_after_a_close_is_told_elsewhere_and_spends_nothing() {
        let (a, approvals, told) = asks();
        let agent = AgentId::new("agent-1");
        let opened = a.open(&agent, "Bash", "ls", 0, 60_000).unwrap();
        assert!(a.close_agent(&agent, AskEnd::Elsewhere));
        assert_eq!(
            opened.answer.try_recv(),
            Ok(AskDecision::Ended(AskEnd::Elsewhere))
        );
        assert!(!approvals.is_pending(&opened.approval_id), "withdrawn");
        let r = resolve(&opened.approval_id, true, ApprovalScope::Once);
        let mut called = false;
        let got = a.answer(&r.approval_id, |_| {
            called = true;
            Err(ApprovalError::Unknown)
        });
        assert_eq!(got.err(), Some(NotAnswered::Closed));
        assert!(
            !called,
            "nothing is verified or spent for a closed question"
        );
        assert!(a.owns(&opened.approval_id));
        assert!(!a.close_agent(&agent, AskEnd::Closed), "closed once");
        assert_eq!(
            *told.0.lock().unwrap(),
            vec![
                format!("raised {}", opened.approval_id),
                format!("withdrawn {}", opened.approval_id)
            ]
        );
        // An id this node never raised is not its own.
        assert_eq!(
            a.answer("ap-unknown", |_| Err(ApprovalError::Unknown))
                .err(),
            Some(NotAnswered::NotOurs)
        );
        assert!(!a.owns("ap-unknown"));
    }

    #[test]
    fn close_by_card_and_by_agent_and_a_card_withdrawn_elsewhere_is_told_once() {
        let (a, approvals, told) = asks();
        let one = AgentId::new("agent-1");
        let two = AgentId::new("agent-2");
        let first = a.open(&one, "Bash", "ls", 0, 60_000).unwrap();
        let second = a.open(&two, "Bash", "ls", 0, 60_000).unwrap();
        assert!(a.close(&first.approval_id, AskEnd::Expired));
        assert_eq!(
            first.answer.try_recv(),
            Ok(AskDecision::Ended(AskEnd::Expired))
        );
        assert!(!a.close(&first.approval_id, AskEnd::Expired));
        // A stop withdrew the card and told it already: the close tells nothing more.
        approvals.cancel_agent(&two);
        assert!(a.close_agent(&two, AskEnd::Closed));
        assert_eq!(
            second.answer.try_recv(),
            Ok(AskDecision::Ended(AskEnd::Closed))
        );
        let said = told.0.lock().unwrap().clone();
        assert_eq!(
            said.iter().filter(|l| l.starts_with("withdrawn")).count(),
            1,
            "{said:?}"
        );
        assert!(!a.close_agent(&AgentId::new("agent-3"), AskEnd::Closed));
    }

    /// A hook card waits its own time (the hook's limit, never past the node's expiry), routed under [`HOOK_ROUTE`]; at that time the
    /// sweep finds it, closes its question `expired` and says it withdrawn once, and tells no adapter.
    #[test]
    fn a_hook_card_waits_its_own_time_and_the_sweep_closes_it_as_no_adapters() {
        let (a, approvals, told) = asks();
        let agent = AgentId::new("agent-1");
        let opened = a.open(&agent, "Bash", "ls", 1_000, 120_000).unwrap();
        let card = approvals
            .waiting()
            .into_iter()
            .find(|p| p.id == opened.approval_id)
            .unwrap();
        assert_eq!((card.requested_ms, card.expires_ms), (1_000, 121_000));
        assert_eq!(approvals.agent_of(&opened.approval_id), Some(agent.clone()));
        assert!(approvals.expire(120_999).is_empty(), "not before its time");
        let gone = approvals.expire(121_000);
        assert_eq!(
            gone,
            vec![(
                opened.approval_id.clone(),
                agent.clone(),
                HOOK_ROUTE.to_string()
            )]
        );
        assert!(a.expired(&gone[0].0, &gone[0].2));
        assert_eq!(
            opened.answer.try_recv(),
            Ok(AskDecision::Ended(AskEnd::Expired))
        );
        let said = told.0.lock().unwrap().clone();
        assert_eq!(
            said,
            vec![
                format!("raised {}", opened.approval_id),
                format!("withdrawn {}", opened.approval_id)
            ]
        );
        assert_eq!(a.open_count(), 0);
        // An adapter's card is the sweep's own; the node's longest expiry bounds a hook card's time.
        assert!(!a.expired("ap-x", "adapter-1"));
        let long = a.open(&agent, "Bash", "ls", 0, u64::MAX).unwrap();
        let card = approvals
            .waiting()
            .into_iter()
            .find(|p| p.id == long.approval_id)
            .unwrap();
        assert_eq!(card.expires_ms, crate::approvals::DEFAULT_TTL_MS);
        // An adapter that names the hook route itself gets no card.
        assert!(approvals
            .request(&agent, HOOK_ROUTE, "Bash", "ls", 0)
            .is_none());
    }

    /// The hub link went down: every open question ends `no_one`, each card said withdrawn once; a card already gone is not said
    /// again, and with none open nothing is done.
    #[test]
    fn close_all_ends_every_open_question_and_withdraws_each_card_once() {
        let (a, approvals, told) = asks();
        assert_eq!(a.close_all(AskEnd::NoOne), 0);
        let one = a
            .open(&AgentId::new("agent-1"), "Bash", "ls", 0, 60_000)
            .unwrap();
        let two = a
            .open(&AgentId::new("agent-2"), "Bash", "pwd", 0, 60_000)
            .unwrap();
        let three = a
            .open(&AgentId::new("agent-3"), "Write", "{}", 0, 60_000)
            .unwrap();
        // A stop withdrew and told the third card already.
        approvals.cancel_agent(&AgentId::new("agent-3"));
        assert_eq!(a.close_all(AskEnd::NoOne), 3);
        for opened in [&one, &two, &three] {
            assert_eq!(
                opened.answer.try_recv(),
                Ok(AskDecision::Ended(AskEnd::NoOne))
            );
            assert!(!approvals.is_pending(&opened.approval_id));
        }
        assert_eq!(a.open_count(), 0);
        let said = told.0.lock().unwrap().clone();
        for opened in [&one, &two] {
            assert_eq!(
                said.iter()
                    .filter(|l| **l == format!("withdrawn {}", opened.approval_id))
                    .count(),
                1,
                "{said:?}"
            );
        }
        assert!(!said.contains(&format!("withdrawn {}", three.approval_id)));
        // A late answer to a question closed this way is told it came too late, and spends nothing.
        let r = resolve(&one.approval_id, true, ApprovalScope::Once);
        assert_eq!(take(&a, &r).err(), Some(NotAnswered::Closed));
        assert_eq!(a.close_all(AskEnd::NoOne), 0);
        // A question opened after it is open as any.
        let next = a
            .open(&AgentId::new("agent-1"), "Bash", "ls", 0, 60_000)
            .unwrap();
        assert!(approvals.is_pending(&next.approval_id));
    }

    #[test]
    fn which_supervisor_events_end_a_question() {
        let agent = AgentId::new("a");
        let state = |state| SupervisorEvent::StateChanged {
            agent: agent.clone(),
            state,
            reported: true,
        };
        assert_eq!(ends_ask(&state(AgentState::Blocked)), None);
        assert_eq!(
            ends_ask(&state(AgentState::Working)),
            Some((&agent, AskEnd::Elsewhere))
        );
        assert_eq!(
            ends_ask(&state(AgentState::Idle)),
            Some((&agent, AskEnd::Elsewhere))
        );
        let crashed = SupervisorEvent::AdapterCrashed {
            agent: agent.clone(),
        };
        assert_eq!(ends_ask(&crashed), Some((&agent, AskEnd::Closed)));
    }

    /// agent-249's M1: what the window's terminal sends on its own ends no question; anything a person typed does.
    #[test]
    fn only_what_a_person_typed_ends_a_question_not_the_terminals_own_reports() {
        for report in [
            &b"\x1b[I"[..],
            b"\x1b[O",
            b"\x1b[<0;12;5M",
            b"\x1b[<0;12;5m",
            b"\x1b[M ab",
            b"\x1b[32;12;5M",
            b"\x1b[24;80R",
            b"\x1b[?24;80;1R",
            b"\x1b[?62;22c",
            b"\x1b[>0;276;0c",
            b"\x1b[0n",
            b"\x1b[8;40;120t",
            b"\x1b[?2004;1$y",
            b"\x1b[?997;1n",
            b"\x1b[?997;2n",
            b"\x1b[?0u",
            b"\x1b]11;rgb:0000/0000/0000\x07",
            b"\x1b]10;rgb:ffff/ffff/ffff\x1b\\",
            b"\x1bP1$r0m\x1b\\",
            b"\x1b[I\x1b[<35;3;4M\x1b[O",
            b"",
        ] {
            assert!(!typed_by_person(report), "{report:?}");
        }
        for typed in [
            &b"1"[..],
            b"y",
            b"\r",
            b"\x1b",
            b"\x03",
            b"[",
            b"\x1b[A",
            b"\x1b[1;5C",
            b"\x1b[15~",
            b"\x1b[200~ls\x1b[201~",
            b"\x1b[I1",
            b"\x1b[O\x1b",
            b"\x1bOP",
            b"\x1b[",
            b"\x1b[<0;12",
            b"\x1b[M a",
            b"\x1b]11;rgb:0000",
            b"\x1b[5n",
            b"\x1b[97;5u",
            b"\x1b[?u",
        ] {
            assert!(typed_by_person(typed), "{typed:?}");
        }
    }

    #[test]
    fn the_end_words_are_a_closed_set() {
        let words: Vec<&str> = [
            AskEnd::NoOne,
            AskEnd::Busy,
            AskEnd::Cut,
            AskEnd::Secret,
            AskEnd::Expired,
            AskEnd::Elsewhere,
            AskEnd::Closed,
        ]
        .iter()
        .map(|e| e.word())
        .collect();
        assert_eq!(
            words,
            [
                "no_one",
                "busy",
                "cut",
                "secret",
                "expired",
                "elsewhere",
                "closed"
            ]
        );
    }
}
