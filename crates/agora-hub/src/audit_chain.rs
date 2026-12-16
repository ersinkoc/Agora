//! ADR-0086 Amendment B (open question 7): the audit hash chain. Every audit row, and the one change a row may have later (its outcome
//! leaving `sent`), is a link in one chain kept in the append-only table `audit_chain`, each link the SHA-256 of the link before it and of
//! what it covers. The chain moves with the hub's file (an export, an import and a takeover copy the whole database), so the takeover's
//! own audit row links to the last row of the hub before: the chain runs across the epoch, and a hub that kept writing after it was taken
//! over shows a fork at the first link the two files do not share.
//!
//! What it proves, and what not (`docs/security/threat-model.md` T108): the chain has no key. Whoever can write the file can rebuild the
//! whole chain after an edit, and it verifies again. What it does catch is an edit made without rebuilding the chain (a row or a link
//! changed, removed or put in), and, once a head (`seq`, `hash`) has been seen elsewhere (in a copy, a backup, a standby, a report), any
//! rewrite of what came before it: [`contains`] answers whether that head is still on the chain.
//!
//! The format, version 1 (domain `agora-audit-chain-v1`), with `F(x) = len(x) ":" x` over UTF-8 bytes and integers in decimal:
//! - a row link: `SHA-256(domain NUL prev F(seq) F("row") F(late) F(id) F(at_ms) F(who) F(session) F(action) F(node) F(outcome)
//!   F(project_id) F(agent_id) F(requested_device_id) F(signer_verified) F(forward_id) F(port))`;
//! - an outcome link: `SHA-256(domain NUL prev F(seq) F("outcome") F(late) F(id) F(outcome) F(signer_verified))`;
//!
//! where `prev` is the 32 bytes of the link before (32 zero bytes for the first), `late` and `signer_verified` are `0` or `1`, and
//! `outcome` and `signer_verified` are the values the link stores (the row's as they were when it was linked). A row link covers every
//! column of `audit` ([`COVERED`]; a test fails when a column is added, which needs version 2). `late` marks a link added for a row or a
//! change that a program without the chain wrote (an older Agora on the same file during an update): the next writer with the chain
//! links such rows before its own, and the hub links such outcome changes when it starts.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

/// The domain every link's hash starts with.
pub const DOMAIN: &[u8] = b"agora-audit-chain-v1\0";

/// The columns of `audit` a row link covers, in the order it covers them: every column of the table.
pub const COVERED: &[&str] = &[
    "id",
    "at_ms",
    "who",
    "session",
    "action",
    "node",
    "outcome",
    "project_id",
    "agent_id",
    "requested_device_id",
    "signer_verified",
    "forward_id",
    "port",
];

/// The table and its triggers (schema version 26).
pub(crate) const CREATE: &str = "CREATE TABLE audit_chain (
     seq             INTEGER PRIMARY KEY,
     audit_id        INTEGER NOT NULL,
     kind            TEXT NOT NULL CHECK(kind IN ('row', 'outcome')),
     late            INTEGER NOT NULL CHECK(late IN (0, 1)),
     outcome         TEXT NOT NULL,
     signer_verified INTEGER NOT NULL CHECK(signer_verified IN (0, 1)),
     hash            BLOB NOT NULL CHECK(length(hash) = 32)
 );
 CREATE TRIGGER audit_chain_no_delete BEFORE DELETE ON audit_chain
 BEGIN SELECT RAISE(ABORT, 'the audit chain is append-only'); END;
 CREATE TRIGGER audit_chain_no_update BEFORE UPDATE ON audit_chain
 BEGIN SELECT RAISE(ABORT, 'the audit chain is append-only'); END;";

/// One audit row as a row link covers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: i64,
    pub at_ms: i64,
    pub who: String,
    pub session: String,
    pub action: String,
    pub node: String,
    pub outcome: String,
    pub project_id: String,
    pub agent_id: String,
    pub requested_device_id: String,
    pub signer_verified: bool,
    pub forward_id: String,
    pub port: i64,
}

const ROW_COLUMNS: &str =
    "id, at_ms, who, session, action, node, outcome, project_id, agent_id, requested_device_id, \
                           signer_verified, forward_id, port";

/// A 0-or-1 column as a bool; any other value is an error (read as a bool, 2 would pass as `true`).
fn flag(r: &rusqlite::Row<'_>, at: usize) -> rusqlite::Result<bool> {
    match r.get::<_, i64>(at)? {
        0 => Ok(false),
        1 => Ok(true),
        v => Err(rusqlite::Error::IntegralValueOutOfRange(at, v)),
    }
}

fn row_from(r: &rusqlite::Row<'_>, at: usize) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(at)?,
        at_ms: r.get(at + 1)?,
        who: r.get(at + 2)?,
        session: r.get(at + 3)?,
        action: r.get(at + 4)?,
        node: r.get(at + 5)?,
        outcome: r.get(at + 6)?,
        project_id: r.get(at + 7)?,
        agent_id: r.get(at + 8)?,
        requested_device_id: r.get(at + 9)?,
        signer_verified: flag(r, at + 10)?,
        forward_id: r.get(at + 11)?,
        port: r.get(at + 12)?,
    })
}

