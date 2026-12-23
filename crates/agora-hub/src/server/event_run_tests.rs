//! t-13731: several quiet events in one commit do what they do one at a time.

use super::node::{persist_events, PersistedEvents};
use super::*;
use crate::session::NodeSession;
use crate::store::{EventStore, SqliteStore, StoredEvent};
use std::collections::VecDeque;
use std::sync::Arc;
use v1::event::Body;

struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let mut r = [0u8; 8];
        getrandom::getrandom(&mut r).unwrap();
        let dir =
            std::env::temp_dir().join(format!("agora-run-{name}-{:x}", u64::from_ne_bytes(r)));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn db(&self) -> std::path::PathBuf {
        self.0.join("hub.db")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn hub() -> Arc<Hub> {
    Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap())
}

fn session(hub: &Hub, node: &str) -> NodeSession<Arc<SqliteStore>> {
    session_with(hub, node, &[])
}

fn session_with(hub: &Hub, node: &str, agreed: &[&str]) -> NodeSession<Arc<SqliteStore>> {
    let capabilities: Vec<String> = agreed.iter().map(|c| (*c).to_string()).collect();
    let support = Support {
        generations: vec![1],
        capabilities: capabilities.clone(),
        required: vec![],
    };
    let mut s = NodeSession::new(hub.shared_store(), node, &support);
    s.hello(
        &v1::Hello {
            protocol_generations: vec![1],
            role: v1::Role::Node as i32,
            capabilities,
            ..Default::default()
        },
        1,
    )
    .unwrap();
    s.resume(&v1::Resume::default()).unwrap();
    s
}

fn event(node: &str, seq: u64, body: Body) -> Vec<u8> {
    v1::Event {
        producer_id: node.into(),
        seq,
        at_ms: 1_000_u64.saturating_add(seq),
        body: Some(body),
    }
    .encode_to_vec()
}

fn online(node: &str) -> Body {
    Body::NodeOnline(v1::NodeOnline {
        node_id: node.into(),
        hostname: node.into(),
        ..Default::default()
    })
}

fn started(node: &str, agent: &str) -> Body {
    Body::AgentStarted(v1::AgentStarted {
        agent_id: agent.into(),
        node_id: node.into(),
        project_id: "p".into(),
        ..Default::default()
    })
}

fn used(agent: &str, memory: u64) -> Body {
    Body::AgentResources(v1::AgentResources {
        agent_id: agent.into(),
        memory_bytes: memory,
        processes: 1,
        at_ms: memory,
        ..Default::default()
    })
}

fn tokens(agent: &str, n: u64) -> Body {
    Body::AgentUsageReported(v1::AgentUsageReported {
        agent_id: agent.into(),
        input_tokens: n,
        model: "m".into(),
        ..Default::default()
    })
}

/// Every event in its own commit: what a run is compared with.
fn alone(
    hub: &Arc<Hub>,
    s: &mut NodeSession<Arc<SqliteStore>>,
    batch: VecDeque<Vec<u8>>,
) -> Result<PersistedEvents, ServeError> {
    let mut all = PersistedEvents::default();
    for payload in batch {
        let one = persist_events(hub, s, VecDeque::from([payload]))?;
        all.acked = one.acked.or(all.acked);
        all.pos = all.pos.max(one.pos);
        all.count += one.count;
        if one.gap.is_some() {
            all.gap = one.gap;
            break;
        }
    }
    Ok(all)
}

fn rows(hub: &Hub) -> Vec<StoredEvent> {
    hub.store().events_after(0, 10_000).unwrap()
}

/// What a window got, in order: position and event.
fn shown(sub: &crate::hub::Subscription) -> Vec<(u64, v1::Event)> {
    std::iter::from_fn(|| sub.live.try_recv().ok())
        .map(|d| (d.pos, (*d.event).clone()))
        .collect()
}

fn same_both_ways(batches: Vec<Vec<Vec<u8>>>) {
    same_both_ways_with(&[], batches);
}

