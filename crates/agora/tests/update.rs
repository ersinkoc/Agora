//! `agora update` against a stand-in release server on loopback: the program is only replaced by a release whose checksum and
//! signature check out, and every refusal leaves it as it was. The copy of `agora` under test is a scratch file, never the real one.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "support/download.rs"]
mod download;
#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "support/login_stand_in.rs"]
mod login_stand_in;

use download::Folder;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

/// Puts a fresh copy of the program under test at `program`. The file is removed first, so the copy is a new file: macOS kills a
/// program written in place over one it has just run (the kernel keeps the old code signature for that file).
fn fresh_copy(program: &Path) {
    let _ = std::fs::remove_file(program);
    std::fs::copy(AGORA, program).unwrap();
}

/// Runs a program this test (or the update under test) has just written, and returns how it ended ([`when_free`]).
fn output(cmd: &mut Command) -> std::process::Output {
    when_free(|| cmd.output())
}

/// Starts a program this test (or the update under test) has just written. Another test thread that forked while the file was still open
/// for writing holds a copy of that descriptor until its child execs, and the program cannot start until then ("text file busy",
/// t-6564): the start is tried again while it says so, up to a minute.
fn when_free<T>(mut start: impl FnMut() -> std::io::Result<T>) -> T {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        match start() {
            Err(e)
                if e.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && std::time::Instant::now() < end =>
            {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            r => return r.unwrap(),
        }
    }
}

/// Writes a copy of the program under test at `program` and has a child, forked by another thread while the file was still open for
/// writing, hold that descriptor: it execs (and so lets it go) `ms` milliseconds after it was forked. Returns once it is forked and the
/// file is closed here, with the thread that waits for it. Until it execs, a plain start of `program` fails with "text file busy" on
/// Linux (t-6564).
#[cfg(unix)]
fn copy_held_by_a_forked_child(
    program: &Path,
    ms: u64,
) -> std::thread::JoinHandle<std::process::ExitStatus> {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::CommandExt;
    let mut file = std::fs::File::create(program).unwrap();
    file.write_all(&std::fs::read(AGORA).unwrap()).unwrap();
    std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o755)).unwrap();
    // It says so once it is forked (`spawn` itself returns only after the exec).
    let (mut forked, said) = std::io::pipe().unwrap();
    let holder = std::thread::spawn(move || {
        use std::os::fd::{AsRawFd, FromRawFd};
        let fd = said.as_raw_fd();
        let mut held = Command::new("true");
        // SAFETY: between fork and exec in the child, the closure only writes one byte to an inherited descriptor (not closed:
        // `ManuallyDrop`) and sleeps.
        unsafe {
            held.pre_exec(move || {
                let mut said = std::mem::ManuallyDrop::new(std::fs::File::from_raw_fd(fd));
                said.write_all(b"f")?;
                std::thread::sleep(std::time::Duration::from_millis(ms));
                Ok(())
            });
        }
        let status = held.status().unwrap();
        drop(said);
        status
    });
    let mut byte = [0u8; 1];
    forked.read_exact(&mut byte).unwrap();
    drop(file);
    holder
}

/// t-6564: a program a forked child still holds open for writing (another test thread's start, between its fork and its exec) starts
/// once the child lets it go. The child here is held there on purpose; a plain `Command::output` fails with "text file busy" on Linux.
#[cfg(unix)]
#[test]
fn a_program_a_forked_child_still_holds_for_writing_starts_once_it_is_let_go() {
    let dir = Folder::new();
    let program = dir.join("agora-under-test");
    let holder = copy_held_by_a_forked_child(&program, 800);
    let out = output(Command::new(&program).arg("--version"));
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("Agora "));
    assert!(holder.join().unwrap().success());
}

fn sha256_hex(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A server for a fixed set of paths; `/releases/latest` redirects to the tag page of `latest`, which can be missing.
fn serve(files: HashMap<String, Vec<u8>>, latest: &str) -> u16 {
    serve_with_unavailable_once(files, latest, None)
}

fn serve_with_unavailable_once(
    files: HashMap<String, Vec<u8>>,
    latest: &str,
    mut unavailable: Option<String>,
) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let files = Arc::new(files);
    let latest = latest.to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { break };
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
            let reply: Vec<u8> = if path == "/releases/latest" {
                format!("HTTP/1.1 302 Found\r\nLocation: /releases/tag/v{latest}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").into_bytes()
            } else if unavailable.as_deref() == Some(path.as_str()) {
                unavailable = None;
                b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
            } else if let Some(body) = files.get(&path) {
                let mut r = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .into_bytes();
                r.extend_from_slice(body);
                r
            } else {
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
            };
            let _ = s.write_all(&reply);
        }
    });
    port
}

fn triple_and_ext() -> Option<(&'static str, &'static str)> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some(("x86_64-unknown-linux-gnu", "")),
        ("linux", "aarch64") => Some(("aarch64-unknown-linux-gnu", "")),
        ("macos", "x86_64") => Some(("x86_64-apple-darwin", "")),
        ("macos", "aarch64") => Some(("aarch64-apple-darwin", "")),
        ("windows", "x86_64") => Some(("x86_64-pc-windows-msvc", ".exe")),
        _ => None,
    }
}

/// The program of a stand-in release: `--version` says `version`, anything else says `otherwise`. A shell script, and on Windows, which
/// starts no script as a program, a small program that reads both from its own last line.
fn stand_in(version: &str, otherwise: &str) -> Vec<u8> {
    if std::env::consts::OS != "windows" {
        return format!(
            "#!/bin/sh\ncase \"$1\" in --version) echo 'Agora {version}';; *) echo '{otherwise}';; esac\n"
        )
        .into_bytes();
    }
    static PROGRAM: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let mut program = PROGRAM
        .get_or_init(|| {
            let dir = Folder::new();
            let (source, built) = (dir.join("stand_in.rs"), dir.join("stand_in.exe"));
            std::fs::write(
                &source,
                r#"fn main() {
    let me = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let last = me.rsplit(|b| *b == b'\n').next().unwrap();
    let (version, otherwise) = std::str::from_utf8(last).unwrap().split_once('|').unwrap();
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("Agora {version}");
    } else {
        println!("{otherwise}");
    }
}
"#,
            )
            .unwrap();
            let made = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
                .args(["--edition", "2021", "-o"])
                .args([&built, &source])
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
            std::fs::read(&built).unwrap()
        })
        .clone();
    program.extend(format!("\n{version}|{otherwise}").into_bytes());
    program
}

fn keygen(dir: &Path, name: &str) -> PathBuf {
    let key = dir.join(name);
    assert!(Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "t", "-f"])
        .arg(&key)
        .status()
        .unwrap()
        .success());
    key
}

/// The `allowed_signers` file for a key: principal `agora-release` and its public half.
fn allowed(dir: &Path, key: &Path, file: &str) -> PathBuf {
    let public = std::fs::read_to_string(format!("{}.pub", key.display())).unwrap();
    let parts: Vec<&str> = public.split_whitespace().collect();
    let path = dir.join(file);
    std::fs::write(&path, format!("agora-release {} {}\n", parts[0], parts[1])).unwrap();
    path
}

fn sign(file: &Path, key: &Path) -> Vec<u8> {
    sign_as(file, key, "file")
}

/// ADR-0019 Amendment A: a release's manifest as `scripts/release-manifest.mjs` writes it, naming `program` for this target.
fn manifest(version: &str, triple: &str, name: &str, program: &[u8]) -> Vec<u8> {
    let channel = agora_protocol::release::channel_of(version);
    format!(
        "{{\"format\":1,\"version\":\"{version}\",\"channel\":\"{channel}\",\"published_ms\":1,\"targets\":[{{\"target\":\"{triple}\",\"file\":\"{name}\",\"size\":{},\"sha256\":\"{}\"}}]}}\n",
        program.len(),
        sha256_hex(program)
    )
    .into_bytes()
}

/// `bytes` signed as the release workflow signs a manifest (`ssh-keygen -Y sign -n agora-release-manifest`).
fn sign_manifest(dir: &Path, bytes: &[u8], key: &Path) -> Vec<u8> {
    let file = dir.join("manifest-to-sign");
    std::fs::write(&file, bytes).unwrap();
    sign_as(&file, key, "agora-release-manifest")
}

/// ADR-0142 Amendment B: a first-party agent list (the adapters' fixture, which `assemble_list` writes) and its signature by `key`
/// under `namespace` (the release workflow uses `agora-agent-list`).
fn agent_list(dir: &Path, key: &Path, namespace: &str) -> (Vec<u8>, Vec<u8>) {
    let payload = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../agora-adapters/tests/fixtures/agent-list/fake-first-party-v1.json"
    ))
    .unwrap();
    let file = dir.join("list-to-sign");
    std::fs::write(&file, &payload).unwrap();
    let sig = sign_as(&file, key, namespace);
    (payload, sig)
}

/// ADR-0117 Amendment A: a detection-rule list payload dated now and good for 180 days (no kinds: what is kept, not what it changes,
/// is under test here) and its signature by `key` under `namespace` (the release workflow uses `agora-detection-rules`).
fn rules_list(dir: &Path, key: &Path, namespace: &str) -> (Vec<u8>, Vec<u8>) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let payload = format!(
        "{{\"version\":{now},\"expires_ms\":{},\"kinds\":[]}}\n",
        now + 180 * 24 * 60 * 60 * 1000
    )
    .into_bytes();
    let file = dir.join("rules-to-sign");
    std::fs::write(&file, &payload).unwrap();
    let sig = sign_as(&file, key, namespace);
    (payload, sig)
}

fn sign_as(file: &Path, key: &Path, namespace: &str) -> Vec<u8> {
    assert!(Command::new("ssh-keygen")
        .args(["-Y", "sign", "-n", namespace, "-f"])
        .arg(key)
        .arg(file)
        .output()
        .unwrap()
        .status
        .success());
    let sig = std::fs::read(format!("{}.sig", file.display())).unwrap();
    std::fs::remove_file(format!("{}.sig", file.display())).unwrap();
    sig
}

#[test]
fn releases_add_retries_a_transient_list_error_and_accepts_a_missing_list() {
    if Command::new("curl").arg("--version").output().is_err()
        || Command::new("ssh-keygen").arg("-?").output().is_err()
    {
        return;
    }
    let dir = Folder::new();
    let key = keygen(&dir, "release");
    let pin = allowed(&dir, &key, "release-key");
    let program = b"synthetic release binary";
    let target = "x86_64-unknown-linux-gnu";
    let binary = "agora-x86_64-unknown-linux-gnu";
    let mut files = HashMap::new();
    for version in ["9.9.9", "9.9.8"] {
        let root = format!("/releases/download/v{version}");
        let payload = manifest(version, target, binary, program);
        let sig = sign_manifest(&dir, &payload, &key);
        files.insert(format!("{root}/agora-manifest.json"), payload);
        files.insert(format!("{root}/agora-manifest.json.sig"), sig);
        files.insert(format!("{root}/{binary}"), program.to_vec());
    }
    let list_path = "/releases/download/v9.9.9/agora-agent-list.json";
    let (list, sig) = agent_list(&dir, &key, "agora-agent-list");
    files.insert(list_path.into(), list.clone());
    files.insert(format!("{list_path}.sig"), sig);
    let port = serve_with_unavailable_once(files, "9.9.9", Some(list_path.into()));
    let base = format!("http://127.0.0.1:{port}/releases/download");
    let add = |version| {
        Command::new(AGORA)
            .args(["hub", "releases", "add", version, "--release-url", &base])
            .arg("--hub-dir")
            .arg(dir.as_os_str())
            .arg("--release-key")
            .arg(&pin)
            .env("LC_ALL", "en_US.UTF-8")
            .env("no_proxy", "127.0.0.1")
            .output()
            .unwrap()
    };
    // A clean 404 from an older release is the control. It can be kept without an agent list.
    let missing = add("9.9.8");
    assert!(missing.status.success(), "{missing:?}");
    assert!(dir.join("releases/9.9.8/agora-manifest.json").is_file());
    assert!(!dir.join("releases/9.9.8/agora-agent-list.json").exists());
    let transient = add("9.9.9");
    let kept = dir.join("releases/9.9.9");
    assert!(
        !transient.status.success() && !kept.exists(),
        "a 503 must refuse the release: {transient:?}"
    );
    let said = String::from_utf8_lossy(&transient.stderr);
    assert!(
        said.contains(&format!(
            "The release could not be added: Could not fetch {base}/v9.9.9/agora-agent-list.json."
        )),
        "{said}"
    );
    assert!(!said.contains("update.signature"), "{said}");
    let retried = add("9.9.9");
    assert!(retried.status.success(), "{retried:?}");
    assert_eq!(
        std::fs::read(kept.join("agora-agent-list.json")).unwrap(),
        list
    );
    assert!(kept.join("agora-agent-list.json.sig").is_file());
}

