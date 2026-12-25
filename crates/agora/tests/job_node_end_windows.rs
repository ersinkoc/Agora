//! ADR-0197 on Windows. The test runner can itself be in a job that forbids a breakaway,
//! so start a real terminal holder explicitly, as hold.rs does. Otherwise losing the fake agent
//! with its node could be mistaken for a job killing an unrelated process.
//! Stop asks the node's stop event through terminate_process. Kill uses Child::kill directly.
//! Windows reports exit code 1 for both, so the exit status alone cannot distinguish the two.
//! The node gets a private home and a fresh checkout. Only stand-ins run as jobs.
//! Each case has its own node. Bench jobs run alone and need no spare-memory reading.
//! Only the full memory test needs the node's test-class reserve. Run it with
//! `cargo test -p agora --test job_node_end_windows memory_limit_ends -- --ignored`.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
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

/// The process whose id `file` holds, once it holds one.
fn named(file: &Path) -> Option<ProcessIdentity> {
    let pid = std::fs::read_to_string(file).ok()?.trim().parse().ok()?;
    agora_platform::process_identity(pid).ok()
}

struct Rig {
    dir: PathBuf,
    node: Option<Child>,
    holder: Option<Child>,
    /// Every process the test must not leave, by pid and start time.
    left: Vec<ProcessIdentity>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Some(mut node) = self.node.take() {
            let _ = node.kill();
            let _ = node.wait();
        }
        for p in &self.left {
            let _ = agora_platform::kill_process_if_same(p);
        }
        if let Some(mut holder) = self.holder.take() {
            let _ = holder.kill();
            let _ = holder.wait();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    fn scratch(tag: &str) -> Self {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("agora-jw-{}-{tag}-{nonce}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        Self {
            dir,
            node: None,
            holder: None,
            left: Vec::new(),
        }
    }

    fn new(tag: &str) -> Self {
        let mut rig = Self::scratch(tag);
        let dir = &rig.dir;
        let policy = format!("jobs = on\njobs.memory.test = {CAP_MIB}M\n");
        let (home, repo) = (dir.join("home"), dir.join("demo"));
        std::fs::create_dir_all(home.join("manifests")).unwrap();
        fake_agent_bin::hide_installed_host(&home, &home.join("manifests"));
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
        std::fs::write(home.join("data/policy"), policy).unwrap();
        // The node's role lock names this process, its parent, as the front door's supervisor: so it runs its agents in the holder.
        agora_platform::ensure_private_dir(&home.join("run")).unwrap();
        let me = std::process::id();
        let start = agora_platform::process_start_time(me).unwrap();
        std::fs::write(home.join("run/node.lock"), format!("{me} {start} test\n")).unwrap();
        let holder = Command::new(AGORA)
            .args(["hold", "--home"])
            .arg(&home)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        rig.holder = Some(holder);
        wait("holder", || {
            assert!(rig.holder.as_mut().unwrap().try_wait().unwrap().is_none());
            home.join("run/hold.pid").exists().then_some(())
        });
        rig.start_node();
        rig
    }

    fn wait_for_tree(&mut self) -> Vec<ProcessIdentity> {
        let mut started = Vec::new();
        for name in ["job", "plain", "detached"] {
            let child = wait(name, || named(&self.dir.join(name)));
            self.left.push(child.clone());
            started.push(child);
        }
        assert!(started.iter().all(agora_platform::process_still_running));
        started
    }

    fn start_node(&mut self) {
        let home = self.dir.join("home");
        let repo = self.dir.join("demo");
        self.node = Some(
            Command::new(AGORA)
                .args(["node", "run", "--project"])
                .arg(&repo)
                .env("AGORA_HOME", &home)
                .stdout(Stdio::null())
                .stderr(Stdio::from(
                    std::fs::File::create(self.dir.join("node.log")).unwrap(),
                ))
                .spawn()
                .expect("start node"),
        );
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

    /// Use the fake agent’s own socket once the node has checked the machine and offers jobs.
    fn tool(&self, agent: &str, name: &str, args: Value) -> Value {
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
            // Once submitted, a missing reply must fail the test, not submit a second job.
            let told = rpc("tools/call", json!({"name": name, "arguments": args}))
                .expect("job tool reply");
            assert_eq!(told["result"]["isError"], false, "{told}");
            Some(
                serde_json::from_str(told["result"]["content"][0]["text"].as_str().unwrap())
                    .unwrap(),
            )
        })
    }
}

const CAP_MIB: usize = 128;

fn stand_in(role: &str) -> Command {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--ignored", "--exact", role]);
    cmd
}

