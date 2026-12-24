//! ADR-0049 Amendment B addendum (t-945): a member's or viewer's window that opts in (`Subscribe.scoped_shared_boards`) sees the shared
//! board of a project it holds on any machine. A task held by an agent on a machine where the person does not hold the project shows its
//! title and that it is held (`owner_redacted`), never who holds it, where, or why it was given back. Without the opt-in, or without a
//! grant for the project, a scoped window gets no board; the owner's window is unchanged. The real path: a hub, machines' events
//! through their sessions, agents' board calls, and windows over the hub's own client service.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agora_hub::hub::Hub;
use agora_hub::session::NodeSession;
use agora_hub::store::SqliteStore;
use agora_hub::users::{Access, Role};
use agora_protocol::frame::{kinds, STREAM_CONTROL, STREAM_EVENTS};
use agora_protocol::handshake::Support;
use agora_protocol::v1::{self as v1, event::Body, Hello, Resume};
use agora_protocol::ws::Conn;
use agora_protocol::Frame;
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
            role: v1::Role::Node as i32,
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

/// An agent's board call on project `p`; the result's JSON.
fn call(hub: &Hub, node: &str, agent: &str, tool: &str, args: Value) -> Value {
    let answer = hub.board_call(
        node,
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
            assert!(!is_error, "{tool}: {result}");
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
        }
        other => panic!("{tool}: {other:?}"),
    }
}

