//! The replay checkpoint (ADR-0135 decision 2, t-6820): the durable projection at a committed position, kept beside the hub's database
//! so a start can read it and replay only the events after it. This file writes and reads the bytes; the schedule and the restore at
//! start are other steps.
//!
//! Two files next to the database (`<db>.replay.0` and `<db>.replay.1`) hold the latest two. They are not in the database, so they are
//! never fed to a standby, exported, or counted in its schema (the database keeps its version and an older hub still opens it); a
//! checkpoint is only a cache of the log, and a copy of the database without them just replays. A new checkpoint is written to a
//! temporary file and renamed over the slot that holds the older one (or an empty or unreadable one), so the latest stays until the
//! new one is whole. A checkpoint is used only if it is whole and from this very build:
//!
//! - the magic and format, and the build's version string (a checkpoint written by an older or newer build is ignored, so no layout
//!   change can be read by the wrong code; the first start after an update replays the whole log, as it does today);
//! - a sha-256 over its body;
//! - the log still holds, at eight positions up to the checkpoint's, the very events (their payload hashes) the checkpoint was taken
//!   over, and no later position is claimed than the log has. A log that was swapped, restored or cut back under it is refused.
//!
//! Anything else is not an error: [`read`] says `None` and the caller replays (the older slot first).

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::task_history::History;
use crate::projection::snap::{Reader, Snap};
use crate::projection::View;
use crate::store::{EventStore, SqliteStore, StoreError};

const MAGIC: &[u8] = b"agora-checkpoint\0";
const FORMAT: u32 = 17;
/// How many events of the log a checkpoint is tied to: the ones at an eighth, two eighths ... of its position (the last is at it). A log
/// that was replaced (an import, a restore) and happens to hold the same event at the position is still refused by the others.
const ANCHORS: u64 = 8;
const SLOTS: [&str; 2] = ["replay.0", "replay.1"];
/// The build that wrote it: a checkpoint of another build is not read.
const BUILD: &str = env!("CARGO_PKG_VERSION");

/// How a slot is written: the caller's private, atomic write.
pub(crate) type Put<'a> = &'a dyn Fn(&Path, &[u8]) -> std::io::Result<()>;

/// A checkpoint as [`read`] gives it back.
pub(super) struct Restored {
    pub(super) view: View,
    pub(super) history: History,
    /// The position of the last event folded in.
    pub(super) pos: u64,
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// The payload hash of the event at `pos`, or `None` if the log has no event there.
fn event_hash(store: &impl EventStore, pos: u64) -> Result<Option<[u8; 32]>, StoreError> {
    let Some(before) = pos.checked_sub(1) else {
        return Ok(None);
    };
    Ok(store
        .events_after(before, 1)?
        .into_iter()
        .next()
        .filter(|e| e.pos == pos)
        .map(|e| digest(&e.payload)))
}

/// The hashes of the events a checkpoint at `pos` is tied to ([`ANCHORS`] of them, one after another), or `None` if the log lacks one.
fn anchors(store: &impl EventStore, pos: u64) -> Result<Option<Vec<u8>>, StoreError> {
    let mut out = Vec::with_capacity(32 * ANCHORS as usize);
    for k in 1..=ANCHORS {
        let at = (pos / ANCHORS * k).max(1).min(pos);
        let at = if k == ANCHORS { pos } else { at };
        match event_hash(store, at)? {
            Some(hash) => out.extend_from_slice(&hash),
            None => return Ok(None),
        }
    }
    Ok(Some(out))
}

fn encode(view: &View, history: &History, pos: u64, anchors: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    view.put(&mut body);
    history.put(&mut body);
    let mut out = Vec::with_capacity(body.len() + 160);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&FORMAT.to_le_bytes());
    out.extend_from_slice(&(BUILD.len() as u32).to_le_bytes());
    out.extend_from_slice(BUILD.as_bytes());
    out.extend_from_slice(&pos.to_le_bytes());
    out.extend_from_slice(anchors);
    out.extend_from_slice(&(body.len() as u64).to_le_bytes());
    out.extend_from_slice(&digest(&body));
    out.extend_from_slice(&body);
    out
}

