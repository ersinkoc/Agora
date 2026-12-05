//! ADR-0156 slice 1 (t-2154): `quota_share` builds exactly the bytes of `schema/fixtures/signing/quota-share-v1.json`, which a separate
//! implementation wrote from the layout in docs/specs/protocol.md ("Plan limits on routes").
#![allow(clippy::expect_used)] // expect is allowed in tests

use agora_protocol::quota_share::{group_clear_message, group_set_message, project_message};
use std::path::PathBuf;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn quota_share_v1_vectors_follow_the_documented_layout() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/signing/quota-share-v1.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON");
    let cases = doc["cases"].as_array().expect("cases");
    let mut actions = std::collections::BTreeSet::new();
    for c in cases {
        let s = |k: &str| c[k].as_str().expect(k);
        let at = c["signed_at_ms"].as_u64().expect("signed_at_ms");
        let signed = match s("action") {
            "group-set" => group_set_message(
                s("node_id"),
                s("kind"),
                s("account"),
                s("group"),
                at,
                s("nonce"),
            ),
            "group-clear" => {
                group_clear_message(s("node_id"), s("kind"), s("account"), at, s("nonce"))
            }
            "project" => {
                let routes: Vec<String> = c["routes"]
                    .as_array()
                    .expect("routes")
                    .iter()
                    .map(|r| r.as_str().expect("route").to_string())
                    .collect();
                project_message(
                    s("project_id"),
                    c["share"].as_bool().expect("share"),
                    &routes,
                    at,
                    s("nonce"),
                )
            }
            other => panic!("unknown action {other}"),
        };
        assert_eq!(hex(&signed), s("signed_hex"), "{}", s("name"));
        actions.insert(s("action").to_string());
    }
    assert_eq!(actions.len(), 3, "every action has a vector");
}
