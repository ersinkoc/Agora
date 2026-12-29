//! Adapter host (L3, docs/specs/adapter-protocol.md): runs an adapter as a child process and speaks newline-delimited
//! JSON-RPC 2.0 with it over stdio. The adapter is untrusted: it never gets hub credentials, its lines are size
//! limited, anything it sends that is malformed or unknown is ignored (and counted), and a crash shows up as an
//! [`AdapterEvent::Exited`] instead of taking the node down. Agents are data, not code: supporting another agent
//! is another adapter process, with no change here.
//!
//! The host is synchronous (threads and channels), like the rest of the node. One reader thread routes responses to
//! the callers waiting for them and turns adapter notifications into [`AdapterEvent`]s for [`Adapter::poll`].

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdout};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agora_core::AgentState;
use agora_protocol::jsonrpc::{parse_line, to_line, Message};
use serde_json::{json, Value};

/// An MCP server the agent should connect to (`McpServer` in `schema/agora/v1/adapter.proto`): started by the agent as `command args`,
/// speaking MCP over its stdio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServer {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
}

/// The longest line accepted from an adapter. Longer lines are discarded whole.
pub const MAX_LINE: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct AdapterConfig {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: Option<PathBuf>,
    /// Confine the adapter, and so the agent it hosts (ADR-0047). Spawning fails where that cannot be done.
    pub sandbox: Option<agora_platform::Sandbox>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatItem {
    Text(String),
    ToolCall {
        tool: String,
        arguments_json: String,
    },
    Plan(Vec<String>),
    Diff {
        path: String,
        unified_diff: String,
    },
    /// ADR-0058: something a person should know (a failed turn, the agent exiting), as a stable code and string parameters.
    /// Untrusted like every item: the node checks the code's shape and bounds the parameters before it keeps one.
    Notice {
        code: String,
        params: Vec<(String, String)>,
    },
    /// ADR-0090 (adapter capability `thought`): the agent's thinking. Untrusted text.
    Thought(String),
    /// ADR-0090 (adapter capability `tool_status`): a tool call or a change to one, matched by its id.
    Tool(ToolItem),
    /// ADR-0090 (adapter capability `plan_status`): the whole plan with each step's status; it replaces the earlier plan.
    PlanSteps(Vec<PlanItem>),
}

/// ADR-0090: a tool call, or an update to one (`chat/append` `toolCall` with a `callId`). A field the adapter left out is `None` (or
/// empty) and keeps what the node holds; a field it sent replaces it, as ACP's `tool_call_update` does. All text is untrusted.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolItem {
    pub call_id: String,
    pub tool: Option<String>,
    pub arguments_json: Option<String>,
    /// ACP `ToolKind` word (`read`, `edit`, ...); empty when not sent.
    pub kind: String,
    /// ACP `ToolCallStatus` word (`pending`, `in_progress`, `completed`, `failed`); empty when not sent.
    pub status: String,
    pub locations: Option<Vec<(String, u32)>>,
    pub output: Option<String>,
}

/// ADR-0090: one step of a plan.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlanItem {
    pub text: String,
    /// `pending`, `in_progress` or `completed`; empty when not sent.
    pub status: String,
    /// `high`, `medium` or `low`; empty when not sent.
    pub priority: String,
}

/// ADR-0111: the capability an adapter declares in `initialize` when it reports every cut it makes in a `chat/append` item's text.
pub const CHAT_CUTS: &str = "chat.cuts";

/// ADR-0111: the most `cuts` entries read of one `chat/append` item; the rest are ignored.
pub const MAX_ITEM_CUTS: usize = 64;

/// ADR-0111: the string of a chat item a reported cut is in (the `field` of a `cuts` entry, a JSON pointer into the item's params).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CutField {
    /// The item's own text: `/text/text`, `/thought/text` or `/diff/unifiedDiff`.
    Text,
    /// `/toolCall/tool`.
    Tool,
    /// `/toolCall/argumentsJson`.
    Arguments,
    /// `/toolCall/output`.
    Output,
    /// `/toolCall/locations/N/path`: the index among the locations the item keeps (one without a path is not kept).
    Path(usize),
    /// `/plan/steps/N` or `/plan/entries/N/text`: the index among the steps the item keeps.
    Step(usize),
    /// `/diff/path`.
    DiffPath,
    /// `/notice/params/KEY`.
    Param(String),
}

/// ADR-0111: a place where the adapter removed text from one of the item's strings: `at` is a byte offset in that string as sent,
/// on a character boundary and at most its length (checked when the item is read).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportedCut {
    pub field: CutField,
    pub at: usize,
}

/// ADR-0090: one option of the agent's session the user may change (`session/config`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConfigOption {
    pub id: String,
    pub name: String,
    pub description: String,
    /// ACP category word: `mode`, `model`, `model_config`, `thought_level`, or another.
    pub category: String,
    /// A boolean; otherwise a select.
    pub boolean: bool,
    pub current: String,
    pub choices: Vec<SessionOption>,
    /// What the adapter says; the node adds its own judgement (`perm`).
    pub skips_permissions: bool,
}

/// ADR-0090: one slash command the agent offers (`session/commands`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AdapterCommand {
    pub name: String,
    pub description: String,
    pub input_hint: String,
}

/// ADR-0058: one mode or model the agent offers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionOption {
    pub id: String,
    pub name: String,
    pub description: String,
    pub skips_permissions: bool,
}

/// ADR-0058: the modes and models the agent offers and the ones in use (`session/options`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionOptions {
    pub modes: Vec<SessionOption>,
    pub models: Vec<SessionOption>,
    pub current_mode: String,
    pub current_model: String,
}

/// ADR-0058: which of the two `session/set_option` switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionKind {
    Mode,
    Model,
}

impl OptionKind {
    /// The adapter capability that says the adapter takes `session/set_option` for this kind.
    pub fn capability(self) -> &'static str {
        match self {
            Self::Mode => "set_mode",
            Self::Model => "set_model",
        }
    }

    fn wire(self) -> &'static str {
        match self {
            Self::Mode => "SESSION_OPTION_KIND_MODE",
            Self::Model => "SESSION_OPTION_KIND_MODEL",
        }
    }
}

/// What an adapter tells the node (docs/specs/adapter-protocol.md "Methods", adapter → node).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdapterEvent {
    State {
        session_id: String,
        state: AgentState,
        message: String,
    },
    Chat {
        session_id: String,
        item: ChatItem,
        /// ADR-0111: where the adapter says it cut the item's text (valid entries only). The node uses them only from an adapter
        /// that declared [`CHAT_CUTS`].
        cuts: Vec<ReportedCut>,
        /// ADR-0111: how many `cuts` entries were ignored (past [`MAX_ITEM_CUTS`], an unknown field, a target that is not a string,
        /// an offset past its end or inside a character).
        cuts_ignored: usize,
    },
    ApprovalRequest {
        session_id: String,
        approval_id: String,
        action: String,
        detail: String,
        /// ADR-0101: the answers the agent offers (empty: ONCE only). The node reads them only from an adapter that declared
        /// `approval_scopes`. A value this build does not know is dropped.
        scopes: Vec<agora_protocol::v1::ApprovalScope>,
        /// ADR-0101: the agent's own name for its always option and that option's exact id (untrusted; the node cleans them).
        always_label: String,
        always_option_id: String,
    },
    Usage {
        session_id: String,
        model: String,
        input_tokens: u64,
        output_tokens: u64,
        cost_micros: Option<u64>,
        currency: String,
        /// ADR-0058: the context's level now and its size; 0 when not reported.
        context_tokens: u64,
        context_window: u64,
    },
    /// ADR-0058: `session/options`.
    Options {
        session_id: String,
        options: SessionOptions,
    },
    SessionReported {
        session_id: String,
        native_session_id: String,
    },
    Log {
        level: String,
        message: String,
    },
    /// ADR-0090: `session/config`, the options the user may change; replaces the last report.
    Config {
        session_id: String,
        options: Vec<ConfigOption>,
    },
    /// ADR-0090: `session/commands`, the slash commands the agent offers; replaces the last list.
    Commands {
        session_id: String,
        commands: Vec<AdapterCommand>,
    },
    /// t-606: `auth/required`, from the ACP bridge before it refuses a session as `agent.sign_in_required`: the methods the agent
    /// listed, raw and bounded ([`AuthMethod`]). The node keeps them for a pending sign-in (variable values never leave it).
    AuthRequired {
        methods: Vec<AuthMethod>,
    },
    /// The adapter's output ended: it exited or closed stdout. Always the last event.
    Exited,
}

#[derive(Debug)]
pub enum HostError {
    Io(io::Error),
    /// No answer within the timeout.
    Timeout,
    /// ADR-0110: the request was never given to the adapter: its input is full (the pipe and the write queue), because it stopped
    /// reading. Nothing was written, so the adapter cannot act on it.
    Busy,
    /// The adapter exited (or its output ended) before answering.
    Exited,
    /// ADR-0104 O2: the node let the adapter go (it is stopping; the holder keeps the process) while this call waited, after its line
    /// was written (#1119 item 1: a line never written is answered [`Self::Exited`], and is not written after). The answer is not read
    /// here. Callers count the request as given, never as failed (no prompt taken back, no queued one dropped, no decision recorded as
    /// not delivered).
    Detached,
    /// t-575: the adapter said more than [`START_BYTES`] before its session's start was answered; the node stops reading it.
    StartTooLarge,
    /// The adapter answered with a JSON-RPC error; `data` is its `{code, params}` if it sent one.
    Rpc {
        code: i64,
        data: Option<Value>,
    },
    /// The answer did not have the shape the protocol requires.
    BadResponse(&'static str),
    /// The caller's guard refused a checked prompt before any of its bytes were written.
    InputRefused(agora_protocol::Error),
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::Timeout => write!(f, "the adapter did not answer in time"),
            Self::Busy => write!(
                f,
                "the adapter is not reading its input; the request was not given"
            ),
            Self::Exited => write!(f, "the adapter exited"),
            Self::Detached => write!(f, "the node let the adapter go before it answered"),
            Self::StartTooLarge => write!(
                f,
                "the adapter said more than {} MiB before its session started",
                START_BYTES >> 20
            ),
            Self::Rpc { code, .. } => match self.reason() {
                Some((reason, _)) => write!(f, "the adapter returned error {code} ({reason})"),
                None => write!(f, "the adapter returned error {code}"),
            },
            Self::BadResponse(what) => write!(f, "bad response: {what}"),
            Self::InputRefused(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for HostError {}

impl HostError {
    /// The adapter's stable reason for an error answer: `data.code` and `data.params` (docs/specs/adapter-protocol.md, "Turn and
    /// exit reasons"), for example `adapter.agent_exited` with the stage, exit code and stderr tail when the agent behind the
    /// bridge exited before `initialize` was answered.
    pub fn reason(&self) -> Option<(&str, &Value)> {
        let Self::Rpc {
            data: Some(data), ..
        } = self
        else {
            return None;
        };
        let code = data.get("code")?.as_str()?;
        Some((code, data.get("params").unwrap_or(&Value::Null)))
    }
}

impl From<io::Error> for HostError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Result of `initialize`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Initialized {
    pub adapter_name: String,
    pub version: String,
    pub agent_kind: String,
    pub capabilities: Vec<String>,
}

/// Calls waiting for an answer. `closed` stops admitting new calls after output ends or a write fails.
#[derive(Default)]
struct PendingState {
    map: HashMap<u64, Waiter>,
    closed: bool,
    /// ADR-0104 O2: set by [`Adapter::let_go`] before the reader is stopped, so the end of output that follows is the node's own
    /// stop. No call is admitted from then on. When the reader ends, a waiting call whose line was written is answered
    /// [`HostError::Detached`]; one whose line is still queued is answered [`HostError::Exited`] and its line is never written; one whose
    /// line is being written is answered by the writer when that write returns (#1119 item 1).
    detached: bool,
    /// The output ended or a write failed without a let-go before it: a line may have been given although its call is answered
    /// [`HostError::Exited`].
    broke: bool,
    /// Lines the writer has written to the adapter's input (for a process the holder runs: that the holder took), counted under the lock
    /// the writer already takes after each write (#1150: so a test that knows which line comes next can tell that it was given, and a
    /// let-go answers it [`HostError::Detached`]).
    written: usize,
}

/// A call waiting for its answer, and how far its line got.
struct Waiter {
    answer: Sender<Result<Value, HostError>>,
    line: LineState,
    before_write: Option<BeforeWrite>,
}

type BeforeWrite = Box<dyn FnOnce() -> Result<(), agora_protocol::Error> + Send>;

/// ADR-0104 O2 (#1119 item 1): how far a waiting call's line got to the adapter's input (for a process the holder runs: to the holder,
/// which passes it on).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineState {
    Queued,
    Writing,
    Written,
}

impl From<Sender<Result<Value, HostError>>> for Waiter {
    fn from(answer: Sender<Result<Value, HostError>>) -> Self {
        Self {
            answer,
            line: LineState::Queued,
            before_write: None,
        }
    }
}

type Pending = Arc<Mutex<PendingState>>;

/// Requests that may wait for the writer before a call gives up with [`HostError::Busy`]: the pipe itself holds the
/// first ones, so the queue only fills when the adapter has stopped reading its input.
const WRITE_QUEUE: usize = 64;

/// ADR-0093: how the process behind an [`Adapter`] is held and ended.
enum Proc {
    /// The node's own child, on pipes the node holds, with what it starts (t-5326: its job on Windows, its process group on Unix).
    Child(Child, agora_platform::ChildTree),
    /// A process the terminal holder runs (Unix): the node talks to it through the holder, and the holder ends it.
    Held {
        pid: u32,
        control: Arc<dyn agora_platform::HeldControl>,
        /// Ends the reading of its output (an end, a detach).
        stop: Arc<AtomicBool>,
        /// Let go of, not ended: the process keeps running for the next node.
        detached: bool,
        /// Bytes the holder dropped from its output that the node has not been told about yet.
        dropped: Arc<AtomicU64>,
        /// The node has read everything the holder kept (the replay is over): only then is the loss told, so that the notice is
        /// newer than what the replay put in the conversation and a long replay cannot push it out.
        ready: Arc<AtomicBool>,
        /// How the process ended, as `output` last heard it from the holder (#902); `None` while it runs or when it was not heard.
        exit: Arc<Mutex<Option<agora_platform::ExitStatus>>>,
    },
}

/// ADR-0093: the two ends of an adapter process the holder runs, and what ends it.
pub struct HeldIo {
    pub pid: u32,
    pub input: Box<dyn Write + Send>,
    pub output: Box<dyn Read + Send>,
    pub control: Arc<dyn agora_platform::HeldControl>,
    pub stop: Arc<AtomicBool>,
    pub dropped: Arc<AtomicU64>,
    /// Set by `output` once the output the holder kept has been read to its end.
    pub ready: Arc<AtomicBool>,
    /// #902: how the process ended, set by `output` from what the holder says with the output (before the output ends), so the node
    /// knows it without asking the holder again.
    pub exit: Arc<Mutex<Option<agora_platform::ExitStatus>>>,
}

/// How long [`Adapter::detach`] waits for the reader of a held adapter's output to end. A read of the holder waits up to the link's frame
/// time (5 s) when the holder does not answer; a node that stops must not wait that long for each adapter (ADR-0104 O2).
pub const DETACH_WAIT: Duration = Duration::from_secs(2);

/// The most events the reader of an adapter's output holds for the supervisor, and the most bytes of the lines they came from (t-570).
/// One event always fits an empty queue, so a single 4 MiB line still passes.
pub const EVENT_QUEUE: usize = 64;
pub const EVENT_QUEUE_BYTES: usize = 8 * 1024 * 1024;
/// t-575: the most bytes of lines an adapter's events may hold before its session's start is answered (see `Queued::starting`): a
/// resume's replay of a long conversation fits well within; past it the start fails ([`HostError::StartTooLarge`]) and the node
/// stops the adapter, instead of holding everything a hostile one writes until the start's timeout.
pub const START_BYTES: usize = 64 * 1024 * 1024;

/// What the reader of an adapter's output hands the supervisor (t-570): at most [`EVENT_QUEUE`] events and [`EVENT_QUEUE_BYTES`]. Past
/// either the reader waits, so it reads no more of the adapter's output: the pipe fills and the adapter blocks on its own writes, as
/// the bridge does towards an agent. Nothing is dropped. The supervisor's [`Adapter::poll`] empties it.
struct EventQueue {
    inner: Mutex<Queued>,
    changed: std::sync::Condvar,
    /// Optional wake callback invoked after unlocking when an event is queued (t-16620 M2).
    on_event: std::sync::OnceLock<Arc<dyn Fn() + Send + Sync>>,
}

impl Default for EventQueue {
    fn default() -> Self {
        Self {
            inner: Mutex::default(),
            changed: std::sync::Condvar::new(),
            on_event: std::sync::OnceLock::new(),
        }
    }
}

#[derive(Default)]
struct Queued {
    items: std::collections::VecDeque<(AdapterEvent, usize)>,
    bytes: usize,
    /// The adapter was dropped: nobody will take events, so a waiting reader stops.
    gone: bool,
    /// ADR-0104 O2: the node let the adapter go; the reader hands over what it already had without waiting for room.
    unbounded: bool,
    /// The adapter is being shut down: nobody takes events any more, and the reader drops them instead of waiting for room (F2738).
    discarding: bool,
    /// The session has not been started yet: the answer to `session/start` comes through this reader after whatever the adapter says
    /// first (a resume's whole replay, ADR-0104 B1), and the supervisor waits for that answer, so nothing waits for room until it is
    /// in ([`EventQueue::started`]); within [`START_BYTES`] (t-575). Bounded by the queue's limits from then on.
    starting: bool,
    /// t-575: the start window's bytes ran past [`START_BYTES`]: the reader stopped, and the start fails with
    /// [`HostError::StartTooLarge`].
    start_overflow: bool,
}

impl EventQueue {
    fn lock(&self) -> std::sync::MutexGuard<'_, Queued> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Queues an event read from a line of `size` bytes, waiting for room; `false` once nobody will take it.
    fn push(&self, event: AdapterEvent, size: usize) -> bool {
        let mut q = self.lock();
        if q.starting && q.bytes.saturating_add(size) > START_BYTES {
            q.start_overflow = true;
            return false;
        }
        while !q.gone
            && !q.discarding
            && !q.unbounded
            && !q.starting
            && !q.items.is_empty()
            && (q.items.len() >= EVENT_QUEUE || q.bytes.saturating_add(size) > EVENT_QUEUE_BYTES)
        {
            q = self.changed.wait(q).unwrap_or_else(|e| e.into_inner());
        }
        if q.gone {
            return false;
        }
        if q.discarding {
            return true;
        }
        q.bytes = q.bytes.saturating_add(size);
        q.items.push_back((event, size));
        self.changed.notify_all();
        drop(q);
        if let Some(f) = self.on_event.get() {
            f();
        }
        true
    }

    /// Queues an event without waiting: the replay a node rebuilt before any reader runs, and the end of output.
    fn push_now(&self, event: AdapterEvent) {
        let mut q = self.lock();
        q.items.push_back((event, 0));
        self.changed.notify_all();
        drop(q);
        if let Some(f) = self.on_event.get() {
            f();
        }
    }

    fn pop(q: &mut Queued) -> Option<AdapterEvent> {
        let (event, size) = q.items.pop_front()?;
        q.bytes = q.bytes.saturating_sub(size);
        Some(event)
    }

    /// Every queued event, in order.
    fn take_all(&self) -> Vec<AdapterEvent> {
        let mut q = self.lock();
        let all = std::iter::from_fn(|| Self::pop(&mut q)).collect();
        self.changed.notify_all();
        all
    }

    /// The next event, waiting up to `timeout` for one.
    fn next(&self, timeout: Duration) -> Option<AdapterEvent> {
        let start = std::time::Instant::now();
        let mut q = self.lock();
        loop {
            if let Some(event) = Self::pop(&mut q) {
                self.changed.notify_all();
                return Some(event);
            }
            let left = timeout.saturating_sub(start.elapsed());
            if left.is_zero() {
                return None;
            }
            q = self
                .changed
                .wait_timeout(q, left)
                .map(|(g, _)| g)
                .unwrap_or_else(|e| e.into_inner().0);
        }
    }

    /// Nobody takes events any more (the adapter is being shut down): a reader waiting for room goes on, and drops what it reads.
    fn discard(&self) {
        self.lock().discarding = true;
        self.changed.notify_all();
    }

    fn unbound(&self) {
        self.lock().unbounded = true;
        self.changed.notify_all();
    }

    /// A queue for an adapter whose session is still to be started (see `Queued::starting`).
    fn starting() -> Self {
        let q = Self::default();
        q.lock().starting = true;
        q
    }

    /// t-575: whether the reader stopped because the start window ran past [`START_BYTES`].
    fn start_overflowed(&self) -> bool {
        self.lock().start_overflow
    }

    /// The answer to `session/start` is in: the bound holds from now.
    fn started(&self) {
        self.lock().starting = false;
        self.changed.notify_all();
    }

    fn release(&self) {
        self.lock().gone = true;
        self.changed.notify_all();
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.lock().items.len()
    }
}

/// ADR-0160 Amendment A (t-6584 step 6): what [`Adapter::spawn_through_holder`] started.
pub enum ConfinedSpawn {
    /// The holder runs it: its process id, to be checked, kept and attached held.
    Held(u32),
    /// The node started it itself, as [`Adapter::spawn`].
    Here(Adapter),
}

pub struct Adapter {
    proc: Proc,
    /// Lines for the adapter's stdin with the id of the call each one belongs to. A thread of its own writes them, so a
    /// caller never blocks on an adapter that stops reading (the call's timeout holds, and the caller's locks are freed).
    writer: Option<SyncSender<(u64, String)>>,
    pending: Pending,
    events: Arc<EventQueue>,
    next_id: Arc<AtomicU64>,
    ignored: Arc<AtomicUsize>,
    /// Events the reader has put in `events` (ADR-0104 O2: so a test can tell that a line was read and is waiting to be taken).
    read: Arc<AtomicUsize>,
    reader: Option<std::thread::JoinHandle<()>>,
}

/// What an [`Adapter`] needs to make a request: see [`Adapter::caller`].
#[derive(Clone)]
pub struct Caller {
    writer: Option<SyncSender<(u64, String)>>,
    pending: Pending,
    next_id: Arc<AtomicU64>,
}

/// ADR-0199. Only a node-generated path and bounded metadata cross the adapter pipe.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PromptImage {
    pub path: std::path::PathBuf,
    pub size: u64,
    pub mime: String,
    pub digest: [u8; 32],
}

impl Caller {
    pub fn prompt_images(
        &self,
        session: &str,
        text: &str,
        images: &[PromptImage],
        timeout: Duration,
    ) -> Result<(), HostError> {
        self.call(
            "session/prompt",
            json!({"sessionId":session,"text":text,"images":images,"source":"INPUT_SOURCE_USER"}),
            timeout,
        )
        .map(drop)
        .map_err(|e| match &e {
            HostError::Rpc {
                data: Some(data), ..
            } if data["code"] == "adapter.busy" => HostError::Busy,
            _ => e,
        })
    }

