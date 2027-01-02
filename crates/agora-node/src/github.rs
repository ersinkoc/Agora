//! ADR-0141: repository-scoped GitHub App reads on the configured machine.

pub(crate) mod actions;
pub(crate) mod connect;
pub(crate) mod gh;
pub(crate) mod gh_config;
pub(crate) mod gh_read;
pub(crate) mod post_commit;
mod webhook;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agora_protocol::v1::{GitHubChecks, GitHubItem, GitHubPollState, GitHubStateReported};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use prost::Message;
use ring::{rand::SystemRandom, signature};
use rustls::pki_types::{pem::PemObject, PrivateKeyDer};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::daemon::EventSink;

const INTERVAL: Duration = Duration::from_secs(300);
const MAX_BINDINGS: usize = 16;
const PAGE: usize = 50;
const PAGES: usize = 2;
const MAX_CONFIG: u64 = 16 * 1024;
const MAX_PEM: u64 = 16 * 1024;
const MAX_CACHE: u64 = 256 * 1024;
const API: &str = "https://api.github.com";
const QUERY: &str = r#"
query ProjectWork($id: ID!, $issueAfter: String, $pullAfter: String, $issues: Boolean!, $pulls: Boolean!) {
  node(id: $id) {
    ... on Repository {
      id nameWithOwner
      issues(first: 50, after: $issueAfter, states: OPEN, orderBy: {field: UPDATED_AT, direction: DESC}) @include(if: $issues) {
        nodes { number title }
        pageInfo { hasNextPage endCursor }
      }
      pullRequests(first: 50, after: $pullAfter, states: OPEN, orderBy: {field: UPDATED_AT, direction: DESC}) @include(if: $pulls) {
        nodes { number title isDraft commits(last: 1) { nodes { commit { statusCheckRollup { state } } } } }
        pageInfo { hasNextPage endCursor }
      }
    }
  }
}"#;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Config {
    #[serde(default)]
    webhook_port: Option<u16>,
    #[serde(default)]
    webhook_host: Option<String>,
    #[serde(default)]
    local_post_commit: bool,
    #[serde(default)]
    bindings: Vec<Binding>,
    /// ADR-0172: read-only bindings through the machine's own `gh` login.
    #[serde(default)]
    gh_bindings: Vec<GhBinding>,
}

/// ADR-0172 decision 1: a read-only binding of kind `gh`. It reads with the machine's own `gh` login and never writes; it follows
/// GitHub's numeric repository id, taken when it was connected.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GhBinding {
    pub(crate) project_id: String,
    pub(crate) repository_id: u64,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    project_id: String,
    repository_id: u64,
    app_id: u64,
    installation_id: u64,
    #[serde(default)]
    allow_actions: bool,
    #[serde(default)]
    webhook: bool,
}

/// Why a `github.toml` that is there gives no bindings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConfigFault {
    Unreadable,
    Invalid,
}

impl Config {
    fn load(data: &Path) -> Vec<Binding> {
        Self::read(data).map_or_else(Vec::new, |config| config.bindings)
    }

    /// ADR-0172: the read-only `gh` bindings of a valid file (none when it is missing or invalid, as for the App bindings).
    pub(crate) fn load_gh(data: &Path) -> Vec<GhBinding> {
        Self::read(data).map_or_else(Vec::new, |config| config.gh_bindings)
    }

    /// [`Self::load_gh`] for the doctor, which says a fault in a check of its own instead of a log line.
    pub(crate) fn load_gh_quiet(data: &Path) -> Vec<GhBinding> {
        Self::read_quiet(data)
            .ok()
            .flatten()
            .map_or_else(Vec::new, |config| config.gh_bindings)
    }

    /// What is wrong with the file, if anything (a missing one is no fault).
    pub(crate) fn fault(data: &Path) -> Option<ConfigFault> {
        Self::read_quiet(data).err()
    }

