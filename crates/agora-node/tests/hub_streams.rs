//! What a node accepts from its hub on a dynamic stream (protocol.md, terminal relay): only a command that opens a stream, and
//! that one under the same grant rules as on stream 1 (ADR-0041). Driven by a fake hub over plain WebSocket against a real node.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::uplink_client::{spawn, HubLink, UplinkHandle};
use agora_protocol::frame::{kinds, STREAM_COMMANDS, STREAM_CONTROL};
use agora_protocol::v1::{
    self, command_ok::Result as Ok_, command_request::Command as Cmd, command_response,
    CommandRequest, CommandResponse,
};
use agora_protocol::Frame;
use prost::Message;

fn git(dir: &Path, args: &[&str]) {
    assert!(std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .status()
        .unwrap()
        .success());
}

struct Env {
    dir: PathBuf,
    repo: PathBuf,
    /// Written by the `stub` kind's program each time it starts.
    marker: PathBuf,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn env(name: &str, policy: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("agora-dyn-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("plain.toml"),
        "kind = \"plain\"\ndisplay_name = \"Plain\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
    )
    .unwrap();
    let marker = dir.join("STARTED");
    std::fs::write(
        manifests.join("stub.toml"),
        format!(
            "kind = \"stub\"\ndisplay_name = \"Stub\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\", \"-c\", \"echo x >> \\\"$0\\\"; exec sleep 30\", {:?}]\n",
            marker.to_string_lossy()
        ),
    )
    .unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("policy"), format!("signed_commands = {policy}\n")).unwrap();
    Env { dir, repo, marker }
}

fn node(e: &Env) -> Node {
    Node::start(&NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: e.dir.join("c.sock"),
        data_dir: e.dir.join("data"),
        worktree_root: e.dir.join("wt"),
        manifests_dir: fake_agent_bin::guarded_manifests(e.dir.join("manifests")),
        projects: vec![e.repo.clone()],
        limits: Default::default(),
    })
    .expect("start node")
}

fn frame(stream_id: u32, kind: u8, payload: Vec<u8>) -> Frame {
    Frame {
        stream_id,
        kind,
        seq: None,
        payload,
    }
}

fn req(id: &str, cmd: Cmd) -> CommandRequest {
    CommandRequest {
        request_id: id.into(),
        command: Some(cmd),
        ..Default::default()
    }
}

/// `ok`, or the error code with its `field` when it names one (`protocol.invalid_message/stream_id`).
fn outcome(r: &CommandResponse) -> String {
    match &r.result {
        Some(command_response::Result::Ok(_)) => "ok".into(),
        Some(command_response::Result::Err(e)) => {
            match e.params.get("field").and_then(|p| p.value.as_ref()) {
                Some(v1::param_value::Value::Str(f)) => format!("{}/{f}", e.code),
                _ => e.code.clone(),
            }
        }
        None => "none".into(),
    }
}

/// What the fake hub saw: each request's outcome by id, and the frame kinds that came on each dynamic stream.
struct Seen {
    answers: HashMap<String, String>,
    handoffs: HashMap<String, v1::TaskHandoffReceipt>,
    streams: HashMap<u32, Vec<u8>>,
    /// How long the node's uplink took to stop once the hub was done.
    stopped_in: Duration,
}

/// One thing the fake hub does: send a request on a stream and wait for its answer, close a stream (kind 255), or send a frame that
/// has no answer (stream, kind, payload).
// Test-only, a few per test: the size of a request is no concern here.
#[allow(clippy::large_enum_variant)]
enum Step {
    Ask(u32, CommandRequest),
    Close(u32),
    Send(u32, u8, Vec<u8>),
}

/// Plays a hub: takes the node's connection, sends each `(stream, request)` once the previous one was answered, then keeps reading
/// until `done` holds for what came and half a second more (or a deadline passes).
fn hub(
    n: &Node,
    socket: &Path,
    script: Vec<(u32, CommandRequest)>,
    done: impl Fn(&Seen) -> bool,
) -> Seen {
    let steps = script.into_iter().map(|(s, r)| Step::Ask(s, r)).collect();
    hub_steps(n, socket, steps, done)
}

fn hub_steps(n: &Node, socket: &Path, script: Vec<Step>, done: impl Fn(&Seen) -> bool) -> Seen {
    hub_test(n, socket, script, false, done)
}

