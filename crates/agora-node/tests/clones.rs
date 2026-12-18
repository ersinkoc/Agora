//! ADR-0171 (t-5890 step 2a): the node makes one new folder, and clones only what it checked, with every other protocol off, no
//! prompt, its own variables removed, bounded and cleaned progress, a cancel and a time limit, and removes what a failed clone wrote.
//! git is `agora-fake-agent`'s stand-in (`fake_git`), linked as `git` into a folder of each test's own; never a real git or network.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex, Once};
use std::time::Duration;

use agora_node::clones::{Clones, Protected};
use agora_protocol::v1;
use agora_protocol::ErrorCode;

/// A variable git must never see (the node's own).
const AGORA_VAR: &str = "AGORA_CLONE_TEST_TOKEN";

struct Bed {
    dir: PathBuf,
    work: PathBuf,
    clones: Clones,
    lines: Arc<Mutex<Vec<v1::RepoCloneProgress>>>,
    finished: mpsc::Receiver<v1::RepoCloneFinished>,
}

impl Bed {
    fn mode(&self, mode: &str) {
        std::fs::write(self.dir.join("bin").join("fake-git-mode.txt"), mode).unwrap();
    }

    fn args(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("bin").join("fake-git-args.txt"))
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn env(&self) -> String {
        std::fs::read_to_string(self.dir.join("bin").join("fake-git-env.txt")).unwrap()
    }

    fn clone(
        &self,
        address: &str,
        name: &str,
    ) -> Result<v1::RepoCloneStarted, agora_protocol::Error> {
        self.clones.start(&v1::RepoClone {
            address: address.into(),
            parent: self.work.to_string_lossy().into_owned(),
            name: name.into(),
            ..Default::default()
        })
    }

    fn outcome(&self) -> v1::RepoCloneFinished {
        self.finished
            .recv_timeout(Duration::from_secs(30))
            .expect("an outcome")
    }
}

