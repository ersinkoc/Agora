#![allow(clippy::unwrap_used, clippy::expect_used)]
//! T16, F2460 (t-2098): an ACP agent nobody signed in, started confined, through a real node, the ACP bridge and the fake ACP agent.
//! Where a confined agent cannot open a browser (`agora_platform::CONFINED_OPENS_URLS`, macOS), a start whose methods are all
//! sign-ins in the agent (a browser) is refused as `agent.sign_in_confined`, naming only the methods, and nothing is kept: no
//! pending sign-in is announced and no agent is left. A kind with a terminal method keeps only that one. The same kind started
//! unconfined in the same node is the control: refused as `agent.sign_in_required` and kept with every method. Where a confined
//! agent can open a browser, confined starts are kept as the unconfined one is. No real agent, account or token.

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_protocol::v1::{self, command_request::Command as Cmd, event::Body};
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
        remove_agent_temps(&self.dir);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A node with three kinds of the fake ACP agent nobody signed in: `acp-open` (sign-ins in the agent, unconfined: the node's default
/// level is none), `acp-confined` (the same, confined to its folder by a kind line) and `acp-confined-term` (with a terminal method
/// too, confined). `None` where the node has no local socket or cannot confine an agent.
fn env(tag: &str) -> Option<Env> {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::sandbox_supported() {
        eprintln!("skipped: agents cannot be confined on this machine");
        return None;
    }
    std::env::set_var("AGORA_ACP_BRIDGE", AGORA);
    // Outside the system temp folder: on Linux a node whose home lies under a folder every agent may write (`/tmp`) refuses every
    // confined start (`agent.sandbox_unavailable`, threat model T16), as `sandboxed_agent.rs` notes.
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("agora-csi-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("demo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    // The node's own folder (data, manifests, worktrees) beside the project, never around it: a confined start in a folder inside
    // the node's home is refused as `directory.protected`.
    let home = dir.join("node");
    std::fs::create_dir_all(home.join("manifests")).unwrap();
    fake_agent_bin::hide_installed_host(&dir, &home.join("manifests"));
    let fake = fake_agent_bin::path();
    for (kind, sign_in) in [
        ("acp-open", "agent"),
        ("acp-confined", "agent"),
        ("acp-confined-term", "terminal"),
    ] {
        std::fs::write(
            home.join(format!("manifests/{kind}.toml")),
            format!("kind = \"{kind}\"\ndisplay_name = \"Fake ACP\"\nversion = \"1\"\nmin_engine = 1\n[structured]\nacp = {{ argv = [{fake:?}, \"--acp\", \"--sign-in={sign_in}\"] }}\n"),
        )
        .unwrap();
    }
    std::fs::create_dir_all(home.join("data")).unwrap();
    // ADR-0047 decision 1: a kind line only raises the default (none) for that kind. The bridge and the fake agent live under the
    // build's target folder, which a confined process may not otherwise read.
    std::fs::write(
        home.join("data/policy"),
        format!(
            "sandbox.kind.acp-confined = worktree\nsandbox.kind.acp-confined-term = worktree\nsandbox.read = {AGORA}, {fake}\n"
        ),
    )
    .unwrap();
    let node = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: dir.join("c.sock"),
        data_dir: home.join("data"),
        worktree_root: home.join("wt"),
        manifests_dir: home.join("manifests"),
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
    fn call(&self, cmd: Cmd) -> Result<v1::CommandOk, v1::ErrorInfo> {
        Client::connect(&self.dir.join("c.sock"))
            .unwrap()
            .call(cmd)
            .unwrap()
    }

    /// Starts `kind` in the project folder as the window does (`AgentLaunch`); the refusal it must be.
    fn refused(&self, kind: &str) -> v1::ErrorInfo {
        let info = match self
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: self.repo.to_string_lossy().into_owned(),
                create_project_id: true,
                authorization: None,
            }))
            .unwrap()
            .result
        {
            Some(v1::command_ok::Result::DirectoryInfo(i)) => i,
            other => panic!("{other:?}"),
        };
        self.call(Cmd::AgentLaunch(v1::AgentLaunch {
            path: info.path.clone(),
            project_id: info.project_id.clone(),
            kind: kind.into(),
            ..Default::default()
        }))
        .expect_err("a start of an agent nobody signed in is refused")
    }

    fn bodies(&self) -> Vec<Body> {
        self.node
            .events
            .events_after(0)
            .into_iter()
            .filter_map(|e| e.body)
            .collect()
    }

    /// The pending sign-ins announced for `kind` so far.
    fn required(&self, kind: &str) -> Vec<v1::AgentSignInRequired> {
        self.bodies()
            .into_iter()
            .filter_map(|b| match b {
                Body::AgentSignInRequired(r) if r.kind == kind => Some(r),
                _ => None,
            })
            .collect()
    }

    /// The agents of `kind` the supervisor holds, running or not.
    fn agents(&self, kind: &str) -> usize {
        self.node
            .supervisor
            .lock()
            .unwrap()
            .list()
            .iter()
            .filter(|v| v.kind == kind)
            .count()
    }
}

