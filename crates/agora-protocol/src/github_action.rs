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
