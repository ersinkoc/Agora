//! ADR-0086 step 4 (t-947 slice 4b): serving a standby machine's replication connection (docs/specs/protocol.md "Replication").
//!
//! The connection proved a machine's own node certificate; its `Hello` says `ROLE_STANDBY`. After the hub's `Welcome`, the standby says
//! what it holds (`ReplicaHello`) and the hub answers `ReplicaWelcome` (or `ReplicaRefused`), then sends a snapshot when the copy cannot
//! be continued, the events after its position, and every 4 s the tables whose digest changed and the audit trail's tails. The standby
//! acknowledges what it committed (`ReplicaAck`).
//!
//! Everything read comes from a producer thread with a read-only connection of its own to the hub's database (`crate::replica`), never
//! the hub's connection, and never on the runtime. It checks the machine's grant before every batch it hands over and at least every
//! second when idle, so a revocation, a withdrawal or a grant whose signer went ends the stream within one batch or a second. A standby
//! that acknowledges nothing for [`STANDBY_STALL`] while data waits is detached.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use super::*;
use crate::replica::{self as rep, Served};

/// How often the producer looks for new events (`PRAGMA data_version`, no table read).
const POLL: Duration = Duration::from_millis(50);
/// A standby that acknowledges nothing for this long while data waits for it is detached (ADR-0086 section 2).
pub const STANDBY_STALL: Duration = Duration::from_secs(60);

/// A replication conversation's deadlines and periods ([`Default`]: the hub's own; tests pass shorter ones).
#[derive(Debug, Clone, Copy)]
pub struct ReplicaTiming {
    /// How long the standby may say nothing during the handshake, and the longest a frame may take to send.
    pub silence: Duration,
    /// [`STANDBY_STALL`].
    pub stall: Duration,
    /// The table feed's period: 4 s, so a table change (which waits for the next round, then its transfer) reaches the standby within
    /// ADR-0086 Amendment B's 5 s (agent-113's decision after the drill measured 5.4 s at a 5 s period).
    pub feed: Duration,
    /// The longest the producer goes without checking the machine's grant (1 s).
    pub recheck: Duration,
}

impl Default for ReplicaTiming {
    fn default() -> Self {
        Self {
            silence: NODE_SILENCE,
            stall: STANDBY_STALL,
            feed: Duration::from_secs(4),
            recheck: Duration::from_secs(1),
        }
    }
}
/// Bytes of a snapshot per chunk.
const CHUNK: usize = 512 << 10;
/// Events read per page; a page goes out in as many frames as its bytes need.
const EVENT_PAGE: usize = 1000;
/// Bytes of encoded messages per frame (half the frame limit, so a large event or row still fits beside the others).
const FRAME_BUDGET: usize = DEFAULT_MAX_PAYLOAD / 2;
/// Rows of each audit tail per round.
const TAIL_ROWS: usize = 2000;

/// One snapshot at a time for the whole hub: a second standby waits here, in its producer, holding no read transaction.
static SNAPSHOT_TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The most standbys a hub serves at once (agent-113's review: any enrolled machine can ask, and each conversation costs a thread and
/// a reader). One per machine.
pub const MAX_STANDBYS: usize = 4;

/// The machines each hub (by its database file) is serving now.
static ATTACHED: std::sync::Mutex<
    std::collections::BTreeMap<PathBuf, std::collections::BTreeSet<String>>,
> = std::sync::Mutex::new(std::collections::BTreeMap::new());

/// A machine's place among the standbys its hub serves, given back when the conversation ends.
struct Slot {
    db: PathBuf,
    node: String,
}

impl Slot {
    /// Its place, or the limit it would pass: one conversation per machine, [`MAX_STANDBYS`] in all.
    fn take(db: &Path, node: &str) -> Result<Self, usize> {
        let mut all = ATTACHED.lock().unwrap_or_else(|p| p.into_inner());
        let serving = all.entry(db.to_path_buf()).or_default();
        if serving.contains(node) {
            return Err(1);
        }
        if serving.len() >= MAX_STANDBYS {
            return Err(MAX_STANDBYS);
        }
        serving.insert(node.to_string());
        Ok(Self {
            db: db.to_path_buf(),
            node: node.to_string(),
        })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut all = ATTACHED.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(serving) = all.get_mut(&self.db) {
            serving.remove(&self.node);
            if serving.is_empty() {
                all.remove(&self.db);
            }
        }
    }
}

/// What the standby holds once it applied a frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Marks {
    pos: u64,
    feed_seq: u64,
    audit: u64,
    chain: u64,
}

