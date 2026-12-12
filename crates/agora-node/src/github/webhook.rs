//! ADR-0144: authenticate the exact bytes delivered by GitHub before decoding the event.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::daemon::EventSink;

use agora_protocol::v1::{
    git_hub_delivery_fact::Subject, GitHubDeliveryFact, GitHubDeliveryObserved, GitHubItemDelivery,
    GitHubItemDeliveryAction as Action, GitHubItemKind as Kind, GitHubPushDelivery,
};
use ring::{digest, hmac};
use serde_json::Value;

use super::Binding;

mod journal;
use journal::Inbox;

const MAX_BODY_BYTES: usize = 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
enum Rejected {
    TooLarge,
    Signature,
    Malformed,
    Binding,
}

/// Callers select an enabled App and its private key from local configuration.
fn verify(
    bindings: &[Binding],
    app_id: u64,
    key: &hmac::Key,
    headers: &Headers,
    body: &[u8],
    received_at_ms: u64,
) -> Result<Option<GitHubDeliveryObserved>, Rejected> {
    if body.len() > MAX_BODY_BYTES {
        return Err(Rejected::TooLarge);
    }
    let signature = signature_bytes(&headers.signature).ok_or(Rejected::Signature)?;
    hmac::verify(key, body, &signature).map_err(|_| Rejected::Signature)?;
    let delivery_id = delivery_id(&headers.delivery_id).ok_or(Rejected::Malformed)?;
    if !matches!(headers.event.as_str(), "issues" | "pull_request" | "push") {
        return Ok(None);
    }
    let data: Value = serde_json::from_slice(body).map_err(|_| Rejected::Malformed)?;
    let repository_id = data["repository"]["id"].as_u64().ok_or(Rejected::Binding)?;
    let installation_id = data["installation"]["id"]
        .as_u64()
        .ok_or(Rejected::Binding)?;
    let mut matching = bindings.iter().filter(|binding| {
        binding.webhook
            && binding.app_id == app_id
            && binding.repository_id == repository_id
            && binding.installation_id == installation_id
    });
    let binding = matching.next().ok_or(Rejected::Binding)?;
    if matching.next().is_some() {
        return Err(Rejected::Binding);
    }
    let subject = match headers.event.as_str() {
        "issues" => item(&data, Kind::Issue)?,
        "pull_request" => item(&data, Kind::PullRequest)?,
        "push" => push(&data)?,
        _ => return Ok(None),
    };
    Ok(subject.map(|subject| GitHubDeliveryObserved {
        project_id: agora_core::fold_project_id(&binding.project_id).into_owned(),
        repository_id,
        installation_id,
        delivery_id,
        body_sha256: digest::digest(&digest::SHA256, body).as_ref().to_vec(),
        fact: Some(GitHubDeliveryFact {
            received_at_ms,
            actor_login: login(&data["sender"]["login"]),
            subject: Some(subject),
        }),
    }))
}

struct Headers {
    delivery_id: String,
    event: String,
    signature: String,
}

fn signature_bytes(value: &str) -> Option<[u8; 32]> {
    let value = value.strip_prefix("sha256=")?.as_bytes();
    if value.len() != 64 {
        return None;
    }
    let mut result = [0; 32];
    for (out, pair) in result.iter_mut().zip(value.chunks(2)) {
        let hi = char::from(pair[0]).to_digit(16)? as u8;
        let lo = char::from(pair[1]).to_digit(16)? as u8;
        *out = (hi << 4) | lo;
    }
    Some(result)
}

fn delivery_id(raw: &str) -> Option<String> {
    (raw.len() == 36
        && raw.bytes().enumerate().all(|(index, ch)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                ch == b'-'
            } else {
                ch.is_ascii_hexdigit()
            }
        }))
    .then(|| raw.to_ascii_lowercase())
}

fn login(value: &Value) -> String {
    value
        .as_str()
        .filter(|raw| {
            let login = raw.strip_suffix("[bot]").unwrap_or(raw);
            !login.is_empty()
                && login.len() <= 64
                && login
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == b'-')
        })
        .unwrap_or_default()
        .into()
}