fn report(name: &str) -> PathBuf {
    let dir = PathBuf::from(std::env::var_os("JOB_TEST_DIR").unwrap());
    std::fs::write(dir.join(name), std::process::id().to_string()).unwrap();
    dir
}

#[test]
#[ignore = "stand-in launched only by the Windows job test"]
fn plain() {
    if std::env::var_os("JOB_TEST_DIR").is_none() {
        return;
    }
    report("plain");
    std::thread::sleep(Duration::from_secs(120));
}

#[test]
#[ignore = "stand-in launched only by the Windows job test"]
fn detached() {
    if std::env::var_os("JOB_TEST_DIR").is_none() {
        return;
    }
    report("detached");
    std::thread::sleep(Duration::from_secs(120));
}

#[test]
#[ignore = "stand-in launched only by the Windows job test"]
fn job() {
    if std::env::var_os("JOB_TEST_DIR").is_none() {
        return;
    }
    let dir = report("job");
    // Run START in the test's own scratch directory, with no interpolated shell arguments.
    let mut start = Command::new("cmd.exe");
    let exe = std::env::current_exe().unwrap();
    start.current_dir(exe.parent().unwrap()).args([
        "/d",
        "/c",
        "start",
        "/b",
        exe.file_name().unwrap().to_str().unwrap(),
        "--ignored",
        "--exact",
        "plain",
    ]);
    assert!(agora_platform::no_console_window(&mut start)
        .status()
        .unwrap()
        .success());
    let detached =
        agora_platform::spawn_detached(&mut stand_in("detached"), &dir.join("child.log")).unwrap();
    assert!(
        detached.in_job,
        "the detached child must still belong to the job"
    );
    let deadline = Instant::now() + Duration::from_secs(120);
    while Instant::now() < deadline {
        if dir.join("allocate").exists() {
            // Windows denies the allocation. A program that gets the error exits unsuccessfully.
            let mut bytes = Vec::<u8>::new();
            if bytes.try_reserve_exact((CAP_MIB * 2) << 20).is_err() {
                std::fs::write(dir.join("denied"), "yes").unwrap();
                std::process::exit(7);
            }
            panic!("allocation above the job cap succeeded");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[derive(Clone, Copy, Debug)]
enum End {
    Timeout,
    Cancel,
    Memory,
    Stop,
    Kill,
}

fn exercise(end: End) {
    let mut rig = Rig::new(&format!("{end:?}"));
    let (agent, kept) = rig.agent();
    wait("holder has the agent", || {
        let info = std::fs::read_to_string(rig.dir.join("home/run/hold.pid")).ok()?;
        (info.split_whitespace().nth(2) == Some("1")).then_some(())
    });
    let exe = std::env::current_exe().unwrap();

    let mut outsider = stand_in("plain");
    let other = rig.dir.join("other");
    std::fs::create_dir(&other).unwrap();
    outsider.env("JOB_TEST_DIR", &other).stdout(Stdio::null());
    let mut stranger = agora_platform::no_console_window(&mut outsider)
        .spawn()
        .unwrap();
    let unrelated = wait("stranger", || named(&other.join("plain")));
    rig.left.push(unrelated.clone());
    let timeout = if matches!(end, End::Timeout) { 15 } else { 90 };
    let class = if matches!(end, End::Memory) {
        "test"
    } else {
        "bench"
    };
    let submitted = rig.tool(
        &agent,
        "job_submit",
        json!({
            "argv":[exe,"--ignored","--exact","job"],"class":class,"note":"Windows job",
            "env":{"JOB_TEST_DIR":rig.dir},"timeout_s":timeout
        }),
    );
    let id = submitted["job_id"].as_str().unwrap();
    let started = rig.wait_for_tree();
    let args = json!({"job_id":id});
    assert_eq!(
        rig.tool(&agent, "job_status", args.clone())["jobs"][0]["state"],
        "running"
    );
    match end {
        End::Stop | End::Kill => {
            let node = rig.node.as_mut().unwrap();
            if matches!(end, End::Kill) {
                node.kill().unwrap();
            } else {
                agora_platform::terminate_process(node.id()).unwrap();
            }
            let status = wait("node exit", || node.try_wait().unwrap());
            // The Windows stop event and Child::kill both end the node with code 1.
            assert_eq!(status.code(), Some(1));
        }
        _ => {
            if matches!(end, End::Cancel) {
                assert_eq!(rig.tool(&agent, "job_cancel", args)["ok"], true);
            }
            if matches!(end, End::Memory) {
                std::fs::write(rig.dir.join("allocate"), "go").unwrap();
            }
            let state = rig.tool(&agent, "job_wait", json!({"job_id":id,"timeout_s":25}));
            assert_eq!(
                state["state"],
                if matches!(end, End::Cancel) {
                    "cancelled"
                } else {
                    "ended"
                },
                "{state}"
            );
            if matches!(end, End::Timeout) {
                assert!(state["duration_ms"].as_u64().unwrap() >= timeout * 1000);
            }
            if matches!(end, End::Memory) {
                assert!(rig.dir.join("denied").exists());
            }
            assert!(rig.node.as_mut().unwrap().try_wait().unwrap().is_none());
        }
    }
    assert_tree_gone(started, end);
    let continued = agora_platform::process_still_running(&kept)
        && agora_platform::process_still_running(&unrelated);
    let _ = stranger.kill();
    let _ = stranger.wait();
    assert!(
        continued,
        "the agent and unrelated process must survive {end:?}"
    );
}

fn assert_tree_gone(started: Vec<ProcessIdentity>, end: End) {
    let deadline = Instant::now() + GONE_WITHIN;
    while started.iter().any(agora_platform::process_still_running) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    for process in started {
        assert!(
            !agora_platform::process_still_running(&process),
            "{end:?} left {process:?}"
        );
    }
}

#[test]
fn cancel_ends_the_job_tree() {
    exercise(End::Cancel)
}
#[test]
fn timeout_ends_the_job_tree() {
    exercise(End::Timeout)
}
#[test]
#[ignore = "needs 6 GiB available memory: the node admits capped test jobs only above that reserve"]
fn memory_limit_ends_the_failed_jobs_tree() {
    exercise(End::Memory)
}
#[test]
fn stopping_the_node_ends_the_job_tree() {
    exercise(End::Stop)
}
#[test]
fn killing_the_node_ends_the_job_tree() {
    exercise(End::Kill)
}

#[test]
fn the_same_held_agent_can_submit_a_job_after_a_node_restart() {
    let mut rig = Rig::new("restart");
    let (agent, kept) = rig.agent();
    let run = |r: &Rig| {
        let submitted = r.tool(
            &agent,
            "job_submit",
            json!({
                "argv":["cmd.exe","/d","/c","exit","0"],"class":"bench","timeout_s":30
            }),
        );
        let id = submitted["job_id"].as_str().unwrap();
        let state = r.tool(&agent, "job_wait", json!({"job_id":id,"timeout_s":25}));
        assert_eq!(state["job_id"], id);
        assert_eq!(state["exit"], 0, "{state}");
        assert!(agora_platform::process_still_running(&kept));
        id.to_owned()
    };
    let first = run(&rig);
    let node = rig.node.as_mut().unwrap();
    agora_platform::terminate_process(node.id()).unwrap();
    wait("node exit", || node.try_wait().unwrap());
    assert!(agora_platform::process_still_running(&kept));
    rig.start_node();
    assert_ne!(first, run(&rig));
}

/// Exercise the same three processes under the real Windows job cap even on hosts where the
/// node would queue a test job indefinitely. Only admission is outside this test.
#[test]
fn the_runner_enforces_the_cap_on_the_whole_tree() {
    use agora_node::jobs::{
        run::{run, Job, Place},
        Class, Ended,
    };
    use std::sync::atomic::AtomicBool;

    let mut rig = Rig::scratch("runner");
    let dir = rig.dir.clone();
    let cap = (CAP_MIB as u64) << 20;
    let job = Job {
        argv: vec![
            std::env::current_exe().unwrap().display().to_string(),
            "--ignored".into(),
            "--exact".into(),
            "job".into(),
        ],
        dir: String::new(),
        class: Class::Test,
        timeout: Duration::from_secs(60),
        env: vec![
            ("JOB_TEST_DIR".into(), dir.display().to_string()),
            ("SystemRoot".into(), std::env::var("SystemRoot").unwrap()),
        ],
    };
    let log = std::fs::File::create(dir.join("job.log")).unwrap();
    let (out, started) = std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            let place = Place {
                checkout: &dir,
                sandbox: None,
                target_dir: None,
                memory_cap: Some(cap),
                memory_watch: None,
                makes_scope: false,
                scope_name: "windows-job-test".into(),
                on_first: None,
                on_alive: None,
                on_used: None,
            };
            run(&job, &place, log, &str::to_owned, &AtomicBool::new(false))
        });
        let started = rig.wait_for_tree();
        std::fs::write(dir.join("allocate"), "go").unwrap();
        (worker.join().unwrap(), started)
    });
    assert_eq!(out.memory_cap_bytes, Some(cap), "{out:?}");
    assert_eq!(out.ended, Ended::MemoryCap, "{out:?}");
    assert!(dir.join("denied").exists());
    assert_tree_gone(started, End::Memory);
}
