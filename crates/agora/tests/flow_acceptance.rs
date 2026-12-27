//! t-15740: what a flow must do, row by row, over real links: one hub (mTLS, its flow loop), two real nodes (alpha and beta), stand-in
//! agents and one project for each row, so the rows run beside each other. Every row ends with the same look ([`Row::closing_look`]):
//! what was given, claimed and typed is one number, every check asked for ran once and no other did, nobody holds a card without a
//! prompt of it, and no run is said to go on with nothing under way.
//!
//! What was typed and which checks ran is read from what the stand-ins themselves wrote down (`agora-fake-agent`'s `--record-input`
//! and `--stand-in-check`), never from the hub's or a node's word.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "support/flow_stand.rs"]
mod flow_stand;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use agora_hub::server;
use agora_hub::store::EventStore;
use agora_protocol::v1::{self, command_request::Command as Cmd, TeamRole};
use flow_stand::*;
use prost::Message;

/// The plain way: the work, the check, another agent's review, the person's word, the leader told, the next card. `{check}` is the
/// check's words.
const PLAIN: &str = r#"format = 1
name = "accept"
slots = ["developer", "reviewer"]

[[steps]]
id = "take"
kind = "take"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "developer"
next = "work"

[[steps]]
id = "work"
kind = "wait"
for = "reported"
next = "tests"

[[steps]]
id = "tests"
kind = "check"
argv = {check}
timeout_s = 60
next = "passed"

[[steps]]
id = "passed"
kind = "branch"
if_true = "look"
if_false = { to = "give", max = 2, note = "The tests failed.", tail = true }

[[steps]]
id = "look"
kind = "give"
slot = "reviewer"
next = "read"

[[steps]]
id = "read"
kind = "wait"
for = "reported"
given_back = { to = "give", max = 2, note = "The review gave it back." }
next = "decide"

[[steps]]
id = "decide"
kind = "ask"
for = "review"
next = "tell"

[[steps]]
id = "tell"
kind = "message"
to = "leader"
text = "A card went all the way."
next = "take"
"#;

/// [`PLAIN`] on a board without Review: nothing waits for the person, and work that failed its check or its review goes back.
fn without_review() -> String {
    let (from, to) = (
        PLAIN.find("[[steps]]\nid = \"decide\"").unwrap(),
        PLAIN.find("[[steps]]\nid = \"tell\"").unwrap(),
    );
    format!("{}{}", &PLAIN[..from], &PLAIN[to..]).replace("next = \"decide\"", "next = \"tell\"")
}

const ALL_THE_WAY: &str = "[flow accept] A card went all the way.";

/// The hub, its two machines and the rows' projects.
struct World {
    ground: Ground,
    served: Served,
    alpha: Machine,
    beta: Machine,
    /// Each row's project, by the row's name.
    projects: BTreeMap<&'static str, String>,
    /// The hub's events read so far and the last one's place: every row looks often, and only at what is new.
    log: Mutex<(u64, Vec<v1::Event>)>,
}

impl World {
    fn new(home: &Path, rows: &[&'static str]) -> Self {
        let ground = Ground::new(home);
        // As the shipped hub, which agrees on everything a node offers (`the_hub_agrees_on_every_capability_a_node_offers`), what a
        // node offers under its policy for flows included.
        let mut agreed = FLOW_CAPABILITIES.to_vec();
        // `board.edit.v1`: a node offers it on every link, and gives a shared card back only over a link that agreed.
        agreed.extend([
            agora_protocol::handshake::FLOW_CHECK_END_V1,
            agora_protocol::handshake::BOARD_EDIT_V1,
        ]);
        agreed.extend_from_slice(agora_node::uplink_client::CAPABILITIES);
        agreed.sort_unstable();
        agreed.dedup();
        let served = serve_with(&home.join("hub.db"), &ground.ca, ground.addr, &agreed);
        ground.register_owner(&served);
        let mut origins = Vec::new();
        let mut projects = BTreeMap::new();
        for row in rows {
            let origin = home.join(format!("origin-{row}"));
            std::fs::create_dir_all(&origin).unwrap();
            git(&origin, &["init", "-q", "-b", "main"]);
            std::fs::write(origin.join("a.txt"), row).unwrap();
            git(&origin, &["add", "."]);
            git(&origin, &["commit", "-q", "-m", row]);
            let root = git(&origin, &["rev-list", "--max-parents=0", "HEAD"]);
            let remote = format!("example.com/t/flow-{row}");
            projects.insert(*row, format!("{remote}#{}", root.trim()));
            origins.push((origin, remote));
        }
        let of: Vec<(&Path, &str)> = origins
            .iter()
            .map(|(o, r)| (o.as_path(), r.as_str()))
            .collect();
        let machine = |name: &str| {
            let typed = home.join(format!("typed-{name}"));
            std::fs::create_dir_all(&typed).unwrap();
            let record = [
                "--record-input".into(),
                typed.to_string_lossy().into_owned(),
            ];
            ground.machine_with(&served, name, "flow = give_and_check\n", &of, &record)
        };
        let (alpha, beta) = (machine("alpha"), machine("beta"));
        World {
            ground,
            served,
            alpha,
            beta,
            projects,
            log: Mutex::new((0, Vec::new())),
        }
    }

    /// The hub's events, oldest first, that `of` keeps.
    fn events(&self, of: impl Fn(&v1::Event) -> bool) -> Vec<v1::Event> {
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        let new = self.served.hub().store().events_after(log.0, 100_000);
        for row in new.unwrap() {
            log.0 = row.pos;
            log.1
                .push(v1::Event::decode(row.payload.as_slice()).unwrap());
        }
        log.1.iter().filter(|e| of(e)).cloned().collect()
    }

    fn machine(&self, name: &str) -> &Machine {
        match name {
            "alpha" => &self.alpha,
            _ => &self.beta,
        }
    }

    fn command(&self, c: Cmd) -> v1::command_ok::Result {
        ok(&self.served.command(self.ground.addr, &self.ground.ca.0, c))
    }
}

/// An agent of a row.
struct Hand {
    key: String,
    tools: Tools,
    /// What was typed into its terminal.
    typed: PathBuf,
}

impl Hand {
    fn call(&mut self, tool: &str, args: serde_json::Value) -> serde_json::Value {
        let asked = Instant::now();
        let answer = self.tools.call(tool, args);
        let (key, took) = (&self.key, asked.elapsed());
        assert_ne!(answer["isError"], true, "{key} {tool}, {took:?}: {answer}");
        answer
    }

