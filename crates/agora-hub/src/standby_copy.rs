//! ADR-0086 step 4 (t-947 slice 4c1): a standby machine's copy of the hub (docs/specs/protocol.md "Replication"). The copy is a hub
//! database (`standby.db`, the hub's own schema and triggers) that only this module writes: the events at the positions the hub stored
//! them, the exported tables as the feed sends them, the audit trail and its chain by their tails, and a snapshot installed over it when
//! the hub sends one. Each message is applied in one transaction and checked: a gap, a producer's number already held elsewhere, a table
//! outside the export's list, columns that are not this build's, a digest that differs once applied, an outcome link its row does not
//! take, each refuses the message and leaves the copy as it was ([`Problem`]).
//!
//! A small `position` file beside it keeps what the database cannot (its `settings` table is replaced whole by the feed): the epoch of
//! the hub record the copy follows and the last feed round applied. A missing or stale one only makes the hub send a snapshot or a table
//! again.

use std::io::Write;
use std::path::{Path, PathBuf};

use agora_protocol::v1::{self, replica_cell::Value, ReplicaCell, ReplicaRow};
use rusqlite::{params, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::replica;
use crate::store::{EventStore, ReplicaRefusal, SqliteStore, StoreError, StoredEvent};

/// The copy's database, in the standby's folder.
pub const COPY_FILE: &str = "standby.db";
/// What the copy follows: `<epoch> <feed_seq>` on one line.
pub const POSITION_FILE: &str = "position";
/// A snapshot being received.
pub const INCOMING_FILE: &str = "standby.db.incoming";
/// The hub's head as it last announced it: `<last_pos> <when_ms>` (its `ReplicaWelcome`, on this machine's clock). With the copy's
/// last commit it says how far behind the copy was at its last contact (a takeover from the copy shows it and `--max-behind` measures
/// it).
pub const HEAD_FILE: &str = "head";
/// ADR-0086 Amendment D: there while the conversation that last wrote [`HEAD_FILE`] agreed on `hub.replica.head.v1`, so the hub's head
/// came with every events frame and the lag at the last contact is known, not a lower bound. Written after that conversation's first
/// head and removed before the first head of one that did not agree (an older hub): [`HEAD_FILE`] never says more than it is.
pub const HEAD_STREAM_FILE: &str = "head-stream";
/// t-3558: the other machines of the group and where the hub last saw each, a line `NODE IP...` for each. A hint for a candidate's round
/// of vote requests, beside the search of the local network; never proof of a machine.
pub const MEMBERS_FILE: &str = "members";
/// The most machines and addresses of one machine a standby keeps (`ReplicaMembers`).
pub const MEMBERS: usize = 16;
const MEMBER_ADDRESSES: usize = 8;

/// Whether another machine could be asked at `ip`: not this machine itself, no group of machines, and no address without a zone it needs.
pub(crate) fn askable(ip: &std::net::IpAddr) -> bool {
    let one = !ip.is_loopback() && !ip.is_unspecified() && !ip.is_multicast();
    one && match ip {
        std::net::IpAddr::V4(v4) => !v4.is_broadcast(),
        std::net::IpAddr::V6(v6) => !v6.is_unicast_link_local(),
    }
}

/// What the hub said of the others, as it is kept: only plain names and addresses that can be asked.
fn members_text(said: &v1::ReplicaMembers) -> String {
    let plain = |b: u8| b.is_ascii_graphic();
    let mut out = String::new();
    for m in said.members.iter().take(MEMBERS) {
        let named = !m.node_id.is_empty() && m.node_id.len() <= 128 && m.node_id.bytes().all(plain);
        let addresses: Vec<String> = m
            .addresses
            .iter()
            .filter_map(|a| a.parse::<std::net::IpAddr>().ok())
            .filter(askable)
            .take(MEMBER_ADDRESSES)
            .map(|ip| ip.to_string())
            .collect();
        if named && !addresses.is_empty() {
            out.push_str(&format!("{} {}\n", m.node_id, addresses.join(" ")));
        }
    }
    out
}

/// The members kept in the standby's folder `dir`, each with an address; none when there is no list or it cannot be read.
pub fn members(dir: &Path) -> Vec<(String, std::net::IpAddr)> {
    let text = std::fs::read_to_string(dir.join(MEMBERS_FILE)).unwrap_or_default();
    let mut out = Vec::new();
    for line in text.lines().take(MEMBERS) {
        let mut words = line.split(' ');
        let Some(node) = words.next() else { continue };
        let ips = words.filter_map(|w| w.parse().ok()).filter(askable);
        out.extend(ips.take(MEMBER_ADDRESSES).map(|ip| (node.to_string(), ip)));
    }
    out
}
/// The copy fenced off by the hub it followed (written by the standby program: `<word> <at_ms>`); removed only by a welcome at the
/// copy's own group and epoch.
pub const FENCED_FILE: &str = "fenced";
/// The one copy kept aside after it diverged.
pub const DIVERGED_FILE: &str = "standby.db.diverged";
/// The highest serial of this machine's grants and withdrawals ever seen, per group: `<group> <serial>`. Raised by every one the copy
/// applies and by a withdrawal taken; never lowered (a snapshot without them, or the copy's deletion, leaves it): a withdrawal below it
/// is an old one replayed (agent-113's review).
pub const SERIAL_FILE: &str = "grant-serial";

/// The most bytes of a table's rows kept while its parts arrive (a hub that never sends the last part cannot fill the memory).
pub const MAX_PENDING_BYTES: usize = 256 << 20;
/// The largest snapshot taken, by default.
pub const MAX_SNAPSHOT_BYTES: u64 = 64 << 30;
/// The space a snapshot always leaves free: 1 GiB, or a tenth of what is free, whichever is more.
pub const SPACE_MARGIN_BYTES: u64 = 1 << 30;

/// Why a message was not applied. The copy is unchanged; the conversation ends and the next one starts from what the copy holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    Events(ReplicaRefusal),
    /// A table outside the export's list, or a tail of a table that does not come by its tail.
    Name(String),
    /// The hub's schema is not this build's.
    Schema {
        hub: u32,
        ours: u32,
    },
    /// A table's columns (or a row's cells) are not the ones this build has.
    Columns(String),
    /// A table applied whole does not have the digest the hub sent.
    Digest(String),
    /// An outcome link whose row is not at `sent` and does not already hold that outcome.
    Outcome(i64),
    /// A part of another table came before the last part of the one being received.
    Order(String),
    /// A snapshot chunk out of order, a size or SHA-256 that does not match, a file that does not verify, another group.
    Snapshot(String),
    /// The hub is of another group than the copy (or this machine's node), or said none.
    Group(String),
    /// The hub follows an older epoch than the copy (or this machine's node).
    Epoch {
        copy: u64,
        hub: u64,
    },
    /// A copy that holds nothing is bound to no group yet: it takes only a snapshot.
    NeedsSnapshot,
    /// F2401: an audit chain link that does not follow the chain the copy holds (a gap, or a hash over another link before it): the hub
    /// is not the one whose chain the copy continues (a hub restored from an older export, say). Counted as a divergence: after
    /// repeats the copy is set aside and made again from a snapshot of the hub it is connected to, which is intended, since the copy
    /// follows whoever is hub.
    Chain(i64),
    /// More than the copy keeps while a table's parts arrive, or a snapshot larger than allowed.
    TooBig(String),
    /// A snapshot that would leave less free space than the margin.
    Space {
        needed: u64,
        free: u64,
    },
}

impl Problem {
    /// A short word for the standby's log and status.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Events(ReplicaRefusal::NotNext { .. }) => "events_not_next",
            Self::Events(ReplicaRefusal::Duplicate { .. }) => "events_duplicate",
            Self::Name(_) => "table_name",
            Self::Schema { .. } => "schema",
            Self::Columns(_) => "columns",
            Self::Digest(_) => "digest",
            Self::Chain(_) => "chain",
            Self::Outcome(_) => "outcome",
            Self::Order(_) => "table_order",
            Self::Snapshot(_) => "snapshot",
            Self::Group(_) => "other_group",
            Self::Epoch { .. } => "older_epoch",
            Self::NeedsSnapshot => "needs_snapshot",
            Self::TooBig(_) => "too_big",
            Self::Space { .. } => "no_space",
        }
    }

    /// Whether the copy and the hub disagree on what the copy holds (a gap, a digest, a row): counted towards setting the copy aside. A
    /// hub of another group or an older epoch, or one that sends too much, is refused instead and the copy kept as it is.
    pub fn diverged(&self) -> bool {
        !matches!(
            self,
            Self::Group(_)
                | Self::Epoch { .. }
                | Self::NeedsSnapshot
                | Self::TooBig(_)
                | Self::Space { .. }
        )
    }
}

