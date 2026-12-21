//! ADR-0190 slice 5: a fake host, a terminal agent that speaks the host protocol, for the node's tests (never a real WrongStack).
//!
//! - `--version --json`: the probe's answer (ADR-0190 decision 1). `AGORA_FAKE_HOST_PROBE` gives it verbatim, or one of the words
//!   `notjson`, `long` (more than 64 KiB), `hang` (sleeps 30 s), `fail` (exit 1); unset, a version 1 host that also lists 2.
//! - Any start whose arguments hold `--from-agora` (a manifest's `[host] args`) is host mode: it reports on `$AGORA_AGENT_SOCKET`
//!   with `$AGORA_REPORT_TOKEN` (ADR-0118 lines with an `event`, decision 2), runs the mesh bridge as its MCP client, and answers each
//!   `notifications/agora/unread` with `agora/notify_ack` (decision 3) as its script's `[ack]` says, misbehaviour included.
//! - `--host-mesh-stand-in FILE`: a tiny MCP server that answers `initialize` and then sends FILE's lines, so the fake host has tests of
//!   its own without a node.
//!
//! - t-12314: WrongStack's host protocol v3 (1.8.19), on only when `AGORA_HOST_PROTOCOL` is exactly `3`: a `prompt` step sends its
//!   `params.request` and, on a good acknowledgement, keeps that connection as the card's answer channel (`agora/answer` frames, each
//!   answered `accepted`, `stale` or `refused`); `terminal`, `retire` and `wait_answer` steps play the person and the agent around it.
//!   Without v3 a `prompt` step is today's plain report. It mirrors WrongStack 1.8.19 as read from its source (t-12314, agent-167's
//!   read) and the Proposed ADR-0190 Amendment C: where WrongStack or the amendment changes, this file changes, and the node's tests
//!   never treat it as the specification. Not modelled: a card retired before its prompt line is written (then only `*_resolved`
//!   goes out), reconnecting to show an open card again after a node restart, `expires_ms` (passed on, not enforced), and the cut of
//!   an input over 16 KiB to a `preview` (a script's `request` is sent as written); a node test that needs one of these says so.
//!
//! What it saw goes to `$AGORA_FAKE_HOST_LOG`, one JSON object a line, for a test to read.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use agora_platform::LocalStream;
use serde::Deserialize;
use serde_json::{json, Map, Value};

/// The flag a manifest's `[host] args` adds (WrongStack's own).
pub const HOST_FLAG: &str = "--from-agora";
/// The hidden mode a child of the host runs to send one line on the report socket (the descendant case of decision 6).
const CHILD_SEND: &str = "--host-child-send";
/// How long a report or an acknowledgement waits for the node's answer.
const ANSWER_WAIT: Duration = Duration::from_secs(10);
/// How long `wait_unread` waits at most.
const UNREAD_WAIT: Duration = Duration::from_secs(10);

/// Whether `args` (without the program) ask for the probe's answer.
pub fn probe_asked(args: &[String]) -> bool {
    matches!(args, [a, b] if a == "--version" && b == "--json")
}

/// The probe's answer (ADR-0190 decision 1), as `AGORA_FAKE_HOST_PROBE` says.
pub fn probe() -> ExitCode {
    let wanted = std::env::var("AGORA_FAKE_HOST_PROBE").ok();
    let text = match wanted.as_deref() {
        None => r#"{"name":"agora-fake-agent","hostProtocol":{"version":1,"agoraVersions":[1,2]}}"#
            .to_string(),
        Some("notjson") => "agora-fake-agent 1.0 (host protocol 1)".to_string(),
        Some("long") => format!(
            r#"{{"name":"{}","hostProtocol":{{"version":1,"agoraVersions":[1]}}}}"#,
            "x".repeat(70 * 1024)
        ),
        Some("hang") => {
            std::thread::sleep(Duration::from_secs(30));
            return ExitCode::SUCCESS;
        }
        Some("fail") => return ExitCode::from(1),
        Some(other) => other.to_string(),
    };
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{text}");
    let _ = out.flush();
    ExitCode::SUCCESS
}

/// Whether `args` start the host (`--from-agora` among them).
pub fn asked(args: &[String]) -> bool {
    args.iter().any(|a| a == HOST_FLAG)
}

/// Whether `args` are a child's one line (`--host-child-send KIND LINE`).
pub fn child_asked(args: &[String]) -> bool {
    args.first().is_some_and(|a| a == CHILD_SEND)
}

/// The script of a host run (`--host-script FILE`, TOML).
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostScript {
    #[serde(rename = "step", default)]
    pub steps: Vec<Step>,
    #[serde(default)]
    pub ack: Ack,
}

/// One step of a host run; exactly one action each.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// Report this `event` (its state from ADR-0190 decision 2's table, or `state`).
    pub report: Option<String>,
    /// The state for `report` or `child_report`, when not the table's.
    pub state: Option<String>,
    /// The session id the report carries.
    pub session_id: Option<String>,
    /// ADR-0190 Amendment A: the provider, model and effort the report (or the child's) carries, each as written.
    pub provider: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// Have a child of this process send the report (decision 6: a descendant).
    pub child_report: Option<String>,
    /// Send this exact line (`@TOKEN@` replaced by the token, `@SEQ@` by the next `seq`).
    pub raw_report: Option<String>,
    /// Wait this long.
    pub wait_ms: Option<u64>,
    /// Wait until this many wakes (unread above 0) have arrived, at most 10 s.
    pub wait_unread: Option<usize>,
    /// Wait until this file exists, at most 60 s (a test's gate).
    pub wait_file: Option<String>,
    /// v3: ask the person, `approval` or `input` (`*_request` with `request` as `params.request`, `session_id` as the report's).
    pub prompt: Option<String>,
    /// The request a `prompt` step sends, verbatim (its `id` is the card's request id).
    pub request: Option<toml::Value>,
    /// The person answers in the terminal with this decision: a live card retires by `terminal`.
    pub terminal: Option<String>,
    /// The live card retires by `system` with this decision (`cancelled`: hidden or superseded).
    pub retire: Option<String>,
    /// Wait until the live card has retired and its `*_resolved` report went out, at most this many milliseconds.
    pub wait_answer: Option<u64>,
}

/// How the host answers a wake.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Ack {
    /// `ack` (at once), `late` (after `delay_ms`) or `none`.
    pub mode: String,
    pub delay_ms: u64,
    pub reason: String,
    pub accepted: bool,
    pub turn_started: bool,
    /// `wrong` sends a token that is not the run's.
    pub token: Option<String>,
    /// The acknowledgement comes from a child of this process.
    pub from_child: bool,
}

