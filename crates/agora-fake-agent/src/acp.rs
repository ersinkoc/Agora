//! A fake ACP agent (L2): speaks the Agent Client Protocol over stdio so the bridge can be tested end to end without a real agent.
//!
//! Prompts (the text of `session/prompt`):
//! - `image-check`: with AGORA_FAKE_ACP_IMAGE, advertise image input and confirm the test GIF reached the agent.
//! - A prompt of image blocks only, no text block (ADR-0199 Amendment B): with AGORA_FAKE_ACP_IMAGE, says `images-only:N`, N the
//!   number of blocks, and finishes.
//! - `long`, `long-ask`, `long-tool`, `long-end` (t-17598): one message of 5 MiB, longer than a line the bridge reads: a part of the
//!   reply, a question (its answer is said), the end of a tool step, or the answer that ends the turn.
//! - `ask`: sends `session/request_permission`, waits for the client's answer, says `allowed` or `denied`, and finishes the turn.
//! - `ask-kinds K1,K2,...` (ADR-0101): asks with one option per kind (id = the kind as written, so `allow_always2` is a second
//!   `allow_always`; name `Name of K`), says `selected:<optionId>` or `cancelled`, and finishes.
//! - `plan`: sends a plan, a tool call carrying a diff, and a message in two chunks, then finishes.
//! - `crash`: exits at once.
//! - `crash-loud`: writes a fatal error (with a fake token in it) to stderr and exits with code 4, mid-turn.
//! - `silent`: finishes the turn (`end_turn`) without saying anything, like an agent whose provider failed.
//! - `silent-loud`: the same, after writing the reason (an auth error, a home path and a key) to stderr.
//! - `stuck-loud` (t-15575): sends nothing for 40 s, writing an error to stderr every 5 s, and then finishes, like an agent that keeps
//!   trying a service it cannot reach.
//! - `refuse`: finishes the turn with the stop reason `refusal`.
//! - `fail`: answers the prompt with a JSON-RPC error.
//! - `usage`: reports `usage_update` twice (a running cost of 0.0123 USD, then 0.02 USD), says `counted` and finishes.
//! - `mcp-servers`: says the `mcpServers` its session was started with, as JSON.
//! - `mcp TOOL JSON`: starts the first of those servers (`command args`, MCP over its stdio, as a real agent does), calls `TOOL` with
//!   the arguments `JSON` and says the tool's result text (`error: ` before it when the result is an error), or `waiting` when no
//!   answer came within 3 s; then that server is kept running (its call stays open) until the agent exits.
//! - `rich`: ADR-0090: thinks (two chunks), runs a tool call `t3` (pending with a path, in progress, completed with text output), plans
//!   with step status, says `done` and finishes. `rich-secret`: a tool call whose output holds a fake key and a very long text.
//! - `burst`: updates one tool call and the plan several times back to back, then says `burst-done` and stops.
//! - `slow-plan` (t-12306): reports a plan of 5 steps with 2 done, 6 s later the same plan with 3 done, and then waits as `slow` does
//!   (no tool call), so a test sees the plan's count of a working agent change.
//! - `cut-secret` (ADR-0111): a tool call `t-cut` whose line fits the bridge's 4 MiB input limit but whose line to the node would not
//!   (its title fills the line and its arguments, written again as text, grow), so the bridge halves every long string of it; its
//!   output (1000 bytes) holds [`CUT_SECRET`] across the place where that halving cuts it. Then says `cut-done` and finishes.
//! - `slow`: starts a tool call `t4` (in progress) and then waits, reading its input, for `session/cancel`; it ends the turn with the
//!   stop reason `cancelled` (or after 20 s). `hold`: finishes after 1.5 s. Both let a test queue prompts behind a running turn.
//! - anything else: echoes the text as a message and finishes.
//!
//! ADR-0090: with `AGORA_FAKE_ACP_CONFIG=1` (or the flag `--config-options`) `session/new` also offers config options (`effort`, an
//! `approvals` mode option with a value `turbo` that no list of bad names has, a boolean `auto_approve` and a plain boolean
//! `extended`), and sends `available_commands_update` after the session opened. `session/set_config_option` takes a configId and
//! a value from those and answers with the full list.
//!
//! With `--relay-session` it carries a test's connections to the mesh socket among the `mcpServers` of its session
//! (`relay::start_for_session`; ADR-0158 step 2).
//!
//! With `--load-session` the agent says `loadSession: true`, remembers what it said in `acp-history.txt` in its folder (one line per
//! echoed answer), and answers `session/load` by first replaying each of those lines as an `agent_message_chunk` of the loaded session,
//! as ACP agents replay a conversation they load (ADR-0104 C1, review of #1103). ADR-0154 Amendment A: `--load-wait-ms=N` makes the
//! load take that long before it answers, and `--load-refuse=1` refuses it (`-32002`, as an unknown id is refused).
//!
//! - `auto`: switches itself to the `plan` mode (`current_mode_update`), says `switched` and finishes.
//!
//! `session/new` answers with a model list and a mode list (`build`, `plan`) like real ACP agents; with
//! `AGORA_FAKE_ACP_BYPASS_MODE=1` (or the flag `--bypass-mode`, for a node that clears the environment) the list also has `bypassPermissions`;
//! with `--start-bypass` it has it and it is the mode in use from the start (P2-16). `session/set_mode` and `session/set_model` take an id from
//! those lists and refuse anything else (and `fake/model-2` with `AGORA_FAKE_ACP_REFUSE_MODEL=1`); with
//! `AGORA_FAKE_ACP_REFUSE_SESSION=1` `session/new` itself is refused; with `AGORA_FAKE_ACP_NO_STDIO_MCP=1` `initialize` says
//! `mcpCapabilities.stdio: false`; with `AGORA_FAKE_ACP_NO_CURRENT=1` the agent does not say which mode and model it runs with; with
//! `AGORA_FAKE_ACP_SIGN_IN=agent` (or `terminal`) `initialize` lists sign-in methods (`authMethods`, a terminal one too with `terminal`)
//! and `session/new` answers `auth_required` (`-32000`), as an agent nobody signed in on this machine does (ADR-0092 decision 4). t-606: it is
//! signed in by `authenticate` with `fake-account` (`api-key` is refused, a terminal method too), or by its terminal method's run
//! ([`login`]: `--acp --login`, with `FAKE_LOGIN=1`), which writes `signed-in` into `AGORA_FAKE_ACP_SIGN_IN_DIR`; a later process sees
//! that file and starts its session. `AGORA_FAKE_ACP_LOGIN_ARGS` (a JSON list) replaces the terminal method's announced arguments and
//! `AGORA_FAKE_ACP_LOGIN_FAIL=1` (or `--login-fail=1`) makes the login exit 1, and `--login-wait-ms=N` makes it wait first. A node clears an agent's environment, so the sign-in and its folder can also be
//! given as the flags `--sign-in=agent|terminal` and `--sign-in-dir=DIR`. [`fail_at_start`] is an agent
//! that dies before `initialize` (`agora-fake-agent --acp --fail-at-start`).