    fn report(&mut self, task: &str) {
        self.call(
            "task_complete",
            serde_json::json!({"task_id": task, "summary": "done"}),
        );
    }

    /// The prompts of `task` typed to it so far, each from its source line to the next one's.
    fn prompts(&self, task: &str) -> Vec<String> {
        let text = std::fs::read(&self.typed).unwrap_or_default();
        String::from_utf8_lossy(&text)
            .split("Source: task ")
            .skip(1)
            .filter(|p| p.split_whitespace().next() == Some(task))
            .map(str::to_string)
            .collect()
    }

    /// What its inbox holds from the flow.
    fn flow_notices(&mut self) -> Vec<String> {
        let answer = self.call("inbox", serde_json::json!({}));
        let text = answer["content"][0]["text"].as_str().unwrap();
        let rows: serde_json::Value = serde_json::from_str(text).unwrap();
        rows.as_array()
            .unwrap()
            .iter()
            .filter_map(|m| m["body"].as_str())
            .filter(|b| b.starts_with("[flow "))
            .map(str::to_string)
            .collect()
    }
}

/// One row: its project, its agents by name, and the file its checks write themselves into.
struct Row<'a> {
    world: &'a World,
    name: &'static str,
    project: &'a str,
    hands: BTreeMap<&'static str, Hand>,
    version: u64,
    checks: PathBuf,
    /// How often the owner enabled a flow, for the next statement's nonce.
    enabled: u32,
    /// What the leader had heard at the closing look.
    heard: Option<Vec<String>>,
}

