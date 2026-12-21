//! ADR-0190 Amendment C (t-12314 step 2): a version 3 host's approval prompt, answered from the window over the connection that
//! carried it.
//!
//! A run speaking host protocol version 3 sends its `approval_request` report with the prompt in `params.request` (a line of up to
//! [`MAX_PROMPT_LINE`]). The report is taken as any report is; then, when the request is well formed ([`approval_request_of`]) and
//! ADR-0200 layer 1's rules allow a card (D1 to D6), the node raises the existing `ApprovalRequested` card under its own route
//! ([`crate::approvals::HOST_ROUTE`]) and keeps the connection as the card's answer channel ([`HostAsks`], [`serve_held`]). A person's
//! verified decision makes the node write exactly one `agora/answer` frame ([`answer_frame`]) on that connection and read exactly one
//! reply line ([`reply_outcome`]), within [`REPLY_WAIT`]. Nothing of the request, the frame or the reply is logged or stored: only
//! the card's `detail` ([`render`], redacted and at most 4 KiB) reaches the event store.
//!
//! The card is withdrawn, and its connection closed, on the first of: the host's `*_resolved` report naming its request id, the held
//! connection ending or carrying any other bytes, the hub link not up, the run ending, the card's expiry, or a new prompt line from the
//! run. The same request id shown again keeps the card and takes the new connection. An answer that comes after any of these is
//! refused `approval.answered_elsewhere`; one that comes while an answer is on its way ("answering") is refused the same way, so at
//! most one frame is ever written for a card.
//!
//! Lock order: [`HostAsks`]' own lock, then the approvals' routes, then their queue, then the event log, as in
//! [`crate::hook_ask::HookAsks`]. Nothing is held across the write and the wait for the host's reply.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_protocol::ErrorCode;
use serde_json::{json, Map, Value};

use crate::approvals::{
    AlwaysOption, ApprovalError, NodeApprovals, Offer, Resolution, Verdict, HOST_ROUTE,
};
use crate::hook_ask::{CardEvents, NotAnswered, Rendered};
use crate::supervisor::SupervisorEvent;

/// ADR-0190 Amendment C decision 2: the longest prompt line, its newline included. Every other report keeps
/// [`crate::mesh_server::MAX_REPORT_LINE`].
pub const MAX_PROMPT_LINE: usize = 128 * 1024;
/// The longest tool input a request may carry, as compact JSON (WrongStack's own limit; a longer one comes cut, as a `preview`).
pub const MAX_HOST_INPUT: usize = 16 * 1024;
/// The longest `diff`, `context` and `title`, and the most `write_targets` (each at most [`MAX_WRITE_TARGET`]).
const MAX_DIFF: usize = 64 * 1024;
const MAX_CONTEXT: usize = 300;
const MAX_TITLE: usize = 512;
const MAX_WRITE_TARGETS: usize = 64;
const MAX_WRITE_TARGET: usize = 4096;
/// The longest `risk` and `source`, as compact JSON (each a value of the host's own).
const MAX_SMALL_VALUE: usize = 512;
/// ADR-0190 Amendment C decision 3: the longest reply line to an answer, its newline included.
pub const MAX_REPLY_LINE: usize = 4096;
/// ADR-0190 Amendment C decision 5: how long the node waits for the host's reply to its answer.
pub const REPLY_WAIT: Duration = Duration::from_secs(2);
/// The method of the node's one answer frame.
pub const ANSWER_METHOD: &str = "agora/answer";
/// ADR-0190 Amendment C decision 3: the most cards open on a node at once, over all agents (each holds its prompt's connection and the
/// connection's thread). One per agent.
pub const MAX_OPEN_HOST_ASKS: usize = 32;
/// The word an "Allow for this session" card offers as its ALWAYS answer: its label and option id (signed under
/// `agora-approval-always-v1` by the existing code), and the scope the host is sent.
pub const SESSION_WORD: &str = "session";
/// How many closed card ids are remembered, so a late answer is told it came too late rather than that the id is unknown.
const CLOSED_MEMORY: usize = 1024;

