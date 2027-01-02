//! t-19099: the window's yes/no takeover check, separately from callers that need the full record.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use agora_protocol::frame::{kinds, STREAM_CONTROL, STREAM_EVENTS};
use agora_protocol::ws::Conn;
use prost::Message;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;
use tokio::io::DuplexStream;

const BOUND: Duration = Duration::from_secs(30);
const WATCHDOG: Duration = Duration::from_secs(10);

fn frame(stream_id: u32, kind: u8, payload: Vec<u8>) -> agora_protocol::Frame {
    agora_protocol::Frame {
        stream_id,
        kind,
        payload,
        seq: None,
    }
}

struct Window {
    conn: Conn<DuplexStream>,
    serving: tokio::task::JoinHandle<Result<(), crate::server::ServeError>>,
}

impl Window {
    async fn opening(hub: Arc<Hub>) -> Self {
        let (client, server) = tokio::io::duplex(64 * 1024);
        let serving = tokio::spawn(async move {
            let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            let subscribe = frame(
                STREAM_EVENTS,
                kinds::SUBSCRIBE,
                agora_protocol::v1::Subscribe::default().encode_to_vec(),
            );
            crate::server::serve_client(conn, &hub, subscribe).await
        });
        let conn = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        Self { conn, serving }
    }

    async fn ping(&mut self) {
        self.conn
            .send(&frame(STREAM_CONTROL, kinds::PING, vec![7]))
            .await
            .unwrap();
        tokio::time::timeout(BOUND, async {
            loop {
                let f = self.conn.recv().await.unwrap().expect("a live window");
                if (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::PONG) {
                    assert_eq!(f.payload, [7]);
                    return;
                }
            }
        })
        .await
        .expect("the independent window answers a heartbeat");
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

struct Held {
    release: Option<mpsc::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
    held: Arc<AtomicBool>,
}

impl Held {
    fn cache_and_store(hub: &Arc<Hub>) -> Self {
        let (release, wait) = mpsc::channel();
        let (ready, taken) = mpsc::channel();
        let held = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let (hub, held) = (Arc::clone(hub), Arc::clone(&held));
            move || {
                // The same order as step_down, after its proof has been checked.
                let cache = hub.superseded.lock().unwrap();
                let store = hub.store().lock().unwrap();
                held.store(true, Ordering::Release);
                ready.send(()).unwrap();
                let _ = wait.recv_timeout(WATCHDOG);
                held.store(false, Ordering::Release);
                drop(store);
                drop(cache);
            }
        });
        taken.recv_timeout(BOUND).unwrap();
        Self {
            release: Some(release),
            thread: Some(thread),
            held,
        }
    }