impl Marks {
    fn covered_by(&self, ack: &v1::ReplicaAck) -> bool {
        ack.pos >= self.pos
            && ack.feed_seq >= self.feed_seq
            && ack.audit_id >= self.audit
            && ack.chain_seq >= self.chain
    }
}

/// What the producer hands the conversation.
enum Out {
    Frame {
        kind: u8,
        payload: Vec<u8>,
        marks: Marks,
    },
    Refused(v1::ReplicaRefused),
    Failed(StoreError),
}

/// Serves one standby's conversation once its certificate is known (`node_id`, `serial_hex`) and its first frame read.
/// `timing`: [`ReplicaTiming::default`] (tests pass shorter ones).
#[allow(clippy::too_many_arguments)]
pub async fn serve_replica<S>(
    mut conn: Conn<S>,
    first: Frame,
    hub: &Arc<Hub>,
    support: &Support,
    node_id: &str,
    serial_hex: &str,
    timing: ReplicaTiming,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let result = converse(&mut conn, first, hub, support, node_id, serial_hex, timing).await;
    match &result {
        Err(ServeError::Protocol(e)) => {
            crate::log_line!(
                "standby refused: {node_id} {} {:?}",
                e.code.as_str(),
                e.params
            );
            conn.close_with(e.code.as_str()).await;
        }
        Err(ServeError::Silent) => {
            crate::log_line!("standby silent: {node_id}");
            let _ = tokio::time::timeout(Duration::from_secs(1), conn.close()).await;
        }
        Err(ServeError::Store(e)) => {
            crate::log_line!("standby link ended: {node_id} store: {}", e.0)
        }
        _ => {}
    }
    result
}

/// The refusal and the detach are audited, at most once per machine and action an hour ([`rep::audit_once`]), off the runtime (it
/// writes on the hub's connection); never each batch.
async fn audit(hub: &Arc<Hub>, node_id: &str, action: String, outcome: String) {
    let (hub, node) = (Arc::clone(hub), node_id.to_string());
    let written = tokio::task::spawn_blocking(move || {
        rep::audit_once(hub.store(), &node, &action, &outcome, now_ms())
    })
    .await;
    if let Ok(Err(e)) = written {
        crate::log_line!("standby {node_id}: audit row not written: {}", e.0);
    }
}

fn superseded(record: &v1::HubRecord) -> v1::ReplicaRefused {
    refusal(
        ErrorCode::HubSuperseded,
        &[(
            "epoch",
            v1::param_value::Value::Str(record.epoch.to_string()),
        )],
    )
}

fn refusal(code: ErrorCode, params: &[(&str, v1::param_value::Value)]) -> v1::ReplicaRefused {
    v1::ReplicaRefused {
        error: Some(v1::ErrorInfo {
            code: code.as_str().to_string(),
            params: params
                .iter()
                .map(|(k, v)| {
                    (
                        (*k).to_string(),
                        v1::ParamValue {
                            value: Some(v.clone()),
                        },
                    )
                })
                .collect(),
        }),
        withdrawal: None,
    }
}

