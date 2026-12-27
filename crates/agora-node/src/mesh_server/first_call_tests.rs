//! t-15731: an agent's first board call can reach the hub before the news of its start does. The hub's board refuses it as unknown; the
//! node, which runs that agent, asks again for a moment. The endpoint, the MCP conversation and the hub's board here are the real ones;
//! only the link between them is the test's, which holds the start back until it has refused as often as the case says.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;

const RUN: [u8; 16] = [7; 16];

fn info(id: &str) -> AgentInfo {
    AgentInfo {
        id: AgentId::new(id),
        kind: "fixture".into(),
        node: "n".into(),
        project: "p".into(),
        label: id.into(),
        worktree: String::new(),
        state: "working".into(),
    }
}

/// The run the supervisor names, or what it says instead.
struct Runs(Mutex<Result<[u8; 16], &'static str>>);

impl TakeNextGate for Runs {
    fn run(&self, _: &AgentId) -> Result<[u8; 16], &'static str> {
        *self.0.lock().unwrap()
    }
}

type AtRefusal = Box<dyn Fn(usize) + Send + Sync>;

/// The hub: its board learns of the agent's start once it has refused `held` calls.
struct Hub {
    board: Mutex<Mesh>,
    held: usize,
    calls: Mutex<Vec<bool>>,
    refused: Mutex<Option<AtRefusal>>,
}

impl RemoteLink for Hub {
    fn post(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &[String],
        done: Box<dyn FnOnce(Result<(), String>) + Send>,
    ) {
        done(Err("unused".into()));
    }

    fn board(
        &self,
        from: &str,
        _: &str,
        tool: &str,
        args: &str,
        done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
    ) {
        let mut board = self.board.lock().unwrap();
        let caller = format!("n/{from}");
        let mut calls = self.calls.lock().unwrap();
        if calls.len() == self.held {
            board.register(info(&caller));
        }
        let mut conn = McpConnection::new(AgentId::new(&caller));
        conn.handle(
            r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}"#,
            &mut board,
            1,
        );
        let line = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":tool,"arguments":serde_json::from_str::<Value>(args).unwrap()}});
        let Outcome::Reply(Message::Response { result, .. }) =
            conn.handle(&line.to_string(), &mut board, 2)
        else {
            panic!("no answer to {line}");
        };
        calls.push(result["isError"] == true);
        if let (true, Some(at)) = (result["isError"] == true, &*self.refused.lock().unwrap()) {
            at(calls.len());
        }
        done(Ok(BoardReply {
            shared: true,
            result_json: result.to_string(),
        }));
    }
}

struct Rig {
    server: Arc<MeshServer>,
    hub: Arc<Hub>,
    runs: Arc<Runs>,
    dir: std::path::PathBuf,
    client: Client,
}

