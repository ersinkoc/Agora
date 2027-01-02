//! A node dials a real hub over mTLS and its events appear in the hub's view: the Phase 3 vertical slice with real
//! sockets, certificates and the durable buffer, in one process. Nodes are autonomous: this also covers a hub that is
//! not there yet when the node starts.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_hub::ca::{new_device_request, Ca};
use agora_hub::enroll::{Enrollment, Lockout};
use agora_hub::hub::Hub;
use agora_hub::server::{self, ClientAuth, ServerState};
use agora_hub::store::SqliteStore;
use agora_hub::tls;
use agora_node::daemon::{Announce, EventSink};
use agora_node::uplink_client::{spawn, HubLink};
use agora_protocol::handshake::Support;

/// Accepts one client token (the tests' only signed-in user).
struct NoClients;

impl ClientAuth for NoClients {
    fn check(&self, t: &str) -> bool {
        t == "client-token"
    }
}

/// A test's folder, removed when the test ends, also when it fails. Bind it before the hub, nodes and clients that use it, so they are
/// dropped (and stopped) first.
struct Tmp(PathBuf);

impl std::ops::Deref for Tmp {
    type Target = PathBuf;
    fn deref(&self) -> &PathBuf {
        &self.0
    }
}

impl AsRef<std::path::Path> for Tmp {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tmp(name: &str) -> Tmp {
    let d = std::env::temp_dir().join(format!("agora-dial-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Tmp(d)
}

/// Keep this NodeConfig's agent folder inside its test root and hide installed host kinds.
fn protected_manifests(folder: PathBuf) -> PathBuf {
    fake_agent_bin::hide_installed_host(folder.parent().expect("test root"), &folder);
    folder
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
    hubside_on(
        node_id,
        SqliteStore::open_in_memory().unwrap(),
        Ca::generate("hub ca").unwrap(),
    )
}

/// A hub on `store` whose CA is `ca`, with `node_id` enrolled.
fn hubside_on(node_id: &str, store: SqliteStore, ca: Ca) -> Hubside {
    let (server_cert, server_key) = ca.issue_server(&["localhost".to_string()]).unwrap();
    let acceptor = tls::acceptor_with(&server_cert, &server_key, ca.cert_pem(), true).unwrap();
    // Enroll the node directly (the enrollment conversation itself is tested in the hub crate).
    let mut enrollment = Enrollment::new(&store);
    let code = enrollment.create_code(server::now_ms()).unwrap();
    let (key_pem, csr) = new_device_request().unwrap();
    let issued = enrollment
        .redeem(&ca, &code, node_id, &csr, server::now_ms())
        .unwrap();
    let ca_pem = ca.cert_pem().to_string();
    Hubside {
        rt: tokio::runtime::Runtime::new().unwrap(),
        state: hub_state(store, ca),
        ca_pem,
        cert_pem: issued.cert_pem,
        key_pem,
        acceptor,
    }
}

/// The hub's state on `store`, with what this hub supports.
fn hub_state(store: SqliteStore, ca: Ca) -> Arc<ServerState> {
    Arc::new(ServerState {
        hub: Arc::new(Hub::open(store).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![
                "terminal.raw".into(),
                // ADR-0100 Amendment A (t-4606): a window's repaint, passed on to a node that agreed, as the real hub offers.
                agora_protocol::handshake::TERMINAL_REPAINT_V1.into(),
                "workspace.directory".into(),
                "directory.list".into(),
                agora_protocol::handshake::TASK_HANDOFF_V1.into(),
                agora_protocol::handshake::TASK_ACCEPTANCE_NOTICE_V1.into(),
                // t-6322 (ADR-0175 decision 6, t-6402): how mail reaches each agent, a dormant one's `resume` included.
                agora_protocol::handshake::MESH_REACH_V1.into(),
                "agent.launch_settings".into(),
                // ADR-0134 decision 4 (M3.10)
                "agent.accounts".into(),
                agora_protocol::handshake::DEFAULT_LOGIN_V1.into(),
                // ADR-0086 step 2 (M3.9)
                agora_hub::server::HUB_RECORD_CAPABILITY.into(),
                // ADR-0090: Stop turn and an agent's settings from the terminal console.
                "agent.cancel_turn".into(),
                "agent.set_config".into(),
                // ADR-0089 decision 4 (M3.3): older pages of a conversation, as the real hub offers (`HUB_CAPABILITIES`).
                agora_node::transcript::HISTORY_CAPABILITY.into(),
                // ADR-0108
                "agent.forget.local".into(),
                // ADR-0112: only a node whose link carries its mesh (and whose policy allows it) offers it too.
                agora_protocol::handshake::FLEET_STATUS_V1.into(),
                agora_protocol::handshake::BOARD_TAKE_NEXT_V1.into(),
                agora_protocol::handshake::MESH_SPAWN_REMOTE.into(),
                // ADR-0122: the hub keeps shared items; a node whose policy gives them offers it too.
                agora_protocol::handshake::SHARE_ITEMS.into(),
                // ADR-0095, ADR-0130 Amendment B: a task given through the hub, with the dispatcher's reference.
                "task.dispatch".into(),
                agora_protocol::handshake::TASK_DISPATCH_REF_V1.into(),
                // ADR-0095 Amendment A (t-2315): a dispatch bound to a local board's writer.
                agora_protocol::handshake::TASK_DISPATCH_LOCAL_WRITER_V1.into(),
                // ADR-0125 Amendment A: a node's local Review board, and its move to this hub (only a node with such a board offers them).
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
    })
}

/// A TCP relay in front of `to` that can hold what comes back (the replies stay unread in the kernel) and cut every connection it
/// carries: how an end-to-end test loses a reply the hub already committed. A connection it cannot make (the hub is down) is dropped.
struct Relay {
    addr: SocketAddr,
    hold: Arc<std::sync::atomic::AtomicBool>,
    cuts: Arc<std::sync::atomic::AtomicU64>,
}

fn relay(to: SocketAddr) -> Relay {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let hold = Arc::new(AtomicBool::new(false));
    let cuts = Arc::new(AtomicU64::new(0));
    let (h, c) = (Arc::clone(&hold), Arc::clone(&cuts));
    std::thread::spawn(move || {
        for inbound in l.incoming() {
            let Ok(inbound) = inbound else { continue };
            let Ok(outbound) = std::net::TcpStream::connect(to) else {
                continue;
            };
            let at = c.load(SeqCst);
            let pumps = [
                (
                    inbound.try_clone().unwrap(),
                    outbound.try_clone().unwrap(),
                    None,
                ),
                (outbound, inbound, Some(Arc::clone(&h))),
            ];
            for (from, into, held) in pumps {
                let c = Arc::clone(&c);
                std::thread::spawn(move || pump(from, into, held, &c, at));
            }
        }
    });
    Relay { addr, hold, cuts }
}

fn pump(
    mut from: std::net::TcpStream,
    mut into: std::net::TcpStream,
    held: Option<Arc<std::sync::atomic::AtomicBool>>,
    cuts: &std::sync::atomic::AtomicU64,
    at: u64,
) {
    use std::io::{ErrorKind, Read, Write};
    use std::sync::atomic::Ordering::SeqCst;
    from.set_read_timeout(Some(Duration::from_millis(20)))
        .unwrap();
    let mut buf = [0u8; 16 * 1024];
    while cuts.load(SeqCst) == at {
        if held.as_ref().is_some_and(|h| h.load(SeqCst)) {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) if into.write_all(&buf[..n]).is_ok() => {}
            Ok(_) => break,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
    let _ = from.shutdown(std::net::Shutdown::Both);
    let _ = into.shutdown(std::net::Shutdown::Both);
}

impl Relay {
    /// Ends every connection it carries now (what was held is never delivered); new ones flow again.
    fn cut(&self) {
        use std::sync::atomic::Ordering::SeqCst;
        self.cuts.fetch_add(1, SeqCst);
        self.hold.store(false, SeqCst);
    }
}

impl Hubside {
    /// The hub stopped (its connections end with it) and started again on the same database file `db`, with the same CA.
    fn restarted(self, db: &Path) -> Hubside {
        let Hubside {
            rt,
            state,
            ca_pem,
            cert_pem,
            key_pem,
            acceptor,
        } = self;
        rt.shutdown_timeout(Duration::from_secs(2));
        let ca = state.ca.as_ref().unwrap();
        let ca = Ca::from_pem(ca.cert_pem(), &ca.key_pem()).unwrap();
        drop(state);
        Hubside {
            rt: tokio::runtime::Runtime::new().unwrap(),
            state: hub_state(SqliteStore::open(db).unwrap(), ca),
            ca_pem,
            cert_pem,
            key_pem,
            acceptor,
        }
    }

    /// A certificate for one more node (the hub's own CA signs it, as enrollment would).
    fn enroll(&self, node_id: &str) -> (String, String) {
        let (key_pem, csr) = new_device_request().unwrap();
        let mut e = Enrollment::new(self.state.hub.store());
        let code = e.create_code(server::now_ms()).unwrap();
        let ca = self.state.ca.as_ref().unwrap();
        let issued = e
            .redeem(ca, &code, node_id, &csr, server::now_ms())
            .unwrap();
        (issued.cert_pem, key_pem)
    }

    fn listen(&self, addr: &str) -> SocketAddr {
        // A restarted hub binds its old address again, which a platform may hold for a moment after the old listener closed.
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

    /// A signed-in client's WebSocket over TLS, trusting only the hub's CA.
    fn client(
        &self,
        addr: SocketAddr,
    ) -> agora_protocol::ws::Conn<tokio_rustls::client::TlsStream<tokio::net::TcpStream>> {
        use rustls::pki_types::pem::PemObject;
        use rustls::pki_types::{CertificateDer, ServerName};
        self.rt.block_on(async {
            let mut roots = rustls::RootCertStore::empty();
            for c in CertificateDer::pem_slice_iter(self.ca_pem.as_bytes()) {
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
        })
    }
}

fn load_note() -> String {
    agora_platform::load_average_1m().map_or_else(|| "unknown".into(), |l| format!("{l:.2}"))
}

#[track_caller]
fn wait(what: &str, mut ok: impl FnMut() -> bool) {
    let start = Instant::now();
    let limit = Duration::from_secs(20);
    let end = start + limit;
    let caller = std::panic::Location::caller();
    while !ok() {
        assert!(
            Instant::now() < end,
            "timed out waiting for {what} at {}:{} after {:.2?} (limit {limit:.0?}, load={})",
            caller.file(),
            caller.line(),
            start.elapsed(),
            load_note()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn sink_with_agent(dir: &Path, node: &str) -> Arc<EventSink> {
    let sink = Arc::new(EventSink::open(dir, node).unwrap());
    sink.node_online(node);
    sink.checkout_discovered(node, "proj", Path::new("/work/proj"));
    sink.agent_launched(
        &AgentId::new("agent-1"),
        "proj",
        node,
        Path::new("/work/proj"),
        Path::new("/work/wt"),
        "agent/x",
        "shell",
        true,
    );
    sink
}

#[test]
fn a_node_dials_the_hub_and_its_agents_appear_in_the_view_then_new_events_follow() {
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let home_live = tmp("live");
    let sink = sink_with_agent(&home_live, "laptop");
    let _link = spawn(Arc::clone(&sink), hub.link(addr)).unwrap();

    wait("the node to appear", || {
        hub.state.hub.view().0.agents.contains_key("laptop/agent-1")
    });
    let (view, _) = hub.state.hub.view();
    assert!(view.nodes["laptop"].online);
    assert_eq!(view.worktrees.len(), 1);
    // The hub acknowledged: the node's buffer knows what is safe.
    wait("the ack to reach the node", || {
        sink.acked() == sink.next_seq() - 1
    });

    // Something new on the node shows up live.
    sink.node_resources("laptop", 3, 3, 0);
    wait("the resource event", || {
        hub.state.hub.view().0.nodes["laptop"].agents_running == 3
    });
}

#[test]
fn the_terminal_console_gets_the_snapshot_of_a_node_and_draws_it() {
    use agora_tui::client::{Hub as ConsoleHub, Session, Update};
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let home_console = tmp("console");
    let sink = sink_with_agent(&home_console, "laptop");
    let _link = spawn(Arc::clone(&sink), hub.link(addr)).unwrap();
    wait("the node to appear", || {
        hub.state.hub.view().0.agents.contains_key("laptop/agent-1")
    });

    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    // A token the hub does not know is refused; the tests' signed-in one gets the snapshot first.
    assert!(
        Session::connect(&console, "wrong").is_err() || {
            let mut s = Session::connect(&console, "wrong").unwrap();
            matches!(s.next(Duration::from_secs(2)), Update::Closed)
        }
    );
    let mut session = Session::connect(&console, "client-token").unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    let snapshot = loop {
        match session.next(Duration::from_millis(200)) {
            Update::Snapshot(s) => break *s,
            Update::Closed => panic!("the hub closed the console's connection"),
            _ => assert!(Instant::now() < end, "no snapshot"),
        }
    };
    assert!(snapshot
        .agents
        .iter()
        .any(|a| a.agent_id == "laptop/agent-1"));
    // The hub answers the cost question itself, with no machine in between (nothing is priced here, so zero).
    assert_eq!(session.usage_total(), Ok(0));
    let catalog = agora_i18n::Catalog::english();
    let text = |id: &str, args: &[(&str, agora_i18n::Arg)]| {
        catalog.render(id, args).unwrap_or_else(|| id.to_string())
    };
    let screen = agora_tui::render::render(&snapshot, false, false, "", "", 0, 0, &text).join("\n");
    assert!(
        screen.contains("agent-1") && screen.contains("1 of 1 machines online"),
        "{screen}"
    );
}

#[test]
fn the_terminal_console_answers_an_approval_with_its_own_key_through_the_hub() {
    use agora_node::control::Client;
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    use agora_tui::client::{Hub as ConsoleHub, Session, Update};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let hub = hubside("node-test");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("console-approve");
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    let fake = fake_agent_bin::path_buf();
    std::fs::write(
        manifests.join("ad.toml"),
        format!("kind = \"adapted\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\"]\n", fake.to_string_lossy()),
    )
    .unwrap();

    // This console's key; the machine's owner trusts it the way `agora node trust` does.
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    agora_node::approvals::trust_device(
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &device.id,
        &device.public_key_hex(),
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "node-test".into(),
        socket: dir.join("c.sock"),
        data_dir: data,
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![repo],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    wait("the node to be online in the hub", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("node-test")
            .is_some_and(|n| n.online)
    });

    // The adapter agent asks for something; the machine now waits for a signed answer.
    let mut local = Client::connect(&cfg.socket).unwrap();
    let started = local
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "adapted".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
        panic!("not started");
    };
    local
        .call(Cmd::AgentPrompt(v1::AgentPrompt {
            attachment_ids: Vec::new(),
            agent_id: s.agent_id,
            text: "ask".into(),
        }))
        .unwrap()
        .unwrap();

    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let end = Instant::now() + Duration::from_secs(20);
    let (mut session, snapshot) = loop {
        let mut session = Session::connect(&console, "client-token").unwrap();
        if let Update::Snapshot(s) = session.next(Duration::from_secs(2)) {
            if !s.approvals.is_empty() {
                break (session, *s);
            }
        }
        assert!(
            Instant::now() < end,
            "the approval never reached the console"
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(node.approvals.pending_count(), 1);

    // A device the machine does not trust is told so; the request keeps waiting.
    let (stranger, _) = agora_tui::device::Device::generate().unwrap();
    assert_eq!(
        session.resolve_first_approval(&snapshot, &stranger, true),
        Err("approval.signature_invalid".to_string())
    );
    assert_eq!(node.approvals.pending_count(), 1);
    // This console's own key is accepted.
    assert_eq!(
        session.resolve_first_approval(&snapshot, &device, true),
        Ok(true)
    );
    wait("the machine to take the answer", || {
        node.approvals.pending_count() == 0
    });
    drop(node);
}

#[test]
/// ADR-0028 Amendment A, end to end: on a machine whose policy says `approvals.signed_detail = required`, the request reaches the
/// console through the hub with `signed_detail`; an answer signed the older way (v1) is refused as `approval.signature_required` and the
/// request keeps waiting; the console's own answer, over `agora-approval-v2`, is taken.
fn a_machine_that_requires_signed_detail_takes_the_consoles_v2_answer_and_refuses_v1() {
    use agora_node::control::Client;
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    use agora_tui::client::{Hub as ConsoleHub, Session, Update};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let hub = hubside("node-test");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("console-approve-v2");
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    let fake = fake_agent_bin::path_buf();
    std::fs::write(
        manifests.join("ad.toml"),
        format!("kind = \"adapted\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\"]\n", fake.to_string_lossy()),
    )
    .unwrap();

    // This console's key; the machine's owner trusts it the way `agora node trust` does.
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    agora_node::approvals::trust_device(
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &device.id,
        &device.public_key_hex(),
    )
    .unwrap();
    std::fs::write(
        data.join(agora_node::daemon::POLICY_FILE),
        "approvals.signed_detail = required\n",
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "node-test".into(),
        socket: dir.join("c.sock"),
        data_dir: data,
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![repo],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    wait("the node to be online in the hub", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("node-test")
            .is_some_and(|n| n.online)
    });

    // The adapter agent asks for something; the machine now waits for a signed answer.
    let mut local = Client::connect(&cfg.socket).unwrap();
    let started = local
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "adapted".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
        panic!("not started");
    };
    local
        .call(Cmd::AgentPrompt(v1::AgentPrompt {
            attachment_ids: Vec::new(),
            agent_id: s.agent_id,
            text: "ask".into(),
        }))
        .unwrap()
        .unwrap();

    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let end = Instant::now() + Duration::from_secs(20);
    let (mut session, snapshot) = loop {
        let mut session = Session::connect(&console, "client-token").unwrap();
        if let Update::Snapshot(s) = session.next(Duration::from_secs(2)) {
            if !s.approvals.is_empty() {
                break (session, *s);
            }
        }
        assert!(
            Instant::now() < end,
            "the approval never reached the console"
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(node.approvals.pending_count(), 1);

    // The machine said it verifies the words, and the hub relayed it into the console's snapshot.
    assert!(
        snapshot.approvals[0].signed_detail,
        "{:?}",
        snapshot.approvals[0]
    );
    // An answer signed the older way (a console that does not know the field) is refused, and nothing is spent.
    let mut older = snapshot.clone();
    older.approvals[0].signed_detail = false;
    assert_eq!(
        session.resolve_first_approval(&older, &device, true),
        Err("approval.signature_required".to_string())
    );
    assert_eq!(node.approvals.pending_count(), 1);
    // The console's own answer names what it showed (v2) and is taken.
    assert_eq!(
        session.resolve_first_approval(&snapshot, &device, true),
        Ok(true)
    );
    wait("the machine to take the answer", || {
        node.approvals.pending_count() == 0
    });
    drop(node);
}

#[test]
fn the_terminal_console_opens_an_agents_terminal_through_the_hub_types_into_it_and_leaves() {
    use agora_node::control::Client;
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    use agora_tui::client::{Hub as ConsoleHub, Session, TermEvent, Update};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("console-term");
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("shell.toml"),
        "kind = \"shell\"\ndisplay_name = \"Shell\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![repo],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    let mut local = Client::connect(&cfg.socket).unwrap();
    let started = local
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "shell".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
        panic!("not started");
    };

    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let end = Instant::now() + Duration::from_secs(20);
    let (mut session, snapshot) = loop {
        let mut session = Session::connect(&console, "client-token").unwrap();
        if let Update::Snapshot(sn) = session.next(Duration::from_secs(2)) {
            if sn
                .terminals
                .iter()
                .any(|t| t.agent_id == format!("laptop/{}", s.agent_id))
            {
                break (session, *sn);
            }
        }
        assert!(
            Instant::now() < end,
            "the terminal never reached the console"
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    // The machine's own id for it is `t-<agent id>`, which is how the console names it.
    assert!(snapshot
        .terminals
        .iter()
        .any(|t| t.terminal_id.ends_with(&format!("t-{}", s.agent_id))));
    let terminal = format!("t-{}", s.agent_id);
    let stream = session.terminal_open("laptop", &terminal).unwrap();
    session.terminal_input("laptop", &terminal, b"echo seen-$((20+22))\n");
    let mut out = Vec::new();
    let end = Instant::now() + Duration::from_secs(20);
    while !String::from_utf8_lossy(&out).contains("seen-42") {
        assert!(
            Instant::now() < end,
            "no output: {}",
            String::from_utf8_lossy(&out)
        );
        match session.terminal_next(stream, Duration::from_millis(200)) {
            TermEvent::Data(b) | TermEvent::Screen(b) => out.extend_from_slice(&b),
            TermEvent::Lost | TermEvent::Ended => panic!("the terminal stream ended"),
            _ => {}
        }
    }
    session.terminal_close(stream);
    drop(node);
}

#[test]
fn the_terminal_console_follows_a_chat_agents_conversation_sends_a_request_and_stops_it() {
    use agora_node::control::Client;
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    use agora_tui::client::{ChatEvent, Hub as ConsoleHub, Session, Update};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("console-chat");
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    let fake = fake_agent_bin::path_buf();
    std::fs::write(
        manifests.join("ad.toml"),
        format!("kind = \"adapted\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\"]\n", fake.to_string_lossy()),
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![repo],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    let mut local = Client::connect(&cfg.socket).unwrap();
    let started = local
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "adapted".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
        panic!("not started");
    };

    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let end = Instant::now() + Duration::from_secs(20);
    let mut session = loop {
        let mut session = Session::connect(&console, "client-token").unwrap();
        if let Update::Snapshot(sn) = session.next(Duration::from_secs(2)) {
            if sn
                .agents
                .iter()
                .any(|a| a.agent_id == format!("laptop/{}", s.agent_id))
            {
                break session;
            }
        }
        assert!(Instant::now() < end, "the agent never reached the console");
        std::thread::sleep(Duration::from_millis(100));
    };
    let stream = session.chat_open("laptop", &s.agent_id).unwrap();
    session
        .prompt("laptop", &s.agent_id, "hello from the console")
        .unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    let mut said = String::new();
    while !said.contains("hello from the console") {
        assert!(
            Instant::now() < end,
            "the request never showed in the conversation: {said}"
        );
        match session.chat_next(stream, Duration::from_millis(200)) {
            ChatEvent::Lines(entries, _) => entries.iter().for_each(|e| said.push_str(&e.text)),
            ChatEvent::Lost | ChatEvent::Ended => panic!("the chat stream ended"),
            ChatEvent::Quiet => {}
        }
    }
    // M3.3: the same conversation read back as a page from the machine's transcript, through the hub (the capability gate and the
    // console's decoding), once the node's writer saved it.
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let (page, more) = session
            .chat_history("laptop", &s.agent_id, 0, 10)
            .expect("a page");
        if page
            .iter()
            .any(|e| e.text.contains("hello from the console"))
        {
            assert!(!more, "one page holds it all: {page:?}");
            let ids: Vec<u64> = page.iter().map(|e| e.entry_id).collect();
            assert!(ids.windows(2).all(|w| w[0] > w[1]), "newest first: {ids:?}");
            let oldest = *ids.last().unwrap();
            let (before, _) = session
                .chat_history("laptop", &s.agent_id, oldest, 10)
                .expect("a page");
            assert!(before.is_empty(), "nothing before the first: {before:?}");
            break;
        }
        assert!(
            Instant::now() < end,
            "the conversation never came back as a page: {page:?}"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    // ADR-0090 step 7: Stop turn and a setting reach the machine through the hub (the agent stays).
    session
        .cancel_turn("laptop", &s.agent_id, false)
        .expect("the machine ends the turn");
    // The fake adapter offers no settings (it does not say `config`), so the machine refuses the setting with the capability it lacks.
    let set = session
        .set_config("laptop", &s.agent_id, "effort", "high")
        .unwrap_err();
    assert_eq!(set.code, "protocol.capability_missing", "{set:?}");
    assert_eq!(
        set.params.get("capability").and_then(|p| p.value.as_ref()),
        Some(&v1::param_value::Value::Str("agent.set_config".into())),
        "{set:?}"
    );
    session.terminal_close(stream);
    session.stop_agent("laptop", &s.agent_id).unwrap();
    // Starting another one from the console: the machine lists what it can start, the project comes from the snapshot.
    let kinds = session.agent_kinds("laptop").unwrap();
    assert!(kinds.iter().any(|(k, _)| k == "adapted"), "{kinds:?}");
    let project = loop {
        let mut again = Session::connect(&console, "client-token").unwrap();
        if let Update::Snapshot(sn) = again.next(Duration::from_secs(2)) {
            if let Some(c) = sn.checkouts.first() {
                break c.project_id.clone();
            }
        }
        assert!(Instant::now() < end + Duration::from_secs(20), "no project");
    };
    let second = session.start_agent("laptop", &project, "adapted").unwrap();
    assert!(!second.is_empty() && second != s.agent_id, "{second}");
    drop(node);
}

#[test]
fn the_terminal_console_gives_a_machine_a_signed_grant_when_its_policy_asks_for_one() {
    use agora_node::control::Client;
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    use agora_tui::client::{Hub as ConsoleHub, Session, Update};
    use std::time::Duration as D;
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("console-grant");
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("shell.toml"),
        "kind = \"shell\"\ndisplay_name = \"Shell\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
    )
    .unwrap();
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    agora_node::approvals::trust_device(
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &device.id,
        &device.public_key_hex(),
    )
    .unwrap();
    // The owner's policy: stopping an agent through the hub needs a grant.
    std::fs::write(data.join("policy"), "signed_commands = agent.stop\n").unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: data,
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![repo],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    link.grants = Some(Arc::clone(&node.grants));
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    let mut local = Client::connect(&cfg.socket).unwrap();
    let started = local
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "shell".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
        panic!("not started");
    };

    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let end = Instant::now() + D::from_secs(20);
    let mut session = loop {
        let mut session = Session::connect(&console, "client-token").unwrap();
        if let Update::Snapshot(sn) = session.next(D::from_secs(2)) {
            if sn
                .agents
                .iter()
                .any(|a| a.agent_id == format!("laptop/{}", s.agent_id))
            {
                break session;
            }
        }
        assert!(Instant::now() < end, "the agent never reached the console");
        std::thread::sleep(D::from_millis(100));
    };
    // Refused until the owner allows it; a device the machine does not trust cannot allow it.
    assert_eq!(
        session.stop_agent("laptop", &s.agent_id),
        Err("approval.grant_required".to_string())
    );
    let scope = format!("agent:{}", s.agent_id);
    let commands = ["agent.stop", "agent.prompt", "terminal.input"];
    let (stranger, _) = agora_tui::device::Device::generate().unwrap();
    assert_eq!(
        session.grant("laptop", &stranger, &scope, &commands, D::from_secs(3600)),
        Err("approval.signature_invalid".to_string())
    );
    assert_eq!(
        session.stop_agent("laptop", &s.agent_id),
        Err("approval.grant_required".to_string())
    );
    // This console's own key can; then the same stop goes through.
    assert_eq!(
        session.grant("laptop", &device, &scope, &commands, D::from_secs(3600)),
        Ok(())
    );
    assert_eq!(session.stop_agent("laptop", &s.agent_id), Ok(()));
    drop(node);
}

#[test]
fn the_terminal_console_learns_that_typing_was_refused_for_want_of_a_grant() {
    use agora_node::control::Client;
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    use agora_tui::client::{Hub as ConsoleHub, Session, Update};
    use std::time::Duration as D;
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("console-typing-grant");
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("shell.toml"),
        "kind = \"shell\"\ndisplay_name = \"Shell\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
    )
    .unwrap();
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    agora_node::approvals::trust_device(
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &device.id,
        &device.public_key_hex(),
    )
    .unwrap();
    // The owner's policy: typing into a terminal through the hub needs a grant.
    std::fs::write(data.join("policy"), "signed_commands = terminal.input\n").unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: data,
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![repo],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    link.grants = Some(Arc::clone(&node.grants));
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    let mut local = Client::connect(&cfg.socket).unwrap();
    let started = local
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "shell".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
        panic!("not started");
    };
    // A second agent, whose typing stays refused.
    let other = local
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "shell".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(other)) = other.result else {
        panic!("not started");
    };

    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let end = Instant::now() + D::from_secs(20);
    let mut session = loop {
        let mut session = Session::connect(&console, "client-token").unwrap();
        if let Update::Snapshot(sn) = session.next(D::from_secs(2)) {
            if sn
                .agents
                .iter()
                .any(|a| a.agent_id == format!("laptop/{}", s.agent_id))
            {
                break session;
            }
        }
        assert!(Instant::now() < end, "the agent never reached the console");
        std::thread::sleep(D::from_millis(100));
    };
    let terminal = format!("t-{}", s.agent_id);
    let stream = session.terminal_open("laptop", &terminal).unwrap();
    // Each refusal names the terminal whose typing was refused (the console asks only for the agent in front).
    let refused_here =
        |r: Vec<agora_tui::client::Refused>, t: &str| r.iter().any(|r| r.is_for("laptop", t));
    // Typing is sent without waiting for an answer; the refusal is noticed all the same.
    session.terminal_input("laptop", &terminal, b"echo first-try\n");
    let end = Instant::now() + D::from_secs(10);
    while !refused_here(session.take_grant_wanted(), &terminal) {
        let _ = session.terminal_next(stream, D::from_millis(100));
        assert!(Instant::now() < end, "the refusal was never noticed");
    }
    // F1160: the console reads the link with `next` first on every turn; a refusal it reads is noticed too, so the console asks.
    session.terminal_input("laptop", &terminal, b"echo console-try\n");
    let end = Instant::now() + D::from_secs(10);
    while !refused_here(session.take_grant_wanted(), &terminal) {
        let _ = session.next(D::from_millis(100));
        assert!(
            Instant::now() < end,
            "the refusal read by the console's reader was never noticed"
        );
    }
    // Codex review of #796: a refusal that arrives while a stream opens (a tab opened in the turn the key was typed) is kept too.
    session.terminal_input("laptop", &terminal, b"echo while-opening\n");
    let reopened = session.terminal_open("laptop", &terminal).unwrap();
    session.terminal_close(reopened);
    let end = Instant::now() + D::from_secs(10);
    while !refused_here(session.take_grant_wanted(), &terminal) {
        let _ = session.next(D::from_millis(100));
        assert!(
            Instant::now() < end,
            "the refusal read while a stream opened was lost"
        );
    }
    // Codex review of #796: two terminals' refusals read before the console looks are both kept (it picks the one in front).
    // Gate: every typing answered (read), and only then looked at.
    let other_terminal = format!("t-{}", other.agent_id);
    session.terminal_input("laptop", &other_terminal, b"echo other-first\n");
    session.terminal_input("laptop", &terminal, b"echo this-second\n");
    let end = Instant::now() + D::from_secs(10);
    while session.typing_unanswered() > 0 {
        let _ = session.next(D::from_millis(100));
        assert!(Instant::now() < end, "the typing was never answered");
    }
    let both = session.take_grant_wanted();
    assert!(
        refused_here(both.clone(), &terminal) && refused_here(both.clone(), &other_terminal),
        "a refusal was replaced by another terminal's: {both:?}"
    );
    // Codex review of #796: a focus report or pointer motion the console passes on by itself is refused too, but asks nothing.
    session.terminal_report("laptop", &terminal, b"\x1b[I");
    session.terminal_report("laptop", &terminal, b"\x1b[<35;3;4M");
    let end = Instant::now() + D::from_secs(10);
    while session.typing_unanswered() > 0 {
        let _ = session.next(D::from_millis(100));
        assert!(Instant::now() < end, "the reports were never answered");
    }
    assert!(
        session.take_grant_wanted().is_empty(),
        "a refused report asked for a grant"
    );
    // After a grant the same typing reaches the shell.
    let scope = format!("agent:{}", s.agent_id);
    let commands = ["agent.stop", "agent.prompt", "terminal.input"];
    assert_eq!(
        session.grant("laptop", &device, &scope, &commands, D::from_secs(3600)),
        Ok(())
    );
    session.terminal_input("laptop", &terminal, b"echo second-try\n");
    let mut seen = String::new();
    let end = Instant::now() + D::from_secs(10);
    while !seen.contains("second-try") {
        if let agora_tui::client::TermEvent::Data(b) | agora_tui::client::TermEvent::Screen(b) =
            session.terminal_next(stream, D::from_millis(100))
        {
            seen.push_str(&String::from_utf8_lossy(&b));
        }
        assert!(
            Instant::now() < end,
            "typing after the grant never arrived: {seen}"
        );
    }
    assert!(session.take_grant_wanted().is_empty());
    // Codex review of #796 (fourth): typing the machine took is told too (the console's notice goes after the next accepted key).
    let end = Instant::now() + D::from_secs(10);
    while session.typing_unanswered() > 0 {
        let _ = session.next(D::from_millis(100));
        assert!(Instant::now() < end, "the typing was never answered");
    }
    assert!(session
        .take_typing_taken()
        .iter()
        .any(|(n, t, _)| n == "laptop" && *t == terminal));
    // Codex review of #796: the other agent's typing is refused, then typing into the allowed one is taken (its echo seen): the
    // refusal still names the other agent's terminal, never the one typed into last.
    session.terminal_input("laptop", &other_terminal, b"echo refused\n");
    session.terminal_input("laptop", &terminal, b"echo third-try\n");
    let mut seen = String::new();
    let end = Instant::now() + D::from_secs(10);
    while !seen.contains("third-try") {
        if let agora_tui::client::TermEvent::Data(b) | agora_tui::client::TermEvent::Screen(b) =
            session.terminal_next(stream, D::from_millis(100))
        {
            seen.push_str(&String::from_utf8_lossy(&b));
        }
        assert!(
            Instant::now() < end,
            "typing after the grant never arrived: {seen}"
        );
    }
    let end = Instant::now() + D::from_secs(10);
    let refused = loop {
        if let Some(r) = session.take_grant_wanted().pop() {
            break r;
        }
        let _ = session.next(D::from_millis(100));
        assert!(
            Instant::now() < end,
            "the other agent's refusal was never noticed"
        );
    };
    assert_eq!(refused.terminal_id, other_terminal);
    drop(node);
}

/// A free loopback port between 20000 and 30000, outside every system's ephemeral range (Linux 32768+, macOS and Windows 49152+), so no
/// `:0` bind of another test running at once is given it (t-832 F2290; the rule of `agora`'s `panelcmd` tests): each call starts its
/// search one further in this process's own 20 ports, and the port is bound and dropped to check that it is free right then.
fn quiet_port() -> u16 {
    static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let start = (std::process::id() % 500 * 20 + call) % 10_000;
    (0..10_000u32)
        // At most 29999, so the cast keeps every value.
        .map(|i| (20_000 + (start + i) % 10_000) as u16)
        .find(|p| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok())
        .expect("a free port between 20000 and 30000")
}

#[test]
fn a_node_keeps_working_without_the_hub_and_catches_up_when_it_appears() {
    let hub = hubside("server");
    // A port nobody listens on yet, so the node's first attempts are refused: a quiet one, never a freed `:0` one that another test's
    // listener can be given before this hub listens there (t-832 F2290).
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], quiet_port()));
    let home_late = tmp("late");
    let sink = sink_with_agent(&home_late, "server");
    let _link = spawn(Arc::clone(&sink), hub.link(addr)).unwrap();
    // Events keep being recorded locally while nobody listens.
    sink.node_resources("server", 1, 1, 0);
    std::thread::sleep(Duration::from_millis(800));
    assert!(hub.state.hub.view().0.nodes.is_empty());
    assert_eq!(sink.acked(), 0);

    hub.listen(&addr.to_string());
    wait("the backlog to arrive", || {
        hub.state.hub.view().0.agents.contains_key("server/agent-1")
    });
    wait("everything to be acknowledged", || {
        sink.acked() == sink.next_seq() - 1
    });
}

/// Found by running a real install over ssh: a machine that comes back under a known name with an empty data directory starts
/// numbering at 1, but the hub already acknowledged those numbers for the earlier life. Its first events were dropped as duplicates.
#[test]
fn a_node_that_returns_under_a_known_name_with_an_empty_data_dir_is_still_heard() {
    let hub = hubside("vps");
    let addr = hub.listen("127.0.0.1:0");
    // First life: five or more events reach the hub and are acknowledged.
    let home_returns_1 = tmp("returns-1");
    let first = sink_with_agent(&home_returns_1, "vps");
    first.node_resources("vps", 1, 1, 0);
    first.node_resources("vps", 2, 2, 0);
    let link = spawn(Arc::clone(&first), hub.link(addr)).unwrap();
    wait("the first life to be acknowledged", || {
        first.acked() >= 6 && first.acked() == first.next_seq() - 1
    });
    let acked_by_hub = first.acked();
    drop(link);

    // Second life: same name and certificate, a fresh data directory; it records two events and knows how to announce itself.
    let home_returns_2 = tmp("returns-2");
    let second = Arc::new(EventSink::open(&home_returns_2, "vps").unwrap());
    second.node_online("vps");
    second.checkout_discovered("vps", "reborn", Path::new("/work/reborn"));
    assert!(
        second.next_seq() <= acked_by_hub,
        "the test needs the hub to be ahead"
    );
    second.set_announcer(Box::new(|ev, how| {
        if how == Announce::Restart {
            ev.node_online("vps");
        }
        ev.checkout_discovered("vps", "reborn", Path::new("/work/reborn"));
    }));
    let _link = spawn(Arc::clone(&second), hub.link(addr)).unwrap();
    wait("the returning node's checkout to show up", || {
        hub.state
            .hub
            .view()
            .0
            .checkouts
            .values()
            .any(|(node, project, _)| node == "vps" && project == "reborn")
    });
    wait("everything to be acknowledged", || {
        second.acked() == second.next_seq() - 1
    });
}

/// ADR-0054 over the real transport: a node whose size cap dropped events the hub never saw used to end every connection in
/// `Stale` and retry forever. Now it says `SnapshotRequired`, the hub takes its oldest held event as the new base, records the
/// lost numbers (store and audit trail) and shows what the node announced as its present.
#[test]
fn a_node_that_lost_unacknowledged_events_resyncs_over_the_link() {
    let hub = hubside("burst");
    let addr = hub.listen("127.0.0.1:0");
    let home_burst = tmp("burst");
    let sink = Arc::new(EventSink::open_with_cap(&home_burst, "burst", 1200).unwrap());
    // Its start (`NodeOnline`, the first event) is among what the cap dropped, so the announcement is led by `NodeOnline` (ADR-0055).
    sink.set_announcer(Box::new(|ev, how| {
        if how == Announce::Restart {
            ev.node_online("burst");
        }
        ev.agent_launched(
            &AgentId::new("agent-now"),
            "proj",
            "burst",
            Path::new("/work/proj"),
            Path::new("/work/now"),
            "agent/now",
            "shell",
            true,
        );
    }));
    // Offline long enough that the cap dropped events the hub never saw.
    sink.node_online("burst");
    for i in 0..60 {
        sink.node_resources("burst", i, 0, 0);
    }
    let oldest = sink.oldest_retained();
    assert!(oldest > 1);
    let _link = spawn(Arc::clone(&sink), hub.link(addr)).unwrap();
    wait("the announced agent to show up", || {
        hub.state
            .hub
            .view()
            .0
            .agents
            .contains_key("burst/agent-now")
    });
    wait("everything to be acknowledged", || {
        sink.acked() == sink.next_seq() - 1
    });
    let store = hub.state.hub.store();
    let resyncs = store.resyncs().unwrap();
    assert_eq!(resyncs.len(), 1);
    let (producer, from, to, _) = &resyncs[0];
    assert_eq!((producer.as_str(), *from), ("burst", 1));
    // At least what was dropped offline; more if the announcement itself pushed older events out under the cap.
    assert!(*to >= oldest - 1, "{to} vs {oldest}");
    let audit = agora_hub::audit::Audit::new(store)
        .list(0, None, 50)
        .unwrap();
    assert!(audit.iter().any(|e| e.action == "node.resynced"
        && e.who == "hub"
        && e.node == "burst"
        && e.outcome == format!("1..={to}")));
    // From then on the link is ordinary.
    sink.node_resources("burst", 7, 7, 0);
    wait("a newer event", || {
        hub.state.hub.view().0.nodes["burst"].agents_running == 7
    });
}

#[test]
fn a_certificate_the_hub_does_not_know_never_gets_in() {
    let hub = hubside("honest");
    let addr = hub.listen("127.0.0.1:0");
    // A node holding a certificate from the same CA that the hub never enrolled (not in its device registry).
    let (key_pem, csr) = new_device_request().unwrap();
    let ca = hub.state.ca.as_ref().unwrap();
    let rogue = ca.issue_node("rogue", &csr).unwrap();
    let mut link = hub.link(addr);
    link.cert_pem = rogue.cert_pem;
    link.key_pem = key_pem;
    let home_rogue = tmp("rogue");
    let sink = sink_with_agent(&home_rogue, "rogue");
    let _l = spawn(Arc::clone(&sink), link).unwrap();
    std::thread::sleep(Duration::from_secs(2));
    assert!(hub.state.hub.view().0.nodes.is_empty());
    assert_eq!(sink.acked(), 0);
}

#[test]
fn a_signed_in_client_runs_a_command_on_a_node_through_the_hub() {
    // Routed commands run on the node's local socket, which this platform does not have yet.
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    use agora_protocol::frame::{kinds, STREAM_COMMANDS, STREAM_EVENTS};
    use agora_protocol::v1::{self, command_request, command_response};
    use agora_protocol::Frame;
    use prost::Message;

    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    // A real node: its control socket is what routed commands run on.
    let dir = tmp("routed");
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(dir.join("manifests")),
        projects: vec![],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    wait("the node to be online in the hub", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("laptop")
            .is_some_and(|n| n.online)
    });

    let mut client = hub.client(addr);
    let f = |stream, kind, payload| Frame {
        stream_id: stream,
        kind,
        seq: None,
        payload,
    };
    let answer = hub.rt.block_on(async {
        client
            .send(&f(
                STREAM_EVENTS,
                kinds::SUBSCRIBE,
                v1::Subscribe::default().encode_to_vec(),
            ))
            .await
            .unwrap();
        let req = v1::CommandRequest {
            request_id: "c1".into(),
            idempotency_key: String::new(),
            target_node: "laptop".into(),
            command: Some(command_request::Command::AgentList(v1::AgentList::default())),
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
    assert_eq!(answer.request_id, "c1");
    assert!(
        matches!(answer.result, Some(command_response::Result::Ok(_))),
        "{answer:?}"
    );
    drop(node);
}

async fn next_frame<S>(c: &mut agora_protocol::ws::Conn<S>) -> agora_protocol::Frame
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    tokio::time::timeout(Duration::from_secs(20), c.recv())
        .await
        .expect("timed out")
        .unwrap()
        .expect("closed")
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

#[test]
fn a_clients_terminal_is_relayed_through_the_hub_with_input_and_close() {
    // Routed commands run on the node's local socket, which this platform does not have yet.
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    use agora_protocol::frame::{kinds, STREAM_CLOSE, STREAM_COMMANDS, STREAM_EVENTS};
    use agora_protocol::v1::{self, command_ok, command_request, command_response};
    use agora_protocol::Frame;
    use prost::Message;

    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("relay");
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    std::fs::create_dir_all(dir.join("manifests")).unwrap();
    std::fs::write(
        dir.join("manifests/shell.toml"),
        "kind = \"shell\"\ndisplay_name = \"Shell\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(dir.join("manifests")),
        projects: vec![repo.clone()],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    wait("the node to be online in the hub", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("laptop")
            .is_some_and(|n| n.online)
    });

    let mut client = hub.client(addr);
    let f = |stream, kind, payload| Frame {
        stream_id: stream,
        kind,
        seq: None,
        payload,
    };
    let routed = |id: &str, command| {
        f(
            STREAM_COMMANDS,
            0,
            v1::CommandRequest {
                request_id: id.into(),
                idempotency_key: String::new(),
                target_node: "laptop".into(),
                command: Some(command),
            }
            .encode_to_vec(),
        )
    };
    hub.rt.block_on(async {
        client
            .send(&f(
                STREAM_EVENTS,
                kinds::SUBSCRIBE,
                v1::Subscribe::default().encode_to_vec(),
            ))
            .await
            .unwrap();
        // Start a shell agent on the node.
        client
            .send(&routed(
                "start",
                command_request::Command::AgentStart(v1::AgentStart {
                    project_id: "myproject".into(),
                    kind: "shell".into(),
                    ..Default::default()
                }),
            ))
            .await
            .unwrap();
        let terminal = loop {
            let fr = next_frame(&mut client).await;
            if (fr.stream_id, fr.kind) == (STREAM_COMMANDS, 1) {
                let r = v1::CommandResponse::decode(fr.payload.as_slice()).unwrap();
                match r.result {
                    Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::AgentStart(s)),
                    })) => break s.terminal_id,
                    other => panic!("start failed: {other:?}"),
                }
            }
        };
        // Subscribe on a stream of the client's choosing.
        client
            .send(&Frame {
                stream_id: 5,
                kind: 0,
                seq: None,
                payload: v1::CommandRequest {
                    request_id: "sub".into(),
                    idempotency_key: String::new(),
                    target_node: "laptop".into(),
                    command: Some(command_request::Command::TerminalSubscribe(
                        v1::TerminalSubscribe {
                            terminal_id: terminal.clone(),
                            format: String::new(),
                            history_lines: 0,
                        },
                    )),
                }
                .encode_to_vec(),
            })
            .await
            .unwrap();
        let mut saw_snapshot = false;
        let mut got_answer = false;
        while !(saw_snapshot && got_answer) {
            let fr = next_frame(&mut client).await;
            if fr.stream_id == 5 && fr.kind == 1 {
                saw_snapshot = true;
            } else if (fr.stream_id, fr.kind) == (STREAM_COMMANDS, 1) {
                let r = v1::CommandResponse::decode(fr.payload.as_slice()).unwrap();
                if r.request_id == "sub" {
                    assert!(
                        matches!(r.result, Some(command_response::Result::Ok(_))),
                        "{r:?}"
                    );
                    got_answer = true;
                }
            }
        }
        // Type into it (an ordinary routed command) and watch the output arrive on the stream.
        client
            .send(&routed(
                "in",
                command_request::Command::TerminalInput(v1::TerminalInput {
                    terminal_id: terminal.clone(),
                    data: b"echo relayed-$((20+22))\n".to_vec(),
                }),
            ))
            .await
            .unwrap();
        let mut out = Vec::new();
        while !String::from_utf8_lossy(&out).contains("relayed-42") {
            let fr = next_frame(&mut client).await;
            if fr.stream_id == 5 && fr.kind == 0 {
                out.extend_from_slice(&fr.payload);
            }
        }
        // Keystrokes arrive as one command each; the node must run them in the order they were sent, or typing scrambles. Their
        // answers reach the client in that order too (agent-188 saw a, c, b: the hub took ready answers out with `swap_remove`).
        out.clear();
        let typed = b"echo ordered-0123456789abcdefghijklmnopqrstuv\n";
        for (i, b) in typed.iter().enumerate() {
            client
                .send(&routed(
                    &format!("k{i}"),
                    command_request::Command::TerminalInput(v1::TerminalInput {
                        terminal_id: terminal.clone(),
                        data: vec![*b],
                    }),
                ))
                .await
                .unwrap();
        }
        let mut answered = Vec::new();
        while !String::from_utf8_lossy(&out).contains("ordered-0123456789abcdefghijklmnopqrstuv")
            || answered.len() < typed.len()
        {
            let fr = next_frame(&mut client).await;
            if fr.stream_id == 5 && fr.kind == 0 {
                out.extend_from_slice(&fr.payload);
            } else if (fr.stream_id, fr.kind) == (STREAM_COMMANDS, 1) {
                let r = v1::CommandResponse::decode(fr.payload.as_slice()).unwrap();
                assert!(
                    matches!(r.result, Some(command_response::Result::Ok(_))),
                    "{r:?}"
                );
                // The first input's answer ("in") may still be on its way.
                if r.request_id.starts_with('k') {
                    answered.push(r.request_id);
                }
            }
        }
        let sent: Vec<String> = (0..typed.len()).map(|i| format!("k{i}")).collect();
        assert_eq!(
            answered, sent,
            "answers in the order the keystrokes were sent"
        );
        // ADR-0100 Amendment A (t-4606): the window offers the word, the node publishes it, and a repaint asked for on the stream
        // comes back through the hub as the screen (with what was typed) and its size, behind the output already sent.
        client
            .send(&f(
                5,
                kinds::TERMINAL_REPAINT,
                v1::TerminalRepaint::default().encode_to_vec(),
            ))
            .await
            .unwrap();
        let screen = loop {
            let fr = next_frame(&mut client).await;
            if fr.stream_id == 5 && fr.kind == 1 {
                break fr;
            }
        };
        assert!(
            String::from_utf8_lossy(&screen.payload)
                .contains("ordered-0123456789abcdefghijklmnopqrstuv"),
            "the screen shows what was typed"
        );
        // The events stream can speak between the repaint and its size. Keep one deadline even if events keep coming.
        let size = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let frame = next_frame(&mut client).await;
                if frame.stream_id != STREAM_EVENTS {
                    break frame;
                }
            }
        })
        .await
        .expect("no size after the repaint");
        assert_eq!((size.stream_id, size.kind), (5, 2));
        // Closing the stream tells the node to stop writing on it.
        client.send(&f(5, STREAM_CLOSE, Vec::new())).await.unwrap();
    });
    drop(node);
}

/// ADR-0158 step 2: a connection to an adapter or ACP agent's mesh socket `socket`, carried from inside the agent's process tree by
/// the fake agent's `--relay-session` (its relay socket has the same file name in `r` beside the socket's folder), waiting up to
/// 20 s for the relay to open.
fn adapter_relay(socket: &Path) -> agora_platform::LocalStream {
    let name = socket.file_name().unwrap();
    let path = socket
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("r")
        .join(name);
    let end = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        match agora_platform::local_connect(&path) {
            Ok(c) => return c,
            Err(e) => {
                assert!(std::time::Instant::now() < end, "{}: {e}", path.display());
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

/// One JSON-RPC call on an agent's mesh socket; returns the `result` object.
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

#[test]
fn an_agent_messages_an_agent_on_another_node_through_the_hub_and_a_failure_comes_back_as_a_notice()
{
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    // Each machine's folder, removed when the test ends, after its node (bound before the hub and the nodes).
    let homes = std::cell::RefCell::new(Vec::<Tmp>::new());
    use agora_core::AgentId;
    use agora_mesh::broker::AgentInfo;
    use agora_node::uplink_client::MeshOut;
    let hub = hubside("alpha");
    let addr = hub.listen("127.0.0.1:0");
    let start = |name: &str, cert: String, key: String| {
        let dir = tmp(name);
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = agora_node::daemon::NodeConfig {
            resume_all: false,
            node_id: name.into(),
            socket: dir.join("c.sock"),
            data_dir: dir.join("data"),
            worktree_root: dir.join("wt"),
            manifests_dir: protected_manifests(dir.join("manifests")),
            projects: vec![],
            limits: Default::default(),
        };
        let node = agora_node::daemon::Node::start(&cfg).unwrap();
        let out = MeshOut::new();
        node.mesh.set_remote(out.clone());
        let mut link = hub.link(addr);
        (link.cert_pem, link.key_pem) = (cert, key);
        link.commands = Some(cfg.socket.clone());
        link.mesh_out = Some(out);
        link.mesh = Some(Arc::clone(&node.mesh));
        let up = spawn(Arc::clone(&node.events), link).unwrap();
        let agent = AgentId::new(if name == "alpha" { "a1" } else { "b1" });
        let socket = node
            .mesh
            .register(AgentInfo {
                id: agent.clone(),
                kind: "shell".into(),
                node: name.into(),
                project: "p".into(),
                label: String::new(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        homes.borrow_mut().push(dir);
        (node, up, agent, socket)
    };
    let (cert, key) = (hub.enroll("alpha"), hub.enroll("beta"));
    let (a, _ua, a1, a_sock) = start("alpha", cert.0, cert.1);
    let (b, _ub, b1, b_sock) = start("beta", key.0, key.1);
    for n in ["alpha", "beta"] {
        wait("a node to be online", || {
            hub.state
                .hub
                .view()
                .0
                .nodes
                .get(n)
                .is_some_and(|x| x.online)
        });
    }

    let mut conn = agora_platform::local_connect(&a_sock).unwrap();
    mcp(
        &mut conn,
        1,
        "initialize",
        serde_json::json!({"protocolVersion": "2025-03-26"}),
    );
    let call = |conn: &mut agora_platform::LocalStream, id, to: &str, body: &str| {
        mcp(
            conn,
            id,
            "tools/call",
            serde_json::json!({"name": "send_message", "arguments": {"to": to, "body": body, "refs": ["src/auth.rs", "commit:abc123"]}}),
        )
    };
    let sent = call(&mut conn, 2, "beta/b1", "hello from alpha");
    assert_ne!(sent["isError"], true, "{sent}");

    // It arrives in b1's inbox, from alpha/a1: the hub vouched for "alpha".
    wait("the message to arrive on the other node", || {
        !b.mesh
            .mesh()
            .lock()
            .unwrap()
            .inbox(&b1, None, 10)
            .unwrap()
            .is_empty()
    });
    let got = b.mesh.mesh().lock().unwrap().inbox(&b1, None, 10).unwrap();
    assert_eq!(
        (
            got[0].body.as_str(),
            got[0].provenance.from.as_str(),
            got[0].provenance.node.as_str()
        ),
        ("hello from alpha", "alpha/a1", "alpha")
    );
    // Its refs mean something on alpha only: they arrive with alpha's name in front.
    assert_eq!(got[0].refs, ["alpha:src/auth.rs", "alpha:commit:abc123"]);

    // ADR-0074: b1 answers it by its own inbox id; the answer reaches a1 naming alpha's id for the first message.
    let sent_id = serde_json::from_str::<serde_json::Value>(
        sent["content"][0]["text"].as_str().unwrap_or("{}"),
    )
    .ok()
    .and_then(|v| v["message_id"].as_str().map(str::to_string))
    .or_else(|| {
        sent["structuredContent"]["message_id"]
            .as_str()
            .map(str::to_string)
    })
    .expect("send_message answers with the message id");
    let mut b_conn = agora_platform::local_connect(&b_sock).unwrap();
    mcp(
        &mut b_conn,
        1,
        "initialize",
        serde_json::json!({"protocolVersion": "2025-03-26"}),
    );
    let answered = mcp(
        &mut b_conn,
        2,
        "tools/call",
        serde_json::json!({"name": "send_message", "arguments": {"to": "alpha/a1", "body": "pong", "reply_to": got[0].id}}),
    );
    assert_ne!(answered["isError"], true, "{answered}");
    wait("the answer to arrive on the first node", || {
        a.mesh
            .mesh()
            .lock()
            .unwrap()
            .inbox(&a1, None, 10)
            .unwrap()
            .iter()
            .any(|m| m.body == "pong")
    });
    let pong = a
        .mesh
        .mesh()
        .lock()
        .unwrap()
        .inbox(&a1, None, 10)
        .unwrap()
        .into_iter()
        .find(|m| m.body == "pong")
        .unwrap();
    assert_eq!(pong.reply_to.as_deref(), Some(sent_id.as_str()), "{pong:?}");
    let before = a
        .mesh
        .mesh()
        .lock()
        .unwrap()
        .inbox(&a1, None, 10)
        .unwrap()
        .len();

    // A node the hub does not know, and an agent the target does not have: the sender is told.
    call(&mut conn, 3, "nowhere/x", "lost");
    call(&mut conn, 4, "beta/ghost", "lost");
    wait("both failures to come back", || {
        a.mesh
            .mesh()
            .lock()
            .unwrap()
            .inbox(&a1, None, 10)
            .unwrap()
            .len()
            == before + 2
    });
    let notices: Vec<_> = a
        .mesh
        .mesh()
        .lock()
        .unwrap()
        .inbox(&a1, None, 10)
        .unwrap()
        .into_iter()
        .skip(before)
        .collect();
    assert!(notices.iter().all(|m| m.kind == "delivery_failed"));
    let codes: Vec<&str> = notices.iter().map(|m| m.body.as_str()).collect();
    assert!(
        codes.contains(&"node.unknown") && codes.contains(&"mesh.recipient_unknown"),
        "{codes:?}"
    );
}

/// #905 and #915, through real nodes and a real hub. One message between machines is recorded by both nodes (two `MessagePosted`
/// with their own ids: the sender's names the recipient `<node>/<agent>`, the receiver's names the sender so), which the window
/// folds into one row. A message to a machine that went offline with its agent comes back to the sender as `node.offline`.
#[test]
fn a_message_between_machines_is_recorded_by_both_and_one_to_a_stopped_machine_fails_with_node_offline(
) {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    // Each machine's folder, removed when the test ends, after its node (bound before the hub and the nodes).
    let homes = std::cell::RefCell::new(Vec::<Tmp>::new());
    use agora_core::AgentId;
    use agora_hub::store::EventStore;
    use agora_mesh::broker::AgentInfo;
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::v1::event::Body;
    use prost::Message as _;
    let hub = hubside("alpha");
    let addr = hub.listen("127.0.0.1:0");
    let start = |name: &str, cert: String, key: String| {
        let dir = tmp(&format!("offline-{name}"));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = agora_node::daemon::NodeConfig {
            resume_all: false,
            node_id: name.into(),
            socket: dir.join("c.sock"),
            data_dir: dir.join("data"),
            worktree_root: dir.join("wt"),
            manifests_dir: protected_manifests(dir.join("manifests")),
            projects: vec![],
            limits: Default::default(),
        };
        let node = agora_node::daemon::Node::start(&cfg).unwrap();
        let out = MeshOut::new();
        node.mesh.set_remote(out.clone());
        let mut link = hub.link(addr);
        (link.cert_pem, link.key_pem) = (cert, key);
        link.commands = Some(cfg.socket.clone());
        link.mesh_out = Some(out);
        link.mesh = Some(Arc::clone(&node.mesh));
        let up = spawn(Arc::clone(&node.events), link).unwrap();
        let agent = AgentId::new(if name == "alpha" { "a1" } else { "b1" });
        let socket = node
            .mesh
            .register(AgentInfo {
                id: agent.clone(),
                kind: "shell".into(),
                node: name.into(),
                project: "p".into(),
                label: String::new(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        homes.borrow_mut().push(dir);
        (node, up, agent, socket)
    };
    let (cert, key) = (hub.enroll("alpha"), hub.enroll("beta"));
    let (a, _ua, a1, a_sock) = start("alpha", cert.0, cert.1);
    let (b, ub, b1, _b_sock) = start("beta", key.0, key.1);
    for n in ["alpha", "beta"] {
        wait("a node to be online", || {
            hub.state
                .hub
                .view()
                .0
                .nodes
                .get(n)
                .is_some_and(|x| x.online)
        });
    }
    let mut conn = agora_platform::local_connect(&a_sock).unwrap();
    mcp(
        &mut conn,
        1,
        "initialize",
        serde_json::json!({"protocolVersion": "2025-03-26"}),
    );
    let send = |conn: &mut agora_platform::LocalStream, id, body: &str| {
        mcp(
            conn,
            id,
            "tools/call",
            serde_json::json!({"name": "send_message", "arguments": {"to": "beta/b1", "body": body}}),
        )
    };
    let sent = send(&mut conn, 2, "ping");
    assert_ne!(sent["isError"], true, "{sent}");
    wait("the message to arrive", || {
        !b.mesh
            .mesh()
            .lock()
            .unwrap()
            .inbox(&b1, None, 10)
            .unwrap()
            .is_empty()
    });
    // #905: both nodes record it; what the window gets is these two, which it shows as one row.
    let posted = || -> Vec<(String, String, String)> {
        hub.state
            .hub
            .store()
            .events_after(0, 10_000)
            .unwrap()
            .iter()
            .filter_map(|e| {
                let ev = agora_protocol::v1::Event::decode(e.payload.as_slice()).ok()?;
                match ev.body? {
                    Body::MessagePosted(m) if m.body == "ping" => {
                        Some((ev.producer_id, m.from_agent_id, m.to))
                    }
                    _ => None,
                }
            })
            .collect()
    };
    wait("both copies to reach the hub", || posted().len() == 2);
    let mut copies = posted();
    copies.sort();
    assert_eq!(
        copies,
        [
            ("alpha".into(), "a1".into(), "beta/b1".into()),
            ("beta".into(), "alpha/a1".into(), "b1".into()),
        ]
    );

    // #915: beta stops, and its agent ends with it. The hub records it offline; a message to that agent fails with a reason.
    drop(ub);
    drop(b);
    wait("beta to be offline", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("beta")
            .is_some_and(|x| !x.online)
    });
    let sent = send(&mut conn, 3, "are you there");
    assert_ne!(sent["isError"], true, "{sent}");
    let id =
        serde_json::from_str::<serde_json::Value>(sent["content"][0]["text"].as_str().unwrap())
            .unwrap()["message_id"]
            .as_str()
            .unwrap()
            .to_string();
    wait("the failure to come back", || {
        !a.mesh
            .mesh()
            .lock()
            .unwrap()
            .inbox(&a1, None, 10)
            .unwrap()
            .is_empty()
    });
    let notices = a.mesh.mesh().lock().unwrap().inbox(&a1, None, 10).unwrap();
    assert_eq!(
        notices
            .iter()
            .map(|m| (m.kind, m.body.as_str(), m.reply_to.as_deref()))
            .collect::<Vec<_>>(),
        [("delivery_failed", "node.offline", Some(id.as_str()))]
    );
}

/// ADR-0131's verification, end to end: an idle agent asks for the next task, the hub commits the claim, and the reply is lost (the
/// link is cut while the answer is held back); the hub then stops and starts again on the same database. Asked again, the node sends the
/// same sequence and the restarted hub gives the committed answer back (the same task, claimed once); a later ask, with a newer
/// sequence, gets the claim back as `existing`. One pickup is recorded and the task has one owner throughout.
#[test]
fn a_reply_lost_after_the_claim_is_committed_comes_back_from_the_hub_after_it_restarts() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    // Each machine's folder, removed when the test ends, after its node (bound before the hub and the nodes).
    let homes = std::cell::RefCell::new(Vec::<Tmp>::new());
    use agora_hub::store::EventStore;
    use agora_mesh::broker::AgentInfo;
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::v1;
    use prost::Message as _;
    use serde_json::{json, Value};
    use std::sync::atomic::Ordering::SeqCst;
    struct Run([u8; 16]);
    impl agora_node::mesh_server::TakeNextGate for Run {
        fn run(&self, _: &AgentId) -> Result<[u8; 16], &'static str> {
            Ok(self.0)
        }
    }
    let hub_dir = tmp("lost-reply-hub");
    std::fs::create_dir_all(&hub_dir).unwrap();
    let db = hub_dir.join("hub.db");
    let hub = hubside_on(
        "alpha",
        SqliteStore::open(&db).unwrap(),
        Ca::generate("hub ca").unwrap(),
    );
    let addr = hub.listen("127.0.0.1:0");
    // alpha reaches the hub through the relay, so its replies can be held and its link cut; beta (the board's second machine) dials it.
    let relay = relay(addr);
    let start = |name: &str, agent: &str, run: u8, to: SocketAddr, cert: (String, String)| {
        let dir = tmp(&format!("lost-reply-{name}"));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(
            dir.join("data").join(agora_node::daemon::POLICY_FILE),
            "mesh.take_next = true\n",
        )
        .unwrap();
        let cfg = agora_node::daemon::NodeConfig {
            resume_all: false,
            node_id: name.into(),
            socket: dir.join("c.sock"),
            data_dir: dir.join("data"),
            worktree_root: dir.join("wt"),
            manifests_dir: protected_manifests(dir.join("manifests")),
            projects: vec![],
            limits: Default::default(),
        };
        let node = agora_node::daemon::Node::start(&cfg).unwrap();
        node.mesh.set_take_next_gate(Arc::new(Run([run; 16])));
        let out = MeshOut::new();
        node.mesh.set_remote(out.clone());
        let mut link = hub.link(to);
        (link.cert_pem, link.key_pem) = cert;
        link.commands = Some(cfg.socket.clone());
        link.mesh_out = Some(out);
        link.mesh = Some(Arc::clone(&node.mesh));
        let up = spawn(Arc::clone(&node.events), link).unwrap();
        node.events
            .checkout_discovered(name, "p", Path::new("/work/p"));
        let id = AgentId::new(agent);
        node.events.agent_launched_with(
            &id,
            "p",
            name,
            Path::new("/work/p"),
            Path::new("/work/wt"),
            "agent/x",
            "shell",
            true,
            &Default::default(),
            Some([run; 16]),
        );
        let socket = node
            .mesh
            .register(AgentInfo {
                id: id.clone(),
                kind: "shell".into(),
                node: name.into(),
                project: "p".into(),
                label: String::new(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        let mut conn = agora_platform::local_connect(&socket).unwrap();
        mcp(
            &mut conn,
            1,
            "initialize",
            json!({"protocolVersion": "2025-03-26"}),
        );
        homes.borrow_mut().push(dir);
        (node, up, conn)
    };
    let (ca, cb) = (hub.enroll("alpha"), hub.enroll("beta"));
    let (_a, _ua, mut ac) = start("alpha", "a1", 1, relay.addr, ca);
    let (_b, _ub, _bc) = start("beta", "b1", 2, addr, cb);
    let call = |c: &mut agora_platform::LocalStream, name: &str, args: Value| -> Value {
        let r = mcp(c, 9, "tools/call", json!({"name": name, "arguments": args}));
        serde_json::from_str(r["content"][0]["text"].as_str().unwrap_or("null"))
            .unwrap_or(Value::Null)
    };
    let listed = |c: &mut agora_platform::LocalStream| {
        mcp(c, 2, "tools/list", json!({}))["tools"]
            .as_array()
            .is_some_and(|ts| ts.iter().any(|t| t["name"] == "task_take_next"))
    };
    let shared = |hub: &Hubside| {
        let (view, pos) = hub.state.hub.view();
        server::snapshot_of(&view, pos)
            .review_enabled_project_ids
            .contains(&"p".to_string())
    };
    for agent in ["alpha/a1", "beta/b1"] {
        wait(&format!("{agent} to reach the hub"), || {
            hub.state.hub.view().0.agents.contains_key(agent)
        });
    }
    wait("alpha lists task_take_next", || listed(&mut ac));
    hub.state.hub.store().enable_task_review("p").unwrap();
    wait("shared-board Review is enabled", || shared(&hub));
    hub.state
        .hub
        .task_pickup_set(&v1::TaskPickupSettingsSet {
            project_id: "p".into(),
            enabled: true,
            node_ids: vec!["alpha".into()],
            agent_kinds: vec!["shell".into()],
        })
        .unwrap();
    // The run asks once with nothing marked, so the node knows its sequence: the ask whose answer is lost below is then the claim
    // itself, not the node's first question for the committed sequence (whose answer would be held too, so no claim would be made).
    let first = call(&mut ac, "task_take_next", json!({}));
    assert_eq!(first["outcome"], "empty", "{first}");
    let created = call(&mut ac, "task_create", json!({"title": "take me once"}));
    let task = created["task_id"].as_str().unwrap().to_string();
    hub.state
        .hub
        .task_pickup_eligible_set(
            &v1::TaskPickupEligibleSet {
                project_id: "p".into(),
                task_id: task.clone(),
                eligible: true,
            },
            server::now_ms(),
        )
        .unwrap();
    let owner = |hub: &Hubside| {
        hub.state
            .hub
            .view()
            .0
            .tasks
            .get(&format!("p/{task}"))
            .map(|t| t.owner.clone())
            .unwrap_or_default()
    };
    std::thread::sleep(Duration::from_millis(1100));

    // The hub's answers to alpha are held; the claim is committed at the hub; then alpha's link is cut, so the answer never arrives.
    relay.hold.store(true, SeqCst);
    // A read the relay had already begun (at most 20 ms) ends before the ask.
    std::thread::sleep(Duration::from_millis(100));
    let lost = std::thread::scope(|s| {
        let asked = s.spawn(|| call(&mut ac, "task_take_next", json!({})));
        wait("the hub to commit the claim", || owner(&hub) == "alpha/a1");
        relay.cut();
        asked.join().unwrap()
    });
    assert_ne!(lost["outcome"], "claimed", "the answer was lost: {lost}");
    assert_eq!(
        lost["error"]["code"], "board.unavailable",
        "the agent is told the board could not be asked: {lost}"
    );

    // The hub stops and starts again on the same database, at the same address.
    let hub = hub.restarted(&db);
    assert_eq!(hub.listen(&addr.to_string()), addr);
    for node in ["alpha", "beta"] {
        wait(&format!("{node} to link to the restarted hub"), || {
            hub.state
                .hub
                .view()
                .0
                .nodes
                .get(node)
                .is_some_and(|n| n.online)
        });
    }
    wait("the board to be shared again", || shared(&hub));
    wait("alpha lists task_take_next again", || listed(&mut ac));
    assert_eq!(owner(&hub), "alpha/a1", "the claim survived the restart");
    std::thread::sleep(Duration::from_millis(1100));
    let again = call(&mut ac, "task_take_next", json!({}));
    assert_eq!(
        (again["outcome"].as_str(), again["task"]["task_id"].as_str()),
        (Some("claimed"), Some(task.as_str())),
        "the same sequence gets the committed answer: {again}"
    );
    std::thread::sleep(Duration::from_millis(1100));
    let later = call(&mut ac, "task_take_next", json!({}));
    assert_eq!(
        (later["outcome"].as_str(), later["task"]["task_id"].as_str()),
        (Some("existing"), Some(task.as_str())),
        "a newer sequence gets the claim back: {later}"
    );
    assert!(
        later["request_seq"].as_u64() > again["request_seq"].as_u64(),
        "{again} {later}"
    );
    let pickups = hub
        .state
        .hub
        .store()
        .events_after(0, 100_000)
        .unwrap()
        .iter()
        .filter(|e| {
            v1::Event::decode(e.payload.as_slice()).is_ok_and(|ev| {
                matches!(ev.body, Some(v1::event::Body::TaskPickedUp(ref p)) if p.task_id == task)
            })
        })
        .count();
    assert_eq!(pickups, 1, "one pickup, recorded once");
    assert_eq!(owner(&hub), "alpha/a1");
}

/// ADR-0131's verification, end to end with a real supervisor: an agent its node started through the holder takes a marked task; the
/// node stops (the agent keeps running) and starts again, taking the same run up again. While the node is away the claim and the run's
/// outcome row stay at the hub. The new node knows no sequence for the run, so it asks the hub for the committed one (sequence 0) and
/// goes on from it, one past it.
///
/// The claim stays the run's through the node's restart (ADR-0124 Amendment A, the maintainer's decision of 2026-11-29): the task is
/// never open meanwhile, and the agent asking again gets it back as `existing`, recorded as one pickup.
#[test]
fn a_run_taken_up_again_by_a_restarted_node_recovers_its_sequence() {
    // Where the build has the holder. Not on Windows, where a holder started under `cargo test` needs this whole process in the
    // supervisor's job first (`hold_node.rs`, `holder_here`), which the other tests here must not run in.
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED
        || !agora_platform::PTY_SUPPORTED
        || !agora_platform::HOLDER_BUILT
        || cfg!(windows)
    {
        return;
    }
    use agora_hub::store::EventStore;
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::v1;
    use agora_protocol::v1::{command_ok::Result as Ok_, command_request::Command as Cmd};
    use prost::Message as _;
    use serde_json::{json, Value};
    let hub = hubside("alpha");
    let addr = hub.listen("127.0.0.1:0");
    // alpha: a node with the holder, whose policy allows the tool, and an agent kind that waits.
    let root = tmp("reattach-take-next");
    // The holder and the agent outlive a node by design; they end with the test, passed or not.
    struct Leftovers(PathBuf, Arc<std::sync::atomic::AtomicU32>);
    impl Drop for Leftovers {
        fn drop(&mut self) {
            let agent = self.1.load(std::sync::atomic::Ordering::SeqCst);
            if agent != 0 {
                let _ = agora_platform::terminate_process(agent);
            }
            if let Some(holder) = std::fs::read_to_string(self.0.join("run/hold.pid"))
                .ok()
                .and_then(|t| t.split_whitespace().next()?.parse::<u32>().ok())
            {
                let _ = agora_platform::terminate_process(holder);
            }
        }
    }
    let agent_pid = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let _leftovers = Leftovers(root.clone(), Arc::clone(&agent_pid));
    for d in ["manifests", "data", "work"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    // ADR-0158: the fake agent says `up` and holds, and its relay carries the test's mesh connections from inside its own tree.
    std::fs::write(
        root.join("up.toml"),
        "[[frame]]\ntext = \"up\\n\"\ndelay_ms = 600000\n",
    )
    .unwrap();
    let k_launch = serde_json::to_string(&[
        fake_agent_bin::path(),
        "--script".into(),
        root.join("up.toml").to_string_lossy().into_owned(),
        "--relay".into(),
    ])
    .unwrap();
    std::fs::write(
        root.join("manifests/k.toml"),
        format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {k_launch}\n[mcp]\nmethod = \"cli_flag\"\npath = \".agora-mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\n"),
    )
    .unwrap();
    std::fs::write(
        root.join("data").join(agora_node::daemon::POLICY_FILE),
        "mesh.take_next = true\n",
    )
    .unwrap();
    // The node's lock names this process, as `hold_node.rs` does: the holder checks who starts it.
    agora_platform::ensure_private_dir(&root.join("run")).unwrap();
    let me = std::process::id();
    let started = agora_platform::process_start_time(me).unwrap();
    std::fs::write(root.join("run/node.lock"), format!("{me} {started} test\n")).unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "alpha".into(),
        socket: root.join("n.sock"),
        data_dir: root.join("data"),
        worktree_root: root.join("wt"),
        manifests_dir: protected_manifests(root.join("manifests")),
        projects: vec![],
        limits: Default::default(),
    };
    let holder = || agora_node::holder::HolderSetup {
        home: root.clone(),
        exe: env!("CARGO_BIN_EXE_agora").into(),
    };
    let linked = |node: &agora_node::daemon::Node, cert: Option<(String, String)>| {
        let out = MeshOut::new();
        node.mesh.set_remote(out.clone());
        let mut link = hub.link(addr);
        if let Some(cert) = cert {
            (link.cert_pem, link.key_pem) = cert;
        }
        link.commands = node.socket().map(Path::to_path_buf);
        link.mesh_out = Some(out);
        link.mesh = Some(Arc::clone(&node.mesh));
        spawn(Arc::clone(&node.events), link).unwrap()
    };
    let node = agora_node::daemon::Node::start_with_holder(&cfg, Some(holder())).unwrap();
    let up = linked(&node, None);
    let mut control = agora_node::control::Client::connect(node.socket().unwrap()).unwrap();
    let Some(Ok_::DirectoryInfo(info)) = control
        .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: root.join("work").to_string_lossy().into_owned(),
            create_project_id: false,
            authorization: None,
        }))
        .unwrap()
        .unwrap()
        .result
    else {
        panic!("inspect");
    };
    let Some(Ok_::AgentLaunch(launched)) = control
        .call(Cmd::AgentLaunch(v1::AgentLaunch {
            path: info.path.clone(),
            project_id: info.project_id.clone(),
            kind: "k".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    else {
        panic!("launch");
    };
    drop(control);
    let id = AgentId::new(launched.agent_id.clone());
    let owner_id = format!("alpha/{}", id.as_str());
    let project = info.project_id.clone();
    let held = |node: &agora_node::daemon::Node| {
        node.supervisor
            .lock()
            .unwrap()
            .held_agents()
            .0
            .contains(&id)
    };
    assert!(held(&node), "the agent runs in the holder");
    let pid = node
        .supervisor
        .lock()
        .unwrap()
        .agent_pids()
        .into_iter()
        .find(|(a, _)| *a == id)
        .map(|(_, p)| p)
        .unwrap();
    agent_pid.store(pid, std::sync::atomic::Ordering::SeqCst);
    // beta: the board's second machine with the project.
    let beta_dir = tmp("reattach-take-next-beta");
    let beta = agora_node::daemon::Node::start(&agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "beta".into(),
        socket: beta_dir.join("c.sock"),
        data_dir: beta_dir.join("data"),
        worktree_root: beta_dir.join("wt"),
        manifests_dir: protected_manifests(beta_dir.join("manifests")),
        projects: vec![],
        limits: Default::default(),
    })
    .unwrap();
    let _beta_up = linked(&beta, Some(hub.enroll("beta")));
    beta.events
        .checkout_discovered("beta", &project, Path::new("/work/p"));

    let connect = |node: &agora_node::daemon::Node| {
        let mut conn = relay_connect(&node.mesh.socket_path(&id));
        mcp(
            &mut conn,
            1,
            "initialize",
            json!({"protocolVersion": "2025-03-26"}),
        );
        conn
    };
    let call = |c: &mut agora_platform::LocalStream, name: &str, args: Value| -> Value {
        let r = mcp(c, 9, "tools/call", json!({"name": name, "arguments": args}));
        serde_json::from_str(r["content"][0]["text"].as_str().unwrap_or("null"))
            .unwrap_or(Value::Null)
    };
    let listed = |c: &mut agora_platform::LocalStream| {
        mcp(c, 2, "tools/list", json!({}))["tools"]
            .as_array()
            .is_some_and(|ts| ts.iter().any(|t| t["name"] == "task_take_next"))
    };
    let online = |node: &str| {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get(node)
            .is_some_and(|n| n.online)
    };
    wait("the agent to reach the hub", || {
        hub.state.hub.view().0.agents.contains_key(&owner_id)
    });
    let mut conn = connect(&node);
    wait("alpha lists task_take_next", || listed(&mut conn));
    hub.state.hub.store().enable_task_review(&project).unwrap();
    wait("shared-board Review is enabled", || {
        let (view, pos) = hub.state.hub.view();
        server::snapshot_of(&view, pos)
            .review_enabled_project_ids
            .contains(&project)
    });
    hub.state
        .hub
        .task_pickup_set(&v1::TaskPickupSettingsSet {
            project_id: project.clone(),
            enabled: true,
            node_ids: vec!["alpha".into()],
            agent_kinds: vec!["k".into()],
        })
        .unwrap();
    let created = call(&mut conn, "task_create", json!({"title": "take me"}));
    let task = created["task_id"].as_str().unwrap().to_string();
    hub.state
        .hub
        .task_pickup_eligible_set(
            &v1::TaskPickupEligibleSet {
                project_id: project.clone(),
                task_id: task.clone(),
                eligible: true,
            },
            server::now_ms(),
        )
        .unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    let first = call(&mut conn, "task_take_next", json!({}));
    assert_eq!(
        (first["outcome"].as_str(), first["task"]["task_id"].as_str()),
        (Some("claimed"), Some(task.as_str())),
        "{first}"
    );
    let committed = first["request_seq"].as_u64().unwrap();
    let run = node
        .supervisor
        .lock()
        .unwrap()
        .list()
        .into_iter()
        .find(|v| v.id == id)
        .and_then(|v| v.run_id)
        .unwrap();
    let row = || {
        agora_hub::task_pickup::outcome(
            hub.state.hub.store(),
            &agora_hub::task_pickup::outcome_key(&project, "alpha", &run),
        )
        .unwrap()
    };
    assert!(row().is_some());
    // The node records the holder before it goes; then it stops, and the agent keeps running.
    wait("the holder in the ledger", || {
        node.ledger
            .get(id.as_str())
            .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
    });
    drop(conn);
    drop(up);
    drop(node);
    wait("alpha to be offline", || !online("alpha"));
    let owner = || {
        hub.state
            .hub
            .view()
            .0
            .tasks
            .get(&format!("{project}/{task}"))
            .map(|t| t.owner.clone())
            .unwrap_or_default()
    };
    assert_eq!(owner(), owner_id, "a node away releases nothing");
    assert!(
        row().is_some(),
        "the run's outcome row stays while its node is away"
    );

    // The node starts again and takes the same run up.
    let node = agora_node::daemon::Node::start_with_holder(&cfg, Some(holder())).unwrap();
    assert!(held(&node), "the agent was taken up again");
    let again_run = node
        .supervisor
        .lock()
        .unwrap()
        .list()
        .into_iter()
        .find(|v| v.id == id)
        .and_then(|v| v.run_id);
    assert_eq!(again_run, Some(run), "the same run");
    let _up = linked(&node, None);
    wait("alpha to link again", || online("alpha"));
    let mut conn = connect(&node);
    wait("alpha lists task_take_next again", || listed(&mut conn));
    std::thread::sleep(Duration::from_millis(1100));
    assert_eq!(owner(), owner_id, "the node's start gave nothing back");
    let again = call(&mut conn, "task_take_next", json!({}));
    assert_eq!(
        again["request_seq"].as_u64(),
        Some(committed + 1),
        "the node went on from the hub's committed sequence: {again}"
    );
    assert_eq!(
        (again["outcome"].as_str(), again["task"]["task_id"].as_str()),
        (Some("existing"), Some(task.as_str())),
        "the run gets its claim back: {again}"
    );
    assert_eq!(owner(), owner_id);
    let released = hub
        .state
        .hub
        .store()
        .events_after(0, 100_000)
        .unwrap()
        .iter()
        .filter_map(
            |e| match v1::Event::decode(e.payload.as_slice()).ok()?.body? {
                v1::event::Body::TaskChanged(t) if t.task_id == task => Some(t.claimed_by_agent_id),
                _ => None,
            },
        )
        .skip_while(|o| o.is_empty())
        .any(|o| o.is_empty());
    assert!(!released, "the task was never open after it was claimed");
    let pickups = hub
        .state
        .hub
        .store()
        .events_after(0, 100_000)
        .unwrap()
        .iter()
        .filter(|e| {
            v1::Event::decode(e.payload.as_slice()).is_ok_and(|ev| {
                matches!(ev.body, Some(v1::event::Body::TaskPickedUp(ref p)) if p.task_id == task)
            })
        })
        .count();
    assert_eq!(pickups, 1, "one pickup");
}

/// ADR-0039: two nodes share a project, so tasks, leases and handoffs are decided on the hub's board.
/// ADR-0131 end to end: two machines whose policy allows `mesh.take_next` and a third whose does not, a real hub with the owner's
/// settings and a marked task. Only the allowed machines list the tool; two idle agents race for the one marked task and exactly one
/// gets it (the other is told none is waiting), the hub records the pickup with the winner's run, the winner asking again gets its claim
/// back, and the outcome row is the winner's run's on its own node.
#[test]
fn two_idle_agents_on_two_machines_race_for_one_marked_task_and_one_takes_it() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    // Each machine's folder, removed when the test ends, after its node (bound before the hub and the nodes).
    let homes = std::cell::RefCell::new(Vec::<Tmp>::new());
    use agora_mesh::broker::AgentInfo;
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::v1;
    use serde_json::{json, Value};
    struct Run([u8; 16]);
    impl agora_node::mesh_server::TakeNextGate for Run {
        fn run(&self, _: &AgentId) -> Result<[u8; 16], &'static str> {
            Ok(self.0)
        }
    }
    let hub = hubside("alpha");
    let addr = hub.listen("127.0.0.1:0");
    let start = |name: &str, agent: &str, run: u8, allowed: bool, cert: String, key: String| {
        let dir = tmp(&format!("pickup-{name}"));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        if allowed {
            std::fs::write(
                dir.join("data").join(agora_node::daemon::POLICY_FILE),
                "mesh.take_next = true\n",
            )
            .unwrap();
        }
        let cfg = agora_node::daemon::NodeConfig {
            resume_all: false,
            node_id: name.into(),
            socket: dir.join("c.sock"),
            data_dir: dir.join("data"),
            worktree_root: dir.join("wt"),
            manifests_dir: protected_manifests(dir.join("manifests")),
            projects: vec![],
            limits: Default::default(),
        };
        let node = agora_node::daemon::Node::start(&cfg).unwrap();
        // The agents here are announced, not supervised: the test names their runs as the supervisor would.
        node.mesh.set_take_next_gate(Arc::new(Run([run; 16])));
        let out = MeshOut::new();
        node.mesh.set_remote(out.clone());
        let mut link = hub.link(addr);
        (link.cert_pem, link.key_pem) = (cert, key);
        link.commands = Some(cfg.socket.clone());
        link.mesh_out = Some(out);
        // As the daemon wires it: the link says to the mesh what the hub agreed on, and offers what the node's policy allows.
        link.mesh = Some(Arc::clone(&node.mesh));
        let up = spawn(Arc::clone(&node.events), link).unwrap();
        node.events
            .checkout_discovered(name, "p", Path::new("/work/p"));
        let id = AgentId::new(agent);
        node.events.agent_launched_with(
            &id,
            "p",
            name,
            Path::new("/work/p"),
            Path::new("/work/wt"),
            "agent/x",
            "shell",
            true,
            &Default::default(),
            Some([run; 16]),
        );
        let socket = node
            .mesh
            .register(AgentInfo {
                id: id.clone(),
                kind: "shell".into(),
                node: name.into(),
                project: "p".into(),
                label: String::new(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        let mut conn = agora_platform::local_connect(&socket).unwrap();
        mcp(
            &mut conn,
            1,
            "initialize",
            json!({"protocolVersion": "2025-03-26"}),
        );
        homes.borrow_mut().push(dir);
        (node, up, conn)
    };
    let (ca, cb, cc) = (hub.enroll("alpha"), hub.enroll("beta"), hub.enroll("gamma"));
    let (_a, _ua, mut ac) = start("alpha", "a1", 1, true, ca.0, ca.1);
    let (_b, _ub, mut bc) = start("beta", "b1", 2, true, cb.0, cb.1);
    let (_c, _uc, mut cc) = start("gamma", "c1", 3, false, cc.0, cc.1);
    for agent in ["alpha/a1", "beta/b1", "gamma/c1"] {
        wait(&format!("{agent} to reach the hub"), || {
            hub.state.hub.view().0.agents.contains_key(agent)
        });
    }
    let names = |c: &mut agora_platform::LocalStream| -> Vec<String> {
        mcp(c, 2, "tools/list", json!({}))["tools"]
            .as_array()
            .map(|ts| {
                ts.iter()
                    .filter_map(|t| t["name"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let listed =
        |c: &mut agora_platform::LocalStream| names(c).iter().any(|n| n == "task_take_next");
    wait("the allowed machines list task_take_next", || {
        listed(&mut ac) && listed(&mut bc)
    });
    assert!(
        !listed(&mut cc),
        "a machine whose policy does not allow it never lists it"
    );

    let call = |c: &mut agora_platform::LocalStream, name: &str, args: Value| -> Value {
        let r = mcp(c, 9, "tools/call", json!({"name": name, "arguments": args}));
        serde_json::from_str(r["content"][0]["text"].as_str().unwrap_or("null"))
            .unwrap_or(Value::Null)
    };
    hub.state.hub.store().enable_task_review("p").unwrap();
    wait("shared-board Review is enabled", || {
        let (view, pos) = hub.state.hub.view();
        server::snapshot_of(&view, pos)
            .review_enabled_project_ids
            .contains(&"p".to_string())
    });
    hub.state
        .hub
        .task_pickup_set(&v1::TaskPickupSettingsSet {
            project_id: "p".into(),
            enabled: true,
            node_ids: vec!["alpha".into(), "beta".into(), "gamma".into()],
            agent_kinds: vec!["shell".into()],
        })
        .unwrap();
    let off = call(&mut ac, "task_take_next", json!({}));
    assert_eq!(off["outcome"], "empty", "nothing marked yet: {off}");
    let created = call(&mut ac, "task_create", json!({"title": "take me"}));
    let task = created["task_id"].as_str().unwrap().to_string();
    hub.state
        .hub
        .task_pickup_eligible_set(
            &v1::TaskPickupEligibleSet {
                project_id: "p".into(),
                task_id: task.clone(),
                eligible: true,
            },
            server::now_ms(),
        )
        .unwrap();
    // Wait a second so neither run's per-second limit holds from the ask above.
    std::thread::sleep(Duration::from_millis(1100));
    let (ra, rb) = std::thread::scope(|s| {
        let a = s.spawn(|| call(&mut ac, "task_take_next", json!({})));
        let b = s.spawn(|| call(&mut bc, "task_take_next", json!({})));
        (a.join().unwrap(), b.join().unwrap())
    });
    let outcomes = [
        ra["outcome"].as_str().unwrap_or("?"),
        rb["outcome"].as_str().unwrap_or("?"),
    ];
    let mut sorted = outcomes;
    sorted.sort_unstable();
    assert_eq!(sorted, ["claimed", "empty"], "{ra} {rb}");
    let (winner, run, conn) = if outcomes[0] == "claimed" {
        ("alpha", 1u8, &mut ac)
    } else {
        ("beta", 2u8, &mut bc)
    };
    let won = if outcomes[0] == "claimed" { &ra } else { &rb };
    assert_eq!(won["task"]["task_id"].as_str(), Some(task.as_str()));
    assert_eq!(
        won["task"]["owner"].as_str(),
        Some(format!("{winner}/{}", if winner == "alpha" { "a1" } else { "b1" }).as_str())
    );
    let picked = hub.state.hub.view().0.tasks[&format!("p/{task}")].clone();
    assert_eq!(
        picked.owner,
        format!("{winner}/{}", if winner == "alpha" { "a1" } else { "b1" })
    );
    let row = agora_hub::task_pickup::outcome(
        hub.state.hub.store(),
        &agora_hub::task_pickup::outcome_key("p", winner, &[run; 16]),
    )
    .unwrap()
    .unwrap();
    assert_eq!(row.result["outcome"], "claimed");
    std::thread::sleep(Duration::from_millis(1100));
    let again = call(conn, "task_take_next", json!({}));
    assert_eq!(
        (again["outcome"].as_str(), again["task"]["task_id"].as_str()),
        (Some("existing"), Some(task.as_str())),
        "{again}"
    );
    // gamma's agent cannot use it even by name.
    let refused = mcp(
        &mut cc,
        10,
        "tools/call",
        json!({"name": "task_take_next", "arguments": {}}),
    );
    assert!(
        refused["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .contains("node_policy"),
        "{refused}"
    );
}

#[test]
fn agents_on_two_nodes_share_a_board_claims_leases_and_handoffs_and_it_fails_closed_without_the_hub(
) {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    // Each machine's folder, removed when the test ends, after its node (bound before the hub and the nodes).
    let homes = std::cell::RefCell::new(Vec::<Tmp>::new());
    use agora_mesh::broker::AgentInfo;
    use agora_node::uplink_client::MeshOut;
    use serde_json::{json, Value};
    let hub = hubside("alpha");
    let addr = hub.listen("127.0.0.1:0");
    let start = |name: &str, agent: &str, project: &str, cert: String, key: String| {
        // Each agent's run, as the supervisor would name it: with its mesh on the link a node offers the durable handoff (ADR-0109),
        // and the hub hands a task only to a receiver whose run it knows (t-3086).
        let run = [name.len() as u8; 16];
        let dir = tmp(&format!("board-{name}"));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = agora_node::daemon::NodeConfig {
            resume_all: false,
            node_id: name.into(),
            socket: dir.join("c.sock"),
            data_dir: dir.join("data"),
            worktree_root: dir.join("wt"),
            manifests_dir: protected_manifests(dir.join("manifests")),
            projects: vec![],
            limits: Default::default(),
        };
        let node = agora_node::daemon::Node::start(&cfg).unwrap();
        let out = MeshOut::new();
        node.mesh.set_remote(out.clone());
        let mut link = hub.link(addr);
        (link.cert_pem, link.key_pem) = (cert, key);
        link.commands = Some(cfg.socket.clone());
        link.mesh_out = Some(out);
        link.mesh = Some(Arc::clone(&node.mesh));
        let up = spawn(Arc::clone(&node.events), link).unwrap();
        node.events
            .checkout_discovered(name, project, Path::new("/work/p"));
        let id = AgentId::new(agent);
        node.events.agent_launched_with(
            &id,
            project,
            name,
            Path::new("/work/p"),
            Path::new("/work/wt"),
            "agent/x",
            "shell",
            true,
            &Default::default(),
            Some(run),
        );
        let socket = node
            .mesh
            .register(AgentInfo {
                id: id.clone(),
                kind: "shell".into(),
                node: name.into(),
                project: project.into(),
                label: String::new(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        let mut conn = agora_platform::local_connect(&socket).unwrap();
        mcp(
            &mut conn,
            1,
            "initialize",
            json!({"protocolVersion": "2025-03-26"}),
        );
        homes.borrow_mut().push(dir);
        (node, up, id, conn)
    };
    let (ca, cb) = (hub.enroll("alpha"), hub.enroll("beta"));
    let (a, ua, _a1, mut ac) = start("alpha", "a1", "p", ca.0.clone(), ca.1.clone());
    let (b, _ub, b1, mut bc) = start("beta", "b1", "p", cb.0, cb.1);
    // A project only alpha has: it never reaches the board.
    let (_solo, _us, _s1, mut sc) = {
        let (c2, k2) = hub.enroll("solo");
        start("solo", "s1", "only-here", c2, k2)
    };
    for (node, agent) in [
        ("alpha", "alpha/a1"),
        ("beta", "beta/b1"),
        ("solo", "solo/s1"),
    ] {
        wait(
            &format!("{node} and {agent} to reach the hub: {:?}", {
                let (v, _) = hub.state.hub.view();
                (
                    v.nodes.keys().cloned().collect::<Vec<_>>(),
                    v.agents.keys().cloned().collect::<Vec<_>>(),
                )
            }),
            || {
                let (v, _) = hub.state.hub.view();
                v.nodes.get(node).is_some_and(|n| n.online) && v.agents.contains_key(agent)
            },
        );
    }
    let call = |c: &mut agora_platform::LocalStream, name: &str, args: Value| -> (Value, bool) {
        let r = mcp(c, 9, "tools/call", json!({"name": name, "arguments": args}));
        let text = r["content"][0]["text"]
            .as_str()
            .unwrap_or("null")
            .to_string();
        (
            serde_json::from_str(&text).unwrap_or(Value::Null),
            r["isError"] == true,
        )
    };

    // A task made on alpha is on beta's board; only one of two claims wins.
    let (t, err) = call(
        &mut ac,
        "task_create",
        json!({"title": "port the parser", "depends_on": []}),
    );
    assert!(!err, "{t}");
    let tid = t["task_id"].as_str().unwrap().to_string();
    let (list, _) = call(&mut bc, "task_list", json!({}));
    assert_eq!(list[0]["title"], "port the parser", "{list}");
    let (_, first) = call(&mut bc, "task_claim", json!({"task_id": tid}));
    let (lost, second) = call(&mut ac, "task_claim", json!({"task_id": tid}));
    assert!(!first && second, "{lost}");
    assert_eq!(lost["error"]["code"], "task.not_open");

    // Leases are exclusive across nodes, and name who holds the path.
    let (l, err) = call(
        &mut ac,
        "lease_acquire",
        json!({"paths": ["src/x.rs"], "ttl_s": 60}),
    );
    assert!(!err, "{l}");
    let (held, err) = call(
        &mut bc,
        "lease_acquire",
        json!({"paths": ["src/x.rs", "src/y.rs"], "ttl_s": 60}),
    );
    assert!(err);
    assert_eq!(held["error"]["code"], "lease.held");
    assert_eq!(held["error"]["params"]["holder_agent_id"], "alpha/a1");
    // All or nothing: the failed batch did not leave src/y.rs locked.
    let (y, err) = call(
        &mut ac,
        "lease_acquire",
        json!({"paths": ["src/y.rs"], "ttl_s": 60}),
    );
    assert!(!err, "{y}");
    let (_, err) = call(&mut ac, "lease_release", json!({"lease_id": l["lease_id"]}));
    assert!(!err);
    let (_, err) = call(
        &mut bc,
        "lease_acquire",
        json!({"paths": ["src/x.rs"], "ttl_s": 60}),
    );
    assert!(!err);

    // A handoff moves the task and tells the receiver, in one step; to a node that is gone it changes nothing.
    let (_, err) = call(
        &mut bc,
        "handoff",
        json!({"to": "alpha/a1", "task_id": tid, "summary": "parser is yours", "refs": ["src/parser.rs"]}),
    );
    assert!(!err);
    let (list, _) = call(&mut ac, "task_list", json!({"status": "claimed"}));
    assert_eq!(list[0]["owner"], "alpha/a1", "{list}");
    // ADR-0109: the hub hands the task over as a durable delivery to the receiver's run. Its delivery to a supervised agent and
    // that agent's inbox are `two_fake_agents_on_different_nodes_use_the_durable_handoff`'s; these agents have no supervisor.
    wait("the hub's delivery of the handoff to alpha/a1", || {
        let (view, pos) = hub.state.hub.view();
        server::snapshot_of(&view, pos)
            .task_handoff_deliveries
            .iter()
            .any(|d| d.task_id == tid && d.receiver_agent_id == "alpha/a1")
    });
    // t-3146: the hub's refusal reaches the agent as the hub's code with its parameters, not as the board being unavailable.
    let (e, err) = call(
        &mut ac,
        "handoff",
        json!({"to": "beta/b1/x", "task_id": tid, "summary": "yours"}),
    );
    assert!(err, "{e}");
    assert_eq!(
        e["error"],
        json!({"code": "protocol.invalid_message", "params": {"field": "to"}}),
        "{e}"
    );

    // A `#channel` message reaches the project's agents on the other node, from the sender, with the channel's name.
    let (_, err) = call(
        &mut ac,
        "send_message",
        json!({"to": "#dev", "body": "who has the parser?", "refs": ["src/parser.rs"]}),
    );
    assert!(!err);
    wait("the channel message on the other node", || {
        !b.mesh
            .mesh()
            .lock()
            .unwrap()
            .inbox(&b1, None, 10)
            .unwrap()
            .is_empty()
    });
    let got = b.mesh.mesh().lock().unwrap().inbox(&b1, None, 10).unwrap();
    assert_eq!(got.last().unwrap().body, "[#dev] who has the parser?");
    assert_eq!(got.last().unwrap().provenance.from.as_str(), "alpha/a1");

    // A project on one node is untouched by the board.
    let (t, err) = call(
        &mut sc,
        "task_create",
        json!({"title": "local", "depends_on": []}),
    );
    assert!(!err, "{t}");
    let (list, _) = call(&mut sc, "task_list", json!({}));
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["owner"], Value::Null);

    // `mesh.remote` turned off on a node that knows the project is shared: the board is not reachable and local state is not used.
    a.mesh.set_remote_allowed(false);
    let (e, err) = call(
        &mut ac,
        "lease_acquire",
        json!({"paths": ["src/z.rs"], "ttl_s": 60}),
    );
    assert!(err && e["error"]["code"] == "board.unavailable", "{e}");

    // Without the hub a shared project's board fails closed and says so; the agent's own tools keep working.
    drop(ua);
    let (e, err) = call(&mut ac, "task_list", json!({}));
    assert!(err, "{e}");
    assert_eq!(e["error"]["code"], "board.unavailable");
    let (_, err) = call(&mut ac, "inbox", json!({}));
    assert!(!err);
    drop((a, b, b1));
}

/// t-6322 (ADR-0167 Amendment B, step 2b-2b) over the real hub uplink: an agent on another node that ended by itself is kept
/// dormant by its node, which tells the hub `resume`; a task handed to it on the shared board is held for it and delivered to its
/// node for its run that ended, and the handoff resumes it there, the task still its own.
#[test]
fn a_task_handed_to_an_ended_agent_on_another_node_resumes_it() {
    use agora_node::control::Client;
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::v1::{self, command_ok, command_request};
    use serde_json::{json, Value};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let fake = fake_agent_bin::path_buf();
    let hub = hubside("dormant-giver");
    let addr = hub.listen("127.0.0.1:0");
    let project = agora_core::ProjectId::portable("06ab78a2-d589-4494-8a79-4d505677ef3c").unwrap();
    let launch = |cfg: &agora_node::daemon::NodeConfig, name: &str, folder: &Path, kind: &str| {
        let launched = Client::connect(&cfg.socket)
            .unwrap()
            .call(command_request::Command::AgentLaunch(v1::AgentLaunch {
                path: agora_node::directory::inspect(&folder.to_string_lossy(), name, false)
                    .unwrap()
                    .0
                    .path,
                project_id: project.to_string(),
                kind: kind.into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap();
        let Some(command_ok::Result::AgentLaunch(launched)) = launched.result else {
            panic!("agent launch must return its ID");
        };
        AgentId::new(launched.agent_id)
    };
    // `kind`: `adapted` (an adapter agent, its mesh reached through its relay) or `once` (a terminal agent that ends by itself when its script finishes).
    let start = |name: &str, dir: PathBuf, kind: &str| {
        let manifests = dir.join("manifests");
        let folder = dir.join("repo");
        std::fs::create_dir_all(&manifests).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(dir.join("data")).unwrap();
        // Any sender's direct item resumes an agent here that ended by itself.
        std::fs::write(dir.join("data/policy"), "mesh.wake_resume = any\n").unwrap();
        std::fs::write(
            folder.join(agora_node::directory::METADATA),
            r#"{"project_id":"06ab78a2-d589-4494-8a79-4d505677ef3c"}"#,
        )
        .unwrap();
        std::fs::write(
            manifests.join("ad.toml"),
            format!(
                "kind = \"adapted\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\", \"--relay-session\"]\n",
                fake.to_string_lossy(),
            ),
        )
        .unwrap();
        let script = dir.join("once-script.toml");
        std::fs::write(
            &script,
            format!(
                "[[frame]]\ntext='done'\nwait_file={:?}\n",
                dir.join("finish").to_string_lossy()
            ),
        )
        .unwrap();
        std::fs::write(
            manifests.join("once.toml"),
            format!(
                "kind = \"once\"\ndisplay_name = \"O\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [{:?}, \"--script\", {:?}]\n[mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{{socket}}\"\n",
                fake.to_string_lossy(),
                script.to_string_lossy(),
            ),
        )
        .unwrap();
        let cfg = agora_node::daemon::NodeConfig {
            resume_all: false,
            node_id: name.into(),
            socket: dir.join("c.sock"),
            data_dir: dir.join("data"),
            worktree_root: dir.join("wt"),
            manifests_dir: protected_manifests(manifests),
            projects: vec![],
            limits: Default::default(),
        };
        let node = agora_node::daemon::Node::start(&cfg).unwrap();
        let cert = hub.enroll(name);
        let out = MeshOut::new();
        node.mesh.set_remote(out.clone());
        let mut link = hub.link(addr);
        (link.cert_pem, link.key_pem) = cert;
        link.commands = Some(cfg.socket.clone());
        link.mesh = Some(Arc::clone(&node.mesh));
        link.mesh_out = Some(out);
        let uplink = spawn(Arc::clone(&node.events), link).unwrap();
        node.events
            .checkout_discovered(name, &project.to_string(), &folder);
        let id = launch(&cfg, name, &folder, kind);
        let conn = (kind == "adapted").then(|| {
            let mut conn = adapter_relay(&node.mesh.socket_path(&id));
            mcp(
                &mut conn,
                1,
                "initialize",
                json!({"protocolVersion": "2025-03-26"}),
            );
            conn
        });
        (node, uplink, id, conn, cfg)
    };
    let giver_home = tmp("dormant-giver");
    let receiver_home = tmp("dormant-receiver");
    let (_giver, _giver_link, giver_id, from, _) =
        start("dormant-giver", giver_home.to_path_buf(), "adapted");
    let mut from = from.unwrap();
    let (receiver_node, _receiver_link, receiver_id, _, cfg) =
        start("dormant-receiver", receiver_home.to_path_buf(), "once");
    let receiver = format!("dormant-receiver/{}", receiver_id.as_str());
    wait("both agents known to the hub", || {
        let view = hub.state.hub.view().0;
        view.agents.contains_key(&receiver)
            && view
                .agents
                .contains_key(&format!("dormant-giver/{}", giver_id.as_str()))
    });
    let call = |c: &mut agora_platform::LocalStream, tool, args| {
        let result = mcp(c, 2, "tools/call", json!({"name":tool, "arguments":args}));
        assert_ne!(result["isError"], true, "{result}");
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{result}"));
        serde_json::from_str::<Value>(text).unwrap()
    };
    let task = call(&mut from, "task_create", json!({"title":"port the parser"}))["task_id"]
        .as_str()
        .unwrap()
        .to_string();
    call(&mut from, "task_claim", json!({"task_id":task}));
    // The receiver's session ends by itself (its script is over): its node keeps it dormant and tells the hub `resume`.
    std::fs::write(receiver_home.join("finish"), b"").unwrap();
    wait("the receiver dormant on its node", || {
        receiver_node.mesh.is_dormant(&receiver_id)
    });
    wait("the hub told it wakes on mail", || {
        hub.state
            .hub
            .view()
            .0
            .agents
            .get(&receiver)
            .is_some_and(|a| !a.running && a.mesh_reach == "resume")
    });
    // Keep the new run alive through the assertions. A second agent on the same node lets us observe a real
    // reach sample while the receiver has rejoined the mesh but its process has not been put back yet.
    std::fs::write(
        receiver_home.join("once-script.toml"),
        "[[frame]]\ntext='ready'\ninput=true\n",
    )
    .unwrap();
    let probe = launch(
        &cfg,
        "dormant-receiver",
        &receiver_home.join("repo"),
        "once",
    );
    let probe_key = format!("dormant-receiver/{}", probe.as_str());
    let mut conn = agora_platform::local_connect(&receiver_node.mesh.socket_path(&probe)).unwrap();
    mcp(
        &mut conn,
        1,
        "initialize",
        json!({"protocolVersion": "2025-03-26"}),
    );
    wait("the other agent can receive mail", || {
        hub.state
            .hub
            .view()
            .0
            .agents
            .get(&probe_key)
            .is_some_and(|a| a.mesh_reach == "unread")
    });
    let mesh = Arc::clone(&receiver_node.mesh);
    let state = Arc::clone(&hub.state);
    receiver_node
        .supervisor
        .lock()
        .unwrap()
        .set_spawn_hook(Arc::new(move || {
            mesh.set_standby([probe.clone()].into_iter().collect());
            wait("a reach sample during resume", || {
                state.hub.view().0.agents[&probe_key].mesh_reach == "wake"
            });
        }));
    call(
        &mut from,
        "handoff",
        json!({"task_id":task, "to":receiver, "summary":"port the parser"}),
    );
    assert_eq!(
        hub.state.hub.view().0.tasks[&format!("{project}/{task}")].owner,
        receiver,
        "held for it"
    );
    // Delivered to its node for the run that ended, and it resumes it (after the 20 s grace).
    let audit = cfg.data_dir.join(agora_node::mesh_notice::AUDIT_FILE);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(90);
    while !std::fs::read_to_string(&audit)
        .unwrap_or_default()
        .contains(&format!(
            "mesh_resume {} count=1 resumed",
            receiver_id.as_str()
        ))
    {
        assert!(
            std::time::Instant::now() < end,
            "no resume: {}",
            std::fs::read_to_string(&audit).unwrap_or_default()
        );
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    // The handoff is its own, kept durably on its node (for the run that ended, carried into the one resumed).
    assert!(
        std::fs::read_dir(cfg.data_dir.join("handoffs"))
            .unwrap()
            .flatten()
            .any(|f| f.path().extension().is_some_and(|ext| ext == "handoff")),
        "the handoff kept on its node"
    );
    // The local audit can precede the hub's AgentStarted. Check ownership on the new run itself.
    wait("the hub saw the resumed run", || {
        hub.state.hub.view().0.agents[&receiver].running
    });
    let view = hub.state.hub.view().0;
    assert!(view.agents[&receiver].running);
    assert_eq!(
        view.tasks[&format!("{project}/{task}")].owner,
        receiver,
        "still its own"
    );
    assert!(view.agents[&receiver].carried_since.is_some());
}

/// ADR-0109 over the real hub uplink and the node's MCP and durable inbox paths.
#[test]
fn two_fake_agents_on_different_nodes_use_the_durable_handoff() {
    durable_handoff_over_uplink(false);
}

#[cfg(unix)]
#[test]
fn a_pending_handoff_reaches_the_same_agent_after_its_node_reattaches_to_the_holder() {
    durable_handoff_over_uplink(true);
}

fn durable_handoff_over_uplink(reattach: bool) {
    use agora_node::control::Client;
    use agora_node::holder::HolderSetup;
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::v1::{self, command_ok, command_request};
    use serde_json::{json, Value};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let fake = fake_agent_bin::path_buf();
    let suffix = if reattach { "-held" } else { "" };
    let hub = hubside("durable-giver");
    let addr = hub.listen("127.0.0.1:0");
    let project = agora_core::ProjectId::portable("06ab78a2-d589-4494-8a79-4d505677ef3b").unwrap();
    // Only a holder whose pid and start time still match this test's role file is stopped.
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
        }
    }
    let giver_home = tmp(&format!("durable-giver{suffix}"));
    let receiver_home = tmp(&format!("durable-receiver{suffix}"));
    let _cleanup = HolderCleanup(receiver_home.clone());
    let held = reattach.then(|| {
        let run = receiver_home.join("run");
        agora_platform::ensure_private_dir(&run).unwrap();
        let pid = std::process::id();
        let started = agora_platform::process_start_time(pid).unwrap();
        std::fs::write(run.join("node.lock"), format!("{pid} {started} test\n")).unwrap();
        HolderSetup {
            home: receiver_home.clone(),
            exe: env!("CARGO_BIN_EXE_agora").into(),
        }
    });
    let connect = |node: &agora_node::daemon::Node,
                   cfg: &agora_node::daemon::NodeConfig,
                   cert: &(String, String)| {
        let out = MeshOut::new();
        node.mesh.set_remote(out.clone());
        let mut link = hub.link(addr);
        (link.cert_pem, link.key_pem) = cert.clone();
        link.commands = Some(cfg.socket.clone());
        link.mesh = Some(Arc::clone(&node.mesh));
        link.mesh_out = Some(out);
        spawn(Arc::clone(&node.events), link).unwrap()
    };
    let start = |name: &str, dir: PathBuf, setup: Option<HolderSetup>| {
        let manifests = dir.join("manifests");
        let folder = dir.join("repo");
        std::fs::create_dir_all(&manifests).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join(agora_node::directory::METADATA),
            r#"{"project_id":"06ab78a2-d589-4494-8a79-4d505677ef3b"}"#,
        )
        .unwrap();
        std::fs::write(
            manifests.join("ad.toml"),
            format!(
                r#"kind = "adapted"
display_name = "A"
version = "1"
min_engine = 1
[adapter]
command = [{:?}, "--adapter", "--relay-session"]
"#,
                fake.to_string_lossy(),
            ),
        )
        .unwrap();
        let cfg = agora_node::daemon::NodeConfig {
            resume_all: false,
            node_id: name.into(),
            socket: dir.join("c.sock"),
            data_dir: dir.join("data"),
            worktree_root: dir.join("wt"),
            manifests_dir: protected_manifests(manifests),
            projects: vec![],
            limits: Default::default(),
        };
        let node = agora_node::daemon::Node::start_with_holder(&cfg, setup).unwrap();
        let cert = hub.enroll(name);
        let uplink = connect(&node, &cfg, &cert);
        node.events
            .checkout_discovered(name, &project.to_string(), &folder);
        let launched = Client::connect(&cfg.socket)
            .unwrap()
            .call(command_request::Command::AgentLaunch(v1::AgentLaunch {
                // The folder as the node names it (macOS's `/private/var/...`, Windows' long form): a launch must name it so.
                path: agora_node::directory::inspect(&folder.to_string_lossy(), name, false)
                    .unwrap()
                    .0
                    .path,
                project_id: project.to_string(),
                kind: "adapted".into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap();
        let Some(command_ok::Result::AgentLaunch(launched)) = launched.result else {
            panic!("agent launch must return its ID");
        };
        let id = AgentId::new(launched.agent_id);
        // ADR-0158 step 2: the adapter's own `--relay-session` carries the connection from inside its tree.
        let mut conn = adapter_relay(&node.mesh.socket_path(&id));
        mcp(
            &mut conn,
            1,
            "initialize",
            json!({"protocolVersion": "2025-03-26"}),
        );
        (node, uplink, id, conn, cfg, cert)
    };
    let (_giver, _giver_link, giver_id, mut from, _, _) =
        start("durable-giver", giver_home.to_path_buf(), None);
    let (mut receiver_node, mut receiver_link, receiver_id, mut to, cfg, cert) = start(
        "durable-receiver",
        receiver_home.to_path_buf(),
        held.clone(),
    );
    let receiver_data = &cfg.data_dir;
    let receiver = format!("durable-receiver/{}", receiver_id.as_str());
    wait("both agents on the shared board", || {
        let view = hub.state.hub.view().0;
        view.agents.contains_key(&receiver)
            && view
                .agents
                .contains_key(&format!("durable-giver/{}", giver_id.as_str()))
    });
    let call = |c: &mut agora_platform::LocalStream, tool, args| {
        let result = mcp(c, 2, "tools/call", json!({"name":tool, "arguments":args}));
        assert_ne!(result["isError"], true, "{result}");
        serde_json::from_str::<Value>(result["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    let id = call(&mut from, "task_create", json!({"title":"port the parser"}))["task_id"]
        .as_str()
        .unwrap()
        .to_string();
    call(&mut from, "task_claim", json!({"task_id":id}));
    // Park the receiver's route so the transfer is durably queued before its actual node can
    // receive a command. An authenticated uplink takes over the route after the holder is adopted.
    let parked = if reattach {
        assert!(receiver_node
            .supervisor
            .lock()
            .unwrap()
            .held_agents()
            .0
            .contains(&receiver_id));
        wait("the kept adapter's session in the ledger", || {
            receiver_node
                .ledger
                .get(receiver_id.as_str())
                .is_some_and(|e| {
                    e.holder_pid != 0
                        && !e.adapter_session.is_empty()
                        && !e.adapter_capabilities.is_empty()
                })
        });
        let caps = vec![agora_protocol::handshake::TASK_HANDOFF_V1.into()];
        Some(
            hub.state
                .hub
                .node_link_opened("durable-receiver", caps, server::now_ms())
                .unwrap(),
        )
    } else {
        None
    };
    call(
        &mut from,
        "handoff",
        json!({"task_id":id, "to":receiver, "summary":"port the parser"}),
    );
    if let Some(parked) = parked {
        assert_eq!(
            hub.state.hub.view().0.tasks[&format!("{project}/{id}")].owner,
            receiver
        );
        let run = receiver_node
            .supervisor
            .lock()
            .unwrap()
            .list()
            .into_iter()
            .find(|a| a.id == receiver_id)
            .unwrap()
            .run_id
            .unwrap();
        drop(to);
        drop(receiver_link);
        // In this test the process outlives its first node, so close the old socket explicitly.
        receiver_node.mesh.unregister(&receiver_id);
        drop(receiver_node);
        drop(parked);
        receiver_node = agora_node::daemon::Node::start_with_holder(&cfg, held).unwrap();
        let startup = receiver_node
            .events
            .events_after(0)
            .into_iter()
            .rev()
            .find_map(|ev| match ev.body {
                Some(v1::event::Body::NodeOnline(start)) => Some(start),
                _ => None,
            })
            .unwrap();
        assert!(
            startup
                .retained_agent_runs
                .iter()
                .any(|a| a.agent_id == receiver_id.as_str() && a.run_id == run),
            "the new NodeOnline must name the exact run that the holder kept"
        );
        assert!(receiver_node.mesh.is_registered(&receiver_id));
        receiver_link = connect(&receiver_node, &cfg, &cert);
        let socket = receiver_node.mesh.socket_path(&receiver_id);
        wait("the recovered agent's mesh endpoint", || {
            agora_platform::local_connect(&socket).is_ok()
        });
        // The adapter the holder kept still runs its relay; the node now roots it at the pid it took up.
        to = adapter_relay(&socket);
        mcp(
            &mut to,
            1,
            "initialize",
            json!({"protocolVersion": "2025-03-26"}),
        );
    }
    wait("the receiver durably stored the handoff", || {
        std::fs::read_dir(receiver_data.join("handoffs"))
            .unwrap()
            .flatten()
            .any(|f| f.path().extension().is_some_and(|ext| ext == "handoff"))
    });
    // t-10672: the record is written and synced with no lock held and listed only after, so the file can exist a moment before the
    // inbox shows it: wait for the listing too.
    let mut inbox = serde_json::Value::Null;
    wait("the receiver's inbox lists the handoff", || {
        inbox = call(&mut to, "inbox", json!({}));
        inbox.as_array().is_some_and(|e| !e.is_empty())
    });
    let entries = inbox.as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["kind"], "handoff");
    assert_eq!(entries[0]["body"], "port the parser");
    assert_eq!(
        hub.state.hub.view().0.tasks[&format!("{project}/{id}")].owner,
        receiver
    );
    wait(
        "a matching durable receipt reaches the web snapshot",
        || {
            let (view, pos) = hub.state.hub.view();
            let snapshot = server::snapshot_of(&view, pos);
            matches!(snapshot.task_handoff_deliveries.as_slice(), [delivery]
            if delivery.state() == agora_protocol::v1::TaskHandoffDeliveryState::Delivered
                && delivery.task_id == id && delivery.receiver_agent_id == receiver)
        },
    );
    drop((receiver_link, receiver_node));
}

/// ADR-0112: three machines with different projects on a real hub. An agent on a solo hub sees every machine that agreed on the view
/// and the other machines' agents of other projects (`machines_list`, `agents_list {scope: "hub"}`), while the default `agents_list`
/// still lists only its own projects. Once the hub has a member it refuses (`partial: true`, this machine alone) until the owner turns
/// the view on. A machine whose policy says `mesh.fleet = false` neither offers the capability nor lists the tool, answers from itself,
/// and (Amendment A) is left out of everyone's view with its agents.
#[test]
fn an_agent_sees_every_machine_and_agent_of_its_hub_unless_people_or_its_machine_say_no() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    use agora_mesh::broker::AgentInfo;
    use agora_node::uplink_client::MeshOut;
    use serde_json::{json, Value};
    let hub = hubside("alpha");
    let addr = hub.listen("127.0.0.1:0");
    let start =
        |name: &str, agent: &str, project: &str, policy: &str, cert: String, key: String| {
            let dir = tmp(&format!("fleet-{name}"));
            std::fs::create_dir_all(dir.join("data")).unwrap();
            std::fs::write(dir.join("data").join("policy"), policy).unwrap();
            let cfg = agora_node::daemon::NodeConfig {
                resume_all: false,
                node_id: name.into(),
                socket: dir.join("c.sock"),
                data_dir: dir.join("data"),
                worktree_root: dir.join("wt"),
                manifests_dir: protected_manifests(dir.join("manifests")),
                projects: vec![],
                limits: Default::default(),
            };
            let node = agora_node::daemon::Node::start(&cfg).unwrap();
            let out = MeshOut::new();
            node.mesh.set_remote(out.clone());
            let mut link = hub.link(addr);
            (link.cert_pem, link.key_pem) = (cert, key);
            link.commands = Some(cfg.socket.clone());
            link.mesh_out = Some(out);
            link.mesh = Some(Arc::clone(&node.mesh));
            let up = spawn(Arc::clone(&node.events), link).unwrap();
            let folder = format!("/work/{project}");
            node.events
                .checkout_discovered(name, project, Path::new(&folder));
            let id = AgentId::new(agent);
            node.events.agent_launched(
                &id,
                project,
                name,
                Path::new(&folder),
                Path::new(&folder),
                "",
                "shell",
                true,
            );
            let socket = node
                .mesh
                .register(AgentInfo {
                    id: id.clone(),
                    kind: "shell".into(),
                    node: name.into(),
                    project: project.into(),
                    label: String::new(),
                    worktree: folder.clone(),
                    state: "idle".into(),
                })
                .unwrap();
            let mut conn = agora_platform::local_connect(&socket).unwrap();
            mcp(
                &mut conn,
                1,
                "initialize",
                json!({"protocolVersion": "2025-03-26"}),
            );
            // The folder first: it is bound first, so it is dropped (removed) after its node.
            (dir, node, up, conn)
        };
    let (ca, cb, cg) = (hub.enroll("alpha"), hub.enroll("beta"), hub.enroll("gamma"));
    let (adir, a, ua, mut ac) = start("alpha", "a1", "p", "", ca.0, ca.1);
    let (bdir, b, ub, mut bc) = start("beta", "b1", "q", "mesh.fleet = false\n", cb.0, cb.1);
    let (gdir, g, ug, _gc) = start("gamma", "g1", "r", "", cg.0, cg.1);
    for (node, agent) in [
        ("alpha", "alpha/a1"),
        ("beta", "beta/b1"),
        ("gamma", "gamma/g1"),
    ] {
        wait(&format!("{node} and {agent} to reach the hub"), || {
            let (v, _) = hub.state.hub.view();
            v.nodes.get(node).is_some_and(|n| n.online) && v.agents.contains_key(agent)
        });
    }
    let names = |c: &mut agora_platform::LocalStream| -> Vec<String> {
        mcp(c, 8, "tools/list", json!({}))["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    };
    let call = |c: &mut agora_platform::LocalStream, name: &str, args: Value| -> Value {
        let r = mcp(c, 9, "tools/call", json!({"name": name, "arguments": args}));
        assert_eq!(r["isError"], false, "{r}");
        serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    let ids = |v: &Value, key: &str| -> Vec<String> {
        let mut ids: Vec<String> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r[key].as_str().unwrap().to_string())
            .collect();
        ids.sort();
        ids
    };
    // The hub's `Welcome` reached alpha's mesh: the tool is listed there.
    wait("alpha to offer machines_list", || {
        names(&mut ac).iter().any(|n| n == "machines_list")
    });

    // Solo hub: every machine that agreed, and gamma's agent in its own project. beta (`mesh.fleet = false`) is left out with its
    // agent and folder (Amendment A).
    let m = call(&mut ac, "machines_list", json!({}));
    assert_eq!(m["partial"], false, "{m}");
    assert_eq!(ids(&m["machines"], "id"), ["alpha", "gamma"], "{m}");
    assert!(
        m["machines"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["online"] == true),
        "{m}"
    );
    let rows = call(&mut ac, "agents_list", json!({"scope": "hub"}));
    assert_eq!(ids(&rows, "agent_id"), ["a1", "gamma/g1"], "{rows}");
    assert!(!rows.to_string().contains("/work/q"), "{rows}");
    let g1 = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["agent_id"] == "gamma/g1")
        .unwrap();
    assert_eq!(g1["project"], "r");
    assert_eq!(g1["node"], "gamma");
    assert_eq!(g1["kind"], "shell");
    assert!(
        rows.as_array()
            .unwrap()
            .iter()
            .all(|r| r["partial"] == false),
        "{rows}"
    );
    // The default scope is unchanged: alpha's projects only.
    let rows = call(&mut ac, "agents_list", json!({}));
    assert_eq!(ids(&rows, "agent_id"), ["a1"], "{rows}");

    // beta's policy says no: the tool is not listed there, and its view is its own.
    assert!(!names(&mut bc).iter().any(|n| n == "machines_list"));
    let rows = call(&mut bc, "agents_list", json!({"scope": "hub"}));
    assert_eq!(ids(&rows, "agent_id"), ["b1"], "{rows}");
    assert!(
        rows.as_array()
            .unwrap()
            .iter()
            .all(|r| r["partial"] == true),
        "{rows}"
    );
    let m = call(&mut bc, "machines_list", json!({}));
    assert_eq!(
        (ids(&m["machines"], "id"), &m["partial"]),
        (vec!["beta".to_string()], &json!(true))
    );

    // A team hub refuses: alpha answers from itself.
    agora_hub::users::Users::new(hub.state.hub.store())
        .add("Eda", agora_hub::users::Role::Member, server::now_ms())
        .unwrap();
    let m = call(&mut ac, "machines_list", json!({}));
    assert_eq!(
        (ids(&m["machines"], "id"), &m["partial"]),
        (vec!["alpha".to_string()], &json!(true))
    );
    let rows = call(&mut ac, "agents_list", json!({"scope": "hub"}));
    assert_eq!(ids(&rows, "agent_id"), ["a1"], "{rows}");
    assert!(
        rows.as_array()
            .unwrap()
            .iter()
            .all(|r| r["partial"] == true),
        "{rows}"
    );
    // ...until the owner turns it on.
    agora_hub::users::set_fleet_switch(hub.state.hub.store(), true, server::now_ms()).unwrap();
    let m = call(&mut ac, "machines_list", json!({}));
    assert_eq!(m["partial"], false, "{m}");
    assert_eq!(ids(&m["machines"], "id"), ["alpha", "gamma"]);

    drop((ac, bc, _gc, ua, ub, ug, a, b, g));
    for d in [adir, bdir, gdir] {
        let _ = std::fs::remove_dir_all(d);
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn a_command_the_policy_lists_needs_a_grant_signed_by_a_trusted_device_and_the_local_socket_does_not(
) {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    use agora_protocol::frame::{kinds, STREAM_COMMANDS, STREAM_EVENTS};
    use agora_protocol::v1::{self, command_ok, command_request as cr, command_response};
    use agora_protocol::{ErrorCode, Frame};
    use prost::Message;
    use ring::rand::SystemRandom;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("grants");
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let rng = SystemRandom::new();
    let key = |rng: &SystemRandom| {
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, rng).unwrap();
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), rng).unwrap()
    };
    let (owner, stranger) = (key(&rng), key(&rng));
    agora_node::approvals::trust_device(
        &dir.join("data").join("trusted-devices"),
        "phone",
        &hex(owner.public_key().as_ref()),
    )
    .unwrap();
    std::fs::write(
        dir.join("data").join("policy"),
        "signed_commands = agent.prompt, terminal.input\n",
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(dir.join("manifests")),
        projects: vec![],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    link.grants = Some(Arc::clone(&node.grants));
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    wait("the node to be online in the hub", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("laptop")
            .is_some_and(|n| n.online)
    });

    let mut client = hub.client(addr);
    let f = |stream, kind, payload| Frame {
        stream_id: stream,
        kind,
        seq: None,
        payload,
    };
    let mut n = 0u32;
    let mut call = |cmd: cr::Command| {
        n += 1;
        let id = format!("r{n}");
        hub.rt.block_on(async {
            client
                .send(&f(
                    STREAM_EVENTS,
                    kinds::SUBSCRIBE,
                    v1::Subscribe::default().encode_to_vec(),
                ))
                .await
                .unwrap();
            let req = v1::CommandRequest {
                request_id: id.clone(),
                idempotency_key: String::new(),
                target_node: "laptop".into(),
                command: Some(cmd),
            };
            client
                .send(&f(STREAM_COMMANDS, 0, req.encode_to_vec()))
                .await
                .unwrap();
            loop {
                let fr = next_frame(&mut client).await;
                if (fr.stream_id, fr.kind) == (STREAM_COMMANDS, 1) {
                    let r = v1::CommandResponse::decode(fr.payload.as_slice()).unwrap();
                    if r.request_id == id {
                        break r;
                    }
                }
            }
        })
    };
    let prompt = || {
        cr::Command::AgentPrompt(v1::AgentPrompt {
            attachment_ids: Vec::new(),
            agent_id: "no-such-agent".into(),
            text: "hi".into(),
        })
    };
    let code = |r: &v1::CommandResponse| match &r.result {
        Some(command_response::Result::Err(e)) => e.code.clone(),
        _ => String::new(),
    };
    let grant_for = |signer: &EcdsaKeyPair, id: &str, node: &str, expires: u64| {
        let cmds = vec!["agent.prompt".to_string()];
        let msg = agora_node::grants::signed_message(node, id, "node", &cmds, expires);
        v1::GrantCreate {
            grant_id: id.into(),
            scope: "node".into(),
            commands: cmds,
            expires_at_ms: expires,
            signer_device_id: "phone".into(),
            signature: signer
                .sign(&SystemRandom::new(), &msg)
                .unwrap()
                .as_ref()
                .to_vec(),
        }
    };
    let soon = agora_node::grants::now_ms() + 3_600_000;

    // Listed and no grant: refused, and nothing ran. Reading stays free.
    assert_eq!(
        code(&call(prompt())),
        ErrorCode::ApprovalGrantRequired.as_str()
    );
    assert!(matches!(
        call(cr::Command::AgentList(v1::AgentList::default())).result,
        Some(command_response::Result::Ok(_))
    ));
    // A grant the hub (or anyone without the device key) made up, and one signed for another node, do not count.
    let forged = call(cr::Command::GrantCreate(grant_for(
        &stranger, "g-forged", "laptop", soon,
    )));
    assert_eq!(code(&forged), ErrorCode::ApprovalSignatureInvalid.as_str());
    let wrong_node = call(cr::Command::GrantCreate(grant_for(
        &owner, "g-other", "desktop", soon,
    )));
    assert_eq!(
        code(&wrong_node),
        ErrorCode::ApprovalSignatureInvalid.as_str()
    );
    assert_eq!(
        code(&call(prompt())),
        ErrorCode::ApprovalGrantRequired.as_str()
    );
    // The owner's signed grant lets it through (the agent does not exist, so the node says so instead of refusing).
    let ok = call(cr::Command::GrantCreate(grant_for(
        &owner, "g-1", "laptop", soon,
    )));
    assert!(
        matches!(ok.result, Some(command_response::Result::Ok(_))),
        "{ok:?}"
    );
    assert_ne!(
        code(&call(prompt())),
        ErrorCode::ApprovalGrantRequired.as_str()
    );
    // The same grant id again is a replay.
    let replay = call(cr::Command::GrantCreate(grant_for(
        &owner, "g-1", "laptop", soon,
    )));
    assert_eq!(code(&replay), ErrorCode::ApprovalSignatureInvalid.as_str());
    // It shows in the list and ends when revoked.
    let listed = call(cr::Command::GrantList(v1::GrantList::default()));
    let Some(command_response::Result::Ok(v1::CommandOk {
        result: Some(command_ok::Result::GrantList(l)),
    })) = listed.result
    else {
        panic!("{listed:?}");
    };
    assert_eq!(l.grants.len(), 1);
    assert_eq!(l.grants[0].grant_id, "g-1");
    call(cr::Command::GrantRevoke(v1::GrantRevoke {
        grant_id: "g-1".into(),
    }));
    assert_eq!(
        code(&call(prompt())),
        ErrorCode::ApprovalGrantRequired.as_str()
    );

    // The person at the machine uses the control socket and needs no grant.
    let mut local = agora_node::control::Client::connect(&cfg.socket).unwrap();
    let r = local.call(prompt()).unwrap();
    let e = r.unwrap_err();
    assert_ne!(e.code, ErrorCode::ApprovalGrantRequired.as_str(), "{e:?}");
    drop(node);
}

#[test]
fn the_terminal_console_removes_a_closed_agent_from_every_list_but_not_a_running_one() {
    use agora_tui::client::{Hub as ConsoleHub, Session};
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let home_forget = tmp("forget");
    let sink = sink_with_agent(&home_forget, "laptop");
    let _link = spawn(Arc::clone(&sink), hub.link(addr)).unwrap();
    wait("the node to appear", || {
        hub.state.hub.view().0.agents.contains_key("laptop/agent-1")
    });
    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let mut session = Session::connect(&console, "client-token").unwrap();
    // Running: the hub refuses, and the agent stays.
    let error = session.forget_agent("laptop/agent-1").unwrap_err();
    assert_eq!(error.code, "agent.running");
    assert_eq!(
        error.params["agent_id"].value,
        Some(agora_protocol::v1::param_value::Value::Str(
            "laptop/agent-1".into()
        ))
    );
    assert!(hub.state.hub.view().0.agents.contains_key("laptop/agent-1"));
    // Once it has exited, `d` removes it for everyone.
    sink.record_bodies(vec![agora_protocol::v1::event::Body::AgentExited(
        agora_protocol::v1::AgentExited {
            agent_id: "agent-1".into(),
            exit_code: 0,
            ..Default::default()
        },
    )]);
    wait("the agent to stop running", || {
        hub.state
            .hub
            .view()
            .0
            .agents
            .get("laptop/agent-1")
            .is_some_and(|a| !a.running)
    });
    assert_eq!(session.forget_agent("laptop/agent-1"), Ok(()));
    wait("the hub to forget the agent", || {
        hub.state
            .hub
            .view()
            .0
            .agents
            .get("laptop/agent-1")
            .is_some_and(|a| a.forgotten)
    });
    // A window that opens now does not list it.
    let mut fresh = Session::connect(&console, "client-token").unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    let snapshot = loop {
        match fresh.next(Duration::from_millis(200)) {
            agora_tui::client::Update::Snapshot(s) => break *s,
            agora_tui::client::Update::Closed => panic!("the hub closed the connection"),
            _ => assert!(Instant::now() < end, "no snapshot"),
        }
    };
    assert!(!snapshot
        .agents
        .iter()
        .any(|a| a.agent_id == "laptop/agent-1"));
}

/// ADR-0108: forgetting an interrupted agent in the window reaches its machine: the saved conversation is gone from the machine's
/// disk and the agent is no longer offered for Resume there, also after the node starts again.
#[test]
fn forgetting_an_agent_in_the_window_removes_its_conversation_and_resume_offer_on_its_machine() {
    // Routed commands run on the node's local socket.
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    use agora_protocol::v1::{self, event::Body};
    use agora_tui::client::{Hub as ConsoleHub, Session};
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("forget-node");
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(dir.join("manifests")),
        projects: vec![],
        limits: Default::default(),
    };
    // An earlier process of the node ran agent-1 and stopped with it: interrupted, offered for Resume, its conversation on disk.
    {
        let ledger = agora_node::ledger::Ledger::open(&cfg.data_dir, 1).unwrap();
        ledger.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-1".into(),
                project_id: "proj".into(),
                node_id: "laptop".into(),
                worktree_id: dir.join("wt").join("a").to_string_lossy().into_owned(),
                kind: "shell".into(),
                level: 2,
                ..Default::default()
            }),
            1,
        );
    }
    let transcripts = cfg.data_dir.join(agora_node::transcript::TRANSCRIPTS_DIR);
    std::fs::create_dir_all(&transcripts).unwrap();
    let file = transcripts.join("agent-1.jsonl");
    let earlier = transcripts.join("agent-1.earlier.jsonl");
    std::fs::write(&file, b"{\"format\":\"chat-transcript\",\"version\":1}\n").unwrap();
    std::fs::write(
        &earlier,
        b"{\"format\":\"chat-transcript\",\"version\":1}\n",
    )
    .unwrap();

    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    wait("the interrupted agent to be listed", || {
        hub.state
            .hub
            .view()
            .0
            .agents
            .get("laptop/agent-1")
            .is_some_and(|a| !a.running)
    });
    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let mut session = Session::connect(&console, "client-token").unwrap();
    assert_eq!(session.forget_agent("laptop/agent-1"), Ok(()));
    wait("the machine to remove the conversation", || {
        !file.exists() && !earlier.exists()
    });
    wait("the machine's answer to settle the forget", || {
        hub.state.hub.forgets().pending("laptop").is_empty()
    });
    // Resume is no longer offered: the node does not hold it as interrupted any more.
    let mut local = agora_node::control::Client::connect(&cfg.socket).unwrap();
    let resumed = local
        .call(v1::command_request::Command::AgentResume(v1::AgentResume {
            agent_id: "agent-1".into(),
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(
        resumed.err().map(|e| e.code).as_deref(),
        Some("agent.not_interrupted")
    );
    drop(local);
    drop(node);
    // Nor after the node starts again.
    let ledger = agora_node::ledger::Ledger::open(&cfg.data_dir, 2).unwrap();
    assert!(ledger.interrupted().is_empty());
    assert!(ledger.get("agent-1").is_none());
    assert!(!file.exists());
}

#[test]
fn the_terminal_console_picks_a_folder_on_a_machine_and_starts_an_agent_there() {
    use agora_tui::client::{Hub as ConsoleHub, Session};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("console-folder");
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("shell.toml"),
        "kind = \"shell\"\ndisplay_name = \"Shell\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
    )
    .unwrap();
    // The folder to pick: outside the node's own folder, with a project inside it.
    let pick = tmp("console-folder-pick");
    std::fs::create_dir_all(pick.join("app")).unwrap();
    std::fs::create_dir_all(pick.join("notes")).unwrap();
    git(&pick.join("app"), &["init", "-q", "-b", "main"]);
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    let (stranger, _) = agora_tui::device::Device::generate().unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    agora_node::approvals::trust_device(
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &device.id,
        &device.public_key_hex(),
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: data,
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    link.grants = Some(Arc::clone(&node.grants));
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    wait("the node to be online in the hub", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("laptop")
            .is_some_and(|n| n.online)
    });
    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let mut session = Session::connect(&console, "client-token").unwrap();
    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let folder = pick.to_string_lossy().into_owned();
    let sign = |d: &agora_tui::device::Device, op: &str, path: &str, kind: &str, project: &str| {
        d.authorize("laptop", op, path, kind, project, false, false, now())
            .unwrap()
    };
    // A device the machine does not trust cannot look.
    assert_eq!(
        session
            .list_folder("laptop", &folder, sign(&stranger, "list", &folder, "", ""))
            .map_err(|e| e.code),
        Err("approval.signature_invalid".to_string())
    );
    // The trusted one sees the subfolders, the project marked; one level down works the same way.
    let listed = session
        .list_folder("laptop", &folder, sign(&device, "list", &folder, "", ""))
        .unwrap();
    let names: Vec<(&str, bool)> = listed
        .entries
        .iter()
        .map(|e| (e.name.as_str(), e.is_git))
        .collect();
    assert_eq!(names, [("app", true), ("notes", false)]);
    let app = agora_tui::picker::child(&listed.path, "app");
    let inside = session
        .list_folder("laptop", &app, sign(&device, "list", &app, "", ""))
        .unwrap();
    assert!(inside.entries.is_empty(), "{inside:?}");
    // A signature for one folder does not list another.
    assert_eq!(
        session
            .list_folder("laptop", &folder, sign(&device, "list", &app, "", ""))
            .map_err(|e| e.code),
        Err("approval.signature_invalid".to_string())
    );
    // Chosen: inspected, then an agent starts there.
    let info = session
        .inspect_folder("laptop", &app, sign(&device, "inspect", &app, "", ""))
        .unwrap();
    let agent = session
        .launch_in(
            "laptop",
            agora_protocol::v1::AgentLaunch {
                account_id: String::new(),
                resume_session_id: String::new(),
                path: info.path.clone(),
                project_id: info.project_id.clone(),
                kind: "shell".into(),
                separate_worktree: false,
                authorization: Some(sign(
                    &device,
                    "launch",
                    &info.path,
                    "shell",
                    &info.project_id,
                )),
                accept_identity_change: false,
                launch_options: Vec::new(),
                confirmed_launch_options: Vec::new(),
                settings: Vec::new(),
            },
        )
        .unwrap();
    wait("the agent to appear in the hub", || {
        hub.state.hub.view().0.agents.contains_key(&agent)
    });
    let _ = std::fs::remove_dir_all(&pick);
}

/// ADR-0049 Amendment A (#1049), with a real node: a member granted one of the machine's projects lists its folder and a folder in it,
/// chooses one and starts an agent there (the project the machine answers for the folder is the one the grant names). Another project's
/// folder, the home folder and a link inside the project that leads to the other project are refused for the person's role (the link
/// after the machine followed it); the way up stops at the project's folder. The terminal client's picker opens there, at the project's
/// folder from the member's own snapshot (#1086), also when it does not know the role (the plain list, #1099), so nothing the member did
/// before those refusals leaves a refused row in the owner's Activity.
#[test]
fn a_member_browses_and_starts_in_a_granted_projects_folders_on_a_real_machine() {
    use agora_hub::users::{Access, Role};
    use agora_tui::client::{Hub as ConsoleHub, Session, Update};
    use std::collections::BTreeSet;
    use std::sync::Mutex;
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    struct Member(Arc<Mutex<BTreeSet<String>>>, Arc<Mutex<Role>>);
    impl ClientAuth for Member {
        fn check(&self, token: &str) -> bool {
            token == "client-token"
        }
        fn access(&self, token: &str) -> Option<Access> {
            self.check(token).then(|| Access {
                role: *self.1.lock().unwrap(),
                user: "eda".into(),
                projects: Some(self.0.lock().unwrap().clone()),
                session: String::new(),
                session_key: None,
            })
        }
    }
    let granted = Arc::new(Mutex::new(BTreeSet::new()));
    let person = Arc::new(Mutex::new(Role::Member));
    let mut hub = hubside("laptop");
    Arc::get_mut(&mut hub.state).unwrap().auth =
        Box::new(Member(Arc::clone(&granted), Arc::clone(&person)));
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("member-folder");
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("shell.toml"),
        "kind = \"shell\"\ndisplay_name = \"Shell\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
    )
    .unwrap();
    // Two projects of the machine; a link inside the member's project leads into the other one. Spelled as the machine reports
    // folders (on Windows without the verbatim `\\?\` prefix `std::fs::canonicalize` gives).
    let pick_dir = tmp("member-folder-pick");
    std::fs::create_dir_all(&*pick_dir).unwrap();
    let pick = agora_platform::canonicalize_plain(&pick_dir).unwrap();
    for name in ["app", "other"] {
        let repo = pick.join(name);
        std::fs::create_dir_all(repo.join("src")).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", name]);
    }
    agora_platform::link_dir(&pick.join("other"), &pick.join("app").join("out")).unwrap();
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    agora_node::approvals::trust_device(
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &device.id,
        &device.public_key_hex(),
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: data,
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![pick.join("app"), pick.join("other")],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    link.grants = Some(Arc::clone(&node.grants));
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    let project_of = |name: &str| {
        let folder = pick.join(name).to_string_lossy().into_owned();
        hub.state
            .hub
            .view()
            .0
            .checkouts
            .values()
            .find(|(_, _, path)| *path == folder)
            .map(|(_, project, _)| project.clone())
    };
    wait("both projects in the hub", || {
        project_of("app").is_some() && project_of("other").is_some()
    });
    let app_project = project_of("app").unwrap();
    granted
        .lock()
        .unwrap()
        .insert(format!("laptop/{app_project}"));
    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let mut session = Session::connect(&console, "client-token").unwrap();
    // #1086: the terminal client's folder picker opens where the member may look, from what the hub showed them: their project's
    // folder on that machine (the other project is not in their snapshot), never the home folder.
    let end = Instant::now() + Duration::from_secs(20);
    let snapshot = loop {
        match session.next(Duration::from_millis(200)) {
            Update::Snapshot(s) => break *s,
            Update::Closed => panic!("the hub closed the member's connection"),
            _ => assert!(Instant::now() < end, "no snapshot"),
        }
    };
    // ADR-0106: the hub named the role in its first frame, so the console learns it without asking `PairStatus` (which the hub
    // would refuse and write down): the projects picker, and no pairing cards.
    assert_eq!(
        session.person_role(),
        agora_protocol::v1::PersonRole::Member
    );
    assert_eq!(
        agora_tui::role::learn_on(
            &mut session,
            agora_tui::pair::Owner::Unknown,
            agora_tui::picker::Role::Unknown
        ),
        Some((agora_tui::pair::Owner::No, agora_tui::picker::Role::Limited))
    );
    // The plain list's cost line is not asked for either (the hub answers it to the owner only).
    assert!(session.usage_total().is_err());
    let roots = agora_tui::picker::project_roots(&snapshot, "laptop");
    assert_eq!(roots, [pick.join("app").to_string_lossy().into_owned()]);
    let mut nav = agora_tui::picker::Nav::projects(roots.clone());
    let agora_tui::picker::At::Folder(start) = nav.start() else {
        panic!("one project opens in its folder")
    };
    // #1099: the plain list does not know the role; its picker opens at the same folder, not at the home folder.
    let mut unknown = agora_tui::picker::Nav::for_role(agora_tui::picker::Role::Unknown, roots);
    assert_eq!(
        unknown.start(),
        agora_tui::picker::At::Folder(start.clone())
    );
    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let sign = |op: &str, path: &str, kind: &str, project: &str| {
        device
            .authorize("laptop", op, path, kind, project, false, false, now())
            .unwrap()
    };
    let app = pick.join("app").to_string_lossy().into_owned();
    let listed = session
        .list_folder("laptop", &start, sign("list", &start, "", ""))
        .unwrap();
    assert_eq!(listed.path, app);
    assert_eq!(listed.parent, "", "no way up out of the project");
    assert!(
        !nav.answered(&listed),
        "the hub's answer keeps a member's picker inside the project"
    );
    assert_eq!(nav.up(&listed), None, "the picker goes no higher either");
    assert_eq!(
        unknown.up(&listed),
        None,
        "nor does it with the role not known: the hub named no way up"
    );
    let names: Vec<&str> = listed.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["src"], "a link is never listed");
    let src = agora_tui::picker::child(&listed.path, "src");
    let inside = session
        .list_folder("laptop", &src, sign("list", &src, "", ""))
        .unwrap();
    assert_eq!(inside.parent, app);
    // Browsing as the picker does was never refused: no refused row for the member in the owner's Activity.
    let refused_rows = || {
        agora_hub::audit::Audit::new(hub.state.hub.store())
            .list(0, Some("eda"), 100)
            .unwrap()
            .into_iter()
            .filter(|e| e.outcome == "auth.forbidden")
            .map(|e| e.action)
            .collect::<Vec<_>>()
    };
    assert_eq!(refused_rows(), Vec::<String>::new());
    let refused =
        |r: Result<agora_protocol::v1::DirectoryEntries, agora_protocol::v1::ErrorInfo>| {
            let e = r.unwrap_err();
            (e.code, e.params["action"].value.clone())
        };
    let forbidden = (
        "auth.forbidden".to_string(),
        Some(agora_protocol::v1::param_value::Value::Str(
            "DirectoryList".into(),
        )),
    );
    let out = agora_tui::picker::child(&app, "out");
    let other = pick.join("other").to_string_lossy().into_owned();
    // `out` is spelled inside the granted project, so the hub lets it through; it leads into the other project (a junction on
    // Windows), so the refusal below is the machine's, after it followed the link (#1091).
    assert_eq!(
        agora_platform::canonicalize_plain(std::path::Path::new(&out)).unwrap(),
        pick.join("other")
    );
    for path in [out.as_str(), other.as_str(), ""] {
        assert_eq!(
            refused(session.list_folder("laptop", path, sign("list", path, "", ""))),
            forbidden,
            "{path:?}"
        );
    }
    // A refusal does write one: the empty Activity above is not for want of rows.
    assert!(
        refused_rows().iter().any(|a| a == "DirectoryList"),
        "{:?}",
        refused_rows()
    );
    // Chosen: the machine names the folder's project as the grant does, and the agent starts there.
    let info = session
        .inspect_folder("laptop", &src, sign("inspect", &src, "", ""))
        .unwrap();
    assert_eq!(
        (info.path.as_str(), info.project_id.as_str()),
        (src.as_str(), app_project.as_str())
    );
    let launch = |path: &str, project: &str| agora_protocol::v1::AgentLaunch {
        account_id: String::new(),
        resume_session_id: String::new(),
        path: path.into(),
        project_id: project.into(),
        kind: "shell".into(),
        separate_worktree: false,
        authorization: Some(sign("launch", path, "shell", project)),
        accept_identity_change: false,
        launch_options: Vec::new(),
        confirmed_launch_options: Vec::new(),
        settings: Vec::new(),
    };
    let other_project = project_of("other").unwrap();
    assert_eq!(
        session.launch_in("laptop", launch(&other, &other_project)),
        Err("auth.forbidden".to_string())
    );
    let agent = session
        .launch_in("laptop", launch(&info.path, &info.project_id))
        .unwrap();
    wait("the agent to appear in the hub", || {
        hub.state.hub.view().0.agents.contains_key(&agent)
    });
    // ADR-0106: made a viewer, the person's connection ends and the next one says so. Their console learns it without asking, hides
    // the keys that change something (`f` among them) and sends no typing, focus report or size for a terminal it watches: nothing it
    // does in the normal course is refused, so the owner's Activity gets no row from it.
    let refused_before = refused_rows();
    *person.lock().unwrap() = Role::Viewer;
    let end = Instant::now() + Duration::from_secs(20);
    while !matches!(session.next(Duration::from_millis(200)), Update::Closed) {
        assert!(Instant::now() < end, "the hub kept the demoted connection");
    }
    let mut session = Session::connect(&console, "client-token").unwrap();
    assert_eq!(
        session.person_role(),
        agora_protocol::v1::PersonRole::Viewer
    );
    assert_eq!(
        agora_tui::role::learn_on(
            &mut session,
            agora_tui::pair::Owner::No,
            agora_tui::picker::Role::Limited
        ),
        Some((agora_tui::pair::Owner::No, agora_tui::picker::Role::Limited))
    );
    assert!(agora_tui::role::changes('f') && agora_tui::role::changes('s'));
    assert!(session.usage_total().is_err());
    let shell = |agent_id: &str| agent_id == agent || agent.ends_with(&format!("/{agent_id}"));
    wait("the agent's terminal in the hub", || {
        hub.state
            .hub
            .view()
            .0
            .terminals
            .values()
            .any(|t| shell(&t.agent_id))
    });
    let terminal = hub
        .state
        .hub
        .view()
        .0
        .terminals
        .iter()
        .find(|(_, t)| shell(&t.agent_id))
        .map(|(id, _)| id.rsplit('/').next().unwrap_or(id).to_string())
        .unwrap();
    session.terminal_input("laptop", &terminal, b"echo hi\r");
    session.terminal_report("laptop", &terminal, b"\x1b[I");
    session.terminal_resize("laptop", &terminal, 100, 30);
    // Anything the hub would answer has had time to arrive.
    let end = Instant::now() + Duration::from_secs(1);
    while Instant::now() < end {
        let _ = session.next(Duration::from_millis(100));
    }
    assert_eq!(refused_rows(), refused_before);
    drop(node);
    let _ = std::fs::remove_dir_all(&pick);
    let _ = std::fs::remove_dir_all(&dir);
}

/// ADR-0086 step 2 (M3.9): the hub record through a real hub and node. The owner's window drafts it and signs it with one of the owner's
/// devices (trusted on the machine by hand, so marked as the owner's); the hub offers it to the node, which keeps it and states its
/// epoch; when the link's own address stops answering, the node reaches its hub at an address the record names.
#[test]
fn a_node_keeps_the_owners_hub_record_and_follows_it_to_another_address() {
    use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
    use agora_tui::client::{Hub as ConsoleHub, Session};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    // The hub's facts: its CA, and the address a machine can reach it at (a name its certificate holds).
    let ca_pem = hub.ca_pem.clone();
    let reachable = format!("localhost:{}", addr.port());
    hub.state.hub.set_record_facts(Box::new({
        let reachable = reachable.clone();
        move || {
            Some(agora_hub::hub_record::Facts {
                name: "laptop hub".into(),
                addresses: vec![reachable.clone()],
                ca_pem: ca_pem.clone(),
            })
        }
    }));
    let dir = tmp("hub-record");
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    // The owner's device: registered on the hub as the owner's, and trusted on the machine by hand (so marked as the owner's).
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    {
        let at = server::now_ms();
        let name = "Browser".to_string();
        let message =
            agora_hub::devices::register_message(&device.id, &name, &device.public_key(), at);
        agora_hub::devices::Devices::new(hub.state.hub.store())
            .register(
                "owner",
                &v1::DeviceRegister {
                    device_id: device.id.clone(),
                    name,
                    public_key: device.public_key(),
                    signed_at_ms: at,
                    signature: device.sign(&message).unwrap(),
                },
                at,
            )
            .unwrap();
    }
    let trusted = data.join(agora_node::approvals::TRUSTED_DEVICES_FILE);
    agora_node::approvals::trust_device(&trusted, &device.id, &device.public_key_hex()).unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: data.clone(),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(dir.join("manifests")),
        projects: vec![],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let link_for = |url: &str| {
        let mut link = hub.link(addr);
        link.url = url.to_string();
        link.commands = Some(cfg.socket.clone());
        link.grants = Some(Arc::clone(&node.grants));
        link.devices = Some(Arc::new(agora_node::device_trust::DeviceTrust::new(
            "laptop", &trusted,
        )));
        link.state_dir = Some(data.clone());
        link
    };
    let online = |want: bool| {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("laptop")
            .is_some_and(|n| n.online == want)
    };
    let uplink = spawn(
        Arc::clone(&node.events),
        link_for(&format!("wss://localhost:{}", addr.port())),
    )
    .unwrap();
    wait("the node to be online in the hub", || online(true));
    // The owner's window drafts the record and signs it with the owner's device.
    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let mut session = Session::connect(&console, "client-token").unwrap();
    let wait_long = Duration::from_secs(30);
    let Some(Ok_::HubRecordDraft(draft)) = session
        .command_ok("", Cmd::HubRecordDraft(v1::HubRecordDraft {}), wait_long)
        .unwrap()
        .result
    else {
        panic!("no draft");
    };
    let mut record = draft.record.unwrap();
    assert_eq!((record.epoch, record.serial), (1, 1));
    assert_eq!(record.addresses, std::slice::from_ref(&reachable));
    record.signer_device_id = device.id.clone();
    record.signature = device
        .sign(&agora_protocol::hub_record::signed_message(&record))
        .unwrap();
    session
        .command_ok(
            "",
            Cmd::HubRecordPublish(v1::HubRecordPublish {
                record: Some(record.clone()),
            }),
            wait_long,
        )
        .unwrap();
    // The hub offers it; the machine checks it against its own trusted devices and keeps it.
    wait("the machine to keep the record", || {
        agora_node::hub_record::read(&data).as_ref() == Some(&record)
    });
    assert_eq!(agora_node::hub_record::epoch(&data), 1);
    // The link's own address stops answering (nothing listens there now): the machine reaches its hub at the record's address.
    drop(uplink);
    wait("the node to be offline in the hub", || online(false));
    let dead = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let _again = spawn(
        Arc::clone(&node.events),
        link_for(&format!("wss://localhost:{dead}")),
    )
    .unwrap();
    wait("the node to reach its hub through the record", || {
        online(true)
    });
    drop(session);
    drop(node);
    let _ = std::fs::remove_dir_all(&dir);
}

/// ADR-0134 decision 4 (M3.10): agent accounts through a real hub and node. The owner's device lists a kind's accounts (id, label,
/// status, the kind's choice; no folder), signed for that kind; a launch it signed over an account starts in that account's folder, one
/// over `none` in the agent's ordinary configuration whatever the kind's choice, and a launch whose account was swapped after the
/// signature starts nothing. The hub's view keeps which account each run uses.
#[test]
fn accounts_are_listed_and_chosen_through_the_hub_and_signed() {
    use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
    use agora_tui::client::{Hub as ConsoleHub, Session};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED
        || !agora_platform::PTY_SUPPORTED
        || std::env::consts::FAMILY != "unix"
    {
        return;
    }
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("accounts");
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    // Writes the account folder it was given into a file named by its pid, then waits; signed in when its folder has `signed-in`.
    std::fs::write(
        manifests.join("probe.toml"),
        r#"kind = "probe"
display_name = "Probe"
version = "1"
min_engine = 4
[process]
launch = ['sh', '-c', 'printf "cfg=[%s]\n" "$RM_ACC_HOME" > acct-$$.txt; sleep 60']
[accounts]
config_dir_env = "RM_ACC_HOME"
status = ['sh', '-c', 'test -f "$RM_ACC_HOME/signed-in"']
"#,
    )
    .unwrap();
    let pick = tmp("accounts-pick");
    std::fs::create_dir_all(pick.join("app")).unwrap();
    git(&pick.join("app"), &["init", "-q", "-b", "main"]);
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    agora_node::approvals::trust_device(
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &device.id,
        &device.public_key_hex(),
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: data.clone(),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![],
        limits: Default::default(),
    };
    let store = agora_node::accounts::AccountStore::in_node(
        &data,
        agora_node::daemon::node_home(&cfg).as_deref(),
    );
    let work = store.add("probe", "Work").unwrap();
    let home = store.add("probe", "Home").unwrap();
    std::fs::write(store.ready_root(&work.id).unwrap().join("signed-in"), "").unwrap();
    store.choose("probe", Some(&work.id)).unwrap();
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    link.grants = Some(Arc::clone(&node.grants));
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    wait("the node to be online in the hub", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("laptop")
            .is_some_and(|n| n.online)
    });
    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let mut session = Session::connect(&console, "client-token").unwrap();
    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let wait_long = Duration::from_secs(30);
    // The kind says it can use accounts.
    let Some(Ok_::AgentKinds(kinds)) = session
        .command_ok("laptop", Cmd::AgentKinds(v1::AgentKinds {}), wait_long)
        .unwrap()
        .result
    else {
        panic!("no kinds");
    };
    assert!(kinds.kinds.iter().any(|k| k.kind == "probe" && k.accounts));
    // The list, signed for the kind: ids, labels, statuses and the kind's choice; no folder anywhere in it.
    let ask = |kind: &str, signed_kind: &str| {
        Cmd::AgentAccounts(v1::AgentAccounts {
            kind: kind.into(),
            authorization: device.authorize(
                "laptop",
                "accounts",
                "",
                signed_kind,
                "",
                false,
                false,
                now(),
            ),
        })
    };
    let ok = session
        .command_ok("laptop", ask("probe", "probe"), wait_long)
        .unwrap();
    let bytes = prost::Message::encode_to_vec(&ok);
    let Some(Ok_::AgentAccounts(list)) = ok.result else {
        panic!("no accounts");
    };
    let row = |id: &str| list.accounts.iter().find(|a| a.id == id).unwrap().clone();
    assert_eq!(list.accounts.len(), 2);
    assert_eq!(
        (
            row(&work.id).label.as_str(),
            row(&work.id).status,
            row(&work.id).chosen
        ),
        ("Work", v1::AccountStatus::Ready as i32, true)
    );
    assert_eq!(
        (row(&home.id).status, row(&home.id).chosen),
        (v1::AccountStatus::NeedsLogin as i32, false)
    );
    let folder = dir.to_string_lossy().into_owned();
    assert!(
        !bytes.windows(folder.len()).any(|w| w == folder.as_bytes()),
        "a folder reached the window"
    );
    // Signed for another kind, or not at all: refused.
    assert_eq!(
        session
            .command_ok("laptop", ask("probe", "other"), wait_long)
            .err(),
        Some("approval.signature_invalid".to_string())
    );
    assert!(session
        .command_ok(
            "laptop",
            Cmd::AgentAccounts(v1::AgentAccounts {
                kind: "probe".into(),
                authorization: None
            }),
            wait_long
        )
        .is_err());
    // Launches: signed over the account (`directory-action-v5`).
    let app = pick.join("app").to_string_lossy().into_owned();
    let inspect_auth = device
        .authorize("laptop", "inspect", &app, "", "", false, false, now())
        .unwrap();
    let info = session
        .inspect_folder("laptop", &app, inspect_auth)
        .unwrap();
    let launch = |signed: &str, sent: &str| v1::AgentLaunch {
        path: info.path.clone(),
        project_id: info.project_id.clone(),
        kind: "probe".into(),
        authorization: device.authorize_launch_with_account(
            "laptop",
            &info.path,
            "probe",
            &info.project_id,
            false,
            false,
            &[],
            &[],
            &[],
            signed,
            now(),
        ),
        account_id: sent.into(),
        ..Default::default()
    };
    // Swapped after the signature, or added to a launch signed without one: nothing starts.
    for (signed, sent) in [
        (home.id.as_str(), work.id.as_str()),
        ("", home.id.as_str()),
        (home.id.as_str(), "none"),
    ] {
        assert_eq!(
            session.launch_in("laptop", launch(signed, sent)),
            Err("approval.signature_invalid".to_string()),
            "{signed:?} {sent:?}"
        );
    }
    assert!(hub.state.hub.view().0.agents.is_empty(), "nothing started");
    let reported = |needle: &str| -> bool {
        std::fs::read_dir(&info.path).ok().is_some_and(|d| {
            d.flatten().any(|e| {
                e.file_name().to_string_lossy().starts_with("acct-")
                    && std::fs::read_to_string(e.path()).is_ok_and(|t| t.contains(needle))
            })
        })
    };
    let home_root = format!("cfg=[{}]", store.ready_root(&home.id).unwrap().display());
    let chosen = session
        .launch_in("laptop", launch(&home.id, &home.id))
        .unwrap();
    wait("the agent to start in the chosen account", || {
        reported(&home_root)
    });
    let plain = session.launch_in("laptop", launch("none", "none")).unwrap();
    wait("the agent to start with its own configuration", || {
        reported("cfg=[]")
    });
    // The hub knows which account each run uses (its owner's window shows the label).
    wait("the hub to see both runs", || {
        let view = hub.state.hub.view().0;
        view.agents
            .get(&chosen)
            .is_some_and(|a| a.account_id == home.id)
            && view
                .agents
                .get(&plain)
                .is_some_and(|a| a.account_id.is_empty())
    });
    for id in [chosen, plain] {
        let local = id.strip_prefix("laptop/").unwrap().to_string();
        let _ = session.stop_agent("laptop", &local);
    }
    drop(session);
    drop(node);
    let _ = std::fs::remove_dir_all(&pick);
    let _ = std::fs::remove_dir_all(&dir);
}

/// ADR-0156 decision 6, acceptance step 8 (M8.11, t-4726), through a real hub and node: starting an agent on another of the machine's
/// accounts takes the person's signed approval, and a leader's standing grant (ADR-0155) cannot stand in for it.
/// - A launch naming an account with no signature, or signed by a device the machine trusts but not as the owner's, starts nothing.
/// - The same launch signed by the owner's device starts in that account.
/// - A leader holding a live grant with every action it can carry asks `agent_start` naming the account: the machine raises the person's
///   start card and starts nothing by itself. Refused, nothing starts; approved, the agent starts in the kind's chosen account, never in
///   the one the leader named. A grant that would carry starting is refused by the hub.
#[test]
fn starting_on_another_account_takes_the_persons_signed_approval_and_a_leaders_grant_cannot_stand_in(
) {
    use agora_node::control::Client;
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::frame::kinds;
    use agora_protocol::frame::{Frame, STREAM_COMMANDS, STREAM_EVENTS};
    use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
    use agora_tui::client::{Hub as ConsoleHub, Session};
    use prost::Message;
    use serde_json::{json, Value};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED
        || !agora_platform::PTY_SUPPORTED
        || std::env::consts::FAMILY != "unix"
    {
        return;
    }
    let fake = fake_agent_bin::path_buf();
    let mut hub = hubside("laptop");
    // A hub that keeps teams and leaders' grants, as the real one does (`HUB_CAPABILITIES`).
    Arc::get_mut(&mut hub.state)
        .expect("not shared yet")
        .support
        .capabilities
        .extend([
            agora_protocol::handshake::TEAM_V1.to_string(),
            agora_protocol::handshake::TEAM_LEADER_GIVE_V1.to_string(),
            agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1.to_string(),
        ]);
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("account-step8");
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    // The owner's device: registered on the hub as the owner's and trusted on the machine by hand (so as the owner's). Another device
    // the machine trusts, but not as the owner's.
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    let (other, _) = agora_tui::device::Device::generate().unwrap();
    {
        let at = server::now_ms();
        let name = "Browser".to_string();
        let message =
            agora_hub::devices::register_message(&device.id, &name, &device.public_key(), at);
        agora_hub::devices::Devices::new(hub.state.hub.store())
            .register(
                "owner",
                &v1::DeviceRegister {
                    device_id: device.id.clone(),
                    name,
                    public_key: device.public_key(),
                    signed_at_ms: at,
                    signature: device.sign(&message).unwrap(),
                },
                at,
            )
            .unwrap();
    }
    let data = dir.join("data");
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&manifests).unwrap();
    let trusted = data.join(agora_node::approvals::TRUSTED_DEVICES_FILE);
    agora_node::approvals::trust_device(&trusted, &device.id, &device.public_key_hex()).unwrap();
    agora_node::device_trust::confirm(&trusted, &other.id, &other.public_key(), false).unwrap();
    // The leader: the fake agent over ACP, whose mesh the test speaks through its relay.
    std::fs::write(
        manifests.join("acp-fake.toml"),
        format!(
            "kind = \"acp-fake\"\ndisplay_name = \"Fake ACP\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"acp-bridge\", \"--\", {:?}, \"--acp\", \"--relay-session\"]\n",
            env!("CARGO_BIN_EXE_agora"),
            fake.to_string_lossy()
        ),
    )
    .unwrap();
    // A kind with accounts: writes the account folder it was given into a file named by its pid, then waits.
    std::fs::write(
        manifests.join("probe.toml"),
        r#"kind = "probe"
display_name = "Probe"
version = "1"
min_engine = 4
[process]
launch = ['sh', '-c', 'printf "cfg=[%s]\n" "$RM_ACC_HOME" > acct-$$.txt; sleep 60']
[accounts]
config_dir_env = "RM_ACC_HOME"
status = ['sh', '-c', 'test -f "$RM_ACC_HOME/signed-in"']
"#,
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: data.clone(),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![repo.clone()],
        limits: Default::default(),
    };
    // Two accounts for the kind, both signed in: `work` is the kind's choice, `other_account` the one asked for.
    let store = agora_node::accounts::AccountStore::in_node(
        &data,
        agora_node::daemon::node_home(&cfg).as_deref(),
    );
    let work = store.add("probe", "Work").unwrap();
    let alt = store.add("probe", "Other").unwrap();
    for a in [&work, &alt] {
        std::fs::write(store.ready_root(&a.id).unwrap().join("signed-in"), "").unwrap();
    }
    store.choose("probe", Some(&work.id)).unwrap();
    let work_root = format!("cfg=[{}]", store.ready_root(&work.id).unwrap().display());
    let alt_root = format!("cfg=[{}]", store.ready_root(&alt.id).unwrap().display());
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let out = MeshOut::new();
    node.mesh.set_remote(out.clone());
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    link.grants = Some(Arc::clone(&node.grants));
    link.mesh_out = Some(out);
    link.mesh = Some(Arc::clone(&node.mesh));
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    wait("the node to be online in the hub", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("laptop")
            .is_some_and(|n| n.online)
    });
    let now = server::now_ms;
    // Which runs of the kind started, and in which account folder: each writes `acct-<pid>.txt` in the folder it runs in (the project,
    // or a worktree of it), anywhere under the test's folder.
    let canonical = agora_platform::canonicalize_plain(&repo).unwrap();
    let root = dir.to_path_buf();
    let runs = move || -> Vec<String> {
        let mut found = Vec::new();
        let mut folders = vec![root.clone()];
        while let Some(folder) = folders.pop() {
            for e in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                let Ok(t) = e.file_type() else { continue };
                if t.is_dir() && e.file_name() != ".git" {
                    folders.push(e.path());
                } else if t.is_file() && e.file_name().to_string_lossy().starts_with("acct-") {
                    if let Ok(text) = std::fs::read_to_string(e.path()) {
                        found.push(text.trim_end().to_string());
                    }
                }
            }
        }
        found.sort();
        found
    };

    // 1. The leader, and its grant. The owner names the agent leader, bound to its run, and signs it a grant with every action a grant
    // can carry, including starts with skipped permissions. A grant that would carry starting an agent is refused.
    let mut local = Client::connect(&cfg.socket).unwrap();
    let lead = match local
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "acp-fake".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    {
        Some(Ok_::AgentStart(s)) => s.agent_id,
        other => panic!("{other:?}"),
    };
    let lead_key = format!("laptop/{lead}");
    wait("the leader reaches the hub with its project", || {
        hub.state
            .hub
            .view()
            .0
            .agents
            .get(&lead_key)
            .is_some_and(|a| !a.project_id.is_empty())
    });
    let project = hub.state.hub.view().0.agents[&lead_key].project_id.clone();
    wait("the link agreed on leaders' grants", || {
        hub.state
            .hub
            .router()
            .nodes_with(agora_protocol::handshake::TEAM_LEADER_GIVE_V1)
            .iter()
            .any(|n| n == "laptop")
    });
    // The leader's mesh, through the fake agent's relay. A task on the project's board makes the machine its board's writer, which keeps
    // the project's team.
    let mut leader = adapter_relay(&node.mesh.socket_path(&AgentId::new(&lead)));
    mcp(
        &mut leader,
        1,
        "initialize",
        json!({"protocolVersion": "2025-03-26"}),
    );
    let created = mcp(
        &mut leader,
        2,
        "tools/call",
        json!({"name": "task_create", "arguments": {"title": "Start a helper"}}),
    );
    assert_ne!(created["isError"], true, "{created}");
    let run = node
        .supervisor
        .lock()
        .unwrap()
        .list()
        .into_iter()
        .find(|a| a.id.as_str() == lead)
        .and_then(|a| a.run_id)
        .expect("the leader's run");
    let mut window = hub.client(addr);
    let f = |stream_id, kind, payload| Frame {
        stream_id,
        kind,
        seq: None,
        payload,
    };
    hub.rt
        .block_on(window.send(&f(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        )))
        .unwrap();
    let mut sent = 0;
    let mut call = |cmd: Cmd| -> v1::CommandResponse {
        sent += 1;
        let request = v1::CommandRequest {
            request_id: format!("step8-{sent}"),
            target_node: String::new(),
            command: Some(cmd),
            ..Default::default()
        };
        hub.rt.block_on(async {
            window
                .send(&f(STREAM_COMMANDS, 0, request.encode_to_vec()))
                .await
                .unwrap();
            loop {
                let frame = tokio::time::timeout(Duration::from_secs(20), window.recv())
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap();
                if (frame.stream_id, frame.kind) == (STREAM_COMMANDS, 1) {
                    let r = v1::CommandResponse::decode(frame.payload.as_slice()).unwrap();
                    if r.request_id == request.request_id {
                        return r;
                    }
                }
            }
        })
    };
    let team_version = |r: &v1::CommandResponse| match &r.result {
        Some(v1::command_response::Result::Ok(v1::CommandOk {
            result: Some(Ok_::Team(t)),
        })) => t.team_version,
        other => panic!("{other:?}"),
    };
    let identity = v1::TeamAgentIdentity {
        node_id: "laptop".into(),
        agent_id: lead.clone(),
        first_run_id: run.to_vec(),
    };
    let named = call(Cmd::TeamRoleSet(v1::TeamRoleSet {
        project_id: project.clone(),
        expected_team_version: 0,
        agent: Some(identity.clone()),
        expected_run_id: run.to_vec(),
        change: Some(v1::team_role_set::Change::Role(v1::TeamRole::Leader as i32)),
    }));
    assert_eq!(team_version(&named), 1);
    let grant_of = |actions: &[&str], nonce: &str| {
        let at = now();
        let mut grant = v1::TeamGrant {
            project_id: project.clone(),
            leader: Some(identity.clone()),
            bound_run_id: run.to_vec(),
            team_version: 2,
            actions: actions.iter().map(|a| a.to_string()).collect(),
            include_skip_permissions: true,
            issued_at_ms: at,
            expires_at_ms: at + agora_protocol::team_grant::DEFAULT_GRANT_MS,
            nonce: nonce.into(),
            signer_device_id: device.id.clone(),
            signature: Vec::new(),
        };
        grant.signature = device
            .sign(&agora_protocol::team_grant::message_of(&grant))
            .unwrap();
        Cmd::TeamGrantSet(v1::TeamGrantSet {
            project_id: project.clone(),
            expected_team_version: 1,
            change: Some(v1::team_grant_set::Change::Grant(grant)),
        })
    };
    let refused_code = |r: &v1::CommandResponse| match &r.result {
        Some(v1::command_response::Result::Err(e)) => e.code.clone(),
        other => panic!("taken: {other:?}"),
    };
    // Until the hub has seen the machine's board, a grant has no machine to go to (`protocol.capability_missing`); a refused grant
    // changes nothing, so it is asked again.
    for actions in [&["start"][..], &["give", "agent_start"][..]] {
        let mut code = String::new();
        wait("the hub to take a grant for the project's board", || {
            code = refused_code(&call(grant_of(actions, "00000000000000000000000000000001")));
            code != "protocol.capability_missing"
        });
        assert_eq!(
            code, "protocol.invalid_message",
            "a grant carrying {actions:?}"
        );
    }
    let granted = call(grant_of(
        &agora_protocol::team_grant::ACTIONS,
        "0123456789abcdef0123456789abcdef",
    ));
    assert_eq!(team_version(&granted), 2);
    // The machine keeps the grant: it lists `task_give` to its leader.
    let mut id = 2;
    wait("the leader is offered task_give", || {
        id += 1;
        let list = mcp(&mut leader, id, "tools/list", json!({}));
        list["tools"]
            .as_array()
            .is_some_and(|t| t.iter().any(|t| t["name"] == "task_give"))
    });

    // 2. The launch, through the hub. Naming the other account without the owner's signature starts nothing.
    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let mut session = Session::connect(&console, "client-token").unwrap();
    let folder = canonical.to_string_lossy().into_owned();
    let info = session
        .inspect_folder(
            "laptop",
            &folder,
            device
                .authorize("laptop", "inspect", &folder, "", "", false, false, now())
                .unwrap(),
        )
        .unwrap();
    let launch = |by: Option<&agora_tui::device::Device>, account: &str| v1::AgentLaunch {
        path: info.path.clone(),
        project_id: info.project_id.clone(),
        kind: "probe".into(),
        authorization: by.and_then(|d| {
            d.authorize_launch_with_account(
                "laptop",
                &info.path,
                "probe",
                &info.project_id,
                false,
                false,
                &[],
                &[],
                &[],
                account,
                now(),
            )
        }),
        account_id: account.into(),
        ..Default::default()
    };
    assert_eq!(
        session.launch_in("laptop", launch(None, &alt.id)),
        Err("approval.signature_invalid".to_string()),
        "a launch naming an account with no signature"
    );
    assert_eq!(
        session.launch_in("laptop", launch(Some(&other), &alt.id)),
        Err("auth.forbidden".to_string()),
        "a launch naming an account signed by a device that is not the owner's"
    );
    // The control: the device that is not the owner's may still start the kind in its chosen account.
    let plain = session
        .launch_in("laptop", launch(Some(&other), ""))
        .unwrap();
    wait("the plain launch to start in the kind's choice", || {
        runs() == [work_root.clone()]
    });
    // Signed by the owner's device: it starts in the account it names.
    let chosen = session
        .launch_in("laptop", launch(Some(&device), &alt.id))
        .unwrap();
    wait(
        "the owner's launch to start in the account it named",
        || runs().len() == 2,
    );
    assert_eq!(runs(), {
        let mut v = vec![alt_root.clone(), work_root.clone()];
        v.sort();
        v
    });

    // 3. The leader asks for a start naming the account. Its grant stands in for nothing: the person's start card is raised.
    let sock = node.mesh.socket_path(&AgentId::new(&lead));
    let ask = |account: &str| {
        let sock = sock.clone();
        let account = account.to_string();
        std::thread::spawn(move || {
            let mut conn = adapter_relay(&sock);
            mcp(
                &mut conn,
                1,
                "initialize",
                json!({"protocolVersion": "2025-03-26"}),
            );
            mcp(
                &mut conn,
                2,
                "tools/call",
                json!({"name": "agent_start", "arguments": {"kind": "probe", "account": account, "prompt": "go"}}),
            )
        })
    };
    let card = |asked: &std::thread::JoinHandle<Value>| {
        let mut found = None;
        wait("the person's start card for the leader's request", || {
            assert!(
                !asked.is_finished(),
                "the leader's call ended before any card"
            );
            found =
                node.approvals.waiting().into_iter().find(|p| {
                    p.action == agora_node::approvals::START_ACTION && p.agent_id == lead
                });
            found.is_some()
        });
        found.unwrap()
    };
    let decide = |p: &agora_node::approvals::Pending, approved: bool| {
        let message = agora_node::approvals::start_signed_message(
            "laptop", &p.id, approved, 0, false, &p.detail,
        );
        Client::connect(&cfg.socket)
            .unwrap()
            .call(Cmd::ApprovalResolve(v1::ApprovalResolve {
                approval_id: p.id.clone(),
                approved,
                signer_device_id: device.id.clone(),
                signature: device.sign(&message).unwrap(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap();
    };
    let before = runs();
    let refused = ask(&alt.id);
    let p = card(&refused);
    assert!(
        !p.detail.contains(&alt.id) && !p.detail.contains(&work.id),
        "the card names an account: {}",
        p.detail
    );
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(runs(), before, "a start before the person decided");
    decide(&p, false);
    let answer = refused.join().unwrap();
    assert!(
        answer.to_string().contains("mesh.start_denied"),
        "the refused start answered {answer}"
    );
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(runs(), before, "a refused start started");
    // Approved by the person, it starts, in the kind's chosen account: the account the leader named is not used.
    let approved = ask(&alt.id);
    let p = card(&approved);
    decide(&p, true);
    let answer = approved.join().unwrap();
    assert_ne!(answer["isError"], true, "{answer}");
    wait("the approved start to run", || {
        runs().len() == before.len() + 1
    });
    let mut expected = before.clone();
    expected.push(work_root.clone());
    expected.sort();
    assert_eq!(
        runs(),
        expected,
        "the leader's start ran in another account than the kind's choice"
    );

    for id in [plain, chosen] {
        let local = id.strip_prefix("laptop/").unwrap().to_string();
        let _ = session.stop_agent("laptop", &local);
    }
    drop(leader);
    drop(session);
    drop(node);
}

/// ADR-0066: launch settings (model, effort) through a real hub and node. A launch the user's device signed over its settings starts with
/// exactly them; a hub that adds, changes or drops one (here: a client that sends other settings than it signed) gets
/// `approval.signature_invalid` and nothing starts; unknown or invalid ones are refused before anything starts. An agent's `agent_start`
/// with settings reaches the window as an approval card that lists them, is decided only over a signature that covers them, and the helper
/// starts with exactly what the card showed.
#[test]
fn launch_settings_are_signed_through_the_hub_and_an_agents_start_shows_them_on_the_card() {
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    use agora_tui::client::{Hub as ConsoleHub, Session};
    use std::io::{BufRead, BufReader, Write};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("launch-settings");
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    // Reports its own arguments to a file named by its pid, then waits. It has an `[mcp]` section, so it is in the mesh and may ask.
    // ADR-0158: the fake agent writes its arguments (`probe-<pid>.json` in its folder) and holds, and its relay carries the test's
    // mesh connections from inside its own tree.
    let probe_launch = serde_json::to_string(&[
        fake_agent_bin::path(),
        "--probe-directory".into(),
        "probe-{pid}.json".into(),
        "--relay".into(),
    ])
    .unwrap();
    std::fs::write(
        manifests.join("probe.toml"),
        r#"kind = "probe"
display_name = "Probe"
version = "1"
min_engine = 3
[process]
launch = PROBE_LAUNCH
[[launch.setting]]
id = "model"
label = "setting-model"
args = ["--model", "{value}"]
[[launch.setting]]
id = "effort"
label = "setting-effort"
args = ["--effort", "{value}"]
values = ["low", "high"]
[mcp]
method = "cli_flag"
path = ".mcp.json"
flag = ["--mcp-config", "{config_file}"]
"#
        .replace("PROBE_LAUNCH", &probe_launch),
    )
    .unwrap();
    let pick = tmp("launch-settings-pick");
    std::fs::create_dir_all(pick.join("app")).unwrap();
    git(&pick.join("app"), &["init", "-q", "-b", "main"]);
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    let (stranger, _) = agora_tui::device::Device::generate().unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    agora_node::approvals::trust_device(
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &device.id,
        &device.public_key_hex(),
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: data,
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    link.grants = Some(Arc::clone(&node.grants));
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    wait("the node to be online in the hub", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("laptop")
            .is_some_and(|n| n.online)
    });
    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let mut session = Session::connect(&console, "client-token").unwrap();
    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let app = pick.join("app").to_string_lossy().into_owned();
    let inspect_auth = device
        .authorize("laptop", "inspect", &app, "", "", false, false, now())
        .unwrap();
    let info = session
        .inspect_folder("laptop", &app, inspect_auth)
        .unwrap();
    let pairs = |v: &[(&str, &str)]| -> Vec<(String, String)> {
        v.iter()
            .map(|(i, x)| ((*i).to_string(), (*x).to_string()))
            .collect()
    };
    let launch =
        |who: &agora_tui::device::Device, signed: &[(&str, &str)], sent: &[(&str, &str)]| {
            v1::AgentLaunch {
                path: info.path.clone(),
                project_id: info.project_id.clone(),
                kind: "probe".into(),
                authorization: who.authorize_launch_with_settings(
                    "laptop",
                    &info.path,
                    "probe",
                    &info.project_id,
                    false,
                    false,
                    &[],
                    &[],
                    &pairs(signed),
                    now(),
                ),
                settings: sent
                    .iter()
                    .map(|(i, x)| v1::LaunchSetting {
                        id: (*i).into(),
                        value: (*x).into(),
                    })
                    .collect(),
                ..Default::default()
            }
        };
    let both = [("model", "gpt-6.1-sol"), ("effort", "high")];
    let agents = || hub.state.hub.view().0.agents.len();
    // Whatever a hub (or anyone between the window and the machine) does to the settings after the user signed, nothing starts.
    for (signed, sent) in [
        (
            &both[..],
            &[("model", "gpt-6.1-terra"), ("effort", "high")][..],
        ),
        (
            &both[..],
            &[("effort", "high"), ("model", "gpt-6.1-sol")][..],
        ),
        (&both[..], &[("model", "gpt-6.1-sol")][..]),
        (
            &both[..],
            &[
                ("model", "gpt-6.1-sol"),
                ("effort", "high"),
                ("mode", "plan"),
            ][..],
        ),
        (&[][..], &both[..]),
    ] {
        assert_eq!(
            session.launch_in("laptop", launch(&device, signed, sent)),
            Err("approval.signature_invalid".to_string()),
            "{sent:?}"
        );
    }
    // A device the machine does not trust cannot sign settings in.
    assert_eq!(
        session.launch_in("laptop", launch(&stranger, &both, &both)),
        Err("approval.signature_invalid".to_string())
    );
    // Signed exactly, but the machine's manifest does not declare it, or does not take the value: refused before anything starts.
    let unknown = [("mode", "plan")];
    assert_eq!(
        session.launch_in("laptop", launch(&device, &unknown, &unknown)),
        Err("agent.setting_unknown".to_string())
    );
    let invalid = [("effort", "max")];
    assert_eq!(
        session.launch_in("laptop", launch(&device, &invalid, &invalid)),
        Err("agent.setting_invalid".to_string())
    );
    assert_eq!(agents(), 0, "nothing started");
    // The launch the user signed starts with exactly its settings, applied after the manifest's own command.
    let parent = session
        .launch_in("laptop", launch(&device, &both, &both))
        .unwrap();
    wait("the agent to appear in the hub", || {
        hub.state.hub.view().0.agents.contains_key(&parent)
    });
    let reported = |needle: &str| -> Option<Vec<String>> {
        std::fs::read_dir(&info.path).ok()?.flatten().find_map(|e| {
            let text = std::fs::read_to_string(e.path()).ok()?;
            let name = e.file_name().to_string_lossy().into_owned();
            // Not the `.json.tmp` it is written as first: that one can be renamed between this listing and the read.
            let args: Vec<String> = (name.starts_with("probe-") && name.ends_with(".json"))
                .then(|| serde_json::from_str::<serde_json::Value>(&text).ok())
                .flatten()?["args"]
                .as_array()?
                .iter()
                .filter_map(|a| a.as_str().map(str::to_string))
                .collect();
            args.iter().any(|a| a.contains(needle)).then_some(args)
        })
    };
    // The fake agent writes its arguments whole once it runs.
    wait("the agent to report its arguments", || {
        reported("--model").is_some_and(|args| args.iter().any(|a| a == "high"))
    });
    let got = reported("--model").unwrap();
    let at = got.iter().position(|a| a == "--model").unwrap();
    assert_eq!(
        got[at..at + 4],
        ["--model", "gpt-6.1-sol", "--effort", "high"]
    );

    // The agent asks for a helper with a model: the window gets a card that lists it.
    let local_id = parent.strip_prefix("laptop/").unwrap().to_string();
    let socket = node.mesh.socket_path(&AgentId::new(&local_id));
    let mut conn = relay_connect(&socket);
    conn.set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let mut reader = BufReader::new(conn.try_clone().unwrap());
    let mut say = |value: serde_json::Value| writeln!(conn, "{value}").unwrap();
    say(serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}));
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    say(
        serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "agent_start", "arguments": {"kind": "probe", "settings": {"effort": "low", "model": "gpt-6.1-terra"}}}}),
    );
    wait("the card to reach the hub", || {
        hub.state
            .hub
            .view()
            .0
            .approvals
            .values()
            .any(|a| a.action == "agent.start")
    });
    let (key, card) = hub
        .state
        .hub
        .view()
        .0
        .approvals
        .iter()
        .find(|(_, a)| a.action == "agent.start")
        .map(|(k, a)| (k.clone(), a.detail.clone()))
        .unwrap();
    let local_approval = key.strip_prefix("laptop/").unwrap().to_string();
    let shown: serde_json::Value = serde_json::from_str(&card).unwrap();
    assert_eq!(
        shown["settings"],
        serde_json::json!([
            {"id": "model", "label": "setting-model", "value": "gpt-6.1-terra"},
            {"id": "effort", "label": "setting-effort", "value": "low"},
        ]),
        "in the manifest's order, with its labels"
    );
    let signed = agora_node::approvals::detail_settings(&card);
    let resolve = |session: &mut Session, signature: Vec<u8>| {
        session.command(
            "laptop",
            Cmd::ApprovalResolve(v1::ApprovalResolve {
                approval_id: local_approval.clone(),
                approved: true,
                signer_device_id: device.id.clone(),
                signature,
                helper_grant: 0,
                helpers_may_start: false,
                ..Default::default()
            }),
            Duration::from_secs(15),
        )
    };
    let sign = |m: Vec<u8>| device.sign(&m).unwrap();
    // The v1 message does not name the settings; other settings and a changed card do not match what was shown.
    let mut changed = signed.clone();
    changed[0].1 = "gpt-6.1-sol".into();
    for attempt in [
        agora_tui::device::start_message("laptop", &local_approval, true, 0, false, &card),
        agora_tui::device::start_message_v2(
            "laptop",
            &local_approval,
            true,
            0,
            false,
            &changed,
            &card,
        ),
        agora_tui::device::start_message_v2("laptop", &local_approval, true, 0, false, &[], &card),
    ] {
        assert_eq!(
            resolve(&mut session, sign(attempt)),
            Err("approval.signature_invalid".to_string())
        );
    }
    assert_eq!(node.approvals.pending_count(), 1, "still waiting");
    // The terminal console's own answer (ADR-0066): it reads the card from the hub's snapshot, shows its settings and signs over
    // `agora-approval-start-v2` by itself, with no help from this test. A stranger's key is still refused, and the request keeps waiting.
    let console_snapshot = {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let mut fresh = Session::connect(&console, "client-token").unwrap();
            if let agora_tui::client::Update::Snapshot(s) = fresh.next(Duration::from_secs(2)) {
                if s.approvals.iter().any(|a| a.action == "agent.start") {
                    break *s;
                }
            }
            assert!(Instant::now() < end, "the card never reached the console");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let shown_rows =
        agora_tui::client::decision_message("laptop", &local_approval, "agent.start", &card, true);
    assert!(shown_rows.starts_with(b"agora-approval-start-v2\0"));
    let (stranger, _) = agora_tui::device::Device::generate().unwrap();
    assert_eq!(
        session.resolve_first_approval(&console_snapshot, &stranger, true),
        Err("approval.signature_invalid".to_string())
    );
    assert_eq!(node.approvals.pending_count(), 1, "still waiting");
    // The machine answers once the helper's row is on disk (t-10692), so on a very slow disk the console's 15 seconds can end first. That is
    // no refusal: the decision was taken, and the start's own answer below says so.
    let answered = session.resolve_first_approval(&console_snapshot, &device, true);
    assert!(
        answered == Ok(true) || answered == Err("node.timeout".to_string()),
        "{answered:?}"
    );
    line.clear();
    reader.read_line(&mut line).unwrap();
    let reply: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert!(reply["result"]["isError"] != true, "{reply}");
    wait("the helper to report its arguments", || {
        reported("gpt-6.1-terra").is_some()
    });
    let got = reported("gpt-6.1-terra").unwrap();
    let at = got.iter().position(|a| a == "--model").unwrap();
    assert_eq!(
        got[at..at + 4],
        ["--model", "gpt-6.1-terra", "--effort", "low"]
    );
    drop(node);
    let _ = std::fs::remove_dir_all(&pick);
}

#[test]
fn the_terminal_console_keeps_a_forget_refusals_permission_details() {
    use agora_hub::users::{Access, Role};
    use agora_tui::client::{Hub as ConsoleHub, Session};
    struct Viewer;
    impl ClientAuth for Viewer {
        fn check(&self, token: &str) -> bool {
            token == "client-token"
        }
        fn access(&self, token: &str) -> Option<Access> {
            self.check(token).then(|| Access {
                role: Role::Viewer,
                user: "viewer".into(),
                projects: None,
                session: String::new(),
                session_key: None,
            })
        }
    }
    let mut hub = hubside("laptop");
    Arc::get_mut(&mut hub.state).unwrap().auth = Box::new(Viewer);
    let addr = hub.listen("127.0.0.1:0");
    let home_forget_viewer = tmp("forget-viewer");
    let sink = sink_with_agent(&home_forget_viewer, "laptop");
    sink.record_bodies(vec![agora_protocol::v1::event::Body::AgentExited(
        agora_protocol::v1::AgentExited {
            agent_id: "agent-1".into(),
            exit_code: 0,
            ..Default::default()
        },
    )]);
    let _link = spawn(Arc::clone(&sink), hub.link(addr)).unwrap();
    wait("the closed agent", || {
        hub.state
            .hub
            .view()
            .0
            .agents
            .get("laptop/agent-1")
            .is_some_and(|a| !a.running)
    });
    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let mut session = Session::connect(&console, "client-token").unwrap();
    let error = session.forget_agent("laptop/agent-1").unwrap_err();
    assert_eq!(error.code, "auth.forbidden");
    assert_eq!(
        error.params["action"].value,
        Some(agora_protocol::v1::param_value::Value::Str(
            "AgentForget".into()
        ))
    );
    assert!(!hub.state.hub.view().0.agents["laptop/agent-1"].forgotten);
}

/// The running node can publish its own resource count before a poll sees ours in the view.
/// The hub's live stream proves it processed the event. Check the node's acknowledgement through that same sequence.
fn check_enrolled_event(hub: &Hub, events: &EventSink, id: &str, count: u32) {
    use agora_protocol::v1::event::Body;

    let live = hub.subscribe(None).unwrap().live;
    events.node_resources(id, count, count, 0);
    let deadline = Instant::now() + Duration::from_secs(20);
    let seq = loop {
        let event = live
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("the enrolled node's resource event")
            .event;
        if event.producer_id == id
            && matches!(&event.body, Some(Body::NodeResources(r))
                if r.node_id == id && r.agents_running == count && r.terminals_open == count)
        {
            break event.seq;
        }
    };
    wait(
        "the enrolled node's resource event to be acknowledged",
        || events.acked() >= seq,
    );
}

/// Found on macOS: a machine whose node ran once before it was enrolled has events recorded as `local` in its buffer. After
/// `agora node enroll` the node used to replay them, the hub ended the connection because they name another node than the
/// certificate, and the node saw only "connection reset", forever. Now the node sets the unlinked log aside at start (renamed, never
/// deleted), links at once under its enrolled name, and its new events reach the hub.
#[test]
fn a_node_that_ran_before_it_was_enrolled_links_and_its_new_events_arrive() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let hub = hubside("mac-tm3");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("before-enroll");
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = |id: &str| agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: id.into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(dir.join("manifests")),
        projects: vec![],
        limits: Default::default(),
    };
    // Not enrolled yet: the node runs as `local` and records events nobody acknowledges.
    {
        let node = agora_node::daemon::Node::start(&cfg("local")).unwrap();
        node.events
            .checkout_discovered("local", "proj", Path::new("/work/proj"));
        node.events.node_resources("local", 1, 1, 0);
        assert!(node.events.next_seq() > 2);
    }
    // Enrolled, started again under the certificate's name.
    let node = agora_node::daemon::Node::start(&cfg("mac-tm3")).unwrap();
    assert_eq!(
        node.events_set_aside.as_ref().map(|s| s.old_id.as_str()),
        Some("local"),
        "the node says it set the unlinked events aside"
    );
    let _link = spawn(Arc::clone(&node.events), hub.link(addr)).unwrap();
    wait("the enrolled node to be online in the hub", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("mac-tm3")
            .is_some_and(|n| n.online)
    });
    check_enrolled_event(&hub.state.hub, &node.events, "mac-tm3", 4);
    assert!(!hub.state.hub.view().0.nodes.contains_key("local"));
    // The old events are kept beside the new log, never deleted.
    let kept: Vec<String> = std::fs::read_dir(dir.join("data").join("events"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("events.local.") && n.ends_with(".log"))
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
}

/// When the hub ends a node's connection because an event names another node, it says why with a stable code before it closes,
/// and the node's link reports that code instead of a bare reset.
#[test]
fn the_hub_says_why_it_refuses_events_that_name_another_node() {
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    // A buffer written under another name, sent over the certificate of `laptop`.
    let home_mismatch = tmp("mismatch");
    let sink = sink_with_agent(&home_mismatch, "someone-else");
    let link = hub.link(addr);
    let stop = std::sync::atomic::AtomicBool::new(false);
    let r = hub
        .rt
        .block_on(agora_node::uplink_client::run_once(&link, &sink, &stop));
    match r {
        Err(agora_node::uplink_client::LinkError::Refused(code)) => {
            assert_eq!(code, "protocol.producer_mismatch");
        }
        other => panic!("expected a refusal with a code, got {other:?}"),
    }
    assert_eq!(sink.acked(), 0);
    assert!(!hub.state.hub.view().0.nodes.contains_key("someone-else"));
}

/// Found on macOS in review: a node enrolled as one name, linked and fully acknowledged, then enrolled again under another name,
/// still replayed the old name's events (a resync from 1 reached them) and was refused forever. Any log of another producer is set
/// aside, not only `local`'s.
#[test]
fn a_node_enrolled_again_under_another_name_links_and_keeps_the_old_log() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let hub = hubside("mac-tm4");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("re-enroll");
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = |id: &str| agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: id.into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(dir.join("manifests")),
        projects: vec![],
        limits: Default::default(),
    };
    // First enrollment: linked, everything acknowledged.
    {
        let node = agora_node::daemon::Node::start(&cfg("mac-tm4")).unwrap();
        assert!(node.events_set_aside.is_none());
        node.events
            .checkout_discovered("mac-tm4", "proj", Path::new("/work/proj"));
        let events = Arc::clone(&node.events);
        let _link = spawn(Arc::clone(&events), hub.link(addr)).unwrap();
        // The node stops while linked, so even its last event (`NodeOffline`) is acknowledged: nothing of the old name waits.
        drop(node);
        wait("the first name to be acknowledged", || {
            events.acked() == events.next_seq() - 1 && events.acked() >= 3
        });
    }
    // Enrolled again under a new name.
    let (cert, key) = hub.enroll("mac-tm4b");
    let node = agora_node::daemon::Node::start(&cfg("mac-tm4b")).unwrap();
    assert_eq!(
        node.events_set_aside.as_ref().map(|s| s.old_id.as_str()),
        Some("mac-tm4")
    );
    let mut link = hub.link(addr);
    (link.cert_pem, link.key_pem) = (cert, key);
    let _link = spawn(Arc::clone(&node.events), link).unwrap();
    wait("the new name to be online", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("mac-tm4b")
            .is_some_and(|n| n.online)
    });
    check_enrolled_event(&hub.state.hub, &node.events, "mac-tm4b", 5);
    let names: Vec<String> = std::fs::read_dir(dir.join("data").join("events"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    let logs = names
        .iter()
        .filter(|n| n.starts_with("events.mac-tm4.") && n.ends_with(".log"))
        .count();
    let acks = names
        .iter()
        .filter(|n| n.starts_with("events.mac-tm4.") && n.ends_with(".ack"))
        .count();
    assert_eq!((logs, acks), (1, 1), "{names:?}");
    drop(_link);
    drop(node);
    // Back to not enrolled: the enrolled name's log is set aside again, never mixed with `local` events.
    let node = agora_node::daemon::Node::start(&cfg("local")).unwrap();
    assert_eq!(
        node.events_set_aside.as_ref().map(|s| s.old_id.as_str()),
        Some("mac-tm4b")
    );
}

/// The node writes its link state where `agora status` reads it: a closed port gives a refusal code and never "up"; a real hub gives
/// "up" once the hub has taken the connection.
#[test]
fn the_node_reports_its_hub_link_state_for_status() {
    use agora_node::link_state::{LinkState, REFUSED, UNREACHABLE};
    // A port nothing listens on.
    let closed = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap()
    };
    let hub = hubside("laptop");
    let dir = tmp("link-state");
    std::fs::create_dir_all(&dir).unwrap();
    let home_link_state_events = tmp("link-state-events");
    let sink = sink_with_agent(&home_link_state_events, "laptop");
    let mut link = hub.link(closed);
    link.state_dir = Some(dir.clone());
    let _refused = spawn(Arc::clone(&sink), link).unwrap();
    wait("a refusal to be recorded", || {
        matches!(LinkState::read(&dir), Some(LinkState::Down { code, .. })
            // Windows gives up on a closed loopback port as a timeout, Unix refuses it.
            if code == REFUSED || (cfg!(windows) && code == UNREACHABLE))
    });
    assert_ne!(LinkState::read(&dir), Some(LinkState::Up));

    let addr = hub.listen("127.0.0.1:0");
    let up_dir = tmp("link-state-up");
    std::fs::create_dir_all(&up_dir).unwrap();
    let mut link = hub.link(addr);
    link.state_dir = Some(up_dir.clone());
    let _up = spawn(sink, link).unwrap();
    wait("the link to be recorded as up", || {
        LinkState::read(&up_dir) == Some(LinkState::Up)
    });
}

/// #1016: a message between two agents on one machine reaches the hub's store and a subscribed window within 2 s, on its own: no
/// later event of the node is needed to carry it (the supervision tick drains the broker's events every 100 ms, the uplink sends
/// what the log holds every 50 ms). Coverage for the report; it passed before any change, as did the same path with real
/// `agora-fake-agent --acp` agents, `agora node run` and `agora hub run` in a browser.
#[test]
fn a_message_between_agents_on_one_machine_reaches_the_hub_and_a_window_on_its_own() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    use agora_hub::store::EventStore;
    use agora_mesh::broker::AgentInfo;
    use agora_protocol::frame::{kinds, STREAM_EVENTS};
    use agora_protocol::v1::event::Body;
    use prost::Message as _;
    let hub = hubside("alpha");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("local-message");
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "alpha".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(dir.join("manifests")),
        projects: vec![],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    let _up = spawn(Arc::clone(&node.events), link).unwrap();
    let register = |id: &str| {
        node.mesh
            .register(AgentInfo {
                id: AgentId::new(id),
                kind: "shell".into(),
                node: "alpha".into(),
                project: "p".into(),
                label: String::new(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap()
    };
    let a_sock = register("a1");
    let _b_sock = register("a2");
    wait("the node to be online", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("alpha")
            .is_some_and(|x| x.online)
    });
    let posted = || -> Vec<(String, String, String)> {
        hub.state
            .hub
            .store()
            .events_after(0, 10_000)
            .unwrap()
            .iter()
            .filter_map(|e| {
                let ev = agora_protocol::v1::Event::decode(e.payload.as_slice()).ok()?;
                match ev.body? {
                    Body::MessagePosted(m) if m.body == "hello next door" => {
                        Some((ev.producer_id, m.from_agent_id, m.to))
                    }
                    _ => None,
                }
            })
            .collect()
    };
    // A window subscribed before the message: it must get it live.
    let mut window = hub.client(addr);
    hub.rt.block_on(async {
        window
            .send(&agora_protocol::Frame {
                stream_id: STREAM_EVENTS,
                kind: kinds::SUBSCRIBE,
                seq: None,
                payload: agora_protocol::v1::Subscribe::default().encode_to_vec(),
            })
            .await
            .unwrap();
        // Subscribed once its snapshot is here: a message the hub took before it would be in no snapshot and never come live.
        while next_frame(&mut window).await.kind != kinds::SNAPSHOT {}
    });
    let mut conn = agora_platform::local_connect(&a_sock).unwrap();
    mcp(
        &mut conn,
        1,
        "initialize",
        serde_json::json!({"protocolVersion": "2025-03-26"}),
    );
    let sent = mcp(
        &mut conn,
        2,
        "tools/call",
        serde_json::json!({"name": "send_message", "arguments": {"to": "a2", "body": "hello next door"}}),
    );
    assert_ne!(sent["isError"], true, "{sent}");
    // Nothing else happens on the node: the message alone must get there, well within the window's one second plus slack.
    let start = Instant::now();
    let limit = Duration::from_secs(2);
    let end = start + limit;
    while posted().is_empty() {
        assert!(
            Instant::now() < end,
            "the message between agents on one machine did not reach the hub at {}:{} after {:.2?} (limit {limit:.0?}, against 1 s window slack, load={})",
            file!(),
            line!(),
            start.elapsed(),
            load_note()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        posted(),
        [("alpha".into(), "a1".into(), "a2".into())],
        "one copy, from the sender's node"
    );
    // And the window has it, live, within the same deadline.
    let seen = hub.rt.block_on(async {
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let Ok(Ok(Some(f))) = tokio::time::timeout(left, window.recv()).await else {
                break false;
            };
            if (f.stream_id, f.kind) != (STREAM_EVENTS, kinds::POSITIONED_EVENT) {
                continue;
            }
            let Ok(d) = agora_protocol::v1::PositionedEvent::decode(f.payload.as_slice()) else {
                continue;
            };
            if matches!(d.event.and_then(|e| e.body), Some(Body::MessagePosted(m)) if m.body == "hello next door") {
                break true;
            }
        }
    });
    assert!(
        seen,
        "the window did not get the message live at {}:{} after {:.2?} (limit {limit:.0?}, against 1 s window slack, load={})",
        file!(),
        line!(),
        start.elapsed(),
        load_note()
    );
}

/// #1020, ADR-0103: a message sent before a window opens is in the window's snapshot. Agents message each other with no window open;
/// a window that opens afterwards gets the stored message, with its position, producer and time, in `Snapshot.recent_messages`.
#[test]
fn a_window_that_opens_after_agents_messaged_each_other_gets_the_message_in_its_snapshot() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    use agora_hub::store::EventStore;
    use agora_mesh::broker::AgentInfo;
    use agora_protocol::frame::{kinds, STREAM_EVENTS};
    use agora_protocol::v1::event::Body;
    use prost::Message as _;
    let hub = hubside("alpha");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("history-message");
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "alpha".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(dir.join("manifests")),
        projects: vec![],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    let _up = spawn(Arc::clone(&node.events), link).unwrap();
    let register = |id: &str| {
        node.mesh
            .register(AgentInfo {
                id: AgentId::new(id),
                kind: "shell".into(),
                node: "alpha".into(),
                project: "p".into(),
                label: String::new(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap()
    };
    let a_sock = register("a1");
    let _b_sock = register("a2");
    wait("the node to be online", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("alpha")
            .is_some_and(|x| x.online)
    });
    let mut conn = agora_platform::local_connect(&a_sock).unwrap();
    mcp(
        &mut conn,
        1,
        "initialize",
        serde_json::json!({"protocolVersion": "2025-03-26"}),
    );
    let sent = mcp(
        &mut conn,
        2,
        "tools/call",
        serde_json::json!({"name": "send_message", "arguments": {"to": "a2", "body": "before you came"}}),
    );
    assert_ne!(sent["isError"], true, "{sent}");
    // Stored by the hub before any window is open.
    let stored = || {
        hub.state
            .hub
            .store()
            .events_after(0, 10_000)
            .unwrap()
            .into_iter()
            .find_map(|e| {
                let ev = agora_protocol::v1::Event::decode(e.payload.as_slice()).ok()?;
                matches!(&ev.body, Some(Body::MessagePosted(m)) if m.body == "before you came")
                    .then_some(e.pos)
            })
    };
    wait("the hub to store the message", || stored().is_some());
    let at = stored().unwrap();
    // Now a window opens.
    let mut window = hub.client(addr);
    let snapshot = hub.rt.block_on(async {
        window
            .send(&agora_protocol::Frame {
                stream_id: STREAM_EVENTS,
                kind: kinds::SUBSCRIBE,
                seq: None,
                payload: agora_protocol::v1::Subscribe::default().encode_to_vec(),
            })
            .await
            .unwrap();
        loop {
            let f = next_frame(&mut window).await;
            if f.kind == kinds::SNAPSHOT {
                break agora_protocol::v1::Snapshot::decode(f.payload.as_slice()).unwrap();
            }
        }
    });
    let got: Vec<_> = snapshot
        .recent_messages
        .iter()
        .filter_map(|p| {
            let e = p.event.as_ref()?;
            match &e.body {
                Some(Body::MessagePosted(m)) => Some((
                    p.pos,
                    e.producer_id.as_str(),
                    m.from_agent_id.as_str(),
                    m.to.as_str(),
                    m.body.as_str(),
                    e.at_ms > 0,
                )),
                _ => None,
            }
        })
        .collect();
    assert_eq!(
        got,
        [(at, "alpha", "a1", "a2", "before you came", true)],
        "the window's snapshot holds the message sent before it opened"
    );
    assert!(at <= snapshot.pos);
}

/// ADR-0106: a hub from before the role was told sends the snapshot first, not a `Welcome`. The terminal client's `connect` reads that
/// first frame while it waits for a `Welcome`, so it must keep it: the first `next` is that snapshot, and the role stays unspecified (the
/// client then learns it as before, #1107).
#[test]
fn the_terminal_client_keeps_an_older_hubs_first_snapshot_and_knows_no_role() {
    use agora_protocol::frame::{kinds, STREAM_EVENTS};
    use agora_protocol::Frame;
    use agora_tui::client::{Hub as ConsoleHub, Session, Update};
    use prost::Message;
    let ca = Ca::generate("older hub ca").unwrap();
    let (cert, key) = ca.issue_server(&["localhost".to_string()]).unwrap();
    let acceptor = tls::acceptor_with(&cert, &key, ca.cert_pem(), true).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    // The older hub: takes the subscription and answers with its snapshot, nothing before it. The client tries the address's names in
    // turn (the certificate names `localhost`), so a connection whose handshake fails is let go and the next one is taken.
    rt.spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.unwrap();
            let Ok(tls) = acceptor.accept(tcp).await else {
                continue;
            };
            let (mut conn, token) = agora_protocol::ws::accept_with_token(tls).await.unwrap();
            assert_eq!(token.as_deref(), Some("client-token"));
            let sub = conn.recv().await.unwrap().unwrap();
            assert_eq!((sub.stream_id, sub.kind), (STREAM_EVENTS, kinds::SUBSCRIBE));
            let snapshot = agora_protocol::v1::Snapshot {
                pos: 7,
                nodes: vec![agora_protocol::v1::NodeSnapshot {
                    node_id: "older".into(),
                    online: true,
                    ..Default::default()
                }],
                ..Default::default()
            };
            conn.send(&Frame {
                stream_id: STREAM_EVENTS,
                kind: kinds::SNAPSHOT,
                seq: None,
                payload: snapshot.encode_to_vec(),
            })
            .await
            .unwrap();
            // Keep the connection open while the client reads.
            let _ = conn.recv().await;
            return;
        }
    });
    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: ca.cert_pem().to_string(),
    };
    let mut session = Session::connect(&console, "client-token").unwrap();
    assert_eq!(
        session.person_role(),
        agora_protocol::v1::PersonRole::Unspecified
    );
    match session.next(Duration::from_secs(2)) {
        Update::Snapshot(s) => {
            assert_eq!((s.pos, s.nodes[0].node_id.as_str()), (7, "older"));
        }
        _ => panic!("the older hub's first snapshot was lost"),
    }
}

/// ADR-0092 (the maintainer's answer on #1133, "startable, but always signed"): a registry kind that starts through a package runner
/// (`npx`, `uvx`) fetches and runs code when it starts, so the node accepts a start of one only with a person's device signature, whatever
/// its `signed_commands` policy says. Here, with no policy file at all: the hub's unsigned `AgentStart` of such a kind is refused with
/// `node.policy_denied` (rule `registry_signed_start`); the same start signed by a trusted device (`AgentLaunch`) starts it. Decided by
/// origin (review F5): hand-made kinds with the very same command are not affected, also one named `registry-*`. A `registry-*` kind
/// the node has not read yet is held to it until it has (review F6). The "npx" here is a local stub that runs the fake ACP agent: no
/// network, no real npx; the registry kind is registered as the node registers the converted ones.
#[cfg(unix)]
#[test]
fn a_registry_kind_that_fetches_starts_only_when_a_device_signed_its_start() {
    use agora_protocol::v1;
    use agora_tui::client::{Hub as ConsoleHub, Session, Update};
    use std::os::unix::fs::PermissionsExt;
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    // The node runs in this process: its ACP bridge is the `agora` binary, not this test (as in `approval_always.rs`).
    std::env::set_var("AGORA_ACP_BRIDGE", env!("CARGO_BIN_EXE_agora"));
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("registry-signed-start");
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let fake = fake_agent_bin::path_buf();
    // A stub named `npx`: whatever package it is asked for, it runs the fake ACP agent.
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let npx = bin.join("npx");
    std::fs::write(
        &npx,
        format!("#!/bin/sh\nexec {:?} --acp\n", fake.to_string_lossy()),
    )
    .unwrap();
    std::fs::set_permissions(&npx, std::fs::Permissions::from_mode(0o755)).unwrap();
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    let acp = |kind: &str| {
        format!(
            "kind = \"{kind}\"\ndisplay_name = \"Stub\"\nversion = \"1.0.0\"\nmin_engine = 1\n\n[structured]\nacp = {{ argv = [{:?}, \"--yes\", \"stub-agent@1.0.0\"] }}\n",
            npx.to_string_lossy()
        )
    };
    std::fs::write(manifests.join("by-hand.toml"), acp("stub-by-hand")).unwrap();
    std::fs::write(manifests.join("lookalike.toml"), acp("registry-lookalike")).unwrap();
    let pick = tmp("registry-signed-start-pick");
    std::fs::create_dir_all(pick.join("app")).unwrap();
    git(&pick.join("app"), &["init", "-q", "-b", "main"]);
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    agora_node::approvals::trust_device(
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &device.id,
        &device.public_key_hex(),
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: data,
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![repo],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    node.supervisor
        .lock()
        .unwrap()
        .register_from_registry(agora_adapters::Manifest::parse(&acp("registry-stub")).unwrap());
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    link.grants = Some(Arc::clone(&node.grants));
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let end = Instant::now() + Duration::from_secs(20);
    let (mut session, project) = loop {
        let mut session = Session::connect(&console, "client-token").unwrap();
        if let Update::Snapshot(sn) = session.next(Duration::from_secs(2)) {
            if let Some(c) = sn.checkouts.first() {
                break (session, c.project_id.clone());
            }
        }
        assert!(Instant::now() < end, "no project");
        std::thread::sleep(Duration::from_millis(100));
    };
    // The hub alone (an unsigned start), with no `signed_commands` on this machine: refused, nothing started.
    let refused = session
        .start_agent("laptop", &project, "registry-stub")
        .unwrap_err();
    assert_eq!(refused.code, "node.policy_denied", "{refused:?}");
    let rule = refused.params.get("rule").and_then(|p| match &p.value {
        Some(v1::param_value::Value::Str(s)) => Some(s.clone()),
        _ => None,
    });
    assert_eq!(
        rule.as_deref(),
        Some("registry_signed_start"),
        "{refused:?}"
    );
    // Hand-made kinds with the same command are not affected, also one whose name looks like a registry kind's.
    for kind in ["stub-by-hand", "registry-lookalike"] {
        let by_hand = session.start_agent("laptop", &project, kind).unwrap();
        assert!(!by_hand.is_empty(), "{kind}");
    }
    // A `registry-*` description added after the node read its folder: unknown where the start is judged, so held to a signature;
    // once the node has read it (here: its agent list was asked for) it is a hand-made kind like the others.
    std::fs::write(cfg.manifests_dir.join("late.toml"), acp("registry-late")).unwrap();
    let late = session
        .start_agent("laptop", &project, "registry-late")
        .unwrap_err();
    assert_eq!(late.code, "node.policy_denied", "{late:?}");
    let _ = session.agent_kinds_all("laptop").unwrap();
    assert!(!session
        .start_agent("laptop", &project, "registry-late")
        .unwrap()
        .is_empty());
    // Signed by a trusted device: it starts.
    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let app = pick.join("app").to_string_lossy().into_owned();
    let inspect = device
        .authorize("laptop", "inspect", &app, "", "", false, false, now())
        .unwrap();
    let info = session.inspect_folder("laptop", &app, inspect).unwrap();
    let auth = device
        .authorize_launch(
            "laptop",
            &info.path,
            "registry-stub",
            &info.project_id,
            false,
            false,
            &[],
            &[],
            now(),
        )
        .unwrap();
    let started = session
        .launch_in(
            "laptop",
            v1::AgentLaunch {
                path: info.path.clone(),
                project_id: info.project_id.clone(),
                kind: "registry-stub".into(),
                authorization: Some(auth),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(started.starts_with("laptop/"), "{started}");
    drop(node);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&pick);
}

/// ADR-0115 end to end: two machines with clones of one GitHub repository whose `origin` differs only in case (`Owner/Repo` and
/// `owner/repo`, the same root commit) discover one project id. Over mTLS to a real hub, one sends that id and the other the id an
/// older node makes of the same clone (`github.com/Owner/Repo#…`), and the hub holds them as one project shared by both.
#[test]
fn two_machines_with_clones_of_one_github_repository_in_two_cases_are_one_shared_project() {
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("case-fold");
    let first = dir.join("Repo");
    std::fs::create_dir_all(&first).unwrap();
    git(&first, &["init", "-q", "-b", "main"]);
    git(&first, &["commit", "-q", "--allow-empty", "-m", "root"]);
    let second = dir.join("repo-clone");
    git(
        &dir,
        &[
            "clone",
            "-q",
            first.to_str().unwrap(),
            second.to_str().unwrap(),
        ],
    );
    git(
        &first,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/Owner/Repo.git",
        ],
    );
    git(
        &second,
        &[
            "remote",
            "set-url",
            "origin",
            "git@github.com:owner/repo.git",
        ],
    );
    let ids: Vec<String> = [&first, &second]
        .iter()
        .map(|r| {
            agora_node::git::discover_checkout(r)
                .unwrap()
                .project
                .to_string()
        })
        .collect();
    assert_eq!(ids[0], ids[1]);
    assert!(ids[0].starts_with("github.com/owner/repo#"), "{}", ids[0]);

    let older = ids[0].replace("github.com/owner/repo#", "github.com/Owner/Repo#");
    assert_ne!(older, ids[0]);
    let (desk_cert, desk_key) = hub.enroll("desk");
    let mut links = Vec::new();
    for (node, repo, id, cert) in [
        ("laptop", &first, &ids[0], None),
        ("desk", &second, &older, Some((desk_cert, desk_key))),
    ] {
        let sink = Arc::new(EventSink::open(&dir.join(format!("{node}-data")), node).unwrap());
        sink.node_online(node);
        sink.checkout_discovered(node, id, repo);
        let mut link = hub.link(addr);
        if let Some((cert_pem, key_pem)) = cert {
            link.cert_pem = cert_pem;
            link.key_pem = key_pem;
        }
        links.push((sink.clone(), spawn(sink, link).unwrap()));
    }
    wait("both machines' checkouts", || {
        hub.state.hub.view().0.checkouts.len() == 2
    });
    let (view, _) = hub.state.hub.view();
    assert!(view.checkouts.values().all(|(_, p, _)| p == &ids[0]));
    assert_eq!(
        agora_hub::board::nodes_with(&view, &ids[0]),
        ["desk", "laptop"]
    );
    // A command about the project reaches the older machine in its own spelling.
    assert_eq!(view.spelled_for("desk", &ids[0]), older);
    assert_eq!(view.spelled_for("laptop", &ids[0]), ids[0]);
    drop(links);
    let _ = std::fs::remove_dir_all(&dir);
}

/// ADR-0039 on a real hub: the holder's node renews its agent's board lease, so it outlives its TTL while the agent runs (the other
/// machine's agent is refused all along). When the hub sees the agent end while the node still has it on the mesh (as while the
/// node's supervisor restarts it), the hub gives the lease back, the node's next renewal is answered `agent.not_found`, and the node
/// stops renewing it; the other machine then gets the path.
#[test]
fn a_shared_lease_is_renewed_by_its_node_and_given_back_when_the_hub_sees_its_agent_end() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    // Each machine's folder, removed when the test ends, after its node (bound before the hub and the nodes).
    let homes = std::cell::RefCell::new(Vec::<Tmp>::new());
    use agora_mesh::broker::AgentInfo;
    use agora_node::uplink_client::MeshOut;
    use serde_json::{json, Value};
    let hub = hubside("alpha");
    let addr = hub.listen("127.0.0.1:0");
    let start = |name: &str, agent: &str, cert: String, key: String| {
        let dir = tmp(&format!("renew-{name}"));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = agora_node::daemon::NodeConfig {
            resume_all: false,
            node_id: name.into(),
            socket: dir.join("c.sock"),
            data_dir: dir.join("data"),
            worktree_root: dir.join("wt"),
            manifests_dir: protected_manifests(dir.join("manifests")),
            projects: vec![],
            limits: Default::default(),
        };
        let node = agora_node::daemon::Node::start(&cfg).unwrap();
        // The node's renewal schedule, shortened so the test takes seconds: a 2 s TTL is renewed every second.
        node.mesh
            .set_lease_renewal_policy(agora_node::lease_renewal::Policy {
                min_ttl_ms: 2_000,
                min_gap_ms: 1_000,
                ..Default::default()
            });
        let out = MeshOut::new();
        node.mesh.set_remote(out.clone());
        let mut link = hub.link(addr);
        (link.cert_pem, link.key_pem) = (cert, key);
        link.commands = Some(cfg.socket.clone());
        link.mesh_out = Some(out);
        let up = spawn(Arc::clone(&node.events), link).unwrap();
        node.events
            .checkout_discovered(name, "p", Path::new("/work/p"));
        let id = AgentId::new(agent);
        node.events.agent_launched(
            &id,
            "p",
            name,
            Path::new("/work/p"),
            Path::new("/work/wt"),
            "agent/x",
            "shell",
            true,
        );
        let socket = node
            .mesh
            .register(AgentInfo {
                id: id.clone(),
                kind: "shell".into(),
                node: name.into(),
                project: "p".into(),
                label: String::new(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        let mut conn = agora_platform::local_connect(&socket).unwrap();
        mcp(
            &mut conn,
            1,
            "initialize",
            json!({"protocolVersion": "2025-03-26"}),
        );
        homes.borrow_mut().push(dir);
        (node, up, id, conn)
    };
    let (ca, cb) = (hub.enroll("alpha"), hub.enroll("beta"));
    let (a, _ua, a1, mut ac) = start("alpha", "a1", ca.0, ca.1);
    let (_b, _ub, _b1, mut bc) = start("beta", "b1", cb.0, cb.1);
    for (node, agent) in [("alpha", "alpha/a1"), ("beta", "beta/b1")] {
        wait(&format!("{node} and {agent} to reach the hub"), || {
            let (v, _) = hub.state.hub.view();
            v.nodes.get(node).is_some_and(|n| n.online) && v.agents.contains_key(agent)
        });
    }
    let call = |c: &mut agora_platform::LocalStream, name: &str, args: Value| -> (Value, bool) {
        let r = mcp(c, 9, "tools/call", json!({"name": name, "arguments": args}));
        let text = r["content"][0]["text"]
            .as_str()
            .unwrap_or("null")
            .to_string();
        (
            serde_json::from_str(&text).unwrap_or(Value::Null),
            r["isError"] == true,
        )
    };
    let ttl_s = 3;
    let (l, err) = call(
        &mut ac,
        "lease_acquire",
        json!({"paths": ["src/x.rs"], "ttl_s": ttl_s}),
    );
    assert!(!err, "{l}");
    let probe = |bc: &mut agora_platform::LocalStream| {
        call(
            bc,
            "lease_acquire",
            json!({"paths": ["src/x.rs"], "ttl_s": 60}),
        )
    };
    let granted = Instant::now();
    while granted.elapsed() < Duration::from_secs(ttl_s * 3) {
        let (held, err) = probe(&mut bc);
        assert!(
            err,
            "the lease ended at {:?} while its agent runs",
            granted.elapsed()
        );
        assert_eq!(held["error"]["code"], "lease.held", "{held}");
        assert_eq!(held["error"]["params"]["holder_agent_id"], "alpha/a1");
        std::thread::sleep(Duration::from_millis(500));
    }
    assert_eq!(a.mesh.renewing(&a1), 1);

    // The hub sees the agent end; the node keeps it on the mesh (a restart is coming), so it would renew.
    a.events
        .record_bodies(vec![agora_protocol::v1::event::Body::AgentExited(
            agora_protocol::v1::AgentExited {
                agent_id: "a1".into(),
                exit_code: 1,
                ..Default::default()
            },
        )]);
    wait("the hub to see alpha/a1 end", || {
        let (v, _) = hub.state.hub.view();
        v.agents.get("alpha/a1").is_some_and(|x| !x.running)
    });
    // What the hub answers that agent's lease call now, as it answers the node's renewal (the same call, as the same agent).
    let (gone, err) = call(
        &mut ac,
        "lease_acquire",
        json!({"paths": ["src/other.rs"], "ttl_s": ttl_s}),
    );
    assert!(err, "{gone}");
    assert_eq!(gone["error"]["code"], "agent.not_found", "{gone}");
    wait("the node to stop renewing after agent.not_found", || {
        a.mesh.renewing(&a1) == 0
    });
    let (got, err) = probe(&mut bc);
    assert!(
        !err,
        "the lease of an agent the hub saw end is still held: {got}"
    );
}

/// ADR-0119, end to end through a real hub: an agent on alpha asks beta for a helper with `agent_start {node: "beta"}`; beta raises an
/// `agent.start.remote` card; the person's v4 decision there starts it; the hub carries the result back and the agent's call answers
/// with the helper as `beta/<agent>`, whose `AgentStarted` names its parent on alpha.
#[test]
fn an_agent_starts_a_helper_on_another_machine_with_the_persons_decision_there() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::frame::kinds;
    use agora_protocol::frame::{Frame, STREAM_COMMANDS, STREAM_EVENTS};
    use prost::Message;
    use serde_json::{json, Value};
    const MARKER: &str = "2fcd3bda-c874-4c7a-b5fe-8fe3327a74d1";
    use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
    let fake = fake_agent_bin::path_buf();
    let hub = hubside("alpha");
    let addr = hub.listen("127.0.0.1:0");
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    let start = |name: &str, cert: String, key: String| {
        let dir = tmp(&format!("remote-{name}"));
        let manifests = dir.join("manifests");
        std::fs::create_dir_all(&manifests).unwrap();
        std::fs::create_dir_all(dir.join("work")).unwrap();
        std::fs::write(
            dir.join("work/.agent-project.json"),
            json!({"project_id": MARKER}).to_string(),
        )
        .unwrap();
        let launch = serde_json::to_string(&vec![
            fake.to_string_lossy().into_owned(),
            "--probe-directory".into(),
            dir.join("probe-{pid}.json").to_string_lossy().into_owned(),
            // ADR-0158: the test speaks for the asker through its relay, from inside the agent's own tree.
            "--relay".into(),
        ])
        .unwrap();
        std::fs::write(
            manifests.join("probe.toml"),
            format!("kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 3\n[process]\nlaunch = {launch}\n[mcp]\nmethod = \"cli_flag\"\npath = \".mcp.json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\n"),
        )
        .unwrap();
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        agora_node::approvals::trust_device(
            &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
            &device.id,
            &device.public_key_hex(),
        )
        .unwrap();
        let cfg = agora_node::daemon::NodeConfig {
            resume_all: false,
            node_id: name.into(),
            socket: dir.join("c.sock"),
            data_dir: data,
            worktree_root: dir.join("wt"),
            manifests_dir: protected_manifests(manifests),
            projects: vec![],
            limits: Default::default(),
        };
        let node = agora_node::daemon::Node::start(&cfg).unwrap();
        let out = MeshOut::new();
        node.mesh.set_remote(out.clone());
        node.spawner.set_link(out.clone());
        let mut link = hub.link(addr);
        (link.cert_pem, link.key_pem) = (cert, key);
        link.commands = Some(cfg.socket.clone());
        link.mesh_out = Some(out);
        link.mesh = Some(Arc::clone(&node.mesh));
        link.spawner = Some(Arc::clone(&node.spawner));
        let up = spawn(Arc::clone(&node.events), link).unwrap();
        // The folder first: it is bound first, so it is dropped (removed) after its node.
        (dir, node, up, cfg.socket)
    };
    let (ca, cb) = (hub.enroll("alpha"), hub.enroll("beta"));
    let (alpha_dir, alpha, _ua, alpha_sock) = start("alpha", ca.0, ca.1);
    let (beta_dir, beta, _ub, beta_sock) = start("beta", cb.0, cb.1);
    wait("both machines to agree on mesh.spawn.remote", || {
        let agreed = hub
            .state
            .hub
            .router()
            .nodes_with(agora_protocol::handshake::MESH_SPAWN_REMOTE);
        agreed.iter().any(|n| n == "alpha") && agreed.iter().any(|n| n == "beta")
    });
    // The person's agent on alpha.
    let mut c = agora_node::control::Client::connect(&alpha_sock).unwrap();
    let work = agora_platform::canonicalize_plain(&alpha_dir.join("work")).unwrap();
    let info = match c
        .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: work.to_string_lossy().into_owned(),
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
    let asker = match c
        .call(Cmd::AgentLaunch(v1::AgentLaunch {
            path: info.path.clone(),
            project_id: info.project_id.clone(),
            kind: "probe".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    {
        Some(Ok_::AgentLaunch(r)) => r.agent_id,
        other => panic!("{other:?}"),
    };
    let sock = alpha
        .mesh
        .socket_path(&agora_core::AgentId::new(asker.clone()));
    wait("the asker's mesh socket and hub run identity", || {
        agora_platform::local_connect(&sock).is_ok()
            && hub
                .state
                .hub
                .view()
                .0
                .agents
                .get(&format!("alpha/{asker}"))
                .is_some_and(|agent| agent.running)
    });
    let target_folder = agora_platform::canonicalize_plain(&beta_dir.join("work"))
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let call = std::thread::spawn({
        let sock = sock.clone();
        let target_folder = target_folder.clone();
        move || {
            let mut conn = relay_connect(&sock);
            mcp(
                &mut conn,
                1,
                "initialize",
                serde_json::json!({"protocolVersion": "2025-03-26"}),
            );
            mcp(
                &mut conn,
                2,
                "tools/call",
                serde_json::json!({"name": "agent_start", "arguments": {"kind": "probe", "node": "beta", "folder": target_folder}}),
            )
        }
    });
    // Beta's card, decided over v4 by the person's device.
    let mut card = None;
    wait("beta's agent.start.remote card", || {
        if call.is_finished() {
            panic!("the agent's call ended before any card");
        }
        card = beta
            .approvals
            .waiting()
            .into_iter()
            .find(|p| p.action == agora_node::approvals::REMOTE_START_ACTION);
        card.is_some()
    });
    let p = card.unwrap();
    assert_eq!(p.remote.as_ref().unwrap().origin_node, "alpha");
    let detail: Value = serde_json::from_str(&p.detail).unwrap();
    assert_eq!(detail["depth"], 0);
    let grant = v1::RemoteGrant {
        max_running: 1,
        chain: true,
        ..Default::default()
    };
    let msg = agora_node::approvals::start_signed_message_v4(
        "beta",
        p.remote.as_ref().unwrap(),
        &p.id,
        true,
        &agora_node::approvals::detail_settings(&p.detail),
        &agora_node::approvals::detail_launch_options(&p.detail),
        &grant,
        &p.detail,
    );
    let mut cb = agora_node::control::Client::connect(&beta_sock).unwrap();
    cb.call(Cmd::ApprovalResolve(v1::ApprovalResolve {
        approval_id: p.id.clone(),
        approved: true,
        signer_device_id: device.id.clone(),
        signature: device.sign(&msg).unwrap(),
        remote_grant: Some(grant),
        ..Default::default()
    }))
    .unwrap()
    .unwrap();
    let answer = call.join().unwrap();
    let text = answer["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let helper = v["agent_id"].as_str().unwrap_or_default().to_string();
    assert!(helper.starts_with("beta/agent-"), "{answer}");
    let local = helper.trim_start_matches("beta/").to_string();
    let started = beta
        .events
        .events_after(0)
        .into_iter()
        .find_map(|e| match e.body {
            Some(v1::event::Body::AgentStarted(s)) if s.agent_id == local => Some(s),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        (
            started.parent_node_id.as_str(),
            started.parent_node_agent_id.as_str(),
            started.parent_agent_id.as_str()
        ),
        ("alpha", asker.as_str(), "")
    );
    // Following it from alpha (ADR-0119 decision 7): its screen through the hub, and a wait for a state it reaches.
    let mut conn = relay_connect(&sock);
    mcp(
        &mut conn,
        1,
        "initialize",
        serde_json::json!({"protocolVersion": "2025-03-26"}),
    );
    let out = mcp(
        &mut conn,
        3,
        "tools/call",
        serde_json::json!({"name": "agent_output", "arguments": {"agent_id": helper, "lines": 5}}),
    );
    assert_ne!(out["isError"], true, "{out}");
    // Answered as a waiting call, with beta's lines.
    assert!(
        out["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .contains("\"source\""),
        "{out}"
    );
    let waited = mcp(
        &mut conn,
        4,
        "tools/call",
        serde_json::json!({"name": "agent_wait", "arguments": {"agent_id": helper, "state": "exited", "timeout_s": 3}}),
    );
    // It runs on: the wait ends at its timeout, and says so; the point is that it was asked of beta (not refused as unknown).
    let text = waited["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(!text.contains("agent.not_found"), "{waited}");

    // ADR-0128: only the report accepted by the owner reaches this helper's authenticated parent.
    let project = info.project_id;
    hub.state.hub.store().enable_task_review(&project).unwrap();
    hub.state
        .hub
        .store()
        .enable_task_parent_notices(&project)
        .unwrap();
    assert_eq!(
        started.project_id, project,
        "the helper belongs to its parent's project"
    );
    wait("shared-board Review is enabled", || {
        let (view, pos) = hub.state.hub.view();
        server::snapshot_of(&view, pos)
            .review_enabled_project_ids
            .contains(&project)
    });
    let helper_socket = beta.mesh.socket_path(&AgentId::new(&local));
    let mut worker = relay_connect(&helper_socket);
    mcp(
        &mut worker,
        1,
        "initialize",
        json!({"protocolVersion": "2025-03-26"}),
    );
    let tool = |c: &mut agora_platform::LocalStream, name, args| -> Value {
        let response = mcp(
            c,
            20,
            "tools/call",
            json!({"name": name, "arguments": args}),
        );
        assert_ne!(response["isError"], true, "{response}");
        serde_json::from_str(response["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    let created = tool(
        &mut worker,
        "task_create",
        json!({"title": "Acceptance notice fixture"}),
    );
    let task = created["task_id"].as_str().unwrap();
    tool(&mut worker, "task_claim", json!({"task_id": task}));

    let mut window = hub.client(addr);
    let f = |stream_id, kind, payload| Frame {
        stream_id,
        kind,
        seq: None,
        payload,
    };
    hub.rt
        .block_on(window.send(&f(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        )))
        .unwrap();
    let decide =
        |window: &mut agora_protocol::ws::Conn<_>, revision, decision: v1::TaskReviewDecision| {
            let request = v1::CommandRequest {
                request_id: "review-notice".into(),
                command: Some(Cmd::TaskReviewDecide(v1::TaskReviewDecide {
                    project_id: project.clone(),
                    task_id: task.into(),
                    report_revision: revision,
                    decision: decision as i32,
                    return_note: String::new(),
                })),
                ..Default::default()
            };
            hub.rt.block_on(async {
                window
                    .send(&f(STREAM_COMMANDS, 0, request.encode_to_vec()))
                    .await
                    .unwrap();
                loop {
                    let frame = tokio::time::timeout(Duration::from_secs(10), window.recv())
                        .await
                        .unwrap()
                        .unwrap()
                        .unwrap();
                    if (frame.stream_id, frame.kind) == (STREAM_COMMANDS, 1) {
                        let reply = v1::CommandResponse::decode(frame.payload.as_slice()).unwrap();
                        assert!(
                            matches!(reply.result, Some(v1::command_response::Result::Ok(_))),
                            "{reply:?}"
                        );
                        break;
                    }
                }
            });
        };
    let complete = |worker: &mut agora_platform::LocalStream| {
        tool(
            worker,
            "task_complete",
            json!({"task_id": task, "summary": "private fixture report", "refs": ["fixture:proof"]}),
        );
    };
    complete(&mut worker);
    decide(&mut window, 1, v1::TaskReviewDecision::Return);
    tool(&mut worker, "task_claim", json!({"task_id": task}));
    complete(&mut worker);

    let before = tool(&mut conn, "inbox", json!({}));
    assert!(before
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row["kind"] != "task_accepted"));
    let cursor = before
        .as_array()
        .unwrap()
        .last()
        .map(|row| row["message_id"].clone())
        .unwrap_or(json!("m-0"));
    let waiter = std::thread::spawn(move || {
        conn.set_read_timeout(Some(Duration::from_secs(15)))
            .unwrap();
        tool(
            &mut conn,
            "inbox_wait",
            json!({"since": cursor, "timeout_s": 10}),
        )
    });
    decide(&mut window, 2, v1::TaskReviewDecision::Accept);
    decide(&mut window, 2, v1::TaskReviewDecision::Accept);
    let messages = waiter.join().unwrap();
    let messages = messages.as_array().unwrap();
    let notice = messages
        .iter()
        .find(|row| row["kind"] == "task_accepted")
        .unwrap_or_else(|| panic!("{messages:?}"));
    assert_eq!(notice["task_acceptance"]["project_id"], project);
    assert_eq!(notice["task_acceptance"]["task_id"], task);
    assert_eq!(notice["task_acceptance"]["report_revision"], 2);
    assert!(
        notice["task_acceptance"]["accepted_at_ms"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(notice["body"], "");
    assert_eq!(notice["refs"], json!([]));
    let all = alpha
        .mesh
        .mesh()
        .lock()
        .unwrap()
        .inbox(&AgentId::new(&asker), None, 64)
        .unwrap();
    assert_eq!(
        all.iter().filter(|row| row.kind == "task_accepted").count(),
        1
    );

    // ADR-0119 Amendment A: a helper can ask at its recorded depth when the hub's in-memory broker starts empty.
    *hub.state.hub.helpers() = Default::default();
    let nested = std::thread::spawn(move || {
        mcp(
            &mut worker,
            21,
            "tools/call",
            json!({"name": "agent_start", "arguments": {"kind": "probe", "node": "alpha", "folder": info.path}}),
        )
    });
    let mut card = None;
    wait("alpha's card for the helper's request", || {
        assert!(
            !nested.is_finished(),
            "the helper's call ended before any card"
        );
        card = alpha
            .approvals
            .waiting()
            .into_iter()
            .find(|p| p.action == agora_node::approvals::REMOTE_START_ACTION);
        card.is_some()
    });
    let p = card.unwrap();
    let detail: Value = serde_json::from_str(&p.detail).unwrap();
    assert_eq!(detail["depth"], 1);
    assert_eq!(detail["root_node"], "beta");
    assert_eq!(detail["root_agent"], local);
    let grant = v1::RemoteGrant::default();
    let msg = agora_node::approvals::start_signed_message_v4(
        "alpha",
        p.remote.as_ref().unwrap(),
        &p.id,
        false,
        &[],
        &[],
        &grant,
        &p.detail,
    );
    c.call(Cmd::ApprovalResolve(v1::ApprovalResolve {
        approval_id: p.id,
        signer_device_id: device.id.clone(),
        signature: device.sign(&msg).unwrap(),
        ..Default::default()
    }))
    .unwrap()
    .unwrap();
    let result = nested.join().unwrap();
    assert_eq!(result["isError"], true, "{result}");
}

/// ADR-0133 decision 2 end to end: a shared MCP server that needs a secret, published by a device this machine trusts, runs for an
/// agent the holder keeps, through the real launcher. The node stops: the launcher's connection ends, so it closes the server. The
/// node starts again and takes the same run up; once it has read the hub's list, the agent's launcher, asked again with the launch id
/// the agent was started with, gets the server back with its secret. The node's file of bindings never holds the secret.
#[test]
fn a_held_agents_shared_server_comes_back_after_its_node_restarts() {
    // Where the build has the holder; not on Windows (see `a_run_taken_up_again_by_a_restarted_node_recovers_its_sequence`).
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED
        || !agora_platform::PTY_SUPPORTED
        || !agora_platform::HOLDER_BUILT
        || cfg!(windows)
    {
        return;
    }
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::share::{signed_message, Action};
    use agora_protocol::v1;
    use std::io::BufRead;
    const SECRET: &str = "generated-7f3c9a1e-not-real";
    let hub = hubside("alpha");
    let addr = hub.listen("127.0.0.1:0");
    let (trusted, _) = agora_tui::device::Device::generate().unwrap();
    {
        let at = server::now_ms();
        let name = "Browser".to_string();
        let message =
            agora_hub::devices::register_message(&trusted.id, &name, &trusted.public_key(), at);
        agora_hub::devices::Devices::new(hub.state.hub.store())
            .register(
                "owner",
                &v1::DeviceRegister {
                    device_id: trusted.id.clone(),
                    name,
                    public_key: trusted.public_key(),
                    signed_at_ms: at,
                    signature: trusted.sign(&message).unwrap(),
                },
                at,
            )
            .unwrap();
    }
    let fake = fake_agent_bin::path_buf();
    // The server says the environment it got (so the test sees the secret arrive), then waits.
    let item = v1::ShareItem {
        name: "db".into(),
        kind: v1::ShareItemKind::McpServer as i32,
        mcp: Some(v1::McpServerDef {
            command: fake.to_string_lossy().into_owned(),
            args: vec!["--print-env".into()],
            env: vec![v1::ShareValue {
                name: "DB_URL".into(),
                value: "{secret:DB}".into(),
            }],
            ..Default::default()
        }),
        system_prompt: None,
        skill: None,
    };
    {
        let hash = agora_hub::shares::item_hash(&item);
        let scope = v1::ShareScope::default();
        let at = server::now_ms();
        let w = v1::ShareItemSigned {
            item: Some(item),
            scope: Some(scope.clone()),
            issued_ms: at,
            item_hash: hash.clone(),
            signer_device_id: trusted.id.clone(),
            signature: trusted
                .sign(&signed_message(Action::Publish, "db", &hash, &scope, at))
                .unwrap(),
            name: "db".into(),
        };
        agora_hub::shares::Shares::new(hub.state.hub.store())
            .apply("owner", &w, at)
            .unwrap();
    }

    let root = tmp("held-shared-server");
    // The holder, the agent and any launcher outlive a node by design; they end with the test, passed or not.
    struct Leftovers(PathBuf, Arc<Mutex<Vec<u32>>>);
    impl Drop for Leftovers {
        fn drop(&mut self) {
            for pid in self.1.lock().unwrap_or_else(|e| e.into_inner()).iter() {
                let _ = agora_platform::terminate_process(*pid);
            }
            if let Some(holder) = std::fs::read_to_string(self.0.join("run/hold.pid"))
                .ok()
                .and_then(|t| t.split_whitespace().next()?.parse::<u32>().ok())
            {
                let _ = agora_platform::terminate_process(holder);
            }
        }
    }
    let pids = Arc::new(Mutex::new(Vec::new()));
    let _leftovers = Leftovers(root.clone(), Arc::clone(&pids));
    let data = root.join("data");
    let manifests = root.join("manifests");
    for d in [&data, &manifests] {
        std::fs::create_dir_all(d).unwrap();
    }
    // ADR-0158: the shared server's launcher speaks on the agent's mesh socket, so it must run inside the agent's own tree: the fake
    // agent's relay starts this wrapper for each test connection, and it runs `agora mcp-launch` with the arguments the test wrote.
    let launcher_args = root.join("launcher-args");
    let wrapper = root.join("launcher.sh");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nexec '{}' $(cat '{}')\n",
            env!("CARGO_BIN_EXE_agora"),
            launcher_args.display()
        ),
    )
    .unwrap();
    // The test runs where the holder is built and not on Windows (above), so the wrapper is a shell script.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let launch = serde_json::to_string(&vec![
        fake.to_string_lossy().into_owned(),
        "--probe-directory".into(),
        root.join("probe-{pid}.json").to_string_lossy().into_owned(),
        "--relay-bridge".into(),
        wrapper.to_string_lossy().into_owned(),
    ])
    .unwrap();
    std::fs::write(
        manifests.join("probe.toml"),
        format!("kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 7\n[process]\nlaunch = {launch}\n[mcp]\nmethod = \"cli_flag\"\npath = \".mcp.json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\nshared_flag = [\"--mcp-config\", \"{{shared_config_file}}\"]\n"),
    )
    .unwrap();
    std::fs::write(
        data.join(agora_node::daemon::POLICY_FILE),
        "share.secrets = DB\n",
    )
    .unwrap();
    agora_node::credentials::SecretStore::in_data(&data)
        .set("DB", &agora_node::credentials::Secret::new(SECRET).unwrap())
        .unwrap();
    agora_node::approvals::trust_device(
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &trusted.id,
        &trusted.public_key_hex(),
    )
    .unwrap();
    let repo = root.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    // The node's lock names this process, as `hold_node.rs` does: the holder checks who starts it.
    agora_platform::ensure_private_dir(&root.join("run")).unwrap();
    let me = std::process::id();
    let started = agora_platform::process_start_time(me).unwrap();
    std::fs::write(root.join("run/node.lock"), format!("{me} {started} test\n")).unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "alpha".into(),
        socket: root.join("c.sock"),
        data_dir: data.clone(),
        worktree_root: root.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![repo],
        limits: Default::default(),
    };
    let holder = || agora_node::holder::HolderSetup {
        home: root.clone(),
        exe: env!("CARGO_BIN_EXE_agora").into(),
    };
    let linked = |node: &agora_node::daemon::Node| {
        let out = MeshOut::new();
        node.shared.set_link(out.clone());
        let mut link = hub.link(addr);
        link.mesh_out = Some(out);
        link.shared = Some(Arc::clone(&node.shared));
        spawn(Arc::clone(&node.events), link).unwrap()
    };
    let node = agora_node::daemon::Node::start_with_holder(&cfg, Some(holder())).unwrap();
    let up = linked(&node);
    wait("the machine to use the item", || {
        node.shared.verified() && !node.shared.for_launch("p", "probe").is_empty()
    });
    let mut local = agora_node::control::Client::connect(&cfg.socket).unwrap();
    let Some(v1::command_ok::Result::AgentStart(a)) = local
        .call(v1::command_request::Command::AgentStart(v1::AgentStart {
            kind: "probe".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    else {
        panic!("not started");
    };
    drop(local);
    let id = AgentId::new(a.agent_id.clone());
    let held = |node: &agora_node::daemon::Node| {
        node.supervisor
            .lock()
            .unwrap()
            .held_agents()
            .0
            .contains(&id)
    };
    assert!(held(&node), "the agent runs in the holder");
    if let Some((_, pid)) = node
        .supervisor
        .lock()
        .unwrap()
        .agent_pids()
        .into_iter()
        .find(|(a, _)| *a == id)
    {
        pids.lock().unwrap().push(pid);
    }
    // What the agent's own tool would run: the server's entry in its file of shared servers (`mcp-launch --socket S db ID`), with
    // this build's `agora` (the node names its own binary, which here is the test).
    let written: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(node.shared.agent_file(id.as_str())).unwrap(),
    )
    .unwrap();
    let args: Vec<String> = written["mcpServers"]["db"]["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(args[0], "mcp-launch", "{args:?}");
    std::fs::write(&launcher_args, args.join("\n")).unwrap();
    let socket = node.mesh.socket_path(&id);
    // The launcher, started by the agent's relay; it has ended once its output does (the connection reads to its end).
    let run_launcher = || {
        let conn = relay_connect(&socket);
        let out = conn.try_clone().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let end = Instant::now() + Duration::from_secs(30);
        let mut seen = Vec::new();
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok(line) if line.trim_end() == format!("ENV DB_URL={SECRET}") => break,
                Ok(line) => seen.push(line),
                Err(_) => panic!("the server never said its secret; it said {seen:?}"),
            }
        }
        (conn, rx)
    };
    let exited = |launcher: &mut (
        agora_platform::LocalStream,
        std::sync::mpsc::Receiver<String>,
    ),
                  what: &str| {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            match launcher.1.recv_timeout(Duration::from_millis(50)) {
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                _ => assert!(Instant::now() < end, "{what}"),
            }
        }
    };
    let mut first = run_launcher();
    let bindings = data
        .join(agora_node::shared_items::DIR)
        .join("launches.json");
    // The node knows the server's process before it stops (otherwise the grant is one it could not reconcile, and is not taken back).
    let server_pid = || -> Option<u32> {
        let kept: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&bindings).ok()?).ok()?;
        kept.as_array()?
            .iter()
            .find(|b| b["agent"] == id.as_str())?["instance"]["pid"]
            .as_u64()
            .and_then(|p| u32::try_from(p).ok())
    };
    wait("the node to know the server's process", || {
        server_pid().is_some()
    });
    let old_server = server_pid().unwrap();
    pids.lock().unwrap().push(old_server);
    let kept = std::fs::read_to_string(&bindings).unwrap();
    assert!(!kept.contains(SECRET), "{kept}");

    // The node stops; the agent keeps running in the holder, and the launcher closes its server with the node's connection.
    wait("the holder in the ledger", || {
        node.ledger
            .get(id.as_str())
            .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
    });
    drop(up);
    drop(node);
    exited(&mut first, "the launcher ends when its node goes");
    wait("the old server to be gone", || {
        !agora_platform::process_exists(old_server)
    });

    // The node starts again with the same run. The agent's launcher asks before the node has read the hub's list (it is answered
    // `verifying` and asks again); the link comes up, the list is read, and the launcher gets the server back.
    let node = agora_node::daemon::Node::start_with_holder(&cfg, Some(holder())).unwrap();
    assert!(held(&node), "the agent was taken up again");
    assert!(!node.shared.verified());
    let (mut again, _up) = std::thread::scope(|s| {
        let up = s.spawn(|| {
            std::thread::sleep(Duration::from_millis(500));
            linked(&node)
        });
        let again = run_launcher();
        (again, up.join().unwrap())
    });
    let kept = std::fs::read_to_string(&bindings).unwrap();
    assert!(
        kept.contains(id.as_str()) && !kept.contains(SECRET),
        "{kept}"
    );
    // The agent ends: its binding goes, and the launcher is told to close its server.
    node.supervisor.lock().unwrap().stop(&id).ok();
    node.shared.agent_ended(id.as_str());
    exited(&mut again, "the launcher ends with its agent");
    let kept = std::fs::read_to_string(&bindings).unwrap();
    assert!(!kept.contains(id.as_str()), "{kept}");
}

/// ADR-0122 step 3 through a real hub: the owner published two shared MCP servers, one signed by a device this machine trusts and one
/// by a device the hub knows but this machine does not. The machine asks the hub for the list once its link is up, fetches both,
/// verifies each with its own trust, gives its agents only the first, and says why it refused the second (the hub keeps that against
/// the item, for the owner).
#[test]
fn a_machine_uses_only_the_shared_items_a_device_it_trusts_signed() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::share::{signed_message, Action};
    use agora_protocol::v1;
    let hub = hubside("alpha");
    let addr = hub.listen("127.0.0.1:0");
    let (trusted, _) = agora_tui::device::Device::generate().unwrap();
    let (stranger, _) = agora_tui::device::Device::generate().unwrap();
    let devices = agora_hub::devices::Devices::new(hub.state.hub.store());
    for d in [&trusted, &stranger] {
        let at = server::now_ms();
        let name = "Browser".to_string();
        let message = agora_hub::devices::register_message(&d.id, &name, &d.public_key(), at);
        devices
            .register(
                "owner",
                &v1::DeviceRegister {
                    device_id: d.id.clone(),
                    name,
                    public_key: d.public_key(),
                    signed_at_ms: at,
                    signature: d.sign(&message).unwrap(),
                },
                at,
            )
            .unwrap();
    }
    let publish_item = |d: &agora_tui::device::Device, item: v1::ShareItem| -> String {
        let name = item.name.clone();
        let name = name.as_str();
        let hash = agora_hub::shares::item_hash(&item);
        let scope = v1::ShareScope::default();
        let at = server::now_ms();
        let w = v1::ShareItemSigned {
            item: Some(item),
            scope: Some(scope.clone()),
            issued_ms: at,
            item_hash: hash.clone(),
            signer_device_id: d.id.clone(),
            signature: d
                .sign(&signed_message(Action::Publish, name, &hash, &scope, at))
                .unwrap(),
            name: name.into(),
        };
        agora_hub::shares::Shares::new(hub.state.hub.store())
            .apply("owner", &w, at)
            .unwrap();
        hash
    };
    let publish = |d: &agora_tui::device::Device, name: &str| -> String {
        publish_item(
            d,
            v1::ShareItem {
                name: name.into(),
                kind: v1::ShareItemKind::McpServer as i32,
                mcp: Some(v1::McpServerDef {
                    command: "npx".into(),
                    ..Default::default()
                }),
                system_prompt: None,
                skill: None,
            },
        )
    };
    publish(&trusted, "db-tools");
    // ADR-0122 step 5: a skill too, for a kind that loads a folder of them.
    publish_item(
        &trusted,
        v1::ShareItem {
            name: "review-rules".into(),
            kind: v1::ShareItemKind::Skill as i32,
            mcp: None,
            system_prompt: None,
            skill: Some(v1::SkillDef {
                description: "how we review".into(),
                files: vec![v1::SkillFile {
                    path: "SKILL.md".into(),
                    content:
                        b"---\nname: review-rules\ndescription: how we review\n---\n\ncite the file"
                            .to_vec(),
                }],
            }),
        },
    );
    let refused_hash = publish(&stranger, "other-tools");

    let dir = tmp("shared-items");
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    // ADR-0122 step 3b: a kind that takes a second MCP file (`shared_flag`), whose process says what it was started with.
    let fake = fake_agent_bin::path_buf();
    let launch = serde_json::to_string(&vec![
        fake.to_string_lossy().into_owned(),
        "--probe-directory".into(),
        dir.join("probe-{pid}.json").to_string_lossy().into_owned(),
    ])
    .unwrap();
    std::fs::write(
        manifests.join("probe.toml"),
        format!("kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 7\n[process]\nlaunch = {launch}\n[mcp]\nmethod = \"cli_flag\"\npath = \".mcp.json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\nshared_flag = [\"--mcp-config\", \"{{shared_config_file}}\"]\n[skills]\nlayout = \"claude_plugin\"\nflag = [\"--plugin-dir\", \"{{skills_dir}}\"]\n"),
    )
    .unwrap();
    let repo = dir.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    agora_node::approvals::trust_device(
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &trusted.id,
        &trusted.public_key_hex(),
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "alpha".into(),
        socket: dir.join("c.sock"),
        data_dir: data,
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![repo],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let out = MeshOut::new();
    node.shared.set_link(out.clone());
    let mut link = hub.link(addr);
    link.mesh_out = Some(out);
    link.shared = Some(Arc::clone(&node.shared));
    let _up = spawn(Arc::clone(&node.events), link).unwrap();
    wait(
        "the machine to use the item a trusted device signed",
        || node.shared.for_launch("p", "claude-code").len() == 2,
    );
    let used: Vec<String> = node
        .shared
        .for_launch("p", "claude-code")
        .into_iter()
        .map(|w| w.name)
        .collect();
    assert_eq!(used, ["db-tools", "review-rules"]);
    wait("the hub to hear why the other was refused", || {
        agora_hub::shares::Shares::new(hub.state.hub.store())
            .list(false)
            .unwrap()
            .iter()
            .any(|i| {
                i.name == "other-tools"
                    && i.refused.iter().any(|r| {
                        r.code == "approval.signature_invalid" && r.item_hash == refused_hash
                    })
            })
    });
    // An agent of the kind gets the item as a second MCP file, outside its worktree and readable by this user only, and its start says
    // so; the file goes with the agent.
    let mut local = agora_node::control::Client::connect(&cfg.socket).unwrap();
    let started = local
        .call(v1::command_request::Command::AgentStart(v1::AgentStart {
            kind: "probe".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(a)) = started.result else {
        panic!("not started");
    };
    let shared_file = node.shared.agent_file(&a.agent_id);
    // The finished report only: the probe writes `<report>.tmp` and renames it, so the `.tmp` can vanish between listing and reading
    // (macOS CI, run on bde4b4da).
    let report = |e: &std::fs::DirEntry| {
        let name = e.file_name().to_string_lossy().into_owned();
        name.starts_with("probe-") && name.ends_with(".json")
    };
    wait("the agent to say what it was started with", || {
        std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|e| report(&e))
    });
    let probe = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .find(|e| report(e))
        .unwrap();
    let said: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(probe.path()).unwrap()).unwrap();
    let args: Vec<String> = said["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert!(
        args.iter().any(|x| x == &shared_file.to_string_lossy()),
        "{args:?}"
    );
    let written: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&shared_file).unwrap()).unwrap();
    assert_eq!(written["mcpServers"]["db-tools"]["command"], "npx");
    assert!(
        written["mcpServers"].get("other-tools").is_none(),
        "never the refused one"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&shared_file)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
    assert!(
        !shared_file.starts_with(dir.join("wt")),
        "outside the worktree"
    );
    let given = node
        .events
        .events_after(0)
        .into_iter()
        .find_map(|e| match e.body {
            Some(v1::event::Body::AgentStarted(s)) if s.agent_id == a.agent_id => {
                Some(s.shared_items)
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(
        given.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["db-tools", "review-rules"]
    );
    // Its skills are a plugin folder of the node's own, outside the worktree, named by the kind's flag.
    let skills_dir = node.shared.skills_dir(&a.agent_id);
    let at = args
        .iter()
        .position(|x| x == "--plugin-dir")
        .expect("the skills flag");
    assert_eq!(args[at + 1], skills_dir.to_string_lossy());
    assert_eq!(
        std::fs::read_to_string(skills_dir.join("skills/review-rules/SKILL.md")).unwrap(),
        "---\nname: review-rules\ndescription: how we review\n---\n\ncite the file"
    );
    assert!(skills_dir.join(".claude-plugin/plugin.json").is_file());
    assert!(
        !skills_dir.starts_with(dir.join("wt")),
        "outside the worktree"
    );
    local
        .call(v1::command_request::Command::AgentStop(v1::AgentStop {
            agent_id: a.agent_id.clone(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    wait(
        "its file of shared servers and its skills to go with it",
        || !shared_file.exists() && !skills_dir.exists(),
    );
}

/// ADR-0130 Amendment B end to end: the owner gives a shared-board task to an agent through a real hub and node; the hub writes its
/// reference into the dispatch, the node carries it into the claim it makes, and when the owner accepts the agent's report the task
/// comes back to them as their own notice (`PersonalNoticesPage`), with a hint pushed to their window. A task the agent claimed by
/// itself, accepted the same way, gives no such notice.
#[test]
fn a_task_the_owner_gives_through_the_hub_comes_back_to_them_as_their_notice_when_accepted() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    use agora_node::control::Client;
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::frame::kinds;
    use agora_protocol::frame::{Frame, STREAM_COMMANDS, STREAM_EVENTS};
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    use prost::Message;
    use serde_json::{json, Value};
    let fake = fake_agent_bin::path_buf();
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("dispatcher-notice");
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("ad.toml"),
        format!("kind = \"adapted\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\", \"--relay-session\"]\n", fake.to_string_lossy()),
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![repo],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let out = MeshOut::new();
    node.mesh.set_remote(out.clone());
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    link.mesh_out = Some(out);
    link.mesh = Some(Arc::clone(&node.mesh));
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    let mut local = Client::connect(&cfg.socket).unwrap();
    let started = local
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "adapted".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
        panic!("not started");
    };
    let agent = s.agent_id.clone();
    let key = format!("laptop/{agent}");
    wait("the agent reaches the hub with its project", || {
        hub.state
            .hub
            .view()
            .0
            .agents
            .get(&key)
            .is_some_and(|a| !a.project_id.is_empty())
    });
    let project = hub.state.hub.view().0.agents[&key].project_id.clone();
    wait("the node's link offers the dispatcher's reference", || {
        hub.state
            .hub
            .router()
            .nodes_with(agora_protocol::handshake::TASK_DISPATCH_REF_V1)
            .iter()
            .any(|n| n == "laptop")
    });
    // A board is shared once its project is on two machines: a second one has a copy too.
    let desk_dir = tmp("dispatcher-notice-desk");
    std::fs::create_dir_all(desk_dir.join("data")).unwrap();
    let desk_cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "desk".into(),
        socket: desk_dir.join("c.sock"),
        data_dir: desk_dir.join("data"),
        worktree_root: desk_dir.join("wt"),
        manifests_dir: protected_manifests(desk_dir.join("manifests")),
        projects: vec![],
        limits: Default::default(),
    };
    let desk = agora_node::daemon::Node::start(&desk_cfg).unwrap();
    let mut desk_link = hub.link(addr);
    (desk_link.cert_pem, desk_link.key_pem) = hub.enroll("desk");
    let _desk_uplink = spawn(Arc::clone(&desk.events), desk_link).unwrap();
    desk.events
        .checkout_discovered("desk", &project, Path::new("/work/myproject"));
    hub.state.hub.store().enable_task_review(&project).unwrap();
    wait("shared-board Review is enabled", || {
        let (view, pos) = hub.state.hub.view();
        server::snapshot_of(&view, pos)
            .review_enabled_project_ids
            .contains(&project)
    });
    // ADR-0158 step 2: only the agent's own tree speaks on its socket; the fake agent's `--relay-session` carries this connection.
    let mut worker = adapter_relay(&node.mesh.socket_path(&AgentId::new(&agent)));
    mcp(
        &mut worker,
        1,
        "initialize",
        json!({"protocolVersion": "2025-03-26"}),
    );
    let tool = |c: &mut agora_platform::LocalStream, name: &str, args: Value| -> Value {
        let response = mcp(
            c,
            20,
            "tools/call",
            json!({"name": name, "arguments": args}),
        );
        assert_ne!(response["isError"], true, "{name}: {response}");
        serde_json::from_str(response["content"][0]["text"].as_str().unwrap()).unwrap()
    };

    let mut window = hub.client(addr);
    let f = |stream_id, kind, payload| Frame {
        stream_id,
        kind,
        seq: None,
        payload,
    };
    hub.rt
        .block_on(window.send(&f(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        )))
        .unwrap();
    // One command from the window, its answer, and whether a hint of this person's notices came meanwhile.
    let mut hinted = false;
    let mut call =
        |window: &mut agora_protocol::ws::Conn<_>, target: &str, cmd: Cmd| -> v1::CommandResponse {
            let request = v1::CommandRequest {
                request_id: "dispatcher-notice".into(),
                target_node: target.into(),
                command: Some(cmd),
                ..Default::default()
            };
            hub.rt.block_on(async {
                window
                    .send(&f(STREAM_COMMANDS, 0, request.encode_to_vec()))
                    .await
                    .unwrap();
                loop {
                    let frame = tokio::time::timeout(Duration::from_secs(20), window.recv())
                        .await
                        .unwrap()
                        .unwrap()
                        .unwrap();
                    if frame.stream_id == STREAM_EVENTS {
                        if let Ok(pe) = v1::PositionedEvent::decode(frame.payload.as_slice()) {
                            if matches!(
                                pe.event.and_then(|e| e.body),
                                Some(v1::event::Body::PersonalNoticesChanged(_))
                            ) {
                                hinted = true;
                            }
                        }
                    }
                    if (frame.stream_id, frame.kind) == (STREAM_COMMANDS, 1) {
                        return v1::CommandResponse::decode(frame.payload.as_slice()).unwrap();
                    }
                }
            })
        };
    let ok = |r: &v1::CommandResponse| {
        assert!(
            matches!(r.result, Some(v1::command_response::Result::Ok(_))),
            "{r:?}"
        );
    };
    let accept = |call: &mut dyn FnMut(
        &mut agora_protocol::ws::Conn<_>,
        &str,
        Cmd,
    ) -> v1::CommandResponse,
                  window: &mut agora_protocol::ws::Conn<_>,
                  task: &str| {
        let r = call(
            window,
            "",
            Cmd::TaskReviewDecide(v1::TaskReviewDecide {
                project_id: project.clone(),
                task_id: task.into(),
                report_revision: 1,
                decision: v1::TaskReviewDecision::Accept as i32,
                return_note: String::new(),
            }),
        );
        ok(&r);
    };
    let notices = |call: &mut dyn FnMut(
        &mut agora_protocol::ws::Conn<_>,
        &str,
        Cmd,
    ) -> v1::CommandResponse,
                   window: &mut agora_protocol::ws::Conn<_>|
     -> Vec<v1::PersonalNotice> {
        let r = call(
            window,
            "",
            Cmd::PersonalNoticesPage(v1::PersonalNoticesPage {
                after_created_ms: 0,
                after_notice_id: String::new(),
                limit: 50,
            }),
        );
        match r.result {
            Some(v1::command_response::Result::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::PersonalNoticesPage(p)),
            })) => p.notices,
            other => panic!("{other:?}"),
        }
    };

    // The owner turns on the notices of tasks they give (no channel).
    let r = call(
        &mut window,
        "",
        Cmd::ProjectNoticesSettingsSet(v1::ProjectNoticesSettingsSet {
            project_id: project.clone(),
            dispatcher: true,
            channel: String::new(),
        }),
    );
    ok(&r);
    // Given by the owner through the hub: the node claims it for the agent with the hub's reference.
    let given = tool(
        &mut worker,
        "task_create",
        json!({"title": "Given by the owner"}),
    );
    let given = given["task_id"].as_str().unwrap().to_string();
    // ADR-0095 Amendment A (t-2315): a dispatch bound to this machine's local board, for a task ID that is on the hub's shared board
    // (as after a promotion, while the person's window still showed the local card): the hub lets it reach its writer, and the machine
    // refuses it, through the hub and on its own socket, as its own board of the project is not there; neither claims the shared task
    // (it is given below) or sends a prompt.
    let bound = v1::TaskDispatch {
        local_board_node_id: "laptop".into(),
        project_id: project.clone(),
        task_id: given.clone(),
        agent_id: agent.clone(),
        ..Default::default()
    };
    let unavailable = |e: &v1::ErrorInfo| {
        assert_eq!(e.code, "board.unavailable", "{e:?}");
        assert!(
            matches!(
                e.params.get("project_id").and_then(|p| p.value.as_ref()),
                Some(v1::param_value::Value::Str(p)) if agora_core::same_project(p, &project)
            ),
            "{e:?}"
        );
    };
    let r = call(&mut window, "laptop", Cmd::TaskDispatch(bound.clone()));
    match &r.result {
        Some(v1::command_response::Result::Err(e)) => unavailable(e),
        other => panic!("the hub gives a bound dispatch: {other:?}"),
    }
    let e = local
        .call(Cmd::TaskDispatch(bound))
        .unwrap()
        .expect_err("the machine gives a bound dispatch");
    unavailable(&e);
    let r = call(
        &mut window,
        "laptop",
        Cmd::TaskDispatch(v1::TaskDispatch {
            leader_transfer: None,
            flow_give: None,
            leader_give: None,
            replace_claim_revision: 0,
            local_board_node_id: String::new(),
            project_id: project.clone(),
            task_id: given.clone(),
            agent_id: agent.clone(),
            by_user: String::new(),
            dispatch_ref: Vec::new(),
        }),
    );
    ok(&r);
    wait(
        "the hub sees the dispatched task claimed by the agent",
        || {
            hub.state
                .hub
                .view()
                .0
                .tasks
                .get(&format!("{project}/{given}"))
                .is_some_and(|t| t.owner == key)
        },
    );
    tool(
        &mut worker,
        "task_complete",
        json!({"task_id": given, "summary": "done as asked", "refs": []}),
    );
    assert!(
        notices(&mut call, &mut window).is_empty(),
        "nothing before the owner accepts"
    );
    accept(&mut call, &mut window, &given);
    let mine = notices(&mut call, &mut window);
    assert_eq!(mine.len(), 1, "{mine:?}");
    assert_eq!(
        (mine[0].task_id.as_str(), mine[0].report_revision),
        (given.as_str(), 1)
    );
    assert_eq!(
        agora_core::fold_project_id(&mine[0].project_id),
        agora_core::fold_project_id(&project)
    );

    // Claimed by the agent itself: accepted the same way, it is nobody's dispatch.
    let own = tool(
        &mut worker,
        "task_create",
        json!({"title": "Taken by the agent"}),
    );
    let own = own["task_id"].as_str().unwrap().to_string();
    tool(&mut worker, "task_claim", json!({"task_id": own}));
    tool(
        &mut worker,
        "task_complete",
        json!({"task_id": own, "summary": "done on my own", "refs": []}),
    );
    accept(&mut call, &mut window, &own);
    let after = notices(&mut call, &mut window);
    assert_eq!(
        after.len(),
        1,
        "no notice for a task nobody gave: {after:?}"
    );
    drop(call);
    assert!(
        hinted,
        "the owner's window was told that their notices changed"
    );
    drop(node);
}

/// ADR-0148 (the shared-board audit of 2026-12-04, claim C5): the claim revision a real dispatch's claim answer gives the machine is
/// the one the hub's board holds, so a dispatch whose prompt never reached its agent gives its task back. The owner gives a shared task
/// to an agent in a turn, so the prompt waits; the turn is cancelled and its queue dropped; the node sends `task_dispatch_release` with
/// the revision from the claim's answer, and the hub opens the task again and records the failed dispatch. A revision the hub numbered
/// differently would be refused as stale, and the task would stay claimed by an agent that never got it.
#[test]
fn a_dispatch_whose_prompt_is_dropped_gives_the_shared_task_back_with_the_claims_own_revision() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    use agora_node::control::Client;
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::frame::kinds;
    use agora_protocol::frame::{Frame, STREAM_COMMANDS, STREAM_EVENTS};
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    use prost::Message;
    use serde_json::{json, Value};
    let fake = fake_agent_bin::path_buf();
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("dispatch-release-e2e");
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    // A structured agent whose prompt `slow` holds its turn open until it is cancelled, so a dispatch's prompt waits behind it.
    std::fs::write(
        manifests.join("acp-fake.toml"),
        // Through the bridge in the `agora` binary, as a kind with `[structured] acp` runs (this node runs inside the test's process).
        format!(
            "kind = \"acp-fake\"\ndisplay_name = \"Fake ACP\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"acp-bridge\", \"--\", {:?}, \"--acp\", \"--relay-session\"]\n",
            env!("CARGO_BIN_EXE_agora"),
            fake.to_string_lossy()
        ),
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![repo],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let out = MeshOut::new();
    node.mesh.set_remote(out.clone());
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    link.mesh_out = Some(out);
    link.mesh = Some(Arc::clone(&node.mesh));
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    let mut local = Client::connect(&cfg.socket).unwrap();
    let started = local
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "acp-fake".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
        panic!("not started");
    };
    let agent = s.agent_id.clone();
    let key = format!("laptop/{agent}");
    wait("the agent reaches the hub with its project", || {
        hub.state
            .hub
            .view()
            .0
            .agents
            .get(&key)
            .is_some_and(|a| !a.project_id.is_empty())
    });
    let project = hub.state.hub.view().0.agents[&key].project_id.clone();
    wait("the node's link offers the dispatcher's reference", || {
        hub.state
            .hub
            .router()
            .nodes_with(agora_protocol::handshake::TASK_DISPATCH_REF_V1)
            .iter()
            .any(|n| n == "laptop")
    });
    // A board is shared once its project is on two machines.
    let desk_dir = tmp("dispatch-release-e2e-desk");
    std::fs::create_dir_all(desk_dir.join("data")).unwrap();
    let desk_cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "desk".into(),
        socket: desk_dir.join("c.sock"),
        data_dir: desk_dir.join("data"),
        worktree_root: desk_dir.join("wt"),
        manifests_dir: protected_manifests(desk_dir.join("manifests")),
        projects: vec![],
        limits: Default::default(),
    };
    let desk = agora_node::daemon::Node::start(&desk_cfg).unwrap();
    let mut desk_link = hub.link(addr);
    (desk_link.cert_pem, desk_link.key_pem) = hub.enroll("desk");
    let _desk_uplink = spawn(Arc::clone(&desk.events), desk_link).unwrap();
    desk.events
        .checkout_discovered("desk", &project, Path::new("/work/myproject"));
    // The hub answers a board call "not shared" until it sees the project on both machines, and the node then keeps its board local
    // for a while: the task would be created there, and the hub's board would not hold it (a slow first start on Windows did this).
    wait("the hub sees the project on both machines", || {
        agora_hub::board::nodes_with(&hub.state.hub.view().0, &project)
            == ["desk".to_string(), "laptop".to_string()]
    });
    // ADR-0158 step 2: only the agent's own tree speaks on its socket; the fake agent's `--relay-session` carries this connection.
    let mut worker = adapter_relay(&node.mesh.socket_path(&AgentId::new(&agent)));
    mcp(
        &mut worker,
        1,
        "initialize",
        json!({"protocolVersion": "2025-03-26"}),
    );
    let created = mcp(
        &mut worker,
        2,
        "tools/call",
        json!({"name": "task_create", "arguments": {"title": "Given, never delivered"}}),
    );
    assert_ne!(created["isError"], true, "{created}");
    let created: Value =
        serde_json::from_str(created["content"][0]["text"].as_str().unwrap()).unwrap();
    let task = created["task_id"].as_str().unwrap().to_string();
    let task_key = format!("{project}/{task}");
    wait("the task is on the hub's board", || {
        hub.state.hub.view().0.tasks.contains_key(&task_key)
    });

    // The agent is in a turn that stays open: a prompt sent now waits behind it (retried while its session is still on its way).
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let r = local.call(Cmd::AgentPrompt(v1::AgentPrompt {
            attachment_ids: Vec::new(),
            agent_id: agent.clone(),
            text: "slow".into(),
        }));
        match r {
            Ok(Ok(_)) => break,
            other => {
                assert!(
                    Instant::now() < end,
                    "the agent never took a prompt: {other:?}"
                );
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    wait("the agent works in its turn", || {
        hub.state.hub.view().0.agents[&key].state == v1::AgentState::Working
    });

    let mut window = hub.client(addr);
    let f = |stream_id, kind, payload| Frame {
        stream_id,
        kind,
        seq: None,
        payload,
    };
    hub.rt
        .block_on(window.send(&f(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        )))
        .unwrap();
    // Each request has its own id, and only the answer that names it is taken.
    let mut sent = 0;
    let mut call = |target: &str, cmd: Cmd| -> v1::CommandResponse {
        sent += 1;
        let request = v1::CommandRequest {
            request_id: format!("dispatch-release-{sent}"),
            target_node: target.into(),
            command: Some(cmd),
            ..Default::default()
        };
        hub.rt.block_on(async {
            window
                .send(&f(STREAM_COMMANDS, 0, request.encode_to_vec()))
                .await
                .unwrap();
            loop {
                let frame = tokio::time::timeout(Duration::from_secs(20), window.recv())
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap();
                if (frame.stream_id, frame.kind) == (STREAM_COMMANDS, 1) {
                    let r = v1::CommandResponse::decode(frame.payload.as_slice()).unwrap();
                    if r.request_id == request.request_id {
                        return r;
                    }
                }
            }
        })
    };
    let r = call(
        "laptop",
        Cmd::TaskDispatch(v1::TaskDispatch {
            leader_transfer: None,
            flow_give: None,
            leader_give: None,
            replace_claim_revision: 0,
            local_board_node_id: String::new(),
            project_id: project.clone(),
            task_id: task.clone(),
            agent_id: agent.clone(),
            by_user: String::new(),
            dispatch_ref: Vec::new(),
        }),
    );
    match &r.result {
        Some(v1::command_response::Result::Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::TaskDispatch(d)),
        })) => assert!(d.queued, "the prompt waits behind the turn: {d:?}"),
        other => panic!("{other:?}"),
    }
    wait("the hub sees the task claimed by the agent", || {
        hub.state
            .hub
            .view()
            .0
            .tasks
            .get(&task_key)
            .is_some_and(|t| t.owner == key)
    });

    // The turn is cancelled and its queue dropped: the prompt never reaches the agent, and the node gives the task back with the
    // revision the claim's answer named.
    local
        .call(Cmd::AgentCancelTurn(v1::AgentCancelTurn {
            agent_id: agent.clone(),
            drop_queue: true,
        }))
        .unwrap()
        .expect("cancelled");
    wait("the hub opens the task again", || {
        hub.state
            .hub
            .view()
            .0
            .tasks
            .get(&task_key)
            .is_some_and(|t| t.owner.is_empty() && !t.done)
    });
    let read = call(
        "",
        Cmd::TaskRead(v1::TaskRead {
            project_id: project.clone(),
            task_id: task.clone(),
        }),
    );
    let Some(v1::command_response::Result::Ok(v1::CommandOk {
        result: Some(v1::command_ok::Result::TaskRead(read)),
    })) = read.result
    else {
        panic!("{read:?}");
    };
    let kinds: Vec<_> = read.history.iter().map(|e| e.kind()).collect();
    assert_eq!(
        kinds.last(),
        Some(&v1::TaskHistoryKind::DispatchFailed),
        "{kinds:?}"
    );
    assert_eq!(read.history.last().unwrap().actor_agent_id, key);
    assert_eq!(read.claim_revision, 0);
    drop(node);
}

/// ADR-0149: an owner window can read the local Claude login without starting an agent. The reply never becomes a snapshot or event.
#[test]
fn the_default_login_is_a_signed_ephemeral_response() {
    use agora_protocol::v1::{
        self, command_ok::Result as Ok_, command_request::Command as Cmd,
        command_response::Result as Response,
    };
    use agora_tui::client::{Hub as ConsoleHub, Session};

    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || std::env::consts::FAMILY != "unix" {
        return;
    }
    let dir = tmp("default-login");
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    let data = dir.join("data");
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&manifests).unwrap();
    agora_node::approvals::trust_device(
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &device.id,
        &device.public_key_hex(),
    )
    .unwrap();
    std::fs::write(manifests.join("probe.toml"), r#"kind = "probe"
display_name = "Probe"
version = "1"
min_engine = 12
[process]
launch = ['/bin/sh']
[accounts]
default_login = "claude_auth_status"
config_dir_env = "PROBE_ACCOUNT_CONFIG_DIR"
status = ['/bin/sh', '-c', '''printf '%s' '{"loggedIn":true,"authMethod":"claude.ai","email":"only-in-reply@example.test","orgId":"private-org","accessToken":"private-token"}' ''']
"#).unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: data,
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let hub = hubside("laptop");
    let addr = hub.listen("127.0.0.1:0");
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    link.grants = Some(Arc::clone(&node.grants));
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    wait("default login capability", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get("laptop")
            .is_some_and(|n| n.online)
    });
    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let mut session = Session::connect(&console, "client-token").unwrap();
    let ask = |target: &str| {
        Cmd::AgentDefaultLogin(v1::AgentDefaultLogin {
            kind: "probe".into(),
            authorization: device.authorize(
                target,
                "default_login",
                "",
                "probe",
                "",
                false,
                false,
                agora_node::grants::now_ms(),
            ),
        })
    };
    let duration = Duration::from_secs(30);
    let list = Cmd::AgentDefaultLogin(v1::AgentDefaultLogin {
        kind: String::new(),
        authorization: device.authorize(
            "laptop",
            "default_login_kinds",
            "",
            "",
            "",
            false,
            false,
            agora_node::grants::now_ms(),
        ),
    });
    let discovered = session.command_ok("laptop", list, duration).unwrap();
    let Some(Ok_::AgentDefaultLogin(discovered)) = discovered.result else {
        panic!("no default login tool list");
    };
    assert!(discovered.email.is_empty());
    assert!(discovered
        .tools
        .iter()
        .any(|tool| tool.kind == "probe" && tool.display_name == "Probe"));
    let signed = ask("laptop");
    assert!(session
        .command_ok("laptop", ask("elsewhere"), duration)
        .is_err());
    let reply = session
        .command_ok("laptop", signed.clone(), duration)
        .unwrap();
    let Some(Ok_::AgentDefaultLogin(login)) = reply.result else {
        panic!("no default login");
    };
    assert_eq!(login.email, "only-in-reply@example.test");
    assert_eq!(login.status, v1::AccountStatus::Ready as i32);
    assert!(session.command_ok("laptop", signed, duration).is_err());

    let mut local = agora_node::control::Client::connect(&cfg.socket).unwrap();
    let mut request = v1::CommandRequest {
        request_id: "signed".into(),
        idempotency_key: "same-key".into(),
        command: Some(ask("laptop")),
        ..Default::default()
    };
    assert!(matches!(
        local.request(&request, duration).unwrap().result,
        Some(Response::Ok(_))
    ));
    request.request_id = "unsigned".into();
    request.command = Some(Cmd::AgentDefaultLogin(v1::AgentDefaultLogin {
        kind: "probe".into(),
        authorization: None,
    }));
    assert!(matches!(
        local.request(&request, duration).unwrap().result,
        Some(Response::Err(_))
    ));

    let stored = format!(
        "{:?} {:?}",
        hub.state.hub.view().0,
        node.events.events_after(0)
    );
    for value in ["only-in-reply@example.test", "private-org", "private-token"] {
        assert!(!stored.contains(value));
    }
}

/// RM-26 (t-936): a member granted one project on a machine sees that project's folders, including the separate worktrees agents were
/// started in there (each registered as a workspace of the same project, so the same folded project), and may list and choose them. A
/// separate worktree of another project reaches the member neither in its snapshot nor live, and choosing it is refused with the same
/// answer as a folder no project holds.
#[test]
fn a_member_sees_its_projects_worktrees_and_nothing_of_another_projects() {
    use agora_hub::store::EventStore;
    use agora_hub::users::{Access, Role};
    use agora_node::control::Client;
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    use agora_tui::client::{Hub as ConsoleHub, Session, Update};
    use prost::Message;
    use std::collections::BTreeSet;
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    struct Member(Arc<Mutex<BTreeSet<String>>>);
    impl ClientAuth for Member {
        fn check(&self, token: &str) -> bool {
            token == "client-token"
        }
        fn access(&self, token: &str) -> Option<Access> {
            self.check(token).then(|| Access {
                role: Role::Member,
                user: "rm".into(),
                projects: Some(self.0.lock().unwrap().clone()),
                session: String::new(),
                session_key: None,
            })
        }
    }
    let granted = Arc::new(Mutex::new(BTreeSet::new()));
    let mut hub = hubside("laptop");
    Arc::get_mut(&mut hub.state).unwrap().auth = Box::new(Member(Arc::clone(&granted)));
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("member-worktrees");
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("shell.toml"),
        "kind = \"shell\"\ndisplay_name = \"Shell\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
    )
    .unwrap();
    let pick_dir = tmp("member-worktrees-pick");
    std::fs::create_dir_all(&*pick_dir).unwrap();
    let pick = agora_platform::canonicalize_plain(&pick_dir).unwrap();
    for name in ["app", "other"] {
        let repo = pick.join(name);
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", name]);
    }
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    agora_node::approvals::trust_device(
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &device.id,
        &device.public_key_hex(),
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: data,
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![pick.join("app"), pick.join("other")],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    link.grants = Some(Arc::clone(&node.grants));
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    let project_of = |name: &str| {
        let folder = pick.join(name).to_string_lossy().into_owned();
        hub.state
            .hub
            .view()
            .0
            .checkouts
            .values()
            .find(|(_, _, path)| *path == folder)
            .map(|(_, project, _)| project.clone())
    };
    wait("both projects in the hub", || {
        project_of("app").is_some() && project_of("other").is_some()
    });
    let (app_project, other_project) = (project_of("app").unwrap(), project_of("other").unwrap());
    // The owner, on the machine itself, starts an agent in a separate worktree of each project.
    let mut local = Client::connect(&cfg.socket).unwrap();
    let separate = |local: &mut Client, name: &str, project: &str| {
        let started = local
            .call(Cmd::AgentLaunch(v1::AgentLaunch {
                path: pick.join(name).to_string_lossy().into_owned(),
                project_id: project.into(),
                kind: "shell".into(),
                separate_worktree: true,
                ..Default::default()
            }))
            .unwrap()
            .unwrap();
        let Some(v1::command_ok::Result::AgentLaunch(s)) = started.result else {
            panic!("not started in {name}");
        };
        s.path
    };
    let app_worktree = separate(&mut local, "app", &app_project);
    let other_worktree = separate(&mut local, "other", &other_project);
    wait("both worktrees in the hub", || {
        let v = hub.state.hub.view().0;
        [&app_worktree, &other_worktree]
            .iter()
            .all(|w| v.workspaces.values().any(|s| &&s.path == w))
    });
    granted
        .lock()
        .unwrap()
        .insert(format!("laptop/{app_project}"));
    let console = ConsoleHub {
        addr: addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let snapshot_of = |session: &mut Session| {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            match session.next(Duration::from_millis(200)) {
                Update::Snapshot(s) => break *s,
                Update::Closed => panic!("the hub closed the member's connection"),
                _ => assert!(Instant::now() < end, "no snapshot"),
            }
        }
    };
    let mut session = Session::connect(&console, "client-token").unwrap();
    let snapshot = snapshot_of(&mut session);
    let app = pick.join("app").to_string_lossy().into_owned();
    // The Known folders of the start window: the project and its own worktree, nothing of `other`.
    assert_eq!(
        agora_tui::picker::project_roots(&snapshot, "laptop"),
        [app.clone(), app_worktree.clone()]
    );
    assert!(snapshot
        .checkouts
        .iter()
        .all(|c| c.project_id == app_project));
    assert!(snapshot
        .workspaces
        .iter()
        .all(|w| w.project_id == app_project));
    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let sign = |op: &str, path: &str| {
        device
            .authorize("laptop", op, path, "", "", false, false, now())
            .unwrap()
    };
    // The project's own worktree is the member's to list and choose: the machine names the same project for it.
    assert_eq!(
        session
            .list_folder("laptop", &app_worktree, sign("list", &app_worktree))
            .unwrap()
            .path,
        app_worktree
    );
    let info = session
        .inspect_folder("laptop", &app_worktree, sign("inspect", &app_worktree))
        .unwrap();
    assert_eq!(
        (info.path.as_str(), info.project_id.as_str()),
        (app_worktree.as_str(), app_project.as_str())
    );
    // Another project's worktree is refused as a folder no project holds is: the answer does not say which.
    let refused = |r: Result<v1::DirectoryEntries, v1::ErrorInfo>| {
        let e = r.unwrap_err();
        (e.code, e.params.get("action").map(|p| p.value.clone()))
    };
    let nowhere = pick.join("nowhere").to_string_lossy().into_owned();
    assert_eq!(
        refused(session.list_folder("laptop", &other_worktree, sign("list", &other_worktree))),
        refused(session.list_folder("laptop", &nowhere, sign("list", &nowhere)))
    );
    assert_eq!(
        refused(session.list_folder("laptop", &other_worktree, sign("list", &other_worktree))).0,
        "auth.forbidden"
    );
    // Live: while the member watches, the owner starts another agent in a separate worktree of `other`. Every event that came of it
    // is refused by the member's scope, except what belongs to `app`.
    let (before, pos) = hub.state.hub.view();
    let mut scope =
        agora_hub::scope::Scope::from_view([format!("laptop/{app_project}")].into(), &before);
    let live_worktree = separate(&mut local, "other", &other_project);
    wait("the live worktree in the hub", || {
        hub.state
            .hub
            .view()
            .0
            .workspaces
            .values()
            .any(|w| w.path == live_worktree)
    });
    let events = hub.state.hub.store().events_after(pos, 1000).unwrap();
    assert!(!events.is_empty());
    let other_head = other_project.trim_start_matches('#');
    for e in events {
        let ev = v1::Event::decode(e.payload.as_slice()).unwrap();
        let seen = format!("{:?}", ev.body);
        if scope.admit(&ev) {
            assert!(
                !seen.contains(&other_project)
                    && !seen.contains(other_head)
                    && !seen.contains(&live_worktree)
                    && !seen.contains(&other_worktree),
                "the member was given {seen}"
            );
        }
    }
    // And a fresh connection's snapshot still holds `app` alone.
    let mut again = Session::connect(&console, "client-token").unwrap();
    let snapshot = snapshot_of(&mut again);
    assert_eq!(
        agora_tui::picker::project_roots(&snapshot, "laptop"),
        [app, app_worktree]
    );
    drop(node);
    let _ = std::fs::remove_dir_all(&pick);
    let _ = std::fs::remove_dir_all(&dir);
}

/// ADR-0158: the fake agent's relay socket for the agent socket `socket` (`--relay`, crates/agora-fake-agent/src/relay.rs): the same
/// file name in `r` beside the socket's folder.
fn relay_of(socket: &Path) -> PathBuf {
    let name = socket.file_name().unwrap().to_owned();
    socket
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("r")
        .join(name)
}

/// A connection to the agent socket `socket` from inside its agent's process tree (ADR-0158: the node serves the socket to the
/// agent's own processes only), through the fake agent's relay, waiting up to 20 s for the relay to open.
fn relay_connect(socket: &Path) -> agora_platform::LocalStream {
    let relay = relay_of(socket);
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

/// ADR-0095 Amendment A (t-2315 step 3), end to end: a Give bound to a machine's own node-local Review board claims the card there,
/// and a prompt that could not be sent gives it back on that board; once the board moved to the hub (ADR-0125 Amendment A) and the
/// shared board holds the card's old ID, the same request, sent again unchanged, is refused as `board.unavailable` through the hub and
/// on the machine's socket, and neither board changes nor does a prompt reach the agent.
#[test]
fn a_give_bound_to_a_local_review_board_is_compensated_there_and_refused_once_the_board_moved() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    use agora_node::control::Client;
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::frame::kinds;
    use agora_protocol::frame::{Frame, STREAM_COMMANDS, STREAM_EVENTS};
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    use prost::Message;
    use serde_json::{json, Value};
    let fake = fake_agent_bin::path_buf();
    let dir = tmp("bound-give-e2e");
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let root = std::process::Command::new("git")
        .args(["rev-list", "--max-parents=0", "HEAD"])
        .current_dir(&repo)
        .output()
        .unwrap();
    // A repository without a remote is the project `#<root commit>`.
    let project = format!("#{}", String::from_utf8(root.stdout).unwrap().trim());
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    // A structured agent whose prompt `slow` holds its turn open until it is cancelled, so a dispatch's prompt waits behind it.
    std::fs::write(
        manifests.join("acp-fake.toml"),
        format!(
            "kind = \"acp-fake\"\ndisplay_name = \"Fake ACP\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"acp-bridge\", \"--\", {:?}, \"--acp\", \"--relay-session\"]\n",
            env!("CARGO_BIN_EXE_agora"),
            fake.to_string_lossy()
        ),
    )
    .unwrap();
    // The owner keeps this project's board on the machine, with Review (`board.local_review`), and the hub's owner has asked for
    // Review on its shared board, so the board can move there once the project is on a second machine.
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(
        dir.join("data").join(agora_node::daemon::POLICY_FILE),
        format!("board.local_review = {project}\n"),
    )
    .unwrap();
    let store = SqliteStore::open_in_memory().unwrap();
    store.enable_task_review(&project).unwrap();
    let hub = hubside_on("laptop", store, Ca::generate("hub ca").unwrap());
    let addr = hub.listen("127.0.0.1:0");
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![repo],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let out = MeshOut::new();
    node.mesh.set_remote(out.clone());
    let mut link = hub.link(addr);
    link.commands = Some(cfg.socket.clone());
    link.mesh_out = Some(out);
    link.mesh = Some(Arc::clone(&node.mesh));
    let _uplink = spawn(Arc::clone(&node.events), link).unwrap();
    let mut local = Client::connect(&cfg.socket).unwrap();
    let started = local
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "acp-fake".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
        panic!("not started");
    };
    let agent = s.agent_id.clone();
    let key = format!("laptop/{agent}");
    wait("the agent reaches the hub with its project", || {
        hub.state
            .hub
            .view()
            .0
            .agents
            .get(&key)
            .is_some_and(|a| agora_core::same_project(&a.project_id, &project))
    });
    wait("the node's link offers a Give bound to its board", || {
        hub.state
            .hub
            .router()
            .nodes_with(agora_protocol::handshake::TASK_DISPATCH_LOCAL_WRITER_V1)
            .iter()
            .any(|n| n == "laptop")
    });
    // What the hub shows of the machine's board (its revision and state), and of its cards; `None` once it is not shown (moved).
    let local_board = || {
        let (view, pos) = hub.state.hub.view();
        let snapshot = server::snapshot_of(&view, pos);
        let board = snapshot
            .local_review_boards
            .iter()
            .find(|b| b.node_id == "laptop" && agora_core::same_project(&b.project_id, &project))
            .map(|b| (b.revision, b.state()))?;
        let cards: Vec<_> = snapshot
            .tasks
            .into_iter()
            .filter(|t| t.local_board_node_id == "laptop")
            .map(|t| (t.task_id, t.claimed_by_agent_id, t.done))
            .collect();
        Some((board, cards))
    };
    wait("the hub shows the machine's writable board", || {
        local_board().is_some_and(|((_, state), _)| state == v1::LocalTaskBoardState::Writable)
    });

    // ADR-0158 step 2: only the agent's own tree speaks on its socket; the fake agent's `--relay-session` carries this connection.
    let mut worker = adapter_relay(&node.mesh.socket_path(&AgentId::new(&agent)));
    mcp(
        &mut worker,
        1,
        "initialize",
        json!({"protocolVersion": "2025-03-26"}),
    );
    let created = mcp(
        &mut worker,
        2,
        "tools/call",
        json!({"name": "task_create", "arguments": {"title": "Given on the machine's board"}}),
    );
    assert_ne!(created["isError"], true, "{created}");
    let created: Value =
        serde_json::from_str(created["content"][0]["text"].as_str().unwrap()).unwrap();
    let task = created["task_id"].as_str().unwrap().to_string();
    wait("the card is on the machine's board", || {
        local_board().is_some_and(|(_, cards)| {
            cards
                .iter()
                .any(|(id, owner, _)| *id == task && owner.is_empty())
        })
    });
    assert!(
        hub.state
            .hub
            .view()
            .0
            .tasks
            .keys()
            .all(|k| !k.starts_with(&format!("{project}/"))),
        "a board kept on one machine is not on the hub's shared board"
    );

    // The agent is in a turn that stays open: a prompt sent now waits behind it (retried while its session is still on its way).
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let r = local.call(Cmd::AgentPrompt(v1::AgentPrompt {
            attachment_ids: Vec::new(),
            agent_id: agent.clone(),
            text: "slow".into(),
        }));
        match r {
            Ok(Ok(_)) => break,
            other => {
                assert!(
                    Instant::now() < end,
                    "the agent never took a prompt: {other:?}"
                );
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    wait("the agent works in its turn", || {
        hub.state.hub.view().0.agents[&key].state == v1::AgentState::Working
    });

    let mut window = hub.client(addr);
    hub.rt
        .block_on(window.send(&Frame {
            stream_id: STREAM_EVENTS,
            kind: kinds::SUBSCRIBE,
            seq: None,
            payload: v1::Subscribe::default().encode_to_vec(),
        }))
        .unwrap();
    let mut sent = 0;
    let mut call = |target: &str, cmd: Cmd| -> v1::CommandResponse {
        sent += 1;
        let request = v1::CommandRequest {
            request_id: format!("bound-give-{sent}"),
            target_node: target.into(),
            command: Some(cmd),
            ..Default::default()
        };
        hub.rt.block_on(async {
            window
                .send(&Frame {
                    stream_id: STREAM_COMMANDS,
                    kind: 0,
                    seq: None,
                    payload: request.encode_to_vec(),
                })
                .await
                .unwrap();
            loop {
                let frame = tokio::time::timeout(Duration::from_secs(20), window.recv())
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap();
                if (frame.stream_id, frame.kind) == (STREAM_COMMANDS, 1) {
                    let r = v1::CommandResponse::decode(frame.payload.as_slice()).unwrap();
                    if r.request_id == request.request_id {
                        return r;
                    }
                }
            }
        })
    };
    // The person's Give on the local card: the dispatch names the board's writer.
    let bound = v1::TaskDispatch {
        local_board_node_id: "laptop".into(),
        project_id: project.clone(),
        task_id: task.clone(),
        agent_id: agent.clone(),
        ..Default::default()
    };
    let r = call("laptop", Cmd::TaskDispatch(bound.clone()));
    match &r.result {
        Some(v1::command_response::Result::Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::TaskDispatch(d)),
        })) => assert!(d.queued, "the prompt waits behind the turn: {d:?}"),
        other => panic!("{other:?}"),
    }
    wait(
        "the machine's board shows the card claimed by the agent",
        || {
            local_board().is_some_and(|(_, cards)| {
                cards
                    .iter()
                    .any(|(id, owner, _)| *id == task && *owner == key)
            })
        },
    );

    // The turn is cancelled and its queue dropped: the prompt never reaches the agent, and the machine gives the card back on its own
    // board (the hub's shared board never had it).
    local
        .call(Cmd::AgentCancelTurn(v1::AgentCancelTurn {
            agent_id: agent.clone(),
            drop_queue: true,
        }))
        .unwrap()
        .expect("cancelled");
    wait("the machine's board opens the card again", || {
        local_board().is_some_and(|(_, cards)| {
            cards
                .iter()
                .any(|(id, owner, done)| *id == task && owner.is_empty() && !done)
        })
    });
    wait("the agent is idle again", || {
        hub.state.hub.view().0.agents[&key].state != v1::AgentState::Working
    });

    // A second machine takes up the project: the board is shared now, and the hub, whose owner asked for Review on it, moves the
    // machine's board there.
    let desk_dir = tmp("bound-give-e2e-desk");
    std::fs::create_dir_all(desk_dir.join("data")).unwrap();
    let desk_cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "desk".into(),
        socket: desk_dir.join("c.sock"),
        data_dir: desk_dir.join("data"),
        worktree_root: desk_dir.join("wt"),
        manifests_dir: protected_manifests(desk_dir.join("manifests")),
        projects: vec![],
        limits: Default::default(),
    };
    let desk = agora_node::daemon::Node::start(&desk_cfg).unwrap();
    let mut desk_link = hub.link(addr);
    (desk_link.cert_pem, desk_link.key_pem) = hub.enroll("desk");
    let _desk_uplink = spawn(Arc::clone(&desk.events), desk_link).unwrap();
    desk.events
        .checkout_discovered("desk", &project, Path::new("/work/myproject"));
    // The move gives the card the shared board's next ID (a machine's board numbers its cards apart from it): it is found by its title.
    let moved = || {
        hub.state
            .hub
            .view()
            .0
            .tasks
            .iter()
            .find(|(k, t)| {
                k.starts_with(&format!("{project}/")) && t.title == "Given on the machine's board"
            })
            .map(|(k, _)| k.clone())
    };
    let end = Instant::now() + Duration::from_secs(60);
    while local_board().is_some() || moved().is_none() {
        assert!(
            Instant::now() < end,
            "the board never moved to the hub: {:?}, shared {:?}",
            local_board(),
            hub.state.hub.view().0.tasks.keys().collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let shared_key = moved().unwrap();
    let shared_task = shared_key.rsplit_once('/').unwrap().1.to_string();
    let shared_before = hub.state.hub.view().0.tasks[&shared_key].clone();
    assert!(
        shared_before.owner.is_empty() && !shared_before.done,
        "{shared_before:?}"
    );
    let history = |call: &mut dyn FnMut(&str, Cmd) -> v1::CommandResponse| {
        let read = call(
            "",
            Cmd::TaskRead(v1::TaskRead {
                project_id: project.clone(),
                task_id: shared_task.clone(),
            }),
        );
        let Some(v1::command_response::Result::Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::TaskRead(read)),
        })) = read.result
        else {
            panic!("{read:?}");
        };
        (read.claim_revision, read.history.len())
    };
    let before = history(&mut call);

    // The window still showed the local card: the same Give, sent again unchanged, is refused, through the hub and on the machine's
    // own socket, and so is one bound to the machine for the ID the shared card holds now; nothing is claimed on either board.
    let unavailable = |e: &v1::ErrorInfo| {
        assert_eq!(e.code, "board.unavailable", "{e:?}");
        assert!(
            matches!(
                e.params.get("project_id").and_then(|p| p.value.as_ref()),
                Some(v1::param_value::Value::Str(p)) if agora_core::same_project(p, &project)
            ),
            "{e:?}"
        );
    };
    let shared_id = v1::TaskDispatch {
        task_id: shared_task.clone(),
        ..bound.clone()
    };
    for request in [bound, shared_id] {
        let r = call("laptop", Cmd::TaskDispatch(request.clone()));
        match &r.result {
            Some(v1::command_response::Result::Err(e)) => unavailable(e),
            other => panic!("a Give bound to a board that moved was taken: {other:?}"),
        }
        let e = local
            .call(Cmd::TaskDispatch(request))
            .unwrap()
            .expect_err("the machine gives a Give bound to a board that moved");
        unavailable(&e);
    }
    // Given time to land, a claim would show: the shared card is as it was, the moved board is not shown again, and the agent got no
    // prompt (it would be working on it).
    std::thread::sleep(Duration::from_millis(500));
    let view = hub.state.hub.view().0;
    let shared_after = &view.tasks[&shared_key];
    assert!(
        shared_after.owner.is_empty() && !shared_after.done,
        "{shared_after:?}"
    );
    assert_ne!(
        view.agents[&key].state,
        v1::AgentState::Working,
        "no prompt reached the agent"
    );
    assert_eq!(
        history(&mut call),
        before,
        "the shared card's history is unchanged"
    );
    assert!(local_board().is_none(), "the moved board stays moved");
    drop(desk);
    drop(node);
}

/// ADR-0155 slice 2 (t-2128 S7c, S9): a leader on one machine gives a shared project's task to an agent on another, through the hub,
/// with real nodes on both sides. The owner names the leader and signs its grant with a device the hub knows and both machines trust;
/// the hub states the team to both machines, the leader's machine lists `task_give` once it keeps the grant, the hub takes the call from
/// the bound run and carries it to the other machine (which agreed on `team.leader_give.target.v1` and takes gives from leaders of other
/// machines), and that machine checks it against the statement it kept and claims the task for its agent.
#[test]
fn a_leader_on_one_machine_gives_a_shared_task_to_an_agent_on_another_through_the_hub() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    use agora_node::control::Client;
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::frame::kinds;
    use agora_protocol::frame::{Frame, STREAM_COMMANDS, STREAM_EVENTS};
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    use prost::Message;
    use serde_json::{json, Value};
    let fake = fake_agent_bin::path_buf();
    let mut hub = hubside("laptop");
    // This hub writes shared teams and carries leaders' gives, as the real one does (`HUB_CAPABILITIES`); the file's other tests keep
    // a hub without them.
    Arc::get_mut(&mut hub.state)
        .expect("not shared yet")
        .support
        .capabilities
        .extend([
            agora_protocol::handshake::TEAM_V1.to_string(),
            agora_protocol::handshake::TEAM_LEADER_GIVE_V1.to_string(),
            agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1.to_string(),
        ]);
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("leader-give-e2e");
    let desk_dir = tmp("leader-give-e2e-desk");
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let desk_repo = desk_dir.join("myproject");
    std::fs::create_dir_all(&*desk_dir).unwrap();
    git(
        &desk_dir,
        &[
            "clone",
            "-q",
            repo.to_str().unwrap(),
            desk_repo.to_str().unwrap(),
        ],
    );
    // The owner's device: registered on the hub as the owner's, and trusted on both machines by hand (so as the owner's). The machine
    // of the target takes gives from leaders of other machines.
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    {
        let at = server::now_ms();
        let name = "Browser".to_string();
        let message =
            agora_hub::devices::register_message(&device.id, &name, &device.public_key(), at);
        agora_hub::devices::Devices::new(hub.state.hub.store())
            .register(
                "owner",
                &v1::DeviceRegister {
                    device_id: device.id.clone(),
                    name,
                    public_key: device.public_key(),
                    signed_at_ms: at,
                    signature: device.sign(&message).unwrap(),
                },
                at,
            )
            .unwrap();
    }
    let node_dirs = |d: &Path| {
        let (data, manifests) = (d.join("data"), d.join("manifests"));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&manifests).unwrap();
        agora_node::approvals::trust_device(
            &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
            &device.id,
            &device.public_key_hex(),
        )
        .unwrap();
        std::fs::write(
            manifests.join("acp-fake.toml"),
            format!(
                "kind = \"acp-fake\"\ndisplay_name = \"Fake ACP\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"acp-bridge\", \"--\", {:?}, \"--acp\", \"--relay-session\"]\n",
                env!("CARGO_BIN_EXE_agora"),
                fake.to_string_lossy()
            ),
        )
        .unwrap();
        (data, manifests)
    };
    let (data, manifests) = node_dirs(&dir);
    let (desk_data, desk_manifests) = node_dirs(&desk_dir);
    // ADR-0155 Amendment B (t-10723): the desk also gates typing, so the leader's give there waits for the owner's own grant.
    std::fs::write(
        desk_data.join(agora_node::daemon::POLICY_FILE),
        "team.leader_give = other_machines\nsigned_commands = terminal.input\n",
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: data,
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![repo],
        limits: Default::default(),
    };
    let desk_cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "desk".into(),
        socket: desk_dir.join("c.sock"),
        data_dir: desk_data,
        worktree_root: desk_dir.join("wt"),
        manifests_dir: protected_manifests(desk_manifests),
        projects: vec![desk_repo],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let desk = agora_node::daemon::Node::start(&desk_cfg).unwrap();
    let mut uplinks = Vec::new();
    for (n, c, name) in [(&node, &cfg, "laptop"), (&desk, &desk_cfg, "desk")] {
        let out = MeshOut::new();
        n.mesh.set_remote(out.clone());
        let mut link = hub.link(addr);
        if name == "desk" {
            (link.cert_pem, link.key_pem) = hub.enroll("desk");
        }
        link.commands = Some(c.socket.clone());
        // As a real node's link: routed commands pass the machine's own grant gate (the desk gates typing, t-10723).
        link.grants = Some(Arc::clone(&n.grants));
        link.mesh_out = Some(out);
        link.mesh = Some(Arc::clone(&n.mesh));
        uplinks.push(spawn(Arc::clone(&n.events), link).unwrap());
    }
    let start = |socket: &Path| {
        let mut local = Client::connect(socket).unwrap();
        let started = local
            .call(Cmd::AgentStart(v1::AgentStart {
                kind: "acp-fake".into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap();
        let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
            panic!("not started");
        };
        s.agent_id
    };
    let lead = start(&cfg.socket);
    let worker = start(&desk_cfg.socket);
    let (lead_key, worker_key) = (format!("laptop/{lead}"), format!("desk/{worker}"));
    wait("both agents reach the hub with their project", || {
        let view = hub.state.hub.view().0;
        [&lead_key, &worker_key].iter().all(|k| {
            view.agents
                .get(k.as_str())
                .is_some_and(|a| !a.project_id.is_empty())
        })
    });
    let project = hub.state.hub.view().0.agents[&lead_key].project_id.clone();
    assert_eq!(
        hub.state.hub.view().0.agents[&worker_key].project_id,
        project,
        "one project on both machines"
    );
    wait("the hub sees the project on both machines", || {
        agora_hub::board::nodes_with(&hub.state.hub.view().0, &project)
            == ["desk".to_string(), "laptop".to_string()]
    });
    wait(
        "both links agreed on what a give across machines needs",
        || {
            let r = hub.state.hub.router();
            r.nodes_with(agora_protocol::handshake::TEAM_LEADER_GIVE_V1)
                .iter()
                .any(|n| n == "laptop")
                && r.nodes_with(agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1)
                    .iter()
                    .any(|n| n == "desk")
        },
    );
    // The leader's mesh, through the fake agent's relay (ADR-0158: only the agent's own tree speaks on its socket).
    let mut leader = adapter_relay(&node.mesh.socket_path(&AgentId::new(&lead)));
    mcp(
        &mut leader,
        1,
        "initialize",
        json!({"protocolVersion": "2025-03-26"}),
    );
    let mut id = 1;
    let mut tool = |name: &str, args: Value| -> Value {
        id += 1;
        mcp(
            &mut leader,
            id,
            "tools/call",
            json!({"name": name, "arguments": args}),
        )
    };
    let created = tool("task_create", json!({"title": "Give me to the desk"}));
    assert_ne!(created["isError"], true, "{created}");
    let created: Value =
        serde_json::from_str(created["content"][0]["text"].as_str().unwrap()).unwrap();
    let task = created["task_id"].as_str().unwrap().to_string();
    let task_key = format!("{project}/{task}");
    wait("the task is on the hub's board", || {
        hub.state.hub.view().0.tasks.contains_key(&task_key)
    });

    // The owner makes the agent on the laptop the leader, bound to its run, and grants it `give`.
    let run = node
        .supervisor
        .lock()
        .unwrap()
        .list()
        .into_iter()
        .find(|a| a.id.as_str() == lead)
        .and_then(|a| a.run_id)
        .expect("the leader's run");
    let mut window = hub.client(addr);
    let f = |stream_id, kind, payload| Frame {
        stream_id,
        kind,
        seq: None,
        payload,
    };
    hub.rt
        .block_on(window.send(&f(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        )))
        .unwrap();
    let mut sent = 0;
    // The owner's window: a command to the hub (`target` empty) or to a machine, answered; with none, it reads its stream until the
    // hub says a carried give waits for the owner's grant. Each such word seen is kept (ADR-0155 Amendment B, t-10723).
    let refusals = std::cell::RefCell::new(Vec::<v1::TeamGiveRefused>::new());
    let mut call = |target: &str, cmd: Option<Cmd>| -> Option<v1::CommandResponse> {
        let request = cmd.map(|cmd| {
            sent += 1;
            v1::CommandRequest {
                request_id: format!("leader-give-{sent}"),
                target_node: target.to_string(),
                command: Some(cmd),
                ..Default::default()
            }
        });
        hub.rt.block_on(async {
            if let Some(request) = &request {
                window
                    .send(&f(STREAM_COMMANDS, 0, request.encode_to_vec()))
                    .await
                    .unwrap();
            }
            loop {
                let frame = tokio::time::timeout(Duration::from_secs(20), window.recv())
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap();
                match (frame.stream_id, frame.kind, &request) {
                    (STREAM_COMMANDS, 1, Some(request)) => {
                        let r = v1::CommandResponse::decode(frame.payload.as_slice()).unwrap();
                        if r.request_id == request.request_id {
                            return Some(r);
                        }
                    }
                    (STREAM_EVENTS, kinds::POSITIONED_EVENT, _) => {
                        let body = v1::PositionedEvent::decode(frame.payload.as_slice())
                            .ok()
                            .and_then(|p| p.event)
                            .and_then(|e| e.body);
                        if let Some(v1::event::Body::TeamGiveRefused(r)) = body {
                            refusals.borrow_mut().push(r);
                            // Reading the stream only: the word it waited for came.
                            request.as_ref()?;
                        }
                    }
                    _ => {}
                }
            }
        })
    };
    let team_version = |r: &v1::CommandResponse| match &r.result {
        Some(v1::command_response::Result::Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::Team(t)),
        })) => t.team_version,
        other => panic!("{other:?}"),
    };
    let identity = v1::TeamAgentIdentity {
        node_id: "laptop".into(),
        agent_id: lead.clone(),
        first_run_id: run.to_vec(),
    };
    let named = call(
        "",
        Some(Cmd::TeamRoleSet(v1::TeamRoleSet {
            project_id: project.clone(),
            expected_team_version: 0,
            agent: Some(identity.clone()),
            expected_run_id: run.to_vec(),
            change: Some(v1::team_role_set::Change::Role(v1::TeamRole::Leader as i32)),
        })),
    )
    .unwrap();
    assert_eq!(team_version(&named), 1);
    let now = server::now_ms();
    let mut grant = v1::TeamGrant {
        project_id: project.clone(),
        leader: Some(identity),
        bound_run_id: run.to_vec(),
        team_version: 2,
        actions: vec!["give".into()],
        include_skip_permissions: false,
        issued_at_ms: now,
        expires_at_ms: now + agora_protocol::team_grant::DEFAULT_GRANT_MS,
        nonce: "0123456789abcdef0123456789abcdef".into(),
        signer_device_id: device.id.clone(),
        signature: Vec::new(),
    };
    grant.signature = device
        .sign(&agora_protocol::team_grant::message_of(&grant))
        .unwrap();
    let granted = call(
        "",
        Some(Cmd::TeamGrantSet(v1::TeamGrantSet {
            project_id: project.clone(),
            expected_team_version: 1,
            change: Some(v1::team_grant_set::Change::Grant(grant)),
        })),
    )
    .unwrap();
    assert_eq!(team_version(&granted), 2);

    // The laptop keeps the hub's statement with the grant and lists `task_give` to its leader.
    wait("the leader is offered task_give", || {
        id += 1;
        let list = mcp(&mut leader, id, "tools/list", json!({}));
        list["tools"]
            .as_array()
            .is_some_and(|t| t.iter().any(|t| t["name"] == "task_give"))
    });
    let mut give = |agent: &str| -> Value {
        id += 1;
        let r = mcp(
            &mut leader,
            id,
            "tools/call",
            json!({"name": "task_give", "arguments": {"task_id": task, "agent": agent}}),
        );
        let text: Value = serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap();
        text
    };
    // An agent the hub does not see running on the desk: the hub's own refusal, nothing carried.
    assert_eq!(
        give("desk/nobody")["error"]["code"],
        "mesh.recipient_unknown"
    );
    // One give a second per leader at the hub: the refusal above counted nothing, but retry a few times if the clock says otherwise.
    let mut give_paced = || {
        let mut given = give(&worker_key);
        for _ in 0..3 {
            if given["error"]["code"] != "mesh.rate_limited" {
                break;
            }
            std::thread::sleep(Duration::from_millis(1100));
            given = give(&worker_key);
        }
        given
    };
    // ADR-0155 Amendment B (t-10723): the desk gates typing and the owner has granted nothing there, so it refuses the carried give
    // for the owner's grant; the leader is told, and the owner's window gets the hub's word once, naming the task and the agent.
    let waiting = give_paced();
    assert_eq!(
        waiting["error"]["code"], "approval.grant_required",
        "{waiting}"
    );
    if refusals.borrow().is_empty() {
        call("", None);
    }
    assert_eq!(
        *refusals.borrow(),
        [v1::TeamGiveRefused {
            project_id: project.clone(),
            task_id: task.clone(),
            node_id: "desk".into(),
            agent_id: worker.clone(),
            code: "approval.grant_required".into(),
        }]
    );
    // The owner allows typing into that agent on the desk with a grant its device signs (what the window's Allow typing sends).
    let expires = agora_node::grants::now_ms() + 3_600_000;
    let (grant_id, scope, cmds) = (
        "g-give".to_string(),
        format!("agent:{worker}"),
        vec!["task.dispatch".to_string()],
    );
    let allowed = call(
        "desk",
        Some(Cmd::GrantCreate(v1::GrantCreate {
            signature: device
                .sign(&agora_node::grants::signed_message(
                    "desk", &grant_id, &scope, &cmds, expires,
                ))
                .unwrap(),
            grant_id,
            scope,
            commands: cmds,
            expires_at_ms: expires,
            signer_device_id: device.id.clone(),
        })),
    )
    .unwrap();
    assert!(
        matches!(allowed.result, Some(v1::command_response::Result::Ok(_))),
        "{allowed:?}"
    );
    // The leader gives again, and now the desk takes it.
    std::thread::sleep(Duration::from_millis(1100));
    let given = give_paced();
    assert_eq!(given["task_id"], task.as_str(), "{given}");
    assert_eq!(given["agent"], worker_key.as_str(), "{given}");
    wait("the desk's agent holds the task on the hub's board", || {
        hub.state
            .hub
            .view()
            .0
            .tasks
            .get(&task_key)
            .is_some_and(|t| t.owner == worker_key)
    });
    drop(uplinks);
    drop(desk);
    drop(node);
}

/// ADR-0156 slice 3 (t-3205 S12): a leader on one machine hands a task held on a second machine on to an agent of a third, at the
/// holder's checkpoint, through the hub, with real nodes on all three. The owner names the leader and grants it `move_on_quota` with a
/// device the hub knows and every machine trusts. The holder (desk) claims the task and records a checkpoint every checkout holds. The
/// leader's machine (laptop) lists `task_transfer` once it keeps the grant. The hub refuses an agent it does not see running before
/// anything is sent; the holder's machine, whose policy keeps leaders to their own machine, refuses the hub's probe itself, and the task
/// stays; the target's machine (far, `team.leader_give = other_machines`) checks the hand-on, looks for the checkpoint and claims the
/// task. The card's last hand-on names the leader and the owner it acted for, and the same call again is replayed.
#[test]
fn a_leader_hands_a_task_held_on_one_machine_on_to_an_agent_of_a_third_through_the_hub() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    use agora_node::control::Client;
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::frame::kinds;
    use agora_protocol::frame::{Frame, STREAM_COMMANDS, STREAM_EVENTS};
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    use prost::Message;
    use serde_json::{json, Value};
    let fake = fake_agent_bin::path_buf();
    let mut hub = hubside("laptop");
    // This hub writes shared teams, keeps checkpoints and carries leaders' hand-ons, as the real one does (`HUB_CAPABILITIES`).
    Arc::get_mut(&mut hub.state)
        .expect("not shared yet")
        .support
        .capabilities
        .extend([
            agora_protocol::handshake::TEAM_V1.to_string(),
            agora_protocol::handshake::TEAM_LEADER_GIVE_V1.to_string(),
            agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1.to_string(),
            agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1.to_string(),
            agora_protocol::handshake::TASK_CHECKPOINT_SHARED_V1.to_string(),
            agora_protocol::handshake::TASK_TRANSFER_TARGET_V1.to_string(),
            agora_protocol::handshake::BOARD_HISTORY_V1.to_string(),
        ]);
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("hand-on-e2e");
    let desk_dir = tmp("hand-on-e2e-desk");
    let far_dir = tmp("hand-on-e2e-far");
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let head = String::from_utf8(
        std::process::Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(&repo)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();
    let clone = |d: &Path| {
        let into = d.join("myproject");
        std::fs::create_dir_all(d).unwrap();
        git(
            d,
            &[
                "clone",
                "-q",
                repo.to_str().unwrap(),
                into.to_str().unwrap(),
            ],
        );
        into
    };
    let (desk_repo, far_repo) = (clone(&desk_dir), clone(&far_dir));
    // The owner's device: registered on the hub as the owner's, and trusted on every machine by hand (so as the owner's).
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    {
        let at = server::now_ms();
        let name = "Browser".to_string();
        let message =
            agora_hub::devices::register_message(&device.id, &name, &device.public_key(), at);
        agora_hub::devices::Devices::new(hub.state.hub.store())
            .register(
                "owner",
                &v1::DeviceRegister {
                    device_id: device.id.clone(),
                    name,
                    public_key: device.public_key(),
                    signed_at_ms: at,
                    signature: device.sign(&message).unwrap(),
                },
                at,
            )
            .unwrap();
    }
    let node_dirs = |d: &Path| {
        let (data, manifests) = (d.join("data"), d.join("manifests"));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&manifests).unwrap();
        agora_node::approvals::trust_device(
            &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
            &device.id,
            &device.public_key_hex(),
        )
        .unwrap();
        std::fs::write(
            manifests.join("acp-fake.toml"),
            format!(
                "kind = \"acp-fake\"\ndisplay_name = \"Fake ACP\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"acp-bridge\", \"--\", {:?}, \"--acp\", \"--relay-session\"]\n",
                env!("CARGO_BIN_EXE_agora"),
                fake.to_string_lossy()
            ),
        )
        .unwrap();
        (data, manifests)
    };
    let config = |name: &str, d: &Path, project: PathBuf| {
        let (data, manifests) = node_dirs(d);
        agora_node::daemon::NodeConfig {
            resume_all: false,
            node_id: name.into(),
            socket: d.join("c.sock"),
            data_dir: data,
            worktree_root: d.join("wt"),
            manifests_dir: protected_manifests(manifests),
            projects: vec![project],
            limits: Default::default(),
        }
    };
    let cfg = config("laptop", &dir, repo.clone());
    let desk_cfg = config("desk", &desk_dir, desk_repo);
    let far_cfg = config("far", &far_dir, far_repo);
    // Only the target's machine takes hand-ons from leaders of other machines; the holder's keeps the default (`same_machine`).
    std::fs::write(
        far_cfg.data_dir.join(agora_node::daemon::POLICY_FILE),
        "team.leader_give = other_machines\n",
    )
    .unwrap();
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let desk = agora_node::daemon::Node::start(&desk_cfg).unwrap();
    let far = agora_node::daemon::Node::start(&far_cfg).unwrap();
    let mut uplinks = Vec::new();
    for (n, c, name) in [
        (&node, &cfg, "laptop"),
        (&desk, &desk_cfg, "desk"),
        (&far, &far_cfg, "far"),
    ] {
        let out = MeshOut::new();
        n.mesh.set_remote(out.clone());
        let mut link = hub.link(addr);
        if name != "laptop" {
            (link.cert_pem, link.key_pem) = hub.enroll(name);
        }
        link.commands = Some(c.socket.clone());
        link.mesh_out = Some(out);
        link.mesh = Some(Arc::clone(&n.mesh));
        uplinks.push(spawn(Arc::clone(&n.events), link).unwrap());
    }
    let start = |socket: &Path| {
        let mut local = Client::connect(socket).unwrap();
        let started = local
            .call(Cmd::AgentStart(v1::AgentStart {
                kind: "acp-fake".into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap();
        let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
            panic!("not started");
        };
        s.agent_id
    };
    let lead = start(&cfg.socket);
    let holder = start(&desk_cfg.socket);
    let other = start(&desk_cfg.socket);
    let target = start(&far_cfg.socket);
    let (lead_key, holder_key, other_key, target_key) = (
        format!("laptop/{lead}"),
        format!("desk/{holder}"),
        format!("desk/{other}"),
        format!("far/{target}"),
    );
    wait("every agent reaches the hub with its project", || {
        let view = hub.state.hub.view().0;
        [&lead_key, &holder_key, &other_key, &target_key]
            .iter()
            .all(|k| {
                view.agents
                    .get(k.as_str())
                    .is_some_and(|a| !a.project_id.is_empty())
            })
    });
    let project = hub.state.hub.view().0.agents[&lead_key].project_id.clone();
    wait("the hub sees the project on the three machines", || {
        agora_hub::board::nodes_with(&hub.state.hub.view().0, &project)
            == ["desk".to_string(), "far".to_string(), "laptop".to_string()]
    });
    wait(
        "the machines agreed on what a leader's hand-on needs",
        || {
            let r = hub.state.hub.router();
            let with = |word: &str| r.nodes_with(word);
            with(agora_protocol::handshake::TEAM_LEADER_GIVE_V1)
                .iter()
                .any(|n| n == "laptop")
                && with(agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1)
                    .iter()
                    .any(|n| n == "far")
                && with(agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1)
                    .iter()
                    .any(|n| n == "desk")
        },
    );
    // Each agent's mesh, through the fake agent's relay (ADR-0158: only the agent's own tree speaks on its socket).
    let mesh_of = |n: &agora_node::daemon::Node, agent: &str| {
        let mut conn = adapter_relay(&n.mesh.socket_path(&AgentId::new(agent)));
        mcp(
            &mut conn,
            1,
            "initialize",
            json!({"protocolVersion": "2025-03-26"}),
        );
        conn
    };
    let mut leader = mesh_of(&node, &lead);
    let mut holding = mesh_of(&desk, &holder);
    let id = std::cell::Cell::new(1u64);
    let next = || {
        id.set(id.get() + 1);
        id.get()
    };
    let tool = |conn: &mut agora_platform::LocalStream, name: &str, args: Value| -> Value {
        let r = mcp(
            conn,
            next(),
            "tools/call",
            json!({"name": name, "arguments": args}),
        );
        serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    let created = tool(&mut leader, "task_create", json!({"title": "Hand me on"}));
    let task = created["task_id"].as_str().unwrap().to_string();
    let task_key = format!("{project}/{task}");
    wait("the task is on the hub's board", || {
        hub.state.hub.view().0.tasks.contains_key(&task_key)
    });
    // The holder on the desk claims it and records where the work stands: a commit every checkout of the project holds.
    let claimed = tool(&mut holding, "task_claim", json!({"task_id": task}));
    assert!(claimed.get("error").is_none(), "{claimed}");
    wait("the desk's agent holds the task", || {
        hub.state
            .hub
            .view()
            .0
            .tasks
            .get(&task_key)
            .is_some_and(|t| t.owner == holder_key)
    });
    let pointed = tool(
        &mut holding,
        "task_checkpoint",
        json!({"task_id": task, "summary": "Half done.", "commits": [head], "branch": "main"}),
    );
    // Answered once the hub's board stored it.
    assert!(pointed.get("error").is_none(), "{pointed}");

    // The owner makes the laptop's agent the leader, bound to its run, and grants it `move_on_quota`.
    let run = node
        .supervisor
        .lock()
        .unwrap()
        .list()
        .into_iter()
        .find(|a| a.id.as_str() == lead)
        .and_then(|a| a.run_id)
        .expect("the leader's run");
    let mut window = hub.client(addr);
    let f = |stream_id, kind, payload| Frame {
        stream_id,
        kind,
        seq: None,
        payload,
    };
    hub.rt
        .block_on(window.send(&f(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        )))
        .unwrap();
    let mut sent = 0;
    let mut call = |cmd: Cmd| -> v1::CommandResponse {
        sent += 1;
        let request = v1::CommandRequest {
            request_id: format!("hand-on-{sent}"),
            target_node: String::new(),
            command: Some(cmd),
            ..Default::default()
        };
        hub.rt.block_on(async {
            window
                .send(&f(STREAM_COMMANDS, 0, request.encode_to_vec()))
                .await
                .unwrap();
            loop {
                let frame = tokio::time::timeout(Duration::from_secs(20), window.recv())
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap();
                if (frame.stream_id, frame.kind) == (STREAM_COMMANDS, 1) {
                    let r = v1::CommandResponse::decode(frame.payload.as_slice()).unwrap();
                    if r.request_id == request.request_id {
                        return r;
                    }
                }
            }
        })
    };
    let team_version = |r: &v1::CommandResponse| match &r.result {
        Some(v1::command_response::Result::Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::Team(t)),
        })) => t.team_version,
        other => panic!("{other:?}"),
    };
    let identity = v1::TeamAgentIdentity {
        node_id: "laptop".into(),
        agent_id: lead.clone(),
        first_run_id: run.to_vec(),
    };
    let named = call(Cmd::TeamRoleSet(v1::TeamRoleSet {
        project_id: project.clone(),
        expected_team_version: 0,
        agent: Some(identity.clone()),
        expected_run_id: run.to_vec(),
        change: Some(v1::team_role_set::Change::Role(v1::TeamRole::Leader as i32)),
    }));
    assert_eq!(team_version(&named), 1);
    let now = server::now_ms();
    let mut grant = v1::TeamGrant {
        project_id: project.clone(),
        leader: Some(identity),
        bound_run_id: run.to_vec(),
        team_version: 2,
        actions: vec!["move_on_quota".into()],
        include_skip_permissions: false,
        issued_at_ms: now,
        expires_at_ms: now + agora_protocol::team_grant::DEFAULT_GRANT_MS,
        nonce: "0123456789abcdef0123456789abcdef".into(),
        signer_device_id: device.id.clone(),
        signature: Vec::new(),
    };
    grant.signature = device
        .sign(&agora_protocol::team_grant::message_of(&grant))
        .unwrap();
    let granted = call(Cmd::TeamGrantSet(v1::TeamGrantSet {
        project_id: project.clone(),
        expected_team_version: 1,
        change: Some(v1::team_grant_set::Change::Grant(grant)),
    }));
    assert_eq!(team_version(&granted), 2);

    // The laptop keeps the hub's statement with the grant and lists `task_transfer` to its leader.
    wait("the leader is offered task_transfer", || {
        let list = mcp(&mut leader, next(), "tools/list", json!({}));
        list["tools"]
            .as_array()
            .is_some_and(|t| t.iter().any(|t| t["name"] == "task_transfer"))
    });
    let mut hand_on = |args: Value| tool(&mut leader, "task_transfer", args);
    // An agent the hub does not see running: the hub's own refusal, before the rates and with nothing sent.
    let unknown = hand_on(json!({"task_id": task, "to": "far/nobody"}));
    assert_eq!(
        unknown["error"]["code"], "mesh.recipient_unknown",
        "{unknown}"
    );
    // Another agent of the holder's machine, whose policy takes no leader of another machine: that machine refuses the hub's probe
    // itself, before it looks in its checkout, and nothing moves.
    let refused = hand_on(json!({"task_id": task, "to": other_key}));
    assert_eq!(refused["error"]["code"], "team.grant_refused", "{refused}");
    assert_eq!(refused["error"]["params"]["reason"], "policy", "{refused}");
    assert_eq!(hub.state.hub.view().0.tasks[&task_key].owner, holder_key);
    // The agent on the far machine: probed, dispatched and claimed there (one hand-on a second per leader at the hub).
    std::thread::sleep(Duration::from_millis(1100));
    let moved = hand_on(json!({"task_id": task, "to": target_key}));
    assert!(moved.get("error").is_none(), "{moved}");
    assert_eq!(moved["replayed"], false, "{moved}");
    assert_eq!(moved["to"], target_key.as_str(), "{moved}");
    // The checkpoint it moved at: the holder's, at the claim it replaced.
    assert_eq!(
        (
            &moved["checkpoint"]["holder_agent_id"],
            &moved["checkpoint"]["claim_revision"]
        ),
        (&json!(holder_key), &moved["from_claim_revision"]),
        "{moved}"
    );
    wait("the far machine's agent holds the task", || {
        hub.state
            .hub
            .view()
            .0
            .tasks
            .get(&task_key)
            .is_some_and(|t| t.owner == target_key)
    });
    // The hub's line names the leader and the owner it acted for, from the holder to the target, as the owner's window reads it.
    let read = call(Cmd::TaskRead(v1::TaskRead {
        project_id: project.clone(),
        task_id: task.clone(),
    }));
    let Some(v1::command_response::Result::Ok(v1::CommandOk {
        result: Some(v1::command_ok::Result::TaskRead(read)),
    })) = read.result
    else {
        panic!("{read:?}")
    };
    let line = read
        .history
        .iter()
        .rev()
        .find(|e| e.kind() == v1::TaskHistoryKind::Transferred)
        .expect("the hand-on's line");
    assert_eq!(
        (
            line.text.as_str(),
            line.actor_user_id.as_str(),
            line.actor_agent_id.as_str(),
            line.assignee_agent_id.as_str()
        ),
        (
            format!("leader:{lead_key}").as_str(),
            "owner",
            holder_key.as_str(),
            target_key.as_str()
        )
    );
    // The same hand-on again, by its id and the claim it moved from: its first result, replayed.
    std::thread::sleep(Duration::from_millis(1100));
    let again = hand_on(json!({
        "task_id": task,
        "to": target_key,
        "transfer_id": moved["transfer_id"],
        "claim_revision": moved["from_claim_revision"],
    }));
    assert_eq!(again["replayed"], true, "{again}");
    assert_eq!(again["claim_revision"], moved["claim_revision"], "{again}");
    assert_eq!(hub.state.hub.view().0.tasks[&task_key].owner, target_key);
    drop(uplinks);
    drop(far);
    drop(desk);
    drop(node);
}

/// t-4725 (roadmap M8.10): ADR-0155's acceptance flow ("Acceptance flow (one vertical test, fake agents, two machines)") as one test,
/// with real nodes on two machines, a hub and fake agents. B starts on the desk and is given the developer role: the window composes
/// "Start from preset" from those two calls (an ordinary start, then the role set), so the test drives the same two. A on the laptop is chosen leader with the owner's signed grant, C is the reviewer.
/// A gives T to B across machines (the desk takes leaders' gives from other machines); a give to an agent of another project is
/// refused. B completes T; A gives the review R to B, which is refused as its author, and then to C; the owner accepts T. A gives U to
/// B while B is in a turn, so U waits; the owner chooses D, and the desk drops U, which is open again; A's next give answers
/// `team.not_leader`. The hub records the leader change as the reason U returned to open (ADR-0155 Amendment A).
#[test]
fn adr_0155_acceptance_flow_runs_across_two_machines() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    use agora_node::control::Client;
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::frame::kinds;
    use agora_protocol::frame::{Frame, STREAM_COMMANDS, STREAM_EVENTS};
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    use prost::Message;
    use serde_json::{json, Value};
    let fake = fake_agent_bin::path_buf();
    let mut hub = hubside("laptop");
    Arc::get_mut(&mut hub.state)
        .expect("not shared yet")
        .support
        .capabilities
        .extend([
            agora_protocol::handshake::TEAM_V1.to_string(),
            agora_protocol::handshake::TEAM_LEADER_GIVE_V1.to_string(),
            agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1.to_string(),
            agora_protocol::handshake::BOARD_HISTORY_V1.to_string(),
        ]);
    let addr = hub.listen("127.0.0.1:0");
    let dir = tmp("team-accept");
    let desk_dir = tmp("team-accept-desk");
    let repo = dir.join("myproject");
    let other = dir.join("otherproject");
    for r in [&repo, &other] {
        std::fs::create_dir_all(r).unwrap();
        git(r, &["init", "-q", "-b", "main"]);
        std::fs::write(r.join("a.txt"), r.to_string_lossy().as_bytes()).unwrap();
        git(r, &["add", "."]);
        git(r, &["commit", "-q", "-m", "init"]);
    }
    let desk_repo = desk_dir.join("myproject");
    std::fs::create_dir_all(&*desk_dir).unwrap();
    git(
        &desk_dir,
        &[
            "clone",
            "-q",
            repo.to_str().unwrap(),
            desk_repo.to_str().unwrap(),
        ],
    );
    // The owner's device, registered on the hub and trusted on both machines; the desk takes gives from leaders of other machines.
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    {
        let at = server::now_ms();
        let name = "Browser".to_string();
        let message =
            agora_hub::devices::register_message(&device.id, &name, &device.public_key(), at);
        agora_hub::devices::Devices::new(hub.state.hub.store())
            .register(
                "owner",
                &v1::DeviceRegister {
                    device_id: device.id.clone(),
                    name,
                    public_key: device.public_key(),
                    signed_at_ms: at,
                    signature: device.sign(&message).unwrap(),
                },
                at,
            )
            .unwrap();
    }
    let node_dirs = |d: &Path| {
        let (data, manifests) = (d.join("data"), d.join("manifests"));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&manifests).unwrap();
        agora_node::approvals::trust_device(
            &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
            &device.id,
            &device.public_key_hex(),
        )
        .unwrap();
        std::fs::write(
            manifests.join("acp-fake.toml"),
            format!(
                "kind = \"acp-fake\"\ndisplay_name = \"Fake ACP\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"acp-bridge\", \"--\", {:?}, \"--acp\", \"--relay-session\"]\n",
                env!("CARGO_BIN_EXE_agora"),
                fake.to_string_lossy()
            ),
        )
        .unwrap();
        (data, manifests)
    };
    let (data, manifests) = node_dirs(&dir);
    let (desk_data, desk_manifests) = node_dirs(&desk_dir);
    std::fs::write(
        desk_data.join(agora_node::daemon::POLICY_FILE),
        "team.leader_give = other_machines\n",
    )
    .unwrap();
    let cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: data,
        worktree_root: dir.join("wt"),
        manifests_dir: protected_manifests(manifests),
        projects: vec![repo, other],
        limits: Default::default(),
    };
    let desk_cfg = agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "desk".into(),
        socket: desk_dir.join("c.sock"),
        data_dir: desk_data,
        worktree_root: desk_dir.join("wt"),
        manifests_dir: protected_manifests(desk_manifests),
        projects: vec![desk_repo],
        limits: Default::default(),
    };
    let node = agora_node::daemon::Node::start(&cfg).unwrap();
    let desk = agora_node::daemon::Node::start(&desk_cfg).unwrap();
    let mut uplinks = Vec::new();
    for (n, c, name) in [(&node, &cfg, "laptop"), (&desk, &desk_cfg, "desk")] {
        let out = MeshOut::new();
        n.mesh.set_remote(out.clone());
        let mut link = hub.link(addr);
        if name == "desk" {
            (link.cert_pem, link.key_pem) = hub.enroll("desk");
        }
        link.commands = Some(c.socket.clone());
        link.mesh_out = Some(out);
        link.mesh = Some(Arc::clone(&n.mesh));
        uplinks.push(spawn(Arc::clone(&n.events), link).unwrap());
    }
    let start = |socket: &Path, project: &str| {
        let mut local = Client::connect(socket).unwrap();
        let started = local
            .call(Cmd::AgentStart(v1::AgentStart {
                kind: "acp-fake".into(),
                project_id: project.into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap();
        let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
            panic!("not started");
        };
        s.agent_id
    };
    // Each agent's first run, as its node's ledger has it: the identity a role is keyed on.
    let run_of = |n: &agora_node::daemon::Node, agent: &str| {
        n.supervisor
            .lock()
            .unwrap()
            .list()
            .into_iter()
            .find(|a| a.id.as_str() == agent)
            .and_then(|a| a.run_id)
            .expect("the agent's run")
            .to_vec()
    };
    let a = start(&cfg.socket, "myproject");
    let c = start(&cfg.socket, "myproject");
    let d = start(&cfg.socket, "myproject");
    let e = start(&cfg.socket, "otherproject");
    // Step 1: B starts on the desk (the preset's start).
    let b = start(&desk_cfg.socket, "");
    let key = |n: &str, id: &str| format!("{n}/{id}");
    let (a_key, b_key, c_key, d_key, e_key) = (
        key("laptop", &a),
        key("desk", &b),
        key("laptop", &c),
        key("laptop", &d),
        key("laptop", &e),
    );
    wait("every agent reaches the hub with its project", || {
        let view = hub.state.hub.view().0;
        [&a_key, &b_key, &c_key, &d_key, &e_key].iter().all(|k| {
            view.agents
                .get(k.as_str())
                .is_some_and(|x| !x.project_id.is_empty())
        })
    });
    let view = hub.state.hub.view().0;
    let project = view.agents[&a_key].project_id.clone();
    for k in [&b_key, &c_key, &d_key] {
        assert_eq!(view.agents[k].project_id, project, "{k} is in the project");
    }
    assert_ne!(view.agents[&e_key].project_id, project, "E is in another");
    wait("the hub sees the project on both machines", || {
        agora_hub::board::nodes_with(&hub.state.hub.view().0, &project)
            == ["desk".to_string(), "laptop".to_string()]
    });
    wait(
        "both machines check a leader's give the hub carries",
        || {
            let r = hub.state.hub.router();
            let target = r.nodes_with(agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1);
            r.nodes_with(agora_protocol::handshake::TEAM_LEADER_GIVE_V1)
                .iter()
                .any(|n| n == "laptop")
                && ["laptop", "desk"]
                    .iter()
                    .all(|n| target.iter().any(|t| t == n))
        },
    );
    // Review is on for the shared board: a completed task waits for the owner.
    hub.state.hub.store().enable_task_review(&project).unwrap();
    wait("shared-board Review is enabled", || {
        let (view, pos) = hub.state.hub.view();
        server::snapshot_of(&view, pos)
            .review_enabled_project_ids
            .contains(&project)
    });

    // Each agent's mesh, through the fake agent's relay (ADR-0158). One reader per connection, and each answer matched by its id: the
    // server also sends notices (the tool list changed once a role is set), which a read of the next line would take for the answer.
    struct Mesh {
        conn: agora_platform::LocalStream,
        reader: std::io::BufReader<agora_platform::LocalStream>,
        id: u64,
    }
    impl Mesh {
        fn call(&mut self, method: &str, params: Value) -> Value {
            use std::io::{BufRead, Write};
            self.id += 1;
            let line = json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params});
            writeln!(self.conn, "{line}").unwrap();
            loop {
                let mut out = String::new();
                assert_ne!(
                    self.reader.read_line(&mut out).unwrap(),
                    0,
                    "the mesh closed"
                );
                let v: Value = serde_json::from_str(&out).unwrap();
                if v["id"] == self.id {
                    return if v["result"].is_null() {
                        v
                    } else {
                        v["result"].clone()
                    };
                }
            }
        }
        /// A tool's answer: its text, parsed.
        fn tool(&mut self, name: &str, args: Value) -> Value {
            let r = self.call("tools/call", json!({"name": name, "arguments": args}));
            serde_json::from_str(r["content"][0]["text"].as_str().unwrap_or("null")).unwrap_or(r)
        }
    }
    let open = |n: &agora_node::daemon::Node, agent: &str| {
        let conn = adapter_relay(&n.mesh.socket_path(&AgentId::new(agent)));
        let reader = std::io::BufReader::new(conn.try_clone().unwrap());
        let mut m = Mesh {
            conn,
            reader,
            id: 0,
        };
        m.call("initialize", json!({"protocolVersion": "2025-03-26"}));
        m
    };
    let mut ma = open(&node, &a);
    let mut mb = open(&desk, &b);
    let mut mc = open(&node, &c);

    // The project's board is the hub's once a task of it is there: A creates T now, so every team change below is the hub's to write
    // (before, each machine would write a team of its own on its own board).
    let made = ma.tool("task_create", json!({"title": "T: the work"}));
    let t = made["task_id"]
        .as_str()
        .unwrap_or_else(|| panic!("{made}"))
        .to_string();
    wait("T is on the hub's board", || {
        hub.state
            .hub
            .view()
            .0
            .tasks
            .contains_key(&format!("{project}/{t}"))
    });

    // The owner's window, and its commands.
    let mut window = hub.client(addr);
    let f = |stream_id, kind, payload| Frame {
        stream_id,
        kind,
        seq: None,
        payload,
    };
    hub.rt
        .block_on(window.send(&f(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        )))
        .unwrap();
    let mut sent = 0;
    let mut call = |cmd: Cmd| -> v1::CommandResponse {
        sent += 1;
        let request = v1::CommandRequest {
            request_id: format!("team-accept-{sent}"),
            target_node: String::new(),
            command: Some(cmd),
            ..Default::default()
        };
        hub.rt.block_on(async {
            window
                .send(&f(STREAM_COMMANDS, 0, request.encode_to_vec()))
                .await
                .unwrap();
            loop {
                let frame = tokio::time::timeout(Duration::from_secs(20), window.recv())
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap();
                if (frame.stream_id, frame.kind) == (STREAM_COMMANDS, 1) {
                    let r = v1::CommandResponse::decode(frame.payload.as_slice()).unwrap();
                    if r.request_id == request.request_id {
                        return r;
                    }
                }
            }
        })
    };
    let mut version = 0u64;
    let role_set = |call: &mut dyn FnMut(Cmd) -> v1::CommandResponse,
                    version: &mut u64,
                    node: &str,
                    agent: &str,
                    run: Vec<u8>,
                    role: v1::TeamRole| {
        let r = call(Cmd::TeamRoleSet(v1::TeamRoleSet {
            project_id: project.clone(),
            expected_team_version: *version,
            agent: Some(v1::TeamAgentIdentity {
                node_id: node.into(),
                agent_id: agent.into(),
                first_run_id: run.clone(),
            }),
            expected_run_id: run,
            change: Some(v1::team_role_set::Change::Role(role as i32)),
        }));
        match &r.result {
            Some(v1::command_response::Result::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::Team(t)),
            })) => {
                assert_eq!(t.team_version, *version + 1, "{r:?}");
                *version = t.team_version;
            }
            other => panic!("{agent} {role:?}: {other:?}"),
        }
    };
    let notices = |conn: &mut Mesh| {
        conn.tool("inbox", json!({}))
            .as_array()
            .map(|l| {
                l.iter()
                    .filter(|x| x["kind"] == "team")
                    .map(|x| x["body"].as_str().unwrap_or("").to_string())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };

    // Step 1, the role: the owner gives B the developer role; B gets the fixed notice, never the role's text, and reads its role.
    let (b_run, a_run, c_run, d_run) = (
        run_of(&desk, &b),
        run_of(&node, &a),
        run_of(&node, &c),
        run_of(&node, &d),
    );
    role_set(
        &mut call,
        &mut version,
        "desk",
        &b,
        b_run,
        v1::TeamRole::Developer,
    );
    wait("B gets the role notice", || !notices(&mut mb).is_empty());
    assert_eq!(
        notices(&mut mb)[0],
        "Your role in this project changed. Call team_role."
    );
    // The notice may come before the desk keeps the hub's statement: B reads its role once it has.
    let mut role_of_b;
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        // As a client does on the server's "tools changed" notice: list them again, then call the new one.
        mb.call("tools/list", json!({}));
        role_of_b = mb.tool("team_role", json!({}));
        if role_of_b["role"] == "developer" {
            break;
        }
        assert!(
            Instant::now() < end,
            "B never read its role: {}",
            mb.call("tools/call", json!({"name": "team_role", "arguments": {}}))
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(role_of_b["instructions_author"], "agora", "{role_of_b}");

    // Step 2: A is chosen leader, bound to its run, with the owner's signed grant to give; C is the reviewer.
    role_set(
        &mut call,
        &mut version,
        "laptop",
        &c,
        c_run,
        v1::TeamRole::Reviewer,
    );
    role_set(
        &mut call,
        &mut version,
        "laptop",
        &a,
        a_run.clone(),
        v1::TeamRole::Leader,
    );
    let now = server::now_ms();
    let mut grant = v1::TeamGrant {
        project_id: project.clone(),
        leader: Some(v1::TeamAgentIdentity {
            node_id: "laptop".into(),
            agent_id: a.clone(),
            first_run_id: a_run.clone(),
        }),
        bound_run_id: a_run,
        team_version: version + 1,
        actions: vec!["give".into()],
        include_skip_permissions: false,
        issued_at_ms: now,
        expires_at_ms: now + agora_protocol::team_grant::DEFAULT_GRANT_MS,
        nonce: "0123456789abcdef0123456789abcdef".into(),
        signer_device_id: device.id.clone(),
        signature: Vec::new(),
    };
    grant.signature = device
        .sign(&agora_protocol::team_grant::message_of(&grant))
        .unwrap();
    let granted = call(Cmd::TeamGrantSet(v1::TeamGrantSet {
        project_id: project.clone(),
        expected_team_version: version,
        change: Some(v1::team_grant_set::Change::Grant(grant)),
    }));
    match &granted.result {
        Some(v1::command_response::Result::Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::Team(t)),
        })) => version = t.team_version,
        other => panic!("{other:?}"),
    }
    // A's team_status shows it as the leader with a live binding, once its machine kept the statement.
    let mut status = Value::Null;
    wait("A's team_status names it the bound leader", || {
        ma.call("tools/list", json!({}));
        status = ma.tool("team_status", json!({}));
        status["leader"]["agent"] == a.as_str() && status["leader"]["bound"] == true
    });
    wait("A is offered task_give at the grant's version", || {
        let list = ma.call("tools/list", json!({}));
        list["tools"]
            .as_array()
            .is_some_and(|t| t.iter().any(|t| t["name"] == "task_give"))
    });

    // A give, retried past the leader's one-a-second rate (a refused give spends it too) and past the moment the target's machine has
    // not yet kept the newest statement.
    let give = |ma: &mut Mesh, task: &str, agent: &str| {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let r = ma.tool("task_give", json!({"task_id": task, "agent": agent}));
            let code = r["error"]["code"].as_str().unwrap_or("");
            let version_lag =
                code == "team.grant_refused" && r["error"]["params"]["reason"] == "version";
            if (code != "mesh.rate_limited" && !version_lag) || Instant::now() > end {
                return r;
            }
            std::thread::sleep(Duration::from_millis(1100));
        }
    };
    let create = |ma: &mut Mesh, args: Value| {
        let r = ma.tool("task_create", args);
        r["task_id"]
            .as_str()
            .unwrap_or_else(|| panic!("{r}"))
            .to_string()
    };
    let on_hub = |task: &str| format!("{project}/{task}");
    let task_view = |task: &str| hub.state.hub.view().0.tasks.get(&on_hub(task)).cloned();

    // Step 3: A creates T and gives it to B on the other machine; a give to an agent of another project is refused.
    let to_other = give(&mut ma, &t, &e_key);
    assert_eq!(
        to_other["error"]["code"], "mesh.recipient_unknown",
        "{to_other}"
    );
    let given = give(&mut ma, &t, &b_key);
    assert_eq!(given["task_id"], t.as_str(), "{given}");
    assert_eq!(given["agent"], b_key.as_str(), "{given}");
    wait("B holds T on the hub's board", || {
        task_view(&t).is_some_and(|x| x.owner == b_key)
    });

    // Step 4: B completes T (it waits for the owner in Review); A creates the review R. Giving R to B is refused as its author and R
    // stays open; C takes it and reports; the owner accepts T.
    let done = mb.tool(
        "task_complete",
        json!({"task_id": t, "summary": "T is done", "refs": []}),
    );
    assert!(done["error"].is_null(), "{done}");
    let r = create(&mut ma, json!({"title": "R: review T", "reviews": t}));
    wait("R is on the hub's board", || task_view(&r).is_some());
    let to_author = give(&mut ma, &r, &b_key);
    assert_eq!(
        to_author["error"]["code"], "task.reviewer_is_author",
        "{to_author}"
    );
    assert!(
        task_view(&r).is_some_and(|x| x.owner.is_empty() && !x.done),
        "R stays open"
    );
    let to_reviewer = give(&mut ma, &r, &c_key);
    assert_eq!(to_reviewer["agent"], c_key.as_str(), "{to_reviewer}");
    wait("C holds R", || {
        task_view(&r).is_some_and(|x| x.owner == c_key)
    });
    let reported = mc.tool(
        "task_complete",
        json!({"task_id": r, "summary": "T looks right", "refs": []}),
    );
    assert!(reported["error"].is_null(), "{reported}");
    let accepted = call(Cmd::TaskReviewDecide(v1::TaskReviewDecide {
        project_id: project.clone(),
        task_id: t.clone(),
        report_revision: 1,
        decision: v1::TaskReviewDecision::Accept as i32,
        return_note: String::new(),
    }));
    assert!(
        matches!(accepted.result, Some(v1::command_response::Result::Ok(_))),
        "{accepted:?}"
    );
    wait("T is accepted", || task_view(&t).is_some_and(|x| x.done));
    let history = |call: &mut dyn FnMut(Cmd) -> v1::CommandResponse, task: &str| {
        let read = call(Cmd::TaskRead(v1::TaskRead {
            project_id: project.clone(),
            task_id: task.into(),
        }));
        let Some(v1::command_response::Result::Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::TaskRead(read)),
        })) = read.result
        else {
            panic!("{read:?}")
        };
        read.history
    };
    let t_history = history(&mut call, &t);
    let r_history = history(&mut call, &r);
    // t-6239: a leader's give is claimed under its dispatch reference, so T's history has the hub's Dispatched line naming the leader
    // A for the owner, with B as the assignee (as the owner's own give has), not a Claimed line by B.
    assert!(
        t_history
            .iter()
            .any(|h| h.kind() == v1::TaskHistoryKind::Dispatched
                && h.assignee_agent_id == b_key
                && h.actor_user_id == "owner"
                && h.text == format!("leader:{a_key}")),
        "{t_history:?}"
    );
    assert!(
        t_history
            .iter()
            .any(|h| h.kind() == v1::TaskHistoryKind::Accepted),
        "{t_history:?}"
    );

    // Step 5: B is in a turn, so A's give of U waits in B's queue; the owner chooses D while A still runs. The desk drops U, which is
    // open again with a failed-dispatch line; A's next give answers `team.not_leader`; T and R keep their history.
    let u = create(&mut ma, json!({"title": "U: queued work"}));
    wait("U is on the hub's board", || task_view(&u).is_some());
    let mut desk_local = Client::connect(&desk_cfg.socket).unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        match desk_local.call(Cmd::AgentPrompt(v1::AgentPrompt {
            attachment_ids: Vec::new(),
            agent_id: b.clone(),
            text: "slow".into(),
        })) {
            Ok(Ok(_)) => break,
            other => {
                assert!(Instant::now() < end, "B never took a prompt: {other:?}");
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    wait("B works in its turn", || {
        hub.state.hub.view().0.agents[&b_key].state == v1::AgentState::Working
    });
    let queued = give(&mut ma, &u, &b_key);
    assert_eq!(queued["queued"], true, "U waits behind B's turn: {queued}");
    wait("B holds U on the hub's board", || {
        task_view(&u).is_some_and(|x| x.owner == b_key)
    });
    assert!(
        node.supervisor
            .lock()
            .unwrap()
            .list()
            .iter()
            .any(|x| x.id.as_str() == a && x.running),
        "A still runs: the leader change, not its end, drops U"
    );
    role_set(
        &mut call,
        &mut version,
        "laptop",
        &d,
        d_run,
        v1::TeamRole::Leader,
    );
    let end = Instant::now() + Duration::from_secs(20);
    while !task_view(&u).is_some_and(|x| x.owner.is_empty() && !x.done) {
        if Instant::now() > end {
            panic!(
                "U not open again: {:?} {:?}",
                task_view(&u).map(|x| x.owner.clone()),
                history(&mut call, &u)
            );
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let u_history = history(&mut call, &u);
    assert!(
        u_history
            .iter()
            .any(|h| h.kind() == v1::TaskHistoryKind::DispatchFailed
                && h.reason() == v1::DispatchFailureReason::LeaderChanged),
        "{u_history:?}"
    );
    // A is no longer offered task_give; its next give is refused as the former leader's (the node's own check, for a target of its
    // machine), and one naming another machine's agent is refused too and gives nothing.
    wait("A is no longer offered task_give", || {
        let list = ma.call("tools/list", json!({}));
        !list["tools"]
            .as_array()
            .is_some_and(|ts| ts.iter().any(|t| t["name"] == "task_give"))
    });
    let after = give(&mut ma, &u, &c);
    assert_eq!(after["error"]["code"], "team.not_leader", "{after}");
    let across = give(&mut ma, &u, &b_key);
    assert!(across["error"]["code"].is_string(), "{across}");
    assert!(
        task_view(&u).is_some_and(|x| x.owner.is_empty() && !x.done),
        "U stays open"
    );
    assert_eq!(history(&mut call, &t), t_history, "T keeps its history");
    assert_eq!(
        history(&mut call, &r)[..r_history.len()],
        r_history[..],
        "R keeps its history"
    );
    let _ = desk_local.call(Cmd::AgentCancelTurn(v1::AgentCancelTurn {
        agent_id: b.clone(),
        drop_queue: true,
    }));
    drop((ma, mb, mc));
    drop(uplinks);
    drop(desk);
    drop(node);
}

/// ADR-0170 (t-5861 step 5), end to end through a real hub: the owner's window signs a start grant for beta's project and the hub relays
/// it (`StartGrantSet`); an agent on alpha then starts an agent on beta with no card (the hub names the asker's project, beta's grant
/// decides); a folder the grant does not cover and a full machine are refused with the grant's codes, never a card; a grant that lets
/// agents skip permissions is still refused by beta's own `forbid` policy; and "Stop the agents started by agents" stops what it started.
#[test]
fn an_agent_starts_agents_on_another_machine_under_the_owners_start_grant() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    use agora_node::uplink_client::MeshOut;
    use agora_protocol::frame::kinds;
    use agora_protocol::frame::{Frame, STREAM_COMMANDS, STREAM_EVENTS};
    use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
    use prost::Message;
    use serde_json::json;
    const MARKER: &str = "5a1d0b6e-0f1c-4b0e-9d63-8a0c6e1f2b71";
    let fake = fake_agent_bin::path_buf();
    let mut hub = hubside("alpha");
    Arc::get_mut(&mut hub.state)
        .expect("not shared yet")
        .support
        .capabilities
        .push(agora_protocol::handshake::AGENT_START_GRANT_V1.to_string());
    let addr = hub.listen("127.0.0.1:0");
    let (device, _) = agora_tui::device::Device::generate().unwrap();
    let start = |name: &str, cert: String, key: String| {
        let dir = tmp(&format!("grant-{name}"));
        let manifests = dir.join("manifests");
        std::fs::create_dir_all(&manifests).unwrap();
        for sub in ["work", "other"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
            std::fs::write(
                dir.join(sub).join(".agent-project.json"),
                json!({"project_id": MARKER}).to_string(),
            )
            .unwrap();
        }
        let launch = serde_json::to_string(&vec![
            fake.to_string_lossy().into_owned(),
            "--probe-directory".into(),
            dir.join("probe-{pid}.json").to_string_lossy().into_owned(),
            "--relay".into(),
        ])
        .unwrap();
        std::fs::write(
            manifests.join("probe.toml"),
            format!("kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 3\n[process]\nlaunch = {launch}\n[[launch.option]]\nid = \"skip-permissions\"\nlabel = \"option-skip-permissions\"\nargs = [\"--fake-skip-permissions\"]\nskips_permissions = true\n[mcp]\nmethod = \"cli_flag\"\npath = \".mcp.json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\n"),
        )
        .unwrap();
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        agora_node::approvals::trust_device(
            &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
            &device.id,
            &device.public_key_hex(),
        )
        .unwrap();
        // The owner's own device on both machines: a start grant is the owner's.
        std::fs::write(
            data.join(agora_node::device_trust::OWNERS_FILE),
            format!("{} {}\n", device.id, device.public_key_hex()),
        )
        .unwrap();
        let cfg = agora_node::daemon::NodeConfig {
            resume_all: false,
            node_id: name.into(),
            socket: dir.join("c.sock"),
            data_dir: data,
            worktree_root: dir.join("wt"),
            manifests_dir: protected_manifests(manifests),
            projects: vec![],
            limits: Default::default(),
        };
        let node = agora_node::daemon::Node::start(&cfg).unwrap();
        let out = MeshOut::new();
        node.mesh.set_remote(out.clone());
        node.spawner.set_link(out.clone());
        let mut link = hub.link(addr);
        (link.cert_pem, link.key_pem) = (cert, key);
        link.commands = Some(cfg.socket.clone());
        link.mesh_out = Some(out);
        link.mesh = Some(Arc::clone(&node.mesh));
        link.spawner = Some(Arc::clone(&node.spawner));
        let up = spawn(Arc::clone(&node.events), link).unwrap();
        (dir, node, up, cfg.socket)
    };
    let (ca, cb) = (hub.enroll("alpha"), hub.enroll("beta"));
    let (alpha_dir, alpha, _ua, alpha_sock) = start("alpha", ca.0, ca.1);
    let (beta_dir, beta, _ub, beta_sock) = start("beta", cb.0, cb.1);
    wait(
        "both machines to agree on remote starts and start grants",
        || {
            let r = hub.state.hub.router();
            let spawn = r.nodes_with(agora_protocol::handshake::MESH_SPAWN_REMOTE);
            let grants = r.nodes_with(agora_protocol::handshake::AGENT_START_GRANT_V1);
            ["alpha", "beta"]
                .iter()
                .all(|n| spawn.iter().any(|x| x == n) && grants.iter().any(|x| x == n))
        },
    );
    // The project on each machine, as each names it.
    let inspect = |sock: &Path, folder: &Path| {
        let mut c = agora_node::control::Client::connect(sock).unwrap();
        let path = agora_platform::canonicalize_plain(folder).unwrap();
        match c
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: path.to_string_lossy().into_owned(),
                create_project_id: false,
                authorization: None,
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::DirectoryInfo(i)) => i,
            other => panic!("{other:?}"),
        }
    };
    let alpha_work = inspect(&alpha_sock, &alpha_dir.join("work"));
    let beta_work = inspect(&beta_sock, &beta_dir.join("work"));
    let beta_other = inspect(&beta_sock, &beta_dir.join("other"));
    // The asker on alpha.
    let mut c = agora_node::control::Client::connect(&alpha_sock).unwrap();
    let asker = match c
        .call(Cmd::AgentLaunch(v1::AgentLaunch {
            path: alpha_work.path.clone(),
            project_id: alpha_work.project_id.clone(),
            kind: "probe".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    {
        Some(Ok_::AgentLaunch(r)) => r.agent_id,
        other => panic!("{other:?}"),
    };
    let sock = alpha
        .mesh
        .socket_path(&agora_core::AgentId::new(asker.clone()));
    wait("the asker's mesh socket and hub run identity", || {
        agora_platform::local_connect(&sock).is_ok()
            && hub
                .state
                .hub
                .view()
                .0
                .agents
                .get(&format!("alpha/{asker}"))
                .is_some_and(|agent| agent.running)
    });

    // The owner's window: it signs the grant with its device, and the hub relays it to beta.
    let mut window = hub.client(addr);
    let f = |stream_id, kind, payload| Frame {
        stream_id,
        kind,
        seq: None,
        payload,
    };
    hub.rt
        .block_on(window.send(&f(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        )))
        .unwrap();
    let mut sent = 0;
    let mut call = |target: &str, cmd: Cmd| -> v1::CommandResponse {
        sent += 1;
        let request = v1::CommandRequest {
            request_id: format!("grant-{sent}"),
            target_node: target.into(),
            command: Some(cmd),
            ..Default::default()
        };
        hub.rt.block_on(async {
            window
                .send(&f(STREAM_COMMANDS, 0, request.encode_to_vec()))
                .await
                .unwrap();
            loop {
                let frame = tokio::time::timeout(Duration::from_secs(20), window.recv())
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap();
                if (frame.stream_id, frame.kind) == (STREAM_COMMANDS, 1) {
                    let r = v1::CommandResponse::decode(frame.payload.as_slice()).unwrap();
                    if r.request_id == request.request_id {
                        return r;
                    }
                }
            }
        })
    };
    let grant_id = |n: u8| {
        format!(
            "{:032x}",
            u128::from(n) << 64 | u128::from(server::now_ms())
        )
    };
    let signed = |id: String, max_running: u32, skip: bool| {
        let now = server::now_ms();
        let mut g = v1::StartGrant {
            node_id: "beta".into(),
            project_id: beta_work.project_id.clone(),
            grant_id: id,
            who: vec!["any".into()],
            kinds: vec!["probe".into()],
            folders: vec![beta_work.path.clone()],
            skip_permissions: skip,
            max_running,
            starts_per_hour: 20,
            quota_percent: 80,
            issued_at_ms: now,
            expires_at_ms: now + 3_600_000,
            signer_device_id: device.id.clone(),
            signature: Vec::new(),
        };
        g.signature = device
            .sign(&agora_protocol::start_grant::message_of(&g))
            .unwrap();
        g
    };
    let first = signed(grant_id(1), 1, false);
    let set = call(
        "beta",
        Cmd::StartGrantSet(v1::StartGrantSet {
            grant: Some(first.clone()),
        }),
    );
    assert!(
        matches!(
            &set.result,
            Some(v1::command_response::Result::Ok(v1::CommandOk {
                result: Some(Ok_::StartGrant(_))
            }))
        ),
        "{set:?}"
    );

    // An agent_start from the asker, through its relay; the answer as the tool's JSON.
    let ask = |args: serde_json::Value| {
        let mut conn = relay_connect(&sock);
        mcp(
            &mut conn,
            1,
            "initialize",
            json!({"protocolVersion": "2025-03-26"}),
        );
        let answer = mcp(
            &mut conn,
            2,
            "tools/call",
            json!({"name": "agent_start", "arguments": args}),
        );
        let text = answer["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        serde_json::from_str::<serde_json::Value>(&text).unwrap_or(answer)
    };
    // Covered: started on beta at once, no card; its `AgentStarted` names the asker on alpha and the grant.
    let v = ask(json!({"kind": "probe", "node": "beta", "folder": beta_work.path}));
    let helper = v["agent_id"].as_str().unwrap_or_default().to_string();
    assert!(helper.starts_with("beta/agent-"), "{v}");
    assert!(beta.approvals.waiting().is_empty());
    let local = helper.trim_start_matches("beta/").to_string();
    let started = beta
        .events
        .events_after(0)
        .into_iter()
        .find_map(|e| match e.body {
            Some(v1::event::Body::AgentStarted(s)) if s.agent_id == local => Some(s),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        (
            started.parent_node_id.as_str(),
            started.parent_node_agent_id.as_str(),
            started.start_grant_id.as_str()
        ),
        ("alpha", asker.as_str(), first.grant_id.as_str())
    );
    // A folder of the project the grant does not list: refused with the grant's code, no card.
    let v = ask(json!({"kind": "probe", "node": "beta", "folder": beta_other.path}));
    assert_eq!(v["error"]["code"], "agent.start_not_granted", "{v}");
    assert_eq!(v["error"]["params"]["reason"], "folder", "{v}");
    // The machine is full (one agent at once under this grant, the one it started runs): held back, no card.
    let v = ask(json!({"kind": "probe", "node": "beta", "folder": beta_work.path}));
    assert_eq!(v["error"]["code"], "agent.start_quota", "{v}");
    assert!(beta.approvals.waiting().is_empty());

    // A grant that lets agents skip permissions does not widen beta's own policy: `forbid` refuses the start, naming the policy.
    beta.supervisor
        .lock()
        .unwrap()
        .set_skip_permissions(agora_node::launch_options::SkipPermissions::Forbid);
    let skipping = signed(grant_id(2), 8, true);
    let set = call(
        "beta",
        Cmd::StartGrantSet(v1::StartGrantSet {
            grant: Some(skipping),
        }),
    );
    assert!(
        set.result.is_some() && !matches!(&set.result, Some(v1::command_response::Result::Err(_))),
        "{set:?}"
    );
    // One start every 10 s per asking agent: past it, so the policy is what answers.
    std::thread::sleep(Duration::from_secs(11));
    let v = ask(json!({"kind": "probe", "node": "beta", "folder": beta_work.path}));
    assert_eq!(v["error"]["code"], "agent.start_policy", "{v}");
    assert_eq!(v["error"]["params"]["policy"], "forbid", "{v}");
    assert!(beta.approvals.waiting().is_empty());

    // "Stop the agents started by agents": the helper the first grant started stops.
    let stop = call(
        "beta",
        Cmd::StartedAgentsStop(v1::StartedAgentsStop {
            project_id: beta_work.project_id.clone(),
        }),
    );
    assert!(
        !matches!(&stop.result, Some(v1::command_response::Result::Err(_))),
        "{stop:?}"
    );
    wait("the helper the grant started stops", || {
        beta.supervisor
            .lock()
            .unwrap()
            .list()
            .into_iter()
            .all(|v| v.id.as_str() != local || !v.running)
    });
}

/// ADR-0212: a link folder whose certificate, key and CA a join replaces while the node runs.
struct Joined(Mutex<(String, String, String)>);

impl agora_node::uplink_client::CertSource for Joined {
    fn current(&self) -> Option<(String, String)> {
        let at = self.0.lock().unwrap();
        Some((at.0.clone(), at.1.clone()))
    }
    fn welcomed(&self, _capabilities: &[String]) {}
    fn accepted(&self, _cert_pem: &str) {}
    fn current_ca(&self) -> Option<String> {
        Some(self.0.lock().unwrap().2.clone())
    }
}

/// Everything `hub` ever stored, as text: a word is in it or was never sent.
fn stored(hub: &Hubside) -> String {
    use agora_hub::store::EventStore;
    let store = hub.state.hub.store();
    let mut all = String::new();
    let mut after = 0;
    loop {
        let page = store.events_after(after, 500).unwrap();
        let Some(last) = page.last() else {
            return all;
        };
        after = last.pos;
        for e in &page {
            all.push_str(&String::from_utf8_lossy(&e.payload));
            all.push('\n');
        }
    }
}

const WORD: &str = "before-the-change";

fn node_with_a_past(dir: &Path) -> Arc<EventSink> {
    let sink = Arc::new(EventSink::open(dir, "laptop").unwrap());
    sink.set_announcer(Box::new(|ev, how| {
        if how == Announce::Restart {
            ev.node_online("laptop");
        }
        ev.checkout_discovered("laptop", "now", Path::new("/work/now"));
    }));
    sink.node_online("laptop");
    sink.checkout_discovered("laptop", WORD, Path::new("/work/before-the-change"));
    sink
}

/// The new hub has what is there now. A new log can look all acknowledged before anything is in it (it begins at the hub's number), so
/// the tests wait for this too.
fn now_at(hub: &Hubside) -> bool {
    let checkouts = hub.state.hub.view().0.checkouts;
    checkouts
        .values()
        .any(|(node, project, _)| node == "laptop" && project == "now")
}

fn logs_kept(dir: &Path) -> usize {
    let names = std::fs::read_dir(dir).unwrap();
    let names = names.map(|e| e.unwrap().file_name().into_string().unwrap());
    names
        .filter(|n| n.starts_with("events.hub-") && n.ends_with(".log"))
        .count()
}

/// ADR-0212: the machine joins another Agora while its node runs (another CA at the same address, dialled at the next try). What it
/// recorded before never reaches the new hub, also what the old one had not received yet; what is true now does.
#[test]
fn a_running_node_that_joins_another_agora_sends_nothing_from_before() {
    let first = hubside("laptop");
    let home = tmp("other-agora-live");
    let sink = node_with_a_past(&home);
    let addr = first.listen("127.0.0.1:0");
    let certs = |h: &Hubside| (h.cert_pem.clone(), h.key_pem.clone(), h.ca_pem.clone());
    let folder = Arc::new(Joined(Mutex::new(certs(&first))));
    let mut link = first.link(addr);
    link.certs = Some(folder.clone());
    let _link = spawn(Arc::clone(&sink), link).unwrap();
    wait("the first hub to have it all", || {
        sink.acked() > 0 && sink.acked() == sink.next_seq() - 1
    });
    assert!(stored(&first).contains(WORD));
    assert_eq!(logs_kept(&home), 0);
    // The first hub goes away; the node records on.
    let Hubside { rt, state, .. } = first;
    rt.shutdown_timeout(Duration::from_secs(2));
    drop(state);
    sink.checkout_discovered(
        "laptop",
        "before-the-change-unsent",
        Path::new("/work/unsent"),
    );
    let second = hubside("laptop");
    *folder.0.lock().unwrap() = certs(&second);
    second.listen(&addr.to_string());
    sink.node_resources("laptop", 3, 3, 0);
    wait(
        "what is there now, and all of the new log, to arrive",
        || now_at(&second) && sink.acked() == sink.next_seq() - 1,
    );
    assert!(
        !stored(&second).contains(WORD),
        "the past reached the second hub"
    );
    assert_eq!(logs_kept(&home), 1);
}

/// ADR-0212: the same over a restart, and with a hub that already counts this machine's events further than the new log goes: its number
/// is no reason to send it anything from before.
#[test]
fn a_restarted_node_sends_another_agora_nothing_from_before_whatever_number_it_asks_for() {
    let home = tmp("other-agora-restart");
    let first = hubside("laptop");
    let addr = first.listen("127.0.0.1:0");
    let sink = node_with_a_past(&home);
    for n in 0..12 {
        sink.node_resources("laptop", n, 0, 0);
    }
    let link = spawn(Arc::clone(&sink), first.link(addr)).unwrap();
    wait("the first hub to have it all", || {
        sink.acked() > 0 && sink.acked() == sink.next_seq() - 1
    });
    drop(link);
    drop(sink);
    // The second hub knows an earlier life of this machine: its next number is in the middle of the old log.
    let second = hubside("laptop");
    let addr = second.listen("127.0.0.1:0");
    let earlier_home = tmp("other-agora-earlier");
    let earlier = Arc::new(EventSink::open(&earlier_home, "laptop").unwrap());
    earlier.node_online("laptop");
    for n in 0..5 {
        earlier.node_resources("laptop", n, 0, 0);
    }
    let link = spawn(Arc::clone(&earlier), second.link(addr)).unwrap();
    wait("the earlier life to arrive", || {
        earlier.acked() == earlier.next_seq() - 1
    });
    drop(link);
    let sink = node_with_a_past(&home);
    let _link = spawn(Arc::clone(&sink), second.link(addr)).unwrap();
    wait(
        "what is there now, and all of the new log, to arrive",
        || now_at(&second) && sink.acked() == sink.next_seq() - 1,
    );
    assert!(
        !stored(&second).contains(WORD),
        "the past reached the second hub"
    );
    assert_eq!(logs_kept(&home), 1);
}
