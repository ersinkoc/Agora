//! t-19147: a database put back from a backup, or moved in from a file, does not know the cards made after that file was written, and a
//! board's counter would give their numbers again: "t-12" in a chat, a commit or an agent's notes would then mean another card. So
//! whatever puts such a database in place writes one setting into it first, the number below which no shared board of this hub makes a
//! new card ([`crate::board::Boards`] asks it beside its own counter). It is one for the whole hub, since a project whose first card
//! came after the file has no board in it at all.
//!
//! It jumps ahead of what is known, it does not promise: when the replaced database is gone or cannot be read, numbers given since the
//! file was written can be met again: more than [`JUMP`] of them, or those given after an earlier restore of the same file.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};

use super::{beside, there, StoreError};
use crate::board_cards::{BOARD_PREFIX, HEADER_MARK};

/// Where the floor is kept, as decimal text. Never `board.`, which names a board's own record.
pub(crate) const KEY: &str = "board_number_floor";
/// How far new numbers start beyond the highest one known, and to which round number they are raised.
const JUMP: u64 = 1000;
/// A number from here on is not one a board counted up to: it is left out, so one damaged record never lifts every board to the end.
const BEYOND: u64 = u64::MAX / 2;

/// What a stored floor says; 0, which holds nothing back, when it says none.
pub(crate) fn read(value: Option<&[u8]>) -> u64 {
    value
        .and_then(|v| std::str::from_utf8(v).ok()?.parse().ok())
        .filter(|n| *n < BEYOND)
        .unwrap_or(0)
}

/// What a database knows of the numbers given.
#[derive(Default)]
struct Known {
    /// The highest "next" of its shared boards.
    next: u64,
    /// The floor set in it.
    floor: u64,
}

/// What this database knows; a board's record that cannot be read is passed over.
fn known(conn: &Connection) -> rusqlite::Result<Known> {
    let floor = conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [KEY], |r| {
            r.get::<_, Vec<u8>>(0)
        })
        .optional()?;
    let mut known = Known {
        next: 0,
        floor: read(floor.as_deref()),
    };
    // The header row of a board kept by card, or the whole record of one kept as a whole; no card row is read.
    let end = format!("{}/", &BOARD_PREFIX[..BOARD_PREFIX.len() - 1]);
    let mut stmt = conn.prepare("SELECT value FROM settings WHERE key >= ?1 AND key < ?2")?;
    let mut rows = stmt.query([BOARD_PREFIX, end.as_str()])?;
    while let Some(row) = rows.next()? {
        let Ok(value) = row.get_ref(0)?.as_bytes() else {
            continue;
        };
        let record = value.strip_prefix(HEADER_MARK).unwrap_or(value);
        let next = serde_json::from_slice::<serde_json::Value>(record)
            .ok()
            .and_then(|v| v["next"].as_u64())
            .filter(|n| *n < BEYOND);
        known.next = known.next.max(next.unwrap_or(0));
    }
    Ok(known)
}

/// [`known`] of the database about to be replaced: read only, and its folder is left as it was found. Nothing when it cannot be read: a
/// restore is never refused for what it replaces.
fn known_replaced(path: &Path) -> Known {
    if !there(path).unwrap_or(false) {
        return Known::default();
    }
    let wal = beside(path, "-wal");
    let had_log = there(&wal).unwrap_or(true);
    let found = super::open_reader(path)
        .and_then(|conn| known(&conn).map_err(StoreError::from))
        .unwrap_or_default();
    // A reader may leave an empty log beside a database that had none; it would be kept as if the old hub had left it.
    if !had_log && std::fs::metadata(&wal).is_ok_and(|m| m.len() == 0) {
        let _ = std::fs::remove_file(&wal);
    }
    found
}

/// The next round number at least [`JUMP`] beyond `number`.
fn beyond(number: u64) -> u64 {
    (number + JUMP).div_ceil(JUMP) * JUMP
}

/// Raises the floor in `copy`, a whole database not yet in place, beyond every number it or `replaced`, the one it takes the place of,
/// knows. From the floor in `copy` on cards may have been made that it does not know, so it is passed too. The one in `replaced` only
/// holds: that database knows its own cards, and the same file put in place again after a stop half-way does not climb each time. The
/// caller drops the copy when this fails, so a hub never starts on one without its floor.
pub fn raise(copy: &Path, replaced: &Path) -> Result<(), StoreError> {
    let conn = Connection::open(copy)?;
    conn.pragma_update(None, "journal_mode", "MEMORY")?;
    let here = known(&conn)?;
    let there = known_replaced(replaced);
    let floor = beyond(here.next.max(here.floor).max(there.next)).max(there.floor);
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![KEY, floor.to_string().into_bytes()],
    )?;
    conn.close().map_err(|(_, e)| e.into())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "number_floor_tests.rs"]
mod tests;
