//! ADR-0086 step 4, the drill (`docs/design/hub-replication.md` section 9; t-947 4f part A): real processes in scratch homes, on the
//! replication built so far (asynchronous: semi-synchronous completion is 4d). A hub A, machines running `agora node run` with agents, a
//! standby B keeping a copy, and load: agents started and stopped (node-produced events), board tasks created and claimed through an
//! agent's mesh endpoint every 100 ms (hub-produced events), and users added on the hub (table changes). It measures and checks:
//! - the stream's and the table feed's lag under that load (section 10's bounds);
//! - a stalled standby (SIGSTOP, through the test's own child): detached at the hub's 60 s, the hub's writes going on, caught up after
//!   SIGCONT;
//! - a cold standby of a hub of blackview's size: the snapshot made, sent and installed, then the stream;
//! - the takeover: A killed (its own child) right after a revocation, `agora hub takeover --from-standby --yes` on B, the machines
//!   following B's record, `hub audit verify` across the epoch, the old hub stepping down when it comes back, and what was lost against
//!   the asynchronous numbers. The "lose nothing" checks wait for 4d (`#[ignore]`).
//!
//! Every test is `#[ignore]`d (each runs for a minute or more); run them by name, one at a time, under a scratch `TMPDIR` (never `/tmp`):
//! `TMPDIR=$HOME/.cache/agt-tests-drill cargo test --release -p agora --test takeover_drill -- --ignored --test-threads=1 --nocapture`.
//! No real login service is reached (a fake `systemctl` first on `PATH`, a scratch `HOME` and `XDG_CONFIG_HOME`; on macOS a fake
//! `AGORA_LAUNCHCTL` and an empty `AGORA_LAUNCH_AGENTS`, t-6052); every process is the test's own child or started from a scratch home,
//! and is ended by its own handle. A release build ignores the macOS seams: on a Mac with `agora service` installed, run the drill
//! without `--release`, or its takeover would reach the Mac's own LaunchAgents and launchd.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agora_hub::projection::View;
use agora_hub::store::SqliteStore;

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

/// The address this machine's own name resolves to. A takeover's record names the new hub by its host name (a record never carries a
/// loopback address), so the new hub listens where that name leads: `127.0.1.1` on a Debian-style `/etc/hosts`, else the machine's
/// own address (reachable from its network for the drill's minute, as any hub's is).
fn host_ip() -> std::net::IpAddr {
    use std::net::ToSocketAddrs;
    agora_platform::hostname()
        .and_then(|h| {
            (h.as_str(), 0)
                .to_socket_addrs()
                .ok()?
                .find(|a| a.is_ipv4())
        })
        .map_or(std::net::Ipv4Addr::LOCALHOST.into(), |a| a.ip())
}

/// The old hub's name in its record.
const OLD_HUB: &str = "blackview";

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Proc {
    /// A signal to this child only, by its own process id.
    fn signal(&self, sig: &str) {
        let ok = Command::new("kill")
            .arg(format!("-{sig}"))
            .arg(self.0.id().to_string())
            .status()
            .unwrap()
            .success();
        assert!(ok, "kill -{sig} {}", self.0.id());
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn wait(what: &str, within: Duration, mut ok: impl FnMut() -> bool) -> Duration {
    let start = Instant::now();
    while !ok() {
        assert!(start.elapsed() < within, "{what} did not happen");
        std::thread::sleep(Duration::from_millis(50));
    }
    start.elapsed()
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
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
        .success();
    assert!(ok);
}

/// A read-only connection (never the hub's own); `None` while the file is not there.
fn reader(db: &Path) -> Option<rusqlite::Connection> {
    db.exists()
        .then(|| {
            rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .ok()
        })
        .flatten()
}

fn one(conn: &rusqlite::Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get::<_, Option<i64>>(0))
        .ok()
        .flatten()
        .unwrap_or(-1)
}

fn max(db: &Path, sql: &str) -> i64 {
    reader(db).map_or(-1, |c| one(&c, sql))
}

/// The hub's view, read from its file.
fn view(hub_dir: &Path) -> View {
    View::rebuild(&SqliteStore::open(&hub_dir.join("hub.db")).unwrap())
        .unwrap()
        .0
}

/// The machine's load average over the last minute, where the system says it (`/proc/loadavg`); recorded beside the numbers it skews.
fn load_average() -> String {
    std::fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|l| l.split_whitespace().next().map(str::to_string))
        .unwrap_or_else(|| "?".into())
}

