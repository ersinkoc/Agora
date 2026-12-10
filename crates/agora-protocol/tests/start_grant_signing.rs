//! ADR-0170 (t-5861): `start_grant::grant_message` builds exactly the bytes of `schema/fixtures/signing/start-grant-v1.json`, which a
//! separate implementation wrote from the documented layout.
#![allow(clippy::expect_used)] // expect is allowed in tests

use agora_protocol::start_grant::{grant_message, GrantText};
use std::path::PathBuf;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn words(v: &serde_json::Value) -> Vec<String> {
    v.as_array()
        .expect("list")
        .iter()
        .map(|w| w.as_str().expect("text").to_string())
        .collect()
}

#[test]
fn start_grant_v1_vectors_follow_the_documented_layout() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/signing/start-grant-v1.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON");
    let cases = doc["cases"].as_array().expect("cases");
    assert!(cases.len() >= 4);
    for c in cases {
        let s = |k: &str| c[k].as_str().expect(k).to_string();
        let n = |k: &str| c[k].as_u64().expect(k);
        let small = |k: &str| u32::try_from(n(k)).expect(k);
        let (who, kinds, folders) = (words(&c["who"]), words(&c["kinds"]), words(&c["folders"]));
        let (node_id, project_id, grant_id, signer) = (
            s("node_id"),
            s("project_id"),
            s("grant_id"),
            s("signer_device_id"),
        );
        let text = GrantText {
            node_id: &node_id,
            project_id: &project_id,
            grant_id: &grant_id,
            who: &who,
            kinds: &kinds,
            folders: &folders,
            skip_permissions: c["skip_permissions"].as_bool().expect("skip_permissions"),
            max_running: small("max_running"),
            starts_per_hour: small("starts_per_hour"),
            quota_percent: small("quota_percent"),
            issued_at_ms: n("issued_at_ms"),
            expires_at_ms: n("expires_at_ms"),
            signer_device_id: &signer,
        };
        assert_eq!(
            hex(&grant_message(&text)),
            c["signed_hex"].as_str().expect("hex"),
            "{}",
            c["name"].as_str().expect("name")
        );
    }
}
