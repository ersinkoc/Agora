//! ADR-0200 layer 1 (t-12291 step 3), end to end: a terminal agent's permission prompt is answered from the window through its waiting
//! hook. A real hub (mTLS, in this process) behind a relay the test can close, and a real node (`agora node run`, enrolled with
//! `agora node enroll`) that trusts one device key; the agent is `agora-fake-agent --script` (never a real one) of a test kind whose
//! `PermissionRequest` event asks. Its frame runs the hooks file's command for that event, as Claude Code would: the real `agora agent
//! ask`, with the node's binding, the tool's input on its standard input. What the hook printed is checked whole, as the agent logged it
//! (`AGORA_FAKE_HOOK_LOG`: `HOOK[PermissionRequest]:<the first line it printed>`).
//!
//! - The person allows: the card (`Bash`, `ls`) reaches the hub, answers signed for another request or the other verdict are refused
//!   (`approval.signature_invalid`) and leave it open, the signed allow prints exactly the allow object.
//! - The person denies: exactly the deny object, with the English line.
//! - A key typed into the agent's terminal first: the hook prints nothing, the late signed answer is `approval.answered_elsewhere`.
//! - The hub link down when the hook asks: no card, and the hook prints nothing at once (`no_one`).
//! - The link dropped while a card is open: the card is withdrawn, and the hook prints nothing.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_hub::ca::Ca;
use agora_hub::enroll::{Enrollment, Lockout};
use agora_hub::hub::Hub;
use agora_hub::server::{self, ClientAuth, ServerState};
use agora_hub::store::SqliteStore;
use agora_hub::tls;
use agora_protocol::handshake::Support;
use agora_protocol::v1::{self, command_request::Command as Cmd, event::Body};
use agora_tui::client::{answer_message, Answer, Hub as ConsoleHub, Session, Update};
use agora_tui::device::Device;

const AGORA: &str = env!("CARGO_BIN_EXE_agora");
const NODE: &str = "laptop";
/// The card's longest time: a hook that waited for it would print long after the checks below allow.
const ASK_MAX_S: u64 = 60;
/// How soon a hook that is not waiting for the person has printed (well under [`ASK_MAX_S`]).
const AT_ONCE: Duration = Duration::from_secs(20);

// The whole printed lines, keys in serde_json's sorted order (`decision` before `hookEventName`): the workspace does not turn on
// serde_json's `preserve_order`; if feature unification ever did, these would fail though the JSON is the same.
const ALLOW: &str = r#"HOOK[PermissionRequest]:{"hookSpecificOutput":{"decision":{"behavior":"allow"},"hookEventName":"PermissionRequest"}}"#;
const DENY: &str = r#"HOOK[PermissionRequest]:{"hookSpecificOutput":{"decision":{"behavior":"deny","message":"The person denied this tool use. Do not try it again another way; ask the person what to do instead."},"hookEventName":"PermissionRequest"}}"#;
/// The hook printed nothing: the tool's own dialog decides.
const NOTHING: &str = "HOOK[PermissionRequest]:";

/// Accepts one client token (the test's only signed-in user).
struct NoClients;

impl ClientAuth for NoClients {
    fn check(&self, t: &str) -> bool {
        t == "client-token"
    }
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
        .status()
        .expect("git")
        .success();
    assert!(ok, "git {args:?}");
}

fn sh_on_path() -> bool {
    std::env::var_os("PATH").is_some_and(|p| {
        std::env::split_paths(&p).any(|d| d.join("sh").is_file() || d.join("sh.exe").is_file())
    })
}

fn wait<T>(what: &str, within: Duration, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + within;
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The hub: its own CA, an in-memory store, listening on a loopback port.
struct HubSide {
    /// Runs the hub's server for as long as the rig lives.
    _rt: tokio::runtime::Runtime,
    state: Arc<ServerState>,
    ca_pem: String,
    addr: SocketAddr,
}

fn hub_side() -> HubSide {
    let ca = Ca::generate("hub ca").unwrap();
    let (server_cert, server_key) = ca.issue_server(&["localhost".to_string()]).unwrap();
    let acceptor = tls::acceptor_with(&server_cert, &server_key, ca.cert_pem(), true).unwrap();
    let ca_pem = ca.cert_pem().to_string();
    let state = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![
                "terminal.raw".into(),
                agora_protocol::handshake::TERMINAL_REPAINT_V1.into(),
                "workspace.directory".into(),
                "directory.list".into(),
                "agent.launch_settings".into(),
                "agent.cancel_turn".into(),
                "agent.set_config".into(),
            ],
            required: vec![],
        },
        ca: Some(ca),
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(NoClients),
        assets: None,
        sessions: None,
    });
    let rt = tokio::runtime::Runtime::new().unwrap();
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    rt.spawn(server::run(listener, Arc::clone(&state), Some(acceptor)));
    HubSide {
        _rt: rt,
        state,
        ca_pem,
        addr,
    }
}

