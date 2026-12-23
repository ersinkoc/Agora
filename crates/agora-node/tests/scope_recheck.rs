//! While the user manager is checked again after an agent ended at once in its own scope: other agents still get theirs, and when the
//! answer is no, an agent whose start systemd-run refused runs outside a scope, also one with no restarts left. A test binary of its own,
//! since it puts a stand-in `systemd-run` first on PATH.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use agora_adapters::Manifest;
use agora_core::{AgentId, NodeId};
use agora_node::supervisor::{
    NodeLimits, RestartPolicy, StartRequest, Supervisor, SupervisorConfig, SupervisorEvent,
};
use agora_node::terminal::TerminalOptions;

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

/// Ticks until `done`, or 20 s have passed: the caller asserts what is missing.
fn tick_until(
    sup: &mut Supervisor,
    events: &mut Vec<SupervisorEvent>,
    mut done: impl FnMut(&Supervisor, &[SupervisorEvent]) -> bool,
) -> bool {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        events.extend(sup.tick(Instant::now()));
        if done(sup, events) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn gave_up(events: &[SupervisorEvent], id: &AgentId) -> bool {
    events
        .iter()
        .any(|e| matches!(e, SupervisorEvent::GaveUp { agent, .. } if agent == id))
}

#[test]
fn a_check_again_costs_no_agent_its_scope_nor_its_start() {
    let dir = std::env::temp_dir().join(format!("agora-scope-recheck-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    // The stand-in notes each check (the node's runs `true`) and each start. `slow`: a check waits until the test takes the file away (at
    // most 1.7 s: the node takes no answer in 2 s for a no). `dead`: the user manager is gone, so both fail before a program runs.
    let (calls, slow, dead) = (dir.join("calls"), dir.join("slow"), dir.join("dead"));
    let fake = bin.join("systemd-run");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\nfor l; do :; done\nif [ \"$l\" = true ]; then\n  echo check >> '{c}'\n  i=0; while [ -e '{s}' ] && [ $i -lt 85 ]; do sleep 0.02; i=$((i+1)); done\n  \
             [ -e '{d}' ] && exit 1\n  exit 0\nfi\necho \"start $*\" >> '{c}'\n[ -e '{d}' ] && exit 1\n\
             while [ \"$1\" != -- ]; do shift; done\nshift\nexec \"$@\"\n",
            c = calls.display(),
            s = slow.display(),
            d = dead.display()
        ),
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs = vec![bin.clone()];
    dirs.extend(std::env::split_paths(&path));
    // The only test in this binary: nothing else reads the environment while it changes.
    std::env::set_var("PATH", std::env::join_paths(dirs).unwrap());
    let said = |what: &str| {
        std::fs::read_to_string(&calls)
            .unwrap_or_default()
            .lines()
            .filter(|l| l.starts_with(what))
            .count()
    };

    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    // No restarts: what a check costs an agent shows at once.
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-1"),
        restart: RestartPolicy {
            max_restarts: 0,
            base_delay: Duration::from_millis(30),
            max_delay: Duration::from_millis(60),
        },
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    let end = Instant::now() + Duration::from_secs(20);
    while !agora_platform::own_scopes() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(agora_platform::own_scopes(), "the first answer is yes");
    for (kind, script) in [("runs", "sleep 60"), ("fails", "exit 3")] {
        sup.register(
            Manifest::parse(&format!(
                "kind = \"{kind}\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\", \"-c\", \"{script}\"]\n"
            ))
            .unwrap(),
        );
    }
    let start = |sup: &mut Supervisor, kind: &str, name: &str| {
        sup.start(
            &StartRequest {
                kind: kind.into(),
                checkout: repo.clone(),
                worktree_root: dir.join("worktrees"),
                name: name.into(),
                base: None,
            },
            Instant::now(),
        )
        .unwrap()
    };
    let running = |sup: &Supervisor, id: &AgentId| {
        sup.list()
            .into_iter()
            .find(|a| a.id == *id)
            .map(|a| (a.running, a.restarts))
    };
    let mut events = Vec::new();

    // The manager is well, an agent fails by itself: the check again is slow, and an agent started meanwhile has its scope.
    std::fs::write(&slow, "").unwrap();
    let failing = start(&mut sup, "fails", "failing");
    assert!(
        tick_until(&mut sup, &mut events, |_, _| said("check") == 2),
        "checked again: {events:?}"
    );
    let beside = start(&mut sup, "runs", "beside");
    assert!(
        tick_until(&mut sup, &mut events, |_, _| said("start") == 2),
        "started during a check, it has a scope: {events:?}"
    );
    std::fs::remove_file(&slow).unwrap();
    assert!(
        tick_until(&mut sup, &mut events, |_, e| gave_up(e, &failing)),
        "the answer is yes: the failure was its own: {events:?}"
    );
    assert_eq!(running(&sup, &failing), Some((false, 0)));
    assert_eq!(running(&sup, &beside), Some((true, 0)));

    // The manager is gone: the first start finds it, the second falls into the same check. Neither ran, so both start outside a scope.
    std::fs::write(&dead, "").unwrap();
    std::fs::write(&slow, "").unwrap();
    let first = start(&mut sup, "runs", "first");
    assert!(
        tick_until(&mut sup, &mut events, |_, _| said("check") == 3),
        "checked again: {events:?}"
    );
    let second = start(&mut sup, "runs", "second");
    // One is stopped while it waits for the answer: it stays stopped.
    let stopped = start(&mut sup, "runs", "stopped");
    let exited = |events: &[SupervisorEvent], id: &AgentId| {
        events
            .iter()
            .any(|e| matches!(e, SupervisorEvent::Exited { agent, .. } if agent == id))
    };
    assert!(
        tick_until(&mut sup, &mut events, |_, e| exited(e, &stopped)),
        "its start failed: {events:?}"
    );
    assert!(
        agora_platform::own_scopes_checked_again(),
        "still no answer"
    );
    sup.stop(&stopped).unwrap();
    std::fs::remove_file(&slow).unwrap();
    assert!(
        tick_until(&mut sup, &mut events, |s, _| {
            [&first, &second]
                .iter()
                .all(|id| running(s, id) == Some((true, 1)))
        }),
        "both run after one more start: {events:?}"
    );
    assert!(!gave_up(&events, &first) && !gave_up(&events, &second));
    assert_eq!(
        running(&sup, &stopped),
        Some((false, 0)),
        "no start after a stop"
    );
    // An exit is said together with the start it may still get: without that the node takes the files of the launch away, and the ledger
    // calls the agent ended.
    for id in [&first, &second, &stopped] {
        assert!(
            events
                .iter()
                .any(|e| matches!(e, SupervisorEvent::MayRestart { agent } if agent == id)),
            "{id:?}: {events:?}"
        );
    }
    assert!(!agora_platform::own_scopes(), "the answer was no");
    assert_eq!(said("check"), 3, "one check for both");
    assert_eq!(said("start"), 5, "the second starts went without");
    for id in [&beside, &first, &second] {
        sup.stop(id).unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);
}