fn hub_test(
    n: &Node,
    socket: &Path,
    script: Vec<Step>,
    handoffs: bool,
    done: impl Fn(&Seen) -> bool,
) -> Seen {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let l = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let port = l.local_addr().unwrap().port();
    let uplink: UplinkHandle = spawn(
        Arc::clone(&n.events),
        HubLink {
            shared: None,
            mesh_out: None,
            url: format!("ws://127.0.0.1:{port}"),
            ca_pem: String::new(),
            cert_pem: String::new(),
            key_pem: String::new(),
            commands: Some(socket.to_path_buf()),
            grants: Some(Arc::clone(&n.grants)),
            mesh: handoffs.then(|| Arc::clone(&n.mesh)),
            devices: None,
            state_dir: None,
            certs: None,
            spawner: None,
            holder_confined: None,
        },
    )
    .unwrap();
    let mut seen = rt.block_on(async move {
        let (s, _) = l.accept().await.unwrap();
        let mut c = agora_protocol::ws::accept(s).await.unwrap();
        let hello = c.recv().await.unwrap().unwrap();
        assert_eq!(hello.kind, kinds::HELLO);
        let caps = if handoffs {
            let hello = v1::Hello::decode(hello.payload.as_slice()).unwrap();
            let cap = agora_protocol::handshake::TASK_HANDOFF_V1;
            assert!(hello.capabilities.iter().any(|c| c == cap));
            // ADR-0155 (t-2125 slice 2b-3b): a node whose mesh writes teams offers them.
            let teams = agora_protocol::handshake::TEAM_V1;
            assert!(hello.capabilities.iter().any(|c| c == teams));
            vec![cap.to_string()]
        } else {
            Vec::new()
        };
        let welcome = v1::Welcome {
            chosen_generation: 1,
            capabilities: caps,
            ..Default::default()
        };
        c.send(&frame(
            STREAM_CONTROL,
            kinds::WELCOME,
            welcome.encode_to_vec(),
        ))
        .await
        .unwrap();
        loop {
            let f = c.recv().await.unwrap().unwrap();
            if f.kind == kinds::RESUME {
                break;
            }
        }
        let ok = v1::ResumeOk { from_seq: 1 };
        c.send(&frame(STREAM_CONTROL, kinds::RESUME_OK, ok.encode_to_vec()))
            .await
            .unwrap();
        let mut seen = Seen {
            answers: HashMap::new(),
            handoffs: HashMap::new(),
            streams: HashMap::new(),
            stopped_in: Duration::ZERO,
        };
        let mut script = script.into_iter();
        let mut waiting = 0;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        // Once everything was answered and `done` holds, frames that should not come get a while longer to show up.
        let mut settled: Option<tokio::time::Instant> = None;
        loop {
            if waiting == 0 {
                match script.next() {
                    Some(Step::Ask(stream, r)) => {
                        c.send(&frame(stream, 0, r.encode_to_vec())).await.unwrap();
                        waiting = 1;
                    }
                    Some(Step::Close(stream)) => {
                        c.send(&frame(stream, 255, Vec::new())).await.unwrap();
                        // Kind 255 has no answer; a moment for the node to let the stream go before the next step.
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        continue;
                    }
                    Some(Step::Send(stream, kind, payload)) => {
                        c.send(&frame(stream, kind, payload)).await.unwrap();
                        continue;
                    }
                    None if done(&seen) => {
                        settled.get_or_insert_with(|| {
                            tokio::time::Instant::now() + Duration::from_millis(500)
                        });
                    }
                    None => {}
                }
            }
            let now = tokio::time::Instant::now();
            if now >= deadline || settled.is_some_and(|at| now >= at) {
                break;
            }
            match tokio::time::timeout(Duration::from_millis(200), c.recv()).await {
                Ok(Ok(Some(f))) if (f.stream_id, f.kind) == (STREAM_COMMANDS, 1) => {
                    let r = CommandResponse::decode(f.payload.as_slice()).unwrap();
                    seen.answers.insert(r.request_id.clone(), outcome(&r));
                    if let Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(Ok_::TaskHandoffReceipt(receipt)),
                    })) = r.result
                    {
                        seen.handoffs.insert(r.request_id, receipt);
                    }
                    waiting = 0;
                }
                Ok(Ok(Some(f))) if (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::PING) => {
                    let _ = c.send(&frame(STREAM_CONTROL, kinds::PONG, f.payload)).await;
                }
                Ok(Ok(Some(f))) if f.stream_id >= 3 => {
                    seen.streams.entry(f.stream_id).or_default().push(f.kind);
                }
                Ok(Ok(Some(_))) | Err(_) => {}
                Ok(Ok(None)) | Ok(Err(_)) => break,
            }
        }
        seen
    });
    let at = std::time::Instant::now();
    drop(uplink);
    seen.stopped_in = at.elapsed();
    seen
}

fn local_agents(socket: &Path) -> Vec<String> {
    let mut c = Client::connect(socket).unwrap();
    match c
        .call(Cmd::AgentList(v1::AgentList::default()))
        .unwrap()
        .unwrap()
        .result
    {
        Some(Ok_::AgentList(l)) => l.agents.into_iter().map(|a| a.agent_id).collect(),
        other => panic!("not an agent list: {other:?}"),
    }
}

fn start_shell(socket: &Path) -> v1::AgentStartResult {
    let mut c = Client::connect(socket).unwrap();
    match c
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "plain".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    {
        Some(Ok_::AgentStart(s)) => s,
        other => panic!("not a start: {other:?}"),
    }
}

fn stop(socket: &Path, agent_id: &str) {
    let mut c = Client::connect(socket).unwrap();
    let _ = c.call(Cmd::AgentStop(v1::AgentStop {
        agent_id: agent_id.into(),
        stop_helpers: false,
    }));
}

