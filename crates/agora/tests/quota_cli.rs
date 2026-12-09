//! ADR-0156 slice 1 (t-2286): `agora quota project` and `agora quota group` against a running hub. The terminal key (one of the owner's
//! devices) signs, the hub checks and keeps a project's settings and answers them; a key that is not the owner's, a missing key, a
//! wrong word and a machine that cannot take a group are each refused in words, and nothing is kept.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

fn agora(home: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(AGORA);
    c.args(args).env("AGORA_HOME", home).env("AGORA_LANG", "en");
    c
}

fn run(home: &Path, hub_dir: &Path, args: &[&str]) -> (i32, String) {
    let out = agora(home, args)
        .arg("--hub-dir")
        .arg(hub_dir)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr),
    )
}

#[test]
fn the_owners_terminal_sets_a_projects_plan_limit_sharing_and_the_hub_keeps_it() {
    let root = std::env::temp_dir().join(format!("agora-quota-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (home, hub_dir) = (root.join("home"), root.join("hub"));
    std::fs::create_dir_all(&home).unwrap();
    // This machine's terminal key, one of the owner's devices; another machine's key that is not.
    let (device, pkcs8) = agora_tui::device::Device::generate().unwrap();
    std::fs::write(home.join("tui-device.p8"), &pkcs8).unwrap();
    let stranger = root.join("stranger");
    std::fs::create_dir_all(&stranger).unwrap();
    let (_, other) = agora_tui::device::Device::generate().unwrap();
    std::fs::write(stranger.join("tui-device.p8"), &other).unwrap();
    let mut hub = agora(
        &root.join("run"),
        &["hub", "run", "--listen", "127.0.0.1:0", "--hub-dir"],
    )
    .arg(&hub_dir)
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    let mut out = BufReader::new(hub.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert!(line.contains("running on"), "{line}");
    std::thread::spawn(move || std::io::copy(&mut out, &mut std::io::sink()));
    {
        let store = agora_hub::store::SqliteStore::open(&hub_dir.join("hub.db")).unwrap();
        agora_hub::devices::Devices::new(&store)
            .register("owner", &device.registration("Terminal", 1).unwrap(), 1)
            .unwrap();
    }

    // Never set: off, no routes, nobody signed.
    let (code, text) = run(&home, &hub_dir, &["quota", "project", "p1"]);
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("Project p1: its agents don't see plan limits."),
        "{text}"
    );
    assert!(text.contains("Nobody has set this yet."), "{text}");
    // t-2155: the project view says so while sharing is off.
    let (code, text) = run(&home, &hub_dir, &["quota", "show", "--project", "p1"]);
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("Project p1 does not share plan limits with its agents."),
        "{text}"
    );

    // Turned on with two routes (given out of order and once twice): kept sorted, signed by this terminal, and who sees what is said.
    let (code, text) = run(
        &home,
        &hub_dir,
        &[
            "quota",
            "project",
            "p1",
            "--share",
            "on",
            "--route",
            "team-max",
            "--route",
            "laptop/claude-code",
            "--route",
            "team-max",
        ],
    );
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("Project p1: its agents see plan limits."),
        "{text}"
    );
    assert!(
        text.contains("Routes it may use: laptop/claude-code, team-max"),
        "{text}"
    );
    assert!(
        text.contains(&format!("Set by device {}.", device.id)),
        "{text}"
    );
    assert!(text.contains("every member of this project"), "{text}");
    let (_, text) = run(&home, &hub_dir, &["quota", "project", "p1"]);
    assert!(text.contains("its agents see plan limits"), "{text}");
    assert!(text.contains("laptop/claude-code, team-max"), "{text}");

    // A key that is not one of the owner's devices: refused, nothing changed.
    let (code, text) = run(
        &stranger,
        &hub_dir,
        &["quota", "project", "p1", "--share", "off"],
    );
    assert_eq!(code, 1, "{text}");
    assert!(
        text.contains(
            "Error approval.signature_invalid: Could not verify the answer (request: quota_project)."
        ),
        "{text}"
    );
    // Without the terminal key nothing is asked; a read needs none.
    let nokey = root.join("nokey");
    let (code, text) = run(
        &nokey,
        &hub_dir,
        &["quota", "project", "p1", "--share", "off"],
    );
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("no terminal key"), "{text}");
    let (code, text) = run(&nokey, &hub_dir, &["quota", "project", "p1"]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("its agents see plan limits"), "{text}");

    // Turned off without naming routes: the routes in force are kept (read first and signed again), and nothing is disclosed.
    let (code, text) = run(
        &home,
        &hub_dir,
        &["quota", "project", "p1", "--share", "off"],
    );
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("its agents don't see plan limits"), "{text}");
    assert!(
        text.contains("Routes it may use: laptop/claude-code, team-max"),
        "{text}"
    );
    assert!(!text.contains("every member of this project"), "{text}");
    // `--no-routes` empties them.
    let (code, text) = run(
        &home,
        &hub_dir,
        &["quota", "project", "p1", "--share", "on", "--no-routes"],
    );
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("its agents see plan limits"), "{text}");
    assert!(
        text.contains("only those its running agents already use"),
        "{text}"
    );
    // t-2155: shared, but nothing read yet; no group words taken; and advice for a task no board has.
    let (code, text) = run(&home, &hub_dir, &["quota", "show", "--project", "p1"]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("Plan limits of project p1:"), "{text}");
    assert!(
        text.contains("No route of this project has a reading yet."),
        "{text}"
    );
    let (code, text) = run(&home, &hub_dir, &["quota", "show"]);
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("No machine has taken a plan limit group from you yet."),
        "{text}"
    );
    let (code, text) = run(
        &home,
        &hub_dir,
        &[
            "task",
            "advice",
            "t-9",
            "--project",
            "p1",
            "--role",
            "reviewer",
        ],
    );
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("task.not_found"), "{text}");
    for bad in [
        &["task", "advice", "t-9"][..],
        &["task", "advice", "t-9", "--project", "p1", "--role", "boss"][..],
        &["quota", "show", "extra"][..],
    ] {
        let (code, text) = run(&home, &hub_dir, bad);
        assert_eq!(code, 2, "{bad:?}: {text}");
    }

    // Words that are not a group or a route are refused before anything is signed.
    let (code, text) = run(
        &home,
        &hub_dir,
        &["quota", "group", "set", "laptop", "claude-code", "Me@x.org"],
    );
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("Me@x.org is not a group name"), "{text}");
    let (code, text) = run(
        &home,
        &hub_dir,
        &["quota", "project", "p1", "--share", "on", "--route", "Team"],
    );
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("Team is not a route"), "{text}");

    // A group for a machine that is not connected, so has not agreed to take groups: refused by the hub, nothing sent, said with the
    // machine's own setting.
    let (code, text) = run(
        &home,
        &hub_dir,
        &["quota", "group", "set", "laptop", "claude-code", "team-max"],
    );
    assert_eq!(code, 1, "{text}");
    assert!(
        text.contains(
            "laptop did not take the group: it is not connected, or it does not share plan limits"
        ),
        "{text}"
    );

    let _ = hub.kill();
    let _ = hub.wait();
    let _ = std::fs::remove_dir_all(&root);
}