impl<'a> Row<'a> {
    /// The row's agents: name, machine and role.
    fn new(
        world: &'a World,
        name: &'static str,
        agents: &[(&'static str, &str, TeamRole)],
    ) -> Self {
        let project = world.projects[name].as_str();
        let mut row = Row {
            world,
            name,
            project,
            hands: BTreeMap::new(),
            version: 0,
            checks: world.ground.home.join(format!("checks-{name}")),
            enabled: 0,
            heard: None,
        };
        for (hand, machine, role) in agents {
            let on = match *machine {
                "alpha" => &world.alpha,
                _ => &world.beta,
            };
            let id = on.start_agent(project);
            let socket = on
                .node
                .mesh
                .socket_path(&agora_core::AgentId::new(id.clone()));
            let typed = world
                .ground
                .home
                .join(format!("typed-{machine}"))
                .join(socket.file_stem().unwrap())
                .with_extension("typed");
            let key = format!("{machine}/{id}");
            row.hands.insert(
                hand,
                Hand {
                    key: key.clone(),
                    tools: Tools::open(&socket),
                    typed,
                },
            );
            row.set_role(&key, *role);
        }
        wait("both checkouts", || {
            let s = world.served.snapshot();
            let here = s.checkouts.iter().filter(|c| c.project_id == project);
            here.count() == 2
        });
        row
    }

    fn set_role(&mut self, key: &str, role: TeamRole) {
        let mut live = None;
        wait("the agent and its run on the hub", || {
            live =
                self.world.served.snapshot().agents.into_iter().find(|a| {
                    a.agent_id == key && a.first_run_id.len() == 16 && a.run_id.len() == 16
                });
            live.is_some()
        });
        let live = live.unwrap();
        assert_eq!(live.project_id, self.project);
        let (node, agent) = key.split_once('/').unwrap();
        let set = self.world.command(Cmd::TeamRoleSet(v1::TeamRoleSet {
            project_id: self.project.into(),
            expected_team_version: self.version,
            agent: Some(v1::TeamAgentIdentity {
                node_id: node.into(),
                agent_id: agent.into(),
                first_run_id: live.first_run_id,
            }),
            expected_run_id: live.run_id,
            change: Some(v1::team_role_set::Change::Role(role as i32)),
        }));
        let v1::command_ok::Result::Team(team) = set else {
            panic!("not a team: {set:?}");
        };
        self.version = team.team_version;
    }

    fn hand(&mut self, name: &str) -> &mut Hand {
        self.hands.get_mut(name).unwrap()
    }

    fn key(&self, name: &str) -> &str {
        &self.hands[name].key
    }

    fn review(&self, enabled: bool) {
        self.world.command(Cmd::TaskReviewSet(v1::TaskReviewSet {
            project_id: self.project.into(),
            enabled,
        }));
    }

    /// The owner enables `flow`; its check is the stand-in that writes itself down.
    fn enable(&mut self, flow: &str) {
        self.enable_with(flow, TeamRole::Reviewer, None);
    }

    /// [`Self::enable`] with the role that reviews and the number of cards the owner allows.
    fn enable_with(&mut self, flow: &str, reviewer: TeamRole, tasks: Option<u32>) {
        let check = [
            fake_agent_bin::path(),
            "--stand-in-check".into(),
            self.checks.to_string_lossy().into_owned(),
        ];
        let flow = flow
            .replace("{check}", &serde_json::to_string(&check).unwrap())
            .into_bytes();
        let bind = |slot: &str, role: TeamRole| v1::FlowRoleBinding {
            slot: slot.into(),
            to: Some(v1::flow_role_binding::To::Role(role as i32)),
        };
        self.enabled += 1;
        let now = server::now_ms();
        let mut statement = v1::FlowStatement {
            project_id: self.project.into(),
            name: "accept".into(),
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                .as_ref()
                .to_vec(),
            flow,
            bindings: vec![
                bind("developer", TeamRole::Developer),
                bind("reviewer", reviewer),
            ],
            budget: tasks.map(|tasks| v1::FlowBudget {
                tasks,
                ..Default::default()
            }),
            team_version: self.version + 1,
            issued_at_ms: now,
            expires_at_ms: now + 60 * 60 * 1000,
            nonce: format!("{:032x}", self.enabled),
            signer_device_id: "dev-1".into(),
            ..Default::default()
        };
        let message = agora_protocol::flow::message_of(&statement);
        statement.signature = self.world.ground.owner.sign(&message);
        self.world.command(Cmd::FlowEnable(v1::FlowEnable {
            expected_team_version: self.version,
            statement: Some(statement),
        }));
        self.version += 1;
    }

    fn tasks(&self) -> Vec<v1::TaskSnapshot> {
        let mut tasks = self.world.served.snapshot().tasks;
        tasks.retain(|t| t.project_id == self.project);
        tasks
    }

    fn task(&self, id: &str) -> v1::TaskSnapshot {
        let mut tasks = self.tasks().into_iter();
        tasks.find(|t| t.task_id == id).unwrap()
    }

    /// A card in To do, made by the leader and put there by the owner.
    fn add(&mut self, title: &str) -> String {
        self.hand("lead")
            .call("task_create", serde_json::json!({ "title": title }));
        let mut id = None;
        wait("the card on the shared board", || {
            id = self
                .tasks()
                .into_iter()
                .find(|t| t.title == title && t.local_board_node_id.is_empty())
                .map(|t| t.task_id);
            id.is_some()
        });
        let id = id.unwrap();
        self.world.command(to_do(self.project, id.clone()));
        id
    }

    /// For a row that failed: every door a held prompt waits behind in the node, whether one waits there (`waits`: the settling time
    /// after a paste is long over by then), whether the agent's record still goes on, and whether a mark typed into its terminal now
    /// arrives in it.
    fn where_a_prompt_stays(&self, hand: &Hand) -> String {
        let ended = std::fs::read_to_string(hand.typed.with_extension("ended"));
        let (machine, agent) = hand.key.split_once('/').unwrap();
        let on = self.world.machine(machine);
        let id = agora_core::AgentId::new(agent);
        let waits = on
            .node
            .mesh
            .dispatches()
            .busy_with(&id, std::time::Instant::now());
        let doors = {
            let s = on.node.supervisor.lock().unwrap_or_else(|e| e.into_inner());
            let shown = s.list().into_iter().find(|v| v.id == id);
            format!(
                "waits in the node {waits}, screen (state, has rules) {:?}, shown state {:?}, a notice typed {}, pause {}, takes a paste \
                 {:?}, last input {:?} ago",
                s.terminal_readiness(&id),
                shown.map(|v| (v.state, v.running)),
                s.notice_typing(&id),
                s.pauses().holds_agent(agent),
                s.terminal(&id).map(|t| t.bracketed_paste()),
                s.terminal(&id).and_then(|t| t.last_input()).map(|t| t.elapsed()),
            )
        };
        let socket = &on.again.cfg.socket;
        let sent = agora_node::control::Client::connect(socket).map(|mut c| {
            c.call(Cmd::TerminalInput(v1::TerminalInput {
                terminal_id: format!("t-{agent}"),
                data: b"<mark>".to_vec(),
            }))
            .map(|answer| answer.map(|_| "taken"))
        });
        std::thread::sleep(std::time::Duration::from_secs(3));
        let text = std::fs::read(&hand.typed).unwrap_or_default();
        let arrived = String::from_utf8_lossy(&text).contains("<mark>");
        format!("{doors}; record ended {ended:?}, a mark: sent {sent:?}, arrived {arrived}")
    }

    /// Waits until the `nth` prompt of `task` is typed to `name`, which then holds the card, and gives that prompt's text.
    fn typed(&self, name: &str, task: &str, nth: usize) -> String {
        let hand = &self.hands[name];
        wait_or(
            &format!("{}: prompt {nth} of {task} at {name}", self.name),
            || {
                // The prompt's last line ends the last block.
                hand.prompts(task)
                    .get(nth - 1)
                    .is_some_and(|p| p.contains("\u{1b}[201~"))
            },
            || {
                let text = std::fs::read(&hand.typed).unwrap_or_default();
                format!(
                    "{}; held by {:?}, steps {:?}, typed {:?}",
                    self.where_a_prompt_stays(hand),
                    self.task(task).claimed_by_agent_id,
                    flow_steps_in(self.events(), task),
                    String::from_utf8_lossy(&text)
                )
            },
        );
        assert_eq!(self.task(task).claimed_by_agent_id, hand.key);
        hand.prompts(task).remove(nth - 1)
    }

    /// The review card of `task` that is not archived, once the leader's machine has it.
    fn review_of(&mut self, task: &str) -> String {
        let mut found = Vec::new();
        wait("the review card", || {
            let answer = self.hand("lead").call("task_list", serde_json::json!({}));
            let text = answer["content"][0]["text"].as_str().unwrap();
            let rows: serde_json::Value = serde_json::from_str(text).unwrap();
            found = rows
                .as_array()
                .unwrap()
                .iter()
                .filter(|r| r["reviews"] == task)
                .map(|r| r["task_id"].as_str().unwrap().to_string())
                .collect();
            !found.is_empty()
        });
        found.pop().unwrap()
    }

    fn decide(&self, task: &str, decision: v1::TaskReviewDecision) {
        let report_revision = self.task(task).review.unwrap().report_revision;
        self.world
            .command(Cmd::TaskReviewDecide(v1::TaskReviewDecide {
                project_id: self.project.into(),
                task_id: task.into(),
                report_revision,
                decision: decision as i32,
            }));
    }

    /// The hub's events of this project's cards: a card's id says nothing about its project.
    fn events(&self) -> Vec<v1::Event> {
        use v1::event::Body;
        self.world.events(|e| {
            let project = match &e.body {
                Some(Body::TaskChanged(c)) => &c.project_id,
                Some(Body::TaskHistoryRecorded(h)) => &h.project_id,
                Some(Body::TaskDispatched(d)) => &d.project_id,
                _ => return false,
            };
            project == self.project
        })
    }

    fn step(&self, task: &str, step: &str) -> bool {
        let steps = flow_steps_in(self.events(), task);
        steps.iter().any(|s| s.starts_with(step))
    }

    /// Which of `names` got the first prompt of `task`.
    fn given_to(&self, task: &str, names: &[&'static str]) -> &'static str {
        self.given_again(task, names, 1)
    }

    /// Which of `names` got the prompt that makes `nth` of `task` among them, and holds the card.
    fn given_again(&self, task: &str, names: &[&'static str], nth: usize) -> &'static str {
        let typed = |name: &&str| self.hands[*name].prompts(task).len();
        wait(&format!("{}: prompt {nth} of {task}", self.name), || {
            names.iter().map(typed).sum::<usize>() == nth
        });
        let holder = self.task(task).claimed_by_agent_id;
        let held = names.iter().find(|n| self.hands[**n].key == holder);
        held.unwrap_or_else(|| panic!("{}: {task} is with {holder:?}", self.name))
    }

    /// `from` hands `task` on to `to`, which has it then.
    fn hand_on(&mut self, from: &str, to: &str, task: &str) {
        let to = self.key(to).to_string();
        self.hand(from).call(
            "handoff",
            serde_json::json!({"to": to, "task_id": task, "summary": "half done"}),
        );
        wait("the card with its new holder", || {
            self.task(task).claimed_by_agent_id == to
        });
    }

    /// Whether the last step in the history of `task` ended its run, as it does for a card that is gone.
    fn task_is_out_of_the_flow(&self, task: &str) -> bool {
        let steps = flow_steps_in(self.events(), task);
        steps.last().is_some_and(|s| s.contains("· task_gone"))
    }

    fn archive(&self, task: &str) {
        self.world.command(Cmd::BoardEdit(v1::BoardEdit {
            project_id: self.project.into(),
            edit: Some(v1::board_edit::Edit::Archive(v1::BoardTaskArchive {
                task_id: task.into(),
                archived: true,
            })),
        }));
    }

    /// Ends the session of `name`, on its machine.
    fn stop(&self, name: &str) {
        let (machine, agent) = self.key(name).split_once('/').unwrap();
        let on = match machine {
            "alpha" => &self.world.alpha,
            _ => &self.world.beta,
        };
        on.stop_agent(agent);
    }

    /// The next checks end with these numbers.
    fn checks_end(&self, with: &[u8]) {
        let lines: String = with.iter().map(|n| format!("{n}\n")).collect();
        std::fs::write(format!("{}.ends", self.checks.display()), lines).unwrap();
    }

    /// Waits for the `nth` review of `task` to be typed to the reviewer, and says its card.
    fn asked(&mut self, task: &str, nth: usize) -> String {
        wait("the review", || {
            let steps = flow_steps_in(self.events(), task);
            let looks = steps.iter().filter(|s| s.starts_with("look · given ·"));
            looks.count() == nth
        });
        let review = self.review_of(task);
        let asked = self.typed("rev", &review, 1);
        assert!(asked.contains(&format!("review of task {task}")), "{asked}");
        review
    }

    /// The developer gets `task` as its `nth` prompt and reports it, and the reviewer gets its first review.
    fn work_and_ask(&mut self, task: &str, nth: usize) -> String {
        self.typed("dev", task, nth);
        self.hand("dev").report(task);
        self.asked(task, 1)
    }

    /// Waits until the leader has heard these notices from the flow; one more is seen by the rows that go on after it.
    fn leader_hears(&mut self, texts: &[&str]) {
        let name = self.name;
        let lead = self.hand("lead");
        wait(&format!("{name}: the leader told {texts:?}"), || {
            lead.flow_notices().len() >= texts.len()
        });
        assert_eq!(lead.flow_notices(), texts, "{name}");
    }

    /// Waits until the run of `task` is paused; the leader hears it once, also some of the hub's passes later.
    fn pauses_once(&mut self, task: &str) {
        let paused = v1::TaskFlowRunState::Paused;
        wait(&format!("{}: the pause", self.name), || {
            self.task(task)
                .flow_run
                .is_some_and(|r| r.state() == paused)
        });
        let text = format!(
            "[flow accept] The flow has paused at a task, because the machine or the board refused its next step. It goes on when the \
             person who started it starts it again: {task}"
        );
        self.leader_hears(&[&text]);
        std::thread::sleep(std::time::Duration::from_secs(3));
        self.leader_hears(&[&text]);
    }

    /// The look every row ends with, once the flow has nothing left to do; taken again when all rows are through.
    fn closing_look(&mut self) {
        let heard = self.hand("lead").flow_notices();
        if let Some(before) = self.heard.replace(heard.clone()) {
            assert_eq!(before, heard, "{}: a word after the end", self.name);
        }
        let (mut checks, mut gives, mut given) = (0, 0, 0);
        // Every card the project ever had: one in the archive is not on the board any more.
        let mut cards = BTreeMap::new();
        for e in self.events() {
            if let Some(v1::event::Body::TaskChanged(c)) = e.body {
                cards.insert(c.task_id, c.title);
            }
        }
        for (id, title) in &cards {
            let what = format!("{}: {title} ({id})", self.name);
            let steps = flow_steps_in(self.events(), id);
            let counted = |text: &str| steps.iter().filter(|s| s.contains(text)).count();
            // The give of a review stands in the work's history.
            gives += counted(" · given ·");
            checks += counted("tests · passed ·") + counted("tests · failed ·");
            let claims = claims_in(self.events(), id);
            given += claims.len();
            let typed: BTreeMap<&str, usize> = self
                .hands
                .values()
                .map(|h| (h.key.as_str(), h.prompts(id).len()))
                .filter(|(_, n)| *n > 0)
                .collect();
            let mut claimed: BTreeMap<&str, usize> = BTreeMap::new();
            for c in &claims {
                *claimed.entry(c.as_str()).or_default() += 1;
            }
            assert_eq!(typed, claimed, "{what}: typed, claimed; {steps:?}");
            let said = dispatched_in(self.events(), id);
            assert_eq!(said, claims.len(), "{what}: said given, claimed; {steps:?}");
        }
        for t in self.tasks() {
            let running = v1::TaskFlowRunState::Running;
            let said = t.flow_run.as_ref().map(|r| r.state());
            assert_ne!(said, Some(running), "{}: {t:?}", self.name);
        }
        assert_eq!(gives, given, "{}: given, claimed", self.name);
        let ran = std::fs::read_to_string(&self.checks).unwrap_or_default();
        assert_eq!(ran.lines().count(), checks, "{}: checks run", self.name);
    }
}

const AGENTS: &[(&str, &str, TeamRole)] = &[
    ("lead", "beta", TeamRole::Leader),
    ("dev", "alpha", TeamRole::Developer),
    ("rev", "beta", TeamRole::Reviewer),
];

/// Row 1: two cards one after the other, all the way, the reviewer on the other machine.
fn the_plain_way(world: &World) -> Row<'_> {
    let mut row = Row::new(world, "plain", AGENTS);
    row.review(true);
    row.enable(PLAIN);
    let cards = [row.add("One"), row.add("Two")];
    for (i, card) in cards.iter().enumerate() {
        let work = row.typed("dev", card, 1);
        assert!(!work.contains("This task is a review"), "{work}");
        // One card at a time.
        if i == 0 {
            assert_eq!(row.task(&cards[1]).claimed_by_agent_id, "");
        }
        row.hand("dev").report(card);
        let review = row.asked(card, 1);
        row.hand("rev").report(&review);
        wait("the person asked", || {
            row.task(card)
                .flow_run
                .is_some_and(|r| r.step_id == "decide")
        });
        row.decide(card, v1::TaskReviewDecision::Accept);
        wait("the leader told", || {
            row.hand("lead").flow_notices().len() == i + 1
        });
        assert!(row.task(card).done && row.task(&review).done);
    }
    row.leader_hears(&[ALL_THE_WAY; 2]);
    row.closing_look();
    row
}

/// Row 2: the reviewer gives the work back with a reason; the developer gets that reason, works on, and a new review passes.
fn the_reviewer_gives_it_back(world: &World) -> Row<'_> {
    let mut row = Row::new(world, "back", AGENTS);
    row.enable(&without_review());
    let card = row.add("One");
    let first = row.work_and_ask(&card, 1);
    let reason = "the second line of a.txt is missing";
    row.hand("rev").call(
        "task_release",
        serde_json::json!({"task_id": first, "reason": reason}),
    );
    let again = row.typed("dev", &card, 2);
    assert!(again.contains("The review gave it back."), "{again}");
    assert!(again.contains(reason), "{again}");
    row.hand("dev").report(&card);
    let second = row.asked(&card, 2);
    assert_ne!(first, second);
    row.hand("rev").report(&second);
    row.leader_hears(&[ALL_THE_WAY]);
    assert!(row.task(&card).done && row.task(&second).done);
    row.closing_look();
    row
}

/// Row 3: the check fails; the developer gets the note and the check's output, works on, and the next check passes.
fn the_check_fails(world: &World) -> Row<'_> {
    let mut row = Row::new(world, "fails", AGENTS);
    row.checks_end(&[1, 0]);
    row.enable(&without_review());
    let card = row.add("One");
    row.typed("dev", &card, 1);
    row.hand("dev").report(&card);
    let again = row.typed("dev", &card, 2);
    assert!(again.contains("The tests failed."), "{again}");
    assert!(again.contains("check 1"), "{again}");
    row.hand("dev").report(&card);
    let review = row.asked(&card, 1);
    row.hand("rev").report(&review);
    row.leader_hears(&[ALL_THE_WAY]);
    row.closing_look();
    row
}

/// Row 3 on a board with Review: work in Review is the person's, so after a failed check the run waits for the owner and the leader hears
/// it once. ADR-0169 Amendment F (proposed) would change this row.
fn the_check_fails_with_review_on(world: &World) -> Row<'_> {
    let mut row = Row::new(world, "fails-review", AGENTS);
    row.review(true);
    row.checks_end(&[1]);
    row.enable(PLAIN);
    let card = row.add("One");
    row.typed("dev", &card, 1);
    row.hand("dev").report(&card);
    row.pauses_once(&card);
    row.closing_look();
    row
}

/// Row 10: the only agent that may review did the work itself: the run waits for the owner, and the leader hears it once.
fn nobody_else_may_review(world: &World) -> Row<'_> {
    let mut row = Row::new(world, "author", AGENTS);
    row.enable_with(&without_review(), TeamRole::Developer, None);
    let card = row.add("One");
    row.typed("dev", &card, 1);
    row.hand("dev").report(&card);
    row.pauses_once(&card);
    row.closing_look();
    row
}

/// Row 12: the card is archived while its review is out: the flow does nothing more with it and takes the next one.
fn the_card_is_archived(world: &World) -> Row<'_> {
    let mut row = Row::new(world, "archived", AGENTS);
    row.enable(&without_review());
    let (gone, next) = (row.add("Gone"), row.add("Next"));
    let left = row.work_and_ask(&gone, 1);
    row.archive(&gone);
    row.typed("dev", &next, 1);
    row.hand("rev").report(&left);
    row.hand("dev").report(&next);
    let review = row.asked(&next, 1);
    row.hand("rev").report(&review);
    row.leader_hears(&[ALL_THE_WAY]);
    let steps = flow_steps_in(row.events(), &gone);
    assert!(!steps.iter().any(|s| s.starts_with("tell")), "{steps:?}");
    row.closing_look();
    row
}

