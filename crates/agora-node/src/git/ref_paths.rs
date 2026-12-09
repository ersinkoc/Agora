//! t-5315: the files a node git that moves a ref writes in a checkout's shared Git folder, looked at without following a link.
//!
//! An agent the node confines to its worktree may still write its checkout's `refs` and `logs/refs` (a commit there writes them),
//! and on Linux the whole shared folder, `config` included (`sandbox::narrow_git`). The node's git is not confined, and git follows
//! a link at each of these:
//! - a reflog: git appends its line, with the committer's name, to the file the link names;
//! - a folder on the way to a ref or a log: git creates the ref or the log in the folder the link names;
//! - `config` and `packed-refs`: git writes a lock file beside the link's target and renames it over the target;
//! - a folder on the way to a log it deletes: git deletes a file of that name in the folder the link names.
//!
//! A link at `HEAD`, `index`, `config`, `packed-refs`, `objects` or anywhere in `refs` the pin already refuses before and after every
//! git the node runs (`links_free`). `logs` it does not look at: walking every reflog would cost each of those commands, the status
//! poll included. So before and after each command that moves a ref the node walks the log paths it writes, one name at a time, never
//! through a link: every folder on the way must be a folder, and the last name a plain file with one name, or nothing. A log with more
//! than one name (a hard link) may be joined to a file elsewhere (t-4618 r4). git still opens the paths itself after the look, so an
//! agent that swaps one in that moment wins the race; the command then carries the node's own name ([`super::NODE_IDENT`]), never text
//! of the agent's, and the look after it says so.

use std::ffi::OsStr;
use std::io;
use std::path::Path;

use agora_platform::{not_confined, ConfinedDir, EntryKind};

use super::GitError;

/// Refuses ([`GitError::LinksMoved`]) when any of `paths`, `/`-separated and relative to the shared Git folder `common` (the one the
/// node's git is pinned to), goes through a link (on Windows a junction or any other reparse point) or ends at something that is not a
/// plain file with one name, or when `common` itself is no longer where it was (a folder on its way swapped for a link).
pub(super) fn refuse_linked(common: &Path, paths: &[String]) -> Result<(), GitError> {
    let root = ConfinedDir::open_root(common).map_err(io)?;
    // The kernel's spelling (`\\?\` on Windows) against the pin's plain one.
    if agora_platform::plain_spelling(root.real_path().map_err(io)?) != common {
        return Err(GitError::LinksMoved(common.to_path_buf()));
    }
    refuse_linked_in(&root, paths).map_err(|e| match e {
        Unlinked::Linked => GitError::LinksMoved(common.to_path_buf()),
        Unlinked::Io(e) => io(e),
    })
}

/// Why [`refuse_linked_in`] refused.
#[derive(Debug)]
pub(super) enum Unlinked {
    /// A link (or reparse point) on the way, or something that is not a plain file at the end.
    Linked,
    Io(io::Error),
}

/// [`refuse_linked`] from a folder the caller already holds (the checkpoint fetch holds the shared Git folder open against a swap). A
/// folder that is not there ends that path's walk: there is nothing to follow.
pub(super) fn refuse_linked_in(root: &ConfinedDir, paths: &[String]) -> Result<(), Unlinked> {
    let refused = |e: io::Error| {
        if not_confined(&e) {
            Unlinked::Linked
        } else {
            Unlinked::Io(e)
        }
    };
    'paths: for path in paths {
        let (folders, last) = path.rsplit_once('/').unwrap_or(("", path));
        let mut dir: Option<ConfinedDir> = None;
        for name in folders.split('/').filter(|name| !name.is_empty()) {
            dir = match dir.as_ref().unwrap_or(root).subdir(OsStr::new(name), false) {
                Ok(next) => Some(next),
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue 'paths,
                Err(e) => return Err(refused(e)),
            };
        }
        match dir.as_ref().unwrap_or(root).entry(OsStr::new(last)) {
            Ok(None) => {}
            // One name only: a log hard-linked to a file elsewhere would have git append to that file.
            Ok(Some(entry)) if entry.kind == EntryKind::File && entry.links == 1 => {}
            Ok(Some(_)) => return Err(Unlinked::Linked),
            Err(e) => return Err(refused(e)),
        }
    }
    Ok(())
}

fn io(e: io::Error) -> GitError {
    GitError::Io(e.to_string())
}
