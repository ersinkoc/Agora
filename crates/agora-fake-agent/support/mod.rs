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

/// The home folder the person's own session has, for a test that needs a short folder outside every agent's reach (`short_socket`).
pub const REAL_HOME_ENV: &str = "AGORA_TEST_REAL_HOME";

/// Points this test process at a home folder of its own, once, before its first node starts: the node looks for session files, usage
/// files and an agent program's folders under the home, and git reads its global settings there. A home that is already a test's own
/// (in the target or the temporary folder) stays. `HOME` and `USERPROFILE` move; the variables that name a folder of the person's past
/// them go, so a test that moves `HOME` itself later moves these too. Cargo and rustup keep the person's folders.
pub fn scratch_home() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let exe = std::env::current_exe().expect("the test binary's path");
        // target/<profile>/deps/<test>, or target/<profile>/<bench>.
        let mut profile = exe.parent().expect("the test binary's folder");
        if profile.ends_with("deps") {
            profile = profile.parent().expect("target/<profile>");
        }
        let target = profile.parent().expect("the target directory");
        for gone in [
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_CACHE_HOME",
            "XDG_STATE_HOME",
            "GIT_CONFIG_GLOBAL",
            "CODEX_HOME",
            "CLAUDE_CONFIG_DIR",
        ] {
            if std::env::var_os(gone).is_some_and(|dir| !is_test_folder(Path::new(&dir), target)) {
                std::env::remove_var(gone);
            }
        }
        let Some(home) = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .filter(|home| home.is_absolute() && !is_test_folder(home, target))
        else {
            return;
        };
        for (name, folder) in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")] {
            let folder = home.join(folder);
            if std::env::var_os(name).is_none() && folder.is_dir() {
                std::env::set_var(name, folder);
            }
        }
        std::env::set_var(REAL_HOME_ENV, &home);
        // The name `private_home` gives its own, which also takes away the ones older runs left.
        let homes = target.join("tmp");
        forget_old_homes(&homes);
        let own = homes.join(format!("test-home-{}", std::process::id()));
        let _ = fs::remove_dir_all(&own);
        // Windows finds a person's app data below the home and reads it as nowhere when it is not there: PowerShell then writes its
        // cache into the test's working folder.
        fs::create_dir_all(own.join("AppData").join("Local")).expect("a home folder for the test");
        // The machine's own git settings are none of a test's business either.
        std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
        std::env::set_var("HOME", &own);
        std::env::set_var("USERPROFILE", &own);
    });
}

fn is_test_folder(dir: &Path, target: &Path) -> bool {
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let dir = real(dir);
    dir.starts_with(real(target)) || dir.starts_with(real(&std::env::temp_dir()))
}

/// A test process cannot remove its home at its end, as its tests share it.
fn forget_old_homes(homes: &Path) {
    for entry in fs::read_dir(homes).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let ours = name
            .to_str()
            .and_then(|n| n.strip_prefix("test-home-"))
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()));
        let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| {
            t.elapsed()
                .is_ok_and(|age| age > Duration::from_secs(3 * 60 * 60))
        });
        if ours && old {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// A fake-agent rig has no reason to probe a coding tool installed by the person.
/// The folder's entry replaces the built-in host kind but keeps its kind count.
/// A rig with its own WrongStack fixture keeps that fixture instead.
pub fn hide_installed_host(test_root: &Path, manifests: &Path) {
    scratch_home();
    let root = fs::canonicalize(test_root).expect("test root");
    let temp = fs::canonicalize(std::env::temp_dir()).expect("system temp folder");
    let target_temp =
        option_env!("CARGO_TARGET_TMPDIR").and_then(|path| fs::canonicalize(path).ok());
    // The control-token test deliberately places a short node home directly under /tmp to prove that the node refuses a
    // confined agent there. Its ct-* folder is still a test-owned root, even when this test run uses a private TMPDIR.
    // Two macOS tests put theirs there because a node's socket needs a short path.
    let short_temp = fs::canonicalize("/tmp").ok().is_some_and(|system_tmp| {
        root.parent() == Some(system_tmp.as_path())
            && root.file_name().is_some_and(|name| {
                let name = name.to_string_lossy();
                ["ct-", "agora-gsi-", "agsvc-"]
                    .iter()
                    .any(|own| name.starts_with(own))
            })
    });
    let update_temp = std::env::current_exe()
        .expect("test program")
        .parent()
        .expect("test program folder")
        .join("update-test-work");
    let in_update_temp = fs::canonicalize(update_temp)
        .is_ok_and(|folder| root != folder && root.starts_with(&folder));
    assert!(
        (root != temp && root.starts_with(&temp))
            || target_temp
                .as_ref()
                .is_some_and(|dir| { root.as_path() != dir.as_path() && root.starts_with(dir) })
            || short_temp
            || in_update_temp,
        "test root must be inside a temporary folder: {root:?}"
    );
    assert!(
        manifests != test_root && manifests.starts_with(test_root),
        "test manifests must be beneath the test root: {manifests:?}"
    );
    fs::create_dir_all(manifests).expect("test manifests folder");
    let folder = fs::canonicalize(manifests).expect("test manifests folder");
    assert!(
        folder.starts_with(&root),
        "test manifests must be inside the test root: {folder:?}"
    );
    let file = manifests.join("wrongstack.toml");
    if file.exists() {
        return;
    }
    let shipped = include_str!("../../../manifests/agents/wrongstack.toml");
    let header: Vec<&str> = shipped
        .lines()
        .filter(|line| line.starts_with("version = ") || line.starts_with("min_engine = "))
        .collect();
    assert_eq!(header.len(), 2, "the built-in host kind's header");
    fs::write(
        file,
        format!(
            "kind = \"wrongstack\"\ndisplay_name = \"WrongStack\"\n{}\n{}\n[process]\nlaunch = [\"agora-test-no-real-agent-program\"]\n",
            header[0], header[1]
        ),
    )
    .expect("test host kind override");
}

/// Use at a fake node's `manifests_dir` field so a new rig cannot probe the person's installed host.
pub fn guarded_manifests(manifests: PathBuf) -> PathBuf {
    let root = manifests
        .parent()
        .expect("test manifests parent")
        .to_path_buf();
    hide_installed_host(&root, &manifests);
    manifests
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
