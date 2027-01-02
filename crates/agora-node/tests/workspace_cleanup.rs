//! ADR-0064: the node's workspace clean-up against real Git repositories in temporary folders. Work is never removed (uncommitted
//! changes, untracked files, commits on no other branch, a detached HEAD's commits), a folder that is not the recorded worktree (a link
//! swapped in, rewritten Git links) is never acted on, the grace period is honoured on an injected clock, and only build output git
//! ignores goes from a workspace left behind.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use agora_node::git;
use agora_node::workspaces::{Action, Clean, Reason, State, Users, Workspaces};

const H: u64 = 60 * 60 * 1000;
const T0: u64 = 1_000 * H;

fn run_git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .env("GIT_AUTHOR_NAME", "fixture")
        .env("GIT_COMMITTER_NAME", "fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.com")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.com")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A checkout with one commit, a worktree folder and a node data folder, all in one temporary folder; and one worktree the node made
/// and recorded.
struct Rig {
    top: PathBuf,
    checkout: PathBuf,
    root: PathBuf,
    data: PathBuf,
    work: PathBuf,
    branch: String,
    ws: Workspaces,
}

impl Rig {
    fn new(name: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let top = std::env::temp_dir().join(format!(
            "agora-ws-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&top);
        let checkout = top.join("repo");
        fs::create_dir_all(&checkout).unwrap();
        run_git(&checkout, &["init", "-q", "-b", "main"]);
        fs::write(checkout.join("a.txt"), "a\n").unwrap();
        fs::write(checkout.join(".gitignore"), "/target/\n/node_modules/\n").unwrap();
        run_git(&checkout, &["add", "."]);
        run_git(&checkout, &["commit", "-q", "-m", "first"]);
        let root = top.join("worktrees");
        fs::create_dir_all(&root).unwrap();
        let data = top.join("data");
        fs::create_dir_all(&data).unwrap();
        let checkout = agora_platform::canonicalize_plain(&checkout).unwrap();
        let root = agora_platform::canonicalize_plain(&root).unwrap();
        let work = root.join("claude-1");
        let branch = "agent/claude-1".to_string();
        git::create_worktree(&checkout, &work, &branch, None).unwrap();
        let ws = Workspaces::open(&data, &root).unwrap();
        assert!(ws.record_made(&work, &checkout, &branch, T0));
        Self {
            top,
            checkout,
            root,
            data,
            work,
            branch,
            ws,
        }
    }

    /// The agent that worked there ended at `at`.
    fn ended(&self, at: u64) -> Users {
        let mut u = Users::default();
        u.ended(&self.work, at);
        u
    }

    fn clean(&self, users: &Users, now: u64, by_node: bool) -> Vec<Action> {
        let never = AtomicBool::new(false);
        self.ws
            .clean(
                &|| users.clone(),
                now,
                Clean {
                    by_node,
                    older_than_ms: None,
                    dry_run: false,
                    from_window: false,
                },
                &never,
            )
            .into_iter()
            .map(|o| o.action)
            .collect()
    }

    fn branch_exists(&self) -> bool {
        Command::new("git")
            .arg("-C")
            .arg(&self.checkout)
            .args(["show-ref", "--verify", "--quiet"])
            .arg(format!("refs/heads/{}", self.branch))
            .status()
            .unwrap()
            .success()
    }

    fn log(&self) -> String {
        fs::read_to_string(self.data.join("workspaces").join("workspaces.log")).unwrap_or_default()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.top);
    }
}

fn left_behind(r: Reason) -> Action {
    Action::Kept(State::LeftBehind(r))
}

#[test]
fn a_clean_workspace_goes_only_after_the_grace_period_and_keeps_its_branch() {
    let rig = Rig::new("grace");
    let users = rig.ended(T0);
    // First seen free at T0: the 24 hours run from there.
    assert_eq!(
        rig.clean(&users, T0, true),
        vec![Action::Kept(State::Waiting {
            until_ms: T0 + 24 * H
        })]
    );
    assert_eq!(
        rig.clean(&users, T0 + 23 * H, true),
        vec![Action::Kept(State::Waiting {
            until_ms: T0 + 24 * H
        })]
    );
    assert!(rig.work.is_dir());
    assert_eq!(rig.clean(&users, T0 + 24 * H, true), vec![Action::Removed]);
    assert!(!rig.work.exists());
    assert!(rig.branch_exists(), "a removal never deletes the branch");
    assert!(rig.log().contains("\tremoved\tnode\t"), "{}", rig.log());
    assert!(rig.ws.records().is_empty());
}

#[test]
fn an_agent_that_ended_later_starts_the_grace_period_again() {
    let rig = Rig::new("later-end");
    rig.clean(&rig.ended(T0), T0, true);
    // It was resumed and ended again at T0 + 20 h.
    let users = rig.ended(T0 + 20 * H);
    assert_eq!(
        rig.clean(&users, T0 + 30 * H, true),
        vec![Action::Kept(State::Waiting {
            until_ms: T0 + 44 * H
        })]
    );
    assert_eq!(rig.clean(&users, T0 + 44 * H, true), vec![Action::Removed]);
}

#[test]
fn a_workspace_in_use_is_never_removed() {
    let rig = Rig::new("in-use");
    let mut users = Users::default();
    // A helper working in a folder below the worktree keeps it in use.
    fs::create_dir_all(rig.work.join("sub")).unwrap();
    users.busy(&rig.work.join("sub"));
    for by_node in [true, false] {
        assert_eq!(
            rig.clean(&users, T0 + 1000 * H, by_node),
            vec![Action::Kept(State::InUse)]
        );
    }
    assert!(rig.work.is_dir());
    assert_eq!(
        rig.clean(&Users::unknown(), T0 + 1000 * H, false),
        vec![Action::Kept(State::InUse)]
    );
}

#[test]
fn uncommitted_and_untracked_work_is_never_removed() {
    let rig = Rig::new("dirty");
    fs::write(rig.work.join("new.txt"), "untracked\n").unwrap();
    let users = rig.ended(T0);
    for by_node in [true, false] {
        assert_eq!(
            rig.clean(&users, T0 + 1000 * H, by_node),
            vec![left_behind(Reason::Changes)]
        );
    }
    fs::remove_file(rig.work.join("new.txt")).unwrap();
    fs::write(rig.work.join("a.txt"), "edited\n").unwrap();
    assert_eq!(
        rig.clean(&users, T0 + 1000 * H, false),
        vec![left_behind(Reason::Changes)]
    );
    assert_eq!(
        fs::read_to_string(rig.work.join("a.txt")).unwrap(),
        "edited\n"
    );
}

/// Evidence audit, node file writes (T72, F3): a change git hides is still a change. `git update-index --assume-unchanged` (and
/// `--skip-worktree` on a file that is there) makes `git status` and `git worktree remove` report nothing for an edited tracked file, so
/// the clean-up would remove the edit with the worktree. The control: a file a sparse checkout left out (skip-worktree and absent from
/// the disk) is no change, and a worktree with nothing hidden goes as before.
#[test]
fn an_edit_git_status_cannot_see_is_never_removed() {
    for (flag, name) in [
        ("--assume-unchanged", "hidden-assume"),
        ("--skip-worktree", "hidden-skip"),
    ] {
        let rig = Rig::new(name);
        fs::write(rig.work.join("a.txt"), "edited\n").unwrap();
        run_git(&rig.work, &["update-index", flag, "a.txt"]);
        // The flag is set (`h`: assume-unchanged, `S`: skip-worktree, in `ls-files -v`), and git status sees nothing of this file. Asked of
        // the file itself: on Windows a status of the whole folder can show other things (line-ending notes, untracked files) that
        // are not what this test is about.
        let listed = run_git(&rig.work, &["ls-files", "-v", "--", "a.txt"]);
        assert!(
            listed.starts_with('h') || listed.starts_with('S'),
            "{flag}: the flag is set: {listed:?}"
        );
        assert!(
            run_git(&rig.work, &["status", "--porcelain", "--", "a.txt"])
                .trim()
                .is_empty(),
            "{flag}: git status sees nothing of the edit"
        );
        let users = rig.ended(T0);
        for by_node in [false, true] {
            assert_eq!(
                rig.clean(&users, T0 + 1000 * H, by_node),
                vec![left_behind(Reason::Changes)],
                "{flag}"
            );
        }
        assert_eq!(
            fs::read_to_string(rig.work.join("a.txt")).unwrap(),
            "edited\n",
            "{flag}"
        );
    }
    // A sparse checkout's file: skip-worktree, not on the disk, nothing hidden.
    let rig = Rig::new("hidden-sparse");
    run_git(&rig.work, &["update-index", "--skip-worktree", "a.txt"]);
    fs::remove_file(rig.work.join("a.txt")).unwrap();
    let users = rig.ended(T0);
    assert_eq!(
        rig.clean(&users, T0 + 1000 * H, false),
        vec![Action::Removed]
    );
}

#[test]
fn commits_that_exist_nowhere_else_are_never_removed_until_pushed() {
    let rig = Rig::new("unpushed");
    fs::write(rig.work.join("b.txt"), "b\n").unwrap();
    run_git(&rig.work, &["add", "b.txt"]);
    run_git(&rig.work, &["commit", "-q", "-m", "work"]);
    let users = rig.ended(T0);
    assert_eq!(
        rig.clean(&users, T0 + 1000 * H, false),
        vec![left_behind(Reason::Unmerged)]
    );
    assert!(rig.work.join("b.txt").is_file());
    // Pushed to a remote: the commits exist elsewhere, and it may go.
    let remote = rig.top.join("remote.git");
    run_git(&rig.top, &["init", "-q", "--bare", "remote.git"]);
    run_git(
        &rig.checkout,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    run_git(&rig.checkout, &["push", "-q", "origin", &rig.branch]);
    assert_eq!(
        rig.clean(&users, T0 + 1000 * H, false),
        vec![Action::Removed]
    );
    assert!(rig.log().contains("\tremoved\tcli\t"), "{}", rig.log());
}

#[test]
fn a_detached_heads_own_commits_are_never_removed() {
    let rig = Rig::new("detached");
    run_git(&rig.work, &["checkout", "-q", "--detach"]);
    fs::write(rig.work.join("c.txt"), "c\n").unwrap();
    run_git(&rig.work, &["add", "c.txt"]);
    run_git(&rig.work, &["commit", "-q", "-m", "detached"]);
    assert_eq!(
        rig.clean(&rig.ended(T0), T0 + 1000 * H, false),
        vec![left_behind(Reason::Unmerged)]
    );
    assert!(rig.work.join("c.txt").is_file());
}

#[cfg(unix)]
#[test]
fn a_link_swapped_in_for_the_worktree_is_never_followed() {
    let rig = Rig::new("swap");
    // Someone's own folder, clean in git's eyes: a checkout of the same repository with nothing changed.
    let victim = rig.top.join("victim");
    fs::create_dir_all(&victim).unwrap();
    fs::write(victim.join("precious.txt"), "keep me\n").unwrap();
    let aside = rig.top.join("aside");
    fs::rename(&rig.work, &aside).unwrap();
    std::os::unix::fs::symlink(&victim, &rig.work).unwrap();
    for by_node in [true, false] {
        assert_eq!(
            rig.clean(&rig.ended(T0), T0 + 1000 * H, by_node),
            vec![left_behind(Reason::Moved)]
        );
    }
    assert_eq!(
        fs::read_to_string(victim.join("precious.txt")).unwrap(),
        "keep me\n"
    );
    // A real folder put in its place instead: at the recorded place, but without the links git wrote.
    fs::remove_file(&rig.work).unwrap();
    fs::create_dir(&rig.work).unwrap();
    fs::write(rig.work.join("precious.txt"), "keep me too\n").unwrap();
    assert_eq!(
        rig.clean(&rig.ended(T0), T0 + 1000 * H, false),
        vec![left_behind(Reason::LinksMoved)]
    );
    assert!(rig.work.join("precious.txt").is_file());
}

/// A second repository in which the worktree's branch would look merged and clean.
fn decoy(rig: &Rig) -> PathBuf {
    let decoy = rig.top.join("decoy");
    fs::create_dir_all(&decoy).unwrap();
    run_git(&decoy, &["init", "-q", "-b", "main"]);
    fs::write(decoy.join("x.txt"), "x\n").unwrap();
    run_git(&decoy, &["add", "x.txt"]);
    run_git(&decoy, &["commit", "-q", "-m", "decoy"]);
    agora_platform::canonicalize_plain(&decoy.join(".git")).unwrap()
}

#[test]
fn a_rewritten_commondir_cannot_redirect_the_checks() {
    let rig = Rig::new("commondir");
    // Work the agent wants gone with the worktree: a commit on its branch only.
    fs::write(rig.work.join("b.txt"), "b\n").unwrap();
    run_git(&rig.work, &["add", "b.txt"]);
    run_git(&rig.work, &["commit", "-q", "-m", "work"]);
    let admin = rig.checkout.join(".git/worktrees/claude-1");
    let decoy = decoy(&rig);
    fs::write(admin.join("commondir"), format!("{}\n", decoy.display())).unwrap();
    for by_node in [true, false] {
        assert_eq!(
            rig.clean(&rig.ended(T0), T0 + 1000 * H, by_node),
            vec![left_behind(Reason::LinksMoved)]
        );
    }
    assert!(rig.work.join("b.txt").is_file());
}

#[test]
fn a_rewritten_dot_git_file_cannot_redirect_the_checks() {
    let rig = Rig::new("dotgit");
    fs::write(rig.work.join("new.txt"), "work\n").unwrap();
    let decoy = decoy(&rig);
    fs::write(
        rig.work.join(".git"),
        format!("gitdir: {}\n", decoy.display()),
    )
    .unwrap();
    assert_eq!(
        rig.clean(&rig.ended(T0), T0 + 1000 * H, false),
        vec![left_behind(Reason::LinksMoved)]
    );
    assert!(rig.work.join("new.txt").is_file());
}

#[test]
fn after_a_restart_the_record_still_decides_and_a_tampered_one_still_refuses() {
    let rig = Rig::new("restart");
    // A node that restarts has no record in memory of the worktrees it made.
    git::forget_made_worktree(&rig.work);
    let reopened = Workspaces::open(&rig.data, &rig.root).unwrap();
    assert_eq!(reopened.records().len(), 1);
    let gitdir = rig.checkout.join(".git/worktrees/claude-1/gitdir");
    let original = fs::read(&gitdir).unwrap();
    fs::write(&gitdir, b"/elsewhere/.git\n").unwrap();
    assert_eq!(
        rig.clean(&rig.ended(T0), T0 + 1000 * H, false),
        vec![left_behind(Reason::LinksMoved)]
    );
    fs::write(&gitdir, &original).unwrap();
    assert_eq!(
        rig.clean(&rig.ended(T0), T0 + 1000 * H, false),
        vec![Action::Removed]
    );
    assert!(!rig.work.exists());
}

#[test]
fn only_worktrees_the_node_made_in_its_worktree_folder_are_recorded() {
    let rig = Rig::new("record");
    // A worktree made by hand (not by the node): nothing recorded, so never cleaned.
    let by_hand = rig.root.join("by-hand");
    run_git(
        &rig.checkout,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "mine",
            by_hand.to_str().unwrap(),
        ],
    );
    assert!(!rig.ws.record_made(&by_hand, &rig.checkout, "mine", T0));
    // One the node made outside its worktree folder: not recorded either.
    let outside = rig.top.join("outside");
    git::create_worktree(&rig.checkout, &outside, "agent/outside", None).unwrap();
    assert!(!rig
        .ws
        .record_made(&outside, &rig.checkout, "agent/outside", T0));
    assert_eq!(rig.ws.records().len(), 1);
    rig.clean(&Users::default(), T0 + 1000 * H, false);
    assert!(by_hand.is_dir() && outside.is_dir());
}

/// F517893: a folder of claims that cannot be listed could hold a claim on any workspace.
#[cfg(unix)]
#[test]
fn a_registry_that_cannot_be_read_refuses_starts() {
    use std::os::unix::fs::PermissionsExt;
    let rig = Rig::new("claims-unreadable");
    let dir = rig.data.join("workspaces");
    assert!(!rig.ws.removing(&rig.work));
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o000)).unwrap();
    let removing = rig.ws.removing(&rig.work);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(removing);
}

