//! ADR-0210: agents stopped by a pause wait through a restart of the node, and "Resume all" brings them back in groups, each in its own
//! conversation. Agents are `agora-fake-agent`, never a real one.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig, AUTO_RESUME_GAP, AUTO_RESUME_MAX};
use agora_node::pause::{Gone, Pause, Phase, Row};
use agora_node::pause_run::{Ask, PauseRun, Person};
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::event::Body;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
use serde_json::{json, Value};

struct Env {
    root: PathBuf,
    node: Option<Node>,
}

impl Env {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("pause-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("manifests")).unwrap();
        // Each start leaves one file, named after how it was started.
        let argv = |how: &str, tail: &[&str]| {
            let file = root.join(format!("{how}-{{pid}}.json"));
            let mut v = vec![
                fake_agent_bin::path(),
                "--probe-directory".into(),
                file.to_string_lossy().into_owned(),
            ];
            v.extend(tail.iter().map(|s| s.to_string()));
            serde_json::to_string(&v).unwrap()
        };
        let manifest = |kind: &str, rest: String| {
            let launch = argv("start", &[]);
            std::fs::write(
                root.join(format!("manifests/{kind}.toml")),
                format!("kind = \"{kind}\"\ndisplay_name = \"{kind}\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = {launch}\n{rest}"),
            )
            .unwrap();
        };
        manifest(
            "probe",
            format!(
                "[resume]\nargv = {}\ncontinue_argv = {}\ncontinue = \"Carry on.\"\n[session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n",
                argv("resumed", &["--resume", "{session_id}"]),
                argv("carried", &["--resume", "{session_id}", "{continue}"]),
            ),
        );
        // The node learns no conversation of it.
        manifest("plain", String::new());
        // The test speaks for this one on its mesh, through a relay of the agent's own.
        let relay = argv("relay", &["--relay"]);
        let again = argv("relay", &["--relay", "--resume", "{session_id}"]);
        std::fs::write(
            root.join("manifests/relay.toml"),
            format!("kind = \"relay\"\ndisplay_name = \"relay\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = {relay}\n[mcp]\nmethod = \"cli_flag\"\npath = \".mcp.json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\n[resume]\nargv = {again}\n[session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n"),
        )
        .unwrap();
        // Chat kinds: the fake adapter stands where the ACP bridge does. The second one cannot load a conversation.
        for (kind, more) in [("chat", None), ("chat-new", Some("--no-load"))] {
            let mut command = vec![fake_agent_bin::path(), "--adapter".into(), "--turns".into()];
            command.extend(more.map(String::from));
            std::fs::write(
                root.join(format!("manifests/{kind}.toml")),
                format!("kind = \"{kind}\"\ndisplay_name = \"{kind}\"\nversion = \"1\"\nmin_engine = 53\n[adapter]\ncommand = {}\n[structured]\nacp = {{ argv = [\"none\"] }}\n[resume]\ncontinue = \"Carry on.\"\n", serde_json::to_string(&command).unwrap()),
            )
            .unwrap();
        }
        let mut e = Self { root, node: None };
        e.restart();
        e
    }

    fn restart(&mut self) {
        self.node = None;
        self.node = Some(
            Node::start(&NodeConfig {
                resume_all: true,
                node_id: "node-pause".into(),
                socket: self.root.join("n.sock"),
                data_dir: self.root.join("data"),
                worktree_root: self.root.join("worktrees"),
                manifests_dir: fake_agent_bin::guarded_manifests(self.root.join("manifests")),
                projects: vec![],
                limits: NodeLimits::default(),
            })
            .unwrap(),
        );
    }

    fn node(&self) -> &Node {
        self.node.as_ref().unwrap()
    }

    fn launch(&self, kind: &str, folder: &str) -> String {
        let folder = self.root.join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut c = Client::connect(self.node().socket().unwrap()).unwrap();
        let path = folder.to_string_lossy().into_owned();
        let look = Cmd::DirectoryInspect(v1::DirectoryInspect {
            path,
            ..Default::default()
        });
        let Some(Ok_::DirectoryInfo(info)) = c.call(look).unwrap().unwrap().result else {
            panic!("no folder");
        };
        let launch = Cmd::AgentLaunch(v1::AgentLaunch {
            path: info.path,
            project_id: info.project_id,
            kind: kind.into(),
            ..Default::default()
        });
        match c.call(launch).unwrap().unwrap().result {
            Some(Ok_::AgentLaunch(r)) => r.agent_id,
            other => panic!("{other:?}"),
        }
    }

