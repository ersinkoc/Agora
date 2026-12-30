//! ADR-0143: the hub's owner-only draft queue. A draft grants no authority on a node.

use agora_protocol::v1::{
    project_git_hub_drafts::Change, GitHubActionDraft, GitHubActionDraftInput,
    GitHubActionOperation, GitHubItemKind, ProjectGitHubDraftQueue, ProjectGitHubDrafts,
    ProjectGitHubInvestigate,
};
use agora_protocol::{Error, ErrorCode};

use super::*;

const MAX_DRAFTS: usize = 24;

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

fn internal() -> Error {
    Error::new(ErrorCode::Internal).with("incident_id", "github.drafts")
}

pub(super) struct InvestigationReport {
    pub task_id: String,
    pub completion_args: String,
    operation: GitHubActionOperation,
    text: String,
}

impl InvestigationReport {
    pub(super) fn parse(arguments: &str) -> Result<Self, Error> {
        let mut completion = serde_json::from_str::<serde_json::Value>(arguments)
            .map_err(|_| invalid("arguments"))?;
        let args = completion
            .as_object_mut()
            .ok_or_else(|| invalid("arguments"))?;
        let operation = match args.remove("operation").as_ref().and_then(|op| op.as_str()) {
            Some("pull_approve") => GitHubActionOperation::PullApprove,
            Some("pull_request_changes") => GitHubActionOperation::PullRequestChanges,
            Some("pull_comment") => GitHubActionOperation::PullComment,
            Some("issue_comment") => GitHubActionOperation::IssueComment,
            Some("issue_close") => GitHubActionOperation::IssueClose,
            Some("issue_reopen") => GitHubActionOperation::IssueReopen,
            _ => return Err(invalid("operation")),
        };
        let text = match args.remove("text") {
            Some(serde_json::Value::String(text)) => text,
            None => String::new(),
            _ => return Err(invalid("text")),
        };
        let summary = args
            .get("summary")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| invalid("arguments"))?;
        if !args
            .keys()
            .all(|key| matches!(key.as_str(), "task_id" | "summary" | "refs"))
            || args.get("refs").is_some_and(|refs| {
                !refs
                    .as_array()
                    .is_some_and(|refs| refs.iter().all(serde_json::Value::is_string))
            })
        {
            return Err(invalid("arguments"));
        }
        for (field, value) in [("summary", summary), ("text", text.as_str())] {
            if let Some(position) = value.chars().position(agora_core::text::is_hidden) {
                return Err(
                    invalid(field).with("position", i64::try_from(position).unwrap_or(i64::MAX))
                );
            }
        }
        let task_id = args
            .get("task_id")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| invalid("task_id"))?
            .to_string();
        Ok(Self {
            task_id,
            completion_args: completion.to_string(),
            operation,
            text,
        })
    }
}

fn add_draft(
    queue: &mut ProjectGitHubDraftQueue,
    input: &GitHubActionDraftInput,
    investigation_task_id: &str,
) -> Result<bool, Error> {
    if queue.drafts.iter().any(|d| d.input.as_ref() == Some(input)) {
        return Ok(false);
    }
    if queue.drafts.len() >= MAX_DRAFTS {
        return Err(invalid("draft_limit"));
    }
    let mut id = [0; 16];
    getrandom::getrandom(&mut id).map_err(|_| internal())?;
    queue.drafts.push(GitHubActionDraft {
        draft_id: crate::sshsig::base64_encode(&id),
        input: Some(input.clone()),
        investigation_task_id: investigation_task_id.to_string(),
    });
    Ok(true)
}

impl Hub {
    /// The item `task` of `project` investigates, as kept when it was opened. ADR-0189: one opened before the project's repository
    /// moved is kept under a former id; it is given under the project's id (the first kept, its own id first).
    pub(super) fn github_investigation_source(
        &self,
        project: &str,
        task: &str,
    ) -> Result<Option<ProjectGitHubInvestigate>, crate::store::StoreError> {
        for id in std::iter::once(project.to_string()).chain(agora_core::former_ids(project)) {
            let Some(bytes) = self
                .store
                .setting(&format!("github.investigation.source.{id}/{task}"))?
            else {
                continue;
            };
            let source = ProjectGitHubInvestigate::decode(bytes.as_slice())
                .map_err(|e| crate::store::StoreError(e.to_string()))?;
            return Ok(
                (agora_core::fold_project_id(&source.project_id) == project).then(|| {
                    ProjectGitHubInvestigate {
                        project_id: project.to_string(),
                        ..source
                    }
                }),
            );
        }
        Ok(None)
    }