/// Why a prompt line raised no card: a closed set of words, counted and logged (never the request's content).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoCard {
    /// The request is not a well-formed approval ([`approval_request_of`]).
    Bad,
    /// An `input_request` (a question or a form): its card is ADR-0200's schema step (build step 4); the terminal answers it.
    Form,
    /// Cut: the host sent it `truncated` (WrongStack refuses a remote Allow of it), or the card could not show it whole (D2). No card
    /// in this step: a Deny-only card is the window's work (build step 3).
    Cut,
    /// The node's redaction changed what the card would show (D5).
    Secret,
    /// The hub link is not up, or no device is trusted (D1).
    NoOne,
    /// Over the run's rate (6 a minute), or the run does not speak version 3.
    Rate,
    /// An answer to the agent's open card is on its way, or the node holds [`MAX_OPEN_HOST_ASKS`].
    Busy,
}

impl NoCard {
    pub fn word(self) -> &'static str {
        match self {
            Self::Bad => "bad",
            Self::Form => "form",
            Self::Cut => "cut",
            Self::Secret => "secret",
            Self::NoOne => "no_one",
            Self::Rate => "rate",
            Self::Busy => "busy",
        }
    }
}

/// A version 3 host's approval request (`params.request`), checked. Its content is the agent's own: never logged.
#[derive(Debug, Clone, PartialEq)]
pub struct ApprovalRequest {
    /// The host's request id, which the answer names.
    pub id: String,
    /// The tool's name, a plain word: the card's action.
    pub tool: String,
    /// The tool's input object.
    pub input: Value,
    /// The request's `scopes` list `session`: "Allow for this session" may be offered.
    pub session: bool,
    /// The time left before the host's own fallback (`0`: none said).
    pub expires_ms: u64,
    /// The host cut the input (`truncated: true`): it takes no remote Allow.
    pub truncated: bool,
    /// What the card shows beside the input, each as sent and checked: `context`, `diff`, `risk`, `source`, `write_targets`.
    pub shown: Map<String, Value>,
}

/// ADR-0190 Amendment C decision 4: `request` as a well-formed approval: `kind` "approval", a string `id` of 1 to 128 bytes with no
/// control character, `tool` a plain word, `input` an object of at most [`MAX_HOST_INPUT`] as compact JSON, `scopes` (optional) a
/// list of `once` and `session` only, `truncated` and `allow_note` (optional) booleans, `expires_ms` (optional) a whole number, and
/// the optional fields bounded: `title` and `context` strings, `diff` a string of at most 64 KiB, `write_targets` a list of at most
/// 64 strings, `risk` and `source` any value of at most 512 bytes as compact JSON. Keys it does not know are ignored. Anything else is
/// [`NoCard::Bad`].
pub fn approval_request_of(request: &Value) -> Result<ApprovalRequest, NoCard> {
    let o = request.as_object().ok_or(NoCard::Bad)?;
    if o.get("kind").and_then(Value::as_str) != Some("approval") {
        return Err(NoCard::Bad);
    }
    let id = o
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| crate::host_events::request_id(id))
        .ok_or(NoCard::Bad)?;
    let tool = o
        .get("tool")
        .and_then(Value::as_str)
        .filter(|t| crate::hook_ask::tool_word(t))
        .ok_or(NoCard::Bad)?;
    let input = o
        .get("input")
        .filter(|v| v.is_object() && v.to_string().len() <= MAX_HOST_INPUT)
        .ok_or(NoCard::Bad)?;
    let mut session = false;
    match o.get("scopes") {
        None => {}
        Some(Value::Array(scopes)) => {
            for scope in scopes {
                match scope.as_str() {
                    Some("once") => {}
                    Some("session") => session = true,
                    _ => return Err(NoCard::Bad),
                }
            }
        }
        Some(_) => return Err(NoCard::Bad),
    }
    let flag = |key: &str| match o.get(key) {
        None => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(NoCard::Bad),
    };
    let truncated = flag("truncated")?;
    flag("allow_note")?;
    let expires_ms = match o.get("expires_ms") {
        None => 0,
        Some(v) => v.as_u64().ok_or(NoCard::Bad)?,
    };
    let text_within = |key: &str, max: usize| match o.get(key) {
        None => Ok(None),
        Some(Value::String(s)) if s.len() <= max => Ok(Some(Value::String(s.clone()))),
        Some(_) => Err(NoCard::Bad),
    };
    text_within("title", MAX_TITLE)?;
    let mut shown = Map::new();
    for (key, max) in [("context", MAX_CONTEXT), ("diff", MAX_DIFF)] {
        if let Some(v) = text_within(key, max)? {
            shown.insert(key.to_string(), v);
        }
    }
    for key in ["risk", "source"] {
        if let Some(v) = o.get(key) {
            if v.to_string().len() > MAX_SMALL_VALUE {
                return Err(NoCard::Bad);
            }
            shown.insert(key.to_string(), v.clone());
        }
    }
    if let Some(targets) = o.get("write_targets") {
        let good = targets.as_array().is_some_and(|list| {
            list.len() <= MAX_WRITE_TARGETS
                && list
                    .iter()
                    .all(|t| t.as_str().is_some_and(|t| t.len() <= MAX_WRITE_TARGET))
        });
        if !good {
            return Err(NoCard::Bad);
        }
        shown.insert("write_targets".to_string(), targets.clone());
    }
    Ok(ApprovalRequest {
        id: id.to_string(),
        tool: tool.to_string(),
        input: input.clone(),
        session,
        expires_ms,
        truncated,
        shown,
    })
}