/// Agent `a1` runs here and has just reached its endpoint; the hub's board knows only `n/old`, which has made one task.
fn rig(tag: &str, held: usize) -> Rig {
    let dir = std::env::temp_dir().join(format!("afc-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = Arc::new(MeshServer::new(&dir, Limits::default()).unwrap());
    let runs = Arc::new(Runs(Mutex::new(Ok(RUN))));
    server.set_take_next_gate(runs.clone());
    let mut board = Mesh::new(Limits::default());
    board.register(info("n/old"));
    board
        .task_create(&AgentId::new("n/old"), "Seed", "", &[])
        .unwrap();
    let hub = Arc::new(Hub {
        board: Mutex::new(board),
        held,
        calls: Mutex::default(),
        refused: Mutex::default(),
    });
    server.set_remote(hub.clone());
    let client = Client::new(&server.register(info("a1")).unwrap());
    Rig {
        server,
        hub,
        runs,
        dir,
        client,
    }
}

impl Rig {
    /// The calls the hub got, `true` for a refused one.
    fn calls(&self) -> Vec<bool> {
        self.hub.calls.lock().unwrap().clone()
    }

    fn at_refusal(&self, at: impl Fn(usize) + Send + Sync + 'static) {
        *self.hub.refused.lock().unwrap() = Some(Box::new(at));
    }

    fn end(self) {
        drop(self.client);
        self.server.unregister(&AgentId::new("a1"));
        drop(self.server);
        std::fs::remove_dir_all(&self.dir).unwrap();
    }
}

#[test]
fn the_first_call_is_answered_once_the_hub_has_heard_of_the_start_and_is_done_once() {
    let mut r = rig("first", 2);
    let made = r.client.tool("task_create", json!({"title": "Mine"}));
    assert!(made["task_id"].is_string(), "{made}");
    assert_eq!(r.calls(), [true, true, false]);
    let tasks = r.client.tool("task_list", json!({}));
    let titles: Vec<_> = tasks
        .as_array()
        .unwrap()
        .iter()
        .map(|t| &t["title"])
        .collect();
    assert_eq!(titles, ["Seed", "Mine"], "made once");
    r.end();
}

/// The wait is short and is for the start only: a hub that never hears of the agent refuses it, and the next call at once.
#[test]
fn a_start_that_never_arrives_is_waited_for_once_and_not_long() {
    let mut r = rig("never", usize::MAX);
    let began = Instant::now();
    let said = r.client.tool("task_list", json!({}));
    assert_eq!(said["error"]["code"], "agent.not_found", "{said}");
    assert_eq!(said["error"]["params"]["agent_id"], "n/a1");
    let took = began.elapsed();
    assert!(took >= START_WAIT && took < START_WAIT * 2, "{took:?}");
    let asked = r.calls().len();
    assert!((3..=10).contains(&asked), "the hub was asked {asked} times");
    r.client.tool("task_list", json!({}));
    assert_eq!(r.calls().len(), asked + 1);
    r.end();
}

/// Known once, then unknown: that is no start that is late.
#[test]
fn an_agent_the_hub_knew_before_is_refused_at_once() {
    let mut r = rig("knew", 0);
    assert!(r.client.tool("task_list", json!({})).is_array());
    r.hub
        .board
        .lock()
        .unwrap()
        .unregister(&AgentId::new("n/a1"), 3);
    let said = r.client.tool("task_list", json!({}));
    assert_eq!(said["error"]["code"], "agent.not_found", "{said}");
    assert_eq!(r.calls(), [false, true]);
    r.end();
}

/// The agent ended, or another run of it took over, while its call was refused: nothing is asked again.
#[test]
fn a_run_that_is_over_is_not_asked_for_again() {
    for (tag, then) in [("ended", Err("unknown_run")), ("other", Ok([8; 16]))] {
        let mut r = rig(tag, 1);
        let runs = r.runs.clone();
        r.at_refusal(move |_| *runs.0.lock().unwrap() = then);
        let said = r.client.tool("task_create", json!({"title": "Mine"}));
        assert_eq!(said["error"]["code"], "agent.not_found", "{tag}: {said}");
        assert_eq!(r.calls(), [true], "{tag}");
        r.end();
    }
}

/// A supervisor busy with a launch says nothing about the run: the wait goes on. An endpoint that closes meanwhile (the supervisor may
/// be what waits for that) ends it.
#[test]
fn a_busy_supervisor_does_not_end_the_wait_and_a_closing_endpoint_does() {
    let mut r = rig("busy", 2);
    let runs = r.runs.clone();
    r.at_refusal(move |n| {
        *runs.0.lock().unwrap() = if n == 1 {
            Err("supervisor_busy")
        } else {
            Ok(RUN)
        };
    });
    assert!(r.client.tool("task_list", json!({})).is_array());
    r.end();

    let r = rig("closing", usize::MAX);
    let (tell, told) = std::sync::mpsc::channel();
    let tell = Mutex::new(tell);
    let runs = r.runs.clone();
    r.at_refusal(move |_| {
        *runs.0.lock().unwrap() = Err("supervisor_busy");
        let _ = tell.lock().unwrap().send(());
    });
    let Rig {
        server,
        dir,
        mut client,
        ..
    } = r;
    let asks = std::thread::spawn(move || {
        client.send("tools/call", json!({"name": "task_list", "arguments": {}}))
    });
    told.recv_timeout(Duration::from_secs(5)).unwrap();
    let began = Instant::now();
    server.unregister(&AgentId::new("a1"));
    let took = began.elapsed();
    assert!(took < START_WAIT / 2, "closing waited {took:?}");
    asks.join().unwrap();
    drop(server);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Only the caller's own name, and only as a refusal, says its start has not arrived.
#[test]
fn another_agent_that_is_unknown_is_no_late_start() {
    let said = |code: &str, id: &str, is_error: bool| Message::Response {
        id: json!(1),
        result: json!({"isError": is_error, "content": [{"type": "text",
            "text": json!({"error": {"code": code, "params": {"agent_id": id}}}).to_string()}]}),
    };
    let own = |m: &Message| caller_unknown(m, &AgentId::new("a1"));
    assert!(own(&said("agent.not_found", "n/a1", true)));
    for other in [
        said("agent.not_found", "n/a11", true),
        said("agent.not_found", "n/old", true),
        said("mesh.recipient_unknown", "n/a1", true),
        said("agent.not_found", "n/a1", false),
    ] {
        assert!(!own(&other), "{other:?}");
    }
}

struct Client(std::io::BufReader<LocalStream>);

impl Client {
    fn new(sock: &std::path::Path) -> Self {
        let stream = agora_platform::local_connect(sock).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        let mut c = Self(std::io::BufReader::new(stream));
        c.rpc("initialize", json!({"protocolVersion": "2025-06-18"}));
        c
    }

    fn send(&mut self, method: &str, params: Value) {
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        writeln!(self.0.get_mut(), "{line}").unwrap();
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.send(method, params);
        let mut line = String::new();
        self.0.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn tool(&mut self, name: &str, args: Value) -> Value {
        let v = self.rpc("tools/call", json!({"name": name, "arguments": args}));
        agora_mesh::mcp::tool_result_value(&v["result"]).unwrap_or_else(|| panic!("{v}"))
    }
}
