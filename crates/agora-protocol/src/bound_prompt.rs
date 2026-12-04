//! ADR-0153: the signed bytes for a reviewed input and a receipt lookup.

use crate::v1::{AgentPromptBound, AgentPromptBoundStatus};

pub fn submit_bytes(node: &str, request: &AgentPromptBound, digest: &[u8; 32]) -> Option<Vec<u8>> {
    let authorization = request.authorization.as_ref()?;
    let (present, source_node, forward) =
        request.source.as_ref().map_or((b"0", "", ""), |source| {
            (b"1", source.node_id.as_str(), source.forward_id.as_str())
        });
    Some(encode(
        b"agent-prompt-bound-v1\0",
        &[
            node.as_bytes(),
            request.agent_id.as_bytes(),
            &request.expected_run_id,
            &request.input_id,
            digest,
            present,
            source_node.as_bytes(),
            forward.as_bytes(),
            authorization.nonce.as_bytes(),
            authorization.expires_at_ms.to_string().as_bytes(),
        ],
    ))
}

pub fn status_bytes(node: &str, request: &AgentPromptBoundStatus) -> Option<Vec<u8>> {
    let authorization = request.authorization.as_ref()?;
    Some(encode(
        b"agent-prompt-bound-status-v1\0",
        &[
            node.as_bytes(),
            request.agent_id.as_bytes(),
            &request.expected_run_id,
            &request.input_id,
            authorization.nonce.as_bytes(),
            authorization.expires_at_ms.to_string().as_bytes(),
        ],
    ))
}

fn encode(domain: &[u8], fields: &[&[u8]]) -> Vec<u8> {
    let mut bytes = domain.to_vec();
    for field in fields {
        bytes.extend_from_slice(field.len().to_string().as_bytes());
        bytes.push(b':');
        bytes.extend_from_slice(field);
    }
    bytes
}