/// ADR-0190 Amendment C decision 5: the card of `req`: its action the tool word, its detail the input as ADR-0200 layer 1 shows it
/// ([`crate::hook_ask::input_text`]), followed, when the request carries any of them, by a blank line and the compact JSON of what
/// it shows beside it (`context`, `diff`, `risk`, `source`, `write_targets`, keys sorted), so no part can read as another. Shown only
/// whole, at most 4 KiB (D2, D4), and never when the node's redaction changes it (D5): [`crate::hook_ask::render_text`].
pub fn render(req: &ApprovalRequest, redact: impl Fn(&str) -> String) -> Rendered {
    let mut text = crate::hook_ask::input_text(&req.tool, &req.input);
    if !req.shown.is_empty() {
        text.push_str("\n\n");
        text.push_str(&Value::Object(req.shown.clone()).to_string());
    }
    crate::hook_ask::render_text(&req.tool, text, redact)
}

/// The person's verified answer, as the host is sent it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Allow once.
    Once,
    /// Allow for this session (the card's ALWAYS, offered only when the request listed `session`).
    Session,
    Deny,
}

/// ADR-0190 Amendment C decision 5: the node's one answer frame for request `request_id`, with JSON-RPC id `rpc_id` (the node's own
/// counter): `{id, decision: "allow", scope: "once"|"session"}` or `{id, decision: "deny"}` (no note in this step). Made from the
/// node's stored copy and the signed decision, never from a field of the resolve.
pub fn answer_frame(rpc_id: u64, request_id: &str, choice: Choice) -> String {
    let params = match choice {
        Choice::Once => json!({"id": request_id, "decision": "allow", "scope": "once"}),
        Choice::Session => json!({"id": request_id, "decision": "allow", "scope": SESSION_WORD}),
        Choice::Deny => json!({"id": request_id, "decision": "deny"}),
    };
    json!({"jsonrpc": "2.0", "id": rpc_id, "method": ANSWER_METHOD, "params": params}).to_string()
}

/// Why the host refused an answer, from WrongStack 1.8.19's six reason strings (matched exactly; never shown or stored).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Id,
    Answer,
    Fields,
    Scope,
    Note,
    Truncated,
}

impl Refusal {
    /// The refusal of a host's `reason` string, `None` for any other (the refusal still counts, with no code).
    pub fn of(reason: &str) -> Option<Self> {
        Some(match reason {
            "invalid request id" => Self::Id,
            "invalid answer or option" => Self::Answer,
            "invalid decision or fields" => Self::Fields,
            "unsupported scope" => Self::Scope,
            "invalid or unsupported note" => Self::Note,
            "review complete input in terminal" => Self::Truncated,
            _ => return None,
        })
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::Answer => "answer",
            Self::Fields => "fields",
            Self::Scope => "scope",
            Self::Note => "note",
            Self::Truncated => "truncated",
        }
    }
}

/// Why an answer's outcome is not known: no reply in time, the connection gone, or a reply of another shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unconfirmed {
    Timeout,
    Closed,
    Bad,
}

impl Unconfirmed {
    pub fn word(self) -> &'static str {
        match self {
            Self::Timeout => "timeout",
            Self::Closed => "closed",
            Self::Bad => "bad",
        }
    }
}

/// What the host's reply to the answer says: a closed table, never its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// `accepted`: the card resolves as sent.
    Accepted,
    /// `stale`: the prompt was answered elsewhere first (`approval.answered_elsewhere`); the card is withdrawn.
    Stale,
    /// `refused`, with its known reason if any: the card is withdrawn, the device told `agent.ask_refused` `host`.
    Refused(Option<Refusal>),
    /// No usable reply: the card is withdrawn as unknown (never shown allowed or denied), nothing is retried, the device told
    /// `agent.ask_refused` `host_unconfirmed`. Never taken as accepted.
    Unconfirmed(Unconfirmed),
}

