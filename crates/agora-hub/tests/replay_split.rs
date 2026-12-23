//! Measurement only (t-14091): where a replay of the whole log spends its time, on a made-up log whose kinds have the shares of the
//! real one of 2026-12-13 (`docs/design/performance.md`). Never a person's database.
//! `cargo test --release -p agora-hub --test replay_split -- --ignored --nocapture`; `AGORA_REPLAY_EVENTS` (default 500 000).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use agora_hub::projection::View;
use agora_hub::store::{EventStore, ReplayPage, SqliteStore};
use agora_protocol::v1::event::Body;
use agora_protocol::v1::*;
use prost::Message as _;

const NODES: u64 = 7;
const AGENTS: u64 = 70;

fn start(agent_id: String, node: u64, run: u64) -> Body {
    Body::AgentStarted(AgentStarted {
        agent_id,
        project_id: "github.com/example/project".into(),
        node_id: format!("node-{node}"),
        worktree_id: "w".into(),
        kind: "claude-code".into(),
        level: 2,
        run_id: vec![(run % 251) as u8; 16],
        ..Default::default()
    })
}

fn body(i: u64, node: u64) -> Body {
    let agent = format!("agent-{}", (i / 3) % AGENTS);
    let r = i.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
    match r % 1000 {
        0..=346 => Body::AgentUsageReported(AgentUsageReported {
            agent_id: agent,
            model: "claude-opus-5-6".into(),
            input_tokens: 1000 + r % 5000,
            output_tokens: r % 900,
            currency: "USD".into(),
            context_tokens: 90_000 + r % 9000,
            context_window: 200_000,
            ..Default::default()
        }),
        347..=527 => Body::MessagePosted(MessagePosted {
            message_id: format!("m-{i}"),
            from_agent_id: agent,
            to: format!("agent-{}", r % AGENTS),
            body: "word ".repeat(150),
        }),
        528..=641 => Body::AgentUnreadChanged(AgentUnreadChanged {
            agent_id: agent,
            count: (r % 15) as u32,
            oldest_at_ms: i,
            keys: (0..r % 15).collect(),
            ..Default::default()
        }),
        642..=747 => Body::NodeResources(NodeResources {
            node_id: format!("node-{node}"),
            agents_running: 9,
            terminals_open: 12,
            memory_used_bytes: 300 << 20,
            cpu_count: 12,
            cpu_busy_permille: (r % 1000) as u32,
            memory_total_bytes: 32 << 30,
            memory_available_bytes: (r % 30) << 30,
            ..Default::default()
        }),
        748..=826 => Body::AgentStateChanged(AgentStateChanged {
            agent_id: agent,
            state: 1 + (r % 4) as i32,
            reported: true,
        }),
        827..=874 => Body::LeaseGranted(LeaseGranted {
            agent_id: agent,
            path: format!("crates/agora-hub/src/file{}.rs", r % 40),
            expires_at_ms: i + 900,
        }),
        875..=906 => Body::LeaseReleased(LeaseReleased {
            agent_id: agent,
            path: format!("crates/agora-hub/src/file{}.rs", r % 40),
        }),
        907..=938 => Body::WorkspaceStatusChanged(WorkspaceStatusChanged {
            workspace_id: format!("ws-{}", r % 9),
            files_changed: (r % 30) as u32,
            head_commit: "0123456789abcdef0123456789abcdef01234567".into(),
            ..Default::default()
        }),
        939..=998 => Body::AgentResources(AgentResources {
            agent_id: agent,
            cpu_permille: (r % 900) as u32,
            memory_bytes: 200 << 20,
            memory_peak_bytes: 300 << 20,
            processes: 4,
            at_ms: i,
            ..Default::default()
        }),
        _ => start(agent, node, r),
    }
}

fn make(path: &std::path::Path, events: u64) {
    drop(SqliteStore::open(path).unwrap());
    let mut conn = rusqlite::Connection::open(path).unwrap();
    let tx = conn.transaction().unwrap();
    {
        let mut insert = tx
            .prepare("INSERT INTO events (producer, seq, at_ms, payload) VALUES (?1, ?2, ?3, ?4)")
            .unwrap();
        for i in 0..events {
            let node = i % NODES;
            let ev = Event {
                producer_id: format!("node-{node}"),
                seq: i / NODES + 1,
                at_ms: 1_790_000_000_000 + i * 500,
                body: Some(if i < NODES {
                    Body::NodeOnline(NodeOnline {
                        node_id: format!("node-{node}"),
                        hostname: format!("host{node}"),
                        ..Default::default()
                    })
                } else if i < NODES + NODES * AGENTS {
                    // Every machine's agents first, as in a real log, so what follows is about known ones.
                    start(format!("agent-{}", (i - NODES) / NODES), node, i)
                } else {
                    body(i, node)
                }),
            };
            insert
                .execute(rusqlite::params![
                    ev.producer_id,
                    ev.seq as i64,
                    ev.at_ms as i64,
                    ev.encode_to_vec()
                ])
                .unwrap();
        }
    }
    tx.commit().unwrap();
}

