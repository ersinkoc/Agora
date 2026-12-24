//! F519060 (t-13705): a kept terminal agent's tokens, read from the usage file its tool writes (ADR-0042), are counted once, also when
//! its node restarts and takes it up (the same process): the node keeps what it read (`usage-read.json`) and goes on from there; with
//! nothing kept (the first restart into a version that keeps it) the files go on from their end, never from their start.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::holder::HolderSetup;
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A home with one agent kind, `k`, whose launch command is `launch`.
struct Rig {
    root: PathBuf,
    folder: PathBuf,
}

impl Rig {
    fn new(tag: &str, launch: &[String]) -> Rig {
        static N: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "agora-hn-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("manifests")).expect("manifests");
        fake_agent_bin::hide_installed_host(&root, &root.join("manifests"));
        std::fs::create_dir_all(root.join("data")).expect("data");
        let folder = root.join("work");
        std::fs::create_dir_all(&folder).expect("work");
        let launch = serde_json::to_string(launch).expect("launch");
        std::fs::write(
            root.join("manifests/k.toml"),
            format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n"),
        )
        .expect("manifest");
        agora_platform::ensure_private_dir(&root.join("run")).expect("run folder");
        let me = std::process::id();
        let start = agora_platform::process_start_time(me).expect("own start time");
        std::fs::write(root.join("run/node.lock"), format!("{me} {start} test\n")).expect("lock");
        Rig { root, folder }
    }

    fn cfg(&self) -> NodeConfig {
        NodeConfig {
            resume_all: false,
            node_id: "hold-node".into(),
            socket: self.root.join("n.sock"),
            data_dir: self.root.join("data"),
            worktree_root: self.root.join("worktrees"),
            manifests_dir: self.root.join("manifests"),
            projects: vec![],
            limits: NodeLimits::default(),
        }
    }

    fn setup(&self) -> HolderSetup {
        HolderSetup {
            home: self.root.clone(),
            exe: AGORA.into(),
        }
    }

    /// A node that starts agents through the holder.
    fn node(&self) -> Node {
        Node::start_with_holder(&self.cfg(), Some(self.setup())).expect("node")
    }

    /// A user-started agent of kind `k` in the work folder; returns its id.
    fn launch(&self, node: &Node) -> String {
        self.launch_with(node, &[])
    }

