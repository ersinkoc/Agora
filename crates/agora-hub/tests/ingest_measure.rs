//! Measurement only (t-5140): what ingest costs per event with the store on disk. `Hub::ingest` (the hub's lock held: the store's
//! append and everything else) for writable board changes the hub folds and publishes to one draining subscriber, with SQLite's
//! automatic checkpoint inside the commits (as before t-5140) and with the hub's own checkpoint thread (`checkpoint`); and the store's
//! `append` alone. Also the bytes written per event (`/proc/self/io` write_bytes, Linux).
//! Run with `cargo test --release -p agora-hub --test ingest_measure -- --ignored --nocapture`.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::time::{Duration, Instant};

use agora_hub::{
    hub::Hub,
    session::{Ingest, NodeSession},
    store::EventStore,
    store::SqliteStore,
};
use agora_protocol::handshake::Support;
use agora_protocol::v1::{self, event::Body, local_task_board_changed::Task};
use prost::Message;

const N: u64 = 100_000;

fn written() -> u64 {
    std::fs::read_to_string("/proc/self/io")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| {
                    l.strip_prefix("write_bytes:")
                        .map(|v| v.trim().parse().ok())
                })
                .flatten()
        })
        .unwrap_or(0)
}

/// Event 1: "n" finds a checkout of project "p", which makes it a board member. After it: a writable board change from "n" that
/// updates one of 50 cards, as the t-803 load does.
fn event(seq: u64) -> Vec<u8> {
    let body = if seq == 1 {
        Body::CheckoutDiscovered(v1::CheckoutDiscovered {
            node_id: "n".into(),
            checkout_id: "repo".into(),
            project_id: "p".into(),
            path: "/project".into(),
        })
    } else {
        board(seq)
    };
    v1::Event {
        producer_id: "n".into(),
        seq,
        at_ms: 1_000 + seq,
        body: Some(body),
    }
    .encode_to_vec()
}

fn board(seq: u64) -> Body {
    Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged {
        team_only: false,
        project_id: "p".into(),
        revision: seq,
        state: v1::LocalTaskBoardState::Writable as i32,
        task: Some(Task::Upsert(v1::LocalTaskBoardRow {
            task_id: format!("c{}", seq % 50),
            title: format!("Updated card {seq}"),
            ..Default::default()
        })),
    })
}

fn pct(samples: &mut [Duration], p: f64) -> f64 {
    samples.sort_unstable();
    let i = ((samples.len() as f64 - 1.0) * p).round() as usize;
    samples[i].as_secs_f64() * 1e6
}

fn report(name: &str, total: Duration, mut samples: Vec<Duration>, bytes: u64) {
    let over_1ms = samples
        .iter()
        .filter(|d| **d > Duration::from_millis(1))
        .count();
    let max = samples.iter().max().copied().unwrap_or_default();
    println!(
        "{name}: {:.1} us per event (p50 {:.1} us, p95 {:.1} us, p99 {:.1} us, max {:.1} ms per call; {over_1ms} calls over 1 ms), \
         {:.0} events/s, {:.1} KB written per event",
        total.as_secs_f64() * 1e6 / N as f64,
        pct(&mut samples, 0.5),
        pct(&mut samples, 0.95),
        pct(&mut samples, 0.99),
        max.as_secs_f64() * 1e3,
        N as f64 / total.as_secs_f64(),
        bytes as f64 / 1024.0 / N as f64
    );
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("t5140-{}-{}", name.len(), std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn per_event(store: &SqliteStore) -> (Duration, Vec<Duration>) {
    let payloads: Vec<Vec<u8>> = (1..=N).map(event).collect();
    let t0 = Instant::now();
    let mut samples = Vec::with_capacity(N as usize);
    for (i, p) in payloads.iter().enumerate() {
        let seq = i as u64 + 1;
        let t = Instant::now();
        store.append("n", seq, 1_000 + seq, p).unwrap();
        samples.push(t.elapsed());
    }
    (t0.elapsed(), samples)
}

fn hub_row(name: &str, background: bool) {
    let d = dir(name);
    let db = d.join("hub.db");
    let store = SqliteStore::open(&db).unwrap();
    let checkpoint = background.then(|| store.checkpoint_in_background(&db).unwrap());
    let hub = Hub::open(store).unwrap();
    let sub = hub.subscribe(None).unwrap();
    let reader = std::thread::spawn(move || sub.live.iter().count());
    let support = Support {
        generations: vec![1],
        capabilities: vec![],
        required: vec![],
    };
    let mut session = NodeSession::new(hub.store(), "n", &support);
    session
        .hello(
            &v1::Hello {
                role: v1::Role::Node as i32,
                protocol_generations: vec![1],
                ..Default::default()
            },
            0,
        )
        .unwrap();
    session.resume(&v1::Resume::default()).unwrap();
    let payloads: Vec<Vec<u8>> = (1..=N).map(event).collect();
    let (w0, t0) = (written(), Instant::now());
    let mut samples = Vec::with_capacity(N as usize);
    for p in &payloads {
        let t = Instant::now();
        let outcome = hub.ingest(&mut session, p).unwrap();
        samples.push(t.elapsed());
        assert!(matches!(outcome, Ingest::Applied { .. }));
    }
    report(name, t0.elapsed(), samples, written() - w0);
    // The log's file is never cut back here, so its size is its peak.
    let wal = std::fs::metadata(d.join("hub.db-wal")).map_or(0, |m| m.len());
    println!(
        "  the log's file at its peak: {:.1} MiB",
        wal as f64 / 1_048_576.0
    );
    drop(hub);
    drop(checkpoint);
    let delivered = reader.join().unwrap();
    assert_eq!(delivered as u64, N, "every event reached the subscriber");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
#[ignore]
fn what_ingest_costs_per_event() {
    hub_row("Hub::ingest (lock held), checkpoint in the commits", false);
    hub_row(
        "Hub::ingest (lock held), checkpoint in the hub's thread",
        true,
    );
    let d = dir("append");
    let store = SqliteStore::open(&d.join("hub.db")).unwrap();
    let w0 = written();
    let (total, samples) = per_event(&store);
    report(
        "store append alone, checkpoint in the commits",
        total,
        samples,
        written() - w0,
    );
    std::fs::remove_dir_all(&d).unwrap();
}
