//! ADR-0196 D2/D3 with a real node and a real process tree (t-12128, a follow-up of t-11594): a browser an agent's shell starts is said
//! once as `BrowserSeen` (its kind, headless, the DevTools port it chose, its allowed origins), the person's `BrowserClose` ends it and
//! leaves the agent running, and `BrowserGone` follows. A helper (`--type=`) is not a browser of its own, and nothing of the process's
//! environment reaches an event.
//!
//! The browser is a symlink named `chromium` to python3: Linux names a process after the file it ran, so the node's scan reads the
//! name `chromium` and then its arguments, which are real `argv` strings. With `AGORA_TEST_CHROME=<a real chrome>`, the last test runs
//! a real headless Chrome the same way, and checks the DevTools port the node found against the one Chrome wrote down (ADR-0196's Linux
//! measurement; skipped without it, as in CI).
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::event::Body;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};

/// In the browser's environment only: an event that carried it would have read more than the arguments.
const SECRET: &str = "agora-t12128-environment-only";

struct Env {
    root: PathBuf,
    /// The project folder, outside the node's home (a confined start refuses a folder inside it).
    work: PathBuf,
    node: Node,
}

impl Drop for Env {
    fn drop(&mut self) {
        // Every agent ends with its whole tree (a real Chrome's helpers too), whatever the test did before it failed.
        let agents: Vec<String> = self
            .node
            .supervisor
            .lock()
            .map(|s| s.list().iter().map(|v| v.id.as_str().to_string()).collect())
            .unwrap_or_default();
        if let Some(Ok(mut c)) = self.node.socket().map(Client::connect) {
            for agent in agents {
                let _ = c.call(Cmd::AgentStop(v1::AgentStop {
                    agent_id: agent,
                    stop_helpers: true,
                }));
            }
        }
        let _ = std::fs::remove_dir_all(&self.root);
        let _ = std::fs::remove_dir_all(&self.work);
    }
}

/// The real python3 binary (through any symlinks, so a venv's shim does not break its prefix lookup), or none with the reason printed.
fn python() -> Option<PathBuf> {
    let found = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|d| d.join("python3"))
            .find(|p| p.is_file())
    });
    let real = found.and_then(|p| std::fs::canonicalize(p).ok());
    if real.is_none() {
        // A CI image without python3 must not pass these tests by skipping them.
        assert!(
            std::env::var_os("CI").is_none(),
            "no python3 on PATH to play the browser, and CI is set"
        );
        eprintln!("skipped: no python3 on PATH to play the browser");
    }
    real
}

/// A free loopback port between 30000 and 32000 (outside Linux's ephemeral range), picked per process and call. It is free when
/// picked and bound again by a listener a moment later: another process could take it in between, which these tests, the only
/// users of that range here, accept.
fn quiet_port() -> u16 {
    static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let start = (std::process::id() % 2000 + call * 211) % 2000;
    (0..2000u32)
        .map(|i| (30_000 + (start + i) % 2000) as u16)
        .find(|p| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok())
        .expect("a free port")
}