/// Runs `batches` both ways and compares rows, positions, the view, what a window got and the answers. Returns the rows.
fn same_both_ways_with(agreed: &[&str], batches: Vec<Vec<Vec<u8>>>) -> Vec<StoredEvent> {
    let (a, b) = (hub(), hub());
    let (sub_a, sub_b) = (a.subscribe(None).unwrap(), b.subscribe(None).unwrap());
    let (mut sa, mut sb) = (session_with(&a, "n", agreed), session_with(&b, "n", agreed));
    for batch in batches {
        let one = alone(&a, &mut sa, batch.clone().into());
        let run = persist_events(&b, &mut sb, batch.into());
        match (one, run) {
            (Ok(x), Ok(y)) => {
                assert_eq!((x.acked, x.pos, x.count), (y.acked, y.pos, y.count));
                assert_eq!(x.gap.map(|g| g.0), y.gap.map(|g| g.0));
            }
            (Err(x), Err(y)) => assert_eq!(format!("{x:?}"), format!("{y:?}")),
            (x, y) => panic!("one way failed: {} {}", x.is_ok(), y.is_ok()),
        }
        assert_eq!(rows(&a), rows(&b));
        assert_eq!(a.view(), b.view());
    }
    assert_eq!(shown(&sub_a), shown(&sub_b));
    assert_eq!(
        a.metrics
            .events_ingested
            .load(std::sync::atomic::Ordering::Relaxed),
        b.metrics
            .events_ingested
            .load(std::sync::atomic::Ordering::Relaxed)
    );
    rows(&b)
}

/// The trap a run could fall into: after a machine's full team statement the hub writes one of its own. It keeps the position right
/// behind its cause, before the quiet events that waited with it.
#[test]
fn what_the_hub_writes_after_an_event_stays_right_behind_it() {
    let team = |seq| {
        event(
            "n",
            seq,
            Body::TeamChanged(v1::TeamChanged {
                project_id: "p".into(),
                local_board_node_id: "n".into(),
                team_version: 1,
                full: true,
                ..Default::default()
            }),
        )
    };
    let batch = vec![
        event("n", 1, used("a", 1)),
        event("n", 2, used("a", 2)),
        team(3),
        event("n", 4, used("a", 4)),
        event("n", 5, used("a", 5)),
    ];
    let rows = same_both_ways_with(&[agora_protocol::handshake::TEAM_V1], vec![batch]);
    let order: Vec<_> = rows.iter().map(|r| (r.producer.as_str(), r.seq)).collect();
    let own = crate::ca::RESERVED_HUB_ID;
    assert_eq!(
        order,
        [("n", 1), ("n", 2), ("n", 3), (own, 1), ("n", 4), ("n", 5)]
    );
}

#[test]
fn a_run_of_events_leaves_what_the_same_events_leave_one_by_one() {
    let e = |seq, body| event("n", seq, body);
    let quiet = |seqs: std::ops::RangeInclusive<u64>| -> Vec<Vec<u8>> {
        seqs.map(|s| {
            if s % 2 == 0 {
                e(s, used("a", s))
            } else {
                e(s, tokens("a", s))
            }
        })
        .collect()
    };
    let start = vec![
        e(1, online("n")),
        e(2, started("n", "a")),
        e(3, used("a", 3)),
        e(4, tokens("a", 4)),
    ];
    // Plain, and with an event in the middle after which the hub writes for itself (a run's end).
    let mut ended = quiet(5..=8);
    ended.push(e(
        9,
        Body::AgentExited(v1::AgentExited {
            agent_id: "a".into(),
            ..Default::default()
        }),
    ));
    ended.extend(quiet(10..=13));
    same_both_ways(vec![start.clone(), ended]);
    // Sent again: all of it, and the last half together with new ones.
    same_both_ways(vec![
        start.clone(),
        quiet(5..=8),
        quiet(5..=8),
        quiet(7..=12),
    ]);
    // A hole in the middle.
    let mut hole = quiet(5..=7);
    hole.extend(quiet(9..=10));
    same_both_ways(vec![start.clone(), hole, quiet(8..=10)]);
    // One that cannot be read, one that names another machine, one under another name.
    for bad in [
        vec![0xff, 0xff],
        e(
            7,
            Body::NodeResources(v1::NodeResources {
                node_id: "other".into(),
                ..Default::default()
            }),
        ),
        event("other", 7, used("a", 7)),
        event("n", 0, used("a", 7)),
        event("n", u64::MAX, used("a", 7)),
    ] {
        let mut mixed = quiet(5..=6);
        mixed.push(bad);
        mixed.extend(quiet(7..=8));
        same_both_ways(vec![start.clone(), mixed]);
    }
    // Every quiet kind once with ordinary content, the title for a terminal the view knows (`mixed` names agent-123 and terminal-456).
    let mut known = start.clone();
    known.push(e(5, started("n", "agent-123")));
    known.push(e(
        6,
        Body::TerminalOpened(v1::TerminalOpened {
            terminal_id: "terminal-456".into(),
            node_id: "n".into(),
            ..Default::default()
        }),
    ));
    let rows = same_both_ways_with(&[], vec![known, (7..=14).map(|s| mixed("n", s)).collect()]);
    assert_eq!(rows.len(), 14);
    let hub = hub();
    let mut s = session(&hub, "n");
    persist_events(&hub, &mut s, rows.into_iter().map(|r| r.payload).collect()).unwrap();
    let view = hub.view().0;
    assert!(view.terminals["n/terminal-456"]
        .title
        .starts_with("cargo test"));
    assert_eq!(view.nodes["n"].agents_running, 9);
    // A typing report and an unread count this link did not agree on: stored blank or cut, shown as stored.
    same_both_ways(vec![
        start,
        vec![
            e(
                5,
                Body::NodeTyping(v1::NodeTyping {
                    reason: "x".repeat(300),
                    ..Default::default()
                }),
            ),
            e(
                6,
                Body::AgentUnreadChanged(v1::AgentUnreadChanged {
                    agent_id: "a".into(),
                    count: 2,
                    oldest_at_ms: 5,
                    keys: vec![1, 2],
                    ..Default::default()
                }),
            ),
            e(7, used("a", 7)),
        ],
    ]);
}

