//! ADR-0107 (#1121): `agent.list` lists the agents a node found interrupted (ADR-0060) in `AgentListResult.interrupted`, each the
//! `AgentInterrupted` the node announces for it, and never in `agents`; an agent that is resumed or started again leaves that list and
//! is listed from the supervisor. Agents are `agora-fake-agent` (never a real agent); the node is dropped (its agents end with it, as
//! when a machine stops) or crashed (killed without stopping its agents, which outlive it) and started again on the same data folder.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use agora_node::{
    control::Client,
    daemon::{Node, NodeConfig},
    supervisor::NodeLimits,
};
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

fn fake() -> String {
    fake_agent_bin::path()
}

fn supported() -> bool {
    agora_platform::PTY_SUPPORTED && agora_platform::LOCAL_SOCKETS_SUPPORTED
}

struct Env {
    root: PathBuf,
    node: Option<Node>,
    /// Processes a crashed node left running, ended when the test ends whatever happened (`Node::crash` leaves them for good).
    survivors: Vec<agora_platform::ProcessIdentity>,
}

impl Env {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("interrupted-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("manifests")).unwrap();
        std::fs::create_dir_all(root.join("work")).unwrap();
        let q = |v: Vec<String>| serde_json::to_string(&v).unwrap();
        let probe = |file: &str| {
            vec![
                fake(),
                "--probe-directory".into(),
                root.join(file).to_string_lossy().into_owned(),
            ]
        };
        // A terminal agent whose session id the node chooses, and which it can resume: Resume is offered.
        let mut resume = probe("resume-{pid}.json");
        resume.extend(["--resume".to_string(), "{session_id}".to_string()]);
        std::fs::write(
            root.join("manifests/probe.toml"),
            format!(
                "kind = \"probe\"\ndisplay_name = \"probe\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = {}\n[resume]\nargv = {}\n[session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n",
                q(probe("start-{pid}.json")),
                q(resume)
            ),
        )
        .unwrap();
        // A terminal agent the node learns no session of: only Start again.
        std::fs::write(
            root.join("manifests/plain.toml"),
            format!(
                "kind = \"plain\"\ndisplay_name = \"plain\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {}\n",
                q(probe("plain-{pid}.json"))
            ),
        )
        .unwrap();
        // A kind that can resume a session (`[resume]`) whose session id the node never learns (no `[session]`): Resume is not offered
        // for it, only Start again, although its kind resumes.
        let mut nosession_resume = probe("nosession-resume-{pid}.json");
        nosession_resume.extend(["--resume".to_string(), "{session_id}".to_string()]);
        std::fs::write(
            root.join("manifests/nosession.toml"),
            format!(
                "kind = \"nosession\"\ndisplay_name = \"nosession\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = {}\n[resume]\nargv = {}\n",
                q(probe("nosession-{pid}.json")),
                q(nosession_resume)
            ),
        )
        .unwrap();
        let mut e = Self {
            root,
            node: None,
            survivors: Vec::new(),
        };
        e.start();
        e
    }