impl Outcome {
    /// The words the node's log says (closed: never the host's text).
    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            Self::Accepted => ("accepted", ""),
            Self::Stale => ("stale", ""),
            Self::Refused(r) => ("refused", r.map_or("unknown", Refusal::word)),
            Self::Unconfirmed(u) => ("unconfirmed", u.word()),
        }
    }

    /// What the device that answered hears: `None` for `accepted` (its decision is recorded), `stale` as
    /// `approval.answered_elsewhere`, else `agent.ask_refused` with the closed `reason` word: `host` for a refusal (whatever the host's
    /// reason), `host_unconfirmed` when no usable reply came.
    pub fn device_error(self) -> Option<(ErrorCode, &'static str)> {
        match self {
            Self::Accepted => None,
            Self::Stale => Some((ErrorCode::ApprovalAnsweredElsewhere, "")),
            Self::Refused(_) => Some((ErrorCode::AgentAskRefused, "host")),
            Self::Unconfirmed(_) => Some((ErrorCode::AgentAskRefused, "host_unconfirmed")),
        }
    }
}

/// ADR-0190 Amendment C decision 5: the outcome of the host's reply `line` (without its newline) to the frame of JSON-RPC id `rpc_id`:
/// a JSON-RPC response (`jsonrpc` "2.0", that id, no `error` or `method`) whose `result.status` is `accepted`, `stale` or `refused`
/// (with `reason` matched against [`Refusal::of`]). Anything else is [`Unconfirmed::Bad`]. The reply is untrusted data: nothing of it
/// is kept but the closed outcome.
pub fn reply_outcome(line: &[u8], rpc_id: u64) -> Outcome {
    let bad = Outcome::Unconfirmed(Unconfirmed::Bad);
    let Ok(v) = serde_json::from_slice::<Value>(line) else {
        return bad;
    };
    let Some(o) = v.as_object() else {
        return bad;
    };
    let shaped = o.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
        && o.get("id").and_then(Value::as_u64) == Some(rpc_id)
        && !o.contains_key("error")
        && !o.contains_key("method");
    let Some(result) = o
        .get("result")
        .and_then(Value::as_object)
        .filter(|_| shaped)
    else {
        return bad;
    };
    match result.get("status").and_then(Value::as_str) {
        Some("accepted") => Outcome::Accepted,
        Some("stale") => Outcome::Stale,
        Some("refused") => Outcome::Refused(
            result
                .get("reason")
                .and_then(Value::as_str)
                .and_then(Refusal::of),
        ),
        _ => bad,
    }
}

/// Reads one line of at most [`MAX_REPLY_LINE`] (newline included) from `reader`, by `deadline`: the line without its newline, or
/// why there is none (the connection ended or failed, the line is too long, or the time ran out). `reader`'s own read timeout bounds
/// each wait; the deadline is checked after each.
pub fn read_reply<R: Read>(
    reader: &mut BufReader<R>,
    deadline: Instant,
) -> Result<Vec<u8>, Unconfirmed> {
    let mut line = Vec::new();
    loop {
        let (done, used) = match reader.fill_buf() {
            Ok([]) => return Err(Unconfirmed::Closed),
            Ok(buf) => match buf.iter().position(|b| *b == b'\n') {
                Some(at) => {
                    line.extend_from_slice(&buf[..at]);
                    (true, at + 1)
                }
                None => {
                    line.extend_from_slice(buf);
                    (false, buf.len())
                }
            },
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                (false, 0)
            }
            Err(_) => return Err(Unconfirmed::Closed),
        };
        reader.consume(used);
        if line.len() + usize::from(done) > MAX_REPLY_LINE
            || (!done && line.len() >= MAX_REPLY_LINE)
        {
            return Err(Unconfirmed::Bad);
        }
        if done {
            return Ok(line);
        }
        if Instant::now() >= deadline {
            return Err(Unconfirmed::Timeout);
        }
    }
}

/// One answer for a held connection's thread to write: the frame, its JSON-RPC id, and where the outcome goes.
pub struct AnswerOrder {
    pub frame: String,
    pub rpc_id: u64,
    pub reply: SyncSender<Outcome>,
}

