#![allow(clippy::unwrap_used)]

use agora_protocol::bound_prompt::{status_bytes, submit_bytes};
use agora_protocol::v1::{
    AgentPromptBound, AgentPromptBoundStatus, DirectoryAuthorization, PreviewPromptSource,
};

fn decode_hex(hex: &str) -> Vec<u8> {
    let (pairs, remainder) = hex.as_bytes().as_chunks::<2>();
    assert!(remainder.is_empty());
    pairs
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn reviewed_input_and_status_match_the_signing_vectors() {
    let fixtures: serde_json::Value = serde_json::from_str(include_str!(
        "../../../schema/fixtures/signing/agent-prompt-bound-v1.json"
    ))
    .unwrap();
    for case in fixtures["cases"].as_array().unwrap() {
        let field = |name: &str| case[name].as_str().unwrap();
        let auth = DirectoryAuthorization {
            nonce: field("nonce").into(),
            expires_at_ms: case["expires_at_ms"].as_u64().unwrap(),
            ..Default::default()
        };
        let run = decode_hex(field("run_hex"));
        let input = decode_hex(field("input_hex"));
        let agent = field("agent").to_owned();
        let bytes = if field("name") == "status" {
            status_bytes(
                field("node"),
                &AgentPromptBoundStatus {
                    agent_id: agent,
                    expected_run_id: run,
                    input_id: input,
                    authorization: Some(auth),
                },
            )
        } else {
            let source = case["source"]
                .as_object()
                .map(|source| PreviewPromptSource {
                    node_id: source["node_id"].as_str().unwrap().into(),
                    forward_id: source["forward_id"].as_str().unwrap().into(),
                });
            let digest = decode_hex(field("digest_hex")).try_into().unwrap();
            submit_bytes(
                field("node"),
                &AgentPromptBound {
                    agent_id: agent,
                    expected_run_id: run,
                    input_id: input,
                    text: field("text").into(),
                    authorization: Some(auth),
                    source,
                },
                &digest,
            )
        };
        assert_eq!(
            bytes.unwrap(),
            decode_hex(field("signed_hex")),
            "{}",
            field("name")
        );
    }
}