/// Protocol.md: a dynamic stream carries a stream-opening command and nothing else. The node holds to that itself: a command for
/// stream 1 sent on a dynamic stream is `protocol.invalid_message` and never runs, while subscriptions there work as before.
#[test]
fn a_node_takes_only_stream_opening_commands_on_a_dynamic_stream() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let e = env("allow", "agent.start, agent.launch");
    let n = node(&e);
    let socket = e.dir.join("c.sock");
    let shell = start_shell(&socket);
    // A launch that the node would carry out if it ran: the folder's real project id, as the window sends it.
    let project_id = {
        let mut c = Client::connect(&socket).unwrap();
        match c
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: e.repo.to_string_lossy().into_owned(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::DirectoryInfo(d)) => d.project_id,
            other => panic!("not a directory: {other:?}"),
        }
    };

    let start = || {
        Cmd::AgentStart(v1::AgentStart {
            kind: "stub".into(),
            ..Default::default()
        })
    };
    let script = vec![
        // On stream 1 the policy asks for a grant.
        (STREAM_COMMANDS, req("cmd", start())),
        // A command that opens a stream needs one of its own.
        (
            STREAM_COMMANDS,
            req(
                "cmd-term",
                Cmd::TerminalSubscribe(v1::TerminalSubscribe {
                    terminal_id: shell.terminal_id.clone(),
                    ..Default::default()
                }),
            ),
        ),
        (
            STREAM_COMMANDS,
            req(
                "cmd-preview",
                Cmd::PreviewConnect(v1::PreviewConnect {
                    forward_id: "f".into(),
                }),
            ),
        ),
        (3, req("dyn-start", start())),
        (
            5,
            req(
                "dyn-launch",
                Cmd::AgentLaunch(v1::AgentLaunch {
                    kind: "stub".into(),
                    path: e.repo.to_string_lossy().into_owned(),
                    project_id: project_id.clone(),
                    ..Default::default()
                }),
            ),
        ),
        (
            7,
            req(
                "dyn-stop",
                Cmd::AgentStop(v1::AgentStop {
                    agent_id: shell.agent_id.clone(),
                    stop_helpers: false,
                }),
            ),
        ),
        (
            9,
            req(
                "dyn-auth",
                Cmd::ControlAuth(v1::ControlAuth {
                    token: "guess".into(),
                }),
            ),
        ),
        (
            11,
            CommandRequest {
                request_id: "dyn-empty".into(),
                ..Default::default()
            },
        ),
        (
            13,
            req(
                "term",
                Cmd::TerminalSubscribe(v1::TerminalSubscribe {
                    terminal_id: shell.terminal_id.clone(),
                    format: "terminal.raw".into(),
                    history_lines: 0,
                }),
            ),
        ),
        (
            15,
            req(
                "chat",
                Cmd::ChatSubscribe(v1::ChatSubscribe {
                    agent_id: shell.agent_id.clone(),
                }),
            ),
        ),
        (
            17,
            req(
                "preview",
                Cmd::PreviewConnect(v1::PreviewConnect {
                    forward_id: "f".into(),
                }),
            ),
        ),
    ];
    let seen = hub(&n, &socket, script, |s| {
        s.streams.get(&13).is_some_and(|k| k.contains(&1))
            && s.streams.get(&15).is_some_and(|k| k.contains(&10))
    });
    let a = |id: &str| seen.answers.get(id).cloned().unwrap_or_default();
    assert_eq!(a("cmd"), "approval.grant_required", "{:?}", seen.answers);
    for id in [
        "cmd-term",
        "cmd-preview",
        "dyn-start",
        "dyn-launch",
        "dyn-stop",
        "dyn-auth",
        "dyn-empty",
    ] {
        assert_eq!(
            a(id),
            "protocol.invalid_message/stream_id",
            "{id}: {:?}",
            seen.answers
        );
    }
    for stream in [3, 5, 7, 9, 11] {
        assert!(!seen.streams.contains_key(&stream), "{:?}", seen.streams);
    }
    // The subscriptions work: a terminal snapshot (kind 1) and a chat snapshot (kind 10) on their streams.
    assert_eq!(a("term"), "ok");
    assert_eq!(a("chat"), "ok");
    assert!(
        seen.streams.get(&13).is_some_and(|k| k.contains(&1)),
        "{:?}",
        seen.streams
    );
    assert!(
        seen.streams.get(&15).is_some_and(|k| k.contains(&10)),
        "{:?}",
        seen.streams
    );
    // A preview stream is allowed there (ADR-0088); this node has no forward by that id.
    assert_eq!(a("preview"), "preview.unknown");

    std::thread::sleep(Duration::from_millis(500));
    assert!(!e.marker.exists(), "the stub ran");
    assert_eq!(local_agents(&socket), vec![shell.agent_id.clone()]);
    stop(&socket, &shell.agent_id);
}

/// ADR-0041: a subscription the policy lists needs a live grant on a dynamic stream, as it does on stream 1.
#[test]
fn a_listed_subscription_needs_a_grant_on_a_dynamic_stream_too() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let e = env("gate", "terminal.subscribe, chat.subscribe");
    let n = node(&e);
    let socket = e.dir.join("c.sock");
    let shell = start_shell(&socket);
    let term = || {
        Cmd::TerminalSubscribe(v1::TerminalSubscribe {
            terminal_id: shell.terminal_id.clone(),
            format: "terminal.raw".into(),
            history_lines: 0,
        })
    };
    let script = vec![
        (3, req("term", term())),
        (
            5,
            req(
                "chat",
                Cmd::ChatSubscribe(v1::ChatSubscribe {
                    agent_id: shell.agent_id.clone(),
                }),
            ),
        ),
    ];
    let seen = hub(&n, &socket, script, |_| true);
    assert_eq!(
        seen.answers.get("term").map(String::as_str),
        Some("approval.grant_required"),
        "{:?}",
        seen.answers
    );
    assert_eq!(
        seen.answers.get("chat").map(String::as_str),
        Some("approval.grant_required"),
        "{:?}",
        seen.answers
    );
    assert!(seen.streams.is_empty(), "{:?}", seen.streams);
    stop(&socket, &shell.agent_id);
}

