//! `agora adapter install|list|remove` against a stand-in registry on loopback, with real Ed25519 signatures (ADR-0044): a package
//! is installed only when the index, the package and the user's answer all agree, and every refusal leaves the folders as they were.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn key() -> Ed25519KeyPair {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap()
}

fn tar(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, data, mode) in files {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..107].copy_from_slice(format!("{mode:07o}").as_bytes());
        h[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
        h[156] = b'0';
        out.extend_from_slice(&h);
        out.extend_from_slice(data);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }
    out.extend_from_slice(&[0u8; 1024]);
    out
}

fn serve(files: HashMap<String, Vec<u8>>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let files = Arc::new(files);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { break };
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
            let reply: Vec<u8> = match files.get(&path) {
                Some(body) => {
                    let mut r = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .into_bytes();
                    r.extend_from_slice(body);
                    r
                }
                None => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .to_vec(),
            };
            let _ = s.write_all(&reply);
        }
    });
    port
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
}

fn agora(home: &Path, args: &[&str], stdin: &str) -> (bool, String, String) {
    let mut c = Command::new(AGORA)
        .args(args)
        .env("AGORA_HOME", home)
        .env("LC_ALL", "en")
        .env("LANG", "en")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    (
        o.status.success(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

struct Registry {
    base: String,
    root_pub: String,
}

/// A registry with one publisher `acme` and one package `demo` 1.0.0 whose tar is `package` (signed by `acme`, or not).
fn registry(package: &[u8], listed_hash: &str, revoked: bool) -> Registry {
    let (root, acme) = (key(), key());
    let payload = serde_json_string(&acme, listed_hash, revoked);
    let sig = hex(root.sign(payload.as_bytes()).as_ref());
    let envelope = format!("{{\"payload\":{},\"sig\":\"{sig}\"}}", json_quote(&payload));
    let mut files = HashMap::new();
    files.insert("/index.json".to_string(), envelope.into_bytes());
    files.insert("/packages/demo-1.0.0.tar".to_string(), package.to_vec());
    files.insert(
        "/packages/demo-1.0.0.sig".to_string(),
        hex(acme.sign(package).as_ref()).into_bytes(),
    );
    let port = serve(files);
    Registry {
        base: format!("http://127.0.0.1:{port}"),
        root_pub: hex(root.public_key().as_ref()),
    }
}

fn json_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn serde_json_string(acme: &Ed25519KeyPair, hash: &str, revoked: bool) -> String {
    format!(
        "{{\"version\":3,\"expires_ms\":{},\"publishers\":[{{\"id\":\"acme\",\"key\":\"{}\",\"revoked\":{revoked}}}],\"packages\":[{{\"name\":\"demo\",\"version\":\"1.0.0\",\"publisher\":\"acme\",\"sha256\":\"{hash}\"}}]}}",
        u64::MAX / 4,
        hex(acme.public_key().as_ref())
    )
}

fn package() -> Vec<u8> {
    tar(&[
        (
            "manifest.toml",
            b"kind = \"demo\"\ndisplay_name = \"Demo\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"demo\"]\n[adapter]\ncommand = [\"./run\", \"--flag\"]\n",
            0o644,
        ),
        ("run", b"#!/bin/sh\nexit 0\n", 0o755),
    ])
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agora-adapter-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_signed_package_is_installed_after_the_users_yes_and_listed_and_removed() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let dir = scratch("ok");
    let (home, manifests) = (dir.join("home"), dir.join("manifests"));
    let pkg = package();
    let r = registry(&pkg, &sha256_hex(&pkg), false);
    let m = manifests.to_string_lossy().into_owned();
    let args = [
        "adapter",
        "install",
        "demo",
        "--registry",
        &r.base,
        "--root-key",
        "",
        "--manifests",
        &m,
    ];
    std::fs::create_dir_all(&home).unwrap();
    let keyfile = dir.join("root.key");
    std::fs::write(&keyfile, &r.root_pub).unwrap();
    let kf = keyfile.to_string_lossy().into_owned();
    let mut a = args.to_vec();
    a[6] = &kf;

    // A "no" installs nothing.
    let (ok, out, _) = agora(&home, &a, "n\n");
    assert!(
        !ok && out.contains("acme") && out.contains("./run --flag"),
        "{out}"
    );
    assert!(!manifests.join("demo.toml").exists() && !home.join("adapters").exists());

    // A "yes" installs it, with the command pointing into the install folder.
    let (ok, out, err) = agora(&home, &a, "y\n");
    assert!(ok, "{out}{err}");
    let installed = std::fs::read_to_string(manifests.join("demo.toml")).unwrap();
    let run = home.join("adapters/demo/1.0.0/run");
    // The command points into the install folder (TOML escapes Windows separators, so compare the parts, not the whole path).
    assert!(
        installed.contains("adapters")
            && installed.contains("1.0.0")
            && !installed.contains("\"./run\""),
        "{installed}"
    );
    assert!(run.exists() && home.join("publishers").exists());
    assert_eq!(
        std::fs::read_to_string(home.join("registry-version"))
            .unwrap()
            .trim(),
        "3"
    );

    // The publisher is known now: `--yes` goes through without a question.
    let mut with_yes = a.to_vec();
    with_yes.push("--yes");
    let (ok, out, err) = agora(&home, &with_yes, "");
    assert!(ok, "{out}{err}");

    // Updating what is already the newest version asks nothing and changes nothing; updating what is not installed fails.
    let mut up = a.to_vec();
    up[1] = "update";
    let (ok, out, err) = agora(&home, &up, "");
    assert!(ok && out.contains("already the newest"), "{out}{err}");
    up[2] = "absent";
    let (ok, _, _) = agora(&home, &up, "");
    assert!(!ok);

    let (ok, out, _) = agora(&home, &["adapter", "list"], "");
    assert!(
        ok && out.contains("demo 1.0.0") && out.contains("acme") && !out.contains("revoked"),
        "{out}"
    );
    let (ok, _, _) = agora(&home, &["adapter", "remove", "demo", "--manifests", &m], "");
    assert!(ok && !manifests.join("demo.toml").exists() && !home.join("adapters/demo").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_package_that_does_not_match_its_index_or_its_key_changes_nothing() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let dir = scratch("bad");
    let (home, manifests) = (dir.join("home"), dir.join("manifests"));
    std::fs::create_dir_all(&home).unwrap();
    let m = manifests.to_string_lossy().into_owned();
    let pkg = package();

    // The index lists another hash than the package has.
    let r = registry(&pkg, &sha256_hex(b"something else"), false);
    let keyfile = dir.join("root.key");
    std::fs::write(&keyfile, &r.root_pub).unwrap();
    let kf = keyfile.to_string_lossy().into_owned();
    let (ok, _, err) = agora(
        &home,
        &[
            "adapter",
            "install",
            "demo",
            "--registry",
            &r.base,
            "--root-key",
            &kf,
            "--manifests",
            &m,
        ],
        "y\n",
    );
    assert!(
        !ok && err.contains("does not match the registry index"),
        "{err}"
    );

    // A different root key than the one that signed the index.
    let r2 = registry(&pkg, &sha256_hex(&pkg), false);
    std::fs::write(&keyfile, hex(key().public_key().as_ref())).unwrap();
    let (ok, _, err) = agora(
        &home,
        &[
            "adapter",
            "install",
            "demo",
            "--registry",
            &r2.base,
            "--root-key",
            &kf,
            "--manifests",
            &m,
        ],
        "y\n",
    );
    assert!(!ok && err.contains("signature"), "{err}");

    // A revoked publisher.
    let r3 = registry(&pkg, &sha256_hex(&pkg), true);
    std::fs::write(&keyfile, &r3.root_pub).unwrap();
    let (ok, _, err) = agora(
        &home,
        &[
            "adapter",
            "install",
            "demo",
            "--registry",
            &r3.base,
            "--root-key",
            &kf,
            "--manifests",
            &m,
        ],
        "y\n",
    );
    assert!(!ok && err.contains("revoked"), "{err}");

    // A registry that is not https and not on this machine is not even asked.
    let (ok, _, err) = agora(
        &home,
        &[
            "adapter",
            "install",
            "demo",
            "--registry",
            "http://example.com",
            "--root-key",
            &kf,
            "--manifests",
            &m,
        ],
        "y\n",
    );
    assert!(!ok && err.contains("https"), "{err}");

    assert!(!manifests.join("demo.toml").exists() && !home.join("adapters").exists());
    let _ = std::fs::remove_dir_all(dir);
}

/// Asks for each of the three files of `demo` and says what a registry answers: the file, or `moved` for the one named `which`.
/// With `tls` it speaks HTTPS. Counts the requests it was asked.
fn serve_moved(
    files: HashMap<String, Vec<u8>>,
    which: Option<(&'static str, String)>,
    tls: Option<Arc<rustls::ServerConfig>>,
) -> (u16, Arc<std::sync::atomic::AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(s) = stream else { break };
            if s.set_read_timeout(Some(std::time::Duration::from_secs(2)))
                .is_err()
            {
                continue;
            }
            let answer = |s: &mut dyn ReadWrite| {
                use std::io::{BufRead, BufReader};
                let mut line = Vec::new();
                if BufReader::new((&mut *s).take(2048))
                    .read_until(b'\n', &mut line)
                    .is_err()
                {
                    return;
                }
                let Ok(req) = std::str::from_utf8(&line) else {
                    return;
                };
                let Some(path) = req
                    .strip_prefix("GET ")
                    .and_then(|r| r.split_once(' '))
                    .map(|(p, _)| p)
                else {
                    return;
                };
                if files.contains_key(path) {
                    count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
                let (head, body) = match (&which, files.get(path)) {
                    (Some((end, to)), _) if path.ends_with(end) => {
                        (format!("302 Found\r\nLocation: {to}{path}"), &[][..])
                    }
                    (_, Some(body)) => ("200 OK".to_string(), &body[..]),
                    _ => ("404 Not Found".to_string(), &[][..]),
                };
                let head = format!(
                    "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(&[head.as_bytes(), body].concat());
                let _ = s.flush();
            };
            match &tls {
                None => answer(&mut { s }),
                Some(config) => {
                    let conn = rustls::ServerConnection::new(config.clone()).unwrap();
                    let mut stream = rustls::StreamOwned::new(conn, s);
                    answer(&mut stream);
                    stream.conn.send_close_notify();
                    let _ = stream.flush();
                }
            }
        }
    });
    (port, asked)
}

trait ReadWrite: Read + Write {}
impl<T: Read + Write> ReadWrite for T {}

#[test]
fn the_registry_counts_file_requests_not_other_local_connections() {
    use std::net::{Shutdown, TcpStream};
    use std::sync::atomic::Ordering;
    let files = HashMap::from([("/index.json".to_string(), b"{}".to_vec())]);
    let (port, asked) = serve_moved(files, None, None);
    let send = |bytes: &[u8]| {
        let mut s = TcpStream::connect(("127.0.0.1", port)).expect("fixture");
        s.set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .expect("timeout");
        if !bytes.is_empty() {
            let _ = s.write_all(bytes);
        }
        let _ = s.shutdown(Shutdown::Write);
        let mut received = Vec::new();
        if let Err(e) = s.read_to_end(&mut received) {
            assert!(
                matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                ),
                "{e}"
            );
        }
        received
    };
    send(b"");
    send(b"\x16\x03\x01");
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    assert!(
        send(b"GET /index.json HTTP/1.1\r\nHost: localhost\r\n\r\n").starts_with(b"HTTP/1.1 200")
    );
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

/// The files of a registry with the package `demo`, and its root key.
fn demo_files() -> (HashMap<String, Vec<u8>>, String) {
    let (root, acme, pkg) = (key(), key(), package());
    let payload = serde_json_string(&acme, &sha256_hex(&pkg), false);
    let sig = hex(root.sign(payload.as_bytes()).as_ref());
    let index = format!("{{\"payload\":{},\"sig\":\"{sig}\"}}", json_quote(&payload));
    let files = HashMap::from([
        ("/index.json".to_string(), index.into_bytes()),
        (
            "/packages/demo-1.0.0.sig".to_string(),
            hex(acme.sign(&pkg).as_ref()).into_bytes(),
        ),
        ("/packages/demo-1.0.0.tar".to_string(), pkg),
    ]);
    (files, hex(root.public_key().as_ref()))
}

/// `adapter install demo` from `base` in a home of its own: whether it was installed, and what was said.
fn install_from(tag: &str, base: &str, root: &str, ca: Option<&Path>) -> (bool, String) {
    let dir = scratch(tag);
    let (home, manifests) = (dir.join("home"), dir.join("manifests"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(dir.join("root.key"), root).unwrap();
    let mut c = Command::new(AGORA);
    c.args([
        "adapter",
        "install",
        "demo",
        "--registry",
        base,
        "--root-key",
    ])
    .arg(dir.join("root.key"))
    .arg("--manifests")
    .arg(&manifests)
    .env("AGORA_HOME", &home)
    .env("LC_ALL", "en")
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    if let Some(ca) = ca {
        c.env("CURL_CA_BUNDLE", ca);
    }
    let mut child = c.spawn().unwrap();
    // It may have ended before it asked.
    let _ = child.stdin.take().unwrap().write_all(b"y\n");
    let o = child.wait_with_output().unwrap();
    let there = manifests.join("demo.toml").exists();
    assert_eq!(there, o.status.success());
    let _ = std::fs::remove_dir_all(&dir);
    let said = [o.stdout, o.stderr].concat();
    (there, String::from_utf8_lossy(&said).into_owned())
}

const THREE: [&str; 3] = ["index.json", ".tar", ".sig"];

/// t-10322: the address of a registry is checked (https, or http on this machine), and a redirect must not lead around that.
#[test]
fn a_redirect_to_http_is_not_followed() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let (files, root) = demo_files();
    let (other, asked) = serve_moved(files.clone(), None, None);
    for (n, which) in THREE.into_iter().enumerate() {
        let to = format!("http://127.0.0.1:{other}");
        let (port, _) = serve_moved(files.clone(), Some((which, to)), None);
        let base = format!("http://127.0.0.1:{port}");
        let (installed, said) = install_from(&format!("moved{n}"), &base, &root, None);
        assert!(!installed, "{which}: {said}");
    }
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 0);
}

/// An https registry: every file may come from another https host, none over http. Unix only: `curl` on Windows takes its trusted
/// certificates from the system.
#[cfg(unix)]
#[test]
fn an_https_registry_stays_on_https() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let made = rcgen::generate_simple_self_signed(["localhost".to_string()]).unwrap();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![made.cert.der().clone()],
        rustls::pki_types::PrivateKeyDer::try_from(made.signing_key.serialize_der()).unwrap(),
    )
    .unwrap();
    let tls = Arc::new(config);
    let dir = scratch("ca");
    let ca = dir.join("ca.pem");
    std::fs::write(&ca, made.cert.pem()).unwrap();
    let (files, root) = demo_files();
    let (plain, plain_asked) = serve_moved(files.clone(), None, None);
    let (safe, safe_asked) = serve_moved(files.clone(), None, Some(tls.clone()));
    for (n, which) in THREE.into_iter().enumerate() {
        for (to, want) in [
            (format!("https://localhost:{safe}"), true),
            (format!("http://localhost:{plain}"), false),
        ] {
            let (port, _) = serve_moved(files.clone(), Some((which, to)), Some(tls.clone()));
            let base = format!("https://localhost:{port}");
            let tag = format!("tls{n}{want}");
            let (installed, said) = install_from(&tag, &base, &root, Some(&ca));
            assert_eq!(installed, want, "{which}: {said}");
        }
    }
    let asked = |n: &std::sync::atomic::AtomicUsize| n.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!((asked(&safe_asked), asked(&plain_asked)), (3, 0));
    // One that sends to itself again and again is given up: the first request and five more.
    let (port, circle) = serve_moved(
        files,
        Some(("index.json", String::new())),
        Some(tls.clone()),
    );
    let base = format!("https://localhost:{port}");
    let (installed, said) = install_from("circle", &base, &root, Some(&ca));
    assert!(!installed, "{said}");
    assert_eq!(asked(&circle), 6, "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}
