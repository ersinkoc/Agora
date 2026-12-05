//! `agora team` (ADR-0155 slice 1, t-2158) with real `agora` processes: the command line is checked before anything is reached, a
//! machine with no hub is told so, and a hub that does not keep teams yet (the release fence: `team.v1` is not advertised) is said
//! to, with nothing sent. The writer's own answers are tested with t-2125.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn agora(home: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(AGORA);
    c.args(args).env("AGORA_HOME", home).env("AGORA_LANG", "en");
    c
}

/// A folder of this test's own, under Cargo's target folder (never the system temp folder).
fn tmp(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("team-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn team(home: &Path, hub_dir: &Path, args: &[&str]) -> Output {
    agora(home, &[&["team"], args].concat())
        .arg("--hub-dir")
        .arg(hub_dir)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// A hub of the test's own, on a free port; its folder is what `agora team` reads.
fn hub(root: &Path) -> (Proc, PathBuf) {
    let (dir, home) = (root.join("hub"), root.join("hub-home"));
    std::fs::create_dir_all(&home).unwrap();
    let mut child = agora(
        &home,
        &[
            "hub",
            "run",
            "--listen",
            "127.0.0.1:0",
            "--name",
            "localhost",
            "--hub-dir",
        ],
    )
    .arg(&dir)
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.contains("running on "), "{line}");
    (Proc(child), dir)
}

#[test]
fn a_wrong_command_line_is_refused_before_any_hub_is_reached() {
    let root = tmp("args");
    let nowhere = root.join("no-hub");
    let o = team(&root, &nowhere, &["role", "demo", "mac/agent-1", "boss"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    assert!(
        err(&o).contains("There is no role called boss."),
        "{}",
        err(&o)
    );
    let o = team(&root, &nowhere, &["lead", "demo", "agent-1"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    assert!(
        err(&o).contains("The arguments were not understood."),
        "{}",
        err(&o)
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_machine_without_a_hub_is_told_where_to_run_it() {
    let root = tmp("nohub");
    let o = team(&root, &root.join("no-hub"), &["show", "demo"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(
        err(&o).contains("run it on the machine that runs the hub"),
        "{}",
        err(&o)
    );
    assert!(o.stdout.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

/// ADR-0155 (t-2125 slice 2b-3b): a hub that keeps teams answers `show` with the project's team (none yet here) and refuses a change
/// for an agent it does not know, changing nothing.
#[test]
fn a_hub_that_keeps_teams_shows_an_empty_one_and_refuses_an_agent_it_does_not_know() {
    let root = tmp("fence");
    let (_hub, dir) = hub(&root);
    let o = team(&root, &dir, &["show", "demo"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert_eq!(String::from_utf8_lossy(&o.stdout), "version\t0\n");
    assert!(
        err(&o).contains("Nobody in this project has a role yet."),
        "{}",
        err(&o)
    );
    for args in [
        &["lead", "demo", "mac/agent-1"][..],
        &["unbind", "demo", "mac/agent-1"],
    ] {
        let o = team(&root, &dir, args);
        assert_eq!(o.status.code(), Some(1), "{args:?}: {}", err(&o));
        assert!(
            err(&o).contains("Nothing was changed."),
            "{args:?}: {}",
            err(&o)
        );
        assert!(o.stdout.is_empty(), "{args:?}");
    }
    let _ = std::fs::remove_dir_all(&root);
}
