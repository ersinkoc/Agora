//! L2: a bridge from the Agent Client Protocol (ACP) to the adapter protocol (docs/specs/adapter-protocol.md).
//!
//! An agent that speaks ACP over stdio needs no adapter of its own: `agora acp-bridge -- <agent argv>` runs the agent, plays the
//! ACP *client* towards it, and plays an *adapter* towards the node. The node therefore treats an ACP agent exactly like an L3
//! one (chat items, approvals, state, cancel), and nothing in the node, hub or web client knows about ACP. The bridge never
//! offers the agent filesystem or terminal access (`fs/*` and `terminal/*` requests are refused): the agent works in its own
//! worktree with its own tools, and every permission it asks for becomes an approval the user decides.
//!
//! Mapping (ACP → adapter protocol):
//! - `session/update` `agent_message_chunk` → `chat/append` text (chunks are joined for up to 150 ms); `tool_call` → a tool call
//!   item; `plan` → a plan item; a `diff` in a tool call's content → a diff item; `agent_thought_chunk` is dropped.
//! - `session/request_permission` → `approval/request` and state `blocked`, with the answers the agent offers (ADR-0101: `scopes`, the
//!   always option's name and id); `approval/resolve` picks exactly one option: ONCE → `allow_once`, never anything else; ALWAYS →
//!   the one `allow_always`; a denial → `reject_once`, else `cancelled`. A request with no way to allow it raises no card.
//! - A prompt turn: `session/prompt` → state `working`, and the agent's answer (its stop reason) → state `idle`. A turn that failed,
//!   was stopped by the agent (`refusal`, `max_tokens`, ...) or ended with nothing said carries a stable reason code in the state's
//!   `message` and in a `log` line (docs/specs/adapter-protocol.md "Turn and exit reasons"); never text.
//! - `usage_update` → `usage/report` with the cost's growth since the last report and the context's level and size.
//! - The agent exiting: requests the node still waits for are answered with an error whose `data` is `adapter.agent_exited` with the
//!   stage, the exit code and a short tail of the agent's stderr with anything that looks like a secret removed.
//! - ADR-0058: a failed, stopped or empty turn and the agent exiting are also a notice in the conversation (`chat/append` notice);
//!   the `modes` and `models` of `session/new` (and `current_mode_update`) become `session/options`, and the node's
//!   `session/set_option` becomes ACP `session/set_mode` or `session/set_model`.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::ops::ControlFlow;
use std::process::{Child, ChildStderr, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{
    channel, sync_channel, Receiver, RecvTimeoutError, SyncSender, TrySendError,
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::host::MAX_LINE;
use crate::perm::{self, Category};

mod agent;
mod ask;
mod fit;
mod long;
mod node;
mod redact;

pub use fit::bounded_output;
use fit::*;
use redact::*;
pub use redact::{replace_any_home, stderr_tail};

/// Both readers share this queue. Store line bytes so queued JSON has not expanded into values.
const INPUT_QUEUE: usize = 8;
/// Commands waiting behind the one being written to the agent. A busy agent that is not reading stdin must survive a burst of
/// permission answers, cancels and mode switches, so the count is generous; the byte budget below is what bounds memory.
const AGENT_WRITE_QUEUE: usize = 64;
/// The most bytes waiting in the writer queue (ADR-0022). Commands are small, but a prompt line can be up to `MAX_LINE`, so the
/// queue also stops at this many bytes; one line over the budget is still accepted when the queue is empty. Worst case memory of
/// the writer: this budget and one image line queued, plus the line being written. Only ADR-0199 expands a node
/// prompt beyond MAX_LINE, by ~43 MiB of base64 plus six headers per image prompt. The writer
/// can hold two such lines (one in flight), in addition to the ordinary 8 MiB queue.
const AGENT_WRITE_BYTES: usize = 8 * 1024 * 1024;
/// t-15575: how long an agent may send nothing during a turn before the errors it wrote to stderr meanwhile are said, how many such
/// lines it takes (a loop of failing tries writes several, one is often harmless), and how often that is looked at.
const SILENT_AFTER: Duration = Duration::from_secs(30);
const SILENT_ERRORS: usize = 2;
const SILENT_LOOK: Duration = Duration::from_secs(1);
/// t-19512: the longest the bridge waits for a line while nothing is due by time; a net only, every line wakes it.
const REST: Duration = Duration::from_secs(5);
/// The shortest such wait. What is due is done right after it, so two in a row mean something stays due that nothing does: then this keeps
/// the fault from taking a whole core.
const LEAST_REST: Duration = Duration::from_millis(5);
/// How long agent text chunks are joined into one chat item.
const JOIN: Duration = Duration::from_millis(150);
/// The most text one joined item holds: a chunk that would take it past this is sent in an item of its own (Audit F54).
const JOIN_MAX: usize = 4096;
/// The longest detail of an approval, the "…" of a cut one included: what the node keeps of an agent's request (`MAX_AGENT_DETAIL_BYTES`).
const MAX_DETAIL: usize = 4 * 1024;
/// The longest tool title, option name or option id of a permission request that goes on to the node (F2737).
const APPROVAL_TEXT_MAX: usize = 4096;
/// The bytes of the agent's stderr kept for an exit report, and the most of them a report carries (after secrets are removed).
const STDERR_KEEP: usize = 4096;
const STDERR_TAIL: usize = 400;
/// The longest path of a tool call's location the bridge passes on (the node keeps 1 KiB of it).
const PATH_MAX: usize = 4096;
const STDERR_LINES: usize = 5;
/// What stands in for a run of text that looks like a secret.
const REDACTED: &str = "[redacted]";
/// An unbroken run of token characters this long that is not a path is taken for a secret.
const LONG_RUN: usize = 32;
/// Words after which (and `=` or `:`) the next word is taken for a secret.
const SECRET_WORDS: &[&str] = &[
    "key",
    "token",
    "secret",
    "password",
    "passwd",
    "credential",
    "authorization",
    "cookie",
    "session",
];
/// How long the agent gets to finish exiting after its output ended, before it is killed.
const EXIT_WAIT: Duration = Duration::from_secs(2);
/// How long, at most, the rest of an agent's stderr is waited for once it exited: its reader ends at once then, unless something the
/// agent started still holds the stream (t-6564: 500 ms before, which a loaded machine's late reader could miss, cutting the tail a
/// person reads).
const STDERR_END_WAIT: Duration = Duration::from_secs(2);
/// The most of the agent's stderr taken in one hold of its lock (t-12371): a flood holds the lock only that long. A pipe holds 64 KiB
/// on Linux, so a turn's end takes all that waits.
const STDERR_ROUND: usize = 64 * 1024;
/// The most rounds a turn's end (or start) takes of what waits, with the lock let go between them: 1 MiB in all.
const STDERR_ROUNDS: usize = 16;
/// How long the bridge waits for a late request after its agent dies before opening a session.
const LATE_REQUEST_WAIT: Duration = Duration::from_secs(2);
/// ADR-0101 (Codex review of PR #1007): how long a person's answer may wait for the writer's report before the agent is ended (as for
/// a full writer queue) and the node is told its delivery was not confirmed. Expiry does not prove no byte reached the agent (the
/// success report may be queued behind another event), so the agent's termination is requested first and the node records no grant
/// for that run (what the agent saved in its own settings is the agent's, as the client's note says).
/// Shorter than the node's wait for the answer to `approval/resolve`.
const DELIVER_WAIT: Duration = Duration::from_secs(5);
/// ADR-0058: the most modes or models passed on, and the longest id, name and description kept. An option whose id is longer is
/// dropped (a cut id would name another option).
const OPTIONS_MAX: usize = 200;
const OPTION_ID_MAX: usize = 200;
const OPTION_NAME_MAX: usize = 200;
const OPTION_DESCRIPTION_MAX: usize = 500;
enum Ev {
    Node(Input),
    Agent(Input),
    /// ADR-0101: the writer's outcome for a line queued with a report token ([`AgentInput::flush_reported`]): whether it was written
    /// to the agent's stdin and flushed.
    Written(u64, bool),
}

enum Input {
    Line(Box<[u8]>),
    Gone,
    /// A line went over [`MAX_LINE`]: said at once, since it may never end. The node's input ends here.
    TooLong,
    /// The agent's line that was too long was read to its end and dropped; its input goes on behind it.
    Dropped(long::Long),
}

enum Waiting {
    /// The node's `initialize` is answered only when the ACP agent has answered its own: a strict agent refuses
    /// `session/new` before that.
    Initialize { node_id: Value },
    NewSession {
        node_id: Value,
        resume_id: Option<String>,
    },
    Prompt {
        cancelling: bool,
        /// Cancelled, and a newer prompt was sent since: its reply ends nothing.
        superseded: bool,
    },
    /// ADR-0090: the node's `session/set_config`, until the agent answered `session/set_config_option`.
    SetConfig {
        node_id: Value,
        session_id: String,
        id: String,
        value: String,
    },
    /// ADR-0058: the node's `session/set_option`, until the agent answered `session/set_mode` or `session/set_model`.
    SetOption {
        node_id: Value,
        session_id: String,
        mode: bool,
        id: String,
    },
    /// t-606: the node's `auth/authenticate`, until the agent answered its `authenticate`.
    Authenticate { node_id: Value },
}

struct Permission {
    /// The id of the agent's `session/request_permission` request.
    request: Value,
    /// ADR-0101: the options captured when the agent asked, used until the request is answered. `once`: the first `allow_once`;
    /// `always`: the one `allow_always` (none when the agent offered two or more: ambiguous, Codex review of ADR-0101); `reject`:
    /// the first `reject_once`. Nothing else is ever selected (`reject_always` is a remembered refusal, an unknown kind may do
    /// anything).
    once: Option<String>,
    always: Option<String>,
    reject: Option<String>,
}

/// ADR-0101: how far a decision from the node reaches. `None`: a value this build does not know (refused, never guessed).
fn decision_scope(params: &Value) -> Option<bool> {
    match params.get("scope") {
        None | Some(Value::Null) => Some(false),
        Some(Value::String(s)) => match s.as_str() {
            "APPROVAL_SCOPE_UNSPECIFIED" | "APPROVAL_SCOPE_ONCE" => Some(false),
            "APPROVAL_SCOPE_ALWAYS" => Some(true),
            _ => None,
        },
        Some(v) => match v.as_u64() {
            Some(0 | 1) => Some(false),
            Some(2) => Some(true),
            _ => None,
        },
    }
}

/// Reads `r` line by line. `skips`: a line that is too long is dropped and the next one read; otherwise it ends the input.
fn lines<R: Read + Send + 'static>(r: R, wrap: fn(Input) -> Ev, skips: bool, tx: SyncSender<Ev>) {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(r);
        let end = loop {
            let mut line = Vec::new();
            // One extra byte distinguishes a full line followed by LF from a line that exceeds the limit.
            match (&mut reader)
                .take((MAX_LINE + 1) as u64)
                .read_until(b'\n', &mut line)
            {
                Ok(0) | Err(_) => break Input::Gone,
                Ok(_) => {}
            }
            if line.last() == Some(&b'\n') {
                line.pop();
            }
            if line.len() > MAX_LINE {
                if !skips {
                    break Input::TooLong;
                }
                if tx.send(wrap(Input::TooLong)).is_err() {
                    return;
                }
                let (long, end) = long::skip(&mut reader, line);
                if tx.send(wrap(Input::Dropped(long))).is_err() {
                    return;
                }
                if end {
                    break Input::Gone;
                }
                continue;
            }
            if tx.send(wrap(Input::Line(line.into_boxed_slice()))).is_err() {
                return;
            }
        };
        drop(reader);
        let _ = tx.send(wrap(end));
    });
}

