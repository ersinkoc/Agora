use super::PinnedVerifier;
use agora_protocol::tls_bootstrap;
use base64::{engine::general_purpose::STANDARD, Engine};
use rustls::client::{danger::ServerCertVerifier, WebPkiServerVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use std::sync::Arc;

const MAX_CERTIFICATE_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiscoveryError {
    Address,
    Unreachable,
    /// As `TunnelError::KeptOff`.
    KeptOff,
    NoHubCertificate,
}

/// Read the hub's public CA from its TLS chain. The caller still needs to confirm its fingerprint.
pub async fn discover_ca(hub: &str) -> Result<String, DiscoveryError> {
    let name = super::server_name(hub).map_err(|_| DiscoveryError::Address)?;
    let tls = tls_bootstrap::connect(
        hub,
        name.clone(),
        tls_bootstrap::CONNECT_TIMEOUT,
        Some(MAX_CERTIFICATE_BYTES),
    )
    .await
    .map_err(|err| match err {
        tls_bootstrap::Error::Dial(e) if super::kept_off(&e) => DiscoveryError::KeptOff,
        tls_bootstrap::Error::Dial(_) | tls_bootstrap::Error::Timeout => {
            DiscoveryError::Unreachable
        }
        _ => DiscoveryError::NoHubCertificate,
    })?;
    let chain = tls.get_ref().1.peer_certificates().unwrap_or_default();
    certificate(chain, &name, UnixTime::now())
}

fn certificate(
    chain: &[CertificateDer<'_>],
    name: &ServerName<'_>,
    now: UnixTime,
) -> Result<String, DiscoveryError> {
    let invalid = DiscoveryError::NoHubCertificate;
    let [leaf, ca] = chain else {
        return Err(invalid);
    };
    let (remainder, parsed) =
        x509_parser::parse_x509_certificate(ca.as_ref()).map_err(|_| invalid)?;
    let signing_ca = parsed
        .basic_constraints()
        .ok()
        .flatten()
        .is_some_and(|c| c.value.ca)
        && parsed
            .key_usage()
            .ok()
            .flatten()
            .is_some_and(|k| k.value.key_cert_sign());
    let now_secs = i64::try_from(now.as_secs()).unwrap_or(i64::MAX);
    if !remainder.is_empty()
        || !signing_ca
        || now_secs < parsed.validity().not_before.timestamp()
        || now_secs >= parsed.validity().not_after.timestamp()
    {
        return Err(invalid);
    }

    let mut roots = rustls::RootCertStore::empty();
    roots.add(ca.clone()).map_err(|_| invalid)?;
    let chain_check = WebPkiServerVerifier::builder_with_provider(
        Arc::new(roots),
        Arc::new(rustls::crypto::ring::default_provider()),
    )
    .build()
    .map_err(|_| invalid)?;
    PinnedVerifier(chain_check)
        .verify_server_cert(leaf, &[], name, &[], now)
        .map_err(|_| invalid)?;

    let encoded = STANDARD.encode(ca.as_ref());
    let mut pem = String::from("-----BEGIN CERTIFICATE-----\n");
    // Base64 is ASCII, so every line ends on a character boundary.
    for offset in (0..encoded.len()).step_by(64) {
        pem.push_str(&encoded[offset..(offset + 64).min(encoded.len())]);
        pem.push('\n');
    }
    pem.push_str("-----END CERTIFICATE-----\n");
    if pem.len() > MAX_CERTIFICATE_BYTES {
        return Err(invalid);
    }
    Ok(pem)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_hub::ca::Ca;
    use rustls::pki_types::pem::PemObject;
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn discovery_reads_the_served_ca_without_sending_application_data() {
        assert_discovery("localhost").await;
    }

    #[tokio::test]
    async fn discovery_by_ip_reads_the_default_localhost_certificate() {
        assert_discovery("127.0.0.1").await;
    }

    async fn assert_discovery(host: &str) {
        let ca = Ca::generate("Discovery").unwrap();
        let (leaf, key) = ca.issue_server(&["localhost".into()]).unwrap();
        let chain = format!("{leaf}\n{}", ca.cert_pem());
        let acceptor = agora_hub::tls::acceptor_with(&chain, &key, ca.cert_pem(), true).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("{host}:{}", listener.local_addr().unwrap().port());
        let server = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut tls = acceptor.accept(tcp).await.unwrap();
            assert!(tls.get_ref().1.peer_certificates().is_none());
            let mut byte = [0];
            let read = tls.read(&mut byte).await;
            assert!(
                matches!(read, Ok(0)) || read.is_err(),
                "received application data"
            );
        });
        let discovered = discover_ca(&address).await.unwrap();
        assert_eq!(
            super::super::fingerprint(&discovered),
            super::super::fingerprint(ca.cert_pem())
        );
        server.await.unwrap();
    }

    #[test]
    fn discovery_requires_one_ca_that_signed_the_leaf_for_the_dialled_name() {
        let ca = Ca::generate("Discovery").unwrap();
        let other = Ca::generate("Other").unwrap();
        let (leaf, _) = ca.issue_server(&["localhost".into()]).unwrap();
        let der = |pem: &str| CertificateDer::from_pem_slice(pem.as_bytes()).unwrap();
        let leaf = der(&leaf);
        let root = der(ca.cert_pem());
        let other_root = der(other.cert_pem());
        let name = ServerName::try_from("localhost").unwrap();
        let now = UnixTime::now();
        let ip = ServerName::try_from("127.0.0.1").unwrap();
        for chain in [
            vec![leaf.clone()],
            vec![leaf.clone(), leaf.clone()],
            vec![leaf.clone(), other_root.clone()],
            vec![leaf.clone(), root.clone(), other_root],
        ] {
            for name in [&name, &ip] {
                assert_eq!(
                    certificate(&chain, name, now),
                    Err(DiscoveryError::NoHubCertificate)
                );
            }
        }
        let wrong_name = ServerName::try_from("other.test").unwrap();
        assert_eq!(
            certificate(&[leaf, root.clone()], &wrong_name, now),
            Err(DiscoveryError::NoHubCertificate)
        );
        let (dns_leaf, _) = ca.issue_server(&["other.test".into()]).unwrap();
        assert_eq!(
            certificate(&[der(&dns_leaf), root], &ip, now),
            Err(DiscoveryError::NoHubCertificate)
        );
    }
}
