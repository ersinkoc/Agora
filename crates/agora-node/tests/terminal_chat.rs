//! ADR-0168, end to end on a real node: a terminal agent's conversation reaches its Chat view, read from the session file its usage
//! reader bound to the run. The agent is a shell that writes a session file in Claude Code's shape (with a usage line that names its
//! folder) and then appends a tool call, its result and an answer while someone follows it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use agora_node::control::{Client, KIND_CHAT_ENTRY, KIND_CHAT_SNAPSHOT};
use agora_node::daemon::{Node, NodeConfig};
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};

fn git(dir: &Path, args: &[&str]) {
    assert!(Command::new("git")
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

/// One line of the shell's script: `printf` of a JSON record (no single quote in it) appended to the session file.
fn put(json: &str) -> String {
    format!("printf '%s\\n' '{json}' >> \"$f\"; ")
}

#[test]
fn a_terminal_agents_conversation_streams_from_its_session_file() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    // As in last_reply.rs: the shell writes its own `$PWD`, which is not the native path under Git's `sh` on Windows.
    if std::path::MAIN_SEPARATOR == '\\' {
        return;
    }
    let dir: PathBuf =
        std::env::temp_dir().join(format!("agora-terminal-chat-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("myproject");
    let home = dir.join("home");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(home.join("logs/p")).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    let out = home.join("logs/p/session.jsonl");
    // The person's question and the agent's first words at once; the call, its result and the answer later, while followed.
    let script = format!(
        "d=\"$(pwd -P)\"; f='{out}'; printf '{{\"type\":\"usage\",\"cwd\":\"%s\",\"model\":\"m\",\"in\":1,\"out\":1}}\\n' \"$d\" > \"$f\"; {}{}sleep 3; {}{}{}exec sleep 600",
        put(r#"{"type":"user","userType":"external","timestamp":"2026-12-10T10:00:00.000Z","origin":{"kind":"human"},"message":{"role":"user","content":"fix the parser"}}"#),
        put(r#"{"type":"assistant","userType":"external","timestamp":"2026-12-10T10:00:01.000Z","message":{"role":"assistant","content":[{"type":"text","text":"Looking."}]}}"#),
        put(r#"{"type":"assistant","userType":"external","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"Bash","input":{"command":"ls"}}]}}"#),
        put(r#"{"type":"user","userType":"external","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"a.txt"}]}}"#),
        put(r#"{"type":"assistant","userType":"external","message":{"role":"assistant","content":[{"type":"text","text":"Fixed."}]}}"#),
        out = out.to_string_lossy()
    );
    let manifest = |kind: &str, transcript: bool| {
        format!(
            r#"
kind = "{kind}"
display_name = "Session shell"
version = "1"
min_engine = 27
[process]
launch = ["sh", "-c", {script:?}]
[usage]
source = "file"
[usage.file]
glob = "{{home}}/logs/*/*.jsonl"
format = "jsonl"
select = {{ path = "type", equals = "usage" }}
cwd = "cwd"
model = "model"
input = "in"
output = "out"
mode = "delta"
[reply]
select = {{ path = "userType", equals = "external" }}
role = "message.role"
person = "user"
agent = "assistant"
parts = "message.content"
time = "timestamp"
{transcript}"#,
            transcript = if transcript {
                "[transcript]\nformat = \"claude-code.jsonl.v1\"\n"
            } else {
                ""
            }
        )
    };
    std::fs::write(manifests.join("ccsh.toml"), manifest("ccsh", true)).unwrap();
    std::fs::write(manifests.join("plainsh.toml"), manifest("plainsh", false)).unwrap();
    std::env::set_var("HOME", &home);
    let n = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-test".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("worktrees"),
        manifests_dir: manifests,
        projects: vec![repo],
        limits: NodeLimits::default(),
    })
    .unwrap();
    let mut c = Client::connect(n.socket().unwrap()).unwrap();
    // The kinds list says which kinds have a Chat view.
    let kinds = c
        .call(Cmd::AgentKinds(v1::AgentKinds::default()))
        .unwrap()
        .unwrap();
    let Some(Ok_::AgentKinds(k)) = kinds.result else {
        panic!("no kinds");
    };
    let says = |name: &str| {
        k.kinds
            .iter()
            .find(|x| x.kind == name)
            .map(|x| x.transcript)
    };
    assert_eq!((says("ccsh"), says("plainsh")), (Some(true), Some(false)));
    let start = |c: &mut Client, kind: &str| {
        let r = c
            .call(Cmd::AgentStart(v1::AgentStart {
                kind: kind.into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap();
        let Some(Ok_::AgentStart(s)) = r.result else {
            panic!("not started");
        };
        s.agent_id
    };
    let agent = start(&mut c, "ccsh");
    c.call_on(
        3,
        Cmd::ChatSubscribe(v1::ChatSubscribe {
            agent_id: agent.clone(),
        }),
    )
    .unwrap()
    .unwrap();
    // The snapshot, then each entry and each new version of one, until the answer: by id, the last version wins.
    let mut shown: Vec<v1::ChatEntry> = Vec::new();
    let end = Instant::now() + Duration::from_secs(30);
    while !shown.iter().any(|e| e.text == "Fixed.") {
        assert!(Instant::now() < end, "the answer never arrived: {shown:?}");
        let Some(f) = c.read_frame(Some(Duration::from_millis(200))).unwrap() else {
            continue;
        };
        if f.stream_id != 3 {
            continue;
        }
        let got = match f.kind {
            KIND_CHAT_SNAPSHOT => {
                <v1::ChatSnapshot as prost::Message>::decode(f.payload.as_slice())
                    .unwrap()
                    .entries
            }
            KIND_CHAT_ENTRY => {
                vec![<v1::ChatEntry as prost::Message>::decode(f.payload.as_slice()).unwrap()]
            }
            _ => continue,
        };
        for e in got {
            match shown.iter_mut().find(|x| x.entry_id == e.entry_id) {
                Some(x) => *x = e,
                None => shown.push(e),
            }
        }
    }
    let said: Vec<(i32, i32, &str)> = shown
        .iter()
        .map(|e| (e.role, e.kind, e.text.as_str()))
        .collect();
    let (user, agent_role) = (v1::ChatRole::User as i32, v1::ChatRole::Agent as i32);
    assert_eq!(
        said[0],
        (user, v1::ChatKind::Text as i32, "fix the parser"),
        "{shown:?}"
    );
    assert_eq!(said[1], (agent_role, v1::ChatKind::Text as i32, "Looking."));
    // The call and its result are one entry, completed in place.
    assert_eq!(said[2].1, v1::ChatKind::ToolCall as i32);
    assert_eq!(shown[2].status, v1::ToolStatus::Completed as i32);
    assert_eq!(shown[2].output, "a.txt");
    assert_eq!(said[3], (agent_role, v1::ChatKind::Text as i32, "Fixed."));
    assert_eq!(shown.len(), 4, "{shown:?}");
    // Each id is the record's place in the file: the first bound file (ordinal 1), increasing with the offset.
    assert!(shown.iter().all(|e| e.entry_id >> 40 == 1), "{shown:?}");
    assert!(shown.windows(2).all(|w| w[0].entry_id < w[1].entry_id));
    // Older pages are read from the file (the node keeps no copy): before the answer, the three earlier entries, newest first, as the
    // stream showed them; before the first, nothing.
    let page = |c: &mut Client, before: u64| {
        let r = c
            .call(Cmd::ChatHistory(v1::ChatHistory {
                agent_id: agent.clone(),
                before_entry_id: before,
                limit: 50,
            }))
            .unwrap()
            .unwrap();
        let Some(Ok_::ChatHistory(page)) = r.result else {
            panic!("not a page");
        };
        page
    };
    let older = page(&mut c, shown[3].entry_id);
    assert!(!older.more, "{older:?}");
    // The same entries (a line without its own time is timed when it is read, so times are not compared).
    let what = |e: &v1::ChatEntry| {
        (
            e.entry_id,
            e.role,
            e.kind,
            e.text.clone(),
            e.status,
            e.output.clone(),
        )
    };
    assert_eq!(
        older.entries.iter().map(what).collect::<Vec<_>>(),
        [&shown[2], &shown[1], &shown[0]].map(what)
    );
    let first = page(&mut c, shown[0].entry_id);
    assert!(first.entries.is_empty() && !first.more, "{first:?}");
    // A kind without `[transcript]` keeps the empty conversation of a terminal agent.
    let other = start(&mut c, "plainsh");
    c.call_on(4, Cmd::ChatSubscribe(v1::ChatSubscribe { agent_id: other }))
        .unwrap()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < end, "no snapshot");
        if let Some(f) = c.read_frame(Some(Duration::from_millis(200))).unwrap() {
            if f.stream_id == 4 && f.kind == KIND_CHAT_SNAPSHOT {
                let snap =
                    <v1::ChatSnapshot as prost::Message>::decode(f.payload.as_slice()).unwrap();
                assert!(snap.entries.is_empty(), "{snap:?}");
                break;
            }
        }
    }
    drop(c);
    drop(n);
    let _ = std::fs::remove_dir_all(dir);
}
