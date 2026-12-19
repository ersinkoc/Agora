//! ADR-0088 Amendment A and ADR-0022: a command to a node (a keystroke is one) is not held up by a preview's bytes on the same link.
//! The hub writes preview frames only while no command waits, so a command waits at most for the frame already being written and for
//! what the socket already holds. Measured here through the hub's real node link (a fake node on the other end): the round trip of a
//! command alone, and while a preview floods the link toward the node. `cargo test -p agora-hub --test preview_priority -- --ignored
//! --nocapture` prints the numbers; the test fails when the flooded p95 is over 50 ms.
//!
//! The second measurement puts a slow link between them (a userspace shaper: a rate and a one-way delay each way, its own receive buffer
//! kept small so that only the hub's send buffer queues, as on a real link): `AGORA_SHAPE_RATE` bytes a second (default 1 250 000,
//! 10 Mbit/s), `AGORA_SHAPE_DELAY_MS` (default 20), `AGORA_SHAPE_WINDOW` (each connection's credit, default a node's 262 144; 0: none) and
//! `AGORA_SHAPE_CONNECTIONS` (default 1). It prints the round trip alone and while a preview floods, and how much a command
//! waited behind preview bytes the kernel already held. The hub's socket keeps at most ADR-0193's cap unsent, as the hub's own does
//! for a machine; `AGORA_SHAPE_UNSENT` sets another (0: none, the kernel's own buffer, as before ADR-0193). Both measurements use it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_hub::enroll::Lockout;
use agora_hub::hub::Hub;
use agora_hub::server::{self, ClientAuth, ServerState};
use agora_hub::store::SqliteStore;
use agora_protocol::frame::{kinds, FIRST_DYNAMIC_STREAM, STREAM_COMMANDS, STREAM_CONTROL};
use agora_protocol::handshake::Support;
use agora_protocol::v1::{self, command_request as cr, command_response};
use agora_protocol::ws::{self, Conn};
use agora_protocol::Frame;
use prost::Message;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpSocket, TcpStream};

struct Tokens;
impl ClientAuth for Tokens {
    fn check(&self, _token: &str) -> bool {
        false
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

async fn recv(c: &mut Conn<TcpStream>) -> Frame {
    c.recv().await.unwrap().unwrap()
}

/// A slow link to `to`: what goes either way is read at most `rate` bytes a second and delivered `delay` later. The side toward `to`
/// keeps a small receive buffer, so what the link has not taken yet waits in the sender's own send buffer (as it does on a real link,
/// whose receiver reads at once).
async fn shaper(to: SocketAddr, rate: f64, delay: Duration) -> SocketAddr {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        let (near, _) = l.accept().await.unwrap();
        let sock = TcpSocket::new_v4().unwrap();
        sock.set_recv_buffer_size(32 * 1024).unwrap();
        let far = sock.connect(to).await.unwrap();
        near.set_nodelay(true).unwrap();
        far.set_nodelay(true).unwrap();
        let (near_r, near_w) = near.into_split();
        let (far_r, far_w) = far.into_split();
        tokio::spawn(pump(far_r, near_w, rate, delay));
        tokio::spawn(pump(near_r, far_w, rate, delay));
    });
    addr
}

/// One direction of [`shaper`]: a token bucket on the reads, then each chunk waits out the delay.
async fn pump(
    mut r: tokio::net::tcp::OwnedReadHalf,
    mut w: tokio::net::tcp::OwnedWriteHalf,
    rate: f64,
    delay: Duration,
) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
    tokio::spawn(async move {
        while let Some((at, bytes)) = rx.recv().await {
            tokio::time::sleep_until(at.into()).await;
            if w.write_all(&bytes).await.is_err() {
                return;
            }
        }
    });
    let mut buf = vec![0u8; 8 * 1024];
    let mut next = Instant::now();
    loop {
        let n = match r.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        let now = Instant::now();
        next = next.max(now) + Duration::from_secs_f64(n as f64 / rate);
        if tx.send((next + delay, buf[..n].to_vec())).is_err() {
            return;
        }
        tokio::time::sleep_until(next.into()).await;
    }
}

