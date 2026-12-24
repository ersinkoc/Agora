//! Porcelain diff refreshes the index even with GIT_OPTIONAL_LOCKS=0. Killing it on a deadline
//! or an output cap can leave index.lock. Disabling diff.autoRefreshIndex instead makes --raw
//! list files whose timestamps alone changed. Let Git refresh a private copy and reuse that
//! stat cache while the real index is unchanged. Git's native split-index reader still freshens
//! the sharedindex.* timestamp (also on status and ls-files), keeping its backing file alive.

use super::{trusted_alternates, GitCommand, GitError, Pin, MAX_CACHED_INDEX};
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::hash::BuildHasher;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Instant, SystemTime};

// The last entries also survive a clean exit and are swept at the next node start.
const KEEP: usize = 64;
const BYTES: u64 = 128 * 1024 * 1024;

#[derive(Default)]
struct Pool {
    busy: HashSet<PathBuf>,
    idle: VecDeque<Saved>,
}

fn pool() -> &'static Mutex<Pool> {
    static POOL: OnceLock<Mutex<Pool>> = OnceLock::new();
    POOL.get_or_init(Default::default)
}

#[derive(PartialEq, Eq)]
struct Stamp {
    dir: agora_platform::DirectoryIdentity,
    file: agora_platform::OpenFileIdentity,
    size: u64,
    modified: SystemTime,
    // All bytes, including Git's trailing checksum. Some indexes omit that checksum.
    digest: u64,
}

struct Saved {
    admin: PathBuf,
    stamp: Stamp,
    path: PathBuf,
    bytes: u64,
}

impl Drop for Saved {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.path.with_extension("lock"));
        let _ = fs::remove_file(&self.path);
    }
}

/// The first reader borrows the checkout's slot. A concurrent reader uses a disposable copy.
pub(super) struct Look {
    admin: PathBuf,
    copy: Option<Saved>,
    temporary: Option<PathBuf>,
    owner: bool,
    reusable: bool,
}

impl Drop for Look {
    fn drop(&mut self) {
        if self.owner {
            pool()
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .busy
                .remove(&self.admin);
        }
        drop(self.copy.take());
        if let Some(dir) = self.temporary.take() {
            let _ = fs::remove_dir(dir);
        }
    }
}

impl Look {
    fn take(admin: &Path) -> Self {
        let mut state = pool().lock().unwrap_or_else(PoisonError::into_inner);
        let owner = state.busy.insert(admin.to_path_buf());
        let copy = if owner {
            state
                .idle
                .iter()
                .position(|v| v.admin == admin)
                .and_then(|i| state.idle.remove(i))
        } else {
            None
        };
        Self {
            admin: admin.to_path_buf(),
            copy,
            temporary: None,
            owner,
            reusable: owner,
        }
    }

    fn prepare(&mut self, command: &mut GitCommand) -> io::Result<()> {
        let data = match trusted_alternates::data_dir() {
            Some(data) => {
                let folder = data.join("git-looks");
                agora_platform::ensure_private_dir(&folder)?;
                folder
            }
            None => {
                // In-process callers with no node data directory keep nothing after this command.
                if let Some(dir) = self.temporary.clone() {
                    return self.snapshot(command, dir);
                }
                let dir = std::env::temp_dir().join(fresh_name()?);
                agora_platform::create_private_dir_new(&dir)?;
                self.temporary = Some(dir.clone());
                dir
            }
        };
        self.snapshot(command, data)
    }

