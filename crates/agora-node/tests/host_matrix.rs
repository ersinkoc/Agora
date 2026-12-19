//! ADR-0190 decision 8 (t-10471, slice 5b): old and new node against old and new tool, and a host that stops answering. Both
//! directions fall back to the typed wake, and a host that does not answer is never typed into. No real WrongStack, account or token:
//! the tool is a script that answers the probe as each case says (the node runs the probe with no `AGORA_` variable, so the fake host's
//! `AGORA_FAKE_HOST_PROBE` cannot reach it), or the fake host (`agora-fake-agent --from-agora`).
//!
//! Out of scope here, by design: a host that drops out by exiting (its run ends, so there is nothing left to wake: the ended run's
//! mail is ADR-0167's, covered with it), and "a tool listing `[1, 2]` sends no `route_changed`" (that is the tool's own behaviour,
//! which no node can make or stop; the node's side, `AGORA_HOST_PROTOCOL=2` for a tool listing `[1, 2]`, is checked below).
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_mesh::broker::AgentInfo;
use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::mesh_notice::Timing;
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
use serde_json::{json, Value};

/// The fake host's log and mesh mode, which it finds in the environment the node passes on. Set once, before either test starts a
/// node or a process (agent-249's read: a `set_var` racing a thread that reads the environment is not safe).
fn fake_host_env(log: &Path) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::env::set_var("AGORA_FAKE_HOST_LOG", log);
        std::env::set_var("AGORA_FAKE_HOST_MESH", "direct");
    });
}