#[test]
fn a_claimed_workspace_refuses_starts_and_is_not_acted_on_twice() {
    let rig = Rig::new("claim");
    let dir = rig.data.join("workspaces");
    let record = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|x| x == "json"))
        .unwrap();
    let claim = record.with_extension("claim");
    assert!(!rig.ws.removing(&rig.work));
    // Another process claimed it.
    fs::rename(&record, &claim).unwrap();
    assert!(rig.ws.removing(&rig.work));
    assert!(rig.ws.removing(&rig.work.join("sub")));
    assert!(!rig.ws.removing(&rig.top.join("elsewhere")));
    assert_eq!(rig.clean(&rig.ended(T0), T0 + 1000 * H, false), vec![]);
    assert!(rig.work.is_dir());
    // A claim left unstamped by a process that ended mid-way: stamped as nobody's on the second sighting, given back an hour later.
    let at = T0 + 1001 * H;
    assert_eq!(rig.clean(&rig.ended(T0), at, false), vec![]);
    assert_eq!(
        rig.clean(&rig.ended(T0), at + H, false),
        vec![Action::Removed]
    );
}

#[test]
fn a_dry_run_changes_nothing() {
    let rig = Rig::new("dry");
    let never = AtomicBool::new(false);
    let users = rig.ended(T0);
    let out = rig.ws.clean(
        &|| users.clone(),
        T0 + 1000 * H,
        Clean {
            by_node: false,
            older_than_ms: None,
            dry_run: true,
            from_window: false,
        },
        &never,
    );
    assert_eq!(out[0].action, Action::WouldRemove);
    assert!(rig.work.is_dir());
    assert!(rig.log().is_empty());
}

