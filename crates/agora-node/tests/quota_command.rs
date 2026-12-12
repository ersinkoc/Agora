//! ADR-0091 Amendment A end to end: a running terminal agent's kind gives `[quota.command]`; the node runs that command (the kind's own
//! program, here `sh` with a script that prints an Antigravity-shaped `agy usage --json`), and `AgentQuotaObserved` reaches the event
//! log with `source = "command"`, the numbers and nothing else the output said. It runs once for the kind, not per agent, and not again
//! within five minutes. The agents are plain shells; never a real tool or account.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::{
    self, command_ok::Result as Ok_, command_request::Command as Cmd, event::Body,
};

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

/// An RFC 3339 UTC time `secs` from the Unix epoch.
fn rfc3339(secs: u64) -> String {
    let days = secs / 86_400;
    let rem = secs % 86_400;
    // Civil date from days (Howard Hinnant's `civil_from_days`).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[test]
fn a_kinds_usage_command_reaches_the_event_log_as_numbers_only_once_for_the_kind() {
    if !cfg!(unix) || !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        eprintln!("skipped: needs sh scripts and a PTY");
        return;
    }
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "agora-quota-cmd-e2e-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("myproject");
    let home = dir.join("home");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let (weekly, five) = (now + 3 * 86_400, now + 3600);
    let output = serde_json::json!({"command": {"data": {"groups": [{
        "name": "GROUP-SECRET",
        "buckets": [
            {"id": "ID-SECRET-1", "name": "NAME-SECRET", "window": "weekly", "remaining_fraction": 0.75,
             "reset_time": rfc3339(weekly)},
            {"id": "ID-SECRET-2", "window": "5h", "remaining_fraction": 0.1, "reset_time": rfc3339(five)}
        ]}]}}, "account": "ACCOUNT-SECRET"});
    std::fs::write(dir.join("usage.json"), output.to_string()).unwrap();
    // Counts its runs; says something on its error output, which is dropped.
    let script = dir.join("usage.sh");
    std::fs::write(
        &script,
        format!(
            "echo run >> '{runs}'\necho STDERR-SECRET >&2\ncat '{out}'\n",
            runs = dir.join("runs").display(),
            out = dir.join("usage.json").display()
        ),
    )
    .unwrap();
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("quotacmd.toml"),
        format!(
            r#"
kind = "quotacmd"
display_name = "Quota command"
version = "1"
min_engine = 35
[process]
launch = ["sh"]
[quota.command]
argv = ["sh", {script:?}]
select = "command.data.groups[].buckets[]"
remaining_fraction = "remaining_fraction"
window = "window"
resets = "reset_time"
"#,
            script = script.display().to_string()
        ),
    )
    .unwrap();
    // The node reads the user's home from the environment when it starts; this binary has this one test.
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
    // Two agents of the kind: still one run.
    for _ in 0..2 {
        let r = c
            .call(Cmd::AgentStart(v1::AgentStart {
                kind: "quotacmd".into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap();
        assert!(matches!(r.result, Some(Ok_::AgentStart(_))), "{r:?}");
    }
    let end = Instant::now() + Duration::from_secs(30);
    while quota_events(&n).len() < 2 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    // Long enough for the loop to look many times more.
    std::thread::sleep(Duration::from_secs(2));
    let got = quota_events(&n);
    let runs = std::fs::read_to_string(dir.join("runs")).unwrap_or_default();
    let log = format!("{:?}", n.events.events_after(0));
    drop(n);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(got.len(), 2, "{got:?}");
    let by = |w: &str| got.iter().find(|q| q.window == w).unwrap();
    let (seven, five_h) = (by("seven_day"), by("five_hour"));
    assert_eq!((seven.used_percent, five_h.used_percent), (25, 90));
    assert_eq!(
        (seven.resets_at_ms, five_h.resets_at_ms),
        (weekly * 1000, five * 1000)
    );
    for q in &got {
        assert_eq!(
            (q.tool.as_str(), q.source.as_str()),
            ("quotacmd", "command")
        );
    }
    assert_eq!(runs.lines().count(), 1, "once for the kind: {runs:?}");
    assert!(
        !log.contains("SECRET"),
        "something else of the output reached the log"
    );
}