#[allow(clippy::too_many_arguments)]
async fn converse<S>(
    conn: &mut Conn<S>,
    first: Frame,
    hub: &Arc<Hub>,
    support: &Support,
    node_id: &str,
    serial_hex: &str,
    timing: ReplicaTiming,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if (first.stream_id, first.kind) != (STREAM_CONTROL, kinds::HELLO) {
        return Err(invalid("frame"));
    }
    let hello = v1::Hello::decode(first.payload.as_slice()).map_err(|_| invalid("hello"))?;
    if hello.role != v1::Role::Standby as i32 {
        return Err(invalid("role"));
    }
    if let Some(record) = hub.superseded() {
        return Err(ServeError::Protocol(
            Error::new(ErrorCode::HubSuperseded).with("epoch", record.epoch.to_string().as_str()),
        ));
    }
    let mut welcome = agora_protocol::handshake::negotiate(&hello, support, node_id, now_ms())
        .map_err(ServeError::Protocol)?;
    welcome.hub_epoch = hub.hub_epoch();
    conn.send(&frame(
        STREAM_CONTROL,
        kinds::WELCOME,
        welcome.encode_to_vec(),
    ))
    .await?;
    let asked = tokio::time::timeout(
        timing.silence,
        expect(conn, STREAM_EVENTS, kinds::REPLICA_HELLO),
    )
    .await
    .map_err(|_| ServeError::Silent)??;
    let asked =
        v1::ReplicaHello::decode(asked.payload.as_slice()).map_err(|_| invalid("replica_hello"))?;
    let db = hub.store().path().ok_or_else(|| {
        ServeError::Protocol(Error::new(ErrorCode::Internal).with("incident_id", "replica-no-file"))
    })?;
    let group = hub.group_id()?;
    let epoch = hub.hub_epoch();
    let schema = u32::try_from(crate::store::SCHEMA_VERSION).unwrap_or(0);
    // A machine with no grant in force is refused before it can take a place (the producer checks again, on its reader, with the
    // connection's own certificate).
    let in_force = {
        let (hub, node) = (Arc::clone(hub), node_id.to_string());
        tokio::task::spawn_blocking(move || {
            let kept = hub.standby_kept(&node);
            (hub.standby_in_force(&node, now_ms()), kept)
        })
        .await
        .map_err(|e| ServeError::Store(StoreError(e.to_string())))?
    };
    if !in_force.0 {
        let mut refused = refusal(
            ErrorCode::HubStandbyNotAllowed,
            &[("node_id", v1::param_value::Value::Str(node_id.to_string()))],
        );
        refused.withdrawal = in_force.1.filter(|k| !k.grant.allowed).map(|k| k.grant);
        let _ = tokio::time::timeout(
            Duration::from_secs(1),
            conn.send(&frame(
                STREAM_EVENTS,
                kinds::REPLICA_REFUSED,
                refused.encode_to_vec(),
            )),
        )
        .await;
        let code = ErrorCode::HubStandbyNotAllowed.as_str();
        audit(
            hub,
            node_id,
            format!("standby.refused[code={code}]"),
            code.to_string(),
        )
        .await;
        conn.close_with(code).await;
        return Ok(());
    }
    let _slot = match Slot::take(&db, node_id) {
        Ok(slot) => slot,
        Err(limit) => {
            let refused = refusal(
                ErrorCode::RateLimited,
                &[(
                    "limit",
                    v1::param_value::Value::Int(i64::try_from(limit).unwrap_or(i64::MAX)),
                )],
            );
            let _ = tokio::time::timeout(
                Duration::from_secs(1),
                conn.send(&frame(
                    STREAM_EVENTS,
                    kinds::REPLICA_REFUSED,
                    refused.encode_to_vec(),
                )),
            )
            .await;
            let code = ErrorCode::RateLimited.as_str();
            audit(
                hub,
                node_id,
                format!("standby.refused[code={code}]"),
                code.to_string(),
            )
            .await;
            conn.close_with(code).await;
            return Ok(());
        }
    };

    // One frame waits at most: the grant is checked before each is handed over, so little can leave after a cutoff.
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Out>(1);
    let stop = Arc::new(AtomicBool::new(false));
    let producer = Producer {
        hub: Arc::clone(hub),
        db,
        node_id: node_id.to_string(),
        serial: serial_hex.to_string(),
        out: tx,
        stop: Arc::clone(&stop),
        feed_every: timing.feed,
        recheck: timing.recheck,
        rt: tokio::runtime::Handle::current(),
    };
    // The answer to `ReplicaHello` is the producer's first output: it decides with its own reader whether the machine is served and
    // whether a snapshot comes first.
    let start = Start {
        asked,
        group,
        epoch,
        schema,
    };
    let thread = std::thread::Builder::new()
        .name("agora-replica".into())
        .spawn(move || producer.run(start))
        .map_err(|e| ServeError::Store(StoreError(e.to_string())))?;
    let ended = pump(conn, &mut rx, hub, node_id, timing.silence, timing.stall).await;
    stop.store(true, Ordering::SeqCst);
    drop(rx);
    // The producer sees the channel closed (or `stop`) within one poll; joining it here keeps its reader from outliving the
    // conversation, off the runtime.
    let _ = tokio::task::spawn_blocking(move || thread.join()).await;
    ended
}

