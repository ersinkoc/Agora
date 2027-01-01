//! ADR-0060: a real node restart. Agents are started with `agora-fake-agent` (never a real agent), the node object is dropped (its
//! agents die with it, as when a machine stops), a new node starts on the same data folder, the agents are interrupted, and Resume
//! brings them back under the same id with the same session id.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
mod resume_git;
use agora_node::{
    control::Client,
    daemon::{Node, NodeConfig},
    supervisor::NodeLimits,
};
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
use resume_git::{first_commit, git_in};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

fn fake() -> String {
    fake_agent_bin::path()
}

const SENTENCE: &str =
    "The session was cut off by a restart. Check the state first, then carry on.";

fn supported() -> bool {
    agora_platform::PTY_SUPPORTED && agora_platform::LOCAL_SOCKETS_SUPPORTED
}

/// How long one environment may live before its test is called hung (#1011). The suite takes under a minute; a hang used to run until
/// the CI step's 25-minute limit, with the scratch agents still alive, because a call to the node (or a node's own stop) can block
/// where no wait below is checking the time.
const HUNG_AFTER: Duration = Duration::from_secs(300);

/// Watches one environment from another thread: if it is still there after [`HUNG_AFTER`], it says what the test was doing and what
/// the folder holds, ends this process's scratch agents (none of it needs a lock a stuck thread may hold), and ends the test run with
/// a failure. Disarmed when dropped.
struct Watchdog {
    done: Arc<(Mutex<bool>, Condvar)>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Watchdog {
    fn arm(root: PathBuf, doing: Arc<Mutex<String>>) -> Self {
        let done = Arc::new((Mutex::new(false), Condvar::new()));
        let seen = Arc::clone(&done);
        let thread = std::thread::spawn(move || {
            let end = Instant::now() + HUNG_AFTER;
            let (lock, wake) = &*seen;
            let mut finished = lock.lock().unwrap_or_else(|e| e.into_inner());
            while !*finished {
                let Some(left) = end.checked_duration_since(Instant::now()) else {
                    break;
                };
                finished = wake
                    .wait_timeout(finished, left)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
            if *finished {
                return;
            }
            let doing = doing.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let said = format!(
                "{} hung for {HUNG_AFTER:?} while {doing}\n{}ended the scratch agents: {:?}\n",
                root.display(),
                folder_state(&root),
                end_scratch_agents(None)
            );
            // Straight to the standard error: the test harness holds back what `eprintln!` says until a test ends, and this one will not.
            let _ = std::io::Write::write_all(&mut std::io::stderr(), said.as_bytes());
            std::process::exit(101);
        });
        Self {
            done,
            thread: Some(thread),
        }
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        let (lock, wake) = &*self.done;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
        wake.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Ends the fake agents this test process started (`only`: just these pids), without asking any node: a node whose thread is stuck may
/// hold the lock that knows them. Each process is identified first; only an identity that names a fake agent and is still this
/// process's child is ended, and only while it is still that process (a pid can be given again). One that cannot be identified is
/// left alone and said so (on Windows its node's job ends it with the node). Says which pids it ended.
fn end_scratch_agents(only: Option<&[u32]>) -> Vec<u32> {
    let mut ended = Vec::new();
    let is_child = |pid: u32| {
        agora_platform::process_children(std::process::id()).is_ok_and(|c| c.contains(&pid))
    };
    for pid in agora_platform::process_children(std::process::id()).unwrap_or_default() {
        if only.is_some_and(|o| !o.contains(&pid)) {
            continue;
        }
        match end_if_ours(
            pid,
            agora_platform::process_identity,
            is_child,
            agora_platform::kill_process_if_same,
        ) {
            Ending::Ended => ended.push(pid),
            Ending::NotOurs | Ending::Gone => {}
            // Straight to the standard error: this may run on the watchdog's thread just before the process exits.
            Ending::Skipped(why) => {
                let _ = std::io::Write::write_all(
                    &mut std::io::stderr(),
                    format!("left child {pid} alone: it cannot be identified ({why})\n").as_bytes(),
                );
            }
        }
    }
    ended
}

/// What [`end_if_ours`] did with one pid.
#[derive(Debug, PartialEq, Eq)]
enum Ending {
    Ended,
    /// The identity read names no fake agent, or that pid is no longer this process's child: nothing was signalled.
    NotOurs,
    /// It was no longer the process that was identified (or had ended): nothing was signalled.
    Gone,
    /// It could not be identified, so nothing was signalled.
    Skipped(String),
}

/// Ends `pid` only through the identity read first (`identify`): that identity must name a fake agent, the pid must still be this
/// process's child after it was read (`is_child`), and `kill_if_same` signals only the process that identity names. A pid that cannot
/// be identified is never signalled by its bare number, which may by now name another process (Codex review of #1030).
fn end_if_ours(
    pid: u32,
    identify: impl Fn(u32) -> std::io::Result<agora_platform::ProcessIdentity>,
    is_child: impl Fn(u32) -> bool,
    kill_if_same: impl Fn(&agora_platform::ProcessIdentity) -> std::io::Result<bool>,
) -> Ending {
    let id = match identify(pid) {
        Ok(id) => id,
        Err(e) => return Ending::Skipped(e.to_string()),
    };
    if !id.name.contains("agora-fake") || !is_child(id.pid) {
        return Ending::NotOurs;
    }
    match kill_if_same(&id) {
        Ok(true) => Ending::Ended,
        Ok(false) => Ending::Gone,
        Err(e) => Ending::Skipped(e.to_string()),
    }
}

#[test]
fn the_watchdog_never_signals_a_pid_it_cannot_identify_or_that_is_not_its_fake_agent() {
    let signalled = std::cell::Cell::new(false);
    let kill = |_: &agora_platform::ProcessIdentity| {
        signalled.set(true);
        Ok(true)
    };
    let child = |_: u32| true;
    // Unsupported (Windows) or a passing error (Unix): nothing is signalled, and the reason is kept to be said.
    for err in [
        std::io::ErrorKind::Unsupported,
        std::io::ErrorKind::NotFound,
        std::io::ErrorKind::PermissionDenied,
    ] {
        let ending = end_if_ours(4242, |_| Err(std::io::Error::from(err)), child, kill);
        assert!(matches!(ending, Ending::Skipped(_)), "{err:?}: {ending:?}");
        assert!(
            !signalled.get(),
            "{err:?}: a pid that could not be identified was signalled"
        );
    }
    let fake = agora_platform::ProcessIdentity {
        pid: 4242,
        group: 4242,
        started: 1,
        boot: String::new(),
        name: "agora-fake-agen".into(),
    };
    // The identity read names another program (the pid was given to a replacement before it was read): not signalled.
    let other = agora_platform::ProcessIdentity {
        name: "sshd".into(),
        ..fake.clone()
    };
    assert_eq!(
        end_if_ours(4242, |_| Ok(other.clone()), child, kill),
        Ending::NotOurs
    );
    // A fake agent that is no longer this process's child once identified: not signalled.
    assert_eq!(
        end_if_ours(4242, |_| Ok(fake.clone()), |_| false, kill),
        Ending::NotOurs
    );
    assert!(!signalled.get());
    // A child fake agent goes through the identity-checked kill only.
    assert_eq!(
        end_if_ours(4242, |_| Ok(fake.clone()), child, kill),
        Ending::Ended
    );
    assert!(signalled.get());
}

/// What the folder of an environment says, read without the node: the ledger file, the files, and each probe report's arguments.
fn folder_state(root: &Path) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let ledger_file = root
        .join("data")
        .join("sessions")
        .join(agora_node::ledger::LEDGER_FILE);
    let _ = writeln!(
        out,
        "ledger file {}: {:?}",
        ledger_file.display(),
        std::fs::read_to_string(&ledger_file)
    );
    let mut files: Vec<String> = std::fs::read_dir(root)
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let _ = writeln!(out, "files in {}: {files:?}", root.display());
    // A report is named by the pid that wrote it: one name for two starts (a pid given again) or a start that never wrote one shows here.
    for f in files.iter().filter(|f| f.ends_with(".json")) {
        let _ = writeln!(
            out,
            "  {f}: {:?}",
            std::fs::read_to_string(root.join(f)).unwrap_or_default()
        );
    }
    out
}

struct Env {
    root: PathBuf,
    node: Option<Node>,
    /// `agora node run --resume auto` (ADR-0062 item 4).
    resume_all: bool,
    /// What the test is doing now, for [`Watchdog`].
    doing: Arc<Mutex<String>>,
    watchdog: Option<Watchdog>,
}

impl Env {
    fn new(name: &str) -> Self {
        // These nodes share one test process and skip the CLI's startup. Its 256 files on macOS can run out in parallel.
        static FILES: std::sync::Once = std::sync::Once::new();
        FILES.call_once(|| {
            agora_platform::raise_open_files().expect("raise the test process's open file limit");
        });
        let root = std::env::temp_dir().join(format!("resume-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("manifests")).unwrap();
        std::fs::create_dir_all(root.join("work/a")).unwrap();
        let q = |v: Vec<String>| serde_json::to_string(&v).unwrap();
        let probe = |file: &str| {
            vec![
                fake(),
                "--probe-directory".into(),
                root.join(file).to_string_lossy().into_owned(),
            ]
        };
        let head = |kind: &str| {
            format!(
                "kind = \"{kind}\"\ndisplay_name = \"{kind}\"\nversion = \"1\"\nmin_engine = 1\n"
            )
        };
        // A terminal agent whose session id the node chooses, and resumes with it.
        let mut resume = probe("resume-{pid}.json");
        resume.extend(["--resume".to_string(), "{session_id}".to_string()]);
        std::fs::write(
            root.join("manifests/probe.toml"),
            format!(
                "{}[process]\nlaunch = {}\n[resume]\nargv = {}\n[session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n[[launch.option]]\nid = \"skip\"\nlabel = \"option-skip-permissions\"\nargs = [\"--yolo\"]\nskips_permissions = true\n",
                head("probe").replace("min_engine = 1", "min_engine = 2"),
                q(probe("start-{pid}.json")),
                q(resume)
            ),
        )
        .unwrap();
        // ADR-0060 Amendment A: a kind whose manifest says how to carry on: the probe of that command is another file, so the test can tell
        // a resume that carried the sentence from one that did not.
        let mut carry_resume = probe("resume-{pid}.json");
        carry_resume.extend(["--resume".to_string(), "{session_id}".to_string()]);
        let mut carry_argv = probe("carry-{pid}.json");
        carry_argv.extend([
            "--resume".to_string(),
            "{session_id}".to_string(),
            "{continue}".to_string(),
        ]);
        std::fs::write(
            root.join("manifests/carry.toml"),
            format!(
                "{}[process]\nlaunch = {}\n[resume]\nargv = {}\ncontinue_argv = {}\ncontinue = \"{SENTENCE}\"\n[session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n",
                head("carry").replace("min_engine = 1", "min_engine = 2"),
                q(probe("start-{pid}.json")),
                q(carry_resume),
                q(carry_argv)
            ),
        )
        .unwrap();
        // A terminal agent the node learns no session of: only Start again.
        std::fs::write(
            root.join("manifests/plain.toml"),
            format!(
                "{}[process]\nlaunch = {}\n",
                head("plain"),
                q(probe("plain-{pid}.json"))
            ),
        )
        .unwrap();
        // An adapter agent: its session comes from the adapter (`session/reported`).
        std::fs::write(
            root.join("manifests/adapter.toml"),
            format!(
                "{}[adapter]\ncommand = {}\n[[launch.option]]\nid = \"skip\"\nlabel = \"option-skip-permissions\"\nargs = [\"--start-mode=bypassPermissions\"]\nskips_permissions = true\n",
                head("adapter").replace("min_engine = 1", "min_engine = 2"),
                q(vec![fake(), "--adapter".into(), "--modes".into()])
            ),
        )
        .unwrap();
        let doing = Arc::new(Mutex::new(String::from("setting up")));
        let watchdog = Some(Watchdog::arm(root.clone(), Arc::clone(&doing)));
        let mut e = Self {
            root,
            node: None,
            resume_all: false,
            doing,
            watchdog,
        };
        e.start();
        e
    }

    /// Says what the test does next, for [`Watchdog`].
    fn doing(&self, what: impl Into<String>) {
        *self.doing.lock().unwrap_or_else(|e| e.into_inner()) = what.into();
    }

    fn start(&mut self) {
        self.start_with_projects(vec![]);
    }

    fn start_with_projects(&mut self, projects: Vec<PathBuf>) {
        self.doing("stopping the node");
        self.node = None;
        self.doing("starting the node");
        self.node = Some(
            Node::start(&NodeConfig {
                resume_all: self.resume_all,
                node_id: "node-resume".into(),
                socket: self.root.join("n.sock"),
                data_dir: self.root.join("data"),
                worktree_root: self.root.join("worktrees"),
                manifests_dir: fake_agent_bin::guarded_manifests(self.root.join("manifests")),
                projects,
                limits: NodeLimits::default(),
            })
            .unwrap(),
        );
    }

    fn node(&self) -> &Node {
        self.node.as_ref().unwrap()
    }

    fn client(&self) -> Client {
        Client::connect(self.node().socket().unwrap()).unwrap()
    }

    fn folder(&self) -> PathBuf {
        self.root.join("work/a")
    }

    fn launch(&self, kind: &str) -> String {
        self.launch_with(kind, &[])
    }

    fn launch_with(&self, kind: &str, options: &[&str]) -> String {
        self.launch_with_settings(kind, options, &[])
    }

    fn launch_with_settings(
        &self,
        kind: &str,
        options: &[&str],
        settings: &[(&str, &str)],
    ) -> String {
        self.doing(format!("launching {kind}"));
        let mut c = self.client();
        let info = match c
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: self.folder().to_string_lossy().into_owned(),
                ..Default::default()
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
                kind: kind.into(),
                launch_options: options.iter().map(|o| o.to_string()).collect(),
                confirmed_launch_options: options.iter().map(|o| o.to_string()).collect(),
                settings: settings
                    .iter()
                    .map(|(id, value)| v1::LaunchSetting {
                        id: (*id).into(),
                        value: (*value).into(),
                    })
                    .collect(),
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

    fn resume(&self, id: &str, new_session: bool) -> Result<v1::AgentLaunchResult, String> {
        self.doing(format!("resuming {id} (new session: {new_session})"));
        match self
            .client()
            .call(Cmd::AgentResume(v1::AgentResume {
                agent_id: id.into(),
                new_session,
                authorization: None,
            }))
            .unwrap()
        {
            Ok(v1::CommandOk {
                result: Some(Ok_::AgentLaunch(r)),
            }) => Ok(r),
            Ok(other) => panic!("{other:?}"),
            Err(e) => Err(e.code),
        }
    }

    /// The ledger is told the agent's state, as the node's event path does while it runs.
    fn set_state(&self, id: &str, state: v1::AgentState) {
        self.node().ledger.observe(
            &v1::event::Body::AgentStateChanged(v1::AgentStateChanged {
                agent_id: id.into(),
                state: state as i32,
                reported: false,
            }),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64,
        );
        assert_eq!(
            self.node().ledger.get(id).unwrap().last_state,
            match state {
                v1::AgentState::Working => "working",
                v1::AgentState::Blocked => "blocked",
                v1::AgentState::Idle => "idle",
                _ => "unknown",
            }
        );
    }

    /// The `args` the fake agent wrote to the probe files whose names start with `prefix`.
    fn probes(&self, prefix: &str) -> Vec<Vec<String>> {
        let mut out = Vec::new();
        for f in std::fs::read_dir(&self.root).unwrap().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            if name.starts_with(prefix) && name.ends_with(".json") {
                let v: serde_json::Value =
                    serde_json::from_str(&std::fs::read_to_string(f.path()).unwrap()).unwrap();
                out.push(
                    v["args"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|a| a.as_str().unwrap().to_string())
                        .collect(),
                );
            }
        }
        out
    }

    fn running(&self, id: &str) -> bool {
        self.node()
            .supervisor
            .lock()
            .unwrap()
            .list()
            .iter()
            .any(|v| v.id.as_str() == id && v.running)
    }

    fn session(&self, id: &str) -> String {
        self.node()
            .ledger
            .get(id)
            .map(|e| e.session_id)
            .unwrap_or_default()
    }

    fn wait(&self, what: &str, ok: impl Fn(&Self) -> bool) {
        self.doing(format!("waiting for {what}"));
        let end = Instant::now() + Duration::from_secs(60);
        while !ok(self) {
            assert!(
                Instant::now() < end,
                "timed out waiting for {what}\n{}",
                self.state()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// What a failed wait saw, so a failure on a runner nobody can log in to is diagnosable from its log: the supervisor's agents, the
    /// ledger's entry for each (with the process it holds, and what the system says of that pid now), the ledger file, the probe
    /// reports and the folder's files.
    fn state(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        let Some(node) = self.node.as_ref() else {
            return "no node".into();
        };
        let views = node
            .supervisor
            .try_lock()
            .map(|s| s.list())
            .unwrap_or_default();
        let _ = writeln!(out, "supervisor agents: {}", views.len());
        for v in &views {
            let _ = writeln!(out, "  {v:?}");
        }
        for pid in node
            .supervisor
            .try_lock()
            .map(|s| s.agent_pids())
            .unwrap_or_default()
        {
            let _ = writeln!(
                out,
                "  pid of {}: {} -> process_identity {:?}",
                pid.0.as_str(),
                pid.1,
                agora_platform::process_identity(pid.1)
            );
        }
        for v in &views {
            let _ = writeln!(out, "ledger entry: {:?}", node.ledger.get(v.id.as_str()));
        }
        out.push_str(&folder_state(&self.root));
        out
    }

    /// The arguments of the start report that passed `session` as the new session id, once one is written. Found by what it says,
    /// never by how many reports there are: a report is named by its pid, and a later process can get an earlier one's (Windows).
    /// Waits for the start that passed `session` and returns its arguments as read that time: reading again can miss a report
    /// a moment later (on Windows a file being read by another check, or rewritten, is skipped), so the found value is kept.
    fn wait_start(&self, what: &str, session: &str) -> Vec<String> {
        let found = std::cell::RefCell::new(None);
        self.wait(what, |e| match e.start_with_session(session) {
            Some(a) => {
                *found.borrow_mut() = Some(a);
                true
            }
            None => false,
        });
        found.into_inner().unwrap_or_default()
    }

    fn start_with_session(&self, session: &str) -> Option<Vec<String>> {
        self.reports("start-").iter().map(args).find(|a| {
            a.windows(2)
                .any(|w| w[0] == "--session-id" && w[1] == session)
        })
    }

    /// The probe reports (`<prefix>-<pid>.json`) written so far; one still being placed (`.json.tmp`, renamed when whole) is not one
    /// yet (#1150).
    fn reports(&self, prefix: &str) -> Vec<serde_json::Value> {
        std::fs::read_dir(&self.root)
            .unwrap()
            .flatten()
            .filter(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name.starts_with(prefix) && name.ends_with(".json")
            })
            .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
            .collect()
    }

    fn interrupted(&self) -> Vec<v1::AgentInterrupted> {
        self.node()
            .events
            .events_after(0)
            .into_iter()
            .filter_map(|e| match e.body {
                Some(v1::event::Body::AgentInterrupted(i)) => Some(i),
                _ => None,
            })
            .collect()
    }

    /// ADR-0205: what the node said last of why it did not bring the agent back (its reason and code).
    fn why(&self, id: &str) -> (String, String) {
        let said = self.interrupted();
        let last = said.iter().rev().find(|i| i.agent_id == id).unwrap();
        (
            last.not_brought_back.clone(),
            last.not_brought_back_code.clone(),
        )
    }
}

/// ADR-0205: a reason without a code.
fn reason(word: &str) -> (String, String) {
    (word.into(), String::new())
}

impl Drop for Env {
    fn drop(&mut self) {
        // A failed test ends its own agents first, without the node, so a node stuck in a call cannot keep them (or its own stop)
        // waiting. Its `Watchdog` stays armed until the end: a stop that hangs anyway still ends the run.
        if std::thread::panicking() {
            let pids: Vec<u32> = self
                .node
                .as_ref()
                .and_then(|n| n.supervisor.try_lock().ok().map(|s| s.agent_pids()))
                .unwrap_or_default()
                .into_iter()
                .map(|(_, pid)| pid)
                .collect();
            let _ = end_scratch_agents(Some(&pids));
        }
        self.doing("stopping the node at the end");
        self.node = None;
        let _ = std::fs::remove_dir_all(&self.root);
        drop(self.watchdog.take());
    }
}

fn args(report: &serde_json::Value) -> Vec<String> {
    report["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().to_string())
        .collect()
}

fn add_origin(folder: &Path) {
    git_in(
        folder,
        &[
            "remote",
            "add",
            "origin",
            "https://example.org/team/project.git",
        ],
    );
}

#[test]
fn a_conversation_keeps_its_project_as_the_folder_becomes_a_repository() {
    if !supported() {
        return;
    }
    let mut e = Env::new("gains-git");
    let id = e.launch("probe");
    let project = e.node().ledger.get(&id).unwrap().project_id;
    assert!(agora_core::ProjectId::is_directory(&project));
    let session = e.session(&id);
    assert!(!session.is_empty());
    for stage in 0..4 {
        e.node = None;
        match stage {
            1 => git_in(&e.folder(), &["init", "-q"]),
            2 => git_in(&e.folder(), &["commit", "--allow-empty", "-qm", "first"]),
            3 => add_origin(&e.folder()),
            _ => {}
        }
        e.start();
        if stage >= 2 {
            assert_eq!(e.resume(&id, true).unwrap_err(), "agent.folder_changed");
        }
        assert_eq!(e.resume(&id, false).unwrap().agent_id, id);
        e.wait("the probe is back", |e| e.running(&id));
        let entry = e.node().ledger.get(&id).unwrap();
        assert_eq!(entry.project_id, project);
        assert_eq!(entry.session_id, session);
    }
}

#[test]
fn a_repository_gaining_a_remote_keeps_its_original_project_on_auto_resume() {
    if !supported() {
        return;
    }
    let mut e = Env::new("gains-origin");
    first_commit(&e.folder());
    let id = e.launch("probe");
    let project = e.node().ledger.get(&id).unwrap().project_id;
    assert!(project.starts_with('#'));
    e.node = None;
    add_origin(&e.folder());
    e.resume_all = true;
    e.start();
    e.wait("the probe back after its remote changed", |e| {
        e.running(&id)
    });
    assert_eq!(e.node().ledger.get(&id).unwrap().project_id, project);
}

#[test]
fn a_broken_identity_can_be_repaired_but_a_different_identity_is_refused() {
    if !supported() {
        return;
    }
    let mut e = Env::new("repair-id");
    let id = e.launch("probe");
    let path = e.folder().join(".agent-project.json");
    e.node = None;
    first_commit(&e.folder());
    std::fs::write(&path, "{").unwrap();
    e.start();
    assert_eq!(
        e.resume(&id, false).unwrap_err(),
        "protocol.invalid_message"
    );
    std::fs::write(
        &path,
        r#"{"project_id":"12345678-1234-4234-8234-123456789abc"}"#,
    )
    .unwrap();
    assert_eq!(e.resume(&id, false).unwrap_err(), "agent.folder_changed");
    std::fs::remove_file(path).unwrap();
    assert_eq!(e.resume(&id, false).unwrap().agent_id, id);
}

#[test]
fn a_new_remote_or_root_cannot_replace_the_recorded_one() {
    if !supported() {
        return;
    }
    let mut e = Env::new("other-git");
    first_commit(&e.folder());
    add_origin(&e.folder());
    let id = e.launch("probe");
    e.node = None;
    git_in(
        &e.folder(),
        &[
            "remote",
            "set-url",
            "origin",
            "https://example.org/team/other.git",
        ],
    );
    e.start();
    assert_eq!(e.resume(&id, false).unwrap_err(), "agent.folder_changed");
    git_in(
        &e.folder(),
        &[
            "remote",
            "set-url",
            "origin",
            "https://example.org/team/project.git",
        ],
    );
    git_in(
        &e.folder(),
        &[
            "commit",
            "--amend",
            "--allow-empty",
            "-qm",
            "different root",
        ],
    );
    assert_eq!(e.resume(&id, false).unwrap_err(), "agent.folder_changed");
}

#[test]
fn a_git_file_leading_elsewhere_is_not_the_plain_folder() {
    if !supported() {
        return;
    }
    let mut e = Env::new("other-git-dir");
    let id = e.launch("probe");
    e.node = None;
    let other = e.root.join("other");
    std::fs::create_dir(&other).unwrap();
    first_commit(&other);
    std::fs::write(
        e.folder().join(".git"),
        format!("gitdir: {}\n", other.join(".git").display()),
    )
    .unwrap();
    e.start();
    assert_eq!(e.resume(&id, false).unwrap_err(), "agent.folder_changed");
    assert_eq!(e.resume(&id, true).unwrap().agent_id, id);
}

#[cfg(unix)]
#[test]
fn a_link_to_git_data_is_not_the_plain_folder() {
    if !supported() {
        return;
    }
    let mut e = Env::new("linked-dot-git");
    let id = e.launch("probe");
    e.node = None;
    let other = e.root.join("other");
    std::fs::create_dir(&other).unwrap();
    first_commit(&other);
    std::os::unix::fs::symlink(other.join(".git"), e.folder().join(".git")).unwrap();
    e.start();
    assert_eq!(e.resume(&id, false).unwrap_err(), "agent.folder_changed");
}

#[test]
fn an_unreadable_git_directory_does_not_change_the_plain_folder() {
    if !supported() {
        return;
    }
    let mut e = Env::new("not-a-repo");
    std::fs::create_dir(e.folder().join(".git")).unwrap();
    let id = e.launch("probe");
    let project = e.node().ledger.get(&id).unwrap().project_id;
    e.start();
    assert_eq!(e.resume(&id, false).unwrap().agent_id, id);
    assert_eq!(e.node().ledger.get(&id).unwrap().project_id, project);
}

#[test]
fn both_conversations_keep_their_project_after_the_owner_accepts_the_checkout() {
    if !supported() {
        return;
    }
    let mut e = Env::new("two-bindings");
    let a = e.launch("probe");
    let first = e.node().ledger.get(&a).unwrap().project_id;
    first_commit(&e.folder());
    let mut c = e.client();
    let Some(Ok_::DirectoryInfo(info)) = c
        .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: e.folder().to_string_lossy().into_owned(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    else {
        panic!("no directory")
    };
    assert_eq!(info.previous_project_id, first);
    let second = info.project_id;
    let Some(Ok_::AgentLaunch(started)) = c
        .call(Cmd::AgentLaunch(v1::AgentLaunch {
            path: info.path,
            project_id: second.clone(),
            kind: "probe".into(),
            accept_identity_change: true,
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    else {
        panic!("no launch")
    };
    drop(c);
    let bindings = e
        .root
        .join("worktrees")
        .join(agora_node::directory::BINDINGS_FILE);
    let before = std::fs::read(&bindings).unwrap();
    e.node = None;
    add_origin(&e.folder());
    e.start();
    for (id, project) in [(a, first), (started.agent_id, second)] {
        assert_eq!(e.resume(&id, false).unwrap().agent_id, id);
        assert_eq!(e.node().ledger.get(&id).unwrap().project_id, project);
        assert_eq!(std::fs::read(&bindings).unwrap(), before);
    }
}

#[test]
fn a_registered_checkout_and_its_managed_worktree_keep_their_project_after_a_remote_is_added() {
    if !supported() {
        return;
    }
    let mut e = Env::new("registered-remote");
    first_commit(&e.folder());
    e.start_with_projects(vec![e.folder()]);
    let direct = e.launch("probe");
    let Some(Ok_::AgentStart(work)) = e
        .client()
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "probe".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    else {
        panic!("no worktree")
    };
    let managed = e.node().ledger.get(&work.agent_id).unwrap();
    let project = managed.project_id;
    assert!(!managed.directory && project.starts_with('#'));
    e.node = None;
    // Model an older checkout record and a fresh node with no in-memory worktree cache.
    let ledger = e.root.join("data/sessions/ledger.json");
    let mut records: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&ledger).unwrap()).unwrap();
    let entry = records["entries"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["agent_id"] == direct)
        .unwrap();
    entry["directory"] = false.into();
    std::fs::write(&ledger, serde_json::to_vec(&records).unwrap()).unwrap();
    agora_node::git::forget_made_worktree(Path::new(&managed.folder));
    add_origin(&e.folder());
    e.start_with_projects(vec![e.folder()]);
    for id in [direct, work.agent_id] {
        let rec = e.node().ledger.get(&id).unwrap();
        assert!(!rec.directory);
        let now = agora_node::git::discover_checkout(Path::new(&rec.folder)).unwrap();
        assert!(now.project.remote().is_some(), "{now:?}");
        assert_eq!(e.resume(&id, true).unwrap_err(), "agent.folder_changed");
        assert_eq!(e.resume(&id, false).unwrap().agent_id, id);
        assert_eq!(e.node().ledger.get(&id).unwrap().project_id, project);
    }
}

#[test]
fn agents_interrupted_by_a_node_restart_resume_under_the_same_id_with_the_same_session() {
    if !supported() {
        return;
    }
    let mut e = Env::new("restart");
    let adapter = e.launch("adapter");
    let probe = e.launch("probe");
    let plain = e.launch("plain");
    assert_eq!(
        (adapter.as_str(), probe.as_str(), plain.as_str()),
        ("agent-1", "agent-2", "agent-3")
    );
    // The adapter's own session, and the one the node chose for the probe (passed as `--session-id`).
    e.wait("the adapter's session", |e| {
        e.session(&adapter) == "native-s-1"
    });
    let chosen = e.session(&probe);
    assert_eq!(chosen.len(), 36, "{chosen}");
    e.wait("the probe's start", |e| !e.reports("start-").is_empty());
    let first = args(&e.reports("start-")[0]);
    assert!(
        first
            .windows(2)
            .any(|w| w[0] == "--session-id" && w[1] == chosen),
        "{first:?}"
    );
    assert!(e.session(&plain).is_empty());

    // The machine stops: the node goes, its agents die with it. A new node starts on the same data folder.
    e.start();
    let found = e.interrupted();
    let by = |id: &str| found.iter().find(|i| i.agent_id == id).cloned().unwrap();
    assert!(by(&adapter).resumable && by(&probe).resumable && !by(&plain).resumable);
    assert_eq!(
        std::fs::canonicalize(&by(&probe).folder).unwrap(),
        std::fs::canonicalize(e.folder()).unwrap()
    );
    for id in [&adapter, &probe, &plain] {
        assert_eq!(e.why(id), reason("not_covered"));
    }
    assert!(!e.running(&adapter) && !e.running(&probe));

    // Resume: same id, same folder, same session.
    let r = e.resume(&adapter, false).unwrap();
    assert_eq!(r.agent_id, adapter);
    assert!(e.running(&adapter));
    e.wait("the adapter's session again", |e| {
        e.node()
            .ledger
            .get(&adapter)
            .is_some_and(|x| !x.interrupted())
    });
    assert_eq!(e.session(&adapter), "native-s-1");

    let r = e.resume(&probe, false).unwrap();
    assert_eq!(r.agent_id, probe);
    assert!(!r.terminal_id.is_empty());
    e.wait("the probe's resume", |e| !e.reports("resume-").is_empty());
    let report = &e.reports("resume-")[0];
    let resumed = args(report);
    assert!(
        resumed
            .windows(2)
            .any(|w| w[0] == "--resume" && w[1] == chosen),
        "{resumed:?}"
    );
    // A resume is not a first launch: no new session id.
    assert!(!resumed.iter().any(|a| a == "--session-id"), "{resumed:?}");
    assert_eq!(
        std::fs::canonicalize(report["cwd"].as_str().unwrap()).unwrap(),
        std::fs::canonicalize(e.folder()).unwrap()
    );
    assert_eq!(e.session(&probe), chosen);

    // Twice is refused; without a session only Start again.
    assert_eq!(
        e.resume(&probe, false).unwrap_err(),
        "agent.not_interrupted"
    );
    assert_eq!(
        e.resume(&plain, false).unwrap_err(),
        "agent.session_missing"
    );
    assert_eq!(
        e.resume("agent-77", false).unwrap_err(),
        "agent.not_interrupted"
    );
    let r = e.resume(&plain, true).unwrap();
    assert_eq!(r.agent_id, plain);
    assert!(e.running(&plain));

    // An id is never given twice: the next agent is agent-4.
    assert_eq!(e.launch("plain"), "agent-4");
}

/// ADR-0211, through the real path: unread mail of agents interrupted by a node restart (their processes die with it) waits at the next
/// start. The resume that continues a conversation reads it, with mail sent afterwards numbered above it; Start again (a new conversation)
/// gets none, and its sender is told once that it was deleted.
#[test]
fn a_resumed_conversation_reads_its_unread_mail_after_a_restart_and_a_new_one_does_not() {
    use agora_core::AgentId;
    if !supported() {
        return;
    }
    let mut e = Env::new("kept-mail");
    let (a, b, s) = (e.launch("probe"), e.launch("probe"), e.launch("probe"));
    e.wait("three conversations", |e| {
        [&a, &b, &s].iter().all(|id| !e.session(id).is_empty())
    });
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
    };
    let send = |e: &Env, to: &str, body: &str| {
        let mesh = e.node().mesh.mesh();
        let mut m = mesh.lock().unwrap();
        m.send_message(&AgentId::new(s.clone()), to, body, &[], None, now())
            .unwrap();
    };
    let messages = |e: &Env, id: &str, kind: &str| -> Vec<(String, u64)> {
        let mesh = e.node().mesh.mesh();
        let m = mesh.lock().unwrap();
        m.inbox(&AgentId::new(id), None, 500)
            .unwrap_or_default()
            .into_iter()
            .filter(|x| x.kind == kind)
            .map(|x| {
                let n =
                    x.id.strip_prefix("m-")
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(0);
                (x.body, n)
            })
            .collect()
    };
    for to in [&a, &b] {
        send(&e, to, "one");
        send(&e, to, "two");
    }
    // Written by the inbox writer within its pass.
    std::thread::sleep(Duration::from_millis(500));

    e.start();
    for id in [&a, &b, &s] {
        assert_eq!(e.why(id), reason("not_covered"));
    }
    assert!(!e.running(&a) && !e.running(&b) && !e.running(&s));
    e.resume(&s, false).unwrap();
    e.resume(&a, false).unwrap();
    // Unread, before anything reads (`inbox` hands nothing, so it does not move the mark): what the agent is told and woken for.
    let unread = |e: &Env, id: &str| {
        let mesh = e.node().mesh.mesh();
        let m = mesh.lock().unwrap();
        m.unread(&AgentId::new(id)).map_or(0, |u| u.count)
    };
    assert_eq!(unread(&e, &a), 2, "the kept items come back unread");
    assert_eq!(
        messages(&e, &a, "message")
            .iter()
            .map(|m| m.0.as_str())
            .collect::<Vec<_>>(),
        ["one", "two"],
        "the conversation goes on with what it had not read"
    );
    send(&e, &a, "three");
    let got = messages(&e, &a, "message");
    assert_eq!(
        got.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(),
        ["one", "two", "three"]
    );
    assert!(got.windows(2).all(|w| w[0].1 < w[1].1), "{got:?}");
    assert_eq!(unread(&e, &a), 3);

    e.resume(&b, true).unwrap();
    assert!(
        messages(&e, &b, "message").is_empty(),
        "a new conversation gets none"
    );
    e.wait("the sender told once", |e| {
        !messages(e, &s, "delivery_waiting").is_empty()
    });
    std::thread::sleep(Duration::from_millis(2_500));
    let told = messages(&e, &s, "delivery_waiting");
    assert_eq!(
        told.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(),
        ["notice=gone count=2 route=none reason=deleted_at_restart"],
        "about b only, once"
    );
}

#[test]
fn a_folder_that_is_gone_is_not_resumed_and_the_owner_can_resume_on_their_own() {
    if !supported() {
        return;
    }
    let mut e = Env::new("folder");
    let adapter = e.launch("adapter");
    e.wait("the adapter's session", |e| {
        e.session(&adapter) == "native-s-1"
    });
    let probe = e.launch("probe");
    e.start();
    // On Windows a folder cannot be removed while a process that is being ended still has it as its working folder: try for a while.
    let end = Instant::now() + Duration::from_secs(60);
    while let Err(err) = std::fs::remove_dir_all(e.folder()) {
        assert!(Instant::now() < end, "{err}");
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(e.resume(&probe, false).unwrap_err(), "agent.folder_changed");
    assert_eq!(e.resume(&probe, true).unwrap_err(), "agent.folder_changed");
    assert!(e.node().ledger.get(&probe).unwrap().interrupted());

    // `resume = auto` for the adapter kind in that folder (made again): the next start brings it back by itself, and not the probe.
    std::fs::create_dir_all(e.folder()).unwrap();
    std::fs::write(
        e.root.join("data/policy"),
        format!(
            "resume = auto\nresume.kinds = adapter\nresume.folders = {}\n",
            e.root.join("work").display()
        ),
    )
    .unwrap();
    e.start();
    e.wait("the adapter covered by the policy", |e| e.running(&adapter));
    assert_eq!(e.why(&probe), reason("not_covered"));
    assert!(!e.running(&probe));
    assert!(e.node().ledger.get(&probe).unwrap().interrupted());
}

#[test]
fn a_helper_is_resumed_only_while_its_parent_runs() {
    if !supported() {
        return;
    }
    let mut e = Env::new("helper");
    let parent = e.launch("plain");
    let helper = e.launch("plain");
    // The ledger as it would be after an agent_start: the helper names its parent (written by the node's own events).
    e.node()
        .events
        .record_bodies(vec![v1::event::Body::AgentStarted(v1::AgentStarted {
            agent_id: helper.clone(),
            project_id: e.node().ledger.get(&helper).unwrap().project_id,
            node_id: "node-resume".into(),
            worktree_id: String::new(),
            kind: "plain".into(),
            level: 2,
            parent_agent_id: parent.clone(),
            ..Default::default()
        })]);
    e.start();
    assert_eq!(
        e.resume(&helper, true).unwrap_err(),
        "agent.parent_not_running"
    );
    e.resume(&parent, true).unwrap();
    let r = e.resume(&helper, true).unwrap();
    assert_eq!(r.agent_id, helper);
    let views = e.node().supervisor.lock().unwrap().list();
    let v = views.iter().find(|v| v.id.as_str() == helper).unwrap();
    assert_eq!(v.parent.as_ref().map(|p| p.as_str()), Some(parent.as_str()));
    assert!(Path::new(&r.path).is_dir());
}

const BAD_IDS: &[&str] = &[
    "--dangerously-bypass-approvals-and-sandbox",
    "-x",
    "a b",
    "a;b",
    "ünïcode",
    "",
];

#[test]
fn a_missing_listable_session_needs_an_explicit_new_start() {
    if !supported() {
        return;
    }
    let mut e = Env::new("missing-listable");
    let path = e.root.join("manifests/probe.toml");
    let manifest = std::fs::read_to_string(&path)
        .unwrap()
        .replace("min_engine = 2", "min_engine = 37")
        .replace(
            "[session]",
            "fresh_argv = [\"probe\", \"--new\", \"{session_id}\"]\n[session]",
        );
    std::fs::write(path, format!("{manifest}\n[sessions]\nid_filename = true\nglob = \"{{config_dir}}/projects/*/*.jsonl\"\nconfig_dir = \"{{home}}/.fake-missing-session-store\"\nid = \"sessionId\"\ncwd = \"cwd\"\ntime = \"timestamp\"\n")).unwrap();
    e.start();
    let id = e.launch("probe");
    e.wait("the original id", |e| !e.session(&id).is_empty());
    let original = e.session(&id);
    e.start();
    assert_eq!(e.resume(&id, false).unwrap_err(), "agent.session_missing");
    assert_eq!(e.session(&id), original);
    assert_eq!(e.resume(&id, true).unwrap().agent_id, id);
}

#[test]
fn start_again_gives_a_kind_that_chooses_its_ids_a_new_one_it_can_resume_later() {
    if !supported() {
        return;
    }
    let mut e = Env::new("again");
    let probe = e.launch("probe");
    // The ledger may learn the chosen session on a later tick (#696).
    e.wait("the first session", |e| !e.session(&probe).is_empty());
    let first = e.session(&probe);
    // #1011: started for real before the node stops. On Windows a node that stopped at once ended the probe before it wrote its
    // report, and a wait for two reports then waited for one that never came.
    e.wait("the first start", |e| {
        e.start_with_session(&first).is_some()
    });
    e.start();
    let r = e.resume(&probe, true).unwrap();
    assert_eq!(r.agent_id, probe);
    // A new id, passed as at a first launch, and kept as its session.
    e.wait("the new session", |e| {
        let s = e.session(&probe);
        !s.is_empty() && s != first
    });
    let fresh = e.session(&probe);
    assert_eq!(fresh.len(), 36);
    e.wait("the second start", |e| {
        e.start_with_session(&fresh).is_some()
    });
    // So after the next restart it can be resumed with it.
    e.start();
    assert!(e
        .interrupted()
        .iter()
        .any(|i| i.agent_id == probe && i.resumable));
    e.resume(&probe, false).unwrap();
    e.wait("the resume", |e| !e.reports("resume-").is_empty());
    assert!(args(&e.reports("resume-")[0])
        .windows(2)
        .any(|w| w[0] == "--resume" && w[1] == fresh));
}

#[test]
fn a_session_id_that_could_be_an_option_never_reaches_a_command_line() {
    if !supported() {
        return;
    }
    let long = "a".repeat(129);
    let mut bad: Vec<&str> = BAD_IDS.to_vec();
    bad.push(&long);
    let mut e = Env::new("inject");
    let probe = e.launch("probe");
    // (d) A hook or file reporting one for a terminal agent: refused.
    for id in &bad {
        let set = e
            .node()
            .supervisor
            .lock()
            .unwrap()
            .report_session(&agora_core::AgentId::new(&probe), id);
        assert!(set.is_err(), "{id:?}");
    }
    // Recorded as reported anyway (a forged event): the ledger does not keep it.
    for id in &bad {
        e.node()
            .events
            .record_bodies(vec![v1::event::Body::AgentSessionReported(
                v1::AgentSessionReported {
                    agent_id: probe.clone(),
                    session_id: id.to_string(),
                },
            )]);
        assert!(e.session(&probe).is_empty(), "{id:?}");
    }
    // (b) Written into the ledger file while the node is down: dropped as it loads, so (c) Resume is refused and nothing starts.
    e.node = None;
    let file = e.root.join("data/sessions/ledger.json");
    let mut ledger: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for entry in ledger["entries"].as_array_mut().unwrap() {
        entry["session_id"] = serde_json::Value::from("--dangerously-bypass-approvals-and-sandbox");
    }
    std::fs::write(&file, serde_json::to_vec(&ledger).unwrap()).unwrap();
    e.start();
    assert!(e
        .interrupted()
        .iter()
        .any(|i| i.agent_id == probe && !i.resumable));
    assert_eq!(
        e.resume(&probe, false).unwrap_err(),
        "agent.session_missing"
    );
    assert!(e.reports("resume-").is_empty());
}

fn stop(e: &Env, id: &str, helpers: bool) -> Result<(), String> {
    e.doing(format!("stopping {id}"));
    e.client()
        .call(Cmd::AgentStop(v1::AgentStop {
            agent_id: id.into(),
            stop_helpers: helpers,
        }))
        .unwrap()
        .map(|_| ())
        .map_err(|err| err.code)
}

#[test]
fn an_agent_that_outlived_a_crashed_node_is_stopped_before_it_is_resumed() {
    // Where an agent can outlive its node at all (on Windows its job object ends it with the node, and no identity is kept).
    if !supported() || agora_platform::process_identity(std::process::id()).is_err() {
        return;
    }
    let mut e = Env::new("crash");
    let probe = e.launch("probe");
    e.wait("the probe's process in the ledger", |e| {
        e.node()
            .ledger
            .get(&probe)
            .is_some_and(|x| x.process().is_some())
    });
    let old = e.node().ledger.get(&probe).unwrap().process().unwrap();
    // Another agent, which the ledger will say the first one started (a helper, ADR-0057).
    let helper = e.launch("probe");
    e.wait("the helper's process in the ledger", |e| {
        e.node()
            .ledger
            .get(&helper)
            .is_some_and(|x| x.process().is_some())
    });
    let helper_process = e.node().ledger.get(&helper).unwrap().process().unwrap();
    // The node is killed without stopping its agents (kill -9): the probe keeps running.
    e.node.take().unwrap().crash();
    // A pid that was given to another process since: this test's own, with another start time.
    let file = e.root.join("data/sessions/ledger.json");
    let mut ledger: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    ledger["entries"].as_array_mut().unwrap().push(serde_json::json!({
        "agent_id": "agent-50", "kind": "plain", "project_id": "p", "folder": "/nowhere", "directory": true,
        "started_at_ms": 1, "pid": std::process::id(), "process_group": std::process::id(), "process_started": 1
    }));
    for entry in ledger["entries"].as_array_mut().unwrap() {
        if entry["agent_id"] == helper.as_str() {
            entry["parent_agent_id"] = serde_json::Value::from(probe.as_str());
        }
    }
    std::fs::write(&file, serde_json::to_vec(&ledger).unwrap()).unwrap();
    e.start();
    assert!(agora_platform::process_still_running(&old));
    assert!(agora_platform::process_still_running(&helper_process));
    let found = e.interrupted();
    assert!(found.iter().any(|i| i.agent_id == probe && i.still_running));
    assert!(found
        .iter()
        .any(|i| i.agent_id == "agent-50" && !i.still_running));
    // Two processes on one conversation are never started: Resume waits until it is stopped.
    assert_eq!(e.resume(&probe, false).unwrap_err(), "agent.still_running");
    assert_eq!(e.resume(&probe, true).unwrap_err(), "agent.still_running");
    // A reused pid is never touched: stopping that entry signals nothing (this test is still here to say so) and only forgets it.
    stop(&e, "agent-50", false).unwrap();
    assert!(e.node().ledger.get("agent-50").unwrap().process().is_none());
    // Stop ends exactly the old process, and with stop_helpers its helper that outlived the node too; then Resume works.
    stop(&e, &probe, true).unwrap();
    e.wait("the helper's old process to end", |_| {
        !agora_platform::process_still_running(&helper_process)
    });
    e.wait("the old process to end", |_| {
        !agora_platform::process_still_running(&old)
    });
    assert!(e
        .interrupted()
        .iter()
        .any(|i| i.agent_id == probe && !i.still_running));
    let r = e.resume(&probe, false).unwrap();
    assert_eq!(r.agent_id, probe);
    assert!(e.running(&probe));
}

/// Codex review of #437 (`docs/reviews/0437-ended-survivor.md`): a survivor that ends after it was announced still running is cleared
/// by Stop (nothing is signalled), and the window is told it can be resumed again.
#[test]
fn review_a_survivor_that_ended_after_announcement_can_be_cleared_by_stop() {
    if !supported() || agora_platform::process_identity(std::process::id()).is_err() {
        return;
    }
    let mut e = Env::new("review-dead-survivor");
    let probe = e.launch("probe");
    e.wait("the owned probe process in the ledger", |e| {
        e.node()
            .ledger
            .get(&probe)
            .is_some_and(|x| x.process().is_some())
    });
    let process = e.node().ledger.get(&probe).unwrap().process().unwrap();
    e.node.take().unwrap().crash();
    e.start();
    assert!(e
        .interrupted()
        .iter()
        .any(|i| i.agent_id == probe && i.still_running));
    // End only this test's fake process after the hub would have seen still_running=true.
    agora_platform::kill_process_if_same(&process).unwrap();
    e.wait("the owned probe to end", |_| {
        !agora_platform::process_still_running(&process)
    });
    let result = stop(&e, &probe, false);
    assert!(
        result.is_ok(),
        "Stop it cannot clear an already-ended survivor: {result:?}"
    );
    // The last word on it says it no longer runs, and Resume works.
    let last = e
        .interrupted()
        .into_iter()
        .rfind(|i| i.agent_id == probe)
        .unwrap();
    assert!(!last.still_running);
    assert!(e.node().ledger.get(&probe).unwrap().process().is_none());
    e.resume(&probe, false).unwrap();
    // Unknown agents are still refused.
    assert!(stop(&e, "agent-77", false).is_err());
}

/// ADR-0060 Amendment B: a cold resume restores the explicit launch choice. Replacing a known session starts asking.
#[test]
fn a_resumed_agent_gets_its_explicit_dont_ask_option_back() {
    if !supported() {
        return;
    }
    let mut e = Env::new("options");
    let path = e.root.join("manifests/probe.toml");
    let manifest = std::fs::read_to_string(&path)
        .unwrap()
        .replace("min_engine = 2", "min_engine = 3");
    std::fs::write(
        path,
        format!(
            "{manifest}\n[sessions]\nlaunch_args = true\nglob = \"{{home}}/.fake-sessions/*.jsonl\"\nid = \"sessionId\"\ncwd = \"cwd\"\ntime = \"timestamp\"\n\
             [[launch.setting]]\nid = \"model\"\nlabel = \"setting-model\"\nargs = [\"--model\", \"{{value}}\"]\n\
             [[launch.setting]]\nid = \"effort\"\nlabel = \"setting-effort\"\nargs = [\"--effort\", \"{{value}}\"]\nvalues = [\"high\"]\n"
        ),
    )
    .unwrap();
    e.start();
    let probe = e.launch_with_settings(
        "probe",
        &["skip"],
        &[("model", "test-model"), ("effort", "high")],
    );
    // The ledger may learn the chosen session on a later tick (#696).
    e.wait("the first session", |e| !e.session(&probe).is_empty());
    let first = e.session(&probe);
    assert!(e
        .wait_start("the probe's start", &first)
        .iter()
        .any(|a| a == "--yolo"));
    e.wait("the options in the ledger", |e| {
        e.node()
            .ledger
            .get(&probe)
            .is_some_and(|x| x.launch_options == ["skip"] && x.skips_permissions)
    });
    e.resume_all = true;
    e.start();
    e.wait("the resume", |e| !e.reports("resume-").is_empty());
    let restored = args(&e.reports("resume-")[0]);
    assert!(restored.iter().any(|a| a == "--yolo"));
    assert!(restored.windows(2).any(|a| a == ["--model", "test-model"]));
    assert!(restored.windows(2).any(|a| a == ["--effort", "high"]));
    e.wait("the restored option in the ledger", |e| {
        e.node()
            .ledger
            .get(&probe)
            .is_some_and(|x| x.launch_options == ["skip"] && x.skips_permissions)
    });
    // Start again does not bring it back either. The second start is found by its new session, not by counting reports (#1011).
    e.resume_all = false;
    e.start();
    e.resume(&probe, true).unwrap();
    e.wait("the new session", |e| {
        let s = e.session(&probe);
        !s.is_empty() && s != first
    });
    let fresh = e.session(&probe);
    assert!(!e
        .wait_start("the second start", &fresh)
        .iter()
        .any(|a| a == "--yolo"));
}

/// t-11427: a kind whose tool keeps auto-approve in its own session gets the option's `off_args` on a resume that does not restore
/// the option, and nothing extra on one that does.
#[test]
fn a_resume_that_does_not_restore_dont_ask_turns_it_off() {
    if !supported() {
        return;
    }
    for (name, policy, off) in [
        ("off-kept", "", false),
        ("off-forbid", "skip_permissions = forbid\n", true),
    ] {
        let mut e = Env::new(name);
        let path = e.root.join("manifests/probe.toml");
        let manifest = std::fs::read_to_string(&path)
            .unwrap()
            .replace("min_engine = 2", "min_engine = 45")
            .replace(
                "skips_permissions = true\n",
                "skips_permissions = true\noff_args = [\"--no-yolo\"]\n",
            );
        std::fs::write(
            path,
            format!(
                "{manifest}\n[sessions]\nlaunch_args = true\nglob = \"{{home}}/.fake-sessions/*.jsonl\"\nid = \"sessionId\"\ncwd = \"cwd\"\ntime = \"timestamp\"\n"
            ),
        )
        .unwrap();
        let probe = e.launch_with("probe", &["skip"]);
        e.wait("the recorded permission-skipping session", |e| {
            e.node().ledger.get(&probe).is_some_and(|x| {
                !x.session_id.is_empty() && x.launch_options == ["skip"] && x.skips_permissions
            })
        });
        e.start();
        std::fs::write(e.root.join("data/policy"), policy).unwrap();
        e.resume(&probe, false).unwrap();
        e.wait("the resume", |e| !e.reports("resume-").is_empty());
        let argv = args(&e.reports("resume-")[0]);
        assert_eq!(
            argv.iter().any(|a| a == "--no-yolo"),
            off,
            "{name}: {argv:?}"
        );
        assert_eq!(argv.iter().any(|a| a == "--yolo"), !off, "{name}: {argv:?}");
    }
}

/// t-12586: a tool whose own settings skip permissions is told not to by a start that did not choose the option; one that did choose
/// it gets the option alone.
#[test]
fn a_start_that_did_not_choose_dont_ask_turns_it_off() {
    if !supported() {
        return;
    }
    let mut e = Env::new("off-start");
    let path = e.root.join("manifests/probe.toml");
    let manifest = std::fs::read_to_string(&path)
        .unwrap()
        .replace("min_engine = 2", "min_engine = 45")
        .replace(
            "skips_permissions = true\n",
            "skips_permissions = true\noff_args = [\"--no-yolo\"]\n",
        );
    std::fs::write(path, manifest).unwrap();
    e.start();
    for (options, on) in [(&[][..], 0), (&["skip"][..], 1)] {
        for old in std::fs::read_dir(&e.root).unwrap().flatten() {
            if old.file_name().to_string_lossy().starts_with("start-") {
                std::fs::remove_file(old.path()).unwrap();
            }
        }
        e.launch_with("probe", options);
        e.wait("the start", |e| !e.reports("start-").is_empty());
        let argv = args(&e.reports("start-")[0]);
        let count = |word: &str| argv.iter().filter(|a| *a == word).count();
        assert_eq!(
            (count("--yolo"), count("--no-yolo")),
            (on, 1 - on),
            "{options:?}: {argv:?}"
        );
    }
}

#[test]
fn a_cold_resume_obeys_the_machines_permission_policy() {
    if !supported() {
        return;
    }
    for (name, policy, reason) in [
        ("forbid", "skip_permissions = forbid\n", "policy_forbids"),
        (
            "restore-off",
            "resume.restore_permissions = false\n",
            "restore_disabled",
        ),
    ] {
        let mut e = Env::new(name);
        let probe = e.launch_with("probe", &["skip"]);
        e.wait("the recorded permission-skipping session", |e| {
            e.node().ledger.get(&probe).is_some_and(|x| {
                !x.session_id.is_empty() && x.launch_options == ["skip"] && x.skips_permissions
            })
        });
        e.start();
        std::fs::write(e.root.join("data/policy"), policy).unwrap();
        e.resume(&probe, false).unwrap();
        e.wait("the asking resume", |e| !e.reports("resume-").is_empty());
        assert!(
            !args(&e.reports("resume-")[0]).iter().any(|a| a == "--yolo"),
            "{name}"
        );
        e.wait("the effective asking mode", |e| {
            e.node()
                .ledger
                .get(&probe)
                .is_some_and(|x| x.launch_options.is_empty() && !x.skips_permissions)
        });
        assert!(e.node().events.events_after(0).iter().any(|event| matches!(
            event.body.as_ref(),
            Some(v1::event::Body::AgentStarted(start))
                if start.agent_id == probe && !start.skips_permissions
                    && start.resume_permission_reason.as_deref() == Some(reason)
        )));
        e.start();
        assert_eq!(
            e.node()
                .ledger
                .get(&probe)
                .unwrap()
                .resume_permission_reason,
            Some(reason)
        );
    }
}

#[test]
fn start_again_without_a_native_session_respects_the_saved_choice_and_current_policy() {
    if !supported() {
        return;
    }
    for (name, policy, skips, permission_reason) in [
        ("again-allow", "", true, None),
        (
            "again-forbid",
            "skip_permissions = forbid\n",
            false,
            Some("policy_forbids"),
        ),
        (
            "again-restore-off",
            "resume.restore_permissions = false\n",
            false,
            Some("restore_disabled"),
        ),
        ("again-granted", "", false, None),
        ("again-picked", "", false, None),
    ] {
        let mut e = Env::new(name);
        let path = e.root.join("manifests/plain.toml");
        let manifest = std::fs::read_to_string(&path)
            .unwrap()
            .replace("min_engine = 1", "min_engine = 2");
        std::fs::write(
            path,
            format!(
                "{manifest}\n[[launch.option]]\nid = \"skip\"\nlabel = \"option-skip-permissions\"\nargs = [\"--yolo\"]\nskips_permissions = true\n"
            ),
        )
        .unwrap();
        e.start();
        let id = e.launch_with("plain", &["skip"]);
        e.wait("the first launch and ledger entry", |e| {
            e.reports("plain-").len() == 1
                && e.node().ledger.get(&id).is_some_and(|x| {
                    x.session_id.is_empty() && x.launch_options == ["skip"] && x.skips_permissions
                })
        });
        assert!(args(&e.reports("plain-")[0]).iter().any(|a| a == "--yolo"));

        let ledger = &e.node().ledger;
        let now = ledger.get(&id).unwrap().updated_at_ms;
        if name == "again-granted" {
            // Exercise a grant-started ledger entry without a local parent to mask the grant check.
            let mut start = e
                .node()
                .events
                .events_after(0)
                .into_iter()
                .find_map(|event| match event.body {
                    Some(v1::event::Body::AgentStarted(start)) if start.agent_id == id => {
                        Some(start)
                    }
                    _ => None,
                })
                .unwrap();
            start.start_grant_id = "test-grant".into();
            ledger.observe(&v1::event::Body::AgentStarted(start), now);
            assert!(!ledger.get(&id).unwrap().start_grant_id.is_empty());
        }

        e.resume_all = true;
        e.start();
        assert_eq!(e.why(&id), reason("no_session"));
        assert!(!e.running(&id));
        let ledger = &e.node().ledger;
        let saved = ledger.get(&id).unwrap();
        assert!(saved.interrupted());
        if name == "again-picked" {
            // The tick copies the live supervisor's picked flag into the ledger. Set this
            // synthetic flag while the agent is interrupted so no live run can overwrite it.
            assert!(ledger.set_picked(&id, true, saved.updated_at_ms));
            assert!(ledger.get(&id).unwrap().picked);
        }
        assert_eq!(e.reports("plain-").len(), 1);
        std::fs::write(e.root.join("data/policy"), policy).unwrap();
        let mark = e.node().events.next_seq().saturating_sub(1);
        e.resume(&id, true).unwrap();
        e.wait("the manual restart", |e| e.reports("plain-").len() == 2);
        let reports = e.reports("plain-");
        assert_eq!(
            reports
                .iter()
                .filter(|report| args(report).iter().any(|a| a == "--yolo"))
                .count(),
            if skips { 2 } else { 1 },
            "{name}"
        );
        assert!(
            e.node()
                .events
                .events_after(mark)
                .iter()
                .any(|event| matches!(
                    event.body.as_ref(),
                    Some(v1::event::Body::AgentStarted(start))
                        if start.agent_id == id && start.skips_permissions == skips
                            && start.resume_permission_reason.as_deref() == permission_reason
                )),
            "{name}"
        );
    }
}

#[test]
fn a_structured_resume_uses_the_recorded_choice_only_if_the_policy_allows_it() {
    if !supported() {
        return;
    }
    for (name, policy, mode) in [
        (
            "adapter-allow",
            "skip_permissions = allow\n",
            "bypassPermissions",
        ),
        ("adapter-forbid", "skip_permissions = forbid\n", "default"),
    ] {
        let mut e = Env::new(name);
        let id = e.launch_with("adapter", &["skip"]);
        e.wait("the recorded structured session", |e| {
            e.node().ledger.get(&id).is_some_and(|x| {
                !x.session_id.is_empty() && x.launch_options == ["skip"] && x.skips_permissions
            })
        });
        e.start();
        std::fs::write(e.root.join("data/policy"), policy).unwrap();
        let mark = e
            .node()
            .events
            .events_after(0)
            .last()
            .map_or(0, |event| event.seq);
        e.resume(&id, false).unwrap();
        e.wait("the mode reported by the resumed adapter", |e| {
            e.node().events.events_after(mark).iter().any(|event| {
                matches!(
                    event.body.as_ref(),
                    Some(v1::event::Body::AgentSessionOptions(options))
                        if options.agent_id == id && options.current_mode == mode
                )
            })
        });
        assert!(e.running(&id));
    }
}

#[test]
fn resume_auto_brings_agents_back_eight_at_a_time_at_most_sixteen_and_not_twice_in_ten_minutes() {
    if !supported() {
        return;
    }
    use agora_node::daemon::{AUTO_RESUME_GAP, AUTO_RESUME_MAX, AUTO_RESUME_TOTAL};
    // ADR-0062 item 4: `agora node run --resume auto` needs no policy file and covers every kind and folder. At most AUTO_RESUME_MAX at
    // once, the next round a few seconds later, AUTO_RESUME_TOTAL at one start; the rest stay offered. An agent with no session of
    // its own stays offered too.
    let mut e = Env::new("all");
    let probes: Vec<String> = (0..=AUTO_RESUME_TOTAL).map(|_| e.launch("probe")).collect();
    let plain = e.launch("plain");
    for p in &probes {
        e.wait("the probe's session", |e| !e.session(p).is_empty());
    }
    e.resume_all = true;
    e.start();
    let back = |e: &Env| probes.iter().filter(|p| e.running(p)).count();
    // The socket answers before the first round ends. Wait for its durable marks, rather than assuming start() joined it.
    let marked = |e: &Env, id: &str| e.node().ledger.get(id).unwrap().auto_resumed_at_ms;
    e.wait("the first group recorded", |e| {
        probes[..AUTO_RESUME_MAX].iter().all(|id| marked(e, id) > 0)
    });
    e.wait("the second round recorded", |e| {
        back(e) == AUTO_RESUME_TOTAL
            && probes[..AUTO_RESUME_TOTAL]
                .iter()
                .all(|id| marked(e, id) > 0)
    });
    // A transient count of eight can be missed, or observed on the way to an oversized first round. The recorded
    // boundary must instead separate the first eight from every later return by the whole inter-round gap.
    let first_end = probes[..AUTO_RESUME_MAX]
        .iter()
        .map(|id| marked(&e, id))
        .max()
        .unwrap();
    let second_start = probes[AUTO_RESUME_MAX..AUTO_RESUME_TOTAL]
        .iter()
        .map(|id| marked(&e, id))
        .min()
        .unwrap();
    assert!(second_start >= first_end + AUTO_RESUME_GAP.as_millis() as u64,
        "more than {AUTO_RESUME_MAX} in the first round: first ended {first_end}, second began {second_start}");
    assert_eq!(back(&e), AUTO_RESUME_TOTAL);
    let last = probes.last().unwrap();
    assert!(!e.running(last));
    assert!(e.node().ledger.get(last).unwrap().interrupted());
    assert!(!e.running(&plain));
    assert!(e.node().ledger.get(&plain).unwrap().interrupted());
    // ADR-0205: each one left says why; one that only waited for its turn was announced without a reason.
    assert_eq!(e.why(last), reason("over_limit"));
    assert_eq!(e.why(&plain), reason("no_session"));
    assert_eq!(e.why(&probes[AUTO_RESUME_TOTAL - 1]), reason(""));

    // A restart soon after (a crash loop): the ones just brought back stay offered; only the one never brought back comes back.
    e.start();
    for id in &probes[..AUTO_RESUME_TOTAL] {
        assert_eq!(e.why(id), reason("cooldown"));
    }
    assert_eq!(e.why(&plain), reason("no_session"));
    e.wait("the only agent outside the cooldown", |e| e.running(last));
    assert_eq!(back(&e), 1);

    // Without it (and without a policy file) nothing comes back by itself.
    e.resume_all = false;
    e.start();
    for id in probes.iter().chain(std::iter::once(&plain)) {
        assert_eq!(e.why(id), reason("not_covered"));
    }
    assert_eq!(back(&e), 0);
}

#[test]
fn the_policy_file_always_wins_over_resume_auto() {
    if !supported() {
        return;
    }
    // ADR-0062 item 4: a `resume` line in the node's own policy file is the stricter rule: `ask` (or any other word) stops the flag,
    // and `auto` keeps it to the kinds and folders it lists.
    let mut e = Env::new("policy");
    e.resume_all = true;
    let p = e.launch("probe");
    e.wait("the probe's session", |e| !e.session(&p).is_empty());
    std::fs::create_dir_all(e.root.join("data")).unwrap();
    for policy in [
        "resume = ask\n".to_string(),
        "resume = forbid\n".to_string(),
        format!(
            "resume = auto\nresume.kinds = adapter\nresume.folders = {}\n",
            e.root.join("work").display()
        ),
    ] {
        std::fs::write(e.root.join("data/policy"), &policy).unwrap();
        for _ in 0..2 {
            e.start();
            assert_eq!(e.why(&p), reason("not_covered"), "{policy}");
            assert!(!e.running(&p), "{policy}");
            assert!(e.node().ledger.get(&p).unwrap().interrupted(), "{policy}");
        }
    }
}

/// Audit F2040: a second node started on a home another node runs (`agora node run --resume auto` again) fails, and before it fails
/// it touches nothing of that home: it resumes none of the running node's interrupted agents (which would run on under no node, on
/// the same session), and the ledger does not say one was brought back by itself.
#[test]
fn a_second_node_on_a_home_in_use_resumes_nothing_before_it_fails() {
    if !supported() {
        return;
    }
    let mut e = Env::new("second-node");
    let p = e.launch("probe");
    e.wait("the probe's session", |e| !e.session(&p).is_empty());
    e.start();
    assert!(e.node().ledger.get(&p).unwrap().interrupted());
    // Only this test's agents: the file's other tests run beside it in this process, and theirs start and end meanwhile.
    let root = std::fs::canonicalize(&e.root).unwrap_or_else(|_| e.root.clone());
    let fakes = || -> std::collections::HashSet<u32> {
        agora_platform::process_children(std::process::id())
            .unwrap_or_default()
            .into_iter()
            .filter(|pid| {
                agora_platform::process_identity(*pid).is_ok_and(|i| i.name.contains("agora-fake"))
                    && agora_platform::process_cwd(*pid)
                        .is_ok_and(|c| std::fs::canonicalize(&c).unwrap_or(c).starts_with(&root))
            })
            .collect()
    };
    let before = fakes();
    e.doing("starting a second node on the same home");
    let second = Node::start(&NodeConfig {
        resume_all: true,
        node_id: "node-resume".into(),
        socket: e.root.join("n.sock"),
        data_dir: e.root.join("data"),
        worktree_root: e.root.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(e.root.join("manifests")),
        projects: vec![],
        limits: NodeLimits::default(),
    });
    let leaked: Vec<u32> = fakes().difference(&before).copied().collect();
    // What a failed start left is ended here, before anything is asserted, so a failure leaves no agent behind.
    for pid in &leaked {
        if let Ok(id) = agora_platform::process_identity(*pid) {
            let _ = agora_platform::kill_process_if_same(&id);
        }
    }
    match second {
        Err(agora_node::daemon::NodeError::Io(err)) => {
            assert_eq!(err.kind(), std::io::ErrorKind::AddrInUse, "{err}")
        }
        Ok(_) => panic!("a second node started on a home in use"),
    }
    assert!(
        leaked.is_empty(),
        "a node that did not start resumed {leaked:?}"
    );
    let ledger: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            e.root
                .join("data")
                .join(agora_node::ledger::LEDGER_DIR)
                .join(agora_node::ledger::LEDGER_FILE),
        )
        .unwrap(),
    )
    .unwrap();
    let entry = ledger["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["agent_id"] == p.as_str())
        .unwrap();
    assert_eq!(entry["auto_resumed_at_ms"].as_u64(), Some(0), "{entry}");
    // The running node is undisturbed: it still offers the agent, and it can resume it.
    assert!(e.node().ledger.get(&p).unwrap().interrupted());
    assert!(!e.running(&p));
    e.resume(&p, false).unwrap();
    assert!(e.running(&p));
}

/// ADR-0060 Amendment A, a real restart: the node brings back by itself an agent that was working, and its resume carries the kind's
/// sentence as one argument; the ledger says it was sent and a second start does not send it again.
#[test]
fn a_working_agent_brought_back_by_itself_is_given_the_kinds_carry_on_sentence_once() {
    if !supported() {
        return;
    }
    let mut e = Env::new("carry-working");
    let id = e.launch("carry");
    e.wait("the session", |e| !e.session(&id).is_empty());
    e.set_state(&id, v1::AgentState::Working);
    e.resume_all = true;
    e.start();
    e.wait("the agent back", |e| e.running(&id));
    e.wait("the probe", |e| !e.probes("carry-").is_empty());
    let carried = e.probes("carry-");
    assert_eq!(carried.len(), 1, "{carried:?}");
    // The sentence is an argument of its own, after the session id; the plain resume command did not run.
    let sid = e.session(&id);
    let args = &carried[0];
    assert_eq!(
        &args[args.len() - 3..],
        ["--resume", sid.as_str(), SENTENCE]
    );
    assert!(e.probes("resume-").is_empty(), "the plain resume ran too");
    // The node writes both times once the resume has returned, on its own thread: the agent can be seen running before that.
    e.wait("the times of its sentence and its return", |e| {
        let entry = e.node().ledger.get(&id).unwrap();
        entry.continue_sent_ms > 0 && entry.auto_resumed_at_ms > 0
    });
    // Another stop and start soon after: it is not brought back again by itself (a crash loop), so nothing more is sent.
    e.start();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(e.probes("carry-").len(), 1);
}

/// The message is never sent otherwise: not to an agent that waited for a person (it could answer a permission prompt), nor to an idle
/// one, nor when the owner's policy says off, nor when a person pressed Resume.
#[test]
fn the_carry_on_sentence_is_never_sent_unless_the_agent_was_working_and_the_node_resumed_it() {
    // Either command wrote its probe: the assertions then say which one it was.
    let any_probe = |e: &Env| !e.probes("resume-").is_empty() || !e.probes("carry-").is_empty();
    if !supported() {
        return;
    }
    for (name, state) in [
        ("blocked", v1::AgentState::Blocked),
        ("idle", v1::AgentState::Idle),
    ] {
        let mut e = Env::new(&format!("carry-{name}"));
        let id = e.launch("carry");
        e.wait("the session", |e| !e.session(&id).is_empty());
        e.set_state(&id, state);
        e.resume_all = true;
        e.start();
        e.wait("the agent back", |e| e.running(&id));
        e.wait("a probe", |e| any_probe(e));
        assert!(
            e.probes("carry-").is_empty(),
            "{name}: the sentence was sent"
        );
        assert_eq!(e.node().ledger.get(&id).unwrap().continue_sent_ms, 0);
    }
    // The owner's policy says off: resumed by itself, but without the sentence.
    let mut e = Env::new("carry-off");
    let id = e.launch("carry");
    e.wait("the session", |e| !e.session(&id).is_empty());
    e.set_state(&id, v1::AgentState::Working);
    std::fs::create_dir_all(e.root.join("data")).unwrap();
    std::fs::write(e.root.join("data/policy"), "resume.continue = off\n").unwrap();
    e.resume_all = true;
    e.start();
    e.wait("the agent back", |e| e.running(&id));
    e.wait("a probe", |e| any_probe(e));
    assert!(e.probes("carry-").is_empty(), "off: the sentence was sent");
    // A person pressed Resume: they are there, so nothing is sent for them.
    let mut e = Env::new("carry-person");
    let id = e.launch("carry");
    e.wait("the session", |e| !e.session(&id).is_empty());
    e.set_state(&id, v1::AgentState::Working);
    e.start();
    assert_eq!(e.why(&id), reason("not_covered"));
    assert!(!e.running(&id));
    e.resume(&id, false).unwrap();
    e.wait("a probe", |e| any_probe(e));
    assert!(
        e.probes("carry-").is_empty(),
        "Resume: the sentence was sent"
    );
    assert_eq!(e.node().ledger.get(&id).unwrap().continue_sent_ms, 0);
    // A kind with no carry-on command in its manifest is resumed as usual, whatever it was doing.
    let mut e = Env::new("carry-none");
    let id = e.launch("probe");
    e.wait("the session", |e| !e.session(&id).is_empty());
    e.set_state(&id, v1::AgentState::Working);
    e.resume_all = true;
    e.start();
    e.wait("the agent back", |e| e.running(&id));
    assert_eq!(e.node().ledger.get(&id).unwrap().continue_sent_ms, 0);
}

/// ADR-0060 Amendment A, the policy line: on by default, on only by the word `on`, and the stricter reading when the file exists but
/// cannot be read (a reviewer found it fell back to on).
#[test]
fn the_carry_on_policy_is_on_by_default_and_off_for_anything_but_on_or_an_unreadable_file() {
    use agora_node::daemon::read_policy;
    let dir = std::env::temp_dir().join(format!("carry-policy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let off = |text: &str| {
        let f = dir.join("policy");
        std::fs::write(&f, text).unwrap();
        read_policy(&f).resume.no_carry_on
    };
    // No file, no line, `on`: carrying on is allowed.
    assert!(!read_policy(&dir.join("missing")).resume.no_carry_on);
    assert!(!off("resume = auto\n"));
    assert!(!off("resume.continue = on\n"));
    assert!(!off("resume.continue =   on  \n"));
    // `off`, any other word, or an empty value: not allowed.
    for text in [
        "resume.continue = off\n",
        "resume.continue = maybe\n",
        "resume.continue = ON\n",
        "resume.continue =\n",
    ] {
        assert!(off(text), "{text:?}");
    }
    // A file that exists and cannot be read (a folder where the file should be): not allowed.
    let unreadable = dir.join("folder");
    std::fs::create_dir_all(&unreadable).unwrap();
    assert!(read_policy(&unreadable).resume.no_carry_on);
    let _ = std::fs::remove_dir_all(&dir);
}

/// ADR-0118 Amendment D: a kind with `[resume] fork_args` is resumed after a node restart under a new id the node chose, forked from
/// the one it held; the session ledger keeps both. A resume whose run never took a turn left no conversation under its new id: the
/// next one continues the id it was forked from. After a turn the next resume continues the new id, so the chain reads back step by
/// step. The probe writes its conversation in its account folder only at a turn, as Claude Code does.
#[test]
fn a_forked_resume_continues_under_the_nodes_id_and_falls_back_while_it_was_never_spoken_to() {
    if !supported() {
        return;
    }
    let mut e = Env::new("fork");
    let q = |v: Vec<String>| serde_json::to_string(&v).unwrap();
    let probe = |file: &str| {
        vec![
            fake(),
            "--probe-directory".into(),
            e.root.join(file).to_string_lossy().into_owned(),
        ]
    };
    let mut resume = probe("forky-resume-{pid}.json");
    resume.extend(["--resume".to_string(), "{session_id}".to_string()]);
    std::fs::write(
        e.root.join("manifests/forky.toml"),
        format!(
            "kind = \"forky\"\ndisplay_name = \"forky\"\nversion = \"1\"\nmin_engine = 41\n[process]\nlaunch = {}\n\
             [session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n\
             [resume]\nargv = {}\nfork_args = [\"--fork-session\", \"--session-id\", \"{{new_session_id}}\"]\n\
             [accounts]\nconfig_dir_env = \"FAKE_SESSION_STORE\"\n\
             [sessions]\nid_filename = true\nglob = \"{{config_dir}}/projects/*/*.jsonl\"\nconfig_dir = \"{{home}}/.forky-unused\"\n\
             id = \"sessionId\"\ncwd = \"cwd\"\ntime = \"timestamp\"\n",
            q(probe("forky-start-{pid}.json")),
            q(resume)
        ),
    )
    .unwrap();
    // The kind runs in an account of its own, so its conversations are in a folder of this test, never the home folder.
    let store = agora_node::accounts::AccountStore::in_data(&e.root.join("data"));
    let account = store.add("forky", "Work").unwrap();
    store.choose("forky", Some(&account.id)).unwrap();
    let folder = store.ready_root(&account.id).unwrap();
    let conversation = |id: &str| folder.join("projects/x").join(format!("{id}.jsonl"));
    e.start();
    let id = e.launch("forky");
    e.wait("the first start", |e| !e.reports("forky-start-").is_empty());
    let first = e.session(&id);
    assert_eq!(first.len(), 36, "{first}");
    let turn = |e: &Env| {
        let sup = e.node().supervisor.lock().unwrap();
        sup.terminal(&agora_core::AgentId::new(id.clone()))
            .unwrap()
            .input_handle()
            .unwrap()
            // A line for the probe: `\r` is one on a Unix terminal (ICRNL), `\n` on a Windows ConPTY; a second one is a second turn.
            .write_input(b"hello\r\n")
            .unwrap();
    };
    turn(&e);
    e.wait("the first conversation", |_| conversation(&first).is_file());
    let forked = |e: &Env| -> (String, String) {
        let reports = e.reports("forky-resume-");
        assert_eq!(reports.len(), 1, "{reports:?}");
        let a = args(&reports[0]);
        let resumed = a.windows(2).find(|w| w[0] == "--resume").unwrap()[1].clone();
        assert!(a.iter().any(|x| x == "--fork-session"), "{a:?}");
        let new = a.windows(2).rev().find(|w| w[0] == "--session-id").unwrap()[1].clone();
        (resumed, new)
    };
    let clear = |e: &Env| {
        for f in std::fs::read_dir(&e.root).unwrap().flatten() {
            if f.file_name().to_string_lossy().starts_with("forky-resume-") {
                std::fs::remove_file(f.path()).unwrap();
            }
        }
    };
    let resumed = |e: &mut Env| -> (String, String) {
        e.start();
        clear(e);
        e.resume(&id, false).unwrap();
        e.wait("the resume", |e| !e.reports("forky-resume-").is_empty());
        let (from, new) = forked(e);
        // The node holds the new id, with the one it was forked from beside it (written by its tick).
        e.wait("the fork in the ledger", |e| {
            e.node()
                .ledger
                .get(&id)
                .is_some_and(|x| x.session_id == new && x.fork_of() == Some(from.as_str()))
        });
        (from, new)
    };

    // A node restart: resumed from the first id under a new one.
    let (from, second) = resumed(&mut e);
    assert_eq!(from, first);
    assert_ne!(second, first);
    // Again before any turn: nothing was written under the second id, so the resume continues the first one, under a third id.
    let (from, third) = resumed(&mut e);
    assert_eq!(from, first, "never the id that was never spoken to");
    assert!(!conversation(&second).exists());
    assert!(third != second && third != first);
    // A turn, then a restart: the third id has the conversation now, and is the one resumed.
    turn(&e);
    e.wait("the third conversation", |_| conversation(&third).is_file());
    // ADR-0209: this fork continues the conversation even after the first commit.
    let entry = e.node().ledger.get(&id).unwrap();
    first_commit(&e.folder());
    let (from, fourth) = resumed(&mut e);
    assert_eq!(
        e.node().ledger.get(&id).unwrap().project_id,
        entry.project_id
    );
    assert_eq!(from, third);
    assert!(fourth != third && fourth != first);
}

/// F519170 (t-13857): a structured agent asks the person, and its machine restarts before anyone answers. The agent is only offered to
/// Resume now, so nothing can take an answer: its conversation says the question was cancelled ("the agent went away before anyone
/// decided"), as a stop by hand and a resume say it, instead of leaving it waiting for the person in the window's pages.
#[test]
fn an_interrupted_agents_open_question_is_cancelled_in_its_conversation() {
    if !supported() {
        return;
    }
    let mut e = Env::new("asked");
    let adapter = e.launch("adapter");
    let id = agora_core::AgentId::new(adapter.clone());
    e.wait("the adapter's session", |e| {
        e.session(&adapter) == "native-s-1"
    });
    e.client()
        .call(Cmd::AgentPrompt(v1::AgentPrompt {
            attachment_ids: Vec::new(),
            agent_id: adapter.clone(),
            text: "ask".into(),
        }))
        .unwrap()
        .unwrap();
    let questions = |entries: Vec<v1::ChatEntry>| -> Vec<i32> {
        entries
            .into_iter()
            .filter(|x| x.kind == v1::ChatKind::Permission as i32)
            .map(|x| x.permission_outcome)
            .collect()
    };
    e.wait("the question, waiting for the person", |e| {
        questions(e.node().chat.snapshot(&id)) == [v1::PermissionOutcome::Pending as i32]
    });
    // The machine stops: the node goes, its agents end with it. A new node starts on the same data folder.
    e.start();
    assert_eq!(e.why(&adapter), reason("not_covered"));
    assert!(!e.running(&adapter));
    // The window's pages come from the agent's file, which the node's writer brings up to date a moment later.
    let end = Instant::now() + Duration::from_secs(10);
    let mut pages = questions(e.node().chat.history(&id, u64::MAX, 50).0);
    while pages != [v1::PermissionOutcome::Cancelled as i32] && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
        pages = questions(e.node().chat.history(&id, u64::MAX, 50).0);
    }
    assert_eq!(
        pages,
        [v1::PermissionOutcome::Cancelled as i32],
        "the interrupted agent's question still waits for an answer nothing can take"
    );
    assert_eq!(
        questions(e.node().chat.snapshot(&id)),
        [v1::PermissionOutcome::Cancelled as i32],
        "a window that follows the agent is told the question is cancelled"
    );
    // The next start on the same folder finds nothing waiting: the page still says cancelled, and no ring is held for the agent.
    e.start();
    assert_eq!(
        questions(e.node().chat.history(&id, u64::MAX, 50).0),
        [v1::PermissionOutcome::Cancelled as i32]
    );
    assert!(
        e.node().chat.snapshot(&id).is_empty(),
        "a second start reads nothing in"
    );
}

/// Records that `helper` was started by `parent` (as an `agent_start` would have it in the ledger), keeping its session.
fn make_helper(e: &Env, helper: &str, parent: &str, kind: &str) {
    let entry = e.node().ledger.get(helper).unwrap();
    e.node()
        .events
        .record_bodies(vec![v1::event::Body::AgentStarted(v1::AgentStarted {
            agent_id: helper.into(),
            project_id: entry.project_id,
            node_id: "node-resume".into(),
            worktree_id: String::new(),
            kind: kind.into(),
            level: 2,
            parent_agent_id: parent.into(),
            ..Default::default()
        })]);
}

/// t-13898: on `--resume auto` a helper comes back after its parent, by the agents' numbers (agent-9 before agent-10, not as text,
/// which would put agent-10 first), so its parent runs when its turn comes and it comes back with its parent.
#[test]
fn on_auto_a_helper_numbered_past_ten_comes_back_after_its_parent() {
    if !supported() {
        return;
    }
    let mut e = Env::new("helper-auto");
    for _ in 0..8 {
        e.launch("plain");
    }
    let parent = e.launch("probe");
    let helper = e.launch("probe");
    assert_eq!((parent.as_str(), helper.as_str()), ("agent-9", "agent-10"));
    e.wait("both sessions", |e| {
        !e.session(&parent).is_empty() && !e.session(&helper).is_empty()
    });
    make_helper(&e, &helper, &parent, "probe");
    e.wait("the helper's session kept", |e| {
        !e.session(&helper).is_empty()
    });
    e.resume_all = true;
    e.start();
    e.wait("both back by themselves", |e| {
        e.running(&parent) && e.running(&helper)
    });
    let views = e.node().supervisor.lock().unwrap().list();
    let v = views.iter().find(|v| v.id.as_str() == helper).unwrap();
    assert_eq!(v.parent.as_ref().map(|p| p.as_str()), Some(parent.as_str()));
}

/// t-13898 (a), F519171: on `--resume auto` a helper whose parent has no session of its own (it comes back only by a person's Start
/// again) is not brought back at the start: its parent does not run. It waits for that parent: once the person starts the parent again,
/// the node brings the helper back by itself, by the same policy, with its parent.
#[test]
fn on_auto_a_helper_comes_back_once_its_parent_is_started_again() {
    if !supported() {
        return;
    }
    let mut e = Env::new("helper-orphan");
    let parent = e.launch("plain");
    let helper = e.launch("probe");
    e.wait("the helper's session", |e| !e.session(&helper).is_empty());
    make_helper(&e, &helper, &parent, "probe");
    e.wait("the helper's session kept", |e| {
        !e.session(&helper).is_empty()
    });
    e.resume_all = true;
    e.start();
    // The socket answers before the first round ends: wait until the worker actually refused the helper.
    e.wait("the helper waiting for its parent", |e| {
        e.why(&helper) == ("refused".into(), "agent.parent_not_running".into())
    });
    assert_eq!(e.why(&parent), reason("no_session"));
    assert!(
        !e.running(&parent),
        "no session: offered to Start again only"
    );
    assert!(
        !e.running(&helper),
        "not brought back: its parent does not run"
    );
    let offered = e
        .interrupted()
        .into_iter()
        .rev()
        .find(|i| i.agent_id == helper)
        .unwrap();
    assert!(offered.resumable, "{offered:?}");
    // ADR-0205: it was announced without a reason, then once more, of the same interruption, with the refusal's code.
    let start: Vec<_> = e
        .interrupted()
        .into_iter()
        .filter(|i| i.agent_id == helper)
        .collect();
    assert_eq!(start.len(), 2, "{start:?}");
    assert!(start[0].not_brought_back.is_empty());
    assert_eq!(
        (
            start[1].not_brought_back.as_str(),
            start[1].not_brought_back_code.as_str()
        ),
        ("refused", "agent.parent_not_running")
    );
    assert_eq!(start[0].interrupted_at_ms, start[1].interrupted_at_ms);
    // The person starts the parent again: the helper that waited for it comes back by itself, with its parent.
    e.resume(&parent, true).unwrap();
    e.wait("the helper back with its parent", |e| e.running(&helper));
    let views = e.node().supervisor.lock().unwrap().list();
    let v = views.iter().find(|v| v.id.as_str() == helper).unwrap();
    assert_eq!(v.parent.as_ref().map(|p| p.as_str()), Some(parent.as_str()));
}

/// t-13898 (b), F519171: on `--resume auto` a parent brought back by itself in the last cooldown is not brought back again, so its helper
/// is refused at the start (its parent does not run). When the person resumes the parent, the helper that waited for it comes back too.
#[test]
fn on_auto_a_helper_of_a_parent_in_cooldown_comes_back_once_the_parent_is_resumed() {
    if !supported() {
        return;
    }
    let mut e = Env::new("helper-cooling");
    let parent = e.launch("probe");
    let helper = e.launch("probe");
    e.wait("both sessions", |e| {
        !e.session(&parent).is_empty() && !e.session(&helper).is_empty()
    });
    make_helper(&e, &helper, &parent, "probe");
    e.wait("the helper's session kept", |e| {
        !e.session(&helper).is_empty()
    });
    // The parent came back by itself a moment ago: in its cooldown at the next start.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    e.node().ledger.mark_auto_resumed(&parent, now);
    e.resume_all = true;
    e.start();
    e.wait("the helper waiting for its parent in cooldown", |e| {
        e.why(&helper) == ("refused".into(), "agent.parent_not_running".into())
    });
    assert_eq!(e.why(&parent), reason("cooldown"));
    assert!(!e.running(&parent), "in its cooldown: offered only");
    assert!(
        !e.running(&helper),
        "not brought back: its parent does not run"
    );
    e.resume(&parent, false).unwrap();
    e.wait("the helper back with its parent", |e| e.running(&helper));
    let views = e.node().supervisor.lock().unwrap().list();
    let v = views.iter().find(|v| v.id.as_str() == helper).unwrap();
    assert_eq!(v.parent.as_ref().map(|p| p.as_str()), Some(parent.as_str()));
}

/// t-13898 (c), F519171: a chain waits link by link. On `--resume auto` a helper of a helper is refused with the helper (neither parent
/// runs); once the person starts the first agent again, its helper comes back, and that helper's own helper after it.
#[test]
fn on_auto_a_chain_of_helpers_comes_back_link_by_link_after_its_first_agent() {
    if !supported() {
        return;
    }
    let mut e = Env::new("helper-chain");
    let first = e.launch("plain");
    let helper = e.launch("probe");
    let inner = e.launch("probe");
    e.wait("both sessions", |e| {
        !e.session(&helper).is_empty() && !e.session(&inner).is_empty()
    });
    make_helper(&e, &helper, &first, "probe");
    make_helper(&e, &inner, &helper, "probe");
    e.wait("the sessions kept", |e| {
        !e.session(&helper).is_empty() && !e.session(&inner).is_empty()
    });
    e.resume_all = true;
    e.start();
    e.wait("both helpers waiting for their parents", |e| {
        [&helper, &inner]
            .iter()
            .all(|id| e.why(id) == ("refused".into(), "agent.parent_not_running".into()))
    });
    assert_eq!(e.why(&first), reason("no_session"));
    assert!(!e.running(&helper) && !e.running(&inner));
    e.resume(&first, true).unwrap();
    e.wait("the chain back", |e| {
        e.running(&helper) && e.running(&inner)
    });
    let views = e.node().supervisor.lock().unwrap().list();
    let parent_of = |id: &str| {
        views
            .iter()
            .find(|v| v.id.as_str() == id)
            .and_then(|v| v.parent.as_ref().map(|p| p.as_str().to_string()))
    };
    assert_eq!(parent_of(&helper).as_deref(), Some(first.as_str()));
    assert_eq!(parent_of(&inner).as_deref(), Some(helper.as_str()));
}

/// t-13898 (d), F519171: a helper that waits for its parent is tried again under the owner's resume setting as it reads at its turn:
/// one turned to `ask` meanwhile keeps it offered, even once the parent is started again.
#[test]
fn a_waiting_helper_is_not_brought_back_once_the_owner_turned_resume_to_ask() {
    if !supported() {
        return;
    }
    let mut e = Env::new("helper-asked");
    let parent = e.launch("plain");
    let helper = e.launch("probe");
    e.wait("the helper's session", |e| !e.session(&helper).is_empty());
    make_helper(&e, &helper, &parent, "probe");
    e.wait("the helper's session kept", |e| {
        !e.session(&helper).is_empty()
    });
    e.resume_all = true;
    e.start();
    e.wait("the helper parked before the policy changes", |e| {
        e.why(&helper) == ("refused".into(), "agent.parent_not_running".into())
    });
    assert_eq!(e.why(&parent), reason("no_session"));
    assert!(!e.running(&helper));
    std::fs::write(e.root.join("data/policy"), "resume = ask\n").unwrap();
    e.resume(&parent, true).unwrap();
    e.wait("the parent back", |e| e.running(&parent));
    // Past the round it would have come back in (one gap after the parent's start).
    std::thread::sleep(Duration::from_secs(8));
    assert!(!e.running(&helper), "resume = ask: offered only");
    let offered = e
        .interrupted()
        .into_iter()
        .rev()
        .find(|i| i.agent_id == helper)
        .unwrap();
    assert!(offered.resumable, "{offered:?}");
}

/// t-13898: a structured agent whose turn runs (held open, no question asked) with a prompt queued behind it (ADR-0090), and its
/// machine restarts. Returns the agent and the queued prompt's text, once the node holds both.
fn busy_with_a_queued_prompt(e: &Env) -> (String, &'static str) {
    // The adapter kind that reports its turns (`--turns`), so the node queues a prompt sent while one runs.
    let manifest = std::fs::read_to_string(e.root.join("manifests/adapter.toml"))
        .unwrap()
        .replace("kind = \"adapter\"", "kind = \"turns\"")
        .replace("\"--modes\"]", "\"--modes\", \"--turns\"]");
    assert!(manifest.contains("--turns"), "{manifest}");
    std::fs::write(e.root.join("manifests/turns.toml"), manifest).unwrap();
    let adapter = e.launch("turns");
    let id = agora_core::AgentId::new(adapter.clone());
    e.wait("the adapter's session", |e| {
        e.session(&adapter) == "native-s-1"
    });
    let prompt = |text: &str| {
        e.client()
            .call(Cmd::AgentPrompt(v1::AgentPrompt {
                attachment_ids: Vec::new(),
                agent_id: adapter.clone(),
                text: text.into(),
            }))
            .unwrap()
            .unwrap();
    };
    // A turn that stays open until the test makes `go.txt` (it never does): only the queued prompt waits, no question.
    prompt("hold:busy");
    e.wait("the turn, running", |e| {
        e.node().chat.snapshot(&id).iter().any(|x| x.text == "busy")
    });
    let later = "and then this";
    prompt(later);
    e.wait("the prompt, queued behind the turn", |e| {
        e.node()
            .chat
            .snapshot(&id)
            .iter()
            .any(|x| x.queued && x.text == later)
    });
    (adapter, later)
}

/// What the agent's conversation file holds once the node's writer has caught up with what `done` waits for (at most 10 s).
fn pages_when(
    e: &Env,
    adapter: &str,
    done: impl Fn(&[v1::ChatEntry]) -> bool,
) -> Vec<v1::ChatEntry> {
    let id = agora_core::AgentId::new(adapter);
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let pages = e.node().chat.history(&id, u64::MAX, 50).0;
        if done(&pages) || Instant::now() >= end {
            return pages;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

const DROPPED: &str = "adapter.queue_dropped";

/// t-13898 (resume = ask): the queued prompt dies with the node's queue. Its entry leaves the conversation and one notice names it;
/// the next start finds nothing waiting and reads nothing in.
#[test]
fn on_ask_a_prompt_queued_at_the_restart_is_dropped_once_and_said() {
    if !supported() {
        return;
    }
    let mut e = Env::new("queued-ask");
    let (adapter, later) = busy_with_a_queued_prompt(&e);
    let id = agora_core::AgentId::new(adapter.clone());
    e.start();
    assert_eq!(e.why(&adapter), reason("not_covered"));
    assert!(!e.running(&adapter));
    let pages = pages_when(&e, &adapter, |p| p.iter().any(|x| x.code == DROPPED));
    // F519067: the words are no user entry any more (nothing counts them as waiting), but the notice keeps them.
    assert!(
        pages
            .iter()
            .all(|x| x.role == v1::ChatRole::Agent as i32 || x.text != later),
        "{pages:?}"
    );
    assert!(
        pages.iter().any(|x| x.code == DROPPED && x.text == later),
        "the notice keeps the words: {pages:?}"
    );
    assert_eq!(
        pages.iter().filter(|x| x.code == DROPPED).count(),
        1,
        "{pages:?}"
    );
    // t-13898: the window reads the conversation through the node's command, also for an agent the restart left interrupted: the
    // notice and its words are there, not `agent.not_found`.
    let answer = e
        .client()
        .call(Cmd::ChatHistory(v1::ChatHistory {
            agent_id: adapter.clone(),
            before_entry_id: u64::MAX,
            limit: 50,
        }))
        .unwrap();
    let Ok(v1::CommandOk {
        result: Some(Ok_::ChatHistory(page)),
    }) = answer
    else {
        panic!("not a page: {answer:?}");
    };
    assert!(
        page.entries
            .iter()
            .any(|x| x.code == DROPPED && x.text == later),
        "the window reads the notice with its words: {:?}",
        page.entries
    );
    e.start();
    assert!(
        e.node().chat.snapshot(&id).is_empty(),
        "a second start reads nothing in"
    );
    let pages = e.node().chat.history(&id, u64::MAX, 50).0;
    assert_eq!(pages.iter().filter(|x| x.code == DROPPED).count(), 1);
    // F519067: the words stay where conversations stay. No other file of the node (its events for the hub, notices, logs) holds them.
    let mut elsewhere = Vec::new();
    let mut dirs = vec![e.root.join("data")];
    while let Some(dir) = dirs.pop() {
        for f in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = f.path();
            if path.ends_with(agora_node::transcript::TRANSCRIPTS_DIR) {
                continue;
            }
            if path.is_dir() {
                dirs.push(path);
            } else if std::fs::read(&path)
                .unwrap_or_default()
                .windows(later.len())
                .any(|w| w == later.as_bytes())
            {
                elsewhere.push(path);
            }
        }
    }
    assert!(
        elsewhere.is_empty(),
        "the words outside the conversation: {elsewhere:?}"
    );
}

/// t-13898 (resume = auto): the agent comes back by itself, its queued prompt is not sent to it, and the conversation says so once
/// (the start's own drop, not a second one from the resume's seed).
#[test]
fn on_auto_a_prompt_queued_at_the_restart_is_not_sent_and_said_once() {
    if !supported() {
        return;
    }
    let mut e = Env::new("queued-auto");
    let (adapter, later) = busy_with_a_queued_prompt(&e);
    let id = agora_core::AgentId::new(adapter.clone());
    e.resume_all = true;
    e.start();
    e.wait("the agent back by itself", |e| e.running(&adapter));
    let pages = pages_when(&e, &adapter, |p| p.iter().any(|x| x.code == DROPPED));
    // F519067: the words are no user entry any more (nothing counts them as waiting), but the notice keeps them.
    assert!(
        pages
            .iter()
            .all(|x| x.role == v1::ChatRole::Agent as i32 || x.text != later),
        "{pages:?}"
    );
    assert!(
        pages.iter().any(|x| x.code == DROPPED && x.text == later),
        "the notice keeps the words: {pages:?}"
    );
    assert_eq!(
        pages.iter().filter(|x| x.code == DROPPED).count(),
        1,
        "{pages:?}"
    );
    let shown = e.node().chat.snapshot(&id);
    assert!(
        shown
            .iter()
            .all(|x| !x.queued && (x.role == v1::ChatRole::Agent as i32 || x.text != later)),
        "{shown:?}"
    );
    assert_eq!(
        shown.iter().filter(|x| x.code == DROPPED).count(),
        1,
        "{shown:?}"
    );
}