    fn pauses(&self) -> Arc<PauseRun> {
        Arc::clone(self.node().supervisor.lock().unwrap().pauses())
    }

    /// Why it did not come back.
    fn code(&self, agent: &str) -> String {
        let entry = self.node().ledger.get(agent).unwrap();
        entry.paused().unwrap().code.clone()
    }

    /// Starts a chat agent and leaves it in the middle of a turn, or with none begun.
    fn chat_agent(&self, kind: &str, folder: &str, works: bool) -> String {
        let id = self.launch(kind, folder);
        wait("its conversation", || {
            let entry = self.node().ledger.get(&id);
            entry.is_some_and(|e| !e.session_id.is_empty() && e.last_state == "idle")
        });
        if works {
            let prompt = Cmd::AgentPrompt(v1::AgentPrompt {
                agent_id: id.clone(),
                text: "hold:busy".into(),
                ..Default::default()
            });
            let mut c = Client::connect(self.node().socket().unwrap()).unwrap();
            c.call(prompt).unwrap().unwrap();
            wait("its work", || {
                self.node().ledger.get(&id).unwrap().last_state == "working"
            });
        }
        id
    }

    /// How often Agora told `agent` to carry on, as its conversation shows it, and how often the agent heard it as Agora's words.
    fn told(&self, agent: &str) -> (usize, usize) {
        let said = format!("{:?}", self.node().chat.snapshot(&AgentId::new(agent)));
        assert!(!said.contains("INPUT_SOURCE_USER"), "{said}");
        let notes = said.matches("agent.told_to_carry_on").count();
        let heard = said.matches("source:INPUT_SOURCE_MESH").count();
        assert_eq!(said.matches("Carry on.").count(), heard, "its answer only");
        (notes, heard)
    }