/// Row 14: the owner allowed one card: the second stays open and the leader hears it once; enabled again, the flow goes on with it.
fn the_budget_is_spent(world: &World) -> Row<'_> {
    let mut row = Row::new(world, "budget", AGENTS);
    let flow = without_review();
    row.enable_with(&flow, TeamRole::Reviewer, Some(1));
    let (one, two) = (row.add("One"), row.add("Two"));
    let review = row.work_and_ask(&one, 1);
    row.hand("rev").report(&review);
    let spent = "[flow accept] The flow has done all the tasks its owner allowed and takes no more. It goes on when the person who \
                 started it starts it again.";
    row.leader_hears(&[ALL_THE_WAY, spent]);
    assert_eq!(claims_in(row.events(), &two), Vec::<String>::new());
    row.enable_with(&flow, TeamRole::Reviewer, Some(1));
    let review = row.work_and_ask(&two, 1);
    row.hand("rev").report(&review);
    row.leader_hears(&[ALL_THE_WAY, spent, ALL_THE_WAY, spent]);
    row.closing_look();
    row
}

/// Row 13, inside the slot: the developer hands the card to the other developer, on the other machine: the run follows it.
fn handed_on_to_a_developer(world: &World) -> Row<'_> {
    let mut agents = AGENTS.to_vec();
    agents.push(("dev2", "beta", TeamRole::Developer));
    let mut row = Row::new(world, "inside", &agents);
    row.enable(&without_review());
    let card = row.add("One");
    let first = row.given_to(&card, &["dev", "dev2"]);
    let other = if first == "dev" { "dev2" } else { "dev" };
    row.hand_on(first, other, &card);
    row.hand(other).report(&card);
    let review = row.asked(&card, 1);
    row.hand("rev").report(&review);
    row.leader_hears(&[ALL_THE_WAY]);
    row.closing_look();
    row
}

