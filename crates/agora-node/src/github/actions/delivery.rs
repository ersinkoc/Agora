//! ADR-0143: the node consumes each signed decision before trying a GitHub change.

use super::*;
use crate::approvals::NodeApprovals;
use agora_protocol::v1::{GitHubActionDelivery, GitHubActionExecute, GitHubDeliveryState};

const MAX_ATTEMPTS: usize = 1024;

#[derive(serde::Serialize, Deserialize)]
struct Attempt {
    action: Vec<u8>,
    project: String,
    repository: u64,
    draft: String,
    kind: i32,
    number: u32,
    operation: i32,
    device: String,
    nonce: Vec<u8>,
    provider_id: Option<String>,
}

impl Attempt {
    fn receipt(&self) -> GitHubActionDelivery {
        GitHubActionDelivery {
            action_id: self.action.clone(),
            state: if self.provider_id.is_some() {
                GitHubDeliveryState::Completed
            } else {
                GitHubDeliveryState::Unknown
            }
            .into(),
            provider_id: self.provider_id.clone().unwrap_or_default(),
        }
    }
}

impl Preparer {
    pub(crate) fn execute(
        &self,
        node: &str,
        request: &GitHubActionExecute,
        approvals: &NodeApprovals,
    ) -> Result<GitHubActionDelivery, Error> {
        let api = self.api.get_or_init(|| Http::new(Arc::clone(&self.stop)));
        self.execute_with(node, request, approvals, api, |binding, permission| {
            app_jwt(&self.data, binding.app_id).and_then(|jwt| {
                install_scoped(api, binding, &jwt, json!({ (permission): "write" }))
            })
        })
    }

    fn execute_with(
        &self,
        node: &str,
        request: &GitHubActionExecute,
        approvals: &NodeApprovals,
        api: &impl GetGitHub,
        installation: impl FnOnce(&Binding, &str) -> Result<Installation, PollError>,
    ) -> Result<GitHubActionDelivery, Error> {
        let _guard = self.next.try_lock().map_err(|_| rate_limited())?;
        let decision = request
            .decision
            .as_ref()
            .ok_or_else(|| invalid("decision"))?;
        if decision.action_id.len() != 16
            || decision.signature.len() != 64
            || !request.binding_node_id.is_empty()
        {
            return Err(invalid("decision"));
        }
        let now = crate::daemon::now_ms();
        let action = read_prepared(&self.data.join(PREPARED_FILE), now)?
            .into_iter()
            .find(|action| action.action_id == decision.action_id)
            .ok_or_else(expired)?;
        if action.project_id != request.project_id
            || action.node_id != node
            || action.repository_id != request.repository_id
        {
            return Err(invalid("prepared_action"));
        }
        let message = agora_protocol::github_action::signed_action_bytes(&action, decision)?;
        let authorized = || {
            let now = crate::daemon::now_ms();
            if decision.expires_at_ms <= now
                || decision.expires_at_ms > action.expires_at_ms
                || decision.expires_at_ms > now.saturating_add(KEEP_MS)
            {
                return Err(expired());
            }
            if !approvals.verify_project_device(
                &decision.device_id,
                &action.project_id,
                &message,
                &decision.signature,
            ) {
                return Err(Error::new(ErrorCode::ApprovalSignatureInvalid)
                    .with("approval_id", "github.action"));
            }
            Ok(())
        };
        authorized()?;
        let binding = find_binding(&self.data, &action.project_id, action.repository_id)?;
        if !action.can_execute
            || !binding.allow_actions
            || binding_revision(&binding) != action.binding_revision
        {
            return Err(Error::new(ErrorCode::NodePolicyDenied)
                .with("node_id", node)
                .with("rule", "github.allow_actions"));
        }
        let input = action.input.as_ref().ok_or_else(|| invalid("input"))?;
        let journal = self.data.join("github-action-attempts.json");
        let attempts = read_attempts(&journal)?;
        if let Some(already) = attempts
            .iter()
            .find(|attempt| attempt.action == decision.action_id)
        {
            return Ok(already.receipt());
        }
        if let Some(already) = attempts.iter().find(|attempt| {
            attempt.project == action.project_id
                && attempt.repository == action.repository_id
                && attempt.draft == action.draft_id
        }) {
            let mut receipt = already.receipt();
            receipt.action_id.clone_from(&decision.action_id);
            return Ok(receipt);
        }
        if attempts.iter().any(|attempt| {
            attempt.provider_id.is_none()
                && attempt.project == action.project_id
                && attempt.repository == action.repository_id
                && attempt.kind == input.kind
                && attempt.number == input.number
        }) {
            return Err(invalid("unknown_previous_attempt"));
        }
        if attempts
            .iter()
            .any(|attempt| attempt.device == decision.device_id && attempt.nonce == decision.nonce)
        {
            return Err(invalid("nonce"));
        }
        if attempts.len() >= MAX_ATTEMPTS {
            return Err(Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", "github.action_attempts")
                .with("limit", MAX_ATTEMPTS as i64));
        }
        let permission = match input.kind() {
            agora_protocol::v1::GitHubItemKind::PullRequest => "pull_requests",
            agora_protocol::v1::GitHubItemKind::Issue => "issues",
            _ => return Err(invalid("kind")),
        };
        let auth = installation(&binding, permission).map_err(provider_error)?;
        let (repository, revision, item) =
            item_revision(api, &auth, input).map_err(provider_error)?;
        if repository != action.repository
            || revision != action.provider_revision
            || current_revision(&self.data, &action.project_id, action.repository_id)?
                != action.binding_revision
        {
            return Err(invalid("provider_revision"));
        }
        authorized()?;
        let attempt = Attempt {
            action: decision.action_id.clone(),
            project: action.project_id.clone(),
            repository: action.repository_id,
            draft: action.draft_id.clone(),
            kind: input.kind,
            number: input.number,
            operation: input.operation,
            device: decision.device_id.clone(),
            nonce: decision.nonce.clone(),
            provider_id: None,
        };
        send_once(
            attempts,
            attempt,
            |attempts| write_attempts(&journal, attempts),
            || {
                mutate(
                    api,
                    &auth.token,
                    input,
                    &item,
                    &revision,
                    &decision.action_id,
                )
            },
        )
    }

