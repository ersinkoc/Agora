//! t-13635 (follow-ups "a second machine's team cannot join a board that writes a team"): what the window will say there, shown on the real
//! path. A real hub (mTLS, its promotion worker) and two real nodes, each with a node-local Review board of one project, a leader of its own
//! and cards. Once Review is on, one board joins with its team; the other is refused (both have roles) and keeps its cards. When its roles
//! are cleared on its machine, the hub tries it again once its refusal back-off is over (no card of it changed): its cards are on the
//! shared list with the same titles and states, and the shared team is the first one's, unchanged.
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

/// The Git remote of the project both machines share; its id is this remote and the root commit (`ProjectId`).
const REMOTE: &str = "example.com/t/twoteams";

/// Accepts the tests' one signed-in user.
struct OneUser;

impl ClientAuth for OneUser {
    fn check(&self, t: &str) -> bool {
        t == "client-token"
    }
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agora-tj-{}-{name}", std::process::id()));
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
fn wait(what: &str, ok: impl FnMut() -> bool) {
    wait_for(what, 60, ok);
}

/// Waits up to `secs` seconds.
fn wait_for(what: &str, secs: u64, mut ok: impl FnMut() -> bool) {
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
#[ignore = "waits out the hub's 60 s refusal back-off (the hub's own tests give the time in): run by hand with --ignored"]
fn a_board_refused_for_its_roles_joins_once_they_are_cleared_and_keeps_its_tasks() {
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

    // One repository, checked out on both machines (the same remote and root commit: the same project).
    let dir = tmp("both");
    let origin = dir.join("origin");
    std::fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "-q", "-b", "main"]);
    git(
        &origin,
        &[
            "remote",
            "add",
            "origin",
            "https://example.com/t/twoteams.git",
        ],
    );
    std::fs::write(origin.join("a.txt"), "x").unwrap();
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "-q", "-m", "init"]);
    let root = std::process::Command::new("git")
        .arg("-C")
        .arg(&origin)
        .args(["rev-list", "--max-parents=0", "HEAD"])
        .output()
        .unwrap();
    let project = format!(
        "{REMOTE}#{}",
        String::from_utf8(root.stdout).unwrap().trim()
    );
    let project = project.as_str();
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

    // A machine: its checkout, its board node-local by policy, an agent named leader there, and its cards (the first one completed).
    struct Machine {
        // Kept running for the whole test.
        _node: Node,
        local: Client,
        identity: v1::TeamAgentIdentity,
        version: u64,
        _link: Box<dyn std::any::Any>,
    }
    let machine = |name: &str, cards: &[&str]| -> Machine {
        let home = dir.join(name);
        let repo = home.join("proj");
        std::fs::create_dir_all(&home).unwrap();
        let ok = std::process::Command::new("git")
            .args(["clone", "-q"])
            .arg(&origin)
            .arg(&repo)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        git(
            &repo,
            &[
                "remote",
                "set-url",
                "origin",
                "https://example.com/t/twoteams.git",
            ],
        );
        std::fs::create_dir_all(home.join("data")).unwrap();
        std::fs::write(
            home.join("data").join(agora_node::daemon::POLICY_FILE),
            format!("board.local_review = {project}\n"),
        )
        .unwrap();
        let manifests = home.join("manifests");
        std::fs::create_dir_all(&manifests).unwrap();
        fake_agent_bin::hide_installed_host(&home, &manifests);
        std::fs::write(
            manifests.join("probe.toml"),
            format!("kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n[mcp]\nmethod = \"cli_flag\"\npath = \".agora-mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\n"),
        )
        .unwrap();
        let cfg = NodeConfig {
            resume_all: false,
            node_id: name.into(),
            socket: home.join("c.sock"),
            data_dir: home.join("data"),
            worktree_root: home.join("wt"),
            manifests_dir: manifests,
            projects: vec![repo],
            limits: Default::default(),
        };
        let node = Node::start(&cfg).unwrap();
        let link_handle = link(&node, &cfg.socket, enroll(name));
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
        let key = format!("{name}/{}", started.agent_id);
        let mut agent = None;
        wait(
            "the agent, its first run and its live run on the hub",
            || {
                agent = snapshot().agents.into_iter().find(|a| {
                    a.agent_id == key && a.first_run_id.len() == 16 && a.run_id.len() == 16
                });
                agent.is_some()
            },
        );
        let agent = agent.unwrap();
        assert_eq!(agent.project_id, project);
        let identity = v1::TeamAgentIdentity {
            node_id: name.into(),
            agent_id: started.agent_id.clone(),
            first_run_id: agent.first_run_id.clone(),
        };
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
        let mut conn = relay_connect(
            &node
                .mesh
                .socket_path(&agora_core::AgentId::new(started.agent_id.clone())),
        );
        mcp(
            &mut conn,
            1,
            "initialize",
            serde_json::json!({"protocolVersion": "2025-03-26"}),
        );
        let mut id = 2;
        for (i, title) in cards.iter().enumerate() {
            let made = mcp(
                &mut conn,
                id,
                "tools/call",
                serde_json::json!({"name": "task_create", "arguments": {"title": title}}),
            );
            id += 1;
            assert_ne!(made["isError"], true, "{made}");
            if i == 0 {
                // The first card is claimed and completed by its agent (on a Review board it then waits for its review).
                let text = made["content"][0]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                let task: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
                let task_id = task["task_id"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_default();
                assert!(!task_id.is_empty(), "{made}");
                for (tool, args) in [
                    ("task_claim", serde_json::json!({"task_id": task_id})),
                    (
                        "task_complete",
                        serde_json::json!({"task_id": task_id, "summary": "done"}),
                    ),
                ] {
                    let r = mcp(
                        &mut conn,
                        id,
                        "tools/call",
                        serde_json::json!({"name": tool, "arguments": args}),
                    );
                    id += 1;
                    assert_ne!(r["isError"], true, "{tool}: {r}");
                }
            }
        }
        wait("the machine's team and cards on the hub", || {
            let s = snapshot();
            s.team
                .iter()
                .any(|t| t.local_board_node_id == name && t.team_version == team.team_version)
                && s.tasks
                    .iter()
                    .filter(|t| t.local_board_node_id == name)
                    .count()
                    == cards.len()
        });
        Machine {
            _node: node,
            local,
            identity,
            version: team.team_version,
            _link: Box::new(link_handle),
        }
    };
    // A card as the test compares it: its title, whether it is done, and its review's state (0: none).
    let cards = |s: &v1::Snapshot, board: &str| -> Vec<(String, bool, i32)> {
        let mut v: Vec<(String, bool, i32)> = s
            .tasks
            .iter()
            .filter(|t| t.local_board_node_id == board && t.project_id == project)
            .map(|t| {
                (
                    t.title.clone(),
                    t.done,
                    t.review.as_ref().map_or(0, |r| r.state),
                )
            })
            .collect();
        v.sort();
        v
    };
    let mut alpha = machine(
        "alpha",
        &["alpha: wrote the parser", "alpha: port the lexer"],
    );
    let mut beta = machine("beta", &["beta: fixed the build", "beta: write the docs"]);
    let before: Vec<(String, bool, i32)> = {
        let s = snapshot();
        let mut v = cards(&s, "alpha");
        v.extend(cards(&s, "beta"));
        v.sort();
        v
    };
    // On a Review board a completed card waits for its review: one card of each machine is there, the other is open.
    assert_eq!(
        before.iter().filter(|(_, _, review)| *review != 0).count(),
        2,
        "{before:?}"
    );

    // Review on: the hub's worker joins the first board with its team; the other is refused, and stays refused tick after tick.
    hub.store().enable_task_review(project).unwrap();
    let mut first = String::new();
    wait("one board joined", || {
        let s = snapshot();
        for name in ["alpha", "beta"] {
            if cards(&s, name).is_empty() && cards(&s, "").len() == 2 {
                first = name.to_owned();
                return true;
            }
        }
        false
    });
    let second = if first == "alpha" { "beta" } else { "alpha" };
    let shared_team = |s: &v1::Snapshot| {
        s.team
            .iter()
            .find(|t| t.local_board_node_id.is_empty())
            .cloned()
    };
    // Three ticks of the worker (5 s each): the second board keeps its cards, its own team, and the shared team is the first one's.
    std::thread::sleep(Duration::from_secs(16));
    let s = snapshot();
    assert_eq!(
        cards(&s, second).len(),
        2,
        "the second board joined with its roles: {:?}",
        s.tasks
    );
    assert_eq!(cards(&s, "").len(), 2);
    let team = shared_team(&s).expect("the shared team");
    assert_eq!(team.members.len(), 1);
    let first_identity = if first == "alpha" {
        alpha.identity.clone()
    } else {
        beta.identity.clone()
    };
    assert_eq!(team.members[0].agent, Some(first_identity));
    assert!(s
        .team
        .iter()
        .any(|t| t.local_board_node_id == second && !t.members.is_empty()));

    // The second machine's roles are cleared there (what its Team tab sends): the next tick takes its board in.
    let (m, name) = if second == "alpha" {
        (&mut alpha, "alpha")
    } else {
        (&mut beta, "beta")
    };
    let cleared = m
        .local
        .call(Cmd::TeamRoleSet(v1::TeamRoleSet {
            project_id: project.into(),
            expected_team_version: m.version,
            agent: Some(m.identity.clone()),
            expected_run_id: Vec::new(),
            change: Some(v1::team_role_set::Change::Clear(true)),
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::Team(after)) = cleared.result else {
        panic!("not a team: {cleared:?}");
    };
    assert!(after.members.is_empty(), "{after:?}");
    // No card of it changes: the hub tries it again for its team's change, once the back-off since the refusal is over.
    let cleared_at = Instant::now();
    wait_for(
        "the second board joined after its roles were cleared",
        90,
        || {
            let s = snapshot();
            cards(&s, name).is_empty() && cards(&s, "").len() == 4
        },
    );
    eprintln!(
        "joined {:?} after its roles were cleared",
        cleared_at.elapsed()
    );
    // Nothing of its cards was lost: the same titles and states, now on the shared list. The shared team is the first one's, unchanged.
    let s = snapshot();
    assert_eq!(cards(&s, ""), before);
    assert_eq!(shared_team(&s), Some(team));

    drop((alpha, beta));
    rt.shutdown_timeout(Duration::from_secs(2));
    let _ = std::fs::remove_dir_all(&dir);
}
