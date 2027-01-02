//! ADR-0039 Amendment E: the store side of recovering one damaged shared board. The owner downloads the saved board exactly as the
//! hub keeps it ([`export`], never parsed), then starts the project's board afresh ([`reset`]): the record is set aside, never
//! deleted, together with at most [`KEPT_COPIES`] earlier ones of the same project, and its audit row is written in the same
//! transaction. Whether a board is damaged, and who may ask, is decided by the caller (the hub's command).
//!
//! Each set-aside copy is a settings row of its own, holding the record's bytes as they were: `settings` is fed to a standby whole,
//! split between rows only, so no row may be bigger than the board record the hub already keeps (agent-193's review).

// Wired to `CommandRequest.board_recover` in t-2319 step E2.
#![allow(dead_code)]

use rusqlite::params;
use sha2::{Digest, Sha256};

use crate::store::{write_tx, SqliteStore, StoreError};

/// Most bytes one EXPORT answer carries: a frame holds at most 1 MiB.
pub(crate) const CHUNK_BYTES: usize = 512 * 1024;
/// Set-aside copies kept per project; a reset beyond them removes the oldest.
pub(crate) const KEPT_COPIES: usize = 3;
/// Hex digits of the record's SHA-256 named in the reset's audit row.
const AUDIT_HASH_DIGITS: usize = 12;
/// Digits of the time in a set-aside copy's key, zero-padded so the keys sort by time (`u64::MAX` has 20).
const AT_DIGITS: usize = 20;

/// The saved board of `project`, as the hub keeps it.
fn board_key(project: &str) -> String {
    format!("board.{project}")
}

/// What every set-aside copy key of `project` begins with. Not under `board.`, so nothing that reads boards ever takes a copy for one.
fn set_aside_prefix(project: &str) -> String {
    format!("board-set-aside.{project}.")
}

/// One set-aside copy of `project`, set aside at `at_ms`.
fn set_aside_key(project: &str, at_ms: u64) -> String {
    format!("{}{at_ms:0AT_DIGITS$}", set_aside_prefix(project))
}

/// Why a recovery step did nothing.
#[derive(Debug)]
pub(crate) enum RecoverError {
    /// The project has no saved board, or (decided by the hub) one that reads (`board.recover_not_needed`).
    NotNeeded,
    /// The record's SHA-256 is not the one the owner exported (`board.recover_mismatch`).
    Mismatch,
    /// EXPORT from past the record's end (`protocol.invalid_message`, field `offset`).
    Offset,
    Store(StoreError),
}

impl From<StoreError> for RecoverError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

impl From<rusqlite::Error> for RecoverError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Store(e.into())
    }
}

/// One EXPORT answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Chunk {
    pub(crate) total_bytes: u64,
    /// Of the whole record, lowercase hex.
    pub(crate) sha256: String,
    pub(crate) chunk: Vec<u8>,
    /// Where the next chunk starts; 0 when this one ends the record.
    pub(crate) next_offset: u64,
}

/// What a RESET did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SetAside {
    /// Set-aside copies of this project's board the hub keeps now, this one included.
    pub(crate) kept_copies: u32,
    pub(crate) set_aside_at_ms: u64,
}

/// Who asked, for the audit row.
pub(crate) struct Asker<'a> {
    pub(crate) who: &'a str,
    pub(crate) session: &'a str,
}

/// The SHA-256 of `bytes`, lowercase hex.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The chunk of `project`'s saved board from `offset`: at most [`CHUNK_BYTES`], with the whole record's length and hash. Reads the
/// bytes as kept and never parses them. An empty record answers one empty chunk at offset 0. Each chunk reads and hashes the whole
/// record again (the record may have changed between chunks, and the hash then says so): a few MiB at most, as boards are today.
pub(crate) fn export(
    store: &SqliteStore,
    project: &str,
    offset: u64,
) -> Result<Chunk, RecoverError> {
    let bytes: Vec<u8> = {
        let conn = store.lock()?;
        // t-3461: the record as the hub wrote it, its cards put back.
        crate::board_cards::read(&conn, &board_key(project))?.ok_or(RecoverError::NotNeeded)?
    };
    let total = bytes.len();
    let start = usize::try_from(offset)
        .ok()
        .filter(|&o| o < total || (o == 0 && total == 0))
        .ok_or(RecoverError::Offset)?;
    let end = total.min(start + CHUNK_BYTES);
    Ok(Chunk {
        total_bytes: total as u64,
        sha256: sha256_hex(&bytes),
        chunk: bytes[start..end].to_vec(),
        next_offset: if end < total { end as u64 } else { 0 },
    })
}