/// Row 13, outside the slot: the developer hands the card to the leader: the run ends, the leader hears it once, the card goes on with
/// its new holder without the flow, and the flow takes the next one.
fn handed_on_to_somebody_else(world: &World) -> Row<'_> {
    let mut row = Row::new(world, "outside", AGENTS);
    row.enable(&without_review());
    let (away, next) = (row.add("Away"), row.add("Next"));
    row.typed("dev", &away, 1);
    let to = row.key("lead").to_string();
    row.hand("dev").call(
        "handoff",
        serde_json::json!({"to": to, "task_id": away, "summary": "half done"}),
    );
    let ended = "[flow accept] This task was handed to an agent outside the flow, so the flow stopped working on it.";
    wait("the leader told", || {
        let told = row.hand("lead").flow_notices();
        told.len() == 1 && told[0].starts_with(ended)
    });
    row.hand("lead").report(&away);
    let review = row.work_and_ask(&next, 1);
    row.hand("rev").report(&review);
    wait("the leader told of the next card", || {
        row.hand("lead").flow_notices().len() == 2
    });
    let told = row.hand("lead").flow_notices();
    assert_eq!(told[1], ALL_THE_WAY);
    wait("the card done without the flow", || row.task(&away).done);
    assert!(!row.step(&away, "tests"));
    row.closing_look();
    row
}