    /// What `agent` is answered when it calls a tool of its mesh.
    fn tool(&self, agent: &str, name: &str, args: Value) -> Value {
        let own = self.node().mesh.socket_path(&AgentId::new(agent));
        let base = own.parent().unwrap().parent().unwrap();
        // A relay opens once its agent has started.
        let path = base.join("r").join(own.file_name().unwrap());
        wait("its mesh", || agora_platform::local_connect(&path).is_ok());
        let mut w = agora_platform::local_connect(&path).unwrap();
        let r = w.try_clone().unwrap();
        r.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut r = BufReader::new(r);
        let mut call = |method: &str, params: Value| -> Value {
            let ask = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
            writeln!(w, "{ask}").unwrap();
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            serde_json::from_str(&line).unwrap()
        };
        call("initialize", json!({"protocolVersion": "2025-06-18"}));
        let answer = call("tools/call", json!({"name": name, "arguments": args}));
        let result = &answer["result"];
        assert_ne!(result["isError"], true, "{result}");
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    fn events(&self) -> Vec<Body> {
        let all = self.node().events.events_after(0);
        all.into_iter().filter_map(|e| e.body).collect()
    }

    fn runs(&self, agent: &str) -> bool {
        let sup = self.node().supervisor.lock().unwrap();
        let list = sup.list();
        list.iter().any(|v| v.id.as_str() == agent && v.running)
    }

    fn files(&self, how: &str) -> usize {
        let all = std::fs::read_dir(&self.root).unwrap();
        all.filter(|f| {
            let name = f.as_ref().unwrap().file_name();
            name.to_string_lossy().starts_with(how) && name.to_string_lossy().ends_with(".json")
        })
        .count()
    }

    /// The machine is restarted, as far as the node can tell: its agents were stopped on another start of it than this one.
    fn restart_machine(&mut self) {
        self.node = None;
        let file = self.root.join("data/sessions/ledger.json");
        let boot = serde_json::to_string(&agora_platform::boot_id().unwrap()).unwrap();
        let earlier = match boot.split_once(':').unwrap().0 {
            "\"windows" => "\"windows:0\"".to_string(),
            system => format!("{system}:00000000-0000-4000-8000-000000000001\""),
        };
        let is = std::fs::read_to_string(&file).unwrap();
        let was = is.replace(
            &format!("\"pause_boot\":{boot}"),
            &format!("\"pause_boot\":{earlier}"),
        );
        assert_ne!(is, was);
        std::fs::write(&file, was).unwrap();
        self.restart();
    }

    /// Pauses every agent at once, to wait for a person.
    fn pause(&self) {
        self.pause_to(false);
    }

    fn pause_to(&self, go_on: bool) {
        let run = self.pauses();
        let ask = Ask {
            id: "p1".into(),
            scope: None,
            by: Person {
                id: "person:person-1".into(),
                name: "Owner".into(),
            },
            text: "SAVE YOUR WORK".into(),
            off_text: "GO ON".into(),
            go_on,
            wait: Duration::from_secs(600),
        };
        run.open(ask, Instant::now()).unwrap();
        assert_eq!(
            run.ask_resume("p1", None),
            Err(Gone),
            "nobody is stopped yet"
        );
        wait("the agents seen", || !run.rows("p1").is_empty());
        run.change("p1", Pause::stop_now).unwrap();
        wait("the stop", || run.phase("p1") == Some(Phase::Paused));
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        self.node = None;
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn wait(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn supported() -> bool {
    agora_platform::PTY_SUPPORTED && agora_platform::LOCAL_SOCKETS_SUPPORTED
}

#[test]
fn paused_agents_wait_through_a_restart_and_come_back_in_groups_when_a_person_says_so() {
    if !supported() {
        return;
    }
    let mut env = Env::new("groups");
    let moved = env.launch("probe", "moved");
    let all: Vec<String> = (0..=AUTO_RESUME_MAX)
        .map(|_| env.launch("probe", "work"))
        .collect();
    let plain = env.launch("plain", "work");
    // The first is the parent of the second.
    let (parent, helper) = (AgentId::new(&all[0]), AgentId::new(&all[1]));
    let sup = Arc::clone(&env.node().supervisor);
    sup.lock().unwrap().set_parent(&helper, &parent);
    drop(sup);
    env.pause();
    let exits = env.events().into_iter().filter_map(|b| match b {
        Body::AgentExited(x) => Some(x.agent_id),
        _ => None,
    });
    let exits: Vec<String> = exits
        .filter(|a| [helper.as_str(), parent.as_str()].contains(&a.as_str()))
        .collect();
    assert_eq!(exits, [helper.as_str(), parent.as_str()], "helpers first");

    // `--resume auto` brings back every interrupted agent; these are not.
    env.restart();
    let run = env.pauses();
    assert_eq!(run.phase("p1"), Some(Phase::Paused));
    let everybody = all.len() + 2;
    assert_eq!(run.rows("p1").len(), everybody);
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!((env.files("resumed"), env.files("carried")), (0, 0));

    let (there, away) = (env.root.join("moved"), env.root.join("away"));
    std::fs::rename(&there, &away).unwrap();
    assert_eq!(run.ask_resume("p1", None), Ok(true));
    assert_eq!(run.ask_resume("p1", None), Ok(false), "one at a time");
    let (last, group) = all.split_last().unwrap();
    wait("the first group", || group.iter().all(|a| env.runs(a)));
    std::thread::sleep(AUTO_RESUME_GAP / 2);
    assert!(!env.runs(last), "not all at once");
    wait("the last one", || env.runs(last));
    assert_eq!(
        env.code(&moved),
        "agent.folder_changed",
        "it stays paused and says why"
    );
    // Only these two are left; the one without a conversation was not tried.
    let row = |a: &String| (a.clone(), Row::Paused);
    let left = vec![row(&moved), row(&plain)];
    wait("the others said to be back", || {
        let rows = run.rows("p1").into_iter();
        rows.filter(|r| r.1 != Row::Resumed).eq(left.clone())
    });
    assert_eq!(env.code(&plain), "");

    // Asked again, only those still paused are tried.
    std::fs::rename(&away, &there).unwrap();
    wait("the end of the first try", || {
        run.ask_resume("p1", None) == Ok(true)
    });
    wait("the moved one", || env.runs(&moved));
    // Nobody told the node what these agents did, so each was in the middle of something for it, and carries on.
    wait("their starts", || env.files("carried") == all.len() + 1);
    assert_eq!(env.files("resumed"), 0);
}

/// The whole way of a person's commands, and what the hub hears of it, in the order it happens.
#[test]
fn a_person_pauses_and_resumes_one_project_by_commands_and_the_hub_hears_each_step() {
    use v1::{AgentsPausePhase as At, AgentsPauseRowState as Is};
    if !supported() {
        return;
    }
    let env = Env::new("commands");
    let mine = env.launch("probe", "mine");
    let other = env.launch("probe", "other");
    let project = {
        let sup = env.node().supervisor.lock().unwrap();
        let list = sup.list();
        list.iter()
            .find(|v| v.id.as_str() == mine)
            .unwrap()
            .project
            .clone()
    };
    let call = |cmd: Cmd| {
        let mut c = Client::connect(env.node().socket().unwrap()).unwrap();
        c.call(cmd).unwrap().map(|ok| ok.result.unwrap())
    };
    let said = |cmd: Cmd| match call(cmd) {
        Ok(Ok_::AgentsPause(p)) => p,
        other => panic!("{other:?}"),
    };
    let Ok(Ok_::AgentsPausePreview(look)) = call(Cmd::AgentsPausePreview(v1::AgentsPausePreview {
        project_id: project.clone(),
    })) else {
        panic!("no preview");
    };
    assert_eq!(look.rows.len(), 1);
    let row = &look.rows[0];
    assert_eq!(
        (row.agent_id.as_str(), row.can_continue),
        (mine.as_str(), true)
    );
    assert!(!row.terminal && !look.starts_by_itself);

    let opened = said(Cmd::AgentsPause(v1::AgentsPause {
        pause_id: "p-1".into(),
        project_id: project.clone(),
        message: "Save your work.".into(),
        off_message: "Go on.".into(),
        wait_ms: 600_000,
        after_restart: v1::AgentsPauseAfterRestart::Wait as i32,
        ..Default::default()
    }));
    assert_eq!(
        (opened.phase(), &opened.project_id),
        (At::Waiting, &project)
    );
    let run = env.pauses();
    wait("the agent seen", || !run.rows("p-1").is_empty());
    said(Cmd::AgentsPauseChange(v1::AgentsPauseChange {
        pause_id: "p-1".into(),
        change: v1::AgentsPauseChangeKind::StopNow as i32,
        wait_ms: 0,
    }));
    wait("the stop", || run.phase("p-1") == Some(Phase::Paused));
    // The node says each step at its next look: a resume before that look, or a look at the events, would miss it.
    let told = |at: At| {
        let all = env.events();
        all.iter()
            .any(|b| matches!(b, Body::AgentsPauseChanged(p) if p.phase() == at))
    };
    wait("the stop told", || told(At::Paused));
    assert!(!env.runs(&mine) && env.runs(&other));

    let resumed = said(Cmd::AgentsResume(v1::AgentsResume {
        project_id: project.clone(),
        ..Default::default()
    }));
    assert_eq!(
        (resumed.pause_id.as_str(), resumed.phase()),
        ("p-1", At::Paused)
    );
    wait("its return", || env.runs(&mine));
    wait("the end of the pause", || !run.any() && told(At::Done));

    let mut steps: Vec<(At, Vec<Is>)> = Vec::new();
    let mut exits = Vec::new();
    for body in env.events() {
        match body {
            Body::AgentsPauseChanged(p) => {
                assert_eq!((p.pause_id.as_str(), &p.project_id), ("p-1", &project));
                assert!(p.rows.iter().all(|r| r.agent_id == mine));
                steps.push((p.phase(), p.rows.iter().map(|r| r.state()).collect()));
            }
            Body::AgentExited(e) => exits.push((e.agent_id, e.paused, e.pause_id)),
            _ => {}
        }
    }
    assert_eq!(exits, [(mine, true, "p-1".to_string())]);
    let phases: Vec<At> = steps.iter().map(|s| s.0).collect();
    let mut once = phases.clone();
    once.dedup();
    // The stop is short: the node may look only before and after it.
    once.retain(|p| *p != At::Stopping);
    assert_eq!(once, [At::Waiting, At::Paused, At::Done], "{steps:?}");
    assert!(steps.contains(&(At::Paused, vec![Is::Paused])));
    assert_eq!(steps.last().unwrap().1, [Is::Resumed]);
}

/// A helper in another project is paused with the project of the agent that started it, and comes back with it. What a project's command
/// answers names no agent of another project.
#[test]
fn a_helper_in_another_project_is_paused_and_resumed_with_its_parent() {
    if !supported() {
        return;
    }
    let mut env = Env::new("family");
    let parent = env.launch("probe", "mine");
    let helper = env.launch("probe", "other");
    let alone = env.launch("probe", "other");
    let project = env.node().ledger.get(&parent).unwrap().project_id;
    let sup = Arc::clone(&env.node().supervisor);
    let (a, b) = (AgentId::new(&helper), AgentId::new(&parent));
    sup.lock().unwrap().set_parent(&a, &b);
    drop(sup);
    let call = |env: &Env, cmd: Cmd| {
        let mut c = Client::connect(env.node().socket().unwrap()).unwrap();
        c.call(cmd).unwrap().map(|ok| ok.result.unwrap())
    };
    let ask = |id: &str, project: &str| {
        Cmd::AgentsPause(v1::AgentsPause {
            pause_id: id.into(),
            project_id: project.into(),
            message: "Save your work.".into(),
            off_message: "Go on.".into(),
            wait_ms: 600_000,
            after_restart: v1::AgentsPauseAfterRestart::Wait as i32,
            ..Default::default()
        })
    };
    let stop = |env: &Env, id: &str| {
        let run = env.pauses();
        wait("the agents seen", || !run.rows(id).is_empty());
        run.change(id, Pause::stop_now).unwrap();
        wait("the stop", || run.phase(id) == Some(Phase::Paused));
    };
    let resume = || {
        Cmd::AgentsResume(v1::AgentsResume {
            project_id: project.clone(),
            ..Default::default()
        })
    };
    let named = |ok: Ok_| match ok {
        Ok_::AgentsPause(p) => p.rows.into_iter().map(|r| r.agent_id).collect(),
        other => panic!("{other:?}"),
    };
    let family = vec![parent.clone(), helper.clone()];
    let back = |env: &Env| {
        let rows: Vec<String> = named(call(env, resume()).unwrap());
        assert_eq!(rows, family);
        wait("both back", || env.runs(&parent) && env.runs(&helper));
    };

    call(&env, ask("p-1", &project)).unwrap();
    // Its id with another scope is not the same request, and says nothing of it.
    let other = env.node().ledger.get(&alone).unwrap().project_id;
    for scope in ["", other.as_str()] {
        let refused = call(&env, ask("p-1", scope)).unwrap_err();
        assert_eq!(refused.code.as_str(), "agent.pause_open");
    }
    call(&env, ask("p-1", &project)).unwrap();
    stop(&env, "p-1");
    assert!(!env.runs(&parent) && !env.runs(&helper) && env.runs(&alone));

    // The ledger names the parent of a helper an agent started.
    env.node = None;
    let file = env.root.join("data/sessions/ledger.json");
    let text = std::fs::read_to_string(&file).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    for e in v["entries"].as_array_mut().unwrap() {
        if e["agent_id"] == helper.as_str() {
            e["parent_agent_id"] = parent.as_str().into();
        }
    }
    std::fs::write(&file, v.to_string()).unwrap();
    env.restart();
    back(&env);
    wait("the end of the pause", || !env.pauses().any());
    wait("the other one", || env.runs(&alone));

    call(&env, ask("p-2", "")).unwrap();
    stop(&env, "p-2");
    assert!(!env.runs(&alone));
    back(&env);
    assert!(!env.runs(&alone), "it is of the other project");
    assert_eq!(env.pauses().phase("p-2"), Some(Phase::Paused));
}

/// ADR-0210 sections 5 and 6: the person said in advance that the agents go on. They do once the machine was surely restarted, once, and
/// not for a restart of the node alone.
#[test]
fn agents_go_on_by_themselves_only_after_a_restart_of_the_machine() {
    if !supported() {
        return;
    }
    let mut env = Env::new("go-on");
    let id = env.launch("probe", "work");
    let plain = env.launch("plain", "work");
    env.pause_to(true);
    let waits = |env: &Env| {
        std::thread::sleep(Duration::from_secs(3));
        assert!(!env.runs(&id) && env.pauses().phase("p1") == Some(Phase::Paused));
        assert_eq!((env.files("resumed"), env.files("carried")), (0, 0));
    };
    env.restart();
    waits(&env);

    env.restart_machine();
    wait("its return", || env.runs(&id));
    wait("its carry on", || env.files("carried") == 1);
    let plain = env.node().ledger.get(&plain).unwrap();
    let left = plain.paused().unwrap();
    assert!(left.code.is_empty(), "without a conversation: not tried");
}

/// ADR-0210 section 7: the card of a project on this machine alone stays the paused agent's over a restart of the machine and is its own when
/// it goes on. Paused again and then stopped by a person, it gives the card back.
#[test]
fn a_paused_agents_card_is_its_own_again_after_a_restart_of_the_machine() {
    if !supported() {
        return;
    }
    let mut env = Env::new("card");
    let id = env.launch("relay", "work");
    let made = env.tool(&id, "task_create", json!({"title": "parser"}));
    let task = json!({"task_id": made["task_id"]});
    env.tool(&id, "task_claim", task.clone());
    let owner = |env: &Env, asks: &str| {
        let rows = env.tool(asks, "task_list", task.clone());
        rows[0]["owner"].clone()
    };
    assert_eq!(owner(&env, &id), id.as_str());
    env.pause_to(true);
    env.restart_machine();
    wait("its return", || env.runs(&id));
    assert_eq!(owner(&env, &id), id.as_str());

    wait("the end of the pause", || !env.pauses().any());
    env.pause();
    let other = env.launch("relay", "work");
    assert_eq!(owner(&env, &other), id.as_str());
    let stop = Cmd::AgentStop(v1::AgentStop {
        agent_id: id.clone(),
        ..Default::default()
    });
    let mut c = Client::connect(env.node().socket().unwrap()).unwrap();
    c.call(stop).unwrap().unwrap();
    assert!(owner(&env, &other).is_null());
}

/// The same card when a person stops the agent for good after the node started again, which knows it from its ledger only.
#[test]
fn a_paused_agent_stopped_after_a_restart_gives_its_card_back() {
    if !supported() {
        return;
    }
    let mut env = Env::new("card-stop");
    let id = env.launch("relay", "work");
    let made = env.tool(&id, "task_create", json!({"title": "parser"}));
    let task = json!({"task_id": made["task_id"]});
    env.tool(&id, "task_claim", task.clone());
    env.pause();
    env.restart();
    let other = env.launch("relay", "work");
    let owner = |env: &Env| env.tool(&other, "task_list", task.clone())[0]["owner"].clone();
    assert_eq!(owner(&env), id.as_str());
    let stop = Cmd::AgentStop(v1::AgentStop {
        agent_id: id.clone(),
        ..Default::default()
    });
    let mut c = Client::connect(env.node().socket().unwrap()).unwrap();
    c.call(stop).unwrap().unwrap();
    assert!(owner(&env).is_null());
}

/// One try: an agent that was refused waits for a person, also through the machine's next restart.
#[test]
fn an_agent_refused_when_going_on_by_itself_is_not_tried_again() {
    if !supported() {
        return;
    }
    let mut env = Env::new("go-on-once");
    let id = env.launch("probe", "work");
    env.pause_to(true);
    let (there, away) = (env.root.join("work"), env.root.join("away"));
    std::fs::rename(&there, &away).unwrap();
    env.restart_machine();
    wait("the refusal", || !env.code(&id).is_empty());
    assert_eq!(env.code(&id), "agent.folder_changed");
    std::fs::rename(&away, &there).unwrap();
    // The boot it was stopped on is still an earlier one.
    env.restart();
    std::thread::sleep(Duration::from_secs(3));
    assert!(!env.runs(&id));
    assert_eq!(env.pauses().ask_resume("p1", None), Ok(true));
    wait("a person's word", || env.runs(&id));
}

/// The owner's file wins over what a window asked for, also when it was written after the pause.
#[test]
fn the_policy_keeps_paused_agents_waiting_after_a_restart_of_the_machine() {
    if !supported() {
        return;
    }
    let mut env = Env::new("go-on-off");
    let id = env.launch("probe", "work");
    env.pause_to(true);
    let policy = env.root.join("data").join(agora_node::daemon::POLICY_FILE);
    std::fs::write(&policy, "resume.after_pause = off\n").unwrap();
    env.restart_machine();
    std::thread::sleep(Duration::from_secs(3));
    assert!(!env.runs(&id));
    let entry = env.node().ledger.get(&id).unwrap();
    assert!(entry.paused().unwrap().go_on, "nothing was tried");
}

/// t-17901: the owner turns going on by themselves off while the machine is bringing its agents back. The groups not begun yet wait for
/// a person, as they would have with the line there at the start.
#[test]
fn the_policy_written_while_agents_go_on_keeps_the_next_group_waiting() {
    if !supported() {
        return;
    }
    let mut env = Env::new("go-on-off-later");
    let all: Vec<String> = (0..=AUTO_RESUME_MAX)
        .map(|_| env.launch("probe", "work"))
        .collect();
    env.pause_to(true);
    env.restart_machine();
    let (last, group) = all.split_last().unwrap();
    wait("the first group", || group.iter().all(|a| env.runs(a)));
    let policy = env.root.join("data").join(agora_node::daemon::POLICY_FILE);
    std::fs::write(&policy, "resume.after_pause = off\n").unwrap();
    std::thread::sleep(AUTO_RESUME_GAP + Duration::from_secs(3));
    assert!(!env.runs(last), "the next group waits for a person");
    let entry = env.node().ledger.get(last).unwrap();
    assert!(entry.paused().unwrap().go_on, "it was not tried");
}

/// The machine was not restarted after all: the node still holds the ended runs.
#[test]
fn paused_agents_come_back_on_the_same_node_too_and_the_pause_is_over() {
    if !supported() {
        return;
    }
    let env = Env::new("same");
    let id = env.launch("probe", "work");
    env.pause();
    assert!(!env.runs(&id));
    let run = env.pauses();
    assert_eq!(run.ask_resume("p1", None), Ok(true));
    wait("its return", || env.runs(&id));
    wait("its carry on", || env.files("carried") == 1);
    wait("the end of the pause", || !run.any());
    assert_eq!(run.ask_resume("p1", None), Err(Gone));
}

/// A "carry on" that was wished for with "Resume all" is not left for a resume a person asks for later.
#[test]
fn a_refused_resume_all_leaves_no_carry_on_behind() {
    if !supported() {
        return;
    }
    let env = Env::new("wish");
    let id = env.launch("probe", "work");
    env.pause();
    let run = env.pauses();
    // The kind cannot be started: refused after the wish was noted.
    let file = env.root.join("manifests/probe.toml");
    let good = std::fs::read_to_string(&file).unwrap();
    let program = serde_json::to_string(&fake_agent_bin::path()).unwrap();
    assert!(good.contains(&program));
    std::fs::write(&file, good.replace(&program, "\"/nowhere/at-all\"")).unwrap();
    reload(&env);
    assert_eq!(run.ask_resume("p1", None), Ok(true));
    wait("the refusal", || !env.code(&id).is_empty());
    assert!(!env.runs(&id));
    std::fs::write(&file, good).unwrap();
    let resume = Cmd::AgentResume(v1::AgentResume {
        agent_id: id.clone(),
        new_session: false,
        authorization: None,
    });
    let mut c = Client::connect(env.node().socket().unwrap()).unwrap();
    c.call(resume).unwrap().unwrap();
    wait("its start", || env.files("resumed") == 1);
    assert_eq!(env.files("carried"), 0);
}

/// ADR-0060 Amendment A, item 4: a chat agent that was in a turn gets its kind's sentence as a prompt once its conversation is loaded,
/// shown as Agora's. One that was idle does not, nor one whose agent opened a new conversation, nor one a person resumes alone.
#[test]
fn a_chat_agent_that_was_in_a_turn_is_told_to_carry_on() {
    if !supported() {
        return;
    }
    let mut env = Env::new("chat");
    let busy = env.chat_agent("chat", "busy", true);
    let idle = env.chat_agent("chat", "idle", false);
    let empty = env.chat_agent("chat-new", "empty", true);
    let alone = env.chat_agent("chat", "alone", true);
    env.pause();
    env.restart();
    let mut c = Client::connect(env.node().socket().unwrap()).unwrap();
    let resume = Cmd::AgentResume(v1::AgentResume {
        agent_id: alone.clone(),
        ..Default::default()
    });
    c.call(resume).unwrap().unwrap();
    let run = env.pauses();
    assert_eq!(run.ask_resume("p1", None), Ok(true));
    wait("the end of the pause", || !run.any());
    wait("its answer", || env.told(&busy) == (1, 1));
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(env.told(&busy), (1, 1), "once");
    for id in [&idle, &empty, &alone] {
        assert!(env.runs(id));
        assert_eq!(env.told(id), (0, 0), "{id}");
    }
}

/// The same after the node alone was cut off, with nobody pausing anything: `--resume auto` brings the agent back and tells it once.
#[test]
fn a_chat_agent_cut_off_in_a_turn_is_told_to_carry_on_once() {
    if !supported() {
        return;
    }
    let mut env = Env::new("chat-cut");
    let id = env.chat_agent("chat", "work", true);
    env.restart();
    wait("its answer", || env.told(&id) == (1, 1));
    let sent = env.node().ledger.get(&id).unwrap();
    assert!(sent.continue_sent_ms > 0 && !env.node().ledger.wants_continue(&id));
}

/// A command that reads the manifests again (this one starts nothing).
fn reload(env: &Env) {
    let mut c = Client::connect(env.node().socket().unwrap()).unwrap();
    let nothing = Cmd::AgentResume(v1::AgentResume {
        agent_id: "agent-0".into(),
        ..Default::default()
    });
    assert!(c.call(nothing).unwrap().is_err());
}

/// ADR-0210 section 7: mail for a paused agent is kept, what it had not read and what comes, over a refused try and a restart of the
/// node. Its next run reads it all and never the pause's own message. Who writes hears once that it is paused; nothing brings it back.
#[test]
fn a_paused_agents_mail_waits_for_its_next_run() {
    if !supported() {
        return;
    }
    let mut env = Env::new("mail");
    let id = env.launch("relay", "work");
    let early = env.launch("relay", "work");
    let write = |env: &Env, from: &str, body: &str| {
        env.tool(from, "send_message", json!({"to": id, "body": body}));
    };
    write(&env, &early, "before");
    env.pause();

    let writer = env.launch("relay", "work");
    let told = |env: &Env| {
        let all = env.tool(&writer, "inbox", json!({})).to_string();
        all.matches("notice=unread count=1 route=none reason=paused")
            .count()
    };
    write(&env, &writer, "during");
    wait("the word that it is paused", || told(&env) == 1);
    let list = env.tool(&writer, "agents_list", json!({}));
    let rows = list.as_array().unwrap();
    let row = rows.iter().find(|r| r["agent_id"] == id.as_str());
    let row = row.unwrap_or_else(|| panic!("{list}"));
    assert_eq!(
        (&row["state"], &row["reach"], &row["reach_reason"]),
        (&json!("paused"), &json!("none"), &json!("paused"))
    );

    // Its kind cannot be started: it joined its mesh, and waits in the pause again.
    let file = env.root.join("manifests/relay.toml");
    let good = std::fs::read_to_string(&file).unwrap();
    let program = serde_json::to_string(&fake_agent_bin::path()).unwrap();
    std::fs::write(&file, good.replace(&program, "\"/nowhere/at-all\"")).unwrap();
    reload(&env);
    assert_eq!(env.pauses().ask_resume("p1", None), Ok(true));
    wait("the refusal", || !env.code(&id).is_empty());
    std::fs::write(&file, good).unwrap();
    write(&env, &writer, "after the refusal");
    assert!(!env.runs(&id), "no mail brings it back");

    env.restart();
    let late = env.launch("relay", "work");
    write(&env, &late, "after the restart");
    assert!(!env.runs(&id));
    assert_eq!(env.pauses().ask_resume("p1", None), Ok(true));
    wait("its return", || env.runs(&id));
    let mail = env.tool(&id, "inbox", json!({})).to_string();
    for body in ["before", "during", "after the refusal", "after the restart"] {
        assert_eq!(
            mail.matches(&format!("\"{body}\"")).count(),
            1,
            "{body}: {mail}"
        );
    }
    assert!(!mail.contains("SAVE YOUR WORK"), "{mail}");
}

/// A person who stops a paused agent for good takes its mail too: who wrote hears that it is gone, and nobody writes to it any more.
#[test]
fn a_paused_agent_stopped_by_a_person_takes_no_more_mail() {
    if !supported() {
        return;
    }
    for restarted in [false, true] {
        let mut env = Env::new(if restarted { "gone-again" } else { "gone" });
        let id = env.launch("relay", "work");
        env.pause();
        if restarted {
            env.restart();
        }
        let writer = env.launch("relay", "work");
        env.tool(&writer, "send_message", json!({"to": id, "body": "hello"}));
        let mut c = Client::connect(env.node().socket().unwrap()).unwrap();
        let stop = Cmd::AgentStop(v1::AgentStop {
            agent_id: id.clone(),
            ..Default::default()
        });
        c.call(stop).unwrap().unwrap();
        let list = env.tool(&writer, "agents_list", json!({}));
        let rows = list.as_array().unwrap();
        assert!(rows.iter().all(|r| r["agent_id"] != id.as_str()), "{list}");
        assert!(!env.node().mesh.is_dormant(&AgentId::new(&id)));
    }
}
