//! t-15740: what a flow must do, row by row, over real links: one hub (mTLS, its flow loop), two real nodes (alpha and beta), stand-in
//! agents and one project for each row, so the rows run beside each other. Every row ends with the same look ([`Row::closing_look`]):
//! what was given, claimed and typed is one number, every check asked for ran once and no other did, nobody holds a card without a
//! prompt of it, and no run is said to go on with nothing under way.
//!
//! Rows named `own-…` are the same on a machine's own board: their project has a folder on alpha only.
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
use std::sync::{Mutex, RwLock, RwLockReadGuard};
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
/// The message step's own words, whichever flow says them.
const WENT: &str = " A card went all the way.";
const REFUSED: &str = "the machine or the board refused its next step";
const BLOCKED: &str =
    "[flow accept] The flow set this task aside and stopped working on it. If its agent gave it back, the reason is on the card. \
     The flow takes it again only when the person moves it to To do: ";

/// Something a row can take away and bring back. While it is away every other look at it waits, so only rows that run alone do that.
struct Held<T>(RwLock<Option<T>>);

struct Got<'a, T>(RwLockReadGuard<'a, Option<T>>);

impl<T> std::ops::Deref for Got<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.0.as_ref().unwrap()
    }
}

impl<T> Held<T> {
    fn new(it: T) -> Self {
        Self(RwLock::new(Some(it)))
    }

    fn get(&self) -> Got<'_, T> {
        Got(self.0.read().unwrap())
    }

    fn change(&self, how: impl FnOnce(T) -> T) {
        let mut it = self.0.write().unwrap();
        *it = Some(how(it.take().unwrap()));
    }
}

/// The hub, its two machines and the rows' projects.
struct World {
    ground: Ground,
    served: Held<Served>,
    /// What the hub agrees on.
    agreed: Vec<&'static str>,
    alpha: Held<Machine>,
    beta: Held<Machine>,
    /// Each row's project, by the row's name.
    projects: BTreeMap<&'static str, String>,
    /// The hub's events read so far and the last one's place: every row looks often, and only at what is new.
    log: Mutex<(u64, Vec<v1::Event>)>,
}