/// A card's held connection, as the thread that holds it sees it: its serial (to tell it from a later connection of the same card)
/// and where its one answer comes from. The sending side dropped (the card closed, or the same request came again on a newer
/// connection) ends it.
pub struct Held {
    pub conn: u64,
    pub orders: Receiver<AnswerOrder>,
}

/// How a held connection ended ([`serve_held`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldEnd {
    /// It carried the one answer and its reply.
    Answered,
    /// The card closed, or a newer connection took its place: nothing to withdraw.
    Released,
    /// It ended, failed or carried bytes the node did not ask for: the card is withdrawn.
    Gone,
    /// The endpoint stops: the card is withdrawn.
    Stopped,
}

/// ADR-0190 Amendment C decision 3: holds a prompt's connection after its acknowledgement, on the connection's own thread, until its
/// one answer comes (written, and its one reply read within [`REPLY_WAIT`]), the card lets it go, or it ends. Nothing else is read
/// from it: any byte the node did not ask for ends it. `reader`'s read timeout bounds each look, so an answer waits at most that.
pub fn serve_held<R: Read, W: Write>(
    held: &Held,
    writer: &mut W,
    reader: &mut BufReader<R>,
    stop: &AtomicBool,
) -> HeldEnd {
    loop {
        if stop.load(Ordering::Acquire) {
            return HeldEnd::Stopped;
        }
        match held.orders.try_recv() {
            Ok(order) => {
                let outcome = answer_on(&order, writer, reader);
                // Never full: one outcome is ever sent.
                let _ = order.reply.try_send(outcome);
                return HeldEnd::Answered;
            }
            Err(TryRecvError::Disconnected) => return HeldEnd::Released,
            Err(TryRecvError::Empty) => {}
        }
        match reader.fill_buf() {
            // The host closed it, or sent something the node did not ask for.
            Ok(_) => return HeldEnd::Gone,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) => {}
            Err(_) => return HeldEnd::Gone,
        }
    }
}

/// Writes `order`'s frame and reads its one reply within [`REPLY_WAIT`].
fn answer_on<R: Read, W: Write>(
    order: &AnswerOrder,
    writer: &mut W,
    reader: &mut BufReader<R>,
) -> Outcome {
    let deadline = Instant::now() + REPLY_WAIT;
    let line = format!("{}\n", order.frame);
    if writer.write_all(line.as_bytes()).is_err() || writer.flush().is_err() {
        return Outcome::Unconfirmed(Unconfirmed::Closed);
    }
    match read_reply(reader, deadline) {
        Ok(reply) => reply_outcome(&reply, order.rpc_id),
        Err(why) => Outcome::Unconfirmed(why),
    }
}

/// Whether supervisor event `e` ends `agent`'s run (its process stopped, ended, crashed or was replaced): its open card is withdrawn.
/// A change of state does not: the host's own `*_resolved` report says when its prompt ended.
pub fn ends_run(e: &SupervisorEvent) -> Option<&AgentId> {
    match e {
        SupervisorEvent::Started { agent }
        | SupervisorEvent::Stopped { agent, .. }
        | SupervisorEvent::Exited { agent, .. }
        | SupervisorEvent::Restarting { agent, .. }
        | SupervisorEvent::GaveUp { agent, .. }
        | SupervisorEvent::SkipRefused { agent, .. }
        | SupervisorEvent::AdapterCrashed { agent } => Some(agent),
        _ => None,
    }
}

/// An open card: its host request, its held connection, and whether an answer to it is on its way.
struct OpenCard {
    request_id: String,
    approval_id: String,
    conn: u64,
    orders: SyncSender<AnswerOrder>,
    answering: bool,
}

#[derive(Default)]
struct Inner {
    open: HashMap<AgentId, OpenCard>,
    /// The ids of cards closed lately, oldest first (at most [`CLOSED_MEMORY`]).
    closed: VecDeque<String>,
}

/// A verified decision on its way to the host ([`HostAsks::begin_answer`]): where its outcome comes, and what to record when the host
/// accepted it.
pub struct Answering {
    pub agent: AgentId,
    pub resolution: Resolution,
    pub choice: Choice,
    pub outcome: Receiver<Outcome>,
}

