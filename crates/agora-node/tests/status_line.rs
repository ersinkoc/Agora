//! ADR-0091 step 4 through a running node: a kind with `[status_line]` is started with a settings file that sets its status line to
//! `agora agent statusline` (chaining the person's own one, from their user-level settings only) and a report token; a report on the
//! agent's own socket with that token reaches the event log as `AgentQuotaObserved` from `statusline`, with the agent's kind as the
//! tool, whatever the line says. The agent is a plain shell (never a real tool); the test speaks for its reporter on the socket.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agora_core::AgentId;
use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::{
    self, command_ok::Result as Ok_, command_request::Command as Cmd, event::Body,
};

fn sh_on_path() -> bool {
    std::env::var_os("PATH").is_some_and(|p| {
        std::env::split_paths(&p).any(|d| d.join("sh").is_file() || d.join("sh.exe").is_file())
    })
}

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

fn quota_events(n: &Node) -> Vec<v1::AgentQuotaObserved> {
    n.events
        .events_after(0)
        .into_iter()
        .filter_map(|e| match e.body {
            Some(Body::AgentQuotaObserved(q)) => Some(q),
            _ => None,
        })
        .collect()
}

/// One report line on the agent's socket; the answer line.
fn say(socket: &Path, line: &serde_json::Value) -> serde_json::Value {
    let mut s = agora_platform::local_connect(socket).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    writeln!(s, "{line}").unwrap();
    let mut answer = String::new();
    BufReader::new(s).read_line(&mut answer).unwrap();
    serde_json::from_str(&answer).unwrap()
}

const MANIFEST: &str = r#"
kind = "statussh"
display_name = "Status shell"
version = "1"
min_engine = 10
[process]
# The settings flag the node adds lands in `$0`/`$1` of a shell that only waits.
launch = ["sh", "-c", "sleep 600", "statussh"]
[status_line]
format = "claude_settings_json"
flag = ["--settings", "{settings_file}"]
config_dir_env = "STATUSSH_CONFIG_DIR"
config_dir = "~/.statussh"
user_settings = "settings.json"
[[status_line.window]]
percent = "rate_limits.five_hour.used_percentage"
resets = "rate_limits.five_hour.resets_at"
minutes = 300
"#;

#[test]
fn a_status_line_report_reaches_the_event_log_with_the_agents_kind_and_numbers_only() {
    if !sh_on_path()
        || !agora_platform::LOCAL_SOCKETS_SUPPORTED
        || !agora_platform::PTY_SUPPORTED
        || !agora_platform::HOOK_COMMANDS_POSIX
    {
        eprintln!("skipped: no status line reporter on this system");
        return;
    }
    let dir: PathBuf =
        std::env::temp_dir().join(format!("agora-statusline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    // The person's own status line, in their user-level settings (the folder named by the kind's variable); a project's own settings
    // file names another, which is never chained.
    let config = dir.join("config");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(
        config.join("settings.json"),
        r#"{"statusLine": {"type": "command", "command": "echo mine; printf '%s' \"it's\"", "padding": 1}, "permissions": {"allow": ["Bash"]}}"#,
    )
    .unwrap();
    std::fs::create_dir_all(repo.join(".statussh")).unwrap();
    std::fs::write(
        repo.join(".statussh/settings.json"),
        r#"{"statusLine": {"type": "command", "command": "echo FROM-THE-REPOSITORY"}}"#,
    )
    .unwrap();
    std::env::set_var("STATUSSH_CONFIG_DIR", &config);
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(manifests.join("statussh.toml"), MANIFEST).unwrap();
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
    let r = c
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "statussh".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(Ok_::AgentStart(s)) = r.result else {
        panic!("not started");
    };
    let agent = AgentId::new(&s.agent_id);

    // The settings file: the status line and nothing else, chaining the person's own command (quoted for the shell), never the
    // repository's, and keeping their padding.
    let file = dir
        .join("data/hooks")
        .join(format!("{}.json", agent.as_str()));
    let written: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let keys: Vec<&String> = written.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["statusLine"], "{written}");
    let command = written["statusLine"]["command"].as_str().unwrap();
    assert!(
        command.contains(" agent statusline --window '300:rate_limits.five_hour.used_percentage:rate_limits.five_hour.resets_at' --chain 'echo mine; printf '\\''%s'\\'' \"it'\\''s\"'"),
        "{command}"
    );
    assert!(!command.contains("FROM-THE-REPOSITORY"), "{command}");
    assert_eq!(written["statusLine"]["padding"], 1);

    let token = n
        .supervisor
        .lock()
        .unwrap()
        .report_token(&agent)
        .expect("a kind with a status line gets a report token");
    let socket = n.mesh.socket_path(&agent);
    let resets = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
        + 3_600_000;
    let report = |token: &str, windows: serde_json::Value| serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_quota", "params": {"token": token, "windows": windows}});
    // Another token, a malformed window, a window carrying anything more: refused, nothing recorded.
    let refused = |a: serde_json::Value| a["error"]["data"]["reason"].clone();
    let good = serde_json::json!([{"minutes": 300, "percent": 41.6, "resets_ms": resets}]);
    assert_eq!(
        refused(say(&socket, &report("nope", good.clone()))),
        "token"
    );
    assert_eq!(
        refused(say(
            &socket,
            &report(
                &token,
                serde_json::json!([{"minutes": 300, "percent": "41", "resets_ms": resets}])
            )
        )),
        "quota"
    );
    assert_eq!(
        refused(say(
            &socket,
            &report(
                &token,
                serde_json::json!([{"minutes": 300, "percent": 41, "resets_ms": resets, "tool": "codex"}])
            )
        )),
        "quota"
    );
    let ok = say(&socket, &report(&token, good));
    assert_eq!(ok["result"]["accepted"], true, "{ok}");

    let end = Instant::now() + Duration::from_secs(20);
    let got = loop {
        let got = quota_events(&n);
        if !got.is_empty() || Instant::now() > end {
            break got;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(got.len(), 1, "{got:?}");
    let q = &got[0];
    assert_eq!(
        (
            q.node_id.as_str(),
            q.tool.as_str(),
            q.window.as_str(),
            q.used_percent,
            q.resets_at_ms,
            q.source.as_str()
        ),
        (
            "node-test",
            "statussh",
            "five_hour",
            42,
            resets,
            "statusline"
        )
    );
    drop(n);
    std::env::remove_var("STATUSSH_CONFIG_DIR");
    let _ = std::fs::remove_dir_all(&dir);
}