/// ADR-0142 Amendment C: `agora hub releases add` keeps a release's second agent list beside the first under the same rules: a clean
/// 404 is none, a second list signed under the first list's namespace (or a first-format payload) refuses the release.
#[test]
fn releases_add_keeps_the_second_list_only_as_itself() {
    if Command::new("curl").arg("--version").output().is_err()
        || Command::new("ssh-keygen").arg("-?").output().is_err()
    {
        return;
    }
    let dir = Folder::new();
    let key = keygen(&dir, "release");
    let pin = allowed(&dir, &key, "release-key");
    let program = b"synthetic release binary";
    let target = "x86_64-unknown-linux-gnu";
    let binary = "agora-x86_64-unknown-linux-gnu";
    let (one, _) = agent_list(&dir, &key, "agora-agent-list");
    let mut two: serde_json::Value = serde_json::from_slice(&one).unwrap();
    two["format"] = serde_json::json!(2);
    let two = two.to_string().into_bytes();
    let sign_two = |payload: &[u8], namespace: &str| {
        let file = dir.join("list-2-to-sign");
        std::fs::write(&file, payload).unwrap();
        sign_as(&file, &key, namespace)
    };
    let mut files = HashMap::new();
    for (version, payload, namespace) in [
        ("9.9.9", two.clone(), "agora-agent-list-2"),
        ("9.9.7", two.clone(), "agora-agent-list"),
        ("9.9.6", one.clone(), "agora-agent-list-2"),
    ] {
        let root = format!("/releases/download/v{version}");
        let manifest_bytes = manifest(version, target, binary, program);
        let sig = sign_manifest(&dir, &manifest_bytes, &key);
        files.insert(format!("{root}/agora-manifest.json"), manifest_bytes);
        files.insert(format!("{root}/agora-manifest.json.sig"), sig);
        files.insert(format!("{root}/{binary}"), program.to_vec());
        let list_sig = sign_two(&payload, namespace);
        files.insert(format!("{root}/agora-agent-list-2.json"), payload);
        files.insert(format!("{root}/agora-agent-list-2.json.sig"), list_sig);
    }
    let port = serve(files, "9.9.9");
    let base = format!("http://127.0.0.1:{port}/releases/download");
    let add = |version| {
        Command::new(AGORA)
            .args(["hub", "releases", "add", version, "--release-url", &base])
            .arg("--hub-dir")
            .arg(dir.as_os_str())
            .arg("--release-key")
            .arg(&pin)
            .env("LC_ALL", "en_US.UTF-8")
            .env("no_proxy", "127.0.0.1")
            .output()
            .unwrap()
    };
    let good = add("9.9.9");
    assert!(good.status.success(), "{good:?}");
    let kept = dir.join("releases/9.9.9");
    assert_eq!(
        std::fs::read(kept.join("agora-agent-list-2.json")).unwrap(),
        two
    );
    assert!(kept.join("agora-agent-list-2.json.sig").is_file());
    assert!(
        !kept.join("agora-agent-list.json").exists(),
        "a release without a first list"
    );
    for version in ["9.9.7", "9.9.6"] {
        let refused = add(version);
        assert!(!refused.status.success(), "{version}: {refused:?}");
        assert!(
            !dir.join(format!("releases/{version}")).exists(),
            "{version}"
        );
    }
}

/// ADR-0117 Amendment A: `agora hub releases add` keeps a release's detection-rule list beside its manifest, under the same rules
/// as the agent list: a clean 404 is no list, and a list signed for another use refuses the release.
#[test]
fn releases_add_keeps_the_detection_rule_list_and_refuses_one_signed_for_another_use() {
    if Command::new("curl").arg("--version").output().is_err()
        || Command::new("ssh-keygen").arg("-?").output().is_err()
    {
        return;
    }
    let dir = Folder::new();
    let key = keygen(&dir, "release");
    let pin = allowed(&dir, &key, "release-key");
    let program = b"synthetic release binary";
    let target = "x86_64-unknown-linux-gnu";
    let binary = "agora-x86_64-unknown-linux-gnu";
    let mut files = HashMap::new();
    for version in ["9.9.9", "9.9.8", "9.9.7"] {
        let root = format!("/releases/download/v{version}");
        let payload = manifest(version, target, binary, program);
        let sig = sign_manifest(&dir, &payload, &key);
        files.insert(format!("{root}/agora-manifest.json"), payload);
        files.insert(format!("{root}/agora-manifest.json.sig"), sig);
        files.insert(format!("{root}/{binary}"), program.to_vec());
    }
    let (rules, rules_sig) = rules_list(&dir, &key, "agora-detection-rules");
    let good = "/releases/download/v9.9.9/agora-detection-rules.json";
    files.insert(good.into(), rules.clone());
    files.insert(format!("{good}.sig"), rules_sig);
    let (_, other_sig) = rules_list(&dir, &key, "agora-agent-list");
    let other = "/releases/download/v9.9.7/agora-detection-rules.json";
    files.insert(other.into(), rules.clone());
    files.insert(format!("{other}.sig"), other_sig);
    let port = serve(files, "9.9.9");
    let base = format!("http://127.0.0.1:{port}/releases/download");
    let add = |version| {
        Command::new(AGORA)
            .args(["hub", "releases", "add", version, "--release-url", &base])
            .arg("--hub-dir")
            .arg(dir.as_os_str())
            .arg("--release-key")
            .arg(&pin)
            .env("LC_ALL", "en_US.UTF-8")
            .env("no_proxy", "127.0.0.1")
            .output()
            .unwrap()
    };
    let none = add("9.9.8");
    assert!(none.status.success(), "{none:?}");
    assert!(!dir
        .join("releases/9.9.8/agora-detection-rules.json")
        .exists());
    let kept = add("9.9.9");
    assert!(kept.status.success(), "{kept:?}");
    assert_eq!(
        std::fs::read(dir.join("releases/9.9.9/agora-detection-rules.json")).unwrap(),
        rules
    );
    assert!(dir
        .join("releases/9.9.9/agora-detection-rules.json.sig")
        .is_file());
    let refused = add("9.9.7");
    assert!(
        !refused.status.success() && !dir.join("releases/9.9.7").exists(),
        "{refused:?}"
    );
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("rules_list"),
        "{refused:?}"
    );
}

/// ADR-0117 Amendment A: `agora update` keeps the release's detection-rule list only when the node's own policy says
/// `manifests.updates = on`; with it off nothing is fetched or written. A list signed for another use is refused and the kept one
/// stays. (Here the program is already the newest release, so the list is all an update takes.)
#[test]
fn update_keeps_the_detection_rule_list_only_under_the_node_policy() {
    if Command::new("curl").arg("--version").output().is_err()
        || Command::new("ssh-keygen").arg("-?").output().is_err()
    {
        return;
    }
    let dir = Folder::new();
    let home = dir.join("home");
    std::fs::create_dir_all(home.join("data")).unwrap();
    let key = keygen(&dir, "release");
    allowed(&dir, &key, "home/release-key");
    let (rules, rules_sig) = rules_list(&dir, &key, "agora-detection-rules");
    let (_, other_sig) = rules_list(&dir, &key, "file");
    let serve_rules = |sig: Vec<u8>| {
        let mut files = HashMap::new();
        files.insert("/releases/tag/v0.0.2".into(), b"release page".to_vec());
        files.insert(
            "/releases/download/v0.0.2/agora-detection-rules.json".into(),
            rules.clone(),
        );
        files.insert(
            "/releases/download/v0.0.2/agora-detection-rules.json.sig".into(),
            sig,
        );
        format!(
            "http://127.0.0.1:{}/releases/download",
            serve(files, "0.0.2")
        )
    };
    let update = |url: &str| {
        Command::new(AGORA)
            .arg("update")
            .args(["--release-url", url])
            .env("AGORA_HOME", &home)
            .envs(login_stand_in::env())
            .env("LC_ALL", "en_US.UTF-8")
            .env("no_proxy", "127.0.0.1")
            .output()
            .unwrap()
    };
    let kept = home.join("detection-rules.json");
    let good = serve_rules(rules_sig);
    // The policy off (no policy file, then a typo): nothing is kept.
    let out = update(&good);
    assert!(out.status.success() && !kept.exists(), "{out:?}");
    std::fs::write(home.join("data/policy"), "manifests.updates = yes\n").unwrap();
    let out = update(&good);
    assert!(out.status.success() && !kept.exists(), "{out:?}");
    // On: the list is kept with its signature, and its own record.
    std::fs::write(home.join("data/policy"), "manifests.updates = on\n").unwrap();
    let out = update(&good);
    assert!(out.status.success() && kept.is_file(), "{out:?}");
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&kept).unwrap()).unwrap();
    assert_eq!(
        doc["payload"].as_str().unwrap().as_bytes(),
        rules.as_slice()
    );
    assert!(home.join("agents/detection-rules-state.json").is_file());
    let bad = serve_rules(other_sig);
    // Within a day of the kept list it is not fetched again: a host whose list does not open says nothing.
    let before = std::fs::read(&kept).unwrap();
    let out = update(&bad);
    assert!(
        out.status.success() && !String::from_utf8_lossy(&out.stderr).contains("was not kept"),
        "{out:?}"
    );
    assert_eq!(std::fs::read(&kept).unwrap(), before);
    // A list signed for another use, a day later: refused, and the kept one stays.
    #[cfg(unix)]
    {
        assert!(Command::new("touch")
            .args(["-t", "200001010000"])
            .arg(&kept)
            .status()
            .unwrap()
            .success());
        let out = update(&bad);
        assert!(
            out.status.success()
                && String::from_utf8_lossy(&out.stderr)
                    .contains("screens that comes with Agora 0.0.2 was not kept (signature)"),
            "{out:?}"
        );
        assert_eq!(std::fs::read(&kept).unwrap(), before);
    }
}

#[test]
fn cli_guidance_for_a_local_release_folder_names_only_the_path() {
    let dir = Folder::new();
    let folder = dir
        .join("absent-releases")
        .to_string_lossy()
        .replace('\\', "/");
    let base = format!(
        "file:///{}?part=private-query#private-fragment",
        folder.trim_start_matches('/')
    );
    for lang in ["en", "tr"] {
        let out = Command::new(AGORA)
            .args(["update", "--check", "--release-url", &base])
            .env("AGORA_HOME", &*dir)
            .env("AGORA_LANG", lang)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            err.contains("absent-releases") && err.contains("--version"),
            "{err}"
        );
        for stream in [&out.stdout, &out.stderr] {
            assert!(!String::from_utf8_lossy(stream).contains("private-"));
        }
    }
}

#[test]
fn update_check_follows_the_latest_redirect_and_reports_a_missing_release() {
    let Some((triple, ext)) = triple_and_ext() else {
        return;
    };
    if Command::new("ssh-keygen").arg("-?").output().is_err() {
        return;
    }
    let latest = "9.9.9";
    let dir = Folder::new();
    let key = keygen(&dir, "release");
    let pin = allowed(&dir, &key, "signers");
    // A release whose signed list names this platform: `--check` asks for that list (under the key it holds) before it says so.
    let present = serve(
        host_files(
            &dir,
            &key,
            "",
            latest,
            triple,
            &format!("agora-{triple}{ext}"),
            b"program",
        ),
        latest,
    );
    let missing = serve(HashMap::new(), latest);
    let check = |port| {
        let base = format!("http://127.0.0.1:{port}/releases/download");
        Command::new(AGORA)
            .args(["update", "--check", "--release-url", &base])
            .arg("--release-key")
            .arg(&pin)
            .env("AGORA_LANG", "en")
            .env("no_proxy", "127.0.0.1")
            .output()
            .unwrap()
    };

    let out = check(present);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains(latest),
        "{stdout} {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let out = check(missing);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && stderr.contains("Could not check for updates"),
        "{stderr}"
    );
}

