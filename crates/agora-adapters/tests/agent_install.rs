#![allow(clippy::unwrap_used)]
//! ADR-0087 rung 3: the installer against a fake agent, a fake fetcher and a hostname table. Nothing here uses the network. The
//! program the fake fetcher "downloads" is a shell script; on Windows, which starts none, it is a small program that carries the script
//! and does what it says (`support/stand_in.rs`, see [`bytes`]).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use agora_adapters::agent_install::{
    action, action_hash, blocked_address, compare_versions, curl_args, install, install_replanned,
    kept_versions, last_seen_version, mend_launchers, plan, plan_version, remember_list_version,
    Approval, Change, Code, Fault, FetchRequest, Fetcher, InstallError, Plan, Resolver,
    SignatureCheck, SshKeygen, Tools,
};
use agora_adapters::agent_packages::{verify_list, AgentList};
use ring::digest;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::json;

const PLATFORM: &str = "linux-x86_64";
const GOOD: &str = "#!/bin/sh\necho \"fake-agent 1.2.3\"\n";

struct Home(PathBuf);
impl Home {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "agora-install-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn agents(&self) -> PathBuf {
        self.0.join("agents")
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
/// The bytes of the program `script` stands for: the script itself, and on Windows a program that does what the script at its end says.
fn bytes(script: &str) -> Vec<u8> {
    if agora_platform::SHELL_SCRIPTS_RUN || !script.starts_with("#!/bin/sh\n") {
        return script.into();
    }
    static PROGRAM: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let mut program = PROGRAM
        .get_or_init(|| {
            // Kept beside this test program under a name made from its source: the processes some tests start need it at once too.
            let source = include_str!("support/stand_in.rs");
            let name = hex(digest::digest(&digest::SHA256, source.as_bytes()).as_ref());
            let me = std::env::current_exe().unwrap();
            let built = me.with_file_name(format!("stand-in-{}.exe", &name[..16]));
            if !built.exists() {
                let own = Home::new();
                let (rs, exe) = (own.0.join("stand_in.rs"), own.0.join("stand_in.exe"));
                std::fs::write(&rs, source).unwrap();
                let made = std::process::Command::new("rustc")
                    .args(["--edition", "2021", "-o"])
                    .args([&exe, &rs])
                    .output()
                    .unwrap();
                assert!(made.status.success(), "{made:?}");
                let aside = me.with_file_name(format!("stand-in-{}.tmp", std::process::id()));
                std::fs::copy(&exe, &aside).unwrap();
                let _ = std::fs::rename(&aside, &built);
            }
            std::fs::read(&built).unwrap()
        })
        .clone();
    program.push(b'\n');
    program.extend(script.bytes());
    program
}

fn sha(text: &str) -> String {
    hex(digest::digest(&digest::SHA256, &bytes(text)).as_ref())
}

struct Opts {
    version: &'static str,
    sha: String,
    cmd: Option<&'static str>,
    signature: bool,
    revoked: bool,
    platform: &'static str,
    /// The one program the entry provides (the launcher's name).
    provides: &'static str,
    /// Where the download is.
    url: &'static str,
    /// `version_policy = "range"` with this `min..=max` (else `track`).
    range: Option<(&'static str, &'static str)>,
}
impl Opts {
    fn new(version: &'static str, body: &str) -> Self {
        Self {
            version,
            sha: sha(body),
            cmd: None,
            signature: false,
            revoked: false,
            platform: PLATFORM,
            provides: "fake-agent",
            url: "https://agents.example.com/fake-agent",
            range: None,
        }
    }
    fn range(mut self, min: &'static str, max: &'static str) -> Self {
        self.range = Some((min, max));
        self
    }
}

/// A list signed by a fake key made from a public seed, opened by the real `verify_list`.
fn list(o: &Opts) -> AgentList {
    let (envelope, key) = signed_list(o, 3);
    verify_list(&envelope, &key, 1, 0).unwrap()
}

/// The fake publisher's key as the lists here name it.
fn publisher_key() -> String {
    hex(Ed25519KeyPair::from_seed_unchecked(&[2; 32])
        .unwrap()
        .public_key()
        .as_ref())
}

/// The signed envelope of list `version` and the root key that opens it.
fn signed_list(o: &Opts, version: u64) -> (String, String) {
    let root = Ed25519KeyPair::from_seed_unchecked(&[1; 32]).unwrap();
    let publisher = Ed25519KeyPair::from_seed_unchecked(&[2; 32]).unwrap();
    let mut dl = json!({"url": o.url, "sha256": o.sha});
    if let Some(c) = o.cmd {
        dl["cmd"] = json!(c);
    }
    if o.signature {
        dl["signature_url"] = json!("https://agents.example.com/fake-agent.sig");
        dl["signature_key"] = json!("vendor");
    }
    let mut payload = json!({
        "version": version, "expires_ms": 2_000_000_000_000_u64,
        "publishers": [{"id": "fake-official", "key": hex(publisher.public_key().as_ref()), "revoked": o.revoked}],
        "agents": [{
            "name": "fake-agent", "display": "Fake Agent",
            "changelog": "https://agents.example.com/changes", "homepage": "https://agents.example.com",
            "publisher": "fake-official", "version_policy": "track", "version": o.version,
            "provides": [o.provides],
            "verify": {"args": ["--version"], "regex": "fake-agent [0-9]+"},
            "installer": {"kind": "binary-download", "platforms": {o.platform: dl}},
        }],
    });
    if let Some((min, max)) = o.range {
        let entry = &mut payload["agents"][0];
        entry["version_policy"] = json!("range");
        entry["min"] = json!(min);
        entry["max"] = json!(max);
    }
    let payload = payload.to_string();
    let envelope =
        json!({"payload": payload, "sig": hex(root.sign(payload.as_bytes()).as_ref())}).to_string();
    (envelope, hex(root.public_key().as_ref()))
}

#[derive(Default)]
struct Net {
    /// url -> body
    bodies: BTreeMap<String, Vec<u8>>,
    requests: RefCell<Vec<(String, IpAddr)>>,
    hosts: BTreeMap<String, Vec<IpAddr>>,
}
impl Net {
    fn serving(body: &str) -> Self {
        let mut n = Net::default();
        n.bodies
            .insert("https://agents.example.com/fake-agent".into(), bytes(body));
        n.bodies.insert(
            "https://agents.example.com/fake-agent.sig".into(),
            b"sig".to_vec(),
        );
        n.hosts.insert(
            "agents.example.com".into(),
            vec!["93.184.216.34".parse().unwrap()],
        );
        n
    }
    fn resolving(mut self, ips: &[&str]) -> Self {
        self.hosts.insert(
            "agents.example.com".into(),
            ips.iter().map(|i| i.parse().unwrap()).collect(),
        );
        self
    }
}
impl Resolver for Net {
    fn resolve(&self, host: &str, _port: u16) -> io::Result<Vec<IpAddr>> {
        self.hosts
            .get(host)
            .cloned()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
    }
}
impl Fetcher for Net {
    fn fetch(&self, r: &FetchRequest<'_>, sink: &mut dyn Write) -> Result<(), InstallError> {
        self.requests.borrow_mut().push((r.url.to_string(), r.addr));
        let body = self.bodies.get(r.url).ok_or(InstallError {
            code: Code::DownloadFailed,
            detail: "http_status".into(),
        })?;
        sink.write_all(body).map_err(|_| InstallError {
            code: Code::DownloadFailed,
            detail: "stopped".into(),
        })
    }
}
struct Sig(bool);
impl SignatureCheck for Sig {
    fn check(&self, _: &Path, _: &Path, _: &Path) -> Result<(), InstallError> {
        if self.0 {
            Ok(())
        } else {
            Err(InstallError {
                code: Code::SignatureInvalid,
                detail: "bad_signature".into(),
            })
        }
    }
}

fn tools<'a>(n: &'a Net, s: &'a Sig) -> Tools<'a> {
    Tools::new(n, n, s)
}
fn approval(p: &Plan) -> Approval {
    Approval::typed(p, "fake-agent", Some(&p.version)).unwrap()
}
fn run(
    home: &Home,
    o: &Opts,
    body: &str,
) -> Result<agora_adapters::agent_install::Outcome, InstallError> {
    let l = list(o);
    let p = plan(&l, "fake-agent", o.platform, &home.0)?;
    let net = Net::serving(body);
    install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true)))
}
fn nothing_live(home: &Home, version: &str) {
    let a = home.agents();
    assert!(
        !a.join("fake-agent").join(version).exists(),
        "version folder left"
    );
    assert!(
        std::fs::read_dir(&a)
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().starts_with(".tmp-")),
        "temporary folder left"
    );
}
/// The install lock is released: the file stays (it is never removed), empty, and free.
fn released(home: &Home) -> bool {
    std::fs::read_to_string(home.agents().join(".lock")).is_ok_and(|t| t.is_empty())
}
/// The program's file name in a version folder, as this system names it.
fn program() -> String {
    format!("fake-agent{}", agora_platform::EXECUTABLE_SUFFIX)
}
/// What the launcher leads to: the link's target, or on Windows, where it is a copy, the copy's bytes (so the versions a test installs
/// must differ).
fn leads_to(home: &Home) -> Vec<u8> {
    let launcher = launcher(home);
    match std::fs::read_link(&launcher) {
        Ok(target) => target.to_string_lossy().into_owned().into_bytes(),
        Err(_) => std::fs::read(&launcher).unwrap(),
    }
}
fn launcher(home: &Home) -> PathBuf {
    home.agents().join("bin").join(program())
}

#[test]
fn a_verified_download_is_installed_and_linked() {
    let home = Home::new();
    let o = run(&home, &Opts::new("1.2.3", GOOD), GOOD).unwrap();
    assert_eq!(o.version, "1.2.3");
    assert!(!o.unchanged);
    assert!(o.dir.join(program()).is_file());
    assert!(launcher(&home).exists());
    assert_eq!(
        agora_adapters::agent_install::installed_version(&home.0, "fake-agent").as_deref(),
        Some("1.2.3")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode(&o.dir), 0o700);
        assert_eq!(mode(&o.dir.join("fake-agent")), 0o700);
        assert_eq!(mode(&home.agents()), 0o700);
        // The launcher is a relative link into the version folder.
        let target = std::fs::read_link(launcher(&home)).unwrap();
        assert!(target.is_relative() && target.ends_with("fake-agent"));
    }
    // The lock is released.
    assert!(released(&home));
    nothing_live(&home, "none");
}

#[test]
fn installing_the_same_version_again_changes_nothing() {
    let home = Home::new();
    run(&home, &Opts::new("1.2.3", GOOD), GOOD).unwrap();
    let l = list(&Opts::new("1.2.3", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    assert_eq!(p.change, Change::Same);
    let net = Net::default();
    let o = install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).unwrap();
    assert!(o.unchanged);
    assert!(net.requests.borrow().is_empty());
}

#[test]
fn a_wrong_checksum_installs_nothing() {
    let home = Home::new();
    let mut o = Opts::new("1.2.3", GOOD);
    o.sha = sha("something else");
    let e = run(&home, &o, GOOD).unwrap_err();
    assert_eq!(e.code, Code::ChecksumMismatch);
    nothing_live(&home, "1.2.3");
    assert!(!launcher(&home).exists());
    assert_eq!(e.code.code(), "agent.install.checksum_mismatch");
}

#[test]
fn an_empty_download_is_not_a_match_even_for_the_hash_of_nothing() {
    let home = Home::new();
    let mut o = Opts::new("1.2.3", "");
    o.sha = sha("");
    assert_eq!(run(&home, &o, "").unwrap_err().code, Code::ChecksumMismatch);
}

#[test]
fn a_bad_signature_a_missing_key_and_a_good_signature() {
    let home = Home::new();
    let mut o = Opts::new("1.2.3", GOOD);
    o.signature = true;
    let l = list(&o);
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    assert_eq!(p.signature.as_ref().unwrap().1, "vendor");
    let net = Net::serving(GOOD);
    // No key file: refused before any download.
    let e = install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).unwrap_err();
    assert_eq!(
        (e.code, e.detail.as_str()),
        (Code::SignatureInvalid, "key_missing")
    );
    assert!(net.requests.borrow().is_empty());
    std::fs::create_dir_all(home.0.join("agent-keys")).unwrap();
    std::fs::write(home.0.join("agent-keys").join("vendor.pub"), "x").unwrap();
    let e = install(&p, &approval(&p), &home.0, &tools(&net, &Sig(false))).unwrap_err();
    assert_eq!(e.code, Code::SignatureInvalid);
    nothing_live(&home, "1.2.3");
    assert!(!launcher(&home).exists());
    install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).unwrap();
    assert!(launcher(&home).exists());
}

#[test]
fn the_real_ssh_signature_check_accepts_a_signature_and_refuses_a_changed_file() {
    // Needs ssh-keygen; a machine without it skips (the CLI reports `tool_missing` there).
    let dir = Home::new();
    let key = dir.0.join("key");
    let made = std::process::Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "t", "-f"])
        .arg(&key)
        .output();
    if !made.is_ok_and(|o| o.status.success()) {
        return;
    }
    let file = dir.0.join("data");
    std::fs::write(&file, "program").unwrap();
    let signed = std::process::Command::new("ssh-keygen")
        .args(["-Y", "sign", "-n", "file", "-f"])
        .arg(&key)
        .arg(&file)
        .output()
        .unwrap();
    if !signed.status.success() {
        return;
    }
    let public = std::fs::read_to_string(dir.0.join("key.pub")).unwrap();
    let allowed = dir.0.join("allowed");
    std::fs::write(&allowed, format!("agora-agent {public}")).unwrap();
    let sig = dir.0.join("data.sig");
    assert!(SshKeygen.check(&allowed, &file, &sig).is_ok());
    std::fs::write(&file, "program!").unwrap();
    assert_eq!(
        SshKeygen.check(&allowed, &file, &sig).unwrap_err().code,
        Code::SignatureInvalid
    );
}

#[test]
fn a_platform_the_entry_does_not_list_is_refused() {
    let home = Home::new();
    let l = list(&Opts::new("1.2.3", GOOD));
    let e = plan(&l, "fake-agent", "darwin-aarch64", &home.0).unwrap_err();
    assert_eq!(e.code, Code::UnsupportedPlatform);
    assert_eq!(e.code.code(), "agent.install.unsupported_platform");
    assert_eq!(
        plan(&l, "unknown", PLATFORM, &home.0).unwrap_err().code,
        Code::NotOffered
    );
}

