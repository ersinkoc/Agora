#![allow(clippy::unwrap_used, clippy::expect_used)]
//! t-606 (ADR-0092 decision 4, option A, step A): an ACP agent nobody signed in, through a real node, the ACP bridge and the fake ACP
//! agent. Its start is refused as before and kept as a pending sign-in, announced with the agent methods; the owner's `AgentSignIn` (from
//! the local socket here, which is the owner) is checked against the method as announced, signs the agent in with `authenticate`, and
//! the start runs again under the same id. No real agent, account or token.

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_protocol::v1::{
    self, command_ok::Result as Ok_, command_request::Command as Cmd, event::Body, SignInOutcome,
};
use agora_protocol::ErrorCode;

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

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

struct Env {
    dir: PathBuf,
    repo: PathBuf,
    node: Node,
}

impl Drop for Env {
    fn drop(&mut self) {
        let ids: Vec<_> = self
            .node
            .supervisor
            .lock()
            .unwrap()
            .list()
            .into_iter()
            .filter(|v| v.running)
            .map(|v| v.id)
            .collect();
        for id in ids {
            let _ = self.node.supervisor.lock().unwrap().stop(&id);
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A node with `acp-signin` (signed in once `authenticate` names `fake-account`, remembered in a folder across its processes) and
/// `acp-signin-mem` (whose sign-in is forgotten with the process that made it: a new start still needs one).
fn env(tag: &str) -> Option<Env> {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return None;
    }
    std::env::set_var("AGORA_ACP_BRIDGE", AGORA);
    let dir = std::env::temp_dir().join(format!("agora-signin-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("demo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    let signed = dir.join("signed");
    std::fs::create_dir_all(&signed).unwrap();
    std::fs::create_dir_all(dir.join("manifests")).unwrap();
    fake_agent_bin::hide_installed_host(&dir, &dir.join("manifests"));
    let fake = fake_agent_bin::path();
    for (kind, extra) in [
        (
            "acp-signin",
            format!(
                ", \"--sign-in=agent\", {:?}",
                format!("--sign-in-dir={}", signed.display())
            ),
        ),
        ("acp-signin-mem", ", \"--sign-in=agent\"".to_string()),
        // t-606 step B: a terminal method too (`--login`, which signs it in for later processes), and one whose login fails slowly.
        (
            "acp-signin-term",
            format!(
                ", \"--sign-in=terminal\", {:?}",
                format!("--sign-in-dir={}", signed.display())
            ),
        ),
        (
            "acp-signin-term-fail",
            ", \"--sign-in=terminal\", \"--login-fail=1\", \"--login-wait-ms=3000\"".to_string(),
        ),
    ] {
        std::fs::write(
            dir.join(format!("manifests/{kind}.toml")),
            format!("kind = \"{kind}\"\ndisplay_name = \"Fake ACP\"\nversion = \"1\"\nmin_engine = 1\n[structured]\nacp = {{ argv = [{fake:?}, \"--acp\"{extra}] }}\n"),
        )
        .unwrap();
    }
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let node = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("wt"),
        manifests_dir: dir.join("manifests"),
        projects: vec![repo.clone()],
        limits: Default::default(),
    })
    .expect("start node");
    Some(Env { dir, repo, node })
}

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

impl Env {
    fn client(&self) -> Client {
        Client::connect(&self.dir.join("c.sock")).unwrap()
    }

    fn call(&self, cmd: Cmd) -> Result<v1::CommandOk, v1::ErrorInfo> {
        self.client().call(cmd).unwrap()
    }

    /// Starts `kind` in the project folder as the window does (`AgentLaunch`).
    fn launch(&self, kind: &str) -> Result<v1::CommandOk, v1::ErrorInfo> {
        let info = match self
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: self.repo.to_string_lossy().into_owned(),
                create_project_id: true,
                authorization: None,
            }))
            .unwrap()
            .result
        {
            Some(Ok_::DirectoryInfo(i)) => i,
            other => panic!("{other:?}"),
        };
        self.call(Cmd::AgentLaunch(v1::AgentLaunch {
            path: info.path.clone(),
            project_id: info.project_id.clone(),
            kind: kind.into(),
            ..Default::default()
        }))
    }

    fn bodies(&self) -> Vec<Body> {
        self.node
            .events
            .events_after(0)
            .into_iter()
            .filter_map(|e| e.body)
            .collect()
    }

    /// The announcements of pending sign-ins so far, oldest first.
    fn required(&self) -> Vec<v1::AgentSignInRequired> {
        self.bodies()
            .into_iter()
            .filter_map(|b| match b {
                Body::AgentSignInRequired(r) => Some(r),
                _ => None,
            })
            .collect()
    }

    fn ended(&self, agent: &str) -> Option<i32> {
        self.bodies().into_iter().find_map(|b| match b {
            Body::AgentSignInEnded(e) if e.agent_id == agent => Some(e.outcome),
            _ => None,
        })
    }

    fn sign_in(
        &self,
        agent: &str,
        method: &v1::SignInMethod,
        hash: Vec<u8>,
    ) -> Result<v1::CommandOk, v1::ErrorInfo> {
        self.call(Cmd::AgentSignIn(v1::AgentSignIn {
            agent_id: agent.into(),
            method_id: method.id.clone(),
            method_hash: hash,
            authorization: None,
        }))
    }
}

