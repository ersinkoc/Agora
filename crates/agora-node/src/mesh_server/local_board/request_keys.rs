//! ADR-0208: a new card on this node's own board is made once, however often its request is sent. Which request made which card is
//! kept for a day, for the project and the idempotency key it came with, as the hash of the two (the node is told no person: only the
//! owner's edits reach a node's own board).
//!
//! Kept in a file beside the board's store, [`FILE`], never in the store: an older release refuses a store with a field it does not
//! know and would set the whole board aside. The two files are not one transaction, so the order makes them one:
//!
//! - The entry is written **before** the card, with the store revision the card's commit will make. If it cannot be written, no card is
//!   made.
//! - At open, before anything is committed, an entry of a revision the store never reached is dropped: its card was never made.
//! - A commit that fails drops its entry at once. Otherwise a later commit would reach that revision with another card.
//! - While the file may still hold an entry that was dropped, the board commits nothing ([`RequestKeys::settle`]).

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The file's name, beside the board's store.
pub(super) const FILE: &str = "local-task-board-requests.json";
/// The longest idempotency key the board keeps.
pub(in crate::mesh_server) const MAX_KEY: usize = 128;
/// How long a request is known.
pub(super) const KEPT_MS: u64 = 24 * 60 * 60 * 1000;
/// The most requests known at once: the oldest go first.
pub(super) const MAX_ENTRIES: usize = 1024;
/// An entry is about 150 bytes; a larger file is not ours.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    request: String,
    task: String,
    /// The store's revision once this card is in it.
    revision: u64,
    at_ms: u64,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    made: Vec<Entry>,
}

pub(super) struct RequestKeys {
    path: PathBuf,
    /// Oldest first.
    made: Vec<Entry>,
    /// The file may hold an entry that is not in `made`.
    unsettled: bool,
}

/// What a request is known by.
pub(in crate::mesh_server) fn request_of(project: &str, key: &str) -> String {
    let mut d = ring::digest::Context::new(&ring::digest::SHA256);
    for part in [project, key] {
        d.update(&(part.len() as u64).to_be_bytes());
        d.update(part.as_bytes());
    }
    crate::device_trust::hex(d.finish().as_ref())
}

impl RequestKeys {
    /// For a board that starts empty: what a file left here says is of another store.
    pub(super) fn none(store: &Path) -> Self {
        let path = store.with_file_name(FILE);
        let unsettled = path.symlink_metadata().is_ok_and(|m| m.is_file());
        Self {
            path,
            made: Vec::new(),
            unsettled,
        }
    }

    /// For the store at `store`, which has reached `revision`. A file that cannot be read says nothing.
    pub(super) fn read(store: &Path, revision: u64) -> Self {
        let mut me = Self::none(store);
        let Ok(bytes) = agora_platform::read_small_regular_file_no_follow(&me.path, MAX_FILE_BYTES)
        else {
            return me;
        };
        let Ok(file) = serde_json::from_slice::<File>(&bytes) else {
            return me;
        };
        let all = file.made.len();
        me.made = file.made;
        me.made.retain(|e| e.revision <= revision);
        me.unsettled = me.made.len() != all;
        me
    }

    /// The card `request` made, if it is still known.
    pub(super) fn known(&self, request: &str, now_ms: u64) -> Option<&str> {
        self.made
            .iter()
            .find(|e| e.request == request && now_ms.saturating_sub(e.at_ms) < KEPT_MS)
            .map(|e| e.task.as_str())
    }

    fn write(&mut self) -> io::Result<()> {
        // Until it is written, nobody knows which of the two the file holds.
        self.unsettled = true;
        let bytes = serde_json::to_vec(&File {
            made: self.made.clone(),
        })
        .map_err(io::Error::other)?;
        agora_platform::write_private_durable(&self.path, &bytes)?;
        self.unsettled = false;
        Ok(())
    }

    /// Before a commit of the store: the file holds nothing that was dropped.
    pub(super) fn settle(&mut self) -> io::Result<()> {
        if self.unsettled {
            if let Err(e) = self.write() {
                // What is there is no file of ours (a folder, or nothing): it holds no entry, and never keeps the board from its work.
                if self.path.symlink_metadata().is_ok_and(|m| m.is_file()) {
                    return Err(e);
                }
                self.unsettled = false;
            }
        }
        Ok(())
    }

    /// `request` is about to make `task`, in the commit that takes the store to `revision`.
    pub(super) fn add(
        &mut self,
        request: &str,
        task: &str,
        revision: u64,
        now_ms: u64,
    ) -> io::Result<()> {
        self.made
            .retain(|e| e.request != request && now_ms.saturating_sub(e.at_ms) < KEPT_MS);
        self.made.push(Entry {
            request: request.to_owned(),
            task: task.to_owned(),
            revision,
            at_ms: now_ms,
        });
        let over = self.made.len().saturating_sub(MAX_ENTRIES);
        self.made.drain(..over);
        let written = self.write();
        if written.is_err() {
            self.made.retain(|e| e.request != request);
        }
        written
    }

    /// The commit of `request`'s card failed and the store is as it was.
    pub(super) fn drop_failed(&mut self, request: &str) {
        self.made.retain(|e| e.request != request);
        if let Err(e) = self.write() {
            // Operational log, not UI text. The next commit tries again first.
            crate::log_line!("local board: {FILE} could not be written: {e}");
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_forgotten_by_age_and_by_count() {
        let dir = std::env::temp_dir().join(format!("request-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = dir.join("store.json");
        let mut keys = RequestKeys::none(&store);
        keys.add("a", "t-1", 1, 5).unwrap();
        assert_eq!(keys.known("a", 5 + KEPT_MS - 1), Some("t-1"));
        assert_eq!(keys.known("a", 5 + KEPT_MS), None);
        // Filled in memory: the write of each is not what is asked here.
        for i in 0..MAX_ENTRIES {
            keys.made.push(Entry {
                request: format!("r{i}"),
                task: format!("t-{i}"),
                revision: 1,
                at_ms: 6,
            });
        }
        keys.add("last", "t-9", 2, 7).unwrap();
        let read = RequestKeys::read(&store, 2);
        assert_eq!(read.made.len(), MAX_ENTRIES);
        assert_eq!(read.known("r0", 7), None);
        assert_eq!(read.known("r1", 7), Some("t-1"));
        assert_eq!(read.known("last", 7), Some("t-9"));
        assert!(std::fs::metadata(dir.join(FILE)).unwrap().len() < MAX_FILE_BYTES);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// While the file still names a card whose commit failed, nothing is committed: the card would get that revision.
    #[cfg(unix)]
    #[test]
    fn nothing_is_committed_until_a_dropped_request_is_out_of_the_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("request-keys-ro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mode = |m| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(m)).unwrap();
        let store = dir.join("store.json");
        let mut keys = RequestKeys::none(&store);
        keys.add("a", "t-1", 1, 5).unwrap();
        mode(0o500);
        // As root nothing is read-only, so there is nothing to see.
        if std::fs::write(dir.join("probe"), b"").is_err() {
            keys.drop_failed("a");
            assert_eq!(keys.known("a", 6), None);
            assert!(keys.settle().is_err());
            mode(0o700);
            keys.settle().unwrap();
            assert_eq!(RequestKeys::read(&store, 1).known("a", 6), None);
        }
        mode(0o700);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
