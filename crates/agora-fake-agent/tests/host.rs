//! ADR-0190 slice 5: the fake host against a stand-in report socket and a stand-in mesh bridge (no node): what it sends, in which
//! order, with which token, and how it answers a wake, misbehaviour included. The node's own tests drive it for real.
#![allow(clippy::expect_used, clippy::unwrap_used)] // tests

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
        .env("AGORA_HOST_PROTOCOL", "1")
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
