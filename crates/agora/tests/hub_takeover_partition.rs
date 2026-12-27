//! ADR-0086 step 3, the partition tests (docs/design/hub-takeover.md section 4) with real hubs and nodes over mTLS in one process, and
//! `agora-fake-agent` as the agent that must keep running throughout:
//! - P1: hub A is stopped; B takes over from A's export with its own CA; node N follows the record (as a FIND would hand it), reaches
//!   B with its certificate of A's CA (a known (serial, key) pair), renews there, and its agent never stopped.
//! - P2 and P3: A comes back on its address while B serves (both serve: the bounded window); N2, a machine that was away, is on A at
//!   epoch 1. N tells A over its proof-only connection; A steps down, hands N2 the record, and N2 follows to B.
//! - P3 over a literal cut: A keeps running while a relay cuts N's link to it; both hubs serve until the link heals and N's notify
//!   reaches A, which then steps down and hands N2 the record.
//! - P4 and P5: a second record of the same epoch (a conflict), one signed by a stranger, a FIND answer that points at junk, and a
//!   certificate minted with A's CA key for a real serial and another key change nothing.
//! - P6 (`agora node follow` off the LAN) is `node_follow.rs`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_hub::ca::{new_device_request, Ca};
use agora_hub::enroll::{Enrollment, Lockout};
use agora_hub::hub::Hub;
use agora_hub::server::{self, ClientAuth, ServerState};
use agora_hub::store::SqliteStore;
use agora_hub::tls;
use agora_node::control::Client;
use agora_node::uplink_client::{spawn, HubLink};
use agora_protocol::handshake::Support;
use agora_protocol::v1::{self, command_request::Command as Cmd, HubRecord};

struct Tokens;

impl ClientAuth for Tokens {
    fn check(&self, t: &str) -> bool {
        t == "client-token"
    }
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agora-takeover-e2e-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn wait(what: &str, within: Duration, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + within;
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// What one cut relay did with each connection (t-2205), kept only to be printed beside its test's notify timeout. The first
/// [`TRACE_KEPT`] entries are kept (the cut, the heal and the first connections after it tell the most) and the rest only counted.
#[derive(Clone)]
struct RelayTrace {
    start: Instant,
    entries: Arc<std::sync::Mutex<(Vec<String>, usize)>>,
}

const TRACE_KEPT: usize = 300;

impl RelayTrace {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            entries: Arc::default(),
        }
    }

    fn add(&self, line: String) {
        let at = self.start.elapsed();
        if let Ok(mut t) = self.entries.lock() {
            if t.0.len() < TRACE_KEPT {
                t.0.push(format!("+{at:?} {line}"));
            } else {
                t.1 += 1;
            }
        }
    }

    fn print(&self) {
        if let Ok(t) = self.entries.lock() {
            for line in &t.0 {
                eprintln!("cut relay {line}");
            }
            eprintln!("cut relay: {} later entries not kept", t.1);
        }
    }
}

