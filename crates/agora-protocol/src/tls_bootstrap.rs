//! TLS transport for the unpinned part of node pairing and desktop certificate discovery.
//! The issuer is not trusted here. Callers must verify the host and establish trust before keeping a certificate.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use tokio::net::TcpStream;
use tokio_rustls::{client::TlsStream, TlsConnector};

/// Default wait for each of the TCP dial and TLS handshake.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum Error {
    Timeout,
    Dial(io::Error),
    Handshake(io::Error),
    Configuration(rustls::Error),
}

/// Dial without a client certificate and complete TLS 1.3, proving the peer holds the leaf's key.
/// A caller can additionally bound the combined size of the peer certificates.
pub async fn connect(
    addr: &str,
    name: ServerName<'static>,
    timeout: Duration,
    max_chain_bytes: Option<usize>,
) -> Result<TlsStream<TcpStream>, Error> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(Error::Configuration)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(UnchainedLeaf {
            provider,
            max_chain_bytes,
        }))
        .with_no_client_auth();
    let tcp = tokio::time::timeout(timeout, crate::dial::connect(addr))
        .await
        .map_err(|_| Error::Timeout)?
        .map_err(Error::Dial)?;
    tokio::time::timeout(
        timeout,
        TlsConnector::from(Arc::new(cfg)).connect(name, tcp),
    )
    .await
    .map_err(|_| Error::Timeout)?
    .map_err(Error::Handshake)
}

#[derive(Debug)]
struct UnchainedLeaf {
    provider: Arc<rustls::crypto::CryptoProvider>,
    max_chain_bytes: Option<usize>,
}

impl ServerCertVerifier for UnchainedLeaf {
    fn verify_server_cert(
        &self,
        leaf: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if leaf.is_empty() {
            return Err(rustls::Error::NoCertificatesPresented);
        }
        if let Some(max) = self.max_chain_bytes {
            let size = intermediates.iter().try_fold(leaf.len(), |size, cert| {
                size.checked_add(cert.len()).filter(|size| *size <= max)
            });
            if !size.is_some_and(|size| size <= max) {
                return Err(rustls::Error::InvalidCertificate(
                    rustls::CertificateError::BadEncoding,
                ));
            }
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::PeerIncompatible(
            rustls::PeerIncompatible::Tls12NotOffered,
        ))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_covers_the_whole_certificate_chain() {
        let verifier = UnchainedLeaf {
            provider: Arc::new(rustls::crypto::ring::default_provider()),
            max_chain_bytes: Some(5),
        };
        let name = ServerName::try_from("localhost").unwrap();
        let leaf = CertificateDer::from(&[1, 2, 3][..]);
        let verify = |chain: &[CertificateDer<'_>]| {
            verifier.verify_server_cert(&leaf, chain, &name, &[], UnixTime::now())
        };
        assert!(verify(&[CertificateDer::from(&[4, 5][..])]).is_ok());
        assert!(verify(&[CertificateDer::from(&[4, 5, 6][..])]).is_err());
    }

    #[tokio::test]
    async fn a_peer_that_never_handshakes_times_out() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let hold = tokio::spawn(async move {
            let (_tcp, _) = listener.accept().await.unwrap();
            std::future::pending::<()>().await;
        });
        let name = ServerName::try_from("localhost").unwrap();
        let result = connect(&addr, name, Duration::from_millis(100), Some(64 * 1024)).await;
        assert!(matches!(result, Err(Error::Timeout)));
        hold.abort();
    }
}
