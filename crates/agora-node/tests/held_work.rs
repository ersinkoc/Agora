//! ADR-0173 (t-5974 step 4): the held-work notice end to end. A real node, two `agora-fake-agent` agents in one selected folder of a
//! one-machine project, a git folder with a bare upstream holding an unpushed commit, an uncommitted file nobody leases and one an
//! agent leases. The watch's clock is moved forward (the `test-clock` feature, this crate's own tests only), so the work is aged past
//! the 2-hour threshold in seconds: the folder's agents are told of the unleased file and the commit (never the leased file), and once
//! the work is committed and pushed nobody is told again. One test in this file: the clock is the process's.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agora_core::AgentId;
use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
use serde_json::{json, Value};

const MIN: u64 = 60 * 1000;

fn now_ms() -> u64 {
    u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

struct Env {
    root: PathBuf,
    folder: PathBuf,
    node: Option<Node>,
}

impl Drop for Env {
    fn drop(&mut self) {
        self.node = None;
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Env {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("manifests")).unwrap();
        std::fs::create_dir_all(root.join("data")).unwrap();
        // The folder, with its upstream: one pushed commit, then one that is not pushed.
        let up = root.join("up.git");
        std::fs::create_dir_all(&up).unwrap();
        git(&up, &["init", "-q", "--bare", "-b", "main"]);
        let folder = root.join("work");
        std::fs::create_dir_all(&folder).unwrap();
        git(&folder, &["init", "-q", "-b", "main"]);
        std::fs::write(folder.join("README"), "one\n").unwrap();
        git(&folder, &["add", "README"]);
        git(&folder, &["commit", "-q", "-m", "pushed"]);
        git(&folder, &["remote", "add", "origin", up.to_str().unwrap()]);
        git(&folder, &["push", "-q", "-u", "origin", "main"]);
        std::fs::write(folder.join("README"), "two\n").unwrap();
        git(&folder, &["commit", "-q", "-am", "not pushed"]);
        // Uncommitted: one file nobody leases, one an agent leases.
        std::fs::write(folder.join("loose.txt"), "nobody holds this\n").unwrap();
        std::fs::write(folder.join("leased.txt"), "an agent holds this\n").unwrap();
        // An agent that keeps running and does nothing.
        std::fs::write(root.join("hold.toml"), "[[frame]]\ntext = \"READY\"\n[[frame]]\ntext = \"\"\nclear = false\ndelay_ms = 120000\n").unwrap();
        let launch = serde_json::to_string(&vec![
            fake_agent_bin::path(),
            "--script".into(),
            root.join("hold.toml").to_string_lossy().into_owned(),
        ])
        .unwrap();
        std::fs::write(
            root.join("manifests/hold.toml"),
            format!("kind = \"hold\"\ndisplay_name = \"Hold\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n"),
        )
        .unwrap();
        let node = Node::start(&NodeConfig {
            resume_all: false,
            node_id: "node-held".into(),
            socket: root.join("n.sock"),
            data_dir: root.join("data"),
            worktree_root: root.join("worktrees"),
            manifests_dir: fake_agent_bin::guarded_manifests(root.join("manifests")),
            projects: vec![],
            limits: NodeLimits::default(),
        })
        .unwrap();
        Self {
            root,
            folder,
            node: Some(node),
        }
    }

    fn node(&self) -> &Node {
        self.node.as_ref().unwrap()
    }

    /// An agent started in the folder, as Start an agent does: its id.
    fn launch(&self) -> String {
        let mut c = Client::connect(self.node().socket().unwrap()).unwrap();
        let info = match c
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: self.folder.to_string_lossy().into_owned(),
                create_project_id: false,
                authorization: None,
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::DirectoryInfo(i)) => i,
            other => panic!("{other:?}"),
        };
        match c
            .call(Cmd::AgentLaunch(v1::AgentLaunch {
                path: info.path,
                project_id: info.project_id,
                kind: "hold".into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::AgentLaunch(r)) => r.agent_id,
            other => panic!("{other:?}"),
        }
    }

    /// The `workspace` notices in `agent`'s inbox (the hub-from notice a one-machine project's node delivers), their bodies.
    fn notices(&self, agent: &str) -> Vec<Value> {
        let mesh = self.node().mesh.mesh();
        let m = mesh.lock().unwrap();
        m.inbox(&AgentId::new(agent), None, 500)
            .unwrap_or_default()
            .into_iter()
            .filter(|msg| msg.provenance.from.as_str().ends_with("workspace"))
            .map(|msg| serde_json::from_str(&msg.body).unwrap())
            .collect()
    }
}

