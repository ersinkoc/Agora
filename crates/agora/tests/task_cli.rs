//! `agora task checkpoint`, `agora task transfer` (ADR-0156 slice 3, t-3205 S9) and `agora task take-back` (S6) with real `agora`
//! processes: the command line is checked before any hub is reached, and a hub whose boards do not hold the task says so, with nothing
//! sent. A hand-on and a Take back between live agents are the one-machine acceptance run's (S10, scripts/e2e-task-handon.mjs).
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
        .join(format!("task-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn task(home: &Path, hub_dir: &Path, args: &[&str]) -> Output {
    agora(home, &[&["task"], args].concat())
        .arg("--hub-dir")
        .arg(hub_dir)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// A hub of the test's own, on a free port; its folder is what `agora task` reads.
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
    let ok_id = "0a".repeat(16);
    for args in [
        &["checkpoint", "t-1"][..],
        &["transfer", "t-1", "--project", "demo"],
        &["transfer", "t-1", "--project", "demo", "--to", "agent-2"],
        &["transfer", "--project", "demo", "--to", "lap/agent-2"],
        // A repeat names its claim, and a claim belongs to a repeat.
        &[
            "transfer",
            "t-1",
            "--project",
            "demo",
            "--to",
            "lap/agent-2",
            "--id",
            &ok_id,
        ],
        &[
            "transfer",
            "t-1",
            "--project",
            "demo",
            "--to",
            "lap/agent-2",
            "--claim",
            "3",
        ],
        // A Take back names no target and no hand-on id.
        &["take-back", "t-1"],
        &["take-back", "--project", "demo"],
        &[
            "take-back",
            "t-1",
            "--project",
            "demo",
            "--to",
            "lap/agent-2",
        ],
        &["take-back", "t-1", "--project", "demo", "--id", &ok_id],
    ] {
        let o = task(&root, &nowhere, args);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", err(&o));
        assert!(
            err(&o).contains("The arguments were not understood."),
            "{args:?}: {}",
            err(&o)
        );
    }
    for id in ["1234", &"0".repeat(32), &"zz".repeat(16)] {
        let o = task(
            &root,
            &nowhere,
            &[
                "transfer",
                "t-1",
                "--project",
                "demo",
                "--to",
                "lap/agent-2",
                "--id",
                id,
                "--claim",
                "3",
            ],
        );
        assert_eq!(o.status.code(), Some(2), "{id}: {}", err(&o));
        assert!(
            err(&o).contains("--id takes the 32 hexadecimal characters"),
            "{id}: {}",
            err(&o)
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_machine_without_a_hub_is_told_where_to_run_it() {
    let root = tmp("nohub");
    let o = task(
        &root,
        &root.join("no-hub"),
        &["checkpoint", "t-1", "--project", "demo"],
    );
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(
        err(&o).contains("`agora task` reads the boards your Agora shows"),
        "{}",
        err(&o)
    );
    assert!(o.stdout.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_hub_without_the_task_says_so_and_nothing_is_handed_on() {
    let root = tmp("hub");
    let (_hub, dir) = hub(&root);
    let o = task(&root, &dir, &["checkpoint", "t-1", "--project", "demo"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(
        err(&o).contains("Task t-1 is not on the shared board of project demo"),
        "{}",
        err(&o)
    );
    let o = task(
        &root,
        &dir,
        &["checkpoint", "t-1", "--project", "demo", "--board", "lap"],
    );
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(
        err(&o).contains("Task t-1 is not on lap's own board of project demo"),
        "{}",
        err(&o)
    );
    let o = task(
        &root,
        &dir,
        &[
            "transfer",
            "t-1",
            "--project",
            "demo",
            "--to",
            "lap/agent-2",
            "--board",
            "lap",
        ],
    );
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(
        err(&o).contains("Task t-1 is not on lap's own board of project demo"),
        "{}",
        err(&o)
    );
    // Nothing was planned, so nothing was sent.
    assert!(
        o.stdout.is_empty(),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
    let o = task(
        &root,
        &dir,
        &[
            "take-back",
            "t-1",
            "--project",
            "demo",
            "--board",
            "lap",
            "--claim",
            "3",
        ],
    );
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(
        err(&o).contains("Task t-1 is not on lap's own board of project demo"),
        "{}",
        err(&o)
    );
    assert!(
        o.stdout.is_empty(),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
    let _ = std::fs::remove_dir_all(&root);
}