fn hash(m: &v1::SignInMethod) -> Vec<u8> {
    ring::digest::digest(
        &ring::digest::SHA256,
        &agora_protocol::sign_in::method_bytes(m),
    )
    .as_ref()
    .to_vec()
}

fn code(r: Result<v1::CommandOk, v1::ErrorInfo>) -> String {
    r.err().map(|e| e.code).unwrap_or_default()
}

/// The start is refused as before and kept; a method not announced, or a hash of anything but the method as announced, runs nothing;
/// the announced one signs the agent in and the start runs again under the same id, which is then the agent's.
#[test]
fn an_agent_nobody_signed_in_is_signed_in_from_the_window_and_starts_under_its_id() {
    let Some(env) = env("ok") else {
        return;
    };
    assert_eq!(
        code(env.launch("acp-signin")),
        ErrorCode::AgentSignInRequired.as_str()
    );
    let required = wait("the pending sign-in", || env.required().into_iter().next());
    assert_eq!(required.kind, "acp-signin");
    assert!(!required.project_id.is_empty());
    let ids: Vec<&str> = required.methods.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["fake-account", "api-key"]);
    assert!(required
        .methods
        .iter()
        .all(|m| m.kind == v1::SignInKind::Agent as i32
            && m.args.is_empty()
            && m.env_names.is_empty()));
    let agent = required.agent_id.clone();
    let method = &required.methods[0];
    // Not announced, or not the method as announced: refused, nothing runs.
    let mut other = method.clone();
    other.id = "login".into();
    assert_eq!(
        code(env.sign_in(&agent, &other, hash(&other))),
        ErrorCode::AgentSignInMethodUnknown.as_str()
    );
    let mut changed = method.clone();
    changed.description = "Something else".into();
    assert_eq!(
        code(env.sign_in(&agent, method, hash(&changed))),
        ErrorCode::AgentSignInApprovalMismatch.as_str()
    );
    assert_eq!(
        code(env.sign_in("agent-999", method, hash(method))),
        ErrorCode::AgentSignInNotPending.as_str()
    );
    // The method as announced.
    match env.sign_in(&agent, method, hash(method)).unwrap().result {
        Some(Ok_::AgentSignInAccepted(a)) => assert!(a.terminal_id.is_empty()),
        other => panic!("{other:?}"),
    }
    let outcome = wait("the sign-in's outcome", || env.ended(&agent));
    assert_eq!(outcome, SignInOutcome::Started as i32);
    assert!(env
        .bodies()
        .iter()
        .any(|b| matches!(b, Body::AgentStarted(s) if s.agent_id == agent)));
    assert!(env
        .node
        .supervisor
        .lock()
        .unwrap()
        .list()
        .iter()
        .any(|v| v.id.as_str() == agent && v.running));
    // It is over: a second sign-in of it finds nothing waiting.
    assert_eq!(
        code(env.sign_in(&agent, method, hash(method))),
        ErrorCode::AgentSignInNotPending.as_str()
    );
    // The next start is signed in already, and takes a new id.
    match env.launch("acp-signin").unwrap().result {
        Some(Ok_::AgentLaunch(r)) => assert_ne!(r.agent_id, agent),
        other => panic!("{other:?}"),
    }
}

