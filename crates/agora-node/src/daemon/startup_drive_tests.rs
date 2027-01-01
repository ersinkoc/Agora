//! t-18818: controlled startup waits. Hooks are per unique fixture, absent outside tests.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::LazyLock;

#[derive(Default)]
struct Hooks {
    root: PathBuf,
    checkout: Option<git::CheckoutInfo>,
    limit: Option<Duration>,
    identity: Option<Arc<dyn Fn() + Send + Sync>>,
    resume: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
}

static HOOKS: LazyLock<Mutex<HashMap<String, Arc<Hooks>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn resume_probe(ctx: &ControlContext) -> bool {
    let hook = HOOKS.lock().unwrap().get(&ctx.node_id).cloned();
    hook.and_then(|h| h.resume.clone()).is_some_and(|f| f())
}

fn of_root(root: &Path) -> Option<Arc<Hooks>> {
    HOOKS
        .lock()
        .unwrap()
        .values()
        .find(|h| h.root == root)
        .cloned()
}

pub(crate) fn checkout(root: &Path) -> Option<git::CheckoutInfo> {
    of_root(root).and_then(|h| h.checkout.clone())
}

pub(crate) fn checkout_limit(paths: &[PathBuf]) -> Option<Duration> {
    paths.first().and_then(|p| of_root(p)).and_then(|h| h.limit)
}

pub(crate) fn before_identity(root: &Path) {
    if let Some(f) = of_root(root).and_then(|h| h.identity.clone()) {
        f();
    }
}

struct Rig {
    root: PathBuf,
    cfg: NodeConfig,
}

impl Rig {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = format!(
            "startup18818-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        );
        let root = std::env::temp_dir().join(&id);
        fs::create_dir_all(root.join("data")).unwrap();
        fs::create_dir_all(root.join("project")).unwrap();
        let cfg = NodeConfig {
            node_id: id,
            socket: root.join("n.sock"),
            data_dir: root.join("data"),
            worktree_root: root.join("worktrees"),
            manifests_dir: crate::supervisor::fake_agent_bin::guarded_manifests(
                root.join("manifests"),
            ),
            projects: vec![],
            resume_all: false,
            limits: Default::default(),
        };
        Self { root, cfg }
    }

    fn hooks(&self, hooks: Hooks) {
        assert!(HOOKS
            .lock()
            .unwrap()
            .insert(self.cfg.node_id.clone(), Arc::new(hooks))
            .is_none());
    }

    fn resumable_manifest(&self) {
        // The real resume controls need a live process, not the fake agent's usage error.
        let script = self.root.join("resume.toml");
        fs::write(&script, "[[frame]]\ntext = \"up\\n\"\ndelay_ms = 600000\n").unwrap();
        let launch = vec![
            crate::supervisor::fake_agent_bin::path(),
            "--script".to_owned(),
            script.to_string_lossy().into_owned(),
        ];
        let mut resume = launch.clone();
        resume.extend(["--session-id".to_owned(), "{session_id}".to_owned()]);
        let launch = serde_json::to_string(&launch).unwrap();
        let resume = serde_json::to_string(&resume).unwrap();
        fs::write(self.cfg.manifests_dir.join("probe.toml"), format!(
            "kind = \"probe\"\ndisplay_name = \"P\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n[resume]\nargv = {resume}\n"
        )).unwrap();
    }