#[test]
fn a_revoked_publisher_is_refused() {
    let home = Home::new();
    let mut o = Opts::new("1.2.3", GOOD);
    o.revoked = true;
    let e = run(&home, &o, GOOD).unwrap_err();
    assert_eq!(
        (e.code, e.detail.as_str()),
        (Code::Revoked, "fake-official")
    );
}

const TAR_GZ: &str = "https://agents.example.com/fake-agent-1.2.3-linux.tar.gz";

/// A `.tar.gz` of `(raw name, content)` plain files, the names written into the headers as they are (so `..` gets through).
fn tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut raw = Vec::new();
    for (name, data) in files {
        let mut h = tar::Header::new_old();
        h.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
        h.set_entry_type(tar::EntryType::Regular);
        h.set_mode(0o755);
        h.set_size(data.len() as u64);
        h.set_cksum();
        raw.extend_from_slice(h.as_bytes());
        raw.extend_from_slice(data);
        raw.resize(raw.len().div_ceil(512) * 512, 0);
    }
    raw.extend_from_slice(&[0u8; 1024]);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&raw).unwrap();
    gz.finish().unwrap()
}

/// [`run`] for an entry whose download is the archive `body` at [`TAR_GZ`] with the program at `cmd`.
fn run_archive(
    home: &Home,
    body: &[u8],
    cmd: &'static str,
) -> Result<agora_adapters::agent_install::Outcome, InstallError> {
    let mut o = Opts::new("1.2.3", "");
    o.sha = hex(digest::digest(&digest::SHA256, body).as_ref());
    o.cmd = Some(cmd);
    o.url = TAR_GZ;
    let l = list(&o);
    let p = plan(&l, "fake-agent", o.platform, &home.0)?;
    let mut net = Net::serving("");
    net.bodies.insert(TAR_GZ.into(), body.to_vec());
    install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true)))
}

#[test]
fn only_a_tar_gz_archive_is_read_so_far() {
    let home = Home::new();
    for (url, word) in [
        ("https://agents.example.com/fake-agent.zip", "zip"),
        ("https://agents.example.com/fake-agent.7z", "archive"),
    ] {
        let mut o = Opts::new("1.2.3", GOOD);
        o.cmd = Some("bin/fake-agent");
        o.url = url;
        let e = run(&home, &o, GOOD).unwrap_err();
        assert_eq!(
            (e.code, e.detail.as_str()),
            (Code::UnsupportedFormat, word),
            "{url}"
        );
    }
}

#[test]
fn the_program_a_tar_gz_names_is_installed_and_verified() {
    let home = Home::new();
    let body = tar_gz(&[
        ("README.md", b"read me"),
        ("./fake-agent-1.2.3/bin/fake-agent", &bytes(GOOD)),
    ]);
    let o = run_archive(&home, &body, "fake-agent-1.2.3/bin/fake-agent").unwrap();
    assert_eq!(o.version, "1.2.3");
    assert_eq!(std::fs::read(o.dir.join(program())).unwrap(), bytes(GOOD));
    // Only the program (and the record of its install, ADR-0142 Amendment A): nothing else of the archive, and not the archive itself.
    let mut names: Vec<String> = std::fs::read_dir(&o.dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, [".agora-origin".to_string(), program()]);
    assert!(launcher(&home).exists());
    assert!(released(&home));
    nothing_live(&home, "none");
}

/// A `cmd` with a leading `.` folder (`./fake-agent-1.2.3/bin/fake-agent`, as the signed lists spell the programs of Cursor, Amp and
/// Autohand) installs like any other, and the action a person signs names it as the list does.
#[test]
fn a_cmd_with_a_leading_dot_folder_installs_and_is_signed_as_listed() {
    const CMD: &str = "./fake-agent-1.2.3/bin/fake-agent";
    let home = Home::new();
    let body = tar_gz(&[("fake-agent-1.2.3/bin/fake-agent", &bytes(GOOD))]);
    let mut o = Opts::new("1.2.3", "");
    o.sha = hex(digest::digest(&digest::SHA256, &body).as_ref());
    o.cmd = Some(CMD);
    o.url = TAR_GZ;
    let p = plan(&list(&o), "fake-agent", o.platform, &home.0).unwrap();
    assert_eq!(action(&p, "n1", 3).archive_path, CMD);
    let done = run_archive(&home, &body, CMD).unwrap();
    assert_eq!(
        std::fs::read(done.dir.join(program())).unwrap(),
        bytes(GOOD)
    );
    assert!(launcher(&home).exists());
}

#[test]
fn a_crafted_or_wrong_archive_installs_nothing() {
    let good = bytes(GOOD);
    let home = Home::new();
    for (files, cmd, word) in [
        (
            vec![
                ("../fake-agent", good.as_slice()),
                ("bin/fake-agent", good.as_slice()),
            ],
            "bin/fake-agent",
            "archive_unsafe_path",
        ),
        (
            vec![("bin/other", good.as_slice())],
            "bin/fake-agent",
            "archive_program_missing",
        ),
        (
            vec![
                ("bin/fake-agent", good.as_slice()),
                ("bin/fake-agent", b"evil".as_slice()),
            ],
            "bin/fake-agent",
            "archive_duplicate",
        ),
    ] {
        let e = run_archive(&home, &tar_gz(&files), cmd).unwrap_err();
        assert_eq!((e.code, e.detail.as_str()), (Code::UnsupportedFormat, word));
        nothing_live(&home, "1.2.3");
        assert!(!launcher(&home).exists());
    }
    // A download that is not a gzip stream at all, though its hash matches the list.
    let e = run_archive(&home, b"not an archive", "bin/fake-agent").unwrap_err();
    assert_eq!(
        (e.code, e.detail.as_str()),
        (Code::UnsupportedFormat, "archive_unreadable")
    );
    nothing_live(&home, "1.2.3");
}

#[test]
fn private_and_special_addresses_are_never_downloaded_from() {
    let blocked = [
        "127.0.0.1",
        "127.8.9.1",
        "10.0.0.1",
        "172.16.5.5",
        "192.168.1.1",
        "169.254.169.254",
        "100.64.0.1",
        "100.127.255.255",
        "0.0.0.0",
        "224.0.0.1",
        "255.255.255.255",
        "192.0.0.8",
        "198.18.0.1",
        "240.0.0.1",
        "::1",
        "::",
        "fc00::1",
        "fd12:3456::1",
        "fe80::1",
        "::ffff:10.0.0.1",
        "::ffff:127.0.0.1",
        "::ffff:169.254.169.254",
        "64:ff9b::a00:1",
        "2002:a00:1::1",
        "2001:db8::1",
        "ff02::1",
        "fec0::1",
        "::10.0.0.1",
    ];
    for ip in blocked {
        assert!(
            blocked_address(ip.parse().unwrap()),
            "{ip} should be refused"
        );
    }
    for ip in [
        "93.184.216.34",
        "8.8.8.8",
        "1.1.1.1",
        "2606:4700:4700::1111",
        "::ffff:8.8.8.8",
        "100.128.0.1",
    ] {
        assert!(!blocked_address(ip.parse().unwrap()), "{ip} should pass");
    }
    // Through the whole install, with a name table that points a public-looking name at each.
    let home = Home::new();
    let l = list(&Opts::new("1.2.3", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    for ip in blocked {
        let net = Net::serving(GOOD).resolving(&[ip]);
        let e = install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).unwrap_err();
        assert_eq!(
            (e.code, e.detail.as_str()),
            (Code::DownloadFailed, "blocked_address"),
            "{ip}"
        );
        assert!(net.requests.borrow().is_empty(), "{ip} was requested");
    }
    // One private answer among public ones refuses the name (the start of a rebinding trick).
    let net = Net::serving(GOOD).resolving(&["93.184.216.34", "10.0.0.1"]);
    let e = install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).unwrap_err();
    assert_eq!(e.detail, "blocked_address");
    // A name that does not resolve.
    let mut net = Net::serving(GOOD);
    net.hosts.clear();
    assert_eq!(
        install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true)))
            .unwrap_err()
            .detail,
        "resolve"
    );
    nothing_live(&home, "1.2.3");
}

#[test]
fn the_checked_address_is_the_one_requested() {
    let home = Home::new();
    let l = list(&Opts::new("1.2.3", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    let net = Net::serving(GOOD).resolving(&["93.184.216.34", "93.184.216.35"]);
    install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).unwrap();
    assert_eq!(
        net.requests.borrow()[0].1,
        "93.184.216.34".parse::<IpAddr>().unwrap()
    );
}

#[test]
fn addresses_that_are_not_plain_https_names_are_refused() {
    let home = Home::new();
    let l = list(&Opts::new("1.2.3", GOOD));
    let base = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    for url in [
        "http://agents.example.com/x",
        "https://user@agents.example.com/x",
        "https://agents.example.com:0/x",
        "https://agents.example.com:99999/x",
        "https://93.184.216.34/x",
        "https://[::1]/x",
        "https://localhost/x",
        "ftp://agents.example.com/x",
    ] {
        let mut p = base.clone();
        p.url = url.into();
        let net = Net::serving(GOOD);
        let e = install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).unwrap_err();
        assert_eq!(e.code, Code::DownloadFailed, "{url}");
        assert!(net.requests.borrow().is_empty(), "{url}");
    }
}

#[test]
fn curl_gets_the_pin_the_protocol_limits_and_no_redirects() {
    let r = FetchRequest {
        url: "https://agents.example.com:8443/a",
        host: "agents.example.com",
        port: 8443,
        addr: "93.184.216.34".parse().unwrap(),
        max_bytes: 1000,
        timeout_secs: 60,
    };
    let a = curl_args(&r);
    assert_eq!(a[0], "-q", "a .curlrc is ignored: -q must come first");
    let has = |pair: &[&str]| a.windows(pair.len()).any(|w| w == pair);
    assert!(has(&["--resolve", "agents.example.com:8443:93.184.216.34"]));
    assert!(has(&["--proto", "=https"]) && has(&["--proto-redir", "=https"]));
    assert!(a.contains(&"--globoff".to_string()));
    assert!(has(&["--max-redirs", "0"]) && !a.iter().any(|x| x == "--location" || x == "-L"));
    assert!(
        has(&["--noproxy", "*"]) && has(&["--max-filesize", "1000"]) && has(&["--max-time", "60"])
    );
    assert!(a.contains(&"--fail".to_string()));
    assert_eq!(a.last().unwrap(), "https://agents.example.com:8443/a");
    let v6 = FetchRequest {
        addr: "2606:4700::1111".parse().unwrap(),
        ..r
    };
    assert!(curl_args(&v6).contains(&"agents.example.com:8443:[2606:4700::1111]".to_string()));
}

#[test]
fn a_download_over_the_limit_is_stopped_and_leaves_nothing() {
    let home = Home::new();
    let l = list(&Opts::new("1.2.3", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    let net = Net::serving(GOOD);
    let mut t = tools(&net, &Sig(true));
    t.max_download = 10;
    let e = install(&p, &approval(&p), &home.0, &t).unwrap_err();
    assert_eq!(
        (e.code, e.detail.as_str()),
        (Code::DownloadFailed, "too_large")
    );
    nothing_live(&home, "1.2.3");
}

#[test]
fn a_failed_verify_keeps_the_old_version_linked() {
    let home = Home::new();
    run(&home, &Opts::new("1.0.0", OLD), OLD).unwrap();
    let before = leads_to(&home);
    for (body, detail) in [
        ("#!/bin/sh\necho nothing useful\n", "no_match"),
        (
            "#!/bin/sh\necho \"fake-agent 2.0.0\"\nexit 3\n",
            "exit_status",
        ),
    ] {
        let e = run(&home, &Opts::new("2.0.0", body), body).unwrap_err();
        assert_eq!((e.code, e.detail.as_str()), (Code::VerifyFailed, detail));
        assert_eq!(leads_to(&home), before);
        assert_eq!(
            agora_adapters::agent_install::installed_version(&home.0, "fake-agent").as_deref(),
            Some("1.0.0")
        );
        nothing_live(&home, "2.0.0");
    }
    assert!(home
        .agents()
        .join("fake-agent")
        .join("1.0.0")
        .join(program())
        .is_file());
}

/// F2451 (gmktec/agent-2's reading, agent-113's assignment): the install wrote the program in its own process, and any other thread
/// that forked while the file was open for writing gave its child a copy of that descriptor until the child execs, so running the new
/// program to verify it was refused ("text file busy") for as long as that child took to exec. Here a sibling thread forks while the
/// downloaded bytes are open for writing and its child stays before exec for longer than the verify's limit: the program is made by a
/// child process from those bytes, so the verify still runs it at once.
///
/// The sibling's child holds a copy of every descriptor of this process while it waits, the install locks of other tests running at
/// the same time included, so the case runs alone in a process of its own (this test binary again, with only it selected).
#[cfg(unix)]
#[test]
fn a_fork_while_the_program_is_written_never_makes_its_verify_busy() {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "fork_while_the_program_is_written_alone",
            "--test-threads",
            "1",
            "--nocapture",
        ])
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && text.contains("1 passed"), "{text}");
}

