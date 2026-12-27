//! What the flow tests over real links stand on (`shared_flow.rs`, `flow_acceptance.rs`): a real hub (mTLS, its flow loop, a database
//! file it can be opened on again), real nodes with the project checked out, agents of kind `probe` (`agora-fake-agent`), and the owner's
//! device that signs.
//!
//! A test that includes this needs `#[path = "../../agora-fake-agent/support/mod.rs"] mod fake_agent_bin;` beside it.
#![allow(dead_code)]

use super::fake_agent_bin;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_hub::ca::{new_device_request, Ca};
use agora_hub::enroll::{Enrollment, Lockout};
use agora_hub::hub::Hub;
use agora_hub::server::{self, ClientAuth, ServerState};
use agora_hub::store::{EventStore, SqliteStore};
use agora_hub::tls;
use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::holder::HolderSetup;
use agora_node::uplink_client::{spawn, HubLink, MeshOut};
use agora_protocol::frame::{kinds, STREAM_COMMANDS, STREAM_EVENTS};
use agora_protocol::handshake::{self as hs, Support};
use agora_protocol::v1::{self, command_request::Command as Cmd, command_response};
use agora_protocol::Frame;
use prost::Message;
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

pub const REMOTE: &str = "example.com/t/shared-flow";

/// Accepts the tests' one signed-in user, the hub's owner.
pub struct OneUser;

impl ClientAuth for OneUser {
    fn check(&self, t: &str) -> bool {
        t == "client-token"
    }
}

pub fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agora-sf-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "maintenance.auto=false"])
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// Waits up to 90 s.
pub fn wait(what: &str, ok: impl FnMut() -> bool) {
    wait_or(what, ok, String::new);
}