#[test]
fn quiet_events_that_wait_together_share_one_commit() {
    let f = Folder::new("commits");
    let hub = Arc::new(Hub::open(SqliteStore::open(&f.db()).unwrap()).unwrap());
    let mut s = session(&hub, "n");
    persist_events(&hub, &mut s, [event("n", 1, online("n"))].into()).unwrap();
    // One frame marked as the end of a commit carries the size of the database after it (SQLite file format, 4.1).
    let commits = || {
        let log = std::fs::read(f.0.join("hub.db-wal")).unwrap();
        let page = u32::from_be_bytes(log[8..12].try_into().unwrap()) as usize;
        log[32..]
            .chunks(24 + page)
            .filter(|c| c[8..16] == log[16..24] && c[4..8] != [0; 4])
            .count()
    };
    let before = commits();
    persist_events(
        &hub,
        &mut s,
        (2..=9).map(|i| event("n", i, used("a", i))).collect(),
    )
    .unwrap();
    assert_eq!(commits() - before, 1);
    assert_eq!(hub.store().acked("n").unwrap(), 9);
}

#[test]
fn a_store_that_refuses_one_event_of_a_run_keeps_and_shows_none_of_it() {
    let hub = hub();
    let mut s = session(&hub, "n");
    persist_events(&hub, &mut s, [event("n", 1, online("n"))].into()).unwrap();
    let (before, view) = (rows(&hub), hub.view());
    let sub = hub.subscribe(None).unwrap();
    hub.store()
        .lock()
        .unwrap()
        .execute_batch("CREATE TRIGGER full BEFORE INSERT ON events WHEN NEW.seq = 5 BEGIN SELECT RAISE(ABORT, 'full'); END;")
        .unwrap();
    let batch: VecDeque<_> = (2..=6).map(|i| event("n", i, used("a", i))).collect();
    assert!(persist_events(&hub, &mut s, batch.clone()).is_err());
    assert_eq!(rows(&hub), before);
    assert_eq!(hub.view(), view);
    assert!(shown(&sub).is_empty());
    assert_eq!(hub.store().acked("n").unwrap(), 1);
    // The same session, once the store takes them again.
    hub.store()
        .lock()
        .unwrap()
        .execute_batch("DROP TRIGGER full;")
        .unwrap();
    assert_eq!(persist_events(&hub, &mut s, batch).unwrap().acked, Some(6));
    assert_eq!(shown(&sub).len(), 5);
}

#[test]
fn a_run_whose_acknowledgement_was_lost_is_stored_once() {
    let hub = hub();
    let mut s = session(&hub, "n");
    let batch: VecDeque<_> = (1..=8).map(|i| event("n", i, used("a", i))).collect();
    let first = persist_events(&hub, &mut s, batch.clone()).unwrap();
    let kept = rows(&hub);
    // The link ends before the acknowledgement; the node sends them all again on a new one.
    let mut again = session(&hub, "n");
    let second = persist_events(&hub, &mut again, batch).unwrap();
    assert_eq!(rows(&hub), kept);
    assert_eq!((first.acked, first.pos), (second.acked, second.pos));
}

/// The number the store holds can be behind its rows (a restored watermark). The run is refused whole, and each event is judged alone.
#[test]
fn a_run_the_store_does_not_take_changes_nothing_in_the_session() {
    let hub = hub();
    let mut s = session(&hub, "n");
    let batch: VecDeque<_> = (1..=6).map(|i| event("n", i, used("a", i))).collect();
    persist_events(&hub, &mut s, batch.clone()).unwrap();
    let kept = rows(&hub);
    hub.store()
        .lock()
        .unwrap()
        .execute("UPDATE producers SET last_seq = 2 WHERE producer = 'n'", [])
        .unwrap();
    let again: VecDeque<_> = (3..=8).map(|i| event("n", i, used("a", i))).collect();
    let run = s.front_run(again.iter()).unwrap();
    assert!(s.store_run(run).unwrap().is_none());
    assert_eq!(rows(&hub), kept);
    assert_eq!(persist_events(&hub, &mut s, again).unwrap().acked, Some(8));
    assert_eq!(rows(&hub).len(), 8);
    assert_eq!(hub.store().resync_count().unwrap(), 0);
}