    pub(crate) fn statuses(
        &self,
        request: &agora_protocol::v1::GitHubActionStatuses,
    ) -> Result<agora_protocol::v1::GitHubActionStatusList, Error> {
        if !request.binding_node_id.is_empty() || request.project_id.len() > 512 {
            return Err(invalid("binding"));
        }
        find_binding(&self.data, &request.project_id, request.repository_id)?;
        let attempts = read_attempts(&self.data.join("github-action-attempts.json"))?;
        Ok(agora_protocol::v1::GitHubActionStatusList {
            deliveries: attempts
                .into_iter()
                .filter(|attempt| {
                    attempt.project == request.project_id
                        && attempt.repository == request.repository_id
                })
                .map(|attempt| {
                    let delivery = Some(attempt.receipt());
                    agora_protocol::v1::GitHubDraftDelivery {
                        draft_id: attempt.draft,
                        delivery,
                        number: attempt.number,
                        operation: attempt.operation,
                    }
                })
                .collect(),
        })
    }
}

fn send_once(
    mut attempts: Vec<Attempt>,
    attempt: Attempt,
    persist: impl Fn(&[Attempt]) -> Result<(), Error>,
    send: impl FnOnce() -> Option<String>,
) -> Result<GitHubActionDelivery, Error> {
    let index = attempts.len();
    attempts.push(attempt);
    persist(&attempts)?;
    if let Some(id) = send() {
        attempts[index].provider_id = Some(id);
        if persist(&attempts).is_err() {
            attempts[index].provider_id = None;
        }
    }
    Ok(attempts[index].receipt())
}