struct Hasher(Sha256);

impl Hasher {
    fn new(prev: &[u8; 32], seq: i64, kind: &str, late: bool) -> Self {
        let mut h = Self(Sha256::new());
        h.0.update(DOMAIN);
        h.0.update(prev);
        h.field(seq.to_string().as_bytes());
        h.field(kind.as_bytes());
        h.flag(late);
        h
    }
    fn field(&mut self, x: &[u8]) {
        self.0.update(format!("{}:", x.len()).as_bytes());
        self.0.update(x);
    }
    fn flag(&mut self, b: bool) {
        self.field(if b { b"1" } else { b"0" });
    }
    fn done(self) -> [u8; 32] {
        self.0.finalize().into()
    }
}

/// A row link's hash: the row's columns, with the outcome and signer the link stores.
pub fn row_hash(
    prev: &[u8; 32],
    seq: i64,
    late: bool,
    r: &Row,
    outcome: &str,
    signer_verified: bool,
) -> [u8; 32] {
    let mut h = Hasher::new(prev, seq, "row", late);
    h.field(r.id.to_string().as_bytes());
    h.field(r.at_ms.to_string().as_bytes());
    for s in [&r.who, &r.session, &r.action, &r.node] {
        h.field(s.as_bytes());
    }
    h.field(outcome.as_bytes());
    for s in [&r.project_id, &r.agent_id, &r.requested_device_id] {
        h.field(s.as_bytes());
    }
    h.flag(signer_verified);
    h.field(r.forward_id.as_bytes());
    h.field(r.port.to_string().as_bytes());
    h.done()
}

/// An outcome link's hash.
pub fn outcome_hash(
    prev: &[u8; 32],
    seq: i64,
    late: bool,
    id: i64,
    outcome: &str,
    signer_verified: bool,
) -> [u8; 32] {
    let mut h = Hasher::new(prev, seq, "outcome", late);
    h.field(id.to_string().as_bytes());
    h.field(outcome.as_bytes());
    h.flag(signer_verified);
    h.done()
}

fn hash_of(v: Vec<u8>) -> [u8; 32] {
    let mut out = [0u8; 32];
    if v.len() == 32 {
        out.copy_from_slice(&v);
    }
    out
}

/// The last link: its number and hash, `(0, zeros)` for an empty chain.
fn head(conn: &Connection) -> rusqlite::Result<(i64, [u8; 32])> {
    Ok(conn
        .prepare_cached("SELECT seq, hash FROM audit_chain ORDER BY seq DESC LIMIT 1")?
        .query_row([], |r| Ok((r.get::<_, i64>(0)?, hash_of(r.get(1)?))))
        .optional()?
        .unwrap_or((0, [0u8; 32])))
}

fn read_row(conn: &Connection, id: i64) -> rusqlite::Result<Row> {
    conn.prepare_cached(&format!("SELECT {ROW_COLUMNS} FROM audit WHERE id = ?1"))?
        .query_row([id], |r| row_from(r, 0))
}

