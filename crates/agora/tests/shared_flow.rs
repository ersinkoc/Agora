//! ADR-0169 Amendment A (t-6269 S3d-4c): a shared project's flow, run by the hub, end to end over real links. A real hub (mTLS, its
//! flow loop, a database file it is reopened on) and two real nodes with the project checked out: alpha, whose policy gives no flow
//! work (`flow` off), and beta (`flow = give_and_check`), each with an `agora-fake-agent` the owner names a developer. The owner's
//! device signs the flow, which the hub keeps with the team and relays to the machines.
//!
//! - The hub takes the first card and gives it to beta's developer, never alpha's: beta claims it with the give's reference.
//! - The developer reports it; the hub asks beta to run the flow's check there, and the passed check moves the run on.
//! - Beta's node starts again while its developer works on (its terminal is with the holder), and the next check of that same run still
//!   runs there (ADR-0169 Amendment E): the node reads the run's confinement level from its session ledger.
//! - The hub restarts while its give of the next card is on its way: beta's claim with the reference the restart lost is refused,
//!   the hub gives the card again, and that give is claimed and recorded (the card is claimed once, and its check runs on beta).
//! - Beta's disk does not take the record of the third card's give for a while: nothing is claimed, and once it does the hub's next give
//!   of the card is claimed, once.
//! - The owner stops the flow between a give's claim and its prompt: beta refuses the give, nothing is typed and the card is open again;
//!   the developer takes it by itself, and no check follows its report.
//!
//! The node's debug-only seam `AGORA_TEST_FLOW_GIVE_PAUSE` (`agora_node::control::hub_flow_give`) holds a give at those two points.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "support/flow_stand.rs"]
mod flow_stand;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use agora_hub::server;
use agora_node::control::Client;
use agora_protocol::v1::{self, command_request::Command as Cmd};
use flow_stand::*;

/// The flow checks for a branch in the developer's checkout, goes back to give once on failure, and takes the next card on success.
const FLOW: &str = "format = 1\nname = \"triage\"\nslots = [\"developer\"]\n\n\
    [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n\
    [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"hold\"\n\n\
    [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"tests\"\n\n\
    [[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = [\"git\", \"rev-parse\", \"--verify\", \"refs/heads/flow-check-ready\"]\ntimeout_s = 60\nnext = \"passed\"\n\n\
    [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"take\"\nif_false = { to = \"give\", max = 1, note = \"Retry the same card.\", tail = true }\n";