impl Default for Ack {
    fn default() -> Self {
        Self {
            mode: "ack".into(),
            delay_ms: 6000,
            reason: "ok".into(),
            accepted: true,
            turn_started: true,
            token: None,
            from_child: false,
        }
    }
}

/// The state ADR-0190 decision 2 gives an event; an unknown word reports `working` unless the step names one.
pub fn state_of(event: &str) -> &'static str {
    match event {
        "session_start" | "turn_end" => "idle",
        "approval_request" | "input_request" => "blocked",
        "exit" | "exit_error" => "done",
        _ => "working",
    }
}

/// The log the test reads (`$AGORA_FAKE_HOST_LOG`), appended a whole line at a time.
fn log(value: serde_json::Value) {
    static LOCK: Mutex<()> = Mutex::new(());
    let Some(path) = std::env::var_os("AGORA_FAKE_HOST_LOG") else {
        return;
    };
    let _guard = LOCK.lock();
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = f.write_all(format!("{value}\n").as_bytes());
    }
}

/// The next `seq`: wall-clock microseconds, always above the last one this process sent.
fn next_seq() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX));
    let mut last = LAST.load(Ordering::SeqCst);
    loop {
        let seq = now.max(last + 1);
        match LAST.compare_exchange(last, seq, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => return seq,
            Err(seen) => last = seen,
        }
    }
}

fn token() -> String {
    std::env::var("AGORA_REPORT_TOKEN").unwrap_or_default()
}

/// One line on a new connection to the report socket, and the node's answer line (`None`: no socket, refused, or no answer).
fn send_line(line: &str) -> Option<String> {
    let socket = std::env::var_os("AGORA_AGENT_SOCKET")?;
    // The socket path on Linux and macOS; on Windows the ready pipe name of decision 5 (`\\.\pipe\…`), which
    // `agora_platform::local_connect` connects to as it is (t-10710).
    let mut stream = agora_platform::local_connect(Path::new(&socket)).ok()?;
    stream.set_read_timeout(Some(ANSWER_WAIT)).ok()?;
    stream.write_all(format!("{line}\n").as_bytes()).ok()?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).ok()?;
    let answer = answer.trim_end().to_string();
    (!answer.is_empty()).then_some(answer)
}

/// The report line for `event` (ADR-0118's shape with ADR-0190's `event`, and Amendment A's values of `step`, if any).
fn report_line(event: &str, state: &str, session_id: Option<&str>, step: Option<&Step>) -> String {
    report_line_with(event, state, session_id, step, &[])
}

/// [`report_line`] with `extra` keys in `params` (v3: `request`, or a resolution's `id`, `by` and `decision`).
fn report_line_with(
    event: &str,
    state: &str,
    session_id: Option<&str>,
    step: Option<&Step>,
    extra: &[(&str, Value)],
) -> String {
    let mut params = serde_json::json!({
        "token": token(),
        "state": state,
        "event": event,
        "seq": next_seq(),
    });
    if let Some(id) = session_id {
        params["session_id"] = id.into();
    }
    if let Some(step) = step {
        for (key, value) in [
            ("provider", &step.provider),
            ("model", &step.model),
            ("effort", &step.effort),
        ] {
            if let Some(value) = value {
                params[key] = value.as_str().into();
            }
        }
    }
    for (key, value) in extra {
        params[*key] = value.clone();
    }
    serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_state", "params": params})
        .to_string()
}

fn answer_value(answer: Option<&str>) -> serde_json::Value {
    answer
        .and_then(|a| serde_json::from_str(a).ok())
        .unwrap_or(serde_json::Value::Null)
}

/// Sends `line` from a child of this process (`--host-child-send KIND LINE`), which logs what it got; waits for it.
fn from_child(kind: &str, line: &str) {
    let Ok(program) = std::env::current_exe() else {
        log(serde_json::json!({"kind": kind, "error": "no program"}));
        return;
    };
    let status = Command::new(program)
        .args([CHILD_SEND, kind, line])
        .stdin(Stdio::null())
        .status();
    if status.is_err() {
        log(serde_json::json!({"kind": kind, "error": "child did not start"}));
    }
}

/// The child's side of [`from_child`]: one line, its answer logged with the child's own process id.
pub fn child_send(args: &[String]) -> ExitCode {
    let (Some(kind), Some(line)) = (args.get(1), args.get(2)) else {
        return ExitCode::from(2);
    };
    let answer = send_line(line);
    log(serde_json::json!({
        "kind": kind,
        "pid": std::process::id(),
        "line": serde_json::from_str::<serde_json::Value>(line).unwrap_or(serde_json::Value::Null),
        "answer": answer_value(answer.as_deref()),
    }));
    ExitCode::SUCCESS
}

/// Reports `event` (with `step`'s values) and logs the node's answer (with any `mail` part).
fn report(event: &str, state: Option<&str>, session_id: Option<&str>, step: Option<&Step>) {
    report_with(event, state, session_id, step, &[], None);
}

/// [`report`] with `extra` keys in `params`, and not sent when the line with its newline is longer than `max` bytes.
fn report_with(
    event: &str,
    state: Option<&str>,
    session_id: Option<&str>,
    step: Option<&Step>,
    extra: &[(&str, Value)],
    max: Option<usize>,
) {
    let state = state.unwrap_or_else(|| state_of(event));
    let mut out = std::io::stdout();
    let _ = write!(out, "HOST {event} {state}\r\n");
    let _ = out.flush();
    let line = report_line_with(event, state, session_id, step, extra);
    if max.is_some_and(|max| line.len() + 1 > max) {
        log(
            json!({"kind": "report", "event": event, "state": state, "answer": Value::Null, "error": "too long"}),
        );
        return;
    }
    let answer = send_line(&line);
    log(
        serde_json::json!({"kind": "report", "event": event, "state": state, "answer": answer_value(answer.as_deref())}),
    );
}

/// The wakes that arrived (unread above 0), for `wait_unread`.
static WAKES: AtomicUsize = AtomicUsize::new(0);