/// Project `p` on machines `alpha` and `beta`, agent `a` on alpha and `b` on beta. `t-1` held by alpha's `a`; `t-2` held by beta's `b`;
/// `t-3` open; `t-4` given back by beta's `b` with a reason.
fn board() -> Arc<Hub> {
    let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
    for (node, agent) in [("alpha", "a"), ("beta", "b")] {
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
        feed(
            &hub,
            node,
            3,
            Body::AgentStarted(v1::AgentStarted {
                agent_id: agent.into(),
                node_id: node.into(),
                project_id: "p".into(),
                kind: "fixture".into(),
                ..Default::default()
            }),
        );
    }
    let _links = ["alpha", "beta"].map(|n| hub.node_link_opened(n, Vec::new(), 2000).unwrap());
    let create = |node: &str, agent: &str, title: &str| {
        call(&hub, node, agent, "task_create", json!({"title": title}))["task_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let t1 = create("alpha", "a", "visible work");
    call(&hub, "alpha", "a", "task_claim", json!({"task_id": t1}));
    let t2 = create("beta", "b", "hidden work");
    call(&hub, "beta", "b", "task_claim", json!({"task_id": t2}));
    create("alpha", "a", "open work");
    let t4 = create("beta", "b", "given back");
    call(&hub, "beta", "b", "task_claim", json!({"task_id": t4}));
    call(
        &hub,
        "beta",
        "b",
        "task_release",
        json!({"task_id": t4, "reason": "secret plan on beta"}),
    );
    assert_eq!([t1, t2, t4], ["t-1", "t-2", "t-4"]);
    hub
}

fn access(role: Role, projects: Option<&[&str]>) -> Access {
    Access {
        role,
        user: "person".into(),
        projects: projects.map(|p| p.iter().map(ToString::to_string).collect()),
        session: String::new(),
        session_key: None,
    }
}

/// A window of `who` on the hub, subscribed with or without the opt-in; its `Welcome` read.
async fn window(hub: Arc<Hub>, who: Access, opted: bool) -> Conn<tokio::io::DuplexStream> {
    let (client, server) = tokio::io::duplex(1 << 20);
    tokio::spawn(async move {
        let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
        let mut conn = conn;
        let first = conn.recv().await.unwrap().unwrap();
        let _ =
            agora_hub::server::serve_client_as(conn, &hub, first, &move || Some(who.clone())).await;
    });
    let mut conn = agora_protocol::ws::connect(client, "ws://localhost/")
        .await
        .unwrap();
    let sub = v1::Subscribe {
        relay_credits: true,
        local_review_boards: true,
        scoped_shared_boards: opted,
        ..Default::default()
    };
    conn.send(&Frame {
        stream_id: STREAM_EVENTS,
        kind: kinds::SUBSCRIBE,
        seq: None,
        payload: sub.encode_to_vec(),
    })
    .await
    .unwrap();
    let first = next(&mut conn).await.expect("welcome");
    assert_eq!(
        (first.stream_id, first.kind),
        (STREAM_CONTROL, kinds::WELCOME)
    );
    conn
}

async fn next(conn: &mut Conn<tokio::io::DuplexStream>) -> Option<Frame> {
    tokio::time::timeout(Duration::from_millis(500), conn.recv())
        .await
        .ok()
        .map(|f| f.unwrap().unwrap())
}

/// What a window was sent until it went quiet: its snapshot's tasks (`task_id` → owner, held-and-hidden, the give-back's agent and
/// reason) and the events after it, and every payload's bytes.
struct Seen {
    tasks: BTreeMap<String, (String, bool, String, String)>,
    events: Vec<v1::Event>,
    bytes: Vec<u8>,
}

async fn drain(conn: &mut Conn<tokio::io::DuplexStream>) -> Seen {
    let mut seen = Seen {
        tasks: BTreeMap::new(),
        events: Vec::new(),
        bytes: Vec::new(),
    };
    while let Some(f) = next(conn).await {
        seen.bytes.extend_from_slice(&f.payload);
        match (f.stream_id, f.kind) {
            (STREAM_EVENTS, kinds::SNAPSHOT) => {
                let s = v1::Snapshot::decode(f.payload.as_slice()).unwrap();
                for t in s.tasks {
                    let fields = t.fields.unwrap_or_default();
                    seen.tasks.insert(
                        t.task_id,
                        (
                            t.claimed_by_agent_id,
                            t.owner_redacted,
                            fields.released_by,
                            fields.release_reason,
                        ),
                    );
                }
            }
            (STREAM_EVENTS, kinds::POSITIONED_EVENT) => {
                let p = v1::PositionedEvent::decode(f.payload.as_slice()).unwrap();
                seen.events.push(p.event.unwrap());
            }
            _ => {}
        }
    }
    seen
}

fn row(owner: &str, hidden: bool, by: &str, reason: &str) -> (String, bool, String, String) {
    (owner.into(), hidden, by.into(), reason.into())
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|w| w == needle.as_bytes())
}

#[tokio::test]
async fn a_member_holding_the_project_on_one_machine_sees_the_board_with_the_other_machines_agents_hidden(
) {
    let hub = board();
    // A member and a viewer who hold `p` on alpha only, the task's owner on beta: the title and status show, the owner does not.
    for role in [Role::Member, Role::Viewer] {
        let mut w = window(Arc::clone(&hub), access(role, Some(&["alpha/p"])), true).await;
        let seen = drain(&mut w).await;
        assert_eq!(
            seen.tasks,
            BTreeMap::from([
                ("t-1".to_string(), row("alpha/a", false, "", "")),
                ("t-2".to_string(), row("", true, "", "")),
                ("t-3".to_string(), row("", false, "", "")),
                ("t-4".to_string(), row("", false, "", "")),
            ]),
            "{role:?}"
        );
        assert!(contains(&seen.bytes, "hidden work"), "the title shows");
        for leak in ["beta/b", "secret plan on beta"] {
            assert!(!contains(&seen.bytes, leak), "{role:?} learnt {leak}");
        }
    }
    // The owner's window, and a member holding both machines: every owner and the give-back.
    for who in [
        access(Role::Owner, None),
        access(Role::Member, Some(&["alpha/p", "beta/p"])),
    ] {
        let mut w = window(Arc::clone(&hub), who, true).await;
        let seen = drain(&mut w).await;
        assert_eq!(seen.tasks["t-2"], row("beta/b", false, "", ""));
        assert_eq!(
            seen.tasks["t-4"],
            row("", false, "beta/b", "secret plan on beta")
        );
    }
    // An older window (no opt-in) and a member without the project: no board at all.
    for (who, opted) in [
        (access(Role::Member, Some(&["alpha/p"])), false),
        (access(Role::Member, Some(&["alpha/q"])), true),
    ] {
        let mut w = window(Arc::clone(&hub), who, opted).await;
        let seen = drain(&mut w).await;
        assert!(seen.tasks.is_empty(), "{:?}", seen.tasks);
        assert!(!contains(&seen.bytes, "hidden work"));
    }
}

#[tokio::test]
async fn a_claim_moving_to_another_machines_agent_reaches_the_member_held_and_hidden() {
    let hub = board();
    let mut w = window(
        Arc::clone(&hub),
        access(Role::Member, Some(&["alpha/p"])),
        true,
    )
    .await;
    drain(&mut w).await;
    // Visible to hidden: alpha's agent gives `t-1` back and beta's takes it; then beta's takes the open `t-3`.
    call(
        &hub,
        "alpha",
        "a",
        "task_release",
        json!({"task_id": "t-1", "reason": "handing over"}),
    );
    call(&hub, "beta", "b", "task_claim", json!({"task_id": "t-1"}));
    call(&hub, "beta", "b", "task_claim", json!({"task_id": "t-3"}));
    let seen = drain(&mut w).await;
    let changes: Vec<(String, String, bool)> = seen
        .events
        .iter()
        .filter_map(|e| match &e.body {
            Some(Body::TaskChanged(c)) => Some((
                c.task_id.clone(),
                c.claimed_by_agent_id.clone(),
                c.owner_redacted,
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        changes,
        [
            ("t-1".to_string(), String::new(), false),
            ("t-1".to_string(), String::new(), true),
            ("t-3".to_string(), String::new(), true),
        ]
    );
    // Only the board's projected bodies reach it; nothing names beta's agent.
    for e in &seen.events {
        assert!(
            matches!(
                e.body,
                Some(
                    Body::TaskChanged(_)
                        | Body::TaskFieldsChanged(_)
                        | Body::TaskAnchorChanged(_)
                        | Body::TaskReviewChanged(_)
                        | Body::TaskParentLinked(_)
                        | Body::TaskReviewEnabled(_)
                )
            ),
            "{e:?}"
        );
    }
    assert!(!contains(&seen.bytes, "beta/b"));
    // A fresh window agrees with the stream.
    let mut again = window(hub, access(Role::Member, Some(&["alpha/p"])), true).await;
    let fresh = drain(&mut again).await;
    assert_eq!(fresh.tasks["t-1"].0, "");
    assert!(fresh.tasks["t-1"].1 && fresh.tasks["t-3"].1);
}
