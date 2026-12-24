//! t-6088: an adapter agent's stop ends it with the supervisor's lock let go (`Supervisor::stop_detached`, `Ending`). Through a real
//! node and its control socket, with `agora-fake-agent --adapter --slow-stop` (its session stop answers 2 s late):
//! - while the old process is still ending, a Resume of the same agent is refused (by the control layer, and by the supervisor's own
//!   guard, `StillRunning`): no second process on the same session until the first is gone;
//! - the session ledger (ADR-0060) keeps the agent running until its process is collected, so a node that died mid-ending would find
//!   it interrupted and end it at its next start; once the stop answers, the agent is recorded ended and its process is gone.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use agora_node::{
    control::Client,
    daemon::{Node, NodeConfig},
    supervisor::NodeLimits,
};
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
use std::time::{Duration, Instant};

fn supported() -> bool {
    agora_platform::LOCAL_SOCKETS_SUPPORTED
}

#[test]
fn a_stopping_adapter_is_not_resumed_and_stays_running_in_the_ledger_until_its_process_is_gone() {
    if !supported() {
        return;
    }
    let home = std::env::temp_dir().join(format!("agora-stopend-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let project = home.join("work");
    let manifests = home.join("manifests");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&manifests).unwrap();
    let command = serde_json::to_string(&[
        fake_agent_bin::path(),
        "--adapter".into(),
        "--slow-stop".into(),
    ])
    .unwrap();
    std::fs::write(
        manifests.join("probe.toml"),
        format!(
            "kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n"
        ),
    )
    .unwrap();
    let node = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "stop-ending".into(),
        socket: home.join("node.sock"),
        data_dir: home.join("data"),
        worktree_root: home.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: Vec::new(),
        limits: NodeLimits::default(),
    })
    .unwrap();
    let socket = node.socket().unwrap().to_path_buf();
    let mut client = Client::connect(&socket).unwrap();
    let Some(Ok_::DirectoryInfo(info)) = client
        .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: project.to_string_lossy().into_owned(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    else {
        panic!("the scratch directory should be usable");
    };
    let Some(Ok_::AgentLaunch(started)) = client
        .call(Cmd::AgentLaunch(v1::AgentLaunch {
            path: info.path,
            project_id: info.project_id,
            kind: "probe".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    else {
        panic!("the fake adapter should start");
    };
    let id = started.agent_id;
    let pid = node
        .supervisor
        .lock()
        .unwrap()
        .agent_pids()
        .into_iter()
        .find(|(a, _)| a.as_str() == id)
        .map(|(_, pid)| pid)
        .expect("the adapter's process");
    let end = Instant::now() + Duration::from_secs(10);
    while node.ledger.get(&id).is_none_or(|e| e.ended) {
        assert!(Instant::now() < end, "the ledger never recorded the agent");
        std::thread::sleep(Duration::from_millis(20));
    }

    // The stop, on its own connection: it answers once the adapter's 2 s session stop and its end are done.
    let stopper = {
        let (socket, id) = (socket.clone(), id.clone());
        std::thread::spawn(move || {
            let mut c = Client::connect(&socket).unwrap();
            let at = Instant::now();
            let r = c
                .call(Cmd::AgentStop(v1::AgentStop {
                    agent_id: id,
                    stop_helpers: false,
                }))
                .unwrap();
            (r, at.elapsed())
        })
    };
    // Mid-ending: the supervisor says it stopped, but its old process still runs.
    let end = Instant::now() + Duration::from_secs(5);
    while !node
        .supervisor
        .lock()
        .unwrap()
        .still_ending(&agora_core::AgentId::new(&id))
    {
        assert!(Instant::now() < end, "the stop never began");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(agora_platform::process_exists(pid));
    // (2) The ledger still has it running: a node that died now would end it at its next start.
    assert!(
        node.ledger.get(&id).is_some_and(|e| !e.ended),
        "the ledger let the agent go before its process was collected"
    );
    // (1) A Resume of the same agent meanwhile is refused: no second process on its session.
    let resumed = client
        .call(Cmd::AgentResume(v1::AgentResume {
            agent_id: id.clone(),
            new_session: false,
            authorization: None,
        }))
        .unwrap();
    let Err(e) = resumed else {
        panic!("a resume during the ending was not refused: {resumed:?}");
    };
    // The control layer refuses it first (the agent is still listed, stopped); the supervisor's own guard is the line below it.
    assert!(
        ["agent.not_interrupted", "agent.still_running"].contains(&e.code.as_str()),
        "{e:?}"
    );
    let direct = node
        .supervisor
        .lock()
        .unwrap()
        .resume(&agora_core::AgentId::new(&id), Instant::now());
    assert!(
        matches!(
            direct,
            Err(agora_node::supervisor::SupervisorError::StillRunning(_))
        ),
        "{direct:?}"
    );
    assert!(
        node.supervisor
            .lock()
            .unwrap()
            .agent_pids()
            .iter()
            .all(|(a, _)| a.as_str() != id),
        "a second process was started for the agent"
    );

    let (stopped, took) = stopper.join().unwrap();
    assert!(stopped.is_ok(), "{stopped:?}");
    assert!(
        took >= Duration::from_millis(1500),
        "the stop took {took:?}"
    );
    // Once the stop answered: the process is gone and the ledger has the agent ended.
    assert!(!agora_platform::process_exists(pid));
    let end = Instant::now() + Duration::from_secs(5);
    while node.ledger.get(&id).is_some_and(|e| !e.ended) {
        assert!(Instant::now() < end, "the ledger never recorded the stop");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!node
        .supervisor
        .lock()
        .unwrap()
        .still_ending(&agora_core::AgentId::new(&id)));
    drop(client);
    drop(node);
    let _ = std::fs::remove_dir_all(&home);
}

/// t-6088 B3: a resume starts its adapter (a 2 s handshake here, `--slow-start`) without the supervisor's lock. A stop that comes
/// meanwhile, through the node's control socket, waits for the resume's put-back and then stops the agent as any running one: it
/// answers once the resumed process is collected, the session ledger records the agent ended only then, and that process is gone.
#[test]
fn a_stop_during_a_resume_waits_for_it_and_the_ledger_ends_the_agent_after_its_process() {
    if !supported() {
        return;
    }
    let home = std::env::temp_dir().join(format!("agora-stopresume-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let project = home.join("work");
    let manifests = home.join("manifests");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&manifests).unwrap();
    let pid_file = home.join("adapter.pid");
    let command = serde_json::to_string(&[
        fake_agent_bin::path(),
        "--adapter".into(),
        "--slow-start".into(),
        format!("--pid-file={}", pid_file.display()),
    ])
    .unwrap();
    std::fs::write(
        manifests.join("probe.toml"),
        format!(
            "kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n"
        ),
    )
    .unwrap();
    let config = NodeConfig {
        resume_all: false,
        node_id: "stop-resume".into(),
        socket: home.join("node.sock"),
        data_dir: home.join("data"),
        worktree_root: home.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: Vec::new(),
        limits: NodeLimits::default(),
    };
    let id = {
        let node = Node::start(&config).unwrap();
        let mut client = Client::connect(node.socket().unwrap()).unwrap();
        let Some(Ok_::DirectoryInfo(info)) = client
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: project.to_string_lossy().into_owned(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        else {
            panic!("the scratch directory should be usable");
        };
        let Some(Ok_::AgentLaunch(started)) = client
            .call(Cmd::AgentLaunch(v1::AgentLaunch {
                path: info.path,
                project_id: info.project_id,
                kind: "probe".into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        else {
            panic!("the fake adapter should start");
        };
        let end = Instant::now() + Duration::from_secs(10);
        while node.ledger.get(&started.agent_id).is_none_or(|e| e.ended) {
            assert!(Instant::now() < end, "the ledger never recorded the agent");
            std::thread::sleep(Duration::from_millis(20));
        }
        // The node stops: its adapter ends with it, and the agent is left interrupted, to resume.
        started.agent_id
    };
    let _ = std::fs::remove_file(&pid_file);
    let node = Node::start(&config).unwrap();
    assert!(node.ledger.get(&id).is_some_and(|e| e.interrupted()));
    let socket = node.socket().unwrap().to_path_buf();
    let resumer = {
        let (socket, id) = (socket.clone(), id.clone());
        std::thread::spawn(move || {
            let mut c = Client::connect(&socket).unwrap();
            let r = c
                .call(Cmd::AgentResume(v1::AgentResume {
                    agent_id: id,
                    new_session: false,
                    authorization: None,
                }))
                .unwrap();
            (r, Instant::now())
        })
    };
    // The resumed adapter runs, and its handshake has begun.
    let end = Instant::now() + Duration::from_secs(20);
    while !pid_file.exists() {
        assert!(Instant::now() < end, "the resumed adapter never started");
        std::thread::sleep(Duration::from_millis(10));
    }
    let pid: u32 = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let agent = agora_core::AgentId::new(&id);
    assert!(node.supervisor.lock().unwrap().still_starting(&agent));
    let mut client = Client::connect(&socket).unwrap();
    let stopped = client
        .call(Cmd::AgentStop(v1::AgentStop {
            agent_id: id.clone(),
            stop_helpers: false,
        }))
        .unwrap();
    let stop_answered = Instant::now();
    assert!(stopped.is_ok(), "{stopped:?}");
    let (resumed, resume_answered) = resumer.join().unwrap();
    assert!(resumed.is_ok(), "the resume: {resumed:?}");
    // The stop waited for the resume, then ended its process.
    assert!(
        stop_answered >= resume_answered - Duration::from_millis(50),
        "the stop answered before the resume was put back"
    );
    assert!(
        !agora_platform::process_exists(pid),
        "the resumed adapter runs on"
    );
    let end = Instant::now() + Duration::from_secs(5);
    while node.ledger.get(&id).is_some_and(|e| !e.ended) {
        assert!(Instant::now() < end, "the ledger never recorded the stop");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!node.supervisor.lock().unwrap().still_starting(&agent));
    drop(client);
    drop(node);
    let _ = std::fs::remove_dir_all(&home);
}

/// t-6088 B3b: an adapter agent whose adapter dies is restarted by the node's supervision loop, its new adapter's handshake (2 s here)
/// run with the supervisor's lock let go: the lock is taken at once meanwhile, and the agent runs again with its new adapter.
#[test]
fn a_crashed_adapter_is_restarted_by_the_nodes_loop_without_holding_the_lock() {
    if !supported() {
        return;
    }
    let home = std::env::temp_dir().join(format!("agora-restartloop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let project = home.join("work");
    let manifests = home.join("manifests");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&manifests).unwrap();
    let pid_file = home.join("adapter.pid");
    let command = serde_json::to_string(&[
        fake_agent_bin::path(),
        "--adapter".into(),
        "--slow-start".into(),
        format!("--pid-file={}", pid_file.display()),
    ])
    .unwrap();
    std::fs::write(
        manifests.join("probe.toml"),
        format!(
            "kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n"
        ),
    )
    .unwrap();
    let node = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "restart-loop".into(),
        socket: home.join("node.sock"),
        data_dir: home.join("data"),
        worktree_root: home.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: Vec::new(),
        limits: NodeLimits::default(),
    })
    .unwrap();
    let mut client = Client::connect(node.socket().unwrap()).unwrap();
    let Some(Ok_::DirectoryInfo(info)) = client
        .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: project.to_string_lossy().into_owned(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    else {
        panic!("the scratch directory should be usable");
    };
    let Some(Ok_::AgentLaunch(started)) = client
        .call(Cmd::AgentLaunch(v1::AgentLaunch {
            path: info.path,
            project_id: info.project_id,
            kind: "probe".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    else {
        panic!("the fake adapter should start");
    };
    let agent = agora_core::AgentId::new(&started.agent_id);
    let first: u32 = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let _ = std::fs::remove_file(&pid_file);
    // Its adapter dies: the node's loop restarts it after the policy's delay.
    agora_platform::terminate_process(first).unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    while !node.supervisor.lock().unwrap().still_starting(&agent) {
        assert!(Instant::now() < end, "the restart never began");
        std::thread::sleep(Duration::from_millis(10));
    }
    // Through the new adapter's handshake: the lock is taken at once.
    let (mut longest, mut looked) = (Duration::ZERO, 0);
    loop {
        let at = Instant::now();
        let s = node.supervisor.lock().unwrap();
        longest = longest.max(at.elapsed());
        let starting = s.still_starting(&agent);
        drop(s);
        if !starting {
            break;
        }
        looked += 1;
        assert!(Instant::now() < end, "the restart never ended");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(looked >= 10, "looked {looked} times during the handshake");
    assert!(
        longest < Duration::from_millis(500),
        "the lock was held {longest:?} during the handshake"
    );
    let second: u32 = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert_ne!(first, second);
    assert!(node
        .supervisor
        .lock()
        .unwrap()
        .list()
        .iter()
        .any(|v| v.id == agent && v.running));
    drop(client);
    drop(node);
    assert!(!agora_platform::process_exists(second));
    let _ = std::fs::remove_dir_all(&home);
}

/// t-6088 B1b: an adapter agent launched in a folder (AgentLaunch) runs its adapter's handshake (2 s here) with the supervisor's lock
/// let go: the lock is taken at once meanwhile, the agent is in no list until it is put in its place, and then it runs.
#[test]
fn an_adapter_launched_in_a_folder_holds_no_lock_through_its_handshake() {
    if !supported() {
        return;
    }
    let home = std::env::temp_dir().join(format!("agora-launchunlocked-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let project = home.join("work");
    let manifests = home.join("manifests");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&manifests).unwrap();
    let command = serde_json::to_string(&[
        fake_agent_bin::path(),
        "--adapter".into(),
        "--slow-start".into(),
    ])
    .unwrap();
    std::fs::write(
        manifests.join("probe.toml"),
        format!(
            "kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n"
        ),
    )
    .unwrap();
    let node = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "launch-unlocked".into(),
        socket: home.join("node.sock"),
        data_dir: home.join("data"),
        worktree_root: home.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: Vec::new(),
        limits: NodeLimits::default(),
    })
    .unwrap();
    let socket = node.socket().unwrap().to_path_buf();
    let mut client = Client::connect(&socket).unwrap();
    let Some(Ok_::DirectoryInfo(info)) = client
        .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: project.to_string_lossy().into_owned(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    else {
        panic!("the scratch directory should be usable");
    };
    let launcher = std::thread::spawn(move || {
        let mut c = Client::connect(&socket).unwrap();
        c.call(Cmd::AgentLaunch(v1::AgentLaunch {
            path: info.path,
            project_id: info.project_id,
            kind: "probe".into(),
            ..Default::default()
        }))
        .unwrap()
    });
    let end = Instant::now() + Duration::from_secs(20);
    let agent = loop {
        if let Some(id) = node.supervisor.lock().unwrap().starting().pop() {
            break id;
        }
        assert!(Instant::now() < end, "the launch never began its handshake");
        std::thread::sleep(Duration::from_millis(5));
    };
    let (mut longest, mut looked) = (Duration::ZERO, 0);
    loop {
        let at = Instant::now();
        let s = node.supervisor.lock().unwrap();
        longest = longest.max(at.elapsed());
        let starting = s.still_starting(&agent);
        if starting {
            assert!(!s.list().iter().any(|v| v.id == agent));
        }
        drop(s);
        if !starting {
            break;
        }
        looked += 1;
        assert!(Instant::now() < end, "the launch never ended");
        std::thread::sleep(Duration::from_millis(20));
    }
    let Some(Ok_::AgentLaunch(started)) = launcher.join().unwrap().unwrap().result else {
        panic!("the fake adapter should start");
    };
    assert_eq!(started.agent_id, agent.as_str());
    assert!(looked >= 10, "looked {looked} times during the handshake");
    assert!(
        longest < Duration::from_millis(500),
        "the lock was held {longest:?} during the handshake"
    );
    assert!(node
        .supervisor
        .lock()
        .unwrap()
        .list()
        .iter()
        .any(|v| v.id == agent && v.running));
    drop(client);
    drop(node);
    let _ = std::fs::remove_dir_all(&home);
}
