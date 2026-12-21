//! ADR-0190 slice 5: the fake host against a stand-in report socket and a stand-in mesh bridge (no node): what it sends, in which
//! order, with which token, and how it answers a wake, misbehaviour included. The node's own tests drive it for real.
#![allow(clippy::expect_used, clippy::unwrap_used)] // tests

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agora_platform::LocalStream;
use serde_json::{json, Value};

const TOKEN: &str = "tok-123";

fn fake() -> &'static str {
    env!("CARGO_BIN_EXE_agora-fake-agent")
}

struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn folder(name: &str) -> Folder {
    // Short: a Unix socket path has a small limit.
    let dir = std::env::temp_dir().join(format!("afh-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Folder(dir)
}

/// A stand-in for the node's report socket: every first line it gets, answered as ADR-0118/0190 say (a turn's end gets a mail block,
/// a wrong token is refused).
fn report_socket(path: &Path) -> Arc<Mutex<Vec<Value>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let listener = agora_platform::local_listen(path).unwrap();
    let kept = seen.clone();
    std::thread::spawn(move || {
        while let Ok(mut stream) = listener.accept() {
            let mut line = String::new();
            if BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut line)
                .is_err()
            {
                continue;
            }
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let answer = if message["params"]["token"] != TOKEN {
                json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32001, "message": "refused", "data": {"code": "agent.report_refused", "reason": "token"}}})
            } else if message["params"]["event"] == "turn_end" {
                json!({"jsonrpc": "2.0", "id": 1, "result": {"accepted": true, "mail": {"say": "block", "count": 2}}})
            } else {
                json!({"jsonrpc": "2.0", "id": 1, "result": {"accepted": true}})
            };
            kept.lock().unwrap().push(message);
            let _ = stream.write_all(format!("{answer}\n").as_bytes());
        }
    });
    seen
}

/// Runs the fake host with `script` against the stand-ins in `dir`, the stand-in bridge sending `mesh` (one message a line); returns
/// its log, one JSON value a line.
fn host(dir: &Path, script: &str, mesh: &str) -> Vec<Value> {
    host_speaking(dir, script, mesh, "1")
}

/// [`host`] with `AGORA_HOST_PROTOCOL` set to `protocol`.
fn host_speaking(dir: &Path, script: &str, mesh: &str, protocol: &str) -> Vec<Value> {
    let (script_file, mesh_file, config, log) = (
        dir.join("host.toml"),
        dir.join("mesh.jsonl"),
        dir.join("mcp.json"),
        dir.join("host.log"),
    );
    std::fs::write(&script_file, script).unwrap();
    std::fs::write(&mesh_file, mesh).unwrap();
    std::fs::write(
        &config,
        json!({"mcpServers": {"agora-mesh": {"command": fake(), "args": ["--host-mesh-stand-in", mesh_file]}}}).to_string(),
    )
    .unwrap();
    let mut child = Command::new(fake())
        .args(["--from-agora", "--host-script"])
        .arg(&script_file)
        .arg("--mcp-config")
        .arg(&config)
        .env("AGORA_AGENT_SOCKET", dir.join("s"))
        .env("AGORA_REPORT_TOKEN", TOKEN)
        .env("AGORA_HOST_PROTOCOL", protocol)
        .env("AGORA_AGENT_BIN", fake())
        .env("AGORA_FAKE_HOST_LOG", &log)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the fake host did not end"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    std::fs::read_to_string(&log)
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn of<'a>(log: &'a [Value], kind: &str) -> Vec<&'a Value> {
    log.iter().filter(|v| v["kind"] == kind).collect()
}

