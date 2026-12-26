//! ADR-0019 Amendment C, "A release that raises the database's version": an older hub database is brought up to date in a copy beside
//! it, which takes its place only when it is whole. Until then `hub.db` is as the release before left it, so a release that does not
//! come up leaves that one a database it can open. After it, the database of before stands beside the new one as `hub.db.before-raise`,
//! and [`undo`] puts it back as long as no hub has said it is up on the new one ([`stands`]).

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{backup::Backup, Connection, OpenFlags};

use super::{
    beside, free_name, io_error, there, Alone, SqliteStore, StoreError, MOVING, SCHEMA_VERSION,
};

/// The copy the steps are taken in, beside the database.
const RAISING: &str = ".raising";
/// The raise that was done last ([`Raise`]), beside the database.
const NOTE: &str = ".raised";
/// Under which label the database of before is kept (`hub.db.before-raise`).
pub(super) const LABEL: &str = "before-raise";
/// A database set aside by [`undo`], until it is removed.
const UNDONE: &str = ".raise-undone";
/// How long the database of before is kept once a hub is up on the new one. It still holds what was deleted since.
pub const KEPT_FOR_MS: u64 = 7 * 24 * 60 * 60 * 1000;
/// What must stay free beside the copy.
const SPARE_BYTES: u64 = 64 << 20;
/// Pages copied at once.
const PAGES: std::os::raw::c_int = 4096;

/// What `hub.db.raised` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raise {
    /// The database of before, beside the new one.
    pub kept: PathBuf,
    pub from: i64,
    pub to: i64,
    pub at_ms: u64,
    /// The process that raised it.
    pub by: u32,
    /// The version of the program whose hub said it was up on the new database. From then on only the supervisor that still checks that
    /// very release puts the old one back ([`go_back`]).
    pub up: Option<String>,
}

impl Raise {
    fn write(&self, dest: &Path) -> Result<(), StoreError> {
        let suffix = self
            .kept
            .file_name()
            .and_then(|k| k.to_str())
            .and_then(|k| k.strip_prefix(dest.file_name()?.to_str()?))
            .ok_or_else(|| StoreError("a database path that is not valid UTF-8".into()))?;
        let text = format!(
            "kept={suffix}\nfrom={}\nto={}\nat_ms={}\nby={}\nup={}\n",
            self.from,
            self.to,
            self.at_ms,
            self.by,
            self.up.as_deref().unwrap_or_default()
        );
        agora_platform::write_private_durable(&beside(dest, NOTE), text.as_bytes())
            .map_err(io_error)
    }
}

/// The last raise of the database at `dest`, when its note is whole.
pub fn read(dest: &Path) -> Option<Raise> {
    let bytes =
        agora_platform::read_small_regular_file_no_follow(&beside(dest, NOTE), 4096).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let get = |k: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(k)?.strip_prefix('='))
    };
    let suffix = get("kept")?;
    if !suffix.starts_with(".before-raise") || suffix.contains(['/', '\\']) {
        return None;
    }
    Some(Raise {
        kept: beside(dest, suffix),
        from: get("from")?.parse().ok()?,
        to: get("to")?.parse().ok()?,
        at_ms: get("at_ms")?.parse().ok()?,
        by: get("by")?.parse().ok()?,
        up: Some(get("up")?.to_string()).filter(|v| !v.is_empty()),
    })
}

/// Forgets the last raise: another database takes the place of the one it made (a restore, an import), so there is nothing to undo.
pub(super) fn forget(dest: &Path) {
    let _ = std::fs::remove_file(beside(dest, NOTE));
}