#[test]
fn older_than_keeps_workspaces_freed_more_recently() {
    let rig = Rig::new("older");
    let never = AtomicBool::new(false);
    let users = rig.ended(T0);
    let how = |days: u64| Clean {
        by_node: false,
        older_than_ms: Some(days * 24 * H),
        dry_run: false,
        from_window: false,
    };
    let out = rig
        .ws
        .clean(&|| users.clone(), T0 + 3 * 24 * H, how(7), &never);
    assert!(matches!(out[0].action, Action::Kept(State::Waiting { .. })));
    let out = rig
        .ws
        .clean(&|| users.clone(), T0 + 8 * 24 * H, how(7), &never);
    assert_eq!(out[0].action, Action::Removed);
}

#[test]
fn listing_tells_each_state_and_reason() {
    let rig = Rig::new("list");
    let users = rig.ended(T0);
    let listed = rig.ws.list(&users, T0 + H, true);
    assert_eq!(listed.len(), 1);
    assert!(matches!(listed[0].state, State::Waiting { .. }));
    assert_eq!(listed[0].branch, rig.branch);
    assert_eq!(
        rig.ws.list(&users, T0 + H, false)[0].state,
        State::Cleanable
    );
    fs::write(rig.work.join("new.txt"), "x").unwrap();
    assert_eq!(
        rig.ws.list(&users, T0 + H, false)[0].state,
        State::LeftBehind(Reason::Changes)
    );
    let mut busy = Users::default();
    busy.busy(&rig.work);
    assert_eq!(rig.ws.list(&busy, T0 + H, false)[0].state, State::InUse);
    // Listing changed nothing.
    assert!(rig.work.join("new.txt").is_file());
}

#[test]
fn a_workspace_already_gone_is_forgotten() {
    let rig = Rig::new("gone");
    run_git(
        &rig.checkout,
        &["worktree", "remove", "--force", rig.work.to_str().unwrap()],
    );
    assert_eq!(rig.clean(&rig.ended(T0), T0, true), vec![Action::Forgotten]);
    assert!(rig.ws.records().is_empty());
}

