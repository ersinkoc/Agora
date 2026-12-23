//! The download belongs to one update, even after its previous owner was stopped.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

#[path = "support/download.rs"]
mod download;
use download::Folder;

fn folder() -> Folder {
    let root = Folder::new();
    fs::create_dir(root.join("tmp")).unwrap();
    fs::create_dir(root.join("home")).unwrap();
    root
}

fn update(root: &Path, check: bool, lang: &str) -> Output {
    // No release server or installed copy is needed. A closed loopback port ends the attempt.
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_agora"));
    cmd.env("AGORA_HOME", root.join("home"))
        .env("AGORA_LANG", lang)
        .env("no_proxy", "127.0.0.1")
        .env("TMPDIR", root.join("tmp"))
        .env("TEMP", root.join("tmp"))
        .env("TMP", root.join("tmp"))
        .args([
            "update",
            "--version",
            "9.9.9",
            "--release-url",
            "http://127.0.0.1:0/releases/download",
        ]);
    if check {
        cmd.arg("--check");
    }
    let out = cmd.output().unwrap();
    assert!(!out.status.success());
    out
}

const OLD: &str = "agora-update-0123456789abcdef0123456789abcdef";

#[test]
fn the_next_download_cleans_only_its_own_interrupted_work() {
    let root = folder();
    let work = root.join("home/update-work");
    let old = work.join(OLD);
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("partial"), b"unfinished").unwrap();
    let other = work.join(format!("{OLD}-other"));
    fs::create_dir(&other).unwrap();
    let public = root.join("tmp").join(OLD);
    fs::create_dir(&public).unwrap();
    update(&root, true, "en");
    assert!(old.is_dir());
    update(&root, false, "en");
    assert!(!old.exists());
    assert!(other.is_dir() && public.is_dir());
    assert_eq!(
        fs::read_dir(work)
            .unwrap()
            .filter(|e| e.as_ref().unwrap().path().is_dir())
            .count(),
        1
    );
}

#[test]
fn another_update_is_reported_without_disturbing_its_download() {
    let root = folder();
    let work = root.join("home/update-work");
    fs::create_dir(&work).unwrap();
    let lock = fs::File::create(work.join("lock")).unwrap();
    lock.lock().unwrap();
    let live = work.join(OLD);
    fs::create_dir(&live).unwrap();
    for (lang, words) in [
        ("en", "An update is already running"),
        ("tr", "Bir güncelleme zaten çalışıyor"),
    ] {
        let out = update(&root, false, lang);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(words), "{err}");
        assert!(live.is_dir());
    }
}

#[cfg(unix)]
#[test]
fn a_link_in_place_of_the_work_folder_is_refused() {
    let root = folder();
    let other = root.join("other");
    fs::create_dir_all(other.join(OLD)).unwrap();
    agora_platform::symlink(&other, &root.join("home/update-work")).unwrap();
    let out = update(&root, false, "en");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("update folder"),
        "{out:?}"
    );
    assert!(other.join(OLD).is_dir() && !other.join("lock").exists());
}

#[test]
fn an_unavailable_home_allows_a_repair_and_leaves_no_download() {
    let root = folder();
    let home = root.join("home");
    fs::remove_dir(&home).unwrap();
    fs::write(&home, b"not a folder").unwrap();
    let out = update(&root, false, "en");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("127.0.0.1"),
        "{out:?}"
    );
    assert_eq!(fs::read(home).unwrap(), b"not a folder");
    assert!(fs::read_dir(root.join("tmp")).unwrap().next().is_none());
}

#[test]
fn an_update_before_the_first_start_does_not_create_the_data_folder() {
    let root = folder();
    let home = root.join("home");
    fs::remove_dir(&home).unwrap();
    update(&root, false, "en");
    assert!(!home.exists());
    assert!(fs::read_dir(root.join("tmp")).unwrap().next().is_none());
}

#[test]
fn the_fixture_removes_a_partial_download_during_unwinding() {
    let dir = Folder::new();
    let path = dir.to_path_buf();
    fs::write(path.join("partial"), b"fixture").unwrap();
    let result = std::panic::catch_unwind(move || {
        let _dir = dir;
        panic!("interrupted test");
    });
    assert!(result.is_err() && !path.exists());
}

#[test]
fn only_an_old_fixture_of_a_dead_test_process_is_swept() {
    use std::time::{Duration, SystemTime};
    let root = Folder::new();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .arg("--list")
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let dead = child.id();
    assert!(child.wait().unwrap().success());
    drop(child);
    let nonce = "abcdef0123456789abcdef01";
    let stale = root.join(format!("{dead}-{nonce}"));
    let live = root.join(format!("{}-{nonce}", std::process::id()));
    let other = root.join(format!("{dead}-{nonce}-extra"));
    for dir in [&stale, &live, &other] {
        fs::create_dir(dir).unwrap();
    }
    let now = SystemTime::now();
    download::sweep(&root, now);
    assert!(stale.is_dir());
    download::sweep(&root, now + Duration::from_secs(90_000));
    assert!(!stale.exists() && live.is_dir() && other.is_dir());
}