/// Brings the older database at `alone.dest` up to date in a copy and puts that in its place. The caller holds the database's lock
/// alone from before the first look until the end, which keeps every program that knows the lock out (0.3.94 and later); one from before
/// it is kept from writing by the open transaction until the copy is whole.
pub(super) fn in_a_copy(alone: &Alone<'_>) -> Result<(), StoreError> {
    let dest = alone.dest;
    let copy = beside(dest, RAISING);
    remove_with_logs(&copy)?;
    // A raise no hub was ever up on, by a program older than this one: the database the last hub ran on is the one to go on from, and the
    // one to keep.
    if read(dest).is_some_and(|r| r.up.is_none()) {
        undo_alone(alone, |r| r.up.is_none())?;
    }
    let made = make(dest, &copy);
    let from = match made {
        Ok(Some(from)) => from,
        other => {
            let _ = remove_with_logs(&copy);
            return other.map(drop);
        }
    };
    // Kept from an earlier raise: one copy is kept, and this one is on its way.
    remove_kept(dest)?;
    let suffix = free_name(dest, &format!(".{LABEL}"))?;
    let raise = Raise {
        kept: beside(dest, &suffix),
        from,
        to: SCHEMA_VERSION,
        at_ms: now_ms(),
        by: std::process::id(),
        up: None,
    };
    // Before the move: a process killed right after it leaves its supervisor what it needs to go back.
    raise.write(dest)?;
    #[cfg(test)]
    super::tests::at_step(dest, "before-move");
    if let Err(e) = alone.put_in_place(&copy, LABEL) {
        forget(dest);
        let _ = remove_with_logs(&copy);
        return Err(e);
    }
    #[cfg(test)]
    super::tests::at_step(dest, "moved");
    crate::log_line!(
        "store: the database was brought from version {from} to {SCHEMA_VERSION}; the one of before is kept as {}",
        raise.kept.display()
    );
    Ok(())
}

/// The whole, checked copy of `dest` at this program's version in the new file `copy`; gives the version it had. `None`: it is up to
/// date after all (a program that does not know the lock was quicker).
fn make(dest: &Path, copy: &Path) -> Result<Option<i64>, StoreError> {
    let writer = Connection::open(dest)?;
    // Nobody writes from here on, whether or not they know the lock; waits for one that does now, as any write does.
    writer.execute_batch("BEGIN IMMEDIATE")?;
    let from: i64 = writer.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if from >= SCHEMA_VERSION {
        return Ok(None);
    }
    let pages: u64 = writer
        .pragma_query_value(None, "page_count", |r| r.get::<_, i64>(0))
        .map(super::to_u64)?;
    let page: u64 = writer
        .pragma_query_value(None, "page_size", |r| r.get::<_, i64>(0))
        .map(super::to_u64)?;
    let size = pages.saturating_mul(page);
    room_for(dest, size)?;

    // Page by page, not `VACUUM INTO`, which numbers the rows of a table without an integer key anew.
    let source = Connection::open_with_flags(dest, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let seen: i64 = source.pragma_query_value(None, "data_version", |r| r.get(0))?;
    drop(agora_platform::create_private_new(copy).map_err(io_error)?);
    let mut conn = Connection::open(copy)?;
    // The copy is no one's until it is whole, and synced once before it is put in place.
    conn.pragma_update(None, "synchronous", "OFF")?;
    Backup::new(&source, &mut conn)?.run_to_completion(PAGES, Duration::ZERO, None)?;
    #[cfg(test)]
    super::tests::at_step(dest, "copied");
    conn.pragma_update(None, "journal_mode", "MEMORY")?;
    drop(SqliteStore::init(conn)?);
    check(copy)?;

    writer.execute_batch("ROLLBACK")?;
    drop(writer);
    // Between the end of that transaction and here only a program that does not know the lock can have written.
    let now: i64 = source.pragma_query_value(None, "data_version", |r| r.get(0))?;
    if now != seen {
        return Err(StoreError(format!(
            "{} was changed while it was brought up to date; try again",
            dest.display()
        )));
    }
    Ok(Some(from))
}

fn version_of(db: &Path) -> Option<i64> {
    Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|c| c.pragma_query_value(None, "user_version", |r| r.get(0)))
        .ok()
}

