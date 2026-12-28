//! ADR-0086 step 3: `agora hub takeover --from EXPORT` as the owner runs it on the machine that becomes the hub. From the old hub's
//! export, with this machine's terminal key (one of the owner's own devices, marked so on this machine's node and in the export), it
//! makes the next epoch's record with this machine's own new CA, keeps the CA before, names the machines that will have to join again,
//! and writes the record file `agora node follow` takes. Everything it can check is checked before anything changes.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::process::{Command, Stdio};

use agora_hub::store::{EventStore, SqliteStore};
use agora_protocol::v1::HubRecord;
use prost::Message;

#[path = "support/login_services.rs"]
mod login_services;
#[path = "support/takeover_setup.rs"]
mod takeover_setup;

use takeover_setup::{at_a_terminal, setup, Setup, FROM_NOW_ON, OLD_NAME};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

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

/// The takeover from `export` into `hub_dir` at a terminal: once it asks, `meanwhile` runs, then `typed` is the answer. The question
/// whether this machine runs the hub from now on (ADR-0086 Amendment F) is answered with Enter, which is no.
fn at_the_question(
    s: &Setup,
    export: &Path,
    hub_dir: &Path,
    meanwhile: impl FnOnce(),
    typed: &[u8],
) -> (bool, String) {
    let args = [
        "hub",
        "takeover",
        "--from",
        export.to_str().unwrap(),
        "--listen",
        "192.0.2.10:7443",
        "--name",
        "mac.example",
        "--hub-dir",
        hub_dir.to_str().unwrap(),
    ];
    let mut meanwhile = Some(meanwhile);
    let (ok, seen, _) = at_a_terminal(
        &s.home,
        &args,
        &[(OLD_NAME, typed), (FROM_NOW_ON, b"\r")],
        |step| {
            if let Some(f) = meanwhile.take().filter(|_| step == 0) {
                f();
            }
        },
    );
    (ok, seen)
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

/// t-15663: the newer record comes while the takeover copies the database, after its last look before the copy: it looks again, holding the
/// kept record against the node, and makes no record of its own.
#[test]
fn a_newer_record_that_comes_during_the_copy_stops_the_takeover() {
    use agora_node::hub_record::{hold, keep, LOCK_WAIT};
    use std::time::{Duration, Instant};
    let s = setup("newer-in-copy", true, true);
    let data = s.home.join("data");
    let hub_dir = s.root.join("hub");
    let held = hold(&data, LOCK_WAIT).unwrap();
    let (code, out) = std::thread::scope(|threads| {
        let run = threads.spawn(|| takeover(&s, &["--yes", "--old-hub", "blackview"]));
        // The database is in its place: only the look under the lock is left.
        let end = Instant::now() + Duration::from_secs(30);
        while !hub_dir.join("hub.db").exists() && !run.is_finished() {
            assert!(Instant::now() < end, "no database");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(500));
        let waited = !run.is_finished();
        keep(&data, &elsewhere(&s), "").unwrap();
        drop(held);
        let done = run.join().unwrap();
        assert!(waited, "it did not wait: {}", done.1);
        done
    });
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("newer address"), "{out}");
    // t-16074: what stays, and the next step, said here and not first by the next try's refusal.
    assert!(
        out.contains(&format!("stays, in {}", hub_dir.display())) && out.contains("add --replace"),
        "{out}"
    );
    assert_eq!(record_in(&hub_dir.join("hub.db")).unwrap().epoch, 1);
    assert!(!hub_dir.join("hub-record-epoch2.bin").exists());
    let _ = std::fs::remove_dir_all(&s.root);
}

/// t-15663: the kept record stays held by another process for longer than the takeover waits: it ends before anything is signed or made.
/// The copy is in place by then, so the next try is refused until it says `--replace`, as after every refusal behind the copy.
#[test]
fn a_takeover_that_cannot_have_the_kept_records_lock_makes_nothing() {
    use agora_node::hub_record::{hold, LOCK_WAIT};
    let s = setup("record-held", true, true);
    let hub_dir = s.root.join("hub");
    let held = hold(&s.home.join("data"), LOCK_WAIT).unwrap();
    let (code, out) = takeover(&s, &["--yes", "--old-hub", "blackview"]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("Nothing was lost; the copied data is kept"),
        "{out}"
    );
    assert!(out.contains("again with --replace"), "{out}");
    assert!(!out.contains("Only the copied data"), "said once: {out}");
    let there = record_in(&hub_dir.join("hub.db")).unwrap();
    assert_eq!(there.epoch, 1, "no record of its own");
    assert!(!hub_dir.join("hub-record-epoch2.bin").exists());
    // The next try, still held, moves that copy aside and says under which name.
    let (code, out) = takeover(&s, &["--yes", "--old-hub", "blackview", "--replace"]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("kept next to it as hub.db.before-import-"),
        "{out}"
    );
    drop(held);
    let (code, out) = takeover(&s, &["--yes", "--old-hub", "blackview"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("--replace"), "{out}");
    let (code, out) = takeover(&s, &["--yes", "--old-hub", "blackview", "--replace"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(record_in(&hub_dir.join("hub.db")).unwrap().epoch, 2);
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
    // Its hub is not to be started, so whether it stays here is not asked.
    assert!(!seen.contains(FROM_NOW_ON), "{seen}");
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
    assert!(seen.contains(FROM_NOW_ON), "{seen}");
    let second = record_in(&second_dir.join("hub.db")).unwrap();
    assert_eq!(second.epoch, 3);
    let (ok, out) = follow(&second_dir, &second);
    assert!(ok, "{out}");
    assert_eq!(agora_node::hub_record::epoch(&data), 3);
    let _ = std::fs::remove_dir_all(&s.root);
}
