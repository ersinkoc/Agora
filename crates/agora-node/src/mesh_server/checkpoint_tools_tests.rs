//! ADR-0156 slice 3 (t-3205 S3): `task_checkpoint` is listed on a project whose tasks this node's own board writes, and filled by the
//! node for the agent holding the task; a shared project's call is answered as not taken yet.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use std::io::{BufRead, BufReader};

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

    fn listed(&mut self) -> bool {
        let list = self.rpc("tools/list", json!({}));
        list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "task_checkpoint")
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        self.rpc("tools/call", json!({"name": name, "arguments": arguments}))
    }

    /// The tool's answer, or its refusal's code.
    fn tool(&mut self, name: &str, arguments: Value) -> Result<Value, String> {
        let answer = self.call(name, arguments);
        let value = agora_mesh::mcp::tool_result_value(&answer["result"])
            .unwrap_or_else(|| panic!("{answer}"));
        match value.pointer("/error/code").and_then(Value::as_str) {
            Some(code) => Err(code.to_owned()),
            None => Ok(value),
        }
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
fn the_holder_writes_a_checkpoint_on_this_nodes_board_and_a_shared_project_waits_for_its_hub() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("ckpt-tools-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    server.open_local_boards(&dir, "n", &["p".to_owned()].into());
    let mut a = Client::new(&server.register(agent("a", "p")).unwrap());
    let mut b = Client::new(&server.register(agent("b", "p")).unwrap());
    let mut c = Client::new(&server.register(agent("c", "q")).unwrap());
    assert!(a.listed() && b.listed());
    assert!(!c.listed(), "q is not on this node's board");
    assert_eq!(
        c.call("task_checkpoint", json!({"task_id": "t-1", "summary": "x"}))["error"]["code"],
        -32602,
        "not a tool off the board"
    );

    let task = a.tool("task_create", json!({"title": "parser"})).unwrap()["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    a.tool("task_claim", json!({"task_id": task})).unwrap();
    let commit = "cd".repeat(20);
    let args = json!({"task_id": task, "summary": "parser done", "commits": [commit], "branch": "feature/parser"});
    assert_eq!(
        b.tool("task_checkpoint", args.clone()).unwrap_err(),
        "task.not_owner"
    );
    assert_eq!(
        a.tool(
            "task_checkpoint",
            json!({"task_id": task, "summary": "x", "commits": "not a list"})
        )
        .unwrap_err(),
        "protocol.invalid_message"
    );
    let written = a.tool("task_checkpoint", args.clone()).unwrap();
    assert_eq!(written["task_id"], task.as_str());
    assert!(written["claim_revision"].as_u64().is_some_and(|r| r > 0));

    // Shared: the hub's board writes the project's tasks, and it does not take checkpoints yet.
    server.mark_shared_for_test("p");
    assert!(!a.listed());
    assert_eq!(
        a.tool("task_checkpoint", args).unwrap_err(),
        "protocol.capability_missing"
    );
    drop((a, b, c, server));
    let _ = std::fs::remove_dir_all(dir);
}
