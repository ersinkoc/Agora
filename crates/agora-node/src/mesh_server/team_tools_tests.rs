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