#[test]
fn build_output_git_ignores_goes_from_a_workspace_left_behind_after_the_grace_period() {
    let rig = Rig::new("build");
    fs::write(rig.work.join("Cargo.toml"), "[package]\n").unwrap();
    fs::create_dir_all(rig.work.join("target/debug")).unwrap();
    fs::write(rig.work.join("target/debug/big"), vec![0u8; 4096]).unwrap();
    // No package.json: node_modules is not build output here.
    fs::create_dir_all(rig.work.join("node_modules")).unwrap();
    fs::write(rig.work.join("node_modules/x"), "x").unwrap();
    // Work that keeps the workspace: an uncommitted file.
    fs::write(rig.work.join("notes.txt"), "mine\n").unwrap();
    let users = rig.ended(T0);
    // Within the grace period nothing goes.
    rig.clean(&users, T0, true);
    assert!(rig.work.join("target").is_dir());
    assert_eq!(
        rig.clean(&users, T0 + 24 * H, true),
        vec![Action::BuildOutputRemoved(vec!["target".to_string()])]
    );
    assert!(!rig.work.join("target").exists());
    assert!(rig.work.join("node_modules/x").is_file());
    assert!(rig.work.join("notes.txt").is_file());
    assert!(rig.work.join("Cargo.toml").is_file());
    assert!(rig.log().contains("build-output-removed:target"));
    // Once: the next pass leaves it be.
    fs::create_dir_all(rig.work.join("target")).unwrap();
    assert_eq!(
        rig.clean(&users, T0 + 48 * H, true),
        vec![left_behind(Reason::Changes)]
    );
    assert!(rig.work.join("target").is_dir());
}

/// ADR-0064 Amendment A: the owner's `workspaces.build_output` names more folders, removed under the same guards as the defaults
/// (ignored by git, a real folder at the top, nothing tracked) and without a project file beside them.
#[test]
fn the_owners_build_output_folders_go_too_under_the_same_guards() {
    let rig = Rig::new("build-owner");
    // The change to `.gitignore` is uncommitted work, so the workspace stays as left behind.
    fs::write(
        rig.work.join(".gitignore"),
        "/target/\n/node_modules/\n/dist/\n/.venv/\n/vendor/\n/cache/\n/linked/\n",
    )
    .unwrap();
    for d in ["dist/js", ".venv/lib", "kept", "vendor", "cache"] {
        fs::create_dir_all(rig.work.join(d)).unwrap();
    }
    fs::write(rig.work.join("dist/js/app.js"), "x").unwrap();
    fs::write(rig.work.join(".venv/lib/m.py"), "x").unwrap();
    // Named but not ignored: the project's own.
    fs::write(rig.work.join("kept/k.txt"), "k").unwrap();
    // Named and ignored, but holding a tracked file.
    fs::write(rig.work.join("vendor/v.txt"), "v").unwrap();
    run_git(&rig.work, &["add", "-f", "vendor/v.txt"]);
    run_git(&rig.work, &["commit", "-q", "-m", "vendored"]);
    // Named in another case: the disk's spelling must match, or a disk that ignores case would open `cache/` for `Cache` while
    // git's tracked-files check (exact case) passed. Kept on every disk.
    fs::write(rig.work.join("cache/c.txt"), "c").unwrap();
    // Named, ignored, but a link to a folder elsewhere: never followed.
    let elsewhere = rig.top.join("elsewhere-owner");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::write(elsewhere.join("keep.txt"), "keep\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&elsewhere, rig.work.join("linked")).unwrap();
    #[cfg(windows)]
    assert!(std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(rig.work.join("linked"))
        .arg(&elsewhere)
        .status()
        .unwrap()
        .success());
    let mut s = rig.ws.settings();
    assert_eq!(
        s.take(
            "workspaces.build_output",
            "dist, .venv, kept, vendor, Cache, linked"
        ),
        Some(true)
    );
    rig.ws.set_settings(s);
    let users = rig.ended(T0);
    rig.clean(&users, T0, true);
    assert!(rig.work.join("dist").is_dir(), "within the grace period");
    assert_eq!(
        rig.clean(&users, T0 + 24 * H, true),
        vec![Action::BuildOutputRemoved(vec![
            "dist".to_string(),
            ".venv".to_string()
        ])]
    );
    assert!(!rig.work.join("dist").exists());
    assert!(!rig.work.join(".venv").exists());
    assert!(rig.work.join("kept/k.txt").is_file());
    assert!(rig.work.join("vendor/v.txt").is_file());
    assert!(rig.work.join("cache/c.txt").is_file());
    assert!(elsewhere.join("keep.txt").is_file());
    assert!(rig.log().contains("build-output-removed:dist,.venv"));
}

#[test]
fn build_output_that_is_tracked_or_a_link_is_kept() {
    let rig = Rig::new("build-tracked");
    fs::write(rig.work.join("package.json"), "{}\n").unwrap();
    fs::create_dir_all(rig.work.join("node_modules")).unwrap();
    fs::write(rig.work.join("node_modules/vendored.js"), "x").unwrap();
    // Tracked despite the ignore rule: it is the project's, not build output.
    run_git(
        &rig.work,
        &["add", "-f", "package.json", "node_modules/vendored.js"],
    );
    run_git(&rig.work, &["commit", "-q", "-m", "vendored"]);
    fs::write(rig.work.join("Cargo.toml"), "[package]\n").unwrap();
    let elsewhere = rig.top.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::write(elsewhere.join("keep.txt"), "keep\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&elsewhere, rig.work.join("target")).unwrap();
    // On Windows a junction, which needs no privilege (a directory symlink does).
    #[cfg(windows)]
    assert!(std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(rig.work.join("target"))
        .arg(&elsewhere)
        .status()
        .unwrap()
        .success());
    let users = rig.ended(T0);
    rig.clean(&users, T0, true);
    let out = rig.clean(&users, T0 + 24 * H, true);
    assert!(
        matches!(out[0], Action::Kept(State::LeftBehind(_))),
        "{out:?}"
    );
    assert!(rig.work.join("node_modules/vendored.js").is_file());
    assert!(elsewhere.join("keep.txt").is_file());
}

#[test]
fn the_cap_and_free_disk_refuse_a_new_worktree() {
    let rig = Rig::new("cap");
    fs::write(rig.work.join("big.bin"), vec![0u8; 8192]).unwrap();
    let mut busy = Users::default();
    busy.busy(&rig.work);
    // The node's pass measures the workspaces (also those in use).
    rig.clean(&busy, T0, true);
    let mut s = rig.ws.settings();
    assert_eq!(rig.ws.room(), Ok(()));
    s.max_bytes = 4096;
    rig.ws.set_settings(s.clone());
    assert_eq!(rig.ws.room(), Err(("workspaces_gb", 0)));
    assert!(rig.ws.take_wake(), "a refusal wakes the clean-up");
    s.max_bytes = 0;
    s.min_free_bytes = u64::MAX;
    rig.ws.set_settings(s);
    assert!(matches!(rig.ws.room(), Err(("free_disk_gb", _))));
}

/// ADR-0064 decision 6 (t-6763): a start over the cap lets the node's pass run first and goes on when that made room.
#[test]
fn a_start_over_the_cap_waits_for_the_pass_and_goes_on_when_it_made_room() {
    let rig = Rig::new("cap-room");
    // Its size is ignored build output (never the person's work), so the pass may remove the whole workspace.
    fs::create_dir_all(rig.work.join("node_modules")).unwrap();
    fs::write(rig.work.join("node_modules/big.bin"), vec![0u8; 8192]).unwrap();
    let users = rig.ended(T0);
    // The node's pass measures the workspace and starts its grace period.
    rig.clean(&users, T0, true);
    let mut s = rig.ws.settings();
    s.max_bytes = 4096;
    rig.ws.set_settings(s);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            // The node's pass: woken by the refusal, it removes what stood free past its grace and says it has finished.
            while !rig.ws.take_wake() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert_eq!(rig.clean(&users, T0 + 24 * H, true), vec![Action::Removed]);
            rig.ws.pass_done();
        });
        assert_eq!(
            rig.ws.room_after_clean(std::time::Duration::from_secs(60)),
            Ok(())
        );
    });
    assert!(!rig.work.exists(), "the pass removed the free workspace");
}

