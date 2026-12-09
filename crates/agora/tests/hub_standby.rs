//! ADR-0086 Amendment B (t-947): `agora hub standby allow|withdraw MACHINE | list` against a running hub: the hub drafts, this machine's
//! terminal key (one of the owner's devices) signs, the hub checks and keeps the grant; a machine it has not enrolled is refused.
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
fn the_owners_terminal_allows_and_withdraws_a_standby_and_the_hub_keeps_it() {
    let root = std::env::temp_dir().join(format!("agora-standby-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (home, hub_dir) = (root.join("home"), root.join("hub"));
    std::fs::create_dir_all(&home).unwrap();
    // This machine's terminal key.
    let (device, pkcs8) = agora_tui::device::Device::generate().unwrap();
    std::fs::write(home.join("tui-device.p8"), &pkcs8).unwrap();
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
    // The owner's device, and an enrolled machine, as enrolment and `agora tui` would have left them.
    {
        let store = agora_hub::store::SqliteStore::open(&hub_dir.join("hub.db")).unwrap();
        agora_hub::devices::Devices::new(&store)
            .register("owner", &device.registration("Terminal", 1).unwrap(), 1)
            .unwrap();
        let conn = rusqlite::Connection::open(hub_dir.join("hub.db")).unwrap();
        conn.execute(
            "INSERT INTO devices (serial, node_id, enrolled_ms) VALUES ('s-laptop', 'laptop', 1)",
            [],
        )
        .unwrap();
    }
    let (code, text) = run(&home, &hub_dir, &["hub", "standby", "list"]);
    assert_eq!(
        (code, text.contains("No machine has been allowed")),
        (0, true),
        "{text}"
    );
    let (code, text) = run(&home, &hub_dir, &["hub", "standby", "allow", "laptop"]);
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("laptop may now keep a standby copy of your Agora (permission number 1)"),
        "{text}"
    );
    let (_, text) = run(&home, &hub_dir, &["hub", "standby", "list"]);
    assert!(
        text.contains(&format!(
            "laptop: allowed (number 1, signed by {})",
            device.id
        )),
        "{text}"
    );
    let (code, text) = run(&home, &hub_dir, &["hub", "standby", "withdraw", "laptop"]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("permission number 2"), "{text}");
    let (_, text) = run(&home, &hub_dir, &["hub", "standby", "list"]);
    assert!(text.contains("laptop: withdrawn (number 2"), "{text}");
    // A machine the hub has not enrolled: refused in words, nothing kept.
    let (code, text) = run(&home, &hub_dir, &["hub", "standby", "allow", "ghost"]);
    assert_eq!(code, 1, "{text}");
    assert!(
        text.contains("Machine ghost is not a machine of this Agora"),
        "{text}"
    );
    // Without the terminal key nothing is asked.
    let (code, text) = run(
        &root.join("elsewhere"),
        &hub_dir,
        &["hub", "standby", "allow", "laptop"],
    );
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("no terminal key"), "{text}");
    let _ = hub.kill();
    let _ = hub.wait();
    let _ = std::fs::remove_dir_all(&root);
}

/// ADR-0086 Amendment C (t-2320): a direct writer asks the running hub to carry its change to a standby and says what happened; the
/// change is saved and the exit code is 0 in every case. With no standby connected nothing waits; a token the hub refuses is said as
/// such (never "not running"); with the hub stopped it says the standby gets the change once the hub runs.
#[test]
fn the_direct_writers_say_whether_a_standby_holds_the_change() {
    let root = std::env::temp_dir().join(format!("agora-flush-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (home, hub_dir) = (root.join("home"), root.join("hub"));
    std::fs::create_dir_all(&home).unwrap();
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

    let (code, text) = run(&home, &hub_dir, &["hub", "user", "add", "alice"]);
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("No standby copy is connected to your Agora, so nothing had to wait."),
        "{text}"
    );
    assert!(text.contains("Added alice as member"), "{text}");
    let id = "alice";

    // A folder whose token the running hub refuses (a copy of this hub folder pointing at the same hub, with another token; the hub
    // reads its own token file, so the original is left alone): warned, never "not running", and the role is changed all the same.
    let other = root.join("other-hub");
    std::fs::create_dir_all(&other).unwrap();
    rusqlite::Connection::open(hub_dir.join("hub.db"))
        .unwrap()
        .execute("VACUUM INTO ?1", [other.join("hub.db").to_str().unwrap()])
        .unwrap();
    for f in ["listen", "ca.pem"] {
        std::fs::copy(hub_dir.join(f), other.join(f)).unwrap();
    }
    std::fs::write(other.join("token"), "not-the-token\n").unwrap();
    let (code, text) = run(&home, &other, &["hub", "user", "role", id, "viewer"]);
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("refused this Agora data folder's token"),
        "{text}"
    );
    assert!(!text.contains("not running"), "{text}");
    let (_, list) = run(&home, &other, &["hub", "user", "list"]);
    assert!(list.contains("viewer"), "{list}");
    // The same change on the hub's own folder: its token is taken, and no standby is connected.
    let (code, text) = run(&home, &hub_dir, &["hub", "user", "role", id, "viewer"]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("No standby copy is connected"), "{text}");

    // The hub stopped (its `listen` file stays): nothing waited, the change saved.
    let _ = hub.kill();
    let _ = hub.wait();
    let (code, text) = run(&home, &hub_dir, &["hub", "user", "remove", id]);
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("Your Agora is not running here; the standby copy gets this change once your Agora runs again."),
        "{text}"
    );
    let (_, list) = run(&home, &hub_dir, &["hub", "user", "list"]);
    assert!(!list.contains("viewer"), "{list}");
    let _ = std::fs::remove_dir_all(&root);
}
