//! t-3146: on a project the node knows is shared, the hub's refusal of a board call reaches the agent as the hub's own code with its
//! documented parameters where the agent can act on it; anything else (an internal incident, a code the node does not know, no
//! answer at all) is `board.unavailable`, as before.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use agora_protocol::{Error, ErrorCode};

/// A hub link that answers every board call with what the test sets.
struct Refusing(Mutex<Result<BoardReply, BoardError>>);

impl RemoteLink for Refusing {
    fn post(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &[String],
        done: Box<dyn FnOnce(Result<(), String>) + Send>,
    ) {
        done(Err("node.offline".into()));
    }

    fn board(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &str,
        done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
    ) {
        done(self.0.lock().unwrap().clone());
    }
}

struct Rig {
    mesh: Arc<Mutex<Mesh>>,
    conn: McpConnection,
    link: Arc<Refusing>,
    remote: RemoteSlot,
    shares: Shares,
    renewals: Arc<LeaseRenewals>,
    team: std::sync::atomic::AtomicU8,
}

impl Rig {
    /// Agent `a` of project `p`, which the node knows is shared when `shared`.
    fn new(shared: bool) -> Self {
        let mut mesh = Mesh::new(Limits::default());
        let a = AgentId::new("a");
        mesh.register(AgentInfo {
            id: a.clone(),
            kind: "fixture".into(),
            node: "local".into(),
            project: "p".into(),
            label: String::new(),
            worktree: String::new(),
            state: "idle".into(),
        });
        let mesh = Arc::new(Mutex::new(mesh));
        let mut conn = McpConnection::new(a);
        conn.handle(
            r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}"#,
            &mut mesh.lock().unwrap(),
            now_ms(),
        );
        let link = Arc::new(Refusing(Mutex::new(Err(BoardError::Link("node.offline")))));
        let shares = Shares::default();
        if shared {
            shares.set("p", true);
        }
        Self {
            mesh,
            conn,
            remote: Mutex::new(Some(link.clone() as Arc<dyn RemoteLink>)),
            link,
            shares,
            renewals: Arc::new(LeaseRenewals::default()),
            team: std::sync::atomic::AtomicU8::new(HUB_TEAM_ON),
        }
    }

    /// What the agent is told for `tool` when the hub answers `answer`: the error object of the tool result, or `None` when the call
    /// is left to the node's own broker.
    fn told(
        &self,
        tool: &str,
        args: Value,
        answer: Result<BoardReply, BoardError>,
    ) -> Option<Value> {
        *self.link.0.lock().unwrap() = answer;
        let line = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name": tool, "arguments": args}})
            .to_string();
        let reply = board_reply_with_team(
            &self.conn,
            &line,
            &self.mesh,
            &self.remote,
            &self.shares,
            &self.renewals,
            &self.team,
        )?;
        let Message::Response { result, .. } = reply else {
            panic!("not a response: {reply:?}");
        };
        assert_eq!(result["isError"], true, "{result}");
        let text: Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        Some(text["error"].clone())
    }

    fn claim(&self, answer: Result<BoardReply, BoardError>) -> Option<Value> {
        self.told("task_claim", json!({"task_id": "t-1"}), answer)
    }
}

fn hub(e: Error) -> Result<BoardReply, BoardError> {
    // As it comes off the wire: the uplink keeps what the hub sent, its code and parameters.
    Err(BoardError::hub(&e.to_info()))
}

fn unavailable() -> Value {
    json!({"code": "board.unavailable", "params": {"project_id": "p"}})
}