/// What an agent killed by a broken plugin writes before it exits: an error, a path in the home folder and a token that must not
/// reach a report. Returns the exit code to use (5).
pub fn fail_at_start<W: Write>(err: &mut W) -> i32 {
    let home = std::env::var("HOME").unwrap_or_default();
    let _ = writeln!(err, "loading plugin {home}/.config/fake/plugin.js");
    let _ = writeln!(
        err,
        "\u{1b}[31merror\u{1b}[0m: plugin failed: api_key=sk-fake0123456789abcdefghij"
    );
    let _ = writeln!(err, "TypeError: undefined is not a function");
    let _ = err.flush();
    5
}

use std::io::{self, BufRead, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// A started MCP server: the process and the lines it writes.
struct McpChild {
    child: Child,
    lines: Receiver<String>,
}

impl McpChild {
    fn start(server: &Value) -> io::Result<Self> {
        let command = server
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("no command"))?;
        let args: Vec<&str> = server
            .get("args")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let mut child = Command::new(command)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("no stdout"))?;
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in io::BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self { child, lines })
    }

    fn send(&mut self, id: u64, method: &str, params: Value) -> io::Result<()> {
        let stdin = self
            .child
            .stdin
            .as_mut()
            .ok_or_else(|| io::Error::other("no stdin"))?;
        writeln!(
            stdin,
            "{}",
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
        )?;
        stdin.flush()
    }

    /// The answer to request `id`, if it comes within `wait`.
    fn answer(&self, id: u64, wait: Duration) -> Option<Value> {
        let end = Instant::now() + wait;
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            let line = self.lines.recv_timeout(left).ok()?;
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if v.get("id") == Some(&json!(id)) {
                    return Some(v);
                }
            }
        }
        None
    }
}