#[allow(clippy::too_many_arguments)] // one link's columns, written in one statement
fn insert(
    conn: &Connection,
    seq: i64,
    id: i64,
    kind: &str,
    late: bool,
    outcome: &str,
    signer: bool,
    hash: &[u8; 32],
) -> rusqlite::Result<()> {
    conn.prepare_cached(
        "INSERT INTO audit_chain (seq, audit_id, kind, late, outcome, signer_verified, hash) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?
    .execute(params![seq, id, kind, late, outcome, signer, hash.as_slice()])?;
    Ok(())
}

/// Links the row `id` as it is stored now. In the write transaction that wrote it.
fn link_row(conn: &Connection, id: i64, late: bool) -> rusqlite::Result<()> {
    let r = read_row(conn, id)?;
    let (seq, prev) = head(conn)?;
    let seq = seq + 1;
    let hash = row_hash(&prev, seq, late, &r, &r.outcome, r.signer_verified);
    insert(
        conn,
        seq,
        id,
        "row",
        late,
        &r.outcome,
        r.signer_verified,
        &hash,
    )
}

/// Links a new row: first, as late, every row after the last one linked that a program without the chain wrote, then `id`. Call it in
/// the write transaction (`BEGIN IMMEDIATE`) that inserted `id`, after the insert.
pub(crate) fn link_new_row(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    for older in unlinked_rows(conn)?.into_iter().filter(|o| *o != id) {
        link_row(conn, older, true)?;
    }
    link_row(conn, id, false)
}

/// Links the change of row `id`'s outcome, as it is stored now. In the write transaction that changed it.
pub(crate) fn link_outcome(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    link_outcome_as(conn, id, false)
}

fn link_outcome_as(conn: &Connection, id: i64, late: bool) -> rusqlite::Result<()> {
    let (outcome, signer): (String, bool) = conn
        .prepare_cached("SELECT outcome, signer_verified FROM audit WHERE id = ?1")?
        .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let (seq, prev) = head(conn)?;
    let seq = seq + 1;
    let hash = outcome_hash(&prev, seq, late, id, &outcome, signer);
    insert(conn, seq, id, "outcome", late, &outcome, signer, &hash)
}

/// The rows after the last one with a row link, in order: written by a program without the chain.
fn unlinked_rows(conn: &Connection) -> rusqlite::Result<Vec<i64>> {
    let last: i64 = conn
        .prepare_cached(
            "SELECT audit_id FROM audit_chain WHERE kind = 'row' ORDER BY seq DESC LIMIT 1",
        )?
        .query_row([], |r| r.get(0))
        .optional()?
        .unwrap_or(0);
    let mut st = conn.prepare_cached("SELECT id FROM audit WHERE id > ?1 ORDER BY id")?;
    let ids = st.query_map([last], |r| r.get(0))?;
    ids.collect()
}

/// Schema version 26: links every row there is, in order, as it is stored (a row still `sent` gets its outcome link when it ends). In
/// the migration's write transaction.
pub(crate) fn link_all(conn: &Connection) -> rusqlite::Result<usize> {
    let ids = unlinked_rows(conn)?;
    for id in &ids {
        link_row(conn, *id, false)?;
    }
    Ok(ids.len())
}

/// At the hub's start: links, as late, every row a program without the chain wrote and every outcome it changed (a row linked while
/// `sent` that is no longer, with no outcome link). Returns how many links it added.
pub(crate) fn link_late(conn: &mut Connection) -> rusqlite::Result<usize> {
    let tx = crate::store::write_tx(conn)?;
    let mut added = 0;
    for id in unlinked_rows(&tx)? {
        link_row(&tx, id, true)?;
        added += 1;
    }
    let settled: Vec<i64> = {
        let mut ended = std::collections::HashSet::new();
        let mut st = tx.prepare("SELECT audit_id FROM audit_chain WHERE kind = 'outcome'")?;
        for id in st.query_map([], |r| r.get::<_, i64>(0))? {
            ended.insert(id?);
        }
        let mut st = tx.prepare(
            "SELECT c.audit_id FROM audit_chain c JOIN audit a ON a.id = c.audit_id
             WHERE c.kind = 'row' AND c.outcome = 'sent' AND a.outcome != 'sent' ORDER BY c.seq",
        )?;
        let ids = st.query_map([], |r| r.get::<_, i64>(0))?;
        ids.filter(|id| id.as_ref().map_or(true, |id| !ended.contains(id)))
            .collect::<rusqlite::Result<_>>()?
    };
    for id in settled {
        link_outcome_as(&tx, id, true)?;
        added += 1;
    }
    tx.commit()?;
    Ok(added)
}

/// What [`verify`] found on a whole chain.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    /// How many links, and the last one (`None` for an empty chain).
    pub links: i64,
    pub head: Option<(i64, [u8; 32])>,
    /// Links added late for what a program without the chain wrote, and the rows they adopted (each row once, oldest first): kept on
    /// the chain for good, so an adoption is always shown again.
    pub late: i64,
    pub late_rows: Vec<i64>,
    /// Rows after the last linked one (written by a program without the chain; the hub links them when it next starts).
    pub unlinked: Vec<i64>,
    /// Rows whose outcome left `sent` without an outcome link (the same; linked at the next start).
    pub settled_unlinked: Vec<i64>,
}

/// Where and why a chain does not hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Break {
    /// The file has no chain: a hub database older than schema version 26 (its hub makes the chain when it next starts).
    NoChain,
    /// The file could not be opened or read (missing, locked, damaged, not a hub's): nothing was checked.
    Io,
    /// A file at schema version 26 or newer has no `audit_chain` table: it was removed.
    ChainMissing,
    /// F2413: the file has the chain but its `audit` table is gone, or its columns are not exactly [`COVERED`] (one renamed, removed or
    /// added: an added one would be outside every link): the trail was removed or changed, not unreadable.
    TrailReshaped,
    /// Link `seq` cannot be read as a link (a column of the wrong type, a flag other than 0 or 1).
    Malformed { seq: i64 },
    /// Link `seq` is not the one after the link before it (a number skipped or repeated).
    Order { seq: i64 },
    /// Link `seq` does not hash to what it holds: it, its row, or a link before it was changed.
    Hash { seq: i64, audit_id: i64 },
    /// Link `seq` names a row that is not there.
    MissingRow { seq: i64, audit_id: i64 },
    /// Link `seq` links a row twice, out of order, or an outcome that cannot follow (no row link while `sent`, or a second one).
    Sequence { seq: i64, audit_id: i64 },
    /// Row `audit_id` is not what its last link says (changed after it was linked).
    Changed { audit_id: i64 },
    /// Row `audit_id`, before the last linked row, has no link (put in, or its link removed).
    Unlinked { audit_id: i64 },
}

