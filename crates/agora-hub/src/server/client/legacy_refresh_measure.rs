//! ADR-0125: measure actual window streams under steady node-local board churn.

#![allow(clippy::unwrap_used)]

use super::local_board_snapshot_tests::connect_window;
use super::*;
use crate::session::{Ingest, NodeSession};
use crate::store::SqliteStore;
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};
use v1::event::Body;
use v1::local_task_board_changed::Task;

const TASKS: usize = 500;
const BATCHES: usize = 100;
const INTERVAL: Duration = Duration::from_millis(50);
const LAST_TITLE: &str = "The final retained card";
const TRANSIENT: &str = "t-transient";
type Publish = (Vec<Body>, oneshot::Sender<u64>);

fn row(task_id: &str, title: String) -> Task {
    Task::Upsert(v1::LocalTaskBoardRow {
        task_id: task_id.into(),
        title,
        ..Default::default()
    })
}

fn change(task: Task, writable: bool) -> Body {
    Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged {
        project_id: "p".into(),
        state: if writable {
            v1::LocalTaskBoardState::Writable as i32
        } else {
            v1::LocalTaskBoardState::Unspecified as i32
        },
        task: Some(task),
        ..Default::default()
    })
}

async fn ingest(hub: Arc<Hub>, mut batches: mpsc::Receiver<Publish>) {
    let support = Support {
        generations: vec![1],
        capabilities: Vec::new(),
        required: Vec::new(),
    };
    let mut node = NodeSession::new(hub.store(), "writer", &support);
    node.hello(
        &v1::Hello {
            role: v1::Role::Node as i32,
            protocol_generations: vec![1],
            ..Default::default()
        },
        0,
    )
    .unwrap();
    node.resume(&v1::Resume::default()).unwrap();

    let mut seq = 0;
    while let Some((batch, done)) = batches.recv().await {
        let mut last_pos = 0;
        for mut body in batch {
            seq += 1;
            if let Body::LocalTaskBoardChanged(change) = &mut body {
                change.revision = seq;
            }
            let event = v1::Event {
                producer_id: "writer".into(),
                seq,
                body: Some(body),
                ..Default::default()
            };
            let Ingest::Applied { pos, .. } =
                hub.ingest(&mut node, &event.encode_to_vec()).unwrap()
            else {
                panic!("fixture event {seq} was not applied");
            };
            last_pos = pos;
        }
        done.send(last_pos).unwrap();
    }
}

async fn publish(tx: &mpsc::Sender<Publish>, batch: Vec<Body>) -> u64 {
    let (done, reply) = oneshot::channel();
    tx.send((batch, done)).await.unwrap();
    reply.await.unwrap()
}

type Cards = BTreeMap<String, String>;

fn replace_cards(cards: &mut Cards, frame: Frame) -> u64 {
    let snapshot = v1::Snapshot::decode(frame.payload.as_slice()).unwrap();
    *cards = snapshot
        .tasks
        .into_iter()
        .map(|row| (row.task_id, row.title))
        .collect();
    snapshot.pos
}

#[derive(Default)]
struct Traffic {
    snapshots: usize,
    bytes: usize,
    largest_snapshot: usize,
}

