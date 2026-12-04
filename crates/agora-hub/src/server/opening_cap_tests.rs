//! K16: under a flood of connections still opening from one address, the owner still gets in. The hub here counts loopback (its
//! own gate never does), so 127.0.0.1 plays the flooding address and ::1 or 127.0.0.2 the owner's signed-in one.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::opening::{OpeningGate, MAX_KEYS};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const CAP: u16 = 4;
/// Well under the 25 s a connection may take to open, so a closed connection here was refused, not timed out.
const BOUND: Duration = Duration::from_secs(5);
const FLOODER: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

struct Tokens;
impl ClientAuth for Tokens {
    fn check(&self, token: &str) -> bool {
        token == "good-token"
    }
}

/// A hub without TLS listening on each of `addrs` that can be bound, one gate for all; the addresses it listens on.
async fn serve(addrs: &[&str]) -> (Arc<ServerState>, Vec<SocketAddr>) {
    serve_with(addrs, None).await
}

async fn serve_with(
    addrs: &[&str],
    sessions: Option<Arc<dyn crate::web::SessionApi>>,
) -> (Arc<ServerState>, Vec<SocketAddr>) {
    let hub = Hub::open(SqliteStore::open_in_memory().unwrap())
        .unwrap()
        .with_opening_gate(OpeningGate::with(CAP, MAX_KEYS, false));
    let state = Arc::new(ServerState {
        hub: Arc::new(hub),
        support: Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Tokens),
        assets: None,
        sessions,
    });
    let mut bound = Vec::new();
    for addr in addrs {
        let Ok(l) = TcpListener::bind(addr).await else {
            continue;
        };
        bound.push(l.local_addr().unwrap());
        tokio::spawn(accept_connections(l, Arc::clone(&state), || None));
    }
    (state, bound)
}

/// Waits for `cond` (the accept loop runs on its own task); false if it does not hold within [`BOUND`].
async fn until(cond: impl Fn() -> bool) -> bool {
    let end = tokio::time::Instant::now() + BOUND;
    while !cond() {
        if tokio::time::Instant::now() > end {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    true
}

/// Asks for a page and reads the start of the answer: an HTTP status line when the hub took the connection, nothing (closed) when
/// it refused it.
async fn answered(mut s: TcpStream) -> bool {
    let _ = s.write_all(b"GET / HTTP/1.1\r\nHost: hub\r\n\r\n").await;
    let mut buf = [0u8; 16];
    match tokio::time::timeout(BOUND, s.read(&mut buf)).await {
        Ok(Ok(n)) if n > 0 => buf[..n].starts_with(b"HTTP/1.1 "),
        Ok(_) => false,
        Err(_) => panic!("neither answered nor closed within {BOUND:?}"),
    }
}

/// Where the owner's signed-in window comes from: ::1 to the IPv6 listener, or 127.0.0.2 (another loopback address, on Linux) to the
/// IPv4 one. Both are a different address from the flood's 127.0.0.1 under the test's gate, which counts loopback.
#[derive(Debug, Clone, Copy)]
enum Owner {
    V6(SocketAddr),
    Alias(SocketAddr),
}

const ALIAS: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 2);

impl Owner {
    fn ip(self) -> IpAddr {
        match self {
            Self::V6(_) => IpAddr::V6(Ipv6Addr::LOCALHOST),
            Self::Alias(_) => IpAddr::V4(ALIAS),
        }
    }

    fn url(self) -> String {
        match self {
            Self::V6(a) | Self::Alias(a) => format!("ws://{a}/"),
        }
    }

    async fn connect(self) -> TcpStream {
        match self {
            Self::V6(a) => TcpStream::connect(a).await.unwrap(),
            Self::Alias(a) => {
                let s = tokio::net::TcpSocket::new_v4().unwrap();
                s.bind(SocketAddr::new(IpAddr::V4(ALIAS), 0)).unwrap();
                s.connect(a).await.unwrap()
            }
        }
    }
}

/// Every owner address this machine has; the test fails when it has none, so its owner half never passes by being skipped.
fn owners(v4: SocketAddr, v6: Option<SocketAddr>) -> Vec<Owner> {
    let mut all: Vec<Owner> = v6.map(Owner::V6).into_iter().collect();
    let alias =
        tokio::net::TcpSocket::new_v4().and_then(|s| s.bind(SocketAddr::new(IpAddr::V4(ALIAS), 0)));
    if alias.is_ok() {
        all.push(Owner::Alias(v4));
    }
    assert!(
        !all.is_empty(),
        "neither ::1 nor 127.0.0.2 is usable here: K16's owner half cannot run"
    );
    all
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flood_from_one_address_is_capped_and_a_signed_in_address_still_gets_in() {
    let (state, addrs) = serve(&["127.0.0.1:0", "[::1]:0"]).await;
    let gate = Arc::clone(state.hub.opening_gate());
    let v4 = addrs[0];
    let owners = owners(v4, addrs.get(1).copied());

    // The owner signs in (a window whose token proves it): its slot is given back while the connection stays open.
    let mut windows = Vec::new();
    for owner in &owners {
        let s = owner.connect().await;
        let mut ws = agora_protocol::ws::connect_with_token(s, &owner.url(), "good-token")
            .await
            .unwrap();
        ws.send(&Frame {
            stream_id: STREAM_EVENTS,
            kind: kinds::SUBSCRIBE,
            seq: None,
            payload: v1::Subscribe::default().encode_to_vec(),
        })
        .await
        .unwrap();
        let welcome = tokio::time::timeout(BOUND, ws.recv()).await;
        assert!(matches!(welcome, Ok(Ok(Some(f))) if f.kind == kinds::WELCOME));
        assert!(
            until(|| gate.opening(owner.ip()) == 0).await,
            "{owner:?}: the proof gives the slot back"
        );
        windows.push(ws);
    }

    // The flood: CAP connections from 127.0.0.1 that never say anything hold every slot of that address.
    let mut flood = Vec::new();
    for _ in 0..CAP {
        flood.push(TcpStream::connect(v4).await.unwrap());
    }
    assert!(until(|| gate.opening(FLOODER) == CAP).await);
    // One more from there is closed at once, unanswered.
    assert!(!answered(TcpStream::connect(v4).await.unwrap()).await);
    assert_eq!(gate.opening(FLOODER), CAP);

    // Meanwhile each signed-in address opens more than the cap at once, and every one is answered.
    for owner in &owners {
        let mut many = Vec::new();
        for _ in 0..CAP + 2 {
            many.push(owner.connect().await);
        }
        for s in many {
            assert!(
                answered(s).await,
                "{owner:?}: a signed-in address is never refused"
            );
        }
        assert_eq!(
            gate.opening(owner.ip()),
            0,
            "{owner:?}: nothing of it is counted"
        );
    }

    // Once the flood's connections end, the address gets in again.
    drop(flood);
    assert!(until(|| gate.opening(FLOODER) == 0).await);
    assert!(answered(TcpStream::connect(v4).await.unwrap()).await);
    drop(windows);
}

/// Sign-in routes that only carry the owner's proxy rules (nothing here signs in).
struct Proxied(crate::proxy::ProxyHandle);
impl crate::web::SessionApi for Proxied {
    fn sign_in<'a>(
        &'a self,
        _req: &'a crate::web::SignInRequest<'a>,
    ) -> crate::web::SessionReply<'a, crate::web::SignInReply> {
        Box::pin(std::future::pending())
    }
    fn proxy(&self) -> Option<&crate::proxy::ProxyHandle> {
        Some(&self.0)
    }
}