impl World {
    fn new(home: &Path, rows: &[&'static str]) -> Self {
        Self::without(home, rows, &[])
    }

    /// [`Self::new`], with links that do not agree on these: as machines of an older release.
    fn without(home: &Path, rows: &[&'static str], left_out: &[&str]) -> Self {
        let ground = Ground::new(home);
        // As the shipped hub, which agrees on everything a node offers (`the_hub_agrees_on_every_capability_a_node_offers`), what a
        // node offers under its policy for flows included.
        let mut agreed = FLOW_CAPABILITIES.to_vec();
        // `board.edit.v1`: a node offers it on every link, and gives a shared card back only over a link that agreed.
        agreed.extend([
            agora_protocol::handshake::FLOW_CHECK_END_V1,
            agora_protocol::handshake::FLOW_MANY_V1,
            agora_protocol::handshake::BOARD_EDIT_V1,
            // Without it a node that starts again does not send the give-backs its last run left.
            agora_protocol::handshake::BOARD_HISTORY_V1,
            agora_protocol::handshake::BOARD_LOCAL_REVIEW_V1,
            agora_protocol::handshake::TEAM_SPECIALISTS_V1,
            agora_protocol::handshake::FLOW_SPECIALISTS_V1,
        ]);
        agreed.extend_from_slice(agora_node::uplink_client::CAPABILITIES);
        agreed.sort_unstable();
        agreed.dedup();
        agreed.retain(|c| !left_out.contains(c));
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
        let all = || origins.iter().map(|(o, r)| (o.as_path(), r.as_str()));
        // A project only one machine has a folder of stays on that machine's own board.
        let shared: Vec<(&Path, &str)> = all().filter(|(_, r)| !r.contains("/flow-own-")).collect();
        let reviewed: Vec<String> = projects
            .iter()
            .filter(|(row, _)| OWN_WITH_REVIEW.contains(row))
            .map(|(_, project)| format!("\"{project}\""))
            .collect();
        let review = format!("board.local_review = {}\n", reviewed.join(","));
        let machine = |name: &str| {
            let typed = home.join(format!("typed-{name}"));
            std::fs::create_dir_all(&typed).unwrap();
            let record = [
                "--record-input".into(),
                typed.to_string_lossy().into_owned(),
            ];
            let mut policy = "flow = give_and_check\n".to_string();
            if name == OWN && !reviewed.is_empty() {
                policy.push_str(&review);
            }
            let of = if name == OWN {
                all().collect()
            } else {
                shared.clone()
            };
            ground.machine_with(&served, name, &policy, &of, &record)
        };
        let (alpha, beta) = (machine("alpha"), machine("beta"));
        World {
            ground,
            served: Held::new(served),
            agreed,
            alpha: Held::new(alpha),
            beta: Held::new(beta),
            projects,
            log: Mutex::new((0, Vec::new())),
        }
    }

    /// The hub ends, `meanwhile` happens, and it starts again on its database and its port.
    fn hub_away(&self, meanwhile: impl FnOnce()) {
        self.served.change(|served| {
            served.end();
            meanwhile();
            let ground = &self.ground;
            serve_with(
                &ground.home.join("hub.db"),
                &ground.ca,
                ground.addr,
                &self.agreed,
            )
        });
    }

    fn held(&self, name: &str) -> &Held<Machine> {
        match name {
            "alpha" => &self.alpha,
            _ => &self.beta,
        }
    }

    fn machine(&self, name: &str) -> Got<'_, Machine> {
        self.held(name).get()
    }

    /// The hub's events, oldest first, that `of` keeps.
    fn events(&self, of: impl Fn(&v1::Event) -> bool) -> Vec<v1::Event> {
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        let new = self.served.get().hub().store().events_after(log.0, 100_000);
        for row in new.unwrap() {
            log.0 = row.pos;
            log.1
                .push(v1::Event::decode(row.payload.as_slice()).unwrap());
        }
        log.1.iter().filter(|e| of(e)).cloned().collect()
    }

    /// The owner's command to the hub (`to` empty) or, through it, to the machine `to`.
    fn command(&self, to: &str, c: Cmd) -> v1::command_ok::Result {
        let (served, ca) = (self.served.get(), &self.ground.ca.0);
        ok(&served.command_to(to, self.ground.addr, ca, c))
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

    /// Reports `task` as soon as the board can be reached; nothing else may refuse it.
    fn report_when_it_can(&mut self, task: &str) {
        let done = serde_json::json!({"task_id": task, "summary": "done"});
        wait("the report taken", || {
            let answer = self.tools.call("task_complete", done.clone());
            let away = answer.to_string().contains("board.unavailable");
            assert!(answer["isError"] != true || away, "{answer}");
            !away
        });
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
            .flat_map(notices_in)
            .collect()
    }
}

/// The notices one message holds: what a flow, or several, had to say to one reader while a post to it was out comes as one, a notice a
/// line (t-16565). None in a message that is not a flow's.
fn notices_in(body: &str) -> Vec<String> {
    if !body.starts_with("[flow ") {
        return Vec::new();
    }
    // A flow's own text may have lines too: only a line with a flow's name begins a notice.
    let mut notices: Vec<String> = Vec::new();
    for line in body.split('\n') {
        match notices.last_mut() {
            Some(open) if !line.starts_with("[flow ") => {
                open.push('\n');
                open.push_str(line);
            }
            _ => notices.push(line.to_string()),
        }
    }
    notices
        .into_iter()
        .map(|b| match b.split_once(WENT) {
            // t-15894: a message step's text names its task after it; the rows compare the owner's words.
            Some((flow, task)) => {
                let id = task
                    .strip_prefix(" (task t-")
                    .and_then(|t| t.strip_suffix(')'));
                assert!(id.is_some_and(|n| n.parse::<u64>().is_ok()), "{b}");
                format!("{flow}{WENT}")
            }
            None => b,
        })
        .collect()
}

#[test]
fn a_message_of_several_notices_is_read_as_each_of_them() {
    let two = "[flow accept] A card went all the way. (task t-1)\n[flow second] It paused.\nAsk its owner.\n\
               [flow accept] A card went all the way. (task t-12)";
    assert_eq!(
        notices_in(two),
        [
            ALL_THE_WAY,
            "[flow second] It paused.\nAsk its owner.",
            ALL_THE_WAY
        ]
    );
    assert!(notices_in("t-1 is yours").is_empty());
}

/// One row: its project, its agents by name, and the file its checks write themselves into.
struct Row<'a> {
    world: &'a World,
    name: &'static str,
    project: &'a str,
    /// The machine that keeps the row's board; empty: the hub does.
    writer: &'static str,
    hands: BTreeMap<&'static str, Hand>,
    version: u64,
    checks: PathBuf,
    /// How often the owner enabled a flow, for the next statement's nonce.
    enabled: u32,
    /// What the leader had heard at the closing look.
    heard: Option<Vec<String>>,
    /// Checks that ran and whose answer no hub was there to take.
    lost: usize,
    /// Gives taken back before their agent read them, by card.
    taken_back: BTreeMap<String, usize>,
    /// How long the owner's next word for the flow holds.
    holds_for_ms: u64,
    /// The checks an hour the owner allows; `None`: as many as the hub does.
    checks_an_hour: Option<u32>,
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
            writer: if name.starts_with("own-") { OWN } else { "" },
            hands: BTreeMap::new(),
            version: 0,
            checks: world.ground.home.join(format!("checks-{name}")),
            enabled: 0,
            heard: None,
            lost: 0,
            taken_back: BTreeMap::new(),
            holds_for_ms: 60 * 60 * 1000,
            checks_an_hour: None,
        };
        for (hand, machine, role) in agents {
            // `alpha chat`: a structured agent there.
            let (machine, kind) = machine.split_once(' ').unwrap_or((machine, "probe"));
            let machine = if row.writer.is_empty() {
                machine
            } else {
                row.writer
            };
            let on = world.machine(machine);
            let id = on.start_agent_of(kind, project);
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
            let s = world.served.get().snapshot();
            let here = s.checkouts.iter().filter(|c| c.project_id == project);
            here.count() == if row.writer.is_empty() { 2 } else { 1 }
        });
        row
    }

    /// The owner's command to who keeps the row's board.
    fn command(&self, c: Cmd) -> v1::command_ok::Result {
        self.world.command(self.writer, c)
    }

    fn set_role(&mut self, key: &str, role: TeamRole) {
        let mut live = None;
        wait("the agent and its run on the hub", || {
            live = self.live(key);
            live.is_some()
        });
        let live = live.unwrap();
        assert_eq!(live.project_id, self.project);
        let (node, agent) = key.split_once('/').unwrap();
        let set = self.command(Cmd::TeamRoleSet(v1::TeamRoleSet {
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

    /// Whether the board has Review; a machine's own board has it by the machine's policy ([`OWN_WITH_REVIEW`]).
    fn review(&self, enabled: bool) {
        if !self.writer.is_empty() {
            return assert_eq!(OWN_WITH_REVIEW.contains(&self.name), enabled);
        }
        self.command(Cmd::TaskReviewSet(v1::TaskReviewSet {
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
        let statement = self.statement(flow, reviewer, tasks);
        self.sign_and_enable(statement, false);
    }

    /// The owner enables `flow`, called `name`, beside the one in force.
    fn enable_beside(&mut self, flow: &str, name: &str) {
        let mut statement = self.statement(flow, TeamRole::Reviewer, None);
        statement.name = name.into();
        self.sign_and_enable(statement, true);
    }

    fn sign_and_enable(&mut self, mut statement: v1::FlowStatement, beside: bool) {
        // As the window signs it: a flow in force is replaced by its own hash, any other is added; with a machine that knows one flow only
        // the statement takes the place of whatever there was.
        let many = agora_protocol::handshake::FLOW_MANY_V1;
        let message = if self.world.agreed.contains(&many) {
            let in_force = [v1::FlowState::Enabled, v1::FlowState::BudgetSpent];
            let now = self.flow_now().filter(|(now, _)| in_force.contains(now));
            if let Some((_, sha)) = now.filter(|_| !beside) {
                statement.replaces_flow_sha256 = sha;
            }
            agora_protocol::flow::message_v2_of(&statement)
        } else {
            agora_protocol::flow::message_of(&statement)
        };
        statement.signature = self.world.ground.owner.sign(&message);
        self.command(Cmd::FlowEnable(v1::FlowEnable {
            expected_team_version: self.version,
            statement: Some(statement),
        }));
        self.version += 1;
    }

    /// The owner's statement of `flow` for the team as it is now, not signed yet.
    fn statement(
        &mut self,
        flow: &str,
        reviewer: TeamRole,
        tasks: Option<u32>,
    ) -> v1::FlowStatement {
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
        v1::FlowStatement {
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
            budget: (tasks.is_some() || self.checks_an_hour.is_some()).then(|| v1::FlowBudget {
                tasks: tasks.unwrap_or_default(),
                checks_per_hour: self.checks_an_hour.unwrap_or_default(),
                ..Default::default()
            }),
            team_version: self.version + 1,
            issued_at_ms: now,
            expires_at_ms: now + self.holds_for_ms,
            nonce: format!("{:032x}", self.enabled),
            signer_device_id: "dev-1".into(),
            ..Default::default()
        }
    }

    /// The owner names the agent `name` as the developer: gives the run it has now the specialist's role, made at the first time, and
    /// enables `flow` pinned to it (ADR-0185).
    fn enable_naming(&mut self, flow: &str, name: &str) {
        use v1::specialist_request::Action;
        let read = self.specialists(Action::Read(true));
        if read.definitions.is_empty() {
            self.specialists(Action::Create(v1::SpecialistDefinition {
                role: None,
                name: "Engines".into(),
                icon: "code".into(),
                base: TeamRole::Developer as i32,
                instructions: "Look after the engines.".into(),
            }));
        }
        let role = self.specialists(Action::Read(true)).definitions[0].role;
        let live = self.live(self.key(name)).unwrap();
        let (node, agent) = self.key(name).split_once('/').unwrap();
        let agent = v1::TeamAgentIdentity {
            node_id: node.into(),
            agent_id: agent.into(),
            first_run_id: live.first_run_id,
        };
        self.specialists(Action::Assign(v1::SpecialistAssignment {
            agent: Some(agent.clone()),
            run_id: live.run_id.clone(),
            role,
        }));
        let mut statement = self.statement(flow, TeamRole::Reviewer, None);
        statement.bindings[0].to = Some(v1::flow_role_binding::To::Agent(agent));
        // The message is made only of a statement whose shape is whole.
        statement.signature = vec![0; 64];
        let mut enable = v1::SpecialistFlowEnable {
            statement: Some(statement),
            pins: vec![v1::SpecialistFlowBinding {
                slot: "developer".into(),
                role,
                run_id: live.run_id,
            }],
            expected_team_version: self.version,
        };
        let message = agora_protocol::flow::specialist_message(&enable, server::now_ms()).unwrap();
        enable.statement.as_mut().unwrap().signature = self.world.ground.owner.sign(&message);
        self.command(Cmd::SpecialistFlowEnable(enable));
        self.version += 1;
    }

    /// The owner's word about the project's specialists, and the catalogue after it.
    fn specialists(&mut self, action: v1::specialist_request::Action) -> v1::SpecialistCatalogue {
        let said = self.command(Cmd::SpecialistRequest(v1::SpecialistRequest {
            project_id: self.project.into(),
            expected_team_version: self.version,
            action: Some(action),
        }));
        let v1::command_ok::Result::SpecialistCatalogue(catalogue) = said else {
            panic!("not a catalogue: {said:?}");
        };
        self.version = catalogue.team_version;
        catalogue
    }

    /// The agent `key` as the hub shows it, once its first run and its run are known.
    fn live(&self, key: &str) -> Option<v1::AgentSnapshot> {
        let agents = self.world.served.get().snapshot().agents;
        agents
            .into_iter()
            .find(|a| a.agent_id == key && a.first_run_id.len() == 16 && a.run_id.len() == 16)
    }

    /// The process of the agent `name` ends without anybody's word, and its machine starts it again: the same agent on another run.
    fn crash(&mut self, name: &str) {
        let key = self.key(name).to_string();
        let (machine, agent) = key.split_once('/').unwrap();
        let on = self.world.machine(machine);
        let before = self.live(&key).unwrap().run_id;
        let id = agora_core::AgentId::new(agent);
        let pid = {
            let s = on.node.supervisor.lock().unwrap();
            s.terminal(&id).unwrap().pid()
        };
        agora_platform::terminate_process(pid).unwrap();
        wait("the agent on another run", || {
            self.live(&key).is_some_and(|a| a.run_id != before)
        });
    }

    /// The node of `name` stops and starts again; its agents run on in its holder and find their way back to it.
    fn restart(&mut self, name: &str) {
        self.world.held(name).change(Machine::restart);
        let on = self.world.machine(name);
        for hand in self.hands.values_mut() {
            let (machine, agent) = hand.key.split_once('/').unwrap();
            if machine == name {
                let id = agora_core::AgentId::new(agent);
                hand.tools = Tools::open(&on.node.mesh.socket_path(&id));
            }
        }
    }

    /// The newest word of the hub about the row's flow: its state and hash.
    fn flow_now(&self) -> Option<(v1::FlowState, Vec<u8>)> {
        self.world
            .events(|e| matches!(e.body, Some(v1::event::Body::FlowChanged(_))))
            .into_iter()
            .filter_map(|e| match e.body {
                Some(v1::event::Body::FlowChanged(c)) => Some(c),
                _ => None,
            })
            .rfind(|f| f.project_id == self.project)
            .map(|f| (f.state(), f.flow_sha256))
    }

    /// The leader is told that the flow's time is over.
    fn hears_of_the_end(&mut self) {
        wait("the leader told of the end", || {
            let told = self.hand("lead").flow_notices();
            told.iter()
                .any(|t| t.contains("the time its owner allowed is over"))
        });
    }

    /// The owner stops the flow.
    fn stop_flow(&self) {
        let flow_sha256 = self.flow_now().unwrap().1;
        self.command(Cmd::FlowStop(v1::FlowStop {
            project_id: self.project.into(),
            flow_sha256,
            task_id: String::new(),
        }));
    }

    /// The owner stops the flow for one card.
    fn stop_for(&self, task: &str) {
        let flow_sha256 = self.flow_now().unwrap().1;
        self.command(Cmd::FlowStop(v1::FlowStop {
            project_id: self.project.into(),
            flow_sha256,
            task_id: task.into(),
        }));
    }

    /// The owner puts a done card back in To do.
    fn reopen(&self, task: &str) {
        self.command(Cmd::BoardEdit(v1::BoardEdit {
            project_id: self.project.into(),
            edit: Some(v1::board_edit::Edit::Reopen(v1::BoardTaskReopen {
                task_id: task.into(),
                stage: v1::TaskStage::Todo as i32,
            })),
        }));
    }

    /// The person puts the open card `task` in To do.
    fn to_do(&self, task: &str) {
        self.command(Cmd::BoardEdit(v1::BoardEdit {
            project_id: self.project.into(),
            edit: Some(v1::board_edit::Edit::Change(v1::BoardTaskChange {
                task_id: task.into(),
                stage: Some(v1::TaskStage::Todo as i32),
                ..Default::default()
            })),
        }));
    }

    /// The folder agent `name` works in.
    fn folder(&self, name: &str) -> PathBuf {
        let (machine, agent) = self.key(name).split_once('/').unwrap();
        let on = self.world.machine(machine);
        let node = &on.node;
        let list = node.supervisor.lock().unwrap().list();
        let agent = list.into_iter().find(|v| v.id.as_str() == agent);
        agent.unwrap().worktree
    }

    fn tasks(&self) -> Vec<v1::TaskSnapshot> {
        let mut tasks = self.world.served.get().snapshot().tasks;
        tasks.retain(|t| t.project_id == self.project);
        tasks
    }

    fn task(&self, id: &str) -> v1::TaskSnapshot {
        self.hub_knows(|| self.tasks().iter().any(|t| t.task_id == id));
        let mut tasks = self.tasks().into_iter();
        tasks.find(|t| t.task_id == id).unwrap()
    }

    /// A card in To do, made by the leader and put there by the owner.
    fn add(&mut self, title: &str) -> String {
        self.add_labelled(title, &[])
    }

    fn add_labelled(&mut self, title: &str, labels: &[&str]) -> String {
        self.hand("lead").call(
            "task_create",
            serde_json::json!({ "title": title, "labels": labels }),
        );
        let mut id = None;
        wait("the card on the row's board", || {
            id = self
                .tasks()
                .into_iter()
                .find(|t| t.title == title && t.local_board_node_id == self.writer)
                .map(|t| t.task_id);
            id.is_some()
        });
        let id = id.unwrap();
        self.command(to_do(self.project, id.clone()));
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
                    self.steps(task),
                    String::from_utf8_lossy(&text)
                )
            },
        );
        self.hub_knows(|| self.task(task).claimed_by_agent_id == hand.key);
        assert_eq!(self.task(task).claimed_by_agent_id, hand.key);
        hand.prompts(task).remove(nth - 1)
    }

    /// On the hub's board what is claimed is claimed before it is typed. A machine's own board is ahead of the hub, which hears it after.
    fn hub_knows(&self, there: impl FnMut() -> bool) {
        if !self.writer.is_empty() {
            wait("the hub told by the board's machine", there);
        }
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
        let (project_id, task_id) = (self.project.to_string(), task.to_string());
        let decision = decision as i32;
        if self.writer.is_empty() {
            self.command(Cmd::TaskReviewDecide(v1::TaskReviewDecide {
                project_id,
                task_id,
                report_revision,
                decision,
                return_note: String::new(),
            }));
            return;
        }
        // On a machine's own board the owner's device signs it.
        let mut decide = v1::LocalTaskReviewDecide {
            project_id,
            task_id,
            report_revision,
            decision,
            authorization: Some(v1::DirectoryAuthorization {
                device_id: "dev-1".into(),
                nonce: format!("{:032x}", server::now_ms()),
                expires_at_ms: server::now_ms() + 60_000,
                signature: Vec::new(),
            }),
            return_note: String::new(),
        };
        let message = agora_protocol::local_review::signed_message(self.writer, &decide).unwrap();
        decide.authorization.as_mut().unwrap().signature = self.world.ground.owner.sign(&message);
        self.command(Cmd::LocalTaskReviewDecide(decide));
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

    /// The flow's steps in the card's history. A machine's own board keeps that history to itself and says it when asked.
    fn steps(&self, task: &str) -> Vec<String> {
        if self.writer.is_empty() {
            return flow_steps_in(self.events(), task);
        }
        let socket = &self.world.machine(self.writer).again.cfg.socket.clone();
        let read = agora_node::control::Client::connect(socket)
            .unwrap()
            .call(Cmd::TaskRead(v1::TaskRead {
                project_id: self.project.into(),
                task_id: task.into(),
            }))
            .unwrap()
            .unwrap();
        let Some(v1::command_ok::Result::TaskRead(read)) = read.result else {
            panic!("{}: {read:?}", self.name);
        };
        // It keeps the newest 32 lines: a row that came near it would no longer be counted whole.
        assert!(read.history.len() < 32, "{}: {task}", self.name);
        let steps = read.history.into_iter();
        steps
            .filter(|e| e.kind() == v1::TaskHistoryKind::FlowStep)
            .map(|e| e.text)
            .collect()
    }

    /// Every card the project ever had, by its title: one in the archive is not on the board any more.
    fn cards(&self) -> BTreeMap<String, String> {
        use v1::event::Body;
        use v1::local_task_board_changed::Task;
        let of_project = |e: &v1::Event| match &e.body {
            Some(Body::TaskChanged(c)) => c.project_id == self.project,
            Some(Body::LocalTaskBoardChanged(c)) => c.project_id == self.project,
            _ => false,
        };
        let events = self.world.events(of_project).into_iter();
        let cards: BTreeMap<String, String> = events
            .filter_map(|e| match e.body {
                Some(Body::TaskChanged(c)) => Some((c.task_id, c.title)),
                Some(Body::LocalTaskBoardChanged(c)) => match c.task {
                    Some(Task::Upsert(row)) => Some((row.task_id, row.title)),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert!(!cards.is_empty(), "{}: no card seen", self.name);
        cards
    }

    fn step(&self, task: &str, step: &str) -> bool {
        let steps = self.steps(task);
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
        self.hub_knows(|| !self.task(task).claimed_by_agent_id.is_empty());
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

    /// The developer that got `task` hands it to the other one, who reports it; the flow asks that one's machine for the check and pauses.
    fn handed_on_and_paused(&mut self, task: &str) {
        let first = self.given_to(task, &["dev", "dev2"]);
        let other = if first == "dev" { "dev2" } else { "dev" };
        let before = self.checks_run();
        self.hand_on(first, other, task);
        self.hand(other).report(task);
        wait(&format!("{}: the pause", self.name), || {
            self.task(task)
                .flow_run
                .is_some_and(|r| r.paused_why == "checkout")
        });
        // The leader hears it before anybody does something about it.
        let notice = handed_on_notice(task);
        wait(
            &format!("{}: the leader told of the pause", self.name),
            || self.hand("lead").flow_notices().contains(&notice),
        );
        assert_eq!(self.checks_run(), before, "no check in either folder");
    }

    /// The flow gives `task` once more and it goes the plain way.
    fn done_after_all(&mut self, task: &str) {
        const DEVS: &[&str] = &["dev", "dev2"];
        wait(&format!("{}: given anew", self.name), || {
            let task = self.task(task);
            !task.done && DEVS.iter().any(|d| self.key(d) == task.claimed_by_agent_id)
        });
        let who = self.task(task).claimed_by_agent_id;
        let who = *DEVS.iter().find(|d| self.key(d) == who).unwrap();
        let nth = self.hands[who].prompts(task).len().max(1);
        self.typed(who, task, nth);
        self.hand(who).report(task);
        let review = self.asked(task, 1);
        self.hand("rev").report(&review);
    }

    /// Whether the last step in the history of `task` ended its run, as it does for a card that is gone.
    fn task_is_out_of_the_flow(&self, task: &str) -> bool {
        let steps = self.steps(task);
        steps.last().is_some_and(|s| s.contains("· task_gone"))
    }

    fn archive(&self, task: &str) {
        self.command(Cmd::BoardEdit(v1::BoardEdit {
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
        self.world.machine(machine).stop_agent(agent);
    }

    /// The next checks end with these numbers.
    fn checks_end(&self, with: &[u8]) {
        let lines: String = with.iter().map(|n| format!("{n}\n")).collect();
        std::fs::write(format!("{}.ends", self.checks.display()), lines).unwrap();
    }

    fn checks_run(&self) -> usize {
        let ran = std::fs::read_to_string(&self.checks).unwrap_or_default();
        ran.lines().count()
    }

    /// Puts `name`, a structured agent on `alpha`, into a turn that lasts until [`Self::turn_over`].
    fn keep_busy(&self, name: &str) {
        let agent = self.key(name).split_once('/').unwrap().1.to_string();
        let socket = &self.world.alpha.get().again.cfg.socket.clone();
        agora_node::control::Client::connect(socket)
            .unwrap()
            .call(Cmd::AgentPrompt(v1::AgentPrompt {
                agent_id: agent,
                text: "hold:busy".into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap();
    }

    fn turn_over(&self, name: &str) {
        let folder = self.folder(name);
        std::fs::write(folder.join("go.txt"), "").unwrap();
        wait("the agent's turn over", || {
            folder.join("later.txt").exists()
        });
    }

    /// Checks that start from now on run until this file is gone.
    fn hold_checks(&self) -> PathBuf {
        let hold = PathBuf::from(format!("{}.hold", self.checks.display()));
        std::fs::write(&hold, "").unwrap();
        hold
    }

    /// Waits for the `nth` review of `task` to be typed to the reviewer, and says its card.
    fn asked(&mut self, task: &str, nth: usize) -> String {
        wait("the review", || {
            let steps = self.steps(task);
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
    fn pauses_once(&mut self, task: &str, why: &str) {
        let paused = v1::TaskFlowRunState::Paused;
        wait(&format!("{}: the pause", self.name), || {
            self.task(task)
                .flow_run
                .is_some_and(|r| r.state() == paused)
        });
        let text = format!(
            "[flow accept] The flow has paused at a task, because {why}. It goes on when the person \
             who started it starts it again: {task}"
        );
        self.leader_hears(&[&text]);
        std::thread::sleep(std::time::Duration::from_secs(3));
        self.leader_hears(&[&text]);
    }

    /// The person is asked about the second report of `task`, accepts it, and the leader hears the end once.
    fn accepted_at_the_end(&mut self, task: &str) {
        wait(&format!("{}: the person asked", self.name), || {
            self.task(task)
                .flow_run
                .is_some_and(|r| r.step_id == "decide")
        });
        let report = self.task(task).review.unwrap();
        assert_eq!(report.report_revision, 2, "{report:?}");
        self.decide(task, v1::TaskReviewDecision::Accept);
        self.leader_hears(&[ALL_THE_WAY]);
        self.hub_knows(|| self.task(task).done);
        assert!(self.task(task).done);
    }

    /// The look every row ends with, once the flow has nothing left to do; taken again when all rows are through.
    fn closing_look(&mut self) {
        // The leader hears the end from the board's machine, the hub a moment later: its copy of the runs is looked at once it has them.
        let running = v1::TaskFlowRunState::Running;
        self.hub_knows(|| {
            self.tasks()
                .iter()
                .all(|t| t.flow_run.as_ref().is_none_or(|r| r.state() != running))
        });
        let heard = self.hand("lead").flow_notices();
        if let Some(before) = self.heard.replace(heard.clone()) {
            assert_eq!(before, heard, "{}: a word after the end", self.name);
        }
        let (mut checks, mut gives, mut given) = (0, 0, 0);
        let cards = self.cards();
        for (id, title) in &cards {
            let what = format!("{}: {title} ({id})", self.name);
            let steps = self.steps(id);
            let counted = |text: &str| steps.iter().filter(|s| s.contains(text)).count();
            // The give of a review stands in the work's history.
            gives += counted(" · given ·");
            checks += counted("tests · passed ·") + counted("tests · failed ·");
            let typed: BTreeMap<&str, usize> = self
                .hands
                .values()
                .map(|h| (h.key.as_str(), h.prompts(id).len()))
                .filter(|(_, n)| *n > 0)
                .collect();
            if !self.writer.is_empty() {
                // A machine's own board tells the hub how its cards stand now, not each claim: there what was typed is counted against
                // the flow's gives.
                assert!(self.taken_back.is_empty(), "{what}");
                given += typed.values().sum::<usize>();
                continue;
            }
            let claims = claims_in(self.events(), id);
            given += claims.len();
            let mut claimed: BTreeMap<&str, usize> = BTreeMap::new();
            for c in &claims {
                *claimed.entry(c.as_str()).or_default() += 1;
            }
            let back = self.taken_back.get(id).copied().unwrap_or(0);
            let claimed_and_typed = (claimed.values().sum::<usize>(), typed.values().sum());
            if back == 0 {
                assert_eq!(typed, claimed, "{what}: typed, claimed; {steps:?}");
            } else {
                let (claims, typed): (usize, usize) = claimed_and_typed;
                assert_eq!(typed + back, claims, "{what}: typed, claimed; {steps:?}");
            }
            let said = dispatched_in(self.events(), id);
            assert_eq!(said, claims.len(), "{what}: said given, claimed; {steps:?}");
        }
        for t in self.tasks() {
            let said = t.flow_run.as_ref().map(|r| r.state());
            assert_ne!(said, Some(running), "{}: {t:?}", self.name);
        }
        assert_eq!(gives, given, "{}: given, claimed", self.name);
        let ran = std::fs::read_to_string(&self.checks).unwrap_or_default();
        assert_eq!(
            ran.lines().count(),
            checks + self.lost,
            "{}: checks run",
            self.name
        );
    }
}

/// The machine whose own board the rows `own-…` are on; all their agents run there.
const OWN: &str = "alpha";
/// The rows on that board with Review on.
const OWN_WITH_REVIEW: &[&str] = &["own-plain", "own-fails-review", "own-back-review"];

const AGENTS: &[(&str, &str, TeamRole)] = &[
    ("lead", "beta", TeamRole::Leader),
    ("dev", "alpha", TeamRole::Developer),
    ("rev", "beta", TeamRole::Reviewer),
];

/// Row 1: two cards one after the other, all the way, the reviewer on the other machine.
fn the_plain_way(world: &World) -> Row<'_> {
    the_plain_way_on(world, "plain")
}

fn the_plain_way_on<'a>(world: &'a World, name: &'static str) -> Row<'a> {
    let mut row = Row::new(world, name, AGENTS);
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
        let done = || row.task(card).done && row.task(&review).done;
        row.hub_knows(done);
        assert!(done());
    }
    row.leader_hears(&[ALL_THE_WAY; 2]);
    row.closing_look();
    row
}

/// Row 2: the reviewer gives the work back with a reason; the developer gets that reason, works on, and a new review passes.
fn the_reviewer_gives_it_back(world: &World) -> Row<'_> {
    the_reviewer_gives_it_back_on(world, "back")
}

fn the_reviewer_gives_it_back_on<'a>(world: &'a World, name: &'static str) -> Row<'a> {
    let mut row = Row::new(world, name, AGENTS);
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
    // Both are done before the leader is told, on the board that says so: a machine's own is ahead of the hub.
    let done = || row.task(&card).done && row.task(&second).done;
    row.hub_knows(done);
    assert!(done());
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

/// Row 3 on a board with Review (ADR-0169 Amendment F): the failed check takes the report back, and the person is asked once, about the
/// next one.
fn the_check_fails_with_review_on<'a>(world: &'a World, name: &'static str) -> Row<'a> {
    let mut row = Row::new(world, name, AGENTS);
    row.review(true);
    row.checks_end(&[1, 0]);
    row.enable(PLAIN);
    let card = row.add("One");
    row.typed("dev", &card, 1);
    row.hand("dev").report(&card);
    let again = row.typed("dev", &card, 2);
    assert!(again.contains("The tests failed."), "{again}");
    assert!(again.contains("check 1"), "{again}");
    row.hand("dev").report(&card);
    let review = row.asked(&card, 1);
    row.hand("rev").report(&review);
    row.accepted_at_the_end(&card);
    row.closing_look();
    row
}

/// Row 2 on a board with Review (Amendment F): the reviewer's reason goes back with the report it was asked about.
fn the_reviewer_gives_it_back_with_review_on<'a>(world: &'a World, name: &'static str) -> Row<'a> {
    let mut row = Row::new(world, name, AGENTS);
    row.review(true);
    row.enable(PLAIN);
    let card = row.add("One");
    let first = row.work_and_ask(&card, 1);
    let reason = "the second line of a.txt is missing";
    row.hand("rev").call(
        "task_release",
        serde_json::json!({"task_id": first, "reason": reason}),
    );
    let again = row.typed("dev", &card, 2);
    assert!(again.contains(reason), "{again}");
    row.hand("dev").report(&card);
    let second = row.asked(&card, 2);
    assert_ne!(first, second);
    row.hand("rev").report(&second);
    row.accepted_at_the_end(&card);
    row.closing_look();
    row
}

/// Row 10: the only agent that may review did the work itself: the run waits for the owner, and the leader hears it once.
fn nobody_else_may_review(world: &World) -> Row<'_> {
    nobody_else_may_review_on(world, "author")
}

fn nobody_else_may_review_on<'a>(world: &'a World, name: &'static str) -> Row<'a> {
    let mut row = Row::new(world, name, AGENTS);
    row.enable_with(&without_review(), TeamRole::Developer, None);
    let card = row.add("One");
    row.typed("dev", &card, 1);
    row.hand("dev").report(&card);
    row.pauses_once(&card, REFUSED);
    row.closing_look();
    row
}

/// Row 10: of two developers one is in a turn: the work goes to the free one. Only the other may review it then: the review waits behind
/// its turn, never goes to who did the work, and nobody is told anything until it is over.
fn the_other_reviewer_is_busy(world: &World) -> Row<'_> {
    let mut agents = AGENTS.to_vec();
    agents[2] = ("dev2", "alpha chat", TeamRole::Developer);
    let mut row = Row::new(world, "busy", &agents);
    row.keep_busy("dev2");
    wait("the hub told of the turn", || {
        row.live(row.key("dev2"))
            .is_some_and(|a| a.state() == v1::AgentState::Working)
    });
    row.enable_with(&without_review(), TeamRole::Developer, None);
    let card = row.add("One");
    row.typed("dev", &card, 1);
    row.hand("dev").report(&card);
    wait("the check through", || row.step(&card, "tests · passed"));
    let review = row.review_of(&card);
    // Some passes of the flow: time enough for a review that goes to the wrong one, and for a pause.
    std::thread::sleep(std::time::Duration::from_secs(3));
    for name in ["dev", "dev2"] {
        assert!(row.hands[name].prompts(&review).is_empty(), "{name}");
    }
    assert!(row.hand("lead").flow_notices().is_empty());
    row.turn_over("dev2");
    let asked = row.typed("dev2", &review, 1);
    assert!(asked.contains(&format!("review of task {card}")), "{asked}");
    row.hand("dev2").report(&review);
    row.leader_hears(&[ALL_THE_WAY]);
    row.closing_look();
    row
}

/// Row 11: the person accepts the work while its review is still out: their word counts, the flow asks for no other and goes on to what
/// follows it. The review reported after that moves nothing.
fn the_person_accepts_early(world: &World) -> Row<'_> {
    let mut row = Row::new(world, "accepts", AGENTS);
    row.review(true);
    row.enable(PLAIN);
    let card = row.add("One");
    let review = row.work_and_ask(&card, 1);
    row.decide(&card, v1::TaskReviewDecision::Accept);
    row.leader_hears(&[ALL_THE_WAY]);
    assert!(row.task(&card).done);
    row.hand("rev").report(&review);
    std::thread::sleep(std::time::Duration::from_secs(3));
    row.leader_hears(&[ALL_THE_WAY]);
    row.closing_look();
    row
}

/// Row 11: the person returns the work while its review is still out: the card is in the Backlog and the flow leaves it there. Put in To
/// do, the flow gives it anew at once and does not wait for that review, which reported later stands for nothing: the new work gets a
/// review of its own.
fn the_person_returns_early(world: &World) -> Row<'_> {
    let mut row = Row::new(world, "returns", AGENTS);
    row.review(true);
    row.enable(PLAIN);
    let card = row.add("One");
    let first = row.work_and_ask(&card, 1);
    row.decide(&card, v1::TaskReviewDecision::Return);
    wait("the run ended with the return", || {
        row.task(&card)
            .flow_run
            .is_none_or(|r| r.state() == v1::TaskFlowRunState::Ended)
    });
    let returned = row.task(&card);
    assert_eq!(returned.claimed_by_agent_id, "", "nobody is given it");
    assert_eq!(returned.fields.unwrap().stage, 0, "in the Backlog");
    row.to_do(&card);
    row.typed("dev", &card, 2);
    row.hand("rev").report(&first);
    row.hand("dev").report(&card);
    wait("a review of the new work", || row.review_of(&card) != first);
    let second = row.asked(&card, 2);
    row.hand("rev").report(&second);
    wait("the person asked", || {
        row.task(&card)
            .flow_run
            .is_some_and(|r| r.step_id == "decide")
    });
    row.decide(&card, v1::TaskReviewDecision::Accept);
    row.leader_hears(&[ALL_THE_WAY]);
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
    let steps = row.steps(&gone);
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

/// Row 14 with a card in hand: the owner allowed one check an hour and it failed; the work reported again waits, the leader hears it once,
/// and allowed more, the flow checks that work and goes on. The card stays its agent's all the while.
fn the_checks_are_spent(world: &World) -> Row<'_> {
    let mut row = Row::new(world, "checks", AGENTS);
    row.checks_end(&[1, 0]);
    row.checks_an_hour = Some(1);
    let flow = without_review();
    row.enable(&flow);
    let card = row.add("One");
    row.typed("dev", &card, 1);
    row.hand("dev").report(&card);
    row.typed("dev", &card, 2);
    row.hand("dev").report(&card);
    let spent = format!(
        "[flow accept] The flow has paused at a task, because it has used up its checks for this hour. It goes on when the person who \
         started it starts it again, but only once an hour has passed since those checks; before that it pauses again: {card}"
    );
    row.leader_hears(&[&spent]);
    std::thread::sleep(std::time::Duration::from_secs(3));
    row.leader_hears(&[&spent]);
    assert_eq!(row.checks_run(), 1);
    row.checks_an_hour = None;
    row.enable(&flow);
    let review = row.asked(&card, 1);
    assert_eq!(row.checks_run(), 2);
    row.hand("rev").report(&review);
    row.leader_hears(&[&spent, ALL_THE_WAY]);
    row.closing_look();
    row
}

/// Row 13, inside the slot: the developer hands the card to the other developer, on the other machine. The run goes on with that one, but
/// its machine has no give of the card and refuses the check (t-15843; ADR-0169 Amendment A decision 4), so the flow pauses and says what
/// helps. No check runs, least of all in the first developer's folder. `out` is one of the ways out it names.
fn handed_on<'w>(
    world: &'w World,
    name: &'static str,
    review: bool,
    out: fn(&mut Row<'w>, &str),
) -> Row<'w> {
    let mut agents = AGENTS.to_vec();
    agents.push(("dev2", "beta", TeamRole::Developer));
    let mut row = Row::new(world, name, &agents);
    if review {
        row.review(true);
        row.enable(PLAIN);
    } else {
        row.enable(&without_review());
    }
    let card = row.add("One");
    row.handed_on_and_paused(&card);
    out(&mut row, &card);
    row.leader_hears(&[&handed_on_notice(&card), ALL_THE_WAY]);
    row.closing_look();
    row
}

fn handed_on_notice(card: &str) -> String {
    format!(
        "[flow accept] The flow has paused at a task, because the machine could not tell which folder a check belongs to. If the task was \
         handed on to another agent, starting the flow again does not help by itself: the person first accepts or returns the task in \
         Review and then starts the flow again, or stops the flow for this task and then moves the task to To do. Otherwise it goes on \
         when the person who started it starts it again: {card}"
    )
}

/// The way out: Stop for this task, then To do. The flow takes the card as a new one.
fn handed_on_then_todo(world: &World) -> Row<'_> {
    handed_on(world, "inside", false, |row, card| {
        row.stop_for(card);
        row.reopen(card);
        row.done_after_all(card);
    })
}

/// The way out: the person accepts the work, and starts the flow again: it goes on past the check and the review.
fn handed_on_then_accepted(world: &World) -> Row<'_> {
    handed_on(world, "inside-yes", true, |row, card| {
        row.decide(card, v1::TaskReviewDecision::Accept);
        row.enable(PLAIN);
    })
}

/// The way out: the person returns the work to To do, and starts the flow again: it gives the card anew.
fn handed_on_then_returned(world: &World) -> Row<'_> {
    handed_on(world, "inside-no", true, |row, card| {
        row.decide(card, v1::TaskReviewDecision::Return);
        row.to_do(card);
        row.enable(PLAIN);
        row.done_after_all(card);
        wait("the person asked", || {
            row.task(card)
                .flow_run
                .is_some_and(|r| r.step_id == "decide")
        });
        row.decide(card, v1::TaskReviewDecision::Accept);
    })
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

/// Row 5: the developer's session ends with the card in its hands: the flow sets the card aside and the leader hears why, once; it is not
/// given again by itself, and the next card goes to the other developer.
fn the_developer_ends(world: &World) -> Row<'_> {
    the_developer_ends_on(world, "ended")
}

fn the_developer_ends_on<'a>(world: &'a World, name: &'static str) -> Row<'a> {
    let mut agents = AGENTS.to_vec();
    agents.push(("dev2", "beta", TeamRole::Developer));
    let mut row = Row::new(world, name, &agents);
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

/// t-15835: a flow that names its developer, whose process ends and is started again while the check of its work runs: that check is
/// ended and the flow waits for the owner, who names the same agent as it runs now. The check is made again and the flow goes on.
fn the_named_agent_is_restarted(world: &World) -> Row<'_> {
    let mut row = Row::new(world, "restarted", AGENTS);
    row.enable_naming(&without_review(), "dev");
    let card = row.add("One");
    row.typed("dev", &card, 1);
    let hold = row.hold_checks();
    row.hand("dev").report(&card);
    wait("the check running", || row.checks_run() == 1);
    row.crash("dev");
    row.pauses_once(&card, REFUSED);
    row.lost = 1;
    std::fs::remove_file(hold).unwrap();
    // The owner confirms the role for the run it has now, then the flow. The restart changed the team: read it again first.
    row.specialists(v1::specialist_request::Action::Read(true));
    let dev = row.key("dev").to_string();
    row.set_role(&dev, TeamRole::Developer);
    row.enable_naming(&without_review(), "dev");
    let review = row.asked(&card, 1);
    row.hand("rev").report(&review);
    wait("the leader told of the end", || {
        row.hand("lead").flow_notices().len() > 1
    });
    assert_eq!(row.hand("lead").flow_notices()[1..], [ALL_THE_WAY]);
    row.closing_look();
    row
}

/// Two flows of one project that take cards by other labels: each has a card in hand at the same time, neither touches the other's or one
/// without a label, and the leader hears each under its own name.
fn two_flows_by_label(world: &World) -> Row<'_> {
    const DEVS: &[&str] = &["dev", "dev2"];
    let mut agents = AGENTS.to_vec();
    agents.push(("dev2", "beta", TeamRole::Developer));
    let mut row = Row::new(world, "two", &agents);
    let taking = |label: &str| {
        let take = "kind = \"take\"\n";
        without_review().replace(take, &format!("{take}label = \"{label}\"\n"))
    };
    row.enable(&taking("web"));
    let second = taking("engine").replace("name = \"accept\"", "name = \"second\"");
    row.enable_beside(&second, "second");
    let left = row.add("No label");
    let web = [
        row.add_labelled("Web one", &["web"]),
        row.add_labelled("Web two", &["web"]),
    ];
    let engine = [
        row.add_labelled("Engine one", &["engine"]),
        row.add_labelled("Engine two", &["engine"]),
    ];
    for i in 0..2 {
        // Both flows have their card out, and only these.
        let who = [&web[i], &engine[i]].map(|card| row.given_to(card, DEVS));
        for next in web[i + 1..].iter().chain(&engine[i + 1..]).chain([&left]) {
            assert_eq!(row.task(next).claimed_by_agent_id, "");
        }
        // The one taken last goes on first: neither waits for the other.
        for (card, who) in [(&engine[i], who[1]), (&web[i], who[0])] {
            row.hand(who).report(card);
            let review = row.asked(card, 1);
            row.hand("rev").report(&review);
        }
    }
    wait("the leader told of each card", || {
        row.hand("lead").flow_notices().len() == 4
    });
    let mut told = row.hand("lead").flow_notices();
    told.sort();
    let second = "[flow second] A card went all the way.";
    assert_eq!(told, [ALL_THE_WAY, ALL_THE_WAY, second, second]);
    assert_eq!(row.task(&left).claimed_by_agent_id, "");
    row.closing_look();
    row
}

/// The long row: five cards in one project, one after the other: one plain, one its review gives back, one that fails its check, one
/// handed on to the other developer and stopped for (t-15843), one archived while its review is out.
fn five_cards(world: &World) -> Row<'_> {
    const DEVS: &[&str] = &["dev", "dev2"];
    let mut agents = AGENTS.to_vec();
    agents.push(("dev2", "beta", TeamRole::Developer));
    let mut row = Row::new(world, "five", &agents);
    row.checks_end(&[0, 0, 0, 1, 0, 0]);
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

    row.handed_on_and_paused(&cards[3]);
    row.stop_for(&cards[3]);

    let who = row.given_to(&cards[4], DEVS);
    row.hand(who).report(&cards[4]);
    let review = row.asked(&cards[4], 1);
    row.archive(&cards[4]);
    wait("the run of the archived card ended", || {
        row.task_is_out_of_the_flow(&cards[4])
    });
    row.hand("rev").report(&review);
    row.leader_hears(&[
        ALL_THE_WAY,
        ALL_THE_WAY,
        ALL_THE_WAY,
        &handed_on_notice(&cards[3]),
    ]);
    row.closing_look();
    row
}

/// Row 9: the developer's machine is being paused when its check is due: the run waits and is not paused, the leader hears nothing, and
/// once the pause is called off the check runs, once.
fn the_checks_machine_is_paused(world: &World) -> Row<'_> {
    let mut row = Row::new(world, "paused", AGENTS);
    row.enable(&without_review());
    let card = row.add("One");
    row.typed("dev", &card, 1);
    let node = &world.alpha.get().again.cfg.socket.clone();
    let tell = |c: Cmd| {
        let answer = agora_node::control::Client::connect(node).unwrap().call(c);
        answer.unwrap().unwrap()
    };
    tell(Cmd::AgentsPause(v1::AgentsPause {
        pause_id: "p-1".into(),
        project_id: row.project.into(),
        message: "Finish and wait.".into(),
        off_message: "Go on.".into(),
        wait_ms: 60 * 60 * 1000,
        ..Default::default()
    }));
    row.hand("dev").report(&card);
    let at = |row: &Row| {
        row.task(&card)
            .flow_run
            .map(|r| (r.step_id.clone(), r.state()))
    };
    let due = Some(("tests".to_string(), v1::TaskFlowRunState::Waiting));
    wait("the check due", || at(&row) == due);
    // The machine's "not now" says nothing anybody could wait for: time enough for a check that should not run.
    std::thread::sleep(std::time::Duration::from_secs(3));
    assert_eq!((row.checks_run(), at(&row)), (0, due));
    assert!(row.hand("lead").flow_notices().is_empty());
    tell(Cmd::AgentsPauseChange(v1::AgentsPauseChange {
        pause_id: "p-1".into(),
        change: v1::AgentsPauseChangeKind::Cancel as i32,
        ..Default::default()
    }));
    let review = row.asked(&card, 1);
    assert_eq!(row.checks_run(), 1);
    row.hand("rev").report(&review);
    row.leader_hears(&[ALL_THE_WAY]);
    row.closing_look();
    row
}

/// Row 8: the hub goes away while the developer works, and again while a check runs. The work reported meanwhile is taken when the hub is
/// back. The check's answer is lost: the run waits for the owner, the leader hears it once, and enabled again the flow checks once more.
fn the_hub_is_away(world: &World) -> Row<'_> {
    let mut row = Row::new(world, "hub", AGENTS);
    let flow = without_review();
    row.enable(&flow);
    let card = row.add("One");
    row.typed("dev", &card, 1);
    world.hub_away(|| {
        let dev = row.hands.get_mut("dev").unwrap();
        let done = serde_json::json!({"task_id": card, "summary": "done"});
        let answer = dev.tools.call("task_complete", done);
        assert_eq!(answer["isError"], true, "no board to report to: {answer}");
    });
    let hold = row.hold_checks();
    row.hand("dev").report_when_it_can(&card);
    wait("the check running", || row.checks_run() == 1);
    world.hub_away(|| std::fs::remove_file(&hold).unwrap());
    row.lost = 1;
    row.pauses_once(&card, "the result of a check was lost");
    row.enable(&flow);
    let review = row.asked(&card, 1);
    row.hand("rev").report(&review);
    wait("the leader told", || {
        row.hand("lead").flow_notices().len() == 2
    });
    assert_eq!(row.hand("lead").flow_notices()[1], ALL_THE_WAY);
    row.closing_look();
    row
}

/// The owner starts the flow again while its check runs and nothing is paused: the check goes on, its answer counts, and none is run
/// twice.
fn confirmed_with_a_check_out(world: &World) -> Row<'_> {
    let mut row = Row::new(world, "check-again", AGENTS);
    let flow = without_review();
    row.enable(&flow);
    let card = row.add("One");
    row.typed("dev", &card, 1);
    let hold = row.hold_checks();
    row.hand("dev").report(&card);
    wait("the check running", || row.checks_run() == 1);
    row.enable(&flow);
    // Long enough for a check that was ended to be said lost, or sent again.
    std::thread::sleep(std::time::Duration::from_secs(3));
    assert_eq!(row.checks_run(), 1);
    std::fs::remove_file(&hold).unwrap();
    let review = row.asked(&card, 1);
    row.hand("rev").report(&review);
    row.leader_hears(&[ALL_THE_WAY]);
    row.closing_look();
    row
}

/// How a flow lets go of a give that waits in a structured agent's queue.
#[derive(Clone, Copy, PartialEq)]
enum LetGo {
    Stop,
    PolicyOff,
    Expiry,
    /// Its machine stops and starts again (row 6).
    Restart,
    /// Not at all: the hub ends and starts again (row 7).
    HubRestart,
    /// Not at all: the owner confirms the flow in force unchanged.
    Confirmed,
}

/// What the leader hears of a flow whose give its machine no longer allows.
const NOT_ALLOWED: &str = "no longer lets the flow give";

/// Row 4: the give waits behind the turn of a structured agent when the flow may give no more: the card is open again and the agent never
/// reads it. Allowed again, the flow gives it once more and that prompt arrives, once.
fn a_queued_give<'a>(world: &'a World, name: &'static str, how: LetGo) -> Row<'a> {
    let mut agents = AGENTS.to_vec();
    agents[1].1 = "alpha chat";
    let mut row = Row::new(world, name, &agents);
    row.keep_busy("dev");
    let policy = world.alpha.get().again.cfg.data_dir.clone();
    let policy = policy.join(agora_node::daemon::POLICY_FILE);
    let flow = without_review();
    if how == LetGo::Expiry {
        // A give that reaches the machine before the flow does is put off and made again after 5 s, then 10 s.
        row.holds_for_ms = 25_000;
    }
    row.enable(&flow);
    let card = row.add("One");
    // The card is claimed first; the prompt is in the queue once the machine says that it gave it.
    wait("the give in the agent's queue", || {
        dispatched_in(row.events(), &card) == 1
    });
    match how {
        LetGo::Stop => row.stop_flow(),
        LetGo::PolicyOff => std::fs::write(&policy, "flow = off\n").unwrap(),
        LetGo::Expiry => {}
        LetGo::Restart => row.restart("alpha"),
        LetGo::HubRestart => world.hub_away(|| {}),
        LetGo::Confirmed => row.enable(&flow),
    }
    if matches!(how, LetGo::Confirmed | LetGo::HubRestart) {
        // Long enough for a give the machine took back to reach the board.
        std::thread::sleep(std::time::Duration::from_secs(3));
        assert_eq!(row.task(&card).claimed_by_agent_id, row.key("dev"));
    } else {
        wait("the card open again", || {
            row.task(&card).claimed_by_agent_id.is_empty()
        });
        row.taken_back.insert(card.clone(), 1);
    }
    row.turn_over("dev");
    let goes_on = matches!(how, LetGo::Confirmed | LetGo::HubRestart);
    if !goes_on {
        std::thread::sleep(std::time::Duration::from_secs(1));
        assert!(row.hands["dev"].prompts(&card).is_empty());
    }
    if how == LetGo::Restart {
        // The machine's word alone: the flow goes on, and the card it could not give waits for a person, who gives it back to the flow.
        // After a restart the flow could give it once more by itself (ADR-0169 Amendment I, Proposed); today it does not.
        wait("the leader told", || {
            row.hand("lead").flow_notices() == [format!("{BLOCKED}{card}")]
        });
        row.command(to_do(row.project, card.clone()));
    } else if how == LetGo::PolicyOff {
        // t-16033: nobody said no to the card, so it is not parked: the run waits at its give for the owner, and goes on from there.
        wait("the leader told", || {
            let told = row.hand("lead").flow_notices();
            told.len() == 1 && told[0].contains(NOT_ALLOWED) && told[0].ends_with(&card)
        });
        std::fs::write(&policy, "flow = give_and_check\n").unwrap();
        std::thread::sleep(std::time::Duration::from_secs(1));
        row.enable(&flow);
    } else if !goes_on {
        if how == LetGo::Expiry {
            row.hears_of_the_end();
        }
        row.holds_for_ms = 60 * 60 * 1000;
        row.enable(&flow);
    }
    let told = row.hand("lead").flow_notices().len();
    row.typed("dev", &card, 1);
    row.hand("dev").report(&card);
    let review = row.asked(&card, 1);
    row.hand("rev").report(&review);
    wait("the leader told", || {
        row.hand("lead").flow_notices().len() > told
    });
    assert_eq!(row.hand("lead").flow_notices()[told..], [ALL_THE_WAY]);
    row.closing_look();
    row
}

fn stopped_with_a_give_queued(world: &World) -> Row<'_> {
    a_queued_give(world, "queue-stop", LetGo::Stop)
}

fn expired_with_a_give_queued(world: &World) -> Row<'_> {
    a_queued_give(world, "queue-end", LetGo::Expiry)
}

