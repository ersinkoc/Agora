//! ADR-0155 slice 2 (t-2128): `team_grant` builds exactly the bytes of `schema/fixtures/signing/team-grant-v1.json`, which a separate
//! implementation wrote from the layout in docs/specs/protocol.md.
#![allow(clippy::expect_used)] // expect is allowed in tests

use agora_protocol::team_grant::{actions_ok, grant_message, lifetime_ok, GrantText};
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
fn team_grant_v1_vectors_follow_the_documented_layout() {
    // The first file is the published set; a file added later (fixtures are only ever added) brings new cases in the same layout.
    let mut cases = Vec::new();
    for name in ["team-grant-v1.json", "team-grant-v1-move-on-quota.json"] {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/signing")
            .join(name);
        let doc: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON");
        cases.extend(doc["cases"].as_array().expect("cases").iter().cloned());
    }
    assert!(cases.len() >= 4);
    for c in &cases {
        let s = |k: &str| c[k].as_str().expect(k);
        let n = |k: &str| c[k].as_u64().expect(k);
        let actions: Vec<String> = c["actions"]
            .as_array()
            .expect("actions")
            .iter()
            .map(|a| a.as_str().expect("action").to_string())
            .collect();
        assert!(actions_ok(&actions), "{}", s("name"));
        assert!(
            lifetime_ok(n("issued_at_ms"), n("expires_at_ms")),
            "{}",
            s("name")
        );
        let (first, bound) = (unhex(s("first_run_hex")), unhex(s("bound_run_hex")));
        let signed = grant_message(&GrantText {
            project_id: s("project_id"),
            leader_node_id: s("leader_node_id"),
            leader_agent_id: s("leader_agent_id"),
            first_run_id: &first,
            bound_run_id: &bound,
            team_version: n("team_version"),
            actions: &actions,
            include_skip_permissions: c["include_skip_permissions"]
                .as_bool()
                .expect("include_skip_permissions"),
            issued_at_ms: n("issued_at_ms"),
            expires_at_ms: n("expires_at_ms"),
            nonce: s("nonce"),
            signer_device_id: s("signer_device_id"),
        });
        assert_eq!(hex(&signed), s("signed_hex"), "{}", s("name"));
    }
}