/// ADR-0109: until this node keeps a durable handoff inbox, the hub's delivery is refused as a missing capability where the hub's
/// commands enter, before a `signed_commands` line that covers it (`mesh.*`) could ask for a grant on it.
#[test]
fn a_handoff_delivery_is_refused_before_the_signed_command_policy() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let e = env("handoff", "mesh.*");
    let n = node(&e);
    let socket = e.dir.join("c.sock");
    let script = vec![(
        STREAM_COMMANDS,
        req(
            "handoff",
            Cmd::DeliverTaskHandoff(v1::DeliverTaskHandoff::default()),
        ),
    )];
    let seen = hub(&n, &socket, script, |_| true);
    assert_eq!(
        seen.answers.get("handoff").map(String::as_str),
        Some("protocol.capability_missing"),
        "{:?}",
        seen.answers
    );
}

/// A message another node's agent sent, as the hub hands it over (ADR-0031): `origin` is the sending node, from its certificate.
fn mesh_post(id: &str, origin: &str, to: &str, body: &str) -> Step {
    Step::Ask(
        STREAM_COMMANDS,
        req(
            id,
            Cmd::MeshPost(v1::MeshPost {
                origin: origin.into(),
                from_agent: "agent-9".into(),
                to: to.into(),
                body: body.into(),
                ..Default::default()
            }),
        ),
    )
}

/// `agent_id`'s inbox without presence notices: each message's node and body.
fn inbox_of(n: &Node, agent_id: &str) -> Vec<(String, String)> {
    let broker = n.mesh.mesh();
    let inbox = broker
        .lock()
        .unwrap()
        .inbox(&agora_core::AgentId::new(agent_id), None, 50)
        .unwrap();
    inbox
        .iter()
        .filter(|m| m.kind != "presence")
        .map(|m| (m.provenance.node.clone(), m.body.clone()))
        .collect()
}

/// t-3086 (threat model T13): the hub's `MeshPost` is delivered where the hub's commands enter, as from the node the hub named; one
/// that names no origin is refused.
#[test]
fn the_hub_link_delivers_a_mesh_post_from_another_node() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let e = env("meshpost", "agent.start");
    let n = node(&e);
    let socket = e.dir.join("c.sock");
    let shell = start_shell(&socket);
    let to = shell.agent_id.as_str();
    let seen = hub_test(
        &n,
        &socket,
        vec![
            mesh_post("post", "desk", to, "from another machine"),
            mesh_post("blank", "", to, "no origin"),
        ],
        true,
        |s| s.answers.len() == 2,
    );
    assert_eq!(seen.answers["post"], "ok", "{:?}", seen.answers);
    assert_eq!(seen.answers["blank"], "protocol.invalid_message/origin");
    let inbox = inbox_of(&n, to);
    assert_eq!(inbox.len(), 1, "{inbox:?}");
    assert_eq!(inbox[0].0, "desk", "{inbox:?}");
    assert_eq!(inbox[0].1, "from another machine");
    stop(&socket, to);
}

/// ADR-0041: a `signed_commands` line that lists `mesh.post` still gates the hub's post where it now enters: without a live grant it
/// reaches no inbox.
#[test]
fn a_mesh_post_under_signed_commands_needs_a_grant() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let e = env("meshpost-gated", "mesh.post");
    let n = node(&e);
    let socket = e.dir.join("c.sock");
    let shell = start_shell(&socket);
    let to = shell.agent_id.as_str();
    let seen = hub_test(
        &n,
        &socket,
        vec![mesh_post("post", "desk", to, "ungranted")],
        true,
        |s| s.answers.len() == 1,
    );
    assert_eq!(
        seen.answers["post"], "approval.grant_required",
        "{:?}",
        seen.answers
    );
    assert!(inbox_of(&n, to).is_empty());
    stop(&socket, to);
}

/// t-3086 (threat model T13): the local control socket refuses a `MeshPost` with a stable code, whatever origin it names, so no
/// process of this node's user can post as the hub (`hub/board`, `hub/quota`) or as another node's agent.
#[test]
fn the_control_socket_refuses_a_mesh_post() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let e = env("meshpost-local", "agent.start");
    let n = node(&e);
    let socket = e.dir.join("c.sock");
    let shell = start_shell(&socket);
    let mut c = Client::connect(&socket).unwrap();
    for origin in ["hub/board", "hub/quota", "desk", ""] {
        let refused = c
            .call(Cmd::MeshPost(v1::MeshPost {
                origin: origin.into(),
                to: shell.agent_id.clone(),
                body: "forged".into(),
                ..Default::default()
            }))
            .unwrap()
            .expect_err("the local socket took a MeshPost");
        assert_eq!(refused.code, "protocol.capability_missing", "{origin}");
        assert_eq!(
            refused
                .params
                .get("capability")
                .and_then(|p| p.value.as_ref()),
            Some(&v1::param_value::Value::Str("mesh.post.local".into())),
            "{origin}"
        );
    }
    assert!(inbox_of(&n, &shell.agent_id).is_empty());
    stop(&socket, &shell.agent_id);
}

/// The run the node announced for `agent_id`, newest last.
fn announced_runs(n: &Node, agent_id: &str) -> Vec<v1::AgentStarted> {
    n.events
        .events_after(0)
        .into_iter()
        .filter_map(|e| match e.body {
            Some(v1::event::Body::AgentStarted(a)) if a.agent_id == agent_id => Some(a),
            _ => None,
        })
        .collect()
}

