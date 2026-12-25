//! Saved task graphs and live leases survive a join that is the first board operation after reopening the hub.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use agora_hub::{
    board::{Boards, Verdict},
    hub::Hub,
    projection::View,
    server::snapshot_of,
    store::{EventStore, SqliteStore},
};
use agora_protocol::v1::{self as v1, event::Body};
use prost::Message;
use serde_json::{json, Value};

fn events() -> Vec<v1::Event> {
    let mut events = Vec::new();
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
            events.push(v1::Event {
                producer_id: node.into(),
                seq: index as u64 + 1,
                at_ms: 1000,
                body: Some(body),
            });
        }
    }
    events
}

fn result(verdict: Verdict) -> (bool, Value) {
    match verdict {
        Verdict::Done { result, is_error } => (
            is_error,
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap(),
        ),
        other => panic!("unexpected verdict: {other:?}"),
    }
}

fn call(hub: &Hub, node: &str, tool: &str, args: Value) -> (bool, Value) {
    result(
        hub.board_call(
            node,
            &v1::BoardCall {
                from_agent: "a".into(),
                project_id: "p".into(),
                tool: tool.into(),
                arguments_json: args.to_string(),
                ..Default::default()
            },
            2001,
        )
        .verdict,
    )
}

#[test]
fn a_legacy_board_join_does_not_leave_ghost_cards() {
    let store = SqliteStore::open_in_memory().unwrap();
    let tasks: Vec<_> = (40..43)
        .map(|id| v1::BoardJoinTask {
            fields: None,
            task_id: format!("t-{id}"),
            title: format!("work {id}"),
            creator_agent_id: "a".into(),
            ..Default::default()
        })
        .collect();
    let local = tasks.iter().enumerate().map(|(index, task)| v1::Event {
        producer_id: "alpha".into(),
        seq: index as u64 + 4,
        at_ms: 1000,
        body: Some(Body::TaskChanged(v1::TaskChanged {
            task_id: task.task_id.clone(),
            project_id: "p".into(),
            title: task.title.clone(),
            ..Default::default()
        })),
    });
    for event in events().into_iter().chain(local) {
        store
            .append(
                &event.producer_id,
                event.seq,
                event.at_ms,
                &event.encode_to_vec(),
            )
            .unwrap();
    }
    let hub = Hub::open(store).unwrap();
    let cards = || {
        let (view, pos) = hub.view();
        snapshot_of(&view, pos).tasks
    };
    let _alpha = hub.node_link_opened("alpha", Vec::new(), 2000).unwrap();
    assert!(hub.board_membership(2000).is_empty());
    assert_eq!(cards().len(), 3);
    let _beta = hub.node_link_opened("beta", Vec::new(), 2001).unwrap();
    assert_eq!(hub.board_membership(2001).len(), 2);
    let (_, before_join) = hub.view();
    hub.board_joined(
        "alpha",
        "p",
        &v1::BoardJoinResult {
            tasks,
            leases: Vec::new(),
        },
        Some(false),
        2001,
    );
    hub.board_join_settled("beta", "p");

    let joined = cards();
    assert_eq!(joined.len(), 3, "{joined:?}");
    let (failed, listed) = call(&hub, "beta", "task_list", json!({}));
    assert!(!failed);
    assert_eq!(listed.as_array().unwrap().len(), 3);
    let first = joined.iter().find(|row| row.title == "work 40").unwrap();
    assert_ne!(first.task_id, "t-40");
    assert!(!call(&hub, "beta", "task_claim", json!({"task_id":first.task_id})).0);
    assert!(
        !call(
            &hub,
            "beta",
            "task_complete",
            json!({"task_id":first.task_id, "summary":"verified"})
        )
        .0
    );
    let finished = cards();
    assert_eq!(finished.len(), 3);
    let matching: Vec<_> = finished
        .iter()
        .filter(|row| row.title == "work 40")
        .collect();
    assert_eq!(matching.len(), 1);
    assert!(matching[0].done);

    let (view, pos) = View::rebuild(hub.store()).unwrap();
    assert_eq!(snapshot_of(&view, pos).tasks, finished);
    let resumed = hub.subscribe(Some(before_join)).unwrap();
    let (view, pos) = resumed
        .snapshot
        .expect("retirement requires a fresh snapshot");
    assert_eq!(snapshot_of(&view, pos).tasks, finished);
}

