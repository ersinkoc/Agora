//! t-5140: most of the hub's WAL checkpoint, off the hub's lock. With SQLite's automatic checkpoint at its default 1,000 pages, the
//! commit that took the write-ahead log past them copied the whole log into the database file and synced it inside that commit, under
//! the hub's lock: one event in about 245 held every window and every machine for the whole copy (an append's mean was 98–104 µs against
//! a median of 30 µs, `tests/ingest_measure.rs`).
//!
//! Now a thread with a connection of its own runs `PASSIVE` every [`EVERY`], which never waits for a writer and never blocks one, and
//! copies nearly all of the log. SQLite starts a log over only when a writer begins on a log copied whole, and under a node's steady
//! commits one always lands during the thread's pass (agent-28 on gmktec: 764 MiB in 9 s at 5,200 events/s with the thread alone). So
//! once the log is past [`LOG_FRAMES`], the thread runs one more pass with the hub's connection held: no commit lands during it, it copies
//! only what came in since the first pass, and the hub's next commit starts the log over. The hub's commits also keep SQLite's own
//! checkpoint at [`LOG_FRAMES`], for a thread that is starved or stopped; on its own it can lose the race with the thread's pass (CI's
//! slow runner: 22.7 MB against an 8 MiB bound), which is why the held pass exists.
//!
//! Durability stays what `synchronous=NORMAL` gives, with a shorter window in time. A commit is not synced; the log is synced when it
//! is checkpointed. An event the hub acknowledged survives a crash of the hub, and a power loss can lose what was written since the last
//! checkpoint. Before: until the log passed 1,000 pages (about 245 events of a node, or never while the hub was quiet). Now: at most
//! [`EVERY`]. A clean stop checkpoints once more (`TRUNCATE`) after the last commit.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use rusqlite::Connection;

use crate::store::{SqliteStore, StoreError};

/// How often the thread checkpoints: the longest a written event goes unsynced.
pub const EVERY: Duration = Duration::from_millis(250);

/// Where the hub's own commits checkpoint (`wal_autocheckpoint`, 32 MiB of 4 KiB pages): the commit that takes the log past it
/// copies what the thread has not and lets the log start over, so the log's file stays near this.
pub const LOG_FRAMES: i64 = 8_192;

/// Frames a checkpoint could not copy into the database file (100 MiB of 4 KiB pages): a reader holds an old snapshot, so the log can
/// neither be copied past it nor start again (a standby's snapshot is made through one long read, `replica::make_snapshot`). Logged at
/// most once a minute. A long log that was copied whole is not one.
pub const WAL_STUCK_FRAMES: u64 = 25_600;

/// What the checkpoint thread says of the log, for `/api/metrics`.
#[derive(Debug, Default)]
pub struct WalStats {
    /// The frames the thread's last checkpoint could not copy into the database file (0 on a healthy hub).
    pub uncopied: AtomicU64,
    /// The thread's passes, and those of them run with the hub's connection held ([`held_pass`]).
    pub passes: AtomicU64,
    pub held_passes: AtomicU64,
}

/// The checkpoint's thread; stopping it (dropping this) runs the last checkpoint and waits for it.
pub struct Checkpointer {
    stop: Arc<(Mutex<bool>, Condvar)>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// The database's lock, for as long as the thread has it open, which can be longer than the store; freed after the thread ended.
    _open: Option<Arc<std::fs::File>>,
}

/// One checkpoint's answer: the log's frames and how many of them are in the database file now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pass {
    pub busy: bool,
    pub frames: u64,
    pub checkpointed: u64,
}

impl Pass {
    /// The frames this checkpoint could not copy into the database file.
    pub fn uncopied(&self) -> u64 {
        self.frames.saturating_sub(self.checkpointed)
    }

    /// Whether the log is stuck: [`WAL_STUCK_FRAMES`] or more it could not copy. A long log that was copied whole is not.
    pub fn stuck(&self) -> bool {
        self.uncopied() >= WAL_STUCK_FRAMES
    }
}

