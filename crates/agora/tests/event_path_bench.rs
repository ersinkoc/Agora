//! t-16250: benchmark of the event path (docs/design/performance.md, "Before the inbox writer and the two links may sleep on an event").
//! Measurement only, no product code changes:
//! - Delay pass (0.2 ms hub/ack pollers): "The delay of one event" (node record -> hub commit, window WebSocket, node ack; p50/p99/max).
//! - Quiet pass (no pollers): idle CPU ms/s, then per rate: exact WAL commit count (commit-marked frames after `wal_checkpoint(TRUNCATE)`),
//!   exact WAL bytes written per 1,000 events, and net process CPU ms per 1,000 events (`agora_platform::process_cpu_usec`).
//!
//! Run alone in a release build (nothing else heavy on the machine):
//!   cargo test --release -p agora --test event_path_bench -- --ignored --nocapture --test-threads=1
//!
//! Options (environment variables):
//!   EP_AGENTS=0,8,40      agent counts to measure (default: 0,8,40)
//!   EP_LONG=1             longer run: 60 s silence before each single event, 1000 events per burst, 20 events at 1/s
//!   EP_SILENCE_S=N        override silence seconds before each single event (default: 1, or 60 with EP_LONG=1)
//!   EP_SINGLE_REPS=N      number of single-event samples (default: 10)
//!   EP_EVENTS=N           override events per fast burst (default: 200, or 1000 with EP_LONG=1)
//!   EP_1S_EVENTS=N        override events at 1/s (default: 5, or 20 with EP_LONG=1)
//!   EP_IDLE_S=N           seconds to measure idle CPU before each agent count (default: 10)
//!   EP_COST_EVENTS=N      events per fast burst in the poller-free cost pass (default: 2000)
//!   EP_RATES=1,100,1000   rates in events/s (default: 1,100,1000)

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agora_core::AgentState;
use agora_hub::ca::{new_device_request, Ca};
use agora_hub::enroll::{Enrollment, Lockout};
use agora_hub::hub::Hub;
use agora_hub::server::{self, ClientAuth, ServerState};
use agora_hub::store::{EventStore, SqliteStore};
use agora_hub::tls;
use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::uplink_client::{spawn, HubLink};
use agora_protocol::frame::{kinds, STREAM_EVENTS};
use agora_protocol::handshake::Support;
use agora_protocol::v1;
use agora_protocol::v1::event::Body;
use agora_protocol::v1::{command_ok::Result as Ok_, command_request::Command as Cmd};
use prost::Message as _;

struct BenchClientAuth;
impl ClientAuth for BenchClientAuth {
    fn check(&self, token: &str) -> bool {
        token == "client-token"
    }
}

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn env_or<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn load_note() -> String {
    agora_platform::load_average_1m().map_or_else(|| "n/a".into(), |l| format!("{l:.2}"))
}

fn pct_ms(samples: &mut [f64], p: f64) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let idx = ((samples.len() as f64 - 1.0) * p).round() as usize;
    samples[idx.min(samples.len() - 1)]
}

fn cpu_ms_now() -> Option<f64> {
    agora_platform::process_cpu_usec(std::process::id())
        .ok()
        .map(|u| u as f64 / 1000.0)
}

/// Truncates `hub.db-wal` via a second SQLite connection so the next burst's WAL size and commit-marked frame count start at zero.
fn truncate_wal(db_path: &Path) {
    let conn = rusqlite::Connection::open(db_path).expect("second sqlite connection");
    conn.busy_timeout(Duration::from_secs(5))
        .expect("busy timeout");
    let _: (i64, i64, i64) = conn
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .expect("wal_checkpoint(TRUNCATE)");
}

/// Counts exact SQLite commits (frames with non-zero `db_size_after_commit`) and bytes written in `hub.db-wal`.
fn wal_commits_and_bytes(db_dir: &Path) -> (u64, u64) {
    let Ok(bytes) = std::fs::read(db_dir.join("hub.db-wal")) else {
        return (0, 0);
    };
    let len = bytes.len();
    if len < 32 {
        return (0, len as u64);
    }
    let page_size = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    if page_size == 0 {
        return (0, len as u64);
    }
    let frame_size = 24 + page_size;
    let mut commits = 0u64;
    let mut off = 32usize;
    while off + frame_size <= len {
        // Bytes 4..8 of a WAL frame header hold db_size_after_commit (non-zero iff this frame ends a transaction commit).
        let db_size = u32::from_be_bytes([
            bytes[off + 4],
            bytes[off + 5],
            bytes[off + 6],
            bytes[off + 7],
        ]);
        if db_size > 0 {
            commits += 1;
        }
        off += frame_size;
    }
    (commits, len as u64)
}

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct BenchHub {
    rt: tokio::runtime::Runtime,
    state: Arc<ServerState>,
    ca_pem: String,
    cert_pem: String,
    key_pem: String,
    addr: SocketAddr,
    db_dir: PathBuf,
}