/// Forwards the producer's frames, takes the standby's acknowledgements, and detaches a standby that stalls.
async fn pump<S>(
    conn: &mut Conn<S>,
    rx: &mut tokio::sync::mpsc::Receiver<Out>,
    hub: &Arc<Hub>,
    node_id: &str,
    silence: Duration,
    stall: Duration,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut sent = Marks::default();
    let mut waiting_since: Option<Instant> = None;
    let mut tick = tokio::time::interval(Duration::from_millis(250).min(stall));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            out = rx.recv() => match out {
                Some(Out::Frame { kind, payload, marks }) => {
                    tokio::time::timeout(silence, conn.send(&frame(STREAM_EVENTS, kind, payload)))
                        .await
                        .map_err(|_| ServeError::Silent)??;
                    if marks != sent {
                        sent = marks;
                        waiting_since.get_or_insert_with(Instant::now);
                    }
                }
                Some(Out::Refused(r)) => {
                    let code = r.error.as_ref().map(|e| e.code.clone()).unwrap_or_default();
                    let _ = tokio::time::timeout(
                        Duration::from_secs(1),
                        conn.send(&frame(STREAM_EVENTS, kinds::REPLICA_REFUSED, r.encode_to_vec())),
                    )
                    .await;
                    audit(hub, node_id, format!("standby.refused[code={code}]"), code.clone()).await;
                    conn.close_with(&code).await;
                    return Ok(());
                }
                Some(Out::Failed(e)) => return Err(ServeError::Store(e)),
                None => return Ok(()),
            },
            f = conn.recv() => {
                let Some(f) = f? else { return Ok(()) };
                match (f.stream_id, f.kind) {
                    (STREAM_EVENTS, kinds::REPLICA_ACK) => {
                        let ack = v1::ReplicaAck::decode(f.payload.as_slice()).map_err(|_| invalid("replica_ack"))?;
                        if sent.covered_by(&ack) {
                            waiting_since = None;
                        } else if waiting_since.is_some() {
                            // Progress: the clock restarts from this acknowledgement.
                            waiting_since = Some(Instant::now());
                        }
                    }
                    (STREAM_CONTROL, kinds::PING) => {
                        conn.send(&frame(STREAM_CONTROL, kinds::PONG, f.payload)).await?;
                    }
                    _ => return Err(invalid("frame")),
                }
            }
            _ = tick.tick() => {
                if waiting_since.is_some_and(|t| t.elapsed() >= stall) {
                    audit(hub, node_id, "standby.detached".into(), "standby.stalled".into()).await;
                    let _ = tokio::time::timeout(Duration::from_secs(1), conn.close()).await;
                    return Ok(());
                }
            }
        }
    }
}

struct Start {
    asked: v1::ReplicaHello,
    group: String,
    epoch: u64,
    schema: u32,
}

struct Producer {
    hub: Arc<Hub>,
    db: PathBuf,
    node_id: String,
    serial: String,
    out: tokio::sync::mpsc::Sender<Out>,
    stop: Arc<AtomicBool>,
    feed_every: Duration,
    recheck: Duration,
    /// The runtime the conversation runs on: the producer (a thread of its own) waits on it for room in the channel.
    rt: tokio::runtime::Handle,
}