/// The node's open host cards: one per agent, at most [`MAX_OPEN_HOST_ASKS`] in all.
pub struct HostAsks {
    inner: Mutex<Inner>,
    /// How many are open, read without the lock.
    count: AtomicUsize,
    /// The JSON-RPC id of the next answer frame, and the serial of the next held connection.
    next_rpc: AtomicU64,
    next_conn: AtomicU64,
    /// How often each no-card word and each outcome was seen, for the node's log (counts only).
    noted: Mutex<Noted>,
    approvals: Arc<NodeApprovals>,
    events: Arc<dyn CardEvents>,
}

/// The words noted (no card, outcomes): exact counts for the node, and per run, so the log says each word's first time in a run and
/// then only at 2, 4, 8 and so on (agent-249's S1: a run that sends bad prompt lines cannot flood the log; as `host-events-unknown`
/// records once per run).
#[derive(Default)]
struct Noted {
    total: BTreeMap<&'static str, u64>,
    run: HashMap<(AgentId, &'static str), u64>,
}

impl HostAsks {
    pub fn new(approvals: Arc<NodeApprovals>, events: Arc<dyn CardEvents>) -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            count: AtomicUsize::new(0),
            next_rpc: AtomicU64::new(1),
            next_conn: AtomicU64::new(1),
            noted: Mutex::default(),
            approvals,
            events,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn held(&self) -> (SyncSender<AnswerOrder>, Held) {
        let (orders, receiver) = sync_channel(1);
        let conn = self.next_conn.fetch_add(1, Ordering::Relaxed);
        (
            orders,
            Held {
                conn,
                orders: receiver,
            },
        )
    }

    /// Opens `agent`'s card for request `request_id` (`action`, `detail`, offering "Allow for this session" when `session`, waiting
    /// `ttl_ms`), told raised under this lock, and gives the connection's side of it. The same request id while its card is open
    /// keeps the card and takes this connection (the older one is let go). Another request of the agent's is superseded first (its
    /// card withdrawn). [`NoCard::Busy`] while an answer to the agent's card is on its way or the node holds
    /// [`MAX_OPEN_HOST_ASKS`]; [`NoCard::NoOne`] when no card could be raised (no safe id).
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        &self,
        agent: &AgentId,
        request_id: &str,
        action: &str,
        detail: &str,
        session: bool,
        now_ms: u64,
        ttl_ms: u64,
    ) -> Result<Held, NoCard> {
        let mut inner = self.lock();
        if let Some(card) = inner.open.get_mut(agent) {
            if card.answering {
                return Err(NoCard::Busy);
            }
            if card.request_id == request_id {
                let (orders, held) = self.held();
                card.orders = orders;
                card.conn = held.conn;
                return Ok(held);
            }
        }
        self.close_locked(&mut inner, agent);
        if inner.open.len() >= MAX_OPEN_HOST_ASKS {
            return Err(NoCard::Busy);
        }
        let offer = Offer {
            once: true,
            always: session.then(|| AlwaysOption {
                label: SESSION_WORD.to_string(),
                option_id: SESSION_WORD.to_string(),
            }),
        };
        let p = self
            .approvals
            .request_host(agent, action, detail, now_ms, ttl_ms, offer)
            .ok_or(NoCard::NoOne)?;
        let (orders, held) = self.held();
        inner.open.insert(
            agent.clone(),
            OpenCard {
                request_id: request_id.to_string(),
                approval_id: p.id.clone(),
                conn: held.conn,
                orders,
                answering: false,
            },
        );
        self.count.store(inner.open.len(), Ordering::Release);
        self.events.raised(&p);
        Ok(held)
    }

    /// Whether `approval_id` is a card of this node's host prompts, open or closed lately: its decision goes through
    /// [`Self::begin_answer`], never to an adapter or a hook.
    pub fn owns(&self, approval_id: &str) -> bool {
        let inner = self.lock();
        inner.open.values().any(|c| c.approval_id == approval_id)
            || inner.closed.iter().any(|id| id == approval_id)
    }

    /// Whether a decision on `approval_id` would be sent to its host and waited for: its card is open and no answer is on its way.
    pub fn would_wait(&self, approval_id: &str) -> bool {
        self.lock()
            .open
            .values()
            .any(|c| c.approval_id == approval_id && !c.answering)
    }

    fn agent_of(inner: &Inner, approval_id: &str) -> Option<AgentId> {
        inner
            .open
            .iter()
            .find(|(_, c)| c.approval_id == approval_id)
            .map(|(agent, _)| agent.clone())
    }

