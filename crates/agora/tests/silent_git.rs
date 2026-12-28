//! t-13820: a Git that gives no answer (a network drive that is gone) for a project folder and for the folder of an agent that is to go
//! on: the node starts all the same, loses neither, and the agent comes back by itself once Git answers. A real `agora node run` in a
//! scratch home and the fake adapter (`agora-fake-agent --adapter`), never a real agent.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use agora_node::control::Client;
use agora_node::holder_note::{read_identity, Place};
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

fn wait_for(what: &str, most: Duration, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + most;
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// The `git` first on the `PATH`.
fn real_git() -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|d| d.join("git"))
        .find(|g| g.is_file())
        .expect("git on the PATH")
}

/// A home with one agent kind, `k`, hosted by the fake adapter, a repository, and a `git` that says nothing about that repository while
/// the file `silent` is there.
struct Rig {
    root: PathBuf,
    folder: PathBuf,
}

impl Rig {
    fn new(tag: &str) -> Rig {
        let root = std::env::temp_dir().join(format!("agora-silent-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let folder = root.join("work");
        for dir in [&root.join("manifests"), &root.join("data"), &folder] {
            std::fs::create_dir_all(dir).unwrap();
        }
        fake_agent_bin::hide_installed_host(&root, &root.join("manifests"));
        // Each start of its program is one line of `starts`.
        let program = format!(
            "echo s >> '{}'; exec '{}' --adapter --relay-session",
            root.join("starts").display(),
            fake_agent_bin::path()
        );
        let command = serde_json::to_string(&["/bin/sh", "-c", program.as_str()]).unwrap();
        std::fs::write(
            root.join("manifests/k.toml"),
            format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n"),
        )
        .unwrap();
        agora_platform::ensure_private_dir(&root.join("run")).unwrap();
        let git = real_git();
        let ok = |args: &[&str]| {
            let set = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
            assert!(Command::new(&git)
                .arg("-C")
                .arg(&folder)
                .args(set)
                .args(args)
                .status()
                .unwrap()
                .success());
        };
        ok(&["init", "-q", "-b", "main"]);
        ok(&["commit", "-q", "--allow-empty", "-m", "first"]);
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(
            bin.join("git"),
            format!(
                "#!/bin/sh\ncase \"$PWD $*\" in *'{0}/work'*) while [ -e '{0}/silent' ]; do sleep 0.2; done;; esac\nexec '{1}' \"$@\"\n",
                root.display(),
                git.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(
            bin.join("git"),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        Rig { root, folder }
    }

    fn launch(&self, c: &mut Client) -> String {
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
                kind: "k".into(),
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
}

impl Drop for Rig {
    fn drop(&mut self) {
        // Every `git` that still waits ends.
        let _ = std::fs::remove_file(self.root.join("silent"));
        // The holder of a node that had one, with its agents.
        for place in Place::ALL {
            if let Some((pid, _, _)) = read_identity(&self.root, place) {
                signal("-CONT", pid);
                let _ = agora_platform::terminate_process(pid);
            }
        }
        if std::thread::panicking() {
            eprintln!("the rig's home is kept at {}", self.root.display());
        } else {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

/// `agora node run` on the rig's home, with the rig's `git`; with `project`, the repository is one of its own projects.
struct RealNode(std::process::Child);

impl RealNode {
    fn start(rig: &Rig, resume: &str, project: bool, most: Duration) -> RealNode {
        let node = Self::spawn(rig, resume, project, false);
        node.up(rig, most);
        node
    }

    fn up(&self, rig: &Rig, most: Duration) {
        wait_for("the node's socket", most, || {
            Client::connect(&rig.root.join("node.sock")).is_ok()
        });
    }

    /// `kept`: it holds the home's role lock, as under `agora supervise node`, so its agents run in a holder and outlive it.
    fn spawn(rig: &Rig, resume: &str, project: bool, kept: bool) -> RealNode {
        use std::io::Write;
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(rig.root.join("node.log"))
            .unwrap();
        let _ = std::fs::remove_file(rig.root.join("node.sock"));
        let path = std::env::var_os("PATH").unwrap();
        let path = std::iter::once(rig.root.join("bin")).chain(std::env::split_paths(&path));
        // The shell becomes the node, with its number and start time, once the lock names them.
        let mut child = Command::new("/bin/sh")
            .args(["-c", "read go; exec \"$0\" \"$@\" </dev/null", AGORA])
            .args(["node", "run", "--resume", resume])
            .args(project.then_some("--project"))
            .args(project.then_some(&rig.folder))
            .env("AGORA_HOME", &rig.root)
            .env("PATH", std::env::join_paths(path).unwrap())
            .current_dir(&rig.root)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(log)
            .spawn()
            .unwrap();
        let lock = rig.root.join("run/node.lock");
        if kept {
            let start = agora_platform::process_start_time(child.id()).unwrap();
            std::fs::write(lock, format!("{} {start} test\n", child.id())).unwrap();
        } else {
            let _ = std::fs::remove_file(lock);
        }
        child.stdin.take().unwrap().write_all(b"go\n").unwrap();
        RealNode(child)
    }

    /// Told to end; how long it took.
    fn end(mut self) -> Duration {
        let began = Instant::now();
        let told = Command::new("kill")
            .args(["-TERM", &self.0.id().to_string()])
            .status()
            .unwrap();
        assert!(told.success());
        self.0.wait().unwrap();
        began.elapsed()
    }
}

impl Drop for RealNode {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn signal(which: &str, pid: u32) {
    let done = Command::new("kill")
        .args([which, &pid.to_string()])
        .status();
    assert!(done.unwrap().success());
}

/// The agent's entry in the ledger file.
fn ledger_entry(rig: &Rig, id: &str) -> agora_node::ledger::Entry {
    agora_node::ledger::read_entries(&rig.root.join("data"))
        .unwrap_or_default()
        .into_iter()
        .find(|e| e.agent_id == id)
        .unwrap_or_default()
}

fn projects(c: &mut Client) -> usize {
    match c
        .call(Cmd::ProjectList(v1::ProjectList {}))
        .unwrap()
        .unwrap()
        .result
    {
        Some(Ok_::ProjectList(l)) => l.projects.len(),
        other => panic!("{other:?}"),
    }
}

const SOON: Duration = Duration::from_secs(30);

impl Rig {
    fn starts(&self) -> usize {
        let said = std::fs::read_to_string(self.root.join("starts")).unwrap_or_default();
        said.lines().count()
    }

    fn silent(&self, on: bool) {
        let file = self.root.join("silent");
        if on {
            std::fs::write(file, "").unwrap();
        } else {
            std::fs::remove_file(file).unwrap();
        }
    }

    fn client(&self) -> Client {
        Client::connect(&self.root.join("node.sock")).unwrap()
    }

    /// Its agent, whose node was ended at once, as when the machine goes down.
    fn interrupted(&self) -> String {
        let node = RealNode::start(self, "ask", true, SOON);
        let mut c = self.client();
        assert_eq!(projects(&mut c), 1);
        let id = self.launch(&mut c);
        wait_for("the agent's process and session on disk", SOON, || {
            let e = ledger_entry(self, &id);
            e.pid != 0 && !e.session_id.is_empty()
        });
        drop(node);
        assert_eq!(self.starts(), 1);
        id
    }

    /// An agent in a holder, whose node was ended at once: its id and the holder.
    fn kept(&self) -> (String, u32) {
        let node = RealNode::spawn(self, "ask", false, true);
        node.up(self, SOON);
        let id = self.launch(&mut self.client());
        wait_for("the agent's holder and session on disk", SOON, || {
            let e = ledger_entry(self, &id);
            e.pid != 0 && e.holder_pid != 0 && !e.session_id.is_empty()
        });
        (id.clone(), ledger_entry(self, &id).holder_pid)
    }

    /// The next node, which brings that agent back by itself and waits for Git: up all the same, and the agent waits.
    fn waiting(&self, id: &str) -> RealNode {
        self.silent(true);
        let node = RealNode::start(self, "auto", false, Duration::from_secs(20));
        assert!(ledger_entry(self, id).interrupted());
        assert_eq!(self.starts(), 1);
        node
    }

    /// Why the node says it did not bring `id` back.
    fn reason(&self, id: &str) -> String {
        let said = self.client().call(Cmd::AgentList(v1::AgentList::default()));
        let Some(Ok_::AgentList(l)) = said.unwrap().unwrap().result else {
            panic!("no list of agents");
        };
        let here = l.interrupted.into_iter().find(|i| i.agent_id == id);
        here.expect("still offered").not_brought_back
    }

    fn runs(&self, id: &str) -> bool {
        let e = ledger_entry(self, id);
        !e.interrupted() && !e.ended && e.pid != 0
    }
}

#[test]
fn a_git_that_never_answers_holds_up_no_start_and_loses_no_agent() {
    let rig = Rig::new("start");
    let id = rig.interrupted();
    rig.silent(true);
    // Less than a new release has to say that it is up (`UPDATE_START_WAIT`, 60 s), or an update would be put back for it.
    let node = RealNode::start(&rig, "auto", true, Duration::from_secs(55));
    assert_eq!(projects(&mut rig.client()), 0, "nothing is known about it");
    // The resume that waits for Git does not hold up a stop, starts nothing after it, and leaves the agent as it was.
    let took = node.end();
    assert!(took < Duration::from_secs(20), "{took:?}");
    rig.silent(false);
    std::thread::sleep(Duration::from_secs(2));
    let e = ledger_entry(&rig, &id);
    assert!(e.interrupted() && !e.session_id.is_empty(), "{e:?}");
    assert_eq!(rig.starts(), 1);
}

#[test]
fn an_agent_whose_folder_answers_again_comes_back_once() {
    let rig = Rig::new("back");
    let id = rig.interrupted();
    let node = rig.waiting(&id);
    // A person asks for it too meanwhile: both wait for the same folder.
    let mut c = rig.client();
    let asked = std::thread::spawn({
        let agent_id = id.clone();
        move || {
            c.call(Cmd::AgentResume(v1::AgentResume {
                agent_id,
                ..Default::default()
            }))
        }
    });
    std::thread::sleep(Duration::from_secs(1));
    rig.silent(false);
    wait_for("the agent to come back", SOON, || rig.runs(&id));
    let _ = asked.join().unwrap();
    std::thread::sleep(Duration::from_secs(2));
    assert!(rig.runs(&id));
    assert_eq!(rig.starts(), 2, "one program, not one for each who asked");
    node.end();
}

#[test]
fn an_agent_removed_while_its_folder_gave_no_answer_does_not_come_back() {
    let rig = Rig::new("removed");
    let id = rig.interrupted();
    let node = rig.waiting(&id);
    let said = rig.client().call(Cmd::AgentForget(v1::AgentForget {
        agent_id: id.clone(),
    }));
    assert!(matches!(said, Ok(Ok(_))), "{said:?}");
    rig.silent(false);
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(rig.starts(), 1);
    assert_eq!(ledger_entry(&rig, &id).agent_id, "");
    node.end();
}

#[test]
fn an_agent_waits_for_the_person_once_coming_back_is_turned_off() {
    let rig = Rig::new("off");
    let id = rig.interrupted();
    let node = rig.waiting(&id);
    std::fs::write(rig.root.join("data/policy"), "resume = ask\n").unwrap();
    assert_eq!(rig.reason(&id), "", "not known yet");
    rig.silent(false);
    // t-16082: and it says why, once that is known.
    wait_for("the reason", SOON, || rig.reason(&id) == "not_covered");
    assert_eq!(rig.starts(), 1);
    assert!(ledger_entry(&rig, &id).interrupted());
    node.end();
}

/// Also when coming back is on, for other folders than its own: that is asked again once its folder answers.
#[test]
fn an_agent_waits_for_the_person_once_its_folder_is_not_listed() {
    let rig = Rig::new("unlisted");
    let id = rig.interrupted();
    let node = rig.waiting(&id);
    let policy = |folder: &std::path::Path| {
        format!(
            "resume = auto\nresume.kinds = k\nresume.folders = {}\n",
            folder.display()
        )
    };
    let other = rig.root.join("manifests");
    std::fs::write(rig.root.join("data/policy"), policy(&other)).unwrap();
    assert_eq!(rig.reason(&id), "", "not known yet");
    rig.silent(false);
    // t-16082: and it says why, once that is known.
    wait_for("the reason", SOON, || rig.reason(&id) == "not_covered");
    assert_eq!(rig.starts(), 1);
    assert!(ledger_entry(&rig, &id).interrupted());
    node.end();
    // Control: with its own folder listed it comes back.
    std::fs::write(rig.root.join("data/policy"), policy(&rig.folder)).unwrap();
    let node = RealNode::start(&rig, "ask", false, SOON);
    wait_for("the agent to come back", SOON, || rig.runs(&id));
    node.end();
}

/// t-13472: the two waits of a start together, each to its end: Git never answers for a project and for the folder of an agent that is
/// to go on, and the holder of another agent never answers either. An update would be put back after 60 s (`UPDATE_START_WAIT`).
#[test]
fn a_silent_git_and_a_silent_keeper_together_hold_up_no_start() {
    let rig = Rig::new("both");
    let waits = rig.interrupted();
    let (id, keeper) = rig.kept();
    let pid = ledger_entry(&rig, &id).pid;
    rig.silent(true);
    signal("-STOP", keeper);
    let began = Instant::now();
    let node = RealNode::spawn(&rig, "auto", true, true);
    node.up(&rig, Duration::from_secs(54));
    let took = began.elapsed();
    eprintln!("up after {took:?}");
    assert!(took > Duration::from_secs(29), "it did not wait: {took:?}");
    for id in [&id, &waits] {
        assert!(ledger_entry(&rig, id).interrupted());
    }
    let start = agora_platform::process_start_time(pid);
    assert!(start.is_some(), "the agent in the holder was ended");
    drop(node);
    signal("-CONT", keeper);
    rig.silent(false);
    let node = RealNode::spawn(&rig, "ask", false, true);
    node.up(&rig, SOON);
    wait_for("the agent to be taken up", SOON, || rig.runs(&id));
    assert_eq!(ledger_entry(&rig, &id).pid, pid);
}

/// A stop asked for while a start waits for a holder ends the wait at once, and no agent.
#[test]
fn a_stop_while_a_start_waits_for_its_keeper_ends_it() {
    let rig = Rig::new("stop");
    let (id, keeper) = rig.kept();
    let pid = ledger_entry(&rig, &id).pid;
    signal("-STOP", keeper);
    let node = RealNode::spawn(&rig, "ask", false, true);
    std::thread::sleep(Duration::from_secs(13));
    assert!(Client::connect(&rig.root.join("node.sock")).is_err());
    let took = node.end();
    assert!(took < Duration::from_secs(5), "{took:?}");
    signal("-CONT", keeper);
    let node = RealNode::spawn(&rig, "ask", false, true);
    node.up(&rig, SOON);
    wait_for("the agent to be taken up", SOON, || rig.runs(&id));
    assert_eq!(ledger_entry(&rig, &id).pid, pid);
}