/// Why the producer stopped early: the conversation went (nothing more to say), or the machine is not served any more.
enum Halt {
    Gone,
    Refused,
}

struct State {
    marks: Marks,
    digests: HashMap<String, Vec<u8>>,
    checked: Instant,
    fed: Instant,
    version: i64,
}

impl Producer {
    fn run(self, start: Start) {
        if let Err(e) = self.serve(start) {
            let _ = self.out.blocking_send(Out::Failed(e));
        }
    }

    /// Hands one frame over: it waits for room first, then checks the machine holding that room, and only then hands it over, so a
    /// frame waiting for a slow standby is never handed over after a cutoff that came while it waited. With a channel of one, at most the
    /// frame being sent and the one waiting leave after a cutoff.
    fn send(
        &self,
        reader: &Connection,
        kind: u8,
        payload: Vec<u8>,
        marks: Marks,
    ) -> Result<Result<(), Halt>, StoreError> {
        if self.stop.load(Ordering::SeqCst) {
            return Ok(Err(Halt::Gone));
        }
        let Ok(room) = self.rt.block_on(self.out.reserve()) else {
            return Ok(Err(Halt::Gone));
        };
        if let Some(record) = self.hub.superseded() {
            drop(room);
            return Ok(Err(self.refuse(superseded(&record))));
        }
        if let Err(refused) = self.served(reader)? {
            drop(room);
            return Ok(Err(self.refuse(refused)));
        }
        room.send(Out::Frame {
            kind,
            payload,
            marks,
        });
        Ok(Ok(()))
    }

    fn refuse(&self, refused: v1::ReplicaRefused) -> Halt {
        let _ = self.out.blocking_send(Out::Refused(refused));
        Halt::Refused
    }

    /// Whether the machine is served now: this hub has not stepped down (agent-113's review: a hub that steps down while a standby is
    /// connected stops serving it), and its certificate and grant hold ([`rep::served`]); otherwise the refusal is handed over.
    fn check(&self, reader: &Connection) -> Result<Result<(), Halt>, StoreError> {
        if let Some(record) = self.hub.superseded() {
            return Ok(Err(self.refuse(superseded(&record))));
        }
        Ok(self.served(reader)?.map_err(|refused| self.refuse(refused)))
    }

    /// The machine's certificate and grant, on the reader: `Err` with its refusal when they do not hold.
    fn served(&self, reader: &Connection) -> Result<Result<(), v1::ReplicaRefused>, StoreError> {
        let kept = self.hub.standby_kept(&self.node_id);
        Ok(
            match rep::served(reader, kept.as_ref(), &self.node_id, &self.serial, now_ms())? {
                Served::Yes => Ok(()),
                // The connection's own certificate is known revoked: said with its own code, on which the standby deletes its copy.
                Served::Revoked => Err(refusal(
                    ErrorCode::AuthDeviceRevoked,
                    &[(
                        "device_id",
                        v1::param_value::Value::Str(self.node_id.clone()),
                    )],
                )),
                Served::No { withdrawal } => {
                    let mut refused = refusal(
                        ErrorCode::HubStandbyNotAllowed,
                        &[("node_id", v1::param_value::Value::Str(self.node_id.clone()))],
                    );
                    refused.withdrawal = withdrawal;
                    Err(refused)
                }
            },
        )
    }