#[test]
fn a_shared_projects_flow_gives_checks_restarts_and_stops_over_real_links() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("home");
    std::fs::create_dir_all(&home).unwrap();
    // The seam's file, set before any machine starts (this is the file's only test, so nothing else reads the environment).
    let pause = home.join("pause");
    std::env::set_var("AGORA_TEST_FLOW_GIVE_PAUSE", &pause);
    let hold = |lines: &str| std::fs::write(&pause, lines).unwrap();
    let mut hit = pause.clone().into_os_string();
    hit.push(".hit");
    let hit = PathBuf::from(hit);
    let hits = || std::fs::read_to_string(&hit).unwrap_or_default();

    let ground = Ground::new(&home);
    let (project, ca_pem, addr) = (ground.project.as_str(), ground.ca.0.clone(), ground.addr);
    let ca_pair = ground.ca.clone();
    let db = home.join("hub.db");
    // The node flushes pending releases on a link with board history, including on the first link after a restart.
    let mut capabilities = FLOW_CAPABILITIES.to_vec();
    capabilities.extend([
        agora_protocol::handshake::BOARD_HISTORY_V1,
        agora_protocol::handshake::TASK_NOT_DELIVERED_V1,
    ]);
    let mut served = serve_with(&db, &ca_pair, addr, &capabilities);
    ground.register_owner(&served);
    let machine = |name: &str, policy: &str| ground.machine(&served, name, policy);
    let owner = &ground.owner;
    let holders = Holders(vec![home.join("alpha"), home.join("beta")]);
    let alpha = machine("alpha", "");
    let mut beta = machine("beta", "flow = give_and_check\n");
    let key = |m: &Machine, name: &str| format!("{name}/{}", m.agent);
    let (a_key, b_key) = (key(&alpha, "alpha"), key(&beta, "beta"));

    // Both agents and both checkouts are on the hub: the project is shared, and its board is the hub's.
    let mut seen = Vec::new();
    wait("both agents with their runs, and both checkouts", || {
        let s = served.snapshot();
        seen = s
            .agents
            .iter()
            .filter(|a| {
                (a.agent_id == a_key || a.agent_id == b_key)
                    && a.first_run_id.len() == 16
                    && a.run_id.len() == 16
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
    for a in &seen {
        assert_eq!(a.project_id, project);
    }
    let mut tools = Tools::open(
        &beta
            .node
            .mesh
            .socket_path(&agora_core::AgentId::new(beta.agent.clone())),
    );
    for title in ["First", "Second", "Third"] {
        // The first card's prompt is longer than a terminal's input buffer (1 KiB on macOS, about 20 KB on Linux).
        let detail = if title == "First" {
            "word ".repeat(3000)
        } else {
            String::new()
        };
        let made = tools.call(
            "task_create",
            serde_json::json!({ "title": title, "detail": detail }),
        );
        assert_ne!(made["isError"], true, "{made}");
    }
    let id_of = |title: &str| served.card(title).map(|t| t.task_id);
    wait("the cards on the shared board", || {
        ["First", "Second", "Third"].iter().all(|t| {
            served
                .card(t)
                .is_some_and(|c| c.local_board_node_id.is_empty())
        })
    });
    let (first, second, third) = (
        id_of("First").unwrap(),
        id_of("Second").unwrap(),
        id_of("Third").unwrap(),
    );
    for id in [&first, &second, &third] {
        ok(&served.command(addr, &ca_pem, to_do(project, id.clone())));
    }

    // The owner names both agents developers, and enables the flow, signed by the owner's device.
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
    // t-17357: keep the terminal in its settling interval until beta restarts. The first dispatch takes the real hold slot,
    // with its claim and receipt on disk, but cannot type. A fresh node has no such interval.
    if agora_platform::HOLDER_BUILT {
        let d = beta.node.mesh.dispatches();
        let id = agora_core::AgentId::new(beta.agent.clone());
        let later = Instant::now() + Duration::from_secs(120);
        let token = d.reserve(&id, later).unwrap();
        assert!(matches!(
            d.decide(&id, token, agora_core::AgentState::Idle, false, later),
            Some(agora_node::task_dispatch::Slot::PasteNow)
        ));
    }
    let enabled = served.command(
        addr,
        &ca_pem,
        Cmd::FlowEnable(v1::FlowEnable {
            statement: Some(statement),
            expected_team_version: version,
        }),
    );
    assert!(matches!(ok(&enabled), v1::command_ok::Result::Flow(_)));

    // 1. The first card is given to beta's developer, whose machine claims it with the give's reference.
    wait("the first card given to beta's developer", || {
        served
            .card("First")
            .is_some_and(|t| t.claimed_by_agent_id == b_key)
    });
    assert_eq!(served.claims(&first), std::slice::from_ref(&b_key));
    wait("the give in the first card's history", || {
        served
            .flow_steps(&first)
            .iter()
            .any(|s| s.starts_with("give · given"))
    });

    // Typed with its Enter, it is no longer among the gives that beta's next start would take back.
    let untyped = home.join("beta").join("data").join("untyped-gives.json");
    let waits = |task: &str| {
        std::fs::read_to_string(&untyped).is_ok_and(|s| s.contains(&format!("\"{task}\"")))
    };
    if agora_platform::HOLDER_BUILT {
        wait("beta holds the first prompt", || {
            waits(&first) && served.dispatched(&first) == 1
        });
        drop(tools);
        beta = beta.restart();
        tools = Tools::open(
            &beta
                .node
                .mesh
                .socket_path(&agora_core::AgentId::new(beta.agent.clone())),
        );
        wait(
            "the first card given again after beta lost the prompt",
            || served.dispatched(&first) == 2,
        );
        assert_eq!(served.claims(&first), [b_key.clone(), b_key.clone()]);
        let events = served.events();
        assert!(events.iter().any(|e| matches!(&e.body,
            Some(v1::event::Body::TaskHistoryRecorded(h)) if h.task_id == first
                && h.entry.as_ref().is_some_and(|entry| entry.reason() == v1::DispatchFailureReason::NotDelivered))));
        let queued: Vec<_> = events
            .iter()
            .filter_map(|e| match &e.body {
                Some(v1::event::Body::TaskDispatched(d)) if d.task_id == first => Some(d.queued),
                _ => None,
            })
            .collect();
        assert_eq!(
            queued,
            [true, false],
            "only the second prompt could be typed"
        );
    }
    let first_with_retry = if agora_platform::HOLDER_BUILT { 3 } else { 2 };
    wait("the first prompt typed", || !waits(&first));

    // 2. The first report fails the check. The same card is reopened and given to beta over the normal node-to-hub link. Beta's node
    // ends right after: the prompt is typed whole first, so the card and its record stand after the start.
    let done = tools.call(
        "task_complete",
        serde_json::json!({"task_id": first, "summary": "first attempt"}),
    );
    assert_ne!(done["isError"], true, "{done}");
    // Beta's node starts again; the developer's run goes on in the holder, so the next check is of a run this node did not start.
    if agora_platform::HOLDER_BUILT {
        wait("the retry after the failed check typed in full", || {
            served.dispatched(&first) == first_with_retry && !waits(&first)
        });
        drop(tools);
        beta = beta.restart();
        tools = Tools::open(
            &beta
                .node
                .mesh
                .socket_path(&agora_core::AgentId::new(beta.agent.clone())),
        );
    }
    wait("the failed check gives the first card back to beta", || {
        served.dispatched(&first) == first_with_retry
            && served
                .card("First")
                .is_some_and(|t| !t.done && t.claimed_by_agent_id == b_key)
    });
    assert!(served
        .flow_steps(&first)
        .iter()
        .any(|s| s.starts_with("tests · failed")));
    assert!(served.events().iter().any(|e| matches!(
        &e.body,
        Some(v1::event::Body::TaskHistoryRecorded(h)) if h.task_id == first
            && h.entry.as_ref().is_some_and(|entry| entry.kind() == v1::TaskHistoryKind::Reopened
                && entry.actor_agent_id == "flow:triage")
    )));
    git(
        &home.join("beta").join("proj"),
        &["branch", "flow-check-ready"],
    );

    if agora_platform::HOLDER_BUILT {
        wait(
            "beta back on the shared board, its developer's run the same",
            || {
                let list = tools.call("task_list", serde_json::json!({}));
                let run = |agents: &[v1::AgentSnapshot]| {
                    agents
                        .iter()
                        .find(|a| a.agent_id == b_key)
                        .map(|a| a.run_id.clone())
                };
                list["isError"] != true
                    && list.to_string().contains(first.as_str())
                    && run(&served.snapshot().agents) == run(&seen)
            },
        );
    }

    // The second report passes. The next card's give is held before beta claims it (10 s),
    // and the hub's give of it after the restart (15 s, given at once or after the board's join of at most 5 s), so the claim with
    // the lost reference comes first, after the join.
    hold("claim 10000\nclaim 15000\n");
    // Just after its node started again the board may not be reachable for a moment, and the report is made again then.
    let mut done = serde_json::Value::Null;
    wait("the second report taken", || {
        done = tools.call(
            "task_complete",
            serde_json::json!({"task_id": first, "summary": "done"}),
        );
        done["isError"] != true || !done.to_string().contains("board.unavailable")
    });
    assert_ne!(done["isError"], true, "{done}");
    wait("the check run on beta and passed", || {
        served
            .flow_steps(&first)
            .iter()
            .any(|s| s.starts_with("tests · passed"))
    });

    // 3. The hub restarts while its give of the second card waits on beta.
    wait("the second card's give on beta", || hits() == "claim\n");
    served.end();
    served = serve_with(&db, &ca_pair, addr, &capabilities);
    wait("the second card given again and claimed", || {
        hits() == "claim\nclaim\n"
            && served
                .card("Second")
                .is_some_and(|t| t.claimed_by_agent_id == b_key)
    });
    // The claim with the lost reference was refused: the card was claimed once, by the hub's second give, and the flow went on
    // with it (its check runs on beta, so beta recorded that give). Beta says it carried a give out only after its claim and the
    // prompt, so on a loaded machine that comes later: waited for here, and counted once more at the end.
    assert_eq!(served.claims(&second), std::slice::from_ref(&b_key));
    wait("the second card's give carried out on beta", || {
        served.dispatched(&second) > 0
    });
    // Beta cannot write the third card's give down (a folder is where its file was) at the first two tries; the give after that is held
    // after beta's claim, before its prompt (8 s).
    let kept = home.join("beta").join("data").join("hub-teams.json");
    let aside = home.join("hub-teams.aside");
    std::fs::rename(&kept, &aside).unwrap();
    std::fs::create_dir_all(kept.join("in the way")).unwrap();
    hold("claim 0\nclaim 0\nrecord 8000\n");
    let done = tools.call(
        "task_complete",
        serde_json::json!({"task_id": second, "summary": "done"}),
    );
    assert_ne!(done["isError"], true, "{done}");
    wait("the second card's check passed", || {
        served
            .flow_steps(&second)
            .iter()
            .any(|s| s.starts_with("tests · passed"))
    });
    // ADR-0169 Amendment A: the card's changes carried its run while the flow had it, and once the run ended with it, none.
    wait("the second card out of the run", || {
        served.flow_runs(&second).last() == Some(&None)
    });
    let runs = served.flow_runs(&second);
    assert!(
        runs.iter().any(|r| r.as_deref() == Some("give"))
            && runs.iter().any(|r| r.as_deref() == Some("tests")),
        "{runs:?}"
    );

    wait(
        "two gives of the third card beta could not write down",
        || hits() == "claim\nclaim\nclaim\nclaim\n",
    );
    // Long enough for the second to have gone on past its first step, and less than the 5 s until the next.
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(served.claims(&third), Vec::<String>::new());
    std::fs::remove_dir_all(&kept).unwrap();
    std::fs::rename(&aside, &kept).unwrap();

    // 4. The owner stops the flow while beta holds the third card's give before its prompt.
    wait("the third card's give held on beta", || {
        hits() == "claim\nclaim\nclaim\nclaim\nrecord\n"
    });
    let held_at = Instant::now();
    let stopped = served.command(
        addr,
        &ca_pem,
        Cmd::FlowStop(v1::FlowStop {
            project_id: project.into(),
            flow_sha256: sha.clone(),
            task_id: String::new(),
        }),
    );
    assert!(matches!(ok(&stopped), v1::command_ok::Result::Flow(_)));
    // The flow is no longer in force; beta's answer to the give is its refusal, nothing is typed and the card is open again, claimed
    // once so far. The developer takes it by itself, and its report is followed by no check.
    wait("the flow stopped", || served.snapshot().flows.is_empty());
    assert_eq!(served.claims(&third), std::slice::from_ref(&b_key));
    wait("the third card open again", || {
        served
            .card("Third")
            .is_some_and(|t| !t.done && t.claimed_by_agent_id.is_empty())
    });
    assert_eq!(served.dispatched(&third), 0, "nothing was typed");
    let taken = tools.call("task_claim", serde_json::json!({ "task_id": third }));
    assert_ne!(taken["isError"], true, "{taken}");
    let done = tools.call(
        "task_complete",
        serde_json::json!({"task_id": third, "summary": "done"}),
    );
    assert_ne!(done["isError"], true, "{done}");
    wait("the third card done", || {
        served.card("Third").is_some_and(|t| t.done)
    });
    // Past the held give's end (8 s) and a few of the hub's passes.
    std::thread::sleep(
        (held_at + Duration::from_secs(12)).saturating_duration_since(Instant::now()),
    );
    assert!(
        !served
            .flow_steps(&third)
            .iter()
            .any(|s| s.starts_with("tests")),
        "{:?}",
        served.flow_steps(&third)
    );

    // The give lost with the hub's restart was never carried out: beta carried out the second card's give once.
    assert_eq!(
        served.dispatched(&second),
        1,
        "the lost give was not carried out"
    );
    // Alpha, whose policy gives no flow work, was never given a card.
    for task in [&first, &second, &third] {
        assert!(!served.claims(task).contains(&a_key), "{task}");
    }

    // A single owner decision also settles the linked report on the shared Review board.
    ok(&served.command(
        addr,
        &ca_pem,
        Cmd::TaskReviewSet(v1::TaskReviewSet {
            project_id: project.into(),
            enabled: true,
        }),
    ));
    let started = Client::connect(&home.join("beta").join("c.sock"))
        .unwrap()
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "probe".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(v1::command_ok::Result::AgentStart(reviewer)) = started.result else {
        panic!("reviewer did not start");
    };
    let reviewer_key = format!("beta/{}", reviewer.agent_id);
    let agent = || {
        served
            .snapshot()
            .agents
            .into_iter()
            .find(|agent| agent.agent_id == reviewer_key)
    };
    wait("reviewer in the shared project", || {
        agent().is_some_and(|agent| agent.first_run_id.len() == 16)
    });
    let live = agent().unwrap();
    let changed = served.command(
        addr,
        &ca_pem,
        Cmd::TeamRoleSet(v1::TeamRoleSet {
            project_id: project.into(),
            expected_team_version: version + 1,
            agent: Some(v1::TeamAgentIdentity {
                node_id: "beta".into(),
                agent_id: reviewer.agent_id.clone(),
                first_run_id: live.first_run_id,
            }),
            expected_run_id: live.run_id,
            change: Some(v1::team_role_set::Change::Role(
                v1::TeamRole::Reviewer as i32,
            )),
        }),
    );
    let v1::command_ok::Result::Team(team) = ok(&changed) else {
        panic!("reviewer role was not set");
    };
    let flow = br#"format = 1
name = "reviewed"
slots = ["developer", "reviewer"]

[[steps]]
id = "take"
kind = "take"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "developer"
next = "reported"

[[steps]]
id = "reported"
kind = "wait"
for = "reported"
next = "give-review"

[[steps]]
id = "give-review"
kind = "give"
slot = "reviewer"
next = "review-reported"

[[steps]]
id = "review-reported"
kind = "wait"
for = "reported"
next = "decision"

[[steps]]
id = "decision"
kind = "ask"
for = "review"
next = "take"
"#
    .to_vec();
    let bind = |slot: &str, role: v1::TeamRole| v1::FlowRoleBinding {
        slot: slot.into(),
        to: Some(v1::flow_role_binding::To::Role(role as i32)),
    };
    let now = server::now_ms();
    let mut statement = v1::FlowStatement {
        project_id: project.into(),
        name: "reviewed".into(),
        flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
            .as_ref()
            .to_vec(),
        flow,
        bindings: vec![
            bind("developer", v1::TeamRole::Developer),
            bind("reviewer", v1::TeamRole::Reviewer),
        ],
        team_version: team.team_version + 1,
        issued_at_ms: now,
        expires_at_ms: now + 30 * 60 * 1000,
        nonce: "abcdef0123456789abcdef0123456789".into(),
        signer_device_id: "dev-1".into(),
        ..Default::default()
    };
    statement.signature = owner.sign(&agora_protocol::flow::message_of(&statement));
    ok(&served.command(
        addr,
        &ca_pem,
        Cmd::FlowEnable(v1::FlowEnable {
            expected_team_version: team.team_version,
            statement: Some(statement),
        }),
    ));
    let work_title = "One reviewed change";
    let made = tools.call("task_create", serde_json::json!({ "title": work_title }));
    assert_ne!(made["isError"], true, "{made}");
    wait("the work on the shared board", || {
        served.card(work_title).is_some()
    });
    ok(&served.command(
        addr,
        &ca_pem,
        to_do(project, served.card(work_title).unwrap().task_id),
    ));
    wait("work assigned to the developer", || {
        served
            .card(work_title)
            .is_some_and(|task| task.claimed_by_agent_id == b_key)
    });
    let work = served.card(work_title).unwrap().task_id;
    let done = tools.call(
        "task_complete",
        serde_json::json!({ "task_id": work, "summary": "work done" }),
    );
    assert_ne!(done["isError"], true, "{done}");

    let linked = || {
        served
            .snapshot()
            .tasks
            .into_iter()
            .find(|task| task.title == work_title && task.task_id != work)
    };
    wait("review assigned to the independent reviewer", || {
        linked().is_some_and(|task| task.claimed_by_agent_id == reviewer_key)
    });
    let review = linked().unwrap().task_id;
    let listed = tools.call("task_list", serde_json::json!({ "task_id": review }));
    let rows: serde_json::Value =
        serde_json::from_str(listed["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(rows[0]["reviews"].as_str(), Some(work.as_str()));
    let mut reviewer_tools = Tools::open(
        &beta
            .node
            .mesh
            .socket_path(&agora_core::AgentId::new(reviewer.agent_id)),
    );
    let report = reviewer_tools.call(
        "task_complete",
        serde_json::json!({ "task_id": review, "summary": "reviewed" }),
    );
    assert_ne!(report["isError"], true, "{report}");
    assert!(served
        .card(work_title)
        .unwrap()
        .review
        .is_some_and(|review| review.state() == v1::TaskReviewState::Pending));
    assert!(linked()
        .unwrap()
        .review
        .is_some_and(|review| review.state() == v1::TaskReviewState::Pending));
    ok(&served.command(
        addr,
        &ca_pem,
        Cmd::TaskReviewDecide(v1::TaskReviewDecide {
            project_id: project.into(),
            task_id: work.clone(),
            report_revision: 1,
            decision: v1::TaskReviewDecision::Accept as i32,
            return_note: String::new(),
        }),
    ));
    let work = served.card(work_title).unwrap();
    let review = linked().unwrap();
    assert!(
        work.done && review.done,
        "one owner decision finishes both cards"
    );
    let (a, b) = (work.review.unwrap(), review.review.unwrap());
    assert_eq!(
        (a.state(), b.state()),
        (v1::TaskReviewState::Accepted, v1::TaskReviewState::Accepted)
    );
    assert_eq!(a.reviewer_id, "owner");
    assert_eq!(a.reviewer_id, b.reviewer_id);
    assert_eq!(a.decided_at_ms, b.decided_at_ms);
    drop(reviewer_tools);

    drop(tools);
    served.end();
    drop((alpha, beta));
    drop(holders);
    let _ = std::fs::remove_dir_all(&home);
}