/// ADR-0190 decisions 2 and 3: the events in order with their states, `seq` rising, the run's token; the turn's end gets the node's
/// mail answer; a wake is acknowledged once with its `notice_id`; `unread: 0` is never acknowledged; a child's report comes from
/// another process.
#[test]
fn the_host_reports_its_events_and_acknowledges_a_wake() {
    let dir = folder("run");
    let seen = report_socket(&dir.0.join("s"));
    let script = r#"
        [[step]]
        report = "session_start"
        session_id = "s-1"
        [[step]]
        report = "turn_start"
        [[step]]
        report = "tool_end"
        [[step]]
        wait_unread = 1
        [[step]]
        report = "turn_end"
        [[step]]
        child_report = "tool_end"
        [[step]]
        report = "a_newer_word"
        [[step]]
        wait_ms = 400
        [[step]]
        report = "exit"
    "#;
    let mesh = [
        json!({"jsonrpc": "2.0", "method": "notifications/agora/unread", "params": {"unread": 2, "direct": 1, "kinds": ["ask", "message"], "notice_id": "n1"}}).to_string(),
        "wait_ms 100".into(),
        json!({"jsonrpc": "2.0", "method": "notifications/agora/unread", "params": {"unread": 0, "direct": 0, "kinds": [], "notice_id": "n2"}}).to_string(),
    ]
    .join("\n");
    let log = host(&dir.0, script, &mesh);

    let seen = seen.lock().unwrap().clone();
    let reports: Vec<&Value> = seen
        .iter()
        .filter(|m| m["method"] == "agora/report_state")
        .collect();
    let events: Vec<(&str, &str)> = reports
        .iter()
        .map(|m| {
            (
                m["params"]["event"].as_str().unwrap(),
                m["params"]["state"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        events,
        [
            ("session_start", "idle"),
            ("turn_start", "working"),
            ("tool_end", "working"),
            ("turn_end", "idle"),
            ("tool_end", "working"),
            ("a_newer_word", "working"),
            ("exit", "done"),
        ]
    );
    assert_eq!(reports[0]["params"]["session_id"], "s-1");
    assert!(reports.iter().all(|m| m["params"]["token"] == TOKEN));
    let seqs: Vec<u64> = reports
        .iter()
        .map(|m| m["params"]["seq"].as_u64().unwrap())
        .collect();
    assert!(seqs.windows(2).all(|w| w[0] < w[1]), "{seqs:?}");

    let acks: Vec<&Value> = seen
        .iter()
        .filter(|m| m["method"] == "agora/notify_ack")
        .collect();
    assert_eq!(acks.len(), 1, "{acks:?}");
    assert_eq!(
        acks[0]["params"],
        json!({"token": TOKEN, "notice_id": "n1", "accepted": true, "turn_started": true, "reason": "ok"})
    );

    let turn_end = of(&log, "report")
        .into_iter()
        .find(|v| v["event"] == "turn_end")
        .unwrap();
    assert_eq!(turn_end["answer"]["result"]["mail"]["say"], "block");
    let unread = of(&log, "unread");
    assert_eq!(unread.len(), 2);
    assert_eq!(unread[1]["params"]["unread"], 0);
    let start = of(&log, "start")[0]["pid"].as_u64().unwrap();
    let child = of(&log, "child_report")[0]["pid"].as_u64().unwrap();
    assert_ne!(start, child, "a child of the host sent it");
    assert_eq!(of(&log, "start")[0]["protocol"], "1");
}

/// ADR-0190 decision 3, misbehaviour for the node's tests: no acknowledgement, a wrong token (refused), a chosen reason, a late one,
/// and one sent by a child.
#[test]
fn the_host_misbehaves_when_its_script_says_so() {
    let wake = json!({"jsonrpc": "2.0", "method": "notifications/agora/unread", "params": {"unread": 1, "direct": 1, "kinds": ["message"], "notice_id": "w1"}}).to_string();
    let run = |name: &str, ack: &str| {
        let dir = folder(name);
        let seen = report_socket(&dir.0.join("s"));
        let script = format!("[[step]]\nwait_unread = 1\n[[step]]\nwait_ms = 600\n[ack]\n{ack}");
        let log = host(&dir.0, &script, &wake);
        let acks: Vec<Value> = seen
            .lock()
            .unwrap()
            .iter()
            .filter(|m| m["method"] == "agora/notify_ack")
            .cloned()
            .collect();
        (log, acks)
    };

    let (log, acks) = run("none", "mode = \"none\"\n");
    assert!(acks.is_empty());
    assert_eq!(of(&log, "ack")[0]["sent"], false);

    let (log, acks) = run("token", "token = \"wrong\"\n");
    assert_eq!(acks[0]["params"]["token"], "wrong-token");
    assert_eq!(
        of(&log, "ack")[0]["answer"]["error"]["data"]["code"],
        "agent.report_refused"
    );

    let (_, acks) = run(
        "busy",
        "reason = \"busy\"\naccepted = false\nturn_started = false\n",
    );
    assert_eq!(
        acks[0]["params"],
        json!({"token": TOKEN, "notice_id": "w1", "accepted": false, "turn_started": false, "reason": "busy"})
    );

    let started = Instant::now();
    let (_, acks) = run("late", "mode = \"late\"\ndelay_ms = 300\n");
    assert_eq!(acks.len(), 1);
    assert!(started.elapsed() >= Duration::from_millis(300));

    let (log, acks) = run("child", "from_child = true\n");
    assert_eq!(acks.len(), 1);
    let start = of(&log, "start")[0]["pid"].as_u64().unwrap();
    assert_ne!(of(&log, "ack")[0]["pid"].as_u64().unwrap(), start);
}

/// ADR-0190 decision 1: the probe's answer, as the node's tests need it.
#[test]
fn the_probe_answers_as_it_is_told() {
    let probe = |value: Option<&str>| {
        let mut command = Command::new(fake());
        command.args(["--version", "--json"]);
        match value {
            Some(v) => command.env("AGORA_FAKE_HOST_PROBE", v),
            None => command.env_remove("AGORA_FAKE_HOST_PROBE"),
        };
        command.output().unwrap()
    };
    let out = probe(None);
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(answer["hostProtocol"]["version"], 1);
    assert_eq!(answer["hostProtocol"]["agoraVersions"], json!([1, 2]));
    let given = r#"{"name":"old","version":"0.9"}"#;
    assert_eq!(
        String::from_utf8_lossy(&probe(Some(given)).stdout).trim(),
        given
    );
    assert!(serde_json::from_slice::<Value>(&probe(Some("notjson")).stdout).is_err());
    assert!(probe(Some("long")).stdout.len() > 64 * 1024);
    assert_eq!(probe(Some("fail")).status.code(), Some(1));
    // `--version` alone is still the Codex probe's answer, not this one.
    assert!(serde_json::from_slice::<Value>(
        &Command::new(fake())
            .arg("--version")
            .output()
            .unwrap()
            .stdout
    )
    .is_err());
}

// ---- t-12314: WrongStack's host protocol v3, a prompt's answer channel ----

/// How a stand-in node acknowledges a prompt line.
enum Acked {
    /// This line, as it is.
    With(Value),
    /// Nothing: the host gives up after 2 s.
    Nothing,
}

/// What the stand-in node does with a held prompt connection, on a thread of its own (the stream, a reader on it, every first line
/// the stand-in got so far).
type Driver = Box<dyn FnOnce(LocalStream, BufReader<LocalStream>, Seen) + Send>;
type Seen = Arc<Mutex<Vec<Value>>>;
/// Each card's results, by its place in the run.
type ByCard = Arc<Mutex<Vec<(usize, Vec<String>)>>>;
/// The frames a driver sends before it watches the connection close; what it saw.
type Frames = Box<dyn FnOnce(&mut LocalStream, &mut BufReader<LocalStream>) -> String + Send>;

/// A stand-in report socket for v3: a line with `params.request` gets the next `(ack, driver)`; every other line is answered as
/// [`report_socket`] does, accepted, on its one-shot connection.
fn prompt_socket(path: &Path, mut drivers: Vec<(Acked, Driver)>) -> Seen {
    drivers.reverse();
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let listener = agora_platform::local_listen(path).unwrap();
    let kept = seen.clone();
    std::thread::spawn(move || {
        while let Ok(mut stream) = listener.accept() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let prompt = message["params"].get("request").is_some();
            kept.lock().unwrap().push(message);
            if !prompt {
                let answer = json!({"jsonrpc": "2.0", "id": 1, "result": {"accepted": true}});
                let _ = stream.write_all(format!("{answer}\n").as_bytes());
                continue;
            }
            let Some((acked, driver)) = drivers.pop() else {
                continue;
            };
            if let Acked::With(ack) = acked {
                let _ = stream.write_all(format!("{ack}\n").as_bytes());
            }
            let seen = kept.clone();
            std::thread::spawn(move || driver(stream, reader, seen));
        }
    });
    seen
}

fn good_ack() -> Acked {
    Acked::With(json!({"jsonrpc": "2.0", "id": 1, "result": {"accepted": true}}))
}

/// Sends one `agora/answer` with `params` (JSON-RPC id `rpc`) and returns its result (`None`: the connection closed instead).
fn answer(
    stream: &mut LocalStream,
    reader: &mut BufReader<LocalStream>,
    rpc: u64,
    params: Value,
) -> Option<Value> {
    let frame = json!({"jsonrpc": "2.0", "id": rpc, "method": "agora/answer", "params": params});
    send_frame(stream, reader, &frame.to_string())
}

/// Sends `frame` and a newline, and returns the reply's `result` (checking its id), or `None` when the connection closed instead.
fn send_frame(
    stream: &mut LocalStream,
    reader: &mut BufReader<LocalStream>,
    frame: &str,
) -> Option<Value> {
    if stream.write_all(format!("{frame}\n").as_bytes()).is_err() {
        return None;
    }
    // macOS refuses the timeout on a socket its peer already closed (see `closes_within`).
    if reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_secs(5)))
        .is_err()
    {
        return None;
    }
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => {
            let reply: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(reply["jsonrpc"], "2.0");
            if let Ok(sent) = serde_json::from_str::<Value>(frame) {
                assert_eq!(reply["id"], sent["id"], "{reply}");
            }
            Some(reply["result"].clone())
        }
    }
}

