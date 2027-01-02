//! t-15668 (FLOW 3, HUB): a shared project's flow against the events no other test puts to it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use agora_mesh::broker::TaskStatus;
use agora_protocol::handshake::Support;
use agora_protocol::v1::{self as v, command_request::Command as Cmd, FlowState};
use agora_protocol::{Error, ErrorCode};

mod many;
mod owed;
mod returned;
mod undelivered_claims;

const TAKE_GIVE: &str = "format = 1\nname = \"triage\"\nslots = [\"developer\"]\n\n\
    [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n\
    [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"";

/// Two machines, `n1` with the developers `d1` and `d3` and `n2` with the leader `lead` and developer `d2`, one shared board.
struct Stand {
    hub: Hub,
    dir: std::path::PathBuf,
    links: Vec<(
        crate::router::Registration,
        tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>,
    )>,
    key: crate::devices::tests::Key,
    flow: Vec<u8>,
    /// What the owner calls it.
    name: &'static str,
    /// Its budget, as the owner signs it (`None`: the defaults).
    budget: Option<v::FlowBudget>,
    /// The reviewers on `n1` and `n2`, for a flow with such a slot.
    reviewers: Vec<(&'static str, &'static str, u8)>,
    real: u64,
    now: u64,
    _runtime: tokio::runtime::Runtime,
}

fn event(node: &str, seq: u64, body: Body) -> Vec<u8> {
    Event {
        producer_id: node.into(),
        seq,
        at_ms: seq,
        body: Some(body),
    }
    .encode_to_vec()
}

fn started(node: &str, agent: &str, first: u8) -> Body {
    Body::AgentStarted(v::AgentStarted {
        first_run_id: vec![first; 16],
        run_id: vec![first + 100; 16],
        agent_id: agent.into(),
        project_id: "p".into(),
        node_id: node.into(),
        worktree_id: "w".into(),
        kind: "shell".into(),
        level: 2,
        ..Default::default()
    })
}

impl Stand {
    /// `developers`: which of `d1` and `d2` hold the role. `review`: the board has Review.
    fn new(tag: &str, rest: &str, developers: &[(&str, &str, u8)], review: bool) -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let dir = std::env::temp_dir().join(format!("hub-flow-fault-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let real = crate::server::now_ms();
        let now = real + crate::board::JOIN_WAIT_MS + 100;
        let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
        let mut stand = Self {
            hub,
            dir,
            links: Vec::new(),
            key: crate::devices::tests::Key::new(),
            flow: format!("{TAKE_GIVE}{rest}").into_bytes(),
            name: "triage",
            budget: None,
            reviewers: Vec::new(),
            real,
            now,
            _runtime: runtime,
        };
        assert!(
            agora_core::flow::parse(&stand.flow).is_ok(),
            "the flow reads"
        );
        stand.connect();
        let _ = stand.call("n2", "lead", "task_list", "{}");
        crate::devices::Devices::new(stand.hub.store())
            .register("owner", &stand.key.register("d1", "phone", real), real)
            .unwrap();
        let roles = [("n2", "lead", 1, v::TeamRole::Leader)].into_iter().chain(
            developers
                .iter()
                .map(|(n, a, f)| (*n, *a, *f, v::TeamRole::Developer)),
        );
        for (version, (node, agent, first, role)) in (0..).zip(roles) {
            let set = v::CommandRequest {
                command: Some(Cmd::TeamRoleSet(v::TeamRoleSet {
                    project_id: "p".into(),
                    expected_team_version: version,
                    agent: Some(v::TeamAgentIdentity {
                        node_id: node.into(),
                        agent_id: agent.into(),
                        first_run_id: vec![first; 16],
                    }),
                    expected_run_id: vec![first + 100; 16],
                    change: Some(v::team_role_set::Change::Role(role as i32)),
                })),
                ..Default::default()
            };
            stand
                .hub
                .shared_team_command(&set, "owner", now)
                .unwrap()
                .unwrap();
        }
        if review {
            stand
                .hub
                .task_review_set(
                    &v::TaskReviewSet {
                        project_id: "p".into(),
                        enabled: true,
                    },
                    now,
                )
                .unwrap();
        }
        stand
    }

    /// Both machines are linked and say that they and their agents run.
    fn connect(&mut self) {
        let support = Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        };
        for (node, mut agents) in [
            ("n1", vec![("d1", 3u8), ("d3", 7u8)]),
            ("n2", vec![("lead", 1u8), ("d2", 5u8)]),
        ] {
            let here = self.reviewers.iter().filter(|(n, _, _)| *n == node);
            agents.extend(here.map(|(_, agent, first)| (*agent, *first)));
            self.links
                .push(self.hub.router().register_with_capabilities(
                    node,
                    vec![
                        "task.dispatch".to_string(),
                        agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
                        agora_protocol::handshake::FLOW_SPECIALISTS_V1.to_string(),
                    ],
                ));
            let mut s = crate::session::NodeSession::new(self.hub.store(), node, &support);
            s.hello(
                &v::Hello {
                    role: v::Role::Node as i32,
                    protocol_generations: vec![1],
                    build: "t".into(),
                    ..Default::default()
                },
                0,
            )
            .unwrap();
            s.resume(&v::Resume::default()).unwrap();
            let mut bodies = vec![
                Body::NodeOnline(v::NodeOnline {
                    node_id: node.into(),
                    hostname: "h".into(),
                    os: "linux".into(),
                    build: "b".into(),
                    // As a node says at every start of its own: these very runs went on.
                    retained_agent_runs: agents
                        .iter()
                        .map(|(agent, first)| v::RetainedAgentRun {
                            agent_id: agent.to_string(),
                            run_id: vec![first + 100; 16],
                        })
                        .collect(),
                    ..Default::default()
                }),
                Body::CheckoutDiscovered(v::CheckoutDiscovered {
                    checkout_id: format!("c-{node}"),
                    node_id: node.into(),
                    project_id: "p".into(),
                    path: "/project".into(),
                }),
            ];
            bodies.extend(agents.iter().map(|(a, f)| started(node, a, *f)));
            let seq = crate::store::EventStore::acked(self.hub.store(), node).unwrap() + 1;
            for (i, body) in bodies.into_iter().enumerate() {
                self.hub
                    .ingest(&mut s, &event(node, seq + i as u64, body))
                    .unwrap();
            }
        }
    }

    fn call(&self, node: &str, agent: &str, tool: &str, args: &str) -> crate::board::Answer {
        self.call_with(node, agent, tool, args, &[])
    }

    fn call_with(
        &self,
        node: &str,
        agent: &str,
        tool: &str,
        args: &str,
        reference: &[u8],
    ) -> crate::board::Answer {
        let first = match agent {
            "lead" => 1u8,
            "d1" => 3,
            "d3" => 7,
            _ => {
                let mut reviewers = self.reviewers.iter();
                reviewers.find(|r| r.1 == agent).map_or(5, |r| r.2)
            }
        };
        self.hub.board_call(
            node,
            &v::BoardCall {
                from_agent: agent.into(),
                project_id: "p".into(),
                tool: tool.into(),
                arguments_json: args.into(),
                dispatch_ref: reference.to_vec(),
                from_run_id: vec![first + 100; 16],
                ..Default::default()
            },
            self.now,
        )
    }