/// How a file replaces another durably (`agora_platform::rename_replace_durable` in the program; a plain rename in tests: this crate
/// does not reach the platform crate).
pub type Replace = dyn Fn(&Path, &Path) -> std::io::Result<()> + Send + Sync;

struct Pending {
    name: String,
    columns: Vec<String>,
    rows: Vec<ReplicaRow>,
    bytes: usize,
}

/// How the free space of a folder is asked.
pub type FreeSpace = dyn Fn(&Path) -> std::io::Result<u64> + Send + Sync;

/// How much a hub may make the copy hold, and how free space is asked (`agora_platform::free_space` in the program; not asked in tests).
pub struct Limits {
    pub pending_bytes: usize,
    pub snapshot_bytes: u64,
    pub free_space: Option<Box<FreeSpace>>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            pending_bytes: MAX_PENDING_BYTES,
            snapshot_bytes: MAX_SNAPSHOT_BYTES,
            free_space: None,
        }
    }
}

struct Incoming {
    file: std::fs::File,
    written: u64,
    size: Option<u64>,
    hash: Sha256,
}

/// A standby's copy, open.
pub struct Copy {
    dir: PathBuf,
    store: Option<SqliteStore>,
    replace: Box<Replace>,
    epoch: u64,
    feed_seq: u64,
    /// The group and epoch of the `ReplicaWelcome` this conversation follows.
    following: Option<(String, u64)>,
    /// The group and epoch this machine's node follows (its kept hub record), when it keeps one: no hub of another group or an older
    /// epoch feeds the copy, a cold one included.
    expected: Option<(String, u64)>,
    /// This machine's node id, whose grants and withdrawals raise the floor ([`SERIAL_FILE`]).
    node: Option<String>,
    limits: Limits,
    pending: Option<Pending>,
    incoming: Option<Incoming>,
    /// This conversation agreed on `hub.replica.head.v1` (ADR-0086 Amendment D): the hub's head comes with its events.
    head_on_stream: bool,
    /// Serials (the highest of each group) not in the floor's file yet, as it cannot be read: raised once it can be. The conversation
    /// goes on meanwhile: a standby that stopped copying for it would be worse off, and no withdrawal is taken until then
    /// ([`grant_floor`]). A restart finds them again in the copy's log ([`Self::watch_grants`]).
    owed: std::collections::BTreeMap<String, u64>,
    /// That the floor cannot be read was said in the log.
    owed_said: bool,
}

fn io(e: std::io::Error) -> StoreError {
    StoreError(e.to_string())
}

fn schema() -> u32 {
    crate::store::REPLICA_SCHEMA
}

impl Copy {
    /// Opens the copy in `dir`, a folder only this machine's user can enter. Where there is none, it makes no file: an empty store in
    /// memory says what it holds (nothing, so the hub sends a snapshot), and the copy's file appears only with that snapshot. A standby
    /// the hub refuses or whose permission was withdrawn then leaves no copy behind (CI run 47345581791: an empty file made at every
    /// retry after a withdrawal was then "kept").
    pub fn open(dir: &Path, replace: Box<Replace>) -> Result<Self, StoreError> {
        let _ = std::fs::remove_file(dir.join(INCOMING_FILE));
        let file = dir.join(COPY_FILE);
        let store = if file.exists() {
            SqliteStore::open(&file)?
        } else {
            SqliteStore::open_in_memory()?
        };
        let (epoch, feed_seq) = std::fs::read_to_string(dir.join(POSITION_FILE))
            .ok()
            .and_then(|t| {
                let mut it = t.split_whitespace().map(str::parse::<u64>);
                Some((it.next()?.ok()?, it.next()?.ok()?))
            })
            .unwrap_or((0, 0));
        Ok(Self {
            dir: dir.to_path_buf(),
            store: Some(store),
            replace,
            epoch,
            feed_seq,
            following: None,
            expected: None,
            node: None,
            limits: Limits::default(),
            pending: None,
            incoming: None,
            head_on_stream: false,
            owed: Default::default(),
            owed_said: false,
        })
    }

    /// The group and epoch this machine's node follows (from its kept hub record).
    pub fn expect(&mut self, group: String, epoch: u64) {
        self.expected = Some((group, epoch));
    }

    pub fn set_limits(&mut self, limits: Limits) {
        self.limits = limits;
    }

    /// ADR-0086 Amendment D: whether this conversation agreed on `hub.replica.head.v1` (both sides offered it in `Hello`), so the hub
    /// sends its head with each events frame. Said before the welcome is applied.
    pub fn set_head_on_stream(&mut self, on: bool) {
        self.head_on_stream = on;
    }

    /// ADR-0086 Amendment D: the hub's head as an events frame carried it, kept once the frame is committed (never below the copy's
    /// last position: a head is at least what was sent). Only in a conversation that agreed on it; otherwise the head stays the
    /// welcome's.
    pub fn stream_head(&self, head_pos: u64) -> Result<(), StoreError> {
        if !self.head_on_stream {
            return Ok(());
        }
        let last = self.max("SELECT MAX(pos) FROM events")?;
        self.save_head(head_pos.max(last))
    }

    /// t-3558: the other machines of the group, as the hub says them now, for [`members`]. Only a hint, so one that cannot be written is
    /// not a fault of the copy.
    pub fn keep_members(&self, said: &v1::ReplicaMembers) {
        let _ = agora_platform::write_private(
            &self.dir.join(MEMBERS_FILE),
            members_text(said).as_bytes(),
        );
    }