    /// After a call answered [`HostError::Exited`]: whether its line was certainly never written, because the node had let the adapter go
    /// first (ADR-0104 O2). `false` when the adapter or its link ended by itself: nobody knows then.
    pub fn never_given(&self) -> bool {
        let p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        p.detached && !p.broke
    }

    /// A request and its answer. Fails with `Exited` if the adapter dies first.
    pub fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, HostError> {
        self.call_inner(method, params, timeout, None)
    }

    fn call_inner(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
        before_write: Option<BeforeWrite>,
    ) -> Result<Value, HostError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = channel();
        let mut line = to_line(&Message::Request {
            id: json!(id),
            method: method.to_string(),
            params,
        });
        line.push('\n');
        {
            // Check admission and enqueue under one lock so the writer cannot miss a send
            // while it closes and drains the queue. The send is nonblocking.
            let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            // ADR-0104 O2: nothing new is sent to an adapter the node is letting go.
            let Some(writer) = self.writer.as_ref().filter(|_| !p.closed && !p.detached) else {
                return Err(HostError::Exited);
            };
            match writer.try_send((id, line)) {
                Ok(()) => {
                    let mut waiter = Waiter::from(tx);
                    waiter.before_write = before_write;
                    p.map.insert(id, waiter);
                }
                Err(TrySendError::Full(_)) => return Err(HostError::Busy),
                Err(TrySendError::Disconnected(_)) => return Err(HostError::Exited),
            }
        }
        let out = match rx.recv_timeout(timeout) {
            Ok(r) => r,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(HostError::Timeout),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(HostError::Exited),
        };
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .map
            .remove(&id);
        out
    }

    pub fn prompt(
        &self,
        session: &str,
        text: &str,
        from_mesh: bool,
        timeout: Duration,
    ) -> Result<(), HostError> {
        self.call(
            "session/prompt",
            json!({"sessionId": session, "text": text,
                   "source": if from_mesh { "INPUT_SOURCE_MESH" } else { "INPUT_SOURCE_USER" }}),
            timeout,
        )
        .map(drop)
    }

    /// A user prompt whose guard runs after older requests finish writing, immediately before this request is sent.
    pub fn prompt_checked(
        &self,
        session: &str,
        text: &str,
        timeout: Duration,
        before_write: impl FnOnce() -> Result<(), agora_protocol::Error> + Send + 'static,
    ) -> Result<(), HostError> {
        self.call_inner(
            "session/prompt",
            json!({"sessionId": session, "text": text, "source": "INPUT_SOURCE_USER"}),
            timeout,
            Some(Box::new(before_write)),
        )
        .map(drop)
    }

    pub fn cancel(&self, session: &str, timeout: Duration) -> Result<(), HostError> {
        self.call("session/cancel", json!({"sessionId": session}), timeout)
            .map(drop)
    }

    /// Delivers a decision the node has already verified (ADR-0020). The adapter never decides for itself.
    pub fn resolve_approval(
        &self,
        session: &str,
        approval_id: &str,
        approved: bool,
        timeout: Duration,
    ) -> Result<(), HostError> {
        self.resolve_approval_scoped(session, approval_id, approved, None, timeout)
    }

    /// ADR-0101: [`Self::resolve_approval`] with the scope the person signed, sent only to an adapter that declared
    /// `approval_scopes` (`None`: the field is left out, as for every adapter before ADR-0101).
    pub fn resolve_approval_scoped(
        &self,
        session: &str,
        approval_id: &str,
        approved: bool,
        scope: Option<agora_protocol::v1::ApprovalScope>,
        timeout: Duration,
    ) -> Result<(), HostError> {
        let mut params =
            json!({"sessionId": session, "approvalId": approval_id, "approved": approved});
        if let Some(scope) = scope {
            params["scope"] = json!(scope_name(scope));
        }
        self.call("approval/resolve", params, timeout).map(drop)
    }

    /// ADR-0058: switches the session to one of the modes or models the adapter reported. The caller checks the adapter declared
    /// [`OptionKind::capability`] first.
    pub fn set_option(
        &self,
        session: &str,
        kind: OptionKind,
        id: &str,
        timeout: Duration,
    ) -> Result<(), HostError> {
        self.call(
            "session/set_option",
            json!({"sessionId": session, "kind": kind.wire(), "id": id}),
            timeout,
        )
        .map(drop)
    }

    /// ADR-0090: sets one of the options the adapter reported in `session/config`. The caller checks the adapter declared the
    /// capability `config`, that the id and value are among what it reported, and the node's skip-permissions policy.
    pub fn set_config(
        &self,
        session: &str,
        config_id: &str,
        value: &str,
        timeout: Duration,
    ) -> Result<(), HostError> {
        self.call(
            "session/set_config",
            json!({"sessionId": session, "configId": config_id, "value": value}),
            timeout,
        )
        .map(drop)
    }
}

