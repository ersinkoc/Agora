//! t-5867: terminal fanout through the hub with many panes and many windows, one of them slow, before changing anything in
//! `router.rs` (agent-230's review: a node key allocated per frame, the relays' lock held while a window's queue lock is taken, and
//! the slow window's victim chosen by scanning the relays).
//!
//! A real hub on a runtime of its own with two workers (the hub's budget machine has 2 vCPU), and on another runtime a fake machine
//! `a` with `N` terminals and `M` windows that each watch all of them, paying for what they read with credits (ADR-0139) as the web
//! window does. `N - 1` terminals write 4 KiB output frames at a fixed rate on every window's relay. Window 0 types into the last
//! terminal every 20 ms with `terminal.input`, the routed command a keystroke takes; the machine answers it and writes the key back as
//! output on every relay of that terminal, as a shell's echo. Timed: the key leaving window 0 until its echo arrives, at window 0 and
//! at every other window that reads at full speed. A slow window reads at most 256 KiB/s and is let go by the hub when too far behind
//! (it subscribes again, as the web window does). Loopback and no TLS, so this is the hub's own share of a remote keystroke, which the
//! budget caps at 5 ms (`docs/design/performance.md`, keystroke → echo on a remote node).
//!
//! `cargo test --release -p agora-hub --test terminal_fanout -- --ignored --nocapture`
//! `AGORA_FANOUT_PANE_KIBPS` (default 128) is each flooding terminal's output rate; `AGORA_FANOUT_SECONDS` (default 10) the time
//! typed per row.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agora_hub::enroll::Lockout;
use agora_hub::hub::Hub;
use agora_hub::server::{self, ClientAuth, ServerState};
use agora_hub::store::SqliteStore;
use agora_protocol::frame::{
    kinds, FIRST_DYNAMIC_STREAM, STREAM_CLOSE, STREAM_COMMANDS, STREAM_CONTROL, STREAM_EVENTS,
};
use agora_protocol::handshake::Support;
use agora_protocol::v1::{self, command_ok, command_request, command_response, event::Body};
use agora_protocol::ws::{self, Conn};
use agora_protocol::Frame;
use prost::Message;
use tokio::net::{TcpListener, TcpStream};

struct Tokens;
impl ClientAuth for Tokens {
    fn check(&self, token: &str) -> bool {
        token == "t"
    }
}

fn f(stream: u32, kind: u8, payload: Vec<u8>) -> Frame {
    Frame {
        stream_id: stream,
        kind,
        seq: None,
        payload,
    }
}

fn ok(request_id: String) -> Vec<u8> {
    v1::CommandResponse {
        request_id,
        result: Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::Empty(v1::Empty {})),
        })),
    }
    .encode_to_vec()
}

async fn recv(c: &mut Conn<TcpStream>) -> Frame {
    tokio::time::timeout(Duration::from_secs(10), c.recv())
        .await
        .expect("timeout")
        .unwrap()
        .expect("closed")
}

/// The hub, on a runtime of its own with two workers: its state, the address windows connect to, and the runtime (shut down by the
/// caller).
fn start_hub() -> (
    Arc<ServerState>,
    std::net::SocketAddr,
    tokio::runtime::Runtime,
) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("hub")
        .enable_all()
        .build()
        .unwrap();
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Tokens),
        assets: None,
        sessions: None,
    });
    // Bound here and handed to the hub's runtime: this runs inside the test's runtime, which cannot block on another.
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let addr = l.local_addr().unwrap();
    let st2 = Arc::clone(&st);
    rt.spawn(async move {
        let l = TcpListener::from_std(l).unwrap();
        server::run(l, st2, None).await
    });
    (st, addr, rt)
}