/// An ordinary busy mix: use with three child processes, tokens, titles, the machine's own figures.
fn mixed(node: &str, seq: u64) -> Vec<u8> {
    let child = |i: u64| v1::ChildProcess {
        name: format!("rust-analyzer-{i}"),
        cpu_permille: 120,
        age_s: 1_200,
    };
    let body = match seq % 4 {
        0 => Body::AgentResources(v1::AgentResources {
            agent_id: "agent-123".into(),
            cpu_permille: 340,
            memory_bytes: 1_900_000_000 + seq,
            memory_peak_bytes: 2_400_000_000,
            processes: 14,
            children: (0..3).map(child).collect(),
            at_ms: 1_798_020_290_608,
            ..Default::default()
        }),
        1 => Body::AgentUsageReported(v1::AgentUsageReported {
            agent_id: "agent-123".into(),
            input_tokens: 48_211,
            output_tokens: 1_920,
            model: "a-model-with-a-long-name-20261101".into(),
            context_tokens: 151_000,
            context_window: 200_000,
            ..Default::default()
        }),
        2 => Body::TerminalTitleChanged(v1::TerminalTitleChanged {
            terminal_id: "terminal-456".into(),
            title: "cargo test -p agora-hub --lib event_run_tests (agora, main)".into(),
        }),
        _ => Body::NodeResources(v1::NodeResources {
            node_id: node.into(),
            agents_running: 9,
            terminals_open: 14,
            memory_used_bytes: 9_000_000_000 + seq,
            cpu_count: 16,
            memory_total_bytes: 64_000_000_000,
            memory_available_bytes: 31_000_000_000,
            ..Default::default()
        }),
    };
    event(node, seq, body)
}

/// `cargo test --release -p agora-hub --lib event_run_tests::measure -- --ignored --nocapture`
#[test]
#[ignore = "a measurement"]
fn measure() {
    type Way = fn(
        &Arc<Hub>,
        &mut NodeSession<Arc<SqliteStore>>,
        VecDeque<Vec<u8>>,
    ) -> Result<PersistedEvents, ServeError>;
    let ways: [(&str, Way); 2] = [("alone", alone), ("run", persist_events)];
    let pct = |v: &mut Vec<u128>, p: usize| {
        v.sort_unstable();
        v[(v.len() - 1) * p / 100]
    };
    for (slow, mix) in [(false, false), (false, true), (true, false)] {
        for (size, rounds) in [(1usize, 4000usize), (8, 1000), (16, 1000)] {
            let rounds = if slow { 40 } else { rounds };
            for _ in 0..2 {
                for (name, way) in ways {
                    let f = Folder::new("measure");
                    let hub = Arc::new(Hub::open(SqliteStore::open(&f.db()).unwrap()).unwrap());
                    let mut s = session(&hub, "n");
                    persist_events(
                        &hub,
                        &mut s,
                        [event("n", 1, online("n")), event("n", 2, started("n", "a"))].into(),
                    )
                    .unwrap();
                    if slow {
                        // About 50 ms in every commit, both ways: each writes `producers` once.
                        hub.store().lock().unwrap().execute_batch(
                            "CREATE TRIGGER slow AFTER UPDATE ON producers BEGIN SELECT count(*) FROM (WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 600000) SELECT x FROM c); END;",
                        ).unwrap();
                    }
                    let sub = hub.subscribe(None).unwrap();
                    let (mut last, mut each) = (Vec::new(), Vec::new());
                    let mut seq = 2;
                    let all = std::time::Instant::now();
                    for _ in 0..rounds {
                        let batch: VecDeque<_> = (0..size)
                            .map(|_| {
                                seq += 1;
                                if mix {
                                    mixed("n", seq)
                                } else {
                                    event("n", seq, used("a", seq))
                                }
                            })
                            .collect();
                        let t = std::time::Instant::now();
                        way(&hub, &mut s, batch).unwrap();
                        last.push(t.elapsed().as_micros());
                        each.push(shown(&sub).len());
                    }
                    let took = all.elapsed().as_secs_f64();
                    let written = hub.store().lock().unwrap().total_changes();
                    println!(
                        "slow={slow} mix={mix} size={size} {name:5}: batch p50 {} us p99 {} us; {:.0} events/s; rows changed {written}",
                        pct(&mut last, 50), pct(&mut last, 99), (rounds * size) as f64 / took
                    );
                    assert!(each.iter().all(|n| *n == size));
                }
            }
        }
    }
}

