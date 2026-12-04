//! ADR-0117 decision 1: a real node and a scripted fake agent whose screen shows an empty input box for 350 ms between working lines
//! of 400 ms (longer than a check's worst gap on a busy machine). Under a kind with `idle_confirm_ms = 600` the agent is said idle once,
//! when the box stays; under the same kind without the gate each glimpse of the box reads as idle.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "private_home/mod.rs"]
mod private_home;
#[path = "short_socket/mod.rs"]
mod short_socket;
use agora_node::{
    control::Client,
    daemon::{Node, NodeConfig},
    supervisor::NodeLimits,
};
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

fn fake() -> String {
    fake_agent_bin::path()
}

/// The states the node said for `agent`, in order.
fn states(node: &Node, agent: &str) -> Vec<i32> {
    node.events
        .events_after(0)
        .into_iter()
        .filter_map(|ev| match ev.body {
            Some(v1::event::Body::AgentStateChanged(s)) if s.agent_id == agent => Some(s.state),
            _ => None,
        })
        .collect()
}

#[test]
fn a_flickering_screen_is_said_idle_once_under_the_gate() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    private_home::init();
    let root =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("gate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("manifests")).unwrap();
    std::fs::create_dir_all(root.join("data")).unwrap();
    // Seven glimpses of the box between working lines, then the box stays. A glimpse is 350 ms: well under the gate's 600 ms, and long
    // enough that the ungated control sees it on the node's 100 ms tick even where a loaded machine stretches the tick (macOS, near
    // 300 ms in a full workspace run; at 150 ms the control once missed all seven).
    let mut script = String::new();
    for _ in 0..7 {
        script.push_str("[[frame]]\ntext = \"FLICKER-WORKING\"\ndelay_ms = 400\n");
        script.push_str("[[frame]]\ntext = \"FLICKER-BOX\"\ndelay_ms = 350\n");
    }
    script.push_str("[[frame]]\ntext = \"FLICKER-WORKING\"\ndelay_ms = 400\n[[frame]]\ntext = \"FLICKER-BOX\"\ndelay_ms = 120000\n");
    std::fs::write(root.join("flicker.toml"), script).unwrap();
    let launch = serde_json::to_string(&vec![
        fake(),
        "--script".into(),
        root.join("flicker.toml").to_string_lossy().into_owned(),
    ])
    .unwrap();
    let rules = "[[rules]]\nid = \"working\"\nstate = \"working\"\npriority = 800\nregion = \"bottom_non_empty_lines(3)\"\ncontains = \"FLICKER-WORKING\"\n[[rules]]\nid = \"idle\"\nstate = \"idle\"\npriority = 100\nregion = \"bottom_non_empty_lines(3)\"\ncontains = \"FLICKER-BOX\"\n";
    for (kind, detection) in [
        ("gated", "[detection]\nidle_confirm_ms = 600\n"),
        ("raw", ""),
    ] {
        std::fs::write(
            root.join(format!("manifests/{kind}.toml")),
            format!("kind = \"{kind}\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n{detection}{rules}"),
        )
        .unwrap();
    }
    // The node's sockets in a folder short enough whatever the checkout's depth (its agents' mesh sockets go beside the control one).
    let sockets = short_socket::SocketDir::new(&root, "gate");
    let node = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "n".into(),
        socket: sockets.socket("n.sock"),
        data_dir: root.join("data"),
        worktree_root: root.join("worktrees"),
        manifests_dir: root.join("manifests"),
        projects: vec![],
        limits: NodeLimits::default(),
    })
    .unwrap();
    let mut c = Client::connect(node.socket().unwrap()).unwrap();
    let folder = root.join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let info = match c
        .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: folder.to_string_lossy().into_owned(),
            create_project_id: false,
            authorization: None,
        }))
        .unwrap()
        .unwrap()
        .result
    {
        Some(Ok_::DirectoryInfo(i)) => i,
        other => panic!("{other:?}"),
    };
    let mut start = |kind: &str| match c
        .call(Cmd::AgentLaunch(v1::AgentLaunch {
            path: info.path.clone(),
            project_id: info.project_id.clone(),
            kind: kind.into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    {
        Some(Ok_::AgentLaunch(r)) => r.agent_id,
        other => panic!("{other:?}"),
    };
    let gated = start("gated");
    let raw = start("raw");
    let idle = v1::AgentState::Idle as i32;
    // The script runs about 5.9 s; the gated agent is said idle only once the box stays (600 ms after it).
    let started = Instant::now();
    let until = started + Duration::from_secs(30);
    while states(&node, &gated).last() != Some(&idle) || started.elapsed() < Duration::from_secs(7)
    {
        assert!(
            Instant::now() < until,
            "never idle: {:?}",
            states(&node, &gated)
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(500));
    let g = states(&node, &gated);
    let r = states(&node, &raw);
    assert_eq!(g.iter().filter(|s| **s == idle).count(), 1, "gated: {g:?}");
    assert!(
        r.iter().filter(|s| **s == idle).count() > 1,
        "without the gate the flicker shows: {r:?}"
    );
    drop(c);
    drop(node);
    let _ = std::fs::remove_dir_all(&root);
}
