//! ADR-0169 Amendment K (t-15843): a card a shared project's flow gave to one machine's agent, handed on by that agent to an agent of the
//! same slot on another machine, gets its check on that other machine, over real links. A real hub and two real nodes, `one` and `two`,
//! both with `flow = give_and_check` and the project checked out, each with an `agora-fake-agent` the owner names a developer.
//!
//! - The hub gives the card to one of the two developers.
//! - That developer hands it on (`handoff`) to the other, on the other machine; the hub's board moves the card.
//! - The other developer reports it through its own node. The hub asks that node for the flow's check, and it runs there and passes.
//!   Before Amendment K that node had no record of the card (the flow never gave it the card): it refused the check (`checkout`) and
//!   the run paused.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "support/flow_stand.rs"]
mod flow_stand;

use agora_hub::server;
use agora_protocol::v1::{self, command_request::Command as Cmd};
use flow_stand::*;

/// The flow checks for a branch in the reporter's checkout and takes the next card either way.
const FLOW: &str = "format = 1\nname = \"handed\"\nslots = [\"developer\"]\n\n\
    [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n\
    [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"hold\"\n\n\
    [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"tests\"\n\n\
    [[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = [\"git\", \"rev-parse\", \"--verify\", \"refs/heads/flow-check-ready\"]\ntimeout_s = 60\nnext = \"passed\"\n\n\
    [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"take\"\nif_false = \"take\"\n";

#[test]
fn a_card_handed_on_to_another_machines_agent_gets_its_check_there() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("handed-on");
    std::fs::create_dir_all(&home).unwrap();
    let ground = Ground::new(&home);
    let (project, ca_pem, addr) = (ground.project.as_str(), ground.ca.0.clone(), ground.addr);
    let served = serve(&home.join("hub.db"), &ground.ca, addr);
    ground.register_owner(&served);
    let _holders = Holders(vec![home.join("one"), home.join("two")]);
    let one = ground.machine(&served, "one", "flow = give_and_check\n");
    let two = ground.machine(&served, "two", "flow = give_and_check\n");
    let keys = [format!("one/{}", one.agent), format!("two/{}", two.agent)];
    // The check passes in either checkout.
    for name in ["one", "two"] {
        git(
            &home.join(name).join("proj"),
            &["branch", "flow-check-ready"],
        );
    }

    let mut seen = Vec::new();
    wait("both agents with their runs, and both checkouts", || {
        let s = served.snapshot();
        seen = s
            .agents
            .iter()
            .filter(|a| {
                keys.contains(&a.agent_id) && a.first_run_id.len() == 16 && a.run_id.len() == 16
            })
            .cloned()
            .collect();
        seen.len() == 2
            && s.checkouts
                .iter()
                .filter(|c| c.project_id == project)
                .count()
                == 2
    });
    let socket = |m: &Machine| {
        m.node
            .mesh
            .socket_path(&agora_core::AgentId::new(m.agent.clone()))
    };
    let mut tools = [Tools::open(&socket(&one)), Tools::open(&socket(&two))];
    let made = tools[0].call(
        "task_create",
        serde_json::json!({ "title": "Handed", "detail": "" }),
    );
    assert_ne!(made["isError"], true, "{made}");
    wait("the card on the shared board", || {
        served
            .card("Handed")
            .is_some_and(|c| c.local_board_node_id.is_empty())
    });
    let card = served.card("Handed").unwrap().task_id;
    ok(&served.command(addr, &ca_pem, to_do(project, card.clone())));

    // The owner names both agents developers and enables the flow, signed by the owner's device.
    let mut version = 0;
    for a in &seen {
        let (node, agent) = a.agent_id.split_once('/').unwrap();
        let set = served.command(
            addr,
            &ca_pem,
            Cmd::TeamRoleSet(v1::TeamRoleSet {
                project_id: project.into(),
                expected_team_version: version,
                agent: Some(v1::TeamAgentIdentity {
                    node_id: node.into(),
                    agent_id: agent.into(),
                    first_run_id: a.first_run_id.clone(),
                }),
                expected_run_id: a.run_id.clone(),
                change: Some(v1::team_role_set::Change::Role(
                    v1::TeamRole::Developer as i32,
                )),
            }),
        );
        let v1::command_ok::Result::Team(team) = ok(&set) else {
            panic!("not a team: {set:?}");
        };
        version = team.team_version;
    }
    let now = server::now_ms();
    let flow = FLOW.as_bytes().to_vec();
    let mut statement = v1::FlowStatement {
        project_id: project.into(),
        name: "handed".into(),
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
    statement.signature = ground
        .owner
        .sign(&agora_protocol::flow::message_of(&statement));
    let enabled = served.command(
        addr,
        &ca_pem,
        Cmd::FlowEnable(v1::FlowEnable {
            statement: Some(statement),
            expected_team_version: version,
        }),
    );
    assert!(matches!(ok(&enabled), v1::command_ok::Result::Flow(_)));

    // 1. The flow gives the card to one of the two developers.
    let mut given = None;
    wait("the card given to a developer", || {
        given = served
            .card("Handed")
            .and_then(|t| keys.iter().position(|k| *k == t.claimed_by_agent_id));
        given.is_some()
    });
    let from = given.unwrap();
    let to = 1 - from;
    wait("the give in the card's history", || {
        served
            .flow_steps(&card)
            .iter()
            .any(|s| s.starts_with("give · given"))
    });

    // 2. That developer hands it on to the other machine's developer; the hub's board moves the card.
    let handed = tools[from].call(
        "handoff",
        serde_json::json!({"to": keys[to], "task_id": card, "summary": "yours now", "refs": []}),
    );
    assert_ne!(handed["isError"], true, "{handed}");
    wait("the card held by the other machine's developer", || {
        served
            .card("Handed")
            .is_some_and(|t| t.claimed_by_agent_id == keys[to])
    });

    // 3. The other developer reports it through its own node: the check runs on that machine and passes.
    let done = tools[to].call(
        "task_complete",
        serde_json::json!({"task_id": card, "summary": "done"}),
    );
    assert_ne!(done["isError"], true, "{done}");
    wait_or(
        "the check run on the other machine and passed",
        || {
            served
                .flow_steps(&card)
                .iter()
                .any(|s| s.starts_with("tests · passed"))
        },
        || format!("{:?}", served.flow_steps(&card)),
    );
}