/// Runs the proof-only notify's passes until it has told the old hub (epoch `epoch`), as the node's own loop would, each pass a fresh
/// hour (its once-an-hour memory cleared). One pass can miss under load (a dial that times out), so a single pass is not the test.
/// `relay`: the cut relay the notify goes through, whose trace is printed on a timeout.
fn notify_until_done(
    rt: &tokio::runtime::Runtime,
    link: &HubLink,
    data: &std::path::Path,
    epoch: u64,
    within: Duration,
    relay: Option<&Cut>,
) {
    let started = Instant::now();
    let mut passes = Vec::new();
    loop {
        let pass_started = Instant::now();
        let mut attempts = std::collections::HashMap::new();
        let outcomes = rt.block_on(agora_node::hub_notify::pass(link, &mut attempts));
        let pass_finished = Instant::now();
        if agora_node::hub_notify::done(data, epoch) {
            return;
        }
        passes.push((pass_started, pass_finished, attempts, outcomes));
        if started.elapsed() >= within {
            for (index, (begin, end, attempts, outcomes)) in passes.into_iter().enumerate() {
                let mut attempts: Vec<_> = attempts.into_iter().collect();
                attempts.sort_unstable_by_key(|(_, attempt)| attempt.started);
                let targets: Vec<_> = attempts
                    .iter()
                    .enumerate()
                    .map(|(index, (url, attempted_at))| {
                        let next = attempts
                            .get(index + 1)
                            .map_or(end, |(_, next)| next.started);
                        format!("{url} ({:?})", next.duration_since(attempted_at.started))
                    })
                    .collect();
                eprintln!(
                    "proof-only notify pass {} at +{:?}: pending after {:?}, targets {targets:?}, outcomes {outcomes:?}",
                    index + 1,
                    begin.duration_since(started),
                    end.duration_since(begin),
                );
            }
            if let Some(relay) = relay {
                relay.trace.print();
            }
            panic!("timed out waiting for the proof-only notify to tell the old hub");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A hub serving on `port` (0: any): its CA, also trusting `previous_ca` for client certificates (a hub that took over).
struct HubProc {
    rt: tokio::runtime::Runtime,
    state: Arc<ServerState>,
    addr: SocketAddr,
}

fn start_hub(store: SqliteStore, ca: Ca, previous_ca: Option<&str>, port: u16) -> HubProc {
    let (cert, key) = ca.issue_server(&["localhost".to_string()]).unwrap();
    let roots = match previous_ca {
        Some(p) => format!("{}\n{p}", ca.cert_pem()),
        None => ca.cert_pem().to_string(),
    };
    let acceptor = tls::acceptor_with(&cert, &key, &roots, true).unwrap();
    let state = Arc::new(ServerState {
        hub: Arc::new(Hub::open(store).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![
                agora_hub::server::HUB_RECORD_CAPABILITY.into(),
                "enroll.renew".into(),
            ],
            required: vec![],
        },
        ca: Some(ca),
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Tokens),
        assets: None,
        sessions: None,
    });
    let rt = tokio::runtime::Runtime::new().unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    let l = loop {
        match rt.block_on(tokio::net::TcpListener::bind(("127.0.0.1", port))) {
            Ok(l) => break l,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => panic!("listen: {e}"),
        }
    };
    let addr = l.local_addr().unwrap();
    rt.spawn(server::run(l, Arc::clone(&state), Some(acceptor)));
    HubProc { rt, state, addr }
}

impl HubProc {
    fn stop(self) {
        self.rt.shutdown_timeout(Duration::from_secs(2));
    }

    fn online(&self, node: &str) -> bool {
        self.state
            .hub
            .view()
            .0
            .nodes
            .get(node)
            .is_some_and(|n| n.online)
    }

    fn facts(&self, name: &str) {
        let ca_pem = self.state.ca.as_ref().unwrap().cert_pem().to_string();
        let address = format!("localhost:{}", self.addr.port());
        let name = name.to_string();
        self.state.hub.set_record_facts(Box::new(move || {
            Some(agora_hub::hub_record::Facts {
                name: name.clone(),
                addresses: vec![address.clone()],
                ca_pem: ca_pem.clone(),
            })
        }));
    }
}

/// A machine: its node daemon, its link folder (with the renewer, which pins and renews), its uplink.
struct Machine {
    dir: PathBuf,
    data: PathBuf,
    socket: PathBuf,
    node: agora_node::daemon::Node,
    renewer: Arc<agora_node::link_renewal::Renewer>,
    devices: Arc<agora_node::device_trust::DeviceTrust>,
    uplink: Option<agora_node::uplink_client::UplinkHandle>,
}

impl Machine {
    fn start(
        name: &str,
        id: &str,
        url: &str,
        ca_pem: &str,
        cert: &str,
        key: &str,
        owner: &agora_tui::device::Device,
    ) -> Self {
        let dir = tmp(name);
        let data = dir.join("data");
        let link = dir.join("link");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&link).unwrap();
        for (f, text) in [
            ("url", url),
            ("node-id", id),
            ("ca.pem", ca_pem),
            ("cert.pem", cert),
            ("key.pem", key),
        ] {
            std::fs::write(link.join(f), text).unwrap();
        }
        let trusted = data.join(agora_node::approvals::TRUSTED_DEVICES_FILE);
        agora_node::device_trust::confirm(&trusted, &owner.id, &owner.public_key(), true).unwrap();
        let manifests = dir.join("manifests");
        std::fs::create_dir_all(&manifests).unwrap();
        fake_agent_bin::hide_installed_host(&dir, &manifests);
        std::fs::write(
            manifests.join("ad.toml"),
            format!(
                "kind = \"adapted\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\"]\n",
                fake_agent_bin::path_buf().to_string_lossy()
            ),
        )
        .unwrap();
        // A project the agent starts in (a git repository, as the node lists).
        let repo = dir.join("project");
        std::fs::create_dir_all(&repo).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "init",
            ][..],
        ] {
            assert!(std::process::Command::new("git")
                .args(args)
                .current_dir(&repo)
                .status()
                .unwrap()
                .success());
        }
        let socket = dir.join("c.sock");
        let cfg = agora_node::daemon::NodeConfig {
            resume_all: false,
            node_id: id.into(),
            socket: socket.clone(),
            data_dir: data.clone(),
            worktree_root: dir.join("wt"),
            manifests_dir: manifests,
            projects: vec![repo],
            limits: Default::default(),
        };
        let node = agora_node::daemon::Node::start(&cfg).unwrap();
        let renewer = agora_node::link_renewal::Renewer::new(
            link,
            || new_device_request().ok(),
            || Ok(Box::new(()) as Box<dyn std::any::Any + Send>),
        );
        renewer.set_hub_offers(true);
        let devices = Arc::new(agora_node::device_trust::DeviceTrust::new(id, &trusted));
        let mut m = Machine {
            dir,
            data,
            socket,
            node,
            renewer,
            devices,
            uplink: None,
        };
        m.connect(url, ca_pem, cert, key);
        m
    }

    fn link(&self, url: &str, ca_pem: &str, cert: &str, key: &str) -> HubLink {
        HubLink {
            shared: None,
            mesh_out: None,
            url: url.into(),
            ca_pem: ca_pem.into(),
            cert_pem: cert.into(),
            key_pem: key.into(),
            commands: Some(self.socket.clone()),
            grants: Some(Arc::clone(&self.node.grants)),
            mesh: None,
            devices: Some(Arc::clone(&self.devices)),
            state_dir: Some(self.data.clone()),
            certs: Some(self.renewer.clone()),
            spawner: None,
            holder_confined: None,
        }
    }

    fn connect(&mut self, url: &str, ca_pem: &str, cert: &str, key: &str) {
        self.uplink = Some(
            spawn(
                Arc::clone(&self.node.events),
                self.link(url, ca_pem, cert, key),
            )
            .unwrap(),
        );
    }

    fn place(&self) -> agora_node::hub_record::Place {
        agora_node::hub_record::Place {
            dir: self.data.clone(),
            ca_pem: std::fs::read_to_string(self.dir.join("link").join("ca.pem")).unwrap(),
            pin: Some(self.renewer.clone()),
        }
    }

    fn epoch(&self) -> u64 {
        agora_node::hub_record::epoch(&self.data)
    }
}