/// Row 5: the developer's session ends with the card in its hands: the card goes to Blocked and the leader hears why, once; it is not
/// given again by itself, and the next card goes to the other developer.
fn the_developer_ends(world: &World) -> Row<'_> {
    let mut agents = AGENTS.to_vec();
    agents.push(("dev2", "beta", TeamRole::Developer));
    let mut row = Row::new(world, "ended", &agents);
    row.enable(&without_review());
    let (left, next) = (row.add("Left"), row.add("Next"));
    let first = row.given_to(&left, &["dev", "dev2"]);
    let other = if first == "dev" { "dev2" } else { "dev" };
    wait("the prompt delivered", || row.step(&left, "give · held"));
    row.stop(first);
    wait("the leader told of the card left", || {
        row.hand("lead").flow_notices().len() == 1
    });
    assert_eq!(row.given_to(&next, &["dev", "dev2"]), other);
    row.hand(other).report(&next);
    let review = row.asked(&next, 1);
    row.hand("rev").report(&review);
    wait("the leader told of the next card", || {
        row.hand("lead").flow_notices().len() == 2
    });
    assert_eq!(row.hand("lead").flow_notices()[1], ALL_THE_WAY);
    assert_eq!(row.task(&left).claimed_by_agent_id, "");
    row.closing_look();
    row
}