/// [`wait`] that says `more` when the time is over: what there was instead.
pub fn wait_or(what: &str, mut ok: impl FnMut() -> bool, more: impl Fn() -> String) {
    let end = Instant::now() + Duration::from_secs(90);
    while !ok() {
        assert!(
            Instant::now() < end,
            "timed out waiting for {what} {}",
            more()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// One MCP request on `conn` and its `result`.
pub fn mcp(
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

/// An agent's mesh tools, through the fake agent's relay (ADR-0158), opened once it is up.
pub struct Tools {
    pub conn: agora_platform::LocalStream,
    pub next: u64,
}

impl Tools {
    pub fn open(socket: &Path) -> Self {
        // The fake agent's relay: the same file name in `r` beside the socket's folder (crates/agora-fake-agent/src/relay.rs).
        let relay = socket
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("r")
            .join(socket.file_name().unwrap());
        let end = Instant::now() + Duration::from_secs(20);
        let mut conn = loop {
            match agora_platform::local_connect(&relay) {
                Ok(c) => break c,
                Err(e) => {
                    assert!(Instant::now() < end, "{}: {e}", relay.display());
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        };
        mcp(
            &mut conn,
            1,
            "initialize",
            serde_json::json!({"protocolVersion": "2025-03-26"}),
        );
        Tools { conn, next: 2 }
    }

    pub fn call(&mut self, tool: &str, arguments: serde_json::Value) -> serde_json::Value {
        self.next += 1;
        mcp(
            &mut self.conn,
            self.next,
            "tools/call",
            serde_json::json!({"name": tool, "arguments": arguments}),
        )
    }
}

/// The owner's device: registered on the hub and trusted by both machines as the owner's.
pub struct Device(pub EcdsaKeyPair);

impl Device {
    pub fn new() -> Self {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        Device(
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
                .unwrap(),
        )
    }
    pub fn public(&self) -> Vec<u8> {
        self.0.public_key().as_ref().to_vec()
    }
    pub fn sign(&self, m: &[u8]) -> Vec<u8> {
        self.0
            .sign(&ring::rand::SystemRandom::new(), m)
            .unwrap()
            .as_ref()
            .to_vec()
    }
}

/// The owner puts card `task_id` into To do: an agent's new card starts in the Backlog, where no flow takes it.
pub fn to_do(project: &str, task_id: String) -> Cmd {
    Cmd::BoardEdit(v1::BoardEdit {
        project_id: project.to_string(),
        edit: Some(v1::board_edit::Edit::Change(v1::BoardTaskChange {
            task_id,
            stage: Some(v1::TaskStage::Todo as i32),
            ..Default::default()
        })),
    })
}

/// A served hub on its own runtime (so a restart ends every one of its connections), on the database file `db`.
pub struct Served {
    pub state: Arc<ServerState>,
    pub rt: tokio::runtime::Runtime,
}

/// What a hub agrees on that runs shared projects' flows, and no more.
pub const FLOW_CAPABILITIES: &[&str] = &[
    "terminal.raw",
    "board.join",
    hs::BOARD_JOIN_V2,
    hs::BOARD_STAGE_V1,
    hs::TEAM_V1,
    hs::TEAM_LEADER_GIVE_V1,
    hs::TEAM_STATEMENT_V1,
    hs::TASK_DISPATCH_REF_V1,
    hs::FLOW_V1,
    hs::FLOW_GIVE_V1,
    hs::FLOW_CHECK_V1,
    hs::FLOW_SHARED_V1,
];

pub fn serve(db: &Path, ca: &(String, String), addr: std::net::SocketAddr) -> Served {
    serve_with(db, ca, addr, FLOW_CAPABILITIES)
}

/// [`serve`] by a hub that agrees on `capabilities`.
pub fn serve_with(
    db: &Path,
    ca: &(String, String),
    addr: std::net::SocketAddr,
    capabilities: &[&str],
) -> Served {
    let ca = Ca::from_pem(&ca.0, &ca.1).unwrap();
    let (server_cert, server_key) = ca.issue_server(&["localhost".to_string()]).unwrap();
    let acceptor = tls::acceptor_with(&server_cert, &server_key, ca.cert_pem(), true).unwrap();
    let state = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open(db).unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
            required: vec![],
        },
        ca: Some(ca),
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(OneUser),
        assets: None,
        sessions: None,
    });
    let rt = tokio::runtime::Runtime::new().unwrap();
    // The same port again after a restart: the machines dial the address they know.
    let listener = rt.block_on(async {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            match tokio::net::TcpListener::bind(addr).await {
                Ok(l) => break l,
                Err(e) => {
                    assert!(Instant::now() < end, "{addr}: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    });
    rt.spawn(server::run(listener, Arc::clone(&state), Some(acceptor)));
    Served { state, rt }
}

/// [`Served::flow_steps`] of these events.
pub fn flow_steps_in(events: Vec<v1::Event>, task: &str) -> Vec<String> {
    events
        .into_iter()
        .filter_map(|e| match e.body {
            Some(v1::event::Body::TaskHistoryRecorded(h)) if h.task_id == task => h.entry,
            _ => None,
        })
        .filter(|e| e.kind() == v1::TaskHistoryKind::FlowStep)
        .map(|e| e.text)
        .collect()
}

/// [`Served::claims`] of these events.
pub fn claims_in(events: Vec<v1::Event>, task: &str) -> Vec<String> {
    let mut held = String::new();
    let mut claims = Vec::new();
    for e in events {
        if let Some(v1::event::Body::TaskChanged(c)) = e.body {
            if c.task_id == task {
                if held.is_empty() && !c.claimed_by_agent_id.is_empty() {
                    claims.push(c.claimed_by_agent_id.clone());
                }
                held = c.claimed_by_agent_id;
            }
        }
    }
    claims
}

/// [`Served::dispatched`] of these events.
pub fn dispatched_in(events: Vec<v1::Event>, task: &str) -> usize {
    events
        .into_iter()
        .filter(
            |e| matches!(&e.body, Some(v1::event::Body::TaskDispatched(d)) if d.task_id == task),
        )
        .count()
}

impl Served {
    pub fn hub(&self) -> &Hub {
        &self.state.hub
    }

    pub fn snapshot(&self) -> v1::Snapshot {
        let (view, pos) = self.hub().view();
        server::snapshot_of(&view, pos)
    }

    /// The card titled `title`.
    pub fn card(&self, title: &str) -> Option<v1::TaskSnapshot> {
        self.snapshot().tasks.into_iter().find(|t| t.title == title)
    }

    /// Every event the hub stored, oldest first.
    pub fn events(&self) -> Vec<v1::Event> {
        self.hub()
            .store()
            .events_after(0, 100_000)
            .unwrap()
            .iter()
            .map(|row| v1::Event::decode(row.payload.as_slice()).unwrap())
            .collect()
    }

    /// The flow's steps the hub wrote into `task`'s history.
    pub fn flow_steps(&self, task: &str) -> Vec<String> {
        flow_steps_in(self.events(), task)
    }

    /// Who claimed `task`, each time it was claimed (its holder going from none to an agent).
    pub fn claims(&self, task: &str) -> Vec<String> {
        claims_in(self.events(), task)
    }

    /// ADR-0169 Amendment A: the step each hub `TaskChanged` of `task` said the card stands at in its flow, in order (`None`: in none).
    pub fn flow_runs(&self, task: &str) -> Vec<Option<String>> {
        self.events()
            .into_iter()
            .filter_map(|e| match e.body {
                Some(v1::event::Body::TaskChanged(c))
                    if c.task_id == task && e.producer_id == "hub" =>
                {
                    Some(c.flow_run.map(|r| r.step_id))
                }
                _ => None,
            })
            .collect()
    }

    /// The machines' `TaskDispatched` of `task`: each give a machine carried out (claimed and sent to its agent).
    pub fn dispatched(&self, task: &str) -> usize {
        dispatched_in(self.events(), task)
    }

    /// One command from the owner's window, and its answer.
    pub fn command(
        &self,
        addr: std::net::SocketAddr,
        ca_pem: &str,
        command: Cmd,
    ) -> v1::CommandResponse {
        self.command_to("", addr, ca_pem, command)
    }

    /// [`Self::command`] for the board of the machine `node`, as the window sends it.
    #[allow(dead_code)]
    pub fn command_to(
        &self,
        node: &str,
        addr: std::net::SocketAddr,
        ca_pem: &str,
        command: Cmd,
    ) -> v1::CommandResponse {
        self.rt.block_on(async {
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
            let mut client = agora_protocol::ws::connect_with_subprotocol_token(
                tls,
                &format!("wss://localhost:{}/", addr.port()),
                "client-token",
            )
            .await
            .unwrap();
            let f = |stream, kind, payload| Frame {
                stream_id: stream,
                kind,
                seq: None,
                payload,
            };
            client
                .send(&f(
                    STREAM_EVENTS,
                    kinds::SUBSCRIBE,
                    v1::Subscribe::default().encode_to_vec(),
                ))
                .await
                .unwrap();
            let req = v1::CommandRequest {
                request_id: "owner".into(),
                idempotency_key: String::new(),
                target_node: node.into(),
                command: Some(command),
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
        })
    }

    /// Ends the hub and every connection it served.
    pub fn end(self) {
        let Served { state, rt } = self;
        rt.shutdown_timeout(Duration::from_secs(2));
        drop(state);
    }
}

pub fn ok(answer: &v1::CommandResponse) -> v1::command_ok::Result {
    match &answer.result {
        Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(result),
        })) => result.clone(),
        _ => panic!("refused: {answer:?}"),
    }
}

/// A machine: its own folder with a clone of the project, its policy, the owner's device trusted, and an agent of kind `probe` (a
/// fake agent that takes a paste and carries mesh connections).
pub struct Machine {
    pub node: Node,
    pub _link: agora_node::uplink_client::UplinkHandle,
    pub agent: String,
    /// What the machine starts again with.
    pub again: Again,
}

/// Whether a node here has a terminal holder. On Windows a process in a job keeps its children in it, and this test may run in one that
/// lets nothing leave: `spawn_bound` puts it into a supervisor's job first, so the holder leaves that job as it does in use (as in
/// `hold_node.rs`).
pub fn holder_here() -> bool {
    static JOINED: std::sync::Once = std::sync::Once::new();
    JOINED.call_once(|| {
        if cfg!(windows) && agora_platform::HOLDER_BUILT {
            let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_agora"));
            c.arg("--version")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let mut b = agora_platform::spawn_bound(&mut c).expect("start bound");
            let _ = b.child.wait();
        }
    });
    agora_platform::HOLDER_BUILT
}

pub struct Again {
    pub cfg: NodeConfig,
    pub dir: PathBuf,
    pub url: String,
    pub ca_pem: String,
    pub cert_pem: String,
    pub key_pem: String,
}

impl Again {
    /// The machine's node, its terminals with a holder of its own where the system has one, and its link to the hub.
    pub fn start(&self) -> (Node, agora_node::uplink_client::UplinkHandle) {
        let setup = holder_here().then(|| HolderSetup {
            home: self.dir.clone(),
            exe: env!("CARGO_BIN_EXE_agora").into(),
        });
        let node = Node::start_with_holder(&self.cfg, setup).unwrap();
        let out = MeshOut::new();
        node.mesh.set_remote(out.clone());
        let link = HubLink {
            shared: None,
            mesh_out: Some(out),
            url: self.url.clone(),
            ca_pem: self.ca_pem.clone(),
            cert_pem: self.cert_pem.clone(),
            key_pem: self.key_pem.clone(),
            commands: Some(self.cfg.socket.clone()),
            grants: None,
            mesh: Some(Arc::clone(&node.mesh)),
            devices: None,
            // The machine's policy (`flow`) is read from here when it offers the hub its words.
            state_dir: Some(self.cfg.data_dir.clone()),
            certs: None,
            spawner: None,
            holder_confined: None,
        };
        let link = spawn(Arc::clone(&node.events), link).unwrap();
        (node, link)
    }
}

impl Machine {
    /// Starts one more agent in `project` (empty: the machine's only one) and says its id.
    pub fn start_agent(&self, project: &str) -> String {
        self.start_agent_of("probe", project)
    }

    /// Starts one of kind `probe` (a terminal agent) or `chat` (a structured one, with a queue).
    pub fn start_agent_of(&self, kind: &str, project: &str) -> String {
        let ok = Client::connect(&self.again.cfg.socket)
            .unwrap()
            .call(Cmd::AgentStart(v1::AgentStart {
                kind: kind.into(),
                project_id: project.into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap();
        let Some(v1::command_ok::Result::AgentStart(started)) = ok.result else {
            panic!("not started");
        };
        started.agent_id
    }

    /// Ends the session of `agent`.
    pub fn stop_agent(&self, agent: &str) {
        Client::connect(&self.again.cfg.socket)
            .unwrap()
            .call(Cmd::AgentStop(v1::AgentStop {
                agent_id: agent.into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap();
    }

    /// The node stops and starts again; its agent runs on in the holder.
    pub fn restart(self) -> Self {
        let Self {
            node,
            _link,
            agent,
            again,
        } = self;
        drop(_link);
        drop(node);
        let (node, _link) = again.start();
        Self {
            node,
            _link,
            agent,
            again,
        }
    }
}

/// Ends the holders the machines started, whatever the test did.
pub struct Holders(pub Vec<PathBuf>);

impl Drop for Holders {
    fn drop(&mut self) {
        for dir in &self.0 {
            let pid = std::fs::read_to_string(dir.join("run/hold.pid"))
                .ok()
                .and_then(|t| t.split_whitespace().next()?.parse::<u32>().ok());
            if let Some(pid) = pid {
                let _ = agora_platform::terminate_process(pid);
            }
        }
    }
}

/// The ground a test stands on: the project (one history, cloned on each machine), the hub's CA and address, and the owner's device.
pub struct Ground {
    pub home: PathBuf,
    pub origin: PathBuf,
    pub project: String,
    pub ca: (String, String),
    pub addr: std::net::SocketAddr,
    pub owner: Device,
}

impl Ground {
    pub fn new(home: &Path) -> Self {
        // The project: one history, cloned on each machine.
        let origin = home.join("origin");
        std::fs::create_dir_all(&origin).unwrap();
        git(&origin, &["init", "-q", "-b", "main"]);
        std::fs::write(origin.join("a.txt"), "x").unwrap();
        git(&origin, &["add", "."]);
        git(&origin, &["commit", "-q", "-m", "init"]);
        let root = git(&origin, &["rev-list", "--max-parents=0", "HEAD"]);
        let project = format!("{REMOTE}#{}", root.trim());

        let ca = Ca::generate("hub ca").unwrap();
        let ca_pair = (ca.cert_pem().to_string(), ca.key_pem());
        let addr = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        Ground {
            home: home.to_path_buf(),
            origin,
            project,
            ca: ca_pair,
            addr,
            owner: Device::new(),
        }
    }

    /// The owner's device is registered on the hub.
    pub fn register_owner(&self, served: &Served) {
        let at = server::now_ms();
        let register = v1::DeviceRegister {
            device_id: "dev-1".into(),
            name: "laptop".into(),
            public_key: self.owner.public(),
            signed_at_ms: at,
            signature: self.owner.sign(&agora_hub::devices::register_message(
                "dev-1",
                "laptop",
                &self.owner.public(),
                at,
            )),
        };
        agora_hub::devices::Devices::new(served.hub().store())
            .register("owner", &register, at)
            .unwrap();
    }

    /// A machine named `name` with the policy `policy`, its clone of the project, and one agent that reads its input, linked to `served`.
    pub fn machine(&self, served: &Served, name: &str, policy: &str) -> Machine {
        let mut machine = self.machine_with(
            served,
            name,
            policy,
            &[(&self.origin, REMOTE)],
            &["--reads".into()],
        );
        machine.agent = machine.start_agent("");
        machine
    }

    /// A machine without an agent, with a clone of each of `projects` (its history's folder and its remote's name); its agents are
    /// started with `more` arguments.
    pub fn machine_with(
        &self,
        served: &Served,
        name: &str,
        policy: &str,
        projects: &[(&Path, &str)],
        more: &[String],
    ) -> Machine {
        let dir = self.home.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let mut repos = Vec::new();
        for (i, (origin, remote)) in projects.iter().enumerate() {
            let folder = match i {
                0 => "proj".to_string(),
                i => format!("proj-{i}"),
            };
            git(&dir, &["clone", "-q", origin.to_str().unwrap(), &folder]);
            let url = format!("https://{remote}.git");
            let repo = dir.join(folder);
            git(&repo, &["remote", "set-url", "origin", &url]);
            repos.push(repo);
        }
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join(agora_node::daemon::POLICY_FILE), policy).unwrap();
        agora_node::device_trust::confirm(
            &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
            "dev-1",
            &self.owner.public(),
            true,
        )
        .unwrap();
        let manifests = dir.join("manifests");
        std::fs::create_dir_all(&manifests).unwrap();
        fake_agent_bin::hide_installed_host(&dir, &manifests);
        // Bracketed paste on, so a give's prompt can be pasted (or held); the agent then holds, its relay open.
        std::fs::write(
            dir.join("up.toml"),
            "[[frame]]\ntext = \"\\u001b[?2004hup\\n\"\ndelay_ms = 600000\n",
        )
        .unwrap();
        let mut launch = vec![
            fake_agent_bin::path(),
            "--script".into(),
            dir.join("up.toml").to_string_lossy().into_owned(),
            "--relay".into(),
        ];
        launch.extend_from_slice(more);
        let launch = serde_json::to_string(&launch).unwrap();
        std::fs::write(
            manifests.join("probe.toml"),
            format!("kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n[mcp]\nmethod = \"cli_flag\"\npath = \".agora-mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\n"),
        )
        .unwrap();
        let mut adapter = vec![
            fake_agent_bin::path(),
            "--adapter".into(),
            "--turns".into(),
            "--relay-session".into(),
        ];
        // A structured agent has no terminal to read.
        adapter.extend(more.iter().filter(|m| *m != "--reads").cloned());
        let adapter = serde_json::to_string(&adapter).unwrap();
        std::fs::write(
            manifests.join("chat.toml"),
            format!("kind = \"chat\"\ndisplay_name = \"Chat\"\nversion = \"1\"\nmin_engine = 53\n[adapter]\ncommand = {adapter}\n[structured]\nacp = {{ argv = [\"none\"] }}\n"),
        )
        .unwrap();
        let cfg = NodeConfig {
            resume_all: false,
            node_id: name.into(),
            socket: dir.join("c.sock"),
            data_dir: data.clone(),
            worktree_root: dir.join("wt"),
            manifests_dir: manifests,
            projects: repos,
            limits: Default::default(),
        };
        agora_platform::ensure_private_dir(&dir.join("run")).unwrap();
        let me = std::process::id();
        let began = agora_platform::process_start_time(me).unwrap();
        std::fs::write(dir.join("run/node.lock"), format!("{me} {began} test\n")).unwrap();
        let (key_pem, csr) = new_device_request().unwrap();
        let mut e = Enrollment::new(served.hub().store());
        let code = e.create_code(server::now_ms()).unwrap();
        let ca = Ca::from_pem(&self.ca.0, &self.ca.1).unwrap();
        let issued = e.redeem(&ca, &code, name, &csr, server::now_ms()).unwrap();
        let again = Again {
            cfg,
            dir,
            url: format!("wss://localhost:{}", self.addr.port()),
            ca_pem: self.ca.0.clone(),
            cert_pem: issued.cert_pem,
            key_pem,
        };
        let (node, link) = again.start();
        Machine {
            node,
            _link: link,
            agent: String::new(),
            again,
        }
    }
}