/// ADR-0019 Amendment A: a release from 0.3.50 on is checked against its signed manifest (signed by `ssh-keygen` itself, so the
/// node's own SSHSIG check is held to the tool's output): the manifest under the pinned key (the built-in one, or the owner's file),
/// the program's SHA-256 as the manifest names it, and no such release without a manifest. An older release keeps the checksum and
/// signature files.
#[test]
fn a_release_replaces_the_program_only_when_its_checksum_and_signature_check_out() {
    let Some((triple, ext)) = triple_and_ext() else {
        return;
    };
    if Command::new("curl").arg("--version").output().is_err()
        || Command::new("ssh-keygen").arg("-?").output().is_err()
    {
        return;
    }
    let dir = Folder::new();
    // t-10452: this machine's own root updater (on one where it is set up) is never handed this test's release.
    let machine_inbox = machine_root_update_inbox();
    let new_program = stand_in("9.9.9", "updated-program");
    let asset = dir.join("asset");
    std::fs::write(&asset, &new_program).unwrap();
    let release_key = keygen(&dir, "release");
    let other_key = keygen(&dir, "other");
    let signature = sign(&asset, &release_key);

    let name = format!("agora-{triple}{ext}");
    let mut files = HashMap::new();
    files.insert("/releases/tag/v9.9.9".into(), b"release page".to_vec());
    files.insert(
        format!("/releases/download/v9.9.9/{name}"),
        new_program.clone(),
    );
    files.insert(
        format!("/releases/download/v9.9.9/{name}.sha256"),
        format!("{}  {name}\n", sha256_hex(&new_program)).into_bytes(),
    );
    files.insert(
        format!("/releases/download/v9.9.9/{name}.sig"),
        signature.clone(),
    );
    let m = manifest("9.9.9", triple, &name, &new_program);
    files.insert(
        "/releases/download/v9.9.9/agora-manifest.json.sig".into(),
        sign_manifest(&dir, &m, &release_key),
    );
    files.insert("/releases/download/v9.9.9/agora-manifest.json".into(), m);
    let (list, list_sig) = agent_list(&dir, &release_key, "agora-agent-list");
    files.insert(
        "/releases/download/v9.9.9/agora-agent-list.json".into(),
        list.clone(),
    );
    files.insert(
        "/releases/download/v9.9.9/agora-agent-list.json.sig".into(),
        list_sig,
    );
    // ADR-0142 Amendment B: a good release whose agent list is signed for another use (as a file): the update is done, the list is
    // not kept.
    let program_4 = stand_in("9.9.4", "");
    files.insert(
        format!("/releases/download/v9.9.4/{name}"),
        program_4.clone(),
    );
    let m4 = manifest("9.9.4", triple, &name, &program_4);
    files.insert(
        "/releases/download/v9.9.4/agora-manifest.json.sig".into(),
        sign_manifest(&dir, &m4, &release_key),
    );
    files.insert("/releases/download/v9.9.4/agora-manifest.json".into(), m4);
    let (_, file_sig) = agent_list(&dir, &release_key, "file");
    files.insert(
        "/releases/download/v9.9.4/agora-agent-list.json".into(),
        list.clone(),
    );
    files.insert(
        "/releases/download/v9.9.4/agora-agent-list.json.sig".into(),
        file_sig,
    );
    // A release published without the release key, whose manifest names other bytes than the program (taken only with --unsigned).
    files.insert(
        format!("/releases/download/v9.9.8/{name}"),
        new_program.clone(),
    );
    files.insert(
        "/releases/download/v9.9.8/agora-manifest.json".into(),
        manifest("9.9.8", triple, &name, b"other bytes"),
    );
    // A file of the promised length with different bytes must still report a bad checksum.
    files.insert(
        format!("/releases/download/v9.9.80/{name}"),
        new_program.clone(),
    );
    files.insert(
        "/releases/download/v9.9.80/agora-manifest.json".into(),
        manifest("9.9.80", triple, &name, &vec![0; new_program.len()]),
    );
    // A release whose manifest is larger than a manifest may be (a hostile host): refused without reading it all.
    files.insert(
        format!("/releases/download/v9.9.5/{name}"),
        new_program.clone(),
    );
    files.insert(
        "/releases/download/v9.9.5/agora-manifest.json".into(),
        vec![b' '; 200 * 1024],
    );
    // A release with checksum and signature files but no manifest: refused from 0.3.50 on.
    files.insert(
        format!("/releases/download/v9.9.6/{name}"),
        new_program.clone(),
    );
    files.insert(
        format!("/releases/download/v9.9.6/{name}.sha256"),
        format!("{}  {name}\n", sha256_hex(&new_program)).into_bytes(),
    );
    files.insert(format!("/releases/download/v9.9.6/{name}.sig"), signature);
    let port = serve_with_unavailable_once(
        files,
        "9.9.9",
        Some("/releases/download/v9.9.4/agora-agent-list.json".into()),
    );
    let base = format!("http://127.0.0.1:{port}/releases/download");

    // The program under test: a copy, so the real binary is never replaced.
    let program = dir.join("agora-under-test");
    let reset = || {
        fresh_copy(&program);
        std::fs::read(&program).unwrap()
    };
    let original = reset();
    let run = |args: &[&str], home: &Path| {
        output(
            Command::new(&program)
                .arg("update")
                .args(args)
                .args(["--release-url", &base])
                .env("AGORA_HOME", home)
                .envs(login_stand_in::env())
                .env("LC_ALL", "en_US.UTF-8"),
        )
    };
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();

    // The newest release is found through the `latest` redirect; --check changes nothing, and without a key of the owner's it asks
    // under the program's own (the real release key), which did not sign this test release: not announced.
    let out = run(&["--check"], &home);
    assert!(
        !out.status.success() && !String::from_utf8_lossy(&out.stdout).contains("is available"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(std::fs::read(&program).unwrap(), original);

    // No key of the owner's: the program's own (the real release key) did not sign this test release: refused.
    let out = run(&[], &home);
    assert!(
        !out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(std::fs::read(&program).unwrap(), original);

    // The program exceeds the manifest entry. The host summary and the final refusal both name size.
    let out = run(&["--version", "9.9.8", "--unsigned"], &home);
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && error.contains("size limit") && !error.contains("checksum"),
        "{error}"
    );
    let summary = String::from_utf8_lossy(&out.stdout);
    assert!(summary.contains("size limit"), "{summary}");
    assert_eq!(std::fs::read(&program).unwrap(), original);

    let out = run(&["--version", "9.9.80", "--unsigned"], &home);
    assert!(
        !out.status.success() && String::from_utf8_lossy(&out.stderr).contains("checksum"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&program).unwrap(), original);

    // A --release-key that is not there: refused before anything is fetched (a typo is never the built-in key), also with --unsigned.
    for extra in [&[][..], &["--unsigned"][..]] {
        let missing = dir.join("no-such-key");
        let mut args = vec!["--release-key", missing.to_str().unwrap()];
        args.extend_from_slice(extra);
        let out = run(&args, &home);
        assert!(
            out.status.code() == Some(2)
                && String::from_utf8_lossy(&out.stderr).contains("no-such-key"),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(std::fs::read(&program).unwrap(), original);
    }

    // A key that did not sign it: refused.
    let wrong = allowed(&dir, &other_key, "wrong-signers");
    let out = run(&["--release-key", &wrong.to_string_lossy()], &home);
    assert!(
        !out.status.success() && String::from_utf8_lossy(&out.stderr).contains("signature"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&program).unwrap(), original);

    let right = allowed(&dir, &release_key, "release-key");
    std::fs::copy(&right, home.join("release-key")).unwrap();
    // The same --check under the key that signed it: announced, nothing changed.
    let out = run(&["--check"], &home);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && text.contains("9.9.9"),
        "{text} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&program).unwrap(), original);

    // A release from 0.3.50 on with no manifest: refused, whatever its checksum and signature files say.
    let out = run(&["--version", "9.9.6"], &home);
    assert!(
        !out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(std::fs::read(&program).unwrap(), original);
    // A manifest larger than a manifest may be: refused, its body never read whole.
    let out = run(&["--version", "9.9.5", "--unsigned"], &home);
    assert!(
        !out.status.success()
            && String::from_utf8_lossy(&out.stderr).contains("larger than a release file"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&program).unwrap(), original);

    // t-581 F2: a release host that tags an older, validly signed program as the newest is refused: the program must say it is the
    // version it was fetched as. Asked for by its version (`--version`), an older one is installed, and the command says it is older.
    let old_program = stand_in("0.0.1", "");
    let old_asset = dir.join("old-asset");
    std::fs::write(&old_asset, &old_program).unwrap();
    let old_signature = sign(&old_asset, &release_key);
    let mut old_files = HashMap::new();
    for tag in ["9.9.7", "0.0.1"] {
        // 9.9.7 has a manifest that names the old program: it passes, and the program's own --version gives it away.
        if tag == "9.9.7" {
            let m = manifest(tag, triple, &name, &old_program);
            old_files.insert(
                format!("/releases/download/v{tag}/agora-manifest.json.sig"),
                sign_manifest(&dir, &m, &release_key),
            );
            old_files.insert(format!("/releases/download/v{tag}/agora-manifest.json"), m);
        }
        old_files.insert(format!("/releases/tag/v{tag}"), b"release page".to_vec());
        old_files.insert(
            format!("/releases/download/v{tag}/{name}"),
            old_program.clone(),
        );
        old_files.insert(
            format!("/releases/download/v{tag}/{name}.sha256"),
            format!("{}  {name}\n", sha256_hex(&old_program)).into_bytes(),
        );
        old_files.insert(
            format!("/releases/download/v{tag}/{name}.sig"),
            old_signature.clone(),
        );
    }
    let old_port = serve(old_files, "9.9.7");
    let old_base = format!("http://127.0.0.1:{old_port}/releases/download");
    let run_old = |args: &[&str]| {
        output(
            Command::new(&program)
                .arg("update")
                .args(args)
                .args(["--release-url", &old_base])
                .env("AGORA_HOME", &home)
                .envs(login_stand_in::env())
                .env("LC_ALL", "en_US.UTF-8"),
        )
    };
    let out = run_old(&[]);
    assert!(
        !out.status.success() && String::from_utf8_lossy(&out.stderr).contains("0.0.1"),
        "{} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&program).unwrap(), original);
    let out = run_old(&["--version", "0.0.1"]);
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).contains("older"),
        "{} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&program).unwrap(), old_program);
    reset();

    // The pinned key signed it: the program is replaced (and still runs).
    let out = run(&[], &home);
    assert!(
        out.status.success(),
        "{} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&program).unwrap(), new_program);
    let ran = output(&mut Command::new(&program));
    assert!(String::from_utf8_lossy(&ran.stdout).contains("updated-program"));
    // ADR-0142 Amendment B: the release's agent list, signed by the pinned key for its own use, is kept with its signature.
    let kept_list = home.join("agent-list-first-party.json");
    let kept: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&kept_list).unwrap()).unwrap();
    assert_eq!(
        kept["payload"].as_str().unwrap().as_bytes(),
        list.as_slice()
    );
    let before = std::fs::read(&kept_list).unwrap();
    // Every failed or earlier update above kept nothing: only this one wrote it, and its own record says version 7.
    assert!(
        std::fs::read_to_string(home.join("agents/first-party-list-state.json"))
            .unwrap()
            .contains('7')
    );
    // A temporary list error leaves the previous list in place after a successful program swap.
    reset();
    let transient = run(&["--version", "9.9.4"], &home);
    assert!(
        transient.status.success()
            && String::from_utf8_lossy(&transient.stderr).contains("was not kept (fetch_failed)"),
        "{transient:?}"
    );
    assert_eq!(std::fs::read(&program).unwrap(), program_4);
    assert_eq!(std::fs::read(&kept_list).unwrap(), before);

    // With the mirror back, the differently signed list is refused and the kept one still stays as it was.
    reset();
    let out = run(&["--version", "9.9.4"], &home);
    assert!(
        out.status.success()
            && String::from_utf8_lossy(&out.stderr).contains("was not kept (signature)"),
        "{} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&program).unwrap(), program_4);
    assert_eq!(std::fs::read(&kept_list).unwrap(), before);

    // Already the newest release (a host whose latest is older than this program): its list is still taken, at most once a day, so
    // a machine that is never behind keeps a list that has not run out. `--check` takes nothing.
    reset();
    let current_home = dir.join("current-home");
    std::fs::create_dir_all(&current_home).unwrap();
    std::fs::copy(&right, current_home.join("release-key")).unwrap();
    let current_list = current_home.join("agent-list-first-party.json");
    let serve_list = |sig: Vec<u8>| {
        let mut files = HashMap::new();
        files.insert("/releases/tag/v0.0.2".into(), b"release page".to_vec());
        files.insert(
            "/releases/download/v0.0.2/agora-agent-list.json".into(),
            list.clone(),
        );
        files.insert(
            "/releases/download/v0.0.2/agora-agent-list.json.sig".into(),
            sig,
        );
        format!(
            "http://127.0.0.1:{}/releases/download",
            serve(files, "0.0.2")
        )
    };
    let on_current = |url: &str, args: &[&str]| {
        output(
            Command::new(&program)
                .arg("update")
                .args(args)
                .args(["--release-url", url])
                .env("AGORA_HOME", &current_home)
                .envs(login_stand_in::env())
                .env("LC_ALL", "en_US.UTF-8"),
        )
    };
    let good = serve_list(agent_list(&dir, &release_key, "agora-agent-list").1);
    let out = on_current(&good, &["--check"]);
    assert!(out.status.success() && !current_list.exists());
    let out = on_current(&good, &[]);
    assert!(
        out.status.success()
            && String::from_utf8_lossy(&out.stdout).contains("is the newest release")
            && current_list.is_file(),
        "{} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&program).unwrap(), original);
    // Within a day of the kept list it is not fetched again: a host whose list does not open says nothing.
    let bad = serve_list(agent_list(&dir, &release_key, "file").1);
    let out = on_current(&bad, &[]);
    assert!(
        out.status.success() && !String::from_utf8_lossy(&out.stderr).contains("was not kept"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // A day later it is: refused, and the kept list stays.
    #[cfg(unix)]
    {
        let kept_before = std::fs::read(&current_list).unwrap();
        assert!(Command::new("touch")
            .args(["-t", "200001010000"])
            .arg(&current_list)
            .status()
            .unwrap()
            .success());
        let out = on_current(&bad, &[]);
        assert!(
            out.status.success()
                && String::from_utf8_lossy(&out.stderr).contains("was not kept (signature)"),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(std::fs::read(&current_list).unwrap(), kept_before);
    }
    assert_eq!(
        machine_root_update_inbox(),
        machine_inbox,
        "the machine's root updater was handed a test release"
    );
}

/// t-10452: what the machine's root update inbox holds (each file's name, bytes and modification time), `None` where this machine has
/// none or it cannot be read; a submission changes it.
fn machine_root_update_inbox() -> Option<Vec<(String, Vec<u8>, std::time::SystemTime)>> {
    let mut files = std::fs::read_dir("/var/lib/agora-root-update/inbox")
        .ok()?
        .map(|entry| {
            let entry = entry.ok()?;
            let path = entry.path();
            Some((
                entry.file_name().to_string_lossy().into_owned(),
                std::fs::read(&path).ok()?,
                std::fs::metadata(&path).ok()?.modified().ok()?,
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    files.sort();
    Some(files)
}

/// ADR-0019 Amendment A decision 3 (t-601): `agora hub releases add` keeps a release only when its manifest is signed by the hub's pin
/// and every binary is the one the manifest names; nothing is kept otherwise. `list` shows it; `remove` forgets it.
#[test]
fn a_hub_keeps_a_release_only_as_its_signed_manifest_names_it() {
    if Command::new("curl").arg("--version").output().is_err()
        || Command::new("ssh-keygen").arg("-?").output().is_err()
    {
        return;
    }
    let dir = Folder::new();
    let release_key = keygen(&dir, "release");
    let other_key = keygen(&dir, "other");
    // Sorted by target, as the manifest's canonical form wants them.
    let targets = [
        (
            "x86_64-pc-windows-msvc",
            "agora-x86_64-pc-windows-msvc.exe",
            b"windows program".to_vec(),
        ),
        (
            "x86_64-unknown-linux-gnu",
            "agora-x86_64-unknown-linux-gnu",
            b"linux program".to_vec(),
        ),
    ];
    let manifest_of = |version: &str| {
        let list: Vec<String> = targets
            .iter()
            .map(|(t, f, p)| {
                format!(
                    "{{\"target\":\"{t}\",\"file\":\"{f}\",\"size\":{},\"sha256\":\"{}\"}}",
                    p.len(),
                    sha256_hex(p)
                )
            })
            .collect();
        format!(
            "{{\"format\":1,\"version\":\"{version}\",\"channel\":\"stable\",\"published_ms\":1,\"targets\":[{}]}}\n",
            list.join(",")
        )
        .into_bytes()
    };
    let mut files = HashMap::new();
    // ADR-0142 Amendment B: 9.9.9 publishes an agent list signed for its use; 9.9.6, an otherwise good release, one signed for another.
    let (list, list_sig) = agent_list(&dir, &release_key, "agora-agent-list");
    let (_, wrong_list_sig) = agent_list(&dir, &release_key, "agora-release-manifest");
    // 9.9.5 publishes the list without its signature (a mirror that dropped the .sig): refused, never taken as no list.
    files.insert(
        "/releases/download/v9.9.5/agora-agent-list.json".into(),
        list.clone(),
    );
    for (version, sig) in [("9.9.9", &list_sig), ("9.9.6", &wrong_list_sig)] {
        files.insert(
            format!("/releases/download/v{version}/agora-agent-list.json"),
            list.clone(),
        );
        files.insert(
            format!("/releases/download/v{version}/agora-agent-list.json.sig"),
            sig.clone(),
        );
    }
    for (version, key, broken) in [
        ("9.9.9", &release_key, false),
        ("9.9.8", &other_key, false),
        ("9.9.7", &release_key, true),
        ("9.9.6", &release_key, false),
        ("9.9.5", &release_key, false),
    ] {
        let m = manifest_of(version);
        files.insert(
            format!("/releases/download/v{version}/agora-manifest.json.sig"),
            sign_manifest(&dir, &m, key),
        );
        files.insert(
            format!("/releases/download/v{version}/agora-manifest.json"),
            m,
        );
        for (i, (_, f, p)) in targets.iter().enumerate() {
            let mut body = p.clone();
            // 9.9.7: its second binary differs from its entry by one byte.
            if broken && i == 1 {
                body[0] ^= 1;
            }
            files.insert(format!("/releases/download/v{version}/{f}"), body);
        }
    }
    let port = serve(files, "9.9.9");
    let base = format!("http://127.0.0.1:{port}/releases/download");
    let hub = dir.join("hub");
    std::fs::create_dir_all(&hub).unwrap();
    std::fs::copy(allowed(&dir, &release_key, "pin"), hub.join("release-key")).unwrap();
    let run = |args: &[&str]| {
        Command::new(AGORA)
            .args(["hub", "releases"])
            .args(args)
            .args(["--hub-dir", &hub.to_string_lossy(), "--release-url", &base])
            .env("LC_ALL", "en_US.UTF-8")
            .env("no_proxy", "127.0.0.1")
            .output()
            .unwrap()
    };
    let kept = |v: &str| hub.join("releases").join(v).is_dir();
    // Signed by another key, and a binary one byte off: refused, nothing kept (no staging folder left either).
    for v in ["9.9.8", "9.9.7", "9.9.6", "9.9.5"] {
        let out = run(&["add", v]);
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && !kept(v), "{v}: {said}");
        // Each for its own reason: the signature, the one binary, then the agent list's signature.
        let why = match v {
            "9.9.8" => "update.signature manifest",
            "9.9.7" => "update.signature binary",
            _ => "update.signature agent_list",
        };
        assert!(said.contains(why), "{v}: {said}");
        if v == "9.9.6" {
            assert!(
                said.contains("The release was not kept: it did not check out"),
                "{said}"
            );
        }
    }
    // No release kept yet: the folder may not even exist.
    let left: Vec<_> = std::fs::read_dir(hub.join("releases"))
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    assert!(left.is_empty(), "{left:?}");
    // `--channel` only confirms the version's own channel: a stable version asked for as preview is refused before any download.
    let out = run(&["add", "9.9.9", "--channel", "preview"]);
    assert!(!out.status.success() && !kept("9.9.9"));
    // A --release-key that is not there: refused, nothing fetched or kept (the hub's own pin would not be used either).
    let missing = dir.join("no-such-key");
    let out = run(&["add", "9.9.9", "--release-key", missing.to_str().unwrap()]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!kept("9.9.9"));
    // A version that is not a release tag never becomes a path or a URL: refused as bad arguments, nothing fetched or made.
    for bad in ["../9.9.9", "9.9.9/x", "9.9", ".."] {
        assert_eq!(run(&["add", bad]).status.code(), Some(2), "{bad}");
        assert_eq!(run(&["remove", bad]).status.code(), Some(1), "{bad}");
    }
    assert!(!hub.join("9.9.9").exists() && !dir.join("9.9.9").exists());
    // The good one: kept with its manifest, signature and both binaries.
    let out = run(&["add", "v9.9.9", "--channel", "stable"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for f in [
        "agora-manifest.json",
        "agora-manifest.json.sig",
        "agora-x86_64-unknown-linux-gnu",
        "agora-x86_64-pc-windows-msvc.exe",
        "agora-agent-list.json",
        "agora-agent-list.json.sig",
    ] {
        assert!(hub.join("releases/9.9.9").join(f).is_file(), "{f}");
    }
    assert_eq!(
        std::fs::read(hub.join("releases/9.9.9/agora-agent-list.json")).unwrap(),
        list
    );
    // Private to the hub's user: the folder and every file in it.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o077;
        assert_eq!(mode(&hub.join("releases")), 0);
        assert_eq!(mode(&hub.join("releases/9.9.9")), 0);
        for f in std::fs::read_dir(hub.join("releases/9.9.9"))
            .unwrap()
            .flatten()
        {
            assert_eq!(mode(&f.path()), 0, "{:?}", f.path());
        }
    }
    // ADR-0142 Amendment B: a running hub reads it with the opener `agora hub` passes (no link followed beneath the releases
    // folder): listed whole for a node, with its agent list, and its binary opens as a regular file.
    let (releases, open) = (
        hub.join("releases"),
        agora_platform::open_read_beneath_no_follow,
    );
    let listed = agora_hub::releases::list_for_node(&releases, "stable", open);
    assert_eq!(
        listed
            .iter()
            .map(|e| e.version.as_str())
            .collect::<Vec<_>>(),
        ["9.9.9"]
    );
    assert_eq!(listed[0].agent_list, list);
    let (rel, _) =
        agora_hub::releases::file_for(&releases, "9.9.9", "x86_64-unknown-linux-gnu", open)
            .unwrap();
    assert!(open(&releases, &rel).unwrap().metadata().unwrap().is_file());
    let out = run(&["list"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("9.9.9  stable"));
    let out = run(&["remove", "9.9.9"]);
    assert!(out.status.success() && !kept("9.9.9"));
}

#[test]
fn ssh_install_checks_the_release_manifest_before_running_the_download() {
    if !matches!(std::env::consts::OS, "linux" | "macos")
        || Command::new("ssh-keygen").arg("-?").output().is_err()
    {
        return;
    }
    let dir = Folder::new();
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    let bin = dir.join("bin");
    let ssh = bin.join("ssh");
    let curl = bin.join("curl");
    std::fs::write(
        &ssh,
        br#"#!/bin/sh
for command do :; done
if [ "${SSH_INSTALL_NOISY:-}" = yes ]; then
  printf '\033[2J\033]0;remote\007\011\342\200\256remote\015\012' >&2
fi
case "$command" in
  'uname -sm') printf '%s\n' 'Linux x86_64';;
  'uname -s') printf '%s\n' Linux;;
  *' node enroll '*) printf '%s\n' enroll >> "$SSH_INSTALL_LOG";;
  'command -v systemctl'*) exit 1;;
  *'cat manifest') export HOME="$SSH_INSTALL_HOME"; tee "$SSH_INSTALL_SIGNERS" | sh -c "$command";;
  *) export HOME="$SSH_INSTALL_HOME"; exec sh -c "$command";;
esac
"#,
    )
    .unwrap();
    std::fs::write(
        &curl,
        br#"#!/bin/sh
set -eu
out=
max=
while [ "$#" -gt 0 ]; do
  case "$1" in
    -o) out=$2; shift;;
    --max-filesize) max=$2; shift;;
    -*) ;;
    *) asset="$SSH_INSTALL_ASSETS/${1##*/}";;
  esac
  shift
done
printf '%s\n' "${asset##*/}" >> "$SSH_INSTALL_FETCHES"
[ -f "$asset" ] || exit 22
if [ -n "$max" ]; then
  [ "$(wc -c < "$asset")" -le "$max" ] || exit 63
fi
if [ -n "$out" ]; then cp "$asset" "$out"; else cat "$asset"; fi
"#,
    )
    .unwrap();
    for executable in [&ssh, &curl] {
        agora_platform::set_executable(executable, true).unwrap();
    }
    let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    let key = keygen(&dir, "release");
    let other = keygen(&dir, "other");
    let allowed_key = allowed(&dir, &key, "allowed-signers");
    let pinned_signers = std::fs::read_to_string(&allowed_key).unwrap();
    let version = env!("CARGO_PKG_VERSION");
    let triple = "x86_64-unknown-linux-gnu";
    let name = format!("agora-{triple}");
    let program = format!(
        "#!/bin/sh\nprintf '%s\\n' executed >> \"$SSH_INSTALL_LOG\"\nprintf '%s\\n' 'Agora {version}'\n"
    );
    let previous = program.replace("executed", "previous");
    // Same size and reported version as the release, so only the digest distinguishes it.
    assert_eq!(previous.len(), program.len());
    let previous_larger = format!("{previous}# additional bytes\n");
    let program = program.as_bytes();
    let cases = [
        ("valid", true),
        ("manifest-only", true),
        ("missing-manifest", false),
        ("missing-signature", false),
        ("wrong-key", false),
        ("wrong-namespace", false),
        ("noncanonical", false),
        ("wrong-version", false),
        ("wrong-target", false),
        ("wrong-name", false),
        ("wrong-size", false),
        ("wrong-digest", false),
        ("oversized", false),
        ("unsigned", true),
        ("unsigned-missing", false),
        ("pinned-unsigned-invalid", false),
        ("no-pin-wrong-key", false),
        ("unreadable-pin", false),
        ("existing-match", true),
        ("existing-different", true),
        ("existing-different-size", true),
        ("existing-bad-signature", false),
        ("existing-unsigned", true),
    ];
    let mut failures = Vec::new();
    for (case, succeeds) in cases {
        let home = dir.join(case);
        let assets = home.join("assets");
        let remote = home.join("remote");
        let hub = home.join("hub");
        for folder in [&assets, &remote, &hub] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let log = home.join("commands");
        let fetches = home.join("fetches");
        let installed_path = remote.join(".local/bin/agora");
        let existing = match case {
            "existing-match" | "existing-bad-signature" => Some(program),
            "existing-different" | "existing-unsigned" => Some(previous.as_bytes()),
            "existing-different-size" => Some(previous_larger.as_bytes()),
            _ => None,
        };
        if let Some(bytes) = existing {
            std::fs::create_dir_all(remote.join(".local/bin")).unwrap();
            std::fs::write(&installed_path, bytes).unwrap();
            agora_platform::set_executable(&installed_path, true).unwrap();
        }
        std::fs::write(hub.join("ssh-machines"), "fixture local-fixture 17443\n").unwrap();
        let pin = hub.join("release-key");
        match case {
            "unsigned" | "unsigned-missing" | "no-pin-wrong-key" | "existing-unsigned" => {}
            "unreadable-pin" => std::fs::create_dir(&pin).unwrap(),
            "valid" => std::fs::write(&pin, format!("{}  \r\n", pinned_signers.trim())).unwrap(),
            _ => {
                std::fs::copy(&allowed_key, &pin).unwrap();
            }
        }

        let asset = assets.join(&name);
        std::fs::write(&asset, program).unwrap();
        if case != "manifest-only" {
            std::fs::write(
                assets.join(format!("{name}.sha256")),
                format!("{}  {name}\n", sha256_hex(program)),
            )
            .unwrap();
            std::fs::write(assets.join(format!("{name}.sig")), sign(&asset, &key)).unwrap();
        }

        let mut bytes = manifest(version, triple, &name, program);
        match case {
            "missing-manifest" | "unsigned-missing" | "existing-unsigned" => {}
            _ => {
                match case {
                    "noncanonical" => bytes.push(b' '),
                    "wrong-version" => bytes = manifest("1.2.3", triple, &name, program),
                    "wrong-target" => {
                        let another = "aarch64-unknown-linux-gnu";
                        bytes = manifest(version, another, &format!("agora-{another}"), program);
                    }
                    "wrong-name" => {
                        bytes = manifest(version, triple, &format!("{name}.exe"), program);
                    }
                    "wrong-size" => {
                        let different = format!("{}\n", String::from_utf8_lossy(program));
                        bytes = manifest(version, triple, &name, different.as_bytes());
                    }
                    "wrong-digest" => {
                        let mut different = program.to_vec();
                        different[0] = b' ';
                        bytes = manifest(version, triple, &name, &different);
                    }
                    "oversized" => bytes.resize(65_537, b' '),
                    _ => {}
                }
                std::fs::write(assets.join("agora-manifest.json"), &bytes).unwrap();
                if !matches!(case, "missing-signature" | "unsigned") {
                    let signer = if matches!(
                        case,
                        "wrong-key" | "pinned-unsigned-invalid" | "existing-bad-signature"
                    ) {
                        &other
                    } else {
                        &key
                    };
                    let sig = if case == "wrong-namespace" {
                        let file = home.join("manifest-wrong-namespace");
                        std::fs::write(&file, &bytes).unwrap();
                        sign(&file, signer)
                    } else {
                        sign_manifest(&home, &bytes, signer)
                    };
                    std::fs::write(assets.join("agora-manifest.json.sig"), sig).unwrap();
                }
            }
        }

        let signers = home.join("signers-used");
        let mut command = Command::new(AGORA);
        command
            .args(["hub", "ssh", "install", "fixture", "--yes", "--hub-dir"])
            .arg(&hub)
            .args(["--release-url", "https://fixture.test/releases/download"])
            .env("AGORA_SSH", &ssh)
            .env("HOME", &home)
            .env("AGORA_HOME", &home)
            .envs(login_stand_in::env_with_path(&path))
            .env("AGORA_LANG", "en")
            .env("SSH_INSTALL_HOME", &remote)
            .env("SSH_INSTALL_ASSETS", &assets)
            .env("SSH_INSTALL_LOG", &log)
            .env("SSH_INSTALL_FETCHES", &fetches)
            .env("SSH_INSTALL_SIGNERS", &signers);
        if case == "no-pin-wrong-key" {
            command.env("SSH_INSTALL_NOISY", "yes");
        }
        let unsigned = matches!(
            case,
            "unsigned" | "unsigned-missing" | "pinned-unsigned-invalid" | "existing-unsigned"
        );
        if unsigned {
            command.arg("--unsigned");
        }
        let output = command.output().unwrap();
        let installed = std::fs::read(&installed_path).ok();
        let expected_program = match case {
            "existing-unsigned" => Some(previous.as_bytes()),
            _ if succeeds => Some(program),
            _ => existing,
        };
        let stages = std::fs::read_to_string(&log).unwrap_or_default();
        let expected = match case {
            "existing-unsigned" => "previous\nenroll\n",
            _ if succeeds => "executed\nenroll\n",
            _ => "",
        };
        let fetches = std::fs::read_to_string(&fetches).unwrap_or_default();
        let manifest_fetches = "agora-manifest.json\nagora-manifest.json.sig\n";
        let correct_fetches = match case {
            "existing-match" | "existing-bad-signature" => fetches == manifest_fetches,
            "existing-different" | "existing-different-size" => {
                fetches == format!("{manifest_fetches}{name}\n")
            }
            "existing-unsigned" => fetches.is_empty(),
            _ => true,
        };
        let stderr = String::from_utf8_lossy(&output.stderr);
        let observed_signers = std::fs::read_to_string(&signers).ok();
        let correct_signers = match case {
            "valid" => observed_signers.as_deref() == Some(pinned_signers.trim()),
            "unreadable-pin" => {
                observed_signers.is_none() && stderr.contains("Cannot read the release key")
            }
            "no-pin-wrong-key" => {
                observed_signers.as_deref() == Some(agora_node::release::BUILT_IN_KEY)
            }
            "unsigned" | "unsigned-missing" => {
                observed_signers.as_deref() == Some("")
                    && stderr.contains("Omit --unsigned to verify official releases")
            }
            _ => true,
        };
        // The failure reaches the real CLI through the fake SSH transport, including ssh-keygen's stderr before its marker.
        // A bare code or an empty catalog parameter is not an explanation for the person who ran the install (macOS F9, t-969).
        let correct_refusal_text = match case {
            "missing-signature"
            | "wrong-key"
            | "wrong-namespace"
            | "wrong-digest"
            | "pinned-unsigned-invalid"
            | "no-pin-wrong-key"
            | "existing-bad-signature" => {
                stderr.contains("a signature did not check out (the downloaded release)")
                    && !stderr.contains("update.signature")
            }
            "noncanonical" | "wrong-version" | "wrong-target" | "wrong-name" => {
                stderr
                    .contains("the signed release list does not match it (the downloaded release)")
                    && !stderr.contains("update.manifest")
            }
            _ => true,
        };
        let safe_diagnostic = case != "no-pin-wrong-key"
            || (stderr.contains("\\u{1b}[2J")
                && stderr.contains("\\u{1b}]0;remote\\u{7}")
                && stderr.contains("\\u{202e}")
                && !stderr
                    .chars()
                    .any(|c| (c.is_control() && c != '\n') || agora_core::text::is_hidden(c)));
        if output.status.success() != succeeds
            || installed.as_deref() != expected_program
            || stages != expected
            || !correct_signers
            || !correct_fetches
            || !correct_refusal_text
            || !safe_diagnostic
        {
            failures.push(format!(
                "{case}: status {:?}, expected bytes installed={}, stages={stages:?}, fetches={fetches:?}\n{}{}",
                output.status.code(),
                installed.as_deref() == expected_program,
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// F2510 (t-5184): a host that sends `endless` bytes at `path` with no length, the rest of `files` as `serve` does; `sent` counts the
/// bytes of that body the client took.
fn serve_endless(
    files: HashMap<String, Vec<u8>>,
    path: String,
    endless: u64,
    sent: Arc<std::sync::atomic::AtomicU64>,
) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { break };
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let asked = req.split_whitespace().nth(1).unwrap_or("/").to_string();
            if asked == path {
                if s.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")
                    .is_err()
                {
                    continue;
                }
                let chunk = vec![b'A'; 64 * 1024];
                let mut total = 0u64;
                while total < endless && s.write_all(&chunk).is_ok() {
                    total += chunk.len() as u64;
                    sent.store(total, std::sync::atomic::Ordering::SeqCst);
                }
                continue;
            }
            let reply = match files.get(&asked) {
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

/// F2510 (t-5184): a release host that streams far more than the program its signed manifest names, with no length: `agora update`
/// stops reading at the entry's size and refuses, so the rest never reaches the disk, and the program stays as it was.
#[test]
fn a_program_larger_than_its_signed_entry_is_not_read_past_its_size() {
    let Some((triple, ext)) = triple_and_ext() else {
        return;
    };
    if Command::new("curl").arg("--version").output().is_err()
        || Command::new("ssh-keygen").arg("-?").output().is_err()
    {
        return;
    }
    let dir = Folder::new();
    let key = keygen(&dir, "release");
    let name = format!("agora-{triple}{ext}");
    let small = stand_in("9.9.9", "");
    let m = manifest("9.9.9", triple, &name, &small);
    let mut files = HashMap::new();
    files.insert(
        "/releases/download/v9.9.9/agora-manifest.json.sig".into(),
        sign_manifest(&dir, &m, &key),
    );
    files.insert("/releases/download/v9.9.9/agora-manifest.json".into(), m);
    const ENDLESS: u64 = 64 * 1024 * 1024;
    let sent = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let port = serve_endless(
        files,
        format!("/releases/download/v9.9.9/{name}"),
        ENDLESS,
        sent.clone(),
    );
    let program = dir.join("agora-under-test");
    std::fs::copy(AGORA, &program).unwrap();
    let original = std::fs::read(&program).unwrap();
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::copy(allowed(&dir, &key, "release-key"), home.join("release-key")).unwrap();
    let out = output(
        Command::new(&program)
            .args(["update", "--version", "9.9.9", "--release-url"])
            .arg(format!("http://127.0.0.1:{port}/releases/download"))
            .env("AGORA_HOME", &home)
            .envs(login_stand_in::env())
            .env("LC_ALL", "en_US.UTF-8"),
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && err.contains("size limit") && !err.contains("checksum"),
        "{err}"
    );
    assert_eq!(std::fs::read(&program).unwrap(), original);
    // What the host could hand over is the entry's bytes and what the sockets buffer, never the whole stream.
    let took = sent.load(std::sync::atomic::Ordering::SeqCst);
    assert!(
        took < ENDLESS / 4,
        "the host handed over {took} bytes of a program its signed manifest says is {} bytes",
        small.len()
    );
}

/// F2511 (t-5184): the staging folder is made 0700 by the call that makes it, never first with the umask's mode and closed afterwards,
/// so under umask 000 nobody else can put a link into it in between. Seen in the program's own `mkdir`, through strace where it runs.
#[test]
fn the_staging_folder_is_made_private_by_the_call_that_makes_it() {
    let Some(dir) = staging_trace_dir() else {
        return;
    };
    let program = dir.join("agora-under-test");
    std::fs::copy(AGORA, &program).unwrap();
    assert_staging_folder_made_private(&dir, &program);
}

/// t-11887: the check above holds when the copy it runs is still held for writing by a child another test thread forked. strace then
/// cannot start it ("text file busy") and ends with an error of its own, before the program made anything; the check waits for it to
/// start, as [`output`] does for a direct start, instead of reading an empty trace (it failed so in full runs of this file).
#[cfg(unix)]
#[test]
fn the_staging_folder_check_waits_for_a_copy_a_forked_child_still_holds() {
    let Some(dir) = staging_trace_dir() else {
        return;
    };
    let program = dir.join("agora-under-test");
    let holder = copy_held_by_a_forked_child(&program, 800);
    assert_staging_folder_made_private(&dir, &program);
    assert!(holder.join().unwrap().success());
}

/// A fresh folder for a strace run of `agora update`, or `None` where that proves nothing (no release for this platform, no curl, or
/// strace cannot trace: not installed, not Linux, ptrace refused), which it says.
fn staging_trace_dir() -> Option<Folder> {
    if triple_and_ext().is_none() || Command::new("curl").arg("--version").output().is_err() {
        return None;
    }
    if !Command::new("strace")
        .args(["-o", "/dev/null", "true"])
        .output()
        .is_ok_and(|o| o.status.success())
    {
        eprintln!("skipped: strace unavailable");
        return None;
    }
    let dir = Folder::new();
    Some(dir)
}

/// Runs `program update` under umask 000 through strace, against a server that publishes nothing (so the update fails after making
/// its folder), and checks every `mkdir` of its staging folder asks for 0700.
fn assert_staging_folder_made_private(dir: &Path, program: &Path) {
    let port = serve(HashMap::new(), "9.9.9");
    let home = dir.join("home");
    let tmp = dir.join("tmp");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&tmp).unwrap();
    let trace = dir.join("trace");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let out = loop {
        let out = Command::new("sh")
            .args(["-c", "umask 000; exec \"$@\"", "sh", "strace", "-f", "-o"])
            .arg(&trace)
            .args(["-e", "trace=mkdir,mkdirat"])
            .arg(program)
            .args(["update", "--version", "9.9.9", "--release-url"])
            .arg(format!("http://127.0.0.1:{port}/releases/download"))
            .env("AGORA_HOME", &home)
            .envs(login_stand_in::env())
            .env("TMPDIR", &tmp)
            .env("LC_ALL", "en_US.UTF-8")
            .output()
            .unwrap();
        // strace's own words when it could not start the program: its exec failed, the program never ran.
        let busy = String::from_utf8_lossy(&out.stderr).contains("strace: exec: Text file busy");
        if !busy || std::time::Instant::now() >= end {
            break out;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("strace: exec:"),
        "the program did not start: {stderr}"
    );
    // Nothing is published here, so the update fails after making its folder.
    assert!(!out.status.success());
    let made: Vec<String> = std::fs::read_to_string(&trace)
        .unwrap()
        .lines()
        .filter(|l| l.contains("agora-update-") && l.contains("mkdir"))
        .map(str::to_string)
        .collect();
    assert!(
        !made.is_empty() && made.iter().all(|l| l.contains(", 0700)")),
        "{made:?}"
    );
}

/// ADR-0019 Amendment C, C0 (t-5509): `agora update` on the machine that runs the hub (its data folder is there, where `machine.toml`
/// names it) also keeps the release for the hub's nodes, as `agora hub releases add` would, so the window can offer it. A machine
/// without a hub folder keeps nothing, nor one that joined a hub elsewhere; a release kept already is not fetched again; an older one asked for by name is not kept; a release
/// this program already is gets kept when the hub lacks it (a hub updated before this); a release whose other programs do not check out
/// is reported, the update itself done, and nothing is kept.
#[test]
fn update_on_the_hubs_machine_keeps_the_release_for_its_nodes() {
    let Some((triple, ext)) = triple_and_ext() else {
        return;
    };
    if Command::new("curl").arg("--version").output().is_err()
        || Command::new("ssh-keygen").arg("-?").output().is_err()
    {
        return;
    }
    let dir = Folder::new();
    let release_key = keygen(&dir, "release");
    let name = format!("agora-{triple}{ext}");
    let current = env!("CARGO_PKG_VERSION");
    // Another target, sorted with this one as the manifest's canonical form wants.
    let other = if triple == "aarch64-apple-darwin" {
        ("x86_64-unknown-linux-gnu", "agora-x86_64-unknown-linux-gnu")
    } else {
        ("aarch64-apple-darwin", "agora-aarch64-apple-darwin")
    };
    let program_of = |v: &str| stand_in(v, "");
    let two_targets = |version: &str, program: &[u8], other_program: &[u8]| {
        let mut rows = [
            (triple, name.as_str(), program),
            (other.0, other.1, other_program),
        ];
        rows.sort_by(|a, b| a.0.cmp(b.0));
        let rows: Vec<String> = rows
            .iter()
            .map(|(t, f, p)| {
                format!(
                    "{{\"target\":\"{t}\",\"file\":\"{f}\",\"size\":{},\"sha256\":\"{}\"}}",
                    p.len(),
                    sha256_hex(p)
                )
            })
            .collect();
        format!(
            "{{\"format\":1,\"version\":\"{version}\",\"channel\":\"stable\",\"published_ms\":1,\"targets\":[{}]}}\n",
            rows.join(",")
        )
        .into_bytes()
    };
    let other_program = b"another system's program".to_vec();
    let mut files = HashMap::new();
    // 9.9.9: both programs served. 9.9.7: the other program served with other bytes than its entry. 0.0.1: older than this program.
    for (version, other_served) in [
        ("9.9.9", other_program.clone()),
        ("9.9.7", b"not what the manifest names".to_vec()),
        (current, other_program.clone()),
        ("0.0.1", other_program.clone()),
    ] {
        let program = program_of(version);
        let m = two_targets(version, &program, &other_program);
        files.insert(
            format!("/releases/download/v{version}/agora-manifest.json.sig"),
            sign_manifest(&dir, &m, &release_key),
        );
        files.insert(
            format!("/releases/download/v{version}/agora-manifest.json"),
            m,
        );
        files.insert(format!("/releases/download/v{version}/{name}"), program);
        files.insert(
            format!("/releases/download/v{version}/{}", other.1),
            other_served,
        );
        files.insert(
            format!("/releases/tag/v{version}"),
            b"release page".to_vec(),
        );
        // A release before 0.3.50 is checked by its checksum and signature files, as it was published.
        if version == "0.0.1" {
            let asset = dir.join("old-asset");
            std::fs::write(&asset, program_of(version)).unwrap();
            files.insert(
                format!("/releases/download/v{version}/{name}.sha256"),
                format!("{}  {name}\n", sha256_hex(&program_of(version))).into_bytes(),
            );
            files.insert(
                format!("/releases/download/v{version}/{name}.sig"),
                sign(&asset, &release_key),
            );
        }
    }
    let port = serve(files, current);
    let base = format!("http://127.0.0.1:{port}/releases/download");
    let key = allowed(&dir, &release_key, "release-key");

    let program = dir.join("agora-under-test");
    let run = |args: &[&str], home: &Path| {
        fresh_copy(&program);
        let out = output(
            Command::new(&program)
                .arg("update")
                .args(args)
                .args(["--release-url", &base])
                .env("AGORA_HOME", home)
                .envs(login_stand_in::env())
                .env("LC_ALL", "en_US.UTF-8"),
        );
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let hub_home = dir.join("hub-home");
    let releases = hub_home.join("hub").join("releases");
    std::fs::create_dir_all(hub_home.join("hub")).unwrap();
    std::fs::copy(&key, hub_home.join("release-key")).unwrap();
    let node_home = dir.join("node-home");
    std::fs::create_dir_all(&node_home).unwrap();
    std::fs::copy(&key, node_home.join("release-key")).unwrap();

    // A machine with no hub folder: updated, nothing kept, no hub folder made.
    let (ok, out, err) = run(&["--version", "9.9.9"], &node_home);
    assert!(ok && !out.contains("keeps release"), "{out} {err}");
    assert!(!node_home.join("hub").exists());

    // The hub's machine: updated, and the release kept with every program of its manifest.
    let (ok, out, err) = run(&["--version", "9.9.9"], &hub_home);
    assert!(
        ok && out.contains("also keeps release 9.9.9") && out.contains("1 MB on this disk"),
        "{out} {err}"
    );
    let kept = releases.join("9.9.9");
    assert_eq!(
        std::fs::read(kept.join(&name)).unwrap(),
        program_of("9.9.9")
    );
    assert_eq!(std::fs::read(kept.join(other.1)).unwrap(), other_program);
    assert!(kept.join("agora-manifest.json.sig").is_file());

    // Kept already: not fetched or said again.
    let (ok, out, err) = run(&["--version", "9.9.9"], &hub_home);
    assert!(ok && !out.contains("keeps release"), "{out} {err}");

    // Another program that does not check out: the update is done, the keeping is reported with its command, nothing is left.
    let (ok, out, err) = run(&["--version", "9.9.7"], &hub_home);
    assert!(
        ok && err.contains("could not be kept") && err.contains("agora hub releases add 9.9.7"),
        "{out} {err}"
    );
    assert!(!releases.join("9.9.7").exists());
    let left: Vec<String> = std::fs::read_dir(&releases)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, ["9.9.9"], "a staging folder was left: {left:?}");

    // An older release asked for by name: installed, not kept for the nodes.
    let (ok, out, err) = run(&["--version", "0.0.1"], &hub_home);
    assert!(
        ok && out.contains("older") && !out.contains("keeps release"),
        "{out} {err}"
    );
    assert!(!releases.join("0.0.1").exists());

    // This program is the newest release already, and the hub lacks it: kept now; then not again.
    let (ok, out, err) = run(&[], &hub_home);
    assert!(
        ok && out.contains(&format!("also keeps release {current}")),
        "{out} {err}"
    );
    assert!(releases.join(current).join("agora-manifest.json").is_file());
    let (ok, out, err) = run(&[], &hub_home);
    assert!(ok && !out.contains("keeps release"), "{out} {err}");
    // A hub whose data folder `machine.toml` names elsewhere than `<home>/hub` (as `agora` sets up `hub-lan`): kept there.
    let lan_home = dir.join("lan-home");
    let lan = lan_home.join("hub-lan");
    std::fs::create_dir_all(&lan).unwrap();
    std::fs::copy(&key, lan_home.join("release-key")).unwrap();
    std::fs::write(
        lan_home.join("machine.toml"),
        format!(
            "roles = [\"hub\", \"node\"]\nui = \"none\"\nhub_listen = \"127.0.0.1:7444\"\nhub_names = []\nhub_dir = {:?}\nnode_projects = []\n",
            lan.display().to_string()
        ),
    )
    .unwrap();
    let (ok, out, err) = run(&["--version", "9.9.9"], &lan_home);
    assert!(
        ok && out.contains("also keeps release 9.9.9"),
        "{out} {err}"
    );
    assert!(lan.join("releases").join("9.9.9").join(&name).is_file());
    assert!(!lan_home.join("hub").exists());

    // A machine that joined a hub elsewhere keeps nothing, although an old hub folder is still there; what is in it stays.
    let joined_home = dir.join("joined-home");
    let left_over = joined_home.join("hub").join("releases");
    std::fs::create_dir_all(left_over.join("0.0.2")).unwrap();
    std::fs::copy(&key, joined_home.join("release-key")).unwrap();
    let settings = |roles: &str| {
        std::fs::write(
            joined_home.join("machine.toml"),
            format!("roles = [{roles}]\nui = \"none\"\nhub_listen = \"\"\nhub_names = []\nnode_projects = []\n"),
        )
        .unwrap();
    };
    settings("\"node\"");
    let (ok, out, err) = run(&["--version", "9.9.9"], &joined_home);
    assert!(ok && !out.contains("keeps release"), "{out} {err}");
    assert!(!left_over.join("9.9.9").exists());
    assert!(left_over.join("0.0.2").is_dir());
    // The same machine while a hub started by hand serves from that folder: kept for it.
    let by_hand = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    std::fs::write(
        joined_home.join("hub").join("listen"),
        by_hand.local_addr().unwrap().to_string(),
    )
    .unwrap();
    let (ok, out, err) = run(&["--version", "9.9.9"], &joined_home);
    assert!(
        ok && out.contains("also keeps release 9.9.9"),
        "{out} {err}"
    );
    // That hub has ended and its address file is left: nothing more is kept. A standby may become the hub, so it keeps releases.
    drop(by_hand);
    std::fs::remove_dir_all(left_over.join("9.9.9")).unwrap();
    let (ok, out, err) = run(&["--version", "9.9.9"], &joined_home);
    assert!(ok && !out.contains("keeps release"), "{out} {err}");
    settings("\"node\", \"standby\"");
    let (ok, out, err) = run(&["--version", "9.9.9"], &joined_home);
    assert!(
        ok && out.contains("also keeps release 9.9.9"),
        "{out} {err}"
    );

    // `--check` changes nothing, also on the hub's machine.
    std::fs::remove_dir_all(releases.join(current)).unwrap();
    let (ok, out, err) = run(&["--check"], &hub_home);
    assert!(ok && !out.contains("keeps release"), "{out} {err}");
    assert!(!releases.join(current).exists());
}

// ---- ADR-0019 Amendment (the release host is a list; the key is the trust): the Agora Wing move, t-10320 ----

/// A server whose every path under `from` answers `301` to the same path under `to` (a repository that moved: its old address
/// forwards), and which serves `files` otherwise, with `/releases/latest` of each prefix ending at the tag page of `latest`.
fn serve_moved(files: HashMap<String, Vec<u8>>, latest: &str, from: &str, to: &str) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (files, latest, from, to) = (
        Arc::new(files),
        latest.to_string(),
        from.to_string(),
        to.to_string(),
    );
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { break };
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
            let reply: Vec<u8> = if let Some(rest) = path.strip_prefix(&format!("{from}/")) {
                format!("HTTP/1.1 301 Moved Permanently\r\nLocation: {to}/{rest}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").into_bytes()
            } else if path == format!("{to}/releases/latest") {
                format!("HTTP/1.1 302 Found\r\nLocation: {to}/releases/tag/v{latest}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").into_bytes()
            } else if let Some(body) = files.get(&path) {
                let mut r = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .into_bytes();
                r.extend_from_slice(body);
                r
            } else {
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
            };
            let _ = s.write_all(&reply);
        }
    });
    port
}

/// The files of release `version` (the program, the signed manifest) under `prefix`, the program published as `file`, signed by `key`.
fn host_files(
    dir: &Path,
    key: &Path,
    prefix: &str,
    version: &str,
    triple: &str,
    file: &str,
    program: &[u8],
) -> HashMap<String, Vec<u8>> {
    let m = manifest(version, triple, file, program);
    HashMap::from([
        (
            format!("{prefix}/releases/tag/v{version}"),
            b"release page".to_vec(),
        ),
        (
            format!("{prefix}/releases/download/v{version}/{file}"),
            program.to_vec(),
        ),
        (
            format!("{prefix}/releases/download/v{version}/agora-manifest.json.sig"),
            sign_manifest(dir, &m, key),
        ),
        (
            format!("{prefix}/releases/download/v{version}/agora-manifest.json"),
            m,
        ),
    ])
}

/// What a scratch run of `agora update` needs: a signing key and its signers file, a program copy, a data folder, and the program the
/// release carries.
struct Scratch {
    dir: Folder,
    key: PathBuf,
    signers: PathBuf,
    program: PathBuf,
    home: PathBuf,
    triple: &'static str,
    name: String,
    new_program: Vec<u8>,
}

fn scratch() -> Option<Scratch> {
    let Some((triple, ext)) = triple_and_ext() else {
        eprintln!("skipped: no release is made for this system");
        return None;
    };
    if Command::new("curl").arg("--version").output().is_err()
        || Command::new("ssh-keygen").arg("-?").output().is_err()
    {
        eprintln!("skipped: no curl or ssh-keygen");
        return None;
    }
    let dir = Folder::new();
    let key = keygen(&dir, "release");
    let signers = allowed(&dir, &key, "signers");
    let program = dir.join("agora-under-test");
    fresh_copy(&program);
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    Some(Scratch {
        dir,
        key,
        signers,
        program,
        home,
        triple,
        name: format!("agora-{triple}{ext}"),
        new_program: stand_in("9.9.9", "updated-program"),
    })
}

impl Scratch {
    /// `agora update` with the hosts named by the variable `AGORA_RELEASE_URL` (no flag), the pinned key this test signs with.
    fn update(&self, hosts: &str, extra: &[&str]) -> std::process::Output {
        output(
            Command::new(&self.program)
                .arg("update")
                .args(["--release-key", &self.signers.to_string_lossy()])
                .args(extra)
                .env("AGORA_RELEASE_URL", hosts)
                .env("AGORA_HOME", &self.home)
                .envs(login_stand_in::env())
                .env("AGORA_LANG", "en")
                .env("no_proxy", "127.0.0.1"),
        )
    }
    fn untouched(&self) -> bool {
        std::fs::read(&self.program).unwrap() == std::fs::read(AGORA).unwrap()
    }
    fn updated(&self) -> bool {
        std::fs::read(&self.program).unwrap() == self.new_program
    }
}

/// T1: a repository that moved. An installed program only knows the old address; the old address forwards (301) to the new one, for
/// `latest` and for every file, and the update goes through with the same checks.
#[test]
fn an_address_that_moved_and_forwards_still_updates() {
    let Some(s) = scratch() else { return };
    let files = host_files(
        &s.dir,
        &s.key,
        "/new",
        "9.9.9",
        s.triple,
        &s.name,
        &s.new_program,
    );
    let port = serve_moved(files, "9.9.9", "/old", "/new");
    let out = s.update(
        &format!("http://127.0.0.1:{port}/old/releases/download"),
        &[],
    );
    assert!(
        out.status.success(),
        "{} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(s.updated());
}

/// T2: a release published only under new file names. The program asks for `agora-<target>` itself, so the update fails, says so, and
/// leaves the program as it was (the reason the release keeps its file names).
#[test]
fn a_release_under_new_file_names_only_changes_nothing_for_an_installed_program() {
    let Some(s) = scratch() else { return };
    let files = host_files(
        &s.dir,
        &s.key,
        "/new",
        "9.9.9",
        s.triple,
        &format!("wing-{}", s.triple),
        &s.new_program,
    );
    let port = serve_moved(files, "9.9.9", "/old", "/new");
    let out = s.update(
        &format!("http://127.0.0.1:{port}/old/releases/download"),
        &[],
    );
    assert!(
        !out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(s.untouched());
}

/// A host list: the first host is down, the second serves; and a host that names an older release loses to the one that names the
/// newest (never installed as an update).
#[test]
fn a_list_of_hosts_uses_the_first_that_answers_and_the_highest_release() {
    let Some(s) = scratch() else { return };
    // A port nothing listens on.
    let dead = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let newer = host_files(
        &s.dir,
        &s.key,
        "/b",
        "9.9.9",
        s.triple,
        &s.name,
        &s.new_program,
    );
    let b = serve_moved(newer, "9.9.9", "/none", "/b");
    let older_program = stand_in("9.9.4", "");
    let older = host_files(
        &s.dir,
        &s.key,
        "/a",
        "9.9.4",
        s.triple,
        &s.name,
        &older_program,
    );
    let a = serve_moved(older, "9.9.4", "/none", "/a");
    let list = format!(
        "http://127.0.0.1:{dead}/releases/download http://127.0.0.1:{a}/a/releases/download http://127.0.0.1:{b}/b/releases/download"
    );
    let out = s.update(&list, &[]);
    assert!(
        out.status.success(),
        "{} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(s.updated(), "the highest release, not the first host's");
}

/// A host that names the release but does not have its files hands over to the next; a host whose manifest is signed by another key (a
/// squatter on an address) is passed by, never trusted and never in the way: the release another host serves is installed, and when no
/// host serves one that checks out, nothing is installed.
#[test]
fn a_host_without_the_files_or_with_a_wrong_signature_hands_over_to_the_next() {
    let Some(s) = scratch() else { return };
    let url = |p: u16, prefix: &str| format!("http://127.0.0.1:{p}{prefix}/releases/download");
    // Host A names 9.9.9 but has no files; host B has them.
    let a = serve_moved(
        HashMap::from([("/a/releases/tag/v9.9.9".to_string(), b"page".to_vec())]),
        "9.9.9",
        "/none",
        "/a",
    );
    let good = host_files(
        &s.dir,
        &s.key,
        "/b",
        "9.9.9",
        s.triple,
        &s.name,
        &s.new_program,
    );
    let b = serve_moved(good, "9.9.9", "/none", "/b");
    let out = s.update(&format!("{} {}", url(a, "/a"), url(b, "/b")), &[]);
    assert!(
        out.status.success(),
        "{} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(s.updated());
    // t-10451: A answers a clean "not found" (a repository's new address before its transfer): passed by without a word, since B gave it.
    assert!(
        !String::from_utf8_lossy(&out.stdout).contains("Not taken from"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );

    // t-10451: neither address has published it: then each is named, as not having it (yet), and nothing changes.
    fresh_copy(&s.program);
    let a = serve_moved(HashMap::new(), "9.9.9", "/none", "/a");
    let b = serve_moved(HashMap::new(), "9.9.9", "/none", "/b");
    let out = s.update(
        &format!("{} {}", url(a, "/a"), url(b, "/b")),
        &["--version", "9.9.9"],
    );
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success(), "{said}");
    for host in ["/a/releases/download", "/b/releases/download"] {
        assert!(
            said.contains(&format!(
                "{host}, release 9.9.9: it has not published it (yet)."
            )),
            "{host}: {said}"
        );
    }
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("No address has published this release yet."),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(s.untouched());

    // t-10451: only a clean "not found" is quiet: an address whose signed list fails otherwise (here a 503) is still named, while B gives it.
    fresh_copy(&s.program);
    let a = serve_with_unavailable_once(
        HashMap::new(),
        "9.9.9",
        Some("/releases/download/v9.9.9/agora-manifest.json".into()),
    );
    let good = host_files(
        &s.dir,
        &s.key,
        "/b",
        "9.9.9",
        s.triple,
        &s.name,
        &s.new_program,
    );
    let b = serve_moved(good, "9.9.9", "/none", "/b");
    let a_url = format!("http://127.0.0.1:{a}/releases/download");
    let out = s.update(
        &format!("{a_url} {}", url(b, "/b")),
        &["--version", "9.9.9"],
    );
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{said}");
    assert!(
        said.contains(&format!(
            "Not taken from {a_url}, release 9.9.9: it could not be fetched whole."
        )),
        "{said}"
    );
    assert!(s.updated());

    // A names a HIGHER release (9.9.99) under a manifest another key signed: refused, left out, and B's 9.9.9 is installed (said once).
    fresh_copy(&s.program);
    let other = keygen(&s.dir, "other");
    let forged = host_files(
        &s.dir,
        &other,
        "/a",
        "9.9.99",
        s.triple,
        &s.name,
        &s.new_program,
    );
    let a = serve_moved(forged, "9.9.99", "/none", "/a");
    let good = host_files(
        &s.dir,
        &s.key,
        "/b",
        "9.9.9",
        s.triple,
        &s.name,
        &s.new_program,
    );
    let b = serve_moved(good, "9.9.9", "/none", "/b");
    let out = s.update(&format!("{} {}", url(a, "/a"), url(b, "/b")), &[]);
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{said} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        said.contains("release 9.9.99: its signature did not check out.")
            && said.contains("/a/releases/download, release 9.9.99"),
        "the address that was passed by is named: {said}"
    );
    assert!(
        said.contains("Release 9.9.99 could not be had whole")
            && said.contains("release 9.9.9 is tried instead"),
        "{said}"
    );
    assert!(s.updated());

    // Every host forged: refused for what it is (a signature), the program as it was.
    fresh_copy(&s.program);
    let a = serve_moved(
        host_files(
            &s.dir,
            &other,
            "/a",
            "9.9.9",
            s.triple,
            &s.name,
            &s.new_program,
        ),
        "9.9.9",
        "/none",
        "/a",
    );
    let b = serve_moved(
        host_files(
            &s.dir,
            &other,
            "/b",
            "9.9.9",
            s.triple,
            &s.name,
            &s.new_program,
        ),
        "9.9.9",
        "/none",
        "/b",
    );
    let out = s.update(&format!("{} {}", url(a, "/a"), url(b, "/b")), &[]);
    assert!(
        !out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("signature"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(s.untouched());
}

/// The doctor line names the host and where it came from; a `release-url` file in the data folder is used when nothing else is set.
#[test]
fn doctor_says_which_release_host_is_used_and_why() {
    let home = Folder::new();
    fake_agent_bin::hide_installed_host(home.as_ref(), &home.as_ref().join("manifests"));
    let doctor = |env: Option<&str>| {
        let mut c = Command::new(AGORA);
        c.arg("doctor")
            .env("AGORA_HOME", home.as_os_str())
            .envs(login_stand_in::env())
            .env("AGORA_LANG", "en")
            .env_remove("AGORA_RELEASE_URL");
        if let Some(e) = env {
            c.env("AGORA_RELEASE_URL", e);
        }
        String::from_utf8_lossy(&c.output().unwrap().stdout).to_string()
    };
    assert!(doctor(None).contains("agorawing/agora"), "{}", doctor(None));
    assert!(doctor(Some("https://mirror.test/r/download"))
        .contains("https://mirror.test/r/download (set by the AGORA_RELEASE_URL variable)"));
    std::fs::write(home.join("release-url"), "https://file.test/r/download\n").unwrap();
    assert!(doctor(None).contains("https://file.test/r/download (set in the release-url file"));
}

#[test]
fn a_forged_claim_of_a_newer_release_leaves_a_program_that_is_up_to_date_up_to_date() {
    let Some(s) = scratch() else {
        return;
    };
    let url = |p: u16, prefix: &str| format!("http://127.0.0.1:{p}{prefix}/releases/download");
    let other = keygen(&s.dir, "other");
    let current = env!("CARGO_PKG_VERSION");
    // A names a higher release under a manifest another key signed; B names exactly this program's release (nothing to take).
    let forged = host_files(
        &s.dir,
        &other,
        "/a",
        "9.9.99",
        s.triple,
        &s.name,
        &s.new_program,
    );
    let a = serve_moved(forged, "9.9.99", "/none", "/a");
    let b = serve_moved(
        HashMap::from([(format!("/b/releases/tag/v{current}"), b"page".to_vec())]),
        current,
        "/none",
        "/b",
    );
    let hosts = format!("{} {}", url(a, "/a"), url(b, "/b"));

    // update: up to date, exit 0, the forged address named, the program as it was.
    let out = s.update(&hosts, &[]);
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{said} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        said.contains("release 9.9.99: its signature did not check out.") && said.contains(current),
        "{said}"
    );
    assert!(s.untouched());

    // --check never announces the unverified claim as available.
    let out = s.update(&hosts, &["--check"]);
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{said}");
    assert!(
        !said.to_lowercase().contains("is available"),
        "a claim no signature backs is not announced: {said}"
    );

    // --check with a signed higher release on another host announces that one, and a forged-only list is not announced at all.
    let good = host_files(
        &s.dir,
        &s.key,
        "/c",
        "9.9.9",
        s.triple,
        &s.name,
        &s.new_program,
    );
    let c = serve_moved(good, "9.9.9", "/none", "/c");
    let out = s.update(&format!("{} {}", url(a, "/a"), url(c, "/c")), &["--check"]);
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{said}");
    assert!(
        said.contains("Agora 9.9.9 is available") && !said.contains("Agora 9.9.99 is available"),
        "{said}"
    );
    let out = s.update(&url(a, "/a"), &["--check"]);
    assert!(
        !out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

/// `--check --version`: the running version is said to be here already, without asking any address; another one is offered with the
/// command that installs exactly it, not the newest.
#[test]
fn update_check_of_a_named_version_says_what_is_true_of_that_version() {
    let Some(s) = scratch() else { return };
    let current = env!("CARGO_PKG_VERSION");
    let gone = "http://127.0.0.1:1/releases/download";
    for named in [current.to_string(), format!("v{current}")] {
        let out = s.update(gone, &["--check", "--version", &named]);
        assert!(out.status.success(), "{named}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            format!("This is already Agora {current}.")
        );
    }
    for other in ["9.9.9", "0.0.2"] {
        let files = host_files(
            &s.dir,
            &s.key,
            "/a",
            other,
            s.triple,
            &s.name,
            &s.new_program,
        );
        let port = serve_moved(files, "9.9.99", "/none", "/a");
        let host = format!("http://127.0.0.1:{port}/a/releases/download");
        let out = s.update(&host, &["--check", "--version", other]);
        assert!(out.status.success(), "{other}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            format!(
                "Agora {other} is available (this is {current}). Run \"agora update --version {other}\" to install it."
            )
        );
    }
    assert!(s.untouched());
}

/// A machine with no pinned key file asks under the built-in release key, as `agora update` does: `--check` against a host whose
/// signed list another key signed does not announce its release, and fails for what it is (a signature).
#[test]
fn update_check_without_a_key_file_does_not_announce_a_release_the_built_in_key_did_not_sign() {
    let Some(s) = scratch() else {
        return;
    };
    let other = keygen(&s.dir, "other");
    let forged = host_files(
        &s.dir,
        &other,
        "/a",
        "9.9.99",
        s.triple,
        &s.name,
        &s.new_program,
    );
    let a = serve_moved(forged, "9.9.99", "/none", "/a");
    // No --release-key and an empty data folder: no key file, so the built-in key is the one asked.
    let out = output(
        Command::new(&s.program)
            .args(["update", "--check", "--release-url"])
            .arg(format!("http://127.0.0.1:{a}/a/releases/download"))
            .env("AGORA_HOME", &s.home)
            .envs(login_stand_in::env())
            .env("AGORA_LANG", "en")
            .env("no_proxy", "127.0.0.1"),
    );
    assert!(!s.home.join("release-key").exists());
    let said = String::from_utf8_lossy(&out.stdout);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && !said.contains("is available") && err.contains("signature"),
        "{said} {err}"
    );
    assert!(s.untouched());
}

/// `agora update` typed by a person: on a pseudo-terminal, with `path` as their PATH. What it printed, once it ended well.
fn update_on_a_terminal(
    s: &Scratch,
    program: &Path,
    hosts: &str,
    extra: &[&str],
    path: &std::ffi::OsStr,
) -> String {
    let mut argv = vec![program.display().to_string(), "update".into()];
    argv.extend(["--release-key".into(), s.signers.display().to_string()]);
    argv.extend(extra.iter().map(|a| a.to_string()));
    let mut pty = agora_platform::spawn(&agora_platform::PtyConfig {
        argv,
        cwd: None,
        env: login_stand_in::pty_env(vec![
            ("AGORA_RELEASE_URL".into(), hosts.into()),
            ("AGORA_HOME".into(), s.home.display().to_string()),
            ("AGORA_LANG".into(), "en".into()),
            ("PATH".into(), path.to_string_lossy().into_owned()),
            ("no_proxy".into(), "127.0.0.1".into()),
        ]),
        // Wide: a path is not cut into two lines.
        cols: 500,
        rows: 40,
        limits: agora_platform::ProcessLimits::default(),
        sandbox: None,
        identity: None,
        // The tests themselves may run in an agent's terminal, whose updates make no second name.
        env_remove: vec!["AGORA_AGENT_SOCKET".into(), "SUDO_USER".into()],
        pass: None,
        spawned: None,
    })
    .unwrap();
    let mut seen = String::new();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let mut status = None;
    loop {
        match pty
            .output()
            .recv_timeout(std::time::Duration::from_millis(100))
        {
            Ok(b) => seen.push_str(&String::from_utf8_lossy(&b)),
            // Nothing more to read after the end.
            Err(_) if status.is_some() => break,
            Err(_) => status = pty.try_wait().unwrap(),
        }
        assert!(std::time::Instant::now() < end, "still runs: {seen:?}");
    }
    assert!(status.is_some_and(|s| s.success()), "{seen:?}");
    seen
}

/// t-14167: the version that installed this one may not have known the second name, so an update that finds nothing newer makes it: for a
/// person at a terminal, where it hides nothing, once, and never with `--check`.
#[test]
fn an_update_with_nothing_to_install_makes_a_missing_second_name() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let Some(mut s) = scratch() else { return };
    let exe = std::env::consts::EXE_SUFFIX;
    let (bin, theirs) = (s.dir.join("bin"), s.dir.join("theirs"));
    for d in [&bin, &theirs] {
        std::fs::create_dir_all(d).unwrap();
    }
    s.program = bin.join(format!("agora{exe}"));
    fresh_copy(&s.program);
    let second = bin.join(format!("wing{exe}"));
    let there = || std::fs::symlink_metadata(&second).is_ok();
    let current = env!("CARGO_PKG_VERSION");
    let files = host_files(
        &s.dir,
        &s.key,
        "",
        current,
        s.triple,
        &s.name,
        &s.new_program,
    );
    let hosts = format!(
        "http://127.0.0.1:{}/releases/download",
        serve(files, current)
    );
    // The PATH of this run without any `wing` the machine itself has, and the same behind a person's own `wing`.
    let own = std::env::var_os("PATH").unwrap();
    let clean: Vec<PathBuf> = std::env::split_paths(&own)
        .filter(|d| {
            ["", ".exe", ".com", ".cmd", ".bat"]
                .iter()
                .all(|end| std::fs::symlink_metadata(d.join(format!("wing{end}"))).is_err())
        })
        .collect();
    let path = std::env::join_paths(&clean).unwrap();
    std::fs::write(theirs.join(format!("wing{exe}")), b"theirs").unwrap();
    let behind = std::env::join_paths(clean.iter().chain([&theirs])).unwrap();
    let newest = format!("Agora {current} is the newest release.");

    // No terminal: whose PATH this is is not known.
    let out = s.update(&hosts, &[]);
    assert!(String::from_utf8_lossy(&out.stdout).contains(&newest));
    assert!(!there(), "made without a terminal");
    for (extra, path, why) in [
        (&["--check"][..], &path, "made by --check"),
        (&[][..], &behind, "made beside a person's own wing"),
    ] {
        let said = update_on_a_terminal(&s, &s.program, &hosts, extra, path);
        assert!(said.contains(&newest), "{said:?}");
        assert!(!there(), "{why}: {said:?}");
    }
    let said = update_on_a_terminal(&s, &s.program, &hosts, &[], &path);
    assert!(said.contains(&newest), "{said:?}");
    assert!(
        said.contains("is a second name of this program"),
        "{said:?}"
    );
    assert!(there(), "{said:?}");
    assert!(agora_platform::same_bytes(&second, &s.program));
    assert!(s.untouched());
    // Once: it is there now.
    let said = update_on_a_terminal(&s, &s.program, &hosts, &[], &path);
    assert!(said.contains(&newest), "{said:?}");
    assert!(!said.contains("second name"), "{said:?}");
}

/// An update beside another agent, confined as the node confines one, that puts its own file in the place of the fetched program once
/// that program was checked and is asked for its version. `home`: whether the data folder is there (the download then lies in it) or not
/// (then in the temp folder, here in the `/tmp` that every confined agent may write). Whether the agent could, whether what is installed
/// is the release's program, and what the update said.
#[cfg(unix)]
fn update_beside_an_agent_that_swaps(home: bool) -> Option<(bool, bool, String)> {
    let mut s = scratch()?;
    // The release's own, properly signed program: it takes its time to say its version, as a real one may.
    s.new_program = b"#!/bin/sh\nd=$(dirname \"$0\"); echo x > \"$d/asked\"; i=0\nwhile [ ! -e \"$TMPDIR/wt/did\" ] && [ $i -lt 30 ]; do sleep 0.1; i=$((i+1)); done\ncase \"$1\" in --version) echo 'Agora 9.9.9';; *) echo updated-program;; esac\n".to_vec();
    if !home {
        std::fs::remove_dir(&s.home).unwrap();
    }
    let tmp = PathBuf::from(format!("/tmp/agora-swap-{}-{home}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("wt")).unwrap();
    let files = host_files(
        &s.dir,
        &s.key,
        "",
        "9.9.9",
        s.triple,
        &s.name,
        &s.new_program,
    );
    let port = serve(files, "9.9.9");
    // Another agent, confined exactly as the node confines one: it may write its worktree and all of /tmp.
    let policy = agora_node::sandbox::SandboxPolicy {
        level: agora_node::sandbox::Level::Worktree,
        ..Default::default()
    };
    let profile = policy
        .profile("shy", None, &tmp.join("wt"), "/bin/sh")
        .unwrap();
    let work = s.home.join("update-work");
    // The program says beside itself that it is asked: beside the installed one, or, as before, in the folder it was fetched into.
    let script = format!(
        "i=0; while [ $i -lt 100 ]; do for d in {t}/agora-update-* {w}/agora-update-*; do \\
         if [ -e \"$d/{n}\" ] && {{ [ -e \"$d/asked\" ] || [ -e {o}/asked ]; }}; then \\
         printf '#!/bin/sh\\necho planted\\n' > \"$d/new\" && /bin/mv \"$d/new\" \"$d/{n}\" && echo x > {t}/wt/did; exit; \\
         fi; done; sleep 0.1; i=$((i+1)); done",
        t = tmp.display(),
        w = work.display(),
        n = s.name,
        o = s.dir.display(),
    );
    let mut agent = Command::new("/bin/sh");
    agent.args(["-c", &script]);
    let _git = agora_platform::confine_command(&mut agent, &profile).unwrap();
    let mut agent = agent
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let out = output(
        Command::new(&s.program)
            .arg("update")
            .args(["--release-key", &s.signers.to_string_lossy()])
            .env(
                "AGORA_RELEASE_URL",
                format!("http://127.0.0.1:{port}/releases/download"),
            )
            .env("AGORA_HOME", &s.home)
            .env("TMPDIR", &tmp)
            .envs(login_stand_in::env())
            .env("AGORA_LANG", "en")
            .env("no_proxy", "127.0.0.1"),
    );
    let _ = agent.kill();
    let _ = agent.wait();
    let did = tmp.join("wt/did").exists();
    let is_release = s.updated();
    assert_eq!(copies_beside(&s), 0, "the copy beside the program stays");
    if let Some(temp) = agora_node::sandbox::agent_temp(&tmp.join("wt")) {
        let _ = std::fs::remove_dir_all(temp);
    }
    let _ = std::fs::remove_dir_all(&tmp);
    let said = format!(
        "{:?} {} {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Some((did, is_release, said))
}

/// t-18525: what is installed is what was checked, also when the download had to go to the shared temp folder.
#[cfg(unix)]
#[test]
fn the_installed_program_is_the_checked_one_whatever_happens_to_the_fetched_file() {
    if !agora_platform::sandbox_supported() {
        eprintln!("skipped: no confinement here");
        return;
    }
    let Some((did, release, said)) = update_beside_an_agent_that_swaps(true) else {
        return;
    };
    assert!(
        !did && release,
        "the data folder is closed to agents: {said}"
    );
    let (did, release, said) = update_beside_an_agent_that_swaps(false).unwrap();
    assert!(did, "the agent did not reach the fetched file: {said}");
    assert!(release, "another program was installed: {said}");
}

/// The copies of a new program that updates left beside the program.
#[cfg(unix)]
fn copies_beside(s: &Scratch) -> usize {
    let name = format!("{}.new", s.program.file_name().unwrap().to_string_lossy());
    std::fs::read_dir(&s.dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&name))
        .count()
}

/// t-18525: without a data folder no lock keeps two updates apart. The second starts while the first one's checked copy lies beside the
/// program and is asked for its version; neither takes the other's away.
#[cfg(unix)]
#[test]
fn two_updates_at_once_without_a_data_folder_leave_each_others_copy_alone() {
    let Some(mut s) = scratch() else {
        return;
    };
    // Asked for its version, a copy says so and answers only when the other one is asked too: both lie there, checked, at once. It gives
    // up before the update does (20 s) and then says no version, so the update fails.
    s.new_program = b"#!/bin/sh\n[ \"$1\" = --version ] || { echo updated-program; exit; }\nd=$(dirname \"$0\"); echo x > \"$d/asked-$$\"; i=0\nwhile [ $i -lt 150 ]; do set -- \"$d\"/asked-*; [ $# -ge 2 ] && { echo 'Agora 9.9.9'; exit; }; sleep 0.1; i=$((i+1)); done\necho 'the other update never came'; exit 1\n".to_vec();
    std::fs::remove_dir(&s.home).unwrap();
    let files = host_files(
        &s.dir,
        &s.key,
        "",
        "9.9.9",
        s.triple,
        &s.name,
        &s.new_program,
    );
    let port = serve(files, "9.9.9");
    let start = || {
        let mut update = Command::new(&s.program);
        update
            .arg("update")
            .args(["--release-key", &s.signers.to_string_lossy()])
            .env(
                "AGORA_RELEASE_URL",
                format!("http://127.0.0.1:{port}/releases/download"),
            )
            .env("AGORA_HOME", &s.home)
            .env("TMPDIR", s.dir.as_os_str())
            .envs(login_stand_in::env())
            .env("AGORA_LANG", "en")
            .env("no_proxy", "127.0.0.1")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        when_free(|| update.spawn())
    };
    let first = start();
    let asked = || {
        let files = std::fs::read_dir(&s.dir).unwrap().flatten();
        files
            .filter(|e| e.file_name().to_string_lossy().starts_with("asked-"))
            .count()
    };
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while asked() == 0 {
        assert!(std::time::Instant::now() < until, "the first never asked");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let second = start();
    for (which, update) in [("first", first), ("second", second)] {
        let out = update.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{which}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert_eq!(asked(), 2, "both copies were asked, each once");
    assert!(s.updated());
    assert_eq!(copies_beside(&s), 0);
}
