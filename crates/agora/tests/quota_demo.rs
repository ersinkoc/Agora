//! ADR-0156 slice 2's acceptance demonstration (t-2155; the ADR's "Acceptance flow", steps 1 to 7) with real processes in scratch
//! homes: a hub, four machines (`mach-a` to `mach-d`) each running `agora node run` on its own clone of one portable project P, and fake
//! agents that report plan limits through the real `agora agent statusline` (the node gives the kind its settings file; the fake agent
//! runs its status line command as Claude Code does). The owner's group words and P's settings are set with `agora quota group` and
//! `agora quota project`, signed by the owner's terminal key; the project's view and advice are read with `agora quota show` and
//! `agora task advice`, and the agents' own tools (`quota_status`, `task_route_advice`, `inbox`) are called on their mesh sockets through
//! the fake agent's relay (ADR-0158). Nothing reaches a real account: the accounts are the node's own named accounts (ADR-0134) of a
//! fake kind, with made-up labels.
//!
//! As built (ADR-0156 note 15, and `agora_node::quota_routes::DEFAULT_LOGIN`), a default-login reading is `mixed`, so the runs that
//! count for a group are launched with named accounts the owner mapped, and D's reading is its machine's own entry `mach-d/fake-cc`.
//! There is no clock to move: step 4's five hours are C's kind's own short window (`minutes:4`, the same rule as `quota_view::state`,
//! whose boundary is unit-tested), and step 5's reset is a reset time a few minutes ahead. The hub looks at the routes every 60 s and
//! tells a route's change at most once in 5 minutes (`NOTICE_EVERY_MS`), so the run takes about 12 minutes.
//!
//! `#[ignore]`d; run it by itself under a scratch `TMPDIR` (never `/tmp`), or with `scripts/demo-quota-routes.sh`:
//! `TMPDIR=$HOME/.cache/agt-tests-demo cargo test -p agora --test quota_demo -- --ignored --nocapture`.
//! It prints what each step showed; every process is its own child, started from a scratch home and ended by its handle.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agora_hub::store::EventStore;
use serde_json::{json, Value};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");
const KIND: &str = "fake-cc";
/// What the fake runs report (fractional, so a scan cannot mistake a port or a time for one).
const PERCENTS: [&str; 7] = ["96.37", "100", "40.73", "45.21", "10.58", "30.44", "20.66"];

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn now_ms() -> u64 {
    u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

/// What the run showed: printed as it goes, and every project-facing answer kept for step 7's scan.
#[derive(Default)]
struct Log {
    /// `(what, text)`: every answer the project's agents and members get (CLI view and advice, tool results, notices).
    surfaces: Vec<(String, String)>,
    started: Option<Instant>,
}

impl Log {
    fn stamp(&mut self) -> String {
        let s = self.started.get_or_insert_with(Instant::now).elapsed();
        format!("[{:>4}s]", s.as_secs())
    }
    fn step(&mut self, s: &str) {
        let t = self.stamp();
        println!("\n{t} ===== {s}");
    }
    fn note(&mut self, s: &str) {
        let t = self.stamp();
        println!("{t} {s}");
    }
    fn surface(&mut self, what: &str, text: &str) {
        let t = self.stamp();
        println!("{t} --- {what}\n{}", text.trim_end());
        self.surfaces.push((what.to_string(), text.to_string()));
    }
    fn check(&mut self, ok: bool, what: &str, detail: &dyn std::fmt::Display) {
        assert!(ok, "{what}: {detail}");
        let t = self.stamp();
        println!("{t} PASS: {what}");
    }
}

struct Rig {
    root: PathBuf,
    user: PathBuf,
    owner: PathBuf,
    hub_dir: PathBuf,
    port: String,
    logs: PathBuf,
}

impl Rig {
    fn cmd(&self, home: &Path, args: &[&str]) -> Command {
        let mut c = Command::new(AGORA);
        c.args(args)
            .env("AGORA_HOME", home)
            .env("AGORA_LANG", "en")
            .env("HOME", &self.user)
            .env("XDG_CONFIG_HOME", self.user.join(".config"))
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com");
        c
    }
    fn run(&self, home: &Path, args: &[&str]) -> (i32, String) {
        let out = self.cmd(home, args).output().unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned()
                + &String::from_utf8_lossy(&out.stderr),
        )
    }
    fn ok(&self, home: &Path, args: &[&str]) -> String {
        let (code, text) = self.run(home, args);
        assert_eq!(code, 0, "agora {args:?}: {text}");
        text
    }
    /// An owner's command on the hub's machine (its folder's token, the terminal key).
    fn owner(&self, args: &[&str]) -> (i32, String) {
        let hub_dir = self.hub_dir.to_string_lossy().into_owned();
        self.run(&self.owner, &[args, &["--hub-dir", &hub_dir]].concat())
    }
    fn log_file(&self, name: &str) -> File {
        File::options()
            .create(true)
            .append(true)
            .open(self.logs.join(name))
            .unwrap()
    }
}

fn git(dir: &Path, args: &[&str]) {
    assert!(Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .stdout(Stdio::null())
        .status()
        .unwrap()
        .success());
}

/// A portable project's identity file (what `agora project init` writes), with an id of this run's own.
fn identity(dir: &Path, n: u64) -> String {
    let seed = now_ms() ^ (u64::from(std::process::id()) << 20) ^ n;
    let id = format!(
        "{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}",
        seed & 0xffff_ffff,
        (seed >> 32) & 0xffff,
        n & 0xfff,
        (seed >> 8) & 0xfff,
        seed & 0xffff_ffff_ffff
    );
    std::fs::write(
        dir.join(".agent-project.json"),
        format!("{{\n  \"project_id\": \"{id}\"\n}}\n"),
    )
    .unwrap();
    id
}

