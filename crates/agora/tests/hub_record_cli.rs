//! ADR-0086 step 2: `agora hub record` as the hub's owner runs it on the hub machine: nothing before the owner confirmed one, then the
//! record in force as the hub keeps it in its log (the newest the hub published), its words cleaned, the CA fingerprint as `agora hub
//! fingerprint` prints it, and a machine's claim of a newer epoch when one was written.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use agora_hub::store::{EventStore, SqliteStore};
use agora_protocol::v1;
use prost::Message;

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

fn agora(home: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(AGORA)
        .args(args)
        .env("AGORA_HOME", home)
        .env("AGORA_LANG", "en")
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    (out.status.success(), text)
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agora-hubrecord-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn published(store: &SqliteStore, seq: u64, record: v1::HubRecord) {
    let event = v1::Event {
        producer_id: "hub".into(),
        seq,
        at_ms: 1,
        body: Some(v1::event::Body::HubRecordPublished(
            v1::HubRecordPublished {
                record: Some(record),
            },
        )),
    };
    store.append("hub", seq, 1, &event.encode_to_vec()).unwrap();
}

#[test]
fn the_record_in_force_is_shown_cleaned_with_a_machines_claim_of_a_newer_epoch() {
    let root = tmp("shown");
    let home = root.join("home");
    let hub = root.join("hub");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&hub).unwrap();
    let dir = hub.to_str().unwrap();
    // Not a hub folder yet: said so, and no success.
    let (ok, out) = agora(&home, &["hub", "record", "--hub-dir", dir]);
    assert!(!ok, "{out}");
    let store = SqliteStore::open(&hub.join("hub.db")).unwrap();
    let (ok, out) = agora(&home, &["hub", "record", "--hub-dir", dir]);
    assert!(ok, "{out}");
    assert!(out.contains("No saved address yet"), "{out}");

    let fingerprint = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
    let record = |serial: u64, addresses: Vec<String>| v1::HubRecord {
        group_id: "0123456789abcdef0123456789abcdef".into(),
        epoch: 1,
        serial,
        hub_name: "black\u{202e}view".into(),
        addresses,
        ca_fingerprint: fingerprint.into(),
        signer_device_id: "web-3fa9c1".into(),
        signature: vec![7; 64],
        ..Default::default()
    };
    published(&store, 1, record(1, vec!["192.168.1.20:7443".into()]));
    published(
        &store,
        2,
        record(
            2,
            vec!["blackview.local:7443".into(), "192.168.1.21:7443".into()],
        ),
    );
    store
        .set_setting(agora_hub::hub_record::NEWER_EPOCH_CLAIM_KEY, b"3 mac")
        .unwrap();
    // ADR-0086 step 3: a hub that stepped down says so, and where its state is.
    let down = v1::HubRecord {
        epoch: 3,
        hub_name: "mac".into(),
        ..Default::default()
    };
    store
        .set_setting(agora_hub::hub_record::SUPERSEDED_KEY, &down.encode_to_vec())
        .unwrap();
    drop(store);
    let (ok, out) = agora(&home, &["hub", "record", "--hub-dir", dir]);
    assert!(ok, "{out}");
    assert!(
        out.contains("Saved address for your Agora: epoch 1, record 2, confirmed by the owner’s device web-3fa9c1."),
        "{out}"
    );
    // The direction control is taken out, never printed to the terminal.
    assert!(
        out.contains("name: blackview") && !out.contains('\u{202e}'),
        "{out}"
    );
    assert!(out.contains("address: blackview.local:7443"), "{out}");
    assert!(out.contains("address: 192.168.1.21:7443"), "{out}");
    assert!(
        !out.contains("192.168.1.20:7443"),
        "the older record is not shown: {out}"
    );
    assert!(
        out.contains("CA fingerprint (SHA-256): 9F:86:D0:81:88:4C:7D:65:9A:2F:EA:A0:C5:5A:D0:15:A3:BF:4F:1B:2B:0B:82:2C:D1:5D:6C:15:B0:F0:0A:08"),
        "{out}"
    );
    assert!(
        out.contains("Machine mac reports a newer address for your Agora (epoch 3)."),
        "{out}"
    );
    assert!(
        out.contains("This machine stopped running your Agora")
            && out.contains("epoch 3")
            && out.contains("superseded-3.db"),
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// t-18764: restore warns only when the last hub publication names another CA.
/// Earlier authorities remain in the log after a takeover.
#[test]
fn restore_compares_only_the_last_published_authority() {
    let root = tmp("restore-ca");
    let hub = root.join("hub");
    std::fs::create_dir_all(&hub).unwrap();
    let ca = agora_hub::ca::Ca::generate("local").unwrap();
    let local = agora_hub::hub_record::ca_fingerprint(ca.cert_pem()).unwrap();
    std::fs::write(hub.join("ca.pem"), ca.cert_pem()).unwrap();
    std::fs::write(hub.join("ca.key"), ca.key_pem()).unwrap();
    let other = agora_hub::ca::Ca::generate("other").unwrap();
    let other = agora_hub::hub_record::ca_fingerprint(other.cert_pem()).unwrap();
    let backup = root.join("backup.db");
    let store = SqliteStore::open(&backup).unwrap();
    let publish = |epoch: u64, fingerprint: &str| {
        published(
            &store,
            epoch,
            v1::HubRecord {
                epoch,
                serial: 1,
                ca_fingerprint: fingerprint.to_owned(),
                ..Default::default()
            },
        );
    };
    let restore = |warn: bool| {
        let (ok, text) = agora(
            &root,
            &[
                "hub",
                "restore",
                backup.to_str().unwrap(),
                "--hub-dir",
                hub.to_str().unwrap(),
            ],
        );
        assert!(ok, "{text}");
        let done = text.find("Database restored").expect("success line");
        let warning = text.find("different certificate authority");
        assert_eq!(warning.is_some(), warn, "{text}");
        if let Some(at) = warning {
            assert!(at < done, "{text}");
            assert!(
                text.contains("join again") && text.contains("hub import"),
                "{text}"
            );
        }
    };
    restore(false);
    publish(1, &local);
    restore(false);
    publish(2, &other);
    restore(true);
    assert!(hub.join("hub.db.before-restore-2").is_file());
    let turkish = Command::new(AGORA)
        .args(["hub", "restore"])
        .arg(&backup)
        .arg("--hub-dir")
        .arg(&hub)
        .env("AGORA_HOME", &root)
        .env("AGORA_LANG", "tr")
        .output()
        .unwrap();
    assert!(turkish.status.success());
    let text = String::from_utf8_lossy(&turkish.stdout);
    assert!(
        text.contains("başka bir sertifika yetkilisini") && text.contains("hub import"),
        "{text}"
    );
    publish(3, &local);
    restore(false);
    publish(4, &other);
    // A newer event of a different kind does not replace the record.
    let later = v1::Event {
        producer_id: "hub".into(),
        seq: 5,
        at_ms: 2,
        body: Some(v1::event::Body::NodeUpdateProgress(Default::default())),
    };
    store.append("hub", 5, 2, &later.encode_to_vec()).unwrap();
    restore(true);
    publish(6, "unreadable");
    restore(false);
    drop(store);
    std::fs::remove_dir_all(root).unwrap();
}
