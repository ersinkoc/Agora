//! ADR-0075 decision 6: an `agora mesh stdio` bridge outlives its connection. These tests run the real bridge process against a real
//! local socket served by this file (a small MCP server that, like the node's, answers nothing before `initialize` on a connection),
//! and stop and start that server at the same path.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agora_platform::LocalStream;
use serde_json::{json, Value};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

/// What a server instance saw.
#[derive(Default)]
struct Seen {
    connections: AtomicUsize,
    initializes: AtomicUsize,
    initialized_notes: AtomicUsize,
    hung: AtomicUsize,
    pings: AtomicUsize,
    /// The `inbox_wait` calls, and whether the client had said it is initialized on that connection.
    waits: Mutex<Vec<(bool, Value)>>,
}

/// How a server instance answers `initialize`.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// As the node does.
    Accept,
    /// A peer that refuses it.
    Refuse,
    /// A peer that takes the connection and never answers it.
    Withhold,
    /// A node that sends a line of its own right behind the answer.
    Chatty,
    /// ADR-0158: a node that does not take this process as the agent's own: one refusal to the first line, then the connection ends.
    Outside,
    /// ADR-0190 decision 3: a node that sends a host's wake ([`WAKE_LINE`]) once the client said it is initialized.
    Wake,
    /// A node on which nothing arrives: it takes an `inbox_wait` and does not answer it.
    Quiet,
    /// A node whose first connection takes the handshake and answers nothing after it, and stays open. Later ones are [`Mode::Accept`].
    Silent,
    /// The same, but it does not even read what is sent to it.
    Deaf,
}

/// ADR-0190 decision 3: a host's wake as the node writes it, with an unusual key order and spacing, so only a line passed on
/// untouched matches it.
const WAKE_LINE: &str = r#"{"method":"notifications/agora/unread", "jsonrpc":"2.0","params":{"unread":3,"direct":2,"kinds":["ask","message"],"notice_id":"0f1e"}}"#;

/// A node's agent endpoint for the test.
struct FakeNode {
    stop: Arc<AtomicBool>,
    streams: Arc<Mutex<Vec<LocalStream>>>,
    thread: Option<std::thread::JoinHandle<()>>,
    seen: Arc<Seen>,
}

impl FakeNode {
    fn start(path: &Path, mode: Mode) -> Self {
        // #1150: a bridge another test thread is starting holds a copy of every open descriptor from its fork until it runs its
        // program, the stopped node's `<path>.lock` too, and the system counts that copy as holding the lock: a node started again at
        // once can be refused for that moment. The node's mesh server waits it out the same way (`RELISTEN_WAIT`, #1093); a lock
        // still held after the wait is a real holder and fails the test.
        let until = Instant::now() + Duration::from_secs(5);
        let listener = loop {
            match agora_platform::local_listen(path) {
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                other => break other.unwrap(),
            }
        };
        listener.set_nonblocking(true).unwrap();
        let (stop, streams, seen) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(Mutex::new(Vec::<LocalStream>::new())),
            Arc::new(Seen::default()),
        );
        let thread = {
            let (stop, streams, seen) = (stop.clone(), streams.clone(), seen.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok(stream) => {
                            let serial = seen.connections.fetch_add(1, Ordering::SeqCst) + 1;
                            streams.lock().unwrap().push(stream.try_clone().unwrap());
                            let seen = seen.clone();
                            std::thread::spawn(move || serve(stream, serial, mode, &seen));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(5)),
                    }
                }
                // The listener drops here: the socket path is removed, as when the node goes.
            })
        };
        Self {
            stop,
            streams,
            thread: Some(thread),
            seen,
        }
    }

    /// The node goes away: its listener closes and every connection ends.
    fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        for s in self.streams.lock().unwrap().drain(..) {
            let _ = s.shutdown();
        }
        if let Some(t) = self.thread.take() {
            t.join().unwrap();
        }
    }
}

impl Drop for FakeNode {
    fn drop(&mut self) {
        self.stop();
    }
}

