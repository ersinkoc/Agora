//! ADR-0143: the hub's owner-only draft queue. A draft grants no authority on a node.

use agora_protocol::v1::{
    project_git_hub_drafts::Change, GitHubActionDraft, GitHubActionDraftInput,
    GitHubActionOperation, GitHubItemKind, ProjectGitHubDraftQueue, ProjectGitHubDrafts,
};
use agora_protocol::{Error, ErrorCode};

use super::*;

const MAX_DRAFTS: usize = 24;
const MAX_DRAFT_TEXT_BYTES: usize = 8192;

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

fn internal() -> Error {
    Error::new(ErrorCode::Internal).with("incident_id", "github.drafts")
}

fn check_text(draft: &GitHubActionDraftInput) -> Result<(), Error> {
    use GitHubActionOperation as Op;
    use GitHubItemKind as Kind;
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

impl Hub {
    pub(crate) fn github_drafts(
        &self,
        request: &ProjectGitHubDrafts,
    ) -> Result<ProjectGitHubDraftQueue, Error> {
        if request.project_id.is_empty() || request.project_id.len() > 512 {
            return Err(invalid("project_id"));
        }
        let project = agora_core::fold_project_id(&request.project_id);
        // Use the same lock as changes to the binding view and serialize queue clients.
        let guard = self.lock();
        let binding = guard.view.github_project(&project, |_| true);
        let summary = binding
            .summary
            .filter(|s| !s.repository.is_empty() && s.repository_id == request.repository_id)
            .filter(|_| binding.node_id == request.binding_node_id)
            .ok_or_else(|| invalid("binding"))?;
        let key = format!("github.drafts.{project}");
        let mut queue = self
            .store
            .setting(&key)
            .map_err(|_| internal())?
            .map(|bytes| ProjectGitHubDraftQueue::decode(bytes.as_slice()))
            .transpose()
            .map_err(|_| internal())?
            .filter(|q| {
                q.repository_id == summary.repository_id && q.binding_node_id == binding.node_id
            })
            .unwrap_or_else(|| ProjectGitHubDraftQueue {
                repository_id: summary.repository_id,
                binding_node_id: binding.node_id,
                drafts: Vec::new(),
            });
        match &request.change {
            None => return Ok(queue),
            Some(Change::Create(input)) => {
                check_text(input)?;
                let items = match input.kind() {
                    GitHubItemKind::Issue => &summary.issues,
                    GitHubItemKind::PullRequest => &summary.pull_requests,
                    GitHubItemKind::Unspecified => return Err(invalid("kind")),
                };
                if !items.iter().any(|item| item.number == input.number) {
                    return Err(invalid("number"));
                }
                if queue.drafts.iter().any(|d| d.input.as_ref() == Some(input)) {
                    return Ok(queue);
                }
                if queue.drafts.len() >= MAX_DRAFTS {
                    return Err(invalid("draft_limit"));
                }
                let mut id = [0; 16];
                getrandom::getrandom(&mut id).map_err(|_| internal())?;
                queue.drafts.push(GitHubActionDraft {
                    draft_id: crate::sshsig::base64_encode(&id),
                    input: Some(input.clone()),
                });
            }
            Some(Change::Dismiss(id)) => {
                let count = queue.drafts.len();
                queue.drafts.retain(|d| d.draft_id != *id);
                if queue.drafts.len() == count {
                    return Ok(queue);
                }
            }
        }
        self.store
            .set_setting(&key, &queue.encode_to_vec())
            .map_err(|_| internal())?;
        Ok(queue)
    }
}