fn pass(conn: &Connection, mode: &str) -> Result<Pass, StoreError> {
    let (busy, frames, checkpointed): (i64, i64, i64) =
        conn.query_row(&format!("PRAGMA wal_checkpoint({mode})"), [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
    // -1 when the database is not in WAL mode.
    let count = |v: i64| u64::try_from(v).unwrap_or(0);
    Ok(Pass {
        busy: busy != 0,
        frames: count(frames),
        checkpointed: count(checkpointed),
    })
}

impl SqliteStore {
    /// Starts the hub's checkpoint thread for this store, the file at `path`, and moves the commits' own checkpoint to
    /// [`LOG_FRAMES`]. Only the hub's server does this: a command that opens the file for a moment keeps SQLite's defaults.
    pub fn checkpoint_in_background(&self, path: &Path) -> Result<Checkpointer, StoreError> {
        self.checkpoint_every(path, EVERY, LOG_FRAMES)
    }

    pub(crate) fn checkpoint_every(
        &self,
        path: &Path,
        every: Duration,
        log_frames: i64,
    ) -> Result<Checkpointer, StoreError> {
        let conn = Connection::open(path)?;
        // The durability window rests on this connection syncing the log at each pass.
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let stats = self.wal_stats();
        let hub = self.shared_connection();
        let bound = u64::try_from(log_frames).unwrap_or(u64::MAX);
        let stop = Arc::new((Mutex::new(false), Condvar::new()));
        let thread = {
            let stop = Arc::clone(&stop);
            std::thread::Builder::new()
                .name("agora-checkpoint".into())
                .spawn(move || run(&conn, &hub, bound, &stop, every, &stats))
                .map_err(|e| StoreError(e.to_string()))?
        };
        let checkpointer = Checkpointer {
            stop,
            thread: Some(thread),
            _open: self.shared_lock(),
        };
        // Only now that the thread runs: a store whose thread could not start keeps checkpointing at SQLite's default.
        self.lock()?
            .pragma_update(None, "wal_autocheckpoint", log_frames)?;
        Ok(checkpointer)
    }
}

/// One more pass with the hub's connection held, so no commit lands during it: it copies only what came in since the last pass, the
/// log is then copied whole, and the hub's next commit starts it over (SQLite does that only for a writer that begins on a log copied
/// whole; a commit's own checkpoint can lose the race with this thread's pass). The hold covers this pass and nothing else.
pub(crate) fn held_pass(conn: &Connection, hub: &Mutex<Connection>) -> Result<Pass, StoreError> {
    let _held = hub.lock().unwrap_or_else(|e| e.into_inner());
    pass(conn, "PASSIVE")
}

fn run(
    conn: &Connection,
    hub: &Mutex<Connection>,
    bound: u64,
    stop: &(Mutex<bool>, Condvar),
    every: Duration,
    stats: &WalStats,
) {
    let mut warned: Option<Instant> = None;
    // t-13332: a pass that fails (a full disk) is said once, and once when a pass works again: this runs several times a second.
    let mut failing = false;
    loop {
        let stopping = {
            let (flag, wake) = stop;
            let guard = flag.lock().unwrap_or_else(|e| e.into_inner());
            let (guard, _) = wake
                .wait_timeout_while(guard, every, |stopped| !*stopped)
                .unwrap_or_else(|e| e.into_inner());
            *guard
        };
        // The last one, after the hub's last commit: the log is copied whole and emptied, so the file alone is the hub.
        let mode = if stopping {
            let _ = conn.busy_timeout(Duration::from_secs(2));
            "TRUNCATE"
        } else {
            "PASSIVE"
        };
        let done = pass(conn, mode).and_then(|p| {
            // Only while commits keep the log from being copied whole: a log the pass copied whole starts over at the hub's next
            // commit anyway, and an idle hub's log stays past the bound until then.
            if stopping || bound == 0 || p.frames < bound || p.uncopied() == 0 {
                return Ok(p);
            }
            stats.held_passes.fetch_add(1, Ordering::Relaxed);
            held_pass(conn, hub)
        });
        stats.passes.fetch_add(1, Ordering::Relaxed);
        match done {
            Ok(p) => {
                if std::mem::take(&mut failing) {
                    crate::log_line!("store.checkpoint_works_again");
                }
                stats.uncopied.store(p.uncopied(), Ordering::Relaxed);
                if p.stuck() && warned.is_none_or(|at| at.elapsed() >= Duration::from_secs(60)) {
                    warned = Some(Instant::now());
                    crate::log_line!(
                        "store.wal_stuck[frames={} checkpointed={} busy={}]",
                        p.frames,
                        p.checkpointed,
                        p.busy
                    );
                }
            }
            Err(e) => {
                if !std::mem::replace(&mut failing, true) {
                    crate::log_line!("store.checkpoint_failed[{e}]");
                }
            }
        }
        if stopping {
            return;
        }
    }
}

impl Drop for Checkpointer {
    fn drop(&mut self) {
        let (flag, wake) = &*self.stop;
        *flag.lock().unwrap_or_else(|e| e.into_inner()) = true;
        wake.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
