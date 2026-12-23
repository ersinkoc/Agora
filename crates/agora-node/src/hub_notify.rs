//! ADR-0086 step 3 (`docs/design/hub-takeover.md`, "How the old hub learns"): a node that follows a takeover's epoch tells the old hub,
//! so a hub still running somewhere (back, or on the other side of a partition) steps down and hands the record to the machines still on
//! it. The node pins only the new CA, so the old hub's certificate is trusted here, and only here: the **proof-only** connection dials
//! the old record's addresses (and the link's own URL) with the CA set aside at the takeover (`ca.pem.before-<epoch>`), sends its `Hello`
//! with the record, reads at most one frame (the `Welcome`, or the close) for [`READ_WITHIN`], and closes. Nothing else is sent on it
//! (no `Resume`, no event, no answer to a command), and nothing it says is kept: an old hub that lies about its epoch gains nothing.
//! Nothing here is on an agent's path.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_protocol::frame::{kinds, STREAM_CONTROL};
use agora_protocol::v1::{Hello, HubRecord, Role};
use agora_protocol::ws::TransportError;
use agora_protocol::Frame;
use prost::Message;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};

/// How long the one frame after the `Hello` is waited for, and the TCP and TLS steps each.
pub const READ_WITHIN: Duration = Duration::from_secs(5);
/// Minimum interval after an answer or a peer that did not prove its identity.
pub const EVERY: Duration = Duration::from_secs(3600);
/// How long after the takeover the CA before is kept for this (then deleted): the span the new hub takes the old certificates for.
pub const KEEP_FOR: Duration = Duration::from_secs(90 * 24 * 3600);
/// `<data>/hub-notify-done-<epoch>`: the old hub of that epoch's takeover answered (stepped down) or refused this node's certificate:
/// no more tries.
pub const DONE_FILE: &str = "hub-notify-done";

/// How one proof-only connection ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The old hub closed with `hub.superseded`: it stepped down (now or before). Done.
    Superseded,
    /// The TLS handshake was refused over this node's certificate (a hub that never knew it, or after this node renewed): done.
    CertificateRefused,
    /// It answered something else (a `Welcome`, another close): sent, nothing more to do there now.
    Answered,
    /// No TCP connection was established.
    NoConnection,
    /// TLS verified the old hub, but it timed out during the WebSocket handshake or before its first reply.
    NoAnswer,
    /// Invalid local inputs, or failure after reaching a peer (including a different TLS server).
    Unreachable,
}

/// The connector of the proof-only connection: it trusts `before_ca_pem` (the CA set aside at the takeover) and nothing else, and
/// presents this node's certificate. A function of its own, never the serving dial's.
fn proof_connector(
    before_ca_pem: &str,
    cert_pem: &str,
    key_pem: &str,
) -> Option<tokio_rustls::TlsConnector> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut roots = rustls::RootCertStore::empty();
    for c in CertificateDer::pem_slice_iter(before_ca_pem.as_bytes()) {
        roots.add(c.ok()?).ok()?;
    }
    let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(cert_pem.as_bytes())
        .collect::<Result<_, _>>()
        .ok()?;
    let key = PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).ok()?;
    let cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .ok()?
        .with_root_certificates(roots)
        .with_client_auth_cert(chain, key)
        .ok()?;
    Some(tokio_rustls::TlsConnector::from(Arc::new(cfg)))
}

/// Whether a failure says the peer refused this node's certificate.
fn certificate_refused(e: &str) -> bool {
    [
        "BadCertificate",
        "UnknownCA",
        "UnknownCa",
        "CertificateUnknown",
        "CertificateRequired",
        "AccessDenied",
    ]
    .iter()
    .any(|m| e.contains(m))
}

