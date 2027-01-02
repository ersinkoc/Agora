//! t-19270, t-19183: what one board call costs on a board of 19,000 cards, in live Rust memory at its peak and in time (it runs under the
//! hub's lock). On Linux also the process's own high-water mark (`VmHWM`). Run by hand, one line for each call:
//!
//!   cargo test --release -p agora-hub --test board_call_measure -- --ignored --nocapture
//!
//! `CARDS` and `CARD_BYTES` (the detail of each, a third of it again as its summary) change the board.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use agora_hub::{
    board::Verdict,
    hub::Hub,
    store::{EventStore, SqliteStore},
};
use agora_protocol::v1::{self as v1, event::Body};
use prost::Message;
use serde_json::{json, Value};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

struct Meter;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
fn added(n: usize) {
    let live = LIVE.fetch_add(n, Relaxed) + n;
    PEAK.fetch_max(live, Relaxed);
}
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            added(l.size());
        }
        p
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(l) };
        if !p.is_null() {
            added(l.size());
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, l, n) };
        if !q.is_null() {
            if n >= l.size() {
                added(n - l.size());
            } else {
                LIVE.fetch_sub(l.size() - n, Relaxed);
            }
        }
        q
    }
}
#[global_allocator]
static ALLOCATOR: Meter = Meter;

/// Two online nodes with a checkout of project `p` and an agent `a` each, so the hub runs the project's board.
fn shared_project(store: &SqliteStore) {
    for node in ["alpha", "beta"] {
        let bodies = [
            Body::NodeOnline(v1::NodeOnline {
                node_id: node.into(),
                ..Default::default()
            }),
            Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                checkout_id: "c".into(),
                node_id: node.into(),
                project_id: "p".into(),
                path: "/project".into(),
            }),
            Body::AgentStarted(v1::AgentStarted {
                agent_id: "a".into(),
                node_id: node.into(),
                project_id: "p".into(),
                kind: "fixture".into(),
                ..Default::default()
            }),
        ];
        for (body, seq) in bodies.into_iter().zip(1..) {
            let event = v1::Event {
                producer_id: node.into(),
                seq,
                at_ms: 1000,
                body: Some(body),
            };
            store
                .append(node, seq, 1000, &event.encode_to_vec())
                .unwrap();
        }
    }
}

fn setting(name: &str, otherwise: usize) -> usize {
    std::env::var(name).map_or(otherwise, |v| v.parse().unwrap())
}

/// `VmHWM` in MB since the last [`forget_high_water`]; Linux only.
fn high_water() -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    Some(line.split_whitespace().nth(1)?.parse::<usize>().ok()? / 1024)
}

fn forget_high_water() {
    let _ = std::fs::write("/proc/self/clear_refs", "5");
}

#[test]
#[ignore = "a measurement, run by hand"]
fn one_board_call_on_a_big_board() {
    let (cards, bytes) = (setting("CARDS", 19_000), setting("CARD_BYTES", 1_600));
    let dir = std::env::temp_dir().join(format!("agora-board-call-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("hub.db");
    {
        let store = SqliteStore::open(&file).unwrap();
        shared_project(&store);
        let detail = "one sentence of a card's text. ".repeat(bytes / 31);
        let row = |n: usize| {
            json!({"id": format!("t-{n}"), "title": format!("card {n}"), "detail": detail, "depends_on": [],
                "parent_task_id": null, "done": n > 1, "owner": (n > 1).then_some("alpha/old"), "creator": "alpha/old",
                "summary": &detail[..detail.len() / 3], "review": null})
        };
        // In the order of their ids as text, as the board keeps them.
        let mut rows: Vec<Value> = (1..=cards).map(row).collect();
        rows.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        let record = json!({"next": cards + 1, "tasks": rows, "leases": [], "through": 0});
        store
            .set_setting("board.p", record.to_string().as_bytes())
            .unwrap();
    }
    let hub = Hub::open(SqliteStore::open(&file).unwrap()).unwrap();
    for node in ["alpha", "beta"] {
        let _ = hub.node_link_opened(node, Vec::new(), 2000).unwrap();
    }
    let call = |tool: &str, args: Value| {
        let call = v1::BoardCall {
            from_agent: "a".into(),
            project_id: "p".into(),
            tool: tool.into(),
            arguments_json: args.to_string(),
            ..Default::default()
        };
        forget_high_water();
        let baseline = LIVE.load(Relaxed);
        PEAK.store(baseline, Relaxed);
        let start = Instant::now();
        let verdict = hub.board_call("alpha", &call, 2000).verdict;
        let took = start.elapsed();
        let peak = PEAK.load(Relaxed).saturating_sub(baseline);
        assert!(
            matches!(
                verdict,
                Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{tool}: {verdict:?}"
        );
        println!(
            "{tool:14} {:7.1} MB more at its peak, {:7.1} ms, {:.1} MB live before, VmHWM {:?} MB",
            peak as f64 / 1e6,
            took.as_secs_f64() * 1e3,
            baseline as f64 / 1e6,
            high_water(),
        );
    };
    println!("{cards} cards, {bytes} bytes of detail each");
    // The first call loads the board.
    call("task_list", json!({"task_id": "t-1"}));
    for _ in 0..3 {
        call("task_list", json!({"task_id": "t-1"}));
        call("task_claim", json!({"task_id": "t-1"}));
        call(
            "task_release",
            json!({"task_id": "t-1", "reason": "measured"}),
        );
    }
    drop(hub);
    let _ = std::fs::remove_dir_all(&dir);
}