fn confirmed_with_a_give_queued(world: &World) -> Row<'_> {
    a_queued_give(world, "queue-again", LetGo::Confirmed)
}

/// Row 6: the machine stops with a give nobody has read, and gives the card back when it starts again: the flow sets it aside and the leader
/// hears of it once; put back by a person, it is given once more.
fn restarted_with_a_give_queued(world: &World) -> Row<'_> {
    a_queued_give(world, "queue-restart", LetGo::Restart)
}

/// Row 7: the hub ends with a give nobody has read and starts again: the card stays with its agent, which reads it once.
fn the_hub_restarts_with_a_give_queued(world: &World) -> Row<'_> {
    a_queued_give(world, "queue-hub", LetGo::HubRestart)
}

fn policy_off_with_a_give_queued(world: &World) -> Row<'_> {
    a_queued_give(world, "queue-off", LetGo::PolicyOff)
}

type Body = for<'a> fn(&'a World) -> Row<'a>;
const ROWS: &[(&str, Body)] = &[
    ("plain", the_plain_way),
    ("back", the_reviewer_gives_it_back),
    ("fails", the_check_fails),
    ("fails-review", |w| {
        the_check_fails_with_review_on(w, "fails-review")
    }),
    ("back-review", |w| {
        the_reviewer_gives_it_back_with_review_on(w, "back-review")
    }),
    ("own-fails-review", |w| {
        the_check_fails_with_review_on(w, "own-fails-review")
    }),
    ("own-back-review", |w| {
        the_reviewer_gives_it_back_with_review_on(w, "own-back-review")
    }),
    ("author", nobody_else_may_review),
    ("busy", the_other_reviewer_is_busy),
    ("own-plain", |w| the_plain_way_on(w, "own-plain")),
    ("own-back", |w| the_reviewer_gives_it_back_on(w, "own-back")),
    ("own-author", |w| nobody_else_may_review_on(w, "own-author")),
    ("own-ended", |w| the_developer_ends_on(w, "own-ended")),
    ("accepts", the_person_accepts_early),
    ("returns", the_person_returns_early),
    ("archived", the_card_is_archived),
    ("budget", the_budget_is_spent),
    ("inside", handed_on_then_todo),
    ("outside", handed_on_to_somebody_else),
    ("ended", the_developer_ends),
    ("restarted", the_named_agent_is_restarted),
    ("five", five_cards),
    ("two", two_flows_by_label),
    ("paused", the_checks_machine_is_paused),
    ("queue-stop", stopped_with_a_give_queued),
    ("queue-end", expired_with_a_give_queued),
    ("queue-again", confirmed_with_a_give_queued),
    ("check-again", confirmed_with_a_check_out),
];
/// Rows that take the hub or a machine away from everybody: in a world of their own, one after the other.
const ALONE: &[(&str, Body)] = &[
    ("queue-off", policy_off_with_a_give_queued),
    ("queue-restart", restarted_with_a_give_queued),
    ("queue-hub", the_hub_restarts_with_a_give_queued),
    ("hub", the_hub_is_away),
    // These take nothing away. All leaders above are on one machine, which takes at most 30 messages of flows a minute (t-15842).
    ("checks", the_checks_are_spent),
    ("inside-yes", handed_on_then_accepted),
    ("inside-no", handed_on_then_returned),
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
    served.0.into_inner().unwrap().unwrap().end();
    drop((alpha, beta));
    drop(holders);
    assert!(red.is_empty(), "red rows: {red:?}");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_flow_stands_what_goes_away() {
    one_after_the_other("away", ALONE, &[]);
}

/// Row 14 once more, on machines without `flow.many.v1`: they are told a flow whose tasks are spent as one that was stopped, and take it
/// again when the owner allows more.
#[test]
fn spent_tasks_mean_the_same_to_an_older_machine() {
    let older = [agora_protocol::handshake::FLOW_MANY_V1];
    one_after_the_other(
        "older",
        &[
            ("budget", the_budget_is_spent),
            ("checks", the_checks_are_spent),
        ],
        &older,
    );
}

fn one_after_the_other(tag: &str, rows: &[(&'static str, Body)], left_out: &[&str]) {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp(tag);
    std::fs::create_dir_all(&home).unwrap();
    let holders = Holders(vec![home.join("alpha"), home.join("beta")]);
    let names: Vec<&'static str> = rows.iter().map(|(n, _)| *n).collect();
    let world = World::without(&home, &names, left_out);
    for (_, body) in rows {
        body(&world).closing_look();
    }
    let World {
        served,
        alpha,
        beta,
        ..
    } = world;
    served.0.into_inner().unwrap().unwrap().end();
    drop((alpha, beta));
    drop(holders);
    let _ = std::fs::remove_dir_all(&home);
}