/// One proof-only connection to `url` (`wss://host:port`): TLS against `before_ca_pem` with the certificate's name checked as usual,
/// this node's `Hello` with `record`, one frame read, then the end.
pub async fn notify_once(
    url: &str,
    before_ca_pem: &str,
    cert_pem: &str,
    key_pem: &str,
    record: &HubRecord,
) -> Outcome {
    // The link's own parse (t-966): the TLS name is the bare address, a scoped address is dialled with its zone.
    let Ok((true, host, host_port)) = crate::uplink_client::split_url(url) else {
        return Outcome::Unreachable;
    };
    let (Some(connector), Ok(name)) = (
        proof_connector(before_ca_pem, cert_pem, key_pem),
        ServerName::try_from(host),
    ) else {
        return Outcome::Unreachable;
    };
    // As every other dial of the hub (`connect_hub_tcp`): the addresses of a name on this machine are tried at once, each for at most
    // `LOOPBACK_ATTEMPT`. Resolver order (`::1` first) cost every proof-only attempt about two seconds on Windows, where a refused
    // connection to `::1` is retried that long before `127.0.0.1` is tried (measured on WHITE).
    let tcp = match tokio::time::timeout(
        READ_WITHIN,
        crate::uplink_client::connect_hub_tcp(host_port.as_str()),
    )
    .await
    {
        Ok(Ok(t)) => t,
        _ => return Outcome::NoConnection,
    };
    let tls = match tokio::time::timeout(READ_WITHIN, connector.connect(name, tcp)).await {
        Ok(Ok(t)) => t,
        Ok(Err(e)) if certificate_refused(&format!("{e:?}")) => return Outcome::CertificateRefused,
        _ => return Outcome::Unreachable,
    };
    let mut conn = match tokio::time::timeout(READ_WITHIN, agora_protocol::ws::connect(tls, url))
        .await
    {
        Ok(Ok(c)) => c,
        Err(_) => return Outcome::NoAnswer,
        Ok(Err(e)) if certificate_refused(&format!("{e:?}")) => return Outcome::CertificateRefused,
        _ => return Outcome::Unreachable,
    };
    let hello = Hello {
        role: Role::Node as i32,
        protocol_generations: vec![1],
        capabilities: vec![crate::hub_record::CAPABILITY.into()],
        build: env!("CARGO_PKG_VERSION").into(),
        locale: None,
        known_hub_epoch: record.epoch,
        hub_record: Some(record.clone()),
    };
    let sent = conn
        .send(&Frame {
            stream_id: STREAM_CONTROL,
            kind: kinds::HELLO,
            seq: None,
            payload: hello.encode_to_vec(),
        })
        .await;
    if let Err(e) = sent {
        return if certificate_refused(&format!("{e:?}")) {
            Outcome::CertificateRefused
        } else {
            Outcome::Unreachable
        };
    }
    // At most one frame, then the end, whatever it says: nothing more is sent and nothing is kept.
    let outcome = match tokio::time::timeout(READ_WITHIN, conn.recv()).await {
        Ok(Err(TransportError::Refused(code)))
            if code == agora_protocol::ErrorCode::HubSuperseded.as_str() =>
        {
            Outcome::Superseded
        }
        Ok(Err(e)) if certificate_refused(&format!("{e:?}")) => Outcome::CertificateRefused,
        Ok(_) => Outcome::Answered,
        Err(_) => Outcome::NoAnswer,
    };
    let _ = tokio::time::timeout(Duration::from_secs(1), conn.close()).await;
    outcome
}

/// The addresses the proof-only notify dials: the record before the takeover's, then the link folder's own address from before it
/// (`url.before-<epoch>`, kept across a restart), then the link's URL this process started with (each once).
pub fn targets(
    link_url: &str,
    before: Option<&HubRecord>,
    previous_url: Option<&str>,
) -> Vec<String> {
    let mut out: Vec<String> = before
        .map(|r| {
            r.addresses
                .iter()
                .map(|a| format!("wss://{}", agora_protocol::dial::url_authority(a)))
                .collect()
        })
        .unwrap_or_default();
    for url in previous_url.into_iter().chain(std::iter::once(link_url)) {
        if url.starts_with("wss://") && !out.iter().any(|u| u == url) {
            out.push(url.to_string());
        }
    }
    out
}

/// Whether the notify for epoch `epoch` is done (the old hub answered `hub.superseded` or refused this node's certificate).
pub fn done(dir: &std::path::Path, epoch: u64) -> bool {
    dir.join(format!("{DONE_FILE}-{epoch}")).exists()
}

/// Marks the notify for epoch `epoch` done.
pub fn mark_done(dir: &std::path::Path, epoch: u64) {
    let _ = agora_platform::write_private(&dir.join(format!("{DONE_FILE}-{epoch}")), b"");
}