    /// A person's decision on `approval_id`: `resolve` verifies and takes it (the approvals' own checks, signature and policy first),
    /// run under this lock only while the card is open and no answer is on its way. Taken, the card is marked answering (a second
    /// decision, a resolution report, a close or an expiry then leaves it to this one) and the frame is handed to the held
    /// connection's thread; the caller waits for the outcome off every lock and settles it with [`Self::finish`]. Refused, the card
    /// stays open and nothing was spent. A card closed, or answering already, is [`NotAnswered::Closed`].
    pub fn begin_answer(
        &self,
        approval_id: &str,
        resolve: impl FnOnce(&NodeApprovals) -> Result<Resolution, ApprovalError>,
    ) -> Result<Answering, NotAnswered> {
        let mut inner = self.lock();
        let Some(agent) = Self::agent_of(&inner, approval_id) else {
            return Err(if inner.closed.iter().any(|id| id == approval_id) {
                NotAnswered::Closed
            } else {
                NotAnswered::NotOurs
            });
        };
        let Some(card) = inner.open.get_mut(&agent) else {
            return Err(NotAnswered::NotOurs);
        };
        if card.answering {
            return Err(NotAnswered::Closed);
        }
        let resolution = resolve(&self.approvals).map_err(NotAnswered::Refused)?;
        let choice = match (resolution.verdict, resolution.always) {
            (Verdict::Denied, _) => Choice::Deny,
            (Verdict::Approved, true) => Choice::Session,
            (Verdict::Approved, false) => Choice::Once,
        };
        card.answering = true;
        let rpc_id = self.next_rpc.fetch_add(1, Ordering::Relaxed);
        let (reply, outcome) = sync_channel(1);
        let order = AnswerOrder {
            frame: answer_frame(rpc_id, &card.request_id, choice),
            rpc_id,
            reply,
        };
        // A connection already gone drops the order, and the outcome's channel says so (`closed`).
        let _ = card.orders.try_send(order);
        Ok(Answering {
            agent,
            resolution,
            choice,
            outcome,
        })
    }

    /// The answer to `approval_id` came back `outcome` (or none came): its card leaves the map. Anything but [`Outcome::Accepted`]
    /// is said withdrawn (unsigned, not approved), once; an accepted one is recorded by the caller as the person's decision.
    pub fn finish(&self, approval_id: &str, outcome: Outcome) {
        let mut inner = self.lock();
        let Some(agent) = Self::agent_of(&inner, approval_id) else {
            return;
        };
        if let Some(card) = inner.open.remove(&agent) {
            if outcome != Outcome::Accepted {
                self.approvals.withdraw(&card.approval_id);
                self.events.withdrawn(&card.approval_id);
            }
        }
        self.forget(&mut inner, approval_id);
    }

    /// The held connection `conn` of `agent`'s card ended (closed, failed, carried other bytes, or its endpoint stopped): the card is
    /// withdrawn, unless a newer connection holds it or an answer is on its way. Whether it was.
    pub fn close_conn(&self, agent: &AgentId, conn: u64) -> bool {
        let mut inner = self.lock();
        if inner.open.get(agent).is_none_or(|c| c.conn != conn) {
            return false;
        }
        self.close_locked(&mut inner, agent)
    }

    /// The host reported request `request_id` of `agent` resolved (`approval_resolved` or `input_resolved`, any `by`): its card is
    /// withdrawn, unless an answer is on its way (its outcome says how it ended). Whether it was.
    pub fn resolved(&self, agent: &AgentId, request_id: &str) -> bool {
        if self.open_count() == 0 {
            return false;
        }
        let mut inner = self.lock();
        if inner
            .open
            .get(agent)
            .is_none_or(|c| c.request_id != request_id)
        {
            return false;
        }
        self.close_locked(&mut inner, agent)
    }

    /// A new prompt line of `agent`'s run (ADR-0190 Amendment C decision 3): its open card for another request than `keep` is
    /// withdrawn first, whether or not the new line raises one. Whether it was.
    pub fn supersede(&self, agent: &AgentId, keep: Option<&str>) -> bool {
        if self.open_count() == 0 {
            return false;
        }
        let mut inner = self.lock();
        if inner
            .open
            .get(agent)
            .is_none_or(|c| keep.is_some_and(|k| k == c.request_id))
        {
            return false;
        }
        self.close_locked(&mut inner, agent)
    }