fn mutate(
    api: &impl GetGitHub,
    token: &str,
    action: &GitHubActionDraftInput,
    item: &str,
    revision: &str,
    action_id: &[u8],
) -> Option<String> {
    use GitHubActionOperation as Op;
    let (key, query, mut input) = match action.operation() {
        Op::PullApprove | Op::PullRequestChanges | Op::PullComment => {
            let event = match action.operation() {
                Op::PullApprove => "APPROVE",
                Op::PullRequestChanges => "REQUEST_CHANGES",
                _ => "COMMENT",
            };
            ("addPullRequestReview",
             "mutation Change($input:AddPullRequestReviewInput!){addPullRequestReview(input:$input){clientMutationId pullRequestReview{id}}}",
             json!({"pullRequestId":item,"commitOID":revision,"event":event,"body":action.text}))
        }
        Op::IssueComment => ("addComment",
            "mutation Change($input:AddCommentInput!){addComment(input:$input){clientMutationId commentEdge{node{id}}}}",
            json!({"subjectId":item,"body":action.text})),
        Op::IssueClose => ("closeIssue",
            "mutation Change($input:CloseIssueInput!){closeIssue(input:$input){clientMutationId issue{id state}}}",
            json!({"issueId":item})),
        Op::IssueReopen => ("reopenIssue",
            "mutation Change($input:ReopenIssueInput!){reopenIssue(input:$input){clientMutationId issue{id state}}}",
            json!({"issueId":item})),
        _ => return None,
    };
    let correlation = URL_SAFE_NO_PAD.encode(action_id);
    input["clientMutationId"] = json!(correlation);
    let response = api
        .request(
            "/graphql",
            token,
            Some(json!({"query":query,"variables":{"input":input}})),
        )
        .ok()?
        .into_json()
        .ok()?;
    if response["errors"]
        .as_array()
        .is_some_and(|errors| !errors.is_empty())
    {
        return None;
    }
    let result = &response["data"][key];
    if result["clientMutationId"].as_str()? != correlation {
        return None;
    }
    let id = match action.operation() {
        Op::IssueComment => result["commentEdge"]["node"]["id"].as_str()?,
        Op::IssueClose if result["issue"]["state"] == "CLOSED" => {
            result["issue"]["id"].as_str().filter(|id| *id == item)?
        }
        Op::IssueReopen if result["issue"]["state"] == "OPEN" => {
            result["issue"]["id"].as_str().filter(|id| *id == item)?
        }
        Op::IssueClose | Op::IssueReopen => return None,
        _ => result["pullRequestReview"]["id"].as_str()?,
    };
    (!id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_graphic()))
        .then(|| id.to_owned())
}

fn read_attempts(path: &Path) -> Result<Vec<Attempt>, Error> {
    let error = || internal("github.action_attempts");
    match agora_platform::read_small_regular_file_no_follow(path, MAX_FILE) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| error()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(error()),
    }
}

fn write_attempts(path: &Path, attempts: &[Attempt]) -> Result<(), Error> {
    let error = || internal("github.action_attempts");
    let bytes = serde_json::to_vec(attempts).map_err(|_| error())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(error());
    }
    agora_platform::write_private_durable(path, &bytes).map_err(|_| error())
}

fn provider_error(error: PollError) -> Error {
    match error {
        PollError::RateLimited(_) => rate_limited(),
        _ => internal("github.action_provider"),
    }
}