/// A checkpoint's bytes cut into what they say, checked against themselves only (not against the log).
fn decode(bytes: &[u8]) -> Option<(Restored, Vec<u8>)> {
    let rest = bytes.strip_prefix(MAGIC)?;
    let (format, rest) = rest.split_first_chunk::<4>()?;
    if u32::from_le_bytes(*format) != FORMAT {
        return None;
    }
    let (build_len, rest) = rest.split_first_chunk::<4>()?;
    let build_len = usize::try_from(u32::from_le_bytes(*build_len)).ok()?;
    let (build, rest) = rest.split_at_checked(build_len)?;
    if build != BUILD.as_bytes() {
        return None;
    }
    let (pos, rest) = rest.split_first_chunk::<8>()?;
    let (anchors, rest) = rest.split_at_checked(32 * ANCHORS as usize)?;
    let (body_len, rest) = rest.split_first_chunk::<8>()?;
    let (body_sum, body) = rest.split_first_chunk::<32>()?;
    if u64::from_le_bytes(*body_len) != body.len() as u64 || digest(body) != *body_sum {
        return None;
    }
    let mut r = Reader { bytes: body };
    let view = View::get(&mut r)?;
    let history = History::get(&mut r)?;
    r.bytes.is_empty().then_some(())?;
    Some((
        Restored {
            view,
            history,
            pos: u64::from_le_bytes(*pos),
        },
        anchors.to_vec(),
    ))
}

/// The file of `slot` beside the database at `db`.
fn slot_path(db: &Path, slot: &str) -> PathBuf {
    let mut name = db.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(slot);
    db.with_file_name(name)
}

/// The checkpoint a slot holds, if whole and still true of the log.
fn read_slot(
    store: &impl EventStore,
    db: &Path,
    slot: &str,
) -> Result<Option<Restored>, StoreError> {
    let bytes = match std::fs::read(slot_path(db, slot)) {
        Ok(bytes) => bytes,
        // Missing, unreadable, a directory: nothing to restore from here.
        Err(_) => return Ok(None),
    };
    let Some((restored, held)) = decode(&bytes) else {
        return Ok(None);
    };
    Ok((anchors(store, restored.pos)?.as_deref() == Some(held.as_slice())).then_some(restored))
}

/// Keeps `view` and `history`, as of `pos`, beside the database at `db`, in the slot that holds the older checkpoint. `pos` must be the
/// last position folded into both. Nothing is kept if the log has no event at `pos`. `put` is the caller's private, atomic write
/// (`agora_platform::write_private`: `0600` on Unix, a protected ACL on Windows, a temporary file renamed over the slot, no handle
/// held after it; this crate has no platform code), so a failed write leaves the slots as they were.
pub(super) fn write(
    store: &impl EventStore,
    db: &Path,
    view: &View,
    history: &History,
    pos: u64,
    put: Put,
) -> Result<bool, StoreError> {
    let Some(anchors) = anchors(store, pos)? else {
        return Ok(false);
    };
    // The slot to overwrite: an empty or unreadable one, else the one with the smaller position (the older checkpoint).
    let held = [
        read_slot(store, db, SLOTS[0])?.map(|r| r.pos),
        read_slot(store, db, SLOTS[1])?.map(|r| r.pos),
    ];
    let target = match held {
        [None, _] => SLOTS[0],
        [_, None] => SLOTS[1],
        [Some(a), Some(b)] if a <= b => SLOTS[0],
        _ => SLOTS[1],
    };
    put(
        &slot_path(db, target),
        &encode(view, history, pos, &anchors),
    )
    .map_err(|e| StoreError(format!("replay checkpoint: {e}")))?;
    Ok(true)
}

/// The newest checkpoint that is whole and true of the log, or `None` (replay everything).
pub(super) fn read(store: &impl EventStore, db: &Path) -> Result<Option<Restored>, StoreError> {
    let mut best: Option<Restored> = None;
    for slot in SLOTS {
        if let Some(r) = read_slot(store, db, slot)? {
            if best.as_ref().is_none_or(|b| r.pos > b.pos) {
                best = Some(r);
            }
        }
    }
    Ok(best)
}

