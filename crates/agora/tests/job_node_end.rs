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
#[path = "support/login_stand_in.rs"]
mod login_stand_in;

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
            for name in ["node.log", "home/data/jobs/queue.json", "up.log"] {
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
            // The job's own line comes first: its first process's pid, its start, the moment.
            let at: u64 = text.lines().next()?.split(' ').nth(2)?.parse().ok()?;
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

/// t-15627: a job's child that made a session of its own is below the job only while its parent lives. Where no scope holds the job, the
/// killed node had kept it, so the next one ends it; the supervisor of another Agora, which the job started the same way, goes on, and nothing is
/// touched while the job's own node lives, whatever else starts beside it.
#[test]
fn a_killed_nodes_job_leaves_no_session_of_its_own() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::HOLDER_BUILT {
        return;
    }
    let mut rig = Rig::new("a", true);
    let (agent, agent_process) = rig.agent();
    // Two other homes: one Agora started by its name, one by its second name.
    let second_name = rig.dir.join(agora_platform::SECOND_NAME);
    // A file of that name where it can be: macOS names a process started through a symlink by the file it leads to, Linux by the link.
    if std::fs::hard_link(AGORA, &second_name).is_err() {
        std::os::unix::fs::symlink(AGORA, &second_name).unwrap();
    }
    let others = [
        (rig.dir.join("other"), PathBuf::from(AGORA)),
        (rig.dir.join("other2"), second_name),
    ];
    for (home, _) in &others {
        std::fs::create_dir_all(home.join("manifests")).unwrap();
        fake_agent_bin::hide_installed_host(home, &home.join("manifests"));
        std::fs::write(
            home.join("machine.toml"),
            "roles = [\"node\"]\nui = \"none\"\nnode_projects = []\n",
        )
        .unwrap();
    }
    let env: String = login_stand_in::env()
        .iter()
        .map(|(k, v)| format!("{k}='{}' ", v.display()))
        .collect();
    let start: String = others
        .iter()
        .map(|(home, program)| {
            format!(
                "own env {env} AGORA_HOME='{}' '{}' supervise node >> up.log 2>&1 & ",
                home.display(),
                program.display()
            )
        })
        .collect();
    // `gone` ends a while after `apart` made its session, so a look finds it below the job and later ones do not.
    std::fs::write(
        rig.dir.join("job.sh"),
        format!(
            "cd '{dir}'; echo $$ > job\n\
             own() {{ if command -v setsid >/dev/null; then exec setsid \"$@\"; \
             else exec perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' \"$@\"; fi; }}\n\
             ( own sleep 300 & echo $! > apart; \
             {start} sleep 6; echo > gone ) &\n\
             wait; sleep 300\n",
            dir = rig.dir.display(),
        ),
    )
    .unwrap();
    rig.submit(
        &agent,
        &format!("exec /bin/sh '{}'", rig.dir.join("job.sh").display()),
    );
    let apart = wait("apart", || named(&rig.dir.join("apart"), "sleep"));
    rig.left.push(apart.clone());
    wait("its parent's end", || {
        rig.dir.join("gone").exists().then_some(())
    });
    let supervisors = others.each_ref().map(|(home, _)| {
        wait("the other homes' supervisors", || {
            let text = std::fs::read_to_string(home.join("run/node.lock")).ok()?;
            agora_platform::process_identity(text.split(' ').next()?.parse().ok()?).ok()
        })
    });
    rig.left.extend(supervisors.iter().cloned());
    let runs = agora_platform::process_still_running;

    // A second node on this home is refused, and ends nothing of the first one's job.
    // It names `agora down` for this home's own service only: for a folder asked for by name that command stops nothing.
    let data = rig.dir.join("home/data");
    let socket = rig.dir.join("home/other.sock");
    for (named, says_down) in [
        (None, true),
        (Some(("--data", &data)), false),
        (Some(("--socket", &socket)), false),
    ] {
        let mut second = Command::new(AGORA);
        second.args(["node", "run", "--project"]);
        second.arg(rig.dir.join("demo"));
        if let Some((word, path)) = named {
            second.arg(word).arg(path);
        }
        let second = second
            .env("AGORA_HOME", rig.dir.join("home"))
            .env("AGORA_LANG", "en")
            .output()
            .unwrap();
        assert!(!second.status.success());
        let said = String::from_utf8_lossy(&second.stderr);
        assert!(said.contains("already runs on the data folder"), "{said}");
        assert_eq!(said.contains("`agora down`"), says_down, "{said}");
    }
    assert!(
        runs(&apart) && supervisors.iter().all(runs),
        "touched beside its node"
    );

    let job = wait("job", || named(&rig.dir.join("job"), ""));
    rig.kill_node(agora_platform::process_clock().unwrap());
    wait("the job's end", || (!runs(&job)).then_some(()));
    assert!(runs(&apart), "the kill reaches it by itself now");
    rig.start_node();
    let until = Instant::now() + GONE_WITHIN;
    while runs(&apart) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    let left = runs(&apart);
    // Longer than the next node takes over what it finds.
    std::thread::sleep(Duration::from_secs(1));
    let went_on = (runs(&agent_process), supervisors.each_ref().map(runs));
    let down = others.each_ref().map(|(home, _)| {
        Command::new(AGORA)
            .args(["down", "--agents"])
            .env("AGORA_HOME", home)
            .envs(login_stand_in::env())
            .output()
            .unwrap()
    });
    assert_eq!(
        went_on,
        (true, [true, true]),
        "the kept agent and the other Agoras"
    );
    assert!(down.iter().all(|d| d.status.success()), "{down:?}");
    assert!(!left, "its session ran on after the next node started");
}
