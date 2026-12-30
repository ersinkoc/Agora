//! ADR-0169 Amendment H (t-17356): end-to-end test over real links proving that a one-card
//! `FlowStop` on a shared project reaches a machine agreeing `flow.stop_task.v1`, withdraws the
//! untyped prompt before it is ever typed, keeps the flow enabled, returns the card once with
//! `FlowStopped`, lets the flow move on to its next card, and leaves an already-typed card with
//! its agent.
//!
//! Kept in its own test binary so `AGORA_TEST_FLOW_GIVE_PAUSE` cannot race with `shared_flow.rs`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "support/flow_stand.rs"]
mod flow_stand;

use std::path::PathBuf;
use std::time::Duration;

use agora_hub::server;
use agora_protocol::v1::{self, command_request::Command as Cmd};
use flow_stand::*;

const FLOW: &str = "format = 1\nname = \"triage\"\nslots = [\"developer\"]\n\n\
    [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n\
    [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"hold\"\n\n\
    [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n";

/// Serializes both tests inside this binary because `AGORA_TEST_FLOW_GIVE_PAUSE` is process-wide.
static PAUSE_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct ClearPauseEnv;

impl Drop for ClearPauseEnv {
    fn drop(&mut self) {
        std::env::remove_var("AGORA_TEST_FLOW_GIVE_PAUSE");
    }
}

fn hub_caps() -> Vec<&'static str> {
    let mut caps = FLOW_CAPABILITIES.to_vec();
    caps.push(agora_protocol::handshake::FLOW_STOP_TASK_V1);
    caps.push(agora_protocol::handshake::BOARD_HISTORY_V1);
    // An agent's own give-back reaches a shared board only over a link that agreed it.
    caps.push(agora_protocol::handshake::BOARD_EDIT_V1);
    caps
}