/// The keys of `project`'s set-aside copies with their times, oldest first. A key of another project that begins the same way
/// (`p` and `p.x`) is told apart by its suffix, which must be exactly [`AT_DIGITS`] digits.
fn copy_keys(conn: &rusqlite::Connection, project: &str) -> rusqlite::Result<Vec<(String, u64)>> {
    let prefix = set_aside_prefix(project);
    // Every key that begins with `prefix` sorts at or after it and before the same text with its last character ('.') raised.
    let end = format!("{}/", &prefix[..prefix.len() - 1]);
    let mut st =
        conn.prepare("SELECT key FROM settings WHERE key >= ?1 AND key < ?2 ORDER BY key")?;
    let keys = st.query_map([&prefix, &end], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for key in keys {
        let key = key?;
        let at = key
            .strip_prefix(&prefix)
            .filter(|s| s.len() == AT_DIGITS && s.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|s| s.parse::<u64>().ok());
        if let Some(at) = at {
            out.push((key, at));
        }
    }
    Ok(out)
}

/// Sets `project`'s saved board aside and removes it, so the project's next board use starts empty, in one write transaction with
/// its audit row `BoardRecoverReset[project=…,sha256=…]`. Refused, changing nothing, when there is no record or its SHA-256 is not
/// `expected_sha256` (a stale click, or another window that changed it). At most [`KEPT_COPIES`] copies stay; the oldest go. A copy
/// set aside in the same millisecond as a kept one (or earlier, by a clock set back) takes the next free time after the newest.
pub(crate) fn reset(
    store: &SqliteStore,
    project: &str,
    expected_sha256: &str,
    at_ms: u64,
    asker: &Asker<'_>,
) -> Result<SetAside, RecoverError> {
    let key = board_key(project);
    let mut conn = store.lock()?;
    let tx = write_tx(&mut conn)?;
    let bytes: Vec<u8> = crate::board_cards::read(&tx, &key)?.ok_or(RecoverError::NotNeeded)?;
    let sha256 = sha256_hex(&bytes);
    if sha256 != expected_sha256 {
        return Err(RecoverError::Mismatch);
    }
    let kept = copy_keys(&tx, project)?;
    let at = match kept.last() {
        Some(&(_, newest)) if newest >= at_ms => newest
            .checked_add(1)
            .ok_or_else(|| RecoverError::Store(StoreError("set-aside time out of range".into())))?,
        _ => at_ms,
    };
    tx.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)",
        params![set_aside_key(project, at), bytes],
    )?;
    let drop = (kept.len() + 1).saturating_sub(KEPT_COPIES);
    for (old, _) in &kept[..drop] {
        tx.execute("DELETE FROM settings WHERE key = ?1", [old])?;
    }
    crate::board_cards::remove(&tx, store.board_writes(), &key)?;
    let action = format!(
        "BoardRecoverReset[project={},sha256={}]",
        param_project(project),
        &sha256[..AUDIT_HASH_DIGITS]
    );
    insert_audit(&tx, asker, &action, project, "ok", at_ms)?;
    tx.commit()?;
    Ok(SetAside {
        kept_copies: (kept.len() + 1 - drop) as u32,
        set_aside_at_ms: at,
    })
}

/// The audit row of an EXPORT from offset 0, `BoardRecoverExport[project=…,bytes=…]`, with its outcome (`ok` or the refusal's code).
pub(crate) fn audit_export(
    store: &SqliteStore,
    asker: &Asker<'_>,
    project: &str,
    bytes: u64,
    outcome: &str,
    at_ms: u64,
) -> Result<(), StoreError> {
    let action = format!(
        "BoardRecoverExport[project={},bytes={bytes}]",
        param_project(project)
    );
    audit_row(store, asker, &action, project, outcome, at_ms)
}

