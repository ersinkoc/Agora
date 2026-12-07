#![allow(clippy::unwrap_used, clippy::expect_used)]
//! G019 (M1.5 audit): the node's own git in a folder whose `.git` an agent may write (a selected folder that is a plain repository, or a
//! `.git` it made there) never shows a file from outside that folder. Neither `core.worktree` in that repository's config nor a
//! `commondir` in its Git folder moves what the node's diff reads to another place of the person's.

use std::path::{Path, PathBuf};
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> String {
    // Newer git starts a detached `git maintenance run --auto` after `git commit`, which prunes a worktree admin folder whose
    // `gitdir` file is not written yet: the hand-built worktrees below would lose their folder mid-setup (macOS CI, git 2.56).
    let o = Command::new("git")
        .args(["-c", "maintenance.auto=false"])
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}: {o:?}");
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// A repository `name` below `base` with one commit of `file`.
fn repo(base: &Path, name: &str, file: &str, text: &str) -> PathBuf {
    let r = base.join(name);
    std::fs::create_dir_all(&r).unwrap();
    git(&r, &["init", "-q", "-b", "main"]);
    std::fs::create_dir_all(r.join(file).parent().unwrap()).unwrap();
    std::fs::write(r.join(file), text).unwrap();
    git(&r, &["add", "."]);
    git(&r, &["commit", "-q", "-m", "init"]);
    r
}

fn base(name: &str) -> PathBuf {
    let b = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("node-git-outside-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&b);
    std::fs::create_dir_all(&b).unwrap();
    b
}

#[test]
fn core_worktree_in_the_agents_repository_does_not_show_files_from_elsewhere() {
    let b = base("worktree");
    let outside = b.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("notes.txt"), "TOPSECRET\n").unwrap();
    let r = repo(&b, "repo", "a.txt", "x\n");
    // The agent, inside its own folder: a blob of its own staged under the outside file's name (it never reads that file).
    std::fs::write(r.join("mine.txt"), "x\n").unwrap();
    let blob = git(&r, &["hash-object", "-w", "mine.txt"]);
    std::fs::remove_file(r.join("mine.txt")).unwrap();
    git(
        &r,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("100644,{blob},notes.txt"),
        ],
    );
    // The control: the agent's own change shows, and nothing from outside.
    std::fs::write(r.join("a.txt"), "MINE\n").unwrap();
    let before = agora_node::git::diff(&r, None).unwrap();
    assert!(
        before.contains("+MINE") && !before.contains("TOPSECRET"),
        "{before}"
    );
    git(&r, &["config", "core.worktree", outside.to_str().unwrap()]);
    let after = agora_node::git::diff(&r, None);
    let _ = std::fs::remove_dir_all(&b);
    assert!(
        !after.as_ref().is_ok_and(|d| d.contains("TOPSECRET")),
        "the node's diff showed a file outside the folder: {after:?}"
    );
}

#[test]
fn a_commondir_in_the_agents_git_folder_does_not_show_another_repository() {
    let b = base("commondir");
    let private = repo(&b, "private", "plan.txt", "PRIVATEPLAN\n");
    let r = repo(&b, "repo", "a.txt", "x\n");
    std::fs::write(r.join("a.txt"), "MINE\n").unwrap();
    let before = agora_node::git::diff(&r, None).unwrap();
    assert!(
        before.contains("+MINE") && !before.contains("PRIVATEPLAN"),
        "{before}"
    );
    // The agent, inside its own folder only.
    std::fs::write(
        r.join(".git/commondir"),
        format!("{}\n", private.join(".git").display()),
    )
    .unwrap();
    let after = agora_node::git::diff(&r, None);
    let _ = std::fs::remove_dir_all(&b);
    assert!(
        !after.as_ref().is_ok_and(|d| d.contains("PRIVATEPLAN")),
        "the node's diff showed another repository: {after:?}"
    );
}

#[test]
fn a_git_file_naming_another_repository_does_not_show_it() {
    let b = base("gitfile");
    let private = repo(&b, "private", "plan.txt", "PRIVATEPLAN\n");
    // The agent's folder holds a Git folder of its own under another name, and a `.git` file naming it: its changes show.
    let r = repo(&b, "repo", "a.txt", "x\n");
    std::fs::rename(r.join(".git"), r.join(".realgit")).unwrap();
    std::fs::write(r.join(".git"), "gitdir: .realgit\n").unwrap();
    std::fs::write(r.join("a.txt"), "MINE\n").unwrap();
    let before = agora_node::git::diff(&r, None).unwrap();
    assert!(
        before.contains("+MINE") && !before.contains("PRIVATEPLAN"),
        "{before}"
    );
    // The agent, inside its own folder only: its `.git` file now names the person's other repository (no read of it needed).
    std::fs::write(
        r.join(".git"),
        format!("gitdir: {}\n", private.join(".git").display()),
    )
    .unwrap();
    let after = agora_node::git::diff(&r, None);
    let _ = std::fs::remove_dir_all(&b);
    assert!(
        !after.as_ref().is_ok_and(|d| d.contains("PRIVATEPLAN")),
        "the node's diff showed another repository: {after:?}"
    );
}

