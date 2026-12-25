//! t-6454: the cards of a machine's board that the node could not read when it opened the board, kept beside the store instead of
//! setting the whole board aside. The file is owner-only and replaced whole. The node only ever adds to it: it never trims or deletes
//! it, and the owner decides what becomes of what it holds (`agora doctor` says where it is and how many cards it holds).

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The file beside the board's store (`local-task-boards.json`) in the node's data folder.
pub(crate) const FILE: &str = "local-task-boards.rows-aside.json";
const VERSION: u32 = 1;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Kept {
    version: u32,
    rows: Vec<Entry>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    /// When it was set aside (Unix ms).
    at_ms: u64,
    /// The store revision it was read at.
    revision: u64,
    /// Why, as one word ([`super::Aside::reason`]).
    reason: String,
    /// The row as the store held it.
    row: serde_json::Value,
}

/// Adds `rows` (each the stored row and its reason word) to the file in `dir`, read at store revision `revision`. A row the file
/// already holds is not added again, so opening the same store twice (a crash before the store was rewritten without them) keeps one
/// copy. An error when the file cannot be read as this node wrote it, would grow past `max_bytes`, or cannot be written: then nothing
/// may be dropped from the store.
pub(super) fn keep(
    dir: &Path,
    revision: u64,
    at_ms: u64,
    rows: &[(serde_json::Value, &'static str)],
    max_bytes: u64,
) -> io::Result<()> {
    keep_at(&dir.join(FILE), revision, at_ms, rows, max_bytes)
}

/// [`keep`] in the file at `path` (t-15500: the team rows set aside have one of their own, [`super::team_aside::FILE`]).
pub(super) fn keep_at(
    path: &Path,
    revision: u64,
    at_ms: u64,
    rows: &[(serde_json::Value, &'static str)],
    max_bytes: u64,
) -> io::Result<()> {
    let mut kept = read(path, max_bytes)?.unwrap_or(Kept {
        version: VERSION,
        rows: Vec::new(),
    });
    let before = kept.rows.len();
    for (row, reason) in rows {
        if !kept.rows.iter().any(|e| e.row == *row) {
            kept.rows.push(Entry {
                at_ms,
                revision,
                reason: (*reason).to_owned(),
                row: row.clone(),
            });
        }
    }
    if kept.rows.len() == before {
        return Ok(());
    }
    let bytes = serde_json::to_vec(&kept).map_err(io::Error::other)?;
    if u64::try_from(bytes.len()).map_or(true, |n| n > max_bytes) {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            "rows set aside would grow past their limit",
        ));
    }
    agora_platform::write_private_durable(path, &bytes)
}

/// The rows the file at `path` holds: none when there is no file, an error when it cannot be read as this node writes it.
pub(super) fn rows_at(path: &Path, max_bytes: u64) -> io::Result<Vec<serde_json::Value>> {
    Ok(read(path, max_bytes)?.map_or_else(Vec::new, |kept| {
        kept.rows.into_iter().map(|entry| entry.row).collect()
    }))
}

/// The file's limit: one more card past it is not kept, and the board does not open (t-6599).
pub(crate) const LIMIT: u64 = super::MAX_BYTES;

/// How big the file in `dir` is, without reading it: `None` when there is none.
pub(crate) fn size(dir: &Path) -> io::Result<Option<u64>> {
    match dir.join(FILE).symlink_metadata() {
        Ok(meta) => Ok(Some(meta.len())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// How many cards the file in `dir` holds: zero when there is none, an error when it cannot be read as this node writes it.
pub(crate) fn count(dir: &Path) -> io::Result<usize> {
    Ok(read(&dir.join(FILE), super::MAX_BYTES)?.map_or(0, |kept| kept.rows.len()))
}

fn read(path: &Path, max_bytes: u64) -> io::Result<Option<Kept>> {
    match agora_platform::read_small_regular_file_no_follow(path, max_bytes) {
        Ok(bytes) => {
            let kept: Kept = serde_json::from_slice(&bytes).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "unreadable rows set aside")
            })?;
            if kept.version != VERSION {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "rows set aside at another version",
                ));
            }
            Ok(Some(kept))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