/// The long row: five cards in one project, one after the other: one plain, one its review gives back, one that fails its check, one
/// handed on to the other developer, one archived while its review is out.
fn five_cards(world: &World) -> Row<'_> {
    const DEVS: &[&str] = &["dev", "dev2"];
    let mut agents = AGENTS.to_vec();
    agents.push(("dev2", "beta", TeamRole::Developer));
    let mut row = Row::new(world, "five", &agents);
    row.checks_end(&[0, 0, 0, 1, 0, 0, 0]);
    row.enable(&without_review());
    let cards: Vec<String> = ["Plain", "Back", "Fails", "Handed", "Archived"]
        .iter()
        .map(|t| row.add(t))
        .collect();
    let all = |row: &mut Row, n: usize| row.leader_hears(&vec![ALL_THE_WAY; n]);

    let who = row.given_to(&cards[0], DEVS);
    row.hand(who).report(&cards[0]);
    let review = row.asked(&cards[0], 1);
    row.hand("rev").report(&review);
    all(&mut row, 1);

    let who = row.given_to(&cards[1], DEVS);
    row.hand(who).report(&cards[1]);
    let review = row.asked(&cards[1], 1);
    row.hand("rev").call(
        "task_release",
        serde_json::json!({"task_id": review, "reason": "once more"}),
    );
    let who = row.given_again(&cards[1], DEVS, 2);
    row.hand(who).report(&cards[1]);
    let review = row.asked(&cards[1], 2);
    row.hand("rev").report(&review);
    all(&mut row, 2);

    let who = row.given_to(&cards[2], DEVS);
    row.hand(who).report(&cards[2]);
    let who = row.given_again(&cards[2], DEVS, 2);
    row.hand(who).report(&cards[2]);
    let review = row.asked(&cards[2], 1);
    row.hand("rev").report(&review);
    all(&mut row, 3);

    let who = row.given_to(&cards[3], DEVS);
    let other = if who == "dev" { "dev2" } else { "dev" };
    row.hand_on(who, other, &cards[3]);
    row.hand(other).report(&cards[3]);
    let review = row.asked(&cards[3], 1);
    row.hand("rev").report(&review);
    all(&mut row, 4);

    let who = row.given_to(&cards[4], DEVS);
    row.hand(who).report(&cards[4]);
    let review = row.asked(&cards[4], 1);
    row.archive(&cards[4]);
    wait("the run of the archived card ended", || {
        row.task_is_out_of_the_flow(&cards[4])
    });
    row.hand("rev").report(&review);
    all(&mut row, 4);
    row.closing_look();
    row
}