/// F2401 (agent-182's replication audit): the first link numbered `first` or after that does not follow the chain this file holds, or
/// `None` when every one does. Each must be numbered one after the link before it (a gap is a mismatch, never a skip) and hash over that
/// link's hash and what it names, as [`verify`] computes it; the link before `first` is the seed (zeros for an empty chain), so a
/// standby checks only the links a feed just added, never the whole chain. A row link hashes the outcome and signer it stores, never
/// the row's present ones, so a legitimate later outcome (its own outcome link) never reads as a mismatch. A row link whose row is
/// missing is a mismatch.
pub(crate) fn first_not_following(conn: &Connection, first: i64) -> rusqlite::Result<Option<i64>> {
    let mut prev = if first <= 1 {
        [0u8; 32]
    } else {
        match conn
            .prepare_cached("SELECT hash FROM audit_chain WHERE seq = ?1")?
            .query_row([first - 1], |r| r.get::<_, Vec<u8>>(0))
            .optional()?
        {
            Some(h) => hash_of(h),
            None => return Ok(Some(first)),
        }
    };
    let mut st = conn.prepare(
        "SELECT seq, audit_id, kind, late, outcome, signer_verified, hash FROM audit_chain WHERE seq >= ?1 ORDER BY seq",
    )?;
    let mut rows = st.query([first])?;
    let mut want = first;
    while let Some(r) = rows.next()? {
        let seq: i64 = r.get(0)?;
        if seq != want {
            return Ok(Some(want));
        }
        let audit_id: i64 = r.get(1)?;
        let kind: String = r.get(2)?;
        let late = flag(r, 3)?;
        let outcome: String = r.get(4)?;
        let signer = flag(r, 5)?;
        let hash = hash_of(r.get(6)?);
        let expect = match kind.as_str() {
            "row" => match read_row(conn, audit_id).optional()? {
                Some(row) => row_hash(&prev, seq, late, &row, &outcome, signer),
                None => return Ok(Some(seq)),
            },
            "outcome" => outcome_hash(&prev, seq, late, audit_id, &outcome, signer),
            _ => return Ok(Some(seq)),
        };
        if expect != hash {
            return Ok(Some(seq));
        }
        prev = hash;
        want += 1;
    }
    Ok(None)
}

/// Checks the whole chain of the database open on `conn` (read only is enough), in one read transaction, link by link in order, and
/// every row against its links.
pub fn verify(conn: &Connection) -> Result<Report, Break> {
    let (has, version): (i64, i64) = conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'audit_chain'),
                    (SELECT user_version FROM pragma_user_version)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| Break::Io)?;
    if has == 0 {
        return Err(if version >= 26 {
            Break::ChainMissing
        } else {
            Break::NoChain
        });
    }
    conn.execute_batch("BEGIN").map_err(|_| Break::Io)?;
    let out = trail_shaped(conn).and_then(|()| verify_in(conn));
    let _ = conn.execute_batch("COMMIT");
    out
}

/// F2413: whether the `audit` table is there with exactly the columns a link covers, so a removed or reshaped trail is a break, never
/// "could not be read" ([`Break::Io`] stays for a file that cannot be opened or read).
fn trail_shaped(conn: &Connection) -> Result<(), Break> {
    let mut st = conn
        .prepare("SELECT name FROM pragma_table_info('audit')")
        .map_err(|_| Break::Io)?;
    let mut columns: Vec<String> = st
        .query_map([], |r| r.get(0))
        .and_then(|rows| rows.collect())
        .map_err(|_| Break::Io)?;
    columns.sort();
    let mut covered: Vec<&str> = COVERED.to_vec();
    covered.sort_unstable();
    if columns.iter().map(String::as_str).eq(covered) {
        Ok(())
    } else {
        Err(Break::TrailReshaped)
    }
}

