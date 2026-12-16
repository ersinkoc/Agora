#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]
//! ADR-0151 Amendment B, t-8744: attacks on the root updater, each test named for the attack it tries. All need root and a private
//! `AGORA_ROOT_UPDATE_TEST_DIR`, so they are `#[ignore]`d: run them as root inside a throwaway container, never on a live service.
use std::fs;
use std::os::unix::fs::{symlink, DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use agora_node::release::{MANIFEST_FILE, MANIFEST_NAMESPACE};
use agora_node::root_step::install_state::{InstallState, StateError};
use agora_node::root_step::signed_release::verify_staged;
use agora_node::root_step::transaction::{
    apply_release, record_restart, Outcome, TransactionError,
};
use agora_platform::RootUpdateFiles;

const TARGET: &str = "x86_64-unknown-linux-gnu";
const ASSET: &str = "agora-x86_64-unknown-linux-gnu";
const SUB: u32 = 65534;

type Hostile<'a> = (&'a str, Box<dyn Fn() + 'a>);
type Case = (&'static str, Box<dyn Fn(&Scene)>);

fn sh(c: &mut Command) {
    let r = c.output().unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
}

fn sha(p: &[u8]) -> String {
    let d = ring::digest::digest(&ring::digest::SHA256, p);
    d.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn manifest_text(version: &str, channel: &str, program: &[u8]) -> String {
    format!(
        "{{\"format\":1,\"version\":\"{version}\",\"channel\":\"{channel}\",\"published_ms\":1,\"targets\":[{{\"target\":\"{TARGET}\",\"file\":\"{ASSET}\",\"size\":{},\"sha256\":\"{}\"}}]}}\n",
        program.len(),
        sha(program)
    )
}

fn sign(signer: &Path, file: &Path, ns: &str) {
    let _ = fs::remove_file(format!("{}.sig", file.display()));
    sh(Command::new("/usr/bin/ssh-keygen")
        .args(["-Y", "sign", "-f"])
        .arg(signer)
        .args(["-n", ns])
        .arg(file));
}

/// A full bundle; `asset_ns`/`manifest_ns` let a test sign in the wrong namespace.
fn bundle_ns(
    dir: &Path,
    signer: &Path,
    version: &str,
    channel: &str,
    program: &[u8],
    asset_ns: &str,
    manifest_ns: &str,
) {
    fs::write(dir.join(ASSET), program).unwrap();
    fs::write(
        dir.join(format!("{ASSET}.sha256")),
        format!("{}  {ASSET}\n", sha(program)),
    )
    .unwrap();
    fs::write(
        dir.join(MANIFEST_FILE),
        manifest_text(version, channel, program),
    )
    .unwrap();
    sign(signer, &dir.join(ASSET), asset_ns);
    sign(signer, &dir.join(MANIFEST_FILE), manifest_ns);
}

fn bundle(dir: &Path, signer: &Path, version: &str, program: &[u8]) {
    bundle_ns(
        dir,
        signer,
        version,
        "stable",
        program,
        "file",
        MANIFEST_NAMESPACE,
    );
}

fn give(inbox: &Path) {
    sh(Command::new("/usr/bin/chown")
        .args(["-R", "--", "65534:65534"])
        .arg(inbox));
}

struct Scene {
    dir: PathBuf,
    staging: PathBuf,
    inbox: PathBuf,
    dest: PathBuf,
    pin: PathBuf,
    signer: PathBuf,
}

fn scene(name: &str, installed_version: &str, installed: &[u8]) -> Scene {
    let base = PathBuf::from(std::env::var_os("AGORA_ROOT_UPDATE_TEST_DIR").unwrap()).join(name);
    let _ = fs::remove_dir_all(&base);
    fs::DirBuilder::new().mode(0o755).create(&base).unwrap();
    let staging = base.join(".root-update");
    let inbox = base.join("inbox");
    for f in [&staging, &inbox] {
        fs::DirBuilder::new().mode(0o700).create(f).unwrap();
    }
    let signer = base.join("fixture-key");
    sh(Command::new("/usr/bin/ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(&signer));
    let pin = base.join("release-key.pub");
    fs::write(
        &pin,
        format!(
            "agora-release {}",
            fs::read_to_string(base.join("fixture-key.pub")).unwrap()
        ),
    )
    .unwrap();
    bundle(&staging, &signer, installed_version, installed);
    let rel = verify_staged(&staging, &pin, TARGET, "stable").unwrap();
    fs::write(
        staging.join("install-state.json"),
        serde_json::to_vec(&InstallState::from_installed(&rel)).unwrap(),
    )
    .unwrap();
    let dest = base.join("agora");
    fs::write(&dest, installed).unwrap();
    fs::set_permissions(&dest, fs::Permissions::from_mode(0o755)).unwrap();
    Scene {
        dir: base,
        staging,
        inbox,
        dest,
        pin,
        signer,
    }
}

impl Scene {
    fn open(&self) -> std::io::Result<RootUpdateFiles> {
        RootUpdateFiles::open(&self.dest, &self.inbox, SUB)
    }
    fn apply(&self) -> Result<Outcome, TransactionError> {
        let f = self.open().unwrap();
        apply_release(&f, &self.pin, TARGET, "stable")
    }
}

#[test]
#[ignore = "root + container"]
fn a_non_root_user_cannot_write_the_stage_or_the_program_dir() {
    let s = scene("a1", "0.3.78", b"old");
    let try_as_user = |p: &Path| {
        Command::new("/usr/bin/setpriv")
            .args([
                "--reuid=65534",
                "--regid=65534",
                "--clear-groups",
                "/bin/sh",
                "-c",
                &format!("echo x > '{}'", p.display()),
            ])
            .status()
            .unwrap()
            .success()
    };
    // the scene dir is root 0755: no user write anywhere but the inbox
    assert!(!try_as_user(&s.staging.join("evil")), "stage writable");
    assert!(!try_as_user(&s.dir.join("evil")), "scene dir writable");
    assert!(!try_as_user(&s.dest), "program writable");
    assert!(
        !try_as_user(&s.inbox.join("ok")),
        "inbox is root-owned until given"
    );
    give(&s.inbox);
    assert!(try_as_user(&s.inbox.join("ok")));
}

#[test]
#[ignore = "root + container"]
fn hostile_inbox_entries_are_refused_and_nothing_lands_in_the_stage() {
    let s = scene("a2", "0.3.78", b"old");
    let new = b"new";
    bundle(&s.inbox, &s.signer, "0.3.79", new);
    give(&s.inbox);
    let ino = |n: &str| s.inbox.join(n);
    let before = fs::read(&s.dest).unwrap();
    // each hostile replacement of the program entry
    let hostile: Vec<Hostile> = vec![
        (
            "symlink to a root file",
            Box::new(|| {
                fs::remove_file(ino(ASSET)).unwrap();
                symlink("/etc/shadow", ino(ASSET)).unwrap();
            }),
        ),
        (
            "symlink to the stage state",
            Box::new(|| {
                fs::remove_file(ino(ASSET)).unwrap();
                symlink(s.staging.join("install-state.json"), ino(ASSET)).unwrap();
            }),
        ),
        (
            "directory",
            Box::new(|| {
                fs::remove_file(ino(ASSET)).unwrap();
                fs::create_dir(ino(ASSET)).unwrap();
            }),
        ),
        (
            "fifo",
            Box::new(|| {
                fs::remove_file(ino(ASSET)).unwrap();
                sh(Command::new("/usr/bin/mkfifo").arg(ino(ASSET)));
                give(&s.inbox);
            }),
        ),
        (
            "root-owned hardlink to the installed program",
            Box::new(|| {
                fs::remove_file(ino(ASSET)).unwrap();
                fs::hard_link(&s.dest, ino(ASSET)).unwrap();
            }),
        ),
        (
            "submitter file with two links",
            Box::new(|| {
                fs::remove_file(ino(ASSET)).unwrap();
                fs::write(ino(ASSET), new).unwrap();
                give(&s.inbox);
                fs::hard_link(ino(ASSET), ino("second")).unwrap();
            }),
        ),
        (
            "file owned by another uid",
            Box::new(|| {
                fs::remove_file(ino(ASSET)).unwrap();
                fs::write(ino(ASSET), new).unwrap();
                sh(Command::new("/usr/bin/chown")
                    .args(["1234:1234"])
                    .arg(ino(ASSET)));
            }),
        ),
        (
            "device node",
            Box::new(|| {
                fs::remove_file(ino(ASSET)).unwrap();
                sh(Command::new("/usr/bin/mknod")
                    .arg(ino(ASSET))
                    .args(["c", "1", "3"]));
                give(&s.inbox);
            }),
        ),
        (
            "empty regular file",
            Box::new(|| {
                fs::remove_file(ino(ASSET)).unwrap();
                fs::write(ino(ASSET), b"").unwrap();
                give(&s.inbox);
            }),
        ),
    ];
    for (what, make) in hostile {
        // restore a good bundle, then break exactly the program entry
        let _ = fs::remove_file(ino("second"));
        let _ = fs::remove_file(ino(ASSET));
        bundle(&s.inbox, &s.signer, "0.3.79", new);
        give(&s.inbox);
        make();
        let r = s.apply();
        assert!(r.is_err(), "{what}: accepted {r:?}");
        assert_eq!(
            fs::read(&s.dest).unwrap(),
            before,
            "{what}: program changed"
        );
        let st = fs::read_to_string(s.staging.join("install-state.json")).unwrap();
        assert!(!st.contains("pending\":{"), "{what}: pending written: {st}");
        let _ = fs::remove_dir(ino(ASSET));
    }
}

#[test]
#[ignore = "root + container"]
fn bundle_mixing_wrong_namespaces_wrong_key_channel_and_digest_are_refused() {
    let s = scene("a3", "0.3.78", b"old");
    let before = fs::read(&s.dest).unwrap();
    let mut cases: Vec<Case> = vec![];
    cases.push((
        "program signed in the manifest namespace",
        Box::new(|s| {
            bundle_ns(
                &s.inbox,
                &s.signer,
                "0.3.79",
                "stable",
                b"n",
                MANIFEST_NAMESPACE,
                MANIFEST_NAMESPACE,
            )
        }),
    ));
    cases.push((
        "manifest signed in the file namespace",
        Box::new(|s| {
            bundle_ns(
                &s.inbox, &s.signer, "0.3.79", "stable", b"n", "file", "file",
            )
        }),
    ));
    cases.push((
        "preview manifest on the stable pin",
        Box::new(|s| {
            bundle_ns(
                &s.inbox,
                &s.signer,
                "0.3.79-preview.1",
                "preview",
                b"n",
                "file",
                MANIFEST_NAMESPACE,
            )
        }),
    ));
    cases.push((
        "program bytes from another signed release",
        Box::new(|s| {
            bundle(&s.inbox, &s.signer, "0.3.79", b"n");
            let other = s.dir.join("other");
            fs::create_dir_all(&other).unwrap();
            bundle(&other, &s.signer, "0.3.80", b"different");
            fs::copy(other.join(ASSET), s.inbox.join(ASSET)).unwrap();
            fs::copy(
                other.join(format!("{ASSET}.sig")),
                s.inbox.join(format!("{ASSET}.sig")),
            )
            .unwrap();
        }),
    ));
    cases.push((
        "manifest of 0.3.80 with 0.3.79's signed program and sig",
        Box::new(|s| {
            bundle(&s.inbox, &s.signer, "0.3.80", b"n80");
            let other = s.dir.join("other2");
            fs::create_dir_all(&other).unwrap();
            bundle(&other, &s.signer, "0.3.79", b"n79");
            for f in [
                ASSET.to_string(),
                format!("{ASSET}.sig"),
                format!("{ASSET}.sha256"),
            ] {
                fs::copy(other.join(&f), s.inbox.join(&f)).unwrap();
            }
        }),
    ));
    cases.push((
        "signed by another key",
        Box::new(|s| {
            let k2 = s.dir.join("k2");
            sh(Command::new("/usr/bin/ssh-keygen")
                .args(["-q", "-t", "ed25519", "-N", "", "-f"])
                .arg(&k2));
            bundle(&s.inbox, &k2, "0.3.79", b"n");
        }),
    ));
    cases.push((
        "same version, other bytes",
        Box::new(|s| bundle(&s.inbox, &s.signer, "0.3.78", b"other bytes")),
    ));
    cases.push((
        "older version",
        Box::new(|s| bundle(&s.inbox, &s.signer, "0.3.77", b"older")),
    ));
    cases.push((
        "same version with leading zeros, other bytes",
        Box::new(|s| bundle(&s.inbox, &s.signer, "0.3.078", b"zeros")),
    ));
    cases.push((
        "older preview of a lower release",
        Box::new(|s| {
            bundle_ns(
                &s.inbox,
                &s.signer,
                "0.3.77-preview.9",
                "preview",
                b"p",
                "file",
                MANIFEST_NAMESPACE,
            )
        }),
    ));
    for (what, make) in cases {
        for e in fs::read_dir(&s.inbox).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                fs::remove_dir_all(p).unwrap()
            } else {
                fs::remove_file(p).unwrap()
            }
        }
        make(&s);
        give(&s.inbox);
        let r = s.apply();
        assert!(r.is_err(), "{what}: accepted {r:?}");
        assert_eq!(
            fs::read(&s.dest).unwrap(),
            before,
            "{what}: program changed"
        );
    }
}

#[test]
#[ignore = "root + container"]
fn a_state_record_that_lies_cannot_start_a_replacement() {
    let new = b"new bytes";
    let cases: Vec<Case> = vec![
        (
            "symlinked state",
            Box::new(|s| {
                let p = s.staging.join("install-state.json");
                let t = s.staging.join("real");
                fs::rename(&p, &t).unwrap();
                symlink(&t, &p).unwrap();
            }),
        ),
        (
            "state over 4096 bytes",
            Box::new(|s| {
                fs::write(s.staging.join("install-state.json"), vec![b' '; 5000]).unwrap();
            }),
        ),
        (
            "unknown field",
            Box::new(|s| {
                let p = s.staging.join("install-state.json");
                let t = fs::read_to_string(&p)
                    .unwrap()
                    .replacen('{', "{\"x\":1,", 1);
                fs::write(p, t).unwrap();
            }),
        ),
        (
            "uppercase digest",
            Box::new(|s| {
                let p = s.staging.join("install-state.json");
                let t = fs::read_to_string(&p).unwrap().to_uppercase();
                fs::write(p, t).unwrap();
            }),
        ),
        (
            "pending older than installed",
            Box::new(|s| {
                let p = s.staging.join("install-state.json");
                fs::write(p, format!("{{\"installed\":{{\"version\":\"0.3.78\",\"sha256\":\"{}\"}},\"pending\":{{\"version\":\"0.3.70\",\"sha256\":\"{}\"}}}}", sha(b"old"), sha(b"zzz"))).unwrap();
            }),
        ),
        (
            "pending with the installed digest",
            Box::new(|s| {
                let p = s.staging.join("install-state.json");
                fs::write(p, format!("{{\"installed\":{{\"version\":\"0.3.78\",\"sha256\":\"{}\"}},\"pending\":{{\"version\":\"0.3.79\",\"sha256\":\"{}\"}}}}", sha(b"old"), sha(b"old"))).unwrap();
            }),
        ),
        (
            "program bytes that match neither record",
            Box::new(|s| {
                fs::write(&s.dest, b"tampered").unwrap();
            }),
        ),
        (
            "version with 20 digits (wrap)",
            Box::new(|s| {
                let p = s.staging.join("install-state.json");
                fs::write(p, format!("{{\"installed\":{{\"version\":\"0.3.99999999999999999999\",\"sha256\":\"{}\"}},\"pending\":null}}", sha(b"old"))).unwrap();
            }),
        ),
        (
            "empty state",
            Box::new(|s| {
                fs::write(s.staging.join("install-state.json"), b"").unwrap();
            }),
        ),
        (
            "missing state",
            Box::new(|s| {
                fs::remove_file(s.staging.join("install-state.json")).unwrap();
            }),
        ),
    ];
    for (i, (what, make)) in cases.into_iter().enumerate() {
        let s = scene(&format!("a4-{i}"), "0.3.78", b"old");
        bundle(&s.inbox, &s.signer, "0.3.79", new);
        give(&s.inbox);
        make(&s);
        let before = fs::read(&s.dest).unwrap();
        let r = s.apply();
        assert!(r.is_err(), "{what}: accepted {r:?}");
        assert_eq!(
            fs::read(&s.dest).unwrap(),
            before,
            "{what}: program changed"
        );
    }
}

#[test]
#[ignore = "root + container"]
fn unsafe_directories_and_destinations_are_refused_at_open() {
    let cases: Vec<Case> = vec![
        (
            "stage mode 0755",
            Box::new(|s| {
                fs::set_permissions(&s.staging, fs::Permissions::from_mode(0o755)).unwrap()
            }),
        ),
        (
            "stage mode 0770",
            Box::new(|s| {
                fs::set_permissions(&s.staging, fs::Permissions::from_mode(0o770)).unwrap()
            }),
        ),
        (
            "stage owned by the submitter",
            Box::new(|s| {
                sh(Command::new("/usr/bin/chown")
                    .args(["65534"])
                    .arg(&s.staging))
            }),
        ),
        (
            "stage is a symlink",
            Box::new(|s| {
                let t = s.dir.join("real-stage");
                fs::rename(&s.staging, &t).unwrap();
                symlink(&t, &s.staging).unwrap();
            }),
        ),
        (
            "scene dir group writable",
            Box::new(|s| fs::set_permissions(&s.dir, fs::Permissions::from_mode(0o775)).unwrap()),
        ),
        (
            "scene dir owned by the submitter",
            Box::new(|s| sh(Command::new("/usr/bin/chown").args(["65534"]).arg(&s.dir))),
        ),
        (
            "program is a symlink",
            Box::new(|s| {
                let t = s.dir.join("real-agora");
                fs::rename(&s.dest, &t).unwrap();
                symlink(&t, &s.dest).unwrap();
            }),
        ),
        (
            "program group writable",
            Box::new(|s| fs::set_permissions(&s.dest, fs::Permissions::from_mode(0o775)).unwrap()),
        ),
        (
            "program setuid",
            Box::new(|s| fs::set_permissions(&s.dest, fs::Permissions::from_mode(0o4755)).unwrap()),
        ),
        (
            "program owned by the submitter",
            Box::new(|s| sh(Command::new("/usr/bin/chown").args(["65534"]).arg(&s.dest))),
        ),
        (
            "inbox group readable",
            Box::new(|s| fs::set_permissions(&s.inbox, fs::Permissions::from_mode(0o750)).unwrap()),
        ),
        (
            "inbox owned by root",
            Box::new(|s| sh(Command::new("/usr/bin/chown").args(["0"]).arg(&s.inbox))),
        ),
        (
            "inbox is a symlink",
            Box::new(|s| {
                let t = s.dir.join("real-inbox");
                fs::rename(&s.inbox, &t).unwrap();
                symlink(&t, &s.inbox).unwrap();
            }),
        ),
    ];
    for (i, (what, make)) in cases.into_iter().enumerate() {
        let s = scene(&format!("a5-{i}"), "0.3.78", b"old");
        sh(Command::new("/usr/bin/chown").args(["65534"]).arg(&s.inbox));
        make(&s);
        let r = s.open();
        assert!(r.is_err(), "{what}: opened");
    }
}

#[test]
#[ignore = "root + container"]
fn names_that_escape_or_hit_root_files_through_copy_asset_and_install() {
    let s = scene("a6", "0.3.78", b"old");
    give(&s.inbox);
    let f = s.open().unwrap();
    for bad in [
        "..", ".", "../x", "a/b", ".copying", ".hidden", "", "x y", "a\u{0}b",
    ] {
        assert!(f.copy_asset(bad, 100).is_err(), "copy {bad:?}");
        assert!(f.install_verified_asset(bad).is_err(), "install {bad:?}");
    }
    // Valid names that are NOT release assets must be refused too: the stage holds the root's own state, pin and settings.
    for own in ["install-state.json", "release-key.pub", "settings.json"] {
        fs::write(s.inbox.join(own), b"{}").unwrap();
        give(&s.inbox);
        let before = fs::read(s.staging.join(own)).ok();
        assert!(
            f.copy_asset(own, 4096).is_err(),
            "copy_asset accepted the root's own file name {own}"
        );
        assert!(
            f.install_verified_asset(own).is_err(),
            "install accepted {own}"
        );
        assert_eq!(fs::read(s.staging.join(own)).ok(), before, "{own} changed");
    }
}

#[test]
#[ignore = "root + container"]
fn an_inbox_rewritten_while_it_is_copied_never_installs_unsigned_bytes() {
    let s = scene("a7", "0.3.78", b"old");
    let new = vec![7u8; 64 * 1024 * 1024];
    bundle(&s.inbox, &s.signer, "0.3.79", &new);
    give(&s.inbox);
    let prog = s.inbox.join(ASSET);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let t = {
        let stop = stop.clone();
        let prog = prog.clone();
        std::thread::spawn(move || {
            use std::io::{Seek, Write};
            let mut f = fs::OpenOptions::new().write(true).open(prog).unwrap();
            let mut n = 0u8;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                f.seek(std::io::SeekFrom::Start(1_000_000)).unwrap();
                f.write_all(&[n]).unwrap();
                n = n.wrapping_add(1);
            }
        })
    };
    let r = s.apply();
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    t.join().unwrap();
    let got = fs::read(&s.dest).unwrap();
    println!("apply => {r:?}");
    assert!(
        got == b"old" || got == new,
        "installed bytes are neither the old nor the signed release"
    );
}

#[test]
#[ignore = "root + container"]
fn restart_recording_cannot_be_forged_by_a_swapped_program() {
    let s = scene("a8", "0.3.78", b"old");
    bundle(&s.inbox, &s.signer, "0.3.79", b"new");
    give(&s.inbox);
    assert!(matches!(s.apply(), Ok(Outcome::NeedsRestart { .. })));
    // an attacker (or admin) swaps the program before the restart is recorded
    fs::write(&s.dest, b"swapped").unwrap();
    let f = s.open().unwrap();
    assert!(matches!(
        record_restart(&f),
        Err(TransactionError::State(StateError::UnexpectedProgram))
    ));
}
