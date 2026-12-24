//! ADR-0155 (t-2931 slice 3, its last step): a project's team handed to the hub with its board, end to end over real links. A real hub
//! (mTLS, its promotion worker) and two real nodes: alpha runs an `agora-fake-agent` in a Review project whose board is node-local
//! (`board.local_review`), and the owner names that agent leader on alpha. Once a second machine (beta) is in the project and the hub
//! turns Review on for it, the hub's worker joins alpha's board (`BoardJoinV2`): the team comes along at its version, the hub's copy
//! holds it as the shared board's (no writer) and no longer as alpha's, and the owner's next role change is answered by the hub.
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
use agora_protocol::frame::{kinds, STREAM_COMMANDS, STREAM_EVENTS};
use agora_protocol::handshake::Support;
use agora_protocol::v1::{self, command_request::Command as Cmd, command_response};
use agora_protocol::Frame;
use prost::Message;

/// The Git remote of the project both machines share; its id is this remote and the root commit (`ProjectId`).
const REMOTE: &str = "example.com/t/handover";

/// Accepts the tests' one signed-in user.
struct OneUser;

impl ClientAuth for OneUser {
    fn check(&self, t: &str) -> bool {
        t == "client-token"
    }
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agora-th-{}-{name}", std::process::id()));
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

/// Waits up to 60 s (the hub's promotion worker looks every 5 s).
fn wait(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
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

/// A connection to the agent socket `socket` through the fake agent's relay (ADR-0158), waiting up to 20 s for it to open.
fn relay_connect(socket: &Path) -> agora_platform::LocalStream {
    // The fake agent's relay: the same file name in `r` beside the socket's folder (crates/agora-fake-agent/src/relay.rs).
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
fn a_node_local_team_goes_to_the_hub_with_its_board_and_the_next_role_change_is_the_hubs() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    // The hub, with the capabilities a hand-over with a team needs.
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
                agora_protocol::handshake::TEAM_V1.into(),
                agora_protocol::handshake::BOARD_JOIN_V2.into(),
                agora_protocol::handshake::BOARD_LOCAL_REVIEW_V1.into(),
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
            // As the daemon wires it: the link tells the mesh what the hub agreed on (`team.v1` among it).
            mesh: Some(Arc::clone(&node.mesh)),
            devices: None,
            state_dir: None,
            certs: None,
            spawner: None,
            holder_confined: None,
        };
        spawn(Arc::clone(&node.events), link).unwrap()
    };
    let snapshot = || {
        let (view, pos) = hub.view();
        server::snapshot_of(&view, pos)
    };

