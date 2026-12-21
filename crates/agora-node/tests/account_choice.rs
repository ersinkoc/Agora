//! ADR-0134 decisions 4 and 5 (M3.10): the account a window chooses for a launch, and the account a resumed run keeps. The "tool" is a
//! shell one-liner (never a real agent) that appends what it was started as (`S` for a start, `R` for a resume) and the account folder
//! the manifest's variable points at to a log, then waits, so each test asserts which account each launch used.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]
use agora_adapters::Manifest;
use agora_core::NodeId;
use agora_node::accounts::{AccountChoice, AccountStore};
use agora_node::supervisor::{
    NodeLimits, RestartPolicy, Restore, StartRequest, Supervisor, SupervisorConfig,
};
use agora_node::terminal::TerminalOptions;
use agora_protocol::ErrorCode;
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

impl Env {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("account-choice-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let store = AccountStore::in_data(&root.join("data"));
        Self { root, repo, store }
    }

    fn log(&self) -> PathBuf {
        self.root.join("launches.log")
    }

    fn launches(&self) -> Vec<String> {
        std::fs::read_to_string(self.log())
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    /// Waits until the log has `n` lines (or a few seconds passed) and returns them.
    fn wait_for(&self, sup: &mut Supervisor, n: usize) -> Vec<String> {
        let end = Instant::now() + Duration::from_secs(10);
        while self.launches().len() < n && Instant::now() < end {
            sup.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(30));
        }
        self.launches()
    }

