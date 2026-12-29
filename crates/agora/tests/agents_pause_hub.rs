//! ADR-0210 end to end over a real link: the owner's window asks a real hub (mTLS) to pause the agents of a machine, the machine's node
//! takes it at the owner's signature, the hub's snapshot follows each step, the node starts again, and Resume all brings the agent back.
//! The agent is `agora-fake-agent`, never a real one.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::path::PathBuf;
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
use agora_node::uplink_client::{spawn, HubLink, MeshOut, UplinkHandle};
use agora_protocol::frame::{kinds, STREAM_COMMANDS, STREAM_EVENTS};
use agora_protocol::handshake::{self as hs, Support};
use agora_protocol::pause::{pause_message, resume_message, PauseRequest};
use agora_protocol::v1::{
    self, command_ok::Result as Ok_, command_request::Command as Cmd, command_response,
    AgentsPausePhase as Phase,
};
use agora_protocol::Frame;
use prost::Message;
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

const NODE: &str = "studio";

/// Accepts the test's one signed-in user, the hub's owner.
struct OneUser;

impl ClientAuth for OneUser {
    fn check(&self, t: &str) -> bool {
        t == "client-token"
    }
}

/// Removes its folder last, once the node and the hub have ended.
struct Gone(PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn wait(what: &str, ok: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The owner's device: registered on the hub and trusted by the machine as the owner's.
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

struct Served {
    state: Arc<ServerState>,
    rt: tokio::runtime::Runtime,
}

impl Served {
    fn snapshot(&self) -> v1::Snapshot {
        let (view, pos) = self.state.hub.view();
        server::snapshot_of(&view, pos)
    }

    fn agent(&self, id: &str) -> v1::AgentSnapshot {
        let all = self.snapshot().agents;
        all.into_iter().find(|a| a.agent_id == id).unwrap()
    }

    /// The machine's pauses as a window that opens now gets them.
    fn pauses(&self) -> Vec<v1::AgentsPauseChanged> {
        let all = self.snapshot().nodes;
        let node = all.into_iter().find(|n| n.node_id == NODE);
        node.map(|n| n.agents_pause).unwrap_or_default()
    }

    fn phase(&self) -> Option<Phase> {
        self.pauses().first().map(|p| p.phase())
    }

    /// Whether the hub's event log holds `AgentsPauseChanged { pause_id: id, phase: Done }`: unlike `pauses().is_empty()`, a reconnect
    /// clearing `n.pauses` on `NodeOnline` cannot satisfy this before the node itself has ended the pause.
    fn pause_done(&self, id: &str) -> bool {
        self.state
            .hub
            .store()
            .events_after(0, 100_000)
            .unwrap()
            .into_iter()
            .filter_map(|row| v1::Event::decode(row.payload.as_slice()).ok())
            .any(|e| {
                matches!(
                    e.body,
                    Some(v1::event::Body::AgentsPauseChanged(p))
                        if p.pause_id == id && p.phase() == Phase::Done
                )
            })
    }

    /// One command from the owner's window, and its answer.
    fn command(
        &self,
        addr: std::net::SocketAddr,
        ca_pem: &str,
        target: &str,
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
                target_node: target.into(),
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
}

fn ok(answer: v1::CommandResponse) -> Ok_ {
    match answer.result {
        Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(result),
        })) => result,
        other => panic!("refused: {other:?}"),
    }
}

/// The machine's node and its link to the hub, as a start gives them.
struct Machine {
    node: Node,
    _link: UplinkHandle,
}

struct Again {
    cfg: NodeConfig,
    url: String,
    ca_pem: String,
    cert_pem: String,
    key_pem: String,
}

impl Again {
    fn start(&self) -> Machine {
        let node = Node::start(&self.cfg).unwrap();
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
            grants: Some(Arc::clone(&node.grants)),
            mesh: Some(Arc::clone(&node.mesh)),
            devices: None,
            state_dir: Some(self.cfg.data_dir.clone()),
            certs: None,
            spawner: None,
            holder_confined: None,
        };
        let _link = spawn(Arc::clone(&node.events), link).unwrap();
        Machine { node, _link }
    }
}

fn sha(text: &str) -> [u8; 32] {
    let d = ring::digest::digest(&ring::digest::SHA256, text.as_bytes());
    d.as_ref().try_into().unwrap()
}