/// Answers one wake as `ack` says, from this thread (a late one sleeps first).
fn acknowledge(ack: &Ack, notice_id: &str) {
    if ack.mode == "none" {
        log(serde_json::json!({"kind": "ack", "notice_id": notice_id, "sent": false}));
        return;
    }
    if ack.mode == "late" {
        std::thread::sleep(Duration::from_millis(ack.delay_ms));
    }
    let token = match ack.token.as_deref() {
        Some("wrong") => "wrong-token".to_string(),
        _ => token(),
    };
    let line = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "agora/notify_ack",
        "params": {
            "token": token,
            "notice_id": notice_id,
            "accepted": ack.accepted,
            "turn_started": ack.turn_started,
            "reason": ack.reason,
        },
    })
    .to_string();
    if ack.from_child {
        from_child("ack", &line);
        return;
    }
    let answer = send_line(&line);
    log(
        serde_json::json!({"kind": "ack", "notice_id": notice_id, "sent": true, "answer": answer_value(answer.as_deref())}),
    );
}

/// The command that runs the mesh bridge: the `agora-mesh` server of `--mcp-config` (Claude's shape), else
/// `$AGORA_AGENT_BIN mesh stdio --socket $AGORA_AGENT_SOCKET`.
fn bridge_command(mcp_config: Option<&str>) -> Option<Command> {
    if let Some(file) = mcp_config {
        let text = std::fs::read_to_string(file).ok()?;
        let config: serde_json::Value = serde_json::from_str(&text).ok()?;
        let server = &config["mcpServers"]["agora-mesh"];
        let mut command = Command::new(server["command"].as_str()?);
        for arg in server["args"].as_array().into_iter().flatten() {
            command.arg(arg.as_str()?);
        }
        for (key, value) in server["env"].as_object().into_iter().flatten() {
            command.env(key, value.as_str()?);
        }
        return Some(command);
    }
    let program = std::env::var_os("AGORA_AGENT_BIN")?;
    let socket = std::env::var_os("AGORA_AGENT_SOCKET")?;
    let mut command = Command::new(program);
    command.args(["mesh", "stdio", "--socket"]).arg(socket);
    Some(command)
}

/// Starts the mesh bridge as this host's MCP client and answers its wakes on a thread of its own. The child is returned so its input
/// stays open (closing it ends the bridge) for as long as the host runs.
fn start_mesh(mcp_config: Option<&str>, ack: Ack) -> Option<Child> {
    // A test of the node with no `agora` program at hand: the host speaks MCP on its own socket itself (the bridge's own test shows it
    // passes the node's lines on as they are).
    if std::env::var("AGORA_FAKE_HOST_MESH").as_deref() == Ok("direct") {
        start_direct_mesh(ack);
        return None;
    }
    let Some(mut command) = bridge_command(mcp_config) else {
        log(serde_json::json!({"kind": "mesh", "error": "no bridge to start"}));
        return None;
    };
    let mut child = match command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            log(serde_json::json!({"kind": "mesh", "error": e.to_string()}));
            return None;
        }
    };
    let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return None;
    };
    let initialize = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {"name": "agora-fake-host", "version": "1"},
        },
    });
    if input
        .write_all(format!("{initialize}\n").as_bytes())
        .is_err()
    {
        return None;
    }
    std::thread::spawn(move || {
        let mut initialized = false;
        for line in BufReader::new(output).lines() {
            let Ok(line) = line else { break };
            let Ok(message) = serde_json::from_str::<serde_json::Value>(&line) else {
                continue;
            };
            if !initialized && message["id"] == 1 && message.get("result").is_some() {
                initialized = true;
                let done =
                    serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
                let _ = input.write_all(format!("{done}\n").as_bytes());
                log(serde_json::json!({"kind": "mesh", "initialized": true}));
                continue;
            }
            if message["method"] != "notifications/agora/unread" {
                continue;
            }
            let params = message["params"].clone();
            log(serde_json::json!({"kind": "unread", "params": params}));
            // `unread: 0` lets the host drop what it showed: not a wake, never acknowledged.
            if params["unread"].as_u64().unwrap_or(0) == 0 {
                continue;
            }
            WAKES.fetch_add(1, Ordering::SeqCst);
            let notice_id = params["notice_id"].as_str().unwrap_or_default().to_string();
            // Each on a thread of its own, so a late one never holds back the next line (a retry of the same wake).
            let ack = ack.clone();
            std::thread::spawn(move || acknowledge(&ack, &notice_id));
        }
        // Kept alive to the end of the bridge's output, so the bridge never sees its input close first.
        drop(input);
    });
    Some(child)
}

/// [`start_mesh`] over a connection of this process's own to `$AGORA_AGENT_SOCKET` (`AGORA_FAKE_HOST_MESH=direct`).
fn start_direct_mesh(ack: Ack) {
    let Some(socket) = std::env::var_os("AGORA_AGENT_SOCKET") else {
        log(serde_json::json!({"kind": "mesh", "error": "no socket"}));
        return;
    };
    let (mut input, output) = match agora_platform::local_connect(Path::new(&socket))
        .and_then(|stream| Ok((stream.try_clone()?, stream)))
    {
        Ok(pair) => pair,
        Err(e) => {
            log(serde_json::json!({"kind": "mesh", "error": e.to_string()}));
            return;
        }
    };
    let initialize = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {"protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": {"name": "agora-fake-host", "version": "1"}},
    });
    if input
        .write_all(format!("{initialize}\n").as_bytes())
        .is_err()
    {
        return;
    }
    std::thread::spawn(move || {
        let mut initialized = false;
        for line in BufReader::new(output).lines() {
            let Ok(line) = line else { break };
            let Ok(message) = serde_json::from_str::<serde_json::Value>(&line) else {
                continue;
            };
            if !initialized && message["id"] == 1 && message.get("result").is_some() {
                initialized = true;
                let done =
                    serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
                let _ = input.write_all(format!("{done}\n").as_bytes());
                log(serde_json::json!({"kind": "mesh", "initialized": true}));
                continue;
            }
            if message["method"] != "notifications/agora/unread" {
                continue;
            }
            let params = message["params"].clone();
            log(serde_json::json!({"kind": "unread", "params": params}));
            if params["unread"].as_u64().unwrap_or(0) == 0 {
                continue;
            }
            WAKES.fetch_add(1, Ordering::SeqCst);
            let notice_id = params["notice_id"].as_str().unwrap_or_default().to_string();
            let ack = ack.clone();
            std::thread::spawn(move || acknowledge(&ack, &notice_id));
        }
        drop(input);
    });
}

// ---- t-12314: WrongStack's host protocol v3 (1.8.19): a prompt's answer channel on the socket that carried it ----