/// A method the agent refuses ends the pending sign-in as failed; a sign-in the agent forgets with its process leaves the start still
/// needing one, which is announced again under the same id once (no loop).
#[test]
fn a_refused_or_forgotten_sign_in_ends_without_a_loop() {
    let Some(env) = env("fail") else {
        return;
    };
    assert_eq!(
        code(env.launch("acp-signin")),
        ErrorCode::AgentSignInRequired.as_str()
    );
    let required = wait("the pending sign-in", || env.required().into_iter().next());
    let api_key = required.methods.iter().find(|m| m.id == "api-key").unwrap();
    env.sign_in(&required.agent_id, api_key, hash(api_key))
        .unwrap();
    assert_eq!(
        wait("the refusal", || env.ended(&required.agent_id)),
        SignInOutcome::Failed as i32
    );

    assert_eq!(
        code(env.launch("acp-signin-mem")),
        ErrorCode::AgentSignInRequired.as_str()
    );
    let pending = wait("the second pending sign-in", || {
        env.required()
            .into_iter()
            .find(|r| r.kind == "acp-signin-mem")
    });
    let method = &pending.methods[0];
    env.sign_in(&pending.agent_id, method, hash(method))
        .unwrap();
    assert_eq!(
        wait("the outcome", || env.ended(&pending.agent_id)),
        SignInOutcome::StillRequired as i32
    );
    let again = wait("the new announcement", || {
        let all: Vec<_> = env
            .required()
            .into_iter()
            .filter(|r| r.agent_id == pending.agent_id)
            .collect();
        (all.len() == 2).then_some(all)
    });
    assert_eq!(again[1].kind, "acp-signin-mem");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        env.required()
            .iter()
            .filter(|r| r.agent_id == pending.agent_id)
            .count(),
        2,
        "announced again once, and nothing runs by itself"
    );
}

/// t-606 step B: a terminal method is announced with its arguments and variable names (never values); signing in with it runs the
/// kind's own program with them in a terminal of its own (`t-signin-agent-N`, no agent named), which ends before the start runs again
/// under the same id; its exit 0 signed the agent in.
#[test]
fn a_terminal_method_signs_the_agent_in_from_a_terminal_of_its_own() {
    let Some(env) = env("term") else {
        return;
    };
    assert_eq!(
        code(env.launch("acp-signin-term")),
        ErrorCode::AgentSignInRequired.as_str()
    );
    let required = wait("the pending sign-in", || env.required().into_iter().next());
    let login = required
        .methods
        .iter()
        .find(|m| m.id == "login")
        .expect("the terminal method");
    assert_eq!(login.kind, v1::SignInKind::Terminal as i32);
    assert_eq!(login.args, ["--login"]);
    assert_eq!(login.env_names, ["FAKE_LOGIN"]);
    let agent = required.agent_id.clone();
    let terminal = match env.sign_in(&agent, login, hash(login)).unwrap().result {
        Some(Ok_::AgentSignInAccepted(a)) => a.terminal_id,
        other => panic!("{other:?}"),
    };
    assert_eq!(terminal, format!("t-signin-{agent}"));
    assert_eq!(
        wait("the sign-in's outcome", || env.ended(&agent)),
        SignInOutcome::Started as i32
    );
    let bodies = env.bodies();
    let at = |want: &dyn Fn(&Body) -> bool| bodies.iter().position(want).expect("an event");
    let opened = at(
        &|b| matches!(b, Body::TerminalOpened(t) if t.terminal_id == terminal && t.agent_id.is_empty()),
    );
    let closed = at(&|b| matches!(b, Body::TerminalClosed(t) if t.terminal_id == terminal));
    let started = at(&|b| matches!(b, Body::AgentStarted(s) if s.agent_id == agent));
    assert!(
        opened < closed && closed < started,
        "{opened} {closed} {started}"
    );
    // The program it ran: the kind's own, with the method's argument last, and its variable set (the login writes only then).
    let ran: Vec<String> =
        serde_json::from_str(&std::fs::read_to_string(env.dir.join("signed/signed-in")).unwrap())
            .unwrap();
    assert_eq!(ran.first().map(String::as_str), Some("--acp"));
    assert_eq!(ran.last().map(String::as_str), Some("--login"));
}

