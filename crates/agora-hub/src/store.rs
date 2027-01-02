//! Hub storage (ADR-0014): an append-only event log with exactly-once application per `(producer, seq)`,
//! plus key-value settings. Embedded SQLite in WAL mode. The trait avoids SQLite-only concepts so a
//! Postgres backend can implement it later (Phase 7).
//!
//! Protocol rule (docs/specs/protocol.md §3): a producer numbers its events 1, 2, 3, …; the hub applies each
//! at most once and acknowledges the highest contiguous number.

use std::fmt;
use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};

pub mod number_floor;
pub mod raise;

/// Outcome of [`EventStore::append`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Append {
    /// Stored; `pos` is its position in the global log (1, 2, 3, …).
    Applied { pos: u64 },
    /// Already applied earlier. The producer may drop it.
    Duplicate,
    /// Not the next event from this producer; `expected` is the one the hub is waiting for.
    Gap { expected: u64 },
    /// Stored as the producer's new base after it said it cannot replay (ADR-0054): `from_seq..=to_seq` were skipped and are
    /// recorded as lost. Only [`EventStore::append_resync`] gives this.
    Resynced {
        pos: u64,
        from_seq: u64,
        to_seq: u64,
    },
    /// t-6238 (the event resend audit's S5): the hub holds another event at the producer's `seq`, so this one is not stored. Only
    /// [`EventStore::append_resent`] gives this, so a node's link can tell the node why it ends; [`EventStore::append`] and
    /// [`EventStore::append_resync`] give the [`StoreError`] they always gave.
    Divergent { seq: u64 },
}

/// One event as stored: opaque payload (an encoded protocol `Event`) plus its coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredEvent {
    pub pos: u64,
    pub producer: String,
    pub seq: u64,
    pub at_ms: u64,
    pub payload: Vec<u8>,
}

#[derive(Debug)]
pub struct StoreError(pub(crate) String);

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "store: {}", self.0)
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self(e.to_string())
    }
}

/// ADR-0189: the key under which `prefix` + `project` is stored: `project`'s own, or, when nothing is there, the first of its former ids
/// ([`agora_core::former_ids`], a repository that moved) that holds a value. Fold on read: a value stored before the move is found
/// under the new id and nothing is rewritten, so a downgrade still finds it; a write goes under `project`'s own key.
pub(crate) fn project_setting_key<S: EventStore + ?Sized>(
    store: &S,
    prefix: &str,
    project: &str,
) -> Result<String, StoreError> {
    let own = format!("{prefix}{project}");
    if store.setting(&own)?.is_some() {
        return Ok(own);
    }
    for former in agora_core::former_ids(project) {
        let key = format!("{prefix}{former}");
        if store.setting(&key)?.is_some() {
            return Ok(key);
        }
    }
    Ok(own)
}

/// ADR-0189: the value of `prefix` + `project`, read as [`project_setting_key`] finds it.
pub(crate) fn project_setting<S: EventStore + ?Sized>(
    store: &S,
    prefix: &str,
    project: &str,
) -> Result<Option<Vec<u8>>, StoreError> {
    let key = project_setting_key(store, prefix, project)?;
    store.setting(&key)
}

pub trait EventStore {
    /// Applies the producer's next event, or reports why it was not applied.
    fn append(
        &self,
        producer: &str,
        seq: u64,
        at_ms: u64,
        payload: &[u8],
    ) -> Result<Append, StoreError>;
    /// Like [`append`](Self::append), for the producer's first event after it said it cannot replay (`SnapshotRequired`, ADR-0054):
    /// an event above the next number is stored too, and in the same transaction the producer's numbering moves to it and the
    /// skipped numbers are recorded as lost, at `resync_at_ms`. Never backwards: at or below what is held is a `Duplicate`.
    fn append_resync(
        &self,
        producer: &str,
        seq: u64,
        at_ms: u64,
        payload: &[u8],
        resync_at_ms: u64,
    ) -> Result<Append, StoreError>;
    /// [`append`](Self::append), or [`append_resync`](Self::append_resync) with `resync_at_ms`, for a node's event the hub may have
    /// stored rewritten (F2418): when the producer's number is already held, the held row is the same event if its bytes are `payload`'s
    /// or `held_is_same` says so (asked only then), and anything else is a divergence.
    fn append_resent(
        &self,
        producer: &str,
        seq: u64,
        at_ms: u64,
        payload: &[u8],
        resync_at_ms: Option<u64>,
        held_is_same: &dyn Fn(&[u8]) -> bool,
    ) -> Result<Append, StoreError>;
    /// Highest contiguous `seq` applied for the producer (0 when none): the acknowledgement to send back.
    fn acked(&self, producer: &str) -> Result<u64, StoreError>;
    /// Events with a global position greater than `after`, oldest first, at most `limit`.
    fn events_after(&self, after: u64, limit: usize) -> Result<Vec<StoredEvent>, StoreError>;
    /// The same page for a replay, which needs only each event's position and payload: into `page`, whose room is used again for every
    /// page. The store is free again when this returns, so a hub at work waits for the read alone, not for what the replay does with it.
    fn replay_page(
        &self,
        after: u64,
        limit: usize,
        page: &mut ReplayPage,
    ) -> Result<(), StoreError> {
        page.clear();
        for e in self.events_after(after, limit)? {
            page.push(e.pos, &e.payload);
        }
        Ok(())
    }
    fn setting(&self, key: &str) -> Result<Option<Vec<u8>>, StoreError>;
    fn set_setting(&self, key: &str, value: &[u8]) -> Result<(), StoreError>;
}

/// One page of the log for a replay ([`EventStore::replay_page`]): the payloads one after another in one buffer, so an event costs no
/// allocation of its own.
#[derive(Debug, Default)]
pub struct ReplayPage {
    bytes: Vec<u8>,
    /// Each event's position and where its payload ends in `bytes`.
    ends: Vec<(u64, usize)>,
}

impl ReplayPage {
    fn clear(&mut self) {
        self.bytes.clear();
        self.ends.clear();
    }

    fn push(&mut self, pos: u64, payload: &[u8]) {
        self.bytes.extend_from_slice(payload);
        self.ends.push((pos, self.bytes.len()));
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    /// Each event's position and payload, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = (u64, &[u8])> {
        let mut from = 0;
        self.ends
            .iter()
            .map(move |&(pos, to)| (pos, &self.bytes[std::mem::replace(&mut from, to)..to]))
    }
}

/// Why a standby's copy did not take events ([`SqliteStore::append_replica`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplicaRefusal {
    /// Not the position after the copy's last.
    NotNext { expected: u64, got: u64 },
    /// That producer's number is already in the copy at another position.
    Duplicate {
        producer: String,
        seq: u64,
        held_at: u64,
    },
}

/// The schema version this build writes (`PRAGMA user_version`). ADR-0086 step 4: a standby's copy must be in the same one, and both sides
/// must agree on [`REPLICA_SCHEMA`].
///
/// A migration that adds a column to `audit` changes [`crate::audit_chain::COVERED`] (and the link format's version) in the same change:
/// `agora hub audit verify` takes a column outside it as a reshaped trail (F2413), and a test fails until both agree. A migration that
/// adds or changes an audit trigger adds its text to [`HUB_TRIGGERS`], newest last ([`SqliteStore::restore_audit_guards`] puts the
/// newest back, F2414). [`check_import`] requires the newest text of each guard in any file of version 26 or newer, so such a change must
/// also keep the previous text accepted for files of the previous version (or compare per version): otherwise a genuine backup taken just
/// before the migration could no longer be imported (agent-182's verification of F2414).
pub const SCHEMA_VERSION: i64 = 29;

/// What a hub and its standby compare (`schema_version` of the replica messages) before a table is copied: which tables and columns the
/// feed carries. Raised with every change of [`EXPORTED_TABLES`] or of their columns, also one that leaves [`SCHEMA_VERSION`] as it is
/// (`session_devices`, ADR-0203): a program that does not know the table says "another version" instead of failing on its name.
pub const REPLICA_SCHEMA: u32 = 30;

/// A transaction that reads and then writes, begun with the write lock (`BEGIN IMMEDIATE`). Other processes write to the hub's
/// database too (the front door and the terminal client make sign-in codes, `agora hub enroll` makes codes): a deferred transaction
/// that has read cannot wait for the write lock, so SQLite answers "database is locked" at once instead of waiting the busy timeout,
/// and the hub dropped a node's connection over it (#935). Taken first, the lock is waited for like any single write.
pub(crate) fn write_tx(conn: &mut Connection) -> rusqlite::Result<Transaction<'_>> {
    conn.transaction_with_behavior(TransactionBehavior::Immediate)
}

/// A board's record for its rows: all of it, or what changed since the rows were written at `last`.
#[derive(Clone, Copy)]
pub(crate) enum BoardWrite<'a> {
    Whole(&'a [u8]),
    Changes {
        last: crate::board_cards::Stamp,
        head: &'a [u8],
        cards: &'a [(String, Option<Vec<u8>>)],
    },
}

/// What a stored batch answers: its events' positions, and the stamp of its board's rows when it held one.
pub(crate) type Stored = (Vec<u64>, Option<crate::board_cards::Stamp>);

/// How long a write of the hub waits for another process that writes.
const BUSY_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// The hub's connection with no busy timeout; [`BUSY_WAIT`] is put back when this goes, by a return, an error or a panic.
pub(crate) struct AtOnce<'a>(std::sync::MutexGuard<'a, Connection>);

impl std::ops::Deref for AtOnce<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        &self.0
    }
}

impl std::ops::DerefMut for AtOnce<'_> {
    fn deref_mut(&mut self) -> &mut Connection {
        &mut self.0
    }
}

impl Drop for AtOnce<'_> {
    fn drop(&mut self) {
        let _ = self.0.busy_timeout(BUSY_WAIT);
    }
}

pub struct SqliteStore {
    #[cfg(test)]
    audit_insert_fail_once: std::sync::atomic::AtomicBool,
    /// F518959: whether this hub's clock may end sign-ins and forget removals for good ([`Self::clock_confirmed`]).
    clock: Mutex<agora_core::steady_clock::SteadyClock>,
    #[cfg(test)]
    clock_confirmed: std::sync::atomic::AtomicBool,
    /// Fair turn for window session checks that found the connection busy.
    access_turn: tokio::sync::Semaphore,
    /// Shared with the hub's checkpoint thread (`crate::checkpoint`), which holds it for the pass that lets the log start over.
    conn: std::sync::Arc<Mutex<Connection>>,
    /// K18: which signed decisions the hub routed and how their commands ended, so a decision the machine reports without one gets
    /// its marked audit row. In memory only (`crate::late_decisions`).
    late_decisions: Mutex<crate::late_decisions::Tracker<crate::audit::ReportedDecision>>,
    /// t-19419: which write of each board's rows was the last of this process.
    board_writes: crate::board_cards::Writes,
    /// t-5140: what the hub's checkpoint thread says of the write-ahead log (`crate::checkpoint`); zeros without one.
    wal: std::sync::Arc<crate::checkpoint::WalStats>,
    /// The database's lock, held shared until the connection above is closed (fields drop in order), and by the checkpoint thread until
    /// its own is ([`Self::shared_lock`]): nothing moves an open database.
    _open: Option<std::sync::Arc<std::fs::File>>,
}

