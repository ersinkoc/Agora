//! ADR-0190 Amendment A (t-10413 part 2): a run in host mode at version 2 says the provider, model and effort it runs, and the node
//! sends them on as the session events the window reads (`AgentSessionOptions.current_model`; `AgentSessionConfig` options `effort`,
//! `THOUGHT_LEVEL`, and `provider`, `MODEL_CONFIG`). Only from the run's own process (a child's values are dropped, its report still
//! counts), each value plain (a bad one is dropped alone), at most once a second per agent with the latest values winning, and never
//! from a run at version 1. The agent is the fake host (`agora-fake-agent --from-agora`), its script gated by files this test writes.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
use serde_json::Value;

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

/// The fake host's report answers (`report`, `child_report`) in the log, once at least `count` are there.
fn answers(file: &Path, count: usize) -> Vec<(String, Value)> {
    let end = Instant::now() + Duration::from_secs(40);
    loop {
        let got: Vec<(String, Value)> = std::fs::read_to_string(file)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|l| l["kind"] == "report" || l["kind"] == "child_report")
            .map(|l| {
                let event = l["event"]
                    .as_str()
                    .or_else(|| l["line"]["params"]["event"].as_str())
                    .unwrap_or_default()
                    .to_string();
                (
                    format!("{}:{event}", l["kind"].as_str().unwrap()),
                    l["answer"].clone(),
                )
            })
            .collect();
        if got.len() >= count {
            return got;
        }
        assert!(Instant::now() < end, "{got:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// What the node recorded of `agent`'s session: each `current_model`, and each config as `(id, category, current)`, in order.
type Said = (Vec<String>, Vec<Vec<(String, i32, String)>>);

fn said(n: &Node, agent: &AgentId) -> Said {
    let mut models = Vec::new();
    let mut configs = Vec::new();
    for event in n.events.events_after(0) {
        match event.body {
            Some(v1::event::Body::AgentSessionOptions(o)) if o.agent_id == agent.as_str() => {
                assert!(o.modes.is_empty() && o.models.is_empty(), "{o:?}");
                models.push(o.current_model);
            }
            Some(v1::event::Body::AgentSessionConfig(c)) if c.agent_id == agent.as_str() => {
                configs.push(
                    c.options
                        .into_iter()
                        .map(|o| {
                            assert!(o.choices.is_empty() && o.name.is_empty(), "{o:?}");
                            (o.id, o.category, o.current)
                        })
                        .collect(),
                );
            }
            _ => {}
        }
    }
    (models, configs)
}

/// Waits until what the node recorded of `agent` passes `done`.
fn said_until(n: &Node, agent: &AgentId, done: impl Fn(&Said) -> bool) -> Said {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let now = said(n, agent);
        if done(&now) {
            return now;
        }
        assert!(Instant::now() < end, "{now:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Starts `kind` until the node runs it in host mode at `protocol` (the node probes the program when it starts; a launch before the
/// answer runs as the screen kinds do).
fn start(c: &mut Client, n: &Node, kind: &str, protocol: u32) -> AgentId {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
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
        let agent = AgentId::new(&s.agent_id);
        if n.supervisor.lock().unwrap().host_protocol(&agent) == Some(protocol) {
            return agent;
        }
        assert!(Instant::now() < end, "{kind} never started in host mode");
        std::thread::sleep(Duration::from_millis(100));
    }
}

const HOST: &str = "[mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{socket}\"\n\
    [host]\nargs = [\"--from-agora\"]\nprobe = [\"--version\", \"--json\"]\n\
    version_path = \"hostProtocol.version\"\nversions_path = \"hostProtocol.agoraVersions\"\nmin = 1\n";

const EFFORT: i32 = v1::SessionConfigCategory::ThoughtLevel as i32;
const PROVIDER: i32 = v1::SessionConfigCategory::ModelConfig as i32;

#[test]
fn a_version_2_host_s_own_values_reach_the_window_and_nothing_else_does() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        eprintln!("skipped: no local sockets or terminals on this system");
        return;
    }
    let dir: PathBuf = std::env::temp_dir().join(format!("hostval-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let log = dir.join("host.log");
    // The only test of this file: the fake host finds its log through the environment the node passes on.
    std::env::set_var("AGORA_FAKE_HOST_LOG", &log);
    let gate =
        |n: u8| serde_json::to_string(&dir.join(format!("go{n}")).display().to_string()).unwrap();
    let script = dir.join("script.toml");
    std::fs::write(
        &script,
        format!(
            "[[step]]\nwait_file = {g1}\n\
             [[step]]\nreport = \"session_start\"\nprovider = \"anthropic\"\nmodel = \"opus\"\neffort = \"high\"\n\
             [[step]]\nchild_report = \"route_changed\"\nstate = \"working\"\nmodel = \"childmodel\"\n\
             [[step]]\nwait_file = {g2}\n\
             [[step]]\nreport = \"route_changed\"\nstate = \"working\"\nmodel = \"sonnet\"\neffort = \"bad value\"\n\
             [[step]]\nreport = \"route_changed\"\nstate = \"working\"\nprovider = \"https://evil.example\"\neffort = \"low\"\n\
             [[step]]\nwait_file = {g3}\n\
             [[step]]\nreport = \"route_changed\"\nstate = \"working\"\nmodel = \"\"\n",
            g1 = gate(1),
            g2 = gate(2),
            g3 = gate(3),
        ),
    )
    .unwrap();
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    let text = |s: &str| serde_json::to_string(s).unwrap();
    std::fs::write(
        manifests.join("hosted.toml"),
        format!(
            "kind = \"hosted\"\ndisplay_name = \"H\"\nversion = \"1\"\nmin_engine = 42\n\
             [process]\nlaunch = [{}, \"--host-script\", {}]\n{HOST}",
            text(&fake_agent_bin::path()),
            text(&script.display().to_string()),
        ),
    )
    .unwrap();
    // A tool that lists only version 1 (a script that answers the probe so and runs the fake host otherwise): its values are never
    // taken, since it was never told it may send them.
    #[cfg(unix)]
    let old_script = {
        use std::os::unix::fs::PermissionsExt;
        let old_script = dir.join("old.toml");
        std::fs::write(
            &old_script,
            "[[step]]\nreport = \"session_start\"\nprovider = \"anthropic\"\nmodel = \"oldmodel\"\neffort = \"high\"\n",
        )
        .unwrap();
        let tool = dir.join("oldtool");
        std::fs::write(
            &tool,
            format!(
                "#!/bin/sh\nif [ \"$1\" = --version ]; then printf '%s\\n' '{{\"hostProtocol\":{{\"version\":1,\"agoraVersions\":[1]}}}}'; exit 0; fi\nexec {} \"$@\"\n",
                text(&fake_agent_bin::path()),
            ),
        )
        .unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(
            manifests.join("oldhost.toml"),
            format!(
                "kind = \"oldhost\"\ndisplay_name = \"O\"\nversion = \"1\"\nmin_engine = 42\n\
                 [process]\nlaunch = [{}, \"--host-script\", {}]\n{HOST}",
                text(&tool.display().to_string()),
                text(&old_script.display().to_string()),
            ),
        )
        .unwrap();
        old_script
    };
    let n = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-t10413".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: vec![repo],
        limits: NodeLimits::default(),
    })
    .unwrap();
    let mut c = Client::connect(n.socket().unwrap()).unwrap();
    let agent = start(&mut c, &n, "hosted", 2);

    // `session_start` with all three: sent at once. A child's `route_changed` is taken (it carries no mail) but its model is not.
    std::fs::write(dir.join("go1"), "").unwrap();
    let got = answers(&log, 2);
    let first = said_until(&n, &agent, |(models, _)| !models.is_empty());
    // Past the gap and a few ticks, so a child's value, had it been taken, would have been sent (not replaced by the next one).
    std::thread::sleep(Duration::from_millis(1500));
    let after_child = said(&n, &agent);
    std::fs::write(dir.join("go2"), "").unwrap();
    // A bad effort is dropped alone (the model is taken); a provider with `://` is dropped alone (the effort is taken). Both come
    // within the second of the first send, so they wait for its gap, the latest winning.
    let got2 = answers(&log, 4);
    let second = said_until(&n, &agent, |(models, configs)| {
        models.last().is_some_and(|m| m == "sonnet")
            && configs
                .last()
                .is_some_and(|c| c.iter().any(|o| o.2 == "low"))
    });
    std::fs::write(dir.join("go3"), "").unwrap();
    let got3 = answers(&log, 5);
    // An empty model says it is not known now.
    let third = said_until(&n, &agent, |(models, _)| models.len() > second.0.len());

    #[cfg(unix)]
    let old = {
        let old = start(&mut c, &n, "oldhost", 1);
        // Its `session_start` is the sixth answer, and taken; past the gap and a few ticks, nothing of its values was recorded.
        let got = answers(&log, 6);
        assert_eq!(got[5].0, "report:session_start", "{got:?}");
        assert_eq!(got[5].1["result"]["accepted"], true, "{got:?}");
        std::thread::sleep(Duration::from_millis(1500));
        assert!(old_script.exists());
        said(&n, &old)
    };
    drop(c);
    drop(n);
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(got[0].0, "report:session_start");
    assert_eq!(got[0].1["result"]["accepted"], true, "{got:?}");
    assert_eq!(got[1].0, "child_report:route_changed");
    assert_eq!(
        got[1].1["result"]["accepted"], true,
        "a child's report still counts: {got:?}"
    );
    assert_eq!(first.0, ["opus"]);
    assert_eq!(after_child, first, "a child's values are never taken");
    assert_eq!(
        first.1,
        [vec![
            ("effort".to_string(), EFFORT, "high".to_string()),
            ("provider".to_string(), PROVIDER, "anthropic".to_string()),
        ]]
    );
    for (_, answer) in &got2[2..] {
        assert_eq!(
            answer["result"]["accepted"], true,
            "a bad value never refuses its report: {got2:?}"
        );
    }
    // The first change goes at once (the gap has passed) and the second within its gap, so it waits; a slow machine may send each on
    // its own (`host_values`' unit tests hold the gap exactly).
    assert_eq!(second.0.first().map(String::as_str), Some("opus"));
    assert!(second.0[1..].iter().all(|m| m == "sonnet"), "{second:?}");
    assert_eq!(
        second.1.last().unwrap(),
        &vec![
            ("effort".to_string(), EFFORT, "low".to_string()),
            ("provider".to_string(), PROVIDER, "anthropic".to_string()),
        ]
    );
    assert_eq!(got3[4].1["result"]["accepted"], true, "{got3:?}");
    assert_eq!(third.0.last().map(String::as_str), Some(""));
    #[cfg(unix)]
    assert_eq!(
        old,
        (Vec::new(), Vec::new()),
        "a version 1 run's values are never taken"
    );
}