    fn interrupted(&mut self) {
        self.cfg.resume_all = true;
        self.resumable_manifest();
        let ledger = crate::ledger::Ledger::open(&self.cfg.data_dir, 1_000).unwrap();
        ledger.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-1".into(),
                project_id: "p".into(),
                node_id: self.cfg.node_id.clone(),
                worktree_id: self.root.join("project").to_string_lossy().into_owned(),
                kind: "probe".into(),
                level: 1,
                ..Default::default()
            }),
            1_001,
        );
        ledger.observe(
            &Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: "agent-1".into(),
                session_id: "session-1".into(),
            }),
            1_002,
        );
        ledger.observe(
            &Body::AgentStateChanged(v1::AgentStateChanged {
                agent_id: "agent-1".into(),
                state: v1::AgentState::Idle as i32,
                reported: false,
            }),
            1_003,
        );
        ledger.flush().unwrap();
    }

    fn real_interrupted(&mut self) {
        const PROJECT: &str = "673f38ee-a010-4f69-8c85-9713f44f7fc4";
        let recorded_project = agora_core::ProjectId::portable(PROJECT)
            .unwrap()
            .to_string();
        let project = agora_platform::canonicalize_plain(&self.root.join("project")).unwrap();
        fs::write(
            project.join(crate::directory::METADATA),
            format!(r#"{{"project_id":"{PROJECT}"}}"#),
        )
        .unwrap();
        self.resumable_manifest();
        let ledger = crate::ledger::Ledger::open(&self.cfg.data_dir, 1_000).unwrap();
        let path = project.to_string_lossy().into_owned();
        let workspace = format!("directory:{path}");
        ledger.observe(
            &Body::WorkspaceRegistered(v1::WorkspaceRegistered {
                workspace_id: workspace.clone(),
                node_id: self.cfg.node_id.clone(),
                project_id: recorded_project.clone(),
                path,
                git_root: String::new(),
                branch: String::new(),
                managed_worktree: false,
                files_changed: 0,
            }),
            1_001,
        );
        ledger.observe(
            &Body::AgentWorkspaceBound(v1::AgentWorkspaceBound {
                agent_id: "agent-1".into(),
                workspace_id: workspace,
            }),
            1_001,
        );
        ledger.observe(
            &Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-1".into(),
                project_id: recorded_project,
                node_id: self.cfg.node_id.clone(),
                kind: "probe".into(),
                level: 1,
                ..Default::default()
            }),
            1_001,
        );
        ledger.observe(
            &Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: "agent-1".into(),
                session_id: "session-1".into(),
            }),
            1_002,
        );
        ledger.flush().unwrap();
        // The real round below and the manual command are released together by the test.
        self.cfg.resume_all = false;
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        HOOKS.lock().unwrap().remove(&self.cfg.node_id);
        assert!(
            self.root.is_absolute() && self.root.parent() == Some(std::env::temp_dir().as_path())
        );
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn hold() -> (Arc<dyn Fn() + Send + Sync>, Receiver<()>, Sender<()>) {
    let (entered, entered_rx) = channel();
    let (release, release_rx) = channel();
    let release_rx = Mutex::new(release_rx);
    let f = Arc::new(move || {
        entered.send(()).unwrap();
        release_rx
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(30))
            .unwrap();
    });
    (f, entered_rx, release)
}

#[test]
fn t18818_control_serves_while_the_first_resume_round_waits() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let mut rig = Rig::new("first-round");
    rig.interrupted();
    let (blocked, entered, release) = hold();
    rig.hooks(Hooks {
        resume: Some(Arc::new(move || {
            blocked();
            true
        })),
        ..Default::default()
    });
    let cfg = rig.cfg.clone();
    let start = std::thread::spawn(move || Node::start(&cfg));
    let reached = entered.recv_timeout(Duration::from_secs(20));
    let served =
        crate::control::Client::connect_within(&rig.cfg.socket, Duration::from_secs(1)).is_ok();
    let _ = release.send(());
    let node = start.join().unwrap().unwrap();
    drop(node);
    assert!(
        reached.is_ok(),
        "fixture never reached the first resume round"
    );
    assert!(
        served,
        "the first resume round kept the control service from answering"
    );
}

#[test]
fn t18818_failed_control_start_never_runs_the_first_resume_round() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let mut rig = Rig::new("failed-start");
    rig.interrupted();
    let calls = Arc::new(AtomicU64::new(0));
    let seen = Arc::clone(&calls);
    rig.hooks(Hooks {
        resume: Some(Arc::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
            true
        })),
        ..Default::default()
    });
    // A valid parent passes the early path checks. The actual control bind must fail later.
    let occupied = agora_platform::local_listen(&rig.cfg.socket).unwrap();
    let result = Node::start(&rig.cfg);
    drop(occupied);
    assert!(result.is_err(), "fixture socket should fail to bind");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "a failed startup ran an automatic resume"
    );
}

