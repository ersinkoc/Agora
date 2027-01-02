//! Durable event buffer: the node's append-only on-disk log of events the hub has not acknowledged.
//!
//! Protocol rule (docs/specs/protocol.md §3): events are numbered 1, 2, 3, … per producer; the hub
//! acknowledges the highest contiguous number; the node keeps everything after the ack and replays it, in
//! order, after a reconnect. This is the persistent counterpart of `agora_core::EventLog`: same numbering
//! and replay rules, but it survives a node restart. Payloads are opaque bytes (encoded protocol events).
//!
//! Layout in the buffer directory:
//! - `events.log`: header (`AGORAEV1`, `first_seq` u64 LE) then records `len` u32 LE, `checksum` u32 LE
//!   (FNV-1a of the payload), payload. A record cut short by a crash or failing its checksum ends the log;
//!   the damaged tail is truncated on open, so a torn final write never poisons earlier events; a write that fails part way (a full
//!   disk) is cut off at once, so it never poisons later ones either.
//! - `ack`: the acknowledged sequence number, u64 LE, replaced atomically (write + rename).
//!
//! Size is capped. When the log outgrows `max_bytes`, the oldest events are dropped down to 80% of the cap.
//! If any dropped event was not yet acknowledged, a later [`DiskEventLog::replay_after`] from the old ack
//! returns [`ReplayError::Stale`] and the consumer must resynchronize from a snapshot instead (the same rule
//! as the in-memory log).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

const MAGIC: &[u8; 8] = b"AGORAEV1";
const HEADER_LEN: u64 = 16;
const RECORD_HEAD: u64 = 8;
/// Refuse absurd records (a corrupted length must not make us allocate gigabytes).
pub(crate) const MAX_PAYLOAD: u32 = 16 * 1024 * 1024;
/// Do not rewrite the file to reclaim acknowledged events until at least this much is reclaimable.
const MIN_COMPACT: u64 = 64 * 1024;

#[derive(Debug)]
pub enum ReplayError {
    /// Events after the requested point were dropped to respect the size cap; resync from a snapshot.
    Stale {
        oldest_retained: u64,
    },
    Io(io::Error),
}

impl std::fmt::Display for ReplayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stale { oldest_retained } => {
                write!(f, "events before {oldest_retained} were dropped")
            }
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ReplayError {}