/// Each code an agent can act on passes with its documented parameters, and only those.
#[test]
fn the_hubs_refusal_an_agent_can_act_on_reaches_it_with_its_parameters() {
    let rig = Rig::new(true);
    let cases = [
        (
            Error::new(ErrorCode::MeshRecipientUnknown)
                .with("to", "beta/b1")
                .with("extra", "dropped"),
            json!({"code": "mesh.recipient_unknown", "params": {"to": "beta/b1"}}),
        ),
        (
            Error::new(ErrorCode::MeshInboxFull)
                .with("to", "beta/b1")
                .with("extra", "dropped"),
            json!({"code": "mesh.inbox_full", "params": {"to": "beta/b1"}}),
        ),
        (
            Error::new(ErrorCode::MeshRateLimited).with("extra", "dropped"),
            json!({"code": "mesh.rate_limited", "params": {}}),
        ),
        (
            Error::new(ErrorCode::NodeOffline).with("node_id", "beta"),
            json!({"code": "node.offline", "params": {"node_id": "beta"}}),
        ),
        (
            Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", "requests")
                .with("limit", 64),
            json!({"code": "node.resource_limit", "params": {"resource": "requests", "limit": 64}}),
        ),
        (
            Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "task_id"),
            json!({"code": "protocol.invalid_message", "params": {"field": "task_id"}}),
        ),
        (
            Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "to"),
            json!({"code": "protocol.invalid_message", "params": {"field": "to"}}),
        ),
    ];
    for (refusal, expected) in cases {
        assert_eq!(
            rig.claim(hub(refusal.clone())),
            Some(expected),
            "{refusal:?}"
        );
    }
}

/// An internal incident is never shown as it is, and a code the node does not know, `board.unavailable` itself (with the hub's folded
/// project), a field the node wrote or a tool an older hub does not know are all the board being unavailable.
#[test]
fn any_other_refusal_of_the_hub_is_the_board_being_unavailable() {
    let rig = Rig::new(true);
    let cases = [
        Error::new(ErrorCode::Internal).with("incident_id", "board.store"),
        Error::new(ErrorCode::Internal).with("incident_id", "board.handoff"),
        Error::new(ErrorCode::parse("board.someday")).with("to", "beta/b1"),
        Error::new(ErrorCode::BoardUnavailable).with("project_id", "folded"),
        Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "tool"),
        Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "from_agent"),
        Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "project_id"),
        Error::new(ErrorCode::ProtocolInvalidMessage),
        Error::new(ErrorCode::AuthForbidden),
    ];
    for refusal in cases {
        assert_eq!(
            rig.claim(hub(refusal.clone())),
            Some(unavailable()),
            "{refusal:?}"
        );
    }
}

/// The link's own errors are no answer at all, even when their code is one the hub may send (`node.offline`).
#[test]
fn no_answer_from_the_link_is_the_board_being_unavailable() {
    let rig = Rig::new(true);
    for code in ["node.offline", "node.timeout", "protocol.invalid_message"] {
        assert_eq!(
            rig.claim(Err(BoardError::Link(code))),
            Some(unavailable()),
            "{code}"
        );
    }
    // The hub's `node.offline` (a handoff's receiver away) is told; the link's is not.
    assert_eq!(
        rig.claim(hub(
            Error::new(ErrorCode::NodeOffline).with("node_id", "beta")
        ))
        .unwrap()["code"],
        "node.offline"
    );
}

/// A project the node does not know to be shared is left to its own broker whatever the hub answered, as before.
#[test]
fn a_refusal_for_a_project_not_known_to_be_shared_leaves_it_to_the_node() {
    let rig = Rig::new(false);
    let refusal = Error::new(ErrorCode::MeshRecipientUnknown).with("to", "beta/b1");
    assert_eq!(rig.claim(hub(refusal.clone())), None);
    assert_eq!(rig.claim(Err(BoardError::Link("node.offline"))), None);
    // A release asked of a shared board is never run locally: it is told the hub's refusal.
    assert_eq!(
        rig.told(
            agora_mesh::mcp::TASK_RELEASE_TOOL,
            json!({"task_id": "t-1", "reason": "blocked"}),
            hub(refusal)
        ),
        Some(json!({"code": "mesh.recipient_unknown", "params": {"to": "beta/b1"}}))
    );
}