fn expired() -> Error {
    Error::new(ErrorCode::ApprovalExpired).with("approval_id", "github.action")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::{GitHubActionDecision, GitHubItemKind};
    use ring::signature::KeyPair;
    use std::cell::Cell;

    #[test]
    fn a_failed_intent_publication_never_calls_the_provider() {
        let attempt = serde_json::from_value(json!({
            "action": [1], "project": "p", "repository": 14, "draft": "d", "kind": 2,
            "number": 9, "operation": 5, "device": "device", "nonce": [2], "provider_id": null
        }))
        .unwrap();
        let called = Cell::new(false);
        let result = send_once(
            Vec::new(),
            attempt,
            |_| Err(internal("github.action_attempts")),
            || {
                called.set(true);
                None
            },
        );
        assert_eq!(result.unwrap_err().code, ErrorCode::Internal);
        assert!(!called.get());
    }

    struct DeviceKey(Vec<u8>);

    impl crate::approvals::Verifier for DeviceKey {
        fn verify(&self, device: &str, bytes: &[u8], sig: &[u8]) -> bool {
            device == "allowed"
                && signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, &self.0)
                    .verify(bytes, sig)
                    .is_ok()
        }
    }

    struct Fake<'a> {
        journal: &'a Path,
        reads: Cell<usize>,
        writes: Cell<usize>,
        revision: &'a str,
    }

    impl GetGitHub for Fake<'_> {
        fn request(
            &self,
            path: &str,
            credential: &str,
            payload: Option<Value>,
        ) -> Result<Response, PollError> {
            assert_eq!(path, "/graphql");
            assert_eq!(credential, "fake-write-token");
            let payload = payload.unwrap();
            let query = payload["query"].as_str().unwrap();
            if query.starts_with("query ") {
                self.reads.set(self.reads.get() + 1);
                return Ok(Response {
                    status: 200,
                    retry_after: None,
                    value: json!({"data":{"node":{
                        "id":"bound-repo","nameWithOwner":"owner/repo","issueOrPullRequest":{
                            "id":"item","__typename":"PullRequest","number":9,"state":"OPEN","headRefOid":self.revision
                        }
                    }}}),
                });
            }
            assert!(query.contains("addPullRequestReview"));
            assert_eq!(payload["variables"]["input"]["commitOID"], self.revision);
            assert_eq!(
                payload["variables"]["input"]["body"],
                "text\n with whitespace "
            );
            assert_eq!(payload["variables"]["input"]["event"], "APPROVE");
            let recorded = read_attempts(self.journal).unwrap();
            assert_eq!(recorded.len(), 1);
            assert!(recorded[0].provider_id.is_none());
            self.writes.set(self.writes.get() + 1);
            Err(PollError::Unavailable)
        }
    }

    #[test]
    fn issue_transition_confirmation_must_match_the_item_and_requested_state() {
        struct Reply(&'static str, &'static str);
        impl GetGitHub for Reply {
            fn request(
                &self,
                _: &str,
                _: &str,
                payload: Option<Value>,
            ) -> Result<Response, PollError> {
                let payload = payload.unwrap();
                assert!(payload["query"].as_str().unwrap().contains("closeIssue"));
                let input = &payload["variables"]["input"];
                assert_eq!(input["issueId"], "issue-9");
                Ok(Response {
                    status: 200,
                    retry_after: None,
                    value: json!({"data":{"closeIssue":{
                        "clientMutationId": input["clientMutationId"], "issue": {"id": self.0, "state": self.1}
                    }}}),
                })
            }
        }
        let close = GitHubActionDraftInput {
            kind: GitHubItemKind::Issue.into(),
            operation: GitHubActionOperation::IssueClose.into(),
            number: 9,
            text: String::new(),
        };
        let send = |reply| {
            mutate(
                &reply,
                "fake-token",
                &close,
                "issue-9",
                "OPEN@2026-12-01T00:00:00Z",
                &[1; 16],
            )
        };
        assert_eq!(send(Reply("issue-9", "CLOSED")).as_deref(), Some("issue-9"));
        assert_eq!(send(Reply("other-issue", "CLOSED")), None);
        assert_eq!(send(Reply("issue-9", "OPEN")), None);
    }

    #[test]
    fn signed_delivery_rechecks_authority_and_revision_and_never_resends_after_restart() {
        let data = std::env::temp_dir().join(format!(
            "agora-github-delivery-{}-{}",
            std::process::id(),
            crate::daemon::now_ms()
        ));
        std::fs::create_dir(&data).unwrap();
        let configuration = |allowed| {
            std::fs::write(data.join("github.toml"), format!(
                "[[bindings]]\nproject_id = 'project'\nrepository_id = 14\napp_id = 6\ninstallation_id = 17\nallow_actions = {allowed}\n"
            )).unwrap();
        };
        configuration(true);
        let prepare = || Preparer::new(data.clone(), Arc::new(AtomicBool::new(false)));
        let node = prepare();
        let rng = SystemRandom::new();
        let pkcs8 = signature::EcdsaKeyPair::generate_pkcs8(
            &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
            &rng,
        )
        .unwrap();
        let signer = signature::EcdsaKeyPair::from_pkcs8(
            &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
            pkcs8.as_ref(),
            &rng,
        )
        .unwrap();
        let approvals = NodeApprovals::new(
            "node",
            Box::new(DeviceKey(signer.public_key().as_ref().to_vec())),
        );
        let sha = "0123456789abcdef0123456789abcdef01234567";
        let action = store_prepared(
            &data,
            GitHubPreparedAction {
                project_id: "project".into(),
                repository_id: 14,
                node_id: "node".into(),
                draft_id: "draft".into(),
                binding_revision: current_revision(&data, "project", 14).unwrap(),
                repository: "owner/repo".into(),
                app_id: 6,
                provider_revision: sha.into(),
                can_execute: true,
                input: Some(GitHubActionDraftInput {
                    kind: GitHubItemKind::PullRequest.into(),
                    number: 9,
                    operation: GitHubActionOperation::PullApprove.into(),
                    text: "text\n with whitespace ".into(),
                }),
                ..Default::default()
            },
            crate::daemon::now_ms(),
        )
        .unwrap();
        let sign = |prepared: &GitHubPreparedAction, device: &str| {
            let mut decision = GitHubActionDecision {
                action_id: action.action_id.clone(),
                device_id: device.into(),
                nonce: vec![3; 16],
                expires_at_ms: action.expires_at_ms,
                signature: Vec::new(),
            };
            decision.signature = signer
                .sign(
                    &rng,
                    &agora_protocol::github_action::signed_action_bytes(prepared, &decision)
                        .unwrap(),
                )
                .unwrap()
                .as_ref()
                .to_vec();
            GitHubActionExecute {
                project_id: "project".into(),
                repository_id: 14,
                decision: Some(decision),
                ..Default::default()
            }
        };
        let journal = data.join("github-action-attempts.json");
        let api = Fake {
            journal: &journal,
            reads: Cell::new(0),
            writes: Cell::new(0),
            revision: sha,
        };
        let issue_token = |binding: &Binding, permission: &str| {
            assert_eq!(binding.repository_id, 14);
            assert_eq!(permission, "pull_requests");
            Ok(Installation {
                token: "fake-write-token".into(),
                node_id: "bound-repo".into(),
                refresh_at: Instant::now(),
            })
        };
        let no_token = |_: &Binding, _: &str| panic!("must not mint a write token");
        let mut modified = action.clone();
        modified.input.as_mut().unwrap().text.push('!');
        for request in [sign(&modified, "allowed"), sign(&action, "other")] {
            assert_eq!(
                node.execute_with("node", &request, &approvals, &api, no_token)
                    .unwrap_err()
                    .code,
                ErrorCode::ApprovalSignatureInvalid
            );
        }
        let request = sign(&action, "allowed");
        assert!(node
            .execute_with("other", &request, &approvals, &api, no_token)
            .is_err());
        for altered in [
            GitHubActionExecute {
                project_id: "other".into(),
                ..request.clone()
            },
            GitHubActionExecute {
                repository_id: 15,
                ..request.clone()
            },
        ] {
            assert_eq!(
                node.execute_with("node", &altered, &approvals, &api, no_token)
                    .unwrap_err(),
                invalid("prepared_action")
            );
        }
        let mut expired = request.clone();
        expired.decision.as_mut().unwrap().expires_at_ms =
            crate::daemon::now_ms().saturating_sub(1);
        assert_eq!(
            node.execute_with("node", &expired, &approvals, &api, no_token)
                .unwrap_err()
                .code,
            ErrorCode::ApprovalExpired
        );
        approvals.set_limits(Arc::new(crate::limits::DeviceLimits::new(
            [("allowed".into(), ["other".into()].into())].into(),
        )));
        assert_eq!(
            node.execute_with("node", &request, &approvals, &api, no_token)
                .unwrap_err()
                .code,
            ErrorCode::ApprovalSignatureInvalid
        );
        approvals.set_limits(Arc::new(crate::limits::DeviceLimits::default()));
        configuration(false);
        assert_eq!(
            node.execute_with("node", &request, &approvals, &api, no_token)
                .unwrap_err()
                .code,
            ErrorCode::NodePolicyDenied
        );
        configuration(true);
        let changed = Fake {
            revision: "1111111111111111111111111111111111111111",
            ..api
        };
        assert_eq!(
            node.execute_with("node", &request, &approvals, &changed, issue_token)
                .unwrap_err(),
            invalid("provider_revision")
        );
        assert!(!journal.exists());
        let api = Fake {
            revision: sha,
            ..changed
        };
        let unknown = node
            .execute_with("node", &request, &approvals, &api, issue_token)
            .unwrap();
        assert_eq!(unknown.state(), GitHubDeliveryState::Unknown);
        assert_eq!(api.writes.get(), 1);
        assert_eq!(
            prepare()
                .execute_with("node", &request, &approvals, &api, no_token)
                .unwrap(),
            unknown
        );
        assert_eq!(api.writes.get(), 1);
        let status = prepare()
            .statuses(&agora_protocol::v1::GitHubActionStatuses {
                project_id: "project".into(),
                repository_id: 14,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(status.deliveries[0].delivery.as_ref(), Some(&unknown));
        std::fs::remove_dir_all(&data).unwrap();
    }
}