#[test]
fn a_legacy_import_keeps_another_writers_done_card_with_the_same_id() {
    let store = SqliteStore::open_in_memory().unwrap();
    let rows = [
        ("beta", "local history", true),
        ("alpha", "moving work", false),
    ];
    let local = rows.map(|(writer, title, done)| v1::Event {
        producer_id: writer.into(),
        seq: 4,
        at_ms: 1000,
        body: Some(Body::TaskChanged(v1::TaskChanged {
            task_id: "t-1".into(),
            project_id: "p".into(),
            title: title.into(),
            done,
            ..Default::default()
        })),
    });
    for event in events().into_iter().chain(local) {
        store
            .append(
                &event.producer_id,
                event.seq,
                event.at_ms,
                &event.encode_to_vec(),
            )
            .unwrap();
    }
    let hub = Hub::open(store).unwrap();
    let _links =
        ["alpha", "beta"].map(|node| hub.node_link_opened(node, Vec::new(), 2000).unwrap());
    hub.board_joined(
        "alpha",
        "p",
        &v1::BoardJoinResult {
            tasks: vec![v1::BoardJoinTask {
                fields: None,
                task_id: "t-1".into(),
                title: "moving work".into(),
                creator_agent_id: "a".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
        Some(false),
        2001,
    );

    let (view, pos) = hub.view();
    let cards = snapshot_of(&view, pos).tasks;
    assert_eq!(cards.len(), 2);
    assert!(cards
        .iter()
        .any(|row| row.task_id == "t-1" && row.title == "local history" && row.done));
    assert!(cards
        .iter()
        .any(|row| row.task_id == "t-2" && row.title == "moving work" && !row.done));
}

#[test]
fn joins_preserve_saved_tasks_dependencies_and_live_leases_without_reloading_initialized_boards() {
    for preload in [false, true] {
        let store = SqliteStore::open_in_memory().unwrap();
        let mut view = View::default();
        for event in events() {
            view.apply(&event);
            store
                .append(
                    &event.producer_id,
                    event.seq,
                    event.at_ms,
                    &event.encode_to_vec(),
                )
                .unwrap();
        }
        let old = Boards::new();
        let (failed, root) = result(
            old.call(
                &view,
                "alpha",
                "a",
                "p",
                "task_create",
                &json!({"title":"saved prerequisite", "depends_on":[]}).to_string(),
                1000,
            )
            .verdict,
        );
        assert!(!failed);
        let (_, dependent) = result(
            old.call(
                &view,
                "alpha",
                "a",
                "p",
                "task_create",
                &json!({"title":"saved dependent", "depends_on":[root["task_id"]]}).to_string(),
                1000,
            )
            .verdict,
        );
        let (failed, old_lease) = result(
            old.call(
                &view,
                "alpha",
                "a",
                "p",
                "lease_acquire",
                &json!({"paths":["README.md"], "ttl_s":120}).to_string(),
                1000,
            )
            .verdict,
        );
        assert!(!failed);
        let saved_before_reopen = old.snapshot("p", 1000).unwrap();
        store.set_setting("board.p", &saved_before_reopen).unwrap();
        let hub = Hub::open(store).unwrap();
        // A hub that opens has no connections, so it records both machines offline (ADR-0070); they redial.
        let _links =
            ["alpha", "beta"].map(|node| hub.node_link_opened(node, Vec::new(), 2000).unwrap());
        if preload {
            assert_eq!(
                call(&hub, "alpha", "task_list", json!({}))
                    .1
                    .as_array()
                    .unwrap()
                    .len(),
                2
            );
            assert!(
                !call(
                    &hub,
                    "alpha",
                    "task_create",
                    json!({"title":"newer in-memory task", "depends_on":[]})
                )
                .0
            );
            assert!(
                !call(
                    &hub,
                    "alpha",
                    "task_claim",
                    json!({"task_id":root["task_id"]})
                )
                .0
            );
            // Storage can lag after a best-effort write failure. Joining must keep the already-loaded claim.
            hub.store()
                .set_setting("board.p", &saved_before_reopen)
                .unwrap();
        }
        let notices = hub.board_joined(
            "beta",
            "p",
            &v1::BoardJoinResult {
                tasks: vec![v1::BoardJoinTask {
                    fields: None,
                    task_id: "local-1".into(),
                    title: "incoming task".into(),
                    creator_agent_id: "a".into(),
                    ..Default::default()
                }],
                leases: vec![v1::BoardJoinLease {
                    agent_id: "a".into(),
                    path: "README.md".into(),
                    expires_at_ms: 6000,
                }],
            },
            Some(false),
            2001,
        );
        let (failed, tasks) = call(&hub, "alpha", "task_list", json!({}));
        assert!(!failed);
        let tasks = tasks.as_array().unwrap();
        assert_eq!(
            tasks.len(),
            if preload { 4 } else { 3 },
            "preload={preload}: {tasks:?}"
        );
        assert!(tasks.iter().any(
            |task| task["task_id"] == root["task_id"] && task["title"] == "saved prerequisite"
        ));
        let saved_root = tasks
            .iter()
            .find(|task| task["task_id"] == root["task_id"])
            .unwrap();
        assert_eq!(
            saved_root["status"],
            if preload { "claimed" } else { "open" }
        );
        if preload {
            assert_eq!(saved_root["owner"], "alpha/a");
        }
        let saved_dependent = tasks
            .iter()
            .find(|task| task["task_id"] == dependent["task_id"])
            .unwrap();
        assert_eq!(saved_dependent["depends_on"], json!([root["task_id"]]));
        assert!(tasks.iter().any(|task| task["title"] == "incoming task"
            && task["task_id"] != root["task_id"]
            && task["task_id"] != dependent["task_id"]));
        let (failed, blocked) = call(
            &hub,
            "beta",
            "task_claim",
            json!({"task_id":dependent["task_id"]}),
        );
        assert!(failed);
        assert_eq!(blocked["error"]["code"], "task.blocked");
        let (failed, conflict) = call(
            &hub,
            "beta",
            "lease_acquire",
            json!({"paths":["README.md"], "ttl_s":120}),
        );
        assert!(failed);
        assert_eq!(conflict["error"]["code"], "lease.held");
        assert_eq!(conflict["error"]["params"]["holder_agent_id"], "alpha/a");
        assert_eq!(
            conflict["error"]["params"]["expires_at"],
            old_lease["expires_at"]
        );
        assert!(notices.iter().any(|notice| notice.to_node == "beta"
            && serde_json::from_str::<Value>(&notice.body).unwrap()["board"] == "lease_refused"));
        let saved: Value =
            serde_json::from_slice(&hub.store().setting("board.p").unwrap().unwrap()).unwrap();
        assert_eq!(saved["tasks"].as_array().unwrap().len(), tasks.len());
        assert!(saved["leases"]
            .as_array()
            .unwrap()
            .iter()
            .any(|lease| lease["holder"] == "alpha/a" && lease["path"] == "README.md"));
    }
}

#[test]
fn a_rejected_saved_board_is_not_overwritten_by_the_first_write() {
    fn connected_hub() -> Hub {
        let store = SqliteStore::open_in_memory().unwrap();
        for event in events() {
            store
                .append(
                    &event.producer_id,
                    event.seq,
                    event.at_ms,
                    &event.encode_to_vec(),
                )
                .unwrap();
        }
        let hub = Hub::open(store).unwrap();
        for node in ["alpha", "beta"] {
            hub.node_link_opened(node, Vec::new(), 2000).unwrap();
        }
        for node in ["alpha", "beta"] {
            hub.board_join_settled(node, "p");
        }
        hub
    }
    let create = v1::BoardCall {
        from_agent: "a".into(),
        project_id: "p".into(),
        tool: "task_create".into(),
        arguments_json: json!({"title": "new task", "detail": ""}).to_string(),
        ..Default::default()
    };
    let control = connected_hub();
    assert!(matches!(
        control.board_call("alpha", &create, 2002).verdict,
        Verdict::Done {
            is_error: false,
            ..
        }
    ));

    let hub = connected_hub();
    let saved = json!({
        "next": 2,
        "tasks": [
            {"id": "t-1", "title": "saved task", "detail": "", "depends_on": [], "done": false, "fields": [256]}
        ],
        "leases": []
    })
    .to_string()
    .into_bytes();
    hub.store().set_setting("board.p", &saved).unwrap();
    let verdict = hub.board_call("alpha", &create, 2002).verdict;

    assert_eq!(hub.store().setting("board.p").unwrap(), Some(saved));
    assert!(matches!(
        verdict,
        Verdict::Invalid(error) if error.code == agora_protocol::ErrorCode::BoardUnavailable
    ));
}
