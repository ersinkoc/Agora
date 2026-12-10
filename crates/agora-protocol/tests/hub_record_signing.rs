//! ADR-0086 step 2 (M3.9): `hub_record::signed_message` builds exactly the bytes of `schema/fixtures/signing/hub-record-v1.json`, which a
//! separate implementation wrote from the documented layout. The hashes in the file are checked by the hub and the node (which hash).
#![allow(clippy::expect_used)] // expect is allowed in tests

use agora_protocol::hub_record::{is_newer, signed_message};
use agora_protocol::v1::HubRecord;
use std::path::PathBuf;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn record_of(c: &serde_json::Value) -> HubRecord {
    let s = |k: &str| c[k].as_str().expect(k).to_string();
    HubRecord {
        group_id: s("group_id"),
        epoch: c["epoch"].as_u64().expect("epoch"),
        serial: c["serial"].as_u64().expect("serial"),
        hub_name: s("hub_name"),
        addresses: c["addresses"]
            .as_array()
            .expect("addresses")
            .iter()
            .map(|a| a.as_str().expect("address").to_string())
            .collect(),
        ca_fingerprint: s("ca_fingerprint"),
        ca_cert_pem: String::new(),
        previous_record_hash: s("previous_record_hash"),
        issued_at_ms: c["issued_at_ms"].as_u64().expect("issued"),
        signer_device_id: s("signer_device_id"),
        signature: Vec::new(),
        ..Default::default()
    }
}

#[test]
fn hub_record_v1_vectors_follow_the_documented_layout() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/signing/hub-record-v1.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON");
    let cases = doc["cases"].as_array().expect("cases");
    assert!(cases.len() >= 8);
    let mut seen = std::collections::HashSet::new();
    for c in cases {
        let r = record_of(c);
        let bytes = hex(&signed_message(&r));
        assert_eq!(
            bytes,
            c["signed_hex"].as_str().expect("signed_hex"),
            "{}",
            c["name"]
        );
        assert!(
            seen.insert(bytes),
            "two cases sign the same bytes: {}",
            c["name"]
        );
        // The PEM and the signature are not signed.
        let mut other = r.clone();
        other.ca_cert_pem = "-----BEGIN CERTIFICATE-----".into();
        other.signature = vec![1; 64];
        assert_eq!(signed_message(&other), signed_message(&r));
    }
}

#[test]
fn records_are_ordered_by_epoch_then_serial_never_by_time() {
    let r = |epoch, serial, at| HubRecord {
        epoch,
        serial,
        issued_at_ms: at,
        ..Default::default()
    };
    assert!(is_newer(&r(1, 2, 0), &r(1, 1, 9)));
    assert!(is_newer(&r(2, 1, 0), &r(1, 9, 9)));
    assert!(
        !is_newer(&r(1, 1, 9), &r(1, 1, 0)),
        "a later time is not newer"
    );
    assert!(!is_newer(&r(1, 9, 0), &r(2, 1, 0)));
}