/// The audit row of a RESET that was refused (its code as the outcome); an accepted one is written by [`reset`] itself.
pub(crate) fn audit_refused_reset(
    store: &SqliteStore,
    asker: &Asker<'_>,
    project: &str,
    outcome: &str,
    at_ms: u64,
) -> Result<(), StoreError> {
    let action = format!("BoardRecoverReset[project={}]", param_project(project));
    audit_row(store, asker, &action, project, outcome, at_ms)
}

fn audit_row(
    store: &SqliteStore,
    asker: &Asker<'_>,
    action: &str,
    project: &str,
    outcome: &str,
    at_ms: u64,
) -> Result<(), StoreError> {
    let mut conn = store.lock()?;
    let tx = write_tx(&mut conn)?;
    insert_audit(&tx, asker, action, project, outcome, at_ms)?;
    tx.commit()?;
    Ok(())
}

/// One linked audit row (the chain covers it like any other).
fn insert_audit(
    tx: &rusqlite::Transaction<'_>,
    asker: &Asker<'_>,
    action: &str,
    project: &str,
    outcome: &str,
    at_ms: u64,
) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO audit (at_ms, who, session, action, node, outcome, project_id)
         VALUES (?1, ?2, ?3, ?4, '', ?5, ?6)",
        params![
            i64::try_from(at_ms).unwrap_or(i64::MAX),
            asker.who,
            asker.session,
            action,
            outcome,
            column_project(project)
        ],
    )?;
    crate::audit_chain::link_new_row(tx, tx.last_insert_rowid())
}

/// The project in the audit row's column: empty for one too long or holding a control character, as the audit's other id columns.
fn column_project(project: &str) -> &str {
    const MAX_ID_BYTES: usize = 256;
    if project.len() > MAX_ID_BYTES || project.chars().any(char::is_control) {
        return "";
    }
    project
}

/// The project as a parameter of the action (`[project=…,…]`): also empty when it holds a character that would end or split the
/// parameters (`,` `=` `[` `]`), so one id can never read as another parameter (agent-193's review).
fn param_project(project: &str) -> &str {
    let id = column_project(project);
    if id.contains([',', '=', '[', ']']) {
        return "";
    }
    id
}

