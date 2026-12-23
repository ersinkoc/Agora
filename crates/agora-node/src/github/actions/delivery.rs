//! ADR-0143: the node consumes each signed decision before trying a GitHub change.

use super::*;
use crate::approvals::NodeApprovals;
use agora_protocol::v1::{GitHubActionDelivery, GitHubActionExecute, GitHubDeliveryState};

const MAX_ATTEMPTS: usize = 1024;
/// t-3217: how far before an attempt's intent a review GitHub dates may lie and still be that attempt's (the two clocks differ). An
/// issue comment needs none: its lower bound is the issue's own `updatedAt` from the signed revision, GitHub's clock.
const REVIEW_SKEW_MS: u64 = 5 * 60_000;
/// t-3217: how many of an item's newest comments or reviews a check reads.
const RECEIPT_PAGE: u32 = 50;
/// t-3217: the item's newest comments or reviews, to find the one an attempt whose outcome was lost made. `viewerDidAuthor` is
/// GitHub's word that the installation's own App wrote it.
const RECEIPT_QUERY: &str = r#"query Receipt($id: ID!, $last: Int!) {
  node(id: $id) {
    __typename
    ... on Issue { repository { id } comments(last: $last) {
      pageInfo { hasPreviousPage } nodes { id body createdAt viewerDidAuthor } } }
    ... on PullRequest { repository { id } reviews(last: $last) {
      pageInfo { hasPreviousPage } nodes { id body state createdAt viewerDidAuthor commit { oid } } } }
  }
}"#;
/// How long a delivered attempt is kept once it can no longer be replayed (its prepared record lasts [`KEEP_MS`]): long enough that the
/// same draft is not sent twice while a person may still be looking at it, after which only a fresh plan and signature send it again.
const DELIVERED_KEPT_MS: u64 = 30 * 24 * 3_600_000;
/// F2580 (t-5261): at most the bytes one attempt takes in the journal once its provider id is known. Its fields are bounded where they
/// enter (project 512 bytes, device 256, draft 64, item and provider id 128 each, every byte at worst escaped as `\u00XX`; action and
/// nonce 16 bytes), which comes to under 6 KiB; a test checks the bound.
const ATTEMPT_MAX_BYTES: usize = 8 * 1024;
/// F2580: at most what a provider id adds to an attempt that has none yet (128 bytes, escaped, in quotes, in place of `null`).
const PROVIDER_ID_MAX_BYTES: usize = 128 * 6 + 2;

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
    /// t-3217: the SHA-256 of the exact outbound text the decision signed, lowercase hex, which a check matches a comment's or a
    /// review's body against. Empty in an older journal's entry, which a check never attributes.
    #[serde(default)]
    text_sha256: String,
    /// t-3217: the provider revision the decision was signed for: a pull request's head commit, or an issue's `STATE@updatedAt`.
    #[serde(default)]
    revision: String,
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

    /// t-3217: for a comment or a review, what a check looks for: the item's list, the review state the operation leaves (none for an
    /// issue comment), and the earliest time GitHub can date it. `None` when this attempt cannot be attributed by a receipt.
    fn receipt_evidence(&self) -> Option<(&'static str, &'static str, Option<&'static str>, u64)> {
        use GitHubActionOperation as Op;
        if self.item_id.is_empty() || self.text_sha256.len() != 64 {
            return None;
        }
        let (kind, list, state) = match GitHubActionOperation::try_from(self.operation).ok()? {
            Op::IssueComment => ("Issue", "comments", None),
            Op::PullApprove => ("PullRequest", "reviews", Some("APPROVED")),
            Op::PullRequestChanges => ("PullRequest", "reviews", Some("CHANGES_REQUESTED")),
            Op::PullComment => ("PullRequest", "reviews", Some("COMMENTED")),
            _ => return None,
        };
        let since = if state.is_none() {
            // The issue's `updatedAt` when the decision was prepared: GitHub's own clock, before the comment was sent.
            agora_adapters::usage::parse_rfc3339_ms(self.revision.split_once('@')?.1)?
        } else {
            if self.at_ms == 0 || self.revision.len() != 40 {
                return None;
            }
            self.at_ms.saturating_sub(REVIEW_SKEW_MS)
        };
        Some((kind, list, state, since))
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
        if !prepared_action_matches_request(&action, request, node) {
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
            if !approvals.check_project_device(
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
        let aged = self
            .clock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .look_at(now, Instant::now());
        prune(&mut attempts, now, aged);
        if let Some(already) = attempts
            .iter()
            .find(|attempt| attempt.action == decision.action_id)
        {
            return Ok(already.receipt());
        }
        if let Some(already) = attempts.iter().find(|attempt| {
            attempt_belongs_to_project(attempt, &action.project_id, action.repository_id)
                && attempt.draft == action.draft_id
        }) {
            let mut receipt = already.receipt();
            receipt.action_id.clone_from(&decision.action_id);
            return Ok(receipt);
        }
        if attempts.iter().any(|attempt| {
            attempt.provider_id.is_none()
                && attempt_belongs_to_project(attempt, &action.project_id, action.repository_id)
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
        if let Some(limit) = full(&attempts) {
            return Err(Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", "github.action_attempts")
                .with("limit", limit));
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
        // t-3542: accepted only now, so only now a use that renews the device's trust; a decision refused above renews nothing.
        approvals.renew_use(&decision.device_id);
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
            text_sha256: text_sha256(&input.text),
            revision: revision.clone(),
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
        self.statuses_with(request, |binding, attempt, claimed| {
            let api = self.api.get_or_init(|| Http::new(Arc::clone(&self.stop)));
            app_jwt(&self.data, binding.app_id)
                .and_then(|jwt| install(api, binding, &jwt))
                .and_then(|auth| observe_delivery(api, &auth, attempt, claimed))
        })
    }

    fn statuses_with(
        &self,
        request: &agora_protocol::v1::GitHubActionStatuses,
        observe: impl FnOnce(&Binding, &Attempt, &BTreeSet<String>) -> Result<Option<String>, PollError>,
    ) -> Result<agora_protocol::v1::GitHubActionStatusList, Error> {
        if !request.binding_node_id.is_empty() || request.project_id.len() > 512 {
            return Err(invalid("binding"));
        }
        let binding = find_binding(&self.data, &request.project_id, request.repository_id)?;
        let path = self.data.join("github-action-attempts.json");
        let belongs =
            |a: &Attempt| attempt_belongs_to_project(a, &request.project_id, request.repository_id);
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
            // t-3217: what other attempts already hold is never this one's.
            let claimed: BTreeSet<String> = attempts
                .iter()
                .filter(|a| a.action != request.check_action_id)
                .filter_map(|a| a.provider_id.clone())
                .collect();
            let attempt = attempts
                .iter_mut()
                .find(|a| belongs(a) && a.action == request.check_action_id)
                .ok_or_else(|| invalid("action_id"))?;
            if attempt.provider_id.is_none()
                && (attempt.issue_transition().is_some() || attempt.receipt_evidence().is_some())
            {
                let result = observe(&binding, attempt, &claimed);
                gate.next = Some(
                    Instant::now()
                        + match &result {
                            Err(PollError::RateLimited(delay)) => {
                                (*delay).clamp(Duration::from_secs(3), Duration::from_secs(3600))
                            }
                            _ => Duration::from_secs(3),
                        },
                );
                if let Some(id) = result.map_err(provider_error)? {
                    if current_revision(&self.data, &request.project_id, request.repository_id)?
                        != binding_revision(&binding)
                    {
                        return Err(invalid("binding"));
                    }
                    attempt.provider_id = Some(id);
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

/// ADR-0143 decision 6: what GitHub recorded of an attempt whose outcome was lost, as the provider id it is now known by. A close or
/// reopen is the issue's state (the issue's own id); a comment or a review is the one item of GitHub's that [`attribute`] finds.
fn observe_delivery(
    api: &impl GetGitHub,
    auth: &Installation,
    attempt: &Attempt,
    claimed: &BTreeSet<String>,
) -> Result<Option<String>, PollError> {
    if attempt.issue_transition().is_some() {
        return Ok(observe_transition(api, auth, attempt)?.then(|| attempt.item_id.clone()));
    }
    observe_receipt(api, auth, attempt, claimed)
}

/// t-3217: reads the item's newest comments or reviews and attributes one to `attempt` ([`attribute`]).
fn observe_receipt(
    api: &impl GetGitHub,
    auth: &Installation,
    attempt: &Attempt,
    claimed: &BTreeSet<String>,
) -> Result<Option<String>, PollError> {
    if attempt.receipt_evidence().is_none() {
        return Ok(None);
    }
    let response = api.request(
        "/graphql",
        &auth.token,
        Some(json!({"query": RECEIPT_QUERY, "variables": {
            "id": attempt.item_id, "last": RECEIPT_PAGE,
        }})),
    )?;
    let retry = response.retry_after;
    let value = response.into_json()?;
    if let Some(errors) = value["errors"].as_array().filter(|e| !e.is_empty()) {
        if errors.iter().any(|e| e["type"] == "RATE_LIMITED") {
            return Err(PollError::RateLimited(retry.unwrap_or(INTERVAL)));
        }
        return Err(PollError::Unavailable);
    }
    Ok(attribute(attempt, &value, &auth.node_id, claimed))
}

/// t-3217 (ADR-0143 decision 6): the comment or review GitHub recorded for `attempt`, but only on positive evidence that names one.
/// A candidate is on the attempt's item in the bound repository, written by this installation's App (`viewerDidAuthor`), dated no
/// earlier than the attempt could have been, with a body whose SHA-256 is the signed text's (no normalising: a body GitHub changed
/// does not match), for a review in the state the operation leaves and on the signed head commit, and held by no other attempt.
/// Exactly one candidate is the attempt's; none, several, or a page that may hide older ones leave it unknown (absence never says
/// "not sent").
fn attribute(
    attempt: &Attempt,
    value: &Value,
    repository: &str,
    claimed: &BTreeSet<String>,
) -> Option<String> {
    let (kind, list, state, since) = attempt.receipt_evidence()?;
    let node = &value["data"]["node"];
    if node["__typename"].as_str() != Some(kind)
        || node["repository"]["id"].as_str() != Some(repository)
    {
        return None;
    }
    let page = &node[list];
    let nodes = page["nodes"].as_array()?;
    let at = |n: &Value| {
        n["createdAt"]
            .as_str()
            .and_then(agora_adapters::usage::parse_rfc3339_ms)
    };
    // Older ones exist that were not read: only conclusive when what was read already reaches back before the attempt.
    if page["pageInfo"]["hasPreviousPage"].as_bool()? {
        let oldest = nodes
            .iter()
            .map(at)
            .collect::<Option<Vec<_>>>()?
            .into_iter()
            .min()?;
        if oldest >= since {
            return None;
        }
    }
    let mut found = nodes
        .iter()
        .filter(|n| {
            n["viewerDidAuthor"].as_bool() == Some(true)
                && at(n).is_some_and(|t| t >= since)
                && n["body"]
                    .as_str()
                    .is_some_and(|body| text_sha256(body) == attempt.text_sha256)
                && state.is_none_or(|state| {
                    n["state"].as_str() == Some(state)
                        && n["commit"]["oid"].as_str() == Some(attempt.revision.as_str())
                })
        })
        .filter_map(|n| n["id"].as_str())
        .filter(|id| !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_graphic()))
        .filter(|id| !claimed.contains(*id));
    let id = found.next()?;
    found.next().is_none().then(|| id.to_owned())
}

/// The SHA-256 of an outbound text, lowercase hex.
fn text_sha256(text: &str) -> String {
    digest::digest(&digest::SHA256, text.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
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
///
/// F2580 (t-5261): full also by bytes. The file holds at most `MAX_FILE`, which ids of a realistic length reach before `MAX_ATTEMPTS`, so
/// the oldest delivered ones go while the journal would not take one more attempt with every provider id still to come ([`has_room`]).
///
/// `aged`: the clock may be trusted for an attempt's age ([`agora_core::steady_clock`]); without it only the room counts, so a clock that
/// reads weeks ahead for a moment forgets nothing that was sent.
fn prune(attempts: &mut Vec<Attempt>, now: u64, aged: bool) {
    attempts.retain(|a| {
        !aged || a.provider_id.is_none() || now.saturating_sub(a.at_ms) < DELIVERED_KEPT_MS
    });
    let mut cost: usize = attempts.iter().map(attempt_cost).sum();
    while attempts.len() >= MAX_ATTEMPTS || !has_room(cost) {
        let Some(oldest) = attempts
            .iter()
            .enumerate()
            .filter(|(_, a)| a.provider_id.is_some())
            .min_by_key(|(_, a)| a.at_ms)
            .map(|(i, _)| i)
        else {
            break;
        };
        cost = cost.saturating_sub(attempt_cost(&attempts[oldest]));
        attempts.remove(oldest);
    }
}

/// F2580: the bytes an attempt can take in the journal once its outcome is known, with the comma before it.
fn attempt_cost(attempt: &Attempt) -> usize {
    let to_come = if attempt.provider_id.is_none() {
        PROVIDER_ID_MAX_BYTES
    } else {
        0
    };
    serde_json::to_vec(attempt).map_or(ATTEMPT_MAX_BYTES, |bytes| bytes.len() + 1 + to_come)
}

/// F2580: whether a journal whose attempts cost `cost` bytes ([`attempt_cost`]) takes one more within `MAX_FILE`: the intent and then
/// its provider id are each written whole, and an unknown attempt's id may be observed later.
fn has_room(cost: usize) -> bool {
    (cost + 2 + ATTEMPT_MAX_BYTES) as u64 <= MAX_FILE
}

/// F2580: no room for another attempt, by count or by bytes, once [`prune`] has dropped every delivered attempt it may: the limit the
/// refusal names, `MAX_ATTEMPTS` or, full by bytes, the number of attempts the journal holds.
fn full(attempts: &[Attempt]) -> Option<i64> {
    if attempts.len() >= MAX_ATTEMPTS {
        Some(MAX_ATTEMPTS as i64)
    } else if !has_room(attempts.iter().map(attempt_cost).sum()) {
        Some(attempts.len() as i64)
    } else {
        None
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

fn attempt_belongs_to_project(attempt: &Attempt, project_id: &str, repository_id: u64) -> bool {
    agora_core::same_project(&attempt.project, project_id) && attempt.repository == repository_id
}

fn prepared_action_matches_request(
    action: &agora_protocol::v1::GitHubPreparedAction,
    request: &GitHubActionExecute,
    node: &str,
) -> bool {
    agora_core::same_project(&action.project_id, &request.project_id)
        && action.node_id == node
        && action.repository_id == request.repository_id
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
            text_sha256: String::new(),
            revision: String::new(),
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
        // A clock not trusted yet: none goes for its age (F518959).
        prune(&mut a, now, false);
        assert_eq!(a.len(), 4);
        prune(&mut a, now, true);
        let left: Vec<u32> = a.iter().map(|x| x.number).collect();
        assert_eq!(left, vec![2, 3]);
        // Full of recent deliveries and a few unknowns: the oldest deliveries make room, every unknown stays.
        let mut full: Vec<Attempt> = (0..MAX_ATTEMPTS)
            .map(|n| attempt(n, n % 100 != 0, now - 1000 + n as u64))
            .collect();
        let unknown = full.iter().filter(|x| x.provider_id.is_none()).count();
        prune(&mut full, now, true);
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
        prune(&mut stuck, now, true);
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
            // t-3217: the journal hashes the very body sent, and keeps the commit the review names, before the write.
            let body = payload["variables"]["input"]["body"].as_str().unwrap();
            assert_eq!(recorded[0].text_sha256, text_sha256(body));
            assert_eq!(recorded[0].revision, self.revision);
            self.writes.set(self.writes.get() + 1);
            if let Some(overlap) = self.during_write {
                overlap();
            }
            Err(PollError::Unavailable)
        }
    }

    /// ADR-0146 (t-6185): two attempts with the same words, each with the receipt marker of its own id, are told apart: each is
    /// attributed the one comment that carries its marker, where without markers neither could be.
    #[test]
    fn same_words_with_their_own_receipt_markers_are_attributed_each_to_its_own() {
        use agora_protocol::github_action::receipt_suffix;
        let words = "Looks right.";
        let attempt_with = |n: usize, text: &str| Attempt {
            item_id: "issue-9".into(),
            operation: GitHubActionOperation::IssueComment.into(),
            text_sha256: text_sha256(text),
            revision: "OPEN@2026-12-06T10:00:00Z".into(),
            ..attempt(n, false, 0)
        };
        let (a, b) = (receipt_suffix(&[1; 16]), receipt_suffix(&[2; 16]));
        let (first, second) = (format!("{words}{a}"), format!("{words}{b}"));
        let page = |bodies: &[(&str, &str)]| {
            let nodes: Vec<Value> = bodies
                .iter()
                .map(|(id, body)| json!({"id": id, "body": body, "createdAt": "2026-12-06T10:00:05Z", "viewerDidAuthor": true}))
                .collect();
            json!({"data":{"node":{"__typename":"Issue","repository":{"id":"bound-repo"},
                "comments":{"pageInfo":{"hasPreviousPage":false},"nodes":nodes}}}})
        };
        let none = BTreeSet::new();
        let both = page(&[("c-1", &first), ("c-2", &second)]);
        assert_eq!(
            attribute(&attempt_with(1, &first), &both, "bound-repo", &none).as_deref(),
            Some("c-1")
        );
        assert_eq!(
            attribute(&attempt_with(2, &second), &both, "bound-repo", &none).as_deref(),
            Some("c-2")
        );
        // The same words with no marker, or the marker gone from the body: not this attempt's.
        let bare = page(&[("c-3", words)]);
        assert_eq!(
            attribute(&attempt_with(1, &first), &bare, "bound-repo", &none),
            None
        );
        // Without markers the two are twins, and neither is attributed.
        let twins = page(&[("c-1", words), ("c-2", words)]);
        assert_eq!(
            attribute(&attempt_with(1, words), &twins, "bound-repo", &none),
            None
        );
    }

    /// t-3217: a comment or review is the attempt's only on positive evidence naming one; anything less leaves it unknown.
    #[test]
    fn a_lost_comment_or_review_is_attributed_only_to_one_matching_receipt() {
        let text = "Looks right.\n\nThanks ";
        let comment = Attempt {
            item_id: "issue-9".into(),
            operation: GitHubActionOperation::IssueComment.into(),
            text_sha256: text_sha256(text),
            revision: "OPEN@2026-12-06T10:00:00Z".into(),
            ..attempt(1, false, 0)
        };
        let node = |kind: &str, list: &str, more: bool, nodes: Value| {
            json!({"data":{"node":{"__typename": kind, "repository":{"id":"bound-repo"},
                list: {"pageInfo":{"hasPreviousPage": more}, "nodes": nodes}}}})
        };
        let entry = |id: &str, body: &str, at: &str, mine: bool| json!({"id": id, "body": body, "createdAt": at, "viewerDidAuthor": mine});
        let none = BTreeSet::new();
        let ours = entry("c-ours", text, "2026-12-06T10:00:05Z", true);
        let at = |nodes: Value, more: bool, claimed: &BTreeSet<String>| {
            attribute(
                &comment,
                &node("Issue", "comments", more, nodes),
                "bound-repo",
                claimed,
            )
        };
        assert_eq!(
            at(json!([ours.clone()]), false, &none).as_deref(),
            Some("c-ours")
        );
        // Another author's same words, a changed body (GitHub trimmed it), a comment from before the decision: none is ours.
        for other in [
            entry("c-x", text, "2026-12-06T10:00:05Z", false),
            entry("c-x", text.trim_end(), "2026-12-06T10:00:05Z", true),
            entry("c-x", text, "2026-12-06T09:59:59Z", true),
        ] {
            assert_eq!(at(json!([other]), false, &none), None, "{other}");
        }
        // Two that match: neither is known to be ours. One of them already held by another attempt: the other is.
        let twin = entry("c-twin", text, "2026-12-06T10:00:09Z", true);
        assert_eq!(at(json!([ours.clone(), twin.clone()]), false, &none), None);
        let held = BTreeSet::from(["c-twin".to_string()]);
        assert_eq!(
            at(json!([ours.clone(), twin]), false, &held).as_deref(),
            Some("c-ours")
        );
        // More comments than were read: conclusive only once what was read reaches back before the decision.
        assert_eq!(at(json!([ours.clone()]), true, &none), None);
        let older = entry("c-old", "earlier", "2026-12-06T09:00:00Z", false);
        assert_eq!(
            at(json!([older, ours.clone()]), true, &none).as_deref(),
            Some("c-ours")
        );
        // Another repository's item, or not an issue at all.
        let wrong = attribute(
            &comment,
            &node("Issue", "comments", false, json!([ours.clone()])),
            "other-repo",
            &none,
        );
        assert_eq!(wrong, None);
        let pull = attribute(
            &comment,
            &node("PullRequest", "comments", false, json!([ours.clone()])),
            "bound-repo",
            &none,
        );
        assert_eq!(pull, None);
        // An older journal's entry (no text kept) is never attributed.
        let old = Attempt {
            text_sha256: String::new(),
            ..comment
        };
        assert_eq!(
            attribute(
                &old,
                &node("Issue", "comments", false, json!([ours])),
                "bound-repo",
                &none
            ),
            None
        );

        // A review: the state its operation leaves, on the signed head commit, no earlier than the intent less the clock allowance.
        let sha = "0123456789abcdef0123456789abcdef01234567";
        let review = Attempt {
            item_id: "pull-9".into(),
            kind: GitHubItemKind::PullRequest.into(),
            operation: GitHubActionOperation::PullRequestChanges.into(),
            text_sha256: text_sha256(text),
            revision: sha.into(),
            ..attempt(2, false, 1_796_550_000_000)
        };
        let reviewed = |state: &str, oid: &str, at_ms: u64| {
            let at = time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(at_ms) * 1_000_000)
                .unwrap()
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap();
            let nodes = json!([{"id":"r-1","body":text,"createdAt":at,"viewerDidAuthor":true,"state":state,"commit":{"oid":oid}}]);
            attribute(
                &review,
                &node("PullRequest", "reviews", false, nodes),
                "bound-repo",
                &none,
            )
        };
        let intent = review.at_ms;
        assert_eq!(
            reviewed("CHANGES_REQUESTED", sha, intent).as_deref(),
            Some("r-1")
        );
        assert_eq!(
            reviewed("CHANGES_REQUESTED", sha, intent - REVIEW_SKEW_MS).as_deref(),
            Some("r-1")
        );
        assert_eq!(
            reviewed("CHANGES_REQUESTED", sha, intent - REVIEW_SKEW_MS - 1_000),
            None
        );
        assert_eq!(reviewed("APPROVED", sha, intent), None);
        assert_eq!(reviewed("DISMISSED", sha, intent), None);
        assert_eq!(
            reviewed(
                "CHANGES_REQUESTED",
                "1111111111111111111111111111111111111111",
                intent
            ),
            None
        );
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
            .statuses_with(&request, |binding, attempt, claimed| {
                assert_eq!(binding.repository_id, 14);
                observe_delivery(&Evidence("issue-9", "CLOSED"), &auth, attempt, claimed)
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
                .statuses_with(&read, |_, _, _| panic!("reading history uses no provider"))
                .unwrap(),
            observed
        );
        std::fs::remove_dir_all(&data).unwrap();
    }

    /// t-3217 through the fake GitHub: a lost issue comment is observed from the issue's comments, but never as a twin another
    /// attempt already holds. A completed comment moves the issue's `updatedAt` to its own time, so a later attempt with the same text
    /// sees it inside its window; only the claim keeps them apart.
    #[test]
    fn a_lost_issue_comment_is_observed_from_github_and_never_as_a_completed_twin() {
        struct Comments(Vec<&'static str>);
        impl GetGitHub for Comments {
            fn request(
                &self,
                path: &str,
                _: &str,
                payload: Option<Value>,
            ) -> Result<Response, PollError> {
                assert_eq!(path, "/graphql");
                let payload = payload.unwrap();
                assert_eq!(payload["query"].as_str(), Some(RECEIPT_QUERY));
                assert_eq!(payload["variables"]["id"], "issue-9");
                assert_eq!(payload["variables"]["last"], RECEIPT_PAGE);
                let nodes: Vec<Value> = self.0.iter().map(|id| json!({
                    "id": id, "body": "same text", "createdAt": "2026-12-01T00:02:00Z", "viewerDidAuthor": true
                })).collect();
                Ok(Response {
                    status: 200,
                    retry_after: None,
                    value: json!({"data":{"node":{"__typename":"Issue","repository":{"id":"bound-repo"},
                        "comments":{"pageInfo":{"hasPreviousPage":false},"nodes":nodes}}}}),
                })
            }
        }
        let auth = Installation {
            token: "fake-read-token".into(),
            node_id: "bound-repo".into(),
            refresh_at: Instant::now(),
            expires_at_ms: None,
        };
        let comment = |n: usize, provider: Option<&str>| Attempt {
            operation: GitHubActionOperation::IssueComment.into(),
            number: 9,
            item_id: "issue-9".into(),
            provider_id: provider.map(Into::into),
            text_sha256: text_sha256("same text"),
            revision: "OPEN@2026-12-01T00:01:00Z".into(),
            ..attempt(n, false, 1)
        };
        let data = std::env::temp_dir().join(format!(
            "agora-github-receipt-{}-{}",
            std::process::id(),
            crate::daemon::now_ms()
        ));
        std::fs::create_dir(&data).unwrap();
        std::fs::write(data.join("github.toml"), "[[bindings]]\nproject_id = 'p'\nrepository_id = 14\napp_id = 6\ninstallation_id = 17\n").unwrap();
        write_attempts(
            &data.join("github-action-attempts.json"),
            &[comment(1, Some("comment-a")), comment(2, None)],
        )
        .unwrap();
        let request = agora_protocol::v1::GitHubActionStatuses {
            project_id: "p".into(),
            repository_id: 14,
            check_action_id: 2u128.to_be_bytes().to_vec(),
            ..Default::default()
        };
        // Each check on a fresh node: one node spaces its checks out.
        let state = |api: Comments| {
            let list = Preparer::new(data.clone(), Arc::new(AtomicBool::new(false)))
                .statuses_with(&request, |_, attempt, claimed| {
                    observe_delivery(&api, &auth, attempt, claimed)
                })
                .unwrap();
            let lost = list.deliveries.iter().find(|d| d.draft_id == "d2").unwrap();
            let delivery = lost.delivery.clone().unwrap();
            (delivery.state(), delivery.provider_id)
        };
        // Only the completed twin is on GitHub: it is comment 1's, so comment 2 stays unknown.
        assert_eq!(
            state(Comments(vec!["comment-a"])),
            (GitHubDeliveryState::Unknown, String::new())
        );
        // Two unclaimed matches name no one.
        assert_eq!(
            state(Comments(vec!["comment-a", "comment-b", "comment-c"])),
            (GitHubDeliveryState::Unknown, String::new())
        );
        // Its own comment is there beside the twin: observed, as that comment.
        assert_eq!(
            state(Comments(vec!["comment-a", "comment-b"])),
            (GitHubDeliveryState::Observed, "comment-b".into())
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
        // t-3542: "allowed" is endorsed for 10 more days; only an accepted decision renews it.
        let trusted = data.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let key: String = signer
            .public_key()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let end = crate::daemon::now_ms() + 10 * 24 * 3_600_000;
        std::fs::write(
            &trusted,
            format!("owner {key}\nallowed {key} since=1 expires={end} via=owner\n"),
        )
        .unwrap();
        approvals.set_device_trust(Arc::new(crate::device_trust::DeviceTrust::new(
            "node", &trusted,
        )));
        let trust_ends = || {
            crate::device_trust::read_entries(&trusted)
                .0
                .into_iter()
                .find(|e| e.id == "allowed")
                .and_then(|e| e.expires_ms)
        };
        let sha = "0123456789abcdef0123456789abcdef01234567";
        let prepared_template = GitHubPreparedAction {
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
        };
        let action = store_prepared(
            &data,
            prepared_template.clone(),
            false,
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
        assert_eq!(
            trust_ends(),
            Some(end),
            "a refused decision renewed the device"
        );
        approvals.set_limits(Arc::new(crate::limits::DeviceLimits::default()));
        configuration(false);
        assert_eq!(
            node.execute_with("node", &request, &approvals, &api, no_token)
                .unwrap_err()
                .code,
            ErrorCode::NodePolicyDenied
        );
        assert_eq!(
            trust_ends(),
            Some(end),
            "a refused decision renewed the device"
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
        assert_eq!(
            trust_ends(),
            Some(end),
            "a refused decision renewed the device"
        );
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
        assert!(
            trust_ends().is_some_and(|e| e > end),
            "an accepted decision renews the device"
        );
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

        // t-3217: the lost review blocks every other action on the pull request until GitHub's record names it.
        let recorded = &read_attempts(&journal).unwrap()[0];
        assert_eq!(recorded.text_sha256, text_sha256("text\n with whitespace "));
        assert_eq!(recorded.revision, sha);
        let second = store_prepared(
            &data,
            GitHubPreparedAction {
                draft_id: "draft-2".into(),
                ..prepared_template.clone()
            },
            false,
            crate::daemon::now_ms(),
        )
        .unwrap();
        let mut decision = GitHubActionDecision {
            action_id: second.action_id.clone(),
            device_id: "allowed".into(),
            nonce: vec![4; 16],
            expires_at_ms: second.expires_at_ms,
            signature: Vec::new(),
        };
        decision.signature = signer
            .sign(
                &rng,
                &agora_protocol::github_action::signed_action_bytes(&second, &decision).unwrap(),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        let next = GitHubActionExecute {
            decision: Some(decision),
            ..request.clone()
        };
        let no_provider = |_: &Binding, _: &str| Err(PollError::Unavailable);
        assert_eq!(
            prepare()
                .execute_with("node", &next, &approvals, &api, no_provider)
                .unwrap_err(),
            invalid("unknown_previous_attempt")
        );
        struct Reviews(bool);
        impl GetGitHub for Reviews {
            fn request(
                &self,
                path: &str,
                credential: &str,
                payload: Option<Value>,
            ) -> Result<Response, PollError> {
                assert_eq!((path, credential), ("/graphql", "fake-read-token"));
                let payload = payload.unwrap();
                assert!(payload["query"]
                    .as_str()
                    .unwrap()
                    .starts_with("query Receipt"));
                assert_eq!(payload["variables"]["id"], "item");
                Ok(Response {
                    status: 200,
                    retry_after: None,
                    value: json!({"data":{"node":{"__typename":"PullRequest","repository":{"id":"bound-repo"},
                        "reviews":{"pageInfo":{"hasPreviousPage":false},"nodes":[{
                            "id":"review-1","body":"text\n with whitespace ","state":"APPROVED","viewerDidAuthor":self.0,
                            "createdAt": time::OffsetDateTime::now_utc().format(&time::format_description::well_known::Rfc3339).unwrap(),
                            "commit":{"oid":"0123456789abcdef0123456789abcdef01234567"}}]}}}}),
                })
            }
        }
        let read_token = Installation {
            token: "fake-read-token".into(),
            node_id: "bound-repo".into(),
            refresh_at: Instant::now(),
            expires_at_ms: None,
        };
        let check = |mine: bool| {
            prepare()
                .statuses_with(
                    &agora_protocol::v1::GitHubActionStatuses {
                        project_id: "project".into(),
                        repository_id: 14,
                        check_action_id: action.action_id.clone(),
                        ..Default::default()
                    },
                    |_, attempt, claimed| {
                        observe_delivery(&Reviews(mine), &read_token, attempt, claimed)
                    },
                )
                .unwrap()
                .deliveries[0]
                .delivery
                .clone()
                .unwrap()
        };
        // Another author's review of the same words is not the App's: still unknown, still blocking.
        assert_eq!(check(false).state(), GitHubDeliveryState::Unknown);
        let observed = check(true);
        assert_eq!(
            (observed.state(), observed.provider_id.as_str()),
            (GitHubDeliveryState::Observed, "review-1")
        );
        // Kept through a restart, and the pull request takes the next decision (here it goes on to ask the provider for a token).
        let kept = prepare()
            .statuses(&agora_protocol::v1::GitHubActionStatuses {
                project_id: "project".into(),
                repository_id: 14,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(kept.deliveries[0].delivery.as_ref(), Some(&observed));
        assert_eq!(
            prepare()
                .execute_with("node", &next, &approvals, &api, no_provider)
                .unwrap_err(),
            internal("github.action_provider")
        );
        std::fs::remove_dir_all(&data).unwrap();
    }

    /// F2580 (t-5261): an attempt shaped as the node writes one for an issue comment, with ids of realistic length.
    fn f2580_attempt(n: usize, delivered: bool, at_ms: u64) -> Attempt {
        Attempt {
            project: "github.com/example-organization/example-repository#0123456789abcdef0123456789abcdef01234567"
                .into(),
            repository: 812_345_678,
            draft: format!("draft-{n:026}"),
            kind: GitHubItemKind::Issue.into(),
            number: 1000 + n as u32,
            operation: GitHubActionOperation::IssueComment.into(),
            device: "3f2c9a1e-5b7d-4c8e-9a0b-1c2d3e4f5a6b".into(),
            nonce: (n as u128).to_be_bytes().to_vec(),
            provider_id: delivered.then(|| format!("IC_kwDOMx1yZs6{n:07}")),
            item_id: format!("I_kwDOMx1yZs6{n:07}"),
            at_ms,
            text_sha256: text_sha256(&format!("comment {n}")),
            revision: "OPEN@2026-12-06T10:00:00Z".into(),
            ..attempt(n, false, at_ms)
        }
    }

    /// F2580: the bytes `write_attempts` writes for `seeded` with `one` after it.
    fn f2580_bytes(seeded: &[Attempt], one: &Attempt) -> usize {
        serde_json::to_vec(seeded).unwrap().len()
            + serde_json::to_vec(one).unwrap().len()
            + usize::from(!seeded.is_empty())
    }

    /// F2580: what `execute_with` does after its checks, on the journal at `path`: read, prune, then the intent and the provider's id.
    fn f2580_send(
        path: &Path,
        now: u64,
        next: Attempt,
        called: &Cell<bool>,
    ) -> GitHubActionDelivery {
        let mut attempts = read_attempts(path).unwrap();
        prune(&mut attempts, now, true);
        send_once(
            attempts,
            next,
            |a| write_attempts(path, a),
            || {
                called.set(true);
                Some("IC_kwDOMx1yZs6next".into())
            },
        )
        .unwrap()
    }

    /// ADR-0189: an attempt recorded, or an action prepared, under a moved repository's old id is the project's under the new id, so an
    /// attempt is answered again and never sent twice; another repository's never is.
    #[test]
    fn an_attempt_recorded_under_a_moved_projects_old_id_is_never_sent_twice() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        let recorded = Attempt {
            project: old.clone(),
            ..f2580_attempt(1, true, 0)
        };
        let repository = recorded.repository;
        assert!(attempt_belongs_to_project(&recorded, &new, repository));
        let prepared = |project: &str| agora_protocol::v1::GitHubPreparedAction {
            project_id: project.into(),
            node_id: "node".into(),
            repository_id: repository,
            ..Default::default()
        };
        let request = |project: &str| GitHubActionExecute {
            project_id: project.into(),
            repository_id: repository,
            ..Default::default()
        };
        assert!(prepared_action_matches_request(
            &prepared(&old),
            &request(&new),
            "node"
        ));
        for other in [
            format!("github.com/ersinkoc/agora#{}", "1".repeat(40)),
            format!("github.com/agorawing/other#{root}"),
        ] {
            assert!(
                !attempt_belongs_to_project(&recorded, &other, repository),
                "{other}"
            );
            assert!(
                !prepared_action_matches_request(&prepared(&old), &request(&other), "node"),
                "{other}"
            );
            assert!(
                !prepared_action_matches_request(&prepared(&other), &request(&new), "node"),
                "{other}"
            );
        }
    }

    /// F2580 (t-5261): a journal full by bytes long before `MAX_ATTEMPTS` (recent delivered attempts only) makes room for the next
    /// attempt, as F1 promises: the intent is written, the provider called and its id kept on disk.
    #[test]
    fn a_journal_full_by_bytes_makes_room_for_the_next_attempt() {
        let data = std::env::temp_dir().join(format!("gh-f2580-room-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        let path = data.join("github-action-attempts.json");
        let now = DELIVERED_KEPT_MS * 2;
        let mut seeded = Vec::new();
        while f2580_bytes(&seeded, &f2580_attempt(seeded.len(), true, 1)) <= MAX_FILE as usize {
            seeded.push(f2580_attempt(seeded.len(), true, now - 10_000));
        }
        let next = f2580_attempt(seeded.len(), false, now);
        assert!(
            f2580_bytes(&seeded, &next) > MAX_FILE as usize && seeded.len() < MAX_ATTEMPTS,
            "full by bytes, not by count"
        );
        write_attempts(&path, &seeded).unwrap();
        let called = Cell::new(false);
        let receipt = f2580_send(&path, now, next, &called);
        assert!(called.get(), "the provider is called");
        assert_eq!(
            (receipt.state(), receipt.provider_id.as_str()),
            (GitHubDeliveryState::Completed, "IC_kwDOMx1yZs6next")
        );
        let kept = read_attempts(&path).unwrap();
        assert_eq!(
            kept.last().unwrap().provider_id.as_deref(),
            Some("IC_kwDOMx1yZs6next")
        );
        assert!(kept.iter().all(|a| a.provider_id.is_some()));
        std::fs::remove_dir_all(&data).unwrap();
    }

    /// F2580 (t-5261): the intent fits by a few bytes but the provider's id would not. The attempt `send_once` writes second is larger
    /// than its first, so the journal makes room for both: a delivered action is never left recorded as unknown, which would block its
    /// item as `unknown_previous_attempt`.
    #[test]
    fn a_delivered_attempt_is_kept_as_delivered_when_the_intent_fit_by_a_few_bytes() {
        let data = std::env::temp_dir().join(format!("gh-f2580-edge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        let path = data.join("github-action-attempts.json");
        let now = DELIVERED_KEPT_MS * 2;
        let next = |n| f2580_attempt(n, false, now);
        let size = |seeded: &[Attempt]| f2580_bytes(seeded, &next(seeded.len()));
        let mut seeded = Vec::new();
        while size(&seeded) <= MAX_FILE as usize {
            seeded.push(f2580_attempt(seeded.len(), true, now - 10_000));
        }
        while size(&seeded) > MAX_FILE as usize - 2 {
            seeded.pop();
        }
        // Two bytes of slack: the intent fits, `"IC_kwDOMx1yZs6next"` in place of `null` does not.
        let slack = MAX_FILE as usize - size(&seeded);
        seeded[0].draft.push_str(&"x".repeat(slack - 2));
        assert_eq!(size(&seeded), MAX_FILE as usize - 2);
        write_attempts(&path, &seeded).unwrap();
        let called = Cell::new(false);
        let receipt = f2580_send(&path, now, next(seeded.len()), &called);
        assert!(called.get(), "the provider is called");
        assert_eq!(
            (receipt.state(), receipt.provider_id.as_str()),
            (GitHubDeliveryState::Completed, "IC_kwDOMx1yZs6next")
        );
        assert_eq!(
            read_attempts(&path)
                .unwrap()
                .last()
                .unwrap()
                .provider_id
                .as_deref(),
            Some("IC_kwDOMx1yZs6next"),
            "the provider's id is on disk"
        );
        std::fs::remove_dir_all(&data).unwrap();
    }

    /// F2580 (t-5261): the bounds [`prune`] makes room by hold for the largest attempt its fields allow, with control bytes everywhere
    /// they could be escaped as `\u00XX`.
    #[test]
    fn the_largest_attempt_fits_the_room_the_journal_keeps() {
        let worst = |provider_id: Option<String>| Attempt {
            action: vec![255; 16],
            project: "\"".repeat(512),
            repository: u64::MAX,
            draft: "\u{1}".repeat(64),
            kind: i32::MIN,
            number: u32::MAX,
            operation: i32::MIN,
            device: "\u{1}".repeat(256),
            nonce: vec![255; 16],
            provider_id,
            item_id: "\u{1}".repeat(128),
            observed: true,
            at_ms: u64::MAX,
            text_sha256: "f".repeat(64),
            revision: "\u{1}".repeat(64),
        };
        let known = serde_json::to_vec(&worst(Some("\u{1}".repeat(128))))
            .unwrap()
            .len();
        let unknown = serde_json::to_vec(&worst(None)).unwrap().len();
        assert!(known <= ATTEMPT_MAX_BYTES, "{known}");
        assert!(
            known - unknown <= PROVIDER_ID_MAX_BYTES,
            "{known} {unknown}"
        );
    }

    /// F2580 (t-5261): a journal full by bytes of attempts whose outcome is unknown keeps them all and is full, so `execute_with`
    /// refuses with the named `node.resource_limit` before it asks the provider anything, not with an internal error.
    #[test]
    fn a_journal_full_of_unknown_outcomes_is_full_before_max_attempts() {
        let now = DELIVERED_KEPT_MS * 2;
        let mut stuck = Vec::new();
        while has_room(stuck.iter().map(attempt_cost).sum()) {
            stuck.push(f2580_attempt(stuck.len(), false, now - 10_000));
        }
        let held = stuck.len();
        assert!(held < MAX_ATTEMPTS);
        prune(&mut stuck, now, true);
        assert_eq!(stuck.len(), held, "no unknown outcome is dropped");
        // The refusal names the number held, not `MAX_ATTEMPTS`, which a journal full by bytes never reaches.
        assert_eq!(full(&stuck), Some(held as i64));
        stuck.pop();
        assert_eq!(full(&stuck), None);
        // Full by count first: the limit is `MAX_ATTEMPTS`.
        let counted: Vec<Attempt> = (0..MAX_ATTEMPTS).map(|n| attempt(n, true, now)).collect();
        assert!(has_room(counted.iter().map(attempt_cost).sum()));
        assert_eq!(full(&counted), Some(MAX_ATTEMPTS as i64));
    }

    #[test]
    fn delivery_matches_folded_project_id() {
        let action = agora_protocol::v1::GitHubPreparedAction {
            project_id: "github.com/Owner/Repo#root".into(),
            node_id: "node-1".into(),
            repository_id: 14,
            ..Default::default()
        };
        let req = GitHubActionExecute {
            project_id: "github.com/owner/repo#root".into(),
            repository_id: 14,
            ..Default::default()
        };
        assert!(prepared_action_matches_request(&action, &req, "node-1"));
        assert!(!prepared_action_matches_request(&action, &req, "node-2"));
        assert!(!prepared_action_matches_request(
            &action,
            &GitHubActionExecute {
                project_id: "github.com/owner/other#root".into(),
                ..req
            },
            "node-1"
        ));
    }

    #[test]
    fn delivery_attempts_fold_project_id() {
        let exact_attempt: Attempt = serde_json::from_value(json!({
            "action": vec![1; 16],
            "project": "github.com/owner/repo#root",
            "repository": 14,
            "draft": "d1",
            "kind": 2,
            "number": 9,
            "operation": 5,
            "device": "device",
            "nonce": [2],
            "provider_id": "prov-1",
            "item_id": "issue-9"
        }))
        .unwrap();
        let mixed_attempt: Attempt = serde_json::from_value(json!({
            "action": vec![2; 16],
            "project": "github.com/Owner/Repo#root",
            "repository": 14,
            "draft": "d2",
            "kind": 2,
            "number": 10,
            "operation": 5,
            "device": "device",
            "nonce": [3],
            "provider_id": "prov-1",
            "item_id": "issue-10"
        }))
        .unwrap();
        let data = std::env::temp_dir().join(format!(
            "agora-f517107-{}-{}",
            std::process::id(),
            crate::daemon::now_ms()
        ));
        std::fs::create_dir(&data).unwrap();
        std::fs::write(
            data.join("github.toml"),
            "[[bindings]]\nproject_id = 'github.com/Owner/Repo#root'\nrepository_id = 14\napp_id = 6\ninstallation_id = 17\n",
        )
        .unwrap();
        write_attempts(
            &data.join("github-action-attempts.json"),
            &[exact_attempt, mixed_attempt],
        )
        .unwrap();
        let node = Preparer::new(data.clone(), Arc::new(AtomicBool::new(false)));

        let list = node
            .statuses_with(
                &agora_protocol::v1::GitHubActionStatuses {
                    project_id: "github.com/owner/repo#root".into(),
                    repository_id: 14,
                    ..Default::default()
                },
                |_, _, _| panic!("no provider call needed"),
            )
            .unwrap();
        std::fs::remove_dir_all(&data).unwrap();
        // Control: exact-case attempt (vec![1; 16]) is returned; Bug: mixed-case attempt (vec![2; 16]) is dropped!
        assert_eq!(list.deliveries.len(), 2);
    }
}