#[test]
fn links_or_alternates_inside_the_agents_git_folder_do_not_show_another_repository() {
    // Each way the agent's own Git folder can take another repository's objects and refs, made inside the agent's folder only.
    for case in ["objects-and-refs", "alternates-and-packed-refs"] {
        let b = base(case);
        let private = repo(&b, "private", "plan.txt", "PRIVATEPLAN\n");
        let r = repo(&b, "repo", "a.txt", "x\n");
        std::fs::write(r.join("a.txt"), "MINE\n").unwrap();
        let before = agora_node::git::diff(&r, None).unwrap();
        assert!(
            before.contains("+MINE") && !before.contains("PRIVATEPLAN"),
            "{before}"
        );
        let (own, theirs) = (r.join(".git"), private.join(".git"));
        match case {
            "objects-and-refs" => {
                for n in ["objects", "refs"] {
                    std::fs::remove_dir_all(own.join(n)).unwrap();
                    link_dir(&theirs.join(n), &own.join(n));
                }
            }
            _ => {
                std::fs::write(
                    own.join("objects/info/alternates"),
                    format!("{}\n", theirs.join("objects").display()),
                )
                .unwrap();
                let head = git(&private, &["rev-parse", "HEAD"]);
                std::fs::write(own.join("refs/heads/main"), format!("{head}\n")).unwrap();
            }
        }
        let after = agora_node::git::diff(&r, None);
        let _ = std::fs::remove_dir_all(&b);
        assert!(
            !after.as_ref().is_ok_and(|d| d.contains("PRIVATEPLAN")),
            "{case}: the node's diff showed another repository: {after:?}"
        );
    }
}

/// A link to the folder `to` at `at` (a symlink on Unix, a junction or directory link on Windows).
fn link_dir(to: &Path, at: &Path) {
    agora_platform::link_dir(to, at).unwrap();
}

/// t-688: agent B's folder `X/sub` inside agent A's repository `X`. A wrote `X`'s config (`core.worktree` to another folder of the
/// person's) and staged a file of that folder by name; the node's diff for B's folder must not show it.
#[test]
fn a_nested_folder_does_not_follow_the_enclosing_repositorys_worktree_setting() {
    let b = base("nested");
    let outside = b.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("notes.txt"), "TOPSECRET\n").unwrap();
    let x = repo(&b, "repo", "sub/a.txt", "x\n");
    let sub = x.join("sub");
    // The control: B's own change shows, and nothing from outside.
    std::fs::write(sub.join("a.txt"), "MINE\n").unwrap();
    let before = agora_node::git::diff(&sub, None).unwrap();
    assert!(
        before.contains("+MINE") && !before.contains("TOPSECRET"),
        "{before}"
    );
    // Agent A, inside its own folder X only: a blob of its own staged under the outside file's name (at the path git would read
    // through the moved work tree), then the work tree moved.
    std::fs::write(x.join("mine.txt"), "x\n").unwrap();
    let blob = git(&x, &["hash-object", "-w", "mine.txt"]);
    std::fs::remove_file(x.join("mine.txt")).unwrap();
    for path in ["notes.txt", "sub/notes.txt"] {
        git(
            &x,
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("100644,{blob},{path}"),
            ],
        );
    }
    std::fs::create_dir_all(outside.join("sub")).unwrap();
    std::fs::write(outside.join("sub/notes.txt"), "TOPSECRET\n").unwrap();
    git(&x, &["config", "core.worktree", outside.to_str().unwrap()]);
    let after = agora_node::git::diff(&sub, None);
    let _ = std::fs::remove_dir_all(&b);
    assert!(
        !after.as_ref().is_ok_and(|d| d.contains("TOPSECRET")),
        "the node's diff for the nested folder showed a file outside the repository: {after:?}"
    );
}

