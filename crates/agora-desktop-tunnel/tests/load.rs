//! The tunnel under load, with a hub that answers late, stops in the middle of an answer or sends more than the page takes (t-13191).
//! What a person would notice: typing that waits for another request, a page that waits for ever, an app that grows with a download.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_desktop_tunnel::{open, Tunnel};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

const MIB: u64 = 1024 * 1024;
const SOON: Duration = Duration::from_secs(5);
/// Far more than the sockets, TLS and the tunnel's own buffers between the two ends may hold.
const BIG: u64 = 96 * MIB;
/// The most that may be on its way while nobody takes it. The systems' socket buffers are a few MiB at most.
const ON_ITS_WAY: u64 = 24 * MIB;

/// What the stand-in hub saw.
#[derive(Default)]
struct Seen {
    /// Requests for `/slow` that wait for `go`.
    waiting: AtomicUsize,
    go: Notify,
    /// Bytes of a `/big` answer handed to the connection, or of a `/take` request read from it.
    moved: AtomicU64,
    /// Lets `/take` read.
    take: Notify,
}

/// A hub with the pinned certificate that answers by path, one connection for each request, and the tunnel to it.
async fn hub_and_tunnel() -> (Tunnel, Arc<Seen>) {
    let ca = agora_hub::ca::Ca::generate("hub CA").unwrap();
    let (cert, key) = ca.issue_server(&["localhost".to_string()]).unwrap();
    let acceptor = agora_hub::tls::acceptor_with(&cert, &key, ca.cert_pem(), true).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(Seen::default());
    let hub = seen.clone();
    tokio::spawn(async move {
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            let (acceptor, seen) = (acceptor.clone(), hub.clone());
            tokio::spawn(async move {
                let Ok(mut s) = acceptor.accept(socket).await else {
                    return;
                };
                let mut head = Vec::new();
                let mut b = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if s.read_exact(&mut b).await.is_err() {
                        return;
                    }
                    head.push(b[0]);
                }
                let head = String::from_utf8(head).unwrap();
                match head.split(' ').nth(1).unwrap() {
                    "/slow" => {
                        let go = seen.go.notified();
                        seen.waiting.fetch_add(1, Ordering::SeqCst);
                        go.await;
                        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nlate").await;
                        let _ = s.shutdown().await;
                    }
                    // A hub that is killed in the middle: the connection ends with no more bytes and no TLS goodbye.
                    "/cut" => {
                        let _ = s
                            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nhalf")
                            .await;
                        let _ = s.flush().await;
                        let _ = s.get_mut().0.shutdown().await;
                    }
                    "/big" => {
                        let _ = s
                            .write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {BIG}\r\nConnection: close\r\n\r\n").as_bytes())
                            .await;
                        let piece = vec![7u8; 64 * 1024];
                        for _ in 0..BIG / piece.len() as u64 {
                            if s.write_all(&piece).await.is_err() {
                                return;
                            }
                            seen.moved.fetch_add(piece.len() as u64, Ordering::SeqCst);
                        }
                        let _ = s.shutdown().await;
                    }
                    "/take" => {
                        seen.take.notified().await;
                        let mut piece = vec![0u8; 64 * 1024];
                        while seen.moved.load(Ordering::SeqCst) < BIG {
                            let n = s.read(&mut piece).await.unwrap_or(0);
                            if n == 0 {
                                return;
                            }
                            seen.moved.fetch_add(n as u64, Ordering::SeqCst);
                        }
                        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                        let _ = s.shutdown().await;
                    }
                    "/ws" => {
                        let _ = s
                            .write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n")
                            .await;
                        while s.read_exact(&mut b).await.is_ok() {
                            if s.write_all(&b).await.is_err() {
                                return;
                            }
                        }
                    }
                    _ => {
                        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").await;
                        let _ = s.shutdown().await;
                    }
                }
            });
        }
    });
    (
        open(&addr.to_string(), ca.cert_pem(), 0).await.unwrap(),
        seen,
    )
}

async fn ask(to: SocketAddr, method: &str, path: &str, more: &str) -> TcpStream {
    let mut c = TcpStream::connect(to).await.unwrap();
    c.write_all(format!("{method} {path} HTTP/1.1\r\nHost: {to}\r\n{more}\r\n").as_bytes())
        .await
        .unwrap();
    c
}

/// The whole answer, until the connection ends (a reset is an end too). It ends in time, or the test fails.
async fn answer(mut c: TcpStream) -> Vec<u8> {
    let mut all = Vec::new();
    tokio::time::timeout(SOON, c.read_to_end(&mut all))
        .await
        .expect("the connection ends")
        .ok();
    all
}

