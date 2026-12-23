//! ADR-0143: have the bound machine read and prepare an owner's exact draft.

use super::*;
use crate::{
    dispatch::Admit,
    users::{Access, Role},
};

fn record_routed(
    hub: &Hub,
    who: &Access,
    action: &str,
    node: &str,
) -> (Option<i64>, Option<crate::audit::MissingRow>) {
    let at_ms = now_ms();
    match crate::audit::Audit::new(hub.store()).record_in(
        &who.session,
        at_ms,
        &who.user,
        action,
        node,
        "sent",
    ) {
        Ok(id) => (Some(id), None),
        Err(_) => {
            hub.note_delayed_audit(action);
            (
                None,
                Some(crate::audit::MissingRow::basic(
                    at_ms,
                    &who.user,
                    &who.session,
                    action,
                    node,
                )),
            )
        }
    }
}

pub(super) fn command(
    hub: &Hub,
    who: &Access,
    envelope: &v1::CommandRequest,
    request: &v1::ProjectGitHubActionPrepare,
    inflight_count: usize,
) -> Result<commands::Inflight, Error> {
    let action = "github.action_prepare";
    let mut audit = true;
    let result = if !envelope.target_node.is_empty() {
        Err(invalid("target_node"))
    } else if !owner(who) {
        Err(forbidden())
    } else if inflight_count >= MAX_INFLIGHT {
        Err(Error::new(ErrorCode::RateLimited).with("limit", MAX_INFLIGHT as i64))
    } else {
        match hub.github_tasks.admit(&who.user, std::time::Instant::now()) {
            Admit::Yes => prepare(hub, request, &envelope.request_id),
            admit => {
                audit = matches!(admit, Admit::First);
                Err(Error::new(ErrorCode::RateLimited).with("limit", 10_i64))
            }
        }
    };
    match result {
        Ok(mut pending) => {
            (pending.audit, pending.audit_missing) = record_routed(hub, who, action, &pending.node);
            Ok(pending)
        }
        Err(error) => {
            if audit {
                settings::audit(hub, who, action, "", error.code.as_str());
            }
            Err(error)
        }
    }
}

pub(super) enum Pending {
    Preview {
        scope: v1::ProjectGitHubDrafts,
        draft_id: String,
        input: v1::GitHubActionDraftInput,
    },
    Delivery {
        scope: v1::ProjectGitHubDrafts,
        action_id: Vec<u8>,
    },
    Status {
        scope: v1::ProjectGitHubDrafts,
    },
}

impl Pending {
    pub(super) fn verify(
        &self,
        hub: &Hub,
        who: Option<&Access>,
        reply: &v1::CommandResponse,
    ) -> Result<(), Error> {
        if !who.is_some_and(owner) {
            return Err(forbidden());
        }
        let (scope, draft_id, input) = match self {
            Self::Preview {
                scope,
                draft_id,
                input,
            } => (scope, draft_id, input),
            Self::Delivery { scope, action_id } => {
                hub.github_drafts(scope)?;
                return match &reply.result {
                    Some(command_response::Result::Err(_)) => Ok(()),
                    Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::GithubActionDelivery(delivery)),
                    })) if &delivery.action_id == action_id => Ok(()),
                    _ => Err(invalid("delivery")),
                };
            }
            Self::Status { scope } => {
                hub.github_drafts(scope)?;
                return match &reply.result {
                    Some(command_response::Result::Err(_)) => Ok(()),
                    Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::GithubActionStatuses(_)),
                    })) => Ok(()),
                    _ => Err(invalid("delivery")),
                };
            }
        };
        let prepared = match &reply.result {
            Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::GithubPreparedAction(prepared)),
            })) => prepared,
            Some(command_response::Result::Err(_)) => return Ok(()),
            _ => return Err(invalid("result")),
        };
        // ADR-0146: the only difference from the saved draft is the receipt marker of this action's own id, and only from a machine
        // that agreed on receipts (`agora_protocol::github_action::saved_draft`).
        let receipt = prepared.receipt_suffix.is_empty()
            || hub.router().has_capability(
                &scope.binding_node_id,
                agora_protocol::handshake::GITHUB_ACTION_RECEIPTS_V1,
            );
        // The owner may have discarded the draft or removed its binding while GitHub was answering.
        if draft(hub, scope, draft_id)? != *input
            || !receipt
            || agora_protocol::github_action::saved_draft(prepared).as_ref() != Ok(input)
            || !prepared_matches_scope(prepared, scope, draft_id)
            || prepared.action_id.len() != 16
            || prepared.binding_revision.len() != 32
            || prepared.app_id == 0
            || prepared.expires_at_ms == 0
            || prepared.provider_revision.is_empty()
            || prepared.provider_revision.len() > 96
            || prepared.provider_revision.chars().any(char::is_control)
            || !crate::github::valid_repository(&prepared.repository)
        {
            return Err(invalid("prepared_action"));
        }
        Ok(())
    }
}