#[test]
fn the_owners_window_pauses_a_machine_through_the_hub_and_brings_its_agents_back() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("pause-hub-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("manifests")).unwrap();
    let _gone = Gone(dir.clone());

    // A hub that agrees on what the released one agrees on for this.
    let ca = Ca::generate("hub ca").unwrap();
    let ca_pem = ca.cert_pem().to_string();
    let (cert, key) = ca.issue_server(&["localhost".to_string()]).unwrap();
    let acceptor = tls::acceptor_with(&cert, &key, ca.cert_pem(), true).unwrap();
    let state = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![hs::AGENTS_PAUSE_V1.into()],
            required: vec![],
        },
        ca: Some(Ca::from_pem(ca.cert_pem(), &ca.key_pem()).unwrap()),
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(OneUser),
        assets: None,
        sessions: None,
    });
    let rt = tokio::runtime::Runtime::new().unwrap();
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    rt.spawn(server::run(listener, Arc::clone(&state), Some(acceptor)));
    let hub = Served { state, rt };
    let owner = Device::new();

    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    agora_node::device_trust::confirm(
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        "dev-1",
        &owner.public(),
        true,
    )
    .unwrap();
    let argv = |more: &[&str]| {
        let mut v = vec![fake_agent_bin::path()];
        v.extend(more.iter().map(|s| s.to_string()));
        serde_json::to_string(&v).unwrap()
    };
    std::fs::write(
        dir.join("manifests/probe.toml"),
        format!(
            "kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = {}\n[resume]\nargv = {}\n[session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n",
            argv(&["--probe-directory", &dir.join("start.json").to_string_lossy()]),
            argv(&["--probe-directory", &dir.join("again.json").to_string_lossy(), "--resume", "{session_id}"]),
        ),
    )
    .unwrap();
    let (key_pem, csr) = new_device_request().unwrap();
    let mut e = Enrollment::new(hub.state.hub.store());
    let code = e.create_code(server::now_ms()).unwrap();
    let issued = e.redeem(&ca, &code, NODE, &csr, server::now_ms()).unwrap();
    let again = Again {
        cfg: NodeConfig {
            resume_all: true,
            node_id: NODE.into(),
            socket: dir.join("n.sock"),
            data_dir: data,
            worktree_root: dir.join("worktrees"),
            manifests_dir: fake_agent_bin::guarded_manifests(dir.join("manifests")),
            projects: vec![],
            limits: Default::default(),
        },
        url: format!("wss://localhost:{}", addr.port()),
        ca_pem: ca_pem.clone(),
        cert_pem: issued.cert_pem,
        key_pem,
    };
    let machine = again.start();

    let folder = dir.join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let mut c = Client::connect(machine.node.socket().unwrap()).unwrap();
    let look = Cmd::DirectoryInspect(v1::DirectoryInspect {
        path: folder.to_string_lossy().into_owned(),
        ..Default::default()
    });
    let Some(Ok_::DirectoryInfo(info)) = c.call(look).unwrap().unwrap().result else {
        panic!("no folder");
    };
    let launch = Cmd::AgentLaunch(v1::AgentLaunch {
        path: info.path,
        project_id: info.project_id,
        kind: "probe".into(),
        ..Default::default()
    });
    let Some(Ok_::AgentLaunch(started)) = c.call(launch).unwrap().unwrap().result else {
        panic!("not started");
    };
    // The hub names an agent with its machine.
    let agent = format!("{NODE}/{}", started.agent_id);
    let on_hub = || {
        let all = hub.snapshot().agents;
        all.iter().any(|a| a.agent_id == agent && a.running)
    };
    wait("the agent on the hub", on_hub);
    let offers = || {
        let all = hub.snapshot().nodes;
        let node = all.into_iter().find(|n| n.node_id == NODE);
        node.and_then(|n| n.capabilities)
            .is_some_and(|c| c.names.iter().any(|c| c == hs::AGENTS_PAUSE_V1))
    };
    wait("the machine's offer", offers);

    let window = |cmd: Cmd| hub.command(addr, &ca_pem, NODE, cmd);
    let Ok_::AgentsPausePreview(look) = ok(window(Cmd::AgentsPausePreview(Default::default())))
    else {
        panic!("no preview");
    };
    assert_eq!(look.rows.len(), 1);
    assert!(look.rows[0].can_continue);

    let signed = |nonce: &str, message: &dyn Fn(u64) -> Vec<u8>| {
        let expires_at_ms = server::now_ms() + 60_000;
        Some(v1::DirectoryAuthorization {
            device_id: "dev-1".into(),
            nonce: nonce.into(),
            expires_at_ms,
            signature: owner.sign(&message(expires_at_ms)),
        })
    };
    let nonce = "00112233445566778899aabbccddeeff";
    let mut pause = v1::AgentsPause {
        pause_id: "p-1".into(),
        project_id: String::new(),
        message: "Save your work.".into(),
        off_message: "Go on.".into(),
        wait_ms: 600_000,
        after_restart: v1::AgentsPauseAfterRestart::Wait as i32,
        save_setting: false,
        authorization: None,
    };
    let unsigned = window(Cmd::AgentsPause(pause.clone()));
    assert!(
        !matches!(unsigned.result, Some(command_response::Result::Ok(_))),
        "{unsigned:?}"
    );
    pause.authorization = signed(nonce, &|expires| {
        let request = PauseRequest {
            node_id: NODE,
            pause_id: "p-1",
            project_id: "",
            message_sha256: &sha("Save your work."),
            off_message_sha256: &sha("Go on."),
            wait_ms: 600_000,
            after_restart: v1::AgentsPauseAfterRestart::Wait,
            save_setting: false,
        };
        pause_message(&request, nonce, expires)
    });
    ok(window(Cmd::AgentsPause(pause)));
    wait("the wait on the hub", || {
        hub.phase() == Some(Phase::Waiting)
    });
    ok(window(Cmd::AgentsPauseChange(v1::AgentsPauseChange {
        pause_id: "p-1".into(),
        change: v1::AgentsPauseChangeKind::StopNow as i32,
        wait_ms: 0,
    })));
    wait("the stop on the hub", || {
        hub.phase() == Some(Phase::Paused) && hub.agent(&agent).paused_at_ms > 0
    });
    let is = hub.agent(&agent);
    assert_eq!((is.running, is.pause_id.as_str()), (false, "p-1"));

    // The machine is restarted, for all the hub sees: its node goes and says its paused agents again.
    drop(machine);
    let online = || {
        let all = hub.snapshot().nodes;
        all.iter().any(|n| n.node_id == NODE && n.online)
    };
    wait("the machine gone", || !online());
    let machine = again.start();
    wait("the machine back", online);
    wait("the pause again", || {
        hub.phase() == Some(Phase::Paused) && hub.agent(&agent).paused_at_ms > 0
    });
    assert!(!hub.agent(&agent).running);

    let nonce = "ffeeddccbbaa99887766554433221100";
    let resume = v1::AgentsResume {
        pause_id: "p-1".into(),
        project_id: String::new(),
        authorization: signed(nonce, &|expires| {
            resume_message(NODE, "p-1", "", nonce, expires)
        }),
    };
    ok(window(Cmd::AgentsResume(resume)));
    wait("its return on the hub", || {
        let is = hub.agent(&agent);
        is.running && is.paused_at_ms == 0 && is.pause_id.is_empty()
    });
    wait("the end of the pause on the hub", || {
        hub.pause_done("p-1") && hub.pauses().is_empty()
    });

    // The first request once more, late: it is told how its pause ended, and no second one begins.
    let mut c = Client::connect(machine.node.socket().unwrap()).unwrap();
    let late = Cmd::AgentsPause(v1::AgentsPause {
        pause_id: "p-1".into(),
        message: "Save your work.".into(),
        off_message: "Go on.".into(),
        wait_ms: 600_000,
        ..Default::default()
    });
    let Some(Ok_::AgentsPause(is)) = c.call(late).unwrap().unwrap().result else {
        panic!("no answer");
    };
    assert_eq!(is.phase(), Phase::Done);

    // The same on the machine itself, by the command.
    let agora = |args: &[&str]| {
        let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_agora"));
        c.args(args)
            .arg("--socket")
            .arg(machine.node.socket().unwrap())
            .env("HOME", &dir)
            .env("AGORA_HOME", &dir)
            .env("AGORA_LANG", "en")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        c
    };
    let done = |args: &[&str]| {
        let out = agora(args).output().unwrap();
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        (out.status.code(), text(&out.stdout) + &text(&out.stderr))
    };
    let (code, said) = done(&["agent", "pause", "--all"]);
    assert_eq!(code, Some(2), "{said}");
    assert!(said.contains("Add --yes"), "{said}");
    assert!(said.contains("goes on with its conversation"), "{said}");
    let (code, said) = done(&["agent", "pause", "--project", "no-such", "--yes"]);
    assert_eq!(code, Some(1), "{said}");
    assert!(hub.agent(&agent).running && hub.pauses().is_empty());

    // Cancelled from another terminal: the first command says how it ended and opens no second pause.
    let first = agora(&["agent", "pause", "--all", "--yes"])
        .spawn()
        .unwrap();
    wait("the command's pause", || {
        hub.phase() == Some(Phase::Waiting)
    });
    let id = hub.pauses()[0].pause_id.clone();
    let (code, said) = done(&["agent", "pause", "--cancel", &id]);
    assert_eq!(code, Some(0), "{said}");
    let out = first.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(said.contains("The pause was cancelled."), "{said}");
    wait("no pause", || hub.pauses().is_empty());
    assert!(hub.agent(&agent).running);

    // Stopped from the window: the command says so and ends well.
    let second = agora(&["agent", "pause", "--all", "--yes"])
        .spawn()
        .unwrap();
    wait("the second pause", || hub.phase() == Some(Phase::Waiting));
    ok(window(Cmd::AgentsPauseChange(v1::AgentsPauseChange {
        pause_id: hub.pauses()[0].pause_id.clone(),
        change: v1::AgentsPauseChangeKind::StopNow as i32,
        wait_ms: 0,
    })));
    let out = second.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(out.status.code(), Some(0), "{said}");
    assert!(said.contains("You can restart this machine now."), "{said}");
    wait("the command's stop", || !hub.agent(&agent).running);
    let (code, said) = done(&["agent", "resume", "--paused"]);
    assert_eq!(code, Some(0), "{said}");
    wait("its second return", || hub.agent(&agent).running);
    drop(machine);
}