    // alpha: the project's checkout, its board node-local by policy, and an agent in it.
    let dir = tmp("alpha");
    let repo = dir.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            "https://example.com/t/handover.git",
        ],
    );
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let root = std::process::Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["rev-list", "--max-parents=0", "HEAD"])
        .output()
        .unwrap();
    let project = format!(
        "{REMOTE}#{}",
        String::from_utf8(root.stdout).unwrap().trim()
    );
    let project = project.as_str();
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(
        dir.join("data").join(agora_node::daemon::POLICY_FILE),
        format!("board.local_review = {project}\n"),
    )
    .unwrap();
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    fake_agent_bin::hide_installed_host(&dir, &manifests);
    // ADR-0158: the fake agent holds, and its relay carries the test's mesh connections from inside its own tree.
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
    std::fs::write(
        manifests.join("probe.toml"),
        format!("kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n[mcp]\nmethod = \"cli_flag\"\npath = \".agora-mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\n"),
    )
    .unwrap();
    let cfg = NodeConfig {
        resume_all: false,
        node_id: "alpha".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: manifests,
        projects: vec![repo],
        limits: Default::default(),
    };
    let alpha = Node::start(&cfg).unwrap();
    let _alpha_link = link(&alpha, &cfg.socket, enroll("alpha"));
    let mut local = Client::connect(&cfg.socket).unwrap();
    let ok = local
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "probe".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(started)) = ok.result else {
        panic!("not started");
    };
    let key = format!("alpha/{}", started.agent_id);
    let mut agent = None;
    wait(
        "the agent, its first run and its live run on the hub",
        || {
            agent = snapshot()
                .agents
                .into_iter()
                .find(|a| a.agent_id == key && a.first_run_id.len() == 16 && a.run_id.len() == 16);
            agent.is_some()
        },
    );
    let agent = agent.unwrap();
    assert_eq!(agent.project_id, project);
    let identity = v1::TeamAgentIdentity {
        node_id: "alpha".into(),
        agent_id: started.agent_id.clone(),
        first_run_id: agent.first_run_id.clone(),
    };

    // The owner names it leader on alpha, which writes the project's team while the board is its own.
    let set = local
        .call(Cmd::TeamRoleSet(v1::TeamRoleSet {
            project_id: project.into(),
            expected_team_version: 0,
            agent: Some(identity.clone()),
            expected_run_id: agent.run_id.clone(),
            change: Some(v1::team_role_set::Change::Role(v1::TeamRole::Leader as i32)),
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::Team(team)) = set.result else {
        panic!("not a team: {set:?}");
    };
    assert_eq!(
        (team.team_version, team.local_board_node_id.as_str()),
        (1, "alpha")
    );
    wait("alpha's team on the hub", || {
        snapshot()
            .team
            .iter()
            .any(|t| t.local_board_node_id == "alpha" && t.team_version == 1)
    });

    // A card on alpha's board, made by the agent through its mesh socket: the board's first state reaches the hub with it.
    let mut conn = relay_connect(
        &alpha
            .mesh
            .socket_path(&agora_core::AgentId::new(started.agent_id.clone())),
    );
    mcp(
        &mut conn,
        1,
        "initialize",
        serde_json::json!({"protocolVersion": "2025-03-26"}),
    );
    let made = mcp(
        &mut conn,
        2,
        "tools/call",
        serde_json::json!({"name": "task_create", "arguments": {"title": "port the parser"}}),
    );
    assert_ne!(made["isError"], true, "{made}");

    // beta joins the project and the hub turns Review on for it: the project is shared, and the hub's worker joins alpha's board.
    let bdir = tmp("beta");
    std::fs::create_dir_all(&bdir).unwrap();
    fake_agent_bin::hide_installed_host(&bdir, &bdir.join("manifests"));
    let bcfg = NodeConfig {
        resume_all: false,
        node_id: "beta".into(),
        socket: bdir.join("c.sock"),
        data_dir: bdir.join("data"),
        worktree_root: bdir.join("wt"),
        manifests_dir: bdir.join("manifests"),
        projects: vec![],
        limits: Default::default(),
    };
    let beta = Node::start(&bcfg).unwrap();
    let _beta_link = link(&beta, &bcfg.socket, enroll("beta"));
    beta.events
        .checkout_discovered("beta", project, Path::new("/work/p"));
    hub.store().enable_task_review(project).unwrap();
    // The hub's worker joins alpha's board: its card is on the shared board now.
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let s = snapshot();
        if s.tasks
            .iter()
            .any(|t| t.title == "port the parser" && t.local_board_node_id.is_empty())
        {
            break;
        }
        assert!(
            Instant::now() < end,
            "alpha's board never handed to the hub: tasks {:?}, teams {:?}",
            s.tasks
                .iter()
                .map(|t| (t.task_id.clone(), t.local_board_node_id.clone()))
                .collect::<Vec<_>>(),
            s.team
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    // The team came along at its version: the hub's copy holds it as the shared board's, alpha's own is gone, and the leader is still
    // bound to the agent's live run.
    let mut shared = None;
    wait("the shared team in the hub's copy", || {
        let s = snapshot();
        shared = s
            .team
            .iter()
            .find(|t| t.local_board_node_id.is_empty())
            .cloned();
        shared.is_some() && !s.team.iter().any(|t| t.local_board_node_id == "alpha")
    });
    let shared = shared.unwrap();
    assert_eq!(shared.team_version, 1, "{shared:?}");
    assert_eq!(shared.members.len(), 1);
    assert_eq!(shared.members[0].agent, Some(identity.clone()));
    assert_eq!(shared.members[0].role(), v1::TeamRole::Leader);
    assert_eq!(shared.members[0].bound_run_id, agent.run_id);

    // The owner's next role change, from a window, is answered by the hub's board: the team's next version, with no writer.
    let mut client = rt.block_on(async {
        use rustls::pki_types::pem::PemObject;
        use rustls::pki_types::{CertificateDer, ServerName};
        let mut roots = rustls::RootCertStore::empty();
        for c in CertificateDer::pem_slice_iter(ca_pem.as_bytes()) {
            roots.add(c.unwrap()).unwrap();
        }
        let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
        let tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
        let tls = tokio_rustls::TlsConnector::from(Arc::new(cfg))
            .connect(ServerName::try_from("localhost").unwrap(), tcp)
            .await
            .unwrap();
        agora_protocol::ws::connect_with_subprotocol_token(
            tls,
            &format!("wss://localhost:{}/", addr.port()),
            "client-token",
        )
        .await
        .unwrap()
    });
    let f = |stream, kind, payload| Frame {
        stream_id: stream,
        kind,
        seq: None,
        payload,
    };
    let answer = rt.block_on(async {
        client
            .send(&f(
                STREAM_EVENTS,
                kinds::SUBSCRIBE,
                v1::Subscribe::default().encode_to_vec(),
            ))
            .await
            .unwrap();
        let req = v1::CommandRequest {
            request_id: "role".into(),
            idempotency_key: String::new(),
            target_node: String::new(),
            command: Some(Cmd::TeamRoleSet(v1::TeamRoleSet {
                project_id: project.into(),
                expected_team_version: 1,
                agent: Some(identity.clone()),
                expected_run_id: Vec::new(),
                change: Some(v1::team_role_set::Change::Role(
                    v1::TeamRole::Reviewer as i32,
                )),
            })),
        };
        client
            .send(&f(STREAM_COMMANDS, 0, req.encode_to_vec()))
            .await
            .unwrap();
        loop {
            let fr = tokio::time::timeout(Duration::from_secs(20), client.recv())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            if (fr.stream_id, fr.kind) == (STREAM_COMMANDS, 1) {
                break v1::CommandResponse::decode(fr.payload.as_slice()).unwrap();
            }
        }
    });
    let Some(command_response::Result::Ok(v1::CommandOk {
        result: Some(v1::command_ok::Result::Team(team)),
    })) = answer.result
    else {
        panic!("not the hub's team: {answer:?}");
    };
    assert_eq!(
        (team.team_version, team.local_board_node_id.as_str()),
        (2, "")
    );
    assert_eq!(team.members[0].role(), v1::TeamRole::Reviewer);
    wait("the hub's copy at the next version", || {
        snapshot()
            .team
            .iter()
            .any(|t| t.local_board_node_id.is_empty() && t.team_version == 2)
    });

    drop(local);
    drop((alpha, beta));
    rt.shutdown_timeout(Duration::from_secs(2));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&bdir);
}