    /// `agent`'s run ended: its card is withdrawn (unless an answer is on its way). Cheap when none is open on the node.
    pub fn close_agent(&self, agent: &AgentId) -> bool {
        // A new run counts its words for the log afresh.
        self.noted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .run
            .retain(|(a, _), _| a != agent);
        if self.open_count() == 0 {
            return false;
        }
        let mut inner = self.lock();
        self.close_locked(&mut inner, agent)
    }

    /// The hub link is not up: every open card is withdrawn (no one can answer it from the window), each connection closed; one whose
    /// answer is on its way is left to it. How many were. Cheap when none is open.
    pub fn close_all(&self) -> usize {
        if self.open_count() == 0 {
            return 0;
        }
        let mut inner = self.lock();
        let agents: Vec<AgentId> = inner.open.keys().cloned().collect();
        agents
            .iter()
            .filter(|agent| self.close_locked(&mut inner, agent))
            .count()
    }

    /// The approvals' expiry sweep took card `approval_id` (routed `route`) out of the queue. A host card ([`HOST_ROUTE`]): it is
    /// closed and said withdrawn, once, here; `true`, so the sweep tells no adapter of it. Any other card is the sweep's own.
    pub fn expired(&self, approval_id: &str, route: &str) -> bool {
        if route != HOST_ROUTE {
            return false;
        }
        let mut inner = self.lock();
        if let Some(agent) = Self::agent_of(&inner, approval_id) {
            // The card is out of the queue already, so this close tells nothing itself.
            self.close_locked(&mut inner, &agent);
        }
        // Said withdrawn even when the card already left the map (closed meanwhile): the sweep took it out of the queue, so the
        // window must hear it ended, and a card said withdrawn twice changes nothing there.
        self.events.withdrawn(approval_id);
        true
    }

    fn close_locked(&self, inner: &mut Inner, agent: &AgentId) -> bool {
        if inner.open.get(agent).is_none_or(|c| c.answering) {
            return false;
        }
        let Some(card) = inner.open.remove(agent) else {
            return false;
        };
        // Its sender goes with it: the held connection's thread sees it and closes the connection.
        let waiting = self.approvals.is_pending(&card.approval_id);
        self.approvals.withdraw(&card.approval_id);
        if waiting {
            self.events.withdrawn(&card.approval_id);
        }
        self.forget(inner, &card.approval_id);
        true
    }

    fn forget(&self, inner: &mut Inner, approval_id: &str) {
        self.count.store(inner.open.len(), Ordering::Release);
        inner.closed.push_back(approval_id.to_string());
        while inner.closed.len() > CLOSED_MEMORY {
            inner.closed.pop_front();
        }
    }

    /// How many cards are open now.
    pub fn open_count(&self) -> usize {
        self.count.load(Ordering::Acquire)
    }

    /// Counts `word` and says it in the node's log with `agent` and the count so far: never the request's content.
    /// Counts `word` for the node and for `agent`'s run; the log line is written for the run's first and then at its 2nd, 4th, 8th...
    /// (the counts in it stay exact). Whether it was written.
    fn note(&self, agent: &AgentId, what: &str, word: &'static str, code: &str) -> bool {
        let (total, in_run) = {
            let mut noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
            let total = noted.total.entry(word).or_insert(0);
            *total += 1;
            let total = *total;
            let in_run = noted.run.entry((agent.clone(), word)).or_insert(0);
            *in_run += 1;
            (total, *in_run)
        };
        let logged = in_run.is_power_of_two();
        if logged {
            crate::log_line!(
                "host ask: {} {what} {word}{}{code} ({in_run} this run, {total} so far)",
                agent.as_str(),
                if code.is_empty() { "" } else { " " }
            );
        }
        logged
    }

    /// A prompt line of `agent`'s that raised no card, and why (a count in the node's log: "no card appeared" can be explained).
    /// Whether this one was logged ([`Self::note`]).
    pub fn note_no_card(&self, agent: &AgentId, why: NoCard) -> bool {
        self.note(agent, "no card", why.word(), "")
    }

    /// The outcome of an answer to `agent`'s card, in the node's log (closed words only). Whether this one was logged.
    pub fn note_outcome(&self, agent: &AgentId, outcome: Outcome) -> bool {
        let (word, code) = outcome.words();
        self.note(agent, "answer", word, code)
    }

    /// How often each word was noted on the node (no card, outcomes), for tests and diagnostics.
    pub fn noted(&self) -> Vec<(&'static str, u64)> {
        self.noted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .total
            .iter()
            .map(|(w, n)| (*w, *n))
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
