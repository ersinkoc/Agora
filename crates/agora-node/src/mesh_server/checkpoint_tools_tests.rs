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

/// t-3205 S8 (red first): on a shared project the hub's board takes the checkpoint once the hub agreed on `task.checkpoint.shared.v1`.
/// The node lists the tool, forwards the call as it was made, stamped with the connection's run, and only while that run is the agent's
/// run now; the hub's answer reaches the agent as the hub wrote it.
#[test]
fn a_shared_projects_checkpoint_goes_to_the_hub_stamped_with_the_run() {
    shared_checkpoint(Came::Running);
}

/// t-15569: a connection that came while its agent was starting speaks for the run that start made: one that waited for its first answer
/// until the agent was there, and one that shook hands during the start.
#[test]
fn a_connection_made_during_a_start_checkpoints_as_the_run_that_start_made() {
    shared_checkpoint(Came::Waited);
    shared_checkpoint(Came::ShookHands);
}

/// When the connection of [`shared_checkpoint`] came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Came {
    Running,
    Kept,
    Waited,
    ShookHands,
}

/// During adoption the supervisor announces the kept run, reopens its endpoint and only later
/// installs the live gate. The fake agent reconnects and reads its inbox in that interval.
#[test]
fn a_kept_agents_early_connection_can_checkpoint_after_the_gate_is_ready() {
    shared_checkpoint(Came::Kept);
}

#[test]
fn startup_stamps_end_with_the_run_or_an_incomplete_startup() {
    let dir = std::env::temp_dir().join(format!("ckpt-boot-{}", std::process::id()));
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    let runs = Arc::clone(&server.take_next);
    let agent = AgentId::new("a");
    let stop = AtomicBool::new(false);
    server.bind_handoff_run(&agent, "p", Some([7; 16]));
    assert_eq!(
        runs.bind_github_reporting_run(&agent, &stop, &mut ConnWait::default()),
        Some([7; 16])
    );
    assert!(runs.github_reporting_run(&agent).is_err());
    server.bind_handoff_run(&agent, "p", None);
    assert_eq!(
        runs.bind_github_reporting_run(&agent, &stop, &mut ConnWait::default()),
        None
    );
    server.bind_handoff_run(&agent, "p", Some([8; 16]));
    drop(server);
    assert_eq!(
        runs.bind_github_reporting_run(&agent, &stop, &mut ConnWait::default()),
        None
    );
    let _ = std::fs::remove_dir_all(dir);
}

