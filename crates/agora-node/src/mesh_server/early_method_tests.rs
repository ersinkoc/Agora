//! t-16052: during its agent's start, a connection's request for a method nobody answers is told so at once (opencode 2.x asks
//! `server/discover` before `initialize` and waits for the answer, so its start took the whole [`super::START_CALL_WAIT`]); every call
//! the conversation or the node answers still waits, and a process outside the agent still gets nothing.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use std::io::{BufRead, BufReader};

/// The start: [`Door::Handshake`] (or the door given) until `there`, then the agent's own process.
struct Starting(Arc<AtomicBool>, Door);

impl StateReports for Starting {
    fn report(
        &self,
        _: &AgentId,
        _: Option<u32>,
        _: &str,
        _: &str,
        _: u64,
        _: Option<&str>,
    ) -> Result<(), &'static str> {
        Err("disabled")
    }
    fn door(&self, _: &AgentId, _: Option<u32>) -> Door {
        if self.0.load(Ordering::Acquire) {
            Door::Judged(true)
        } else {
            self.1
        }
    }
}

struct Client {
    w: LocalStream,
    r: BufReader<LocalStream>,
}

impl Client {
    fn new(sock: &Path) -> Self {
        let w = agora_platform::local_connect(sock).unwrap();
        let r = w.try_clone().unwrap();
        Self {
            w,
            r: BufReader::new(r),
        }
    }

    fn send(&mut self, line: Value) {
        send_line(&mut self.w, &line.to_string()).unwrap();
    }

    /// The next line within `wait`, or `None`.
    fn next(&mut self, wait: Duration) -> Option<Value> {
        self.r.get_ref().set_read_timeout(Some(wait)).unwrap();
        let mut line = String::new();
        match self.r.read_line(&mut line) {
            Ok(n) if n > 0 => Some(serde_json::from_str(&line).unwrap()),
            _ => None,
        }
    }
}

fn request(id: u64, method: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": {}})
}

fn server(name: &str, door: Door) -> (PathBuf, MeshServer, Arc<AtomicBool>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("early-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    let there = Arc::new(AtomicBool::new(false));
    server.set_state_reports(Arc::new(Starting(Arc::clone(&there), door)));
    let sock = server
        .register(AgentInfo {
            id: AgentId::new("a"),
            node: "n".into(),
            project: "p".into(),
            kind: "fixture".into(),
            label: "a".into(),
            worktree: String::new(),
            state: "idle".into(),
        })
        .unwrap();
    (dir, server, there, sock)
}

#[test]
fn a_method_nobody_answers_is_told_so_at_once_during_a_start() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let (dir, server, there, sock) = server("hs", Door::Handshake);
    let mut c = Client::new(&sock);
    let soon = Duration::from_secs(3);
    // opencode 2.x's first line.
    c.send(request(1, "server/discover"));
    let found = c.next(soon).expect("answered during the start");
    assert_eq!(found["id"], 1, "{found}");
    assert_eq!(found["error"]["code"], -32601, "{found}");
    // An unknown notification gets nothing; the handshake goes on.
    c.send(json!({"jsonrpc": "2.0", "method": "notifications/unknown"}));
    c.send(request(2, "initialize"));
    let init = c.next(soon).expect("initialize answered");
    assert_eq!(init["id"], 2, "the notification was not answered: {init}");
    assert!(init["result"]["protocolVersion"].is_string(), "{init}");
    c.send(request(3, "ping"));
    assert_eq!(c.next(soon).unwrap()["id"], 3);
    // A call the conversation answers waits for the agent; so does one the node answers.
    c.send(json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "inbox", "arguments": {}}}));
    assert!(
        c.next(Duration::from_millis(600)).is_none(),
        "tools/call waits for the start"
    );
    there.store(true, Ordering::Release);
    let call = c
        .next(Duration::from_secs(10))
        .expect("answered once the agent is there");
    assert_eq!(call["id"], 4, "{call}");
    assert!(call.get("result").is_some(), "{call}");
    drop((c, server));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_node_method_still_waits_for_the_start() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let (dir, server, _there, sock) = server("node", Door::Handshake);
    let mut c = Client::new(&sock);
    c.send(request(1, "initialize"));
    assert_eq!(c.next(Duration::from_secs(3)).unwrap()["id"], 1);
    c.send(request(2, OPEN_URL_METHOD));
    assert!(
        c.next(Duration::from_millis(600)).is_none(),
        "a node method is not told method not found during a start"
    );
    drop((c, server));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_process_outside_the_agent_still_gets_nothing_during_a_start() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    // What the node's door says to a process that is not the starting adapter or below it.
    let (dir, server, _there, sock) = server("out", Door::Wait);
    let mut c = Client::new(&sock);
    c.send(request(1, "server/discover"));
    assert!(
        c.next(Duration::from_millis(800)).is_none(),
        "nothing for a stranger"
    );
    drop((c, server));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn every_node_method_lies_under_its_prefix() {
    for method in [
        SHARED_LAUNCH_METHOD,
        SHARED_LAUNCH_STARTED,
        SHARED_LAUNCH_ENDED,
        SHARED_LAUNCH_CLOSE,
        REPORT_STATE_METHOD,
        REPORT_QUOTA_METHOD,
        REQUEST_PERMISSION_METHOD,
        OPEN_URL_METHOD,
        REPORT_NOTIFY_ACK_METHOD,
    ] {
        assert!(method.starts_with(NODE_METHOD_PREFIX), "{method}");
        assert!(!agora_mesh::mcp::knows_method(method), "{method}");
    }
}