    /// [`HEAD_STREAM_FILE`] as this conversation is: written (durably) when it agreed on the head on the stream, removed otherwise.
    fn mark_head_source(&self) -> Result<(), StoreError> {
        let mark = self.dir.join(HEAD_STREAM_FILE);
        if self.head_on_stream {
            let tmp = self.dir.join(format!("{HEAD_STREAM_FILE}.new"));
            let mut f = std::fs::File::create(&tmp).map_err(io)?;
            writeln!(f, "stream").map_err(io)?;
            f.sync_all().map_err(io)?;
            drop(f);
            (self.replace)(&tmp, &mark).map_err(io)
        } else {
            match std::fs::remove_file(&mark) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(e)),
                _ => Ok(()),
            }
        }
    }

    /// The copy's group, as its own settings say (empty for a copy that holds nothing yet).
    pub fn group(&self) -> Result<String, StoreError> {
        Ok(self
            .store()?
            .setting(crate::hub_record::GROUP_KEY)?
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default())
    }

    /// The epoch the copy follows.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Watches this machine's grants and withdrawals (`node_id`): the floor ([`SERIAL_FILE`]) is raised now from every one the copy's
    /// log holds, and then from every one it applies.
    pub fn watch_grants(&mut self, node_id: &str) -> Result<(), StoreError> {
        self.node = Some(node_id.to_string());
        let mut seen = Vec::new();
        {
            use prost::Message;
            let conn = self.store()?.lock()?;
            let mut st = conn.prepare("SELECT payload FROM events")?;
            let mut rows = st.query([])?;
            while let Some(r) = rows.next()? {
                let payload: Vec<u8> = r.get(0)?;
                if let Ok(e) = v1::Event::decode(payload.as_slice()) {
                    seen.extend(grant_of(&e, node_id));
                }
            }
        }
        for (group, serial) in seen {
            self.owe(group, serial);
        }
        self.raise_owed()
    }

    /// Raises the floor to every serial owed, or keeps them while its file cannot be read.
    fn raise_owed(&mut self) -> Result<(), StoreError> {
        for (group, serial) in std::mem::take(&mut self.owed) {
            if let Err(e) = read_grant_floor(&self.dir, &group) {
                self.owed.insert(group, serial);
                if !std::mem::replace(&mut self.owed_said, true) {
                    crate::log_line!(
                        "standby: {SERIAL_FILE} cannot be read ({e}): no withdrawal is taken until it can be"
                    );
                }
                continue;
            }
            if std::mem::take(&mut self.owed_said) {
                crate::log_line!("standby: {SERIAL_FILE} can be read again");
            }
            raise_grant_floor(&self.dir, &group, serial, &*self.replace)?;
        }
        Ok(())
    }

    fn owe(&mut self, group: String, serial: u64) {
        let owed = self.owed.entry(group).or_default();
        *owed = serial.max(*owed);
    }

    fn store(&self) -> Result<&SqliteStore, StoreError> {
        self.store
            .as_ref()
            .ok_or_else(|| StoreError("the copy is being replaced".into()))
    }

    /// The copy's store (tests and `agora status` read it).
    pub fn store_ref(&self) -> Option<&SqliteStore> {
        self.store.as_ref()
    }

    fn save_position(&self) -> Result<(), StoreError> {
        let tmp = self.dir.join(format!("{POSITION_FILE}.new"));
        let mut f = std::fs::File::create(&tmp).map_err(io)?;
        writeln!(f, "{} {}", self.epoch, self.feed_seq).map_err(io)?;
        f.sync_all().map_err(io)?;
        drop(f);
        (self.replace)(&tmp, &self.dir.join(POSITION_FILE)).map_err(io)
    }

    fn save_head(&self, last_pos: u64) -> Result<(), StoreError> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        let tmp = self.dir.join(format!("{HEAD_FILE}.new"));
        let mut f = std::fs::File::create(&tmp).map_err(io)?;
        writeln!(f, "{last_pos} {now}").map_err(io)?;
        f.sync_all().map_err(io)?;
        drop(f);
        (self.replace)(&tmp, &self.dir.join(HEAD_FILE)).map_err(io)
    }

    fn max(&self, sql: &str) -> Result<u64, StoreError> {
        let conn = self.store()?.lock()?;
        let v: Option<i64> = conn.query_row(sql, [], |r| r.get(0))?;
        Ok(v.and_then(|v| u64::try_from(v).ok()).unwrap_or(0))
    }

    /// What the copy holds now, as the standby's acknowledgement says it.
    pub fn marks(&self) -> Result<v1::ReplicaAck, StoreError> {
        Ok(v1::ReplicaAck {
            pos: self.max("SELECT MAX(pos) FROM events")?,
            feed_seq: self.feed_seq,
            audit_id: self.max("SELECT MAX(id) FROM audit")?,
            chain_seq: self.max("SELECT MAX(seq) FROM audit_chain")?,
        })
    }

    /// The `ReplicaHello` for what the copy holds: its group (as its own settings say), the epoch it follows, its positions, and the
    /// schema this build writes.
    pub fn hello(&self) -> Result<v1::ReplicaHello, StoreError> {
        let group = self.group()?;
        let m = self.marks()?;
        // ADR-0086 Amendment D: the hash of the copy's event at its position, in the stream's form (as the hub hashes its own), so
        // the hub continues the copy only as a prefix of its log; sent only when this conversation agreed on the head.
        let last_event_hash = if self.head_on_stream && m.pos > 0 {
            let conn = self.store()?.lock()?;
            replica::last_event_hash(replica::event_at(&conn, m.pos)?)
        } else {
            Vec::new()
        };
        Ok(v1::ReplicaHello {
            epoch: if group.is_empty() { 0 } else { self.epoch },
            group_id: group,
            after_pos: m.pos,
            feed_seq: m.feed_seq,
            schema_version: schema(),
            audit_after_id: m.audit_id,
            chain_after_seq: m.chain_seq,
            last_event_hash,
        })
    }

    /// The hub's answer to the hello: the group and epoch this conversation follows; a snapshot starts when it says so. Refused (the
    /// copy kept as it is) when it names no group, another group than the copy's or this machine's node's, or an older epoch than theirs
    /// (agent-113's review: a hub of another group, or an older hub with the same CA, must not feed the copy).
    pub fn welcome(&mut self, w: &v1::ReplicaWelcome) -> Result<Result<(), Problem>, StoreError> {
        if w.group_id.is_empty() {
            return Ok(Err(Problem::Group(String::new())));
        }
        let own = self.group()?;
        let bounds = [
            (!own.is_empty()).then(|| (own.clone(), self.epoch)),
            self.expected.clone(),
        ];
        for (group, epoch) in bounds.into_iter().flatten() {
            if !group.is_empty() && w.group_id != group {
                return Ok(Err(Problem::Group(w.group_id.clone())));
            }
            if w.epoch < epoch {
                return Ok(Err(Problem::Epoch {
                    copy: epoch,
                    hub: w.epoch,
                }));
            }
        }
        if own.is_empty() && !w.snapshot {
            return Ok(Err(Problem::NeedsSnapshot));
        }
        // The head and its mark, in the order that never says more than is true when only the first is written: a head on the stream is
        // written before its mark, and a mark that no longer holds is removed before the welcome's head.
        if self.head_on_stream {
            self.save_head(w.last_pos)?;
            self.mark_head_source()?;
        } else {
            self.mark_head_source()?;
            self.save_head(w.last_pos)?;
        }
        // A hub of the copy's own group at its own epoch: whatever fenced the copy off before no longer holds.
        if !own.is_empty() && w.group_id == own && w.epoch == self.epoch {
            match std::fs::remove_file(self.dir.join(FENCED_FILE)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io(e)),
                _ => {}
            }
        }
        self.following = Some((w.group_id.clone(), w.epoch));
        self.pending = None;
        if w.snapshot {
            let path = self.dir.join(INCOMING_FILE);
            let _ = std::fs::remove_file(&path);
            let file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(io)?;
            self.incoming = Some(Incoming {
                file,
                written: 0,
                size: None,
                hash: Sha256::new(),
            });
        } else {
            self.epoch = w.epoch;
            self.save_position()?;
        }
        Ok(Ok(()))
    }

    /// One chunk of a snapshot, in order. On the last one the file is checked (its size, its SHA-256, SQLite's integrity check, this
    /// build's schema, the group the hub said) and replaces the copy durably. `Ok(Ok(true))`: installed.
    pub fn snapshot_chunk(
        &mut self,
        c: &v1::ReplicaSnapshotChunk,
    ) -> Result<Result<bool, Problem>, StoreError> {
        let Some(inc) = self.incoming.as_mut() else {
            return Ok(Err(Problem::Snapshot("chunk without a snapshot".into())));
        };
        let incoming = self.dir.join(INCOMING_FILE);
        let drop_incoming = |copy: &mut Self, p: Problem| {
            copy.incoming = None;
            let _ = std::fs::remove_file(&incoming);
            Ok(Err(p))
        };
        if c.offset != inc.written {
            let why = format!("chunk at {} after {}", c.offset, inc.written);
            return drop_incoming(self, Problem::Snapshot(why));
        }
        // The size is the first chunk's, checked against the limit and the free space before anything is written; it never changes
        // after, and nothing past it is taken (agent-113's review: a hub cannot fill the disk).
        match inc.size {
            Some(size) if size != c.size => {
                return drop_incoming(self, Problem::Snapshot("its size changed".into()));
            }
            Some(_) => {}
            None => {
                if c.size > self.limits.snapshot_bytes {
                    return drop_incoming(self, Problem::TooBig("snapshot".into()));
                }
                if let Some(free) = self.limits.free_space.as_ref() {
                    let free = free(&self.dir).map_err(io)?;
                    let margin = SPACE_MARGIN_BYTES.max(free / 10);
                    if c.size.saturating_add(margin) > free {
                        return drop_incoming(
                            self,
                            Problem::Space {
                                needed: c.size,
                                free,
                            },
                        );
                    }
                }
                inc.size = Some(c.size);
            }
        }
        let Some(inc) = self.incoming.as_mut() else {
            return Ok(Ok(false));
        };
        if inc.written.saturating_add(c.bytes.len() as u64) > c.size {
            return drop_incoming(self, Problem::Snapshot("more than its size".into()));
        }
        inc.file.write_all(&c.bytes).map_err(io)?;
        inc.hash.update(&c.bytes);
        inc.written += c.bytes.len() as u64;
        if !c.last {
            return Ok(Ok(false));
        }
        let Some(inc) = self.incoming.take() else {
            return Ok(Ok(false));
        };
        let incoming = self.dir.join(INCOMING_FILE);
        let refuse = |why: String| {
            let _ = std::fs::remove_file(&incoming);
            Ok(Err(Problem::Snapshot(why)))
        };
        if inc.written != c.size {
            return refuse(format!("{} bytes of {}", inc.written, c.size));
        }
        if inc.hash.finalize().to_vec() != c.sha256 {
            return refuse("sha256".into());
        }
        inc.file.sync_all().map_err(io)?;
        drop(inc.file);
        if let Err(e) = crate::store::verify(&incoming) {
            return refuse(e.0);
        }
        let group: Option<Vec<u8>> = {
            let conn = crate::store::open_reader(&incoming)?;
            let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
            if version != crate::store::SCHEMA_VERSION {
                drop(conn);
                return refuse(format!("schema {version}"));
            }
            conn.query_row(
                "SELECT value FROM settings WHERE key = ?1",
                [crate::hub_record::GROUP_KEY],
                |r| r.get(0),
            )
            .optional()?
        };
        // The welcome's group is never empty (it is refused otherwise), and the snapshot must be of it.
        let (want, epoch) = self.following.clone().unwrap_or_default();
        if want.is_empty() || group.as_deref() != Some(want.as_bytes()) {
            return refuse("another group".into());
        }
        // The copy's own connection closes before its file is replaced (Windows cannot replace an open file); its WAL goes with it. Only
        // the standby opens its copy (`agora status` reads its `state` and `acked` files): a WAL left beside the file belongs to the old
        // copy and must not be read with the new one.
        self.store = None;
        let copy = self.dir.join(COPY_FILE);
        for ext in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", copy.display()));
        }
        (self.replace)(&incoming, &copy).map_err(io)?;
        self.store = Some(SqliteStore::open(&copy)?);
        self.epoch = epoch;
        self.feed_seq = 0;
        self.save_position()?;
        if let Some(node) = self.node.clone() {
            self.watch_grants(&node)?;
        }
        Ok(Ok(true))
    }

    /// Events, at the positions the hub stored them, in one transaction ([`SqliteStore::append_replica`]).
    pub fn events(&mut self, e: &v1::ReplicaEvents) -> Result<Result<(), Problem>, StoreError> {
        let stored: Vec<StoredEvent> = e
            .events
            .iter()
            .map(|p| {
                use prost::Message;
                let event = p.event.clone().unwrap_or_default();
                StoredEvent {
                    pos: p.pos,
                    producer: event.producer_id.clone(),
                    seq: event.seq,
                    at_ms: event.at_ms,
                    payload: event.encode_to_vec(),
                }
            })
            .collect();
        if let Err(p) = self.store()?.append_replica(&stored)? {
            return Ok(Err(Problem::Events(p)));
        }
        if let Some(node) = self.node.clone() {
            for p in &e.events {
                if let Some((group, serial)) = p.event.as_ref().and_then(|e| grant_of(e, &node)) {
                    self.owe(group, serial);
                }
            }
        }
        self.raise_owed()?;
        Ok(Ok(()))
    }

    /// One part of a table. A tail (`append`) is applied at once; a whole table when its last part came, then checked against its
    /// digest. `Ok(Ok(true))`: something was committed (the standby acknowledges).
    pub fn table(&mut self, t: v1::ReplicaTable) -> Result<Result<bool, Problem>, StoreError> {
        if !replica::replicable(&t.name) {
            return Ok(Err(Problem::Name(t.name)));
        }
        if t.schema_version != schema() {
            return Ok(Err(Problem::Schema {
                hub: t.schema_version,
                ours: schema(),
            }));
        }
        let own = {
            let conn = self.store()?.lock()?;
            replica::columns(&conn, &t.name)?
        };
        if own != t.columns || t.rows.iter().any(|r| r.cells.len() != own.len()) {
            return Ok(Err(Problem::Columns(t.name)));
        }
        if t.append {
            if !replica::TAIL_TABLES.contains(&t.name.as_str()) {
                return Ok(Err(Problem::Name(t.name)));
            }
            if let Err(p) = self.append(&t.name, &t.columns, &t.rows)? {
                return Ok(Err(p));
            }
            // A round counts as applied only once its last frame is committed (`round_last`): what the acknowledgement says.
            if t.round_last {
                self.feed_seq = self.feed_seq.max(t.feed_seq);
                self.save_position()?;
            }
            return Ok(Ok(true));
        }
        if replica::TAIL_TABLES.contains(&t.name.as_str()) {
            return Ok(Err(Problem::Name(t.name)));
        }
        let bytes: usize = t.rows.iter().map(prost::Message::encoded_len).sum();
        match &mut self.pending {
            Some(p) if p.name != t.name => return Ok(Err(Problem::Order(t.name))),
            Some(p) => {
                p.bytes = p.bytes.saturating_add(bytes);
                p.rows.extend(t.rows);
            }
            None => {
                self.pending = Some(Pending {
                    name: t.name.clone(),
                    columns: t.columns,
                    rows: t.rows,
                    bytes,
                })
            }
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.bytes > self.limits.pending_bytes)
        {
            self.pending = None;
            return Ok(Err(Problem::TooBig(t.name)));
        }
        if !t.last {
            return Ok(Ok(false));
        }
        let Some(p) = self.pending.take() else {
            return Ok(Ok(false));
        };
        {
            let mut conn = self.store()?.lock()?;
            let tx = crate::store::write_tx(&mut conn)?;
            // A producer's numbering never goes down in the copy (agent-113's ruling): the events streamed since the hub read this
            // table may have raised it past the rows sent. What the copy held is kept to raise them again below.
            let held: Vec<(String, i64)> = if p.name == "producers" {
                tx.prepare("SELECT producer, last_seq FROM producers")?
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<_, _>>()?
            } else {
                Vec::new()
            };
            tx.execute(&format!("DELETE FROM {}", quoted(&p.name)), [])?;
            insert_rows(&tx, &p.name, &p.columns, &p.rows)?;
            // Checked before the commit, on exactly the hub's rows: a table whose digest does not match is never kept (the transaction
            // rolls back).
            if replica::table_digest(&tx, &p.name)? != t.digest {
                return Ok(Err(Problem::Digest(p.name)));
            }
            // F2400 (agent-182's replication audit): the copy's number for a producer is never past the events it holds, and never lowered.
            // The hub reads this table after the stream's last look, so a row sent can be ahead of the events the copy has yet; taken as
            // it was, a takeover from the copy would answer the machine's resend of such an event as a duplicate and lose it. Each
            // producer sent becomes `max(held, min(sent, its highest event here))`; the rest arrives with the stream, and `append_replica`
            // raises the number as each event is stored. This relies on the hub never raising a producer's number without storing that
            // event (docs/design/hub-replication.md §6). A producer the copy held but the hub no longer sends keeps its number only with
            // events behind it here (agent-113's review: a row the hub removed, with nothing behind it here, stays removed).
            if p.name == "producers" {
                let sent: Vec<(String, i64)> = tx
                    .prepare("SELECT producer, last_seq FROM producers")?
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<_, _>>()?;
                let held: std::collections::HashMap<String, i64> = held.into_iter().collect();
                tx.execute("DELETE FROM producers", [])?;
                let mut insert =
                    tx.prepare("INSERT INTO producers (producer, last_seq) VALUES (?1, ?2)")?;
                let mut highest =
                    tx.prepare("SELECT COALESCE(MAX(seq), 0) FROM events WHERE producer = ?1")?;
                for (producer, sent_seq) in &sent {
                    let top: i64 = highest.query_row([producer], |r| r.get(0))?;
                    let kept = held.get(producer).copied();
                    let seq = kept.unwrap_or(0).max((*sent_seq).min(top));
                    if seq > 0 || kept.is_some() {
                        insert.execute(params![producer, seq])?;
                    }
                }
                for (producer, kept) in &held {
                    if sent.iter().any(|(p, _)| p == producer) {
                        continue;
                    }
                    let top: i64 = highest.query_row([producer], |r| r.get(0))?;
                    if top > 0 {
                        insert.execute(params![producer, kept])?;
                    }
                }
            }
            tx.commit()?;
        }
        if t.round_last {
            self.feed_seq = self.feed_seq.max(t.feed_seq);
            self.save_position()?;
        }
        Ok(Ok(true))
    }

    /// The audit trail's tail: rows added; links added, an outcome link also setting its row's outcome from `sent` (nothing when the row
    /// already holds it, as when the row came after its outcome changed); in one transaction.
    fn append(
        &self,
        name: &str,
        columns: &[String],
        rows: &[ReplicaRow],
    ) -> Result<Result<(), Problem>, StoreError> {
        let mut conn = self.store()?.lock()?;
        let tx = crate::store::write_tx(&mut conn)?;
        // F2401: the links this part adds follow the last one the copy holds (checked below, after the rows and outcomes are in).
        let first_link: i64 = if name == "audit_chain" {
            tx.query_row(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM audit_chain",
                [],
                |r| r.get(0),
            )?
        } else {
            0
        };
        insert_rows(&tx, name, columns, rows)?;
        if name == "audit_chain" {
            let at = |c: &str| columns.iter().position(|x| x == c);
            let (Some(kind), Some(id), Some(outcome), Some(signer)) = (
                at("kind"),
                at("audit_id"),
                at("outcome"),
                at("signer_verified"),
            ) else {
                return Ok(Err(Problem::Columns(name.to_string())));
            };
            for r in rows {
                if text(&r.cells[kind]) != Some("outcome") {
                    continue;
                }
                let (Some(audit_id), Some(outcome), Some(signer)) = (
                    int(&r.cells[id]),
                    text(&r.cells[outcome]),
                    int(&r.cells[signer]),
                ) else {
                    return Ok(Err(Problem::Columns(name.to_string())));
                };
                tx.execute(
                    "UPDATE audit SET outcome = ?2, signer_verified = ?3 WHERE id = ?1 AND outcome = 'sent'",
                    params![audit_id, outcome, signer],
                )?;
                let now: Option<(String, i64)> = tx
                    .query_row(
                        "SELECT outcome, signer_verified FROM audit WHERE id = ?1",
                        [audit_id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                if now.as_ref().map(|(o, s)| (o.as_str(), *s)) != Some((outcome, signer)) {
                    return Ok(Err(Problem::Outcome(audit_id)));
                }
            }
            if let Some(seq) = crate::audit_chain::first_not_following(&tx, first_link)? {
                return Ok(Err(Problem::Chain(seq)));
            }
        }
        tx.commit()?;
        Ok(Ok(()))
    }
}

/// `node_id`'s grant or withdrawal in `e`, as its group and serial.
fn grant_of(e: &v1::Event, node_id: &str) -> Option<(String, u64)> {
    match &e.body {
        Some(v1::event::Body::StandbyGrantChanged(c)) => c
            .grant
            .as_ref()
            .filter(|g| g.node_id == node_id)
            .map(|g| (g.group_id.clone(), g.serial)),
        _ => None,
    }
}

/// The floor for `group` ([`SERIAL_FILE`]; 0 when none is kept for it). While the file cannot be read every serial is below it, so no
/// older withdrawal passes for a new one.
pub fn grant_floor(dir: &Path, group: &str) -> u64 {
    read_grant_floor(dir, group).unwrap_or(u64::MAX)
}

fn read_grant_floor(dir: &Path, group: &str) -> std::io::Result<u64> {
    let text = match std::fs::read_to_string(dir.join(SERIAL_FILE)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        read => read?,
    };
    let mut it = text.split_whitespace();
    let serial = (it.next() == Some(group))
        .then(|| it.next()?.parse().ok())
        .flatten();
    Ok(serial.unwrap_or(0))
}

/// Raises the floor for `group` to `serial` when it is higher (a floor kept for another group is replaced: the machine follows one).
pub fn raise_grant_floor(
    dir: &Path,
    group: &str,
    serial: u64,
    replace: &Replace,
) -> Result<(), StoreError> {
    if group.is_empty() || serial <= read_grant_floor(dir, group).map_err(io)? {
        return Ok(());
    }
    let tmp = dir.join(format!("{SERIAL_FILE}.new"));
    let mut f = std::fs::File::create(&tmp).map_err(io)?;
    writeln!(f, "{group} {serial}").map_err(io)?;
    f.sync_all().map_err(io)?;
    drop(f);
    replace(&tmp, &dir.join(SERIAL_FILE)).map_err(io)
}

/// SQLite's files beside a database: its write-ahead log, that log's index, and a rollback journal.
pub const SQLITE_BESIDE: [&str; 3] = ["-wal", "-shm", "-journal"];

/// Writes what the copy's write-ahead log holds into its database file. Whether it did: a file SQLite cannot open, or one still in use,
/// keeps its log as it is.
pub fn fold_log(dir: &Path) -> bool {
    let copy = dir.join(COPY_FILE);
    // Never made here: a missing copy is nothing to fold.
    let Ok(conn) = rusqlite::Connection::open_with_flags(
        &copy,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return false;
    };
    // Else the close itself folds what it can and deletes the log, also one it could not read.
    if conn
        .set_db_config(
            rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE,
            true,
        )
        .is_err()
    {
        return false;
    }
    let folded = conn
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
            r.get::<_, i64>(0)
        })
        .is_ok_and(|busy| busy == 0);
    let folded = conn.close().is_ok() && folded;
    if folded {
        // Empty now. A rollback journal stays: SQLite deletes one it has played back, so one still here is still needed.
        for ext in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(dir.join(format!("{COPY_FILE}{ext}")));
        }
    }
    folded
}

