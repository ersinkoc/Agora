//! ADR-0169 Amendment A (t-6269 S3d-4c): a shared project's flow, run by the hub, end to end over real links. A real hub (mTLS, its
//! flow loop, a database file it is reopened on) and two real nodes with the project checked out: alpha, whose policy gives no flow
//! work (`flow` off), and beta (`flow = give_and_check`), each with an `agora-fake-agent` the owner names a developer. The owner's
//! device signs the flow, which the hub keeps with the team and relays to the machines.
//!
//! - The hub takes the first card and gives it to beta's developer, never alpha's: beta claims it with the give's reference.
//! - The developer reports it; the hub asks beta to run the flow's check there, and the passed check moves the run on.
//! - Beta's node starts again while its developer works on (its terminal is with the holder), and the next check of that same run still
//!   runs there (ADR-0169 Amendment E): the node reads the run's confinement level from its session ledger.
//! - The hub restarts while its give of the next card is on its way: beta's claim with the reference the restart lost is refused,
//!   the hub gives the card again, and that give is claimed and recorded (the card is claimed once, and its check runs on beta).
//! - Beta's disk does not take the record of the third card's give for a while: nothing is claimed, and once it does the hub's next give
//!   of the card is claimed, once.
//! - The owner stops the flow between a give's claim and its prompt: beta refuses the give, nothing is typed and the card is open again;
//!   the developer takes it by itself, and no check follows its report.
//!
//! The node's debug-only seam `AGORA_TEST_FLOW_GIVE_PAUSE` (`agora_node::control::hub_flow_give`) holds a give at those two points.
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

const REMOTE: &str = "example.com/t/shared-flow";

/// The flow checks for a branch in the developer's checkout, goes back to give once on failure, and takes the next card on success.
const FLOW: &str = "format = 1\nname = \"triage\"\nslots = [\"developer\"]\n\n\
    [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n\
    [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"hold\"\n\n\
    [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"tests\"\n\n\
    [[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = [\"git\", \"rev-parse\", \"--verify\", \"refs/heads/flow-check-ready\"]\ntimeout_s = 60\nnext = \"passed\"\n\n\
    [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"take\"\nif_false = { to = \"give\", max = 1, note = \"Retry the same card.\", tail = true }\n";

/// Accepts the tests' one signed-in user, the hub's owner.
struct OneUser;