fn write_line<W: Write>(w: &mut W, v: &Value) -> io::Result<()> {
    writeln!(w, "{v}")?;
    w.flush()
}

/// The agent's stdin as the bridge writes it: a line is written, then flushed (queued, for the writer thread).
trait AgentInput: Write {
    fn ready_for_image(&self) -> bool {
        true
    }
    fn flush_image(&mut self) -> io::Result<()> {
        self.flush()
    }

    /// ADR-0101 (Codex review of PR #1007): queues what was written since the last flush, as `flush` does, and has its outcome reported
    /// as [`Ev::Written`]`(token, ok)` once it was written to the agent and flushed (or could not be). `Ok(false)`: this input writes
    /// before it returns (a buffer in tests), so success means the line was given to the agent and nothing is reported.
    fn flush_reported(&mut self, _token: u64) -> io::Result<bool> {
        self.flush().map(|()| false)
    }
}

impl AgentInput for io::Sink {}

/// A queued line, its report token (0: not reported) and its charge against the ordinary queue.
type Queued = (Box<[u8]>, u64, usize);

struct AgentWriter {
    line: Vec<u8>,
    pending: SyncSender<Queued>,
    /// Ordinary byte charges plus one for a queued image prompt.
    queued: Arc<AtomicUsize>,
    /// Set by the writer thread once a write failed: nothing more is queued, and every line still queued is reported failed.
    broken: Arc<AtomicBool>,
}

impl AgentWriter {
    /// Writes to `stdin` on a thread of its own; a line queued with a report token has its outcome sent on `report`.
    fn start<S: Write + Send + 'static>(mut stdin: S, report: SyncSender<Ev>) -> Self {
        let (pending, lines) = sync_channel::<Queued>(AGENT_WRITE_QUEUE);
        let queued = Arc::new(AtomicUsize::new(0));
        let taken = Arc::clone(&queued);
        let broken = Arc::new(AtomicBool::new(false));
        let failed = Arc::clone(&broken);
        std::thread::spawn(move || {
            // Runs until the bridge lets the writer go. After a failed write nothing more is written; the lines still queued are only
            // reported (so no answer waits for an outcome that never comes).
            while let Ok((line, token, charge)) = lines.recv() {
                taken.fetch_sub(charge, Ordering::SeqCst);
                let ok = !failed.load(Ordering::SeqCst)
                    && stdin.write_all(&line).and_then(|()| stdin.flush()).is_ok();
                if !ok {
                    failed.store(true, Ordering::SeqCst);
                }
                if token != 0 {
                    // The bridge may be ending (its queue is gone): nobody waits for the outcome then.
                    let _ = report.send(Ev::Written(token, ok));
                }
            }
        });
        Self {
            line: Vec::new(),
            pending,
            queued,
            broken,
        }
    }

    fn queue(&mut self, token: u64, image: bool) -> io::Result<()> {
        let line = std::mem::take(&mut self.line).into_boxed_slice();
        if self.broken.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        // ADR-0199: one bounded image line may enter only an empty queue. Charge one byte as
        // its occupied slot, leaving the ordinary budget available for cancel and approval replies.
        let len = if image { 1 } else { line.len() };
        // Only this thread adds, so the check cannot race another add; the writer thread only subtracts.
        let held = self.queued.load(Ordering::SeqCst);
        if held > 0 && (image || held.saturating_add(len) > AGENT_WRITE_BYTES) {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.queued.fetch_add(len, Ordering::SeqCst);
        self.pending.try_send((line, token, len)).map_err(|error| {
            self.queued.fetch_sub(len, Ordering::SeqCst);
            match error {
                TrySendError::Full(_) => io::ErrorKind::WouldBlock,
                TrySendError::Disconnected(_) => io::ErrorKind::BrokenPipe,
            }
            .into()
        })
    }
}

impl Write for AgentWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.line.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.queue(0, false)
    }
}

impl AgentInput for AgentWriter {
    fn ready_for_image(&self) -> bool {
        self.queued.load(Ordering::SeqCst) == 0
    }
    fn flush_image(&mut self) -> io::Result<()> {
        self.queue(0, true)
    }

    fn flush_reported(&mut self, token: u64) -> io::Result<bool> {
        self.queue(token, false).map(|()| true)
    }
}

/// ADR-0101: what became of a line sent with [`Bridge::send_agent_reported`].
#[derive(Debug, PartialEq, Eq)]
enum Delivery {
    /// It could not be queued (or written): the agent was not given it.
    Failed,
    /// It was written to the agent before the send returned.
    Done,
    /// It is queued; [`Ev::Written`] with this token says whether it was written.
    Pending(u64),
}

/// ADR-0101: a node request answered only once the line it sent the agent was written ([`Bridge::written`]), or refused when that
/// takes longer than `by`.
struct Delivering {
    node_id: Value,
    by: Instant,
}

/// A unified diff that replaces `old` by `new` as a whole (ACP gives both texts, not a patch).
pub fn replace_diff(path: &str, old: Option<&str>, new: &str) -> String {
    let count = |s: &str| s.lines().count();
    let old_text = old.unwrap_or("");
    let mut out = format!(
        "--- {}\n+++ b/{path}\n@@ -{},{} +{},{} @@\n",
        if old.is_some() {
            format!("a/{path}")
        } else {
            "/dev/null".to_string()
        },
        usize::from(count(old_text) > 0),
        count(old_text),
        usize::from(count(new) > 0),
        count(new),
    );
    for (prefix, text) in [('-', old_text), ('+', new)] {
        for line in text.split_inclusive('\n') {
            out.push(prefix);
            out.push_str(line);
            if !line.ends_with('\n') {
                out.push_str("\n\\ No newline at end of file\n");
            }
        }
    }
    out
}

