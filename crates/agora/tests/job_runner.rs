//! ADR-0197 section 5 step 3 (t-11275 b3d): heavy jobs end to end through an agent's own mesh socket. A real node whose owner turned
//! jobs on runs `agora-fake-agent` processes of one project: a terminal agent and a structured one (the fake adapter), each unconfined
//! and confined to its checkout; the test speaks for each through the fake agent's relay (ADR-0158), from inside the agent's own
//! process tree. Each agent submits a job that prints its
//! environment, waits for it and reads its tail and its log: the job ran, and every variable it got is one its agent was started with
//! (the runner's own `CARGO_TARGET_DIR` aside), read from the agent's `/proc/<pid>/environ`. A second job writes outside the checkout:
//! the unconfined agent's does, the confined agent's cannot. A node whose owner left jobs off lists no job tool at all.
//!
//! Linux only: the job's and the agent's environments are read through `/proc`, and a job's confinement is Landlock's.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::holder::HolderSetup;
use agora_protocol::v1::{self, command_request::Command as Cmd};
use serde_json::{json, Value};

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

/// A node of one project with two kinds of the fake agent: `open` (unconfined) and `shut` (confined to its checkout).
struct Rig {
    dir: PathBuf,
    /// Where each agent's relay socket and its probe report go (`<sockets>/r`): the one folder a confined agent may write besides
    /// its checkout.
    relays: PathBuf,
    socket: PathBuf,
    data: PathBuf,
    cfg: NodeConfig,
    /// The terminal holder the node starts its agents through, so they outlive it (ADR-0079); `None`: the node runs them itself.
    holder: Option<HolderSetup>,
    node: Option<Node>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        drop(self.node.take());
        // What the test left running: the holder named in its file, ended with its agents (never by name or pattern).
        if let Some(h) = &self.holder {
            if let Ok(text) = std::fs::read_to_string(h.home.join("run/hold.pid")) {
                if let Some(pid) = text
                    .split_whitespace()
                    .next()
                    .and_then(|p| p.parse::<u32>().ok())
                {
                    let _ = agora_platform::terminate_process(pid);
                }
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    fn new(tag: &str, jobs: &str) -> Self {
        Self::with(tag, jobs, false)
    }

    /// `held`: the node starts its agents through the terminal holder, so a node restart takes them up.
    fn with(tag: &str, jobs: &str, held: bool) -> Self {
        // The runner gives a build or a test its own target folder only when the agent names none (`jobs::run`), and the agents
        // here inherit this process's environment: a `CARGO_TARGET_DIR` of the cargo that runs the test would be theirs. Taken out
        // once, before any node of this file starts.
        static NO_TARGET: std::sync::Once = std::sync::Once::new();
        NO_TARGET.call_once(|| std::env::remove_var("CARGO_TARGET_DIR"));
        // Outside the system temp folder: a node whose home lies under a folder every agent may write (`/tmp`) refuses every
        // confined start (threat model T16).
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("agora-jobs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("demo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
        // The node's own folders beside the project, never around it; its sockets in a short folder of their own.
        let home = dir.join("node");
        let sockets = dir.join("s");
        let relays = sockets.join("r");
        std::fs::create_dir_all(home.join("manifests")).unwrap();
        fake_agent_bin::hide_installed_host(&dir, &home.join("manifests"));
        std::fs::create_dir_all(home.join("data")).unwrap();
        std::fs::create_dir_all(&relays).unwrap();
        // The agent's program in a folder of its own, which the confined agent is granted to read.
        let program = dir.join("bin/agora-fake-agent");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::copy(fake_agent_bin::path_buf(), &program).unwrap();
        // The structured kinds: the fake adapter, its relay on the mesh socket its session names, its process id in a file.
        for kind in ["aopen", "ashut"] {
            let command = serde_json::to_string(&[
                program.display().to_string(),
                "--adapter".into(),
                "--relay-session".into(),
                format!(
                    "--pid-file={}",
                    relays.join(format!("{kind}.pid")).display()
                ),
            ])
            .unwrap();
            std::fs::write(
                home.join(format!("manifests/{kind}.toml")),
                format!(
                    "kind = \"{kind}\"\ndisplay_name = \"Fake\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n\
                     env = {{ KIND_VAR = \"k\" }}\n"
                ),
            )
            .unwrap();
        }
        for kind in ["open", "shut"] {
            let launch = serde_json::to_string(&[
                program.display().to_string(),
                "--probe-directory".into(),
                relays.join("probe-{pid}.json").display().to_string(),
                "--relay".into(),
            ])
            .unwrap();
            std::fs::write(
                home.join(format!("manifests/{kind}.toml")),
                format!(
                    "kind = \"{kind}\"\ndisplay_name = \"Fake\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n\
                     [mcp]\nmethod = \"cli_flag\"\npath = \".mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\n"
                ),
            )
            .unwrap();
        }
        // ADR-0047: a kind line raises the default (none) for that kind only. `jobs.uncapped`: the test is about the way through the
        // mesh, not whether this machine's job scopes take a memory cap.
        std::fs::write(
            home.join("data/policy"),
            format!(
                "{jobs}sandbox.kind.shut = worktree\nsandbox.kind.ashut = worktree\nsandbox.read = {}\nsandbox.write = {}\n",
                program.parent().unwrap().display(),
                relays.display()
            ),
        )
        .unwrap();
        let socket = sockets.join("c.sock");
        let cfg = NodeConfig {
            resume_all: false,
            node_id: "laptop".into(),
            socket: socket.clone(),
            data_dir: home.join("data"),
            worktree_root: home.join("wt"),
            manifests_dir: home.join("manifests"),
            projects: vec![repo],
            limits: Default::default(),
        };
        let holder = held.then(|| {
            // The node's role lock names this process, as a node's supervisor is named by the front door's.
            agora_platform::ensure_private_dir(&home.join("run")).unwrap();
            let me = std::process::id();
            let start = agora_platform::process_start_time(me).unwrap();
            std::fs::write(home.join("run/node.lock"), format!("{me} {start} test\n")).unwrap();
            HolderSetup {
                home: home.clone(),
                exe: AGORA.into(),
            }
        });
        let mut rig = Self {
            dir,
            relays,
            socket,
            data: home.join("data"),
            cfg,
            holder,
            node: None,
        };
        rig.boot();
        rig
    }

    /// Starts the node (again): through the holder when the rig has one.
    fn boot(&mut self) {
        self.node =
            Some(Node::start_with_holder(&self.cfg, self.holder.clone()).expect("start node"));
    }

    /// Starts an agent of `kind`; its id and its process id (from its probe report, the one that was not there before).
    fn start(&self, kind: &str) -> (String, u32) {
        let before = self.probes();
        let ok = Client::connect(&self.socket)
            .unwrap()
            .call(Cmd::AgentStart(v1::AgentStart {
                kind: kind.into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap_or_else(|e| panic!("{kind} not started: {e:?}"));
        let Some(v1::command_ok::Result::AgentStart(s)) = ok.result else {
            panic!("{kind} not started");
        };
        let pid = if kind.starts_with('a') {
            let file = self.relays.join(format!("{kind}.pid"));
            wait(&format!("{kind}'s process id"), || {
                std::fs::read_to_string(&file).ok()?.trim().parse().ok()
            })
        } else {
            wait(&format!("{kind}'s probe report"), || {
                self.probes().difference(&before).next().copied()
            })
        };
        (s.agent_id, pid)
    }

    fn probes(&self) -> BTreeSet<u32> {
        std::fs::read_dir(&self.relays)
            .unwrap()
            .filter_map(|e| {
                let name = e.ok()?.file_name().into_string().ok()?;
                name.strip_prefix("probe-")?
                    .strip_suffix(".json")?
                    .parse()
                    .ok()
            })
            .collect()
    }
}

fn wait<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// One MCP connection to an agent's mesh socket, through its relay.
struct Mcp {
    w: agora_platform::LocalStream,
    r: BufReader<agora_platform::LocalStream>,
    next: u64,
}

impl Mcp {
    fn connect(rig: &Rig, agent: &str) -> Self {
        let path = rig.relays.join(format!("{agent}.sock"));
        let w = wait("the agent's relay", || {
            agora_platform::local_connect(&path).ok()
        });
        let r = w.try_clone().unwrap();
        r.set_read_timeout(Some(Duration::from_secs(90))).unwrap();
        let mut c = Self {
            w,
            r: BufReader::new(r),
            next: 1,
        };
        let init = c.rpc("initialize", json!({"protocolVersion": "2025-06-18"}));
        assert!(init["result"].is_object(), "{init}");
        c
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        writeln!(
            self.w,
            "{}",
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
        )
        .unwrap();
        let mut s = String::new();
        self.r.read_line(&mut s).expect("reply");
        let v: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v["id"], id, "{v}");
        v
    }

    fn tools(&mut self) -> BTreeSet<String> {
        let v = self.rpc("tools/list", json!({}));
        v["result"]["tools"]
            .as_array()
            .unwrap_or_else(|| panic!("{v}"))
            .iter()
            .filter_map(|t| t["name"].as_str().map(str::to_owned))
            .collect()
    }

    fn tool(&mut self, name: &str, args: Value) -> Value {
        let v = self.rpc("tools/call", json!({"name": name, "arguments": args}));
        assert_eq!(v["result"]["isError"], false, "{name}: {v}");
        serde_json::from_str(v["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    /// Submits `argv` as a test job and waits for it to end; its status.
    fn run(&mut self, argv: &[&str]) -> Value {
        let submitted = self.tool(
            "job_submit",
            json!({"argv": argv, "class": "test", "note": "b3d", "timeout_s": 120}),
        );
        let id = submitted["job_id"].as_str().unwrap().to_owned();
        let status = self.tool("job_wait", json!({"job_id": id, "timeout_s": 90}));
        assert_eq!(status["job_id"], id.as_str(), "{status}");
        status
    }
}

/// The variables in an environment block of `NAME=value` entries, each ended by a NUL (`/proc/<pid>/environ`, `env -0`).
fn vars(block: &[u8]) -> BTreeMap<String, String> {
    block
        .split(|b| *b == 0)
        .filter_map(|e| {
            let e = std::str::from_utf8(e).ok()?;
            let (k, v) = e.split_once('=')?;
            let ok = !k.is_empty()
                && k.bytes().enumerate().all(|(i, b)| {
                    b == b'_' || b.is_ascii_alphabetic() || (i > 0 && b.is_ascii_digit())
                });
            ok.then(|| (k.to_owned(), v.to_owned()))
        })
        .collect()
}

/// A connection made once the node says it runs jobs. A connection's tools are fixed at its `initialize`, and the owner's switch turns
/// the runner on only after the node's check of its machine, so each try is a new connection (the one before is dropped).
fn with_jobs(rig: &Rig, agent: &str) -> Mcp {
    wait("the job tools", || {
        let mut m = Mcp::connect(rig, agent);
        m.tools().contains("job_submit").then_some(m)
    })
}

#[test]
fn a_jobs_environment_is_never_more_than_its_agents_and_a_confined_agents_job_is_confined() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let rig = Rig::new("on", "jobs = on\njobs.uncapped = on\n");
    let mut kinds = vec!["open", "aopen"];
    if agora_platform::sandbox_supported() {
        kinds.extend(["shut", "ashut"]);
    } else {
        eprintln!("the confined half skipped: agents cannot be confined on this machine");
    }
    for kind in kinds {
        let (agent, pid) = rig.start(kind);
        let mut m = with_jobs(&rig, &agent);

        // The job prints its environment: it ran, its tail and its log hold it, and each name in it is one its agent got.
        let status = m.run(&["/usr/bin/env", "-0"]);
        assert_eq!(status["state"], "done", "{kind}: {status}");
        assert_eq!(status["exit"], 0, "{kind}: {status}");
        assert_eq!(status["tail_untrusted"], true, "{kind}: {status}");
        assert!(
            status["tail"].as_str().unwrap().contains("PATH="),
            "{kind}: {status}"
        );
        let log = std::fs::read(status["log"].as_str().unwrap()).unwrap();
        let job = vars(&log);
        let theirs = vars(&std::fs::read(format!("/proc/{pid}/environ")).unwrap());
        let more: Vec<&String> = job
            .keys()
            .filter(|n| !theirs.contains_key(*n) && *n != "CARGO_TARGET_DIR")
            .collect();
        assert!(
            more.is_empty(),
            "{kind}: the job got {more:?}, which its agent was not started with"
        );
        assert!(
            !job.keys().any(|n| n.starts_with("AGORA_")),
            "{kind}: {job:?}"
        );
        // What the agent needs to run at all, as the agent got it (ADR-0197 b3c i: the launch's own PATH and HOME).
        assert!(job.contains_key("PATH"), "{kind}: {job:?}");
        assert_eq!(job.get("PATH"), theirs.get("PATH"), "{kind}: PATH");
        if theirs.contains_key("HOME") {
            assert_eq!(job.get("HOME"), theirs.get("HOME"), "{kind}: HOME");
        }
        if kind.starts_with('a') {
            // A structured agent's job: its kind's own `[adapter] env`, from a clean base as its adapter's.
            assert_eq!(
                job.get("KIND_VAR").map(String::as_str),
                Some("k"),
                "{kind}: {job:?}"
            );
        }
        // The runner's own: the node-made target folder, `<data>/jobs/target/<16 lowercase hex>`.
        let target = PathBuf::from(job.get("CARGO_TARGET_DIR").expect("CARGO_TARGET_DIR"));
        assert_eq!(
            target.parent().unwrap(),
            std::fs::canonicalize(rig.data.join("jobs/target")).unwrap(),
            "{kind}: {target:?}"
        );
        let key = target.file_name().unwrap().to_str().unwrap();
        assert!(
            key.len() == 16 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "{kind}: {key}"
        );

        // One job writes in its checkout, in its target folder, then outside both. Each step has its own exit, so a job that could
        // not run at all (127, 126, a start refused) never passes for one whose write outside was refused (7).
        let outside = rig.dir.join(format!("outside-{kind}.txt"));
        let script = format!(
            "echo x > inside-{kind}.txt || exit 5; echo x > \"$CARGO_TARGET_DIR/t-{kind}.txt\" || exit 6; echo x > '{}' || exit 7",
            outside.display()
        );
        let status = m.run(&["/bin/sh", "-c", &script]);
        // Where the agent works: its checkout, where its jobs start.
        let checkout = std::fs::read_link(format!("/proc/{pid}/cwd")).unwrap();
        assert!(
            checkout.join(format!("inside-{kind}.txt")).exists(),
            "{kind}: {status}"
        );
        assert!(
            target.join(format!("t-{kind}.txt")).exists(),
            "{kind}: {status}"
        );
        if !kind.ends_with("shut") {
            assert_eq!(status["exit"], 0, "{status}");
            assert!(outside.exists());
        } else {
            assert_eq!(
                status["exit"], 7,
                "the write outside refused, and only it: {status}"
            );
            assert!(!outside.exists(), "a confined agent's job wrote outside");
        }
    }
}

/// The names of `pid`'s own environment and of a job's (its `env -0` log), and the job's names its agent was not started with (the
/// runner's own `CARGO_TARGET_DIR` aside).
fn more_than_its_agent(
    status: &Value,
    pid: u32,
) -> (
    BTreeMap<String, String>,
    BTreeMap<String, String>,
    Vec<String>,
) {
    let job = vars(&std::fs::read(status["log"].as_str().unwrap()).unwrap());
    let theirs = vars(&std::fs::read(format!("/proc/{pid}/environ")).unwrap());
    let more = job
        .keys()
        .filter(|n| !theirs.contains_key(*n) && *n != "CARGO_TARGET_DIR")
        .cloned()
        .collect();
    (job, theirs, more)
}

/// ADR-0197: an agent the holder kept through a node restart keeps its jobs. The node that launched it kept its run's recipe in its
/// data; the next node takes up the same run (a held run's id is its process's) with that recipe, so the agent's `job_submit` runs
/// rather than being refused `agent_restart_needed`, and its job's environment is still within the agent's own. The node "restart"
/// is this process's node dropped (which lets its held agents go) and started again on the same folders, as `hold_node.rs` does.
#[test]
fn an_agent_the_holder_kept_through_a_node_restart_keeps_its_jobs() {
    if !agora_platform::PTY_SUPPORTED
        || !agora_platform::LOCAL_SOCKETS_SUPPORTED
        || !agora_platform::HOLDER_BUILT
    {
        return;
    }
    let mut rig = Rig::with("held", "jobs = on\njobs.uncapped = on\n", true);
    let (agent, pid) = rig.start("open");
    let id = agora_core::AgentId::new(agent.clone());
    {
        let node = rig.node.as_ref().unwrap();
        assert!(
            node.supervisor
                .lock()
                .unwrap()
                .held_agents()
                .0
                .contains(&id),
            "the agent was not started through the holder"
        );
        wait("the holder in the ledger", || {
            node.ledger
                .get(id.as_str())
                .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
                .then_some(())
        });
    }
    let mut m = with_jobs(&rig, &agent);
    assert_eq!(
        m.run(&["/usr/bin/env", "-0"])["exit"],
        0,
        "before the restart"
    );
    drop(m);
    // The node goes; the agent does not.
    rig.node = None;
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        Path::new(&format!("/proc/{pid}")).exists(),
        "the agent ended with its node"
    );
    rig.boot();
    {
        let node = rig.node.as_ref().unwrap();
        let running = node.supervisor.lock().unwrap().list();
        assert!(
            running.iter().any(|v| v.id == id && v.running),
            "the next node took the agent up"
        );
    }
    // Its jobs run again, as they did, never refused `agent_restart_needed`.
    let mut m = with_jobs(&rig, &agent);
    let status = m.run(&["/usr/bin/env", "-0"]);
    assert_eq!(status["state"], "done", "{status}");
    assert_eq!(status["exit"], 0, "{status}");
    let (job, theirs, more) = more_than_its_agent(&status, pid);
    assert!(more.is_empty(), "after the restart the job got {more:?}");
    assert_eq!(job.get("PATH"), theirs.get("PATH"));
    assert!(job.contains_key("CARGO_TARGET_DIR"), "{job:?}");
}

#[test]
fn a_node_whose_owner_left_jobs_off_lists_no_job_tool() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let rig = Rig::new("off", "");
    let (agent, _) = rig.start("open");
    let mut m = Mcp::connect(&rig, &agent);
    let tools = m.tools();
    assert!(tools.contains("send_message"), "{tools:?}");
    for name in ["job_submit", "job_status", "job_wait", "job_cancel"] {
        assert!(!tools.contains(name), "{name} listed: {tools:?}");
    }
    let v = m.rpc(
        "tools/call",
        json!({"name": "job_submit", "arguments": {"argv": ["/bin/true"], "class": "test"}}),
    );
    assert!(
        v["error"].is_object() || v["result"]["isError"] == true,
        "{v}"
    );
}