/// The newest encoded event in which `producer` told the hub a route reading for `route` (empty: the machine's own entry).
fn reading_at_hub(hub_dir: &Path, producer: &str, route: &str) -> Option<Vec<u8>> {
    let store = agora_hub::store::SqliteStore::open(&hub_dir.join("hub.db")).ok()?;
    let (mut after, mut found) = (0, None);
    loop {
        let page = store.events_after(after, 500).ok()?;
        if page.is_empty() {
            return found;
        }
        for e in &page {
            after = e.pos;
            let Ok(ev) =
                <agora_protocol::v1::Event as prost::Message>::decode(e.payload.as_slice())
            else {
                continue;
            };
            if let Some(agora_protocol::v1::event::Body::QuotaRouteObserved(q)) = &ev.body {
                if q.route == route && e.producer == producer {
                    found = Some(e.payload.clone());
                }
            }
        }
    }
}

fn wait(what: &str, within: Duration, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + within;
    while !ok() {
        assert!(Instant::now() < end, "{what} did not happen");
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// One machine: its home, its clones of P (one per agent that speaks on the mesh, so each has its own MCP file), its node.
struct Machine {
    id: &'static str,
    home: PathBuf,
    clones: Vec<PathBuf>,
    node: Option<Proc>,
}

/// The fake kind: a terminal agent with a status line (`[status_line]`, one window of `minutes`), named accounts and an MCP file it is given
/// (`--mcp-config`, as an agent started in a folder takes one) that the relay reads (`--relay-config`). The script it plays is `<home>/script.toml`, written before each start.
fn write_kind(home: &Path, minutes: u32) {
    let fake = fake_agent_bin::path();
    let script = home.join("script.toml").to_string_lossy().into_owned();
    let launch =
        serde_json::to_string(&[fake.as_str(), "--script", &script, "--relay-config"]).unwrap();
    std::fs::create_dir_all(home.join("manifests")).unwrap();
    fake_agent_bin::hide_installed_host(home, &home.join("manifests"));
    std::fs::write(
        home.join(format!("manifests/{KIND}.toml")),
        format!(
            "kind = \"{KIND}\"\ndisplay_name = \"Fake CC\"\nversion = \"1\"\nmin_engine = 10\n[process]\nlaunch = {launch}\n\
             [mcp]\nmethod = \"cli_flag\"\npath = \".mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\n\
             [status_line]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{settings_file}}\"]\n\
             config_dir_env = \"FAKE_CC_HOME\"\nuser_settings = \"settings.json\"\n\
             [[status_line.window]]\npercent = \"rate_limits.five_hour.used_percentage\"\nresets = \"rate_limits.five_hour.resets_at\"\n\
             minutes = {minutes}\n[accounts]\nconfig_dir_env = \"FAKE_CC_HOME\"\n\
             [[rules]]\nid = \"never\"\nstate = \"working\"\npriority = 1\nregion = \"bottom_lines(2)\"\ncontains = \"NEVER-ON-SCREEN\"\n"
        ),
    )
    .unwrap();
}

/// A script that reports `reports` (percent, reset in epoch seconds) one by one: each after a line typed into the agent.
fn write_script(home: &Path, reports: &[(&str, u64)]) {
    let mut s = String::from("[[frame]]\ntext = \"ready\"\ninput = true\n");
    for (i, (percent, resets)) in reports.iter().enumerate() {
        let input = format!(
            "{{\"session_id\":\"s\",\"cwd\":\"/w\",\"rate_limits\":{{\"five_hour\":{{\"used_percentage\":{percent},\"resets_at\":{resets}}}}}}}"
        );
        s += &format!(
            "[[frame]]\ntext = \"report {i}\"\nstatusline = {}\ninput = true\n",
            serde_json::to_string(&input).unwrap()
        );
    }
    s += "[[frame]]\ntext = \"done\"\ndelay_ms = 3600000\n";
    std::fs::write(home.join("script.toml"), s).unwrap();
}

/// A line-by-line MCP client on the relay socket of `agent` on the machine at `home` (`<home>/r/<agent>.sock`).
struct Mcp {
    stdin: agora_platform::LocalStream,
    out: BufReader<agora_platform::LocalStream>,
    next: u64,
}

impl Mcp {
    fn open(home: &Path, agent: &str) -> Mcp {
        let path = home.join("r").join(format!("{agent}.sock"));
        let end = Instant::now() + Duration::from_secs(30);
        let stream = loop {
            match agora_platform::local_connect(&path) {
                Ok(c) => break c,
                Err(e) => {
                    assert!(Instant::now() < end, "{}: {e}", path.display());
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        };
        let reader = stream.try_clone().unwrap();
        reader
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let mut m = Mcp {
            stdin: stream,
            out: BufReader::new(reader),
            next: 1,
        };
        let init = m.raw(json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}));
        assert!(init.contains("agora-mesh"), "{init}");
        m
    }
    fn raw(&mut self, req: Value) -> String {
        writeln!(self.stdin, "{req}").unwrap();
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        line
    }
    /// A tool's answer: its text, and that text as JSON when it is.
    fn call(&mut self, tool: &str, args: Value) -> (String, Value) {
        self.next += 1;
        let line = self.raw(json!({"jsonrpc": "2.0", "id": self.next, "method": "tools/call", "params": {"name": tool, "arguments": args}}));
        let v: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
        let text = v["result"]["content"][0]["text"]
            .as_str()
            .map_or_else(|| line.clone(), str::to_string);
        let parsed = serde_json::from_str(&text).unwrap_or(Value::Null);
        (text, parsed)
    }
    fn tools(&mut self) -> String {
        self.next += 1;
        self.raw(json!({"jsonrpc": "2.0", "id": self.next, "method": "tools/list"}))
    }
}

/// One agent the demo follows: where it runs, its id, its tool connection, and the plan-limit notices it got so far.
struct Agent {
    name: &'static str,
    id: String,
    mcp: Mcp,
    seen: BTreeSet<String>,
    notices: Vec<Value>,
}

impl Agent {
    /// Reads the inbox and keeps the new `quota_changed` notices; returns how many it has.
    fn poll(&mut self, log: &mut Log) -> usize {
        let (text, v) = self.mcp.call("inbox", json!({"limit": 200}));
        let list = v
            .as_array()
            .cloned()
            .or_else(|| v["messages"].as_array().cloned())
            .unwrap_or_default();
        for m in list {
            let id = m["message_id"].as_str().unwrap_or_default().to_string();
            if m["kind"] == "quota_changed" && self.seen.insert(id) {
                log.surface(
                    &format!("notice to {} ({})", self.name, self.id),
                    &m.to_string(),
                );
                self.notices.push(m);
            }
        }
        if !text.starts_with('[') && !text.starts_with('{') {
            log.note(&format!("inbox of {}: {text}", self.name));
        }
        self.notices.len()
    }
    /// The notices' bodies as (route, state, level).
    fn told(&self) -> Vec<(String, String, String)> {
        self.notices
            .iter()
            .map(|m| {
                let b: Value = m["body"]
                    .as_str()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or_else(|| m["body"].clone());
                (
                    b["route"].as_str().unwrap_or_default().to_string(),
                    b["state"].as_str().unwrap_or_default().to_string(),
                    b["level"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect()
    }
}

#[test]
#[ignore = "demonstration (~12 min): TMPDIR=$HOME/.cache/agt-tests-demo cargo test -p agora --test quota_demo -- --ignored --nocapture"]
fn plan_limits_seen_by_a_project_with_fake_agents_on_four_machines() {
    let root = std::env::temp_dir().join(format!("qd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let user = root.join("user");
    let (hub_home, owner, hub_dir, logs) = (
        root.join("hub-home"),
        root.join("owner"),
        root.join("hub"),
        root.join("logs"),
    );
    for d in [&user, &hub_home, &owner, &logs] {
        std::fs::create_dir_all(d).unwrap();
    }
    let mut log = Log::default();
    let mut rig = Rig {
        root: root.clone(),
        user,
        owner: owner.clone(),
        hub_dir: hub_dir.clone(),
        port: String::new(),
        logs: logs.clone(),
    };

    // ---- The hub, and the owner's terminal key registered as the owner's device (as `agora tui` leaves it).
    log.step("setup: a hub, the owner's terminal key, four machines, project P (and Q on C)");
    let mut hub = rig
        .cmd(
            &hub_home,
            &["hub", "run", "--listen", "127.0.0.1:0", "--hub-dir"],
        )
        .arg(&hub_dir)
        .stdout(Stdio::piped())
        .stderr(rig.log_file("hub.err"))
        .spawn()
        .unwrap();
    let mut first = BufReader::new(hub.stdout.take().unwrap());
    let mut line = String::new();
    first.read_line(&mut line).unwrap();
    let addr = line
        .split("running on ")
        .nth(1)
        .and_then(|r| r.split(". Its").next())
        .expect(&line)
        .trim()
        .to_string();
    rig.port = addr.rsplit(':').next().unwrap().to_string();
    let mut hub_out = rig.log_file("hub.out");
    std::thread::spawn(move || std::io::copy(&mut first, &mut hub_out));
    let _hub = Proc(hub);
    let (device, pkcs8) = agora_tui::device::Device::generate().unwrap();
    std::fs::write(owner.join("tui-device.p8"), &pkcs8).unwrap();
    {
        let store = agora_hub::store::SqliteStore::open(&hub_dir.join("hub.db")).unwrap();
        agora_hub::devices::Devices::new(&store)
            .register("owner", &device.registration("Terminal", 1).unwrap(), 1)
            .unwrap();
    }
    let fingerprint = agora_node::device_trust::fingerprint(&device.public_key())
        .to_uppercase()
        .replace('-', " ");

    // ---- Project P (a repository with src/a.rs) and Q (another project of the owner's, on C only).
    let src = root.join("p-src");
    std::fs::create_dir_all(src.join("src")).unwrap();
    std::fs::write(src.join("src/a.rs"), "fn a() {}\n").unwrap();
    git(&src, &["init", "-q", "-b", "main"]);
    git(&src, &["add", "."]);
    git(&src, &["commit", "-q", "-m", "init"]);
    let uuid = identity(&src, 1);
    let q_src = root.join("zeta-private-src");
    std::fs::create_dir_all(&q_src).unwrap();
    git(&q_src, &["init", "-q", "-b", "main"]);
    git(&q_src, &["commit", "-q", "--allow-empty", "-m", "init"]);
    let q_uuid = identity(&q_src, 2);

    // ---- Four machines: A and B will be in team-max, C in solo; D's own key is off at first.
    let mut machines: Vec<Machine> = Vec::new();
    for (id, clones, minutes, share) in [
        ("mach-a", 2, 300, true),
        ("mach-b", 2, 300, true),
        ("mach-c", 1, 4, true),
        ("mach-d", 1, 300, false),
    ] {
        let home = root.join(id);
        std::fs::create_dir_all(&home).unwrap();
        write_kind(&home, minutes);
        let mut list = Vec::new();
        for i in 0..clones {
            let clone = root.join(format!("{id}-p{i}"));
            git(
                &root,
                &[
                    "clone",
                    "-q",
                    src.to_str().unwrap(),
                    clone.to_str().unwrap(),
                ],
            );
            std::fs::copy(
                src.join(".agent-project.json"),
                clone.join(".agent-project.json"),
            )
            .unwrap();
            list.push(clone);
        }
        let hub_dir_s = hub_dir.to_string_lossy().into_owned();
        let code = rig.ok(&hub_home, &["hub", "code", "--hub-dir", &hub_dir_s]);
        let code = code
            .split("Enrollment code: ")
            .nth(1)
            .and_then(|r| r.split(' ').next())
            .expect(&code)
            .trim()
            .to_string();
        rig.ok(
            &home,
            &[
                "node",
                "enroll",
                "--hub",
                &format!("wss://localhost:{}", rig.port),
                "--ca",
                hub_dir.join("ca.pem").to_str().unwrap(),
                "--code",
                &code,
                "--id",
                id,
            ],
        );
        rig.ok(
            &home,
            &[
                "node",
                "trust",
                "--from-hub",
                "--yes",
                "--fingerprint",
                &fingerprint,
                "--data",
                home.join("data").to_str().unwrap(),
            ],
        );
        // The machine's own key (ADR-0156 decision 1), after enrolling: a data folder holding only it is not a node's to `node trust`.
        if share {
            std::fs::write(home.join("data/policy"), "quota.share_to_projects = true\n").unwrap();
        }
        machines.push(Machine {
            id,
            home,
            clones: list,
            node: None,
        });
    }
    let q_clone = root.join("mach-c-zeta-private");
    git(
        &root,
        &[
            "clone",
            "-q",
            q_src.to_str().unwrap(),
            q_clone.to_str().unwrap(),
        ],
    );
    std::fs::copy(
        q_src.join(".agent-project.json"),
        q_clone.join(".agent-project.json"),
    )
    .unwrap();
    let start_node = |rig: &Rig, m: &mut Machine, extra: &[&Path]| {
        let mut c = rig.cmd(&m.home, &["node", "run"]);
        for p in m
            .clones
            .iter()
            .map(PathBuf::as_path)
            .chain(extra.iter().copied())
        {
            c.arg("--project").arg(p);
        }
        let _ = std::fs::remove_file(m.home.join("node.sock"));
        let child = c
            .stdout(rig.log_file(&format!("{}.out", m.id)))
            .stderr(rig.log_file(&format!("{}.err", m.id)))
            .spawn()
            .unwrap();
        m.node = Some(Proc(child));
        let sock = m.home.join("node.sock");
        wait("the node's socket", Duration::from_secs(60), || {
            agora_platform::local_connect(&sock).is_ok()
        });
    };
    for m in machines.iter_mut() {
        let extra: Vec<&Path> = if m.id == "mach-c" {
            vec![q_clone.as_path()]
        } else {
            vec![]
        };
        start_node(&rig, m, &extra);
    }
    let home_of = |id: &str| root.join(id);
    for m in &machines {
        let online = format!("{} · online", m.id);
        wait(
            &format!("{} connected", m.id),
            Duration::from_secs(60),
            || rig.owner(&["hub", "machines"]).1.contains(&online),
        );
    }
    // The hub's own name for P (a portable project's id as the hub folds it).
    let project = format!("id:{uuid}");
    log.note(&format!("P = {project}; Q = id:{q_uuid}; hub on {addr}"));

    // ---- The machines' named accounts (made-up labels) and the owner's group words.
    let account = |rig: &Rig, m: &str, label: &str| -> String {
        let out = rig.ok(&home_of(m), &["node", "account", "add", KIND, label]);
        out.split_whitespace()
            .find(|w| w.starts_with("acct-"))
            .map(|w| {
                w.trim_end_matches(|c: char| !c.is_ascii_alphanumeric())
                    .to_string()
            })
            .expect(&out)
    };
    let acct_a = account(&rig, "mach-a", "LABEL-SECRET-ALPHA");
    let acct_b1 = account(&rig, "mach-b", "LABEL-SECRET-BRAVO");
    let acct_b2 = account(&rig, "mach-b", "LABEL-SECRET-BRAVO-TWO");
    let acct_c = account(&rig, "mach-c", "LABEL-SECRET-CHARLIE");
    let secrets: Vec<String> = [
        acct_a.as_str(),
        &acct_b1,
        &acct_b2,
        &acct_c,
        "LABEL-SECRET-ALPHA",
        "LABEL-SECRET-BRAVO",
        "LABEL-SECRET-CHARLIE",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for (m, acct, group) in [
        ("mach-a", &acct_a, "team-max"),
        ("mach-b", &acct_b1, "team-max"),
        ("mach-b", &acct_b2, "solo-b"),
        ("mach-c", &acct_c, "solo"),
    ] {
        let (code, text) = rig.owner(&["quota", "group", "set", m, KIND, group, "--account", acct]);
        assert_eq!(code, 0, "{text}");
    }
    // The owner's own listing names the accounts: the positive control for step 7's scan (it is the owner's, never the project's).
    let (code, groups) = rig.owner(&["quota", "show"]);
    assert_eq!(code, 0, "{groups}");
    log.note(&format!(
        "owner's group words (owner only):\n{}",
        groups.trim_end()
    ));
    log.check(
        secrets[..4].iter().all(|s| groups.contains(s)),
        "the owner's own `agora quota show` names each account (so the scan below can find one)",
        &groups,
    );
    let (code, text) = rig.owner(&[
        "quota", "project", &project, "--share", "on", "--route", "solo", "--route", "team-max",
    ]);
    assert_eq!(code, 0, "{text}");
    log.note(&format!("P's settings: {}", text.trim_end()));

    // ---- The agents: on A the run that will hold t-1 (team-max) and a bystander (default login); on B the leader (team-max) and a
    // second account's run (solo-b); on C the solo run; on Q a run on C that shares nothing with P.
    let far = |secs: u64| now_ms() / 1000 + secs;
    let start =
        |rig: &Rig, m: &str, acct: Option<&str>, cwd: &Path, reports: &[(&str, u64)]| -> String {
            let home = home_of(m);
            rig.ok(
                &home,
                &["node", "account", "use", KIND, acct.unwrap_or("default")],
            );
            write_script(&home, reports);
            let out = rig.ok(
                &home,
                &["agent", "start", KIND, "--cwd", cwd.to_str().unwrap()],
            );
            out.split_whitespace()
                .find(|w| w.starts_with("agent-"))
                .map(|w| {
                    w.trim_end_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                        .to_string()
                })
                .expect(&out)
        };
    let a_clone0 = machines[0].clones[0].clone();
    let a_clone1 = machines[0].clones[1].clone();
    let b_clone0 = machines[1].clones[0].clone();
    let b_clone1 = machines[1].clones[1].clone();
    let c_clone0 = machines[2].clones[0].clone();
    let d_clone0 = machines[3].clones[0].clone();
    // A's two reports: 96.37 % with its reset 2 h away, then 100 % whose reset is ~10 min from now: late enough that the hub (one
    // look a minute, one notice per route in 5 min) tells `critical` and then `exhausted` before it passes, soon enough for step 5.
    let reset_secs = far(600);
    let a_id = start(
        &rig,
        "mach-a",
        Some(&acct_a),
        &a_clone0,
        &[("96.37", far(7200)), ("100", reset_secs)],
    );
    let by_id = start(&rig, "mach-a", None, &a_clone1, &[]);
    let lead_id = start(
        &rig,
        "mach-b",
        Some(&acct_b1),
        &b_clone0,
        &[("20.66", far(7200))],
    );
    let b2_id = start(
        &rig,
        "mach-b",
        Some(&acct_b2),
        &b_clone1,
        &[("30.44", far(7200))],
    );
    let c_id = start(
        &rig,
        "mach-c",
        Some(&acct_c),
        &c_clone0,
        &[("40.73", far(7200)), ("45.21", far(7200))],
    );
    let q_id = start(&rig, "mach-c", None, &q_clone, &[]);
    let mut a = Agent {
        name: "A's run",
        id: a_id.clone(),
        mcp: Mcp::open(&home_of("mach-a"), &a_id),
        seen: BTreeSet::new(),
        notices: vec![],
    };
    let mut by = Agent {
        name: "bystander on A",
        id: by_id.clone(),
        mcp: Mcp::open(&home_of("mach-a"), &by_id),
        seen: BTreeSet::new(),
        notices: vec![],
    };
    let mut lead = Agent {
        name: "P's leader on B",
        id: lead_id.clone(),
        mcp: Mcp::open(&home_of("mach-b"), &lead_id),
        seen: BTreeSet::new(),
        notices: vec![],
    };
    let mut cmcp = Mcp::open(&home_of("mach-c"), &c_id);
    log.note(&format!("agents: A {a_id} (team-max), bystander {by_id}, leader mach-b/{lead_id} (team-max), mach-b/{b2_id} (solo-b), C {c_id} (solo), Q's {q_id}"));
    let (code, text) = rig.owner(&["team", "lead", &project, &format!("mach-b/{lead_id}")]);
    assert_eq!(code, 0, "{text}");
    log.note(&format!("team: {}", text.trim_end()));
    let tools = a.mcp.tools();
    log.check(
        tools.contains("quota_status") && tools.contains("task_route_advice"),
        "an agent's node lists quota_status and task_route_advice (its hub agreed usage.quota_view.v1)",
        &tools,
    );

    // A's run takes task t-1 and leases src/a.rs.
    let (text, v) = a
        .mcp
        .call("task_create", json!({"title": "t-1: the demo task"}));
    let task = v["task_id"]
        .as_str()
        .or_else(|| v["id"].as_str())
        .expect(&text)
        .to_string();
    let (text, _) = a.mcp.call("task_claim", json!({"task_id": task}));
    log.note(&format!("{a_id} claims {task}: {text}"));
    let (text, _) = a.mcp.call(
        "lease_acquire",
        json!({"paths": ["src/a.rs"], "ttl_s": 3600, "reason": "t-1"}),
    );
    log.note(&format!("{a_id} leases src/a.rs: {text}"));

    // The hub learns each route's first state at its first look; only a change after that is told. One full look passes first.
    log.note(
        "waiting 65 s: the hub's first look learns P's routes (team-max, solo) as never observed",
    );
    std::thread::sleep(Duration::from_secs(65));
    let view = |rig: &Rig, log: &mut Log, label: &str| -> String {
        let (code, text) = rig.owner(&["quota", "show", "--project", &project]);
        assert_eq!(code, 0, "{text}");
        log.surface(&format!("agora quota show --project P ({label})"), &text);
        text
    };
    let advice_cli = |rig: &Rig, log: &mut Log, label: &str| -> String {
        let (code, mut text) = rig.owner(&["task", "advice", &task, "--project", &project]);
        if code != 0 {
            let (code2, t2) = rig.owner(&[
                "task",
                "advice",
                &task,
                "--project",
                &project,
                "--board",
                "mach-a",
            ]);
            assert_eq!(code2, 0, "{text}\n{t2}");
            text = t2;
        }
        log.surface(&format!("agora task advice {task} ({label})"), &text);
        text
    };
    let status = |agent: &mut Agent, log: &mut Log, label: &str| -> Value {
        let (text, v) = agent.mcp.call("quota_status", json!({}));
        log.surface(&format!("quota_status by {} ({label})", agent.name), &text);
        v
    };
    let advise = |agent: &mut Agent, log: &mut Log, label: &str| -> Value {
        let (text, v) = agent
            .mcp
            .call("task_route_advice", json!({"task_id": task}));
        log.surface(
            &format!("task_route_advice {task} by {} ({label})", agent.name),
            &text,
        );
        v
    };
    let route = |v: &Value, r: &str| -> Value {
        v["routes"]
            .as_array()
            .and_then(|l| l.iter().find(|x| x["route"] == r).cloned())
            .unwrap_or(Value::Null)
    };
    let prompt = |rig: &Rig, m: &str, id: &str, text: &str| {
        rig.ok(&home_of(m), &["agent", "prompt", id, text, "--force"]);
    };

    // ===== Step 1
    log.step("step 1: A reports 96.37 %, then 100 %");
    prompt(&rig, "mach-a", &a_id, "report");
    wait("team-max critical", Duration::from_secs(60), || {
        let (_, v) = a.mcp.call("quota_status", json!({}));
        route(&v, "team-max")["level"] == "critical"
    });
    let v = status(&mut a, &mut log, "after A's first report");
    let tm = route(&v, "team-max");
    log.check(tm["state"] == "fresh" && tm["level"] == "critical" && tm["node_id"] == "mach-a",
        "team-max is fresh, critical, from A's reading (B is in the group and has no reading of its own)", &tm);
    let solo = route(&v, "solo");
    log.check(
        solo["state"] == "unknown" && solo["reason"] == "never_observed",
        "solo is unknown, never observed (C has not reported)",
        &solo,
    );
    log.check(
        v["not_shared"]
            .as_array()
            .is_some_and(|l| l.iter().any(|x| x == "mach-d")),
        "D is listed as not sharing (its key is off)",
        &v["not_shared"],
    );
    view(&rig, &mut log, "after A's first report");
    wait(
        "the critical notice to A's run and the leader",
        Duration::from_secs(90),
        || a.poll(&mut log) >= 1 && lead.poll(&mut log) >= 1,
    );
    let critical_at = Instant::now();
    let critical_told = a.told();
    log.check(
        critical_told == [("team-max".into(), "fresh".into(), "critical".into())],
        "A's run (holder of t-1, on team-max) got one notice: team-max critical",
        &format!("{critical_told:?}"),
    );
    log.check(
        lead.told()
            .contains(&("team-max".into(), "fresh".into(), "critical".into())),
        "P's leader got the same notice",
        &format!("{:?}", lead.told()),
    );
    prompt(&rig, "mach-a", &a_id, "report");
    wait("team-max exhausted", Duration::from_secs(60), || {
        let (_, v) = a.mcp.call("quota_status", json!({}));
        route(&v, "team-max")["state"] == "exhausted"
    });
    let v = status(&mut a, &mut log, "after A's second report");
    log.check(
        route(&v, "team-max")["state"] == "exhausted",
        "after 100 %, team-max is exhausted",
        &route(&v, "team-max"),
    );
    view(&rig, &mut log, "after A's second report");

    // ===== Step 2
    log.step("step 2: C reports 40.73 %; the three lists and the advice for t-1");
    prompt(&rig, "mach-c", &c_id, "report");
    wait("solo fresh", Duration::from_secs(60), || {
        let (_, v) = a.mcp.call("quota_status", json!({}));
        route(&v, "solo")["state"] == "fresh"
    });
    let v = status(&mut a, &mut log, "after C's first report");
    let solo = route(&v, "solo");
    log.check(
        solo["state"] == "fresh" && solo["level"] == "ok" && solo["node_id"] == "mach-c",
        "solo is fresh, ok, from C",
        &solo,
    );
    log.check(
        v["routes"].is_array() && v["allowed"].is_array() && v["agents"].is_array(),
        "quota_status shows the three lists apart (routes, allowed with where a kind would start, the running agents)",
        &v,
    );
    let adv = advise(&mut a, &mut log, "after C's first report");
    let find = |v: &Value, list: &str, node: &str| -> Value {
        v[list]
            .as_array()
            .and_then(|l| l.iter().find(|c| c["node_id"] == node).cloned())
            .unwrap_or(Value::Null)
    };
    let c_cand = find(&adv, "ranked", "mach-c");
    log.check(
        c_cand["route"] == "solo" && c_cand["place"] == "other_machine",
        "C is a ranked candidate (solo fresh ok, another machine)",
        &c_cand,
    );
    // Decision 7 lists the same group as an exhausted holder apart, not ranked (the acceptance flow's "excluded" says it loosely).
    let b_apart = find(&adv, "listed", "mach-b");
    log.check(
        b_apart["reason"] == "same_group_exhausted" && find(&adv, "ranked", "mach-b").is_null(),
        "B is listed apart, not ranked: same group as the exhausted holder",
        &adv["listed"],
    );
    // A running agent is offered only with access: an agent asking holds no leader's grant here (`no_grant`), so C's run is excluded
    // with `no_access` and C is a candidate as `would start` (access per team.leader_give).
    log.check(
        adv["excluded"].as_array().is_some_and(|l| {
            l.iter()
                .any(|c| c["agent_id"] == format!("mach-c/{c_id}") && c["reason"] == "no_access")
        }),
        "C's running agent is excluded for access (the asker holds no give grant)",
        &adv["excluded"],
    );
    log.check(
        adv["holder_leases"].as_array().is_some_and(|l| {
            l.iter().any(|x| {
                x["path"] == "src/a.rs" && x["expires_at_ms"].as_u64().unwrap_or(0) > now_ms()
            })
        }),
        "the holder's lease on src/a.rs is shown with its expiry",
        &adv["holder_leases"],
    );
    advice_cli(&rig, &mut log, "after C's first report");

    // ===== Step 3
    log.step(
        "step 3: D's key is turned on and D reports 10.58 %; the owner then adds D's own entry",
    );
    std::fs::write(
        home_of("mach-d").join("data/policy"),
        "quota.share_to_projects = true\n",
    )
    .unwrap();
    machines[3].node = None;
    start_node(&rig, &mut machines[3], &[]);
    wait("D sharing", Duration::from_secs(60), || {
        let (_, v) = a.mcp.call("quota_status", json!({}));
        v["not_shared"]
            .as_array()
            .is_some_and(|l| !l.iter().any(|x| x == "mach-d"))
    });
    let d_id = start(&rig, "mach-d", None, &d_clone0, &[("10.58", far(7200))]);
    prompt(&rig, "mach-d", &d_id, "report");
    wait("D's reading at the hub", Duration::from_secs(90), || {
        reading_at_hub(&hub_dir, "mach-d", "").is_some()
    });
    let ev = <agora_protocol::v1::Event as prost::Message>::decode(
        reading_at_hub(&hub_dir, "mach-d", "").unwrap().as_slice(),
    )
    .unwrap();
    log.note(&format!("the hub's event from mach-d: {:?}", ev.body));
    let adv = {
        let mut last = Value::Null;
        wait("D excluded as not allowed", Duration::from_secs(60), || {
            last = a.mcp.call("task_route_advice", json!({"task_id": task})).1;
            find(&last, "excluded", "mach-d")["reason"] == "route_not_allowed"
        });
        last
    };
    log.surface(
        "task_route_advice by A's run (D's key on, its route not allowed)",
        &adv.to_string(),
    );
    log.check(
        find(&adv, "excluded", "mach-d")["reason"] == "route_not_allowed",
        "D's route is not in quota.routes: excluded (route not allowed)",
        &adv["excluded"],
    );
    let (code, text) = rig.owner(&[
        "quota",
        "project",
        &project,
        "--share",
        "on",
        "--route",
        "mach-d/fake-cc",
        "--route",
        "solo",
        "--route",
        "team-max",
    ]);
    assert_eq!(code, 0, "{text}");
    log.note(&format!(
        "the owner adds mach-d/fake-cc: {}",
        text.trim_end()
    ));
    // A running agent is a candidate only for who may give it the task: the owner may (an agent asking holds no grant), so the owner's
    // advice shows D's run. Its reading is `mixed`, never ready: not now, after C. The allowed own entry is also a `would start` on D
    // (t-3290), for an agent asking too: not now, as its reading is the same.
    let section = |text: &str, head: &str, who: &str| -> bool {
        let Some(rest) = text.split(head).nth(1) else {
            return false;
        };
        let body = ["Best first:", "Not now:", "Left out:"]
            .iter()
            .filter(|h| **h != head)
            .fold(rest, |r, h| r.split(h).next().unwrap_or(r));
        body.contains(who)
    };
    let d_run = format!("mach-d/{d_id} (fake-cc, mach-d/fake-cc)");
    let mut cli = String::new();
    wait(
        "D's run not now in the owner's advice",
        Duration::from_secs(60),
        || {
            cli = rig
                .owner(&["task", "advice", &task, "--project", &project])
                .1;
            section(&cli, "Not now:", &d_run)
        },
    );
    log.surface(
        &format!("agora task advice {task} (D's own entry allowed)"),
        &cli,
    );
    log.check(
        section(&cli, "Best first:", "Start fake-cc on mach-c (route solo)")
            && section(&cli, "Not now:", &d_run)
            && section(&cli, "Not now:", "Start fake-cc on mach-d (route mach-d/fake-cc)")
            && !section(&cli, "Best first:", "mach-d"),
        "for the owner, D's run and starting fake-cc on D are not now (coupling unknown, never ready) and C is best first",
        &cli,
    );
    let adv = advise(&mut a, &mut log, "D's own entry allowed");
    let d_start = adv["listed"]
        .as_array()
        .and_then(|l| {
            l.iter()
                .find(|c| c["agent_id"] == "" && c["node_id"] == "mach-d")
                .cloned()
        })
        .unwrap_or(Value::Null);
    log.check(
        d_start["route"] == "mach-d/fake-cc"
            && d_start["reason"] == "unknown"
            && d_start["give"] == "owner_start"
            && find(&adv, "ranked", "mach-d").is_null(),
        "for an agent asking, D's own entry is a `would start` on D, listed apart (unknown), never ranked",
        &adv["listed"],
    );
    let v = status(&mut a, &mut log, "D's own entry allowed");
    log.check(
        route(&v, "mach-d/fake-cc")["grouped"] != true,
        "mach-d/fake-cc is shown as not grouped (coupling unknown)",
        &route(&v, "mach-d/fake-cc"),
    );
    view(&rig, &mut log, "D's own entry allowed");

    // ===== Step 6 (while the hub's notice limit runs)
    log.step("step 6: B's second account, mapped to solo-b, reports 30.44 % through its run");
    let solo_first = |l: &Agent| l.told().iter().filter(|t| t.0 == "solo").count();
    wait(
        "the leader told solo's first reading",
        Duration::from_secs(90),
        || {
            lead.poll(&mut log);
            solo_first(&lead) >= 1
        },
    );
    prompt(&rig, "mach-b", &b2_id, "report");
    let mut payload = None;
    wait(
        "B's solo-b reading at the hub",
        Duration::from_secs(60),
        || {
            payload = reading_at_hub(&hub_dir, "mach-b", "solo-b");
            payload.is_some()
        },
    );
    let payload = payload.unwrap();
    let ev = <agora_protocol::v1::Event as prost::Message>::decode(payload.as_slice()).unwrap();
    log.note(&format!("the hub's event from mach-b: {:?}", ev.body));
    log.check(
        !secrets
            .iter()
            .any(|s| payload.windows(s.len()).any(|w| w == s.as_bytes())),
        "B sends the group solo-b, never the account (no account id or label in the event's bytes)",
        &format!("{:?}", ev.body),
    );
    let adv = advise(&mut a, &mut log, "B's solo-b run");
    log.check(
        adv["excluded"].as_array().is_some_and(|l| {
            l.iter().any(|c| {
                c["agent_id"] == format!("mach-b/{b2_id}") && c["reason"] == "route_not_allowed"
            })
        }),
        "B's solo-b run is excluded from P's advice (solo-b is not one of P's routes)",
        &adv["excluded"],
    );
    log.note("the Codex file source (mixed with a named account; the default login's file) is covered by agora-node's quota_routes tests, not driven here");

    // ===== Step 5, first part: a level that does not change tells nobody.
    log.step("step 5 (first part): C moves from 40.73 % to 45.21 %; nobody is told");
    let before = solo_first(&lead);
    prompt(&rig, "mach-c", &c_id, "report");
    let c_second = Instant::now();
    std::thread::sleep(Duration::from_secs(70));
    lead.poll(&mut log);
    log.check(
        solo_first(&lead) == before,
        "C's 40.73 % to 45.21 % (still ok) sends no notice",
        &format!("{:?}", lead.told()),
    );

    // The exhausted notice, at most one per route in 5 minutes after the critical one.
    log.note(
        "waiting for team-max's exhausted notice (5 min after the critical one at the earliest)",
    );
    wait(
        "the exhausted notice to A's run",
        Duration::from_secs(420),
        || a.poll(&mut log) >= 2,
    );
    lead.poll(&mut log);
    log.note(&format!(
        "exhausted told {} s after critical",
        critical_at.elapsed().as_secs()
    ));

    // ===== Step 4
    log.step(
        "step 4: C's reading ages (its kind's window here is 4 minutes; five hours on a real plan)",
    );
    wait(
        "solo aged",
        Duration::from_secs(330).saturating_sub(c_second.elapsed()) + Duration::from_secs(90),
        || {
            let (_, v) = a.mcp.call("quota_status", json!({}));
            route(&v, "solo")["state"] == "unknown"
        },
    );
    let v = status(&mut a, &mut log, "C's reading aged");
    let solo = route(&v, "solo");
    log.check(
        solo["state"] == "unknown" && solo["reason"] == "aged",
        "C is unknown (aged), shown without its old percent",
        &solo,
    );
    let adv = advise(&mut a, &mut log, "C's reading aged");
    log.check(
        find(&adv, "ranked", "mach-c").is_null(),
        "C is no longer ranked",
        &adv["ranked"],
    );

    // ===== Step 5
    log.step("step 5: A's reset time passes; then B reports 20.66 %");
    let wait_reset = Duration::from_secs(reset_secs.saturating_sub(now_ms() / 1000) + 30);
    wait("team-max reset", wait_reset, || {
        let (_, v) = a.mcp.call("quota_status", json!({}));
        route(&v, "team-max")["state"] == "reset"
    });
    let v = status(&mut a, &mut log, "A's reset passed");
    log.check(
        route(&v, "team-max")["state"] == "reset",
        "team-max is reset",
        &route(&v, "team-max"),
    );
    let adv = advise(&mut a, &mut log, "A's reset passed");
    log.check(
        find(&adv, "ranked", "mach-a").is_null() && find(&adv, "ranked", "mach-b").is_null(),
        "A and B are listed, not ranked",
        &adv,
    );
    wait(
        "the reset notice to A's run",
        Duration::from_secs(420),
        || a.poll(&mut log) >= 3,
    );
    lead.poll(&mut log);
    prompt(&rig, "mach-b", &lead_id, "report");
    let adv = {
        let mut last = Value::Null;
        wait("B ready again", Duration::from_secs(60), || {
            last = a.mcp.call("task_route_advice", json!({"task_id": task})).1;
            !find(&last, "ranked", "mach-b").is_null()
        });
        last
    };
    log.surface(
        "task_route_advice by A's run (B's fresh reading)",
        &adv.to_string(),
    );
    log.check(
        !find(&adv, "ranked", "mach-b").is_null(),
        "B is ready again with its next fresh reading",
        &adv["ranked"],
    );
    view(&rig, &mut log, "end");
    advice_cli(&rig, &mut log, "end");

    // The notices, in all.
    a.poll(&mut log);
    lead.poll(&mut log);
    by.poll(&mut log);
    let want: Vec<(String, String, String)> = vec![
        ("team-max".into(), "fresh".into(), "critical".into()),
        ("team-max".into(), "exhausted".into(), String::new()),
        ("team-max".into(), "reset".into(), String::new()),
    ];
    log.check(
        a.told() == want,
        "A's run got one notice per change: critical, exhausted, reset",
        &format!("{:?}", a.told()),
    );
    let lead_tm: Vec<_> = lead
        .told()
        .into_iter()
        .filter(|t| t.0 == "team-max")
        .collect();
    log.check(
        lead_tm == want,
        "the leader got the same three for team-max",
        &format!("{:?}", lead.told()),
    );
    log.check(
        by.notices.is_empty(),
        "the bystander (no task, not the leader) got none",
        &format!("{:?}", by.told()),
    );

    // ===== Step 7
    log.step("step 7: no account id, account label, other project or percent in anything the project was given");
    let mut logs_text = String::new();
    for f in std::fs::read_dir(&logs).unwrap().flatten() {
        logs_text += &String::from_utf8_lossy(&std::fs::read(f.path()).unwrap());
    }
    let surfaces: String = log.surfaces.iter().map(|(_, t)| format!("{t}\n")).collect();
    for s in &secrets {
        log.check(
            !surfaces.contains(s.as_str()),
            &format!("no project answer or notice holds {s}"),
            &"",
        );
        log.check(
            !logs_text.contains(s.as_str()),
            &format!("no hub or node log line holds {s}"),
            &"",
        );
    }
    for p in PERCENTS.iter().filter(|p| p.contains('.')) {
        log.check(
            !surfaces.contains(p) && !logs_text.contains(p),
            &format!("the reported {p} is nowhere"),
            &"",
        );
    }
    let percent_word = log
        .surfaces
        .iter()
        .find(|(_, t)| t.contains("percent") || t.contains('%'));
    log.check(
        percent_word.is_none(),
        "no project answer or notice carries a percent (the coarse view)",
        &format!("{percent_word:?}"),
    );
    log.check(
        !surfaces.contains(&q_uuid) && !surfaces.contains("zeta-private"),
        "no project answer names Q (the other project on C)",
        &"",
    );
    log.note(&format!(
        "{} answers and notices scanned; logs in {}",
        log.surfaces.len(),
        logs.display()
    ));
    log.step("done: ADR-0156 acceptance steps 1 to 7 shown (step 6's Codex file source and step 8 are not driven here)");
    drop(cmcp.tools());
    drop(machines);
    let _ = std::fs::remove_dir_all(&rig.root);
}