    /// The file, without a word in the log; `None` when there is none.
    fn read_quiet(data: &Path) -> Result<Option<Self>, ConfigFault> {
        let file = data.join("github.toml");
        let bytes = match agora_platform::read_small_regular_file_no_follow(&file, MAX_CONFIG) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(ConfigFault::Unreadable),
        };
        let config = std::str::from_utf8(&bytes)
            .ok()
            .and_then(|text| toml::from_str::<Self>(text).ok());
        let Some(config) = config.filter(|c| c.valid()) else {
            return Err(ConfigFault::Invalid);
        };
        Ok(Some(config))
    }

    fn read(data: &Path) -> Option<Self> {
        match Self::read_quiet(data) {
            Ok(cfg) => cfg,
            Err(ConfigFault::Unreadable) => {
                crate::log_line!("github.config_unreadable");
                None
            }
            Err(ConfigFault::Invalid) => {
                crate::log_line!("github.config_invalid");
                None
            }
        }
    }

    fn valid(&self) -> bool {
        let mut projects = BTreeSet::new();
        let project_ok =
            |id: &str| !id.is_empty() && id.len() <= 512 && !id.chars().any(char::is_control);
        // ADR-0172 decision 1: an App binding and a `gh` binding of one project on one node is a configuration error, as two App
        // bindings are; both lists share the bound.
        self.bindings.len() + self.gh_bindings.len() <= MAX_BINDINGS
            && self.bindings.iter().all(|b| {
                project_ok(&b.project_id)
                    && b.repository_id != 0
                    && b.app_id != 0
                    && b.installation_id != 0
                    && projects.insert(agora_core::fold_project_id(&b.project_id))
            })
            && self.gh_bindings.iter().all(|b| {
                project_ok(&b.project_id)
                    && b.repository_id != 0
                    && projects.insert(agora_core::fold_project_id(&b.project_id))
            })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PollError {
    Unavailable,
    Unauthorized,
    RateLimited(Duration),
}

pub(crate) struct Response {
    status: u16,
    retry_after: Option<Duration>,
    value: Value,
}

pub(crate) trait GetGitHub {
    fn request(
        &self,
        path: &str,
        credential: &str,
        post: Option<Value>,
    ) -> Result<Response, PollError>;
}

pub(crate) struct Http(ureq::Agent, Arc<AtomicBool>);

impl Http {
    pub(crate) fn new(stop: Arc<AtomicBool>) -> Self {
        use ureq::tls::{Certificate, RootCerts, TlsConfig};
        // A missing root store fails certificate verification. The App credential is never sent over unverified TLS.
        let roots: RootCerts = rustls_native_certs::load_native_certs()
            .certs
            .iter()
            .map(|cert| Certificate::from_der(cert.as_ref()).to_owned())
            .into();
        let tls = TlsConfig::builder()
            .root_certs(roots)
            .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .build();
        Self(
            ureq::Agent::config_builder()
                .tls_config(tls)
                .https_only(true)
                .proxy(None)
                .max_redirects(0)
                .http_status_as_error(false)
                .timeout_global(Some(Duration::from_secs(8)))
                .build()
                .into(),
            stop,
        )
    }
}

impl GetGitHub for Http {
    fn request(
        &self,
        path: &str,
        credential: &str,
        post: Option<Value>,
    ) -> Result<Response, PollError> {
        if self.1.load(Ordering::Acquire) {
            return Err(PollError::Unavailable);
        }
        let url = format!("{API}{path}");
        let headers = |token: &str| {
            [
                ("Authorization", format!("Bearer {token}")),
                ("Accept", "application/vnd.github+json".to_string()),
                ("X-GitHub-Api-Version", "2022-11-28".to_string()),
                ("User-Agent", "project-github-monitor".to_string()),
            ]
        };
        let response = if let Some(value) = post {
            let mut request = self.0.post(url.as_str());
            for (key, value) in headers(credential) {
                request = request.header(key, value);
            }
            request
                .header("Content-Type", "application/json")
                .send(value.to_string())
        } else {
            let mut request = self.0.get(url.as_str());
            for (key, value) in headers(credential) {
                request = request.header(key, value);
            }
            request.call()
        };
        let mut response = response.map_err(|_| PollError::Unavailable)?;
        let seconds = |name| {
            response
                .headers()
                .get(name)
                .and_then(|h| h.to_str().ok())
                .and_then(|h| h.parse::<u64>().ok())
        };
        let reset = (response
            .headers()
            .get("x-ratelimit-remaining")
            .is_some_and(|h| h == "0"))
        .then(|| seconds("x-ratelimit-reset"))
        .flatten()
        .map(|reset| reset.saturating_sub(unix_seconds()));
        let retry_after = seconds("retry-after").or(reset).map(Duration::from_secs);
        let status = response.status().as_u16();
        let value = if (200..300).contains(&status) {
            let bytes = response
                .body_mut()
                .with_config()
                .limit(512 * 1024)
                .read_to_vec()
                .map_err(|_| PollError::Unavailable)?;
            serde_json::from_slice(&bytes).map_err(|_| PollError::Unavailable)?
        } else {
            Value::Null
        };
        Ok(Response {
            status,
            retry_after,
            value,
        })
    }
}

impl Response {
    fn into_json(self) -> Result<Value, PollError> {
        match self.status {
            200..=299 => Ok(self.value),
            401 => Err(PollError::Unauthorized),
            429 => Err(PollError::RateLimited(self.retry_after.unwrap_or(INTERVAL))),
            403 if self.retry_after.is_some() => {
                Err(PollError::RateLimited(self.retry_after.unwrap_or(INTERVAL)))
            }
            _ => Err(PollError::Unavailable),
        }
    }
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn key_path(data: &Path, app_id: u64) -> PathBuf {
    data.join(format!("github-{app_id}.pem"))
}

/// The App keys other users can read (asked by the doctor only, so a fault of the file is not logged here).
pub(crate) fn exposed_keys(data: &Path) -> Vec<PathBuf> {
    Config::read_quiet(data)
        .ok()
        .flatten()
        .map_or_else(Vec::new, |config| config.bindings)
        .iter()
        .map(|b| b.app_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|id| key_path(data, id))
        .filter(|path| {
            std::fs::symlink_metadata(path)
                .is_ok_and(|meta| meta.is_file() && agora_platform::others_can_read(&meta))
        })
        .collect()
}

fn app_jwt(data: &Path, app_id: u64) -> Result<String, PollError> {
    let key = agora_platform::read_small_regular_file_no_follow(&key_path(data, app_id), MAX_PEM)
        .map_err(|_| PollError::Unavailable)?;
    let key = PrivateKeyDer::from_pem_slice(&key).map_err(|_| PollError::Unavailable)?;
    let rsa = match &key {
        PrivateKeyDer::Pkcs1(key) => signature::RsaKeyPair::from_der(key.secret_pkcs1_der()),
        PrivateKeyDer::Pkcs8(key) => signature::RsaKeyPair::from_pkcs8(key.secret_pkcs8_der()),
        _ => return Err(PollError::Unavailable),
    }
    .map_err(|_| PollError::Unavailable)?;
    let now = unix_seconds();
    let claims = json!({"iat": now.saturating_sub(60), "exp": now.saturating_add(5 * 60), "iss": app_id.to_string()});
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
    let unsigned = format!("{header}.{}", URL_SAFE_NO_PAD.encode(claims.to_string()));
    let mut signed = vec![0; rsa.public().modulus_len()];
    rsa.sign(
        &signature::RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        unsigned.as_bytes(),
        &mut signed,
    )
    .map_err(|_| PollError::Unavailable)?;
    Ok(format!("{unsigned}.{}", URL_SAFE_NO_PAD.encode(signed)))
}

struct Installation {
    token: String,
    node_id: String,
    refresh_at: Instant,
    expires_at_ms: Option<u64>,
}

fn install(api: &impl GetGitHub, binding: &Binding, jwt: &str) -> Result<Installation, PollError> {
    install_scoped(
        api,
        binding,
        jwt,
        json!({
            "pull_requests":"read", "issues":"read", "checks":"read", "statuses":"read"
        }),
    )
}

fn install_scoped(
    api: &impl GetGitHub,
    binding: &Binding,
    jwt: &str,
    permissions: Value,
) -> Result<Installation, PollError> {
    let token = api
        .request(
            &format!(
                "/app/installations/{}/access_tokens",
                binding.installation_id
            ),
            jwt,
            Some(json!({"repository_ids": [binding.repository_id], "permissions": permissions})),
        )?
        .into_json()?;
    let expires_at_ms = token["expires_at"]
        .as_str()
        .and_then(agora_adapters::usage::parse_rfc3339_ms);
    let token = token["token"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 4096)
        .ok_or(PollError::Unavailable)?
        .to_owned();
    let repositories = api
        .request("/installation/repositories?per_page=2", &token, None)?
        .into_json()?;
    let entries = repositories["repositories"]
        .as_array()
        .filter(|entries| entries.len() == 1)
        .ok_or(PollError::Unavailable)?;
    let repo = &entries[0];
    if repo["id"].as_u64() != Some(binding.repository_id) {
        return Err(PollError::Unavailable);
    }
    let node_id = repo["node_id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .ok_or(PollError::Unavailable)?
        .to_owned();
    Ok(Installation {
        token,
        node_id,
        refresh_at: Instant::now() + Duration::from_secs(50 * 60),
        expires_at_ms,
    })
}

fn repository_name(name: &str) -> bool {
    name.len() <= 128
        && name.split_once('/').is_some_and(|(owner, repo)| {
            [owner, repo].into_iter().all(|part| {
                !part.is_empty()
                    && part != "."
                    && part != ".."
                    && part
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
            })
        })
}

#[derive(Default)]
struct List {
    rows: BTreeMap<u32, GitHubItem>,
    cursor: Option<String>,
}

impl List {
    fn read_page(&mut self, value: &Value, pull: bool) -> Result<(), PollError> {
        let rows = value["nodes"]
            .as_array()
            .filter(|rows| rows.len() <= PAGE)
            .ok_or(PollError::Unavailable)?;
        for row in rows {
            let number = row["number"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| *n > 0)
                .ok_or(PollError::Unavailable)?;
            let title: String = row["title"]
                .as_str()
                .ok_or(PollError::Unavailable)?
                .chars()
                .take(240)
                .collect();
            let checks =
                match row["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"].as_str() {
                    Some("SUCCESS") => GitHubChecks::Passing,
                    Some("PENDING" | "EXPECTED") => GitHubChecks::Pending,
                    Some("FAILURE" | "ERROR") => GitHubChecks::Failing,
                    _ => GitHubChecks::Unspecified,
                };
            self.rows.entry(number).or_insert(GitHubItem {
                number,
                title,
                draft: pull && row["isDraft"].as_bool().unwrap_or(false),
                checks: checks.into(),
            });
        }
        self.cursor = match value["pageInfo"]["hasNextPage"].as_bool() {
            Some(true) => Some(
                value["pageInfo"]["endCursor"]
                    .as_str()
                    .filter(|s| {
                        !s.is_empty() && s.len() <= 512 && Some(*s) != self.cursor.as_deref()
                    })
                    .ok_or(PollError::Unavailable)?
                    .to_owned(),
            ),
            Some(false) => None,
            None => return Err(PollError::Unavailable),
        };
        Ok(())
    }
}

fn poll(
    api: &impl GetGitHub,
    auth: &Installation,
    binding: &Binding,
) -> Result<GitHubStateReported, PollError> {
    poll_repository(
        api,
        &auth.token,
        &auth.node_id,
        &binding.project_id,
        binding.repository_id,
    )
}

/// One read of a repository's open work with `QUERY`, from its GraphQL node id: an App binding's (with its installation token) and
/// a `gh` binding's (ADR-0172, through `gh_read::GhRead` with the machine's login) alike.
fn poll_repository(
    api: &impl GetGitHub,
    token: &str,
    node_id: &str,
    project_id: &str,
    repository_id: u64,
) -> Result<GitHubStateReported, PollError> {
    let (mut pulls, mut issues) = (List::default(), List::default());
    let mut repository = String::new();
    for index in 0..PAGES {
        let read_pulls = index == 0 || pulls.cursor.is_some();
        let read_issues = index == 0 || issues.cursor.is_some();
        if !read_pulls && !read_issues {
            break;
        }
        let response = api.request("/graphql", token, Some(json!({"query": QUERY, "variables": {
            "id": node_id, "pullAfter": pulls.cursor, "issueAfter": issues.cursor, "pulls": read_pulls, "issues": read_issues,
        }})))?;
        let retry = response.retry_after;
        let value = response.into_json()?;
        if let Some(errors) = value["errors"]
            .as_array()
            .filter(|errors| !errors.is_empty())
        {
            if errors.iter().any(|e| e["type"] == "RATE_LIMITED") {
                return Err(PollError::RateLimited(retry.unwrap_or(INTERVAL)));
            }
            return Err(PollError::Unavailable);
        }
        let repo = &value["data"]["node"];
        if repo["id"].as_str() != Some(node_id) {
            return Err(PollError::Unavailable);
        }
        repository = repo["nameWithOwner"]
            .as_str()
            .filter(|s| repository_name(s))
            .ok_or(PollError::Unavailable)?
            .to_owned();
        if read_pulls {
            pulls.read_page(&repo["pullRequests"], true)?;
        }
        if read_issues {
            issues.read_page(&repo["issues"], false)?;
        }
    }
    Ok(GitHubStateReported {
        project_id: agora_core::fold_project_id(project_id).into_owned(),
        repository_id,
        repository,
        checked_at_ms: unix_seconds().saturating_mul(1000),
        state: GitHubPollState::Current.into(),
        pulls_partial: pulls.cursor.is_some(),
        issues_partial: issues.cursor.is_some(),
        pull_requests: pulls.rows.into_values().rev().collect(),
        issues: issues.rows.into_values().rev().collect(),
        // Set by the caller for a gh binding (ADR-0172).
        read_only: false,
    })
}

fn cache_key(project_id: &str) -> String {
    let id = agora_core::fold_project_id(project_id);
    let hash = ring::digest::digest(&ring::digest::SHA256, id.as_bytes());
    URL_SAFE_NO_PAD.encode(hash.as_ref())
}

fn cache_path(data: &Path, binding: &Binding) -> PathBuf {
    // The local config controls these numeric values. A cache from a different installation is not reused.
    let key = cache_key(&binding.project_id);
    data.join(format!(
        "github-{}-{}-{}-{key}.pb",
        binding.app_id, binding.installation_id, binding.repository_id
    ))
}

/// What the machine's own `gh` login gives for one poll: its token, or why there is none.
pub(crate) type GhToken<'a> = &'a dyn Fn() -> Result<String, gh::GhError>;

/// What a watch reads with (ADR-0172 decision 1).
enum Source {
    /// A GitHub App installation, with its token while it lasts.
    App(Binding, Option<Installation>),
    /// The machine's own `gh` login, read-only through `gh_read::GhRead`, with the repository's GraphQL node id once known.
    Gh(GhBinding, Option<String>),
}

impl Source {
    fn project_id(&self) -> &str {
        match self {
            Self::App(binding, _) => &binding.project_id,
            Self::Gh(binding, _) => &binding.project_id,
        }
    }

    fn repository_id(&self) -> u64 {
        match self {
            Self::App(binding, _) => binding.repository_id,
            Self::Gh(binding, _) => binding.repository_id,
        }
    }

    fn cache(&self, data: &Path) -> PathBuf {
        match self {
            Self::App(binding, _) => cache_path(data, binding),
            Self::Gh(binding, _) => data.join(format!(
                "github-gh-{}-{}.pb",
                binding.repository_id,
                cache_key(&binding.project_id)
            )),
        }
    }
}

struct Watch {
    state: GitHubStateReported,
    source: Source,
    failures: u32,
    next: Instant,
    next_manual: Instant,
}

impl Watch {
    fn new(data: &Path, binding: Binding) -> Self {
        Self::of(data, Source::App(binding, None))
    }

    /// ADR-0172: a read-only binding through the machine's own `gh` login.
    fn gh(data: &Path, binding: GhBinding) -> Self {
        Self::of(data, Source::Gh(binding, None))
    }

    fn of(data: &Path, source: Source) -> Self {
        let project_id = agora_core::fold_project_id(source.project_id()).into_owned();
        let cached =
            agora_platform::read_small_regular_file_no_follow(&source.cache(data), MAX_CACHE)
                .ok()
                .and_then(|bytes| GitHubStateReported::decode(bytes.as_slice()).ok())
                .filter(|s| {
                    agora_core::same_project(&s.project_id, &project_id)
                        && s.repository_id == source.repository_id()
                        && repository_name(&s.repository)
                });
        let mut state = cached.unwrap_or_else(|| GitHubStateReported {
            project_id,
            repository_id: source.repository_id(),
            ..Default::default()
        });
        state.set_state(GitHubPollState::Waiting);
        // Said from the first report, the cached one included.
        state.read_only = matches!(source, Source::Gh(..));
        Self {
            state,
            source,
            failures: 0,
            next: Instant::now(),
            next_manual: Instant::now(),
        }
    }

    fn fetch(
        &mut self,
        data: &Path,
        api: &impl GetGitHub,
        gh_token: GhToken<'_>,
    ) -> Result<GitHubStateReported, PollError> {
        match &mut self.source {
            Source::App(binding, auth) => {
                if auth
                    .as_ref()
                    .is_none_or(|auth| auth.refresh_at <= Instant::now())
                {
                    *auth = Some(install(api, binding, &app_jwt(data, binding.app_id)?)?);
                }
                let result = poll(api, auth.as_ref().ok_or(PollError::Unavailable)?, binding);
                if result == Err(PollError::Unauthorized) {
                    *auth = None;
                }
                result
            }
            Source::Gh(binding, node_id) => {
                // No `gh`, a logged-out one or one that gives no token: the tab says to log in there (decision 2). The token lives
                // only for this poll's requests.
                let token = gh_token().map_err(|_| PollError::Unauthorized)?;
                let read = gh_read::GhRead(api);
                let id = match node_id {
                    Some(id) => id.clone(),
                    None => {
                        let repository = read.repository_by_id(binding.repository_id, &token)?;
                        node_id.insert(repository.node_id).clone()
                    }
                };
                let result = poll_repository(
                    &read,
                    &token,
                    &id,
                    &binding.project_id,
                    binding.repository_id,
                )
                .map(|state| GitHubStateReported {
                    read_only: true,
                    ..state
                });
                if result.is_err() {
                    *node_id = None;
                }
                result
            }
        }
    }

    fn update(
        &mut self,
        data: &Path,
        api: &impl GetGitHub,
        gh_token: GhToken<'_>,
        stop: &AtomicBool,
    ) {
        let fetched = self.fetch(data, api, gh_token);
        self.next_manual = Instant::now() + Duration::from_secs(30);
        if stop.load(Ordering::Acquire) {
            return;
        }
        match fetched {
            Ok(state) => {
                let _ =
                    agora_platform::write_private(&self.source.cache(data), &state.encode_to_vec());
                self.state = state;
                self.failures = 0;
                self.next = Instant::now() + INTERVAL;
            }
            Err(error) => {
                self.failures = self.failures.saturating_add(1);
                let delay = INTERVAL * (1 << self.failures.min(4));
                let (state, delay) = match error {
                    PollError::RateLimited(retry) => (
                        GitHubPollState::RateLimited,
                        delay.max(retry.min(Duration::from_secs(86_400))),
                    ),
                    // A gh binding the machine's login cannot read: asked again at the usual interval, since logging in there is
                    // the fix and asking `gh` costs GitHub nothing.
                    PollError::Unauthorized if matches!(self.source, Source::Gh(..)) => {
                        (GitHubPollState::Unauthorized, INTERVAL)
                    }
                    _ => (GitHubPollState::Unavailable, delay),
                };
                self.state.set_state(state);
                self.next = Instant::now() + delay;
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Refreshes {
    people: BTreeMap<String, Instant>,
    projects: BTreeMap<String, Instant>,
    pending: BTreeSet<String>,
}

impl Refreshes {
    pub(crate) fn admit(&mut self, person: &str, project: &str, now: Instant) -> bool {
        self.people.retain(|_, until| *until > now);
        self.projects.retain(|_, until| *until > now);
        if self.people.contains_key(person) || self.projects.contains_key(project) {
            return false;
        }
        self.people
            .insert(person.into(), now + Duration::from_secs(10));
        self.projects
            .insert(project.into(), now + Duration::from_secs(30));
        self.pending.insert(project.into());
        true
    }

    pub(crate) fn on_delivery(&mut self, project: String) {
        self.pending.insert(project);
    }

    pub(crate) fn take(&mut self) -> BTreeSet<String> {
        std::mem::take(&mut self.pending)
    }
}

pub(crate) fn start_webhooks(
    data: &Path,
    events: Arc<EventSink>,
    stop: Arc<AtomicBool>,
) -> std::io::Result<Option<std::thread::JoinHandle<()>>> {
    let Some(config) = Config::read(data) else {
        return Ok(None);
    };
    let Some(port) = config.webhook_port else {
        return Ok(None);
    };
    let host = config
        .webhook_host
        .filter(|host| webhook::valid_host(host))
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    webhook::start(data, port, host, config.bindings, events, stop)
}

/// The watches of `github.toml`'s gh list, kept where unchanged (their state and node id), new ones added; a binding that left is
/// said to the hub as removed.
fn reload_gh(data: &Path, watches: &mut Vec<Watch>, sink: &EventSink) {
    let wanted = Config::load_gh(data);
    watches.retain(|watch| match &watch.source {
        Source::Gh(binding, _) if !wanted.contains(binding) => {
            sink.github_removed(&binding.project_id, binding.repository_id);
            false
        }
        _ => true,
    });
    for binding in wanted {
        let held = watches
            .iter()
            .any(|watch| matches!(&watch.source, Source::Gh(b, _) if *b == binding));
        if !held {
            let watch = Watch::gh(data, binding);
            sink.github_state(watch.state.clone());
            watches.push(watch);
        }
    }
}

/// `gh_read`: the policy `github.gh_read` is not `off` (ADR-0172), so the gh bindings are read and the poller runs to pick up the
/// ones connected later.
pub(crate) fn start(
    data: PathBuf,
    events: Arc<EventSink>,
    stop: Arc<AtomicBool>,
    gh_read: bool,
) -> std::io::Result<Option<std::thread::JoinHandle<()>>> {
    let bindings = Config::load(&data);
    // Expired action preparations are swept only where the App side has something (as before ADR-0172).
    let app_side = !bindings.is_empty() || actions::has_preparations(&data);
    if !app_side && !gh_read {
        return Ok(None);
    }
    let mut watches: Vec<_> = bindings
        .into_iter()
        .map(|binding| Watch::new(&data, binding))
        .collect();
    for watch in &watches {
        events.github_state(watch.state.clone());
    }
    if gh_read {
        reload_gh(&data, &mut watches, &events);
    }
    let sink = Arc::clone(&events);
    let worker = std::thread::Builder::new()
        .name("agora-github".into())
        .spawn(move || {
            let api = Http::new(Arc::clone(&stop));
            let gh_token = || gh::Gh::find().token();
            let mut next_cleanup = Instant::now();
            while !stop.load(Ordering::Acquire) {
                if gh_read && sink.github_reload_take() {
                    reload_gh(&data, &mut watches, &sink);
                }
                let pending = sink.github_pending();
                for watch in &mut watches {
                    if watch.failures == 0 && pending.contains(&watch.state.project_id) {
                        watch.next = watch.next.min(watch.next_manual);
                    }
                }
                let now = Instant::now();
                if app_side && now >= next_cleanup {
                    if actions::prune_expired(&data, crate::daemon::now_ms()).is_err() {
                        crate::log_line!("github.action_cleanup_failed");
                    }
                    next_cleanup = now + Duration::from_secs(60);
                }
                for watch in watches.iter_mut().filter(|watch| watch.next <= now) {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    watch.update(&data, &api, &gh_token, &stop);
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    sink.github_state(watch.state.clone());
                }
                let sleep = watches
                    .iter()
                    .map(|w| w.next.saturating_duration_since(Instant::now()))
                    .min()
                    .unwrap_or(INTERVAL);
                // Only the App side sweeps, so only it wakes for the sweep (without it the deadline never moves on).
                let sleep = if app_side {
                    sleep.min(next_cleanup.saturating_duration_since(Instant::now()))
                } else {
                    sleep
                };
                std::thread::park_timeout(sleep);
            }
        })?;
    events.github_poller(worker.thread().clone());
    Ok(Some(worker))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;

    #[derive(Default)]
    struct Fake {
        responses: RefCell<VecDeque<Response>>,
        calls: RefCell<Vec<(String, String, Option<Value>)>>,
    }

    impl Fake {
        fn new(responses: impl IntoIterator<Item = Value>) -> Self {
            Self {
                responses: RefCell::new(
                    responses
                        .into_iter()
                        .map(|value| Response {
                            status: 200,
                            retry_after: None,
                            value,
                        })
                        .collect(),
                ),
                ..Default::default()
            }
        }
    }

    impl GetGitHub for Fake {
        fn request(
            &self,
            path: &str,
            credential: &str,
            body: Option<Value>,
        ) -> Result<Response, PollError> {
            self.calls
                .borrow_mut()
                .push((path.into(), credential.into(), body));
            self.responses
                .borrow_mut()
                .pop_front()
                .ok_or(PollError::Unavailable)
        }
    }

    fn binding() -> Binding {
        Binding {
            project_id: "github.com/Owner/Repo#root".into(),
            repository_id: 14,
            app_id: 17,
            installation_id: 25,
            allow_actions: false,
            webhook: false,
        }
    }

    fn reply(repository: &str, pulls: Value, issues: Value) -> Value {
        json!({"data": {"node": {"id": "repository-id", "nameWithOwner": repository, "pullRequests": pulls, "issues": issues}}})
    }

    fn list(rows: Value, cursor: Option<&str>) -> Value {
        json!({"nodes": rows, "pageInfo": {"hasNextPage": cursor.is_some(), "endCursor": cursor}})
    }

    /// A fresh data folder of its own for each call (tests run in parallel).
    fn data_folder() -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "agora-gh-config-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn config(text: &str) -> Option<Config> {
        let dir = data_folder();
        std::fs::write(dir.join("github.toml"), text).unwrap();
        let config = Config::read(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        config
    }

    /// ADR-0172 decision 1: `[[gh_bindings]]` beside the App bindings; one project bound twice, in either list, is refused as a whole.
    #[test]
    fn gh_bindings_are_read_beside_app_bindings_and_one_project_is_bound_once() {
        let app = "[[bindings]]\nproject_id = \"id:a\"\nrepository_id = 1\napp_id = 2\ninstallation_id = 3\n";
        let gh = |project: &str, id: u64| {
            format!("[[gh_bindings]]\nproject_id = \"{project}\"\nrepository_id = {id}\n")
        };
        let both = config(&format!("{app}{}", gh("id:b", 9))).unwrap();
        assert_eq!(both.bindings.len(), 1);
        assert_eq!(
            both.gh_bindings,
            [GhBinding {
                project_id: "id:b".into(),
                repository_id: 9
            }]
        );
        // The same project in both lists, twice in the gh list, a zero id or an unknown field: the whole file is refused.
        assert!(config(&format!("{app}{}", gh("id:a", 9))).is_none());
        assert!(config(&format!("{}{}", gh("id:b", 9), gh("id:b", 8))).is_none());
        assert!(config(&gh("id:b", 0)).is_none());
        assert!(
            config("[[gh_bindings]]\nproject_id = \"id:b\"\nrepository_id = 9\napp_id = 2\n")
                .is_none()
        );
        // Together they share the bound of 16.
        let many: String = (0..17).map(|i| gh(&format!("id:{i}"), 1 + i)).collect();
        assert!(config(&many).is_none());
        let dir = data_folder();
        std::fs::write(dir.join("github.toml"), gh("id:b", 9)).unwrap();
        assert_eq!(Config::load_gh(&dir).len(), 1);
        assert!(Config::load(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manual_refresh_budget_is_shared_by_the_person_and_by_the_binding() {
        let mut queue = Refreshes::default();
        let now = Instant::now();
        assert!(queue.admit("a", "one", now));
        assert!(!queue.admit("a", "two", now));
        assert!(!queue.admit("b", "one", now));
        assert_eq!(queue.take(), ["one".into()].into());
        assert!(queue.admit("a", "two", now + Duration::from_secs(10)));
        assert!(queue.admit("b", "one", now + Duration::from_secs(30)));
        assert_eq!(queue.take(), ["one".into(), "two".into()].into());
    }

    #[test]
    fn poll_binds_the_read_token_and_paginates_both_lists_without_using_provider_urls() {
        let fake = Fake::new([
            json!({"token": "test-installation-token"}),
            json!({"repositories": [{"id": 14, "node_id": "repository-id"}]}),
            reply(
                "Owner/Renamed",
                list(
                    json!([{"number": 15, "title": "Draft", "isDraft": true,
                "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "SUCCESS"}}}]}}]),
                    Some("pr-2"),
                ),
                list(json!([{"number": 1, "title": "Issue"}]), None),
            ),
            reply(
                "Owner/Renamed",
                list(json!([{"number": 3, "title": "Second PR"}]), Some("pr-3")),
                Value::Null,
            ),
        ]);
        let binding = binding();
        let token = install(&fake, &binding, "test-app-jwt").unwrap();
        let state = poll(&fake, &token, &binding).unwrap();
        assert_eq!(state.repository_id, 14);
        assert_eq!(state.repository, "Owner/Renamed");
        assert!(state.pulls_partial);
        assert!(!state.issues_partial);
        assert_eq!(state.pull_requests[0].checks(), GitHubChecks::Passing);
        assert!(state.pull_requests[0].draft);
        assert_eq!(state.issues[0].number, 1);
        let calls = fake.calls.borrow();
        assert_eq!(calls[0].0, "/app/installations/25/access_tokens");
        assert_eq!(calls[0].1, "test-app-jwt");
        assert_eq!(calls[0].2.as_ref().unwrap()["repository_ids"], json!([14]));
        assert_eq!(
            calls[0].2.as_ref().unwrap()["permissions"]["pull_requests"],
            "read"
        );
        assert!(calls
            .iter()
            .skip(1)
            .all(|call| call.1 == "test-installation-token"));
        assert_eq!(
            calls[3].2.as_ref().unwrap()["variables"]["pullAfter"],
            "pr-2"
        );
        assert_eq!(calls[3].2.as_ref().unwrap()["variables"]["issues"], false);
        assert!(
            !String::from_utf8_lossy(&state.encode_to_vec()).contains("test-installation-token")
        );
    }

    #[test]
    fn an_installation_response_with_another_repository_cannot_be_used() {
        let fake = Fake::new([
            json!({"token": "test-installation-token"}),
            json!({"repositories": [{"id": 99, "node_id": "other"}]}),
        ]);
        assert!(matches!(
            install(&fake, &binding(), "test-app-jwt"),
            Err(PollError::Unavailable)
        ));
        assert_eq!(fake.calls.borrow().len(), 2);
    }

    #[test]
    fn a_rate_limit_preserves_the_last_success_and_provider_backoff() {
        let fake = Fake::new([]);
        let retry = Duration::from_secs(5_000);
        fake.responses.borrow_mut().push_back(Response {
            status: 429,
            retry_after: Some(retry),
            value: Value::Null,
        });
        let mut watch = Watch::new(Path::new("."), binding());
        watch.state.checked_at_ms = 25;
        watch.source = Source::App(
            binding(),
            Some(Installation {
                token: "token".into(),
                node_id: "repository-id".into(),
                refresh_at: Instant::now() + INTERVAL,
                expires_at_ms: None,
            }),
        );
        let before = Instant::now();
        watch.update(
            Path::new("."),
            &fake,
            &|| unreachable!("an App binding never asks gh"),
            &AtomicBool::new(false),
        );
        assert_eq!(watch.state.state(), GitHubPollState::RateLimited);
        assert_eq!(watch.state.checked_at_ms, 25);
        assert!(watch.next.duration_since(before) >= retry);
    }

    #[test]
    fn github_cache_folds_project_id() {
        let dir = std::env::temp_dir().join(format!("agora-gh-cache-fold-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let b = binding();
        let path = cache_path(&dir, &b);
        let cached = GitHubStateReported {
            project_id: "github.com/Owner/Repo#root".into(),
            repository_id: b.repository_id,
            repository: "Owner/Repo".into(),
            checked_at_ms: 42,
            ..Default::default()
        };
        std::fs::write(&path, cached.encode_to_vec()).unwrap();
        let watch = Watch::new(&dir, binding());
        assert_eq!(watch.state.checked_at_ms, 42);

        // Control: unrelated project_id in cache is rejected.
        let bad = GitHubStateReported {
            project_id: "github.com/Owner/Other#root".into(),
            ..cached
        };
        std::fs::write(&path, bad.encode_to_vec()).unwrap();
        let watch_bad = Watch::new(&dir, binding());
        assert_eq!(watch_bad.state.checked_at_ms, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