impl From<io::Error> for ReplayError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Result of [`DiskEventLog::append`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Appended {
    pub seq: u64,
    /// Unacknowledged events dropped by the size cap while making room (0 in normal operation).
    pub evicted_unacked: u64,
}

fn fnv1a(data: &[u8]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in data {
        h ^= u32::from(*b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

fn encode(payload: &[u8]) -> io::Result<Vec<u8>> {
    let len = u32::try_from(payload.len())
        .ok()
        .filter(|l| *l <= MAX_PAYLOAD)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "event too large"))?;
    let mut buf = Vec::with_capacity(payload.len() + RECORD_HEAD as usize);
    buf.extend_from_slice(&len.to_le_bytes());
    buf.extend_from_slice(&fnv1a(payload).to_le_bytes());
    buf.extend_from_slice(payload);
    Ok(buf)
}

/// Read one record; `None` at a clean end, a short record, or a bad checksum.
fn read_record(r: &mut impl Read) -> Option<Vec<u8>> {
    let mut head = [0u8; RECORD_HEAD as usize];
    r.read_exact(&mut head).ok()?;
    let len = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let sum = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
    if len > MAX_PAYLOAD {
        return None;
    }
    let mut payload = vec![0u8; len as usize];
    r.read_exact(&mut payload).ok()?;
    (fnv1a(&payload) == sum).then_some(payload)
}

/// How far the log and its acknowledgement are, readable without the log's lock, which may be held while the disk is slow (t-13496).
#[derive(Debug, Default)]
pub struct Marks {
    last: AtomicU64,
    acked: AtomicU64,
    /// t-19067: something waits for the link to the hub, which sleeps on this.
    more: tokio::sync::Notify,
}

impl Marks {
    /// The last event's number (0: none yet).
    pub fn last(&self) -> u64 {
        self.last.load(Ordering::Acquire)
    }

    /// The acknowledged number.
    pub fn acked(&self) -> u64 {
        self.acked.load(Ordering::Acquire)
    }

    /// Wakes the link to the hub, or keeps it from its next sleep. Never waits; many at once are one wake.
    pub fn wake(&self) {
        self.more.notify_one();
    }

    /// Ends at the next [`wake`](Self::wake), at once when one came since the last time.
    pub async fn woken(&self) {
        self.more.notified().await;
    }
}

/// Writes the ack file, durable before this returns. One caller at a time: they share the temporary file.
pub fn write_ack(dir: &Path, seq: u64) -> io::Result<()> {
    let tmp = dir.join("ack.tmp");
    {
        let mut f = File::create(&tmp)?;
        f.write_all(&seq.to_le_bytes())?;
        f.sync_data()?;
    }
    fs::rename(&tmp, dir.join("ack"))?;
    // t-584 (C4): the rename itself lasts through a power loss too.
    agora_platform::sync_parent_dir(&dir.join("ack"));
    Ok(())
}

pub struct DiskEventLog {
    dir: PathBuf,
    file: File,
    /// Start offset of each retained record; index `i` is sequence `first_seq + i`.
    offsets: Vec<u64>,
    first_seq: u64,
    acked: u64,
    /// Current file length.
    end: u64,
    max_bytes: u64,
    /// t-582: a failed append's partial record could not be cut off: the next append cuts it off first, or fails rather than write
    /// after it.
    torn: bool,
    /// t-2866: an announcement the hub does not have yet, `(first, last)` (`last` `None` while it is written): the size cap drops
    /// none of it until it is acknowledged, so an announcement larger than the cap is never pushed out by itself before it is sent.
    /// Given up when what came after it alone outgrows the cap, so the log stays within the announcement plus one cap.
    hold: Option<(u64, Option<u64>)>,
    marks: Arc<Marks>,
    /// Test seam: the next record write stops after this many bytes and fails (a short write, then `ENOSPC`).
    #[cfg(test)]
    fail_after: Option<usize>,
    /// Test seam: how many more records the disk takes; `None`: no bound.
    #[cfg(test)]
    pub(crate) room: Option<usize>,
}

impl DiskEventLog {
    /// Open (or create) the buffer in `dir`, recovering from a torn tail.
    pub fn open(dir: &Path, max_bytes: u64) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let log_path = dir.join("events.log");
        if !log_path.exists() {
            write_log(&log_path, 1, &[])?;
        }
        let mut file = OpenOptions::new().read(true).write(true).open(&log_path)?;
        let first_seq = read_header(&mut file)?;

        let mut offsets = Vec::new();
        let mut pos = HEADER_LEN;
        {
            let mut reader = io::BufReader::new(&file);
            while let Some(payload) = read_record(&mut reader) {
                offsets.push(pos);
                pos += RECORD_HEAD + payload.len() as u64;
            }
        }
        // Drop a damaged tail so appends continue from the last good record.
        if file.metadata()?.len() != pos {
            file.set_len(pos)?;
        }
        file.seek(SeekFrom::End(0))?;

        let next_seq = first_seq
            .checked_add(offsets.len() as u64)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "sequence overflow"))?;
        let stored_ack = fs::read(dir.join("ack"))
            .ok()
            .and_then(|b| <[u8; 8]>::try_from(b.as_slice()).ok())
            .map_or(0, u64::from_le_bytes);
        let acked = stored_ack.min(next_seq.saturating_sub(1));
        let mut log = Self {
            dir: dir.to_path_buf(),
            file,
            offsets,
            first_seq,
            acked,
            end: pos,
            max_bytes,
            torn: false,
            hold: None,
            marks: Arc::default(),
            #[cfg(test)]
            fail_after: None,
            #[cfg(test)]
            room: None,
        };
        // t-584 (C2): the ack is synced, the log's last records may not be: after a power loss the hub can hold numbers the log lost.
        // Numbering goes on after the ack (everything retained is acknowledged then), so no new event takes a number the hub would take
        // for a Duplicate and drop.
        if stored_ack > acked {
            if let Some(next) = stored_ack.checked_add(1) {
                log.advance_to(next)?;
            }
        }
        log.mark();
        Ok(log)
    }

    /// [`Self::open`], and a log that is not one (its header damaged or missing: a disk fault, a file put there by hand) is set aside
    /// first, never deleted, with its ack (`events.log.unreadable-<unix_secs>`, see `agora_platform::set_aside`), so the node still
    /// starts, with a fresh log. Returns where the unreadable log went. Shutdown safety: a node that could not read its log did not start.
    pub fn open_or_set_aside(
        dir: &Path,
        max_bytes: u64,
        unix_secs: u64,
    ) -> io::Result<(Self, Option<PathBuf>)> {
        match Self::open(dir, max_bytes) {
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                let tag = format!("unreadable-{unix_secs}");
                let log = agora_platform::set_aside(&dir.join("events.log"), &tag)?;
                match agora_platform::set_aside(&dir.join("ack"), &tag) {
                    Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                    _ => {}
                }
                Ok((Self::open(dir, max_bytes)?, Some(log)))
            }
            r => r.map(|log| (log, None)),
        }
    }

    /// The number the next appended event will get.
    pub fn next_seq(&self) -> u64 {
        self.first_seq.saturating_add(self.offsets.len() as u64)
    }

    /// Lowest sequence number still retained (equals `next_seq` when nothing is retained).
    pub fn oldest_retained(&self) -> u64 {
        self.first_seq
    }

    pub fn acked(&self) -> u64 {
        self.acked
    }

    /// See [`Marks`].
    pub fn marks(&self) -> Arc<Marks> {
        Arc::clone(&self.marks)
    }

    fn mark(&self) {
        let last = self.next_seq().saturating_sub(1);
        let before = self.marks.last.swap(last, Ordering::AcqRel);
        self.marks.acked.store(self.acked, Ordering::Release);
        if last > before {
            self.marks.wake();
        }
    }

    /// t-2866: an announcement starts at `seq`: the size cap keeps it from there until [`hold_through`](Self::hold_through) names its
    /// end and the consumer acknowledges that. A second one while the first is held widens the hold to both.
    pub fn hold_from(&mut self, seq: u64) {
        self.hold = Some(match self.hold {
            Some((first, _)) => (first.min(seq), None),
            None => (seq, None),
        });
    }

    /// t-2866: the announcement being held ends at `seq` (before its start: it wrote nothing, and nothing is held).
    pub fn hold_through(&mut self, seq: u64) {
        self.hold = match self.hold {
            Some((first, _)) if seq >= first && seq > self.acked => Some((first, Some(seq))),
            _ => None,
        };
    }

    /// Number of retained events (acknowledged ones are reclaimed lazily).
    pub fn len(&self) -> usize {
        self.offsets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.offsets.is_empty()
    }

    /// Append an event. It reaches the OS before this returns (it survives a process crash); call
    /// [`sync`](Self::sync) at batch boundaries to also survive power loss.
    pub fn append(&mut self, payload: &[u8]) -> io::Result<Appended> {
        let Some(seq) = self.first_seq.checked_add(self.offsets.len() as u64) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "event sequence exhausted",
            ));
        };
        // t-582: a record cut short by a failed write is never followed by another: it is cut off at once, or before the next write.
        if self.torn {
            self.cut_back()?;
        }
        let buf = encode(payload)?;
        if let Err(e) = self.write_record(&buf) {
            if self.cut_back().is_err() {
                self.torn = true;
            }
            return Err(e);
        }
        self.offsets.push(self.end);
        self.end += buf.len() as u64;
        self.mark();
        // t-584 (C3): the event is written; an eviction that fails now (a full disk at the cap) leaves the log over its cap, and the
        // event is still answered as appended: an error would invite a duplicate retry.
        let evicted_unacked = if self.end > self.max_bytes {
            self.evict().unwrap_or_else(|e| {
                crate::log_line!(
                    "events: the buffer is over its cap and could not drop old events: {e}"
                );
                0
            })
        } else {
            0
        };
        Ok(Appended {
            seq,
            evicted_unacked,
        })
    }

    /// Cuts the file back to the end of the last whole record and writes from there again (t-582).
    fn cut_back(&mut self) -> io::Result<()> {
        self.file.set_len(self.end)?;
        self.file.seek(SeekFrom::Start(self.end))?;
        self.torn = false;
        Ok(())
    }

    fn write_record(&mut self, buf: &[u8]) -> io::Result<()> {
        #[cfg(test)]
        if self.room == Some(0) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        #[cfg(test)]
        {
            self.room = self.room.map(|n| n - 1);
        }
        #[cfg(test)]
        if let Some(n) = self.fail_after.take() {
            self.file.write_all(&buf[..n.min(buf.len())])?;
            return Err(io::Error::other("injected short write"));
        }
        self.file.write_all(buf)
    }

    /// Flush buffered data to stable storage.
    pub fn sync(&mut self) -> io::Result<()> {
        self.file.sync_data()
    }

    /// The consumer acknowledged everything up to and including `seq`. Acks never move backwards and are
    /// clamped to what was produced. The ack is durable before this returns.
    pub fn ack(&mut self, seq: u64) -> io::Result<()> {
        let Some((dir, seq)) = self.ack_due(seq) else {
            return Ok(());
        };
        write_ack(&dir, seq)?;
        self.ack_written(seq)
    }

    /// [`ack`](Self::ack) in two steps, so the log is free while the disk writes the ack file (t-13496): what is to be written with
    /// [`write_ack`], if anything, and after that [`ack_written`](Self::ack_written). No other ack may run in between.
    pub fn ack_due(&self, seq: u64) -> Option<(PathBuf, u64)> {
        let seq = seq.min(self.next_seq() - 1);
        (seq > self.acked).then(|| (self.dir.clone(), seq))
    }

    /// The ack file holds `seq`: only now may what it covers be reclaimed.
    pub fn ack_written(&mut self, seq: u64) -> io::Result<()> {
        self.acked = seq;
        self.mark();
        if self
            .hold
            .is_some_and(|(_, last)| last.is_some_and(|last| seq >= last))
        {
            self.hold = None;
        }
        self.compact()
    }

    /// Starts numbering at `next` and forgets what is retained: for a node whose consumer is already past everything it has
    /// (the consumer acknowledged those numbers for an earlier life of this producer, and this buffer started over). A no-op when
    /// `next` is not ahead of the next number. Everything before `next` counts as acknowledged afterwards.
    pub fn advance_to(&mut self, next: u64) -> io::Result<()> {
        if next <= self.next_seq() {
            return Ok(());
        }
        let path = self.dir.join("events.log");
        write_log(&path, next, &[])?;
        let mut file = OpenOptions::new().read(true).write(true).open(&path)?;
        file.seek(SeekFrom::End(0))?;
        self.file = file;
        self.offsets.clear();
        self.first_seq = next;
        self.end = HEADER_LEN;
        self.torn = false;
        self.mark();
        self.ack(next - 1)
    }

    /// The first retained event, acknowledged or not, for which `pick` says yes, read from disk one record at a time (a start-up
    /// check must not hold the whole backlog in memory). Acknowledged events count too: a resync replays from the oldest retained.
    pub fn find_retained(
        &self,
        mut pick: impl FnMut(&[u8]) -> bool,
    ) -> io::Result<Option<Vec<u8>>> {
        let Some(start) = self.offsets.first() else {
            return Ok(None);
        };
        let mut f = File::open(self.dir.join("events.log"))?;
        f.seek(SeekFrom::Start(*start))?;
        let mut reader = io::BufReader::new(f.take(self.end - start));
        while let Some(p) = read_record(&mut reader) {
            if pick(&p) {
                return Ok(Some(p));
            }
        }
        Ok(None)
    }

    /// Whether this log holds or numbered anything (a fresh log holds nothing and starts at 1).
    pub fn is_pristine(&self) -> bool {
        self.offsets.is_empty() && self.first_seq == 1 && self.acked == 0
    }

    /// Moves this log out of the way, never deleting it: `events.log` becomes `events.<label>.<unix_secs>.log` in the same folder
    /// (and the ack file `events.<label>.<unix_secs>.ack`), with `-2`, `-3`, ... added when that name is taken. `label` is reduced
    /// to `[A-Za-z0-9._-]` (others become `_`, at most 64 characters). Returns the new path of the log; opening the folder
    /// afterwards starts a fresh, empty log numbered from 1.
    pub fn set_aside(self, label: &str, unix_secs: u64) -> io::Result<PathBuf> {
        let Self { dir, file, .. } = self;
        drop(file);
        let label: String = label
            .chars()
            .take(64)
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let label = if label.is_empty() { "_".into() } else { label };
        let stem = free_stem(&dir, &label, unix_secs);
        let log = dir.join(format!("{stem}.log"));
        fs::rename(dir.join("events.log"), &log)?;
        let ack = dir.join("ack");
        if ack.exists() {
            fs::rename(ack, dir.join(format!("{stem}.ack")))?;
        }
        Ok(log)
    }

    /// ADR-0212: sets this log and its ack aside, never deleting them, as `events.hub-<label>.<unix_secs>.log` and `.ack`, and goes on
    /// as a new, empty log numbered from 1. Returns where the old log is now. For a log in use: on an error nothing has changed, and it
    /// goes on as it was.
    ///
    /// The new log is made and on the disk before anything is renamed, so a disk without room stops this first. The ack goes before the
    /// log: a stop in between leaves the whole old log in its place (without its ack), and a stop after both finds no log, which
    /// [`open`](Self::open) makes empty.
    pub fn begin_anew(&mut self, label: &str, unix_secs: u64) -> io::Result<PathBuf> {
        let next = self.dir.join("events.next");
        write_log(&next, 1, &[])?;
        let mut file = OpenOptions::new().read(true).write(true).open(&next)?;
        file.seek(SeekFrom::End(0))?;
        let stem = free_stem(&self.dir, &format!("{HUB_LABEL}{label}"), unix_secs);
        let (log, ack) = (self.dir.join("events.log"), self.dir.join("ack"));
        let old_log = self.dir.join(format!("{stem}.log"));
        let old_ack = self.dir.join(format!("{stem}.ack"));
        let ack_moved = match fs::rename(&ack, &old_ack) {
            Ok(()) => true,
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(e) => return Err(e),
        };
        // Back in its place. Should that fail too, the log only sends again what the hub knows by its numbers.
        let ack_back = || {
            if ack_moved {
                let _ = fs::rename(&old_ack, &ack);
            }
        };
        if let Err(e) = fs::rename(&log, &old_log) {
            ack_back();
            return Err(e);
        }
        if let Err(e) = fs::rename(&next, &log) {
            fs::rename(&old_log, &log)?;
            ack_back();
            return Err(e);
        }
        agora_platform::sync_parent_dir(&log);
        self.file = file;
        self.offsets.clear();
        self.first_seq = 1;
        self.acked = 0;
        self.end = HEADER_LEN;
        self.torn = false;
        self.hold = None;
        self.mark();
        Ok(old_log)
    }

    /// Events after `after`, in order, for replay following a reconnect (`after` is the consumer's ack).
    pub fn replay_after(&self, after: u64) -> Result<Vec<Vec<u8>>, ReplayError> {
        self.replay_after_max(after, usize::MAX)
    }

    /// Like [`replay_after`](Self::replay_after), at most `max` events, reading only those from disk (one uplink batch
    /// must not cost a read of the whole backlog).
    pub fn replay_after_max(&self, after: u64, max: usize) -> Result<Vec<Vec<u8>>, ReplayError> {
        if after.saturating_add(1) < self.first_seq {
            return Err(ReplayError::Stale {
                oldest_retained: self.first_seq,
            });
        }
        let idx = after
            .checked_add(1)
            .and_then(|next| usize::try_from(next - self.first_seq).ok())
            .unwrap_or(usize::MAX);
        let Some(start) = self.offsets.get(idx) else {
            return Ok(Vec::new());
        };
        let stop = self
            .offsets
            .get(idx.saturating_add(max))
            .copied()
            .unwrap_or(self.end);
        let mut f = File::open(self.dir.join("events.log"))?;
        f.seek(SeekFrom::Start(*start))?;
        let mut reader = io::BufReader::new(f.take(stop - start));
        let mut out = Vec::with_capacity((self.offsets.len() - idx).min(max));
        while let Some(p) = read_record(&mut reader) {
            out.push(p);
        }
        Ok(out)
    }

    /// Reclaim acknowledged events once enough of the file is dead weight.
    fn compact(&mut self) -> io::Result<()> {
        // The size cap may already have dropped events past the ack: then nothing retained is acknowledged.
        let dead = usize::try_from((self.acked + 1).saturating_sub(self.first_seq))
            .unwrap_or(0)
            .min(self.offsets.len());
        if dead == 0 {
            return Ok(());
        }
        let dead_bytes = self.offsets.get(dead).copied().unwrap_or(self.end) - HEADER_LEN;
        if dead_bytes >= MIN_COMPACT.max((self.end - HEADER_LEN) / 2) {
            self.rewrite_from(dead)?;
        }
        Ok(())
    }

    /// Size cap: drop the oldest events down to 80% of the cap (always keeping the newest). Returns how
    /// many dropped events had not been acknowledged.
    fn evict(&mut self) -> io::Result<u64> {
        let target = self.max_bytes / 10 * 8;
        let mut keep_from = self
            .offsets
            .iter()
            .position(|o| self.end - o <= target)
            .unwrap_or(self.offsets.len() - 1);
        // t-2866: an announcement not yet acknowledged is kept whole, while what came after it stays within the cap.
        if let Some((first, last)) = self.hold {
            let index = |seq: u64| {
                usize::try_from(seq.saturating_sub(self.first_seq)).unwrap_or(usize::MAX)
            };
            let after = last
                .and_then(|last| self.offsets.get(index(last.saturating_add(1))).copied())
                .unwrap_or(self.end);
            if self.end - after > self.max_bytes {
                // Operational log, not UI text: the announcement is dropped as before, and the hub resyncs again later.
                crate::log_line!(
                    "events: an announcement from {first} not yet acknowledged is no longer kept from the size cap: what came after it outgrew the cap"
                );
                self.hold = None;
            } else {
                keep_from = keep_from.min(index(first));
            }
        }
        if keep_from == 0 {
            return Ok(0);
        }
        // Events before `first_seq` were dropped (and counted) by an earlier eviction.
        let first_dropped_unacked = (self.acked + 1).max(self.first_seq);
        let last_dropped = self.first_seq + keep_from as u64 - 1;
        let evicted = if last_dropped >= first_dropped_unacked {
            last_dropped - first_dropped_unacked + 1
        } else {
            0
        };
        self.rewrite_from(keep_from)?;
        Ok(evicted)
    }

    /// Rewrite the log without its first `drop` records (atomically, via a temporary file).
    fn rewrite_from(&mut self, drop: usize) -> io::Result<()> {
        let Some(&start) = self.offsets.get(drop) else {
            // Dropping everything: start an empty log at the next sequence number.
            let next = self.next_seq();
            write_log(&self.dir.join("events.log"), next, &[])?;
            self.reopen(next, Vec::new(), HEADER_LEN)?;
            return Ok(());
        };
        let mut tail = vec![0u8; usize::try_from(self.end - start).unwrap_or(0)];
        let mut f = File::open(self.dir.join("events.log"))?;
        f.seek(SeekFrom::Start(start))?;
        f.read_exact(&mut tail)?;
        let new_first = self.first_seq + drop as u64;
        write_log(&self.dir.join("events.log"), new_first, &tail)?;
        let shift = start - HEADER_LEN;
        let offsets = self.offsets[drop..].iter().map(|o| o - shift).collect();
        self.reopen(new_first, offsets, HEADER_LEN + tail.len() as u64)
    }

    fn reopen(&mut self, first_seq: u64, offsets: Vec<u64>, end: u64) -> io::Result<()> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(self.dir.join("events.log"))?;
        file.seek(SeekFrom::End(0))?;
        self.file = file;
        self.first_seq = first_seq;
        self.offsets = offsets;
        self.end = end;
        Ok(())
    }
}