/// A small delivery for the shell's current run, valid for a day.
fn handoff_for(n: &Node, agent_id: &str, delivery_id: u8) -> v1::DeliverTaskHandoff {
    let started = announced_runs(n, agent_id)
        .pop()
        .expect("the shell's run was announced");
    assert_eq!(started.run_id.len(), 16);
    v1::DeliverTaskHandoff {
        delivery_id: vec![delivery_id; 16],
        receiver_run_id: started.run_id,
        agent_id: agent_id.into(),
        project_id: started.project_id,
        task_id: "t-1".into(),
        summary: "test delivery".into(),
        valid_until_ms: agora_node::grants::now_ms() + 86_400_000,
        sender_node: "sender".into(),
        sender_agent_id: "agent-2".into(),
        ..Default::default()
    }
}

fn deliver(id: &str, delivery: v1::DeliverTaskHandoff) -> Step {
    Step::Ask(STREAM_COMMANDS, req(id, Cmd::DeliverTaskHandoff(delivery)))
}

fn handoffs_in(n: &Node, agent_id: &str) -> usize {
    let broker = n.mesh.mesh();
    let inbox = broker
        .lock()
        .unwrap()
        .inbox(&agora_core::AgentId::new(agent_id), None, 10)
        .unwrap();
    inbox.iter().filter(|m| m.kind == "handoff").count()
}

fn handoff_files(e: &Env) -> usize {
    std::fs::read_dir(e.dir.join("data").join("handoffs"))
        .map(|d| {
            d.filter(|f| {
                f.as_ref()
                    .is_ok_and(|f| f.path().extension().is_some_and(|x| x == "handoff"))
            })
            .count()
        })
        .unwrap_or(0)
}

/// ADR-0041 and ADR-0020: a `signed_commands` line that covers `mesh.task_handoff.v1` (here `mesh.*`) gates the hub's durable
/// delivery as it gates a routed `mesh.post`. Without a live grant the delivery is refused before anything is stored.
#[test]
fn a_negotiated_handoff_under_signed_commands_needs_a_grant() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let e = env("durable-gated", "mesh.*");
    let n = node(&e);
    let socket = e.dir.join("c.sock");
    let shell = start_shell(&socket);
    let delivery = handoff_for(&n, &shell.agent_id, 4);
    let seen = hub_test(
        &n,
        &socket,
        vec![
            deliver("first", delivery.clone()),
            deliver("retry", delivery),
        ],
        true,
        |_| true,
    );
    assert_eq!(seen.answers["first"], "approval.grant_required");
    assert_eq!(seen.answers["retry"], "approval.grant_required");
    assert!(seen.handoffs.is_empty(), "{:?}", seen.handoffs);
    assert_eq!(handoffs_in(&n, &shell.agent_id), 0);
    assert_eq!(handoff_files(&e), 0);
    stop(&socket, &shell.agent_id);
}

/// With a live grant for it, the same policy lets the delivery through: one receipt for the addressed run, the same one for an
/// identical retry, and a delivery naming another run is refused. Once the grant is gone (#1194 review, ADR-0109 decisions 3 and 4),
/// an identical retry still gets its receipt, while a new delivery, or one that reuses the id with other content, is refused.
#[test]
fn a_negotiated_handoff_returns_one_receipt_and_rejects_a_different_run() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let e = env("durable", "mesh.task_handoff.v1");
    let owner = Owner::new(&e);
    let n = node(&e);
    let socket = e.dir.join("c.sock");
    let shell = start_shell(&socket);
    let delivery = handoff_for(&n, &shell.agent_id, 4);
    let mut wrong = delivery.clone();
    wrong.delivery_id = vec![5; 16];
    wrong.receiver_run_id[0] ^= 1;
    let mut other = delivery.clone();
    other.delivery_id = vec![6; 16];
    let mut changed = delivery.clone();
    changed.summary = "other text".into();
    let seen = hub_test(
        &n,
        &socket,
        vec![
            deliver("ungranted", delivery.clone()),
            Step::Ask(
                STREAM_COMMANDS,
                owner.grant("g-handoff", "node", &["mesh.task_handoff.v1"]),
            ),
            deliver("wrong", wrong),
            deliver("first", delivery.clone()),
            deliver("retry", delivery.clone()),
            Step::Ask(
                STREAM_COMMANDS,
                req(
                    "revoke",
                    Cmd::GrantRevoke(v1::GrantRevoke {
                        grant_id: "g-handoff".into(),
                    }),
                ),
            ),
            deliver("retry-after", delivery.clone()),
            deliver("other-after", other),
            deliver("changed-after", changed),
        ],
        true,
        |_| true,
    );
    assert_eq!(seen.answers["revoke"], "ok");
    assert_eq!(seen.handoffs["retry-after"], seen.handoffs["first"]);
    assert_eq!(seen.answers["other-after"], "approval.grant_required");
    assert_eq!(seen.answers["changed-after"], "approval.grant_required");
    assert_eq!(seen.answers["ungranted"], "approval.grant_required");
    assert_eq!(seen.answers["g-handoff"], "ok");
    assert_eq!(seen.answers["wrong"], "mesh.recipient_unknown");
    assert_eq!(seen.handoffs["first"].delivery_id, delivery.delivery_id);
    assert_eq!(
        seen.handoffs["first"].receiver_run_id,
        delivery.receiver_run_id
    );
    assert_eq!(seen.handoffs["first"], seen.handoffs["retry"]);
    // Flaky once under load (follow-ups): the receipt is answered only after the record is stored and published, so a count other
    // than 1 means the inbox was bound again (the run hook: the shell ended, or another run). Say what the node announced.
    let count = handoffs_in(&n, &shell.agent_id);
    assert_eq!(
        count,
        1,
        "handoffs in the inbox; files {}; the shell's events: {:?}",
        handoff_files(&e),
        agent_events(&n, &shell.agent_id)
    );
    assert_eq!(handoff_files(&e), 1);
    stop(&socket, &shell.agent_id);
}