/// Two machines at once, and how long the hub's lock is held at most. Run as [`measure`] is.
#[test]
#[ignore = "a measurement"]
fn measure_lock() {
    let max = |h: &crate::metrics::Histogram| h.max_us.load(std::sync::atomic::Ordering::Relaxed);
    for (name, together) in [("alone", 1usize), ("run", 16)] {
        for _ in 0..3 {
            let f = Folder::new("lock");
            let hub = Arc::new(Hub::open(SqliteStore::open(&f.db()).unwrap()).unwrap());
            let start = std::time::Instant::now();
            let threads: Vec<_> = ["n1", "n2"]
                .map(|node| {
                    let hub = Arc::clone(&hub);
                    std::thread::spawn(move || {
                        let mut s = session(&hub, node);
                        for round in 0..1000u64 {
                            let mut waiting: VecDeque<_> = (1..=16)
                                .map(|i| event(node, round * 16 + i, used("a", i)))
                                .collect();
                            while !waiting.is_empty() {
                                let n = together.min(waiting.len());
                                persist_events(&hub, &mut s, waiting.drain(..n).collect()).unwrap();
                            }
                        }
                    })
                })
                .into();
            for t in threads {
                t.join().unwrap();
            }
            let took = start.elapsed().as_secs_f64();
            println!(
                "two nodes {name:5}: {:.0} events/s; longest hold {} us, longest wait {} us",
                32_000.0 / took,
                max(&hub.metrics.ingest),
                max(&hub.metrics.lock_wait)
            );
        }
    }
}

/// From a machine's `send` on a loopback TCP link until a window's queue holds the last event, and until the acknowledgement.
#[test]
#[ignore = "a measurement"]
fn measure_link() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        for size in [1u64, 8, 16] {
            let f = Folder::new("link");
            let hub = Arc::new(Hub::open(SqliteStore::open(&f.db()).unwrap()).unwrap());
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let at = listener.local_addr().unwrap();
            let served = Arc::clone(&hub);
            let link = tokio::spawn(async move {
                let (tcp, _) = listener.accept().await.unwrap();
                tcp.set_nodelay(true).unwrap();
                let (conn, _) = agora_protocol::ws::accept_with_token(tcp).await.unwrap();
                let support = Support {
                    generations: vec![1],
                    capabilities: vec![],
                    required: vec![],
                };
                serve_node_while(
                    conn,
                    "n",
                    &served,
                    &support,
                    NODE_SILENCE,
                    Arc::new(|| true),
                )
                .await
            });
            let tcp = tokio::net::TcpStream::connect(at).await.unwrap();
            tcp.set_nodelay(true).unwrap();
            let mut node = agora_protocol::ws::connect(tcp, "ws://localhost/")
                .await
                .unwrap();
            let hello = v1::Hello {
                protocol_generations: vec![1],
                role: v1::Role::Node as i32,
                ..Default::default()
            };
            node.send(&frame(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
                .await
                .unwrap();
            node.recv().await.unwrap();
            node.send(&frame(STREAM_CONTROL, kinds::RESUME, Vec::new()))
                .await
                .unwrap();
            node.recv().await.unwrap();
            let sub = hub.subscribe(None).unwrap();
            let (shown, mut last) = tokio::sync::mpsc::unbounded_channel();
            std::thread::spawn(move || {
                while let Ok(d) = sub.live.recv() {
                    if d.event.producer_id == "n"
                        && shown
                            .send((d.event.seq, std::time::Instant::now()))
                            .is_err()
                    {
                        break;
                    }
                }
            });
            let mut took = Vec::new();
            for round in 0..1500u64 {
                let t = std::time::Instant::now();
                for i in 1..=size {
                    node.send(&frame(
                        STREAM_EVENTS,
                        kinds::EVENT,
                        mixed("n", round * size + i),
                    ))
                    .await
                    .unwrap();
                }
                loop {
                    let (seq, when) = last.recv().await.unwrap();
                    if seq == (round + 1) * size {
                        took.push((when - t).as_micros());
                        break;
                    }
                }
            }
            took.sort_unstable();
            println!(
                "link size={size}: p50 {} us, p99 {} us",
                took[750], took[1485]
            );
            drop(node);
            let _ = link.await;
        }
    });
}
