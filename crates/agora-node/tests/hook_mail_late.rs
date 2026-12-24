//! ADR-0175 decision 1 (t-6388): the node keeps a hook's mail verdict (a line in the turn, a blocked stop) only when it answers while the
//! hook still waits. `agora agent report` waits at most 2 s in all (crates/agora/src/reportcmd.rs `BUDGET`): a node held up longer (a
//! launch holds the supervisor) answers without mail and counts nothing. Otherwise the hook printed nothing and the tool's stop went
//! through, yet the run's block, budget and `told` were counted, and `told` kept the typed wake (decision 2's fallback) from those
//! items. The agent is a shell that sends its Stop reports with the fake agent's `--send-report`, from inside its own tree as a hook
//! would; the test holds the supervisor for 3 s while the second one is sent.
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
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
use serde_json::{json, Value};

/// The hook command's whole budget (reportcmd.rs `BUDGET`).
const HOOK_BUDGET: Duration = Duration::from_secs(2);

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

fn q(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn stop_line(seq: u64) -> String {
    json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_state",
        "params": {"token": "@TOKEN@", "state": "idle", "seq": seq, "event": "Stop"}})
    .to_string()
}

/// The answer the agent's reporter wrote to `file`, and when it was seen.
fn answer(file: &Path) -> (Value, Instant) {
    let end = Instant::now() + Duration::from_secs(40);
    loop {
        if let Ok(text) = std::fs::read_to_string(file) {
            return (serde_json::from_str(&text).unwrap(), Instant::now());
        }
        assert!(Instant::now() < end, "no answer at {}", file.display());
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A direct message to `to` from a mesh agent this test registers.
fn send(n: &Node, from: &str, to: &str, body: &str) {
    let sock = n
        .mesh
        .register(AgentInfo {
            id: AgentId::new(from),
            kind: "fixture".into(),
            node: "node-t6388".into(),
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

fn blocks_in_audit(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("data").join(agora_node::mesh_notice::AUDIT_FILE))
        .unwrap_or_default()
        .lines()
        .filter(|l| l.ends_with("hook_block"))
        .count()
}

#[test]
fn a_verdict_answered_after_the_hooks_budget_is_neither_kept_nor_given() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED
        || !agora_platform::PTY_SUPPORTED
        || !agora_platform::HOOK_COMMANDS_POSIX
    {
        eprintln!("skipped: no shell reporters on this system");
        return;
    }
    let dir: PathBuf = std::env::temp_dir().join(format!("hmlate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(dir.join("data/policy"), "mesh.wake_terminal = any\n").unwrap();
    let fake = fake_agent_bin::path();
    let gate = |n: u8| dir.join(format!("go{n}")).display().to_string();
    let out = |n: u8| dir.join(format!("answer{n}"));
    let step = |n: u8, seq: u64| {
        format!(
            "while [ ! -e {} ]; do sleep 0.02; done\n{} --send-report {} {}\n",
            q(&gate(n)),
            q(&fake),
            q(&stop_line(seq)),
            q(&out(n).display().to_string())
        )
    };
    std::fs::write(
        dir.join("agent.sh"),
        format!("{}{}sleep 600\n", step(1, 1), step(2, 2)),
    )
    .unwrap();
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("mailed.toml"),
        format!(
            "kind = \"mailed\"\ndisplay_name = \"M\"\nversion = \"1\"\nmin_engine = 33\n[process]\nlaunch = [\"sh\", {}]\n\
             [mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{{socket}}\"\n\
             [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{hooks_file}}\"]\n\
             [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\nmail = \"stop\"\n",
            serde_json::to_string(&dir.join("agent.sh").display().to_string()).unwrap()
        ),
    )
    .unwrap();
    let n = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-t6388".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: vec![repo],
        limits: NodeLimits::default(),
    })
    .unwrap();
    let mut c = Client::connect(n.socket().unwrap()).unwrap();
    let r = c
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "mailed".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(Ok_::AgentStart(s)) = r.result else {
        panic!("not started");
    };
    let agent = AgentId::new(&s.agent_id);
    // Another agent started it (ADR-0147 Amendment C does not hold its stop), as `agent_start` does.
    n.supervisor
        .lock()
        .unwrap()
        .set_parent(&agent, &AgentId::new("parent-1"));

    // Control: a message waits; the stop is answered at once with a block, and kept once.
    send(&n, "sender-1", agent.as_str(), "one");
    let sent = Instant::now();
    std::fs::write(gate(1), "").unwrap();
    let (a, at) = answer(&out(1));
    assert_eq!(a["result"]["mail"]["say"], "block", "{a}");
    assert!(
        at.duration_since(sent) < HOOK_BUDGET,
        "{:?}",
        at.duration_since(sent)
    );
    assert_eq!(blocks_in_audit(&dir), 1);

    // A newer message; the node is held (as a launch holds the supervisor) past the hook's whole budget while the stop is reported.
    send(&n, "sender-2", agent.as_str(), "two");
    let held = n.supervisor.lock().unwrap();
    let sent = Instant::now();
    std::fs::write(gate(2), "").unwrap();
    std::thread::sleep(Duration::from_secs(3));
    drop(held);
    let (a, at) = answer(&out(2));
    let late = at.duration_since(sent);
    let kept = blocks_in_audit(&dir);
    drop(n);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        late > HOOK_BUDGET,
        "the hold did not outlast the hook's budget: {late:?}"
    );
    assert_eq!(a["result"]["accepted"], true, "{a}");
    assert!(
        a["result"].get("mail").is_none(),
        "no verdict for a hook that gave up: {a}"
    );
    assert_eq!(kept, 1, "nothing counted for the late answer");
}

/// A run a person started may not stand by before a turn of it ended. A stop reported while the node is held up carries no verdict, but
/// the turn did end: the stand that follows it parks, and a message wakes the run.
#[test]
fn a_first_turns_end_reported_late_still_lets_a_persons_run_stand_by() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED
        || !agora_platform::PTY_SUPPORTED
        || !agora_platform::HOOK_COMMANDS_POSIX
    {
        eprintln!("skipped: no shell reporters on this system");
        return;
    }
    let dir: PathBuf = std::env::temp_dir().join(format!("hmturn-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(dir.join("data/policy"), "mesh.wake_terminal = any\n").unwrap();
    let fake = fake_agent_bin::path();
    let gate = |n: u8| dir.join(format!("go{n}")).display().to_string();
    let out = |n: u8| dir.join(format!("answer{n}"));
    let stand_only = json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_state",
        "params": {"token": "@TOKEN@", "seq": 2, "event": "Stop", "stand_s": 60}})
    .to_string();
    let step = |n: u8, seq: u64| {
        format!(
            "while [ ! -e {} ]; do sleep 0.02; done\n{} --send-report {} {}\n",
            q(&gate(n)),
            q(&fake),
            q(&if n == 1 {
                stop_line(seq)
            } else {
                stand_only.clone()
            }),
            q(&out(n).display().to_string())
        )
    };
    std::fs::write(
        dir.join("agent.sh"),
        format!("{}{}sleep 600\n", step(1, 1), step(2, 2)),
    )
    .unwrap();
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("mailed.toml"),
        format!(
            "kind = \"mailed\"\ndisplay_name = \"M\"\nversion = \"1\"\nmin_engine = 33\n[process]\nlaunch = [\"sh\", {}]\n\
             [mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{{socket}}\"\n\
             [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{hooks_file}}\"]\n\
             [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\nmail = \"stop\"\n",
            serde_json::to_string(&dir.join("agent.sh").display().to_string()).unwrap()
        ),
    )
    .unwrap();
    let n = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-t6388".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: vec![repo],
        limits: NodeLimits::default(),
    })
    .unwrap();
    let mut c = Client::connect(n.socket().unwrap()).unwrap();
    let r = c
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "mailed".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(Ok_::AgentStart(s)) = r.result else {
        panic!("not started");
    };
    let agent = AgentId::new(&s.agent_id);
    let held = n.supervisor.lock().unwrap();
    std::fs::write(gate(1), "").unwrap();
    std::thread::sleep(Duration::from_secs(3));
    drop(held);
    let (a, _) = answer(&out(1));
    assert_eq!(a["result"]["accepted"], true, "{a}");
    std::fs::write(gate(2), "").unwrap();
    let stands = || {
        std::fs::read_to_string(dir.join("data").join(agora_node::mesh_notice::AUDIT_FILE))
            .unwrap_or_default()
    };
    let end = Instant::now() + Duration::from_secs(20);
    while !stands().contains(" stand ") {
        assert!(Instant::now() < end, "the stand was never judged");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(stands().contains(" stand parked"), "{}", stands());
    send(&n, "sender-1", agent.as_str(), "one");
    let (a, _) = answer(&out(2));
    drop(n);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(a["result"]["mail"]["say"], "block", "{a}");
}

