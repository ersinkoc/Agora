//! Points this test process's home folder at a folder of its own under the target folder, once, before any confined agent starts:
//! the node keeps the agents' git settings files under `~/.agora/git-config` (ADR-0078), and a test must never write into the
//! developer's real node folder. Call [`init`] first in every test that starts a confined agent.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// The names of the home folders tests make under the target folder, each followed by the process id.
const HOME_PREFIXES: [&str; 4] = [
    "test-home-",
    "gitcfg-home-",
    "gccleanup-home-",
    "adskills-home-",
];

/// A home folder this old belongs to a run that is over: no test process lives nearly as long.
const LEFT_OVER_AFTER: Duration = Duration::from_secs(3 * 60 * 60);

static REAL_HOME: OnceLock<Option<PathBuf>> = OnceLock::new();

pub fn init() -> &'static PathBuf {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let _ = REAL_HOME.set(
            // Kept by the shared support when it moved the home first (`fake_agent_bin::scratch_home`).
            std::env::var_os("AGORA_TEST_REAL_HOME")
                .or_else(|| std::env::var_os("HOME"))
                .map(PathBuf::from)
                .filter(|h| h.is_absolute()),
        );
        keep_toolchain_homes();
        remove_left_over_homes(Path::new(env!("CARGO_TARGET_TMPDIR")));
        let h = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("test-home-{}", std::process::id()));
        // Already this process's home when the shared support moved it first: a node may be running in it.
        if std::env::var_os("HOME").is_none_or(|now| Path::new(&now) != h) {
            let _ = std::fs::remove_dir_all(&h);
        }
        // With the folder Windows keeps app data in, and without the machine's git settings, as `fake_agent_bin::scratch_home`.
        std::fs::create_dir_all(h.join("AppData").join("Local"))
            .expect("a home folder for the test");
        std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
        std::env::set_var("HOME", &h);
        std::env::set_var("USERPROFILE", &h);
        h
    })
}

/// The home folder this test process started with, before [`init`] moved it (`None` before [`init`] or without one): a short place
/// outside every folder a confined agent may read or write, for what must lie there (`short_socket`).
pub fn real_home() -> Option<&'static Path> {
    REAL_HOME.get().and_then(|h| h.as_deref())
}

/// Keeps cargo and rustup on the developer's folders, as `fake_agent_bin::scratch_home` does. A test program has neither variable unless
/// what started it set them, and the tests build the fake agent after the home has moved: in an empty home rustup would install a whole
/// toolchain (over 1 GB), and cargo would fetch the registry's index, which is red without a network (t-17803).
fn keep_toolchain_homes() {
    let Some(home) = real_home()
        .map(Path::to_path_buf)
        // A Windows shell sets no `HOME`.
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
    else {
        return;
    };
    for (name, folder) in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")] {
        let folder = home.join(folder);
        if std::env::var_os(name).is_none() && folder.is_dir() {
            std::env::set_var(name, folder);
        }
    }
}

/// Removes the home folders earlier runs left: a test process cannot remove its own at its end, as its tests share it.
fn remove_left_over_homes(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let is_home = name.to_str().is_some_and(|n| {
            HOME_PREFIXES.iter().any(|p| {
                n.strip_prefix(p)
                    .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
            })
        });
        let is_old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > LEFT_OVER_AFTER));
        if is_home && is_old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}