/// How long the host waits for the node's acknowledgement of a prompt line before it gives up the answer channel.
const ACK_WAIT: Duration = Duration::from_secs(2);
/// How long a retired card's channel stays up, answering `stale` to crossed answers, before it closes.
const GRACE: Duration = Duration::from_secs(2);
/// The longest prompt line with its `request`, its newline included.
const PROMPT_LINE_MAX: usize = 128 * 1024;
/// The longest ordinary report line, and the longest acknowledgement, newline included.
const REPORT_LINE_MAX: usize = 4096;
/// The longest answer frame, newline included (an unterminated partial frame too).
const ANSWER_LINE_MAX: usize = 64 * 1024;
/// The frames one answer channel takes: the acknowledgement and 31 answers.
const FRAMES_MAX: usize = 32;
/// The longest denial note and free-text answer, in UTF-8 bytes.
const NOTE_MAX: usize = 4096;
const TEXT_MAX: usize = 16 * 1024;
/// The options one `choose` names at most.
const OPTIONS_MAX: usize = 8;
/// The longest string JSON-RPC id (UTF-16 units, as JavaScript counts) and the largest integer one (`Number.MAX_SAFE_INTEGER`).
const RPC_ID_MAX: usize = 128;
const SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

const BAD_ID: &str = "invalid request id";
const BAD_ANSWER: &str = "invalid answer or option";
const BAD_FIELDS: &str = "invalid decision or fields";
const BAD_SCOPE: &str = "unsupported scope";
const BAD_NOTE: &str = "invalid or unsupported note";
const TRUNCATED: &str = "review complete input in terminal";

/// Whether the run speaks v3 (`AGORA_HOST_PROTOCOL` exactly `3`, WrongStack's TUI host mode).
fn v3() -> bool {
    std::env::var("AGORA_HOST_PROTOCOL").as_deref() == Ok("3")
}

/// The card the person sees: the last prompt, live until it retires.
struct Card {
    /// Tells this card apart from a later one (a reader thread answers only for its own).
    serial: u64,
    /// `approval` or `input`.
    prompt: &'static str,
    /// The request's `id` (a string), which an answer must name.
    id: Option<String>,
    request: Value,
    session_id: Option<String>,
    v3: bool,
    retired: bool,
    /// Its `*_resolved` report went out.
    reported: bool,
}

/// What a retiring card leaves to do outside the lock.
struct Retiring {
    serial: u64,
    prompt: &'static str,
    id: Option<String>,
    session_id: Option<String>,
    v3: bool,
}

/// A held prompt connection. Its stream is taken out and dropped when it closes: on Windows `shutdown` only wakes this side, and the
/// pipe ends for the node when the last handle to it goes (CI 50873374283).
struct Channel {
    stream: Mutex<Option<LocalStream>>,
    closed: AtomicBool,
    /// The request id, for the log.
    id: Value,
    serial: u64,
}

impl Channel {
    /// Closes the connection once and logs why.
    fn close(&self, why: &str) {
        if !self.closed.swap(true, Ordering::SeqCst) {
            let stream = self
                .stream
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some(stream) = stream {
                let _ = stream.shutdown();
            }
            log(json!({"kind": "channel_closed", "id": self.id, "why": why}));
        }
    }
}

static CARD: Mutex<Option<Card>> = Mutex::new(None);
static CARD_CHANGED: Condvar = Condvar::new();
static CHANNELS: Mutex<Vec<Arc<Channel>>> = Mutex::new(Vec::new());
static SERIAL: AtomicU64 = AtomicU64::new(0);

fn card() -> MutexGuard<'static, Option<Card>> {
    CARD.lock().unwrap_or_else(PoisonError::into_inner)
}

fn channels() -> MutexGuard<'static, Vec<Arc<Channel>>> {
    CHANNELS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Marks the live card (`serial`'s, when given) retired; the first caller wins.
fn take_live(card: &mut Option<Card>, serial: Option<u64>) -> Option<Retiring> {
    let card = card.as_mut()?;
    if card.retired || serial.is_some_and(|s| s != card.serial) {
        return None;
    }
    card.retired = true;
    Some(Retiring {
        serial: card.serial,
        prompt: card.prompt,
        id: card.id.clone(),
        session_id: card.session_id.clone(),
        v3: card.v3,
    })
}

/// The rest of a retirement: the log, the channel's grace, the `*_resolved` report on a fresh connection (v3: with `id`, `by` and
/// `decision`; before v3 today's plain report).
fn finish_retire(r: Retiring, by: &str, decision: &str) {
    log(json!({"kind": "retired", "id": r.id, "by": by, "decision": decision}));
    let held: Vec<Arc<Channel>> = channels()
        .iter()
        .filter(|c| c.serial == r.serial)
        .cloned()
        .collect();
    for channel in held {
        std::thread::spawn(move || {
            std::thread::sleep(GRACE);
            channel.close("grace");
        });
    }
    let event = format!("{}_resolved", r.prompt);
    let extra = if r.v3 {
        vec![
            ("id", json!(r.id)),
            ("by", by.into()),
            ("decision", decision.into()),
        ]
    } else {
        Vec::new()
    };
    report_with(
        &event,
        None,
        r.session_id.as_deref(),
        None,
        &extra,
        Some(REPORT_LINE_MAX),
    );
    if let Some(card) = card().as_mut().filter(|c| c.serial == r.serial) {
        card.reported = true;
    }
    CARD_CHANGED.notify_all();
}

/// Retires the live card (if any) by `by` with `decision`; logs when there was none.
fn retire_live(by: &str, decision: &str) {
    let live = take_live(&mut card(), None);
    match live {
        Some(r) => finish_retire(r, by, decision),
        None => log(json!({"kind": "retired", "live": false, "by": by, "decision": decision})),
    }
}

/// Reads newline-ended frames off a stream, each within a byte limit.
struct FrameReader {
    stream: LocalStream,
    pending: Vec<u8>,
}

impl FrameReader {
    /// The next frame without its newline, at most `limit` bytes with it, by `deadline` if one is given. The error is why not.
    fn next(&mut self, limit: usize, deadline: Option<Instant>) -> Result<Vec<u8>, &'static str> {
        loop {
            if let Some(at) = self.pending.iter().position(|b| *b == b'\n') {
                if at + 1 > limit {
                    return Err("oversize");
                }
                let mut frame: Vec<u8> = self.pending.drain(..=at).collect();
                frame.pop();
                return Ok(frame);
            }
            if self.pending.len() >= limit {
                return Err("oversize");
            }
            let timeout = match deadline {
                None => None,
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err("timeout");
                    }
                    Some(left)
                }
            };
            if self.stream.set_read_timeout_or_closed(timeout).is_err() {
                return Err("error");
            }
            let mut chunk = [0u8; 8192];
            match self.stream.read(&mut chunk) {
                Ok(0) => return Err("eof"),
                Ok(n) => self.pending.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    return Err("timeout")
                }
                Err(_) => return Err("error"),
            }
        }
    }
}

