//! t-606 (ADR-0092 decision 4, option A): `sign_in::method_bytes` and `signed_message` build exactly the bytes of
//! `schema/fixtures/signing/agent-sign-in-v1.json`, which a separate implementation wrote from the layout in
//! `docs/design/acp-authenticate.md`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use agora_protocol::sign_in::{method_bytes, signed_message};
use agora_protocol::v1::SignInMethod;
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

fn strings(v: &serde_json::Value) -> Vec<String> {
    v.as_array()
        .expect("list")
        .iter()
        .map(|x| x.as_str().expect("string").to_string())
        .collect()
}

#[test]
fn agent_sign_in_v1_vectors_follow_the_documented_layout() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/signing/agent-sign-in-v1.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON");
    let cases = doc["cases"].as_array().expect("cases");
    assert!(cases.len() >= 3);
    for c in cases {
        let m = &c["method"];
        let s = |k: &str| m[k].as_str().expect(k).to_string();
        let method = SignInMethod {
            id: s("id"),
            name: s("name"),
            description: s("description"),
            kind: i32::try_from(m["kind"].as_i64().expect("kind")).expect("enum"),
            args: strings(&m["args"]),
            env_names: strings(&m["env_names"]),
        };
        let name = c["name"].as_str().expect("name");
        assert_eq!(
            hex(&method_bytes(&method)),
            c["method_bytes_hex"].as_str().expect("hex"),
            "{name}"
        );
        let signed = signed_message(
            c["node_id"].as_str().expect("node"),
            c["agent_id"].as_str().expect("agent"),
            &method.id,
            &unhex(c["method_hash"].as_str().expect("hash")),
            c["nonce"].as_str().expect("nonce"),
            c["expires_at_ms"].as_u64().expect("expires"),
        );
        assert_eq!(
            hex(&signed),
            c["signed_hex"].as_str().expect("signed"),
            "{name}"
        );
    }
}

/// Text moved between fields, or between one argument and two, signs different bytes; so does an argument moved into the env names.
#[test]
fn moving_text_between_fields_changes_the_bytes() {
    let m = |id: &str, name: &str, args: &[&str], env: &[&str]| SignInMethod {
        id: id.into(),
        name: name.into(),
        args: args.iter().map(|s| (*s).to_string()).collect(),
        env_names: env.iter().map(|s| (*s).to_string()).collect(),
        ..Default::default()
    };
    assert_ne!(
        method_bytes(&m("ab", "c", &[], &[])),
        method_bytes(&m("a", "bc", &[], &[]))
    );
    assert_ne!(
        method_bytes(&m("x", "y", &["a b"], &[])),
        method_bytes(&m("x", "y", &["a", "b"], &[]))
    );
    assert_ne!(
        method_bytes(&m("x", "y", &["A"], &[])),
        method_bytes(&m("x", "y", &[], &["A"]))
    );
}