/// A TCP relay in front of the hub that the test can close: closed, it ends every connection it carries and drops each new one, so the
/// node's hub link is down until it opens again.
struct Gate {
    addr: SocketAddr,
    closed: Arc<AtomicBool>,
    cuts: Arc<AtomicU64>,
}

fn gate(to: SocketAddr) -> Gate {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let closed = Arc::new(AtomicBool::new(false));
    let cuts = Arc::new(AtomicU64::new(0));
    let (shut, c) = (Arc::clone(&closed), Arc::clone(&cuts));
    std::thread::spawn(move || {
        for inbound in l.incoming() {
            let Ok(inbound) = inbound else { continue };
            if shut.load(SeqCst) {
                let _ = inbound.shutdown(std::net::Shutdown::Both);
                continue;
            }
            let Ok(outbound) = std::net::TcpStream::connect(to) else {
                continue;
            };
            let at = c.load(SeqCst);
            let pumps = [
                (inbound.try_clone().unwrap(), outbound.try_clone().unwrap()),
                (outbound, inbound),
            ];
            for (from, into) in pumps {
                let c = Arc::clone(&c);
                std::thread::spawn(move || pump(from, into, &c, at));
            }
        }
    });
    Gate { addr, closed, cuts }
}

fn pump(mut from: std::net::TcpStream, mut into: std::net::TcpStream, cuts: &AtomicU64, at: u64) {
    use std::io::{ErrorKind, Read, Write};
    from.set_read_timeout(Some(Duration::from_millis(20)))
        .unwrap();
    let mut buf = [0u8; 16 * 1024];
    while cuts.load(SeqCst) == at {
        match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) if into.write_all(&buf[..n]).is_ok() => {}
            Ok(_) => break,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
    let _ = from.shutdown(std::net::Shutdown::Both);
    let _ = into.shutdown(std::net::Shutdown::Both);
}

impl Gate {
    fn close(&self) {
        self.closed.store(true, SeqCst);
        self.cuts.fetch_add(1, SeqCst);
    }

    fn open(&self) {
        self.closed.store(false, SeqCst);
    }
}

/// One case's kind, its script and its hook log.
struct Case {
    kind: String,
    go: PathBuf,
    log: PathBuf,
}

