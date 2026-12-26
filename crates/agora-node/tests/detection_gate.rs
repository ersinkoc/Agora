//! ADR-0117 decision 1: the two fake agents show identical frames. Advance the supervisor clock
//! only after both terminals show each frame, so a busy runner cannot hide a glimpse from the control.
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
    let mut script = String::new();
    let mut frames = Vec::new();
    for i in 0..16 {
        let marker = root.join(format!("frame-{i}"));
        let text = if i % 2 == 0 {
            "FLICKER-WORKING"
        } else {
            "FLICKER-BOX"
        };
        let duration = if i == 15 {
            3500
        } else if i % 2 == 0 {
            400
        } else {
            350
        };
        let path = serde_json::to_string(&marker).unwrap();
        script.push_str(&format!(
            "[[frame]]\nwait_file = {path}\ntext = \"{text}\"\n"
        ));
        frames.push((marker, text, duration));
    }
    script.push_str("delay_ms = 120000\n");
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
        manifests_dir: fake_agent_bin::guarded_manifests(root.join("manifests")),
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
    node.hold_supervision(true);
    let ids = [
        agora_core::AgentId::new(&gated),
        agora_core::AgentId::new(&raw),
    ];
    let until = Instant::now() + Duration::from_secs(30);
    // The agents may have waited on a blank screen. Start past the pacer's two-second ceiling.
    let mut now = Instant::now() + Duration::from_secs(3);
    for (marker, text, duration) in frames {
        // The fake agent clears before each frame (Frame::clear defaults to true). Adjacent
        // frames differ, so an earlier copy of this marker cannot satisfy the next wait.
        std::fs::write(marker, b"go").unwrap();
        loop {
            let sup = node.supervisor.lock().unwrap();
            let ready = ids.iter().all(|id| {
                sup.terminal(id)
                    .unwrap()
                    .inspect(|t| t.bottom_non_empty_lines(3).join("\n").contains(text))
            });
            drop(sup);
            if ready {
                break;
            }
            assert!(Instant::now() < until, "both terminals must show {text}");
            std::thread::sleep(Duration::from_millis(10));
        }
        // Seven 350 ms boxes between 400 ms working frames. The last box stays for the
        // longest backed-off poll plus the 600 ms confirmation. No wall-clock sleep models a frame.
        for _ in (0..duration).step_by(50) {
            let (events, views) = {
                let mut sup = node.supervisor.lock().unwrap();
                (sup.tick(now), sup.list())
            };
            node.events.supervisor_events(&events, &views);
            now += Duration::from_millis(50);
        }
    }
    let idle = v1::AgentState::Idle as i32;
    let g = states(&node, &gated);
    let r = states(&node, &raw);
    assert_eq!(g.iter().filter(|s| **s == idle).count(), 1, "gated: {g:?}");
    assert_eq!(g.last(), Some(&idle), "gated: {g:?}");
    // Each raw transition resets the visible poll to 100 ms. At most three unchanged polls
    // fit before the next transition, short of the four that would double the interval.
    assert_eq!(r.iter().filter(|s| **s == idle).count(), 8, "raw: {r:?}");
    drop(c);
    drop(node);
    let _ = std::fs::remove_dir_all(&root);
}

/// ADR-0117 decision 1: a stable terminal backs off to 2 s, but a pending move to idle is checked at
/// the 100 ms floor. Drive the clock after the fake agent is released to show its box: leaving the
/// back-off in place would miss the 600 ms confirmation within this test's 1000 ms window.
#[test]
fn a_backed_off_terminal_is_checked_at_the_floor_while_its_idle_waits() {
    use agora_core::{AgentState, NodeId};
    use agora_node::supervisor::{RestartPolicy, StartRequest, Supervisor, SupervisorConfig};
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    private_home::init();
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("gate-backed-off-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let repo = root.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init",
        ][..],
    ] {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }
    let script = root.join("backed-off.toml");
    let show_box = root.join("show-box");
    let wait_file = serde_json::to_string(&show_box.to_string_lossy()).unwrap();
    std::fs::write(
        &script,
        format!("[[frame]]\ntext = \"GATE-WORKING\"\n[[frame]]\nwait_file = {wait_file}\ntext = \"GATE-BOX\"\ndelay_ms = 120000\n"),
    )
    .unwrap();
    let launch = serde_json::to_string(&vec![
        fake(),
        "--script".into(),
        script.to_string_lossy().into_owned(),
    ])
    .unwrap();
    let manifest = agora_adapters::Manifest::parse(&format!(
        "kind = \"gated\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n\
         [detection]\nidle_confirm_ms = 600\n\
         [[rules]]\nid = \"working\"\nstate = \"working\"\npriority = 800\nregion = \"bottom_non_empty_lines(3)\"\ncontains = \"GATE-WORKING\"\n\
         [[rules]]\nid = \"idle\"\nstate = \"idle\"\npriority = 100\nregion = \"bottom_non_empty_lines(3)\"\ncontains = \"GATE-BOX\"\n"
    ))
    .unwrap();
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("n"),
        restart: RestartPolicy::default(),
        terminal: agora_node::terminal::TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    sup.register(manifest);
    let id = sup
        .start(
            &StartRequest {
                kind: "gated".into(),
                checkout: repo.clone(),
                worktree_root: root.join("worktrees"),
                name: "a".into(),
                base: None,
            },
            Instant::now(),
        )
        .unwrap();
    let state = |sup: &Supervisor| sup.list().into_iter().find(|a| a.id == id).map(|a| a.state);
    // Working on the real clock; the next frame waits for our file, not a scheduling-sensitive delay.
    let until = Instant::now() + Duration::from_secs(20);
    while state(&sup) != Some(AgentState::Working) {
        assert!(Instant::now() < until, "never working: {:?}", state(&sup));
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(20));
    }
    // Back off while the screen is held at working, then let the fake show the idle box.
    let stable_start = Instant::now();
    for step in 0..=20u64 {
        sup.tick(stable_start + Duration::from_secs(step * 2));
    }
    assert_eq!(sup.detection_interval(&id), Some(Duration::from_secs(2)));
    std::fs::write(&show_box, "go").unwrap();
    // Read the box without ticking: the pending idle change starts at t0 below.
    let screen = |sup: &Supervisor| {
        sup.terminal(&id)
            .unwrap()
            .inspect(|t| t.bottom_non_empty_lines(3).join("\n"))
    };
    while !screen(&sup).contains("GATE-BOX") {
        assert!(Instant::now() < until, "never the box: {}", screen(&sup));
        std::thread::sleep(Duration::from_millis(20));
    }
    // The last stable tick was at 40 s, with the next check due at 42 s.
    let t0 = stable_start + Duration::from_secs(42);
    let mut idle_at = None;
    for step in 0..=20u64 {
        sup.tick(t0 + Duration::from_millis(step * 50));
        if state(&sup) == Some(AgentState::Idle) {
            idle_at = Some(step * 50);
            break;
        }
    }
    let idle_at = idle_at.expect("never idle within 1000 ms of the clock");
    assert!(
        (600..=800).contains(&idle_at),
        "said idle {idle_at} ms after the box was first read: checked with the back-off, not the floor"
    );
    sup.stop(&id).unwrap();
    let _ = std::fs::remove_dir_all(&root);
}
