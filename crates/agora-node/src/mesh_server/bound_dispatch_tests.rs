//! ADR-0095 Amendment A (t-2315): a dispatch bound to a node-local board's writer claims on this node's own writable board and nowhere
//! else.
use super::*;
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

    fn tool(&mut self, name: &str, args: Value) -> Value {
        let v = self.rpc("tools/call", json!({"name": name, "arguments": args}));
        agora_mesh::mcp::tool_result_value(&v["result"]).unwrap_or_else(|| panic!("{v}"))
    }

    fn status(&mut self, task: &str) -> (String, String) {
        let list = self.tool("task_list", json!({}));
        let t = list
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["task_id"] == task)
            .unwrap_or_else(|| panic!("{list}"));
        (
            t["status"].as_str().unwrap_or("").to_owned(),
            t["owner"].as_str().unwrap_or("").to_owned(),
        )
    }
}

struct Run;
impl TakeNextGate for Run {
    fn run(&self, _: &AgentId) -> Result<[u8; 16], &'static str> {
        Ok([7; 16])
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

fn unavailable(r: Result<DispatchClaim, agora_protocol::Error>, project: &str) {
    let Err(e) = r else { panic!("claimed") };
    assert_eq!(e.code, agora_protocol::ErrorCode::BoardUnavailable, "{e:?}");
    assert_eq!(
        e.params.get("project_id"),
        Some(&agora_protocol::ParamValue::from(project)),
        "{e:?}"
    );
}

/// On its own writable board a bound dispatch claims as a local dispatch does; another writer's card, a project whose board this node
/// does not keep (its broker's only), and a board a promotion froze are refused, and their cards stay open.
#[test]
fn a_bound_dispatch_claims_only_on_its_own_writable_local_board() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("lb-bound-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    server.open_local_boards(&dir, "n", &["p".into()].into());
    server.set_take_next_gate(Arc::new(Run));
    let a = AgentId::new("a");
    let mut client = Client::new(&server.register(agent("a", "p")).unwrap());
    let create = |client: &mut Client, title: &str| {
        client.tool("task_create", json!({ "title": title }))["task_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let (first, second) = (create(&mut client, "one"), create(&mut client, "two"));

    // Another machine's card with this ID: not this board's.
    unavailable(server.dispatch_claim_bound("p", &a, &first, "m"), "p");
    assert_eq!(client.status(&first).0, "open");

    // Its own writable board: claimed for the agent, with the prompt that gives it.
    let claim = server.dispatch_claim_bound("p", &a, &first, "n").unwrap();
    assert!(!claim.shared);
    assert!(claim.prompt.contains(&first), "{}", claim.prompt);
    assert!(claim.anchor.is_some());
    assert_eq!(
        client.status(&first),
        ("claimed".to_owned(), "a".to_owned())
    );

    // A project this node keeps no durable board of: its broker's card is not a local board's card.
    let b = AgentId::new("b");
    let mut other = Client::new(&server.register(agent("b", "q")).unwrap());
    let loose = create(&mut other, "loose");
    unavailable(server.dispatch_claim_bound("q", &b, &loose, "n"), "q");
    assert_eq!(other.status(&loose).0, "open");

    // Frozen by a promotion to the hub: refused, and the card stays as it was.
    server.set_remote_allowed(true);
    server
        .prepare_local_promotion(
            &agora_protocol::v1::BoardJoinV2 {
                project_id: "p".into(),
                transfer_id: vec![1; 16],
            },
            [9; 32],
            |_: &mut String, _: usize| {},
        )
        .unwrap();
    unavailable(server.dispatch_claim_bound("p", &a, &second, "n"), "p");
    assert_eq!(client.status(&second).0, "open");
    drop((client, other, server));
    let _ = std::fs::remove_dir_all(dir);
}