fn serve(stream: LocalStream, serial: usize, mode: Mode, seen: &Seen) {
    let mut out = stream.try_clone().unwrap();
    let mut initialized = false;
    let mut noted = false;
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { return };
        if mode == Mode::Outside {
            let refusal = json!({"jsonrpc":"2.0","id":null,"error":{"code":-32001,"message":"mesh.outside_agent",
                "data":{"code":"mesh.outside_agent"}}});
            let _ = writeln!(out, "{refusal}");
            let _ = out.shutdown();
            return;
        }
        let msg: Value = serde_json::from_str(&line).unwrap();
        let (id, method) = (msg.get("id").cloned(), msg["method"].as_str().unwrap_or(""));
        if method == "ping" {
            seen.pings.fetch_add(1, Ordering::SeqCst);
        }
        if mode == Mode::Silent && serial == 1 && initialized {
            continue;
        }
        let reply = match (method, id) {
            ("initialize", Some(id)) => {
                seen.initializes.fetch_add(1, Ordering::SeqCst);
                if mode == Mode::Withhold {
                    continue;
                }
                if mode != Mode::Refuse {
                    initialized = true;
                    let answer = json!({"jsonrpc":"2.0","id":id,"result":{
                        "protocolVersion": msg["params"]["protocolVersion"],
                        "serverInfo":{"name":"fake"}}});
                    if mode == Mode::Chatty {
                        // One write: the answer and a line the node sends on its own.
                        let note = json!({"jsonrpc":"2.0","method":"notifications/chatty"});
                        if write!(out, "{answer}\n{note}\n").is_err() {
                            return;
                        }
                        continue;
                    }
                    answer
                } else {
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32600,"message":"no"}})
                }
            }
            ("notifications/initialized", None) => {
                seen.initialized_notes.fetch_add(1, Ordering::SeqCst);
                noted = true;
                if mode == Mode::Deaf && serial == 1 {
                    // The copy in `streams` keeps the connection open.
                    return;
                }
                if mode == Mode::Wake && writeln!(out, "{WAKE_LINE}").is_err() {
                    return;
                }
                continue;
            }
            ("tools/call", Some(id)) if initialized => {
                if msg["params"]["name"] == "hang" {
                    seen.hung.fetch_add(1, Ordering::SeqCst);
                    continue;
                }
                if msg["params"]["name"] == "inbox_wait" {
                    seen.waits.lock().unwrap().push((noted, msg.clone()));
                    if mode == Mode::Quiet {
                        continue;
                    }
                }
                json!({"jsonrpc":"2.0","id":id,"result":{"connection":serial}})
            }
            (_, Some(id)) => {
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32600,"message":"uninitialized"}})
            }
            _ => continue,
        };
        if writeln!(out, "{reply}").is_err() {
            return;
        }
    }
}

/// The agent's MCP client: owns the bridge process and its pipes.
struct Client {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next: u64,
}

impl Client {
    fn start(socket: &Path) -> Self {
        Self::spawn(socket, true)
    }

    /// With a short time between the bridge's looks at whether its node still answers.
    fn start_watching(socket: &Path, every_ms: u32) -> Self {
        Self::spawn_with(
            socket,
            true,
            &[("AGORA_TEST_BRIDGE_LOOK_MS", every_ms.to_string())],
        )
    }

    /// `listening: false` closes the client's end of the bridge's stdout at once.
    fn spawn(socket: &Path, listening: bool) -> Self {
        Self::spawn_with(socket, listening, &[])
    }