fn shared_checkpoint(came: Came) {
    let kept = came == Came::Kept;
    /// The run, and whether its agent is there yet.
    struct Run(Mutex<[u8; 16]>, AtomicBool);
    impl TakeNextGate for Run {
        fn run(&self, _: &AgentId) -> Result<[u8; 16], &'static str> {
            if !self.1.load(Ordering::Acquire) {
                return Err("unknown_run");
            }
            Ok(*self.0.lock().unwrap())
        }
    }
    struct Starting(Arc<Run>, Door);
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
            if self.0 .1.load(Ordering::Acquire) {
                Door::Judged(true)
            } else {
                self.1
            }
        }
    }
    /// Who asked, for which project, with what, from which run.
    type Forwarded = (String, String, Value, [u8; 16]);
    #[derive(Default)]
    struct Hub(Mutex<Vec<Forwarded>>);
    impl RemoteLink for Hub {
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
        fn checkpoint(
            &self,
            from: &str,
            project: &str,
            arguments: &str,
            run: [u8; 16],
            done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
        ) {
            let args: Value = serde_json::from_str(arguments).unwrap();
            let task = args["task_id"].clone();
            self.0
                .lock()
                .unwrap()
                .push((from.to_owned(), project.to_owned(), args, run));
            done(Ok(BoardReply {
                shared: true,
                result_json: agora_mesh::mcp::ok_tool_result(
                    &json!({"task_id": task, "claim_revision": 41}),
                )
                .to_string(),
            }));
        }
    }
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("ckpt-shared-{came:?}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    let hub = Arc::new(Hub::default());
    let starts = matches!(came, Came::Waited | Came::ShookHands);
    let run = Arc::new(Run(Mutex::new([7; 16]), AtomicBool::new(!starts)));
    if kept {
        server.bind_handoff_run(&AgentId::new("a"), "p", Some([7; 16]));
    } else {
        server.set_take_next_gate(Arc::clone(&run) as Arc<dyn TakeNextGate>);
    }
    server.set_remote(Arc::clone(&hub) as Arc<dyn RemoteLink>);
    server.open_local_boards(&dir, "n", &["p".to_owned()].into());
    server.mark_shared_for_test("p");
    if starts {
        let door = if came == Came::Waited {
            Door::Wait
        } else {
            Door::Handshake
        };
        server.set_state_reports(Arc::new(Starting(Arc::clone(&run), door)));
    }
    let there = Arc::clone(&run);
    let start = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(if starts { 400 } else { 0 }));
        there.1.store(true, Ordering::Release);
    });
    let mut a = Client::new(&server.register(agent("a", "p")).unwrap());
    if came == Came::ShookHands {
        assert!(!run.1.load(Ordering::Acquire), "answered during the start");
    }
    start.join().unwrap();
    let args = json!({"task_id": "t-9", "summary": "half", "commits": ["ab".repeat(20)]});
    if kept {
        assert!(a.tool("inbox", json!({})).unwrap().is_array());
        server.set_take_next_gate(Arc::clone(&run) as Arc<dyn TakeNextGate>);
        assert!(server.take_next.gate.lock().unwrap().starting.is_empty());
    }

    // A hub that did not agree: not listed, and not taken.
    server.hub_welcomed(&[]);
    assert!(!a.listed());
    assert_eq!(
        a.tool("task_checkpoint", args.clone()).unwrap_err(),
        "protocol.capability_missing"
    );
    assert!(hub.0.lock().unwrap().is_empty());

    server.hub_welcomed(&[agora_protocol::handshake::TASK_CHECKPOINT_SHARED_V1.to_owned()]);
    assert!(a.listed());
    let answer = a.tool("task_checkpoint", args.clone()).unwrap();
    assert_eq!(answer, json!({"task_id": "t-9", "claim_revision": 41}));
    assert_eq!(
        hub.0.lock().unwrap().as_slice(),
        &[("a".to_owned(), "p".to_owned(), args.clone(), [7; 16])]
    );

    // Another run of the agent now: this connection's run speaks for no claim, and the hub is not asked.
    *run.0.lock().unwrap() = [8; 16];
    assert_eq!(
        a.tool("task_checkpoint", args).unwrap_err(),
        "task.not_owner"
    );
    assert_eq!(hub.0.lock().unwrap().len(), 1);
    drop((a, server));
    let _ = std::fs::remove_dir_all(dir);
}

/// t-6322 (step 2b-2a): on this node's durable board, a task handed to a dormant agent is held for it; when the agent is forgotten
/// (or dropped at its time) the task goes back to the board, written there, and the agent that handed it is told it is gone.
#[test]
fn a_task_handed_to_a_dormant_agent_goes_back_to_the_board_when_it_is_dropped() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("dormant-handoff-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let owner_of = |c: &mut Client, task: &str| -> Value {
        let rows = c.tool("task_list", json!({"task_id": task})).unwrap();
        let row = rows
            .as_array()
            .and_then(|r| r.first().cloned())
            .unwrap_or_else(|| rows["tasks"][0].clone());
        row["owner"].clone()
    };
    let task;
    {
        let server = MeshServer::new(&dir, Limits::default()).unwrap();
        server.open_local_boards(&dir, "n", &["p".to_owned()].into());
        let mut a = Client::new(&server.register(agent("a", "p")).unwrap());
        let _b = server.register(agent("b", "p")).unwrap();
        task = a.tool("task_create", json!({"title": "parser"})).unwrap()["task_id"]
            .as_str()
            .unwrap()
            .to_owned();
        a.tool("task_claim", json!({"task_id": task})).unwrap();
        let (b, now) = (AgentId::new("b"), now_ms());
        server
            .mesh
            .lock()
            .unwrap()
            .leave_dormant(&b, "finished", now, now + 60_000);
        a.tool(
            "handoff",
            json!({"to": "b", "task_id": task, "summary": "over to you"}),
        )
        .unwrap();
        assert_eq!(owner_of(&mut a, &task), "b", "held for the dormant agent");
        assert!(server.forget_dormant(&b));
        assert!(owner_of(&mut a, &task).is_null(), "back on the board");
        let inbox = a.tool("inbox", json!({})).unwrap().to_string();
        assert!(
            inbox.contains("notice=gone count=1 route=resume reason=ended"),
            "{inbox}"
        );
        drop(a);
    }
    // Written on the board: a node that opens it again finds the task open.
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    server.open_local_boards(&dir, "n", &["p".to_owned()].into());
    let mut a = Client::new(&server.register(agent("a", "p")).unwrap());
    assert!(owner_of(&mut a, &task).is_null(), "open after a reopen");
    drop((a, server));
    let _ = std::fs::remove_dir_all(dir);
}