/// ADR-0064 decision 6 (t-6763): when the pass was not enough, the start is refused as before; nothing in use is touched.
#[test]
fn a_start_over_the_cap_is_refused_when_the_pass_did_not_free_enough() {
    let rig = Rig::new("cap-full");
    fs::write(rig.work.join("big.bin"), vec![0u8; 8192]).unwrap();
    let mut busy = Users::default();
    busy.busy(&rig.work);
    rig.clean(&busy, T0, true);
    let mut s = rig.ws.settings();
    s.max_bytes = 4096;
    rig.ws.set_settings(s);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !rig.ws.take_wake() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert_eq!(
                rig.clean(&busy, T0 + 24 * H, true),
                vec![Action::Kept(State::InUse)]
            );
            rig.ws.pass_done();
        });
        assert_eq!(
            rig.ws.room_after_clean(std::time::Duration::from_secs(60)),
            Err(("workspaces_gb", 0))
        );
    });
    assert!(
        rig.work.join("big.bin").is_file(),
        "a workspace in use stays whole"
    );
}

/// ADR-0064 decision 6 (t-6763): with `workspaces.clean = off` the pass only lists, so a refusal does not wait for it.
#[test]
fn a_refusal_does_not_wait_when_the_clean_up_is_off() {
    let rig = Rig::new("cap-off");
    fs::write(rig.work.join("big.bin"), vec![0u8; 8192]).unwrap();
    let mut busy = Users::default();
    busy.busy(&rig.work);
    rig.clean(&busy, T0, true);
    let mut s = rig.ws.settings();
    s.max_bytes = 4096;
    s.auto_clean = false;
    rig.ws.set_settings(s);
    let start = std::time::Instant::now();
    assert_eq!(
        rig.ws.room_after_clean(std::time::Duration::from_secs(60)),
        Err(("workspaces_gb", 0))
    );
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
    assert!(rig.ws.take_wake(), "the pass is still woken");
}

/// A claim file as a process left it: the record, stamped (or not) with when and by whom it was claimed.
fn write_claim(rig: &Rig, stamp: Option<(u64, u32, u64)>) -> PathBuf {
    let dir = rig.data.join("workspaces");
    let record = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|x| x == "json"))
        .unwrap();
    let claim = record.with_extension("claim");
    let mut v: serde_json::Value = serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
    if let Some((at, pid, started)) = stamp {
        v["claimed_at_ms"] = at.into();
        v["claimer_pid"] = pid.into();
        v["claimer_started"] = started.into();
    }
    fs::write(&claim, serde_json::to_vec(&v).unwrap()).unwrap();
    // A rename keeps the record's time of last writing, which may be days old: never what decides.
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(48 * 60 * 60);
    fs::File::options()
        .write(true)
        .open(&claim)
        .unwrap()
        .set_modified(old)
        .unwrap();
    claim
}

fn wall_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

#[test]
fn a_stale_claim_beside_a_newer_record_goes_and_no_longer_refuses_starts() {
    let rig = Rig::new("claim-twice");
    let now = wall_now();
    // A process claimed it two hours ago and ended mid-way (nobody runs as pid 0), and the other one's pass wrote the record again.
    let claim = write_claim(&rig, Some((now - 2 * H, 0, 0)));
    assert!(rig.ws.removing(&rig.work));
    let mut busy = Users::default();
    busy.busy(&rig.work);
    assert_eq!(
        rig.clean(&busy, now, false),
        vec![Action::Kept(State::InUse)]
    );
    assert!(!claim.exists());
    assert!(!rig.ws.removing(&rig.work));
}

/// Review of 26cf1825 finding 1: a claim's age is when it was claimed, not the file's time, and a holder that still runs keeps it.
#[test]
fn a_claim_held_by_a_running_process_is_never_given_back() {
    let rig = Rig::new("claim-live");
    let now = wall_now();
    let me = std::process::id();
    let started = agora_platform::process_start_time(me).unwrap();
    // Claimed two hours ago by this very process (a slow clean-up): another pass leaves it be.
    let claim = write_claim(&rig, Some((now - 2 * H, me, started)));
    let busy = Users::default();
    rig.clean(&busy, now, true);
    assert!(claim.exists(), "a live holder's claim was given back");
    assert!(rig.ws.removing(&rig.work));
    // The same pid with another start time is a later process: the claim is stale.
    write_claim(&rig, Some((now - 2 * H, me, started.wrapping_add(1))));
    rig.clean(&busy, now, true);
    assert!(!claim.exists());
}

#[test]
fn a_claim_with_no_stamp_is_kept_until_seen_twice_and_an_hour_more() {
    let rig = Rig::new("claim-unstamped");
    let now = wall_now();
    // The file is two days old, but nothing says when it was claimed: it counts from when a pass first saw it.
    let claim = write_claim(&rig, None);
    let busy = Users::default();
    let half = 30 * 60 * 1000;
    // First seen: left as it is (its holder may be writing its stamp right now).
    rig.clean(&busy, now, true);
    assert!(claim.exists());
    let first: serde_json::Value = serde_json::from_slice(&fs::read(&claim).unwrap()).unwrap();
    assert!(first.get("claimed_at_ms").is_none());
    // Seen again: stamped as nobody's, from now.
    rig.clean(&busy, now + half, true);
    assert!(claim.exists());
    rig.clean(&busy, now + half + half, true);
    assert!(claim.exists());
    rig.clean(&busy, now + half + H, true);
    assert!(!claim.exists());
    assert!(!rig.ws.removing(&rig.work));
}