    fn spawn_with(socket: &Path, listening: bool, env: &[(&str, String)]) -> Self {
        let mut child = Command::new(AGORA)
            .envs(env.iter().map(|(k, v)| (k, v)))
            .args(["mesh", "stdio", "--socket"])
            .arg(socket)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = channel();
        if !listening {
            drop(stdout);
            return Self {
                child,
                stdin,
                lines,
                next: 0,
            };
        }
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { return };
                if tx.send(line).is_err() {
                    return;
                }
            }
        });
        Self {
            child,
            stdin,
            lines,
            next: 0,
        }
    }

    fn send(&mut self, msg: &Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
    }

    /// Sends a request; returns its id.
    fn request(&mut self, method: &str, params: Value) -> u64 {
        self.next += 1;
        let id = self.next;
        self.send(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}));
        id
    }

    fn answer(&self, wait: Duration) -> Option<Value> {
        self.raw(wait)
            .map(|line| serde_json::from_str(&line).unwrap())
    }

    /// The next line the bridge wrote, as its bytes.
    fn raw(&self, wait: Duration) -> Option<String> {
        self.lines.recv_timeout(wait).ok()
    }

    fn call(&mut self, tool: &str, wait: Duration) -> Value {
        let id = self.request("tools/call", json!({"name": tool, "arguments": {}}));
        let a = self.answer(wait).expect("an answer");
        assert_eq!(a["id"], id, "{a}");
        a
    }

    fn initialize(&mut self) {
        let id = self.request("initialize", json!({"protocolVersion":"2025-03-26"}));
        let a = self
            .answer(Duration::from_secs(5))
            .expect("initialize answer");
        assert_eq!(a["id"], id);
        assert!(a["result"].is_object(), "{a}");
        self.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    }

    fn alive(&mut self) -> bool {
        self.child.try_wait().unwrap().is_none()
    }

    fn close_and_wait(&mut self, wait: Duration) -> Option<i32> {
        self.stdin = None;
        let t = Instant::now();
        while t.elapsed() < wait {
            if let Some(s) = self.child.try_wait().unwrap() {
                return s.code();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        None
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A test socket's path in a folder of its own; the folder goes when the test ends (before, every run left ~12 `agora-mb-*`
/// folders). Each test binds it before the node end it serves there.
struct Sock(PathBuf);

impl std::ops::Deref for Sock {
    type Target = PathBuf;
    fn deref(&self) -> &PathBuf {
        &self.0
    }
}

impl AsRef<std::path::Path> for Sock {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

impl AsRef<std::ffi::OsStr> for Sock {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.0.as_os_str()
    }
}

impl Drop for Sock {
    fn drop(&mut self) {
        if let Some(d) = self.0.parent() {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

fn socket(name: &str) -> Sock {
    let dir = std::env::temp_dir().join(format!("agora-mb-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    Sock(dir.join("a.sock"))
}

fn unavailable(a: &Value) -> bool {
    a["error"]["data"]["code"] == "mesh.unavailable"
}

fn wait_for(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(10), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_bridge_reconnects_to_the_same_path_and_keeps_its_clients_session() {
    let path = socket("reconnect");
    let mut node = FakeNode::start(&path, Mode::Accept);
    let mut client = Client::start(&path);
    client.initialize();
    let a = client.call("echo", Duration::from_secs(5));
    assert_eq!(a["result"]["connection"], 1, "{a}");

    // A call is in flight when the node goes.
    let hung = client.request("tools/call", json!({"name": "hang", "arguments": {}}));
    wait_for("the node holds the call", || {
        node.seen.hung.load(Ordering::SeqCst) == 1
    });
    node.stop();
    let a = client.answer(Duration::from_secs(5)).expect("an answer");
    assert_eq!(a["id"], hung);
    assert!(unavailable(&a), "{a}");
    assert_eq!(a["error"]["code"], -32000);
    assert_eq!(a["error"]["data"]["params"], json!({}));
    assert!(client.alive(), "the bridge must stay up for its client");

    // While there is no node, a call is answered at once with the same error, not left hanging.
    let t = Instant::now();
    let a = client.call("echo", Duration::from_secs(10));
    assert!(unavailable(&a), "{a}");
    assert!(t.elapsed() < Duration::from_secs(5), "left hanging");

    // The node comes back at the same path, with no memory of the old connection.
    let node = FakeNode::start(&path, Mode::Accept);
    let t = Instant::now();
    let answer = loop {
        let a = client.call("echo", Duration::from_secs(5));
        if !unavailable(&a) {
            break a;
        }
        assert!(t.elapsed() < Duration::from_secs(8), "never reconnected");
        std::thread::sleep(Duration::from_millis(50));
    };
    // Served by the new instance (its first connection), which was initialized by the replayed handshake, not by cached state.
    assert_eq!(answer["result"]["connection"], 1, "{answer}");
    assert_eq!(node.seen.initializes.load(Ordering::SeqCst), 1);
    wait_for("the replayed initialized notification", || {
        node.seen.initialized_notes.load(Ordering::SeqCst) == 1
    });
    // The client's own initialize answer was not repeated to it: the next line it reads answers the next request.
    let a = client.call("echo", Duration::from_secs(5));
    assert!(a["result"].is_object(), "{a}");
    assert!(client.alive());

    // The client ends the session: the bridge ends with it.
    assert_eq!(client.close_and_wait(Duration::from_secs(5)), Some(0));
}

#[test]
fn without_a_drop_the_bridge_adds_nothing() {
    // Negative control: a node that stays answers every call; no error of the bridge's appears.
    let path = socket("steady");
    let node = FakeNode::start(&path, Mode::Accept);
    let mut client = Client::start(&path);
    client.initialize();
    for _ in 0..20 {
        let a = client.call("echo", Duration::from_secs(5));
        assert_eq!(a["result"]["connection"], 1, "{a}");
    }
    assert_eq!(node.seen.connections.load(Ordering::SeqCst), 1);
    assert_eq!(client.close_and_wait(Duration::from_secs(5)), Some(0));
}

/// An agent that waits for mail while the node restarts sees one wait: the call is asked again on the new connection, as it was, with
/// the time it has left. One that arrives while there is no node is kept the same way. Every other call keeps its error.
#[test]
fn an_open_wait_goes_on_over_a_restart_of_the_node() {
    let path = socket("wait");
    let mut node = FakeNode::start(&path, Mode::Quiet);
    let mut client = Client::start(&path);
    client.initialize();
    let wait = |since: &str| json!({"name": "inbox_wait", "arguments": {"since": since, "limit": 7, "timeout_s": 300}, "_meta": {"k": 1}});
    let open = client.request("tools/call", wait("m-41"));
    // From "now on": a message that comes in between would be missed, so it is not asked again.
    let from_now = client.request(
        "tools/call",
        json!({"name": "inbox_wait", "arguments": {"timeout_s": 300}}),
    );
    wait_for("the node holds both waits", || {
        node.seen.waits.lock().unwrap().len() == 2
    });
    std::thread::sleep(Duration::from_millis(1100));
    node.stop();
    let a = client.answer(Duration::from_secs(5)).expect("an answer");
    assert_eq!(a["id"], from_now, "{a}");
    assert!(unavailable(&a), "{a}");
    let late = client.request("tools/call", wait("m-42"));
    let a = client.call("echo", Duration::from_secs(5));
    assert!(unavailable(&a), "{a}");

    let node = FakeNode::start(&path, Mode::Accept);
    let mut answered = Vec::new();
    for _ in 0..2 {
        let a = client.answer(Duration::from_secs(8)).expect("an answer");
        assert_eq!(a["result"]["connection"], 1, "{a}");
        answered.push(a["id"].as_u64().unwrap());
    }
    answered.sort_unstable();
    assert_eq!(answered, [open, late]);
    let waits = node.seen.waits.lock().unwrap().clone();
    assert_eq!(waits.len(), 2, "{waits:?}");
    for (id, since, most) in [(open, "m-41", 299), (late, "m-42", 300)] {
        let (noted, asked) = waits.iter().find(|(_, w)| w["id"] == id).unwrap();
        assert!(noted, "asked before the handshake was over");
        let args = &asked["params"]["arguments"];
        assert_eq!(args["since"], since);
        assert_eq!(args["limit"], 7);
        assert_eq!(asked["params"]["_meta"], json!({"k": 1}));
        let left = args["timeout_s"].as_u64().unwrap();
        assert!((200..=most).contains(&left), "{left}");
    }
    // Nothing is left over: the next line answers the next call.
    let a = client.call("echo", Duration::from_secs(5));
    assert!(a["result"].is_object(), "{a}");
    assert_eq!(client.close_and_wait(Duration::from_secs(5)), Some(0));
}

/// Sets how many files process `pid` may have open from now on (the soft limit only); what it has open stays. `false` without `prlimit(1)`.
#[cfg(target_os = "linux")]
fn files_allowed(pid: u32, most: u64) -> bool {
    Command::new("prlimit")
        .args(["--pid", &pid.to_string(), &format!("--nofile={most}:")])
        .status()
        .is_ok_and(|s| s.success())
}

/// A bridge that has no open file left cannot send on a live connection. A wait is not kept for the next one then: nothing would ask
/// it again while this one lives, and the agent would wait without end.
#[cfg(target_os = "linux")]
#[test]
fn a_wait_the_bridge_cannot_send_on_a_live_connection_is_answered_at_once() {
    let path = socket("nofile");
    let node = FakeNode::start(&path, Mode::Quiet);
    let mut client = Client::start(&path);
    client.initialize();
    let pid = client.child.id();
    if !files_allowed(pid, 3) {
        eprintln!("skipped: no prlimit(1) to lower the bridge's open-files limit");
        return;
    }
    let wait = json!({"name": "inbox_wait", "arguments": {"since": "m-41", "timeout_s": 300}});
    let id = client.request("tools/call", wait.clone());
    let a = client
        .answer(Duration::from_secs(5))
        .expect("the wait gets an answer");
    assert_eq!(a["id"], id, "{a}");
    assert!(unavailable(&a), "{a}");
    assert!(node.seen.waits.lock().unwrap().is_empty());

    // With files again the same connection serves on, and a new wait reaches the node.
    assert!(files_allowed(pid, 256));
    let a = client.call("echo", Duration::from_secs(5));
    assert_eq!(a["result"]["connection"], 1, "{a}");
    client.request("tools/call", wait);
    wait_for("the node holds the wait", || {
        node.seen.waits.lock().unwrap().len() == 1
    });
    assert_eq!(client.close_and_wait(Duration::from_secs(5)), Some(0));
}

/// A node that keeps its connection open and answers nothing: the calls in flight are answered as when it goes, a wait is asked
/// again on the next connection, and that one serves.
#[test]
fn a_node_that_falls_silent_on_an_open_connection_is_left_for_a_new_one() {
    let path = socket("silent");
    let node = FakeNode::start(&path, Mode::Silent);
    let mut client = Client::start_watching(&path, 50);
    client.initialize();
    let wait = json!({"name": "inbox_wait", "arguments": {"since": "m-41", "timeout_s": 300}});
    let waiting = client.request("tools/call", wait);
    let call = client.request("tools/call", json!({"name": "echo", "arguments": {}}));
    let answers: Vec<Value> = (0..2)
        .map(|_| client.answer(Duration::from_secs(10)).expect("an answer"))
        .collect();
    let of = |id: u64| answers.iter().find(|a| a["id"] == id).expect("its answer");
    assert!(unavailable(of(call)), "{answers:?}");
    assert_eq!(of(waiting)["result"]["connection"], 2, "{answers:?}");
    assert_eq!(node.seen.pings.load(Ordering::SeqCst), 1);
    let a = client.call("echo", Duration::from_secs(5));
    assert_eq!(a["result"]["connection"], 2, "{a}");
    assert_eq!(client.close_and_wait(Duration::from_secs(5)), Some(0));
}

/// A node that does not read either: the client's line fills the connection and its write never ends by itself. The bridge leaves
/// that node too, answers the call once, and serves on.
#[test]
fn a_node_that_reads_nothing_is_left_while_a_line_to_it_is_stuck() {
    let path = socket("noread");
    let node = FakeNode::start(&path, Mode::Deaf);
    let mut client = Client::start_watching(&path, 50);
    client.initialize();
    wait_for("the node stops reading", || {
        node.seen.initialized_notes.load(Ordering::SeqCst) == 1
    });
    let big = json!({"name": "echo", "arguments": {"pad": "x".repeat(4 << 20)}});
    let id = client.request("tools/call", big);
    let a = client
        .answer(Duration::from_secs(10))
        .expect("the stuck call gets an answer");
    assert_eq!(a["id"], id, "{a}");
    assert!(unavailable(&a), "{a}");
    // The next answer is the next call's: the stuck one was answered once.
    wait_for("the bridge connects again", || {
        node.seen.initialized_notes.load(Ordering::SeqCst) == 2
    });
    let mut a = client.call("echo", Duration::from_secs(5));
    if unavailable(&a) {
        // The node had the handshake just before the bridge took the connection.
        std::thread::sleep(Duration::from_millis(200));
        a = client.call("echo", Duration::from_secs(5));
    }
    assert_eq!(a["result"]["connection"], 2, "{a}");
    assert_eq!(client.close_and_wait(Duration::from_secs(5)), Some(0));
}

/// A call that takes long is no silent node: the node answers the bridge's own question, which the client never sees, and the
/// connection stays. Without a call open nothing is asked.
#[test]
fn a_long_call_on_a_node_that_answers_keeps_its_connection() {
    let path = socket("long");
    let node = FakeNode::start(&path, Mode::Accept);
    let mut client = Client::start_watching(&path, 20);
    client.initialize();
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(node.seen.pings.load(Ordering::SeqCst), 0);
    let _ = client.request("tools/call", json!({"name": "hang", "arguments": {}}));
    wait_for("the bridge asks several times", || {
        node.seen.pings.load(Ordering::SeqCst) >= 4
    });
    assert_eq!(client.answer(Duration::from_millis(100)), None);
    let a = client.call("echo", Duration::from_secs(5));
    assert_eq!(a["result"]["connection"], 1, "{a}");
    assert_eq!(node.seen.connections.load(Ordering::SeqCst), 1);
    assert_eq!(client.close_and_wait(Duration::from_secs(5)), Some(0));
}

/// What answers at the path and does not take the session gets no wait, and the wait gets the error at once.
#[test]
fn a_peer_that_refuses_the_handshake_ends_the_open_waits() {
    let path = socket("wait-no");
    let mut node = FakeNode::start(&path, Mode::Quiet);
    let mut client = Client::start(&path);
    client.initialize();
    let open = client.request(
        "tools/call",
        json!({"name": "inbox_wait", "arguments": {"since": "m-1"}}),
    );
    wait_for("the node holds the wait", || {
        node.seen.waits.lock().unwrap().len() == 1
    });
    node.stop();
    let impostor = FakeNode::start(&path, Mode::Refuse);
    let a = client.answer(Duration::from_secs(10)).expect("an answer");
    assert_eq!(a["id"], open, "{a}");
    assert!(unavailable(&a), "{a}");
    assert!(impostor.seen.waits.lock().unwrap().is_empty());
}

/// ADR-0158: refused as not the agent's own process, the bridge answers the client's request with `mesh.outside_agent` and ends at
/// once (exit 1): every connection would be refused the same way, so it never tries again.
#[test]
fn a_bridge_the_node_refuses_as_outside_the_agent_ends_at_once() {
    let path = socket("outside");
    let node = FakeNode::start(&path, Mode::Outside);
    let mut client = Client::start(&path);
    let id = client.request("initialize", json!({"protocolVersion": "2025-06-18"}));
    let a = client.answer(Duration::from_secs(5)).expect("an answer");
    assert_eq!(a["id"], json!(id), "{a}");
    assert_eq!(a["error"]["data"]["code"], "mesh.outside_agent", "{a}");
    assert_eq!(client.close_and_wait(Duration::from_secs(5)), Some(1));
    assert_eq!(
        node.seen.connections.load(Ordering::SeqCst),
        1,
        "never again"
    );
}

/// ADR-0158: a bridge that reconnects (the node restarted) and is then refused as outside the agent ends at once too, with no retry.
#[test]
fn a_bridge_refused_as_outside_the_agent_on_a_reconnect_ends_at_once() {
    let path = socket("outside-again");
    let mut node = FakeNode::start(&path, Mode::Accept);
    let mut client = Client::start(&path);
    client.initialize();
    node.stop();
    let refusing = FakeNode::start(&path, Mode::Outside);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = client.child.try_wait().unwrap() {
            break status;
        }
        assert!(std::time::Instant::now() < deadline, "the bridge ends");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(status.code(), Some(1));
    assert_eq!(
        refusing.seen.connections.load(Ordering::SeqCst),
        1,
        "never again"
    );
}

#[test]
fn a_peer_that_refuses_the_handshake_is_not_given_the_clients_calls() {
    let path = socket("refusing");
    let mut node = FakeNode::start(&path, Mode::Accept);
    let mut client = Client::start(&path);
    client.initialize();
    node.stop();
    // Something else now answers at the path: it does not take `initialize`, so the bridge never sends it a call.
    let impostor = FakeNode::start(&path, Mode::Refuse);
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(1500) {
        let a = client.call("echo", Duration::from_secs(2));
        assert!(unavailable(&a), "{a}");
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(impostor.seen.initializes.load(Ordering::SeqCst) >= 1);
    assert!(client.alive());
    // A node that does take it is used as soon as it appears.
    drop(impostor);
    let _node = FakeNode::start(&path, Mode::Accept);
    let t = Instant::now();
    loop {
        let a = client.call("echo", Duration::from_secs(5));
        if !unavailable(&a) {
            assert!(a["result"].is_object(), "{a}");
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(8), "never reconnected");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn the_bridge_ends_with_its_client_even_while_the_node_is_away() {
    let path = socket("away");
    let mut node = FakeNode::start(&path, Mode::Accept);
    let mut client = Client::start(&path);
    client.initialize();
    node.stop();
    let a = client.call("echo", Duration::from_secs(2));
    assert!(unavailable(&a), "{a}");
    assert_eq!(client.close_and_wait(Duration::from_secs(5)), Some(0));
}

#[test]
fn a_bridge_that_cannot_connect_at_the_start_still_fails_as_before() {
    let path = socket("none");
    let out = Command::new(AGORA)
        .args(["mesh", "stdio", "--socket"])
        .arg(&path)
        // The default is checked by the_first_wait_is_twenty_seconds. Exercise retries
        // and the actual failure exit here with a shorter debug-only first wait.
        .env("AGORA_TEST_BRIDGE_FIRST_WAIT_MS", "400")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn the_bridge_ends_when_its_client_ends_in_the_middle_of_a_reconnect() {
    // The new connection is accepted and its `initialize` is never answered. The client's input ends meanwhile: the bridge must
    // not wait on that connection (or install it after the end) and ends within moments.
    let path = socket("midhandshake");
    let mut node = FakeNode::start(&path, Mode::Accept);
    let mut client = Client::start(&path);
    client.initialize();
    node.stop();
    let held = FakeNode::start(&path, Mode::Withhold);
    wait_for("the bridge is waiting for the answer", || {
        held.seen.initializes.load(Ordering::SeqCst) == 1
    });
    let t = Instant::now();
    assert_eq!(client.close_and_wait(Duration::from_secs(2)), Some(0));
    assert!(t.elapsed() < Duration::from_secs(2));
}

#[test]
fn bytes_the_node_sends_behind_the_handshake_answer_reach_the_client() {
    let path = socket("chatty");
    let mut node = FakeNode::start(&path, Mode::Accept);
    let mut client = Client::start(&path);
    client.initialize();
    node.stop();
    let _node = FakeNode::start(&path, Mode::Chatty);
    let a = client
        .answer(Duration::from_secs(8))
        .expect("the node's own line");
    assert_eq!(a["method"], "notifications/chatty", "{a}");
}

/// ADR-0190 decision 3: a host's wake the node writes on the run's connection reaches the host's MCP client byte for byte (the
/// bridge never reads or rewrites a line from the node).
#[test]
fn a_hosts_wake_reaches_the_client_byte_for_byte() {
    let path = socket("wake");
    let _node = FakeNode::start(&path, Mode::Wake);
    let mut client = Client::start(&path);
    client.initialize();
    assert_eq!(
        client.raw(Duration::from_secs(8)).as_deref(),
        Some(WAKE_LINE)
    );
}

#[test]
fn the_bridge_ends_when_the_clients_output_is_gone() {
    let path = socket("deaf");
    let _node = FakeNode::start(&path, Mode::Accept);
    let mut client = Client::spawn(&path, false);
    // Its input stays open and idle; the answers to these have nowhere to go. One request is not enough: a bridge another test thread
    // is starting holds a copy of the closed read end from its fork until it runs its program (#1150), and an answer written in that
    // moment goes into the pipe instead of failing. So a request goes every 100 ms until the bridge ends; once it has, writing to
    // its input fails, which is ignored.
    let stdin = client.stdin.as_mut().unwrap();
    let t = Instant::now();
    let mut sent = Instant::now() - Duration::from_secs(1);
    let mut id = 0;
    loop {
        if client.child.try_wait().unwrap().is_some() {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(3), "the bridge lingers");
        if sent.elapsed() >= Duration::from_millis(100) {
            id += 1;
            let line = json!({"jsonrpc":"2.0","id":id,"method":"initialize","params":{"protocolVersion":"2025-03-26"}});
            let _ = writeln!(stdin, "{line}").and_then(|()| stdin.flush());
            sent = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn while_disconnected_a_batch_gets_a_batch_of_errors_and_notifications_get_nothing() {
    let path = socket("batch");
    let mut node = FakeNode::start(&path, Mode::Accept);
    let mut client = Client::start(&path);
    client.initialize();
    node.stop();
    // Wait until the bridge knows it is disconnected: its reader has seen the connection end (and answered what was in flight on it)
    // once it tries again, here on a peer that takes the connection and never answers, so it stays disconnected for the handshake's
    // wait (5 s). A failed answer to a call is not enough: a write to the ended connection fails before the reader has seen the end,
    // and a batch sent in that moment is in flight on it, so the reader's ending answers its requests one line each.
    let probe = FakeNode::start(&path, Mode::Withhold);
    wait_for("the bridge tries again", || {
        probe.seen.initializes.load(Ordering::SeqCst) >= 1
    });
    let a = client.call("echo", Duration::from_secs(2));
    assert!(unavailable(&a), "{a}");

    client.send(&json!([
        {"jsonrpc":"2.0","id":100,"method":"tools/call","params":{"name":"echo"}},
        {"jsonrpc":"2.0","method":"notifications/cancelled","params":{}},
        {"jsonrpc":"2.0","id":101,"method":"tools/list"},
    ]));
    let a = client
        .answer(Duration::from_secs(2))
        .expect("a batch answer");
    let items = a.as_array().unwrap_or_else(|| panic!("an array: {a}"));
    assert_eq!(items.len(), 2, "{a}");
    assert_eq!(items[0]["id"], 100);
    assert_eq!(items[1]["id"], 101);
    assert!(items.iter().all(unavailable));

    // Notifications, alone or in a batch, are not answered: the next line the client reads answers the next request.
    client.send(&json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{}}));
    client.send(&json!([{"jsonrpc":"2.0","method":"notifications/cancelled","params":{}}]));
    let a = client.call("echo", Duration::from_secs(2));
    assert!(unavailable(&a), "{a}");
}

/// #981: a client whose conversation has no batches (2025-06-18) gets the requests of a batch it sent while the node was away
/// answered one line each, since it does not read a batch.
#[test]
fn while_disconnected_a_batch_without_batching_gets_one_answer_per_line() {
    let path = socket("nobatch");
    let mut node = FakeNode::start(&path, Mode::Accept);
    let mut client = Client::start(&path);
    let id = client.request("initialize", json!({"protocolVersion":"2025-06-18"}));
    assert_eq!(
        client.answer(Duration::from_secs(5)).expect("initialize")["id"],
        id
    );
    node.stop();
    let a = client.call("echo", Duration::from_secs(2));
    assert!(unavailable(&a), "{a}");
    client.send(&json!([
        {"jsonrpc":"2.0","id":100,"method":"tools/call","params":{"name":"echo"}},
        {"jsonrpc":"2.0","id":101,"method":"tools/list"},
    ]));
    for id in [100, 101] {
        let a = client.answer(Duration::from_secs(2)).expect("an answer");
        assert_eq!(a["id"], id, "{a}");
        assert!(unavailable(&a), "{a}");
    }
}

/// A real node endpoint (the node's mesh server) with one agent, for the bridge to carry a conversation to.
struct RealNode {
    server: agora_node::mesh_server::MeshServer,
    dir: PathBuf,
    socket: PathBuf,
}

impl RealNode {
    fn start(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("agora-mbr-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let server =
            agora_node::mesh_server::MeshServer::new(&dir, agora_mesh::broker::Limits::default())
                .unwrap();
        let socket = server
            .register(agora_mesh::broker::AgentInfo {
                id: agora_core::AgentId::new("a1"),
                kind: "fixture".into(),
                node: "n".into(),
                project: "p".into(),
                label: "a1".into(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        Self {
            server,
            dir,
            socket,
        }
    }
}

impl Drop for RealNode {
    fn drop(&mut self) {
        self.server.unregister(&agora_core::AgentId::new("a1"));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// #981 and #984 end to end, through `agora mesh stdio` to the node's own endpoint: a line that is not JSON is answered -32700 with
/// id null, and after a 2025-03-26 handshake a batch of `ping` and `tools/list` is answered with an array of both.
#[test]
fn through_the_bridge_bad_json_and_a_batch_are_answered_by_the_node() {
    let node = RealNode::start("e2e");
    let mut client = Client::start(&node.socket);
    client.initialize();
    {
        let stdin = client.stdin.as_mut().unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{{"name":"inbox","arguments":{{"#).unwrap();
        stdin.flush().unwrap();
    }
    let e = client
        .answer(Duration::from_secs(5))
        .expect("a parse error");
    assert_eq!(e["error"]["code"], -32700, "{e}");
    assert_eq!(e["id"], Value::Null, "{e}");
    client.send(&json!([
        {"jsonrpc":"2.0","id":40,"method":"ping"},
        {"jsonrpc":"2.0","id":41,"method":"tools/list"},
    ]));
    let b = client
        .answer(Duration::from_secs(5))
        .expect("a batch answer");
    let items = b.as_array().unwrap_or_else(|| panic!("not an array: {b}"));
    assert_eq!(items.len(), 2, "{b}");
    assert_eq!(items[0]["id"], 40, "{b}");
    assert_eq!(items[1]["id"], 41, "{b}");
    assert!(items[1]["result"]["tools"].is_array(), "{b}");
    let id = client.request("ping", json!({}));
    assert_eq!(
        client.answer(Duration::from_secs(5)).expect("ping")["id"],
        id
    );
    assert_eq!(client.close_and_wait(Duration::from_secs(5)), Some(0));
}

/// #981 end to end: under 2025-06-18 (no batches) the node refuses each request of a batch with -32600, and nothing is dropped.
#[test]
fn through_the_bridge_a_batch_without_batching_is_refused_per_request() {
    let node = RealNode::start("e2e-nobatch");
    let mut client = Client::start(&node.socket);
    let id = client.request("initialize", json!({"protocolVersion":"2025-06-18"}));
    assert_eq!(
        client.answer(Duration::from_secs(5)).expect("initialize")["id"],
        id
    );
    client.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    client.send(&json!([
        {"jsonrpc":"2.0","id":40,"method":"ping"},
        {"jsonrpc":"2.0","id":41,"method":"tools/list"},
    ]));
    for id in [40, 41] {
        let e = client.answer(Duration::from_secs(5)).expect("an answer");
        assert_eq!(e["id"], id, "{e}");
        assert_eq!(e["error"]["code"], -32600, "{e}");
    }
    assert_eq!(client.close_and_wait(Duration::from_secs(5)), Some(0));
}

/// The same with the node's own endpoint, which ends as a node that stops ends it: the wait is answered once, by the node that comes
/// back, with the message that came after it.
#[test]
fn an_open_wait_gets_its_message_from_the_real_node_that_comes_back() {
    let dir = std::env::temp_dir().join(format!("agora-mbr-{}-wait", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sessions")).unwrap(); // the node's, which keeps the message numbers
    let start = || {
        let server =
            agora_node::mesh_server::MeshServer::new(&dir, agora_mesh::broker::Limits::default())
                .unwrap();
        assert!(server.reserve_ids(&dir));
        let join = |id: &str| {
            server
                .register(agora_mesh::broker::AgentInfo {
                    id: agora_core::AgentId::new(id),
                    kind: "fixture".into(),
                    node: "n".into(),
                    project: "p".into(),
                    label: id.into(),
                    worktree: String::new(),
                    state: "idle".into(),
                })
                .unwrap()
        };
        let socket = join("a1");
        join("b1");
        (server, socket)
    };
    let say = |server: &agora_node::mesh_server::MeshServer, body: &str| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        server
            .mesh()
            .lock()
            .unwrap()
            .send_message(&agora_core::AgentId::new("b1"), "a1", body, &[], None, now)
            .unwrap()
    };
    let inbox = |a: &Value| -> Vec<Value> {
        assert_eq!(a["result"]["isError"], false, "{a}");
        serde_json::from_str(a["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    let (server, socket) = start();
    let first = say(&server, "before");
    let mut client = Client::start(&socket);
    client.initialize();
    // The agent reads it: an item it was never handed comes back from below `since` too (t-15601).
    client.request("tools/call", json!({"name": "inbox", "arguments": {}}));
    let a = client.answer(Duration::from_secs(15)).expect("the inbox");
    assert!(inbox(&a).iter().any(|m| m["body"] == "before"), "{a}");
    // What the bridge answers by itself when the time is over is what the node answers.
    let id = client.request(
        "tools/call",
        json!({"name": "inbox_wait", "arguments": {"since": first, "timeout_s": 5}}),
    );
    let a = client.answer(Duration::from_secs(15)).expect("a timeout");
    let own = agora_protocol::jsonrpc::to_line(&agora_mesh::mcp::waited_out(&json!(id)));
    assert_eq!(a, serde_json::from_str::<Value>(&own).unwrap());

    let open = client.request(
        "tools/call",
        json!({"name": "inbox_wait", "arguments": {"since": first, "timeout_s": 120}}),
    );
    std::thread::sleep(Duration::from_millis(700));
    drop(server);
    assert!(
        client.answer(Duration::from_millis(1500)).is_none(),
        "answered while the node was away"
    );
    let (server, again) = start();
    assert_eq!(socket, again);
    let second = say(&server, "after");
    let a = client.answer(Duration::from_secs(10)).expect("the message");
    assert_eq!(a["id"], open, "{a}");
    let got = inbox(&a);
    assert!(
        got.iter()
            .any(|m| m["message_id"] == second.as_str() && m["body"] == "after"),
        "{got:?}"
    );
    assert!(got.iter().all(|m| m["message_id"] != first.as_str()));
    assert_eq!(client.close_and_wait(Duration::from_secs(5)), Some(0));
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}