impl SqliteStore {
    /// F518959: looks at the clock (`now_ms`, the wall clock now) and says whether what is over by it may go for good: only once it ran
    /// evenly for a while ([`agora_core::steady_clock`]). Every use of a sign-in looks, so a hub in use knows soon after its start.
    pub(crate) fn clock_confirmed(&self, now_ms: u64) -> bool {
        #[cfg(test)]
        if self
            .clock_confirmed
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            return true;
        }
        self.clock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .look_at(now_ms, std::time::Instant::now())
    }

    /// A test's clock that is confirmed, or not, whatever times it passes.
    #[cfg(test)]
    pub(crate) fn confirm_clock(&self, confirmed: bool) {
        self.clock_confirmed
            .store(confirmed, std::sync::atomic::Ordering::SeqCst);
    }

    /// The database's lock, for the checkpoint thread, which can have the database open longer than this store.
    pub(crate) fn shared_lock(&self) -> Option<std::sync::Arc<std::fs::File>> {
        self._open.clone()
    }

    /// t-5140: the hub's connection, for the checkpoint thread's pass that no commit may interleave with.
    pub(crate) fn shared_connection(&self) -> std::sync::Arc<Mutex<Connection>> {
        std::sync::Arc::clone(&self.conn)
    }

    /// t-5140: what the hub's checkpoint thread says of the write-ahead log, for `/api/metrics`.
    pub fn wal_stats(&self) -> std::sync::Arc<crate::checkpoint::WalStats> {
        std::sync::Arc::clone(&self.wal)
    }

    pub(crate) fn board_writes(&self) -> &crate::board_cards::Writes {
        &self.board_writes
    }

    /// K18: the routed signed decisions (a poisoned lock still holds a consistent tracker: each change is one map operation).
    pub(crate) fn late_decisions(
        &self,
    ) -> std::sync::MutexGuard<'_, crate::late_decisions::Tracker<crate::audit::ReportedDecision>>
    {
        self.late_decisions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    pub fn open(path: &Path) -> Result<Self, StoreError> {
        make_alone(path)?;
        let open = open_shared(path)?;
        let conn = Connection::open(path)?;
        // WAL: readers do not block the single writer, and a crash never leaves a half-written page.
        to_wal(&conn)?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let mut store = Self::init(conn)?;
        store._open = open.map(std::sync::Arc::new);
        Ok(store)
    }

    /// The database at `path`, not brought up to date while a hub of an older version runs on it: that hub's form is left as it is, and
    /// nobody raises it as long as this is open. For what a person or a program needs beside such a hub (a sign-in code, a backup, whether
    /// a password is set), and only where the tables have the same form in every version since 5; a step that changes one of them has to
    /// look at the callers. In every other case this is [`Self::open`].
    pub fn open_as_it_is(path: &Path) -> Result<Self, StoreError> {
        if path.file_name() == Some(std::ffi::OsStr::new(HUB_DB))
            && behind(path) == Behind::Older
            && matches!(lock_now(path, true), Ok(None))
        {
            if let Some(lock) = lock_of(path, false).map_err(io_error)? {
                // Whoever had it alone may just have brought it up to date.
                if behind(path) == Behind::Older {
                    let conn = Connection::open_with_flags(
                        path,
                        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
                    )?;
                    let mut store = Self::holding(conn);
                    store._open = Some(std::sync::Arc::new(lock));
                    return Ok(store);
                }
            }
        }
        Self::open(path)
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::init(Connection::open_in_memory()?)
    }

    /// The total size of the stored payloads after `after`, without reading them: SQLite answers `length()` of a blob from the
    /// record header (a replay decides from this whether to read the events at all, before any is copied into memory).
    pub fn payload_bytes_after(&self, after: u64) -> Result<u64, StoreError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT COALESCE(SUM(length(payload)), 0) FROM events WHERE pos > ?1",
        )?;
        let total: i64 = stmt.query_row(params![to_i64(after)?], |r| r.get(0))?;
        Ok(to_u64(total))
    }

    fn init(mut conn: Connection) -> Result<Self, StoreError> {
        conn.busy_timeout(BUSY_WAIT)?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(StoreError(format!(
                "database schema {version} is newer than this hub understands ({SCHEMA_VERSION})"
            )));
        }
        if version < 1 {
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE events (
                     pos      INTEGER PRIMARY KEY AUTOINCREMENT,
                     producer TEXT    NOT NULL,
                     seq      INTEGER NOT NULL,
                     at_ms    INTEGER NOT NULL,
                     payload  BLOB    NOT NULL,
                     UNIQUE (producer, seq)
                 );
                 CREATE TABLE producers (
                     producer TEXT PRIMARY KEY,
                     last_seq INTEGER NOT NULL
                 );
                 CREATE TABLE settings (
                     key   TEXT PRIMARY KEY,
                     value BLOB NOT NULL
                 );
                 PRAGMA user_version = 1;
                 COMMIT;",
            )?;
        }
        if version < 2 {
            // Device enrollment (ADR-0015): one-time codes (hashed) and the devices they enrolled.
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE enrollment_codes (
                     code_hash  BLOB PRIMARY KEY,
                     expires_ms INTEGER NOT NULL
                 );
                 CREATE TABLE devices (
                     serial     TEXT PRIMARY KEY,
                     node_id    TEXT NOT NULL,
                     enrolled_ms INTEGER NOT NULL,
                     revoked_ms INTEGER
                 );
                 PRAGMA user_version = 2;
                 COMMIT;",
            )?;
        }
        if version < 3 {
            // Client sign-in: one-time codes and the sessions they were exchanged for (both hashed).
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE signin_codes (
                     code_hash  BLOB PRIMARY KEY,
                     expires_ms INTEGER NOT NULL
                 );
                 CREATE TABLE sessions (
                     token_hash BLOB PRIMARY KEY,
                     created_ms INTEGER NOT NULL,
                     expires_ms INTEGER NOT NULL
                 );
                 PRAGMA user_version = 3;
                 COMMIT;",
            )?;
        }
        if version < 4 {
            // Passkeys (WebAuthn, ADR-0015): the public half only; the private key never leaves the user's authenticator.
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE passkeys (
                     id         TEXT PRIMARY KEY,
                     public_key BLOB NOT NULL,
                     sign_count INTEGER NOT NULL,
                     created_ms INTEGER NOT NULL
                 );
                 PRAGMA user_version = 4;
                 COMMIT;",
            )?;
        }
        if version < 5 {
            // Team mode (ADR-0049): people with a role. A session or sign-in code with no user belongs to the owner, as before.
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE users (
                     id         TEXT PRIMARY KEY,
                     name       TEXT NOT NULL,
                     role       TEXT NOT NULL,
                     created_ms INTEGER NOT NULL
                 );
                 ALTER TABLE signin_codes ADD COLUMN user_id TEXT;
                 ALTER TABLE sessions ADD COLUMN user_id TEXT;
                 PRAGMA user_version = 5;
                 COMMIT;",
            )?;
        }
        if version < 6 {
            // The audit trail (ADR-0049): who did what, where, and how it ended. Rows are never deleted and only the outcome of a row
            // still marked `sent` may change, once; the triggers hold that even for a bug elsewhere in the hub.
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE audit (
                     id      INTEGER PRIMARY KEY AUTOINCREMENT,
                     at_ms   INTEGER NOT NULL,
                     who     TEXT NOT NULL,
                     action  TEXT NOT NULL,
                     node    TEXT NOT NULL,
                     outcome TEXT NOT NULL
                 );
                 CREATE TRIGGER audit_no_delete BEFORE DELETE ON audit
                 BEGIN SELECT RAISE(ABORT, 'the audit trail is append-only'); END;
                 CREATE TRIGGER audit_only_the_outcome BEFORE UPDATE ON audit
                 WHEN OLD.outcome != 'sent' OR NEW.id != OLD.id OR NEW.at_ms != OLD.at_ms OR NEW.who != OLD.who
                      OR NEW.action != OLD.action OR NEW.node != OLD.node
                 BEGIN SELECT RAISE(ABORT, 'the audit trail is append-only'); END;
                 PRAGMA user_version = 6;
                 COMMIT;",
            )?;
        }
        if version < 7 {
            // Which projects a member or viewer may see and work in (ADR-0049): `node/project`, one row each. An owner needs none.
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE grants (
                     user_id TEXT NOT NULL,
                     node    TEXT NOT NULL,
                     project TEXT NOT NULL,
                     PRIMARY KEY (user_id, node, project)
                 );
                 PRAGMA user_version = 7;
                 COMMIT;",
            )?;
        }
        if version < 8 {
            // A passkey belongs to the person who added it, so signing in with it gives that person's session and nobody else's
            // (ADR-0049). A passkey with no person is the owner's, as before.
            conn.execute_batch(
                "BEGIN;
                 ALTER TABLE passkeys ADD COLUMN user_id TEXT;
                 PRAGMA user_version = 8;
                 COMMIT;",
            )?;
        }
        if version < 9 {
            // Numbers a node could no longer replay and the hub skipped (ADR-0054): the loss is recorded, never silent.
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE resyncs (
                     id       INTEGER PRIMARY KEY AUTOINCREMENT,
                     producer TEXT    NOT NULL,
                     from_seq INTEGER NOT NULL,
                     to_seq   INTEGER NOT NULL,
                     at_ms    INTEGER NOT NULL
                 );
                 PRAGMA user_version = 9;
                 COMMIT;",
            )?;
        }
        if version < 10 {
            // Which session did it (L16): a short id of the session, so two windows of the same person can be told apart. Rows
            // written before have none. The trigger is made again so the new column is as fixed as the others.
            conn.execute_batch(
                "BEGIN;
                 ALTER TABLE audit ADD COLUMN session TEXT NOT NULL DEFAULT '';
                 DROP TRIGGER audit_only_the_outcome;
                 CREATE TRIGGER audit_only_the_outcome BEFORE UPDATE ON audit
                 WHEN OLD.outcome != 'sent' OR NEW.id != OLD.id OR NEW.at_ms != OLD.at_ms OR NEW.who != OLD.who
                      OR NEW.action != OLD.action OR NEW.node != OLD.node OR NEW.session != OLD.session
                 BEGIN SELECT RAISE(ABORT, 'the audit trail is append-only'); END;
                 PRAGMA user_version = 10;
                 COMMIT;",
            )?;
        }
        if version < 11 {
            // ADR-0061: each person's registered devices (candidates a machine may come to trust; never trust by themselves), and the
            // endorsements and revocations the hub carries to machines, kept so a machine that connects later still gets them. The
            // hub cannot make either: they are signed by a device and verified on the machine.
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE IF NOT EXISTS user_devices (
                     device_id         TEXT PRIMARY KEY,
                     user_id           TEXT NOT NULL,
                     name              TEXT NOT NULL,
                     public_key        BLOB NOT NULL,
                     created_ms        INTEGER NOT NULL,
                     last_used_ms      INTEGER NOT NULL,
                     approval_asked_ms INTEGER NOT NULL DEFAULT 0,
                     revoked_ms        INTEGER NOT NULL DEFAULT 0,
                     signed_at_ms      INTEGER NOT NULL DEFAULT 0,
                     signature         BLOB NOT NULL DEFAULT x''
                 );
                 CREATE TABLE IF NOT EXISTS device_endorsements (
                     id         INTEGER PRIMARY KEY AUTOINCREMENT,
                     device_id  TEXT NOT NULL,
                     endorser   TEXT NOT NULL,
                     issued_ms  INTEGER NOT NULL,
                     expires_ms INTEGER NOT NULL,
                     signature  BLOB NOT NULL UNIQUE,
                     payload    BLOB NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS device_revocations (
                     id        INTEGER PRIMARY KEY AUTOINCREMENT,
                     device_id TEXT NOT NULL,
                     revoker   TEXT NOT NULL,
                     issued_ms INTEGER NOT NULL,
                     signature BLOB NOT NULL UNIQUE,
                     payload   BLOB NOT NULL
                 );
                 PRAGMA user_version = 11;
                 COMMIT;",
            )?;
        }
        if version < 12 {
            // ADR-0076: tokens that can only read `GET /api/metrics`. Only the SHA-256 of a token is kept, apart from sessions.
            // `expires_ms` and `revoked_ms` are 0 for "never" and "not revoked".
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE IF NOT EXISTS metrics_tokens (
                     name         TEXT PRIMARY KEY,
                     token_hash   BLOB NOT NULL UNIQUE,
                     created_ms   INTEGER NOT NULL,
                     expires_ms   INTEGER NOT NULL DEFAULT 0,
                     last_used_ms INTEGER NOT NULL DEFAULT 0,
                     revoked_ms   INTEGER NOT NULL DEFAULT 0
                 );
                 PRAGMA user_version = 12;
                 COMMIT;",
            )?;
        }
        // ADR-0085 (schema 13): per certificate, when a machine first connected with it (NULL until it does) so the hub can revoke a
        // machine's older certificates a week after it connected with a newer one; and, for a certificate issued by a renewal, its PEM
        // (public data) and the SHA-256 of the public key of the request it was issued for, so a renewal whose answer was lost can be
        // answered again with the same certificate. Checked at EVERY open, not only when the version is older: an unreleased build of
        // schema 13 (developer or test hubs) left databases at version 13 without the later columns, and every renewal on one would fail.
        // Each column is added only when missing, inside one transaction, so it is idempotent (a database taken back to an older version
        // by hand, as the tests do, has some of them already).
        let mut script = String::new();
        for (name, kind) in [
            ("first_seen_ms", "INTEGER"),
            ("cert_pem", "TEXT"),
            ("csr_key_hash", "BLOB"),
        ] {
            let has: i64 = conn.query_row(
                "SELECT COUNT(*) FROM pragma_table_info('devices') WHERE name = ?1",
                [name],
                |r| r.get(0),
            )?;
            if has == 0 {
                script.push_str(&format!(" ALTER TABLE devices ADD COLUMN {name} {kind};"));
            }
        }
        if version < 13 {
            script.push_str(" PRAGMA user_version = 13;");
        }
        if !script.is_empty() {
            conn.execute_batch(&format!("BEGIN;{script} COMMIT;"))?;
        }
        if version < 14 {
            let mut script = String::new();
            for (name, kind) in [
                ("project_id", "TEXT NOT NULL DEFAULT ''"),
                ("agent_id", "TEXT NOT NULL DEFAULT ''"),
                ("requested_device_id", "TEXT NOT NULL DEFAULT ''"),
                (
                    "signer_verified",
                    "INTEGER NOT NULL DEFAULT 0 CHECK(signer_verified IN (0, 1))",
                ),
            ] {
                let has: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('audit') WHERE name = ?1",
                    [name],
                    |r| r.get(0),
                )?;
                if has == 0 {
                    script.push_str(&format!(" ALTER TABLE audit ADD COLUMN {name} {kind};"));
                }
            }
            conn.execute_batch(&format!(
                "BEGIN;{script}
                 DROP TRIGGER audit_only_the_outcome;
                 CREATE TRIGGER audit_only_the_outcome BEFORE UPDATE ON audit
                 WHEN OLD.outcome != 'sent' OR NEW.id != OLD.id OR NEW.at_ms != OLD.at_ms OR NEW.who != OLD.who
                      OR NEW.action != OLD.action OR NEW.node != OLD.node OR NEW.session != OLD.session
                      OR NEW.project_id != OLD.project_id OR NEW.agent_id != OLD.agent_id
                      OR NEW.requested_device_id != OLD.requested_device_id
                      OR (NEW.signer_verified != OLD.signer_verified AND
                          (NEW.signer_verified != 1 OR NEW.outcome != 'ok' OR OLD.requested_device_id = ''))
                 BEGIN SELECT RAISE(ABORT, 'the audit trail is append-only'); END;
                 PRAGMA user_version = 14;
                 COMMIT;"
            ))?;
        }
        if version < 15 {
            // ADR-0113 decision 6: the community theme catalog the owner fetched (`agora hub themes update`), one row per accepted
            // theme with its file as fetched. An update replaces every row in one transaction.
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE IF NOT EXISTS theme_catalog (
                     id         TEXT PRIMARY KEY,
                     name       TEXT NOT NULL,
                     version    INTEGER NOT NULL,
                     author     TEXT NOT NULL,
                     licence    TEXT NOT NULL,
                     sha256     TEXT NOT NULL,
                     data       TEXT NOT NULL
                 );
                 PRAGMA user_version = 15;
                 COMMIT;",
            )?;
        }
        if version < 16 {
            // ADR-0114 decision 6: the plugins the owner installed on this hub (each package as opaque bytes, never run, with what the
            // hub read from its checked manifest) and what each person allowed each plugin to see, for the version they were shown.
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE IF NOT EXISTS plugins (
                     id           TEXT PRIMARY KEY,
                     version      TEXT NOT NULL,
                     name         TEXT NOT NULL,
                     capabilities TEXT NOT NULL,
                     sha256       TEXT NOT NULL,
                     installed_ms INTEGER NOT NULL,
                     package      BLOB NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS plugin_grants (
                     user_id   TEXT NOT NULL,
                     plugin_id TEXT NOT NULL,
                     version   TEXT NOT NULL,
                     seen      TEXT NOT NULL,
                     granted   TEXT NOT NULL,
                     set_ms    INTEGER NOT NULL,
                     PRIMARY KEY (user_id, plugin_id)
                 );
                 PRAGMA user_version = 16;
                 COMMIT;",
            )?;
        }
        if version < 17 {
            // ADR-0113 decision 6 (step 4): each person's own settings values, opaque bytes the hub never reads (`user_settings.rs`), with
            // a version raised on every write so two windows never overwrite each other unseen, and each person's random tag (a browser
            // tells by it whose value it last synced with).
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE IF NOT EXISTS user_settings (
                     user_id    TEXT NOT NULL,
                     key        TEXT NOT NULL,
                     version    INTEGER NOT NULL,
                     value      BLOB NOT NULL,
                     updated_ms INTEGER NOT NULL,
                     PRIMARY KEY (user_id, key)
                 );
                 CREATE TABLE IF NOT EXISTS user_settings_tags (
                     user_id TEXT PRIMARY KEY,
                     tag     TEXT NOT NULL
                 );
                 PRAGMA user_version = 17;
                 COMMIT;",
            )?;
        }
        if version < 18 {
            // ADR-0114 decision 7 (step 4): the community plugin catalog's entries, as its last signed index listed them
            // (`plugin_catalog.rs`). The archives are not kept here: one is fetched only when the owner installs it, and kept in `plugins`.
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE IF NOT EXISTS plugin_catalog (
                     id           TEXT PRIMARY KEY,
                     name         TEXT NOT NULL,
                     version      TEXT NOT NULL,
                     author       TEXT NOT NULL,
                     licence      TEXT NOT NULL,
                     description  TEXT NOT NULL,
                     capabilities TEXT NOT NULL,
                     sha256       TEXT NOT NULL,
                     size         INTEGER NOT NULL,
                     file         TEXT NOT NULL
                 );
                 PRAGMA user_version = 18;
                 COMMIT;",
            )?;
        }
        if version < 19 {
            // ADR-0120: the day a catalog first listed an entry and the popularity it publishes (both catalogs), and the plugins'
            // screenshots as the hub fetched and checked them. Replaced with their catalog in one transaction by each update. A
            // column already there (a database whose version number was set back) is not added again.
            let mut script = String::new();
            for table in ["theme_catalog", "plugin_catalog"] {
                for (name, kind) in [
                    ("added", "TEXT NOT NULL DEFAULT ''"),
                    ("popularity", "INTEGER NOT NULL DEFAULT 0"),
                ] {
                    let has: i64 = conn.query_row(
                        &format!(
                            "SELECT COUNT(*) FROM pragma_table_info('{table}') WHERE name = ?1"
                        ),
                        [name],
                        |r| r.get(0),
                    )?;
                    if has == 0 {
                        script.push_str(&format!(" ALTER TABLE {table} ADD COLUMN {name} {kind};"));
                    }
                }
            }
            conn.execute_batch(&format!(
                "BEGIN;{script}
                 CREATE TABLE IF NOT EXISTS plugin_catalog_screenshot (
                     id         TEXT NOT NULL,
                     n          INTEGER NOT NULL,
                     media_type TEXT NOT NULL,
                     data       BLOB NOT NULL,
                     alt        TEXT NOT NULL,
                     PRIMARY KEY (id, n)
                 );
                 PRAGMA user_version = 19;
                 COMMIT;"
            ))?;
        }
        if version < 20 {
            // ADR-0122: the owner's newest signed word on each shared item's name (a removal included, `kind` 0, so a node can be
            // handed the word that ended an item), and what each machine said when it refused one.
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE IF NOT EXISTS shared_items (
                     name      TEXT PRIMARY KEY,
                     kind      INTEGER NOT NULL,
                     item_hash TEXT NOT NULL,
                     issued_ms INTEGER NOT NULL,
                     signer    TEXT NOT NULL,
                     signed    BLOB NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS shared_item_refusals (
                     name      TEXT NOT NULL,
                     node_id   TEXT NOT NULL,
                     item_hash TEXT NOT NULL,
                     code      TEXT NOT NULL,
                     reason    TEXT NOT NULL,
                     at_ms     INTEGER NOT NULL,
                     PRIMARY KEY (name, node_id)
                 );
                 PRAGMA user_version = 20;
                 COMMIT;",
            )?;
        }
        if version < 21 {
            // ADR-0125: old hubs must not open a board with a pending review as a normal claim.
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE IF NOT EXISTS task_review_projects (project_id TEXT PRIMARY KEY);
                 PRAGMA user_version = 21;
                 COMMIT;",
            )?;
        }
        if version < 22 {
            // ADR-0126: earlier hubs would strip parent links when rewriting a stored board.
            conn.pragma_update(None, "user_version", 22)?;
        }
        if version < 23 {
            // ADR-0128: an older hub drops a report's verified recipient binding when it rewrites the board.
            conn.pragma_update(None, "user_version", 23)?;
        }
        if version < 24 {
            // ADR-0088: a preview entry's row names the forward and its port (`0`: none, as for every row written before), as fixed as
            // the rest of the row.
            let mut script = String::new();
            for (name, kind) in [
                ("forward_id", "TEXT NOT NULL DEFAULT ''"),
                ("port", "INTEGER NOT NULL DEFAULT 0"),
            ] {
                let has: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('audit') WHERE name = ?1",
                    [name],
                    |r| r.get(0),
                )?;
                if has == 0 {
                    script.push_str(&format!(" ALTER TABLE audit ADD COLUMN {name} {kind};"));
                }
            }
            conn.execute_batch(&format!(
                "BEGIN;{script}
                 DROP TRIGGER audit_only_the_outcome;
                 CREATE TRIGGER audit_only_the_outcome BEFORE UPDATE ON audit
                 WHEN OLD.outcome != 'sent' OR NEW.id != OLD.id OR NEW.at_ms != OLD.at_ms OR NEW.who != OLD.who
                      OR NEW.action != OLD.action OR NEW.node != OLD.node OR NEW.session != OLD.session
                      OR NEW.project_id != OLD.project_id OR NEW.agent_id != OLD.agent_id
                      OR NEW.requested_device_id != OLD.requested_device_id
                      OR NEW.forward_id != OLD.forward_id OR NEW.port != OLD.port
                      OR (NEW.signer_verified != OLD.signer_verified AND
                          (NEW.signer_verified != 1 OR NEW.outcome != 'ok' OR OLD.requested_device_id = ''))
                 BEGIN SELECT RAISE(ABORT, 'the audit trail is append-only'); END;
                 PRAGMA user_version = 24;
                 COMMIT;"
            ))?;
        }
        if version < 25 {
            // ADR-0067 rung 5: how and from where each session was signed in (`<way> <address> <browser>`, as its audit row says),
            // for the person's own list of where they are signed in. `''` for a session made before. The write lock first, and the
            // version and the column read under it: another process opening the same database at the same moment (the hub and
            // `agora hub login`) waits here and then finds it done, instead of adding the column a second time (review of t-543).
            // Only where the table is (every hub's is; a test database made by hand may have none).
            conn.execute_batch("BEGIN IMMEDIATE;")?;
            let step = || -> rusqlite::Result<()> {
                let now: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
                if now >= 25 {
                    return Ok(());
                }
                let (table, has): (i64, i64) = conn.query_row(
                    "SELECT (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'sessions'),
                            (SELECT COUNT(*) FROM pragma_table_info('sessions') WHERE name = 'origin')",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                if table == 1 && has == 0 {
                    conn.execute_batch(
                        "ALTER TABLE sessions ADD COLUMN origin TEXT NOT NULL DEFAULT '';",
                    )?;
                }
                conn.pragma_update(None, "user_version", 25)
            };
            match step() {
                Ok(()) => conn.execute_batch("COMMIT;")?,
                Err(e) => {
                    let _ = conn.execute_batch("ROLLBACK;");
                    return Err(e.into());
                }
            }
        }
        if version < 26 {
            // ADR-0086 Amendment B: the audit hash chain (`crate::audit_chain`), with every row there is linked in order. The write lock
            // first and the version read under it, as for version 25. Only where the audit table is (every hub's is; a test database
            // made by hand may have none).
            conn.execute_batch("BEGIN IMMEDIATE;")?;
            let step = || -> rusqlite::Result<()> {
                let now: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
                if now >= 26 {
                    return Ok(());
                }
                let (audit, chain): (i64, i64) = conn.query_row(
                    "SELECT (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'audit'),
                            (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'audit_chain')",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                if audit == 1 {
                    if chain == 0 {
                        conn.execute_batch(crate::audit_chain::CREATE)?;
                    }
                    crate::audit_chain::link_all(&conn)?;
                }
                conn.pragma_update(None, "user_version", 26)
            };
            match step() {
                Ok(()) => conn.execute_batch("COMMIT;")?,
                Err(e) => {
                    let _ = conn.execute_batch("ROLLBACK;");
                    return Err(e.into());
                }
            }
        }
        if version < 27 {
            // t-3461: each shared board's record kept by card (`crate::board_cards`), so no settings row holds a whole board. The write
            // lock first and the version read under it, as for version 26.
            conn.execute_batch("BEGIN IMMEDIATE;")?;
            let step = || -> rusqlite::Result<()> {
                let now: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
                if now >= 27 {
                    return Ok(());
                }
                // A file made before the settings table (an old test copy) has no board to keep by card.
                let settings: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'settings'",
                    [],
                    |r| r.get(0),
                )?;
                if settings == 1 {
                    crate::board_cards::migrate(&conn)?;
                }
                conn.pragma_update(None, "user_version", 27)
            };
            match step() {
                Ok(()) => conn.execute_batch("COMMIT;")?,
                Err(e) => {
                    let _ = conn.execute_batch("ROLLBACK;");
                    return Err(e.into());
                }
            }
        }
        if version < 28 {
            // ADR-0164: only public enrollment records survive a restart. Clipboard items never enter SQLite.
            conn.execute_batch(
                "BEGIN IMMEDIATE;
                 CREATE TABLE IF NOT EXISTS clipboard_identities (
                     user_id TEXT PRIMARY KEY NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS clipboard_members (
                     user_id     TEXT NOT NULL,
                     device_id   TEXT NOT NULL,
                     public_key  BLOB NOT NULL,
                     signing_key BLOB NOT NULL,
                     approved    INTEGER NOT NULL,
                     certificate BLOB NOT NULL,
                     PRIMARY KEY (user_id, device_id)
                 );
                 PRAGMA user_version = 28;
                 COMMIT;",
            )?;
        }
        if version < 29 {
            // ADR-0114 E: legacy grants have no record of reviewed terminal links.
            let tx = write_tx(&mut conn)?;
            let now: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
            if now < 29 {
                let (table, column): (i64, i64) = tx.query_row(
                    "SELECT (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'plugin_grants'),
                            (SELECT COUNT(*) FROM pragma_table_info('plugin_grants') WHERE name = 'package_sha256')",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                if table == 1 && column == 0 {
                    tx.execute_batch("ALTER TABLE plugin_grants ADD COLUMN package_sha256 TEXT;")?;
                }
                tx.pragma_update(None, "user_version", 29)?;
            }
            tx.commit()?;
        }
        // ADR-0203: which devices each sign-in registered, so removing a device can end its sign-ins. A session from before has its pair
        // the next time its window connects. The table comes without a new version: a failed update puts the program of before back,
        // which must still open this file, and that program leaves a table it does not know alone.
        let there: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'session_devices')",
            [],
            |r| r.get(0),
        )?;
        if !there {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS session_devices (
                     token_hash BLOB NOT NULL,
                     device_id  TEXT NOT NULL,
                     PRIMARY KEY (token_hash, device_id)
                 );",
            )?;
        }
        Ok(Self::holding(conn))
    }

    fn holding(conn: Connection) -> Self {
        Self {
            clock: Mutex::default(),
            #[cfg(test)]
            clock_confirmed: std::sync::atomic::AtomicBool::new(false),
            #[cfg(test)]
            audit_insert_fail_once: std::sync::atomic::AtomicBool::new(false),
            access_turn: tokio::sync::Semaphore::new(1),
            conn: std::sync::Arc::new(Mutex::new(conn)),
            late_decisions: Mutex::new(crate::late_decisions::Tracker::default()),
            board_writes: crate::board_cards::Writes::default(),
            wal: std::sync::Arc::default(),
            _open: None,
        }
    }

    /// ADR-0086 Amendment B: links, as late, the audit rows and outcome changes a program without the audit chain wrote to this file (an
    /// older Agora during an update). The hub does it when it starts. Returns how many links it added.
    pub fn link_late_audit(&self) -> Result<usize, StoreError> {
        let mut conn = self.lock()?;
        let has: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'audit_chain'",
            [],
            |r| r.get(0),
        )?;
        if has == 0 {
            return Ok(0);
        }
        Ok(crate::audit_chain::link_late(&mut conn)?)
    }

    /// F2414: puts back each trigger guarding the audit trail or its chain that is missing or not at its newest text (a file edited, or
    /// an older one that lost it, which no later migration makes again), and writes for each, once it is back, a linked audit row
    /// `hub.audit_guard_restored[trigger=<name>]` (the owner sees Activity, not the server's log), all in one write transaction. The hub
    /// does it when it opens its own database ([`crate::hub::Hub::open_at`]), never on a standby's copy. Returns the triggers put back.
    pub fn restore_audit_guards(&self, now_ms: u64) -> Result<Vec<&'static str>, StoreError> {
        let mut conn = self.lock()?;
        let objects: Vec<(String, String, String, Option<String>)> = conn
            .prepare("SELECT type, name, tbl_name, sql FROM sqlite_master WHERE type IN ('table', 'trigger')")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<_, _>>()?;
        let wrong = guards_not_newest(&objects);
        if wrong.is_empty() {
            return Ok(wrong);
        }
        let chain = objects
            .iter()
            .any(|(kind, name, _, _)| kind == "table" && name == "audit_chain");
        let tx = write_tx(&mut conn)?;
        for name in &wrong {
            let Some(text) = newest_trigger(name) else {
                continue;
            };
            tx.execute_batch(&format!("DROP TRIGGER IF EXISTS {name}; {text};"))?;
        }
        if chain {
            for name in &wrong {
                tx.execute(
                    "INSERT INTO audit (at_ms, who, session, action, node, outcome, project_id, agent_id, requested_device_id,
                                        forward_id, port)
                     VALUES (?1, 'hub', '', ?2, '', 'ok', '', '', '', '', 0)",
                    params![to_i64(now_ms)?, format!("hub.audit_guard_restored[trigger={name}]")],
                )?;
                let id = tx.last_insert_rowid();
                crate::audit_chain::link_new_row(&tx, id)?;
            }
        }
        tx.commit()?;
        for name in &wrong {
            crate::log_line!("audit: the trigger {name} was missing or out of date and is back");
        }
        Ok(wrong)
    }

    /// How many lost ranges resyncs recorded (counted by the database, no rows read).
    pub fn resync_count(&self) -> Result<usize, StoreError> {
        let conn = self.lock()?;
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM resyncs", [], |r| r.get(0))?;
        Ok(usize::try_from(n).unwrap_or(0))
    }

    /// The recorded resyncs (ADR-0054), oldest first: `(producer, from_seq, to_seq, at_ms)`.
    pub fn resyncs(&self) -> Result<Vec<(String, u64, u64, u64)>, StoreError> {
        let conn = self.lock()?;
        let mut stmt =
            conn.prepare("SELECT producer, from_seq, to_seq, at_ms FROM resyncs ORDER BY id")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                to_u64(r.get(1)?),
                to_u64(r.get(2)?),
                to_u64(r.get(3)?),
            ))
        })?;
        rows.collect::<Result<_, _>>().map_err(Into::into)
    }

    /// Appends `seq` for `producer`. With `resync_at_ms`, an event above the next number becomes the new base (ADR-0054).
    fn append_inner(
        &self,
        producer: &str,
        seq: u64,
        at_ms: u64,
        payload: &[u8],
        resync_at_ms: Option<u64>,
        held_is_same: &dyn Fn(&[u8]) -> bool,
    ) -> Result<Append, StoreError> {
        let (seq_i, at_i) = (to_i64(seq)?, to_i64(at_ms)?);
        let mut conn = self.lock()?;
        let tx = write_tx(&mut conn)?;
        let last: i64 = tx
            .query_row(
                "SELECT last_seq FROM producers WHERE producer = ?1",
                [producer],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        if seq_i <= last {
            return Ok(Append::Duplicate);
        }
        let Some(expected) = last.checked_add(1) else {
            return Ok(Append::Duplicate);
        };
        if seq_i != expected && resync_at_ms.is_none() {
            return Ok(Append::Gap {
                expected: to_u64(expected),
            });
        }
        let insertion = tx.execute(
            "INSERT INTO events (producer, seq, at_ms, payload) VALUES (?1, ?2, ?3, ?4)",
            params![producer, seq_i, at_i, payload],
        );
        let pos = match insertion {
            Ok(_) => Some(to_u64(tx.last_insert_rowid())),
            Err(error)
                if error.sqlite_error().is_some_and(|e| {
                    e.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE
                }) =>
            {
                // A stale watermark can ask for an event already in the log. Repair it only when the held row is this event: the same
                // bytes, or the hub's own rewrite of it (F2418).
                let held: Option<Vec<u8>> = tx
                    .query_row(
                        "SELECT payload FROM events WHERE producer = ?1 AND seq = ?2",
                        params![producer, seq_i],
                        |r| r.get(0),
                    )
                    .optional()?;
                match held {
                    Some(row) if row == payload || held_is_same(&row) => None,
                    // Nothing was written: the transaction is dropped unchanged.
                    Some(_) => return Ok(Append::Divergent { seq }),
                    None => return Err(error.into()),
                }
            }
            Err(error) => return Err(error.into()),
        };
        // A newly stored jump records loss. A resend leaves the event and resync records as stored.
        let skipped = resync_at_ms.filter(|_| seq_i != expected && pos.is_some());
        tx.execute(
            "INSERT INTO producers (producer, last_seq) VALUES (?1, ?2)
             ON CONFLICT(producer) DO UPDATE SET last_seq = excluded.last_seq",
            params![producer, seq_i],
        )?;
        if let Some(when) = skipped {
            tx.execute(
                "INSERT INTO resyncs (producer, from_seq, to_seq, at_ms) VALUES (?1, ?2, ?3, ?4)",
                params![producer, expected, seq_i - 1, to_i64(when)?],
            )?;
        }
        tx.commit()?;
        Ok(match (pos, skipped) {
            (None, _) => Append::Duplicate,
            (Some(pos), Some(_)) => Append::Resynced {
                pos,
                from_seq: to_u64(expected),
                to_seq: seq - 1,
            },
            (Some(pos), None) => Append::Applied { pos },
        })
    }

    /// Appends `rows` (number, time, payload; numbers one after the other) for `producer` in one transaction: all of them or none
    /// (t-13731). `None`, with nothing written, when the producer's last number is not the one before the first, or a row is already
    /// held at one of the numbers. Returns each event's position, in order.
    pub(crate) fn append_run(
        &self,
        producer: &str,
        rows: &[(u64, u64, &[u8])],
    ) -> Result<Option<Vec<u64>>, StoreError> {
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
            return Ok(Some(Vec::new()));
        };
        let mut conn = self.lock()?;
        let tx = write_tx(&mut conn)?;
        let held: i64 = tx
            .query_row(
                "SELECT last_seq FROM producers WHERE producer = ?1",
                [producer],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        if to_u64(held).checked_add(1) != Some(first.0) {
            return Ok(None);
        }
        let mut positions = Vec::with_capacity(rows.len());
        {
            let mut insert = tx.prepare_cached(
                "INSERT INTO events (producer, seq, at_ms, payload) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for (seq, at_ms, payload) in rows {
                match insert.execute(params![producer, to_i64(*seq)?, to_i64(*at_ms)?, payload]) {
                    Ok(_) => positions.push(to_u64(tx.last_insert_rowid())),
                    // Held already although the watermark is behind it: `append_inner` repairs that, one event at a time. The
                    // transaction is dropped unchanged.
                    Err(error)
                        if error.sqlite_error().is_some_and(|e| {
                            e.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE
                        }) =>
                    {
                        return Ok(None);
                    }
                    Err(error) => return Err(error.into()),
                }
            }
        }
        tx.execute(
            "INSERT INTO producers (producer, last_seq) VALUES (?1, ?2)
             ON CONFLICT(producer) DO UPDATE SET last_seq = excluded.last_seq",
            params![producer, to_i64(last.0)?],
        )?;
        tx.commit()?;
        Ok(Some(positions))
    }

    /// The hub's own events, numbered from `first_seq`, and one setting, in one transaction: all of them are stored or none is (a
    /// board change and its audit events, #517 review). Refused when the producer's numbering is not at `first_seq - 1`. Returns
    /// each event's position, in order.
    pub fn append_batch_with_setting(
        &self,
        producer: &str,
        first_seq: u64,
        events: &[(u64, Vec<u8>)],
        setting: Option<(&str, &[u8])>,
    ) -> Result<Vec<u64>, StoreError> {
        self.append_batch_with_settings(producer, first_seq, events, setting.as_slice())
    }

    /// Removes the setting `key`; one that is not there is not an error (#1150: a list of owed notices given or no longer owed
    /// leaves no row behind).
    pub fn remove_setting(&self, key: &str) -> Result<(), StoreError> {
        let mut conn = self.lock()?;
        if crate::board_cards::is_board_key(key) {
            let tx = write_tx(&mut conn)?;
            crate::board_cards::remove(&tx, &self.board_writes, key)?;
            tx.commit()?;
            return Ok(());
        }
        conn.execute("DELETE FROM settings WHERE key = ?1", [key])?;
        Ok(())
    }

    /// Local hub administration requests Review for a shared project.
    pub fn enable_task_review(&self, project: &str) -> Result<(), StoreError> {
        self.lock()?.execute(
            "INSERT OR IGNORE INTO task_review_projects (project_id) VALUES (?1)",
            [project],
        )?;
        Ok(())
    }

    /// ADR-0125 Amendment C: the owner turned a shared project's Review off; the request goes, so the hub's look never turns it on again.
    /// ADR-0189: with any request kept under a former id of the project (a repository that moved), which the look reads as the project's.
    pub fn disable_task_review(&self, project: &str) -> Result<(), StoreError> {
        let mut conn = self.lock()?;
        let tx = write_tx(&mut conn)?;
        for id in std::iter::once(project.to_string()).chain(agora_core::former_ids(project)) {
            tx.execute(
                "DELETE FROM task_review_projects WHERE project_id = ?1",
                [id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn requested_review_projects(&self) -> Result<Vec<String>, StoreError> {
        let conn = self.lock()?;
        let mut query =
            conn.prepare("SELECT project_id FROM task_review_projects ORDER BY project_id")?;
        let projects = query.query_map([], |row| row.get(0))?;
        Ok(projects.collect::<Result<_, _>>()?)
    }

    pub fn enable_task_parent_notices(&self, project: &str) -> Result<(), StoreError> {
        crate::task_notice::enable(self, project)
    }

    pub(crate) fn settings_with_prefix(&self, prefix: &str) -> Result<Vec<Vec<u8>>, StoreError> {
        Ok(self
            .settings_with_prefix_keyed(prefix)?
            .into_iter()
            .map(|(_, v)| v)
            .collect())
    }

    /// [`Self::settings_with_prefix`] with each value's key. `prefix` holds no glob character (callers build it from fixed words and hex).
    pub(crate) fn settings_with_prefix_keyed(
        &self,
        prefix: &str,
    ) -> Result<Vec<(String, Vec<u8>)>, StoreError> {
        let conn = self.lock()?;
        // t-3461: a board's record as the hub wrote it, its cards put back, from the same snapshot as its header.
        let rows = crate::board_cards::one_snapshot(&conn, || {
            let mut statement =
                conn.prepare("SELECT key, value FROM settings WHERE key GLOB ?1 ORDER BY key")?;
            let rows = statement
                .query_map([format!("{prefix}*")], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<Vec<(String, Vec<u8>)>, _>>()?;
            rows.into_iter()
                .map(|(k, v)| {
                    let v = if crate::board_cards::is_board_key(&k) {
                        crate::board_cards::record(&conn, &k, v)?
                    } else {
                        v
                    };
                    Ok((k, v))
                })
                .collect::<rusqlite::Result<Vec<_>>>()
        })?;
        Ok(rows)
    }

    /// Reads the settings under each of `prefixes` (no glob character in them) and, in one write transaction, writes the rows `pick`
    /// gives another value (keys among them) and deletes the keys it names: what is counted is what is deleted from, with no write
    /// between (audit F238). Returns how many went. `pick`
    /// sees the rows as stored: a shared board's header and card rows are not put together here, so a prefix under `board` is not for
    /// it (none is passed); a board key it names is removed with its cards (t-3461).
    pub(crate) fn prune_settings(
        &self,
        prefixes: &[&str],
        pick: impl FnOnce(Vec<(String, Vec<u8>)>) -> (Vec<(String, Vec<u8>)>, Vec<String>),
    ) -> Result<usize, StoreError> {
        let mut conn = self.lock()?;
        let tx = write_tx(&mut conn)?;
        let mut rows = Vec::new();
        {
            let mut statement =
                tx.prepare("SELECT key, value FROM settings WHERE key GLOB ?1 ORDER BY key")?;
            for prefix in prefixes {
                let found = statement
                    .query_map([format!("{prefix}*")], |row| Ok((row.get(0)?, row.get(1)?)))?;
                rows.extend(found.collect::<Result<Vec<(String, Vec<u8>)>, _>>()?);
            }
        }
        let (changed, gone) = pick(rows);
        for (key, value) in &changed {
            if crate::board_cards::is_board_key(key) {
                self.board_writes.raise(key);
            }
            tx.execute(
                "UPDATE settings SET value = ?2 WHERE key = ?1",
                rusqlite::params![key, value],
            )?;
        }
        for key in &gone {
            if crate::board_cards::is_board_key(key) {
                crate::board_cards::remove(&tx, &self.board_writes, key)?;
            } else {
                tx.execute("DELETE FROM settings WHERE key = ?1", [key])?;
            }
        }
        tx.commit()?;
        Ok(gone.len())
    }

    pub(crate) fn handoff_settings(&self) -> Result<Vec<Vec<u8>>, StoreError> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare("SELECT value FROM settings WHERE key GLOB 'task-handoff.*' ORDER BY key")?;
        let rows = stmt.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// [`append_batch_with_setting`](Self::append_batch_with_setting) with any number of settings (ADR-0115: a merged board and the
    /// markers of the boards merged into it, #1150), all in the one transaction.
    pub fn append_batch_with_settings(
        &self,
        producer: &str,
        first_seq: u64,
        events: &[(u64, Vec<u8>)],
        settings: &[(&str, &[u8])],
    ) -> Result<Vec<u64>, StoreError> {
        self.append_batch_with_setting_changes(producer, first_seq, events, settings, None)
    }

    pub(crate) fn append_batch_with_setting_changes(
        &self,
        producer: &str,
        first_seq: u64,
        events: &[(u64, Vec<u8>)],
        settings: &[(&str, &[u8])],
        remove: Option<&str>,
    ) -> Result<Vec<u64>, StoreError> {
        let stored =
            self.append_batch_with_board(producer, first_seq, events, None, settings, remove)?;
        // Only a board's changes are ever not taken, and there is none here.
        stored
            .map(|(positions, _)| positions)
            .map_err(|_| StoreError("a batch without a board was not stored".into()))
    }

    /// [`append_batch_with_settings`](Self::append_batch_with_settings) with a board, and the stamp of its rows after it. `NotTaken`, with
    /// nothing stored, when the board's changes do not fit its rows ([`crate::board_cards::write_changes`]).
    pub(crate) fn append_batch_with_board(
        &self,
        producer: &str,
        first_seq: u64,
        events: &[(u64, Vec<u8>)],
        board: Option<(&str, BoardWrite<'_>)>,
        settings: &[(&str, &[u8])],
        remove: Option<&str>,
    ) -> Result<Result<Stored, crate::board_cards::NotTaken>, StoreError> {
        let mut conn = self.lock()?;
        let tx = write_tx(&mut conn)?;
        let last: i64 = tx
            .query_row(
                "SELECT last_seq FROM producers WHERE producer = ?1",
                [producer],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        if to_u64(last).checked_add(1) != Some(first_seq) {
            return Err(StoreError(format!(
                "{producer} is numbered at {last}, not {}",
                first_seq.saturating_sub(1)
            )));
        }
        let mut positions = Vec::with_capacity(events.len());
        let mut seq = first_seq;
        for (at_ms, payload) in events {
            tx.execute(
                "INSERT INTO events (producer, seq, at_ms, payload) VALUES (?1, ?2, ?3, ?4)",
                params![producer, to_i64(seq)?, to_i64(*at_ms)?, payload],
            )?;
            positions.push(to_u64(tx.last_insert_rowid()));
            seq += 1;
        }
        if !events.is_empty() {
            tx.execute(
                "INSERT INTO producers (producer, last_seq) VALUES (?1, ?2)
                 ON CONFLICT(producer) DO UPDATE SET last_seq = excluded.last_seq",
                params![producer, to_i64(seq - 1)?],
            )?;
        }
        let stamp = match board {
            None => None,
            Some((key, BoardWrite::Whole(record))) => Some(crate::board_cards::write(
                &tx,
                &self.board_writes,
                key,
                record,
            )?),
            Some((key, BoardWrite::Changes { last, head, cards })) => {
                let writes = &self.board_writes;
                match crate::board_cards::write_changes(&tx, writes, key, last, head, cards)? {
                    Err(why) => return Ok(Err(why)),
                    Ok(stamp) => Some(stamp),
                }
            }
        };
        for (key, value) in settings {
            // t-3461: a board's record goes by card, in this same transaction (ADR-0040: the board and its events together).
            if crate::board_cards::is_board_key(key) {
                crate::board_cards::write(&tx, &self.board_writes, key, value)?;
                continue;
            }
            tx.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?;
        }
        if let Some(key) = remove {
            if crate::board_cards::is_board_key(key) {
                crate::board_cards::remove(&tx, &self.board_writes, key)?;
            } else {
                tx.execute("DELETE FROM settings WHERE key = ?1", [key])?;
            }
        }
        tx.commit()?;
        Ok(Ok((positions, stamp)))
    }

    /// Online, consistent backup into a new file (`VACUUM INTO` takes a snapshot while writers keep working).
    /// Refuses to overwrite: a backup path that exists is almost certainly a mistake.
    pub fn backup_to(&self, dest: &Path) -> Result<(), StoreError> {
        let conn = self.lock()?;
        vacuum_into(&conn, dest)
    }

    /// ADR-0086 step 4 (a standby's copy): appends `events` exactly as the hub stored them (`pos`, `producer`, `seq`, `at_ms`,
    /// `payload`), in one transaction. Nothing is written when one is not at the position after the last (a gap or a repeat: `Err` with
    /// the position expected), or when its producer and number are already stored at another position (a hub bug or a forged stream must
    /// never change the copy quietly). Returns the last position now held.
    pub fn append_replica(
        &self,
        events: &[StoredEvent],
    ) -> Result<Result<u64, ReplicaRefusal>, StoreError> {
        let mut conn = self.lock()?;
        let tx = write_tx(&mut conn)?;
        let mut last: u64 = tx
            .query_row("SELECT COALESCE(MAX(pos), 0) FROM events", [], |r| {
                r.get::<_, i64>(0)
            })
            .map(to_u64)?;
        let mut top: std::collections::BTreeMap<&str, i64> = std::collections::BTreeMap::new();
        for e in events {
            if e.pos != last.saturating_add(1) {
                return Ok(Err(ReplicaRefusal::NotNext {
                    expected: last.saturating_add(1),
                    got: e.pos,
                }));
            }
            let held: Option<i64> = tx
                .query_row(
                    "SELECT pos FROM events WHERE producer = ?1 AND seq = ?2",
                    params![e.producer, to_i64(e.seq)?],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(at) = held {
                return Ok(Err(ReplicaRefusal::Duplicate {
                    producer: e.producer.clone(),
                    seq: e.seq,
                    held_at: to_u64(at),
                }));
            }
            tx.execute(
                "INSERT INTO events (pos, producer, seq, at_ms, payload) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![to_i64(e.pos)?, e.producer, to_i64(e.seq)?, to_i64(e.at_ms)?, e.payload],
            )?;
            let seq = to_i64(e.seq)?;
            top.entry(e.producer.as_str())
                .and_modify(|s| *s = (*s).max(seq))
                .or_insert(seq);
            last = e.pos;
        }
        // Each producer's numbering moves with its events, in the same transaction, as the hub's own appends do: once per producer in
        // the batch, never lowered (a copy taken over must not accept a machine's old numbers as new; the drill found it).
        for (producer, seq) in top {
            tx.execute(
                "INSERT INTO producers (producer, last_seq) VALUES (?1, ?2)
                 ON CONFLICT(producer) DO UPDATE SET last_seq = MAX(last_seq, excluded.last_seq)",
                params![producer, seq],
            )?;
        }
        tx.commit()?;
        Ok(Ok(last))
    }

    /// The position of the newest event (0 for an empty log): one read of the index, no payload.
    pub fn last_pos(&self) -> Result<u64, StoreError> {
        let conn = self.lock()?;
        let last = conn.query_row("SELECT COALESCE(MAX(pos), 0) FROM events", [], |r| {
            r.get::<_, i64>(0)
        })?;
        Ok(to_u64(last))
    }

    /// ADR-0086 step 4: the file this store is, or `None` for one in memory.
    pub fn path(&self) -> Option<std::path::PathBuf> {
        let conn = self.lock().ok()?;
        conn.path()
            .filter(|p| !p.is_empty())
            .map(std::path::PathBuf::from)
    }

    pub(crate) fn access_turn(&self) -> &tokio::sync::Semaphore {
        &self.access_turn
    }

    /// One attempt to take the shared connection without parking a runtime worker.
    pub(crate) fn try_lock(
        &self,
    ) -> Result<Option<std::sync::MutexGuard<'_, Connection>>, StoreError> {
        match self.conn.try_lock() {
            Ok(held) => Ok(Some(held)),
            Err(std::sync::TryLockError::WouldBlock) => Ok(None),
            Err(std::sync::TryLockError::Poisoned(_)) => {
                Err(StoreError("store lock poisoned".into()))
            }
        }
    }

    pub(crate) fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, StoreError> {
        self.conn
            .lock()
            .map_err(|_| StoreError("store lock poisoned".into()))
    }

    /// The connection for a write that waits for nobody, this process or another one; `None` while it is in use here.
    pub(crate) fn at_once(&self) -> Result<Option<AtOnce<'_>>, StoreError> {
        let Some(conn) = self.try_lock()? else {
            return Ok(None);
        };
        // The guard first: from here on every way out puts the wait back.
        let held = AtOnce(conn);
        held.0.busy_timeout(std::time::Duration::ZERO)?;
        Ok(Some(held))
    }

    #[cfg(test)]
    pub(crate) fn fail_next_audit_insert_for_test(&self) {
        self.audit_insert_fail_once
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn take_audit_insert_failure_for_test(&self) -> bool {
        self.audit_insert_fail_once
            .swap(false, std::sync::atomic::Ordering::Relaxed)
    }
}

/// ADR-0086 section 2, step 1 (`agora hub export`): the tables an export carries. With [`NOT_EXPORTED`] and [`SQLITE_OWN`] this names
/// every table of the schema (a test fails when one is in none of them): a table added later is emptied in an export until someone puts
/// it here. None of them holds a key: hashes (sessions, metrics tokens, the screen password), public keys, the event log, the audit
/// trail and settings.
pub const EXPORTED_TABLES: &[&str] = &[
    "events",
    "producers",
    "settings",
    "devices",
    "users",
    "grants",
    "user_devices",
    "device_endorsements",
    "device_revocations",
    "passkeys",
    "sessions",
    "session_devices",
    "audit",
    "audit_chain",
    "resyncs",
    "metrics_tokens",
    "plugins",
    "plugin_grants",
    "plugin_catalog",
    "plugin_catalog_screenshot",
    "theme_catalog",
    "user_settings",
    "user_settings_tags",
    "shared_items",
    "shared_item_refusals",
    "task_review_projects",
];

/// The tables an export empties, with why.
pub const NOT_EXPORTED: &[(&str, &str)] = &[
    (
        "clipboard_identities",
        "clipboard enrollment is approved again on an exported copy",
    ),
    (
        "clipboard_members",
        "clipboard enrollment is approved again on an exported copy",
    ),
    (
        "enrollment_codes",
        "one-time machine codes: a pending one dies with the move",
    ),
    (
        "signin_codes",
        "one-time sign-in codes: a pending one dies with the move",
    ),
    // The planner's statistics (written by `ANALYZE` or `PRAGMA optimize`, now or later). `sqlite_stat3` and `sqlite_stat4` keep
    // sample keys of every index, the indexed columns' bytes, so they would carry the emptied tables' codes; `sqlite_stat1` holds only
    // counts but nothing needs it. The importing hub's next `ANALYZE` makes them again. `sqlite_stat3`/`sqlite_stat4` exist only on a
    // build of SQLite with them.
    (
        "sqlite_stat1",
        "planner statistics: rebuilt by the next ANALYZE",
    ),
    (
        "sqlite_stat3",
        "planner samples can hold other tables' keys",
    ),
    (
        "sqlite_stat4",
        "planner samples can hold other tables' keys",
    ),
];

/// SQLite's own tables, kept as SQLite keeps them: `sqlite_sequence` holds the next AUTOINCREMENT numbers (an event position is never
/// given twice after an import). No data of the hub's.
pub const SQLITE_OWN: &[&str] = &["sqlite_sequence"];

/// Why a file is not imported ([`check_import`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportRefusal {
    /// Not a SQLite database, or damaged (its integrity check failed).
    Invalid,
    /// A SQLite database that is not an Agora hub's (none of its tables, or no schema version).
    NotAHub,
    /// A hub database from a newer Agora than this program (its schema version).
    Newer(i64),
}

/// The triggers the hub's migrations make, each on the `audit` or `audit_chain` table, as `sqlite_master` keeps their text with its white
/// space folded ([`folded`]): `audit_no_delete`, `audit_only_the_outcome` as schema versions 6, 10, 14 and 24 made it (an older hub's
/// file keeps an older one until its migration makes it again), and the chain's two of version 26. [`check_import`] takes no other trigger (t-832 F2280); a test holds this
/// list equal to every `CREATE TRIGGER` of the migrations.
const HUB_TRIGGERS: &[(&str, &str)] = &[
    (
        "audit_no_delete",
        "CREATE TRIGGER audit_no_delete BEFORE DELETE ON audit BEGIN SELECT RAISE(ABORT, 'the audit trail is append-only'); END",
    ),
    (
        "audit_only_the_outcome",
        "CREATE TRIGGER audit_only_the_outcome BEFORE UPDATE ON audit WHEN OLD.outcome != 'sent' OR NEW.id != OLD.id OR \
         NEW.at_ms != OLD.at_ms OR NEW.who != OLD.who OR NEW.action != OLD.action OR NEW.node != OLD.node BEGIN SELECT RAISE(ABORT, \
         'the audit trail is append-only'); END",
    ),
    (
        "audit_only_the_outcome",
        "CREATE TRIGGER audit_only_the_outcome BEFORE UPDATE ON audit WHEN OLD.outcome != 'sent' OR NEW.id != OLD.id OR \
         NEW.at_ms != OLD.at_ms OR NEW.who != OLD.who OR NEW.action != OLD.action OR NEW.node != OLD.node OR NEW.session != \
         OLD.session BEGIN SELECT RAISE(ABORT, 'the audit trail is append-only'); END",
    ),
    (
        "audit_only_the_outcome",
        "CREATE TRIGGER audit_only_the_outcome BEFORE UPDATE ON audit WHEN OLD.outcome != 'sent' OR NEW.id != OLD.id OR \
         NEW.at_ms != OLD.at_ms OR NEW.who != OLD.who OR NEW.action != OLD.action OR NEW.node != OLD.node OR NEW.session != \
         OLD.session OR NEW.project_id != OLD.project_id OR NEW.agent_id != OLD.agent_id OR NEW.requested_device_id != \
         OLD.requested_device_id OR (NEW.signer_verified != OLD.signer_verified AND (NEW.signer_verified != 1 OR NEW.outcome != \
         'ok' OR OLD.requested_device_id = '')) BEGIN SELECT RAISE(ABORT, 'the audit trail is append-only'); END",
    ),
    (
        "audit_only_the_outcome",
        "CREATE TRIGGER audit_only_the_outcome BEFORE UPDATE ON audit WHEN OLD.outcome != 'sent' OR NEW.id != OLD.id OR \
         NEW.at_ms != OLD.at_ms OR NEW.who != OLD.who OR NEW.action != OLD.action OR NEW.node != OLD.node OR NEW.session != \
         OLD.session OR NEW.project_id != OLD.project_id OR NEW.agent_id != OLD.agent_id OR NEW.requested_device_id != \
         OLD.requested_device_id OR NEW.forward_id != OLD.forward_id OR NEW.port != OLD.port OR (NEW.signer_verified != \
         OLD.signer_verified AND (NEW.signer_verified != 1 OR NEW.outcome != 'ok' OR OLD.requested_device_id = '')) BEGIN \
         SELECT RAISE(ABORT, 'the audit trail is append-only'); END",
    ),
    (
        "audit_chain_no_delete",
        "CREATE TRIGGER audit_chain_no_delete BEFORE DELETE ON audit_chain BEGIN SELECT RAISE(ABORT, 'the audit chain is \
         append-only'); END",
    ),
    (
        "audit_chain_no_update",
        "CREATE TRIGGER audit_chain_no_update BEFORE UPDATE ON audit_chain BEGIN SELECT RAISE(ABORT, 'the audit chain is \
         append-only'); END",
    ),
];

/// `sql` with every run of white space made one space, and none at either end.
fn folded(sql: &str) -> String {
    sql.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// F2414: the triggers that guard the audit trail and its chain, each with its table: a file of the current schema must hold each at its
/// newest text ([`check_import`]), and the hub puts back one that is missing or older when it opens ([`SqliteStore::restore_audit_guards`]).
const AUDIT_GUARDS: [(&str, &str); 4] = [
    ("audit_no_delete", "audit"),
    ("audit_only_the_outcome", "audit"),
    ("audit_chain_no_delete", "audit_chain"),
    ("audit_chain_no_update", "audit_chain"),
];

/// The newest text of trigger `name` in [`HUB_TRIGGERS`] (the list keeps each trigger's texts oldest first).
fn newest_trigger(name: &str) -> Option<&'static str> {
    HUB_TRIGGERS
        .iter()
        .rev()
        .find(|(n, _)| *n == name)
        .map(|(_, text)| *text)
}

/// The guards of [`AUDIT_GUARDS`] whose table is in `objects` (`sqlite_master`'s `type, name, tbl_name, sql`) but which are missing there
/// or not at their newest text.
fn guards_not_newest(objects: &[(String, String, String, Option<String>)]) -> Vec<&'static str> {
    let table = |t: &str| {
        objects
            .iter()
            .any(|(kind, name, _, _)| kind == "table" && name == t)
    };
    AUDIT_GUARDS
        .iter()
        .filter(|(name, on)| {
            table(on)
                && !objects.iter().any(|(kind, n, _, sql)| {
                    kind == "trigger"
                        && n == name
                        && sql.as_deref().map(folded).as_deref() == newest_trigger(name)
                })
        })
        .map(|(name, _)| *name)
        .collect()
}

/// Whether `table` is one the hub's schema has (or had in an older version it still reads): exported, emptied by an export, or
/// SQLite's own.
fn hub_table(table: &str) -> bool {
    EXPORTED_TABLES.contains(&table)
        || NOT_EXPORTED.iter().any(|(t, _)| *t == table)
        || SQLITE_OWN.contains(&table)
}

/// Whether one `sqlite_master` row is something the hub's migrations make (t-832 F2280): a plain table the hub knows, an automatic
/// index of one, or one of [`HUB_TRIGGERS`] word for word. A view, another index, trigger or table is not: a trigger planted in a file
/// would act on every write after the import, and outlive the owner's revocation.
fn hub_object(kind: &str, name: &str, table: &str, sql: Option<&str>) -> bool {
    match kind {
        "table" => {
            hub_table(name)
                && sql.is_some_and(|s| folded(s).to_ascii_uppercase().starts_with("CREATE TABLE "))
        }
        "index" => sql.is_none() && name.starts_with("sqlite_autoindex_") && hub_table(table),
        "trigger" => {
            (table == "audit" || table == "audit_chain")
                && sql.is_some_and(|s| {
                    let s = folded(s);
                    HUB_TRIGGERS.iter().any(|(n, t)| *n == name && *t == s)
                })
        }
        _ => false,
    }
}

/// ADR-0086 step 1: whether `path` can be imported by this program: a healthy SQLite database with a hub's tables and a schema version
/// this program knows or older (an older one is brought up to date by the hub's normal start), holding nothing the hub's migrations do
/// not make ([`hub_object`]: no planted trigger, view, index or table). Read only.
pub fn check_import(path: &Path) -> Result<(), ImportRefusal> {
    let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| ImportRefusal::Invalid)?;
    let check: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .map_err(|_| ImportRefusal::Invalid)?;
    if check != "ok" {
        return Err(ImportRefusal::Invalid);
    }
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .and_then(|mut q| q.query_map([], |r| r.get(0))?.collect())
        .map_err(|_| ImportRefusal::Invalid)?;
    if ["events", "producers", "settings", "devices"]
        .iter()
        .any(|t| !tables.iter().any(|n| n == t))
    {
        return Err(ImportRefusal::NotAHub);
    }
    // Only what the hub's migrations make (t-832 F2280).
    let objects: Vec<(String, String, String, Option<String>)> = conn
        .prepare("SELECT type, name, tbl_name, sql FROM sqlite_master")
        .and_then(|mut q| {
            q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                .collect()
        })
        .map_err(|_| ImportRefusal::Invalid)?;
    if !objects
        .iter()
        .all(|(kind, name, table, sql)| hub_object(kind, name, table, sql.as_deref()))
    {
        return Err(ImportRefusal::NotAHub);
    }
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(|_| ImportRefusal::Invalid)?;
    if version < 1 {
        return Err(ImportRefusal::NotAHub);
    }
    if version > SCHEMA_VERSION {
        return Err(ImportRefusal::Newer(version));
    }
    // ADR-0086 Amendment B: a file of version 26 or newer brings its audit chain, which must hold (a file edited without it, or with its
    // table removed, is taken as damaged). Rows a program without the chain wrote are allowed: the hub's start adopts them as late, and
    // `agora hub audit verify` lists them for good.
    if version >= 26 && crate::audit_chain::verify(&conn).is_err() {
        return Err(ImportRefusal::Invalid);
    }
    // F2414: no migration runs on a file of the current schema, so its guards must be there, each at its newest text (an older text, or
    // none, would leave the trail and its chain open to edits from the first write on, while the chain still verified).
    // (A missing `audit` or `audit_chain` table is already a break of the chain above.)
    if version >= 26 && !guards_not_newest(&objects).is_empty() {
        return Err(ImportRefusal::Invalid);
    }
    Ok(())
}

/// ADR-0086 step 1 (`agora hub import`, `agora hub takeover`): copies the hub database at `src` into the new file `out` as SQLite reads
/// it, its write-ahead log included (`VACUUM INTO` through a read-only connection), then checks the copy as [`check_import`] does, so
/// what is put in place is what was checked. A copy of the file alone leaves out the commits still in the log of a hub that stopped
/// without closing its database (t-832 F2270). Never over an existing file; `out` is removed again when the copy or its check fails.
pub fn copy_for_import(src: &Path, out: &Path) -> Result<(), StoreError> {
    if out.to_str().is_none() {
        return Err(StoreError("import path is not valid UTF-8".into()));
    }
    let conn = Connection::open_with_flags(src, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    vacuum_into(&conn, out)?;
    let checked = check_import(out)
        .map_err(|r| StoreError(format!("the copy is refused: {r:?}")))
        .and_then(|()| repair_producers(out));
    if checked.is_err() {
        let _ = std::fs::remove_file(out);
    }
    checked
}

/// ADR-0086 step 4 (the drill): raises each producer's numbering to at least the highest number its events hold, never lowers it. A
/// standby's copy made before `append_replica` kept the numbering could hold events past it; a hub opened on such a copy would take a
/// machine's resent numbers as new and fail on them. Never derived from the events alone: retention prunes old events, so a quiet
/// producer's highest event can be below its numbering.
fn repair_producers(path: &Path) -> Result<(), StoreError> {
    Connection::open(path)?.execute(
        "INSERT INTO producers (producer, last_seq) SELECT producer, MAX(seq) FROM events WHERE true GROUP BY producer
         ON CONFLICT(producer) DO UPDATE SET last_seq = MAX(last_seq, excluded.last_seq)",
        [],
    )?;
    Ok(())
}

/// ADR-0086 step 1: whether the hub database at `path` holds state worth keeping (an event, a person or a machine). Read only; a file
/// that cannot be read as one counts as holding state (an import does not move it aside without `--replace`).
pub fn has_state(path: &Path) -> bool {
    let Ok(conn) = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
    else {
        return true;
    };
    ["events", "users", "devices"].iter().any(|t| {
        conn.query_row(&format!("SELECT EXISTS (SELECT 1 FROM {t})"), [], |r| {
            r.get::<_, bool>(0)
        })
        .unwrap_or(true)
    })
}

impl SqliteStore {
    /// ADR-0086 section 2, step 1: the export, written at `out` (a new file in a private folder of the caller's; never over an existing
    /// one). The only input is this database, never the hub folder, so `ca.key`, `token`, `server-cert.pem` or any other file cannot
    /// enter it. A consistent snapshot ([`Self::backup_to`], `VACUUM INTO`), in which every table that is not in [`EXPORTED_TABLES`]
    /// (nor SQLite's own) is emptied with `secure_delete` on and the journal kept in memory, so the emptied rows are overwritten in the
    /// file and never written to a journal beside it; then `VACUUM`, which leaves them out of the file entirely, and [`verify`]. The
    /// copy-then-empty is the same allow-list as assembling the named tables: what is not listed leaves empty.
    pub fn export_to(&self, out: &Path) -> Result<(), StoreError> {
        self.backup_to(out)?;
        keep_exported_only(out).inspect_err(|_| remove_copy(out))
    }
}

/// ADR-0086 step 4: a read-only connection of its own to the hub's database at `path`, so a standby's reads never take the hub's
/// connection (WAL lets them run beside its writes). Each read transaction on it should be short: an open one keeps the WAL from
/// being checkpointed past it.
pub fn open_reader(path: &Path) -> Result<Connection, StoreError> {
    let conn = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(conn)
}

/// ADR-0086 step 4: [`SqliteStore::export_to`] made from `src`, a reader of the hub's database ([`open_reader`]) rather than the
/// hub's own connection, so the hub keeps working while it is made: the same allow-list, the same steps.
pub fn export_from(src: &Connection, out: &Path) -> Result<(), StoreError> {
    if out.exists() {
        return Err(StoreError(format!("{} already exists", out.display())));
    }
    vacuum_into(src, out)?;
    keep_exported_only(out).inspect_err(|_| remove_copy(out))
}

/// A copy whose export failed holds every table, the ones an export leaves out too: it never stays (agent-113's review).
fn remove_copy(out: &Path) {
    for ext in ["", "-journal", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{ext}", out.display()));
    }
}

fn vacuum_into(src: &Connection, dest: &Path) -> Result<(), StoreError> {
    let path = dest
        .to_str()
        .ok_or_else(|| StoreError("backup path is not valid UTF-8".into()))?;
    let file = agora_platform::create_private_new(dest).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            StoreError(format!("{} already exists", dest.display()))
        } else {
            io_error(e)
        }
    })?;
    drop(file);
    match src.execute("VACUUM INTO ?1", [path]) {
        Ok(_) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(dest);
            Err(StoreError::from(e))
        }
    }
}

/// The export's allow-list on a fresh copy at `out` (see [`SqliteStore::export_to`]).
fn keep_exported_only(out: &Path) -> Result<(), StoreError> {
    {
        let conn = Connection::open(out)?;
        conn.pragma_update(None, "journal_mode", "MEMORY")?;
        conn.pragma_update(None, "secure_delete", "ON")?;
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let tx = conn.unchecked_transaction()?;
        for t in tables
            .iter()
            .filter(|t| !EXPORTED_TABLES.contains(&t.as_str()) && !SQLITE_OWN.contains(&t.as_str()))
        {
            tx.execute(&format!("DELETE FROM \"{}\"", t.replace('"', "\"\"")), [])?;
        }
        tx.commit()?;
        conn.execute_batch("VACUUM")?;
    }
    verify(out)
}

/// SQLite stores integers as i64; sequence numbers beyond that are not representable and are refused.
fn to_i64(v: u64) -> Result<i64, StoreError> {
    i64::try_from(v).map_err(|_| StoreError(format!("{v} out of range")))
}

fn to_u64(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

/// When the last event of the hub database at `path` was recorded (Unix ms); `None` when it holds none or cannot be read.
pub fn last_event_ms(path: &Path) -> Option<u64> {
    open_reader(path)
        .ok()?
        .query_row(
            "SELECT at_ms FROM events ORDER BY pos DESC LIMIT 1",
            [],
            |r| r.get::<_, i64>(0),
        )
        .ok()
        .map(to_u64)
        .filter(|ms| *ms > 0)
}

/// Checks that `path` is a healthy hub database this build can read: SQLite integrity check passes and the
/// schema is not newer than ours.
pub fn verify(path: &Path) -> Result<(), StoreError> {
    let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let check: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(StoreError(format!("integrity check failed: {check}")));
    }
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if !(1..=SCHEMA_VERSION).contains(&version) {
        return Err(StoreError(format!("unsupported schema version {version}")));
    }
    Ok(())
}

/// Replaces the database at `dest` with the verified backup `from`; refused while a hub or a command has `dest` open. The old file is
/// kept next to it as `<dest>.before-restore` (`-2`, `-3`, ... when an earlier restore's is there), so a wrong restore can be undone,
/// with its write-ahead log as the same name and `-wal` when it has one (after a crash it holds the file's last commits). Returns that
/// name. New cards on the shared boards start beyond every number either database knows ([`number_floor`]).
pub fn restore(from: &Path, dest: &Path) -> Result<Option<String>, StoreError> {
    restore_with_authority(from, dest, None).map(|(kept, _)| kept)
}

/// Like [`restore`], also reporting whether the last published record names a
/// different certificate authority. This is a warning only, never a trust decision.
pub fn restore_with_authority(
    from: &Path,
    dest: &Path,
    local_fingerprint: Option<&str>,
) -> Result<(Option<String>, bool), StoreError> {
    verify(from)?;
    let alone = Alone::take(dest)?;
    let tmp = beside(dest, ".restoring");
    let _ = std::fs::remove_file(&tmp);
    if tmp.to_str().is_none() {
        return Err(StoreError("restore path is not valid UTF-8".into()));
    }
    // Materialize `from` together with its `-wal` sidecar into a standalone file before anything moves.
    let materialized =
        Connection::open_with_flags(from, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(StoreError::from)
            .and_then(|conn| vacuum_into(&conn, &tmp))
            .and_then(|()| number_floor::raise(&tmp, dest));
    if let Err(e) = materialized {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    // Read the exact snapshot about to be installed, including any WAL commits.
    // Close the reader before the move, particularly on Windows.
    let different = local_fingerprint
        .is_some_and(|local| last_published_authority(&tmp).is_some_and(|saved| saved != local));
    let placed = alone.put_in_place(&tmp, "before-restore");
    // F518611: not put in place, it is no one's.
    if placed.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    placed.map(|kept| (kept, different))
}

/// Only the hub's publications count, as in the projection. Read its stream
/// backwards using the unique (producer, seq) index. An unreadable publication
/// must not let an earlier authority stand in for the one after a takeover.
fn last_published_authority(path: &Path) -> Option<String> {
    use agora_protocol::v1::{event::Body, Event};
    use prost::Message;
    let conn = open_reader(path).ok()?;
    let mut stmt = conn
        .prepare("SELECT payload FROM events WHERE producer = ?1 ORDER BY seq DESC")
        .ok()?;
    let mut rows = stmt.query([crate::ca::RESERVED_HUB_ID]).ok()?;
    while let Some(row) = rows.next().ok()? {
        let event = Event::decode(row.get_ref(0).ok()?.as_blob().ok()?).ok()?;
        if let Some(Body::HubRecordPublished(publication)) = event.body {
            let hash = publication.record?.ca_fingerprint;
            return crate::hub_record::is_hash(&hash).then_some(hash);
        }
    }
    None
}

/// `<path><suffix>`, beside it.
fn beside(path: &Path, suffix: &str) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// The journal of [`Alone::put_in_place`], beside the database: the name the old one is kept under. It stands while the old database
/// and its log are on their way.
const MOVING: &str = ".moving";
/// The lock between processes, beside the hub's database: held shared by every open [`SqliteStore`], alone by what moves the file. The
/// system frees it when its process ends, however it ends.
const LOCK: &str = ".lock";
/// The hub's database; only its opens take the lock (a backup or an export opened by its own name leaves no lock file beside it).
const HUB_DB: &str = "hub.db";
/// How long an open waits for a move, and a move for the commands that have the database open.
const LOCK_WAIT: std::time::Duration =
    std::time::Duration::from_millis(if cfg!(test) { 50 } else { 5_000 });

/// Whether a hub's folder holds anything but the database's lock file: a restore that failed there leaves that one alone in it, and such
/// a folder is still an empty one to a takeover.
pub fn holds_anything(dir: &Path) -> std::io::Result<bool> {
    for entry in std::fs::read_dir(dir)? {
        if entry?.file_name() != *format!("{HUB_DB}{LOCK}") {
            return Ok(true);
        }
    }
    Ok(false)
}

fn io_error(e: std::io::Error) -> StoreError {
    StoreError(e.to_string())
}

fn there(path: &Path) -> Result<bool, StoreError> {
    path.try_exists().map_err(io_error)
}

/// Beside a database while a process makes it or brings it up to date alone ([`make_alone`]), so that whoever waits for it knows it is
/// that and not a restore. It says something only while the lock is held: one that a killed process left behind means nothing, and the
/// next to have the lock removes it.
const MAKING: &str = ".making";

/// Whether the [`MAKING`] marker `marker` is there. On Windows a look at the marker while its maker removes it can answer "access denied"
/// (`a_new_database_opened_by_several_at_once_is_made_once` failed so in 11 of 60 runs on WHITE): such an answer is asked again within
/// [`LOCK_WAIT`], and only one that lasts is said, as any other error is.
fn marker_there(marker: &Path) -> Result<bool, StoreError> {
    let end = std::time::Instant::now() + LOCK_WAIT;
    loop {
        match marker.try_exists() {
            Ok(there) => return Ok(there),
            Err(e)
                if e.kind() == std::io::ErrorKind::PermissionDenied
                    && std::time::Instant::now() < end =>
            {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Err(e) => return Err(io_error(e)),
        }
    }
}

/// How long an open waits for another process that makes the database or brings it up to date: a new one waits for a slow disk, an older
/// one has steps added to a history of any size.
const MAKING_WAIT: std::time::Duration = std::time::Duration::from_secs(600);
/// How long a process tries to have an older database alone to bring it up to date. An older hub that still runs on it never lets go.
const ALONE_WAIT: std::time::Duration =
    std::time::Duration::from_secs(if cfg!(test) { 2 } else { 5 });
/// The same for a new one, which nobody runs on yet: others hold it only for a look, so this is reached only when one of them hangs.
const NEW_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// Puts the database in WAL mode, which it keeps. One that was moved into its place (an update's copy, a restore, an import) is not in it
/// yet, and of several that open it at once SQLite refuses all but one, at once and whatever the busy timeout: those try again, as long
/// as that timeout is. In WAL mode already, this is the one look it always was.
fn to_wal(conn: &Connection) -> rusqlite::Result<()> {
    to_wal_within(conn, WAL_WAIT)
}

fn to_wal_within(conn: &Connection, wait: std::time::Duration) -> rusqlite::Result<()> {
    use rusqlite::ErrorCode::{DatabaseBusy, DatabaseLocked};
    let start = std::time::Instant::now();
    loop {
        match conn.pragma_update(None, "journal_mode", "WAL") {
            Err(e)
                if matches!(e.sqlite_error_code(), Some(DatabaseBusy | DatabaseLocked))
                    && start.elapsed() < wait =>
            {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            done => return done,
        }
    }
}

/// How long [`to_wal`] tries again: SQLite's busy timeout here, too.
const WAL_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// F518963: makes the database at `path`, or brings an older one up to date, with nobody else having it open: the schema's steps are not
/// one transaction, and `agora hub code` beside a hub's very first start is two processes taking them. The one that comes second finds
/// it done. An older one gets its steps in a copy that then takes its place ([`raise::in_a_copy`]); while its older hub still runs on it,
/// it is not touched and this fails, or that hub could not open it at its next start. Where no lock can be made in the folder, the
/// caller's own open takes the steps in place, as it always did.
fn make_alone(path: &Path) -> Result<(), StoreError> {
    if path.file_name() != Some(std::ffi::OsStr::new(HUB_DB)) {
        return Ok(());
    }
    let start = std::time::Instant::now();
    // Not the same for every process, or those that began together would go on meeting each other's looks.
    let pause = std::time::Duration::from_millis(15 + u64::from(std::process::id() % 17));
    let mut most = ALONE_WAIT;
    let mut older = false;
    while start.elapsed() < most {
        // Looked at under the shared lock: a restore in progress is not touched, not even by a look.
        match lock_now(path, false) {
            Ok(Some(_shared)) => {
                // Left by a killed process: with the shared lock held nobody is making, and it would pass a later restore off as an
                // update. Also where a hub runs on an older database, whose lock is the shared one: that is told apart here.
                let _ = std::fs::remove_file(beside(path, MAKING));
                // A move that was stopped is ended first, under the lock taken alone below: the database it puts back may be an older one.
                if !unsettled(path)? {
                    match behind(path) {
                        Behind::No => return Ok(()),
                        Behind::New => most = NEW_WAIT,
                        Behind::Older => {
                            most = ALONE_WAIT;
                            older = true;
                        }
                    }
                }
            }
            Ok(None) => {
                // Waited for here and not only in the caller's open: when that process dies midway, this one makes it.
                if marker_there(&beside(path, MAKING))? {
                    most = MAKING_WAIT;
                }
                std::thread::sleep(pause);
                continue;
            }
            Err(_) => return Ok(()),
        }
        match lock_now(path, true) {
            Ok(Some(lock)) => {
                let alone = Alone {
                    dest: path,
                    _lock: lock,
                };
                if unsettled(path)? {
                    alone.settle()?;
                }
                // Looked at again: another process may have made it between the two locks.
                let behind = behind(path);
                if behind == Behind::No {
                    return Ok(());
                }
                let marker = beside(path, MAKING);
                let _ = std::fs::write(&marker, b"");
                #[cfg(test)]
                tests::slow_disk(path);
                let made = if behind == Behind::Older {
                    raise::in_a_copy(&alone)
                } else {
                    Connection::open(path)
                        .map_err(StoreError::from)
                        .and_then(|conn| {
                            to_wal(&conn)?;
                            SqliteStore::init(conn).map(drop)
                        })
                };
                let _ = std::fs::remove_file(&marker);
                return made;
            }
            Ok(None) => std::thread::sleep(pause),
            Err(_) => return Ok(()),
        }
    }
    // Looked at once more: whoever held it may just have brought it up to date.
    if older && behind(path) == Behind::Older {
        return Err(StoreError(format!(
            "an older version still runs on {}; restart it with `agora down`, then `agora`, and try again",
            path.display()
        )));
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Behind {
    /// This program's schema or a newer one, or one that cannot be read: the caller's open says why.
    No,
    /// No file, or one without any table yet.
    New,
    Older,
}

/// Whether the database at `path` needs the schema's steps. Read through SQLite, never as a plain file, whose closing would drop this
/// process's own locks on it.
fn behind(path: &Path) -> Behind {
    if matches!(path.try_exists(), Ok(false)) {
        return Behind::New;
    }
    let version = || -> rusqlite::Result<i64> {
        let conn = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        // A look is not the place to bring a long write-ahead log in.
        conn.set_db_config(
            rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE,
            true,
        )?;
        conn.pragma_query_value(None, "user_version", |r| r.get(0))
    };
    match version() {
        Ok(v) if v < 1 => Behind::New,
        Ok(v) if v < SCHEMA_VERSION => Behind::Older,
        _ => Behind::No,
    }
}

/// The lock of the database at `dest`, taken within [`LOCK_WAIT`]; `None` when another process holds it the other way.
fn lock_of(dest: &Path, alone: bool) -> std::io::Result<Option<std::fs::File>> {
    lock_within(dest, alone, LOCK_WAIT)
}

/// [`lock_of`] without waiting.
fn lock_now(dest: &Path, alone: bool) -> std::io::Result<Option<std::fs::File>> {
    lock_within(dest, alone, std::time::Duration::ZERO)
}

fn lock_within(
    dest: &Path,
    alone: bool,
    wait: std::time::Duration,
) -> std::io::Result<Option<std::fs::File>> {
    use std::fs::TryLockError;
    let name = beside(Path::new(dest.file_name().unwrap_or_default()), LOCK);
    let dir = match dest.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    let file = agora_platform::open_lock_private(&dir.canonicalize()?.join(name))?;
    let end = std::time::Instant::now() + wait;
    loop {
        let taken = if alone {
            file.try_lock()
        } else {
            file.try_lock_shared()
        };
        match taken {
            Ok(()) => return Ok(Some(file)),
            Err(TryLockError::WouldBlock) if std::time::Instant::now() < end => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(e)) => return Err(e),
        }
    }
}

/// Whether a stopped move left something [`Alone::settle`] has to end before the database is opened.
fn unsettled(dest: &Path) -> Result<bool, StoreError> {
    Ok(there(&beside(dest, MOVING))? || (!there(dest)? && there(&beside(dest, "-wal"))?))
}

/// The lock an open store holds, once no stopped move is left to end. `None` for a database that is not the hub's, and where no lock
/// can be had (a folder this user cannot write in): it opens as it always did.
fn open_shared(path: &Path) -> Result<Option<std::fs::File>, StoreError> {
    if path.file_name() != Some(std::ffi::OsStr::new(HUB_DB)) {
        return Ok(None);
    }
    let start = std::time::Instant::now();
    let mut looks = 0;
    while looks < 3 {
        looks += 1;
        let marker = beside(path, MAKING);
        // Looked at before the wait too: the other process may end right after it, its marker gone when this one looks again.
        let making = marker_there(&marker)?;
        let held = match lock_of(path, false) {
            Ok(Some(held)) => Some(held),
            // F518963: not a restore: another process makes the database or brings it up to date, and this one goes on when it has.
            Ok(None) if (making || marker_there(&marker)?) && start.elapsed() < MAKING_WAIT => {
                looks -= 1;
                continue;
            }
            Ok(None) => {
                return Err(StoreError(format!(
                    "a restore or an import of {} is running; try again when it has ended",
                    path.display()
                )))
            }
            Err(_) => None,
        };
        // Looked at under the lock: no move can begin after it.
        if !unsettled(path)? {
            return Ok(held);
        }
        drop(held);
        settle(path)?;
        make_alone(path)?;
    }
    Err(StoreError(format!(
        "{} is being moved again and again",
        path.display()
    )))
}

/// Ends a restore or an import of `dest` that was stopped midway, when there is one ([`Alone::take`]).
pub fn settle(dest: &Path) -> Result<(), StoreError> {
    if unsettled(dest)? {
        Alone::take(dest)?;
    }
    Ok(())
}

/// The database at a path, with nobody else having it open: what may move it.
pub struct Alone<'a> {
    dest: &'a Path,
    _lock: std::fs::File,
}

impl<'a> Alone<'a> {
    /// Takes the database's lock alone and ends what a stopped move left; an error while a hub or a command has it open.
    pub fn take(dest: &'a Path) -> Result<Self, StoreError> {
        let lock = lock_of(dest, true).map_err(io_error)?.ok_or_else(|| {
            StoreError(format!(
                "{} is in use by a running hub or another command; stop it first",
                dest.display()
            ))
        })?;
        let alone = Self { dest, _lock: lock };
        // Left by a killed process: whoever waits for this move would take it for an update.
        let _ = std::fs::remove_file(beside(dest, MAKING));
        alone.settle()?;
        Ok(alone)
    }

    /// Puts the whole, closed database `new` in the place of the one here, which is kept beside it, its write-ahead log with it, as
    /// `<dest>.<label>` (or the first free `-2`, `-3`, ...); returns that name. A stop at any point leaves the old database in its
    /// place, or one the next [`Self::take`] or open puts back there, until `new` is in place.
    pub fn put_in_place(&self, new: &Path, label: &str) -> Result<Option<String>, StoreError> {
        self.put(new, label, &mut || {})
    }

    /// [`Self::put_in_place`], with `step` called between every two changes (for the test of what another process can do there).
    fn put(
        &self,
        new: &Path,
        label: &str,
        step: &mut dyn FnMut(),
    ) -> Result<Option<String>, StoreError> {
        // SQLite syncs no file it makes with `VACUUM INTO`.
        std::fs::OpenOptions::new()
            .write(true)
            .open(new)
            .and_then(|f| f.sync_all())
            .map_err(io_error)?;
        let moved = self.move_in(new, label, step);
        if moved.is_err() {
            self.settle()?;
        }
        moved
    }

    fn move_in(
        &self,
        new: &Path,
        label: &str,
        step: &mut dyn FnMut(),
    ) -> Result<Option<String>, StoreError> {
        let dest = self.dest;
        let journal = beside(dest, MOVING);
        // Another database than the one a raise made: there is nothing left to undo then.
        if label != raise::LABEL {
            raise::forget(dest);
        }
        let mut kept = None;
        if there(dest)? {
            let suffix = free_name(dest, &format!(".{label}"))?;
            agora_platform::write_private_durable(&journal, suffix.as_bytes()).map_err(io_error)?;
            step();
            std::fs::rename(dest, beside(dest, &suffix)).map_err(io_error)?;
            step();
            let wal = beside(dest, "-wal");
            if there(&wal)? {
                std::fs::rename(&wal, beside(dest, &format!("{suffix}-wal"))).map_err(io_error)?;
                step();
            }
            let name = dest.file_name().unwrap_or_default().to_string_lossy();
            kept = Some(format!("{name}{suffix}"));
        }
        // Only an index of the log, rebuilt from it.
        match std::fs::remove_file(beside(dest, "-shm")) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io_error(e)),
            _ => {}
        }
        // Never over a database that came meanwhile, by a program that does not know the lock.
        match agora_platform::rename_no_replace(new, dest) {
            Err(e) if e.kind() == std::io::ErrorKind::Unsupported => {
                if there(dest)? {
                    return Err(io_error(std::io::ErrorKind::AlreadyExists.into()));
                }
                std::fs::rename(new, dest).map_err(io_error)?;
            }
            moved => moved.map_err(io_error)?,
        }
        agora_platform::sync_parent_dir(dest);
        step();
        // One left here says nothing any more: the database is in place, and the next `settle` only removes it.
        let _ = std::fs::remove_file(&journal);
        Ok(kept)
    }

    /// Ends a [`Self::put_in_place`] that was stopped before the new database was in place: the old one goes back, its log first, so
    /// the hub starts with it and not with an empty one. A log with neither a database nor a journal beside it (an older version
    /// stopped there, or somebody removed the database) is set aside under a name of its own, never put beside a database: whose it is
    /// cannot be told, SQLite would read it into any, and would delete it at the next open.
    fn settle(&self) -> Result<(), StoreError> {
        let dest = self.dest;
        let journal = beside(dest, MOVING);
        let wal = beside(dest, "-wal");
        let suffix = match std::fs::read_to_string(&journal) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if !there(dest)? && there(&wal)? {
                    let aside = beside(dest, &free_name(dest, ".log-without-database")?);
                    std::fs::rename(&wal, &aside).map_err(io_error)?;
                    crate::log_line!(
                        "store: {} had no database beside it and is kept as {}",
                        wal.display(),
                        aside.display()
                    );
                }
                return Ok(());
            }
            Err(e) => return Err(io_error(e)),
        };
        if !suffix.starts_with(".before-") || suffix.contains(['/', '\\']) {
            return Err(StoreError(format!(
                "{} is not a move's journal",
                journal.display()
            )));
        }
        let kept = beside(dest, &suffix);
        let kept_wal = beside(&kept, "-wal");
        if !there(&kept)? && (!there(dest)? || there(&kept_wal)?) {
            return Err(StoreError(format!(
                "a restore or an import of {0} was stopped midway, and the database it had set aside, {1}, is not there. Put it back as {0}, \
                 and {2}, if it is there, as {3}; then remove {4}",
                dest.display(),
                kept.display(),
                kept_wal.display(),
                wal.display(),
                journal.display()
            )));
        }
        if !there(dest)? {
            if there(&kept_wal)? {
                std::fs::rename(&kept_wal, &wal).map_err(io_error)?;
            }
            std::fs::rename(&kept, dest).map_err(io_error)?;
            agora_platform::sync_parent_dir(dest);
        }
        std::fs::remove_file(&journal).map_err(io_error)
    }
}

/// `suffix`, or the first of `<suffix>-2`, `-3`, ... under which neither a file nor a log of its is beside `dest`.
fn free_name(dest: &Path, suffix: &str) -> Result<String, StoreError> {
    let mut n = 1;
    let mut name = suffix.to_string();
    while there(&beside(dest, &name))? || there(&beside(dest, &format!("{name}-wal")))? {
        n += 1;
        name = format!("{suffix}-{n}");
    }
    Ok(name)
}

/// [`Append::Divergent`] as the error every path but a node's resend gives (t-6238).
fn divergent_as_error(
    producer: &str,
    appended: Result<Append, StoreError>,
) -> Result<Append, StoreError> {
    match appended {
        Ok(Append::Divergent { seq }) => {
            Err(StoreError(format!("divergent event at {producer}/{seq}")))
        }
        other => other,
    }
}

impl EventStore for SqliteStore {
    fn append(
        &self,
        producer: &str,
        seq: u64,
        at_ms: u64,
        payload: &[u8],
    ) -> Result<Append, StoreError> {
        divergent_as_error(
            producer,
            self.append_inner(producer, seq, at_ms, payload, None, &|_| false),
        )
    }

    fn append_resync(
        &self,
        producer: &str,
        seq: u64,
        at_ms: u64,
        payload: &[u8],
        resync_at_ms: u64,
    ) -> Result<Append, StoreError> {
        divergent_as_error(
            producer,
            self.append_inner(producer, seq, at_ms, payload, Some(resync_at_ms), &|_| {
                false
            }),
        )
    }

    fn append_resent(
        &self,
        producer: &str,
        seq: u64,
        at_ms: u64,
        payload: &[u8],
        resync_at_ms: Option<u64>,
        held_is_same: &dyn Fn(&[u8]) -> bool,
    ) -> Result<Append, StoreError> {
        self.append_inner(producer, seq, at_ms, payload, resync_at_ms, held_is_same)
    }

    fn acked(&self, producer: &str) -> Result<u64, StoreError> {
        let conn = self.lock()?;
        let last: Option<i64> = conn
            .query_row(
                "SELECT last_seq FROM producers WHERE producer = ?1",
                [producer],
                |r| r.get(0),
            )
            .optional()?;
        Ok(last.map_or(0, to_u64))
    }

    fn events_after(&self, after: u64, limit: usize) -> Result<Vec<StoredEvent>, StoreError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT pos, producer, seq, at_ms, payload FROM events WHERE pos > ?1 ORDER BY pos LIMIT ?2",
        )?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = stmt.query_map(params![to_i64(after)?, limit], |r| {
            Ok(StoredEvent {
                pos: to_u64(r.get(0)?),
                producer: r.get(1)?,
                seq: to_u64(r.get(2)?),
                at_ms: to_u64(r.get(3)?),
                payload: r.get(4)?,
            })
        })?;
        rows.collect::<Result<_, _>>().map_err(Into::into)
    }

    fn replay_page(
        &self,
        after: u64,
        limit: usize,
        page: &mut ReplayPage,
    ) -> Result<(), StoreError> {
        page.clear();
        let conn = self.lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT pos, payload FROM events WHERE pos > ?1 ORDER BY pos LIMIT ?2",
        )?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut rows = stmt.query(params![to_i64(after)?, limit])?;
        while let Some(row) = rows.next()? {
            let payload = row.get_ref(1)?.as_blob().map_err(rusqlite::Error::from)?;
            page.push(to_u64(row.get(0)?), payload);
        }
        Ok(())
    }

    fn setting(&self, key: &str) -> Result<Option<Vec<u8>>, StoreError> {
        let conn = self.lock()?;
        if crate::board_cards::is_board_key(key) {
            return crate::board_cards::read(&conn, key).map_err(Into::into);
        }
        conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()
        .map_err(Into::into)
    }

    fn set_setting(&self, key: &str, value: &[u8]) -> Result<(), StoreError> {
        let mut conn = self.lock()?;
        if crate::board_cards::is_board_key(key) {
            let tx = write_tx(&mut conn)?;
            crate::board_cards::write(&tx, &self.board_writes, key, value)?;
            tx.commit()?;
            return Ok(());
        }
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn store() -> SqliteStore {
        SqliteStore::open_in_memory().expect("open")
    }

    /// A file of this name in a database's folder makes its making take [`SLOW_FOR`], longer than any other process waits for a lock.
    const SLOW: &str = "slow-disk";
    const SLOW_FOR: std::time::Duration = std::time::Duration::from_secs(ALONE_WAIT.as_secs() + 1);

    /// What [`make_alone`] does in a test where a real disk may take its time.
    pub(super) fn slow_disk(path: &Path) {
        if path.parent().is_some_and(|d| d.join(SLOW).exists()) {
            std::thread::sleep(SLOW_FOR);
        }
    }

    /// F518963: `agora hub code` beside a hub's very first start is several processes making one database; each of them opens it.
    #[test]
    fn a_new_database_opened_by_several_at_once_is_made_once() {
        let dir = std::env::temp_dir().join(format!("agora-store-first-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for round in 0..20 {
            let folder = dir.join(round.to_string());
            std::fs::create_dir(&folder).unwrap();
            let start = std::sync::Barrier::new(6);
            let failed: Vec<String> = std::thread::scope(|s| {
                let all: Vec<_> = (0..6)
                    .map(|_| {
                        s.spawn(|| {
                            start.wait();
                            SqliteStore::open(&folder.join(HUB_DB)).err()
                        })
                    })
                    .collect();
                all.into_iter()
                    .filter_map(|t| t.join().unwrap())
                    .map(|e| e.to_string())
                    .collect()
            });
            assert_eq!(failed, Vec::<String>::new(), "round {round}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The same on a slow disk: while one process makes the new database, for longer than any other waits for a lock, the others wait for
    /// it and none says that a restore is running. [`slow_disk`] stands for the disk.
    #[test]
    fn a_new_database_that_takes_long_to_make_is_waited_for() {
        let d = tmpdir("slow-disk");
        std::fs::write(d.join(SLOW), b"").unwrap();
        let path = d.join(HUB_DB);
        let start = std::sync::Barrier::new(3);
        let asked = std::time::Instant::now();
        let failed: Vec<String> = std::thread::scope(|s| {
            let all: Vec<_> = (0..3)
                .map(|_| {
                    s.spawn(|| {
                        start.wait();
                        SqliteStore::open(&path).err()
                    })
                })
                .collect();
            all.into_iter()
                .filter_map(|t| t.join().unwrap())
                .map(|e| e.to_string())
                .collect()
        });
        assert_eq!(failed, Vec::<String>::new());
        assert!(asked.elapsed() >= SLOW_FOR, "the disk was not slow");
        assert!(!beside(&path, MAKING).exists());
    }

    /// A process killed while it made the new database leaves its marker: the next start makes the database at once, and a restore is
    /// not taken for an update by those that wait for it.
    #[test]
    fn a_marker_left_beside_a_new_database_holds_nobody_up() {
        let dir = std::env::temp_dir().join(format!("agora-store-left-{}", std::process::id()));
        for begun in [false, true] {
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join(HUB_DB);
            if begun {
                std::fs::write(&path, b"").unwrap();
            }
            std::fs::write(beside(&path, MAKING), b"").unwrap();
            let asked = std::time::Instant::now();
            drop(SqliteStore::open(&path).unwrap());
            assert!(asked.elapsed() < MAKING_WAIT / 10, "{:?}", asked.elapsed());
            assert!(!beside(&path, MAKING).exists());

            std::fs::write(beside(&path, MAKING), b"").unwrap();
            let restore = Alone::take(&path).unwrap();
            let e = SqliteStore::open(&path).map(drop).unwrap_err().to_string();
            assert!(e.contains("a restore or an import of"), "{e}");
            drop(restore);
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// A marker left by a killed update beside a database an older hub runs on (it was started again by name): a newer program looks for
    /// the database alone for the short time and then says who has it, and does not wait for a maker that is not there.
    #[test]
    fn a_marker_left_beside_a_running_older_hubs_database_holds_nobody_up() {
        let d = tmpdir("left-older");
        let path = d.join(HUB_DB);
        schema_4(&path);
        std::fs::write(beside(&path, MAKING), b"").unwrap();
        let hub = lock_of(&path, false).unwrap().unwrap();
        let start = std::time::Instant::now();
        let refused = SqliteStore::open(&path).map(drop).unwrap_err().to_string();
        let took = start.elapsed();
        assert!(took >= ALONE_WAIT && took < MAKING_WAIT / 10, "{took:?}");
        assert!(!beside(&path, MAKING).exists());
        // Not touched under the hub that runs on it: that one could not open it at its next start.
        assert!(refused.contains("`agora down`, then `agora`"), "{refused}");
        assert_eq!(version_of(&path), 4);
        drop(hub);
        assert!(SqliteStore::open(&path).is_ok());
        assert_eq!(version_of(&path), SCHEMA_VERSION);
    }

    /// ADR-0189: a project's setting is found under its own key first, else under a former id's (a repository that moved); a write
    /// then goes under the own key, which wins from then on.
    #[test]
    fn a_project_setting_is_read_under_a_moved_repositorys_former_id() {
        let s = store();
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        assert_eq!(
            project_setting_key(&s, "x.", &new).unwrap(),
            format!("x.{new}")
        );
        assert_eq!(project_setting(&s, "x.", &new).unwrap(), None);
        s.set_setting(&format!("x.{old}"), b"before").unwrap();
        assert_eq!(
            project_setting_key(&s, "x.", &new).unwrap(),
            format!("x.{old}")
        );
        assert_eq!(
            project_setting(&s, "x.", &new).unwrap().as_deref(),
            Some(&b"before"[..])
        );
        s.set_setting(&format!("x.{new}"), b"after").unwrap();
        assert_eq!(
            project_setting(&s, "x.", &new).unwrap().as_deref(),
            Some(&b"after"[..])
        );
        assert_eq!(
            s.setting(&format!("x.{old}")).unwrap().as_deref(),
            Some(&b"before"[..]),
            "kept for a downgrade"
        );
        // Another project never reads it.
        assert_eq!(
            project_setting(&s, "x.", "github.com/agorawing/other#r").unwrap(),
            None
        );
    }

    #[test]
    fn applies_in_order_and_acks_contiguously() {
        let s = store();
        assert_eq!(s.acked("n1").unwrap(), 0);
        assert_eq!(
            s.append("n1", 1, 10, b"a").unwrap(),
            Append::Applied { pos: 1 }
        );
        assert_eq!(
            s.append("n1", 2, 11, b"b").unwrap(),
            Append::Applied { pos: 2 }
        );
        assert_eq!(s.acked("n1").unwrap(), 2);
    }

    #[test]
    fn duplicate_is_ignored_and_gap_is_reported() {
        let s = store();
        s.append("n1", 1, 0, b"a").unwrap();
        assert_eq!(s.append("n1", 1, 0, b"other").unwrap(), Append::Duplicate);
        assert_eq!(
            s.append("n1", 3, 0, b"c").unwrap(),
            Append::Gap { expected: 2 }
        );
        // Nothing was stored for either.
        let all = s.events_after(0, 10).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].payload, b"a");
        assert_eq!(s.acked("n1").unwrap(), 1);
    }

    #[test]
    fn producers_are_numbered_independently_and_interleave_in_the_log() {
        let s = store();
        s.append("n1", 1, 0, b"a1").unwrap();
        s.append("n2", 1, 0, b"b1").unwrap();
        s.append("n1", 2, 0, b"a2").unwrap();
        let all = s.events_after(0, 10).unwrap();
        let order: Vec<_> = all.iter().map(|e| (e.producer.as_str(), e.seq)).collect();
        assert_eq!(order, [("n1", 1), ("n2", 1), ("n1", 2)]);
        assert_eq!(s.acked("n2").unwrap(), 1);
    }

    #[test]
    fn events_after_pages_by_position() {
        let s = store();
        for i in 1..=5 {
            s.append("n", i, 0, &[i as u8]).unwrap();
        }
        let first = s.events_after(0, 2).unwrap();
        assert_eq!(first.iter().map(|e| e.pos).collect::<Vec<_>>(), [1, 2]);
        let next = s.events_after(first[1].pos, 10).unwrap();
        assert_eq!(next.iter().map(|e| e.pos).collect::<Vec<_>>(), [3, 4, 5]);
        assert!(s.events_after(5, 10).unwrap().is_empty());
    }

    #[test]
    fn a_replay_page_holds_the_same_events_as_events_after() {
        let s = store();
        // An empty payload and one longer than the others keep their own bounds.
        for (i, payload) in [&b"a"[..], b"", b"longer", b"b"].into_iter().enumerate() {
            s.append("n", i as u64 + 1, 0, payload).unwrap();
        }
        let mut page = ReplayPage::default();
        for (after, limit) in [(0, 3), (3, 3), (1, 2), (4, 3)] {
            s.replay_page(after, limit, &mut page).unwrap();
            let want = s.events_after(after, limit).unwrap();
            let want: Vec<(u64, &[u8])> = want.iter().map(|e| (e.pos, &e.payload[..])).collect();
            assert_eq!(page.iter().collect::<Vec<_>>(), want, "after {after}");
            assert_eq!(page.is_empty(), want.is_empty());
        }
    }

    #[test]
    fn survives_reopen() {
        let dir = std::env::temp_dir().join(format!("agora-hub-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.db");
        {
            let s = SqliteStore::open(&path).unwrap();
            s.append("n1", 1, 5, b"x").unwrap();
            s.set_setting("k", b"v").unwrap();
        }
        let s = SqliteStore::open(&path).unwrap();
        assert_eq!(s.acked("n1").unwrap(), 1);
        assert_eq!(s.append("n1", 1, 5, b"x").unwrap(), Append::Duplicate);
        assert_eq!(s.setting("k").unwrap().as_deref(), Some(&b"v"[..]));
        assert_eq!(s.events_after(0, 10).unwrap()[0].at_ms, 5);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_overwrite_and_missing_is_none() {
        let s = store();
        assert_eq!(s.setting("a").unwrap(), None);
        s.set_setting("a", b"1").unwrap();
        s.set_setting("a", b"2").unwrap();
        assert_eq!(s.setting("a").unwrap().as_deref(), Some(&b"2"[..]));
    }

    #[test]
    fn refuses_a_newer_schema() {
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", 99).unwrap();
        assert!(SqliteStore::init(conn).is_err());
    }

    #[test]
    fn concurrent_producers_stay_consistent() {
        let s = std::sync::Arc::new(store());
        let handles: Vec<_> = (0..4)
            .map(|p| {
                let s = s.clone();
                std::thread::spawn(move || {
                    for i in 1..=50 {
                        s.append(&format!("n{p}"), i, 0, b"x").unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(s.events_after(0, 1000).unwrap().len(), 200);
        for p in 0..4 {
            assert_eq!(s.acked(&format!("n{p}")).unwrap(), 50);
        }
    }

    /// A test's folder, removed when the test ends (some tests did not remove theirs: `agora-hub-upgrade19-*` was left on every
    /// run). Each test binds it before the stores it opens there, so they have closed by then.
    struct TmpDir(std::path::PathBuf);

    impl std::ops::Deref for TmpDir {
        type Target = std::path::PathBuf;
        fn deref(&self) -> &std::path::PathBuf {
            &self.0
        }
    }

    impl AsRef<std::path::Path> for TmpDir {
        fn as_ref(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TmpDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// t-15856: a write that waits for nobody gives the connection its wait back, also when it panics.
    #[test]
    fn a_panic_in_a_direct_write_gives_the_wait_back() {
        let store = SqliteStore::open_in_memory().unwrap();
        let waits = |conn: &Connection| -> u32 {
            conn.query_row("PRAGMA busy_timeout", [], |r| r.get(0))
                .unwrap()
        };
        let before = waits(&store.conn.lock().unwrap());
        assert!(before > 0);
        let wrote = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let conn = store.at_once().unwrap().unwrap();
            assert_eq!(waits(&conn), 0);
            panic!("a write that panics");
        }));
        assert!(wrote.is_err());
        let conn = store
            .conn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(waits(&conn), before);
    }

    fn tmpdir(name: &str) -> TmpDir {
        let d = std::env::temp_dir().join(format!("agora-hub-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        TmpDir(d)
    }

    /// Holds the database's write lock from another connection for `hold`, then commits: what another process does while it writes
    /// (the front door or the terminal client making a sign-in code, `agora hub enroll`).
    pub(crate) fn hold_write_lock(
        path: &Path,
        hold: std::time::Duration,
    ) -> std::thread::JoinHandle<()> {
        let other = Connection::open(path).unwrap();
        other
            .execute_batch(
                "BEGIN IMMEDIATE; INSERT OR REPLACE INTO settings (key, value) VALUES ('other', x'00');",
            )
            .unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(hold);
            other.execute_batch("COMMIT;").unwrap();
        })
    }

    /// #935: a node's event arriving while another process writes to the database waits for it. The append read before it wrote, in
    /// a deferred transaction, and SQLite does not wait for the write lock in a transaction that already reads: it answered "database
    /// is locked" at once, and the hub dropped the node's connection without a close (the node saw "peer closed connection without
    /// sending TLS close_notify"). The hub's own events likewise.
    #[test]
    fn writes_wait_for_another_process_writing() {
        let d = tmpdir("busy");
        let path = d.join("hub.db");
        let s = SqliteStore::open(&path).unwrap();
        s.append("n", 1, 0, b"a").unwrap();
        let hold = std::time::Duration::from_millis(300);
        let other = hold_write_lock(&path, hold);
        let r = s.append("n", 2, 0, b"b");
        other.join().unwrap();
        assert!(matches!(r, Ok(Append::Applied { .. })), "{r:?}");
        let other = hold_write_lock(&path, hold);
        let r = s.append_batch_with_setting("hub", 1, &[(0, b"h".to_vec())], Some(("k", b"v")));
        other.join().unwrap();
        assert_eq!(r.map(|p| p.len()).ok(), Some(1));
        assert_eq!(s.acked("n").unwrap(), 2);
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn backup_is_consistent_and_restore_lets_nodes_replay_the_gap() {
        let d = tmpdir("backup");
        let live = d.join("hub.db");
        let s = SqliteStore::open(&live).unwrap();
        for i in 1..=3 {
            s.append("n", i, 0, &[i as u8]).unwrap();
        }
        s.set_setting("k", b"v").unwrap();
        let backup = d.join("backup.db");
        s.backup_to(&backup).unwrap();
        let before = std::fs::read(&backup).unwrap();
        assert_eq!(
            agora_platform::read_private_file(&backup, 16 * 1024 * 1024).unwrap(),
            before
        );
        let exists = s.backup_to(&backup).unwrap_err().to_string();
        assert!(exists.contains(backup.to_str().unwrap()) && exists.contains("already exists"));
        assert_eq!(std::fs::read(&backup).unwrap(), before);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&backup).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "a backup contains private hub data");
            let link = d.join("backup-link.db");
            std::os::unix::fs::symlink(&backup, &link).unwrap();
            assert!(s.backup_to(&link).is_err(), "never follow a backup link");
            assert_eq!(std::fs::read(&backup).unwrap(), before);
            let dangling_target = d.join("missing.db");
            let dangling_link = d.join("dangling-link.db");
            std::os::unix::fs::symlink(&dangling_target, &dangling_link).unwrap();
            let refusal = s.backup_to(&dangling_link).unwrap_err().to_string();
            assert!(refusal.contains(dangling_link.to_str().unwrap()));
            assert!(!dangling_target.exists());
            assert!(std::fs::symlink_metadata(&dangling_link).is_ok());
        }
        // Writes after the backup are lost by restoring it, until the node replays them.
        for i in 4..=5 {
            s.append("n", i, 0, &[i as u8]).unwrap();
        }
        drop(s);

        restore(&backup, &live).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&live).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert!(d.join("hub.db.before-restore").exists());
        let s = SqliteStore::open(&live).unwrap();
        assert_eq!(s.acked("n").unwrap(), 3);
        assert_eq!(s.setting("k").unwrap().as_deref(), Some(&b"v"[..]));
        // The node still holds 4 and 5 and replays them from the hub's new ack.
        assert_eq!(
            s.append("n", 4, 0, &[4]).unwrap(),
            Append::Applied { pos: 4 }
        );
        assert_eq!(
            s.append("n", 5, 0, &[5]).unwrap(),
            Append::Applied { pos: 5 }
        );
        assert_eq!(s.acked("n").unwrap(), 5);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn restore_refuses_a_damaged_or_unrelated_file() {
        let d = tmpdir("badrestore");
        let live = d.join("hub.db");
        SqliteStore::open(&live)
            .unwrap()
            .set_setting("k", b"v")
            .unwrap();
        let junk = d.join("junk.db");
        std::fs::write(&junk, b"this is not a database at all, just some bytes").unwrap();
        assert!(restore(&junk, &live).is_err());
        let foreign = d.join("foreign.db");
        Connection::open(&foreign)
            .unwrap()
            .execute_batch("CREATE TABLE x (a); PRAGMA user_version = 99;")
            .unwrap();
        assert!(restore(&foreign, &live).is_err());
        // The live database is untouched.
        let s = SqliteStore::open(&live).unwrap();
        assert_eq!(s.setting("k").unwrap().as_deref(), Some(&b"v"[..]));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A database as the last release before team mode left it.
    fn schema_4(path: &Path) {
        let c = Connection::open(path).unwrap();
        c.execute_batch(
                "CREATE TABLE events (pos INTEGER PRIMARY KEY AUTOINCREMENT, producer TEXT NOT NULL, seq INTEGER NOT NULL, at_ms INTEGER NOT NULL, payload BLOB NOT NULL, UNIQUE (producer, seq));
                 CREATE TABLE producers (producer TEXT PRIMARY KEY, last_seq INTEGER NOT NULL);
                 CREATE TABLE settings (key TEXT PRIMARY KEY, value BLOB NOT NULL);
                 CREATE TABLE enrollment_codes (code_hash BLOB PRIMARY KEY, expires_ms INTEGER NOT NULL);
                 CREATE TABLE devices (serial TEXT PRIMARY KEY, node_id TEXT NOT NULL, enrolled_ms INTEGER NOT NULL, revoked_ms INTEGER);
                 CREATE TABLE signin_codes (code_hash BLOB PRIMARY KEY, expires_ms INTEGER NOT NULL);
                 CREATE TABLE sessions (token_hash BLOB PRIMARY KEY, created_ms INTEGER NOT NULL, expires_ms INTEGER NOT NULL);
                 CREATE TABLE passkeys (id TEXT PRIMARY KEY, public_key BLOB NOT NULL, sign_count INTEGER NOT NULL, created_ms INTEGER NOT NULL);
                 INSERT INTO events (producer, seq, at_ms, payload) VALUES ('n1', 1, 5, x'0a');
                 INSERT INTO settings (key, value) VALUES ('k', x'76');
                 INSERT INTO sessions (token_hash, created_ms, expires_ms) VALUES (x'aa', 1, 9999999999999);
                 PRAGMA user_version = 4;",
            )
            .unwrap();
    }

    fn version_of(path: &Path) -> i64 {
        Connection::open(path)
            .unwrap()
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap()
    }

    /// Where [`raise`] is stopped as by a kill: the test's file `stop-at` beside the database names the step.
    pub(super) fn at_step(dest: &Path, step: &str) {
        let asked = dest.with_file_name("stop-at");
        if std::fs::read_to_string(&asked).is_ok_and(|s| s == step) {
            std::fs::remove_file(&asked).unwrap();
            panic!("stopped at {step}");
        }
    }

    /// F518963: a command beside the start of a newer hub: the older database is brought up to date once.
    #[test]
    fn an_older_database_opened_by_several_at_once_is_brought_up_to_date_once() {
        let d = tmpdir("upgrade-many");
        for round in 0..10 {
            let folder = d.join(round.to_string());
            std::fs::create_dir(&folder).unwrap();
            let path = folder.join(HUB_DB);
            schema_4(&path);
            let start = std::sync::Barrier::new(6);
            let failed: Vec<String> = std::thread::scope(|s| {
                let all: Vec<_> = (0..6)
                    .map(|_| {
                        s.spawn(|| {
                            start.wait();
                            SqliteStore::open(&path).err()
                        })
                    })
                    .collect();
                all.into_iter()
                    .filter_map(|t| t.join().unwrap())
                    .map(|e| e.to_string())
                    .collect()
            });
            assert_eq!(failed, Vec::<String>::new(), "round {round}");
            assert!(!beside(&path, MAKING).exists());
        }
    }

    /// A database that was moved into its place (a restore, an update's copy) is not in WAL mode yet, and all who open it at once want to
    /// change that. SQLite does not wait for the others there.
    #[test]
    fn a_database_not_in_wal_mode_is_opened_by_many_at_once() {
        let d = tmpdir("wal-many");
        for round in 0..100 {
            let path = d.join(format!("{round}.db"));
            drop(SqliteStore::open(&path).unwrap());
            Connection::open(&path)
                .unwrap()
                .pragma_update(None, "journal_mode", "DELETE")
                .unwrap();
            let start = std::sync::Barrier::new(6);
            let failed: Vec<String> = std::thread::scope(|s| {
                let all: Vec<_> = (0..6)
                    .map(|_| {
                        s.spawn(|| {
                            start.wait();
                            SqliteStore::open(&path).err()
                        })
                    })
                    .collect();
                all.into_iter()
                    .filter_map(|t| t.join().unwrap())
                    .map(|e| e.to_string())
                    .collect()
            });
            assert_eq!(failed, Vec::<String>::new(), "round {round}");
        }
    }

    /// A database held by a reader for longer than that is an error, as before, and any other error comes at once.
    #[test]
    fn a_switch_to_wal_mode_ends_with_the_error() {
        let d = tmpdir("wal-held");
        let path = d.join("x.db");
        let holder = Connection::open(&path).unwrap();
        holder
            .execute_batch("CREATE TABLE t (a); INSERT INTO t VALUES (1); BEGIN; SELECT * FROM t;")
            .unwrap();
        let conn = Connection::open(&path).unwrap();
        conn.busy_timeout(std::time::Duration::ZERO).unwrap();
        let wait = std::time::Duration::from_millis(200);
        let start = std::time::Instant::now();
        let e = to_wal_within(&conn, wait).unwrap_err();
        assert_eq!(
            e.sqlite_error_code(),
            Some(rusqlite::ErrorCode::DatabaseBusy)
        );
        assert!(start.elapsed() >= wait);
        drop(holder);
        let start = std::time::Instant::now();
        to_wal(&conn).unwrap();
        std::fs::write(d.join("no.db"), [7u8; 4096]).unwrap();
        let e = to_wal(&Connection::open(d.join("no.db")).unwrap()).unwrap_err();
        assert_eq!(
            e.sqlite_error_code(),
            Some(rusqlite::ErrorCode::NotADatabase)
        );
        assert!(start.elapsed() < WAL_WAIT);
    }

    /// F518963: whoever meets a long update of the database waits for it, and does not call it a restore.
    #[test]
    fn an_open_waits_for_a_long_update_of_the_database() {
        let d = tmpdir("upgrade-long");
        let path = d.join(HUB_DB);
        drop(SqliteStore::open(&path).unwrap());
        let alone = lock_of(&path, true).unwrap().unwrap();
        std::fs::write(beside(&path, MAKING), b"").unwrap();
        // Longer than an open looks for the database alone and waits for its lock together.
        let long = ALONE_WAIT + LOCK_WAIT * 10;
        let updating = std::thread::spawn(move || {
            std::thread::sleep(long);
            drop(alone);
        });
        let opened = SqliteStore::open(&path);
        updating.join().unwrap();
        assert!(opened.is_ok(), "{:?}", opened.err().map(|e| e.to_string()));
        drop(opened);
        // The one a killed process left behind (here, the test's own) holds nobody up and goes with the next open.
        std::fs::write(beside(&path, MAKING), b"").unwrap();
        let start = std::time::Instant::now();
        assert!(SqliteStore::open(&path).is_ok());
        assert!(start.elapsed() < ALONE_WAIT);
        assert!(!beside(&path, MAKING).exists());
    }

    /// A hub made by the last release before team mode (schema 4) keeps working after an upgrade: its events and its owner's
    /// session survive, and what the new schemas add starts empty (ADR-0049).
    #[test]
    fn a_database_from_before_team_mode_upgrades_in_place() {
        let d = tmpdir("upgrade");
        let path = d.join("hub.db");
        schema_4(&path);
        let s = SqliteStore::open(&path).unwrap();
        let conn = s.lock().unwrap();
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let events: i64 = conn
            .query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0))
            .unwrap();
        assert_eq!(events, 1);
        // The old session names no person: the owner's, as before.
        let user: Option<String> = conn
            .query_row("SELECT user_id FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert!(user.is_none());
        // An old passkey names no person: it is the owner's, as before.
        let pk: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM passkeys WHERE user_id IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pk, 0);
        for table in ["users", "audit", "grants", "resyncs"] {
            let n: i64 = conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 0, "{table}");
        }
        drop(conn);
        assert_eq!(s.setting("k").unwrap().as_deref(), Some(&b"v"[..]));
        // And reopening an upgraded database changes nothing.
        drop(s);
        assert!(SqliteStore::open(&path).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0054: after `SnapshotRequired` the producer's next event above what the hub holds becomes its new base, in one
    /// transaction with the record of the skipped numbers. Never backwards, and the next number is an ordinary append.
    #[test]
    fn a_resync_stores_the_event_moves_the_numbering_and_records_the_skipped_range() {
        let s = store();
        for i in 1..=3 {
            s.append("n1", i, 0, &[i as u8]).unwrap();
        }
        // At or below what is held stays a duplicate, even as a resync.
        assert_eq!(
            s.append_resync("n1", 2, 0, b"x", 99).unwrap(),
            Append::Duplicate
        );
        // The next number is an ordinary append: nothing was lost.
        assert_eq!(
            s.append_resync("n1", 4, 0, b"d", 99).unwrap(),
            Append::Applied { pos: 4 }
        );
        assert!(s.resyncs().unwrap().is_empty());
        assert_eq!(
            s.append_resync("n1", 10, 7, b"j", 99).unwrap(),
            Append::Resynced {
                pos: 5,
                from_seq: 5,
                to_seq: 9
            }
        );
        assert_eq!(s.acked("n1").unwrap(), 10);
        assert_eq!(s.resyncs().unwrap(), [("n1".to_string(), 5, 9, 99)]);
        let last = s.events_after(4, 10).unwrap();
        assert_eq!((last.len(), last[0].seq, last[0].at_ms), (1, 10, 7));
        // Ordinary appends follow the normal rules from the new base.
        assert_eq!(s.append("n1", 10, 0, b"j").unwrap(), Append::Duplicate);
        assert_eq!(
            s.append("n1", 12, 0, b"l").unwrap(),
            Append::Gap { expected: 11 }
        );
        // Another producer is untouched.
        assert_eq!(s.acked("n2").unwrap(), 0);
    }

    /// The resync record and the event are one transaction: an event that cannot be stored leaves no record and no jump.
    #[test]
    fn a_resync_that_fails_to_store_its_event_records_nothing() {
        let s = store();
        s.append("n1", 1, 0, b"a").unwrap();
        // An event time SQLite cannot hold is refused before anything is written.
        assert!(s.append_resync("n1", 5, u64::MAX, b"e", 9).is_err());
        assert_eq!(s.acked("n1").unwrap(), 1);
        assert!(s.resyncs().unwrap().is_empty());
        // A failure after the event row was written (the record's own time) rolls the event and the jump back too.
        assert!(s.append_resync("n1", 5, 0, b"e", u64::MAX).is_err());
        assert_eq!(s.acked("n1").unwrap(), 1);
        assert_eq!(s.events_after(0, 10).unwrap().len(), 1);
        assert!(s.resyncs().unwrap().is_empty());
    }

    /// Takes a current database back to schema 9: the audit trail as it was before it named sessions (L16).
    fn undo_audit_sessions(conn: &Connection) {
        conn.execute_batch(
            "DROP TRIGGER audit_only_the_outcome;
             ALTER TABLE audit DROP COLUMN session;
             CREATE TRIGGER audit_only_the_outcome BEFORE UPDATE ON audit
             WHEN OLD.outcome != 'sent' OR NEW.id != OLD.id OR NEW.at_ms != OLD.at_ms OR NEW.who != OLD.who
                  OR NEW.action != OLD.action OR NEW.node != OLD.node
             BEGIN SELECT RAISE(ABORT, 'the audit trail is append-only'); END;
             PRAGMA user_version = 9;",
        )
        .unwrap();
    }

    /// L16: a schema 9 database opens with its audit rows kept, each with no session, and the session is as fixed as the rest.
    #[test]
    fn an_audit_trail_from_before_sessions_upgrades_in_place() {
        let d = tmpdir("upgrade9");
        let path = d.join("hub.db");
        {
            let s = SqliteStore::open(&path).unwrap();
            let conn = s.lock().unwrap();
            undo_audit_sessions(&conn);
            conn.execute_batch(
                "INSERT INTO audit (at_ms, who, action, node, outcome) VALUES (1, 'owner', 'AgentStop', 'n1', 'sent');",
            )
            .unwrap();
        }
        let s = SqliteStore::open(&path).unwrap();
        let rows = crate::audit::Audit::new(&s).list(0, None, 10).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].session, "");
        assert_eq!(rows[0].outcome, "sent");
        let conn = s.lock().unwrap();
        assert!(conn.execute("UPDATE audit SET session = 'x'", []).is_err());
        assert!(conn.execute("UPDATE audit SET who = 'x'", []).is_err());
        assert!(conn.execute("DELETE FROM audit", []).is_err());
        drop(conn);
        crate::audit::Audit::new(&s)
            .finish(rows[0].id, "ok")
            .unwrap();
        assert_eq!(
            crate::audit::Audit::new(&s).outcome(rows[0].id).as_deref(),
            Some("ok")
        );
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A hub database from before ADR-0054 (schema 8) opens, gains an empty `resyncs` table and keeps its events.
    #[test]
    fn a_database_from_before_resyncs_upgrades_in_place() {
        let d = tmpdir("upgrade8");
        let path = d.join("hub.db");
        {
            let s = SqliteStore::open(&path).unwrap();
            s.append("n1", 1, 5, b"a").unwrap();
            let conn = s.lock().unwrap();
            undo_audit_sessions(&conn);
            conn.execute_batch("DROP TABLE resyncs; PRAGMA user_version = 8;")
                .unwrap();
        }
        assert!(verify(&path).is_ok(), "an older database is a valid backup");
        let s = SqliteStore::open(&path).unwrap();
        assert_eq!(s.acked("n1").unwrap(), 1);
        assert!(s.resyncs().unwrap().is_empty());
        assert_eq!(
            s.append_resync("n1", 4, 0, b"d", 1).unwrap(),
            Append::Resynced {
                pos: 2,
                from_seq: 2,
                to_seq: 3
            }
        );
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0113 (schema 15), ADR-0114 (schema 16), ADR-0113 step 4 (schema 17), ADR-0114 step 4 (schema 18), then ADR-0120 (schema
    /// 19): a fresh database is at 19 with every table; one at 14 gains the theme catalog, the plugin tables, the settings table, the
    /// plugin catalog and the gallery's columns and screenshots, in that order; one at 15 keeps its catalog rows (their date and
    /// popularity empty), one at 16 its plugins too, and each gains what came after. Its events stay.
    /// ADR-0122: a schema-19 database gains the shared items' tables, empty, and keeps what it had.
    #[test]
    fn a_schema_19_database_gains_shared_items_and_task_review_tables() {
        let d = tmpdir("upgrade19");
        let path = d.join("hub.db");
        {
            let s = SqliteStore::open(&path).unwrap();
            s.append("n1", 1, 5, b"a").unwrap();
            s.lock()
                .unwrap()
                .execute_batch(
                    "DROP TABLE shared_items; DROP TABLE shared_item_refusals; \
                     DROP TABLE task_review_projects; PRAGMA user_version = 19;",
                )
                .unwrap();
        }
        let s = SqliteStore::open(&path).unwrap();
        let conn = s.lock().unwrap();
        let v: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        for t in [
            "shared_items",
            "shared_item_refusals",
            "task_review_projects",
        ] {
            let n: i64 = conn
                .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 0, "{t}");
        }
        let events: i64 = conn
            .query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0))
            .unwrap();
        assert_eq!(events, 1);
    }

    /// ADR-0203: an older store gains the table of a sign-in's devices, and keeps its sign-ins.
    #[test]
    fn a_store_from_before_keeps_its_sessions_and_gains_their_devices() {
        let d = tmpdir("upgrade29-session-devices");
        let path = d.join("hub.db");
        SqliteStore::open(&path)
            .unwrap()
            .lock()
            .unwrap()
            .execute_batch(
                "INSERT INTO sessions (token_hash, created_ms, expires_ms) VALUES (x'aa', 1, 9999999999999);
                 DROP TABLE session_devices; PRAGMA user_version = 29;",
            )
            .unwrap();
        // Opened twice: the second start changes nothing.
        for pairs in [0, 1] {
            let s = SqliteStore::open(&path).unwrap();
            let conn = s.lock().unwrap();
            let row: (i64, i64) = conn
                .query_row(
                    "SELECT (SELECT COUNT(*) FROM sessions), (SELECT COUNT(*) FROM session_devices)",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(row, (1, pairs));
            let v: i64 = conn
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            // Not raised: 0.3.100 opens files up to 29, and a failed update puts it back.
            assert_eq!(v, 29);
            conn.execute(
                "INSERT OR IGNORE INTO session_devices (token_hash, device_id) VALUES (x'aa', 'phone')",
                [],
            )
            .unwrap();
        }
    }

    #[test]
    fn package_grant_migration_keeps_legacy_values_and_existing_bindings() {
        let d = tmpdir("upgrade28-package-grants");
        let path = d.join("hub.db");
        {
            let s = SqliteStore::open(&path).unwrap();
            s.lock()
                .unwrap()
                .execute_batch(
                    "ALTER TABLE plugin_grants DROP COLUMN package_sha256;
                     INSERT INTO plugin_grants (user_id, plugin_id, version, seen, granted, set_ms)
                     VALUES ('user', 'tickets', '1.0.0', 'agents.read,links.handle', 'links.handle', 42);
                     PRAGMA user_version = 28;",
                )
                .unwrap();
        }
        let digest = "f".repeat(64);
        for expected in [None, Some(digest.as_str())] {
            let s = SqliteStore::open(&path).unwrap();
            let conn = s.lock().unwrap();
            let version: i64 = conn
                .pragma_query_value(None, "user_version", |row| row.get(0))
                .unwrap();
            assert_eq!(version, SCHEMA_VERSION);
            let legacy: (String, String, String, String, i64) = conn
                .query_row(
                    "SELECT plugin_id, version, seen, granted, set_ms FROM plugin_grants WHERE user_id = 'user'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
                )
                .unwrap();
            assert_eq!(
                legacy,
                (
                    "tickets".into(),
                    "1.0.0".into(),
                    "agents.read,links.handle".into(),
                    "links.handle".into(),
                    42
                )
            );
            let binding: Option<String> = conn
                .query_row(
                    "SELECT package_sha256 FROM plugin_grants WHERE user_id = 'user'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(binding.as_deref(), expected);
            if expected.is_none() {
                conn.execute("UPDATE plugin_grants SET package_sha256 = ?1", [&digest])
                    .unwrap();
                conn.pragma_update(None, "user_version", 28).unwrap();
            }
        }
    }

    #[test]
    fn databases_at_14_to_18_upgrade_to_the_gallery_columns() {
        let all = [
            "plugin_catalog",
            "plugin_catalog_screenshot",
            "plugin_grants",
            "plugins",
            "theme_catalog",
            "user_settings",
            "user_settings_tags",
        ];
        let tables = |s: &SqliteStore| -> Vec<String> {
            let conn = s.lock().unwrap();
            let mut st = conn
                .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name IN ('theme_catalog', 'plugins', 'plugin_grants', 'user_settings', 'user_settings_tags', 'plugin_catalog', 'plugin_catalog_screenshot') ORDER BY name")
                .unwrap();
            let names = st.query_map([], |r| r.get(0)).unwrap();
            names.collect::<Result<_, _>>().unwrap()
        };
        let version = |s: &SqliteStore| -> i64 {
            s.lock()
                .unwrap()
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap()
        };
        let count = |s: &SqliteStore, table: &str| -> i64 {
            s.lock()
                .unwrap()
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap()
        };
        let fresh = store();
        assert_eq!(version(&fresh), SCHEMA_VERSION);
        assert_eq!(tables(&fresh), all);
        // What schema 19 added, taken out first (its columns are on tables an older database has).
        let gallery = "DROP TABLE shared_items; DROP TABLE shared_item_refusals; \
                       DROP TABLE plugin_catalog_screenshot; ALTER TABLE theme_catalog DROP COLUMN added; \
                       ALTER TABLE theme_catalog DROP COLUMN popularity; ALTER TABLE plugin_catalog DROP COLUMN added; \
                       ALTER TABLE plugin_catalog DROP COLUMN popularity;";
        for (from, undo) in [
            (18, "PRAGMA user_version = 18;"),
            (14, "DROP TABLE plugin_catalog; DROP TABLE user_settings; DROP TABLE user_settings_tags; DROP TABLE plugins; DROP TABLE plugin_grants; DROP TABLE theme_catalog; PRAGMA user_version = 14;"),
            (15, "DROP TABLE plugin_catalog; DROP TABLE user_settings; DROP TABLE user_settings_tags; DROP TABLE plugins; DROP TABLE plugin_grants; PRAGMA user_version = 15;"),
            (16, "DROP TABLE plugin_catalog; DROP TABLE user_settings; DROP TABLE user_settings_tags; PRAGMA user_version = 16;"),
            (17, "DROP TABLE plugin_catalog; PRAGMA user_version = 17;"),
        ] {
            let d = tmpdir(&format!("upgrade{from}"));
            let path = d.join("hub.db");
            {
                let s = SqliteStore::open(&path).unwrap();
                s.append("n1", 1, 5, b"a").unwrap();
                let conn = s.lock().unwrap();
                conn.execute_batch(gallery).unwrap();
                conn.execute_batch(undo).unwrap();
                if from >= 15 {
                    conn.execute(
                        "INSERT INTO theme_catalog (id, name, version, author, licence, sha256, data) VALUES ('t', 'T', 1, 'a', 'MIT', 'h', '{}')",
                        [],
                    )
                    .unwrap();
                }
                if from >= 16 {
                    conn.execute(
                        "INSERT INTO plugin_grants (user_id, plugin_id, version, seen, granted, set_ms) VALUES ('u', 'p', '1.0.0', '', '', 1)",
                        [],
                    )
                    .unwrap();
                }
            }
            assert!(verify(&path).is_ok(), "an older database is a valid backup");
            let s = SqliteStore::open(&path).unwrap();
            assert_eq!(version(&s), SCHEMA_VERSION, "from {from}");
            assert_eq!(tables(&s), all, "from {from}");
            assert_eq!(s.acked("n1").unwrap(), 1);
            assert_eq!(count(&s, "theme_catalog"), i64::from(from >= 15), "from {from}");
            assert_eq!(count(&s, "plugin_grants"), i64::from(from >= 16), "from {from}");
            assert_eq!(count(&s, "user_settings"), 0, "from {from}");
            assert_eq!(count(&s, "plugin_catalog"), 0, "from {from}");
            assert_eq!(count(&s, "plugin_catalog_screenshot"), 0, "from {from}");
            if from >= 15 {
                let kept: (String, i64) = s
                    .lock()
                    .unwrap()
                    .query_row("SELECT added, popularity FROM theme_catalog", [], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })
                    .unwrap();
                assert_eq!(kept, (String::new(), 0), "from {from}");
            }
            drop(s);
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    /// ADR-0085: a schema 12 database opens, keeps its enrolled devices and gains the `first_seen_ms` column, empty.
    #[test]
    fn a_database_from_before_certificate_renewal_upgrades_in_place() {
        let d = tmpdir("upgrade12");
        let path = d.join("hub.db");
        {
            let s = SqliteStore::open(&path).unwrap();
            let conn = s.lock().unwrap();
            conn.execute_batch(
                "INSERT INTO devices (serial, node_id, enrolled_ms) VALUES ('ab', 'n1', 7);
                 ALTER TABLE devices DROP COLUMN first_seen_ms;
                 ALTER TABLE devices DROP COLUMN cert_pem;
                 ALTER TABLE devices DROP COLUMN csr_key_hash;
                 PRAGMA user_version = 12;",
            )
            .unwrap();
        }
        let s = SqliteStore::open(&path).unwrap();
        let conn = s.lock().unwrap();
        let (node, seen): (String, Option<i64>) = conn
            .query_row(
                "SELECT node_id, first_seen_ms FROM devices WHERE serial = 'ab'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((node.as_str(), seen), ("n1", None));
        drop(conn);
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Review of t-543: two processes open a schema 24 database at once (the hub and `agora hub login`). The one that comes second
    /// waits for the first's migration and finds it done; it does not add the sessions' `origin` column a second time.
    #[test]
    fn a_second_opener_waits_for_the_sessions_origin_migration_and_finds_it_done() {
        let d = tmpdir("v25-race");
        let path = d.join("hub.db");
        drop(SqliteStore::open(&path).unwrap());
        {
            let c = rusqlite::Connection::open(&path).unwrap();
            c.execute_batch("ALTER TABLE sessions DROP COLUMN origin; PRAGMA user_version = 24;")
                .unwrap();
        }
        // The first opener, mid-migration: the column added, not yet committed.
        let first = rusqlite::Connection::open(&path).unwrap();
        first
            .execute_batch(
                "BEGIN IMMEDIATE; ALTER TABLE sessions ADD COLUMN origin TEXT NOT NULL DEFAULT ''; PRAGMA user_version = 25;",
            )
            .unwrap();
        let second = {
            let path = path.clone();
            std::thread::spawn(move || SqliteStore::open(&path).map(|_| ()))
        };
        std::thread::sleep(std::time::Duration::from_millis(300));
        first.execute_batch("COMMIT;").unwrap();
        drop(first);
        second.join().unwrap().unwrap();
        let version = version_of(&path);
        // Version 25 found done, and the later ones made after it.
        assert_eq!(version, SCHEMA_VERSION);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn audit_attribution_migration_preserves_earlier_rows() {
        let d = tmpdir("audit-target-migration");
        let path = d.join("hub.db");
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE devices (first_seen_ms INTEGER, cert_pem TEXT, csr_key_hash BLOB);
             CREATE TABLE audit (id INTEGER PRIMARY KEY, at_ms INTEGER NOT NULL, who TEXT NOT NULL,
                 session TEXT NOT NULL, action TEXT NOT NULL, node TEXT NOT NULL, outcome TEXT NOT NULL);
             CREATE TRIGGER audit_only_the_outcome BEFORE UPDATE ON audit
                 WHEN OLD.outcome != 'sent' BEGIN SELECT RAISE(ABORT, 'append-only'); END;
             INSERT INTO audit VALUES (1, 10, 'owner', 'abc123', 'AgentStop', 'n1', 'ok');
             PRAGMA user_version = 13;",
        )
        .unwrap();
        drop(conn);

        let store = SqliteStore::open(&path).unwrap();
        let audit = crate::audit::Audit::new(&store);
        let rows = audit.list(0, None, 10).unwrap();
        let row = crate::audit::json_value(&rows[0]);
        assert_eq!(row["who"], "owner");
        assert_eq!(row["node"], "n1");
        assert_eq!(row["outcome"], "ok");
        for field in [
            "project_id",
            "agent_id",
            "requested_device_id",
            "signer_device_id",
            "forward_id",
        ] {
            assert_eq!(row[field], "");
        }
        assert_eq!(row["port"], 0);
        drop(store);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// An unreleased build of schema 13 left databases at `user_version = 13` without the renewal columns. Opening one adds them (and
    /// keeps the rows), so a renewal on it does not fail with "no such column".
    #[test]
    fn a_database_at_version_13_without_the_renewal_columns_gets_them_on_open() {
        let d = tmpdir("v13-missing-columns");
        let path = d.join("hub.db");
        {
            let s = SqliteStore::open(&path).unwrap();
            let conn = s.lock().unwrap();
            conn.execute_batch(
                "INSERT INTO devices (serial, node_id, enrolled_ms) VALUES ('ab', 'n1', 7);
                 ALTER TABLE devices DROP COLUMN cert_pem;
                 ALTER TABLE devices DROP COLUMN csr_key_hash;
                 PRAGMA user_version = 13;",
            )
            .unwrap();
            let v: i64 = conn
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            assert_eq!(v, 13);
        }
        let s = SqliteStore::open(&path).unwrap();
        let conn = s.lock().unwrap();
        let (node, pem, hash): (String, Option<String>, Option<Vec<u8>>) = conn
            .query_row(
                "SELECT node_id, cert_pem, csr_key_hash FROM devices WHERE serial = 'ab'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((node.as_str(), pem, hash), ("n1", None, None));
        drop(conn);
        // Opening again changes nothing.
        drop(s);
        assert!(SqliteStore::open(&path).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-6238: another event at a number already held (a stale watermark) is `Divergent` for a node's resend, which its link tells the
    /// node, and the error it always was on every other path; the log and the watermark are left as they were.
    #[test]
    fn a_divergent_resend_is_told_apart_and_other_paths_keep_their_error() {
        let store = SqliteStore::open_in_memory().unwrap();
        store.append("n", 1, 0, b"one").unwrap();
        store.append("n", 2, 0, b"two").unwrap();
        let stale = || {
            store
                .lock()
                .unwrap()
                .execute("UPDATE producers SET last_seq = 1 WHERE producer = 'n'", [])
                .unwrap()
        };
        stale();
        let before = store.events_after(0, 10).unwrap();
        assert_eq!(
            store
                .append_resent("n", 2, 0, b"other", None, &|_| false)
                .unwrap(),
            Append::Divergent { seq: 2 }
        );
        let error = store.append("n", 2, 0, b"other").unwrap_err();
        assert!(error.0.contains("divergent event at n/2"), "{error}");
        let error = store.append_resync("n", 2, 0, b"other", 5).unwrap_err();
        assert!(error.0.contains("divergent event at n/2"), "{error}");
        assert_eq!(store.events_after(0, 10).unwrap(), before);
        assert_eq!(store.acked("n").unwrap(), 1);
        // The same bytes are the same event: the watermark is repaired.
        assert_eq!(
            store
                .append_resent("n", 2, 0, b"two", None, &|_| false)
                .unwrap(),
            Append::Duplicate
        );
    }

    #[test]
    fn append_after_i64_max_resync_returns_duplicate_without_overflow() {
        let store = SqliteStore::open_in_memory().unwrap();
        let resync = store
            .append_resync("n1", i64::MAX as u64, 1000, b"a", 1000)
            .unwrap();
        assert!(matches!(resync, Append::Resynced { .. }));
        let next = store.append("n1", 1, 1001, b"b").unwrap();
        assert_eq!(next, Append::Duplicate);
    }

    // ---- ADR-0086 step 1: export and import ----

    /// Every table SQLite lists in a hub database (its own included) is classified: exported, emptied with a reason, or SQLite's own.
    #[test]
    fn every_table_is_exported_emptied_or_sqlites_own() {
        let s = SqliteStore::open_in_memory().unwrap();
        // AUTOINCREMENT and the planner's statistics make SQLite's own tables appear.
        s.append("n", 1, 0, b"a").unwrap();
        let conn = s.lock().unwrap();
        conn.execute_batch("ANALYZE").unwrap();
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for t in &tables {
            let known = EXPORTED_TABLES.contains(&t.as_str())
                || NOT_EXPORTED.iter().any(|(n, _)| n == t)
                || SQLITE_OWN.contains(&t.as_str());
            assert!(
                known,
                "table {t} is in no list: decide whether an export carries it"
            );
        }
        for t in EXPORTED_TABLES
            .iter()
            .chain(NOT_EXPORTED.iter().map(|(n, _)| n))
            // The statistics tables exist only when SQLite made them (`ANALYZE`, a build with STAT3/STAT4).
            .filter(|t| !t.starts_with("sqlite_stat"))
        {
            assert!(
                tables.iter().any(|n| n == t),
                "{t} is listed but not in the schema"
            );
        }
    }

    /// The export keeps the listed tables as they were and leaves the one-time codes out of the file entirely (their bytes too).
    #[test]
    fn an_export_keeps_the_listed_tables_and_no_byte_of_the_emptied_ones() {
        let d = tmpdir("export");
        let s = SqliteStore::open(&d.join("hub.db")).unwrap();
        for i in 1..=3 {
            s.append("n", i, 0, &[i as u8]).unwrap();
        }
        s.set_setting("k", b"v").unwrap();
        {
            let c = s.lock().unwrap();
            for t in ["enrollment_codes", "signin_codes"] {
                c.execute(
                    &format!("INSERT INTO {t} (code_hash, expires_ms) VALUES (?1, 9)"),
                    [b"MARKER-ONE-TIME-CODE-1234567890".to_vec()],
                )
                .unwrap();
            }
        }
        // The planner's samples: with STAT4 (or STAT3) in this SQLite, ANALYZE copies index keys (the codes' hashes among them)
        // into `sqlite_stat4`; review of a596cf785.
        let stat4 = {
            let c = s.lock().unwrap();
            c.execute_batch("ANALYZE").unwrap();
            let has = |t: &str| {
                c.query_row(
                    "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = ?1)",
                    [t],
                    |r| r.get::<_, bool>(0),
                )
                .unwrap()
            };
            assert!(has("sqlite_stat1"));
            has("sqlite_stat4") || has("sqlite_stat3")
        };
        let out = d.join("export.db");
        s.export_to(&out).unwrap();
        assert!(s.export_to(&out).is_err(), "never over an existing file");
        // No journal or write-ahead file is left beside it (looked at before anything opens it as a hub).
        for ext in ["-journal", "-wal"] {
            assert!(!d.join(format!("export.db{ext}")).exists(), "{ext}");
        }
        let bytes = std::fs::read(&out).unwrap();
        let has = |m: &[u8]| bytes.windows(m.len()).any(|w| w == m);
        assert!(
            !has(b"MARKER-ONE-TIME-CODE"),
            "an emptied row survived in the file"
        );
        assert!(check_import(&out).is_ok());
        let e = SqliteStore::open(&out).unwrap();
        assert_eq!(e.acked("n").unwrap(), 3);
        assert_eq!(e.setting("k").unwrap().as_deref(), Some(&b"v"[..]));
        let c = e.lock().unwrap();
        for t in ["enrollment_codes", "signin_codes", "sqlite_stat1"]
            .into_iter()
            .chain(stat4.then_some("sqlite_stat4"))
        {
            let n: i64 = c
                .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
                .unwrap_or(0);
            assert_eq!(n, 0, "{t}");
        }
        drop(c);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// An import takes a hub database of this program or an older one; refuses a newer one, another program's database and a damaged
    /// file.
    #[test]
    fn an_import_takes_a_hub_database_this_program_knows() {
        let d = tmpdir("check-import");
        let ok = d.join("ok.db");
        SqliteStore::open(&ok)
            .unwrap()
            .set_setting("k", b"v")
            .unwrap();
        assert_eq!(check_import(&ok), Ok(()));
        let junk = d.join("junk.db");
        std::fs::write(&junk, b"this is not a database at all, just some bytes").unwrap();
        assert_eq!(check_import(&junk), Err(ImportRefusal::Invalid));
        let foreign = d.join("foreign.db");
        Connection::open(&foreign)
            .unwrap()
            .execute_batch("CREATE TABLE x (a); PRAGMA user_version = 3;")
            .unwrap();
        assert_eq!(check_import(&foreign), Err(ImportRefusal::NotAHub));
        let newer = d.join("newer.db");
        SqliteStore::open(&newer).unwrap();
        Connection::open(&newer)
            .unwrap()
            .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        assert_eq!(
            check_import(&newer),
            Err(ImportRefusal::Newer(SCHEMA_VERSION + 1))
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0086 step 4 (the drill): a copy whose producers' numbering fell behind its events (a standby's copy made before
    /// `append_replica` kept it) is raised at import to the highest number each producer's events hold, and never lowered: a quiet
    /// producer whose old events retention pruned keeps its numbering.
    #[test]
    fn an_import_raises_a_numbering_behind_its_events_and_never_lowers_one() {
        let d = tmpdir("import-producers");
        let src = d.join("hub.db");
        drop(SqliteStore::open(&src).unwrap());
        {
            let conn = Connection::open(&src).unwrap();
            conn.execute_batch(
                "INSERT INTO events (producer, seq, at_ms, payload) VALUES ('n1', 1, 1, X''), ('n1', 2, 1, X''), ('n1', 3, 1, X''),
                     ('quiet', 4, 1, X''), ('fresh', 1, 1, X'');
                 INSERT INTO producers (producer, last_seq) VALUES ('n1', 1), ('quiet', 9);",
            )
            .unwrap();
        }
        let out = d.join("copy.db");
        copy_for_import(&src, &out).unwrap();
        let conn = Connection::open(&out).unwrap();
        let last = |p: &str| -> i64 {
            conn.query_row(
                "SELECT last_seq FROM producers WHERE producer = ?1",
                [p],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(last("n1"), 3, "raised to its events");
        assert_eq!(last("quiet"), 9, "never lowered");
        assert_eq!(
            last("fresh"),
            1,
            "a producer with events and no numbering gets one"
        );
        drop(conn);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-832 F2270: the copy an import puts in place is the database as SQLite reads it, its write-ahead log included; it never
    /// replaces a file, and what it refuses leaves nothing behind.
    #[test]
    fn the_copy_for_an_import_holds_the_log_and_leaves_nothing_when_refused() {
        let d = tmpdir("copy-import");
        let src = d.join("hub.db");
        let s = SqliteStore::open(&src).unwrap();
        s.set_setting("k", b"in the log").unwrap();
        // Still open: the setting is in the log, not yet in the file.
        let out = d.join("copy.db");
        copy_for_import(&src, &out).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&out).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        drop(s);
        let c = SqliteStore::open(&out).unwrap();
        assert_eq!(
            c.setting("k").unwrap().as_deref(),
            Some(b"in the log".as_slice())
        );
        drop(c);
        // Never over an existing file, which stays as it was.
        let there = d.join("there.db");
        std::fs::write(&there, b"keep").unwrap();
        assert!(copy_for_import(&src, &there).is_err());
        assert_eq!(std::fs::read(&there).unwrap(), b"keep");
        // A file that is not a hub database (or a newer one): refused, and no copy is left.
        let junk = d.join("junk.db");
        std::fs::write(&junk, b"this is not a database at all, just some bytes").unwrap();
        let foreign = d.join("foreign.db");
        Connection::open(&foreign)
            .unwrap()
            .execute_batch("CREATE TABLE x (a); PRAGMA user_version = 3;")
            .unwrap();
        for bad in [&junk, &foreign, &d.join("missing.db")] {
            let out = d.join("refused.db");
            assert!(copy_for_import(bad, &out).is_err(), "{}", bad.display());
            assert!(!out.exists(), "{}", bad.display());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-832 F2280: a trigger planted in an imported file acts on every later write and outlives the owner's revocation (one that puts
    /// a removed device back, say), which a one-time edit of the file does not. An import takes only what the hub's own migrations make:
    /// its tables, their automatic indexes and its own audit triggers, word for word; any other trigger, a view, an index or a table it
    /// does not know is refused.
    #[test]
    fn an_import_refuses_what_the_hubs_migrations_did_not_make() {
        let d = tmpdir("planted");
        let base = d.join("base.db");
        SqliteStore::open(&base)
            .unwrap()
            .set_setting("k", b"v")
            .unwrap();
        // The hub's own database, its audit triggers included, is taken.
        assert_eq!(check_import(&base), Ok(()));
        let planted = [
            (
                "a trigger that puts a removed device back",
                "CREATE TRIGGER keep AFTER DELETE ON devices BEGIN INSERT INTO devices SELECT OLD.*; END;",
            ),
            (
                "the audit trigger's name with another body",
                "DROP TRIGGER audit_no_delete; CREATE TRIGGER audit_no_delete BEFORE DELETE ON audit BEGIN SELECT 1; END;",
            ),
            (
                "an audit trigger's body on another table",
                "CREATE TRIGGER audit_no_delete_2 BEFORE DELETE ON devices BEGIN SELECT RAISE(ABORT, 'the audit trail is append-only'); END;",
            ),
            ("a view", "CREATE VIEW v AS SELECT * FROM devices;"),
            ("an index", "CREATE INDEX i ON settings (value);"),
            ("a table", "CREATE TABLE extra (a);"),
        ];
        for (case, sql) in planted {
            let f = d.join("planted.db");
            let _ = std::fs::remove_file(&f);
            std::fs::copy(&base, &f).unwrap();
            Connection::open(&f).unwrap().execute_batch(sql).unwrap();
            assert_eq!(check_import(&f), Err(ImportRefusal::NotAHub), "{case}");
            let out = d.join("copy.db");
            assert!(copy_for_import(&f, &out).is_err(), "{case}");
            assert!(!out.exists(), "{case}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// F2414 (agent-182's audit of the chain): a file of the current schema runs no migration, so an import refuses one whose audit
    /// guards are gone or at an older text; the hub's own open puts them back with a linked row saying so, and a standby's copy never
    /// does (it opens its store without a hub).
    #[test]
    fn audit_guards_are_required_on_import_and_put_back_only_by_the_hub() {
        let d = tmpdir("guards");
        let base = d.join("base.db");
        {
            let s = SqliteStore::open(&base).unwrap();
            let a = crate::audit::Audit::new(&s);
            a.record(1, "owner", "AgentStart", "n1", "sent").unwrap();
        }
        assert_eq!(check_import(&base), Ok(()));
        let oldest_outcome = HUB_TRIGGERS
            .iter()
            .find(|(n, _)| *n == "audit_only_the_outcome")
            .map(|(_, t)| *t)
            .unwrap();
        let unguard = "DROP TRIGGER audit_no_delete; DROP TRIGGER audit_only_the_outcome; \
                       DROP TRIGGER audit_chain_no_delete; DROP TRIGGER audit_chain_no_update;";
        let older = format!("DROP TRIGGER audit_only_the_outcome; {oldest_outcome};");
        let edited = |name: &str, sql: &str| {
            let f = d.join(name);
            let _ = std::fs::remove_file(&f);
            std::fs::copy(&base, &f).unwrap();
            Connection::open(&f).unwrap().execute_batch(sql).unwrap();
            f
        };
        for (case, sql) in [
            ("no guards", unguard),
            ("an older outcome guard", older.as_str()),
        ] {
            let f = edited("edited.db", sql);
            assert_eq!(check_import(&f), Err(ImportRefusal::Invalid), "{case}");
        }
        let guards = |f: &std::path::Path| -> Vec<(String, String)> {
            Connection::open(f)
                .unwrap()
                .prepare("SELECT name, sql FROM sqlite_master WHERE type = 'trigger' ORDER BY name")
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, folded(&r.get::<_, String>(1)?))))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };
        let newest: Vec<(String, String)> = {
            let mut all: Vec<(String, String)> = AUDIT_GUARDS
                .iter()
                .map(|(n, _)| ((*n).to_string(), newest_trigger(n).unwrap().to_string()))
                .collect();
            all.sort();
            all
        };
        // A standby's copy (`standby.db`, opened as the standby opens it) is left as it is.
        let standby = d.join("standby");
        std::fs::create_dir_all(&standby).unwrap();
        let copy_file = standby.join(crate::standby_copy::COPY_FILE);
        std::fs::copy(edited("for-standby.db", unguard), &copy_file).unwrap();
        drop(
            crate::standby_copy::Copy::open(
                &standby,
                Box::new(|a: &std::path::Path, b: &std::path::Path| std::fs::rename(a, b)),
            )
            .unwrap(),
        );
        assert!(
            guards(&copy_file).is_empty(),
            "a standby's copy was changed"
        );
        // The hub's own open puts each back at its newest text, says so in linked rows, and then refuses the edits again.
        for (case, sql) in [
            ("no guards", unguard),
            ("an older outcome guard", older.as_str()),
        ] {
            let f = edited("hub.db", sql);
            let hub = crate::hub::Hub::open_at(SqliteStore::open(&f).unwrap(), 5_000).unwrap();
            drop(hub);
            assert_eq!(guards(&f), newest, "{case}");
            let conn = Connection::open(&f).unwrap();
            let restored: Vec<String> = conn
                .prepare("SELECT action FROM audit WHERE action LIKE 'hub.audit_guard_restored%' ORDER BY id")
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            let want: Vec<String> = if case == "no guards" {
                AUDIT_GUARDS
                    .iter()
                    .map(|(n, _)| format!("hub.audit_guard_restored[trigger={n}]"))
                    .collect()
            } else {
                vec!["hub.audit_guard_restored[trigger=audit_only_the_outcome]".to_string()]
            };
            assert_eq!(restored, want, "{case}");
            assert!(
                conn.execute_batch("DELETE FROM audit WHERE id = 1")
                    .is_err(),
                "{case}"
            );
            assert!(
                conn.execute_batch("DELETE FROM audit_chain WHERE seq = 1")
                    .is_err(),
                "{case}"
            );
            assert!(
                conn.execute_batch("UPDATE audit SET session = 'x' WHERE id = 1")
                    .is_err(),
                "{case}"
            );
            assert!(crate::audit_chain::verify(&conn).is_ok(), "{case}");
            drop(conn);
            assert_eq!(check_import(&f), Ok(()), "{case}");
            // Once back, opening again changes nothing.
            let s = SqliteStore::open(&f).unwrap();
            assert!(s.restore_audit_guards(6_000).unwrap().is_empty(), "{case}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// [`HUB_TRIGGERS`] is every trigger the migrations make, word for word: a trigger added or changed in a migration without it would
    /// make every hub's own file refused on import.
    #[test]
    fn the_import_trigger_list_is_every_trigger_the_migrations_make() {
        let source = include_str!("store.rs");
        // The migrations come before the list itself.
        let migrations = &source[..source.find("const HUB_TRIGGERS").unwrap()];
        let mut made: Vec<String> = Vec::new();
        // Version 26 makes the audit chain's table and triggers from `crate::audit_chain::CREATE`.
        for text in [migrations, crate::audit_chain::CREATE] {
            let mut rest = text;
            while let Some(at) = rest.find("CREATE TRIGGER ") {
                let tail = &rest[at..];
                let end = tail.find("END;").unwrap() + "END".len();
                made.push(folded(&tail[..end]));
                rest = &tail[end..];
            }
        }
        let listed: Vec<String> = HUB_TRIGGERS.iter().map(|(_, t)| folded(t)).collect();
        assert_eq!(made, listed);
        for (name, text) in HUB_TRIGGERS {
            assert!(
                text.starts_with(&format!("CREATE TRIGGER {name} ")),
                "{name}"
            );
        }
        // And a new hub's file holds exactly the newest of each.
        let s = SqliteStore::open_in_memory().unwrap();
        let conn = s.lock().unwrap();
        let got: Vec<(String, String)> = conn
            .prepare("SELECT name, sql FROM sqlite_master WHERE type = 'trigger' ORDER BY name")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, folded(&r.get::<_, String>(1)?))))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let newest = |name: &str| {
            HUB_TRIGGERS
                .iter()
                .rev()
                .find(|(n, _)| *n == name)
                .map(|(n, t)| ((*n).to_string(), (*t).to_string()))
                .unwrap()
        };
        assert_eq!(
            got,
            vec![
                newest("audit_chain_no_delete"),
                newest("audit_chain_no_update"),
                newest("audit_no_delete"),
                newest("audit_only_the_outcome")
            ]
        );
    }

    #[test]
    fn restore_preserves_uncheckpointed_wal_commits_on_undo_f2772() {
        let dir = std::env::temp_dir().join(format!("agora-store-f2772-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let backup = dir.join("backup.db");
        let live = dir.join("hub.db");
        {
            let s = SqliteStore::open(&backup).unwrap();
            s.set_setting("k", b"from-backup").unwrap();
        }
        let live_store = SqliteStore::open(&live).unwrap();
        live_store.set_setting("k", b"v1").unwrap();
        live_store.set_setting("k", b"v2-in-wal").unwrap();
        let crashed_dir = dir.join("crashed");
        std::fs::create_dir_all(&crashed_dir).unwrap();
        let crashed_db = crashed_dir.join("hub.db");
        std::fs::copy(&live, &crashed_db).unwrap();
        std::fs::copy(dir.join("hub.db-wal"), crashed_dir.join("hub.db-wal")).unwrap();
        drop(live_store);

        restore(&backup, &crashed_db).unwrap();
        let before = crashed_dir.join("hub.db.before-restore");
        assert!(crashed_dir.join("hub.db.before-restore-wal").exists());
        restore(&before, &crashed_db).unwrap();
        let undone = SqliteStore::open(&crashed_db).unwrap();
        assert_eq!(
            undone.setting("k").unwrap().as_deref(),
            Some(b"v2-in-wal".as_slice())
        );
        drop(undone);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A hub folder as a hub killed at work leaves it: its last commit (`k` = `last`) is only in the write-ahead log.
    fn killed_hub(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("agora-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("live")).unwrap();
        let live = dir.join("live/hub.db");
        let store = SqliteStore::open(&live).unwrap();
        store.set_setting("k", b"first").unwrap();
        store
            .lock()
            .unwrap()
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
            .unwrap();
        store.set_setting("k", b"last").unwrap();
        for f in ["hub.db", "hub.db-wal"] {
            std::fs::copy(dir.join("live").join(f), dir.join(f)).unwrap();
        }
        drop(store);
        let backup = dir.join("backup.db");
        let b = SqliteStore::open(&backup).unwrap();
        b.set_setting("k", b"backup").unwrap();
        (dir.clone(), dir.join("hub.db"))
    }

    fn kept_values(dir: &Path) -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                n.starts_with("hub.db.before-") && !n.ends_with("-wal") && !n.ends_with("-shm")
            })
            .filter_map(|e| SqliteStore::open(&e.path()).ok()?.setting("k").ok()?)
            .map(|v| String::from_utf8_lossy(&v).into_owned())
            .collect();
        out.sort();
        out
    }

    /// F518040: an older version's restore stopped between the database's move and its log's, then run again: the log with the last
    /// commits is kept under a name of its own, and beside no database, for whose it is cannot be told.
    #[test]
    fn a_log_without_a_database_is_kept_and_read_into_none() {
        let (dir, db) = killed_hub("f518040");
        let kept = dir.join("hub.db.before-restore");
        std::fs::rename(&db, &kept).unwrap();
        // Another database, kept later: the log is not its.
        let other = dir.join("hub.db.before-import-20261222");
        std::fs::copy(dir.join("backup.db"), &other).unwrap();
        restore(&dir.join("backup.db"), &db).unwrap();
        assert_eq!(kept_values(&dir), ["backup", "first"]);
        let now = SqliteStore::open(&db).unwrap().setting("k").unwrap();
        assert_eq!(now.as_deref(), Some(b"backup".as_slice()));
        // The person who knows whose it is has everything.
        let log = dir.join("hub.db.log-without-database");
        std::fs::rename(&log, dir.join("hub.db.before-restore-wal")).unwrap();
        let whole = SqliteStore::open(&kept).unwrap().setting("k").unwrap();
        assert_eq!(whole.as_deref(), Some(b"last".as_slice()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-13124: another process that opens the database between any two steps of a restore gets an error and changes nothing.
    #[test]
    fn an_open_in_the_middle_of_a_restore_waits_and_changes_nothing() {
        let (dir, db) = killed_hub("t13124-open");
        let names = || {
            let mut v: Vec<_> = std::fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            v.sort();
            v
        };
        let new = dir.join("hub.db.restoring");
        std::fs::copy(dir.join("backup.db"), &new).unwrap();
        let alone = Alone::take(&db).unwrap();
        let mut steps = 0;
        let kept = alone
            .put(&new, "before-restore", &mut || {
                let before = names();
                assert!(SqliteStore::open(&db).is_err());
                assert!(Alone::take(&db).is_err());
                assert_eq!(names(), before);
                steps += 1;
            })
            .unwrap();
        assert_eq!((steps, kept.as_deref()), (4, Some("hub.db.before-restore")));
        drop(alone);
        let now = SqliteStore::open(&db).unwrap().setting("k").unwrap();
        assert_eq!(now.as_deref(), Some(b"backup".as_slice()));
        assert_eq!(kept_values(&dir), ["last"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-13124: no restore while a hub or a command has the database open.
    #[test]
    fn a_restore_is_refused_while_the_database_is_open() {
        let (dir, db) = killed_hub("t13124-busy");
        let open = SqliteStore::open(&db).unwrap();
        let second = SqliteStore::open(&db).unwrap();
        let refused = restore(&dir.join("backup.db"), &db).unwrap_err();
        assert!(refused.0.contains("in use"), "{refused}");
        assert_eq!(
            open.setting("k").unwrap().as_deref(),
            Some(b"last".as_slice())
        );
        drop((open, second));
        restore(&dir.join("backup.db"), &db).unwrap();
        assert_eq!(kept_values(&dir), ["last"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-13124: the checkpoint thread, whose last pass comes after the store is gone, keeps the database from being moved until then.
    #[test]
    fn a_restore_is_refused_while_the_checkpoint_thread_has_the_database_open() {
        let (dir, db) = killed_hub("t13124-thread");
        let store = SqliteStore::open(&db).unwrap();
        let thread = store.checkpoint_in_background(&db).unwrap();
        drop(store);
        let refused = restore(&dir.join("backup.db"), &db).unwrap_err();
        assert!(refused.0.contains("in use"), "{refused}");
        drop(thread);
        restore(&dir.join("backup.db"), &db).unwrap();
        assert_eq!(kept_values(&dir), ["last"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-13124: a failed restore into an empty folder leaves only the lock file, and the folder still counts as an empty one.
    #[test]
    fn a_folder_with_only_the_lock_file_holds_nothing() {
        let (dir, _) = killed_hub("t13124-empty");
        let empty = dir.join("empty");
        std::fs::create_dir(&empty).unwrap();
        assert!(!holds_anything(&empty).unwrap());
        drop(Alone::take(&empty.join("hub.db")).unwrap());
        assert!(empty.join("hub.db.lock").exists() && !holds_anything(&empty).unwrap());
        std::fs::write(empty.join("hub.db.moving"), b"x").unwrap();
        assert!(holds_anything(&empty).unwrap() && holds_anything(&dir.join("none")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-13124: a stopped move whose kept file a person moved is told by the files' names, and nothing is changed.
    #[test]
    fn a_stopped_move_without_its_kept_file_names_the_files() {
        for by_hand in [false, true] {
            let (dir, db) = killed_hub(&format!("t13124-gone-{by_hand}"));
            let at = |n: &str| dir.join(n);
            std::fs::write(at("hub.db.moving"), ".before-restore").unwrap();
            std::fs::rename(at("hub.db-wal"), at("hub.db.before-restore-wal")).unwrap();
            if !by_hand {
                std::fs::rename(&db, at("elsewhere.db")).unwrap();
            }
            let e = SqliteStore::open(&db).err().unwrap().to_string();
            assert!(
                e.contains("hub.db.before-restore") && e.contains("hub.db.moving"),
                "{e}"
            );
            assert!(at("hub.db.moving").exists() && at("hub.db.before-restore-wal").exists());
            assert_eq!(db.exists(), by_hand);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// F518041: a second restore does not take the place of what the first one kept.
    #[test]
    fn a_second_restore_keeps_what_the_first_one_replaced() {
        let (dir, db) = killed_hub("f518041");
        restore(&dir.join("backup.db"), &db).unwrap();
        restore(&dir.join("backup.db"), &db).unwrap();
        assert_eq!(kept_values(&dir), ["backup", "last"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F518040: wherever a restore stops before the new database is in place, the next open finds the old one, its last commit with it.
    #[test]
    fn a_restore_stopped_at_any_point_leaves_the_old_database_whole() {
        for stop in 0..4 {
            let (dir, db) = killed_hub(&format!("f518040-{stop}"));
            let at = |n: &str| dir.join(n);
            std::fs::write(at("hub.db.moving"), ".before-restore").unwrap();
            if stop > 0 {
                std::fs::rename(&db, at("hub.db.before-restore")).unwrap();
            }
            if stop > 1 {
                std::fs::rename(at("hub.db-wal"), at("hub.db.before-restore-wal")).unwrap();
            }
            if stop > 2 {
                // Stopped again while it was put back.
                std::fs::rename(at("hub.db.before-restore-wal"), at("hub.db-wal")).unwrap();
            }
            let now = SqliteStore::open(&db).unwrap().setting("k").unwrap();
            assert_eq!(now.as_deref(), Some(b"last".as_slice()), "stop {stop}");
            assert!(!at("hub.db.moving").exists() && kept_values(&dir).is_empty());
            let _ = std::fs::remove_dir_all(&dir);
        }
        // Stopped after the new one is in place: that one stays, and the old one is kept whole.
        let (dir, db) = killed_hub("f518040-done");
        restore(&dir.join("backup.db"), &db).unwrap();
        std::fs::write(dir.join("hub.db.moving"), ".before-restore").unwrap();
        let now = SqliteStore::open(&db).unwrap().setting("k").unwrap();
        assert_eq!(now.as_deref(), Some(b"backup".as_slice()));
        assert_eq!(kept_values(&dir), ["last"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