/// The maintainer's rule (2026-11-27): files git ignores go with the worktree only when they are build output or caches.
#[test]
fn ignored_files_that_may_be_needed_keep_the_worktree() {
    let rig = Rig::new("ignored");
    let exclude = rig.checkout.join(".git/info/exclude");
    fs::create_dir_all(exclude.parent().unwrap()).unwrap();
    fs::write(&exclude, ".env\n*.db\n*.log\ndist/\n__pycache__/\n").unwrap();
    fs::write(rig.work.join(".env"), "TOKEN=x\n").unwrap();
    fs::create_dir_all(rig.work.join("data")).unwrap();
    fs::write(rig.work.join("data/app.db"), "db").unwrap();
    fs::create_dir_all(rig.work.join("dist")).unwrap();
    fs::write(rig.work.join("dist/app.js"), "x").unwrap();
    fs::write(rig.work.join("run.log"), "log").unwrap();
    fs::create_dir_all(rig.work.join("pkg/__pycache__")).unwrap();
    fs::write(rig.work.join("pkg/__pycache__/m.pyc"), "x").unwrap();
    let users = rig.ended(T0);
    rig.clean(&users, T0, true);
    let never = AtomicBool::new(false);
    let how = Clean {
        by_node: true,
        older_than_ms: None,
        dry_run: false,
        from_window: false,
    };
    let out = rig.ws.clean(&|| users.clone(), T0 + 24 * H, how, &never);
    assert_eq!(out[0].action, left_behind(Reason::Ignored));
    let mut needed = out[0].needed.clone();
    needed.sort();
    assert_eq!(needed, vec![".env".to_string(), "data/app.db".to_string()]);
    let listed = rig.ws.list(&users, T0 + 24 * H, true);
    assert_eq!(listed[0].state, State::LeftBehind(Reason::Ignored));
    assert_eq!(listed[0].needed.len(), 2);
    assert!(rig.work.join(".env").is_file());
    assert!(rig.work.join("data/app.db").is_file());
    // A person moves what they need out of it: the build output and caches go with the worktree.
    fs::remove_file(rig.work.join(".env")).unwrap();
    fs::remove_file(rig.work.join("data/app.db")).unwrap();
    assert_eq!(rig.clean(&users, T0 + 25 * H, true), vec![Action::Removed]);
    assert!(!rig.work.exists());
}

impl Rig {
    fn chosen(
        &self,
        users: &Users,
        now: u64,
        paths: &[PathBuf],
        build_output_only: bool,
        dry_run: bool,
    ) -> Result<Vec<Action>, PathBuf> {
        let never = AtomicBool::new(false);
        let how = Clean {
            by_node: false,
            older_than_ms: None,
            dry_run,
            from_window: false,
        };
        self.ws
            .clean_chosen(
                &|| users.clone(),
                now,
                paths,
                how,
                build_output_only,
                &never,
            )
            .map(|v| v.into_iter().map(|o| o.action).collect())
    }
}

/// ADR-0064 decision 3: a person names the workspaces; a path the node did not record is refused before anything is touched.
#[test]
fn a_person_cleans_only_recorded_workspaces_and_an_unknown_path_touches_nothing() {
    let rig = Rig::new("chosen");
    let users = rig.ended(T0);
    let stranger = rig.top.join("repo");
    assert_eq!(
        rig.chosen(
            &users,
            T0 + 1000,
            &[rig.work.clone(), stranger.clone()],
            false,
            false
        ),
        Err(stranger)
    );
    assert!(rig.work.is_dir());
    // A person does not wait for the grace period; a dry run says so and changes nothing.
    assert_eq!(
        rig.chosen(
            &users,
            T0 + 1000,
            std::slice::from_ref(&rig.work),
            false,
            true
        ),
        Ok(vec![Action::WouldRemove])
    );
    assert!(rig.work.is_dir());
    assert_eq!(
        rig.chosen(
            &users,
            T0 + 1000,
            &[rig.work.clone(), rig.work.clone()],
            false,
            false
        ),
        Ok(vec![Action::Removed])
    );
    assert!(!rig.work.exists());
    assert!(rig.branch_exists());
}

/// A person's clean-up never removes a workspace in use or one that holds work, whatever was named.
#[test]
fn a_person_cannot_remove_a_workspace_in_use_or_one_that_holds_work() {
    let rig = Rig::new("chosen-kept");
    let mut busy = Users::default();
    busy.busy(&rig.work);
    assert_eq!(
        rig.chosen(
            &busy,
            T0 + 1000,
            std::slice::from_ref(&rig.work),
            false,
            false
        ),
        Ok(vec![Action::Kept(State::InUse)])
    );
    fs::write(rig.work.join("notes.txt"), "mine\n").unwrap();
    assert_eq!(
        rig.chosen(&rig.ended(T0), T0 + 1000, &[], false, false),
        Ok(vec![left_behind(Reason::Changes)])
    );
    assert!(rig.work.join("notes.txt").is_file());
}

/// ADR-0064 decision 4 at a person's word: only the build output goes, also from a workspace that holds work, at once; the
/// workspace and the work stay, and nothing goes from a workspace in use.
#[test]
fn a_person_removes_only_the_build_output_and_the_workspace_stays() {
    let rig = Rig::new("chosen-build");
    fs::write(rig.work.join("Cargo.toml"), "[package]\n").unwrap();
    fs::create_dir_all(rig.work.join("target/debug")).unwrap();
    fs::write(rig.work.join("target/debug/big"), vec![0u8; 4096]).unwrap();
    fs::write(rig.work.join("notes.txt"), "mine\n").unwrap();
    assert!(rig.ws.build_output_bytes(&rig.work) >= 4096);
    let mut busy = Users::default();
    busy.busy(&rig.work);
    assert_eq!(
        rig.chosen(
            &busy,
            T0 + 1000,
            std::slice::from_ref(&rig.work),
            true,
            false
        ),
        Ok(vec![Action::Kept(State::InUse)])
    );
    let users = rig.ended(T0);
    assert_eq!(
        rig.chosen(
            &users,
            T0 + 1000,
            std::slice::from_ref(&rig.work),
            true,
            true
        ),
        Ok(vec![Action::WouldRemoveBuildOutput(vec![
            "target".to_string()
        ])])
    );
    assert!(rig.work.join("target/debug/big").is_file());
    assert_eq!(
        rig.chosen(
            &users,
            T0 + 1000,
            std::slice::from_ref(&rig.work),
            true,
            false
        ),
        Ok(vec![Action::BuildOutputRemoved(vec!["target".to_string()])])
    );
    assert!(!rig.work.join("target").exists());
    assert!(rig.work.join("notes.txt").is_file() && rig.work.join("Cargo.toml").is_file());
    assert_eq!(rig.ws.build_output_bytes(&rig.work), 0);
    assert!(rig.log().contains("build-output-removed:target"));
}