fn item(data: &Value, kind: Kind) -> Result<Option<Subject>, Rejected> {
    let (key, other) = match kind {
        Kind::Issue => ("issue", "pull_request"),
        Kind::PullRequest => ("pull_request", "issue"),
        Kind::Unspecified => return Err(Rejected::Malformed),
    };
    if !data[other].is_null() || !data["ref"].is_null() {
        return Err(Rejected::Malformed);
    }
    let number = data[key]["number"]
        .as_u64()
        .filter(|n| (1..=i32::MAX as u64).contains(n))
        .ok_or(Rejected::Malformed)?;
    if !data["number"].is_null() && data["number"].as_u64() != Some(number) {
        return Err(Rejected::Malformed);
    }
    let pull = kind == Kind::PullRequest;
    let action = match data["action"].as_str().ok_or(Rejected::Malformed)? {
        "opened" => Action::Opened,
        "edited" => Action::Edited,
        "reopened" => Action::Reopened,
        "closed" if pull && data[key]["merged"].as_bool() == Some(true) => Action::Merged,
        "closed" => Action::Closed,
        "synchronize" if pull => Action::Synchronized,
        "ready_for_review" if pull => Action::ReadyForReview,
        "converted_to_draft" if pull => Action::ConvertedToDraft,
        _ => return Ok(None),
    };
    Ok(Some(Subject::Item(GitHubItemDelivery {
        kind: kind.into(),
        number: number as u32,
        action: action.into(),
    })))
}

fn push(data: &Value) -> Result<Option<Subject>, Rejected> {
    if !data["action"].is_null() || !data["issue"].is_null() || !data["pull_request"].is_null() {
        return Err(Rejected::Malformed);
    }
    if data["deleted"].as_bool().ok_or(Rejected::Malformed)? {
        return Ok(None);
    }
    let full_ref = data["ref"]
        .as_str()
        .filter(|value| valid_ref(value))
        .ok_or(Rejected::Malformed)?;
    let object_id = data["after"]
        .as_str()
        .filter(|value| {
            matches!(value.len(), 40 | 64)
                && value
                    .bytes()
                    .all(|ch| matches!(ch, b'0'..=b'9' | b'a'..=b'f'))
                && value.bytes().any(|ch| ch != b'0')
        })
        .ok_or(Rejected::Malformed)?;
    Ok(Some(Subject::Push(GitHubPushDelivery {
        full_ref: full_ref.into(),
        object_id: object_id.into(),
    })))
}

fn valid_ref(value: &str) -> bool {
    let supported = value.starts_with("refs/heads/") || value.starts_with("refs/tags/");
    supported
        && value.len() <= 255
        && !value.ends_with('.')
        && !value.contains("..")
        && !value.contains("@{")
        && !value
            .chars()
            .any(|c| c.is_control() || matches!(c, ' ' | '~' | '^' | ':' | '?' | '*' | '[' | '\\'))
        && value
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
}