/// The kinds of the node's events about `agent_id`, in order (for a failure's message).
fn agent_events(n: &Node, agent_id: &str) -> Vec<String> {
    n.events
        .events_after(0)
        .into_iter()
        .filter_map(|e| {
            let body = e.body?;
            let text = format!("{body:?}");
            text.contains(&format!("{agent_id:?}"))
                .then(|| text.split(['(', ' ']).next().unwrap_or("").to_string())
        })
        .collect()
}

/// ADR-0109: a restart after a crash starts a new process, so the supervisor gives it a new run identity through the node's own run
/// hook. The replacement cannot see the earlier run's entry or take a delivery for that run; an identical retry still gets its
/// receipt.
#[test]
fn a_restarted_agent_gets_a_new_run_that_cannot_see_the_old_handoff() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let e = env("durable-restart", "agent.launch");
    let n = node(&e);
    let socket = e.dir.join("c.sock");
    let shell = start_shell(&socket);
    let old = handoff_for(&n, &shell.agent_id, 6);
    let seen = hub_test(&n, &socket, vec![deliver("old", old.clone())], true, |_| {
        true
    });
    let receipt = seen.handoffs["old"].clone();
    assert_eq!(handoffs_in(&n, &shell.agent_id), 1);

    // The shell exits with a failing code; the supervisor starts it again after its back-off.
    let mut c = Client::connect(&socket).unwrap();
    c.call(Cmd::TerminalInput(v1::TerminalInput {
        terminal_id: shell.terminal_id.clone(),
        data: b"exit 3\n".to_vec(),
    }))
    .unwrap()
    .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let new_run = loop {
        let run = announced_runs(&n, &shell.agent_id).pop().unwrap().run_id;
        if run != old.receiver_run_id {
            break run;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the shell was not restarted"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(new_run.len(), 16);
    assert_eq!(handoffs_in(&n, &shell.agent_id), 0);

    let mut stale = old.clone();
    stale.delivery_id = vec![7; 16];
    let fresh = handoff_for(&n, &shell.agent_id, 8);
    assert_eq!(fresh.receiver_run_id, new_run);
    let seen = hub_test(
        &n,
        &socket,
        vec![
            deliver("stale", stale),
            deliver("retry", old),
            deliver("fresh", fresh),
        ],
        true,
        |_| true,
    );
    assert_eq!(seen.answers["stale"], "mesh.recipient_unknown");
    assert_eq!(seen.handoffs["retry"], receipt);
    assert_eq!(seen.answers["fresh"], "ok");
    assert_eq!(handoffs_in(&n, &shell.agent_id), 1);
    stop(&socket, &shell.agent_id);
}

/// ADR-0109: a resume after the node restarts starts a new process, so it gets a new run identity. The resumed agent cannot see the
/// earlier run's entry, which the reopened store keeps for its receipt, or take a delivery for that run.
#[test]
fn a_resumed_agent_gets_a_new_run_that_cannot_see_the_old_handoff() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let e = env("durable-resume", "agent.launch");
    let socket = e.dir.join("c.sock");
    let n = node(&e);
    let shell = start_shell(&socket);
    let old = handoff_for(&n, &shell.agent_id, 6);
    let seen = hub_test(&n, &socket, vec![deliver("old", old.clone())], true, |_| {
        true
    });
    let receipt = seen.handoffs["old"].clone();
    // The machine stops: the node goes and its agent ends with it. A new node starts on the same data folder.
    drop(n);
    let n = node(&e);
    let mut c = Client::connect(&socket).unwrap();
    match c
        .call(Cmd::AgentResume(v1::AgentResume {
            agent_id: shell.agent_id.clone(),
            new_session: true,
            authorization: None,
        }))
        .unwrap()
        .unwrap()
        .result
    {
        Some(Ok_::AgentLaunch(r)) => assert_eq!(r.agent_id, shell.agent_id),
        other => panic!("not a resume: {other:?}"),
    }
    let new_run = announced_runs(&n, &shell.agent_id).pop().unwrap().run_id;
    assert_eq!(new_run.len(), 16);
    assert_ne!(new_run, old.receiver_run_id, "a resume is a new run");
    assert_eq!(handoffs_in(&n, &shell.agent_id), 0);

    let mut stale = old.clone();
    stale.delivery_id = vec![7; 16];
    let fresh = handoff_for(&n, &shell.agent_id, 8);
    assert_eq!(fresh.receiver_run_id, new_run);
    let seen = hub_test(
        &n,
        &socket,
        vec![
            deliver("stale", stale),
            deliver("retry", old),
            deliver("fresh", fresh),
        ],
        true,
        |_| true,
    );
    assert_eq!(seen.answers["stale"], "mesh.recipient_unknown");
    assert_eq!(seen.handoffs["retry"], receipt);
    assert_eq!(seen.answers["fresh"], "ok");
    assert_eq!(handoffs_in(&n, &shell.agent_id), 1);
    stop(&socket, &shell.agent_id);
}