/// Makes a checkpoint of the log as it is now and keeps it beside the database at `db`: the newest usable checkpoint carried over the
/// events after it (the very path a start takes, so what is kept is what a replay gives, by construction, and no live state of the hub
/// can get into it), written through `put`. Returns the position it holds. Reads the log in batches like a start does, on the store's
/// one connection, so the hub's writes wait at most one batch.
pub(crate) fn make(store: &SqliteStore, db: &Path, put: Put) -> Result<Option<u64>, StoreError> {
    let opened = open_with(store, false)?;
    Ok(write(store, db, &opened.view, &opened.history, opened.pos, put)?.then_some(opened.pos))
}

/// The position the newest checkpoint beside `db` says it holds, read from the head of its files alone (no check against the log, no
/// body read): for deciding when a new one is due, never for restoring from.
pub(crate) fn held_position(db: &Path) -> Option<u64> {
    use std::io::Read as _;
    SLOTS
        .iter()
        .filter_map(|slot| {
            let mut head = vec![0u8; MAGIC.len() + 4 + 4 + BUILD.len() + 8];
            std::fs::File::open(slot_path(db, slot))
                .ok()?
                .read_exact(&mut head)
                .ok()?;
            let rest = head.strip_prefix(MAGIC)?;
            let (format, rest) = rest.split_first_chunk::<4>()?;
            let (len, rest) = rest.split_first_chunk::<4>()?;
            let (build, rest) = rest.split_at_checked(BUILD.len())?;
            // Only a head of this format and build counts: another's says nothing of what this build would restore.
            (u32::from_le_bytes(*format) == FORMAT
                && usize::try_from(u32::from_le_bytes(*len)) == Ok(BUILD.len())
                && build == BUILD.as_bytes())
            .then_some(())?;
            Some(u64::from_le_bytes(*rest.first_chunk::<8>()?))
        })
        .max()
}

/// What a start has: the view, the task history and the position they reflect, and where they came from.
pub(super) struct Opened {
    pub(super) view: View,
    pub(super) history: History,
    pub(super) pos: u64,
}

/// The view a hub starts with: the newest usable checkpoint beside `store`'s database carried over the events after it, or the whole
/// log when there is none (a store in memory, no file, a file that is not whole, from another build or of another log). A checkpoint
/// that cannot be read is a line in the log and a full replay, never a refusal to start. One line says which it was.
pub(super) fn open(store: &SqliteStore) -> Result<Opened, StoreError> {
    open_with(store, true)
}

