//! t-12903 (F517653, ADR-0197 section 2 "Restarts"): what a node's running jobs started ends with the node, or, when it was killed, with
//! the start of the next one. A real `agora node run` runs a job of `agora-fake-agent`, submitted through the agent's own mesh socket;
//! then the node is stopped as a person stops it (`SIGTERM`), or killed and started again. The job's own process, its child in the job's process group, its child in a group of its own
//! (a shell's job control) and its child that ignores `SIGTERM` must all end; the agent, which the terminal holder keeps, and a process
//! that is not the job's go on.
//!
//! Unix: on Windows a job's tree is a job object that ends with the node's last handle to it (`winjob`).
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use agora_node::control::Client;
use agora_platform::ProcessIdentity;
use agora_protocol::v1::{self, command_request::Command as Cmd};
use serde_json::{json, Value};

/// How long after the node's end the job's processes may still be there.
const GONE_WITHIN: Duration = Duration::from_secs(15);

fn wait<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The process whose id `file` holds, once it holds one and runs the program `runs`: a shell writes the id of what it starts before that
/// runs its program, and an identity taken then has the shell's name, so the same process reads as ended a moment later.
fn named(file: &Path, runs: &str) -> Option<ProcessIdentity> {
    let pid = std::fs::read_to_string(file).ok()?.trim().parse().ok()?;
    let id = agora_platform::process_identity(pid).ok()?;
    (runs.is_empty() || id.name == runs).then_some(id)
}