/// ADR-0212: how the label of a log set aside for another Agora begins ([`DiskEventLog::begin_anew`]).
pub const HUB_LABEL: &str = "hub-";

/// A name in `dir` that neither a log nor an ack set aside has yet: `events.<label>.<unix_secs>`, with `-2`, `-3`, ... when taken.
fn free_stem(dir: &Path, label: &str, unix_secs: u64) -> String {
    let mut stem = format!("events.{label}.{unix_secs}");
    let mut n = 1;
    while dir.join(format!("{stem}.log")).exists() || dir.join(format!("{stem}.ack")).exists() {
        n += 1;
        stem = format!("events.{label}.{unix_secs}-{n}");
    }
    stem
}

/// t-10727 (decisions.md 2026-12-13 item 16 (a), t-6727): the label of a buffer the owner set aside after the hub refused one of its
/// events as divergent ([`set_aside_refused`]).
pub const REFUSED_LABEL: &str = "refused";

/// t-10727: sets the event buffer in `dir` aside as `events.refused.<unix_secs>.log` (and its ack), kept for a support look and never
/// deleted, so the node starts over with a fresh log: on its next link the hub is ahead of it, and the node numbers on from the hub's
/// next number and states what it runs now (`EventSink::catch_up_with_hub`, ADR-0054 and ADR-0055), the way a node whose log named
/// another producer starts over. The refused event goes aside with the log and is never sent again. Only for a node that is not
/// running (the caller holds the data folder's lock). Returns where the log went.
pub fn set_aside_refused(dir: &Path, unix_secs: u64) -> io::Result<PathBuf> {
    DiskEventLog::open(dir, u64::MAX)?.set_aside(REFUSED_LABEL, unix_secs)
}