/// The case of [`a_fork_while_the_program_is_written_never_makes_its_verify_busy`], run by it in a process of its own.
#[cfg(unix)]
#[test]
#[ignore = "run alone by a_fork_while_the_program_is_written_never_makes_its_verify_busy"]
fn fork_while_the_program_is_written_alone() {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    struct ForkDuringWrite<'a> {
        net: &'a Net,
        hold: Duration,
        sibling: RefCell<Option<std::thread::JoinHandle<()>>>,
    }
    impl Fetcher for ForkDuringWrite<'_> {
        fn fetch(&self, r: &FetchRequest<'_>, sink: &mut dyn Write) -> Result<(), InstallError> {
            self.net.fetch(r, sink)?;
            // The file the bytes went to is still open for writing: a sibling forks now, and its child says so before it waits.
            let (mut forked, mut tell) = std::io::pipe().unwrap();
            let hold = self.hold;
            let sibling = std::thread::spawn(move || {
                let mut cmd = std::process::Command::new("/bin/sh");
                cmd.args(["-c", "exit 0"]);
                // SAFETY: between fork and exec the child only writes one byte to a pipe and sleeps.
                unsafe {
                    cmd.pre_exec(move || {
                        let _ = tell.write(b"f");
                        std::thread::sleep(hold);
                        Ok(())
                    });
                }
                let _ = cmd.status();
            });
            let mut byte = [0u8; 1];
            forked.read_exact(&mut byte).unwrap();
            *self.sibling.borrow_mut() = Some(sibling);
            Ok(())
        }
    }
    let home = Home::new();
    let l = list(&Opts::new("1.0.0", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    let net = Net::serving(GOOD);
    let fetcher = ForkDuringWrite {
        net: &net,
        hold: Duration::from_millis(2500),
        sibling: RefCell::new(None),
    };
    let sig = Sig(true);
    let mut t = Tools::new(&net, &fetcher, &sig);
    t.verify_timeout = Duration::from_millis(1500);
    let got = install(&p, &approval(&p), &home.0, &t);
    if let Some(sibling) = fetcher.sibling.borrow_mut().take() {
        sibling.join().unwrap();
    }
    got.unwrap();
}

#[test]
fn verify_runs_with_a_scrubbed_environment_and_a_time_limit() {
    let home = Home::new();
    // The test process has a PATH with more in it; the program must not see it.
    let sh = "#!/bin/sh\nif [ \"$PATH\" = \"/usr/bin:/bin\" ] && [ -z \"$CARGO_HOME\" ] && [ -z \"$USER\" ]; then echo \"fake-agent 1\"; else echo \"leaked $PATH\"; fi\n";
    let windows = format!(
        "#!/bin/sh\nonly-path {}\n",
        agora_platform::safe_search_path()
    );
    let body = if agora_platform::SHELL_SCRIPTS_RUN {
        sh
    } else {
        windows.as_str()
    };
    run(&home, &Opts::new("1.0.0", body), body).unwrap();
    let slow = "#!/bin/sh\nexec sleep 30\n";
    let l = list(&Opts::new("1.0.1", slow));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    let net = Net::serving(slow);
    let mut t = tools(&net, &Sig(true));
    t.verify_timeout = Duration::from_millis(300);
    let started = std::time::Instant::now();
    let e = install(&p, &approval(&p), &home.0, &t).unwrap_err();
    assert_eq!(e.code, Code::Timeout);
    assert!(started.elapsed() < Duration::from_secs(8));
    nothing_live(&home, "1.0.1");
}

#[test]
fn an_older_version_needs_a_typed_go_back() {
    let home = Home::new();
    run(&home, &Opts::new("2.0.0", GOOD), GOOD).unwrap();
    let l = list(&Opts::new("1.0.0", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    assert_eq!(
        (p.change, p.installed.as_deref()),
        (Change::Downgrade, Some("2.0.0"))
    );
    assert_eq!(
        Approval::typed(&p, "fake-agent", None).unwrap_err().code,
        Code::Downgrade
    );
    assert_eq!(
        Approval::typed(&p, "fake-agent", Some("2.0.0"))
            .unwrap_err()
            .code,
        Code::NotApproved
    );
    let a = Approval::typed(&p, "fake-agent\n", Some("1.0.0")).unwrap();
    let net = Net::serving(GOOD);
    let o = install(&p, &a, &home.0, &tools(&net, &Sig(true))).unwrap();
    assert_eq!(o.previous.as_deref(), Some("2.0.0"));
    assert_eq!(
        agora_adapters::agent_install::installed_version(&home.0, "fake-agent").as_deref(),
        Some("1.0.0")
    );
    // The version it came from is kept as the previous one.
    assert!(home.agents().join("fake-agent").join("2.0.0").is_dir());
}

#[test]
fn only_the_new_and_the_previous_version_are_kept() {
    let home = Home::new();
    for v in ["1.0.0", "1.1.0", "1.2.0"] {
        run(&home, &Opts::new(v, GOOD), GOOD).unwrap();
    }
    let kept: Vec<String> = {
        let mut k: Vec<String> = std::fs::read_dir(home.agents().join("fake-agent"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        k.sort();
        k
    };
    assert_eq!(kept, ["1.1.0", "1.2.0", "current", "exe"]);
}

#[test]
fn the_owner_must_type_the_exact_name() {
    let home = Home::new();
    let l = list(&Opts::new("1.2.3", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    for typed in [
        "",
        "y",
        "yes",
        "Fake-Agent",
        "fake-agent ",
        " fake-agent",
        "fake-agent2",
        "fake-agent\nx",
    ] {
        let e = Approval::typed(&p, typed, None).unwrap_err();
        assert_eq!(e.code, Code::NotApproved, "{typed:?}");
        assert_eq!(e.code.code(), "agent.install.not_approved");
    }
    assert!(Approval::typed(&p, "fake-agent", None).is_ok());
    assert!(Approval::typed(&p, "fake-agent\r\n", None).is_ok());
}

#[test]
fn a_second_install_waits_out_a_live_lock_and_takes_over_a_dead_one() {
    let home = Home::new();
    let l = list(&Opts::new("1.2.3", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    std::fs::create_dir_all(home.agents()).unwrap();
    let lock = home.agents().join(".lock");
    // Held by a process that is alive (this one).
    std::fs::write(&lock, std::process::id().to_string()).unwrap();
    let net = Net::serving(GOOD);
    let e = install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).unwrap_err();
    assert_eq!(e.code, Code::InProgress);
    assert_eq!(e.code.code(), "agent.install.in_progress");
    assert!(net.requests.borrow().is_empty());
    assert!(lock.exists(), "a lock somebody else holds is not removed");
    // Held by a process that has ended.
    let mut child = if agora_platform::SHELL_SCRIPTS_RUN {
        std::process::Command::new("true").spawn().unwrap()
    } else {
        std::process::Command::new("cmd")
            .args(["/C", "exit"])
            .spawn()
            .unwrap()
    };
    let dead = child.id();
    child.wait().unwrap();
    std::fs::write(&lock, dead.to_string()).unwrap();
    install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).unwrap();
    assert!(released(&home));
    // The same, in the current format (pid, start, boot): an identity that cannot be read falls back to the pid, which is gone.
    std::fs::write(&lock, format!("{dead} 12345 some-boot")).unwrap();
    let l1 = list(&Opts::new("1.2.4", GOOD));
    let p1 = plan(&l1, "fake-agent", PLATFORM, &home.0).unwrap();
    install(&p1, &approval(&p1), &home.0, &tools(&net, &Sig(true))).unwrap();
    assert!(released(&home));
    // Garbage names no live owner, and nobody holds the system lock: the lock is free (audit F100).
    std::fs::write(&lock, "not a pid").unwrap();
    let l2 = list(&Opts::new("1.2.5", GOOD));
    let p2 = plan(&l2, "fake-agent", PLATFORM, &home.0).unwrap();
    install(&p2, &approval(&p2), &home.0, &tools(&net, &Sig(true))).unwrap();
    assert!(released(&home));
}

#[test]
fn what_a_crash_left_is_removed_by_the_next_install() {
    let home = Home::new();
    let left = home.agents().join(".tmp-424242");
    std::fs::create_dir_all(left.join("stage")).unwrap();
    std::fs::write(left.join("stage").join("fake-agent"), "half").unwrap();
    std::fs::create_dir_all(home.agents().join("bin")).unwrap();
    std::fs::write(home.agents().join("bin").join("fake-agent.tmp-9"), "x").unwrap();
    // A lock an older version renamed aside before it crashed.
    let aside = home.agents().join(".lock.stale-424242-0");
    std::fs::write(&aside, "424242").unwrap();
    run(&home, &Opts::new("1.2.3", GOOD), GOOD).unwrap();
    assert!(!left.exists());
    assert!(!aside.exists());
    assert!(!home.agents().join("bin").join("fake-agent.tmp-9").exists());
}

#[test]
fn the_list_version_seen_only_goes_up() {
    let home = Home::new();
    assert_eq!(last_seen_version(&home.0).unwrap(), 0);
    remember_list_version(&home.0, 5).unwrap();
    assert_eq!(last_seen_version(&home.0).unwrap(), 5);
    // Recording an older list is refused as a rollback (Codex's review of #997); the same version is already recorded.
    let e = remember_list_version(&home.0, 3).unwrap_err();
    assert_eq!(
        (e.code, e.detail.as_str()),
        (Code::IndexInvalid, "rollback")
    );
    assert_eq!(last_seen_version(&home.0).unwrap(), 5);
    remember_list_version(&home.0, 5).unwrap();
    remember_list_version(&home.0, 6).unwrap();
    assert_eq!(last_seen_version(&home.0).unwrap(), 6);
}

/// Codex's review of #997: a list is checked against the record, then recorded. A newer list recorded by another install between
/// those two steps must not let the older one through: recording it is refused as a rollback and the newer record stays.
#[test]
fn a_newer_list_recorded_after_the_check_refuses_the_older_one() {
    let home = Home::new();
    let o = Opts::new("1.2.3", GOOD);
    remember_list_version(&home.0, 4).unwrap();
    let seen = last_seen_version(&home.0).unwrap();
    let (envelope, key) = signed_list(&o, 5);
    let older = verify_list(&envelope, &key, 1, seen).unwrap();
    // Another ordinary install records list 7 meanwhile.
    remember_list_version(&home.0, 7).unwrap();
    let e = remember_list_version(&home.0, older.version).unwrap_err();
    assert_eq!(
        (e.code, e.detail.as_str()),
        (Code::IndexInvalid, "rollback")
    );
    assert_eq!(last_seen_version(&home.0).unwrap(), 7);
}

/// Codex's review of #997: the record is opened without following a link at its name, and what was opened is checked on the handle.
/// A link there (to a readable record, or to nothing) is refused, never read and never taken as "no record yet".
#[test]
fn a_link_at_the_list_state_is_refused_not_followed() {
    let home = Home::new();
    std::fs::create_dir_all(home.agents()).unwrap();
    let target = home.0.join("elsewhere.json");
    std::fs::write(&target, "{\"version\":1}\n").unwrap();
    let state = home.agents().join("list-state.json");
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&target, &state).is_ok();
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&target, &state).is_ok();
    #[cfg(not(any(unix, windows)))]
    let linked = false;
    if !linked {
        // Windows without the right to make links: nothing to test.
        return;
    }
    let refused = || {
        let e = last_seen_version(&home.0).unwrap_err();
        assert_eq!(
            (e.code, e.detail.as_str()),
            (Code::IndexInvalid, "list_state_unreadable")
        );
        assert_eq!(
            remember_list_version(&home.0, 2).unwrap_err().detail,
            "list_state_unreadable"
        );
    };
    refused();
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        "{\"version\":1}\n"
    );
    // A link to nothing is not "no record yet" either, and nothing is written through it.
    std::fs::remove_file(&target).unwrap();
    refused();
    assert!(!target.exists());
    assert!(std::fs::symlink_metadata(&state)
        .unwrap()
        .file_type()
        .is_symlink());
}

/// #923: a `list-state.json` that is there but cannot be read or understood is never taken as "no list seen yet" (version 0): that
/// let any older list through and then overwrote the state with its lower version. Every list is refused until the owner acts.
type MakeState = Box<dyn Fn(&Path)>;

fn unreadable_states() -> Vec<(&'static str, MakeState)> {
    let write =
        |text: String| -> MakeState { Box::new(move |p: &Path| std::fs::write(p, &text).unwrap()) };
    vec![
        ("garbage", write("not json at all".into())),
        ("truncated", write("{\"version\":".into())),
        ("empty", write(String::new())),
        ("wrong_shape", write("{\"v\":5}\n".into())),
        ("negative", write("{\"version\":-1}\n".into())),
        ("fraction", write("{\"version\":5.5}\n".into())),
        ("not_an_object", write("5\n".into())),
        // Other containers and values (Codex's review of #997): a derived reader took a positional array.
        ("array", write("[5]\n".into())),
        ("string", write("\"5\"\n".into())),
        ("null", write("null\n".into())),
        ("version_null", write("{\"version\":null}\n".into())),
        ("version_string", write("{\"version\":\"5\"}\n".into())),
        // A repeated `version` is not read as either value (Codex's review of #997).
        (
            "duplicate_version",
            write("{\"version\":1,\"version\":9}\n".into()),
        ),
        (
            "trailing",
            write("{\"version\":5}\n{\"version\":1}\n".into()),
        ),
        // Valid JSON, but far larger than the state ever is: not read into memory.
        (
            "oversized",
            write(format!("{{\"version\":5{}}}", " ".repeat(64 * 1024))),
        ),
        (
            "directory",
            Box::new(|p: &Path| std::fs::create_dir_all(p.join("inside")).unwrap()),
        ),
    ]
}

#[test]
fn an_unreadable_list_state_refuses_every_list_and_is_left_as_it_was() {
    for (case, make) in unreadable_states() {
        let home = Home::new();
        std::fs::create_dir_all(home.agents()).unwrap();
        let state = home.agents().join("list-state.json");
        make(&state);
        let before = std::fs::read(&state).ok();
        let e = last_seen_version(&home.0).unwrap_err();
        assert_eq!(
            (e.code, e.detail.as_str()),
            (Code::IndexInvalid, "list_state_unreadable"),
            "{case}"
        );
        for offered in [1, 3, 5, 9] {
            let e = remember_list_version(&home.0, offered).unwrap_err();
            assert_eq!(
                (e.code, e.detail.as_str()),
                (Code::IndexInvalid, "list_state_unreadable"),
                "{case}: list version {offered} was not refused"
            );
        }
        assert_eq!(
            std::fs::read(&state).ok(),
            before,
            "{case}: the state was changed"
        );
        assert_eq!(state.is_dir(), case == "directory", "{case}");
    }
}

#[cfg(unix)]
#[test]
fn a_list_state_this_user_cannot_read_refuses_every_list() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new();
    remember_list_version(&home.0, 5).unwrap();
    let state = home.agents().join("list-state.json");
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&state).is_ok() {
        // Running as root: the permission does not stop a read, so there is nothing to test.
        return;
    }
    let e = last_seen_version(&home.0).unwrap_err();
    assert_eq!(
        (e.code, e.detail.as_str()),
        (Code::IndexInvalid, "list_state_unreadable")
    );
    let e = remember_list_version(&home.0, 3).unwrap_err();
    assert_eq!(
        (e.code, e.detail.as_str()),
        (Code::IndexInvalid, "list_state_unreadable")
    );
    assert_eq!(
        remember_list_version(&home.0, 9).unwrap_err().detail,
        "list_state_unreadable"
    );
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        std::fs::read_to_string(&state).unwrap(),
        "{\"version\":5}\n"
    );
}

/// #923, the way out: once the owner removes the file, the next list is the first one again (accepted and recorded); a newer list
/// is still accepted over a readable state and an older one is still refused.
#[test]
fn a_missing_list_state_accepts_and_records_the_first_list() {
    let home = Home::new();
    std::fs::create_dir_all(home.agents()).unwrap();
    let state = home.agents().join("list-state.json");
    std::fs::write(&state, "{\"version\":").unwrap();
    assert!(remember_list_version(&home.0, 4).is_err());
    std::fs::remove_file(&state).unwrap();
    remember_list_version(&home.0, 4).unwrap();
    assert_eq!(
        std::fs::read_to_string(&state).unwrap(),
        "{\"version\":4}\n"
    );
    remember_list_version(&home.0, 6).unwrap();
    assert_eq!(
        std::fs::read_to_string(&state).unwrap(),
        "{\"version\":6}\n"
    );
    // No temporary file is left beside it (the write is a rename over the old file).
    let names: Vec<String> = std::fs::read_dir(home.agents())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("list-state"))
        .collect();
    assert_eq!(names, ["list-state.json"]);
}

