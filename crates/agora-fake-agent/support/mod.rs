//! The fake agent as a test process runs it: built once, then copied to a path of this process's own.
//!
//! Included by the tests that start agents (`#[path = "../../agora-fake-agent/support/mod.rs"] mod fake_agent_bin;`). On macOS cargo
//! copies a binary into place (never a hard link, cargo issue 10060), so every `cargo build`, even one with nothing to do, removes
//! `target/<profile>/agora-fake-agent` and copies it again. A test process that started an agent from that shared path while another
//! test process built got `ENOENT` or a partly written file (the agent died with signal 9). So each process builds under a lock file
//! the others take too, copies the result to `target/<profile>/fake-agent/<pid>/` (written aside, then renamed into place) while it
//! holds the lock, and runs only its own copy, which nothing else ever writes.
#![allow(dead_code)]

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

/// This process's own copy of `agora-fake-agent`, built and copied on the first call.
pub fn path() -> String {
    own_copy().to_string_lossy().into_owned()
}

/// [`path`] as a `PathBuf`.
pub fn path_buf() -> PathBuf {
    own_copy().to_path_buf()
}

fn own_copy() -> &'static Path {
    static COPY: OnceLock<PathBuf> = OnceLock::new();
    COPY.get_or_init(|| {
        // A test binary runs from target/<profile>/deps.
        let exe = std::env::current_exe().expect("the test binary's path");
        let profile = exe
            .parent()
            .and_then(Path::parent)
            .expect("target/<profile>")
            .to_path_buf();
        let target = profile
            .parent()
            .expect("the target directory")
            .to_path_buf();
        let name = format!("agora-fake-agent{}", std::env::consts::EXE_SUFFIX);
        let lock =
            File::create(profile.join(".agora-fake-agent.lock")).expect("the build lock file");
        lock.lock().expect("take the build lock");
        // Built once per test process, even when present: a binary left from an older checkout may lack newer flags.
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let mut build = Command::new(cargo);
        build
            .args(["build", "-q", "-p", "agora-fake-agent", "--target-dir"])
            .arg(&target);
        if profile.ends_with("release") {
            build.arg("--release");
        }
        assert!(
            build.status().expect("run cargo").success(),
            "building agora-fake-agent failed"
        );
        let copies = profile.join("fake-agent");
        forget_old(&copies);
        let own = copies.join(std::process::id().to_string());
        fs::create_dir_all(&own).expect("this process's fake agent folder");
        let aside = own.join(format!(".{name}.part"));
        copy_aside(&profile.join(&name), &aside);
        fs::rename(&aside, own.join(&name)).expect("put the fake agent's copy in place");
        drop(lock);
        own.join(name)
    })
}

/// Copies the program without this process ever holding the copy open for writing: a child that another test thread starts at that
/// moment would keep the descriptor until its own program runs, and a start of the copy meanwhile fails ("text file busy").
fn copy_aside(from: &Path, to: &Path) {
    if cfg!(unix) {
        let made = Command::new("cp").arg(from).arg(to).status();
        assert!(made.expect("run cp").success(), "copy the fake agent");
    } else {
        fs::copy(from, to).expect("copy the fake agent");
    }
}

/// Copies left by test processes that ended long ago (a copy a running process uses is never older than its test run). Best effort:
/// one still in use where the system refuses to remove it stays.
fn forget_old(copies: &Path) {
    let Ok(entries) = fs::read_dir(copies) else {
        return;
    };
    let old = SystemTime::now() - Duration::from_secs(6 * 60 * 60);
    for entry in entries.flatten() {
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|at| at < old);
        if stale {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}
