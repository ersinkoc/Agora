//! ADR-0118 T80 through a running node: a state report (`agora/report_state`) and a status line reporter's plan limits
//! (`agora/report_quota`) are taken only from a process inside the agent's own tree. The agent is a shell running the fake agent's
//! `--send-report` (never a real tool) as its hooks and status line would: from inside, both are taken; the same lines with the same
//! token from a reporter whose parent ended first (reparented, out of the tree) and from this test process are refused as `process`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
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

/// One report line on the agent's socket from this process; the answer line.
fn say(socket: &Path, line: &str) -> serde_json::Value {
    let mut s = agora_platform::local_connect(socket).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    writeln!(s, "{line}").unwrap();
    let mut answer = String::new();
    BufReader::new(s).read_line(&mut answer).unwrap();
    serde_json::from_str(&answer).unwrap()
}

/// The answer the agent's reporter wrote to `file`, once it is there.
fn answer(file: &Path) -> serde_json::Value {
    let end = Instant::now() + Duration::from_secs(40);
    loop {
        if let Ok(text) = std::fs::read_to_string(file) {
            return serde_json::from_str(&text).unwrap();
        }
        assert!(Instant::now() < end, "no answer at {}", file.display());
        std::thread::sleep(Duration::from_millis(50));
    }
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

const MANIFEST: &str = "kind = \"both\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 10\n[process]\nlaunch = [\"sh\", AGENT]\n\
[hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\n[[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n\
[status_line]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{settings_file}\"]\n\
[[status_line.window]]\npercent = \"a.p\"\nresets = \"a.r\"\nminutes = 300\n";

fn state_line(state: &str, seq: u64) -> String {
    serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_state", "params": {"token": "@TOKEN@", "state": state, "seq": seq}}).to_string()
}

fn quota_line(resets: u64) -> String {
    serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "agora/report_quota", "params": {"token": "@TOKEN@", "windows": [{"minutes": 300, "percent": 41.6, "resets_ms": resets}]}}).to_string()
}

