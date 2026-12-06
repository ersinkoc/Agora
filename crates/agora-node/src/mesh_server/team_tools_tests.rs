//! ADR-0155 (t-2979): an agent whose project's team this node writes is offered `team_status` and `team_role`, and `task_create` with
//! its `reviews` argument; its own role is answered by who the node's ledger says it is. Before this the node never turned them on.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use crate::mesh_server::team_writer::{TeamCommand, TeamRequest};
use std::io::{BufRead, BufReader};

/// An agent's MCP connection on its mesh socket.
struct Client {
    w: LocalStream,
    r: BufReader<LocalStream>,
}

impl Client {
    fn new(sock: &Path) -> Self {
        let w = agora_platform::local_connect(sock).unwrap();
        let r = w.try_clone().unwrap();
        r.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut c = Self {
            w,
            r: BufReader::new(r),
        };
        c.rpc("initialize", json!({"protocolVersion": "2025-06-18"}));
        c
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        send_line(
            &mut self.w,
            &json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string(),
        )
        .unwrap();
        let mut line = String::new();
        self.r.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    /// The listed tool names, and whether `task_create` takes `reviews`.
    fn listed(&mut self) -> (Vec<String>, bool) {
        let list = self.rpc("tools/list", json!({}));
        let tools = list["result"]["tools"].as_array().unwrap().clone();
        let names = tools
            .iter()
            .filter_map(|t| t["name"].as_str().map(str::to_owned))
            .collect();
        let reviews = tools
            .iter()
            .find(|t| t["name"] == "task_create")
            .is_some_and(|t| t.pointer("/inputSchema/properties/reviews").is_some());
        (names, reviews)
    }

    fn has_team_tools(&mut self) -> bool {
        let (names, reviews) = self.listed();
        let status = names.iter().any(|n| n == "team_status");
        let role = names.iter().any(|n| n == "team_role");
        assert_eq!((status, role), (status, status), "both or neither");
        assert_eq!(reviews, status, "`reviews` comes with the team tools");
        status
    }

    fn call(&mut self, name: &str) -> Value {
        self.rpc("tools/call", json!({"name": name, "arguments": {}}))
    }
}

/// The ledger as a map from agent id to the run of its first start.
struct Ledger(HashMap<&'static str, [u8; 16]>);
impl AgentIdentities for Ledger {
    fn identity(&self, agent: &AgentId) -> Option<agora_core::team::AgentIdentity> {
        let first = *self.0.get(agent.as_str())?;
        Some(agora_core::team::AgentIdentity {
            node: agora_core::NodeId::new("n"),
            agent: agent.clone(),
            first_run: agora_core::RunId::new(first),
        })
    }
}

fn agent(id: &str, project: &str) -> AgentInfo {
    AgentInfo {
        id: AgentId::new(id),
        node: "n".into(),
        project: project.into(),
        kind: "fixture".into(),
        label: id.into(),
        worktree: String::new(),
        state: "idle".into(),
    }
}

#[test]
fn a_project_whose_team_this_node_writes_offers_the_team_tools_and_answers_the_ledgers_identity() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("team-tools-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    server.open_local_boards(&dir, "n", &std::collections::BTreeSet::new());
    server.set_team_writer(true);
    server.set_agent_identities(Arc::new(Ledger(
        [("a", [1; 16]), ("c", [3; 16])].into_iter().collect(),
    )));
    // a: proven by the ledger (first run 1) and given the leader role; b: in the same project, no first run in the ledger; c: proven,
    // in a project nobody gave a team.
    let mut a = Client::new(&server.register(agent("a", "p")).unwrap());
    let mut b = Client::new(&server.register(agent("b", "p")).unwrap());
    let mut c = Client::new(&server.register(agent("c", "q")).unwrap());
    assert!(
        !a.has_team_tools(),
        "no team yet: the project is not on the board"
    );
    let unknown = a.call("team_role");
    assert_eq!(unknown["error"]["code"], -32602, "{unknown}");

    let leader = agora_core::team::AgentIdentity {
        node: agora_core::NodeId::new("n"),
        agent: AgentId::new("a"),
        first_run: agora_core::RunId::new([1; 16]),
    };
    server
        .change_team(
            &TeamRequest {
                project: "p".into(),
                expected: 0,
                identity: leader.clone(),
                command: TeamCommand::SetRole {
                    role: Some(agora_core::team::Role::Leader),
                    // A role goes to a run its host proved is this identity's (the control layer's check, done by the test).
                    run: Some(agora_mesh::broker::team::ProvenRun {
                        identity: leader,
                        run: agora_core::RunId::new([0xa1; 16]),
                    }),
                },
            },
            |_| true,
        )
        .unwrap();

    // The proven agent: both tools listed, `reviews` offered, its own role with the built-in instructions and their author.
    assert!(a.has_team_tools());
    let role = agora_mesh::mcp::tool_result_value(&a.call("team_role")["result"]).unwrap();
    assert_eq!(role["role"], "leader", "{role}");
    assert_eq!(role["identity_known"], true);
    assert_eq!(role["instructions_author"], "agora");
    assert!(role["instructions"].as_str().is_some_and(|t| !t.is_empty()));
    let status = agora_mesh::mcp::tool_result_value(&a.call("team_status")["result"]).unwrap();
    assert_eq!(status["leader"]["agent"], "a", "{status}");
    assert_eq!(status["you"]["role"], "leader");

    // Without a first run in the ledger: the project's team is shown, but never a role for the caller (an id alone proves nothing).
    assert!(b.has_team_tools());
    let role = agora_mesh::mcp::tool_result_value(&b.call("team_role")["result"]).unwrap();
    assert_eq!(
        (role["role"].clone(), role["identity_known"].clone()),
        (Value::Null, json!(false)),
        "{role}"
    );
    let status = agora_mesh::mcp::tool_result_value(&b.call("team_status")["result"]).unwrap();
    assert_eq!(status["leader"]["agent"], "a", "{status}");
    assert_eq!(status["you"]["identity_known"], false);

    // Another project, not on the board: nothing listed, and a call is not a tool here.
    assert!(!c.has_team_tools());
    assert_eq!(c.call("team_status")["error"]["code"], -32602);

    // A shared project's team is the hub's: the node lists none for it.
    server.mark_shared_for_test("p");
    assert!(!a.has_team_tools());
    server.shares.set("p", false);
    assert!(a.has_team_tools());

    // A node that does not write teams lists none, from the next line on.
    server.set_team_writer(false);
    assert!(!a.has_team_tools());
    assert_eq!(a.call("team_role")["error"]["code"], -32602);
    drop((a, b, c, server));
    let _ = std::fs::remove_dir_all(dir);
}

/// ADR-0155 (t-3069): a hub that writes shared projects' teams, for tests. It says whether the project is shared, answers the team
/// tools with a fixed team, and keeps every board call it was asked. `older`: a hub released with `team.v1` before it answered the
/// team tools (its board refuses them as an unknown tool, `protocol.invalid_message`). `silent`: one that never answers.
struct TeamHub {
    shared: std::sync::atomic::AtomicBool,
    older: std::sync::atomic::AtomicBool,
    silent: std::sync::atomic::AtomicBool,
    calls: Mutex<Vec<(String, String, String, Value)>>,
}

impl TeamHub {
    fn new(shared: bool) -> Arc<Self> {
        Arc::new(Self {
            shared: shared.into(),
            older: false.into(),
            silent: false.into(),
            calls: Mutex::new(Vec::new()),
        })
    }
}

impl TeamHub {
    fn asked(&self, tool: &str) -> Vec<(String, String, Value)> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, _, t, _)| t == tool)
            .map(|(agent, project, _, args)| (agent.clone(), project.clone(), args.clone()))
            .collect()
    }
}