/// t-10727: the logs [`set_aside_refused`] set aside in `dir`, oldest name first, for `agora doctor`.
pub fn refused_set_asides(dir: &Path) -> Vec<PathBuf> {
    logs_named(dir, &format!("events.{REFUSED_LABEL}."))
}

/// ADR-0212: the logs [`DiskEventLog::begin_anew`] set aside in `dir`, by name, for `agora doctor`.
pub fn hub_set_asides(dir: &Path) -> Vec<PathBuf> {
    logs_named(dir, &format!("events.{HUB_LABEL}"))
}

fn logs_named(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".log"))
                })
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

/// The first sequence number the log's header holds. `InvalidData` only for a file that is not a log (a header cut short, another
/// format): [`DiskEventLog::open_or_set_aside`] sets those aside. Any other error (a disk error, no permission) is returned as it is, so
/// a good log that cannot be read just now is never set aside.
fn read_header(r: &mut impl Read) -> io::Result<u64> {
    let mut header = [0u8; HEADER_LEN as usize];
    r.read_exact(&mut header).map_err(|e| {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            io::Error::new(io::ErrorKind::InvalidData, "event log header missing")
        } else {
            e
        }
    })?;
    if &header[..8] != MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not an event log",
        ));
    }
    let mut first = [0u8; 8];
    first.copy_from_slice(&header[8..]);
    Ok(u64::from_le_bytes(first).max(1))
}