    fn start(&mut self) {
        self.node = None;
        self.node = Some(
            Node::start(&NodeConfig {
                resume_all: false,
                node_id: "node-interrupted".into(),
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

    fn client(&self) -> Client {
        Client::connect(self.node().socket().unwrap()).unwrap()
    }

    fn launch(&self, kind: &str) -> String {
        let mut c = self.client();
        let info = match c
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: self.root.join("work").to_string_lossy().into_owned(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::DirectoryInfo(i)) => i,
            other => panic!("{other:?}"),
        };
        match c
            .call(Cmd::AgentLaunch(v1::AgentLaunch {
                path: info.path,
                project_id: info.project_id,
                kind: kind.into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::AgentLaunch(r)) => r.agent_id,
            other => panic!("{other:?}"),
        }
    }

    fn stop(&self, id: &str) {
        self.client()
            .call(Cmd::AgentStop(v1::AgentStop {
                agent_id: id.into(),
                stop_helpers: false,
            }))
            .unwrap()
            .unwrap();
    }

    fn resume(&self, id: &str, new_session: bool) {
        match self
            .client()
            .call(Cmd::AgentResume(v1::AgentResume {
                agent_id: id.into(),
                new_session,
                authorization: None,
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::AgentLaunch(r)) => assert_eq!(r.agent_id, id),
            other => panic!("{other:?}"),
        }
    }

    fn list(&self) -> v1::AgentListResult {
        match self
            .client()
            .call(Cmd::AgentList(v1::AgentList::default()))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::AgentList(l)) => {
                let n = |id: &str| {
                    id.strip_prefix("agent-")
                        .and_then(|d| d.parse::<u64>().ok())
                        .unwrap_or(u64::MAX)
                };
                assert!(
                    l.interrupted
                        .windows(2)
                        .all(|w| n(&w[0].agent_id) < n(&w[1].agent_id)),
                    "interrupted not in id order: {:?}",
                    l.interrupted
                );
                // Never both: an id is in `agents` or in `interrupted`.
                for i in &l.interrupted {
                    assert!(
                        !l.agents.iter().any(|a| a.agent_id == i.agent_id),
                        "{} listed twice: {l:?}",
                        i.agent_id
                    );
                }
                l
            }
            other => panic!("{other:?}"),
        }
    }

    /// The last `AgentInterrupted` the node announced for `id` (what the hub, the window and the terminal client show).
    fn announced(&self, id: &str) -> v1::AgentInterrupted {
        self.node()
            .events
            .events_after(0)
            .into_iter()
            .filter_map(|e| match e.body {
                Some(v1::event::Body::AgentInterrupted(i)) if i.agent_id == id => Some(i),
                _ => None,
            })
            .next_back()
            .unwrap_or_else(|| panic!("no AgentInterrupted for {id}"))
    }

    fn wait(&self, what: &str, ok: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !ok(self) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        self.node = None;
        for p in &self.survivors {
            let _ = agora_platform::kill_process_if_same(p);
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A text parameter as an answer carries it.
fn said(text: &str) -> v1::ParamValue {
    v1::ParamValue {
        value: Some(v1::param_value::Value::Str(text.into())),
    }
}

fn ids(l: &[v1::AgentInterrupted]) -> Vec<&str> {
    l.iter().map(|i| i.agent_id.as_str()).collect()
}

fn running(l: &v1::AgentListResult, id: &str) -> bool {
    l.agents.iter().any(|a| a.agent_id == id && a.running)
}

#[test]
fn agents_interrupted_by_a_node_restart_are_listed_as_interrupted_until_resumed() {
    if !supported() {
        return;
    }
    let mut e = Env::new("restart");
    let ended = e.launch("plain");
    let probe = e.launch("probe");
    let plain = e.launch("plain");
    assert_eq!(
        (ended.as_str(), probe.as_str(), plain.as_str()),
        ("agent-1", "agent-2", "agent-3")
    );
    e.stop(&ended);
    e.wait("the first agent ended, and the probe's session", |e| {
        e.node().ledger.get(&ended).is_some_and(|x| x.ended)
            && e.node()
                .ledger
                .get(&probe)
                .is_some_and(|x| !x.session_id.is_empty())
    });
    let before = e.list();
    assert!(before.interrupted.is_empty(), "{before:?}");

    // The machine stops: the node goes, its agents end with it. A new node starts on the same data folder.
    e.start();
    let l = e.list();
    // The ended one stays where #1120 lists it; the two that ran are interrupted, not stopped rows.
    assert_eq!(
        l.agents
            .iter()
            .map(|a| (a.agent_id.as_str(), a.running))
            .collect::<Vec<_>>(),
        [(ended.as_str(), false)],
        "{l:?}"
    );
    assert_eq!(ids(&l.interrupted), [probe.as_str(), plain.as_str()]);
    let by = |id: &str| l.interrupted.iter().find(|i| i.agent_id == id).unwrap();
    assert!(by(&probe).resumable && !by(&probe).still_running);
    assert!(!by(&plain).resumable && !by(&plain).still_running);
    assert_eq!(by(&probe).kind, "probe");
    // What the list says is what the node announced: the two never differ.
    for i in &l.interrupted {
        assert_eq!(*i, e.announced(&i.agent_id));
    }

    // Resumed: it is the supervisor's again, listed in `agents` and no longer interrupted.
    e.resume(&probe, false);
    let l = e.list();
    assert!(running(&l, &probe), "{l:?}");
    assert_eq!(ids(&l.interrupted), [plain.as_str()]);
    // Started again (a new session in the same folder): the same.
    e.resume(&plain, true);
    let l = e.list();
    assert!(running(&l, &plain), "{l:?}");
    assert!(l.interrupted.is_empty(), "{l:?}");
}

#[test]
fn an_agent_that_outlived_a_crashed_node_is_listed_as_still_running_and_not_as_an_agent() {
    // Where an agent can outlive its node at all (on Windows its job object ends it with the node, and no identity is kept).
    if !supported() || agora_platform::process_identity(std::process::id()).is_err() {
        return;
    }
    let mut e = Env::new("crash");
    let probe = e.launch("probe");
    e.wait("the probe's process and session in the ledger", |e| {
        e.node()
            .ledger
            .get(&probe)
            .is_some_and(|x| x.process().is_some() && !x.session_id.is_empty())
    });
    let old = e.node().ledger.get(&probe).unwrap().process().unwrap();
    e.survivors.push(old.clone());
    // The node is killed without stopping its agents (kill -9): the probe keeps running.
    e.node.take().unwrap().crash();
    e.start();
    assert!(agora_platform::process_still_running(&old));
    let l = e.list();
    assert!(l.agents.is_empty(), "{l:?}");
    assert_eq!(ids(&l.interrupted), [probe.as_str()]);
    assert!(l.interrupted[0].still_running && l.interrupted[0].resumable);
    assert_eq!(l.interrupted[0], e.announced(&probe));

    // `agent.stop` ends exactly that process; it stays interrupted, now without a process, and can be resumed.
    e.stop(&probe);
    e.wait("the old process to end", |_| {
        !agora_platform::process_still_running(&old)
    });
    let l = e.list();
    assert_eq!(ids(&l.interrupted), [probe.as_str()]);
    assert!(!l.interrupted[0].still_running && l.interrupted[0].resumable);
    assert_eq!(l.interrupted[0], e.announced(&probe));
    e.resume(&probe, false);
    let l = e.list();
    assert!(running(&l, &probe), "{l:?}");
    assert!(l.interrupted.is_empty(), "{l:?}");
}

/// The program an agent runs as may have another name than the one the ledger wrote down (a launcher that handed over since). It is
/// the same process by its number and start time: listed as still running and never doubled by a Resume. Stop does not end it
/// (ADR-0060), says so with its number, and never forgets it while it runs. Before, it was listed as gone, a Resume started a second one
/// beside it, and Stop answered that it was done.
#[test]
fn an_agent_under_another_name_than_recorded_stays_listed_until_its_process_is_gone() {
    if !supported() || agora_platform::process_identity(std::process::id()).is_err() {
        return;
    }
    let mut e = Env::new("renamed");
    let probe = e.launch("probe");
    e.wait("the probe's process and session in the ledger", |e| {
        e.node()
            .ledger
            .get(&probe)
            .is_some_and(|x| x.process().is_some() && !x.session_id.is_empty())
    });
    let old = e.node().ledger.get(&probe).unwrap().process().unwrap();
    e.survivors.push(old.clone());
    e.node.take().unwrap().crash();
    {
        let ledger = agora_node::ledger::Ledger::open(&e.root.join("data"), 1).unwrap();
        let recorded = agora_platform::ProcessIdentity {
            name: "launcher".into(),
            ..old.clone()
        };
        assert!(ledger.set_process(&probe, Some(recorded), 1, 2));
        ledger.flush_all().unwrap();
    }
    e.start();
    let refused = |c: Cmd| e.client().call(c).unwrap().unwrap_err();
    let stop = || {
        Cmd::AgentStop(v1::AgentStop {
            agent_id: probe.clone(),
            stop_helpers: false,
        })
    };
    // Stop first: what it answers, and that the agent is still there after it.
    let answer = refused(stop());
    assert_eq!(answer.code, "agent.still_running");
    assert_eq!(answer.params["reason"], said("renamed"));
    assert_eq!(answer.params["pid"], said(&old.pid.to_string()));
    let l = e.list();
    assert_eq!(ids(&l.interrupted), [probe.as_str()]);
    assert!(l.interrupted[0].still_running, "{l:?}");
    let answer = refused(Cmd::AgentResume(v1::AgentResume {
        agent_id: probe.clone(),
        ..Default::default()
    }));
    assert_eq!(answer.code, "agent.still_running");
    assert!(agora_platform::process_still_running(&old), "not ended");
    // Ended on the machine: the stop has nothing left to do, and the agent can be resumed.
    assert!(agora_platform::kill_process_if_same(&old).unwrap());
    e.wait("the old process to end", |_| {
        !agora_platform::process_still_running(&old)
    });
    e.stop(&probe);
    assert!(!e.list().interrupted[0].still_running);
    e.resume(&probe, false);
}

/// Stop with helpers when one of them cannot be ended: the others that outlived the node are ended all the same, whichever comes
/// first, and the refusal names the one that runs on. Before, the first refusal left every helper after it running.
#[test]
fn a_helper_that_cannot_be_ended_keeps_no_other_running() {
    if !supported() || agora_platform::process_identity(std::process::id()).is_err() {
        return;
    }
    let mut e = Env::new("renamed-helper");
    let all: Vec<String> = (0..4).map(|_| e.launch("probe")).collect();
    let mut old = Vec::new();
    for id in &all {
        e.wait("an agent's process in the ledger", |e| {
            e.node()
                .ledger
                .get(id)
                .is_some_and(|x| x.process().is_some())
        });
        old.push(e.node().ledger.get(id).unwrap().process().unwrap());
    }
    e.survivors.extend(old.clone());
    e.node.take().unwrap().crash();
    // The first is the parent of the other three; the middle one of those runs under another name than recorded.
    let file = e
        .root
        .join("data/sessions")
        .join(agora_node::ledger::LEDGER_FILE);
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for x in v["entries"].as_array_mut().unwrap() {
        if x["agent_id"] != all[0].as_str() {
            x["parent_agent_id"] = all[0].as_str().into();
        }
    }
    std::fs::write(&file, serde_json::to_vec(&v).unwrap()).unwrap();
    {
        let ledger = agora_node::ledger::Ledger::open(&e.root.join("data"), 1).unwrap();
        let recorded = agora_platform::ProcessIdentity {
            name: "launcher".into(),
            ..old[2].clone()
        };
        assert!(ledger.set_process(&all[2], Some(recorded), 1, 2));
        ledger.flush_all().unwrap();
    }
    e.start();
    let answer = e
        .client()
        .call(Cmd::AgentStop(v1::AgentStop {
            agent_id: all[0].clone(),
            stop_helpers: true,
        }))
        .unwrap()
        .unwrap_err();
    assert_eq!(answer.code, "agent.still_running");
    assert_eq!(answer.params["agent_id"], said(&all[2]));
    e.wait("the others to end", |_| {
        [0, 1, 3]
            .iter()
            .all(|&i| !agora_platform::process_still_running(&old[i]))
    });
    assert!(agora_platform::process_still_running(&old[2]));
    let l = e.list();
    let still: Vec<bool> = l.interrupted.iter().map(|i| i.still_running).collect();
    assert_eq!(still, [false, false, true, false], "{l:?}");
}

/// t-6465 (a t-6088 follow-up): a node killed (`kill -9`) right after it answered a terminal agent's start, before its supervision tick
/// wrote the agent's process to the ledger, left that process running with no record (9 of 10 tries before the spawn's record). The
/// spawn is written down before the answer, so the next node lists the agent as still running, and its stop ends that process.
#[test]
fn a_process_started_just_before_a_crash_is_listed_still_running_and_its_stop_ends_it() {
    if !supported() || agora_platform::process_identity(std::process::id()).is_err() {
        return;
    }
    let mut e = Env::new("crash-start");
    let id = e.launch("plain");
    e.node.take().unwrap().crash();
    // The agent's own pid, from the file it writes as it starts.
    let pid = {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let found = std::fs::read_dir(&e.root).unwrap().flatten().find_map(|f| {
                let n = f.file_name().to_string_lossy().into_owned();
                n.strip_prefix("plain-")?
                    .strip_suffix(".json")?
                    .parse::<u32>()
                    .ok()
            });
            if let Some(pid) = found {
                break pid;
            }
            assert!(Instant::now() < deadline, "the agent never wrote its file");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let process = agora_platform::process_identity(pid).unwrap();
    e.survivors.push(process.clone());
    e.start();
    assert_eq!(
        e.node()
            .ledger
            .get(&id)
            .and_then(|x| x.process())
            .map(|p| p.pid),
        Some(pid)
    );
    let l = e.list();
    assert_eq!(ids(&l.interrupted), [id.as_str()]);
    assert!(l.interrupted[0].still_running, "{l:?}");
    e.stop(&id);
    e.wait("the process to end", |_| {
        !agora_platform::process_still_running(&process)
    });
}

/// t-10692: the spawn record's durable write is made without the supervisor's lock, by the record's writer; a start's answer still
/// waits for its row on disk, which the test above relies on and cannot show itself (its in-process crash drops the record, which writes
/// what is left). With the writes held, the agent's process runs but its start is not answered; let go, the answer comes and the row is
/// in the file. The supervision loop is held too, so no tick lets the row go meanwhile.
#[test]
fn a_starts_answer_waits_until_its_process_is_written_down() {
    if !supported() || agora_platform::process_identity(std::process::id()).is_err() {
        return;
    }
    let e = Env::new("answer-waits");
    e.node().hold_supervision(true);
    e.node().hold_spawn_writes(true);
    let (socket, work) = (
        e.node().socket().unwrap().to_path_buf(),
        e.root.join("work").to_string_lossy().into_owned(),
    );
    let (tx, rx) = std::sync::mpsc::channel();
    let launching = std::thread::spawn(move || {
        let mut c = Client::connect(&socket).unwrap();
        let info = match c
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: work,
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::DirectoryInfo(i)) => i,
            other => panic!("{other:?}"),
        };
        let answer = c.call(Cmd::AgentLaunch(v1::AgentLaunch {
            path: info.path,
            project_id: info.project_id,
            kind: "plain".into(),
            ..Default::default()
        }));
        tx.send(answer).unwrap();
    });
    let file = e.root.join("data").join("spawned-processes.json");
    let deadline = Instant::now() + Duration::from_secs(30);
    let pid = loop {
        let found = std::fs::read_dir(&e.root).unwrap().flatten().find_map(|f| {
            let n = f.file_name().to_string_lossy().into_owned();
            n.strip_prefix("plain-")?
                .strip_suffix(".json")?
                .parse::<u32>()
                .ok()
        });
        if let Some(pid) = found {
            break pid;
        }
        assert!(Instant::now() < deadline, "the agent never wrote its file");
        std::thread::sleep(Duration::from_millis(20));
    };
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        rx.try_recv().is_err(),
        "answered before its process {pid} was written down"
    );
    assert!(!std::fs::read_to_string(&file)
        .unwrap_or_default()
        .contains(&format!("\"pid\":{pid}")));
    e.node().hold_spawn_writes(false);
    let answer = rx.recv_timeout(Duration::from_secs(30)).unwrap();
    let id = match answer.unwrap().unwrap().result {
        Some(Ok_::AgentLaunch(r)) => r.agent_id,
        other => panic!("{other:?}"),
    };
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(
        written.contains(&format!("\"pid\":{pid}")) && written.contains(&format!("\"{id}\"")),
        "{written}"
    );
    launching.join().unwrap();
    e.node().hold_supervision(false);
}

/// #1138 review F1: between the supervisor taking an interrupted agent back (`agent.resume` restores it under the supervisor's lock)
/// and the ledger recording its `AgentStarted` (which clears `interrupted`), the ledger still holds it as interrupted. It is listed in
/// `agents` only, from the supervisor, never twice. Modelled by a `restore` without the start that follows it.
#[test]
fn an_interrupted_agent_the_supervisor_holds_again_is_listed_in_agents_only() {
    if !supported() {
        return;
    }
    let mut e = Env::new("held");
    let plain = e.launch("plain");
    e.wait("the agent in the ledger", |e| {
        e.node().ledger.get(&plain).is_some()
    });
    e.start();
    assert_eq!(ids(&e.list().interrupted), [plain.as_str()]);
    let entry = e.node().ledger.get(&plain).unwrap();
    e.node()
        .supervisor
        .lock()
        .unwrap()
        .restore(agora_node::supervisor::Restore {
            account: None,
            picked: false,
            id: agora_core::AgentId::new(plain.clone()),
            kind: entry.kind.clone(),
            project: agora_core::ProjectId::portable("00000000-0000-4000-8000-000000000001")
                .unwrap(),
            folder: PathBuf::from(&entry.folder),
            directory: true,
            branch: String::new(),
            session: None,
            carry_on: false,
            private_config: None,
            fork_of: None,
            moved: None,
        })
        .unwrap();
    // The ledger has not caught up: it still offers the agent.
    assert!(e.node().ledger.get(&plain).unwrap().interrupted());
    let l = e.list();
    assert!(l.interrupted.is_empty(), "{l:?}");
    assert_eq!(
        l.agents
            .iter()
            .map(|a| a.agent_id.as_str())
            .collect::<Vec<_>>(),
        [plain.as_str()],
        "{l:?}"
    );
}

/// #1138 review F3: a kind that can resume, of an agent whose own session id the node never learnt, is not offered Resume (only Start
/// again), in the list as in the announcement.
#[test]
fn an_interrupted_agent_without_a_session_is_not_resumable_although_its_kind_resumes() {
    if !supported() {
        return;
    }
    let mut e = Env::new("nosession");
    let id = e.launch("nosession");
    e.wait("the agent in the ledger", |e| {
        e.node().ledger.get(&id).is_some()
    });
    e.start();
    assert!(e.node().supervisor.lock().unwrap().resumable("nosession"));
    assert!(e.node().ledger.get(&id).unwrap().session_id.is_empty());
    let l = e.list();
    assert_eq!(ids(&l.interrupted), [id.as_str()]);
    assert!(!l.interrupted[0].resumable, "{l:?}");
    assert_eq!(l.interrupted[0], e.announced(&id));
}
