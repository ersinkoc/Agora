//! ADR-0125: measure actual window streams under steady node-local board churn.

#![allow(clippy::unwrap_used)]

use super::local_board_snapshot_tests::{connect_window, connect_window_reporting};
use super::*;
use crate::session::{Ingest, NodeSession};
use crate::store::SqliteStore;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::{mpsc, oneshot};
use v1::event::Body;
use v1::local_task_board_changed::Task;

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
    observed: Vec<(u64, Instant)>,
}

struct WindowRead {
    traffic: Traffic,
    cards: Cards,
    pos: u64,
    close: Option<String>,
}

// A batch becomes visible when a window reaches or passes its final position. A legacy snapshot can cover several batches.
fn visibility_delays(accepted: &[(u64, Instant)], observed: &[(u64, Instant)]) -> Vec<Duration> {
    let mut checkpoints = observed.iter().peekable();
    accepted
        .iter()
        .map(|&(pos, at)| {
            while checkpoints.peek().is_some_and(|&&(seen, _)| seen < pos) {
                checkpoints.next();
            }
            checkpoints.peek().unwrap().1.saturating_duration_since(at)
        })
        .collect()
}

async fn read_burst(
    mut conn: Conn<tokio::io::DuplexStream>,
    mut cards: Cards,
    mut pos: u64,
    modern: bool,
) -> WindowRead {
    let mut traffic = Traffic::default();
    let close = loop {
        let frame = match conn.recv().await {
            Ok(Some(frame)) => frame,
            Ok(None) => break Some("EOF".into()),
            Err(error) => break Some(error.to_string()),
        };
        let received = Instant::now();
        let bytes = frame.encode(DEFAULT_MAX_PAYLOAD).unwrap().len();
        traffic.bytes += bytes;
        match frame.kind {
            kinds::SNAPSHOT => {
                traffic.snapshots += 1;
                traffic.largest_snapshot = traffic.largest_snapshot.max(bytes);
                pos = replace_cards(&mut cards, frame);
                traffic.observed.push((pos, received));
                if cards.values().any(|title| title == LAST_TITLE)
                    && cards.keys().all(|id| !id.ends_with(TRANSIENT))
                {
                    break None;
                }
            }
            kinds::POSITIONED_EVENT => {
                let event = v1::PositionedEvent::decode(frame.payload.as_slice()).unwrap();
                pos = event.pos;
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
                            if id == TRANSIENT {
                                traffic.observed.push((event.pos, received));
                                if cards.values().any(|title| title == LAST_TITLE) {
                                    break None;
                                }
                            }
                        }
                        None => {}
                    },
                    _ => {}
                }
            }
            _ => {}
        }
    };
    WindowRead {
        traffic,
        cards,
        pos,
        close,
    }
}