/// The whole check as `agora agent install` runs it (the state, then `verify_list`, then the record): over a readable state an
/// older signed list is a rollback, an equal or newer one is accepted; over a damaged state no list is opened at all.
#[test]
fn an_older_signed_list_is_refused_over_a_readable_state_and_every_list_over_a_damaged_one() {
    let home = Home::new();
    let o = Opts::new("1.2.3", GOOD);
    let open = |version: u64| -> Result<u64, String> {
        let seen = last_seen_version(&home.0).map_err(|e| e.detail)?;
        let (envelope, key) = signed_list(&o, version);
        let l = verify_list(&envelope, &key, 1, seen).map_err(|e| format!("{e:?}"))?;
        remember_list_version(&home.0, l.version).map_err(|e| e.detail)?;
        Ok(l.version)
    };
    assert_eq!(open(5), Ok(5));
    assert!(open(3).unwrap_err().contains("Rollback"));
    assert_eq!(open(5), Ok(5));
    assert_eq!(open(6), Ok(6));
    std::fs::write(home.agents().join("list-state.json"), "{\"vers").unwrap();
    for version in [3, 6, 7] {
        assert_eq!(open(version), Err("list_state_unreadable".into()));
    }
}

#[test]
fn versions_compare_as_semver_including_prerelease_identifiers() {
    use std::cmp::Ordering::{Equal, Greater, Less};
    let cases = [
        ("1.0.0-rc.2", "1.0.0-rc.10", Less),
        ("1.0.0-rc.10", "1.0.0-rc.2", Greater),
        ("1.0.0-1", "1.0.0-alpha", Less),
        ("1.0.0-alpha", "1.0.0-alpha.1", Less),
        ("1.0.0-alpha.1", "1.0.0-alpha.beta", Less),
        ("1.0.0-alpha.beta", "1.0.0-beta", Less),
        ("1.0.0-beta.11", "1.0.0-rc.1", Less),
        ("1.0.0-rc.1", "1.0.0", Less),
        ("1.0.0", "1.0.0-rc.1", Greater),
        ("1.0.0-rc.01", "1.0.0-rc.1", Equal),
        ("1.9.0", "1.10.0", Less),
        ("1.0.0+a", "1.0.0+b", Equal),
        ("2.0.0-rc.1", "1.99.99", Greater),
    ];
    for (a, b, want) in cases {
        assert_eq!(compare_versions(a, b), want, "{a} vs {b}");
    }
}