impl Drop for Bed {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn bed(limit: Duration) -> Bed {
    bed_with_data(limit, None)
}

/// A bed whose node keeps its data (and so its clone staging) in `data` instead of the bed's own folder.
fn bed_with_data(limit: Duration, data: Option<PathBuf>) -> Bed {
    static ONCE: Once = Once::new();
    // Set once, before any git of this binary starts, and never removed.
    ONCE.call_once(|| std::env::set_var(AGORA_VAR, "s3cr3t"));
    static N: AtomicU32 = AtomicU32::new(0);
    // Beside the fake agent's binary, so the link below is on the same volume and outside /tmp.
    let base = fake_agent_bin::path_buf()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!(
        "agora-clones-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["bin", "data", "work", "node/worktrees"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    let git = dir
        .join("bin")
        .join(format!("git{}", std::env::consts::EXE_SUFFIX));
    // A hard link, not a copy: a freshly written copy can still be open for writing in another test's fork ("text file busy").
    if std::fs::hard_link(fake_agent_bin::path_buf(), &git).is_err() {
        std::fs::copy(fake_agent_bin::path_buf(), &git).unwrap();
    }
    settle_first_run(&git);
    // Spelled as the node answers paths and a window shows them: without Windows' verbatim `\\?\` prefix.
    let dir = agora_platform::canonicalize_plain(&dir).unwrap();
    let lines = Arc::new(Mutex::new(Vec::new()));
    let (tx, finished) = mpsc::channel();
    let tx = Mutex::new(tx);
    let seen = Arc::clone(&lines);
    let git = dir.join("bin").join(git.file_name().unwrap());
    let clones = Clones::new(
        "laptop".into(),
        data.unwrap_or_else(|| dir.join("data")),
        Protected {
            home: None,
            node_home: dir.join("node"),
            worktree_root: dir.join("node").join("worktrees"),
        },
        None,
    )
    .with_git(Arc::new(move || Some(git.clone())), limit)
    .with_output(Arc::new(move |l| seen.lock().unwrap().push(l)))
    .with_finished(Arc::new(move |f| {
        let _ = tx.lock().unwrap().send(f.clone());
    }));
    Bed {
        work: dir.join("work"),
        dir,
        clones,
        lines,
        finished,
    }
}

/// macOS' system policy can refuse (kill, signal 9, no output) a program at the moment it is first run at a path it has not judged
/// yet, most often when many are started at once (the kernel log says "AppleSystemPolicy: Security policy would not allow process").
/// The fake `git` is such a program in every bed (a link at a new path), so it is run once here, harmlessly (`--version`), and again
/// while the system says no: the clone a test then starts is the first run of nothing. Only a start that was killed is repeated.
fn settle_first_run(git: &Path) {
    for _ in 0..50 {
        match std::process::Command::new(git).arg("--version").output() {
            Ok(o) if o.status.success() => return,
            _ => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn code(e: &agora_protocol::Error) -> ErrorCode {
    e.code.clone()
}

#[test]
fn a_new_folder_is_made_once_and_only_as_one_plain_part() {
    let b = bed(Duration::from_secs(30));
    let ask = |parent: &Path, name: &str| {
        b.clones.folder_create(&v1::FolderCreate {
            parent: parent.to_string_lossy().into_owned(),
            name: name.into(),
            ..Default::default()
        })
    };
    let made = ask(&b.work, "new-project").unwrap();
    assert_eq!(PathBuf::from(&made.path), b.work.join("new-project"));
    assert!(b.work.join("new-project").is_dir());
    // Never reused.
    let again = ask(&b.work, "new-project").unwrap_err();
    assert_eq!(code(&again), ErrorCode::FilesFolderExists);
    std::fs::write(b.work.join("a-file"), "x").unwrap();
    assert_eq!(
        code(&ask(&b.work, "a-file").unwrap_err()),
        ErrorCode::FilesFolderExists
    );
    for (name, reason) in [
        ("", "empty"),
        ("a/b", "separator"),
        ("..", "dot"),
        ("a\nb", "refused"),
    ] {
        let e = ask(&b.work, name).unwrap_err();
        assert_eq!(code(&e), ErrorCode::FilesFolderName, "{name:?}");
        assert!(format!("{e:?}").contains(reason), "{name:?}: {e:?}");
    }
    // Only an absolute folder that exists, never one of the node's own.
    assert_eq!(
        code(&ask(Path::new("work"), "x").unwrap_err()),
        ErrorCode::ProtocolInvalidMessage
    );
    assert_eq!(
        code(&ask(&b.work.join("missing"), "x").unwrap_err()),
        ErrorCode::ProtocolInvalidMessage
    );
    let own = ask(&b.dir.join("node"), "x").unwrap_err();
    assert!(
        format!("{own:?}").contains("directory.protected"),
        "{own:?}"
    );
    assert!(!b.dir.join("node").join("x").exists());
}

#[test]
fn the_policy_switches_each_off() {
    let b = bed(Duration::from_secs(30));
    let clones = Clones::new(
        "laptop".into(),
        b.dir.join("data"),
        Protected::default(),
        None,
    )
    .with_off(true, true);
    let e = clones
        .folder_create(&v1::FolderCreate {
            parent: b.work.to_string_lossy().into_owned(),
            name: "x".into(),
            ..Default::default()
        })
        .unwrap_err();
    assert_eq!(code(&e), ErrorCode::NodePolicyDenied);
    assert!(format!("{e:?}").contains("folder_create_off"));
    let e = clones
        .start(&v1::RepoClone {
            address: "owner/repo".into(),
            parent: b.work.to_string_lossy().into_owned(),
            ..Default::default()
        })
        .unwrap_err();
    assert!(format!("{e:?}").contains("git_clone_off"));
    // And in the policy file: a typo is off too.
    std::fs::write(
        b.dir.join("policy.txt"),
        "files.folder_create = maybe\ngit.clone = on\n",
    )
    .unwrap();
    let p = agora_node::daemon::read_policy(&b.dir.join("policy.txt"));
    assert!(p.folder_create_off && !p.git_clone_off);
}

#[test]
fn a_clone_runs_git_with_every_other_protocol_off_and_no_prompt() {
    let b = bed(Duration::from_secs(30));
    b.mode("ok");
    let started = b.clone("owner/repo", "").unwrap();
    assert_eq!(started.address, "https://github.com/owner/repo.git");
    assert_eq!(PathBuf::from(&started.path), b.work.join("repo"));
    let f = b.outcome();
    assert_eq!(f.clone_id, started.clone_id);
    assert!(f.error_code.is_empty(), "{f:?}");
    assert_eq!(f.address, "https://github.com/owner/repo.git");
    assert!(b.work.join("repo").join("README").is_file());
    let args = b.args();
    for w in [
        "protocol.allow=never",
        "protocol.https.allow=always",
        "protocol.ssh.allow=always",
        "protocol.file.allow=never",
        "protocol.ext.allow=never",
        "clone",
        "--progress",
        "--",
        "https://github.com/owner/repo.git",
    ] {
        assert!(args.iter().any(|a| a == w), "{w} in {args:?}");
    }
    assert!(
        !args
            .iter()
            .any(|a| a == "--recurse-submodules" || a == "--branch"),
        "{args:?}"
    );
    // The address comes after `--`, the target last: its name only, since git runs in the node's own staging (t-6112), whose path
    // never reaches a progress line.
    let dash = args.iter().position(|a| a == "--").unwrap();
    assert_eq!(args[dash + 1], "https://github.com/owner/repo.git");
    assert_eq!(args.last().map(String::as_str), Some("repo"));
    assert!(b
        .lines
        .lock()
        .unwrap()
        .iter()
        .all(|l| !l.line.contains("clone-staging")));
    // The staging is gone once the clone is in place.
    assert_eq!(
        std::fs::read_dir(b.dir.join("data").join("clone-staging"))
            .unwrap()
            .count(),
        0
    );
    let env = b.env();
    assert!(!env.lines().any(|n| n == AGORA_VAR), "{env}");
    assert!(env.lines().any(|n| n == "GIT_TERMINAL_PROMPT"));
    assert!(env.lines().any(|n| n == "GIT_ALLOW_PROTOCOL"));
    // Progress: bounded in rate, numbered, read for its percent; the last line always comes.
    let lines = b.lines.lock().unwrap().clone();
    assert!(!lines.is_empty());
    assert!(lines.windows(2).all(|w| w[0].seq < w[1].seq));
    assert!(lines
        .iter()
        .all(|l| l.clone_id == started.clone_id && l.line.len() <= 200));
    assert_eq!(lines.last().unwrap().percent, 100);
}

#[test]
fn a_branch_and_submodules_go_to_git_only_when_asked() {
    let b = bed(Duration::from_secs(30));
    b.mode("ok");
    b.clones
        .start(&v1::RepoClone {
            address: "git@github.com:owner/repo.git".into(),
            parent: b.work.to_string_lossy().into_owned(),
            name: "mine".into(),
            branch: "release/1.2".into(),
            submodules: true,
            ..Default::default()
        })
        .unwrap();
    assert!(b.outcome().error_code.is_empty());
    let args = b.args();
    let at = args.iter().position(|a| a == "--branch").unwrap();
    assert_eq!(args[at + 1], "release/1.2");
    assert!(args.iter().any(|a| a == "--recurse-submodules"));
    assert!(b.work.join("mine").join("README").is_file());
    // A branch that is an option is refused before git runs.
    let e = b
        .clones
        .start(&v1::RepoClone {
            address: "owner/repo".into(),
            parent: b.work.to_string_lossy().into_owned(),
            name: "other".into(),
            branch: "--upload-pack=touch".into(),
            ..Default::default()
        })
        .unwrap_err();
    assert_eq!(code(&e), ErrorCode::ProtocolInvalidMessage);
}

#[test]
fn a_refused_credential_says_so_and_what_git_wrote_is_removed() {
    let b = bed(Duration::from_secs(30));
    b.mode("auth");
    b.clone("https://github.com/o/private.git", "").unwrap();
    let f = b.outcome();
    assert_eq!(f.error_code, "git.clone_auth");
    assert_eq!(f.exit_code, 128);
    assert!(
        !b.work.join("private").exists(),
        "the folder it made is removed"
    );
}

#[test]
fn a_failed_clone_into_an_empty_folder_keeps_the_folder_and_removes_what_it_wrote() {
    let b = bed(Duration::from_secs(30));
    b.mode("secret");
    std::fs::create_dir(b.work.join("empty")).unwrap();
    b.clone("owner/repo", "empty").unwrap();
    let f = b.outcome();
    assert_eq!(
        (f.error_code.as_str(), f.detail.as_str(), f.exit_code),
        ("git.clone_failed", "exit", 128)
    );
    assert!(b.work.join("empty").is_dir());
    assert_eq!(std::fs::read_dir(b.work.join("empty")).unwrap().count(), 0);
    // No line carries the password git printed.
    let lines = b.lines.lock().unwrap().clone();
    assert!(!lines.is_empty());
    assert!(
        lines.iter().all(|l| !l.line.contains("hunter2")),
        "{lines:?}"
    );
}

/// agent-224's review of step 2a: the removal after a failure never follows a link. Here git puts a link to another folder (a
/// junction on Windows) where the target was, then fails: that folder keeps everything, whether the node made the target or was
/// given it empty.
#[test]
fn a_failed_clone_never_removes_through_a_link_put_at_its_target() {
    let b = bed(Duration::from_secs(30));
    let victim = b.dir.join("victim");
    std::fs::create_dir(&victim).unwrap();
    std::fs::write(victim.join("keep"), "x").unwrap();
    b.mode(&format!(
        "swap {} {}",
        victim.display(),
        b.work.join("made").display()
    ));
    b.clone("owner/made", "").unwrap();
    assert_eq!(b.outcome().error_code, "git.clone_failed");
    std::fs::create_dir(b.work.join("given")).unwrap();
    b.mode(&format!(
        "swap {} {}",
        victim.display(),
        b.work.join("given").display()
    ));
    b.clone("owner/repo", "given").unwrap();
    assert_eq!(b.outcome().error_code, "git.clone_failed");
    assert_eq!(std::fs::read_to_string(victim.join("keep")).unwrap(), "x");
    assert_eq!(std::fs::read_dir(&victim).unwrap().count(), 1);
}

/// t-6112: git writes by path, so an agent that swaps a folder above the target for a link while git runs could move where git
/// writes. git clones into the node's own staging folder and the node moves what it cloned into the target folder it holds open:
/// nothing reaches the link's folder, and the clone is where that folder now is. (Windows refuses to rename a folder while a handle
/// below it is open, so there the swap itself fails and only the first check applies.)
#[test]
fn a_parent_swapped_for_a_link_while_git_runs_gets_nothing_outside() {
    let b = bed(Duration::from_secs(30));
    let victim = b.dir.join("victim");
    std::fs::create_dir(&victim).unwrap();
    b.mode(&format!(
        "swapparent {} {}",
        b.work.display(),
        victim.display()
    ));
    b.clone("owner/repo", "").unwrap();
    let f = b.outcome();
    assert_eq!(
        std::fs::read_dir(&victim).unwrap().count(),
        0,
        "nothing outside: {f:?}"
    );
    if !b.dir.join("bin").join("fake-git-swap-failed.txt").exists() {
        assert!(f.error_code.is_empty(), "{f:?}");
        let moved = b.dir.join("work-moved").join("repo");
        assert!(moved.join("README").is_file());
        assert_eq!(PathBuf::from(&f.path), moved);
    }
}

/// A clone's target is made by the node before git runs (git is given a folder the node made, not a name to make).
#[test]
fn the_node_makes_the_target_before_git_runs() {
    let b = bed(Duration::from_secs(30));
    b.mode("hang");
    let started = b.clone("owner/early", "").unwrap();
    assert!(b.work.join("early").is_dir());
    assert!(b
        .clones
        .cancel(&v1::RepoCloneCancel {
            clone_id: started.clone_id,
        })
        .is_ok());
    assert_eq!(b.outcome().detail, "cancelled");
    assert!(!b.work.join("early").exists());
}

/// Evidence audit, node file writes (T133, F1): a folder is never named for git's own directory. An address ending `/.git.git` has the
/// default folder name `.git` (the last part without its `.git`), and a clone's content that holds `HEAD`, `config` and `hooks/` makes
/// that folder a git directory the person's own git then reads in their parent folder (its `config` runs commands). A name git reads
/// as its own (`.git` in any case, which a volume that ignores case opens, and `GIT~1`, its short name on NTFS) is refused whether it
/// is typed or comes from the address, for a clone and for a new folder; a name that only looks like it is not.
#[test]
fn a_folder_named_for_gits_own_directory_is_refused_typed_or_from_the_address() {
    let b = bed(Duration::from_secs(30));
    b.mode("hang");
    for (address, name) in [
        ("https://host.example/x/.git.git", ""),
        ("owner/repo", ".git"),
        ("owner/repo", ".GIT"),
        ("owner/repo", ".Git"),
        ("owner/repo", "GIT~1"),
        ("owner/repo", "git~1"),
    ] {
        let e = b.clone(address, name).unwrap_err();
        assert_eq!(code(&e), ErrorCode::FilesFolderName, "{address} {name:?}");
        assert!(!b.work.join(".git").exists(), "{address} {name:?}");
        let made = b.clones.folder_create(&v1::FolderCreate {
            parent: b.work.to_string_lossy().into_owned(),
            name: if name.is_empty() {
                ".git".into()
            } else {
                name.into()
            },
            ..Default::default()
        });
        assert_eq!(
            code(&made.unwrap_err()),
            ErrorCode::FilesFolderName,
            "{name:?}"
        );
    }
    // The control: names that only look like it stay what they were.
    for name in [
        ".github",
        ".gitignore",
        "git",
        "my.git",
        ".git-keep",
        "git~2",
    ] {
        // On Windows the confined name check refuses every `<name>~<digit>` on purpose (8.3 short names, `valid_component`), so `git~2` is
        // refused there like `GIT~1`; everywhere else it is an ordinary name.
        if cfg!(windows) && name == "git~2" {
            let made = b.clone("owner/repo", name);
            assert_eq!(
                code(&made.unwrap_err()),
                ErrorCode::FilesFolderName,
                "{name:?}"
            );
            continue;
        }
        let started = b.clone("owner/repo", name).unwrap();
        assert!(b.work.join(name).is_dir(), "{name}");
        assert!(b
            .clones
            .cancel(&v1::RepoCloneCancel {
                clone_id: started.clone_id,
            })
            .is_ok());
        assert_eq!(b.outcome().detail, "cancelled");
    }
}

#[test]
fn a_clone_is_cancelled_or_stopped_at_its_limit_and_its_folder_removed() {
    let b = bed(Duration::from_secs(30));
    b.mode("hang");
    let started = b.clone("owner/repo", "").unwrap();
    // The fake makes its folder first; wait for it so the removal is what is tested.
    let until = std::time::Instant::now() + Duration::from_secs(20);
    while !b.work.join("repo").exists() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    b.clones
        .cancel(&v1::RepoCloneCancel {
            clone_id: started.clone_id.clone(),
        })
        .unwrap();
    let f = b.outcome();
    assert_eq!(
        (f.error_code.as_str(), f.detail.as_str()),
        ("git.clone_failed", "cancelled")
    );
    assert!(!b.work.join("repo").exists());
    // A clone the node does not run cannot be cancelled.
    let e = b
        .clones
        .cancel(&v1::RepoCloneCancel {
            clone_id: started.clone_id,
        })
        .unwrap_err();
    assert_eq!(code(&e), ErrorCode::ProtocolInvalidMessage);

    let b = bed(Duration::from_millis(500));
    b.mode("hang");
    b.clone("owner/repo", "").unwrap();
    let f = b.outcome();
    assert_eq!(
        (f.error_code.as_str(), f.detail.as_str()),
        ("git.clone_failed", "timeout")
    );
    assert!(!b.work.join("repo").exists());
}

#[test]
fn a_target_that_is_not_new_or_empty_and_a_refused_address_never_reach_git() {
    let b = bed(Duration::from_secs(30));
    std::fs::create_dir(b.work.join("full")).unwrap();
    std::fs::write(b.work.join("full").join("keep"), "x").unwrap();
    std::fs::write(b.work.join("file"), "x").unwrap();
    let e = b.clone("owner/repo", "full").unwrap_err();
    assert_eq!(code(&e), ErrorCode::GitCloneTarget);
    assert!(format!("{e:?}").contains("not_empty"));
    assert!(b.work.join("full").join("keep").is_file());
    let e = b.clone("owner/repo", "file").unwrap_err();
    assert!(format!("{e:?}").contains("not_folder"), "{e:?}");
    for (address, reason) in [
        ("", "empty"),
        ("--upload-pack=touch /tmp/x", "option"),
        ("https://tok@github.com/o/r", "userinfo"),
        ("file:///etc", "local"),
        ("/home/a/repo", "local"),
        ("ext::sh -c touch% /tmp/x", "scheme"),
    ] {
        let e = b.clone(address, "x").unwrap_err();
        assert_eq!(code(&e), ErrorCode::GitCloneAddress, "{address}");
        assert!(format!("{e:?}").contains(reason), "{address}: {e:?}");
    }
    assert!(
        !b.dir.join("bin").join("fake-git-args.txt").exists(),
        "git never ran"
    );
}

#[test]
fn a_clone_the_node_stop_cut_off_is_recorded_at_the_next_start() {
    let b = bed(Duration::from_secs(30));
    let markers = b.dir.join("data").join("clones");
    std::fs::create_dir_all(&markers).unwrap();
    std::fs::write(
        markers.join("cl-1796900000000-0"),
        "https://github.com/o/r.git\n/home/a/r\n",
    )
    .unwrap();
    std::fs::write(markers.join("not-a-clone"), "x").unwrap();
    // What git had cloned was only in the node's staging (t-6112), which the next start removes.
    let staged = b
        .dir
        .join("data")
        .join("clone-staging")
        .join("cl-1796900000000-0")
        .join("r");
    std::fs::create_dir_all(&staged).unwrap();
    std::fs::write(staged.join("README"), "x").unwrap();
    b.clones.finish_interrupted();
    assert!(!b.dir.join("data").join("clone-staging").exists());
    let f = b.outcome();
    assert_eq!(f.clone_id, "cl-1796900000000-0");
    assert_eq!(
        (f.error_code.as_str(), f.detail.as_str()),
        ("git.clone_failed", "interrupted")
    );
    assert!(b.finished.try_recv().is_err());
    assert_eq!(std::fs::read_dir(&markers).unwrap().count(), 0);
}

/// A folder on another volume than the bed's (`/dev/shm` or `/tmp` as tmpfs on Linux, or the system's temporary folder), if one is at
/// hand: the node's data folder put there makes its clone staging cross volumes.
fn other_volume(b: &Bed) -> Option<PathBuf> {
    let work = agora_platform::ConfinedDir::open_root(&b.work).ok()?;
    ["/dev/shm", "/tmp"]
        .into_iter()
        .map(PathBuf::from)
        .chain(std::iter::once(std::env::temp_dir()))
        .find(|p| {
            agora_platform::ConfinedDir::open_root(p)
                .and_then(|d| d.same_volume(&work))
                .is_ok_and(|same| !same)
        })
}

/// A bed whose node keeps its data on another volume, and that folder (removed when the test ends); `None` where there is none.
fn bed_across_volumes() -> Option<(Bed, Gone)> {
    let other = other_volume(&bed(Duration::from_secs(30)));
    let Some(other) = other else {
        eprintln!("no folder on another volume here; nothing checked");
        return None;
    };
    static N: AtomicU32 = AtomicU32::new(0);
    let data = other.join(format!(
        "agora-clones-data-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&data);
    Some((
        bed_with_data(Duration::from_secs(30), Some(data.clone())),
        Gone(data),
    ))
}

/// A folder removed when it goes out of scope.
struct Gone(PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// t-6112 step 2: git clones on the volume of the node's data folder; a target folder on another volume gets the clone copied in
/// through the handles (folders made new, files written new with their permission bits, links copied as links), and the staging
/// goes.
#[test]
fn a_target_on_another_volume_gets_a_copy_through_the_handles() {
    let Some((b, data)) = bed_across_volumes() else {
        return;
    };
    b.mode("oktree");
    b.clone("owner/repo", "").unwrap();
    let f = b.outcome();
    assert!(f.error_code.is_empty(), "{f:?}");
    let repo = b.work.join("repo");
    assert_eq!(PathBuf::from(&f.path), repo);
    assert_eq!(
        std::fs::read_to_string(repo.join("README")).unwrap(),
        "fake\n"
    );
    assert!(repo.join(".git").is_dir());
    assert!(repo.join("src").join("run.sh").is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(repo.join("src").join("run.sh"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o100, 0o100, "{mode:o}");
        assert_eq!(
            std::fs::read_link(repo.join("lnk")).unwrap(),
            PathBuf::from("README")
        );
    }
    assert_eq!(
        std::fs::read_dir(data.0.join("clone-staging"))
            .unwrap()
            .count(),
        0
    );
}

/// t-6112 step 2: a copy that cannot finish (here a socket in the clone, which no copy takes) is taken back through the handles: the
/// folder the node made goes and nothing of the clone is left in the project.
#[cfg(unix)]
#[test]
fn a_copy_that_cannot_finish_is_taken_back() {
    let Some((b, _data)) = bed_across_volumes() else {
        return;
    };
    b.mode("oksocket");
    b.clone("owner/repo", "").unwrap();
    let f = b.outcome();
    assert_eq!(
        (f.error_code.as_str(), f.detail.as_str()),
        ("git.clone_failed", "place")
    );
    assert!(!b.work.join("repo").exists());
    // Given an empty folder, it is kept, and empty.
    std::fs::create_dir(b.work.join("given")).unwrap();
    b.clone("owner/repo", "given").unwrap();
    assert_eq!(b.outcome().detail, "place");
    assert_eq!(std::fs::read_dir(b.work.join("given")).unwrap().count(), 0);
}
