//! ADR-0190 decisions 2 and 6 (t-10435, slice 3): a run in host mode reports with the host's events. The event says the state, a
//! `turn_end` answer may block the stop with the mail line (never twice for the same items: a host has no stop hook that loops), and
//! a report whose answer may carry mail is taken only from the process the node started: a child of the host is refused. The agent is
//! the fake host (`agora-fake-agent --from-agora`), its script gated by files this test writes.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use agora_core::{AgentId, AgentState};
use agora_mesh::broker::AgentInfo;
use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
use serde_json::{json, Value};

fn git(dir: &Path, args: &[&str]) {
    assert!(Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .status()
        .unwrap()
        .success());
}

/// A direct message to `to` from a mesh agent this test registers.
fn send(n: &Node, from: &str, to: &str, body: &str) {
    let sock = n
        .mesh
        .register(AgentInfo {
            id: AgentId::new(from),
            kind: "fixture".into(),
            node: "node-t10435".into(),
            project: "p".into(),
            label: from.into(),
            worktree: String::new(),
            state: "idle".into(),
        })
        .unwrap();
    let mut w = agora_platform::local_connect(&sock).unwrap();
    let r = w.try_clone().unwrap();
    r.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut r = BufReader::new(r);
    let mut call = |v: Value| -> Value {
        w.write_all(format!("{v}\n").as_bytes()).unwrap();
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };
    call(
        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
    );
    let a = call(json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"send_message","arguments":{"to": to, "body": body}}}));
    assert_eq!(a["result"]["isError"], false, "{a}");
}

