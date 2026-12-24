//! ADR-0150, end to end on a real node: an agent's last reply is read from the session file its usage reader bound to the run. The
//! agent is a shell that writes a session file in WrongStack's shape (a usage line that names its folder, then messages) and stays.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "private_home/session.rs"]
mod session;

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use agora_node::control::Client;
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

#[test]
fn a_running_agents_last_reply_is_read_from_its_own_session_file() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    // As in usage_files_last.rs: the shell writes its own `$PWD`, which is not the native path under Git's `sh` on Windows.
    if std::path::MAIN_SEPARATOR == '\\' {
        return;
    }
    let scratch = session::Session::new();
    let dir = scratch.0.clone();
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
    fake_agent_bin::hide_installed_host(&dir, &manifests);
    let out = home.join("logs/p/session.jsonl");
    // The session: a usage line naming the folder (it binds the file to this run), the person's question, the agent's first words, a
    // tool result sent as the person's, and the agent's answer. Written once, then the agent stays.
    let script = format!(
        concat!(
            "d=\"$(pwd -P)\"; f='{out}'; ",
            "printf '{{\"type\":\"usage\",\"cwd\":\"%s\",\"model\":\"m\",\"in\":1,\"out\":1}}\\n' \"$d\" > \"$f\"; ",
            "printf '%s\\n' '{{\"type\":\"message_appended\",\"ts\":\"2026-12-03T10:00:00.000Z\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"text\",\"text\":\"fix the parser\"}}]}}}}' >> \"$f\"; ",
            "printf '%s\\n' '{{\"type\":\"message_appended\",\"ts\":\"2026-12-03T10:00:01.000Z\",\"message\":{{\"role\":\"assistant\",\"content\":[{{\"type\":\"thinking\",\"thinking\":\"plan\"}},{{\"type\":\"text\",\"text\":\"Looking.\"}}]}}}}' >> \"$f\"; ",
            "printf '%s\\n' '{{\"type\":\"message_appended\",\"ts\":\"2026-12-03T10:00:02.000Z\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"tool_result\",\"content\":\"file text\"}}]}}}}' >> \"$f\"; ",
            "printf '%s\\n' '{{\"type\":\"message_appended\",\"ts\":\"2026-12-03T10:00:03.000Z\",\"message\":{{\"role\":\"assistant\",\"content\":[{{\"type\":\"text\",\"text\":\"Fixed: it reads --verbose.\"}}]}}}}' >> \"$f\"; ",
            "exec sleep 600"
        ),
        out = out.to_string_lossy()
    );
    let manifest = |kind: &str, reply: bool| {
        format!(
            r#"
kind = "{kind}"
display_name = "Session shell"
version = "1"
min_engine = 14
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
{reply}"#,
            reply = if reply {
                "[reply]\nselect = { path = \"type\", equals = \"message_appended\" }\nrole = \"message.role\"\nperson = \"user\"\nagent = \"assistant\"\nparts = \"message.content\"\ntime = \"ts\"\n"
            } else {
                ""
            }
        )
    };
    std::fs::write(manifests.join("sessh.toml"), manifest("sessh", true)).unwrap();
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
    // The kinds list says which kinds can answer.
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
            .map(|x| x.last_reply)
    };
    assert_eq!((says("sessh"), says("plainsh")), (Some(true), Some(false)));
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
    let agent = start(&mut c, "sessh");
    let ask = |c: &mut Client, agent: &str| {
        c.call(Cmd::AgentLastReply(v1::AgentLastReply {
            agent_id: agent.into(),
        }))
        .unwrap()
    };
    let end = Instant::now() + Duration::from_secs(20);
    let reply = loop {
        match ask(&mut c, &agent) {
            Ok(ok) => break ok,
            Err(e) => {
                assert_eq!(e.code, "agent.no_reply", "{e:?}");
                assert!(Instant::now() < end, "the reply never became readable");
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    };
    let Some(Ok_::AgentLastReply(r)) = reply.result else {
        panic!("not a last reply");
    };
    assert_eq!(r.text, "Looking.\n\nFixed: it reads --verbose.");
    assert!(!r.cut);
    assert_eq!(r.at_ms, 1_796_292_003_000);
    // A kind without `[reply]` says so; an agent that is not here is not found.
    let other = start(&mut c, "plainsh");
    assert_eq!(
        ask(&mut c, &other).unwrap_err().code,
        "agent.reply_unsupported"
    );
    assert_eq!(
        ask(&mut c, "agent-404").unwrap_err().code,
        "agent.not_found"
    );
    drop(n);
}
