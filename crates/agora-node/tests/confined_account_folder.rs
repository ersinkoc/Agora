//! ADR-0134 Amendment A on Windows (t-603): a confined agent (ADR-0050, a restricted token) given account A reads and writes A's
//! folder and nothing else of the accounts, and the entry it was given on that folder is taken back when it ends; two agents sharing
//! that account keep their access until each ends itself. The first test is the same check as `sandboxed_agent.rs`'s
//! `a_confined_agent_gets_its_own_account_folder_and_nothing_else_of_the_accounts`, in `cmd.exe`, in a test binary of its own because
//! it switches the confinement on for its process. Only where the platform grants permissions folder by folder; elsewhere the tests
//! return at once.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "private_home/mod.rs"]
mod private_home;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use agora_adapters::Manifest;
use agora_core::NodeId;
use agora_node::sandbox::{Level, SandboxPolicy};
use agora_node::supervisor::{
    NodeLimits, RestartPolicy, StartRequest, Supervisor, SupervisorConfig, SupervisorError,
};
use agora_node::terminal::TerminalOptions;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

/// How many entries `p`'s own ACL has for SIDs the system cannot resolve to an account (an agent's SID shows as `S-1-5-21-...` in
/// `icacls`; inherited ones, `(I)`, are not counted).
fn agent_entries(p: &Path) -> usize {
    let out = Command::new("icacls").arg(p).output().unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.contains("S-1-5-21-") && !l.contains("(I)"))
        .count()
}

/// Whether `p` carries a mandatory label (the Low label a confined agent's write grant puts there).
fn labelled(p: &Path) -> bool {
    let out = Command::new("icacls").arg(p).output().unwrap();
    String::from_utf8_lossy(&out.stdout).contains("Mandatory Label")
}

/// A repository and a node home (data, worktrees and the accounts' folders in one folder, as the node lays it out) under a folder only
/// the user and SYSTEM may write in, with the confinement switched on; `None` where agents cannot be confined this way.
struct Home {
    base: PathBuf,
    repo: PathBuf,
    home: PathBuf,
    data: PathBuf,
    worktrees: PathBuf,
    store: agora_node::accounts::AccountStore,
}