/// The longest model id kept from the agent.
const MODEL_MAX: usize = 200;

/// ACP's `auth_required`: the agent cannot start a session until someone signs it in (ADR-0092 decision 4).
const AUTH_REQUIRED: i64 = -32000;
/// At most this many of the agent's sign-in methods are kept, each name at most [`SIGN_IN_NAME_MAX`] bytes.
const SIGN_IN_MAX: usize = 8;
const SIGN_IN_NAME_MAX: usize = 60;
/// A terminal method's command is named only when it has at most this many arguments, each at most [`SIGN_IN_ARG_MAX`] bytes,
/// and the whole command line is at most [`SIGN_IN_COMMAND_MAX`] bytes: never cut, so never a shorter command than the one meant.
const SIGN_IN_ARGS_MAX: usize = 8;
const SIGN_IN_ARG_MAX: usize = 100;
const SIGN_IN_COMMAND_MAX: usize = 300;
/// t-606: what is passed to a node that signs agents in (`auth/required`): a method's id and description at most these many bytes
/// (an id over it is not passed), and a terminal method's variables at most [`SIGN_IN_ENV_MAX`] of a name at most
/// [`SIGN_IN_ENV_NAME_MAX`] and a value at most [`SIGN_IN_ENV_VALUE_MAX`] bytes.
const SIGN_IN_ID_MAX: usize = 64;
const SIGN_IN_DESCRIPTION_MAX: usize = 200;
const SIGN_IN_ENV_MAX: usize = 8;
const SIGN_IN_ENV_NAME_MAX: usize = 64;
const SIGN_IN_ENV_VALUE_MAX: usize = 1024;

/// One sign-in method an agent offers (ACP `authMethods`): its name, whether it is a terminal method, and that method's arguments
/// when they can be shown whole ([`shown_command`]). t-606: also its id and description, and a terminal method's arguments and
/// variables exactly as the agent listed them (`raw`), when every one fits the bounds; `None` otherwise (the node cannot run it).
#[derive(Debug, Clone, PartialEq, Eq)]
struct SignIn {
    name: String,
    terminal: bool,
    args: Option<Vec<String>>,
    id: String,
    description: String,
    raw: Option<RawTerminal>,
}

/// A terminal method's arguments and variables (`name`, `value`), as the agent listed them.
type RawTerminal = (Vec<String>, Vec<(String, String)>);

/// t-606: a terminal method's arguments and variables exactly as listed, when each fits: at most [`SIGN_IN_ARGS_MAX`] string arguments
/// of at most [`SIGN_IN_ARG_MAX`] bytes, at most [`SIGN_IN_ENV_MAX`] string variables, names and values within their bounds (the
/// node checks names and contents itself). Missing lists are empty.
fn raw_terminal(m: &Value) -> Option<RawTerminal> {
    let args = match m.get("args") {
        None | Some(Value::Null) => Vec::new(),
        Some(v) => {
            let list = v.as_array()?;
            (list.len() <= SIGN_IN_ARGS_MAX).then_some(())?;
            list.iter()
                .map(|a| {
                    a.as_str()
                        .filter(|a| a.len() <= SIGN_IN_ARG_MAX)
                        .map(str::to_string)
                })
                .collect::<Option<Vec<_>>>()?
        }
    };
    let env = match m.get("env") {
        None | Some(Value::Null) => Vec::new(),
        Some(v) => {
            let map = v.as_object()?;
            (map.len() <= SIGN_IN_ENV_MAX).then_some(())?;
            map.iter()
                .map(|(k, v)| {
                    let v = v.as_str()?;
                    (k.len() <= SIGN_IN_ENV_NAME_MAX && v.len() <= SIGN_IN_ENV_VALUE_MAX)
                        .then(|| (k.clone(), v.to_string()))
                })
                .collect::<Option<Vec<_>>>()?
        }
    };
    Some((args, env))
}

/// One word of a command a person can type as it is: not empty, and nothing a shell reads as more than the word's own characters
/// (no space, control character, quote, escape, expansion, glob, redirection, separator or comment).
fn plain_word(w: &str) -> bool {
    !w.is_empty()
        && w.chars().all(|c| {
            !c.is_whitespace() && !c.is_control() && !"\"'`\\$;&|<>()*?![]{}#~".contains(c)
        })
}

/// The agent's own program and arguments followed by a sign-in method's `args`, as one command line a person can type, or `None`
/// when it cannot be shown exactly: a word that is not a [`plain_word`], or a line over [`SIGN_IN_COMMAND_MAX`] bytes. Nothing is
/// cut or quoted. The program's own words (the node's manifest, not the agent's) may also hold `\` and `~`, as a Windows path or a
/// home folder does.
fn shown_command(program: &[String], args: &[String]) -> Option<String> {
    let program_word = |w: &str| plain_word(&w.replace(['\\', '~'], "_"));
    let line = program
        .iter()
        .chain(args)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" ");
    (!program.is_empty()
        && program.iter().all(|w| program_word(w))
        && args.iter().all(|w| plain_word(w))
        && line.len() <= SIGN_IN_COMMAND_MAX)
        .then_some(line)
}

/// One line of text from the agent: control characters become spaces, and it is cut at `max` bytes.
fn plain_line(s: &str, max: usize) -> String {
    let s: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    clip(s.trim(), max)
}

/// The sign-in methods of an `initialize` answer's `authMethods` (ADR-0092 decision 4): each with a name, at most [`SIGN_IN_MAX`].
fn sign_in_methods(list: Option<&Value>) -> Vec<SignIn> {
    list.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let name = plain_line(m.get("name").and_then(Value::as_str)?, SIGN_IN_NAME_MAX);
            let terminal = m.get("type").and_then(Value::as_str) == Some("terminal");
            // A terminal method's arguments are kept only when every one is a plain string that fits: otherwise its command is not
            // named at all (never a cut or changed one).
            let args = terminal
                .then(|| {
                    let list = match m.get("args") {
                        None | Some(Value::Null) => return Some(Vec::new()),
                        Some(v) => v.as_array()?,
                    };
                    (list.len() <= SIGN_IN_ARGS_MAX).then_some(())?;
                    list.iter()
                        .map(|a| {
                            a.as_str()
                                .filter(|a| a.len() <= SIGN_IN_ARG_MAX && plain_word(a))
                                .map(str::to_string)
                        })
                        .collect::<Option<Vec<_>>>()
                })
                .flatten();
            let id = m
                .get("id")
                .and_then(Value::as_str)
                .filter(|i| i.len() <= SIGN_IN_ID_MAX)
                .unwrap_or("")
                .to_string();
            let description = plain_line(
                m.get("description").and_then(Value::as_str).unwrap_or(""),
                SIGN_IN_DESCRIPTION_MAX,
            );
            let raw = if terminal {
                raw_terminal(m)
            } else {
                Some((Vec::new(), Vec::new()))
            };
            (!name.is_empty()).then_some(SignIn {
                name,
                terminal,
                args,
                id,
                description,
                raw,
            })
        })
        .take(SIGN_IN_MAX)
        .collect()
}