/// Review of t-688: a linked-worktree layout the agent builds inside its own folder, whose back-pointer checks out but whose shared
/// folder's `objects` and `refs` are links into another repository, must not show that repository.
#[test]
fn a_fake_linked_worktree_whose_shared_folder_links_elsewhere_does_not_show_another_repository() {
    let b = base("fake-worktree");
    let private = repo(&b, "private", "plan.txt", "PRIVATEPLAN\n");
    let a = b.join("agent");
    std::fs::create_dir_all(&a).unwrap();
    // The agent, inside its own folder: a shared Git folder `x/.git` of its own, then its objects and refs swapped for links.
    let x = repo(&a, "x", "seed.txt", "x\n");
    let common = x.join(".git");
    let admin = common.join("worktrees/w");
    std::fs::create_dir_all(&admin).unwrap();
    std::fs::write(admin.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(admin.join("commondir"), "../..\n").unwrap();
    std::fs::write(
        admin.join("gitdir"),
        format!("{}\n", a.join(".git").display()),
    )
    .unwrap();
    std::fs::write(a.join(".git"), format!("gitdir: {}\n", admin.display())).unwrap();
    for n in ["objects", "refs"] {
        std::fs::remove_dir_all(common.join(n)).unwrap();
        agora_platform::link_dir(&private.join(".git").join(n), &common.join(n)).unwrap();
    }
    let after = agora_node::git::diff(&a, None);
    let _ = std::fs::remove_dir_all(&b);
    assert!(
        !after.as_ref().is_ok_and(|d| d.contains("PRIVATEPLAN")),
        "the node's diff showed another repository: {after:?}"
    );
}

/// Review of t-688: a worktree the node made, whose own agent may write the shared folder's `objects` and `refs`: alternates naming
/// another repository's objects and its branch ref linked to that repository's must not make the node's diff show it.
#[test]
fn a_node_made_worktree_whose_branch_ref_links_elsewhere_does_not_show_another_repository() {
    let b = base("made");
    let private = repo(&b, "private", "plan.txt", "PRIVATEPLAN\n");
    let m = repo(&b, "main", "a.txt", "x\n");
    let wt = b.join("wt");
    agora_node::git::create_worktree(&m, &wt, "agent", None).unwrap();
    std::fs::write(wt.join("a.txt"), "MINE\n").unwrap();
    let before = agora_node::git::diff(&wt, None).unwrap();
    assert!(
        before.contains("+MINE") && !before.contains("PRIVATEPLAN"),
        "{before}"
    );
    // The agent, writing only what a confined agent may write in the shared folder (objects/, refs/).
    let shared = m.join(".git");
    std::fs::write(
        shared.join("objects/info/alternates"),
        format!("{}\n", private.join(".git/objects").display()),
    )
    .unwrap();
    // A folder link under refs/heads (a junction on Windows, which any user may make) to the other repository's branches, and the
    // worktree's own HEAD (in its admin folder, which it may write) naming a branch through it.
    agora_platform::link_dir(
        &private.join(".git/refs/heads"),
        &shared.join("refs/heads/x"),
    )
    .unwrap();
    std::fs::write(shared.join("worktrees/wt/HEAD"), "ref: refs/heads/x/main\n").unwrap();
    let after = agora_node::git::diff(&wt, None);
    let _ = std::fs::remove_dir_all(&b);
    assert!(
        !after.as_ref().is_ok_and(|d| d.contains("PRIVATEPLAN")),
        "the node's diff showed another repository: {after:?}"
    );
}

/// Review of t-688: the worktree's own admin folder (which its agent may write) holds `refs/worktree`, which git reads: a link there
/// into another repository's branches, with alternates in the shared folder, must not make the node's diff show that repository.
#[test]
fn a_node_made_worktree_whose_admin_refs_link_elsewhere_does_not_show_another_repository() {
    let b = base("made-admin");
    let private = repo(&b, "private", "plan.txt", "PRIVATEPLAN\n");
    let m = repo(&b, "main", "a.txt", "x\n");
    let wt = b.join("wt");
    agora_node::git::create_worktree(&m, &wt, "agent", None).unwrap();
    let shared = m.join(".git");
    std::fs::write(
        shared.join("objects/info/alternates"),
        format!("{}\n", private.join(".git/objects").display()),
    )
    .unwrap();
    let admin = shared.join("worktrees/wt");
    std::fs::create_dir_all(admin.join("refs")).unwrap();
    agora_platform::link_dir(
        &private.join(".git/refs/heads"),
        &admin.join("refs/worktree"),
    )
    .unwrap();
    std::fs::write(admin.join("HEAD"), "ref: refs/worktree/main\n").unwrap();
    let after = agora_node::git::diff(&wt, None);
    let _ = std::fs::remove_dir_all(&b);
    assert!(
        !after.as_ref().is_ok_and(|d| d.contains("PRIVATEPLAN")),
        "the node's diff showed another repository: {after:?}"
    );
}

#[test]
fn a_folder_inside_a_repository_still_shows_its_own_changes() {
    let b = base("inside");
    let r = repo(&b, "repo", "web/a.txt", "x\n");
    std::fs::write(r.join("web/a.txt"), "MINE\n").unwrap();
    let d = agora_node::git::diff(&r.join("web"), None).unwrap();
    let _ = std::fs::remove_dir_all(&b);
    assert!(d.contains("+MINE") && d.contains("a/a.txt"), "{d}");
}
