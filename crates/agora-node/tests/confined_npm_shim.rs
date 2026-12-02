//! A confined agent whose program is a bare name found on `PATH` as an npm command shim (Windows): it reads the shim's folder on itself
//! and its direct files, and the one package folder the shim runs, whole; another package in the same `node_modules` stays closed, and
//! nothing below the shim's folder but that package is walked (agent-113's option A for the cost of a program folder holding npm's
//! global packages). Its own test binary: it switches the confinement on and puts the shim's folder on `PATH` for its process.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "private_home/mod.rs"]
mod private_home;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use agora_adapters::Manifest;
use agora_core::NodeId;
use agora_node::sandbox::{Level, SandboxPolicy};
use agora_node::supervisor::{
    NodeLimits, RestartPolicy, StartRequest, Supervisor, SupervisorConfig,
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

fn acl(p: &Path) -> String {
    let out = Command::new("icacls").arg(p).output().unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn a_bare_npm_shim_reads_its_folder_and_its_one_package_and_nothing_else_there() {
    private_home::init();
    std::env::set_var("AGORA_WINDOWS_CONFINEMENT", "1");
    if !agora_platform::sandbox_supported() {
        eprintln!("skipped: agents cannot be confined on this machine");
        return;
    }
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("agora-npm-shim-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    assert!(!base.display().to_string().contains(' '));
    // Only the user and SYSTEM, as a folder under the user's profile is.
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

    // npm's global folder: the shim, a file beside it, the package it runs and another package.
    let npm = base.join("npm");
    let (pkg, other) = (
        npm.join("node_modules").join("tool-pkg").join("lib"),
        npm.join("node_modules").join("other-pkg"),
    );
    for d in [&pkg, &other] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(pkg.join("data.txt"), "PKG-CONTENT").unwrap();
    std::fs::write(other.join("secret.txt"), "OTHER-CONTENT").unwrap();
    std::fs::write(npm.join("beside.txt"), "BESIDE-CONTENT").unwrap();
    // As npm writes one: its one package path is quoted after `%dp0%`. The other package is reached by a spelling the node does not
    // parse, so it is not given.
    std::fs::write(
        npm.join("tool.cmd"),
        "@ECHO off\r\nSETLOCAL\r\nSET dp0=%~dp0\r\n\
         type \"%dp0%\\node_modules\\tool-pkg\\lib\\data.txt\" > got-pkg 2>&1\r\n\
         type %~dp0node_modules\\other-pkg\\secret.txt > got-other 2>&1\r\n\
         type %~dp0beside.txt > got-beside 2>&1\r\n\
         echo done> finished\r\nping -n 30 127.0.0.1 > nul\r\n",
    )
    .unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs = vec![npm.clone()];
    dirs.extend(std::env::split_paths(&path));
    std::env::set_var("PATH", std::env::join_paths(dirs).unwrap());
    assert_eq!(
        agora_platform::program_file("tool", None),
        Some(npm.join("tool.cmd"))
    );
    let other_before = acl(&other.join("secret.txt"));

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
    let worktrees = home.join("worktrees");
    let cfg = agora_node::daemon::NodeConfig {
        node_id: "node-1".into(),
        socket: home.join("node.sock"),
        data_dir: data.clone(),
        worktree_root: worktrees.clone(),
        manifests_dir: home.join("manifests"),
        projects: Vec::new(),
        limits: NodeLimits::default(),
        resume_all: false,
    };
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-1"),
        restart: RestartPolicy::default(),
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    sup.register(
        Manifest::parse(
            "kind = \"tool\"\ndisplay_name = \"Tool\"\nversion = \"1\"\nmin_engine = 4\n[process]\nlaunch = [\"tool\"]\n",
        )
        .unwrap(),
    );
    sup.set_sandbox(SandboxPolicy {
        level: Level::Worktree,
        protect: agora_node::daemon::node_private_paths(&cfg),
        data_dir: Some(data.clone()),
        ..Default::default()
    });
    sup.start(
        &StartRequest {
            kind: "tool".into(),
            checkout: repo.clone(),
            worktree_root: worktrees.clone(),
            name: "a".into(),
            base: None,
        },
        Instant::now(),
    )
    .unwrap();
    let wt = worktrees.join("a");
    let end = Instant::now() + Duration::from_secs(30);
    while !wt.join("finished").exists() && Instant::now() < end {
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(100));
    }
    let read = |f: &str| std::fs::read_to_string(wt.join(f)).unwrap_or_default();
    // While it runs: the other package was never walked.
    let other_during = acl(&other.join("secret.txt"));
    sup.end_confined();
    drop(sup);
    let (got_pkg, got_beside, got_other) = (read("got-pkg"), read("got-beside"), read("got-other"));
    let _ = Command::new("cmd")
        .args(["/c", "rmdir", "/s", "/q"])
        .arg(&base)
        .output();
    assert!(got_pkg.contains("PKG-CONTENT"), "the package: {got_pkg}");
    assert!(
        got_beside.contains("BESIDE-CONTENT"),
        "the file beside the shim: {got_beside}"
    );
    assert!(
        !got_other.contains("OTHER-CONTENT"),
        "another package was read: {got_other}"
    );
    assert_eq!(other_during, other_before, "another package was walked");
}