/// t-6331 with t-6388: a `Stop` report that stands by (`stand_s`, Codex's blocking `Stop`) is waited for by its hook for the whole
/// stand, so a verdict the node gives after the plain report's second still reaches it: it is given and kept. The same hold as above.
#[test]
fn a_standing_reports_verdict_given_past_a_second_is_kept_and_given() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED
        || !agora_platform::PTY_SUPPORTED
        || !agora_platform::HOOK_COMMANDS_POSIX
    {
        eprintln!("skipped: no shell reporters on this system");
        return;
    }
    let dir: PathBuf = std::env::temp_dir().join(format!("hmstand-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(dir.join("data/policy"), "mesh.wake_terminal = any\n").unwrap();
    let gate = dir.join("go").display().to_string();
    let out = dir.join("answer");
    let standing = json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_state",
        "params": {"token": "@TOKEN@", "state": "idle", "seq": 1, "event": "Stop", "stand_s": 1800}})
    .to_string();
    std::fs::write(
        dir.join("agent.sh"),
        format!(
            "while [ ! -e {} ]; do sleep 0.02; done\n{} --send-report {} {}\nsleep 600\n",
            q(&gate),
            q(&fake_agent_bin::path()),
            q(&standing),
            q(&out.display().to_string())
        ),
    )
    .unwrap();
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("mailed.toml"),
        format!(
            "kind = \"mailed\"\ndisplay_name = \"M\"\nversion = \"1\"\nmin_engine = 33\n[process]\nlaunch = [\"sh\", {}]\n\
             [mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{{socket}}\"\n\
             [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{hooks_file}}\"]\n\
             [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\nmail = \"stop\"\n",
            serde_json::to_string(&dir.join("agent.sh").display().to_string()).unwrap()
        ),
    )
    .unwrap();
    let n = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-t6388".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: vec![repo],
        limits: NodeLimits::default(),
    })
    .unwrap();
    let mut c = Client::connect(n.socket().unwrap()).unwrap();
    let r = c
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "mailed".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(Ok_::AgentStart(s)) = r.result else {
        panic!("not started");
    };
    let agent = AgentId::new(&s.agent_id);
    n.supervisor
        .lock()
        .unwrap()
        .set_parent(&agent, &AgentId::new("parent-1"));

    send(&n, "sender-1", agent.as_str(), "one");
    let held = n.supervisor.lock().unwrap();
    let sent = Instant::now();
    std::fs::write(&gate, "").unwrap();
    std::thread::sleep(Duration::from_secs(3));
    drop(held);
    let (a, at) = answer(&out);
    let late = at.duration_since(sent);
    let kept = blocks_in_audit(&dir);
    drop(n);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        late > HOOK_BUDGET,
        "the hold did not outlast a plain report's budget: {late:?}"
    );
    assert_eq!(a["result"]["mail"]["say"], "block", "{a}");
    assert_eq!(kept, 1, "the block is counted");
}