    fn held(&self) -> bool {
        self.held.load(Ordering::Acquire)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        drop(self.release.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn kept_record() -> agora_protocol::v1::HubRecord {
    agora_protocol::v1::HubRecord {
        epoch: 2,
        hub_name: "other-hub".into(),
        ..Default::default()
    }
}

#[tokio::test(flavor = "current_thread")]
async fn opening_loads_the_takeover_cache_before_the_first_window() {
    for record in [None, Some(kept_record())] {
        let store = SqliteStore::open_in_memory().unwrap();
        if let Some(record) = &record {
            store
                .set_setting(crate::hub_record::SUPERSEDED_KEY, &record.encode_to_vec())
                .unwrap();
        }
        let hub = Arc::new(Hub::open(store).unwrap());
        let cached = hub
            .superseded
            .lock()
            .unwrap()
            .as_ref()
            .map(|value| value.as_ref().map(|(record, _)| record.clone()));
        assert_eq!(
            cached,
            Some(record.clone()),
            "Hub::open left the first takeover read to a window"
        );
        assert_eq!(hub.superseded_for_window(), record.is_some());
        if record.is_some() {
            let mut first = Window::opening(Arc::clone(&hub)).await;
            let result = tokio::time::timeout(BOUND, &mut first.serving)
                .await
                .unwrap()
                .unwrap();
            assert!(
                matches!(result, Err(crate::server::ServeError::Protocol(e)) if e.code == agora_protocol::ErrorCode::HubSuperseded)
            );
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_known_window_verdict_never_waits_for_the_cache_or_store() {
    // The independent window uses another test hub on this same single runtime worker, since a stepped-down hub cannot admit it.
    let probe = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
    let mut other = Window::opening(probe).await;
    other.ping().await;
    for record in [None, Some(kept_record())] {
        let store = SqliteStore::open_in_memory().unwrap();
        if let Some(record) = &record {
            store
                .set_setting(crate::hub_record::SUPERSEDED_KEY, &record.encode_to_vec())
                .unwrap();
        }
        let hub = Arc::new(Hub::open(store).unwrap());
        // Also primes the old implementation: this case is the mutex wait, independently of the startup-cache test.
        assert_eq!(hub.superseded(), record);
        let holding = Held::cache_and_store(&hub);
        let (entered, started) = tokio::sync::oneshot::channel();
        let checking = tokio::spawn({
            let hub = Arc::clone(&hub);
            async move {
                let _ = entered.send(());
                hub.superseded_for_window()
            }
        });
        tokio::time::timeout(BOUND, started).await.unwrap().unwrap();
        assert!(
            holding.held(),
            "the boolean check parked the runtime until the cache or store was released"
        );
        other.ping().await;
        assert!(
            holding.held(),
            "the independent window waited for the takeover check"
        );
        assert_eq!(
            checking.await.unwrap(),
            record.is_some(),
            "a busy cache is never a serving verdict on a stepped-down hub"
        );
        drop(holding);
    }
}

fn step_down_fixture() -> (Arc<Hub>, agora_protocol::v1::HubRecord) {
    use crate::devices::tests::Key;
    let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
    let key = Key::new();
    crate::devices::Devices::new(hub.store())
        .register("owner", &key.register("browser-1", "Owner", 1), 1)
        .unwrap();
    let group = hub.group_id().unwrap();
    let record = |name: &str, epoch| {
        let pem = crate::ca::Ca::generate(name)
            .unwrap()
            .cert_pem()
            .to_string();
        let mut record = agora_protocol::v1::HubRecord {
            group_id: group.clone(),
            epoch,
            serial: 1,
            hub_name: name.into(),
            addresses: vec![format!("{name}.local:7443")],
            ca_fingerprint: crate::hub_record::ca_fingerprint(&pem).unwrap(),
            ca_cert_pem: pem,
            issued_at_ms: 1,
            signer_device_id: "browser-1".into(),
            ..Default::default()
        };
        record.signature = key.sign(&agora_protocol::hub_record::signed_message(&record));
        record
    };
    let first = record("first-hub", 1);
    hub.publish_hub_record(first.clone(), 1).unwrap();
    let mut next = record("next-hub", 2);
    next.previous_record_hash = crate::hub_record::record_hash(&first);
    next.signature = key.sign(&agora_protocol::hub_record::signed_message(&next));
    (hub, next)
}

#[test]
fn a_failed_step_down_write_keeps_the_window_serving_and_can_be_retried() {
    let (hub, record) = step_down_fixture();
    assert!(!hub.superseded_for_window());
    let store = hub.shared_store();
    hub.set_between(Box::new(move || {
        store
            .lock()
            .unwrap()
            .execute_batch("PRAGMA query_only = ON")
            .unwrap();
    }));
    let failed = hub.step_down(&record, "machine", 5);
    hub.store()
        .lock()
        .unwrap()
        .execute_batch("PRAGMA query_only = OFF")
        .unwrap();
    assert!(failed.is_err(), "the durable write was supposed to fail");
    assert!(
        !hub.superseded_for_window(),
        "a failed write must not publish stepped-down state"
    );
    assert_eq!(hub.superseded(), None);
    assert_eq!(hub.step_down(&record, "machine", 6), Ok(true));
    assert!(hub.superseded_for_window());
    assert_eq!(hub.superseded(), Some(record));
}

/// Same compiler profile and function boundary on the before/after trees; batch means are not per-key UI latency.
#[test]
#[ignore = "a timing comparison, run by hand"]
fn measure_window_takeover_check() {
    let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
    assert!(!hub.superseded_for_window());
    for _ in 0..10_000 {
        std::hint::black_box(hub.superseded_for_window());
    }
    let checks = 1_000_000_u64;
    for sample in 0..10 {
        let began = std::time::Instant::now();
        for _ in 0..checks {
            std::hint::black_box(std::hint::black_box(&hub).superseded_for_window());
        }
        let total_ns = began.elapsed().as_nanos();
        println!(
            "window_takeover_check sample={sample} checks={checks} total_ns={total_ns} ns_per_check={:.3}",
            total_ns as f64 / checks as f64
        );
    }
}