/// How long until the connection closes (the reader sees its end), at most `limit`; `None`: still open. Only a timeout or an
/// interrupted read means open; every other error is the end as each OS says it (CI 50873374283): a closed Windows pipe reads as
/// `BrokenPipe`, and macOS refuses `set_read_timeout` (EINVAL) on a socket its peer has already closed.
fn closes_within(reader: &mut BufReader<LocalStream>, limit: Duration) -> Option<Duration> {
    let start = Instant::now();
    if reader.get_ref().set_read_timeout(Some(limit)).is_err() {
        return Some(start.elapsed());
    }
    let mut rest = Vec::new();
    match reader.read_to_end(&mut rest) {
        Ok(_) => Some(start.elapsed()),
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::WouldBlock
                    | std::io::ErrorKind::TimedOut
                    | std::io::ErrorKind::Interrupted
            ) =>
        {
            None
        }
        Err(_) => Some(start.elapsed()),
    }
}

fn status(result: &Option<Value>) -> &str {
    result
        .as_ref()
        .and_then(|r| r["status"].as_str())
        .unwrap_or("closed")
}

/// Waits until `seen` holds a report of `event`, at most 10 s.
fn wait_for(seen: &Seen, event: &str) {
    let start = Instant::now();
    while !seen
        .lock()
        .unwrap()
        .iter()
        .any(|m| m["params"]["event"] == event)
    {
        assert!(start.elapsed() < Duration::from_secs(10), "no {event}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn reports_of(seen: &Seen, event: &str) -> Vec<Value> {
    seen.lock()
        .unwrap()
        .iter()
        .filter(|m| m["params"]["event"] == event)
        .cloned()
        .collect()
}

const APPROVAL: &str = r#"{ id = "req-1", kind = "approval", title = "Run a command", tool = "bash", input = { command = "ls" }, allow_note = true, scopes = ["once", "session"], expires_ms = 120000 }"#;

/// Before v3 (`AGORA_HOST_PROTOCOL` 2) a prompt step is today's plain `approval_request`, with no `request`, on a one-shot
/// connection; the terminal's answer is today's plain `approval_resolved`.
#[test]
fn before_v3_a_prompt_is_a_plain_report() {
    let dir = folder("v2");
    let seen = prompt_socket(&dir.0.join("s"), Vec::new());
    let script = format!(
        "[[step]]\nprompt = \"approval\"\nsession_id = \"s-1\"\nrequest = {APPROVAL}\n[[step]]\nterminal = \"allow\"\n"
    );
    let log = host_speaking(&dir.0, &script, "", "2");
    let requests = reports_of(&seen, "approval_request");
    assert_eq!(requests.len(), 1);
    assert!(requests[0]["params"].get("request").is_none());
    assert_eq!(requests[0]["params"]["state"], "blocked");
    assert_eq!(requests[0]["params"]["session_id"], "s-1");
    let resolved = reports_of(&seen, "approval_resolved");
    assert_eq!(resolved.len(), 1);
    for key in ["id", "by", "decision", "request"] {
        assert!(resolved[0]["params"].get(key).is_none(), "{key}");
    }
    assert!(of(&log, "prompt").is_empty());
    assert!(of(&log, "channel_closed").is_empty());
    assert_eq!(of(&log, "report")[0]["answer"]["result"]["accepted"], true);
}

/// v3: the prompt line carries `params.request`; after a good acknowledgement the connection is held. An answer naming another
/// request id is stale; an allow once is accepted and resolves the card by `agora` (on a fresh connection); answers in the 2 s grace
/// are stale; then the held connection closes.
#[test]
fn v3_an_answer_on_the_held_connection_wins_then_the_grace_runs_out() {
    let dir = folder("v3ok");
    let results: Arc<Mutex<Vec<String>>> = Arc::default();
    let closed_after: Arc<Mutex<Option<Duration>>> = Arc::default();
    let (r, c) = (results.clone(), closed_after.clone());
    let driver: Driver = Box::new(move |mut stream, mut reader, seen| {
        let push = |v: Option<Value>| r.lock().unwrap().push(status(&v).to_string());
        push(answer(
            &mut stream,
            &mut reader,
            1,
            json!({"id": "req-other", "decision": "allow"}),
        ));
        push(answer(
            &mut stream,
            &mut reader,
            2,
            json!({"id": "req-1", "decision": "allow", "scope": "once"}),
        ));
        let accepted = Instant::now();
        wait_for(&seen, "approval_resolved");
        push(answer(
            &mut stream,
            &mut reader,
            3,
            json!({"id": "req-1", "decision": "deny"}),
        ));
        push(answer(
            &mut stream,
            &mut reader,
            4,
            json!({"id": "req-9", "decision": "allow"}),
        ));
        let left = Duration::from_secs(4).saturating_sub(accepted.elapsed());
        if closes_within(&mut reader, left).is_some() {
            *c.lock().unwrap() = Some(accepted.elapsed());
        }
    });
    let seen = prompt_socket(&dir.0.join("s"), vec![(good_ack(), driver)]);
    let script = format!(
        "[[step]]\nprompt = \"approval\"\nsession_id = \"s-1\"\nrequest = {APPROVAL}\n[[step]]\nwait_answer = 10000\n[[step]]\nwait_ms = 3000\n"
    );
    let log = host_speaking(&dir.0, &script, "", "3");

    let request = &reports_of(&seen, "approval_request")[0];
    assert_eq!(request["id"], 1);
    assert_eq!(request["params"]["state"], "blocked");
    assert_eq!(
        request["params"]["request"]["scopes"],
        json!(["once", "session"])
    );
    assert_eq!(request["params"]["request"]["input"]["command"], "ls");
    assert_eq!(
        *results.lock().unwrap(),
        ["stale", "accepted", "stale", "stale"]
    );
    let resolved = reports_of(&seen, "approval_resolved");
    assert_eq!(resolved.len(), 1, "{resolved:?}");
    assert_eq!(resolved[0]["params"]["id"], "req-1");
    assert_eq!(resolved[0]["params"]["by"], "agora");
    assert_eq!(resolved[0]["params"]["decision"], "allow");
    assert_eq!(resolved[0]["params"]["session_id"], "s-1");
    let closed = closed_after
        .lock()
        .unwrap()
        .expect("the held connection closed");
    assert!(
        closed >= Duration::from_millis(1500) && closed <= Duration::from_millis(3500),
        "{closed:?}"
    );

    let prompt = of(&log, "prompt");
    assert_eq!(prompt[0]["channel"], true);
    assert_eq!(prompt[0]["ack"]["result"]["accepted"], true);
    assert_eq!(of(&log, "answer").len(), 4);
    assert_eq!(of(&log, "waited_answer")[0]["retired"], true);
    let retired = of(&log, "retired");
    assert_eq!(retired.len(), 1);
    assert_eq!(retired[0]["by"], "agora");
    assert_eq!(of(&log, "channel_closed")[0]["why"], "grace");
}

/// v3's refusals, each with its exact reason, and the card stays live after each; the accepted answer then resolves it with its
/// decision (approvals `allow`/`deny`, forms `choose`/`answer`).
#[test]
fn v3_refuses_answers_its_card_cannot_take() {
    let dir = folder("v3no");
    let results: ByCard = Arc::default();
    let driver = |card: usize, answers: Vec<Value>| -> (Acked, Driver) {
        let r = results.clone();
        (
            good_ack(),
            Box::new(move |mut stream, mut reader, _| {
                let mut texts = Vec::new();
                for (n, params) in answers.into_iter().enumerate() {
                    let result = answer(&mut stream, &mut reader, n as u64 + 1, params);
                    texts.push(match result.as_ref().and_then(|r| r["reason"].as_str()) {
                        Some(reason) => reason.to_string(),
                        None => status(&result).to_string(),
                    });
                }
                r.lock().unwrap().push((card, texts));
            }),
        )
    };
    let drivers = vec![
        // An approval that offers only `once`.
        driver(
            0,
            vec![
                json!({"id": "a-1", "decision": "allow", "scope": "session"}),
                json!({"id": "a-1", "decision": "allow", "scope": "always"}),
                json!({"id": "a-1", "decision": "allow", "scope": "once", "note": "x"}),
                json!({"id": "a-1", "decision": "deny", "note": "   "}),
                json!({"id": "a-1", "decision": "deny", "note": "n".repeat(4097)}),
                json!({"id": "a-1", "decision": "maybe"}),
                json!({"id": 7, "decision": "allow"}),
                json!({"id": "a-1", "decision": "deny", "note": "not that file"}),
            ],
        ),
        // A truncated approval: no remote allow.
        driver(
            1,
            vec![
                json!({"id": "a-2", "decision": "allow"}),
                json!({"id": "a-2", "decision": "deny"}),
            ],
        ),
        // A single choice without free text.
        driver(
            2,
            vec![
                json!({"id": "c-1", "decision": "choose", "option": "mysql"}),
                json!({"id": "c-1", "decision": "choose", "options": ["pg", "sqlite"]}),
                json!({"id": "c-1", "decision": "choose", "option": "pg", "options": ["pg"]}),
                json!({"id": "c-1", "decision": "answer", "text": "pg please"}),
                json!({"id": "c-1", "decision": "choose", "option": "pg"}),
            ],
        ),
        // A multi-question form.
        driver(
            3,
            vec![
                json!({"id": "f-1", "decision": "answer", "answers": [{"id": "db", "decision": "choose", "option": "pg"}]}),
                json!({"id": "f-1", "decision": "answer", "answers": [
                    {"id": "db", "decision": "choose", "option": "pg"},
                    {"id": "version", "decision": "answer", "text": "16"},
                    {"id": "nope", "decision": "answer", "text": "x"},
                ]}),
                json!({"id": "f-1", "decision": "answer", "answers": [
                    {"id": "db", "decision": "choose", "options": ["pg", "sqlite"]},
                    {"id": "version", "decision": "answer", "text": "16"},
                ]}),
                json!({"id": "f-1", "decision": "answer", "answers": [
                    {"id": "db", "decision": "choose", "option": "pg"},
                    {"id": "version", "decision": "answer", "text": "16"},
                ]}),
            ],
        ),
    ];
    let seen = prompt_socket(&dir.0.join("s"), drivers);
    let script = r#"
        [[step]]
        prompt = "approval"
        request = { id = "a-1", kind = "approval", title = "t", tool = "bash", input = { command = "rm x" }, allow_note = true, scopes = ["once"] }
        [[step]]
        wait_answer = 10000
        [[step]]
        prompt = "approval"
        request = { id = "a-2", kind = "approval", title = "t", tool = "bash", input = { preview = "…" }, truncated = true, scopes = [] }
        [[step]]
        wait_answer = 10000
        [[step]]
        prompt = "input"
        request = { id = "c-1", kind = "choice", question = "Which database?", options = [{ id = "pg", label = "Postgres" }, { id = "sqlite", label = "SQLite" }], allow_free_text = false, multiple = false, required = true, expires_ms = 0 }
        [[step]]
        wait_answer = 10000
        [[step]]
        prompt = "input"
        [step.request]
        id = "f-1"
        kind = "question"
        title = "Setup"
        expires_ms = 0
        questions = [
            { id = "db", tab = "DB", kind = "choice", question = "Database?", options = [{ id = "pg", label = "Postgres" }, { id = "sqlite", label = "SQLite" }], multiple = false, required = true },
            { id = "version", tab = "Version", kind = "question", question = "Which version?", required = true },
            { id = "notes", tab = "Notes", kind = "question", question = "Anything else?", required = false },
        ]
        [[step]]
        wait_answer = 10000
    "#;
    let log = host_speaking(&dir.0, script, "", "3");
    let start = Instant::now();
    while results.lock().unwrap().len() < 4 && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut results = results.lock().unwrap().clone();
    results.sort_by_key(|(card, _)| *card);
    let results: Vec<String> = results.into_iter().flat_map(|(_, texts)| texts).collect();
    assert_eq!(
        results,
        [
            "unsupported scope",
            "unsupported scope",
            "invalid decision or fields",
            "invalid or unsupported note",
            "invalid or unsupported note",
            "invalid decision or fields",
            "invalid request id",
            "accepted",
            "review complete input in terminal",
            "accepted",
            "invalid answer or option",
            "invalid answer or option",
            "invalid answer or option",
            "invalid answer or option",
            "accepted",
            "invalid answer or option",
            "invalid answer or option",
            "invalid answer or option",
            "accepted",
        ]
    );
    let decisions = |event: &str| -> Vec<(String, String)> {
        reports_of(&seen, event)
            .iter()
            .map(|m| {
                (
                    m["params"]["id"].as_str().unwrap().to_string(),
                    m["params"]["decision"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    };
    assert_eq!(
        decisions("approval_resolved"),
        [("a-1".into(), "deny".into()), ("a-2".into(), "deny".into())]
    );
    assert_eq!(
        decisions("input_resolved"),
        [
            ("c-1".into(), "choose".into()),
            ("f-1".into(), "answer".into())
        ]
    );
    assert_eq!(reports_of(&seen, "input_request").len(), 2);
    assert!(of(&log, "waited_answer")
        .iter()
        .all(|w| w["retired"] == true));
}

/// v3, the terminal first: the card resolves by `terminal`, an answer then is stale, and the held connection closes after the grace.
#[test]
fn v3_the_terminal_answers_first() {
    let dir = folder("v3term");
    let results: Arc<Mutex<Vec<String>>> = Arc::default();
    let closed_after: Arc<Mutex<Option<Duration>>> = Arc::default();
    let (r, c) = (results.clone(), closed_after.clone());
    let driver: Driver = Box::new(move |mut stream, mut reader, seen| {
        wait_for(&seen, "approval_resolved");
        let resolved = Instant::now();
        let result = answer(
            &mut stream,
            &mut reader,
            1,
            json!({"id": "req-1", "decision": "allow"}),
        );
        r.lock().unwrap().push(status(&result).to_string());
        if closes_within(&mut reader, Duration::from_secs(4)).is_some() {
            *c.lock().unwrap() = Some(resolved.elapsed());
        }
    });
    let seen = prompt_socket(&dir.0.join("s"), vec![(good_ack(), driver)]);
    let script = format!(
        "[[step]]\nprompt = \"approval\"\nrequest = {APPROVAL}\n[[step]]\nwait_ms = 200\n[[step]]\nterminal = \"deny\"\n[[step]]\nwait_ms = 3000\n"
    );
    let log = host_speaking(&dir.0, &script, "", "3");
    assert_eq!(*results.lock().unwrap(), ["stale"]);
    let resolved = reports_of(&seen, "approval_resolved");
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0]["params"]["by"], "terminal");
    assert_eq!(resolved[0]["params"]["decision"], "deny");
    let closed = closed_after.lock().unwrap().expect("closed");
    assert!(closed <= Duration::from_millis(3500), "{closed:?}");
    assert_eq!(of(&log, "channel_closed")[0]["why"], "grace");
}

/// v3, an acknowledgement that does not open the channel (accepted false, id 2, none within 2 s): the host closes the connection and
/// the card is terminal-only, its resolution still reported. A `retire` step withdraws a card as the system.
#[test]
fn v3_a_bad_acknowledgement_leaves_no_channel() {
    let dir = folder("v3ack");
    let closed: Arc<Mutex<Vec<Option<Duration>>>> = Arc::default();
    let watcher = |limit: u64| -> Driver {
        let c = closed.clone();
        Box::new(move |_stream, mut reader, _| {
            let when = closes_within(&mut reader, Duration::from_secs(limit));
            c.lock().unwrap().push(when);
        })
    };
    let drivers = vec![
        (
            Acked::With(json!({"jsonrpc": "2.0", "id": 1, "result": {"accepted": false}})),
            watcher(2),
        ),
        (
            Acked::With(json!({"jsonrpc": "2.0", "id": 2, "result": {"accepted": true}})),
            watcher(2),
        ),
        (Acked::Nothing, watcher(4)),
    ];
    let seen = prompt_socket(&dir.0.join("s"), drivers);
    let one = |id: &str, end: &str| {
        format!(
            "[[step]]\nprompt = \"approval\"\nrequest = {{ id = \"{id}\", kind = \"approval\", title = \"t\", tool = \"bash\", input = {{}}, scopes = [\"once\"] }}\n[[step]]\n{end}\n"
        )
    };
    let script = [
        one("b-1", "terminal = \"allow\""),
        one("b-2", "terminal = \"deny\""),
        one("b-3", "retire = \"cancelled\""),
    ]
    .concat();
    let started = Instant::now();
    let log = host_speaking(&dir.0, &script, "", "3");
    assert!(
        started.elapsed() >= Duration::from_secs(2),
        "the third waited for its ack"
    );
    let prompts = of(&log, "prompt");
    assert_eq!(prompts.len(), 3);
    assert!(prompts.iter().all(|p| p["channel"] == false), "{prompts:?}");
    assert_eq!(prompts[0]["ack"]["result"]["accepted"], false);
    assert_eq!(prompts[1]["ack"]["id"], 2);
    assert_eq!(prompts[2]["ack"], Value::Null);
    assert_eq!(prompts[2]["why"], "timeout");
    let resolved: Vec<(Value, Value, Value)> = reports_of(&seen, "approval_resolved")
        .iter()
        .map(|m| {
            (
                m["params"]["id"].clone(),
                m["params"]["by"].clone(),
                m["params"]["decision"].clone(),
            )
        })
        .collect();
    assert_eq!(
        resolved,
        [
            (json!("b-1"), json!("terminal"), json!("allow")),
            (json!("b-2"), json!("terminal"), json!("deny")),
            (json!("b-3"), json!("system"), json!("cancelled")),
        ]
    );
    let start = Instant::now();
    while closed.lock().unwrap().len() < 3 && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let closed = closed.lock().unwrap().clone();
    assert_eq!(closed.len(), 3);
    assert!(closed.iter().all(Option::is_some), "{closed:?}");
    assert!(of(&log, "channel_closed").is_empty());
}

/// v3, frames that close the held connection: a notification (no id), the 33rd frame (the acknowledgement and 31 answers are the
/// most), an oversized frame. The card stays live without its channel; the terminal still resolves it.
#[test]
fn v3_a_bad_frame_closes_the_channel() {
    let dir = folder("v3frame");
    let gate = |n: u8| dir.0.join(format!("go{n}"));
    let outcome: Arc<Mutex<Vec<String>>> = Arc::default();
    let closer = |n: u8, frames: Frames| -> (Acked, Driver) {
        let (o, gate) = (outcome.clone(), gate(n));
        (
            good_ack(),
            Box::new(move |mut stream, mut reader, _| {
                let mut text = frames(&mut stream, &mut reader);
                if closes_within(&mut reader, Duration::from_secs(2)).is_none() {
                    text.push_str(" open");
                }
                o.lock().unwrap().push(text);
                std::fs::write(gate, "").unwrap();
            }),
        )
    };
    let drivers = vec![
        closer(
            1,
            Box::new(|stream, reader| {
                let note = json!({"jsonrpc": "2.0", "method": "agora/answer", "params": {"id": "n-1", "decision": "allow"}});
                status(&send_frame(stream, reader, &note.to_string())).to_string()
            }),
        ),
        closer(
            2,
            Box::new(|stream, reader| {
                let mut stale = 0;
                for n in 1..=31 {
                    let r = answer(
                        stream,
                        reader,
                        n,
                        json!({"id": "n-other", "decision": "allow"}),
                    );
                    if status(&r) == "stale" {
                        stale += 1;
                    }
                }
                let last = answer(
                    stream,
                    reader,
                    32,
                    json!({"id": "n-2", "decision": "allow"}),
                );
                format!("{stale} {}", status(&last))
            }),
        ),
        closer(
            3,
            Box::new(|stream, reader| {
                let big = json!({"jsonrpc": "2.0", "id": 1, "method": "agora/answer", "params": {"id": "n-3", "decision": "deny", "note": "x".repeat(70 * 1024)}});
                status(&send_frame(stream, reader, &big.to_string())).to_string()
            }),
        ),
    ];
    let seen = prompt_socket(&dir.0.join("s"), drivers);
    let one = |n: u8| {
        format!(
            "[[step]]\nprompt = \"approval\"\nrequest = {{ id = \"n-{n}\", kind = \"approval\", title = \"t\", tool = \"bash\", input = {{}}, allow_note = true, scopes = [\"once\"] }}\n[[step]]\nwait_file = {:?}\n[[step]]\nterminal = \"allow\"\n",
            gate(n).display().to_string()
        )
    };
    let script = [one(1), one(2), one(3)].concat();
    let log = host_speaking(&dir.0, &script, "", "3");
    assert_eq!(*outcome.lock().unwrap(), ["closed", "31 closed", "closed"]);
    let why: Vec<&str> = of(&log, "channel_closed")
        .iter()
        .map(|c| c["why"].as_str().unwrap())
        .collect();
    assert_eq!(why, ["notification", "too many frames", "oversize"]);
    let resolved: Vec<Value> = reports_of(&seen, "approval_resolved")
        .iter()
        .map(|m| m["params"]["by"].clone())
        .collect();
    assert_eq!(
        resolved,
        [json!("terminal"), json!("terminal"), json!("terminal")]
    );
}

/// v3's probe answer is given verbatim through `AGORA_FAKE_HOST_PROBE`.
#[test]
fn the_probe_can_offer_v3() {
    let v3 = r#"{"name":"agora-fake-agent","hostProtocol":{"version":1,"agoraVersions":[1,2,3]}}"#;
    let out = Command::new(fake())
        .args(["--version", "--json"])
        .env("AGORA_FAKE_HOST_PROBE", v3)
        .output()
        .unwrap();
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(answer["hostProtocol"]["agoraVersions"], json!([1, 2, 3]));
}