/// Write a complete log file atomically: temporary file, flush to disk, rename over the target.
fn write_log(path: &Path, first_seq: u64, records: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut f = File::create(&tmp)?;
        f.write_all(MAGIC)?;
        f.write_all(&first_seq.to_le_bytes())?;
        f.write_all(records)?;
        f.sync_data()?;
    }
    fs::rename(&tmp, path)?;
    agora_platform::sync_parent_dir(path);
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A test's folder, removed when the test ends (before, every run left one `agora-evbuf-*` folder per test). Each test binds it
    /// before the log it opens there, so the log has dropped by then.
    struct Tmp(PathBuf);

    impl std::ops::Deref for Tmp {
        type Target = PathBuf;
        fn deref(&self) -> &PathBuf {
            &self.0
        }
    }

    impl AsRef<Path> for Tmp {
        fn as_ref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn dir() -> Tmp {
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!(
            "agora-evbuf-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&d);
        Tmp(d)
    }

    fn ev(i: u32) -> Vec<u8> {
        format!("event-{i}").into_bytes()
    }

    fn evs(range: std::ops::RangeInclusive<u32>) -> Vec<Vec<u8>> {
        range.map(ev).collect()
    }

    /// ADR-0212: the log and its ack go aside whole and the same log goes on empty, numbered from 1; what is read without the lock too.
    #[test]
    fn a_log_begun_anew_keeps_the_old_one_whole_and_numbers_from_one() {
        let d = dir();
        let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
        for i in 1..=5 {
            log.append(&ev(i)).unwrap();
        }
        log.ack(3).unwrap();
        log.hold_from(4);
        let marks = log.marks();
        let old = log.begin_anew("ab12", 7).unwrap();
        assert_eq!(old, d.join("events.hub-ab12.7.log"));
        assert!(d.join("events.hub-ab12.7.ack").is_file());
        assert!(log.is_pristine());
        assert_eq!((marks.last(), marks.acked()), (0, 0));
        assert_eq!(log.append(&ev(9)).unwrap().seq, 1);
        assert_eq!(log.replay_after(0).unwrap(), evs(9..=9));
        // A second one in the same second has a name of its own.
        let again = log.begin_anew("ab12", 7).unwrap();
        assert_eq!(again, d.join("events.hub-ab12.7-2.log"));
        drop(log);
        assert!(DiskEventLog::open(&d, 1 << 20).unwrap().is_pristine());
        // The one set aside is a whole log: put in a folder of its own it reads as it did.
        let look = dir();
        fs::create_dir_all(&look).unwrap();
        fs::copy(&old, look.join("events.log")).unwrap();
        fs::copy(old.with_extension("ack"), look.join("ack")).unwrap();
        let kept = DiskEventLog::open(&look, 1 << 20).unwrap();
        assert_eq!(kept.replay_after(0).unwrap(), evs(1..=5));
        assert_eq!(kept.acked(), 3);
    }

    /// ADR-0212: when the new log cannot be made (no room, stood for by a folder in its place) nothing has moved, and the log goes on.
    #[test]
    fn a_log_that_cannot_begin_anew_goes_on_as_it_was() {
        let d = dir();
        let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
        for i in 1..=3 {
            log.append(&ev(i)).unwrap();
        }
        log.ack(2).unwrap();
        fs::create_dir_all(d.join("events.next").join("full")).unwrap();
        assert!(log.begin_anew("ab12", 7).is_err());
        assert!(!d.join("events.hub-ab12.7.log").exists());
        assert!(!d.join("events.hub-ab12.7.ack").exists());
        assert_eq!(log.append(&ev(4)).unwrap().seq, 4);
        drop(log);
        let log = DiskEventLog::open(&d, 1 << 20).unwrap();
        assert_eq!(log.replay_after(0).unwrap(), evs(1..=4));
        assert_eq!(log.acked(), 2);
    }

    /// ADR-0212 decision 4: a stop between the steps leaves the whole old log, or none at all, never a part of it under the new one's
    /// numbers.
    #[test]
    fn a_stop_while_a_log_begins_anew_leaves_the_old_one_or_an_empty_one() {
        let d = dir();
        let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
        for i in 1..=3 {
            log.append(&ev(i)).unwrap();
        }
        log.ack(2).unwrap();
        drop(log);
        // The new log is made, nothing renamed.
        write_log(&d.join("events.next"), 1, &[]).unwrap();
        let log = DiskEventLog::open(&d, 1 << 20).unwrap();
        assert_eq!((log.next_seq(), log.acked()), (4, 2));
        drop(log);
        // The ack renamed, the log not yet.
        fs::rename(d.join("ack"), d.join("events.hub-ab12.7.ack")).unwrap();
        let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
        assert_eq!(log.replay_after(0).unwrap(), evs(1..=3));
        // Finished later in the same second: the ack already there keeps its name.
        assert_eq!(
            log.begin_anew("ab12", 7).unwrap(),
            d.join("events.hub-ab12.7-2.log")
        );
        log.append(&ev(8)).unwrap();
        log.ack(1).unwrap();
        drop(log);
        // Both renamed, the new log not in its place.
        fs::rename(d.join("ack"), d.join("events.hub-ab12.8.ack")).unwrap();
        fs::rename(d.join("events.log"), d.join("events.hub-ab12.8.log")).unwrap();
        assert!(DiskEventLog::open(&d, 1 << 20).unwrap().is_pristine());
    }

    #[test]
    fn numbers_events_from_one_and_replays_in_order() {
        let d = dir();
        let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
        assert_eq!(log.next_seq(), 1);
        for i in 1..=5 {
            assert_eq!(
                log.append(&ev(i)).unwrap(),
                Appended {
                    seq: u64::from(i),
                    evicted_unacked: 0
                }
            );
        }
        assert_eq!(log.replay_after(0).unwrap(), evs(1..=5));
        assert_eq!(log.replay_after(3).unwrap(), evs(4..=5));
        assert!(log.replay_after(5).unwrap().is_empty());
        assert!(log.replay_after(99).unwrap().is_empty());
    }

    /// t-582: an append that fails after writing part of its record (a disk that fills mid-write: a short write, then `ENOSPC`)
    /// leaves nothing behind, so the events appended after it are stored where the log says and replayed, also after a restart.
    /// Before, the partial bytes stayed: the next record landed after them while its offset said otherwise, every later replay stopped
    /// at the torn record (the uplink sent nothing more), and the next open cut off every event appended after the failure.
    #[test]
    fn a_failed_append_leaves_nothing_behind() {
        let d = dir();
        {
            let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
            log.append(&ev(1)).unwrap();
            log.append(&ev(2)).unwrap();
            log.fail_after = Some(5);
            assert!(log.append(&ev(3)).is_err());
            // The caller goes on (a full disk must never stop agents): the next event gets the same number.
            assert_eq!(log.append(&ev(3)).unwrap().seq, 3);
            assert_eq!(log.append(&ev(4)).unwrap().seq, 4);
            assert_eq!(log.replay_after(0).unwrap(), evs(1..=4));
        }
        let log = DiskEventLog::open(&d, 1 << 20).unwrap();
        assert_eq!(log.replay_after(0).unwrap(), evs(1..=4));
        assert_eq!(log.next_seq(), 5);
    }

    #[test]
    fn catch_up_replaces_the_torn_file_but_keeps_an_open_hold() {
        let d = dir();
        let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
        log.hold_from(1);
        log.torn = true;
        log.advance_to(5).unwrap();
        assert!(!log.torn);
        assert_eq!(log.hold, Some((1, None)));
        assert_eq!(log.append(&ev(5)).unwrap().seq, 5);
        drop(log);
        let reopened = DiskEventLog::open(&d, 1 << 20).unwrap();
        assert_eq!(reopened.replay_after(4).unwrap(), vec![ev(5)]);
    }

    /// t-584 (C2): after a power loss that lost the log's unsynced tail but not the synced ack, numbering goes on after the ack: the
    /// hub holds everything up to it, so a number at or below it would be its Duplicate and dropped silently (a restart's
    /// `NodeOnline` among them). Before, the ack was clamped to the log's last number and numbering restarted below it.
    #[test]
    fn numbering_goes_on_after_an_ack_the_log_lost_the_tail_of() {
        let d = dir();
        let cut = {
            let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
            for i in 1..=5 {
                log.append(&ev(i)).unwrap();
            }
            log.ack(5).unwrap();
            log.offsets[3]
        };
        // Events 4 and 5 were never synced: the power loss took them; the ack (5) was synced.
        std::fs::OpenOptions::new()
            .write(true)
            .open(d.join("events.log"))
            .unwrap()
            .set_len(cut)
            .unwrap();
        let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
        assert_eq!((log.next_seq(), log.acked()), (6, 5));
        assert_eq!(log.append(&ev(6)).unwrap().seq, 6);
        assert_eq!(log.replay_after(5).unwrap(), evs(6..=6));
        drop(log);
        let log = DiskEventLog::open(&d, 1 << 20).unwrap();
        assert_eq!((log.next_seq(), log.acked()), (7, 5));
    }

    /// t-584 (C3): an event written whose eviction afterwards fails (a full disk at the cap: the rewrite cannot be made) is answered
    /// as appended, and stays to be replayed: an error for it would invite a duplicate retry.
    #[test]
    fn an_append_that_wrote_its_event_succeeds_when_only_the_eviction_fails() {
        let d = dir();
        let mut log = DiskEventLog::open(&d, 64).unwrap();
        // The rewrite's temporary file cannot be made: a folder stands at its name.
        std::fs::create_dir_all(d.join("events.tmp")).unwrap();
        let mut seqs = Vec::new();
        for i in 1..=6 {
            seqs.push(
                log.append(&ev(i))
                    .expect("appended though the eviction failed")
                    .seq,
            );
        }
        assert_eq!(seqs, vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(log.replay_after(0).unwrap(), evs(1..=6));
    }

    #[test]
    fn a_bounded_replay_reads_at_most_max_events_with_the_same_rules() {
        let d = dir();
        let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
        for i in 1..=5 {
            log.append(&ev(i)).unwrap();
        }
        assert_eq!(log.replay_after_max(0, 2).unwrap(), evs(1..=2));
        assert_eq!(log.replay_after_max(3, 2).unwrap(), evs(4..=5));
        assert_eq!(log.replay_after_max(3, 99).unwrap(), evs(4..=5));
        assert!(log.replay_after_max(0, 0).unwrap().is_empty());
        assert!(log.replay_after_max(5, 2).unwrap().is_empty());
    }

    #[test]
    fn restart_replays_exactly_the_events_after_the_last_ack() {
        let d = dir();
        {
            let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
            for i in 1..=10 {
                log.append(&ev(i)).unwrap();
            }
            log.ack(4).unwrap();
            // The process dies here without a clean shutdown: nothing is flushed explicitly.
        }
        let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
        assert_eq!(log.acked(), 4);
        assert_eq!(log.next_seq(), 11);
        assert_eq!(log.replay_after(log.acked()).unwrap(), evs(5..=10));
        // Numbering continues where it left off.
        assert_eq!(log.append(&ev(11)).unwrap().seq, 11);
        log.ack(11).unwrap();
        drop(log);
        let log = DiskEventLog::open(&d, 1 << 20).unwrap();
        assert!(log.replay_after(log.acked()).unwrap().is_empty());
        assert_eq!(log.next_seq(), 12);
    }

    #[test]
    fn acks_never_move_backwards_and_are_clamped() {
        let d = dir();
        let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
        for i in 1..=3 {
            log.append(&ev(i)).unwrap();
        }
        log.ack(2).unwrap();
        log.ack(1).unwrap();
        assert_eq!(log.acked(), 2);
        log.ack(1000).unwrap();
        assert_eq!(log.acked(), 3);
    }

    #[test]
    fn find_retained_sees_acknowledged_events_too() {
        let d = dir();
        let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
        assert!(log.is_pristine());
        assert_eq!(log.find_retained(|_| true).unwrap(), None);
        for i in 1..=4 {
            log.append(&ev(i)).unwrap();
        }
        log.ack(4).unwrap();
        assert!(!log.is_pristine());
        assert_eq!(log.find_retained(|p| p == ev(1)).unwrap(), Some(ev(1)));
        assert_eq!(log.find_retained(|p| p == ev(9)).unwrap(), None);
    }

    #[test]
    fn a_log_set_aside_is_renamed_never_deleted_and_a_fresh_one_starts_at_1() {
        let d = dir();
        let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
        for i in 1..=3 {
            log.append(&ev(i)).unwrap();
        }
        log.ack(1).unwrap();
        let kept = log.set_aside("lo/cal", 1700).unwrap();
        assert_eq!(kept, d.join("events.lo_cal.1700.log"));
        assert!(d.join("events.lo_cal.1700.ack").exists());
        assert!(!d.join("ack").exists());
        let old = DiskEventLog::open(&d, 1 << 20).unwrap();
        assert_eq!((old.next_seq(), old.acked()), (1, 0));
        // The same name in the same second does not overwrite the first.
        assert_eq!(
            old.set_aside("lo/cal", 1700).unwrap(),
            d.join("events.lo_cal.1700-2.log")
        );
        let bytes = fs::read(&kept).unwrap();
        assert_eq!(&bytes[..8], MAGIC);
    }

    #[test]
    fn a_torn_final_write_is_discarded_and_earlier_events_survive() {
        let d = dir();
        {
            let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
            for i in 1..=3 {
                log.append(&ev(i)).unwrap();
            }
        }
        let path = d.join("events.log");
        let len = fs::metadata(&path).unwrap().len();
        // Cut the last record in half, as a crash mid-write would.
        OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(len - 4)
            .unwrap();
        let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
        assert_eq!(log.replay_after(0).unwrap(), evs(1..=2));
        assert_eq!(log.append(&ev(30)).unwrap().seq, 3);
        assert_eq!(log.replay_after(0).unwrap(), vec![ev(1), ev(2), ev(30)]);
    }

    #[test]
    fn a_corrupted_record_ends_the_log_there() {
        let d = dir();
        {
            let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
            for i in 1..=3 {
                log.append(&ev(i)).unwrap();
            }
        }
        let path = d.join("events.log");
        let mut bytes = fs::read(&path).unwrap();
        // Flip a byte inside the second record's payload.
        let second =
            HEADER_LEN as usize + RECORD_HEAD as usize + ev(1).len() + RECORD_HEAD as usize;
        bytes[second] ^= 0xff;
        fs::write(&path, bytes).unwrap();
        let log = DiskEventLog::open(&d, 1 << 20).unwrap();
        assert_eq!(log.replay_after(0).unwrap(), evs(1..=1));
    }

    /// t-2866: an announcement held from the size cap keeps every one of its events, however large, until the consumer acknowledges
    /// its last; then the cap drops it again. What comes after it may grow up to one cap; past that the hold is given up, so the log is
    /// never more than the announcement plus one cap.
    #[test]
    fn an_announcement_is_held_from_the_size_cap_until_it_is_acknowledged() {
        let d = dir();
        let rec = encode(&ev(100)).unwrap().len() as u64;
        let cap = rec * 10 + HEADER_LEN;
        let mut log = DiskEventLog::open(&d, cap).unwrap();
        for i in 100..105 {
            log.append(&ev(i)).unwrap();
        }
        // An announcement of 25 events: two and a half caps.
        let first = log.next_seq();
        log.hold_from(first);
        for i in 0..25 {
            log.append(&ev(200 + i)).unwrap();
        }
        let last = log.next_seq() - 1;
        log.hold_through(last);
        assert_eq!(
            log.oldest_retained(),
            first,
            "what came before it went, none of it"
        );
        // What follows may grow to a cap while the announcement is held.
        for i in 0..8 {
            log.append(&ev(300 + i)).unwrap();
        }
        assert_eq!(log.oldest_retained(), first);
        // Acknowledged: the cap applies again at the next append.
        log.ack(last).unwrap();
        log.append(&ev(400)).unwrap();
        assert!(log.oldest_retained() > last);

        // Never acknowledged: once what came after it outgrows the cap, the hold is given up.
        let first = log.next_seq();
        log.hold_from(first);
        for i in 0..25 {
            log.append(&ev(500 + i)).unwrap();
        }
        log.hold_through(log.next_seq() - 1);
        for i in 0..12 {
            log.append(&ev(600 + i)).unwrap();
        }
        assert!(log.oldest_retained() > first, "given up");
        assert!(log.end <= cap, "within the cap again");
        // An announcement that wrote nothing holds nothing.
        log.hold_from(log.next_seq());
        log.hold_through(log.next_seq() - 1);
        assert_eq!(log.hold, None);
    }

    #[test]
    fn the_size_cap_drops_oldest_events_and_makes_old_resumes_stale() {
        let d = dir();
        let rec = encode(&ev(100)).unwrap().len() as u64;
        // Room for about ten records.
        let mut log = DiskEventLog::open(&d, rec * 10 + HEADER_LEN).unwrap();
        let mut evicted = 0;
        for i in 100..130 {
            evicted += log.append(&ev(i)).unwrap().evicted_unacked;
        }
        assert!(evicted > 0, "unacknowledged events were dropped");
        assert!(log.len() <= 10);
        assert_eq!(log.next_seq(), 31);
        assert!(log.oldest_retained() > 1);
        // The consumer is far behind: it must resync, not receive a gap silently.
        match log.replay_after(0) {
            Err(ReplayError::Stale { oldest_retained }) => {
                assert_eq!(oldest_retained, log.oldest_retained())
            }
            other => panic!("expected Stale, got {other:?}"),
        }
        // A consumer that is current is fine, and the newest events are intact.
        let tail = log.replay_after(log.oldest_retained() - 1).unwrap();
        assert_eq!(tail.last().unwrap(), &ev(129));
        assert_eq!(tail.len(), log.len());
        // The eviction itself survives a restart.
        let n = log.next_seq();
        let first = log.oldest_retained();
        drop(log);
        let log = DiskEventLog::open(&d, rec * 10 + HEADER_LEN).unwrap();
        assert_eq!((log.oldest_retained(), log.next_seq()), (first, n));
    }

    #[test]
    fn an_ack_older_than_what_the_size_cap_kept_drops_nothing_retained() {
        let d = dir();
        let cap = 200 * 1024;
        let mut log = DiskEventLog::open(&d, cap).unwrap();
        // Events 1..=10 are on their way to the hub when a burst overflows the cap and evicts past them.
        for _ in 0..410 {
            log.append(&[7u8; 1000]).unwrap();
        }
        let (len, oldest) = (log.len(), log.oldest_retained());
        assert!(oldest > 11 && len * 1008 >= MIN_COMPACT as usize);
        // Then the hub's ack for that earlier batch arrives.
        log.ack(10).unwrap();
        assert_eq!(
            (log.acked(), log.len(), log.oldest_retained()),
            (10, len, oldest)
        );
        assert_eq!(log.replay_after(oldest - 1).unwrap().len(), len);
        drop(log);
        let log = DiskEventLog::open(&d, cap).unwrap();
        assert_eq!(
            (log.acked(), log.len(), log.oldest_retained()),
            (10, len, oldest)
        );
    }

    #[test]
    fn each_unacknowledged_event_the_size_cap_drops_is_counted_once() {
        let d = dir();
        let mut log = DiskEventLog::open(&d, HEADER_LEN + 108 * 10).unwrap();
        let mut reported = 0;
        for _ in 0..40 {
            reported += log.append(&[1u8; 100]).unwrap().evicted_unacked;
        }
        // Nothing was acknowledged, so every event before the oldest retained one was dropped unacknowledged, once.
        assert!(log.oldest_retained() > 11);
        assert_eq!(reported, log.oldest_retained() - 1);
    }

    #[test]
    fn acknowledged_events_are_reclaimed_without_changing_numbering() {
        let d = dir();
        let mut log = DiskEventLog::open(&d, 64 << 20).unwrap();
        let big = vec![7u8; 1024];
        for _ in 0..200 {
            log.append(&big).unwrap();
        }
        let before = fs::metadata(d.join("events.log")).unwrap().len();
        log.ack(150).unwrap();
        let after = fs::metadata(d.join("events.log")).unwrap().len();
        assert!(after < before / 2, "{after} vs {before}");
        assert_eq!(log.next_seq(), 201);
        assert_eq!(log.replay_after(150).unwrap().len(), 50);
        let next = log.append(b"x").unwrap().seq;
        assert_eq!(next, 201);
        drop(log);
        let log = DiskEventLog::open(&d, 64 << 20).unwrap();
        assert_eq!(log.acked(), 150);
        assert_eq!(log.replay_after(150).unwrap().len(), 51);
    }

    #[test]
    fn rejects_foreign_files_and_oversized_events() {
        let d = dir();
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("events.log"), b"this is not an event log at all").unwrap();
        assert!(DiskEventLog::open(&d, 1 << 20).is_err());
        // Shutdown safety: the node's own open sets such a file aside, with its ack, and starts a fresh log.
        fs::write(d.join("ack"), 9u64.to_le_bytes()).unwrap();
        let (mut log, aside) = DiskEventLog::open_or_set_aside(&d, 1 << 20, 77).unwrap();
        assert_eq!(aside, Some(d.join("events.log.unreadable-77")));
        assert_eq!(
            fs::read(d.join("events.log.unreadable-77")).unwrap(),
            b"this is not an event log at all"
        );
        assert!(d.join("ack.unreadable-77").exists() && !d.join("ack").exists());
        assert_eq!((log.next_seq(), log.acked()), (1, 0));
        log.append(b"a").unwrap();
        drop(log);
        let (log, aside) = DiskEventLog::open_or_set_aside(&d, 1 << 20, 78).unwrap();
        assert_eq!((aside, log.next_seq()), (None, 2));
        // A header cut short (a file of a few bytes) is set aside too.
        fs::write(d.join("events.log"), b"AGORA").unwrap();
        let (_, aside) = DiskEventLog::open_or_set_aside(&d, 1 << 20, 79).unwrap();
        assert_eq!(aside, Some(d.join("events.log.unreadable-79")));
        // A log that cannot be read just now (here: a folder where the file should be) is an error, never set aside.
        let e = dir();
        fs::create_dir_all(e.join("events.log")).unwrap();
        assert!(DiskEventLog::open_or_set_aside(&e, 1 << 20, 80).is_err());
        assert!(e.join("events.log").is_dir() && !e.join("events.log.unreadable-80").exists());
        // A read that fails other than by ending early keeps its kind; one that ends early is a file that is not a log.
        struct Failing(io::ErrorKind);
        impl Read for Failing {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::from(self.0))
            }
        }
        for kind in [io::ErrorKind::PermissionDenied, io::ErrorKind::Other] {
            assert_eq!(read_header(&mut Failing(kind)).unwrap_err().kind(), kind);
        }
        assert_eq!(
            read_header(&mut &b"AGORAEV1\x01"[..]).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(
            read_header(&mut &b"AGORAEV1\x07\0\0\0\0\0\0\0"[..]).unwrap(),
            7
        );
        let d = dir();
        let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
        let huge = vec![0u8; MAX_PAYLOAD as usize + 1];
        assert!(log.append(&huge).is_err());
        assert_eq!(log.next_seq(), 1);
    }

    #[test]
    fn advancing_past_a_consumer_that_is_ahead_drops_the_old_events_and_numbers_on_from_there() {
        let dir = Tmp(std::env::temp_dir().join(format!("agora-evbuf-adv-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&*dir);
        let mut log = DiskEventLog::open(&dir, 1 << 20).unwrap();
        log.append(b"a").unwrap();
        log.append(b"b").unwrap();
        assert_eq!(log.next_seq(), 3);
        log.advance_to(2).unwrap(); // not ahead: nothing changes
        assert_eq!((log.next_seq(), log.len()), (3, 2));
        log.advance_to(10).unwrap();
        assert_eq!(
            (
                log.next_seq(),
                log.oldest_retained(),
                log.acked(),
                log.len()
            ),
            (10, 10, 9, 0)
        );
        assert_eq!(log.append(b"c").unwrap().seq, 10);
        // It survives a restart.
        drop(log);
        let log = DiskEventLog::open(&dir, 1 << 20).unwrap();
        assert_eq!((log.next_seq(), log.acked(), log.len()), (11, 9, 1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replay_after_u64_max_does_not_overflow() {
        let d = dir();
        let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
        log.append(b"a").unwrap();
        assert_eq!(log.replay_after(0).unwrap(), vec![b"a".to_vec()]);
        assert!(log.replay_after(u64::MAX).unwrap().is_empty());
    }
    /// t-10727: a refused buffer is set aside with its ack under `events.refused.<secs>`, byte for byte, and listed for the doctor; the
    /// folder then opens a fresh log numbered from 1. A second one the same second gets its own name.
    #[test]
    fn a_refused_buffer_is_set_aside_whole_and_a_fresh_one_starts() {
        let d = std::env::temp_dir().join(format!("agora-buf-refused-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        {
            let mut log = DiskEventLog::open(&d, 1 << 20).unwrap();
            for i in 0..5u8 {
                log.append(&[i; 8]).unwrap();
            }
            log.ack(3).unwrap();
        }
        let before = fs::read(d.join("events.log")).unwrap();
        let aside = set_aside_refused(&d, 77).unwrap();
        assert_eq!(aside, d.join("events.refused.77.log"));
        assert_eq!(fs::read(&aside).unwrap(), before, "byte for byte");
        assert!(d.join("events.refused.77.ack").is_file(), "with its ack");
        let fresh = DiskEventLog::open(&d, 1 << 20).unwrap();
        assert_eq!((fresh.oldest_retained(), fresh.next_seq()), (1, 1));
        drop(fresh);
        let again = set_aside_refused(&d, 77).unwrap();
        assert_eq!(again, d.join("events.refused.77-2.log"));
        let mut both = refused_set_asides(&d);
        both.sort();
        let mut want = vec![aside, again];
        want.sort();
        assert_eq!(both, want);
        let _ = fs::remove_dir_all(&d);
    }
}