impl Drop for McpChild {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `mcp TOOL JSON` (see the module docs): what the agent says about the call.
fn mcp_call(servers: &Value, text: &str, open: &mut Vec<McpChild>) -> String {
    let mut parts = text.splitn(3, ' ').skip(1);
    let (Some(tool), args) = (parts.next(), parts.next().unwrap_or("{}")) else {
        return "error: no tool".into();
    };
    let Ok(args) = serde_json::from_str::<Value>(args) else {
        return "error: arguments are not JSON".into();
    };
    let Some(server) = servers.get(0) else {
        return "error: no mcp server".into();
    };
    let mut child = match McpChild::start(server) {
        Ok(c) => c,
        Err(e) => return format!("error: {e}"),
    };
    // t-16114: give `initialize` longer on a slow machine; the call itself keeps its 3 s limit.
    let init_wait = Duration::from_secs(15);
    let wait = Duration::from_secs(3);
    if child.send(1, "initialize", json!({})).is_err() || child.answer(1, init_wait).is_none() {
        return "error: no initialize answer".into();
    }
    if child
        .send(2, "tools/call", json!({"name": tool, "arguments": args}))
        .is_err()
    {
        return "error: call not sent".into();
    }
    match child.answer(2, wait) {
        Some(r) => {
            let text = r
                .pointer("/result/content/0/text")
                .and_then(Value::as_str)
                .map_or_else(|| r.to_string(), str::to_string);
            if r.pointer("/result/isError").and_then(Value::as_bool) == Some(true) {
                format!("error: {text}")
            } else {
                text
            }
        }
        None => {
            open.push(child);
            "waiting".into()
        }
    }
}

/// ADR-0090: the config options a session offers with `--config-options`.
fn initial_config() -> Value {
    json!([
        {"id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": "medium",
         "options": [{"value": "low", "name": "Low"}, {"value": "medium", "name": "Medium"}, {"value": "high", "name": "High"}]},
        {"id": "approvals", "name": "Approvals", "category": "mode", "type": "select", "currentValue": "default",
         "options": [{"value": "default", "name": "Default"}, {"value": "turbo", "name": "Turbo"}, {"value": "plan", "name": "Plan"}]},
        {"id": "auto_approve", "name": "Auto approve", "category": "_custom", "type": "boolean", "currentValue": false},
        {"id": "extended", "name": "Extended thinking", "category": "_custom", "type": "boolean", "currentValue": false}
    ])
}

/// ADR-0111: the value the `cut-secret` tool output holds (words only, so the bridge's own shape check leaves it as it is).
pub const CUT_SECRET: &str = "violet otter juniper maple quartz";

/// The bridge's input line limit (`agora_adapters::host::MAX_LINE`, which this crate does not depend on).
const BRIDGE_LINE_MAX: usize = 4 * 1024 * 1024;

/// The `slow-plan` prompt's plan: five steps, the first `done` of them completed and the next one in progress.
fn plan_of_five(done: usize) -> Value {
    let entries: Vec<Value> = [
        "read the code",
        "write the test",
        "fix the bug",
        "run the tests",
        "write it down",
    ]
    .iter()
    .enumerate()
    .map(|(i, step)| {
        let status = match i.cmp(&done) {
            std::cmp::Ordering::Less => "completed",
            std::cmp::Ordering::Equal => "in_progress",
            std::cmp::Ordering::Greater => "pending",
        };
        json!({"content": step, "priority": "medium", "status": status})
    })
    .collect();
    json!({"sessionUpdate": "plan", "entries": entries})
}

/// ADR-0111: the `cut-secret` update. The output is 1000 bytes with [`CUT_SECRET`] at 234..267; halving it keeps 250 bytes of head
/// and 250 of tail, so the cut at 250 leaves the value's first 16 bytes. The title is control characters (six bytes each when
/// written), as many as keep the agent's line 1000 bytes under the limit; the arguments are 60000 quotes, which the bridge sends as
/// text of 64 KiB (two bytes each when written), so its line passes the limit by about 10 KB.
fn cut_secret_update() -> Value {
    let output = format!("{}{CUT_SECRET}{} ", "a ".repeat(117), " z".repeat(366));
    let mut u = json!({"sessionUpdate": "tool_call", "toolCallId": "t-cut", "title": "",
                       "rawInput": {"a": "\"".repeat(60_000)},
                       "content": [{"type": "content", "content": {"type": "text", "text": output}}]});
    let line = |u: &Value| {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "acp-s1", "update": u}})
            .to_string()
            .len()
    };
    let room = BRIDGE_LINE_MAX.saturating_sub(line(&u) + 1000);
    u["title"] = json!("\u{1}".repeat(room / 6));
    u
}

fn send<W: Write>(out: &mut W, v: &Value) -> io::Result<()> {
    writeln!(out, "{v}")?;
    out.flush()
}

fn update<W: Write>(out: &mut W, session: &str, u: Value) -> io::Result<()> {
    send(
        out,
        &json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": u}}),
    )
}

/// t-606: an option given as the variable `env` or, for a node that clears the environment, as the flag `--{flag}=VALUE`.
fn option(env: &str, flag: &str) -> Option<String> {
    std::env::var(env).ok().or_else(|| {
        let prefix = format!("--{flag}=");
        std::env::args().find_map(|a| a.strip_prefix(&prefix).map(str::to_string))
    })
}

