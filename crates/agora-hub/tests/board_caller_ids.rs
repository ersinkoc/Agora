//! F2452 (agent-86's audit of e5f8aef18 and d7f99134f): the hub took board calls from an agent of any id a machine announced, and
//! wrote that id into the board's rows (a claim's owner, a give-back's `released_by`, a handoff's receiver, a joined task's owner). The
//! board's saved copy is read back only with ids of the plain shape (not empty, at most 256 bytes, no `/`), so one machine could make a
//! project's shared board unavailable for everyone at the hub's next start. Now such an id is refused before anything changes, and a
//! board saved by ordinary callers still restores. The real path: a hub on a file, the machines' events through their sessions, the
//! board calls, and the hub opened again on the same file.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_hub::{hub::Hub, session::NodeSession, store::SqliteStore};
use agora_protocol::handshake::Support;
use agora_protocol::v1::{self as v1, event::Body, Hello, Resume, Role};
use prost::Message;
use serde_json::{json, Value};

/// One event from `node` through its session.
fn feed(hub: &Hub, node: &str, seq: u64, body: Body) {
    let sup = Support {
        generations: vec![1],
        capabilities: vec![],
        required: vec![],
    };
    let mut s = NodeSession::new(hub.store(), node, &sup);
    s.hello(
        &Hello {
            known_hub_epoch: 0,
            role: Role::Node as i32,
            protocol_generations: vec![1],
            capabilities: vec![],
            build: "t".into(),
            locale: None,
            hub_record: None,
        },
        0,
    )
    .unwrap();
    s.resume(&Resume {
        last_acked_seq: Some(seq - 1),
    })
    .unwrap();
    let event = v1::Event {
        producer_id: node.into(),
        seq,
        at_ms: seq,
        body: Some(body),
    };
    hub.ingest(&mut s, &event.encode_to_vec()).unwrap();
}

/// What a board call answered: `Ok(the result's JSON)`, or `Err(the refused field)`.
fn call(hub: &Hub, agent: &str, tool: &str, args: Value) -> Result<Value, String> {
    let answer = hub.board_call(
        "alpha",
        &v1::BoardCall {
            from_agent: agent.into(),
            project_id: "p".into(),
            tool: tool.into(),
            arguments_json: args.to_string(),
            ..Default::default()
        },
        3000,
    );
    match answer.verdict {
        agora_hub::board::Verdict::Done { result, is_error } => {
            let value: Value =
                serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
            if is_error {
                Err(value.to_string())
            } else {
                Ok(value)
            }
        }
        agora_hub::board::Verdict::Invalid(e) => Err(format!("{:?}", e.params.get("field"))),
        other => Err(format!("{other:?}")),
    }
}

/// A hub on a new file in which machines `alpha` and `beta` share project `p`; agent `a` and each of `agents` run on `alpha`.
fn hub(name: &str, agents: &[&str]) -> (Hub, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("agora-f2452-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
    for node in ["alpha", "beta"] {
        feed(
            &hub,
            node,
            1,
            Body::NodeOnline(v1::NodeOnline {
                node_id: node.into(),
                ..Default::default()
            }),
        );
        feed(
            &hub,
            node,
            2,
            Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                checkout_id: "c".into(),
                node_id: node.into(),
                project_id: "p".into(),
                path: "/project".into(),
            }),
        );
    }
    for (i, agent) in std::iter::once(&"a").chain(agents).enumerate() {
        feed(
            &hub,
            "alpha",
            3 + i as u64,
            Body::AgentStarted(v1::AgentStarted {
                agent_id: (*agent).into(),
                node_id: "alpha".into(),
                project_id: "p".into(),
                kind: "fixture".into(),
                ..Default::default()
            }),
        );
    }
    (hub, dir)
}

/// The same file opened again, and what `a`'s task_list says there (an error when the saved board was refused).
fn reopened(dir: &std::path::Path) -> Result<Value, String> {
    let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
    let _links = ["alpha", "beta"].map(|n| hub.node_link_opened(n, Vec::new(), 4000).unwrap());
    call(&hub, "a", "task_list", json!({}))
}