    fn snapshot(&mut self, command: &mut GitCommand, data: PathBuf) -> io::Result<()> {
        // An index symlink is deliberately refused, just like a non-regular index.
        let mut source = match agora_platform::open_read_no_follow(&self.admin.join("index")) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                // An unborn repository can have no index at all. Give Git a missing name as well.
                self.copy = None;
                command
                    .command
                    .env("GIT_INDEX_FILE", data.join(fresh_name()?));
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        let meta = source.metadata()?;
        if !meta.is_file() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let identity = agora_platform::open_file_identity(&source)?;
        let size = meta.len();
        let modified = meta.modified()?;
        let mut bytes = Vec::new();
        // Keep memory bounded. Larger indexes are streamed once and never cached.
        if size <= MAX_CACHED_INDEX {
            bytes
                .try_reserve_exact(size as usize + 1)
                .map_err(|_| io::ErrorKind::OutOfMemory)?;
            Read::by_ref(&mut source)
                .take(size + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() as u64 != size {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
        // Do not hold up the person's rename over the index while hashing the bytes,
        // writing the copy or running Git. Only a streamed index needs its handle longer.
        let streamed = if size > MAX_CACHED_INDEX {
            Some(source)
        } else {
            drop(source);
            None
        };
        static KEY: OnceLock<std::collections::hash_map::RandomState> = OnceLock::new();
        let stamp = Stamp {
            dir: agora_platform::directory_identity(&self.admin)?,
            file: identity,
            size,
            modified,
            digest: KEY.get_or_init(Default::default).hash_one(&bytes),
        };
        // Git publishes a new index by rename. Do not associate a read from an old handle
        // with a new file under the same name, even when both have the same size and mtime.
        #[cfg(test)]
        BEFORE_CHECK.with(|hook| {
            if let Some(run) = hook.take() {
                run();
            }
        });
        if let Some(saved) = &self.copy {
            if size <= MAX_CACHED_INDEX
                && saved.stamp == stamp
                && saved.path.parent() == Some(data.as_path())
                && fs::symlink_metadata(&saved.path)
                    .is_ok_and(|m| m.is_file() && m.len() == saved.bytes)
            {
                command.command.env("GIT_INDEX_FILE", &saved.path);
                return Ok(());
            }
        }
        let path = data.join(fresh_name()?);
        let file = agora_platform::create_private_new(&path)?;
        let saved = Saved {
            admin: self.admin.clone(),
            stamp,
            path: path.clone(),
            bytes: size,
        };
        let mut file = file;
        if let Some(source) = streamed {
            if io::copy(&mut source.take(size), &mut file)? != size {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        } else {
            file.write_all(&bytes)?;
        }
        // Git compares file mtimes against the index's time to catch writes in the same clock tick.
        file.set_modified(modified)?;
        drop(file);

        self.copy = Some(saved);
        command.command.env("GIT_INDEX_FILE", path);
        Ok(())
    }

    fn check_source(&self, stamp: &Stamp) -> io::Result<()> {
        let source =
            agora_platform::open_read_no_follow(&self.admin.join("index")).map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    io::ErrorKind::Interrupted.into()
                } else {
                    e
                }
            })?;
        let meta = source.metadata()?;
        if !meta.is_file()
            || meta.len() != stamp.size
            || meta.modified()? != stamp.modified
            || agora_platform::open_file_identity(&source)? != stamp.file
        {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(())
    }

    /// Called only on a successful, complete read after checking the pin a second time.
    pub(super) fn keep(mut self) {
        if !self.reusable || self.temporary.is_some() {
            return;
        }
        let Some(mut saved) = self.copy.take() else {
            return;
        };
        let Ok(meta) = fs::symlink_metadata(&saved.path) else {
            return;
        };
        if !meta.is_file() || meta.len() > MAX_CACHED_INDEX || saved.stamp.size > MAX_CACHED_INDEX {
            return;
        }
        saved.bytes = meta.len();
        let mut evicted = Vec::new();
        let mut state = pool().lock().unwrap_or_else(PoisonError::into_inner);
        state.idle.push_back(saved);
        while state.idle.len() > KEEP || state.idle.iter().map(|s| s.bytes).sum::<u64>() > BYTES {
            if let Some(old) = state.idle.pop_front() {
                evicted.push(old);
            }
        }
    }
}

fn fresh_name() -> io::Result<String> {
    let mut nonce = [0; 8];
    getrandom::getrandom(&mut nonce).map_err(|_| io::ErrorKind::Other)?;
    Ok(format!(
        "git-index-{}-{}",
        std::process::id(),
        u64::from_ne_bytes(nonce)
    ))
}

/// The argument pairs our runners allow before a subcommand. A path or branch can itself be named diff.
pub(super) fn is_diff(args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>) -> bool {
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let arg = arg.as_ref();
        if arg == "-c" || arg == "-C" {
            args.next();
        } else {
            return arg == "diff";
        }
    }
    false
}

fn snapshot_error(e: &io::Error) -> GitError {
    match super::not_run(e) {
        limit @ GitError::NoRoom { .. } => limit,
        _ => GitError::IndexCopy,
    }
}

pub(super) fn begin(
    command: &mut GitCommand,
    args: &[&str],
    until: Option<Instant>,
) -> Result<Option<Look>, GitError> {
    if !is_diff(args) {
        return Ok(None);
    }
    let admin = match &command.pinned {
        Pin::Dirs(admin, ..) | Pin::Plain(admin, ..) => admin,
        Pin::Refused => return Err(GitError::NotARepository(command.dir.clone())),
        Pin::Moved => return Err(GitError::LinksMoved(command.dir.clone())),
    };
    // Even when GIT_INDEX_FILE is elsewhere, a new split base would go in the checkout.
    // Git can still read an already split index with this setting.
    command.command.args(["-c", "core.splitIndex=false"]);
    let mut look = Look::take(admin);
    for attempt in 0..3 {
        command.verify()?;
        let retry = || attempt < 2 && until.is_none_or(|end| Instant::now() < end);
        if let Err(e) = look.prepare(command) {
            // An in-place writer can race the size check. Never give Git a partial index.
            if matches!(
                e.kind(),
                io::ErrorKind::UnexpectedEof | io::ErrorKind::Interrupted
            ) && retry()
            {
                continue;
            }
            crate::log_line!("git index snapshot: {e}");
            return Err(snapshot_error(&e));
        }
        let Some(copy) = &look.copy else {
            return Ok(Some(look));
        };
        match look.check_source(&copy.stamp) {
            Ok(()) => return Ok(Some(look)),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                if retry() {
                    continue;
                }
                // As with a Git read concurrent with a commit, the old handle gave us a complete
                // view. Use that view just this once rather than failing under a busy writer.
                look.reusable = false;
                return Ok(Some(look));
            }
            Err(e) => {
                crate::log_line!("git index recheck: {e}");
                return Err(snapshot_error(&e));
            }
        }
    }
    Err(GitError::IndexCopy)
}

#[cfg(test)]
thread_local! {
    pub(super) static BEFORE_CHECK: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const {std::cell::Cell::new(None)};
}

pub(super) fn forget(admin: &Path) {
    let mut state = pool().lock().unwrap_or_else(PoisonError::into_inner);
    let old = state
        .idle
        .iter()
        .position(|s| s.admin == admin)
        .and_then(|i| state.idle.remove(i));
    drop(state);
    drop(old);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_snapshot_keeps_resource_errors() {
        for kind in [io::ErrorKind::OutOfMemory, io::ErrorKind::WouldBlock] {
            let error = snapshot_error(&kind.into());
            assert_eq!(
                error.to_protocol().code,
                agora_protocol::ErrorCode::NodeResourceLimit
            );
        }
        assert_eq!(
            snapshot_error(&io::ErrorKind::PermissionDenied.into()),
            GitError::IndexCopy
        );
    }
}