impl BenchHub {
    fn start(node_id: &str, db_dir: PathBuf) -> Self {
        std::fs::create_dir_all(&db_dir).unwrap();
        let store = SqliteStore::open(&db_dir.join("hub.db")).unwrap();
        let ca = Ca::generate("bench ca").unwrap();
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
                capabilities: vec![agora_hub::server::HUB_RECORD_CAPABILITY.into()],
                required: vec![],
            },
            ca: Some(ca),
            lockout: Arc::new(Lockout::new()),
            auth: Box::new(BenchClientAuth),
            assets: None,
            sessions: None,
        });
        let rt = tokio::runtime::Runtime::new().unwrap();
        let listener = rt
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let addr = listener.local_addr().unwrap();
        rt.spawn(server::run(listener, Arc::clone(&state), Some(acceptor)));
        Self {
            rt,
            state,
            ca_pem,
            cert_pem: issued.cert_pem,
            key_pem,
            addr,
            db_dir,
        }
    }

    fn link(&self, commands: PathBuf) -> HubLink {
        HubLink {
            shared: None,
            mesh_out: None,
            url: format!("wss://localhost:{}", self.addr.port()),
            ca_pem: self.ca_pem.clone(),
            cert_pem: self.cert_pem.clone(),
            key_pem: self.key_pem.clone(),
            commands: Some(commands),
            grants: None,
            mesh: None,
            devices: None,
            state_dir: None,
            certs: None,
            spawner: None,
            holder_confined: None,
        }
    }

    fn client(
        &self,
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
            let tcp = tokio::net::TcpStream::connect(self.addr).await.unwrap();
            let tls = tokio_rustls::TlsConnector::from(Arc::new(cfg))
                .connect(ServerName::try_from("localhost").unwrap(), tcp)
                .await
                .unwrap();
            agora_protocol::ws::connect_with_subprotocol_token(
                tls,
                &format!("wss://localhost:{}/", self.addr.port()),
                "client-token",
            )
            .await
            .unwrap()
        })
    }
}

struct Stamps {
    sent: HashMap<u64, Instant>,
    hub_ms: Vec<f64>,
    win_ms: Vec<f64>,
    ack_ms: Vec<f64>,
    seen_hub: u64,
    seen_win: u64,
    seen_ack: u64,
}

impl Stamps {
    fn new() -> Self {
        Self {
            sent: HashMap::new(),
            hub_ms: Vec::new(),
            win_ms: Vec::new(),
            ack_ms: Vec::new(),
            seen_hub: 0,
            seen_win: 0,
            seen_ack: 0,
        }
    }
}

struct BenchCtx<'a> {
    node: &'a Node,
    hub: &'a BenchHub,
    window_seen: &'a Arc<Mutex<Stamps>>,
    node_id: &'a str,
    agents: u32,
}

struct DelayStats {
    h50: f64,
    h99: f64,
    hmx: f64,
    w50: f64,
    w99: f64,
    wmx: f64,
    a50: f64,
    a99: f64,
    amx: f64,
}

struct CostStats {
    commits: u64,
    bytes: u64,
    net_cpu_ms_per_1k: Option<(f64, f64)>,
}