/// Reads one line without ever holding more than `MAX_LINE` bytes. `Ok(None)` at end of input; an over-long line
/// comes back as `Ok(Some(None))` after being skipped to its end.
fn read_line_capped<R: BufRead>(r: &mut R) -> io::Result<Option<Option<String>>> {
    let mut buf = Vec::new();
    let mut too_long = false;
    let mut any = false;
    loop {
        let chunk = match r.fill_buf() {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if chunk.is_empty() {
            break;
        }
        any = true;
        let (take, done) = match chunk.iter().position(|b| *b == b'\n') {
            Some(i) => (i + 1, true),
            None => (chunk.len(), false),
        };
        if !too_long {
            let content_len = take - usize::from(done);
            if buf.len() + content_len > MAX_LINE {
                too_long = true;
                buf.clear();
            } else {
                buf.extend_from_slice(&chunk[..content_len]);
            }
        }
        r.consume(take);
        if done {
            break;
        }
    }
    if !any {
        return Ok(None);
    }
    if too_long {
        return Ok(Some(None));
    }
    Ok(Some(
        String::from_utf8(buf)
            .ok()
            .map(|line| line.trim_end().to_string()),
    ))
}

fn s(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// proto3 JSON writes 64-bit integers as strings; accept either.
fn u(v: &Value, key: &str) -> u64 {
    match v.get(key) {
        Some(Value::String(x)) => x.parse().unwrap_or(0),
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        _ => 0,
    }
}

/// ADR-0101: `ApprovalRequestParams.scopes` as proto3 JSON (enum names or numbers). UNSPECIFIED and unknown values are dropped, and
/// each scope is kept once.
fn approval_scopes(v: Option<&Value>) -> Vec<agora_protocol::v1::ApprovalScope> {
    use agora_protocol::v1::ApprovalScope;
    let mut out = Vec::new();
    for x in v.and_then(Value::as_array).into_iter().flatten() {
        let scope = match x {
            Value::String(n) => ApprovalScope::from_str_name(n),
            Value::Number(n) => n
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .and_then(|n| ApprovalScope::try_from(n).ok()),
            _ => None,
        };
        if let Some(scope) = scope.filter(|s| *s != ApprovalScope::Unspecified) {
            if !out.contains(&scope) {
                out.push(scope);
            }
        }
    }
    out
}

/// The proto3 JSON name of a scope for `approval/resolve`.
fn scope_name(scope: agora_protocol::v1::ApprovalScope) -> &'static str {
    scope.as_str_name()
}

/// An `AgentState` as proto3 JSON: the enum name or its number. Anything else is `Unknown`.
fn agent_state(v: Option<&Value>) -> AgentState {
    match v {
        Some(Value::String(n)) => match n.as_str() {
            "AGENT_STATE_WORKING" => AgentState::Working,
            "AGENT_STATE_BLOCKED" => AgentState::Blocked,
            "AGENT_STATE_IDLE" => AgentState::Idle,
            "AGENT_STATE_DONE" => AgentState::Done,
            _ => AgentState::Unknown,
        },
        Some(Value::Number(n)) => match n.as_u64() {
            Some(1) => AgentState::Working,
            Some(2) => AgentState::Blocked,
            Some(3) => AgentState::Idle,
            Some(4) => AgentState::Done,
            _ => AgentState::Unknown,
        },
        _ => AgentState::Unknown,
    }
}

fn options(v: Option<&Value>) -> Vec<SessionOption> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter(|o| o.is_object())
                .map(|o| SessionOption {
                    id: s(o, "id"),
                    name: s(o, "name"),
                    description: s(o, "description"),
                    skips_permissions: o
                        .get("skipsPermissions")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// ADR-0111: the item's `cuts` entries that name a string the item keeps and a place in it, and how many entries were ignored. At most
/// [`MAX_ITEM_CUTS`] entries are read; each one that does not hold is ignored on its own, never the item.
fn reported_cuts(p: &Value, item: &ChatItem) -> (Vec<ReportedCut>, usize) {
    let list = match p.get("cuts") {
        None | Some(Value::Null) => return (Vec::new(), 0),
        Some(Value::Array(a)) => a,
        Some(_) => return (Vec::new(), 1),
    };
    let mut cuts = Vec::new();
    let mut ignored = list.len().saturating_sub(MAX_ITEM_CUTS);
    for c in list.iter().take(MAX_ITEM_CUTS) {
        match reported_cut(p, item, c) {
            Some(c) => cuts.push(c),
            None => ignored += 1,
        }
    }
    kept_indices(p, item, &mut cuts);
    (cuts, ignored)
}

/// Which elements of a list an item keeps.
type Keeps = fn(&Value) -> bool;

/// ADR-0111: the list of an item whose elements a cut may name by index (`/toolCall/locations`, `/plan/entries`, `/plan/steps`), and
/// which of its elements the item keeps.
fn indexed_list(item: &ChatItem) -> Option<(&'static str, Keeps)> {
    match item {
        ChatItem::Tool(_) => Some(("/toolCall/locations", |l| {
            l.get("path").is_some_and(Value::is_string)
        })),
        ChatItem::PlanSteps(_) => Some(("/plan/entries", Value::is_object)),
        ChatItem::Plan(_) => Some(("/plan/steps", Value::is_string)),
        _ => None,
    }
}

/// ADR-0111: each index in `cuts` (as sent, of an element the item keeps: its pointer named a string there) made the index among the
/// elements the item keeps, in one pass over the list up to the last index named, however many cuts name one.
fn kept_indices(p: &Value, item: &ChatItem, cuts: &mut [ReportedCut]) {
    let index = |c: &ReportedCut| match c.field {
        CutField::Path(n) | CutField::Step(n) => Some(n),
        _ => None,
    };
    let mut sent: Vec<usize> = cuts.iter().filter_map(index).collect();
    let Some((list, keeps)) = indexed_list(item).filter(|_| !sent.is_empty()) else {
        return;
    };
    sent.sort_unstable();
    sent.dedup();
    let mut kept = Vec::with_capacity(sent.len());
    let mut before = 0;
    for (i, v) in p
        .pointer(list)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        if kept.len() == sent.len() {
            break;
        }
        while kept.len() < sent.len() && sent[kept.len()] <= i {
            kept.push(before);
        }
        if keeps(v) {
            before += 1;
        }
    }
    for c in cuts.iter_mut() {
        if let CutField::Path(n) | CutField::Step(n) = &mut c.field {
            if let Ok(j) = sent.binary_search(n) {
                // Every index named was checked against the list, so each is found; one that is not stays as sent.
                if let Some(&k) = kept.get(j) {
                    *n = k;
                }
            }
        }
    }
}

/// ADR-0111: one `cuts` entry `{field, at}`, when `field` points at a string of the item this host reads and `at` is a character
/// boundary in it (its end included).
fn reported_cut(p: &Value, item: &ChatItem, c: &Value) -> Option<ReportedCut> {
    let pointer = c.get("field")?.as_str()?;
    // A JSON number, or a decimal string as proto3 JSON writes a 64-bit integer.
    let at = match c.get("at")? {
        Value::Number(n) => n.as_u64()?,
        Value::String(x) => x.parse().ok()?,
        _ => return None,
    };
    let at = usize::try_from(at).ok()?;
    let target = p.pointer(pointer)?.as_str()?;
    if !target.is_char_boundary(at) {
        return None;
    }
    let field = cut_field(p, item, pointer)?;
    Some(ReportedCut { field, at })
}

/// ADR-0111: which string of `item` a JSON pointer into its params names, or `None` for one the host does not read into that item.
fn cut_field(p: &Value, item: &ChatItem, pointer: &str) -> Option<CutField> {
    let tokens: Vec<String> = pointer
        .strip_prefix('/')?
        .split('/')
        .map(|t| t.replace("~1", "/").replace("~0", "~"))
        .collect();
    let tokens: Vec<&str> = tokens.iter().map(String::as_str).collect();
    // An array index as a JSON pointer writes it (no sign, no leading zero), of an element the item keeps (`kept_indices` makes it
    // the index among those).
    let index = |list: &str, i: &str| -> Option<usize> {
        let n: usize = i.parse().ok().filter(|n: &usize| n.to_string() == i)?;
        let (_, keeps) = indexed_list(item)?;
        keeps(p.pointer(list)?.as_array()?.get(n)?).then_some(n)
    };
    Some(match (item, tokens.as_slice()) {
        (ChatItem::Text(_), ["text", "text"])
        | (ChatItem::Thought(_), ["thought", "text"])
        | (ChatItem::Diff { .. }, ["diff", "unifiedDiff"]) => CutField::Text,
        (ChatItem::Tool(_) | ChatItem::ToolCall { .. }, ["toolCall", "tool"]) => CutField::Tool,
        (ChatItem::Tool(_) | ChatItem::ToolCall { .. }, ["toolCall", "argumentsJson"]) => {
            CutField::Arguments
        }
        (ChatItem::Tool(_), ["toolCall", "output"]) => CutField::Output,
        (ChatItem::Tool(_), ["toolCall", "locations", i, "path"]) => {
            CutField::Path(index("/toolCall/locations", i)?)
        }
        (ChatItem::PlanSteps(_), ["plan", "entries", i, "text"]) => {
            CutField::Step(index("/plan/entries", i)?)
        }
        (ChatItem::Plan(_), ["plan", "steps", i]) => CutField::Step(index("/plan/steps", i)?),
        (ChatItem::Diff { .. }, ["diff", "path"]) => CutField::DiffPath,
        (ChatItem::Notice { .. }, ["notice", "params", key]) => CutField::Param((*key).to_string()),
        _ => return None,
    })
}

/// Notification → event. `None` for methods this host does not know: adapters must be free to send more than the
/// node understands (forward compatibility), so that is not an error.
pub(crate) fn to_event(method: &str, p: &Value) -> Option<AdapterEvent> {
    Some(match method {
        "state/update" => AdapterEvent::State {
            session_id: s(p, "sessionId"),
            state: agent_state(p.get("state")),
            message: s(p, "message"),
        },
        "chat/append" => {
            let item = if let Some(t) = p.get("text") {
                ChatItem::Text(s(t, "text"))
            } else if let Some(t) = p.get("thought") {
                ChatItem::Thought(s(t, "text"))
            } else if let Some(t) = p.get("toolCall") {
                match t.get("callId").and_then(Value::as_str) {
                    // ADR-0090: a call with an id is one entry the node updates in place.
                    Some(call_id) if !call_id.is_empty() => {
                        let opt = |k: &str| t.get(k).and_then(Value::as_str).map(str::to_string);
                        ChatItem::Tool(ToolItem {
                            call_id: call_id.to_string(),
                            tool: opt("tool"),
                            arguments_json: opt("argumentsJson"),
                            kind: s(t, "kind"),
                            status: s(t, "status"),
                            locations: t.get("locations").and_then(Value::as_array).map(|a| {
                                a.iter()
                                    .filter_map(|l| {
                                        Some((
                                            l.get("path")?.as_str()?.to_string(),
                                            u32::try_from(u(l, "line")).unwrap_or(0),
                                        ))
                                    })
                                    .collect()
                            }),
                            output: opt("output"),
                        })
                    }
                    _ => ChatItem::ToolCall {
                        tool: s(t, "tool"),
                        arguments_json: s(t, "argumentsJson"),
                    },
                }
            } else if let Some(entries) = p.pointer("/plan/entries").and_then(Value::as_array) {
                ChatItem::PlanSteps(
                    entries
                        .iter()
                        .filter(|e| e.is_object())
                        .map(|e| PlanItem {
                            text: s(e, "text"),
                            status: s(e, "status"),
                            priority: s(e, "priority"),
                        })
                        .collect(),
                )
            } else if let Some(t) = p.get("plan") {
                ChatItem::Plan(
                    t.get("steps")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default(),
                )
            } else if let Some(t) = p.get("diff") {
                ChatItem::Diff {
                    path: s(t, "path"),
                    unified_diff: s(t, "unifiedDiff"),
                }
            } else {
                let t = p.get("notice")?;
                ChatItem::Notice {
                    code: s(t, "code"),
                    params: t
                        .get("params")
                        .and_then(Value::as_object)
                        .map(|m| {
                            m.iter()
                                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                                .collect()
                        })
                        .unwrap_or_default(),
                }
            };
            let (cuts, cuts_ignored) = reported_cuts(p, &item);
            AdapterEvent::Chat {
                session_id: s(p, "sessionId"),
                item,
                cuts,
                cuts_ignored,
            }
        }
        "approval/request" => AdapterEvent::ApprovalRequest {
            session_id: s(p, "sessionId"),
            approval_id: s(p, "approvalId"),
            action: s(p, "action"),
            detail: s(p, "detail"),
            scopes: approval_scopes(p.get("scopes")),
            always_label: s(p, "alwaysLabel"),
            always_option_id: s(p, "alwaysOptionId"),
        },
        "usage/report" => AdapterEvent::Usage {
            session_id: s(p, "sessionId"),
            model: s(p, "model"),
            input_tokens: u(p, "inputTokens"),
            output_tokens: u(p, "outputTokens"),
            cost_micros: p.get("costMicros").map(|_| u(p, "costMicros")),
            currency: s(p, "currency"),
            context_tokens: u(p, "contextTokens"),
            context_window: u(p, "contextWindow"),
        },
        "session/options" => AdapterEvent::Options {
            session_id: s(p, "sessionId"),
            options: SessionOptions {
                modes: options(p.get("modes")),
                models: options(p.get("models")),
                current_mode: s(p, "currentMode"),
                current_model: s(p, "currentModel"),
            },
        },
        "session/config" => AdapterEvent::Config {
            session_id: s(p, "sessionId"),
            options: p
                .get("options")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter(|o| o.is_object())
                        .map(|o| ConfigOption {
                            id: s(o, "id"),
                            name: s(o, "name"),
                            description: s(o, "description"),
                            category: s(o, "category"),
                            boolean: s(o, "type") == "boolean",
                            current: s(o, "current"),
                            choices: options(o.get("choices")),
                            skips_permissions: o
                                .get("skipsPermissions")
                                .and_then(Value::as_bool)
                                .unwrap_or(false),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        },
        "session/commands" => AdapterEvent::Commands {
            session_id: s(p, "sessionId"),
            commands: p
                .get("commands")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter(|c| c.is_object())
                        .map(|c| AdapterCommand {
                            name: s(c, "name"),
                            description: s(c, "description"),
                            input_hint: s(c, "inputHint"),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        },
        "session/reported" => AdapterEvent::SessionReported {
            session_id: s(p, "sessionId"),
            native_session_id: s(p, "nativeSessionId"),
        },
        "log" => AdapterEvent::Log {
            level: s(p, "level"),
            message: s(p, "message"),
        },
        "auth/required" => AdapterEvent::AuthRequired {
            methods: auth_methods(p.get("methods")),
        },
        _ => return None,
    })
}

/// t-606: one sign-in method of `auth/required`, as the bridge passed it (`AuthMethod` in adapter.proto). Bounded here: a method with a
/// field over its bound is dropped whole, never cut, since the node may run it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthMethod {
    pub id: String,
    pub name: String,
    pub description: String,
    pub terminal: bool,
    pub args: Vec<String>,
    /// `(name, value)`; the values stay on the node.
    pub env: Vec<(String, String)>,
}

/// The most methods taken from one `auth/required`, and each field's bound.
pub const AUTH_METHODS_MAX: usize = 8;
const AUTH_ID_MAX: usize = 64;
const AUTH_NAME_MAX: usize = 60;
const AUTH_DESCRIPTION_MAX: usize = 200;
const AUTH_ARGS_MAX: usize = 8;
const AUTH_ARG_MAX: usize = 100;
const AUTH_ENV_MAX: usize = 8;
const AUTH_ENV_NAME_MAX: usize = 64;
const AUTH_ENV_VALUE_MAX: usize = 1024;

fn auth_methods(list: Option<&Value>) -> Vec<AuthMethod> {
    let within = |v: Option<&Value>, max: usize| -> Option<String> {
        match v {
            None | Some(Value::Null) => Some(String::new()),
            Some(v) => v.as_str().filter(|t| t.len() <= max).map(str::to_string),
        }
    };
    list.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let args = match m.get("args") {
                None | Some(Value::Null) => Vec::new(),
                Some(v) => {
                    let a = v.as_array()?;
                    (a.len() <= AUTH_ARGS_MAX).then_some(())?;
                    a.iter()
                        .map(|x| within(Some(x), AUTH_ARG_MAX))
                        .collect::<Option<Vec<_>>>()?
                }
            };
            let env = match m.get("env") {
                None | Some(Value::Null) => Vec::new(),
                Some(v) => {
                    let o = v.as_object()?;
                    (o.len() <= AUTH_ENV_MAX).then_some(())?;
                    o.iter()
                        .map(|(k, v)| {
                            let v = v.as_str()?;
                            (k.len() <= AUTH_ENV_NAME_MAX && v.len() <= AUTH_ENV_VALUE_MAX)
                                .then(|| (k.clone(), v.to_string()))
                        })
                        .collect::<Option<Vec<_>>>()?
                }
            };
            Some(AuthMethod {
                id: within(m.get("id"), AUTH_ID_MAX).filter(|i| !i.is_empty())?,
                name: within(m.get("name"), AUTH_NAME_MAX).filter(|n| !n.is_empty())?,
                description: within(m.get("description"), AUTH_DESCRIPTION_MAX)?,
                terminal: m.get("type").and_then(Value::as_str) == Some("terminal"),
                args,
                env,
            })
        })
        .take(AUTH_METHODS_MAX)
        .collect()
}

/// Whether an environment variable is passed on to an adapter: `PATH`, the user's home and standard folders, the language and
/// terminal settings and the Windows system folders, never anything that can hold a secret (API keys, tokens, `SSH_AUTH_SOCK`) and never a temporary or runtime folder (a confined
/// agent must not be pointed at the node's own temp folder or at the folder with the node's sockets).
///
/// Public for the node's jobs only (ADR-0197: an adapter agent's job starts from the same clean environment as the adapter).
#[doc(hidden)]
pub fn inheritable(name: &str, confined: bool) -> bool {
    const NAMES: &[&str] = &[
        "PATH",
        "PATHEXT",
        "HOME",
        "USER",
        "LOGNAME",
        "SHELL",
        "LANG",
        "LANGUAGE",
        "TERM",
        "TZ",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
        "USERPROFILE",
        "USERNAME",
        "USERDOMAIN",
        "APPDATA",
        "LOCALAPPDATA",
        "PROGRAMDATA",
        "HOMEDRIVE",
        "HOMEPATH",
        "SYSTEMROOT",
        "SYSTEMDRIVE",
        "WINDIR",
        "COMSPEC",
        "COMPUTERNAME",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "PROGRAMW6432",
        "COMMONPROGRAMFILES",
        "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE",
        "OS",
    ];
    let upper = name.to_ascii_uppercase();
    // The temporary folder: an agent that is not confined keeps the user's (without it Windows puts temp files in the profile
    // root); a confined one gets its own private one from the node.
    if !confined && matches!(upper.as_str(), "TMPDIR" | "TEMP" | "TMP") {
        return true;
    }
    NAMES.contains(&upper.as_str()) || upper.starts_with("LC_")
}

impl Adapter {
    /// The adapter process's id (the agent it hosts runs below it).
    pub fn pid(&self) -> u32 {
        match &self.proc {
            Proc::Child(c, _) => c.id(),
            Proc::Held { pid, .. } => *pid,
        }
    }

    /// #902: how the process ended, once its output has: its exit code, or on Unix the signal that ended it. Returns within `wait`
    /// (it is asked under the node's supervisor lock); `None` when it has not ended by then or its status is not known.
    ///
    /// A process the holder runs is never asked about over the holder link here (a list with its own reply timeout, a release, the
    /// link's lock could take far longer than `wait`): the status is the one the output's reader already heard from the holder with
    /// the output, or unknown. Reading it changes nothing for the end of this value (a later drop kills and collects as before).
    pub fn exit_status(&mut self, wait: Duration) -> Option<agora_platform::ExitStatus> {
        let end = std::time::Instant::now().checked_add(wait);
        match &mut self.proc {
            // t-5326: once the adapter has ended, what is left of its tree (its job on Windows, its process group on Unix, before it
            // is collected) ends with it.
            Proc::Child(c, tree) => loop {
                let read = agora_platform::try_wait_tree(c, tree).map(|s| {
                    s.map(|s| agora_platform::ExitStatus {
                        code: s.code(),
                        signal: agora_platform::exit_signal(&s),
                    })
                });
                match read {
                    Ok(Some(status)) => return Some(status),
                    Ok(None) if end.is_none_or(|e| std::time::Instant::now() < e) => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    _ => return None,
                }
            },
            Proc::Held { exit, .. } => exit.lock().ok().and_then(|s| *s),
        }
    }

    /// ADR-0093: whether the process is the holder's.
    pub fn is_held(&self) -> bool {
        matches!(self.proc, Proc::Held { .. })
    }

    /// ADR-0093: bytes the holder dropped from the adapter's output since this was last asked (it kept only the newest 1 MiB while no
    /// node read it). Always 0 for a process the node runs itself.
    pub fn take_dropped(&self) -> u64 {
        match &self.proc {
            Proc::Held { dropped, ready, .. } if ready.load(Ordering::Acquire) => {
                dropped.swap(0, Ordering::AcqRel)
            }
            Proc::Held { .. } => 0,
            Proc::Child(..) => 0,
        }
    }

    /// ADR-0093: lets go of a process the holder runs: it keeps running, for the next node. The node stops reading and writing
    /// (what it had asked for and not yet had is the holder's to keep). `false` for a process the node runs itself, which is left as
    /// it was (it ends with this value, as before). The reader is waited for at most [`DETACH_WAIT`] ([`Self::let_go`] and
    /// [`Self::reader_ended_by`]); what it read before it ended stays to be taken with [`Self::poll`].
    pub fn detach(&mut self) -> bool {
        if !self.let_go() {
            return false;
        }
        self.reader_ended_by(std::time::Instant::now() + DETACH_WAIT);
        true
    }

    /// ADR-0104 O2: the first half of [`Self::detach`], so that a node letting go of many adapters waits for all their readers within one
    /// time: the reader is told to stop and nothing more is written. It still hands over the lines it already had from the holder
    /// (which the holder counts as given), then ends; their events stay to be taken with [`Self::poll`]. `false` for a process the
    /// node runs itself, which is left as it was.
    pub fn let_go(&mut self) -> bool {
        let Proc::Held { stop, detached, .. } = &mut self.proc else {
            return false;
        };
        *detached = true;
        // Before the reader stops: the end of output it then reaches is this let-go, not the adapter's (the waiting calls are
        // answered `Detached`).
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .detached = true;
        // t-570: what the reader still hands over is what the holder already counts as given; it is taken without waiting for room.
        self.events.unbound();
        stop.store(true, Ordering::Release);
        self.writer = None;
        true
    }

    /// ADR-0104 O2: waits until `until` at most for the reader to end. `true` when it ended (or there was none). A reader still
    /// running then (a holder that does not answer: a read waits up to the link's frame time) is left to end on its own, never
    /// waited for again: a hung read must not keep a node from stopping.
    pub fn reader_ended_by(&mut self, until: std::time::Instant) -> bool {
        let Some(t) = self.reader.take() else {
            return true;
        };
        while !t.is_finished() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        if t.is_finished() {
            let _ = t.join();
            true
        } else {
            false
        }
    }

    /// ADR-0104 O2: how many events the reader has handed over so far (taken or not), so that a test can tell a line was read.
    pub fn events_read(&self) -> usize {
        self.read.load(Ordering::Acquire)
    }

    /// #1150: how many lines the writer has written to the adapter's input so far (for a process the holder runs: that the holder took),
    /// so that a test that knows which line comes next can tell it was given (a let-go then answers it [`HostError::Detached`], never
    /// [`HostError::Exited`]). Every line counts, the start's included.
    pub fn lines_written(&self) -> usize {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .written
    }

    /// ADR-0093: an adapter whose process the holder runs, over the link the node has to it. `replay` are events the node rebuilt from
    /// what the holder kept (a request still waiting for the person); they come first, before anything the process says from now.
    pub fn attach_held(io: HeldIo, replay: Vec<AdapterEvent>) -> io::Result<Self> {
        let events = Arc::new(EventQueue::default());
        for e in replay {
            events.push_now(e);
        }
        let tx = Arc::clone(&events);
        let mut adapter = Self {
            proc: Proc::Held {
                pid: io.pid,
                control: io.control,
                stop: Arc::clone(&io.stop),
                detached: false,
                dropped: io.dropped,
                ready: io.ready,
                exit: io.exit,
            },
            writer: None,
            pending: Arc::default(),
            events,
            next_id: Arc::new(AtomicU64::new(held_id_base())),
            ignored: Arc::new(AtomicUsize::new(0)),
            read: Arc::new(AtomicUsize::new(0)),
            reader: None,
        };
        let (writer, lines) = sync_channel(WRITE_QUEUE);
        let pending = Arc::clone(&adapter.pending);
        let input = io.input;
        std::thread::Builder::new()
            .name("agora-adapter-write".into())
            .spawn(move || write_loop(input, &lines, &pending))?;
        adapter.writer = Some(writer);
        let (pending, ignored, read, output) = (
            Arc::clone(&adapter.pending),
            Arc::clone(&adapter.ignored),
            Arc::clone(&adapter.read),
            io.output,
        );
        adapter.reader = Some(
            std::thread::Builder::new()
                .name("agora-adapter-read".into())
                .spawn(move || read_loop(output, &pending, &ignored, &read, &tx))?,
        );
        Ok(adapter)
    }

    /// ADR-0093: the complete environment [`Self::spawn`] gives the process (the node's `inheritable` variables plus the config's), as
    /// text, for a holder that passes on nothing of its own. `None` when a variable is not UTF-8: the link carries text, so the node
    /// then runs the adapter itself, never with a smaller environment.
    pub fn held_env(cfg: &AdapterConfig) -> Option<Vec<(String, String)>> {
        let mut env: Vec<(String, String)> = Vec::new();
        for (name, value) in std::env::vars_os() {
            if name
                .to_str()
                .is_some_and(|n| inheritable(n, cfg.sandbox.is_some()))
            {
                env.push((name.into_string().ok()?, value.into_string().ok()?));
            }
        }
        for (k, v) in &cfg.env {
            env.retain(|(n, _)| n != k);
            env.push((k.clone(), v.clone()));
        }
        Some(env)
    }

    pub fn spawn(cfg: &AdapterConfig) -> io::Result<Self> {
        let child = agora_platform::start_piped_tree(&Self::piped_start(cfg))?;
        Self::attach_owned(child)
    }

    /// ADR-0160 Amendment A (t-6584 step 6): [`Self::spawn`] of a confined adapter, asking `ask` (the node's holder link) to run its
    /// start step first, with the same start. `Held(pid)`: the holder runs it, and the node checks it, keeps it and attaches it held
    /// ([`Self::attach_held`]); `Here`: the holder could not (`NotHere`), so it was started here, exactly as [`Self::spawn`] starts it.
    /// `Unsupported` with `ask` never called where there is no such start (not Linux, the node does not start through the step, or
    /// `cfg` is not confined): the caller starts it with [`Self::spawn`].
    pub fn spawn_through_holder(
        cfg: &AdapterConfig,
        ask: &mut dyn FnMut(
            &[&agora_platform::TerminalHandle],
        ) -> io::Result<agora_platform::HeldSpawn>,
    ) -> io::Result<ConfinedSpawn> {
        match agora_platform::start_piped_through_holder(&Self::piped_start(cfg), ask)? {
            agora_platform::PipedConfinedStart::Held { pid } => Ok(ConfinedSpawn::Held(pid)),
            // Already started, by the node: the same owned attach and the same cleanup of its tree as `spawn`, never a second start.
            agora_platform::PipedConfinedStart::Here(child, tree) => {
                Self::attach_owned((child, tree)).map(ConfinedSpawn::Here)
            }
        }
    }

    /// The one place an adapter's start is made, for [`Self::spawn`] and [`Self::spawn_through_holder`].
    fn piped_start(cfg: &AdapterConfig) -> agora_platform::PipedStart {
        // A Windows `.cmd` shim (`npx`) is started by its full path; any other name, and every name elsewhere, is unchanged.
        let child_path = cfg
            .env
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
            .map(|(_, v)| std::ffi::OsStr::new(v.as_str()));
        let program = cfg.program.to_str().map_or_else(
            || cfg.program.clone(),
            |p| agora_platform::program_path(p, child_path),
        );
        // An adapter starts with a clean environment plus what the node chose: it never inherits the node's
        // secrets by accident. PATH and the variables that say where the user's own folders are (`inheritable`) are kept, so
        // the agent it wraps finds its own configuration and login the way it does when the user starts it.
        let mut env: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os()
            .filter(|(name, _)| {
                name.to_str()
                    .is_some_and(|n| inheritable(n, cfg.sandbox.is_some()))
            })
            .collect();
        env.extend(cfg.env.iter().map(|(k, v)| (k.into(), v.into())));
        // Confined (ADR-0047) or not, with its own pipes, the node's stderr (its diagnostics for whoever runs the node, not parsed),
        // only its standard streams (#1011) and no console window; on Linux through the node's start step once the node uses it
        // (ADR-0160 step 4), so the node forks nothing for it.
        agora_platform::PipedStart {
            program,
            args: cfg.args.iter().map(Into::into).collect(),
            env,
            cwd: cfg.cwd.clone(),
            sandbox: cfg.sandbox.clone(),
            pass: None,
            pipe_stderr: false,
            end_with_parent: false,
            background: false,
            scope: None,
            memory_max: None,
        }
    }

    /// An adapter process the node started itself, with its tree, attached with its own reader.
    fn attach_owned(child: (Child, agora_platform::ChildTree)) -> io::Result<Self> {
        Self::attach_child(child, |stdout, pending, ignored, read, tx| {
            std::thread::Builder::new()
                .name("agora-adapter-read".into())
                .spawn(move || read_loop(stdout, &pending, &ignored, &read, &tx))
        })
    }

    fn attach_child(
        (child, tree): (Child, agora_platform::ChildTree),
        start_reader: impl FnOnce(
            ChildStdout,
            Pending,
            Arc<AtomicUsize>,
            Arc<AtomicUsize>,
            Arc<EventQueue>,
        ) -> io::Result<std::thread::JoinHandle<()>>,
    ) -> io::Result<Self> {
        // Its session is started next; until that is answered, nothing waits for room (see `Queued::starting`).
        let events = Arc::new(EventQueue::starting());
        let tx = Arc::clone(&events);
        // Own the child before starting workers so early errors use the same cleanup as a normal drop.
        let mut adapter = Self {
            proc: Proc::Child(child, tree),
            writer: None,
            pending: Arc::default(),
            events,
            next_id: Arc::new(AtomicU64::new(1)),
            ignored: Arc::new(AtomicUsize::new(0)),
            read: Arc::new(AtomicUsize::new(0)),
            reader: None,
        };
        let Proc::Child(child, _) = &mut adapter.proc else {
            return Err(io::Error::other("adapter pipes missing"));
        };
        let (stdin, stdout) = child
            .stdin
            .take()
            .zip(child.stdout.take())
            .ok_or_else(|| io::Error::other("adapter pipes missing"))?;
        let (writer, lines) = sync_channel(WRITE_QUEUE);
        let pending = Arc::clone(&adapter.pending);
        std::thread::Builder::new()
            .name("agora-adapter-write".into())
            .spawn(move || write_loop(stdin, &lines, &pending))?;
        adapter.writer = Some(writer);
        adapter.reader = Some(start_reader(
            stdout,
            Arc::clone(&adapter.pending),
            Arc::clone(&adapter.ignored),
            Arc::clone(&adapter.read),
            tx,
        )?);
        Ok(adapter)
    }

    /// A request and its answer. Fails with `Exited` if the adapter dies first.
    pub fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, HostError> {
        self.caller().call(method, params, timeout)
    }

    /// A handle that makes requests without borrowing the adapter: the node takes one under its supervisor lock, lets the lock go,
    /// and only then waits for the answer, so an adapter that does not answer never stalls anything but its own caller.
    pub fn caller(&self) -> Caller {
        Caller {
            writer: self.writer.clone(),
            pending: Arc::clone(&self.pending),
            next_id: Arc::clone(&self.next_id),
        }
    }

    pub fn initialize(
        &self,
        node_capabilities: &[&str],
        locale: &str,
        timeout: Duration,
    ) -> Result<Initialized, HostError> {
        let r = self.call(
            "initialize",
            json!({"protocolGeneration": 1, "nodeCapabilities": node_capabilities, "locale": locale}),
            timeout,
        )?;
        if !r.is_object() {
            return Err(HostError::BadResponse("initialize result"));
        }
        Ok(Initialized {
            adapter_name: s(&r, "adapterName"),
            version: s(&r, "version"),
            agent_kind: s(&r, "agentKind"),
            capabilities: r
                .get("capabilities")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    /// Starts a session; returns its id.
    pub fn start_session(
        &self,
        project_root: &str,
        worktree: &str,
        resume_session_id: Option<&str>,
        timeout: Duration,
    ) -> Result<String, HostError> {
        self.start_session_with(project_root, worktree, resume_session_id, &[], timeout)
    }

    /// Starts a session and hands the agent `mcp_servers` (`SessionStartParams.mcp_servers`: the node passes the agent's own mesh
    /// server there); returns its id.
    pub fn start_session_with(
        &self,
        project_root: &str,
        worktree: &str,
        resume_session_id: Option<&str>,
        mcp_servers: &[McpServer],
        timeout: Duration,
    ) -> Result<String, HostError> {
        let mut params = json!({"projectRoot": project_root, "worktree": worktree});
        if !mcp_servers.is_empty() {
            params["mcpServers"] = mcp_servers
                .iter()
                .map(|m| json!({"name": m.name, "command": m.command, "args": m.args}))
                .collect();
        }
        if let Some(r) = resume_session_id {
            params["resumeSessionId"] = json!(r);
        }
        let r = self.call("session/start", params, timeout);
        // t-570: answered (or not) and taken: the queue's bound holds from now.
        self.events.started();
        let r = r?;
        let id = s(&r, "sessionId");
        if id.is_empty() {
            return Err(HostError::BadResponse("session/start without sessionId"));
        }
        Ok(id)
    }

    pub fn prompt(
        &self,
        session: &str,
        text: &str,
        from_mesh: bool,
        timeout: Duration,
    ) -> Result<(), HostError> {
        self.caller().prompt(session, text, from_mesh, timeout)
    }

    pub fn cancel(&self, session: &str, timeout: Duration) -> Result<(), HostError> {
        self.caller().cancel(session, timeout)
    }

    /// Delivers a decision the node has already verified (ADR-0020). The adapter never decides for itself.
    pub fn resolve_approval(
        &self,
        session: &str,
        approval_id: &str,
        approved: bool,
        timeout: Duration,
    ) -> Result<(), HostError> {
        self.caller()
            .resolve_approval(session, approval_id, approved, timeout)
    }

    /// ADR-0101: [`Caller::resolve_approval_scoped`].
    pub fn resolve_approval_scoped(
        &self,
        session: &str,
        approval_id: &str,
        approved: bool,
        scope: Option<agora_protocol::v1::ApprovalScope>,
        timeout: Duration,
    ) -> Result<(), HostError> {
        self.caller()
            .resolve_approval_scoped(session, approval_id, approved, scope, timeout)
    }

    /// ADR-0058: switches the session to one of the modes or models the adapter reported. The caller checks the adapter declared
    /// [`OptionKind::capability`] first.
    pub fn set_option(
        &self,
        session: &str,
        kind: OptionKind,
        id: &str,
        timeout: Duration,
    ) -> Result<(), HostError> {
        self.caller().set_option(session, kind, id, timeout)
    }

    /// ADR-0090: sets one of the options the adapter reported in `session/config`. The caller checks the adapter declared the
    /// capability `config`, that the id and value are among what it reported, and the node's skip-permissions policy.
    pub fn set_config(
        &self,
        session: &str,
        config_id: &str,
        value: &str,
        timeout: Duration,
    ) -> Result<(), HostError> {
        self.caller().set_config(session, config_id, value, timeout)
    }

    pub fn stop_session(
        &self,
        session: &str,
        reason: &str,
        timeout: Duration,
    ) -> Result<(), HostError> {
        self.call(
            "session/stop",
            json!({"sessionId": session, "reason": reason}),
            timeout,
        )
        .map(drop)
    }

    /// Registers a callback invoked (outside the queue lock) whenever an event is queued.
    /// If events are already waiting when registered, invokes `f` immediately once.
    pub fn set_on_event(&self, f: Arc<dyn Fn() + Send + Sync>) {
        if self.events.on_event.set(Arc::clone(&f)).is_ok() {
            let has_items = !self.events.lock().items.is_empty();
            if has_items {
                f();
            }
        }
    }

    /// Everything the adapter said since the last call, oldest first. Never blocks. After [`Self::detach`] or [`Self::let_go`], the end
    /// of the output that the node's own stop caused is not an `Exited`: the process runs on in the holder. A real end read just before
    /// the let-go is dropped too (a stopping node would only schedule a restart it never makes): the holder still has the ended process,
    /// so the next node does not take it up, the holder lets it go, and the agent is offered for Resume (#1119 item 5, tested in
    /// `hold_node_pipes`).
    pub fn poll(&self) -> Vec<AdapterEvent> {
        let detached = matches!(self.proc, Proc::Held { detached: true, .. });
        self.events
            .take_all()
            .into_iter()
            .filter(|e| !(detached && *e == AdapterEvent::Exited))
            .collect()
    }

    /// Waits up to `timeout` for the next event.
    pub fn next_event(&self, timeout: Duration) -> Option<AdapterEvent> {
        self.events.next(timeout)
    }

    /// Lines the adapter sent that were not valid protocol (bad JSON, bad envelope, too long) and were ignored.
    pub fn ignored_lines(&self) -> usize {
        self.ignored.load(Ordering::Relaxed)
    }

    /// Asks the adapter to shut down, then makes sure it is gone.
    pub fn shutdown(mut self, grace: Duration) {
        // Nobody takes events from an adapter being shut down: a reader waiting for room in a full queue would never reach the reply
        // to `shutdown`, and the call would wait out its whole grace (F2738). The reader goes on reading, so the reply still comes, and
        // what it reads meanwhile is dropped.
        self.events.discard();
        let _ = self.call("shutdown", Value::Null, grace);
        self.kill_and_reap();
    }

    fn kill_and_reap(&mut self) {
        // t-570: nobody takes events any more (both callers end the adapter), so a reader waiting for room ends, and the join below of
        // a held one's reader returns.
        self.events.release();
        // Closing stdin lets a well-behaved adapter finish; kill covers the rest. The writer ends once its queue is closed
        // and its pipe is gone; it is not waited for (a descendant still holding the pipe must not hang the caller).
        self.writer = None;
        match &mut self.proc {
            // t-5326: the adapter's whole tree (its job on Windows, its process group on Unix), what it started included, wherever its
            // parent is now.
            Proc::Child(child, tree) => agora_platform::kill_tree(child, tree),
            Proc::Held {
                control,
                stop,
                detached,
                ..
            } => {
                if !*detached {
                    // Ended in the holder, and collected there (so it forgets the agent and can end with its last).
                    let _ = control.signal(agora_platform::HeldSignal::Kill);
                    let end = std::time::Instant::now() + Duration::from_secs(3);
                    while matches!(control.exit_status(), Ok(None))
                        && std::time::Instant::now() < end
                    {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
                stop.store(true, Ordering::Release);
            }
        }
        // F1720: a process the node's own adapter started can keep its output open after the kill, so that reader is not waited for:
        // it ends on its own when that output closes (the events it would send have no receiver then).
        if let Some(t) = self.reader.take() {
            if self.is_held() {
                let _ = t.join();
            }
        }
    }
}

impl Drop for Adapter {
    fn drop(&mut self) {
        self.kill_and_reap();
    }
}

/// ADR-0093 decision 3: what a holder kept of an adapter's output that an earlier node had already taken tells what was still waiting on
/// the person: the approval requests with no sign after them that the agent went on (a state other than `blocked`). Of the rest, only
/// the reports that replace the last are taken ([`replay`], ADR-0104), so a request is asked again, never answered, and nothing shows
/// twice.
pub fn pending_approvals(lines: &[Vec<u8>]) -> Vec<AdapterEvent> {
    replay(lines, "").approvals
}

/// What a node taking up a held adapter reads from the lines an earlier node had already been given (the holder's `seen`), in one pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Replay {
    /// ADR-0093 decision 3: the requests still waiting on the person (see [`pending_approvals`]).
    pub approvals: Vec<AdapterEvent>,
    /// ADR-0104 decision 1: the newest `session/options`, `session/config` and `session/commands` of the session, as the adapter wrote
    /// them (not yet bounded or judged). `None` when the lines hold no report of that kind. Each report replaces the last, so the newest
    /// one is the agent's whatever the earlier node made of it; chat and usage append and are not taken.
    pub options: Option<SessionOptions>,
    pub config: Option<Vec<ConfigOption>>,
    pub commands: Option<Vec<AdapterCommand>>,
    /// t-17018: the state the session last reported (one not known is `Unknown`, as it is read live), `None` when the lines hold none.
    /// Whether its turn is open rests on it: a node that was killed may not have written the last one down.
    pub state: Option<AgentState>,
}

/// Reads `lines` once for [`Replay`]. A report is the session's when it names `session_id` or no session (as an update without one is
/// read live); one that names another session is not taken.
pub fn replay(lines: &[Vec<u8>], session_id: &str) -> Replay {
    let mut out = Replay::default();
    let ours = |sid: &str| sid.is_empty() || sid == session_id;
    for raw in lines {
        let Ok(text) = std::str::from_utf8(raw) else {
            continue;
        };
        let Ok(Message::Notification { method, params }) = parse_line(text) else {
            continue;
        };
        match method.as_str() {
            "approval/request" => {
                if let Some(e @ AdapterEvent::ApprovalRequest { .. }) = to_event(&method, &params) {
                    out.approvals.push(e);
                }
            }
            "state/update" => {
                let state = agent_state(params.get("state"));
                if state != AgentState::Blocked {
                    out.approvals.clear();
                }
                let sid = params.get("sessionId").and_then(Value::as_str);
                if ours(sid.unwrap_or_default()) {
                    out.state = Some(state);
                }
            }
            "session/options" | "session/config" | "session/commands" => {
                match to_event(&method, &params) {
                    Some(AdapterEvent::Options {
                        session_id,
                        options,
                    }) if ours(&session_id) => out.options = Some(options),
                    Some(AdapterEvent::Config {
                        session_id,
                        options,
                    }) if ours(&session_id) => out.config = Some(options),
                    Some(AdapterEvent::Commands {
                        session_id,
                        commands,
                    }) if ours(&session_id) => out.commands = Some(commands),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    out
}

/// F2100: the first request id of a node that takes up a held adapter. The process and its output outlive the node (ADR-0093), so an
/// answer to a call an earlier node let go ([`HostError::Detached`]) can reach the next node's reader; ids that start at 1 again would
/// hand it to that node's call with the same id. Each attach starts at its own unpredictable place below 2^52, so the ids stay exact
/// in a JSON number (2^53) for any adapter and two nodes' ids meet only by a vanishing chance.
fn held_id_base() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    // `RandomState` holds keys the standard library draws at random (from the OS once per thread, then stepped for each new one).
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    (h.finish() & ((1 << 52) - 1)) + 1
}

fn read_loop<R: Read>(
    stdout: R,
    pending: &Pending,
    ignored: &AtomicUsize,
    read: &AtomicUsize,
    events: &EventQueue,
) {
    let mut r = BufReader::new(stdout);
    while let Ok(Some(line)) = read_line_capped(&mut r) {
        let Some(line) = line else {
            ignored.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        if line.is_empty() {
            continue;
        }
        match parse_line(&line) {
            Ok(Message::Response { id, result }) => deliver(pending, &id, Ok(result)),
            Ok(Message::ErrorResponse { id, code, data }) => {
                deliver(pending, &id, Err(HostError::Rpc { code, data }));
            }
            Ok(Message::Notification { method, params }) => match to_event(&method, &params) {
                Some(e) => {
                    if !events.push(e, line.len()) {
                        break;
                    }
                    read.fetch_add(1, Ordering::Release);
                }
                None => {
                    ignored.fetch_add(1, Ordering::Relaxed);
                }
            },
            // The method table has no adapter → node request today. Ignoring one (and counting it) is the safe
            // reading of "tolerate unknown methods"; the adapter's own call simply gets no answer.
            Ok(Message::Request { .. }) | Err(_) => {
                ignored.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    // Output ended: fail everyone still waiting, then say so. When the node let the adapter go (ADR-0104 O2), a call whose line was
    // written was given and only its answer will not be read; one whose line was not is not delivered, and the writer now skips it; one
    // whose line is being written is the writer's to answer (#1119 item 1).
    {
        let mut p = pending.lock().unwrap_or_else(|e| e.into_inner());
        p.closed = true;
        if p.detached {
            p.map.retain(|_, w| match w.line {
                LineState::Writing => true,
                LineState::Written => {
                    let _ = w.answer.send(Err(HostError::Detached));
                    false
                }
                LineState::Queued => {
                    let _ = w.answer.send(Err(HostError::Exited));
                    false
                }
            });
        } else {
            p.broke = true;
            if events.start_overflowed() {
                // t-575: the start waits for its answer; it is told why there will be none.
                for (_, w) in p.map.drain() {
                    let _ = w.answer.send(Err(HostError::StartTooLarge));
                }
            } else {
                p.map.clear();
            }
        }
    }
    events.push_now(AdapterEvent::Exited);
}

/// Writes queued requests in order. When the adapter's input is gone, the call whose line failed and every call queued behind
/// it fail at once (as the old in-line write did) instead of waiting for their timeouts.
fn write_loop<W: Write>(mut stdin: W, lines: &Receiver<(u64, String)>, pending: &Pending) {
    while let Ok((id, line)) = lines.recv() {
        // A caller can time out while its line is still queued, and a line still queued when the reader of an adapter the node let go
        // ended was answered as not delivered (ADR-0104 O2, #1119 item 1): neither is written. Never hold this lock during I/O.
        let before_write = {
            let mut p = pending.lock().unwrap_or_else(|e| e.into_inner());
            // Once the node let the adapter go (or its input ended) nothing more is written to it, with or without a policy check on the
            // call: the next owner of the adapter's input must not find this node's line in it, and the call is answered as not delivered
            // at once, not after its timeout (F2739).
            if p.closed || p.detached {
                drop(p);
                fail(pending, id, HostError::Exited);
                continue;
            }
            let Some(waiter) = p.map.get_mut(&id) else {
                continue;
            };
            let check = waiter.before_write.take();
            if check.is_none() {
                waiter.line = LineState::Writing;
            }
            check
        };
        if let Some(check) = before_write {
            // Policy evaluation can take other locks. Callers remain free to time out or detach during the check.
            if let Err(error) = check() {
                fail(pending, id, HostError::InputRefused(error));
                continue;
            }
            let mut p = pending.lock().unwrap_or_else(|e| e.into_inner());
            if p.closed || p.detached {
                drop(p);
                fail(pending, id, HostError::Exited);
                continue;
            }
            let Some(waiter) = p.map.get_mut(&id) else {
                continue;
            };
            waiter.line = LineState::Writing;
        }
        let wrote = stdin
            .write_all(line.as_bytes())
            .and_then(|()| stdin.flush());
        if wrote.is_ok() {
            let mut p = pending.lock().unwrap_or_else(|e| e.into_inner());
            p.written += 1;
            if p.closed && p.detached {
                // The reader of an adapter the node let go ended while this line was written: given, its answer is not read.
                if let Some(w) = p.map.remove(&id) {
                    let _ = w.answer.send(Err(HostError::Detached));
                }
            } else if let Some(w) = p.map.get_mut(&id) {
                w.line = LineState::Written;
            }
        }
        if let Err(e) = wrote {
            {
                let mut p = pending.lock().unwrap_or_else(|e| e.into_inner());
                (p.closed, p.broke) = (true, true);
            }
            let err = if e.kind() == io::ErrorKind::BrokenPipe {
                HostError::Exited
            } else {
                HostError::Io(e)
            };
            fail(pending, id, err);
            for (id, _) in lines.try_iter() {
                fail(pending, id, HostError::Exited);
            }
            return;
        }
    }
}

fn fail(pending: &Pending, id: u64, e: HostError) {
    let w = pending
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .map
        .remove(&id);
    if let Some(w) = w {
        let _ = w.answer.send(Err(e));
    }
}

fn deliver(pending: &Pending, id: &Value, r: Result<Value, HostError>) {
    let Some(id) = id.as_u64() else { return };
    let w = pending
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .map
        .remove(&id);
    if let Some(w) = w {
        let _ = w.answer.send(r);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    /// ADR-0101: the offer is read from names or numbers; UNSPECIFIED, unknown values and repeats are dropped.
    #[test]
    fn an_approval_request_carries_the_offer() {
        use agora_protocol::v1::ApprovalScope as S;
        let p = serde_json::json!({"sessionId": "s", "approvalId": "a", "action": "run", "detail": "ls",
            "scopes": ["APPROVAL_SCOPE_ONCE", 2, "APPROVAL_SCOPE_BOGUS", 0, 9, "APPROVAL_SCOPE_ONCE"],
            "alwaysLabel": "Always", "alwaysOptionId": "aa"});
        let Some(super::AdapterEvent::ApprovalRequest {
            scopes,
            always_label,
            always_option_id,
            ..
        }) = super::to_event("approval/request", &p)
        else {
            panic!("no approval request");
        };
        assert_eq!(scopes, vec![S::Once, S::Always]);
        assert_eq!(
            (always_label.as_str(), always_option_id.as_str()),
            ("Always", "aa")
        );
        // An adapter before ADR-0101 sends none of them.
        let old = serde_json::json!({"sessionId": "s", "approvalId": "a", "action": "run", "detail": "ls"});
        let Some(super::AdapterEvent::ApprovalRequest {
            scopes,
            always_label,
            ..
        }) = super::to_event("approval/request", &old)
        else {
            panic!("no approval request");
        };
        assert!(scopes.is_empty() && always_label.is_empty());
    }

    #[test]
    fn an_adapter_gets_the_users_folders_and_never_a_secret() {
        for ok in [
            "PATH",
            "Path",
            "HOME",
            "USERPROFILE",
            "APPDATA",
            "LocalAppData",
            "XDG_CONFIG_HOME",
            "LANG",
            "LC_ALL",
            "SystemRoot",
        ] {
            assert!(super::inheritable(ok, true), "{ok}");
            assert!(super::inheritable(ok, false), "{ok}");
        }
        // ADR-0060: a parent Claude Code session's markers never reach an adapter (it would save no transcript): not in the list.
        for marker in [
            "CLAUDECODE",
            "CLAUDE_CODE_CHILD_SESSION",
            "CLAUDE_CODE_ENTRYPOINT",
            "CLAUDE_CODE_SSE_PORT",
        ] {
            assert!(!super::inheritable(marker, true), "{marker}");
            assert!(!super::inheritable(marker, false), "{marker}");
        }
        for secret in [
            "OPENAI_API_KEY",
            "ANTHROPIC_API_KEY",
            "GITHUB_TOKEN",
            "AWS_SECRET_ACCESS_KEY",
            "SSH_AUTH_SOCK",
            "AGORA_HUB_TOKEN",
            "DATABASE_URL",
            "NPM_TOKEN",
            "HOME_SECRET",
            "LCX",
            "",
            "TMPDIR",
            "TEMP",
            "TMP",
            "XDG_RUNTIME_DIR",
            "HTTPS_PROXY",
        ] {
            assert!(!super::inheritable(secret, true), "{secret}");
            assert!(
                !super::inheritable(secret, false) || ["TMPDIR", "TEMP", "TMP"].contains(&secret),
                "{secret}"
            );
        }
        for temp in ["TMPDIR", "Temp", "TMP"] {
            assert!(super::inheritable(temp, false), "{temp}");
            assert!(
                !super::inheritable(temp, true),
                "{temp}: a confined agent gets the node's private temp, not the user's"
            );
        }
    }

    use super::*;
    use std::io::Cursor;
    use std::process::{Command, Stdio};

    /// A holder's control for tests: the process runs, and nothing is asked of it.
    struct Running;

    impl agora_platform::HeldControl for Running {
        fn signal(&self, _: agora_platform::HeldSignal) -> io::Result<()> {
            Ok(())
        }
        fn exit_status(&self) -> io::Result<Option<agora_platform::ExitStatus>> {
            Ok(None)
        }
    }

    fn held(output: Box<dyn Read + Send>, stop: Arc<AtomicBool>) -> Adapter {
        Adapter::attach_held(
            HeldIo {
                pid: 1,
                input: Box::new(io::sink()),
                output,
                control: Arc::new(Running),
                stop,
                dropped: Arc::default(),
                ready: Arc::default(),
                exit: Arc::default(),
            },
            Vec::new(),
        )
        .unwrap()
    }

    /// A held adapter's output as the node's link reads it: `lines` first, then nothing until the stop (then its end).
    struct Lines(Cursor<Vec<u8>>, Arc<AtomicBool>);

    impl Read for Lines {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            loop {
                let n = self.0.read(out)?;
                if n > 0 || self.1.load(Ordering::Acquire) {
                    return Ok(n);
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }

    /// ADR-0104 O2: what the reader handed over before a detach stays to be taken, and the end of the output that the detach caused is
    /// not an `Exited` (the process runs on in the holder).
    #[test]
    fn a_detached_held_adapter_keeps_what_it_read_and_is_not_said_to_have_exited() {
        let stop = Arc::new(AtomicBool::new(false));
        let lines = b"{\"jsonrpc\":\"2.0\",\"method\":\"chat/append\",\"params\":{\"sessionId\":\"s\",\"text\":{\"text\":\"hi\"}}}\n\
                      {\"jsonrpc\":\"2.0\",\"method\":\"state/update\",\"params\":{\"sessionId\":\"s\",\"state\":\"AGENT_STATE_IDLE\"}}\n";
        let mut a = held(
            Box::new(Lines(Cursor::new(lines.to_vec()), Arc::clone(&stop))),
            stop,
        );
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while a.events_read() < 2 {
            assert!(std::time::Instant::now() < end, "the lines were not read");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(a.detach());
        let events = a.poll();
        assert_eq!(events.len(), 2, "{events:?}");
        assert!(matches!(events[0], AdapterEvent::Chat { .. }), "{events:?}");
        assert!(matches!(
            events[1],
            AdapterEvent::State {
                state: AgentState::Idle,
                ..
            }
        ));
        assert!(a.poll().is_empty());
    }

    /// ADR-0104 O2: a call still waiting for its answer when the node lets the adapter go was given (its line is written) and is
    /// answered `Detached`, never `Exited`, which callers read as not delivered.
    #[test]
    fn a_call_waiting_when_the_node_lets_go_is_answered_detached_and_its_line_is_written() {
        #[derive(Clone, Default)]
        struct Input(Arc<Mutex<Vec<u8>>>);
        impl Write for Input {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let stop = Arc::new(AtomicBool::new(false));
        let input = Input::default();
        let mut a = Adapter::attach_held(
            HeldIo {
                pid: 1,
                input: Box::new(input.clone()),
                output: Box::new(Lines(Cursor::new(Vec::new()), Arc::clone(&stop))),
                control: Arc::new(Running),
                stop,
                dropped: Arc::default(),
                ready: Arc::default(),
                exit: Arc::default(),
            },
            Vec::new(),
        )
        .unwrap();
        let caller = a.caller();
        let waiting = std::thread::spawn(move || {
            caller.call(
                "session/prompt",
                json!({"text": "x"}),
                Duration::from_secs(10),
            )
        });
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while !String::from_utf8_lossy(&input.0.lock().unwrap()).contains("session/prompt") {
            assert!(std::time::Instant::now() < end, "the line was not written");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(a.detach());
        assert!(matches!(waiting.join().unwrap(), Err(HostError::Detached)));
        // A call made after the let-go is not given.
        assert!(matches!(
            a.caller()
                .call("session/cancel", json!({}), Duration::from_secs(1)),
            Err(HostError::Exited)
        ));
        assert!(a.caller().never_given());
    }

    /// The input of a held adapter whose first write waits until the test says how it ends (`true`: written, `false`: the link broke).
    #[derive(Clone)]
    struct Gated {
        written: Arc<Mutex<Vec<u8>>>,
        entered: Arc<Mutex<Option<Sender<()>>>>,
        outcome: Arc<Mutex<Receiver<bool>>>,
    }

    impl Write for Gated {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            if let Some(entered) = self.entered.lock().unwrap().take() {
                let _ = entered.send(());
                if !self.outcome.lock().unwrap().recv().unwrap_or(false) {
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
            }
            self.written.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// A held adapter on a [`Gated`] input: a prompt whose write waits, and a cancel queued behind it. Then the node lets it go and its
    /// reader ends. The adapter, the input's bytes, how to end the waiting write, and the two calls' answers.
    #[allow(clippy::type_complexity)]
    fn let_go_while_writing() -> (
        Adapter,
        Arc<Mutex<Vec<u8>>>,
        Sender<bool>,
        std::thread::JoinHandle<Result<Value, HostError>>,
        std::thread::JoinHandle<Result<Value, HostError>>,
    ) {
        let stop = Arc::new(AtomicBool::new(false));
        let (entered, is_writing) = channel();
        let (end_write, outcome) = channel();
        let input = Gated {
            written: Arc::default(),
            entered: Arc::new(Mutex::new(Some(entered))),
            outcome: Arc::new(Mutex::new(outcome)),
        };
        let mut a = Adapter::attach_held(
            HeldIo {
                pid: 1,
                input: Box::new(input.clone()),
                output: Box::new(Lines(Cursor::new(Vec::new()), Arc::clone(&stop))),
                control: Arc::new(Running),
                stop,
                dropped: Arc::default(),
                ready: Arc::default(),
                exit: Arc::default(),
            },
            Vec::new(),
        )
        .unwrap();
        let call = |method: &'static str| {
            let caller = a.caller();
            std::thread::spawn(move || caller.call(method, json!({}), Duration::from_secs(10)))
        };
        let prompt = call("session/prompt");
        is_writing.recv_timeout(Duration::from_secs(10)).unwrap();
        let cancel = call("session/cancel");
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while a.pending.lock().unwrap().map.len() < 2 {
            assert!(std::time::Instant::now() < end, "the cancel was not queued");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(a.let_go());
        assert!(a.reader_ended_by(std::time::Instant::now() + DETACH_WAIT));
        (a, input.written, end_write, prompt, cancel)
    }

    /// #1119 item 1: when the reader of an adapter the node let go ends, a call whose line is still queued is answered `Exited` (not
    /// delivered) at once and its line is never written; one whose line is being written is answered when that write returns:
    /// `Detached` (given) once written.
    #[test]
    fn a_line_still_queued_at_the_let_go_is_not_delivered_and_never_written() {
        let (a, written, end_write, prompt, cancel) = let_go_while_writing();
        assert!(matches!(cancel.join().unwrap(), Err(HostError::Exited)));
        assert_eq!(a.lines_written(), 0, "nothing written yet");
        end_write.send(true).unwrap();
        assert!(matches!(prompt.join().unwrap(), Err(HostError::Detached)));
        // #1150: the line answered as given is counted; the skipped one never is.
        assert_eq!(a.lines_written(), 1);
        // The writer goes on to the queued cancel, and skips it.
        std::thread::sleep(Duration::from_millis(100));
        let text = String::from_utf8_lossy(&written.lock().unwrap()).into_owned();
        assert!(text.contains("session/prompt"), "{text}");
        assert!(!text.contains("session/cancel"), "{text}");
    }

    /// A call still queued when the node lets an adapter go is not written, even while the adapter's output has not ended: its line
    /// would land in the input the next owner reads. It is answered `Exited` (not delivered) at once, not left to its timeout (F2739).
    #[test]
    fn queued_call_is_never_written_after_let_go_even_before_reader_eof_f2739() {
        let stop = Arc::new(AtomicBool::new(false));
        let (entered, is_writing) = channel();
        let (end_write, outcome) = channel();
        let (end_read_tx, end_read_rx) = channel();
        struct HoldRead(Receiver<()>);
        impl Read for HoldRead {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                let _ = self.0.recv();
                Ok(0)
            }
        }
        let input = Gated {
            written: Arc::default(),
            entered: Arc::new(Mutex::new(Some(entered))),
            outcome: Arc::new(Mutex::new(outcome)),
        };
        let mut a = Adapter::attach_held(
            HeldIo {
                pid: 1,
                input: Box::new(input.clone()),
                output: Box::new(HoldRead(end_read_rx)),
                control: Arc::new(Running),
                stop,
                dropped: Arc::default(),
                ready: Arc::default(),
                exit: Arc::default(),
            },
            Vec::new(),
        )
        .unwrap();
        let c1 = a.caller();
        let prompt = std::thread::spawn(move || {
            c1.call("session/prompt", json!({}), Duration::from_secs(5))
        });
        is_writing.recv_timeout(Duration::from_secs(5)).unwrap();
        let c2 = a.caller();
        let cancel = std::thread::spawn(move || {
            c2.call("session/cancel", json!({}), Duration::from_secs(5))
        });
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while a.pending.lock().unwrap().map.len() < 2 {
            assert!(std::time::Instant::now() < end);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(a.let_go());
        // Release write_loop BEFORE read_loop sees EOF (gated completion order).
        end_write.send(true).unwrap();
        let cancelled = cancel.join().unwrap();
        // The reader ends before anything is asserted, so a failed assertion cannot leave the adapter's drop waiting for it.
        end_read_tx.send(()).unwrap();
        let prompted = prompt.join().unwrap();
        let text = String::from_utf8_lossy(&input.written.lock().unwrap()).into_owned();
        assert!(
            matches!(cancelled, Err(HostError::Exited)),
            "{cancelled:?}, written: {text}"
        );
        assert!(matches!(prompted, Err(HostError::Detached)), "{prompted:?}");
        assert!(text.contains("session/prompt"), "{text}");
        assert!(!text.contains("session/cancel"), "{text}");
    }

    /// The node stops and takes no more events: an adapter whose output is backed up behind a full event queue has its reader stuck
    /// handing an event over, so the reply to `shutdown` is never read and the call waits out its whole grace, once for every adapter
    /// one after the other. Shutting down lets go of the queue first (F2738).
    #[test]
    fn shutdown_does_not_wait_out_its_grace_behind_a_full_event_queue_f2738() {
        struct Capture(Arc<Mutex<Vec<u8>>>);
        impl Write for Capture {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        /// More events than the queue holds; then, once the node's `shutdown` request has been written, one more event and, in a read of
        /// its own, the answer to the request; then the end.
        struct FloodThenAnswer {
            flood: Cursor<Vec<u8>>,
            written: Arc<Mutex<Vec<u8>>>,
            phase: u8,
            id: Value,
            read_after_event: Arc<AtomicBool>,
        }
        impl Read for FloodThenAnswer {
            fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
                loop {
                    let n = self.flood.read(out)?;
                    if n > 0 {
                        return Ok(n);
                    }
                    let line = match self.phase {
                        0 => {
                            let id = {
                                let w = self.written.lock().unwrap();
                                w.split(|b| *b == b'\n')
                                    .filter_map(|l| serde_json::from_slice::<Value>(l).ok())
                                    .find(|m| m["method"] == "shutdown")
                                    .map(|m| m["id"].clone())
                            };
                            let Some(id) = id else {
                                std::thread::sleep(Duration::from_millis(2));
                                continue;
                            };
                            self.id = id;
                            flood(1, 1)
                        }
                        1 => {
                            self.read_after_event.store(true, Ordering::SeqCst);
                            format!(
                                "{}\n",
                                json!({"jsonrpc": "2.0", "id": self.id, "result": null})
                            )
                            .into_bytes()
                        }
                        _ => return Ok(0),
                    };
                    self.phase += 1;
                    out[..line.len()].copy_from_slice(&line);
                    return Ok(line.len());
                }
            }
        }
        struct Ended;
        impl agora_platform::HeldControl for Ended {
            fn signal(&self, _: agora_platform::HeldSignal) -> io::Result<()> {
                Ok(())
            }
            fn exit_status(&self) -> io::Result<Option<agora_platform::ExitStatus>> {
                Ok(Some(agora_platform::ExitStatus {
                    code: Some(0),
                    signal: None,
                }))
            }
        }
        let written = Arc::new(Mutex::new(Vec::new()));
        let read_after_event = Arc::new(AtomicBool::new(false));
        let a = Adapter::attach_held(
            HeldIo {
                pid: 1,
                input: Box::new(Capture(Arc::clone(&written))),
                output: Box::new(FloodThenAnswer {
                    flood: Cursor::new(flood(EVENT_QUEUE * 3, 16)),
                    written,
                    phase: 0,
                    id: Value::Null,
                    read_after_event: Arc::clone(&read_after_event),
                }),
                control: Arc::new(Ended),
                stop: Arc::new(AtomicBool::new(false)),
                dropped: Arc::default(),
                ready: Arc::default(),
                exit: Arc::default(),
            },
            Vec::new(),
        )
        .unwrap();
        // Nobody takes events: the reader fills the queue and then waits for room.
        assert!(wait_for(|| a.events.len() == EVENT_QUEUE));
        let grace = Duration::from_secs(5);
        let began = std::time::Instant::now();
        a.shutdown(grace);
        let took = began.elapsed();
        assert!(
            took < grace / 2,
            "shutdown took {took:?} of a {grace:?} grace"
        );
        // The reader went on after the event that came before the answer, so the answer was read: the adapter was given its say.
        assert!(
            read_after_event.load(Ordering::SeqCst),
            "the reader stopped at the first event after the request"
        );
    }

    /// #1119 item 1: a call whose line was being written when the reader of an adapter the node let go ended, and whose write then
    /// failed, was not delivered: `Exited`, never `Detached` (which callers record as sent).
    #[test]
    fn a_line_whose_write_fails_after_the_let_go_is_not_delivered() {
        let (a, written, end_write, prompt, cancel) = let_go_while_writing();
        assert!(matches!(cancel.join().unwrap(), Err(HostError::Exited)));
        end_write.send(false).unwrap();
        assert!(matches!(prompt.join().unwrap(), Err(HostError::Exited)));
        assert!(written.lock().unwrap().is_empty());
        // #1150: a failed write is not counted.
        assert_eq!(a.lines_written(), 0);
    }

    /// F2100: the answer to a call an earlier node let go (`Detached`) can come after the next node took the adapter up, through the
    /// same holder. It is no answer to that node's own call, whatever the order: each node that takes up a held adapter asks with ids
    /// of its own. Ordered by channels (the adapter sees each line before it answers) and the pipe.
    #[test]
    fn a_late_answer_to_a_call_an_earlier_node_let_go_is_not_taken_as_the_next_nodes() {
        struct ToAdapter(Sender<Value>, Vec<u8>);
        impl Write for ToAdapter {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                self.1.extend_from_slice(b);
                while let Some(i) = self.1.iter().position(|c| *c == b'\n') {
                    let line: Vec<u8> = self.1.drain(..=i).collect();
                    let _ = self.0.send(serde_json::from_slice(&line).unwrap());
                }
                Ok(b.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        struct Ended;
        impl agora_platform::HeldControl for Ended {
            fn signal(&self, _: agora_platform::HeldSignal) -> io::Result<()> {
                Ok(())
            }
            fn exit_status(&self) -> io::Result<Option<agora_platform::ExitStatus>> {
                Ok(Some(agora_platform::ExitStatus {
                    code: Some(0),
                    signal: None,
                }))
            }
        }
        let attach = || {
            let (to_adapter, lines) = channel();
            let (output, out) = io::pipe().unwrap();
            let a = Adapter::attach_held(
                HeldIo {
                    pid: 1,
                    input: Box::new(ToAdapter(to_adapter, Vec::new())),
                    output: Box::new(output),
                    control: Arc::new(Ended),
                    stop: Arc::default(),
                    dropped: Arc::default(),
                    ready: Arc::new(AtomicBool::new(true)),
                    exit: Arc::default(),
                },
                Vec::new(),
            )
            .unwrap();
            (a, lines, out)
        };
        let call = |a: &Adapter, method: &'static str| {
            let caller = a.caller();
            std::thread::spawn(move || caller.call(method, json!({}), Duration::from_secs(10)))
        };
        let say = |out: &mut io::PipeWriter, v: Value| {
            out.write_all(format!("{v}\n").as_bytes()).unwrap();
        };
        let line = |r: &Receiver<Value>| r.recv_timeout(Duration::from_secs(10)).unwrap();

        let (mut a, a_lines, a_out) = attach();
        let a_call = call(&a, "session/prompt");
        let a_id = line(&a_lines)["id"].clone();
        assert!(a.let_go());
        drop(a_out);
        assert!(a.reader_ended_by(std::time::Instant::now() + DETACH_WAIT));
        assert!(matches!(a_call.join().unwrap(), Err(HostError::Detached)));
        drop(a);

        let (b, b_lines, mut b_out) = attach();
        let b_call = call(&b, "approval/resolve");
        let b_id = line(&b_lines)["id"].clone();
        say(
            &mut b_out,
            json!({"jsonrpc": "2.0", "id": a_id, "error": {"code": -32000, "message": "late"}}),
        );
        say(
            &mut b_out,
            json!({"jsonrpc": "2.0", "id": b_id, "result": {"own": true}}),
        );
        let got = b_call.join().unwrap();
        assert!(matches!(&got, Ok(v) if v["own"] == true), "{got:?}");
        assert_ne!(
            a_id, b_id,
            "the next node asks with an id the earlier one used"
        );
    }

    /// ADR-0104 O2: a read of the holder that does not come back (a holder that does not answer) never keeps a detach, and so a
    /// node's stop, waiting longer than [`DETACH_WAIT`].
    #[test]
    fn a_detach_whose_read_hangs_returns_in_bounded_time() {
        struct Hung(std::sync::mpsc::Receiver<()>);
        impl Read for Hung {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                let _ = self.0.recv();
                Ok(0)
            }
        }
        let (release, hung) = std::sync::mpsc::channel();
        let mut a = held(Box::new(Hung(hung)), Arc::new(AtomicBool::new(false)));
        let began = std::time::Instant::now();
        assert!(a.detach());
        let took = began.elapsed();
        assert!(
            took >= DETACH_WAIT && took < DETACH_WAIT + Duration::from_secs(1),
            "{took:?}"
        );
        assert!(a.poll().is_empty());
        drop(a);
        drop(release);
    }

    #[test]
    fn startup_cleanup_child() {
        if std::env::var_os("AGORA_TEST_STARTUP_CLEANUP_CHILD").is_some() {
            // Keep the fake alive independently of its pipes. The timeout bounds a failed test.
            let (_hold, release) = channel::<()>();
            let _ = release.recv_timeout(Duration::from_secs(30));
        }
    }

    /// The child of `a_flood_before_the_session_starts_does_not_hold_up_the_start`: an adapter that answers `session/start` only after
    /// writing 500 chat items (as an agent replaying a long conversation on a resume does, or a hostile one).
    #[test]
    fn flood_before_session_start_child() {
        if std::env::var_os("AGORA_TEST_FLOOD_START_CHILD").is_none() {
            return;
        }
        let stdin = io::stdin();
        let mut out = io::stdout().lock();
        // End libtest's unfinished serial test-name line before the first JSON response.
        writeln!(out).unwrap();
        for line in stdin.lock().lines() {
            let Ok(line) = line else { break };
            let Ok(Message::Request { id, method, .. }) = parse_line(&line) else {
                continue;
            };
            if method == "session/start" {
                // `big`: 70 items of about 1 MiB, past the start window's cap; otherwise 500 small ones (a resume's replay).
                let big = std::env::var("AGORA_TEST_FLOOD_START_CHILD").is_ok_and(|v| v == "big");
                let (count, pad) = if big {
                    (70, "x".repeat(1 << 20))
                } else {
                    (500, String::new())
                };
                for i in 0..count {
                    let _ = writeln!(out, "{{\"jsonrpc\":\"2.0\",\"method\":\"chat/append\",\"params\":{{\"sessionId\":\"s1\",\"text\":{{\"text\":\"replay {i}{pad}\"}}}}}}");
                }
            }
            let _ = writeln!(
                out,
                "{}",
                to_line(&Message::Response {
                    id,
                    result: json!({"sessionId": "s1"})
                })
            );
            let _ = out.flush();
        }
        std::process::exit(0);
    }

    /// t-570 (agent-113's review): the node's own calls are answered through the same reader as the events, so the queue's bound must
    /// not hold up `session/start`, which the supervisor waits for. An adapter that writes 500 events before answering it starts
    /// promptly, every event waits in order for the tick (a resume's replay, ADR-0104 B1), and the queue is bounded from then on.
    #[test]
    fn a_flood_before_the_session_starts_does_not_hold_up_the_start() {
        let child = agora_platform::spawn_bounded_child(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "host::tests::flood_before_session_start_child",
                    "--nocapture",
                ])
                .env("AGORA_TEST_FLOOD_START_CHILD", "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped()),
        )
        .unwrap();
        let adapter = Adapter::attach_child(child, |stdout, pending, ignored, read, tx| {
            std::thread::Builder::new()
                .spawn(move || read_loop(stdout, &pending, &ignored, &read, &tx))
        })
        .unwrap();
        let started = std::time::Instant::now();
        let session = adapter.start_session("/p", "/w", None, Duration::from_secs(20));
        assert_eq!(session.as_deref().ok(), Some("s1"), "{session:?}");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "took {:?}",
            started.elapsed()
        );
        let events = adapter.poll();
        assert_eq!(events.len(), 500);
        assert!(
            matches!(&events[499], AdapterEvent::Chat { item: ChatItem::Text(t), .. } if t == "replay 499")
        );
        assert!(
            !adapter.events.lock().starting,
            "bounded once the session has started"
        );
    }

    /// t-575: what an adapter says before its session's start is answered is bounded too, at `START_BYTES` (64 MiB) of lines: past it
    /// the start fails at once (the node then stops the adapter) instead of the node holding all of it. 70 items of 1 MiB before the
    /// answer: before, all 70 MiB were held and the start succeeded.
    #[test]
    fn a_flood_past_the_start_cap_fails_the_start() {
        let child = agora_platform::spawn_bounded_child(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "host::tests::flood_before_session_start_child",
                    "--nocapture",
                ])
                .env("AGORA_TEST_FLOOD_START_CHILD", "big")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped()),
        )
        .unwrap();
        let adapter = Adapter::attach_child(child, |stdout, pending, ignored, read, tx| {
            std::thread::Builder::new()
                .spawn(move || read_loop(stdout, &pending, &ignored, &read, &tx))
        })
        .unwrap();
        let started = std::time::Instant::now();
        // The start's own time limit is far past what a loaded machine needs to read the flood: ended by the cap it is
        // `StartTooLarge`, ended by the limit it would be a time-out error, so the result says which, and the bound below only
        // catches a start that waited for most of the limit.
        let session = adapter.start_session("/p", "/w", None, Duration::from_secs(300));
        assert!(
            matches!(session, Err(HostError::StartTooLarge)),
            "{session:?}"
        );
        assert!(adapter.events.lock().bytes <= START_BYTES);
        assert!(
            started.elapsed() < Duration::from_secs(200),
            "took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_reader_start_error_reaps_the_spawned_adapter() {
        if agora_platform::process_identity(std::process::id())
            .is_err_and(|e| e.kind() == io::ErrorKind::Unsupported)
        {
            return;
        }
        let child = agora_platform::spawn_bounded_child(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "host::tests::startup_cleanup_child"])
                .env("AGORA_TEST_STARTUP_CLEANUP_CHILD", "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped()),
        )
        .unwrap();
        let identity = agora_platform::process_identity(child.0.id()).unwrap();
        let result = Adapter::attach_child(child, |_, _, _, _, _| {
            assert!(agora_platform::process_still_running(&identity));
            Err(io::Error::from(io::ErrorKind::WouldBlock))
        });
        let alive = agora_platform::process_still_running(&identity);
        if alive {
            let _ = agora_platform::kill_process_if_same(&identity);
        }
        assert!(!alive, "the child is still present after startup failed");
        assert!(matches!(result, Err(e) if e.kind() == io::ErrorKind::WouldBlock));
    }

    /// F1720: a process the adapter started can keep its output open after the adapter is killed (a wrapper's real adapter, a
    /// helper in the background), so its reader does not end. Ending the adapter (`shutdown` from a stop under the supervisor's lock,
    /// a drop) still returns once the adapter is killed and reaped. The reader here stands for that open output: it ends only when the
    /// test lets it, after the drop has returned.
    #[test]
    fn ending_an_adapter_does_not_wait_for_output_a_descendant_keeps_open() {
        if agora_platform::process_identity(std::process::id())
            .is_err_and(|e| e.kind() == io::ErrorKind::Unsupported)
        {
            return;
        }
        let child = agora_platform::spawn_bounded_child(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "host::tests::startup_cleanup_child"])
                .env("AGORA_TEST_STARTUP_CLEANUP_CHILD", "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped()),
        )
        .unwrap();
        let identity = agora_platform::process_identity(child.0.id()).unwrap();
        let (release, open) = channel::<()>();
        let adapter = Adapter::attach_child(child, |stdout, _, _, _, _| {
            Ok(std::thread::spawn(move || {
                let _stdout = stdout;
                let _ = open.recv();
            }))
        })
        .unwrap();
        let (done, ended) = channel();
        std::thread::spawn(move || {
            drop(adapter);
            let _ = done.send(());
        });
        let returned = ended.recv_timeout(Duration::from_secs(10)).is_ok();
        let alive = agora_platform::process_still_running(&identity);
        drop(release);
        if alive {
            let _ = agora_platform::kill_process_if_same(&identity);
        }
        assert!(
            returned,
            "ending the adapter waited for output a descendant keeps open"
        );
        assert!(!alive, "the adapter was not killed and reaped");
    }

    fn line(method: &str, params: Value) -> Vec<u8> {
        json!({"jsonrpc": "2.0", "method": method, "params": params})
            .to_string()
            .into_bytes()
    }

    /// t-17018: the newest state of the session among the lines an earlier node had, never another session's. One that is not known
    /// counts as it does live, where it ends a turn.
    #[test]
    fn the_newest_state_of_the_session_is_read_from_the_lines_an_earlier_node_had() {
        let state = |sid: &str, state: &str| {
            line("state/update", json!({"sessionId": sid, "state": state}))
        };
        let (working, idle) = (
            state("s", "AGENT_STATE_WORKING"),
            state("s", "AGENT_STATE_IDLE"),
        );
        let of = |lines: &[Vec<u8>]| replay(lines, "s").state;
        assert_eq!(of(&[]), None);
        assert_eq!(
            of(&[idle.clone(), working.clone()]),
            Some(AgentState::Working)
        );
        assert_eq!(of(&[working.clone(), idle]), Some(AgentState::Idle));
        assert_eq!(
            of(&[working.clone(), state("other", "AGENT_STATE_IDLE")]),
            Some(AgentState::Working)
        );
        assert_eq!(
            of(&[working, state("s", "no such state")]),
            Some(AgentState::Unknown)
        );
        assert_eq!(of(&[state("other", "AGENT_STATE_IDLE")]), None);
        // An update that names no session is the session's, as it is read live.
        assert_eq!(
            of(&[line(
                "state/update",
                json!({"state": "AGENT_STATE_BLOCKED"})
            )]),
            Some(AgentState::Blocked)
        );
    }

    /// ADR-0093 decision 3: of the lines an earlier node had, only a request with no sign after it that the agent went on is asked
    /// again; no other line makes a request, and what is not a message is ignored.
    #[test]
    fn only_a_request_the_agent_has_not_moved_past_is_rebuilt_from_the_lines_an_earlier_node_had() {
        let blocked = || {
            line(
                "state/update",
                json!({"sessionId": "s", "state": "AGENT_STATE_BLOCKED"}),
            )
        };
        let ask = |id: &str| {
            line(
                "approval/request",
                json!({"sessionId": "s", "approvalId": id, "action": "run", "detail": "ls"}),
            )
        };
        let working = line(
            "state/update",
            json!({"sessionId": "s", "state": "AGENT_STATE_WORKING"}),
        );
        let chat = line(
            "chat/append",
            json!({"sessionId": "s", "text": {"text": "hello"}}),
        );
        let ids = |lines: &[Vec<u8>]| -> Vec<String> {
            pending_approvals(lines)
                .into_iter()
                .filter_map(|e| match e {
                    AdapterEvent::ApprovalRequest { approval_id, .. } => Some(approval_id),
                    _ => None,
                })
                .collect()
        };
        // Waiting: asked, and nothing since but words.
        assert_eq!(
            ids(&[blocked(), ask("a1"), chat.clone(), b"not json".to_vec()]),
            ["a1"]
        );
        // Two waiting at once are both asked again.
        assert_eq!(
            ids(&[blocked(), ask("a1"), blocked(), ask("a2")]),
            ["a1", "a2"]
        );
        // The agent went on after it: it was answered (or given up), so it is not asked again.
        assert!(ids(&[blocked(), ask("a1"), working.clone()]).is_empty());
        // One answered, a later one waiting.
        assert_eq!(
            ids(&[blocked(), ask("a1"), working, blocked(), ask("a2")]),
            ["a2"]
        );
        // Words are not requests, a request is not read from anything else, and bytes that are not text are skipped.
        assert!(ids(&[chat, vec![0xff, 0xfe]]).is_empty());
        assert!(ids(&[]).is_empty());
    }

    /// ADR-0104 decision 1: of the lines an earlier node had, the newest report of each kind that replaces the last is taken, for the
    /// agent's session only; a kind with no report is left as `None`, and nothing that appends is taken.
    #[test]
    fn the_newest_options_config_and_commands_of_the_session_are_read_from_the_lines_an_earlier_node_had(
    ) {
        let options = |sid: &str, mode: &str| {
            line(
                "session/options",
                json!({"sessionId": sid, "modes": [{"id": "default", "name": "Ask"}, {"id": "yolo", "name": "Yolo"}],
                       "models": [], "currentMode": mode, "currentModel": ""}),
            )
        };
        let config = |sid: &str, current: &str| {
            line(
                "session/config",
                json!({"sessionId": sid, "options": [{"id": "auto_approve", "name": "Auto approve", "type": "boolean",
                       "current": current}]}),
            )
        };
        let chat = line(
            "chat/append",
            json!({"sessionId": "s", "text": {"text": "hello"}}),
        );
        let r = replay(
            &[
                options("s", "default"),
                config("s", "false"),
                chat.clone(),
                b"not json".to_vec(),
                vec![0xff, 0xfe],
                options("s", "yolo"),
                config("s", "true"),
                // Another session's report is not this agent's.
                options("other", "default"),
                config("other", "false"),
            ],
            "s",
        );
        assert_eq!(
            r.options.as_ref().map(|o| o.current_mode.as_str()),
            Some("yolo")
        );
        assert_eq!(r.options.as_ref().map(|o| o.modes.len()), Some(2));
        assert_eq!(
            r.config.as_ref().and_then(|c| c.first()).map(|o| (
                o.id.as_str(),
                o.current.as_str(),
                o.boolean
            )),
            Some(("auto_approve", "true", true))
        );
        // No report of the commands: left to what the node kept.
        assert_eq!(r.commands, None);
        assert!(r.approvals.is_empty());
        // The newest report replaces, even when it is empty; one with no session id is the session's.
        let r = replay(
            &[
                line(
                    "session/commands",
                    json!({"sessionId": "s", "commands": [{"name": "review"}]}),
                ),
                line("session/commands", json!({"commands": []})),
            ],
            "s",
        );
        assert_eq!(r.commands, Some(Vec::new()));
        assert_eq!(r.options, None);
        assert_eq!(r.config, None);
        // Nothing to read, nothing taken.
        assert_eq!(replay(&[chat], "s"), Replay::default());
    }

    #[test]
    fn a_queued_request_is_skipped_after_timeout_or_refused_at_the_writer() {
        struct GatedWriter {
            entered: Option<Sender<()>>,
            release: Receiver<()>,
            output: Vec<u8>,
        }

        impl Write for GatedWriter {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if let Some(entered) = self.entered.take() {
                    entered.send(()).unwrap();
                    self.release.recv_timeout(Duration::from_secs(10)).unwrap();
                }
                self.output.write(bytes)
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let pending: Pending = Arc::default();
        let (requests, lines) = channel();
        let (entered, blocked) = channel();
        let (resume, release) = channel();
        let mut responses = Vec::new();
        let trusted = Arc::new(AtomicBool::new(true));
        for (id, line) in [
            (1, "first\n"),
            (2, "expired\n"),
            (3, "revoked\n"),
            (4, "last\n"),
        ] {
            let (reply, response) = channel();
            let mut waiter = Waiter::from(reply);
            if id == 3 {
                let trusted = Arc::clone(&trusted);
                waiter.before_write = Some(Box::new(move || {
                    trusted
                        .load(Ordering::Acquire)
                        .then_some(())
                        .ok_or_else(|| {
                            agora_protocol::Error::new(
                                agora_protocol::ErrorCode::ApprovalSignatureInvalid,
                            )
                        })
                }));
            }
            pending.lock().unwrap().map.insert(id, waiter);
            responses.push(response);
            requests.send((id, line.into())).unwrap();
        }
        drop(requests);
        let writer_pending = Arc::clone(&pending);
        let worker = std::thread::spawn(move || {
            let mut writer = GatedWriter {
                entered: Some(entered),
                release,
                output: Vec::new(),
            };
            write_loop(&mut writer, &lines, &writer_pending);
            writer.output
        });
        blocked.recv_timeout(Duration::from_secs(10)).unwrap();
        // Adapter::call removes its pending entry before returning Timeout.
        pending.lock().unwrap().map.remove(&2);
        trusted.store(false, Ordering::Release);
        resume.send(()).unwrap();
        assert_eq!(worker.join().unwrap(), b"first\nlast\n");
        assert!(
            matches!(responses[2].try_recv(), Ok(Err(HostError::InputRefused(error)))
            if error.code == agora_protocol::ErrorCode::ApprovalSignatureInvalid)
        );
    }

    #[test]
    fn a_write_failure_closes_admission_before_writer_retirement() {
        struct BrokenWriter(Sender<()>, Receiver<()>);

        impl Write for BrokenWriter {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        impl Drop for BrokenWriter {
            fn drop(&mut self) {
                self.0.send(()).unwrap();
                self.1.recv_timeout(Duration::from_secs(10)).unwrap();
            }
        }

        let pending: Pending = Arc::default();
        let (requests, lines) = sync_channel(2);
        let (retiring, drained) = channel();
        let (resume, release) = channel();
        let responses = [1, 2, 3].map(|id| {
            let (reply, response) = channel();
            pending.lock().unwrap().map.insert(id, reply.into());
            if id > 1 {
                requests.try_send((id, format!("{id}\n"))).unwrap();
            }
            response
        });
        let writer_pending = Arc::clone(&pending);
        let worker = std::thread::spawn(move || {
            write_loop(BrokenWriter(retiring, release), &lines, &writer_pending);
        });
        drained.recv_timeout(Duration::from_secs(10)).unwrap();
        // The failed write and queue drain are complete, but the receiver still exists.
        let closed = pending.lock().unwrap().closed;
        resume.send(()).unwrap();
        worker.join().unwrap();
        assert!(closed);
        // t-17018: a let-go that comes after the break does not make the lines before it certain.
        pending.lock().unwrap().detached = true;
        let caller = Caller {
            writer: None,
            pending: Arc::clone(&pending),
            next_id: Arc::default(),
        };
        assert!(!caller.never_given());
        let [sent, failed, queued] = responses;
        for response in [failed, queued] {
            assert!(matches!(response.try_recv(), Ok(Err(HostError::Exited))));
        }
        deliver(&pending, &json!(1), Ok(json!("answer")));
        assert_eq!(sent.try_recv().unwrap().unwrap(), "answer");
    }

    #[test]
    fn long_lines_are_skipped_whole_and_the_next_line_is_read() {
        let mut data = vec![b'x'; MAX_LINE + 10];
        data.push(b'\n');
        data.extend_from_slice(b"ok\n");
        let mut r = Cursor::new(data);
        assert_eq!(read_line_capped(&mut r).unwrap(), Some(None));
        assert_eq!(read_line_capped(&mut r).unwrap(), Some(Some("ok".into())));
        assert_eq!(read_line_capped(&mut r).unwrap(), None);
    }

    #[test]
    fn a_last_line_without_a_newline_is_still_read() {
        let mut r = Cursor::new(b"abc".to_vec());
        assert_eq!(read_line_capped(&mut r).unwrap(), Some(Some("abc".into())));
    }

    #[test]
    fn an_interrupted_read_keeps_the_final_response() {
        struct InterruptOnce<R>(bool, R);

        impl<R: Read> Read for InterruptOnce<R> {
            fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
                if !std::mem::replace(&mut self.0, true) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                self.1.read(bytes)
            }
        }

        let pending: Pending = Arc::default();
        let (reply, response) = channel();
        pending.lock().unwrap().map.insert(1, reply.into());
        let events = EventQueue::default();
        let head = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":";
        let tail = b"\"done\"}";
        let input = Cursor::new(head).chain(InterruptOnce(false, Cursor::new(tail)));
        read_loop(
            input,
            &pending,
            &AtomicUsize::new(0),
            &AtomicUsize::new(0),
            &events,
        );
        assert_eq!(response.try_recv().unwrap().unwrap(), json!("done"));
        assert_eq!(events.take_all(), vec![AdapterEvent::Exited]);
    }

    #[test]
    fn the_line_cap_applies_to_the_final_unterminated_line() {
        let mut data = vec![b'x'; MAX_LINE];
        let line = read_line_capped(&mut Cursor::new(data.as_slice())).unwrap();
        assert_eq!(line.unwrap().unwrap().len(), MAX_LINE);
        data.push(b'x');
        assert_eq!(
            read_line_capped(&mut Cursor::new(data.as_slice())).unwrap(),
            Some(None)
        );
    }

    /// Input that counts what it gave (a stand-in for the adapter's stdout pipe).
    struct Counted(Cursor<Vec<u8>>, Arc<AtomicUsize>);
    impl Read for Counted {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.0.read(buf)?;
            self.1.fetch_add(n, Ordering::SeqCst);
            Ok(n)
        }
    }

    fn flood(lines: usize, text_bytes: usize) -> Vec<u8> {
        let text = "x".repeat(text_bytes);
        let mut out = Vec::new();
        for i in 0..lines {
            out.extend_from_slice(
                format!("{{\"jsonrpc\":\"2.0\",\"method\":\"chat/append\",\"params\":{{\"sessionId\":\"s\",\"text\":{{\"text\":\"{i} {text}\"}}}}}}\n").as_bytes(),
            );
        }
        out
    }

    /// Waits up to 5 s for `done`.
    fn wait_for(done: impl Fn() -> bool) -> bool {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while !done() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        done()
    }

    /// t-570: an adapter that floods events while the supervisor takes none fills the queue to [`EVENT_QUEUE`] and no further: the
    /// reader stops reading its output (the pipe would fill and block the adapter). When the supervisor takes them, every event comes,
    /// in order, nothing dropped, and the end of output last. Before, the reader read the whole flood into memory (5,578,890 bytes).
    #[test]
    fn a_flood_waits_for_the_supervisor_and_nothing_is_dropped() {
        let input = flood(5_000, 1024);
        let total = input.len();
        let given = Arc::new(AtomicUsize::new(0));
        let events = Arc::new(EventQueue::default());
        let (counted, queue) = (
            Counted(Cursor::new(input), Arc::clone(&given)),
            Arc::clone(&events),
        );
        let reader = std::thread::spawn(move || {
            read_loop(
                counted,
                &Pending::default(),
                &AtomicUsize::new(0),
                &AtomicUsize::new(0),
                &queue,
            );
        });
        assert!(wait_for(|| events.len() == EVENT_QUEUE));
        // Held there: what it read stays far behind the flood while nobody takes events.
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(events.len(), EVENT_QUEUE);
        assert!(!reader.is_finished());
        assert!(
            given.load(Ordering::SeqCst) < total / 10,
            "read {} of {total}",
            given.load(Ordering::SeqCst)
        );
        // The supervisor, slowly: every event, in order, then the end.
        let mut got = Vec::new();
        while got.last() != Some(&AdapterEvent::Exited) {
            got.extend(events.take_all());
            assert!(events.len() <= EVENT_QUEUE);
            std::thread::sleep(Duration::from_millis(1));
        }
        reader.join().unwrap();
        assert_eq!(got.len(), 5_001);
        for (i, e) in got[..5_000].iter().enumerate() {
            let AdapterEvent::Chat {
                item: ChatItem::Text(t),
                ..
            } = e
            else {
                panic!("{e:?}")
            };
            assert!(t.starts_with(&format!("{i} ")), "event {i} out of order");
        }
    }

    /// t-570: the queue holds at most [`EVENT_QUEUE_BYTES`] of lines, and one line always fits an empty queue (a 4 MiB one too).
    #[test]
    fn the_queue_is_bounded_in_bytes_and_one_big_line_still_passes() {
        let events = Arc::new(EventQueue::default());
        let (input, queue) = (flood(20, 1024 * 1024), Arc::clone(&events));
        let reader = std::thread::spawn(move || {
            read_loop(
                Cursor::new(input),
                &Pending::default(),
                &AtomicUsize::new(0),
                &AtomicUsize::new(0),
                &queue,
            );
        });
        // Lines of a little over 1 MiB: seven fit in 8 MiB, the eighth waits.
        assert!(wait_for(|| events.len() == 7));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(events.len(), 7);
        let mut got = 0;
        while got < 21 {
            got += events.take_all().len();
            std::thread::sleep(Duration::from_millis(1));
        }
        reader.join().unwrap();
        let big = EventQueue::default();
        assert!(big.push(AdapterEvent::Exited, MAX_LINE));
        assert_eq!(big.len(), 1);
    }

    /// t-570: a reader waiting for room ends once the adapter is released (dropped), and after a let-go it hands over what it still
    /// has without waiting for room.
    #[test]
    fn a_waiting_reader_ends_on_release_and_takes_everything_after_a_let_go() {
        let events = Arc::new(EventQueue::default());
        let (input, queue) = (flood(200, 16), Arc::clone(&events));
        let reader = std::thread::spawn(move || {
            read_loop(
                Cursor::new(input),
                &Pending::default(),
                &AtomicUsize::new(0),
                &AtomicUsize::new(0),
                &queue,
            );
        });
        assert!(wait_for(|| events.len() == EVENT_QUEUE));
        events.release();
        assert!(wait_for(|| reader.is_finished()));
        reader.join().unwrap();

        let events = Arc::new(EventQueue::default());
        let (input, queue) = (flood(200, 16), Arc::clone(&events));
        let reader = std::thread::spawn(move || {
            read_loop(
                Cursor::new(input),
                &Pending::default(),
                &AtomicUsize::new(0),
                &AtomicUsize::new(0),
                &queue,
            );
        });
        assert!(wait_for(|| events.len() == EVENT_QUEUE));
        events.unbound();
        assert!(wait_for(|| reader.is_finished()));
        reader.join().unwrap();
        assert_eq!(events.take_all().len(), 201);
    }

    #[test]
    fn invalid_utf8_is_ignored_without_settling_a_request_or_ending_the_stream() {
        let pending: Pending = Arc::default();
        let (answer, response) = channel();
        pending.lock().unwrap().map.insert(1, answer.into());
        let ignored = AtomicUsize::new(0);
        let events = EventQueue::default();
        let input = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"text\":\"\xff\"}}\n\
                      {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"text\":\"valid\"}}\n";
        read_loop(
            Cursor::new(input),
            &pending,
            &ignored,
            &AtomicUsize::new(0),
            &events,
        );
        assert_eq!(response.recv().unwrap().unwrap(), json!({"text": "valid"}));
        assert_eq!(ignored.load(Ordering::Relaxed), 1);
        assert_eq!(events.take_all(), vec![AdapterEvent::Exited]);
    }

    #[test]
    fn invalid_utf8_at_eof_is_discarded_and_a_valid_replacement_character_is_kept() {
        let mut invalid = Cursor::new(b"\xe2\x82".to_vec());
        assert_eq!(read_line_capped(&mut invalid).unwrap(), Some(None));
        assert_eq!(read_line_capped(&mut invalid).unwrap(), None);
        let mut valid = Cursor::new("valid �\r\n".as_bytes());
        assert_eq!(
            read_line_capped(&mut valid).unwrap(),
            Some(Some("valid �".into()))
        );
    }

    #[test]
    fn an_error_answer_carries_its_reason() {
        let e = HostError::Rpc {
            code: -32000,
            data: Some(json!({"code": "adapter.agent_exited", "params": {"stage": "initialize"}})),
        };
        let (code, params) = e.reason().unwrap();
        assert_eq!(
            (code, params["stage"].as_str()),
            ("adapter.agent_exited", Some("initialize"))
        );
        assert!(e.to_string().contains("adapter.agent_exited"));
        let bare = HostError::Rpc {
            code: -32000,
            data: None,
        };
        assert!(bare.reason().is_none());
        assert!(HostError::Exited.reason().is_none());
    }

    #[test]
    fn states_accept_names_numbers_and_garbage() {
        assert_eq!(
            agent_state(Some(&json!("AGENT_STATE_BLOCKED"))),
            AgentState::Blocked
        );
        assert_eq!(agent_state(Some(&json!(1))), AgentState::Working);
        assert_eq!(agent_state(Some(&json!("nope"))), AgentState::Unknown);
        assert_eq!(agent_state(None), AgentState::Unknown);
    }

    /// t-606: `auth/required` keeps each method exactly, or drops it whole when a field is over its bound (never cut: the node may
    /// run it); a method with no id or name is dropped; at most eight.
    #[test]
    fn auth_required_keeps_methods_exactly_or_not_at_all() {
        let long = "x".repeat(101);
        let e = to_event(
            "auth/required",
            &json!({"methods": [
                {"id": "a", "name": "Browser", "description": "d", "type": "agent"},
                {"id": "t", "name": "Login", "type": "terminal", "args": ["--login", "two words"], "env": {"K": "v"}},
                {"id": "long", "name": "Long", "type": "terminal", "args": [long]},
                {"id": "", "name": "No id"},
                {"id": "n", "name": "Bad env", "env": {"K": 1}},
            ]}),
        );
        let Some(AdapterEvent::AuthRequired { methods }) = e else {
            panic!("{e:?}")
        };
        assert_eq!(
            methods,
            vec![
                AuthMethod {
                    id: "a".into(),
                    name: "Browser".into(),
                    description: "d".into(),
                    terminal: false,
                    args: vec![],
                    env: vec![],
                },
                AuthMethod {
                    id: "t".into(),
                    name: "Login".into(),
                    description: String::new(),
                    terminal: true,
                    args: vec!["--login".into(), "two words".into()],
                    env: vec![("K".into(), "v".into())],
                },
            ]
        );
        let many: Vec<Value> = (0..12)
            .map(|i| json!({"id": format!("m{i}"), "name": "N"}))
            .collect();
        let Some(AdapterEvent::AuthRequired { methods }) =
            to_event("auth/required", &json!({ "methods": many }))
        else {
            panic!()
        };
        assert_eq!(methods.len(), AUTH_METHODS_MAX);
    }

    #[test]
    fn notifications_become_events_and_unknown_ones_do_not() {
        let e = to_event(
            "usage/report",
            &json!({"sessionId": "s", "model": "m", "inputTokens": "7", "outputTokens": 9, "costMicros": "5", "currency": "USD"}),
        );
        assert_eq!(
            e,
            Some(AdapterEvent::Usage {
                session_id: "s".into(),
                model: "m".into(),
                input_tokens: 7,
                output_tokens: 9,
                cost_micros: Some(5),
                currency: "USD".into(),
                context_tokens: 0,
                context_window: 0,
            })
        );
        let e = to_event(
            "chat/append",
            &json!({"sessionId": "s", "notice": {"code": "adapter.turn_empty", "params": {"a": "1", "b": 2}}}),
        );
        assert_eq!(
            e,
            Some(AdapterEvent::Chat {
                session_id: "s".into(),
                item: ChatItem::Notice {
                    code: "adapter.turn_empty".into(),
                    params: vec![("a".into(), "1".into())]
                },
                cuts: Vec::new(),
                cuts_ignored: 0,
            })
        );
        let e = to_event(
            "session/options",
            &json!({"sessionId": "s", "modes": [{"id": "yolo", "name": "Yolo", "skipsPermissions": true}, 3],
                    "models": [{"id": "m"}], "currentMode": "yolo", "currentModel": "m"}),
        );
        let Some(AdapterEvent::Options { options, .. }) = e else {
            panic!("{e:?}")
        };
        assert!(options.modes.len() == 1 && options.modes[0].skips_permissions);
        assert_eq!(
            (options.models[0].id.as_str(), options.current_mode.as_str()),
            ("m", "yolo")
        );
        assert!(to_event("future/method", &json!({})).is_none());
        assert!(to_event("chat/append", &json!({"sessionId": "s"})).is_none());
    }

    /// The item and its reported cuts, as the host reads a `chat/append` with these params.
    fn chat_cuts(p: Value) -> (ChatItem, Vec<ReportedCut>, usize) {
        match to_event("chat/append", &p) {
            Some(AdapterEvent::Chat {
                item,
                cuts,
                cuts_ignored,
                ..
            }) => (item, cuts, cuts_ignored),
            other => panic!("{other:?}"),
        }
    }

    fn cut(field: CutField, at: usize) -> ReportedCut {
        ReportedCut { field, at }
    }

    /// ADR-0111: each string of each item a cut may name, by its JSON pointer; an index names the element the item keeps.
    #[test]
    fn reported_cuts_name_the_strings_the_item_keeps() {
        let (_, c, n) = chat_cuts(json!({"sessionId": "s", "text": {"text": "abcdef"},
            "cuts": [{"field": "/text/text", "at": 3}, {"field": "/text/text", "at": 0}, {"field": "/text/text", "at": 6}]}));
        assert_eq!(
            (c, n),
            (
                vec![
                    cut(CutField::Text, 3),
                    cut(CutField::Text, 0),
                    cut(CutField::Text, 6)
                ],
                0
            )
        );
        let (_, c, n) = chat_cuts(json!({"sessionId": "s", "thought": {"text": "abcdef"},
            "cuts": [{"field": "/thought/text", "at": 2}]}));
        assert_eq!((c, n), (vec![cut(CutField::Text, 2)], 0));
        let (item, c, n) = chat_cuts(
            json!({"sessionId": "s", "toolCall": {"callId": "c", "tool": "sh", "argumentsJson": "{}",
            "output": "out put", "locations": [{"line": 1}, {"path": "a/b"}]},
            "cuts": [{"field": "/toolCall/tool", "at": 1}, {"field": "/toolCall/argumentsJson", "at": 1},
                     {"field": "/toolCall/output", "at": 3}, {"field": "/toolCall/locations/1/path", "at": 2}]}),
        );
        assert!(matches!(item, ChatItem::Tool(_)));
        assert_eq!(
            (c, n),
            (
                vec![
                    cut(CutField::Tool, 1),
                    cut(CutField::Arguments, 1),
                    cut(CutField::Output, 3),
                    // The first location has no path and is not kept: the second is the item's first.
                    cut(CutField::Path(0), 2),
                ],
                0
            )
        );
        let (_, c, n) = chat_cuts(
            json!({"sessionId": "s", "toolCall": {"tool": "sh", "argumentsJson": "{}"},
            "cuts": [{"field": "/toolCall/tool", "at": 2}, {"field": "/toolCall/argumentsJson", "at": 2},
                     {"field": "/toolCall/output", "at": 0}]}),
        );
        assert_eq!(
            (c, n),
            (vec![cut(CutField::Tool, 2), cut(CutField::Arguments, 2)], 1)
        );
        let (_, c, n) = chat_cuts(json!({"sessionId": "s", "plan": {"steps": ["a", 3, "bcd"],
            "entries": [7, {"text": "xy"}]},
            "cuts": [{"field": "/plan/entries/1/text", "at": 1}, {"field": "/plan/steps/2", "at": 1}]}));
        assert_eq!((c, n), (vec![cut(CutField::Step(0), 1)], 1));
        let (_, c, n) = chat_cuts(json!({"sessionId": "s", "plan": {"steps": ["a", 3, "bcd"]},
            "cuts": [{"field": "/plan/steps/2", "at": 1}, {"field": "/plan/steps/02", "at": 1}]}));
        assert_eq!((c, n), (vec![cut(CutField::Step(1), 1)], 1));
        let (_, c, n) = chat_cuts(
            json!({"sessionId": "s", "diff": {"path": "a.rs", "unifiedDiff": "-x\n+y"},
            "cuts": [{"field": "/diff/path", "at": 1}, {"field": "/diff/unifiedDiff", "at": 3}]}),
        );
        assert_eq!(
            (c, n),
            (vec![cut(CutField::DiffPath, 1), cut(CutField::Text, 3)], 0)
        );
        let (_, c, n) = chat_cuts(
            json!({"sessionId": "s", "notice": {"code": "a.b", "params": {"x/y": "123", "n": 4}},
            "cuts": [{"field": "/notice/params/x~1y", "at": 1}, {"field": "/notice/params/n", "at": 0}]}),
        );
        assert_eq!((c, n), (vec![cut(CutField::Param("x/y".into()), 1)], 1));
    }

    /// ADR-0111 (review of #1187): indices into a list of very many elements cost one pass, however many cuts name one.
    #[test]
    #[ignore = "a measurement (ADR-0111): cargo test -p agora-adapters --lib -- --ignored adr0111_many_steps"]
    fn adr0111_many_steps() {
        let n = 1_400_000;
        let cuts: Vec<Value> = (0..64)
            .map(|k| json!({"field": format!("/plan/steps/{}", n - 1 - k), "at": 0}))
            .collect();
        let mut p = json!({"sessionId": "s", "plan": {"steps": vec![""; n]}});
        let start = std::time::Instant::now();
        chat_cuts(p.clone());
        eprintln!("1.4M steps, no cuts: {:?}", start.elapsed());
        p["cuts"] = Value::Array(cuts);
        let start = std::time::Instant::now();
        let (_, c, ignored) = chat_cuts(p);
        eprintln!("1.4M steps, 64 cuts: {:?}", start.elapsed());
        assert_eq!((c.len(), ignored), (64, 0));
        assert!(c
            .iter()
            .all(|c| matches!(c.field, CutField::Step(i) if i >= n - 64)));
    }

    /// ADR-0111 bounds: a list longer than 64, an unknown field, a target that is not a string, an offset past the end or inside a
    /// character: each entry is ignored on its own and counted, and the item is read as it would be without them.
    #[test]
    fn a_bad_cut_entry_is_ignored_on_its_own_and_never_the_item() {
        let base = json!({"sessionId": "s", "toolCall": {"callId": "c", "tool": "sh", "output": "aé b", "kind": "read"}});
        let (plain, none, zero) = chat_cuts(base.clone());
        assert_eq!((none.len(), zero), (0, 0));
        let with = |cuts: Value| {
            let mut p = base.clone();
            p["cuts"] = cuts;
            chat_cuts(p)
        };
        let ok = json!({"field": "/toolCall/output", "at": 1});
        // 65 entries: the first 64 are read, the 65th is ignored.
        let (item, c, n) = with(Value::Array(vec![ok.clone(); 65]));
        assert_eq!((&item, c.len(), n), (&plain, 64, 1));
        for bad in [
            json!({"field": "/toolCall/nothing", "at": 0}),
            json!({"field": "/sessionId", "at": 0}),
            json!({"field": "toolCall/output", "at": 0}),
            json!({"field": "/toolCall/kind", "at": 0}),
            json!({"field": "/toolCall", "at": 0}),
            json!({"field": "/toolCall/output", "at": 2}),
            json!({"field": "/toolCall/output", "at": 7}),
            json!({"field": "/toolCall/output", "at": -1}),
            json!({"field": "/toolCall/output", "at": "x"}),
            json!({"field": "/toolCall/output", "at": 1.5}),
            json!({"field": "/toolCall/output"}),
            json!({"at": 1}),
            json!(3),
        ] {
            let (item, c, n) = with(json!([ok.clone(), bad.clone(), ok.clone()]));
            assert_eq!(
                (&item, c, n),
                (
                    &plain,
                    vec![cut(CutField::Output, 1), cut(CutField::Output, 1)],
                    1
                ),
                "{bad}"
            );
        }
        // The end of the string is a place in it; `cuts` that is not a list is one ignored entry, and `null` none.
        let (_, c, _) = with(
            json!([{"field": "/toolCall/output", "at": 5}, {"field": "/toolCall/output", "at": "1"}]),
        );
        assert_eq!(c, vec![cut(CutField::Output, 5), cut(CutField::Output, 1)]);
        assert_eq!(with(json!({"a": 1})), (plain.clone(), Vec::new(), 1));
        assert_eq!(with(Value::Null), (plain, Vec::new(), 0));
    }
}
