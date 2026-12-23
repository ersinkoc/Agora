//! ADR-0143: read a current revision and persist the exact action for a future signed decision.

use super::*;

mod delivery;
use agora_protocol::v1::{
    GitHubActionDraftInput, GitHubActionOperation, GitHubActionPrepare, GitHubPreparedAction,
};
use agora_protocol::{Error, ErrorCode};
pub(crate) use delivery::forget_unknown;
use ring::{digest, rand::SecureRandom};
use std::sync::{Mutex, OnceLock};

const QUERY: &str = r#"query PrepareAction($id: ID!, $number: Int!) {
  node(id: $id) { ... on Repository {
    id nameWithOwner
    issueOrPullRequest(number: $number) {
      __typename
      ... on Issue { id number state updatedAt }
      ... on PullRequest { id number state headRefOid }
    }
  } }
}"#;
const KEEP_MS: u64 = 5 * 60 * 1000;
const REUSE_MARGIN_MS: u64 = 2 * 60 * 1000;
const MAX_RECORDS: usize = 32;
const MAX_FILE: u64 = 512 * 1024;
const PREPARED_FILE: &str = "github-actions-prepared.bin";
static PREPARED_STORAGE: Mutex<()> = Mutex::new(());

pub(crate) struct Preparer {
    data: PathBuf,
    stop: Arc<AtomicBool>,
    api: OnceLock<Http>,
    state: Mutex<PreparationState>,
    /// Whether the clock may be trusted to forget a delivered attempt by its age (`delivery::prune`); apart from `state`, which a
    /// preparation holds while it asks GitHub.
    clock: Mutex<agora_core::steady_clock::SteadyClock>,
    /// ADR-0146: whether the connected hub agreed on `github.action-receipts.v1`; a comment or a review prepared meanwhile carries
    /// the receipt marker of its action id.
    receipts: Arc<crate::quota_routes::HubAgreement>,
}

type ReadTokens = BTreeMap<Vec<u8>, Installation>;

#[derive(Default)]
struct PreparationState {
    next: Option<Instant>,
    read_tokens: ReadTokens,
}

impl Preparer {
    pub(crate) fn new(data: PathBuf, stop: Arc<AtomicBool>) -> Self {
        Self {
            data,
            stop,
            api: OnceLock::new(),
            state: Mutex::default(),
            clock: Mutex::default(),
            receipts: Arc::default(),
        }
    }

    /// ADR-0146: prepare with the hub link's record of each Welcome's answer on `github.action-receipts.v1`.
    #[must_use]
    pub(crate) fn with_receipts(
        mut self,
        receipts: Arc<crate::quota_routes::HubAgreement>,
    ) -> Self {
        self.receipts = receipts;
        self
    }

    pub(crate) fn prepare(
        &self,
        node: &str,
        request: &GitHubActionPrepare,
    ) -> Result<GitHubPreparedAction, Error> {
        self.prepare_with(node, request, |tokens, binding, input| {
            let api = self.api.get_or_init(|| Http::new(Arc::clone(&self.stop)));
            revision_with_read_token(tokens, api, binding, input, || {
                app_jwt(&self.data, binding.app_id)
            })
        })
    }

