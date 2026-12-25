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
                json!({"project": project, "team_version": 7, "you": {"role": "reviewer"},
                    "leader": {"node": "hubnode", "agent": "lead", "role": "leader", "bound": true}})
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
    for name in ["team_status", "team_role"] {
        let response = c.call(name);
        let error = &response["error"];
        assert_eq!(error["code"], -32602);
        assert_eq!(error["message"], "protocol.capability_missing");
        assert_eq!(error["data"]["code"], "protocol.capability_missing");
        assert_eq!(error["data"]["params"]["capability"], "team.v1");
    }

    // The link to the hub ended: the hub's team is not offered.
    server.mark_shared_for_test("p");
    server.hub_disconnected();
    assert!(!a.has_team_tools());
    drop((a, c, server));
    let _ = std::fs::remove_dir_all(dir);
}

/// t-6321: an agent whose client listed its tools before the node knew the hub answers the team tools (a client lists once, at its
/// start; the node's link may come up, or back, later) still reaches the hub's team: its first `team_status` call asks the hub's board
/// as a list would, instead of falling to the node's broker (which has no team and answered `-32602`).
#[test]
fn a_team_call_without_a_list_first_asks_the_hubs_board() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("team-tools-call-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    server.set_team_writer(true);
    server.set_agent_identities(Arc::new(Ledger([("a", [1; 16])].into_iter().collect())));
    let hub = TeamHub::new(true);
    server.set_remote(hub.clone());
    server.hub_welcomed(&[agora_protocol::handshake::TEAM_V1.into()]);
    let mut a = Client::new(&server.register(agent("a", "p")).unwrap());
    // No `tools/list`: the call itself asks whether the project is shared, then the hub's board answers it.
    let status = agora_mesh::mcp::tool_result_value(&a.call("team_status")["result"]).unwrap();
    assert_eq!(status["team_version"], 7, "{status}");
    assert_eq!(
        hub.asked("team_status").len(),
        2,
        "the probe, then the call"
    );
    // Known shared now: a later call is the hub's at once.
    let role = agora_mesh::mcp::tool_result_value(&a.call("team_role")["result"]).unwrap();
    assert_eq!(role["role"], "reviewer", "{role}");
    assert_eq!(hub.asked("team_status").len(), 2);
    drop((a, server));
    let _ = std::fs::remove_dir_all(dir);
}

/// t-6321: a node that keeps no statement of a shared project's team (one without a board of its own never gets one) learns the
/// project's bound leader from the hub's board, so `mesh.wake_terminal = leader` can wake its agents for the leader's items. The ask
/// is never waited for (the look runs in the supervision loop), and the answer, a "none" too, is kept a while.
#[test]
fn a_node_without_the_teams_statement_learns_the_leader_from_the_hubs_board() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("team-leader-hub-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    let hub = TeamHub::new(true);
    server.set_remote(hub.clone());
    let _a = server.register(agent("a", "p")).unwrap();
    let a = AgentId::new("a");
    let leader = Some(("hubnode".to_string(), "lead".to_string()));
    // The first look sends the ask and goes on without waiting (it runs in the supervision loop); the next one has the answer.
    assert_eq!(server.leaders_of(std::slice::from_ref(&a)), [None]);
    assert_eq!(
        server.leaders_of(std::slice::from_ref(&a)),
        std::slice::from_ref(&leader)
    );
    assert_eq!(server.leaders_of(std::slice::from_ref(&a)), [leader]);
    assert_eq!(
        hub.asked("team_status").len(),
        1,
        "kept, not asked at every look"
    );
    // A project the hub says is not shared has none, kept as long.
    hub.shared.store(false, std::sync::atomic::Ordering::SeqCst);
    let _b = server.register(agent("b", "q")).unwrap();
    let b = AgentId::new("b");
    assert_eq!(server.leaders_of(std::slice::from_ref(&b)), [None]);
    assert_eq!(server.leaders_of(std::slice::from_ref(&b)), [None]);
    assert_eq!(hub.asked("team_status").len(), 2);
    // A hub that never answers holds nothing up: the look goes on with none.
    hub.silent.store(true, std::sync::atomic::Ordering::SeqCst);
    let _c = server.register(agent("c", "r")).unwrap();
    let started = std::time::Instant::now();
    assert_eq!(server.leaders_of(&[AgentId::new("c")]), [None]);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "never waited for"
    );
    drop(server);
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

/// The runs the supervisor runs agents under: a under 0xa1, b under 0xb1, c under 0xc1, or another run when `moved`.
struct Runs(std::sync::atomic::AtomicBool);
impl TakeNextGate for Runs {
    fn run(&self, agent: &AgentId) -> Result<[u8; 16], &'static str> {
        self.reporting_run(agent)
    }
    fn reporting_run(&self, agent: &AgentId) -> Result<[u8; 16], &'static str> {
        if self.0.load(std::sync::atomic::Ordering::SeqCst) {
            return Ok([0x99; 16]);
        }
        match agent.as_str() {
            "a" => Ok([0xa1; 16]),
            "b" => Ok([0xb1; 16]),
            "c" => Ok([0xc1; 16]),
            _ => Err("unknown_run"),
        }
    }
}

/// A supervisor that is busy for a moment.
struct Busy;
impl TakeNextGate for Busy {
    fn run(&self, _: &AgentId) -> Result<[u8; 16], &'static str> {
        Err("supervisor_busy")
    }
    fn reporting_run(&self, _: &AgentId) -> Result<[u8; 16], &'static str> {
        Err("supervisor_busy")
    }
}

/// t-6058: a supervisor busy for the first `n` asks (a launch holding it), then running a under 0xa1.
struct BusyFor(std::sync::atomic::AtomicUsize);
impl TakeNextGate for BusyFor {
    fn run(&self, agent: &AgentId) -> Result<[u8; 16], &'static str> {
        self.reporting_run(agent)
    }
    fn reporting_run(&self, agent: &AgentId) -> Result<[u8; 16], &'static str> {
        let left = self.0.load(std::sync::atomic::Ordering::SeqCst);
        if left > 0 {
            self.0.store(left - 1, std::sync::atomic::Ordering::SeqCst);
            return Err("supervisor_busy");
        }
        Runs(std::sync::atomic::AtomicBool::new(false)).reporting_run(agent)
    }
}