/// t-6331 S4: while a `Stop` report stands by (Codex's blocking `Stop`: it reports `idle`, then stands), the agent stays `idle`, not
/// busy, and its reach is `waiting`; a direct message ends the stand with a block, and the reach is the word it had before.
#[test]
fn a_standing_run_is_idle_and_its_reach_waiting_until_the_stand_ends() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED
        || !agora_platform::PTY_SUPPORTED
        || !agora_platform::HOOK_COMMANDS_POSIX
    {
        eprintln!("skipped: no shell reporters on this system");
        return;
    }
    let dir: PathBuf = std::env::temp_dir().join(format!("hmreach-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(dir.join("data/policy"), "mesh.wake_terminal = any\n").unwrap();
    let gate = dir.join("go").display().to_string();
    let out = dir.join("answer");
    let standing = json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_state",
        "params": {"token": "@TOKEN@", "state": "idle", "seq": 1, "event": "Stop", "stand_s": 1800}})
    .to_string();
    std::fs::write(
        dir.join("agent.sh"),
        format!(
            "while [ ! -e {} ]; do sleep 0.02; done\n{} --send-report {} {}\nsleep 600\n",
            q(&gate),
            q(&fake_agent_bin::path()),
            q(&standing),
            q(&out.display().to_string())
        ),
    )
    .unwrap();
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("mailed.toml"),
        format!(
            "kind = \"mailed\"\ndisplay_name = \"M\"\nversion = \"1\"\nmin_engine = 33\n[process]\nlaunch = [\"sh\", {}]\n\
             [mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{{socket}}\"\n\
             [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{hooks_file}}\"]\n\
             [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\nmail = \"stop\"\n",
            serde_json::to_string(&dir.join("agent.sh").display().to_string()).unwrap()
        ),
    )
    .unwrap();
    let n = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-t6331".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: vec![repo],
        limits: NodeLimits::default(),
    })
    .unwrap();
    let mut c = Client::connect(n.socket().unwrap()).unwrap();
    let r = c
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "mailed".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(Ok_::AgentStart(s)) = r.result else {
        panic!("not started");
    };
    let agent = AgentId::new(&s.agent_id);
    n.supervisor
        .lock()
        .unwrap()
        .set_parent(&agent, &AgentId::new("parent-1"));
    let reach = || n.mesh.mesh().lock().unwrap().reach(&agent);
    let state = || {
        n.supervisor
            .lock()
            .unwrap()
            .list()
            .into_iter()
            .find(|v| v.id == agent)
            .map(|v| v.state)
    };
    let audit = || {
        std::fs::read_to_string(dir.join("data").join(agora_node::mesh_notice::AUDIT_FILE))
            .unwrap_or_default()
    };
    let before = reach();

    std::fs::write(&gate, "").unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while !audit().contains(" stand parked") {
        assert!(Instant::now() < end, "never parked: {}", audit());
        std::thread::sleep(Duration::from_millis(20));
    }
    // The park is audited just before the reach turns `waiting` (`stand_wait`): read the reach once it has, within a bound.
    let end = Instant::now() + Duration::from_secs(5);
    while reach() != agora_mesh::broker::REACH_WAITING && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    let (during, idle) = (reach(), state());
    send(&n, "sender-1", agent.as_str(), "one");
    let (a, _) = answer(&out);
    let end = Instant::now() + Duration::from_secs(3);
    while reach() == agora_mesh::broker::REACH_WAITING && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    let after = reach();
    drop(n);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(before, agora_mesh::broker::REACH_UNREAD);
    assert_eq!(during, agora_mesh::broker::REACH_WAITING, "while it stands");
    assert_eq!(
        idle,
        Some(agora_core::AgentState::Idle),
        "a standing run is not busy"
    );
    assert_eq!(a["result"]["mail"]["say"], "block", "{a}");
    assert_eq!(after, before, "the word it had before");
}

