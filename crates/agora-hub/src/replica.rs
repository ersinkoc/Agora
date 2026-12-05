//! ADR-0086 step 4 (t-947 slice 4b): the parts of replication that read the hub's database: the table feed's rows and digests, the
//! audit trail's tails, the snapshot, and whether a machine may be served. All of them run on a read-only connection of their own
//! ([`crate::store::open_reader`]), never on the hub's connection, so a standby never holds up the hub (docs/specs/protocol.md
//! "Replication", docs/design/hub-replication.md sections 3 and 4). The conversation that sends them is `server::replica`.
//!
//! Each read is one short transaction (a table, a page, a tail): an open read transaction keeps the WAL from being checkpointed past it,
//! so only the snapshot reads for long.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use agora_protocol::v1::{replica_cell::Value, ReplicaCell, ReplicaRow, StandbyGrant};
use rusqlite::{types::ValueRef, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::store::{StoreError, EXPORTED_TABLES};

/// What a table's digest starts with (docs/specs/protocol.md "Replication").
pub const DIGEST_DOMAIN: &[u8] = b"agora-replica-table-v1\0";

/// The tables that come by their tail (`ReplicaTable.append`): rows after the standby's last ones, never whole.
pub const TAIL_TABLES: [&str; 2] = ["audit", "audit_chain"];

/// Whether `name` may be carried in a `ReplicaTable` at all: an exported table (ADR-0086 section 2) other than the event log, which is
/// streamed. Both sides check it: the hub never builds another name, the standby never applies one.
pub fn replicable(name: &str) -> bool {
    name != "events" && EXPORTED_TABLES.contains(&name)
}

/// The tables the feed carries whole when their digest changed: every replicable table but the tails.
pub fn fed_tables() -> impl Iterator<Item = &'static str> {
    EXPORTED_TABLES
        .iter()
        .copied()
        .filter(|t| replicable(t) && !TAIL_TABLES.contains(t))
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// `table`'s columns in their order (`PRAGMA table_info`).
pub fn columns(conn: &Connection, table: &str) -> Result<Vec<String>, StoreError> {
    let mut st = conn.prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid")?;
    let names = st
        .query_map([table], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(names)
}

/// The order a table's rows are digested and sent in: its primary key's columns, or its `rowid` when it has none.
fn order_by(conn: &Connection, table: &str) -> Result<String, StoreError> {
    let mut st = conn.prepare("SELECT name FROM pragma_table_info(?1) WHERE pk > 0 ORDER BY pk")?;
    let pk = st
        .query_map([table], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(if pk.is_empty() {
        "rowid".to_string()
    } else {
        pk.iter().map(|c| quoted(c)).collect::<Vec<_>>().join(", ")
    })
}

fn field(h: &mut Sha256, bytes: &[u8]) {
    h.update((bytes.len() as u64).to_be_bytes());
    h.update(bytes);
}

/// A table's digest, built as its rows go by: SHA-256 over [`DIGEST_DOMAIN`], F(name), the number of columns and F(each column), then
/// every cell of every row in order as a type byte and its value (0 null; 1 integer, 8 bytes big-endian; 2 real, its IEEE-754 bits
/// big-endian; 3 text, F(bytes); 4 blob, F(bytes)), F(x) being x's length as 8 bytes big-endian and then x. The standby computes it
/// over the rows it applied, so a copy that differs is caught.
pub struct TableDigest(Sha256);

impl TableDigest {
    pub fn new(name: &str, columns: &[String]) -> Self {
        let mut h = Sha256::new();
        h.update(DIGEST_DOMAIN);
        field(&mut h, name.as_bytes());
        h.update((columns.len() as u64).to_be_bytes());
        for c in columns {
            field(&mut h, c.as_bytes());
        }
        Self(h)
    }

    pub fn row(&mut self, cells: &[ReplicaCell]) {
        for c in cells {
            match &c.value {
                None | Some(Value::Null(_)) => self.0.update([0u8]),
                Some(Value::Integer(i)) => {
                    self.0.update([1u8]);
                    self.0.update(i.to_be_bytes());
                }
                Some(Value::Real(r)) => {
                    self.0.update([2u8]);
                    self.0.update(r.to_bits().to_be_bytes());
                }
                Some(Value::Text(t)) => {
                    self.0.update([3u8]);
                    field(&mut self.0, t.as_bytes());
                }
                Some(Value::Blob(b)) => {
                    self.0.update([4u8]);
                    field(&mut self.0, b);
                }
            }
        }
    }

    pub fn finish(self) -> Vec<u8> {
        self.0.finalize().to_vec()
    }
}

/// One SQLite value as a cell (a text that is not UTF-8 is carried with its bad bytes replaced, on both sides alike).
pub fn cell_of(v: ValueRef<'_>) -> ReplicaCell {
    let value = match v {
        ValueRef::Null => Value::Null(true),
        ValueRef::Integer(i) => Value::Integer(i),
        ValueRef::Real(r) => Value::Real(r),
        ValueRef::Text(t) => Value::Text(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => Value::Blob(b.to_vec()),
    };
    ReplicaCell { value: Some(value) }
}

/// A table as the feed reads it: its columns, its rows in order, and their digest.
#[derive(Debug, Clone, PartialEq)]
pub struct FedTable {
    pub name: String,
    pub columns: Vec<String>,
    pub rows: Vec<ReplicaRow>,
    pub digest: Vec<u8>,
}

/// Visits `table`'s rows in its order ([`order_by`]) in one statement (one short read of its own: no paging, so a table is never read
/// half before and half after a change), adding each to the digest, and to `rows` when given.
fn scan(
    conn: &Connection,
    table: &str,
    mut rows: Option<&mut Vec<ReplicaRow>>,
) -> Result<(Vec<String>, Vec<u8>), StoreError> {
    if !replicable(table) {
        return Err(StoreError(format!("{table} is not replicated")));
    }
    let columns = columns(conn, table)?;
    let order = order_by(conn, table)?;
    let mut digest = TableDigest::new(table, &columns);
    let mut st =
        conn.prepare_cached(&format!("SELECT * FROM {} ORDER BY {order}", quoted(table)))?;
    let mut q = st.query([])?;
    let mut cells = Vec::with_capacity(columns.len());
    while let Some(r) = q.next()? {
        cells.clear();
        for i in 0..columns.len() {
            cells.push(cell_of(r.get_ref(i)?));
        }
        digest.row(&cells);
        if let Some(rows) = rows.as_deref_mut() {
            rows.push(ReplicaRow {
                cells: std::mem::take(&mut cells),
            });
            cells.reserve(columns.len());
        }
    }
    Ok((columns, digest.finish()))
}

/// Reads `table` whole, with the digest of exactly the rows read.
pub fn read_table(conn: &Connection, table: &str) -> Result<FedTable, StoreError> {
    let mut rows = Vec::new();
    let (columns, digest) = scan(conn, table, Some(&mut rows))?;
    Ok(FedTable {
        name: table.to_string(),
        columns,
        rows,
        digest,
    })
}

/// The digest of `table` only, its rows never kept: what the feed compares each round (a changed table is then read whole, once).
pub fn table_digest(conn: &Connection, table: &str) -> Result<Vec<u8>, StoreError> {
    Ok(scan(conn, table, None)?.1)
}

/// The audit trail's tails after the standby's last row and link, read in one transaction so they agree: `audit` rows after
/// `audit_after` (at most `limit`), then `audit_chain` links after `chain_after` (at most `limit` more) in order, up to the first link
/// whose row is not on the standby yet nor in this batch (a link never goes before its row).
#[derive(Debug, Clone, PartialEq)]
pub struct Tails {
    pub audit: FedTable,
    pub chain: FedTable,
    /// The last row and link in them (the ones passed in when there is none).
    pub audit_last: u64,
    pub chain_last: u64,
}

pub fn tails(
    conn: &Connection,
    audit_after: u64,
    chain_after: u64,
    limit: usize,
) -> Result<Tails, StoreError> {
    let tx = conn.unchecked_transaction()?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let read = |table: &str, key: &str, after: u64| -> Result<FedTable, StoreError> {
        let cols = columns(&tx, table)?;
        let mut st = tx.prepare(&format!(
            "SELECT * FROM {} WHERE {key} > ?1 ORDER BY {key} LIMIT ?2",
            quoted(table)
        ))?;
        let after = i64::try_from(after).unwrap_or(i64::MAX);
        let rows = st
            .query_map(rusqlite::params![after, limit], |r| {
                let mut cells = Vec::with_capacity(cols.len());
                for i in 0..cols.len() {
                    cells.push(cell_of(r.get_ref(i)?));
                }
                Ok(ReplicaRow { cells })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(FedTable {
            name: table.to_string(),
            columns: cols,
            rows,
            digest: Vec::new(),
        })
    };
    let audit = read("audit", "id", audit_after)?;
    let mut chain = read("audit_chain", "seq", chain_after)?;
    drop(tx);
    let int_at = |t: &FedTable, col: &str, row: &ReplicaRow| -> u64 {
        let i = t.columns.iter().position(|c| c == col);
        match i
            .and_then(|i| row.cells.get(i))
            .and_then(|c| c.value.as_ref())
        {
            Some(Value::Integer(v)) => u64::try_from(*v).unwrap_or(0),
            _ => 0,
        }
    };
    let audit_last = audit
        .rows
        .last()
        .map_or(audit_after, |r| int_at(&audit, "id", r));
    let keep = chain
        .rows
        .iter()
        .take_while(|r| int_at(&chain, "audit_id", r) <= audit_last)
        .count();
    chain.rows.truncate(keep);
    let chain_last = chain
        .rows
        .last()
        .map_or(chain_after, |r| int_at(&chain, "seq", r));
    Ok(Tails {
        audit,
        chain,
        audit_last,
        chain_last,
    })
}

/// The domain of [`last_event_hash`] (ADR-0086 Amendment D).
pub const LAST_EVENT_DOMAIN: &[u8] = b"agora-replica-last-event-v1\0";

/// A stored event as the replication stream carries it: the stored payload decoded, with `producer_id`, `seq` and `at_ms` as the
/// log's columns hold them (a payload that does not decode is carried as those alone, so the standby's log has no hole). The standby
/// stores this form, re-encoded; a copy installed from a snapshot holds the hub's bytes. Both read back as the same form, so it is what
/// [`last_event_hash`] covers on either side.
pub fn stream_event(e: crate::store::StoredEvent) -> agora_protocol::v1::Event {
    use prost::Message;
    let mut event = agora_protocol::v1::Event::decode(e.payload.as_slice()).unwrap_or_default();
    event.producer_id = e.producer;
    event.seq = e.seq;
    event.at_ms = e.at_ms;
    event
}

/// ADR-0086 Amendment D: what a copy states of the event it holds at its last position, and what the hub checks against its own
/// event there before it continues the copy. SHA-256 over [`LAST_EVENT_DOMAIN`], the position (8 bytes big-endian), F(producer), seq
/// and `at_ms` (8 bytes big-endian each) and F(the payload in the stream's form, [`stream_event`] encoded), F(x) being x's length as 8
/// bytes big-endian and then x. Empty when there is no event (no position, or none held there). The stream's form rather than the
/// stored bytes: the hub stores what a machine sent, which may carry fields this build does not know or not decode at all, and the
/// standby stores the stream's re-encoding, so the stored bytes of one same event can differ between the two (agent-193).
pub fn last_event_hash(e: Option<crate::store::StoredEvent>) -> Vec<u8> {
    use prost::Message;
    let Some(e) = e else {
        return Vec::new();
    };
    let mut h = Sha256::new();
    h.update(LAST_EVENT_DOMAIN);
    h.update(e.pos.to_be_bytes());
    field(&mut h, e.producer.as_bytes());
    h.update(e.seq.to_be_bytes());
    h.update(e.at_ms.to_be_bytes());
    field(&mut h, &stream_event(e).encode_to_vec());
    h.finalize().to_vec()
}

/// The event stored at `pos`, if any (0: none).
pub fn event_at(
    conn: &Connection,
    pos: u64,
) -> Result<Option<crate::store::StoredEvent>, StoreError> {
    if pos == 0 {
        return Ok(None);
    }
    let at = i64::try_from(pos).map_err(|_| StoreError(format!("{pos} out of range")))?;
    let u = |v: i64| u64::try_from(v).unwrap_or(0);
    Ok(conn
        .query_row(
            "SELECT pos, producer, seq, at_ms, payload FROM events WHERE pos = ?1",
            [at],
            |r| {
                Ok(crate::store::StoredEvent {
                    pos: u(r.get(0)?),
                    producer: r.get(1)?,
                    seq: u(r.get(2)?),
                    at_ms: u(r.get(3)?),
                    payload: r.get(4)?,
                })
            },
        )
        .optional()?)
}

/// The hub's last event position, as the reader sees it now.
pub fn last_pos(conn: &Connection) -> Result<u64, StoreError> {
    let pos: Option<i64> = conn.query_row("SELECT MAX(pos) FROM events", [], |r| r.get(0))?;
    Ok(pos.and_then(|p| u64::try_from(p).ok()).unwrap_or(0))
}

/// The last `audit` row id and `audit_chain` link the reader sees now (0 when there is none).
pub fn tail_ends(conn: &Connection) -> Result<(u64, u64), StoreError> {
    let max = |sql: &str| -> Result<u64, StoreError> {
        let v: Option<i64> = conn.query_row(sql, [], |r| r.get(0))?;
        Ok(v.and_then(|v| u64::try_from(v).ok()).unwrap_or(0))
    };
    Ok((
        max("SELECT MAX(id) FROM audit")?,
        max("SELECT MAX(seq) FROM audit_chain")?,
    ))
}

/// Whether another connection committed since the last call (`PRAGMA data_version` changes then, and costs no table read).
pub fn data_version(conn: &Connection) -> Result<i64, StoreError> {
    Ok(conn.pragma_query_value(None, "data_version", |r| r.get(0))?)
}

/// The reader's row for `serial` as a certificate of `node_id`: `Some(true)` active, `Some(false)` revoked, `None` no such row (unknown:
/// after a takeover from an older copy the new hub may not know a machine nobody revoked). A read that fails is an error, never a
/// revocation.
fn certificate_state(
    conn: &Connection,
    node_id: &str,
    serial: &str,
) -> Result<Option<bool>, StoreError> {
    let revoked: Option<Option<i64>> = conn
        .query_row(
            "SELECT revoked_ms FROM devices WHERE serial = ?1 AND node_id = ?2",
            [serial, node_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(revoked.map(|r| r.is_none()))
}

/// What a check found: served; the connection's certificate known revoked (its row reads revoked, without error); or
/// refused for the grant, with the signed withdrawal when the machine's latest grant is one.
#[derive(Debug, Clone, PartialEq)]
pub enum Served {
    Yes,
    Revoked,
    No { withdrawal: Option<StandbyGrant> },
}

/// Whether `node_id`, connected with the certificate `serial`, may be served now: that certificate is not revoked, and its grant (`kept`,
/// from the hub's view) is in force ([`crate::standby::in_force`]) with its signer's key and the machine's certificates read here, on the
/// reader, as `Hub::standby_in_force` reads them on the hub's connection (the same rows; a test holds the two equal).
pub fn served(
    conn: &Connection,
    kept: Option<&crate::standby::Kept>,
    node_id: &str,
    serial: &str,
    now_ms: u64,
) -> Result<Served, StoreError> {
    let withdrawal = kept.filter(|k| !k.grant.allowed).map(|k| k.grant.clone());
    let tx = conn.unchecked_transaction()?;
    match certificate_state(&tx, node_id, serial)? {
        Some(true) => {}
        Some(false) => return Ok(Served::Revoked),
        None => return Ok(Served::No { withdrawal }),
    }
    let Some(kept) = kept else {
        return Ok(Served::No { withdrawal });
    };
    let certificates = {
        let mut st =
            tx.prepare_cached("SELECT enrolled_ms, revoked_ms FROM devices WHERE node_id = ?1")?;
        let rows = st.query_map([node_id], |r| {
            let start: i64 = r.get(0)?;
            let end: Option<i64> = r.get(1)?;
            Ok((
                u64::try_from(start).unwrap_or(0),
                end.map(|e| u64::try_from(e).unwrap_or(0)),
            ))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let key: Option<Vec<u8>> = tx
        .query_row(
            "SELECT public_key FROM user_devices WHERE user_id = 'owner' AND device_id = ?1 AND revoked_ms = 0
             ORDER BY created_ms, rowid LIMIT 1",
            [&kept.grant.signer_device_id],
            |r| r.get(0),
        )
        .optional()?;
    drop(tx);
    Ok(
        if crate::standby::in_force(kept, key.as_deref(), &certificates, now_ms) {
            Served::Yes
        } else {
            Served::No { withdrawal }
        },
    )
}

/// A snapshot made for a standby: the file, its size and SHA-256, where its log and audit tails end, and its tables' digests (so the
/// feed after it sends only what changed since).
#[derive(Debug)]
pub struct Snapshot {
    pub path: PathBuf,
    pub size: u64,
    pub sha256: Vec<u8>,
    pub last_pos: u64,
    pub audit_last: u64,
    pub chain_last: u64,
    pub digests: HashMap<String, Vec<u8>>,
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The folder a hub at `db` makes its snapshots in: `replica` beside its database, in the hub's folder, which only its user can enter
/// (`private_hub_dir`; the hub's start also makes `replica` itself private and clears it, [`clear_snapshots`]). Made when missing.
pub fn snapshot_dir(db: &Path) -> Result<PathBuf, StoreError> {
    let dir = db
        .parent()
        .ok_or_else(|| StoreError("the hub database has no folder".into()))?
        .join("replica");
    std::fs::create_dir_all(&dir).map_err(|e| StoreError(e.to_string()))?;
    Ok(dir)
}

/// At the hub's start, before any standby is served: the snapshots a hub that stopped while sending one left in [`snapshot_dir`] are
/// removed (never while it serves, so one standby's start cannot remove another's snapshot being sent).
pub fn clear_snapshots(db: &Path) -> Result<(), StoreError> {
    let dir = snapshot_dir(db)?;
    for entry in std::fs::read_dir(&dir)
        .map_err(|e| StoreError(e.to_string()))?
        .flatten()
    {
        let p = entry.path();
        if p.extension().is_some_and(|e| e == "db") {
            let _ = std::fs::remove_file(p);
        }
    }
    Ok(())
}

/// Makes a snapshot of the hub at `db` in `dir`: the export's own path ([`crate::store::export_from`], so the same allow-list) from a
/// reader of its own (the one long read), then what the conversation needs from it.
pub fn make_snapshot(db: &Path, dir: &Path) -> Result<Snapshot, StoreError> {
    let mut name = [0u8; 8];
    getrandom::getrandom(&mut name).map_err(|e| StoreError(e.to_string()))?;
    let name: String = name.iter().map(|b| format!("{b:02x}")).collect();
    let path = dir.join(format!("{name}.db"));
    {
        let reader = crate::store::open_reader(db)?;
        // `export_from` removes what it made when it fails, so a full copy is never left behind.
        crate::store::export_from(&reader, &path)?;
    }
    let mut snapshot = Snapshot {
        path,
        size: 0,
        sha256: Vec::new(),
        last_pos: 0,
        audit_last: 0,
        chain_last: 0,
        digests: HashMap::new(),
    };
    {
        let conn = crate::store::open_reader(&snapshot.path)?;
        snapshot.last_pos = last_pos(&conn)?;
        let max = |sql: &str| -> Result<u64, StoreError> {
            let v: Option<i64> = conn.query_row(sql, [], |r| r.get(0))?;
            Ok(v.and_then(|v| u64::try_from(v).ok()).unwrap_or(0))
        };
        snapshot.audit_last = max("SELECT MAX(id) FROM audit")?;
        snapshot.chain_last = max("SELECT MAX(seq) FROM audit_chain")?;
        for t in fed_tables() {
            snapshot
                .digests
                .insert(t.to_string(), table_digest(&conn, t)?);
        }
    }
    let io = |e: std::io::Error| StoreError(e.to_string());
    let mut file = std::fs::File::open(&snapshot.path).map_err(io)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buf).map_err(io)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        snapshot.size += n as u64;
    }
    snapshot.sha256 = h.finalize().to_vec();
    Ok(snapshot)
}

/// The longest a machine's refused or detached replication is audited once per action (as `enroll.renew_refused`): a standby that dials
/// again and again cannot grow the audit trail without bound.
pub const AUDIT_GAP_MS: u64 = crate::enroll::REFUSAL_AUDIT_GAP_MS;

/// Writes the audit row `action` for `node` with `outcome`, linked, unless one was written for that node and action within
/// [`AUDIT_GAP_MS`]. Returns whether it wrote one.
pub fn audit_once(
    store: &crate::store::SqliteStore,
    node: &str,
    action: &str,
    outcome: &str,
    now_ms: u64,
) -> Result<bool, StoreError> {
    let mut conn = store.lock()?;
    let tx = crate::store::write_tx(&mut conn)?;
    let since = i64::try_from(now_ms.saturating_sub(AUDIT_GAP_MS)).unwrap_or(i64::MAX);
    let recent = tx
        .query_row(
            "SELECT 1 FROM audit WHERE action = ?1 AND node = ?2 AND at_ms > ?3 LIMIT 1",
            rusqlite::params![action, node, since],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !recent {
        tx.execute(
            "INSERT INTO audit (at_ms, who, session, action, node, outcome) VALUES (?1, 'hub', '', ?2, ?3, ?4)",
            rusqlite::params![i64::try_from(now_ms).unwrap_or(i64::MAX), action, node, outcome],
        )?;
        crate::audit_chain::link_new_row(&tx, tx.last_insert_rowid())?;
    }
    tx.commit()?;
    Ok(!recent)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod tests;
