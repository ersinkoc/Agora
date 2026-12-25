//! ADR-0086 step 3: `agora hub takeover --from EXPORT` as the owner runs it on the machine that becomes the hub. From the old hub's
//! export, with this machine's terminal key (one of the owner's own devices, marked so on this machine's node and in the export), it
//! makes the next epoch's record with this machine's own new CA, keeps the CA before, names the machines that will have to join again,
//! and writes the record file `agora node follow` takes. Everything it can check is checked before anything changes.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use agora_hub::hub::Hub;
use agora_hub::store::{EventStore, SqliteStore};
use agora_protocol::v1::HubRecord;
use prost::Message;

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

struct Setup {
    root: PathBuf,
    home: PathBuf,
    export: PathBuf,
    old_ca: String,
    device_id: String,
}

/// The old hub (its CA, its record of epoch 1 signed by the terminal key, the owner's device, an enrolled machine without a recorded
/// key) exported; and this machine: its terminal key, its node joined to the old hub (the CA pinned) and trusting that key as the
/// owner's (`owner_marked`). `with_record`: whether the old hub had confirmed a record.
fn setup(name: &str, owner_marked: bool, with_record: bool) -> Setup {
    let root = std::env::temp_dir().join(format!("agora-takeover-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let home = root.join("home");
    std::fs::create_dir_all(home.join("link")).unwrap();
    std::fs::create_dir_all(home.join("data")).unwrap();
    let (device, pkcs8) = agora_tui::device::Device::generate().unwrap();
    std::fs::write(home.join("tui-device.p8"), &pkcs8).unwrap();
    let old_ca = agora_hub::ca::Ca::generate("blackview")
        .unwrap()
        .cert_pem()
        .to_string();
    // The old hub.
    let old = root.join("old.db");
    let hub = Hub::open(SqliteStore::open(&old).unwrap()).unwrap();
    agora_hub::devices::Devices::new(hub.store())
        .register("owner", &device.registration("Terminal", 1).unwrap(), 1)
        .unwrap();
    if with_record {
        let mut r = HubRecord {
            group_id: hub.group_id().unwrap(),
            epoch: 1,
            serial: 1,
            hub_name: "blackview".into(),
            addresses: vec!["blackview.local:7443".into()],
            ca_fingerprint: agora_hub::hub_record::ca_fingerprint(&old_ca).unwrap(),
            ca_cert_pem: old_ca.clone(),
            issued_at_ms: 1,
            signer_device_id: device.id.clone(),
            ..Default::default()
        };
        r.signature = device
            .sign(&agora_protocol::hub_record::signed_message(&r))
            .unwrap();
        hub.publish_hub_record(r, 1).unwrap();
    }
    drop(hub);
    // A machine enrolled before keys were recorded.
    rusqlite::Connection::open(&old)
        .unwrap()
        .execute(
            "INSERT INTO devices (serial, node_id, enrolled_ms) VALUES ('ab', 'old-laptop', 1)",
            [],
        )
        .unwrap();
    let export = root.join("blackview.export");
    SqliteStore::open(&old).unwrap().export_to(&export).unwrap();
    // This machine's node.
    std::fs::write(home.join("link").join("ca.pem"), &old_ca).unwrap();
    std::fs::write(home.join("link").join("node-id"), "mac").unwrap();
    std::fs::write(home.join("link").join("url"), "wss://blackview.local:7443").unwrap();
    agora_node::device_trust::confirm(
        &home
            .join("data")
            .join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &device.id,
        &device.public_key(),
        owner_marked,
    )
    .unwrap();
    Setup {
        root,
        home,
        export,
        old_ca,
        device_id: device.id.clone(),
    }
}

fn takeover(s: &Setup, extra: &[&str]) -> (i32, String) {
    let hub_dir = s.root.join("hub");
    let out = Command::new(AGORA)
        .args(["hub", "takeover", "--from"])
        .arg(&s.export)
        .args([
            "--listen",
            "192.0.2.10:7443",
            "--name",
            "mac.example",
            "--hub-dir",
        ])
        .arg(&hub_dir)
        .args(extra)
        .env("AGORA_HOME", &s.home)
        .env("AGORA_LANG", "en")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    (out.status.code().unwrap_or(-1), text)
}

fn no_hub(s: &Setup) {
    assert!(!s.root.join("hub").join("hub.db").exists());
}

fn record_in(db: &Path) -> Option<HubRecord> {
    let store = SqliteStore::open(db).unwrap();
    let (view, _) = agora_hub::projection::View::rebuild(&store).unwrap();
    view.hub_record
}

fn check_startup_hint(name: &str, role: &str, folder: &str, addr: &str, plain: bool) {
    let s = setup(name, true, true);
    let dir = serde_json::to_string(&s.root.join(folder)).unwrap();
    let settings =
        format!("roles = [\"{role}\"]\nui = \"none\"\nhub_listen = \"{addr}\"\nhub_dir = {dir}\n");
    let path = s.home.join("machine.toml");
    std::fs::write(&path, &settings).unwrap();
    let (code, out) = takeover(&s, &["--yes", "--old-hub", "blackview"]);
    assert_eq!(code, 0, "{name}: {out}");
    assert_eq!(std::fs::read_to_string(path).unwrap(), settings);
    assert!(out.contains("agora hub fingerprint"), "{out}");
    assert_eq!(out.contains("\"agora\""), plain, "{name}: {out}");
    assert_eq!(out.contains("agora hub run"), !plain, "{name}: {out}");
    if !plain {
        assert!(
            out.contains("--listen 192.0.2.10:7443 --hub-dir DIR"),
            "{out}"
        );
        assert!(
            out.contains(&s.root.join("hub").display().to_string()),
            "{out}"
        );
        assert!(out.contains("terminal open"), "{out}");
    }
    std::fs::remove_dir_all(s.root).unwrap();
}

#[test]
fn startup_hint_for_a_joined_machine() {
    check_startup_hint("joined", "node", "hub", "192.0.2.10:7443", false);
}

#[test]
fn startup_hint_for_a_different_folder() {
    check_startup_hint("other-folder", "hub", "other", "192.0.2.10:7443", false);
}

#[test]
fn startup_hint_for_a_different_listener() {
    check_startup_hint("other-port", "hub", "hub", "192.0.2.10:8443", false);
}

#[test]
fn startup_hint_for_a_matching_hub() {
    check_startup_hint("matching", "hub", "hub", "192.0.2.10:7443", true);
}

#[test]
fn the_owners_terminal_takes_over_from_the_export_with_a_new_ca() {
    let s = setup("ok", true, true);
    // No terminal and no --yes: shown, nothing changed.
    let (code, out) = takeover(&s, &[]);
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("in place of \"blackview\" (epoch 2)"), "{out}");
    assert!(out.contains("mac.example:7443"), "{out}");
    assert!(
        out.contains("Machine old-laptop") && out.contains("join again"),
        "{out}"
    );
    no_hub(&s);
    // --yes names what it takes over: alone, or with another name, nothing changes.
    let (code, out) = takeover(&s, &["--yes"]);
    assert_eq!(code, 2, "{out}");
    let (code, out) = takeover(&s, &["--yes", "--old-hub", "mac"]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("The export is from \"blackview\". You entered \"mac\"."),
        "{out}"
    );
    no_hub(&s);
    // With --yes and the old hub's name: done.
    let (code, out) = takeover(&s, &["--yes", "--old-hub", "blackview"]);
    assert_eq!(code, 0, "{out}");
    let hub_dir = s.root.join("hub");
    let r = record_in(&hub_dir.join("hub.db")).unwrap();
    assert_eq!((r.epoch, r.serial), (2, 1));
    assert_eq!(r.signer_device_id, s.device_id);
    assert!(r.addresses.contains(&"mac.example:7443".to_string()));
    let new_ca = std::fs::read_to_string(hub_dir.join("ca.pem")).unwrap();
    assert_eq!(r.ca_cert_pem, new_ca);
    assert_ne!(new_ca, s.old_ca);
    // The CA before, kept for its machines' certificates.
    let store = SqliteStore::open(&hub_dir.join("hub.db")).unwrap();
    assert_eq!(
        store
            .setting(agora_hub::hub_record::PREVIOUS_CA_KEY)
            .unwrap()
            .map(|b| String::from_utf8(b).unwrap()),
        Some(s.old_ca.clone())
    );
    drop(store);
    // The file `agora node follow` takes.
    let file = std::fs::read(hub_dir.join("hub-record-epoch2.bin")).unwrap();
    assert_eq!(HubRecord::decode(file.as_slice()).unwrap(), r);
    assert!(
        out.contains("agora node follow") && out.contains("here too"),
        "{out}"
    );
    // Again: the folder has state now.
    let (code, _) = takeover(&s, &["--yes", "--old-hub", "blackview"]);
    assert_eq!(code, 1);
    let _ = std::fs::remove_dir_all(&s.root);
}

#[test]
fn a_takeover_is_refused_before_anything_changes() {
    // The terminal key is trusted on this machine but not marked as the owner's.
    let s = setup("unmarked", false, true);
    let (code, out) = takeover(&s, &["--yes", "--old-hub", "blackview"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("hub.takeover_not_owner"), "{out}");
    no_hub(&s);
    let _ = std::fs::remove_dir_all(&s.root);
    // The old hub never confirmed a record: nothing to take over from.
    let s = setup("norecord", true, false);
    let (code, out) = takeover(&s, &["--yes", "--old-hub", "blackview"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("hub.takeover_no_record"), "{out}");
    no_hub(&s);
    let _ = std::fs::remove_dir_all(&s.root);
    // This machine joined another Agora (another CA pinned, no record kept).
    let s = setup("other", true, true);
    let other = agora_hub::ca::Ca::generate("elsewhere")
        .unwrap()
        .cert_pem()
        .to_string();
    std::fs::write(s.home.join("link").join("ca.pem"), other).unwrap();
    let (code, out) = takeover(&s, &["--yes", "--old-hub", "blackview"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("hub.takeover_other_group"), "{out}");
    no_hub(&s);
    let _ = std::fs::remove_dir_all(&s.root);
}

/// The takeover from `export` into `hub_dir` at a terminal: once it asks, `meanwhile` runs, then `typed` is the answer.
fn at_the_question(
    s: &Setup,
    export: &Path,
    hub_dir: &Path,
    meanwhile: impl FnOnce(),
    typed: &[u8],
) -> (bool, String) {
    use agora_platform::{spawn, PtyConfig};
    use std::time::{Duration, Instant};
    let mut cfg = PtyConfig::new(vec![
        AGORA.into(),
        "hub".into(),
        "takeover".into(),
        "--from".into(),
        export.display().to_string(),
        "--listen".into(),
        "192.0.2.10:7443".into(),
        "--name".into(),
        "mac.example".into(),
        "--hub-dir".into(),
        hub_dir.display().to_string(),
    ]);
    cfg.env
        .push(("AGORA_HOME".into(), s.home.display().to_string()));
    cfg.env.push(("AGORA_LANG".into(), "en".into()));
    let mut p = spawn(&cfg).expect("spawn takeover");
    let mut seen = String::new();
    let end = Instant::now() + Duration::from_secs(20);
    while !seen.contains("type the previous machine’s name") {
        assert!(Instant::now() < end, "never asked; got: {seen:?}");
        if let Ok(chunk) = p.output().recv_timeout(Duration::from_millis(100)) {
            seen.push_str(&String::from_utf8_lossy(&chunk));
        }
    }
    meanwhile();
    // An answer sooner than a person could read is ignored (the prompt's own rule).
    std::thread::sleep(Duration::from_millis(900));
    p.write_input(typed).unwrap();
    let status = p.wait().unwrap();
    while let Ok(chunk) = p.output().recv_timeout(Duration::from_millis(300)) {
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
    (status.success(), seen)
}

/// At a terminal the person confirms by typing the old hub's name: another name changes nothing, the right one takes over.
#[test]
fn the_person_types_the_old_hubs_name_to_confirm() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let s = setup("terminal", true, true);
    let hub_dir = s.root.join("hub");
    let answer = |typed: &[u8]| at_the_question(&s, &s.export, &hub_dir, || (), typed);
    let (ok, seen) = answer(b"mac\r");
    assert!(ok, "{seen}");
    no_hub(&s);
    let (ok, seen) = answer(b"blackview\r");
    assert!(ok, "{seen}");
    assert_eq!(record_in(&hub_dir.join("hub.db")).unwrap().epoch, 2);
    let _ = std::fs::remove_dir_all(&s.root);
}

/// The record of a takeover made elsewhere (epoch 2, its own CA), of the export's Agora and signed as the export's record is.
fn elsewhere(s: &Setup) -> HubRecord {
    let ca = agora_hub::ca::Ca::generate("elsewhere").unwrap();
    let mut r = record_in(&s.export).unwrap();
    r.epoch = 2;
    r.hub_name = "elsewhere".into();
    r.ca_cert_pem = ca.cert_pem().to_string();
    r.ca_fingerprint = agora_hub::hub_record::ca_fingerprint(ca.cert_pem()).unwrap();
    r
}

/// This machine's node keeps the record of a takeover made elsewhere (epoch 2). The export of epoch 1 would make another epoch 2, which
/// this machine's own node refuses: with nobody to ask it is refused, naming the newer hub. A kept record that cannot be read could be
/// that newer one: refused too.
#[test]
fn an_export_older_than_the_record_this_machine_follows_is_refused_unattended() {
    let s = setup("kept-newer", true, true);
    let data = s.home.join("data");
    agora_node::hub_record::keep(&data, &elsewhere(&s), "").unwrap();
    let (code, out) = takeover(&s, &["--yes", "--old-hub", "blackview"]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("follows a newer Agora, on \"elsewhere\" (epoch 2)"),
        "{out}"
    );
    no_hub(&s);
    std::fs::write(data.join(agora_node::hub_record::FILE), b"\xff not one").unwrap();
    let (code, out) = takeover(&s, &["--yes", "--old-hub", "blackview"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("cannot be read"), "{out}");
    no_hub(&s);
    let _ = std::fs::remove_dir_all(&s.root);
}

/// The newer record arrives while the question stands: the person was not told of it, so nothing is taken over.
#[test]
fn a_newer_record_that_comes_during_the_question_stops_the_takeover() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let s = setup("newer-meanwhile", true, true);
    let keep = || agora_node::hub_record::keep(&s.home.join("data"), &elsewhere(&s), "").unwrap();
    let (ok, seen) = at_the_question(&s, &s.export, &s.root.join("hub"), keep, b"blackview\r");
    assert!(!ok, "{seen}");
    assert!(seen.contains("newer address"), "{seen}");
    no_hub(&s);
    let _ = std::fs::remove_dir_all(&s.root);
}

/// The hub of epoch 2 is lost for good, this machine follows its record, and only the export of epoch 1 is left: a person told so takes
/// over from it, then from an export of what that made. This machine refuses the first record and follows the second (epoch 3).
#[test]
fn an_old_export_leads_past_a_lost_newer_hub_in_two_steps() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let s = setup("lost-newer", true, true);
    let data = s.home.join("data");
    let lost = elsewhere(&s);
    agora_node::hub_record::keep(&data, &lost, "").unwrap();
    std::fs::write(s.home.join("link").join("ca.pem"), &lost.ca_cert_pem).unwrap();
    let run = |args: &[&str]| {
        let out = Command::new(AGORA)
            .args(args)
            .env("AGORA_HOME", &s.home)
            .env("AGORA_LANG", "en")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned()
            + &String::from_utf8_lossy(&out.stderr);
        (out.status.success(), text)
    };
    let follow = |dir: &Path, r: &HubRecord| {
        let file = dir.join(format!("hub-record-epoch{}.bin", r.epoch));
        run(&[
            "node",
            "follow",
            file.to_str().unwrap(),
            "--yes",
            "--fingerprint",
            &r.ca_fingerprint,
        ])
    };
    let (first_dir, second_dir) = (s.root.join("hub"), s.root.join("hub2"));
    let (ok, seen) = at_the_question(&s, &s.export, &first_dir, || (), b"blackview\r");
    assert!(ok, "{seen}");
    // Said before the question.
    let warned = seen.find("a second time").expect(&seen);
    assert!(warned < seen.find("type the previous").unwrap(), "{seen}");
    let first = record_in(&first_dir.join("hub.db")).unwrap();
    assert_eq!(first.epoch, 2);
    let (ok, out) = follow(&first_dir, &first);
    assert!(!ok, "{out}");
    let export = s.root.join("first.export");
    let (ok, out) = run(&[
        "hub",
        "export",
        export.to_str().unwrap(),
        "--hub-dir",
        first_dir.to_str().unwrap(),
    ]);
    assert!(ok, "{out}");
    let typed = format!("{}\r", first.hub_name);
    let (ok, seen) = at_the_question(&s, &export, &second_dir, || (), typed.as_bytes());
    assert!(ok, "{seen}");
    assert!(!seen.contains("a second time"), "{seen}");
    let second = record_in(&second_dir.join("hub.db")).unwrap();
    assert_eq!(second.epoch, 3);
    let (ok, out) = follow(&second_dir, &second);
    assert!(ok, "{out}");
    assert_eq!(agora_node::hub_record::epoch(&data), 3);
    let _ = std::fs::remove_dir_all(&s.root);
}
