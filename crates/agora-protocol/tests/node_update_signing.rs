//! ADR-0019 Amendment A (t-601): `node_update::signed_message` builds exactly the bytes of `schema/fixtures/signing/node-update-v1.json`,
//! which a separate implementation wrote from the amendment's text.
#![allow(clippy::expect_used)] // expect is allowed in tests

use agora_protocol::node_update::signed_message;
use std::path::PathBuf;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn node_update_v1_vectors_follow_the_documented_layout() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/signing/node-update-v1.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON");
    let cases = doc["cases"].as_array().expect("cases");
    assert!(cases.len() >= 3);
    for c in cases {
        let s = |k: &str| c[k].as_str().expect(k);
        let signed = signed_message(
            s("node_id"),
            s("version"),
            s("channel"),
            s("target"),
            s("manifest_sha256"),
            s("binary_sha256"),
            c["expires_at_ms"].as_u64().expect("expires"),
            s("nonce"),
        );
        assert_eq!(hex(&signed), s("signed_hex"), "{}", s("name"));
    }
}

/// Text moved between neighbouring fields signs different bytes.
#[test]
fn moving_text_between_fields_changes_the_bytes() {
    let a = signed_message("n", "1.2", "stable", "t", "m", "b", 5, "x");
    let b = signed_message("n", "1.", "2stable", "t", "m", "b", 5, "x");
    let c = signed_message("n", "1.2", "stable", "t", "m", "b", 51, "");
    let d = signed_message("n", "1.2", "stable", "t", "m", "b", 5, "1");
    assert_ne!(a, b);
    assert_ne!(c, d);
}
