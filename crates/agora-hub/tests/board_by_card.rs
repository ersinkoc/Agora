//! t-3461: the hub keeps a shared board by card (store version 27). This drives the hub's own writer, not a hand-made record, so a
//! change in how the board is written (serde_json's map order under workspace feature unification, a new member) that kept it whole
//! again would fail here.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use agora_hub::{
    board::Verdict,
    hub::Hub,
    store::{EventStore, SqliteStore},
};
use agora_protocol::v1::{self as v1, event::Body};
use prost::Message;
use serde_json::{json, Value};
use std::path::Path;

/// Two online nodes with a checkout of project `p` and an agent `a` each: the project's board is shared, so the hub runs it.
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
        for (index, body) in bodies.into_iter().enumerate() {
            let event = v1::Event {
                producer_id: node.into(),
                seq: index as u64 + 1,
                at_ms: 1000,
                body: Some(body),
            };
            store
                .append(node, event.seq, event.at_ms, &event.encode_to_vec())
                .unwrap();
        }
    }
}

fn call(hub: &Hub, node: &str, tool: &str, args: Value) -> Value {
    let verdict = hub
        .board_call(
            node,
            &v1::BoardCall {
                from_agent: "a".into(),
                project_id: "p".into(),
                tool: tool.into(),
                arguments_json: args.to_string(),
                ..Default::default()
            },
            2000,
        )
        .verdict;
    match verdict {
        Verdict::Done {
            result,
            is_error: false,
        } => serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap(),
        other => panic!("expected a successful tool result, got {other:?}"),
    }
}

fn open(file: &Path) -> Hub {
    let hub = Hub::open(SqliteStore::open(file).unwrap()).unwrap();
    for node in ["alpha", "beta"] {
        let _ = hub.node_link_opened(node, Vec::new(), 2000).unwrap();
    }
    hub
}

/// Every `settings` row of the board: its header at `board.p` and its cards (`p` is `70` in hex).
fn board_rows(file: &Path) -> Vec<(String, Vec<u8>)> {
    let conn = rusqlite::Connection::open(file).unwrap();
    let mut st = conn
        .prepare(
            "SELECT key, value FROM settings WHERE key = 'board.p' OR key GLOB 'board-card.70.*' ORDER BY key",
        )
        .unwrap();
    let rows = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    rows
}

#[test]
fn the_hubs_own_board_is_kept_by_card_and_one_claim_moves_one_card() {
    let dir = std::env::temp_dir().join(format!("agora-board-by-card-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("hub.db");
    {
        let store = SqliteStore::open(&file).unwrap();
        shared_project(&store);
    }
    let hub = open(&file);
    // Twelve tasks: t-10, t-11 and t-12 come before t-2 in the board's order, as in the rows' key order.
    let mut ids = Vec::new();
    for n in 1..=12 {
        let created = call(
            &hub,
            "alpha",
            "task_create",
            json!({"title": format!("task {n} \"quoted\" é ]}}"), "depends_on": []}),
        );
        ids.push(created["task_id"].as_str().unwrap().to_string());
    }
    call(
        &hub,
        "alpha",
        "lease_acquire",
        json!({"paths": ["src/a.rs"], "ttl_s": 600, "reason": "kept with the board"}),
    );

    let rows = board_rows(&file);
    let header = &rows.iter().find(|(k, _)| k == "board.p").unwrap().1;
    assert!(
        header.starts_with(b"\0agora-board-by-card-v1\0"),
        "the hub's own record was kept whole: {}",
        String::from_utf8_lossy(header)
    );
    let mut cards: Vec<String> = rows
        .iter()
        .filter(|(k, _)| k != "board.p")
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(cards.len(), 12, "{cards:?}");
    let mut want: Vec<String> = ids.iter().map(|id| format!("board-card.70.{id}")).collect();
    want.sort();
    cards.sort();
    assert_eq!(cards, want);
    // The store answers the whole record, as the hub wrote it.
    let record: Value =
        serde_json::from_slice(&hub.store().setting("board.p").unwrap().unwrap()).unwrap();
    assert_eq!(record["tasks"].as_array().unwrap().len(), 12);
    assert_eq!(record["leases"].as_array().unwrap().len(), 1, "{record}");

    // One claim: that card and the header (its `through`), nothing else.
    let claimed = &ids[4];
    call(&hub, "beta", "task_claim", json!({"task_id": claimed}));
    let after = board_rows(&file);
    let moved: Vec<&str> = after
        .iter()
        .filter(|row| !rows.contains(row))
        .map(|(k, _)| k.as_str())
        .collect();
    let card = format!("board-card.70.{claimed}");
    assert!(moved.contains(&card.as_str()), "{moved:?}");
    assert!(
        moved.iter().all(|k| *k == card || *k == "board.p"),
        "{moved:?}"
    );

    // A restart reads it back: every task, the claim and the lease.
    drop(hub);
    let hub = open(&file);
    let listed = call(&hub, "alpha", "task_list", json!({}));
    let listed = listed.as_array().unwrap();
    assert_eq!(listed.len(), 12);
    let owner = listed
        .iter()
        .find(|t| {
            t["id"].as_str() == Some(claimed.as_str())
                || t["task_id"].as_str() == Some(claimed.as_str())
        })
        .unwrap();
    assert!(!owner["owner"].is_null(), "{owner}");
    let _ = std::fs::remove_dir_all(&dir);
}