    /// A supervisor with a kind `k` that keeps accounts apart (`RM_ACC_HOME`) and can resume a session.
    fn supervisor(&self) -> Supervisor {
        let log = self.log().to_string_lossy().into_owned();
        let argv = |tag: &str| {
            serde_json::to_string(&[
                "/bin/sh",
                "-c",
                &format!("echo \"{tag} [$RM_ACC_HOME]\" >> '{log}'; exec sleep 30"),
                "sh",
                "{session_id}",
            ])
            .unwrap()
        };
        let m = Manifest::parse(&format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 4\n[process]\nlaunch = {}\n\
             [resume]\nargv = {}\n[accounts]\nconfig_dir_env = \"RM_ACC_HOME\"\n",
            argv("S"),
            argv("R")
        ))
        .unwrap();
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("node-accounts"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(m);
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

    fn root_of(&self, id: &str) -> String {
        format!("[{}]", self.store.ready_root(id).unwrap().display())
    }

    /// Starts `name` with `choice`, as a window's launch does (the choice set around the start).
    fn start_with(
        &self,
        sup: &mut Supervisor,
        name: &str,
        choice: AccountChoice,
    ) -> Result<agora_core::AgentId, agora_protocol::Error> {
        sup.account_for_next_start(choice);
        let r = sup.start(&self.request(name), Instant::now());
        sup.forget_next_account();
        r.map_err(|e| e.to_protocol())
    }

    /// The agent `name` as the node brings it back from its session ledger after a restart (a run that was started and stopped), with
    /// the account the ledger recorded, and resumed.
    fn resumed(
        &self,
        sup: &mut Supervisor,
        name: &str,
        account: Option<&str>,
    ) -> Result<(), agora_protocol::Error> {
        let id = sup.start(&self.request(name), Instant::now()).unwrap();
        sup.stop(&id).unwrap();
        // A new node knows nothing of the run but what the ledger says.
        let mut fresh = self.supervisor();
        let project = agora_node::git::discover_checkout(&self.repo)
            .unwrap()
            .project;
        fresh
            .restore(Restore {
                account: account.map(str::to_string),
                picked: false,
                id: id.clone(),
                kind: "k".into(),
                project,
                folder: self.root.join("worktrees").join(name),
                directory: false,
                branch: format!("agent/{name}"),
                session: Some(SID.into()),
                carry_on: false,
                private_config: None,
                fork_of: None,
                moved: None,
            })
            .unwrap();
        let _ = std::fs::remove_file(self.log());
        let r = fresh
            .resume(&id, Instant::now())
            .map(|_| ())
            .map_err(|e| e.to_protocol());
        if r.is_ok() {
            self.wait_for(&mut fresh, 1);
            fresh.stop(&id).unwrap();
        }
        r
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn has_reason(e: &agora_protocol::Error, reason: &str) -> bool {
    e.params.get("reason") == Some(&reason.into())
}

/// A window's choice: an account is used whatever the kind's own choice is, `none` launches the ordinary configuration even when the
/// node chose an account, an account that is not there (or is another kind's) is refused and nothing starts, and a launch that names
/// none keeps the kind's choice, as before.
#[test]
fn a_window_chooses_the_account_or_none_and_never_gets_another() {
    let e = Env::new("window");
    let work = e.store.add("k", "Work").unwrap();
    let home = e.store.add("k", "Home").unwrap();
    let other = e.store.add("other-kind", "Other").unwrap();
    e.store.choose("k", Some(&work.id)).unwrap();
    let mut sup = e.supervisor();
    let a = e
        .start_with(&mut sup, "a", AccountChoice::Requested(home.id.clone()))
        .unwrap();
    let b = e
        .start_with(&mut sup, "b", AccountChoice::Ordinary)
        .unwrap();
    let c = e.start_with(&mut sup, "c", AccountChoice::Kind).unwrap();
    let got = e.wait_for(&mut sup, 3);
    assert!(
        got.contains(&format!("S {}", e.root_of(&home.id))),
        "{got:?}"
    );
    assert!(got.contains(&"S []".to_string()), "{got:?}");
    assert!(
        got.contains(&format!("S {}", e.root_of(&work.id))),
        "{got:?}"
    );
    // The run says which account it started with (`AgentStarted.account_id`): the id, or empty for none.
    let account_of = |sup: &Supervisor, id: &agora_core::AgentId| {
        sup.list()
            .into_iter()
            .find(|v| v.id == *id)
            .and_then(|v| v.account)
    };
    assert_eq!(account_of(&sup, &a), Some(home.id.clone()));
    assert_eq!(account_of(&sup, &b), Some(String::new()));
    assert_eq!(account_of(&sup, &c), Some(work.id.clone()));
    let before = sup.list().len();
    for (name, missing) in [
        ("d", "acct-ffffffffffffffff".to_string()),
        ("e", other.id.clone()),
    ] {
        let refused = e
            .start_with(&mut sup, name, AccountChoice::Requested(missing))
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::AgentAccountUnavailable);
        assert!(has_reason(&refused, "missing"), "{refused:?}");
    }
    assert_eq!(sup.list().len(), before, "nothing was started");
    // The choice was for those starts only: the next one without a choice is the kind's again.
    let f = sup.start(&e.request("f"), Instant::now()).unwrap();
    assert_eq!(account_of(&sup, &f), Some(work.id.clone()));
    for id in [a, b, c, f] {
        sup.stop(&id).unwrap();
    }
    // The node's record: the launch that named an account and the one refused, by id and kind only.
    let record = std::fs::read_to_string(e.root.join("data/accounts/audit.log")).unwrap();
    assert!(
        record.contains(&format!("launch {} kind=k done", home.id)),
        "{record}"
    );
    assert!(
        record.contains("launch acct-ffffffffffffffff kind=k missing"),
        "{record}"
    );
    assert!(
        !record.contains(&e.root.to_string_lossy().into_owned()),
        "{record}"
    );
}

/// ADR-0134 decision 5: a resumed run keeps the account its run started with, even after the kind's choice changed; one whose account
/// was removed since is refused (`removed`), never resumed under another; a run with no account resumes with none; and an entry from
/// an older node (no account recorded) resumes with the kind's choice, as before.
#[test]
fn a_resumed_run_keeps_its_account_or_is_refused() {
    let e = Env::new("resume");
    let work = e.store.add("k", "Work").unwrap();
    let home = e.store.add("k", "Home").unwrap();
    e.store.choose("k", Some(&home.id)).unwrap();
    let mut sup = e.supervisor();
    // Recorded `work` while the kind now launches with `home`.
    e.resumed(&mut sup, "r1", Some(&work.id)).unwrap();
    assert_eq!(e.launches(), vec![format!("R {}", e.root_of(&work.id))]);
    // Recorded none: none, whatever the kind's choice.
    e.resumed(&mut sup, "r2", Some("")).unwrap();
    assert_eq!(e.launches(), vec!["R []".to_string()]);
    // An older node's entry: the kind's choice, as before.
    e.resumed(&mut sup, "r3", None).unwrap();
    assert_eq!(e.launches(), vec![format!("R {}", e.root_of(&home.id))]);
    // `work` removed: refused with `removed`, nothing launched.
    e.store.remove(&work.id).unwrap();
    let refused = e.resumed(&mut sup, "r4", Some(&work.id)).unwrap_err();
    assert_eq!(refused.code, ErrorCode::AgentAccountUnavailable);
    assert!(has_reason(&refused, "removed"), "{refused:?}");
    assert!(e.launches().is_empty(), "{:?}", e.launches());
}
