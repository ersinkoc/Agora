//! ADR-0155 (t-2125 slice 2b-3c): a project's team end to end. A real node runs an `agora-fake-agent`; an in-process hub that agrees
//! on `team.v1` takes the node's events through its own session. The owner names the agent leader bound to its live run: the node
//! writes the team on its board and states the change, the hub keeps it, and the owner's window snapshot shows the team and the
//! agent's role. The node then restarts on the same folder: it states the team in full, and its sweep unbinds the role of the run
//! that ended (the agent is not resumed), which the hub's snapshot shows at the next version.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_hub::hub::Hub;
use agora_hub::session::{Ingest, NodeSession};
use agora_hub::store::SqliteStore;
use agora_node::control::Client;
use agora_node::daemon::{EventSink, Node, NodeConfig};
use agora_node::uplink::{Replay, Uplink};
use agora_protocol::handshake::Support;
use agora_protocol::v1::{self, command_request::Command as Cmd};

const CAPS: [&str; 2] = ["terminal.raw", agora_protocol::handshake::TEAM_V1];

fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

/// Every event `sink` has, into `hub` through its own session, on a link that agreed on `team.v1`.
fn link(hub: &Hub, sink: &Arc<EventSink>, node: &str) {
    let sup = Support {
        generations: vec![1],
        capabilities: CAPS.iter().map(|c| (*c).to_string()).collect(),
        required: vec![],
    };
    let mut session = NodeSession::new(hub.store(), node, &sup);
    let mut up = Uplink::new(Arc::clone(sink), "test", &CAPS);
    let hello = up.hello().unwrap();
    up.on_welcome(&session.hello(&hello, 0).unwrap()).unwrap();
    let ok = session.resume(&up.resume().unwrap()).unwrap();
    if let Replay::Resync { .. } = up.on_resume_ok(&ok).unwrap() {
        session.snapshot_required(0).unwrap();
    }
    loop {
        let batch = up.next_batch(8).unwrap();
        if batch.is_empty() {
            return;
        }
        for payload in batch {
            match hub.ingest(&mut session, &payload).unwrap() {
                Ingest::Applied { acked, .. }
                | Ingest::Resynced { acked, .. }
                | Ingest::Duplicate { acked } => up.on_ack(acked),
                Ingest::Gap { .. } => panic!("gap"),
            }
        }
    }
}

/// The owner's window snapshot as the hub would send it now.
fn snapshot(hub: &Hub) -> v1::Snapshot {
    let (view, pos) = hub.view();
    agora_hub::server::snapshot_of(&view, pos)
}