/// `'…'` for the shell.
fn q(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[test]
fn reports_are_taken_only_from_inside_the_agents_own_process_tree() {
    if !sh_on_path()
        || !agora_platform::LOCAL_SOCKETS_SUPPORTED
        || !agora_platform::PTY_SUPPORTED
        || !agora_platform::HOOK_COMMANDS_POSIX
    {
        eprintln!("skipped: no shell reporters on this system");
        return;
    }
    let dir: PathBuf =
        std::env::temp_dir().join(format!("agora-reportpeer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let resets = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
        + 3_600_000;
    let fake = fake_agent_bin::path();
    let send = |line: &str, to: &str| {
        format!(
            "{} --send-report {} {}\n",
            q(&fake),
            q(line),
            q(&dir.join(to).display().to_string())
        )
    };
    // The reparented reporter: it sends only once its parent (this script's shell) has ended and been reaped, so its parent is then
    // init or a subreaper, never the agent. No sleep decides the order.
    std::fs::write(
        dir.join("detach.sh"),
        format!(
            "( while kill -0 $$ 2>/dev/null; do sleep 0.05; done\n{}{}) &\n",
            send(&state_line("working", 2), "out-state"),
            send(&quota_line(resets), "out-quota")
        ),
    )
    .unwrap();
    // The agent: its own reporters first (children of the agent), then one that is reparented, then it waits.
    std::fs::write(
        dir.join("agent.sh"),
        format!(
            "{}{}sh {}\nsleep 600\n",
            send(&state_line("blocked", 1), "in-state"),
            send(&quota_line(resets), "in-quota"),
            q(&dir.join("detach.sh").display().to_string())
        ),
    )
    .unwrap();
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("both.toml"),
        MANIFEST.replace(
            "AGENT",
            &serde_json::to_string(&dir.join("agent.sh").display().to_string()).unwrap(),
        ),
    )
    .unwrap();
    // Where the system can give agents scopes of their own (Linux with a user manager), wait for its answer, which comes off the start
    // path (until then agents start as before), so this agent starts in one.
    let mut scoped = agora_platform::own_scopes();
    let end = Instant::now() + Duration::from_secs(4);
    while !scoped && Path::new("/proc/self/cgroup").exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
        scoped = agora_platform::own_scopes();
    }
    let n = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-test".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: vec![repo],
        limits: NodeLimits::default(),
    })
    .unwrap();
    let mut c = Client::connect(n.socket().unwrap()).unwrap();
    let r = c
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "both".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(Ok_::AgentStart(s)) = r.result else {
        panic!("not started");
    };
    let agent = AgentId::new(&s.agent_id);

    // From inside the agent's tree: both taken.
    let a = answer(&dir.join("in-state"));
    assert_eq!(a["result"]["accepted"], true, "{a}");
    let a = answer(&dir.join("in-quota"));
    assert_eq!(a["result"]["accepted"], true, "{a}");
    // Where agents run in a systemd scope of their own (Linux, `in_own_scope`), the agent's process is the program itself in that scope
    // (systemd-run ran it in place once the scope was made), so the walk up from its reporters reached it.
    let root = n.supervisor.lock().unwrap().report_root(&agent).unwrap();
    if scoped {
        let cgroup = std::fs::read_to_string(format!("/proc/{root}/cgroup")).unwrap_or_default();
        assert!(cgroup.contains("agora-agent-"), "{cgroup}");
        let comm = std::fs::read_to_string(format!("/proc/{root}/comm")).unwrap_or_default();
        assert_eq!(comm.trim(), "sh", "the agent's process is its program");
        eprintln!("the agent ran in its own scope: {}", cgroup.trim());
    }
    // The same token from a reporter that was reparented: refused, as the accepted cost (T80).
    let refused = |a: &serde_json::Value| a["error"]["data"]["reason"].clone();
    let a = answer(&dir.join("out-state"));
    assert_eq!(refused(&a), "process", "{a}");
    let a = answer(&dir.join("out-quota"));
    assert_eq!(refused(&a), "process", "{a}");
    // And from this process, which is no part of the agent: with the right token or another, refused alike (no word on the token).
    let token = n
        .supervisor
        .lock()
        .unwrap()
        .report_token(&agent)
        .expect("a kind with hooks gets a report token");
    let socket = n.mesh.socket_path(&agent);
    for t in [token.as_str(), "nope"] {
        let a = say(&socket, &state_line("idle", 3).replace("@TOKEN@", t));
        assert_eq!(refused(&a), "process", "{a}");
        let a = say(&socket, &quota_line(resets).replace("@TOKEN@", t));
        assert_eq!(refused(&a), "process", "{a}");
    }
    // A malformed plan-limit line is still refused for its shape first.
    let bad = quota_line(resets)
        .replace("41.6", "\"41\"")
        .replace("@TOKEN@", &token);
    assert_eq!(refused(&say(&socket, &bad)), "quota");

    // Only the reporter inside the tree reached the event log: one observation, with the agent's kind as the tool.
    let end = Instant::now() + Duration::from_secs(20);
    let got = loop {
        let got = quota_events(&n);
        if !got.is_empty() || Instant::now() > end {
            break got;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(
        (
            got[0].tool.as_str(),
            got[0].used_percent,
            got[0].source.as_str()
        ),
        ("both", 42, "statusline")
    );
    drop(n);
    let _ = std::fs::remove_dir_all(&dir);
}

/// t-6088 B: an agent's process is started without the supervisor's lock and runs before the start puts it in its place. A hook that
/// reports at once (Claude Code's SessionStart) is not refused for that: its report waits for the put-back and is taken. Here the
/// put-back is held (the supervisor's spawn hook) until the agent has begun to send its report, and a little longer.
#[test]
fn a_report_sent_before_its_starts_put_back_waits_for_it_and_is_taken() {
    if !sh_on_path()
        || !agora_platform::LOCAL_SOCKETS_SUPPORTED
        || !agora_platform::PTY_SUPPORTED
        || !agora_platform::HOOK_COMMANDS_POSIX
    {
        eprintln!("skipped: no shell reporters on this system");
        return;
    }
    let dir: PathBuf =
        std::env::temp_dir().join(format!("agora-reportstart-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("myproject");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let fake = fake_agent_bin::path();
    let sending = dir.join("sending");
    // The agent: says it is sending, sends its first report at once, then waits.
    std::fs::write(
        dir.join("agent.sh"),
        format!(
            ": > {}\n{} --send-report {} {}\nsleep 600\n",
            q(&sending.display().to_string()),
            q(&fake),
            q(&state_line("blocked", 1)),
            q(&dir.join("first").display().to_string())
        ),
    )
    .unwrap();
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    std::fs::write(
        manifests.join("both.toml"),
        MANIFEST.replace(
            "AGENT",
            &serde_json::to_string(&dir.join("agent.sh").display().to_string()).unwrap(),
        ),
    )
    .unwrap();
    let n = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-test".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: vec![repo],
        limits: NodeLimits::default(),
    })
    .unwrap();
    // What the hook saw while the put-back was held.
    /// Whether the supervisor was free, which agents were starting, whether the report had its answer.
    type Seen = (bool, Vec<AgentId>, bool);
    let seen: Arc<Mutex<Option<Seen>>> = Arc::default();
    {
        let sup = Arc::downgrade(&n.supervisor);
        let (seen, sending, first) = (Arc::clone(&seen), sending.clone(), dir.join("first"));
        n.supervisor
            .lock()
            .unwrap()
            .set_spawn_hook(Arc::new(move || {
                let end = Instant::now() + Duration::from_secs(20);
                while !sending.exists() && Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(10));
                }
                // The reporter connects and asks within this.
                std::thread::sleep(Duration::from_millis(300));
                let Some(sup) = sup.upgrade() else { return };
                // The node's own threads take the lock for a moment now and then, so one try can meet one of them (CI macOS,
                // 2026-12-12). A spawn that held it would hold it for this whole hook: every try within the second fails.
                let end = Instant::now() + Duration::from_secs(1);
                let mut free = sup.try_lock();
                while free.is_err() && Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(5));
                    free = sup.try_lock();
                }
                let starting = free.as_ref().map(|s| s.starting()).unwrap_or_default();
                *seen.lock().unwrap() = Some((free.is_ok(), starting, first.exists()));
            }));
    }
    let mut c = Client::connect(n.socket().unwrap()).unwrap();
    let r = c
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "both".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(Ok_::AgentStart(s)) = r.result else {
        panic!("not started");
    };
    let agent = AgentId::new(&s.agent_id);
    let (free, starting, answered) = seen.lock().unwrap().clone().expect("the hook ran");
    assert!(free, "the supervisor was locked during the spawn");
    assert_eq!(starting, vec![agent.clone()]);
    assert!(sending.exists(), "the agent had begun to report");
    assert!(!answered, "the report was answered before the put-back");
    // Taken once the agent was in its place.
    let a = answer(&dir.join("first"));
    assert_eq!(a["result"]["accepted"], true, "{a}");
    assert!(n.supervisor.lock().unwrap().starting().is_empty());
    drop(n);
    let _ = std::fs::remove_dir_all(&dir);
}
