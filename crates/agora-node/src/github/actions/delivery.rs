//! ADR-0143: the node consumes each signed decision before trying a GitHub change.

use super::*;
use crate::approvals::NodeApprovals;
use agora_protocol::v1::{GitHubActionDelivery, GitHubActionExecute, GitHubDeliveryState};

const MAX_ATTEMPTS: usize = 1024;
/// How long a delivered attempt is kept once it can no longer be replayed (its prepared record lasts [`KEEP_MS`]): long enough that the
/// same draft is not sent twice while a person may still be looking at it, after which only a fresh plan and signature send it again.
const DELIVERED_KEPT_MS: u64 = 30 * 24 * 3_600_000;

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
    #[serde(default)]
    item_id: String,
    #[serde(default)]
    observed: bool,
    /// When the intent was written (0: an older journal's entry, which counts as old).
    #[serde(default)]
    at_ms: u64,
}

impl Attempt {
    fn issue_transition(&self) -> Option<&'static str> {
        use agora_protocol::v1::GitHubItemKind;
        if self.kind != i32::from(GitHubItemKind::Issue) || self.item_id.is_empty() {
            return None;
        }
        match GitHubActionOperation::try_from(self.operation) {
            Ok(GitHubActionOperation::IssueClose) => Some("CLOSED@"),
            Ok(GitHubActionOperation::IssueReopen) => Some("OPEN@"),
            _ => None,
        }
    }

    fn receipt(&self) -> GitHubActionDelivery {
        GitHubActionDelivery {
            action_id: self.action.clone(),
            state: if self.observed {
                GitHubDeliveryState::Observed
            } else if self.provider_id.is_some() {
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
        let guard = self.state.try_lock().map_err(|_| rate_limited())?;
        // N1: a provider that asked to slow down (prepare, an evidence check) is not asked again before its time.
        if guard.next.is_some_and(|until| until > Instant::now()) {
            return Err(rate_limited());
        }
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
        let mut attempts = read_attempts(&journal)?;
        prune(&mut attempts, now);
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
            item_id: item.clone(),
            observed: false,
            at_ms: now,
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
        self.statuses_with(request, |binding, attempt| {
            let api = self.api.get_or_init(|| Http::new(Arc::clone(&self.stop)));
            app_jwt(&self.data, binding.app_id)
                .and_then(|jwt| install(api, binding, &jwt))
                .and_then(|auth| observe_transition(api, &auth, attempt))
        })
    }

    fn statuses_with(
        &self,
        request: &agora_protocol::v1::GitHubActionStatuses,
        observe: impl FnOnce(&Binding, &Attempt) -> Result<bool, PollError>,
    ) -> Result<agora_protocol::v1::GitHubActionStatusList, Error> {
        if !request.binding_node_id.is_empty() || request.project_id.len() > 512 {
            return Err(invalid("binding"));
        }
        let binding = find_binding(&self.data, &request.project_id, request.repository_id)?;
        let path = self.data.join("github-action-attempts.json");
        let belongs =
            |a: &Attempt| a.project == request.project_id && a.repository == request.repository_id;
        let attempts = if request.check_action_id.is_empty() {
            read_attempts(&path)?
        } else {
            if request.check_action_id.len() != 16 {
                return Err(invalid("action_id"));
            }
            let mut gate = self.state.try_lock().map_err(|_| rate_limited())?;
            if gate.next.is_some_and(|until| until > Instant::now()) {
                return Err(rate_limited());
            }
            let mut attempts = read_attempts(&path)?;
            let attempt = attempts
                .iter_mut()
                .find(|a| belongs(a) && a.action == request.check_action_id)
                .ok_or_else(|| invalid("action_id"))?;
            if attempt.provider_id.is_none() && attempt.issue_transition().is_some() {
                let result = observe(&binding, attempt);
                gate.next = Some(
                    Instant::now()
                        + match &result {
                            Err(PollError::RateLimited(delay)) => {
                                (*delay).clamp(Duration::from_secs(3), Duration::from_secs(3600))
                            }
                            _ => Duration::from_secs(3),
                        },
                );
                if result.map_err(provider_error)? {
                    if current_revision(&self.data, &request.project_id, request.repository_id)?
                        != binding_revision(&binding)
                    {
                        return Err(invalid("binding"));
                    }
                    attempt.provider_id = Some(attempt.item_id.clone());
                    attempt.observed = true;
                    write_attempts(&path, &attempts)?;
                }
            }
            attempts
        };
        Ok(agora_protocol::v1::GitHubActionStatusList {
            deliveries: attempts
                .into_iter()
                .filter(belongs)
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

fn observe_transition(
    api: &impl GetGitHub,
    auth: &Installation,
    attempt: &Attempt,
) -> Result<bool, PollError> {
    let Some(expected) = attempt.issue_transition() else {
        return Ok(false);
    };
    let input = GitHubActionDraftInput {
        kind: attempt.kind,
        number: attempt.number,
        operation: GitHubActionOperation::IssueComment.into(),
        text: String::new(),
    };
    let (_, revision, id) = item_revision(api, auth, &input)?;
    Ok(id == attempt.item_id && revision.starts_with(expected))
}

/// F1 (agent-113's review): the journal never fills up for good. A delivered attempt (the provider confirmed it, or its result was
/// observed) older than [`DELIVERED_KEPT_MS`] goes; then, while the journal is still full, the oldest delivered ones. An attempt whose
/// outcome is unknown is never dropped here: it is what keeps the same item from being sent twice ([`forget_unknown`] is the owner's way
/// out).
fn prune(attempts: &mut Vec<Attempt>, now: u64) {
    attempts.retain(|a| a.provider_id.is_none() || now.saturating_sub(a.at_ms) < DELIVERED_KEPT_MS);
    while attempts.len() >= MAX_ATTEMPTS {
        let Some(oldest) = attempts
            .iter()
            .enumerate()
            .filter(|(_, a)| a.provider_id.is_some())
            .min_by_key(|(_, a)| a.at_ms)
            .map(|(i, _)| i)
        else {
            break;
        };
        attempts.remove(oldest);
    }
}

/// F2 (agent-113's review): `agora node github forget ACTION` on the bound machine, while its node is stopped: the owner checked GitHub by
/// hand and forgets one attempt whose outcome the node could not learn (`action` as 32 hex characters), so later actions on that item
/// are no longer refused as `unknown_previous_attempt`. A delivered attempt is never forgotten this way. `Ok(false)`: no such unknown
/// attempt.
pub(crate) fn forget_unknown(data: &Path, action: &[u8]) -> Result<bool, Error> {
    let path = data.join("github-action-attempts.json");
    let mut attempts = read_attempts(&path)?;
    let before = attempts.len();
    attempts.retain(|a| !(a.action == action && a.provider_id.is_none()));
    if attempts.len() == before {
        return Ok(false);
    }
    write_attempts(&path, &attempts)?;
    Ok(true)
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

    fn attempt(n: usize, delivered: bool, at_ms: u64) -> Attempt {
        Attempt {
            action: (n as u128).to_be_bytes().to_vec(),
            project: "p".into(),
            repository: 14,
            draft: format!("d{n}"),
            kind: 2,
            number: n as u32,
            operation: 5,
            device: "device".into(),
            nonce: vec![n as u8],
            provider_id: delivered.then(|| format!("id{n}")),
            item_id: String::new(),
            observed: false,
            at_ms,
        }
    }

    /// F1: a full journal makes room by dropping delivered attempts (old ones first, then the oldest), never one whose outcome is unknown.
    #[test]
    fn the_journal_makes_room_without_forgetting_an_unknown_outcome() {
        let now = DELIVERED_KEPT_MS * 2;
        // Delivered long ago (and an older journal's entry without a time): gone.
        let mut a = vec![
            attempt(0, true, 0),
            attempt(1, true, now - DELIVERED_KEPT_MS - 1),
            attempt(2, false, 0),
            attempt(3, true, now - 1),
        ];
        prune(&mut a, now);
        let left: Vec<u32> = a.iter().map(|x| x.number).collect();
        assert_eq!(left, vec![2, 3]);
        // Full of recent deliveries and a few unknowns: the oldest deliveries make room, every unknown stays.
        let mut full: Vec<Attempt> = (0..MAX_ATTEMPTS)
            .map(|n| attempt(n, n % 100 != 0, now - 1000 + n as u64))
            .collect();
        let unknown = full.iter().filter(|x| x.provider_id.is_none()).count();
        prune(&mut full, now);
        assert_eq!(full.len(), MAX_ATTEMPTS - 1);
        assert_eq!(
            full.iter().filter(|x| x.provider_id.is_none()).count(),
            unknown
        );
        assert!(
            !full.iter().any(|x| x.number == 1),
            "the oldest delivered one goes first"
        );
        // Only unknowns: nothing is dropped (the node then refuses new actions, as before).
        let mut stuck: Vec<Attempt> = (0..MAX_ATTEMPTS).map(|n| attempt(n, false, 0)).collect();
        prune(&mut stuck, now);
        assert_eq!(stuck.len(), MAX_ATTEMPTS);
    }

    /// F2: the owner forgets an attempt with an unknown outcome; a delivered one is never forgotten this way.
    #[test]
    fn only_an_unknown_attempt_is_forgotten() {
        let data = std::env::temp_dir().join(format!("gh-forget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        let path = data.join("github-action-attempts.json");
        write_attempts(&path, &[attempt(1, false, 5), attempt(2, true, 5)]).unwrap();
        assert!(!forget_unknown(&data, &attempt(2, true, 5).action).unwrap());
        assert!(!forget_unknown(&data, &attempt(9, false, 5).action).unwrap());
        assert!(forget_unknown(&data, &attempt(1, false, 5).action).unwrap());
        let left: Vec<u32> = read_attempts(&path)
            .unwrap()
            .iter()
            .map(|x| x.number)
            .collect();
        assert_eq!(left, vec![2]);
        let _ = std::fs::remove_dir_all(&data);
    }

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
        during_write: Option<&'a dyn Fn()>,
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
            if let Some(overlap) = self.during_write {
                overlap();
            }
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
    fn evidence_for_an_unknown_issue_must_match_the_original_item_and_state() {
        struct Evidence(&'static str, &'static str);
        impl GetGitHub for Evidence {
            fn request(
                &self,
                path: &str,
                _: &str,
                payload: Option<Value>,
            ) -> Result<Response, PollError> {
                assert_eq!(path, "/graphql");
                let payload = payload.unwrap();
                assert!(payload["query"].as_str().unwrap().starts_with("query "));
                assert_eq!(payload["variables"]["number"], 9);
                Ok(Response {
                    status: 200,
                    retry_after: None,
                    value: json!({"data":{"node":{
                        "id":"bound-repo","nameWithOwner":"owner/repo","issueOrPullRequest":{
                            "id": self.0, "__typename":"Issue", "number":9, "state":self.1, "updatedAt":"2026-12-01T00:01:00Z"
                        }
                    }}}),
                })
            }
        }
        let auth = Installation {
            token: "fake-read-token".into(),
            node_id: "bound-repo".into(),
            refresh_at: Instant::now(),
            expires_at_ms: None,
        };
        let mut attempt: Attempt = serde_json::from_value(json!({
            "action": vec![1;16], "project":"p", "repository":14, "draft":"d", "kind":2, "number":9,
            "operation":5, "device":"device", "nonce":[2], "provider_id":null, "item_id":"issue-9"
        }))
        .unwrap();
        assert!(observe_transition(&Evidence("issue-9", "CLOSED"), &auth, &attempt).unwrap());
        assert!(!observe_transition(&Evidence("issue-9", "OPEN"), &auth, &attempt).unwrap());
        assert!(!observe_transition(&Evidence("wrong-id", "CLOSED"), &auth, &attempt).unwrap());
        attempt.operation = GitHubActionOperation::IssueComment.into();
        assert!(!observe_transition(&Evidence("issue-9", "CLOSED"), &auth, &attempt).unwrap());
        assert_eq!(attempt.receipt().state(), GitHubDeliveryState::Unknown);
        attempt.operation = GitHubActionOperation::IssueClose.into();
        let data = std::env::temp_dir().join(format!(
            "agora-github-observe-{}-{}",
            std::process::id(),
            crate::daemon::now_ms()
        ));
        std::fs::create_dir(&data).unwrap();
        std::fs::write(data.join("github.toml"), "[[bindings]]\nproject_id = 'p'\nrepository_id = 14\napp_id = 6\ninstallation_id = 17\n").unwrap();
        write_attempts(&data.join("github-action-attempts.json"), &[attempt]).unwrap();
        let node = Preparer::new(data.clone(), Arc::new(AtomicBool::new(false)));
        let request = agora_protocol::v1::GitHubActionStatuses {
            project_id: "p".into(),
            repository_id: 14,
            check_action_id: vec![1; 16],
            ..Default::default()
        };
        let observed = node
            .statuses_with(&request, |binding, attempt| {
                assert_eq!(binding.repository_id, 14);
                observe_transition(&Evidence("issue-9", "CLOSED"), &auth, attempt)
            })
            .unwrap();
        assert_eq!(
            observed.deliveries[0].delivery.as_ref().unwrap().state(),
            GitHubDeliveryState::Observed
        );
        let read = agora_protocol::v1::GitHubActionStatuses {
            check_action_id: Vec::new(),
            ..request
        };
        let restarted = Preparer::new(data.clone(), Arc::new(AtomicBool::new(false)));
        assert_eq!(
            restarted
                .statuses_with(&read, |_, _| panic!("reading history uses no provider"))
                .unwrap(),
            observed
        );
        std::fs::remove_dir_all(&data).unwrap();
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
            during_write: None,
        };
        let issue_token = |binding: &Binding, permission: &str| {
            assert_eq!(binding.repository_id, 14);
            assert_eq!(permission, "pull_requests");
            Ok(Installation {
                token: "fake-write-token".into(),
                node_id: "bound-repo".into(),
                refresh_at: Instant::now(),
                expires_at_ms: None,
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
        let overlap = || {
            // A second client arrives while the first provider call still owns the delivery slot.
            let racing = Fake {
                journal: &journal,
                reads: Cell::new(0),
                writes: Cell::new(0),
                revision: sha,
                during_write: None,
            };
            assert_eq!(
                node.execute_with("node", &request, &approvals, &racing, no_token)
                    .unwrap_err(),
                rate_limited()
            );
            assert_eq!(racing.reads.get(), 0);
            assert_eq!(racing.writes.get(), 0);
        };
        let api = Fake {
            revision: sha,
            during_write: Some(&overlap),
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