/// Delay pass: uses 0.2 ms hub/ack pollers to measure record -> hub commit, window delivery, and node acknowledgement.
fn run_delay_pass(
    ctx: &BenchCtx<'_>,
    count: usize,
    rate_per_s: Option<u64>,
    silence_between: Option<Duration>,
    base_tag: u64,
) -> DelayStats {
    let BenchCtx {
        node,
        hub,
        window_seen,
        node_id,
        agents,
    } = *ctx;
    {
        let mut s = window_seen.lock().unwrap();
        s.sent.clear();
        s.hub_ms.clear();
        s.win_ms.clear();
        s.ack_ms.clear();
        s.seen_hub = 0;
        s.seen_win = 0;
        s.seen_ack = 0;
    }

    let stop = Arc::new(AtomicBool::new(false));
    let last_hub_pos = Arc::new(AtomicU64::new(
        hub.state.hub.store().last_pos().unwrap_or(0),
    ));

    let hub_thread = {
        let stop = Arc::clone(&stop);
        let state = Arc::clone(&hub.state);
        let stamps = Arc::clone(window_seen);
        let last_pos = Arc::clone(&last_hub_pos);
        std::thread::spawn(move || {
            let mut cur = last_pos.load(Ordering::Relaxed);
            while !stop.load(Ordering::Relaxed) {
                if let Ok(events) = state.hub.store().events_after(cur, 4096) {
                    if !events.is_empty() {
                        let now = Instant::now();
                        let mut s = stamps.lock().unwrap();
                        for ev in events {
                            cur = ev.pos;
                            if let Ok(parsed) = v1::Event::decode(ev.payload.as_slice()) {
                                if let Some(Body::NodeResources(nr)) = parsed.body {
                                    if let Some(&t0) = s.sent.get(&nr.memory_used_bytes) {
                                        s.hub_ms
                                            .push(now.duration_since(t0).as_secs_f64() * 1000.0);
                                        s.seen_hub += 1;
                                    }
                                }
                            }
                        }
                    }
                }
                std::thread::sleep(Duration::from_micros(200));
            }
            last_pos.store(cur, Ordering::Relaxed);
        })
    };

    let ack_pairs: Arc<Mutex<Vec<(u64, Instant)>>> =
        Arc::new(Mutex::new(Vec::with_capacity(count)));
    let ack_thread = {
        let stop = Arc::clone(&stop);
        let events = Arc::clone(&node.events);
        let stamps = Arc::clone(window_seen);
        let ack_pairs = Arc::clone(&ack_pairs);
        std::thread::spawn(move || {
            let mut idx = 0usize;
            while !stop.load(Ordering::Relaxed) {
                let acked = events.acked();
                let pairs = ack_pairs.lock().unwrap();
                let now = Instant::now();
                let mut s = stamps.lock().unwrap();
                while idx < pairs.len() && acked >= pairs[idx].0 {
                    s.ack_ms
                        .push(now.duration_since(pairs[idx].1).as_secs_f64() * 1000.0);
                    s.seen_ack += 1;
                    idx += 1;
                }
                drop(s);
                drop(pairs);
                std::thread::sleep(Duration::from_micros(200));
            }
        })
    };

    let start_emit = Instant::now();
    for i in 0..count {
        if let Some(gap) = silence_between {
            std::thread::sleep(gap);
        } else if let Some(rate) = rate_per_s {
            if i > 0 {
                let target = start_emit + Duration::from_secs_f64(i as f64 / rate as f64);
                let now = Instant::now();
                if target > now {
                    std::thread::sleep(target - now);
                }
            }
        }
        let tag = base_tag + i as u64;
        let t0 = Instant::now();
        let seq = node.events.next_seq();
        window_seen.lock().unwrap().sent.insert(tag, t0);
        node.events.node_resources(node_id, agents, 0, tag);
        ack_pairs.lock().unwrap().push((seq, t0));
        if silence_between.is_some() {
            let target = (i + 1) as u64;
            wait_for("single event hub, window, and ack", || {
                let s = window_seen.lock().unwrap();
                s.seen_hub >= target && s.seen_win >= target && s.seen_ack >= target
            });
        }
    }

    let target_count = count as u64;
    wait_for("hub, window, and ack for delay burst", || {
        let s = window_seen.lock().unwrap();
        s.seen_hub >= target_count && s.seen_win >= target_count && s.seen_ack >= target_count
    });
    stop.store(true, Ordering::Relaxed);
    hub_thread.join().unwrap();
    ack_thread.join().unwrap();

    let mut s = window_seen.lock().unwrap();
    DelayStats {
        h50: pct_ms(&mut s.hub_ms, 0.50),
        h99: pct_ms(&mut s.hub_ms, 0.99),
        hmx: pct_ms(&mut s.hub_ms, 1.00),
        w50: pct_ms(&mut s.win_ms, 0.50),
        w99: pct_ms(&mut s.win_ms, 0.99),
        wmx: pct_ms(&mut s.win_ms, 1.00),
        a50: pct_ms(&mut s.ack_ms, 0.50),
        a99: pct_ms(&mut s.ack_ms, 0.99),
        amx: pct_ms(&mut s.ack_ms, 1.00),
    }
}