/// Whether the copy is whole. The look at every page and row, without comparing each index with its table: those pages are the ones the
/// database of before has.
fn check(copy: &Path) -> Result<(), StoreError> {
    let conn = Connection::open_with_flags(copy, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let said: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if said != "ok" || version != SCHEMA_VERSION {
        return Err(StoreError(format!(
            "the database could not be brought up to date: its copy is at version {version} and its check said {said}"
        )));
    }
    Ok(())
}

/// Nothing is begun without room for a second database and what the steps add to it. Where the free space cannot be read, the copy's
/// own writes say whether there is any.
fn room_for(dest: &Path, size: u64) -> Result<(), StoreError> {
    let dir = match dest.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    let needed = size.saturating_add(size / 4).saturating_add(SPARE_BYTES);
    match agora_platform::free_space(dir) {
        Ok(free) if free < needed => Err(StoreError(format!(
            "bringing the database up to date needs {} MB more free space on the disk of {}; nothing was changed",
            (needed - free).div_ceil(1 << 20),
            dest.display()
        ))),
        _ => Ok(()),
    }
}

/// A hub of the program `version` is up on the database at `dest`: the raise it began with, if any, stands.
pub fn stands(dest: &Path, version: &str) -> Result<(), StoreError> {
    match read(dest) {
        Some(mut raise) if raise.up.is_none() => {
            raise.up = Some(version.to_string());
            raise.write(dest)
        }
        _ => Ok(()),
    }
}

/// For a hub that ends before it is up: puts the database of before back when this very process raised it. A raise by a command, with
/// what that command wrote, is left to the supervisor ([`go_back`]): this hub may fail for a reason of its own (its port is taken).
pub fn undo(dest: &Path) -> Result<bool, StoreError> {
    undo_if(dest, |r| r.up.is_none() && r.by == std::process::id())
}

/// Puts the database of before back when `wanted` says so of the last raise: the new one goes, and with it what was written since. Gives
/// whether it did. Refused while anything has the database open.
fn undo_if(dest: &Path, wanted: impl Fn(&Raise) -> bool) -> Result<bool, StoreError> {
    if !read(dest).is_some_and(|r| wanted(&r)) {
        return Ok(false);
    }
    // Ends a move that was stopped midway first: then the old one may be in its place already.
    undo_alone(&Alone::take(dest)?, wanted)
}

fn undo_alone(alone: &Alone<'_>, wanted: impl Fn(&Raise) -> bool) -> Result<bool, StoreError> {
    let dest = alone.dest;
    let Some(raise) = read(dest).filter(wanted) else {
        return Ok(false);
    };
    let _ = remove_with_logs(&beside(dest, RAISING));
    // Another database than the raised one: a restore by a program that knows no note, say. It is not touched.
    let other = version_of(dest).is_some_and(|v| v != raise.to);
    if other || !there(&raise.kept)? {
        forget(dest);
        return Ok(false);
    }
    // Its write-ahead log is brought in, so none is left beside the database that comes back, which would read it as its own.
    if there(dest)? {
        if let Ok(conn) = Connection::open(dest) {
            let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        }
    }
    let undone = beside(dest, UNDONE);
    remove_with_logs(&undone)?;
    // From here a stop is ended by the next open, of the release before too, as a restore's is: the database is not there, the journal
    // says which one goes back.
    let suffix = raise
        .kept
        .file_name()
        .zip(dest.file_name())
        .and_then(|(k, d)| k.to_str()?.strip_prefix(d.to_str()?))
        .ok_or_else(|| StoreError("a database path that is not valid UTF-8".into()))?;
    agora_platform::write_private_durable(&beside(dest, MOVING), suffix.as_bytes())
        .map_err(io_error)?;
    #[cfg(test)]
    super::tests::at_step(dest, "undo-begun");
    if there(dest)? {
        for log in ["-wal", "-shm"] {
            if there(&beside(dest, log))? {
                std::fs::rename(beside(dest, log), beside(&undone, log)).map_err(io_error)?;
            }
        }
        std::fs::rename(dest, &undone).map_err(io_error)?;
    }
    #[cfg(test)]
    super::tests::at_step(dest, "undo-aside");
    alone.settle()?;
    forget(dest);
    let _ = remove_with_logs(&undone);
    crate::log_line!(
        "store: the database of version {} is back in its place; what was written to it at version {} is gone",
        raise.from,
        raise.to
    );
    Ok(true)
}

/// What a supervisor found of a raise when it wants to put the program of before back ([`go_back`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Back {
    /// The program of before finds its own database.
    Ready,
    /// The same, and bringing it up to date had not been finished.
    Unfinished,
    /// The database stays as the new release made it, and the program of before cannot open it: it must not come back.
    Stays,
}