const MAX_HEADERS_BYTES: usize = 8192;
const HEADER_WINDOW: Duration = Duration::from_millis(750);
const REQUEST_WINDOW: Duration = Duration::from_secs(5);
const MAX_CONNECTIONS: usize = 4;
const ACCEPT_POLL: Duration = Duration::from_millis(25);
pub(super) fn start(
    data: &Path,
    port: u16,
    host: String,
    bindings: Vec<Binding>,
    sink: Arc<EventSink>,
    stop: Arc<AtomicBool>,
) -> io::Result<Option<JoinHandle<()>>> {
    if port == 0 || !bindings.iter().any(|b| b.webhook) {
        return Ok(None);
    }
    let mut keys = BTreeMap::new();
    for b in bindings.iter().filter(|b| b.webhook) {
        if let std::collections::btree_map::Entry::Vacant(slot) = keys.entry(b.app_id) {
            let path = data.join(format!("github-webhook-{}.secret", b.app_id));
            agora_platform::close_to_others(&path)?;
            let bytes = agora_platform::read_small_regular_file_no_follow(&path, 512)?;
            let secret = bytes
                .strip_suffix(b"\r\n")
                .or_else(|| bytes.strip_suffix(b"\n"))
                .unwrap_or(&bytes);
            if secret.len() < 32 || !secret.iter().all(u8::is_ascii_graphic) {
                return Err(io::Error::from(io::ErrorKind::InvalidData));
            }
            slot.insert(hmac::Key::new(hmac::HMAC_SHA256, secret));
        }
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    listener.set_nonblocking(true)?;
    let receiver = Arc::new(Receiver {
        bindings,
        host,
        keys,
        inbox: Mutex::new(Inbox::open(data)?),
    });
    let worker = thread::Builder::new()
        .name("agora-github-webhook".into())
        .spawn(move || receiver.serve(&listener, &sink, &stop))?;
    Ok(Some(worker))
}

struct Receiver {
    bindings: Vec<Binding>,
    host: String,
    keys: BTreeMap<u64, hmac::Key>,
    inbox: Mutex<Inbox>,
}

impl Receiver {
    fn serve(self: &Arc<Self>, listener: &TcpListener, sink: &EventSink, stop: &AtomicBool) {
        let mut next_forward = Instant::now();
        let mut clients: Vec<JoinHandle<()>> = Vec::with_capacity(MAX_CONNECTIONS);
        while !stop.load(Ordering::Acquire) {
            let mut index = 0;
            while index < clients.len() {
                if clients[index].is_finished() {
                    let _ = clients.swap_remove(index).join();
                } else {
                    index += 1;
                }
            }

            let forwarded = if Instant::now() >= next_forward {
                match self.forward_one(sink) {
                    Ok(forwarded) => forwarded,
                    Err(_) => {
                        crate::log_line!("github.webhook_forward_failed");
                        next_forward = Instant::now() + Duration::from_secs(5);
                        false
                    }
                }
            } else {
                false
            };

            // Leave queued connections in the kernel backlog until a worker is free.
            if clients.len() == MAX_CONNECTIONS {
                if !forwarded {
                    thread::sleep(ACCEPT_POLL);
                }
                continue;
            }

            match listener.accept() {
                Ok((stream, _)) => {
                    let accepted = Instant::now();
                    let receiver = Arc::clone(self);
                    match thread::Builder::new()
                        .name("agora-github-webhook-client".into())
                        .spawn(move || receiver.handle(stream, accepted))
                    {
                        Ok(client) => clients.push(client),
                        Err(_) => crate::log_line!("github.webhook_client_spawn_failed"),
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if !forwarded {
                        thread::sleep(ACCEPT_POLL);
                    }
                }
                Err(error) => {
                    crate::log_line!("github.webhook_accept_failed: {error}");
                    thread::sleep(Duration::from_millis(250));
                }
            }
        }
        for client in clients {
            let _ = client.join();
        }
    }

    fn forward_one(&self, sink: &EventSink) -> io::Result<bool> {
        self.inbox
            .lock()
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?
            .forward_one(|receipt| {
                if !self.bindings.iter().any(|binding| {
                    binding.webhook
                        && agora_core::fold_project_id(&binding.project_id) == receipt.project_id
                        && binding.repository_id == receipt.repository_id
                        && binding.installation_id == receipt.installation_id
                }) {
                    return Ok(());
                }
                let is_item = matches!(
                    receipt.fact.as_ref().and_then(|fact| fact.subject.as_ref()),
                    Some(Subject::Item(_))
                );
                let project = receipt.project_id.clone();
                sink.github_delivery(receipt)?;
                if is_item {
                    sink.github_delivery_refresh(project);
                }
                Ok(())
            })
    }

    fn handle(&self, mut stream: TcpStream, accepted: Instant) {
        // On Windows a socket accepted from the non-blocking listener is non-blocking too (Unix does not carry the mode over): a
        // read before the rest of the request arrived would fail at once, end as 408, and abort the sender's connection.
        if stream.set_nonblocking(false).is_err() {
            return;
        }
        let status = match request(&mut stream, &self.host, accepted) {
            Ok((app_id, headers, body)) => {
                let now = crate::daemon::now_ms();
                match self
                    .keys
                    .get(&app_id)
                    .ok_or(Rejected::Signature)
                    .and_then(|key| verify(&self.bindings, app_id, key, &headers, &body, now))
                {
                    Ok(Some(delivery)) => {
                        let durable = self
                            .inbox
                            .lock()
                            .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
                            .and_then(|mut inbox| inbox.enqueue(delivery, now));
                        if durable.is_ok() {
                            "204 No Content"
                        } else {
                            "503 Service Unavailable"
                        }
                    }
                    Ok(None) => "204 No Content",
                    Err(Rejected::TooLarge) => "413 Content Too Large",
                    Err(Rejected::Signature) => "401 Unauthorized",
                    Err(Rejected::Binding) => "403 Forbidden",
                    Err(Rejected::Malformed) => "400 Bad Request",
                }
            }
            Err(status) => status,
        };
        let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
        );
    }
}

struct Request {
    app_id: u64,
    headers: Headers,
    length: usize,
    header_bytes: usize,
}

fn request(
    stream: &mut TcpStream,
    host: &str,
    accepted: Instant,
) -> Result<(u64, Headers, Vec<u8>), &'static str> {
    let bad = "400 Bad Request";
    let header_deadline = accepted + HEADER_WINDOW;
    let deadline = accepted + REQUEST_WINDOW;
    let mut buf = vec![0; MAX_HEADERS_BYTES];
    let mut filled = 0;
    let header = loop {
        if let Some(header) = parse_header(&buf[..filled], host)? {
            break header;
        }
        if filled == buf.len() {
            return Err("431 Request Header Fields Too Large");
        }
        filled += read_before(stream, &mut buf[filled..], header_deadline)?;
    };
    buf.truncate(filled);
    let mut body = buf.split_off(header.header_bytes);
    if body.len() > header.length {
        return Err(bad);
    }
    let mut at = body.len();
    body.resize(header.length, 0);
    while at < body.len() {
        at += read_before(stream, &mut body[at..], deadline)?;
    }
    Ok((header.app_id, header.headers, body))
}