/// Cost pass: NO pollers running. Truncates WAL before the burst, emits events, waits for ack, then reads exact WAL commits/bytes and net CPU.
fn run_cost_pass(
    ctx: &BenchCtx<'_>,
    count: usize,
    rate_per_s: Option<u64>,
    idle_cpu_ms_per_s: Option<f64>,
    idle_s: f64,
    base_tag: u64,
) -> CostStats {
    let BenchCtx {
        node,
        hub,
        node_id,
        agents,
        ..
    } = *ctx;
    let db_path = hub.db_dir.join("hub.db");
    // Wait until any previous event is acknowledged, then truncate the WAL cleanly.
    let settle_seq = node.events.next_seq().saturating_sub(1);
    wait_for("settle before wal truncate", || {
        node.events.acked() >= settle_seq
    });
    truncate_wal(&db_path);

    let t0 = Instant::now();
    let cpu_before = cpu_ms_now();
    let mut last_seq = 0u64;
    for i in 0..count {
        if let Some(rate) = rate_per_s {
            if i > 0 {
                let target = t0 + Duration::from_secs_f64(i as f64 / rate as f64);
                let now = Instant::now();
                if target > now {
                    std::thread::sleep(target - now);
                }
            }
        }
        let tag = base_tag + i as u64;
        last_seq = node.events.next_seq();
        node.events.node_resources(node_id, agents, 0, tag);
    }
    while node.events.acked() < last_seq {
        std::thread::sleep(Duration::from_millis(20));
    }
    let elapsed_s = t0.elapsed().as_secs_f64();
    let cpu_after = cpu_ms_now();
    let (commits, bytes) = wal_commits_and_bytes(&hub.db_dir);
    let net_cpu_ms_per_1k = match (cpu_after, cpu_before, idle_cpu_ms_per_s) {
        (Some(a), Some(b), Some(idle)) if rate_per_s.is_some_and(|r| r > 1) => {
            let net = ((a - b) - idle * elapsed_s).max(0.0);
            // One 10 ms tick on the burst measurement plus one tick on the idle baseline scaled by elapsed_s.
            let err_ms = 10.0 + (10.0 / idle_s) * elapsed_s;
            Some((net * 1000.0 / count as f64, err_ms * 1000.0 / count as f64))
        }
        _ => None,
    };
    CostStats {
        commits,
        bytes,
        net_cpu_ms_per_1k,
    }
}

struct BenchOpts<'a> {
    silence_s: u64,
    single_reps: usize,
    fast_events: usize,
    cost_events: usize,
    one_s_events: usize,
    idle_s: u64,
    rates: &'a [u64],
}

