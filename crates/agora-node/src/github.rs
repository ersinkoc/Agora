//! ADR-0141: repository-scoped GitHub App reads on the configured machine.

pub(crate) mod actions;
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
struct Config {
    #[serde(default)]
    webhook_port: Option<u16>,
    #[serde(default)]
    webhook_host: Option<String>,
    #[serde(default)]
    local_post_commit: bool,
    #[serde(default)]
    bindings: Vec<Binding>,
}

#[derive(Deserialize)]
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

impl Config {
    fn load(data: &Path) -> Vec<Binding> {
        Self::read(data).map_or_else(Vec::new, |config| config.bindings)
    }

    fn read(data: &Path) -> Option<Self> {
        let file = data.join("github.toml");
        let bytes = match agora_platform::read_small_regular_file_no_follow(&file, MAX_CONFIG) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => {
                crate::log_line!("github.config_unreadable");
                return None;
            }
        };
        let config = std::str::from_utf8(&bytes)
            .ok()
            .and_then(|text| toml::from_str::<Self>(text).ok());
        let Some(config) = config.filter(|c| c.valid()) else {
            crate::log_line!("github.config_invalid");
            return None;
        };
        Some(config)
    }

    fn valid(&self) -> bool {
        let mut projects = BTreeSet::new();
        self.bindings.len() <= MAX_BINDINGS
            && self.bindings.iter().all(|b| {
                !b.project_id.is_empty()
                    && b.project_id.len() <= 512
                    && !b.project_id.chars().any(char::is_control)
                    && b.repository_id != 0
                    && b.app_id != 0
                    && b.installation_id != 0
                    && projects.insert(agora_core::fold_project_id(&b.project_id))
            })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum PollError {
    Unavailable,
    Unauthorized,
    RateLimited(Duration),
}

struct Response {
    status: u16,
    retry_after: Option<Duration>,
    value: Value,
}

trait GetGitHub {
    fn request(
        &self,
        path: &str,
        credential: &str,
        post: Option<Value>,
    ) -> Result<Response, PollError>;
}

struct Http(ureq::Agent, Arc<AtomicBool>);

impl Http {
    fn new(stop: Arc<AtomicBool>) -> Self {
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

pub(crate) fn exposed_keys(data: &Path) -> Vec<PathBuf> {
    Config::load(data)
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
    let (mut pulls, mut issues) = (List::default(), List::default());
    let mut repository = String::new();
    for index in 0..PAGES {
        let read_pulls = index == 0 || pulls.cursor.is_some();
        let read_issues = index == 0 || issues.cursor.is_some();
        if !read_pulls && !read_issues {
            break;
        }
        let response = api.request("/graphql", &auth.token, Some(json!({"query": QUERY, "variables": {
            "id": auth.node_id, "pullAfter": pulls.cursor, "issueAfter": issues.cursor, "pulls": read_pulls, "issues": read_issues,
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
        if repo["id"].as_str() != Some(&auth.node_id) {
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
        project_id: agora_core::fold_project_id(&binding.project_id).into_owned(),
        repository_id: binding.repository_id,
        repository,
        checked_at_ms: unix_seconds().saturating_mul(1000),
        state: GitHubPollState::Current.into(),
        pulls_partial: pulls.cursor.is_some(),
        issues_partial: issues.cursor.is_some(),
        pull_requests: pulls.rows.into_values().rev().collect(),
        issues: issues.rows.into_values().rev().collect(),
    })
}

fn cache_path(data: &Path, binding: &Binding) -> PathBuf {
    // The local config controls these numeric values. A cache from a different installation is not reused.
    let id = agora_core::fold_project_id(&binding.project_id);
    let hash = ring::digest::digest(&ring::digest::SHA256, id.as_bytes());
    let key = URL_SAFE_NO_PAD.encode(hash.as_ref());
    data.join(format!(
        "github-{}-{}-{}-{key}.pb",
        binding.app_id, binding.installation_id, binding.repository_id
    ))
}

struct Watch {
    state: GitHubStateReported,
    binding: Binding,
    auth: Option<Installation>,
    failures: u32,
    next: Instant,
    next_manual: Instant,
}

impl Watch {
    fn new(data: &Path, binding: Binding) -> Self {
        let project_id = agora_core::fold_project_id(&binding.project_id).into_owned();
        let cached = agora_platform::read_small_regular_file_no_follow(
            &cache_path(data, &binding),
            MAX_CACHE,
        )
        .ok()
        .and_then(|bytes| GitHubStateReported::decode(bytes.as_slice()).ok())
        .filter(|s| {
            s.project_id == project_id
                && s.repository_id == binding.repository_id
                && repository_name(&s.repository)
        });
        let mut state = cached.unwrap_or_else(|| GitHubStateReported {
            project_id,
            repository_id: binding.repository_id,
            ..Default::default()
        });
        state.set_state(GitHubPollState::Waiting);
        Self {
            state,
            binding,
            auth: None,
            failures: 0,
            next: Instant::now(),
            next_manual: Instant::now(),
        }
    }

    fn fetch(
        &mut self,
        data: &Path,
        api: &impl GetGitHub,
    ) -> Result<GitHubStateReported, PollError> {
        if self
            .auth
            .as_ref()
            .is_none_or(|auth| auth.refresh_at <= Instant::now())
        {
            self.auth = Some(install(
                api,
                &self.binding,
                &app_jwt(data, self.binding.app_id)?,
            )?);
        }
        let result = poll(
            api,
            self.auth.as_ref().ok_or(PollError::Unavailable)?,
            &self.binding,
        );
        if result == Err(PollError::Unauthorized) {
            self.auth = None;
        }
        result
    }

    fn update(&mut self, data: &Path, api: &impl GetGitHub, stop: &AtomicBool) {
        let fetched = self.fetch(data, api);
        self.next_manual = Instant::now() + Duration::from_secs(30);
        if stop.load(Ordering::Acquire) {
            return;
        }
        match fetched {
            Ok(state) => {
                let _ = agora_platform::write_private(
                    &cache_path(data, &self.binding),
                    &state.encode_to_vec(),
                );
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

pub(crate) fn start(
    data: PathBuf,
    events: Arc<EventSink>,
    stop: Arc<AtomicBool>,
) -> std::io::Result<Option<std::thread::JoinHandle<()>>> {
    let bindings = Config::load(&data);
    if bindings.is_empty() && !actions::has_preparations(&data) {
        return Ok(None);
    }
    let mut watches: Vec<_> = bindings
        .into_iter()
        .map(|binding| Watch::new(&data, binding))
        .collect();
    for watch in &watches {
        events.github_state(watch.state.clone());
    }
    let sink = Arc::clone(&events);
    let worker = std::thread::Builder::new()
        .name("agora-github".into())
        .spawn(move || {
            let api = Http::new(Arc::clone(&stop));
            let mut next_cleanup = Instant::now();
            while !stop.load(Ordering::Acquire) {
                let pending = sink.github_pending();
                for watch in &mut watches {
                    if watch.failures == 0 && pending.contains(&watch.state.project_id) {
                        watch.next = watch.next.min(watch.next_manual);
                    }
                }
                let now = Instant::now();
                if now >= next_cleanup {
                    if actions::prune_expired(&data, crate::daemon::now_ms()).is_err() {
                        crate::log_line!("github.action_cleanup_failed");
                    }
                    next_cleanup = now + Duration::from_secs(60);
                }
                for watch in watches.iter_mut().filter(|watch| watch.next <= now) {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    watch.update(&data, &api, &stop);
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    sink.github_state(watch.state.clone());
                }
                let sleep = watches
                    .iter()
                    .map(|w| w.next.saturating_duration_since(Instant::now()))
                    .min()
                    .unwrap_or(INTERVAL)
                    .min(next_cleanup.saturating_duration_since(Instant::now()));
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
        watch.auth = Some(Installation {
            token: "token".into(),
            node_id: "repository-id".into(),
            refresh_at: Instant::now() + INTERVAL,
            expires_at_ms: None,
        });
        let before = Instant::now();
        watch.update(Path::new("."), &fake, &AtomicBool::new(false));
        assert_eq!(watch.state.state(), GitHubPollState::RateLimited);
        assert_eq!(watch.state.checked_at_ms, 25);
        assert!(watch.next.duration_since(before) >= retry);
    }
}
