//! ADR-0166: `agent_self_update::action_bytes` and `signed_message` build exactly the bytes of
//! `schema/fixtures/signing/agent-self-update-v1.json`, which a separate implementation wrote from the ADR's layout.
#![allow(clippy::expect_used)] // expect is allowed in tests

use agora_protocol::agent_self_update::{action_bytes, signed_message, Action};
use std::path::PathBuf;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

#[test]
fn agent_self_update_v1_vectors_follow_the_documented_layout() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/signing/agent-self-update-v1.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON");
    let cases = doc["cases"].as_array().expect("cases");
    assert!(cases.len() >= 3);
    for c in cases {
        let a = &c["action"];
        let s = |k: &str| a[k].as_str().expect(k).to_string();
        let b = |k: &str| a[k].as_bool().expect(k);
        let argv: Vec<String> = a["argv"]
            .as_array()
            .expect("argv")
            .iter()
            .map(|v| v.as_str().expect("arg").to_string())
            .collect();
        let (node_id, kind, executable, from_version) =
            (s("node_id"), s("kind"), s("executable"), s("from_version"));
        let action = Action {
            node_id: &node_id,
            kind: &kind,
            check: b("check"),
            executable: &executable,
            argv: &argv,
            from_version: &from_version,
            allow_while_running: b("allow_while_running"),
        };
        let name = c["name"].as_str().expect("name");
        let bytes = action_bytes(&action);
        assert_eq!(
            hex(&bytes),
            c["action_bytes_hex"].as_str().expect("hex"),
            "{name}"
        );
        let signed = signed_message(
            &node_id,
            &kind,
            action.check,
            &unhex(c["action_hash"].as_str().expect("hash")),
            c["nonce"].as_str().expect("nonce"),
            c["expires_at_ms"].as_u64().expect("expires_at_ms"),
        );
        assert_eq!(
            hex(&signed),
            c["signed_hex"].as_str().expect("hex"),
            "{name}"
        );
    }
}
