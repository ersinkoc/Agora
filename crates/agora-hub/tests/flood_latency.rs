//! Architecture review R5: "measure input and approval latency during output floods before choosing scheduling machinery".
//!
//! One machine floods terminal output to a window while a window sends commands to another machine (the path keystrokes and
//! approvals take: client → hub → node → hub → client). The round trip is timed with and without the flood, with the flood going to
//! the measuring window itself and to another window. Loopback, so it times the hub's own share, which the budget caps at 5 ms
//! (`docs/design/performance.md`, keystroke → echo on a remote node).
//!
//! `cargo test --release -p agora-hub --test flood_latency -- --ignored --nocapture`
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_hub::enroll::Lockout;
use agora_hub::hub::Hub;
use agora_hub::server::{self, ClientAuth, ServerState};
use agora_hub::store::SqliteStore;
use agora_protocol::frame::{
    kinds, FIRST_DYNAMIC_STREAM, STREAM_COMMANDS, STREAM_CONTROL, STREAM_EVENTS,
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

/// Subscribes as a window and reads the hub's first frame, which must be the `Welcome` naming the person's role (ADR-0106). [`recv`]
/// refuses any later one.
async fn subscribe<S>(c: &mut Conn<S>, payload: Vec<u8>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    c.send(&f(STREAM_EVENTS, kinds::SUBSCRIBE, payload))
        .await
        .unwrap();
    let first = tokio::time::timeout(Duration::from_secs(10), c.recv())
        .await
        .expect("timeout")
        .unwrap()
        .expect("closed");
    assert!(client_welcome(&first), "the Welcome comes first: {first:?}");
}

/// A `Welcome` that names the person's role: a window's, which comes once and first ([`subscribe`]). A node's names none.
fn client_welcome(f: &Frame) -> bool {
    (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::WELCOME)
        && v1::Welcome::decode(f.payload.as_slice())
            .is_ok_and(|w| w.person_role() != v1::PersonRole::Unspecified)
}

/// The next frame. A window's `Welcome` (ADR-0106) is read once, first, by [`subscribe`]; another one here is a bug.
async fn recv(c: &mut Conn<TcpStream>) -> Frame {
    let f = tokio::time::timeout(Duration::from_secs(10), c.recv())
        .await
        .expect("timeout")
        .unwrap()
        .expect("closed");
    assert!(!client_welcome(&f), "a second Welcome: {f:?}");
    f
}

/// A connected machine `node`, announced online.
async fn node(st: &Arc<ServerState>, node: &'static str) -> Conn<TcpStream> {
    node_with(st, node, &[]).await
}

/// A machine that offers `caps`.
async fn node_with(st: &Arc<ServerState>, node: &'static str, caps: &[&str]) -> Conn<TcpStream> {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let s2 = Arc::clone(st);
    tokio::spawn(async move {
        let (s, _) = l.accept().await.unwrap();
        let (conn, _) = ws::accept_with_token(s).await.unwrap();
        let _ = server::serve_node(conn, node, &s2.hub, &s2.support).await;
    });
    let s = TcpStream::connect(addr).await.unwrap();
    let mut c = ws::connect(s, &format!("ws://{addr}/")).await.unwrap();
    let hello = v1::Hello {
        role: v1::Role::Node as i32,
        protocol_generations: vec![1],
        capabilities: caps.iter().map(|c| c.to_string()).collect(),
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
        producer_id: node.into(),
        seq: 1,
        at_ms: 1,
        body: Some(Body::NodeOnline(v1::NodeOnline {
            node_id: node.into(),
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

async fn window(addr: std::net::SocketAddr) -> Conn<TcpStream> {
    window_with(addr, false).await
}

/// A window; `paced`: it pays for relayed frames with credits (ADR-0139).
async fn window_with(addr: std::net::SocketAddr, paced: bool) -> Conn<TcpStream> {
    let s = TcpStream::connect(addr).await.unwrap();
    let mut c = ws::connect_with_token(s, &format!("ws://{addr}/"), "t")
        .await
        .unwrap();
    let sub = v1::Subscribe {
        relay_credits: paced,
        ..Default::default()
    };
    subscribe(&mut c, sub.encode_to_vec()).await;
    while recv(&mut c).await.kind != kinds::SNAPSHOT {}
    c
}

fn ok(request_id: String, result: command_ok::Result) -> Vec<u8> {
    v1::CommandResponse {
        request_id,
        result: Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(result),
        })),
    }
    .encode_to_vec()
}

/// Machine `b`: answers every command at once (an `agent.list` with nothing in it).
fn answer_everything(mut b: Conn<TcpStream>) {
    tokio::spawn(async move {
        while let Ok(Some(fr)) = b.recv().await {
            if (fr.stream_id, fr.kind) == (STREAM_COMMANDS, 0) {
                let req = v1::CommandRequest::decode(fr.payload.as_slice()).unwrap();
                let body = ok(
                    req.request_id,
                    command_ok::Result::AgentList(v1::AgentListResult::default()),
                );
                if b.send(&f(STREAM_COMMANDS, 1, body)).await.is_err() {
                    return;
                }
            }
        }
    });
}

/// Machine `a`: takes the first terminal subscription, answers it, then writes 4 KiB output frames on its stream as fast as the hub
/// takes them until `stop`. Counts the bytes written.
fn flood(mut a: Conn<TcpStream>, stop: Arc<AtomicBool>, bytes: Arc<AtomicU64>) {
    tokio::spawn(async move {
        let stream = loop {
            let fr = a.recv().await.unwrap().unwrap();
            if fr.stream_id >= FIRST_DYNAMIC_STREAM && fr.kind == 0 {
                let req = v1::CommandRequest::decode(fr.payload.as_slice()).unwrap();
                let body = ok(req.request_id, command_ok::Result::Empty(v1::Empty {}));
                a.send(&f(STREAM_COMMANDS, 1, body)).await.unwrap();
                break fr.stream_id;
            }
        };
        let chunk = vec![b'x'; 4096];
        while !stop.load(Ordering::Relaxed) {
            if a.send(&f(stream, 0, chunk.clone())).await.is_err() {
                return;
            }
            bytes.fetch_add(4096, Ordering::Relaxed);
        }
    });
}

/// A window that watches machine `a`'s terminal and reads everything it is sent, so the flood keeps flowing.
async fn watch(c: &mut Conn<TcpStream>) {
    let sub = v1::CommandRequest {
        request_id: "sub".into(),
        target_node: "a".into(),
        command: Some(command_request::Command::TerminalSubscribe(
            v1::TerminalSubscribe {
                terminal_id: "t1".into(),
                ..Default::default()
            },
        )),
        ..Default::default()
    };
    c.send(&f(FIRST_DYNAMIC_STREAM + 7, 0, sub.encode_to_vec()))
        .await
        .unwrap();
}

/// Sends `n` commands to machine `b`, one every 5 ms, reading everything else meanwhile; returns each round trip.
async fn round_trips(c: &mut Conn<TcpStream>, n: usize) -> Vec<Duration> {
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let id = format!("q{i}");
        let req = v1::CommandRequest {
            request_id: id.clone(),
            target_node: "b".into(),
            command: Some(command_request::Command::AgentList(v1::AgentList::default())),
            ..Default::default()
        };
        let sent = Instant::now();
        c.send(&f(STREAM_COMMANDS, 0, req.encode_to_vec()))
            .await
            .unwrap();
        loop {
            let fr = recv(c).await;
            if (fr.stream_id, fr.kind) == (STREAM_COMMANDS, 1)
                && v1::CommandResponse::decode(fr.payload.as_slice())
                    .unwrap()
                    .request_id
                    == id
            {
                out.push(sent.elapsed());
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    out
}

/// Keeps reading a flooded window that does not measure.
fn drain(mut c: Conn<TcpStream>) {
    tokio::spawn(async move { while let Ok(Some(_)) = c.recv().await {} });
}

fn report(name: &str, mut v: Vec<Duration>, bytes: u64, secs: f64) {
    v.sort();
    let p = |q: f64| v[((v.len() as f64 - 1.0) * q) as usize].as_secs_f64() * 1000.0;
    println!(
        "{name}: n={} p50={:.2} ms p95={:.2} ms p99={:.2} ms max={:.2} ms; flood {:.1} MB/s",
        v.len(),
        p(0.5),
        p(0.95),
        p(0.99),
        p(1.0),
        bytes as f64 / 1e6 / secs
    );
}

#[derive(Clone, Copy, PartialEq)]
enum Flood {
    None,
    SameWindow,
    OtherWindow,
}

async fn scenario(name: &str, flood_to: Flood) {
    let v = measure(flood_to, 400).await;
    report(name, v.0, v.1, v.2);
}

/// The round trips of `n` commands to machine `b`, the flood's bytes meanwhile, and the seconds it took.
async fn measure(flood_to: Flood, n: usize) -> (Vec<Duration>, u64, f64) {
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
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(server::run(l, Arc::clone(&st), None));
    let a = node(&st, "a").await;
    let b = node(&st, "b").await;
    answer_everything(b);
    let stop = Arc::new(AtomicBool::new(false));
    let bytes = Arc::new(AtomicU64::new(0));
    let mut me = window(addr).await;
    match flood_to {
        Flood::None => drop(a),
        Flood::SameWindow => {
            flood(a, Arc::clone(&stop), Arc::clone(&bytes));
            watch(&mut me).await;
        }
        Flood::OtherWindow => {
            flood(a, Arc::clone(&stop), Arc::clone(&bytes));
            let mut other = window(addr).await;
            watch(&mut other).await;
            drain(other);
        }
    }
    // Let the flood reach full speed first.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let started = Instant::now();
    let b0 = bytes.load(Ordering::Relaxed);
    let v = round_trips(&mut me, n).await;
    let secs = started.elapsed().as_secs_f64();
    stop.store(true, Ordering::Relaxed);
    (v, bytes.load(Ordering::Relaxed) - b0, secs)
}

/// R5: a node's answer reaches the window as soon as the hub has it. Every round trip used to wait for the window's loop to tick
/// (20 ms, `server.rs` `PUSH`): the median was never below 20 ms. The median of 20, so one stall of a loaded runner does not decide.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_commands_answer_does_not_wait_for_the_windows_next_tick() {
    let (mut v, _, _) = measure(Flood::None, 20).await;
    v.sort();
    assert!(v[v.len() / 2] < Duration::from_millis(10), "{v:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "measurement"]
async fn commands_to_one_machine_while_another_floods_output() {
    scenario("no flood", Flood::None).await;
    scenario("flood to another window", Flood::OtherWindow).await;
    scenario("flood to this window", Flood::SameWindow).await;
}

// ---- Input behind other panes' output (follow-ups, `scripts/perf-panes.mjs`): one window watches six terminals of one machine,
// five of them flooding, and reads slower than they write, as a browser drawing them does. A small frame on the sixth (a key's
// echo) must not wait behind the other five's backlog.

const PANES: u32 = 6;
const ECHO_PANE: u32 = PANES; // terminals t1..t6; t6 is the one typed into

/// What the window saw: how many other frames it read between the node writing an echo and the echo arriving, and how long it took.
#[derive(Default)]
struct Echoes {
    behind: Vec<u64>,
    waited: Vec<Duration>,
    lost: u64,
    /// Times the hub let the echo's own relay go (the window then subscribes again).
    echo_closed: u64,
}

/// Machine `a` with six terminals: answers every subscription (a window subscribes again after the hub closed a relay), floods 4 KiB
/// output frames on t1..t5's live streams until `stop`, and on t6 writes one small frame every 50 ms, noting when (`sent`) and how
/// many frames the window had read at that moment (`read_at_send`).
fn six_terminals(
    mut a: Conn<TcpStream>,
    stop: Arc<AtomicBool>,
    sent: Arc<std::sync::Mutex<Vec<(u64, Instant, u64)>>>,
    read: Arc<AtomicU64>,
) {
    tokio::spawn(async move {
        let mut live: std::collections::HashMap<u32, u32> = std::collections::HashMap::new(); // node stream -> pane
        let chunk = vec![b'x'; 4096];
        let mut next_echo = tokio::time::Instant::now() + Duration::from_millis(300);
        let mut n = 0u64;
        let mut turn = 0usize;
        let mut sends = 0u64;
        while !stop.load(Ordering::Relaxed) {
            // Requests and closes from the hub, looked at every 64 frames (a timed wait costs a timer tick, about 1 ms).
            sends += 1;
            while sends % 64 == 1 || live.is_empty() {
                let Ok(Ok(Some(fr))) =
                    tokio::time::timeout(Duration::from_millis(1), a.recv()).await
                else {
                    break;
                };
                if fr.stream_id >= FIRST_DYNAMIC_STREAM && fr.kind == 0 {
                    let req = v1::CommandRequest::decode(fr.payload.as_slice()).unwrap();
                    if let Some(command_request::Command::TerminalSubscribe(s)) = &req.command {
                        let pane: u32 = s.terminal_id.trim_start_matches('t').parse().unwrap();
                        live.insert(fr.stream_id, pane);
                    }
                    let body = ok(req.request_id, command_ok::Result::Empty(v1::Empty {}));
                    a.send(&f(STREAM_COMMANDS, 1, body)).await.unwrap();
                } else if fr.kind == agora_protocol::frame::STREAM_CLOSE {
                    live.remove(&fr.stream_id);
                }
                if !live.is_empty() && sends % 64 != 1 {
                    break;
                }
            }
            if tokio::time::Instant::now() >= next_echo {
                next_echo += Duration::from_millis(50);
                if let Some((&s, _)) = live.iter().find(|(_, &p)| p == ECHO_PANE) {
                    n += 1;
                    sent.lock()
                        .unwrap()
                        .push((n, Instant::now(), read.load(Ordering::Relaxed)));
                    if a.send(&f(s, 0, n.to_le_bytes().to_vec())).await.is_err() {
                        return;
                    }
                }
            }
            let floods: Vec<u32> = live
                .iter()
                .filter(|(_, &p)| p != ECHO_PANE)
                .map(|(&s, _)| s)
                .collect();
            if floods.is_empty() {
                tokio::time::sleep(Duration::from_millis(1)).await;
                continue;
            }
            turn = (turn + 1) % floods.len();
            if a.send(&f(floods[turn], 0, chunk.clone())).await.is_err() {
                return;
            }
        }
    });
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

/// One window watching all six terminals, reading at most `rate` bytes a second (paying with credits as it reads when `paced`); runs
/// for `secs` and reports what the echoes met.
async fn panes_in_one_window(rate: u64, secs: u64, paced: bool) -> (Echoes, u64) {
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
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(server::run(l, Arc::clone(&st), None));
    let a = node(&st, "a").await;
    let stop = Arc::new(AtomicBool::new(false));
    let sent = Arc::new(std::sync::Mutex::new(Vec::new()));
    let read = Arc::new(AtomicU64::new(0));
    six_terminals(a, Arc::clone(&stop), Arc::clone(&sent), Arc::clone(&read));
    let mut me = window_with(addr, paced).await;
    for pane in 1..=PANES {
        me.send(&subscribe_pane(pane)).await.unwrap();
    }
    let mut out = Echoes::default();
    let mut seen = std::collections::HashSet::new();
    let mut bytes = 0u64;
    let mut owed = 0u64;
    let started = Instant::now();
    let end = started + Duration::from_secs(secs);
    while Instant::now() < end {
        let Ok(Ok(Some(fr))) = tokio::time::timeout(Duration::from_millis(200), me.recv()).await
        else {
            continue;
        };
        read.fetch_add(1, Ordering::Relaxed);
        bytes += fr.payload.len() as u64;
        if paced && fr.stream_id >= FIRST_DYNAMIC_STREAM {
            owed += fr.payload.len() as u64;
            if owed >= 32 * 1024 {
                let c = v1::RelayCredit { bytes: owed };
                me.send(&f(STREAM_CONTROL, kinds::RELAY_CREDIT, c.encode_to_vec()))
                    .await
                    .unwrap();
                owed = 0;
            }
        }
        let pane = fr.stream_id.wrapping_sub(FIRST_DYNAMIC_STREAM);
        if (1..=PANES).contains(&pane) && fr.kind == agora_protocol::frame::STREAM_CLOSE {
            // The hub ended this relay (too far behind): subscribe again, as a window does.
            if pane == ECHO_PANE {
                out.echo_closed += 1;
            }
            me.send(&subscribe_pane(pane)).await.unwrap();
        } else if pane == ECHO_PANE && fr.kind == 0 && fr.payload.len() == 8 {
            let n = u64::from_le_bytes(fr.payload.as_slice().try_into().unwrap());
            if let Some(&(_, at, r)) = sent.lock().unwrap().iter().find(|(k, _, _)| *k == n) {
                if seen.insert(n) {
                    out.waited.push(at.elapsed());
                    out.behind.push(read.load(Ordering::Relaxed) - r - 1);
                }
            }
        }
        // Read no faster than `rate`, as a window that draws what it reads.
        let due = started + Duration::from_secs_f64(bytes as f64 / rate as f64);
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            tokio::time::sleep(wait).await;
        }
    }
    stop.store(true, Ordering::Relaxed);
    // An echo written in the last second may still be on its way: not counted as lost.
    let written = sent
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, at, _)| at.elapsed() > Duration::from_secs(1))
        .count() as u64;
    out.lost = written.saturating_sub(seen.len() as u64);
    (out, bytes)
}

fn report_echoes(name: &str, e: &Echoes, bytes: u64, secs: u64) {
    let mut w = e.waited.clone();
    w.sort();
    let mut b = e.behind.clone();
    b.sort();
    let p = |q: f64| w[((w.len() as f64 - 1.0) * q) as usize].as_secs_f64() * 1000.0;
    let pb = |q: f64| b[((b.len() as f64 - 1.0) * q) as usize];
    println!(
        "{name}: echoes {} (lost {}, its relay let go {} times), waited p50 {:.1} ms p95 {:.1} ms max {:.1} ms; frames read ahead of it p50 {} p95 {} max {}; window read {:.1} MB/s",
        w.len(),
        e.lost,
        e.echo_closed,
        p(0.5),
        p(0.95),
        p(1.0),
        pb(0.5),
        pb(0.95),
        pb(1.0),
        bytes as f64 / 1e6 / secs as f64
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "measurement"]
async fn a_keys_echo_while_five_other_panes_of_the_window_flood() {
    for (name, rate, paced) in [
        ("window reads 10 MB/s", 10_000_000, false),
        ("window reads 10 MB/s, pays with credits", 10_000_000, true),
        ("window reads 30 MB/s", 30_000_000, false),
        ("window reads 30 MB/s, pays with credits", 30_000_000, true),
    ] {
        let (e, bytes) = panes_in_one_window(rate, 6, paced).await;
        report_echoes(name, &e, bytes, 6);
    }
}

/// ADR-0139: a window that pays with credits and pays nothing is sent no more relayed bytes than the budget (plus the one frame that
/// crossed it). The flood keeps coming, so its relay falls 512 frames behind on the hub and is let go (ADR-0029: the window subscribes
/// again for a snapshot), never sent past the credit.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_paced_window_is_sent_no_more_than_its_credit() {
    /// Relayed payload bytes read within `wait`, and whether the hub closed the stream.
    async fn relayed_within(c: &mut Conn<TcpStream>, wait: Duration) -> (u64, bool) {
        let mut got = 0u64;
        let mut closed = false;
        let end = Instant::now() + wait;
        while let Ok(Ok(Some(fr))) =
            tokio::time::timeout(end.saturating_duration_since(Instant::now()), c.recv()).await
        {
            if fr.stream_id >= FIRST_DYNAMIC_STREAM && fr.kind == 0 {
                got += fr.payload.len() as u64;
            }
            if fr.stream_id >= FIRST_DYNAMIC_STREAM
                && fr.kind == agora_protocol::frame::STREAM_CLOSE
            {
                closed = true;
            }
        }
        (got, closed)
    }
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
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(server::run(l, Arc::clone(&st), None));
    let a = node(&st, "a").await;
    let stop = Arc::new(AtomicBool::new(false));
    // The six-terminal machine answers every subscription (also one made again) and floods t1.
    six_terminals(a, Arc::clone(&stop), Arc::default(), Arc::default());
    let mut me = window_with(addr, true).await;
    me.send(&subscribe_pane(1)).await.unwrap();
    let budget = 256 * 1024;
    let (first, closed_first) = relayed_within(&mut me, Duration::from_millis(800)).await;
    assert!(first >= budget - 4096 && first <= budget + 4096, "{first}");
    let (more, closed) = relayed_within(&mut me, Duration::from_millis(300)).await;
    assert_eq!(more, 0, "nothing more without credit");
    assert!(
        closed_first || closed,
        "the relay that fell behind is let go"
    );
    // Subscribed again, as a window does, and paying for what it reads as it reads it: far more than the budget comes through.
    me.send(&subscribe_pane(1)).await.unwrap();
    let credit = |bytes: u64| {
        f(
            STREAM_CONTROL,
            kinds::RELAY_CREDIT,
            v1::RelayCredit { bytes }.encode_to_vec(),
        )
    };
    // First it pays for what it read above; then for each frame as it comes.
    me.send(&credit(first)).await.unwrap();
    let mut paid_for = 0u64;
    let mut owed = 0u64;
    let paying_since = Instant::now();
    // Count progress, not the machine's throughput in half a second. The limit covers receiving, resubscribing and paying.
    let paid = tokio::time::timeout(Duration::from_secs(20), async {
        while paid_for <= 4 * budget {
            let Some(fr) = me.recv().await.unwrap() else {
                break;
            };
            if fr.stream_id == FIRST_DYNAMIC_STREAM + 1
                && fr.kind == agora_protocol::frame::STREAM_CLOSE
            {
                me.send(&subscribe_pane(1)).await.unwrap();
            }
            if fr.stream_id >= FIRST_DYNAMIC_STREAM && fr.kind == 0 {
                paid_for += fr.payload.len() as u64;
                owed += fr.payload.len() as u64;
                if owed >= 32 * 1024 {
                    me.send(&credit(owed)).await.unwrap();
                    owed = 0;
                }
            }
        }
    })
    .await;
    assert!(
        paid.is_ok() && paid_for > 4 * budget,
        "{paid_for} bytes while paying as it reads after {:?}; expected more than {} bytes within 20 s",
        paying_since.elapsed(),
        4 * budget
    );
    // A credit never raises the room above the budget, however large: what was in flight plus one budget, then quiet.
    me.send(&credit(10 * 1024 * 1024)).await.unwrap();
    let (capped, _) = relayed_within(&mut me, Duration::from_millis(500)).await;
    assert!(
        capped <= 2 * budget + 8192,
        "{capped} after a credit of 10 MiB"
    );
    stop.store(true, Ordering::Relaxed);
}

/// ADR-0166 step 3: one machine's updater floods output lines (`AGENT_SELF_UPDATE_OUTPUT`) at the hub while another machine's terminal
/// writes to the same owner window. The terminal's frames reach the window as quickly as without the flood: the lines are paced per
/// link and sent to the window a few per pass of its loop, after its terminal frames, which wake the loop at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_updaters_flood_does_not_delay_another_machines_terminal() {
    let self_update = agora_protocol::handshake::AGENT_SELF_UPDATE_V1;
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![self_update.into()],
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Tokens),
        assets: None,
        sessions: None,
    });
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(server::run(l, Arc::clone(&st), None));
    let mut a = node_with(&st, "a", &[self_update]).await;
    let mut b = node(&st, "b").await;
    let stop = Arc::new(AtomicBool::new(false));
    // Machine a: updater lines as fast as the hub takes them, a new update every 100 lines.
    let flooding = Arc::clone(&stop);
    let flooded = Arc::new(AtomicU64::new(0));
    let count = Arc::clone(&flooded);
    tokio::spawn(async move {
        let mut i: u64 = 0;
        while !flooding.load(Ordering::Relaxed) {
            let line = v1::AgentSelfUpdateOutput {
                update_id: format!("su-{}-0", i / 100),
                seq: i % 100 + 1,
                line: "x".repeat(200),
                ..Default::default()
            };
            if a.send(&f(
                STREAM_EVENTS,
                kinds::AGENT_SELF_UPDATE_OUTPUT,
                line.encode_to_vec(),
            ))
            .await
            .is_err()
            {
                return;
            }
            count.fetch_add(1, Ordering::Relaxed);
            i += 1;
        }
    });
    // Machine b: after the window subscribes, a small numbered frame every 2 ms, each send time kept.
    let sent: Arc<std::sync::Mutex<Vec<Instant>>> = Arc::default();
    let times = Arc::clone(&sent);
    let writing = Arc::clone(&stop);
    tokio::spawn(async move {
        let stream = loop {
            let fr = b.recv().await.unwrap().unwrap();
            if fr.stream_id >= FIRST_DYNAMIC_STREAM && fr.kind == 0 {
                let req = v1::CommandRequest::decode(fr.payload.as_slice()).unwrap();
                let body = ok(req.request_id, command_ok::Result::Empty(v1::Empty {}));
                b.send(&f(STREAM_COMMANDS, 1, body)).await.unwrap();
                break fr.stream_id;
            }
        };
        let mut n: u64 = 0;
        while !writing.load(Ordering::Relaxed) {
            times.lock().unwrap().push(Instant::now());
            if b.send(&f(stream, 0, n.to_le_bytes().to_vec()))
                .await
                .is_err()
            {
                return;
            }
            n += 1;
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    });
    let mut me = window(addr).await;
    let sub = v1::CommandRequest {
        request_id: "sub".into(),
        target_node: "b".into(),
        command: Some(command_request::Command::TerminalSubscribe(
            v1::TerminalSubscribe {
                terminal_id: "t1".into(),
                ..Default::default()
            },
        )),
        ..Default::default()
    };
    me.send(&f(FIRST_DYNAMIC_STREAM + 7, 0, sub.encode_to_vec()))
        .await
        .unwrap();
    let mut delays = Vec::new();
    let mut lines = 0usize;
    while delays.len() < 400 {
        let fr = recv(&mut me).await;
        if (fr.stream_id, fr.kind) == (STREAM_EVENTS, kinds::AGENT_SELF_UPDATE_OUTPUT) {
            lines += 1;
        } else if fr.stream_id == FIRST_DYNAMIC_STREAM + 7 && fr.kind == 0 && fr.payload.len() == 8
        {
            let n = u64::from_le_bytes(fr.payload.as_slice().try_into().unwrap());
            let at = sent.lock().unwrap()[usize::try_from(n).unwrap()];
            delays.push(at.elapsed());
        }
    }
    stop.store(true, Ordering::Relaxed);
    delays.sort();
    let median = delays[delays.len() / 2];
    println!(
        "terminal frames under an updater flood: median {median:?}, p95 {:?}; {} lines flooded, {lines} reached the window",
        delays[delays.len() * 95 / 100],
        flooded.load(Ordering::Relaxed)
    );
    assert!(lines > 0, "the updater's lines reach the owner's window");
    assert!(median < Duration::from_millis(10), "{delays:?}");
}
