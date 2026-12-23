//! Exercise the real updater and curl with a private test CA. Linux curl reads CURL_CA_BUNDLE,
//! whereas Windows curl with Schannel can require a certificate in the system trust store.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
trait ReadWrite: std::io::Read + Write {}
impl<T: std::io::Read + Write> ReadWrite for T {}

#[test]
fn https_release_redirects_can_change_hosts_but_must_stay_on_https() {
    if Command::new("curl").arg("--version").output().is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("agora-redirect-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let ca = agora_hub::ca::Ca::generate("test release").unwrap();
    let pem = dir.join("ca.pem");
    std::fs::write(&pem, ca.cert_pem()).unwrap();
    let (cert, key) = ca
        .issue_server(&["localhost".into(), "127.0.0.1".into()])
        .unwrap();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![CertificateDer::from_pem_slice(cert.as_bytes()).unwrap()],
        PrivateKeyDer::from_pem_slice(key.as_bytes()).unwrap(),
    )
    .unwrap();
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    // One listener accepts both transports so an unexpected downgrade gets a real response.
    // The explicit HTTP case proves that this destination is working.
    let server = std::thread::spawn(move || {
        for incoming in listener.incoming() {
            let socket = incoming.unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut first = [0];
            if socket.peek(&mut first).unwrap() == 0 {
                break;
            }
            let mut stream: Box<dyn ReadWrite> = if first[0] == b'G' {
                Box::new(socket)
            } else {
                let conn = rustls::ServerConnection::new(Arc::clone(&config)).unwrap();
                Box::new(rustls::StreamOwned::new(conn, socket))
            };
            let mut request = BufReader::new(&mut stream);
            let mut line = String::new();
            request.read_line(&mut line).unwrap();
            let path = line.split_whitespace().nth(1).unwrap();
            let mut header = String::new();
            loop {
                header.clear();
                if request.read_line(&mut header).unwrap() == 0 || header == "\r\n" {
                    break;
                }
            }
            let status = match path {
                "/secure/latest" => format!(
                    "301 Moved Permanently\r\nLocation: https://localhost:{port}/new/tag/v0.0.1"
                ),
                "/plain/latest" => {
                    format!("302 Found\r\nLocation: http://localhost:{port}/new/tag/v0.0.1")
                }
                "/new/tag/v0.0.1" => "200 OK".to_owned(),
                _ => panic!("unexpected path {path}"),
            };
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            stream.flush().unwrap();
        }
    });
    let check = |scheme: &str, path: &str| {
        Command::new(env!("CARGO_BIN_EXE_agora"))
            .args([
                "update",
                "--check",
                "--release-url",
                &format!("{scheme}://127.0.0.1:{port}/{path}/download"),
            ])
            .env("HOME", &dir)
            .env("AGORA_HOME", &dir)
            .env("CURL_CA_BUNDLE", &pem)
            .env("no_proxy", "127.0.0.1,localhost")
            .output()
            .unwrap()
            .status
            .success()
    };
    let cross_host = check("https", "secure");
    let explicit = check("http", "plain");
    let downgraded = check("https", "plain");
    drop(std::net::TcpStream::connect(("127.0.0.1", port)).unwrap());
    server.join().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert!(cross_host);
    assert!(explicit);
    assert!(!downgraded);
}