    fn prepare_with(
        &self,
        node: &str,
        request: &GitHubActionPrepare,
        read_revision: impl FnOnce(
            &mut ReadTokens,
            &Binding,
            &GitHubActionDraftInput,
        ) -> Result<(String, String), PollError>,
    ) -> Result<GitHubPreparedAction, Error> {
        let input = validate(request)?;
        let mut state = self.state.try_lock().map_err(|_| rate_limited())?;
        if state.next.is_some_and(|time| Instant::now() < time) {
            return Err(rate_limited());
        }
        let project = agora_core::fold_project_id(&request.project_id);
        let bindings = Config::load(&self.data);
        let current: BTreeSet<_> = bindings.iter().map(binding_revision).collect();
        state
            .read_tokens
            .retain(|revision, token| current.contains(revision) && reusable_read_token(token));
        let binding = bindings
            .iter()
            .find(|binding| {
                agora_core::fold_project_id(&binding.project_id) == project
                    && binding.repository_id == request.repository_id
            })
            .ok_or_else(|| no_binding(&self.data, &project, request.repository_id))?;
        let binding_revision = binding_revision(binding);
        let identity = read_revision(&mut state.read_tokens, binding, input);
        state.next = Some(
            Instant::now()
                + match &identity {
                    Err(PollError::RateLimited(delay)) => {
                        (*delay).clamp(Duration::from_secs(3), Duration::from_secs(3600))
                    }
                    _ => Duration::from_secs(3),
                },
        );
        // Retire the token even if the provider read failed while the binding was changing.
        let current = current_revision(&self.data, project.as_ref(), request.repository_id);
        if current.as_ref() != Ok(&binding_revision) {
            state.read_tokens.remove(&binding_revision);
        }
        let (repository, provider_revision) = identity.map_err(|e| match e {
            PollError::RateLimited(_) => rate_limited(),
            _ => internal("github.action_revision"),
        })?;
        // A reconfiguration while the provider was answering must not create a record under the old binding.
        if current? != binding_revision {
            return Err(invalid("binding"));
        }
        // ADR-0146: asked now, so a record made while no agreeing hub is connected is the saved draft unchanged.
        let receipts = self.receipts.current() != 0
            && agora_protocol::github_action::carries_receipt(input.operation());
        store_prepared(
            &self.data,
            GitHubPreparedAction {
                project_id: project.into_owned(),
                repository_id: binding.repository_id,
                draft_id: request.draft_id.clone(),
                input: Some(input.clone()),
                node_id: node.into(),
                binding_revision,
                repository,
                app_id: binding.app_id,
                provider_revision,
                can_execute: binding.allow_actions,
                ..Default::default()
            },
            receipts,
            crate::daemon::now_ms(),
        )
    }
}

fn validate(request: &GitHubActionPrepare) -> Result<&GitHubActionDraftInput, Error> {
    if request.project_id.is_empty()
        || request.project_id.len() > 512
        || request.project_id.chars().any(char::is_control)
        || request.repository_id == 0
    {
        return Err(invalid("binding"));
    }
    if request.draft_id.len() > 64
        || request.draft_id.is_empty()
        || !request
            .draft_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
    {
        return Err(invalid("draft_id"));
    }
    let input = request.input.as_ref().ok_or_else(|| invalid("input"))?;
    agora_protocol::github_action::validate_draft_input(input)?;
    Ok(input)
}

fn find_binding(data: &Path, project: &str, repository: u64) -> Result<Binding, Error> {
    Config::load(data)
        .into_iter()
        .find(|binding| {
            agora_core::same_project(&binding.project_id, project)
                && binding.repository_id == repository
        })
        .ok_or_else(|| no_binding(data, project, repository))
}

/// No App binding of the repository here: one through the machine's own `gh` login never writes (ADR-0172 decision 1), so the
/// action is refused as such; otherwise the binding is unknown.
fn no_binding(data: &Path, project: &str, repository: u64) -> Error {
    let read_only = Config::load_gh(data).iter().any(|binding| {
        agora_core::same_project(&binding.project_id, project)
            && binding.repository_id == repository
    });
    if read_only {
        Error::new(ErrorCode::GithubBindingReadOnly)
    } else {
        invalid("binding")
    }
}

fn current_revision(data: &Path, project: &str, repository: u64) -> Result<Vec<u8>, Error> {
    Ok(binding_revision(&find_binding(data, project, repository)?))
}

fn binding_revision(binding: &Binding) -> Vec<u8> {
    let mut sha = digest::Context::new(&digest::SHA256);
    sha.update(b"agora-github-binding-v1\0");
    sha.update(agora_core::fold_project_id(&binding.project_id).as_bytes());
    sha.update(&[0]);
    for id in [
        binding.repository_id,
        binding.app_id,
        binding.installation_id,
    ] {
        sha.update(&id.to_be_bytes());
    }
    sha.update(&[u8::from(binding.allow_actions)]);
    sha.finish().as_ref().to_vec()
}

fn reusable_read_token(token: &Installation) -> bool {
    token.refresh_at > Instant::now()
        && token
            .expires_at_ms
            .is_some_and(|expiry| expiry > crate::daemon::now_ms().saturating_add(REUSE_MARGIN_MS))
}