/// The project's set-aside copies, oldest first, as `(set_aside_at_ms, bytes)`; empty when there are none. For tests and a later
/// repair tool; never sent to a window.
pub(crate) fn set_aside_copies(
    store: &SqliteStore,
    project: &str,
) -> Result<Vec<(u64, Vec<u8>)>, RecoverError> {
    let conn = store.lock()?;
    let mut out = Vec::new();
    for (key, at) in copy_keys(&conn, project)? {
        let bytes: Vec<u8> =
            conn.query_row("SELECT value FROM settings WHERE key = ?1", [&key], |r| {
                r.get(0)
            })?;
        out.push((at, bytes));
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::store::EventStore;

    const OWNER: Asker<'static> = Asker {
        who: "owner",
        session: "s-1",
    };

    fn audit(store: &SqliteStore) -> Vec<(String, String, String)> {
        let conn = store.lock().unwrap();
        let mut st = conn
            .prepare("SELECT action, outcome, project_id FROM audit ORDER BY id")
            .unwrap();
        let rows = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    }

    #[test]
    fn export_gives_the_exact_bytes_in_chunks_with_the_whole_records_hash() {
        let store = SqliteStore::open_in_memory().unwrap();
        // Not a board at all: export never parses what it reads.
        let record: Vec<u8> = (0..CHUNK_BYTES * 2 + 7).map(|i| (i % 251) as u8).collect();
        store.set_setting("board.p", &record).unwrap();
        let mut joined = Vec::new();
        let mut offset = 0;
        loop {
            let chunk = export(&store, "p", offset).unwrap();
            assert_eq!(chunk.total_bytes, record.len() as u64);
            assert_eq!(chunk.sha256, sha256_hex(&record));
            assert!(chunk.chunk.len() <= CHUNK_BYTES);
            joined.extend_from_slice(&chunk.chunk);
            if chunk.next_offset == 0 {
                break;
            }
            offset = chunk.next_offset;
        }
        assert_eq!(joined, record);
        assert!(matches!(
            export(&store, "p", record.len() as u64),
            Err(RecoverError::Offset)
        ));
        assert!(matches!(
            export(&store, "q", 0),
            Err(RecoverError::NotNeeded)
        ));
        assert_eq!(store.setting("board.p").unwrap(), Some(record));

        store.set_setting("board.e", b"").unwrap();
        let empty = export(&store, "e", 0).unwrap();
        assert_eq!((empty.total_bytes, empty.next_offset), (0, 0));
        assert!(matches!(export(&store, "e", 1), Err(RecoverError::Offset)));
    }

    #[test]
    fn a_damaged_header_reads_as_damaged_and_is_exported_and_set_aside() {
        // t-3461 (agora-ac N2): a board kept by card whose header no longer goes together with its cards.
        let store = SqliteStore::open_in_memory().unwrap();
        let record = br#"{"next":3,"tasks":[{"id":"t-1"},{"id":"t-2"}],"through":0}"#;
        store.set_setting("board.p", record).unwrap();
        let mut header = crate::board_cards::HEADER_MARK.to_vec();
        header.extend_from_slice(b"{\"next\":3,\"tasks\":[{\"id\"");
        store
            .lock()
            .unwrap()
            .execute(
                "UPDATE settings SET value = ?1 WHERE key = 'board.p'",
                [&header],
            )
            .unwrap();
        let read = store.setting("board.p").unwrap().unwrap();
        assert_eq!(read, header);
        assert!(serde_json::from_slice::<serde_json::Value>(&read).is_err());
        let chunk = export(&store, "p", 0).unwrap();
        assert_eq!(chunk.chunk, header);
        assert_eq!(chunk.sha256, sha256_hex(&header));
        reset(&store, "p", &sha256_hex(&header), 7, &OWNER).unwrap();
        assert_eq!(store.setting("board.p").unwrap(), None);
        assert_eq!(set_aside_copies(&store, "p").unwrap(), vec![(7, header)]);
        let left: i64 = store
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM settings WHERE key GLOB 'board-card.*'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0, "the cards go with the header");
    }

    #[test]
    fn reset_with_a_wrong_hash_changes_nothing() {
        let store = SqliteStore::open_in_memory().unwrap();
        store.set_setting("board.p", b"{damaged").unwrap();
        let before = audit(&store).len();
        assert!(matches!(
            reset(&store, "p", &sha256_hex(b"other"), 5, &OWNER),
            Err(RecoverError::Mismatch)
        ));
        assert!(matches!(
            reset(&store, "q", &sha256_hex(b"{damaged"), 5, &OWNER),
            Err(RecoverError::NotNeeded)
        ));
        assert_eq!(
            store.setting("board.p").unwrap().as_deref(),
            Some(&b"{damaged"[..])
        );
        assert!(set_aside_copies(&store, "p").unwrap().is_empty());
        assert_eq!(audit(&store).len(), before);
    }

    #[test]
    fn reset_sets_the_record_aside_keeps_three_and_leaves_the_rest_alone() {
        let store = SqliteStore::open_in_memory().unwrap();
        store
            .set_setting("board.other", b"{\"healthy\":1}")
            .unwrap();
        store.set_setting("board-merged.p-old", b"1").unwrap();
        // Another project whose name begins like this one's: its copies are its own.
        store.set_setting("board.p.x", b"{px").unwrap();
        reset(&store, "p.x", &sha256_hex(b"{px"), 1, &OWNER).unwrap();
        for (n, at) in [(1u8, 10u64), (2, 20), (3, 30), (4, 40)] {
            let record = vec![b'{', n];
            store.set_setting("board.p", &record).unwrap();
            let done = reset(&store, "p", &sha256_hex(&record), at, &OWNER).unwrap();
            assert_eq!(done.set_aside_at_ms, at);
            assert_eq!(done.kept_copies, u32::from(n.min(3)));
            assert_eq!(
                store.setting("board.p").unwrap(),
                None,
                "the next use starts empty"
            );
        }
        let copies = set_aside_copies(&store, "p").unwrap();
        assert_eq!(
            copies,
            vec![
                (20, vec![b'{', 2]),
                (30, vec![b'{', 3]),
                (40, vec![b'{', 4])
            ],
            "a fourth reset keeps three, oldest gone"
        );
        assert_eq!(
            set_aside_copies(&store, "p.x").unwrap(),
            vec![(1, b"{px".to_vec())]
        );
        assert_eq!(
            store.setting("board.other").unwrap().as_deref(),
            Some(&b"{\"healthy\":1}"[..])
        );
        assert_eq!(
            store.setting("board-merged.p-old").unwrap().as_deref(),
            Some(&b"1"[..])
        );
        let rows = audit(&store);
        assert_eq!(rows.len(), 5);
        assert_eq!(
            rows[4],
            (
                format!(
                    "BoardRecoverReset[project=p,sha256={}]",
                    &sha256_hex(&[b'{', 4])[..12]
                ),
                "ok".into(),
                "p".into()
            )
        );
        crate::audit_chain::verify(&store.lock().unwrap()).unwrap();
    }

    #[test]
    fn a_reset_in_the_same_millisecond_or_after_a_clock_step_back_keeps_both() {
        let store = SqliteStore::open_in_memory().unwrap();
        for (record, at, expected) in [(&b"{a"[..], 50, 50), (b"{b", 50, 51), (b"{c", 7, 52)] {
            store.set_setting("board.p", record).unwrap();
            let done = reset(&store, "p", &sha256_hex(record), at, &OWNER).unwrap();
            assert_eq!(done.set_aside_at_ms, expected);
        }
        assert_eq!(
            set_aside_copies(&store, "p").unwrap(),
            vec![
                (50, b"{a".to_vec()),
                (51, b"{b".to_vec()),
                (52, b"{c".to_vec())
            ]
        );
    }

    /// agent-193's review: `settings` goes to a standby whole, split between rows only, so each set-aside copy is a row no bigger than
    /// the record it was (three of them in one row could pass the frame limit and stop the feed).
    #[test]
    fn each_copy_replicates_as_a_row_no_bigger_than_its_record() {
        use prost::Message;
        let store = SqliteStore::open_in_memory().unwrap();
        let record = vec![b'x'; 400 * 1024];
        for at in [1, 2, 3] {
            store.set_setting("board.p", &record).unwrap();
            reset(&store, "p", &sha256_hex(&record), at, &OWNER).unwrap();
        }
        let table = crate::replica::read_table(&store.lock().unwrap(), "settings").unwrap();
        let copies: Vec<_> = table
            .rows
            .iter()
            .filter(|r| r.encoded_len() > record.len())
            .collect();
        assert_eq!(copies.len(), 3);
        for row in copies {
            assert!(
                row.encoded_len() < record.len() + 256,
                "{}",
                row.encoded_len()
            );
        }
    }

    #[test]
    fn export_and_refusal_rows_carry_their_outcome_and_no_forged_parameter() {
        let store = SqliteStore::open_in_memory().unwrap();
        audit_export(&store, &OWNER, "p", 42, "ok", 1).unwrap();
        audit_refused_reset(&store, &OWNER, "p", "board.recover_mismatch", 2).unwrap();
        audit_export(&store, &OWNER, "bad\nid", 0, "board.recover_not_needed", 3).unwrap();
        audit_export(
            &store,
            &OWNER,
            "x,bytes=0",
            9,
            "board.recover_not_needed",
            4,
        )
        .unwrap();
        let rows = audit(&store);
        assert_eq!(
            rows[0],
            (
                "BoardRecoverExport[project=p,bytes=42]".into(),
                "ok".into(),
                "p".into()
            )
        );
        assert_eq!(
            rows[1],
            (
                "BoardRecoverReset[project=p]".into(),
                "board.recover_mismatch".into(),
                "p".into()
            )
        );
        assert_eq!(rows[2].0, "BoardRecoverExport[project=,bytes=0]");
        assert_eq!(rows[2].2, "");
        assert_eq!(rows[3].0, "BoardRecoverExport[project=,bytes=9]");
        assert_eq!(rows[3].2, "x,bytes=0", "the column holds the id as asked");
        crate::audit_chain::verify(&store.lock().unwrap()).unwrap();
    }
}