impl RemoteLink for TeamHub {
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
        from_agent: &str,
        project: &str,
        tool: &str,
        arguments_json: &str,
        done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
    ) {
        let args: Value = serde_json::from_str(arguments_json).unwrap();
        self.calls
            .lock()
            .unwrap()
            .push((from_agent.into(), project.into(), tool.into(), args));
        if self.silent.load(std::sync::atomic::Ordering::SeqCst) {
            return; // `done` dropped unanswered, as a link that lost the call
        }
        if self.older.load(std::sync::atomic::Ordering::SeqCst)
            && matches!(tool, "team_status" | "team_role")
        {
            return done(Err(BoardError::Hub(
                agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolInvalidMessage)
                    .with("field", "tool"),
            )));
        }
        let shared = self.shared.load(std::sync::atomic::Ordering::SeqCst);
        let answer = match tool {
            "team_status" => {
                json!({"project": project, "team_version": 7, "you": {"role": "reviewer"}})
            }
            "team_role" => json!({"role": "reviewer", "team_version": 7}),
            _ => json!({"task_id": "t-9"}),
        };
        done(Ok(BoardReply {
            shared,
            result_json: if shared {
                agora_mesh::mcp::ok_tool_result(&answer).to_string()
            } else {
                String::new()
            },
        }));
    }
}