/// Single quotes for the shell.
fn sq(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// A node whose `web` agent's shell runs `script` (its children run in the background, the shell waits), and its work folder.
fn env(name: &str, script: &dyn Fn(&Path) -> String) -> Env {
    let root = std::env::temp_dir().join(format!("agora-bnotice-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("manifests")).unwrap();
    std::fs::create_dir_all(root.join("data")).unwrap();
    let work =
        std::env::temp_dir().join(format!("agora-bnotice-work-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    // A git checkout, so a confined start (`sandbox = worktree`) has its worktree.
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["commit", "-q", "--allow-empty", "-m", "init"][..],
    ] {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(&work)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .status()
            .unwrap()
            .success();
        assert!(ok);
    }
    let launch =
        serde_json::to_string(&["/bin/sh", "-c", &format!("{}\nwait", script(&work))]).unwrap();
    std::fs::write(
        root.join("manifests/web.toml"),
        format!("kind = \"web\"\ndisplay_name = \"Web\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n"),
    )
    .unwrap();
    let node = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-browsers".into(),
        socket: root.join("n.sock"),
        data_dir: root.join("data"),
        worktree_root: root.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(root.join("manifests")),
        projects: vec![],
        limits: NodeLimits::default(),
    })
    .unwrap();
    Env { root, work, node }
}

impl Env {
    fn client(&self) -> Client {
        Client::connect(self.node.socket().unwrap()).unwrap()
    }

    /// Starts `web` in the work folder, as the window does; its agent id.
    fn launch(&self) -> String {
        let mut c = self.client();
        let info = match c
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: self.work.to_string_lossy().into_owned(),
                create_project_id: false,
                authorization: None,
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
                kind: "web".into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::AgentLaunch(l)) => l.agent_id,
            other => panic!("{other:?}"),
        }
    }

    fn close(&self, agent: &str, browser_id: &str) -> Result<v1::CommandOk, v1::ErrorInfo> {
        self.client()
            .call(Cmd::BrowserClose(v1::BrowserClose {
                agent_id: agent.into(),
                browser_id: browser_id.into(),
            }))
            .unwrap()
    }

    fn running(&self, agent: &str) -> bool {
        self.node
            .supervisor
            .lock()
            .unwrap()
            .list()
            .iter()
            .any(|v| v.id.as_str() == agent && v.running)
    }

    fn bodies(&self) -> Vec<Body> {
        self.node
            .events
            .events_after(0)
            .into_iter()
            .filter_map(|e| e.body)
            .collect()
    }

    fn seen(&self) -> Vec<v1::BrowserSeen> {
        self.bodies()
            .into_iter()
            .filter_map(|b| match b {
                Body::BrowserSeen(s) => Some(s),
                _ => None,
            })
            .collect()
    }

    fn gone(&self) -> Vec<v1::BrowserGone> {
        self.bodies()
            .into_iter()
            .filter_map(|b| match b {
                Body::BrowserGone(g) => Some(g),
                _ => None,
            })
            .collect()
    }

    /// Waits up to `limit` until the newest `BrowserSeen` passes `until`; all of them.
    fn wait_seen(
        &self,
        limit: Duration,
        until: impl Fn(&v1::BrowserSeen) -> bool,
    ) -> Vec<v1::BrowserSeen> {
        let end = Instant::now() + limit;
        loop {
            let s = self.seen();
            if s.last().is_some_and(&until) || Instant::now() >= end {
                return s;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Paths the test made outside the node's folders, removed on every way out of the test.
struct Tidy(Vec<PathBuf>);

impl Drop for Tidy {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = std::fs::remove_dir_all(p);
            let _ = std::fs::remove_file(p);
        }
    }
}

/// A process the test started itself, killed on every way out of the test.
struct Killed(std::process::Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Killed {
    fn alive(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }
}

/// Whether `port` takes a connection within 10 s.
fn listens(port: u16) -> bool {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

/// A python program for a fake browser: it listens on `port` (on 127.0.0.1) and answers every connection by closing it, so the
/// node's own port probes never hang on it.
fn listener(port: u16) -> String {
    format!(
        "import socket\ns=socket.socket()\ns.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1)\ns.bind((\"127.0.0.1\",{port}))\ns.listen()\nwhile True:\n c,_=s.accept()\n c.close()"
    )
}

/// Whether `port` stops taking connections within `limit` (the process holding it ended).
fn closed(port: u16, limit: Duration) -> bool {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Four rounds and a little: a browser, and the port it chose, have been seen by then.
const ROUNDS: Duration = Duration::from_secs(22);

/// In the browser's arguments only (S1: the command line is the real leak path): the node keeps only the fields it parses.
const ARG_SECRET: &str = "AGORA_T12128_ARG";

#[test]
fn a_browser_in_an_agents_tree_is_seen_closed_by_the_person_and_gone_and_the_agent_stays() {
    let Some(py) = python() else { return };
    let bin = std::env::temp_dir().join(format!("agora-bnotice-bin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&bin);
    std::fs::create_dir_all(&bin).unwrap();
    let _tidy = Tidy(vec![bin.clone()]);
    std::os::unix::fs::symlink(&py, bin.join("chromium")).unwrap();
    let chromium = bin.join("chromium");

    // M1: a `chromium` that is not in the agent's tree (the test's own child), with a DevTools port of its own. No agent's.
    let outside_port = quiet_port();
    let mut outside = Killed(
        std::process::Command::new(&chromium)
            .args([
                "-c",
                &listener(outside_port),
                "--headless=new",
                "--remote-debugging-port=0",
            ])
            .spawn()
            .unwrap(),
    );
    assert!(listens(outside_port), "the outside browser did not start");
    // S3: Linux names the process after the symlink it ran, which is what the node's scan reads.
    let comm = std::fs::read_to_string(format!("/proc/{}/comm", outside.0.id())).unwrap();
    assert_eq!(comm.trim_end(), "chromium");

    let port = quiet_port();
    let e = env("seen", &|_| {
        let chromium = sq(&chromium.to_string_lossy());
        // The browser asks the system for its DevTools port (`=0`) and listens on one loopback port, as Chrome does; its helper is a
        // `chromium` with `--type=`, never a browser of its own.
        format!(
            "AGORA_T12128={secret} {chromium} -c {browser} --headless=new --remote-debugging-port=0 '--remote-allow-origins=*' \
             '--proxy-server=http://u:{arg}@127.0.0.1:1' &\n\
             AGORA_T12128={secret} {chromium} -c {helper} --type=renderer &",
            secret = sq(SECRET),
            arg = ARG_SECRET,
            browser = sq(&listener(port)),
            helper = sq("import time\ntime.sleep(300)"),
        )
    });
    let agent = e.launch();
    let s = e.wait_seen(ROUNDS, |s| s.devtools_port != 0);
    let last = s
        .last()
        .unwrap_or_else(|| panic!("no BrowserSeen with a port in {ROUNDS:?}: {s:?}"));
    // M1 (c), first, so that it is what a Close reaching outside the agent's tree fails: no other id the node could have given
    // closes anything, and the outside browser lives on.
    for n in 0..16 {
        let guess = format!("b-{n}");
        if guess != last.browser_id {
            assert_eq!(
                e.close(&agent, &guess).unwrap_err().code,
                "browser.gone",
                "{guess}"
            );
        }
    }
    assert!(
        outside.alive() && listens(outside_port),
        "a guessed id ended the browser outside the agent's tree"
    );

    assert_eq!(
        (
            last.agent_id.as_str(),
            last.kind,
            last.headed,
            last.devtools_port,
            last.allow_origins.as_str()
        ),
        (
            agent.as_str(),
            v1::BrowserKind::Chromium as i32,
            false,
            u32::from(port),
            "*"
        ),
        "{s:?}"
    );
    // One browser: every BrowserSeen names it (a chosen port that shows later is said again under the same id). Not the helper, and
    // not the browser outside the agent's tree.
    let id = last.browser_id.clone();
    assert!(!id.is_empty());
    assert!(
        s.iter().all(|x| x.browser_id == id && x.agent_id == agent),
        "{s:?}"
    );
    assert!(
        !s.iter().any(|x| x.devtools_port == u32::from(outside_port)),
        "{s:?}"
    );
    assert!(e.gone().is_empty(), "{:?}", e.gone());

    // The person's Close ends the agent's browser, and nothing else: the agent's shell and the outside browser run on (M1 (b)).
    let ok = e.close(&agent, &id);
    assert!(ok.is_ok(), "{ok:?}");
    assert!(
        closed(port, Duration::from_secs(5)),
        "the browser still listens after Close"
    );
    let end = Instant::now() + ROUNDS;
    while e.gone().is_empty() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(
        e.gone(),
        [v1::BrowserGone {
            agent_id: agent.clone(),
            browser_id: id.clone(),
        }]
    );
    assert!(e.running(&agent), "Close stopped the agent");
    assert!(
        outside.alive() && listens(outside_port),
        "Close ended the browser outside the agent's tree"
    );
    // Closing it again: it is gone.
    assert_eq!(e.close(&agent, &id).unwrap_err().code, "browser.gone");
    // Nothing of the browser's environment, nor of its arguments beyond the parsed fields, reached an event (S1).
    let all = format!("{:?}", e.bodies());
    // The dump is the events that said the browser (else an empty one passes the two below).
    assert!(
        all.contains(&format!("{id:?}"))
            && all.contains("BrowserSeen")
            && all.contains("BrowserGone"),
        "{all}"
    );
    assert!(!all.contains(SECRET), "an event carries the environment");
    assert!(!all.contains(ARG_SECRET), "an event carries the arguments");
    drop(outside);
}

/// t-12639: a port the arguments name (`--remote-debugging-port=<N>`) is said only when the browser listens there: one that does, one
/// that starts a little later, one that never does, and one whose port another process holds.
#[test]
fn a_devtools_port_the_arguments_name_is_said_only_when_the_browser_listens_there() {
    let Some(py) = python() else { return };
    let bin = std::env::temp_dir().join(format!("agora-bnotice-named-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&bin);
    std::fs::create_dir_all(&bin).unwrap();
    let _tidy = Tidy(vec![bin.clone()]);
    let chromium = bin.join("chromium");
    std::os::unix::fs::symlink(&py, &chromium).unwrap();
    let (now, late, never) = (quiet_port(), quiet_port(), quiet_port());
    let others = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let foreign = others.local_addr().unwrap().port();
    let e = env("named", &|_| {
        let browser = |code: String, port: u16, origin: &str| {
            format!(
                "{} -c {} --headless=new --remote-debugging-port={port} --remote-allow-origins={origin} &\n",
                sq(&chromium.to_string_lossy()),
                sq(&code),
            )
        };
        let idle = || "import time\ntime.sleep(300)".to_string();
        [
            browser(listener(now), now, "http://now"),
            // Later than the first round that sees it.
            browser(
                format!("import time\ntime.sleep(8)\n{}", listener(late)),
                late,
                "http://late",
            ),
            browser(idle(), never, "http://never"),
            browser(idle(), foreign, "http://foreign"),
        ]
        .concat()
    });
    e.launch();
    let s = e.wait_seen(ROUNDS, |s| s.devtools_port == u32::from(late));
    let said = |origin: &str| {
        let mut ports: Vec<u32> = s
            .iter()
            .filter(|x| x.allow_origins == origin)
            .map(|x| x.devtools_port)
            .collect();
        ports.dedup();
        ports
    };
    assert_eq!(said("http://late"), [0, u32::from(late)], "{s:?}");
    assert_eq!(said("http://now").last(), Some(&u32::from(now)), "{s:?}");
    assert_eq!(said("http://never"), [0], "{s:?}");
    assert_eq!(said("http://foreign"), [0], "{s:?}");
}

#[test]
fn a_browser_the_node_never_said_is_gone_and_close_leaves_the_agent() {
    if python().is_none() {
        return;
    }
    let e = env("never", &|_| "sleep 300 &".to_string());
    let agent = e.launch();
    assert_eq!(
        e.close(&agent, "b-never-said").unwrap_err().code,
        "browser.gone"
    );
    assert_eq!(
        e.close("a-no-such-agent", "b-never-said").unwrap_err().code,
        "browser.gone"
    );
    assert!(e.running(&agent));
    assert!(e.seen().is_empty(), "{:?}", e.seen());
}

/// ADR-0196's Linux measurement: a real headless Chrome that chose its own DevTools port. The node's port must be the one Chrome wrote
/// in its profile's `DevToolsActivePort`, and Close must end Chrome and its helpers. Runs only with `AGORA_TEST_CHROME`.
#[test]
fn a_real_chrome_is_seen_with_the_devtools_port_it_chose_and_closed() {
    let Some(chrome) = std::env::var_os("AGORA_TEST_CHROME").map(PathBuf::from) else {
        eprintln!("skipped: AGORA_TEST_CHROME names no chrome");
        return;
    };
    let profile =
        std::env::temp_dir().join(format!("agora-bnotice-profile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&profile);
    std::fs::create_dir_all(&profile).unwrap();
    // The agent's shell waits for its children: a second one that outlives Chrome keeps it running, so that it still runs after the
    // Close says Close did not stop it (with Chrome alone, the shell would end with it).
    // Chrome's own sandbox needs unprivileged user namespaces; where the system refuses them (Ubuntu's AppArmor restriction, which
    // also keeps the node's confinement out of its own namespaces), Chrome aborts with "No usable sandbox!". Only then, and only when
    // asked, it runs without it: the measurement says which.
    let no_sandbox = std::env::var_os("AGORA_TEST_CHROME_NO_SANDBOX").is_some_and(|v| v == "1");
    let log = std::env::temp_dir().join(format!("agora-bnotice-chrome-{}.log", std::process::id()));
    let _tidy = Tidy(vec![profile.clone(), log.clone()]);
    let e = env("chrome", &|_| {
        format!(
            "{} --headless=new --user-data-dir={} --remote-debugging-port=0 --no-first-run --no-default-browser-check {}about:blank 2>>{} &\nsleep 300 &",
            sq(&chrome.to_string_lossy()),
            sq(&profile.to_string_lossy()),
            if no_sandbox { "--no-sandbox " } else { "" },
            sq(&log.to_string_lossy()),
        )
    });
    let agent = e.launch();
    let began = Instant::now();
    let s = e.wait_seen(ROUNDS, |s| s.devtools_port != 0);
    let found = began.elapsed();
    let written = std::fs::read_to_string(profile.join("DevToolsActivePort")).unwrap_or_default();
    let chose: u32 = written.lines().next().unwrap_or("").parse().unwrap_or(0);
    let last = s.last().unwrap_or_else(|| {
        let said = std::fs::read_to_string(&log).unwrap_or_default();
        panic!(
            "no BrowserSeen in {ROUNDS:?} ({chrome:?}); Chrome said: {}",
            said.lines().next().unwrap_or("")
        )
    });
    eprintln!(
        "measured: {chrome:?} (sandbox {}): seen {} time(s), port {} in {found:?}, DevToolsActivePort {chose}, headed {}",
        if no_sandbox { "off" } else { "on" },
        s.len(),
        last.devtools_port,
        last.headed
    );
    assert_ne!(chose, 0, "Chrome wrote no DevToolsActivePort");
    assert_eq!(
        (last.agent_id.as_str(), last.devtools_port, last.headed),
        (agent.as_str(), chose, false),
        "{s:?}"
    );
    let ok = e.close(&agent, &last.browser_id);
    assert!(ok.is_ok(), "{ok:?}");
    assert!(
        closed(u16::try_from(chose).unwrap(), Duration::from_secs(5)),
        "Chrome still listens after Close"
    );
    let end = Instant::now() + ROUNDS;
    while e.gone().is_empty() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(e.gone().len(), 1, "{:?}", e.gone());
    assert!(e.running(&agent), "Close stopped the agent");
}
