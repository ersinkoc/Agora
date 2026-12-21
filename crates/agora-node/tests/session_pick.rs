//! ADR-0154: starting an agent with an earlier conversation of its kind. The "tool" is a shell one-liner (never a real agent) that
//! appends how it was started (`S` for a new conversation, `R` for a resume), the account folder its variable points at and its
//! arguments to a log, then waits; the conversation is a session file written here, in the account's folder.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]
use agora_adapters::Manifest;
use agora_core::NodeId;
use agora_node::accounts::{AccountChoice, AccountStore};
use agora_node::session_list::{self, Held, Open};
use agora_node::supervisor::{
    NodeLimits, RestartPolicy, Restore, StartRequest, Supervisor, SupervisorConfig, SupervisorError,
};
use agora_node::terminal::TerminalOptions;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const SID: &str = "11111111-2222-4333-8444-555555555555";

fn git(dir: &Path, args: &[&str]) {
    assert!(Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .status()
        .unwrap()
        .success());
}

struct Env {
    root: PathBuf,
    repo: PathBuf,
    store: AccountStore,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Env {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("session-pick-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let repo = std::fs::canonicalize(&repo).unwrap();
        let store = AccountStore::in_data(&root.join("data"));
        Self { root, repo, store }
    }

    fn log(&self) -> PathBuf {
        self.root.join("launches.log")
    }

    fn wait_for(&self, sup: &mut Supervisor, n: usize) -> Vec<String> {
        let end = Instant::now() + Duration::from_secs(10);
        let read = || {
            std::fs::read_to_string(self.log())
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        while read().len() < n && Instant::now() < end {
            sup.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(30));
        }
        read()
    }

    /// A supervisor with a kind `k` that keeps accounts apart (`PK_HOME`), lists its conversations in `{config_dir}/projects`, resumes
    /// one, and gives a new conversation an id of the node's choosing (`[session] id_args`), which a resume must never get.
    fn supervisor(&self) -> Supervisor {
        let log = self.log().to_string_lossy().into_owned();
        let argv = |tag: &str, tail: &[&str]| {
            let mut a = vec![
                "/bin/sh".to_string(),
                "-c".into(),
                format!("echo \"{tag} [$PK_HOME] $*\" >> '{log}'; exec sleep 30"),
                "sh".into(),
            ];
            a.extend(tail.iter().map(|s| s.to_string()));
            serde_json::to_string(&a).unwrap()
        };
        let m = Manifest::parse(&format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 4\n[process]\nlaunch = {}\n\
             [session]\nid_args = [\"--sid\", \"{{session_id}}\"]\n\
             [resume]\nargv = {}\n[accounts]\nconfig_dir_env = \"PK_HOME\"\n\
             [sessions]\nglob = \"{{config_dir}}/projects/*/*.jsonl\"\nconfig_dir = \"{{home}}/.pk\"\n\
             id = \"sessionId\"\ncwd = \"cwd\"\ntime = \"timestamp\"\n",
            argv("S", &[]),
            argv("R", &["{session_id}"])
        ))
        .unwrap();
        let plain = Manifest::parse(&format!(
            "kind = \"plain\"\ndisplay_name = \"P\"\nversion = \"1\"\nmin_engine = 4\n[process]\nlaunch = {}\n",
            argv("S", &[])
        ))
        .unwrap();
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("node-sessions"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(m);
        sup.register(plain);
        sup.set_accounts(self.store.clone());
        sup
    }

    fn request(&self, name: &str) -> StartRequest {
        StartRequest {
            kind: "k".into(),
            checkout: self.repo.clone(),
            worktree_root: self.root.join("worktrees"),
            name: name.into(),
            base: None,
        }
    }

    /// A conversation file of `session` in the account's folder, recorded in `cwd`.
    fn conversation(&self, account_root: &Path, session: &str, cwd: &Path) {
        let dir = account_root.join("projects").join("x");
        std::fs::create_dir_all(&dir).unwrap();
        let line = serde_json::json!({
            "type": "user", "cwd": cwd.to_string_lossy(), "sessionId": session,
            "timestamp": "2026-12-04T10:00:00.000Z", "message": {"role": "user", "content": "hi"}
        });
        let file = dir.join(format!("{session}.jsonl"));
        std::fs::write(&file, format!("{line}\n")).unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(600);
        std::fs::File::options()
            .write(true)
            .open(&file)
            .and_then(|f| f.set_modified(old))
            .unwrap();
    }
}

#[test]
fn a_picked_conversation_resumes_in_its_own_account_and_folder_and_is_then_held() {
    let e = Env::new("pick");
    let work = e.store.add("k", "Work").unwrap();
    let home = e.store.add("k", "Home").unwrap();
    let work_root = e.store.ready_root(&work.id).unwrap();
    e.conversation(&work_root, SID, &e.repo);
    let mut sup = e.supervisor();
    assert!(sup.keeps_sessions("k"));
    assert!(!sup.keeps_sessions("plain"), "no [sessions], no list");
    let project = agora_node::git::discover_checkout(&e.repo).unwrap().project;
    let in_work = AccountChoice::Requested(work.id.clone());
    let in_home = AccountChoice::Requested(home.id.clone());

    // Listed in the account it was written in, and in no other.
    let source = sup.sessions_source("k", &in_work).unwrap().unwrap();
    let listed = session_list::list(&source.source(), &e.repo, None);
    assert_eq!(
        listed.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(),
        [SID]
    );
    let other = sup.sessions_source("k", &in_home).unwrap().unwrap();
    assert!(session_list::list(&other.source(), &e.repo, Some(SID)).is_empty());
    // The list names the account it read, so a start uses that one even if the kind's chosen account changes in between.
    assert_eq!(source.account.as_deref(), Some(work.id.as_str()));
    e.store.choose("k", Some(&work.id)).unwrap();
    let chosen = sup
        .sessions_source("k", &AccountChoice::Kind)
        .unwrap()
        .unwrap();
    assert_eq!(chosen.account.as_deref(), Some(work.id.as_str()));
    e.store.choose("k", None).unwrap();
    let ordinary = sup
        .sessions_source("k", &AccountChoice::Kind)
        .unwrap()
        .unwrap();
    assert_eq!(ordinary.account, None);
    // An account that is gone is refused, and a list (unlike a start) leaves no account audit row.
    let gone = AccountChoice::Requested("acct-0000000000000000".into());
    assert!(sup.sessions_source("k", &gone).is_err());
    let audit = std::fs::read_to_string(e.root.join("data/accounts/audit.log")).unwrap_or_default();
    assert!(!audit.contains("acct-0000000000000000"), "{audit}");
    assert!(sup.sessions_source("plain", &in_work).unwrap().is_none());

    // Started with the kind's resume command and the picked id, in the account's folder; never with a new id of the node's.
    sup.account_for_next_start(in_work.clone());
    sup.session_for_next_start(SID.into());
    let id = sup.start_in_directory(&e.request("a"), project.clone(), Instant::now());
    sup.forget_next_session();
    sup.forget_next_account();
    let id = id.unwrap();
    let launches = e.wait_for(&mut sup, 1);
    assert_eq!(launches, [format!("R [{}] {SID}", work_root.display())]);
    assert!(!launches[0].contains("--sid"));
    assert_eq!(
        sup.session_of(&id).as_deref(),
        Some(SID),
        "its session from the start"
    );

    // Now an agent of the node holds it: a second pick of it is refused.
    let held = session_list::held_by(sup.running_sessions(), Vec::new());
    assert_eq!(
        session_list::open_state(SID, 0, &held, 0),
        Open::Held(Held::Running, id.as_str().to_string())
    );

    // A new conversation still gets the node's own id, as before.
    sup.account_for_next_start(in_work.clone());
    let fresh = sup.start_in_directory(&e.request("b"), project.clone(), Instant::now());
    sup.forget_next_account();
    fresh.unwrap();
    let launches = e.wait_for(&mut sup, 2);
    assert!(
        launches[1].starts_with("S [") && launches[1].contains("--sid "),
        "{launches:?}"
    );

    // A kind that cannot continue one, an id that could be read as an option, and a separate worktree are refused: nothing starts.
    for (kind, session) in [("plain", SID), ("k", "-rf")] {
        let mut req = e.request("c");
        req.kind = kind.into();
        sup.session_for_next_start(session.into());
        let r = sup.start_in_directory(&req, project.clone(), Instant::now());
        sup.forget_next_session();
        assert_eq!(
            r.unwrap_err(),
            SupervisorError::SessionNotFound(kind.into()),
            "{kind} {session}"
        );
    }
    sup.session_for_next_start(SID.into());
    let r = sup.start_selected_with_options(
        &e.request("d"),
        project,
        &e.repo,
        true,
        &Default::default(),
        Instant::now(),
        None,
    );
    sup.forget_next_session();
    assert_eq!(r.unwrap_err(), SupervisorError::SessionNotFound("k".into()));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(e.wait_for(&mut sup, 2).len(), 2, "nothing else started");
    for id in sup.list().into_iter().map(|v| v.id) {
        let _ = sup.stop(&id);
    }
}

/// #1289: only an agent that is live (running, restarting, starting or ending) holds its conversation: a stopped one does not, so
/// its conversation can be continued from the Agents list.
#[test]
fn a_stopped_agent_no_longer_holds_its_conversation() {
    let e = Env::new("ended-holds");
    let work = e.store.add("k", "Work").unwrap();
    let work_root = e.store.ready_root(&work.id).unwrap();
    e.conversation(&work_root, SID, &e.repo);
    let mut sup = e.supervisor();
    let project = agora_node::git::discover_checkout(&e.repo).unwrap().project;
    sup.account_for_next_start(AccountChoice::Requested(work.id.clone()));
    sup.session_for_next_start(SID.into());
    let id = sup
        .start_in_directory(&e.request("a"), project, Instant::now())
        .unwrap();
    sup.forget_next_session();
    sup.forget_next_account();
    e.wait_for(&mut sup, 1);
    assert_eq!(
        sup.running_sessions(),
        [(id.as_str().to_string(), SID.to_string())],
        "a live agent holds its conversation"
    );
    sup.stop(&id).unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while !sup.running_sessions().is_empty() && Instant::now() < end {
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(
        sup.running_sessions().is_empty(),
        "a stopped agent still holds its conversation: {:?}",
        sup.running_sessions()
    );
}

/// ADR-0154 decision 3: a picked conversation exists, so when its resume fails at once its restarts resume it again (or give up);
/// never `[resume] fresh_argv`, which would start a conversation from nothing under the picked id.
#[test]
fn a_picked_conversation_that_fails_at_once_is_never_started_fresh() {
    let launches = fails_at_once("fresh", |sup, project, e| {
        let mut req = e.request("q");
        req.kind = "q".into();
        sup.session_for_next_start(SID.into());
        let id = sup.start_in_directory(&req, project, Instant::now());
        sup.forget_next_session();
        id.unwrap();
    });
    assert!(
        launches.iter().all(|l| l == &format!("R {SID}")),
        "only ever resumed: {launches:?}"
    );
}

/// ADR-0179: even a session chosen by the node may have been switched in the terminal.
#[test]
fn a_restored_listable_conversation_that_fails_at_once_is_never_started_fresh() {
    for picked in [true, false] {
        let launches = fails_at_once(&format!("restored-{picked}"), |sup, project, e| {
            let id = agora_core::AgentId::new("agent-restored");
            sup.restore(Restore {
                account: None,
                picked,
                id: id.clone(),
                kind: "q".into(),
                project,
                folder: e.repo.clone(),
                directory: true,
                branch: String::new(),
                session: Some(SID.into()),
                carry_on: false,
                private_config: None,
                fork_of: None,
                moved: None,
            })
            .unwrap();
            sup.resume(&id, Instant::now()).unwrap();
        });
        assert!(
            launches.iter().all(|l| l == &format!("R {SID}")),
            "only ever resumed: {launches:?}"
        );
    }
}

/// Runs `start` against a kind whose resume exits at once (`R`), whose fresh start (`F`) and new start (`S`) keep running, and
/// returns every launch it made, once it was restarted at least once.
fn fails_at_once(
    name: &str,
    start: impl FnOnce(&mut Supervisor, agora_core::ProjectId, &Env),
) -> Vec<String> {
    let e = Env::new(name);
    let log = e.log().to_string_lossy().into_owned();
    let argv = |tag: &str, end: &str| {
        serde_json::to_string(&[
            "/bin/sh",
            "-c",
            &format!("echo \"{tag} $*\" >> '{log}'; {end}"),
            "sh",
            "{session_id}",
        ])
        .unwrap()
    };
    let m = Manifest::parse(&format!(
        "kind = \"q\"\ndisplay_name = \"Q\"\nversion = \"1\"\nmin_engine = 4\n[process]\nlaunch = {}\n\
         [resume]\nargv = {}\nfresh_argv = {}\n\
         [sessions]\nglob = \"{{config_dir}}/projects/*/*.jsonl\"\nconfig_dir = \"{{home}}/.q\"\n\
         id = \"sessionId\"\ncwd = \"cwd\"\ntime = \"timestamp\"\n",
        argv("S", "exec sleep 30"),
        argv("R", "exit 3"),
        argv("F", "exec sleep 30")
    ))
    .unwrap();
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-fresh"),
        restart: RestartPolicy {
            max_restarts: 3,
            base_delay: Duration::from_millis(10),
            max_delay: Duration::from_millis(20),
        },
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    sup.register(m);
    let project = agora_node::git::discover_checkout(&e.repo).unwrap().project;
    start(&mut sup, project, &e);
    // The first launch and its restarts.
    let launches = e.wait_for(&mut sup, 2);
    let end = Instant::now() + Duration::from_millis(500);
    while Instant::now() < end {
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(20));
    }
    let launches = e.wait_for(&mut sup, launches.len());
    assert!(launches.len() >= 2, "it was restarted: {launches:?}");
    launches
}
