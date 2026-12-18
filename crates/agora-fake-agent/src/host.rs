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
//! What it saw goes to `$AGORA_FAKE_HOST_LOG`, one JSON object a line, for a test to read.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;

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
    let state = state.unwrap_or_else(|| state_of(event));
    let mut out = std::io::stdout();
    let _ = write!(out, "HOST {event} {state}\r\n");
    let _ = out.flush();
    let answer = send_line(&report_line(event, state, session_id, step));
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
}
