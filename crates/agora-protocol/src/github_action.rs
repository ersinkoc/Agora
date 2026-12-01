//! Validation shared by GitHub project drafts and the node preparing them (ADR-0143).

use crate::v1::{GitHubActionDraftInput, GitHubActionOperation, GitHubItemKind};
use crate::{Error, ErrorCode};

const MAX_DRAFT_TEXT_BYTES: usize = 8192;

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

pub fn validate_draft_input(draft: &GitHubActionDraftInput) -> Result<(), Error> {
    use GitHubActionOperation as Op;
    use GitHubItemKind as Kind;
    if !(1..=i32::MAX as u32).contains(&draft.number) {
        return Err(invalid("number"));
    }
    let rule = match (draft.kind(), draft.operation()) {
        (Kind::PullRequest, Op::PullApprove) => None,
        (Kind::PullRequest, Op::PullRequestChanges | Op::PullComment)
        | (Kind::Issue, Op::IssueComment) => Some(true),
        (Kind::Issue, Op::IssueClose | Op::IssueReopen) => Some(false),
        _ => return Err(invalid("operation")),
    };
    if draft.text.len() > MAX_DRAFT_TEXT_BYTES
        || draft
            .text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
        || rule == Some(true) && draft.text.trim().is_empty()
        || rule == Some(false) && !draft.text.is_empty()
    {
        return Err(invalid("text"));
    }
    Ok(())
}

/// Exact ADR-0143 ES256 payload. The node builds it from its own prepared record.
pub fn signed_action_bytes(
    action: &crate::v1::GitHubPreparedAction,
    decision: &crate::v1::GitHubActionDecision,
) -> Result<Vec<u8>, Error> {
    let input = action.input.as_ref().ok_or_else(|| invalid("input"))?;
    validate_draft_input(input)?;
    if action.action_id.len() != 16
        || action.action_id != decision.action_id
        || decision.nonce.len() != 16
        || action.binding_revision.len() != 32
        || decision.device_id.is_empty()
        || decision.device_id.len() > 256
    {
        return Err(invalid("decision"));
    }
    let mut bytes = b"agora-github-action-v1\0".to_vec();
    let append = |out: &mut Vec<u8>, value: &[u8]| {
        let size = u32::try_from(value.len()).map_err(|_| invalid("decision"))?;
        out.extend_from_slice(&size.to_be_bytes());
        out.extend_from_slice(value);
        Ok::<(), Error>(())
    };
    for field in [
        action.node_id.as_bytes(),
        decision.device_id.as_bytes(),
        &action.action_id,
        &decision.nonce,
    ] {
        append(&mut bytes, field)?;
    }
    bytes.extend_from_slice(&decision.expires_at_ms.to_be_bytes());
    append(&mut bytes, action.project_id.as_bytes())?;
    append(&mut bytes, &action.binding_revision)?;
    bytes.extend_from_slice(&action.repository_id.to_be_bytes());
    bytes.push(input.kind as u8);
    bytes.extend_from_slice(&input.number.to_be_bytes());
    bytes.push(input.operation as u8);
    append(&mut bytes, action.provider_revision.as_bytes())?;
    append(&mut bytes, input.text.as_bytes())?;
    Ok(bytes)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::v1::{GitHubActionDecision, GitHubPreparedAction};

    #[test]
    fn browser_and_node_sign_the_same_github_action_bytes() {
        let v: serde_json::Value = serde_json::from_str(include_str!(
            "../../../schema/fixtures/signing/github-action-v1.json"
        ))
        .unwrap();
        let text = |key: &str| v[key].as_str().unwrap();
        let num = |key: &str| v[key].as_u64().unwrap();
        let hex = |key| {
            text(key)
                .as_bytes()
                .chunks_exact(2)
                .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
                .collect::<Vec<_>>()
        };
        let action = GitHubPreparedAction {
            node_id: text("node").into(),
            project_id: text("project").into(),
            repository_id: text("repository_id").parse().unwrap(),
            action_id: hex("action_id"),
            binding_revision: hex("binding_revision"),
            provider_revision: text("provider_revision").into(),
            input: Some(GitHubActionDraftInput {
                kind: num("kind") as i32,
                number: num("number") as u32,
                operation: num("operation") as i32,
                text: text("text").into(),
            }),
            ..Default::default()
        };
        let decision = GitHubActionDecision {
            action_id: action.action_id.clone(),
            device_id: text("device").into(),
            nonce: hex("nonce"),
            expires_at_ms: text("expires_at_ms").parse().unwrap(),
            ..Default::default()
        };
        assert_eq!(
            signed_action_bytes(&action, &decision).unwrap(),
            hex("payload_hex")
        );
    }
}
