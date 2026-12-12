use super::*;
use crate::store::EventStore;

const PAGE: u64 = 4096;

fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("agora-ckpt-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn wal_len(db: &Path) -> u64 {
    std::fs::metadata(db.with_extension("db-wal")).map_or(0, |m| m.len())
}

fn db_len(db: &Path) -> u64 {
    std::fs::metadata(db).unwrap().len()
}

/// `n` events of one producer, each its own commit as a node's are today: about 4 pages each.
fn write(store: &SqliteStore, n: u64) {
    for seq in 1..=n {
        let payload = vec![7u8; 100];
        assert!(matches!(
            store.append("n", seq, seq, &payload).unwrap(),
            crate::store::Append::Applied { .. }
        ));
    }
}

fn events_in(db: &Path) -> i64 {
    let conn = Connection::open(db).unwrap();
    conn.query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn below_its_bound_a_commit_never_checkpoints_and_a_stop_empties_the_log() {
    let dir = temp("commit");
    let db = dir.join("hub.db");
    let store = SqliteStore::open(&db).unwrap();
    // A thread that would not run during the test: only the commits could checkpoint, and not below LOG_FRAMES.
    let checkpoint = store
        .checkpoint_every(&db, Duration::from_secs(3600), LOG_FRAMES)
        .unwrap();
    write(&store, 600);
    // ~2,400 frames: past SQLite's 1,000-page automatic checkpoint, which would have reset the log and kept it near 1,000 pages.
    let wal = wal_len(&db);
    assert!(
        wal > 2_000 * PAGE,
        "the log was checkpointed by a commit: {wal} bytes"
    );
    assert_eq!(store.acked("n").unwrap(), 600);
    drop(checkpoint);
    assert_eq!(wal_len(&db), 0, "the last checkpoint truncates the log");
    assert_eq!(events_in(&db), 600, "the file alone holds every event");
    drop(store);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_hubs_thread_checkpoints_on_its_own_and_a_healthy_log_has_nothing_left_to_copy() {
    let dir = temp("thread");
    let db = dir.join("hub.db");
    let store = SqliteStore::open(&db).unwrap();
    let checkpoint = store
        .checkpoint_every(&db, Duration::from_millis(20), LOG_FRAMES)
        .unwrap();
    let before = db_len(&db);
    write(&store, 300);
    // Nothing here checkpoints but the thread: the database file grows once it has copied the log into it.
    let deadline = Instant::now() + Duration::from_secs(10);
    while db_len(&db) <= before && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(db_len(&db) > before, "the thread never checkpointed");
    // A pass after the last write copies it all.
    let uncopied = || store.wal_stats().uncopied.load(Ordering::Relaxed);
    let deadline = Instant::now() + Duration::from_secs(10);
    while uncopied() > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(uncopied(), 0);
    drop(checkpoint);
    assert_eq!(events_in(&db), 300);
    drop(store);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn frames_a_reader_keeps_from_being_copied_are_counted_until_it_lets_go() {
    let dir = temp("stuck");
    let db = dir.join("hub.db");
    let store = SqliteStore::open(&db).unwrap();
    let checkpoint = store
        .checkpoint_every(&db, Duration::from_millis(20), LOG_FRAMES)
        .unwrap();
    write(&store, 1);
    // A reader with an old snapshot, as a standby's snapshot is made: a checkpoint cannot copy the frames written after it.
    let reader = Connection::open(&db).unwrap();
    reader.execute_batch("BEGIN").unwrap();
    let _: i64 = reader
        .query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0))
        .unwrap();
    for seq in 2..=200 {
        store.append("n", seq, seq, &[7u8; 100]).unwrap();
    }
    let uncopied = || store.wal_stats().uncopied.load(Ordering::Relaxed);
    let deadline = Instant::now() + Duration::from_secs(10);
    while uncopied() == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(uncopied() > 0, "frames behind the reader were not counted");
    reader.execute_batch("COMMIT").unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while uncopied() > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        uncopied(),
        0,
        "once the reader let go, the next pass copied them"
    );
    drop(checkpoint);
    drop(reader);
    drop(store);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_export_a_backup_and_a_standbys_snapshot_hold_what_is_committed_but_not_checkpointed() {
    let dir = temp("export");
    let db = dir.join("hub.db");
    let store = SqliteStore::open(&db).unwrap();
    let checkpoint = store
        .checkpoint_every(&db, Duration::from_secs(3600), LOG_FRAMES)
        .unwrap();
    write(&store, 400);
    assert!(
        wal_len(&db) > 1_000 * PAGE,
        "the events are still only in the log"
    );
    let export = dir.join("export.db");
    store.export_to(&export).unwrap();
    assert_eq!(events_in(&export), 400, "the export");
    let backup = dir.join("backup.db");
    store.backup_to(&backup).unwrap();
    assert_eq!(events_in(&backup), 400, "the backup");
    let replica = dir.join("replica");
    std::fs::create_dir_all(&replica).unwrap();
    let snapshot = crate::replica::make_snapshot(&db, &replica).unwrap();
    assert_eq!(snapshot.last_pos, 400, "the standby's snapshot");
    assert_eq!(events_in(&snapshot.path), 400);
    drop(checkpoint);
    drop(store);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_long_log_copied_whole_is_not_stuck_and_one_a_reader_holds_is() {
    // gmktec's t-803 rows: 31,249 frames in a 250 ms burst, all copied. Not a warning.
    let healthy = Pass {
        busy: false,
        frames: 31_249,
        checkpointed: 31_249,
    };
    assert_eq!(healthy.uncopied(), 0);
    assert!(!healthy.stuck());
    // Just under the bound left behind: not yet.
    let behind = Pass {
        busy: true,
        frames: 40_000,
        checkpointed: 40_000 - (WAL_STUCK_FRAMES - 1),
    };
    assert!(!behind.stuck());
    // The bound left behind a reader: stuck.
    let stuck = Pass {
        busy: true,
        frames: 40_000,
        checkpointed: 40_000 - WAL_STUCK_FRAMES,
    };
    assert_eq!(stuck.uncopied(), WAL_STUCK_FRAMES);
    assert!(stuck.stuck());
}

/// The log's file under a writer that never pauses, with the hub's commits checkpointing at `log_frames` (0: never). At 0 no thread
/// runs either (an hour's interval): a running one copies the log whole, the writer then starts it over, and the size would depend on
/// which of the two raced ahead (as `after_the_held_pass_…` shows without timing).
fn log_under_a_steady_writer(name: &str, log_frames: i64) -> u64 {
    let dir = temp(name);
    let db = dir.join("hub.db");
    let store = SqliteStore::open(&db).unwrap();
    let every = if log_frames == 0 {
        Duration::from_secs(3600)
    } else {
        Duration::from_millis(5)
    };
    let checkpoint = store.checkpoint_every(&db, every, log_frames).unwrap();
    // ~32,000 frames, about 130 MiB if the log is never started over.
    write(&store, 8_000);
    let len = wal_len(&db);
    drop(checkpoint);
    assert_eq!(events_in(&db), 8_000);
    drop(store);
    std::fs::remove_dir_all(&dir).unwrap();
    len
}

/// How many times the log has started over, as its header says (the checkpoint sequence, bytes 12..16, big-endian: a writer raises it
/// each time it starts the log over). Read without SQLite, so asking changes nothing; `None` before the log has a header.
fn log_restarts(db: &Path) -> Option<u32> {
    use std::io::Read;
    let mut header = [0u8; 16];
    std::fs::File::open(db.with_extension("db-wal"))
        .ok()?
        .read_exact(&mut header)
        .ok()?;
    Some(u32::from_be_bytes([
        header[12], header[13], header[14], header[15],
    ]))
}

#[test]
fn under_a_writer_that_never_pauses_the_log_starts_over_again_and_again() {
    // t-6507: counted, not sized. The log starts over only while no pass of the thread runs (SQLite's rule), so the file's peak is what
    // the writer commits during the longest pass, and that is the machine's: under 8 copies on 2 CPUs on blackview one pass lasted up to
    // 7,963 of 8,000 commits, and the file reached the never-started-over size (the control's) with the thread working all along.
    // The writer never pauses and goes on until the log has started over twice, at least 8,000 commits. At 40,000 it judges by the
    // thread: passes that ended since the last start-over without one following are the defect (a reader holding the log, say); fewer
    // than two means the machine kept one pass running all along (seen once in 40 under that load), which proves nothing either way.
    // The held pass itself is checked without timing (`after_the_held_pass_…`), and the log never started over by `…_grows_without_bound`.
    let dir = temp("steady");
    let db = dir.join("hub.db");
    let store = SqliteStore::open(&db).unwrap();
    let checkpoint = store
        .checkpoint_every(&db, Duration::from_millis(5), 256)
        .unwrap();
    let stats = store.wal_stats();
    let passes = || stats.passes.load(Ordering::Relaxed);
    let (mut first, mut seq, mut restarts) = (None::<u32>, 0u64, 0u32);
    // The thread's passes when the log last started over (or the writer began).
    let mut passes_then = passes();
    loop {
        seq += 1;
        assert!(matches!(
            store.append("n", seq, seq, &[7u8; 100]).unwrap(),
            crate::store::Append::Applied { .. }
        ));
        let now = log_restarts(&db);
        if first.is_none() {
            first = now;
        }
        let counted = now.zip(first).map_or(0, |(n, f)| n.wrapping_sub(f));
        if counted != restarts {
            (restarts, passes_then) = (counted, passes());
        }
        if seq >= 8_000 && restarts >= 2 {
            break;
        }
        if seq >= 40_000 {
            let ended = passes() - passes_then;
            assert!(
                ended < 2,
                "{ended} passes ended since the log last started over, {seq} commits started it over {restarts} times"
            );
            eprintln!("t-6507: one pass ran through {seq} commits ({restarts} start-overs): the machine's, not judged");
            break;
        }
    }
    drop(checkpoint);
    assert_eq!(events_in(&db), i64::try_from(seq).unwrap());
    drop(store);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn checkpointed_by_the_thread_alone_the_same_writers_log_grows_without_bound() {
    // The control: what agent-28 saw on gmktec. Nothing starts the log over.
    let len = log_under_a_steady_writer("unbounded", 0);
    assert!(len > 100 << 20, "the log stayed at {len} bytes");
}

/// The log's frames as SQLite counts them now (since it last started over), without copying anything: a `PASSIVE` with a writer's
/// mutex held cannot run while this is asked, so a plain PASSIVE pass on a third connection reports them.
fn log_frames_now(db: &Path) -> u64 {
    pass(&Connection::open(db).unwrap(), "PASSIVE")
        .unwrap()
        .frames
}

#[test]
fn after_the_held_pass_the_hubs_next_commit_starts_the_log_over() {
    // Deterministic: no thread runs (an hour's interval) and the commits never checkpoint (a bound far past the writes).
    let dir = temp("held");
    let db = dir.join("hub.db");
    let store = SqliteStore::open(&db).unwrap();
    let checkpoint = store
        .checkpoint_every(&db, Duration::from_secs(3600), 1_000_000)
        .unwrap();
    write(&store, 600);
    let before = log_frames_now(&db);
    assert!(before > 2_000, "600 commits left {before} frames");
    // The held pass, as the thread runs it past the bound.
    let own = Connection::open(&db).unwrap();
    let p = held_pass(&own, &store.shared_connection()).unwrap();
    assert_eq!(p.uncopied(), 0, "the held pass copied the whole log");
    // The next commit starts the log over: a handful of frames, not 2,000 more.
    store.append("n", 601, 601, &[7u8; 100]).unwrap();
    let after = log_frames_now(&db);
    assert!(after < 16, "the log did not start over: {after} frames");
    // Every connection closed before the folder goes (Windows refuses to remove an open file).
    drop(own);
    drop(checkpoint);
    drop(store);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_idle_hubs_log_past_the_bound_is_not_held_again_and_again() {
    let dir = temp("idle");
    let db = dir.join("hub.db");
    let store = SqliteStore::open(&db).unwrap();
    // A pass every 5 ms, a 256-frame bound, and commits that never checkpoint (their bound far past the writes).
    let checkpoint = store
        .checkpoint_every(&db, Duration::from_millis(5), 256)
        .unwrap();
    store
        .lock()
        .unwrap()
        .pragma_update(None, "wal_autocheckpoint", 1_000_000)
        .unwrap();
    write(&store, 600);
    // Idle now: the log stays past the bound until a commit. Wait for two passes after the writes, then for the log copied whole.
    let stats = store.wal_stats();
    let passes = || stats.passes.load(Ordering::Relaxed);
    let wait = |done: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < deadline, "the thread made no progress");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let after_writes = passes();
    wait(&|| passes() >= after_writes + 2);
    wait(&|| stats.uncopied.load(Ordering::Relaxed) == 0);
    let at_rest = stats.held_passes.load(Ordering::Relaxed);
    // At least twenty more passes, none of them held.
    let from = passes();
    wait(&|| passes() >= from + 20);
    assert_eq!(
        stats.held_passes.load(Ordering::Relaxed),
        at_rest,
        "an idle log copied whole was held again"
    );
    drop(checkpoint);
    drop(store);
    std::fs::remove_dir_all(&dir).unwrap();
}