impl Home {
    fn new(name: &str) -> Option<Self> {
        private_home::init();
        if !agora_platform::NARROW_GIT_WRITES || !agora_platform::ACCOUNT_FOLDER_GRANT {
            return None;
        }
        // The confinement is off by default until the maintainer switches it on; these tests switch it on for their own process.
        std::env::set_var("AGORA_WINDOWS_CONFINEMENT", "1");
        if !agora_platform::sandbox_supported() {
            eprintln!("skipped: agents cannot be confined on this machine");
            return None;
        }
        // cmd.exe's type treats a forward slash in the account path as an option.
        let base = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .components()
            .collect::<PathBuf>()
            .join(format!(
                "agora-confined-account-{name}-{}",
                std::process::id()
            ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        // No quotes in the agents' scripts: `cmd.exe` does not read the `\"` a quoted argument gets on its command line.
        assert!(!base.display().to_string().contains(' '));
        // Only the user, with Full control, and SYSTEM, as a node's home under the user's profile is: a folder every user may write
        // in refuses a confined start before anything runs (`broad_write_grant`).
        let who = Command::new("whoami").output().unwrap();
        let who = String::from_utf8_lossy(&who.stdout).trim().to_string();
        let out = Command::new("icacls")
            .arg(&base)
            .args(["/inheritance:r", "/grant:r"])
            .arg(format!("{who}:(OI)(CI)F"))
            .args(["/grant:r", "*S-1-5-18:(OI)(CI)F", "/Q"])
            .output()
            .unwrap();
        assert!(out.status.success(), "icacls: {out:?}");
        // `/inheritance:r` keeps explicit entries: under a parent whose DACL is not marked auto-inherited (a CI runner's target folder),
        // a new folder gets the parent's entries, `Users` writes included, as explicit copies (CI run 46961839303, t-783). Drop those too.
        for sid in ["*S-1-5-32-545", "*S-1-1-0", "*S-1-5-11"] {
            let out = Command::new("icacls")
                .arg(&base)
                .args(["/remove:g", sid, "/Q"])
                .output()
                .unwrap();
            assert!(out.status.success(), "icacls /remove:g {sid}: {out:?}");
        }
        std::env::set_var("GIT_CEILING_DIRECTORIES", env!("CARGO_TARGET_TMPDIR"));
        let repo = base.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let home = base.join("home");
        let data = home.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let store = agora_node::accounts::AccountStore::in_node(&data, Some(&home));
        let worktrees = home.join("worktrees");
        Some(Self {
            base,
            repo,
            home,
            data,
            worktrees,
            store,
        })
    }

    /// A supervisor with kind `acct` (its account folder in `RM_ACCT`) running `script` in `cmd.exe`, confined at `level` with the
    /// node's paths protected (`Level::Off`: not confined).
    fn supervisor(&self, script: &str, level: Level) -> Supervisor {
        let cfg = agora_node::daemon::NodeConfig {
            node_id: "node-1".into(),
            socket: self.home.join("node.sock"),
            data_dir: self.data.clone(),
            worktree_root: self.worktrees.clone(),
            manifests_dir: self.home.join("manifests"),
            projects: Vec::new(),
            limits: NodeLimits::default(),
            resume_all: false,
        };
        let policy = if level == Level::Off {
            SandboxPolicy::default()
        } else {
            SandboxPolicy {
                level,
                protect: agora_node::daemon::node_private_paths(&cfg),
                data_dir: Some(self.data.clone()),
                ..Default::default()
            }
        };
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("node-1"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(
            Manifest::parse(&format!(
                "kind = \"acct\"\ndisplay_name = \"Acct\"\nversion = \"1\"\nmin_engine = 4\n[process]\nlaunch = [\"cmd.exe\", \"/c\", {script:?}]\n\
                 [accounts]\nconfig_dir_env = \"RM_ACCT\"\n"
            ))
            .unwrap(),
        );
        sup.set_sandbox(policy);
        sup.set_accounts(self.store.clone());
        sup
    }

    fn request(&self, name: &str) -> StartRequest {
        StartRequest {
            kind: "acct".into(),
            checkout: self.repo.clone(),
            worktree_root: self.worktrees.clone(),
            name: name.into(),
            base: None,
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// Ticks `sup` until `done` holds, for up to 30 s.
fn until(sup: &mut Supervisor, done: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(30);
    while !done() && Instant::now() < end {
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(100));
    }
    done()
}

#[test]
fn a_confined_agent_gets_its_own_account_folder_and_nothing_else_of_the_accounts_on_windows() {
    let Some(h) = Home::new("own") else {
        return;
    };
    let store = &h.store;
    let (a, b) = (
        store.add("acct", "A").unwrap(),
        store.add("acct", "B").unwrap(),
    );
    let (a_root, b_root) = (
        store.ready_root(&a.id).unwrap(),
        store.ready_root(&b.id).unwrap(),
    );
    assert!(a_root.starts_with(h.home.join("accounts")) && !a_root.starts_with(&h.data));
    std::fs::write(a_root.join("secret-a"), "own-login").unwrap();
    std::fs::write(b_root.join("secret-b"), "other-login").unwrap();
    store.choose("acct", Some(&a.id)).unwrap();
    let script = format!(
        "echo %RM_ACCT%> root& type %RM_ACCT%\\secret-a > read-own 2>&1& (echo w> %RM_ACCT%\\written) 2>nul && echo yes> wrote-own& \
         type {} > read-other 2>&1& type {} > read-index 2>&1& (echo w> {}) 2>nul && echo yes> wrote-other& \
         echo done> finished& ping -n 30 127.0.0.1 > nul",
        b_root.join("secret-b").display(),
        h.data.join("accounts").join("index").display(),
        b_root.join("planted").display(),
    );
    let mut sup = h.supervisor(&script, Level::Worktree);
    sup.start(&h.request("a"), Instant::now()).unwrap();
    let wt = h.worktrees.join("a");
    assert!(
        until(&mut sup, || wt.join("finished").exists()),
        "the agent did not finish"
    );
    let read = |f: &str| std::fs::read_to_string(wt.join(f)).unwrap_or_default();
    assert_eq!(read("root").trim(), a_root.display().to_string());
    assert_eq!(
        read("read-own").trim(),
        "own-login",
        "the agent could not read its account"
    );
    assert!(
        wt.join("wrote-own").exists() && a_root.join("written").exists(),
        "the agent could not write its account"
    );
    assert!(
        !read("read-other").contains("other-login"),
        "the agent read another account"
    );
    assert!(
        !read("read-index").contains("acct"),
        "the agent read the accounts' index"
    );
    assert!(!wt.join("wrote-other").exists() && !b_root.join("planted").exists());
    assert_eq!(
        store.strictest(&a.id).unwrap(),
        Some(Level::Worktree),
        "the confined run did not hold the account"
    );
    assert_eq!(
        agent_entries(&a_root),
        1,
        "the account folder carries no entry for the agent"
    );
    // The agent ends: the entry it was given on its account folder is taken back with the rest.
    sup.end_confined();
    drop(sup);
    assert_eq!(
        agent_entries(&a_root),
        0,
        "the account folder kept the agent's entry"
    );
    assert!(!labelled(&a_root), "the account folder kept its label");

    // An unconfined launch of the account a confined run wrote: refused until the owner trusts it.
    let mut sup = h.supervisor("ping -n 30 127.0.0.1 > nul", Level::Off);
    let err = sup.start(&h.request("b"), Instant::now()).unwrap_err();
    assert_eq!(
        err,
        SupervisorError::AccountUnavailable("acct".into(), "confinement")
    );
    store.trust(&a.id).unwrap();
    let id = sup.start(&h.request("b"), Instant::now()).unwrap();
    sup.stop(&id).unwrap();
}

/// Unlike a worktree, an account folder can be shared: two confined agents of one kind use the same account at once. When the first
/// ends, only its own entry is taken back; the Low label (recorded as shared in the confinement ledger) and the second agent's entry
/// stay, so the second still writes its sign-in state. When the second ends, nothing of either is left on the folder.
#[test]
fn two_confined_agents_share_an_account_folder_until_the_last_one_ends() {
    let Some(h) = Home::new("shared") else {
        return;
    };
    let a = h.store.add("acct", "A").unwrap();
    let a_root = h.store.ready_root(&a.id).unwrap();
    h.store.choose("acct", Some(&a.id)).unwrap();
    // Each agent says it runs, waits (up to about 2 minutes) for `go` in its worktree, then writes its account folder.
    let script = "echo up> ready& (for /l %i in (1,1,120) do @if not exist go ping -n 2 127.0.0.1 > nul)& \
                  (echo w> %RM_ACCT%\\late) 2>nul && echo yes> wrote-late& echo done> finished& ping -n 30 127.0.0.1 > nul";
    let mut sup = h.supervisor(script, Level::Worktree);
    let first = sup.start(&h.request("x"), Instant::now()).unwrap();
    sup.start(&h.request("y"), Instant::now()).unwrap();
    let (x, y) = (h.worktrees.join("x"), h.worktrees.join("y"));
    assert!(
        until(&mut sup, || x.join("ready").exists()
            && y.join("ready").exists()),
        "the agents did not start"
    );
    assert_eq!(agent_entries(&a_root), 2, "one entry per agent");
    assert!(labelled(&a_root));

    // The first ends: its entry goes; the label and the second's entry stay.
    sup.stop(&first).unwrap();
    assert!(
        until(&mut sup, || agent_entries(&a_root) == 1),
        "the first agent's entry was not taken back"
    );
    assert!(
        labelled(&a_root),
        "the label went with the first agent while the second still runs"
    );
    std::fs::write(y.join("go"), "").unwrap();
    assert!(
        until(&mut sup, || y.join("finished").exists()),
        "the second agent did not finish"
    );
    assert!(
        y.join("wrote-late").exists() && a_root.join("late").exists(),
        "the second agent could no longer write its account"
    );

    // The last one ends: nothing of either is left on the folder.
    sup.end_confined();
    drop(sup);
    assert_eq!(agent_entries(&a_root), 0);
    assert!(!labelled(&a_root), "the account folder kept its label");
}