async fn until(what: &str, ok: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !ok() {
        assert!(Instant::now() < end, "{what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The page's live connection, past the hub's 101.
async fn live(t: &Tunnel) -> TcpStream {
    let mut c = ask(
        t.local,
        "GET",
        "/ws",
        "Upgrade: websocket\r\nConnection: Upgrade\r\n",
    )
    .await;
    let (mut head, mut b) = (Vec::new(), [0u8; 1]);
    while !head.ends_with(b"\r\n\r\n") {
        tokio::time::timeout(SOON, c.read_exact(&mut b))
            .await
            .expect("the live connection opens")
            .unwrap();
        head.push(b[0]);
    }
    c
}

/// Twenty keys, one after the other, each back within [`SOON`]. The requests held meanwhile never end by themselves, so a key that waited
/// for one of them would not come back at all; no shorter time is asked, for a machine that stalls.
async fn type_keys(c: &mut TcpStream) {
    for key in 0..20u8 {
        c.write_all(&[key]).await.unwrap();
        let mut b = [0u8; 1];
        tokio::time::timeout(SOON, c.read_exact(&mut b))
            .await
            .expect("a key comes back")
            .unwrap();
        assert_eq!(b[0], key);
    }
}

/// Forty requests the hub has not answered and a download nobody reads hold up neither typing nor another request.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn answers_that_come_late_hold_up_neither_typing_nor_other_requests() {
    let (t, seen) = hub_and_tunnel().await;
    let mut keys = live(&t).await;
    let mut slow = Vec::new();
    for _ in 0..40 {
        slow.push(ask(t.local, "GET", "/slow", "").await);
    }
    let _unread = ask(t.local, "GET", "/big", "").await;
    until("the hub has the forty requests", || {
        seen.waiting.load(Ordering::SeqCst) == 40 && seen.moved.load(Ordering::SeqCst) > 0
    })
    .await;
    type_keys(&mut keys).await;
    assert!(answer(ask(t.local, "GET", "/page", "").await)
        .await
        .ends_with(b"ok"));
    seen.go.notify_waiters();
    for c in slow {
        assert!(answer(c).await.ends_with(b"late"));
    }
}

/// More requests at once than the tunnel takes: every one is answered once the hub answers, none is lost, and typing goes on meanwhile.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn more_requests_than_the_tunnel_takes_wait_and_are_all_answered() {
    let (t, seen) = hub_and_tunnel().await;
    let mut keys = live(&t).await;
    let mut slow = Vec::new();
    for _ in 0..150 {
        slow.push(ask(t.local, "GET", "/slow", "").await);
    }
    // One of the 64 places is the live connection's.
    until("the places are taken", || {
        seen.waiting.load(Ordering::SeqCst) == 63
    })
    .await;
    type_keys(&mut keys).await;
    let hub = seen.clone();
    let going = tokio::spawn(async move {
        loop {
            hub.go.notify_waiters();
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    for c in slow {
        assert!(answer(c).await.ends_with(b"late"));
    }
    going.abort();
    assert_eq!(seen.waiting.load(Ordering::SeqCst), 150);
}

/// A hub that dies in the middle of an answer ends the page's request: short of its length, so the page sees a failure.
#[tokio::test]
async fn a_hub_that_dies_in_an_answer_ends_the_request() {
    let (t, _) = hub_and_tunnel().await;
    let got = answer(ask(t.local, "GET", "/cut", "").await).await;
    assert!(got.ends_with(b"\r\n\r\nhalf"), "{got:?}");
    assert!(answer(ask(t.local, "GET", "/page", "").await)
        .await
        .ends_with(b"ok"));
}

/// Waits until `seen.moved` stands still, and gives it.
async fn at_rest(seen: &Seen) -> u64 {
    let mut last = u64::MAX;
    loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let now = seen.moved.load(Ordering::SeqCst);
        if now == last {
            return now;
        }
        last = now;
    }
}

/// A download the page does not read stops at the hub instead of filling the app's memory, and comes whole once it is read.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_download_nobody_reads_stops_at_the_hub() {
    let (t, seen) = hub_and_tunnel().await;
    let mut c = ask(t.local, "GET", "/big", "").await;
    let on_its_way = at_rest(&seen).await;
    assert!(on_its_way < ON_ITS_WAY, "{on_its_way} bytes taken");
    let mut piece = vec![0u8; 256 * 1024];
    let mut got = 0u64;
    loop {
        let n = tokio::time::timeout(SOON, c.read(&mut piece))
            .await
            .unwrap()
            .unwrap();
        if n == 0 {
            break;
        }
        got += n as u64;
    }
    assert!(got > BIG && got < BIG + 1024, "{got} of {BIG}");
}

/// The same the other way: an upload the hub does not take stops at the page, and arrives whole afterwards.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_upload_the_hub_does_not_take_stops_at_the_page() {
    let (t, seen) = hub_and_tunnel().await;
    let c = ask(
        t.local,
        "POST",
        "/take",
        &format!("Content-Length: {BIG}\r\n"),
    )
    .await;
    let (from_tunnel, mut to_tunnel) = c.into_split();
    let sent = Arc::new(Seen::default());
    let count = sent.clone();
    let sending = tokio::spawn(async move {
        let piece = vec![9u8; 64 * 1024];
        for _ in 0..BIG / piece.len() as u64 {
            to_tunnel.write_all(&piece).await.unwrap();
            count.moved.fetch_add(piece.len() as u64, Ordering::SeqCst);
        }
        to_tunnel
    });
    let on_its_way = at_rest(&sent).await;
    assert!(on_its_way < ON_ITS_WAY, "{on_its_way} bytes taken");
    seen.take.notify_one();
    let to_tunnel = sending.await.unwrap();
    let got = answer(from_tunnel.reunite(to_tunnel).unwrap()).await;
    assert!(got.starts_with(b"HTTP/1.1 200 "));
    assert_eq!(seen.moved.load(Ordering::SeqCst), BIG);
}

/// A hub that stands still (its machine sleeps, the process is stopped) still has its connections taken by the system. A request to
/// it ends after the ten seconds a handshake gets, so the page can say that nothing answers.
#[tokio::test]
async fn a_hub_that_stands_still_ends_the_request() {
    let ca = agora_hub::ca::Ca::generate("hub CA").unwrap();
    let still = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = still.local_addr().unwrap();
    let t = open(&addr.to_string(), ca.cert_pem(), 0).await.unwrap();
    let mut c = ask(t.local, "GET", "/page", "").await;
    let mut all = Vec::new();
    tokio::time::timeout(Duration::from_secs(20), c.read_to_end(&mut all))
        .await
        .expect("the connection ends")
        .ok();
    assert!(all.is_empty(), "{all:?}");
}