#[test]
fn a_folders_agents_are_told_of_work_held_past_the_threshold_and_not_again_once_it_is_pushed() {
    // Before the node starts: its watch's first tick would otherwise wait the default 15 s while the loop below moves the clock.
    agora_node::held_watch::set_tick_for_tests(Duration::from_millis(500));
    let env = Env::new();
    let a = env.launch();
    let b = env.launch();
    // Agent a leases one of the two files, for longer than the clock will move: the lease is judged on the watch's moved
    // clock, which the loops below move up to about 60 h on a slow machine (10 minutes a step), so a day was not enough.
    {
        let mesh = env.node().mesh.mesh();
        let mut m = mesh.lock().unwrap();
        let r = agora_mesh::mcp::board_tool(
            &AgentId::new(a.as_str()),
            "lease_acquire",
            &json!({"paths": ["leased.txt"], "ttl_s": 30 * 86_400}),
            &mut m,
            now_ms(),
        )
        .unwrap();
        assert_ne!(r["isError"], true, "{r}");
    }
    // The clock moves 10 minutes each real tenth of a second: a look every 5 minutes of it, the 2-hour threshold in a few seconds.
    let told = |agent: &str| env.notices(agent);
    let end = Instant::now() + Duration::from_secs(30);
    while told(&a).is_empty() || told(&b).is_empty() {
        assert!(Instant::now() < end, "no notice within 30 s");
        agora_node::held_watch::advance_clock_for_tests(10 * MIN);
        std::thread::sleep(Duration::from_millis(100));
    }
    for agent in [&a, &b] {
        let n = &told(agent)[0];
        assert_eq!(n["workspace"], "held", "{n}");
        assert_eq!(
            n["first_paths"],
            json!(["loose.txt"]),
            "only the unleased file: {n}"
        );
        assert_eq!(n["held_paths"], 1, "{n}");
        assert_eq!(n["ahead_commits"], 1, "{n}");
        // Held for the threshold at least, on the watch's (moved) clock.
        let since = n["oldest_held_ms"].as_u64().unwrap();
        assert!(
            agora_node::held_watch::now_ms().saturating_sub(since) >= 2 * 60 * MIN,
            "{n}"
        );
        assert_eq!(
            n["ahead_since_ms"], since,
            "the commit and the file were first seen at the same look: {n}"
        );
        let mut working: Vec<String> =
            serde_json::from_value(n["agents_working_here"].clone()).unwrap();
        working.sort();
        let mut both = vec![a.clone(), b.clone()];
        both.sort();
        assert_eq!(working, both, "{n}");
    }
    // Committed and pushed: the next look finds nothing held, and nobody is told again, however far the clock moves.
    git(&env.folder, &["add", "-A"]);
    git(&env.folder, &["commit", "-q", "-m", "done"]);
    git(&env.folder, &["push", "-q"]);
    // A tick that had looked before the push may still say it once: let two more ticks pass (each looks again) before counting.
    for _ in 0..12 {
        agora_node::held_watch::advance_clock_for_tests(10 * MIN);
        std::thread::sleep(Duration::from_millis(100));
    }
    let before = (told(&a).len(), told(&b).len());
    let quiet = Instant::now() + Duration::from_secs(5);
    while Instant::now() < quiet {
        agora_node::held_watch::advance_clock_for_tests(10 * MIN);
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(
        (told(&a).len(), told(&b).len()),
        before,
        "told again after the work was pushed"
    );
}