/// t-10842 (the t-6472 follow-up): a terminal sign-in's process is written down at its spawn (the spawn record, t-6465) under the
/// sign-in's own id (`signin-agent-N`), never the waiting agent's: a node that ends while it runs leaves no row that the next node could
/// take for that agent's process (adopted into the ledger as the agent running), and the next node ends it as a sign-in's.
#[test]
fn a_terminal_sign_ins_process_is_recorded_under_its_own_id() {
    let Some(env) = env("term-record") else {
        return;
    };
    assert_eq!(
        code(env.launch("acp-signin-term-fail")),
        ErrorCode::AgentSignInRequired.as_str()
    );
    let required = wait("the pending sign-in", || env.required().into_iter().next());
    let login = required
        .methods
        .iter()
        .find(|m| m.id == "login")
        .expect("the terminal method");
    let agent = required.agent_id.clone();
    env.sign_in(&agent, login, hash(login)).unwrap();
    // The login runs 3 s: its row is there meanwhile.
    let rows = wait("the sign-in's process written down", || {
        let text =
            std::fs::read_to_string(env.dir.join("data").join("spawned-processes.json")).ok()?;
        let rows: Vec<serde_json::Value> = serde_json::from_str(&text).ok()?;
        let agents: Vec<String> = rows
            .iter()
            .filter_map(|r| r.get("agent")?.as_str().map(str::to_string))
            .collect();
        (!agents.is_empty()).then_some(agents)
    });
    assert_eq!(rows, [format!("signin-{agent}")]);
    assert_eq!(
        wait("the outcome", || env.ended(&agent)),
        SignInOutcome::Failed as i32
    );
}

/// t-606 step B: a terminal sign-in's terminal is no agent: a prompt for its id is refused while the person may type into it; a login
/// that exits 1 ends the pending sign-in as failed, its terminal closed.
#[test]
fn a_terminal_sign_in_takes_no_prompt_and_a_failed_login_fails() {
    let Some(env) = env("term-fail") else {
        return;
    };
    assert_eq!(
        code(env.launch("acp-signin-term-fail")),
        ErrorCode::AgentSignInRequired.as_str()
    );
    let required = wait("the pending sign-in", || env.required().into_iter().next());
    let login = required
        .methods
        .iter()
        .find(|m| m.id == "login")
        .expect("the terminal method");
    let agent = required.agent_id.clone();
    env.sign_in(&agent, login, hash(login)).unwrap();
    let pseudo = format!("signin-{agent}");
    let prompt = env.call(Cmd::AgentPrompt(v1::AgentPrompt {
        attachment_ids: Vec::new(),
        agent_id: pseudo.clone(),
        text: "hello".into(),
    }));
    assert_eq!(code(prompt), ErrorCode::AgentNotFound.as_str());
    assert!(env
        .call(Cmd::TerminalInput(v1::TerminalInput {
            terminal_id: format!("t-{pseudo}"),
            data: b"x".to_vec(),
        }))
        .is_ok());
    assert_eq!(
        wait("the outcome", || env.ended(&agent)),
        SignInOutcome::Failed as i32
    );
    assert!(env
        .bodies()
        .iter()
        .any(|b| matches!(b, Body::TerminalClosed(t) if t.terminal_id == format!("t-{pseudo}"))));
    assert!(!env
        .bodies()
        .iter()
        .any(|b| matches!(b, Body::AgentStarted(s) if s.agent_id == agent)));
}
