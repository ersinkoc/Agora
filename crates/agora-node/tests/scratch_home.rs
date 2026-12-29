//! t-17000: a test's node never looks into the person's real home. The shared support moves this process's home before the first node
//! starts (`fake_agent_bin::scratch_home`, called by `guarded_manifests`, which `scripts/check-test-agent-probes.sh` asks of every
//! file that starts a node); this holds what the node, its agent and git then see.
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
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Whether `dir` is a test's own: in the target folder, or in the system's temporary one.
fn own(dir: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let dir = real(dir);
    [
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")),
        std::env::temp_dir(),
    ]
    .iter()
    .any(|root| dir.starts_with(real(root)))
}

#[test]
fn a_test_node_and_what_it_starts_see_a_home_of_the_tests_own() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let root =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("homes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let folder = root.join("work");
    std::fs::create_dir_all(root.join("manifests")).unwrap();
    std::fs::create_dir_all(root.join("data")).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    let said = root.join("said");
    let launch = serde_json::to_string(&[
        fake_agent_bin::path(),
        "--write-env".into(),
        said.to_string_lossy().into_owned(),
        "HOME".into(),
        "USERPROFILE".into(),
    ])
    .unwrap();
    std::fs::write(
        root.join("manifests/probe.toml"),
        format!("kind = \"probe\"\ndisplay_name = \"P\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n"),
    )
    .unwrap();
    let sockets = short_socket::SocketDir::new(&root, "homes");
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

    let home = agora_node::usage_files::home_dir().expect("a home folder");
    assert!(own(&home), "the node looks in {home:?}");
    for name in ["XDG_CONFIG_HOME", "CODEX_HOME", "CLAUDE_CONFIG_DIR"] {
        let dir = std::env::var_os(name).map(PathBuf::from);
        assert!(dir.as_deref().is_none_or(own), "{name} is {dir:?}");
    }
    let global = std::process::Command::new("git")
        .args(["config", "--global", "--list"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&global.stdout), "");

    let mut c = Client::connect(node.socket().unwrap()).unwrap();
    let mut call = |cmd| c.call(cmd).unwrap().unwrap().result;
    let info = match call(Cmd::DirectoryInspect(v1::DirectoryInspect {
        path: folder.to_string_lossy().into_owned(),
        create_project_id: false,
        authorization: None,
    })) {
        Some(Ok_::DirectoryInfo(i)) => i,
        other => panic!("{other:?}"),
    };
    match call(Cmd::AgentLaunch(v1::AgentLaunch {
        path: info.path,
        project_id: info.project_id,
        kind: "probe".into(),
        ..Default::default()
    })) {
        Some(Ok_::AgentLaunch(_)) => {}
        other => panic!("{other:?}"),
    }
    let until = Instant::now() + Duration::from_secs(30);
    while !said.is_file() {
        assert!(Instant::now() < until, "the agent never said its home");
        std::thread::sleep(Duration::from_millis(20));
    }
    let text = std::fs::read_to_string(&said).unwrap();
    let homes: Vec<&str> = text.lines().collect();
    assert!(!homes.is_empty());
    for home in homes {
        assert!(own(Path::new(home)), "the agent's home is {home}");
    }
    drop(node);
    let _ = std::fs::remove_dir_all(&root);
}