/// The one log the fake host writes in this file's tests.
fn fake_host_log() -> PathBuf {
    std::env::temp_dir().join(format!("hostmatrix-fake-host-{}.log", std::process::id()))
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

/// A scratch folder with a Git repository (`proj`) and a data folder whose policy tells idle helpers.
fn scratch(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    // Keep the probe and wake route independent of ADR-0196's browser launcher.
    // Under the window policy even a tool without hooks receives an open-only token.
    std::fs::write(
        data.join("policy"),
        "mesh.tell_idle = true\nlinks.open_in = here\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("manifests")).unwrap();
    (dir, repo, data)
}

fn start_node(dir: &Path, repo: &Path, data: &Path, id: &str) -> Node {
    let n = Node::start(&NodeConfig {
        resume_all: false,
        node_id: id.into(),
        socket: dir.join("c.sock"),
        data_dir: data.to_path_buf(),
        worktree_root: dir.join("worktrees"),
        manifests_dir: dir.join("manifests"),
        projects: vec![repo.to_path_buf()],
        limits: NodeLimits {
            max_agents: Some(32),
            ..NodeLimits::default()
        },
    })
    .unwrap();
    n.mesh.notices().set_timing(Timing {
        grace: Duration::from_secs(1),
        repeat: Duration::from_secs(300),
        retry: Duration::from_secs(1),
        quiet: Duration::from_secs(2),
    });
    n
}

fn start(c: &mut Client, kind: &str) -> AgentId {
    let r = c
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: kind.into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(Ok_::AgentStart(s)) = r.result else {
        panic!("{kind} not started");
    };
    AgentId::new(&s.agent_id)
}

/// The screen rules and `[mcp]` a kind needs for the typed wake.
const TYPED: &str = "[mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{socket}\"\n\
    [[rules]]\nid = \"idle\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '^>'\n\
    [[ready]]\nid = \"empty\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '^>[^\\S\\n]*$'\n\
    [[typed]]\nid = \"typed\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '^> \\S'\n";

const HOST: &str = "[host]\nargs = [\"--from-agora\"]\nprobe = [\"--version\", \"--json\"]\n\
    version_path = \"hostProtocol.version\"\nversions_path = \"hostProtocol.agoraVersions\"\nmin = 1\n";

/// One case of the matrix: the kind, how its tool answers the probe (a shell snippet; `None`: the kind has no `[host]`, as a node from
/// before host mode reads the shipped kind), and whether a launch is then in host mode.
#[cfg(unix)]
struct Case {
    kind: &'static str,
    answer: &'static str,
    hosted: bool,
    host: bool,
}

/// Decision 8's matrix, both directions. A kind without `[host]` (the old node) is never probed and starts its tool as the screen
/// kinds do, whatever the tool could do; a new node whose tool gives no usable answer (no `hostProtocol`, a version below `min`, not
/// JSON, over 64 KiB, no answer within the probe's wait, a failing exit) starts it the same way: no `--from-agora`, none of the four
/// host variables, the typed wake. A tool listing `[1, 2]` is started at version 2, the highest this node speaks (ADR-0190 Amendment A).
#[cfg(unix)]
#[test]
fn each_answer_to_the_probe_decides_the_launch_and_the_wake_route() {
    use agora_node::mesh_notice::Route;
    use std::os::unix::fs::PermissionsExt;
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        eprintln!("skipped: no local sockets or terminals on this system");
        return;
    }
    fake_host_env(&fake_host_log());
    let (dir, repo, data) = scratch("hostmatrix");
    let good = r#"echo '{"hostProtocol":{"version":1,"agoraVersions":[1,2]}}'"#;
    let cases = [
        Case {
            kind: "newtool",
            answer: good,
            hosted: true,
            host: true,
        },
        Case {
            kind: "oldnode",
            answer: good,
            hosted: false,
            host: false,
        },
        Case {
            kind: "noproto",
            answer: r#"echo '{"name":"tool","version":"1.0"}'"#,
            hosted: true,
            host: false,
        },
        Case {
            kind: "zero",
            answer: r#"echo '{"hostProtocol":{"version":0,"agoraVersions":[0]}}'"#,
            hosted: true,
            host: false,
        },
        Case {
            kind: "notjson",
            answer: "echo 'tool 1.0 (host protocol 1)'",
            hosted: true,
            host: false,
        },
        Case {
            kind: "long",
            answer: r#"printf '{"hostProtocol":{"version":1,"agoraVersions":[1]},"pad":"'; head -c 70000 /dev/zero | tr '\0' a; printf '"}'"#,
            hosted: true,
            host: false,
        },
        Case {
            kind: "hang",
            answer: "sleep 30",
            hosted: true,
            host: false,
        },
        Case {
            kind: "fail",
            answer: "",
            hosted: true,
            host: false,
        },
    ];
    for c in &cases {
        let answer = if c.kind == "fail" {
            format!("{good}; exit 1")
        } else {
            format!("{}; exit 0", c.answer)
        };
        let tool = dir.join(format!("tool-{}.sh", c.kind));
        std::fs::write(
            &tool,
            format!(
                "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo probed >> '{probed}'; {answer}; fi\n\
                 {{ echo \"ARGS $*\"; env; }} > '{out}.tmp'; mv '{out}.tmp' '{out}'; exec sleep 120\n",
                probed = dir.join(format!("probed-{}", c.kind)).display(),
                out = dir.join(format!("out-{}", c.kind)).display(),
            ),
        )
        .unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(
            dir.join("manifests").join(format!("{}.toml", c.kind)),
            format!(
                "kind = \"{k}\"\ndisplay_name = \"{k}\"\nversion = \"1\"\nmin_engine = 42\n\
                 input_box = '^>[^\\S\\n]*((?s:.*))$'\n\
                 [process]\nlaunch = [{tool:?}]\n{TYPED}{host}",
                k = c.kind,
                tool = tool.display().to_string(),
                host = if c.hosted { HOST } else { "" },
            ),
        )
        .unwrap();
    }
    let n = start_node(&dir, &repo, &data, "node-t10471");
    // The node probes every `[host]` kind when it starts; a launch never waits for it, so the test does: every probe has begun, and
    // the slowest (no answer) has had its whole wait.
    let end = Instant::now() + Duration::from_secs(60);
    while cases
        .iter()
        .filter(|c| c.hosted)
        .any(|c| !dir.join(format!("probed-{}", c.kind)).exists())
    {
        assert!(Instant::now() < end, "not every kind was probed");
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(agora_node::host_probe::PROBE_WAIT + Duration::from_secs(1));
    assert!(
        !dir.join("probed-oldnode").exists(),
        "a kind without [host] is never probed"
    );
    let mut c = Client::connect(n.socket().unwrap()).unwrap();
    for case in &cases {
        let agent = start(&mut c, case.kind);
        let out = dir.join(format!("out-{}", case.kind));
        let end = Instant::now() + Duration::from_secs(30);
        while !out.exists() {
            assert!(
                Instant::now() < end,
                "{}: the tool never started",
                case.kind
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        let text = std::fs::read_to_string(&out).unwrap();
        let args = text.lines().next().unwrap_or_default().to_string();
        let var = |name: &str| text.lines().any(|l| l.starts_with(&format!("{name}=")));
        let sup = n.supervisor.lock().unwrap();
        let route = sup.notice_route(&agent).map(|(r, _)| r);
        let protocol = sup.host_protocol(&agent);
        drop(sup);
        if case.host {
            assert!(args.contains("--from-agora"), "{}: {args}", case.kind);
            assert!(
                text.lines().any(|l| l == "AGORA_HOST_PROTOCOL=2"),
                "{}: the version this node speaks",
                case.kind
            );
            assert_eq!(protocol, Some(2), "{}", case.kind);
            assert_eq!(route, Some(Route::Host), "{}", case.kind);
        } else {
            assert!(!args.contains("--from-agora"), "{}: {args}", case.kind);
            // None of the four: these kinds have no `[hooks]`, so no report socket or token either.
            for name in [
                "AGORA_HOST_PROTOCOL",
                "AGORA_AGENT_BIN",
                "AGORA_AGENT_SOCKET",
                "AGORA_REPORT_TOKEN",
            ] {
                assert!(!var(name), "{}: {name}", case.kind);
            }
            assert_eq!(protocol, None, "{}", case.kind);
            assert_eq!(
                route,
                Some(Route::Terminal),
                "{}: the typed wake",
                case.kind
            );
        }
    }
    drop(c);
    drop(n);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A direct message to `to` from a mesh agent this test registers.
fn send(n: &Node, from: &str, to: &str, body: &str) {
    let sock = n
        .mesh
        .register(AgentInfo {
            id: AgentId::new(from),
            kind: "fixture".into(),
            node: "node-t10471-ack".into(),
            project: "p".into(),
            label: from.into(),
            worktree: String::new(),
            state: "idle".into(),
        })
        .unwrap();
    let mut w = agora_platform::local_connect(&sock).unwrap();
    let r = w.try_clone().unwrap();
    r.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut r = BufReader::new(r);
    let mut call = |v: Value| -> Value {
        w.write_all(format!("{v}\n").as_bytes()).unwrap();
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };
    call(
        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
    );
    let a = call(json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"send_message","arguments":{"to": to, "body": body}}}));
    assert_eq!(a["result"]["isError"], false, "{a}");
}

fn log_lines(file: &Path) -> Vec<Value> {
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn of<'a>(lines: &'a [Value], kind: &str) -> Vec<&'a Value> {
    lines.iter().filter(|l| l["kind"] == kind).collect()
}

fn audit(data: &Path, tag: &str) -> Vec<String> {
    std::fs::read_to_string(data.join("mesh-notices.log"))
        .unwrap_or_default()
        .lines()
        .filter(|l| l.contains(&format!(" {tag} ")))
        .map(|l| l.split_once(' ').unwrap().1.to_string())
        .collect()
}

/// A host that stops acknowledging (decision 3, "the host drops out"): the wake is tried twice under one `notice_id`, then recorded
/// `unreached`; the run is held for the repeat time, never typed into instead (the host's own reports stay its two), the mail stays
/// unread, and what its sender is told once it waited past the overdue mark (the notice rule's last try of the run) says the host route
/// did not reach.
#[test]
fn a_host_that_stops_acknowledging_is_never_typed_into_and_its_sender_is_told() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        eprintln!("skipped: no local sockets or terminals on this system");
        return;
    }
    let log = fake_host_log();
    let _ = std::fs::remove_file(&log);
    fake_host_env(&log);
    let (dir, repo, data) = scratch("hostmatrix-ack");
    let script = dir.join("script.toml");
    std::fs::write(
        &script,
        "[[step]]\nreport = \"turn_start\"\n[[step]]\nreport = \"turn_end\"\n[[step]]\nwait_unread = 1\n\
         [ack]\nmode = \"none\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("manifests").join("silent.toml"),
        format!(
            "kind = \"silent\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 42\n\
             input_box = '^>[^\\S\\n]*((?s:.*))$'\n\
             [process]\nlaunch = [{:?}, \"--host-script\", {:?}]\n{TYPED}{HOST}",
            fake_agent_bin::path(),
            script.display().to_string(),
        ),
    )
    .unwrap();
    let n = start_node(&dir, &repo, &data, "node-t10471-ack");
    let mut c = Client::connect(n.socket().unwrap()).unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    let agent = loop {
        let agent = start(&mut c, "silent");
        if n.supervisor.lock().unwrap().host_protocol(&agent) == Some(2) {
            break agent;
        }
        assert!(Instant::now() < end, "never started in host mode");
        std::thread::sleep(Duration::from_millis(100));
    };
    n.supervisor
        .lock()
        .unwrap()
        .set_parent(&agent, &AgentId::new("parent-1"));
    let end = Instant::now() + Duration::from_secs(30);
    while !(of(&log_lines(&log), "report").len() >= 2
        && of(&log_lines(&log), "mesh")
            .iter()
            .any(|m| m["initialized"] == true))
    {
        assert!(Instant::now() < end, "{:?}", log_lines(&log));
        std::thread::sleep(Duration::from_millis(50));
    }
    send(&n, "sender-1", agent.as_str(), "hello");
    // Two tries of 5 s each from the write, then `unreached`.
    let end = Instant::now() + Duration::from_secs(40);
    while !audit(&data, "host_notice")
        .iter()
        .any(|l| l.ends_with(" unreached"))
    {
        assert!(Instant::now() < end, "{:?}", audit(&data, "host_notice"));
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(
        audit(&data, "host_notice"),
        [format!("host_notice {} count=1 unreached", agent.as_str())]
    );
    let lines = log_lines(&log);
    let wakes = of(&lines, "unread");
    assert_eq!(wakes.len(), 2, "one retry: {wakes:?}");
    assert_eq!(
        wakes[0]["params"]["notice_id"], wakes[1]["params"]["notice_id"],
        "the retry keeps its notice_id"
    );
    assert!(of(&lines, "ack").iter().all(|a| a["sent"] == false));
    // Held for the repeat time, and never typed into instead: a typed wake would be a person's turn (two more reports).
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(
        of(&log_lines(&log), "report").len(),
        2,
        "nothing typed into it"
    );
    assert_eq!(
        of(&log_lines(&log), "unread").len(),
        2,
        "held: no third try"
    );
    let unread = n
        .mesh
        .unread_of(std::slice::from_ref(&agent))
        .pop()
        .and_then(|(_, u)| u)
        .map_or(0, |u| u.count);
    assert_eq!(unread, 1, "the mail still waits");
    assert_eq!(
        n.mesh.notices().tried(&agent),
        Some(("host", "unreached")),
        "what its sender is told"
    );
    let now_ms = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    assert_eq!(
        agora_node::mesh_notice::host_unreached(&data, now_ms),
        [agent.as_str().to_string()],
        "agora doctor names it"
    );
    drop(c);
    drop(n);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_file(&log);
}