    /// [`Self::launch`] with these launch options, each confirmed (as the window does for one that skips permissions).
    fn launch_with(&self, node: &Node, options: &[&str]) -> String {
        let mut c = Client::connect(node.socket().unwrap()).expect("control");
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
                path: info.path.clone(),
                project_id: info.project_id.clone(),
                kind: "k".into(),
                launch_options: options.iter().map(|o| (*o).to_string()).collect(),
                confirmed_launch_options: options.iter().map(|o| (*o).to_string()).collect(),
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

    fn hold_pid_file(&self) -> PathBuf {
        self.root.join("run/hold.pid")
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Ok(text) = std::fs::read_to_string(self.hold_pid_file()) {
            if let Some(pid) = text
                .split_whitespace()
                .next()
                .and_then(|p| p.parse::<u32>().ok())
            {
                let _ = agora_platform::terminate_process(pid);
            }
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn holder_here() -> bool {
    static JOINED: std::sync::Once = std::sync::Once::new();
    JOINED.call_once(|| {
        if cfg!(windows) && agora_platform::HOLDER_BUILT {
            let mut c = Command::new(AGORA);
            c.arg("--version")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let mut b = agora_platform::spawn_bound(&mut c).expect("start bound");
            let _ = b.child.wait();
        }
    });
    agora_platform::HOLDER_BUILT
}

/// The tokens the node logged for `id`.
fn logged(node: &Node, id: &str) -> (u64, u64) {
    node.events
        .events_after(0)
        .iter()
        .filter_map(|e| match &e.body {
            Some(v1::event::Body::AgentUsageReported(u)) if u.agent_id == id => {
                Some((u.input_tokens, u.output_tokens))
            }
            _ => None,
        })
        .fold((0, 0), |(i, o), (a, b)| (i + a, o + b))
}

/// The test process's `HOME`, which each case sets for the node to read `{home}` from: the cases take turns, since two at once read
/// each other's files (one node looked in the other case's home and never saw its usage). HOME is not given back: only they read it.
static HOME_TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// One kept agent of kind `k` whose usage file the fake agent starts (1 in, 1 out); `keep` says whether the node's kept reads are there
/// at the restart. Returns the logged total after the lines (2, 3) before the restart, (4, 4) while the node is away and (5, 7) after.
fn over_a_restart(tag: &str, keep: bool) -> Option<(u64, u64)> {
    if !holder_here() || !agora_platform::PTY_SUPPORTED {
        return None;
    }
    // A case that failed while holding it leaves nothing behind that the next one needs.
    let _turn = HOME_TURN.lock().unwrap_or_else(|e| e.into_inner());
    let script_dir =
        std::env::temp_dir().join(format!("agora-usage-restart-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&script_dir);
    std::fs::create_dir_all(&script_dir).unwrap();
    let script = script_dir.join("k.toml");
    std::fs::write(&script, "[[frame]]\ntext = \"ready\"\ntranscript = \"{}\"\n[[frame]]\ntext = \"waiting\"\ndelay_ms = 600000\n").unwrap();
    let launch = vec![
        fake_agent_bin::path(),
        "--script".into(),
        script.to_string_lossy().into_owned(),
    ];
    let rig = Rig::new(tag, &launch);
    let home = rig.root.join("home");
    let file = home.join("logs/k/session.jsonl");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let quote = |s: &str| serde_json::to_string(s).unwrap();
    let manifest = rig.root.join("manifests/k.toml");
    let mut text = std::fs::read_to_string(&manifest).unwrap();
    text.push_str(&format!(
        "[process.env]\nAGORA_FAKE_TRANSCRIPT = {}\n[usage]\nsource = \"file\"\n[usage.file]\nglob = \"{{home}}/logs/k/*.jsonl\"\nformat = \"jsonl\"\nselect = {{ path = \"type\", equals = \"usage\" }}\ncwd = \"cwd\"\nmodel = \"model\"\ninput = \"in\"\noutput = \"out\"\nmode = \"delta\"\n",
        quote(file.to_str().unwrap())
    ));
    std::fs::write(&manifest, text.replace("min_engine = 1", "min_engine = 30")).unwrap();
    std::env::set_var("HOME", &home);
    let node = rig.node();
    let id = rig.launch(&node);
    wait_for("the usage line in the agent's file", || {
        std::fs::read_to_string(&file).is_ok_and(|t| t.contains("\"usage\""))
    });
    wait_for("the usage in the node's log", || {
        logged(&node, &id) == (1, 1)
    });
    let first: serde_json::Value = serde_json::from_str(
        std::fs::read_to_string(&file)
            .unwrap()
            .lines()
            .next()
            .unwrap(),
    )
    .unwrap();
    let write = |input: u64, output: u64| {
        use std::io::Write;
        let line = serde_json::json!({"type":"usage","cwd":first["cwd"],"model":"m","in":input,"out":output});
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .unwrap();
        writeln!(f, "{line}").unwrap();
    };
    let settled = |node: &Node, from: (u64, u64)| {
        let end = Instant::now() + Duration::from_secs(20);
        let mut now = logged(node, &id);
        while now == from && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(100));
            now = logged(node, &id);
        }
        std::thread::sleep(Duration::from_secs(7));
        logged(node, &id)
    };
    write(2, 3);
    assert_eq!(settled(&node, (1, 1)), (3, 4), "a new line is counted once");
    drop(node);
    let kept = rig.root.join("data/usage-read.json");
    if keep {
        assert!(kept.exists(), "a clean stop keeps what was read");
    } else {
        let _ = std::fs::remove_file(&kept);
    }
    write(4, 4);
    let node = rig.node();
    std::thread::sleep(Duration::from_secs(6));
    write(5, 7);
    let after = settled(&node, (3, 4));
    drop(node);
    let _ = std::fs::remove_dir_all(&script_dir);
    Some(after)
}

#[test]
fn a_kept_agents_file_usage_goes_on_from_what_its_node_kept_over_a_restart() {
    // Every line once, also the one written while the node was away.
    if let Some(after) = over_a_restart("kept", true) {
        assert_eq!(
            after,
            (12, 15),
            "each line of the kept agent's file counted once"
        );
    }
}

#[test]
fn with_nothing_kept_a_taken_up_agents_file_goes_on_from_its_end() {
    // The first restart into this version: nothing kept, so the file goes on from where it ended when the node first looked. The line
    // written while the node was away is not counted (a known undercount, once); nothing is counted twice.
    if let Some(after) = over_a_restart("unkept", false) {
        assert_eq!(
            after,
            (8, 11),
            "a taken-up agent's file was counted again from its start"
        );
    }
}