/// A team tool of a shared project: the hub's refusal passes as for any board tool, but a refusal of the tool itself still means a hub
/// that does not answer the team tools (they are no longer listed on this link) and is told as the board being unavailable.
#[test]
fn a_team_tools_refusal_passes_except_the_one_that_marks_an_older_hub() {
    let rig = Rig::new(true);
    assert_eq!(
        rig.told(
            agora_mesh::mcp::TEAM_STATUS_TOOL,
            json!({}),
            hub(Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", "requests")
                .with("limit", 64))
        ),
        Some(
            json!({"code": "node.resource_limit", "params": {"resource": "requests", "limit": 64}})
        )
    );
    assert_eq!(rig.team.load(Ordering::Acquire), HUB_TEAM_ON);
    assert_eq!(
        rig.told(
            agora_mesh::mcp::TEAM_STATUS_TOOL,
            json!({}),
            hub(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "tool"))
        ),
        Some(unavailable())
    );
    assert_eq!(rig.team.load(Ordering::Acquire), HUB_TEAM_LACKS);
    // t-3168: an older hub is told by its refusal of the tool (or one naming no field), or by an answer of another kind on the link.
    for marks in [
        hub(Error::new(ErrorCode::ProtocolInvalidMessage)),
        Err(BoardError::Link("protocol.invalid_message")),
    ] {
        rig.team.store(HUB_TEAM_ON, Ordering::Release);
        assert_eq!(
            rig.told(agora_mesh::mcp::TEAM_STATUS_TOOL, json!({}), marks.clone()),
            Some(unavailable()),
            "{marks:?}"
        );
        assert_eq!(
            rig.team.load(Ordering::Acquire),
            HUB_TEAM_LACKS,
            "{marks:?}"
        );
    }
}

/// t-3168 (agora-ac's nit on t-3146): the hub's refusal of a team tool's arguments is the agent's to correct; the team tools stay on
/// this link, and a field the node wrote itself is the board being unavailable, as for any board tool.
#[test]
fn a_team_tools_argument_refusal_keeps_the_team_tools() {
    let rig = Rig::new(true);
    for field in ["arguments_json", "arguments"] {
        assert_eq!(
            rig.told(
                agora_mesh::mcp::TEAM_ROLE_TOOL,
                json!({}),
                hub(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field))
            ),
            Some(json!({"code": "protocol.invalid_message", "params": {"field": field}}))
        );
        assert_eq!(rig.team.load(Ordering::Acquire), HUB_TEAM_ON, "{field}");
    }
    assert_eq!(
        rig.told(
            agora_mesh::mcp::TEAM_ROLE_TOOL,
            json!({}),
            hub(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "from_agent"))
        ),
        Some(unavailable())
    );
    assert_eq!(rig.team.load(Ordering::Acquire), HUB_TEAM_ON);
}

/// The uplink's reading of the hub's error keeps its code (one the node does not know too) and both kinds of parameter.
#[test]
fn the_hubs_error_is_read_with_its_code_and_parameters() {
    let sent = Error::new(ErrorCode::NodeResourceLimit)
        .with("resource", "requests")
        .with("limit", 64);
    assert_eq!(BoardError::hub(&sent.to_info()), BoardError::Hub(sent));
    let mut unknown = agora_protocol::v1::ErrorInfo {
        code: "board.someday".into(),
        ..Default::default()
    };
    unknown.params.insert(
        "empty".into(),
        agora_protocol::v1::ParamValue { value: None },
    );
    let read = BoardError::hub(&unknown);
    assert_eq!(read.code(), "board.someday");
    assert_eq!(
        read,
        BoardError::Hub(Error::new(ErrorCode::parse("board.someday")))
    );
    assert_eq!(BoardError::Link("node.timeout").code(), "node.timeout");
}