    /// The owner's signed statement of the flow, for the team as it is now.
    fn statement(&self) -> (u64, v::FlowStatement) {
        let version = self.hub.boards.team("p").version();
        let role = |slot: &str, role: v::TeamRole| v::FlowRoleBinding {
            slot: slot.into(),
            to: Some(v::flow_role_binding::To::Role(role as i32)),
        };
        let mut bindings = vec![role("developer", v::TeamRole::Developer)];
        if !self.reviewers.is_empty() {
            bindings.push(role("reviewer", v::TeamRole::Reviewer));
        } else if String::from_utf8_lossy(&self.flow).contains("slot = \"reviewer\"") {
            // The developers review for each other.
            bindings.push(role("reviewer", v::TeamRole::Developer));
        }
        let mut s = v::FlowStatement {
            project_id: "p".into(),
            name: self.name.into(),
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, &self.flow)
                .as_ref()
                .to_vec(),
            flow: self.flow.clone(),
            bindings,
            budget: self.budget,
            team_version: version + 1,
            issued_at_ms: self.real,
            expires_at_ms: self.real + 30 * 60 * 1000,
            nonce: format!("{version:032x}"),
            signer_device_id: "d1".into(),
            ..Default::default()
        };
        s.signature = self.key.sign(&agora_protocol::flow::message_of(&s));
        (version, s)
    }

    fn enable(&self) -> Result<v::FlowInfo, Error> {
        let (version, s) = self.statement();
        self.hub
            .shared_flow_command(
                &v::CommandRequest {
                    command: Some(Cmd::FlowEnable(v::FlowEnable {
                        expected_team_version: version,
                        statement: Some(s),
                    })),
                    ..Default::default()
                },
                "owner",
                self.now,
            )
            .unwrap()
    }

    fn add(&self, title: &str, stage: v::TaskStage) -> String {
        self.hub
            .board_edit(
                "owner",
                v::BoardEdit {
                    project_id: "p".into(),
                    edit: Some(v::board_edit::Edit::Create(v::BoardTaskCreate {
                        title: title.into(),
                        stage: stage as i32,
                        ..Default::default()
                    })),
                },
                self.now,
            )
            .unwrap()
    }

    fn drive(&self, after: u64) {
        let _ = self.hub.drive_shared_flows(self.now + after);
    }

    /// What the machines were sent since the last look: gives, then checks.
    fn sent(&mut self) -> (Vec<(String, v::TaskDispatch)>, Vec<v::FlowCheckRun>) {
        let (mut gives, mut checks) = (Vec::new(), Vec::new());
        for (i, (_, rx)) in self.links.iter_mut().enumerate() {
            while let Ok(item) = rx.try_recv() {
                if let crate::router::ToNode::Command { request, .. } = item {
                    match request.command {
                        Some(Cmd::TaskDispatch(d)) => gives.push((format!("n{}", i % 2 + 1), d)),
                        Some(Cmd::FlowCheckRun(c)) => checks.push(c),
                        _ => {}
                    }
                }
            }
        }
        (gives, checks)
    }

    fn run(&self) -> agora_mesh::flow_drive::FlowRuntime {
        self.hub.boards.flow("p").unwrap().1.run
    }

    /// The owner's pinned enable of the flow for `agent` of `node`, which is given a new part of the team for it (ADR-0185).
    fn confirm(&self, node: &str, agent: &str, first: u8) -> v::FlowInfo {
        use agora_core::team::specialists::{Assignment, Change, Revision};
        let made = self.hub.boards.team("p").version() + 1;
        let part = Revision {
            id: made,
            revision: made,
        };
        let create = v::specialist_request::Action::Create(v::SpecialistDefinition {
            name: format!("Part {made}"),
            icon: "palette".into(),
            instructions: "Check focus".into(),
            base: v::TeamRole::Developer as i32,
            role: None,
        });
        let assign = Change::Assign(
            agora_core::team::AgentIdentity {
                node: agora_core::NodeId::new(node),
                agent: agora_core::AgentId::new(agent),
                first_run: agora_core::RunId::new([first; 16]),
            },
            Assignment {
                role: part,
                run: agora_core::RunId::new([first + 100; 16]),
            },
        );
        for (at, change) in [
            (made - 1, agora_mesh::specialists::change(create).unwrap()),
            (made, assign),
        ] {
            self.hub
                .boards
                .change_team("p", |t| t.apply_specialist(at, change))
                .unwrap();
        }
        let version = made + 1;
        let mut enable = v::SpecialistFlowEnable {
            statement: Some(v::FlowStatement {
                project_id: "p".into(),
                name: "triage".into(),
                flow_sha256: ring::digest::digest(&ring::digest::SHA256, &self.flow)
                    .as_ref()
                    .to_vec(),
                flow: self.flow.clone(),
                bindings: [v::FlowRoleBinding {
                    slot: "developer".into(),
                    to: Some(v::flow_role_binding::To::Agent(v::TeamAgentIdentity {
                        node_id: node.into(),
                        agent_id: agent.into(),
                        first_run_id: vec![first; 16],
                    })),
                }]
                .into_iter()
                // A flow with a reviewer's slot keeps it for the reviewers, by their role (t-18585).
                .chain((!self.reviewers.is_empty()).then(|| v::FlowRoleBinding {
                    slot: "reviewer".into(),
                    to: Some(v::flow_role_binding::To::Role(v::TeamRole::Reviewer as i32)),
                }))
                .collect(),
                team_version: version + 1,
                issued_at_ms: self.real,
                expires_at_ms: self.real + 30 * 60 * 1000,
                nonce: format!("{version:032x}"),
                signer_device_id: "d1".into(),
                signature: vec![0; 64],
                ..Default::default()
            }),
            pins: vec![v::SpecialistFlowBinding {
                slot: "developer".into(),
                role: Some(v::SpecialistRevision {
                    id: made,
                    revision: made,
                }),
                run_id: vec![first + 100; 16],
            }],
            expected_team_version: version,
        };
        let message = agora_protocol::flow::specialist_message(&enable, self.now).unwrap();
        enable.statement.as_mut().unwrap().signature = self.key.sign(&message);
        let mut g = self.hub.lock();
        self.hub
            .shared_specialist_enable(&mut g, "p", &enable, "owner", self.now)
            .unwrap()
    }

    /// The one give out, claimed by its agent on its machine, and answered.
    fn claimed(&mut self) -> String {
        let (gives, _) = self.sent();
        assert_eq!(gives.len(), 1, "one give");
        let (node, d) = &gives[0];
        let before = self.run();
        let a = self.call_with(
            node,
            &d.agent_id,
            "task_claim",
            &format!(r#"{{"task_id":"{}"}}"#, d.task_id),
            &d.dispatch_ref,
        );
        assert!(done(&a), "claimed: {:?}", a.verdict);
        self.hub
            .flow_give_answered("p", &d.dispatch_ref, &before, GiveAnswer::Done, self.now);
        d.task_id.clone()
    }

    fn status(&self, task: &str) -> TaskStatus {
        self.hub.boards.board_task("p", task).unwrap().status
    }

    fn end(self) {
        let dir = self.dir.clone();
        drop(self);
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn done(a: &crate::board::Answer) -> bool {
    matches!(
        a.verdict,
        crate::board::Verdict::Done {
            is_error: false,
            ..
        }
    )
}

const D2: &[(&str, &str, u8)] = &[("n2", "d2", 5)];
const HOLD: &str =
    "hold\"\n\n[[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"";
const CHECK: &str = "tests\"\n\n[[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = [\"true\"]\ntimeout_s = 30\nnext = \"passed\"\n\n\
    [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"take\"\nif_false = \"take\"\n";

/// H1: a `move` to Doing never takes a card from the agent that works on it: such a flow is refused, or leaves the card alone.
#[test]
fn a_move_to_doing_never_takes_the_card_from_its_agent() {
    let rest = "doing\"\n\n[[steps]]\nid = \"doing\"\nkind = \"move\"\ncolumn = \"doing\"\nnext = \"hold\"\n\n\
        [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n";
    let mut s = Stand::new("doing", rest, D2, false);
    let task = s.add("First", v::TaskStage::Todo);
    if s.enable().is_ok() {
        s.drive(0);
        let given = s.claimed();
        assert_eq!(given, task);
        assert_eq!(s.status(&task), TaskStatus::Claimed);
        s.drive(1_000);
        assert_eq!(s.status(&task), TaskStatus::Claimed, "still its agent's");
    }
    s.end();
}

/// The same flow set up with an older hub, which took it, and in force when this one starts: its agent keeps the card, the run goes on.
#[test]
fn a_move_to_doing_already_in_force_leaves_the_card_with_its_agent() {
    let rest = "doing\"\n\n[[steps]]\nid = \"doing\"\nkind = \"move\"\ncolumn = \"doing\"\nnext = \"hold\"\n\n\
        [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n";
    let mut s = Stand::new("doing-old", rest, D2, false);
    let task = s.add("First", v::TaskStage::Todo);
    assert!(s.enable().is_err());
    let (version, statement) = s.statement();
    let kept = crate::board::teams::flow_from_statement(&statement.encode_to_vec()).unwrap();
    let sha256 = kept.sha256;
    let change = agora_core::team::TeamChange::FlowAdd {
        flow: kept,
        ended: Vec::new(),
    };
    s.hub
        .boards
        .change_team("p", |team| team.apply(version, &change))
        .unwrap();
    s.hub.boards.set_flow(
        "p",
        Some(crate::board::teams::HubFlow {
            run: agora_mesh::flow_drive::FlowRuntime::enabled_again(sha256, None),
            by: "owner".into(),
        }),
    );
    {
        let mut g = s.hub.lock();
        let enabled = Body::FlowChanged(v::FlowChanged {
            project_id: "p".into(),
            flow_sha256: sha256.to_vec(),
            state: v::FlowState::Enabled as i32,
            ..Default::default()
        });
        s.hub
            .store_board(&mut g, "p", "board.p", vec![enabled], (&[], None), s.now)
            .unwrap();
    }
    again(&mut s, None);
    s.drive(0);
    assert_eq!(s.claimed(), task);
    for at in 1..20 {
        s.drive(at * 1_000);
    }
    assert_eq!(s.status(&task), TaskStatus::Claimed, "still its agent's");
    assert!(s.sent().0.is_empty(), "given once");
    let run = s.run().run.expect("its run goes on");
    assert_eq!((run.step, run.paused), (3, None), "at the wait after it");
    s.end();
}

/// A run whose check is out, and that check's id.
fn checking(tag: &str) -> (Stand, String, [u8; 16]) {
    checking_with(tag, &format!("{HOLD}{CHECK}"))
}

fn checking_with(tag: &str, rest: &str) -> (Stand, String, [u8; 16]) {
    checking_on(Stand::new(tag, rest, D2, false))
}

fn checking_on(mut s: Stand) -> (Stand, String, [u8; 16]) {
    let task = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    s.claimed();
    s.drive(1_000);
    assert!(done(&s.call(
        "n2",
        "d2",
        "task_complete",
        &format!(r#"{{"task_id":"{task}","summary":"done"}}"#)
    )));
    s.drive(2_000);
    let (_, checks) = s.sent();
    assert_eq!(checks.len(), 1, "the check is out");
    let id = checks[0].run_id.clone().try_into().unwrap();
    (s, task, id)
}

/// t-15843: a card handed on across machines and reported before the hub looked: the check goes to the agent that reported it, never to the
/// one that handed it on, and work that fails it goes back to an agent of the slot. Reported by one outside the slot, no check goes
/// out and the run ends.
#[test]
fn a_card_handed_on_and_reported_at_once_is_checked_for_its_new_agent() {
    use agora_mesh::flow_drive::Checked;
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let back = format!("{HOLD}{CHECK}").replace(
        "if_false = \"take\"",
        "if_false = { to = \"give\", max = 1 }",
    );
    assert!(back.contains("max = 1"));
    for (tag, inside) in [("handed-inside", true), ("handed-outside", false)] {
        let mut s = Stand::new(tag, &back, both, false);
        let task = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        s.claimed();
        s.drive(1_000);
        let first = s.run().given_agent.unwrap();
        let to = match (inside, first.as_str()) {
            (false, _) => "n2/lead",
            (true, "n1/d1") => "n2/d2",
            (true, _) => "n1/d1",
        };
        let hand = format!(r#"{{"to":"{to}","task_id":"{task}","summary":"half"}}"#);
        let (node, agent) = first.split_once('/').unwrap();
        assert!(done(&s.call(node, agent, "handoff", &hand)));
        let (node, agent) = to.split_once('/').unwrap();
        let report = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
        assert!(done(&s.call(node, agent, "task_complete", &report)));
        s.drive(2_000);
        s.drive(3_000);
        let (_, checks) = s.sent();
        if !inside {
            assert!(checks.is_empty(), "{checks:?}");
            assert_eq!((s.run().task, s.run().run), (None, None));
            s.end();
            continue;
        }
        assert_eq!(checks.len(), 1);
        assert_eq!(checks[0].agent_id, agent, "for the agent that reported it");
        let id = checks[0].run_id.clone().try_into().unwrap();
        s.hub.check_came_back(&id);
        let failed = Checked::Ran {
            outcome: false,
            tail: None,
        };
        s.hub.flow_check_answered("p", id, failed, s.now + 4_000);
        s.drive(5_000);
        let (gives, _) = s.sent();
        assert_eq!(
            gives.len(),
            1,
            "back to an agent of the slot: {:?}",
            s.run()
        );
        s.end();
    }
}

/// t-17882: without Review, a reported card handed on before the hub looked, to another agent or to it and back, is given again where the
/// flow draws that: the claim it was reported under is the run's.
#[test]
fn a_card_handed_on_and_reported_is_given_again_without_review() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let again =
        format!("{HOLD}give\"\n").replace("next = \"give\"", "next = { to = \"give\", max = 1 }");
    for back in [true, false] {
        let mut s = Stand::new(&format!("again-{back}"), &again, both, false);
        let task = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        s.claimed();
        s.drive(1_000);
        let first = s.run().given_agent.unwrap();
        let other = if first == "n1/d1" { "n2/d2" } else { "n1/d1" };
        let mut hands = vec![(first.as_str(), other)];
        if back {
            hands.push((other, first.as_str()));
        }
        for (from, to) in &hands {
            let (node, agent) = from.split_once('/').unwrap();
            let hand = format!(r#"{{"to":"{to}","task_id":"{task}","summary":"half"}}"#);
            assert!(done(&s.call(node, agent, "handoff", &hand)));
        }
        let (node, agent) = hands.last().unwrap().1.split_once('/').unwrap();
        let report = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
        assert!(done(&s.call(node, agent, "task_complete", &report)));
        s.sent();
        s.drive(2_000);
        s.drive(3_000);
        assert_eq!(s.run().run.unwrap().paused, None, "back: {back}");
        s.claimed();
        s.end();
    }
}

/// t-17882: a card handed on and handed back before the hub looked, then reported: its agent is the one the flow gave it to, under a newer
/// claim. Work that fails the check goes back as any other.
#[test]
fn a_card_handed_on_and_back_and_reported_goes_back_after_a_failed_check() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let back = format!("{HOLD}{CHECK}").replace(
        "if_false = \"take\"",
        "if_false = { to = \"give\", max = 1 }",
    );
    for review_on in [true, false] {
        let mut s = Stand::new(&format!("handed-back-{review_on}"), &back, both, review_on);
        let task = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        s.claimed();
        s.drive(1_000);
        let first = s.run().given_agent.unwrap();
        let other = if first == "n1/d1" { "n2/d2" } else { "n1/d1" };
        for (from, to) in [(first.as_str(), other), (other, first.as_str())] {
            let (node, agent) = from.split_once('/').unwrap();
            let hand = format!(r#"{{"to":"{to}","task_id":"{task}","summary":"half"}}"#);
            assert!(done(&s.call(node, agent, "handoff", &hand)));
        }
        let (node, agent) = first.split_once('/').unwrap();
        let report = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
        assert!(done(&s.call(node, agent, "task_complete", &report)));
        s.drive(2_000);
        s.drive(3_000);
        let (_, checks) = s.sent();
        assert_eq!(checks.len(), 1);
        let id = checks[0].run_id.clone().try_into().unwrap();
        s.hub.check_came_back(&id);
        let failed = agora_mesh::flow_drive::Checked::Ran {
            outcome: false,
            tail: None,
        };
        s.hub.flow_check_answered("p", id, failed, s.now + 4_000);
        s.drive(5_000);
        assert_eq!(s.sent().0.len(), 1, "given again: {:?}", s.run());
        assert_eq!(s.run().run.unwrap().paused, None);
        s.end();
    }
}

/// t-17556: why a run waits as refused is on its card: a check that ran past its time, and a give the only agent's machine no longer allows.
/// A machine's answer never carries a word of the board's own, and any other refusal stays `refused`.
#[test]
fn a_refusal_the_board_knows_more_of_is_named_on_the_card() {
    let why = |e: Error, tag: &str| {
        let (s, _task, id) = checking(tag);
        let said = v::CommandResponse {
            result: Some(v::command_response::Result::Err(e.to_info())),
            ..Default::default()
        };
        s.hub.check_came_back(&id);
        let answer = crate::hub::checked_of(Some(&said), &id);
        s.hub.flow_check_answered("p", id, answer, s.now + 3_000);
        let why = s.run().paused_why();
        s.end();
        why
    };
    let refused = |reason: &str| Error::new(ErrorCode::FlowCheckRefused).with("reason", reason);
    let late = Error::new(ErrorCode::FlowCheckTimeout).with("limit_s", 5);
    assert_eq!(why(late, "why-late"), "timeout");
    assert_eq!(why(refused("start"), "why-start"), "start");
    for own in ["untaken", "not_allowed", "earlier", "timeout"] {
        assert_eq!(why(refused(own), &format!("why-{own}")), "refused");
    }

    for (code, word) in [
        (ErrorCode::FlowPolicyOff, "not_allowed"),
        (ErrorCode::TaskReviewerIsAuthor, "refused"),
    ] {
        let tag = format!("why-give-{word}");
        let mut s = Stand::new(&tag, &format!("{HOLD}take\"\n"), &[("n1", "d1", 3)], false);
        s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        s.drive(1_000);
        let (gives, _) = s.sent();
        let before = s.run();
        let no = GiveAnswer::Refused(code, String::new());
        let reference = &gives[0].1.dispatch_ref;
        s.hub
            .flow_give_answered("p", reference, &before, no, s.now + 2_000);
        assert_eq!(s.run().paused_why(), word);
        s.end();
    }
}

/// t-15712: a machine that is being paused, or runs another check of that agent, does not begin the check: the run is not paused, the
/// check does not count against the hour, and it is asked again half a minute later.
#[test]
fn a_check_its_machine_cannot_begin_now_is_asked_again_later() {
    use agora_mesh::flow_drive::Checked;
    let (mut s, _task, id) = checking("not-now");
    let said = |e: Error| v::CommandResponse {
        result: Some(v::command_response::Result::Err(e.to_info())),
        ..Default::default()
    };
    for e in [
        Error::new(ErrorCode::AgentPausing),
        Error::new(ErrorCode::FlowCheckRefused).with("reason", "busy"),
    ] {
        assert_eq!(crate::hub::checked_of(Some(&said(e)), &id), Checked::NotNow);
    }
    // The machine slept while the check was out: its sending time moves, the hour's count keeps the old one.
    s.hub.flows_slept(500);
    s.hub.check_came_back(&id);
    s.hub
        .flow_check_answered("p", id, Checked::NotNow, s.now + 3_000);
    let run = s.run();
    assert_eq!(run.run.as_ref().unwrap().paused, None);
    assert!(run.used.checks.is_empty(), "not counted");
    s.drive(4_000);
    s.drive(32_000);
    assert!(s.sent().1.is_empty(), "not at every pass");
    s.drive(33_000);
    let (_, checks) = s.sent();
    assert_eq!(checks.len(), 1);
    assert_ne!(checks[0].run_id, id);
    s.end();
}

/// t-15829: a check that comes to its machine before the flow the owner just started is not refused: it is asked again soon, counts
/// nowhere, and runs once the machine has the flow. A machine that never takes it is asked for five minutes; then the run is paused and
/// the leader told once, with the reason.
#[test]
fn a_check_whose_machine_does_not_have_the_flow_yet_is_asked_again_soon_and_not_for_ever() {
    use agora_mesh::flow_drive::Checked;
    let said = |code: ErrorCode| v::CommandResponse {
        result: Some(v::command_response::Result::Err(Error::new(code).to_info())),
        ..Default::default()
    };
    let code = |n: usize| match n % 2 {
        0 => ErrorCode::FlowStaleVersion,
        _ => ErrorCode::FlowNotEnabled,
    };
    for (tag, takes) in [("untaken-late", true), ("untaken-never", false)] {
        let (mut s, task, mut id) = checking(tag);
        let answer = |s: &Stand, id: &[u8; 16], code: ErrorCode, after: u64| {
            s.hub.check_came_back(id);
            let answer = crate::hub::checked_of(Some(&said(code)), id);
            s.hub.flow_check_answered("p", *id, answer, s.now + after);
        };
        let paused = |s: &Stand| s.run().run.unwrap().paused;
        let (start, mut at, mut asked) = (3_000, 3_000, Vec::new());
        while asked.len() < 40 {
            answer(&s, &id, code(asked.len()), at);
            assert!(s.run().used.checks.is_empty(), "not counted");
            if paused(&s).is_some() {
                break;
            }
            let from = at;
            let checks = loop {
                at += 1_000;
                assert!(at - from <= 31_000, "asked again within half a minute");
                s.drive(at);
                let (gives, checks) = s.sent();
                assert!(gives.is_empty());
                if !checks.is_empty() {
                    break checks;
                }
            };
            assert_eq!(checks.len(), 1);
            asked.push(at - from);
            id = checks[0].run_id.clone().try_into().unwrap();
            if takes && asked.len() == 3 {
                break;
            }
        }
        assert_eq!(asked[..3], [1_000, 2_000, 4_000], "soon at first");
        let mut told = Vec::new();
        if takes {
            let ran = Checked::Ran {
                outcome: true,
                tail: None,
            };
            s.hub.check_came_back(&id);
            s.hub.flow_check_answered("p", id, ran, s.now + at);
            s.drive(at + 1_000);
            assert!(s.run().run.is_none(), "it went on to its end");
        } else {
            assert_eq!(paused(&s), Some(agora_core::flow_run::Pause::Refused));
            assert_eq!(s.run().paused_why(), "untaken", "what the card says");
            assert!((300_000..=331_000).contains(&(at - start)), "{at}");
            for after in 1..30 {
                s.drive(at + after * 1_000);
            }
            for (_, rx) in &mut s.links {
                while let Ok(item) = rx.try_recv() {
                    if let crate::router::ToNode::Command { request, .. } = item {
                        match request.command {
                            Some(Cmd::MeshPost(p)) => told.push(p.body),
                            Some(Cmd::FlowCheckRun(_)) => panic!("asked again"),
                            _ => {}
                        }
                    }
                }
            }
            assert_eq!(told.len(), 1, "{told:?}");
            assert!(
                told[0].contains("did not take the flow") && told[0].contains(&task),
                "{told:?}"
            );
            // Started again, the time starts again.
            s.enable().unwrap();
            s.drive(at + 40_000);
            let (_, checks) = s.sent();
            assert_eq!(checks.len(), 1);
            id = checks[0].run_id.clone().try_into().unwrap();
            answer(&s, &id, ErrorCode::FlowStaleVersion, at + 41_000);
            assert_eq!(paused(&s), None);
        }
        s.end();
    }
}

/// H2: a check's answer the hub could not store is not lost: once the store writes again, the run goes on with that very answer,
/// however long it took.
#[test]
fn a_checks_answer_outlives_a_store_that_refuses_it() {
    // A check that passed ends at one step, one that did not at another. The card is reported, so a wait without `seconds` would end
    // its run at once (t-15675).
    let rest = format!(
        "{HOLD}{}{}",
        CHECK.replace(
            "if_true = \"take\"\nif_false = \"take\"",
            "if_true = \"good\"\nif_false = \"bad\""
        ),
        "\n[[steps]]\nid = \"good\"\nkind = \"wait\"\nfor = \"given_back\"\nseconds = 86400\nnext = \"take\"\ntimeout = \"take\"\n\n\
         [[steps]]\nid = \"bad\"\nkind = \"wait\"\nfor = \"given_back\"\nseconds = 86400\nnext = \"take\"\ntimeout = \"take\"\n"
    );
    for (tag, outcome, step) in [("answer-good", true, "good"), ("answer-bad", false, "bad")] {
        let (s, task, id) = checking_with(tag, &rest);
        let other = rusqlite::Connection::open(s.dir.join("hub.db")).unwrap();
        other
            .execute_batch("CREATE TRIGGER no_events BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'full'); END;")
            .unwrap();
        let answer = agora_mesh::flow_drive::Checked::Ran {
            outcome,
            tail: None,
        };
        s.hub.check_came_back(&id);
        s.hub.flow_check_answered("p", id, answer, s.now + 3_000);
        // Still refused long after the check's own time is over.
        s.drive(500_000);
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        // The store writes again right behind the failed try: the run's own step does not come before the answer in hand.
        let (sha256, before) = (s.run().sha256, s.run());
        assert!(!s
            .hub
            .shared_flow_step("p", &sha256, s.run().task.as_deref(), s.now + 501_000));
        assert_eq!(s.run(), before, "it waits for its answer");
        s.drive(502_000);
        let run = s.run().run.expect("its run goes on");
        assert_eq!(run.paused, None);
        let steps = agora_core::flow::parse(&s.flow).unwrap().steps;
        assert_eq!(steps[run.step].id, step);
        let shown = s.hub.view().0.tasks[&format!("p/{task}")].flow_run.clone();
        assert_eq!(shown.map(|r| r.step_id).as_deref(), Some(step));
        drop(other);
        s.end();
    }
}

/// H3: after the hub started again with a check out, the card says that its run is paused, not that it is running.
#[test]
fn after_a_hub_restart_the_card_says_its_check_was_lost() {
    let (mut s, task, _) = checking("restart");
    let shown = |s: &Stand| {
        s.hub.view().0.tasks[&format!("p/{task}")]
            .flow_run
            .clone()
            .map(|r| (r.state(), r.paused_why))
    };
    assert_eq!(
        shown(&s),
        Some((v::TaskFlowRunState::Running, String::new()))
    );
    s.links.clear();
    s.hub = Hub::open(SqliteStore::open(&s.dir.join("hub.db")).unwrap()).unwrap();
    s.connect();
    let _ = s.hub.load_enabled_flow_boards(s.now + 3_000);
    s.drive(4_000);
    assert_eq!(s.run().paused_why(), "lost");
    assert_eq!(
        shown(&s),
        Some((v::TaskFlowRunState::Paused, "lost".to_string()))
    );
    s.end();
}

/// H4: Review switched off under a flow that asks for it never leaves a run waiting for a decision nobody can make.
#[test]
fn review_switched_off_under_a_flow_that_asks_for_it_is_refused_or_pauses_the_run() {
    let rest = format!("{HOLD}review\"\n\n[[steps]]\nid = \"review\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n");
    let mut s = Stand::new("review-off", &rest, D2, true);
    let task = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    s.claimed();
    s.drive(1_000);
    let off = s.hub.task_review_set(
        &v::TaskReviewSet {
            project_id: "p".into(),
            enabled: false,
        },
        s.now + 1_500,
    );
    if off.is_ok() {
        let _ = s.call(
            "n2",
            "d2",
            "task_complete",
            &format!(r#"{{"task_id":"{task}","summary":"done"}}"#),
        );
        for at in 2..20 {
            s.drive(at * 1_000);
        }
        let run = s.run();
        assert!(
            run.run.as_ref().is_none_or(|r| r.paused.is_some()),
            "card {:?}, the run waits for a review for ever: {:?}",
            s.status(&task),
            run.run
        );
    }
    s.end();
}

/// H5: a give one machine's policy refuses goes to another machine that takes it.
#[test]
fn a_give_one_machine_refuses_goes_to_the_next_agent() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let mut s = Stand::new("policy", &format!("{HOLD}take\"\n"), both, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    let (gives, _) = s.sent();
    assert_eq!(gives.len(), 1);
    let first = gives[0].1.agent_id.clone();
    let before = s.run();
    s.hub.flow_give_answered(
        "p",
        &gives[0].1.dispatch_ref,
        &before,
        GiveAnswer::Refused(ErrorCode::FlowPolicyOff, "off".into()),
        s.now + 500,
    );
    for at in 1..20 {
        s.drive(at * 1_000);
    }
    let (next, _) = s.sent();
    assert!(
        next.iter().any(|(_, d)| d.agent_id != first),
        "refused by {first}, given to nobody else: {:?}",
        s.run().run.map(|r| r.paused)
    );
    s.end();
}

/// H6: a machine that cannot take a give yet does not keep it from an agent of the slot that can.
#[test]
fn a_give_one_machine_keeps_putting_off_goes_to_the_next_agent() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let mut s = Stand::new("putoff", &format!("{HOLD}take\"\n"), both, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    let mut asked = std::collections::BTreeSet::new();
    for at in 0..60 {
        s.drive(at * 1_000);
        for (_, d) in s.sent().0 {
            asked.insert(d.agent_id.clone());
            let before = s.run();
            s.hub.flow_give_answered(
                "p",
                &d.dispatch_ref,
                &before,
                GiveAnswer::Wait,
                s.now + at * 1_000,
            );
        }
    }
    assert_eq!(asked.len(), 2, "only {asked:?} was ever asked in a minute");
    s.end();
}

/// t-15962: a card goes to an agent of the slot that can start now before one in a turn or waiting for the person. With only such ones it
/// is given as if they were free, and an agent whose state is not known counts as free.
#[test]
fn a_give_goes_to_a_free_agent_before_one_in_a_turn() {
    use v::AgentState::{Blocked, Done, Idle, Unspecified, Working};
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let asked_first = |name: &str, agents: &[(&str, &str, u8)], states: &[v::AgentState]| {
        let mut s = Stand::new(name, &format!("{HOLD}take\"\n"), agents, false);
        for (k, ((node, agent, _), state)) in agents.iter().zip(states).enumerate() {
            s.hub.lock().view.apply(&Event {
                producer_id: (*node).into(),
                seq: 60 + k as u64,
                at_ms: s.now,
                body: Some(Body::AgentStateChanged(v::AgentStateChanged {
                    agent_id: (*agent).into(),
                    state: *state as i32,
                    reported: true,
                })),
            });
        }
        s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        let (gives, _) = s.sent();
        assert_eq!(gives.len(), 1, "{name}");
        let first = gives[0].1.agent_id.clone();
        s.end();
        first
    };
    // Whom the hub takes when both can start.
    let first = asked_first("both-free", both, &[Idle, Idle]);
    let (at, other) = if first == "d1" { (0, "d2") } else { (1, "d1") };
    for (name, busy) in [("working", Working), ("blocked", Blocked)] {
        for (word, free) in [("idle", Idle), ("done", Done), ("unknown", Unspecified)] {
            let mut states = [free, free];
            states[at] = busy;
            let name = format!("{name}-{word}");
            assert_eq!(asked_first(&name, both, &states), other, "{name}");
        }
        let all = format!("both-{name}");
        assert_eq!(asked_first(&all, both, &[busy, busy]), first, "{all}");
        let alone = format!("alone-{name}");
        assert_eq!(asked_first(&alone, &both[1..], &[busy]), "d2", "{alone}");
    }
    assert_eq!(
        asked_first("unknown", both, &[Unspecified, Unspecified]),
        first
    );
}

/// t-15962: free agents whose machines are not ready for a moment are asked once more, after 5 s, before those in a turn. That is one round
/// for the card, however many agents the slot has: one that stays away does not keep the give from one in a turn longer than that.
#[test]
fn a_free_agent_that_is_put_off_keeps_a_give_from_one_in_a_turn_for_one_round() {
    let two: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let three: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5), ("n1", "d3", 7)];
    for (name, agents, busy) in [
        ("one-one", two, &["d1"][..]),
        ("one-two", three, &["d1", "d3"]),
        ("two-one", three, &["d1"]),
    ] {
        let mut s = Stand::new(
            &format!("put-off-{name}"),
            &format!("{HOLD}take\"\n"),
            agents,
            false,
        );
        for (k, (node, agent, _)) in agents.iter().enumerate() {
            if !busy.contains(agent) {
                continue;
            }
            s.hub.lock().view.apply(&Event {
                producer_id: (*node).into(),
                seq: 60 + k as u64,
                at_ms: s.now,
                body: Some(Body::AgentStateChanged(v::AgentStateChanged {
                    agent_id: (*agent).into(),
                    state: v::AgentState::Working as i32,
                    reported: true,
                })),
            });
        }
        s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        // Ten looks a second, so that what is asked at once is seen in the same second.
        let mut asked = Vec::new();
        for tenth in 0..80 {
            s.drive(tenth * 100);
            for (_, d) in s.sent().0 {
                asked.push((tenth / 10, busy.contains(&d.agent_id.as_str())));
                let (before, now) = (s.run(), s.now + tenth * 100);
                s.hub
                    .flow_give_answered("p", &d.dispatch_ref, &before, GiveAnswer::Wait, now);
            }
        }
        let free = agents.len() - busy.len();
        let want: Vec<(u64, bool)> = std::iter::repeat_n((0, false), free)
            .chain(std::iter::repeat_n((5, false), free))
            .chain(std::iter::repeat_n((5, true), busy.len()))
            .collect();
        assert_eq!(asked[..want.len()], want, "{name}: {asked:?}");
        s.end();
    }
}

/// One agent of the slot is refused for good (a review is not for the author of the work), the other is busy: the run waits for the busy
/// one, asks the refused one no more, and never pauses.
#[test]
fn a_busy_agent_is_waited_for_when_the_other_one_is_refused() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let mut s = Stand::new("author", &format!("{HOLD}take\"\n"), both, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    let mut asked = std::collections::BTreeMap::<String, u32>::new();
    for at in 0..300 {
        s.drive(at * 1_000);
        for (_, d) in s.sent().0 {
            *asked.entry(d.agent_id.clone()).or_default() += 1;
            let answer = if d.agent_id == "d1" {
                GiveAnswer::Refused(ErrorCode::TaskNotOwner, String::new())
            } else {
                GiveAnswer::Wait
            };
            let (before, now) = (s.run(), s.now + at * 1_000);
            s.hub
                .flow_give_answered("p", &d.dispatch_ref, &before, answer, now);
        }
    }
    assert_eq!(s.run().run.and_then(|r| r.paused), None);
    assert_eq!(asked["d1"], 1);
    assert!(asked["d2"] >= 5, "{asked:?}");
    s.end();
}

/// The only agent of the slot is asked again after 5 s, 10 s, 20 s, 40 s and then each minute, not every 5 s for ever.
#[test]
fn an_agent_put_off_again_and_again_is_asked_less_and_less_often() {
    let mut s = Stand::new("often", &format!("{HOLD}take\"\n"), D2, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    let mut asked = Vec::new();
    for at in 0..300 {
        s.drive(at * 1_000);
        for (_, d) in s.sent().0 {
            asked.push(at);
            let before = s.run();
            let now = s.now + at * 1_000;
            s.hub
                .flow_give_answered("p", &d.dispatch_ref, &before, GiveAnswer::Wait, now);
        }
    }
    assert_eq!(asked, [0, 5, 15, 35, 75, 135, 195, 255]);
    s.end();
}

/// An agent whose plan limit is spent is no one to ask instead: the other one of the slot is asked again as seldom as if it were alone.
#[test]
fn an_agent_with_a_spent_plan_limit_does_not_hurry_the_other_one() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let mut s = Stand::new("spent-one", &format!("{HOLD}take\"\n"), both, false);
    crate::project_quota::save(
        s.hub.store(),
        &v::ProjectQuotaSettings {
            project_id: "p".into(),
            share: true,
            routes: vec!["n1/shell".into()],
            ..Default::default()
        },
    )
    .unwrap();
    let link = s.hub.router().register_with_capabilities(
        "n1",
        vec![
            "task.dispatch".to_string(),
            agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
            agora_protocol::handshake::QUOTA_ROUTES_V1.to_string(),
        ],
    );
    s.links[0] = link;
    s.hub.lock().view.apply(&Event {
        producer_id: "n1".into(),
        seq: 50,
        at_ms: s.now,
        body: Some(Body::QuotaRouteObserved(v::QuotaRouteObserved {
            kind: "shell".into(),
            window: "five_hour".into(),
            level: "exhausted".into(),
            resets_at_ms: s.now + 3_600_000,
            observed_at_ms: s.now,
            attribution: "default_login".into(),
            source: "statusline".into(),
            ..Default::default()
        })),
    });
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    let mut asked = Vec::new();
    for at in 0..80 {
        s.drive(at * 1_000);
        for (_, d) in s.sent().0 {
            asked.push((at, d.agent_id.clone()));
            let (before, now) = (s.run(), s.now + at * 1_000);
            s.hub
                .flow_give_answered("p", &d.dispatch_ref, &before, GiveAnswer::Wait, now);
        }
    }
    let d2 = |at| (at, "d2".to_string());
    assert_eq!(asked, [d2(0), d2(5), d2(15), d2(35), d2(75)]);
    s.end();
}

fn spent_notices(s: &mut Stand) -> Vec<String> {
    take_all(&s.hub, s.now);
    let mut got = Vec::new();
    for (_, rx) in &mut s.links {
        while let Ok(item) = rx.try_recv() {
            if let crate::router::ToNode::Command { request, .. } = item {
                if let Some(Cmd::MeshPost(p)) = request.command {
                    if p.from_agent == "flow" {
                        got.push(p.body);
                    }
                }
            }
        }
    }
    got
}

/// t-16032: the leader hears once for each new wait of a card on plan limits: never twice for the same wait, and again after the flow
/// is stopped and started again, started again, or replaced by another flow.
#[test]
fn a_new_plan_limit_wait_is_told_once_each_time() {
    let only: &[(&str, &str, u8)] = &[("n1", "d1", 3)];
    let mut s = Stand::new("spent-told", &format!("{HOLD}take\"\n"), only, false);
    crate::project_quota::save(
        s.hub.store(),
        &v::ProjectQuotaSettings {
            project_id: "p".into(),
            share: true,
            routes: vec!["n1/shell".into()],
            ..Default::default()
        },
    )
    .unwrap();
    let link = s.hub.router().register_with_capabilities(
        "n1",
        vec![
            "task.dispatch".to_string(),
            agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
            agora_protocol::handshake::QUOTA_ROUTES_V1.to_string(),
        ],
    );
    s.links[0] = link;
    s.hub.lock().view.apply(&Event {
        producer_id: "n1".into(),
        seq: 50,
        at_ms: s.now,
        body: Some(Body::QuotaRouteObserved(v::QuotaRouteObserved {
            kind: "shell".into(),
            window: "five_hour".into(),
            level: "exhausted".into(),
            resets_at_ms: s.now + 3_600_000,
            observed_at_ms: s.now,
            attribution: "default_login".into(),
            source: "statusline".into(),
            ..Default::default()
        })),
    });
    let task = s.add("First", v::TaskStage::Todo);
    let want = format!(
        "[flow triage] {}",
        agora_mesh::flow_drive::spent_notice(&task)
    );
    let base_flow = s.flow.clone();

    s.enable().unwrap();
    let sha1 = s.run().sha256;
    // Same wait twice: told once.
    s.drive(0);
    assert_eq!(spent_notices(&mut s), std::slice::from_ref(&want));
    s.drive(1_000);
    s.drive(60_000);
    assert!(spent_notices(&mut s).is_empty());

    // Stopped and started again with no pass in between: told once more.
    stop(&s, &sha1);
    s.enable().unwrap();
    s.drive(61_000);
    assert_eq!(spent_notices(&mut s), std::slice::from_ref(&want));
    s.drive(62_000);
    assert!(spent_notices(&mut s).is_empty());

    // Started again without stopping: told once more.
    s.enable().unwrap();
    s.drive(63_000);
    assert_eq!(spent_notices(&mut s), std::slice::from_ref(&want));
    s.drive(64_000);
    assert!(spent_notices(&mut s).is_empty());

    // Another flow on the same card: told once more.
    s.flow = [&base_flow[..], b"# other\n"].concat();
    s.enable().unwrap();
    s.drive(65_000);
    assert_eq!(spent_notices(&mut s), std::slice::from_ref(&want));
    s.drive(66_000);
    assert!(spent_notices(&mut s).is_empty());
    s.end();
}

/// Who was asked for a give is forgotten with its flow, however often the owner sets up another version of it.
#[test]
fn who_was_asked_is_kept_for_flows_in_force_only() {
    let mut s = Stand::new("asked", &format!("{HOLD}take\"\n"), D2, false);
    s.add("First", v::TaskStage::Todo);
    let text = s.flow.clone();
    for version in 0..4u64 {
        s.flow = [&text[..], format!("# {version}\n").as_bytes()].concat();
        s.enable().unwrap();
        s.drive(version * 100_000);
        assert_eq!(s.sent().0.len(), 1, "given by version {version}");
        assert_eq!(s.hub.flow_gives.asked_for(), [s.run().sha256]);
    }
    let sha256 = s.run().sha256;
    stop(&s, &sha256);
    s.drive(500_000);
    assert!(s.hub.flow_gives.asked_for().is_empty());
    s.end();
}

/// The owner's Stop of the flow `sha256`.
fn stop(s: &Stand, sha256: &[u8]) {
    let stop = v::CommandRequest {
        command: Some(Cmd::FlowStop(v::FlowStop {
            project_id: "p".into(),
            flow_sha256: sha256.to_vec(),
            task_id: String::new(),
        })),
        ..Default::default()
    };
    s.hub
        .shared_flow_command(&stop, "owner", s.now)
        .unwrap()
        .unwrap();
}

/// t-15713: the owner confirms the flow for another agent while a give is on its way: the agent the old pins named may not claim it any
/// more, and the next give goes to the one the new pins name. Confirmed twice, since only the first enable differs in the tasks counted.
#[test]
fn a_give_on_its_way_when_the_owner_confirms_for_another_agent_is_not_taken() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let mut s = Stand::new(
        "confirm-on-its-way",
        &format!("{HOLD}take\"\n"),
        both,
        false,
    );
    let task = s.add("First", v::TaskStage::Todo);
    s.confirm("n1", "d1", 3);
    s.drive(0);
    let _ = s.sent();
    s.confirm("n2", "d2", 5);
    let mut out = None;
    for at in 1..12 {
        s.drive(at * 1_000);
        out = out.or(s.sent().0.pop());
    }
    let (node, d) = &out.expect("a give under the second pins");
    assert_eq!((node.as_str(), d.agent_id.as_str()), ("n2", "d2"));
    let before = s.run();
    s.confirm("n1", "d1", 3);
    assert_eq!(s.run(), before, "the run does not tell the two apart");
    let claim = format!(r#"{{"task_id":"{task}"}}"#);
    let a = s.call_with(node, &d.agent_id, "task_claim", &claim, &d.dispatch_ref);
    assert!(!done(&a), "confirmed for another agent");
    s.hub
        .flow_give_answered("p", &d.dispatch_ref, &before, GiveAnswer::Wait, s.now);
    for at in 12..90 {
        s.drive(at * 1_000);
    }
    let (gives, _) = s.sent();
    let to: Vec<_> = gives
        .iter()
        .map(|(node, d)| (node.as_str(), d.agent_id.as_str()))
        .collect();
    assert_eq!(to.first(), Some(&("n1", "d1")), "{to:?}");
    assert!(!to.contains(&("n2", "d2")), "{to:?}");
    assert!(s.run().paused_why().is_empty());
    s.end();
}

/// t-15725: the person accepts the work while its review is on its way to an agent: the claim is refused and nobody holds the review.
#[test]
fn a_review_on_its_way_when_the_person_accepts_the_work_is_not_taken() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let rest = format!(
        "{HOLD}look\"\n\n[[steps]]\nid = \"look\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"read\"\n\n\
         [[steps]]\nid = \"read\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n"
    );
    let mut s = Stand::new("decided", &rest, both, true);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    let task = s.claimed();
    s.drive(1_000);
    let author = s.run().given_agent.unwrap();
    let (node, agent) = author.split_once('/').unwrap();
    let report = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
    assert!(done(&s.call(node, agent, "task_complete", &report)));
    for at in 2..12 {
        s.drive(at * 1_000);
        let Some((node, d)) = s.sent().0.pop() else {
            continue;
        };
        let before = s.run();
        let to_author = format!("{node}/{}", d.agent_id) == author;
        if !to_author {
            s.hub
                .task_review_decide(
                    "owner",
                    &v::TaskReviewDecide {
                        project_id: "p".into(),
                        task_id: task.clone(),
                        report_revision: 1,
                        decision: v::TaskReviewDecision::Accept as i32,
                        return_note: String::new(),
                    },
                    s.now + at * 1_000,
                )
                .unwrap();
        }
        let claim = format!(r#"{{"task_id":"{}"}}"#, d.task_id);
        let a = s.call_with(&node, &d.agent_id, "task_claim", &claim, &d.dispatch_ref);
        assert!(!done(&a), "to its author or too late");
        let (answer, now) = if to_author {
            let no = GiveAnswer::Refused(ErrorCode::TaskReviewerIsAuthor, String::new());
            (no, s.now + at * 1_000)
        } else {
            (GiveAnswer::Wait, s.now + at * 1_000)
        };
        s.hub
            .flow_give_answered("p", &d.dispatch_ref, &before, answer, now);
        if !to_author {
            s.drive(at * 1_000 + 60_000);
            assert!(s.sent().0.is_empty(), "nobody is asked again");
            assert!(s.run().task.is_none(), "the run read the decision");
            s.end();
            return;
        }
    }
    panic!("no review was given");
}

/// t-15712: the only agent that may review lets the review go without a word (its prompt did not reach it): it is asked again after 5, 10
/// and 20 seconds, not at every pass.
#[test]
fn a_review_left_without_a_word_goes_to_the_same_agent_after_a_while() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let rest = format!(
        "{HOLD}look\"\n\n[[steps]]\nid = \"look\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"read\"\n\n\
         [[steps]]\nid = \"read\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n"
    );
    let mut s = Stand::new("left", &rest, both, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    let task = s.claimed();
    s.drive(1_000);
    let author = s.run().given_agent.unwrap();
    let of = |agent: &str| -> (String, String) {
        let (node, agent) = agent.split_once('/').unwrap();
        (node.into(), agent.into())
    };
    let (node, agent) = of(&author);
    let report = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
    assert!(done(&s.call(&node, &agent, "task_complete", &report)));
    let mut given = Vec::new();
    for at in 2..60 {
        s.drive(at * 1_000);
        let sent = s.sent().0;
        for (node, d) in sent {
            let id = &d.task_id;
            let claim = format!(r#"{{"task_id":"{id}"}}"#);
            let before = s.run();
            let a = s.call_with(&node, &d.agent_id, "task_claim", &claim, &d.dispatch_ref);
            let now = s.now + at * 1_000;
            if format!("{node}/{}", d.agent_id) == author {
                assert!(!done(&a), "nobody reviews their own work");
                let no = GiveAnswer::Refused(ErrorCode::TaskReviewerIsAuthor, String::new());
                s.hub
                    .flow_give_answered("p", &d.dispatch_ref, &before, no, now);
                continue;
            }
            assert!(done(&a), "{:?}", a.verdict);
            given.push(at);
            s.hub
                .flow_give_answered("p", &d.dispatch_ref, &before, GiveAnswer::Done, now);
            assert!(s
                .hub
                .boards
                .release_for_test("p", id, &format!("{node}/{}", d.agent_id)));
        }
    }
    let waits: Vec<u64> = given.windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!(waits, [6, 11, 21], "given at {given:?}");
    s.end();
}

/// A flow whose first card is with an agent of `n1` or `n2`, and a second card to give: the stand, both cards, and that agent's machine
/// and id.
fn held(tag: &str) -> (Stand, String, String, String, String) {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let mut s = Stand::new(tag, &format!("{HOLD}take\"\n"), both, false);
    let card = s.add("First", v::TaskStage::Todo);
    let next = s.add("Second", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    assert_eq!(s.claimed(), card);
    s.drive(1_000);
    let holder = s.run().given_agent.unwrap();
    let (node, agent) = holder.split_once('/').unwrap();
    let (node, agent) = (node.to_string(), agent.to_string());
    (s, card, next, node, agent)
}

/// `node` says `bodies`, on a new link of its own.
fn say(s: &Stand, node: &str, bodies: Vec<Body>) {
    let support = Support {
        generations: vec![1],
        capabilities: vec![],
        required: vec![],
    };
    let mut link = crate::session::NodeSession::new(s.hub.store(), node, &support);
    let hello = v::Hello {
        role: v::Role::Node as i32,
        protocol_generations: vec![1],
        build: "t".into(),
        ..Default::default()
    };
    link.hello(&hello, 0).unwrap();
    link.resume(&v::Resume::default()).unwrap();
    let seq = crate::store::EventStore::acked(s.hub.store(), node).unwrap() + 1;
    for (i, body) in bodies.into_iter().enumerate() {
        s.hub
            .ingest(
                &mut link,
                &Event {
                    producer_id: node.into(),
                    seq: seq + i as u64,
                    at_ms: s.real,
                    body: Some(body),
                }
                .encode_to_vec(),
            )
            .unwrap();
    }
}

fn ended(agent: &str) -> Body {
    Body::AgentExited(v::AgentExited {
        agent_id: agent.into(),
        ..Default::default()
    })
}

fn online(node: &str, kept: &[(&str, u8)]) -> Body {
    Body::NodeOnline(v::NodeOnline {
        node_id: node.into(),
        hostname: "h".into(),
        os: "linux".into(),
        build: "b".into(),
        retained_agent_runs: kept
            .iter()
            .map(|(agent, first)| v::RetainedAgentRun {
                agent_id: agent.to_string(),
                run_id: vec![first + 100; 16],
            })
            .collect(),
        ..Default::default()
    })
}

/// t-15779: the developer's session ends with the card in its hands and nobody calls the board: the flow gives the card back itself, once,
/// tells the leader once, and gives the next one to the other developer.
#[test]
fn an_agent_that_ends_leaves_its_card_without_a_call() {
    let (mut s, card, next, node, agent) = held("ended");
    say(&s, &node, vec![ended(&agent)]);
    let said = |s: &Stand| {
        let events = s.hub.store().events_after(0, 100_000).unwrap();
        let about = |e: &&crate::store::StoredEvent| match Event::decode(e.payload.as_slice())
            .unwrap()
            .body
        {
            Some(Body::TaskChanged(c)) => c.task_id == card,
            Some(Body::TaskHistoryRecorded(h)) => h.task_id == card,
            _ => false,
        };
        events.iter().filter(about).count()
    };
    s.drive(2_000);
    let not_yet = "the machine's link is new to this hub: it may still say more";
    assert_eq!(s.status(&card), TaskStatus::Claimed, "{not_yet}");
    s.drive(31_000);
    assert_eq!(s.status(&card), TaskStatus::Open);
    s.drive(32_000);
    let (gives, _) = s.sent();
    assert_eq!(gives.len(), 1);
    assert_eq!(gives[0].1.task_id, next);
    assert_ne!((&gives[0].0, &gives[0].1.agent_id), (&node, &agent));
    let quiet = said(&s);
    s.drive(33_000);
    s.drive(34_000);
    assert_eq!(said(&s), quiet, "said once");
    s.end();
}

/// t-15779: an agent that is only gone for a while keeps its card: its machine is away (also when it had ended: the machine is heard
/// first), its machine started again and kept it, or it is paused. One that ended by itself gives it back, also when mail resumes it.
#[test]
fn an_agent_that_comes_back_keeps_its_card_in_a_flow() {
    let first = |agent: &str| if agent == "d1" { 3 } else { 5 };
    let stays = |s: &Stand, card: &str, what: &str| {
        for at in [2, 31, 62, 63] {
            s.drive(at * 1_000);
            assert_eq!(s.status(card), TaskStatus::Claimed, "{what}");
        }
    };
    let away = |node: &str| {
        Body::NodeOffline(v::NodeOffline {
            node_id: node.into(),
        })
    };

    let (s, card, _, node, agent) = held("away");
    say(&s, &node, vec![away(&node)]);
    stays(&s, &card, "the machine is away");
    say(&s, &node, vec![ended(&agent)]);
    stays(&s, &card, "ended, its machine away");
    let _link = s.hub.node_link_opened(&node, Vec::new(), s.now + 63_500);
    s.drive(64_000);
    s.drive(93_000);
    assert_eq!(s.status(&card), TaskStatus::Claimed, "back just now");
    s.drive(94_000);
    assert_eq!(s.status(&card), TaskStatus::Open, "heard");
    s.end();

    let (s, card, _, node, agent) = held("again");
    say(&s, &node, vec![online(&node, &[(&agent, first(&agent))])]);
    stays(&s, &card, "its machine started again");
    say(&s, &node, vec![started(&node, &agent, first(&agent))]);
    stays(&s, &card, "and it goes on");
    s.end();

    let (s, card, _, node, agent) = held("paused");
    let paused = Body::AgentExited(v::AgentExited {
        agent_id: agent.clone(),
        restartable: true,
        resumable: true,
        paused: true,
        pause_id: "pause-1".into(),
        ..Default::default()
    });
    say(&s, &node, vec![paused]);
    stays(&s, &card, "paused");
    s.end();

    let (s, card, _, node, agent) = held("mail");
    let mail = Body::AgentReachChanged(v::AgentReachChanged {
        agent_id: agent.clone(),
        reach: "resume".into(),
        ..Default::default()
    });
    say(&s, &node, vec![ended(&agent), mail]);
    s.drive(31_000);
    let given_back = "its run ended, as at a board call";
    assert_eq!(s.status(&card), TaskStatus::Open, "{given_back}");
    s.end();
}

/// t-15779: a machine that has more to say than fits in [`LINK_SETTLED_MS`] is judged by what came so far. Each history is cut after every
/// event and judged there: only a card the whole history gives back too is ever given back early.
#[test]
fn a_machine_judged_before_it_has_said_all_gives_back_no_other_card() {
    type History = fn(&str, &str, u8) -> Vec<Body>;
    fn new_run(node: &str, agent: &str, first: u8) -> Body {
        let Body::AgentStarted(mut start) = started(node, agent, first) else {
            unreachable!("a start")
        };
        start.run_id = vec![first + 150; 16];
        Body::AgentStarted(start)
    }
    fn resume_word(agent: &str) -> Body {
        Body::AgentReachChanged(v::AgentReachChanged {
            agent_id: agent.into(),
            reach: "resume".into(),
            ..Default::default()
        })
    }
    fn paused(agent: &str) -> Body {
        Body::AgentExited(v::AgentExited {
            agent_id: agent.into(),
            restartable: true,
            resumable: true,
            paused: true,
            pause_id: "pause-1".into(),
            ..Default::default()
        })
    }
    let histories: [(&str, bool, History); 8] = [
        ("exit", false, |_, a, _| vec![ended(a)]),
        ("exit-new-run", false, |n, a, f| {
            vec![ended(a), new_run(n, a, f)]
        }),
        ("exit-resumed", false, |n, a, f| {
            vec![ended(a), resume_word(a), new_run(n, a, f)]
        }),
        ("restart-kept", true, |n, a, f| {
            vec![online(n, &[(a, f)]), started(n, a, f)]
        }),
        ("restart-kept-exit", false, |n, a, f| {
            vec![online(n, &[(a, f)]), started(n, a, f), ended(a)]
        }),
        ("restart-lost", false, |n, a, f| {
            vec![online(n, &[]), new_run(n, a, f)]
        }),
        ("paused", true, |n, a, f| vec![paused(a), new_run(n, a, f)]),
        ("paused-restart", true, |n, a, f| {
            vec![paused(a), online(n, &[]), new_run(n, a, f)]
        }),
    ];
    for (name, stays, history) in histories {
        for cut in 0.. {
            let (s, card, _, node, agent) = held(&format!("late-{name}-{cut}"));
            let first = if agent == "d1" { 3 } else { 5 };
            let mut said = history(&node, &agent, first);
            if cut > said.len() {
                s.end();
                break;
            }
            let later = said.split_off(cut);
            say(&s, &node, said);
            s.drive(31_000);
            let early = s.status(&card);
            say(&s, &node, later);
            s.drive(62_000);
            let expected = if stays {
                TaskStatus::Claimed
            } else {
                TaskStatus::Open
            };
            assert_eq!(
                s.status(&card),
                expected,
                "{name}, all said, judged at {cut}"
            );
            if stays {
                assert_eq!(early, TaskStatus::Claimed, "{name}, judged at {cut}");
            }
            s.end();
        }
    }
}

/// t-15781: the person decides the work while its reviewer has the review: the run goes on in that pass, the reviewer keeps the card,
/// and its late no closes the card and moves nothing.
#[test]
fn work_decided_under_its_review_goes_on_at_once() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let rest = format!(
        "{HOLD}look\"\n\n[[steps]]\nid = \"look\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"read\"\n\n\
         [[steps]]\nid = \"read\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n"
    );
    for decision in [v::TaskReviewDecision::Accept, v::TaskReviewDecision::Return] {
        let mut s = Stand::new(&format!("under-{decision:?}"), &rest, both, true);
        s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        let task = s.claimed();
        s.drive(1_000);
        let author = s.run().given_agent.unwrap();
        let (node, agent) = author.split_once('/').unwrap();
        let report = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
        assert!(done(&s.call(node, agent, "task_complete", &report)));
        let mut held = None;
        for at in 2..12 {
            s.drive(at * 1_000);
            let Some((node, d)) = s.sent().0.pop() else {
                continue;
            };
            let before = s.run();
            let claim = format!(r#"{{"task_id":"{}"}}"#, d.task_id);
            let a = s.call_with(&node, &d.agent_id, "task_claim", &claim, &d.dispatch_ref);
            let answer = if done(&a) {
                GiveAnswer::Done
            } else {
                GiveAnswer::Refused(ErrorCode::TaskReviewerIsAuthor, String::new())
            };
            let now = s.now + at * 1_000;
            s.hub
                .flow_give_answered("p", &d.dispatch_ref, &before, answer, now);
            if done(&a) {
                held = Some((node, d.agent_id, d.task_id));
                break;
            }
        }
        let (node, agent, review_card) = held.expect("a review was given");
        s.drive(20_000);
        assert_eq!(s.run().review_task.as_deref(), Some(review_card.as_str()));
        review(&s, &task, decision);
        s.drive(21_000);
        // t-17069: a returned card lies in the Backlog, so no flow takes it again.
        let on = |s: &Stand| s.run().review_task.is_none() && s.run().task.is_none();
        assert!(on(&s), "{decision:?}: the run went on");
        let card = |s: &Stand| s.hub.boards.board_task("p", &review_card).unwrap();
        assert_eq!(card(&s).status, agora_mesh::broker::TaskStatus::Claimed);
        let no = format!(r#"{{"task_id":"{review_card}","reason":"not good"}}"#);
        assert!(done(&s.call(&node, &agent, "task_release", &no)));
        assert!(card(&s).fields.unwrap().archived, "nobody needs it");
        s.drive(22_000);
        assert!(on(&s) && s.run().paused_why().is_empty());
        s.end();
    }
}

/// While the agent that left the review waits for its next turn, it is no one to ask instead: the other one, which cannot take it yet, is
/// asked again after its own pause, not at every pass.
#[test]
fn an_agent_held_back_from_a_review_does_not_hurry_the_other_one() {
    let three: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n1", "d3", 7), ("n2", "d2", 5)];
    let rest = format!(
        "{HOLD}look\"\n\n[[steps]]\nid = \"look\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"read\"\n\n\
         [[steps]]\nid = \"read\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n"
    );
    let mut s = Stand::new("left-two", &rest, three, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    let task = s.claimed();
    s.drive(1_000);
    let author = s.run().given_agent.unwrap();
    let (node, agent) = author.split_once('/').unwrap();
    let report = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
    assert!(done(&s.call(node, agent, "task_complete", &report)));
    // Of the two others, the first one asked takes the review and lets it go without a word; the other one is busy all along.
    let (mut left, mut author_at, mut busy) = (String::new(), 0, Vec::new());
    for at in 2..30 {
        s.drive(at * 1_000);
        for (node, d) in s.sent().0 {
            let (id, before) = (format!("{node}/{}", d.agent_id), s.run());
            let now = s.now + at * 1_000;
            let answer = if id == author {
                author_at = at;
                GiveAnswer::Refused(ErrorCode::TaskReviewerIsAuthor, String::new())
            } else if left.is_empty() {
                let claim = format!(r#"{{"task_id":"{}"}}"#, d.task_id);
                let a = s.call_with(&node, &d.agent_id, "task_claim", &claim, &d.dispatch_ref);
                assert!(done(&a), "{:?}", a.verdict);
                left = id.clone();
                GiveAnswer::Done
            } else {
                if id != left {
                    busy.push(at);
                }
                GiveAnswer::Wait
            };
            let gone = answer == GiveAnswer::Done;
            s.hub
                .flow_give_answered("p", &d.dispatch_ref, &before, answer, now);
            if gone {
                assert!(s.hub.boards.release_for_test("p", &d.task_id, &id));
            }
        }
    }
    // The author is asked once more for the review given again, and refuses. From then on the other one is alone: asked, then left in
    // peace for its five seconds, while the one that left the review is still held back.
    let alone: Vec<u64> = busy
        .iter()
        .copied()
        .filter(|at| (author_at..author_at + 5).contains(at))
        .collect();
    assert_eq!(alone.len(), 1, "asked at {busy:?}, author at {author_at}");
    s.end();
}

/// H7: `take` from To do takes a card of To do, never one of the Backlog.
#[test]
fn take_from_to_do_leaves_the_backlog_alone() {
    let mut s = Stand::new("backlog", &format!("{HOLD}take\"\n"), D2, false);
    s.add("Some day", v::TaskStage::Unspecified);
    let next = s.add("Next", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    let (gives, _) = s.sent();
    assert_eq!(
        gives.iter().map(|(_, d)| &d.task_id).collect::<Vec<_>>(),
        [&next]
    );
    s.end();
}

/// H8: a flow paused at its budget can be stopped by its name, as an enabled one.
#[test]
fn a_flow_paused_at_its_budget_can_be_stopped() {
    let s = Stand::new("budget", &format!("{HOLD}take\"\n"), D2, false);
    s.enable().unwrap();
    let (kept, mut flow) = s.hub.boards.flow("p").unwrap();
    flow.run.state = FlowState::BudgetSpent;
    s.hub.boards.set_flow("p", Some(flow));
    let stopped = s
        .hub
        .shared_flow_command(
            &v::CommandRequest {
                command: Some(Cmd::FlowStop(v::FlowStop {
                    project_id: "p".into(),
                    flow_sha256: kept.sha256.to_vec(),
                    task_id: String::new(),
                })),
                ..Default::default()
            },
            "owner",
            s.now,
        )
        .unwrap();
    assert!(stopped.is_ok(), "{stopped:?}");
    s.end();
}

/// The board's row of the hub's database, as a standby copy may still hold it when the hub dies: older than the events beside it.
fn board_rows(s: &Stand) -> Vec<(String, Vec<u8>)> {
    let db = rusqlite::Connection::open(s.dir.join("hub.db")).unwrap();
    let mut st = db
        .prepare("SELECT key, value FROM settings WHERE key LIKE 'board%'")
        .unwrap();
    let rows = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    rows
}

/// What the log says beside the board as it is stored now.
fn logged(s: &Stand, g: &Inner) -> flows::LoggedFlows {
    let stored = crate::store::EventStore::setting(s.hub.store(), "board.p").unwrap();
    s.hub.logged_flows(g, "p", stored.as_deref())
}

/// The hub started again, its board as `rows` say (`None`: as it was stored last).
fn again(s: &mut Stand, rows: Option<Vec<(String, Vec<u8>)>>) {
    s.links.clear();
    // The hub that ran ends before its rows are changed.
    s.hub = Hub::open(SqliteStore::open(&s.dir.join("none.db")).unwrap()).unwrap();
    if let Some(rows) = rows {
        let db = rusqlite::Connection::open(s.dir.join("hub.db")).unwrap();
        db.execute("DELETE FROM settings WHERE key LIKE 'board%'", [])
            .unwrap();
        for (key, value) in rows {
            db.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)",
                rusqlite::params![key, value],
            )
            .unwrap();
        }
    }
    s.hub = Hub::open(SqliteStore::open(&s.dir.join("hub.db")).unwrap()).unwrap();
    // The hub loads the boards of its flows as it starts; machines come when they come.
    let _ = s.hub.load_enabled_flow_boards(s.now + 3_000);
    s.connect();
}

/// t-15811: a card made in the seconds between the copy of the board and the hub's end is in the log alone. Whoever makes the next card
/// (an agent, a person, a GitHub investigation, a flow's review), it never takes that card's number, row and history.
#[test]
fn a_new_card_after_a_takeover_never_takes_a_number_the_log_gave_out() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let rest = format!(
        "{HOLD}look\"\n\n[[steps]]\nid = \"look\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"read\"\n\n\
         [[steps]]\nid = \"read\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n"
    );
    for way in ["agent", "person", "github", "flow"] {
        let mut s = Stand::new(&format!("number-{way}"), &rest, both, false);
        s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        let task = s.claimed();
        s.drive(1_000);
        let author = s.run().given_agent.unwrap();
        let (node, agent) = author.split_once('/').unwrap();
        let report = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
        assert!(done(&s.call(node, agent, "task_complete", &report)));
        let rows = board_rows(&s);
        assert!(done(&s.call(
            "n1",
            "d1",
            "task_create",
            r#"{"title":"Lost"}"#
        )));
        let titled = |s: &Stand, title: &str| -> Vec<String> {
            let view = s.hub.view().0;
            let of = view.tasks.iter().filter(|(_, t)| t.title == title);
            of.map(|(key, _)| key.clone()).collect()
        };
        let lost = titled(&s, "Lost");
        assert_eq!(lost.len(), 1);
        again(&mut s, Some(rows));
        let before = s.hub.view().0.tasks.len();
        match way {
            "agent" => {
                let made = s.call("n1", "d1", "task_create", r#"{"title":"Next"}"#);
                assert!(done(&made), "{:?}", made.verdict);
            }
            "person" => {
                s.add("Next", v::TaskStage::Todo);
            }
            "github" => {
                let view = s.hub.view().0;
                let (id, _) = s
                    .hub
                    .boards
                    .github_investigation(&view, "p", "owner/repo#7", "https://github.com/x")
                    .unwrap();
                assert_ne!(vec![format!("p/{id}")], lost);
                s.end();
                continue;
            }
            _ => {
                s.enable().unwrap();
                for at in 5..40 {
                    s.drive(at * 1_000);
                }
                assert!(s.run().review_task.is_some(), "the flow made its review");
            }
        }
        assert_eq!(
            titled(&s, "Lost"),
            lost,
            "{way}: the lost card keeps its row"
        );
        assert_eq!(s.hub.view().0.tasks.len(), before + 1, "{way}");
        s.end();
    }
}

/// A takeover from a copy whose events know of a claim and whose board does not: the flow does not give the card a second time.
#[test]
fn a_copy_whose_board_is_behind_its_events_gives_no_card_twice() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let mut s = Stand::new("behind", &format!("{HOLD}take\"\n"), both, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    let rows = board_rows(&s);
    s.drive(0);
    let task = s.claimed();
    again(&mut s, Some(rows));
    for at in 4..30 {
        s.drive(at * 1_000);
    }
    let (gives, _) = s.sent();
    assert!(gives.is_empty(), "given again: {gives:?}");
    assert_ne!(s.run().state, FlowState::Enabled, "it waits for its owner");
    // t-18379: the copy was taken before the give, so the run it keeps has no card; the card only the log says is held is not given again
    // when its owner sets the flow up again, and the leader was told its name at the load.
    let told = s.hub.take_notice_sends();
    assert!(
        told.iter()
            .flat_map(|send| &send.owed)
            .any(|o| o.notice.to.as_str() == "lead" && o.notice.text.contains(&task)),
        "the leader is told which card"
    );
    s.enable().unwrap();
    for at in 40..70 {
        s.drive(at * 1_000);
    }
    assert!(
        s.sent().0.is_empty(),
        "given again after the owner's enable"
    );
    s.end();
}

/// What happened after the copy may leave no open card to compare: the card given was done and archived, deleted, or its owner put it back in
/// the Backlog. The older board still shows it in To do, and it is given to nobody.
#[test]
fn a_copy_that_missed_the_end_of_its_card_does_not_give_it_again() {
    type Then = fn(&mut Stand, &str);
    let cases: [(&str, Then); 3] = [
        ("behind-archived", |s, task| {
            s.drive(0);
            s.claimed();
            report(s, task);
            s.drive(1_000);
            archive(s, task);
        }),
        ("behind-fields", |s, task| {
            let change = v::board_edit::Edit::Change(v::BoardTaskChange {
                task_id: task.into(),
                title: Some("Not now".into()),
                stage: Some(v::TaskStage::Unspecified as i32),
                ..Default::default()
            });
            board_edit(s, change);
        }),
        ("behind-archived-unworked", |s, task| archive(s, task)),
    ];
    for (tag, then) in cases {
        let mut s = Stand::new(tag, &format!("{HOLD}take\"\n"), D2, false);
        let task = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        let rows = board_rows(&s);
        then(&mut s, &task);
        again(&mut s, Some(rows));
        for at in 4..30 {
            s.drive(at * 1_000);
        }
        assert!(s.sent().0.is_empty(), "{tag}: given again");
        assert_eq!(s.run().state, FlowState::Stopped, "{tag}");
        s.end();
    }
}

/// The verdict on an older board is stored together with whatever its load stores first (here a word to two agents about a lease), or not
/// at all: a hub that dies in between judges it again.
#[test]
fn an_older_board_is_never_stored_as_a_new_one_before_it_is_judged() {
    let mut s = Stand::new("behind-notice", &format!("{HOLD}take\"\n"), D2, false);
    let task = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    let stored = crate::store::EventStore::setting(s.hub.store(), "board.p").unwrap();
    let mut copy: serde_json::Value = serde_json::from_slice(&stored.unwrap()).unwrap();
    let ends = s.now + 3_600_000;
    copy["leases"] = serde_json::json!([
        {"path": "Src/\u{3a3}.rs", "holder": "n1/d1", "expires_at_ms": ends},
        {"path": "src/\u{3c2}.rs", "holder": "n2/d2", "expires_at_ms": ends + 100}
    ]);
    s.drive(0);
    s.claimed();
    report(&s, &task);
    s.drive(1_000);
    // Of the board, the store takes one write more, then none.
    let other = rusqlite::Connection::open(s.dir.join("hub.db")).unwrap();
    s.links.clear();
    s.hub = Hub::open(SqliteStore::open(&s.dir.join("none.db")).unwrap()).unwrap();
    other
        .execute("DELETE FROM settings WHERE key LIKE 'board%'", [])
        .unwrap();
    let copy = copy.to_string();
    let store = SqliteStore::open(&s.dir.join("hub.db")).unwrap();
    crate::store::EventStore::set_setting(&store, "board.p", copy.as_bytes()).unwrap();
    drop(store);
    other
        .execute_batch(
            "CREATE TABLE board_writes (n INTEGER);
             CREATE TRIGGER counted AFTER UPDATE ON settings WHEN NEW.key = 'board.p' BEGIN INSERT INTO board_writes VALUES (1); END;
             CREATE TRIGGER one_only BEFORE UPDATE ON settings
             WHEN NEW.key = 'board.p' AND (SELECT count(*) FROM board_writes) > 0 BEGIN SELECT RAISE(ABORT, 'full'); END;",
        )
        .unwrap();
    s.hub = Hub::open(SqliteStore::open(&s.dir.join("hub.db")).unwrap()).unwrap();
    let _ = s.hub.load_enabled_flow_boards(s.now + 3_000);
    let writes: u32 = other
        .query_row("SELECT count(*) FROM board_writes", [], |r| r.get(0))
        .unwrap();
    assert_eq!(writes, 1, "the load stored the board");
    other
        .execute_batch("DROP TRIGGER one_only; DROP TRIGGER counted;")
        .unwrap();
    drop(other);
    again(&mut s, None);
    // No flow in force any more: its board is loaded by an agent's call.
    let _ = s.call("n2", "lead", "task_list", "{}");
    for at in 4..30 {
        s.drive(at * 1_000);
    }
    assert!(s.sent().0.is_empty(), "given again");
    assert_eq!(s.run().state, FlowState::Stopped);
    s.end();
}

/// The same with a check that was sent within those seconds: it is not run twice.
#[test]
fn a_copy_whose_board_is_behind_its_events_runs_no_check_twice() {
    let mut s = Stand::new("behind-check", &format!("{HOLD}{CHECK}"), D2, false);
    let task = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    s.claimed();
    s.drive(1_000);
    let rows = board_rows(&s);
    assert!(done(&s.call(
        "n2",
        "d2",
        "task_complete",
        &format!(r#"{{"task_id":"{task}","summary":"done"}}"#)
    )));
    s.drive(2_000);
    assert_eq!(s.sent().1.len(), 1);
    again(&mut s, Some(rows));
    for at in 4..30 {
        s.drive(at * 1_000);
    }
    let (gives, checks) = s.sent();
    assert!(
        gives.is_empty() && checks.is_empty(),
        "{gives:?} {checks:?}"
    );
    let notices = s.hub.take_notice_sends();
    assert!(notices.iter().flat_map(|send| &send.owed).any(|o| {
        o.notice.to.as_str() == "lead" && o.notice.text.contains("hub was taken over")
    }));
    assert_eq!(s.run().paused_why(), "stopped");
    assert_eq!(
        s.run().run.and_then(|r| r.paused),
        Some(agora_core::flow_run::Pause::Inconsistent)
    );
    s.end();
}

/// The owner's Stop in those seconds holds: a flow the log shows stopped does not run again.
#[test]
fn a_copy_whose_board_missed_the_owners_stop_keeps_the_flow_stopped() {
    let mut s = Stand::new("behind-stop", &format!("{HOLD}take\"\n"), D2, false);
    s.enable().unwrap();
    s.add("First", v::TaskStage::Todo);
    let rows = board_rows(&s);
    let (kept, _) = s.hub.boards.flow("p").unwrap();
    s.hub
        .shared_flow_command(
            &v::CommandRequest {
                command: Some(Cmd::FlowStop(v::FlowStop {
                    project_id: "p".into(),
                    flow_sha256: kept.sha256.to_vec(),
                    task_id: String::new(),
                })),
                ..Default::default()
            },
            "owner",
            s.now,
        )
        .unwrap()
        .unwrap();
    again(&mut s, Some(rows));
    // No flow in force in the log: its board is loaded by an agent's call.
    let _ = s.call("n2", "lead", "task_list", "{}");
    for at in 4..30 {
        s.drive(at * 1_000);
    }
    assert!(s.sent().0.is_empty());
    assert_eq!(s.run().state, FlowState::Stopped);
    s.end();
}

/// A hub that only stopped goes on as it stood: with a big board, a card in an agent's hands, and an event of a kind it does not know.
#[test]
fn a_plain_restart_never_pauses_a_flow() {
    let mut s = Stand::new("plain", &format!("{HOLD}take\"\n"), D2, false);
    let task = s.add("First", v::TaskStage::Todo);
    // Before the flow, over the hour that a board takes for so many.
    let now = s.now;
    for n in 1..1_000u64 {
        s.now = now + n * 2_100;
        s.add(&format!("Some day {n}"), v::TaskStage::Unspecified);
    }
    s.now = now;
    s.enable().unwrap();
    s.drive(0);
    s.claimed();
    s.drive(1_000);
    {
        // A newer hub's event: its body is a field this build does not know.
        let mut unknown = Event {
            producer_id: "n1".into(),
            seq: 4,
            at_ms: 4,
            body: None,
        }
        .encode_to_vec();
        unknown.extend([0xfa, 0xff, 0x01, 0x00]);
        crate::store::EventStore::append(s.hub.store(), "n1", 4, 4, &unknown).unwrap();
    }
    let looked = {
        let g = s.hub.lock();
        let at = std::time::Instant::now();
        let logged = logged(&s, &g);
        assert!(logged.comparable && !logged.later);
        at.elapsed()
    };
    eprintln!("the look at a board of 1,000 cards: {looked:?}");
    again(&mut s, None);
    s.drive(4_000);
    let run = s.run();
    assert_eq!(run.state, FlowState::Enabled);
    assert_eq!(run.run.and_then(|r| r.paused), None);
    assert_eq!(
        s.status(&task),
        TaskStatus::Claimed,
        "{:?}",
        s.hub.boards.board_task("p", &task).unwrap()
    );
    s.end();
}

/// A restart after each thing that can happen to a card or its flow finds the log and the board of one mind, and changes nothing.
/// (Every hub any test of this crate ends is looked at the same way: `Hub`'s `Drop` in tests.)
#[test]
fn a_restart_after_anything_that_can_happen_pauses_no_flow() {
    type Then = fn(&mut Stand, &str);
    let cases: [(&str, bool, Then); 9] = [
        ("claimed", false, |_, _| {}),
        ("reported", false, |s, task| {
            report(s, task);
        }),
        ("next", false, |s, task| {
            report(s, task);
            s.drive(1_000);
            assert_ne!(s.claimed(), task);
        }),
        ("given-back", false, |s, task| {
            let args = format!(r#"{{"task_id":"{task}","reason":"cannot"}}"#);
            assert!(done(&s.call("n2", "d2", "task_release", &args)));
            s.drive(1_000);
        }),
        ("checkpoint", false, |s, task| {
            let args = format!(
                r#"{{"task_id":"{task}","summary":"half","commits":["0123456789abcdef0123456789abcdef01234567"],"branch":"work"}}"#
            );
            assert!(done(&s.call("n2", "d2", "task_checkpoint", &args)));
        }),
        ("archived", false, |s, task| {
            report(s, task);
            s.drive(1_000);
            archive(s, task);
        }),
        ("changed", false, |s, _| {
            let other = s.add("Third", v::TaskStage::Todo);
            let change = v::board_edit::Edit::Change(v::BoardTaskChange {
                task_id: other,
                title: Some("Third, anew".into()),
                ..Default::default()
            });
            board_edit(s, change);
        }),
        ("accepted", true, |s, task| {
            report(s, task);
            s.drive(1_000);
            review(s, task, v::TaskReviewDecision::Accept);
        }),
        ("returned", true, |s, task| {
            report(s, task);
            s.drive(1_000);
            review(s, task, v::TaskReviewDecision::Return);
        }),
    ];
    for (tag, with_review, then) in cases {
        let mut s = Stand::new(tag, &format!("{HOLD}take\"\n"), D2, with_review);
        s.add("First", v::TaskStage::Todo);
        s.add("Second", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        let task = s.claimed();
        then(&mut s, &task);
        let logged = logged(&s, &s.hub.lock());
        assert!(logged.comparable && !logged.later, "{tag}");
        let (was, status) = (s.run(), s.status(&task));
        again(&mut s, None);
        assert_eq!(s.run(), was, "{tag}");
        assert_eq!(s.status(&task), status, "{tag}");
        assert_eq!(s.run().state, FlowState::Enabled, "{tag}");
        s.end();
    }
}

/// The report of `task` by its agent.
fn report(s: &Stand, task: &str) {
    let args = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
    assert!(done(&s.call("n2", "d2", "task_complete", &args)));
}

/// The owner's edit of the board `s`.
fn board_edit(s: &Stand, edit: v::board_edit::Edit) {
    let edit = v::BoardEdit {
        project_id: "p".into(),
        edit: Some(edit),
    };
    s.hub.board_edit("owner", edit, s.now).unwrap();
}

fn archive(s: &Stand, task: &str) {
    let archive = v::board_edit::Edit::Archive(v::BoardTaskArchive {
        task_id: task.into(),
        archived: true,
    });
    board_edit(s, archive);
}

/// The owner's decision of the first report of `task`.
fn review(s: &Stand, task: &str, decision: v::TaskReviewDecision) {
    let decide = v::TaskReviewDecide {
        project_id: "p".into(),
        task_id: task.into(),
        report_revision: 1,
        decision: decision as i32,
        return_note: String::new(),
    };
    s.hub.task_review_decide("owner", &decide, s.now).unwrap();
}

/// A board that does not say what it was stored with (an older hub's), or one whose log ends before it, is not held against its flows.
#[test]
fn a_board_that_cannot_be_compared_pauses_nothing() {
    for (tag, stored_with) in [("older", None), ("cut", Some(1_000_000u64))] {
        let mut s = Stand::new(tag, &format!("{HOLD}take\"\n"), D2, false);
        s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        s.claimed();
        s.links.clear();
        s.hub = Hub::open(SqliteStore::open(&s.dir.join("hub.db")).unwrap()).unwrap();
        {
            let store = s.hub.store();
            let bytes = crate::store::EventStore::setting(store, "board.p")
                .unwrap()
                .unwrap();
            let mut board: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            let board = board.as_object_mut().unwrap();
            assert!(board.remove("hub_seq").is_some());
            if let Some(seq) = stored_with {
                board.insert("hub_seq".into(), seq.into());
            }
            crate::store::EventStore::set_setting(
                store,
                "board.p",
                serde_json::to_string(board).unwrap().as_bytes(),
            )
            .unwrap();
            assert!(!logged(&s, &s.hub.lock()).comparable, "{tag}");
        }
        again(&mut s, None);
        s.drive(4_000);
        assert_eq!(s.run().state, FlowState::Enabled, "{tag}");
        assert_eq!(s.run().run.and_then(|r| r.paused), None, "{tag}");
        s.end();
    }
}

/// A flow whose signing device was taken away does not stand enabled and silent.
#[test]
fn a_flow_whose_device_was_revoked_stops_and_says_so() {
    let mut s = Stand::new("revoked", &format!("{HOLD}take\"\n"), D2, false);
    s.enable().unwrap();
    s.add("First", v::TaskStage::Todo);
    s.hub
        .store()
        .lock()
        .unwrap()
        .execute("UPDATE user_devices SET revoked_ms = 1", [])
        .unwrap();
    s.drive(0);
    assert_eq!(s.run().state, FlowState::Stopped);
    assert!(s.hub.view().0.flows.is_empty(), "the window is told");
    let told: usize = s
        .links
        .iter_mut()
        .map(|(_, rx)| {
            std::iter::from_fn(|| rx.try_recv().ok())
                .filter(|item| {
                    matches!(item, crate::router::ToNode::Command { request, .. }
                        if matches!(&request.command, Some(Cmd::MeshPost(p)) if p.body.contains("not trusted any more")))
                })
                .count()
        })
        .sum();
    assert_eq!(told, 1, "the leader is told once");
    s.end();
}

/// A clock set back an hour does not hold a give back for that hour.
#[test]
fn a_clock_set_back_does_not_hold_a_give_for_as_long() {
    let mut s = Stand::new("clock", &format!("{HOLD}take\"\n"), D2, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.now += 600_000;
    s.drive(0);
    let (gives, _) = s.sent();
    let before = s.run();
    s.hub.flow_give_answered(
        "p",
        &gives[0].1.dispatch_ref,
        &before,
        GiveAnswer::Wait,
        s.now,
    );
    s.now -= 600_000;
    s.drive(0);
    assert_eq!(s.sent().0.len(), 1, "given again");
    s.end();
}

/// A run that already stands at a review step on a board whose Review went off some other way pauses instead of waiting for good.
#[test]
fn a_run_that_asks_for_a_review_on_a_board_without_one_pauses() {
    // Of two steps that ask, the run stands at the second one: the first is on the way it did not take.
    let ask = |id: &str| {
        format!("\n\n[[steps]]\nid = \"{id}\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"")
    };
    let one = format!("{HOLD}review\"{}\n", ask("review"));
    let two = format!(
        "hold\"\n\n[[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"second\"\ngiven_back = \"review\"{}{}\n",
        ask("review"),
        ask("second")
    );
    for (tag, rest) in [("review-gone", one), ("review-gone-second", two)] {
        review_gone(tag, &rest);
    }
}

fn review_gone(tag: &str, rest: &str) {
    let mut s = Stand::new(tag, rest, D2, true);
    let task = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    let off = s.hub.task_review_set(
        &v::TaskReviewSet {
            project_id: "p".into(),
            enabled: false,
        },
        s.now,
    );
    assert_eq!(
        off.unwrap_err(),
        Error::new(ErrorCode::FlowNeedsReview)
            .with("flow", "triage")
            .with("step", "review")
    );
    s.drive(0);
    s.claimed();
    s.drive(1_000);
    {
        let mut g = s.hub.lock();
        let body = Body::TaskReviewDisabled(v::TaskReviewDisabled {
            project_id: "p".into(),
        });
        s.hub.emit(&mut g, body, s.now).unwrap();
    }
    assert!(done(&s.call(
        "n2",
        "d2",
        "task_complete",
        &format!(r#"{{"task_id":"{task}","summary":"done"}}"#)
    )));
    for at in 2..10 {
        s.drive(at * 1_000);
    }
    assert_eq!(s.run().paused_why(), "refused");
    s.end();
}

/// H10: a board of an enabled flow that could not be loaded at the hub's start is loaded later, without a call.
#[test]
fn a_board_that_did_not_load_at_the_start_is_loaded_later() {
    let mut s = Stand::new("unloaded", &format!("{HOLD}take\"\n"), D2, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.links.clear();
    s.hub = Hub::open(SqliteStore::open(&s.dir.join("hub.db")).unwrap()).unwrap();
    let other = rusqlite::Connection::open(s.dir.join("hub.db")).unwrap();
    other
        .execute_batch("ALTER TABLE settings RENAME TO settings_away;")
        .unwrap();
    assert_eq!(s.hub.load_enabled_flow_boards(s.now), 0);
    other
        .execute_batch("ALTER TABLE settings_away RENAME TO settings;")
        .unwrap();
    assert!(!s.hub.boards.has("p"));
    s.connect();
    for at in 1..60 {
        s.drive(at * 1_000);
    }
    assert!(s.hub.boards.has("p"));
    assert_eq!(s.sent().0.len(), 1, "its flow goes on");
    s.end();
}

/// t-17238: a notice kept for a board that did not load at the start does not put the next try off on every pass.
#[test]
fn a_kept_notice_does_not_keep_its_unloaded_board_from_loading_later() {
    let mut s = Stand::new("unloaded-owed", &format!("{HOLD}take\"\n"), D2, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    let sha = s.hub.boards.flows("p")[0].0.sha256;
    let mirror = super::flow_owed::OwedMirror {
        loaded: true,
        next_id: 1,
        ..Default::default()
    };
    let prep = mirror
        .prepare_commit("p", sha, &[notice("kept")], |_| true, s.now)
        .unwrap();
    s.hub
        .store()
        .set_setting(super::flow_owed::KEY, &prep.setting.1)
        .unwrap();
    s.links.clear();
    s.hub = Hub::open(SqliteStore::open(&s.dir.join("hub.db")).unwrap()).unwrap();
    let other = rusqlite::Connection::open(s.dir.join("hub.db")).unwrap();
    other
        .execute_batch("ALTER TABLE settings RENAME TO settings_away;")
        .unwrap();
    assert_eq!(s.hub.load_enabled_flow_boards(s.now), 0);
    other
        .execute_batch("ALTER TABLE settings_away RENAME TO settings;")
        .unwrap();
    assert!(!s.hub.boards.has("p"));
    s.connect();
    for at in 1..60 {
        s.drive(at * 1_000);
    }
    assert!(s.hub.boards.has("p"), "its board is loaded without a call");
    assert_eq!(s.sent().0.len(), 1, "its flow goes on");
    s.end();
}

/// H11: a run the hub cannot read stops its flow, and the window is told that it is stopped.
#[test]
fn a_run_that_cannot_be_read_stops_the_flow_for_the_window_too() {
    let mut s = Stand::new("unreadable", &format!("{HOLD}take\"\n"), D2, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    s.claimed();
    s.links.clear();
    s.hub = Hub::open(SqliteStore::open(&s.dir.join("hub.db")).unwrap()).unwrap();
    {
        let store = s.hub.store();
        let bytes = crate::store::EventStore::setting(store, "board.p")
            .unwrap()
            .unwrap();
        let mut board: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        board["team"]["flow"]["run"]["next_take"] = serde_json::json!(99_999);
        crate::store::EventStore::set_setting(store, "board.p", board.to_string().as_bytes())
            .unwrap();
    }
    assert!(!s.hub.view().0.flows.is_empty());
    again(&mut s, None);
    assert_eq!(s.run().state, FlowState::Stopped);
    assert!(s.hub.view().0.flows.is_empty(), "the window is told");
    s.end();
}

/// t-15713 (ADR-0185): the owner confirms a pinned flow with fresh pins. For the agent that has the card the same run goes on at the same
/// step. For another agent the run ends, its card stays with its agent, and that agent's report takes no step of the flow.
#[test]
fn fresh_pins_go_on_with_the_run_of_the_agent_they_name_and_end_it_for_any_other() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let rest = format!("{HOLD}{CHECK}");
    let mut s = Stand::new("confirm", &rest, both, false);
    s.add("First", v::TaskStage::Todo);
    s.confirm("n2", "d2", 5);
    s.drive(0);
    let task = s.claimed();
    s.drive(1_000);
    let waits = s.run();
    assert_eq!(waits.given_agent.as_deref(), Some("n2/d2"));
    // The same agent, with another part of the team.
    s.confirm("n2", "d2", 5);
    s.drive(2_000);
    let after = s.run();
    let step =
        |rt: &agora_mesh::flow_drive::FlowRuntime| rt.run.as_ref().map(|r| (r.step, r.paused));
    assert_eq!(step(&after), step(&waits));
    assert_eq!(after.task.as_deref(), Some(task.as_str()));
    // Another agent.
    s.confirm("n1", "d1", 3);
    let ended = s.run();
    assert!(ended.run.is_none() && ended.task.is_none(), "{ended:?}");
    assert_eq!(s.status(&task), TaskStatus::Claimed, "it keeps the card");
    let last = s.hub.lock().view.tasks[&format!("p/{task}")]
        .flow_run
        .clone();
    assert!(last.is_none(), "{last:?}");
    let report = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
    assert!(done(&s.call("n2", "d2", "task_complete", &report)));
    for at in 3..8 {
        s.drive(at * 1_000);
    }
    assert!(s.sent().1.is_empty(), "no check of it");
    assert!(s.run().run.is_none());
    // t-15828: the person moves the card: it is the flow's again.
    assert_eq!(s.run().stopped, [task.as_str()]);
    let to_do = v::board_edit::Edit::Reopen(v::BoardTaskReopen {
        task_id: task.clone(),
        stage: v::TaskStage::Todo as i32,
    });
    let to_do = v::BoardEdit {
        project_id: "p".into(),
        edit: Some(to_do),
    };
    s.hub.board_edit("owner", to_do, s.now + 8_000).unwrap();
    s.drive(9_000);
    assert_eq!(s.run().task.as_deref(), Some(task.as_str()));
    s.end();
}

/// t-15842: what the machines were sent for their agents since the last look: machine, agent, text.
fn posts(s: &mut Stand) -> Vec<(&'static str, String, String)> {
    let mut posts = Vec::new();
    for (i, (_, rx)) in s.links.iter_mut().enumerate() {
        while let Ok(item) = rx.try_recv() {
            if let crate::router::ToNode::Command { request, .. } = item {
                if let Some(Cmd::MeshPost(p)) = request.command {
                    posts.push((["n1", "n2"][i % 2], p.to, p.body));
                }
            }
        }
    }
    posts
}

/// The machines take every notice sent to them.
fn take_all(hub: &Hub, now: u64) {
    for send in hub.take_notice_sends() {
        hub.flow_notice_answered(send.owed, Some(&said(Ok(()))), now);
    }
}

fn notice(text: &str) -> agora_mesh::flow_drive::Notice {
    agora_mesh::flow_drive::Notice {
        to: agora_core::AgentId::new("lead"),
        node: agora_core::NodeId::new("n2"),
        flow: "triage".into(),
        task: None,
        text: text.into(),
    }
}

fn said(answer: Result<(), Error>) -> v::CommandResponse {
    use v::command_response::Result as R;
    v::CommandResponse {
        result: Some(match answer {
            Ok(()) => R::Ok(v::CommandOk::default()),
            Err(e) => R::Err(e.to_info()),
        }),
        ..Default::default()
    }
}

/// t-15842: a machine takes thirty posts a minute from the hub's flows, whatever project they are of. The word it refused is said again
/// once the minute is over, not at every pass, and once only; so is one whose agent's inbox was full, for as long as it is.
#[test]
fn a_flows_word_its_machine_had_no_room_for_is_said_again_later() {
    let mut s = Stand::new("notice-room", CHECK, D2, false);
    posts(&mut s);
    let now = s.now;
    for n in 1..=31 {
        let mut one = notice(&format!("word {n}"));
        one.to = agora_core::AgentId::new(format!("a{n}"));
        s.hub.notice_or_owe("p", &one, now);
    }
    let sent = s.hub.take_notice_sends();
    assert_eq!((sent.len(), posts(&mut s).len()), (31, 31));
    for (n, send) in (1..).zip(sent) {
        let answer = if n > 30 {
            Err(Error::new(ErrorCode::MeshRateLimited))
        } else {
            Ok(())
        };
        s.hub
            .flow_notice_answered(send.owed, Some(&said(answer)), now);
    }
    let word = ("n2", "a31".to_string(), "[flow triage] word 31".to_string());
    for (after, code) in [
        (60_000, Some(ErrorCode::MeshInboxFull)),
        (120_000, Some(ErrorCode::MeshUnavailable)),
        (180_000, None),
    ] {
        for early in [50_000, 1_000] {
            s.drive(after - early);
            assert_eq!(posts(&mut s), [], "{after}: too soon");
        }
        s.drive(after);
        assert_eq!(posts(&mut s), std::slice::from_ref(&word), "{after}");
        let answer = said(code.map_or(Ok(()), |code| Err(Error::new(code))));
        for send in s.hub.take_notice_sends() {
            s.hub
                .flow_notice_answered(send.owed, Some(&answer), now + after);
        }
    }
    s.drive(400_000);
    assert_eq!(posts(&mut s), [], "taken: not said again");
    s.end();
}

/// t-15842: a word whose answer never came (none in time, or the link was cut under it) may have arrived: it is sent once more, and no
/// third time. While the machine cannot be reached it waits.
#[test]
fn a_flows_word_without_an_answer_is_sent_twice_at_most() {
    let mut s = Stand::new("notice-lost", CHECK, D2, false);
    posts(&mut s);
    let now = s.now;
    s.hub.notice_or_owe("p", &notice("word"), now);
    // The link ends under it: the answer's other end is gone, and the next try finds no machine.
    s.links.clear();
    let mut sent = s.hub.take_notice_sends();
    let mut first = sent.pop().unwrap();
    assert!(first.reply.try_recv().is_err());
    s.hub.flow_notice_answered(first.owed, None, now);
    s.drive(1_000);
    assert!(s.hub.take_notice_sends().is_empty(), "nobody there");
    s.connect();
    posts(&mut s);
    s.drive(2_000);
    assert!(posts(&mut s).is_empty(), "not at every pass");
    s.drive(11_000);
    assert_eq!(posts(&mut s).len(), 1, "once more");
    for send in s.hub.take_notice_sends() {
        s.hub.flow_notice_answered(send.owed, None, now + 41_000);
    }
    s.drive(42_000);
    s.drive(400_000);
    assert!(posts(&mut s).is_empty(), "no third time");
    s.end();
}

/// t-15842: a word for the leader goes to whoever leads when it is sent. One for an agent that is gone is given up.
#[test]
fn a_flows_word_for_the_leader_goes_to_the_leader_of_that_moment() {
    let mut s = Stand::new("notice-leader", CHECK, &[("n1", "d1", 3)], false);
    posts(&mut s);
    let now = s.now;
    let gone = said(Err(
        Error::new(ErrorCode::MeshRecipientUnknown).with("to", "lead")
    ));
    s.hub.notice_or_owe("p", &notice("one"), now);
    let one = s.hub.take_notice_sends().pop().unwrap();
    s.hub.flow_notice_answered(one.owed, Some(&gone), now);
    s.hub.notice_or_owe("p", &notice("two"), now);
    let two = s.hub.take_notice_sends().pop().unwrap();
    s.drive(1_000);
    assert_eq!(posts(&mut s).len(), 2, "the same agent leads: given up");
    // Another agent leads now.
    let set = v::CommandRequest {
        command: Some(Cmd::TeamRoleSet(v::TeamRoleSet {
            project_id: "p".into(),
            expected_team_version: s.hub.boards.team("p").version(),
            agent: Some(v::TeamAgentIdentity {
                node_id: "n2".into(),
                agent_id: "d2".into(),
                first_run_id: vec![5; 16],
            }),
            expected_run_id: vec![105; 16],
            change: Some(v::team_role_set::Change::Role(v::TeamRole::Leader as i32)),
        })),
        ..Default::default()
    };
    s.hub
        .shared_team_command(&set, "owner", now)
        .unwrap()
        .unwrap();
    posts(&mut s);
    s.hub.flow_notice_answered(two.owed, Some(&gone), now);
    s.drive(2_000);
    let word = ("n2", "d2".to_string(), "[flow triage] two".to_string());
    assert_eq!(posts(&mut s), [word]);
    s.end();
}

/// t-16565: many flows speak to one leader at once, and its machine has no room for a while. Its agent reads one post with all that is
/// still true, in the order it was said: of the flow's own words about a card only the last, of the owner's words each.
#[test]
fn many_flows_words_reach_their_leader_in_one_post_and_in_order() {
    let mut s = Stand::new("notice-many", CHECK, D2, false);
    posts(&mut s);
    let now = s.now;
    let word = |flow: &str, task: Option<&str>, text: &str| agora_mesh::flow_drive::Notice {
        flow: flow.into(),
        task: task.map(str::to_string),
        ..notice(text)
    };
    s.hub
        .notice_or_owe("p", &word("a", Some("t-1"), "t-1 waits"), now);
    // The first is on its way: nothing overtakes it, however many flows speak meanwhile.
    for n in 2..=40 {
        s.hub
            .notice_or_owe("p", &word(&format!("f{n}"), None, "done"), now);
    }
    s.hub
        .notice_or_owe("p", &word("b", Some("t-1"), "another flow's"), now);
    s.hub
        .notice_or_owe("p", &word("a", Some("t-1"), "t-1 is blocked"), now);
    let sent = s.hub.take_notice_sends();
    assert_eq!((sent.len(), posts(&mut s).len()), (1, 1));
    let full = said(Err(Error::new(ErrorCode::MeshRateLimited)));
    for send in sent {
        s.hub.flow_notice_answered(send.owed, Some(&full), now);
    }
    s.drive(1_000);
    let got = posts(&mut s);
    assert_eq!(got.len(), 1, "one post");
    let lines: Vec<&str> = got[0].2.lines().collect();
    assert_eq!(lines.len(), 41, "{lines:?}");
    assert_eq!((lines[0], lines[38]), ("[flow f2] done", "[flow f40] done"));
    assert_eq!(
        lines[39..],
        ["[flow b] another flow's", "[flow a] t-1 is blocked"],
        "that t-1 waited is said no more"
    );
    take_all(&s.hub, now + 1_000);
    s.drive(400_000);
    assert_eq!(posts(&mut s), [], "each once");
    s.end();
}

/// t-16565: the leader's machine had no room for the word that a flow has paused, and the owner started the flow again meanwhile: that word
/// is not said late. One that is still true is.
#[test]
fn a_leader_does_not_read_late_that_a_flow_has_paused_that_goes_on() {
    for goes_on in [true, false] {
        let mut s = Stand::new(&format!("notice-over-{goes_on}"), CHECK, D2, false);
        let card = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        s.drive(1_000);
        let mut rt = s.run();
        rt.run.as_mut().unwrap().paused = Some(agora_core::flow_run::Pause::CheckLost);
        let by = s.hub.boards.flow("p").unwrap().1.by;
        s.hub
            .boards
            .set_flow("p", Some(crate::board::teams::HubFlow { run: rt, by }));
        posts(&mut s);
        s.drive(2_000);
        let paused = posts(&mut s);
        assert_eq!(paused.len(), 1, "{paused:?}");
        assert!(paused[0].2.contains("has paused") && paused[0].2.contains(&card));
        let full = said(Err(Error::new(ErrorCode::MeshRateLimited)));
        for send in s.hub.take_notice_sends() {
            s.hub
                .flow_notice_answered(send.owed, Some(&full), s.now + 2_000);
        }
        if goes_on {
            s.enable().unwrap();
        }
        s.drive(3_000);
        assert_eq!(posts(&mut s), [], "too soon");
        s.drive(63_000);
        assert_eq!(posts(&mut s).len(), usize::from(!goes_on), "{goes_on}");
        s.end();
    }
}

/// t-15867: a five-hour window that was critical two hours ago holds the card back until its reset, and a quiet weekly window read as long
/// ago does not hide it; a newer reading of that window with room ends it, and so does the reset.
#[test]
fn an_old_reading_of_one_window_hides_no_limit_of_another() {
    let mut s = Stand::new(
        "aged",
        &format!("{HOLD}take\"\n"),
        &[("n1", "d1", 3)],
        false,
    );
    crate::project_quota::save(
        s.hub.store(),
        &v::ProjectQuotaSettings {
            project_id: "p".into(),
            share: true,
            routes: vec!["n1/shell".into()],
            ..Default::default()
        },
    )
    .unwrap();
    s.links[0] = s.hub.router().register_with_capabilities(
        "n1",
        vec![
            "task.dispatch".to_string(),
            agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
            agora_protocol::handshake::QUOTA_ROUTES_V1.to_string(),
        ],
    );
    let read = |s: &Stand, seq, window: &str, level: &str, at, resets| {
        s.hub.lock().view.apply(&Event {
            producer_id: "n1".into(),
            seq,
            at_ms: at,
            body: Some(Body::QuotaRouteObserved(v::QuotaRouteObserved {
                kind: "shell".into(),
                window: window.into(),
                level: level.into(),
                resets_at_ms: resets,
                observed_at_ms: at,
                attribution: "default_login".into(),
                source: "statusline".into(),
                ..Default::default()
            })),
        });
    };
    let (long_ago, later) = (s.now - 2 * 3_600_000, s.now + 3_600_000);
    read(&s, 50, "five_hour", "critical", long_ago, later);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    s.drive(1_000);
    assert_eq!(s.sent().0.len(), 0, "the five-hour window alone holds it");
    read(&s, 51, "seven_day", "ok", long_ago, later);
    s.drive(2_000);
    s.drive(3_000);
    assert_eq!(s.sent().0.len(), 0, "and beside a weekly window with room");
    // The five-hour window has room again, but now the weekly one is spent, until it resets.
    read(&s, 52, "five_hour", "ok", s.now + 3_500, later);
    read(
        &s,
        53,
        "seven_day",
        "exhausted",
        s.now + 3_500,
        s.now + 9_000,
    );
    s.drive(4_000);
    s.drive(8_999);
    assert_eq!(s.sent().0.len(), 0, "not before the reset");
    s.drive(9_000);
    assert_eq!(s.sent().0.len(), 1, "given once it has reset");
    s.end();
}

/// t-16033: a flow's give to `n2/d2` is claimed and waits there for the agent's turn.
fn waits_on_its_machine(tag: &str) -> (Stand, String) {
    let mut s = Stand::new(tag, &format!("{HOLD}take\"\n"), D2, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    let task = s.claimed();
    s.drive(1_000);
    (s, task)
}

fn claim_of(s: &Stand, task: &str) -> u64 {
    let request = v::TaskRead {
        project_id: "p".into(),
        task_id: task.into(),
    };
    s.hub
        .task_read(&request, None, s.now)
        .unwrap()
        .claim_revision
}

/// The machine gives `task` back at `claim`: its prompt never reached the agent, for `reason`.
fn given_back_untyped(
    s: &Stand,
    task: &str,
    claim: u64,
    reason: v::DispatchFailureReason,
) -> crate::board::Answer {
    s.hub.board_call(
        "n2",
        &v::BoardCall {
            from_agent: "d2".into(),
            project_id: "p".into(),
            tool: "task_dispatch_release".into(),
            arguments_json: format!(r#"{{"task_id":"{task}","claim_revision":"{claim}"}}"#),
            dispatch_failure_reason: reason as i32,
            ..Default::default()
        },
        s.now + 1_500,
    )
}

fn why_given_back(s: &Stand, task: &str) -> String {
    let card = s.hub.boards.board_task("p", task).unwrap();
    card.fields.map(|f| f.release_reason).unwrap_or_default()
}

const NOT_ALLOWED: &str = "no longer lets the flow give";

/// t-16033: the machine's policy no longer allows a give that waits there: the run is paused as refused, at that give, the card stays open
/// and nobody parks it, and the leader hears why, once. The owner enabling the flow gives the card again.
#[test]
fn a_give_its_machine_no_longer_allows_pauses_the_run_at_that_give() {
    let (mut s, task) = waits_on_its_machine("not-allowed");
    let claim = claim_of(&s, &task);
    let gone = v::DispatchFailureReason::FlowStopped;
    assert!(done(&given_back_untyped(&s, &task, claim, gone)));
    let run = s.run().run.expect("the card stays the flow's");
    assert_eq!(
        (run.step, run.paused),
        (1, Some(agora_core::flow_run::Pause::Refused)),
        "at the give"
    );
    posts(&mut s);
    let mut told = Vec::new();
    for at in 2..90 {
        s.drive(at * 1_000);
        told.extend(posts(&mut s));
    }
    assert_eq!(s.status(&task), TaskStatus::Open);
    assert_eq!(why_given_back(&s, &task), "", "not Blocked");
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!((told[0].0, told[0].1.as_str()), ("n2", "lead"));
    assert!(told[0].2.contains(NOT_ALLOWED), "{told:?}");
    assert_eq!(s.run().paused_why(), "not_allowed", "what the card says");
    s.now += 100_000;
    s.enable().unwrap();
    assert_eq!(s.run().paused_why(), "", "started again");
    s.drive(0);
    assert_eq!(s.claimed(), task, "given again");
    assert_eq!(s.status(&task), TaskStatus::Claimed);
    s.end();
}

/// t-16033: the pause is in the commit that opens the card, so a hub that starts again right then parks nothing either.
#[test]
fn a_give_no_longer_allowed_stays_paused_when_the_hub_starts_again() {
    let (mut s, task) = waits_on_its_machine("not-allowed-restart");
    let claim = claim_of(&s, &task);
    let gone = v::DispatchFailureReason::FlowStopped;
    assert!(done(&given_back_untyped(&s, &task, claim, gone)));
    again(&mut s, None);
    s.now += 10_000;
    for at in 0..5 {
        s.drive(at * 1_000);
    }
    assert_eq!(why_given_back(&s, &task), "");
    let paused = s.run().run.and_then(|r| r.paused);
    assert_eq!(paused, Some(agora_core::flow_run::Pause::Refused));
    assert_eq!(s.run().paused_why(), "not_allowed", "kept over the restart");
    s.end();
}

/// t-16033, the controls: a machine that says nothing of the cause (one of before the reasons), and a report at a claim that is no longer
/// the card's, move the run as they always did.
#[test]
fn a_give_back_with_no_word_of_the_cause_ends_as_before() {
    let (s, task) = waits_on_its_machine("not-allowed-old");
    let claim = claim_of(&s, &task);
    let unsaid = v::DispatchFailureReason::Unspecified;
    assert!(done(&given_back_untyped(&s, &task, claim, unsaid)));
    assert_eq!(s.run().run.and_then(|r| r.paused), None);
    for at in 2..5 {
        s.drive(at * 1_000);
    }
    assert_eq!(why_given_back(&s, &task), "blocked", "as before");
    let request = v::TaskRead {
        project_id: "p".into(),
        task_id: task.clone(),
    };
    let history = s.hub.task_read(&request, None, s.now).unwrap().history;
    let blocked = history.iter().filter(|e| e.text.contains("· blocked ·"));
    assert_eq!(blocked.count(), 1, "said once: {history:?}");
    s.end();

    let (s, task) = waits_on_its_machine("not-allowed-stale");
    let before = s.run();
    let stale = claim_of(&s, &task) + 1;
    let gone = v::DispatchFailureReason::FlowStopped;
    assert!(!done(&given_back_untyped(&s, &task, stale, gone)));
    assert_eq!(s.run(), before, "nothing moved");
    assert_eq!(s.status(&task), TaskStatus::Claimed);
    s.end();
}

const TIME_OVER: &str = "the time its owner allowed is over";

/// When the flow of `s` ends, as the hub keeps it.
fn end_of(s: &Stand) -> u64 {
    s.hub.boards.flow("p").unwrap().0.expires_at_ms
}

/// t-16103: the machine sees first that the flow's time is over and gives the card back whose prompt had not gone out, and the hub's pass
/// that reads the open card took its time before that end. The flow ends as when the hub sees it first: the card in hand, at its give,
/// open and parked by nobody, and the leader hears that the time is over. Started again, the flow goes on with that card.
#[test]
fn a_give_whose_time_its_machine_sees_end_first_ends_as_when_the_hub_does() {
    use v::DispatchFailureReason::{Expired, FlowStopped};
    for (name, reason) in [("own", Expired), ("claim", FlowStopped)] {
        let (mut s, task) = waits_on_its_machine(&format!("ends-there-{name}"));
        let claim = claim_of(&s, &task);
        posts(&mut s);
        let end = end_of(&s);
        // The release is read at the end, and the pass after it still has a time before it.
        s.now = end - 1_500;
        assert!(done(&given_back_untyped(&s, &task, claim, reason)));
        s.now = end;
        let _ = s.hub.drive_shared_flows(end - 1);
        let mut told = Vec::new();
        for at in 0..90 {
            s.drive(at * 1_000);
            told.extend(posts(&mut s));
        }
        let run = s.run();
        assert_eq!(run.state, FlowState::Expired);
        assert_eq!(run.task.as_deref(), Some(task.as_str()), "{name}");
        let at = run.run.map(|r| (r.step, r.paused));
        let over = Some(agora_core::flow_run::Pause::Expired);
        assert_eq!(at, Some((1, over)), "{name}: at the give");
        assert_eq!(s.status(&task), TaskStatus::Open, "{name}");
        assert_eq!(why_given_back(&s, &task), "", "{name}: not Blocked");
        assert_eq!(told.len(), 1, "{name}: {told:?}");
        assert!(told[0].2.contains(TIME_OVER), "{name}: {told:?}");
        s.now += 100_000;
        s.real = s.now;
        s.enable().unwrap();
        s.drive(0);
        assert_eq!(s.claimed(), task, "{name}: given again");
        s.end();
    }
}

/// t-16103: a machine whose clock is an hour ahead says the time is over while this hub holds the flow in force. That ends nothing: the card
/// is given again, less and less often, and never claimed there; the leader hears once that nobody takes it, and the flow ends at its own
/// end.
#[test]
fn a_machine_with_its_clock_ahead_does_not_end_the_flow_and_is_asked_less_and_less_often() {
    let (mut s, task) = waits_on_its_machine("clock-ahead");
    let claim = claim_of(&s, &task);
    let _ = s.sent();
    let over = v::DispatchFailureReason::Expired;
    assert!(done(&given_back_untyped(&s, &task, claim, over)));
    let end = end_of(&s);
    let (mut asked, mut told, mut at) = (Vec::new(), Vec::new(), 2);
    while s.now + at * 1_000 < end + 5_000 {
        s.drive(at * 1_000);
        let mut gives = Vec::new();
        for (_, rx) in s.links.iter_mut() {
            while let Ok(item) = rx.try_recv() {
                if let crate::router::ToNode::Command { request, .. } = item {
                    match request.command {
                        Some(Cmd::TaskDispatch(d)) => gives.push(d),
                        Some(Cmd::MeshPost(p)) => told.push(p.body),
                        _ => {}
                    }
                }
            }
        }
        for d in gives {
            asked.push(at);
            let (before, now) = (s.run(), s.now + at * 1_000);
            // What a machine past the end by its own clock answers, before any claim.
            let no = GiveAnswer::of(Some(&v::CommandResponse {
                result: Some(v::command_response::Result::Err(v::ErrorInfo {
                    code: ErrorCode::FlowNotEnabled.as_str().into(),
                    ..Default::default()
                })),
                ..Default::default()
            }));
            s.hub
                .flow_give_answered("p", &d.dispatch_ref, &before, no, now);
        }
        assert_eq!(why_given_back(&s, &task), "", "at {at} s");
        at += 1;
    }
    assert_eq!(asked[..6], [2, 7, 17, 37, 77, 137]);
    assert!(asked.windows(2).skip(4).all(|w| w[1] - w[0] == 60));
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(told[0].contains("has waited ten minutes"), "{told:?}");
    assert!(told[1].contains(TIME_OVER), "{told:?}");
    let run = s.run();
    assert_eq!(run.state, FlowState::Expired);
    assert_eq!(run.task, Some(task));
    s.end();
}

/// t-16103: the owner stops the flow and starts it again with a later end, while the machine's word that the earlier end passed is on its
/// way, or after it came. The flow in force gives the card again either way.
#[test]
fn a_flow_started_again_with_a_later_end_goes_on_whatever_the_machine_said_of_the_old_one() {
    for road in ["before-the-stop", "while-stopped", "after-the-start"] {
        let (mut s, task) = waits_on_its_machine(&format!("later-end-{road}"));
        let claim = claim_of(&s, &task);
        posts(&mut s);
        let old = end_of(&s);
        s.now = old - 2_000;
        let over = v::DispatchFailureReason::Expired;
        let word = |s: &Stand| assert!(done(&given_back_untyped(s, &task, claim, over)));
        if road == "before-the-stop" {
            word(&s);
        }
        let sha256 = s.hub.boards.flow("p").unwrap().0.sha256;
        stop(&s, &sha256);
        if road == "while-stopped" {
            word(&s);
        }
        s.real = s.now;
        s.enable().unwrap();
        assert!(end_of(&s) > old, "{road}");
        if road == "after-the-start" {
            word(&s);
        }
        s.drive(2_000);
        assert_eq!(why_given_back(&s, &task), "", "{road}");
        assert_eq!(s.claimed(), task, "{road}: given again");
        assert_eq!(s.status(&task), TaskStatus::Claimed, "{road}");
        s.end();
    }
}

/// t-18337: as above, when the machine took the prompt back for the Stop itself and its word comes late. The owner has started the flow
/// since: it is not paused for a machine that allows it, and nobody is told so.
#[test]
fn a_late_word_about_an_earlier_stop_does_not_pause_the_flow_started_since() {
    for road in ["while-stopped", "after-the-start"] {
        let (mut s, task) = waits_on_its_machine(&format!("late-stop-{road}"));
        let claim = claim_of(&s, &task);
        let gone = v::DispatchFailureReason::FlowStopped;
        let word = |s: &Stand| assert!(done(&given_back_untyped(s, &task, claim, gone)));
        let sha256 = s.hub.boards.flow("p").unwrap().0.sha256;
        stop(&s, &sha256);
        if road == "while-stopped" {
            word(&s);
        }
        s.now += 10_000;
        s.enable().unwrap();
        posts(&mut s);
        if road == "after-the-start" {
            word(&s);
        }
        assert_eq!(s.run().paused_why(), "", "{road}");
        s.drive(2_000);
        assert_eq!(why_given_back(&s, &task), "", "{road}");
        assert_eq!(s.claimed(), task, "{road}: given again");
        // Under the start in force the same word is the machine's no.
        s.now += 10_000;
        s.drive(0);
        let claim = claim_of(&s, &task);
        assert!(done(&given_back_untyped(&s, &task, claim, gone)), "{road}");
        assert_eq!(s.run().paused_why(), "not_allowed", "{road}");
        s.end();
    }
}

/// The machine of the give out claims its card, and the hub's answer to that claim is lost. Returns the give, its machine and the run it
/// was made from.
fn claimed_unheard(
    s: &mut Stand,
) -> (String, v::TaskDispatch, agora_mesh::flow_drive::FlowRuntime) {
    let (mut gives, _) = s.sent();
    assert_eq!(gives.len(), 1, "one give");
    let (node, d) = gives.remove(0);
    let before = s.run();
    let args = format!(r#"{{"task_id":"{}"}}"#, d.task_id);
    let a = s.call_with(&node, &d.agent_id, "task_claim", &args, &d.dispatch_ref);
    assert!(done(&a), "stored: {:?}", a.verdict);
    (node, d, before)
}

fn never_claimed(s: &Stand, node: &str, d: &v::TaskDispatch, at: u64) -> crate::board::Answer {
    let digest = ring::digest::digest(&ring::digest::SHA256, &d.dispatch_ref);
    let hex: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    let call = v::BoardCall {
        from_agent: d.agent_id.clone(),
        project_id: "p".into(),
        tool: "task_dispatch_release".into(),
        arguments_json: format!(r#"{{"task_id":"{}","dispatch_digest":"{hex}"}}"#, d.task_id),
        dispatch_failure_reason: v::DispatchFailureReason::Refused as i32,
        ..Default::default()
    };
    s.hub.board_call(node, &call, s.now + at)
}

/// t-18337: the hub stored a give's claim, and its answer never reached the machine, which typed nothing. Once the machine says so, in its
/// answer to the give or, after the link was cut, by the digest of the give's reference, the card is given again. No answer alone opens nothing.
#[test]
fn a_claim_whose_answer_was_lost_is_given_again_once_its_machine_says_so() {
    for road in ["refused", "refused-late", "link-cut", "hub-restarted"] {
        let mut s = Stand::new(
            &format!("lost-{road}"),
            &format!("{HOLD}take\"\n"),
            D2,
            false,
        );
        let task = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        let (node, d, before) = claimed_unheard(&mut s);
        if road != "refused" {
            // The run has gone on to wait for the report.
            s.drive(1_000);
        }
        if road.starts_with("refused") {
            let no = GiveAnswer::of(Some(&v::CommandResponse {
                result: Some(v::command_response::Result::Err(v::ErrorInfo {
                    code: ErrorCode::BoardUnavailable.as_str().into(),
                    ..Default::default()
                })),
                ..Default::default()
            }));
            s.hub
                .flow_give_answered("p", &d.dispatch_ref, &before, no, s.now + 2_000);
        } else {
            let none = GiveAnswer::of(None);
            s.hub
                .flow_give_answered("p", &d.dispatch_ref, &before, none, s.now + 2_000);
            if road == "hub-restarted" {
                again(&mut s, None);
            }
            for at in 3..90 {
                s.drive(at * 1_000);
            }
            assert_eq!(
                s.status(&task),
                TaskStatus::Claimed,
                "{road}: it may be at work"
            );
            assert!(s.sent().0.is_empty(), "{road}");
            s.now += 90_000;
            assert!(
                !done(&never_claimed(
                    &s,
                    "n1",
                    &v::TaskDispatch {
                        agent_id: "d1".into(),
                        ..d.clone()
                    },
                    0
                )),
                "{road}: not its claim"
            );
            let other = v::TaskDispatch {
                dispatch_ref: vec![9; 24],
                ..d.clone()
            };
            assert!(!done(&never_claimed(&s, &node, &other, 0)), "{road}");
            assert_eq!(s.status(&task), TaskStatus::Claimed, "{road}");
            assert!(done(&never_claimed(&s, &node, &d, 0)), "{road}");
        }
        assert_eq!(s.status(&task), TaskStatus::Open, "{road}");
        assert_eq!(
            why_given_back(&s, &task),
            "",
            "{road}: nobody said no to it"
        );
        assert_eq!(s.run().paused_why(), "", "{road}");
        // Its own claim now: the word about the earlier one, said again, takes nothing from it.
        let mut given = Vec::new();
        for at in 3..90 {
            s.drive(at * 1_000);
            given = s.sent().0;
            if !given.is_empty() {
                break;
            }
        }
        assert_eq!(given.len(), 1, "{road}: given again");
        let (to, next) = &given[0];
        let before = s.run();
        let args = format!(r#"{{"task_id":"{task}"}}"#);
        let a = s.call_with(to, &next.agent_id, "task_claim", &args, &next.dispatch_ref);
        assert!(done(&a), "{road}: {:?}", a.verdict);
        s.hub
            .flow_give_answered("p", &next.dispatch_ref, &before, GiveAnswer::Done, s.now);
        assert!(!done(&never_claimed(&s, &node, &d, 90_000)), "{road}");
        assert_eq!(s.status(&task), TaskStatus::Claimed, "{road}");
        s.end();
    }
}

/// t-18337: what happened to the card since that claim stands: a report, a hand-over (also one that came back to the same agent) or the
/// person's Take back.
#[test]
fn a_lost_claim_is_not_taken_back_over_what_happened_since() {
    for since in ["reported", "handed-over", "handed-back", "taken-back"] {
        let mut s = Stand::new(
            &format!("since-{since}"),
            &format!("{HOLD}take\"\n"),
            D2,
            false,
        );
        let task = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        let (node, d, before) = claimed_unheard(&mut s);
        s.drive(1_000);
        s.hub
            .flow_give_answered("p", &d.dispatch_ref, &before, GiveAnswer::of(None), s.now);
        if since == "reported" {
            let args = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
            assert!(done(&s.call(&node, &d.agent_id, "task_complete", &args)));
        } else if since.starts_with("handed") {
            let hand = |to: &str| format!(r#"{{"to":"{to}","task_id":"{task}","summary":"half"}}"#);
            assert!(done(&s.call(&node, &d.agent_id, "handoff", &hand("n1/d1"))));
            if since == "handed-back" {
                let back = hand(&format!("{node}/{}", d.agent_id));
                assert!(done(&s.call("n1", "d1", "handoff", &back)));
            }
        } else {
            let request = v::TaskTakeBack {
                project_id: "p".into(),
                task_id: task.clone(),
                claim_revision: claim_of(&s, &task),
                ..Default::default()
            };
            s.hub.task_take_back("owner", &request, s.now).unwrap();
        }
        let (run, status) = (s.run(), s.status(&task));
        assert!(!done(&never_claimed(&s, &node, &d, 2_000)), "{since}");
        assert_eq!((s.run(), s.status(&task)), (run, status), "{since}");
        s.end();
    }
}

/// t-16033: while the flow stood, the person put the card back in the Backlog. The owner enabling the flow does not give it over their
/// head; the flow goes on with the next card, and takes this one once it is in To do again.
#[test]
fn a_card_the_person_put_back_meanwhile_is_not_given_again() {
    let (mut s, task) = waits_on_its_machine("not-allowed-person");
    let next = s.add("Second", v::TaskStage::Todo);
    let claim = claim_of(&s, &task);
    let gone = v::DispatchFailureReason::FlowStopped;
    assert!(done(&given_back_untyped(&s, &task, claim, gone)));
    let to = |stage: v::TaskStage| {
        v::board_edit::Edit::Change(v::BoardTaskChange {
            task_id: task.clone(),
            stage: Some(stage as i32),
            ..Default::default()
        })
    };
    board_edit(&s, to(v::TaskStage::Unspecified));
    s.enable().unwrap();
    s.drive(2_000);
    assert_eq!(s.claimed(), next, "the next card, not the one put back");
    assert_eq!(s.status(&task), TaskStatus::Open);
    board_edit(&s, to(v::TaskStage::Todo));
    let done_next = format!(r#"{{"task_id":"{next}","summary":"done"}}"#);
    assert!(done(&s.call("n2", "d2", "task_complete", &done_next)));
    for at in 3..6 {
        s.drive(at * 1_000);
    }
    assert_eq!(s.claimed(), task, "in To do again");
    s.end();
}

/// t-16103: a card that waits open for its give is the person's once they take it out of To do: the flow lets go of it and takes the next one,
/// also when the move comes between the give and its claim, and also in a flow that takes from Blocked at another step.
#[test]
fn a_card_the_person_takes_out_of_to_do_while_it_waits_for_its_give_is_not_given() {
    let blocked = format!(
        "{HOLD}again\"\n\n[[steps]]\nid = \"again\"\nkind = \"take\"\ncolumn = \"blocked\"\nnext = \"give\"\n"
    );
    for (name, rest) in [("one", format!("{HOLD}take\"\n")), ("both", blocked)] {
        for road in ["waits", "on-its-way", "stopped"] {
            let mut s = Stand::new(&format!("taken-out-{name}-{road}"), &rest, D2, false);
            let task = s.add("First", v::TaskStage::Todo);
            s.enable().unwrap();
            s.drive(0);
            let (gives, _) = s.sent();
            let (node, d) = &gives[0];
            let before = s.run();
            let to_backlog = v::board_edit::Edit::Change(v::BoardTaskChange {
                task_id: task.clone(),
                stage: Some(v::TaskStage::Unspecified as i32),
                ..Default::default()
            });
            let put_off = |s: &Stand| {
                s.hub
                    .flow_give_answered("p", &d.dispatch_ref, &before, GiveAnswer::Wait, s.now)
            };
            if road == "on-its-way" {
                board_edit(&s, to_backlog);
                let args = format!(r#"{{"task_id":"{task}"}}"#);
                let a = s.call_with(node, &d.agent_id, "task_claim", &args, &d.dispatch_ref);
                assert!(!done(&a), "{name}: claimed over the person's head");
                put_off(&s);
            } else {
                put_off(&s);
                if road == "stopped" {
                    let sha256 = s.hub.boards.flow("p").unwrap().0.sha256;
                    stop(&s, &sha256);
                }
                board_edit(&s, to_backlog);
                if road == "stopped" {
                    s.enable().unwrap();
                }
            }
            for at in 1..20 {
                s.drive(at * 1_000);
            }
            assert!(s.sent().0.is_empty(), "{name} {road}: given again");
            assert_eq!(s.status(&task), TaskStatus::Open, "{name} {road}");
            assert_eq!(why_given_back(&s, &task), "", "{name} {road}");
            assert_eq!(s.run().task, None, "{name} {road}: let go");
            if name == "one" {
                let next = s.add("Second", v::TaskStage::Todo);
                s.drive(20_000);
                assert_eq!(s.claimed(), next, "{road}: the next card");
            }
            s.end();
        }
    }
}

/// t-16122: the agent's queue is full once its card is claimed, or its terminal takes no prompt: the machine gives the card back as refused,
/// and answers the give so. Nobody said no to the card, so it is not parked. A full queue: another agent of the slot is asked at once, the only
/// one after 5 s, 10 s and longer, never in a hot loop. No prompt taken at all: with no other agent the run is paused as refused. In
/// whatever order the hub reads the card's return, the answer and its own pass.
#[test]
fn a_give_its_agent_could_not_take_after_the_claim_goes_to_another_one_or_later() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let of = |code: ErrorCode| {
        GiveAnswer::of(Some(&v::CommandResponse {
            result: Some(v::command_response::Result::Err(v::ErrorInfo {
                code: code.as_str().into(),
                ..Default::default()
            })),
            ..Default::default()
        }))
    };
    let (full, deaf) = (
        ErrorCode::AgentQueueFull,
        ErrorCode::ProtocolCapabilityMissing,
    );
    for (name, agents, code) in [
        ("one", D2, full.clone()),
        ("two", both, full),
        ("deaf", D2, deaf),
    ] {
        for order in ["card-first", "answer-first", "pass-between"] {
            let mut s = Stand::new(
                &format!("not-taken-{name}-{order}"),
                &format!("{HOLD}take\"\n"),
                agents,
                false,
            );
            let task = s.add("First", v::TaskStage::Todo);
            s.enable().unwrap();
            let mut asked: Vec<(u64, String)> = Vec::new();
            for at in 0..80 {
                s.drive(at * 1_000);
                let gives = s.sent().0;
                for (node, d) in gives {
                    asked.push((at, d.agent_id.clone()));
                    let (before, now) = (s.run(), s.now + at * 1_000);
                    let args = format!(r#"{{"task_id":"{task}"}}"#);
                    let a = s.call_with(&node, &d.agent_id, "task_claim", &args, &d.dispatch_ref);
                    assert!(done(&a), "{:?}", a.verdict);
                    let claim = claim_of(&s, &task);
                    let back = |s: &Stand| {
                        let a = s.hub.board_call(
                            &node,
                            &v::BoardCall {
                                from_agent: d.agent_id.clone(),
                                project_id: "p".into(),
                                tool: "task_dispatch_release".into(),
                                arguments_json: format!(
                                    r#"{{"task_id":"{task}","claim_revision":"{claim}"}}"#
                                ),
                                dispatch_failure_reason: v::DispatchFailureReason::Refused as i32,
                                ..Default::default()
                            },
                            now,
                        );
                        assert!(done(&a), "{:?}", a.verdict);
                    };
                    let answer = |s: &Stand| {
                        let hub = &s.hub;
                        hub.flow_give_answered("p", &d.dispatch_ref, &before, of(code.clone()), now)
                    };
                    match order {
                        "card-first" => (back(&s), answer(&s)),
                        "answer-first" => (answer(&s), back(&s)),
                        _ => {
                            s.drive(at * 1_000);
                            (back(&s), answer(&s))
                        }
                    };
                }
            }
            let what = format!("{name} {order}: {asked:?}");
            assert_eq!(s.status(&task), TaskStatus::Open, "{what}");
            assert_eq!(why_given_back(&s, &task), "", "{what}");
            let run = s.run();
            assert_eq!(run.task.as_ref(), Some(&task), "{what}");
            let paused = run.run.and_then(|r| r.paused);
            let refused = Some(agora_core::flow_run::Pause::Refused);
            match (name, order) {
                ("one", _) => {
                    assert_eq!(paused, None, "{what}");
                    let at: Vec<u64> = asked.iter().map(|(at, _)| *at).collect();
                    assert_eq!(at[0], 0);
                    assert!(at.len() <= 5, "{what}");
                    let waits: Vec<u64> = at.windows(2).map(|w| w[1] - w[0]).collect();
                    assert!(waits.len() >= 2 && waits[0] >= 5, "{what}");
                    assert!(waits.windows(2).all(|w| w[1] >= 2 * w[0]), "{what}");
                }
                ("two", _) => {
                    assert_eq!(paused, None, "{what}");
                    assert_ne!(asked[0].1, asked[1].1, "{what}");
                    assert!(asked[1].0 <= 1, "{what}");
                    assert!(asked.len() <= 10, "{what}");
                }
                (_, "card-first") => assert_eq!((paused, asked.len()), (refused, 1), "{what}"),
                _ => assert!(asked.len() <= 5, "{what}"),
            }
            s.end();
        }
    }
}

/// t-16148: the machine's refusal comes only after the run went on from the wait behind that give (its time ran out, the leader was told). At
/// a later wait the run is not put back before the old give, so nothing is said twice. Back at the first wait, the card is given once more
/// with what the run had counted.
#[test]
fn a_refusal_that_comes_late_does_not_undo_what_the_flow_did_since() {
    for (name, next) in [
        ("on", "\"more\"\n\n[[steps]]\nid = \"more\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\""),
        ("back", "{ to = \"hold\", max = 3 }"),
    ] {
        let rest = format!(
            "{HOLD}take\"\nseconds = 60\ntimeout = \"tell\"\n\n\
             [[steps]]\nid = \"tell\"\nkind = \"message\"\nto = \"leader\"\ntext = \"Late.\"\nnext = {next}\n"
        );
        let mut s = Stand::new(&format!("late-refusal-{name}"), &rest, D2, false);
        let card = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        assert_eq!(s.claimed(), card);
        s.drive(1_000);
        s.now += 70_000;
        s.drive(0);
        s.drive(1_000);
        let late = s.run().run.unwrap();
        assert_eq!(late.step, if name == "on" { 4 } else { 2 }, "{name}");
        let claim = claim_of(&s, &card);
        let why = v::DispatchFailureReason::Refused;
        assert!(done(&given_back_untyped(&s, &card, claim, why)));
        let now = s.run().run;
        if name == "on" {
            assert_ne!(now.map(|r| r.step), Some(1), "back at the old give");
        } else {
            let now = now.unwrap();
            assert_eq!((now.step, now.loop_count), (1, 1), "given again, counted on");
            assert_eq!(now.loops, late.loops);
        }
        s.end();
    }
}

/// t-16122: the note a give carries (here the words for work the person returned) is in the give made again too, not lost with the one that
/// never reached its agent.
#[test]
fn a_give_made_again_carries_the_same_note() {
    use v::DispatchFailureReason::{Expired, FlowStopped, NotDelivered, Refused};
    for why in [Refused, Expired, FlowStopped, NotDelivered] {
        let rest = format!(
            "{HOLD}review\"\n\n[[steps]]\nid = \"review\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n\
             returned = {{ to = \"give\", max = 2, note = \"Once more, please.\" }}\n"
        );
        let mut s = Stand::new(&format!("note-again-{why:?}"), &rest, D2, true);
        let card = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        s.claimed();
        s.drive(1_000);
        let report = format!(r#"{{"task_id":"{card}","summary":"done"}}"#);
        assert!(done(&s.call("n2", "d2", "task_complete", &report)));
        s.drive(2_000);
        review(&s, &card, v::TaskReviewDecision::Return);
        s.drive(3_000);
        // The prompt a claim answers with is what the agent is given.
        let prompt = |s: &mut Stand| {
            let gives = s.sent().0;
            assert_eq!(gives.len(), 1, "{why:?}");
            let (node, d) = &gives[0];
            let before = s.run();
            let args = format!(r#"{{"task_id":"{card}"}}"#);
            let a = s.call_with(node, &d.agent_id, "task_claim", &args, &d.dispatch_ref);
            assert!(done(&a), "{why:?}: {:?}", a.verdict);
            (format!("{a:?}"), d.dispatch_ref.clone(), before)
        };
        let (first, reference, before) = prompt(&mut s);
        assert!(first.contains("Once more, please."), "{first}");
        let claim = claim_of(&s, &card);
        assert!(done(&given_back_untyped(&s, &card, claim, why)));
        let answer = match why {
            Refused => GiveAnswer::Wait,
            _ => GiveAnswer::Done,
        };
        s.hub
            .flow_give_answered("p", &reference, &before, answer, s.now + 1_500);
        s.now += 20_000;
        if why == FlowStopped {
            s.enable().unwrap();
        }
        s.drive(0);
        let (again, ..) = prompt(&mut s);
        assert!(again.contains("Once more, please."), "{why:?}: {again}");
        s.end();
    }
}

/// F519188: work a failed check sent back to a give that only comes after a report, whose prompt never reached its agent: the open card is
/// given once more, never read as returned by the person. The round it went back for is not counted again.
#[test]
fn work_a_check_sent_back_is_given_again_when_its_prompt_never_arrived() {
    use agora_mesh::flow_drive::Checked;
    use v::DispatchFailureReason::{Expired, FlowStopped, NotDelivered, Refused};
    let checked = CHECK.strip_prefix("tests\"\n\n").unwrap().replace(
        "if_false = \"take\"",
        "if_false = { to = \"fix\", max = 1, note = \"The check failed.\" }",
    );
    let rest = format!(
        "{HOLD}tests\"\n\n[[steps]]\nid = \"fix\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"fixed\"\n\n\
         [[steps]]\nid = \"fixed\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"tests\"\n\n{checked}"
    );
    // t-16992: also when the hub starts again after the give, and so no longer holds what it gave.
    for (why, restart) in [
        (Refused, false),
        (NotDelivered, false),
        (NotDelivered, true),
        (Expired, false),
        (FlowStopped, false),
        (Expired, true),
        (FlowStopped, true),
    ] {
        let tag = format!("sent-back-{why:?}-{restart}");
        let (mut s, card, check) = checking_with(&tag, &rest);
        s.hub.check_came_back(&check);
        let failed = Checked::Ran {
            outcome: false,
            tail: None,
        };
        s.hub.flow_check_answered("p", check, failed, s.now + 3_000);
        s.drive(4_000);
        let claim_it = |s: &mut Stand| {
            let gives = s.sent().0;
            assert_eq!(gives.len(), 1, "{why:?}: {:?}", s.run());
            let (node, d) = &gives[0];
            let before = s.run();
            let args = format!(r#"{{"task_id":"{card}"}}"#);
            let a = s.call_with(node, &d.agent_id, "task_claim", &args, &d.dispatch_ref);
            assert!(done(&a), "{why:?}: {:?}", a.verdict);
            assert!(format!("{a:?}").contains("The check failed."), "{why:?}");
            (d.dispatch_ref.clone(), before)
        };
        let (reference, before) = claim_it(&mut s);
        if restart {
            again(&mut s, None);
        }
        let claim = claim_of(&s, &card);
        assert!(done(&given_back_untyped(&s, &card, claim, why)));
        let answer = match why {
            Refused => GiveAnswer::Wait,
            _ => GiveAnswer::Done,
        };
        if !restart {
            s.hub
                .flow_give_answered("p", &reference, &before, answer, s.now + 5_000);
        }
        s.now += 20_000;
        if why == FlowStopped {
            s.enable().unwrap();
        }
        s.drive(0);
        claim_it(&mut s);
        let run = s.run();
        // Enabling the flow starts its budget anew; the run is the same.
        let taken = u32::from(why != FlowStopped);
        assert_eq!(run.used.tasks_taken, taken, "{why:?}: not taken afresh");
        assert_eq!(run.run.map(|r| r.loop_count), Some(1), "{why:?}");
        s.end();
    }
}

/// t-16103, the control: in a running flow a card the person returned goes back to its agent in the same run. Returning it is no move out of
/// To do.
#[test]
fn a_card_returned_in_a_running_flow_is_given_again_in_the_same_run() {
    let rest = format!(
        "{HOLD}review\"\n\n[[steps]]\nid = \"review\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n\
         returned = {{ to = \"give\", max = 2 }}\n"
    );
    let mut s = Stand::new("returned-running", &rest, D2, true);
    let card = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    assert_eq!(s.claimed(), card);
    s.drive(1_000);
    let report = format!(r#"{{"task_id":"{card}","summary":"done"}}"#);
    assert!(done(&s.call("n2", "d2", "task_complete", &report)));
    s.drive(2_000);
    review(&s, &card, v::TaskReviewDecision::Return);
    s.drive(3_000);
    assert_eq!(s.claimed(), card, "given again");
    let run = s.run();
    assert_eq!(run.used.tasks_taken, 1, "not let go of and taken afresh");
    assert_eq!(run.run.map(|r| r.loop_count), Some(1));
    s.end();
}

/// t-17069: work the person returns, or a card they take back, is in the Backlog and no flow takes it, whether the flow waits, is stopped
/// or has no run of it any more; put in To do, it is taken as a new one. A flow that draws a way for returned work keeps the card in To do.
#[test]
fn a_card_the_person_returns_or_takes_back_waits_in_the_backlog() {
    let ask = "review\"\n\n[[steps]]\nid = \"review\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n";
    let roads = [
        "waiting",
        "stopped",
        "ended",
        "kept",
        "taken-back",
        "given-back-edge",
    ];
    for road in roads {
        let way = if road == "kept" {
            "returned = { to = \"give\", max = 2 }\n"
        } else {
            ""
        };
        // t-17069, the lead's word: a way drawn for a card given back is gone whole, also for one the person takes back.
        let rest = if road == "given-back-edge" {
            format!("{HOLD}take\"\ngiven_back = {{ to = \"give\", max = 3 }}\n")
        } else {
            format!("{HOLD}{ask}{way}")
        };
        let mut s = Stand::new(&format!("backlog-{road}"), &rest, D2, true);
        let card = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        assert_eq!(s.claimed(), card, "{road}");
        s.drive(1_000);
        let sha256 = s.run().sha256;
        if road == "taken-back" || road == "given-back-edge" {
            let take = v::TaskTakeBack {
                project_id: "p".into(),
                task_id: card.clone(),
                claim_revision: claim_of(&s, &card),
                ..Default::default()
            };
            s.hub.task_take_back("owner", &take, s.now).unwrap();
            // The agent reports in that very moment: too late.
            let report = format!(r#"{{"task_id":"{card}","summary":"done"}}"#);
            assert!(
                !done(&s.call("n2", "d2", "task_complete", &report)),
                "{road}"
            );
        } else {
            let report = format!(r#"{{"task_id":"{card}","summary":"done"}}"#);
            assert!(done(&s.call("n2", "d2", "task_complete", &report)));
            s.drive(2_000);
            match road {
                "stopped" | "kept" => stop(&s, &sha256),
                "ended" => {
                    let stop = v::CommandRequest {
                        command: Some(Cmd::FlowStop(v::FlowStop {
                            project_id: "p".into(),
                            flow_sha256: sha256.to_vec(),
                            task_id: card.clone(),
                        })),
                        ..Default::default()
                    };
                    s.hub
                        .shared_flow_command(&stop, "owner", s.now)
                        .unwrap()
                        .unwrap();
                }
                _ => {}
            }
            review(&s, &card, v::TaskReviewDecision::Return);
        }
        let stage = |s: &Stand| {
            let row = s.hub.boards.board_task("p", &card).unwrap();
            assert_eq!(row.status, TaskStatus::Open, "{road}");
            row.fields.map_or(0, |f| f.stage)
        };
        if road == "given-back-edge" {
            assert_eq!(stage(&s), v::TaskStage::Todo as i32, "{road}");
            s.drive(10_000);
            assert_eq!(s.claimed(), card, "{road}: given once more, as drawn");
            s.end();
            continue;
        }
        if road == "kept" {
            assert_eq!(stage(&s), v::TaskStage::Todo as i32, "{road}");
            s.end();
            continue;
        }
        assert_eq!(stage(&s), 0, "{road}: in the Backlog");
        s.now += 100_000;
        if road == "stopped" {
            s.enable().unwrap();
        }
        for at in 0..4 {
            s.drive(at * 1_000);
        }
        assert!(s.sent().0.is_empty(), "{road}: nobody is given it");
        assert!(s.run().task.is_none(), "{road}: no flow has it");
        assert_eq!(stage(&s), 0, "{road}: still there");
        let fields = s.hub.boards.board_task("p", &card).unwrap().fields.unwrap();
        let mark = (fields.released_by, fields.release_reason);
        assert_eq!(mark, Default::default(), "{road}: no flow set it aside");
        if road == "taken-back" {
            let request = v::TaskRead {
                project_id: "p".into(),
                task_id: card.clone(),
            };
            let history = s.hub.task_read(&request, None, s.now).unwrap().history;
            let ended = history.iter().filter(|e| e.text.contains("· task_gone ·"));
            assert_eq!(ended.count(), 1, "{history:?}");
        }
        let to_do = v::board_edit::Edit::Change(v::BoardTaskChange {
            task_id: card.clone(),
            stage: Some(v::TaskStage::Todo as i32),
            ..Default::default()
        });
        board_edit(&s, to_do);
        s.drive(5_000);
        assert_eq!(s.claimed(), card, "{road}: taken as a new one");
        s.end();
    }
}

/// t-17210: the agent gave the card back with a reason while the flow stood, and the person put it in the Backlog: started again, the flow
/// gives it to nobody, also along a way drawn for a card given back, and does not block it.
#[test]
fn a_card_given_back_with_a_reason_is_the_persons_in_the_backlog() {
    for back in ["", "given_back = \"give\"\n"] {
        let rest = format!("{HOLD}take\"\n{back}");
        let mut s = Stand::new(&format!("reason-{}", back.len()), &rest, D2, true);
        let card = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        assert_eq!(s.claimed(), card);
        s.drive(1_000);
        let sha256 = s.run().sha256;
        stop(&s, &sha256);
        let no = format!(r#"{{"task_id":"{card}","reason":"cannot"}}"#);
        assert!(done(&s.call("n2", "d2", "task_release", &no)));
        let aside = v::board_edit::Edit::Change(v::BoardTaskChange {
            task_id: card.clone(),
            stage: Some(0),
            ..Default::default()
        });
        board_edit(&s, aside);
        s.now += 100_000;
        s.enable().unwrap();
        for at in 0..4 {
            s.drive(at * 1_000);
        }
        assert!(s.sent().0.is_empty(), "{back}: nobody is given it");
        assert!(s.run().task.is_none(), "{back}");
        let row = s.hub.boards.board_task("p", &card).unwrap();
        let fields = row.fields.unwrap();
        assert_eq!(
            (row.status, fields.stage, fields.release_reason.as_str()),
            (TaskStatus::Open, 0, "cannot"),
            "{back}"
        );
        s.end();
    }
}

/// t-17210: an agent's no at an `ask` is not the person's Return: the way drawn for a Return is not taken, and the card goes to Blocked with
/// the leader told.
#[test]
fn an_agents_no_at_an_ask_is_not_the_persons_return() {
    let ask = "ask\"\n\n[[steps]]\nid = \"ask\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\nreturned = \"give\"\n";
    let mut s = Stand::new("no-at-ask", ask, D2, true);
    let card = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    assert_eq!(s.claimed(), card);
    s.drive(1_000);
    let no = format!(r#"{{"task_id":"{card}","reason":"cannot"}}"#);
    assert!(done(&s.call("n2", "d2", "task_release", &no)));
    for at in 2..7 {
        s.drive(at * 1_000);
    }
    assert!(s.sent().0.is_empty(), "nobody is given it");
    let fields = s.hub.boards.board_task("p", &card).unwrap().fields.unwrap();
    assert_eq!(fields.released_by, "flow", "{}", fields.release_reason);
    s.end();
}

/// t-17210: the agent said no, took the card again by itself before the flow looked, and reported. The person's Return is theirs and takes
/// the way drawn for it: the reason of before says nothing any more.
#[test]
fn a_return_is_the_persons_also_with_an_old_reason_on_the_card() {
    let ask = "ask\"\n\n[[steps]]\nid = \"ask\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\nreturned = \"give\"\n";
    let mut s = Stand::new("return-old-reason", ask, D2, true);
    let card = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    assert_eq!(s.claimed(), card);
    s.drive(1_000);
    let sha256 = s.run().sha256;
    stop(&s, &sha256);
    let no = format!(r#"{{"task_id":"{card}","reason":"cannot"}}"#);
    assert!(done(&s.call("n2", "d2", "task_release", &no)));
    let claim = format!(r#"{{"task_id":"{card}"}}"#);
    assert!(done(&s.call("n2", "d2", "task_claim", &claim)));
    let report = format!(r#"{{"task_id":"{card}","summary":"done"}}"#);
    assert!(done(&s.call("n2", "d2", "task_complete", &report)));
    s.now += 100_000;
    s.enable().unwrap();
    s.drive(0);
    review(&s, &card, v::TaskReviewDecision::Return);
    for at in 1..6 {
        s.drive(at * 1_000);
    }
    assert_eq!(s.claimed(), card, "given along the way for a Return");
    s.end();
}

/// t-17210: an agent's no is not the person's Return, and one word is read once. The flow tells of the no, and at its `ask` the card goes
/// to Blocked, not back to the agent; of a Return it tells once too, and the card stays in the Backlog.
#[test]
fn a_no_and_a_return_are_each_read_once_for_what_they_are() {
    for road in ["no", "return"] {
        let (next, returned) = match road {
            "no" => ("ask\"\ngiven_back = \"say", "give"),
            _ => ("ask", "say"),
        };
        let say = "[[steps]]\nid = \"say\"\nkind = \"message\"\nto = \"leader\"\ntext = \"look\"\nnext = \"ask\"\n\n";
        let ask = format!(
            "[[steps]]\nid = \"ask\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\nreturned = \"{returned}\"\n"
        );
        let mut s = Stand::new(
            &format!("once-{road}"),
            &format!("{HOLD}{next}\"\n\n{say}{ask}"),
            D2,
            true,
        );
        let card = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        assert_eq!(s.claimed(), card);
        s.drive(1_000);
        if road == "no" {
            let no = format!(r#"{{"task_id":"{card}","reason":"cannot"}}"#);
            assert!(done(&s.call("n2", "d2", "task_release", &no)));
        } else {
            let report = format!(r#"{{"task_id":"{card}","summary":"done"}}"#);
            assert!(done(&s.call("n2", "d2", "task_complete", &report)));
            s.drive(2_000);
            review(&s, &card, v::TaskReviewDecision::Return);
        }
        for at in 3..9 {
            s.drive(at * 1_000);
        }
        assert!(s.sent().0.is_empty(), "{road}: nobody is given it");
        assert!(s.run().task.is_none(), "{road}");
        let row = s.hub.boards.board_task("p", &card).unwrap();
        let fields = row.fields.unwrap();
        let by = if road == "no" { "flow" } else { "" };
        assert_eq!(fields.released_by, by, "{road}: {}", fields.release_reason);
        let request = v::TaskRead {
            project_id: "p".into(),
            task_id: card.clone(),
        };
        let history = s.hub.task_read(&request, None, s.now).unwrap().history;
        let said = history.iter().filter(|e| e.text.contains("say · messaged"));
        assert_eq!(said.count(), 1, "{road}: {history:?}");
        s.end();
    }
}

/// t-17069: the agent's report came first, so the person's take-back of that moment is refused and the flow goes on with the report.
#[test]
fn a_take_back_after_the_report_is_refused() {
    let rest = format!("{HOLD}review\"\n\n[[steps]]\nid = \"review\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n");
    let mut s = Stand::new("take-back-late", &rest, D2, true);
    let card = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    assert_eq!(s.claimed(), card);
    s.drive(1_000);
    let take = v::TaskTakeBack {
        project_id: "p".into(),
        task_id: card.clone(),
        claim_revision: claim_of(&s, &card),
        ..Default::default()
    };
    let report = format!(r#"{{"task_id":"{card}","summary":"done"}}"#);
    assert!(done(&s.call("n2", "d2", "task_complete", &report)));
    assert!(s.hub.task_take_back("owner", &take, s.now).is_err());
    s.drive(2_000);
    let row = s.hub.boards.board_task("p", &card).unwrap();
    assert_eq!(row.status, TaskStatus::Review);
    assert_eq!(s.run().task.as_deref(), Some(card.as_str()));
    s.end();
}

/// t-17328, t-17708: a machine that was away and refused the word of a take-back hears it again every half minute, also once the flow has
/// given that very card to the same agent anew. While that give is not claimed the word goes out behind it, never before, so the machine
/// knows that it speaks of an earlier one (`HubTeams::gives_seen` there). From the claim on it is not said again.
#[test]
fn a_take_back_said_again_goes_behind_the_new_give_and_ends_with_its_claim() {
    let (mut s, card) = waits_on_its_machine("take-back-again");
    drop(s.links.remove(1));
    let take = v::TaskTakeBack {
        project_id: "p".into(),
        task_id: card.clone(),
        claim_revision: claim_of(&s, &card),
        ..Default::default()
    };
    s.hub.task_take_back("owner", &take, s.now).unwrap();
    let to_do = v::board_edit::Edit::Change(v::BoardTaskChange {
        task_id: card.clone(),
        stage: Some(v::TaskStage::Todo as i32),
        ..Default::default()
    });
    board_edit(&s, to_do);
    let at = s.now + 2_000;
    let capabilities = vec![
        "task.dispatch".to_string(),
        agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
    ];
    let (link, rx, _) = s.hub.node_link_opened("n2", capabilities, at).unwrap();
    s.links.push((link, rx));
    // What `n2` is sent, in order; it takes no post: its agent is not there yet.
    let said = |s: &mut Stand| {
        let (mut words, mut give) = (Vec::new(), Vec::new());
        while let Ok(item) = s.links[1].1.try_recv() {
            let crate::router::ToNode::Command { request, reply, .. } = item else {
                continue;
            };
            match request.command {
                Some(Cmd::TaskDispatch(d)) => {
                    assert_eq!((&d.task_id, d.agent_id.as_str()), (&card, "d2"));
                    words.push("give");
                    give = d.dispatch_ref;
                }
                Some(Cmd::MeshPost(p))
                    if p.body == agora_mesh::broker::task_taken_back_body(&card) =>
                {
                    words.push("taken back");
                    let _ = reply.send(v::CommandResponse {
                        result: Some(v::command_response::Result::Err(v::ErrorInfo::default())),
                        ..Default::default()
                    });
                }
                _ => {}
            }
        }
        (words, give)
    };
    assert_eq!(said(&mut s).0, ["taken back"], "as it is linked again");
    s.hub.tick_take_backs(at + 1);
    s.drive(3_000);
    s.drive(4_000);
    let before = s.run();
    s.hub.tick_take_backs(at + 30_000);
    let (words, give) = said(&mut s);
    assert_eq!(words, ["give", "taken back"]);
    let claim = format!(r#"{{"task_id":"{card}"}}"#);
    assert!(done(&s.call_with("n2", "d2", "task_claim", &claim, &give)));
    s.hub
        .flow_give_answered("p", &give, &before, GiveAnswer::Done, at + 30_001);
    s.hub.tick_take_backs(at + 30_002);
    s.hub.tick_take_backs(at + 60_100);
    assert!(said(&mut s).0.is_empty(), "it has the card again");
    assert_eq!(s.status(&card), TaskStatus::Claimed);
    s.end();
}

/// t-17069: the reviewer said no, with no way drawn for that, and the person returned the work. The flow's next run of the card gives it
/// with the reviewer's reason and closes that review, also after the owner set the flow up anew. Not when a flow of another name takes it.
#[test]
fn the_next_run_of_returned_work_takes_the_refused_reviews_reason_along() {
    let two: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let rest = format!(
        "{HOLD}look\"\n\n[[steps]]\nid = \"look\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"read\"\n\n\
         [[steps]]\nid = \"read\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n"
    );
    // Gives go out until one is claimed: who, which card, and what the claim answered.
    let given = |s: &mut Stand, from: u64| -> (String, String, String, String) {
        for at in from..from + 12 {
            s.drive(at * 1_000);
            let Some((node, d)) = s.sent().0.pop() else {
                continue;
            };
            let before = s.run();
            let claim = format!(r#"{{"task_id":"{}"}}"#, d.task_id);
            let a = s.call_with(&node, &d.agent_id, "task_claim", &claim, &d.dispatch_ref);
            let answer = if done(&a) {
                GiveAnswer::Done
            } else {
                GiveAnswer::Refused(ErrorCode::TaskReviewerIsAuthor, String::new())
            };
            let now = s.now + at * 1_000;
            s.hub
                .flow_give_answered("p", &d.dispatch_ref, &before, answer, now);
            if done(&a) {
                return (node, d.agent_id, d.task_id, format!("{:?}", a.verdict));
            }
        }
        panic!("nothing was given");
    };
    for road in ["same", "set-up-again", "other-name"] {
        let mut s = Stand::new(&format!("left-review-{road}"), &rest, two, true);
        let card = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        let (node, agent, work, answer) = given(&mut s, 0);
        assert_eq!(work, card);
        assert!(!answer.contains("flow_review_note"), "{answer}");
        let report = format!(r#"{{"task_id":"{card}","summary":"done"}}"#);
        s.drive(13_000);
        assert!(done(&s.call(&node, &agent, "task_complete", &report)));
        let (node, agent, look, _) = given(&mut s, 14);
        assert_ne!(look, card, "the review");
        let no = format!(r#"{{"task_id":"{look}","reason":"line 4 is wrong"}}"#);
        assert!(done(&s.call(&node, &agent, "task_release", &no)));
        s.drive(27_000);
        s.drive(28_000);
        assert!(s.run().task.is_none(), "{road}: the run ended");
        review(&s, &card, v::TaskReviewDecision::Return);
        let archived = |s: &Stand| {
            let row = s.hub.boards.board_task("p", &look).unwrap();
            row.fields.unwrap().archived
        };
        assert!(!archived(&s), "{road}");
        if road != "same" {
            let sha256 = s.run().sha256;
            stop(&s, &sha256);
            // Another version of its text, under the same name or under another.
            s.flow.extend(b"\n# again\n");
            if road == "other-name" {
                s.name = "other";
                let text = String::from_utf8(s.flow.clone()).unwrap();
                s.flow = text.replacen("\"triage\"", "\"other\"", 1).into_bytes();
            }
            s.enable().unwrap();
        }
        let to_do = v::board_edit::Edit::Change(v::BoardTaskChange {
            task_id: card.clone(),
            stage: Some(v::TaskStage::Todo as i32),
            ..Default::default()
        });
        board_edit(&s, to_do);
        let (_, _, again, answer) = given(&mut s, 29);
        assert_eq!(again, card, "{road}");
        let ours = road != "other-name";
        assert_eq!(answer.contains("line 4 is wrong"), ours, "{road}: {answer}");
        assert_eq!(archived(&s), ours, "{road}");
        s.end();
    }
}

/// t-16565: a card the person returned was given again, and the flow was stopped right after that give, whose agent ended without a word.
/// The give says when it was made, so the return before it is no answer to it: enabled again, the flow gives the card again and has nothing to
/// say to the leader. A return after the give is an answer, and goes along its edge.
#[test]
fn a_give_the_flow_was_stopped_at_is_told_from_an_older_return() {
    let rest = format!(
        "{HOLD}review\"\n\n[[steps]]\nid = \"review\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n\
         returned = {{ to = \"give\", max = 3 }}\n"
    );
    let mut s = Stand::new("give-time", &rest, D2, true);
    let card = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    assert_eq!(s.claimed(), card);
    s.drive(1_000);
    let report = format!(r#"{{"task_id":"{card}","summary":"done"}}"#);
    assert!(done(&s.call("n2", "d2", "task_complete", &report)));
    s.drive(2_000);
    review(&s, &card, v::TaskReviewDecision::Return);
    s.drive(3_000);
    assert_eq!(s.claimed(), card, "given again");
    let given = s.run().run.unwrap();
    assert!(
        matches!(given.phase, agora_core::flow_run::Phase::Given { at_ms, .. } if at_ms == s.now + 3_000),
        "{:?}",
        given.phase
    );
    posts(&mut s);
    let sha256 = s.run().sha256;
    stop(&s, &sha256);
    say(&s, "n2", vec![ended("d2")]);
    // What an agent that ended held goes back with the next call of the board.
    assert!(done(&s.call("n2", "lead", "task_list", "{}")));
    s.enable().unwrap();
    let run = s.run().run.unwrap();
    assert_eq!(
        run.phase,
        agora_core::flow_run::Phase::At,
        "at its give again"
    );
    assert_eq!(run.loop_count, 1, "nothing was returned since");
    assert_eq!(posts(&mut s), []);
    s.end();
}

/// t-16033: a card that opens while the flow is stopped, by any hand but a person's move, stays in To do, so the flow goes on with it when it
/// is enabled again: its agent's session ended, the person returned the work, the machine gave the give back untyped, or an agent handed
/// the card on and its new holder ended.
#[test]
fn a_card_nobody_took_out_of_to_do_goes_on_when_the_flow_is_enabled_again() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let ask = "review\"\n\n[[steps]]\nid = \"review\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\nreturned = { to = \"give\", max = 2 }\n";
    for road in ["ended", "returned", "untyped", "handed-on"] {
        let returned = road == "returned";
        let rest = if returned {
            format!("{HOLD}{ask}")
        } else {
            format!("{HOLD}take\"\n")
        };
        let mut s = Stand::new(&format!("to-do-{road}"), &rest, both, returned);
        let card = s.add("First", v::TaskStage::Todo);
        s.add("Second", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        assert_eq!(s.claimed(), card, "{road}");
        s.drive(1_000);
        let holder = s.run().given_agent.unwrap();
        let (node, agent) = holder.split_once('/').unwrap();
        let sha256 = s.run().sha256;
        if returned {
            let report = format!(r#"{{"task_id":"{card}","summary":"done"}}"#);
            assert!(done(&s.call(node, agent, "task_complete", &report)));
            s.drive(2_000);
        }
        stop(&s, &sha256);
        match road {
            "ended" => say(&s, node, vec![ended(agent)]),
            "returned" => review(&s, &card, v::TaskReviewDecision::Return),
            "untyped" => {
                let claim = claim_of(&s, &card);
                let args = format!(r#"{{"task_id":"{card}","claim_revision":"{claim}"}}"#);
                assert!(done(&s.call(node, agent, "task_dispatch_release", &args)));
            }
            _ => {
                let (to_node, to) = [("n1", "d1"), ("n2", "d2")]
                    .into_iter()
                    .find(|(_, other)| *other != agent)
                    .unwrap();
                let hand =
                    format!(r#"{{"to":"{to_node}/{to}","task_id":"{card}","summary":"half"}}"#);
                assert!(done(&s.call(node, agent, "handoff", &hand)));
                say(&s, to_node, vec![ended(to)]);
            }
        }
        // What an agent that ended held goes back with the next call of the board.
        assert!(done(&s.call("n2", "lead", "task_list", "{}")), "{road}");
        let row = s.hub.boards.board_task("p", &card).unwrap();
        assert_eq!(row.status, TaskStatus::Open, "{road}");
        let stage = row.fields.map_or(0, |f| f.stage);
        assert_eq!(stage, v::TaskStage::Todo as i32, "{road}");
        s.now += 100_000;
        s.enable().unwrap();
        // Not let go of and taken afresh: it is first in To do, so only the run itself shows that.
        let kept = s.run();
        assert_eq!(kept.task.as_deref(), Some(card.as_str()), "{road}");
        assert!(kept.run.is_some(), "{road}");
        for at in 0..4 {
            s.drive(at * 1_000);
        }
        assert_eq!(s.claimed(), card, "{road}: the same card goes on");
        s.end();
    }
}

/// t-17137: the person sends the card to Review while its agent still holds it, and a check comes next. That agent reported nothing, so
/// no check runs in its folder: the run ends and the card stays in Review for the person.
#[test]
fn a_card_the_person_sent_to_review_is_never_checked_in_an_agents_folder() {
    let mut s = Stand::new("sent-by-hand", &format!("{HOLD}{CHECK}"), D2, true);
    let task = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    s.claimed();
    s.drive(1_000);
    let claim_revision = claim_of(&s, &task);
    let finish = v::BoardTaskFinish {
        task_id: task.clone(),
        target: v::TaskFinishTarget::Review as i32,
        claim_revision,
        ..Default::default()
    };
    board_edit(&s, v::board_edit::Edit::Finish(finish));
    s.drive(2_000);
    s.drive(3_000);
    let (_, checks) = s.sent();
    assert!(checks.is_empty(), "asked of {}", checks[0].agent_id);
    assert_eq!((s.run().task, s.run().run), (None, None));
    assert_eq!(s.run().state, FlowState::Enabled);
    assert_eq!(s.status(&task), TaskStatus::Review);
    s.end();
}

/// The agent that has `task` reports it, and the flow's review of it is given to the other one: who holds it, and its card.
fn reviewer_given(s: &mut Stand, task: &str) -> (String, String, String) {
    let author = s.run().given_agent.unwrap();
    let (node, agent) = author.split_once('/').unwrap();
    let report = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
    assert!(done(&s.call(node, agent, "task_complete", &report)));
    let mut held = None;
    for at in 2..12 {
        s.drive(at * 1_000);
        let Some((node, d)) = s.sent().0.pop() else {
            continue;
        };
        let before = s.run();
        let claim = format!(r#"{{"task_id":"{}"}}"#, d.task_id);
        let a = s.call_with(&node, &d.agent_id, "task_claim", &claim, &d.dispatch_ref);
        let answer = if done(&a) {
            GiveAnswer::Done
        } else {
            GiveAnswer::Refused(ErrorCode::TaskReviewerIsAuthor, String::new())
        };
        let now = s.now + at * 1_000;
        s.hub
            .flow_give_answered("p", &d.dispatch_ref, &before, answer, now);
        if done(&a) {
            held = Some((node, d.agent_id, d.task_id));
            break;
        }
    }
    held.expect("a review was given")
}

/// t-17137: the person takes the flow's review card from its reviewer, or marks it done: they look at the work themselves. No reviewer is asked
/// again, also after the hub started anew in between; the leader is told once, the work waits in Review, and the person's Accept goes the
/// way of the `ask`.
#[test]
fn a_review_card_the_person_takes_over_is_given_to_nobody() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let rest = format!(
        "{HOLD}look\"\n\n[[steps]]\nid = \"look\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"read\"\n\n\
         [[steps]]\nid = \"read\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"mine\"\n\n\
         [[steps]]\nid = \"mine\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n"
    );
    for (way, restart) in [("back", false), ("back", true), ("done", false)] {
        let what = format!("{way} {restart}");
        let mut s = Stand::new(&format!("over-{way}-{restart}"), &rest, both, true);
        s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        let task = s.claimed();
        s.drive(1_000);
        let (.., card) = reviewer_given(&mut s, &task);
        s.drive(20_000);
        if restart {
            again(&mut s, None);
        }
        posts(&mut s);
        let claim_revision = claim_of(&s, &card);
        if way == "back" {
            let take = v::TaskTakeBack {
                project_id: "p".into(),
                task_id: card.clone(),
                claim_revision,
                ..Default::default()
            };
            s.hub.task_take_back("owner", &take, s.now).unwrap();
        } else {
            let finish = v::BoardTaskFinish {
                task_id: card.clone(),
                target: v::TaskFinishTarget::Done as i32,
                claim_revision,
                ..Default::default()
            };
            board_edit(&s, v::board_edit::Edit::Finish(finish));
        }
        for at in [21_000, 60_000, 200_000] {
            s.drive(at);
        }
        let (gives, _) = s.sent();
        assert!(gives.is_empty(), "{what}: given to {}", gives[0].1.agent_id);
        let run = s.run();
        assert_eq!(run.review_task, None, "{what}");
        assert_eq!(run.task.as_deref(), Some(task.as_str()), "{what}");
        assert_eq!(
            run.run.map(|r| (r.step, r.paused)),
            Some((5, None)),
            "{what}"
        );
        assert_eq!(s.status(&task), TaskStatus::Review, "{what}");
        review(&s, &task, v::TaskReviewDecision::Accept);
        s.drive(201_000);
        assert_eq!((s.run().task, s.run().run), (None, None), "{what}");
        assert_eq!(s.status(&task), TaskStatus::Done, "{what}");
        s.end();
    }
}

/// t-17137: the person returns the work while its check is out, and the check fails: their word decides. With a way drawn for returned work the
/// card goes along that one, not to where a failed check leads; without one it is theirs.
#[test]
fn a_return_while_the_check_is_out_goes_before_the_checks_answer() {
    use agora_mesh::flow_drive::Checked;
    for drawn in [true, false] {
        let returned = if drawn {
            "returned = { to = \"give\", max = 2, note = \"The person returned it.\" }\n"
        } else {
            ""
        };
        let rest = format!(
            "{HOLD}tests\"\n\n[[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = [\"true\"]\nnext = \"passed\"\n\n\
             [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"mine\"\n\
             if_false = {{ to = \"give\", max = 2, note = \"The check failed.\" }}\n\n\
             [[steps]]\nid = \"mine\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n{returned}"
        );
        let mut s = Stand::new(&format!("return-checked-{drawn}"), &rest, D2, true);
        let card = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        s.claimed();
        s.drive(1_000);
        let report = format!(r#"{{"task_id":"{card}","summary":"done"}}"#);
        assert!(done(&s.call("n2", "d2", "task_complete", &report)));
        s.drive(2_000);
        let (_, checks) = s.sent();
        assert_eq!(checks.len(), 1, "the check is out");
        let id = checks[0].run_id.clone().try_into().unwrap();
        s.now += 2_500;
        review(&s, &card, v::TaskReviewDecision::Return);
        s.hub.check_came_back(&id);
        let failed = Checked::Ran {
            outcome: false,
            tail: None,
        };
        s.hub.flow_check_answered("p", id, failed, s.now + 500);
        s.drive(1_500);
        let (gives, _) = s.sent();
        if drawn {
            assert_eq!(gives.len(), 1, "{:?}", s.run());
            let (node, d) = &gives[0];
            let args = format!(r#"{{"task_id":"{card}"}}"#);
            let a = s.call_with(node, &d.agent_id, "task_claim", &args, &d.dispatch_ref);
            let said = format!("{a:?}");
            assert!(said.contains("The person returned it."), "{said}");
            assert!(!said.contains("The check failed."), "{said}");
        } else {
            assert!(gives.is_empty(), "given to {}", gives[0].1.agent_id);
            assert_eq!((s.run().task, s.run().run), (None, None));
            assert_eq!(s.status(&card), TaskStatus::Open);
        }
        s.end();
    }
}

/// t-17137: on the shared board a way that only tells of a take-back or a Return is followed whole: the leader hears of it once, the card is in
/// the Backlog for the person, and no flow gives it.
#[test]
fn a_way_that_only_tells_of_it_is_followed_and_the_card_stays_the_persons() {
    let rest = format!(
        "{HOLD}mine\"\ngiven_back = \"say\"\n\n\
         [[steps]]\nid = \"mine\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\nreturned = \"say\"\n\n\
         [[steps]]\nid = \"say\"\nkind = \"message\"\nto = \"leader\"\ntext = \"It came back.\"\nnext = \"take\"\n"
    );
    for returned in [false, true] {
        let mut s = Stand::new(&format!("only-told-{returned}"), &rest, D2, true);
        let card = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        assert_eq!(s.claimed(), card);
        s.drive(1_000);
        if returned {
            let report = format!(r#"{{"task_id":"{card}","summary":"done"}}"#);
            assert!(done(&s.call("n2", "d2", "task_complete", &report)));
            s.drive(2_000);
            posts(&mut s);
            review(&s, &card, v::TaskReviewDecision::Return);
        } else {
            posts(&mut s);
            let take = v::TaskTakeBack {
                project_id: "p".into(),
                task_id: card.clone(),
                claim_revision: claim_of(&s, &card),
                ..Default::default()
            };
            s.hub.task_take_back("owner", &take, s.now).unwrap();
        }
        let mut told = 0;
        for at in [3_000, 4_000, 5_000, 60_000] {
            s.drive(at);
            let now = s.now + at;
            let sends = s.hub.take_notice_sends();
            told += sends
                .iter()
                .filter(|n| format!("{:?}", n.owed).contains("It came back."))
                .count();
            for send in sends {
                s.hub
                    .flow_notice_answered(send.owed, Some(&said(Ok(()))), now);
            }
        }
        assert_eq!(told, 1, "{returned}");
        assert!(s.sent().0.is_empty(), "{returned}: given to nobody");
        let row = s.hub.boards.board_task("p", &card).unwrap();
        assert_eq!(row.status, TaskStatus::Open, "{returned}");
        assert_eq!(row.fields.unwrap().stage, 0, "{returned}: in the Backlog");
        assert_eq!((s.run().task, s.run().run), (None, None), "{returned}");
        s.end();
    }
}

/// t-17137: a review its agent held when the hub was updated has no mark of To do yet. The flow's first pass sets it, so an agent that ends
/// without a word is not read as a person who took the review over: it is given again.
#[test]
fn a_review_given_before_the_update_is_not_read_as_taken_over() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let rest = format!(
        "{HOLD}look\"\n\n[[steps]]\nid = \"look\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"read\"\n\n\
         [[steps]]\nid = \"read\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n"
    );
    let mut s = Stand::new("unmarked", &rest, both, true);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    let task = s.claimed();
    s.drive(1_000);
    let (node, agent, card) = reviewer_given(&mut s, &task);
    s.hub.boards.to_backlog("p", &card);
    s.drive(20_000);
    let stage = |s: &Stand| {
        let row = s.hub.boards.board_task("p", &card).unwrap();
        row.fields.unwrap().stage
    };
    assert_eq!(stage(&s), v::TaskStage::Todo as i32);
    // Stored too, not only held.
    again(&mut s, None);
    assert_eq!(stage(&s), v::TaskStage::Todo as i32);
    posts(&mut s);
    let owner = format!("{node}/{agent}");
    assert!(s.hub.boards.release_for_test("p", &card, &owner));
    for at in [21_000, 22_000, 23_000] {
        s.drive(at);
    }
    assert_eq!(s.run().review_task.as_deref(), Some(card.as_str()));
    s.end();
}

const TELL_LEAD: &str = "hold\"\n\n[[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"tell\"\n\n\
    [[steps]]\nid = \"tell\"\nkind = \"message\"\nto = \"leader\"\ntext = \"real-step-notice\"\nnext = \"take\"\n";

/// t-17238: a REAL `message` step commits its notice row in the step's own transaction and re-sends it after a hub restart without ACK.
#[test]
fn real_message_step_persists_in_transaction_and_resends_after_restart() {
    let mut s = Stand::new("owed-real-step", TELL_LEAD, D2, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    posts(&mut s);
    s.drive(0); // take card -> give
    let task = s.claimed();
    report(&s, &task);
    s.drive(1_000); // runs `tell` message step -> stores notice in `store_board`
    let raw = s
        .hub
        .store()
        .setting(super::flow_owed::KEY)
        .unwrap()
        .expect("real message step must persist flow.owed_notices");
    let first_env = match super::flow_owed::parse_setting(&raw) {
        super::flow_owed::LoadOutcome::Loaded(env) => env,
        _ => panic!("expected valid envelope"),
    };
    assert!(
        first_env
            .rows
            .iter()
            .any(|r| r.text.contains("real-step-notice")),
        "real message step row missing: {first_env:?}"
    );
    // Restart WITHOUT sending Ok ACK.
    again(&mut s, None);
    posts(&mut s);
    s.drive(4_000);
    let sent = posts(&mut s);
    assert!(
        sent.iter()
            .any(|(_, _, body)| body.contains("real-step-notice")),
        "expected real notice re-sent after restart, got {sent:?}"
    );
    s.end();
}

/// t-17238: when `store_board` fails during a REAL `message` step, no notice row is written, `next_id` does not advance, and nothing is posted.
#[test]
fn real_message_step_store_board_failure_leaves_no_row_or_post() {
    let mut s = Stand::new("owed-real-fail", TELL_LEAD, D2, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    posts(&mut s);
    s.drive(0); // take card
    let task = s.claimed();
    report(&s, &task);
    {
        let db = rusqlite::Connection::open(s.dir.join("hub.db")).unwrap();
        db.execute_batch(
            "CREATE TRIGGER no_events BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'full'); END;",
        )
        .unwrap();
    }
    s.drive(1_000); // message step hits `store_board` failure
    assert!(
        s.hub
            .store()
            .setting(super::flow_owed::KEY)
            .unwrap()
            .is_none(),
        "failed message step must write no owed row"
    );
    assert!(
        posts(&mut s).is_empty(),
        "failed message step must send no notice"
    );
    s.end();
}

/// t-17238: corrupt row is cleared on load so a subsequent REAL `message` step persists cleanly.
#[test]
fn owed_notice_corrupt_row_resets_and_persists_next_real_step() {
    let mut s = Stand::new("owed-corrupt-real", TELL_LEAD, D2, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.hub
        .store()
        .set_setting(
            super::flow_owed::KEY,
            br#"{"next_id":"SECRET_SENTINEL_VALUE","rows":[]}"#,
        )
        .unwrap();
    again(&mut s, None);
    posts(&mut s);
    s.drive(0);
    let task = s.claimed();
    report(&s, &task);
    s.drive(1_000);
    let raw = s
        .hub
        .store()
        .setting(super::flow_owed::KEY)
        .unwrap()
        .expect("subsequent real step must persist");
    match super::flow_owed::parse_setting(&raw) {
        super::flow_owed::LoadOutcome::Loaded(env) => {
            assert!(env.rows.iter().any(|r| r.text.contains("real-step-notice")));
            assert!(env.next_id >= 2);
        }
        _ => panic!("expected valid envelope after corrupt reset + real step"),
    }
    s.end();
}

/// t-17238 (MUST 2): expired deferred rows are pruned so `owed_deferred_projects` stops retrying unloaded boards.
#[test]
fn owed_notice_deferred_row_expires_and_stops_retry() {
    let mut s = Stand::new("owed-def-exp", CHECK, D2, false);
    let mirror = super::flow_owed::OwedMirror {
        loaded: true,
        next_id: 1,
        ..Default::default()
    };
    let prep = mirror
        .prepare_commit("ghost", [9; 32], &[notice("ghost-msg")], |_| true, s.now)
        .unwrap();
    s.hub
        .store()
        .set_setting(super::flow_owed::KEY, &prep.setting.1)
        .unwrap();
    again(&mut s, None);
    s.hub.ensure_owed_flow_notices_loaded(s.now + 1_000);
    assert_eq!(s.hub.owed_deferred_projects(), vec!["ghost".to_string()]);
    s.hub
        .ensure_owed_flow_notices_loaded(s.now + agora_mesh::flow_stand::OWED_MS + 1_000);
    assert!(
        s.hub.owed_deferred_projects().is_empty(),
        "expired deferred row must be pruned"
    );
    s.end();
}

/// t-17238 (agent-305): when `prepare_commit` returns `None` despite notices (e.g. exhausted `u64` ids), a REAL message step still sends from memory.
#[test]
fn real_message_step_falls_back_to_memory_when_ids_exhausted() {
    let mut s = Stand::new("owed-exhausted", TELL_LEAD, D2, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    let bytes =
        serde_json::to_vec(&serde_json::json!({ "next_id": u64::MAX, "rows": [] })).unwrap();
    s.hub
        .store()
        .set_setting(super::flow_owed::KEY, &bytes)
        .unwrap();
    again(&mut s, None);
    posts(&mut s);
    s.drive(0);
    let task = s.claimed();
    report(&s, &task);
    s.drive(1_000);
    let sent = posts(&mut s);
    assert!(
        sent.iter()
            .any(|(_, _, body)| body.contains("real-step-notice")),
        "expected in-memory fallback post when ids are exhausted, got {sent:?}"
    );
    s.end();
}

/// t-17238 (M3.2): when `store_board` fails while an earlier notice row is already kept,
/// the retry stores and sends both the old and the new notice once each.
#[test]
fn real_message_step_store_fail_preserves_old_row_and_retry_keeps_both() {
    let mut s = Stand::new("owed-keep-old", TELL_LEAD, D2, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    let sha = s.hub.boards.flows("p")[0].0.sha256;
    let mirror = super::flow_owed::OwedMirror {
        loaded: true,
        next_id: 1,
        ..Default::default()
    };
    let prep = mirror
        .prepare_commit("p", sha, &[notice("old-kept")], |_| true, s.now)
        .unwrap();
    s.hub
        .store()
        .set_setting(super::flow_owed::KEY, &prep.setting.1)
        .unwrap();
    again(&mut s, None);
    s.drive(0);
    let task = s.claimed();
    report(&s, &task);
    {
        let db = rusqlite::Connection::open(s.dir.join("hub.db")).unwrap();
        db.execute_batch(
            "CREATE TRIGGER no_events BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'full'); END;",
        )
        .unwrap();
    }
    // Message step fails: old row must remain intact.
    s.drive(1_000);
    {
        let db = rusqlite::Connection::open(s.dir.join("hub.db")).unwrap();
        db.execute_batch("DROP TRIGGER no_events;").unwrap();
    }
    // Retry succeeds: both old and new notice are persisted once each.
    for at in 2..10 {
        s.drive(at * 1_000);
    }
    // The old one went alone, and nobody answers here: the new one goes once that post is given up.
    s.drive(130_000);
    let sent: Vec<String> = s
        .hub
        .take_notice_sends()
        .into_iter()
        .flat_map(|send| send.owed.into_iter().map(|o| o.notice.text))
        .collect();
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(sent[0], "old-kept");
    assert!(sent[1].contains("real-step-notice"), "{sent:?}");
    let raw = s
        .hub
        .store()
        .setting(super::flow_owed::KEY)
        .unwrap()
        .expect("envelope present after retry");
    match super::flow_owed::parse_setting(&raw) {
        super::flow_owed::LoadOutcome::Loaded(env) => {
            assert_eq!(env.rows.iter().filter(|r| r.text == "old-kept").count(), 1);
            assert_eq!(
                env.rows
                    .iter()
                    .filter(|r| r.text.contains("real-step-notice"))
                    .count(),
                1
            );
        }
        _ => panic!("expected both old and new notice in envelope"),
    }
    s.end();
}

/// t-17238: a persisted owed notice committed without an ACK is re-sent when the hub reopens on the same store, carrying its id.
#[test]
fn owed_notice_survives_hub_restart_when_unanswered() {
    let mut s = Stand::new("owed-restart", CHECK, D2, false);
    s.enable().unwrap();
    let sha = s.hub.boards.flows("p")[0].0.sha256;
    let mirror = super::flow_owed::OwedMirror {
        loaded: true,
        next_id: 1,
        ..Default::default()
    };
    let prep = mirror
        .prepare_commit("p", sha, &[notice("after-restart")], |_| true, s.now)
        .unwrap();
    s.hub
        .store()
        .set_setting(super::flow_owed::KEY, &prep.setting.1)
        .unwrap();
    again(&mut s, None);
    posts(&mut s);
    s.drive(4_000);
    let sent = posts(&mut s);
    assert!(
        sent.iter()
            .any(|(_, _, body)| body.contains("after-restart")),
        "expected persisted notice after restart, got {sent:?}"
    );
    s.end();
}

/// t-17238: once Ok is answered for that exact id, the row is removed while `next_id` stays high across restarts.
#[test]
fn owed_notice_cleared_after_ok_keeps_next_id_across_restart() {
    let mut s = Stand::new("owed-cleared", CHECK, D2, false);
    s.enable().unwrap();
    let sha = s.hub.boards.flows("p")[0].0.sha256;
    let mirror = super::flow_owed::OwedMirror {
        loaded: true,
        next_id: 5,
        ..Default::default()
    };
    let prep = mirror
        .prepare_commit("p", sha, &[notice("once-only")], |_| true, s.now)
        .unwrap();
    s.hub
        .store()
        .set_setting(super::flow_owed::KEY, &prep.setting.1)
        .unwrap();
    again(&mut s, None);
    posts(&mut s);
    s.drive(4_000);
    let sends = s.hub.take_notice_sends();
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0].owed[0].id, Some(5));
    for send in sends {
        s.hub
            .flow_notice_answered(send.owed, Some(&said(Ok(()))), s.now + 4_000);
    }
    let bytes = s
        .hub
        .store()
        .setting(super::flow_owed::KEY)
        .unwrap()
        .expect("envelope kept for next_id");
    match super::flow_owed::parse_setting(&bytes) {
        super::flow_owed::LoadOutcome::Loaded(env) => {
            assert!(env.rows.is_empty());
            assert_eq!(env.next_id, 6);
        }
        _ => panic!("expected clean empty envelope with next_id = 6"),
    }
    again(&mut s, None);
    posts(&mut s);
    s.drive(5_000);
    assert!(posts(&mut s).is_empty(), "cleared notice must not replay");
    s.end();
}

/// t-17238 (agent-69): rows older than `OWED_MS` (e.g. after rollback to an older hub and upgrade back) are dropped on load and not sent.
#[test]
fn owed_notice_older_than_one_hour_is_not_sent_at_load() {
    let mut s = Stand::new("owed-expired", CHECK, D2, false);
    s.enable().unwrap();
    let sha = s.hub.boards.flows("p")[0].0.sha256;
    let mirror = super::flow_owed::OwedMirror {
        loaded: true,
        next_id: 1,
        ..Default::default()
    };
    let prep = mirror
        .prepare_commit("p", sha, &[notice("stale-hour")], |_| true, s.now)
        .unwrap();
    s.hub
        .store()
        .set_setting(super::flow_owed::KEY, &prep.setting.1)
        .unwrap();
    s.now += agora_mesh::flow_stand::OWED_MS;
    again(&mut s, None);
    posts(&mut s);
    s.drive(4_000);
    let sent = posts(&mut s);
    assert!(
        !sent.iter().any(|(_, _, body)| body.contains("stale-hour")),
        "expired row must not be sent, got {sent:?}"
    );
    let bytes = s
        .hub
        .store()
        .setting(super::flow_owed::KEY)
        .unwrap()
        .expect("envelope kept for next_id");
    match super::flow_owed::parse_setting(&bytes) {
        super::flow_owed::LoadOutcome::Loaded(env) => {
            assert!(
                !env.rows.iter().any(|r| r.text.contains("stale-hour")),
                "expired row should be dropped"
            );
            assert!(env.next_id >= 2);
        }
        _ => panic!("expected expired row dropped with next_id >= 2"),
    }
    s.end();
}

/// t-17238: corrupt row is cleared on load so subsequent notices are persisted cleanly from the first one on.
#[test]
fn owed_notice_corrupt_row_resets_cleanly_on_load() {
    let mut s = Stand::new("owed-corrupt", CHECK, D2, false);
    s.enable().unwrap();
    s.hub
        .store()
        .set_setting(
            super::flow_owed::KEY,
            br#"{"next_id":"SECRET_SENTINEL_VALUE","rows":[]}"#,
        )
        .unwrap();
    again(&mut s, None);
    s.hub.ensure_owed_flow_notices_loaded(s.now + 4_000);
    let bytes = s
        .hub
        .store()
        .setting(super::flow_owed::KEY)
        .unwrap()
        .expect("corrupt row overwritten with empty envelope");
    match super::flow_owed::parse_setting(&bytes) {
        super::flow_owed::LoadOutcome::Loaded(env) => {
            assert!(env.rows.is_empty());
            assert_eq!(env.next_id, 1);
        }
        _ => panic!("expected clean empty envelope after corrupt reset"),
    }
    s.end();
}

/// ADR-0169 Amendment F: on a board with Review a check that failed takes its report back, over a restart of the hub too. A person's word on
/// it that comes first stands, and one on the report that went back is refused; a report whose GitHub draft waits for the owner stays.
#[test]
fn a_failed_check_takes_back_the_report_nobody_decided() {
    use prost::Message;
    let back = format!("{HOLD}{CHECK}").replace(
        "if_false = \"take\"",
        "if_false = { to = \"give\", max = 1 }",
    );
    let decide = |s: &Stand, task: &str, decision: v::TaskReviewDecision| {
        let decide = v::TaskReviewDecide {
            project_id: "p".into(),
            task_id: task.into(),
            report_revision: 1,
            decision: decision as i32,
            return_note: String::new(),
        };
        s.hub.task_review_decide("owner", &decide, s.now)
    };
    let decided = |s: &Stand, task: &str| {
        let review = s.hub.boards.board_task("p", task).unwrap().review.unwrap();
        (review.metadata.state(), review.metadata.reviewer_id)
    };
    use v::TaskReviewDecision::{Accept, Return};
    for case in ["goes", "restart", "accept", "return", "draft"] {
        let (mut s, task, id) = checking_on(Stand::new(&format!("back-{case}"), &back, D2, true));
        if case == "draft" {
            let queue = v::ProjectGitHubDraftQueue {
                drafts: vec![v::GitHubActionDraft {
                    investigation_task_id: task.clone(),
                    ..Default::default()
                }],
                ..Default::default()
            };
            s.hub
                .store()
                .set_setting("github.drafts.p", &queue.encode_to_vec())
                .unwrap();
        }
        let failed = agora_mesh::flow_drive::Checked::Ran {
            outcome: false,
            tail: None,
        };
        s.hub.check_came_back(&id);
        s.hub.flow_check_answered("p", id, failed, s.now + 3_000);
        if case == "restart" {
            again(&mut s, None);
        }
        assert_eq!(s.run().said_of_report().as_deref(), Some("1 refused"));
        s.drive(4_000);
        if case == "draft" {
            assert!(s.sent().0.is_empty());
            assert_eq!(s.run().paused_why(), "refused");
            assert_eq!(s.status(&task), TaskStatus::Review);
            s.end();
            continue;
        }
        if let Some(word) = [("accept", Accept), ("return", Return)]
            .iter()
            .find(|(name, _)| *name == case)
        {
            // The give is on its way to the machine when the person decides: the claim is refused, and their word stands.
            decide(&s, &task, word.1).unwrap();
            let (gives, _) = s.sent();
            let (node, d) = &gives[0];
            let claim = format!(r#"{{"task_id":"{task}"}}"#);
            let a = s.call_with(node, &d.agent_id, "task_claim", &claim, &d.dispatch_ref);
            assert!(!done(&a), "{case}: {:?}", a.verdict);
            assert_eq!(decided(&s, &task).1, "owner", "{case}");
            s.end();
            continue;
        }
        assert_eq!(s.status(&task), TaskStatus::Review, "until it is claimed");
        assert_eq!(s.claimed(), task);
        assert_eq!(s.status(&task), TaskStatus::Claimed);
        let by_flow = (v::TaskReviewState::Returned, "flow:triage".to_owned());
        assert_eq!(decided(&s, &task), by_flow);
        for word in [Accept, Return] {
            assert!(decide(&s, &task, word).is_err(), "{case}: it went back");
        }
        assert_eq!(decided(&s, &task), by_flow);
        let kinds: Vec<v::TaskHistoryKind> = s
            .hub
            .lock()
            .task_history
            .for_task("p", &task)
            .map(|line| line.kind())
            .collect();
        assert!(kinds.contains(&v::TaskHistoryKind::Reopened), "{kinds:?}");
        assert!(!kinds.contains(&v::TaskHistoryKind::Returned), "{kinds:?}");
        s.drive(5_000);
        report(&s, &task);
        let review = s.hub.boards.board_task("p", &task).unwrap().review.unwrap();
        assert_eq!(review.metadata.report_revision, 2);
        s.end();
    }
}

/// t-15780: the flow took work whose check failed back and gave it again by itself. The card says so with the check's output under it, until the
/// agent reports anew; also when the hub started again meanwhile.
#[test]
fn the_card_keeps_the_failed_checks_output_until_the_next_report() {
    failed_check_output(false);
}

#[test]
fn not_delivered_keeps_the_note_and_output_when_work_went_back() {
    failed_check_output(true);
}

fn failed_check_output(lost: bool) {
    let note = "The tests failed. Their output is below.";
    let edge = format!("if_false = {{ to = \"give\", max = 2, note = \"{note}\", tail = true }}");
    let back = format!("{HOLD}{CHECK}").replace("if_false = \"take\"", &edge);
    let (mut s, task, id) =
        checking_on(Stand::new(&format!("output-stays-{lost}"), &back, D2, true));
    let card = |s: &Stand| {
        let (kept, flow) = s.hub.boards.flow("p").unwrap();
        let (statement, _) = agora_protocol::flow::record_parts(&kept.statement).unwrap();
        let card = flow.run.card(&statement);
        (card.note, card.check_output)
    };
    let shown = (note.to_string(), "2 failed".to_string());
    let failed = agora_mesh::flow_drive::Checked::Ran {
        outcome: false,
        tail: Some("2 failed".into()),
    };
    s.hub.check_came_back(&id);
    s.hub.flow_check_answered("p", id, failed, s.now + 3_000);
    assert_eq!(card(&s), shown, "before the give");
    s.drive(4_000);
    assert_eq!(s.claimed(), task);
    assert_eq!(card(&s), shown, "the give is out");
    s.drive(5_000);
    assert_eq!(card(&s), shown, "the agent works");
    again(&mut s, None);
    assert_eq!(card(&s), shown, "after a restart");
    if lost {
        let claim = claim_of(&s, &task);
        let seen = s.run().run.unwrap().seen;
        assert!(done(&given_back_untyped(
            &s,
            &task,
            claim,
            v::DispatchFailureReason::NotDelivered
        )));
        let run = s.run();
        assert_eq!(run.paused_why(), "");
        let run = run.run.unwrap();
        assert!(run.sent_back);
        assert_eq!(run.seen, seen);
        assert_eq!(card(&s), shown);
        s.drive(6_000);
        assert_eq!(s.claimed(), task);
        assert_eq!(card(&s), shown);
        s.now += 2_000;
    }
    s.drive(6_000);
    report(&s, &task);
    s.drive(7_000);
    assert_eq!(card(&s).1, "", "reported again");
    s.end();
}

/// t-17325: at a step that waits for the person's decision only their Return is one. It is read after a restart of the hub too, and a
/// card its agent left there afterwards is blocked, not given once more.
#[test]
fn only_the_persons_return_is_read_as_one() {
    let ask =
        "ask\"\n\n[[steps]]\nid = \"ask\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n\
        returned = { to = \"give\", max = 2 }\n";
    for case in ["goes", "restart"] {
        let mut s = Stand::new(&format!("only-return-{case}"), ask, D2, true);
        let task = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        s.claimed();
        s.drive(1_000);
        report(&s, &task);
        s.drive(2_000);
        let decide = v::TaskReviewDecide {
            project_id: "p".into(),
            task_id: task.clone(),
            report_revision: 1,
            decision: v::TaskReviewDecision::Return as i32,
            return_note: String::new(),
        };
        s.hub.task_review_decide("owner", &decide, s.now).unwrap();
        if case == "restart" {
            again(&mut s, None);
        }
        s.drive(4_000);
        assert_eq!(s.claimed(), task, "{case}: given again");
        s.drive(5_000);
        assert_eq!(s.run().said_of_report().as_deref(), Some("0 after 1"));
        say(&s, "n2", vec![ended("d2")]);
        // What an agent that ended held goes back with the next call of the board.
        s.call("n1", "lead", "task_list", "{}");
        for at in 6..12 {
            s.drive(at * 1_000);
        }
        assert!(s.sent().0.is_empty(), "{case}: nobody returned it again");
        let card = s.hub.boards.board_task("p", &task).unwrap();
        assert_eq!(card.status, TaskStatus::Open);
        let reason = card.fields.unwrap().release_reason;
        assert!(!reason.is_empty(), "{case}: blocked, and it says why");
        s.end();
    }
}

/// Amendment F: a machine of an earlier release does not claim a card in Review. The report stays with the person, the run pauses at the
/// give and the leader hears why, once. Started again after the update, the same way back is made, and counted once: it was drawn once.
#[test]
fn a_machine_that_takes_no_work_back_from_review_is_named_to_the_leader() {
    let back = format!("{HOLD}{CHECK}").replace(
        "if_false = \"take\"",
        "if_false = { to = \"give\", max = 1 }",
    );
    let stand = Stand::new("earlier-machine", &back, D2, true);
    let (mut s, task, id) = checking_on(stand);
    let failed = agora_mesh::flow_drive::Checked::Ran {
        outcome: false,
        tail: None,
    };
    s.hub.check_came_back(&id);
    s.hub
        .flow_check_answered("p", id, failed.clone(), s.now + 3_000);
    s.drive(4_000);
    let (gives, _) = s.sent();
    assert_eq!(gives.len(), 1);
    let refused = GiveAnswer::Refused(ErrorCode::TaskNotOpen, String::new());
    let before = s.run();
    s.hub.flow_give_answered(
        "p",
        &gives[0].1.dispatch_ref,
        &before,
        refused,
        s.now + 5_000,
    );
    assert_eq!(s.run().paused_why(), "earlier");
    assert_eq!(s.status(&task), TaskStatus::Review);
    posts(&mut s);
    let mut told = Vec::new();
    for at in 6..90 {
        s.drive(at * 1_000);
        told.extend(posts(&mut s));
    }
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!((told[0].0, told[0].1.as_str()), ("n2", "lead"));
    assert!(
        told[0].2.contains("may run an earlier version of"),
        "{told:?}"
    );
    s.now += 100_000;
    s.enable().unwrap();
    s.drive(0);
    assert_eq!(s.claimed(), task, "given again");
    assert_eq!(s.run().run.unwrap().loop_count, 1);
    // The next report fails too: the drawn way back is used up, so this one stays with the person.
    s.drive(1_000);
    report(&s, &task);
    s.drive(2_000);
    let (_, checks) = s.sent();
    let id = checks[0].run_id.clone().try_into().unwrap();
    s.hub.check_came_back(&id);
    s.hub.flow_check_answered("p", id, failed, s.now + 3_000);
    for at in 4..20 {
        s.drive(at * 1_000);
    }
    assert!(s.sent().0.is_empty(), "no second way back");
    assert_eq!(s.status(&task), TaskStatus::Review);
    s.end();
}

#[test]
fn not_delivered_retries_a_review_after_the_hub_also_restarted() {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let rest = format!(
        "{HOLD}look\"\n\n[[steps]]\nid = \"look\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"read\"\n\n\
         [[steps]]\nid = \"read\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"mine\"\n\n\
         [[steps]]\nid = \"mine\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n"
    );
    let mut s = Stand::new("lost-review", &rest, both, true);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    let task = s.claimed();
    s.drive(1_000);
    let (node, agent, card) = reviewer_given(&mut s, &task);
    s.drive(20_000);
    let claim = claim_of(&s, &card);
    again(&mut s, None);
    release_lost(&s, &node, &agent, &card, claim);
    assert_eq!(s.run().run.unwrap().step, 3);
    assert_eq!(s.run().review_task.as_ref(), Some(&card));
    s.end();
}

#[test]
fn not_delivered_never_revives_a_stopped_card_or_flow() {
    for whole in [true, false] {
        let (mut s, task) = waits_on_its_machine(&format!("stopped-lost-{whole}"));
        let claim = claim_of(&s, &task);
        let sha = s.run().sha256;
        let command = v::CommandRequest {
            command: Some(Cmd::FlowStop(v::FlowStop {
                project_id: "p".into(),
                flow_sha256: sha.to_vec(),
                task_id: if whole { String::new() } else { task.clone() },
            })),
            ..Default::default()
        };
        s.hub
            .shared_flow_command(&command, "owner", s.now)
            .unwrap()
            .unwrap();
        let _ = given_back_untyped(&s, &task, claim, v::DispatchFailureReason::NotDelivered);
        assert_ne!(s.status(&task), TaskStatus::Claimed);
        again(&mut s, None);
        for at in 4..10 {
            s.drive(at * 1_000);
            assert!(s.sent().0.is_empty());
        }
        s.end();
    }
}

#[test]
fn not_delivered_requires_the_original_claim_and_does_not_count_a_replay() {
    let (mut s, task) = waits_on_its_machine("lost-stale");
    let claim = claim_of(&s, &task);
    let lost = v::DispatchFailureReason::NotDelivered;
    let before = s.run();
    assert!(!done(&given_back_untyped(&s, &task, claim + 1, lost)));
    assert_eq!(s.run(), before);
    assert!(done(&given_back_untyped(&s, &task, claim, lost)));
    s.drive(2_000);
    assert_eq!(s.claimed(), task);
    assert!(!done(&given_back_untyped(&s, &task, claim, lost)));
    assert_eq!(s.status(&task), TaskStatus::Claimed);
    s.drive(3_000);
    assert!(s.sent().0.is_empty());
    assert_eq!(
        s.hub
            .lock()
            .task_history
            .for_task("p", &task)
            .filter(|e| e.reason() == lost)
            .count(),
        1
    );
    s.end();
}

#[test]
fn not_delivered_uses_a_free_agent_now() {
    let both = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let mut s = Stand::new("lost-busy", &format!("{HOLD}take\"\n"), both, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    let task = s.claimed();
    s.drive(1_000);
    let holder = s.run().given_agent.unwrap();
    let (node, agent) = holder.split_once('/').unwrap();
    s.hub.lock().view.apply(&Event {
        producer_id: node.into(),
        seq: 90,
        at_ms: s.now + 1_100,
        body: Some(Body::AgentStateChanged(v::AgentStateChanged {
            agent_id: agent.into(),
            state: v::AgentState::Working as i32,
            reported: true,
        })),
    });
    let claim = claim_of(&s, &task);
    release_lost(&s, node, agent, &task, claim);
    s.drive(2_000);
    assert_eq!(s.claimed(), task);
    assert_ne!(s.run().given_agent.as_deref(), Some(holder.as_str()));
    s.end();
}

fn release_lost(s: &Stand, node: &str, agent: &str, task: &str, claim: u64) {
    let release = v::BoardCall {
        from_agent: agent.into(),
        project_id: "p".into(),
        tool: "task_dispatch_release".into(),
        arguments_json: format!(r#"{{"task_id":"{task}","claim_revision":"{claim}"}}"#),
        dispatch_failure_reason: v::DispatchFailureReason::NotDelivered as i32,
        ..Default::default()
    };
    assert!(done(&s.hub.board_call(node, &release, s.now + 1_500)));
}

#[test]
fn not_delivered_cannot_rewind_an_expired_or_spent_run() {
    for case in ["expired", "at-end", "spent"] {
        let (mut s, task) = waits_on_its_machine(&format!("no-retry-{case}"));
        let claim = claim_of(&s, &task);
        if case == "spent" {
            let mut f = s.hub.boards.runs_by("p", &s.run().sha256).unwrap();
            f.runs.move_to(FlowState::BudgetSpent);
            s.hub.boards.set_runs("p", f);
        } else {
            s.now = end_of(&s);
            if case == "expired" {
                s.drive(0);
                assert_eq!(s.run().state, FlowState::Expired);
            }
        }
        let before = s.run();
        assert!(done(&given_back_untyped(
            &s,
            &task,
            claim,
            v::DispatchFailureReason::NotDelivered
        )));
        assert_eq!(s.run(), before, "{case}");
        for at in 2..6 {
            s.drive(at * 1000);
        }
        assert!(s.sent().0.is_empty(), "{case}");
        assert_eq!(s.status(&task), TaskStatus::Open);
        s.end();
    }
}

fn waiting_review(tag: &str, review_on: bool) -> (Stand, String, String, String, String) {
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let rest = format!(
        "{HOLD}look\"\n\n[[steps]]\nid = \"look\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"read\"\n\n[[steps]]\nid = \"read\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n"
    );
    let mut s = Stand::new(tag, &rest, both, review_on);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    let task = s.claimed();
    s.drive(1_000);
    let (node, agent, card) = reviewer_given(&mut s, &task);
    s.drive(20_000);
    (s, task, node, agent, card)
}

#[test]
fn not_delivered_respects_a_decision_on_the_work_under_a_review() {
    for decision in [v::TaskReviewDecision::Accept, v::TaskReviewDecision::Return] {
        for ran in [false, true] {
            let (mut s, task, node, agent, card) =
                waiting_review(&format!("lost-review-{decision:?}-{ran}"), true);
            let claim = claim_of(&s, &card);
            review(&s, &task, decision);
            if ran {
                s.drive(21_000);
            }
            let before = s.run();
            release_lost(&s, &node, &agent, &card, claim);
            assert_eq!(s.run(), before, "{decision:?} ran={ran}");
            for at in 22..26 {
                s.drive(at * 1000);
            }
            assert!(s.sent().0.is_empty());
            assert!(s.run().review_task.is_none());
            assert!(
                s.hub
                    .boards
                    .board_task("p", &card)
                    .unwrap()
                    .fields
                    .unwrap()
                    .archived
            );
            s.end();
        }
    }
}

#[test]
fn not_delivered_retries_a_review_of_reported_work_with_review_off() {
    let (mut s, task, node, agent, card) = waiting_review("lost-review-off", false);
    assert_eq!(s.status(&task), TaskStatus::Done);
    let claim = claim_of(&s, &card);
    again(&mut s, None);
    release_lost(&s, &node, &agent, &card, claim);
    assert_eq!(s.run().run.unwrap().step, 3);
    assert_eq!(s.run().review_task.as_ref(), Some(&card));
    s.end();
}

/// ADR-0169 Amendment H (t-17356): a one-card `FlowStop` on a shared project relays `FlowStop`
/// with `task_id` ONLY to machines agreeing `flow.stop_task.v1`, never releases the claim itself,
/// and replays still-claimed stopped tasks on reconnect for capable machines only.
#[test]
fn a_one_card_stop_relays_only_to_capable_nodes_and_keeps_the_claim() {
    let mut s = Stand::new(
        "stop-task-relay",
        &format!("{HOLD}take\"\n"),
        &[("n1", "d1", 3)],
        false,
    );
    let task = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    assert_eq!(s.claimed(), task);
    let sha = s.run().sha256;

    // 1. Register `n1` WITHOUT `flow.stop_task.v1`: hub must NOT relay one-card FlowStop.
    let (_reg_old, mut rx_old) = s.hub.router().register_with_capabilities(
        "n1",
        vec![
            "task.dispatch".to_string(),
            agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
        ],
    );
    let req = v::CommandRequest {
        command: Some(Cmd::FlowStop(v::FlowStop {
            project_id: "p".into(),
            flow_sha256: sha.to_vec(),
            task_id: task.clone(),
        })),
        ..Default::default()
    };
    s.hub
        .shared_flow_command(&req, "owner", s.now + 1_000)
        .unwrap()
        .unwrap();
    // Claim MUST stand: hub never releases the claim itself on a one-card Stop.
    assert_eq!(s.status(&task), TaskStatus::Claimed);
    assert!(
        rx_old.try_recv().is_err(),
        "older node without flow.stop_task.v1 must receive nothing"
    );
    // Reconnect replay for an older node must also send nothing.
    {
        let g = s.hub.inner.lock().unwrap();
        assert!(s.hub.flow_stopped_tasks_relay(&g, "p", "n1").is_empty());
    }

    // 2. Re-register `n1` WITH `flow.stop_task.v1`: reconnect replay carries FlowStop { task_id }.
    let (_reg_cap, _rx_cap) = s.hub.router().register_with_capabilities(
        "n1",
        vec![
            "task.dispatch".to_string(),
            agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
            agora_protocol::handshake::FLOW_STOP_TASK_V1.to_string(),
        ],
    );
    {
        let g = s.hub.inner.lock().unwrap();
        let replayed = s.hub.flow_stopped_tasks_relay(&g, "p", "n1");
        assert_eq!(replayed.len(), 1);
        match replayed[0].command.as_ref() {
            Some(Cmd::FlowStop(fs)) => {
                assert_eq!(fs.project_id, "p");
                assert_eq!(fs.flow_sha256, sha);
                assert_eq!(fs.task_id, task);
            }
            other => panic!("expected FlowStop relay, got {other:?}"),
        }
    }
    // Claim still stands until the machine sends its release.
    assert_eq!(s.status(&task), TaskStatus::Claimed);
    s.end();
}

#[test]
fn a_one_card_stop_sends_immediately_to_a_capable_holder_machine() {
    let mut s = Stand::new(
        "stop-task-live",
        &format!("{HOLD}take\"\n"),
        &[("n1", "d1", 3)],
        false,
    );
    let task = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    assert_eq!(s.claimed(), task);
    let sha = s.run().sha256;

    let (_reg_cap, mut rx_cap) = s.hub.router().register_with_capabilities(
        "n1",
        vec![
            "task.dispatch".to_string(),
            agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
            agora_protocol::handshake::FLOW_STOP_TASK_V1.to_string(),
        ],
    );
    let req = v::CommandRequest {
        command: Some(Cmd::FlowStop(v::FlowStop {
            project_id: "p".into(),
            flow_sha256: sha.to_vec(),
            task_id: task.clone(),
        })),
        ..Default::default()
    };
    s.hub
        .shared_flow_command(&req, "owner", s.now + 1_000)
        .unwrap()
        .unwrap();
    let msg = rx_cap
        .try_recv()
        .expect("capable holder machine must receive one-card FlowStop");
    match msg {
        crate::router::ToNode::Command { request, .. } => match request.command.as_ref() {
            Some(Cmd::FlowStop(fs)) => {
                assert_eq!(fs.project_id, "p");
                assert_eq!(fs.flow_sha256, sha);
                assert_eq!(fs.task_id, task);
            }
            other => panic!("expected FlowStop, got {other:?}"),
        },
        _ => panic!("expected ToNode::Command"),
    }
    assert_eq!(s.status(&task), TaskStatus::Claimed);
    s.end();
}

/// The rest of a flow after its give, for [`handed_on_and_refused`]: the report, a check, the person's word when `ask`, and a word to the
/// leader once a card went all the way.
fn handed_on_flow(ask: bool) -> String {
    let after = if ask { "decide" } else { "tell" };
    let decide = if ask {
        "[[steps]]\nid = \"decide\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"tell\"\n\n"
    } else {
        ""
    };
    format!(
        "{HOLD}tests\"\n\n[[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = [\"true\"]\ntimeout_s = 30\nnext = \"passed\"\n\n\
         [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"{after}\"\nif_false = \"take\"\n\n{decide}\
         [[steps]]\nid = \"tell\"\nkind = \"message\"\nto = \"leader\"\ntext = \"A card went all the way.\"\nnext = \"take\"\n"
    )
}

/// The flow's word to the leader once `task` went all the way.
fn handed_went(task: &str) -> String {
    format!("[flow triage] A card went all the way. (task {task})")
}

fn handed_on_notice(task: &str) -> String {
    format!(
        "[flow triage] The flow has paused at a task, because the machine could not tell which folder a check belongs to. If the task was \
         handed on to another agent, starting the flow again does not help by itself: the person first accepts or returns the task in \
         Review and then starts the flow again, or stops the flow for this task and then moves the task to To do. Otherwise it goes on \
         when the person who started it starts it again: {task}"
    )
}

/// Row 13 of the flow acceptance, inside the slot, where the new agent's machine keeps no record of the card (ADR-0169 Amendment K: an
/// agent's report it could not note, or a machine older than Amendment K): the card given to one developer is handed on to the other,
/// on the other machine, who reports it; the check goes to that agent and its machine refuses it (`checkout`). The run pauses with that
/// word, the leader hears why once, and no other check or give goes out. The card and the stand.
fn handed_on_and_refused(tag: &str, ask: bool) -> (Stand, String) {
    use agora_mesh::flow_drive::Checked;
    let both: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let mut s = Stand::new(tag, &handed_on_flow(ask), both, ask);
    let task = s.add("One", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    s.claimed();
    s.drive(1_000);
    let first = s.run().given_agent.unwrap();
    let other = if first == "n1/d1" { "n2/d2" } else { "n1/d1" };
    let hand = format!(r#"{{"to":"{other}","task_id":"{task}","summary":"half done"}}"#);
    let (node, agent) = first.split_once('/').unwrap();
    assert!(done(&s.call(node, agent, "handoff", &hand)));
    let (node, agent) = other.split_once('/').unwrap();
    let report = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
    assert!(done(&s.call(node, agent, "task_complete", &report)));
    s.drive(2_000);
    s.drive(3_000);
    let (gives, checks) = s.sent();
    assert!(gives.is_empty(), "{gives:?}");
    assert_eq!(checks.len(), 1, "one check");
    assert_eq!(checks[0].agent_id, agent, "for the agent that reported it");
    let id = checks[0].run_id.clone().try_into().unwrap();
    s.hub.check_came_back(&id);
    let refused = Checked::refused(Some("checkout"));
    s.hub.flow_check_answered("p", id, refused, s.now + 4_000);
    s.drive(5_000);
    assert_eq!(s.run().paused_why(), "checkout", "{tag}: the pause");
    assert_eq!(
        notices(&mut s),
        [handed_on_notice(&task)],
        "{tag}: told once"
    );
    for at in [6_000, 30_000, 60_000] {
        s.drive(at);
    }
    let (gives, checks) = s.sent();
    assert!(
        gives.is_empty() && checks.is_empty(),
        "{tag}: nothing more out"
    );
    assert_eq!(s.run().paused_why(), "checkout", "{tag}: still paused");
    assert!(notices(&mut s).is_empty(), "{tag}: told once only");
    (s, task)
}

/// The flow's words to the leader since the last look (as [`spent_notices`] takes them).
fn notices(s: &mut Stand) -> Vec<String> {
    spent_notices(s)
}

/// The card given anew after a way out: claimed, reported by its agent, its check run and passed. The check's agent.
fn given_anew_and_checked(s: &mut Stand, task: &str, at: u64) -> String {
    use agora_mesh::flow_drive::Checked;
    s.drive(at);
    assert_eq!(s.claimed(), task, "given anew");
    s.drive(at + 1_000);
    let author = s.run().given_agent.unwrap();
    let (node, agent) = author.split_once('/').unwrap();
    let report = format!(r#"{{"task_id":"{task}","summary":"again"}}"#);
    assert!(done(&s.call(node, agent, "task_complete", &report)));
    s.drive(at + 2_000);
    let (_, checks) = s.sent();
    assert_eq!(checks.len(), 1, "its check");
    assert_eq!(checks[0].agent_id, agent);
    let id = checks[0].run_id.clone().try_into().unwrap();
    s.hub.check_came_back(&id);
    let passed = Checked::Ran {
        outcome: true,
        tail: None,
    };
    s.hub
        .flow_check_answered("p", id, passed, s.now + at + 3_000);
    s.drive(at + 4_000);
    author
}

/// The way out the notice names first, accepted: the person accepts the work in Review and starts the flow again; it goes on past the
/// check to the person's word, which it has, and the leader hears the card went all the way. (Row `inside-yes` of the flow acceptance,
/// moved here when Amendment K made the new agent's own report count, t-15843.)
#[test]
fn a_card_handed_on_and_refused_there_goes_on_once_the_person_accepts_it() {
    let (mut s, task) = handed_on_and_refused("handed-yes", true);
    review(&s, &task, v::TaskReviewDecision::Accept);
    s.enable().unwrap();
    for at in [10_000, 11_000, 12_000] {
        s.drive(at);
    }
    // Read before `sent`, which takes everything the machines were sent.
    assert_eq!(notices(&mut s), [handed_went(&task)]);
    let (gives, checks) = s.sent();
    assert!(
        gives.is_empty() && checks.is_empty(),
        "no new give, no check"
    );
    assert_eq!(s.status(&task), TaskStatus::Done);
    assert!(s.run().paused_why().is_empty());
    let steps: Vec<String> = s
        .hub
        .lock()
        .task_history
        .for_task("p", &task)
        .filter(|line| line.kind() == v::TaskHistoryKind::FlowStep)
        .map(|line| line.text.clone())
        .collect();
    let after = steps
        .iter()
        .skip_while(|t| !t.starts_with("hold · reported"));
    let after: Vec<&str> = after.skip(1).map(String::as_str).collect();
    assert_eq!(
        after,
        [
            "tests · review_accepted · went back 0",
            "tests · decided_before · went back 0",
            "tell · messaged · went back 0",
            "tell · next · went back 0"
        ],
        "past the check, to the person's word and the leader: {steps:?}"
    );
    s.end();
}

/// The way out the notice names first, returned: the person returns the work, puts the card in To do and starts the flow again; it gives
/// the card anew, its check passes, the person accepts it and it went all the way. (Row `inside-no` of the flow acceptance, moved here
/// with `inside-yes`.)
#[test]
fn a_card_handed_on_and_refused_there_is_given_anew_once_the_person_returns_it() {
    let (mut s, task) = handed_on_and_refused("handed-no", true);
    review(&s, &task, v::TaskReviewDecision::Return);
    let to_do = v::board_edit::Edit::Change(v::BoardTaskChange {
        task_id: task.clone(),
        stage: Some(v::TaskStage::Todo as i32),
        ..Default::default()
    });
    board_edit(&s, to_do);
    s.enable().unwrap();
    given_anew_and_checked(&mut s, &task, 10_000);
    let run = s.run().run.expect("at the person's word");
    assert_eq!(s.run().task.as_deref(), Some(task.as_str()));
    assert!(run.paused.is_none(), "{run:?}");
    let decide = v::TaskReviewDecide {
        project_id: "p".into(),
        task_id: task.clone(),
        report_revision: 2,
        decision: v::TaskReviewDecision::Accept as i32,
        return_note: String::new(),
    };
    s.hub.task_review_decide("owner", &decide, s.now).unwrap();
    s.drive(20_000);
    s.drive(21_000);
    assert_eq!(notices(&mut s), [handed_went(&task)]);
    assert_eq!(s.status(&task), TaskStatus::Done);
    s.end();
}

/// The other way out the notice names: the person stops the flow for this card and moves it to To do; the flow takes it as a new one,
/// its check passes, and it went all the way. (Row `inside` of the flow acceptance before Amendment K, t-15843; that row now shows the
/// check run for the new agent.)
#[test]
fn a_card_handed_on_and_refused_there_is_taken_anew_once_stopped_for_and_put_in_to_do() {
    let (mut s, task) = handed_on_and_refused("handed-stop", false);
    let sha256 = s.run().sha256;
    let stop_for = v::CommandRequest {
        command: Some(Cmd::FlowStop(v::FlowStop {
            project_id: "p".into(),
            flow_sha256: sha256.to_vec(),
            task_id: task.clone(),
        })),
        ..Default::default()
    };
    s.hub
        .shared_flow_command(&stop_for, "owner", s.now)
        .unwrap()
        .unwrap();
    let reopen = v::board_edit::Edit::Reopen(v::BoardTaskReopen {
        task_id: task.clone(),
        stage: v::TaskStage::Todo as i32,
    });
    board_edit(&s, reopen);
    given_anew_and_checked(&mut s, &task, 10_000);
    s.drive(20_000);
    assert_eq!(notices(&mut s), [handed_went(&task)]);
    s.end();
}

/// t-17752: a review give whose reviewer stops before the prompt reaches it is returned as
/// `Refused`: the flow asks another agent of the slot instead of parking the card as Blocked.
#[test]
fn a_review_give_refused_after_claim_goes_to_the_next_reviewer() {
    let three: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n1", "d3", 7), ("n2", "d2", 5)];
    let rest = format!(
        "{HOLD}look\"\n\n[[steps]]\nid = \"look\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"read\"\n\n\
         [[steps]]\nid = \"read\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n"
    );
    let mut s = Stand::new("review-refused-next", &rest, three, true);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    let task = s.claimed();
    let author = s.run().given_agent.unwrap();
    let (node, first_rev, review_card) = reviewer_given(&mut s, &task);
    let first_rev_key = format!("{node}/{first_rev}");
    assert_ne!(first_rev_key, author);
    let claim = claim_of(&s, &review_card);
    assert!(done(&s.hub.board_call(
        &node,
        &v::BoardCall {
            from_agent: first_rev.clone(),
            project_id: "p".into(),
            tool: "task_dispatch_release".into(),
            arguments_json: format!(r#"{{"task_id":"{review_card}","claim_revision":"{claim}"}}"#),
            dispatch_failure_reason: v::DispatchFailureReason::Refused as i32,
            ..Default::default()
        },
        s.now + 15_000,
    )));
    assert!(
        s.run().run.as_ref().is_none_or(|r| r.paused.is_none()),
        "Refused review give must not pause the run"
    );
    assert_eq!(
        s.run().review_task.as_deref(),
        Some(review_card.as_str()),
        "the review card stays the flow's"
    );
    let mut next_rev = None;
    for at in 16..30 {
        s.drive(at * 1_000);
        let Some((n, d)) = s.sent().0.pop() else {
            continue;
        };
        if d.task_id != review_card {
            continue;
        }
        let key = format!("{n}/{}", d.agent_id);
        if key == author {
            continue;
        }
        next_rev = Some(key);
        break;
    }
    let next_rev = next_rev.expect("another reviewer was asked for the review card");
    assert_ne!(next_rev, first_rev_key, "must ask the next reviewer");
    assert_eq!(why_given_back(&s, &review_card), "", "never parked Blocked");
    s.end();
}

/// t-17766: one agent, every send refused as `Refused` over 11 minutes: the leader is told once
/// (after 10 minutes), the card stays open and is never parked `Blocked`, and retries settle at
/// no more than one a minute.
#[test]
fn a_give_refused_every_time_tells_the_leader_once_and_settles_at_one_a_minute() {
    let mut s = Stand::new("refused-eleven-min", &format!("{HOLD}take\"\n"), D2, false);
    let task = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    posts(&mut s); // ignore role-change notices from enable()
    let mut asked: Vec<u64> = Vec::new();
    let mut told: Vec<(&'static str, String, String)> = Vec::new();
    for at in 0..=660 {
        s.drive(at * 1_000);
        // Drain both dispatches and leader notices in one pass so neither drops the other.
        let mut gives = Vec::new();
        for (i, (_, rx)) in s.links.iter_mut().enumerate() {
            while let Ok(item) = rx.try_recv() {
                if let crate::router::ToNode::Command { request, .. } = item {
                    match request.command {
                        Some(Cmd::TaskDispatch(d)) => {
                            gives.push((format!("n{}", i % 2 + 1), d));
                        }
                        Some(Cmd::MeshPost(p)) => {
                            told.push((["n1", "n2"][i % 2], p.to, p.body));
                        }
                        _ => {}
                    }
                }
            }
        }
        for (node, d) in gives {
            asked.push(at);
            let before = s.run();
            let now = s.now + at * 1_000;
            let args = format!(r#"{{"task_id":"{task}"}}"#);
            let a = s.call_with(&node, &d.agent_id, "task_claim", &args, &d.dispatch_ref);
            assert!(done(&a), "{:?}", a.verdict);
            let claim = claim_of(&s, &task);
            assert!(done(&s.hub.board_call(
                &node,
                &v::BoardCall {
                    from_agent: d.agent_id.clone(),
                    project_id: "p".into(),
                    tool: "task_dispatch_release".into(),
                    arguments_json: format!(r#"{{"task_id":"{task}","claim_revision":"{claim}"}}"#),
                    dispatch_failure_reason: v::DispatchFailureReason::Refused as i32,
                    ..Default::default()
                },
                now,
            )));
            s.hub
                .flow_give_answered("p", &d.dispatch_ref, &before, GiveAnswer::Wait, now);
        }
    }
    assert_eq!(s.status(&task), TaskStatus::Open, "never parked Blocked");
    assert_eq!(why_given_back(&s, &task), "", "no Blocked reason written");
    assert_eq!(
        s.run().run.and_then(|r| r.paused),
        None,
        "patient waiting flow must not pause as refused"
    );
    assert_eq!(told.len(), 1, "leader must be told once: {told:?}");
    assert_eq!(told[0].1, "lead", "must tell the leader: {told:?}");
    assert!(
        told[0].2.contains("ten minutes"),
        "expected ten-minute wait notice: {told:?}"
    );
    let late: Vec<u64> = asked.iter().copied().filter(|&t| t >= 300).collect();
    assert!(late.len() >= 3, "expected settled retries: {asked:?}");
    let gaps: Vec<u64> = late.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(
        gaps.iter().all(|&g| g >= 60),
        "retries must settle at >= 60 s apart: gaps={gaps:?}, asked={asked:?}"
    );
    s.end();
}

#[test]
fn t18371_a_decision_precedes_a_timeout() {
    use agora_mesh::flow_drive::{CheckRefusal, Checked};
    for decision in [v::TaskReviewDecision::Return, v::TaskReviewDecision::Accept] {
        let tag = format!("timeout-{decision:?}");
        let mut s = Stand::new(&tag, &format!("{HOLD}{CHECK}"), D2, true);
        let card = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        s.claimed();
        s.drive(1_000);
        let report = format!(r#"{{"task_id":"{card}","summary":"done"}}"#);
        assert!(done(&s.call("n2", "d2", "task_complete", &report)));
        s.drive(2_000);
        let (_, checks) = s.sent();
        assert_eq!(checks.len(), 1);
        let id = checks[0].run_id.clone().try_into().unwrap();
        s.now += 31_900;
        review(&s, &card, decision);
        s.hub.check_came_back(&id);
        let timeout = Checked::Refused(Some(CheckRefusal::Timeout));
        s.hub.flow_check_answered("p", id, timeout, s.now + 100);
        s.drive(1_000);
        assert!(s.sent().0.is_empty());
        assert!(s.run().run.is_none(), "{decision:?}: {:?}", s.run());
        s.end();
    }
}

#[test]
fn t18437_a_decision_stands_when_the_hub_restarts_during_a_check() {
    for word in [v::TaskReviewDecision::Accept, v::TaskReviewDecision::Return] {
        let (mut s, task, _) = checking_on(Stand::new(
            &format!("decision-at-restart-{word:?}"),
            &format!("{HOLD}{CHECK}"),
            D2,
            true,
        ));
        s.now += 3_000;
        review(&s, &task, word);
        assert!(agora_mesh::flow_drive::waits_on_check(&s.run()));
        again(&mut s, None);
        let rt = s.run();
        assert!(!agora_mesh::flow_drive::waits_on_check(&rt));
        assert_eq!(rt.run.as_ref().and_then(|r| r.paused), None, "{word:?}");
        s.end();
    }
}
/// t-18379 beside t-18437: the old copy holds an Accept made while the card's check ran, and the log knows more (the person reopened it after
/// the copy). The load settles the lost check from the copy's decision in memory only; the card is held, and nothing is dispatched, the
/// flow's next steps included.
#[test]
fn t18379_a_check_settled_from_an_old_copy_dispatches_nothing() {
    let (mut s, task, _) = checking_on(Stand::new(
        "t18379-settled",
        &format!("{HOLD}{CHECK}"),
        D2,
        true,
    ));
    s.now += 3_000;
    review(&s, &task, v::TaskReviewDecision::Accept);
    let rows = board_rows(&s);
    board_edit(
        &s,
        v::board_edit::Edit::Reopen(v::BoardTaskReopen {
            task_id: task.clone(),
            stage: v::TaskStage::Todo as i32,
        }),
    );
    again(&mut s, Some(rows));
    {
        let mut g = s.hub.lock();
        s.hub.restore_board(&mut g, "p", s.now).unwrap();
    }
    assert_eq!(s.hub.boards.behind("p"), vec![task.clone()]);
    for at in 4..40 {
        s.drive(at * 1_000);
    }
    let (gives, checks) = s.sent();
    assert!(
        gives.is_empty() && checks.is_empty(),
        "{gives:?} {checks:?}"
    );
    assert_eq!(s.hub.boards.behind("p"), vec![task.clone()]);
    s.end();
}

/// t-18489 (row t-17325): the person returns the work and the flow reads it. On the hub's board, until the run has gone the way drawn for
/// a Return, the agent's own claim of the card is refused, so no second Return can come between two looks. Once the run is over, the
/// leader was told once, nobody was given the card, it is in the Backlog, and the agent may take it.
#[test]
fn t18489_no_second_return_can_come_while_the_first_is_followed() {
    let ask = "ask\"\n\n[[steps]]\nid = \"ask\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\nreturned = \"say\"\n\n\
        [[steps]]\nid = \"say\"\nkind = \"message\"\nto = \"leader\"\ntext = \"came back\"\nnext = \"take\"\n";
    let mut s = Stand::new("second-return", ask, D2, true);
    let task = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    s.claimed();
    s.drive(1_000);
    // What went to the machines since: the gives, and the leader's posts that tell of the Return. Each owed notice is answered.
    let drained = |s: &mut Stand| {
        let (mut gives, mut told) = (0, 0);
        for (_, rx) in s.links.iter_mut() {
            while let Ok(item) = rx.try_recv() {
                if let crate::router::ToNode::Command { request, .. } = item {
                    match request.command {
                        Some(Cmd::TaskDispatch(_)) => gives += 1,
                        Some(Cmd::MeshPost(p))
                            if p.to == "lead" && p.body.contains("came back") =>
                        {
                            told += 1
                        }
                        _ => {}
                    }
                }
            }
        }
        take_all(&s.hub, s.now);
        (gives, told)
    };
    report(&s, &task);
    s.drive(2_000);
    assert_eq!(drained(&mut s), (0, 0));
    assert_eq!(s.run().run.map(|r| r.step), Some(2), "it waits at the ask");
    review(&s, &task, v::TaskReviewDecision::Return);
    let args = format!(r#"{{"task_id":"{task}"}}"#);
    let mut seen = (0, 0);
    let mut at = 3;
    while s.run().run.is_some() {
        let crate::board::Verdict::Done {
            result,
            is_error: true,
        } = s.call("n2", "d2", "task_claim", &args).verdict
        else {
            panic!("at {at}: the agent's own claim went through");
        };
        let said = result.to_string();
        assert!(
            said.contains("flow.not_enabled") && said.contains("giving"),
            "at {at}: the card is the flow's: {said}"
        );
        s.drive(at * 1_000);
        let (g, t) = drained(&mut s);
        seen = (seen.0 + g, seen.1 + t);
        at += 1;
        assert!(at < 20, "the run ends");
    }
    assert_eq!(seen, (0, 1), "told once, given to nobody");
    let card = s.hub.boards.board_task("p", &task).unwrap();
    assert_eq!(card.status, TaskStatus::Open);
    assert_eq!(card.fields.unwrap().stage, 0, "in the Backlog");
    assert!(
        done(&s.call("n2", "d2", "task_claim", &args)),
        "theirs to take now"
    );
    s.end();
}

fn silent_review(tag: &str) -> (Stand, String, String) {
    let (mut s, task, node, agent, card) = waiting_review(tag, true);
    s.now += 21_000;
    let before = serde_json::to_vec(&agora_mesh::flow_store::store_runtime(&s.run())).unwrap();
    let claim = claim_of(&s, &card);
    let args = format!(r#"{{"task_id":"{card}","claim_revision":"{claim}"}}"#);
    assert!(done(&s.call(&node, &agent, "task_dispatch_release", &args)));
    // Keep the author out of the retry queue.
    let (machine, author) = if node == "n1" {
        ("n2", "d2")
    } else {
        ("n1", "d1")
    };
    say(&s, machine, vec![ended(author)]);
    s.drive(0);
    assert_eq!(s.status(&card), TaskStatus::Open);
    assert!(s.sent().0.is_empty());

    assert_eq!(
        serde_json::to_vec(&agora_mesh::flow_store::store_runtime(&s.run())).unwrap(),
        before
    );
    (s, task, card)
}

/// t-18359: change the old expectation that the card still names its reviewer.
/// Only the display and the ten-minute clock follow the give. The stored wait
/// must still see the person finish the review before a retry.
#[test]
fn t19353_silent_review_shows_the_give_but_the_person_can_still_finish_it() {
    use agora_mesh::flow_stand::{Standing, UNGIVEN_MS};
    let (mut s, task, card) = silent_review("silent-review");
    let (kept, stored) = s.hub.boards.flow("p").unwrap();
    let (statement, _) = agora_protocol::flow::record_parts(&kept.statement).unwrap();
    let flow = agora_core::flow::parse(&statement.flow).unwrap();
    let run = stored.run;
    assert_eq!(run.review_task.as_deref(), Some(card.as_str()));
    assert_eq!(run.card(&statement).step_id, "read");
    let mut give = run.clone();
    let step = give.run.as_mut().unwrap();
    step.step = flow.steps.iter().position(|s| s.id == "look").unwrap();
    step.phase = agora_core::flow_run::Phase::At;
    for (snapshot, expected) in [(&run, false), (&give, true)] {
        let mut clock = Standing::default();
        for delay in [0, UNGIVEN_MS - 1, UNGIVEN_MS] {
            let due = clock.due("p", kept.sha256, &flow, &statement, snapshot, s.now + delay);
            assert_eq!(due.is_some(), expected && delay == UNGIVEN_MS);
        }
    }
    let shown = s.hub.boards.flow_runs_now("p");
    assert_eq!(shown[&task].step_id, "look");
    assert_eq!(shown[&card], shown[&task]);

    let finish = v::BoardTaskFinish {
        task_id: card.clone(),
        target: v::TaskFinishTarget::Done as i32,
        claim_revision: 0,
        ..Default::default()
    };
    board_edit(&s, v::board_edit::Edit::Finish(finish));
    s.drive(1_000);
    s.drive(60_000);
    assert_eq!(s.status(&card), TaskStatus::Done);
    assert_eq!(s.status(&task), TaskStatus::Review);
    assert_eq!(s.run().review_task, None);
    assert!(s.sent().0.is_empty());
    s.end();
}

/// t-19313: a late review cannot borrow the decision on a later report.
#[test]
fn t19313_late_review_only_inherits_the_first_reports_decision() {
    for revision in [1, 2] {
        let (mut s, task, node, agent, card) =
            waiting_review(&format!("late-shared-{revision}"), true);
        s.now += 20_000;
        if revision == 2 {
            review(&s, &task, v::TaskReviewDecision::Return);
            s.now += 1_000;
            s.drive(0);
            let (machine, author) = if node == "n1" {
                ("n2", "d2")
            } else {
                ("n1", "d1")
            };
            let args = format!(r#"{{"task_id":"{task}"}}"#);
            assert!(done(&s.call(machine, author, "task_claim", &args)));
            let args = format!(r#"{{"task_id":"{task}","summary":"again"}}"#);
            assert!(done(&s.call(machine, author, "task_complete", &args)));
        }
        s.now += 1_000;
        let decision = v::TaskReviewDecide {
            project_id: "p".into(),
            task_id: task.clone(),
            report_revision: revision,
            decision: v::TaskReviewDecision::Accept as i32,
            ..Default::default()
        };
        s.hub.task_review_decide("owner", &decision, s.now).unwrap();
        let work = s
            .hub
            .boards
            .board_task("p", &task)
            .unwrap()
            .review
            .unwrap()
            .metadata;
        assert_eq!(work.report_revision, revision);
        assert_eq!(work.state(), v::TaskReviewState::Accepted);
        s.now += 1_000;
        let args = format!(r#"{{"task_id":"{card}","summary":"late"}}"#);
        assert!(done(&s.call(&node, &agent, "task_complete", &args)));
        let review = s.hub.boards.board_task("p", &card).unwrap();
        let late = review.review.unwrap().metadata;
        if revision == 1 {
            assert_eq!(review.status, TaskStatus::Done);
            assert_eq!(late.state(), v::TaskReviewState::Accepted);
            assert_eq!(late.reviewer_id, work.reviewer_id);
            assert_eq!(late.decided_at_ms, work.decided_at_ms);
        } else {
            assert_eq!(review.status, TaskStatus::Review);
            assert_eq!(late.state(), v::TaskReviewState::Pending);
            assert!(late.reviewer_id.is_empty());
            assert_eq!(late.decided_at_ms, 0);
        }
        s.end();
    }
}

#[test]
fn t19353_ten_minutes_start_when_the_reviewer_leaves_or_the_hub_restarts() {
    use agora_mesh::flow_stand::UNGIVEN_MS;
    for restart in [false, true] {
        let (mut s, task, card) = silent_review(&format!("silent-clock-{restart}"));
        if restart {
            // The board keeps the wait, while the clock lives only in memory.
            s.now += UNGIVEN_MS / 2;
            again(&mut s, None);
            assert_eq!(s.hub.boards.flow_runs_now("p")[&card].step_id, "look");
        }
        // Neither developer can take it now.
        say(&s, "n1", vec![ended("d1")]);
        say(&s, "n2", vec![ended("d2")]);
        s.drive(0);
        s.drive(UNGIVEN_MS - 1);
        assert!(posts(&mut s).is_empty());
        s.drive(UNGIVEN_MS);
        let told = posts(&mut s);
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].2.contains("ten minutes") && told[0].2.ends_with(&task));
        take_all(&s.hub, s.now + UNGIVEN_MS);
        s.drive(UNGIVEN_MS + 1_000);
        assert!(posts(&mut s).is_empty());
        s.end();
    }
}