/// The page as it was: every row copied.
fn copied(store: &SqliteStore, mut each: impl FnMut(u64, &[u8])) {
    let mut pos = 0;
    loop {
        let page = store.events_after(pos, 1000).unwrap();
        let Some(last) = page.last() else { return };
        pos = last.pos;
        for e in &page {
            each(e.pos, &e.payload);
        }
    }
}

/// The page as it is: one buffer for all of them.
fn paged(store: &SqliteStore, mut each: impl FnMut(u64, &[u8])) {
    let (mut pos, mut page) = (0, ReplayPage::default());
    loop {
        store.replay_page(pos, 1000, &mut page).unwrap();
        if page.is_empty() {
            return;
        }
        for (at, payload) in page.iter() {
            pos = at;
            each(at, payload);
        }
    }
}

/// This thread's time on a processor (Linux; elsewhere the clock), so other programs' turns are not counted.
fn spent() -> Duration {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()
        .and_then(|s| s.split(' ').next()?.parse().ok())
        .map_or_else(
            || START.get_or_init(Instant::now).elapsed(),
            Duration::from_nanos,
        )
}

fn timed(f: impl FnOnce()) -> Duration {
    let before = spent();
    f();
    spent().saturating_sub(before)
}

/// What the fold of each kind costs, in log order over a view that grows as the hub's does.
fn by_kind(store: &SqliteStore) {
    let mut view = View::default();
    let mut kinds: std::collections::BTreeMap<String, (u64, Duration)> = Default::default();
    paged(store, |pos, payload| {
        let ev = Event::decode(payload).unwrap();
        let name = format!("{:?}", ev.body.as_ref().unwrap());
        let row = kinds
            .entry(name.split('(').next().unwrap().into())
            .or_default();
        let t = Instant::now();
        view.apply_at(pos, &ev);
        row.1 += t.elapsed();
        row.0 += 1;
    });
    for (name, (n, t)) in kinds {
        println!(
            "MEASURE fold {name:<24} {n:>8} events {:>6} ns each",
            t.as_nanos() as u64 / n
        );
    }
}

#[test]
#[ignore]
fn where_a_replay_spends_its_time() {
    let events = std::env::var("AGORA_REPLAY_EVENTS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(500_000);
    let dir = std::env::temp_dir().join(format!("agora-split-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("hub.db");
    make(&path, events);
    let store = SqliteStore::open(&path).unwrap();
    #[allow(clippy::type_complexity)]
    let fold = |all: &mut dyn FnMut(&mut dyn FnMut(u64, &[u8]))| {
        let mut view = View::default();
        all(&mut |pos, payload| {
            if let Ok(ev) = Event::decode(payload) {
                view.apply_at(pos, &ev);
            }
        });
        view
    };
    // Both ways give the same view, and so does the hub's own.
    let (a, b) = (
        fold(&mut |f| copied(&store, f)),
        fold(&mut |f| paged(&store, f)),
    );
    assert!(a == b && a == View::rebuild(&store).unwrap().0);
    by_kind(&store);
    let mut table: Vec<(&str, Vec<Duration>)> = Vec::new();
    for _ in 0..5 {
        let mut n = 0u64;
        let row = [
            (
                "read, copied",
                timed(|| copied(&store, |_, p| n += p.len() as u64)),
            ),
            (
                "read, one buffer",
                timed(|| paged(&store, |_, p| n += p.len() as u64)),
            ),
            (
                "one buffer + decode",
                timed(|| {
                    paged(&store, |_, p| {
                        n += u64::from(std::hint::black_box(Event::decode(p)).is_ok())
                    })
                }),
            ),
            (
                "before: copied + fold",
                timed(|| drop(fold(&mut |f| copied(&store, f)))),
            ),
            (
                "one buffer + decode + fold",
                timed(|| drop(fold(&mut |f| paged(&store, f)))),
            ),
            (
                "now: View::rebuild",
                timed(|| drop(View::rebuild(&store).unwrap())),
            ),
        ];
        std::hint::black_box(n);
        for (k, (name, t)) in row.into_iter().enumerate() {
            if table.len() <= k {
                table.push((name, Vec::new()));
            }
            table[k].1.push(t);
        }
    }
    for (name, mut t) in table {
        t.sort();
        println!(
            "MEASURE {name:<24} median {:>6} ms  ({} to {})",
            t[2].as_millis(),
            t[0].as_millis(),
            t[4].as_millis()
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