fn clip(s: &str, max: usize) -> String {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

/// An ACP cost `{amount, currency}` as (currency, micro-units). `None` for anything that is not a finite, non-negative amount in a
/// three-letter currency.
fn cost_micros(cost: &Value) -> Option<(String, u64)> {
    let amount = cost.get("amount")?.as_f64()?;
    let currency = cost.get("currency")?.as_str()?;
    if !amount.is_finite()
        || amount < 0.0
        || currency.len() != 3
        || !currency.bytes().all(|b| b.is_ascii_alphabetic())
    {
        return None;
    }
    let micros = (amount * 1_000_000.0).round();
    // In range by the check: `as` saturates anyway, so a huge amount cannot wrap.
    let micros = if micros >= u64::MAX as f64 {
        u64::MAX
    } else {
        micros as u64
    };
    Some((currency.to_ascii_uppercase(), micros))
}

/// How a prompt turn ended when that needs saying: a stable code and its parameters (docs/specs/adapter-protocol.md).
/// `None` for a turn that ended normally or was cancelled.
fn turn_outcome(answer: &Value, said: bool) -> Option<(&'static str, Value)> {
    if let Some(e) = answer.get("error") {
        let code = e.get("code").and_then(Value::as_i64).unwrap_or(0);
        if code == -32800 {
            return None; // ACP Request Cancelled.
        }
        return Some(("adapter.turn_failed", json!({"rpc_code": code.to_string()})));
    }
    match answer
        .pointer("/result/stopReason")
        .and_then(Value::as_str)
        .unwrap_or("")
    {
        "cancelled" => None,
        "end_turn" | "" if !said => Some(("adapter.turn_empty", json!({}))),
        "end_turn" | "" => None,
        other => {
            // The agent's word, kept only if it looks like one of ACP's stop reasons.
            let reason = if other.len() <= 40
                && other.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
            {
                other
            } else {
                "other"
            };
            Some(("adapter.turn_stopped", json!({"stop_reason": reason})))
        }
    }
}

/// ADR-0058: an ACP mode list (`availableModes` of `{id, name, description}`) or model list (`availableModels` of `{modelId, name,
/// description}`) as adapter-protocol options, bounded.
fn acp_options(list: Option<&Value>, id_key: &str, mode: bool) -> Vec<Value> {
    let text =
        |o: &Value, k: &str, max: usize| clip(o.get(k).and_then(Value::as_str).unwrap_or(""), max);
    list.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|o| {
                    let id = o.get(id_key)?.as_str()?;
                    if id.is_empty() || id.len() > OPTION_ID_MAX {
                        return None;
                    }
                    let name = text(o, "name", OPTION_NAME_MAX);
                    let mut v = json!({"id": id, "name": name,
                                       "description": text(o, "description", OPTION_DESCRIPTION_MAX)});
                    // ADR-0090: modes and models alike; a mode that is not clearly one that asks is flagged too (`perm`).
                    let (category, option) = if mode {
                        (Category::Mode, ("mode", "mode"))
                    } else {
                        (Category::Model, ("model", "model"))
                    };
                    let description = o.get("description").and_then(Value::as_str).unwrap_or("");
                    if perm::value_skips(category, option, (id, &name, description)) {
                        v["skipsPermissions"] = json!(true);
                    }
                    Some(v)
                })
                .take(OPTIONS_MAX)
                .collect()
        })
        .unwrap_or_default()
}

/// The most MCP servers passed on to the agent; the node passes one (the agent's mesh server).
const MCP_SERVERS_MAX: usize = 16;

/// `session/start` `mcpServers` (adapter protocol: `{name, command, args}`) in the ACP shape of a stdio MCP server:
/// `{name, command, args, env: []}`. An entry without a name or a command, or with an argument that is not a string, is dropped.
fn acp_mcp_servers(from_node: Option<&Value>) -> Vec<Value> {
    let Some(list) = from_node.and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|m| {
            let name = m
                .get("name")
                .and_then(Value::as_str)
                .filter(|n| !n.is_empty())?;
            let command = m
                .get("command")
                .and_then(Value::as_str)
                .filter(|c| !c.is_empty())?;
            let args = match m.get("args") {
                None | Some(Value::Null) => Vec::new(),
                Some(a) => a
                    .as_array()?
                    .iter()
                    .map(|x| x.as_str().map(str::to_string))
                    .collect::<Option<Vec<_>>>()?,
            };
            Some(json!({"name": name, "command": command, "args": args, "env": []}))
        })
        .take(MCP_SERVERS_MAX)
        .collect()
}

#[derive(Default)]
struct SessionState {
    /// The session's cumulative cost (currency, micro-units).
    cost: Option<(String, u64)>,
    context: (u64, u64),
    model: String,
    mode: String,
}

/// ADR-0090: what the bridge keeps only for a node that said it takes rich chat (`nodeCapabilities` has `chat.rich`). Without it the
/// bridge behaves as before: thinking, tool status, config options and commands are dropped.
#[derive(Default)]
struct Rich {
    on: bool,
    /// The buffered text is the agent's thinking.
    thought: bool,
    /// The agent's config options as last reported (adapter-protocol form), to check what the node asks to set.
    config: Vec<Value>,
    /// The id of the config option the mode (or model) list was built from, when the agent gave no `modes` (or `models`) of its own.
    modes_from: Option<String>,
    models_from: Option<String>,
}

struct Bridge<W: Write> {
    out: W,
    /// The agent's stdin (a buffer in tests, so what the agent was sent can be read on every platform).
    agent: Box<dyn AgentInput>,
    agent_writer_full: bool,
    /// ADR-0101: the last report token given out ([`Self::send_agent_reported`]); 0 is never one.
    next_report: u64,
    /// ADR-0101: the node requests (`approval/resolve`) waiting for the writer's outcome of their line, by report token.
    delivering: HashMap<u64, Delivering>,
    next: u64,
    waiting: HashMap<u64, Waiting>,
    session: Option<String>,
    perms: HashMap<String, Permission>,
    /// What the running turn's open tool calls said of themselves, for a permission request that names only the call.
    calls: ask::Calls,
    text: String,
    text_session: String,
    text_since: Instant,
    initialized: bool,
    can_load: bool,
    /// ADR-0154 Amendment A: started with [`STRICT_RESUME_FLAG`]: a resume is a `session/load` of that exact id or nothing, never a
    /// `session/new` in its place.
    strict_resume: bool,
    /// The agent takes stdio MCP servers in `session/new` and `session/load`. ACP requires every agent to, so this is true unless
    /// the agent's `initialize` says `mcpCapabilities.stdio: false`.
    mcp_stdio: bool,
    image_prompts: bool,
    /// ADR-0092 decision 4 (t-591): the sign-in methods the agent's `initialize` listed (`authMethods`), said to the node when the agent
    /// answers its new session with `auth_required` ([`Self::sign_in_required`]).
    sign_in: Vec<SignIn>,
    /// t-606: the node signs agents in (its `initialize` named `agent.sign_in.v1`): the bridge offers terminal sign-in to the agent, tells
    /// the node the methods (`auth/required`) and takes `auth/authenticate`.
    sign_in_node: bool,
    /// The agent's own program and arguments, for a terminal sign-in method's command ([`Self::sign_in_required`]).
    agent_argv: Vec<String>,
    /// Something reached the node during the current turn (text, a tool call, a plan, a diff, an approval).
    said: bool,
    session_state: HashMap<String, SessionState>,
    /// ADR-0058: the modes and models offered by the active session.
    modes: Vec<Value>,
    models: Vec<Value>,
    /// The agent's stderr, how much of it there was when the current turn began, and the bridge's own home folder (if it has one).
    stderr: Arc<Mutex<Kept>>,
    turn_mark: u64,
    silence: Silence,
    home: Option<String>,
    rich: Rich,
}

/// t-15575: the running turn's silence: since when the agent sent nothing, how much of its stderr there was then (`None` until it is
/// first looked at, so a message of the agent's costs no read), when it is looked at next, and whether this turn already had its notice.
struct Silence {
    since: Instant,
    mark: Option<u64>,
    look: Instant,
    told: bool,
}

impl Silence {
    fn new(now: Instant) -> Self {
        Self {
            since: now,
            mark: None,
            look: now,
            told: false,
        }
    }

    /// The agent sent something.
    fn broken(&mut self, now: Instant) {
        *self = Self {
            told: self.told,
            ..Self::new(now)
        };
    }
}

impl<W: Write> Bridge<W> {
    /// What the agent wrote to stderr during the current turn, as a report (scrubbed and size-limited like an exit's tail). What it
    /// wrote before it answered is either kept already or still waits in the pipe, which is taken here under the same lock (t-12371:
    /// no wait for the reading thread, which never holds bytes outside the lock).
    fn turn_stderr(&self) -> (String, Vec<usize>) {
        take_all(&self.stderr, STDERR_ROUND, |k| {
            stderr_tail_at(k.since(self.turn_mark), self.home.as_deref())
        })
    }

    /// t-15575: an agent whose service cannot be reached may try again for good and say so only on its stderr (opencode 1.x): its turn
    /// then looks like work. Said once a turn, as a notice: the turn, the state and the agent are left alone. Not while a tool runs (its
    /// silence is the tool's) or the person is asked something.
    fn look_at_silence(&mut self, now: Instant) -> io::Result<()> {
        if self.silence.told || now < self.silence.look {
            return Ok(());
        }
        self.silence.look = now + SILENT_LOOK;
        if !self.prompt_open() || self.cancel_open() || !self.perms.is_empty() || self.calls.any() {
            self.silence.broken(now);
            // `broken` asks for a look at once; nothing is to be seen here before the next one (and [`Self::rest`] would not rest).
            self.silence.look = now + SILENT_LOOK;
            return Ok(());
        }
        let Some(mark) = self.silence.mark else {
            self.silence.mark = Some(self.stderr_mark());
            return Ok(());
        };
        if now.saturating_duration_since(self.silence.since) < SILENT_AFTER {
            return Ok(());
        }
        // The clean-up only for errors that are said: this is looked at every second while an agent thinks.
        let said = take_all(&self.stderr, STDERR_ROUND, |k| {
            let wrote = k.since(mark);
            let errors = String::from_utf8_lossy(wrote)
                .lines()
                .filter(|l| names_a_failure(l))
                .count();
            (errors >= SILENT_ERRORS).then(|| stderr_tail_at(wrote, self.home.as_deref()))
        });
        let Some((tail, places)) = said.filter(|(tail, _)| !tail.is_empty()) else {
            return Ok(());
        };
        self.silence.told = true;
        self.notice_cut(
            "adapter.agent_silent",
            &json!({"stderr_tail": tail}),
            "stderr_tail",
            &places,
        )
    }