/// t-6520: Codex 0.177 shows "esc to interrupt" while its `Stop` hook stands, which its screen rules read as `working`. While the
/// stand is open that reading never replaces the hook's `idle`, however long it lasts; once the stand ended (here a person's keys:
/// the stop is allowed and the hook's `idle` stays), it does after `trust_ms`.
#[test]
fn a_screen_working_while_the_run_stands_is_no_turn_until_the_stand_ends() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED
        || !agora_platform::PTY_SUPPORTED
        || !agora_platform::HOOK_COMMANDS_POSIX
    {
        eprintln!("skipped: no shell reporters on this system");
        return;
    }
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "hmscreen-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(dir.join("data/policy"), "mesh.wake_terminal = any\n").unwrap();
    let gate = dir.join("go").display().to_string();
    let out = dir.join("answer");
    let standing = json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_state",
        "params": {"token": "@TOKEN@", "state": "idle", "seq": 1, "event": "Stop", "stand_s": 1800}})
    .to_string();
    std::fs::write(
        dir.join("agent.sh"),
        format!(
            "while [ ! -e {} ]; do sleep 0.02; done\nprintf 'Working (2s - esc to interrupt)\\n'\n{} --send-report {} {}\nsleep 600\n",
            q(&gate),
            q(&fake_agent_bin::path()),
            q(&standing),
            q(&out.display().to_string())
        ),
    )
    .unwrap();
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("mailed.toml"),
        format!(
            "kind = \"mailed\"\ndisplay_name = \"M\"\nversion = \"1\"\nmin_engine = 33\n[process]\nlaunch = [\"sh\", {}]\n\
             [mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{{socket}}\"\n\
             [[rules]]\nid = \"busy\"\nstate = \"working\"\npriority = 800\nregion = \"bottom_non_empty_lines(12)\"\n\
             contains = \"esc to interrupt\"\n\
             [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{hooks_file}}\"]\ntrust_ms = 1000\n\
             [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\nmail = \"stop\"\n",
            serde_json::to_string(&dir.join("agent.sh").display().to_string()).unwrap()
        ),
    )
    .unwrap();
    let n = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-t6520".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: vec![repo],
        limits: NodeLimits::default(),
    })
    .unwrap();
    let mut c = Client::connect(n.socket().unwrap()).unwrap();
    let r = c
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "mailed".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(Ok_::AgentStart(s)) = r.result else {
        panic!("not started");
    };
    let agent = AgentId::new(&s.agent_id);
    n.supervisor
        .lock()
        .unwrap()
        .set_parent(&agent, &AgentId::new("parent-1"));
    let state = || {
        n.supervisor
            .lock()
            .unwrap()
            .list()
            .into_iter()
            .find(|v| v.id == agent)
            .map(|v| v.state)
    };
    let audit = || {
        std::fs::read_to_string(dir.join("data").join(agora_node::mesh_notice::AUDIT_FILE))
            .unwrap_or_default()
    };

    std::fs::write(&gate, "").unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while !audit().contains(" stand parked") {
        assert!(Instant::now() < end, "never parked: {}", audit());
        std::thread::sleep(Duration::from_millis(20));
    }
    // Three times the kind's trust_ms, with the screen reading `working` all along.
    let mut during = Vec::new();
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        during.push(state());
        std::thread::sleep(Duration::from_millis(100));
    }
    n.mesh.person_input(&agent);
    let _ = answer(&out);
    let ended = audit();
    let end = Instant::now() + Duration::from_secs(15);
    while state() != Some(agora_core::AgentState::Working) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    let after = state();
    drop(n);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        during
            .iter()
            .all(|s| *s == Some(agora_core::AgentState::Idle)),
        "the stand's screen made it busy: {during:?}"
    );
    assert!(ended.contains(" stand ended=person"), "{ended}");
    assert_eq!(
        after,
        Some(agora_core::AgentState::Working),
        "after the stand the screen speaks again"
    );
}
