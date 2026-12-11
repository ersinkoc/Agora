//! ADR-0019 Amendment D (t-6172): `node_restart::signed_message` builds exactly the bytes of
//! `schema/fixtures/signing/node-restart-v1.json`, which a separate implementation wrote from the amendment's text.
#![allow(clippy::expect_used)] // expect is allowed in tests

use agora_protocol::node_restart::signed_message;
use std::path::PathBuf;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn node_restart_v1_vectors_follow_the_documented_layout() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/signing/node-restart-v1.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON");
    let cases = doc["cases"].as_array().expect("cases");
    assert!(cases.len() >= 3);
    for c in cases {
        let s = |k: &str| c[k].as_str().expect(k);
        let signed = signed_message(
            s("node_id"),
            c["expires_at_ms"].as_u64().expect("expires"),
            s("nonce"),
        );
        assert_eq!(hex(&signed), s("signed_hex"), "{}", s("name"));
    }
}

/// Text moved between neighbouring fields signs different bytes, and a restart never signs what an update does.
#[test]
fn moving_text_between_fields_changes_the_bytes_and_the_domain_is_its_own() {
    assert_ne!(signed_message("n1", 5, "x"), signed_message("n", 15, "x"));
    assert_ne!(signed_message("n", 5, "1x"), signed_message("n", 51, "x"));
    let update = agora_protocol::node_update::signed_message("n", "", "", "", "", "", 5, "x");
    assert_ne!(signed_message("n", 5, "x"), update);
    assert!(signed_message("n", 5, "x").starts_with(b"agora-node-restart-v1\0"));
}