/// ADR-0064 Amendment B (t-10726): a selected folder is chosen only as an agent's folder or its Git top, never in the node's worktree
/// folder; its build output goes by a worktree's rule (git ignores it, nothing tracked in it, beside its project file or named by the
/// owner), never while an agent works there, and the folder and its work stay.
#[test]
fn a_selected_folders_build_output_goes_by_the_worktree_rule_and_nothing_else() {
    let r = Rig::new("selected");
    let c = &r.checkout;
    fs::write(c.join(".git/info/exclude"), "/dist/\n/build/\n/notes/\n").unwrap();
    fs::write(c.join("Cargo.toml"), "[package]\n").unwrap();
    fs::write(c.join("package.json"), "{}\n").unwrap();
    for d in ["target/debug", "node_modules/x", "dist", "notes", "sub"] {
        fs::create_dir_all(c.join(d)).unwrap();
    }
    fs::write(c.join("target/debug/big"), vec![0u8; 4096]).unwrap();
    fs::write(c.join("node_modules/x/index.js"), "x\n").unwrap();
    fs::write(c.join("dist/app.js"), "x\n").unwrap();
    fs::write(c.join("notes/keep.md"), "mine\n").unwrap();
    // A folder the owner names that holds a tracked file (added before it was ignored) is not build output.
    fs::create_dir_all(c.join("build")).unwrap();
    fs::write(c.join("build/tracked.txt"), "t\n").unwrap();
    run_git(c, &["add", "-f", "build/tracked.txt"]);
    run_git(c, &["commit", "-q", "-m", "tracked build file"]);
    let mut s = r.ws.settings();
    s.build_output = vec!["dist".into(), "build".into()];
    r.ws.set_settings(s);

    // Which folder: the agent's own or its Git top, nothing else.
    let known = vec![c.join("sub")];
    assert_eq!(r.ws.selected_top(c, &known).as_deref(), Some(c.as_path()));
    assert_eq!(
        r.ws.selected_top(&c.join("sub"), &known).as_deref(),
        Some(c.as_path())
    );
    assert_eq!(
        r.ws.selected_top(&c.join("notes"), &known),
        None,
        "no agent's folder"
    );
    assert_eq!(r.ws.selected_top(c, &[]), None, "named, but no agent's");
    assert_eq!(
        r.ws.selected_top(Path::new("repo"), &known),
        None,
        "not absolute"
    );
    assert_eq!(
        r.ws.selected_top(&r.work, std::slice::from_ref(&r.work)),
        None,
        "a worktree the node made is its record's, not a selected folder"
    );
    assert_eq!(
        r.ws.selected_top(&r.root, std::slice::from_ref(&r.work)),
        None
    );

    let free = || Users::from_ledger(&[]);
    let busy = || {
        let mut u = Users::default();
        u.busy(&c.join("sub"));
        u
    };
    let all = vec!["target".to_string(), "node_modules".into(), "dist".into()];
    // While an agent works below it nothing goes, not even in a dry run's answer.
    for dry in [true, false] {
        let o = r.ws.clean_selected(c, &busy, dry, T0, "window");
        assert_eq!(o.action, Action::Kept(State::InUse), "dry {dry}");
    }
    let o = r.ws.clean_selected(c, &free, true, T0, "window");
    assert_eq!(o.path, *c);
    assert_eq!(o.action, Action::WouldRemoveBuildOutput(all.clone()));
    assert!(
        c.join("target/debug/big").is_file(),
        "a dry run removes nothing"
    );
    let o = r.ws.clean_selected(c, &free, false, T0, "window");
    assert_eq!(o.action, Action::BuildOutputRemoved(all));
    for gone in ["target", "node_modules", "dist"] {
        assert!(!c.join(gone).exists(), "{gone}");
    }
    for kept in [
        "a.txt",
        "Cargo.toml",
        "package.json",
        "build/tracked.txt",
        "notes/keep.md",
        "sub",
    ] {
        assert!(c.join(kept).exists(), "{kept} stays");
    }
    assert!(
        r.log()
            .lines()
            .any(|l| l.contains("build-output-removed:target,node_modules,dist\twindow\t")),
        "{}",
        r.log()
    );
    // Nothing left to remove: an empty answer, not an error.
    let o = r.ws.clean_selected(c, &free, false, T0, "window");
    assert_eq!(o.action, Action::BuildOutputRemoved(Vec::new()));
}

/// ADR-0064 Amendment B (t-10726): a link where build output would be is never followed, and what it points at stays.
#[cfg(unix)]
#[test]
fn a_selected_folders_linked_build_output_is_never_followed() {
    let r = Rig::new("selected-link");
    let c = &r.checkout;
    fs::write(c.join("Cargo.toml"), "[package]\n").unwrap();
    let outside = r.top.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("precious"), "p\n").unwrap();
    std::os::unix::fs::symlink(&outside, c.join("target")).unwrap();
    fs::create_dir_all(c.join("node_modules")).unwrap();
    fs::write(c.join("package.json"), "{}\n").unwrap();
    std::os::unix::fs::symlink(&outside, c.join("node_modules/linked")).unwrap();
    let free = || Users::from_ledger(&[]);
    let o = r.ws.clean_selected(c, &free, false, T0, "window");
    assert_eq!(
        o.action,
        Action::BuildOutputRemoved(vec!["node_modules".into()])
    );
    assert!(
        outside.join("precious").is_file(),
        "a link's target is never removed"
    );
    assert!(
        fs::symlink_metadata(c.join("target")).is_ok(),
        "the link itself stays"
    );
}

/// A worktree merged into `main` with a few folders of files, free since long before [`T0`] `+ 1000 h`.
fn merged(name: &str) -> (Rig, Users) {
    let rig = Rig::new(name);
    for d in ["aa", "mm", "zz"] {
        fs::create_dir_all(rig.work.join(d)).unwrap();
        fs::write(rig.work.join(d).join("1.txt"), d).unwrap();
        fs::write(rig.work.join(d).join("2.txt"), format!("{d}\nline\n")).unwrap();
    }
    fs::write(rig.work.join("Cargo.toml"), "[package]\n").unwrap();
    run_git(&rig.work, &["add", "."]);
    run_git(&rig.work, &["commit", "-q", "-m", "more"]);
    run_git(&rig.checkout, &["merge", "-q", "--ff-only", &rig.branch]);
    let users = rig.ended(T0);
    rig.clean(&users, T0 + 900 * H, true);
    (rig, users)
}

/// Every file below `p` with its content.
fn files(p: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for e in fs::read_dir(p).into_iter().flatten().flatten() {
        if e.file_type().unwrap().is_dir() {
            out.extend(files(&e.path()));
        } else {
            out.push((e.path(), fs::read(e.path()).unwrap()));
        }
    }
    out.sort();
    out
}

/// What git leaves when it cannot delete `mm`: everything before it gone, and its own record of the worktree too.
fn part_gone(rig: &Rig) {
    let admin = rig.checkout.join(".git/worktrees/claude-1");
    assert!(admin.is_dir());
    fs::remove_dir_all(admin).unwrap();
    for f in [".git", ".gitignore", "a.txt", "Cargo.toml"] {
        fs::remove_file(rig.work.join(f)).unwrap();
    }
    fs::remove_dir_all(rig.work.join("aa")).unwrap();
}