type Body = for<'a> fn(&'a World) -> Row<'a>;
const ROWS: &[(&str, Body)] = &[
    ("plain", the_plain_way),
    ("back", the_reviewer_gives_it_back),
    ("fails", the_check_fails),
    ("fails-review", the_check_fails_with_review_on),
    ("author", nobody_else_may_review),
    ("archived", the_card_is_archived),
    ("budget", the_budget_is_spent),
    ("inside", handed_on_to_a_developer),
    ("outside", handed_on_to_somebody_else),
    ("ended", the_developer_ends),
    ("five", five_cards),
];

#[test]
fn a_flow_does_what_each_row_says() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("accept");
    std::fs::create_dir_all(&home).unwrap();
    let holders = Holders(vec![home.join("alpha"), home.join("beta")]);
    let names: Vec<&'static str> = ROWS.iter().map(|(n, _)| *n).collect();
    let world = World::new(&home, &names);
    let red = std::thread::scope(|s| {
        let runs: Vec<_> = ROWS
            .iter()
            .map(|(name, body)| (*name, s.spawn(|| body(&world))))
            .collect();
        let (mut red, mut through) = (Vec::new(), Vec::new());
        for (name, run) in runs {
            match run.join() {
                Ok(row) => through.push(row),
                Err(_) => red.push(name),
            }
        }
        // Once more for every row now that all are through: nothing came after its end, and nobody heard a second word.
        let again = through.into_iter().map(|mut row| {
            let name = row.name;
            (name, s.spawn(move || row.closing_look()))
        });
        let again: Vec<_> = again.collect();
        red.extend(
            again
                .into_iter()
                .filter_map(|(name, look)| look.join().is_err().then_some(name)),
        );
        red
    });
    let World {
        served,
        alpha,
        beta,
        ..
    } = world;
    served.end();
    drop((alpha, beta));
    drop(holders);
    assert!(red.is_empty(), "red rows: {red:?}");
    let _ = std::fs::remove_dir_all(&home);
}