/// A held prompt connection and the reader on it.
type Held = (LocalStream, FrameReader);

/// Whether `ack` is the acknowledgement that opens the answer channel: `jsonrpc` "2.0", `id` 1, no `method` or `error`, and a
/// `result` object with `accepted` true.
fn ack_opens(ack: &Value) -> bool {
    let Some(ack) = ack.as_object() else {
        return false;
    };
    ack.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
        && ack.get("id").and_then(Value::as_f64) == Some(1.0)
        && !ack.contains_key("method")
        && !ack.contains_key("error")
        && ack
            .get("result")
            .and_then(Value::as_object)
            .and_then(|r| r.get("accepted"))
            == Some(&Value::Bool(true))
}

/// A `prompt` step: the card, and in v3 the prompt line with its `request` and the answer channel on its connection.
fn prompt(step: &Step, which: &str) {
    let prompt = match which {
        "approval" => "approval",
        "input" => "input",
        other => {
            log(json!({"kind": "prompt", "error": "unknown prompt", "prompt": other}));
            return;
        }
    };
    // One card at a time (WrongStack mirrors only the visible dialog): a new prompt supersedes a live one.
    let superseded = take_live(&mut card(), None);
    if let Some(r) = superseded {
        finish_retire(r, "system", "cancelled");
    }
    let request = step
        .request
        .as_ref()
        .and_then(|r| serde_json::to_value(r).ok())
        .unwrap_or_else(|| json!({}));
    let id = request["id"].as_str().map(str::to_string);
    let serial = SERIAL.fetch_add(1, Ordering::SeqCst) + 1;
    let v3 = v3();
    *card() = Some(Card {
        serial,
        prompt,
        id: id.clone(),
        request: request.clone(),
        session_id: step.session_id.clone(),
        v3,
        retired: false,
        reported: false,
    });
    let event = format!("{prompt}_request");
    if !v3 {
        report(
            &event,
            step.state.as_deref(),
            step.session_id.as_deref(),
            Some(step),
        );
        return;
    }
    let state = step.state.as_deref().unwrap_or_else(|| state_of(&event));
    let line = report_line_with(
        &event,
        state,
        step.session_id.as_deref(),
        Some(step),
        &[("request", request.clone())],
    );
    if line.len() + 1 > PROMPT_LINE_MAX {
        // Too big to send with its request: terminal-only, today's plain report.
        log(
            json!({"kind": "prompt", "id": id, "channel": false, "ack": Value::Null, "why": "too long"}),
        );
        report(
            &event,
            step.state.as_deref(),
            step.session_id.as_deref(),
            Some(step),
        );
        return;
    }
    let mut out = std::io::stdout();
    let _ = write!(out, "HOST {event} {state}\r\n");
    let _ = out.flush();
    let (held, ack, why) = open_channel(&line);
    let Some((stream, reader)) = held else {
        log(json!({"kind": "prompt", "id": id, "channel": false, "ack": ack, "why": why}));
        return;
    };
    let channel = Arc::new(Channel {
        stream: Mutex::new(Some(stream)),
        closed: AtomicBool::new(false),
        id: json!(id),
        serial,
    });
    channels().push(channel.clone());
    log(json!({"kind": "prompt", "id": id, "channel": true, "ack": ack}));
    std::thread::spawn(move || serve(&channel, reader));
}

/// Sends the prompt line on a new connection and reads the acknowledgement: the held connection when it opens the channel (else
/// closed), the acknowledgement as it came (`null`: none) and why there is no channel.
fn open_channel(line: &str) -> (Option<Held>, Value, &'static str) {
    let Some(socket) = std::env::var_os("AGORA_AGENT_SOCKET") else {
        return (None, Value::Null, "no socket");
    };
    let Ok(mut stream) = agora_platform::local_connect(Path::new(&socket)) else {
        return (None, Value::Null, "connect");
    };
    let _ = stream.set_write_timeout(Some(ANSWER_WAIT));
    if stream.write_all(format!("{line}\n").as_bytes()).is_err() {
        return (None, Value::Null, "write");
    }
    let Ok(read) = stream.try_clone() else {
        let _ = stream.shutdown();
        return (None, Value::Null, "error");
    };
    let mut reader = FrameReader {
        stream: read,
        pending: Vec::new(),
    };
    let frame = match reader.next(REPORT_LINE_MAX, Some(Instant::now() + ACK_WAIT)) {
        Ok(frame) => frame,
        Err(why) => {
            let _ = stream.shutdown();
            return (None, Value::Null, why);
        }
    };
    let ack = serde_json::from_slice::<Value>(&frame)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&frame).into_owned()));
    if !ack_opens(&ack) {
        let _ = stream.shutdown();
        return (None, ack, "bad ack");
    }
    (Some((stream, reader)), ack, "")
}

/// The JSON-RPC id of an answer frame, or why the frame closes the channel.
fn answer_rpc_id(frame: &Value) -> Result<Value, &'static str> {
    let frame = frame.as_object().ok_or("not an object")?;
    if frame.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err("jsonrpc");
    }
    if frame.contains_key("result") || frame.contains_key("error") {
        return Err("not a request");
    }
    if frame.get("method").and_then(Value::as_str) != Some("agora/answer") {
        return Err("method");
    }
    let id = frame.get("id").ok_or("notification")?;
    let good = match id {
        Value::String(s) => !s.is_empty() && s.encode_utf16().count() <= RPC_ID_MAX,
        Value::Number(n) => n
            .as_f64()
            .is_some_and(|n| n.fract() == 0.0 && n.abs() <= SAFE_INTEGER),
        _ => false,
    };
    if good {
        Ok(id.clone())
    } else {
        Err("id")
    }
}

