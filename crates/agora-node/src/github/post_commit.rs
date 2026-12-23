//! An operator-installed post-commit hook can wake the node's local Git watcher (ADR-0144).

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const FILE: &str = "git-post-commit-wake";
const CHECK_INTERVAL: Duration = Duration::from_secs(1);

pub(crate) struct Wake {
    path: PathBuf,
    seen: Option<[u8; 16]>,
    next_check: Instant,
}

impl Wake {
    pub(crate) fn enabled(data: &Path) -> Option<Self> {
        enabled(data).then(|| Self::new(data, Instant::now()))
    }

    fn new(data: &Path, now: Instant) -> Self {
        let path = data.join(FILE);
        let seen = read(&path);
        Self {
            path,
            seen,
            next_check: now + CHECK_INTERVAL,
        }
    }

    /// When [`Self::changed`] looks at the file again.
    pub(crate) fn next_look(&self) -> Instant {
        self.next_check
    }

    /// Coalesces rapid hooks and bounds the extra reads and Git watcher rounds.
    pub(crate) fn changed(&mut self, now: Instant) -> bool {
        if now < self.next_check {
            return false;
        }
        self.next_check = now + CHECK_INTERVAL;
        let Some(marker) = read(&self.path) else {
            return false;
        };
        self.seen.replace(marker) != Some(marker)
    }
}

fn read(path: &Path) -> Option<[u8; 16]> {
    agora_platform::read_small_regular_file_no_follow(path, 16)
        .ok()?
        .try_into()
        .ok()
}

fn enabled(data: &Path) -> bool {
    super::Config::read(data).is_some_and(|config| config.local_post_commit)
}

/// The hook supplies only an opaque wake marker. The watcher obtains HEAD and status
/// from its own registered workspaces.
pub(crate) fn signal(data: &Path) -> io::Result<bool> {
    if !enabled(data) {
        return Ok(false);
    }
    let mut marker = [0; 16];
    getrandom::getrandom(&mut marker).map_err(|error| io::Error::other(error.to_string()))?;
    agora_platform::write_private(&data.join(FILE), &marker)?;
    Ok(true)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn post_commit_requires_opt_in_and_coalesces_wakes() {
        let dir = std::env::temp_dir().join(format!("agora-post-commit-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        assert!(!signal(&dir).unwrap());
        assert!(Wake::enabled(&dir).is_none());
        assert!(!dir.join(FILE).exists());

        std::fs::write(dir.join("github.toml"), "local_post_commit = true\n").unwrap();
        assert!(signal(&dir).unwrap());
        let start = Instant::now();
        let mut wake = Wake::new(&dir, start);
        assert!(
            !wake.changed(start + CHECK_INTERVAL),
            "a previous run's marker is not a new wake"
        );
        assert!(signal(&dir).unwrap());
        assert!(signal(&dir).unwrap());
        assert!(!wake.changed(start + CHECK_INTERVAL));
        assert!(wake.changed(start + CHECK_INTERVAL * 2));
        assert!(!wake.changed(start + CHECK_INTERVAL * 3));
        let previous = std::fs::read(dir.join(FILE)).unwrap();
        std::fs::write(dir.join(FILE), "arbitrary contents").unwrap();
        assert!(!wake.changed(start + CHECK_INTERVAL * 4));
        std::fs::write(dir.join(FILE), previous).unwrap();
        assert!(!wake.changed(start + CHECK_INTERVAL * 5));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
