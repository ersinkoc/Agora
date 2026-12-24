//! ADR-0190 Amendment C (t-12314 step 2), end to end: a version 3 host's approval prompt is answered from the window over the
//! connection that carried it. A real hub (mTLS, in this process) behind a relay the test can close, and a real node (`agora node
//! run`, enrolled with `agora node enroll`) that trusts one device key; the agent is the fake host (`agora-fake-agent --from-agora`,
//! never a real WrongStack), started through a small script that answers the node's probe with `agoraVersions` `[1, 2, 3]` (the node
//! runs its probe with no `AGORA_` variable, so the fake host's own `AGORA_FAKE_HOST_PROBE` cannot reach it). Each case is a kind of
//! its own, with `[host] answers = true` unless it says otherwise, and a fake host script gated by files the test writes. What the
//! host saw is read from its log (`AGORA_FAKE_HOST_LOG`), what the window saw from the hub's events.
//!
//! 1. Allow once: the host gets `{decision: allow, scope: once}` and answers `accepted`; the card resolves approved.
//! 2. Allow for this session (offered): `scope: session`, and `AgentAlwaysAllowed`.
//! 3. A request without `session`: no ALWAYS on its card, an ALWAYS decision refused, then Deny: `{decision: deny}`, accepted.
//! 4. The terminal first: the host's `approval_resolved` withdraws the card; the late signed allow is answered elsewhere; no frame.
//! 5. Stale: the host retired the prompt (its resolution unreadable to the node) and answers the frame `stale`: answered elsewhere.
//! 6. The connection dropped (the host's grace ran out) and the hub link dropped: withdrawn, no signer, no frame.
//! 7. A kind without `answers`: `AGORA_HOST_PROTOCOL` 2, today's plain blocked report, no card, no channel.
//! 8. No trusted device (D1): no card, the connection closed after the acknowledgement, the state still blocked.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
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
use serde_json::{json, Value};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");
const NODE: &str = "laptop";

/// The prompt every case sends, with its `scopes` (`session` offered, or only `once`).
fn request(id: &str, session: bool) -> String {
    let scopes = if session {
        r#"["once", "session"]"#
    } else {
        r#"["once"]"#
    };
    format!(
        "{{ id = \"{id}\", kind = \"approval\", title = \"Run\", tool = \"Bash\", input = {{ command = \"ls\" }}, allow_note = true, \
         scopes = {scopes}, expires_ms = 0 }}"
    )
}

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

/// What a case is: whether its kind turns answers on, and its fake host script (`{go}` is replaced by the case's gate file).
struct Spec {
    answers: bool,
    script: String,
}

/// One case's kind, its gate file and its fake host log.
struct Case {
    kind: String,
    go: PathBuf,
    log: PathBuf,
}

impl Case {
    /// The fake host's log, one JSON object a line.
    fn lines(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    /// The first line of `kind` that `pick` accepts, once the host logged it.
    fn logged(&self, kind: &str, within: Duration, pick: impl Fn(&Value) -> bool) -> Value {
        wait(&format!("the host's {kind} line"), within, || {
            self.lines()
                .into_iter()
                .find(|l| l["kind"] == kind && pick(l))
        })
    }

    /// The `agora/answer` frames the host was sent, with its replies.
    fn answers(&self) -> Vec<Value> {
        self.lines()
            .into_iter()
            .filter(|l| l["kind"] == "answer")
            .collect()
    }
}

/// A hub, a node linked to it through a [`Gate`], one device (trusted on the machine or not), and a kind per case.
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

/// The rig for `specs`, or `None` where its parts cannot run (no local sockets or PTYs).
fn rig(tag: &str, trusted: bool, specs: &[Spec]) -> Option<(Rig, Vec<Case>)> {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        eprintln!("skipped: host_answers needs local sockets and PTYs");
        return None;
    }
    let dir = std::env::temp_dir().join(format!("ha-{tag}-{}", std::process::id()));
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

