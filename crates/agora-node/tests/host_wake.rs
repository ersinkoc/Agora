//! ADR-0190 decision 3 (t-10436, slice 4): a run in host mode is woken by a `notifications/agora/unread` on its mesh connection, which
//! its host acknowledges with `agora/notify_ack` on the report socket; it is never typed into. The agent is the fake host
//! (`agora-fake-agent --from-agora`), which speaks MCP on its own socket in this test (`AGORA_FAKE_HOST_MESH=direct`; the bridge's own
//! test shows `agora mesh stdio` passes the line on as it is). No accounts or real agents.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_mesh::broker::AgentInfo;
use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::mesh_notice::Timing;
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
fn send(n: &Node, from: &str, to: &str, body: &str) -> impl FnMut(Value) -> Value {
    let sock = n
        .mesh
        .register(AgentInfo {
            id: AgentId::new(from),
            kind: "fixture".into(),
            node: "node-t10436".into(),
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
    let mut call = move |v: Value| -> Value {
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
    call
}

/// The fake host's log, once `done` says it holds what the test waits for.
fn log_until(file: &Path, what: &str, done: impl Fn(&[Value]) -> bool) -> Vec<Value> {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let lines: Vec<Value> = std::fs::read_to_string(file)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        if done(&lines) {
            return lines;
        }
        assert!(Instant::now() < end, "{what}: {lines:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn of<'a>(lines: &'a [Value], kind: &str) -> Vec<&'a Value> {
    lines.iter().filter(|l| l["kind"] == kind).collect()
}

/// The node's audit lines for host wakes.
fn host_lines(data: &Path) -> Vec<String> {
    std::fs::read_to_string(data.join("mesh-notices.log"))
        .unwrap_or_default()
        .lines()
        .filter(|l| l.contains(" host_notice "))
        .map(|l| l.split_once(' ').unwrap().1.to_string())
        .collect()
}

#[test]
fn a_host_is_woken_by_a_notice_it_acknowledges() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        eprintln!("skipped: no local sockets or terminals on this system");
        return;
    }
    let dir: PathBuf = std::env::temp_dir().join(format!("hostwake-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("policy"), "mesh.tell_idle = true\n").unwrap();
    let log = dir.join("host.log");
    // The only test of this file: the fake host finds its log and its mesh mode through the environment the node passes on.
    std::env::set_var("AGORA_FAKE_HOST_LOG", &log);
    std::env::set_var("AGORA_FAKE_HOST_MESH", "direct");
    let script = dir.join("script.toml");
    // A turn, so the run has worked; then idle, waiting for its wake.
    std::fs::write(
        &script,
        "[[step]]\nreport = \"turn_start\"\n[[step]]\nreport = \"turn_end\"\n[[step]]\nwait_unread = 1\n\
         [ack]\nreason = \"ok\"\naccepted = true\nturn_started = true\n",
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
        node_id: "node-t10436".into(),
        socket: dir.join("c.sock"),
        data_dir: data.clone(),
        worktree_root: dir.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: vec![repo],
        limits: NodeLimits::default(),
    })
    .unwrap();
    n.mesh.notices().set_timing(Timing {
        grace: Duration::from_secs(1),
        repeat: Duration::from_secs(300),
        retry: Duration::from_secs(1),
        quiet: Duration::from_secs(2),
    });
    let mut c = Client::connect(n.socket().unwrap()).unwrap();
    // A launch never waits for the probe: one before its answer runs as the screen kinds do.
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
    // A helper (another agent started it): the policy covers it.
    n.supervisor
        .lock()
        .unwrap()
        .set_parent(&agent, &AgentId::new("parent-1"));
    // Its turn is over and its connection is up before the mail comes.
    log_until(&log, "a turn and a connection", |l| {
        of(l, "report").len() >= 2 && of(l, "mesh").iter().any(|m| m["initialized"] == true)
    });
    let mut call = send(&n, "sender-1", agent.as_str(), "hello");
    // The wake: counts and words only, acknowledged, recorded as accepted.
    let lines = log_until(&log, "the wake", |l| {
        of(l, "ack").iter().any(|a| a["sent"] == true)
    });
    let wake = of(&lines, "unread")[0]["params"].clone();
    assert_eq!(wake["unread"], 1, "{wake}");
    assert_eq!(wake["direct"], 1, "{wake}");
    assert_eq!(wake["kinds"], json!(["message"]), "{wake}");
    assert!(
        wake.get("from").is_none() && wake.get("body").is_none(),
        "{wake}"
    );
    let ack = of(&lines, "ack")[0].clone();
    assert_eq!(ack["answer"]["result"]["accepted"], true, "{ack}");
    let end = Instant::now() + Duration::from_secs(20);
    while !host_lines(&data)
        .iter()
        .any(|l| l.ends_with(" accepted turn_started"))
    {
        assert!(Instant::now() < end, "{:?}", host_lines(&data));
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        host_lines(&data),
        [format!(
            "host_notice {} count=1 accepted turn_started",
            agent.as_str()
        )]
    );
    let inbox = call(json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
        "params":{"name":"inbox","arguments":{}}}));
    let text = inbox["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(text.matches("delivery_outcome").count(), 1, "{text}");
    assert!(
        text.contains("notice=started count=1 route=host reason=ok"),
        "{text}"
    );
    drop(call);
    drop(c);
    drop(n);
    let _ = std::fs::remove_dir_all(&dir);
}
