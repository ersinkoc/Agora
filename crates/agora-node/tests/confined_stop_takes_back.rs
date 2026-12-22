//! A node that stops and keeps its agents in the holder (ADR-0104 O2) ends an agent it confined (ADR-0050, Windows) itself, so the
//! permissions that agent was given are taken back at the stop, not left for the next start's recovery (WHITE 2026-12-01, t-513).
//! Only where the platform grants permissions folder by folder; elsewhere the test returns at once.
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

fn labelled(p: &Path) -> bool {
    let out = Command::new("icacls").arg(p).output().unwrap();
    String::from_utf8_lossy(&out.stdout).contains("Mandatory Label")
}

#[test]
fn a_stop_that_keeps_agents_ends_a_confined_one_and_takes_its_permissions_back() {
    private_home::init();
    if !agora_platform::NARROW_GIT_WRITES {
        return;
    }
    // The confinement is off by default until the maintainer switches it on; this test switches it on for its own process.
    std::env::set_var("AGORA_WINDOWS_CONFINEMENT", "1");
    if !agora_platform::sandbox_supported() {
        eprintln!("skipped: agents cannot be confined on this machine");
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("agora-confined-stop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::env::set_var("GIT_CEILING_DIRECTORIES", env!("CARGO_TARGET_TMPDIR"));
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);

    // An agent that runs until it is ended.
    let manifest = Manifest::parse(
        "kind = \"sleeper\"\ndisplay_name = \"Sleeper\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"cmd.exe\", \"/c\", \"ping -n 300 127.0.0.1 > nul\"]\n",
    )
    .unwrap();
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-1"),
        restart: RestartPolicy::default(),
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    sup.register(manifest);
    sup.set_sandbox(SandboxPolicy {
        level: Level::Worktree,
        ..Default::default()
    });
    let req = StartRequest {
        kind: "sleeper".into(),
        checkout: repo.clone(),
        worktree_root: dir.join("worktrees"),
        name: "a".into(),
        base: None,
    };
    match sup.start(&req, Instant::now()) {
        Ok(_) => {}
        // Refused before start where every user may create files, or the label cannot be set (as in `confined_git_commit.rs`): keep
        // only the user, with Full control, and SYSTEM, and start again.
        Err(
            SupervisorError::SandboxRefused(_, _, why @ ("broad_write_grant" | "label_failed"))
            | SupervisorError::SandboxRefusedAt(
                _,
                _,
                why @ ("broad_write_grant" | "label_failed"),
                _,
            ),
        ) => {
            eprintln!("refused before start ({why}); tightening the test folder");
            let who = Command::new("whoami").output().unwrap();
            let who = String::from_utf8_lossy(&who.stdout).trim().to_string();
            let out = Command::new("icacls")
                .arg(&dir)
                .args(["/inheritance:r", "/grant:r"])
                .arg(format!("{who}:(OI)(CI)F"))
                .args(["/grant:r", "*S-1-5-18:(OI)(CI)F", "/Q"])
                .output()
                .unwrap();
            assert!(out.status.success(), "icacls: {out:?}");
            // `/inheritance:r` keeps explicit entries: under a parent whose DACL is not marked auto-inherited (a CI runner's target folder),
            // a new folder gets the parent's entries, `Users` writes included, as explicit copies (CI run 46961839303, t-783). Drop those too, and
            // let everything below the folder inherit only what it now passes down.
            for sid in ["*S-1-5-32-545", "*S-1-1-0", "*S-1-5-11"] {
                let out = Command::new("icacls")
                    .arg(&dir)
                    .args(["/remove:g", sid, "/Q"])
                    .output()
                    .unwrap();
                assert!(out.status.success(), "icacls /remove:g {sid}: {out:?}");
            }
            let out = Command::new("icacls")
                .arg(dir.join("*"))
                .args(["/reset", "/T", "/C", "/Q"])
                .output()
                .unwrap();
            assert!(out.status.success(), "icacls /reset: {out:?}");
            sup.start(&req, Instant::now()).unwrap();
        }
        Err(e) => panic!("start: {e:?}"),
    }
    let worktree = dir.join("worktrees").join("a");
    // The confined agent's worktree carries its Low label while it runs.
    let end = Instant::now() + Duration::from_secs(30);
    while !labelled(&worktree) && Instant::now() < end {
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        labelled(&worktree),
        "the confined agent's worktree was never labelled"
    );

    // The stop that keeps agents: the confined one is ended, and what it was given is taken back with it.
    sup.end_confined();
    let left = labelled(&worktree);
    drop(sup);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        !left,
        "the stop left the confined agent's permissions in place"
    );
}