#[test]
fn a_shared_projects_agents_get_the_team_tools_and_the_hubs_board_answers_them() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("team-tools-hub-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    server.set_team_writer(true);
    server.set_agent_identities(Arc::new(Ledger([("a", [1; 16])].into_iter().collect())));
    let hub = TeamHub::new(true);
    server.set_remote(hub.clone());
    let mut a = Client::new(&server.register(agent("a", "p")).unwrap());

    // A hub that did not agree `team.v1` writes no team: nothing listed, nothing asked.
    assert!(!a.has_team_tools());
    assert!(hub.asked("team_status").is_empty());

    // With it, the node's first list asks the hub's board whether the project is shared, and lists the tools (and `reviews`).
    server.hub_welcomed(&[agora_protocol::handshake::TEAM_V1.into()]);
    assert!(a.has_team_tools());
    assert_eq!(
        hub.asked("team_status"),
        [("a".into(), "p".into(), json!({}))]
    );
    // Known shared now: a later list asks nothing more.
    assert!(a.has_team_tools());
    assert_eq!(hub.asked("team_status").len(), 1);

    // The tools are the hub board's answers, never the node broker's (which holds no team of the project).
    let role = agora_mesh::mcp::tool_result_value(&a.call("team_role")["result"]).unwrap();
    assert_eq!(role["role"], "reviewer", "{role}");
    let status = agora_mesh::mcp::tool_result_value(&a.call("team_status")["result"]).unwrap();
    assert_eq!(status["team_version"], 7, "{status}");
    assert_eq!(hub.asked("team_role").len(), 1);
    // A review link goes to the hub's board with the task.
    let created = a.rpc(
        "tools/call",
        json!({"name": "task_create", "arguments": {"title": "review it", "reviews": "t-3"}}),
    );
    assert!(created["result"]["isError"] != json!(true), "{created}");
    assert_eq!(hub.asked("task_create")[0].2["reviews"], "t-3");

    // The hub says the project is no longer shared: the team tools answer `board.unavailable`, and the next list drops them.
    hub.shared.store(false, std::sync::atomic::Ordering::SeqCst);
    let gone = a.call("team_status");
    let text = gone["result"]["content"][0]["text"].as_str().unwrap_or("");
    assert!(text.contains("board.unavailable"), "{gone}");
    assert!(!a.has_team_tools());

    // A project the hub says is not shared: asked once, then not again while the answer is fresh; no tools listed.
    hub.shared.store(false, std::sync::atomic::Ordering::SeqCst);
    let mut c = Client::new(&server.register(agent("c", "q")).unwrap());
    let before = hub.asked("team_status").len();
    assert!(!c.has_team_tools());
    assert!(!c.has_team_tools());
    assert_eq!(hub.asked("team_status").len(), before + 1);
    assert_eq!(c.call("team_status")["error"]["code"], -32602);

    // The link to the hub ended: the hub's team is not offered.
    server.mark_shared_for_test("p");
    server.hub_disconnected();
    assert!(!a.has_team_tools());
    drop((a, c, server));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_hub_that_does_not_answer_the_team_tools_never_has_them_listed_and_a_silent_one_is_not_asked_again_at_once(
) {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("team-tools-older-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    server.set_team_writer(true);
    server.set_agent_identities(Arc::new(Ledger([("a", [1; 16])].into_iter().collect())));
    let hub = TeamHub::new(true);
    hub.older.store(true, std::sync::atomic::Ordering::SeqCst);
    server.set_remote(hub.clone());
    let welcome = || server.hub_welcomed(&[agora_protocol::handshake::TEAM_V1.into()]);
    welcome();
    let mut a = Client::new(&server.register(agent("a", "p")).unwrap());
    // Known shared from another board call: the hub agreed `team.v1`, but its board refuses `team_status`. Nothing is listed, not
    // `reviews` either, and the hub is not asked again on this link.
    server.mark_shared_for_test("p");
    assert!(!a.has_team_tools());
    assert!(!a.has_team_tools());
    assert_eq!(hub.asked("team_status").len(), 1);
    // A call is not a tool here: never sent to that hub, never the broker's team.
    assert_eq!(a.call("team_status")["error"]["code"], -32602);
    assert_eq!(hub.asked("team_status").len(), 1);
    // The next Welcome (the hub may have been updated) asks again.
    hub.older.store(false, std::sync::atomic::Ordering::SeqCst);
    welcome();
    assert!(a.has_team_tools());
    assert_eq!(hub.asked("team_status").len(), 2);

    // A hub that never answers: a list waits once, and the next within LOCAL_FOR does not ask.
    hub.silent.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut c = Client::new(&server.register(agent("c", "q")).unwrap());
    assert!(!c.has_team_tools());
    assert_eq!(hub.asked("team_status").len(), 3);
    assert!(!c.has_team_tools());
    assert_eq!(hub.asked("team_status").len(), 3, "not asked again at once");
    // ... and q is not taken for "not shared": a board call still goes to the hub.
    assert!(server.shares.get("q").is_none());
    drop((a, c, server));
    let _ = std::fs::remove_dir_all(dir);
}

/// ADR-0155 (t-2931 slice 3d-3): a Review project with a team is handed over, with its team, only while the connected hub agreed on
/// `team.v1` (its `Welcome`); before that, and once the link is gone, the join waits.
#[test]
fn a_team_goes_with_its_board_only_to_a_hub_that_agreed_on_teams() {
    use agora_protocol::v1::BoardJoinV2;
    let dir = std::env::temp_dir().join(format!("team-handover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    server.open_local_boards(
        &dir,
        "n",
        &["p".to_string(), "q".to_string()].into_iter().collect(),
    );
    server.set_team_writer(true);
    for project in ["p", "q"] {
        let who = agora_core::team::AgentIdentity {
            node: agora_core::NodeId::new("n"),
            agent: AgentId::new("a"),
            first_run: agora_core::RunId::new([1; 16]),
        };
        server
            .change_team(
                &TeamRequest {
                    project: project.into(),
                    expected: 0,
                    identity: who,
                    command: TeamCommand::SetRole {
                        role: Some(agora_core::team::Role::Developer),
                        run: None,
                    },
                },
                |_| true,
            )
            .unwrap();
    }
    let join = |project: &str, id: u8| BoardJoinV2 {
        project_id: project.into(),
        transfer_id: vec![id; 16],
    };
    let redact = |_: &mut String, _: usize| {};
    assert!(server
        .prepare_local_promotion(&join("p", 1), [9; 32], redact)
        .is_err());
    server.hub_welcomed(&[agora_protocol::handshake::TEAM_V1.to_string()]);
    let taken = server
        .prepare_local_promotion(&join("p", 1), [9; 32], redact)
        .unwrap();
    assert_eq!(taken.team.map(|t| t.team_version), Some(1));
    server.hub_disconnected();
    assert!(server
        .prepare_local_promotion(&join("q", 2), [9; 32], redact)
        .is_err());
    server.hub_welcomed(&[]);
    assert!(server
        .prepare_local_promotion(&join("q", 2), [9; 32], redact)
        .is_err());
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}
