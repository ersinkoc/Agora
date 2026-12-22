//! ADR-0197 Amendment A (t-12772): a confined agent's job on Linux runs in a scope the node makes for it, as any other agent's. A real
//! `agora node run` runs jobs of `agora-fake-agent`, confined to its checkout and submitted through its own mesh socket: the class's cap
//! is in force from the job's first step, what left the job's tree ends with the job on every end, a job over its cap is ended there, and
//! where the scope is refused nothing of the job runs.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use agora_node::control::Client;
use agora_platform::ProcessIdentity;
use agora_protocol::v1::{self, command_request::Command as Cmd};
use serde_json::{json, Value};

const CAP: u64 = 256 << 20;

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

/// The user bus the node finds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bus {
    Real,
    /// None there, beside a `systemd-run` that works until the test makes the file `no-manager`.
    Gone,
    /// One that never answers whole, beside such a `systemd-run`.
    Silent,
}

struct Rig {
    dir: PathBuf,
    node: Child,
    agent: String,
    /// What a job started, ended here whatever the test found.
    left: std::cell::RefCell<Vec<ProcessIdentity>>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = agora_platform::terminate_process(self.node.id());
        let _ = self.node.wait();
        if std::thread::panicking() {
            let log = std::fs::read_to_string(self.dir.join("node.log"));
            eprintln!("{}", log.unwrap_or_default());
        }
        for p in self.left.borrow().iter() {
            if agora_platform::process_still_running(p) {
                let _ = agora_platform::terminate_process(p.pid);
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    /// `None` where this machine has no scopes or cannot confine.
    fn new(tag: &str, bus: Bus) -> Option<Self> {
        if !agora_platform::sandbox_supported() || !agora_platform::own_scopes_now() {
            eprintln!("skipped: no confinement or no user service manager on this machine");
            return None;
        }
        // Outside the system temp folder, which every agent may write: a node there refuses a confined start (threat model T16).
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("agora-cjs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (home, repo) = (dir.join("home"), dir.join("demo"));
        for d in ["home/manifests", "home/data", "demo", "s/r", "bin", "out"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["commit", "-q", "--allow-empty", "-m", "init"][..],
        ] {
            let ok = Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
                .args(args)
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        }
        let program = dir.join("bin/agora-fake-agent");
        std::fs::copy(fake_agent_bin::path_buf(), &program).unwrap();
        let launch = serde_json::to_string(&[
            program.to_str().unwrap(),
            "--probe-directory", // stays until it is ended
            dir.join("out/probe-{pid}.json").to_str().unwrap(),
            "--relay",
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
        std::fs::write(
            home.join("data/policy"),
            format!(
                "jobs = on\njobs.uncapped = on\njobs.memory.browser = 256M\nsandbox = worktree\nsandbox.read = {}\nsandbox.write = {}, {}\n",
                dir.join("bin").display(),
                dir.join("s/r").display(),
                dir.join("out").display()
            ),
        )
        .unwrap();
        let mut cmd = Command::new(AGORA);
        if bus != Bus::Real {
            let shim = dir.join("shim");
            std::fs::create_dir(&shim).unwrap();
            let run = shim.join("systemd-run");
            std::fs::write(
                &run,
                format!("#!/bin/sh\n[ ! -e '{}' ] || exit 1\nwhile [ \"$1\" != -- ]; do shift; done\nshift\nexec \"$@\"\n", dir.join("no-manager").display()),
            )
            .unwrap();
            std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
            let path = std::env::var("PATH").unwrap();
            cmd.env("PATH", format!("{}:{path}", shim.display())).env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}", dir.join("s/bus").display()),
            );
            if bus == Bus::Silent {
                // Takes every connection, says one byte a second and never a whole word.
                let l = std::os::unix::net::UnixListener::bind(dir.join("s/bus")).unwrap();
                std::thread::spawn(move || {
                    for c in l.incoming().map_while(Result::ok) {
                        std::thread::spawn(move || {
                            let mut c = c;
                            while c.write_all(b"O").is_ok() {
                                std::thread::sleep(Duration::from_secs(1));
                            }
                        });
                    }
                });
            }
        }
        let node = cmd
            .args(["node", "run", "--project"])
            .arg(&repo)
            .arg("--socket")
            .arg(dir.join("s/n.sock"))
            .env("AGORA_HOME", &home)
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(dir.join("node.log")).unwrap())
            .spawn()
            .unwrap();
        let mut rig = Self {
            dir,
            node,
            agent: String::new(),
            left: Default::default(),
        };
        // The socket is there a moment before its token, and a connection without it may start nothing.
        let mut c = wait("the node's control socket", || {
            std::fs::metadata(rig.dir.join("s/n.sock.token")).ok()?;
            Client::connect(&rig.dir.join("s/n.sock")).ok()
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
        rig.agent = s.agent_id;
        Some(rig)
    }

    /// Calls one of the agent's tools on a connection of its own; `None` while the node does not offer it.
    fn tool(&self, name: &str, args: &Value) -> Option<Value> {
        let path = self.dir.join(format!("s/r/{}.sock", self.agent));
        let mut w = agora_platform::local_connect(&path).ok()?;
        w.set_read_timeout(Some(Duration::from_secs(90))).ok()?;
        let mut r = BufReader::new(w.try_clone().ok()?);
        let mut rpc = |id: u8, method: &str, params: Value| -> Option<Value> {
            let ask = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
            writeln!(w, "{ask}").ok()?;
            let mut s = String::new();
            r.read_line(&mut s).ok()?;
            serde_json::from_str(&s).ok()
        };
        rpc(1, "initialize", json!({"protocolVersion": "2025-06-18"}))?;
        let tools = rpc(2, "tools/list", json!({}))?;
        let offered = tools["result"]["tools"].as_array()?;
        offered.iter().find(|t| t["name"] == name)?;
        let told = rpc(3, "tools/call", json!({"name": name, "arguments": args}))?;
        assert_eq!(told["result"]["isError"], false, "{name}: {told}");
        serde_json::from_str(told["result"]["content"][0]["text"].as_str()?).ok()
    }

    /// Submits `script`, started in the test's `out` folder, as a job capped at [`CAP`]; its id.
    fn submit(&self, script: &str, timeout_s: u32) -> String {
        let script = format!("cd '{}'; {script}", self.dir.join("out").display());
        let args = json!({"argv": ["/bin/bash", "-c", script], "class": "browser", "note": "scope", "timeout_s": timeout_s});
        let told = wait("the job tools", || self.tool("job_submit", &args));
        told["job_id"].as_str().unwrap().to_owned()
    }

    fn end_of(&self, job: &str) -> Value {
        self.tool("job_wait", &json!({"job_id": job, "timeout_s": 80}))
            .unwrap()
    }

    /// The process that wrote its number into `out/<name>`.
    fn named(&self, name: &str) -> ProcessIdentity {
        let p = wait(name, || {
            let pid = std::fs::read_to_string(self.dir.join("out").join(name)).ok()?;
            agora_platform::process_identity(pid.trim().parse().ok()?).ok()
        });
        self.left.borrow_mut().push(p.clone());
        p
    }
}

impl Rig {
    /// No unit of this node's jobs is left with the user manager, a failed one included (their names end in the node's process id).
    fn left_no_unit(&self) {
        let out = Command::new("systemctl")
            .args(["--user", "list-units", "--all", "--plain", "--no-legend"])
            .arg(format!("agora-job-*-{}.scope", self.node.id()))
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "", "left behind");
    }
}

/// The cap of the job scope process `pid` runs in.
fn cap_of(pid: u32) -> Option<u64> {
    let cgroup = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let path = cgroup.trim().strip_prefix("0::/")?;
    path.rsplit('/').next()?.strip_prefix("agora-job-")?;
    let max = std::fs::read_to_string(format!("/sys/fs/cgroup/{path}/memory.max")).ok()?;
    max.trim().parse().ok()
}

#[test]
fn a_confined_jobs_cap_is_in_force_and_what_left_its_tree_ends_with_it() {
    let Some(rig) = Rig::new("ends", Bus::Real) else {
        return;
    };
    let mut found = Vec::new();
    for (end, timeout_s) in [("itself", 120), ("time limit", 6), ("cancel", 120)] {
        let tag = end.replace(' ', "-");
        // `away`: a session of its own, its parent gone.
        let job = rig.submit(
            &format!(
                "setsid -f bash -c 'echo $$ > {tag}.new; mv {tag}.new {tag}.away; sleep 300; :'; until [ -e {tag}.go ]; do sleep 0.1; done"
            ),
            timeout_s,
        );
        let away = rig.named(&format!("{tag}.away"));
        let cap = cap_of(away.pid);
        match end {
            "itself" => std::fs::write(rig.dir.join(format!("out/{tag}.go")), "").unwrap(),
            "cancel" => {
                rig.tool("job_cancel", &json!({"job_id": job})).unwrap();
            }
            _ => {}
        }
        rig.end_of(&job);
        let until = Instant::now() + Duration::from_secs(10);
        while agora_platform::process_still_running(&away) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        found.push((end, cap, agora_platform::process_still_running(&away)));
        rig.left_no_unit();
    }
    assert_eq!(
        found,
        [
            ("itself", Some(CAP), false),
            ("time limit", Some(CAP), false),
            ("cancel", Some(CAP), false)
        ],
        "(how it ended, the cap in force, still running)"
    );
}

#[test]
fn a_confined_job_over_its_cap_is_ended_there() {
    let Some(rig) = Rig::new("over", Bus::Real) else {
        return;
    };
    // Holds 400 MB in one process.
    let job = rig.submit(
        "touch ran; head -c 400000000 /dev/zero | tail -c 390000000 > /dev/null; exit ${PIPESTATUS[1]}",
        60,
    );
    let end = rig.end_of(&job);
    assert!(rig.dir.join("out/ran").exists(), "{end}");
    assert_eq!(end["state"], "ended", "not told as ended at its cap: {end}");
    assert!(end["exit"].is_null(), "{end}");
    let peak = end["memory_peak_bytes"].as_u64().unwrap();
    assert!(peak <= CAP, "{end}");
}

/// The user manager goes away while the node lives: the job that finds it gone is refused, and the ones after it run without a scope, as
/// on a machine that never had one (`jobs.uncapped = on` here), never refused until the node starts again.
#[test]
fn a_confined_job_whose_scope_is_refused_never_runs_and_later_ones_find_the_manager_gone() {
    let Some(rig) = Rig::new("refused", Bus::Gone) else {
        return;
    };
    let job = rig.submit("touch ran", 60);
    let end = rig.end_of(&job);
    assert_eq!(end["state"], "ended", "{end}");
    assert!(end["exit"].is_null(), "{end}");
    assert!(!rig.dir.join("out/ran").exists(), "it ran: {end}");
    rig.left_no_unit();

    // `systemd-run` still answered then, so the node's look said yes again; from now on it fails as the bus does.
    std::fs::write(rig.dir.join("no-manager"), "").unwrap();
    let end = wait("a job that runs again", || {
        let job = rig.submit("cat /proc/self/cgroup > later", 60);
        let end = rig.end_of(&job);
        (end["state"] == "done").then_some(end)
    });
    assert_eq!(end["exit"], 0, "{end}");
    assert!(
        end["memory_peak_bytes"].is_null(),
        "no scope's figures: {end}"
    );
    let cgroup = std::fs::read_to_string(rig.dir.join("out/later")).unwrap();
    assert!(!cgroup.contains("agora-job-"), "{cgroup}");
}

/// A bus that answers a little at a time holds a job no longer than the scope may take, and a cancel in that time is told as one.
#[test]
fn a_cancel_while_the_scope_is_being_made_ends_the_job_before_it_runs() {
    let Some(rig) = Rig::new("silent", Bus::Silent) else {
        return;
    };
    let job = rig.submit("touch ran", 60);
    wait("the job running", || {
        let now = rig.tool("job_status", &json!({"job_id": job}))?;
        now.to_string().contains("\"running\"").then_some(())
    });
    let asked = Instant::now();
    rig.tool("job_cancel", &json!({"job_id": job})).unwrap();
    let end = rig.end_of(&job);
    assert_eq!(end["state"], "cancelled", "{end}");
    assert!(
        asked.elapsed() < Duration::from_secs(12),
        "held {:?}",
        asked.elapsed()
    );
    assert!(!rig.dir.join("out/ran").exists(), "it ran: {end}");
    rig.left_no_unit();
}