fn ids(r: &v1::AgentSignInRequired) -> Vec<&str> {
    r.methods.iter().map(|m| m.id.as_str()).collect()
}

fn text(e: &v1::ErrorInfo, key: &str) -> String {
    match e.params.get(key).and_then(|p| p.value.as_ref()) {
        Some(v1::param_value::Value::Str(s)) => s.clone(),
        other => panic!("{key}: {other:?}"),
    }
}

#[test]
fn a_confined_agent_that_signs_in_only_through_a_browser_is_refused_and_nothing_is_kept() {
    let Some(env) = env("agent") else {
        return;
    };
    // Control: the same agent unconfined is refused and kept, with every method.
    assert_eq!(
        env.refused("acp-open").code,
        ErrorCode::AgentSignInRequired.as_str()
    );
    let open = wait("the unconfined pending sign-in", || {
        env.required("acp-open").into_iter().next()
    });
    assert_eq!(ids(&open), ["fake-account", "api-key"]);

    let e = env.refused("acp-confined");
    if agora_platform::CONFINED_OPENS_URLS {
        assert_eq!(e.code, ErrorCode::AgentSignInRequired.as_str());
        let kept = wait("the confined pending sign-in", || {
            env.required("acp-confined").into_iter().next()
        });
        assert_eq!(ids(&kept), ["fake-account", "api-key"]);
        return;
    }
    assert_eq!(e.code, ErrorCode::AgentSignInConfined.as_str(), "{e:?}");
    // F2460: the methods only (no `how`, no command), as the unconfined refusal names them.
    let mut keys: Vec<&str> = e.params.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["methods"]);
    let methods = text(&e, "methods");
    assert!(
        methods.contains("Fake account") && methods.contains("API key"),
        "{methods:?}"
    );
    // Nothing is kept: no pending sign-in is announced (the unconfined one was within the wait above), no agent is held and none
    // started.
    std::thread::sleep(Duration::from_millis(500));
    assert!(env.required("acp-confined").is_empty());
    assert_eq!(env.agents("acp-confined"), 0);
    assert_eq!(env.required("acp-open").len(), 1);
    assert!(!env
        .bodies()
        .iter()
        .any(|b| matches!(b, Body::AgentStarted(_))));
}

#[test]
fn a_confined_agent_with_a_terminal_method_keeps_only_that_one() {
    let Some(env) = env("term") else {
        return;
    };
    assert_eq!(
        env.refused("acp-confined-term").code,
        ErrorCode::AgentSignInRequired.as_str()
    );
    let kept = wait("the pending sign-in", || {
        env.required("acp-confined-term").into_iter().next()
    });
    if agora_platform::CONFINED_OPENS_URLS {
        assert_eq!(ids(&kept), ["fake-account", "api-key", "login"]);
    } else {
        assert_eq!(ids(&kept), ["login"]);
        assert_eq!(kept.methods[0].kind, v1::SignInKind::Terminal as i32);
    }
}

/// Removes the private temp folder the node made for each agent that worked in a folder under `root` (`agent_temp`, in the system
/// temp folder). The node removes one only when it removes that worktree itself, which a test that deletes its whole folder never
/// lets it do, so every run left `agora-agent-*` folders behind. Only the folders named for this test's own worktrees are touched.
fn remove_agent_temps(root: &Path) {
    let mut todo = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = todo.pop() {
        for d in [Some(dir.clone()), std::fs::canonicalize(&dir).ok()]
            .into_iter()
            .flatten()
        {
            if let Some(temp) = agora_node::sandbox::agent_temp(&d) {
                let _ = std::fs::remove_dir_all(temp);
            }
        }
        if depth == 6 {
            continue;
        }
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                todo.push((e.path(), depth + 1));
            }
        }
    }
}