/// Run one case with the indicated window count (1, 10 or 50) and mode (0 for legacy, 1 for modern).
/// The default is 500 cards and 100 batches of three events. Set `AGORA_REFRESH_TASKS=2000`,
/// `AGORA_REFRESH_BATCHES=1500`, `AGORA_REFRESH_INTERVAL_MS=10` and `AGORA_REFRESH_EVENTS_PER_BATCH=50`
/// to offer 5,000 events/s for 15 s.
///
/// ```text
/// AGORA_REFRESH_WINDOWS=50 AGORA_REFRESH_MODERN=0 cargo test --release -p agora-hub --lib legacy_local_board_refresh -- --ignored --nocapture
/// ```
///
/// The `board-hub` thread ingests events and serves clients. The test thread drives the node and reads the
/// frames. Sample CPU for `board-hub` between `PERF_START` and `PERF_END`, and measure peak RSS of the whole test process.
#[tokio::test]
#[ignore = "manual ADR-0125 fanout measurement"]
async fn legacy_local_board_refresh() {
    let windows = std::env::var("AGORA_REFRESH_WINDOWS").map_or(1, |n| n.parse().unwrap());
    assert!([1, 10, 50].contains(&windows));
    let modern = std::env::var("AGORA_REFRESH_MODERN").as_deref() == Ok("1");
    let tasks = std::env::var("AGORA_REFRESH_TASKS").map_or(500, |n| n.parse().unwrap());
    // Keep room for the transient card within the node-local ceiling of 4,096 cards.
    assert!((2..4096).contains(&tasks));
    let batches = std::env::var("AGORA_REFRESH_BATCHES").map_or(100_usize, |n| n.parse().unwrap());
    assert!(batches > 0);
    let interval_ms = std::env::var("AGORA_REFRESH_INTERVAL_MS").map_or(50, |n| n.parse().unwrap());
    assert!(interval_ms > 0);
    let interval = Duration::from_millis(interval_ms);
    let events_per_batch =
        std::env::var("AGORA_REFRESH_EVENTS_PER_BATCH").map_or(3, |n| n.parse().unwrap());
    assert!(events_per_batch >= 3);
    let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
    hub.enable_metrics();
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
    seed.extend((1..=tasks).map(|id| {
        let title = format!("Card {id} {}", "existing project task ".repeat(4));
        change(row(&format!("t-{id}"), title), id == 1)
    }));
    publish(&tx, seed).await;

    let mut readers = Vec::new();
    for mode in std::iter::repeat_n(modern, windows).chain([true]) {
        let (finished, server_result) = oneshot::channel();
        let mut conn = handle
            .spawn(connect_window_reporting(
                Arc::clone(&hub),
                v1::Subscribe {
                    local_review_boards: mode,
                    ..Default::default()
                },
                |reason| {
                    let _ = finished.send(reason);
                },
            ))
            .await
            .unwrap();
        let initial = conn.recv().await.unwrap().unwrap();
        assert_eq!(initial.kind, kinds::SNAPSHOT);
        let mut cards = Cards::new();
        let pos = replace_cards(&mut cards, initial);
        assert_eq!(cards.len(), tasks);
        readers.push((
            tokio::spawn(read_burst(conn, cards, pos, mode)),
            server_result,
        ));
    }

    println!("PERF_START pid={}", std::process::id());
    let start = Instant::now();
    let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + interval, interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut accepted = Vec::new();
    for batch in 1..=batches {
        ticker.tick().await;
        let mut events = Vec::with_capacity(events_per_batch);
        for offset in 0..events_per_batch - 3 {
            let card = 2 + ((batch - 1) * (events_per_batch - 3) + offset) % (tasks - 1);
            events.push(change(
                row(
                    &format!("t-{card}"),
                    format!("Card {card} in batch {batch}, update {offset}"),
                ),
                false,
            ));
        }
        let title = if batch == batches {
            LAST_TITLE.to_owned()
        } else {
            format!("Updated card {batch}")
        };
        events.extend([
            change(row("t-1", title), false),
            change(row(TRANSIENT, format!("Transient card {batch}")), false),
            change(Task::RemoveTaskId(TRANSIENT.into()), false),
        ]);
        let pos = publish(&tx, events).await;
        accepted.push((pos, Instant::now()));
    }
    let (last_pos, last_accepted) = *accepted.last().unwrap();
    let ingest_elapsed = last_accepted.duration_since(start).as_secs_f64();
    let event_count = batches * events_per_batch;
    println!(
        "PERF_INGEST tasks={tasks} events={event_count} elapsed={ingest_elapsed:.6} events_per_second={:.2}",
        event_count as f64 / ingest_elapsed
    );

    let mut result = Vec::new();
    for (reader, server_result) in readers {
        result.push((
            tokio::time::timeout(Duration::from_secs(5), reader)
                .await
                .unwrap()
                .unwrap(),
            server_result,
        ));
    }
    let elapsed = start.elapsed().as_secs_f64();
    println!("PERF_END elapsed={elapsed:.6}");

    let titles = |cards: &Cards| {
        let mut titles: Vec<_> = cards.values().cloned().collect();
        titles.sort();
        titles
    };
    let metrics = hub.metrics_text().unwrap();
    println!(
        "PERF_DROPS {}",
        metrics
            .lines()
            .find(|line| line.starts_with("agora_hub_subscribers_dropped_total "))
            .unwrap()
    );
    let reference = &result.last().unwrap().0;
    let expected = if reference.close.is_none() {
        titles(&reference.cards)
    } else {
        let mut conn = handle
            .spawn(connect_window(
                Arc::clone(&hub),
                v1::Subscribe {
                    local_review_boards: true,
                    ..Default::default()
                },
            ))
            .await
            .unwrap();
        let mut cards = Cards::new();
        let snapshot = tokio::time::timeout(Duration::from_secs(5), conn.recv())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(snapshot.kind, kinds::SNAPSHOT);
        assert_eq!(replace_cards(&mut cards, snapshot), last_pos);
        conn.close().await;
        titles(&cards)
    };
    assert_eq!(expected.len(), tasks);
    assert!(expected.iter().any(|title| title == LAST_TITLE));
    let mut disconnected = Vec::new();
    for (
        index,
        (
            WindowRead {
                traffic,
                cards,
                pos,
                close,
            },
            server_result,
        ),
    ) in result.into_iter().enumerate()
    {
        if let Some(reason) = close {
            let server = tokio::time::timeout(Duration::from_secs(5), server_result)
                .await
                .unwrap()
                .unwrap();
            println!(
                "PERF_DISCONNECT index={index} pos={pos} snapshots={} bytes={} largest_snapshot={} server={server:?} client={reason}",
                traffic.snapshots, traffic.bytes, traffic.largest_snapshot
            );
            disconnected.push((index, pos));
            continue;
        }
        assert_eq!(pos, last_pos);
        assert_eq!(titles(&cards), expected);
        if modern || index == windows {
            assert_eq!(traffic.snapshots, 0);
        } else {
            assert!(traffic.snapshots > 0);
        }
        let mut delays = visibility_delays(&accepted, &traffic.observed);
        let final_delay = delays[batches - 1];
        delays.sort_unstable();
        let p95 = delays[(batches * 95).div_ceil(100) - 1];
        println!(
            "PERF_WINDOW index={index} snapshots={} bytes={} largest_snapshot={} p95_delay_ms={:.3} max_delay_ms={:.3} final_delay_ms={:.3}",
            traffic.snapshots, traffic.bytes, traffic.largest_snapshot,
            p95.as_secs_f64() * 1_000.0, delays.last().unwrap().as_secs_f64() * 1_000.0,
            final_delay.as_secs_f64() * 1_000.0
        );
    }
    if !modern {
        let legacy = disconnected.iter().filter(|(index, _)| *index < windows);
        for &(_, pos) in legacy.clone() {
            let mut conn = handle
                .spawn(connect_window(
                    Arc::clone(&hub),
                    v1::Subscribe {
                        after_pos: Some(pos),
                        ..Default::default()
                    },
                ))
                .await
                .unwrap();
            let snapshot = tokio::time::timeout(Duration::from_secs(5), conn.recv())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(snapshot.kind, kinds::SNAPSHOT);
            let mut cards = Cards::new();
            assert_eq!(replace_cards(&mut cards, snapshot), last_pos);
            assert_eq!(titles(&cards), expected);
            conn.close().await;
        }
        println!("PERF_LEGACY_RECONNECT recovered={}", legacy.count());
    }
    drop(tx);
    producer.await.unwrap();
    // Let the host-side sampler read the hub thread after PERF_END.
    tokio::time::sleep(Duration::from_millis(50)).await;
    stop.send(()).unwrap();
    thread.join().unwrap();
    assert!(
        disconnected.is_empty(),
        "{} windows disconnected under load",
        disconnected.len()
    );
}