/// A node connected to the hub's real link loop, through a [`shaper`] (`rate` bytes a second, one-way `delay`) when one is given;
/// returns the hub and the node's end.
async fn linked_through(shape: Option<(f64, Duration)>) -> (Arc<ServerState>, Conn<TcpStream>) {
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec!["preview.v1".into()],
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
    let hub = Arc::clone(&st);
    tokio::spawn(async move {
        let (s, _) = l.accept().await.unwrap();
        // ADR-0193: the hub caps what a machine's link keeps unsent, as `server/accept.rs` does once the peer shows its
        // certificate (`AGORA_SHAPE_UNSENT`, default the hub's; 0: the kernel's own buffer, as before).
        let unsent = std::env::var("AGORA_SHAPE_UNSENT")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(agora_platform::LINK_UNSENT_BYTES);
        if unsent > 0 {
            let _ = agora_platform::limit_unsent(&s, unsent);
        }
        let (conn, _) = ws::accept_with_token(s).await.unwrap();
        let _ = server::serve_node(conn, "n", &hub.hub, &hub.support).await;
    });
    let addr = match shape {
        Some((rate, delay)) => shaper(addr, rate, delay).await,
        None => addr,
    };
    let s = TcpStream::connect(addr).await.unwrap();
    let mut c = ws::connect(s, &format!("ws://{addr}/")).await.unwrap();
    let hello = v1::Hello {
        known_hub_epoch: 0,
        hub_record: None,
        role: v1::Role::Node as i32,
        protocol_generations: vec![1],
        capabilities: vec!["preview.v1".into()],
        build: "t".into(),
        locale: None,
    };
    c.send(&f(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
        .await
        .unwrap();
    assert_eq!(recv(&mut c).await.kind, kinds::WELCOME);
    c.send(&f(
        STREAM_CONTROL,
        kinds::RESUME,
        v1::Resume::default().encode_to_vec(),
    ))
    .await
    .unwrap();
    assert_eq!(recv(&mut c).await.kind, kinds::RESUME_OK);
    (st, c)
}

fn ok(request_id: String, result: Option<v1::command_ok::Result>) -> Vec<u8> {
    v1::CommandResponse {
        request_id,
        result: Some(command_response::Result::Ok(v1::CommandOk { result })),
    }
    .encode_to_vec()
}

fn percentile(v: &mut [Duration], p: f64) -> Duration {
    v.sort();
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a measurement: run with --ignored --nocapture"]
async fn a_command_is_not_held_up_by_a_preview_flooding_the_link() {
    let (alone, flooded, rate) = measure(None, None, 1).await;
    println!("command round trip alone: p50 {:?} p95 {:?}; while a preview carries {rate:.0} MB/s to the node: p50 {:?} p95 {:?}", alone.0, alone.1, flooded.0, flooded.1);
    assert!(rate > 1.0, "the preview really flowed ({rate:.1} MB/s)");
    assert!(
        flooded.1 < Duration::from_millis(50),
        "a command waited {:?} behind preview bytes",
        flooded.1
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a measurement over a shaped link: run with --ignored --nocapture"]
async fn a_command_over_a_slow_link_waits_for_what_the_kernel_holds_of_a_preview() {
    let rate: f64 = std::env::var("AGORA_SHAPE_RATE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1_250_000.0);
    let delay = Duration::from_millis(
        std::env::var("AGORA_SHAPE_DELAY_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(20),
    );
    let window: u32 = std::env::var("AGORA_SHAPE_WINDOW")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(262_144);
    let connections: usize = std::env::var("AGORA_SHAPE_CONNECTIONS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let (alone, flooded, flowed) = measure(
        Some((rate, delay)),
        (window > 0).then_some(window),
        connections,
    )
    .await;
    let waited = flooded.1.saturating_sub(alone.1);
    println!(
        "over a link of {:.1} Mbit/s and {delay:?} each way, {connections} preview connection(s) with a {window} byte window (0: none): command round trip alone p50 {:?} p95 {:?}; while a preview carries {flowed:.2} MB/s: p50 {:?} p95 {:?}; a command waits up to {waited:?} behind preview bytes ({:.0} KiB at the link's rate)",
        rate * 8.0 / 1e6, alone.0, alone.1, flooded.0, flooded.1, waited.as_secs_f64() * rate / 1024.0
    );
    assert!(
        flowed * 1e6 > rate * 0.5,
        "the preview filled the link ({flowed:.2} MB/s of {:.2})",
        rate / 1e6
    );
}

/// The command round trip's (p50, p95) alone and while a preview floods the link toward the node, and the preview's MB/s meanwhile.
/// `window`: the credit a connection starts with and the node grants back as it takes the bytes (a real node's is 256 KiB,
/// `preview::Budgets`); `None` floods with no credit at all. `connections`: how many preview connections flood at once.
async fn measure(
    shape: Option<(f64, Duration)>,
    window: Option<u32>,
    connections: usize,
) -> ((Duration, Duration), (Duration, Duration), f64) {
    let (st, mut node) = linked_through(shape).await;
    // A slow link makes each round long: fewer of them.
    let rounds = if shape.is_some() { 40 } else { 200 };
    let preview_bytes = Arc::new(AtomicU64::new(0));
    // The node: answers every command at once (a `PreviewConnect` with a window large enough to flood), and counts preview bytes.
    let counted = Arc::clone(&preview_bytes);
    tokio::spawn(async move {
        // Bytes taken on each stream and not credited back yet: credit goes back at half the window, as the hub's own side does.
        let mut owed = std::collections::HashMap::<u32, u64>::new();
        loop {
            let fr = recv(&mut node).await;
            match (fr.stream_id, fr.kind) {
                (s, 0) if s == STREAM_COMMANDS || s >= FIRST_DYNAMIC_STREAM => {
                    let req = v1::CommandRequest::decode(fr.payload.as_slice()).unwrap();
                    let result = match req.command {
                        Some(cr::Command::PreviewConnect(_)) => Some(
                            v1::command_ok::Result::PreviewConnect(v1::PreviewConnectResult {
                                max_chunk_bytes: 16_384,
                                window_bytes: window.unwrap_or(u32::MAX),
                                ..Default::default()
                            }),
                        ),
                        _ => None,
                    };
                    node.send(&f(STREAM_COMMANDS, 1, ok(req.request_id, result)))
                        .await
                        .unwrap();
                }
                (s, kinds::PREVIEW_DATA) if s >= FIRST_DYNAMIC_STREAM => {
                    counted.fetch_add(fr.payload.len() as u64, Ordering::Relaxed);
                    if let Some(w) = window {
                        let o = owed.entry(s).or_default();
                        *o += fr.payload.len() as u64;
                        if *o >= u64::from(w / 2) {
                            let grant = v1::PreviewCredit {
                                bytes: u32::try_from(*o).unwrap_or(u32::MAX),
                            };
                            *o = 0;
                            node.send(&f(s, kinds::PREVIEW_CREDIT, grant.encode_to_vec()))
                                .await
                                .unwrap();
                        }
                    }
                }
                _ => {}
            }
        }
    });
    let router = Arc::clone(st.hub.router());
    let round = || {
        let router = Arc::clone(&router);
        async move {
            let at = Instant::now();
            let reply = router
                .send(
                    "n",
                    v1::CommandRequest {
                        command: Some(cr::Command::AgentList(v1::AgentList::default())),
                        ..Default::default()
                    },
                )
                .unwrap();
            tokio::time::timeout(Duration::from_secs(10), reply)
                .await
                .unwrap()
                .unwrap();
            at.elapsed()
        }
    };
    // Alone.
    let mut alone = Vec::new();
    for _ in 0..rounds {
        alone.push(round().await);
    }
    // While a preview floods the link toward the node, 16 KiB frames as fast as the hub takes them.
    let mut floods = Vec::new();
    for i in 0..connections {
        let mut link = router
            .connect_preview("n", &format!("fwd-bench-{i}"))
            .await
            .unwrap();
        floods.push(tokio::spawn(async move {
            let chunk = vec![0u8; 16_384];
            // As the hub's own side sends a browser's bytes: only as far as the node's credit goes.
            let mut credit = window.map_or(u64::MAX, u64::from);
            loop {
                if credit < chunk.len() as u64 {
                    match link.recv().await {
                        Some(fr) if fr.kind == kinds::PREVIEW_CREDIT => {
                            if let Ok(c) = v1::PreviewCredit::decode(fr.payload.as_slice()) {
                                credit = credit.saturating_add(u64::from(c.bytes));
                            }
                        }
                        Some(_) => {}
                        None => return,
                    }
                    continue;
                }
                if !link.send(kinds::PREVIEW_DATA, chunk.clone()).await {
                    return;
                }
                credit = credit.saturating_sub(chunk.len() as u64);
            }
        }));
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = preview_bytes.load(Ordering::Relaxed);
    let started = Instant::now();
    let mut flooded = Vec::new();
    for _ in 0..rounds {
        flooded.push(round().await);
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    let rate = (preview_bytes.load(Ordering::Relaxed) - before) as f64
        / started.elapsed().as_secs_f64()
        / 1e6;
    for flood in floods {
        flood.abort();
    }
    let alone = (percentile(&mut alone, 0.5), percentile(&mut alone, 0.95));
    let flooded = (
        percentile(&mut flooded, 0.5),
        percentile(&mut flooded, 0.95),
    );
    (alone, flooded, rate)
}