struct Rig {
    /// Short: it holds the sockets.
    dir: PathBuf,
    node: Option<Child>,
    /// The node finds no user service manager, so its jobs get no scope on Linux.
    no_scopes: bool,
    /// Every process the test must not leave, by pid and start time.
    left: Vec<ProcessIdentity>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        if std::thread::panicking() {
            for name in ["node.log", "home/data/jobs/queue.json"] {
                let text = std::fs::read_to_string(self.dir.join(name));
                eprintln!("--- {name}\n{}", text.unwrap_or_else(|e| e.to_string()));
            }
        }
        if let Some(mut node) = self.node.take() {
            let _ = node.kill();
            let _ = node.wait();
        }
        for p in &self.left {
            let _ = agora_platform::kill_process_if_same(p);
        }
        if let Ok(text) = std::fs::read_to_string(self.dir.join("home/run/hold.pid")) {
            if let Some(pid) = text.split_whitespace().next().and_then(|p| p.parse().ok()) {
                let _ = agora_platform::terminate_process(pid);
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    fn new(tag: &str, no_scopes: bool) -> Self {
        let dir = std::env::temp_dir().join(format!("agora-jne-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (home, repo) = (dir.join("home"), dir.join("demo"));
        std::fs::create_dir_all(home.join("manifests")).unwrap();
        fake_agent_bin::hide_installed_host(&dir, &home.join("manifests"));
        std::fs::create_dir_all(home.join("data")).unwrap();
        std::fs::create_dir_all(home.join("r")).unwrap();
        std::fs::create_dir_all(&repo).unwrap();
        let git = |args: &[&str]| {
            let ok = Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
                .args(args)
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["commit", "-q", "--allow-empty", "-m", "init"]);
        let launch = serde_json::to_string(&[
            fake_agent_bin::path(),
            "--probe-directory".into(),
            dir.join("probe-{pid}.json").display().to_string(),
            "--relay".into(),
        ])
        .unwrap();
        std::fs::write(
            home.join("manifests/fake.toml"),
            format!(
                "kind = \"fake\"\ndisplay_name = \"Fake\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n\
                 [mcp]\nmethod = \"cli_flag\"\npath = \".mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\n"
            ),
        )
        .unwrap();
        std::fs::write(home.join("data/policy"), "jobs = on\njobs.uncapped = on\n").unwrap();
        // The node's role lock names this process, its parent, as the front door's supervisor: so it runs its agents in the holder.
        agora_platform::ensure_private_dir(&home.join("run")).unwrap();
        let me = std::process::id();
        let start = agora_platform::process_start_time(me).unwrap();
        std::fs::write(home.join("run/node.lock"), format!("{me} {start} test\n")).unwrap();
        let mut rig = Self {
            dir,
            node: None,
            no_scopes,
            left: Vec::new(),
        };
        rig.start_node();
        rig
    }

    /// Starts the node (again) on the rig's home.
    fn start_node(&mut self) {
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("node.log"))
            .unwrap();
        let mut cmd = Command::new(AGORA);
        if self.no_scopes {
            let nowhere = self.dir.join("no-manager");
            cmd.env("XDG_RUNTIME_DIR", &nowhere).env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}", nowhere.join("bus").display()),
            );
        }
        self.node = Some(
            cmd.args(["node", "run", "--project"])
                .arg(self.dir.join("demo"))
                .env("AGORA_HOME", self.dir.join("home"))
                .stdout(Stdio::null())
                .stderr(Stdio::from(log))
                .spawn()
                .expect("start node"),
        );
    }

    /// Kills the node outright once it has kept a moment at which it saw the job running after `last` was born.
    fn kill_node(&mut self, last: u64) {
        let seen = self.dir.join("home/data/jobs/seen");
        wait("the job seen after its last process was born", || {
            let text = std::fs::read_to_string(&seen).ok()?;
            let at: u64 = text.trim().rsplit(' ').next()?.parse().ok()?;
            (at > last).then_some(())
        });
        let mut node = self.node.take().unwrap();
        node.kill().unwrap();
        node.wait().unwrap();
    }

    /// Starts the fake agent; its id and its process.
    fn agent(&mut self) -> (String, ProcessIdentity) {
        let socket = self.dir.join("home/node.sock");
        let mut c = wait("the node's control socket", || {
            Client::connect(&socket).ok()
        });
        let ok = c
            .call(Cmd::AgentStart(v1::AgentStart {
                kind: "fake".into(),
                ..Default::default()
            }))
            .unwrap()
            .expect("agent started");
        let Some(v1::command_ok::Result::AgentStart(s)) = ok.result else {
            panic!("agent not started");
        };
        let process = wait("the agent's probe report", || {
            std::fs::read_dir(&self.dir)
                .ok()?
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .find_map(|n| {
                    let pid = n.strip_prefix("probe-")?.strip_suffix(".json")?;
                    agora_platform::process_identity(pid.parse().ok()?).ok()
                })
        });
        self.left.push(process.clone());
        (s.agent_id, process)
    }

    /// Submits `script` as a job of `agent` on its own mesh socket, once the node offers jobs (after its check of the machine). A bench:
    /// it alone does not wait for free memory, and a small CI machine never has what a test or a build waits for.
    fn submit(&self, agent: &str, script: &str) {
        let path = self.dir.join(format!("home/r/{agent}.sock"));
        wait("the job tools", || {
            let w = agora_platform::local_connect(&path).ok()?;
            w.set_read_timeout(Some(Duration::from_secs(30))).ok()?;
            let mut r = BufReader::new(w.try_clone().ok()?);
            let mut w = w;
            let mut id = 0;
            let mut rpc = |method: &str, params: Value| -> Option<Value> {
                id += 1;
                let ask = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
                writeln!(w, "{ask}").ok()?;
                let mut s = String::new();
                r.read_line(&mut s).ok()?;
                serde_json::from_str(&s).ok()
            };
            rpc("initialize", json!({"protocolVersion": "2025-06-18"}))?;
            let tools = rpc("tools/list", json!({}))?;
            tools["result"]["tools"]
                .as_array()?
                .iter()
                .find(|t| t["name"] == "job_submit")?;
            let told = rpc(
                "tools/call",
                json!({"name": "job_submit", "arguments": {
                    "argv": ["/bin/sh", "-c", script], "class": "bench", "note": "node end", "timeout_s": 300}}),
            )?;
            assert_eq!(told["result"]["isError"], false, "{told}");
            Some(())
        });
    }
}

/// `end` ends the rig's node; it is told the start time of the job's youngest process and the job's processes, in the order named below.
fn a_job_ends_with_its_node(
    tag: &str,
    no_scopes: bool,
    end: impl FnOnce(&mut Rig, u64, &[ProcessIdentity]),
) {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::HOLDER_BUILT {
        return;
    }
    // One case at a time: the node one starts would end the job another's killed node left.
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rig = Rig::new(tag, no_scopes);
    let (agent, agent_process) = rig.agent();
    // A process that is no job's, in a session of its own as a job is.
    let mut cmd = Command::new("/bin/sleep");
    cmd.arg("120");
    agora_platform::own_process_group(&mut cmd);
    let mut stranger = cmd.spawn().unwrap();
    // The job's processes, each naming itself: `job` its first process, `plain` in its group, `own` in a group of its own, `stubborn`
    // deaf to `SIGTERM`.
    let script = format!(
        "cd '{}'; echo $$ > job; sleep 300 & echo $! > plain; \
         bash -c 'set -m; sleep 300 & echo $! > own; wait' & \
         sh -c 'trap \"\" TERM; echo $$ > stubborn; while :; do sleep 1; done' & wait",
        rig.dir.display()
    );
    rig.submit(&agent, &script);
    let names = ["job", "plain", "own", "stubborn"];
    let started: Vec<ProcessIdentity> = names
        .iter()
        .map(|n| {
            // The two that start a program after their id is written.
            let runs = if matches!(*n, "plain" | "own") {
                "sleep"
            } else {
                ""
            };
            wait(n, || named(&rig.dir.join(n), runs))
        })
        .collect();
    rig.left.extend(started.iter().cloned());
    assert_eq!(started[1].group, started[0].pid);
    assert_eq!(started[2].group, started[2].pid, "a group of its own");

    let last = started.iter().map(|p| p.started).max().unwrap();
    end(&mut rig, last, &started);
    let still = || -> Vec<&str> {
        names
            .iter()
            .zip(&started)
            .filter(|(_, p)| agora_platform::process_still_running(p))
            .map(|(n, _)| *n)
            .collect()
    };
    let until = Instant::now() + GONE_WITHIN;
    while !still().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    let left = still();
    let went_on = (
        agora_platform::process_still_running(&agent_process),
        stranger.try_wait().unwrap().is_none(),
    );
    let _ = stranger.kill();
    let _ = stranger.wait();
    assert_eq!(
        went_on,
        (true, true),
        "the kept agent and the stranger go on"
    );
    assert_eq!(
        left,
        Vec::<&str>::new(),
        "left running after the node ended"
    );
}

#[test]
fn a_stopped_nodes_jobs_leave_nothing_running() {
    a_job_ends_with_its_node("t", false, |rig, _, _| {
        let mut node = rig.node.take().unwrap();
        agora_platform::terminate_process(node.id()).unwrap();
        node.wait().unwrap();
    });
}

/// The kill leaves the two that the watcher's one `SIGTERM` does not end; the next node ends them. On Linux a node that another test
/// program starts in between ends a dead node's job scope first ([`agora_platform::end_orphan_job_scopes`]): then fewer are left to see
/// and the case is played again, so a pass always means the two were left and then gone.
fn a_killed_nodes_job_ends(tags: [&str; 3], no_scopes: bool, jobs_off: bool) {
    let shared = cfg!(target_os = "linux") && !no_scopes;
    for tag in tags {
        let mut seen = true;
        a_killed_nodes_job_ends_once(tag, no_scopes, jobs_off, |runs| {
            // Fewer than the two: another node's sweep was faster, or is half way. More than the two is never its doing.
            let fewer = !runs[0] && !runs[1] && runs != [false, false, true, true];
            seen = !(shared && fewer);
            if seen {
                assert_eq!(runs, [false, false, true, true], "what the kill left");
            }
        });
        if seen {
            return;
        }
    }
    panic!("three times fewer than two were left after the kill: another node was faster each time, or the kill now ends more");
}

fn a_killed_nodes_job_ends_once(
    tag: &str,
    no_scopes: bool,
    jobs_off: bool,
    mut left: impl FnMut(&[bool]),
) {
    a_job_ends_with_its_node(tag, no_scopes, |rig, last, started| {
        #[cfg(target_os = "linux")]
        if no_scopes {
            let cgroup = std::fs::read_to_string(format!("/proc/{}/cgroup", started[0].pid));
            assert!(
                !cgroup.unwrap().contains("agora-job-"),
                "the job has a scope"
            );
        }
        rig.kill_node(last);
        std::thread::sleep(Duration::from_secs(2));
        let runs: Vec<bool> = started
            .iter()
            .map(agora_platform::process_still_running)
            .collect();
        left(&runs);
        if jobs_off {
            std::fs::write(rig.dir.join("home/data/policy"), "jobs = off\n").unwrap();
        }
        rig.start_node();
    });
}

#[test]
fn a_killed_nodes_jobs_leave_nothing_running_once_a_node_starts() {
    a_killed_nodes_job_ends(["k", "l", "m"], false, false);
}

/// On Linux the job's scope is swept by the next node too: here there is none, so only what the node kept says what was the job's.
#[cfg(target_os = "linux")]
#[test]
fn a_killed_nodes_jobs_leave_nothing_running_without_a_scope() {
    a_killed_nodes_job_ends(["n", "o", "p"], true, false);
}

/// t-13894: the owner turned jobs off before the next node starts: that node runs none, but what the killed one left still ends.
#[test]
fn a_killed_nodes_jobs_end_although_jobs_are_off_by_then() {
    a_killed_nodes_job_ends(["q", "r", "s"], false, true);
}