/// A held channel's reader: each frame after the acknowledgement is an `agora/answer` request, answered on the same connection.
fn serve(channel: &Channel, mut reader: FrameReader) {
    let writer = channel
        .stream
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(LocalStream::try_clone);
    let Some(Ok(mut writer)) = writer else {
        channel.close("error");
        return;
    };
    let mut frames = 1; // the acknowledgement
    loop {
        let frame = match reader.next(ANSWER_LINE_MAX, None) {
            Ok(frame) => frame,
            Err(why) => return channel.close(why),
        };
        frames += 1;
        if frames > FRAMES_MAX {
            return channel.close("too many frames");
        }
        let Ok(frame) = serde_json::from_slice::<Value>(&frame) else {
            return channel.close("parse");
        };
        let rpc_id = match answer_rpc_id(&frame) {
            Ok(id) => id,
            Err(why) => return channel.close(why),
        };
        let (result, retiring) = decide(&mut card(), channel.serial, &frame["params"]);
        let reply = json!({"jsonrpc": "2.0", "id": rpc_id, "result": result});
        log(json!({"kind": "answer", "frame": frame, "reply": reply}));
        let written = writer.write_all(format!("{reply}\n").as_bytes()).is_ok();
        if let Some((r, decision)) = retiring {
            finish_retire(r, "agora", &decision);
        }
        if !written {
            return channel.close("write");
        }
    }
}

/// The answer's result: `stale` first (no live card of this channel, or another request id), then the card's rules; an accepted
/// answer retires the card (first answer wins) and gives its decision.
fn decide(
    card: &mut Option<Card>,
    serial: u64,
    params: &Value,
) -> (Value, Option<(Retiring, String)>) {
    let stale = (json!({"status": "stale"}), None);
    let refused = |reason: &str| (json!({"status": "refused", "reason": reason}), None);
    let decision = {
        let Some(live) = card.as_ref().filter(|c| c.serial == serial && !c.retired) else {
            return stale;
        };
        let Some(params) = params.as_object() else {
            return refused(BAD_ID);
        };
        let Some(id) = params.get("id").and_then(Value::as_str) else {
            return refused(BAD_ID);
        };
        if live.id.as_deref() != Some(id) {
            return stale;
        }
        match check_answer(live.prompt, &live.request, params) {
            Ok(decision) => decision,
            Err(reason) => return refused(reason),
        }
    };
    match take_live(card, Some(serial)) {
        Some(r) => (json!({"status": "accepted"}), Some((r, decision))),
        None => stale,
    }
}

/// Whether `fields` holds no key but `keys`.
fn only(fields: &Map<String, Value>, keys: &[&str]) -> bool {
    fields.keys().all(|k| keys.contains(&k.as_str()))
}

/// Validates an answer against its card: the decision it resolves with, or the refusal's reason.
fn check_answer(
    prompt: &str,
    request: &Value,
    params: &Map<String, Value>,
) -> Result<String, &'static str> {
    let decision = params
        .get("decision")
        .and_then(Value::as_str)
        .ok_or(BAD_FIELDS)?;
    if prompt == "approval" {
        match decision {
            "allow" => {
                if !only(params, &["id", "decision", "scope"]) {
                    return Err(BAD_FIELDS);
                }
                if request["truncated"] == true {
                    return Err(TRUNCATED);
                }
                let advertised = |scope: &str| {
                    request["scopes"]
                        .as_array()
                        .is_some_and(|s| s.iter().any(|v| v == scope))
                };
                match params.get("scope") {
                    None => {}
                    Some(Value::String(s)) if s == "once" => {}
                    Some(Value::String(s)) if s == "session" && advertised("session") => {}
                    Some(_) => return Err(BAD_SCOPE),
                }
            }
            "deny" => {
                if !only(params, &["id", "decision", "note"]) {
                    return Err(BAD_FIELDS);
                }
                if let Some(note) = params.get("note") {
                    let good = request["allow_note"] == true
                        && note
                            .as_str()
                            .is_some_and(|n| !n.trim().is_empty() && n.len() <= NOTE_MAX);
                    if !good {
                        return Err(BAD_NOTE);
                    }
                }
            }
            _ => return Err(BAD_FIELDS),
        }
        return Ok(decision.to_string());
    }
    let Some(questions) = request["questions"].as_array() else {
        check_one(request, params, decision)?;
        return Ok(decision.to_string());
    };
    // A multi-question form: one atomic `answer` with a row per question.
    if decision != "answer" || !only(params, &["id", "decision", "answers"]) {
        return Err(BAD_FIELDS);
    }
    let rows = params
        .get("answers")
        .and_then(Value::as_array)
        .ok_or(BAD_FIELDS)?;
    let mut answered: Vec<&str> = Vec::new();
    for row in rows {
        let row = row.as_object().ok_or(BAD_FIELDS)?;
        let row_id = row.get("id").and_then(Value::as_str).ok_or(BAD_ANSWER)?;
        let question = questions
            .iter()
            .find(|q| q["id"] == row_id)
            .ok_or(BAD_ANSWER)?;
        if answered.contains(&row_id) {
            return Err(BAD_ANSWER);
        }
        answered.push(row_id);
        let row_decision = row
            .get("decision")
            .and_then(Value::as_str)
            .ok_or(BAD_FIELDS)?;
        check_one(question, row, row_decision)?;
    }
    for question in questions {
        let required = question["required"] != false;
        if required
            && !question["id"]
                .as_str()
                .is_some_and(|id| answered.contains(&id))
        {
            return Err(BAD_ANSWER);
        }
    }
    Ok("answer".to_string())
}

/// One question's answer: `answer` with `text` (a text question, or a choice that allows free text), or `choose` with `option` or
/// `options` (existing, unique, 1..8, exactly one unless `multiple`).
fn check_one(
    question: &Value,
    fields: &Map<String, Value>,
    decision: &str,
) -> Result<(), &'static str> {
    let choice = question["kind"] == "choice";
    match decision {
        "answer" => {
            if !only(fields, &["id", "decision", "text"]) {
                return Err(BAD_FIELDS);
            }
            if choice && question["allow_free_text"] != true {
                return Err(BAD_ANSWER);
            }
            let good = fields
                .get("text")
                .and_then(Value::as_str)
                .is_some_and(|t| !t.trim().is_empty() && t.len() <= TEXT_MAX);
            good.then_some(()).ok_or(BAD_ANSWER)
        }
        "choose" => {
            if !only(fields, &["id", "decision", "option", "options"]) {
                return Err(BAD_FIELDS);
            }
            if !choice {
                return Err(BAD_ANSWER);
            }
            let picked: Vec<&str> = match (fields.get("option"), fields.get("options")) {
                (Some(Value::String(one)), None) => vec![one.as_str()],
                (None, Some(Value::Array(many))) => many
                    .iter()
                    .map(|v| v.as_str().ok_or(BAD_ANSWER))
                    .collect::<Result<_, _>>()?,
                _ => return Err(BAD_ANSWER),
            };
            let known = |id: &str| {
                question["options"]
                    .as_array()
                    .is_some_and(|o| o.iter().any(|o| o["id"] == id))
            };
            let unique = picked
                .iter()
                .enumerate()
                .all(|(i, p)| !picked[..i].contains(p));
            let good = !picked.is_empty()
                && picked.len() <= OPTIONS_MAX
                && unique
                && picked.iter().all(|p| known(p))
                && (picked.len() == 1 || question["multiple"] == true);
            good.then_some(()).ok_or(BAD_ANSWER)
        }
        _ => Err(BAD_FIELDS),
    }
}