async fn read_burst(
    mut conn: Conn<tokio::io::DuplexStream>,
    mut cards: Cards,
    modern: bool,
) -> (Traffic, Cards, u64) {
    let mut traffic = Traffic::default();
    loop {
        let frame = conn.recv().await.unwrap().unwrap();
        let bytes = frame.encode(DEFAULT_MAX_PAYLOAD).unwrap().len();
        traffic.bytes += bytes;
        match frame.kind {
            kinds::SNAPSHOT => {
                traffic.snapshots += 1;
                traffic.largest_snapshot = traffic.largest_snapshot.max(bytes);
                let pos = replace_cards(&mut cards, frame);
                if cards.values().any(|title| title == LAST_TITLE)
                    && cards.keys().all(|id| !id.ends_with(TRANSIENT))
                {
                    return (traffic, cards, pos);
                }
            }
            kinds::POSITIONED_EVENT => {
                let event = v1::PositionedEvent::decode(frame.payload.as_slice()).unwrap();
                match event.event.and_then(|event| event.body) {
                    Some(Body::TaskChanged(row)) if !modern => {
                        cards.insert(row.task_id, row.title);
                    }
                    Some(Body::LocalTaskBoardChanged(change)) if modern => match change.task {
                        Some(Task::Upsert(row)) => {
                            cards.insert(row.task_id, row.title);
                        }
                        Some(Task::RemoveTaskId(id)) => {
                            cards.remove(&id);
                            if id == TRANSIENT && cards.values().any(|title| title == LAST_TITLE) {
                                return (traffic, cards, event.pos);
                            }
                        }
                        None => {}
                    },
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// Run one case with the indicated window count (1, 10 or 50) and mode (0 for legacy, 1 for modern).
///
/// ```text
/// AGORA_REFRESH_WINDOWS=50 AGORA_REFRESH_MODERN=0 cargo test --release -p agora-hub --lib legacy_local_board_refresh -- --ignored --nocapture
/// ```
///
/// The `board-hub` thread ingests events and serves clients. The test thread drives the node and reads the
/// frames. Sample CPU for `board-hub` between `PERF_START` and `PERF_END`.
#[tokio::test]
#[ignore = "manual ADR-0125 fanout measurement"]
async fn legacy_local_board_refresh() {
    let windows = std::env::var("AGORA_REFRESH_WINDOWS").map_or(1, |n| n.parse().unwrap());
    assert!([1, 10, 50].contains(&windows));
    let modern = std::env::var("AGORA_REFRESH_MODERN").as_deref() == Ok("1");
    let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let handle = runtime.handle().clone();
    let (stop, stopped) = oneshot::channel::<()>();
    let thread = std::thread::Builder::new()
        .name("board-hub".into())
        .spawn(move || {
            runtime.block_on(stopped).unwrap();
        })
        .unwrap();
    let (tx, rx) = mpsc::channel(1);
    let producer = handle.spawn(ingest(Arc::clone(&hub), rx));

    let mut seed = vec![Body::CheckoutDiscovered(v1::CheckoutDiscovered {
        node_id: "writer".into(),
        checkout_id: "repo".into(),
        project_id: "p".into(),
        path: "/project".into(),
    })];
    seed.extend((1..=TASKS).map(|id| {
        let title = format!("Card {id} {}", "existing project task ".repeat(4));
        change(row(&format!("t-{id}"), title), id == 1)
    }));
    publish(&tx, seed).await;

    let mut readers = Vec::new();
    for mode in std::iter::repeat_n(modern, windows).chain([true]) {
        let mut conn = handle
            .spawn(connect_window(
                Arc::clone(&hub),
                v1::Subscribe {
                    local_review_boards: mode,
                    ..Default::default()
                },
            ))
            .await
            .unwrap();
        let initial = conn.recv().await.unwrap().unwrap();
        assert_eq!(initial.kind, kinds::SNAPSHOT);
        let mut cards = Cards::new();
        replace_cards(&mut cards, initial);
        assert_eq!(cards.len(), TASKS);
        readers.push(tokio::spawn(read_burst(conn, cards, mode)));
    }

    println!("PERF_START pid={}", std::process::id());
    let start = std::time::Instant::now();
    let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + INTERVAL, INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_pos = 0;
    for batch in 1..=BATCHES {
        ticker.tick().await;
        let title = if batch == BATCHES {
            LAST_TITLE.to_owned()
        } else {
            format!("Updated card {batch}")
        };
        last_pos = publish(
            &tx,
            vec![
                change(row("t-1", title), false),
                change(row(TRANSIENT, format!("Transient card {batch}")), false),
                change(Task::RemoveTaskId(TRANSIENT.into()), false),
            ],
        )
        .await;
    }

    let mut result = Vec::new();
    for reader in readers {
        result.push(
            tokio::time::timeout(Duration::from_secs(5), reader)
                .await
                .unwrap()
                .unwrap(),
        );
    }
    let elapsed = start.elapsed().as_secs_f64();
    println!("PERF_END elapsed={elapsed:.6}");

    let titles = |cards: &Cards| {
        let mut titles: Vec<_> = cards.values().cloned().collect();
        titles.sort();
        titles
    };
    let expected = titles(&result.last().unwrap().1);
    assert_eq!(expected.len(), TASKS);
    for (index, (traffic, cards, pos)) in result.into_iter().enumerate() {
        assert_eq!(pos, last_pos);
        assert_eq!(titles(&cards), expected);
        if modern || index == windows {
            assert_eq!(traffic.snapshots, 0);
        } else {
            assert!(traffic.snapshots > 0);
        }
        println!(
            "PERF_WINDOW index={index} snapshots={} bytes={} largest_snapshot={}",
            traffic.snapshots, traffic.bytes, traffic.largest_snapshot
        );
    }
    drop(tx);
    producer.await.unwrap();
    // Let the host-side sampler read the hub thread after PERF_END.
    tokio::time::sleep(Duration::from_millis(50)).await;
    stop.send(()).unwrap();
    thread.join().unwrap();
}