/// The control socket holds to the same rule for a local client: a command that is not a subscription on a dynamic stream is
/// refused there, and a chat subscription on stream 1 too (it needs a stream of its own).
#[test]
fn the_control_socket_refuses_a_misplaced_command() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let e = env("local", "agent.start");
    let _n = node(&e);
    let socket = e.dir.join("c.sock");
    let shell = start_shell(&socket);
    let mut c = Client::connect(&socket).unwrap();
    let code = |r: std::io::Result<Result<v1::CommandOk, v1::ErrorInfo>>| match r.unwrap() {
        Ok(_) => "ok".to_string(),
        Err(e) => e.code,
    };
    assert_eq!(
        code(c.call_on(
            3,
            Cmd::AgentStart(v1::AgentStart {
                kind: "stub".into(),
                ..Default::default()
            })
        )),
        "protocol.invalid_message"
    );
    assert_eq!(
        code(c.call_on(
            4,
            Cmd::AgentStop(v1::AgentStop {
                agent_id: shell.agent_id.clone(),
                stop_helpers: false,
            })
        )),
        "protocol.invalid_message"
    );
    assert_eq!(
        code(c.call(Cmd::ChatSubscribe(v1::ChatSubscribe {
            agent_id: shell.agent_id.clone(),
        }))),
        "protocol.invalid_message"
    );
    assert_eq!(
        code(c.call_on(
            5,
            Cmd::ChatSubscribe(v1::ChatSubscribe {
                agent_id: shell.agent_id.clone(),
            })
        )),
        "ok"
    );
    assert_eq!(
        code(c.call(Cmd::PreviewConnect(v1::PreviewConnect {
            forward_id: "f".into(),
        }))),
        "protocol.invalid_message"
    );
    // A request with no command on a dynamic stream is refused for the stream, before anything looks at the command.
    let empty = CommandRequest {
        request_id: "empty".into(),
        ..Default::default()
    };
    let r = c.request_on(6, &empty, Duration::from_secs(10)).unwrap();
    assert_eq!(outcome(&r), "protocol.invalid_message/stream_id");
    // `ControlAuth` only proves the connection, so a local client may send it on any stream (an empty token when the node asks for
    // none).
    let token =
        agora_node::control_token::read_token(&agora_node::control_token::token_path(&socket))
            .unwrap_or_default();
    assert_eq!(
        code(c.call_on(7, Cmd::ControlAuth(v1::ControlAuth { token }))),
        "ok"
    );
    std::thread::sleep(Duration::from_millis(500));
    assert!(!e.marker.exists(), "the stub ran");
    assert_eq!(local_agents(&socket), vec![shell.agent_id.clone()]);
    stop(&socket, &shell.agent_id);
}

/// A device the node trusts, and grants it signs for this node (ADR-0041).
struct Owner(ring::signature::EcdsaKeyPair);

impl Owner {
    fn new(e: &Env) -> Self {
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
            .unwrap();
        let hex: String = key
            .public_key()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        std::fs::write(
            e.dir
                .join("data")
                .join(agora_node::approvals::TRUSTED_DEVICES_FILE),
            format!("owner {hex}\n"),
        )
        .unwrap();
        Owner(key)
    }

    fn grant(&self, id: &str, scope: &str, commands: &[&str]) -> CommandRequest {
        let commands: Vec<String> = commands.iter().map(|c| (*c).to_string()).collect();
        let expires = agora_node::grants::now_ms() + 3_600_000;
        let message = agora_node::grants::signed_message("laptop", id, scope, &commands, expires);
        let signature = self
            .0
            .sign(&ring::rand::SystemRandom::new(), &message)
            .unwrap()
            .as_ref()
            .to_vec();
        req(
            id,
            Cmd::GrantCreate(v1::GrantCreate {
                grant_id: id.into(),
                scope: scope.into(),
                commands,
                expires_at_ms: expires,
                signer_device_id: "owner".into(),
                signature,
            }),
        )
    }
}

fn watch(id: &str, terminal_id: &str) -> CommandRequest {
    req(
        id,
        Cmd::TerminalSubscribe(v1::TerminalSubscribe {
            terminal_id: terminal_id.into(),
            format: "terminal.raw".into(),
            history_lines: 0,
        }),
    )
}

fn follow(id: &str, agent_id: &str) -> CommandRequest {
    req(
        id,
        Cmd::ChatSubscribe(v1::ChatSubscribe {
            agent_id: agent_id.into(),
        }),
    )
}