/// Records each give it is asked to carry out, and answers `answer`.
struct Gives(
    Mutex<Vec<(String, String, String, String)>>,
    Option<agora_protocol::Error>,
);
/// Records each grant end it hears of.
#[derive(Default)]
struct Ends(Mutex<Vec<(String, u64)>>);
impl LeaderGives for Ends {
    fn give(&self, _: &LeaderGive<'_>) -> Result<Value, agora_protocol::Error> {
        Ok(Value::Null)
    }
    fn grant_ended(&self, project: &str, version: u64) {
        self.0.lock().unwrap().push((project.to_string(), version));
    }
}

/// ADR-0155 slice 2 (t-2128 S4): every change that ends the leader's grant (another leader, Remove, a renewal) tells who carries out
/// leader gives, once, with the ended grant's version; a change that keeps it says nothing.
#[test]
fn whoever_carries_out_gives_hears_each_end_of_a_grant() {
    use crate::mesh_server::team_writer::{TeamCommand, TeamRequest};
    use agora_core::team::{GrantAction, LeaderGrant, Role};
    let dir = std::env::temp_dir().join(format!("team-grant-ends-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    server.open_local_boards(&dir, "n", &std::collections::BTreeSet::new());
    server.set_team_writer(true);
    let ends = Arc::new(Ends::default());
    server.set_leader_gives(Arc::clone(&ends) as Arc<dyn LeaderGives>);
    let who = |name: &str, first: u8| agora_core::team::AgentIdentity {
        node: agora_core::NodeId::new("n"),
        agent: AgentId::new(name),
        first_run: agora_core::RunId::new([first; 16]),
    };
    let role = |expected: u64, name: &str, first: u8, run: u8, role: Role| TeamRequest {
        project: "p".into(),
        expected,
        identity: who(name, first),
        command: TeamCommand::SetRole {
            role: Some(role),
            run: Some(agora_mesh::broker::team::ProvenRun {
                identity: who(name, first),
                run: agora_core::RunId::new([run; 16]),
            }),
        },
    };
    let grant = |version: u64| TeamRequest {
        project: "p".into(),
        expected: version - 1,
        identity: who("a", 1),
        command: TeamCommand::GrantSet {
            grant: LeaderGrant {
                leader: who("a", 1),
                bound_run: agora_core::RunId::new([0xa1; 16]),
                version,
                actions: [GrantAction::Give].into_iter().collect(),
                include_skip_permissions: false,
                expires_at_ms: u64::MAX,
                statement: Vec::new(),
            },
        },
    };
    server
        .change_team(&role(0, "a", 1, 0xa1, Role::Leader), |_| true)
        .unwrap();
    server.change_team(&grant(2), |_| true).unwrap();
    server
        .change_team(&role(2, "c", 3, 0xc1, Role::Reviewer), |_| true)
        .unwrap();
    assert!(
        ends.0.lock().unwrap().is_empty(),
        "a change elsewhere keeps the grant"
    );
    server.change_team(&grant(4), |_| true).unwrap();
    let end = TeamRequest {
        project: "p".into(),
        expected: 4,
        identity: who("a", 1),
        command: TeamCommand::GrantEnd,
    };
    server.change_team(&end, |_| true).unwrap();
    server.change_team(&grant(6), |_| true).unwrap();
    server
        .change_team(&role(6, "b", 2, 0xb1, Role::Leader), |_| true)
        .unwrap();
    assert_eq!(
        ends.0.lock().unwrap().as_slice(),
        &[
            ("p".to_string(), 2),
            ("p".to_string(), 4),
            ("p".to_string(), 6)
        ],
        "a renewal, Remove and another leader each ended a grant"
    );
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}

impl LeaderGives for Gives {
    fn give(&self, g: &LeaderGive<'_>) -> Result<Value, agora_protocol::Error> {
        self.0.lock().unwrap().push((
            g.project.to_string(),
            g.task_id.to_string(),
            g.agent.as_str().to_string(),
            g.leader.as_str().to_string(),
        ));
        match &self.1 {
            Some(e) => Err(e.clone()),
            None => Ok(json!({"given": true})),
        }
    }
}

/// ADR-0155 slice 2 (t-2128 S3): `task_give` is listed to the leader a grant in force names (with `give`, not expired) and carried out
/// only for a call from the grant's bound run; anyone else is `team.not_leader`, an expired grant `team.grant_expired`, and the control
/// layer's own refusal reaches the leader as it is.
#[test]
fn only_the_grants_leader_from_its_bound_run_gives_and_only_while_the_grant_says_so() {
    use crate::mesh_server::team_writer::{TeamCommand, TeamRequest};
    use agora_core::team::{GrantAction, LeaderGrant, Role};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("team-give-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    server.open_local_boards(&dir, "n", &std::collections::BTreeSet::new());
    server.set_team_writer(true);
    server.set_agent_identities(Arc::new(Ledger(
        [("a", [1; 16]), ("b", [2; 16]), ("c", [3; 16])]
            .into_iter()
            .collect(),
    )));
    let moved = Arc::new(Runs(std::sync::atomic::AtomicBool::new(false)));
    server.set_take_next_gate(Arc::clone(&moved) as Arc<dyn TakeNextGate>);
    let gives = Arc::new(Gives(Mutex::new(Vec::new()), None));
    server.set_leader_gives(Arc::clone(&gives) as Arc<dyn LeaderGives>);
    let mut a = Client::new(&server.register(agent("a", "p")).unwrap());
    let mut b = Client::new(&server.register(agent("b", "p")).unwrap());
    let who = |name: &str, first: u8| agora_core::team::AgentIdentity {
        node: agora_core::NodeId::new("n"),
        agent: AgentId::new(name),
        first_run: agora_core::RunId::new([first; 16]),
    };
    let role = |expected: u64, name: &str, first: u8, run: u8, role: Role| TeamRequest {
        project: "p".into(),
        expected,
        identity: who(name, first),
        command: TeamCommand::SetRole {
            role: Some(role),
            run: Some(agora_mesh::broker::team::ProvenRun {
                identity: who(name, first),
                run: agora_core::RunId::new([run; 16]),
            }),
        },
    };
    server
        .change_team(&role(0, "a", 1, 0xa1, Role::Leader), |_| true)
        .unwrap();
    server
        .change_team(&role(1, "b", 2, 0xb1, Role::Developer), |_| true)
        .unwrap();
    let listed = |c: &mut Client| c.listed().0.iter().any(|n| n == "task_give");
    let give = |c: &mut Client, task: &str, to: &str| {
        c.rpc(
            "tools/call",
            json!({"name": "task_give", "arguments": {"task_id": task, "agent": to}}),
        )
    };
    let code = |v: &Value| {
        agora_mesh::mcp::tool_result_value(&v["result"])
            .and_then(|e| {
                e["error"]["code"]
                    .as_str()
                    .or(e["code"].as_str())
                    .map(str::to_owned)
            })
            .unwrap_or_default()
    };
    // No grant yet: not listed, and a call is the caller not being a leader with a grant.
    assert!(!listed(&mut a));
    assert_eq!(code(&give(&mut a, "t-1", "b")), "team.not_leader");
    let grant = |version: u64, actions: &[GrantAction], expires: u64| TeamRequest {
        project: "p".into(),
        expected: version - 1,
        identity: who("a", 1),
        command: TeamCommand::GrantSet {
            grant: LeaderGrant {
                leader: who("a", 1),
                bound_run: agora_core::RunId::new([0xa1; 16]),
                version,
                actions: actions.iter().copied().collect(),
                include_skip_permissions: false,
                expires_at_ms: expires,
                statement: Vec::new(),
            },
        },
    };
    let later = now_ms() + 3_600_000;
    server
        .change_team(
            &grant(3, &[GrantAction::Create, GrantAction::Give], later),
            |_| true,
        )
        .unwrap();
    assert!(listed(&mut a), "the leader the grant names");
    assert!(!listed(&mut b), "not another agent of the project");
    // The leader's give is carried out, once, as asked.
    let done = give(&mut a, "t-1", "b");
    assert_eq!(
        agora_mesh::mcp::tool_result_value(&done["result"]),
        Some(json!({"given": true})),
        "{done}"
    );
    assert_eq!(
        gives.0.lock().unwrap().as_slice(),
        &[("p".into(), "t-1".into(), "b".into(), "a".into())]
    );
    // Another agent, the leader under another run, and words that are not a task or an agent of this machine: nothing is given.
    assert_eq!(code(&give(&mut b, "t-1", "a")), "team.not_leader");
    moved.0.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(code(&give(&mut a, "t-1", "b")), "team.not_leader");
    moved.0.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        code(&give(&mut a, "t-1", "m/b")),
        "protocol.invalid_message"
    );
    let no_task = a.rpc(
        "tools/call",
        json!({"name": "task_give", "arguments": {"agent": "b"}}),
    );
    assert_eq!(code(&no_task), "protocol.invalid_message");
    assert_eq!(gives.0.lock().unwrap().len(), 1);
    // A grant without `give`: not listed, refused.
    server
        .change_team(&grant(4, &[GrantAction::Create], later), |_| true)
        .unwrap();
    assert!(!listed(&mut a));
    assert_eq!(code(&give(&mut a, "t-1", "b")), "team.not_leader");
    // An expired grant: not listed, refused as expired.
    server
        .change_team(&grant(5, &[GrantAction::Give], 1), |_| true)
        .unwrap();
    assert!(!listed(&mut a));
    assert_eq!(code(&give(&mut a, "t-1", "b")), "team.grant_expired");
    assert_eq!(gives.0.lock().unwrap().len(), 1);
    drop((a, b, server));
    let _ = std::fs::remove_dir_all(dir);

    // The control layer's refusal reaches the leader unchanged.
    let dir = std::env::temp_dir().join(format!("team-give-refused-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    server.open_local_boards(&dir, "n", &std::collections::BTreeSet::new());
    server.set_team_writer(true);
    server.set_agent_identities(Arc::new(Ledger([("a", [1; 16])].into_iter().collect())));
    server.set_take_next_gate(Arc::new(Runs(std::sync::atomic::AtomicBool::new(false))));
    let refused = agora_protocol::Error::new(agora_protocol::ErrorCode::TeamGrantRefused)
        .with("project_id", "p")
        .with("reason", "policy");
    server.set_leader_gives(Arc::new(Gives(Mutex::new(Vec::new()), Some(refused))));
    let mut a = Client::new(&server.register(agent("a", "p")).unwrap());
    server
        .change_team(&role(0, "a", 1, 0xa1, Role::Leader), |_| true)
        .unwrap();
    server
        .change_team(&grant(2, &[GrantAction::Give], later), |_| true)
        .unwrap();
    assert_eq!(code(&give(&mut a, "t-1", "b")), "team.grant_refused");
    // A supervisor busy past the leader's wait is a retry, never a refusal that reads as final.
    server.set_take_next_gate(Arc::new(Busy));
    assert_eq!(code(&give(&mut a, "t-1", "b")), "board.unavailable");
    // t-6058: busy for a moment within the wait (a launch holding it): the give goes on to the control layer, as if the supervisor had
    // never been busy, and its answer is the control layer's (this connection's refusal), not `board.unavailable`.
    server.set_take_next_gate(Arc::new(BusyFor(std::sync::atomic::AtomicUsize::new(3))));
    assert_eq!(code(&give(&mut a, "t-1", "b")), "team.grant_refused");
    drop((a, server));
    let _ = std::fs::remove_dir_all(dir);
}

/// Records each leader's transfer it is asked to carry out, and answers with what it was asked.
#[derive(Default)]
struct Transfers(Mutex<Vec<Asked>>);
/// Project, task, target, leader, claim revision and transfer id of one transfer asked for.
type Asked = (
    String,
    String,
    String,
    String,
    Option<u64>,
    Option<[u8; 16]>,
);
impl LeaderGives for Transfers {
    fn give(&self, _: &LeaderGive<'_>) -> Result<Value, agora_protocol::Error> {
        Ok(Value::Null)
    }
    fn transfer(&self, t: &LeaderTransfer<'_>) -> Result<Value, agora_protocol::Error> {
        self.0.lock().unwrap().push((
            t.project.to_string(),
            t.task_id.to_string(),
            t.to.as_str().to_string(),
            t.leader.as_str().to_string(),
            t.claim_revision,
            t.transfer_id,
        ));
        Ok(json!({"moved": true}))
    }
}

/// ADR-0156 slice 3 (t-3205 S7): `task_transfer` is listed to the leader a grant in force names only while it carries `move_on_quota`
/// and has not expired, and carried out only for a call from the grant's bound run, with its arguments checked (a repeat's claim
/// revision and transfer id passed on); anyone else is `team.not_leader`, an expired grant `team.grant_expired`. Who carries out gives
/// but not transfers (an older one) answers the capability missing.
#[test]
fn only_the_grants_leader_with_move_on_quota_transfers_from_its_bound_run() {
    use crate::mesh_server::team_writer::{TeamCommand, TeamRequest};
    use agora_core::team::{GrantAction, LeaderGrant, Role};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("team-transfer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    server.open_local_boards(&dir, "n", &std::collections::BTreeSet::new());
    server.set_team_writer(true);
    server.set_agent_identities(Arc::new(Ledger(
        [("a", [1; 16]), ("b", [2; 16])].into_iter().collect(),
    )));
    let moved = Arc::new(Runs(std::sync::atomic::AtomicBool::new(false)));
    server.set_take_next_gate(Arc::clone(&moved) as Arc<dyn TakeNextGate>);
    let transfers = Arc::new(Transfers::default());
    server.set_leader_gives(Arc::clone(&transfers) as Arc<dyn LeaderGives>);
    let mut a = Client::new(&server.register(agent("a", "p")).unwrap());
    let mut b = Client::new(&server.register(agent("b", "p")).unwrap());
    let who = |name: &str, first: u8| agora_core::team::AgentIdentity {
        node: agora_core::NodeId::new("n"),
        agent: AgentId::new(name),
        first_run: agora_core::RunId::new([first; 16]),
    };
    let role = |expected: u64, name: &str, first: u8, run: u8, role: Role| TeamRequest {
        project: "p".into(),
        expected,
        identity: who(name, first),
        command: TeamCommand::SetRole {
            role: Some(role),
            run: Some(agora_mesh::broker::team::ProvenRun {
                identity: who(name, first),
                run: agora_core::RunId::new([run; 16]),
            }),
        },
    };
    let grant = |version: u64, actions: &[GrantAction], expires: u64| TeamRequest {
        project: "p".into(),
        expected: version - 1,
        identity: who("a", 1),
        command: TeamCommand::GrantSet {
            grant: LeaderGrant {
                leader: who("a", 1),
                bound_run: agora_core::RunId::new([0xa1; 16]),
                version,
                actions: actions.iter().copied().collect(),
                include_skip_permissions: false,
                expires_at_ms: expires,
                statement: Vec::new(),
            },
        },
    };
    server
        .change_team(&role(0, "a", 1, 0xa1, Role::Leader), |_| true)
        .unwrap();
    let listed = |c: &mut Client| c.listed().0.iter().any(|n| n == "task_transfer");
    let transfer = |c: &mut Client, args: Value| {
        c.rpc(
            "tools/call",
            json!({"name": "task_transfer", "arguments": args}),
        )
    };
    let code = |v: &Value| {
        agora_mesh::mcp::tool_result_value(&v["result"])
            .and_then(|e| {
                let code = e["error"]["code"].as_str().or(e["code"].as_str())?;
                let field = e["error"]["params"]["field"]
                    .as_str()
                    .or(e["params"]["field"].as_str())
                    .unwrap_or_default();
                Some(format!("{code} {field}").trim_end().to_owned())
            })
            .unwrap_or_default()
    };
    let first = json!({"task_id": "t-1", "to": "b"});
    // No grant yet: not listed, and a call is the caller not being a leader with a grant.
    assert!(!listed(&mut a));
    assert_eq!(code(&transfer(&mut a, first.clone())), "team.not_leader");
    let later = now_ms() + 3_600_000;
    // A grant that gives but does not move on: not listed, refused.
    server
        .change_team(
            &grant(2, &[GrantAction::Create, GrantAction::Give], later),
            |_| true,
        )
        .unwrap();
    assert!(!listed(&mut a));
    assert_eq!(code(&transfer(&mut a, first.clone())), "team.not_leader");
    server
        .change_team(
            &grant(3, &[GrantAction::Give, GrantAction::MoveOnQuota], later),
            |_| true,
        )
        .unwrap();
    assert!(listed(&mut a), "the leader the grant names");
    assert!(!listed(&mut b), "not another agent of the project");
    let done = transfer(&mut a, first.clone());
    assert_eq!(
        agora_mesh::mcp::tool_result_value(&done["result"]),
        Some(json!({"moved": true})),
        "{done}"
    );
    // A repeat names the first answer's claim revision (a number or its digits) and transfer id.
    let id = "0102030405060708090a0b0c0d0e0f10";
    transfer(
        &mut a,
        json!({"task_id": "t-1", "to": "b", "claim_revision": "7", "transfer_id": id}),
    );
    transfer(
        &mut a,
        json!({"task_id": "t-1", "to": "b", "claim_revision": 8}),
    );
    let mut id_bytes = [0u8; 16];
    for (i, b) in id_bytes.iter_mut().enumerate() {
        *b = i as u8 + 1;
    }
    assert_eq!(
        transfers.0.lock().unwrap().as_slice(),
        &[
            ("p".into(), "t-1".into(), "b".into(), "a".into(), None, None),
            (
                "p".into(),
                "t-1".into(),
                "b".into(),
                "a".into(),
                Some(7),
                Some(id_bytes)
            ),
            (
                "p".into(),
                "t-1".into(),
                "b".into(),
                "a".into(),
                Some(8),
                None
            ),
        ]
    );
    // Words that are not a task, an agent of this machine, a claim revision or a transfer id: nothing is asked.
    for (args, field) in [
        (json!({"to": "b"}), "task_id"),
        (json!({"task_id": "t-1"}), "to"),
        (json!({"task_id": "t-1", "to": "m/b"}), "to"),
        (
            json!({"task_id": "t-1", "to": "b", "claim_revision": 0}),
            "claim_revision",
        ),
        (
            json!({"task_id": "t-1", "to": "b", "claim_revision": "x"}),
            "claim_revision",
        ),
        (
            json!({"task_id": "t-1", "to": "b", "transfer_id": "00".repeat(16)}),
            "transfer_id",
        ),
        (
            json!({"task_id": "t-1", "to": "b", "transfer_id": "0A".repeat(16)}),
            "transfer_id",
        ),
        (
            json!({"task_id": "t-1", "to": "b", "transfer_id": "0a"}),
            "transfer_id",
        ),
    ] {
        assert_eq!(
            code(&transfer(&mut a, args.clone())),
            format!("protocol.invalid_message {field}"),
            "{args}"
        );
    }
    // Another agent, and the leader under another run: nothing is asked.
    assert_eq!(code(&transfer(&mut b, first.clone())), "team.not_leader");
    moved.0.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(code(&transfer(&mut a, first.clone())), "team.not_leader");
    moved.0.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(transfers.0.lock().unwrap().len(), 3);
    // An expired grant: not listed, refused as expired.
    server
        .change_team(&grant(4, &[GrantAction::MoveOnQuota], 1), |_| true)
        .unwrap();
    assert!(!listed(&mut a));
    assert_eq!(code(&transfer(&mut a, first.clone())), "team.grant_expired");
    assert_eq!(transfers.0.lock().unwrap().len(), 3);
    drop((a, b, server));
    let _ = std::fs::remove_dir_all(dir);

    // Who carries out gives but not transfers answers the capability missing.
    let dir = std::env::temp_dir().join(format!("team-transfer-old-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    server.open_local_boards(&dir, "n", &std::collections::BTreeSet::new());
    server.set_team_writer(true);
    server.set_agent_identities(Arc::new(Ledger([("a", [1; 16])].into_iter().collect())));
    server.set_take_next_gate(Arc::new(Runs(std::sync::atomic::AtomicBool::new(false))));
    server.set_leader_gives(Arc::new(Gives(Mutex::new(Vec::new()), None)));
    let mut a = Client::new(&server.register(agent("a", "p")).unwrap());
    server
        .change_team(&role(0, "a", 1, 0xa1, Role::Leader), |_| true)
        .unwrap();
    server
        .change_team(&grant(2, &[GrantAction::MoveOnQuota], later), |_| true)
        .unwrap();
    assert_eq!(
        code(&transfer(&mut a, first)),
        "protocol.capability_missing"
    );
    drop((a, server));
    let _ = std::fs::remove_dir_all(dir);
}

/// ADR-0167 Amendment A: the machine's `mesh.wake_terminal = leader` wakes a terminal agent only for its project's leader's items. The
/// leader is the one this node's board binds to a run; of an agent's unread items addressed to it, only the leader's count, and an
/// agent of a project with no team has no leader.
#[test]
fn the_leader_view_counts_only_the_bound_leaders_items_addressed_to_the_agent() {
    use crate::mesh_server::team_writer::{TeamCommand, TeamRequest};
    use agora_core::team::Role;
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("team-wake-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    server.open_local_boards(&dir, "n", &std::collections::BTreeSet::new());
    server.set_team_writer(true);
    server.set_agent_identities(Arc::new(Ledger(
        [("a", [1; 16]), ("b", [2; 16]), ("c", [3; 16])]
            .into_iter()
            .collect(),
    )));
    server.set_take_next_gate(Arc::new(Runs(std::sync::atomic::AtomicBool::new(false))));
    let mut a = Client::new(&server.register(agent("a", "p")).unwrap());
    let _b = Client::new(&server.register(agent("b", "p")).unwrap());
    let mut c = Client::new(&server.register(agent("c", "p")).unwrap());
    let _q = Client::new(&server.register(agent("q", "elsewhere")).unwrap());
    let b = AgentId::new("b");
    // No team yet: no leader.
    assert_eq!(server.leaders_of(std::slice::from_ref(&b)), vec![None]);
    let who = |name: &str, first: u8| agora_core::team::AgentIdentity {
        node: agora_core::NodeId::new("n"),
        agent: AgentId::new(name),
        first_run: agora_core::RunId::new([first; 16]),
    };
    server
        .change_team(
            &TeamRequest {
                project: "p".into(),
                expected: 0,
                identity: who("a", 1),
                command: TeamCommand::SetRole {
                    role: Some(Role::Leader),
                    run: Some(agora_mesh::broker::team::ProvenRun {
                        identity: who("a", 1),
                        run: agora_core::RunId::new([0xa1; 16]),
                    }),
                },
            },
            |_| true,
        )
        .unwrap();
    let leaders = server.leaders_of(&[b.clone(), AgentId::new("q")]);
    assert_eq!(
        leaders,
        vec![Some(("n".to_string(), "a".to_string())), None]
    );
    let send = |c: &mut Client, to: &str, body: &str| {
        let v = c.rpc(
            "tools/call",
            json!({"name": "send_message", "arguments": {"to": to, "body": body}}),
        );
        assert_eq!(v["result"]["isError"], false, "{v}");
    };
    send(&mut c, "b", "from a developer");
    send(&mut a, "b", "from the leader");
    send(&mut a, "b", "again");
    let leader = leaders[0].clone().unwrap();
    let (count, newest, _) = server.unread_from_leader(&b, &leader);
    assert_eq!(count, 2);
    let all = server.unread_of(std::slice::from_ref(&b));
    let u = all[0].1.clone().unwrap();
    assert_eq!((u.direct, u.direct_newest), (3, newest));
    assert_eq!(
        server
            .unread_from_leader(&b, &("n".to_string(), "c".to_string()))
            .0,
        1
    );
    assert_eq!(
        server
            .unread_from_leader(&b, &("other".to_string(), "a".to_string()))
            .0,
        0,
        "another node's agent of the same name"
    );
    // ADR-0167 Amendment D: what each hook of `b` counts under `leader`: a line in a running turn every direct item, a stop (and so a
    // stand) the leader's alone; a host's event, and `mesh.peer_mail = off`, the leader's alone too.
    use crate::hook_mail::Role::{Context, Stop};
    use crate::mesh_notice::WakeTerminal;
    let notices = server.notices();
    notices.set_standby(true, None);
    let count = |wake, peer_mail, role, host| {
        notices.set_wake_terminal(wake);
        notices.set_peer_mail(peer_mail);
        let facts = crate::supervisor::HookMailFacts {
            role,
            host,
            run: Some([0xb1; 16]),
            started_by_agent: true,
            last_input: None,
        };
        let now = Instant::now();
        let ask = crate::mesh_server::MailAsk {
            event: "PostToolUse",
            session_start: None,
            stop_hook_active: false,
            call: Default::default(),
            arrived: now,
            within: crate::hook_mail::ANSWER_WITHIN,
        };
        let seen = crate::daemon::mail_seen(&server, &b, &facts, &ask, now);
        (seen.covered, seen.direct)
    };
    let leader = WakeTerminal::Leader;
    assert_eq!(count(leader, true, Context, false), (true, 3), "a peer too");
    assert_eq!(count(leader, true, Stop, false), (true, 2));
    assert_eq!(count(leader, true, Context, true), (true, 2), "a host");
    assert_eq!(count(leader, false, Context, false), (true, 2));
    assert_eq!(count(WakeTerminal::Any, false, Context, false), (true, 3));
    assert_eq!(count(WakeTerminal::Any, false, Stop, false), (true, 3));
    assert_eq!(count(WakeTerminal::Off, true, Context, false), (false, 0));
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}

/// t-6321 (ADR-0175 decision 6): a running agent of a kind given no mesh tools, with nothing connected to its socket for 2 minutes,
/// says `reach = none` (`no_mesh_tool`); a kind with the tools, or one whose client connects, never does, and a connection clears it.
#[test]
fn a_run_no_mail_can_reach_is_said_to_have_none() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("no-route-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    let plain = server.register(agent("plain", "p")).unwrap();
    let _tooled = server.register(agent("tooled", "p")).unwrap();
    let (p, t) = (AgentId::new("plain"), AgentId::new("tooled"));
    let runs = [(p.clone(), false), (t.clone(), true)];
    let t0 = Instant::now();
    let reach = |a: &AgentId| {
        let mesh = server.mesh();
        let m = mesh.lock().unwrap();
        (m.reach(a), m.reach_reason(a))
    };
    server.look_for_no_route(&runs, t0);
    server.look_for_no_route(&runs, t0 + Duration::from_secs(119));
    assert_eq!(reach(&p).0, "unread", "not before 2 minutes");
    server.look_for_no_route(&runs, t0 + Duration::from_secs(121));
    assert_eq!(reach(&p), ("none", Some("no_mesh_tool")));
    assert_eq!(reach(&t), ("unread", None), "a kind with the tools");
    // Something connects to its socket (a person runs an agent in that shell): it can read its mail now.
    let _c = Client::new(&plain);
    server.look_for_no_route(&runs, t0 + Duration::from_secs(200));
    assert_eq!(reach(&p), ("unread", None));
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}

/// t-6322 (ADR-0167 Amendment B, step 6): on a real node under `mesh.wake_resume = leader`, with the project's leader bound to a run,
/// an agent whose run ended by itself is resumed by its leader's message (the node's own resume, audited `resumed`), while another
/// agent of the project that ended the same way is not resumed by a developer's message: its sender is told it is gone (`ended`).
#[test]
fn a_bound_leaders_message_resumes_an_ended_agent_and_a_developers_does_not() {
    use crate::control::Client;
    use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("agora-leader-resume-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (manifests, folder) = (dir.join("manifests"), dir.join("repo"));
    for d in [&manifests, &folder, &dir.join("data")] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(dir.join("data/policy"), "mesh.wake_resume = leader\n").unwrap();
    std::fs::write(
        folder.join(crate::directory::METADATA),
        r#"{"project_id":"06ab78a2-d589-4494-8a79-4d505677ef3d"}"#,
    )
    .unwrap();
    // Let both short runs exit normally once the node has registered them. Their next run
    // sees the same file and can end immediately. The leader stays up throughout.
    let finish = dir.join("finish");
    for kind in ["once", "stay"] {
        let script = dir.join(format!("{kind}-script.toml"));
        let gate = if kind == "once" {
            format!("wait_file = {:?}\n", finish.to_string_lossy())
        } else {
            "delay_ms = 120000\n".to_owned()
        };
        std::fs::write(&script, format!("[[frame]]\ntext = \"{kind}\"\n{gate}")).unwrap();
        std::fs::write(
            manifests.join(format!("{kind}.toml")),
            format!(
                "kind = \"{kind}\"\ndisplay_name = \"O\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [{:?}, \"--script\", {:?}]\n[mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{{socket}}\"\n",
                crate::supervisor::fake_agent_bin::path(),
                script.to_string_lossy(),
            ),
        )
        .unwrap();
    }
    let cfg = crate::daemon::NodeConfig {
        resume_all: false,
        node_id: "leader-node".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: crate::supervisor::fake_agent_bin::guarded_manifests(manifests),
        projects: vec![],
        limits: Default::default(),
    };
    // The grace boundary is covered in mail_resume. Here we check who may resume whom.
    let node = crate::daemon::Node::start_without_mail_grace(&cfg).unwrap();
    node.mesh.set_team_writer(true);
    let launch = |kind: &str| {
        let mut c = Client::connect(&cfg.socket).unwrap();
        let Some(Ok_::DirectoryInfo(info)) = c
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: folder.to_string_lossy().into_owned(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        else {
            panic!("the folder must be usable");
        };
        let Some(Ok_::AgentLaunch(r)) = c
            .call(Cmd::AgentLaunch(v1::AgentLaunch {
                path: info.path,
                project_id: info.project_id,
                kind: kind.into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        else {
            panic!("the agent must start");
        };
        AgentId::new(r.agent_id)
    };
    let lead = launch("stay");
    let (resumed, kept) = (launch("once"), launch("once"));
    let wait = |what: &str, f: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(60);
        while !f() {
            assert!(
                Instant::now() < end,
                "timed out waiting for {what}: {}",
                std::fs::read_to_string(cfg.data_dir.join(crate::mesh_notice::AUDIT_FILE))
                    .unwrap_or_default()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    wait("both registered", &|| {
        node.mesh.is_registered(&resumed) && node.mesh.is_registered(&kept)
    });
    std::fs::write(finish, b"").unwrap();
    wait("both dormant", &|| {
        node.mesh.is_dormant(&resumed) && node.mesh.is_dormant(&kept)
    });
    let project = node
        .mesh
        .mesh()
        .lock()
        .unwrap()
        .dormant_project(&resumed)
        .unwrap();
    // The project's leader: an agent of this machine that runs, bound to its own run; and a developer.
    let dev = AgentId::new("dev-1");
    node.mesh
        .register(AgentInfo {
            id: dev.clone(),
            kind: "fixture".into(),
            node: "leader-node".into(),
            project: project.clone(),
            label: dev.as_str().into(),
            worktree: String::new(),
            state: "idle".into(),
        })
        .unwrap();
    let lead_run = node
        .supervisor
        .lock()
        .unwrap()
        .list()
        .into_iter()
        .find(|v| v.id == lead)
        .and_then(|v| v.run_id)
        .unwrap();
    let who = agora_core::team::AgentIdentity {
        node: agora_core::NodeId::new("leader-node"),
        agent: lead.clone(),
        first_run: agora_core::RunId::new(node.ledger.first_run(lead.as_str()).unwrap()),
    };
    node.mesh
        .change_team(
            &TeamRequest {
                project: project.clone(),
                expected: 0,
                identity: who.clone(),
                command: TeamCommand::SetRole {
                    role: Some(agora_core::team::Role::Leader),
                    run: Some(agora_mesh::broker::team::ProvenRun {
                        identity: who,
                        run: agora_core::RunId::new(lead_run),
                    }),
                },
            },
            |_| true,
        )
        .unwrap();
    assert_eq!(
        node.mesh.leader_of_dormant(&resumed),
        Some(("leader-node".to_string(), lead.as_str().to_string()))
    );
    {
        let broker = node.mesh.mesh();
        let mut m = broker.lock().unwrap();
        m.send_message(&lead, resumed.as_str(), "come back", &[], None, now_ms())
            .unwrap();
        m.send_message(&dev, kept.as_str(), "are you there", &[], None, now_ms())
            .unwrap();
    }
    let audit = || {
        std::fs::read_to_string(cfg.data_dir.join(crate::mesh_notice::AUDIT_FILE))
            .unwrap_or_default()
    };
    wait("the leader's message resumes it", &|| {
        audit().contains(&format!("mesh_resume {} count=1 resumed", resumed.as_str()))
    });
    wait("the developer is told it is gone", &|| {
        node.mesh
            .mesh()
            .lock()
            .unwrap()
            .inbox(&dev, None, 50)
            .unwrap()
            .iter()
            .any(|m| {
                m.kind == "delivery_waiting"
                    && m.body == "notice=gone count=1 route=resume reason=ended"
            })
    });
    assert!(
        !audit().contains(&format!("mesh_resume {} count=1 resumed", kept.as_str())),
        "{}",
        audit()
    );
    assert!(node.mesh.is_dormant(&kept), "still dormant, not resumed");
    drop(node);
    let _ = std::fs::remove_dir_all(dir);
}

/// t-15390: a node with the default policy whose agents are fake terminals with an input box; the notices' times are short.
struct Fresh {
    dir: PathBuf,
    folder: PathBuf,
    cfg: crate::daemon::NodeConfig,
    node: crate::daemon::Node,
}

impl Fresh {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("agora-begins-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (manifests, folder) = (dir.join("manifests"), dir.join("repo"));
        for d in [&manifests, &folder, &dir.join("data")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(
            folder.join(crate::directory::METADATA),
            r#"{"project_id":"06ab78a2-d589-4494-8a79-4d505677ef3e"}"#,
        )
        .unwrap();
        let rule = |table: &str, regex: &str| {
            format!("[[{table}]]\nid = \"{table}\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '{regex}'\nall = [{{ contains = \"BOOT-FOOTER\" }}]\n")
        };
        std::fs::write(
        manifests.join("fresh.toml"),
        format!(
            "kind = \"fresh\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 1\ninput_box = '^>[^\\S\\n]*((?s:.*))$'\n{}{}{}[process]\nlaunch = [{:?}, \"--late-dialog\", \"box\", {:?}]\n[mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{{socket}}\"\n",
            rule("rules", "^>"),
            rule("ready", "^>[^\\S\\n]*$"),
            rule("typed", "^>[^\\S\\n]+\\S"),
            crate::supervisor::fake_agent_bin::path(),
            dir.join("keys").to_string_lossy(),
        ),
    )
    .unwrap();
        let cfg = crate::daemon::NodeConfig {
            resume_all: false,
            node_id: "leader-node".into(),
            socket: dir.join("c.sock"),
            data_dir: dir.join("data"),
            worktree_root: dir.join("wt"),
            manifests_dir: crate::supervisor::fake_agent_bin::guarded_manifests(manifests),
            projects: vec![],
            limits: Default::default(),
        };
        let node = crate::daemon::Node::start(&cfg).unwrap();
        node.mesh.notices().set_timing(crate::mesh_notice::Timing {
            grace: Duration::from_secs(1),
            repeat: Duration::from_secs(300),
            retry: Duration::from_secs(1),
            quiet: Duration::from_secs(2),
        });
        Self {
            dir,
            folder,
            cfg,
            node,
        }
    }

    /// An agent a person opened and gave nothing to do, past its startup window.
    fn launch(&self) -> AgentId {
        use crate::control::Client;
        use agora_protocol::v1::{
            self, command_ok::Result as Ok_, command_request::Command as Cmd,
        };
        let id = {
            let mut c = Client::connect(&self.cfg.socket).unwrap();
            let Some(Ok_::DirectoryInfo(info)) = c
                .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                    path: self.folder.to_string_lossy().into_owned(),
                    ..Default::default()
                }))
                .unwrap()
                .unwrap()
                .result
            else {
                panic!("the folder must be usable");
            };
            let Some(Ok_::AgentLaunch(r)) = c
                .call(Cmd::AgentLaunch(v1::AgentLaunch {
                    path: info.path,
                    project_id: info.project_id,
                    kind: "fresh".into(),
                    ..Default::default()
                }))
                .unwrap()
                .unwrap()
                .result
            else {
                panic!("the agent must start");
            };
            AgentId::new(r.agent_id)
        };
        self.wait("its box", &|| {
            self.screen(&id).contains("BOOT-FOOTER") && self.node.mesh.is_registered(&id)
        });
        self.node.supervisor.lock().unwrap().startup_passed(&id);
        id
    }

    fn screen(&self, id: &AgentId) -> String {
        self.node
            .supervisor
            .lock()
            .unwrap()
            .terminal(id)
            .map(|t| t.snapshot().lines.join("\n"))
            .unwrap_or_default()
    }

    fn audit(&self) -> String {
        std::fs::read_to_string(self.cfg.data_dir.join(crate::mesh_notice::AUDIT_FILE))
            .unwrap_or_default()
    }

    fn wait(&self, what: &str, f: &dyn Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(40);
        while !f() {
            assert!(
                Instant::now() < end,
                "timed out waiting for {what}: {}",
                self.audit()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// t-15390 (ADR-0180 Amendment A): on a real node with the default policy, agents a person just opened and gave nothing to do. The
/// direct message of the project's bound leader begins one of them. A developer's message, the leader's post to the channel, and the
/// leader's message to a box with a person's half-typed text begin none, and that text stays as it was.
#[test]
fn the_bound_leaders_message_begins_a_fresh_agent_and_nobody_elses_does() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let env = Fresh::new("own");
    env.node.mesh.set_team_writer(true);
    let (lead, begun, asked, posted, half) = (
        env.launch(),
        env.launch(),
        env.launch(),
        env.launch(),
        env.launch(),
    );
    env.node
        .supervisor
        .lock()
        .unwrap()
        .terminal(&half)
        .unwrap()
        .send_input(b"half a thought".to_vec())
        .unwrap();
    env.wait("the half-typed text", &|| {
        env.screen(&half).contains("> half a thought")
    });
    let project = env
        .node
        .mesh
        .mesh()
        .lock()
        .unwrap()
        .agent_info(&begun)
        .unwrap()
        .project
        .clone();
    let lead_run = env
        .node
        .supervisor
        .lock()
        .unwrap()
        .list()
        .into_iter()
        .find(|v| v.id == lead)
        .and_then(|v| v.run_id)
        .unwrap();
    let who = agora_core::team::AgentIdentity {
        node: agora_core::NodeId::new("leader-node"),
        agent: lead.clone(),
        first_run: agora_core::RunId::new(env.node.ledger.first_run(lead.as_str()).unwrap()),
    };
    env.node
        .mesh
        .change_team(
            &TeamRequest {
                project,
                expected: 0,
                identity: who.clone(),
                command: TeamCommand::SetRole {
                    role: Some(agora_core::team::Role::Leader),
                    run: Some(agora_mesh::broker::team::ProvenRun {
                        identity: who,
                        run: agora_core::RunId::new(lead_run),
                    }),
                },
            },
            |_| true,
        )
        .unwrap();
    let send = |from: &AgentId, to: &str| {
        env.node
            .mesh
            .mesh()
            .lock()
            .unwrap()
            .send_message(from, to, "begin with the tests", &[], None, now_ms())
            .unwrap()
    };
    // The post and the other agent's message first, so their time is over by when the leader's message has begun its agent.
    send(&lead, "#project");
    send(&posted, asked.as_str());
    send(&lead, half.as_str());
    std::thread::sleep(Duration::from_secs(4));
    assert!(!env.audit().contains(" typed"), "{}", env.audit());
    send(&lead, begun.as_str());
    env.wait("the leader's message begins it", &|| {
        env.screen(&begun).contains("SUBMITTED: [Agora]")
    });
    std::thread::sleep(Duration::from_secs(4));
    for id in [&asked, &posted, &half] {
        let s = env.screen(id);
        assert!(
            !s.contains("[Agora]") && !s.contains("SUBMITTED:"),
            "{}: {s}",
            id.as_str()
        );
    }
    assert!(
        env.screen(&half).contains("> half a thought"),
        "{}",
        env.screen(&half)
    );
    assert_eq!(env.audit().matches(" typed").count(), 1, "{}", env.audit());
    let dir = env.dir.clone();
    drop(env);
    let _ = std::fs::remove_dir_all(dir);
}

/// A hub that says who leads only from the second ask on, and then late: the first one finds no link.
struct LateHub(std::sync::atomic::AtomicUsize);

impl RemoteLink for LateHub {
    fn post(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &[String],
        done: Box<dyn FnOnce(Result<(), String>) + Send>,
    ) {
        done(Ok(()));
    }

    fn board(
        &self,
        _: &str,
        _: &str,
        tool: &str,
        _: &str,
        done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
    ) {
        if tool != "team_status" || self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            return done(Err(BoardError::Link("node.offline")));
        }
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            let answer = json!({"leader": {"node": "hubnode", "agent": "lead", "bound": true}});
            done(Ok(BoardReply {
                shared: true,
                result_json: agora_mesh::mcp::ok_tool_result(&answer).to_string(),
            }));
        });
    }
}

/// t-15390: on a machine without a board of its own the leader is learnt from the hub, whose first answer may be missing or late. The
/// leader's one message still begins a fresh agent once it is known, with no second message.
#[test]
fn a_leader_learnt_late_from_the_hub_still_begins_a_fresh_agent() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let env = Fresh::new("hub");
    env.node
        .mesh
        .set_remote(Arc::new(LateHub(std::sync::atomic::AtomicUsize::new(0))));
    let id = env.launch();
    env.node
        .mesh
        .mesh()
        .lock()
        .unwrap()
        .deliver_remote(
            "hubnode",
            "lead",
            &id,
            "begin with the tests",
            &[],
            now_ms(),
        )
        .unwrap();
    env.wait("the leader's one message begins it", &|| {
        env.screen(&id).contains("SUBMITTED: [Agora]")
    });
    let dir = env.dir.clone();
    drop(env);
    let _ = std::fs::remove_dir_all(dir);
}

/// t-15390: a leader the hub named stays known while the link is away, and "no leader" is not said while the first ask is on its way.
#[test]
fn a_known_leader_outlives_a_hub_that_does_not_answer() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("team-leader-kept-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    let hub = TeamHub::new(true);
    server.set_remote(hub.clone());
    let _a = server.register(agent("a", "p")).unwrap();
    let a = [AgentId::new("a")];
    let leader = Some(("hubnode".to_string(), "lead".to_string()));
    server.leaders_of(&a);
    assert!(!server.leader_just_asked(&a[0]), "answered");
    // Its answer is a minute old, and now the link is away.
    server.set_remote(Arc::new(LateHub(std::sync::atomic::AtomicUsize::new(0))));
    server
        .hub_leaders
        .lock()
        .unwrap()
        .get_mut("p")
        .unwrap()
        .asked -= HUB_LEADER_FOR;
    assert_eq!(server.leaders_of(&a), std::slice::from_ref(&leader));
    assert_eq!(server.leaders_of(&a), [leader], "no answer is not a none");
    // The first ask of another project, unanswered.
    hub.silent.store(true, std::sync::atomic::Ordering::SeqCst);
    server.set_remote(hub);
    let _b = server.register(agent("b", "q")).unwrap();
    let b = [AgentId::new("b")];
    assert_eq!(server.leaders_of(&b), [None]);
    assert!(server.leader_just_asked(&b[0]));
    server
        .hub_leaders
        .lock()
        .unwrap()
        .get_mut("q")
        .unwrap()
        .asked -= HUB_LEADER_AGAIN;
    assert_eq!(server.leaders_of(&b), [None]);
    assert!(!server.leader_just_asked(&b[0]), "asked twice in vain");
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}