fn median_p99(v: &mut [f64]) -> (f64, f64, f64) {
    if v.is_empty() {
        return (f64::NAN, f64::NAN, f64::NAN);
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let at = |q: f64| v[((v.len() as f64 - 1.0) * q).round() as usize];
    (at(0.5), at(0.99), v[v.len() - 1])
}

struct Node {
    home: PathBuf,
    project: String,
    repo: PathBuf,
    /// Its node; `None` once the test stopped it.
    proc: Option<Proc>,
}

#[derive(Clone, Copy, PartialEq)]
enum Standby {
    /// `agora hub standby enable`: the role, under its supervisor (what a takeover counts on).
    Role,
    /// `agora hub standby run` as the test's own child (so the test can stop and continue it).
    Child,
    /// None yet.
    Later,
}

struct Drill {
    root: PathBuf,
    hub_home: PathBuf,
    hub_dir: PathBuf,
    port: u16,
    laptop: PathBuf,
    hub: Option<Proc>,
    nodes: Vec<Node>,
    standby: Option<Proc>,
    fp: String,
}

impl Drop for Drill {
    fn drop(&mut self) {
        // The standby role and its supervisor, started from the scratch home, stopped by `agora down` there.
        let _ = self.cmd(&self.laptop, &["down"]).output();
        self.standby = None;
        self.nodes.clear();
        self.hub = None;
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Drill {
    fn cmd(&self, home: &Path, args: &[&str]) -> Command {
        let path = format!(
            "{}:{}",
            self.root.join("fake-bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut c = Command::new(AGORA);
        c.args(args)
            .env("AGORA_HOME", home)
            .env("AGORA_LANG", "en")
            .env("PATH", path)
            .env("HOME", self.root.join("fake-home"))
            .env("XDG_CONFIG_HOME", self.root.join("fake-config"))
            .env(
                "AGORA_LAUNCHCTL",
                self.root.join("fake-bin").join("launchctl"),
            )
            .env(
                "AGORA_LAUNCH_AGENTS",
                self.root.join("fake-bin").join("LaunchAgents"),
            )
            .env("AGORA_STANDBY_RETRY_MS", "300")
            .env("AGORA_RECHECK_MS", "200")
            .stdin(Stdio::null());
        c
    }

    fn try_run(&self, home: &Path, args: &[&str]) -> (bool, String) {
        let out = self.cmd(home, args).output().unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned()
                + &String::from_utf8_lossy(&out.stderr),
        )
    }

    fn run(&self, home: &Path, args: &[&str]) -> String {
        let (ok, out) = self.try_run(home, args);
        assert!(ok, "agora {args:?}: {out}");
        out
    }

    fn hub_db(&self) -> PathBuf {
        self.hub_dir.join("hub.db")
    }

    fn copy(&self) -> PathBuf {
        self.laptop.join("standby").join("standby.db")
    }

    /// A hub on `port` from `dir`, its first line read (it is up).
    fn start_hub(&self, home: &Path, dir: &Path, port: u16) -> Proc {
        self.start_hub_on(home, dir, std::net::Ipv4Addr::LOCALHOST.into(), port)
    }

    /// A hub listening on `ip:port`.
    fn start_hub_on(&self, home: &Path, dir: &Path, ip: std::net::IpAddr, port: u16) -> Proc {
        let mut child = self
            .cmd(
                home,
                &[
                    "hub",
                    "run",
                    "--listen",
                    &std::net::SocketAddr::new(ip, port).to_string(),
                    "--hub-dir",
                ],
            )
            .arg(dir)
            .stdout(Stdio::piped())
            .stderr(
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(self.root.join(format!("hub-{port}.log")))
                    .unwrap(),
            )
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        assert!(line.contains("running on"), "{line}");
        std::thread::spawn(move || std::io::copy(&mut out, &mut std::io::sink()));
        Proc(child)
    }

    fn code(&self) -> String {
        let text = self.run(
            &self.hub_home,
            &["hub", "code", "--hub-dir", self.hub_dir.to_str().unwrap()],
        );
        text.split("Enrollment code: ")
            .nth(1)
            .and_then(|r| r.split(' ').next())
            .expect(&text)
            .to_string()
    }

    /// Enrolls `home` as `id`, and trusts the owner's terminal key as the owner's there.
    fn enroll(&self, home: &Path, id: &str) {
        let code = self.code();
        self.run(
            home,
            &[
                "node",
                "enroll",
                "--hub",
                &format!("wss://localhost:{}", self.port),
                "--ca",
                self.hub_dir.join("ca.pem").to_str().unwrap(),
                "--code",
                &code,
                "--id",
                id,
            ],
        );
        self.run(
            home,
            &[
                "node",
                "trust",
                "--from-hub",
                "--yes",
                "--fingerprint",
                &self.fp,
                "--data",
                home.join("data").to_str().unwrap(),
            ],
        );
    }

    /// A machine running a node with one project, a shell agent kind, and one agent that stays: the fake agent holding, whose relay
    /// carries the drill's board load to its mesh endpoint from inside its own process tree (ADR-0158), through the `agora mesh stdio`
    /// the node configured for it (`--relay-config`), as an agent's MCP client runs it.
    fn add_node(&mut self, id: &str) {
        let home = self.root.join(id);
        std::fs::create_dir_all(home.join("manifests")).unwrap();
        fake_agent_bin::hide_installed_host(&home, &home.join("manifests"));
        self.enroll(&home, id);
        let project = format!("{id}-repo");
        let repo = self.root.join(&project);
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("README.md"), id).unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        std::fs::write(
            home.join("manifests/shell.toml"),
            "kind = \"shell\"\ndisplay_name = \"Shell\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
        )
        .unwrap();
        std::fs::write(
            home.join("up.toml"),
            "[[frame]]\ntext = \"up\\n\"\ndelay_ms = 3600000\n",
        )
        .unwrap();
        let launch = serde_json::to_string(&[
            fake_agent_bin::path(),
            "--script".into(),
            home.join("up.toml").to_string_lossy().into_owned(),
            "--relay-config".into(),
        ])
        .unwrap();
        std::fs::write(
            home.join("manifests/probe.toml"),
            format!("kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n[mcp]\nmethod = \"cli_flag\"\npath = \".agora-mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\n"),
        )
        .unwrap();
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(home.join("node.log"))
            .unwrap();
        let node = self
            .cmd(&home, &["node", "run", "--project"])
            .arg(&repo)
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        let sock = home.join("node.sock");
        wait(&format!("{id}: the node"), Duration::from_secs(15), || {
            agora_platform::local_connect(&sock).is_ok()
        });
        self.run(&home, &["agent", "start", "probe", "--project", &project]);
        self.nodes.push(Node {
            home,
            project,
            repo,
            proc: Some(Proc(node)),
        });
    }

    /// Starts machine `i`'s node again (after the test stopped it).
    fn start_node_again(&mut self, i: usize) {
        let (home, repo) = (self.nodes[i].home.clone(), self.nodes[i].repo.clone());
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(home.join("node.log"))
            .unwrap();
        let node = self
            .cmd(&home, &["node", "run", "--project"])
            .arg(&repo)
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        self.nodes[i].proc = Some(Proc(node));
    }

    fn caught_up(&self) -> bool {
        let (hub, copy) = (self.hub_db(), self.copy());
        max(&copy, "SELECT MAX(pos) FROM events") == max(&hub, "SELECT MAX(pos) FROM events")
            && max(&copy, "SELECT MAX(id) FROM audit") == max(&hub, "SELECT MAX(id) FROM audit")
    }

    fn start_standby(&mut self, how: Standby) {
        match how {
            Standby::Role => {
                self.run(&self.laptop, &["hub", "standby", "enable"]);
            }
            Standby::Child => {
                let child = self
                    .cmd(&self.laptop, &["hub", "standby", "run"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap();
                self.standby = Some(Proc(child));
            }
            Standby::Later => {}
        }
    }

    /// Hub A (its record of epoch 1 published by the owner's device), `nodes` machines, and the standby machine (`laptop`), allowed.
    /// `fill` writes into A's store before its first start.
    fn new(name: &str, nodes: &[&str], standby: Standby, fill: Option<&dyn Fn(&Path)>) -> Self {
        let root = std::env::temp_dir().join(format!("agora-drill-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (hub_home, hub_dir, laptop) =
            (root.join("hub-home"), root.join("hub"), root.join("laptop"));
        for d in [&hub_home, &hub_dir, &laptop, &root.join("fake-bin")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let ctl = root.join("fake-bin").join("systemctl");
        std::fs::write(&ctl, "#!/bin/sh\necho not-found\nexit 1\n").unwrap();
        // t-6052, macOS: the login session answers, no job is known, every change fails.
        let launchctl = root.join("fake-bin").join("launchctl");
        std::fs::write(
            &launchctl,
            "#!/bin/sh\ncase \"$*\" in\n  \"print gui/\"*/*) exit 113;;\n  \"print gui/\"*) exit 0;;\nesac\nexit 1\n",
        )
        .unwrap();
        std::fs::create_dir_all(root.join("fake-bin").join("LaunchAgents")).unwrap();
        for program in [&ctl, &launchctl] {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let port = free_port();
        // The owner's terminal key, on the hub's machine and the standby's (it signs the old record and the takeover).
        let (device, pkcs8) = agora_tui::device::Device::generate().unwrap();
        std::fs::write(hub_home.join("tui-device.p8"), &pkcs8).unwrap();
        std::fs::write(laptop.join("tui-device.p8"), &pkcs8).unwrap();
        let ca = agora_hub::ca::Ca::generate(OLD_HUB).unwrap();
        std::fs::write(hub_dir.join("ca.pem"), ca.cert_pem()).unwrap();
        std::fs::write(hub_dir.join("ca.key"), ca.key_pem()).unwrap();
        {
            let hub = agora_hub::hub::Hub::open(
                agora_hub::store::SqliteStore::open(&hub_dir.join("hub.db")).unwrap(),
            )
            .unwrap();
            agora_hub::devices::Devices::new(hub.store())
                .register("owner", &device.registration("Terminal", 1).unwrap(), 1)
                .unwrap();
            let mut r = agora_protocol::v1::HubRecord {
                group_id: hub.group_id().unwrap(),
                epoch: 1,
                serial: 1,
                hub_name: OLD_HUB.into(),
                addresses: vec![format!("127.0.0.1:{port}")],
                ca_fingerprint: agora_hub::hub_record::ca_fingerprint(ca.cert_pem()).unwrap(),
                ca_cert_pem: ca.cert_pem().to_string(),
                issued_at_ms: 1,
                signer_device_id: device.id.clone(),
                ..Default::default()
            };
            r.signature = device
                .sign(&agora_protocol::hub_record::signed_message(&r))
                .unwrap();
            hub.publish_hub_record(r, 1).unwrap();
        }
        if let Some(fill) = fill {
            fill(&hub_dir.join("hub.db"));
        }
        let fp = agora_node::device_trust::fingerprint(&device.public_key())
            .to_uppercase()
            .replace('-', " ");
        let mut d = Drill {
            root,
            hub_home,
            hub_dir,
            port,
            laptop,
            hub: None,
            nodes: Vec::new(),
            standby: None,
            fp,
        };
        d.hub = Some(d.start_hub(&d.hub_home.clone(), &d.hub_dir.clone(), port));
        for id in nodes {
            d.add_node(id);
        }
        let laptop = d.laptop.clone();
        d.enroll(&laptop, "laptop");
        d.run(
            &d.hub_home,
            &[
                "hub",
                "standby",
                "allow",
                "laptop",
                "--hub-dir",
                d.hub_dir.to_str().unwrap(),
            ],
        );
        if standby != Standby::Later {
            d.start_standby(standby);
            wait("the copy catching up", Duration::from_secs(60), || {
                d.caught_up()
            });
        }
        d
    }
}

/// A JSON-RPC conversation with an agent's mesh endpoint, as the agent's own MCP client would have: through the fake agent's relay,
/// which runs the node's `agora mesh stdio` for it inside the agent's process tree (ADR-0158: the node serves the socket to the agent's
/// own processes only; a process outside it is answered `mesh.outside_agent` and the connection ends).
struct Mesh {
    input: agora_platform::LocalStream,
    output: BufReader<agora_platform::LocalStream>,
    next: u64,
}

impl Mesh {
    fn open(node: &Node) -> Mesh {
        let sock = find(&node.home, "agent-1.sock").expect("agent-1's mesh endpoint");
        // The fake agent's relay: the same file name in `r` beside the socket's folder, as `relay_path` in
        // crates/agora-fake-agent/src/relay.rs makes it (keep the two the same).
        let relay = sock
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("r")
            .join(sock.file_name().unwrap());
        let end = Instant::now() + Duration::from_secs(20);
        let input = loop {
            match agora_platform::local_connect(&relay) {
                Ok(c) => break c,
                Err(e) => {
                    assert!(Instant::now() < end, "{}: {e}", relay.display());
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        };
        let output = BufReader::new(input.try_clone().unwrap());
        let mut m = Mesh {
            input,
            output,
            next: 1,
        };
        let init = m.request(
            "initialize",
            serde_json::json!({"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "drill", "version": "1"}}),
        );
        // A refusal (`mesh.outside_agent`) answers the first request and ends the bridge: every later call would read only its end.
        assert!(
            init.as_ref().is_some_and(|v| v.get("result").is_some()),
            "the mesh endpoint did not take the drill's board load: {init:?}"
        );
        writeln!(
            m.input,
            "{}",
            serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
        )
        .unwrap();
        m
    }

    fn request(&mut self, method: &str, params: serde_json::Value) -> Option<serde_json::Value> {
        let id = self.next;
        self.next += 1;
        writeln!(
            self.input,
            "{}",
            serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
        )
        .ok()?;
        loop {
            let mut line = String::new();
            if self.output.read_line(&mut line).ok()? == 0 {
                return None;
            }
            let v: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
            // An error tied to no request (id null, as the node's refusal of a connection is sent) answers this one too, rather than
            // leaving the drill to read on until the connection's end.
            if v["id"] == id || (v["id"].is_null() && v.get("error").is_some()) {
                return Some(v);
            }
        }
    }

    /// A tool's answer, the JSON its text holds; `None` when it failed.
    fn call(&mut self, tool: &str, args: serde_json::Value) -> Result<serde_json::Value, String> {
        let v = self
            .request(
                "tools/call",
                serde_json::json!({"name": tool, "arguments": args}),
            )
            .ok_or_else(|| "no answer".to_string())?;
        let text = v["result"]["content"][0]["text"].as_str().unwrap_or("");
        if v["result"]["isError"] == true || v.get("error").is_some() {
            return Err(format!("{tool}: {} {text}", v["error"]));
        }
        Ok(serde_json::from_str(text).unwrap_or(serde_json::Value::String(text.into())))
    }
}

/// The first file named `name` under `dir` (three levels at most).
fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    fn walk(dir: &Path, name: &str, depth: u32) -> Option<PathBuf> {
        for e in std::fs::read_dir(dir).ok()?.flatten() {
            let p = e.path();
            if e.file_name() == name {
                return Some(p);
            }
            if depth > 0 && e.file_type().ok()?.is_dir() {
                if let Some(found) = walk(&p, name, depth - 1) {
                    return Some(found);
                }
            }
        }
        None
    }
    walk(dir, name, 3)
}

/// What the load did.
#[derive(Default, Debug, Clone)]
struct Done {
    agents_started: u64,
    board_edits: u64,
    board_failed: u64,
    board_error: Option<String>,
    /// The first failure other than the mesh's own rate limit (`mesh.rate_limited`, about 60 edits a run).
    board_other: Option<String>,
    users: Vec<(String, Instant)>,
}

impl Done {
    fn summary(&self) -> String {
        format!(
            "agents started {}, board edits {} ok / {} failed (first: {:?}; first not rate limited: {:?}), users {}",
            self.agents_started,
            self.board_edits,
            self.board_failed,
            self.board_error,
            self.board_other,
            self.users.len()
        )
    }
}

/// The drill's load, until stopped: on each machine an agent started and stopped in turn; board tasks created and claimed every
/// 100 ms through the first machine's agent; a user added on the hub every 500 ms (stopped first by [`Load::stop_users`]).
struct Load {
    stop: Arc<AtomicBool>,
    stop_users: Arc<AtomicBool>,
    done: Arc<Mutex<Done>>,
    threads: Vec<JoinHandle<()>>,
}

/// A test that fails with the load running still ends it (its threads hold the drill, whose drop ends every process).
impl Drop for Load {
    fn drop(&mut self) {
        self.halt();
    }
}

impl Load {
    fn halt(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for t in std::mem::take(&mut self.threads) {
            let _ = t.join();
        }
    }

    fn start(d: &Arc<Mutex<Drill>>) -> Load {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_users = Arc::new(AtomicBool::new(false));
        let done = Arc::new(Mutex::new(Done::default()));
        let mut threads = Vec::new();
        let ids: Vec<usize> = (0..d.lock().unwrap().nodes.len()).collect();
        for i in ids {
            let (d, stop, done) = (Arc::clone(d), Arc::clone(&stop), Arc::clone(&done));
            threads.push(std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let (cmd_start, home) = {
                        let g = d.lock().unwrap();
                        // A machine whose node the test stopped is left alone.
                        let Some(n) = g.nodes.get(i).filter(|n| n.proc.is_some()) else {
                            drop(g);
                            std::thread::sleep(Duration::from_millis(200));
                            continue;
                        };
                        (
                            g.cmd(
                                &n.home,
                                &["agent", "start", "shell", "--project", &n.project],
                            ),
                            n.home.clone(),
                        )
                    };
                    let mut cmd_start = cmd_start;
                    let Ok(out) = cmd_start.output() else { break };
                    let text = String::from_utf8_lossy(&out.stdout).into_owned();
                    let Some(agent) = text
                        .split_whitespace()
                        .find(|w| {
                            w.starts_with("agent-") && w[6..].chars().all(|c| c.is_ascii_digit())
                        })
                        .map(str::to_string)
                    else {
                        std::thread::sleep(Duration::from_millis(200));
                        continue;
                    };
                    done.lock().unwrap().agents_started += 1;
                    std::thread::sleep(Duration::from_millis(200));
                    let mut cmd_stop = d.lock().unwrap().cmd(&home, &["agent", "stop", &agent]);
                    let _ = cmd_stop.output();
                }
            }));
        }
        {
            let (d, stop, done) = (Arc::clone(d), Arc::clone(&stop), Arc::clone(&done));
            threads.push(std::thread::spawn(move || {
                let mut mesh = {
                    let g = d.lock().unwrap();
                    Mesh::open(&g.nodes[0])
                };
                let mut n = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    let t = Instant::now();
                    n += 1;
                    let made = mesh.call(
                        "task_create",
                        serde_json::json!({"title": format!("drill task {n}"), "detail": "made by the drill"}),
                    );
                    let claimed = match made
                        .as_ref()
                        .map(|v| v["task_id"].as_str().map(str::to_string))
                    {
                        Ok(Some(id)) => mesh.call("task_claim", serde_json::json!({"task_id": id})),
                        Ok(None) => Err(format!("task_create gave no task_id: {made:?}")),
                        Err(e) => Err(e.clone()),
                    };
                    {
                        let mut g = done.lock().unwrap();
                        for r in [made.as_ref().map(|_| ()), claimed.as_ref().map(|_| ())] {
                            match r {
                                Ok(()) => g.board_edits += 1,
                                Err(e) => {
                                    g.board_failed += 1;
                                    if g.board_error.is_none() {
                                        g.board_error = Some(e.chars().take(300).collect());
                                    }
                                    if g.board_other.is_none() && !e.contains("mesh.rate_limited") {
                                        g.board_other = Some(e.chars().take(300).collect());
                                    }
                                }
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(100).saturating_sub(t.elapsed()));
                }
            }));
        }
        {
            let (d, stop, stop_users, done) = (
                Arc::clone(d),
                Arc::clone(&stop),
                Arc::clone(&stop_users),
                Arc::clone(&done),
            );
            threads.push(std::thread::spawn(move || {
                let mut n = 0u64;
                while !stop.load(Ordering::Relaxed) && !stop_users.load(Ordering::Relaxed) {
                    n += 1;
                    let name = format!("drill-user-{n}");
                    let mut cmd = {
                        let g = d.lock().unwrap();
                        g.cmd(
                            &g.hub_home,
                            &[
                                "hub",
                                "user",
                                "add",
                                &name,
                                "--hub-dir",
                                g.hub_dir.to_str().unwrap(),
                            ],
                        )
                    };
                    if cmd.output().is_ok_and(|o| o.status.success()) {
                        done.lock().unwrap().users.push((name, Instant::now()));
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            }));
        }
        Load {
            stop,
            stop_users,
            done,
            threads,
        }
    }

    fn stop_users(&self) {
        self.stop_users.store(true, Ordering::Relaxed);
        // The users' thread checks between additions: one may be under way.
        std::thread::sleep(Duration::from_millis(1500));
    }

    fn stop(mut self) -> Done {
        self.halt();
        // The lag sampler reads the same counts (the users still on their way): copied, not taken.
        self.done.lock().unwrap().clone()
    }
}

/// The stream's lags, the feed's lags (ms), and the machine's buffer depths (events).
type Lags = (Vec<f64>, Vec<f64>, Vec<f64>);

/// When each position was first seen in the hub's file and in the standby's copy, and when each added user reached the copy: polled
/// read-only every 20 ms (so each lag is known to ±20 ms).
struct Lag {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Lags>>,
}

impl Lag {
    /// `node`: a machine (its id and its home) whose buffer is measured: the events the hub stored that the machine has not had
    /// acknowledged (the hub's highest number for it against the machine's `data/events/ack`).
    fn start(
        hub_db: PathBuf,
        copy: PathBuf,
        users: Arc<Mutex<Done>>,
        node: (String, PathBuf),
    ) -> Lag {
        let stop = Arc::new(AtomicBool::new(false));
        let s = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let (hub, mut cp) = (reader(&hub_db).unwrap(), reader(&copy).unwrap());
            let mut hub_max = one(&hub, "SELECT MAX(pos) FROM events");
            let mut copy_max = one(&cp, "SELECT MAX(pos) FROM events").max(hub_max);
            let mut seen: HashMap<i64, Instant> = HashMap::new();
            let (mut stream, mut feed, mut depth) = (Vec::new(), Vec::new(), Vec::new());
            let mut reached: std::collections::HashSet<String> = std::collections::HashSet::new();
            while !s.load(Ordering::Relaxed) {
                let now = Instant::now();
                let h = one(&hub, "SELECT MAX(pos) FROM events");
                for p in hub_max + 1..=h {
                    seen.insert(p, now);
                }
                hub_max = hub_max.max(h);
                let c = one(&cp, "SELECT MAX(pos) FROM events");
                if c < 0 {
                    if let Some(r) = reader(&copy) {
                        cp = r;
                    }
                }
                for p in copy_max + 1..=c {
                    if let Some(t) = seen.remove(&p) {
                        stream.push(now.duration_since(t).as_secs_f64() * 1e3);
                    }
                }
                copy_max = copy_max.max(c);
                let pending: Vec<(String, Instant)> = users
                    .lock()
                    .unwrap()
                    .users
                    .iter()
                    .filter(|(n, _)| !reached.contains(n))
                    .cloned()
                    .collect();
                for (name, at) in pending {
                    let there = cp
                        .query_row("SELECT 1 FROM users WHERE name = ?1", [&name], |_| Ok(()))
                        .is_ok();
                    if there {
                        feed.push(now.saturating_duration_since(at).as_secs_f64() * 1e3);
                        reached.insert(name);
                    }
                }
                let node_ack = std::fs::read(node.1.join("data").join("events").join("ack"))
                    .ok()
                    .and_then(|b| {
                        b.get(..8)
                            .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
                    });
                let stored = hub
                    .query_row(
                        "SELECT MAX(seq) FROM events WHERE producer = ?1",
                        [&node.0],
                        |r| r.get::<_, Option<i64>>(0),
                    )
                    .ok()
                    .flatten();
                if let (Some(a), Some(s)) = (node_ack, stored) {
                    depth.push((s as f64 - a as f64).max(0.0));
                }
                std::thread::sleep(Duration::from_millis(20).saturating_sub(now.elapsed()));
            }
            (stream, feed, depth)
        });
        Lag {
            stop,
            thread: Some(thread),
        }
    }

    fn stop(mut self) -> Lags {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.take().unwrap().join().unwrap()
    }
}

/// Load 45 s against a following standby: the stream's lag (stored on the hub to committed in the copy) and the table feed's lag (a user
/// added on the hub to there in the copy), against section 10's bounds (5 s each).
#[test]
#[ignore = "drill (~75 s): TMPDIR=$HOME/.cache/agt-tests-drill cargo test --release -p agora --test takeover_drill -- --ignored --test-threads=1 --nocapture stream_and_feed_lag"]
fn stream_and_feed_lag() {
    let d = Arc::new(Mutex::new(Drill::new(
        "lag",
        &["n1", "n2"],
        Standby::Role,
        None,
    )));
    let load = Load::start(&d);
    let (hub_db, copy) = {
        let g = d.lock().unwrap();
        (g.hub_db(), g.copy())
    };
    let n1 = {
        let g = d.lock().unwrap();
        ("n1".to_string(), g.nodes[0].home.clone())
    };
    let lag = Lag::start(hub_db.clone(), copy, Arc::clone(&load.done), n1);
    let load_before = load_average();
    let started = Instant::now();
    std::thread::sleep(Duration::from_secs(45));
    let events_during = max(&hub_db, "SELECT COUNT(*) FROM events");
    let done = load.stop();
    std::thread::sleep(Duration::from_secs(7));
    let (mut stream, mut feed, mut depth) = lag.stop();
    let (b50, b99, bmax) = median_p99(&mut depth);
    let secs = started.elapsed().as_secs_f64();
    let (s50, s99, smax) = median_p99(&mut stream);
    let (f50, f99, fmax) = median_p99(&mut feed);
    println!(
        "DRILL lag: {} positions over {secs:.0} s ({:.1}/s; {}); \
         stream median {s50:.0} ms, p99 {s99:.0} ms, slowest {smax:.0} ms; feed ({} users) median {f50:.0} ms, p99 {f99:.0} ms, slowest {fmax:.0} ms; \
         {events_during} events in the hub; load average {load_before} at the start, {} at the end; n1's buffer (stored, not yet acknowledged) median {b50:.0}, p99 {b99:.0}, most {bmax:.0} events",
        stream.len(),
        stream.len() as f64 / 45.0,
        done.summary(),
        feed.len(),
        load_average(),
    );
    assert!(
        stream.len() >= 100,
        "too little load to measure: {}",
        stream.len()
    );
    assert!(
        feed.len() >= 50,
        "too few table changes reached the copy: {}",
        feed.len()
    );
    // The board's load reached the hub: edits were made, and none failed but for the mesh's own rate limit.
    assert!(
        done.board_edits >= 20 && done.board_other.is_none(),
        "the board's load did not get through: {}",
        done.summary()
    );
    assert!(s99 <= 5000.0, "the stream's p99 {s99:.0} ms is above 5 s");
    // A table change waits for the next feed round (every 4 s) and then its transfer: within ADR-0086 Amendment B's 5 s.
    assert!(
        fmax <= 5000.0,
        "a table change took {fmax:.0} ms, above Amendment B's 5 s"
    );
}

/// A standby stopped (SIGSTOP to the test's own child) is detached by the hub at its 60 s, the hub's writes go on meanwhile, and after
/// SIGCONT at 70 s the standby dials again and catches up.
#[test]
#[ignore = "drill (~100 s): TMPDIR=$HOME/.cache/agt-tests-drill cargo test --release -p agora --test takeover_drill -- --ignored --test-threads=1 --nocapture stall_and_detach"]
fn stall_and_detach() {
    let d = Drill::new("stall", &["n1"], Standby::Child, None);
    let detached = || {
        max(
            &d.hub_db(),
            "SELECT COUNT(*) FROM audit WHERE action = 'standby.detached'",
        )
    };
    assert_eq!(detached(), 0);
    // The hub counts the standby as attached only once it acknowledged everything sent to it. A copy that caught up has not always
    // told the hub yet, and a write then has nothing to wait for (t-3616: every write took 6 ms in such runs). A write the standby
    // holds says so, so the stall starts only after one did.
    let attaching = Instant::now();
    for probe in 0.. {
        let said = d.run(
            &d.hub_home,
            &[
                "hub",
                "user",
                "add",
                &format!("attached-{probe}"),
                "--hub-dir",
                d.hub_dir.to_str().unwrap(),
            ],
        );
        if said.contains("The standby copy already holds this change.") {
            break;
        }
        assert!(
            attaching.elapsed() < Duration::from_secs(30),
            "the hub never counted the standby as attached: {said}"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    d.standby.as_ref().unwrap().signal("STOP");
    let stopped = Instant::now();
    let users_before = max(&d.hub_db(), "SELECT COUNT(*) FROM users");
    // n1's buffer while its acknowledgements wait for the stalled standby (t-947 4d-2): events the hub stored that n1 has not had
    // acknowledged. It grows until the detach, then drains.
    let n1 = &d.nodes[0];
    let depth = || {
        let ack = std::fs::read(n1.home.join("data").join("events").join("ack"))
            .ok()
            .and_then(|b| {
                b.get(..8)
                    .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
            })
            .unwrap_or(0);
        let stored = max(
            &d.hub_db(),
            "SELECT COALESCE(MAX(seq), 0) FROM events WHERE producer = 'n1'",
        );
        (stored.max(0) as u64).saturating_sub(ack)
    };
    let (mut held_most, mut after_detach) = (0u64, None);
    // The hub's writes while the standby says nothing: a user a second, each timed; and an agent started on n1 (its events).
    let mut writes = Vec::new();
    // Whether each write started before the detach.
    let mut before_detach = Vec::new();
    // Each round's agent start and stop, which share the round's second with the write: slow ones leave fewer rounds.
    let mut agent_rounds = Vec::new();
    let mut detached_after = None;
    while stopped.elapsed() < Duration::from_secs(70) {
        let t = Instant::now();
        let (_, started) = d.try_run(
            &n1.home,
            &["agent", "start", "shell", "--project", &n1.project],
        );
        if let Some(agent) = started.split_whitespace().find(|w| {
            w.starts_with("agent-") && w.len() > 6 && w[6..].chars().all(|c| c.is_ascii_digit())
        }) {
            let _ = d.try_run(&n1.home, &["agent", "stop", agent]);
        }
        agent_rounds.push(t.elapsed().as_secs_f64() * 1e3);
        if detached_after.is_none() {
            held_most = held_most.max(depth());
        } else if after_detach.is_none()
            && detached_after
                .is_some_and(|at: Duration| stopped.elapsed() > at + Duration::from_secs(3))
        {
            after_detach = Some(depth());
        }
        let write = Instant::now();
        before_detach.push(detached_after.is_none());
        d.run(
            &d.hub_home,
            &[
                "hub",
                "user",
                "add",
                &format!("stall-{}", writes.len()),
                "--hub-dir",
                d.hub_dir.to_str().unwrap(),
            ],
        );
        writes.push(write.elapsed().as_secs_f64() * 1e3);
        if detached_after.is_none() && detached() > 0 {
            detached_after = Some(stopped.elapsed());
        }
        std::thread::sleep(Duration::from_secs(1).saturating_sub(t.elapsed()));
    }
    let detached_after = detached_after.expect("the hub never detached the stalled standby");
    let users = max(&d.hub_db(), "SELECT COUNT(*) FROM users");
    let mut slow = agent_rounds.clone();
    let (a50, a99, amax) = median_p99(&mut slow);
    // The hub's writes go on while the standby says nothing. Each `agora hub user add` asks the running hub to carry it to a standby
    // and waits at most 2 s for one (ADR-0086 Amendment C, t-2320), so before the detach a round takes about 2 s, and after it a few
    // milliseconds: at least 25 in the 70 s, none waiting longer than the bound and a CLI process.
    let slowest_write = writes.iter().copied().fold(0.0f64, f64::max);
    // Before the detach every write waited for the stalled standby, except the one the detach cut short (t-3616).
    let waited: Vec<f64> = writes
        .iter()
        .zip(&before_detach)
        .filter(|(_, before)| **before)
        .map(|(ms, _)| *ms)
        .collect();
    let cut_short = waited.iter().filter(|ms| **ms < 1500.0).count();
    assert!(
        waited.len() >= 20 && cut_short <= 1,
        "the writes before the detach did not wait for the standby: {cut_short} of {} under 1.5 s ({waited:?} ms)",
        waited.len()
    );
    assert!(
        users - users_before >= 25 && slowest_write <= 3000.0,
        "the hub's writes stopped: {users_before} → {users} in {} rounds, slowest write {slowest_write:.0} ms (each round's agent \
         start and stop: median {a50:.0} ms, p99 {a99:.0} ms, slowest {amax:.0} ms; writes: {writes:?} ms)",
        agent_rounds.len()
    );
    d.standby.as_ref().unwrap().signal("CONT");
    let continued = Instant::now();
    let caught = wait(
        "the standby catching up after SIGCONT",
        Duration::from_secs(60),
        || {
            d.caught_up()
                && max(&d.copy(), "SELECT COUNT(*) FROM users")
                    == max(&d.hub_db(), "SELECT COUNT(*) FROM users")
        },
    );
    let (w50, w99, wmax) = median_p99(&mut writes);
    println!(
        "DRILL stall: detached {:.1} s after SIGSTOP; {} hub writes meanwhile (a CLI process each: median {w50:.0} ms, p99 {w99:.0} ms, \
         slowest {wmax:.0} ms); caught up {:.1} s after SIGCONT ({:.1} s after it); n1's buffer while held at most {held_most} events, \
         {after_detach:?} three seconds after the detach",
        detached_after.as_secs_f64(),
        writes.len(),
        caught.as_secs_f64(),
        continued.elapsed().as_secs_f64(),
    );
    assert!(
        detached_after >= Duration::from_secs(55) && detached_after <= Duration::from_secs(70),
        "detached after {detached_after:?}, not at the hub's 60 s"
    );
}

/// A hub of blackview's size (about 150,000 events and 330,000 linked audit rows, about 70 MB): events written as a hub stores them and
/// audit rows linked as late, as the hub links rows an older program wrote; then a standby with an empty folder takes the snapshot and
/// follows the stream.
#[test]
#[ignore = "drill (~60 s): TMPDIR=$HOME/.cache/agt-tests-drill cargo test --release -p agora --test takeover_drill -- --ignored --test-threads=1 --nocapture cold_start"]
fn cold_start() {
    const EVENTS: i64 = 150_000;
    const AUDIT: i64 = 330_000;
    let fill = |db: &Path| {
        let t = Instant::now();
        {
            let mut conn = rusqlite::Connection::open(db).unwrap();
            let tx = conn.transaction().unwrap();
            {
                // A payload no build decodes (a zero tag): the hub's view passes it over, as one a newer build stored.
                let payload = vec![0u8; 100];
                let mut ev = tx
                    .prepare("INSERT INTO events (producer, seq, at_ms, payload) VALUES (?1, ?2, ?3, ?4)")
                    .unwrap();
                for i in 0..EVENTS {
                    ev.execute(rusqlite::params![
                        format!("drill-{}", i % 8),
                        i / 8 + 1,
                        1_700_000_000_000i64 + i * 100,
                        &payload
                    ])
                    .unwrap();
                }
                let mut au = tx
                    .prepare(
                        "INSERT INTO audit (at_ms, who, session, action, node, outcome) VALUES (?1, 'owner', '', 'TerminalInput', ?2, 'ok')",
                    )
                    .unwrap();
                for i in 0..AUDIT {
                    au.execute(rusqlite::params![
                        1_700_000_000_000i64 + i * 45,
                        format!("n{}", i % 4)
                    ])
                    .unwrap();
                }
            }
            tx.commit().unwrap();
        }
        let linked = SqliteStore::open(db).unwrap().link_late_audit().unwrap();
        println!(
            "DRILL cold: filled {EVENTS} events and {AUDIT} audit rows ({linked} links) in {:.1} s",
            t.elapsed().as_secs_f64()
        );
    };
    let mut d = Drill::new("cold", &["n1"], Standby::Later, Some(&fill));
    let hub_size = std::fs::metadata(d.hub_db()).unwrap().len();
    let started = Instant::now();
    d.start_standby(Standby::Child);
    let installed = wait("the copy installed", Duration::from_secs(180), || {
        max(&d.copy(), "SELECT COUNT(*) FROM audit") >= AUDIT
    });
    let caught = wait("the copy following", Duration::from_secs(120), || {
        d.caught_up()
    });
    // Then the stream: one more write on the hub reaches the copy.
    d.run(
        &d.hub_home,
        &[
            "hub",
            "user",
            "add",
            "after-cold",
            "--hub-dir",
            d.hub_dir.to_str().unwrap(),
        ],
    );
    let streamed = wait(
        "a write after the snapshot",
        Duration::from_secs(15),
        || {
            reader(&d.copy()).is_some_and(|c| {
                c.query_row("SELECT 1 FROM users WHERE name = 'after-cold'", [], |_| {
                    Ok(())
                })
                .is_ok()
            })
        },
    );
    let copy_size = std::fs::metadata(d.copy()).unwrap().len();
    println!(
        "DRILL cold: hub.db {:.1} MB; snapshot made, sent, checked and installed {:.1} s after the standby started; caught up at {:.1} s; \
         standby.db {:.1} MB; a write after it in the copy {:.1} s later; total {:.1} s",
        hub_size as f64 / 1e6,
        installed.as_secs_f64(),
        (installed + caught).as_secs_f64(),
        copy_size as f64 / 1e6,
        streamed.as_secs_f64(),
        started.elapsed().as_secs_f64(),
    );
    assert!(
        hub_size > 50_000_000,
        "not a hub of blackview's size: {hub_size} bytes"
    );
    assert!(
        installed <= Duration::from_secs(60),
        "a cold copy of a hub of blackview's size took {installed:?}"
    );
}

/// What the takeover drill found.
#[derive(Debug)]
struct Report {
    rto: Duration,
    hub_events_lost: i64,
    hub_events_lost_ms: i64,
    users_lost: usize,
    users_lost_ms: i64,
    node_events_lost: BTreeMap<String, i64>,
    revoked_refused: bool,
}

/// The takeover: load on A, a revocation (machine n3 forgotten and refused its return, by the owner's device), A killed right after it,
/// `agora hub takeover --from-standby --yes` on B, the machines following B's record. Returns what was lost.
fn takeover_drill(name: &str) -> Report {
    let d = Arc::new(Mutex::new(Drill::new(
        name,
        &["n1", "n2", "n3"],
        Standby::Role,
        None,
    )));
    let load = Load::start(&d);
    std::thread::sleep(Duration::from_secs(20));
    load.stop_users();
    // The revocation, by the owner's device through the running hub: machine n3, its node stopped first (an online machine is not
    // forgotten), refused its return. A is killed as soon as it is done.
    d.lock().unwrap().nodes[2].proc = None;
    let hub_dir = d.lock().unwrap().hub_dir.clone();
    wait("n3 offline on A", Duration::from_secs(30), || {
        !view(&hub_dir).nodes.get("n3").is_some_and(|n| n.online)
    });
    let g = d.lock().unwrap();
    // The revocation's answer: with a standby attached it comes once the standby holds it (t-947 4d-3), timed here.
    let forget_at = Instant::now();
    g.run(
        &g.hub_home,
        &[
            "hub",
            "machines",
            "forget",
            "n3",
            "--refuse-return",
            "--yes",
            "--hub-dir",
            g.hub_dir.to_str().unwrap(),
        ],
    );
    let forget_took = forget_at.elapsed();
    drop(g);
    // `AGORA_DRILL_KILL_AFTER_MS`: how long A lives on after the revocation (0 by default: the worst moment). With at least one feed
    // round (5 s), whether the revocation then holds on B tells a loss of the last feed round from a view that keeps the machine.
    let after = std::env::var("AGORA_DRILL_KILL_AFTER_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    std::thread::sleep(Duration::from_millis(after));
    let killed_at = Instant::now();
    let mut g = d.lock().unwrap();
    g.hub = None;
    drop(g);
    let done = load.stop();
    let g = d.lock().unwrap();
    // A's file after the kill, its WAL included.
    let a = reader(&g.hub_db()).unwrap();
    // The hub's own events (every producer but the machines): what a standby can lose.
    const HUB_EVENTS: &str =
        "SELECT producer, seq, at_ms FROM events WHERE producer NOT IN ('n1', 'n2', 'n3')";
    let a_hub: Vec<(String, i64, i64)> = a
        .prepare(HUB_EVENTS)
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let a_users: Vec<(String, i64)> = a
        .prepare("SELECT name, created_ms FROM users")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let a_seq: BTreeMap<String, i64> = a
        .prepare("SELECT producer, MAX(seq) FROM events WHERE producer IN ('n1', 'n2') GROUP BY producer")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    drop(a);

    // The takeover on B, then the new hub, then each machine follows its record.
    let (new_ip, new_port) = (host_ip(), free_port());
    let t0 = Instant::now();
    let out = g.run(
        &g.laptop,
        &[
            "hub",
            "takeover",
            "--from-standby",
            "--listen",
            &std::net::SocketAddr::new(new_ip, new_port).to_string(),
            "--yes",
            "--old-hub",
            OLD_HUB,
            // ADR-0086 Amendment D: the head comes on the stream, so the copy's lag at its last contact is known; the drill kills A
            // under load and measures what was lost, so it lets any known lag through (and an unknown one, should the run not hear
            // the head all along).
            "--max-behind-positions",
            "1000000000",
            "--accept-unknown-lag",
        ],
    );
    let new_dir = g.laptop.join("hub");
    let b_db = new_dir.join("hub.db");
    // What B holds before any machine reached it.
    let b = reader(&b_db).unwrap();
    let b_hub: std::collections::HashSet<(String, i64)> = b
        .prepare(HUB_EVENTS)
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let lost_hub: Vec<i64> = a_hub
        .iter()
        .filter(|(p, s, _)| !b_hub.contains(&(p.clone(), *s)))
        .map(|(_, _, at)| *at)
        .collect();
    let a_last_ms = a_hub.iter().map(|(_, _, at)| *at).max().unwrap_or(0);
    let b_users: std::collections::HashSet<String> = b
        .prepare("SELECT name FROM users")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    drop(b);
    let laptop = g.laptop.clone();
    let new_hub = g.start_hub_on(&laptop, &new_dir, new_ip, new_port);
    let record_file = new_dir.join("hub-record-epoch2.bin");
    let record = agora_node::hub_record::read_file(&record_file).expect("the epoch 2 record");
    for n in g.nodes.iter().filter(|n| n.proc.is_some()) {
        g.run(
            &n.home,
            &[
                "node",
                "follow",
                record_file.to_str().unwrap(),
                "--yes",
                "--fingerprint",
                &record.ca_fingerprint,
            ],
        );
    }
    let on_b = |v: &View| {
        ["n1", "n2"]
            .iter()
            .all(|n| v.nodes.get(*n).is_some_and(|n| n.online))
            && v.agents.get("n1/agent-1").is_some_and(|a| a.running)
            && v.agents.get("n2/agent-1").is_some_and(|a| a.running)
    };
    let started = Instant::now();
    while !on_b(&view(&new_dir)) {
        if started.elapsed() > Duration::from_secs(60) {
            let v = view(&new_dir);
            let log = std::fs::read_to_string(g.nodes[0].home.join("node.log")).unwrap_or_default();
            let status = log
                .lines()
                .filter(|l| !l.contains("manifests:"))
                .rev()
                .take(15)
                .collect::<Vec<_>>()
                .join("\n");
            let hub_log = std::fs::read_to_string(g.root.join(format!("hub-{new_port}.log")))
                .unwrap_or_default();
            let hub_log = hub_log
                .lines()
                .rev()
                .take(20)
                .collect::<Vec<_>>()
                .join("\n");
            let link = std::fs::read_to_string(g.nodes[0].home.join("link").join("url"))
                .unwrap_or_default();
            let pinned = std::fs::read_to_string(g.nodes[0].home.join("link").join("ca.pem"))
                .map(|p| agora_node::hub_record::fingerprints(&p))
                .unwrap_or_default();
            let kept = agora_node::hub_record::read(&g.nodes[0].home.join("data"))
                .map(|r| (r.epoch, r.addresses, r.ca_fingerprint));
            let link_files: Vec<String> = std::fs::read_dir(g.nodes[0].home.join("link"))
                .map(|d| {
                    d.flatten()
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            panic!(
                "every machine on B did not happen: nodes {:?}; running agents {:?}; B's record {:?} {}; n1's link url {link:?}, \
                 pinned {pinned:?}, files {link_files:?}, kept record {kept:?}; n1's node log (newest first):\n{status}\n\
                 B's log (newest first):\n{hub_log}",
                v.nodes
                    .iter()
                    .map(|(k, n)| (k.clone(), n.online))
                    .collect::<Vec<_>>(),
                v.agents
                    .iter()
                    .filter(|(_, a)| a.running)
                    .map(|(k, _)| k.clone())
                    .collect::<Vec<_>>(),
                record.addresses,
                record.ca_fingerprint,
            );
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let rto = started.elapsed();
    let rto = t0.elapsed().max(rto);
    // The machines' buffers reach B; then what of A's is not on B.
    std::thread::sleep(Duration::from_secs(10));
    let b = reader(&b_db).unwrap();
    let node_events_lost: BTreeMap<String, i64> = a_seq
        .iter()
        .map(|(p, a_max)| {
            let have = one(
                &b,
                &format!("SELECT COUNT(DISTINCT seq) FROM events WHERE producer = '{p}' AND seq <= {a_max}"),
            );
            (p.clone(), a_max - have)
        })
        .collect();
    drop(b);
    let lost_users: Vec<&(String, i64)> = a_users
        .iter()
        .filter(|(n, _)| !b_users.contains(n))
        .collect();
    let users_lost_ms = lost_users
        .iter()
        .map(|(_, at)| *at)
        .min()
        .map_or(0, |first| {
            a_users.iter().map(|(_, at)| *at).max().unwrap_or(first) - first
        });
    // The revoked machine, started again and following B, is refused by B: it never comes online there.
    let mut g = g;
    g.start_node_again(2);
    let n3 = g.nodes[2].home.clone();
    let (followed, _) = g.try_run(
        &n3,
        &[
            "node",
            "follow",
            record_file.to_str().unwrap(),
            "--yes",
            "--fingerprint",
            &record.ca_fingerprint,
        ],
    );
    std::thread::sleep(Duration::from_secs(10));
    let revoked_refused = !view(&new_dir).nodes.get("n3").is_some_and(|n| n.online);
    println!("DRILL takeover: n3 followed B's record: {followed}");
    // The audit chain verifies across the epoch.
    let (ok, verify) = g.try_run(
        &g.laptop,
        &[
            "hub",
            "audit",
            "verify",
            "--hub-dir",
            new_dir.to_str().unwrap(),
        ],
    );
    assert!(ok, "{verify}");
    // The old hub, started again, steps down on a machine's proof and serves nobody.
    let hub_home = g.hub_home.clone();
    let hub_dir = g.hub_dir.clone();
    let old = g.start_hub(&hub_home, &hub_dir, g.port);
    let stepped = wait("the old hub stepping down", Duration::from_secs(60), || {
        reader(&hub_dir.join("hub.db")).is_some_and(|c| {
            c.query_row(
                "SELECT 1 FROM settings WHERE key = 'hub.superseded'",
                [],
                |_| Ok(()),
            )
            .is_ok()
        })
    });
    std::thread::sleep(Duration::from_secs(2));
    let v = view(&hub_dir);
    let serves: Vec<&String> = v
        .nodes
        .iter()
        .filter(|(_, n)| n.online)
        .map(|(k, _)| k)
        .collect();
    drop(old);
    drop(new_hub);
    let report = Report {
        rto,
        hub_events_lost: lost_hub.len() as i64,
        hub_events_lost_ms: lost_hub.iter().min().map_or(0, |first| a_last_ms - first),
        users_lost: lost_users.len(),
        users_lost_ms,
        node_events_lost,
        revoked_refused,
    };
    println!(
        "DRILL takeover: {:?}; load {}; the revocation answered in {:.0} ms; A killed {:.1} s before the takeover; {report:?}; the old hub stepped down \
         {:.1} s after it started again and shows online {serves:?}",
        out.lines().find(|l| l.contains("behind")).unwrap_or(""),
        done.summary(),
        forget_took.as_secs_f64() * 1e3,
        t0.duration_since(killed_at).as_secs_f64(),
        stepped.as_secs_f64(),
    );
    assert!(serves.is_empty(), "the old hub still serves {serves:?}");
    report
}

/// The takeover against the asynchronous numbers: hub-produced events and table changes lost within 5 s each, the machines on B within
/// 60 s with their agents running, the chain verifying across the epoch, the old hub stepping down. What machines produced and the
/// revocation are reported (their "lose nothing" waits for 4d, below).
#[test]
#[ignore = "drill (~90 s): TMPDIR=$HOME/.cache/agt-tests-drill cargo test --release -p agora --test takeover_drill -- --ignored --test-threads=1 --nocapture full_takeover"]
fn full_takeover() {
    let r = takeover_drill("takeover");
    assert!(r.rto <= Duration::from_secs(60), "RTO {:?}", r.rto);
    assert!(
        r.hub_events_lost_ms <= 5000,
        "hub-produced events lost over {} ms ({} positions)",
        r.hub_events_lost_ms,
        r.hub_events_lost
    );
    assert!(
        r.users_lost_ms <= 5000,
        "table changes lost over {} ms ({} users)",
        r.users_lost_ms,
        r.users_lost
    );
}

/// Semi-synchronous replication's promise (ADR-0086 Amendment B): nothing a machine produced is lost, and a revocation completed on A
/// holds on B.
#[test]
#[ignore = "drill (~65 s): TMPDIR=$HOME/.cache/agt-tests-drill cargo test --release -p agora --test takeover_drill -- --ignored --test-threads=1 --nocapture --exact lose_nothing_with_semi_sync"]
fn lose_nothing_with_semi_sync() {
    let r = takeover_drill("semisync");
    assert!(
        r.node_events_lost.values().all(|&n| n == 0),
        "node-produced events lost: {:?}",
        r.node_events_lost
    );
    assert!(r.revoked_refused, "the revocation did not hold on B");
}