    fn serve(&self, start: Start) -> Result<(), StoreError> {
        let reader = crate::store::open_reader(&self.db)?;
        if self.check(&reader)?.is_err() {
            return Ok(());
        }
        let last_pos = rep::last_pos(&reader)?;
        let (audit_end, chain_end) = rep::tail_ends(&reader)?;
        let a = &start.asked;
        if a.schema_version != start.schema {
            self.refuse(refusal(
                ErrorCode::HubStandbySchema,
                &[
                    (
                        "hub_version",
                        v1::param_value::Value::Int(i64::from(start.schema)),
                    ),
                    (
                        "standby_version",
                        v1::param_value::Value::Int(i64::from(a.schema_version)),
                    ),
                ],
            ));
            return Ok(());
        }
        // A copy is continued only when it is of this group, under this epoch, and nothing of it is ahead of this hub.
        let snapshot = a.group_id != start.group
            || a.epoch != start.epoch
            || a.after_pos > last_pos
            || a.audit_after_id > audit_end
            || a.chain_after_seq > chain_end;
        let welcome = v1::ReplicaWelcome {
            group_id: start.group.clone(),
            epoch: start.epoch,
            last_pos,
            snapshot,
            schema_version: start.schema,
        };
        let mut st = State {
            marks: if snapshot {
                Marks::default()
            } else {
                Marks {
                    pos: a.after_pos,
                    feed_seq: a.feed_seq,
                    audit: a.audit_after_id,
                    chain: a.chain_after_seq,
                }
            },
            digests: HashMap::new(),
            checked: Instant::now(),
            fed: Instant::now(),
            // Never a value `data_version` gives, so the first look reads: a continued copy catches up on what was committed before.
            version: i64::MIN,
        };
        if self
            .send(
                &reader,
                kinds::REPLICA_WELCOME,
                welcome.encode_to_vec(),
                st.marks,
            )?
            .is_err()
        {
            return Ok(());
        }
        if snapshot && self.snapshot(&reader, &mut st)?.is_err() {
            return Ok(());
        }
        // The first feed round right away: a continued copy learns every table, a fresh snapshot only what changed since.
        if self.feed(&reader, &mut st)?.is_err() {
            return Ok(());
        }
        loop {
            if self.events(&reader, &mut st)?.is_err() {
                return Ok(());
            }
            if st.fed.elapsed() >= self.feed_every && self.feed(&reader, &mut st)?.is_err() {
                return Ok(());
            }
            if st.checked.elapsed() >= self.recheck {
                if self.check(&reader)?.is_err() {
                    return Ok(());
                }
                st.checked = Instant::now();
            }
            if self.stop.load(Ordering::SeqCst) || self.out.is_closed() {
                return Ok(());
            }
            std::thread::sleep(POLL.min(self.recheck));
        }
    }

    /// The snapshot: made when this hub's turn comes (the reader holds no transaction meanwhile) and opened before the turn is given
    /// back, then sent in chunks, each handed over only after the machine is checked, then deleted (its `Drop`).
    fn snapshot(
        &self,
        reader: &Connection,
        st: &mut State,
    ) -> Result<Result<(), Halt>, StoreError> {
        let io = |e: std::io::Error| StoreError(e.to_string());
        if let Err(h) = self.check(reader)? {
            return Ok(Err(h));
        }
        // Inside the turn nothing waits on the standby (a refusal is handed over only after the turn is given back, agent-113's
        // review): a slow standby never holds every other standby's snapshot up.
        let made = {
            let _turn = SNAPSHOT_TURN.lock().unwrap_or_else(|p| p.into_inner());
            match self.hub.superseded() {
                Some(record) => Err(superseded(&record)),
                None => match self.served(reader)? {
                    Err(refused) => Err(refused),
                    Ok(()) => {
                        let dir = rep::snapshot_dir(&self.db)?;
                        let snap = rep::make_snapshot(&self.db, &dir)?;
                        let file = std::fs::File::open(&snap.path).map_err(io)?;
                        Ok((snap, file))
                    }
                },
            }
        };
        // `file` is bound after `snap`, so it is dropped first on every way out of here: the file is closed before `Snapshot`'s `Drop`
        // removes it (on Windows an open file cannot be removed, and it would stay until the hub's next start).
        let (snap, mut file) = match made {
            Ok(made) => made,
            Err(refused) => return Ok(Err(self.refuse(refused))),
        };
        let mut offset = 0u64;
        let mut buf = vec![0u8; CHUNK];
        loop {
            file.seek(SeekFrom::Start(offset)).map_err(io)?;
            let mut n = 0;
            while n < CHUNK {
                let r = file.read(&mut buf[n..]).map_err(io)?;
                if r == 0 {
                    break;
                }
                n += r;
            }
            let last = offset + n as u64 >= snap.size;
            let chunk = v1::ReplicaSnapshotChunk {
                offset,
                bytes: buf[..n].to_vec(),
                size: snap.size,
                last,
                sha256: if last {
                    snap.sha256.clone()
                } else {
                    Vec::new()
                },
            };
            let marks = if last {
                Marks {
                    pos: snap.last_pos,
                    feed_seq: 0,
                    audit: snap.audit_last,
                    chain: snap.chain_last,
                }
            } else {
                st.marks
            };
            if let Err(h) = self.send(
                reader,
                kinds::REPLICA_SNAPSHOT_CHUNK,
                chunk.encode_to_vec(),
                marks,
            )? {
                return Ok(Err(h));
            }
            offset += n as u64;
            if last {
                st.marks = marks;
                st.digests = snap.digests.clone();
                st.checked = Instant::now();
                drop(file);
                drop(snap);
                return Ok(Ok(()));
            }
        }
    }

