//! ADR-0086 Amendment E (t-6136): `agora hub record --takeover MACHINE[,…] [--voter …] --days N` against a running hub. The hub
//! drafts, this machine's terminal key (one of the owner's devices) signs the record and its takeover part, and the hub runs its own
//! check: here two machines with a standby permission whose standbys never said they take part, so the hub refuses with its
//! `takeover_member_standby` field, in the command's words, and nothing is published. What will be signed is shown first and needs a
//! yes: without a terminal and without `--yes` nothing is signed. A name no machine has, and a key that is not the owner's, are
//! refused before anything is signed.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

fn agora(home: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(AGORA);
    c.args(args)
        .env("AGORA_HOME", home)
        .env("AGORA_LANG", "en")
        .stdin(Stdio::null());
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

#[path = "support/ports.rs"]
mod ports;
use ports::free_port;

/// A hub that said it runs, and its port. A port another program took between `free_port` and the hub's start is tried again with another
/// one; any other end shows what the hub said.
fn start_hub(home: &Path, hub_dir: &Path, port: impl FnMut() -> u16) -> (Child, u16) {
    let said = home.join("hub-said.txt");
    ports::start_on_free_port("0.0.0.0", port, |port| {
        let mut hub = agora(
            home,
            &[
                "hub",
                "run",
                "--listen",
                &format!("0.0.0.0:{port}"),
                "--name",
                "hub.test",
                "--hub-dir",
            ],
        )
        .arg(hub_dir)
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(&said).unwrap())
        .spawn()
        .unwrap();
        let mut out = BufReader::new(hub.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        if line.contains("running on") {
            std::thread::spawn(move || std::io::copy(&mut out, &mut std::io::sink()));
            return Ok(hub);
        }
        let _ = hub.kill();
        let ended = hub.wait().unwrap();
        let err = std::fs::read_to_string(&said).unwrap();
        Err(format!("ended ({ended}): {line}{err}"))
    })
}

/// Three machines the hub has heard from, as their `NodeOnline` left them: the hub's own and two others.
fn machines_online(hub_dir: &Path) {
    use agora_hub::store::EventStore;
    use agora_protocol::v1::{event::Body, Event, NodeOnline};
    use prost::Message;
    let store = agora_hub::store::SqliteStore::open(&hub_dir.join("hub.db")).unwrap();
    for (node, host) in [
        ("blackview", "blackview"),
        ("n-mac", "mac"),
        ("n-gm", "gmktec"),
    ] {
        let ev = Event {
            producer_id: node.into(),
            seq: 1,
            at_ms: 1,
            body: Some(Body::NodeOnline(NodeOnline {
                node_id: node.into(),
                hostname: host.into(),
                os: "linux".into(),
                ..Default::default()
            })),
        };
        store.append(node, 1, 1, &ev.encode_to_vec()).unwrap();
    }
}

#[test]
fn a_hub_whose_port_was_taken_is_started_on_another() {
    let root = std::env::temp_dir().join(format!("agora-takeover-port-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (home, hub_dir) = (root.join("home"), root.join("hub"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&hub_dir).unwrap();
    let held = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let taken = held.local_addr().unwrap().port();
    let mut first = Some(taken);
    let (mut hub, port) = start_hub(&home, &hub_dir, || first.take().unwrap_or_else(free_port));
    let _ = hub.kill();
    let _ = hub.wait();
    assert_ne!(port, taken);
    assert!(first.is_none(), "the taken port was tried");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[should_panic(expected = "try 1/")]
fn a_hub_failure_other_than_taken_port_stops_at_once() {
    let mut calls = 0;
    let _ = ports::start_on_free_port::<()>("127.0.0.1", free_port, |_| {
        calls += 1;
        assert_eq!(calls, 1, "must not retry a non-port error");
        Err("boom: unrelated failure".to_string())
    });
}

#[test]
fn the_owners_terminal_signs_a_takeover_list_and_the_hub_checks_it_as_a_windows() {
    let root = std::env::temp_dir().join(format!("agora-takeover-part-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    // One home for the hub and this machine's node and terminal key: the hub's own machine.
    let (home, hub_dir) = (root.join("home"), root.join("hub"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&hub_dir).unwrap();
    let (device, pkcs8) = agora_tui::device::Device::generate().unwrap();
    std::fs::write(home.join("tui-device.p8"), &pkcs8).unwrap();
    machines_online(&hub_dir);
    // A screen password, so the hub may listen on every address: a hub on loopback only names nowhere in its record (t-5296), and
    // its draft is never published.
    {
        let hub = agora_hub::hub::Hub::open(
            agora_hub::store::SqliteStore::open(&hub_dir.join("hub.db")).unwrap(),
        )
        .unwrap();
        agora_hub::password::ScreenPassword::with_iterations(hub.store(), 1)
            .set("a long enough screen password")
            .unwrap();
    }
    let (mut hub, port) = start_hub(&home, &hub_dir, free_port);
    // The owner's device, and the two other machines enrolled, as enrolment and `agora tui` would have left them.
    {
        let store = agora_hub::store::SqliteStore::open(&hub_dir.join("hub.db")).unwrap();
        agora_hub::devices::Devices::new(&store)
            .register("owner", &device.registration("Terminal", 1).unwrap(), 1)
            .unwrap();
        let conn = rusqlite::Connection::open(hub_dir.join("hub.db")).unwrap();
        for (serial, node) in [("s-mac", "n-mac"), ("s-gm", "n-gm")] {
            conn.execute(
                "INSERT INTO devices (serial, node_id, enrolled_ms) VALUES (?1, ?2, 1)",
                [serial, node],
            )
            .unwrap();
        }
    }
    // This machine's node enrolled from the hub's own home, so the hub knows which machine it runs on.
    let (_, code_text) = run(&home, &hub_dir, &["hub", "code"]);
    let code = code_text
        .split("Enrollment code: ")
        .nth(1)
        .and_then(|r| r.split(' ').next())
        .expect(&code_text)
        .to_string();
    let enrolled = agora(
        &home,
        &[
            "node",
            "enroll",
            "--hub",
            &format!("wss://localhost:{port}"),
            "--ca",
            hub_dir.join("ca.pem").to_str().unwrap(),
            "--code",
            &code,
            "--id",
            "blackview",
        ],
    )
    .output()
    .unwrap();
    assert!(
        enrolled.status.success(),
        "{}",
        String::from_utf8_lossy(&enrolled.stderr)
    );
    for machine in ["n-mac", "n-gm"] {
        let (code, text) = run(&home, &hub_dir, &["hub", "standby", "allow", machine]);
        assert_eq!(code, 0, "{text}");
    }
    let takeover = |extra: &[&str]| {
        let mut args = vec!["hub", "record", "--takeover", "gmktec,MAC", "--days", "30"];
        args.extend_from_slice(extra);
        run(&home, &hub_dir, &args)
    };
    // What will be signed, then no terminal to confirm in and no `--yes`: nothing signed, nothing published.
    let (code, text) = takeover(&[]);
    assert_eq!(code, 1, "{text}");
    assert!(
        text.contains("This signs record 1 of your Agora (epoch 1), with automatic takeover:")
            && text.contains(&format!("address: hub.test:{port}"))
            && text.contains("CA fingerprint (SHA-256): ")
            && text.contains("Automatic takeover: on until")
            && text.contains("(3 machines with this one; 2 make a majority)")
            && text.contains("1. gmktec (n-gm): may take over")
            && text.contains("2. mac (n-mac): may take over")
            && text.contains("no terminal to confirm in"),
        "{text}"
    );
    // Signed with `--yes`: the hub's own check refuses it, as a window's, since neither standby said it takes part.
    let (code, text) = takeover(&["--yes"]);
    assert_eq!(code, 1, "{text}");
    assert!(
        text.contains("Your Agora refused the record: a listed machine's standby copy has not said it takes part"),
        "{text}"
    );
    let (_, text) = run(&home, &hub_dir, &["hub", "record"]);
    assert!(text.contains("No saved address yet"), "{text}");
    // A name no machine has: refused before anything is signed.
    let (code, text) = run(
        &home,
        &hub_dir,
        &[
            "hub",
            "record",
            "--takeover",
            "mac",
            "--voter",
            "white",
            "--days",
            "7",
            "--yes",
        ],
    );
    assert_eq!(code, 1, "{text}");
    assert!(
        text.contains("No machine of this Agora is called \"white\""),
        "{text}"
    );
    // The hub's own machine on the list: refused before anything is signed.
    let (code, text) = run(
        &home,
        &hub_dir,
        &[
            "hub",
            "record",
            "--takeover",
            "mac,blackview",
            "--days",
            "7",
            "--yes",
        ],
    );
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("is the one your Agora runs on"), "{text}");
    // Days out of range: the usage, nothing asked.
    let (code, text) = run(
        &home,
        &hub_dir,
        &["hub", "record", "--takeover", "mac,gmktec", "--days", "91"],
    );
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("1 to 90"), "{text}");
    // A terminal key that is not one of the owner's devices: refused before connecting.
    let elsewhere = root.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let (_, other) = agora_tui::device::Device::generate().unwrap();
    std::fs::write(elsewhere.join("tui-device.p8"), &other).unwrap();
    let (code, text) = run(
        &elsewhere,
        &hub_dir,
        &[
            "hub",
            "record",
            "--takeover",
            "mac,gmktec",
            "--days",
            "7",
            "--yes",
        ],
    );
    assert_eq!(code, 1, "{text}");
    assert!(
        text.contains("terminal key is not one of the owner's devices"),
        "{text}"
    );
    let _ = hub.kill();
    let _ = hub.wait();
    let _ = std::fs::remove_dir_all(&root);
}