/// t-19520: a worktree with a file open in a program, or a program standing in it, stays whole, git keeps it, and it goes once it is free.
/// Before, git deleted up to that file and forgot the worktree, and nothing could clean the rest.
#[cfg(windows)]
#[test]
fn a_worktree_with_something_open_in_it_stays_whole_until_it_is_free() {
    use std::os::windows::fs::OpenOptionsExt;
    let (rig, users) = merged("open");
    let whole = files(&rig.work);
    let mut o = fs::OpenOptions::new();
    let held = o
        .read(true)
        .share_mode(3)
        .open(rig.work.join("mm/1.txt"))
        .unwrap();
    for by_node in [true, false] {
        assert_eq!(
            rig.clean(&users, T0 + 1000 * H, by_node),
            vec![Action::Kept(State::InUse)]
        );
    }
    drop(held);
    let mut stands = Command::new("ping");
    stands
        .args(["-n", "60", "127.0.0.1"])
        .stdout(std::process::Stdio::piped());
    let mut stands = stands.current_dir(rig.work.join("mm")).spawn().unwrap();
    // Its first word says that it has started and stands there.
    let mut word = [0u8];
    std::io::Read::read_exact(stands.stdout.as_mut().unwrap(), &mut word).unwrap();
    let kept = rig.clean(&users, T0 + 1001 * H, true);
    stands.kill().unwrap();
    stands.wait().unwrap();
    assert_eq!(kept, vec![Action::Kept(State::InUse)]);
    assert_eq!(files(&rig.work), whole);
    assert!(run_git(&rig.checkout, &["worktree", "list"]).contains("claude-1"));
    assert_eq!(
        rig.clean(&users, T0 + 1002 * H, true),
        vec![Action::Removed]
    );
    assert!(!rig.work.exists() && rig.branch_exists());
}

/// t-19520: what is left of a worktree git removed a part of goes, with its record: every file is on its branch as it is (also with CRLF
/// line ends), beside build output and an empty folder. A new worktree can be made there.
#[test]
fn the_rest_of_a_worktree_git_half_removed_goes_when_its_branch_has_it_all() {
    let (rig, users) = merged("rest");
    part_gone(&rig);
    fs::write(rig.work.join("zz/2.txt"), "zz\r\nline\r\n").unwrap();
    fs::create_dir_all(rig.work.join("target/debug")).unwrap();
    fs::write(rig.work.join("target/debug/x.exe"), "x").unwrap();
    fs::create_dir_all(rig.work.join("empty")).unwrap();
    assert_eq!(
        rig.clean(&users, T0 + 1000 * H, true),
        vec![Action::Removed]
    );
    assert!(!rig.work.exists() && rig.ws.records().is_empty() && rig.branch_exists());
    git::create_worktree(&rig.checkout, &rig.work, "agent/claude-1b", None).unwrap();
}

/// t-19520: the same rest stays, whole, with anything in it that its branch does not have as it is: a changed file, a new one, one in a
/// folder that only looks like build output, and when the branch is gone.
#[test]
fn the_rest_of_a_worktree_stays_with_anything_its_branch_has_not() {
    type Change = fn(&Rig);
    let changes: [(&str, Change); 6] = [
        ("changed", |r| {
            fs::write(r.work.join("zz/1.txt"), "mine").unwrap()
        }),
        ("new", |r| {
            fs::write(r.work.join("zz/notes"), "mine").unwrap()
        }),
        ("top", |r| fs::write(r.work.join("notes"), "mine").unwrap()),
        ("output", |r| {
            fs::create_dir_all(r.work.join("node_modules")).unwrap();
            fs::write(r.work.join("node_modules/mine"), "mine").unwrap();
        }),
        // Beside its project file, but git does not ignore it here: it may be the person's.
        ("not-ignored", |r| {
            fs::write(r.checkout.join(".gitignore"), "/node_modules/\n").unwrap();
            fs::create_dir_all(r.work.join("target")).unwrap();
            fs::write(r.work.join("target/mine"), "mine").unwrap();
        }),
        ("branch", |r| {
            run_git(&r.checkout, &["branch", "-D", &r.branch]);
        }),
    ];
    for (name, change) in changes {
        let (rig, users) = merged(&format!("rest-{name}"));
        part_gone(&rig);
        change(&rig);
        let whole = files(&rig.work);
        for by_node in [true, false] {
            let did = rig.clean(&users, T0 + 1000 * H, by_node);
            assert!(
                matches!(did[..], [Action::Kept(State::LeftBehind(_))]),
                "{name}: {did:?}"
            );
        }
        assert_eq!(files(&rig.work), whole, "{name}");
        assert_eq!(rig.ws.records().len(), 1, "{name}");
    }
}

/// t-19520: a whole worktree git has forgotten another way (`git worktree prune`, an agent): nobody has asked what it holds, so a commit
/// only its branch has keeps it, and it goes once that is merged.
#[test]
fn a_worktree_git_has_forgotten_stays_while_its_branch_is_not_merged() {
    let (rig, users) = merged("rest-unmerged");
    fs::write(rig.work.join("zz/1.txt"), "more").unwrap();
    run_git(&rig.work, &["commit", "-q", "-am", "only here"]);
    fs::remove_dir_all(rig.checkout.join(".git/worktrees/claude-1")).unwrap();
    let whole = files(&rig.work);
    for by_node in [true, false] {
        assert_eq!(
            rig.clean(&users, T0 + 1000 * H, by_node),
            vec![left_behind(Reason::Unmerged)]
        );
    }
    assert_eq!(files(&rig.work), whole);
    run_git(&rig.checkout, &["merge", "-q", "--ff-only", &rig.branch]);
    assert_eq!(
        rig.clean(&users, T0 + 1001 * H, true),
        vec![Action::Removed]
    );
    assert!(!rig.work.exists());
}

/// t-19520: a `.git` that leads elsewhere is no rest git left: "links moved", as before, whatever else is true.
#[test]
fn a_rest_whose_git_file_leads_elsewhere_is_never_touched() {
    let (rig, users) = merged("rest-links");
    part_gone(&rig);
    let other = decoy(&rig);
    fs::write(
        rig.work.join(".git"),
        format!("gitdir: {}\n", other.display()),
    )
    .unwrap();
    assert_eq!(
        rig.clean(&users, T0 + 1000 * H, false),
        vec![left_behind(Reason::LinksMoved)]
    );
    assert!(rig.work.join("zz/1.txt").exists());
}

/// t-19520: build output with a file open in a program stays whole, and a later pass takes it.
#[cfg(windows)]
#[test]
fn build_output_in_use_stays_whole_and_goes_at_a_later_pass() {
    use std::os::windows::fs::OpenOptionsExt;
    let (rig, users) = merged("output-open");
    fs::write(rig.work.join("notes.txt"), "mine").unwrap();
    let at = rig.work.join("target/debug");
    fs::create_dir_all(&at).unwrap();
    for f in ["a.o", "m.exe", "z.o"] {
        fs::write(at.join(f), "x").unwrap();
    }
    let mut o = fs::OpenOptions::new();
    let held = o.read(true).share_mode(3).open(at.join("m.exe")).unwrap();
    rig.clean(&users, T0 + 1000 * H, true);
    assert_eq!(files(&at).len(), 3);
    drop(held);
    assert_eq!(
        rig.clean(&users, T0 + 1001 * H, true),
        vec![Action::BuildOutputRemoved(vec!["target".to_string()])]
    );
}