#[test]
fn a_prerelease_that_looks_newer_as_text_is_still_a_downgrade() {
    let home = Home::new();
    // Installed rc.10; the list names rc.2.
    std::fs::create_dir_all(home.agents().join("fake-agent")).unwrap();
    std::fs::write(
        home.agents().join("fake-agent").join("current"),
        "1.0.0-rc.10",
    )
    .unwrap();
    let l = list(&Opts::new("1.0.0-rc.2", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    assert_eq!(p.change, Change::Downgrade);
}

/// Writes `.lock` and runs an install against it; returns the install's result.
fn with_lock(home: &Home, text: &str, age_secs: u64) -> Result<(), InstallError> {
    std::fs::create_dir_all(home.agents()).unwrap();
    let lock = home.agents().join(".lock");
    std::fs::write(&lock, text).unwrap();
    if age_secs > 0 {
        let when = std::time::SystemTime::now() - Duration::from_secs(age_secs);
        std::fs::File::options()
            .write(true)
            .open(&lock)
            .unwrap()
            .set_modified(when)
            .unwrap();
    }
    let l = list(&Opts::new("1.2.3", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    let net = Net::serving(GOOD);
    install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).map(|_| ())
}

#[test]
fn an_empty_or_garbage_lock_nobody_holds_is_free_whatever_its_age() {
    // Audit F100: the system lock tells who holds it; text that names no live owner (a released lock is empty) never blocks.
    for text in ["", "garbage", "0x12"] {
        for age in [0, 120] {
            let home = Home::new();
            with_lock(&home, text, age).unwrap();
            assert!(released(&home), "{text:?} {age}");
        }
    }
}

#[test]
fn a_lock_of_a_reused_pid_is_stale() {
    // This very pid, but a start time that is not this process's: a different process that got the pid later.
    let home = Home::new();
    with_lock(&home, &format!("{} 1 other-boot", std::process::id()), 0).unwrap();
    // The real identity of this process is alive.
    let home = Home::new();
    let i = agora_platform::process_identity(std::process::id()).unwrap();
    let alive = format!("{} {} {}", std::process::id(), i.started, i.boot);
    assert_eq!(
        with_lock(&home, &alive, 0).unwrap_err().code,
        Code::InProgress
    );
}

/// What reading the lock file gave while it was held, and what `during` returned.
type Seen = (io::Result<String>, Result<(), InstallError>);

/// A fetcher that, while its install holds the lock, runs `during` and records what reading the lock file gave.
struct During<'a> {
    net: &'a Net,
    lock: PathBuf,
    during: &'a dyn Fn() -> Result<(), InstallError>,
    seen: RefCell<Option<Seen>>,
}
impl Fetcher for During<'_> {
    fn fetch(&self, r: &FetchRequest<'_>, sink: &mut dyn Write) -> Result<(), InstallError> {
        let text = std::fs::read_to_string(&self.lock);
        *self.seen.borrow_mut() = Some((text, (self.during)()));
        self.net.fetch(r, sink)
    }
}

/// The text a lock held by process `pid` names.
fn owner_text(pid: u32) -> String {
    let i = agora_platform::process_identity(pid).unwrap();
    format!("{pid} {} {}", i.started, i.boot)
}

/// Runs on every system (review of audit F100: the Windows lock had no test).
#[test]
fn a_held_lock_names_its_owner_and_refuses_another_install_until_released() {
    // Audit F100: the holder keeps the system lock; another install (here another thread of this process, which writes the same
    // owner text) is refused while it is held, and the file is emptied, not removed, on release.
    let home = Home::new();
    let l = list(&Opts::new("1.2.3", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    let l2 = list(&Opts::new("1.2.4", GOOD));
    let p2 = plan(&l2, "fake-agent", PLATFORM, &home.0).unwrap();
    let second = || {
        std::thread::scope(|s| {
            s.spawn(|| {
                let net = Net::serving(GOOD);
                install(&p2, &approval(&p2), &home.0, &tools(&net, &Sig(true))).map(|_| ())
            })
            .join()
            .unwrap()
        })
    };
    let net = Net::serving(GOOD);
    let during = During {
        net: &net,
        lock: home.agents().join(".lock"),
        during: &second,
        seen: RefCell::new(None),
    };
    let sig = Sig(true);
    let first = install(&p, &approval(&p), &home.0, &Tools::new(&net, &during, &sig));
    first.unwrap();
    let (text, other) = during.seen.into_inner().unwrap();
    if agora_platform::LOCK_FILES_MANDATORY {
        // Nobody else can read a held lock there (an older version judges it by its age instead).
        assert!(text.is_err(), "{text:?}");
    } else {
        assert_eq!(text.unwrap(), owner_text(std::process::id()));
    }
    assert_eq!(other.unwrap_err().code, Code::InProgress);
    assert!(released(&home));
    // Released: the next holder takes it (the list version is remembered under the same lock, on every system).
    remember_list_version(&home.0, 3).unwrap();
    assert_eq!(last_seen_version(&home.0).unwrap(), 3);
    let net = Net::serving(GOOD);
    install(&p2, &approval(&p2), &home.0, &tools(&net, &Sig(true))).unwrap();
    assert!(released(&home));
}

#[test]
fn racing_installs_over_a_stale_lock_end_with_one_consistent_install() {
    let home = Home::new();
    std::fs::create_dir_all(home.agents()).unwrap();
    std::fs::write(home.agents().join(".lock"), "").unwrap();
    std::fs::File::options()
        .write(true)
        .open(home.agents().join(".lock"))
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(300))
        .unwrap();
    let results: Vec<Result<(), InstallError>> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..6)
            .map(|_| {
                s.spawn(|| {
                    let l = list(&Opts::new("1.2.3", GOOD));
                    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
                    let net = Net::serving(GOOD);
                    install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).map(|_| ())
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert!(results.iter().any(Result::is_ok), "{results:?}");
    for r in &results {
        if let Err(e) = r {
            assert_eq!(e.code, Code::InProgress, "{e:?}");
        }
    }
    assert!(launcher(&home).exists());
    assert!(released(&home));
    assert_eq!(
        agora_adapters::agent_install::installed_version(&home.0, "fake-agent").as_deref(),
        Some("1.2.3")
    );
}

/// Set for [`lock_holder_child`]: the Agora home it installs into.
const HOLDER_HOME: &str = "AGORA_TEST_INSTALL_LOCK_HOME";

/// A fetcher that, once its install holds the lock, writes `<home>/held-<pid>` and waits until its stdin closes.
struct HoldUntilStdinCloses {
    net: Net,
    home: PathBuf,
}
impl Fetcher for HoldUntilStdinCloses {
    fn fetch(&self, r: &FetchRequest<'_>, sink: &mut dyn Write) -> Result<(), InstallError> {
        std::fs::write(self.home.join(format!("held-{}", std::process::id())), "").unwrap();
        let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
        self.net.fetch(r, sink)
    }
}

/// Not a test by itself (it returns at once unless [`HOLDER_HOME`] is set): the test below runs it as other processes, each one
/// install contending for the lock. It writes `<home>/done-<pid>` with its outcome (`ok` or the error code) on the first line and the
/// error's detail on the second, so a failure says which error it was; one that gets the lock holds it until its stdin closes or it
/// is killed.
#[test]
fn lock_holder_child() {
    let Some(home) = std::env::var_os(HOLDER_HOME).map(PathBuf::from) else {
        return;
    };
    let l = list(&Opts::new("1.2.3", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home).unwrap();
    let net = Net::serving(GOOD);
    let hold = HoldUntilStdinCloses {
        net: Net::serving(GOOD),
        home: home.clone(),
    };
    let out = match install(
        &p,
        &approval(&p),
        &home,
        &Tools::new(&net, &hold, &Sig(true)),
    ) {
        Ok(_) => "ok\n".to_string(),
        Err(e) => format!("{}\n{}", e.code.code(), e.detail),
    };
    // Written aside and renamed, so `done-<pid>` is never seen half written.
    let aside = home.join(format!("out-{}", std::process::id()));
    std::fs::write(&aside, out).unwrap();
    std::fs::rename(&aside, home.join(format!("done-{}", std::process::id()))).unwrap();
}

/// The processes a test started; killed and reaped when it ends, also when it fails.
struct Children(Vec<std::process::Child>);
impl Drop for Children {
    fn drop(&mut self) {
        for c in &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// The outcome a [`lock_holder_child`] wrote to `done` (its first line), and the whole file for a failure message.
fn outcome(done: &Path) -> (String, String) {
    let all = std::fs::read_to_string(done).unwrap();
    (all.lines().next().unwrap_or("").to_string(), all)
}

/// The pids in the names of `<dir>/<prefix><pid>` files.
fn pids(dir: &Path, prefix: &str) -> Vec<u32> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter_map(|e| {
            e.file_name()
                .to_string_lossy()
                .strip_prefix(prefix)
                .and_then(|p| p.parse().ok())
        })
        .collect()
}

/// Waits until `done`, at most a minute.
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let end = std::time::Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(std::time::Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Audit F100, with processes (review: the threads of the earlier test mostly took turns, and its FIFO never reached the system
/// lock). Two installs started together in two processes contend for the lock: exactly one holds it and the other is
/// `in_progress`. Then only the system lock is left to refuse (Unix: the owner text is wiped; Windows: nobody can read it): this
/// process and a third process are refused, and on Windows nobody can read, rename or remove the held file (an older version judges
/// a lock it cannot read by its age, then renames it). The holder is then killed while holding: the system frees the lock.
/// Runs on every system: the holders wait inside their download, before the fake agent would run.
#[test]
fn installs_in_two_processes_never_hold_the_lock_at_once_and_a_killed_holder_frees_it() {
    let home = Home::new();
    std::fs::create_dir_all(home.agents()).unwrap();
    let spawn = || {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "lock_holder_child",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(HOLDER_HOME, &home.0)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut kids = Children(vec![spawn(), spawn()]);
    wait_until("both installs got the lock or were refused", || {
        pids(&home.0, "held-").len() + pids(&home.0, "done-").len() >= 2
    });
    let (held, done) = (pids(&home.0, "held-"), pids(&home.0, "done-"));
    assert_eq!(held.len(), 1, "two processes held the lock at once");
    assert_eq!(done.len(), 1);
    assert_ne!(held[0], done[0]);
    let (code, all) = outcome(&home.0.join(format!("done-{}", done[0])));
    assert_eq!(
        code, "agent.install.in_progress",
        "the refused install: {all:?}"
    );
    let holder = held[0];
    let lock = home.agents().join(".lock");
    if agora_platform::LOCK_FILES_MANDATORY {
        assert!(std::fs::read(&lock).is_err(), "a held lock was read");
        assert!(
            std::fs::rename(&lock, home.agents().join(".lock.moved")).is_err(),
            "a held lock was renamed"
        );
        assert!(
            std::fs::remove_file(&lock).is_err(),
            "a held lock was removed"
        );
    } else {
        assert_eq!(std::fs::read_to_string(&lock).unwrap(), owner_text(holder));
        // The lock is advisory here, so the text can be wiped: from now on only the system lock refuses.
        std::fs::write(&lock, "").unwrap();
    }
    // This process is refused while the other holds it, and so is a third process.
    assert_eq!(
        remember_list_version(&home.0, 7).unwrap_err().code,
        Code::InProgress
    );
    kids.0.push(spawn());
    let third = kids.0.last().unwrap().id();
    let third_done = home.0.join(format!("done-{third}"));
    wait_until("the third install was refused", || {
        third_done.exists() || pids(&home.0, "held-").len() > 1
    });
    assert_eq!(
        pids(&home.0, "held-"),
        [holder],
        "two processes held the lock at once"
    );
    let (code, all) = outcome(&third_done);
    assert_eq!(
        code, "agent.install.in_progress",
        "the third install: {all:?}"
    );
    // The holder ends without letting go.
    let c = kids.0.iter_mut().find(|c| c.id() == holder).unwrap();
    c.kill().unwrap();
    c.wait().unwrap();
    // Windows may take a moment to drop the lock of a process that was ended. The ended holder's handle stays open in `kids`, which
    // keeps it queryable there: it must still read as gone (Codex's review of #934).
    let end = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        match remember_list_version(&home.0, 7) {
            Ok(()) => break,
            Err(e) => assert!(
                std::time::Instant::now() < end,
                "timed out: the lock is not free once its holder was killed; last: {e:?}"
            ),
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(last_seen_version(&home.0).unwrap(), 7);
    assert!(released(&home));
}

/// Review of audit F100: an older version that ended between putting a lock back (`hard_link`) and removing the name it had moved it
/// to left `.lock` with a second name, which the open refuses; that left every later install failing. The `.lock.stale-*` name goes
/// and the lock is taken. Runs on every system.
#[test]
fn a_lock_an_older_version_left_with_a_second_name_is_taken() {
    let home = Home::new();
    std::fs::create_dir_all(home.agents()).unwrap();
    let aside = home.agents().join(".lock.stale-424242-0");
    std::fs::write(&aside, "").unwrap();
    std::fs::hard_link(&aside, home.agents().join(".lock")).unwrap();
    remember_list_version(&home.0, 4).unwrap();
    assert_eq!(last_seen_version(&home.0).unwrap(), 4);
    assert!(!aside.exists());
    assert!(released(&home));
    // A second name of any other kind is still refused.
    let other = home.agents().join("other");
    std::fs::hard_link(home.agents().join(".lock"), &other).unwrap();
    assert_eq!(
        remember_list_version(&home.0, 5).unwrap_err().code,
        Code::IoFailed
    );
    assert!(other.exists());
}

#[test]
fn a_failure_after_the_launcher_moved_puts_the_old_launcher_back() {
    let home = Home::new();
    run(&home, &Opts::new("1.0.0", OLD), OLD).unwrap();
    let before = leads_to(&home);
    let l = list(&Opts::new("2.0.0", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    let net = Net::serving(GOOD);
    let mut t = tools(&net, &Sig(true));
    t.fault = Some(Fault::BeforeCurrent);
    let e = install(&p, &approval(&p), &home.0, &t).unwrap_err();
    assert_eq!(e.detail, "injected");
    assert_eq!(leads_to(&home), before);
    assert!(launcher(&home).exists(), "the launcher must still resolve");
    nothing_live(&home, "2.0.0");
    // A first install that fails after the move leaves no launcher at all.
    let home = Home::new();
    let l = list(&Opts::new("1.0.0", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    let net = Net::serving(GOOD);
    let mut t = tools(&net, &Sig(true));
    t.fault = Some(Fault::BeforeCurrent);
    install(&p, &approval(&p), &home.0, &t).unwrap_err();
    assert!(std::fs::symlink_metadata(launcher(&home)).is_err());
    nothing_live(&home, "1.0.0");
}

#[test]
fn a_failed_write_of_current_is_rolled_back_for_real() {
    let home = Home::new();
    run(&home, &Opts::new("1.0.0", OLD), OLD).unwrap();
    let before = leads_to(&home);
    let l = list(&Opts::new("2.0.0", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    // A folder where `current` must go makes the real write fail.
    let current = home.agents().join("fake-agent").join("current");
    std::fs::remove_file(&current).unwrap();
    std::fs::create_dir(&current).unwrap();
    let net = Net::serving(GOOD);
    install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).unwrap_err();
    assert_eq!(leads_to(&home), before);
    assert!(home
        .agents()
        .join("fake-agent")
        .join("1.0.0")
        .join(program())
        .is_file());
    assert!(!home.agents().join("fake-agent").join("2.0.0").exists());
}

/// The copies set aside in `bin` (none once an install or a mend is over).
fn set_aside(home: &Home) -> Vec<String> {
    std::fs::read_dir(home.agents().join("bin"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.contains(".before-"))
        .collect()
}

/// t-14531: a switch whose process ends half-way leaves no agent without its launcher: the next start, or the next install, puts the
/// one set aside back. Only where the launcher is a copy; a link is replaced in one step.
#[test]
fn a_switch_that_died_between_its_steps_gets_its_old_launcher_back() {
    for fault in [Fault::DiedAside, Fault::DiedLinked] {
        let home = Home::new();
        run(&home, &Opts::new("1.0.0", OLD), OLD).unwrap();
        if std::fs::read_link(launcher(&home)).is_ok() {
            eprintln!("skipped: the launcher is a link on this system");
            return;
        }
        let before = leads_to(&home);
        let die = || {
            let l = list(&Opts::new("2.0.0", GOOD));
            let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
            let net = Net::serving(GOOD);
            let mut t = tools(&net, &Sig(true));
            t.fault = Some(fault);
            install(&p, &approval(&p), &home.0, &t).unwrap_err();
            assert_eq!(set_aside(&home).len(), 1, "{fault:?}");
            assert_eq!(launcher(&home).exists(), fault == Fault::DiedLinked);
        };
        die();
        mend_launchers(&home.0);
        assert_eq!(leads_to(&home), before, "{fault:?}");
        assert!(set_aside(&home).is_empty());
        // Twice in a row, and then an install that goes through.
        die();
        die();
        run(&home, &Opts::new("2.0.0", GOOD), GOOD).unwrap();
        assert_eq!(
            agora_adapters::agent_install::installed_version(&home.0, "fake-agent").as_deref(),
            Some("2.0.0")
        );
        assert_ne!(leads_to(&home), before);
        assert!(set_aside(&home).is_empty());
    }
}

/// t-14531: a program that runs from its launcher can be updated (on Windows a running program can be renamed, not replaced), twice in
/// one session too: each one set aside keeps a name of its own, a mend while they run changes nothing, and the first mend after they
/// ended clears them.
#[test]
fn an_agent_that_runs_from_its_launcher_is_updated() {
    let home = Home::new();
    let stays = |v: &str| {
        format!("#!/bin/sh\necho \"fake-agent {v}\"\n[ \"$1\" = --version ] || exec sleep 30\n")
    };
    let mut running = Children(Vec::new());
    for version in ["1.0.0", "2.0.0"] {
        let body = stays(version);
        run(&home, &Opts::new(version, &body), &body).unwrap();
        running.0.push(
            std::process::Command::new(launcher(&home))
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap(),
        );
        // It runs once it has said its line.
        let out = running.0.last_mut().unwrap().stdout.take().unwrap();
        let mut said = String::new();
        io::BufRead::read_line(&mut io::BufReader::new(out), &mut said).unwrap();
        assert_eq!(said.trim(), format!("fake-agent {version}"));
    }
    run(&home, &Opts::new("3.0.0", GOOD), GOOD).unwrap();
    let copies = std::fs::read_link(launcher(&home)).is_err();
    let now = leads_to(&home);
    for _ in 0..2 {
        if copies {
            assert_eq!(set_aside(&home).len(), 2);
            assert_eq!(now, bytes(GOOD));
        }
        for c in &mut running.0 {
            assert!(c.try_wait().unwrap().is_none(), "still running");
        }
        mend_launchers(&home.0);
        assert_eq!(leads_to(&home), now);
    }
    drop(running);
    mend_launchers(&home.0);
    assert!(set_aside(&home).is_empty());
    assert_eq!(leads_to(&home), now);
}

/// Codex review of #1027: an update that renames the program and then fails puts the `exe` record (which agent owns which launcher
/// name) back with `current`, so the old launcher keeps its owner and the new name is not claimed by a version that was rolled back.
#[test]
fn a_failed_update_that_renames_the_program_puts_the_exe_record_back() {
    let home = Home::new();
    run(&home, &Opts::new("1.0.0", OLD), OLD).unwrap();
    let before = leads_to(&home);
    let exe_file = home.agents().join("fake-agent").join("exe");
    let old_exe = std::fs::read_to_string(&exe_file).unwrap();
    let mut o = Opts::new("2.0.0", GOOD);
    o.provides = "fake-agent-two";
    let l = list(&o);
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    assert_ne!(p.exe, old_exe.trim());
    // A folder where `current` must go makes the real write fail, after `exe` was written.
    let current = home.agents().join("fake-agent").join("current");
    std::fs::remove_file(&current).unwrap();
    std::fs::create_dir(&current).unwrap();
    let net = Net::serving(GOOD);
    let e = install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).unwrap_err();
    assert_eq!(e.code, Code::IoFailed);
    assert_eq!(leads_to(&home), before);
    assert_eq!(std::fs::read_to_string(&exe_file).unwrap(), old_exe);
    assert!(
        !home.agents().join("bin").join(&p.exe).exists(),
        "the new launcher name is not left behind"
    );
    assert!(!home.agents().join("fake-agent").join("2.0.0").exists());
}

/// A rollback that cannot put the records back says so: the error is not the plain write failure, so nobody reads it as a clean
/// rollback (Codex review of #1027).
#[test]
fn a_rollback_that_cannot_restore_the_records_says_so() {
    let home = Home::new();
    run(&home, &Opts::new("1.0.0", GOOD), GOOD).unwrap();
    let l = list(&Opts::new("2.0.0", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    let net = Net::serving(GOOD);
    let mut t = tools(&net, &Sig(true));
    t.fault = Some(Fault::RecordsUnrestorable);
    let e = install(&p, &approval(&p), &home.0, &t).unwrap_err();
    assert_eq!(
        (e.code, e.detail.as_str()),
        (Code::IoFailed, "rollback_incomplete")
    );
}

#[test]
fn a_failed_write_of_exe_keeps_current_on_the_previous_version() {
    let home = Home::new();
    run(&home, &Opts::new("1.0.0", OLD), OLD).unwrap();
    let before = leads_to(&home);
    let l = list(&Opts::new("2.0.0", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    let exe_meta = home.agents().join("fake-agent").join("exe");
    std::fs::remove_file(&exe_meta).unwrap();
    std::fs::create_dir(&exe_meta).unwrap();
    let net = Net::serving(GOOD);
    install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).unwrap_err();
    assert_eq!(leads_to(&home), before);
    assert_eq!(
        std::fs::read_to_string(home.agents().join("fake-agent").join("current")).unwrap(),
        "1.0.0"
    );
    assert!(!home.agents().join("fake-agent").join("2.0.0").exists());
}

#[test]
fn dot_and_dotdot_in_current_are_rejected_by_installed_version() {
    let home = Home::new();
    let dir = home.agents().join("fake-agent");
    std::fs::create_dir_all(&dir).unwrap();
    for bad in [".", "..", ""] {
        std::fs::write(dir.join("current"), bad).unwrap();
        assert_eq!(
            agora_adapters::agent_install::installed_version(&home.0, "fake-agent"),
            None,
            "must reject {bad:?}"
        );
    }
    std::fs::write(dir.join("current"), "1.2.3").unwrap();
    assert_eq!(
        agora_adapters::agent_install::installed_version(&home.0, "fake-agent").as_deref(),
        Some("1.2.3")
    );
}

#[test]
fn a_folder_the_launcher_uses_is_never_removed() {
    let home = Home::new();
    run(&home, &Opts::new("1.0.0", GOOD), GOOD).unwrap();
    // `current` is lost, so the plan sees a fresh install of the very version the launcher resolves into.
    std::fs::remove_file(home.agents().join("fake-agent").join("current")).unwrap();
    let e = run(&home, &Opts::new("1.0.0", GOOD), GOOD).unwrap_err();
    assert_eq!(e.detail, "in_use");
    assert!(launcher(&home).exists());
    // And a failed verify of the same version does not remove it either.
    let bad = "#!/bin/sh\necho nope\n";
    let e = run(&home, &Opts::new("1.0.0", bad), bad).unwrap_err();
    assert_eq!(e.detail, "in_use");
    assert!(launcher(&home).exists());
}

#[test]
fn a_launcher_name_belongs_to_one_agent_and_bin_is_not_an_agent() {
    let home = Home::new();
    run(&home, &Opts::new("1.0.0", GOOD), GOOD).unwrap();
    // Another agent folder claims the same program name.
    let l = list(&Opts::new("1.0.0", GOOD));
    let mut p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    let a = approval(&p);
    p.name = "other-agent".into();
    p.change = Change::Fresh;
    let net = Net::serving(GOOD);
    let e = install(&p, &a, &home.0, &tools(&net, &Sig(true))).unwrap_err();
    assert_eq!(
        (e.code, e.detail.as_str()),
        (Code::Conflict, "executable_owned")
    );
    p.name = "bin".into();
    let e = install(&p, &a, &home.0, &tools(&net, &Sig(true))).unwrap_err();
    assert_eq!(
        (e.code, e.detail.as_str()),
        (Code::Conflict, "reserved_name")
    );
    assert_eq!(e.code.code(), "agent.install.conflict");
}

#[test]
fn a_linked_agents_folder_is_refused() {
    let home = Home::new();
    let real = home.0.join("elsewhere");
    std::fs::create_dir_all(&real).unwrap();
    if agora_platform::link_dir(&real, &home.agents()).is_err() {
        return;
    }
    let l = list(&Opts::new("1.2.3", GOOD));
    let p = plan(&l, "fake-agent", PLATFORM, &home.0).unwrap();
    let net = Net::serving(GOOD);
    let e = install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).unwrap_err();
    assert_eq!(
        (e.code, e.detail.as_str()),
        (Code::IoFailed, "not_confined")
    );
    assert!(std::fs::read_dir(&real).unwrap().next().is_none());
    assert_eq!(
        remember_list_version(&home.0, 9).unwrap_err().detail,
        "not_confined"
    );
}

#[test]
fn the_list_version_is_remembered_under_the_lock() {
    let home = Home::new();
    std::fs::create_dir_all(home.agents()).unwrap();
    std::fs::write(home.agents().join(".lock"), std::process::id().to_string()).unwrap();
    assert_eq!(
        remember_list_version(&home.0, 4).unwrap_err().code,
        Code::InProgress
    );
    assert_eq!(last_seen_version(&home.0).unwrap(), 0);
}

// ---- finding what was installed (ADR-0087 item 3) ----------------------------------------------------------------------------

/// The layout the installer leaves, made by hand (no program runs): the version folder, `current`, `exe` and the launcher.
fn layout(home: &Path, name: &str, version: &str, exe: &str) -> PathBuf {
    let agents = home.join("agents");
    let vdir = agents.join(name).join(version);
    std::fs::create_dir_all(&vdir).unwrap();
    std::fs::create_dir_all(agents.join("bin")).unwrap();
    std::fs::write(vdir.join(exe), "x").unwrap();
    // As the installer leaves them, whatever this machine's umask: only the owner can write.
    for d in [&agents, &agents.join("bin"), &agents.join(name), &vdir] {
        agora_platform::restrict_to_owner(d).unwrap();
    }
    agora_platform::set_executable(&vdir.join(exe), true).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(vdir.join(exe), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    std::fs::write(agents.join(name).join("current"), version).unwrap();
    std::fs::write(agents.join(name).join("exe"), exe).unwrap();
    let launcher = agents.join("bin").join(exe);
    agora_platform::install_launcher(
        &vdir.join(exe),
        &Path::new("..").join(name).join(version).join(exe),
        &launcher,
    )
    .unwrap();
    launcher
}

#[test]
fn the_program_the_installer_made_is_found_by_its_plain_name() {
    let home = Home::new();
    layout(&home.0, "fake", "1.2.3", "fake-agent");
    let found = agora_adapters::agent_install::installed_program(&home.0, "fake-agent").unwrap();
    assert_eq!(
        (found.name.as_str(), found.version.as_str()),
        ("fake", "1.2.3")
    );
    assert!(found.path.is_file());
    assert!(found.path.ends_with("fake-agent"));
    // Nothing else: a name no agent owns, and nothing at all in an empty home.
    assert!(agora_adapters::agent_install::installed_program(&home.0, "other").is_none());
    let empty = Home::new();
    assert!(agora_adapters::agent_install::installed_program(&empty.0, "fake-agent").is_none());
}

#[test]
fn only_a_plain_file_name_is_looked_up_in_the_install_folder() {
    let home = Home::new();
    layout(&home.0, "fake", "1.2.3", "fake-agent");
    let agents = home.agents();
    let sep = std::path::MAIN_SEPARATOR;
    for bad in [
        String::new(),
        ".".into(),
        "..".into(),
        format!("bin{sep}fake-agent"),
        format!("..{sep}bin{sep}fake-agent"),
        format!("{sep}fake-agent"),
        agents.join("bin").join("fake-agent").display().to_string(),
        "fake-agent/".into(),
        "./fake-agent".into(),
    ] {
        assert!(
            agora_adapters::agent_install::installed_program(&home.0, &bad).is_none(),
            "{bad:?}"
        );
    }
}

#[test]
fn a_launcher_nobody_recorded_is_not_used() {
    let home = Home::new();
    layout(&home.0, "fake", "1.2.3", "fake-agent");
    // A file someone dropped into `bin` that no agent folder owns.
    std::fs::write(home.agents().join("bin").join("planted"), "x").unwrap();
    assert!(agora_adapters::agent_install::installed_program(&home.0, "planted").is_none());
    // The record gone: the launcher alone is not enough.
    std::fs::remove_file(home.agents().join("fake").join("exe")).unwrap();
    assert!(agora_adapters::agent_install::installed_program(&home.0, "fake-agent").is_none());
}

#[cfg(unix)]
#[test]
fn a_launcher_that_leaves_the_install_folder_or_the_current_version_is_not_used() {
    let home = Home::new();
    let launcher = layout(&home.0, "fake", "1.2.3", "fake-agent");
    let outside = Home::new();
    std::fs::write(outside.0.join("fake-agent"), "x").unwrap();
    // Points outside `agents`.
    std::fs::remove_file(&launcher).unwrap();
    std::os::unix::fs::symlink(outside.0.join("fake-agent"), &launcher).unwrap();
    assert!(agora_adapters::agent_install::installed_program(&home.0, "fake-agent").is_none());
    // Points at another agent's file inside `agents`.
    layout(&home.0, "evil", "9", "evil-agent");
    std::fs::remove_file(&launcher).unwrap();
    std::os::unix::fs::symlink("../evil/9/evil-agent", &launcher).unwrap();
    assert!(agora_adapters::agent_install::installed_program(&home.0, "fake-agent").is_none());
    // Points at a version that `current` does not name.
    let old = home.agents().join("fake").join("1.0.0");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("fake-agent"), "x").unwrap();
    std::fs::remove_file(&launcher).unwrap();
    std::os::unix::fs::symlink("../fake/1.0.0/fake-agent", &launcher).unwrap();
    assert!(agora_adapters::agent_install::installed_program(&home.0, "fake-agent").is_none());
}

#[cfg(unix)]
#[test]
fn links_for_the_agents_or_bin_folder_and_files_others_can_write_are_not_used() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new();
    layout(&home.0, "fake", "1.2.3", "fake-agent");
    let exe = home.agents().join("fake").join("1.2.3").join("fake-agent");
    // Writable by the group or everyone.
    for mode in [0o775, 0o757] {
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(mode)).unwrap();
        assert!(agora_adapters::agent_install::installed_program(&home.0, "fake-agent").is_none());
    }
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(agora_adapters::agent_install::installed_program(&home.0, "fake-agent").is_some());
    // `bin` and `agents` as links to a real folder.
    let bin = home.agents().join("bin");
    let moved = home.0.join("elsewhere");
    std::fs::rename(&bin, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &bin).unwrap();
    assert!(agora_adapters::agent_install::installed_program(&home.0, "fake-agent").is_none());
    let real = Home::new();
    std::fs::rename(home.agents(), real.0.join("agents")).unwrap();
    std::os::unix::fs::symlink(real.0.join("agents"), home.agents()).unwrap();
    assert!(agora_adapters::agent_install::installed_program(&home.0, "fake-agent").is_none());
}

#[test]
fn a_manifest_name_maps_to_the_exe_the_installer_wrote() {
    use agora_adapters::agent_install::launcher_names;
    assert_eq!(launcher_names("claude", true), ["claude", "claude.exe"]);
    assert_eq!(launcher_names("claude", false), ["claude"]);
    assert_eq!(launcher_names("claude.exe", true), ["claude.exe"]);
    assert_eq!(launcher_names("tool.cmd", true), ["tool.cmd"]);
}

#[cfg(unix)]
#[test]
fn a_record_that_fails_a_check_is_unsafe_not_absent() {
    use agora_adapters::agent_install::{lookup_installed, Lookup};
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new();
    layout(&home.0, "fake", "1.2.3", "fake-agent");
    assert!(matches!(
        lookup_installed(&home.0, "fake-agent"),
        Lookup::Installed(_)
    ));
    assert_eq!(lookup_installed(&home.0, "nobody"), Lookup::NotInstalled);
    // Each folder on the way, group-writable, makes it unsafe.
    for dir in [
        home.agents(),
        home.agents().join("bin"),
        home.agents().join("fake").join("1.2.3"),
    ] {
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o775)).unwrap();
        assert_eq!(
            lookup_installed(&home.0, "fake-agent"),
            Lookup::Unsafe,
            "{dir:?}"
        );
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(matches!(
            lookup_installed(&home.0, "fake-agent"),
            Lookup::Installed(_)
        ));
    }
}

/// ADR-0142 item 4: a person's signed word approves exactly the node's own plan: the hash of the action this node would show, for this
/// node and list version. Anything else is `approval_mismatch`; going back is never approved by a signature in this step.
#[test]
fn a_signed_approval_holds_only_for_the_exact_plan_the_node_made() {
    let home = Home::new();
    let o = Opts::new("1.2.3", GOOD);
    let p = plan(&list(&o), "fake-agent", PLATFORM, &home.0).unwrap();
    let hash = action_hash(&p, "n1", 3);
    assert!(Approval::signed(&p, "n1", 3, &hash, false).is_ok());
    // Another node, another list version, one byte off, or nothing: refused.
    for (node, version, h) in [
        ("n2", 3, hash.to_vec()),
        ("n1", 4, hash.to_vec()),
        ("n1", 3, {
            let mut h = hash.to_vec();
            h[0] ^= 1;
            h
        }),
        ("n1", 3, Vec::new()),
    ] {
        assert_eq!(
            Approval::signed(&p, node, version, &h, false)
                .unwrap_err()
                .code,
            Code::ApprovalMismatch,
            "{node} {version}"
        );
    }
    // The action is the node's own plan, field by field.
    let a = action(&p, "n1", 3);
    assert_eq!(
        (a.name.as_str(), a.version.as_str()),
        ("fake-agent", "1.2.3")
    );
    assert_eq!(a.sha256, p.sha256);
    assert_eq!(a.target_dir, p.target_dir.display().to_string());
    assert_eq!(a.verify_args, vec!["--version".to_string()]);
}

#[test]
fn a_signature_approves_going_back_only_when_the_version_was_asked_for() {
    let home = Home::new();
    run(&home, &Opts::new("2.0.0", GOOD), GOOD).unwrap();
    let p = plan(
        &list(&Opts::new("1.0.0", GOOD)),
        "fake-agent",
        PLATFORM,
        &home.0,
    )
    .unwrap();
    assert_eq!(p.change, Change::Downgrade);
    let hash = action_hash(&p, "n1", 3);
    // Not asked for by its version: never, whatever was signed.
    assert_eq!(
        Approval::signed(&p, "n1", 3, &hash, false)
            .unwrap_err()
            .code,
        Code::Downgrade
    );
    // Asked for by its version and signed as GO_BACK (the change is in the hash): approved, and it installs.
    assert_eq!(
        action(&p, "n1", 3).change,
        agora_protocol::v1::AgentInstallChange::GoBack as i32
    );
    let a = Approval::signed(&p, "n1", 3, &hash, true).unwrap();
    let net = Net::serving(GOOD);
    let o = install(&p, &a, &home.0, &tools(&net, &Sig(true))).unwrap();
    assert_eq!(
        (o.version.as_str(), o.previous.as_deref()),
        ("1.0.0", Some("2.0.0"))
    );
    // A hash of anything else is still a mismatch.
    assert_eq!(
        Approval::signed(&p, "n1", 3, &[0; 32], true)
            .unwrap_err()
            .code,
        Code::ApprovalMismatch
    );
}

/// The plan is made again under the install lock: what the person signed is checked against the machine as it is then, and an
/// install that ran meanwhile (here: the signed version is already there) turns the same signature into a mismatch.
#[test]
fn a_signed_install_plans_again_under_the_lock() {
    let home = Home::new();
    let o = Opts::new("1.2.3", GOOD);
    let l = list(&o);
    let signed = action_hash(&plan(&l, "fake-agent", PLATFORM, &home.0).unwrap(), "n1", 3);
    let net = Net::serving(GOOD);
    let replan = || {
        let p = plan(&l, "fake-agent", PLATFORM, &home.0)?;
        let a = Approval::signed(&p, "n1", 3, &signed, false)?;
        Ok((p, a))
    };
    let out = install_replanned(&home.0, &tools(&net, &Sig(true)), replan).unwrap();
    assert_eq!(out.version, "1.2.3");
    assert!(released(&home));
    // The same signature again: the installed version changed, so the plan (SAME now) is not what was signed.
    let again = install_replanned(&home.0, &tools(&net, &Sig(true)), replan).unwrap_err();
    assert_eq!(again.code, Code::ApprovalMismatch);
    assert!(released(&home));
    // A refusal in the plan leaves nothing behind and downloads nothing.
    let quiet = Net::serving(GOOD);
    let refused = install_replanned(&home.0, &tools(&quiet, &Sig(true)), || {
        Err(InstallError {
            code: Code::ApprovalMismatch,
            detail: "action_hash".into(),
        })
    })
    .unwrap_err();
    assert_eq!(refused.code, Code::ApprovalMismatch);
    assert!(quiet.requests.borrow().is_empty());
    nothing_live(&home, "none");
}

/// ADR-0142: `agora agent source add` keeps a list as the machine's own only once it opens with the machine's root key, and never an
/// older one than this machine accepted; the node then reads it with no one typing.
#[test]
fn a_source_list_is_kept_only_when_it_opens() {
    use agora_adapters::agent_install::{add_source, load_source, root_key_path, source_path};
    let home = Home::new();
    let o = Opts::new("1.2.3", GOOD);
    let (v5, key) = signed_list(&o, 5);
    let file = home.0.join("incoming.json");
    std::fs::write(&file, &v5).unwrap();
    // No root key yet: refused, nothing kept.
    assert_eq!(
        add_source(&home.0, &file, 1).unwrap_err().detail,
        "no_root_key"
    );
    assert!(!source_path(&home.0).exists());
    assert_eq!(load_source(&home.0, 1).unwrap_err().detail, "no_list");
    std::fs::write(root_key_path(&home.0), format!("{key}\n")).unwrap();
    assert_eq!(add_source(&home.0, &file, 1).unwrap().version, 5);
    assert_eq!(load_source(&home.0, 1).unwrap().version, 5);
    // An older list, or one another key signed, is refused and the kept one stays.
    let (v4, _) = signed_list(&o, 4);
    std::fs::write(&file, &v4).unwrap();
    assert_eq!(
        add_source(&home.0, &file, 1).unwrap_err().code,
        Code::IndexInvalid
    );
    let mut forged: serde_json::Value = serde_json::from_str(&v5).unwrap();
    forged["sig"] = json!("00".repeat(64));
    std::fs::write(&file, forged.to_string()).unwrap();
    assert_eq!(
        add_source(&home.0, &file, 1).unwrap_err().detail,
        "signature"
    );
    assert_eq!(load_source(&home.0, 1).unwrap().version, 5);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(source_path(&home.0))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        // A list reached through a link is not read (the node does not offer installs for it either).
        let real = home.0.join("real.json");
        std::fs::rename(source_path(&home.0), &real).unwrap();
        std::os::unix::fs::symlink(&real, source_path(&home.0)).unwrap();
        assert_eq!(load_source(&home.0, 1).unwrap_err().detail, "not_a_file");
    }
}

// ---- going back to a kept version (ADR-0142 Amendment A) ------------------------------------------------------------------

const OLD: &str = "#!/bin/sh\necho \"fake-agent 1.0.0\"\n";

/// 1.0.0 (`OLD`) then 1.1.0 (`GOOD`) installed under a list whose entry is a `range`: 1.0.0 is kept as the previous version.
fn two_installed(home: &Home, min: &'static str) -> AgentList {
    run(home, &Opts::new("1.0.0", OLD).range(min, "1.9.9"), OLD).unwrap();
    run(home, &Opts::new("1.1.0", GOOD).range(min, "1.9.9"), GOOD).unwrap();
    list(&Opts::new("1.1.0", GOOD).range(min, "1.9.9"))
}

#[test]
fn a_kept_version_inside_the_range_is_gone_back_to_by_a_relink_with_no_download() {
    let home = Home::new();
    let l = two_installed(&home, "1.0.0");
    assert_eq!(
        kept_versions(&l, "fake-agent", PLATFORM, &home.0),
        ["1.0.0"]
    );
    let p = plan_version(&l, "fake-agent", "1.0.0", PLATFORM, &home.0).unwrap();
    assert!(p.is_kept());
    assert_eq!(
        (p.version.as_str(), p.change, p.installed.as_deref()),
        ("1.0.0", Change::Downgrade, Some("1.1.0"))
    );
    // The signed action names the kept folder and the program's bytes as read now, and no source.
    let a = action(&p, "laptop", l.version);
    assert_eq!((a.installer.as_str(), a.url.as_str()), ("kept", ""));
    assert_eq!(a.sha256, sha(OLD));
    assert!(a.target_dir.ends_with("1.0.0"));
    // Never by accident: the older version must be named.
    assert_eq!(
        Approval::typed(&p, "fake-agent", None).unwrap_err().code,
        Code::Downgrade
    );
    let net = Net::default();
    let o = install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).unwrap();
    assert!(net.requests.borrow().is_empty(), "nothing is downloaded");
    assert_eq!(
        (o.version.as_str(), o.previous.as_deref()),
        ("1.0.0", Some("1.1.0"))
    );
    assert_eq!(
        agora_adapters::agent_install::installed_version(&home.0, "fake-agent").as_deref(),
        Some("1.0.0")
    );
    let out = std::process::Command::new(launcher(&home))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "fake-agent 1.0.0"
    );
    // The release gone back from is kept, but never offered as a kept version: going forward is the list's own version.
    assert!(home.agents().join("fake-agent").join("1.1.0").is_dir());
    assert!(kept_versions(&l, "fake-agent", PLATFORM, &home.0).is_empty());
    assert_eq!(
        plan_version(&l, "fake-agent", "1.1.0", PLATFORM, &home.0).map(|p| (p.is_kept(), p.change)),
        Ok((false, Change::Upgrade))
    );
}

#[test]
fn track_pin_and_outside_the_range_keep_nothing_to_go_back_to() {
    let refused = |l: &AgentList, home: &Home| {
        assert!(kept_versions(l, "fake-agent", PLATFORM, &home.0).is_empty());
        let e = plan_version(l, "fake-agent", "1.0.0", PLATFORM, &home.0).unwrap_err();
        assert_eq!((e.code, e.detail.as_str()), (Code::NotOffered, "version"));
    };
    // `track` (the default here): only the list's own version.
    let home = Home::new();
    run(&home, &Opts::new("1.0.0", OLD), OLD).unwrap();
    run(&home, &Opts::new("1.1.0", GOOD), GOOD).unwrap();
    refused(&list(&Opts::new("1.1.0", GOOD)), &home);
    // A range that starts above the kept version.
    let home = Home::new();
    run(&home, &Opts::new("1.0.0", OLD), OLD).unwrap();
    run(
        &home,
        &Opts::new("1.1.0", GOOD).range("1.1.0", "1.9.9"),
        GOOD,
    )
    .unwrap();
    refused(
        &list(&Opts::new("1.1.0", GOOD).range("1.1.0", "1.9.9")),
        &home,
    );
    // A version that is not kept, and one that is not a version.
    let home = Home::new();
    let l = two_installed(&home, "1.0.0");
    for v in ["0.9.0", "../1.0.0"] {
        let e = plan_version(&l, "fake-agent", v, PLATFORM, &home.0).unwrap_err();
        assert_eq!(
            (e.code, e.detail.as_str()),
            (Code::NotOffered, "version"),
            "{v}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_kept_folder_or_program_that_is_a_link_is_not_offered() {
    let home = Home::new();
    let l = two_installed(&home, "1.0.0");
    let kept = home.agents().join("fake-agent").join("1.0.0");
    let elsewhere = home.0.join("elsewhere");
    std::fs::rename(&kept, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &kept).unwrap();
    assert!(kept_versions(&l, "fake-agent", PLATFORM, &home.0).is_empty());
    std::fs::remove_file(&kept).unwrap();
    std::fs::create_dir(&kept).unwrap();
    std::os::unix::fs::symlink(elsewhere.join("fake-agent"), kept.join("fake-agent")).unwrap();
    assert!(kept_versions(&l, "fake-agent", PLATFORM, &home.0).is_empty());
    assert!(plan_version(&l, "fake-agent", "1.0.0", PLATFORM, &home.0).is_err());
}

#[test]
fn a_failed_relink_puts_the_launcher_back_and_keeps_the_kept_folder() {
    let home = Home::new();
    let l = two_installed(&home, "1.0.0");
    let before = leads_to(&home);
    let p = plan_version(&l, "fake-agent", "1.0.0", PLATFORM, &home.0).unwrap();
    let net = Net::default();
    let mut t = tools(&net, &Sig(true));
    t.fault = Some(Fault::BeforeCurrent);
    assert_eq!(
        install(&p, &approval(&p), &home.0, &t).unwrap_err().detail,
        "injected"
    );
    assert_eq!(leads_to(&home), before);
    let kept = home.agents().join("fake-agent").join("1.0.0");
    assert!(kept.join(program()).is_file(), "the kept folder stays");
    // A kept program that no longer passes `verify` is not linked, and its folder stays too.
    std::fs::write(kept.join(program()), bytes("#!/bin/sh\necho broken\n")).unwrap();
    let e = install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true))).unwrap_err();
    assert_eq!(e.code, Code::VerifyFailed);
    assert!(kept.join(program()).is_file());
    assert_eq!(
        agora_adapters::agent_install::installed_version(&home.0, "fake-agent").as_deref(),
        Some("1.1.0")
    );
}

#[test]
fn a_kept_version_from_another_publisher_with_no_record_or_changed_bytes_is_not_offered() {
    let home = Home::new();
    let l = two_installed(&home, "1.0.0");
    let kept = home.agents().join("fake-agent").join("1.0.0");
    let origin = std::fs::read_to_string(kept.join(".agora-origin")).unwrap();
    assert_eq!(
        origin,
        format!(
            "agora-origin-v1\nfake-official\n{}\n{}\n",
            publisher_key(),
            sha(OLD)
        )
    );
    let offered = |home: &Home| kept_versions(&l, "fake-agent", PLATFORM, &home.0);
    // Installed from another publisher (a revoked one replaced by the list's current one), or under a key since rotated: its bytes never
    // come back under the new name.
    for other in [
        origin.replace("fake-official", "old-publisher"),
        origin.replace(&publisher_key(), &"0".repeat(64)),
    ] {
        std::fs::write(kept.join(".agora-origin"), other).unwrap();
        assert!(offered(&home).is_empty());
    }
    // No record (installed before records were written): not offered either.
    std::fs::remove_file(kept.join(".agora-origin")).unwrap();
    assert!(offered(&home).is_empty());
    // Bytes changed since their install: listed by the record's publisher, but the plan refuses them.
    std::fs::write(kept.join(".agora-origin"), &origin).unwrap();
    assert_eq!(offered(&home), ["1.0.0"]);
    std::fs::write(
        kept.join(program()),
        bytes("#!/bin/sh\necho \"fake-agent 6.6.6\"\n"),
    )
    .unwrap();
    let e = plan_version(&l, "fake-agent", "1.0.0", PLATFORM, &home.0).unwrap_err();
    assert_eq!((e.code, e.detail.as_str()), (Code::NotOffered, "version"));
}

#[cfg(unix)]
#[test]
fn a_kept_folder_or_program_others_can_write_is_not_offered() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new();
    let l = two_installed(&home, "1.0.0");
    let kept = home.agents().join("fake-agent").join("1.0.0");
    let mode =
        |p: &Path, m: u32| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
    mode(&kept, 0o777);
    assert!(kept_versions(&l, "fake-agent", PLATFORM, &home.0).is_empty());
    mode(&kept, 0o700);
    mode(&kept.join("fake-agent"), 0o722);
    assert!(kept_versions(&l, "fake-agent", PLATFORM, &home.0).is_empty());
    mode(&kept.join("fake-agent"), 0o700);
    assert_eq!(
        kept_versions(&l, "fake-agent", PLATFORM, &home.0),
        ["1.0.0"]
    );
}

// ---- ADR-0142 Amendment B: the first-party list kept on the node ----

/// The release key of these tests (a public, fixed seed: fake by construction) as a pinned key file holds it.
fn release_public(k: &Ed25519KeyPair) -> agora_protocol::sshsig::PublicKey {
    use agora_protocol::sshsig;
    let mut blob = Vec::new();
    for part in [sshsig::KEY_TYPE.as_bytes(), k.public_key().as_ref()] {
        blob.extend_from_slice(&(part.len() as u32).to_be_bytes());
        blob.extend_from_slice(part);
    }
    sshsig::PublicKey::parse(&format!(
        "agora-release {} {}",
        sshsig::KEY_TYPE,
        sshsig::base64_encode(&blob)
    ))
    .unwrap()
}

/// The first-party list `version` (the same entry as [`signed_list`]'s) as a release publishes it: its payload and an SSHSIG of it by
/// `k` under `namespace`.
fn first_party(o: &Opts, version: u64, k: &Ed25519KeyPair, namespace: &str) -> (String, String) {
    use agora_protocol::sshsig;
    let (envelope, _) = signed_list(o, version);
    let v: serde_json::Value = serde_json::from_str(&envelope).unwrap();
    let payload = v["payload"].as_str().unwrap().to_string();
    let data = sshsig::signed_data(
        namespace,
        b"",
        b"sha512",
        &sshsig::sha512(payload.as_bytes()),
    );
    let sig = sshsig::armour(&release_public(k).blob(), namespace, k.sign(&data).as_ref());
    (payload, sig)
}

const LIST_NS: &str = agora_protocol::release::AGENT_LIST_NAMESPACE;

/// A first-party list is kept only when it opens under the release key and its namespace and is not older than the one kept; a
/// refused one leaves the kept list as it was. Its record is its own: an owner list of any version neither holds it back nor is held
/// back by it.
#[test]
fn a_first_party_list_is_kept_only_when_it_opens_and_has_its_own_record() {
    use agora_adapters::agent_install::{
        first_party_path, first_party_state_path, has_list, keep_first_party, load_first_party,
    };
    let home = Home::new();
    let o = Opts::new("1.2.3", GOOD);
    let release = Ed25519KeyPair::from_seed_unchecked(&[21; 32]).unwrap();
    let key = release_public(&release);
    assert!(!has_list(&home.0));
    assert_eq!(
        load_first_party(&home.0, &key, 1).unwrap_err().detail,
        "no_list"
    );
    // An owner list's record far ahead does not hold the first-party list back.
    remember_list_version(&home.0, 1_000_000).unwrap();
    let (p5, s5) = first_party(&o, 5, &release, LIST_NS);
    assert_eq!(
        keep_first_party(&home.0, &p5, &s5, &key, 1)
            .unwrap()
            .version,
        5
    );
    assert!(has_list(&home.0));
    assert_eq!(load_first_party(&home.0, &key, 1).unwrap().version, 5);
    assert_eq!(
        last_seen_version(&home.0).unwrap(),
        1_000_000,
        "the owner list's record is untouched"
    );
    assert!(first_party_state_path(&home.0).is_file());
    let kept = std::fs::read(first_party_path(&home.0)).unwrap();
    // Refused, and the kept list stays byte for byte: another key, another namespace, older, expired, changed bytes.
    let other = Ed25519KeyPair::from_seed_unchecked(&[22; 32]).unwrap();
    let (p6, _) = first_party(&o, 6, &release, LIST_NS);
    let refusals = [
        first_party(&o, 6, &other, LIST_NS),
        first_party(&o, 6, &release, "agora-release-manifest"),
        first_party(&o, 6, &release, "file"),
        first_party(&o, 4, &release, LIST_NS),
        (
            p6.replace("1.2.3", "1.2.4"),
            first_party(&o, 6, &release, LIST_NS).1,
        ),
    ];
    for (i, (p, s)) in refusals.iter().enumerate() {
        let e = keep_first_party(&home.0, p, s, &key, 1).unwrap_err();
        assert_eq!(e.code, Code::IndexInvalid, "{i}");
        assert_eq!(
            std::fs::read(first_party_path(&home.0)).unwrap(),
            kept,
            "{i}"
        );
    }
    assert_eq!(
        keep_first_party(
            &home.0,
            &p6,
            &first_party(&o, 6, &release, LIST_NS).1,
            &key,
            2_000_000_000_000
        )
        .unwrap_err()
        .detail,
        "expired"
    );
    // A newer one replaces it; the older is then a rollback, kept file or not.
    let (p7, s7) = first_party(&o, 7, &release, LIST_NS);
    assert_eq!(
        keep_first_party(&home.0, &p7, &s7, &key, 1)
            .unwrap()
            .version,
        7
    );
    assert_eq!(
        keep_first_party(&home.0, &p5, &s5, &key, 1)
            .unwrap_err()
            .detail,
        "rollback"
    );
    assert_eq!(load_first_party(&home.0, &key, 1).unwrap().version, 7);
    // The kept list is opened again at each use: expired later, or under another pin, it is refused (fail closed).
    assert_eq!(
        load_first_party(&home.0, &key, 2_000_000_000_000)
            .unwrap_err()
            .detail,
        "expired"
    );
    assert_eq!(
        load_first_party(&home.0, &release_public(&other), 1)
            .unwrap_err()
            .detail,
        "signature"
    );
    // A kept file that is not the node's own shape is refused, never half read.
    std::fs::write(first_party_path(&home.0), "{\"payload\":\"x\"}").unwrap();
    assert_eq!(
        load_first_party(&home.0, &key, 1).unwrap_err().detail,
        "malformed"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        keep_first_party(&home.0, &p7, &s7, &key, 1).unwrap();
        let mode = std::fs::metadata(first_party_path(&home.0))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
}

/// A keep whose file cannot be written (a full disk; here a folder it may not write) leaves the record where it was, so the list kept
/// before still opens rather than sitting below a record that moved without it.
#[cfg(unix)]
#[test]
fn a_first_party_list_that_cannot_be_written_moves_no_record() {
    use agora_adapters::agent_install::{
        first_party_path, first_party_state_path, keep_first_party, load_first_party,
    };
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new();
    let o = Opts::new("1.2.3", GOOD);
    let release = Ed25519KeyPair::from_seed_unchecked(&[21; 32]).unwrap();
    let key = release_public(&release);
    let (p5, s5) = first_party(&o, 5, &release, LIST_NS);
    keep_first_party(&home.0, &p5, &s5, &key, 1).unwrap();
    let record = std::fs::read(first_party_state_path(&home.0)).unwrap();
    let kept = std::fs::read(first_party_path(&home.0)).unwrap();
    let mode = |m: u32| {
        std::fs::set_permissions(&home.0, std::fs::Permissions::from_mode(m)).unwrap();
    };
    mode(0o500);
    // Someone the folder's mode does not stop (root) cannot run this check.
    if std::fs::write(home.0.join("probe"), b"x").is_ok() {
        mode(0o700);
        return;
    }
    let (p7, s7) = first_party(&o, 7, &release, LIST_NS);
    let e = keep_first_party(&home.0, &p7, &s7, &key, 1).unwrap_err();
    mode(0o700);
    assert_ne!(e.code, Code::IndexInvalid, "{e:?}");
    assert_eq!(
        std::fs::read(first_party_state_path(&home.0)).unwrap(),
        record
    );
    assert_eq!(std::fs::read(first_party_path(&home.0)).unwrap(), kept);
    assert_eq!(load_first_party(&home.0, &key, 1).unwrap().version, 5);
    // Writable again, the newer list is kept as usual.
    assert_eq!(
        keep_first_party(&home.0, &p7, &s7, &key, 1)
            .unwrap()
            .version,
        7
    );
}

/// A first-party list whose version (its release's time) is more than a day ahead of the clock is refused, so a list signed far in
/// the future cannot move the record past every later list; a day ahead is still taken.
#[test]
fn a_first_party_list_from_the_future_is_refused() {
    use agora_adapters::agent_install::{first_party_state_path, keep_first_party};
    use agora_adapters::agent_packages::MAX_FIRST_PARTY_AHEAD_MS;
    let home = Home::new();
    let o = Opts::new("1.2.3", GOOD);
    let release = Ed25519KeyPair::from_seed_unchecked(&[21; 32]).unwrap();
    let key = release_public(&release);
    let now = 1_000_000_000;
    let (far, far_sig) = first_party(&o, now + MAX_FIRST_PARTY_AHEAD_MS + 1, &release, LIST_NS);
    assert_eq!(
        keep_first_party(&home.0, &far, &far_sig, &key, now)
            .unwrap_err()
            .detail,
        "future"
    );
    assert!(!first_party_state_path(&home.0).exists());
    let (near, near_sig) = first_party(&o, now + MAX_FIRST_PARTY_AHEAD_MS, &release, LIST_NS);
    assert_eq!(
        keep_first_party(&home.0, &near, &near_sig, &key, now)
            .unwrap()
            .version,
        now + MAX_FIRST_PARTY_AHEAD_MS
    );
}

/// A first-party record that cannot be read refuses every first-party list (#923), as the owner list's does.
#[test]
fn an_unreadable_first_party_record_refuses_every_first_party_list() {
    use agora_adapters::agent_install::{first_party_state_path, keep_first_party};
    let home = Home::new();
    let release = Ed25519KeyPair::from_seed_unchecked(&[21; 32]).unwrap();
    let key = release_public(&release);
    std::fs::create_dir_all(home.agents()).unwrap();
    std::fs::write(first_party_state_path(&home.0), "not a record").unwrap();
    let (p, s) = first_party(&Opts::new("1.2.3", GOOD), 9, &release, LIST_NS);
    assert_eq!(
        keep_first_party(&home.0, &p, &s, &key, 1)
            .unwrap_err()
            .detail,
        "list_state_unreadable"
    );
}

/// The owner's own list stays the machine's source when there is one; the first-party list is offered only without it.
#[test]
fn the_owners_list_comes_before_the_first_party_list() {
    use agora_adapters::agent_install::{
        keep_first_party, load_offered, root_key_path, source_path,
    };
    let home = Home::new();
    let o = Opts::new("1.2.3", GOOD);
    let release = Ed25519KeyPair::from_seed_unchecked(&[21; 32]).unwrap();
    let key = release_public(&release);
    assert_eq!(
        load_offered(&home.0, Some(&key), 1).unwrap_err().detail,
        "no_list"
    );
    let (p, s) = first_party(&o, 9, &release, LIST_NS);
    keep_first_party(&home.0, &p, &s, &key, 1).unwrap();
    assert_eq!(load_offered(&home.0, Some(&key), 1).unwrap().version, 9);
    // A pinned key that could not be read: refused, never opened under another key.
    assert_eq!(
        load_offered(&home.0, None, 1).unwrap_err().detail,
        "release_key"
    );
    let (owner, root) = signed_list(&o, 3);
    std::fs::write(source_path(&home.0), owner).unwrap();
    std::fs::write(root_key_path(&home.0), root).unwrap();
    assert_eq!(
        load_offered(&home.0, Some(&key), 1).unwrap().version,
        3,
        "the owner's list"
    );
    // The owner's list that no longer opens is refused; the first-party list does not stand in for it.
    std::fs::remove_file(root_key_path(&home.0)).unwrap();
    assert_eq!(
        load_offered(&home.0, Some(&key), 1).unwrap_err().detail,
        "no_root_key"
    );
}

// ---- ADR-0142 Amendment C: an archive-tree entry ----------------------------------------------------------------------------

const TREE_GZ: &str = "https://agents.example.com/fake-agent-1.2.3-tree.tar.gz";
/// The entrypoint reads its version from a file beside it: it runs only from its own folder, with the tree around it.
const TREE_MAIN: &str =
    "#!/bin/sh\n. \"$(dirname \"$0\")/../lib/ver.sh\"\necho \"fake-agent $V\"\n";

/// This system's platform key: a tree's list names it, since the list holds a `windows-*` key's entrypoint to `.exe` and the plan
/// wants the name this system gives a program, so the fixture is one a real list for this system would be.
fn host() -> String {
    agora_platform::platform_key().unwrap()
}

/// A format-2 owner list whose one entry is a tree at [`TREE_GZ`] with `files` under `pkg/`, for this system's key ([`host`]).
fn tree_list(sha256: &str, files: &[(&str, bool)]) -> AgentList {
    let host = host();
    let root = Ed25519KeyPair::from_seed_unchecked(&[1; 32]).unwrap();
    let files: Vec<serde_json::Value> = files
        .iter()
        .map(|(p, x)| json!({"path": p, "exec": x}))
        .collect();
    let payload = json!({
        "format": 2, "version": 3, "expires_ms": 2_000_000_000_000_u64,
        "publishers": [{"id": "fake-official", "key": publisher_key(), "revoked": false}],
        "agents": [{
            "name": "fake-agent", "display": "Fake Agent",
            "changelog": "https://agents.example.com/changes", "homepage": "https://agents.example.com",
            "publisher": "fake-official", "version_policy": "track", "version": "1.2.3",
            "provides": ["fake-agent"],
            "verify": {"args": ["--version"], "regex": "fake-agent [0-9]+"},
            "installer": {"kind": "archive-tree", "platforms": {host: {
                "url": TREE_GZ, "sha256": sha256, "root": "pkg", "entrypoint": TREE_ENTRY.as_str(), "files": files}}},
        }],
    })
    .to_string();
    let envelope =
        json!({"payload": payload, "sig": hex(root.sign(payload.as_bytes()).as_ref())}).to_string();
    verify_list(&envelope, &hex(root.public_key().as_ref()), 1, 0).unwrap()
}

/// The tree's entrypoint: the entry's one program as this system names it (`.exe` on Windows), which is what the plan looks for.
static TREE_ENTRY: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| format!("bin/fake-agent{}", agora_platform::EXECUTABLE_SUFFIX));

fn tree_files() -> Vec<(&'static str, bool)> {
    vec![
        (TREE_ENTRY.as_str(), true),
        ("lib/ver.sh", false),
        ("share/notes.txt", false),
    ]
}

fn tree_body(extra: &[(&str, &[u8])]) -> Vec<u8> {
    let main = format!("pkg/{}", TREE_ENTRY.as_str());
    let main_bytes = bytes(TREE_MAIN);
    let mut files: Vec<(&str, &[u8])> = vec![
        ("README.md", b"outside the root"),
        (main.as_str(), &main_bytes),
        ("pkg/lib/ver.sh", b"V=1.2.3\n"),
        ("pkg/share/notes.txt", b"notes"),
    ];
    files.extend_from_slice(extra);
    tar_gz(&files)
}

fn run_tree(
    home: &Home,
    body: &[u8],
    files: &[(&str, bool)],
) -> Result<agora_adapters::agent_install::Outcome, InstallError> {
    let l = tree_list(&hex(digest::digest(&digest::SHA256, body).as_ref()), files);
    let p = plan(&l, "fake-agent", &host(), &home.0)?;
    let mut net = Net::serving("");
    net.bodies.insert(TREE_GZ.into(), body.to_vec());
    install(&p, &approval(&p), &home.0, &tools(&net, &Sig(true)))
}

/// ADR-0142 Amendment C: a tree is written whole into its version folder, each file at its path with the list's mode, the entrypoint
/// verified where it lies; the launcher and the node's lookup lead to it, not to a copy.
#[test]
fn a_tree_is_installed_whole_and_its_entrypoint_runs_in_its_folder() {
    let home = Home::new();
    let o = run_tree(&home, &tree_body(&[]), &tree_files()).unwrap();
    assert_eq!(o.version, "1.2.3");
    assert_eq!(
        std::fs::read_to_string(o.dir.join("lib/ver.sh")).unwrap(),
        "V=1.2.3\n"
    );
    assert_eq!(
        std::fs::read_to_string(o.dir.join("share/notes.txt")).unwrap(),
        "notes"
    );
    assert_eq!(
        std::fs::read_to_string(o.dir.join(".agora-entrypoint")).unwrap(),
        format!("{}\n", TREE_ENTRY.as_str())
    );
    assert!(
        !o.dir.join("README.md").exists(),
        "nothing outside the root"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &str| {
            std::fs::metadata(o.dir.join(p))
                .unwrap()
                .permissions()
                .mode()
                & 0o777
        };
        assert_eq!(mode("bin/fake-agent") & 0o100, 0o100, "the program runs");
        assert_eq!(mode("lib/ver.sh") & 0o111, 0, "a data file does not");
        assert_eq!(mode("lib") & 0o077, 0, "folders are the owner's");
    }
    let found = agora_adapters::agent_install::installed_program(&home.0, "fake-agent").unwrap();
    assert_eq!(
        found.path,
        std::fs::canonicalize(o.dir.join(TREE_ENTRY.as_str())).unwrap()
    );
    let out = std::process::Command::new(&found.path)
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "fake-agent 1.2.3\n");
    assert!(released(&home));
    nothing_live(&home, "none");
}

/// Every file under `dir`, by its path relative to it (`/`-separated), sorted.
fn files_under(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            if e.file_type().unwrap().is_dir() {
                todo.push(e.path());
            } else {
                let rel = e.path().strip_prefix(dir).unwrap().to_path_buf();
                let parts: Vec<String> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                out.push(parts.join("/"));
            }
        }
    }
    out.sort();
    out
}

/// t-6554 S5b: what the program writes for itself while it is verified (its home, its working folder; Codex's `.codex`) never stays
/// in the version folder, which holds exactly the listed files and the two records; the throwaway home goes too.
#[test]
fn a_verify_leaves_nothing_in_the_version_folder() {
    let main = "#!/bin/sh
mkdir -p \"$HOME/.fake-agent/tmp\" && echo s > \"$HOME/.fake-agent/tmp/lock\" && echo c > ./cwd-note && \
                . \"$(dirname \"$0\")/../lib/ver.sh\" && echo \"fake-agent $V\"\n";
    let entry = format!("pkg/{}", TREE_ENTRY.as_str());
    let body = tar_gz(&[
        (entry.as_str(), &bytes(main)),
        ("pkg/lib/ver.sh", b"V=1.2.3\n"),
        ("pkg/share/notes.txt", b"notes"),
    ]);
    let home = Home::new();
    let o = run_tree(&home, &body, &tree_files()).unwrap();
    assert_eq!(
        files_under(&o.dir),
        [
            ".agora-entrypoint",
            ".agora-origin",
            TREE_ENTRY.as_str(),
            "lib/ver.sh",
            "share/notes.txt"
        ]
    );
    assert!(released(&home));
    nothing_live(&home, "none");
}

/// The plan carries the tree, its action is `archive-tree` with every file (bound into v2 bytes), and a tree has no go-back.
#[test]
fn a_tree_plan_names_every_file_and_has_no_kept_versions() {
    let home = Home::new();
    let body = tree_body(&[]);
    let l = tree_list(
        &hex(digest::digest(&digest::SHA256, &body).as_ref()),
        &tree_files(),
    );
    let p = plan(&l, "fake-agent", &host(), &home.0).unwrap();
    let a = action(&p, "laptop", 3);
    assert_eq!(a.installer, "archive-tree");
    assert_eq!(a.archive_root, "pkg");
    assert_eq!(
        a.files
            .iter()
            .map(|f| (f.path.as_str(), f.exec))
            .collect::<Vec<_>>(),
        tree_files()
    );
    assert!(agora_protocol::agent_install::tree_fields_agree(&a));
    assert!(
        agora_protocol::agent_install::action_bytes(&a).starts_with(b"agent-install-action-v2\0")
    );
    assert_ne!(action_hash(&p, "laptop", 3), [0u8; 32]);
    assert!(kept_versions(&l, "fake-agent", &host(), &home.0).is_empty());
}

/// A tree whose archive breaks a rule installs nothing: no version folder, no launcher, no temporary folder.
#[test]
fn a_crafted_tree_installs_nothing() {
    let home = Home::new();
    for (extra, files, word) in [
        (
            vec![("pkg/lib/extra.so", b"x".as_slice())],
            tree_files(),
            "archive_unlisted",
        ),
        (
            vec![],
            [tree_files(), vec![("lib/missing.so", false)]].concat(),
            "archive_program_missing",
        ),
        (
            vec![("pkg/../escape", b"x".as_slice())],
            tree_files(),
            "archive_unsafe_path",
        ),
        (
            vec![("pkg/lib/ver.sh", b"V=6.6.6\n".as_slice())],
            tree_files(),
            "archive_duplicate",
        ),
    ] {
        let e = run_tree(&home, &tree_body(&extra), &files).unwrap_err();
        assert_eq!((e.code, e.detail.as_str()), (Code::UnsupportedFormat, word));
        nothing_live(&home, "1.2.3");
        assert!(!launcher(&home).exists());
        assert!(released(&home));
    }
}