fn revision_with_read_token(
    tokens: &mut ReadTokens,
    api: &impl GetGitHub,
    binding: &Binding,
    input: &GitHubActionDraftInput,
    jwt: impl FnOnce() -> Result<String, PollError>,
) -> Result<(String, String), PollError> {
    let key = binding_revision(binding);
    let token = match tokens.remove(&key).filter(reusable_read_token) {
        Some(token) => token,
        None => install(api, binding, &jwt()?)?,
    };
    let result = revision(api, &token, input);
    if result != Err(PollError::Unauthorized) && reusable_read_token(&token) {
        tokens.insert(key, token);
    }
    result
}

fn revision(
    api: &impl GetGitHub,
    auth: &Installation,
    input: &GitHubActionDraftInput,
) -> Result<(String, String), PollError> {
    let (repository, revision, _) = item_revision(api, auth, input)?;
    Ok((repository, revision))
}

fn item_revision(
    api: &impl GetGitHub,
    auth: &Installation,
    input: &GitHubActionDraftInput,
) -> Result<(String, String, String), PollError> {
    use GitHubActionOperation as Op;
    let response = api.request(
        "/graphql",
        &auth.token,
        Some(json!({"query": QUERY, "variables": {
            "id": auth.node_id, "number": input.number,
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
    let repo = &value["data"]["node"];
    let repository = repo["nameWithOwner"]
        .as_str()
        .filter(|name| repository_name(name))
        .ok_or(PollError::Unavailable)?;
    let item = &repo["issueOrPullRequest"];
    if repo["id"].as_str() != Some(&auth.node_id)
        || item["number"].as_u64() != Some(u64::from(input.number))
    {
        return Err(PollError::Unavailable);
    }
    let state = item["state"].as_str().ok_or(PollError::Unavailable)?;
    let revision = match (input.operation(), item["__typename"].as_str(), state) {
        (
            Op::PullApprove | Op::PullRequestChanges | Op::PullComment,
            Some("PullRequest"),
            "OPEN",
        ) => item["headRefOid"]
            .as_str()
            .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or(PollError::Unavailable)?
            .to_owned(),
        (Op::IssueClose | Op::IssueComment, Some("Issue"), "OPEN")
        | (Op::IssueReopen | Op::IssueComment, Some("Issue"), "CLOSED") => {
            let updated = item["updatedAt"]
                .as_str()
                .filter(|s| {
                    s.len() >= 20
                        && s.len() <= 35
                        && s.ends_with('Z')
                        && s.bytes().all(|b| {
                            b.is_ascii_digit() || matches!(b, b'T' | b'Z' | b'.' | b'-' | b':')
                        })
                })
                .ok_or(PollError::Unavailable)?;
            format!("{state}@{updated}")
        }
        _ => return Err(PollError::Unavailable),
    };
    let id = item["id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 128 && s.is_ascii())
        .ok_or(PollError::Unavailable)?;
    Ok((repository.to_owned(), revision, id.to_owned()))
}

/// ADR-0146: `action` with the receipt marker of `id` after its saved text, when it carries one.
fn with_receipt(
    mut action: GitHubPreparedAction,
    id: &[u8],
    receipt: bool,
) -> GitHubPreparedAction {
    action.action_id = id.to_vec();
    if receipt {
        action.receipt_suffix = agora_protocol::github_action::receipt_suffix(id);
        if let Some(input) = action.input.as_mut() {
            input.text.push_str(&action.receipt_suffix);
        }
    }
    action
}

fn store_prepared(
    data: &Path,
    action: GitHubPreparedAction,
    receipt: bool,
    now: u64,
) -> Result<GitHubPreparedAction, Error> {
    let path = data.join(PREPARED_FILE);
    let _locked = PREPARED_STORAGE
        .lock()
        .map_err(|_| internal("github.action_store"))?;
    let error = || internal("github.action_store");
    let kept = read_prepared(&path, now)?;
    for record in &kept {
        // The same draft prepared again under the same binding, with a marker or without as before, is the record already kept.
        let mut same = with_receipt(action.clone(), &record.action_id, receipt);
        same.expires_at_ms = record.expires_at_ms;
        if *record == same {
            return Ok(same);
        }
    }
    if kept.len() >= MAX_RECORDS {
        return Err(Error::new(ErrorCode::NodeResourceLimit)
            .with("resource", "github.prepared_actions")
            .with("limit", MAX_RECORDS as i64));
    }
    let mut id = [0; 16];
    SystemRandom::new().fill(&mut id).map_err(|_| error())?;
    let mut action = with_receipt(action, &id, receipt);
    action.expires_at_ms = now.saturating_add(KEEP_MS);
    write_prepared(&path, kept.iter().chain(std::iter::once(&action)))?;
    Ok(action)
}

fn write_prepared<'a>(
    path: &Path,
    records: impl IntoIterator<Item = &'a GitHubPreparedAction>,
) -> Result<(), Error> {
    let error = || internal("github.action_store");
    let mut encoded = Vec::new();
    for record in records {
        record
            .encode_length_delimited(&mut encoded)
            .map_err(|_| error())?;
    }
    agora_platform::write_private(path, &encoded).map_err(|_| error())
}

pub(super) fn has_preparations(data: &Path) -> bool {
    data.join(PREPARED_FILE).symlink_metadata().is_ok()
}

pub(super) fn prune_expired(data: &Path, now: u64) -> Result<(), Error> {
    let _locked = PREPARED_STORAGE
        .lock()
        .map_err(|_| internal("github.action_store"))?;
    let path = data.join(PREPARED_FILE);
    let mut records = read_prepared_records(&path)?;
    let count = records.len();
    records.retain(|record| record.expires_at_ms > now);
    if records.len() != count {
        write_prepared(&path, &records)?;
    }
    Ok(())
}

fn read_prepared(path: &Path, now: u64) -> Result<Vec<GitHubPreparedAction>, Error> {
    let mut records = read_prepared_records(path)?;
    records.retain(|record| record.expires_at_ms > now);
    Ok(records)
}

fn read_prepared_records(path: &Path) -> Result<Vec<GitHubPreparedAction>, Error> {
    let error = || internal("github.action_store");
    let bytes = match agora_platform::read_small_regular_file_no_follow(path, MAX_FILE) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(_) => return Err(error()),
    };
    let mut input = bytes.as_slice();
    let mut kept = Vec::new();
    while !input.is_empty() {
        let record =
            GitHubPreparedAction::decode_length_delimited(&mut input).map_err(|_| error())?;
        kept.push(record);
    }
    Ok(kept)
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

fn internal(incident: &str) -> Error {
    Error::new(ErrorCode::Internal).with("incident_id", incident)
}

fn rate_limited() -> Error {
    Error::new(ErrorCode::RateLimited).with("limit", 1_i64)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    struct Fake<F>(Value, F);

    impl<F: Fn()> GetGitHub for Fake<F> {
        fn request(
            &self,
            path: &str,
            credential: &str,
            body: Option<Value>,
        ) -> Result<Response, PollError> {
            assert_eq!(path, "/graphql");
            assert_eq!(credential, "fake-read-token");
            let body = body.unwrap();
            assert!(body["query"].as_str().unwrap().starts_with("query "));
            assert_eq!(body["variables"], json!({"id":"bound-repo","number":9}));
            (self.1)();
            Ok(Response {
                status: 200,
                retry_after: None,
                value: self.0.clone(),
            })
        }
    }

    fn input(
        operation: GitHubActionOperation,
        kind: agora_protocol::v1::GitHubItemKind,
    ) -> GitHubActionDraftInput {
        GitHubActionDraftInput {
            number: 9,
            operation: operation.into(),
            kind: kind.into(),
            text: String::new(),
        }
    }

    #[test]
    fn github_prepare_checks_provider_identity_kind_state_and_current_revision() {
        use agora_protocol::v1::GitHubItemKind as Kind;
        use GitHubActionOperation as Op;
        let auth = Installation {
            token: "fake-read-token".into(),
            node_id: "bound-repo".into(),
            refresh_at: Instant::now(),
            expires_at_ms: None,
        };
        let fake = |id, item| {
            Fake(
                json!({"data":{"node":{"id":id,"nameWithOwner":"owner/repo","issueOrPullRequest":item}}}),
                || {},
            )
        };
        let closed = json!({"__typename":"Issue","id":"issue-9","number":9,"state":"CLOSED","updatedAt":"2026-12-01T00:01:00Z"});
        let reopen = input(Op::IssueReopen, Kind::Issue);
        assert_eq!(
            revision(&fake("bound-repo", closed.clone()), &auth, &reopen).unwrap(),
            ("owner/repo".into(), "CLOSED@2026-12-01T00:01:00Z".into())
        );
        assert!(revision(&fake("other-repo", closed.clone()), &auth, &reopen).is_err());
        assert!(revision(
            &fake("bound-repo", closed),
            &auth,
            &input(Op::IssueClose, Kind::Issue)
        )
        .is_err());

        let sha = "0123456789abcdef0123456789abcdef01234567";
        let pull = fake(
            "bound-repo",
            json!({"__typename":"PullRequest","id":"pr-9","number":9,"state":"OPEN","headRefOid":sha}),
        );
        assert_eq!(
            revision(&pull, &auth, &input(Op::PullApprove, Kind::PullRequest))
                .unwrap()
                .1,
            sha
        );
        assert!(revision(&pull, &auth, &reopen).is_err());
    }

    #[test]
    fn github_prepare_reuses_only_current_unexpired_read_tokens() {
        use agora_protocol::v1::GitHubItemKind as Kind;
        use std::cell::{Cell, RefCell};
        use GitHubActionOperation as Op;

        #[derive(Default)]
        struct Provider {
            mints: RefCell<Vec<String>>,
            missing_expiry: Cell<bool>,
            revoked: Cell<bool>,
        }

        impl GetGitHub for Provider {
            fn request(
                &self,
                path: &str,
                credential: &str,
                body: Option<Value>,
            ) -> Result<Response, PollError> {
                let (status, value) = match path {
                    mint if mint.ends_with("/access_tokens") => {
                        assert_eq!(credential, "fake-app-jwt");
                        assert_eq!(
                            body.unwrap(),
                            json!({"repository_ids":[14], "permissions":{
                                "pull_requests":"read", "issues":"read",
                                "checks":"read", "statuses":"read"
                            }})
                        );
                        self.mints.borrow_mut().push(mint.into());
                        let expires_at =
                            (!self.missing_expiry.get()).then_some("2099-01-01T00:00:00Z");
                        (
                            201,
                            json!({"token":"fake-read-token","expires_at":expires_at}),
                        )
                    }
                    "/installation/repositories?per_page=2" => {
                        assert_eq!(credential, "fake-read-token");
                        (
                            200,
                            json!({"repositories":[{"id":14,"node_id":"bound-repo"}]}),
                        )
                    }
                    "/graphql" => {
                        assert_eq!(credential, "fake-read-token");
                        assert_eq!(
                            body.unwrap()["variables"],
                            json!({"id":"bound-repo","number":9})
                        );
                        if self.revoked.get() {
                            (401, Value::Null)
                        } else {
                            (
                                200,
                                json!({"data":{"node":{"id":"bound-repo","nameWithOwner":"owner/repo",
                                "issueOrPullRequest":{"__typename":"Issue","id":"issue-9","number":9,
                                "state":"CLOSED","updatedAt":"2026-12-01T00:01:00Z"}}}}),
                            )
                        }
                    }
                    _ => panic!("unexpected fake provider path"),
                };
                Ok(Response {
                    status,
                    retry_after: None,
                    value,
                })
            }
        }

        let data =
            std::env::temp_dir().join(format!("agora-github-prepare-token-{}", std::process::id()));
        std::fs::create_dir(&data).unwrap();
        let write_binding = |installation_id| {
            std::fs::write(
                data.join("github.toml"),
                format!(
                    "[[bindings]]\nproject_id = 'project'\nrepository_id = 14\napp_id = 6\ninstallation_id = {installation_id}\n"
                ),
            )
            .unwrap();
        };
        write_binding(17);
        let preparer = Preparer::new(data.clone(), Arc::new(AtomicBool::new(false)));
        let provider = Provider::default();
        let request = GitHubActionPrepare {
            project_id: "project".into(),
            repository_id: 14,
            draft_id: "draft9".into(),
            input: Some(input(Op::IssueReopen, Kind::Issue)),
        };
        let prepare = || {
            preparer.state.lock().unwrap().next = None;
            preparer.prepare_with("node", &request, |tokens, binding, input| {
                revision_with_read_token(tokens, &provider, binding, input, || {
                    Ok("fake-app-jwt".into())
                })
            })
        };
        prepare().unwrap();
        prepare().unwrap();
        assert_eq!(
            *provider.mints.borrow(),
            ["/app/installations/17/access_tokens"]
        );

        // Set the cached token inside the expiry margin without sleeping or changing wall time.
        for token in preparer.state.lock().unwrap().read_tokens.values_mut() {
            token.expires_at_ms = Some(crate::daemon::now_ms().saturating_add(REUSE_MARGIN_MS));
        }
        prepare().unwrap();
        assert_eq!(provider.mints.borrow().len(), 2);

        provider.revoked.set(true);
        assert!(prepare().is_err());
        assert_eq!(provider.mints.borrow().len(), 2);
        assert!(preparer.state.lock().unwrap().read_tokens.is_empty());
        provider.revoked.set(false);
        prepare().unwrap();

        write_binding(18);
        prepare().unwrap();
        assert_eq!(provider.mints.borrow().len(), 4);
        assert_eq!(
            provider.mints.borrow()[3],
            "/app/installations/18/access_tokens"
        );
        assert_eq!(preparer.state.lock().unwrap().read_tokens.len(), 1);
        std::fs::remove_file(data.join("github.toml")).unwrap();
        assert!(prepare().is_err());
        assert!(preparer.state.lock().unwrap().read_tokens.is_empty());

        provider.missing_expiry.set(true);
        write_binding(18);
        prepare().unwrap();
        prepare().unwrap();
        assert_eq!(provider.mints.borrow().len(), 6);
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn github_prepare_checks_machine_binding_before_and_after_the_provider_read() {
        use agora_protocol::v1::GitHubItemKind as Kind;
        use GitHubActionOperation as Op;
        let data = std::env::temp_dir().join(format!(
            "agora-github-prepare-rebind-{}",
            std::process::id()
        ));
        std::fs::create_dir(&data).unwrap();
        let write_binding = |installation_id| {
            std::fs::write(
                data.join("github.toml"),
                format!(
                    "[[bindings]]\nproject_id = 'project'\nrepository_id = 14\napp_id = 6\ninstallation_id = {installation_id}\n"
                ),
            )
            .unwrap();
        };
        write_binding(17);
        let preparer = Preparer::new(data.clone(), Arc::new(AtomicBool::new(false)));
        let request = GitHubActionPrepare {
            project_id: "project".into(),
            repository_id: 14,
            draft_id: "draft9".into(),
            input: Some(input(Op::IssueReopen, Kind::Issue)),
        };
        let unexpected_read = |_: &mut ReadTokens, _: &Binding, _: &GitHubActionDraftInput| {
            panic!("request must be refused before reaching the provider")
        };
        for unbound in [
            GitHubActionPrepare {
                repository_id: 15,
                ..request.clone()
            },
            GitHubActionPrepare {
                project_id: "other".into(),
                ..request.clone()
            },
        ] {
            assert_eq!(
                preparer
                    .prepare_with("node", &unbound, unexpected_read)
                    .unwrap_err(),
                invalid("binding")
            );
        }
        {
            let _in_flight = preparer.state.lock().unwrap();
            assert_eq!(
                preparer
                    .prepare_with("node", &request, unexpected_read)
                    .unwrap_err(),
                rate_limited()
            );
        }
        let auth = Installation {
            token: "fake-read-token".into(),
            node_id: "bound-repo".into(),
            refresh_at: Instant::now(),
            expires_at_ms: None,
        };
        let api = Fake(
            json!({"data":{"node":{"id":"bound-repo","nameWithOwner":"owner/repo",
                "issueOrPullRequest":{"__typename":"Issue","id":"issue-9","number":9,"state":"CLOSED","updatedAt":"2026-12-01T00:01:00Z"}}}}),
            || write_binding(18),
        );
        assert_eq!(
            preparer
                .prepare_with("node", &request, |_, binding, input| {
                    assert_eq!(binding.installation_id, 17);
                    revision(&api, &auth, input)
                })
                .unwrap_err(),
            invalid("binding")
        );
        assert!(!data.join("github-actions-prepared.bin").exists());
        assert!(preparer.state.lock().unwrap().next.is_some());
        preparer.state.lock().unwrap().next = Some(Instant::now() + Duration::from_secs(60));
        assert_eq!(
            preparer
                .prepare_with("node", &request, unexpected_read)
                .unwrap_err(),
            rate_limited()
        );
        std::fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn github_prepare_persists_exact_text_and_reuses_only_live_records() {
        let data =
            std::env::temp_dir().join(format!("agora-github-prepare-{}", std::process::id()));
        std::fs::create_dir(&data).unwrap();
        let mut input = input(
            GitHubActionOperation::IssueComment,
            agora_protocol::v1::GitHubItemKind::Issue,
        );
        input.text = "  text to sign\n second line  ".into();
        let draft = GitHubPreparedAction {
            input: Some(input.clone()),
            project_id: "p".into(),
            draft_id: "draft".into(),
            repository_id: 14,
            ..Default::default()
        };
        let first = store_prepared(&data, draft.clone(), false, 42).unwrap();
        assert_eq!(first.action_id.len(), 16);
        assert_eq!(first.input.as_ref(), Some(&input));
        assert_eq!(
            store_prepared(&data, draft.clone(), false, 43).unwrap(),
            first
        );
        let expired = store_prepared(&data, draft, false, first.expires_at_ms).unwrap();
        assert_ne!(expired.action_id, first.action_id);
        let bytes = std::fs::read(data.join("github-actions-prepared.bin")).unwrap();
        let mut wire = bytes.as_slice();
        assert_eq!(
            GitHubPreparedAction::decode_length_delimited(&mut wire).unwrap(),
            expired
        );
        assert!(wire.is_empty());
        prune_expired(&data, expired.expires_at_ms).unwrap();
        assert!(std::fs::read(data.join(PREPARED_FILE)).unwrap().is_empty());
        std::fs::remove_dir_all(&data).unwrap();
    }

    /// ADR-0146 (t-6185): while the hub agreed on receipts, a comment's record ends with the marker of its own id after the saved
    /// text; preparing it again gives the same record, and a record from before (or from a hub that did not agree) stays apart.
    #[test]
    fn github_prepare_appends_the_receipt_marker_of_its_own_id() {
        let data =
            std::env::temp_dir().join(format!("agora-github-receipt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        let input = GitHubActionDraftInput {
            kind: agora_protocol::v1::GitHubItemKind::Issue as i32,
            number: 7,
            operation: GitHubActionOperation::IssueComment as i32,
            text: "Thanks, fixed in the next build.".into(),
        };
        let draft = GitHubPreparedAction {
            input: Some(input.clone()),
            project_id: "p".into(),
            draft_id: "draft".into(),
            repository_id: 14,
            ..Default::default()
        };
        let plain = store_prepared(&data, draft.clone(), false, 42).unwrap();
        assert!(plain.receipt_suffix.is_empty());
        let marked = store_prepared(&data, draft.clone(), true, 43).unwrap();
        assert_ne!(marked.action_id, plain.action_id);
        let marker = agora_protocol::github_action::receipt_suffix(&marked.action_id);
        assert_eq!(marked.receipt_suffix, marker);
        assert_eq!(
            marked.input.as_ref().unwrap().text,
            format!("{}{marker}", input.text)
        );
        assert_eq!(
            agora_protocol::github_action::saved_draft(&marked).unwrap(),
            input
        );
        assert_eq!(
            store_prepared(&data, draft.clone(), true, 44).unwrap(),
            marked
        );
        assert_eq!(store_prepared(&data, draft, false, 45).unwrap(), plain);
        std::fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn find_binding_folds_project_id() {
        let data = std::env::temp_dir().join(format!(
            "agora-f517111-{}-{}",
            std::process::id(),
            crate::daemon::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(
            data.join("github.toml"),
            "[[bindings]]\nproject_id = 'github.com/Owner/Repo#root'\nrepository_id = 14\napp_id = 6\ninstallation_id = 17\n",
        )
        .unwrap();

        // Control: folded project_id finds the binding.
        assert_eq!(
            find_binding(&data, "github.com/owner/repo#root", 14)
                .unwrap()
                .repository_id,
            14
        );
        // Bug: unfolded project_id fails find_binding when compared via fold_project_id(&binding.project_id) == project.
        let res = find_binding(&data, "github.com/Owner/Repo#root", 14);
        std::fs::remove_dir_all(&data).unwrap();
        assert_eq!(res.unwrap().repository_id, 14);
    }
}