/// ADR-0041: watching names its agent, so a grant for that agent lets a window watch it (and no other), and a machine-wide grant
/// still covers every agent.
#[test]
fn a_grant_for_one_agent_lets_a_window_watch_that_agent_only() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let e = env("scope", "terminal.*, chat.subscribe");
    let owner = Owner::new(&e);
    let n = node(&e);
    let socket = e.dir.join("c.sock");
    let (a, b) = (start_shell(&socket), start_shell(&socket));
    let script = vec![
        (
            STREAM_COMMANDS,
            owner.grant(
                "g-agent",
                &format!("agent:{}", a.agent_id),
                &["terminal.*", "chat.subscribe"],
            ),
        ),
        (3, watch("term-a", &a.terminal_id)),
        (5, watch("term-b", &b.terminal_id)),
        (7, follow("chat-a", &a.agent_id)),
        (9, follow("chat-b", &b.agent_id)),
        (
            STREAM_COMMANDS,
            owner.grant("g-node", "node", &["terminal.subscribe"]),
        ),
        (11, watch("term-b-node", &b.terminal_id)),
    ];
    let seen = hub(&n, &socket, script, |s| {
        [(3, 1), (7, 10), (11, 1)]
            .iter()
            .all(|(st, k)| s.streams.get(st).is_some_and(|ks| ks.contains(k)))
    });
    let got = |id: &str| seen.answers.get(id).cloned().unwrap_or_default();
    for id in ["g-agent", "term-a", "chat-a", "g-node", "term-b-node"] {
        assert_eq!(got(id), "ok", "{id}: {:?}", seen.answers);
    }
    for id in ["term-b", "chat-b"] {
        assert_eq!(
            got(id),
            "approval.grant_required",
            "{id}: {:?}",
            seen.answers
        );
    }
    assert!(
        seen.streams.get(&3).is_some_and(|k| k.contains(&1)),
        "{:?}",
        seen.streams
    );
    assert!(
        seen.streams.get(&7).is_some_and(|k| k.contains(&10)),
        "{:?}",
        seen.streams
    );
    assert!(
        seen.streams.get(&11).is_some_and(|k| k.contains(&1)),
        "{:?}",
        seen.streams
    );
    assert!(
        !seen.streams.contains_key(&5) && !seen.streams.contains_key(&9),
        "{:?}",
        seen.streams
    );
    stop(&socket, &a.agent_id);
    stop(&socket, &b.agent_id);
}

/// A stream the node has open takes no second subscription (it would take the first one's place and leave it running); once closed,
/// or refused, the stream may be used again.
#[test]
fn a_second_subscription_on_an_open_stream_is_refused() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let e = env("again", "chat.subscribe");
    let n = node(&e);
    let socket = e.dir.join("c.sock");
    let a = start_shell(&socket);
    let steps = vec![
        Step::Ask(3, watch("first", &a.terminal_id)),
        Step::Ask(3, watch("again", &a.terminal_id)),
        Step::Ask(3, follow("again-chat", &a.agent_id)),
        Step::Close(3),
        Step::Ask(3, watch("reopened", &a.terminal_id)),
        // Refused for want of a grant: the stream is not kept.
        Step::Ask(5, follow("refused", &a.agent_id)),
        Step::Ask(5, watch("after-refusal", &a.terminal_id)),
    ];
    let seen = hub_steps(&n, &socket, steps, |s| {
        s.streams
            .get(&3)
            .is_some_and(|k| k.iter().filter(|&&x| x == 1).count() >= 2)
            && s.streams.get(&5).is_some_and(|k| k.contains(&1))
    });
    let got = |id: &str| seen.answers.get(id).cloned().unwrap_or_default();
    assert_eq!(got("first"), "ok", "{:?}", seen.answers);
    assert_eq!(
        got("again"),
        "protocol.invalid_message/stream_id",
        "{:?}",
        seen.answers
    );
    assert_eq!(
        got("again-chat"),
        "protocol.invalid_message/stream_id",
        "{:?}",
        seen.answers
    );
    assert_eq!(got("reopened"), "ok", "{:?}", seen.answers);
    assert_eq!(
        got("refused"),
        "approval.grant_required",
        "{:?}",
        seen.answers
    );
    assert_eq!(got("after-refusal"), "ok", "{:?}", seen.answers);
    // Every relay stopped with the connection: none was left behind to hold it up.
    assert!(
        seen.stopped_in < Duration::from_secs(5),
        "{:?}",
        seen.stopped_in
    );
    stop(&socket, &a.agent_id);
}

/// ADR-0100 Amendment A (t-4606): kind 5 from the hub on a stream that watches a terminal reaches the node's subscription, which
/// sends the screen again (a second kind 1, then its kind 2); kind 5 on a stream that watches nothing gets nothing back.
#[test]
fn a_repaint_the_hub_passes_on_reaches_the_watched_terminal() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let e = env("repaint", "agent.start, agent.launch");
    let n = node(&e);
    let socket = e.dir.join("c.sock");
    let shell = start_shell(&socket);
    let repaint = kinds::TERMINAL_REPAINT;
    let ask = v1::TerminalRepaint::default().encode_to_vec();
    let script = vec![
        Step::Ask(3, watch("term", &shell.terminal_id)),
        Step::Send(5, repaint, ask.clone()),
        Step::Send(3, repaint, ask),
    ];
    let screens = |s: &Seen| {
        s.streams
            .get(&3)
            .map_or(0, |k| k.iter().filter(|&&k| k == 1).count())
    };
    let seen = hub_steps(&n, &socket, script, |s| screens(s) >= 2);
    assert_eq!(
        seen.answers.get("term").map(String::as_str),
        Some("ok"),
        "{:?}",
        seen.answers
    );
    let kinds3 = seen.streams.get(&3).cloned().unwrap_or_default();
    assert_eq!(screens(&seen), 2, "{kinds3:?}");
    // Each screen is followed by its size.
    let last = kinds3.iter().rposition(|&k| k == 1).unwrap();
    assert_eq!(kinds3.get(last + 1), Some(&2), "{kinds3:?}");
    assert!(!seen.streams.contains_key(&5), "{:?}", seen.streams);
    stop(&socket, &shell.agent_id);
}