/// Removes the copy and everything beside it (the owner's verified withdrawal only): [`delete_copy_only`] and a copy set aside after
/// it diverged, also one whose move was cut short (`.new`), each with its SQLite files.
pub fn delete(dir: &Path) {
    delete_copy_only(dir);
    for name in [DIVERGED_FILE.to_string(), format!("{DIVERGED_FILE}.new")] {
        let _ = std::fs::remove_file(dir.join(&name));
        for ext in SQLITE_BESIDE {
            let _ = std::fs::remove_file(dir.join(format!("{name}{ext}")));
        }
    }
}

/// Removes the copy (its database, WAL, a snapshot being received, the position), leaving a copy set aside after it diverged.
pub fn delete_copy_only(dir: &Path) {
    let position_new = format!("{POSITION_FILE}.new");
    for name in [
        COPY_FILE,
        INCOMING_FILE,
        POSITION_FILE,
        position_new.as_str(),
        HEAD_FILE,
        HEAD_STREAM_FILE,
        MEMBERS_FILE,
    ] {
        let _ = std::fs::remove_file(dir.join(name));
    }
    for ext in ["-wal", "-shm", "-journal"] {
        let _ = std::fs::remove_file(dir.join(format!("{COPY_FILE}{ext}")));
    }
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn text(c: &ReplicaCell) -> Option<&str> {
    match &c.value {
        Some(Value::Text(t)) => Some(t),
        _ => None,
    }
}

fn int(c: &ReplicaCell) -> Option<i64> {
    match &c.value {
        Some(Value::Integer(i)) => Some(*i),
        _ => None,
    }
}

fn insert_rows(
    tx: &rusqlite::Transaction<'_>,
    name: &str,
    columns: &[String],
    rows: &[ReplicaRow],
) -> Result<(), StoreError> {
    if rows.is_empty() {
        return Ok(());
    }
    let cols: Vec<String> = columns.iter().map(|c| quoted(c)).collect();
    let marks: Vec<String> = (1..=columns.len()).map(|i| format!("?{i}")).collect();
    let mut st = tx.prepare(&format!(
        "INSERT INTO {} ({}) VALUES ({})",
        quoted(name),
        cols.join(", "),
        marks.join(", ")
    ))?;
    for r in rows {
        let values: Vec<rusqlite::types::Value> = r
            .cells
            .iter()
            .map(|c| match &c.value {
                None | Some(Value::Null(_)) => rusqlite::types::Value::Null,
                Some(Value::Integer(i)) => rusqlite::types::Value::Integer(*i),
                Some(Value::Real(f)) => rusqlite::types::Value::Real(*f),
                Some(Value::Text(t)) => rusqlite::types::Value::Text(t.clone()),
                Some(Value::Blob(b)) => rusqlite::types::Value::Blob(b.clone()),
            })
            .collect();
        st.execute(rusqlite::params_from_iter(values))?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::replica::tests::{hub_with_standby, Scratch};
    use crate::server::{serve_replica, ReplicaTiming};
    use crate::store::{Append, EventStore, SqliteStore};
    use agora_protocol::frame::{kinds, Frame, STREAM_CONTROL, STREAM_EVENTS};
    use prost::Message;
    use std::sync::Arc;
    use std::time::Duration;

    fn frame(stream_id: u32, kind: u8, payload: Vec<u8>) -> Frame {
        Frame {
            stream_id,
            kind,
            seq: None,
            payload,
        }
    }

    fn event(seq: u64) -> Vec<u8> {
        v1::Event {
            producer_id: "n1".into(),
            seq,
            at_ms: 1000 + seq,
            body: Some(v1::event::Body::NodeOnline(v1::NodeOnline {
                node_id: "n1".into(),
                hostname: "h".into(),
                ..Default::default()
            })),
        }
        .encode_to_vec()
    }

    fn apply(copy: &mut Copy, f: &Frame) {
        match f.kind {
            kinds::REPLICA_WELCOME => copy
                .welcome(&v1::ReplicaWelcome::decode(f.payload.as_slice()).unwrap())
                .unwrap()
                .unwrap(),
            kinds::REPLICA_SNAPSHOT_CHUNK => {
                copy.snapshot_chunk(
                    &v1::ReplicaSnapshotChunk::decode(f.payload.as_slice()).unwrap(),
                )
                .unwrap()
                .unwrap();
            }
            kinds::REPLICA_EVENTS => copy
                .events(&v1::ReplicaEvents::decode(f.payload.as_slice()).unwrap())
                .unwrap()
                .unwrap(),
            kinds::REPLICA_TABLE => {
                copy.table(v1::ReplicaTable::decode(f.payload.as_slice()).unwrap())
                    .unwrap()
                    .unwrap();
            }
            _ => {}
        }
    }

    fn n1_events(f: &Frame) -> Vec<u64> {
        if f.kind != kinds::REPLICA_EVENTS {
            return Vec::new();
        }
        v1::ReplicaEvents::decode(f.payload.as_slice())
            .unwrap()
            .events
            .iter()
            .filter_map(|p| p.event.as_ref())
            .filter(|e| e.producer_id == "n1")
            .map(|e| e.seq)
            .collect()
    }

    /// t-6564: the frames up to the one `done` (called on each, in order) says ends what the step waits for, within a minute. A loaded hub
    /// can pause mid-round longer than any gap, so a step waits for what it checks (a round's last table, the snapshot's last chunk),
    /// never for a silence.
    async fn until(
        conn: &mut agora_protocol::ws::Conn<tokio::io::DuplexStream>,
        what: &str,
        mut done: impl FnMut(&Frame) -> bool,
    ) -> Vec<Frame> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        let mut got = Vec::new();
        loop {
            let f = tokio::time::timeout_at(deadline, conn.recv())
                .await
                .unwrap_or_else(|_| panic!("{what} within a minute; got {} frames", got.len()))
                .unwrap()
                .unwrap();
            let end = done(&f);
            got.push(f);
            if end {
                return got;
            }
        }
    }

    /// The table that ends a feed round.
    fn round_last(f: &Frame) -> bool {
        f.kind == kinds::REPLICA_TABLE
            && v1::ReplicaTable::decode(f.payload.as_slice())
                .unwrap()
                .round_last
    }

    /// The snapshot's last chunk.
    fn snapshot_last(f: &Frame) -> bool {
        f.kind == kinds::REPLICA_SNAPSHOT_CHUNK
            && v1::ReplicaSnapshotChunk::decode(f.payload.as_slice())
                .unwrap()
                .last
    }

    /// n1's number in a `producers` table frame, as the hub's table says it (before the copy's own cap on what it holds).
    fn producers_n1(f: &Frame) -> Option<i64> {
        if f.kind != kinds::REPLICA_TABLE {
            return None;
        }
        let t = v1::ReplicaTable::decode(f.payload.as_slice()).unwrap();
        if t.name != "producers" {
            return None;
        }
        t.rows.iter().find_map(|r| {
            match (
                r.cells.first()?.value.as_ref()?,
                r.cells.get(1)?.value.as_ref()?,
            ) {
                (Value::Text(p), Value::Integer(n)) if p == "n1" => Some(*n),
                _ => None,
            }
        })
    }

    fn producers_table(f: &Frame) -> bool {
        f.kind == kinds::REPLICA_TABLE
            && v1::ReplicaTable::decode(f.payload.as_slice()).unwrap().name == "producers"
    }

    fn copy_last_seq(dir: &Path) -> Option<i64> {
        rusqlite::Connection::open(dir.join(COPY_FILE))
            .unwrap()
            .query_row(
                "SELECT last_seq FROM producers WHERE producer = 'n1'",
                [],
                |r| r.get(0),
            )
            .optional()
            .unwrap()
    }

    /// F2400 (agent-182's replication audit): the hub reads its `producers` table after the stream's last look, so the round can carry a
    /// producer's number past the events the copy holds yet (frames: events n1 1..4, then producers n1=5, then event 5). A takeover from
    /// the copy right then must still store machine n1's resend of seq 5: the copy never holds a number past its own events (the cap),
    /// and the event raises it once it arrives (`append_replica`).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_copy_never_holds_a_producers_number_past_its_own_events() {
        let dir = Scratch::new("producers-ahead");
        let (hub_dir, copy_dir) = (dir.0.join("hub"), dir.0.join("standby"));
        std::fs::create_dir_all(&hub_dir).unwrap();
        std::fs::create_dir_all(&copy_dir).unwrap();
        let (hub, _) = hub_with_standby(&hub_dir);
        let hub = Arc::new(hub);
        let timing = ReplicaTiming {
            silence: Duration::from_secs(30),
            stall: Duration::from_secs(300),
            feed: Duration::ZERO,
            recheck: Duration::from_millis(100),
        };
        let (client, server) = tokio::io::duplex(4 << 20);
        let serving = {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move {
                let (mut conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
                let first = conn.recv().await.unwrap().unwrap();
                let support = agora_protocol::handshake::Support {
                    generations: vec![1],
                    capabilities: vec![agora_protocol::handshake::HUB_REPLICA_V1.to_string()],
                    required: vec![],
                };
                let _ =
                    serve_replica(conn, first, &hub, &support, "laptop", "s-1", None, timing).await;
            })
        };
        let mut conn = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        let hello = v1::Hello {
            role: v1::Role::Standby as i32,
            protocol_generations: vec![1],
            capabilities: vec![agora_protocol::handshake::HUB_REPLICA_V1.to_string()],
            ..Default::default()
        };
        conn.send(&frame(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
            .await
            .unwrap();
        assert_eq!(conn.recv().await.unwrap().unwrap().kind, kinds::WELCOME);
        let ask = v1::ReplicaHello {
            schema_version: crate::store::REPLICA_SCHEMA,
            ..Default::default()
        };
        conn.send(&frame(
            STREAM_EVENTS,
            kinds::REPLICA_HELLO,
            ask.encode_to_vec(),
        ))
        .await
        .unwrap();
        let mut copy = Copy::open(
            &copy_dir,
            Box::new(|a: &Path, b: &Path| std::fs::rename(a, b)),
        )
        .unwrap();
        // The snapshot; then n1's first four events, all applied, up to the round that follows them: the copy and the hub agree.
        for f in until(&mut conn, "the snapshot", snapshot_last).await {
            apply(&mut copy, &f);
        }
        for seq in 1..=4 {
            assert!(matches!(
                hub.store()
                    .append("n1", seq, 1000 + seq, &event(seq))
                    .unwrap(),
                Append::Applied { .. }
            ));
        }
        // What the step waits for is the state, not a frame of one kind: the copy holds events 1 to 4 (its number for n1 never passes its
        // own events), and the hub's table that says 4 has come. A round that read the producers table (n1 = 4) before event 4's frame was
        // sent ends with that table, and event 4 then arrives alone, in a frame no table follows (a round reads no table when nothing
        // was committed since): waiting for a `round_last` table on the frame that completes the copy waited for one that never came
        // (t-6799, "got 3 frames" once on a busy machine).
        let mut table_four = false;
        until(
            &mut conn,
            "n1's events 1 to 4 and the table that says 4",
            |f| {
                apply(&mut copy, f);
                table_four |= producers_n1(f) == Some(4);
                table_four && copy_last_seq(&copy_dir) == Some(4)
            },
        )
        .await;
        assert_eq!(copy_last_seq(&copy_dir), Some(4));
        // n1's fifth event; the round's producers table is applied before the event's frame, the order the audit saw.
        assert!(matches!(
            hub.store().append("n1", 5, 1005, &event(5)).unwrap(),
            Append::Applied { .. }
        ));
        let (mut fifth_seen, mut table_seen, mut round_seen) = (false, false, false);
        let frames = until(&mut conn, "n1's fifth event and its round", |f| {
            fifth_seen |= n1_events(f).contains(&5);
            table_seen |= producers_table(f);
            round_seen |= round_last(f);
            fifth_seen && table_seen && round_seen
        })
        .await;
        assert!(
            frames.iter().any(producers_table),
            "the round carries the producers table"
        );
        let (fifth, rest): (Vec<Frame>, Vec<Frame>) =
            frames.into_iter().partition(|f| n1_events(f).contains(&5));
        assert_eq!(fifth.len(), 1);
        for f in &rest {
            apply(&mut copy, f);
        }
        assert_eq!(
            copy_last_seq(&copy_dir),
            Some(4),
            "the copy holds no number past its own events"
        );
        // A takeover right now: machine n1's resend of seq 5 is stored on the new hub.
        let export = dir.0.join("export.db");
        let taken = dir.0.join("hub-b.db");
        crate::store::export_from(
            &crate::store::open_reader(&copy_dir.join(COPY_FILE)).unwrap(),
            &export,
        )
        .unwrap();
        crate::store::copy_for_import(&export, &taken).unwrap();
        let b = SqliteStore::open(&taken).unwrap();
        assert!(matches!(
            b.append("n1", 5, 9_999, &event(5)).unwrap(),
            Append::Applied { .. }
        ));
        // The event, once it arrives, raises the copy's number to it.
        apply(&mut copy, &fifth[0]);
        assert_eq!(copy_last_seq(&copy_dir), Some(5));
        drop(conn);
        serving.abort();
    }

    /// A standby conversation with `hub`, the copy saying what it holds (`Copy::hello`): the hub's replication server as the hub runs it.
    async fn attach(
        hub: &Arc<crate::hub::Hub>,
        copy: &Copy,
    ) -> (
        agora_protocol::ws::Conn<tokio::io::DuplexStream>,
        tokio::task::JoinHandle<()>,
    ) {
        let timing = ReplicaTiming {
            silence: Duration::from_secs(30),
            stall: Duration::from_secs(300),
            feed: Duration::ZERO,
            recheck: Duration::from_millis(100),
        };
        let (client, server) = tokio::io::duplex(4 << 20);
        let serving = {
            let hub = Arc::clone(hub);
            tokio::spawn(async move {
                let (mut conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
                let first = conn.recv().await.unwrap().unwrap();
                let support = agora_protocol::handshake::Support {
                    generations: vec![1],
                    capabilities: vec![agora_protocol::handshake::HUB_REPLICA_V1.to_string()],
                    required: vec![],
                };
                let _ =
                    serve_replica(conn, first, &hub, &support, "laptop", "s-1", None, timing).await;
            })
        };
        let mut conn = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        let hello = v1::Hello {
            role: v1::Role::Standby as i32,
            protocol_generations: vec![1],
            capabilities: vec![agora_protocol::handshake::HUB_REPLICA_V1.to_string()],
            ..Default::default()
        };
        conn.send(&frame(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
            .await
            .unwrap();
        assert_eq!(conn.recv().await.unwrap().unwrap().kind, kinds::WELCOME);
        let ask = copy.hello().unwrap();
        conn.send(&frame(
            STREAM_EVENTS,
            kinds::REPLICA_HELLO,
            ask.encode_to_vec(),
        ))
        .await
        .unwrap();
        (conn, serving)
    }

    /// Applies `f` as the standby does and says the problem, if the copy refused it.
    fn try_apply(copy: &mut Copy, f: &Frame) -> Option<Problem> {
        let r = match f.kind {
            kinds::REPLICA_WELCOME => copy
                .welcome(&v1::ReplicaWelcome::decode(f.payload.as_slice()).unwrap())
                .unwrap(),
            kinds::REPLICA_SNAPSHOT_CHUNK => copy
                .snapshot_chunk(&v1::ReplicaSnapshotChunk::decode(f.payload.as_slice()).unwrap())
                .unwrap()
                .map(|_| ()),
            kinds::REPLICA_EVENTS => copy
                .events(&v1::ReplicaEvents::decode(f.payload.as_slice()).unwrap())
                .unwrap(),
            kinds::REPLICA_TABLE => copy
                .table(v1::ReplicaTable::decode(f.payload.as_slice()).unwrap())
                .unwrap()
                .map(|_| ()),
            _ => Ok(()),
        };
        r.err()
    }

    fn audit_row(hub: &crate::hub::Hub, action: &str, outcome: &str) -> i64 {
        crate::audit::Audit::new(hub.store())
            .record(1_000, "hub", action, "laptop", outcome)
            .unwrap()
    }

    fn copy_chain_head(dir: &Path) -> i64 {
        chain_head(&dir.join(COPY_FILE))
    }

    /// The hub's own chain head, in its store's file.
    fn hub_chain_head(dir: &Path) -> i64 {
        chain_head(&dir.join("hub.db"))
    }

    fn chain_head(file: &Path) -> i64 {
        rusqlite::Connection::open(file)
            .unwrap()
            .query_row("SELECT COALESCE(MAX(seq), 0) FROM audit_chain", [], |r| {
                r.get(0)
            })
            .unwrap()
    }

    /// F2401 (i): what the true hub sends follows the copy's chain: the first link after a snapshot is checked against the snapshot's last
    /// link, and a row whose outcome comes later (its row link `sent`, then its outcome link) is no divergence. A link that skips one
    /// is a mismatch, never a skip.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_true_hubs_chain_follows_and_a_gap_does_not() {
        let dir = Scratch::new("chain-follows");
        let (hub_dir, copy_dir) = (dir.0.join("hub"), dir.0.join("standby"));
        std::fs::create_dir_all(&hub_dir).unwrap();
        std::fs::create_dir_all(&copy_dir).unwrap();
        let (hub, _) = hub_with_standby(&hub_dir);
        let hub = Arc::new(hub);
        audit_row(&hub, "before.snapshot", "ok");
        let mut copy = Copy::open(
            &copy_dir,
            Box::new(|a: &Path, b: &Path| std::fs::rename(a, b)),
        )
        .unwrap();
        let (mut conn, serving) = attach(&hub, &copy).await;
        until(&mut conn, "the snapshot", |f| {
            assert_eq!(try_apply(&mut copy, f), None);
            snapshot_last(f)
        })
        .await;
        let seed = copy_chain_head(&copy_dir);
        assert!(seed > 0, "the snapshot brought the chain");
        // A row whose outcome comes later, and a row that ends at once: both follow.
        let late = audit_row(&hub, "later.outcome", "sent");
        audit_row(&hub, "at.once", "ok");
        crate::audit::Audit::new(hub.store())
            .finish(late, "ok")
            .unwrap();
        until(&mut conn, "the three links and their round", |f| {
            assert_eq!(try_apply(&mut copy, f), None, "the true hub's links follow");
            round_last(f) && copy_chain_head(&copy_dir) == seed + 3
        })
        .await;
        assert_eq!(copy_chain_head(&copy_dir), seed + 3);
        // Two more links; the part that carries them is applied without its first link: a gap.
        audit_row(&hub, "one", "ok");
        audit_row(&hub, "two", "ok");
        let mut gap = None;
        until(&mut conn, "the two links and their round", |f| {
            let end = round_last(f);
            if f.kind == kinds::REPLICA_TABLE {
                let mut t = v1::ReplicaTable::decode(f.payload.as_slice()).unwrap();
                if t.name == "audit_chain" && t.rows.len() >= 2 {
                    t.rows.remove(0);
                    gap = Some(copy.table(t).unwrap());
                    return end;
                }
            }
            assert_eq!(try_apply(&mut copy, f), None);
            end && gap.is_some()
        })
        .await;
        assert_eq!(
            gap,
            Some(Err(Problem::Chain(seed + 4))),
            "a skipped link is a mismatch"
        );
        assert_eq!(
            copy_chain_head(&copy_dir),
            seed + 3,
            "nothing of the refused part was kept"
        );
        assert!(Problem::Chain(1).diverged());
        assert_eq!(Problem::Chain(1).word(), "chain");
        drop(conn);
        serving.abort();
    }

    /// ADR-0019 Amendment C: a hub whose database a release brought up to date in a copy is the same hub to its standby: the copy goes on
    /// from its position, with the audit chain and the tables it has, and gets no snapshot.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_copy_goes_on_after_the_hubs_database_was_raised() {
        let dir = Scratch::new("raised");
        let (hub_dir, copy_dir) = (dir.0.join("hub"), dir.0.join("standby"));
        std::fs::create_dir_all(&hub_dir).unwrap();
        std::fs::create_dir_all(&copy_dir).unwrap();
        let (hub, _) = hub_with_standby(&hub_dir);
        let hub = Arc::new(hub);
        audit_row(&hub, "before.snapshot", "ok");
        let mut copy = Copy::open(
            &copy_dir,
            Box::new(|a: &Path, b: &Path| std::fs::rename(a, b)),
        )
        .unwrap();
        let (mut conn, serving) = attach(&hub, &copy).await;
        until(&mut conn, "the snapshot", |f| {
            assert_eq!(try_apply(&mut copy, f), None);
            snapshot_last(f)
        })
        .await;
        let seed = copy_chain_head(&copy_dir);
        let (group, epoch) = (hub.group_id().unwrap(), hub.hub_epoch());
        drop(conn);
        serving.abort();
        // Its database in a folder of its own: the first hub's tasks may hold theirs for a moment longer.
        let raised_dir = dir.0.join("raised");
        std::fs::create_dir_all(&raised_dir).unwrap();
        let db = raised_dir.join("hub.db");
        hub.store().backup_to(&db).unwrap();
        drop(hub);
        rusqlite::Connection::open(&db)
            .unwrap()
            .execute_batch(
                "ALTER TABLE plugin_grants DROP COLUMN package_sha256; PRAGMA user_version = 28;",
            )
            .unwrap();

        let store = crate::store::SqliteStore::open(&db).unwrap();
        assert!(crate::store::raise::read(&db).is_some(), "not raised");
        let hub = Arc::new(crate::hub::Hub::open(store).unwrap());
        assert_eq!((hub.group_id().unwrap(), hub.hub_epoch()), (group, epoch));
        audit_row(&hub, "after.the.raise", "ok");
        let (mut conn, serving) = attach(&hub, &copy).await;
        until(&mut conn, "the new link and its round", |f| {
            assert_ne!(f.kind, kinds::REPLICA_SNAPSHOT_CHUNK, "copied anew");
            assert_eq!(try_apply(&mut copy, f), None);
            round_last(f) && copy_chain_head(&copy_dir) == seed + 1
        })
        .await;
        drop(conn);
        serving.abort();
    }

    /// F2401 (i), agent-182's f2401 as far as the chain catches it: a hub restored from an older export keeps the group and the epoch,
    /// so it continues the copy (no snapshot). Once its own audit chain runs past the copy's, its first link sent hashes over a link
    /// the copy does not hold, and the copy refuses it (`chain`, a divergence: after repeats it is set aside and made again from this
    /// hub's snapshot). Not caught by this: a restored hub that wrote no audit link past the copy's chain, only events (f2401's own
    /// case, events n2 1..3); that needs the hub to prove its log is the one the copy continues (ReplicaHello's last-event hash, a
    /// Proposed ADR-0086 amendment).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_hub_restored_from_an_older_export_is_refused_once_its_chain_diverges() {
        let dir = Scratch::new("chain-restored");
        let (hub_dir, copy_dir) = (dir.0.join("hub"), dir.0.join("standby"));
        std::fs::create_dir_all(&hub_dir).unwrap();
        std::fs::create_dir_all(&copy_dir).unwrap();
        let (a, _) = hub_with_standby(&hub_dir);
        let a = Arc::new(a);
        let mut copy = Copy::open(
            &copy_dir,
            Box::new(|x: &Path, y: &Path| std::fs::rename(x, y)),
        )
        .unwrap();
        let (mut conn, serving) = attach(&a, &copy).await;
        audit_row(&a, "a.one", "ok");
        audit_row(&a, "a.two", "ok");
        // Up to the frame that brings the copy to A's chain: the snapshot's last chunk, or the round that carried what it did not hold.
        let a_head = hub_chain_head(&hub_dir);
        until(&mut conn, "A's chain", |f| {
            assert_eq!(try_apply(&mut copy, f), None);
            (snapshot_last(f) || round_last(f)) && copy_chain_head(&copy_dir) == a_head
        })
        .await;
        // The export the hub is later restored from; then A goes on writing, and the copy follows it.
        let export = dir.0.join("export.db");
        crate::store::export_from(
            &crate::store::open_reader(&hub_dir.join("hub.db")).unwrap(),
            &export,
        )
        .unwrap();
        audit_row(&a, "a.three", "ok");
        audit_row(&a, "a.four", "ok");
        let a_head = hub_chain_head(&hub_dir);
        until(&mut conn, "A's two more links and their round", |f| {
            assert_eq!(try_apply(&mut copy, f), None);
            round_last(f) && copy_chain_head(&copy_dir) == a_head
        })
        .await;
        drop(conn);
        serving.abort();
        // R: A restored from that export (same group, same epoch), which writes its own audit rows, more than A did after the export.
        let r_db = dir.0.join("restored.db");
        crate::store::copy_for_import(&export, &r_db).unwrap();
        let r = Arc::new(crate::hub::Hub::open(SqliteStore::open(&r_db).unwrap()).unwrap());
        for action in ["r.three", "r.four", "r.five"] {
            audit_row(&r, action, "ok");
        }
        let held = copy_chain_head(&copy_dir);
        let (mut conn, serving) = attach(&r, &copy).await;
        let mut problems = Vec::new();
        let mut continued = None;
        until(
            &mut conn,
            "the restored hub's first link past the copy's chain",
            |f| {
                if f.kind == kinds::REPLICA_WELCOME {
                    continued = Some(
                        !v1::ReplicaWelcome::decode(f.payload.as_slice())
                            .unwrap()
                            .snapshot,
                    );
                }
                if let Some(p) = try_apply(&mut copy, f) {
                    problems.push(p);
                    return true;
                }
                false
            },
        )
        .await;
        assert_eq!(
            continued,
            Some(true),
            "the restored hub continues the copy (F2401's condition)"
        );
        assert_eq!(
            problems,
            vec![Problem::Chain(held + 1)],
            "its first link past the copy's chain is refused"
        );
        assert_eq!(copy_chain_head(&copy_dir), held, "nothing of it was kept");
        drop(conn);
        serving.abort();
    }

    /// A copy opened where there is none makes no file, says it holds nothing (a cold hello), and gets its file from the hub's snapshot.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_copy_opened_where_there_is_none_makes_no_file_until_a_snapshot() {
        let dir = Scratch::new("no-copy-file");
        let (hub_dir, copy_dir) = (dir.0.join("hub"), dir.0.join("standby"));
        std::fs::create_dir_all(&hub_dir).unwrap();
        std::fs::create_dir_all(&copy_dir).unwrap();
        let mut copy = Copy::open(
            &copy_dir,
            Box::new(|a: &Path, b: &Path| std::fs::rename(a, b)),
        )
        .unwrap();
        assert!(
            !copy_dir.join(COPY_FILE).exists(),
            "no file without a snapshot"
        );
        let hello = copy.hello().unwrap();
        assert_eq!((hello.group_id.as_str(), hello.after_pos), ("", 0));
        drop(copy);
        assert!(!copy_dir.join(COPY_FILE).exists(), "nor once it is closed");
        let (hub, _) = hub_with_standby(&hub_dir);
        let hub = Arc::new(hub);
        copy = Copy::open(
            &copy_dir,
            Box::new(|a: &Path, b: &Path| std::fs::rename(a, b)),
        )
        .unwrap();
        let (mut conn, serving) = attach(&hub, &copy).await;
        // t-6507: up to the snapshot's last chunk, waited for as such: a loaded hub can pause longer than `quiet`'s gap mid-snapshot.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        loop {
            let f = tokio::time::timeout_at(deadline, conn.recv())
                .await
                .expect("the hub's snapshot within a minute")
                .unwrap()
                .unwrap();
            let last = f.kind == kinds::REPLICA_SNAPSHOT_CHUNK
                && v1::ReplicaSnapshotChunk::decode(f.payload.as_slice())
                    .unwrap()
                    .last;
            assert_eq!(try_apply(&mut copy, &f), None);
            if last {
                break;
            }
        }
        assert!(
            copy_dir.join(COPY_FILE).exists(),
            "the snapshot is the copy's file"
        );
        assert!(!copy.group().unwrap().is_empty());
        drop(conn);
        serving.abort();
    }
}
