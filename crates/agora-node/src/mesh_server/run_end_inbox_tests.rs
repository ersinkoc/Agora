//! t-15860: the durable inbox of a run that ends is dealt with before its agent leaves the mesh, on both roads. [`MeshServer::unregister`]
//! leaves the run bound in the store, so the one that ends the run has to come first: the live node unbinds it (the supervisor's run
//! hook), and the stopping node writes it (the server's `Drop`). Left first, the store holds a run whose agent the broker no longer knows:
//! its read mark stays that of the writer's last pass, and what was read after it is shown once more at the next start.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use crate::control::Client;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};

const LONG: Duration = Duration::from_secs(60);
/// How long an agent whose run's end stands at the store is seen to stay on the mesh. Many of the supervision loop's rounds: an agent
/// that does not wait for the store has left within one.
const STAYS: Duration = Duration::from_secs(2);

fn wait(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + LONG;
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn info(id: &str, project: &str) -> AgentInfo {
    AgentInfo {
        id: AgentId::new(id),
        kind: "fixture".into(),
        node: "n".into(),
        project: project.into(),
        label: id.into(),
        worktree: String::new(),
        state: "idle".into(),
    }
}

/// The live node: a run that ends by itself and one a person stops. The test holds the store's lock while the run ends. The end waits
/// there with its agent still on the mesh; an agent that left first would be gone by then.
#[test]
fn a_live_node_unbinds_a_runs_inbox_before_its_agent_leaves_the_mesh() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("agora-run-end-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (manifests, folder) = (dir.join("manifests"), dir.join("repo"));
    for d in [&manifests, &folder, &dir.join("data")] {
        std::fs::create_dir_all(d).unwrap();
    }
    // An ended agent is not kept for its mail here: it leaves for good.
    std::fs::write(dir.join("data/policy"), "mesh.wake_resume = off\n").unwrap();
    std::fs::write(
        folder.join(crate::directory::METADATA),
        r#"{"project_id":"06ab78a2-d589-4494-8a79-4d505677ef3d"}"#,
    )
    .unwrap();
    let finish = dir.join("finish");
    let script = dir.join("script.toml");
    std::fs::write(
        &script,
        format!(
            "[[frame]]\ntext = \"here\"\nwait_file = {:?}\n",
            finish.to_string_lossy()
        ),
    )
    .unwrap();
    std::fs::write(
        manifests.join("once.toml"),
        format!(
            "kind = \"once\"\ndisplay_name = \"O\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [{:?}, \"--script\", {:?}]\n[mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{{socket}}\"\n",
            crate::supervisor::fake_agent_bin::path(),
            script.to_string_lossy(),
        ),
    )
    .unwrap();
    let cfg = crate::daemon::NodeConfig {
        resume_all: false,
        node_id: "n".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: crate::supervisor::fake_agent_bin::guarded_manifests(manifests),
        projects: vec![],
        limits: Default::default(),
    };
    let node = crate::daemon::Node::start(&cfg).unwrap();
    let call = |c: Cmd| {
        let answer = Client::connect(&cfg.socket).unwrap().call(c);
        answer.unwrap().unwrap().result
    };
    for stopped in [true, false] {
        let Some(Ok_::DirectoryInfo(at)) = call(Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: folder.to_string_lossy().into_owned(),
            ..Default::default()
        })) else {
            panic!("the folder must be usable");
        };
        let Some(Ok_::AgentLaunch(started)) = call(Cmd::AgentLaunch(v1::AgentLaunch {
            path: at.path,
            project_id: at.project_id,
            kind: "once".into(),
            ..Default::default()
        })) else {
            panic!("the agent must start");
        };
        let id = AgentId::new(started.agent_id);
        wait("the agent on the mesh", || node.mesh.is_registered(&id));
        let bound = |store: &Option<crate::inbox_store::InboxStore>| {
            store.as_ref().is_some_and(|s| s.is_bound_for_test(&id))
        };
        wait("its run bound", || {
            bound(&node.mesh.inbox_store.lock().unwrap())
        });

        let store = node.mesh.inbox_store.lock().unwrap();
        let stop = std::thread::scope(|s| {
            let stop = stopped.then(|| {
                s.spawn(|| {
                    call(Cmd::AgentStop(v1::AgentStop {
                        agent_id: id.as_str().into(),
                        ..Default::default()
                    }))
                })
            });
            if !stopped {
                std::fs::write(&finish, b"").unwrap();
            }
            let end = Instant::now() + STAYS;
            while Instant::now() < end {
                assert!(
                    node.mesh.is_registered(&id),
                    "stopped {stopped}: the agent left the mesh with its run's inbox still bound"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(bound(&store), "nobody else takes the store's lock");
            drop(store);
            stop.map(|t| t.join().unwrap())
        });
        assert_eq!(stop.is_some(), stopped);
        wait("the agent gone from the mesh", || {
            !node.mesh.is_registered(&id)
        });
        assert!(!bound(&node.mesh.inbox_store.lock().unwrap()));
    }
    drop(node);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The stopping node: what an agent read since the writer's last pass is on disk when the next node takes the agent up. Its run is still
/// going in the holder, so nothing unbinds it.
#[test]
fn a_stopping_node_writes_the_read_mark_before_its_agents_leave_the_mesh() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("agora-stop-mark-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let data = dir.join("data");
    let (a, b, run) = (AgentId::new("a1"), AgentId::new("b1"), [7u8; 16]);
    let start = || {
        let server = MeshServer::new(&dir.join("m"), Limits::default()).unwrap();
        server.open_inboxes(&data).unwrap();
        server.bind_handoff_run(&a, "p", Some(run));
        server.register(info("a1", "p")).unwrap();
        server.register(info("b1", "p")).unwrap();
        server
    };
    let unread = |server: &MeshServer| {
        let mesh = server.mesh.lock().unwrap();
        let mark = mesh.read_mark(&a).unwrap_or(0);
        let left = mesh.ordinary_after(&a, mark);
        left.into_iter()
            .filter(|m| m.kind == "message")
            .map(|m| m.body)
            .collect::<Vec<_>>()
    };
    let server = start();
    for body in ["one", "two"] {
        let mut mesh = server.mesh.lock().unwrap();
        mesh.send_message(&b, "a1", body, &[], None, now_ms())
            .unwrap();
    }
    server.flush_inboxes();
    assert_eq!(unread(&server), ["one", "two"]);
    {
        // The writer's own pass needs the store: it makes none between the reading and the stop.
        let store = Arc::clone(&server.inbox_store);
        let held = store.lock().unwrap();
        let mut mesh = server.mesh.lock().unwrap();
        let last = mesh.inbox(&a, None, 50).unwrap().pop().unwrap();
        assert_eq!(last.body, "two");
        mesh.mark_read_upto(&a, last.id[2..].parse().unwrap());
        drop(mesh);
        server.stop.store(true, Ordering::Release);
        drop(held);
    }
    drop(server);
    let server = start();
    assert_eq!(
        unread(&server),
        Vec::<String>::new(),
        "read before the stop"
    );
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}