/// For the supervisor that still checks `release`, whose hubs have ended, before the program of before is put back. A raise that nobody
/// was up on goes back, and one that a hub of `release` itself said it was up on: the check of that release is still open, so its
/// supervisor never read it. Not when a hub of it had come so far as to say so to its supervisor too (`ran`): then it may have served,
/// and nothing is taken back. A raise an earlier release was up on is none of this one's, and the program of before knows its form.
pub fn go_back(dest: &Path, release: &str, ran: bool) -> Result<Back, StoreError> {
    let copying = there(&beside(dest, RAISING))?;
    let unfinished = copying && !there(&beside(dest, NOTE))?;
    if copying {
        let _alone = Alone::take(dest)?;
        remove_with_logs(&beside(dest, RAISING))?;
    }
    let its = |r: &Raise| r.up.is_none() || r.up.as_deref() == Some(release);
    if let Some(raise) = read(dest).filter(its) {
        let raised = version_of(dest) == Some(raise.to);
        if raised && ((ran && raise.up.is_some()) || !there(&raise.kept)?) {
            return Ok(Back::Stays);
        }
        undo_if(dest, its)?;
    }
    Ok(if unfinished {
        Back::Unfinished
    } else {
        Back::Ready
    })
}

/// What a hub needs to leave its database although parts of it still run: its connection and its lock.
pub struct Leave {
    conn: std::sync::Arc<std::sync::Mutex<Connection>>,
    lock: Option<std::sync::Arc<std::fs::File>>,
}

impl Leave {
    pub fn of(store: &SqliteStore) -> Self {
        Self {
            conn: store.shared_connection(),
            lock: store.shared_lock(),
        }
    }

    /// Closes the database for this whole process, which is about to end: a task that has not ended yet finds an empty one.
    pub fn now(self) -> Result<(), StoreError> {
        let empty = Connection::open_in_memory()?;
        let left = std::mem::replace(
            &mut *self.conn.lock().unwrap_or_else(|e| e.into_inner()),
            empty,
        );
        drop(left);
        match self.lock {
            Some(lock) => lock.unlock().map_err(io_error),
            None => Ok(()),
        }
    }
}

/// Removes the database of before once it was kept long enough beside one a hub is up on. Gives whether it did.
pub fn sweep(dest: &Path, now_ms: u64) -> Result<bool, StoreError> {
    let Some(mut raise) = read(dest).filter(|r| r.up.is_some()) else {
        return Ok(false);
    };
    // The clock was set back: the time counts from now.
    if now_ms < raise.at_ms {
        raise.at_ms = now_ms;
        raise.write(dest)?;
        return Ok(false);
    }
    if now_ms - raise.at_ms < KEPT_FOR_MS {
        return Ok(false);
    }
    let was = there(&raise.kept)?;
    remove_with_logs(&raise.kept)?;
    forget(dest);
    Ok(was)
}

/// For `agora status`: the database kept from before the last raise a hub is up on, and the days it stays (rounded up).
pub fn kept(dest: &Path, now_ms: u64) -> Option<(PathBuf, u64)> {
    let raise = read(dest).filter(|r| r.up.is_some() && r.kept.exists())?;
    let left = KEPT_FOR_MS.saturating_sub(now_ms.saturating_sub(raise.at_ms));
    Some((raise.kept, left.div_ceil(24 * 60 * 60 * 1000)))
}

/// Every database kept by a raise, the note's or one whose note is gone.
fn remove_kept(dest: &Path) -> Result<(), StoreError> {
    let first = format!(".{LABEL}");
    let mut n = 1;
    let mut suffix = first.clone();
    while there(&beside(dest, &suffix))? || there(&beside(dest, &format!("{suffix}-wal")))? {
        remove_with_logs(&beside(dest, &suffix))?;
        n += 1;
        suffix = format!("{first}-{n}");
    }
    Ok(())
}

/// Removes a database file and what SQLite keeps beside it.
fn remove_with_logs(file: &Path) -> Result<(), StoreError> {
    for end in ["", "-wal", "-shm", "-journal"] {
        match std::fs::remove_file(beside(file, end)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io_error(e)),
            _ => {}
        }
    }
    Ok(())
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests;