/// `wait_answer`: until the card retired and its report went out, at most `ms`.
fn wait_answer(ms: u64) {
    let deadline = Instant::now() + Duration::from_millis(ms);
    let mut guard = card();
    loop {
        let done = guard.as_ref().is_some_and(|c| c.reported);
        let left = deadline.saturating_duration_since(Instant::now());
        if done || left.is_zero() {
            break;
        }
        guard = match CARD_CHANGED.wait_timeout(guard, left) {
            Ok((guard, _)) => guard,
            Err(poisoned) => poisoned.into_inner().0,
        };
    }
    let retired = guard.as_ref().is_some_and(|c| c.retired);
    drop(guard);
    log(json!({"kind": "waited_answer", "retired": retired}));
}

/// The end of a run: a live card is withdrawn (`system`, `cancelled`) and every held channel closes with the process.
fn end_cards() {
    let live = take_live(&mut card(), None);
    if let Some(r) = live {
        finish_retire(r, "system", "cancelled");
    }
    let held: Vec<Arc<Channel>> = channels().clone();
    for channel in held {
        channel.close("exit");
    }
}

/// The host mode (`--from-agora`): the script's steps, then a person's turn for each input line until the input ends.
pub fn run(args: &[String]) -> ExitCode {
    let mut script_file = None;
    let mut mcp_config = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--host-script" => script_file = rest.next().cloned(),
            "--mcp-config" => mcp_config = rest.next().cloned(),
            _ => {}
        }
    }
    let script = match script_file.as_deref().map(std::fs::read_to_string) {
        None => HostScript::default(),
        Some(Ok(text)) => match toml::from_str::<HostScript>(&text) {
            Ok(script) => script,
            Err(e) => {
                eprintln!("agora-fake-agent: host script: {e}");
                return ExitCode::from(2);
            }
        },
        Some(Err(e)) => {
            eprintln!("agora-fake-agent: host script: {e}");
            return ExitCode::from(2);
        }
    };
    log(serde_json::json!({
        "kind": "start",
        "pid": std::process::id(),
        "protocol": std::env::var("AGORA_HOST_PROTOCOL").ok(),
        "agent_bin": std::env::var("AGORA_AGENT_BIN").ok(),
        "socket": std::env::var("AGORA_AGENT_SOCKET").ok(),
    }));
    let HostScript { steps, ack } = script;
    let mut bridge = start_mesh(mcp_config.as_deref(), ack);
    for step in &steps {
        if let Some(event) = &step.report {
            report(
                event,
                step.state.as_deref(),
                step.session_id.as_deref(),
                Some(step),
            );
        } else if let Some(event) = &step.child_report {
            let state = step.state.as_deref().unwrap_or_else(|| state_of(event));
            from_child(
                "child_report",
                &report_line(event, state, step.session_id.as_deref(), Some(step)),
            );
        } else if let Some(line) = &step.raw_report {
            let line = line
                .replace("@TOKEN@", &token())
                .replace("@SEQ@", &next_seq().to_string());
            let answer = send_line(&line);
            log(
                serde_json::json!({"kind": "raw_report", "answer": answer_value(answer.as_deref())}),
            );
        } else if let Some(which) = &step.prompt {
            prompt(step, which);
        } else if let Some(decision) = &step.terminal {
            retire_live("terminal", decision);
        } else if let Some(decision) = &step.retire {
            retire_live("system", decision);
        } else if let Some(ms) = step.wait_answer {
            wait_answer(ms);
        } else if let Some(ms) = step.wait_ms {
            std::thread::sleep(Duration::from_millis(ms));
        } else if let Some(count) = step.wait_unread {
            let start = Instant::now();
            while WAKES.load(Ordering::SeqCst) < count && start.elapsed() < UNREAD_WAIT {
                std::thread::sleep(Duration::from_millis(20));
            }
            log(serde_json::json!({"kind": "waited", "wakes": WAKES.load(Ordering::SeqCst)}));
        } else if let Some(file) = &step.wait_file {
            let start = Instant::now();
            while !Path::new(file).exists() && start.elapsed() < Duration::from_secs(60) {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
    // A person's turns: each line on the input is one, until the input ends (a terminal agent that stays up).
    let mut line = Vec::new();
    let mut input = std::io::stdin().lock();
    while input.read_until(b'\n', &mut line).is_ok_and(|n| n != 0) {
        line.clear();
        report("turn_start", None, None, None);
        report("turn_end", None, None, None);
    }
    end_cards();
    if let Some(child) = bridge.as_mut() {
        let _ = child.kill();
        let _ = child.wait();
    }
    log(serde_json::json!({"kind": "end"}));
    ExitCode::SUCCESS
}

/// `--host-mesh-stand-in FILE`: answers `initialize`, then sends FILE's lines (one JSON message each) once the client says it is
/// initialized, and reads its input to the end.
pub fn mesh_stand_in(args: &[String]) -> ExitCode {
    let Some(file) = args.get(1) else {
        return ExitCode::from(2);
    };
    let lines = std::fs::read_to_string(file).unwrap_or_default();
    let mut out = std::io::stdout();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(message) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        if message["method"] == "initialize" {
            let answer = serde_json::json!({
                "jsonrpc": "2.0",
                "id": message["id"],
                "result": {"protocolVersion": "2024-11-05", "capabilities": {}, "serverInfo": {"name": "stand-in", "version": "1"}},
            });
            let _ = writeln!(out, "{answer}");
            let _ = out.flush();
        } else if message["method"] == "notifications/initialized" {
            for line in lines.lines().filter(|l| !l.trim().is_empty()) {
                // A line `wait_ms N` pauses the stand-in between messages.
                if let Some(ms) = line
                    .strip_prefix("wait_ms ")
                    .and_then(|n| n.trim().parse().ok())
                {
                    std::thread::sleep(Duration::from_millis(ms));
                    continue;
                }
                let _ = writeln!(out, "{line}");
                let _ = out.flush();
            }
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_event_of_the_table_reports_its_state() {
        for (event, state) in [
            ("session_start", "idle"),
            ("turn_start", "working"),
            ("tool_end", "working"),
            ("turn_end", "idle"),
            ("approval_request", "blocked"),
            ("approval_resolved", "working"),
            ("input_request", "blocked"),
            ("input_resolved", "working"),
            ("route_changed", "working"),
            ("exit", "done"),
            ("exit_error", "done"),
            ("a_newer_word", "working"),
        ] {
            assert_eq!(state_of(event), state, "{event}");
        }
    }

    #[test]
    fn seq_always_rises() {
        let mut last = 0;
        for _ in 0..1000 {
            let seq = next_seq();
            assert!(seq > last);
            last = seq;
        }
    }

    #[test]
    fn a_script_parses_and_refuses_an_unknown_key() {
        let script: HostScript = toml::from_str(
            "[[step]]\nreport = \"turn_start\"\n[[step]]\nwait_unread = 1\n[ack]\nmode = \"late\"\ndelay_ms = 10\nreason = \"busy\"\n",
        )
        .unwrap_or_default();
        assert_eq!(script.steps.len(), 2);
        assert_eq!(script.ack.reason, "busy");
        assert!(toml::from_str::<HostScript>("[[step]]\nreprot = \"x\"\n").is_err());
    }
    #[test]
    fn a_v3_script_parses() {
        let script: HostScript = toml::from_str(
            "[[step]]\nprompt = \"approval\"\nrequest = { id = \"r\", scopes = [\"once\"] }\n[[step]]\nterminal = \"allow\"\n[[step]]\nretire = \"cancelled\"\n[[step]]\nwait_answer = 5\n",
        )
        .unwrap_or_default();
        assert_eq!(script.steps.len(), 4);
        let request = serde_json::to_value(script.steps[0].request.as_ref()).unwrap_or_default();
        assert_eq!(request, json!({"id": "r", "scopes": ["once"]}));
        assert_eq!(script.steps[3].wait_answer, Some(5));
    }

    #[test]
    fn only_a_good_acknowledgement_opens_the_channel() {
        assert!(ack_opens(
            &json!({"jsonrpc": "2.0", "id": 1, "result": {"accepted": true, "mail": {}}})
        ));
        for bad in [
            json!({"jsonrpc": "2.0", "id": 1, "result": {"accepted": false}}),
            json!({"jsonrpc": "2.0", "id": 2, "result": {"accepted": true}}),
            json!({"jsonrpc": "2.0", "id": "1", "result": {"accepted": true}}),
            json!({"jsonrpc": "1.0", "id": 1, "result": {"accepted": true}}),
            json!({"jsonrpc": "2.0", "id": 1, "method": "x", "result": {"accepted": true}}),
            json!({"jsonrpc": "2.0", "id": 1, "error": {}, "result": {"accepted": true}}),
            json!({"jsonrpc": "2.0", "id": 1, "result": true}),
            json!([1]),
        ] {
            assert!(!ack_opens(&bad), "{bad}");
        }
    }

    #[test]
    fn an_answer_frame_needs_a_request_id() {
        let frame =
            |id: Value| json!({"jsonrpc": "2.0", "id": id, "method": "agora/answer", "params": {}});
        assert!(answer_rpc_id(&frame(json!(7))).is_ok());
        assert!(answer_rpc_id(&frame(json!("a"))).is_ok());
        assert!(answer_rpc_id(&frame(json!("x".repeat(128)))).is_ok());
        assert_eq!(answer_rpc_id(&frame(json!("x".repeat(129)))), Err("id"));
        assert_eq!(answer_rpc_id(&frame(json!(""))), Err("id"));
        assert_eq!(answer_rpc_id(&frame(json!(1.5))), Err("id"));
        assert_eq!(
            answer_rpc_id(&frame(json!(9_007_199_254_740_992_u64))),
            Err("id")
        );
        assert_eq!(answer_rpc_id(&frame(Value::Null)), Err("id"));
        assert_eq!(
            answer_rpc_id(&json!({"jsonrpc": "2.0", "method": "agora/answer", "params": {}})),
            Err("notification")
        );
        assert_eq!(
            answer_rpc_id(
                &json!({"jsonrpc": "2.0", "id": 1, "method": "agora/answer", "result": {}})
            ),
            Err("not a request")
        );
        assert_eq!(
            answer_rpc_id(&json!({"jsonrpc": "2.0", "id": 1, "method": "agora/other"})),
            Err("method")
        );
    }

    #[test]
    fn a_free_text_answer_and_a_multiple_choice() {
        let fields = |v: Value| v.as_object().cloned().unwrap_or_default();
        let text = json!({"kind": "question", "question": "Why?"});
        assert_eq!(
            check_answer(
                "input",
                &text,
                &fields(json!({"id": "q", "decision": "answer", "text": "because"}))
            ),
            Ok("answer".into())
        );
        assert_eq!(
            check_answer(
                "input",
                &text,
                &fields(
                    json!({"id": "q", "decision": "answer", "text": "x".repeat(16 * 1024 + 1)})
                )
            ),
            Err(BAD_ANSWER)
        );
        let many = json!({"kind": "choice", "options": [{"id": "a"}, {"id": "b"}], "multiple": true, "allow_free_text": true});
        assert_eq!(
            check_answer(
                "input",
                &many,
                &fields(json!({"id": "q", "decision": "choose", "options": ["a", "b"]}))
            ),
            Ok("choose".into())
        );
        assert_eq!(
            check_answer(
                "input",
                &many,
                &fields(json!({"id": "q", "decision": "choose", "options": ["a", "a"]}))
            ),
            Err(BAD_ANSWER)
        );
        assert_eq!(
            check_answer(
                "input",
                &many,
                &fields(json!({"id": "q", "decision": "choose", "options": []}))
            ),
            Err(BAD_ANSWER)
        );
        assert_eq!(
            check_answer(
                "input",
                &many,
                &fields(json!({"id": "q", "decision": "answer", "text": "c"}))
            ),
            Ok("answer".into())
        );
        let session = json!({"kind": "approval", "scopes": ["once", "session"]});
        assert_eq!(
            check_answer(
                "approval",
                &session,
                &fields(json!({"id": "q", "decision": "allow", "scope": "session"}))
            ),
            Ok("allow".into())
        );
        let no_note = json!({"kind": "approval", "scopes": ["once"]});
        assert_eq!(
            check_answer(
                "approval",
                &no_note,
                &fields(json!({"id": "q", "decision": "deny", "note": "n"}))
            ),
            Err(BAD_NOTE)
        );
    }
}