fn read_before(
    stream: &mut TcpStream,
    dst: &mut [u8],
    deadline: Instant,
) -> Result<usize, &'static str> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    let timeout = "408 Request Timeout";
    if remaining.is_zero() {
        return Err(timeout);
    }
    stream
        .set_read_timeout(Some(remaining))
        .map_err(|_| timeout)?;
    match stream.read(dst) {
        Ok(0) => Err("400 Bad Request"),
        Ok(n) => Ok(n),
        Err(_) => Err(timeout),
    }
}

pub(super) fn valid_host(host: &str) -> bool {
    let (name, port) = host
        .split_once(':')
        .map_or((host, None), |(name, port)| (name, Some(port)));
    !name.is_empty()
        && name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == b'-')
        })
        && port.is_none_or(|port| {
            !port.is_empty()
                && port.bytes().all(|ch| ch.is_ascii_digit())
                && port.parse::<u16>().is_ok_and(|port| port != 0)
        })
}

fn parse_header(bytes: &[u8], host: &str) -> Result<Option<Request>, &'static str> {
    let bad = "400 Bad Request";
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut req = httparse::Request::new(&mut headers);
    let httparse::Status::Complete(header_bytes) = req.parse(bytes).map_err(|_| bad)? else {
        return Ok(None);
    };
    if req.method != Some("POST") {
        return Err("405 Method Not Allowed");
    }
    let app_id = req
        .path
        .and_then(|path| path.strip_prefix("/github/webhook/"))
        .filter(|id| !id.is_empty() && id.bytes().all(|ch| ch.is_ascii_digit()))
        .and_then(|id| id.parse::<u64>().ok())
        .filter(|id| *id != 0)
        .ok_or("404 Not Found")?;
    let header = |name| -> Result<Option<&str>, &'static str> {
        let mut matching = req
            .headers
            .iter()
            .filter(|header| header.name.eq_ignore_ascii_case(name));
        let value = matching
            .next()
            .map(|header| std::str::from_utf8(header.value).map_err(|_| bad))
            .transpose()?;
        if matching.next().is_some() {
            return Err(bad);
        }
        Ok(value)
    };
    if !header("Host")?.is_some_and(|received| received.eq_ignore_ascii_case(host)) {
        return Err("403 Forbidden");
    }
    if header("Transfer-Encoding")?.is_some() || header("Content-Encoding")?.is_some() {
        return Err(bad);
    }
    let length = header("Content-Length")?.ok_or("411 Length Required")?;
    if length.is_empty() || !length.bytes().all(|ch| ch.is_ascii_digit()) {
        return Err(bad);
    }
    let length = length
        .parse::<usize>()
        .map_err(|_| "413 Content Too Large")?;
    if length > MAX_BODY_BYTES {
        return Err("413 Content Too Large");
    }
    let headers = Headers {
        delivery_id: header("X-GitHub-Delivery")?.ok_or(bad)?.into(),
        event: header("X-GitHub-Event")?.ok_or(bad)?.into(),
        signature: header("X-Hub-Signature-256")?
            .ok_or("401 Unauthorized")?
            .into(),
    };
    Ok(Some(Request {
        app_id,
        headers,
        length,
        header_bytes,
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use journal::{write_legacy_fixture, MAX_RECEIPTS, RETENTION_MS};
    use serde_json::json;

    const DELIVERY: &str = "01234567-89ab-cdef-0123-456789abcdef";
    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    fn key() -> hmac::Key {
        hmac::Key::new(hmac::HMAC_SHA256, b"fixture key used only in local tests")
    }

    fn binding() -> Binding {
        Binding {
            project_id: "p".into(),
            repository_id: 14,
            app_id: 17,
            installation_id: 25,
            allow_actions: false,
            webhook: true,
        }
    }

    fn headers(key: &hmac::Key, event: &str, body: &[u8]) -> Headers {
        use std::fmt::Write as _;
        let mut signature = String::from("sha256=");
        for byte in hmac::sign(key, body).as_ref() {
            write!(&mut signature, "{byte:02x}").unwrap();
        }
        Headers {
            delivery_id: DELIVERY.into(),
            event: event.into(),
            signature,
        }
    }

    fn issue() -> Value {
        json!({
            "action": "opened", "issue": {"number": 7, "title": "not forwarded"},
            "repository": {"id": 14}, "installation": {"id": 25}, "sender": {"login": "agora-bot[bot]"}
        })
    }

    #[test]
    fn webhook_verifies_raw_bytes_before_json_and_checks_both_numeric_ids() {
        let key = key();
        let data = issue();
        let raw = serde_json::to_vec(&data).unwrap();
        let signed = headers(&key, "issues", &raw);
        assert_eq!(
            verify(&[binding()], 17, &key, &signed, b"{", 10),
            Err(Rejected::Signature)
        );
        let malformed = headers(&key, "issues", b"{");
        assert_eq!(
            verify(&[binding()], 17, &key, &malformed, b"{", 10),
            Err(Rejected::Malformed)
        );
        let mut altered = raw.clone();
        altered.push(b' ');
        assert_eq!(
            verify(&[binding()], 17, &key, &signed, &altered, 10),
            Err(Rejected::Signature)
        );
        assert_eq!(
            verify(&[binding()], 18, &key, &signed, &raw, 10),
            Err(Rejected::Binding)
        );
        for wrong in [
            Binding {
                installation_id: 26,
                ..binding()
            },
            Binding {
                repository_id: 15,
                ..binding()
            },
            Binding {
                webhook: false,
                ..binding()
            },
        ] {
            assert_eq!(
                verify(&[wrong], 17, &key, &signed, &raw, 10),
                Err(Rejected::Binding)
            );
        }
        let receipt = verify(&[binding()], 17, &key, &signed, &raw, 10)
            .unwrap()
            .unwrap();
        assert_eq!(receipt.delivery_id, DELIVERY);
        assert_eq!(
            receipt.body_sha256,
            digest::digest(&digest::SHA256, &raw).as_ref()
        );
        let fact = receipt.fact.unwrap();
        assert_eq!(fact.actor_login, "agora-bot[bot]");
        assert_eq!(
            fact.subject,
            Some(Subject::Item(GitHubItemDelivery {
                kind: Kind::Issue.into(),
                number: 7,
                action: Action::Opened.into(),
            }))
        );
    }

    #[test]
    fn webhook_only_confirms_a_non_deleted_provider_ref_and_object() {
        let key = key();
        let mut data = json!({
            "ref": "refs/heads/main", "after": SHA, "deleted": false,
            "repository": {"id": 14}, "installation": {"id": 25}
        });
        let decode = |data: &Value| {
            let raw = serde_json::to_vec(data).unwrap();
            verify(
                &[binding()],
                17,
                &key,
                &headers(&key, "push", &raw),
                &raw,
                10,
            )
        };
        let observed = decode(&data).unwrap().unwrap();
        assert_eq!(
            observed.fact.unwrap().subject,
            Some(Subject::Push(GitHubPushDelivery {
                full_ref: "refs/heads/main".into(),
                object_id: SHA.into(),
            }))
        );
        data["deleted"] = true.into();
        assert_eq!(decode(&data).unwrap(), None);
        data["deleted"] = false.into();
        data["after"] = "0".repeat(40).into();
        assert_eq!(decode(&data), Err(Rejected::Malformed));
        data["after"] = SHA.into();
        data["ref"] = "refs/heads/../local".into();
        assert_eq!(decode(&data), Err(Rejected::Malformed));
    }

    #[test]
    #[ignore = "local durable write measurement"]
    fn webhook_inbox_at_capacity_measurement() {
        let dir = std::env::temp_dir().join(format!("agora-webhook-bench-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let receipt = |index: usize, received_at_ms| GitHubDeliveryObserved {
            project_id: "id:github.com/example-organization/example-repository".into(),
            repository_id: 14,
            installation_id: 25,
            delivery_id: format!("01234567-89ab-cdef-0123-{index:012x}"),
            body_sha256: digest::digest(&digest::SHA256, &index.to_le_bytes())
                .as_ref()
                .to_vec(),
            fact: Some(GitHubDeliveryFact {
                received_at_ms,
                actor_login: "fixture-bot[bot]".into(),
                subject: Some(if index.is_multiple_of(2) {
                    Subject::Item(GitHubItemDelivery {
                        kind: Kind::Issue.into(),
                        number: 7,
                        action: Action::Opened.into(),
                    })
                } else {
                    Subject::Push(GitHubPushDelivery {
                        full_ref: "refs/heads/fixture/example-repository/measurement".into(),
                        object_id: SHA.into(),
                    })
                }),
            }),
        };
        let fixtures = (0..MAX_RECEIPTS).map(|index| (receipt(index, index as u64 + 1), true));
        let file_bytes = write_legacy_fixture(&dir, fixtures).unwrap();
        let mut inbox = Inbox::open(&dir).unwrap();
        let mut enqueues = Vec::new();
        let mut cycles = Vec::new();
        let start = Instant::now();
        for index in 0..80 {
            let at = start + Duration::from_millis(index as u64 * 5);
            thread::sleep(at.saturating_duration_since(Instant::now()));
            let now = RETENTION_MS + index as u64 + 2;
            let delivery = receipt(MAX_RECEIPTS + index, now);
            let one = Instant::now();
            inbox.enqueue(delivery, now).unwrap();
            enqueues.push(one.elapsed());
            assert!(inbox.forward_one(|_| Ok(())).unwrap());
            cycles.push(one.elapsed());
            assert_eq!(inbox.len(), MAX_RECEIPTS);
        }
        let elapsed = start.elapsed();
        enqueues.sort();
        cycles.sort();
        eprintln!(
            "2048 receipts, {file_bytes} initial bytes, 80 deliveries, offered 200/s, completed {:.1}/s; enqueue p50/p95 {:.2?}/{:.2?}; enqueue+forward p50/p95 {:.2?}/{:.2?}",
            80.0 / elapsed.as_secs_f64(), enqueues[40], enqueues[75], cycles[40], cycles[75],
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn webhook_inbox_migration_keeps_pending_and_forwarded_receipts() {
        let dir =
            std::env::temp_dir().join(format!("agora-webhook-migrate-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let key = key();
        let raw = serde_json::to_vec(&issue()).unwrap();
        let pending = verify(
            &[binding()],
            17,
            &key,
            &headers(&key, "issues", &raw),
            &raw,
            10,
        )
        .unwrap()
        .unwrap();
        let mut delivered = pending.clone();
        delivered.delivery_id = "01234567-89ab-cdef-0123-456789abcdee".into();
        delivered.body_sha256 = vec![0; 32];
        write_legacy_fixture(
            &dir,
            [(pending.clone(), false), (delivered.clone(), true)].into_iter(),
        )
        .unwrap();

        let mut inbox = Inbox::open(&dir).unwrap();
        assert_eq!(inbox.len(), 2);
        inbox.enqueue(delivered, 11).unwrap();
        assert_eq!(inbox.len(), 2);
        assert!(inbox
            .forward_one(|receipt| {
                assert_eq!(receipt, pending);
                Ok(())
            })
            .unwrap());
        drop(inbox);
        let mut inbox = Inbox::open(&dir).unwrap();
        assert!(!inbox
            .forward_one(|_| panic!("forwarded before restart"))
            .unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn webhook_inbox_recovers_and_deduplicates_before_forwarding() {
        let dir = std::env::temp_dir().join(format!("agora-webhook-inbox-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let key = key();
        let raw = serde_json::to_vec(&issue()).unwrap();
        let receipt = verify(
            &[binding()],
            17,
            &key,
            &headers(&key, "issues", &raw),
            &raw,
            10,
        )
        .unwrap()
        .unwrap();
        let mut inbox = Inbox::open(&dir).unwrap();
        inbox.enqueue(receipt.clone(), 10).unwrap();
        drop(inbox);
        let mut inbox = Inbox::open(&dir).unwrap();
        inbox.enqueue(receipt.clone(), 11).unwrap();
        let mut same_body = receipt.clone();
        same_body.delivery_id = "01234567-89ab-cdef-0123-456789abcdee".into();
        inbox.enqueue(same_body, 12).unwrap();
        assert!(inbox
            .forward_one(|_| Err(io::Error::from(io::ErrorKind::StorageFull)))
            .is_err());
        assert!(inbox
            .forward_one(|forwarded| {
                assert_eq!(forwarded, receipt);
                Ok(())
            })
            .unwrap());
        drop(inbox);
        let mut inbox = Inbox::open(&dir).unwrap();
        assert!(!inbox.forward_one(|_| panic!("already forwarded")).unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A test's bound on a read that waits for the receiver's answer: never what the test judges (a loaded machine can run the receiver
    /// seconds late, t-6564), only a stop for a receiver that never answers.
    const ANSWER_WAIT: Duration = Duration::from_secs(60);

    /// The slow connection's handler waits for its body up to the request window: the fast delivery is answered while the slow one
    /// is still unanswered, so it never waited behind it. Judged by that order, not by a time.
    #[test]
    fn webhook_slow_connection_does_not_delay_a_delivery() {
        let dir =
            std::env::temp_dir().join(format!("agora-webhook-concurrent-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let sink = EventSink::open(&dir.join("events"), "fixture").unwrap();
        let receiver = Arc::new(test_receiver(Inbox::open(&dir).unwrap()));
        let stop = AtomicBool::new(false);
        thread::scope(|scope| {
            let worker = scope.spawn(|| receiver.serve(&listener, &sink, &stop));
            let guard = StopOnDrop(&stop);
            let connect = || {
                let stream = TcpStream::connect(address).unwrap();
                stream.set_read_timeout(Some(ANSWER_WAIT)).unwrap();
                stream
            };
            let raw = serde_json::to_vec(&issue()).unwrap();
            let headers = headers(&key(), "issues", &raw);
            let header = format!(
                "POST /github/webhook/17 HTTP/1.1\r\nHost: hooks.example.test\r\nContent-Length: {}\r\nX-GitHub-Event: {}\r\nX-GitHub-Delivery: {}\r\nX-Hub-Signature-256: {}\r\n\r\n",
                raw.len(), headers.event, headers.delivery_id, headers.signature,
            );
            let mut slow = connect();
            slow.write_all(header.as_bytes()).unwrap();
            let mut fast = connect();
            fast.write_all(header.as_bytes()).unwrap();
            fast.write_all(&raw).unwrap();
            let mut response = String::new();
            fast.read_to_string(&mut response).unwrap();
            assert!(response.starts_with("HTTP/1.1 204 "), "{response}");
            assert_eq!(receiver.inbox.lock().unwrap().len(), 1);
            slow.set_nonblocking(true).unwrap();
            let mut byte = [0u8; 1];
            assert_eq!(
                slow.read(&mut byte).map_err(|e| e.kind()),
                Err(io::ErrorKind::WouldBlock),
                "the slow connection is still waiting for its body, unanswered"
            );
            drop(slow);

            let mut headers_only = connect();
            headers_only
                .write_all(b"POST /github/webhook/17 HTTP/1.1\r\n")
                .unwrap();
            response.clear();
            headers_only.read_to_string(&mut response).unwrap();
            assert!(response.starts_with("HTTP/1.1 408 "), "{response}");
            drop(guard);
            worker.join().unwrap();
        });
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn signed_issue_request(number: u32) -> (String, Vec<u8>) {
        let mut payload = issue();
        payload["issue"]["number"] = number.into();
        let body = serde_json::to_vec(&payload).unwrap();
        let signed = headers(&key(), "issues", &body);
        let header = format!(
            "POST /github/webhook/17 HTTP/1.1\r\nHost: hooks.example.test\r\nContent-Length: {}\r\nX-GitHub-Event: {}\r\nX-GitHub-Delivery: 01234567-89ab-cdef-0123-{number:012x}\r\nX-Hub-Signature-256: {}\r\n\r\n",
            body.len(), signed.event, signed.signature,
        );
        (header, body)
    }

    fn test_receiver(inbox: Inbox) -> Receiver {
        Receiver {
            bindings: vec![binding()],
            host: "hooks.example.test".into(),
            keys: BTreeMap::from([(17, key())]),
            inbox: Mutex::new(inbox),
        }
    }

    struct StopOnDrop<'a>(&'a AtomicBool);

    impl Drop for StopOnDrop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    #[test]
    fn webhook_queues_a_fifth_delivery_when_four_workers_are_busy() {
        let dir = std::env::temp_dir().join(format!("agora-webhook-burst-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let sink = EventSink::open(&dir.join("events"), "fixture").unwrap();
        let receiver = Arc::new(test_receiver(Inbox::open(&dir).unwrap()));
        let stop = AtomicBool::new(false);
        thread::scope(|scope| {
            let worker = scope.spawn(|| receiver.serve(&listener, &sink, &stop));
            let guard = StopOnDrop(&stop);
            let mut in_flight = Vec::new();
            for number in 1..=MAX_CONNECTIONS as u32 + 1 {
                let mut stream = TcpStream::connect(address).unwrap();
                stream.set_read_timeout(Some(ANSWER_WAIT)).unwrap();
                let (header, body) = signed_issue_request(number);
                stream.write_all(header.as_bytes()).unwrap();
                in_flight.push((stream, body));
            }
            // Let the receiver see the complete headers while all bodies are still pending.
            thread::sleep(ACCEPT_POLL * 6);
            for (stream, body) in &mut in_flight {
                stream.write_all(body).unwrap();
            }
            for (mut stream, _) in in_flight {
                let mut response = String::new();
                stream.read_to_string(&mut response).unwrap();
                assert!(response.starts_with("HTTP/1.1 204 "), "{response}");
            }
            drop(guard);
            worker.join().unwrap();
        });
        assert_eq!(Inbox::open(&dir).unwrap().len(), MAX_CONNECTIONS + 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn webhook_full_inbox_returns_service_unavailable() {
        let dir = std::env::temp_dir().join(format!("agora-webhook-full-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let receiver = test_receiver(Inbox::full_of_pending_fixtures(&dir));
        let (header, body) = signed_issue_request(1);
        stream.write_all(header.as_bytes()).unwrap();
        stream.write_all(&body).unwrap();
        let (accepted, _) = listener.accept().unwrap();
        receiver.handle(accepted, Instant::now());
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 503 "), "{response}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn webhook_http_parser_rejects_wrong_host_ambiguous_length_and_excess_body() {
        let req = |host, extra: &str, length| {
            format!(
            "POST /github/webhook/17 HTTP/1.1\r\nHost: {host}\r\nContent-Length: {length}\r\nX-GitHub-Event: issues\r\nX-GitHub-Delivery: {DELIVERY}\r\nX-Hub-Signature-256: sha256=a\r\n{extra}\r\n"
        )
        };
        let parse = |raw: String| {
            parse_header(raw.as_bytes(), "hooks.example.test")
                .map(|header| header.map(|h| h.app_id))
        };
        assert_eq!(parse(req("hooks.example.test", "", 4)), Ok(Some(17)));
        assert_eq!(
            parse(req("other.example.test", "", 4)),
            Err("403 Forbidden")
        );
        assert_eq!(
            parse(req("hooks.example.test", "Content-Length: 4\r\n", 4)),
            Err("400 Bad Request")
        );
        assert_eq!(
            parse(req(
                "hooks.example.test",
                "Transfer-Encoding: chunked\r\n",
                4
            )),
            Err("400 Bad Request")
        );
        assert_eq!(
            parse(req("hooks.example.test", "", MAX_BODY_BYTES + 1)),
            Err("413 Content Too Large")
        );
    }
}