#[test]
fn t18818_portable_identity_is_inside_the_project_batch_deadline() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let mut rig = Rig::new("portable");
    let project = rig.root.join("project");
    rig.cfg.projects.push(project.clone());
    let (blocked, entered, release) = hold();
    let identity =
        agora_core::ProjectId::new(Some("https://github.com/acme/demo.git"), &"a".repeat(40))
            .unwrap();
    rig.hooks(Hooks {
        root: project.clone(),
        checkout: Some(git::CheckoutInfo {
            root: project.clone(),
            project: identity,
        }),
        limit: Some(Duration::from_millis(100)),
        identity: Some(blocked),
        ..Default::default()
    });
    let cfg = rig.cfg.clone();
    let (returned, result) = channel();
    let start = std::thread::spawn(move || {
        assert!(returned.send(Node::start(&cfg)).is_ok());
    });
    let reached = entered.recv_timeout(Duration::from_secs(20));
    let early = result.recv_timeout(Duration::from_secs(3));
    let returned_in_time = early.is_ok();
    let _ = release.send(());
    let node = match early {
        Ok(n) => n.unwrap(),
        Err(_) => result
            .recv_timeout(Duration::from_secs(20))
            .unwrap()
            .unwrap(),
    };
    start.join().unwrap();
    let missing = node.missing_projects.clone();
    drop(node);
    assert!(
        reached.is_ok(),
        "fixture never reached the portable identity read"
    );
    assert!(
        returned_in_time,
        "portable identity reading escaped the project batch deadline"
    );
    assert_eq!(
        missing,
        [project],
        "unanswered identity must stay unavailable for this run"
    );
}

fn starts(node: &Node) -> usize {
    node.events
        .events_after(0)
        .into_iter()
        .filter(|e| matches!(&e.body, Some(Body::AgentStarted(a)) if a.agent_id == "agent-1"))
        .count()
}

#[test]
fn t18818_manual_and_automatic_resume_pressed_together_start_once() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let mut rig = Rig::new("resume-race");
    rig.real_interrupted();
    let node = Node::start(&rig.cfg).unwrap();
    assert!(
        node.supervisor.lock().unwrap().resumable("probe"),
        "fixture manifest cannot resume"
    );
    assert!(
        node.ledger.get("agent-1").unwrap().interrupted(),
        "fixture is not interrupted"
    );
    let release = Arc::new(std::sync::Barrier::new(3));
    let auto_ctx = Arc::clone(&node.commands);
    let auto_ledger = Arc::clone(&node.ledger);
    let auto_release = Arc::clone(&release);
    let auto = std::thread::spawn(move || {
        let waiting = Mutex::new(std::collections::VecDeque::from(["agent-1".to_owned()]));
        auto_release.wait();
        super::workers::resume_round(&auto_ctx, &auto_ledger, &waiting, false);
    });
    let person_ctx = Arc::clone(&node.commands);
    let person_release = Arc::clone(&release);
    let person = std::thread::spawn(move || {
        person_release.wait();
        let _admitted = person_ctx.admit().expect("fixture node is still serving");
        crate::control::resume_agent_by_person(&person_ctx, "agent-1", false)
    });
    release.wait();
    auto.join().unwrap();
    let person_result = person.join().unwrap();
    let count = starts(&node);
    let views = node.supervisor.lock().unwrap().list();
    let own = views
        .iter()
        .filter(|v| v.id.as_str() == "agent-1" && v.running)
        .count();
    drop(node);
    assert_eq!(count, 1, "manual result: {person_result:?}");
    assert_eq!(own, 1, "one real fake-agent process should be running");
}

#[test]
fn t18818_stop_before_the_next_launch_keeps_the_agent_interrupted() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let mut rig = Rig::new("resume-stop");
    rig.real_interrupted();
    let node = Node::start(&rig.cfg).unwrap();
    let (blocked, entered, release) = hold();
    rig.hooks(Hooks {
        resume: Some(Arc::new(move || {
            blocked();
            false
        })),
        ..Default::default()
    });
    let ctx = Arc::clone(&node.commands);
    let ledger = Arc::clone(&node.ledger);
    let round = std::thread::spawn(move || {
        let waiting = Mutex::new(std::collections::VecDeque::from(["agent-1".to_owned()]));
        super::workers::resume_round(&ctx, &ledger, &waiting, false);
    });
    let reached = entered.recv_timeout(Duration::from_secs(20));
    node.stop.store(true, Ordering::Release);
    let _ = release.send(());
    round.join().unwrap();
    let count = starts(&node);
    let still_interrupted = node.ledger.get("agent-1").unwrap().interrupted();
    let cooldown = node.ledger.get("agent-1").unwrap().auto_resumed_at_ms;
    drop(node);
    assert!(
        reached.is_ok(),
        "fixture never reached the round before its next launch"
    );
    assert_eq!(count, 0);
    assert!(still_interrupted);
    assert_eq!(cooldown, 0);
}