#[test]
fn a_one_card_stop_withdraws_the_untyped_prompt_and_gives_the_next_card() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let _serial = PAUSE_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = tmp("home");
    std::fs::create_dir_all(&home).unwrap();
    let pause = home.join("pause");
    std::env::set_var("AGORA_TEST_FLOW_GIVE_PAUSE", &pause);
    let _clear_pause = ClearPauseEnv;
    let mut hit = pause.clone().into_os_string();
    hit.push(".hit");
    let hit = PathBuf::from(hit);
    let hits = || std::fs::read_to_string(&hit).unwrap_or_default();

    let ground = Ground::new(&home);
    let (project, ca_pem, addr) = (ground.project.as_str(), ground.ca.0.clone(), ground.addr);
    let ca_pair = ground.ca.clone();
    let db = home.join("hub.db");
    let caps = hub_caps();
    let served = serve_with(&db, &ca_pair, addr, &caps);
    ground.register_owner(&served);
    let owner = &ground.owner;
    let _holders = Holders(vec![home.join("alpha"), home.join("beta")]);
    let _alpha = ground.machine(&served, "alpha", "");
    let beta = ground.machine(&served, "beta", "flow = give\n");
    let b_key = format!("beta/{}", beta.agent);

    let mut seen = Vec::new();
    wait("beta agent with its run and both checkouts", || {
        let s = served.snapshot();
        seen = s
            .agents
            .iter()
            .filter(|a| a.agent_id == b_key && a.first_run_id.len() == 16 && a.run_id.len() == 16)
            .cloned()
            .collect();
        seen.len() == 1
            && s.checkouts
                .iter()
                .filter(|c| c.project_id == project)
                .count()
                == 2
    });
    let mut tools = Tools::open(
        &beta
            .node
            .mesh
            .socket_path(&agora_core::AgentId::new(beta.agent.clone())),
    );
    for title in ["First", "Second"] {
        let made = tools.call("task_create", serde_json::json!({ "title": title }));
        assert_ne!(made["isError"], true, "{made}");
    }
    wait("the cards on the shared board", || {
        ["First", "Second"].iter().all(|t| {
            served
                .card(t)
                .is_some_and(|c| c.local_board_node_id.is_empty())
        })
    });
    let first = served.card("First").unwrap().task_id;
    let second = served.card("Second").unwrap().task_id;
    for id in [&first, &second] {
        ok(&served.command(addr, &ca_pem, to_do(project, id.clone())));
    }

    let (node_id, agent_id) = seen[0].agent_id.split_once('/').unwrap();
    let set = served.command(
        addr,
        &ca_pem,
        Cmd::TeamRoleSet(v1::TeamRoleSet {
            project_id: project.into(),
            expected_team_version: 0,
            agent: Some(v1::TeamAgentIdentity {
                node_id: node_id.into(),
                agent_id: agent_id.into(),
                first_run_id: seen[0].first_run_id.clone(),
            }),
            expected_run_id: seen[0].run_id.clone(),
            change: Some(v1::team_role_set::Change::Role(
                v1::TeamRole::Developer as i32,
            )),
        }),
    );
    let v1::command_ok::Result::Team(team) = ok(&set) else {
        panic!("not a team: {set:?}");
    };
    let version = team.team_version;

    // Hold the first card's give between claim and prompt so the prompt waits untyped.
    std::fs::write(&pause, "record 4000\n").unwrap();

    let now = server::now_ms();
    let flow = FLOW.as_bytes().to_vec();
    let mut statement = v1::FlowStatement {
        project_id: project.into(),
        name: "triage".into(),
        flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
            .as_ref()
            .to_vec(),
        flow,
        bindings: vec![v1::FlowRoleBinding {
            slot: "developer".into(),
            to: Some(v1::flow_role_binding::To::Role(
                v1::TeamRole::Developer as i32,
            )),
        }],
        team_version: version + 1,
        issued_at_ms: now,
        expires_at_ms: now + 60 * 60 * 1000,
        nonce: "0123456789abcdef0123456789abcdef".into(),
        signer_device_id: "dev-1".into(),
        ..Default::default()
    };
    statement.signature = owner.sign(&agora_protocol::flow::message_of(&statement));
    let sha = statement.flow_sha256.clone();
    let enabled = served.command(
        addr,
        &ca_pem,
        Cmd::FlowEnable(v1::FlowEnable {
            statement: Some(statement),
            expected_team_version: version,
        }),
    );
    assert!(matches!(ok(&enabled), v1::command_ok::Result::Flow(_)));

    // 1. Untyped prompt waiting on beta: one-card Stop withdraws it, keeps flow, returns card once.
    wait("first card give held on beta", || hits() == "record\n");
    let stopped = served.command(
        addr,
        &ca_pem,
        Cmd::FlowStop(v1::FlowStop {
            project_id: project.into(),
            flow_sha256: sha.clone(),
            task_id: first.clone(),
        }),
    );
    assert!(matches!(ok(&stopped), v1::command_ok::Result::Flow(_)));
    assert!(
        !served.snapshot().flows.is_empty(),
        "one-card Stop must keep the flow enabled"
    );
    let _ = std::fs::remove_file(&pause);
    wait("first card open again", || {
        served
            .card("First")
            .is_some_and(|t| !t.done && t.claimed_by_agent_id.is_empty())
    });
    assert_eq!(
        served.dispatched(&first),
        0,
        "stopped card's prompt must never be typed"
    );
    assert_eq!(
        served.claims(&first),
        std::slice::from_ref(&b_key),
        "first card must have been claimed once"
    );

    // 2. Flow moves on to the second card; once typed, a one-card Stop leaves the claim standing.
    wait("second card given and typed to beta", || {
        served.dispatched(&second) >= 1
            && served
                .card("Second")
                .is_some_and(|t| t.claimed_by_agent_id == b_key)
    });
    let stopped_typed = served.command(
        addr,
        &ca_pem,
        Cmd::FlowStop(v1::FlowStop {
            project_id: project.into(),
            flow_sha256: sha,
            task_id: second.clone(),
        }),
    );
    assert!(matches!(
        ok(&stopped_typed),
        v1::command_ok::Result::Flow(_)
    ));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        served.card("Second").unwrap().claimed_by_agent_id,
        b_key,
        "already-typed card must stay with its agent after one-card Stop"
    );
    assert_eq!(
        served.dispatched(&first),
        0,
        "first card must still never be typed after second card starts"
    );

    // 3. t-17708: a card the flow gave leaves no record on beta once the owner took it back, or its agent gave it back.
    let file = home.join("beta").join("data").join("hub-teams.json");
    let records = |task: &str| {
        let kept: serde_json::Value = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        kept.to_string().contains(&format!("\"{task}\""))
    };
    assert!(!records(&second), "stopped");
    let done = tools.call(
        "task_complete",
        serde_json::json!({"task_id": second, "summary": "done"}),
    );
    assert_ne!(done["isError"], true, "{done}");
    let made = tools.call("task_create", serde_json::json!({ "title": "Third" }));
    assert_ne!(made["isError"], true, "{made}");
    wait("the third card on the shared board", || {
        served.card("Third").is_some()
    });
    let third = served.card("Third").unwrap().task_id;
    for (times, by_owner) in [(1, true), (2, false)] {
        ok(&served.command(addr, &ca_pem, to_do(project, third.clone())));
        wait("the third card given to beta and typed", || {
            served.dispatched(&third) == times
        });
        assert!(records(&third), "its give is recorded");
        if by_owner {
            let read = served.command(
                addr,
                &ca_pem,
                Cmd::TaskRead(v1::TaskRead {
                    project_id: project.into(),
                    task_id: third.clone(),
                }),
            );
            let v1::command_ok::Result::TaskRead(card) = ok(&read) else {
                panic!("not a card: {read:?}");
            };
            ok(&served.command(
                addr,
                &ca_pem,
                Cmd::TaskTakeBack(v1::TaskTakeBack {
                    project_id: project.into(),
                    task_id: third.clone(),
                    claim_revision: card.claim_revision,
                    ..Default::default()
                }),
            ));
        } else {
            let back = tools.call(
                "task_release",
                serde_json::json!({"task_id": third, "reason": "no access"}),
            );
            assert_ne!(back["isError"], true, "{back}");
        }
        wait("no record of the give left on beta", || !records(&third));
    }
}