/// ADR-0210 section 7: on this machine's own boards, kept with a review ("p") or without one ("q"), an agent a pause stopped keeps its card and
/// its lock; its next run goes on with both. The card goes back when a person stops it for good or when it was paused seven days ago, also
/// over a restart of the node; the lock after two hours.
#[test]
fn a_paused_agent_keeps_its_card_and_its_lock_on_this_machines_boards() {
    use crate::ledger::{Ledger, Pause, STOPPED_ON_REQUEST};
    use agora_protocol::v1::{self, event::Body};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let (day, now) = (24 * 60 * 60 * 1000, now_ms());
    let owner = |c: &mut Client, task: &str| {
        let rows = c.tool("task_list", json!({"task_id": task})).unwrap();
        let row = rows.as_array().and_then(|r| r.first().cloned());
        row.unwrap_or_else(|| rows["tasks"][0].clone())["owner"].clone()
    };
    // Paused `at`; another agent looks on.
    let paused = |project: &str, name: &str, at: u64| {
        let dir = std::env::temp_dir().join(format!("paused-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let server = MeshServer::new(&dir, Limits::default()).unwrap();
        server.open_local_boards(&dir, "n", &["p".to_owned()].into());
        let (a, ledger) = (AgentId::new("a"), Ledger::in_memory());
        let started = v1::AgentStarted {
            agent_id: "a".into(),
            project_id: project.into(),
            kind: "fake".into(),
            run_id: vec![1; 16],
            ..Default::default()
        };
        ledger.observe(&Body::AgentStarted(started), at);
        let mut own = Client::new(&server.register(agent("a", project)).unwrap());
        let seen = Client::new(&server.register(agent("b", project)).unwrap());
        let card = own.tool("task_create", json!({"title": "parser"})).unwrap();
        let task = card["task_id"].as_str().unwrap().to_owned();
        own.tool("task_claim", json!({"task_id": task})).unwrap();
        let lease = json!({"paths": ["src/a.rs"], "ttl_s": 60});
        let lease = own.tool("lease_acquire", lease).unwrap()["lease_id"].clone();
        let mark = Pause {
            id: "p-1".into(),
            go_on: false,
            busy: false,
            boot: String::new(),
            code: String::new(),
        };
        assert!(ledger.pause_stop("a", &mark, at).unwrap());
        let ended = v1::AgentExited {
            agent_id: "a".into(),
            exit_code: STOPPED_ON_REQUEST,
            ..Default::default()
        };
        ledger.observe(&Body::AgentExited(ended), at);
        drop(own);
        server.leave_ended(&a, "stopped", &ledger);
        (dir, server, ledger, seen, task, lease)
    };
    let take = json!({"paths": ["src/a.rs"], "ttl_s": 60});
    for project in ["p", "q"] {
        let (dir, server, _, mut b, task, lease) = paused(project, project, now);
        let a = AgentId::new("a");
        assert_eq!(owner(&mut b, &task), "a");
        let claim = json!({"task_id": task});
        assert!(b.tool("task_claim", claim).is_err(), "nobody else takes it");
        assert_eq!(
            b.tool("lease_acquire", take.clone()).unwrap_err(),
            "lease.held"
        );
        let mut own = Client::new(&server.register(agent("a", project)).unwrap());
        assert_eq!(owner(&mut own, &task), "a");
        own.tool("lease_release", json!({"lease_id": lease}))
            .unwrap();
        b.tool("lease_acquire", take.clone()).unwrap();
        drop(own);
        server.unregister(&a);
        assert!(owner(&mut b, &task).is_null(), "that run was not paused");
        drop((b, server));
        let _ = std::fs::remove_dir_all(dir);

        let (dir, server, _, mut b, task, _) = paused(project, "stop", now);
        server.sweep_paused();
        assert_eq!(owner(&mut b, &task), "a");
        server.forget_paused(&a);
        assert!(
            owner(&mut b, &task).is_null(),
            "a person stopped it for good"
        );
        b.tool("lease_acquire", take.clone()).unwrap();
        drop((b, server));
        let _ = std::fs::remove_dir_all(dir);

        let (dir, server, _, mut b, task, _) = paused(project, "week", now - 8 * day);
        b.tool("lease_acquire", take.clone()).unwrap();
        assert_eq!(owner(&mut b, &task), "a");
        server.sweep_paused();
        assert!(owner(&mut b, &task).is_null(), "seven days are over");
        drop((b, server));
        let _ = std::fs::remove_dir_all(dir);
    }
    // The node starts again: with the pause in its ledger the card stays, without one it is open.
    for known in [true, false] {
        let (dir, server, ledger, b, task, _) = paused("p", "again", now);
        drop((b, server));
        let server = MeshServer::new(&dir, Limits::default()).unwrap();
        server.open_local_boards(&dir, "n", &["p".to_owned()].into());
        if known {
            server.restore_paused(&ledger, "n");
        }
        server.release_unadopted_local_board_claims();
        let mut b = Client::new(&server.register(agent("b", "p")).unwrap());
        assert_eq!(owner(&mut b, &task) == "a", known);
        drop((b, server));
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// ADR-0130 Amendment C (t-6547): `project_notices` is listed while messages may cross nodes. Sent only to a hub that agreed on
/// `board.project_notices.v1`, for the caller's own project (the registration's) and stamped with the connection's run; the hub's answer
/// reaches the agent as written. Without the agreement (an older hub, or a reconnect to one that no longer agrees) the tool error
/// `protocol.capability_missing`, and nothing is sent. Arguments the hub would refuse are refused first.
#[test]
fn project_notices_go_to_a_hub_that_agreed_for_the_callers_project_and_run() {
    struct Run;
    impl TakeNextGate for Run {
        fn run(&self, _: &AgentId) -> Result<[u8; 16], &'static str> {
            Ok([5; 16])
        }
    }
    type Asked = (String, String, Value, [u8; 16]);
    #[derive(Default)]
    struct Hub(Mutex<Vec<Asked>>);
    impl RemoteLink for Hub {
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
        fn project_notices(
            &self,
            from: &str,
            project: &str,
            arguments: &str,
            run: [u8; 16],
            done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
        ) {
            let args: Value = serde_json::from_str(arguments).unwrap();
            self.0
                .lock()
                .unwrap()
                .push((from.to_owned(), project.to_owned(), args, run));
            done(Ok(BoardReply {
                shared: true,
                result_json: agora_mesh::mcp::ok_tool_result(
                    &json!({"notices": [], "more": false, "inactive_reason": "no_channel"}),
                )
                .to_string(),
            }));
        }
    }
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("notices-tool-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    let hub = Arc::new(Hub::default());
    server.set_take_next_gate(Arc::new(Run) as Arc<dyn TakeNextGate>);
    server.set_remote(Arc::clone(&hub) as Arc<dyn RemoteLink>);
    let mut a = Client::new(&server.register(agent("a", "p")).unwrap());
    let listed = |c: &mut Client| {
        let list = c.rpc("tools/list", json!({}));
        list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "project_notices")
    };

    // An older hub: listed, refused with the capability, and nothing sent.
    server.hub_welcomed(&[]);
    assert!(listed(&mut a));
    assert_eq!(
        a.call("project_notices", json!({}))["result"]["content"][0]["text"]
            .as_str()
            .map(
                |t| serde_json::from_str::<Value>(t).unwrap()["error"]["params"]["capability"]
                    .clone()
            ),
        Some(json!("board.project_notices.v1"))
    );
    assert!(hub.0.lock().unwrap().is_empty());

    server.hub_welcomed(&[agora_protocol::handshake::BOARD_PROJECT_NOTICES_V1.to_owned()]);
    assert_eq!(
        a.tool("project_notices", json!({"after": "n-1", "limit": 5}))
            .unwrap(),
        json!({"notices": [], "more": false, "inactive_reason": "no_channel"})
    );
    assert_eq!(
        hub.0.lock().unwrap().as_slice(),
        &[(
            "a".to_owned(),
            "p".to_owned(),
            json!({"after": "n-1", "limit": 5}),
            [5; 16]
        )]
    );
    for bad in [
        json!({"limit": 21}),
        json!({"limit": 0}),
        json!({"after": ""}),
        json!({"project_id": "q"}),
    ] {
        assert_eq!(
            a.tool("project_notices", bad.clone()).unwrap_err(),
            "protocol.invalid_message",
            "{bad}"
        );
    }
    assert_eq!(hub.0.lock().unwrap().len(), 1, "a refused call is not sent");

    // A reconnect to a hub that no longer agrees: refused again, and nothing more is sent.
    server.hub_disconnected();
    server.hub_welcomed(&[]);
    assert_eq!(
        a.tool("project_notices", json!({})).unwrap_err(),
        "protocol.capability_missing"
    );
    assert_eq!(hub.0.lock().unwrap().len(), 1);

    // Messages that may not cross nodes: not listed.
    server.set_remote_allowed(false);
    assert!(!listed(&mut a));
    drop((a, server));
    let _ = std::fs::remove_dir_all(dir);
}