/// A proxy the owner trusts speaks for all its visitors: the accept loop never counts it (it must limit them itself). A proxy on
/// the hub's own machine is loopback, which the proxy rules trust, so 127.0.0.1 plays it here.
#[tokio::test(flavor = "multi_thread")]
async fn a_trusted_proxy_is_never_held_by_the_cap() {
    let trust = crate::proxy::ProxyTrust::new(
        "x-forwarded-for",
        &["hub.example.com".to_string()],
        &["10.1.2.3".parse().unwrap()],
    )
    .unwrap();
    let sessions: Arc<dyn crate::web::SessionApi> =
        Arc::new(Proxied(crate::proxy::ProxyHandle::fixed(Some(trust))));
    let (state, addrs) = serve_with(&["127.0.0.1:0"], Some(sessions)).await;
    let gate = Arc::clone(state.hub.opening_gate());
    let mut idle = Vec::new();
    for _ in 0..CAP + 3 {
        idle.push(TcpStream::connect(addrs[0]).await.unwrap());
    }
    assert!(answered(TcpStream::connect(addrs[0]).await.unwrap()).await);
    assert_eq!(gate.opening(FLOODER), 0);
    assert_eq!(gate.keys(), 0);
    drop(idle);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_token_proves_nothing_and_its_slot_is_held_until_it_ends() {
    let (state, addrs) = serve(&["127.0.0.1:0"]).await;
    let gate = Arc::clone(state.hub.opening_gate());
    let v4 = addrs[0];
    let s = TcpStream::connect(v4).await.unwrap();
    let mut ws = agora_protocol::ws::connect_with_token(s, &format!("ws://{v4}/"), "bad-token")
        .await
        .unwrap();
    assert_eq!(gate.opening(FLOODER), 1, "upgraded, not proven");
    ws.send(&Frame {
        stream_id: STREAM_EVENTS,
        kind: kinds::SUBSCRIBE,
        seq: None,
        payload: v1::Subscribe::default().encode_to_vec(),
    })
    .await
    .unwrap();
    // Refused: the connection ends and so does its slot; nothing is signed in.
    assert!(matches!(
        tokio::time::timeout(BOUND, ws.recv()).await,
        Ok(Ok(None)) | Ok(Err(_))
    ));
    assert!(until(|| gate.opening(FLOODER) == 0).await);
    assert_eq!(gate.keys(), 0, "a refused token signs nothing in");
}

/// The accept path's cost end to end (K16): sequential page requests over loopback, each a new connection, with loopback exempt
/// (the hub's own gate) and counted (every connection takes and gives back a slot).
/// `cargo test --release -p agora-hub --lib opening_cap_tests::cost -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement, run by hand"]
async fn cost() {
    const N: u32 = 3_000;
    for (name, gate) in [
        ("exempt", OpeningGate::default()),
        ("counted", OpeningGate::with(CAP, MAX_KEYS, false)),
    ] {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap())
            .unwrap()
            .with_opening_gate(gate);
        let state = Arc::new(ServerState {
            hub: Arc::new(hub),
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
        let accepting = tokio::spawn(accept_connections(l, Arc::clone(&state), || None));
        for _ in 0..200 {
            assert!(answered(TcpStream::connect(addr).await.unwrap()).await);
        }
        let mut times = Vec::with_capacity(N as usize);
        for _ in 0..N {
            let start = std::time::Instant::now();
            assert!(answered(TcpStream::connect(addr).await.unwrap()).await);
            times.push(start.elapsed().as_nanos() as u64);
        }
        times.sort_unstable();
        let mean = times.iter().sum::<u64>() / u64::from(N);
        println!(
            "{name}: mean {:.1} µs, p50 {:.1} µs, p99 {:.1} µs per connection",
            mean as f64 / 1e3,
            times[times.len() / 2] as f64 / 1e3,
            times[times.len() * 99 / 100] as f64 / 1e3
        );
        accepting.abort();
    }
}