    /// The events after the standby's position, when another connection committed since the last look.
    fn events(&self, reader: &Connection, st: &mut State) -> Result<Result<(), Halt>, StoreError> {
        let version = rep::data_version(reader)?;
        if version == st.version {
            return Ok(Ok(()));
        }
        loop {
            let page = events_after(reader, st.marks.pos, EVENT_PAGE)?;
            if page.is_empty() {
                break;
            }
            let full = page.len() == EVENT_PAGE;
            let mut batch = v1::ReplicaEvents::default();
            let mut bytes = 0usize;
            for e in page {
                let positioned = positioned(e);
                let len = positioned.encoded_len();
                if !batch.events.is_empty() && bytes + len > FRAME_BUDGET {
                    if let Err(h) = self.events_out(reader, st, &mut batch)? {
                        return Ok(Err(h));
                    }
                    bytes = 0;
                }
                bytes += len;
                batch.events.push(positioned);
            }
            if let Err(h) = self.events_out(reader, st, &mut batch)? {
                return Ok(Err(h));
            }
            if !full {
                break;
            }
        }
        st.version = version;
        Ok(Ok(()))
    }

    fn events_out(
        &self,
        reader: &Connection,
        st: &mut State,
        batch: &mut v1::ReplicaEvents,
    ) -> Result<Result<(), Halt>, StoreError> {
        let Some(last) = batch.events.last().map(|e| e.pos) else {
            return Ok(Ok(()));
        };
        let marks = Marks {
            pos: last,
            ..st.marks
        };
        let payload = std::mem::take(batch).encode_to_vec();
        if let Err(h) = self.send(reader, kinds::REPLICA_EVENTS, payload, marks)? {
            return Ok(Err(h));
        }
        st.checked = Instant::now();
        st.marks = marks;
        Ok(Ok(()))
    }