#[test]
fn a_one_card_stop_withdraws_a_prompt_queued_behind_a_busy_turn() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let _serial = PAUSE_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::env::remove_var("AGORA_TEST_FLOW_GIVE_PAUSE");
    let home = tmp("busy-home");
    std::fs::create_dir_all(&home).unwrap();

    let ground = Ground::new(&home);
    let (project, ca_pem, addr) = (ground.project.as_str(), ground.ca.0.clone(), ground.addr);
    let ca_pair = ground.ca.clone();
    let db = home.join("hub.db");
    let caps = hub_caps();
    let served = serve_with(&db, &ca_pair, addr, &caps);
    ground.register_owner(&served);
    let owner = &ground.owner;
    let _holders = Holders(vec![home.join("alpha"), home.join("beta")]);
    let _alpha = ground.machine(&served, "alpha", "");
    let mut beta = ground.machine_with(
        &served,
        "beta",
        "flow = give\n",
        &[(&ground.origin, REMOTE)],
        &[],
    );
    beta.agent = beta.start_agent_of("chat", "");
    let b_id = agora_core::AgentId::new(beta.agent.clone());
    let b_key = format!("beta/{}", beta.agent);

    let mut seen = Vec::new();
    wait("beta chat agent with its run and both checkouts", || {
        let s = served.snapshot();
        seen = s
            .agents
            .iter()
            .filter(|a| a.agent_id == b_key && a.first_run_id.len() == 16 && a.run_id.len() == 16)
            .cloned()
            .collect();
        seen.len() == 1
            && s.checkouts
                .iter()
                .filter(|c| c.project_id == project)
                .count()
                == 2
    });
    let mut tools = Tools::open(&beta.node.mesh.socket_path(&b_id));
    for title in ["First", "Second"] {
        let made = tools.call("task_create", serde_json::json!({ "title": title }));
        assert_ne!(made["isError"], true, "{made}");
    }
    wait("the cards on the shared board", || {
        ["First", "Second"].iter().all(|t| {
            served
                .card(t)
                .is_some_and(|c| c.local_board_node_id.is_empty())
        })
    });
    let first = served.card("First").unwrap().task_id;
    let second = served.card("Second").unwrap().task_id;
    for id in [&first, &second] {
        ok(&served.command(addr, &ca_pem, to_do(project, id.clone())));
    }

    let (node_id, agent_id) = seen[0].agent_id.split_once('/').unwrap();
    let set = served.command(
        addr,
        &ca_pem,
        Cmd::TeamRoleSet(v1::TeamRoleSet {
            project_id: project.into(),
            expected_team_version: 0,
            agent: Some(v1::TeamAgentIdentity {
                node_id: node_id.into(),
                agent_id: agent_id.into(),
                first_run_id: seen[0].first_run_id.clone(),
            }),
            expected_run_id: seen[0].run_id.clone(),
            change: Some(v1::team_role_set::Change::Role(
                v1::TeamRole::Developer as i32,
            )),
        }),
    );
    let v1::command_ok::Result::Team(team) = ok(&set) else {
        panic!("not a team: {set:?}");
    };
    let version = team.team_version;

    // Start a turn that stays open until `go.txt` appears, so the flow's give waits in the queue.
    let prompt_ok = agora_node::control::Client::connect(&beta.again.cfg.socket)
        .unwrap()
        .call(Cmd::AgentPrompt(v1::AgentPrompt {
            agent_id: beta.agent.clone(),
            text: "hold:busy".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    assert!(matches!(
        prompt_ok.result,
        Some(v1::command_ok::Result::AgentPrompt(r)) if !r.queued
    ));
    wait("chat agent working in its turn", || {
        beta.node
            .chat
            .snapshot(&b_id)
            .iter()
            .any(|e| e.role == v1::ChatRole::Agent as i32 && e.text.contains("busy"))
    });

    let now = server::now_ms();
    let flow = FLOW.as_bytes().to_vec();
    let mut statement = v1::FlowStatement {
        project_id: project.into(),
        name: "triage".into(),
        flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
            .as_ref()
            .to_vec(),
        flow,
        bindings: vec![v1::FlowRoleBinding {
            slot: "developer".into(),
            to: Some(v1::flow_role_binding::To::Role(
                v1::TeamRole::Developer as i32,
            )),
        }],
        team_version: version + 1,
        issued_at_ms: now,
        expires_at_ms: now + 60 * 60 * 1000,
        nonce: "0123456789abcdef0123456789abcdef".into(),
        signer_device_id: "dev-1".into(),
        ..Default::default()
    };
    statement.signature = owner.sign(&agora_protocol::flow::message_of(&statement));
    let sha = statement.flow_sha256.clone();
    let enabled = served.command(
        addr,
        &ca_pem,
        Cmd::FlowEnable(v1::FlowEnable {
            statement: Some(statement),
            expected_team_version: version,
        }),
    );
    assert!(matches!(ok(&enabled), v1::command_ok::Result::Flow(_)));

    // Wait until First is claimed by the busy agent and its prompt is queued behind the turn.
    wait("first card claimed by busy chat agent", || {
        served
            .card("First")
            .is_some_and(|t| t.claimed_by_agent_id == b_key)
            && !beta.node.mesh.dispatches().is_empty()
    });
    assert!(
        !beta
            .node
            .chat
            .snapshot(&b_id)
            .iter()
            .any(|e| e.role == v1::ChatRole::Agent as i32 && e.text.contains("First")),
        "queued prompt for First must not have been delivered while turn runs"
    );

    // Stop that one card while it waits behind the busy turn.
    let stopped = served.command(
        addr,
        &ca_pem,
        Cmd::FlowStop(v1::FlowStop {
            project_id: project.into(),
            flow_sha256: sha,
            task_id: first.clone(),
        }),
    );
    assert!(matches!(ok(&stopped), v1::command_ok::Result::Flow(_)));
    assert!(
        !served.snapshot().flows.is_empty(),
        "one-card Stop must keep the flow enabled"
    );
    wait("first card returned open after one-card Stop", || {
        served
            .card("First")
            .is_some_and(|t| !t.done && t.claimed_by_agent_id.is_empty())
    });

    // End the busy turn: First's prompt must never be typed, and the flow moves on to Second.
    std::fs::write(home.join("beta").join("proj").join("go.txt"), "go").unwrap();
    wait("second card claimed and delivered after turn ends", || {
        served
            .card("Second")
            .is_some_and(|t| t.claimed_by_agent_id == b_key)
            && beta
                .node
                .chat
                .snapshot(&b_id)
                .iter()
                .any(|e| e.role == v1::ChatRole::Agent as i32 && e.text.contains(&second))
    });
    assert!(
        !beta
            .node
            .chat
            .snapshot(&b_id)
            .iter()
            .any(|e| e.role == v1::ChatRole::Agent as i32
                && (e.text.contains(&first) || e.text.contains("First"))),
        "stopped card First must never be typed when the busy turn ends"
    );
}