/// The fake host's log lines, once at least `count` report answers are there.
fn log_lines(file: &Path, count: usize) -> Vec<Value> {
    let end = Instant::now() + Duration::from_secs(40);
    loop {
        let lines: Vec<Value> = std::fs::read_to_string(file)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        if answers(&lines).len() >= count {
            return lines;
        }
        assert!(Instant::now() < end, "{} lines: {lines:?}", lines.len());
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The answers to the reports (`report`, `child_report`) in the log, in order.
fn answers(lines: &[Value]) -> Vec<(String, Value)> {
    lines
        .iter()
        .filter(|l| {
            l["kind"] == "report" || l["kind"] == "child_report" || l["kind"] == "raw_report"
        })
        .map(|l| {
            let event = l["event"]
                .as_str()
                .or_else(|| l["line"]["params"]["event"].as_str())
                .unwrap_or_default();
            (
                format!("{}:{event}", l["kind"].as_str().unwrap()),
                l["answer"].clone(),
            )
        })
        .collect()
}

#[test]
fn a_host_s_events_say_its_state_and_only_its_own_process_gets_its_mail() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        eprintln!("skipped: no local sockets or terminals on this system");
        return;
    }
    let dir: PathBuf = std::env::temp_dir().join(format!("hostrep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(dir.join("data/policy"), "mesh.wake_terminal = any\n").unwrap();
    let log = dir.join("host.log");
    // The only test of this file: the fake host finds its log through the environment the node passes on.
    std::env::set_var("AGORA_FAKE_HOST_LOG", &log);
    let gate = |n: u8| dir.join(format!("go{n}")).display().to_string();
    let script = dir.join("script.toml");
    std::fs::write(
        &script,
        format!(
            "[[step]]\nwait_file = {g1}\n\
             [[step]]\nchild_report = \"turn_end\"\n\
             [[step]]\nchild_report = \"approval_request\"\nstate = \"working\"\n\
             [[step]]\nwait_file = {g2}\n\
             [[step]]\nreport = \"turn_end\"\n\
             [[step]]\nreport = \"turn_end\"\n\
             [[step]]\nreport = \"a_newer_tool_s_event\"\nstate = \"working\"\n\
             [[step]]\nwait_file = {g3}\n\
             [[step]]\nreport = \"tool_end\"\n\
             [[step]]\nraw_report = {stand}\n\
             [[step]]\nwait_file = {g4}\n[[step]]\nreport = \"turn_end\"\n\
             [[step]]\nwait_file = {g5}\n[[step]]\nreport = \"turn_end\"\n\
             [[step]]\nwait_file = {g6}\n[[step]]\nreport = \"turn_end\"\n\
             [[step]]\nwait_file = {g7}\n[[step]]\nreport = \"turn_end\"\n\
             [[step]]\nreport = \"session_start\"\nsession_id = \"sess_host1\"\n\
             [[step]]\nreport = \"session_start\"\nsession_id = \"sess_other\"\n\
             [[step]]\nreport = \"a_newer_tool_s_event\"\nstate = \"working\"\n",
            g1 = serde_json::to_string(&gate(1)).unwrap(),
            g2 = serde_json::to_string(&gate(2)).unwrap(),
            g3 = serde_json::to_string(&gate(3)).unwrap(),
            g4 = serde_json::to_string(&gate(4)).unwrap(),
            g5 = serde_json::to_string(&gate(5)).unwrap(),
            g6 = serde_json::to_string(&gate(6)).unwrap(),
            g7 = serde_json::to_string(&gate(7)).unwrap(),
            // ADR-0175's stand in a stop hook (`stand_s`) does not apply to a host: refused, never parked.
            stand = serde_json::to_string(
                &json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_state",
                    "params": {"token": "@TOKEN@", "seq": 0, "event": "turn_end", "stand_s": 60}})
                .to_string()
            )
            .unwrap(),
        ),
    )
    .unwrap();
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    let text = |s: &str| serde_json::to_string(s).unwrap();
    std::fs::write(
        manifests.join("hosted.toml"),
        format!(
            "kind = \"hosted\"\ndisplay_name = \"H\"\nversion = \"1\"\nmin_engine = 42\n\
             [process]\nlaunch = [{}, \"--host-script\", {}]\n\
             [mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{{socket}}\"\n\
             [host]\nargs = [\"--from-agora\"]\nprobe = [\"--version\", \"--json\"]\n\
             version_path = \"hostProtocol.version\"\nversions_path = \"hostProtocol.agoraVersions\"\nmin = 1\n",
            text(&fake_agent_bin::path()),
            text(&script.display().to_string()),
        ),
    )
    .unwrap();
    let n = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-t10435".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: vec![repo],
        limits: NodeLimits::default(),
    })
    .unwrap();
    let mut c = Client::connect(n.socket().unwrap()).unwrap();
    // The node probes the program when it starts; a launch never waits for it, so one before the answer runs as the screen kinds do.
    let end = Instant::now() + Duration::from_secs(30);
    let agent = loop {
        let r = c
            .call(Cmd::AgentStart(v1::AgentStart {
                kind: "hosted".into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap();
        let Some(Ok_::AgentStart(s)) = r.result else {
            panic!("not started");
        };
        let agent = AgentId::new(&s.agent_id);
        if n.supervisor.lock().unwrap().host_protocol(&agent) == Some(2) {
            break agent;
        }
        assert!(Instant::now() < end, "never started in host mode");
        std::thread::sleep(Duration::from_millis(100));
    };
    // Another agent started it (ADR-0147 Amendment C does not hold its stop).
    n.supervisor
        .lock()
        .unwrap()
        .set_parent(&agent, &AgentId::new("parent-1"));
    send(&n, "sender-1", agent.as_str(), "one");

    // A child of the host: its `turn_end` (whose answer may block on mail) is refused; its `approval_request` carries no mail and is
    // taken under the tree rule, with the event's state (blocked), not the `working` it sent.
    std::fs::write(gate(1), "").unwrap();
    log_lines(&log, 2);
    let state = n
        .supervisor
        .lock()
        .unwrap()
        .list()
        .into_iter()
        .find(|v| v.id == agent)
        .map(|v| v.state);
    std::fs::write(gate(2), "").unwrap();
    log_lines(&log, 5);
    // A newer item: a tool's end during the turn gets the line (`context`), for both items.
    send(&n, "sender-2", agent.as_str(), "two");
    std::fs::write(gate(3), "").unwrap();
    log_lines(&log, 7);
    // ADR-0175's row: with a newer item before each, three stops in a row are blocked and the fourth is let through (forcing
    // `stop_hook_active` for a host does not bypass the row).
    for (g, answered) in [(4u8, 8usize), (5, 9), (6, 10), (7, 11)] {
        send(&n, &format!("sender-{g}"), agent.as_str(), "more");
        std::fs::write(gate(g), "").unwrap();
        log_lines(&log, answered);
    }
    let lines = log_lines(&log, 14);
    let session = n.supervisor.lock().unwrap().session_of(&agent);
    let got = answers(&lines);
    // ADR-0190 slice 6: the unknown word is audited once for the run, however often it comes, for `agora doctor`.
    let audit: Vec<String> = std::fs::read_to_string(dir.join("data/mesh-notices.log"))
        .unwrap_or_default()
        .lines()
        .filter(|l| l.contains(" host_event "))
        .map(|l| l.split_once(' ').unwrap().1.to_string())
        .collect();
    drop(c);
    drop(n);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(state, Some(AgentState::Blocked), "{lines:?}");
    assert_eq!(got.len(), 14, "{got:?}");
    assert_eq!(got[0].0, "child_report:turn_end");
    assert_eq!(
        got[0].1["error"]["data"]["reason"], "process",
        "a child's turn_end is refused: {got:?}"
    );
    assert_eq!(got[1].0, "child_report:approval_request");
    assert_eq!(got[1].1["result"]["accepted"], true, "{got:?}");
    assert!(got[1].1["result"].get("mail").is_none(), "{got:?}");
    assert_eq!(got[2].0, "report:turn_end");
    assert_eq!(got[2].1["result"]["mail"]["say"], "block", "{got:?}");
    assert_eq!(got[2].1["result"]["mail"]["count"], 1, "{got:?}");
    assert_eq!(got[3].0, "report:turn_end");
    assert_eq!(got[3].1["result"]["accepted"], true, "{got:?}");
    assert!(
        got[3].1["result"].get("mail").is_none(),
        "never twice for the same items: {got:?}"
    );
    assert_eq!(got[4].0, "report:a_newer_tool_s_event");
    assert_eq!(got[4].1["result"]["accepted"], true, "{got:?}");
    assert!(got[4].1["result"].get("mail").is_none(), "{got:?}");
    assert_eq!(got[5].0, "report:tool_end");
    assert_eq!(got[5].1["result"]["mail"]["say"], "context", "{got:?}");
    assert_eq!(got[5].1["result"]["mail"]["count"], 2, "{got:?}");
    assert_eq!(got[6].0, "raw_report:");
    assert_eq!(
        got[6].1["error"]["data"]["reason"], "event",
        "a host never stands in a stop: {got:?}"
    );
    for i in 7..10 {
        assert_eq!(got[i].0, "report:turn_end");
        assert_eq!(got[i].1["result"]["mail"]["say"], "block", "{i}: {got:?}");
    }
    assert_eq!(got[10].1["result"]["accepted"], true, "{got:?}");
    assert!(
        got[10].1["result"].get("mail").is_none(),
        "the fourth stop in a row is let through: {got:?}"
    );
    // The host's `session_start` binds the first conversation it names (ADR-0118 decision 6), and a later one changes it (ADR-0190
    // Amendment F; `host_sessions.rs`).
    assert_eq!(got[11].0, "report:session_start");
    assert_eq!(got[11].1["result"]["accepted"], true, "{got:?}");
    assert_eq!(got[12].1["result"]["accepted"], true, "{got:?}");
    assert_eq!(session.as_deref(), Some("sess_other"));
    assert_eq!(got[13].0, "report:a_newer_tool_s_event");
    assert_eq!(got[13].1["result"]["accepted"], true, "{got:?}");
    assert_eq!(
        audit,
        [format!(
            "host_event {} count=1 unknown event=a_newer_tool_s_event",
            agent.as_str()
        )],
        "once per run and word"
    );
}