    /// How much the agent has written to stderr until now, all of what already waits in the pipe included (t-12371), for a turn's
    /// `turn_mark`. A read of the pipe that never waits: a normal turn's start only gains a system call.
    fn stderr_mark(&self) -> u64 {
        take_all(&self.stderr, STDERR_ROUND, |k| k.total)
    }

    fn send_node(&mut self, v: &Value) -> io::Result<()> {
        write_line(&mut self.out, v)
    }

    fn note(&mut self, method: &str, params: Value) -> io::Result<()> {
        self.send_node(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    fn reply(&mut self, id: &Value, result: Value) -> io::Result<()> {
        self.send_node(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    fn state(&mut self, s: &str) -> io::Result<()> {
        self.state_because(s, "")
    }

    /// A state with a stable reason code in its diagnostic `message` (never text).
    fn state_because(&mut self, s: &str, reason: &str) -> io::Result<()> {
        let sid = self.session.clone().unwrap_or_default();
        // The adapter protocol carries `AgentState` as its proto JSON name; the node reads anything else as unknown.
        let mut p = json!({"sessionId": sid, "state": format!("AGENT_STATE_{s}")});
        if !reason.is_empty() {
            p["message"] = json!(reason);
        }
        self.note("state/update", p)
    }

    /// A `log` line carrying a stable reason: `{"code": ..., "params": {...}}` as its message.
    fn log_reason(&mut self, level: &str, code: &str, params: &Value) -> io::Result<()> {
        let message = json!({"code": code, "params": params}).to_string();
        self.note(
            "log",
            json!({"level": format!("LOG_LEVEL_{level}"), "message": message}),
        )
    }

    /// ADR-0058: a reason as a notice in the conversation. It does not count as the agent saying something.
    fn notice(&mut self, code: &str, params: &Value) -> io::Result<()> {
        self.notice_cut(code, params, "", &[])
    }

    /// [`Self::notice`] whose parameter `key` was cut at `places` (ADR-0111: a stderr tail, [`stderr_tail_at`]), reported to a node
    /// that reads rich items (as in [`Self::append`]).
    fn notice_cut(
        &mut self,
        code: &str,
        params: &Value,
        key: &str,
        places: &[usize],
    ) -> io::Result<()> {
        let sid = self.session.clone().unwrap_or_default();
        let mut p =
            json!({"sessionId": sid, "notice": {"code": code, "params": notice_params(params)}});
        if self.rich.on && !places.is_empty() && params.get(key).is_some() {
            let field = format!("/notice/params/{}", pointer_token(key));
            p["cuts"] = places
                .iter()
                .take(crate::host::MAX_ITEM_CUTS)
                .map(|at| json!({"field": field, "at": at}))
                .collect();
        }
        self.note("chat/append", p)
    }

    /// ADR-0058: what the agent offers and uses, sent whenever it changes.
    fn options(&mut self) -> io::Result<()> {
        let Some(sid) = self.session.as_deref() else {
            return Ok(());
        };
        let (mode, model) = self
            .session_state
            .get(sid)
            .map(|state| (state.mode.as_str(), state.model.as_str()))
            .unwrap_or_default();
        self.note(
            "session/options",
            json!({"sessionId": sid, "modes": &self.modes, "models": &self.models, "currentMode": mode, "currentModel": model}),
        )
    }

    /// The agent saying something: `item` with the places the bridge cut its strings (ADR-0111).
    fn chat(&mut self, item: Value, cuts: Cuts, replay_id: Option<&str>) -> io::Result<()> {
        self.said = true;
        let sid = replay_id.or(self.session.as_deref()).unwrap_or_default();
        let mut p = item;
        p["sessionId"] = json!(sid);
        self.append(p, cuts)
    }

    /// A `chat/append` of an item made from the agent's content, kept within the node's line limit (audit F54, [`fit_line`]), with
    /// every place the bridge cut its strings, those of `cuts` and those of `fit_line` (ADR-0111), for a node that reads rich items
    /// (one that does not predates ADR-0111 and is served byte for byte as before ADR-0090).
    fn append(&mut self, params: Value, cuts: Cuts) -> io::Result<()> {
        match fit_line(params, self.rich.on.then_some(cuts)) {
            Ok(line) => {
                writeln!(self.out, "{line}")?;
                self.out.flush()
            }
            // Not reached with ids within `SESSION_ID_MAX`; if it were, the item is dropped with a stable reason, not sent too long.
            Err(bytes) => self.log_reason(
                "WARN",
                "adapter.line_too_long",
                &json!({"method": "chat/append", "bytes": bytes.to_string()}),
            ),
        }
    }

    fn flush_text(&mut self) -> io::Result<()> {
        if self.text.is_empty() {
            return Ok(());
        }
        let t = std::mem::take(&mut self.text);
        let sid = std::mem::take(&mut self.text_session);
        if std::mem::take(&mut self.rich.thought) {
            // Thinking is not the agent saying something: a turn of nothing else is still an empty turn.
            let mut p = json!({"thought": {"text": t}});
            p["sessionId"] = json!(sid);
            return self.append(p, Cuts::new());
        }
        self.chat(json!({"text": {"text": t}}), Cuts::new(), Some(&sid))
    }

    fn flush_on_node_eof(&mut self) -> io::Result<()> {
        match self.flush_text() {
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
            result => result,
        }
    }

    /// Queue a line to the agent. If its writer has fallen behind, the dispatcher ends the agent via the normal exit path.
    /// A broken pipe is reported when the agent's output ends, with its own exit status and stderr.
    fn send_agent(&mut self, v: &Value) -> bool {
        if self.agent_writer_full {
            return false;
        }
        match write_line(&mut self.agent, v) {
            Ok(()) => true,
            Err(e) => {
                self.agent_writer_full = e.kind() == io::ErrorKind::WouldBlock;
                false
            }
        }
    }

    /// ADR-0101 (Codex review of PR #1007): [`Self::send_agent`] for a line whose delivery the node is told about: the caller answers
    /// the node only once the line was written to the agent (now for [`Delivery::Done`], on [`Ev::Written`] for
    /// [`Delivery::Pending`]).
    fn send_agent_reported(&mut self, v: &Value) -> Delivery {
        if self.agent_writer_full {
            return Delivery::Failed;
        }
        self.next_report += 1;
        let token = self.next_report;
        match writeln!(self.agent, "{v}").and_then(|()| self.agent.flush_reported(token)) {
            Ok(true) => Delivery::Pending(token),
            Ok(false) => Delivery::Done,
            Err(e) => {
                self.agent_writer_full = e.kind() == io::ErrorKind::WouldBlock;
                Delivery::Failed
            }
        }
    }

    /// The node's request `id` sent the agent something that did not reach it.
    fn undelivered(&mut self, id: &Value) -> io::Result<()> {
        self.send_node(&json!({"jsonrpc": "2.0", "id": id,
            "error": {"code": -32603, "message": "adapter.approval_undelivered"}}))
    }

    /// ADR-0101: the writer's outcome for the line of report `token`: the node request waiting for it is answered (success only when
    /// the line was written to the agent and flushed).
    fn written(&mut self, token: u64, ok: bool) -> io::Result<()> {
        let Some(d) = self.delivering.remove(&token) else {
            return Ok(());
        };
        if ok {
            self.reply(&d.node_id, json!({}))
        } else {
            self.undelivered(&d.node_id)
        }
    }

    /// t-19512: how long nothing is due by time: joined text goes out after [`JOIN`], an answer's delivery is given up at its `by`, and a
    /// turn's silence is looked at every [`SILENT_LOOK`]. Between turns an agent's bridge has none of these and wakes no machine.
    fn rest(&self, now: Instant) -> Duration {
        let text = (!self.text.is_empty()).then(|| self.text_since + JOIN);
        let silence = (!self.silence.told && self.prompt_open()).then_some(self.silence.look);
        let due = self.delivering.values().map(|d| d.by);
        due.chain(text)
            .chain(silence)
            .map(|at| at.saturating_duration_since(now))
            .fold(REST, Duration::min)
            .max(LEAST_REST)
    }

    /// ADR-0101: takes every node request whose line waited longer than [`DELIVER_WAIT`] for the writer's report, oldest first. The
    /// caller ends the agent before [`Self::unconfirmed`] tells the node, so an answer whose delivery was not confirmed cannot reach a
    /// running agent after the node heard it failed.
    fn take_overdue(&mut self, now: Instant) -> Vec<Value> {
        let mut late: Vec<u64> = self
            .delivering
            .iter()
            .filter(|(_, d)| now >= d.by)
            .map(|(t, _)| *t)
            .collect();
        late.sort_unstable();
        late.iter()
            .filter_map(|t| self.delivering.remove(t).map(|d| d.node_id))
            .collect()
    }

    /// ADR-0101: the node requests [`Self::take_overdue`] took get `adapter.approval_undelivered` (delivery not confirmed; the agent was
    /// ended first).
    fn unconfirmed(&mut self, ids: &[Value]) -> io::Result<()> {
        for id in ids {
            self.undelivered(id)?;
        }
        Ok(())
    }

    fn ask_agent(&mut self, method: &str, params: Value, waiting: Waiting) {
        self.try_ask_agent(method, params, waiting, false);
    }

    fn try_ask_agent(
        &mut self,
        method: &str,
        params: Value,
        waiting: Waiting,
        image: bool,
    ) -> bool {
        self.next += 1;
        let mut line = json!({"jsonrpc": "2.0", "id": self.next, "method": method});
        line["params"] = params;
        let sent = if image {
            !self.agent_writer_full
                && writeln!(self.agent, "{line}")
                    .and_then(|()| self.agent.flush_image())
                    .is_ok()
        } else {
            self.send_agent(&line)
        };
        if sent {
            self.waiting.insert(self.next, waiting);
        }
        sent
    }

    fn tell_agent(&mut self, method: &str, params: Value) {
        self.send_agent(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// Whether a cancelled `session/prompt` still waits for the agent's answer. Until it answered, every permission request is
    /// refused: ACP names the session in one, not the prompt, so it may be the stopped turn's.
    fn cancel_open(&self) -> bool {
        self.waiting.values().any(|w| {
            matches!(
                w,
                Waiting::Prompt {
                    cancelling: true,
                    ..
                }
            )
        })
    }

    /// Whether a `session/prompt` that was not cancelled still waits for the agent's answer (a turn is running).
    fn prompt_open(&self) -> bool {
        self.waiting.values().any(|w| {
            matches!(
                w,
                Waiting::Prompt {
                    cancelling: false,
                    ..
                }
            )
        })
    }

    fn cancel_permission(&mut self, request: Value) {
        self.send_agent(&json!({"jsonrpc": "2.0", "id": request,
            "result": {"outcome": {"outcome": "cancelled"}}}));
    }

    /// Forgets every pending permission, answering each `cancelled` first: the agent still waits for those answers.
    fn cancel_permissions(&mut self) {
        // The calls end with their turn (or session) too.
        self.calls.clear();
        for permission in std::mem::take(&mut self.perms).into_values() {
            self.cancel_permission(permission.request);
        }
    }

    /// The agent's output ended and it exited (`exit_code` when known). Every request the node still waits for is answered with
    /// `adapter.agent_exited` and the stage it was in; a `log` line says the same, so an exit in the middle of a turn or while
    /// idle is reported too.
    fn agent_gone(
        &mut self,
        exit_code: Option<i32>,
        stderr_tail: &str,
        tail_places: &[usize],
    ) -> io::Result<()> {
        self.flush_text()?;
        // ADR-0101: an answer whose write was not confirmed before the agent ended is not said to have reached it.
        let mut delivering: Vec<(u64, Delivering)> = self.delivering.drain().collect();
        delivering.sort_by_key(|(t, _)| *t);
        for (_, d) in delivering {
            self.undelivered(&d.node_id)?;
        }
        let mut waiting: Vec<(u64, Waiting)> = self.waiting.drain().collect();
        waiting.sort_by_key(|(n, _)| *n);
        let stage_of = |w: &Waiting| match w {
            Waiting::Initialize { .. } => "initialize",
            Waiting::NewSession { .. } | Waiting::Authenticate { .. } => "session",
            Waiting::Prompt { .. } => "turn",
            Waiting::SetOption { .. } | Waiting::SetConfig { .. } => "option",
        };
        let stage = ["initialize", "session", "turn", "option"]
            .into_iter()
            .find(|s| waiting.iter().any(|(_, w)| stage_of(w) == *s))
            .unwrap_or(if self.session.is_some() {
                "idle"
            } else if self.initialized {
                "session"
            } else {
                "start"
            });
        let params = |stage: &str| {
            let mut p = json!({"stage": stage, "stderr_tail": stderr_tail});
            if let Some(c) = exit_code {
                p["exit_code"] = json!(c.to_string());
            }
            p
        };
        for (_, w) in &waiting {
            if let Waiting::Initialize { node_id }
            | Waiting::NewSession { node_id, .. }
            | Waiting::SetOption { node_id, .. }
            | Waiting::SetConfig { node_id, .. }
            | Waiting::Authenticate { node_id } = w
            {
                if !node_id.is_null() {
                    let data =
                        json!({"code": "adapter.agent_exited", "params": params(stage_of(w))});
                    self.send_node(&json!({"jsonrpc": "2.0", "id": node_id,
                        "error": {"code": -32000, "message": "the agent exited", "data": data}}))?;
                }
            }
        }
        self.notice_cut(
            "adapter.agent_exited",
            &params(stage),
            "stderr_tail",
            tail_places,
        )?;
        self.log_reason("ERROR", "adapter.agent_exited", &params(stage))
    }

    /// A request the node sent after the agent was gone, answered with `adapter.agent_exited` for the stage it asks for. True once
    /// a request was answered.
    fn answer_late(&mut self, msg: &Value, exit_code: Option<i32>, tail: &str) -> io::Result<bool> {
        let Some(id) = msg.get("id").filter(|id| !id.is_null()).cloned() else {
            return Ok(false);
        };
        let Some(method) = msg.get("method").and_then(Value::as_str) else {
            return Ok(false);
        };
        let stage = match method {
            "initialize" => "initialize",
            "session/start" => "session",
            _ => "start",
        };
        let mut p = json!({"stage": stage, "stderr_tail": tail});
        if let Some(c) = exit_code {
            p["exit_code"] = json!(c.to_string());
        }
        let data = json!({"code": "adapter.agent_exited", "params": p});
        self.send_node(&json!({"jsonrpc": "2.0", "id": id,
            "error": {"code": -32000, "message": "the agent exited", "data": data}}))?;
        Ok(true)
    }

    /// The agent answered its own `initialize` or `session/new` with an error. The node's request is answered with
    /// `adapter.agent_refused`, and a notice says the same with the agent's error code and its message (scrubbed and cut like a
    /// stderr tail), so a restart that fails this way is visible in the conversation: opencode 2.x, for one, answers `session/new` with
    /// -32603 `ServiceUnavailableError` when its background service (`opencode service`) is not running.
    fn refused(&mut self, node_id: &Value, stage: &str, answer: &Value) -> io::Result<()> {
        let rpc_code = answer
            .pointer("/error/code")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let message = answer
            .pointer("/error/message")
            .and_then(Value::as_str)
            .unwrap_or("");
        let (detail, places) = stderr_tail_at(message.as_bytes(), self.home.as_deref());
        self.refused_because(node_id, stage, rpc_code, (&detail, &places))
    }

    /// ADR-0092 decision 4 (t-591): the agent answered its new session with `auth_required`. The node is told
    /// `agent.sign_in_required`: the methods the agent offers (`methods`), `how` and `command`. `how` is `terminal` with the `command`
    /// that signs it in on this machine (the agent's own command line with a terminal method's arguments) only when that command can be
    /// shown exactly ([`shown_command`]); otherwise `agent` with no command (the agent's own sign-in, as its documentation says), never
    /// a cut command. A notice says the same. Nothing is signed in from here: that is the person's, on the machine.
    fn sign_in_required(&mut self, node_id: &Value) -> io::Result<()> {
        let methods = self
            .sign_in
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let command = self
            .sign_in
            .iter()
            .filter(|m| m.terminal)
            .find_map(|m| shown_command(&self.agent_argv, m.args.as_ref()?));
        let how = if command.is_some() {
            "terminal"
        } else {
            "agent"
        };
        let params =
            json!({"methods": methods, "how": how, "command": command.unwrap_or_default()});
        // t-606: a node that signs agents in gets every method it could run, exactly as listed (values included: they stay on the
        // node), before the refusal.
        if self.sign_in_node {
            let methods: Vec<Value> = self
                .sign_in
                .iter()
                .filter(|m| !m.id.is_empty())
                .filter_map(|m| {
                    let (args, env) = m.raw.as_ref()?;
                    let env: serde_json::Map<String, Value> =
                        env.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
                    Some(json!({"id": m.id, "name": m.name, "description": m.description,
                        "type": if m.terminal { "terminal" } else { "agent" }, "args": args, "env": env}))
                })
                .collect();
            self.note("auth/required", json!({ "methods": methods }))?;
        }
        self.notice("agent.sign_in_required", &params)?;
        if node_id.is_null() {
            return Ok(());
        }
        let data = json!({"code": "agent.sign_in_required", "params": params});
        self.send_node(&json!({"jsonrpc": "2.0", "id": node_id,
            "error": {"code": -32000, "message": "the agent needs signing in on this machine", "data": data}}))
    }

    /// [`Self::refused`] with the notice's `rpc_code` and `detail` (and where the detail was cut) given: `0` and a stable reason when
    /// the agent's answer was not an error but cannot be used (a session id longer than `SESSION_ID_MAX`, `session_id_too_long`).
    fn refused_because(
        &mut self,
        node_id: &Value,
        stage: &str,
        rpc_code: i64,
        (detail, places): (&str, &[usize]),
    ) -> io::Result<()> {
        self.notice_cut(
            "adapter.agent_refused",
            &json!({"stage": stage, "rpc_code": rpc_code.to_string(), "detail": detail}),
            "detail",
            places,
        )?;
        if node_id.is_null() {
            return Ok(());
        }
        let data = json!({"code": "adapter.agent_refused", "params": {"stage": stage}});
        self.send_node(&json!({"jsonrpc": "2.0", "id": node_id,
            "error": {"code": -32000, "message": "the agent refused to start", "data": data}}))
    }

    /// ADR-0058: the node's `session/set_option`. Only an id the agent offered is passed on; anything else is refused here.
    fn set_option(&mut self, id: Option<Value>, params: &Value) -> io::Result<()> {
        let node_id = id.unwrap_or(Value::Null);
        let mode = match params.get("kind") {
            Some(Value::String(k)) if k == "SESSION_OPTION_KIND_MODE" => Some(true),
            Some(Value::String(k)) if k == "SESSION_OPTION_KIND_MODEL" => Some(false),
            Some(Value::Number(n)) if n.as_u64() == Some(1) => Some(true),
            Some(Value::Number(n)) if n.as_u64() == Some(2) => Some(false),
            _ => None,
        };
        let want = params
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let offered = |list: &[Value]| list.iter().any(|o| o["id"].as_str() == Some(want.as_str()));
        let ok = match mode {
            Some(true) => offered(&self.modes),
            Some(false) => offered(&self.models),
            None => false,
        };
        let (Some(mode), Some(sid), true) = (mode, self.session.clone(), ok) else {
            if !node_id.is_null() {
                let data = json!({"code": "adapter.option_refused", "params": {"id": want}});
                self.send_node(&json!({"jsonrpc": "2.0", "id": node_id,
                    "error": {"code": -32602, "message": "not offered", "data": data}}))?;
            }
            return Ok(());
        };
        let from_config = if mode {
            self.rich.modes_from.clone()
        } else {
            self.rich.models_from.clone()
        };
        let (method, params) = match from_config {
            // The agent gave no mode (or model) list of its own: the list is its config option, set the way ACP sets one.
            Some(config_id) => (
                "session/set_config_option",
                json!({"sessionId": sid, "configId": config_id, "value": want}),
            ),
            None if mode => (
                "session/set_mode",
                json!({"sessionId": sid, "modeId": want}),
            ),
            None => (
                "session/set_model",
                json!({"sessionId": sid, "modelId": want}),
            ),
        };
        self.ask_agent(
            method,
            params,
            Waiting::SetOption {
                node_id,
                session_id: sid,
                mode,
                id: want.clone(),
            },
        );
        Ok(())
    }

    /// ADR-0090: the node's `session/set_config`. Only an option and a value the agent reported are passed on; anything else is
    /// refused here with `adapter.option_refused`.
    fn set_config(&mut self, id: Option<Value>, params: &Value) -> io::Result<()> {
        let node_id = id.unwrap_or(Value::Null);
        let text = |k: &str| {
            params
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let (config_id, value) = (text("configId"), text("value"));
        let acp_value = self
            .rich
            .config
            .iter()
            .find(|o| o["id"].as_str() == Some(config_id.as_str()))
            .and_then(|o| {
                if o["type"] == "boolean" {
                    match value.as_str() {
                        "true" => Some(json!({"type": "boolean", "value": true})),
                        "false" => Some(json!({"type": "boolean", "value": false})),
                        _ => None,
                    }
                } else if o["choices"]
                    .as_array()
                    .is_some_and(|c| c.iter().any(|c| c["id"].as_str() == Some(value.as_str())))
                {
                    Some(json!({"value": value}))
                } else {
                    None
                }
            });
        let (Some(acp_value), Some(sid)) =
            (acp_value.filter(|_| self.rich.on), self.session.clone())
        else {
            if !node_id.is_null() {
                let data = json!({"code": "adapter.option_refused", "params": {"id": config_id}});
                self.send_node(&json!({"jsonrpc": "2.0", "id": node_id,
                    "error": {"code": -32602, "message": "not offered", "data": data}}))?;
            }
            return Ok(());
        };
        let mut p = json!({"sessionId": sid, "configId": config_id});
        if let (Some(m), Some(v)) = (p.as_object_mut(), acp_value.as_object()) {
            m.extend(v.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        self.ask_agent(
            "session/set_config_option",
            p,
            Waiting::SetConfig {
                node_id,
                session_id: sid,
                id: config_id,
                value,
            },
        );
        Ok(())
    }

    /// ADR-0090: the mode and model lists of the older API, built from the agent's config options when the agent gave no list of its
    /// own (the ACP spec has agents send both during the transition; an agent that sends only config options still gets a mode and
    /// a model switch). Only for a node that takes rich chat, so a node without it sees what it always saw.
    fn derive_from_config(&mut self) {
        if !self.rich.on {
            return;
        }
        let Some(sid) = self.session.clone() else {
            return;
        };
        let find = |config: &[Value], category: &str| {
            config
                .iter()
                .find(|o| o["category"] == category && o["type"] == "select")
                .cloned()
        };
        let state = self.session_state.entry(sid).or_default();
        if self.modes.is_empty() || self.rich.modes_from.is_some() {
            match find(&self.rich.config, "mode") {
                Some(o) => {
                    self.modes = o["choices"].as_array().cloned().unwrap_or_default();
                    self.rich.modes_from = o["id"].as_str().map(str::to_string);
                    state.mode = o["current"].as_str().unwrap_or("").to_string();
                }
                None => {
                    if self.rich.modes_from.take().is_some() {
                        self.modes.clear();
                    }
                }
            }
        }
        if self.models.is_empty() || self.rich.models_from.is_some() {
            match find(&self.rich.config, "model") {
                Some(o) => {
                    self.models = o["choices"].as_array().cloned().unwrap_or_default();
                    self.rich.models_from = o["id"].as_str().map(str::to_string);
                    state.model = clip(o["current"].as_str().unwrap_or(""), MODEL_MAX);
                }
                None => {
                    if self.rich.models_from.take().is_some() {
                        self.models.clear();
                    }
                }
            }
        }
    }

    /// ADR-0090: the agent's config options changed (a reply to `session/new`, `session/set_config_option` or a
    /// `config_option_update`): remembered, and reported to the node together with the lists built from them.
    fn config_changed(&mut self, list: Option<&Value>) -> io::Result<()> {
        if !self.rich.on {
            return Ok(());
        }
        self.config_replaced(acp_config(list))
    }

    /// [`Self::config_changed`] for options already in the adapter-protocol form.
    fn config_replaced(&mut self, config: Vec<Value>) -> io::Result<()> {
        self.rich.config = config;
        self.derive_from_config();
        let Some(sid) = self.session.clone() else {
            return Ok(());
        };
        self.note(
            "session/config",
            json!({"sessionId": sid, "options": &self.rich.config}),
        )?;
        if self.rich.modes_from.is_some() || self.rich.models_from.is_some() {
            self.options()?;
        }
        Ok(())
    }

    /// What the bridge declares to the node. The ADR-0090 ones only to a node that said `chat.rich`: `thought`, `tool_status`,
    /// `plan_status`, `config`, `commands`, and `turns` (the bridge reports `working` at the start of every prompt turn and `idle` at
    /// its end, which is what lets the node queue a prompt behind a turn); and to such a node `chat.cuts` (ADR-0111).
    fn capabilities(&self) -> Vec<&'static str> {
        let mut c = vec![
            "chat",
            "approvals",
            // ADR-0101: `approval/request` carries `scopes`, and a plain Allow is never answered with a remembered option.
            "approval_scopes",
            "plan",
            "diff",
            "cancel",
            "usage",
            "set_mode",
            "set_model",
        ];
        if self.image_prompts {
            c.push("prompt_images");
        }
        if self.rich.on {
            c.extend([
                "thought",
                "tool_status",
                "plan_status",
                "config",
                "commands",
                "turns",
                // ADR-0111: every place the bridge removes text from a string of a `chat/append` item is reported in its `cuts`. A
                // node without `chat.rich` predates it and is served as before ADR-0090, byte for byte.
                crate::host::CHAT_CUTS,
            ]);
        }
        c
    }
}

/// #1150 (ADR-0092): `agora acp-bridge --runner-cwd DIR -- AGENT...` starts the agent's command in `DIR` instead of the bridge's own
/// working folder (the agent's worktree). The node passes it for an ACP registry kind that starts through a package runner (`npx`,
/// `uvx`), so the runner never reads package-manager configuration from the project; the session's folder still reaches the agent as
/// ACP's `cwd`.
pub const RUNNER_CWD_FLAG: &str = "--runner-cwd";

/// ADR-0154 Amendment A: `agora acp-bridge --strict-resume -- AGENT...` is how the node starts the bridge for a conversation a person
/// picked, and for its restarts: a `session/start` with `resumeSessionId` to an agent that does not offer `loadSession` is refused
/// (`adapter.agent_refused`, `stage` `session`, `detail` `load_session_unsupported`), never answered with a new conversation. A load
/// the agent refuses is refused either way.
pub const STRICT_RESUME_FLAG: &str = "--strict-resume";

/// How `agora acp-bridge` was started: [`RUNNER_CWD_FLAG`] and [`STRICT_RESUME_FLAG`].
#[derive(Debug, Default, Clone)]
pub struct Options {
    pub agent_cwd: Option<std::path::PathBuf>,
    pub strict_resume: bool,
}

/// Runs the bridge until the node asks it to stop, closes its input, or the agent exits. `agent` is the ACP agent's command line.
pub fn run<R, W>(agent: &[String], input: R, output: W) -> io::Result<()>
where
    R: Read + Send + 'static,
    W: Write,
{
    run_with(agent, &Options::default(), input, output)
}

/// [`run`], with the agent's command started in `agent_cwd` when one is given ([`RUNNER_CWD_FLAG`]); otherwise in the bridge's own
/// working folder.
pub fn run_in<R, W>(
    agent: &[String],
    agent_cwd: Option<&std::path::Path>,
    input: R,
    output: W,
) -> io::Result<()>
where
    R: Read + Send + 'static,
    W: Write,
{
    let options = Options {
        agent_cwd: agent_cwd.map(std::path::Path::to_path_buf),
        strict_resume: false,
    };
    run_with(agent, &options, input, output)
}

/// [`run_in`] with every start option ([`Options`]).
pub fn run_with<R, W>(agent: &[String], options: &Options, input: R, output: W) -> io::Result<()>
where
    R: Read + Send + 'static,
    W: Write,
{
    let agent_cwd = options.agent_cwd.as_deref();
    let (program, args) = agent
        .split_first()
        .ok_or_else(|| io::Error::other("no agent command"))?;
    // A Windows `.cmd` shim (`npx`, which registry agents use) is started by its full path; elsewhere the name is unchanged.
    let mut command = Command::new(agora_platform::program_path(program, None));
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = agent_cwd {
        command.current_dir(dir);
    }
    let mut child = command.spawn()?;
    let (stdin, stdout, stderr) =
        match (child.stdin.take(), child.stdout.take(), child.stderr.take()) {
            (Some(i), Some(o), Some(e)) => (i, o, e),
            _ => {
                let _ = child.kill();
                return Err(io::Error::other("agent pipes missing"));
            }
        };
    let kept = Arc::new(Mutex::new(Kept::default()));
    let stderr_done = match keep_stderr(stderr, Arc::clone(&kept)) {
        Ok(done) => done,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
    };
    let (tx, rx) = sync_channel(INPUT_QUEUE);
    lines(input, Ev::Node, false, tx.clone());
    lines(stdout, Ev::Agent, true, tx.clone());
    let mut b = Bridge {
        out: output,
        agent: Box::new(AgentWriter::start(stdin, tx)),
        agent_writer_full: false,
        next_report: 0,
        delivering: HashMap::new(),
        next: 0,
        waiting: HashMap::new(),
        session: None,
        perms: HashMap::new(),
        calls: ask::Calls::default(),
        text: String::new(),
        text_session: String::new(),
        text_since: Instant::now(),
        initialized: false,
        can_load: false,
        strict_resume: options.strict_resume,
        mcp_stdio: true,
        image_prompts: false,
        sign_in: Vec::new(),
        sign_in_node: false,
        agent_argv: agent.to_vec(),
        said: false,
        session_state: HashMap::new(),
        modes: Vec::new(),
        models: Vec::new(),
        stderr: Arc::clone(&kept),
        turn_mark: 0,
        silence: Silence::new(Instant::now()),
        rich: Rich::default(),
        home: std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .ok(),
    };
    let result = (|| -> io::Result<Option<Value>> {
        let failure = loop {
            match rx.recv_timeout(b.rest(Instant::now())) {
                Ok(Ev::Node(Input::Line(line))) => {
                    if let Ok(m) = serde_json::from_slice(&line) {
                        if let ControlFlow::Break(id) = b.handle_node(&m)? {
                            return Ok(id);
                        }
                    }
                }
                Ok(Ev::Agent(Input::Line(line))) => {
                    // The agent can print noise on stdout. Malformed JSON and non-UTF-8 lines are ignored.
                    if let Ok(m) = serde_json::from_slice(&line) {
                        b.silence.broken(Instant::now());
                        b.handle_agent(&m)?;
                    }
                }
                Ok(Ev::Node(Input::Gone)) => return Ok(None),
                Ok(Ev::Node(Input::TooLong | Input::Dropped(_))) => {
                    return Err(io::ErrorKind::InvalidData.into())
                }
                Ok(Ev::Agent(Input::Gone)) => break None,
                // Nothing is lost yet by ending an agent that cannot even begin.
                Ok(Ev::Agent(Input::TooLong)) if !b.initialized => {
                    break Some(io::ErrorKind::InvalidData)
                }
                Ok(Ev::Agent(Input::TooLong)) => b.silence.broken(Instant::now()),
                Ok(Ev::Agent(Input::Dropped(long))) => {
                    b.silence.broken(Instant::now());
                    b.too_long(long)?;
                }
                Ok(Ev::Written(token, ok)) => b.written(token, ok)?,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(None),
            }
            if b.agent_writer_full {
                break Some(io::ErrorKind::WouldBlock);
            }
            let late = b.take_overdue(Instant::now());
            if !late.is_empty() {
                // End the agent before the node hears the answer failed: expiry does not prove nothing reached it.
                let _ = child.kill();
                b.unconfirmed(&late)?;
                break Some(io::ErrorKind::TimedOut);
            }
            if !b.text.is_empty() && b.text_since.elapsed() >= JOIN {
                b.flush_text()?;
            }
            b.look_at_silence(Instant::now())?;
        };
        if failure.is_some() {
            let _ = child.kill();
        }
        let code = wait_briefly(&mut child);
        // The rest of its stderr, unless something it started still holds the stream open.
        let _ = stderr_done.recv_timeout(STDERR_END_WAIT);
        let raw = kept.lock().unwrap_or_else(|e| e.into_inner()).buf.clone();
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .ok();
        let (tail, places) = stderr_tail_at(&raw, home.as_deref());
        b.agent_gone(code, &tail, &places)?;
        // The node's initialize or session/start may still be on its way. Give it the exit reason too.
        if b.session.is_none() {
            let end = Instant::now() + LATE_REQUEST_WAIT;
            while let Some(left) = end.checked_duration_since(Instant::now()) {
                match rx.recv_timeout(left) {
                    Ok(Ev::Node(Input::Line(line))) => {
                        if let Ok(m) = serde_json::from_slice(&line) {
                            if b.answer_late(&m, code, &tail)? {
                                break;
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
        }
        // t-6430: an agent that ended by itself with status 0 after its session began ends the bridge with 0 too: its session's own
        // end, which the node does not restart (the adapter protocol). Any other end (one before a session, a non-zero status, a signal)
        // is a failure, as before.
        if failure.is_none() && code == Some(0) && b.session.is_some() {
            return Ok(None);
        }
        Err(failure.map_or_else(|| io::Error::other("the agent exited"), io::Error::from))
    })();
    drop(rx);
    let _ = child.kill();
    let reaped = child.wait();
    let Some(id) = result? else {
        return b.flush_on_node_eof();
    };
    // The host may kill the bridge as soon as it sees the reply.
    reaped?;
    b.reply(&id, json!({}))
}

#[cfg(test)]
mod tests;
