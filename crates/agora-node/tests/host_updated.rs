//! t-12549: a tool that updates itself while the node runs. The first start after its program file changed is in host mode when the
//! new program is a host, though the node learns that only by asking it. The tool is a copy of the fake agent.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::supervisor::{NodeLimits, StartRequest};
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};

/// Install another build at the same path. A copy keeps the executable intact on
/// every OS. Give each build a distinct modification time even on a coarse clock.
fn build(tool: &Path, n: u64, delay_ms: u64) {
    let _ = std::fs::remove_file(tool.with_extension("probe-done"));
    let new = tool.with_extension("new");
    std::fs::copy(fake_agent_bin::path_buf(), &new).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&new)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + n * 2))
        .unwrap();
    std::fs::write(tool.with_extension("delay-ms"), delay_ms.to_string()).unwrap();
    // Windows keeps a running image open. Give it its own name before the replacement.
    if n > 1 {
        std::fs::rename(tool, tool.with_extension(format!("old-{n}"))).unwrap();
    }
    std::fs::rename(new, tool).unwrap();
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
    let tool = dir.join(format!("tool{}", std::env::consts::EXE_SUFFIX));
    build(&tool, 1, 0);
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("hosted.toml"),
        format!(
            "kind = \"hosted\"\ndisplay_name = \"H\"\nversion = \"1\"\nmin_engine = 42\n[process]\nlaunch = ['{}', '--probe-directory', 'screen.json']\n\
             [mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{{socket}}\"\n\
             [host]\nargs = [\"--from-agora\"]\nprobe = [\"--probe-by-build\"]\n\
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
    build(&tool, 2, 700);
    let id = start(in_project());
    assert_eq!(protocol(&id), Some(2), "the first start after an update");
    build(&tool, 3, 700);
    let id = start(Cmd::AgentLaunch(v1::AgentLaunch {
        path: folder.path.clone(),
        project_id: folder.project_id.clone(),
        kind: "hosted".into(),
        ..Default::default()
    }));
    assert_eq!(protocol(&id), Some(2), "the first launch after an update");

    // A build that takes longer than a start waits: the start goes on as a screen run, and the next one finds the answer.
    let project = agora_node::git::discover_checkout(&repo).unwrap().project;
    let ask = n.supervisor.lock().unwrap().host_ask("hosted").unwrap();
    build(&tool, 4, 8_000);
    // Measure the host wait itself, before Git worktree creation and process/terminal startup. The eight-second upper bound stays.
    let asked = Instant::now();
    ask.ready();
    let waited = asked.elapsed();
    assert!(waited < Duration::from_secs(8), "waited {waited:?}");
    assert!(
        waited >= Duration::from_millis(4900),
        "the pending probe was not waited for: {waited:?}"
    );
    // Bypass a second control-layer host wait. The known directory needs no Git worktree, so its plan sees the still-pending probe;
    // process startup afterward is preparation and cannot make the measured host wait look too long.
    let id = n
        .supervisor
        .lock()
        .unwrap()
        .start_in_directory(
            &StartRequest {
                kind: "hosted".into(),
                checkout: folder.path.clone().into(),
                worktree_root: dir.join("worktrees"),
                name: "prepared-slow".into(),
                base: None,
            },
            project,
            Instant::now(),
        )
        .unwrap();
    assert_eq!(protocol(id.as_str()), None);
    // A real completion record replaces sleeping to an assumed process-start time. This is setup patience, not the host wait bound.
    let prepared = Instant::now() + Duration::from_secs(30);
    while std::fs::read_to_string(tool.with_extension("probe-done"))
        .ok()
        .as_deref()
        != Some("8000")
    {
        assert!(
            Instant::now() < prepared,
            "the slow fixture probe did not finish"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    ask.ready(); // the record follows the JSON write; wait for its cache put-back if EOF has not been consumed yet.
    let id = start(in_project());
    assert_eq!(protocol(&id), Some(2), "once the slow build has answered");
    drop(n);
    let _ = std::fs::remove_dir_all(&dir);
}