    let (device, _) = Device::generate().unwrap();
    if trusted {
        // The owner trusts this device's key on the machine, as `agora node trust` does.
        agora_node::approvals::trust_device(
            &home
                .join("data")
                .join(agora_node::approvals::TRUSTED_DEVICES_FILE),
            &device.id,
            &device.public_key_hex(),
        )
        .unwrap();
    }

    // The tool: answers the node's probe with versions 1 to 3 (no `AGORA_` variable reaches a probe), else is the fake host.
    let tool = dir.join("fakehost");
    std::fs::write(
        &tool,
        format!(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ] && [ \"$2\" = \"--json\" ]; then\n  \
             printf '%s\\n' '{{\"hostProtocol\":{{\"version\":1,\"agoraVersions\":[1,2,3]}}}}'\n  exit 0\nfi\n\
             exec '{}' \"$@\"\n",
            fake_agent_bin::path()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();

    let q = |s: &str| serde_json::to_string(s).unwrap();
    let mut cases = Vec::new();
    for (n, spec) in specs.iter().enumerate() {
        let case = Case {
            kind: format!("host{n}"),
            go: dir.join(format!("go-{n}")),
            log: dir.join(format!("host-{n}.log")),
        };
        let script = dir.join(format!("script-{n}.toml"));
        std::fs::write(
            &script,
            spec.script.replace("{go}", &q(&case.go.to_string_lossy())),
        )
        .unwrap();
        let (engine, answers) = if spec.answers {
            (51, "answers = true\n")
        } else {
            (42, "")
        };
        std::fs::write(
            home.join(format!("manifests/{}.toml", case.kind)),
            format!(
                "kind = \"{kind}\"\ndisplay_name = \"Host\"\nversion = \"1\"\nmin_engine = {engine}\n\
                 [process]\nlaunch = [{tool}, \"--host-script\", {script}]\n\
                 [process.env]\nAGORA_FAKE_HOST_LOG = {log}\nAGORA_FAKE_HOST_MESH = \"direct\"\nAGORA_LANG = \"en\"\n\
                 [host]\nargs = [\"--from-agora\"]\nprobe = [\"--version\", \"--json\"]\n\
                 version_path = \"hostProtocol.version\"\nversions_path = \"hostProtocol.agoraVersions\"\nmin = 1\n{answers}",
                kind = case.kind,
                tool = q(&tool.to_string_lossy()),
                script = q(&script.to_string_lossy()),
                log = q(&case.log.to_string_lossy()),
            ),
        )
        .unwrap();
        cases.push(case);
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
    Some((rig, cases))
}

/// Whether `id` (the hub's or the node's spelling) is `agent`'s.
fn is_agent(id: &str, agent: &str) -> bool {
    id == agent || id.ends_with(&format!("/{agent}"))
}

/// Whether `id` (the hub's or the node's spelling) is the card `card`'s.
fn is_card(id: &str, card: &v1::ApprovalSnapshot) -> bool {
    let local = card.approval_id.split_once('/').map_or("", |(_, l)| l);
    id == card.approval_id || id == local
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

    /// Starts `case`'s agent in host mode speaking `protocol`. A launch never waits for the probe, so one made before the node's
    /// warm-up probe answered runs as the screen kinds do (and the fake host never starts): such a start is stopped and tried again.
    fn start(&mut self, case: &Case, protocol: &str) -> String {
        for _ in 0..10 {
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
            let end = Instant::now() + Duration::from_secs(10);
            while Instant::now() < end {
                if let Some(start) = case.lines().into_iter().find(|l| l["kind"] == "start") {
                    assert_eq!(start["protocol"], protocol, "{start}");
                    return id;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = self.cli(&["agent", "stop", &id]);
            std::thread::sleep(Duration::from_millis(500));
        }
        panic!("{} never started in host mode", case.kind);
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

    /// The hub's `ApprovalResolved` for `card`, once it came.
    fn resolved(&self, card: &v1::ApprovalSnapshot) -> v1::ApprovalResolved {
        wait("the card's resolution", Duration::from_secs(60), || {
            self.events().into_iter().find_map(|b| match b {
                Body::ApprovalResolved(r) if is_card(&r.approval_id, card) => Some(r),
                _ => None,
            })
        })
    }

    /// Whether the hub heard `agent` blocked.
    fn blocked(&self, agent: &str) -> bool {
        self.events().iter().any(|b| matches!(b,
            Body::AgentStateChanged(s) if is_agent(&s.agent_id, agent) && s.state == v1::AgentState::Blocked as i32))
    }

    fn answer(&mut self, card: &v1::ApprovalSnapshot, answer: Answer) -> Result<(), String> {
        self.session.resolve_request(card, &self.device, answer)
    }
}

/// Starts `case`'s agent, lets its prompt go, and waits for the card in the hub and a window: `Bash`, `ls`, as the node rendered it.
fn ask(rig: &mut Rig, case: &Case) -> (String, v1::ApprovalSnapshot) {
    let agent = rig.start(case, "3");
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
    let prompt = case.logged("prompt", Duration::from_secs(30), |_| true);
    assert_eq!(prompt["channel"], true, "{prompt}");
    assert_eq!(
        prompt["ack"],
        json!({"jsonrpc": "2.0", "id": 1, "result": {"accepted": true}})
    );
    (agent, card)
}

/// The script of a prompt that then waits for its card to retire (by the window's answer).
fn answered(id: &str, session: bool) -> String {
    format!(
        "[[step]]\nprompt = \"approval\"\nrequest = {}\n[[step]]\nwait_answer = 120000\n",
        request(id, session)
    )
}

/// The script of a prompt that, once the test's gate file exists, is retired at the terminal (`by`) with `decision`.
fn retired(id: &str, step: &str) -> String {
    format!(
        "[[step]]\nprompt = \"approval\"\nrequest = {}\n[[step]]\nwait_file = {{go}}\n[[step]]\n{step}\n[[step]]\nwait_ms = 30000\n",
        request(id, true)
    )
}

/// The frame the host was sent, and its reply's status, of its one answer.
fn one_answer(case: &Case) -> (Value, Value) {
    let got = case.logged("answer", Duration::from_secs(30), |_| true);
    assert_eq!(
        case.answers().len(),
        1,
        "one frame only: {:?}",
        case.answers()
    );
    assert_eq!(got["frame"]["jsonrpc"], "2.0");
    assert_eq!(got["frame"]["method"], "agora/answer");
    assert!(got["frame"]["id"].is_u64(), "{got}");
    (
        got["frame"]["params"].clone(),
        got["reply"]["result"]["status"].clone(),
    )
}

/// Cases 1 to 7 on one node that trusts the device.
#[test]
fn a_version_3_host_s_approval_is_answered_from_the_window() {
    let specs = vec![
        // 0: Allow once.
        Spec {
            answers: true,
            script: answered("req-once", true),
        },
        // 1: Allow for this session.
        Spec {
            answers: true,
            script: answered("req-session", true),
        },
        // 2: no session offered: ALWAYS refused, then Deny.
        Spec {
            answers: true,
            script: answered("req-deny", false),
        },
        // 3: the terminal answers first.
        Spec {
            answers: true,
            script: retired("req-term", "terminal = \"allow\""),
        },
        // 4: retired with a resolution the node cannot read (a decision that is no word of `a-z_`), so the card stays up and the
        //    window's answer reaches the host inside its 2 s grace: `stale`.
        Spec {
            answers: true,
            script: retired("req-stale", "retire = \"X\""),
        },
        // 5: the same, but the window waits: the host closes the connection when its grace ends.
        Spec {
            answers: true,
            script: retired("req-drop", "retire = \"X\""),
        },
        // 6: a kind without `answers`: version 2, today's report.
        Spec {
            answers: false,
            script: answered("req-v2", true),
        },
        // 7: the hub link drops while the card is open.
        Spec {
            answers: true,
            script: answered("req-link", true),
        },
    ];
    let Some((mut rig, cases)) = rig("a", true, &specs) else {
        return;
    };

    // 1. Allow once: the card offers "Allow for this session" (the request lists it); the person allows once.
    let (agent, card) = ask(&mut rig, &cases[0]);
    let raised = rig.raised(&agent).unwrap();
    assert_eq!(
        raised.scopes,
        vec![
            v1::ApprovalScope::Once as i32,
            v1::ApprovalScope::Always as i32
        ]
    );
    assert_eq!(
        (
            raised.always_label.as_str(),
            raised.always_option_id.as_str()
        ),
        ("session", "session")
    );
    assert_eq!(rig.answer(&card, Answer::Allow), Ok(()));
    let (params, status) = one_answer(&cases[0]);
    assert_eq!(
        params,
        json!({"id": "req-once", "decision": "allow", "scope": "once"})
    );
    assert_eq!(status, "accepted");
    let r = rig.resolved(&card);
    assert!(r.approved);
    assert_eq!(r.signer_device_id, rig.device.id);
    assert_ne!(r.scope, v1::ApprovalScope::Always as i32);
    cases[0].logged("retired", Duration::from_secs(10), |l| l["by"] == "agora");

    // 2. Allow for this session: `scope: session`, and the agent is said to ask less.
    let (agent, card) = ask(&mut rig, &cases[1]);
    assert_eq!(rig.answer(&card, Answer::AllowAlways), Ok(()));
    let (params, status) = one_answer(&cases[1]);
    assert_eq!(
        params,
        json!({"id": "req-session", "decision": "allow", "scope": "session"})
    );
    assert_eq!(status, "accepted");
    // The node records these separately. A snapshot can include the resolution before the session grant arrives.
    let r = wait(
        "the resolution and session grant",
        Duration::from_secs(60),
        || {
            let events = rig.events();
            if !events.iter().any(|b| {
                matches!(b, Body::AgentAlwaysAllowed(a)
            if is_agent(&a.agent_id, &agent) && is_card(&a.approval_id, &card))
            }) {
                return None;
            }
            events.into_iter().find_map(|b| match b {
                Body::ApprovalResolved(r) if is_card(&r.approval_id, &card) => Some(r),
                _ => None,
            })
        },
    );
    assert!(r.approved);
    assert_eq!(r.scope, v1::ApprovalScope::Always as i32);

    // 3. No session offered: the card has no ALWAYS; one signed as if it had is refused and the card stays; then Deny.
    let (agent, card) = ask(&mut rig, &cases[2]);
    let raised = rig.raised(&agent).unwrap();
    assert!(raised.scopes.is_empty(), "{:?}", raised.scopes);
    assert_eq!(raised.always_label, "");
    let mut offered = card.clone();
    offered.scopes = vec![
        v1::ApprovalScope::Once as i32,
        v1::ApprovalScope::Always as i32,
    ];
    offered.always_label = "session".into();
    offered.always_option_id = "session".into();
    let (message, scope) = answer_message(&offered, Answer::AllowAlways).unwrap();
    assert_eq!(scope, v1::ApprovalScope::Always);
    let refused = rig.session.command(
        NODE,
        Cmd::ApprovalResolve(v1::ApprovalResolve {
            approval_id: card.approval_id.split_once('/').unwrap().1.to_string(),
            approved: true,
            signer_device_id: rig.device.id.clone(),
            signature: rig.device.sign(&message).unwrap(),
            scope: scope as i32,
            ..Default::default()
        }),
        Duration::from_secs(15),
    );
    assert!(refused.is_err(), "{refused:?}");
    assert!(
        cases[2].answers().is_empty(),
        "nothing sent for a refused decision"
    );
    assert!(rig.card(&agent).is_some(), "the card stays open");
    assert_eq!(rig.answer(&card, Answer::Deny), Ok(()));
    let (params, status) = one_answer(&cases[2]);
    assert_eq!(params, json!({"id": "req-deny", "decision": "deny"}));
    assert_eq!(status, "accepted");
    let r = rig.resolved(&card);
    assert!(!r.approved);
    assert_eq!(r.signer_device_id, rig.device.id);

    // 4. The terminal first: the host's resolution withdraws the card; the late signed allow is answered elsewhere; no frame.
    let (_, card) = ask(&mut rig, &cases[3]);
    std::fs::write(&cases[3].go, "").unwrap();
    let r = rig.resolved(&card);
    assert!(!r.approved);
    assert_eq!(r.signer_device_id, "");
    assert_eq!(
        rig.answer(&card, Answer::Allow),
        Err("approval.answered_elsewhere".to_string())
    );
    assert!(cases[3].answers().is_empty(), "{:?}", cases[3].answers());

    // 5. Stale: the prompt retired (the node could not read its resolution), the window's answer crosses it: the host says `stale`.
    let (_, card) = ask(&mut rig, &cases[4]);
    std::fs::write(&cases[4].go, "").unwrap();
    cases[4].logged("retired", Duration::from_secs(10), |_| true);
    assert_eq!(
        rig.answer(&card, Answer::Allow),
        Err("approval.answered_elsewhere".to_string())
    );
    let (_, status) = one_answer(&cases[4]);
    assert_eq!(status, "stale");
    let r = rig.resolved(&card);
    assert!(!r.approved);
    assert_eq!(r.signer_device_id, "");

    // 6a. The connection drops (the host's grace ends): the card is withdrawn, the late answer refused, no frame.
    let (_, card) = ask(&mut rig, &cases[5]);
    std::fs::write(&cases[5].go, "").unwrap();
    let r = rig.resolved(&card);
    assert!(!r.approved);
    assert_eq!(r.signer_device_id, "");
    cases[5].logged("channel_closed", Duration::from_secs(10), |l| {
        l["why"] == "grace"
    });
    assert_eq!(
        rig.answer(&card, Answer::Allow),
        Err("approval.answered_elsewhere".to_string())
    );
    assert!(cases[5].answers().is_empty());

    // 7. Not version 3: the run speaks 2; its prompt is today's plain blocked report, with no card and no channel.
    let agent = rig.start(&cases[6], "2");
    cases[6].logged("report", Duration::from_secs(30), |l| {
        l["event"] == "approval_request" && l["answer"]["result"]["accepted"] == true
    });
    wait(
        "the blocked state in the hub",
        Duration::from_secs(30),
        || rig.blocked(&agent).then_some(()),
    );
    std::thread::sleep(Duration::from_secs(1));
    assert!(rig.raised(&agent).is_none(), "no card at version 2");
    assert!(cases[6]
        .lines()
        .iter()
        .all(|l| l["kind"] != "prompt" || l["channel"] != true));

    // 6b. The hub link drops while a card is open: withdrawn (no signer), the held connection closed, no frame.
    let (_, card) = ask(&mut rig, &cases[7]);
    rig.gate.close();
    cases[7].logged("channel_closed", Duration::from_secs(30), |l| {
        l["why"] == "eof"
    });
    rig.gate.open();
    rig.wait_online(true);
    let r = rig.resolved(&card);
    assert!(!r.approved);
    assert_eq!(r.signer_device_id, "");
    assert!(cases[7].answers().is_empty());
}

/// 8. D1: no trusted device on the machine: no card, the connection closed after the acknowledgement, the state still blocked.
#[test]
fn no_card_when_no_device_is_trusted() {
    let specs = vec![Spec {
        answers: true,
        script: answered("req-d1", true),
    }];
    let Some((mut rig, cases)) = rig("d", false, &specs) else {
        return;
    };
    let agent = rig.start(&cases[0], "3");
    let prompt = cases[0].logged("prompt", Duration::from_secs(30), |_| true);
    assert_eq!(
        prompt["ack"],
        json!({"jsonrpc": "2.0", "id": 1, "result": {"accepted": true}})
    );
    cases[0].logged("channel_closed", Duration::from_secs(10), |l| {
        l["why"] == "eof"
    });
    wait(
        "the blocked state in the hub",
        Duration::from_secs(30),
        || rig.blocked(&agent).then_some(()),
    );
    std::thread::sleep(Duration::from_secs(1));
    assert!(
        rig.raised(&agent).is_none(),
        "no card without a trusted device"
    );
    assert!(cases[0].answers().is_empty());
}