fn prepare(
    hub: &Hub,
    request: &v1::ProjectGitHubActionPrepare,
    id: &str,
) -> Result<commands::Inflight, Error> {
    if request.draft_id.is_empty() || request.draft_id.len() > 64 {
        return Err(invalid("draft_id"));
    }
    let scope = v1::ProjectGitHubDrafts {
        project_id: agora_core::fold_project_id(&request.project_id).into_owned(),
        repository_id: request.repository_id,
        binding_node_id: request.binding_node_id.clone(),
        change: None,
    };
    let input = draft(hub, &scope, &request.draft_id)?;
    let command = v1::CommandRequest {
        command: Some(command_request::Command::GithubActionPrepare(
            v1::GitHubActionPrepare {
                project_id: scope.project_id.clone(),
                repository_id: scope.repository_id,
                draft_id: request.draft_id.clone(),
                input: Some(input.clone()),
            },
        )),
        ..Default::default()
    };
    let reply = hub.router().send(&scope.binding_node_id, command)?;
    Ok(commands::Inflight {
        client_request_id: id.into(),
        node: scope.binding_node_id.clone(),
        relay: None,
        reply,
        answered: None,
        deadline: tokio::time::Instant::now() + COMMAND_DEADLINE,
        audit: None,
        fresh_command: true,
        approval_decision: None,
        confined: None,
        dispatch_ref: None,
        starter: None,
        clone_session: None,
        quota_word: None,
        rollup: None,
        grant_check: None,
        audit_missing: None,
        github_prepare: Some(Box::new(Pending::Preview {
            scope,
            draft_id: request.draft_id.clone(),
            input,
        })),
    })
}

fn draft(
    hub: &Hub,
    scope: &v1::ProjectGitHubDrafts,
    id: &str,
) -> Result<v1::GitHubActionDraftInput, Error> {
    hub.github_drafts(scope)?
        .drafts
        .into_iter()
        .find(|draft| draft.draft_id == id)
        .and_then(|draft| draft.input)
        .ok_or_else(|| invalid("draft_id"))
}

fn owner(who: &Access) -> bool {
    who.role == Role::Owner && who.projects.is_none()
}

fn forbidden() -> Error {
    Error::new(ErrorCode::AuthForbidden).with("action", "github.action_prepare")
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

pub(super) fn execute(
    hub: &Hub,
    who: &Access,
    envelope: &v1::CommandRequest,
    request: &v1::GitHubActionExecute,
    inflight_count: usize,
) -> Result<commands::Inflight, Error> {
    let action = "github.action_execute";
    let result = (|| {
        if !owner(who) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", action));
        }
        if !envelope.target_node.is_empty() || request.project_id.len() > 512 {
            return Err(invalid("binding"));
        }
        if inflight_count >= MAX_INFLIGHT
            || hub.github_tasks.admit(&who.user, std::time::Instant::now()) != Admit::Yes
        {
            return Err(Error::new(ErrorCode::RateLimited).with("limit", 10_i64));
        }
        let decision = request
            .decision
            .as_ref()
            .filter(|d| d.action_id.len() == 16 && d.nonce.len() == 16 && d.signature.len() == 64)
            .ok_or_else(|| invalid("decision"))?;
        let scope = v1::ProjectGitHubDrafts {
            project_id: agora_core::fold_project_id(&request.project_id).into_owned(),
            binding_node_id: request.binding_node_id.clone(),
            repository_id: request.repository_id,
            change: None,
        };
        hub.github_drafts(&scope)?;
        let command = v1::CommandRequest {
            command: Some(command_request::Command::GithubActionExecute(
                v1::GitHubActionExecute {
                    project_id: scope.project_id.clone(),
                    binding_node_id: String::new(),
                    repository_id: scope.repository_id,
                    decision: Some(decision.clone()),
                },
            )),
            ..Default::default()
        };
        let reply = hub.router().send(&scope.binding_node_id, command)?;
        let (audit, audit_missing) = record_routed(hub, who, action, &scope.binding_node_id);
        Ok(commands::Inflight {
            client_request_id: envelope.request_id.clone(),
            node: scope.binding_node_id.clone(),
            relay: None,
            reply,
            answered: None,
            deadline: tokio::time::Instant::now() + Duration::from_secs(38),
            audit,
            fresh_command: true,
            approval_decision: None,
            confined: None,
            dispatch_ref: None,
            starter: None,
            clone_session: None,
            quota_word: None,
            rollup: None,
            grant_check: None,
            audit_missing,
            github_prepare: Some(Box::new(Pending::Delivery {
                scope,
                action_id: decision.action_id.clone(),
            })),
        })
    })();
    if let Err(error) = &result {
        settings::audit(hub, who, action, "", error.code.as_str());
    }
    result
}