/// A hub, a node linked to it through a [`Gate`], one trusted device, and a kind per case.
struct Rig {
    node: Option<Child>,
    home: PathBuf,
    repo: PathBuf,
    device: Device,
    session: Session,
    agents: Vec<String>,
    gate: Gate,
    hub: HubSide,
    /// Removed in `drop`, after the node and its agents ended.
    dir: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        for agent in std::mem::take(&mut self.agents) {
            let _ = self.cli(&["agent", "stop", &agent]);
        }
        if let Some(mut n) = self.node.take() {
            let _ = n.kill();
            let _ = n.wait();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The rig for `cases` kinds, or `None` where its parts cannot run (no local sockets, PTYs, POSIX hook commands or `sh`).
fn rig(tag: &str, cases: usize) -> Option<(Rig, Vec<Case>)> {
    let missing = [
        (!agora_platform::LOCAL_SOCKETS_SUPPORTED, "local sockets"),
        (!agora_platform::PTY_SUPPORTED, "PTYs"),
        (!agora_platform::HOOK_COMMANDS_POSIX, "POSIX hook commands"),
        (!sh_on_path(), "sh on PATH"),
    ];
    if let Some((_, what)) = missing.iter().find(|(gone, _)| *gone) {
        eprintln!("skipped: hook_ask needs {what}");
        return None;
    }
    let dir = std::env::temp_dir().join(format!("ah-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (home, repo) = (dir.join("h"), dir.join("demo"));
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(home.join("manifests")).unwrap();
    fake_agent_bin::hide_installed_host(&dir, &home.join("manifests"));
    std::fs::create_dir_all(home.join("data")).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);

    let hub = hub_side();
    let gate = gate(hub.addr);
    let ca_file = dir.join("ca.pem");
    std::fs::write(&ca_file, &hub.ca_pem).unwrap();
    let code = Enrollment::new(hub.state.hub.store())
        .create_code(server::now_ms())
        .unwrap();
    let out = Command::new(AGORA)
        .args(["node", "enroll", "--hub"])
        .arg(format!("wss://localhost:{}", gate.addr.port()))
        .arg("--ca")
        .arg(&ca_file)
        .args(["--code", &code, "--id", NODE])
        .env("AGORA_HOME", &home)
        .env("AGORA_LANG", "en")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    // The owner trusts this device's key on the machine, as `agora node trust` does.
    let (device, _) = Device::generate().unwrap();
    agora_node::approvals::trust_device(
        &home
            .join("data")
            .join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &device.id,
        &device.public_key_hex(),
    )
    .unwrap();

    let q = |s: &str| serde_json::to_string(s).unwrap();
    let fake = fake_agent_bin::path();
    let mut kinds = Vec::new();
    for n in 1..=cases {
        let case = Case {
            kind: format!("ask{n}"),
            go: dir.join(format!("go-{n}")),
            log: dir.join(format!("hook-{n}.log")),
        };
        // A session id of its own for each agent: decision 6 refuses a question that names another agent's conversation.
        let input = serde_json::json!({
            "session_id": format!("ask-case-{n}"),
            "tool_name": "Bash",
            "tool_input": {"command": "ls"},
        })
        .to_string();
        let script = dir.join(format!("script-{n}.toml"));
        std::fs::write(
            &script,
            format!(
                "[[frame]]\ntext = \"ready\"\nwait_file = {}\nhook = \"PermissionRequest\"\nhook_input = {}\n\
                 [[frame]]\ntext = \"after\"\ndelay_ms = 300000\n",
                q(&case.go.to_string_lossy()),
                q(&input)
            ),
        )
        .unwrap();
        let launch = serde_json::to_string(&[
            fake.clone(),
            "--script".into(),
            script.to_string_lossy().into_owned(),
        ])
        .unwrap();
        std::fs::write(
            home.join(format!("manifests/{}.toml", case.kind)),
            format!(
                "kind = \"{kind}\"\ndisplay_name = \"Ask\"\nversion = \"1\"\nmin_engine = 49\n[process]\nlaunch = {launch}\n\
                 [process.env]\nAGORA_FAKE_HOOK_LOG = {log}\nAGORA_LANG = \"en\"\n\
                 [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{hooks_file}}\"]\nsession = \"session_id\"\n\
                 ask_max_s = {ASK_MAX_S}\n\
                 [[hooks.event]]\nname = \"PermissionRequest\"\nstate = \"blocked\"\nask = \"permission\"\n\
                 [[hooks.event]]\nname = \"PostToolUse\"\nstate = \"working\"\nask = \"end\"\n\
                 [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\nask = \"end\"\n\
                 [[rules]]\nid = \"never\"\nstate = \"working\"\npriority = 1\nregion = \"bottom_lines(2)\"\ncontains = \"NEVER-ON-SCREEN\"\n",
                kind = case.kind,
                log = q(&case.log.to_string_lossy()),
            ),
        )
        .unwrap();
        kinds.push(case);
    }

    let node = Command::new(AGORA)
        .args(["node", "run", "--project"])
        .arg(&repo)
        .env("AGORA_HOME", &home)
        .env("AGORA_LANG", "en")
        .env("AGORA_WINDOWS_CONFINEMENT", "0")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start node");
    let console = ConsoleHub {
        addr: hub.addr.to_string(),
        ca_pem: hub.ca_pem.clone(),
    };
    let session = Session::connect(&console, "client-token").unwrap();
    let rig = Rig {
        node: Some(node),
        home,
        repo,
        device,
        session,
        agents: Vec::new(),
        gate,
        hub,
        dir,
    };
    wait("the node's socket", Duration::from_secs(60), || {
        agora_platform::local_connect(&rig.home.join("node.sock"))
            .is_ok()
            .then_some(())
    });
    rig.wait_online(true);
    Some((rig, kinds))
}

/// Whether `id` (the hub's or the node's spelling) is `agent`'s.
fn is_agent(id: &str, agent: &str) -> bool {
    id == agent || id.ends_with(&format!("/{agent}"))
}

impl Rig {
    fn cli(&self, args: &[&str]) -> (i32, String, String) {
        let out = Command::new(AGORA)
            .args(args)
            .current_dir(&self.repo)
            .env("AGORA_HOME", &self.home)
            .env("AGORA_LANG", "en")
            .output()
            .expect("run agora");
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    fn console(&self) -> ConsoleHub {
        ConsoleHub {
            addr: self.hub.addr.to_string(),
            ca_pem: self.hub.ca_pem.clone(),
        }
    }

    fn wait_online(&self, online: bool) {
        wait(
            "the node's link in the hub",
            Duration::from_secs(60),
            || {
                (self
                    .hub
                    .state
                    .hub
                    .view()
                    .0
                    .nodes
                    .get(NODE)
                    .is_some_and(|n| n.online)
                    == online)
                    .then_some(())
            },
        );
    }

    /// Starts `case`'s agent; its hook asks once the case's go file exists.
    fn start(&mut self, case: &Case) -> String {
        let (code, out, err) = self.cli(&["agent", "start", &case.kind, "--project", "demo"]);
        assert_eq!(code, 0, "{out}{err}");
        let id: String = out
            .split("Started agent ")
            .nth(1)
            .and_then(|r| r.split_whitespace().next())
            .expect(&out)
            .chars()
            .filter(|c| !matches!(c, '\u{2068}' | '\u{2069}'))
            .collect();
        self.agents.push(id.clone());
        id
    }

    /// Every event the hub holds, oldest first.
    fn events(&self) -> Vec<Body> {
        self.hub
            .state
            .hub
            .subscribe(Some(0))
            .unwrap()
            .backlog
            .all()
            .unwrap()
            .into_iter()
            .filter_map(|d| d.event.body.clone())
            .collect()
    }

    /// The card raised for `agent`, as the hub has it.
    fn raised(&self, agent: &str) -> Option<v1::ApprovalRequested> {
        self.events().into_iter().find_map(|b| match b {
            Body::ApprovalRequested(r) if is_agent(&r.agent_id, agent) => Some(r),
            _ => None,
        })
    }

    /// The card waiting for `agent` in a window's first snapshot.
    fn card(&self, agent: &str) -> Option<v1::ApprovalSnapshot> {
        let mut s = Session::connect(&self.console(), "client-token").ok()?;
        match s.next(Duration::from_secs(2)) {
            Update::Snapshot(snap) => snap
                .approvals
                .iter()
                .find(|a| is_agent(&a.agent_id, agent))
                .cloned(),
            _ => None,
        }
    }

    /// The hook's line, once the agent logged it.
    fn hook_line(&self, case: &Case, within: Duration) -> String {
        wait("the hook's line", within, || {
            let text = std::fs::read_to_string(&case.log).ok()?;
            text.lines().next().map(str::to_string)
        })
    }

    /// An answer to `card` signed over `signed` (another request's or verdict's bytes), sent as `approved`.
    fn forged(
        &mut self,
        card: &v1::ApprovalSnapshot,
        signed: &v1::ApprovalSnapshot,
        signed_answer: Answer,
        approved: bool,
    ) -> Result<(), String> {
        let (message, scope) = answer_message(signed, signed_answer).unwrap();
        let local = card.approval_id.split_once('/').unwrap().1.to_string();
        let signature = self.device.sign(&message).unwrap();
        self.session.command(
            NODE,
            Cmd::ApprovalResolve(v1::ApprovalResolve {
                approval_id: local,
                approved,
                signer_device_id: self.device.id.clone(),
                signature,
                scope: scope as i32,
                ..Default::default()
            }),
            Duration::from_secs(15),
        )
    }

    fn answer(&mut self, card: &v1::ApprovalSnapshot, answer: Answer) -> Result<(), String> {
        self.session.resolve_request(card, &self.device, answer)
    }
}

/// Starts `case`'s agent, lets its hook ask, and waits for the card in the hub: `Bash`, `ls`, as the node rendered it.
fn ask(rig: &mut Rig, case: &Case) -> (String, v1::ApprovalSnapshot) {
    let agent = rig.start(case);
    std::fs::write(&case.go, "").unwrap();
    let raised = wait("the card in the hub", Duration::from_secs(60), || {
        rig.raised(&agent)
    });
    assert_eq!(
        (raised.action.as_str(), raised.detail.as_str()),
        ("Bash", "ls")
    );
    let card = wait("the card in a window", Duration::from_secs(30), || {
        rig.card(&agent)
    });
    assert_eq!((card.action.as_str(), card.detail.as_str()), ("Bash", "ls"));
    (agent, card)
}

/// Allow (with answers signed for another request or the other verdict refused first), deny, and a key at the terminal first.
#[test]
fn the_person_answers_a_terminal_agents_permission_prompt_from_the_window() {
    let Some((mut rig, cases)) = rig("a", 3) else {
        return;
    };

    // 1 and 3: allow, after two answers that sign something else.
    let (agent, card) = ask(&mut rig, &cases[0]);
    let mut other = card.clone();
    other.approval_id = format!("{NODE}/ap-not-this-one");
    assert_eq!(
        rig.forged(&card, &other, Answer::Allow, true),
        Err("approval.signature_invalid".to_string()),
        "signed for another request"
    );
    assert_eq!(
        rig.forged(&card, &card, Answer::Deny, true),
        Err("approval.signature_invalid".to_string()),
        "signed for the other verdict"
    );
    assert!(rig.card(&agent).is_some(), "the card stays open");
    assert!(
        !cases[0].log.exists(),
        "the hook still waits: nothing was printed"
    );
    assert_eq!(rig.answer(&card, Answer::Allow), Ok(()));
    assert_eq!(rig.hook_line(&cases[0], Duration::from_secs(30)), ALLOW);

    // 2: deny.
    let (_, card) = ask(&mut rig, &cases[1]);
    assert_eq!(rig.answer(&card, Answer::Deny), Ok(()));
    assert_eq!(rig.hook_line(&cases[1], Duration::from_secs(30)), DENY);

    // 4: a key into the agent's terminal ends the card first; the late signed answer is refused and nothing is printed.
    let (agent, card) = ask(&mut rig, &cases[2]);
    assert_eq!(
        rig.session.command(
            NODE,
            Cmd::TerminalInput(v1::TerminalInput {
                terminal_id: format!("t-{agent}"),
                data: b"1".to_vec(),
            }),
            Duration::from_secs(15),
        ),
        Ok(())
    );
    assert_eq!(rig.hook_line(&cases[2], AT_ONCE), NOTHING);
    assert_eq!(
        rig.answer(&card, Answer::Allow),
        Err("approval.answered_elsewhere".to_string())
    );
    let text = std::fs::read_to_string(&cases[2].log).unwrap();
    assert_eq!(text.lines().collect::<Vec<_>>(), [NOTHING], "printed once");
}

/// The hub link down when the hook asks (no card, nothing printed at once), and dropped while a card is open (the card is withdrawn,
/// nothing printed).
#[test]
fn no_one_answers_while_the_hub_link_is_down() {
    let Some((mut rig, cases)) = rig("l", 2) else {
        return;
    };
    let data = rig.home.join("data");

    // 5: the link is down when the hook asks.
    let agent = rig.start(&cases[0]);
    rig.gate.close();
    rig.wait_online(false);
    wait(
        "the node to see its link down",
        Duration::from_secs(30),
        || {
            matches!(
                agora_node::link_state::LinkState::read(&data),
                Some(agora_node::link_state::LinkState::Down { .. })
            )
            .then_some(())
        },
    );
    let asked = Instant::now();
    std::fs::write(&cases[0].go, "").unwrap();
    assert_eq!(rig.hook_line(&cases[0], AT_ONCE), NOTHING);
    assert!(asked.elapsed() < AT_ONCE, "{:?}", asked.elapsed());

    // 6: the link back; a card is raised, then the link drops while it is open.
    rig.gate.open();
    rig.wait_online(true);
    let (second, card) = ask(&mut rig, &cases[1]);
    // The node's events arrive in order: the first agent's question, from before the second's start, raised no card.
    assert!(
        rig.raised(&agent).is_none(),
        "a card for the question asked while the link was down"
    );
    assert!(rig.events().iter().any(|b| matches!(b,
        Body::AgentStateChanged(s) if is_agent(&s.agent_id, &agent) && s.state == v1::AgentState::Blocked as i32)),
        "the hook reported blocked before it asked");
    let dropped = Instant::now();
    rig.gate.close();
    assert_eq!(rig.hook_line(&cases[1], AT_ONCE), NOTHING);
    assert!(dropped.elapsed() < AT_ONCE, "{:?}", dropped.elapsed());
    // Back on the link, the hub hears the card withdrawn (not approved, no signer), and no window shows it.
    rig.gate.open();
    rig.wait_online(true);
    let local = card.approval_id.split_once('/').unwrap().1.to_string();
    let withdrawn = wait("the card withdrawn", Duration::from_secs(60), || {
        rig.events().into_iter().find_map(|b| match b {
            Body::ApprovalResolved(r)
                if r.approval_id == local || r.approval_id == card.approval_id =>
            {
                Some(r)
            }
            _ => None,
        })
    });
    assert!(!withdrawn.approved);
    assert_eq!(withdrawn.signer_device_id, "");
    wait("no window to show it", Duration::from_secs(30), || {
        rig.card(&second).is_none().then_some(())
    });
}