fn register_owner(hub: &Hub, device: &agora_tui::device::Device) {
    let at = server::now_ms();
    agora_hub::devices::Devices::new(hub.store())
        .register("owner", &device.registration("Terminal", at).unwrap(), at)
        .unwrap();
}

fn signed(device: &agora_tui::device::Device, mut r: HubRecord) -> HubRecord {
    r.signer_device_id = device.id.clone();
    r.signature = device
        .sign(&agora_protocol::hub_record::signed_message(&r))
        .unwrap();
    r
}

fn enroll(store: &SqliteStore, ca: &Ca, id: &str) -> (String, String) {
    let mut e = Enrollment::new(store);
    let code = e.create_code(server::now_ms()).unwrap();
    let (key, csr) = new_device_request().unwrap();
    (
        e.redeem(ca, &code, id, &csr, server::now_ms())
            .unwrap()
            .cert_pem,
        key,
    )
}

fn prompt(m: &Machine, agent: &str) -> bool {
    Client::connect(&m.socket)
        .unwrap()
        .call(Cmd::AgentPrompt(v1::AgentPrompt {
            attachment_ids: Vec::new(),
            agent_id: agent.into(),
            text: "still there".into(),
        }))
        .unwrap()
        .is_ok()
}

#[test]
fn a_takeover_with_real_hubs_moves_every_machine_and_no_agent_stops() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let root = tmp("world");
    let (owner, _) = agora_tui::device::Device::generate().unwrap();
    // Hub A, its record of epoch 1, and its two machines.
    let ca_a = Ca::generate("blackview").unwrap();
    let ca_a_pem = ca_a.cert_pem().to_string();
    let ca_a_key = ca_a.key_pem();
    let db_a = root.join("a.db");
    let store_a = SqliteStore::open(&db_a).unwrap();
    let (n_cert, n_key) = enroll(&store_a, &ca_a, "laptop");
    let (n2_cert, n2_key) = enroll(&store_a, &ca_a, "desk");
    let a = start_hub(store_a, ca_a, None, 0);
    let a_port = a.addr.port();
    a.facts("blackview");
    register_owner(&a.state.hub, &owner);
    let draft = |hub: &Hub| {
        let facts = hub.record_facts().unwrap();
        HubRecord {
            group_id: hub.group_id().unwrap(),
            epoch: 1,
            serial: 1,
            hub_name: facts.name.clone(),
            addresses: facts.addresses.clone(),
            ca_fingerprint: agora_hub::hub_record::ca_fingerprint(&facts.ca_pem).unwrap(),
            ca_cert_pem: facts.ca_pem,
            issued_at_ms: server::now_ms(),
            ..Default::default()
        }
    };
    let first = signed(&owner, draft(&a.state.hub));
    a.state
        .hub
        .publish_hub_record(first.clone(), server::now_ms())
        .unwrap();
    let url_a = format!("wss://localhost:{a_port}");
    let mut n = Machine::start(
        "laptop", "laptop", &url_a, &ca_a_pem, &n_cert, &n_key, &owner,
    );
    let mut n2 = Machine::start("desk", "desk", &url_a, &ca_a_pem, &n2_cert, &n2_key, &owner);
    let within = Duration::from_secs(60);
    wait("both machines on A", within, || {
        a.online("laptop") && a.online("desk")
    });
    wait("both machines to keep A's record", within, || {
        n.epoch() == 1 && n2.epoch() == 1
    });
    // N runs an agent that must never stop.
    let started = Client::connect(&n.socket)
        .unwrap()
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "adapted".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
        panic!("not started");
    };
    let agent = s.agent_id;
    assert!(prompt(&n, &agent));

    // P1: A's export, N2 away, A stopped.
    let export = root.join("a.export");
    a.state.hub.store().export_to(&export).unwrap();
    n2.uplink = None;
    a.stop();
    // B takes over from the export with its own CA (trusting A's for (serial, key) pairs, as Leaf::with_previous_ca does).
    let db_b = root.join("b.db");
    std::fs::copy(&export, &db_b).unwrap();
    let ca_b = Ca::generate("mac").unwrap();
    let ca_b_pem = ca_b.cert_pem().to_string();
    let b = start_hub(SqliteStore::open(&db_b).unwrap(), ca_b, Some(&ca_a_pem), 0);
    b.facts("mac");
    let mut takeover = draft(&b.state.hub);
    takeover.epoch = 2;
    takeover.previous_record_hash = agora_hub::hub_record::record_hash(&first);
    let takeover = signed(&owner, takeover);
    b.state.hub.take_over(&takeover, server::now_ms()).unwrap();
    // N is handed B's record (what a FIND and the gated fetch give it, tested end to end in hub_find.rs) and follows it.
    assert!(matches!(
        agora_node::hub_record::offer(&n.place(), &n.devices, &takeover, server::now_ms()),
        Ok(agora_node::hub_record::Taken::New { new_ca: true, .. })
    ));
    assert_eq!(
        std::fs::read_to_string(n.dir.join("link").join("ca.pem")).unwrap(),
        ca_b_pem
    );
    wait(
        "N on B with its certificate of A's CA",
        Duration::from_secs(120),
        || b.online("laptop"),
    );
    assert!(
        prompt(&n, &agent),
        "the agent kept running through the takeover"
    );

    // P2 and P3: A comes back on its address while B serves; N2, away until now, comes back to A at epoch 1. Both hubs serve.
    let a = start_hub(
        SqliteStore::open(&db_a).unwrap(),
        Ca::from_pem(&ca_a_pem, &ca_a_key).unwrap(),
        None,
        a_port,
    );
    n2.connect(&url_a, &ca_a_pem, &n2_cert, &n2_key);
    wait("N2 on A, the window", within, || a.online("desk"));
    assert!(b.online("laptop"), "both hubs serve until A learns");
    // N tells A over its proof-only connection (before it renews: A knows its certificate).
    let link = n.link(&url_a, &ca_b_pem, &n_cert, &n_key);
    let rt = tokio::runtime::Runtime::new().unwrap();
    notify_until_done(&rt, &link, &n.data, 2, within, None);
    assert_eq!(a.state.hub.superseded(), Some(takeover.clone()));
    // A handed N2 the record: N2 follows to B, with its certificate of A's CA.
    wait("N2 to follow the takeover", within, || n2.epoch() == 2);
    wait("N2 on B", Duration::from_secs(120), || b.online("desk"));
    assert!(prompt(&n, &agent));

    // N renews at B (its folder's url is B's now): a certificate of B's CA. A hub issues one certificate per machine per hour
    // (ADR-0085), and N was enrolled a moment ago in this test: its enrolment is moved two hours back.
    rusqlite::Connection::open(&db_b)
        .unwrap()
        .execute(
            "UPDATE devices SET enrolled_ms = enrolled_ms - 7200000 WHERE node_id = 'laptop'",
            [],
        )
        .unwrap();
    assert_eq!(
        n.renewer.tick().0,
        agora_node::link_renewal::Outcome::Renewed
    );
    let renewed = std::fs::read_to_string(n.dir.join("link").join("cert.pem")).unwrap();
    assert_eq!(
        agora_node::cert_renew::issued_by(&renewed, &ca_b_pem),
        Some(true)
    );

    // P4 and P5: nothing moves N off B.
    let mut twin = takeover.clone();
    twin.hub_name = "impostor".into();
    let twin = signed(&owner, twin);
    assert_eq!(
        agora_node::hub_record::offer(&n.place(), &n.devices, &twin, server::now_ms())
            .unwrap_err()
            .code,
        agora_protocol::ErrorCode::HubRecordConflict
    );
    let (stranger, _) = agora_tui::device::Device::generate().unwrap();
    let mut forged = takeover.clone();
    forged.epoch = 3;
    let forged = signed(&stranger, forged);
    assert_eq!(
        agora_node::hub_record::offer(&n.place(), &n.devices, &forged, server::now_ms())
            .unwrap_err()
            .code,
        agora_protocol::ErrorCode::HubRecordUntrusted
    );
    // A FIND answer pointing at junk (a socket that answers garbage): nothing taken.
    let junk = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let junk_at = junk.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for s in junk.incoming().flatten() {
            use std::io::Write;
            let mut s = s;
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\n\r\nnot tls at all");
        }
    });
    let found = junk_at.clone();
    agora_node::hub_find::set_finder(Box::new(move |_, _| vec![found.clone()]));
    assert!(!agora_node::hub_find::look(
        &n.place(),
        &n.devices,
        server::now_ms()
    ));
    assert_eq!(
        agora_node::hub_record::read(&n.data),
        Some(takeover.clone())
    );
    // A certificate minted with A's CA key for N2's real serial and another key: B refuses it.
    assert!(refused_by(&b, &ca_a_pem, &ca_a_key, &n2_cert, &ca_b_pem));
    assert!(b.online("laptop") && prompt(&n, &agent));
    // ADR-0212: a takeover the owner signed is the same Agora: each machine's event log went on, and belongs to B now.
    let b_mark = agora_hub::hub_record::ca_fingerprint(&ca_b_pem).unwrap();
    for m in [&n, &n2] {
        let events = m.data.join("events");
        let names = std::fs::read_dir(&events).unwrap();
        let names = names.map(|e| e.unwrap().file_name().into_string().unwrap());
        assert_eq!(names.filter(|n| n.starts_with("events.hub-")).count(), 0);
        let whose = std::fs::read_to_string(events.join("hub-ca")).unwrap();
        assert_eq!(whose.lines().next(), Some(b_mark.as_str()));
    }

    n.uplink = None;
    n2.uplink = None;
    a.stop();
    b.stop();
    // The machines' own folders sit beside the root (`tmp`): they go too, once each node has ended and holds no file open.
    let homes = [n.dir.clone(), n2.dir.clone()];
    drop(n);
    drop(n2);
    for d in homes.iter().chain([&root]) {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// A machine that followed a takeover of its Agora joins another one (another owner, another group, a CA of its own): t-15485: before,
/// the kept hub record pinned the old CA again and the machine reached neither. It stays where the person joined it, there and back.
#[test]
fn a_machine_that_followed_a_takeover_can_join_another_agora() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let root = tmp("leaves");
    let (owner, _) = agora_tui::device::Device::generate().unwrap();
    let hub = |name: &str| {
        let ca = Ca::generate(name).unwrap();
        let store = SqliteStore::open(&root.join(format!("{name}.db"))).unwrap();
        let (cert, key) = enroll(&store, &ca, "laptop");
        let pem = ca.cert_pem().to_string();
        let h = start_hub(store, ca, None, 0);
        h.facts(name);
        (h, pem, cert, key)
    };
    // The hub that took over its first Agora, at epoch 2.
    let (old, old_ca, cert, key) = hub("old");
    register_owner(&old.state.hub, &owner);
    let facts = old.state.hub.record_facts().unwrap();
    let before_ca = Ca::generate("before").unwrap().cert_pem().to_string();
    let record = |epoch: u64, ca: &str, before: String| {
        signed(
            &owner,
            HubRecord {
                group_id: old.state.hub.group_id().unwrap(),
                epoch,
                serial: 1,
                hub_name: facts.name.clone(),
                addresses: facts.addresses.clone(),
                ca_fingerprint: agora_hub::hub_record::ca_fingerprint(ca).unwrap(),
                ca_cert_pem: ca.to_string(),
                previous_record_hash: before,
                issued_at_ms: server::now_ms(),
                ..Default::default()
            },
        )
    };
    let first = record(1, &before_ca, String::new());
    let takeover = record(2, &old_ca, agora_hub::hub_record::record_hash(&first));
    old.state
        .hub
        .publish_hub_record(first, server::now_ms())
        .unwrap();
    old.state
        .hub
        .take_over(&takeover, server::now_ms())
        .unwrap();
    let old_url = format!("wss://localhost:{}", old.addr.port());
    let mut m = Machine::start("leaver", "laptop", &old_url, &old_ca, &cert, &key, &owner);
    let within = Duration::from_secs(60);
    wait("the machine at epoch 2", within, || {
        old.online("laptop") && m.epoch() == 2
    });
    let link = m.dir.join("link");
    let put = |url: &str, ca: &str, cert: &str, key: &str| {
        for (f, text) in [
            ("url", url),
            ("ca.pem", ca),
            ("cert.pem", cert),
            ("key.pem", key),
        ] {
            std::fs::write(link.join(f), text).unwrap();
        }
    };
    let pinned = || std::fs::read_to_string(link.join("ca.pem")).unwrap();
    // The person joins another Agora with a version that leaves the kept record in place: the next dial sets it aside.
    m.uplink = None;
    let (new, new_ca, new_cert, new_key) = hub("new");
    let new_url = format!("wss://localhost:{}", new.addr.port());
    put(&new_url, &new_ca, &new_cert, &new_key);
    std::fs::remove_file(m.data.join(agora_node::hub_record::FROM_FILE)).unwrap();
    m.connect(&new_url, &new_ca, &new_cert, &new_key);
    wait("the machine where it joined", within, || {
        new.online("laptop")
    });
    assert_eq!(pinned(), new_ca);
    assert_eq!(std::fs::read_to_string(link.join("url")).unwrap(), new_url);
    assert_eq!(m.epoch(), 0, "its Hello says no epoch");
    assert_eq!(agora_node::hub_record::left(&m.data).len(), 1);
    let claim = |h: &HubProc| {
        use agora_hub::store::EventStore;
        let store = h.state.hub.store();
        store.setting("hub.newer_epoch_claim").unwrap()
    };
    assert_eq!(claim(&new), None);
    // Back to the first Agora, as `agora join` does it: it offers its record again and the machine takes it.
    m.uplink = None;
    let data = m.data.clone();
    let leave = |ca: &str, secs: u64| {
        use agora_node::hub_record::{hold, leave_for, LOCK_WAIT};
        leave_for(&data, ca, secs, Some(&hold(&data, LOCK_WAIT).unwrap()))
    };
    leave(&old_ca, 1).unwrap();
    put(&old_url, &old_ca, &cert, &key);
    m.connect(&old_url, &old_ca, &cert, &key);
    wait("the machine back at epoch 2", within, || {
        old.online("laptop") && m.epoch() == 2
    });
    // And away again, as `agora join` does it.
    m.uplink = None;
    wait("the machine gone from the new hub", within, || {
        !new.online("laptop")
    });
    let kept = leave(&new_ca, 2).unwrap();
    put(&new_url, &new_ca, &new_cert, &new_key);
    m.connect(&new_url, &new_ca, &new_cert, &new_key);
    wait("the machine at the other hub again", within, || {
        new.online("laptop")
    });
    assert_eq!((m.epoch(), claim(&new)), (0, None));
    // What the epoch would have done there: a machine that says it is told that hub is superseded.
    m.uplink = None;
    let mut said = agora_node::hub_record::read_file(&kept.unwrap()).unwrap();
    said.ca_fingerprint = agora_hub::hub_record::ca_fingerprint(&new_ca).unwrap();
    said.ca_cert_pem = new_ca.clone();
    agora_node::hub_record::keep(&m.data, &said, &new_ca).unwrap();
    m.connect(&new_url, &new_ca, &new_cert, &new_key);
    wait("the new hub to hear of an epoch", within, || {
        claim(&new).is_some()
    });
    m.uplink = None;
    old.stop();
    new.stop();
    let home = m.dir.clone();
    drop(m);
    for d in [&home, &root] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// A TCP relay in front of hub A for one machine's path, which can be cut while A keeps running: cut, it ends every connection it
/// carries and drops each new one at once (what a pulled cable or a dead switch port does to a machine's link); healed, it carries
/// again. Not a restart: A never stops.
struct Cut {
    addr: SocketAddr,
    down: Arc<std::sync::atomic::AtomicBool>,
    generation: Arc<std::sync::atomic::AtomicU64>,
    trace: RelayTrace,
}

impl Cut {
    fn new(to: SocketAddr) -> Self {
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let down = Arc::new(AtomicBool::new(false));
        let generation = Arc::new(AtomicU64::new(0));
        let (d, g) = (Arc::clone(&down), Arc::clone(&generation));
        let port = addr.port();
        let trace = RelayTrace::new();
        let t = trace.clone();
        std::thread::spawn(move || {
            for inbound in l.incoming() {
                let inbound = match inbound {
                    Ok(i) => i,
                    Err(e) => {
                        t.add(format!("{port}: accept failed: {e:?}"));
                        continue;
                    }
                };
                let peer = inbound.peer_addr().ok();
                if d.load(SeqCst) {
                    t.add(format!("{port}: {peer:?} dropped (cut)"));
                    drop(inbound);
                    continue;
                }
                let dialled = Instant::now();
                let outbound = match std::net::TcpStream::connect(to) {
                    Ok(o) => o,
                    Err(e) => {
                        t.add(format!(
                            "{port}: {peer:?} dropped, {to} not reached in {:?}: {e:?}",
                            dialled.elapsed()
                        ));
                        continue;
                    }
                };
                let at = g.load(SeqCst);
                t.add(format!(
                    "{port}: {peer:?} relayed to {to} (generation {at}, connected in {:?})",
                    dialled.elapsed()
                ));
                for (from, into) in [
                    (inbound.try_clone().unwrap(), outbound.try_clone().unwrap()),
                    (outbound, inbound),
                ] {
                    let g = Arc::clone(&g);
                    let t = t.clone();
                    std::thread::spawn(move || {
                        let way =
                            format!("{:?} -> {:?}", from.peer_addr().ok(), into.peer_addr().ok());
                        let (bytes, end) = Self::pump(from, into, &g, at);
                        t.add(format!("{port}: {way}: {bytes} bytes, then {end}"));
                    });
                }
            }
        });
        Self {
            addr,
            down,
            generation,
            trace,
        }
    }

    fn pump(
        mut from: std::net::TcpStream,
        mut into: std::net::TcpStream,
        generation: &std::sync::atomic::AtomicU64,
        at: u64,
    ) -> (usize, String) {
        use std::io::{ErrorKind, Read, Write};
        use std::sync::atomic::Ordering::SeqCst;
        from.set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let mut buf = [0u8; 16 * 1024];
        let mut bytes = 0;
        let mut end = String::from("cut");
        while generation.load(SeqCst) == at {
            match from.read(&mut buf) {
                Ok(0) => {
                    end = "end of stream".into();
                    break;
                }
                Ok(n) => match into.write_all(&buf[..n]) {
                    Ok(()) => bytes += n,
                    Err(e) => {
                        end = format!("write failed: {e:?}");
                        break;
                    }
                },
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(e) => {
                    end = format!("read failed: {e:?}");
                    break;
                }
            }
        }
        let _ = from.shutdown(std::net::Shutdown::Both);
        let _ = into.shutdown(std::net::Shutdown::Both);
        (bytes, end)
    }

    fn cut(&self) {
        use std::sync::atomic::Ordering::SeqCst;
        self.trace.add(format!("{}: cut", self.addr.port()));
        self.down.store(true, SeqCst);
        self.generation.fetch_add(1, SeqCst);
    }

    fn heal(&self) {
        self.trace.add(format!("{}: healed", self.addr.port()));
        self.down.store(false, std::sync::atomic::Ordering::SeqCst);
    }

    fn url(&self) -> String {
        format!("wss://localhost:{}", self.addr.port())
    }
}

/// P3 over a literal cut (the follow-up "P3 with a literal proxy cut"): hub A **keeps running** while the link between A and machine N
/// is cut by a relay, as a partition is; N2 stays on A through its own path. B takes over from A's export; N follows to B. Both hubs
/// serve while the cut lasts: N's proof-only notify cannot reach A, so A goes on serving N2 at epoch 1 and has not stepped down. When
/// the link heals, N's notify reaches A, A steps down and hands N2 the record, and N2 follows to B. N's agent never stops.
#[test]
fn over_a_cut_with_the_old_hub_running_both_serve_until_the_link_heals() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let root = tmp("cut");
    let (owner, _) = agora_tui::device::Device::generate().unwrap();
    let ca_a = Ca::generate("blackview").unwrap();
    let ca_a_pem = ca_a.cert_pem().to_string();
    let db_a = root.join("a.db");
    let store_a = SqliteStore::open(&db_a).unwrap();
    let (n_cert, n_key) = enroll(&store_a, &ca_a, "laptop");
    let (n2_cert, n2_key) = enroll(&store_a, &ca_a, "desk");
    let a = start_hub(store_a, ca_a, None, 0);
    // Each machine reaches A through a path of its own; A's record names N's path, so everything N knows of A goes through the cut.
    let to_n = Cut::new(a.addr);
    let to_n2 = Cut::new(a.addr);
    {
        let ca_pem = ca_a_pem.clone();
        let address = format!("localhost:{}", to_n.addr.port());
        a.state.hub.set_record_facts(Box::new(move || {
            Some(agora_hub::hub_record::Facts {
                name: "blackview".into(),
                addresses: vec![address.clone()],
                ca_pem: ca_pem.clone(),
            })
        }));
    }
    register_owner(&a.state.hub, &owner);
    let draft = |hub: &Hub, epoch: u64| {
        let facts = hub.record_facts().unwrap();
        HubRecord {
            group_id: hub.group_id().unwrap(),
            epoch,
            serial: 1,
            hub_name: facts.name.clone(),
            addresses: facts.addresses.clone(),
            ca_fingerprint: agora_hub::hub_record::ca_fingerprint(&facts.ca_pem).unwrap(),
            ca_cert_pem: facts.ca_pem,
            issued_at_ms: server::now_ms(),
            ..Default::default()
        }
    };
    let first = signed(&owner, draft(&a.state.hub, 1));
    a.state
        .hub
        .publish_hub_record(first.clone(), server::now_ms())
        .unwrap();
    let n = Machine::start(
        "cut-laptop",
        "laptop",
        &to_n.url(),
        &ca_a_pem,
        &n_cert,
        &n_key,
        &owner,
    );
    let n2 = Machine::start(
        "cut-desk",
        "desk",
        &to_n2.url(),
        &ca_a_pem,
        &n2_cert,
        &n2_key,
        &owner,
    );
    let within = Duration::from_secs(60);
    wait("both machines on A", within, || {
        a.online("laptop") && a.online("desk")
    });
    wait("both machines to keep A's record", within, || {
        n.epoch() == 1 && n2.epoch() == 1
    });
    let started = Client::connect(&n.socket)
        .unwrap()
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "adapted".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
        panic!("not started");
    };
    let agent = s.agent_id;
    assert!(prompt(&n, &agent));

    // The cut: N and A cannot reach each other; A runs on, with N2.
    to_n.cut();
    let export = root.join("a.export");
    a.state.hub.store().export_to(&export).unwrap();
    let db_b = root.join("b.db");
    std::fs::copy(&export, &db_b).unwrap();
    let ca_b = Ca::generate("mac").unwrap();
    let ca_b_pem = ca_b.cert_pem().to_string();
    let b = start_hub(SqliteStore::open(&db_b).unwrap(), ca_b, Some(&ca_a_pem), 0);
    b.facts("mac");
    let mut takeover = draft(&b.state.hub, 2);
    takeover.previous_record_hash = agora_hub::hub_record::record_hash(&first);
    let takeover = signed(&owner, takeover);
    b.state.hub.take_over(&takeover, server::now_ms()).unwrap();
    assert!(matches!(
        agora_node::hub_record::offer(&n.place(), &n.devices, &takeover, server::now_ms()),
        Ok(agora_node::hub_record::Taken::New { new_ca: true, .. })
    ));
    wait("N on B", Duration::from_secs(120), || b.online("laptop"));
    assert!(
        prompt(&n, &agent),
        "the agent kept running through the takeover"
    );

    // While the cut lasts both hubs serve: N's proof-only notify cannot reach A (its record's address and its link's URL are both the
    // cut path), so A has not stepped down and N2 is still on A at epoch 1.
    let link = n.link(&to_n.url(), &ca_b_pem, &n_cert, &n_key);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mut last = std::collections::HashMap::new();
    rt.block_on(agora_node::hub_notify::pass(&link, &mut last));
    assert!(
        !agora_node::hub_notify::done(&n.data, 2),
        "nothing reached A"
    );
    assert_eq!(a.state.hub.superseded(), None, "A has not stepped down");
    assert!(a.online("desk") && n2.epoch() == 1, "N2 is on A at epoch 1");
    assert!(b.online("laptop"), "both hubs serve while the cut lasts");

    // The link heals. The notify tries each address at most once an hour, so the next pass is the one an hour later.
    to_n.heal();
    notify_until_done(&rt, &link, &n.data, 2, within, Some(&to_n));
    assert_eq!(a.state.hub.superseded(), Some(takeover.clone()));
    wait("N2 to follow the takeover", within, || n2.epoch() == 2);
    wait("N2 on B", Duration::from_secs(120), || b.online("desk"));
    assert!(prompt(&n, &agent), "the agent kept running throughout");

    drop(to_n2);
    let (mut n, mut n2) = (n, n2);
    n.uplink = None;
    n2.uplink = None;
    a.stop();
    b.stop();
    // The machines' own folders sit beside the root (`tmp`): they go too, once each node has ended and holds no file open.
    let homes = [n.dir.clone(), n2.dir.clone()];
    drop(n);
    drop(n2);
    for d in homes.iter().chain([&root]) {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// Connects to `b` with a certificate made with A's CA key carrying the serial of `real_cert` and a fresh key, and says whether B
/// refused it: the connection ends without a `Welcome`.
fn refused_by(b: &HubProc, ca_pem: &str, ca_key: &str, real_cert: &str, trust: &str) -> bool {
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
    let der = CertificateDer::pem_slice_iter(real_cert.as_bytes())
        .next()
        .unwrap()
        .unwrap();
    let id = agora_hub::tls::identity(Some(std::slice::from_ref(&der))).unwrap();
    let serial: Vec<u8> = (0..id.serial_hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&id.serial_hex[i..i + 2], 16).unwrap())
        .collect();
    let node = id.node_id;
    let issuer_key = rcgen::KeyPair::from_pem(ca_key).unwrap();
    let issuer = rcgen::Issuer::from_ca_cert_pem(ca_pem, issuer_key).unwrap();
    let key = rcgen::KeyPair::generate().unwrap();
    let mut p = rcgen::CertificateParams::default();
    let mut dn = rcgen::DistinguishedName::new();
    dn.push(rcgen::DnType::CommonName, node);
    p.distinguished_name = dn;
    p.serial_number = Some(rcgen::SerialNumber::from_slice(&serial));
    p.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ClientAuth];
    let forged = p.signed_by(&key, &issuer).unwrap().pem();
    let addr = b.addr;
    let trust = trust.to_string();
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async move {
        let mut roots = rustls::RootCertStore::empty();
        for c in CertificateDer::pem_slice_iter(trust.as_bytes()) {
            roots.add(c.unwrap()).unwrap();
        }
        let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_client_auth_cert(
            CertificateDer::pem_slice_iter(forged.as_bytes())
                .collect::<Result<_, _>>()
                .unwrap(),
            PrivateKeyDer::from_pem_slice(key.serialize_pem().as_bytes()).unwrap(),
        )
        .unwrap();
        let tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
        let Ok(tls) = tokio_rustls::TlsConnector::from(Arc::new(cfg))
            .connect(ServerName::try_from("localhost").unwrap(), tcp)
            .await
        else {
            return true;
        };
        let Ok(mut c) =
            agora_protocol::ws::connect(tls, &format!("wss://localhost:{}", addr.port())).await
        else {
            return true;
        };
        let hello = v1::Hello {
            role: v1::Role::Node as i32,
            protocol_generations: vec![1],
            ..Default::default()
        };
        use prost::Message;
        let _ = c
            .send(&agora_protocol::Frame {
                stream_id: agora_protocol::frame::STREAM_CONTROL,
                kind: agora_protocol::frame::kinds::HELLO,
                seq: None,
                payload: hello.encode_to_vec(),
            })
            .await;
        // Refused: the hub ends the connection at once (an unknown pair is not served), with no `Welcome`.
        match tokio::time::timeout(Duration::from_secs(10), c.recv()).await {
            Ok(Ok(Some(f))) => f.kind != agora_protocol::frame::kinds::WELCOME,
            Ok(Ok(None) | Err(_)) => true,
            Err(_) => false,
        }
    })
}