    /// ADR-0169 Amendment F: whether a draft made from the report of `task` waits for the owner. One that cannot be read counts as waiting:
    /// no flow takes that report back.
    pub(super) fn github_draft_waits(&self, project: &str, task: &str) -> bool {
        crate::store::project_setting_key(&*self.store, "github.drafts.", project)
            .and_then(|key| self.store.setting(&key))
            .map_or(true, |stored| {
                stored.is_some_and(|bytes| {
                    ProjectGitHubDraftQueue::decode(bytes.as_slice()).map_or(true, |queue| {
                        queue.drafts.iter().any(|d| d.investigation_task_id == task)
                    })
                })
            })
    }

    fn read_github_drafts(
        &self,
        key: &str,
        repository_id: u64,
        binding_node_id: &str,
    ) -> Result<ProjectGitHubDraftQueue, Error> {
        Ok(self
            .store
            .setting(key)
            .map_err(|_| internal())?
            .map(|bytes| ProjectGitHubDraftQueue::decode(bytes.as_slice()))
            .transpose()
            .map_err(|_| internal())?
            .filter(|q| q.repository_id == repository_id && q.binding_node_id == binding_node_id)
            .unwrap_or_else(|| ProjectGitHubDraftQueue {
                repository_id,
                binding_node_id: binding_node_id.to_string(),
                drafts: Vec::new(),
            }))
    }

    /// Build the queue update for the same transaction that stores the task's report.
    pub(super) fn github_investigation_draft(
        &self,
        view: &crate::projection::View,
        node: &str,
        project: &str,
        call: &agora_protocol::v1::BoardCall,
        report: &InvestigationReport,
    ) -> Result<Option<(String, Vec<u8>)>, Error> {
        let agent = crate::projection::qualified(node, &call.from_agent);
        let reporter = view
            .agents
            .get(&agent)
            .filter(|a| {
                a.running
                    && !a.forgotten
                    && !a.awaiting_restart_start
                    && a.node_id == node
                    && agora_core::fold_project_id(&a.project_id) == project
            })
            .filter(|a| {
                a.run_id
                    .is_some_and(|run| run.as_slice() == call.reporting_run_id)
            })
            .ok_or_else(|| invalid("reporting_run_id"))?;
        let task_id = &report.task_id;
        if !task_id.strip_prefix("t-").is_some_and(|n| {
            !n.is_empty() && n.len() <= 20 && n.bytes().all(|b| b.is_ascii_digit())
        }) {
            return Err(invalid("task_id"));
        }
        let task_key = format!("{project}/{task_id}");
        if !view.tasks.get(&task_key).is_some_and(|task| {
            !task.done && task.owner == agent && reporter.run_since <= task.board_position
        }) {
            return Err(invalid("task_id"));
        }
        let source = self
            .github_investigation_source(project, task_id)
            .map_err(|_| internal())?
            .ok_or_else(|| invalid("task_id"))?;
        let binding = view.github_project(project, |_| true);
        let summary = binding
            .summary
            .filter(|s| !s.repository.is_empty() && s.repository_id == source.repository_id)
            .filter(|_| source.project_id == project && source.repository_id != 0)
            .ok_or_else(|| invalid("binding"))?;
        let input = GitHubActionDraftInput {
            kind: source.kind,
            number: source.number,
            operation: report.operation.into(),
            text: report.text.clone(),
        };
        agora_protocol::github_action::validate_draft_input(&input)?;
        let key = format!("github.drafts.{project}");
        // ADR-0189: a queue kept before the project's repository moved is read under its new id; it is written under the new one.
        let read_key = crate::store::project_setting_key(&*self.store, "github.drafts.", project)
            .map_err(|_| internal())?;
        let mut queue =
            self.read_github_drafts(&read_key, summary.repository_id, &binding.node_id)?;
        Ok(add_draft(&mut queue, &input, task_id)?.then(|| (key, queue.encode_to_vec())))
    }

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
        // ADR-0189: a queue kept before the project's repository moved is read under its new id; it is written under the new one.
        let read_key = crate::store::project_setting_key(&*self.store, "github.drafts.", &project)
            .map_err(|_| internal())?;
        let mut queue =
            self.read_github_drafts(&read_key, summary.repository_id, &binding.node_id)?;
        match &request.change {
            None => return Ok(queue),
            Some(Change::Create(input)) => {
                agora_protocol::github_action::validate_draft_input(input)?;
                let items = match input.kind() {
                    GitHubItemKind::Issue => &summary.issues,
                    GitHubItemKind::PullRequest => &summary.pull_requests,
                    GitHubItemKind::Unspecified => return Err(invalid("kind")),
                };
                // Closed issues are outside the open-item feed. For a reopen draft, the bound
                // node resolves its number and verifies its identity and closed state at prepare.
                if input.operation() != agora_protocol::v1::GitHubActionOperation::IssueReopen
                    && !items.iter().any(|item| item.number == input.number)
                {
                    return Err(invalid("number"));
                }
                if !add_draft(&mut queue, input, "")? {
                    return Ok(queue);
                }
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