impl ClientAuth for OneUser {
    fn check(&self, t: &str) -> bool {
        t == "client-token"
    }
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agora-sf-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn git(dir: &Path, args: &[&str]) -> String {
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
fn wait(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(90);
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

/// An agent's mesh tools, through the fake agent's relay (ADR-0158), opened once it is up.
struct Tools {
    conn: agora_platform::LocalStream,
    next: u64,
}

impl Tools {
    fn open(socket: &Path) -> Self {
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

    fn call(&mut self, tool: &str, arguments: serde_json::Value) -> serde_json::Value {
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
struct Device(EcdsaKeyPair);

impl Device {
    fn new() -> Self {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        Device(
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
                .unwrap(),
        )
    }
    fn public(&self) -> Vec<u8> {
        self.0.public_key().as_ref().to_vec()
    }
    fn sign(&self, m: &[u8]) -> Vec<u8> {
        self.0
            .sign(&ring::rand::SystemRandom::new(), m)
            .unwrap()
            .as_ref()
            .to_vec()
    }
}

/// The owner puts card `task_id` into To do: an agent's new card starts in the Backlog, where no flow takes it.
fn to_do(project: &str, task_id: String) -> Cmd {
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
struct Served {
    state: Arc<ServerState>,
    rt: tokio::runtime::Runtime,
}

fn serve(db: &Path, ca: &(String, String), addr: std::net::SocketAddr) -> Served {
    let ca = Ca::from_pem(&ca.0, &ca.1).unwrap();
    let (server_cert, server_key) = ca.issue_server(&["localhost".to_string()]).unwrap();
    let acceptor = tls::acceptor_with(&server_cert, &server_key, ca.cert_pem(), true).unwrap();
    let state = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open(db).unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: [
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
            ]
            .into_iter()
            .map(String::from)
            .collect(),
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

impl Served {
    fn hub(&self) -> &Hub {
        &self.state.hub
    }

    fn snapshot(&self) -> v1::Snapshot {
        let (view, pos) = self.hub().view();
        server::snapshot_of(&view, pos)
    }

    /// The card titled `title`.
    fn card(&self, title: &str) -> Option<v1::TaskSnapshot> {
        self.snapshot().tasks.into_iter().find(|t| t.title == title)
    }

    /// Every event the hub stored, oldest first.
    fn events(&self) -> Vec<v1::Event> {
        self.hub()
            .store()
            .events_after(0, 100_000)
            .unwrap()
            .iter()
            .map(|row| v1::Event::decode(row.payload.as_slice()).unwrap())
            .collect()
    }

    /// The flow's steps the hub wrote into `task`'s history.
    fn flow_steps(&self, task: &str) -> Vec<String> {
        self.events()
            .into_iter()
            .filter_map(|e| match e.body {
                Some(v1::event::Body::TaskHistoryRecorded(h)) if h.task_id == task => h.entry,
                _ => None,
            })
            .filter(|e| e.kind() == v1::TaskHistoryKind::FlowStep)
            .map(|e| e.text)
            .collect()
    }

    /// Who claimed `task`, each time it was claimed (its holder going from none to an agent).
    fn claims(&self, task: &str) -> Vec<String> {
        let mut held = String::new();
        let mut claims = Vec::new();
        for e in self.events() {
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

    /// ADR-0169 Amendment A: the step each hub `TaskChanged` of `task` said the card stands at in its flow, in order (`None`: in none).
    fn flow_runs(&self, task: &str) -> Vec<Option<String>> {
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
    fn dispatched(&self, task: &str) -> usize {
        self.events()
            .into_iter()
            .filter(|e| matches!(&e.body, Some(v1::event::Body::TaskDispatched(d)) if d.task_id == task))
            .count()
    }

    /// One command from the owner's window, and its answer.
    fn command(
        &self,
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
                target_node: String::new(),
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
    fn end(self) {
        let Served { state, rt } = self;
        rt.shutdown_timeout(Duration::from_secs(2));
        drop(state);
    }
}

fn ok(answer: &v1::CommandResponse) -> v1::command_ok::Result {
    match &answer.result {
        Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(result),
        })) => result.clone(),
        _ => panic!("refused: {answer:?}"),
    }
}

/// A machine: its own folder with a clone of the project, its policy, the owner's device trusted, and an agent of kind `probe` (a
/// fake agent that takes a paste and carries mesh connections).
struct Machine {
    node: Node,
    _link: agora_node::uplink_client::UplinkHandle,
    agent: String,
    /// What the machine starts again with.
    again: Again,
}

/// Whether a node here has a terminal holder. On Windows a process in a job keeps its children in it, and this test may run in one that
/// lets nothing leave: `spawn_bound` puts it into a supervisor's job first, so the holder leaves that job as it does in use (as in
/// `hold_node.rs`).
fn holder_here() -> bool {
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

struct Again {
    cfg: NodeConfig,
    dir: PathBuf,
    url: String,
    ca_pem: String,
    cert_pem: String,
    key_pem: String,
}

impl Again {
    /// The machine's node, its terminals with a holder of its own where the system has one, and its link to the hub.
    fn start(&self) -> (Node, agora_node::uplink_client::UplinkHandle) {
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
    /// The node stops and starts again; its agent runs on in the holder.
    fn restart(self) -> Self {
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
struct Holders(Vec<PathBuf>);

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

#[test]
fn a_shared_projects_flow_gives_checks_restarts_and_stops_over_real_links() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("home");
    std::fs::create_dir_all(&home).unwrap();
    // The seam's file, set before any machine starts (this is the file's only test, so nothing else reads the environment).
    let pause = home.join("pause");
    std::env::set_var("AGORA_TEST_FLOW_GIVE_PAUSE", &pause);
    let hold = |lines: &str| std::fs::write(&pause, lines).unwrap();
    let mut hit = pause.clone().into_os_string();
    hit.push(".hit");
    let hit = PathBuf::from(hit);
    let hits = || std::fs::read_to_string(&hit).unwrap_or_default();

    // The project: one history, cloned on each machine.
    let origin = home.join("origin");
    std::fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "-q", "-b", "main"]);
    std::fs::write(origin.join("a.txt"), "x").unwrap();
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "-q", "-m", "init"]);
    let root = git(&origin, &["rev-list", "--max-parents=0", "HEAD"]);
    let project = format!("{REMOTE}#{}", root.trim());
    let project = project.as_str();

    let ca = Ca::generate("hub ca").unwrap();
    let ca_pair = (ca.cert_pem().to_string(), ca.key_pem());
    let ca_pem = ca_pair.0.clone();
    let addr = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let db = home.join("hub.db");
    let mut served = serve(&db, &ca_pair, addr);
    let owner = Device::new();
    {
        let at = server::now_ms();
        let register = v1::DeviceRegister {
            device_id: "dev-1".into(),
            name: "laptop".into(),
            public_key: owner.public(),
            signed_at_ms: at,
            signature: owner.sign(&agora_hub::devices::register_message(
                "dev-1",
                "laptop",
                &owner.public(),
                at,
            )),
        };
        agora_hub::devices::Devices::new(served.hub().store())
            .register("owner", &register, at)
            .unwrap();
    }

    let machine = |name: &str, policy: &str| -> Machine {
        let dir = home.join(name);
        let repo = dir.join("proj");
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["clone", "-q", origin.to_str().unwrap(), "proj"]);
        git(
            &repo,
            &[
                "remote",
                "set-url",
                "origin",
                &format!("https://{REMOTE}.git"),
            ],
        );
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join(agora_node::daemon::POLICY_FILE), policy).unwrap();
        agora_node::device_trust::confirm(
            &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
            "dev-1",
            &owner.public(),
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
            node_id: name.into(),
            socket: dir.join("c.sock"),
            data_dir: data.clone(),
            worktree_root: dir.join("wt"),
            manifests_dir: manifests,
            projects: vec![repo],
            limits: Default::default(),
        };
        agora_platform::ensure_private_dir(&dir.join("run")).unwrap();
        let me = std::process::id();
        let began = agora_platform::process_start_time(me).unwrap();
        std::fs::write(dir.join("run/node.lock"), format!("{me} {began} test\n")).unwrap();
        let (key_pem, csr) = new_device_request().unwrap();
        let mut e = Enrollment::new(served.hub().store());
        let code = e.create_code(server::now_ms()).unwrap();
        let issued = e.redeem(&ca, &code, name, &csr, server::now_ms()).unwrap();
        let again = Again {
            cfg,
            dir,
            url: format!("wss://localhost:{}", addr.port()),
            ca_pem: ca_pem.clone(),
            cert_pem: issued.cert_pem,
            key_pem,
        };
        let (node, link) = again.start();
        let mut local = Client::connect(&again.cfg.socket).unwrap();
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
        Machine {
            node,
            _link: link,
            agent: started.agent_id,
            again,
        }
    };
    let holders = Holders(vec![home.join("alpha"), home.join("beta")]);
    let alpha = machine("alpha", "");
    let mut beta = machine("beta", "flow = give_and_check\n");
    let key = |m: &Machine, name: &str| format!("{name}/{}", m.agent);
    let (a_key, b_key) = (key(&alpha, "alpha"), key(&beta, "beta"));

    // Both agents and both checkouts are on the hub: the project is shared, and its board is the hub's.
    let mut seen = Vec::new();
    wait("both agents with their runs, and both checkouts", || {
        let s = served.snapshot();
        seen = s
            .agents
            .iter()
            .filter(|a| {
                (a.agent_id == a_key || a.agent_id == b_key)
                    && a.first_run_id.len() == 16
                    && a.run_id.len() == 16
            })
            .cloned()
            .collect();
        seen.len() == 2
            && s.checkouts
                .iter()
                .filter(|c| c.project_id == project)
                .count()
                == 2
    });
    for a in &seen {
        assert_eq!(a.project_id, project);
    }
    let mut tools = Tools::open(
        &beta
            .node
            .mesh
            .socket_path(&agora_core::AgentId::new(beta.agent.clone())),
    );
    for title in ["First", "Second", "Third"] {
        // This agent does not read its input, so what it is given stays in its terminal: that takes 1 KiB on macOS, and 18 to 22 KB on
        // Linux (measured), which the first card's prompt fills when it is given the second time. That paste is still on its way when
        // beta's node ends below.
        let detail = if title == "First" {
            "word ".repeat(3000)
        } else {
            String::new()
        };
        let made = tools.call(
            "task_create",
            serde_json::json!({ "title": title, "detail": detail }),
        );
        assert_ne!(made["isError"], true, "{made}");
    }
    let id_of = |title: &str| served.card(title).map(|t| t.task_id);
    wait("the cards on the shared board", || {
        ["First", "Second", "Third"].iter().all(|t| {
            served
                .card(t)
                .is_some_and(|c| c.local_board_node_id.is_empty())
        })
    });
    let (first, second, third) = (
        id_of("First").unwrap(),
        id_of("Second").unwrap(),
        id_of("Third").unwrap(),
    );
    for id in [&first, &second, &third] {
        ok(&served.command(addr, &ca_pem, to_do(project, id.clone())));
    }

    // The owner names both agents developers, and enables the flow, signed by the owner's device.
    let mut version = 0;
    for a in &seen {
        let (node, agent) = a.agent_id.split_once('/').unwrap();
        let set = served.command(
            addr,
            &ca_pem,
            Cmd::TeamRoleSet(v1::TeamRoleSet {
                project_id: project.into(),
                expected_team_version: version,
                agent: Some(v1::TeamAgentIdentity {
                    node_id: node.into(),
                    agent_id: agent.into(),
                    first_run_id: a.first_run_id.clone(),
                }),
                expected_run_id: a.run_id.clone(),
                change: Some(v1::team_role_set::Change::Role(
                    v1::TeamRole::Developer as i32,
                )),
            }),
        );
        let v1::command_ok::Result::Team(team) = ok(&set) else {
            panic!("not a team: {set:?}");
        };
        version = team.team_version;
    }
    let now = server::now_ms();
    let flow = FLOW.as_bytes().to_vec();
    let mut statement = v1::FlowStatement {
        project_id: project.into(),
        name: "triage".into(),
        flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
            .as_ref()
            .to_vec(),
        flow,
        bindings: vec![v1::FlowRoleBinding {
            slot: "developer".into(),
            to: Some(v1::flow_role_binding::To::Role(
                v1::TeamRole::Developer as i32,
            )),
        }],
        team_version: version + 1,
        issued_at_ms: now,
        expires_at_ms: now + 60 * 60 * 1000,
        nonce: "0123456789abcdef0123456789abcdef".into(),
        signer_device_id: "dev-1".into(),
        ..Default::default()
    };
    statement.signature = owner.sign(&agora_protocol::flow::message_of(&statement));
    let sha = statement.flow_sha256.clone();
    let enabled = served.command(
        addr,
        &ca_pem,
        Cmd::FlowEnable(v1::FlowEnable {
            statement: Some(statement),
            expected_team_version: version,
        }),
    );
    assert!(matches!(ok(&enabled), v1::command_ok::Result::Flow(_)));

    // 1. The first card is given to beta's developer, whose machine claims it with the give's reference.
    wait("the first card given to beta's developer", || {
        served
            .card("First")
            .is_some_and(|t| t.claimed_by_agent_id == b_key)
    });
    assert_eq!(served.claims(&first), std::slice::from_ref(&b_key));
    wait("the give in the first card's history", || {
        served
            .flow_steps(&first)
            .iter()
            .any(|s| s.starts_with("give · given"))
    });

    // 2. The first report fails the check. The same card is reopened and given to beta over the normal node-to-hub link. Beta's node
    // ends right after and cuts a paste off, where a terminal's input fills up (not on Windows): the card and its record stand after
    // the start.
    let done = tools.call(
        "task_complete",
        serde_json::json!({"task_id": first, "summary": "first attempt"}),
    );
    assert_ne!(done["isError"], true, "{done}");
    // Beta's node starts again; the developer's run goes on in the holder, so the next check is of a run this node did not start.
    if agora_platform::HOLDER_BUILT {
        wait("the first card given a second time", || {
            served.dispatched(&first) == 2
        });
        drop(tools);
        beta = beta.restart();
        tools = Tools::open(
            &beta
                .node
                .mesh
                .socket_path(&agora_core::AgentId::new(beta.agent.clone())),
        );
    }
    wait("the failed check gives the first card back to beta", || {
        served.dispatched(&first) == 2
            && served
                .card("First")
                .is_some_and(|t| !t.done && t.claimed_by_agent_id == b_key)
    });
    assert!(served
        .flow_steps(&first)
        .iter()
        .any(|s| s.starts_with("tests · failed")));
    assert!(served.events().iter().any(|e| matches!(
        &e.body,
        Some(v1::event::Body::TaskHistoryRecorded(h)) if h.task_id == first
            && h.entry.as_ref().is_some_and(|entry| entry.kind() == v1::TaskHistoryKind::Reopened
                && entry.actor_agent_id == "flow:triage")
    )));
    git(
        &home.join("beta").join("proj"),
        &["branch", "flow-check-ready"],
    );

    if agora_platform::HOLDER_BUILT {
        wait(
            "beta back on the shared board, its developer's run the same",
            || {
                let list = tools.call("task_list", serde_json::json!({}));
                let run = |agents: &[v1::AgentSnapshot]| {
                    agents
                        .iter()
                        .find(|a| a.agent_id == b_key)
                        .map(|a| a.run_id.clone())
                };
                list["isError"] != true
                    && list.to_string().contains(first.as_str())
                    && run(&served.snapshot().agents) == run(&seen)
            },
        );
    }

    // The second report passes. The next card's give is held before beta claims it (10 s),
    // and the hub's give of it after the restart (15 s, given at once or after the board's join of at most 5 s), so the claim with
    // the lost reference comes first, after the join.
    hold("claim 10000\nclaim 15000\n");
    // Just after its node started again the board may not be reachable for a moment, and the report is made again then.
    let mut done = serde_json::Value::Null;
    wait("the second report taken", || {
        done = tools.call(
            "task_complete",
            serde_json::json!({"task_id": first, "summary": "done"}),
        );
        done["isError"] != true || !done.to_string().contains("board.unavailable")
    });
    assert_ne!(done["isError"], true, "{done}");
    wait("the check run on beta and passed", || {
        served
            .flow_steps(&first)
            .iter()
            .any(|s| s.starts_with("tests · passed"))
    });

    // 3. The hub restarts while its give of the second card waits on beta.
    wait("the second card's give on beta", || hits() == "claim\n");
    served.end();
    served = serve(&db, &ca_pair, addr);
    wait("the second card given again and claimed", || {
        hits() == "claim\nclaim\n"
            && served
                .card("Second")
                .is_some_and(|t| t.claimed_by_agent_id == b_key)
    });
    // The claim with the lost reference was refused: the card was claimed once, by the hub's second give, and the flow went on
    // with it (its check runs on beta, so beta recorded that give). Beta says it carried a give out only after its claim and the
    // prompt, so on a loaded machine that comes later: waited for here, and counted once more at the end.
    assert_eq!(served.claims(&second), std::slice::from_ref(&b_key));
    wait("the second card's give carried out on beta", || {
        served.dispatched(&second) > 0
    });
    // Beta cannot write the third card's give down (a folder is where its file was) at the first two tries; the give after that is held
    // after beta's claim, before its prompt (8 s).
    let kept = home.join("beta").join("data").join("hub-teams.json");
    let aside = home.join("hub-teams.aside");
    std::fs::rename(&kept, &aside).unwrap();
    std::fs::create_dir_all(kept.join("in the way")).unwrap();
    hold("claim 0\nclaim 0\nrecord 8000\n");
    let done = tools.call(
        "task_complete",
        serde_json::json!({"task_id": second, "summary": "done"}),
    );
    assert_ne!(done["isError"], true, "{done}");
    wait("the second card's check passed", || {
        served
            .flow_steps(&second)
            .iter()
            .any(|s| s.starts_with("tests · passed"))
    });
    // ADR-0169 Amendment A: the card's changes carried its run while the flow had it, and once the run ended with it, none.
    wait("the second card out of the run", || {
        served.flow_runs(&second).last() == Some(&None)
    });
    let runs = served.flow_runs(&second);
    assert!(
        runs.iter().any(|r| r.as_deref() == Some("give"))
            && runs.iter().any(|r| r.as_deref() == Some("tests")),
        "{runs:?}"
    );

    wait(
        "two gives of the third card beta could not write down",
        || hits() == "claim\nclaim\nclaim\nclaim\n",
    );
    // Long enough for the second to have gone on past its first step, and less than the 5 s until the next.
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(served.claims(&third), Vec::<String>::new());
    std::fs::remove_dir_all(&kept).unwrap();
    std::fs::rename(&aside, &kept).unwrap();

    // 4. The owner stops the flow while beta holds the third card's give before its prompt.
    wait("the third card's give held on beta", || {
        hits() == "claim\nclaim\nclaim\nclaim\nrecord\n"
    });
    let held_at = Instant::now();
    let stopped = served.command(
        addr,
        &ca_pem,
        Cmd::FlowStop(v1::FlowStop {
            project_id: project.into(),
            flow_sha256: sha.clone(),
            task_id: String::new(),
        }),
    );
    assert!(matches!(ok(&stopped), v1::command_ok::Result::Flow(_)));
    // The flow is no longer in force; beta's answer to the give is its refusal, nothing is typed and the card is open again, claimed
    // once so far. The developer takes it by itself, and its report is followed by no check.
    wait("the flow stopped", || served.snapshot().flows.is_empty());
    assert_eq!(served.claims(&third), std::slice::from_ref(&b_key));
    wait("the third card open again", || {
        served
            .card("Third")
            .is_some_and(|t| !t.done && t.claimed_by_agent_id.is_empty())
    });
    assert_eq!(served.dispatched(&third), 0, "nothing was typed");
    let taken = tools.call("task_claim", serde_json::json!({ "task_id": third }));
    assert_ne!(taken["isError"], true, "{taken}");
    let done = tools.call(
        "task_complete",
        serde_json::json!({"task_id": third, "summary": "done"}),
    );
    assert_ne!(done["isError"], true, "{done}");
    wait("the third card done", || {
        served.card("Third").is_some_and(|t| t.done)
    });
    // Past the held give's end (8 s) and a few of the hub's passes.
    std::thread::sleep(
        (held_at + Duration::from_secs(12)).saturating_duration_since(Instant::now()),
    );
    assert!(
        !served
            .flow_steps(&third)
            .iter()
            .any(|s| s.starts_with("tests")),
        "{:?}",
        served.flow_steps(&third)
    );

    // The give lost with the hub's restart was never carried out: beta carried out the second card's give once.
    assert_eq!(
        served.dispatched(&second),
        1,
        "the lost give was not carried out"
    );
    // Alpha, whose policy gives no flow work, was never given a card.
    for task in [&first, &second, &third] {
        assert!(!served.claims(task).contains(&a_key), "{task}");
    }

    // A single owner decision also settles the linked report on the shared Review board.
    ok(&served.command(
        addr,
        &ca_pem,
        Cmd::TaskReviewSet(v1::TaskReviewSet {
            project_id: project.into(),
            enabled: true,
        }),
    ));
    let started = Client::connect(&home.join("beta").join("c.sock"))
        .unwrap()
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "probe".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(reviewer)) = started.result else {
        panic!("reviewer did not start");
    };
    let reviewer_key = format!("beta/{}", reviewer.agent_id);
    let agent = || {
        served
            .snapshot()
            .agents
            .into_iter()
            .find(|agent| agent.agent_id == reviewer_key)
    };
    wait("reviewer in the shared project", || {
        agent().is_some_and(|agent| agent.first_run_id.len() == 16)
    });
    let live = agent().unwrap();
    let changed = served.command(
        addr,
        &ca_pem,
        Cmd::TeamRoleSet(v1::TeamRoleSet {
            project_id: project.into(),
            expected_team_version: version + 1,
            agent: Some(v1::TeamAgentIdentity {
                node_id: "beta".into(),
                agent_id: reviewer.agent_id.clone(),
                first_run_id: live.first_run_id,
            }),
            expected_run_id: live.run_id,
            change: Some(v1::team_role_set::Change::Role(
                v1::TeamRole::Reviewer as i32,
            )),
        }),
    );
    let v1::command_ok::Result::Team(team) = ok(&changed) else {
        panic!("reviewer role was not set");
    };
    let flow = br#"format = 1
name = "reviewed"
slots = ["developer", "reviewer"]

[[steps]]
id = "take"
kind = "take"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "developer"
next = "reported"

[[steps]]
id = "reported"
kind = "wait"
for = "reported"
next = "give-review"

[[steps]]
id = "give-review"
kind = "give"
slot = "reviewer"
next = "review-reported"

[[steps]]
id = "review-reported"
kind = "wait"
for = "reported"
next = "decision"

[[steps]]
id = "decision"
kind = "ask"
for = "review"
next = "take"
"#
    .to_vec();
    let bind = |slot: &str, role: v1::TeamRole| v1::FlowRoleBinding {
        slot: slot.into(),
        to: Some(v1::flow_role_binding::To::Role(role as i32)),
    };
    let now = server::now_ms();
    let mut statement = v1::FlowStatement {
        project_id: project.into(),
        name: "reviewed".into(),
        flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
            .as_ref()
            .to_vec(),
        flow,
        bindings: vec![
            bind("developer", v1::TeamRole::Developer),
            bind("reviewer", v1::TeamRole::Reviewer),
        ],
        team_version: team.team_version + 1,
        issued_at_ms: now,
        expires_at_ms: now + 30 * 60 * 1000,
        nonce: "abcdef0123456789abcdef0123456789".into(),
        signer_device_id: "dev-1".into(),
        ..Default::default()
    };
    statement.signature = owner.sign(&agora_protocol::flow::message_of(&statement));
    ok(&served.command(
        addr,
        &ca_pem,
        Cmd::FlowEnable(v1::FlowEnable {
            expected_team_version: team.team_version,
            statement: Some(statement),
        }),
    ));
    let work_title = "One reviewed change";
    let made = tools.call("task_create", serde_json::json!({ "title": work_title }));
    assert_ne!(made["isError"], true, "{made}");
    wait("the work on the shared board", || {
        served.card(work_title).is_some()
    });
    ok(&served.command(
        addr,
        &ca_pem,
        to_do(project, served.card(work_title).unwrap().task_id),
    ));
    wait("work assigned to the developer", || {
        served
            .card(work_title)
            .is_some_and(|task| task.claimed_by_agent_id == b_key)
    });
    let work = served.card(work_title).unwrap().task_id;
    let done = tools.call(
        "task_complete",
        serde_json::json!({ "task_id": work, "summary": "work done" }),
    );
    assert_ne!(done["isError"], true, "{done}");

    let linked = || {
        served
            .snapshot()
            .tasks
            .into_iter()
            .find(|task| task.title == work_title && task.task_id != work)
    };
    wait("review assigned to the independent reviewer", || {
        linked().is_some_and(|task| task.claimed_by_agent_id == reviewer_key)
    });
    let review = linked().unwrap().task_id;
    let listed = tools.call("task_list", serde_json::json!({ "task_id": review }));
    let rows: serde_json::Value =
        serde_json::from_str(listed["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(rows[0]["reviews"].as_str(), Some(work.as_str()));
    let mut reviewer_tools = Tools::open(
        &beta
            .node
            .mesh
            .socket_path(&agora_core::AgentId::new(reviewer.agent_id)),
    );
    let report = reviewer_tools.call(
        "task_complete",
        serde_json::json!({ "task_id": review, "summary": "reviewed" }),
    );
    assert_ne!(report["isError"], true, "{report}");
    assert!(served
        .card(work_title)
        .unwrap()
        .review
        .is_some_and(|review| review.state() == v1::TaskReviewState::Pending));
    assert!(linked()
        .unwrap()
        .review
        .is_some_and(|review| review.state() == v1::TaskReviewState::Pending));
    ok(&served.command(
        addr,
        &ca_pem,
        Cmd::TaskReviewDecide(v1::TaskReviewDecide {
            project_id: project.into(),
            task_id: work.clone(),
            report_revision: 1,
            decision: v1::TaskReviewDecision::Accept as i32,
        }),
    ));
    let work = served.card(work_title).unwrap();
    let review = linked().unwrap();
    assert!(
        work.done && review.done,
        "one owner decision finishes both cards"
    );
    let (a, b) = (work.review.unwrap(), review.review.unwrap());
    assert_eq!(
        (a.state(), b.state()),
        (v1::TaskReviewState::Accepted, v1::TaskReviewState::Accepted)
    );
    assert_eq!(a.reviewer_id, "owner");
    assert_eq!(a.reviewer_id, b.reviewer_id);
    assert_eq!(a.decided_at_ms, b.decided_at_ms);
    drop(reviewer_tools);

    drop(tools);
    served.end();
    drop((alpha, beta));
    drop(holders);
    let _ = std::fs::remove_dir_all(&home);
}
