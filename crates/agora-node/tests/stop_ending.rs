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
        manifests_dir: manifests,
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
