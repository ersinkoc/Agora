//! ADR-0088 Amendment B: a real node suggests the port an agent's process starts listening on (`PreviewSuggested` for that agent, with
//! no note), and nothing else: not a port another program on the machine holds, not one the owner's policy denies, and nothing when
//! the owner turned the noticing off. The "dev server" is a Python child of the agent's shell, as `npm run dev` is.
//! Linux and macOS; the Windows half of the platform's listener scan is not built yet.
#![cfg(any(target_os = "linux", target_os = "macos"))]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::event::Body;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};

struct Env {
    root: PathBuf,
    /// The project folder, outside the node's home (a confined start refuses a folder inside it: `directory.protected`).
    work: PathBuf,
    node: Node,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
        let _ = std::fs::remove_dir_all(&self.work);
    }
}

fn python() -> bool {
    std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// A free loopback port between 30000 and 32000 (outside Linux's ephemeral range), picked per process and call.
fn quiet_port() -> u16 {
    static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let start = (std::process::id() % 2000 + call * 211) % 2000;
    (0..2000u32)
        .map(|i| (30_000 + (start + i) % 2000) as u16)
        .find(|p| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok())
        .expect("a free port")
}

/// A node whose `srv` agent's shell starts a Python child listening on `port` (on `127.0.0.1`), with `policy` as the node's policy.
fn env(name: &str, port: u16, policy: &str) -> Env {
    env_until(name, port, policy, None)
}

/// [`env`], whose server closes its listening socket (the process goes on) once the file `stop` exists.
fn env_until(name: &str, port: u16, policy: &str, stop: Option<&std::path::Path>) -> Env {
    // With a stop file, the server closes its socket when the file appears and sleeps on, as a dev server that crashed its listener.
    let tail = match stop {
        Some(f) => format!(
            "import os\nwhile not os.path.exists(\"{}\"):\n time.sleep(0.2)\ns.close()\ntime.sleep(120)",
            f.display()
        ),
        None => "time.sleep(120)".to_string(),
    };
    env_python(
        name,
        policy,
        &format!("import socket,time\ns=socket.socket()\ns.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1)\ns.bind((\"127.0.0.1\",{port}))\ns.listen()\n{tail}"),
    )
}

/// A node whose `srv` agent's shell runs the Python program `py` (no single quotes) as its child, with `policy` as the node's policy.
fn env_python(name: &str, policy: &str, py: &str) -> Env {
    let root = std::env::temp_dir().join(format!("agora-pnotice-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("manifests")).unwrap();
    std::fs::create_dir_all(root.join("data")).unwrap();
    let work =
        std::env::temp_dir().join(format!("agora-pnotice-work-{}-{name}", std::process::id()));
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
    std::fs::write(root.join("data/policy"), policy).unwrap();
    // Inline: a confined agent's temp folder is its own, so a script file in the system's would not be seen.
    let script = format!("python3 -c '{py}' & wait");
    let launch = serde_json::to_string(&["/bin/sh", "-c", &script]).unwrap();
    std::fs::write(
        root.join("manifests/srv.toml"),
        format!("kind = \"srv\"\ndisplay_name = \"Srv\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n"),
    )
    .unwrap();
    let node = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-notice".into(),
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
    /// Starts `srv` in the work folder, as the window does; its agent id.
    fn launch(&self) -> String {
        self.try_launch().unwrap_or_else(|e| panic!("{e:?}"))
    }

    /// [`Self::launch`], or the refusal.
    fn try_launch(&self) -> Result<String, String> {
        let mut c = Client::connect(self.node.socket().unwrap()).unwrap();
        let folder = self.work.clone();
        let info = match c
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: folder.to_string_lossy().into_owned(),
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
                kind: "srv".into(),
                ..Default::default()
            }))
            .unwrap()
            .map_err(|e| format!("{e:?}"))?
            .result
        {
            Some(Ok_::AgentLaunch(l)) => Ok(l.agent_id),
            other => Err(format!("{other:?}")),
        }
    }

    fn gone(&self) -> Vec<v1::PreviewSuggestionGone> {
        self.node
            .events
            .events_after(0)
            .into_iter()
            .filter_map(|e| match e.body {
                Some(Body::PreviewSuggestionGone(s)) => Some(s),
                _ => None,
            })
            .collect()
    }

    fn suggested(&self) -> Vec<v1::PreviewSuggested> {
        self.node
            .events
            .events_after(0)
            .into_iter()
            .filter_map(|e| match e.body {
                Some(Body::PreviewSuggested(s)) => Some(s),
                _ => None,
            })
            .collect()
    }
}

