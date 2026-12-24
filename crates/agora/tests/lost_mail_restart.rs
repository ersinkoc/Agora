//! t-13886: the real path of a start that deletes an ended run's unread mail, shown with a sender on another machine. A real hub (mTLS,
//! `mesh.notice.v1`) and two real nodes, `a` and `b`, with a fake agent on each in one project. b's agent writes to a's, which never
//! reads it. a's node then ends with its agent (as a machine's restart ends it: no keeper takes the run up) and starts again on the same
//! data. b's agent finds exactly one notice from a's agent, `notice=gone count=1 route=none reason=deleted_at_restart`, answering its
//! message: b's node files a notice from an agent it has never seen, which is what no unit test can show.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_hub::ca::{new_device_request, Ca};
use agora_hub::enroll::{Enrollment, Lockout};
use agora_hub::hub::Hub;
use agora_hub::server::{self, ClientAuth, ServerState};
use agora_hub::store::SqliteStore;
use agora_hub::tls;
use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::uplink_client::{spawn, HubLink, MeshOut};
use agora_protocol::handshake::Support;
use agora_protocol::v1::{self, command_request::Command as Cmd};

const REMOTE: &str = "https://example.com/t/lostmail.git";

/// Accepts the tests' one signed-in user.
struct OneUser;

impl ClientAuth for OneUser {
    fn check(&self, t: &str) -> bool {
        t == "client-token"
    }
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agora-lm-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

fn wait(what: &str, secs: u64, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// One MCP request on `conn` and its `result`.
fn mcp(
    conn: &mut agora_platform::LocalStream,
    id: u64,
    method: &str,
    params: serde_json::Value,
) -> serde_json::Value {
    use std::io::{BufRead, BufReader, Write};
    let line = serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    writeln!(conn, "{line}").unwrap();
    let mut reader = BufReader::new(conn.try_clone().unwrap());
    let mut out = String::new();
    reader.read_line(&mut out).unwrap();
    serde_json::from_str::<serde_json::Value>(&out).unwrap()["result"].clone()
}

/// The JSON a tool's text result holds.
fn tool_json(result: &serde_json::Value) -> serde_json::Value {
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap_or_default())
        .unwrap_or_default()
}

/// A connection to the agent socket `socket` through the fake agent's relay (ADR-0158), waiting up to 20 s for it to open.
fn relay_connect(socket: &Path) -> agora_platform::LocalStream {
    let relay = socket
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("r")
        .join(socket.file_name().unwrap());
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        match agora_platform::local_connect(&relay) {
            Ok(c) => return c,
            Err(e) => {
                assert!(Instant::now() < end, "{}: {e}", relay.display());
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

#[test]
fn a_sender_on_another_machine_is_told_once_that_a_restart_deleted_its_mail() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let ca = Ca::generate("hub ca").unwrap();
    let (server_cert, server_key) = ca.issue_server(&["localhost".to_string()]).unwrap();
    let acceptor = tls::acceptor_with(&server_cert, &server_key, ca.cert_pem(), true).unwrap();
    let ca_pem = ca.cert_pem().to_string();
    let state = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![
                "terminal.raw".into(),
                agora_protocol::handshake::MESH_NOTICE_V1.into(),
            ],
            required: vec![],
        },
        ca: Some(ca),
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(OneUser),
        assets: None,
        sessions: None,
    });
    let hub = &state.hub;
    let rt = tokio::runtime::Runtime::new().unwrap();
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    rt.spawn(server::run(listener, Arc::clone(&state), Some(acceptor)));
    let enroll = |node: &str| {
        let (key_pem, csr) = new_device_request().unwrap();
        let mut e = Enrollment::new(hub.store());
        let code = e.create_code(server::now_ms()).unwrap();
        let issued = e
            .redeem(
                state.ca.as_ref().unwrap(),
                &code,
                node,
                &csr,
                server::now_ms(),
            )
            .unwrap();
        (issued.cert_pem, key_pem)
    };
    let link = |node: &Node, socket: &Path, (cert_pem, key_pem): (String, String)| {
        let out = MeshOut::new();
        node.mesh.set_remote(out.clone());
        let link = HubLink {
            shared: None,
            mesh_out: Some(out),
            url: format!("wss://localhost:{}", addr.port()),
            ca_pem: ca_pem.clone(),
            cert_pem,
            key_pem,
            commands: Some(socket.to_path_buf()),
            grants: None,
            mesh: Some(Arc::clone(&node.mesh)),
            devices: None,
            state_dir: None,
            certs: None,
            spawner: None,
            holder_confined: None,
        };
        spawn(Arc::clone(&node.events), link).unwrap()
    };
    let online = |name: &str| {
        let (view, pos) = hub.view();
        server::snapshot_of(&view, pos)
            .nodes
            .iter()
            .any(|n| n.node_id == name && n.online)
    };

