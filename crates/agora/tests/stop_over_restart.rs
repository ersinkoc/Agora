//! t-14149: a stop takes up to 6 s when the agent does not answer. The node ends within that time (an update, a restart), and the next
//! one, which brings its agents back by itself, must leave the agent stopped. A real `agora node run` in a scratch home and the fake
//! adapter (`agora-fake-agent --adapter`), never a real agent: a node in the test's own process would wait for the command, the program
//! waits at most 3 s.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use agora_node::control::Client;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

fn alive(pid: u32) -> bool {
    agora_platform::process_start_time(pid).is_some()
}

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// A home with one agent kind, `k`, hosted by the fake adapter.
struct Rig {
    root: PathBuf,
    folder: PathBuf,
}

impl Rig {
    /// `held`: the role lock names this process, whose child the node is, so the node uses a holder (as under `agora supervise node`).
    fn new(tag: &str, held: bool) -> Rig {
        let root = std::env::temp_dir().join(format!("agora-sor-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let folder = root.join("work");
        for dir in [&root.join("manifests"), &root.join("data"), &folder] {
            std::fs::create_dir_all(dir).unwrap();
        }
        fake_agent_bin::hide_installed_host(&root, &root.join("manifests"));
        let command = serde_json::to_string(&[
            fake_agent_bin::path().as_str(),
            "--adapter",
            "--relay-session",
        ])
        .unwrap();
        std::fs::write(
            root.join("manifests/k.toml"),
            format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n"),
        )
        .unwrap();
        agora_platform::ensure_private_dir(&root.join("run")).unwrap();
        if held {
            let me = std::process::id();
            let start = agora_platform::process_start_time(me).unwrap();
            std::fs::write(root.join("run/node.lock"), format!("{me} {start} test\n")).unwrap();
        }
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
        // The holder named in its file, ended with its agents (never by name or pattern).
        if let Some(pid) = std::fs::read_to_string(self.root.join("run/hold.pid"))
            .ok()
            .and_then(|t| t.split_whitespace().next()?.parse().ok())
        {
            let _ = agora_platform::terminate_process(pid);
        }
        if std::thread::panicking() {
            eprintln!("the rig's home is kept at {}", self.root.display());
        } else {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

/// `agora node run` on the rig's home, as the service runs it: told to end, it waits at most 3 s for a command and then exits.
struct RealNode(std::process::Child);

impl RealNode {
    fn start(rig: &Rig, resume: &str) -> RealNode {
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(rig.root.join("node.log"))
            .unwrap();
        let _ = std::fs::remove_file(rig.root.join("node.sock"));
        let node = RealNode(
            Command::new(AGORA)
                .args(["node", "run", "--resume", resume])
                .env("AGORA_HOME", &rig.root)
                .current_dir(&rig.root)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(log)
                .spawn()
                .unwrap(),
        );
        wait_for("the node's socket", || {
            Client::connect(&rig.root.join("node.sock")).is_ok()
        });
        node
    }

    fn end(mut self) {
        let told = Command::new("kill")
            .args(["-TERM", &self.0.id().to_string()])
            .status()
            .unwrap();
        assert!(told.success());
        self.0.wait().unwrap();
    }
}

impl Drop for RealNode {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The agent's entry in the ledger file.
fn ledger_entry(rig: &Rig, id: &str) -> agora_node::ledger::Entry {
    agora_node::ledger::read_entries(&rig.root.join("data"))
        .unwrap_or_default()
        .into_iter()
        .find(|e| e.agent_id == id)
        .unwrap_or_default()
}

fn state_through(c: &mut Client, id: &str) -> v1::AgentState {
    match c
        .call(Cmd::AgentList(v1::AgentList::default()))
        .unwrap()
        .unwrap()
        .result
    {
        Some(Ok_::AgentList(l)) => l
            .agents
            .iter()
            .find(|a| a.agent_id == id)
            .map_or(v1::AgentState::Unspecified, |a| a.state()),
        other => panic!("{other:?}"),
    }
}

/// Ends the agent a failed test leaves behind.
struct EndsAgent(u32);

impl Drop for EndsAgent {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = agora_platform::terminate_process(self.0);
        }
    }
}

/// t-14149: a stop takes up to 6 s when the agent does not answer. The node ends within that time (an update, a restart), and the next
/// one, which brings its agents back by itself, must leave the agent stopped. With `renamed` its program runs under another name than
/// the recorded one by then: the holder ends its own child all the same, a node without one leaves it running and listed (ADR-0060).
fn a_stop_cut_short(tag: &str, held: bool, renamed: bool) {
    let rig = Rig::new(tag, held);
    let node = RealNode::start(&rig, "ask");
    let mut c = Client::connect(&rig.root.join("node.sock")).unwrap();
    let id = rig.launch(&mut c);
    wait_for("the agent's process and session on disk", || {
        let e = ledger_entry(&rig, &id);
        e.pid != 0 && !e.session_id.is_empty() && (e.holder_pid != 0) == held
    });
    let pid = ledger_entry(&rig, &id).pid;
    let _agent = EndsAgent(pid);
    wait_for("the agent to be idle", || {
        state_through(&mut c, &id) == v1::AgentState::Idle
    });
    // A turn that does not end, and an adapter that then answers no stop in time.
    c.call(Cmd::AgentPrompt(v1::AgentPrompt {
        agent_id: id.clone(),
        text: "hold:BUSY".into(),
        ..Default::default()
    }))
    .unwrap()
    .unwrap();
    wait_for("the turn to be under way", || {
        state_through(&mut c, &id) == v1::AgentState::Working
    });
    let asked = std::thread::spawn({
        let agent_id = id.clone();
        // The node exits before it answers.
        move || {
            c.call(Cmd::AgentStop(v1::AgentStop {
                agent_id,
                ..Default::default()
            }))
        }
    });
    std::thread::sleep(Duration::from_millis(700));
    node.end();
    let answer = asked.join().unwrap();
    assert!(
        !matches!(answer, Ok(Ok(_))),
        "the stop was done before the node ended: this shows nothing"
    );

    if renamed {
        let file = rig.root.join("data/sessions/ledger.json");
        let mut all: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        all["entries"][0]["process_name"] = "another-name".into();
        std::fs::write(&file, serde_json::to_vec(&all).unwrap()).unwrap();
        assert_eq!(ledger_entry(&rig, &id).process_name, "another-name");
    }
    let node = RealNode::start(&rig, "auto");
    if renamed && !held {
        std::thread::sleep(Duration::from_secs(3));
        let e = ledger_entry(&rig, &id);
        assert!(alive(pid), "a process under another name was ended");
        assert!(e.interrupted() && e.stop_asked && e.pid == pid, "{e:?}");
        node.end();
        agora_platform::terminate_process(pid).unwrap();
        return;
    }
    wait_for("the ledger to say it was stopped", || {
        ledger_entry(&rig, &id).ended
    });
    wait_for("its process to end", || !alive(pid));
    // Longer than the start's first round of bringing agents back.
    std::thread::sleep(Duration::from_secs(3));
    let e = ledger_entry(&rig, &id);
    assert_eq!((e.ended, e.end.as_str(), e.pid), (true, "request", 0));
    // t-14149: listed as any stopped agent is, not as the turn it was in ("working stopped").
    let mut c = Client::connect(&rig.root.join("node.sock")).unwrap();
    assert_eq!(state_through(&mut c, &id), v1::AgentState::Done);
    node.end();
}

#[test]
fn an_agent_whose_stop_a_restart_cut_short_is_stopped_by_the_next_node() {
    if agora_platform::HOLDER_BUILT {
        a_stop_cut_short("stopcut", true, false);
    }
}

#[test]
fn an_agent_whose_stop_a_restart_cut_short_is_not_brought_back() {
    a_stop_cut_short("stopauto", false, false);
}

#[test]
fn a_held_agent_that_changed_its_name_is_stopped_by_the_next_node_too() {
    if agora_platform::HOLDER_BUILT {
        a_stop_cut_short("stopname", true, true);
    }
}

#[test]
fn an_unheld_process_under_another_name_is_not_ended_for_a_stop_cut_short() {
    a_stop_cut_short("stopleft", false, true);
}