/// Machine `a`, connected to the hub (served on the hub's runtime) and announced online.
async fn node(st: &Arc<ServerState>, hub_rt: &tokio::runtime::Handle) -> Conn<TcpStream> {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let addr = l.local_addr().unwrap();
    let s2 = Arc::clone(st);
    hub_rt.spawn(async move {
        let l = TcpListener::from_std(l).unwrap();
        let (s, _) = l.accept().await.unwrap();
        // As the hub's own accept does (server/accept.rs), and the node's uplink on its side.
        s.set_nodelay(true).unwrap();
        let (conn, _) = ws::accept_with_token(s).await.unwrap();
        let _ = server::serve_node(conn, "a", &s2.hub, &s2.support).await;
    });
    let s = TcpStream::connect(addr).await.unwrap();
    s.set_nodelay(true).unwrap();
    let mut c = ws::connect(s, &format!("ws://{addr}/")).await.unwrap();
    let hello = v1::Hello {
        role: v1::Role::Node as i32,
        protocol_generations: vec![1],
        ..Default::default()
    };
    c.send(&f(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
        .await
        .unwrap();
    recv(&mut c).await;
    c.send(&f(
        STREAM_CONTROL,
        kinds::RESUME,
        v1::Resume::default().encode_to_vec(),
    ))
    .await
    .unwrap();
    recv(&mut c).await;
    let online = v1::Event {
        producer_id: "a".into(),
        seq: 1,
        at_ms: 1,
        body: Some(Body::NodeOnline(v1::NodeOnline {
            node_id: "a".into(),
            ..Default::default()
        })),
    };
    c.send(&f(STREAM_EVENTS, kinds::EVENT, online.encode_to_vec()))
        .await
        .unwrap();
    loop {
        let fr = recv(&mut c).await;
        if (fr.stream_id, fr.kind) == (STREAM_EVENTS, kinds::EVENT_ACK) {
            return c;
        }
    }
}

/// A window that pays for relayed frames with credits, past its `Welcome` and first snapshot.
async fn window(addr: std::net::SocketAddr) -> Conn<TcpStream> {
    let s = TcpStream::connect(addr).await.unwrap();
    // A browser's WebSocket sends without Nagle's delay, as the hub does.
    s.set_nodelay(true).unwrap();
    let mut c = ws::connect_with_token(s, &format!("ws://{addr}/"), "t")
        .await
        .unwrap();
    let sub = v1::Subscribe {
        relay_credits: true,
        ..Default::default()
    };
    c.send(&f(STREAM_EVENTS, kinds::SUBSCRIBE, sub.encode_to_vec()))
        .await
        .unwrap();
    while recv(&mut c).await.kind != kinds::SNAPSHOT {}
    c
}

fn subscribe_pane(pane: u32) -> Frame {
    let sub = v1::CommandRequest {
        request_id: format!("sub{pane}"),
        target_node: "a".into(),
        command: Some(command_request::Command::TerminalSubscribe(
            v1::TerminalSubscribe {
                terminal_id: format!("t{pane}"),
                ..Default::default()
            },
        )),
        ..Default::default()
    };
    f(FIRST_DYNAMIC_STREAM + pane, 0, sub.encode_to_vec())
}

fn key(n: u64, pane: u32) -> Frame {
    let mut data = vec![b'E'];
    data.extend_from_slice(&n.to_le_bytes());
    let req = v1::CommandRequest {
        request_id: format!("k{n}"),
        target_node: "a".into(),
        command: Some(command_request::Command::TerminalInput(v1::TerminalInput {
            terminal_id: format!("t{pane}"),
            data,
        })),
        ..Default::default()
    };
    f(STREAM_COMMANDS, 0, req.encode_to_vec())
}

/// The key a frame echoes, if it is one.
fn echo_of(fr: &Frame, echo_pane: u32) -> Option<u64> {
    (fr.stream_id == FIRST_DYNAMIC_STREAM + echo_pane
        && fr.kind == 0
        && fr.payload.len() == 9
        && fr.payload[0] == b'E')
        .then(|| u64::from_le_bytes(fr.payload[1..9].try_into().unwrap()))
}

/// Machine `a`: answers every subscription and input; writes `rate` bytes a second of 4 KiB output frames on each relay of the
/// terminals other than `echo_pane`, and each key it is sent back on every relay of `echo_pane`.
fn machine(mut a: Conn<TcpStream>, echo_pane: u32, rate: u64, stop: Arc<AtomicBool>) {
    tokio::spawn(async move {
        let mut live: HashMap<u32, u32> = HashMap::new(); // node stream -> pane
        let mut owed: HashMap<u32, u64> = HashMap::new();
        let chunk = vec![b'x'; 4096];
        let mut tick = tokio::time::interval(Duration::from_millis(5));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut last = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            tokio::select! {
                fr = a.recv() => {
                    let Ok(Some(fr)) = fr else { return };
                    if fr.stream_id >= FIRST_DYNAMIC_STREAM && fr.kind == 0 {
                        let req = v1::CommandRequest::decode(fr.payload.as_slice()).unwrap();
                        if let Some(command_request::Command::TerminalSubscribe(s)) = &req.command {
                            live.insert(fr.stream_id, s.terminal_id.trim_start_matches('t').parse().unwrap());
                        }
                        if a.send(&f(STREAM_COMMANDS, 1, ok(req.request_id))).await.is_err() {
                            return;
                        }
                    } else if fr.stream_id >= FIRST_DYNAMIC_STREAM && fr.kind == STREAM_CLOSE {
                        live.remove(&fr.stream_id);
                        owed.remove(&fr.stream_id);
                    } else if (fr.stream_id, fr.kind) == (STREAM_COMMANDS, 0) {
                        let req = v1::CommandRequest::decode(fr.payload.as_slice()).unwrap();
                        let echo = match &req.command {
                            Some(command_request::Command::TerminalInput(i)) => Some(i.data.clone()),
                            _ => None,
                        };
                        if a.send(&f(STREAM_COMMANDS, 1, ok(req.request_id))).await.is_err() {
                            return;
                        }
                        if let Some(data) = echo {
                            let streams: Vec<u32> =
                                live.iter().filter(|(_, &p)| p == echo_pane).map(|(&s, _)| s).collect();
                            for s in streams {
                                if a.send(&f(s, 0, data.clone())).await.is_err() {
                                    return;
                                }
                            }
                        }
                    }
                }
                _ = tick.tick() => {
                    let now = Instant::now();
                    let add = (rate as f64 * now.duration_since(last).as_secs_f64()) as u64;
                    last = now;
                    let floods: Vec<u32> =
                        live.iter().filter(|(_, &p)| p != echo_pane).map(|(&s, _)| s).collect();
                    for s in floods {
                        let o = owed.entry(s).or_insert(0);
                        *o += add;
                        while *o >= 4096 {
                            *o -= 4096;
                            if a.send(&f(s, 0, chunk.clone())).await.is_err() {
                                return;
                            }
                        }
                    }
                }
            }
        }
    });
}

#[derive(Default)]
struct Seen {
    /// Each echo's delay from its key leaving window 0.
    delays: Vec<Duration>,
    /// Relays the hub let go (the window subscribed again).
    closed: u64,
    bytes: u64,
}

/// A window watching panes `1..=panes`, reading at most `rate` bytes a second (0: as fast as it can), paying with credits as it reads.
/// Window 0 (`typing`) also types a key into `echo_pane` every 20 ms until `stop`, noting when each left in `sent`.
#[allow(clippy::too_many_arguments)]
fn watcher(
    mut c: Conn<TcpStream>,
    panes: u32,
    echo_pane: u32,
    rate: u64,
    typing: bool,
    sent: Arc<Mutex<Vec<Instant>>>,
    stop: Arc<AtomicBool>,
    out: Arc<Mutex<Seen>>,
) {
    tokio::spawn(async move {
        for pane in 1..=panes {
            c.send(&subscribe_pane(pane)).await.unwrap();
        }
        let mut owed = 0u64;
        let mut read = 0u64;
        let started = Instant::now();
        let mut keys = tokio::time::interval(Duration::from_millis(20));
        keys.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // A second for every relay to start before the first key.
        tokio::time::sleep(Duration::from_secs(1)).await;
        while !stop.load(Ordering::Relaxed) {
            let fr = tokio::select! {
                fr = c.recv() => match fr { Ok(Some(fr)) => fr, _ => return },
                _ = keys.tick(), if typing => {
                    let n = {
                        let mut s = sent.lock().unwrap();
                        s.push(Instant::now());
                        s.len() as u64
                    };
                    if c.send(&key(n, echo_pane)).await.is_err() {
                        return;
                    }
                    continue;
                }
            };
            if fr.stream_id < FIRST_DYNAMIC_STREAM {
                continue;
            }
            let arrived = Instant::now();
            if let Some(n) = echo_of(&fr, echo_pane) {
                let at = sent.lock().unwrap().get((n - 1) as usize).copied();
                if let Some(at) = at {
                    out.lock().unwrap().delays.push(arrived.duration_since(at));
                }
            }
            if fr.kind == STREAM_CLOSE {
                out.lock().unwrap().closed += 1;
                let pane = fr.stream_id - FIRST_DYNAMIC_STREAM;
                if c.send(&subscribe_pane(pane)).await.is_err() {
                    return;
                }
                continue;
            }
            let len = fr.payload.len() as u64;
            read += len;
            out.lock().unwrap().bytes += len;
            owed += len;
            if owed >= 32 * 1024 {
                let credit = v1::RelayCredit { bytes: owed };
                if c.send(&f(
                    STREAM_CONTROL,
                    kinds::RELAY_CREDIT,
                    credit.encode_to_vec(),
                ))
                .await
                .is_err()
                {
                    return;
                }
                owed = 0;
            }
            if rate > 0 {
                let due = started + Duration::from_secs_f64(read as f64 / rate as f64);
                if let Some(wait) = due.checked_duration_since(Instant::now()) {
                    tokio::time::sleep(wait).await;
                }
            }
        }
    });
}

fn pct(v: &[Duration], q: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v[((v.len() as f64 - 1.0) * q) as usize].as_secs_f64() * 1000.0
}

/// One row: `panes` terminals, `windows` full-speed windows, and a slow one when `slow`.
async fn row(panes: u32, windows: usize, slow: bool, pane_rate: u64, secs: u64) {
    let (st, addr, hub_rt) = start_hub();
    let a = node(&st, hub_rt.handle()).await;
    let stop = Arc::new(AtomicBool::new(false));
    let echo_pane = panes;
    machine(a, echo_pane, pane_rate, Arc::clone(&stop));
    let sent = Arc::new(Mutex::new(Vec::new()));
    let mut seen = Vec::new();
    for i in 0..windows {
        let s = Arc::new(Mutex::new(Seen::default()));
        let c = window(addr).await;
        watcher(
            c,
            panes,
            echo_pane,
            0,
            i == 0,
            Arc::clone(&sent),
            Arc::clone(&stop),
            Arc::clone(&s),
        );
        seen.push(s);
    }
    let slow_seen = Arc::new(Mutex::new(Seen::default()));
    if slow {
        let c = window(addr).await;
        watcher(
            c,
            panes,
            echo_pane,
            256 * 1024,
            false,
            Arc::clone(&sent),
            Arc::clone(&stop),
            Arc::clone(&slow_seen),
        );
    }
    let cpu0 = hub_cpu();
    tokio::time::sleep(Duration::from_secs(1 + secs)).await;
    let cpu = hub_cpu() - cpu0;
    let keys = sent.lock().unwrap().len();
    // The last keys' echoes may still be on their way.
    tokio::time::sleep(Duration::from_millis(500)).await;
    stop.store(true, Ordering::Relaxed);
    let mut first = seen[0].lock().unwrap().delays.clone();
    first.sort();
    let mut all = Vec::new();
    let mut lost = 0usize;
    let mut closed = 0u64;
    let mut bytes = 0u64;
    for s in &seen {
        let s = s.lock().unwrap();
        all.extend_from_slice(&s.delays);
        lost += keys.saturating_sub(s.delays.len());
        closed += s.closed;
        bytes += s.bytes;
    }
    all.sort();
    let slow_s = slow_seen.lock().unwrap();
    println!(
        "panes {panes} windows {windows}{}: keys {keys}; echo at the typing window p50 {:.2} p95 {:.2} max {:.2} ms; at every window p50 {:.2} p95 {:.2} p99 {:.2} max {:.2} ms (echoes missing {lost}); relays let go: full-speed windows {closed}, slow window {}; delivered {:.1} MB/s to the full-speed windows; hub CPU {:.2} s in {secs} s",
        if slow { " + 1 slow (256 KiB/s)" } else { "" },
        pct(&first, 0.5),
        pct(&first, 0.95),
        pct(&first, 1.0),
        pct(&all, 0.5),
        pct(&all, 0.95),
        pct(&all, 0.99),
        pct(&all, 1.0),
        if slow { slow_s.closed.to_string() } else { "-".into() },
        bytes as f64 / 1e6 / (secs + 1) as f64,
        cpu,
    );
    drop(slow_s);
    hub_rt.shutdown_background();
}

/// CPU seconds of this process's `hub` threads (Linux; 0 elsewhere).
fn hub_cpu() -> f64 {
    let Ok(tasks) = std::fs::read_dir("/proc/self/task") else {
        return 0.0;
    };
    let tick = 100.0; // USER_HZ on Linux
    let mut total = 0.0;
    for t in tasks.flatten() {
        let Ok(stat) = std::fs::read_to_string(t.path().join("stat")) else {
            continue;
        };
        let Some((name, rest)) = stat.split_once(") ") else {
            continue;
        };
        if !name.ends_with("(hub") {
            continue;
        }
        let fields: Vec<&str> = rest.split_whitespace().collect();
        // After the name: state is field 0, utime field 11, stime field 12.
        if let (Some(u), Some(s)) = (fields.get(11), fields.get(12)) {
            total += (u.parse::<f64>().unwrap_or(0.0) + s.parse::<f64>().unwrap_or(0.0)) / tick;
        }
    }
    total
}

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
#[ignore = "measurement"]
async fn a_keys_echo_through_many_panes_and_windows_with_a_slow_one() {
    let pane_rate = std::env::var("AGORA_FANOUT_PANE_KIBPS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(128)
        * 1024;
    let secs = std::env::var("AGORA_FANOUT_SECONDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10);
    println!("each flooding terminal writes {} KiB/s", pane_rate / 1024);
    for (panes, windows, slow) in [
        (6, 1, false),
        (4, 10, true),
        (16, 10, true),
        (16, 25, true),
        (4, 50, true),
    ] {
        row(panes, windows, slow, pane_rate, secs).await;
    }
}

/// t-5963: continuous input (a held/auto-repeating key) must not starve output frames, and flooding output must not drop or
/// starve input echoes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn continuous_input_does_not_starve_output() {
    let (st, addr, rt) = start_hub();
    let stop = Arc::new(AtomicBool::new(false));
    let a = node(&st, rt.handle()).await;
    machine(a, 5, 1024 * 1024, Arc::clone(&stop));

    let mut c = window(addr).await;
    for pane in 1..=5 {
        c.send(&subscribe_pane(pane)).await.unwrap();
    }
    // Wait until all 5 subscriptions are accepted before typing, so no early key is sent before its relay is live.
    let mut subs_ok = 0usize;
    while subs_ok < 5 {
        let fr = recv(&mut c).await;
        if fr.stream_id == STREAM_COMMANDS && fr.kind == 1 {
            subs_ok += 1;
        }
    }

    let (tx, mut rx) = tokio::sync::mpsc::channel::<Frame>(128);
    for n in 0u64..100 {
        tx.send(key(n, 5)).await.unwrap();
    }
    drop(tx);

    let mut echoes = 0usize;
    let mut flood_bytes = 0usize;
    let mut owed = 0u64;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);

    while echoes < 100 || flood_bytes < 64 * 1024 {
        let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(
            !rem.is_zero(),
            "timed out: echoes={echoes}, flood_bytes={flood_bytes}"
        );
        tokio::select! {
            biased;
            Some(k) = rx.recv() => {
                c.send(&k).await.unwrap();
            }
            fr = tokio::time::timeout(rem, c.recv()) => {
                let fr = fr.unwrap().unwrap().unwrap();
                if fr.stream_id >= FIRST_DYNAMIC_STREAM && fr.kind == 0 {
                    owed += fr.payload.len() as u64;
                    if owed >= 32 * 1024 {
                        let credit = v1::RelayCredit { bytes: owed };
                        c.send(&f(STREAM_CONTROL, kinds::RELAY_CREDIT, credit.encode_to_vec())).await.unwrap();
                        owed = 0;
                    }
                    if echo_of(&fr, 5).is_some() {
                        echoes += 1;
                    } else {
                        flood_bytes += fr.payload.len();
                    }
                }
            }
        }
    }
    stop.store(true, Ordering::Relaxed);
    rt.shutdown_background();
    assert_eq!(echoes, 100, "all 100 continuous keys must echo");
    assert!(
        flood_bytes >= 64 * 1024,
        "output must still make progress during continuous input (got {flood_bytes} bytes)"
    );
}