    // One repository, checked out on both machines (the same remote and root commit: the same project).
    let dir = tmp("both");
    let origin = dir.join("origin");
    std::fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "-q", "-b", "main"]);
    git(&origin, &["remote", "add", "origin", REMOTE]);
    std::fs::write(origin.join("a.txt"), "x").unwrap();
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "-q", "-m", "init"]);
    std::fs::write(
        dir.join("up.toml"),
        "[[frame]]\ntext = \"up\\n\"\ndelay_ms = 600000\n",
    )
    .unwrap();
    let launch = serde_json::to_string(&[
        fake_agent_bin::path(),
        "--script".into(),
        dir.join("up.toml").to_string_lossy().into_owned(),
        "--relay".into(),
    ])
    .unwrap();
    let config = |name: &str| -> NodeConfig {
        let home = dir.join(name);
        let repo = home.join("proj");
        if !repo.exists() {
            std::fs::create_dir_all(&home).unwrap();
            let ok = std::process::Command::new("git")
                .args(["clone", "-q"])
                .arg(&origin)
                .arg(&repo)
                .status()
                .unwrap()
                .success();
            assert!(ok);
            git(&repo, &["remote", "set-url", "origin", REMOTE]);
            let manifests = home.join("manifests");
            std::fs::create_dir_all(&manifests).unwrap();
            fake_agent_bin::hide_installed_host(&home, &manifests);
            std::fs::write(
                manifests.join("probe.toml"),
                format!("kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n[mcp]\nmethod = \"cli_flag\"\npath = \".agora-mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\n"),
            )
            .unwrap();
        }
        NodeConfig {
            resume_all: false,
            node_id: name.into(),
            socket: home.join("c.sock"),
            data_dir: home.join("data"),
            worktree_root: home.join("wt"),
            manifests_dir: home.join("manifests"),
            projects: vec![repo],
            limits: Default::default(),
        }
    };
    let start_agent = |socket: &Path| -> String {
        let mut c = Client::connect(socket).unwrap();
        let ok = c
            .call(Cmd::AgentStart(v1::AgentStart {
                kind: "probe".into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap();
        let Some(v1::command_ok::Result::AgentStart(started)) = ok.result else {
            panic!("not started");
        };
        started.agent_id
    };
    let connect = |node: &Node, agent: &str| {
        let mut conn = relay_connect(&node.mesh.socket_path(&agora_core::AgentId::new(agent)));
        mcp(
            &mut conn,
            1,
            "initialize",
            serde_json::json!({"protocolVersion": "2025-03-26"}),
        );
        conn
    };

    let (cfg_a, cfg_b) = (config("a"), config("b"));
    let (cert_a, cert_b) = (enroll("a"), enroll("b"));
    let node_b = Node::start(&cfg_b).unwrap();
    let _link_b = link(&node_b, &cfg_b.socket, cert_b);
    let agent_b = start_agent(&cfg_b.socket);
    let node_a = Node::start(&cfg_a).unwrap();
    let link_a = link(&node_a, &cfg_a.socket, cert_a.clone());
    let agent_a = start_agent(&cfg_a.socket);
    wait("both machines on the hub", 30, || {
        online("a") && online("b")
    });
    let mut b = connect(&node_b, &agent_b);
    // b's agent writes to a's, which never reads it.
    let to = format!("a/{agent_a}");
    let mut sent = serde_json::Value::Null;
    let mut id = 2;
    wait("the message on a", 30, || {
        let r = mcp(
            &mut b,
            id,
            "tools/call",
            serde_json::json!({"name": "send_message", "arguments": {"to": to, "body": "hello from b"}}),
        );
        id += 1;
        if r["isError"] != true {
            sent = tool_json(&r);
        }
        r["isError"] != true
    });
    let message_id = sent["message_id"].as_str().unwrap().to_string();
    let recipient = agora_core::AgentId::new(agent_a.clone());
    wait("the message unread on a", 30, || {
        node_a
            .mesh
            .notice_look_due(std::slice::from_ref(&recipient))
    });
    // The inbox ring is written every 50 ms; then a's machine stops: its node goes, its agent ends with it.
    std::thread::sleep(Duration::from_millis(300));
    drop(link_a);
    drop(node_a);

    // a starts again on the same data and finds its agent interrupted, its run's inbox to be removed.
    let node_a = Node::start(&cfg_a).unwrap();
    let _link_a = link(&node_a, &cfg_a.socket, cert_a);
    let notices = |b: &mut agora_platform::LocalStream, id: u64| -> Vec<serde_json::Value> {
        let r = mcp(
            b,
            id,
            "tools/call",
            serde_json::json!({"name": "inbox", "arguments": {}}),
        );
        tool_json(&r)
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|m| m["kind"] == "delivery_waiting")
            .collect()
    };
    let mut found = Vec::new();
    wait("b's agent told of its deleted message", 60, || {
        id += 1;
        found = notices(&mut b, id);
        !found.is_empty()
    });
    assert_eq!(found.len(), 1, "{found:?}");
    let n = &found[0];
    assert_eq!(
        n["body"], "notice=gone count=1 route=none reason=deleted_at_restart",
        "{n}"
    );
    assert_eq!(n["reply_to"], message_id.as_str(), "{n}");
    assert_eq!(n["from"], format!("a/{agent_a}"), "{n}");
    // Told once: a's next rounds tell nothing more (any notice seen later is the same one).
    std::thread::sleep(Duration::from_secs(3));
    id += 1;
    let later = notices(&mut b, id);
    assert!(
        later.iter().all(|m| m["message_id"] == n["message_id"]),
        "{later:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
