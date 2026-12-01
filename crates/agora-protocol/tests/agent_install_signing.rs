//! ADR-0142: `agent_install::action_bytes` and `signed_message` build exactly the bytes of `schema/fixtures/signing/agent-install-v1.json`,
//! which a separate implementation wrote from the ADR's layout.
#![allow(clippy::expect_used)] // expect is allowed in tests

use agora_protocol::agent_install::{action_bytes, signed_message};
use agora_protocol::v1::AgentInstallAction;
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
fn agent_install_v1_vectors_follow_the_documented_layout() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/signing/agent-install-v1.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON");
    let cases = doc["cases"].as_array().expect("cases");
    assert!(cases.len() >= 3);
    for c in cases {
        let a = &c["action"];
        let s = |k: &str| a[k].as_str().expect(k).to_string();
        let action = AgentInstallAction {
            node_id: s("node_id"),
            name: s("name"),
            display: s("display"),
            version: s("version"),
            installed_version: s("installed_version"),
            change: i32::try_from(a["change"].as_i64().expect("change")).expect("enum"),
            installer: s("installer"),
            platform: s("platform"),
            url: s("url"),
            sha256: s("sha256"),
            archive_path: s("archive_path"),
            publisher: s("publisher"),
            publisher_key: s("publisher_key"),
            signature_key: s("signature_key"),
            target_dir: s("target_dir"),
            launcher: s("launcher"),
            list_version: a["list_version"].as_u64().expect("list_version"),
            verify_args: a["verify_args"]
                .as_array()
                .expect("verify_args")
                .iter()
                .map(|v| v.as_str().expect("arg").to_string())
                .collect(),
        };
        let name = c["name"].as_str().expect("name");
        assert_eq!(
            hex(&action_bytes(&action)),
            c["action_bytes_hex"].as_str().expect("hex"),
            "{name}"
        );
        let hash = unhex(c["action_hash"].as_str().expect("hash"));
        let signed = signed_message(
            &action.node_id,
            &action.name,
            &action.version,
            &hash,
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

/// Fields that would join the same under plain concatenation (one field's end moved into the next) sign different bytes.
#[test]
fn moving_text_between_fields_changes_the_bytes() {
    let a = AgentInstallAction {
        name: "ab".into(),
        display: "c".into(),
        ..Default::default()
    };
    let b = AgentInstallAction {
        name: "a".into(),
        display: "bc".into(),
        ..Default::default()
    };
    assert_ne!(action_bytes(&a), action_bytes(&b));
    let args = |v: &[&str]| AgentInstallAction {
        verify_args: v.iter().map(|s| (*s).to_string()).collect(),
        ..Default::default()
    };
    assert_ne!(
        action_bytes(&args(&["ab"])),
        action_bytes(&args(&["a", "b"]))
    );
}