/// Whether `port` listens on `127.0.0.1` within 10 s (the agent's server is up).
fn up(port: u16) -> bool {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

/// Three rounds and a little: long enough for a suggestion to have come.
const ROUNDS: Duration = Duration::from_secs(17);

fn wait_for(e: &Env, until: impl Fn(&[v1::PreviewSuggested]) -> bool) -> Vec<v1::PreviewSuggested> {
    let end = Instant::now() + ROUNDS;
    loop {
        let s = e.suggested();
        if until(&s) || Instant::now() >= end {
            return s;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn skip() -> bool {
    if !python() {
        eprintln!("skipped: no python3 to play the agent's dev server");
        return true;
    }
    false
}

#[test]
fn an_agents_server_port_is_suggested_for_it_once_and_another_programs_never() {
    if skip() {
        return;
    }
    let port = quiet_port();
    let e = env("on", port, "");
    // Another program on the machine listens too (this test): never suggested.
    let other = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let other_port = other.local_addr().unwrap().port();
    let agent = e.launch();
    assert!(up(port), "the agent's server did not start");
    let s = wait_for(&e, |s| !s.is_empty());
    assert_eq!(
        s,
        [v1::PreviewSuggested {
            agent_id: agent.clone(),
            port: u32::from(port),
            note: String::new(),
        }]
    );
    // Rounds go on; it is said once while it listens, and the other program's port never.
    std::thread::sleep(Duration::from_secs(11));
    let s = e.suggested();
    assert_eq!(s.len(), 1, "{s:?}");
    assert!(!s.iter().any(|x| x.port == u32::from(other_port)));
    drop(other);
}

#[test]
fn a_denied_port_and_a_node_told_not_to_notice_suggest_nothing() {
    if skip() {
        return;
    }
    let port = quiet_port();
    let denied = env("denied", port, &format!("preview.denied_ports = {port}\n"));
    denied.launch();
    assert!(up(port));
    let port_off = quiet_port();
    let off = env("off", port_off, "preview.notice_ports = off\n");
    off.launch();
    assert!(up(port_off));
    std::thread::sleep(ROUNDS);
    assert_eq!(denied.suggested(), []);
    assert_eq!(off.suggested(), []);
}

/// t-12092: servers that each listen for less than the wait between the node's rounds (a test's servers, as `cargo test` run in
/// an agent's shell starts them) are neither suggested nor said gone. A new port every 3.5 s, each open for 3 s, over three rounds
/// and more: every round may see one, never the same one twice.
#[test]
fn servers_shorter_than_a_round_are_never_suggested() {
    if skip() {
        return;
    }
    let ports = std::env::temp_dir().join(format!("agora-pnotice-short-{}", std::process::id()));
    let _ = std::fs::remove_file(&ports);
    let e = env_python(
        "short",
        "",
        &format!(
            "import socket,time\nf=open(\"{}\",\"a\")\nend=time.time()+40\nwhile time.time()<end:\n s=socket.socket()\n s.bind((\"127.0.0.1\",0))\n s.listen()\n f.write(str(s.getsockname()[1])+\"\\n\")\n f.flush()\n time.sleep(3)\n s.close()\n time.sleep(0.5)\ntime.sleep(120)",
            ports.display()
        ),
    );
    e.launch();
    std::thread::sleep(ROUNDS);
    // A program that started late gets the time for its three servers.
    let read = || std::fs::read_to_string(&ports).unwrap_or_default();
    let end = Instant::now() + ROUNDS;
    while read().lines().count() < 3 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    let opened = read();
    let _ = std::fs::remove_file(&ports);
    // The agent's program ran: servers came and went while the node looked (about five in the wait).
    assert!(opened.lines().count() >= 3, "servers opened: {opened:?}");
    assert_eq!(e.suggested(), [], "servers opened: {opened:?}");
    assert_eq!(e.gone(), []);
}

/// `preview.suggest_gone.v1`: when the port the node itself suggested stops listening while the agent runs, the node says so once, for
/// that agent and port; before that it said nothing.
#[test]
fn a_suggested_port_that_stops_listening_is_withdrawn_once() {
    if skip() {
        return;
    }
    let port = quiet_port();
    let stop = std::env::temp_dir().join(format!("agora-pnotice-stop-{}", std::process::id()));
    let _ = std::fs::remove_file(&stop);
    let e = env_until("gone", port, "", Some(&stop));
    let agent = e.launch();
    assert!(up(port), "the agent's server did not start");
    let s = wait_for(&e, |s| !s.is_empty());
    assert_eq!(s.len(), 1, "{s:?}");
    assert_eq!(e.gone(), [], "nothing is withdrawn while the port listens");
    std::fs::write(&stop, b"").unwrap();
    let end = Instant::now() + ROUNDS;
    while e.gone().is_empty() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    // More rounds: still once. A fixed 8 s is several rounds (5 s apart, doubling only after a slow one), so a second event would show;
    // do not shorten it to one round.
    std::thread::sleep(Duration::from_secs(8));
    let _ = std::fs::remove_file(&stop);
    assert_eq!(
        e.gone(),
        [v1::PreviewSuggestionGone {
            agent_id: agent,
            port: u32::from(port),
        }]
    );
}

/// A confined agent (`sandbox = worktree`; on Linux its program runs below the start step, in a user namespace of its own where the
/// kernel puts it there): the node still reads its processes' sockets, and its server's port is suggested for it.
#[test]
fn a_confined_agents_server_port_is_suggested_too() {
    if skip() {
        return;
    }
    let port = quiet_port();
    let e = env("confined", port, "sandbox = worktree\n");
    let agent = match e.try_launch() {
        Ok(a) => a,
        Err(refused) => {
            eprintln!("skipped: this machine cannot confine an agent: {refused}");
            return;
        }
    };
    assert!(up(port), "the confined agent's server did not start");
    let s = wait_for(&e, |s| !s.is_empty());
    assert_eq!(
        s,
        [v1::PreviewSuggested {
            agent_id: agent,
            port: u32::from(port),
            note: String::new(),
        }]
    );
}