    /// One feed round: every table whose digest changed since the standby last had it (the digest computed streaming, the rows read
    /// only for a table that changed), whole; then the audit trail's tails. Each part is handed over only after the machine is checked.
    fn feed(&self, reader: &Connection, st: &mut State) -> Result<Result<(), Halt>, StoreError> {
        st.fed = Instant::now();
        let schema = u32::try_from(crate::store::SCHEMA_VERSION).unwrap_or(0);
        let round = st.marks.feed_seq.saturating_add(1);
        let mut any = false;
        for name in rep::fed_tables() {
            if st.digests.get(name) == Some(&rep::table_digest(reader, name)?) {
                continue;
            }
            // Read once more, whole: the digest sent is the one of exactly the rows sent.
            let t = rep::read_table(reader, name)?;
            any = true;
            let parts = split_rows(t.rows);
            let count = parts.len();
            for (i, rows) in parts.into_iter().enumerate() {
                let last = i + 1 == count;
                let table = v1::ReplicaTable {
                    schema_version: schema,
                    feed_seq: round,
                    name: t.name.clone(),
                    digest: if last { t.digest.clone() } else { Vec::new() },
                    columns: t.columns.clone(),
                    rows,
                    append: false,
                    last,
                };
                let marks = Marks {
                    feed_seq: round,
                    ..st.marks
                };
                if let Err(h) =
                    self.send(reader, kinds::REPLICA_TABLE, table.encode_to_vec(), marks)?
                {
                    return Ok(Err(h));
                }
            }
            st.checked = Instant::now();
            st.digests.insert(name.to_string(), t.digest);
        }
        loop {
            let rep::Tails {
                audit,
                chain,
                audit_last,
                chain_last,
            } = rep::tails(reader, st.marks.audit, st.marks.chain, TAIL_ROWS)?;
            if audit.rows.is_empty() && chain.rows.is_empty() {
                break;
            }
            any = true;
            let more = audit.rows.len() == TAIL_ROWS || chain.rows.len() == TAIL_ROWS;
            for (t, is_audit) in [(audit, true), (chain, false)] {
                let parts = split_rows(t.rows);
                let count = parts.len();
                for (i, rows) in parts.into_iter().enumerate() {
                    let last = i + 1 == count;
                    let table = v1::ReplicaTable {
                        schema_version: schema,
                        feed_seq: round,
                        name: t.name.clone(),
                        digest: Vec::new(),
                        columns: t.columns.clone(),
                        rows,
                        append: true,
                        last,
                    };
                    let marks = Marks {
                        feed_seq: round,
                        audit: if is_audit && last {
                            audit_last
                        } else {
                            st.marks.audit
                        },
                        chain: if !is_audit && last {
                            chain_last
                        } else {
                            st.marks.chain
                        },
                        ..st.marks
                    };
                    if let Err(h) =
                        self.send(reader, kinds::REPLICA_TABLE, table.encode_to_vec(), marks)?
                    {
                        return Ok(Err(h));
                    }
                    st.marks.audit = marks.audit;
                    st.marks.chain = marks.chain;
                }
            }
            st.checked = Instant::now();
            if !more {
                break;
            }
        }
        if any {
            st.marks.feed_seq = round;
        }
        Ok(Ok(()))
    }
}

/// The rows of a table split into parts that each fit a frame (an empty table is one empty part).
fn split_rows(rows: Vec<v1::ReplicaRow>) -> Vec<Vec<v1::ReplicaRow>> {
    let mut parts = vec![Vec::new()];
    let mut bytes = 0usize;
    for r in rows {
        let len = r.encoded_len();
        if bytes + len > FRAME_BUDGET && parts.last().is_some_and(|p| !p.is_empty()) {
            parts.push(Vec::new());
            bytes = 0;
        }
        bytes += len;
        if let Some(p) = parts.last_mut() {
            p.push(r);
        }
    }
    parts
}

/// The stored events after `after`, on the reader (one short read).
fn events_after(
    reader: &Connection,
    after: u64,
    limit: usize,
) -> Result<Vec<crate::store::StoredEvent>, StoreError> {
    let mut st = reader.prepare_cached(
        "SELECT pos, producer, seq, at_ms, payload FROM events WHERE pos > ?1 ORDER BY pos LIMIT ?2",
    )?;
    let after = i64::try_from(after).map_err(|_| StoreError(format!("{after} out of range")))?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let rows = st.query_map(rusqlite::params![after, limit], |r| {
        let u = |v: i64| u64::try_from(v).unwrap_or(0);
        Ok(crate::store::StoredEvent {
            pos: u(r.get(0)?),
            producer: r.get(1)?,
            seq: u(r.get(2)?),
            at_ms: u(r.get(3)?),
            payload: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// A stored event as the standby gets it: the stored payload with `producer_id`, `seq` and `at_ms` as the log's columns hold them (a
/// payload that does not decode is carried as those alone, so the standby's log has no hole).
fn positioned(e: crate::store::StoredEvent) -> v1::PositionedEvent {
    let mut event = v1::Event::decode(e.payload.as_slice()).unwrap_or_default();
    event.producer_id = e.producer;
    event.seq = e.seq;
    event.at_ms = e.at_ms;
    v1::PositionedEvent {
        pos: e.pos,
        event: Some(event),
    }
}

use rusqlite::Connection;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