/// Whether two PEM texts hold the same certificate: the same characters once spaces and line ends are dropped (PEM's base64 ignores
/// them). An empty text is never the same as anything.
fn same_pem(a: &str, b: &str) -> bool {
    let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let (a, b) = (bare(a), bare(b));
    !a.is_empty() && a == b
}

/// Per-address state on this link. Keep the start time for the partition drill's timing trace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub started: Instant,
    delay: Duration,
}

impl Attempt {
    fn after(started: Instant, previous: Option<&Self>, outcome: &Outcome) -> Self {
        let delay = match outcome {
            Outcome::NoConnection | Outcome::NoAnswer => previous
                .filter(|p| p.delay < EVERY)
                .map_or(Duration::from_secs(60), |p| {
                    (p.delay * 2).min(Duration::from_secs(300))
                }),
            _ => EVERY,
        };
        Self { started, delay }
    }

    fn due(&self, now: Instant) -> bool {
        now.duration_since(self.started) >= self.delay
    }
}

/// Spread retries across nodes without delaying the first proof. One delay per pass, not per address.
fn spread(certificate: &str) -> Duration {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    certificate.hash(&mut hash);
    Duration::from_millis(hash.finish() % 4000)
}

/// One pass of the notify on the uplink's runtime: while this node follows a takeover's
/// epoch, has the CA before and is not done, each address due is tried once. The CA before is deleted [`KEEP_FOR`] after it was set
/// aside (logged). `last` keeps when each address was last tried. Returns each address tried in this pass with how it ended (for a
/// test that must say why a pass did not finish).
pub async fn pass(
    link: &crate::uplink_client::HubLink,
    last: &mut std::collections::HashMap<String, Attempt>,
) -> Vec<(String, Outcome)> {
    let mut tried = Vec::new();
    let (Some(dir), Some(certs)) = (link.state_dir.as_ref(), link.certs.as_ref()) else {
        return tried;
    };
    let Some(record) = crate::hub_record::read(dir) else {
        return tried;
    };
    if record.epoch < 2 || done(dir, record.epoch) {
        return tried;
    }
    let (before_ca, since) = {
        let c = Arc::clone(certs);
        let epoch = record.epoch;
        match tokio::task::spawn_blocking(move || c.previous_ca(epoch)).await {
            Ok(Some(p)) => p,
            _ => return tried,
        }
    };
    // t-2260's leftover: a "CA before" that is this epoch's own CA was written over the real one by a second pin before that fix. It
    // never verifies the old hub, so it goes now, as at the end of its 90 days, instead of failing every hour until then.
    let own = same_pem(&before_ca, &record.ca_cert_pem);
    if own {
        crate::log_line!(
            "hub record: the certificate authority kept from before epoch {} is that epoch's own, so the old hub cannot be told; no longer kept",
            record.epoch
        );
    }
    if own || since.elapsed().is_ok_and(|e| e >= KEEP_FOR) {
        let c = Arc::clone(certs);
        let epoch = record.epoch;
        let _ = tokio::task::spawn_blocking(move || c.drop_previous_ca(epoch)).await;
        return tried;
    }
    let before = crate::hub_record::read_before(dir);
    let previous_url = {
        let c = Arc::clone(certs);
        let epoch = record.epoch;
        tokio::task::spawn_blocking(move || c.previous_url(epoch))
            .await
            .ok()
            .flatten()
    };
    let (cert_pem, key_pem) = {
        let c = Arc::clone(certs);
        tokio::task::spawn_blocking(move || c.current())
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| (link.cert_pem.clone(), link.key_pem.clone()))
    };
    let mut spread_retry = true;
    for url in targets(&link.url, before.as_ref(), previous_url.as_deref()) {
        let previous = last.get(&url).copied();
        if let Some(attempt) = previous {
            if !attempt.due(Instant::now()) {
                continue;
            }
            if spread_retry {
                tokio::time::sleep(spread(&cert_pem)).await;
                spread_retry = false;
            }
        }
        let started = Instant::now();
        let outcome = notify_once(&url, &before_ca, &cert_pem, &key_pem, &record).await;
        last.insert(
            url.clone(),
            Attempt::after(started, previous.as_ref(), &outcome),
        );
        let finished = matches!(outcome, Outcome::Superseded | Outcome::CertificateRefused);
        if finished {
            crate::log_line!(
                "hub record: the hub before epoch {} at {url} knows of the takeover now (or does not know this machine)",
                record.epoch
            );
            mark_done(dir, record.epoch);
        }
        tried.push((url, outcome));
        if finished {
            return tried;
        }
    }
    tried
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod tests {
    use super::*;
    use rcgen::{
        BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose,
        IsCa, Issuer, KeyPair, KeyUsagePurpose,
    };

    /// A CA: its PEM and what signs with it.
    pub(crate) struct TestCa {
        pub pem: String,
        key: KeyPair,
        params: CertificateParams,
    }

    #[test]
    fn retry_intervals_are_one_two_four_then_five_minutes() {
        let mut now = Instant::now();
        let mut previous = None;
        for seconds in [60, 120, 240, 300, 300] {
            let attempt = Attempt::after(now, previous.as_ref(), &Outcome::NoConnection);
            now += Duration::from_secs(seconds);
            assert!(!attempt.due(now - Duration::from_millis(1)));
            assert!(attempt.due(now));
            previous = Some(attempt);
        }
        for outcome in [Outcome::Unreachable, Outcome::Answered] {
            let slow = Attempt::after(now, previous.as_ref(), &outcome);
            assert!(!slow.due(now + Duration::from_secs(3599)));
            assert!(slow.due(now + EVERY));
            let fresh = Attempt::after(now + EVERY, Some(&slow), &Outcome::NoConnection);
            assert!(fresh.due(now + EVERY + Duration::from_secs(60)));
        }
    }

    pub(crate) fn test_ca(name: &str) -> TestCa {
        let key = KeyPair::generate().unwrap();
        let mut p = CertificateParams::default();
        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, name);
        p.distinguished_name = dn;
        p.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        p.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        let pem = p.self_signed(&key).unwrap().pem();
        TestCa {
            pem,
            key,
            params: p,
        }
    }

    /// A certificate from `ca`: a server's for `localhost`, or a client's (a node's); its PEM and key.
    pub(crate) fn leaf(ca: &TestCa, server: bool) -> (String, String) {
        let key = KeyPair::generate().unwrap();
        let mut p = if server {
            CertificateParams::new(vec!["localhost".to_string()]).unwrap()
        } else {
            CertificateParams::default()
        };
        p.extended_key_usages = vec![if server {
            ExtendedKeyUsagePurpose::ServerAuth
        } else {
            ExtendedKeyUsagePurpose::ClientAuth
        }];
        let issuer = Issuer::new(ca.params.clone(), &ca.key);
        (
            p.signed_by(&key, &issuer).unwrap().pem(),
            key.serialize_pem(),
        )
    }

    /// A fake old hub on loopback with `ca`'s server certificate, taking client certificates of `ca`: it reads the first frame, then
    /// does `then` (answer a `Welcome` claiming `welcome_epoch`, or close with `close`), then records every frame after, until the end.
    pub(crate) fn old_hub(
        ca: &TestCa,
        welcome_epoch: Option<u64>,
        close: Option<&'static str>,
    ) -> (String, tokio::task::JoinHandle<Vec<Frame>>) {
        old_hub_on(
            ca,
            welcome_epoch,
            close,
            std::net::TcpListener::bind("127.0.0.1:0").unwrap(),
        )
    }

    fn old_hub_on(
        ca: &TestCa,
        welcome_epoch: Option<u64>,
        close: Option<&'static str>,
        l: std::net::TcpListener,
    ) -> (String, tokio::task::JoinHandle<Vec<Frame>>) {
        let (cert, key) = leaf(ca, true);
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut roots = rustls::RootCertStore::empty();
        roots
            .add(
                CertificateDer::pem_slice_iter(ca.pem.as_bytes())
                    .next()
                    .unwrap()
                    .unwrap(),
            )
            .unwrap();
        let verifier = rustls::server::WebPkiClientVerifier::builder_with_provider(
            Arc::new(roots),
            Arc::clone(&provider),
        )
        .build()
        .unwrap();
        let cfg = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_client_cert_verifier(verifier)
            .with_single_cert(
                CertificateDer::pem_slice_iter(cert.as_bytes())
                    .collect::<Result<_, _>>()
                    .unwrap(),
                PrivateKeyDer::from_pem_slice(key.as_bytes()).unwrap(),
            )
            .unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
        l.set_nonblocking(true).unwrap();
        let port = l.local_addr().unwrap().port();
        let task = tokio::spawn(async move {
            let l = tokio::net::TcpListener::from_std(l).unwrap();
            // Preview can probe the ports of tests run inside an agent. Like the real hub,
            // keep listening after a failed handshake until the test client authenticates.
            let tls = tokio::time::timeout(READ_WITHIN * 2, async {
                loop {
                    let (tcp, _) = l.accept().await.unwrap();
                    if let Ok(tls) = acceptor.accept(tcp).await {
                        break tls;
                    }
                }
            })
            .await
            .expect("no authenticated test client");
            let mut c = agora_protocol::ws::accept(tls).await.unwrap();
            let mut seen = Vec::new();
            if let Ok(Some(f)) = c.recv().await {
                seen.push(f);
            }
            if let Some(code) = close {
                c.close_with(code).await;
                return seen;
            }
            if let Some(epoch) = welcome_epoch {
                let w = agora_protocol::v1::Welcome {
                    chosen_generation: 1,
                    hub_epoch: epoch,
                    ..Default::default()
                };
                let _ = c
                    .send(&Frame {
                        stream_id: STREAM_CONTROL,
                        kind: kinds::WELCOME,
                        seq: None,
                        payload: w.encode_to_vec(),
                    })
                    .await;
            }
            while let Ok(Some(f)) = c.recv().await {
                seen.push(f);
            }
            seen
        });
        (format!("wss://localhost:{port}"), task)
    }

    fn record(epoch: u64) -> HubRecord {
        HubRecord {
            group_id: "0123456789abcdef0123456789abcdef".into(),
            epoch,
            serial: 1,
            hub_name: "mac".into(),
            ..Default::default()
        }
    }

    /// An old hub that lies (its `Welcome` claims the epoch the node follows) gets the node's `Hello` with the record and nothing more:
    /// no `Resume`, no event; the connection ends.
    #[tokio::test]
    async fn a_proof_only_connection_sends_its_hello_and_nothing_more_even_to_a_lying_hub() {
        let old = test_ca("old");
        let (cert, key) = leaf(&old, false);
        let (url, hub) = old_hub(&old, Some(2), None);
        let outcome = notify_once(&url, &old.pem, &cert, &key, &record(2)).await;
        assert_eq!(outcome, Outcome::Answered);
        let seen = hub.await.unwrap();
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert_eq!(
            (seen[0].stream_id, seen[0].kind),
            (STREAM_CONTROL, kinds::HELLO)
        );
        let hello = Hello::decode(seen[0].payload.as_slice()).unwrap();
        assert_eq!(hello.known_hub_epoch, 2);
        assert_eq!(hello.hub_record, Some(record(2)));
    }

    /// The old hub stepped down on it: done.
    #[tokio::test]
    async fn an_old_hub_that_steps_down_on_the_proof_ends_the_notify() {
        let old = test_ca("old");
        let (cert, key) = leaf(&old, false);
        let (url, hub) = old_hub(&old, None, Some("hub.superseded"));
        assert_eq!(
            notify_once(&url, &old.pem, &cert, &key, &record(2)).await,
            Outcome::Superseded
        );
        hub.await.unwrap();
    }

    /// A node certificate of another CA (the node renewed at the new hub): the old hub refuses it, which ends the notify too.
    #[tokio::test]
    async fn an_old_hub_that_refuses_the_nodes_certificate_ends_the_notify() {
        let (old, new) = (test_ca("old"), test_ca("new"));
        let (cert, key) = leaf(&new, false);
        let (url, hub) = old_hub(&old, Some(2), None);
        assert_eq!(
            notify_once(&url, &old.pem, &cert, &key, &record(2)).await,
            Outcome::CertificateRefused
        );
        // This client never authenticates, so the listener is still waiting.
        hub.abort();
    }

    #[test]
    fn the_notify_dials_the_old_records_addresses_then_the_link() {
        let mut before = record(1);
        before.addresses = vec!["blackview.local:7443".into(), "192.168.1.20:7443".into()];
        assert_eq!(
            targets("wss://blackview.local:7443", Some(&before), None),
            ["wss://blackview.local:7443", "wss://192.168.1.20:7443"]
        );
        assert_eq!(targets("wss://old:1", None, None), ["wss://old:1"]);
        assert!(targets("ws://test:1", None, None).is_empty());
        // t-966: a scoped address of the record (kept and signed as the system writes it) is dialled through its URL form.
        let mut scoped = record(1);
        scoped.addresses = vec!["[fe80::1%2]:7443".into()];
        assert_eq!(
            targets("wss://old:1", Some(&scoped), None),
            ["wss://[fe80::1%252]:7443", "wss://old:1"]
        );
        assert_eq!(scoped.addresses, ["[fe80::1%2]:7443"]);
        // After a restart the link's URL is the new hub's: the folder's address from before the takeover is still dialled.
        assert_eq!(
            targets(
                "wss://mac.local:7443",
                Some(&before),
                Some("wss://10.0.0.5:7443")
            ),
            [
                "wss://blackview.local:7443",
                "wss://192.168.1.20:7443",
                "wss://10.0.0.5:7443",
                "wss://mac.local:7443"
            ]
        );
    }

    /// A link folder for the notify's lifetime tests: the CA before (set aside at `at`), and whether it was dropped.
    struct Before {
        pem: String,
        at: std::time::SystemTime,
        dropped: std::sync::Mutex<bool>,
    }

    impl crate::uplink_client::CertSource for Before {
        fn current(&self) -> Option<(String, String)> {
            None
        }
        fn welcomed(&self, _capabilities: &[String]) {}
        fn accepted(&self, _cert_pem: &str) {}
        fn previous_ca(&self, _epoch: u64) -> Option<(String, std::time::SystemTime)> {
            (!*self.dropped.lock().unwrap()).then(|| (self.pem.clone(), self.at))
        }
        fn drop_previous_ca(&self, _epoch: u64) {
            *self.dropped.lock().unwrap() = true;
        }
    }

    fn link_for(
        dir: &std::path::Path,
        url: &str,
        certs: Arc<Before>,
        cert: &str,
        key: &str,
    ) -> crate::uplink_client::HubLink {
        crate::uplink_client::HubLink {
            shared: None,
            mesh_out: None,
            url: url.into(),
            ca_pem: String::new(),
            cert_pem: cert.into(),
            key_pem: key.into(),
            commands: None,
            grants: None,
            mesh: None,
            devices: None,
            state_dir: Some(dir.to_path_buf()),
            certs: Some(certs),
            spawner: None,
            holder_confined: None,
        }
    }

    #[tokio::test]
    async fn a_hub_back_after_a_refused_connection_gets_the_proof_on_the_first_retry() {
        first_retry("return", false).await;
    }

    #[tokio::test]
    async fn a_verified_but_silent_hub_gets_the_proof_again_on_the_first_retry() {
        first_retry("silent", true).await;
    }

    async fn first_retry(name: &str, silent: bool) {
        let dir = std::env::temp_dir().join(format!("agora-notify-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        agora_platform::write_private_durable(
            &dir.join(crate::hub_record::FILE),
            &record(2).encode_to_vec(),
        )
        .unwrap();
        let old = test_ca("old");
        let (cert, key) = leaf(&old, false);
        let before = Arc::new(Before {
            pem: old.pem.clone(),
            at: std::time::SystemTime::now(),
            dropped: std::sync::Mutex::new(false),
        });
        // Reserve the port without listening. No other test can take it between attempts.
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let url = format!("wss://localhost:{}", socket.local_addr().unwrap().port());
        let link = link_for(&dir, &url, before, &cert, &key);
        let mut last = std::collections::HashMap::new();
        let listener = if silent {
            let listener = socket.listen(8).unwrap().into_std().unwrap();
            let (_, busy) = old_hub_on(&old, None, None, listener.try_clone().unwrap());
            assert_eq!(
                pass(&link, &mut last).await,
                [(url.clone(), Outcome::NoAnswer)]
            );
            assert_eq!(busy.await.unwrap().len(), 1);
            // A local port probe can be waiting ahead of the retry.
            drop(
                tokio::net::TcpStream::connect(listener.local_addr().unwrap())
                    .await
                    .unwrap(),
            );
            listener
        } else {
            assert_eq!(
                pass(&link, &mut last).await,
                [(url.clone(), Outcome::NoConnection)]
            );
            socket.listen(1).unwrap().into_std().unwrap()
        };
        assert!(!done(&dir, 2));
        let (_, hub) = old_hub_on(&old, None, Some("hub.superseded"), listener);
        assert!(pass(&link, &mut last).await.is_empty());
        let retry = last.get_mut(&url).unwrap();
        assert_eq!(retry.delay, Duration::from_secs(60));
        retry.delay = Duration::ZERO;
        assert_eq!(pass(&link, &mut last).await, [(url, Outcome::Superseded)]);
        assert!(done(&dir, 2));
        assert_eq!(hub.await.unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The notify's lifetime: done once the old hub stepped down (no more tries, even later); no immediate retry; the
    /// CA before deleted 90 days after it was set aside, and nothing dialled then.
    #[tokio::test]
    async fn the_notify_stops_when_answered_and_its_ca_goes_after_ninety_days() {
        let dir = std::env::temp_dir().join(format!("agora-notify-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        agora_platform::write_private_durable(
            &dir.join(crate::hub_record::FILE),
            &record(2).encode_to_vec(),
        )
        .unwrap();
        let old = test_ca("old");
        let (cert, key) = leaf(&old, false);
        // Stepped down on the first try: done, and a later pass dials nothing.
        let (url, hub) = old_hub(&old, None, Some("hub.superseded"));
        let certs = Arc::new(Before {
            pem: old.pem.clone(),
            at: std::time::SystemTime::now(),
            dropped: std::sync::Mutex::new(false),
        });
        let link = link_for(&dir, &url, Arc::clone(&certs), &cert, &key);
        let mut last = std::collections::HashMap::new();
        pass(&link, &mut last).await;
        hub.await.unwrap();
        assert!(done(&dir, 2));
        last.clear();
        pass(&link, &mut last).await;
        assert!(last.is_empty(), "nothing dialled once done");
        // Not done, a CA set aside 91 days ago: deleted, nothing dialled.
        let _ = std::fs::remove_file(dir.join(format!("{DONE_FILE}-2")));
        let aged = Arc::new(Before {
            pem: old.pem.clone(),
            at: std::time::SystemTime::now() - Duration::from_secs(91 * 24 * 3600),
            dropped: std::sync::Mutex::new(false),
        });
        let link = link_for(&dir, "wss://localhost:9", Arc::clone(&aged), &cert, &key);
        pass(&link, &mut last).await;
        assert!(*aged.dropped.lock().unwrap());
        assert!(last.is_empty());
        // Unreachable: tried once, not again within the hour.
        let fresh = Arc::new(Before {
            pem: old.pem.clone(),
            at: std::time::SystemTime::now(),
            dropped: std::sync::Mutex::new(false),
        });
        let dead = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let link = link_for(&dir, &format!("wss://localhost:{dead}"), fresh, &cert, &key);
        pass(&link, &mut last).await;
        let tried = last.clone();
        assert_eq!(tried.len(), 1);
        pass(&link, &mut last).await;
        assert_eq!(last, tried);
        assert!(!done(&dir, 2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-2260's leftover: before its fix a node that pinned a takeover's record twice wrote the new CA over the CA before. That "CA
    /// before" is the epoch's own CA, which never verifies the old hub: it is dropped at once (logged), and nothing is dialled with it,
    /// instead of failing every hour for 90 days.
    #[tokio::test]
    async fn a_ca_before_that_is_the_records_own_is_dropped_and_never_dialled() {
        let dir = std::env::temp_dir().join(format!("agora-notify-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let new = test_ca("new");
        let mut r = record(2);
        r.ca_cert_pem = new.pem.clone();
        agora_platform::write_private_durable(
            &dir.join(crate::hub_record::FILE),
            &r.encode_to_vec(),
        )
        .unwrap();
        let (cert, key) = leaf(&new, false);
        let overwritten = Arc::new(Before {
            // The same certificate with other line ends and a trailing newline is still the record's own.
            pem: format!("{}\r\n", new.pem.replace('\n', "\r\n")),
            at: std::time::SystemTime::now(),
            dropped: std::sync::Mutex::new(false),
        });
        let dead = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let link = link_for(
            &dir,
            &format!("wss://localhost:{dead}"),
            Arc::clone(&overwritten),
            &cert,
            &key,
        );
        let mut last = std::collections::HashMap::new();
        let tried = pass(&link, &mut last).await;
        assert!(tried.is_empty(), "{tried:?}");
        assert!(last.is_empty(), "nothing dialled");
        assert!(*overwritten.dropped.lock().unwrap(), "dropped");
        assert!(!done(&dir, 2));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
