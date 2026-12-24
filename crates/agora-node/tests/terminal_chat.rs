//! ADR-0168: the fake terminal writes the three session formats under a temporary home.
//! Only after a follower sees the initial turn may the fake append its call, result and reply.
//! Compare the stream with a fresh follower and the historical page.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "private_home/session.rs"]
mod session;
use std::path::Path;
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

const REQUEST: &str = "Ayrıştırıcıyı düzelt 🧪";
const FIRST: &str = "Bakıyorum.";
const ANSWER: &str = "Düzeldi ✅";

fn setup(dir: &Path, home: &Path, kind: &str, manifest: &str, script: &str, transcript: bool) {
    let path = dir.join(format!("{kind}.toml"));
    let file = home.join(format!("logs/{kind}/session.jsonl"));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let split = script.match_indices('\n').nth(1).unwrap().0 + 1;
    let (initial, live) = script.split_at(split);
    let mark = dir.join(format!("{kind}.continue"));
    let quote = |s: &str| serde_json::to_string(s).unwrap();
    std::fs::write(
        &path,
        format!(
            r#"
[[frame]]
text = "ready"
transcript = {}
[[frame]]
text = "done"
wait_file = {}
transcript = {}
delay_ms = 120000
"#,
            quote(initial),
            quote(mark.to_str().unwrap()),
            quote(live)
        ),
    )
    .unwrap();
    let fake = fake_agent_bin::path();
    let launch =
        serde_json::to_string(&[fake.as_str(), "--script", path.to_str().unwrap()]).unwrap();
    // Copy only the shipped reader rules into the fake kind, never its launch or session paths.
    let mut rules = toml::from_str::<toml::Table>(manifest).unwrap();
    rules.retain(|name, _| name == "reply" || (transcript && name == "transcript"));
    let reader = toml::to_string(&rules).unwrap();
    let content = format!(
        r#"
kind = "{kind}"
display_name = "Session fixture"
version = "1"
min_engine = 30
[process]
launch = {launch}
[process.env]
AGORA_FAKE_TRANSCRIPT = {}
[usage]
source = "file"
[usage.file]
glob = "{{home}}/logs/{kind}/*.jsonl"
format = "jsonl"
select = {{ path = "type", equals = "usage" }}
cwd = "cwd"
model = "model"
input = "in"
output = "out"
mode = "delta"
{reader}
"#,
        quote(file.to_str().unwrap())
    );
    std::fs::write(dir.join("manifests").join(format!("{kind}.toml")), content).unwrap();
}

#[test]
fn a_terminal_agents_conversation_streams_from_its_session_file() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    // Before the private home takes over PATH: this may build the fake agent with Cargo.
    let _ = fake_agent_bin::path();
    let scratch = session::Session::new();
    let dir = scratch.0.clone();
    let repo = dir.join("myproject");
    let home = dir.join("home");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    fake_agent_bin::hide_installed_host(&dir, &manifests);
    let claude = include_str!("../../../manifests/agents/claude-code.toml");
    let sample = include_str!("fixtures/chat-claude.jsonl");
    setup(&dir, &home, "ccsh", claude, sample, true);
    setup(&dir, &home, "plainsh", claude, sample, false);
    setup(
        &dir,
        &home,
        "codexsh",
        include_str!("../../../manifests/agents/codex.toml"),
        include_str!("fixtures/chat-codex.jsonl"),
        true,
    );
    setup(
        &dir,
        &home,
        "wssh",
        include_str!("../../../manifests/agents/wrongstack.toml"),
        include_str!("fixtures/chat-wrongstack.jsonl"),
        true,
    );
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
    for kind in ["ccsh", "codexsh", "wssh"] {
        assert_eq!(says(kind), Some(true));
        let mut c = Client::connect(n.socket().unwrap()).unwrap();
        let agent = start(&mut c, kind);
        let mark = dir.join(format!("{kind}.continue"));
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
        while !shown.iter().any(|e| e.text == ANSWER) {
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
            if !mark.exists() && shown.iter().any(|e| e.text == FIRST) {
                assert_eq!(shown.len(), 2, "{kind}");
                std::fs::write(&mark, "").unwrap();
            }
        }
        let said: Vec<(i32, i32, &str)> = shown
            .iter()
            .map(|e| (e.role, e.kind, e.text.as_str()))
            .collect();
        let (user, agent_role) = (v1::ChatRole::User as i32, v1::ChatRole::Agent as i32);
        assert_eq!(
            said[0],
            (user, v1::ChatKind::Text as i32, REQUEST),
            "{shown:?}"
        );
        assert_eq!(said[1], (agent_role, v1::ChatKind::Text as i32, FIRST));
        // The call and its result are one entry, completed in place.
        assert_eq!(said[2].1, v1::ChatKind::ToolCall as i32);
        assert_eq!(shown[2].status, v1::ToolStatus::Completed as i32);
        assert_eq!(shown[2].output, "a.txt");
        assert_eq!(said[3], (agent_role, v1::ChatKind::Text as i32, ANSWER));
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
        drop(c);
        let mut again = Client::connect(n.socket().unwrap()).unwrap();
        again
            .call_on(
                3,
                Cmd::ChatSubscribe(v1::ChatSubscribe {
                    agent_id: agent.clone(),
                }),
            )
            .unwrap()
            .unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            assert!(Instant::now() < end, "{kind}: no returning snapshot");
            if let Some(frame) = again.read_frame(Some(Duration::from_millis(200))).unwrap() {
                if frame.stream_id == 3 && frame.kind == KIND_CHAT_SNAPSHOT {
                    let snapshot =
                        <v1::ChatSnapshot as prost::Message>::decode(frame.payload.as_slice())
                            .unwrap();
                    assert_eq!(
                        snapshot.entries.iter().map(what).collect::<Vec<_>>(),
                        shown.iter().map(what).collect::<Vec<_>>(),
                        "{kind}"
                    );
                    break;
                }
            }
        }
    }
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
}