fn verify_in(conn: &Connection) -> Result<Report, Break> {
    let mut report = Report::default();
    let mut prev = [0u8; 32];
    let mut last_row = 0i64;
    // Rows linked while `sent` with no outcome link yet: what their row is to be at the end.
    let mut pending: HashMap<i64, ()> = HashMap::new();
    let mut ended: HashMap<i64, ()> = HashMap::new();
    let mut row_links = 0i64;
    let sql = format!(
        "SELECT c.seq, c.audit_id, c.kind, c.late, c.outcome, c.signer_verified, c.hash, a.id IS NOT NULL, {}
         FROM audit_chain c LEFT JOIN audit a ON a.id = c.audit_id ORDER BY c.seq",
        ROW_COLUMNS
            .split(", ")
            .map(|c| format!("a.{}", c.trim()))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let mut st = conn.prepare(&sql).map_err(|_| Break::Io)?;
    let mut rows = st.query([]).map_err(|_| Break::Io)?;
    let mut adopted = std::collections::BTreeSet::new();
    while let Some(r) = rows.next().map_err(|_| Break::Io)? {
        let seq: i64 = r.get(0).map_err(|_| Break::Malformed {
            seq: report.links + 1,
        })?;
        let broken = |_| Break::Malformed { seq };
        let audit_id: i64 = r.get(1).map_err(broken)?;
        let kind: String = r.get(2).map_err(broken)?;
        let late = flag(r, 3).map_err(broken)?;
        let outcome: String = r.get(4).map_err(broken)?;
        let signer = flag(r, 5).map_err(broken)?;
        let hash = hash_of(r.get(6).map_err(broken)?);
        let present: bool = r.get(7).map_err(broken)?;
        if seq != report.links + 1 {
            return Err(Break::Order { seq });
        }
        if !present {
            return Err(Break::MissingRow { seq, audit_id });
        }
        // A row column of the wrong type (a signer flag of 2) is a change of the row.
        let row = row_from(r, 8).map_err(|_| Break::Changed { audit_id })?;
        let expect = match kind.as_str() {
            "row" => {
                if audit_id <= last_row {
                    return Err(Break::Sequence { seq, audit_id });
                }
                last_row = audit_id;
                row_links += 1;
                // A row linked while `sent` waits for its outcome link; one linked with its end must still read so.
                if outcome == "sent" {
                    pending.insert(audit_id, ());
                } else if (row.outcome.as_str(), row.signer_verified) != (outcome.as_str(), signer)
                {
                    return Err(Break::Changed { audit_id });
                }
                row_hash(&prev, seq, late, &row, &outcome, signer)
            }
            "outcome" => {
                if pending.remove(&audit_id).is_none() || ended.insert(audit_id, ()).is_some() {
                    return Err(Break::Sequence { seq, audit_id });
                }
                if (row.outcome.as_str(), row.signer_verified) != (outcome.as_str(), signer) {
                    return Err(Break::Changed { audit_id });
                }
                outcome_hash(&prev, seq, late, audit_id, &outcome, signer)
            }
            _ => return Err(Break::Sequence { seq, audit_id }),
        };
        if expect != hash {
            return Err(Break::Hash { seq, audit_id });
        }
        report.links = seq;
        report.late += i64::from(late);
        if late {
            adopted.insert(audit_id);
        }
        prev = hash;
        report.head = Some((seq, hash));
    }
    drop(rows);
    report.late_rows = adopted.into_iter().collect();
    // Rows linked while `sent`: still so, or ended by a program without the chain.
    let mut ids: Vec<i64> = pending.into_keys().collect();
    ids.sort_unstable();
    for id in ids {
        let (outcome, signer): (String, i64) = conn
            .query_row(
                "SELECT outcome, signer_verified FROM audit WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| Break::MissingRow {
                seq: 0,
                audit_id: id,
            })?;
        if outcome != "sent" {
            report.settled_unlinked.push(id);
        } else if signer != 0 {
            return Err(Break::Changed { audit_id: id });
        }
    }
    // Every row up to the last linked one has its link; after it, rows a program without the chain wrote.
    let (upto, after): (i64, i64) = conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM audit WHERE id <= ?1), (SELECT COUNT(*) FROM audit WHERE id > ?1)",
            [last_row],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| Break::Io)?;
    if upto != row_links {
        let missing: Option<i64> = conn
            .query_row(
                "SELECT a.id FROM audit a WHERE a.id <= ?1 AND NOT EXISTS
                     (SELECT 1 FROM audit_chain c WHERE c.kind = 'row' AND c.audit_id = a.id) ORDER BY a.id LIMIT 1",
                [last_row],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| Break::Io)?;
        return Err(Break::Unlinked {
            audit_id: missing.unwrap_or(0),
        });
    }
    if after > 0 {
        let mut st = conn
            .prepare("SELECT id FROM audit WHERE id > ?1 ORDER BY id")
            .map_err(|_| Break::Io)?;
        report.unlinked = st
            .query_map([last_row], |r| r.get(0))
            .and_then(|ids| ids.collect())
            .map_err(|_| Break::Io)?;
    }
    Ok(report)
}

/// [`verify`] of the hub database at `path`, opened read only (never through the store, which would bring an older file up to date),
/// and, with `head`, whether that head is on the chain.
pub fn verify_file(
    path: &std::path::Path,
    head: Option<(i64, [u8; 32])>,
) -> Result<(Report, Option<bool>), Break> {
    let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| Break::Io)?;
    let report = verify(&conn)?;
    Ok((report, head.map(|(seq, hash)| contains(&conn, seq, &hash))))
}

/// Whether link `seq` of this chain is `hash`: a head seen elsewhere (a copy, a backup, a standby) is still on the chain. Meaningful
/// once [`verify`] holds.
pub fn contains(conn: &Connection, seq: i64, hash: &[u8; 32]) -> bool {
    conn.query_row("SELECT hash FROM audit_chain WHERE seq = ?1", [seq], |r| {
        r.get::<_, Vec<u8>>(0)
    })
    .optional()
    .ok()
    .flatten()
    .is_some_and(|h| h.as_slice() == hash.as_slice())
}

/// A head as a person reads and types it: `SEQ:HEX`.
pub fn head_text(seq: i64, hash: &[u8; 32]) -> String {
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    format!("{seq}:{hex}")
}