/// Links until `ok` holds for the owner's snapshot (the node writes its board events from its own tick).
fn until(hub: &Hub, sink: &Arc<EventSink>, ok: impl Fn(&v1::Snapshot) -> bool) -> v1::Snapshot {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        link(hub, sink, "alpha");
        let s = snapshot(hub);
        if ok(&s) {
            return s;
        }
        assert!(Instant::now() < deadline, "never: {:?}", s.team);
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn a_leader_set_on_the_node_reaches_the_hubs_snapshot_and_a_restart_unbinds_its_ended_run() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("agora-team-loop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    fake_agent_bin::hide_installed_host(&dir, &manifests);
    // The probe writes `probe-<pid>.json` once its program runs, so the test can tell a start that ran from one that failed at once.
    let launch = serde_json::to_string(&vec![
        fake_agent_bin::path_buf().to_string_lossy().into_owned(),
        "--probe-directory".into(),
        dir.join("probe-{pid}.json").to_string_lossy().into_owned(),
    ])
    .unwrap();
    std::fs::write(
        manifests.join("probe.toml"),
        format!("kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n"),
    )
    .unwrap();
    let cfg = NodeConfig {
        resume_all: false,
        node_id: "alpha".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: manifests,
        projects: vec![repo],
        limits: Default::default(),
    };
    let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
    let node = Node::start(&cfg).unwrap();
    let mut local = Client::connect(&cfg.socket).unwrap();
    let ok = local
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "probe".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(started)) = ok.result else {
        panic!("not started");
    };
    let key = format!("alpha/{}", started.agent_id);
    // t-3167: the role is bound to the run the node runs the agent under when the set arrives, so the agent must keep running. The
    // probe used to be the fake agent with no arguments, which prints its usage and exits at once: the supervisor started it again
    // and again under new runs, and the set passed only when it beat the supervisor's look at the ended run (3 of 42 runs failed on
    // gmktec). A start through `systemd-run --user --scope` can also fail at once on a busy machine. So wait until the program runs
    // (its probe file names a live process), and until the owner's snapshot shows the run the supervisor runs it under now.
    let deadline = Instant::now() + Duration::from_secs(60);
    while !std::fs::read_dir(&dir).unwrap().flatten().any(|e| {
        e.file_name()
            .to_str()
            .and_then(|n| {
                n.strip_prefix("probe-")?
                    .strip_suffix(".json")?
                    .parse()
                    .ok()
            })
            .is_some_and(agora_platform::process_exists)
    }) {
        assert!(Instant::now() < deadline, "the probe never ran");
        std::thread::sleep(Duration::from_millis(20));
    }
    let live = || {
        let sup = node.supervisor.lock().unwrap();
        sup.list()
            .into_iter()
            .find(|v| v.id.as_str() == started.agent_id)
            .and_then(|v| v.run_id)
    };
    // The agent as the owner's window sees it: its project, its first run and the run it runs under now.
    let seen = until(&hub, &node.events, |s| {
        s.agents.iter().any(|a| {
            a.agent_id == key
                && a.first_run_id.len() == 16
                && live().is_some_and(|run| a.run_id == run)
        })
    });
    let agent = seen
        .agents
        .iter()
        .find(|a| a.agent_id == key)
        .unwrap()
        .clone();
    let identity = v1::TeamAgentIdentity {
        node_id: "alpha".into(),
        agent_id: started.agent_id.clone(),
        first_run_id: agent.first_run_id.clone(),
    };
    // The owner's role set, as the hub forwards it to the agent's machine.
    let set = local
        .call(Cmd::TeamRoleSet(v1::TeamRoleSet {
            project_id: agent.project_id.clone(),
            expected_team_version: 0,
            agent: Some(identity.clone()),
            expected_run_id: agent.run_id.clone(),
            change: Some(v1::team_role_set::Change::Role(v1::TeamRole::Leader as i32)),
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::Team(team)) = set.result else {
        panic!("not a team: {set:?}");
    };
    assert_eq!(
        (team.team_version, team.local_board_node_id.as_str()),
        (1, "alpha")
    );
    let s = until(&hub, &node.events, |s| {
        s.team.iter().any(|t| t.team_version == 1)
    });
    assert_eq!(s.team.len(), 1);
    assert_eq!(s.team[0].members.len(), 1);
    assert_eq!(s.team[0].members[0].agent, Some(identity.clone()));
    assert_eq!(s.team[0].members[0].bound_run_id, agent.run_id);
    assert_eq!(
        s.agents
            .iter()
            .find(|a| a.agent_id == key)
            .unwrap()
            .team_role(),
        v1::TeamRole::Leader
    );
    drop(local);
    drop(node);

    // The machine starts again: it states the team in full and its sweep unbinds the run that ended with the old node.
    let node = Node::start(&cfg).unwrap();
    let s = until(&hub, &node.events, |s| {
        s.team.iter().any(|t| t.team_version == 2)
    });
    assert_eq!(s.team[0].members.len(), 1);
    assert_eq!(s.team[0].members[0].agent, Some(identity));
    assert!(s.team[0].members[0].bound_run_id.is_empty(), "{:?}", s.team);
    assert_eq!(
        s.team[0].members[0].role(),
        v1::TeamRole::Leader,
        "the role stays, only its run is unbound"
    );
    drop(node);
    let _ = std::fs::remove_dir_all(&dir);
}