fn measure_for_agents(agents: u32, opts: &BenchOpts<'_>) {
    let BenchOpts {
        silence_s,
        single_reps,
        fast_events,
        cost_events,
        one_s_events,
        idle_s,
        rates,
    } = *opts;
    let root = TempDir(
        std::env::temp_dir().join(format!("agora-epbench-{agents}-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&root.0);
    let manifests = root.0.join("manifests");
    let work = root.0.join("work");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    fake_agent_bin::hide_installed_host(&root.0, &manifests);
    let fake = fake_agent_bin::path_buf();
    let command =
        serde_json::to_string(&[fake.to_string_lossy().into_owned(), "--adapter".into()]).unwrap();
    std::fs::write(
        manifests.join("k.toml"),
        format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n"
        ),
    )
    .unwrap();

    let node_id = "ep-node";
    let hub = BenchHub::start(node_id, root.0.join("hub-db"));
    let cfg = NodeConfig {
        resume_all: false,
        node_id: node_id.into(),
        socket: root.0.join("c.sock"),
        data_dir: root.0.join("data"),
        worktree_root: root.0.join("wt"),
        manifests_dir: manifests,
        projects: vec![],
        limits: Default::default(),
    };
    let node = Node::start(&cfg).unwrap();
    let _up = spawn(Arc::clone(&node.events), hub.link(cfg.socket.clone())).unwrap();
    wait_for("node online", || {
        hub.state
            .hub
            .view()
            .0
            .nodes
            .get(node_id)
            .is_some_and(|n| n.online)
    });

    if agents > 0 {
        let mut c = Client::connect(node.socket().unwrap()).unwrap();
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
        for _ in 0..agents {
            let launched = c
                .call(Cmd::AgentLaunch(v1::AgentLaunch {
                    path: info.path.clone(),
                    project_id: info.project_id.clone(),
                    kind: "k".into(),
                    ..Default::default()
                }))
                .unwrap()
                .unwrap();
            assert!(matches!(launched.result, Some(Ok_::AgentLaunch(_))));
        }
        wait_for("all fake agents idle", || {
            node.supervisor
                .lock()
                .unwrap()
                .list()
                .iter()
                .filter(|v| v.state == AgentState::Idle)
                .count()
                >= agents as usize
        });
    }

    let mut window = hub.client();
    hub.rt.block_on(async {
        window
            .send(&agora_protocol::Frame {
                stream_id: STREAM_EVENTS,
                kind: kinds::SUBSCRIBE,
                seq: None,
                payload: v1::Subscribe::default().encode_to_vec(),
            })
            .await
            .unwrap();
        while let Ok(Some(f)) = window.recv().await {
            if f.kind == kinds::SNAPSHOT {
                break;
            }
        }
    });
    let stamps = Arc::new(Mutex::new(Stamps::new()));
    let _win_task = hub.rt.spawn({
        let stamps = Arc::clone(&stamps);
        async move {
            while let Ok(Some(f)) = window.recv().await {
                if (f.stream_id, f.kind) != (STREAM_EVENTS, kinds::POSITIONED_EVENT) {
                    continue;
                }
                if let Ok(d) = v1::PositionedEvent::decode(f.payload.as_slice()) {
                    if let Some(Body::NodeResources(nr)) = d.event.and_then(|e| e.body) {
                        let now = Instant::now();
                        let mut s = stamps.lock().unwrap();
                        if let Some(&t0) = s.sent.get(&nr.memory_used_bytes) {
                            s.win_ms.push(now.duration_since(t0).as_secs_f64() * 1000.0);
                            s.seen_win += 1;
                        }
                    }
                }
            }
        }
    });

    let ctx = BenchCtx {
        node: &node,
        hub: &hub,
        window_seen: &stamps,
        node_id,
        agents,
    };

    // Measure idle CPU over `idle_s` seconds with no pollers and no emitted events.
    let settle_seq = node.events.next_seq().saturating_sub(1);
    wait_for("settle before idle cpu", || {
        node.events.acked() >= settle_seq
    });
    let idle_before = cpu_ms_now();
    std::thread::sleep(Duration::from_secs(idle_s));
    let idle_cpu_ms_per_s = cpu_ms_now()
        .zip(idle_before)
        .map(|(a, b)| (a - b).max(0.0) / idle_s as f64);
    let idle_str = idle_cpu_ms_per_s.map_or_else(|| "n/a".into(), |c| format!("{c:.1} ms/s"));

    let mut base_tag = 10_000_000u64 + (agents as u64) * 1_000_000;
    let load_single = load_note();
    let d_single = run_delay_pass(
        &ctx,
        single_reps,
        None,
        Some(Duration::from_secs(silence_s)),
        base_tag,
    );
    base_tag += 10_000;
    let c_single = run_cost_pass(&ctx, 1, None, idle_cpu_ms_per_s, idle_s as f64, base_tag);
    base_tag += 10_000;
    let ev_c = if c_single.commits == 0 {
        0.0
    } else {
        1.0 / c_single.commits as f64
    };
    println!(
        "| {agents} | single x{single_reps} ({silence_s}s quiet) | {:.1} / {:.1} / {:.1} | {:.1} / {:.1} / {:.1} | {:.1} / {:.1} / {:.1} | {} ({ev_c:.2}) | {} | - | {idle_str} | {load_single} |",
        d_single.h50, d_single.h99, d_single.hmx,
        d_single.w50, d_single.w99, d_single.wmx,
        d_single.a50, d_single.a99, d_single.amx,
        c_single.commits, c_single.bytes * 1000
    );

    for &rate in rates {
        let delay_count = if rate <= 1 { one_s_events } else { fast_events };
        let cost_count = if rate <= 1 { one_s_events } else { cost_events };
        let load = load_note();
        let d = run_delay_pass(&ctx, delay_count, Some(rate), None, base_tag);
        base_tag += (delay_count as u64) + 10_000;
        let c = run_cost_pass(
            &ctx,
            cost_count,
            Some(rate),
            idle_cpu_ms_per_s,
            idle_s as f64,
            base_tag,
        );
        base_tag += (cost_count as u64) + 10_000;
        let ev_per_commit = if c.commits == 0 {
            0.0
        } else {
            cost_count as f64 / c.commits as f64
        };
        let bytes_per_1k = (c.bytes as f64 * 1000.0 / cost_count as f64).round() as u64;
        let cpu_str = c
            .net_cpu_ms_per_1k
            .map_or_else(|| "-".into(), |(v, e)| format!("{v:.1} ± {e:.1}"));
        println!(
            "| {agents} | {rate}/s (d={delay_count}, c={cost_count}) | {:.1} / {:.1} / {:.1} | {:.1} / {:.1} / {:.1} | {:.1} / {:.1} / {:.1} | {} ({ev_per_commit:.2}) | {bytes_per_1k} | {cpu_str} | {idle_str} | {load} |",
            d.h50, d.h99, d.hmx,
            d.w50, d.w99, d.wmx,
            d.a50, d.a99, d.amx,
            c.commits
        );
    }
}

#[test]
#[ignore = "measurement only: run alone with --release -p agora --test event_path_bench -- --ignored --nocapture --test-threads=1"]
fn event_path_baseline() {
    let long = std::env::var("EP_LONG").ok().as_deref() == Some("1");
    let silence_s: u64 = env_or("EP_SILENCE_S", if long { 60 } else { 1 });
    let single_reps: usize = env_or("EP_SINGLE_REPS", 10);
    let fast_events: usize = env_or("EP_EVENTS", if long { 1000 } else { 200 });
    let cost_events: usize = env_or("EP_COST_EVENTS", 2000);
    let one_s_events: usize = env_or("EP_1S_EVENTS", if long { 20 } else { 5 });
    let idle_s: u64 = env_or("EP_IDLE_S", 10);
    let agents: Vec<u32> = std::env::var("EP_AGENTS")
        .unwrap_or_else(|_| "0,8,40".into())
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect();
    let rates: Vec<u64> = std::env::var("EP_RATES")
        .unwrap_or_else(|_| "1,100,1000".into())
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect();

    println!(
        "| Agents | Scenario | Hub commit ms (p50/p99/max) | Window ms (p50/p99/max) | Ack ms (p50/p99/max) | WAL commits (ev/commit) | WAL bytes/1k | Net CPU ms/1k | Idle CPU | Load 1m |"
    );
    println!("| ---: | --- | --- | --- | --- | --- | ---: | ---: | ---: | ---: |");
    let opts = BenchOpts {
        silence_s,
        single_reps,
        fast_events,
        cost_events,
        one_s_events,
        idle_s,
        rates: &rates,
    };
    for a in agents {
        measure_for_agents(a, &opts);
    }
}

/// A key's way with events on the same link (t-19067): a window types into a terminal of the machine through the hub and waits for the
/// terminal's echo, while the machine records nothing, 100 and 1,000 events a second. Input outranks output and events.
#[cfg(unix)]
#[test]
#[ignore = "measurement only: run alone with --release -p agora --test event_path_bench -- --ignored --nocapture --test-threads=1"]
fn a_keys_echo_while_events_share_its_link() {
    use agora_protocol::frame::{FIRST_DYNAMIC_STREAM, STREAM_COMMANDS};
    let keys: usize = env_or("EP_KEYS", 300);
    let root = TempDir(std::env::temp_dir().join(format!("agora-epkeys-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&root.0);
    let (manifests, work) = (root.0.join("manifests"), root.0.join("work"));
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    fake_agent_bin::hide_installed_host(&root.0, &manifests);
    std::fs::write(
        manifests.join("k.toml"),
        "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"/bin/cat\"]\n",
    )
    .unwrap();
    let node_id = "ep-node";
    let hub = BenchHub::start(node_id, root.0.join("hub-db"));
    let cfg = NodeConfig {
        resume_all: false,
        node_id: node_id.into(),
        socket: root.0.join("c.sock"),
        data_dir: root.0.join("data"),
        worktree_root: root.0.join("wt"),
        manifests_dir: manifests,
        projects: vec![],
        limits: Default::default(),
    };
    let node = Node::start(&cfg).unwrap();
    let _up = spawn(Arc::clone(&node.events), hub.link(cfg.socket.clone())).unwrap();
    let mut c = Client::connect(node.socket().unwrap()).unwrap();
    let inspect = Cmd::DirectoryInspect(v1::DirectoryInspect {
        path: work.to_string_lossy().into_owned(),
        create_project_id: false,
        authorization: None,
    });
    let Some(Ok_::DirectoryInfo(info)) = c.call(inspect).unwrap().unwrap().result else {
        panic!("no directory");
    };
    let launch = Cmd::AgentLaunch(v1::AgentLaunch {
        path: info.path,
        project_id: info.project_id,
        kind: "k".into(),
        ..Default::default()
    });
    let Some(Ok_::AgentLaunch(started)) = c.call(launch).unwrap().unwrap().result else {
        panic!("no agent");
    };
    let terminal_id = started.terminal_id;
    wait_for("the agent on the hub", || {
        !hub.state.hub.view().0.agents.is_empty()
    });
    let frame = |stream_id: u32, command: Cmd, id: String| agora_protocol::Frame {
        stream_id,
        kind: 0,
        seq: None,
        payload: v1::CommandRequest {
            request_id: id,
            target_node: node_id.into(),
            command: Some(command),
            ..Default::default()
        }
        .encode_to_vec(),
    };
    let mut window = hub.client();
    let subscribe = Cmd::TerminalSubscribe(v1::TerminalSubscribe {
        terminal_id: terminal_id.clone(),
        ..Default::default()
    });
    hub.rt.block_on(async {
        let sub = v1::Subscribe::default().encode_to_vec();
        let first = agora_protocol::Frame {
            stream_id: STREAM_EVENTS,
            kind: kinds::SUBSCRIBE,
            seq: None,
            payload: sub,
        };
        window.send(&first).await.unwrap();
        window
            .send(&frame(FIRST_DYNAMIC_STREAM, subscribe, "sub".into()))
            .await
            .unwrap();
        // The screen as it is.
        while let Ok(Ok(Some(_))) =
            tokio::time::timeout(Duration::from_millis(500), window.recv()).await
        {}
    });
    println!("| Events a second | Keys | Echo ms (p50/p95/p99/max) |\n| ---: | ---: | --- |");
    for rate in [0u64, 100, 1000] {
        let stop = Arc::new(AtomicBool::new(false));
        let load = (rate > 0).then(|| {
            let (events, stop) = (Arc::clone(&node.events), Arc::clone(&stop));
            std::thread::spawn(move || {
                let (began, mut n) = (Instant::now(), 0u64);
                while !stop.load(Ordering::Relaxed) {
                    events.node_resources(node_id, 1, 0, n);
                    n += 1;
                    let next = began + Duration::from_secs_f64(n as f64 / rate as f64);
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                }
            })
        });
        std::thread::sleep(Duration::from_millis(500));
        let mut took = Vec::with_capacity(keys);
        hub.rt.block_on(async {
            for i in 0..keys {
                let key = b'a' + (i % 26) as u8;
                let typed = Cmd::TerminalInput(v1::TerminalInput {
                    terminal_id: terminal_id.clone(),
                    data: vec![key],
                });
                let t0 = Instant::now();
                window
                    .send(&frame(STREAM_COMMANDS, typed, format!("k{rate}-{i}")))
                    .await
                    .unwrap();
                loop {
                    let f = tokio::time::timeout(Duration::from_secs(10), window.recv())
                        .await
                        .expect("no echo")
                        .unwrap()
                        .unwrap();
                    if (f.stream_id, f.kind) == (FIRST_DYNAMIC_STREAM, 0)
                        && f.payload.contains(&key)
                    {
                        break;
                    }
                }
                took.push(t0.elapsed().as_secs_f64() * 1000.0);
                // What comes meanwhile is read as it comes, as a window does; an odd pause never keeps step with a 50 ms turn.
                let rest = tokio::time::Instant::now() + Duration::from_millis(37);
                while let Ok(Ok(Some(_))) = tokio::time::timeout_at(rest, window.recv()).await {}
            }
        });
        stop.store(true, Ordering::Relaxed);
        if let Some(t) = load {
            t.join().unwrap();
        }
        println!(
            "| {rate} | {keys} | {:.2} / {:.2} / {:.2} / {:.2} |",
            pct_ms(&mut took, 0.50),
            pct_ms(&mut took, 0.95),
            pct_ms(&mut took, 0.99),
            pct_ms(&mut took, 1.0)
        );
    }
}
