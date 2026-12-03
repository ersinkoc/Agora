//! ADR-0086 step 3 (`docs/design/hub-takeover.md` section 2, ii and iii): a machine whose hub has not answered for a while finds where
//! its Agora's hub serves now. It asks the LAN with `AGORA-FIND1` (the finder is the program's, [`set_finder`]: the discovery code
//! lives with the hub's), then fetches the record from each hub that answered over TLS it does not trust yet
//! (`GET /.well-known/agora/hub-record/<nonce>/<tag>`, both tagged with the group key), and offers it to itself as the hub would
//! ([`crate::hub_record::offer`]): only a record the owner's own device signed is kept, and a takeover's moves the pin. Nothing here is
//! on an agent's path.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use agora_protocol::v1::HubRecord;
use prost::Message;

/// Where the hubs of a group answer `AGORA-FIND1` now: `host:port` of each, given the group id and the epoch this machine follows.
pub type Finder = Box<dyn Fn(&str, u64) -> Vec<String> + Send + Sync>;

static FINDER: OnceLock<Finder> = OnceLock::new();

/// Sets the finder once (the program that runs the node does, with the hub crate's discovery). Unset: a machine does not look.
pub fn set_finder(finder: Finder) {
    let _ = FINDER.set(finder);
}

/// How long a machine's hub must have been unreachable before it looks, and the longest wait between two looks (the wait doubles).
pub const LOOK_AFTER: Duration = Duration::from_secs(60);
pub const LOOK_EVERY_MAX: Duration = Duration::from_secs(600);
/// The largest record answer read.
const MAX_ANSWER: usize = 128 * 1024;

/// A verifier that takes any certificate: the record fetched over it authenticates itself (the owner's signature), and nothing else
/// is read or sent on that connection.
#[derive(Debug)]
struct AnyCertificate(Arc<rustls::crypto::CryptoProvider>);

impl rustls::client::danger::ServerCertVerifier for AnyCertificate {
    fn verify_server_cert(
        &self,
        _end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// The record path for `group_id`: a fresh nonce and its tag under the group key.
fn record_path(group_id: &str) -> Option<String> {
    let key = agora_protocol::hub_record::group_key(group_id)?;
    let mut nonce = [0u8; agora_protocol::hub_record::NONCE_LEN];
    getrandom::getrandom(&mut nonce).ok()?;
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &key);
    let tag: [u8; 32] = ring::hmac::sign(
        &key,
        &agora_protocol::hub_record::record_tag_message(&nonce),
    )
    .as_ref()
    .try_into()
    .ok()?;
    Some(agora_protocol::hub_record::record_path(&nonce, &tag))
}

/// Fetches the record of `group_id` from the hub at `host_port` (`GET` on its `wss://` port, TLS not trusted), within `wait` for each
/// step. `None` for anything but a 200 answer whose body is a record.
pub fn fetch_record(host_port: &str, group_id: &str, wait: Duration) -> Option<HubRecord> {
    let path = record_path(group_id)?;
    let addr: SocketAddr = host_port.to_socket_addrs().ok()?.next()?;
    let tcp = TcpStream::connect_timeout(&addr, wait).ok()?;
    tcp.set_read_timeout(Some(wait)).ok()?;
    tcp.set_write_timeout(Some(wait)).ok()?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()
        .ok()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnyCertificate(provider)))
        .with_no_client_auth();
    let host = host_port
        .rsplit_once(':')
        .map_or(host_port, |(h, _)| h)
        .trim_start_matches('[')
        .trim_end_matches(']');
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).ok()?;
    let conn = rustls::ClientConnection::new(Arc::new(config), name).ok()?;
    let mut tls = rustls::StreamOwned::new(conn, tcp);
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n\r\n");
    tls.write_all(request.as_bytes()).ok()?;
    let mut answer = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match tls.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                answer.extend_from_slice(&chunk[..n]);
                if answer.len() > MAX_ANSWER {
                    return None;
                }
            }
            // The hub closes after its answer; a TLS end without close_notify is read as the end too.
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    let head_end = answer.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&answer[..head_end]).ok()?;
    if !head.starts_with("HTTP/1.1 200 ") {
        return None;
    }
    HubRecord::decode(&answer[head_end + 4..]).ok()
}

/// One look: asks the finder where the hubs of this machine's group answer now, fetches each one's record and offers it to this
/// machine. Returns whether a newer record was kept (the next dial uses it). Blocks the calling thread.
pub fn look(
    place: &crate::hub_record::Place,
    devices: &crate::device_trust::DeviceTrust,
    now_ms: u64,
) -> bool {
    let Some(finder) = FINDER.get() else {
        return false;
    };
    let Some(kept) = crate::hub_record::read(&place.dir) else {
        return false;
    };
    for at in finder(&kept.group_id, kept.epoch) {
        let Some(r) = fetch_record(&at, &kept.group_id, Duration::from_secs(3)) else {
            continue;
        };
        if matches!(
            crate::hub_record::offer(place, devices, &r, now_ms),
            Ok(crate::hub_record::Taken::New { .. })
        ) {
            crate::log_line!(
                "hub record: found the hub of epoch {} at {at} and took its record",
                r.epoch
            );
            return true;
        }
    }
    false
}