/// ADR-0154 Amendment A: a load that takes its time (`--load-wait-ms=N`).
fn load_wait() {
    if let Some(ms) =
        option("AGORA_FAKE_ACP_LOAD_WAIT_MS", "load-wait-ms").and_then(|v| v.parse().ok())
    {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

/// t-606: how this fake agent says it signs in (`agent`, `terminal`), when it needs signing in at all.
fn sign_in() -> Option<String> {
    option("AGORA_FAKE_ACP_SIGN_IN", "sign-in")
}

/// t-606: where a sign-in is remembered across this fake agent's processes.
fn sign_in_marker() -> Option<std::path::PathBuf> {
    option("AGORA_FAKE_ACP_SIGN_IN_DIR", "sign-in-dir")
        .map(|d| std::path::PathBuf::from(d).join("signed-in"))
}

/// t-606: the terminal sign-in method's run (`agora-fake-agent --acp ... --login`). With its variable `FAKE_LOGIN=1` applied it writes
/// the arguments it was given (a JSON list, so one with a space can be told from two) into `signed-in` and exits 0; without it, or with
/// `AGORA_FAKE_ACP_LOGIN_FAIL=1`, it says so and exits 1.
pub fn login<W: Write>(out: &mut W) -> i32 {
    let _ = writeln!(out, "Fake agent sign-in");
    let _ = out.flush();
    // A sign-in that takes its time (a person reading a code): `--login-wait-ms=N`.
    if let Some(ms) =
        option("AGORA_FAKE_ACP_LOGIN_WAIT_MS", "login-wait-ms").and_then(|v| v.parse().ok())
    {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    if option("AGORA_FAKE_ACP_LOGIN_FAIL", "login-fail").is_some()
        || std::env::var("FAKE_LOGIN").as_deref() != Ok("1")
    {
        let _ = writeln!(out, "Sign-in failed");
        return 1;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    match sign_in_marker() {
        Some(path) if std::fs::write(&path, Value::from(args).to_string()).is_ok() => {
            let _ = writeln!(out, "Signed in");
            0
        }
        _ => 1,
    }
}

pub fn run<R: BufRead, W: Write>(input: R, out: &mut W) -> io::Result<()> {
    let load_session = std::env::args().any(|a| a == "--load-session");
    // t-606: signed in by `authenticate` in this process (without a marker folder), or by an earlier run (`signed-in`).
    let mut signed_here = false;
    let mut lines = input.lines();
    // The `mcpServers` of the session, and the servers whose call is still open.
    let mut servers = Value::Array(Vec::new());
    let mut open: Vec<McpChild> = Vec::new();
    // ADR-0090: the config options of the session, when it was asked to offer some.
    let mut config = Value::Null;
    while let Some(line) = lines.next() {
        let Ok(msg) = serde_json::from_str::<Value>(&line?) else {
            continue;
        };
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let reply = |out: &mut W, result: Value| -> io::Result<()> {
            match &id {
                Some(id) => send(out, &json!({"jsonrpc": "2.0", "id": id, "result": result})),
                None => Ok(()),
            }
        };
        match method {
            "initialize" => {
                // A slow agent: `AGORA_FAKE_ACP_INIT_DELAY_MS` makes initialization take that long.
                if let Some(ms) = std::env::var("AGORA_FAKE_ACP_INIT_DELAY_MS")
                    .ok()
                    .and_then(|v| v.parse().ok())
                {
                    std::thread::sleep(std::time::Duration::from_millis(ms));
                }
                let mut caps = json!({"loadSession": load_session});
                if std::env::var_os("AGORA_FAKE_ACP_IMAGE").is_some() {
                    caps["promptCapabilities"] = json!({"image":true});
                }
                if std::env::var_os("AGORA_FAKE_ACP_NO_STDIO_MCP").is_some() {
                    caps["mcpCapabilities"] = json!({"stdio": false});
                }
                let mut methods = Vec::new();
                if let Some(how) = sign_in() {
                    methods.push(json!({"id": "fake-account", "name": "Fake account", "description": "Opens a browser"}));
                    methods.push(json!({"id": "api-key", "name": "API key"}));
                    if how == "terminal" {
                        let args = std::env::var("AGORA_FAKE_ACP_LOGIN_ARGS")
                            .ok()
                            .and_then(|a| serde_json::from_str::<Value>(&a).ok())
                            .unwrap_or_else(|| json!(["--login"]));
                        methods.push(json!({"id": "login", "name": "Terminal login", "type": "terminal", "args": args, "env": {"FAKE_LOGIN": "1"}}));
                    }
                }
                reply(
                    out,
                    json!({"protocolVersion": 1, "agentCapabilities": caps, "authMethods": methods}),
                )?;
            }
            // t-606: ACP `authenticate`: `fake-account` signs it in; anything else is refused (a terminal method never comes this way).
            "authenticate" => {
                let method = params.get("methodId").and_then(Value::as_str).unwrap_or("");
                if method == "fake-account" {
                    signed_here = true;
                    if let Some(path) = sign_in_marker() {
                        std::fs::write(path, "[\"authenticate\"]")?;
                    }
                    reply(out, json!({}))?;
                } else if let Some(id) = &id {
                    send(
                        out,
                        &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": format!("cannot sign in with {method}")}}),
                    )?;
                }
            }
            "session/new"
                if sign_in().is_some()
                    && !signed_here
                    && !sign_in_marker().is_some_and(|p| p.exists()) =>
            {
                if let Some(id) = &id {
                    send(
                        out,
                        &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": "Authentication required"}}),
                    )?;
                }
            }
            "session/new" if std::env::var_os("AGORA_FAKE_ACP_REFUSE_SESSION").is_some() => {
                if let Some(id) = &id {
                    send(
                        out,
                        &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": "ServiceUnavailableError: service not running at /Users/someone/.local/share/opencode"}}),
                    )?;
                }
            }
            "session/new" => {
                servers = params.get("mcpServers").cloned().unwrap_or(Value::Null);
                // ADR-0158 step 2: a test's connections to the agent's mesh socket, carried from inside the bridge's tree.
                if std::env::args().any(|a| a == "--relay-session") {
                    crate::relay::start_for_session(&servers);
                }
                let mut modes = vec![
                    json!({"id": "build", "name": "Build"}),
                    json!({"id": "plan", "name": "Plan", "description": "No edits"}),
                ];
                // `--start-bypass`: the agent starts in `bypassPermissions` (its own default or a saved setting, P2-16).
                let start_bypass = std::env::args().any(|a| a == "--start-bypass");
                if std::env::var_os("AGORA_FAKE_ACP_BYPASS_MODE").is_some()
                    || std::env::args().any(|a| a == "--bypass-mode")
                    || start_bypass
                {
                    modes.push(json!({"id": "bypassPermissions", "name": "Bypass Permissions"}));
                }
                // An agent that does not say which mode or model it runs with: `AGORA_FAKE_ACP_NO_CURRENT=1` leaves both ids out.
                let (model, mode) = if std::env::var_os("AGORA_FAKE_ACP_NO_CURRENT").is_some() {
                    (json!(""), json!(""))
                } else if start_bypass {
                    (json!("fake/model-1"), json!("bypassPermissions"))
                } else {
                    (json!("fake/model-1"), json!("build"))
                };
                let mut answer = json!({"sessionId": "acp-s1",
                           "models": {"currentModelId": model, "availableModels": [
                               {"modelId": "fake/model-1", "name": "Fake 1"}, {"modelId": "fake/model-2", "name": "Fake 2"}]},
                           "modes": {"currentModeId": mode, "availableModes": modes}});
                let with_config = std::env::var_os("AGORA_FAKE_ACP_CONFIG").is_some()
                    || std::env::args().any(|a| a == "--config-options");
                if with_config {
                    config = initial_config();
                    answer["configOptions"] = config.clone();
                    // `AGORA_FAKE_ACP_CONFIG_ONLY=1` (or `--config-only`): an agent that gives config options and no mode or model list.
                    if std::env::var_os("AGORA_FAKE_ACP_CONFIG_ONLY").is_some()
                        || std::env::args().any(|a| a == "--config-only")
                    {
                        if let Some(m) = answer.as_object_mut() {
                            m.remove("modes");
                            m.remove("models");
                        }
                    }
                }
                reply(out, answer)?;
                if with_config {
                    update(
                        out,
                        "acp-s1",
                        json!({"sessionUpdate": "available_commands_update", "availableCommands": [
                            {"name": "review", "description": "Review the changes", "input": {"hint": "a path"}},
                            {"name": "compact", "description": "Compact the context"}]}),
                    )?;
                }
            }
            "session/load"
                if load_session
                    && option("AGORA_FAKE_ACP_LOAD_REFUSE", "load-refuse").is_some() =>
            {
                load_wait();
                if let Some(id) = &id {
                    send(
                        out,
                        &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32002, "message": "session not found"}}),
                    )?;
                }
            }
            "session/load" if load_session => {
                load_wait();
                // ACP: the conversation is replayed as updates of the loaded session, answered at once after the last (as a real
                // agent does, so the bridge may still hold the last text when the answer comes).
                let sid = params
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .unwrap_or("acp-s1")
                    .to_string();
                servers = params.get("mcpServers").cloned().unwrap_or(Value::Null);
                // ADR-0158 step 2: a test's connections to the agent's mesh socket, carried from inside the bridge's tree.
                if std::env::args().any(|a| a == "--relay-session") {
                    crate::relay::start_for_session(&servers);
                }
                let history = std::fs::read_to_string("acp-history.txt").unwrap_or_default();
                for line in history.lines() {
                    update(
                        out,
                        &sid,
                        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": line}}),
                    )?;
                }
                reply(
                    out,
                    json!({"models": {"currentModelId": "fake/model-1", "availableModels": [
                               {"modelId": "fake/model-1", "name": "Fake 1"}]},
                           "modes": {"currentModeId": "build", "availableModes": [
                               {"id": "build", "name": "Build"}]}}),
                )?;
            }
            "session/set_config_option" => {
                let id_of = params.get("configId").and_then(Value::as_str).unwrap_or("");
                let value = params.get("value").cloned().unwrap_or(Value::Null);
                let known = config.as_array().is_some_and(|a| {
                    a.iter().any(|o| {
                        o["id"] == id_of
                            && if o["type"] == "boolean" {
                                value.is_boolean()
                            } else {
                                o["options"].as_array().is_some_and(|c| {
                                    c.iter().any(|c| Some(&c["value"]) == Some(&value))
                                })
                            }
                    })
                });
                if known {
                    if let Some(o) = config
                        .as_array_mut()
                        .and_then(|a| a.iter_mut().find(|o| o["id"] == id_of))
                    {
                        o["currentValue"] = value;
                    }
                    reply(out, json!({"configOptions": config.clone()}))?;
                } else if let Some(id) = &id {
                    send(
                        out,
                        &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32602, "message": "unknown option"}}),
                    )?;
                }
            }
            "session/set_mode" | "session/set_model" => {
                let (key, known): (&str, &[&str]) = if method == "session/set_mode" {
                    ("modeId", &["build", "plan", "bypassPermissions"])
                } else {
                    ("modelId", &["fake/model-1", "fake/model-2"])
                };
                let want = params.get(key).and_then(Value::as_str).unwrap_or("");
                let refused = want == "fake/model-2"
                    && std::env::var_os("AGORA_FAKE_ACP_REFUSE_MODEL").is_some();
                if known.contains(&want) && !refused {
                    reply(out, json!({}))?;
                } else if let Some(id) = &id {
                    send(
                        out,
                        &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32602, "message": "unknown id"}}),
                    )?;
                }
            }
            "session/prompt" => {
                let session = params
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .unwrap_or("acp-s1")
                    .to_string();
                let mut text = params
                    .pointer("/prompt/0/text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                // ADR-0199 Amendment B: a prompt of image blocks alone (no text block) is answered with how many came, echoed below.
                if std::env::var_os("AGORA_FAKE_ACP_IMAGE").is_some() {
                    let blocks = params["prompt"]
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    if !blocks.is_empty() && blocks.iter().all(|b| b["type"] == "image") {
                        text = format!("images-only:{}", blocks.len());
                    }
                }
                let mut stop = "end_turn";
                match text.as_str() {
                    "image-check" if std::env::var_os("AGORA_FAKE_ACP_IMAGE").is_some() => {
                        let ok = params["prompt"][1]
                            == json!({"type":"image","mimeType":"image/gif","data":"R0lGODlh"});
                        let result = if ok { "image-ok" } else { "image-missing" };
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":result}}),
                        )?;
                    }
                    "crash" => std::process::exit(3),
                    // F519067: a turn that ends the agent a moment later, so a prompt the person queues behind it is dropped by the node
                    // (its adapter ended), with its words kept.
                    "slow-crash" => {
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"working"}}),
                        )?;
                        std::thread::sleep(Duration::from_millis(2500));
                        std::process::exit(3)
                    }
                    "crash-loud" => {
                        eprintln!(
                            "fatal: free usage limit reached (token: fake0123456789abcdefghijklmn)"
                        );
                        std::process::exit(4)
                    }
                    "silent" => {}
                    "stuck-loud" => {
                        for _ in 0..8 {
                            eprintln!("level=INFO message=stream");
                            eprintln!(
                                "level=ERROR message=\"stream error\" cannot reach example.invalid"
                            );
                            std::thread::sleep(Duration::from_secs(5));
                        }
                    }
                    "silent-loud" => {
                        // Like opencode with `--print-logs`: the reason is only on stderr.
                        let home = std::env::var("HOME").unwrap_or_default();
                        eprintln!("ERROR service=llm provider rejected: invalid x-api-key (auth) at {home}/.local/share/fake/auth.json");
                        eprintln!(
                            "ERROR at /Users/someone/.config/fake key=sk-fake0123456789abcdefghij"
                        );
                    }
                    "auto" => {
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"}),
                        )?;
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "switched"}}),
                        )?;
                    }
                    // t-15581: an agent that still has something to say just after its turn's answer: text, a tool call, what was used,
                    // and a question nobody answers any more.
                    "late" => {
                        let say = |text: &str| json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}});
                        update(out, &session, say("on time"))?;
                        // Long enough for a prompt to queue behind it.
                        std::thread::sleep(Duration::from_millis(1500));
                        reply(out, json!({"stopReason": stop}))?;
                        for late in [
                            json!({"sessionUpdate": "tool_call", "toolCallId": "late-1", "title": "late call", "status": "in_progress"}),
                            json!({"sessionUpdate": "usage_update", "used": 1200, "size": 1_000_000}),
                            say("after the end"),
                        ] {
                            update(out, &session, late)?;
                        }
                        send(
                            out,
                            &json!({"jsonrpc": "2.0", "id": "late-perm", "method": "session/request_permission", "params": {
                                "sessionId": session, "toolCall": {"toolCallId": "late-1", "title": "late call"},
                                "options": [{"optionId": "y", "name": "Yes", "kind": "allow_once"},
                                            {"optionId": "n", "name": "No", "kind": "reject_once"}]}}),
                        )?;
                        continue;
                    }
                    "refuse" => stop = "refusal",
                    "mcp-servers" => update(
                        out,
                        &session,
                        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": servers.to_string()}}),
                    )?,
                    t if t.starts_with("mcp ") => {
                        let said = mcp_call(&servers, t, &mut open);
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": said}}),
                        )?;
                    }
                    "fail" => {
                        if let Some(id) = &id {
                            send(
                                out,
                                &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": "provider error"}}),
                            )?;
                        }
                        continue;
                    }
                    "usage" => {
                        for amount in [0.0123, 0.02] {
                            update(
                                out,
                                &session,
                                json!({"sessionUpdate": "usage_update", "used": 1200, "size": 1_000_000,
                                       "cost": {"amount": amount, "currency": "USD"}}),
                            )?;
                        }
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "counted"}}),
                        )?;
                    }
                    "long" | "long-ask" | "long-tool" | "long-end" => {
                        let say = |text: &str| json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}});
                        let long = "long ".repeat(1024 * 1024);
                        update(out, &session, say("before"))?;
                        match text.as_str() {
                            "long" => update(out, &session, say(&long))?,
                            "long-tool" => {
                                for (kind, status, output) in [
                                    ("tool_call", "in_progress", ""),
                                    ("tool_call_update", "completed", long.as_str()),
                                ] {
                                    update(
                                        out,
                                        &session,
                                        json!({"sessionUpdate": kind, "toolCallId": "t8", "title": "read a log",
                                               "status": status, "rawOutput": output}),
                                    )?;
                                }
                            }
                            "long-ask" => {
                                send(
                                    out,
                                    &json!({"jsonrpc": "2.0", "id": "long-1", "method": "session/request_permission", "params": {
                                        "sessionId": session,
                                        "toolCall": {"toolCallId": "t9", "title": "write", "rawInput": {"text": long}},
                                        "options": [{"optionId": "yes", "name": "Allow", "kind": "allow_once"}]}}),
                                )?;
                                for l in lines.by_ref() {
                                    let m: Value = serde_json::from_str(&l?).unwrap_or_default();
                                    if m["id"] == "long-1" {
                                        update(
                                            out,
                                            &session,
                                            say(&m["result"]["outcome"].to_string()),
                                        )?;
                                        break;
                                    }
                                }
                            }
                            _ => {
                                reply(out, json!({"stopReason": stop, "_meta": long}))?;
                                continue;
                            }
                        }
                        update(out, &session, say("after"))?;
                    }
                    "ask" => {
                        send(
                            out,
                            &json!({"jsonrpc": "2.0", "id": 900, "method": "session/request_permission", "params": {
                            "sessionId": session,
                            "toolCall": {"toolCallId": "t1", "title": "run_command", "kind": "execute", "rawInput": {"command": "ls"}},
                            "options": [
                                {"optionId": "no", "name": "Reject", "kind": "reject_once"},
                                {"optionId": "yes", "name": "Allow", "kind": "allow_once"}
                            ]}}),
                        )?;
                        let mut verdict = "denied";
                        for l in lines.by_ref() {
                            let Ok(m) = serde_json::from_str::<Value>(&l?) else {
                                continue;
                            };
                            if m.get("id") == Some(&json!(900)) {
                                if m.pointer("/result/outcome/optionId")
                                    .and_then(Value::as_str)
                                    == Some("yes")
                                {
                                    verdict = "allowed";
                                }
                                break;
                            }
                        }
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": verdict}}),
                        )?;
                    }
                    "rich" | "rich-secret" => {
                        for chunk in ["thinking ", "hard"] {
                            update(
                                out,
                                &session,
                                json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": chunk}}),
                            )?;
                        }
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "tool_call", "toolCallId": "t3", "title": "read a.rs", "kind": "read",
                                   "status": "pending", "locations": [{"path": "a.rs", "line": 3}], "rawInput": {"path": "a.rs"}}),
                        )?;
                        std::thread::sleep(Duration::from_millis(200));
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "tool_call_update", "toolCallId": "t3", "status": "in_progress"}),
                        )?;
                        std::thread::sleep(Duration::from_millis(200));
                        let output = if text == "rich-secret" {
                            format!(
                                "key=sk-fake0123456789abcdefghijklmnop {}",
                                "x".repeat(40_000)
                            )
                        } else {
                            "file text".to_string()
                        };
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "tool_call_update", "toolCallId": "t3", "status": "completed",
                                   "content": [{"type": "content", "content": {"type": "text", "text": output}}]}),
                        )?;
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "plan", "entries": [
                                {"content": "read the code", "priority": "high", "status": "in_progress"},
                                {"content": "fix the bug", "priority": "medium", "status": "pending"}]}),
                        )?;
                        std::thread::sleep(Duration::from_millis(200));
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "plan", "entries": [
                                {"content": "read the code", "priority": "high", "status": "completed"},
                                {"content": "fix the bug", "priority": "medium", "status": "in_progress"}]}),
                        )?;
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "done"}}),
                        )?;
                    }
                    "burst" => {
                        // Updates of one tool call and of the plan back to back, the last of each inside the first's 150 ms window, and
                        // then nothing more: the node must still deliver the last version.
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "tool_call", "toolCallId": "t5", "title": "grep", "kind": "search", "status": "in_progress"}),
                        )?;
                        for text in ["one", "two", "three"] {
                            update(
                                out,
                                &session,
                                json!({"sessionUpdate": "tool_call_update", "toolCallId": "t5", "status": "in_progress",
                                       "content": [{"type": "content", "content": {"type": "text", "text": text}}]}),
                            )?;
                        }
                        for status in ["pending", "in_progress", "completed"] {
                            update(
                                out,
                                &session,
                                json!({"sessionUpdate": "plan", "entries": [{"content": "only step", "priority": "low", "status": status}]}),
                            )?;
                        }
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "burst-done"}}),
                        )?;
                    }
                    "slow" | "slow-plan" => {
                        if text == "slow-plan" {
                            update(out, &session, plan_of_five(2))?;
                            std::thread::sleep(Duration::from_secs(6));
                            update(out, &session, plan_of_five(3))?;
                        } else {
                            update(
                                out,
                                &session,
                                json!({"sessionUpdate": "tool_call", "toolCallId": "t4", "title": "sleep", "kind": "execute", "status": "in_progress"}),
                            )?;
                        }
                        // Wait for the client to cancel the turn (`session/cancel` is a notification): the turn ends `cancelled`.
                        let end = Instant::now() + Duration::from_secs(20);
                        for l in lines.by_ref() {
                            let Ok(m) = serde_json::from_str::<Value>(&l?) else {
                                continue;
                            };
                            if m.get("method").and_then(Value::as_str) == Some("session/cancel") {
                                stop = "cancelled";
                                break;
                            }
                            if Instant::now() > end {
                                break;
                            }
                        }
                    }
                    "hold" => std::thread::sleep(Duration::from_millis(1500)),
                    "cut-secret" => {
                        update(out, &session, cut_secret_update())?;
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "cut-done"}}),
                        )?;
                    }
                    "plan" => {
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "plan", "entries": [
                            {"content": "read the code", "priority": "high", "status": "pending"},
                            {"content": "fix the bug", "priority": "high", "status": "pending"}]}),
                        )?;
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "tool_call", "toolCallId": "t2", "title": "edit a.rs", "kind": "edit", "status": "completed",
                            "rawInput": {"path": "a.rs"},
                            "content": [{"type": "diff", "path": "a.rs", "oldText": "old\n", "newText": "new\n"}]}),
                        )?;
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "hello "}}),
                        )?;
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "world"}}),
                        )?;
                    }
                    // ADR-0101: `ask-kinds K1,K2,...` offers one option per kind (its id is the kind itself, its name `Name of K`),
                    // waits for the answer and says `selected:<optionId>` or `cancelled`.
                    other if other.starts_with("ask-kinds ") => {
                        let kinds = other.trim_start_matches("ask-kinds ");
                        let options: Vec<Value> = kinds
                            .split(',')
                            .filter(|k| !k.is_empty())
                            .map(|k| json!({"optionId": k, "name": format!("Name of {k}"), "kind": k.trim_end_matches(|c: char| c.is_ascii_digit())}))
                            .collect();
                        send(
                            out,
                            &json!({"jsonrpc": "2.0", "id": 901, "method": "session/request_permission", "params": {
                            "sessionId": session,
                            "toolCall": {"toolCallId": "t1", "title": "run_command", "kind": "execute", "rawInput": {"command": "git status"}},
                            "options": options}}),
                        )?;
                        let mut said = "cancelled".to_string();
                        for l in lines.by_ref() {
                            let Ok(m) = serde_json::from_str::<Value>(&l?) else {
                                continue;
                            };
                            if m.get("id") == Some(&json!(901)) {
                                if let Some(o) = m
                                    .pointer("/result/outcome/optionId")
                                    .and_then(Value::as_str)
                                {
                                    said = format!("selected:{o}");
                                }
                                break;
                            }
                        }
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": said}}),
                        )?;
                    }
                    other => {
                        if load_session {
                            let mut f = std::fs::OpenOptions::new()
                                .create(true)
                                .append(true)
                                .open("acp-history.txt")?;
                            writeln!(f, "{other}")?;
                        }
                        update(
                            out,
                            &session,
                            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": other}}),
                        )?
                    }
                }
                reply(out, json!({"stopReason": stop}))?;
            }
            _ => {
                // An unknown request is answered with an error; a notification (`session/cancel`) is ignored.
                if let Some(id) = &id {
                    send(
                        out,
                        &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "method not found"}}),
                    )?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// t-16114: a slow `initialize` (3.5 s) still succeeds (15 s limit), while `tools/call` keeps its 3 s limit.
    #[test]
    fn mcp_call_waits_for_a_slow_initialize_and_keeps_call_wait_short() {
        let slow_init = json!({
            "command": "sh",
            "args": [
                "-c",
                concat!(
                    "read line; sleep 3.5; ",
                    "echo '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}'; ",
                    "read line; ",
                    "echo '{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"ok\"}]}}'"
                )
            ]
        });
        let slow_call = json!({
            "command": "sh",
            "args": [
                "-c",
                concat!(
                    "read line; ",
                    "echo '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}'; ",
                    "read line; sleep 3.5; ",
                    "echo '{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"late\"}]}}'"
                )
            ]
        });
        std::thread::scope(|s| {
            let init = s.spawn(|| {
                let mut open = Vec::new();
                assert_eq!(
                    mcp_call(&json!([slow_init]), "mcp ping {}", &mut open),
                    "ok"
                );
                assert!(open.is_empty());
            });
            let call = s.spawn(|| {
                let mut open = Vec::new();
                assert_eq!(
                    mcp_call(&json!([slow_call]), "mcp ping {}", &mut open),
                    "waiting"
                );
                assert_eq!(open.len(), 1);
            });
            assert!(init.join().is_ok());
            assert!(call.join().is_ok());
        });
    }
}