pub(super) fn statuses(
    hub: &Hub,
    who: &Access,
    envelope: &v1::CommandRequest,
    request: &v1::GitHubActionStatuses,
    inflight_count: usize,
) -> Result<commands::Inflight, Error> {
    if !owner(who) {
        return Err(forbidden());
    }
    if !envelope.target_node.is_empty() || request.project_id.len() > 512 {
        return Err(invalid("binding"));
    }
    if inflight_count >= MAX_INFLIGHT {
        return Err(Error::new(ErrorCode::RateLimited).with("limit", MAX_INFLIGHT as i64));
    }
    let checking = !request.check_action_id.is_empty();
    if checking {
        if request.check_action_id.len() != 16 {
            return Err(invalid("action_id"));
        }
        if hub.github_tasks.admit(&who.user, std::time::Instant::now()) != Admit::Yes {
            return Err(Error::new(ErrorCode::RateLimited).with("limit", 10_i64));
        }
    }
    let scope = v1::ProjectGitHubDrafts {
        project_id: agora_core::fold_project_id(&request.project_id).into_owned(),
        binding_node_id: request.binding_node_id.clone(),
        repository_id: request.repository_id,
        change: None,
    };
    hub.github_drafts(&scope)?;
    let command = v1::CommandRequest {
        command: Some(command_request::Command::GithubActionStatuses(
            v1::GitHubActionStatuses {
                project_id: scope.project_id.clone(),
                binding_node_id: String::new(),
                repository_id: scope.repository_id,
                check_action_id: request.check_action_id.clone(),
            },
        )),
        ..Default::default()
    };
    let reply = hub.router().send(&scope.binding_node_id, command)?;
    let (audit, audit_missing) = if checking {
        record_routed(hub, who, "github.action_check", &scope.binding_node_id)
    } else {
        (None, None)
    };
    Ok(commands::Inflight {
        client_request_id: envelope.request_id.clone(),
        node: scope.binding_node_id.clone(),
        relay: None,
        reply,
        answered: None,
        deadline: tokio::time::Instant::now() + COMMAND_DEADLINE,
        audit,
        fresh_command: true,
        approval_decision: None,
        confined: None,
        dispatch_ref: None,
        starter: None,
        clone_session: None,
        quota_word: None,
        rollup: None,
        grant_check: None,
        audit_missing,
        github_prepare: Some(Box::new(Pending::Status { scope })),
    })
}

fn prepared_matches_scope(
    prepared: &v1::GitHubPreparedAction,
    scope: &v1::ProjectGitHubDrafts,
    draft_id: &str,
) -> bool {
    agora_core::same_project(&prepared.project_id, &scope.project_id)
        && prepared.node_id == scope.binding_node_id
        && prepared.repository_id == scope.repository_id
        && prepared.draft_id == draft_id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepared_matches_folded_scope() {
        let scope = v1::ProjectGitHubDrafts {
            project_id: "github.com/owner/repo#root".into(),
            repository_id: 14,
            binding_node_id: "node-1".into(),
            change: None,
        };
        let prepared = v1::GitHubPreparedAction {
            project_id: "github.com/Owner/Repo#root".into(),
            node_id: "node-1".into(),
            repository_id: 14,
            draft_id: "d-1".into(),
            ..Default::default()
        };
        assert!(prepared_matches_scope(&prepared, &scope, "d-1"));
        assert!(!prepared_matches_scope(&prepared, &scope, "d-2"));
        assert!(!prepared_matches_scope(
            &v1::GitHubPreparedAction {
                project_id: "github.com/Owner/Other#root".into(),
                ..prepared
            },
            &scope,
            "d-1"
        ));
    }
}
