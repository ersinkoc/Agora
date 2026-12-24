//! ADR-0190 Amendment F (t-13516): a host-mode run may change its conversation (`/new`, `/resume` in WrongStack). Its `session_start`
//! moves the held session, so its later reports are taken, its mail is said and a restart brings the right one back; a child of it,
//! another event, a session another agent holds and one of another folder move nothing. The agent is the fake host.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::io::{BufRead, BufReader, Write};
#[path = "private_home/session.rs"]
mod session;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use agora_core::AgentId;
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
            node: "node-t13516".into(),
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
fn a_host_s_new_conversation_is_followed_and_nothing_else_is() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        eprintln!("skipped: no local sockets or terminals on this system");
        return;
    }
    let host_program = fake_agent_bin::path();
    let scratch = session::Session::new();
    let dir = scratch.0.clone();
    let repo = dir.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(dir.join("data/policy"), "mesh.wake_terminal = any\n").unwrap();
    let log = dir.join("host.log");
    // The only test of this file: the fake host finds its log, and the node the home its kind keeps its sessions in, by these.
    std::env::set_var("AGORA_FAKE_HOST_LOG", &log);
    std::env::set_var("HOME", &dir);
    let store = dir.join("store/some-project/2026-12-22");
    std::fs::create_dir_all(&store).unwrap();
    let kept = |id: &str, cwd: &str| {
        let line =
            json!({"type": "session_start", "id": format!("2026-12-22/{id}"), "checkout": cwd});
        std::fs::write(store.join(format!("{id}.jsonl")), format!("{line}\n")).unwrap();
    };
    kept("sess_far", &dir.join("elsewhere").display().to_string());
    // Made a moment ago, with no line in it yet.
    std::fs::write(store.join("sess_b.jsonl"), "").unwrap();
    let gate = |n: u8| dir.join(format!("go{n}")).display().to_string();
    let text = |s: &str| serde_json::to_string(s).unwrap();
    let step = |what: &str, event: &str, id: &str| {
        format!("[[step]]\n{what} = \"{event}\"\nsession_id = \"{id}\"\n")
    };
    let script = dir.join("script.toml");
    let steps = [
        step("report", "session_start", "sess_a"),
        format!("[[step]]\nwait_file = {}\n", text(&gate(1))),
        // `/new`, then a tool's end in the new conversation with mail waiting.
        step("report", "session_start", "sess_b"),
        step("report", "tool_end", "sess_b"),
        // Nothing else moves it.
        step("report", "tool_end", "sess_c"),
        step("report", "session_start", "sess_taken"),
        step("child_report", "session_start", "sess_child"),
        step("report", "session_start", "sess_far"),
        step("report", "tool_end", "sess_b"),
        // `/resume` of the first one, one above the checkout (refused), and the second again.
        step("report", "session_start", "sess_a"),
        step("report", "session_start", "sess_above"),
        step("report", "session_start", "sess_b"),
    ];
    std::fs::write(&script, steps.concat()).unwrap();
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    fake_agent_bin::hide_installed_host(&dir, &manifests);
    std::fs::write(
        manifests.join("hosted.toml"),
        format!(
            "kind = \"hosted\"\ndisplay_name = \"H\"\nversion = \"1\"\nmin_engine = 46\n\
             [process]\nlaunch = [{}, \"--host-script\", {}]\n\
             [mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{{socket}}\"\n\
             [host]\nargs = [\"--from-agora\"]\nprobe = [\"--version\", \"--json\"]\n\
             version_path = \"hostProtocol.version\"\nversions_path = \"hostProtocol.agoraVersions\"\nmin = 1\n\
             [resume]\nargv = [\"hosted\", \"--resume\", \"{{session_id}}\"]\n\
             [sessions]\nglob = \"{{home}}/store/*/*/sess_*.jsonl\"\n\
             select = {{ path = \"type\", equals = \"session_start\" }}\n\
             id = \"id\"\nid_after = \"/\"\ncwd = \"checkout\"\n",
            text(&host_program),
            text(&script.display().to_string()),
        ),
    )
    .unwrap();
    std::fs::write(
        manifests.join("still.toml"),
        "kind = \"still\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"git\", \"cat-file\", \"--batch\"]\n",
    )
    .unwrap();
    let start = || {
        Node::start(&NodeConfig {
            resume_all: false,
            node_id: "node-t13516".into(),
            socket: dir.join("c.sock"),
            data_dir: dir.join("data"),
            worktree_root: dir.join("worktrees"),
            manifests_dir: manifests.clone(),
            projects: vec![repo.clone()],
            limits: NodeLimits::default(),
        })
        .unwrap()
    };
    let n = start();
    let mut c = Client::connect(n.socket().unwrap()).unwrap();
    let mut begin = |kind: &str| {
        let r = c
            .call(Cmd::AgentStart(v1::AgentStart {
                kind: kind.into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap();
        let Some(Ok_::AgentStart(s)) = r.result else {
            panic!("not started");
        };
        AgentId::new(&s.agent_id)
    };
    let other = begin("still");
    n.supervisor
        .lock()
        .unwrap()
        .report_session(&other, "sess_taken")
        .unwrap();
    // The node probes the program when it starts; a launch never waits for it.
    let end = Instant::now() + Duration::from_secs(30);
    let agent = loop {
        let agent = begin("hosted");
        if n.supervisor.lock().unwrap().host_protocol(&agent).is_some() {
            break agent;
        }
        assert!(Instant::now() < end, "never started in host mode");
        std::thread::sleep(Duration::from_millis(100));
    };
    log_lines(&log, 1);
    let folder = n
        .supervisor
        .lock()
        .unwrap()
        .list()
        .into_iter()
        .find(|v| v.id == agent)
        .map(|v| v.worktree)
        .unwrap();
    kept("sess_a", &folder.display().to_string());
    kept(
        "sess_above",
        &folder.parent().unwrap().display().to_string(),
    );
    send(&n, "sender-1", agent.as_str(), "one");
    std::fs::write(gate(1), "").unwrap();
    let got = answers(&log_lines(&log, 11));
    let held = n.supervisor.lock().unwrap().session_of(&agent);
    drop(c);
    drop(n);
    // The machine starts again: what is offered is the conversation the run was in, not its first.
    let n = start();
    let kept_id = n.ledger.get(agent.as_str()).map(|e| e.session_id);
    drop(n);
    let audit: Vec<String> = std::fs::read_to_string(dir.join("data/session-switches.log"))
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap()["previous_session_id"].to_string())
        .collect();
    let taken = |i: usize| got[i].1["result"]["accepted"] == true;
    let refused = |i: usize| got[i].1["error"]["data"]["reason"] == "session";
    assert!(taken(0) && taken(1), "the new conversation: {got:?}");
    assert_eq!(got[2].1["result"]["mail"]["say"], "context", "{got:?}");
    assert_eq!(got[2].1["result"]["mail"]["count"], 1, "{got:?}");
    assert!(refused(3), "another event: {got:?}");
    assert!(refused(4), "held by another agent: {got:?}");
    assert!(refused(5), "a child: {got:?}");
    assert!(refused(6), "another folder's: {got:?}");
    assert!(taken(7), "still the second one: {got:?}");
    assert!(taken(8) && taken(10), "an earlier one: {got:?}");
    assert!(refused(9), "a folder above the checkout: {got:?}");
    assert_eq!(held.as_deref(), Some("sess_b"));
    assert_eq!(kept_id.as_deref(), Some("sess_b"));
    assert_eq!(audit, ["\"sess_a\"", "\"sess_b\"", "\"sess_a\""]);
}