/// [`open`], saying (or not) which path ran: the scheduled checkpoint opens as well, every hour, and does not need the line.
fn open_with(store: &SqliteStore, say: bool) -> Result<Opened, StoreError> {
    let restored = match store.path() {
        Some(db) => match read(store, &db) {
            Ok(restored) => restored,
            Err(e) => {
                crate::log_line!("hub: replay checkpoint not read ({e}); replaying the whole log");
                None
            }
        },
        None => None,
    };
    let mut history = History::default();
    let from = restored.as_ref().map(|r| r.pos);
    let start = restored.map(|r| {
        history = r.history;
        (r.view, r.pos)
    });
    let (view, pos, read) = View::rebuild_from(store, start, |event| history.apply(event))?;
    match (say, from) {
        (false, _) => {}
        (true, Some(at)) => crate::log_line!(
            "hub: started from the replay checkpoint at position {at} and {read} events after it (to {pos})"
        ),
        (true, None) => crate::log_line!("hub: replayed the whole log, {read} events (to {pos})"),
    }
    Ok(Opened { view, history, pos })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::projection::tests::{ev, started, state};
    use crate::store::SqliteStore;
    use agora_protocol::v1::{AgentState, Event};
    use prost::Message as _;

    /// A folder of its own for a test's slots, removed at the end.
    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("agora-replay-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn db(&self) -> PathBuf {
            self.0.join("hub.db")
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn log(n: u64) -> (SqliteStore, View) {
        let store = SqliteStore::open_in_memory().unwrap();
        let mut view = View::default();
        let first = ev("n1", 1, started("a"));
        store.append("n1", 1, 0, &first.encode_to_vec()).unwrap();
        view.apply_at(1, &first);
        for seq in 2..=n {
            let e = ev("n1", seq, state("a", AgentState::Working, true));
            store.append("n1", seq, 0, &e.encode_to_vec()).unwrap();
            view.apply_at(seq, &e);
        }
        (store, view)
    }

    /// What a test writes with: a temporary file renamed over the slot, as `agora_platform::write_private` does (without its mode).
    fn plain(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        let mut name = path.file_name().unwrap().to_os_string();
        name.push(".tmp");
        let temp = path.with_file_name(name);
        std::fs::write(&temp, bytes)?;
        std::fs::rename(&temp, path)
    }

    fn slot_pos(store: &SqliteStore, db: &Path, slot: &str) -> Option<u64> {
        read_slot(store, db, slot).unwrap().map(|r| r.pos)
    }

    #[test]
    fn a_checkpoint_reads_back_what_was_written() {
        let dir = Dir::new("roundtrip");
        let (store, view) = log(5);
        assert!(read(&store, &dir.db()).unwrap().is_none(), "none yet");
        assert!(write(&store, &dir.db(), &view, &History::default(), 5, &plain).unwrap());
        let back = read(&store, &dir.db()).unwrap().expect("one");
        assert_eq!(back.pos, 5);
        assert!(back.view == view);
        assert!(back.history == History::default());
    }

    #[test]
    fn the_latest_two_are_kept_and_the_newest_wins() {
        let dir = Dir::new("two");
        let (store, view) = log(9);
        for pos in [3, 6, 9] {
            assert!(write(&store, &dir.db(), &view, &History::default(), pos, &plain).unwrap());
        }
        // 3 was overwritten by 9; 6 and 9 remain, and no temporary file is left.
        let mut held: Vec<u64> = SLOTS
            .iter()
            .map(|s| slot_pos(&store, &dir.db(), s).unwrap())
            .collect();
        held.sort_unstable();
        assert_eq!(held, [6, 9]);
        assert_eq!(read(&store, &dir.db()).unwrap().unwrap().pos, 9);
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 2);
    }

    #[test]
    fn a_damaged_newest_falls_back_to_the_older_and_both_damaged_to_nothing() {
        let dir = Dir::new("damaged");
        let db = dir.db();
        let (store, view) = log(9);
        write(&store, &db, &view, &History::default(), 4, &plain).unwrap();
        write(&store, &db, &view, &History::default(), 8, &plain).unwrap();
        let newest = SLOTS
            .iter()
            .find(|s| slot_pos(&store, &db, s) == Some(8))
            .unwrap();
        let mut bytes = std::fs::read(slot_path(&db, newest)).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff; // a flipped bit in the body: the sum no longer matches
        std::fs::write(slot_path(&db, newest), &bytes).unwrap();
        assert_eq!(read(&store, &db).unwrap().unwrap().pos, 4);
        let other = SLOTS.iter().find(|s| *s != newest).unwrap();
        std::fs::write(slot_path(&db, other), b"not a checkpoint").unwrap();
        assert!(read(&store, &db).unwrap().is_none());
        // A damaged slot is the one that is written next, so the good state heals.
        assert!(write(&store, &db, &view, &History::default(), 9, &plain).unwrap());
        assert_eq!(read(&store, &db).unwrap().unwrap().pos, 9);
    }

    #[test]
    fn a_checkpoint_of_another_build_or_format_or_cut_is_not_read() {
        let dir = Dir::new("other");
        let (store, view) = log(6);
        write(&store, &dir.db(), &view, &History::default(), 6, &plain).unwrap();
        let good = std::fs::read(slot_path(&dir.db(), SLOTS[0])).unwrap();
        assert!(decode(&good).is_some());
        // Another build: a byte of the version string differs.
        let mut other_build = good.clone();
        other_build[MAGIC.len() + 8] ^= 1;
        assert!(decode(&other_build).is_none());
        // Another format.
        let mut other_format = good.clone();
        other_format[MAGIC.len()] ^= 1;
        assert!(decode(&other_format).is_none());
        // Every cut of it, and bytes added.
        for cut in 0..good.len() {
            assert!(decode(&good[..cut]).is_none(), "{cut}");
        }
        let mut more = good.clone();
        more.push(0);
        assert!(decode(&more).is_none());
    }

    #[test]
    fn a_checkpoint_of_another_log_is_refused() {
        let dir = Dir::new("swapped");
        let (store, view) = log(6);
        write(&store, &dir.db(), &view, &History::default(), 6, &plain).unwrap();
        // The same position in a log with another event there (a swapped file) and a log cut shorter than the position.
        let swapped = SqliteStore::open_in_memory().unwrap();
        for seq in 1..=6 {
            let e = ev("n1", seq, state("b", AgentState::Idle, true));
            swapped.append("n1", seq, 0, &e.encode_to_vec()).unwrap();
        }
        // A log that differs only before the last event (a restore that rewrote the start): the last events are the same bytes.
        let early = SqliteStore::open_in_memory().unwrap();
        let first = ev("n1", 1, started("other"));
        early.append("n1", 1, 0, &first.encode_to_vec()).unwrap();
        for seq in 2..=6 {
            let e = ev("n1", seq, state("a", AgentState::Working, true));
            early.append("n1", seq, 0, &e.encode_to_vec()).unwrap();
        }
        let (short, _) = log(4);
        for other in [&swapped, &early, &short] {
            assert!(read(other, &dir.db()).unwrap().is_none());
        }
        assert!(
            !write(&short, &dir.db(), &view, &History::default(), 6, &plain).unwrap(),
            "no event there, nothing kept"
        );
    }

    #[test]
    fn a_failed_write_keeps_what_was_there() {
        let dir = Dir::new("failed");
        let (store, view) = log(6);
        write(&store, &dir.db(), &view, &History::default(), 3, &plain).unwrap();
        // The folder is gone: the write fails, says so, and leaves nothing behind.
        let gone = dir.0.join("missing").join("hub.db");
        assert!(write(&store, &gone, &view, &History::default(), 6, &plain).is_err());
        // A writer that fails (a rename that cannot replace a slot another handle holds): the error is returned, the slot is as it was.
        let refuses = |_: &Path, _: &[u8]| Err(std::io::Error::other("held open"));
        assert!(write(&store, &dir.db(), &view, &History::default(), 6, &refuses).is_err());
        assert_eq!(read(&store, &dir.db()).unwrap().unwrap().pos, 3);
    }

    #[test]
    fn a_task_history_survives_the_checkpoint() {
        use agora_protocol::v1::event::Body;
        use agora_protocol::v1::{TaskHistoryEntry, TaskHistoryRecorded};
        let dir = Dir::new("history");
        let (store, view) = log(3);
        let mut history = History::default();
        let record = Event {
            producer_id: crate::ca::RESERVED_HUB_ID.into(),
            body: Some(Body::TaskHistoryRecorded(TaskHistoryRecorded {
                project_id: "p".into(),
                task_id: "t-1".into(),
                entry: Some(TaskHistoryEntry::default()),
            })),
            ..Default::default()
        };
        history.apply(&record);
        assert!(history != History::default());
        write(&store, &dir.db(), &view, &history, 3, &plain).unwrap();
        assert!(read(&store, &dir.db()).unwrap().unwrap().history == history);
    }

    /// A log with a task-history record by the hub, a forged event and agent events, as events to append one by one.
    fn mixed_log() -> Vec<(String, u64, Event)> {
        use agora_protocol::v1::event::Body;
        use agora_protocol::v1::{LegacyTaskRetired, TaskHistoryEntry, TaskHistoryRecorded};
        let hub = crate::ca::RESERVED_HUB_ID;
        let record = |seq: u64, task: &str| Event {
            producer_id: hub.into(),
            seq,
            body: Some(Body::TaskHistoryRecorded(TaskHistoryRecorded {
                project_id: "p".into(),
                task_id: task.into(),
                entry: Some(TaskHistoryEntry::default()),
            })),
            ..Default::default()
        };
        let forged = Event {
            producer_id: "n1".into(),
            seq: 3,
            body: Some(Body::LegacyTaskRetired(LegacyTaskRetired {
                project_id: "p".into(),
                source_node_id: "n1".into(),
                source_task_id: "t-1".into(),
                shared_task_id: "t-2".into(),
            })),
            ..Default::default()
        };
        vec![
            ("n1".into(), 1, ev("n1", 1, started("a"))),
            (hub.into(), 1, record(1, "t-1")),
            (
                "n1".into(),
                2,
                ev("n1", 2, state("a", AgentState::Working, true)),
            ),
            (hub.into(), 2, record(2, "t-1")),
            ("n1".into(), 3, forged),
            (
                "n1".into(),
                4,
                ev("n1", 4, state("a", AgentState::Idle, true)),
            ),
            (hub.into(), 3, record(3, "t-2")),
            (
                "n1".into(),
                5,
                ev("n1", 5, state("a", AgentState::Working, true)),
            ),
        ]
    }

    #[test]
    fn replay_a_board_with_two_linked_reports() {
        use agora_protocol::v1::{event::Body, TaskChanged};
        let hub = crate::ca::RESERVED_HUB_ID;
        let mut events = mixed_log();
        for (seq, id) in [(4, "t-1"), (5, "t-2")] {
            events.push((
                hub.into(),
                seq,
                ev(
                    hub,
                    seq,
                    Body::TaskChanged(TaskChanged {
                        project_id: "p".into(),
                        task_id: id.into(),
                        title: "Work".into(),
                        reviews: (id == "t-2").then(|| "t-1".into()),
                        ..Default::default()
                    }),
                ),
            ));
        }
        let memory = SqliteStore::open_in_memory().unwrap();
        append_all(&memory, &events);
        let whole = open(&memory).unwrap();
        let dir = Dir::new("review-pair");
        let db = dir.db();
        let store = SqliteStore::open(&db).unwrap();
        append_all(&store, &events);
        let loaded = open(&store).unwrap();
        assert_eq!(loaded.pos, whole.pos);
        assert!(loaded.view == whole.view && loaded.history == whole.history);
        assert_eq!(loaded.view.tasks["p/t-2"].title, "Work");
        assert!(write(
            &store,
            &db,
            &loaded.view,
            &loaded.history,
            loaded.pos,
            &plain
        )
        .unwrap());
        let again = open(&store).unwrap();
        assert!(again.view == whole.view && again.history == whole.history);
        assert_eq!(again.view.tasks["p/t-2"].reviews.as_deref(), Some("t-1"));
    }

    fn append_all(store: &SqliteStore, events: &[(String, u64, Event)]) {
        for (producer, seq, e) in events {
            let got = store.append(producer, *seq, 0, &e.encode_to_vec()).unwrap();
            assert!(
                matches!(got, crate::store::Append::Applied { .. }),
                "{producer} {seq}: {got:?}"
            );
        }
    }

    /// The whole of ADR-0135's promise at start: a checkpoint taken after any number of events, with the rest appended, starts the hub
    /// with the same view, task history and position as replaying everything (the log has a forged event in it).
    #[test]
    fn a_start_from_a_checkpoint_equals_a_start_from_the_whole_log() {
        let events = mixed_log();
        let whole_dir = Dir::new("open-whole");
        let whole_store = SqliteStore::open(&whole_dir.db()).unwrap();
        append_all(&whole_store, &events);
        let whole = open(&whole_store).unwrap();
        assert_eq!(whole.pos, events.len() as u64);
        assert!(
            whole.view.distrusted_until > 0,
            "the forged event distrusts the view"
        );
        for cut in 1..=events.len() {
            let dir = Dir::new(&format!("open-cut-{cut}"));
            let store = SqliteStore::open(&dir.db()).unwrap();
            append_all(&store, &events[..cut]);
            let head = open(&store).unwrap();
            assert!(write(
                &store,
                &dir.db(),
                &head.view,
                &head.history,
                head.pos,
                &plain
            )
            .unwrap());
            append_all(&store, &events[cut..]);
            let carried = open(&store).unwrap();
            assert_eq!(carried.pos, whole.pos, "cut {cut}");
            assert!(carried.view == whole.view, "view differs at cut {cut}");
            assert!(
                carried.history == whole.history,
                "history differs at cut {cut}"
            );
        }
    }

    #[test]
    fn a_start_with_a_bad_checkpoint_replays_the_whole_log_or_uses_the_older_one() {
        let events = mixed_log();
        let dir = Dir::new("open-bad");
        let db = dir.db();
        let store = SqliteStore::open(&db).unwrap();
        append_all(&store, &events[..3]);
        let a = open(&store).unwrap();
        write(&store, &db, &a.view, &a.history, a.pos, &plain).unwrap();
        append_all(&store, &events[3..6]);
        let b = open(&store).unwrap();
        write(&store, &db, &b.view, &b.history, b.pos, &plain).unwrap();
        append_all(&store, &events[6..]);
        std::fs::remove_file(slot_path(&db, SLOTS[0])).unwrap();
        std::fs::remove_file(slot_path(&db, SLOTS[1])).unwrap();
        let whole = open(&store).unwrap();
        // Both slots back, the newest damaged: the start uses the older and still ends equal.
        write(&store, &db, &a.view, &a.history, a.pos, &plain).unwrap();
        write(&store, &db, &b.view, &b.history, b.pos, &plain).unwrap();
        let newest = SLOTS
            .iter()
            .find(|s| slot_pos(&store, &db, s) == Some(b.pos))
            .unwrap();
        std::fs::write(slot_path(&db, newest), b"damaged").unwrap();
        assert_eq!(read(&store, &db).unwrap().unwrap().pos, a.pos);
        let started = open(&store).unwrap();
        assert!(started.view == whole.view && started.history == whole.history);
        assert_eq!(started.pos, whole.pos);
        // Both damaged: the whole log.
        for slot in SLOTS {
            std::fs::write(slot_path(&db, slot), b"damaged").unwrap();
        }
        let replayed = open(&store).unwrap();
        assert!(replayed.view == whole.view && replayed.history == whole.history);
        // A store in memory has no file and no checkpoint.
        let memory = SqliteStore::open_in_memory().unwrap();
        append_all(&memory, &events);
        assert!(open(&memory).unwrap().view == whole.view);
    }

    #[test]
    fn a_format_seven_checkpoint_falls_back_to_replay() {
        let events = mixed_log();
        let dir = Dir::new("open-seven");
        let db = dir.db();
        let store = SqliteStore::open(&db).unwrap();
        append_all(&store, &events);
        let whole = open(&store).unwrap();
        write(&store, &db, &whole.view, &whole.history, whole.pos, &plain).unwrap();
        let path = SLOTS
            .iter()
            .map(|slot| slot_path(&db, slot))
            .find(|p| p.exists())
            .unwrap();
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[MAGIC.len()..MAGIC.len() + 4].copy_from_slice(&7u32.to_le_bytes());
        std::fs::write(path, bytes).unwrap();
        assert!(read(&store, &db).unwrap().is_none());
        let replayed = open(&store).unwrap();
        assert!(replayed.view == whole.view && replayed.history == whole.history);
    }

    /// On a copy of a real log (`AGORA_MEASURE_DB`, never the live file): a start from a checkpoint taken `back` events before the end
    /// equals a start from the whole log, and how long each takes. Run alone, in a quiet window.
    #[test]
    #[ignore]
    fn zz_real_log_start_from_a_checkpoint_equals_the_whole_log() {
        let src = std::path::PathBuf::from(std::env::var("AGORA_MEASURE_DB").unwrap());
        let dir = Dir::new("real");
        let full = dir.db();
        let head = dir.0.join("head").join("hub.db");
        std::fs::create_dir_all(head.parent().unwrap()).unwrap();
        for target in [&full, &head] {
            for ext in ["", "-wal", "-shm"] {
                let from = PathBuf::from(format!("{}{ext}", src.display()));
                if from.exists() {
                    std::fs::copy(&from, PathBuf::from(format!("{}{ext}", target.display())))
                        .unwrap();
                }
            }
        }
        let full_store = SqliteStore::open(&full).unwrap();
        let t = std::time::Instant::now();
        let whole = open(&full_store).unwrap();
        println!(
            "MEASURE whole log: {} ms, {} events",
            t.elapsed().as_millis(),
            whole.pos
        );
        let head_store = SqliteStore::open(&head).unwrap();
        for back in [1_000u64, 50_000, whole.pos / 2] {
            let at = whole.pos - back;
            head_store
                .lock()
                .unwrap()
                .execute(
                    "DELETE FROM events WHERE pos > ?1",
                    [i64::try_from(at).unwrap()],
                )
                .unwrap();
            let cut = open(&head_store).unwrap();
            assert_eq!(cut.pos, at);
            // The checkpoint of the head, kept beside the full log (the events up to `at` are the same); the earlier cut's is removed,
            // or the newest would win.
            for slot in SLOTS {
                let _ = std::fs::remove_file(slot_path(&full, slot));
            }
            assert!(write(&full_store, &full, &cut.view, &cut.history, cut.pos, &plain).unwrap());
            let t = std::time::Instant::now();
            let carried = open(&full_store).unwrap();
            println!(
                "MEASURE from a checkpoint {back} events back: {} ms",
                t.elapsed().as_millis()
            );
            assert_eq!(carried.pos, whole.pos);
            assert!(carried.view == whole.view, "view differs, {back} back");
            assert!(
                carried.history == whole.history,
                "history differs, {back} back"
            );
        }
        println!("MEASURE equal at every cut");
    }

    /// The layout guard: a checkpoint is read only by the build that wrote it (the build string), but main builds between two releases
    /// share one. This fails when a view struct gains, loses or reorders a field: bump [`FORMAT`] with the new golden value, so an
    /// old checkpoint of the same version string is never read as the new layout.
    #[test]
    fn the_layout_of_a_filled_view_is_the_one_format_names() {
        let (_, mut view) = log(3);
        // Include NodeView in the layout guard, even when the small test log starts with an agent.
        view.apply(&ev(
            "n1",
            4,
            agora_protocol::v1::event::Body::NodeOnline(agora_protocol::v1::NodeOnline {
                node_id: "n1".into(),
                ..Default::default()
            }),
        ));
        // And an interrupted agent, so its own fields are guarded too (ADR-0205).
        view.apply(&ev(
            "n1",
            5,
            agora_protocol::v1::event::Body::AgentInterrupted(
                agora_protocol::v1::AgentInterrupted {
                    agent_id: "left".into(),
                    interrupted_at_ms: 9,
                    not_brought_back: "refused".into(),
                    not_brought_back_code: "agent.folder_changed".into(),
                    ..Default::default()
                },
            ),
        ));
        // And a paused one with its pause (ADR-0210).
        use agora_protocol::v1::{event::Body, AgentExited, AgentsPauseChanged, AgentsPausePhase};
        let running = view.agents.iter().find(|(_, a)| a.interrupted.is_none());
        let paused = running.unwrap().0.trim_start_matches("n1/").to_string();
        let stopped = AgentExited {
            agent_id: paused,
            paused: true,
            pause_id: "p-1".into(),
            ..Default::default()
        };
        view.apply(&ev("n1", 6, Body::AgentExited(stopped)));
        let pause = AgentsPauseChanged {
            pause_id: "p-1".into(),
            phase: AgentsPausePhase::Paused as i32,
            ..Default::default()
        };
        view.apply(&ev("n1", 7, Body::AgentsPauseChanged(pause)));
        assert!(!view.nodes["n1"].pauses.is_empty());
        assert!(view.agents.values().any(|a| a.paused.is_some()));
        // Include a shared board task so the serialized fields of TaskView count towards the sum.
        let hub = crate::ca::RESERVED_HUB_ID;
        let task = agora_protocol::v1::TaskChanged {
            project_id: "p".into(),
            task_id: "t-1".into(),
            title: "Work".into(),
            claimed_by_agent_id: "n1/a".into(),
            ..Default::default()
        };
        view.apply_at(8, &ev(hub, 1, Body::TaskChanged(task)));
        assert_eq!(view.tasks["p/t-1"].board_revision, Some(1));
        let mut body = Vec::new();
        view.put(&mut body);
        History::default().put(&mut body);
        let sum: String = digest(&body).iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            (FORMAT, sum.as_str()),
            (
                17,
                "03b7a890e5374fe8bbae0d139eadace8276bae2c4df7a5fc4baa704cca0a1e60"
            ),
            "the view's layout changed: bump FORMAT and set the new sum"
        );
    }
}