/// [`head_text`] read back.
pub fn parse_head(text: &str) -> Option<(i64, [u8; 32])> {
    let (seq, hex) = text.trim().split_once(':')?;
    let seq: i64 = seq.parse().ok().filter(|s| *s > 0)?;
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some((seq, out))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::audit::Audit;
    use crate::store::SqliteStore;

    fn tmpdir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("agora-chain-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn check(s: &SqliteStore) -> Result<Report, Break> {
        verify(&s.lock().unwrap())
    }

    /// The format, written out byte by byte here, not through the code under test: a change of it fails this test.
    #[test]
    fn the_format_is_the_documented_bytes() {
        let r = Row {
            id: 7,
            at_ms: 1_700_000_000_000,
            who: "ayla".into(),
            session: "a1b2c3".into(),
            action: "AgentStop".into(),
            node: "n1".into(),
            outcome: "ok".into(),
            project_id: "p".into(),
            agent_id: "a-1".into(),
            requested_device_id: String::new(),
            signer_verified: false,
            forward_id: String::new(),
            port: 0,
        };
        let prev = [0xabu8; 32];
        let mut bytes = b"agora-audit-chain-v1\0".to_vec();
        bytes.extend_from_slice(&prev);
        bytes.extend_from_slice(
            b"1:33:row1:01:713:17000000000004:ayla6:a1b2c39:AgentStop2:n1sent".as_slice(),
        );
        // `sent` above is a placeholder for the stored outcome field, replaced below so the sequence reads as the documentation.
        bytes.truncate(bytes.len() - 4);
        bytes.extend_from_slice(b"4:sent1:p3:a-10:1:00:1:0");
        let want: [u8; 32] = Sha256::digest(&bytes).into();
        assert_eq!(row_hash(&prev, 3, false, &r, "sent", false), want);
        let mut bytes = b"agora-audit-chain-v1\0".to_vec();
        bytes.extend_from_slice(&prev);
        bytes.extend_from_slice(b"1:47:outcome1:11:72:ok1:1");
        let want: [u8; 32] = Sha256::digest(&bytes).into();
        assert_eq!(outcome_hash(&prev, 4, true, 7, "ok", true), want);
    }

    /// A row link covers every column of `audit`: a column added later fails here until the chain's version 2 covers it.
    #[test]
    fn a_row_link_covers_every_column() {
        let s = SqliteStore::open_in_memory().unwrap();
        let conn = s.lock().unwrap();
        let mut st = conn
            .prepare("SELECT name FROM pragma_table_info('audit') ORDER BY cid")
            .unwrap();
        let mut cols: Vec<String> = st
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let mut covered: Vec<&str> = COVERED.to_vec();
        cols.sort();
        covered.sort_unstable();
        assert_eq!(cols, covered);
    }

    /// Each command is two links (its row, then its outcome); the chain verifies, its head is on it, and a head read back is the same.
    #[test]
    fn commands_and_their_outcomes_are_links_and_the_chain_verifies() {
        let s = SqliteStore::open_in_memory().unwrap();
        let a = Audit::new(&s);
        let one = a.record(1, "owner", "AgentStop", "n1", "sent").unwrap();
        a.record(2, "hub", "hub.start", "", "ok").unwrap();
        a.finish(one, "ok").unwrap();
        // A second finish changes nothing and adds no link.
        a.finish(one, "node.offline").unwrap();
        let r = check(&s).unwrap();
        assert_eq!((r.links, r.late), (3, 0));
        assert!(r.unlinked.is_empty() && r.settled_unlinked.is_empty());
        let (seq, hash) = r.head.unwrap();
        assert!(contains(&s.lock().unwrap(), seq, &hash));
        assert!(!contains(&s.lock().unwrap(), seq, &[0u8; 32]));
        assert_eq!(parse_head(&head_text(seq, &hash)), Some((seq, hash)));
        assert_eq!(parse_head("0:00"), None);
        assert_eq!(parse_head(&format!("3:{}", "g".repeat(64))), None);
    }

    /// An edit made without rebuilding the chain is found, each kind where it is.
    #[test]
    fn an_edit_without_the_chain_is_found() {
        let fresh = || {
            let s = SqliteStore::open_in_memory().unwrap();
            let a = Audit::new(&s);
            let one = a.record(1, "owner", "AgentStop", "n1", "sent").unwrap();
            a.record(2, "owner", "AgentStart", "n1", "ok").unwrap();
            a.finish(one, "ok").unwrap();
            a.record(3, "owner", "TerminalInput", "n1", "sent").unwrap();
            s
        };
        let unguard = "DROP TRIGGER audit_no_delete; DROP TRIGGER audit_only_the_outcome; \
                       DROP TRIGGER audit_chain_no_delete; DROP TRIGGER audit_chain_no_update;";
        type Found = fn(&Break) -> bool;
        let edits: [(&str, Found); 6] = [
            ("UPDATE audit SET who = 'mallory' WHERE id = 2", |b| matches!(b, Break::Hash { seq: 2, .. })),
            ("UPDATE audit SET outcome = 'node.offline' WHERE id = 1", |b| matches!(b, Break::Changed { audit_id: 1 })),
            ("DELETE FROM audit WHERE id = 2", |b| matches!(b, Break::MissingRow { seq: 2, .. })),
            ("DELETE FROM audit_chain WHERE seq = 2", |b| matches!(b, Break::Order { seq: 3 })),
            ("UPDATE audit_chain SET hash = zeroblob(32) WHERE seq = 1", |b| matches!(b, Break::Hash { seq: 1, .. })),
            (
                "INSERT INTO audit (id, at_ms, who, action, node, outcome) VALUES (0, 0, 'mallory', 'x', '', 'ok')",
                |b| matches!(b, Break::Unlinked { audit_id: 0 }),
            ),
        ];
        for (edit, found) in edits {
            let s = fresh();
            assert!(check(&s).is_ok());
            s.lock().unwrap().execute_batch(unguard).unwrap();
            s.lock().unwrap().execute_batch(edit).unwrap();
            let got = check(&s).unwrap_err();
            assert!(found(&got), "{edit}: {got:?}");
        }
        // A signer flag of 2 (the table's check put aside) is a change, not a `true`.
        let s = fresh();
        s.lock()
            .unwrap()
            .execute_batch("PRAGMA ignore_check_constraints = ON; DROP TRIGGER audit_only_the_outcome; UPDATE audit SET signer_verified = 2 WHERE id = 2;")
            .unwrap();
        assert_eq!(check(&s), Err(Break::Changed { audit_id: 2 }));
        // The chain's table removed from a file of version 26 is a break; a file older than the chain has none, said so; a file that
        // cannot be opened is neither.
        let s = fresh();
        s.lock()
            .unwrap()
            .execute_batch("DROP TABLE audit_chain")
            .unwrap();
        assert_eq!(check(&s), Err(Break::ChainMissing));
        s.lock()
            .unwrap()
            .execute_batch("PRAGMA user_version = 25")
            .unwrap();
        assert_eq!(check(&s), Err(Break::NoChain));
        assert_eq!(
            verify_file(std::path::Path::new("/nonexistent-agora/hub.db"), None).map(|_| ()),
            Err(Break::Io)
        );
    }

    /// F2413 (agent-182's audit of the chain): the trail's table removed, or a column of it renamed, removed or added, is a break of its
    /// own (exit 1), never "the database could not be read" (exit 3); the chain removed stays [`Break::ChainMissing`].
    #[test]
    fn a_removed_or_reshaped_trail_is_a_break_not_an_unreadable_file() {
        let fresh = || {
            let s = SqliteStore::open_in_memory().unwrap();
            let a = Audit::new(&s);
            let one = a.record(1, "owner", "AgentStop", "n1", "sent").unwrap();
            a.finish(one, "ok").unwrap();
            s
        };
        assert!(check(&fresh()).is_ok());
        // The outcome trigger names every column, so a column cannot be renamed or removed while it is there.
        for edit in [
            "DROP TRIGGER audit_no_delete; DROP TRIGGER audit_only_the_outcome; DROP TABLE audit",
            "DROP TRIGGER audit_only_the_outcome; ALTER TABLE audit RENAME COLUMN port TO porthole",
            "DROP TRIGGER audit_only_the_outcome; ALTER TABLE audit DROP COLUMN forward_id",
            "ALTER TABLE audit ADD COLUMN note TEXT NOT NULL DEFAULT ''",
        ] {
            let s = fresh();
            s.lock().unwrap().execute_batch(edit).unwrap();
            assert_eq!(check(&s), Err(Break::TrailReshaped), "{edit}");
        }
        let s = fresh();
        s.lock()
            .unwrap()
            .execute_batch("DROP TABLE audit_chain")
            .unwrap();
        assert_eq!(check(&s), Err(Break::ChainMissing));
    }

    /// An older Agora writing to the same file during an update: its rows and its outcome changes are reported, not taken for an
    /// edit; the next writer links its rows before its own, and the hub's start links its outcome changes, each marked late.
    #[test]
    fn what_a_program_without_the_chain_writes_is_linked_late() {
        let s = SqliteStore::open_in_memory().unwrap();
        let a = Audit::new(&s);
        let sent = a.record(1, "owner", "AgentStop", "n1", "sent").unwrap();
        let old = |sql: &str| s.lock().unwrap().execute_batch(sql).unwrap();
        old("INSERT INTO audit (at_ms, who, session, action, node, outcome) VALUES (2, 'owner', '', 'AgentStart', 'n1', 'ok');");
        old(&format!(
            "UPDATE audit SET outcome = 'ok' WHERE id = {sent}"
        ));
        let r = check(&s).unwrap();
        assert_eq!(
            (r.unlinked.as_slice(), r.settled_unlinked.as_slice()),
            ([sent + 1].as_slice(), [sent].as_slice())
        );
        a.record(3, "owner", "AgentList", "n1", "ok").unwrap();
        assert_eq!(s.link_late_audit().unwrap(), 1);
        let r = check(&s).unwrap();
        assert_eq!((r.links, r.late), (4, 2));
        // The rows adopted late stay listed for good, so a forged row adopted this way is shown again at every check.
        assert_eq!(r.late_rows, vec![sent, sent + 1]);
        assert!(r.unlinked.is_empty() && r.settled_unlinked.is_empty());
        // Nothing left: a second start adds nothing.
        assert_eq!(s.link_late_audit().unwrap(), 0);
    }

    /// Schema version 26 links every row an older file holds, a row still `sent` takes its outcome link later, and the chain moves with
    /// an export and with the copy a takeover imports: the takeover's own row links to the last row of the hub before.
    #[test]
    fn an_older_file_is_linked_and_the_chain_moves_with_a_copy() {
        let d = tmpdir("upgrade");
        let path = d.join("hub.db");
        let sent;
        {
            let s = SqliteStore::open(&path).unwrap();
            let conn = s.lock().unwrap();
            conn.execute_batch(
                "DROP TABLE audit_chain; PRAGMA user_version = 25;
                 INSERT INTO audit (at_ms, who, session, action, node, outcome) VALUES (1, 'owner', '', 'AgentStop', 'n1', 'ok');
                 INSERT INTO audit (at_ms, who, session, action, node, outcome) VALUES (2, 'owner', '', 'AgentStart', 'n1', 'sent');",
            )
            .unwrap();
            sent = conn.last_insert_rowid();
        }
        let s = SqliteStore::open(&path).unwrap();
        assert_eq!(check(&s).unwrap().links, 2);
        Audit::new(&s).finish(sent, "ok").unwrap();
        let before = check(&s).unwrap();
        assert_eq!(before.links, 3);
        let (seq, hash) = before.head.unwrap();
        let export = d.join("export.db");
        s.export_to(&export).unwrap();
        let tampered = d.join("tampered.db");
        s.export_to(&tampered).unwrap();
        let copy = d.join("import.db");
        crate::store::copy_for_import(&path, &copy).unwrap();
        drop(s);
        // An import takes a file whose chain holds, and refuses one edited without it as damaged.
        assert_eq!(crate::store::check_import(&copy), Ok(()));
        {
            let edited = rusqlite::Connection::open(&tampered).unwrap();
            edited
                .execute_batch("DROP TRIGGER audit_only_the_outcome; UPDATE audit SET who = 'mallory' WHERE id = 1;")
                .unwrap();
        }
        assert_eq!(
            crate::store::check_import(&tampered),
            Err(crate::store::ImportRefusal::Invalid)
        );
        for file in [export, copy] {
            let next = SqliteStore::open(&file).unwrap();
            Audit::new(&next)
                .record(9, "hub", "hub.takeover[epoch=2]", "dev", "took_over")
                .unwrap();
            let r = check(&next).unwrap();
            assert_eq!(r.links, 4, "{}", file.display());
            assert!(contains(&next.lock().unwrap(), seq, &hash));
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn parse_head_validates_seq_hex_length_and_case() {
        let zeros = [0u8; 32];
        assert_eq!(parse_head(&format!("0:{}", "00".repeat(32))), None);
        assert_eq!(parse_head(&format!("-1:{}", "00".repeat(32))), None);
        assert_eq!(parse_head(&format!("1:{}", "00".repeat(31))), None);
        assert_eq!(parse_head(&format!("1:{}0", "00".repeat(32))), None);
        assert_eq!(parse_head(&format!("1:zz{}", "00".repeat(31))), None);
        assert_eq!(parse_head("1234"), None);
        let upper = format!("  42:{}  \n", "AB".repeat(32));
        assert_eq!(parse_head(&upper), Some((42, [0xAB; 32])));
        assert_eq!(parse_head(&head_text(7, &zeros)), Some((7, zeros)));
    }

    #[test]
    fn verify_detects_tampered_signer_verified_while_sent_and_duplicate_outcome() {
        let d = tmpdir("tamper-sent-dup");
        let s = SqliteStore::open(&d.join("hub.sqlite")).unwrap();
        let sent = Audit::new(&s)
            .record(1, "alice", "node.exec", "laptop", "sent")
            .unwrap();
        {
            let conn = s.lock().unwrap();
            conn.execute_batch("DROP TRIGGER audit_only_the_outcome;")
                .unwrap();
            conn.execute("UPDATE audit SET signer_verified = 1 WHERE id = ?1", [sent])
                .unwrap();
            assert_eq!(
                verify(&conn),
                Err(Break::Changed { audit_id: sent }),
                "flipping signer_verified on an unsettled 'sent' row must fail verification"
            );
            conn.execute("UPDATE audit SET signer_verified = 0 WHERE id = ?1", [sent])
                .unwrap();
        }
        Audit::new(&s).finish(sent, "ok").unwrap();
        {
            let conn = s.lock().unwrap();
            let (prev_seq, prev_hash): (i64, Vec<u8>) = conn
                .query_row(
                    "SELECT seq, hash FROM audit_chain ORDER BY seq DESC LIMIT 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            let mut prev = [0u8; 32];
            prev.copy_from_slice(&prev_hash);
            let dup_seq = prev_seq + 1;
            let dup_hash = outcome_hash(&prev, dup_seq, false, sent, "ok", false);
            conn.execute(
                "INSERT INTO audit_chain(seq, audit_id, kind, late, outcome, signer_verified, hash)
                 VALUES(?1, ?2, 'outcome', 0, 'ok', 0, ?3)",
                rusqlite::params![dup_seq, sent, dup_hash.as_slice()],
            )
            .unwrap();
            assert_eq!(
                verify(&conn),
                Err(Break::Sequence {
                    seq: dup_seq,
                    audit_id: sent,
                })
            );
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
