//! ADR-0169 (t-6001): `flow::message_of` builds exactly the bytes of `schema/fixtures/signing/flow-enable-v1.json`, which a separate
//! implementation wrote from the documented layout.
#![allow(clippy::expect_used)] // expect is allowed in tests

use agora_protocol::flow::message_of;
use agora_protocol::v1::{flow_role_binding, FlowBudget, FlowRoleBinding, FlowStatement};
use agora_protocol::v1::{TeamAgentIdentity, TeamRole};
use std::path::PathBuf;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn binding(b: &serde_json::Value) -> FlowRoleBinding {
    let to = if let Some(role) = b["role"].as_str() {
        let role = TeamRole::from_str_name(role).expect("role");
        flow_role_binding::To::Role(role as i32)
    } else {
        let a = &b["agent"];
        flow_role_binding::To::Agent(TeamAgentIdentity {
            node_id: a["node_id"].as_str().expect("node").into(),
            agent_id: a["agent_id"].as_str().expect("agent").into(),
            first_run_id: unhex(a["first_run_hex"].as_str().expect("run")),
        })
    };
    FlowRoleBinding {
        slot: b["slot"].as_str().expect("slot").into(),
        to: Some(to),
    }
}

#[test]
fn flow_enable_v1_vectors_follow_the_documented_layout() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/signing/flow-enable-v1.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON");
    let cases = doc["cases"].as_array().expect("cases");
    assert!(cases.len() >= 4);
    for c in cases {
        let s = |k: &str| c[k].as_str().expect(k).to_string();
        let n = |k: &str| c[k].as_u64().expect(k);
        let budget = c.get("budget").map(|b| {
            let limit = |k: &str| u32::try_from(b[k].as_u64().expect(k)).expect(k);
            FlowBudget {
                tasks: limit("tasks"),
                steps_per_task: limit("steps_per_task"),
                checks_per_hour: limit("checks_per_hour"),
            }
        });
        let statement = FlowStatement {
            project_id: s("project_id"),
            name: s("name"),
            flow: Vec::new(), // Signed through its hash.
            flow_sha256: unhex(&s("flow_sha256_hex")),
            bindings: c["bindings"]
                .as_array()
                .expect("bindings")
                .iter()
                .map(binding)
                .collect(),
            budget,
            include_skip_permissions: c["include_skip_permissions"].as_bool().expect("skip"),
            team_version: n("team_version"),
            issued_at_ms: n("issued_at_ms"),
            expires_at_ms: n("expires_at_ms"),
            nonce: s("nonce"),
            signer_device_id: s("signer_device_id"),
            signature: vec![7; 64], // Not part of the signed bytes.
            replaces_flow_sha256: Vec::new(),
        };
        assert_eq!(
            hex(&message_of(&statement)),
            s("signed_hex"),
            "{}",
            s("case")
        );
    }
}
