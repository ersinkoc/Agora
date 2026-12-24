//! t-12549: a tool that updates itself while the node runs. The first start after its program file changed is in host mode when the
//! new program is a host, though the node learns that only by asking it. The tool is a script; no WrongStack, account or token.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};

/// Puts the tool's next build in its place, as an updater does (a new file renamed over the old one). It answers the probe after
/// `slow` seconds; started as an agent it waits.
fn build(tool: &Path, n: u32, slow: &str) {
    let new = tool.with_extension("new");
    std::fs::write(
        &new,
        format!(
            "#!/bin/sh\n# build {n} {pad}\nif [ \"$1\" = \"--version\" ]; then sleep {slow}; \
             echo '{{\"hostProtocol\":{{\"version\":1,\"agoraVersions\":[1,2]}}}}'; exit 0; fi\nsleep 60\n",
            pad = "x".repeat(n as usize)
        ),
    )
    .unwrap();
    std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::rename(&new, tool).unwrap();
}

#[test]
fn the_first_start_after_the_tool_updated_itself_is_in_host_mode() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        eprintln!("skipped: no local sockets or terminals on this system");
        return;
    }
    let dir = std::env::temp_dir().join(format!("hostupd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["commit", "-q", "--allow-empty", "-m", "init"][..],
    ] {
        assert!(Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .status()
            .unwrap()
            .success());
    }
    let tool = dir.join("tool.sh");
    build(&tool, 1, "0");
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("hosted.toml"),
        format!(
            "kind = \"hosted\"\ndisplay_name = \"H\"\nversion = \"1\"\nmin_engine = 42\n[process]\nlaunch = ['{}']\n\
             [mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{{socket}}\"\n\
             [host]\nargs = [\"--from-agora\"]\nprobe = [\"--version\", \"--json\"]\n\
             version_path = \"hostProtocol.version\"\nversions_path = \"hostProtocol.agoraVersions\"\nmin = 1\n",
            tool.display()
        ),
    )
    .unwrap();
    let n = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-t12549".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: vec![repo.clone()],
        limits: NodeLimits::default(),
    })
    .unwrap();
    let mut c = Client::connect(n.socket().unwrap()).unwrap();
    let looked = c
        .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: repo.display().to_string(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(Ok_::DirectoryInfo(folder)) = looked.result else {
        panic!("{looked:?}");
    };
    let protocol = |id: &str| {
        n.supervisor
            .lock()
            .unwrap()
            .host_protocol(&AgentId::new(id))
    };
    let mut start = |cmd: Cmd| match c.call(cmd).unwrap().unwrap().result {
        Some(Ok_::AgentStart(s)) => s.agent_id,
        Some(Ok_::AgentLaunch(l)) => l.agent_id,
        other => panic!("not started: {other:?}"),
    };
    let in_project = || {
        Cmd::AgentStart(v1::AgentStart {
            kind: "hosted".into(),
            ..Default::default()
        })
    };
    let id = start(in_project());
    assert_eq!(protocol(&id), Some(2), "right after the node's start");

    // Updated under the running node: a start in the project, then one in a folder.
    build(&tool, 2, "0.7");
    let id = start(in_project());
    assert_eq!(protocol(&id), Some(2), "the first start after an update");
    build(&tool, 3, "0.7");
    let id = start(Cmd::AgentLaunch(v1::AgentLaunch {
        path: folder.path.clone(),
        project_id: folder.project_id.clone(),
        kind: "hosted".into(),
        ..Default::default()
    }));
    assert_eq!(protocol(&id), Some(2), "the first launch after an update");

    // A build that takes longer than a start waits: the start goes on as a screen run, and the next one finds the answer.
    build(&tool, 4, "8");
    let asked = Instant::now();
    let id = start(in_project());
    let waited = asked.elapsed();
    assert!(waited < Duration::from_secs(8), "waited {waited:?}");
    assert_eq!(protocol(&id), None);
    std::thread::sleep(Duration::from_secs(8).saturating_sub(asked.elapsed()));
    let id = start(in_project());
    assert_eq!(protocol(&id), Some(2), "once the slow build has answered");
    drop(n);
    let _ = std::fs::remove_dir_all(&dir);
}