#[test]
fn a_caller_of_another_shape_is_refused_and_the_board_still_restores() {
    // Ordinary callers (the control, and the 256-byte boundary): a claim and a give-back are kept through a reopen.
    for agent in ["agent-7".to_string(), "x".repeat(256)] {
        let (hub, dir) = hub(&format!("plain-{}", agent.len()), &[&agent]);
        let task = call(&hub, &agent, "task_create", json!({"title":"work"})).unwrap();
        let task = task["task_id"].as_str().unwrap().to_owned();
        call(&hub, &agent, "task_claim", json!({"task_id": task})).unwrap();
        call(
            &hub,
            &agent,
            "task_release",
            json!({"task_id": task, "reason": "blocked"}),
        )
        .unwrap();
        drop(hub);
        let listed = reopened(&dir).unwrap();
        let row = &listed.as_array().unwrap()[0];
        assert_eq!(row["status"], "open", "{listed}");
        assert_eq!(row["released_by"], format!("alpha/{agent}"), "{listed}");
        let _ = std::fs::remove_dir_all(&dir);
    }
    // One byte past the boundary, far past it, and a `/`: refused before anything changes, so the board saved meanwhile restores.
    for agent in [
        "x".repeat(257),
        "x".repeat(600),
        "x/y".to_string(),
        "a\u{1}b".to_string(),
    ] {
        let (hub, dir) = hub(&format!("odd-{}", agent.len()), &[&agent]);
        call(&hub, "a", "task_create", json!({"title":"kept"})).unwrap();
        for (tool, args) in [
            ("task_create", json!({"title":"work"})),
            ("task_claim", json!({"task_id":"t-1"})),
            ("task_release", json!({"task_id":"t-1", "reason":"blocked"})),
            ("lease_acquire", json!({"paths":["a.rs"], "ttl_s":60})),
        ] {
            assert_eq!(
                call(&hub, &agent, tool, args),
                Err("Some(Str(\"from_agent\"))".to_string()),
                "{tool} by a {}-byte id",
                agent.len()
            );
        }
        drop(hub);
        let listed = reopened(&dir).unwrap();
        assert_eq!(listed.as_array().unwrap().len(), 1, "{listed}");
        assert_eq!(listed[0]["status"], "open", "{listed}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A handoff names its receiver: one of another shape is refused before the task moves.
#[test]
fn a_handoff_to_a_receiver_of_another_shape_is_refused_before_the_task_moves() {
    let long = "x".repeat(600);
    let (hub, dir) = hub("handoff", &["x/y", "a\u{1}b", &long]);
    let task = call(&hub, "a", "task_create", json!({"title":"work"})).unwrap();
    let task = task["task_id"].as_str().unwrap().to_owned();
    call(&hub, "a", "task_claim", json!({"task_id": task})).unwrap();
    for to in [
        // `node/agent`: the agent part is what is checked (a bare `x/y` names agent `y` of machine `x`).
        "alpha/x/y".to_string(),
        "alpha/a\u{1}b".to_string(),
        long.clone(),
        format!("alpha/{long}"),
    ] {
        assert_eq!(
            call(
                &hub,
                "a",
                "handoff",
                json!({"to": to, "task_id": task, "message": "yours"})
            ),
            Err("Some(Str(\"to\"))".to_string()),
            "to {}",
            &to[..to.len().min(12)]
        );
    }
    drop(hub);
    let listed = reopened(&dir).unwrap();
    assert_eq!(listed[0]["owner"], "alpha/a", "{listed}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A legacy join hands over a machine's own tasks with their owners: an owner of another shape is not claimed for (the task lands
/// open), so the saved board restores.
#[test]
fn a_joined_task_whose_owner_has_another_shape_lands_open_and_the_board_restores() {
    let (hub, dir) = hub("join", &["x/y"]);
    let _links = ["alpha", "beta"].map(|n| hub.node_link_opened(n, Vec::new(), 2000).unwrap());
    hub.board_joined(
        "alpha",
        "p",
        &v1::BoardJoinResult {
            tasks: vec![v1::BoardJoinTask {
                task_id: "t-9".into(),
                title: "joined work".into(),
                creator_agent_id: "x/y".into(),
                owner_agent_id: "x/y".into(),
                ..Default::default()
            }],
            leases: vec![v1::BoardJoinLease {
                path: "b.rs".into(),
                agent_id: "x/y".into(),
                expires_at_ms: 100_000,
            }],
        },
        Some(false),
        2001,
    );
    drop(hub);
    let listed = reopened(&dir).unwrap();
    let row = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["title"] == "joined work")
        .unwrap_or_else(|| panic!("{listed}"));
    assert_eq!(row["status"], "open", "{listed}");
    assert!(row["owner"].is_null(), "{listed}");
    let _ = std::fs::remove_dir_all(&dir);
}
