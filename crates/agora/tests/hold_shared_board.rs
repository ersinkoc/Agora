//! F519067 (t-16245): a dispatched task's prompt waiting behind a kept chat agent's turn on a hub's shared board when its node restarts.
//!
//! Lives in its own test program (not `hub_dial.rs`) because on Windows a holder started under `cargo test` needs this whole process in
//! the supervisor's kill-on-close job first (`holder_here`, as in `hold_node.rs` / `hold_node_pipes.rs`), which the other tests in
//! `hub_dial.rs` must not run in (see `hub_dial.rs`, and round 45 on WHITE: `the adapter ended with its node`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_core::{AgentId, AgentState};
use agora_hub::ca::{new_device_request, Ca};
use agora_hub::enroll::{Enrollment, Lockout};
use agora_hub::hub::Hub;
use agora_hub::server::{self, ClientAuth, ServerState};
use agora_hub::store::SqliteStore;
use agora_hub::tls;
use agora_node::control::Client;
use agora_node::holder::HolderSetup;
use agora_node::uplink_client::{spawn, HubLink, MeshOut};
use agora_protocol::handshake::Support;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

struct NoClients;

impl ClientAuth for NoClients {
    fn check(&self, t: &str) -> bool {
        t == "client-token"
    }
}

fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether these tests run here: only where the build has the holder (`HOLDER_BUILT`). On Windows this process then joins the
/// supervisor's kill-on-close job that lets a process leave it, as a node under `agora supervise node` is (see `hold_node.rs`).
fn holder_here() -> bool {
    static JOINED: std::sync::Once = std::sync::Once::new();
    JOINED.call_once(|| {
        if cfg!(windows) && agora_platform::HOLDER_BUILT {
            let mut c = Command::new(AGORA);
            c.arg("--version")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let mut b = agora_platform::spawn_bound(&mut c).expect("start bound");
            let _ = b.child.wait();
        } else if cfg!(unix) {
            let _ = Command::new(AGORA)
                .arg("--version")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    });
    agora_platform::HOLDER_BUILT
        && agora_platform::LOCAL_SOCKETS_SUPPORTED
        && agora_platform::PTY_SUPPORTED
}

fn wait(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

struct HolderCleanup(PathBuf);

impl Drop for HolderCleanup {
    fn drop(&mut self) {
        if let Ok(pid_file) = std::fs::read_to_string(self.0.join("run/hold.pid")) {
            let mut fields = pid_file.split_whitespace();
            let pid = fields.next().and_then(|s| s.parse::<u32>().ok());
            let started = fields.next().and_then(|s| s.parse::<u64>().ok());
            if let (Some(pid), Some(started)) = (pid, started) {
                if agora_platform::process_start_time(pid) == Some(started) {
                    let _ = agora_platform::terminate_process(pid);
                }
            }
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Hubside {
    rt: tokio::runtime::Runtime,
    state: Arc<ServerState>,
    ca_pem: String,
    cert_pem: String,
    key_pem: String,
    acceptor: tokio_rustls::TlsAcceptor,
}

fn hubside(node_id: &str) -> Hubside {
    let store = SqliteStore::open_in_memory().unwrap();
    let ca = Ca::generate("hub ca").unwrap();
    let (server_cert, server_key) = ca.issue_server(&["localhost".to_string()]).unwrap();
    let acceptor = tls::acceptor_with(&server_cert, &server_key, ca.cert_pem(), true).unwrap();
    let mut enrollment = Enrollment::new(&store);
    let code = enrollment.create_code(server::now_ms()).unwrap();
    let (key_pem, csr) = new_device_request().unwrap();
    let issued = enrollment
        .redeem(&ca, &code, node_id, &csr, server::now_ms())
        .unwrap();
    let ca_pem = ca.cert_pem().to_string();
    let state = Arc::new(ServerState {
        hub: Arc::new(Hub::open(store).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![
                "terminal.raw".into(),
                agora_protocol::handshake::TERMINAL_REPAINT_V1.into(),
                "workspace.directory".into(),
                "directory.list".into(),
                agora_protocol::handshake::TASK_HANDOFF_V1.into(),
                agora_protocol::handshake::TASK_ACCEPTANCE_NOTICE_V1.into(),
                agora_protocol::handshake::MESH_REACH_V1.into(),
                "agent.launch_settings".into(),
                "agent.accounts".into(),
                agora_protocol::handshake::DEFAULT_LOGIN_V1.into(),
                agora_hub::server::HUB_RECORD_CAPABILITY.into(),
                "agent.cancel_turn".into(),
                "agent.set_config".into(),
                agora_node::transcript::HISTORY_CAPABILITY.into(),
                "agent.forget.local".into(),
                agora_protocol::handshake::FLEET_STATUS_V1.into(),
                agora_protocol::handshake::BOARD_TAKE_NEXT_V1.into(),
                agora_protocol::handshake::MESH_SPAWN_REMOTE.into(),
                agora_protocol::handshake::SHARE_ITEMS.into(),
                "task.dispatch".into(),
                agora_protocol::handshake::TASK_DISPATCH_REF_V1.into(),
                agora_protocol::handshake::TASK_DISPATCH_LOCAL_WRITER_V1.into(),
                agora_protocol::handshake::BOARD_LOCAL_REVIEW_V1.into(),
                agora_protocol::handshake::BOARD_JOIN_V2.into(),
            ],
            required: vec![],
        },
        ca: Some(ca),
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(NoClients),
        assets: None,
        sessions: None,
    });
    Hubside {
        rt: tokio::runtime::Runtime::new().unwrap(),
        state,
        ca_pem,
        cert_pem: issued.cert_pem,
        key_pem,
        acceptor,
    }
}

impl Hubside {
    fn listen(&self, addr: &str) -> SocketAddr {
        let end = Instant::now() + Duration::from_secs(10);
        let l = loop {
            match self.rt.block_on(tokio::net::TcpListener::bind(addr)) {
                Ok(l) => break l,
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => panic!("listen on {addr}: {e}"),
            }
        };
        let bound = l.local_addr().unwrap();
        self.rt.spawn(server::run(
            l,
            Arc::clone(&self.state),
            Some(self.acceptor.clone()),
        ));
        bound
    }

    fn link(&self, addr: SocketAddr) -> HubLink {
        HubLink {
            shared: None,
            mesh_out: None,
            url: format!("wss://localhost:{}", addr.port()),
            ca_pem: self.ca_pem.clone(),
            cert_pem: self.cert_pem.clone(),
            key_pem: self.key_pem.clone(),
            commands: None,
            grants: None,
            mesh: None,
            devices: None,
            state_dir: None,
            certs: None,
            spawner: None,
            holder_confined: None,
        }
    }
}

#[test]
fn a_dispatched_task_queued_behind_a_kept_agents_turn_over_its_nodes_restart_on_a_shared_board() {
    if !holder_here() {
        return;
    }
    let _serial = serial();

    let hub = hubside("alpha");
    let addr = hub.listen("127.0.0.1:0");
    let root = std::env::temp_dir().join(format!("agora-hsb-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let _cleanup = HolderCleanup(root.clone());

    let data = root.join("data");
    let manifests = root.join("manifests");
    let folder = root.join("work");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    fake_agent_bin::hide_installed_host(&root, &manifests);

    let fake = fake_agent_bin::path_buf();
    let command = serde_json::to_string(&[
        fake.to_string_lossy().into_owned(),
        "--adapter".into(),
        "--relay-session".into(),
        "--turns".into(),
    ])
    .unwrap();
    std::fs::write(
        manifests.join("k.toml"),
        format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n"
        ),
    )
    .unwrap();
    agora_platform::ensure_private_dir(&root.join("run")).unwrap();
    let me = std::process::id();
    let started_at = agora_platform::process_start_time(me).unwrap();
    std::fs::write(
        root.join("run/node.lock"),
        format!("{me} {started_at} test\n"),
    )
    .unwrap();

    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "alpha".into(),
        socket: root.join("c.sock"),
        data_dir: data,
        worktree_root: root.join("wt"),
        manifests_dir: manifests,
        projects: vec![],
        limits: Default::default(),
    };
    let holder = || HolderSetup {
        home: root.clone(),
        exe: AGORA.into(),
    };
    let linked = |node: &agora_node::daemon::Node| {
        let out = MeshOut::new();
        node.mesh.set_remote(out.clone());
        let mut link = hub.link(addr);
        link.commands = Some(cfg.socket.clone());
        link.mesh_out = Some(out);
        link.mesh = Some(Arc::clone(&node.mesh));
        spawn(Arc::clone(&node.events), link).unwrap()
    };
    let control = |node: &agora_node::daemon::Node, cmd: Cmd| {
        Client::connect(node.socket().unwrap())
            .expect("control")
            .call(cmd)
            .unwrap()
    };
    let tool = |socket: &std::path::Path, name: &str, args: serde_json::Value| {
        use std::io::{BufRead, Write};
        let stream = agora_platform::local_connect(socket).expect("mesh relay socket");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut out = stream.try_clone().unwrap();
        let mut lines = std::io::BufReader::new(stream).lines();
        let mut ask = |msg: serde_json::Value| -> serde_json::Value {
            writeln!(out, "{msg}").unwrap();
            out.flush().unwrap();
            if msg.get("id").is_none() {
                return serde_json::Value::Null;
            }
            let line = lines.next().expect("reply").expect("read reply");
            serde_json::from_str(&line).expect("json reply")
        };
        let _ = ask(
            serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}),
        );
        let _ = ask(serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        let answer = ask(
            serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":name,"arguments":args}}),
        );
        let result = &answer["result"];
        assert_ne!(result["isError"], true, "{name}: {answer}");
        let text = result["content"][0]["text"].as_str().unwrap_or("null");
        serde_json::from_str::<serde_json::Value>(text)
            .unwrap_or_else(|_| serde_json::Value::String(text.to_string()))
    };
    let node_online = || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("alpha")
            .is_some_and(|x| x.online)
    };

    let node = agora_node::daemon::Node::start_with_holder(&cfg, Some(holder())).unwrap();
    let up = linked(&node);
    wait("the node to be online", node_online);

    let info = match control(
        &node,
        Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: folder.to_string_lossy().into_owned(),
            create_project_id: false,
            authorization: None,
        }),
    )
    .unwrap()
    .result
    {
        Some(Ok_::DirectoryInfo(i)) => i,
        other => panic!("{other:?}"),
    };
    let id = match control(
        &node,
        Cmd::AgentLaunch(v1::AgentLaunch {
            path: info.path.clone(),
            project_id: info.project_id.clone(),
            kind: "k".into(),
            ..Default::default()
        }),
    )
    .unwrap()
    .result
    {
        Some(Ok_::AgentLaunch(r)) => r.agent_id,
        other => panic!("{other:?}"),
    };
    let agent_id = AgentId::new(id.clone());
    let project = info.project_id;
    let socket = root.join("r").join(format!("{id}.sock"));
    wait("the agent socket", || socket.exists());
    wait("the agent to be idle", || {
        node.supervisor
            .lock()
            .unwrap()
            .list()
            .iter()
            .any(|v| v.id == agent_id && v.state == AgentState::Idle)
    });

    let created = tool(
        &socket,
        "task_create",
        serde_json::json!({"title": "kept shared task", "detail": "small"}),
    );
    let task = created["task_id"].as_str().expect("a task id").to_string();
    let hub_card = || -> String {
        let (view, _) = hub.state.hub.view();
        view.tasks
            .get(&format!("{project}/{task}"))
            .map(|t| {
                let status = if t.done {
                    "done"
                } else if t.owner.is_empty() {
                    "open"
                } else {
                    "claimed"
                };
                let owner = if t.owner.is_empty() { "-" } else { &t.owner };
                format!("{status} {owner}")
            })
            .unwrap_or_else(|| "not on hub".into())
    };
    wait("the shared task on the hub", || hub_card() == "open -");

    let said = |node: &agora_node::daemon::Node, needle: &str| {
        node.chat
            .snapshot(&agent_id)
            .iter()
            .any(|e| e.text.contains(needle))
    };
    assert!(control(
        &node,
        Cmd::AgentPrompt(v1::AgentPrompt {
            attachment_ids: Vec::new(),
            agent_id: id.clone(),
            text: "hold:busy".into(),
        })
    )
    .is_ok());
    wait("the turn to run", || said(&node, "busy"));

    let dispatched = control(
        &node,
        Cmd::TaskDispatch(v1::TaskDispatch {
            leader_transfer: None,
            flow_give: None,
            leader_give: None,
            replace_claim_revision: 0,
            local_board_node_id: String::new(),
            project_id: project.clone(),
            task_id: task.clone(),
            agent_id: id.clone(),
            by_user: "u-test".into(),
            dispatch_ref: Vec::new(),
        }),
    );
    assert!(dispatched.is_ok(), "dispatch failed: {dispatched:?}");
    wait("the shared task claimed on the hub", || {
        hub_card().starts_with("claimed ")
    });
    let before = hub_card();

    let pid = node
        .supervisor
        .lock()
        .unwrap()
        .agent_pids()
        .into_iter()
        .find(|(a, _)| a == &agent_id)
        .map(|(_, p)| p)
        .expect("adapter pid");
    drop(up);
    drop(node);
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        agora_platform::process_start_time(pid).is_some(),
        "the adapter ended with its node"
    );

    let node = agora_node::daemon::Node::start_with_holder(&cfg, Some(holder())).unwrap();
    let _up = linked(&node);
    wait("the node back online", node_online);
    assert!(
        node.supervisor
            .lock()
            .unwrap()
            .list()
            .iter()
            .any(|v| v.id == agent_id && v.running),
        "the agent was not taken up again"
    );

    std::fs::write(folder.join("go.txt"), "go").unwrap();
    wait("the agent to be idle again", || {
        node.supervisor
            .lock()
            .unwrap()
            .list()
            .iter()
            .any(|v| v.id == agent_id && v.state == AgentState::Idle)
    });
    wait("the drop notice", || {
        node.chat
            .snapshot(&agent_id)
            .iter()
            .any(|e| e.code == "adapter.queue_dropped")
    });
    // Give time for any late release or late dispatch prompt.
    std::thread::sleep(Duration::from_millis(2000));

    let entries = node.chat.snapshot(&agent_id);
    let sent = entries.iter().any(|e| {
        e.role == v1::ChatRole::Agent as i32
            && e.code.is_empty()
            && e.text.starts_with(agora_mesh::dispatch::PROMPT_FIRST_LINE)
    });
    let notices: Vec<(String, usize)> = entries
        .iter()
        .filter(|e| e.code == "adapter.queue_dropped")
        .map(|e| {
            (
                e.params.get("entries").cloned().unwrap_or_default(),
                e.text.len(),
            )
        })
        .collect();
    let after = hub_card();
    assert_eq!(
        after, "open -",
        "card did not return to open on the hub (before={before}, after={after}, sent={sent}, notices={notices:?})"
    );
    assert!(
        !sent,
        "task prompt was sent after restart (before={before}, after={after}, notices={notices:?})"
    );
    assert!(
        !notices.is_empty() && notices.iter().all(|(_, words)| *words == 0),
        "drop notice missing or kept words (before={before}, after={after}, sent={sent}, notices={notices:?})"
    );
}
