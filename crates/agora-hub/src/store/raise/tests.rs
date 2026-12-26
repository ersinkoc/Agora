#![allow(clippy::unwrap_used)]

use super::*;
use crate::store::{check_import, lock_of, restore, EventStore};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn folder(name: &str) -> (Folder, PathBuf) {
    let d = std::env::temp_dir().join(format!("agora-hub-raise-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let db = d.join("hub.db");
    (Folder(d), db)
}

/// A database as version 28 left it, with events, a setting and people's devices whose row numbers have a gap.
fn version_28(db: &Path) {
    let s = SqliteStore::open(db).unwrap();
    for n in 1..=20 {
        s.append("n1", n, n, format!("event {n}").as_bytes())
            .unwrap();
    }
    s.set_setting("k", b"before").unwrap();
    let conn = s.lock().unwrap();
    for n in 0..6 {
        conn.execute(
            "INSERT INTO session_devices (token_hash, device_id) VALUES (?1, 'same')",
            [vec![n as u8]],
        )
        .unwrap();
    }
    conn.execute_batch(
        "DELETE FROM session_devices WHERE rowid IN (2, 4);
         ALTER TABLE plugin_grants DROP COLUMN package_sha256;
         PRAGMA user_version = 28;",
    )
    .unwrap();
}

fn version(db: &Path) -> i64 {
    Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap()
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap()
}

/// What a person has in it: the events, the setting and the row numbers.
fn holds(db: &Path) -> (i64, Vec<u8>, Vec<i64>) {
    let c = Connection::open(db).unwrap();
    let said: String = c
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(said, "ok");
    let events = c
        .query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0))
        .unwrap();
    let k = c
        .query_row("SELECT value FROM settings WHERE key = 'k'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let rows = c
        .prepare("SELECT rowid FROM session_devices ORDER BY rowid")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    (events, k, rows)
}

fn names(db: &Path) -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(db.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| !n.ends_with("-shm") && !n.ends_with("-wal"))
        .collect();
    all.sort();
    all
}

fn before() -> (i64, Vec<u8>, Vec<i64>) {
    (20, b"before".to_vec(), vec![1, 3, 5, 6])
}

#[test]
fn an_older_database_is_raised_in_a_copy_and_kept() {
    let (_d, db) = folder("kept");
    version_28(&db);
    drop(SqliteStore::open(&db).unwrap());
    assert_eq!(version(&db), SCHEMA_VERSION);
    assert_eq!(holds(&db), before());
    assert!(check_import(&db).is_ok());
    let raise = read(&db).unwrap();
    assert_eq!((raise.from, raise.to, raise.up), (28, SCHEMA_VERSION, None));
    assert_eq!(version(&raise.kept), 28);
    assert_eq!(holds(&raise.kept), before());
    assert_eq!(
        names(&db),
        [
            "hub.db",
            "hub.db.before-raise",
            "hub.db.lock",
            "hub.db.raised"
        ]
    );
}

/// A new database and one of this version are opened as before: no copy, no note.
#[test]
fn nothing_is_copied_where_no_version_is_raised() {
    let (_d, db) = folder("same");
    for _ in 0..2 {
        drop(SqliteStore::open(&db).unwrap());
        assert_eq!(names(&db), ["hub.db", "hub.db.lock"]);
    }
}

/// A database the release before left with commits only in its write-ahead log (its hub was killed): they come along, and stay with the
/// one that is kept.
#[test]
fn commits_that_are_only_in_the_log_come_along() {
    let (_d, db) = folder("log");
    version_28(&db);
    let left = Connection::open(&db).unwrap();
    left.set_db_config(
        rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE,
        true,
    )
    .unwrap();
    left.execute("UPDATE settings SET value = x'6e6577' WHERE key = 'k'", [])
        .unwrap();
    drop(left);
    assert!(beside(&db, "-wal").metadata().unwrap().len() > 0);
    drop(SqliteStore::open(&db).unwrap());
    let raise = read(&db).unwrap();
    assert_eq!(holds(&db).1, b"new");
    assert_eq!(holds(&raise.kept).1, b"new");
}

/// Killed at any step, the database is whole at one version or the other, and going back gives the one of before.
#[test]
fn a_stop_at_any_step_leaves_a_whole_database_and_the_way_back() {
    for step in ["copied", "before-move", "moved"] {
        let (_d, db) = folder(step);
        version_28(&db);
        std::fs::write(db.with_file_name("stop-at"), step).unwrap();
        let path = db.clone();
        assert!(
            std::thread::spawn(move || SqliteStore::open(&path).map(drop))
                .join()
                .is_err(),
            "{step}: not stopped"
        );
        let raised = step == "moved";
        assert_eq!(
            version(&db),
            if raised { SCHEMA_VERSION } else { 28 },
            "{step}"
        );
        assert_eq!(undo(&db).unwrap(), raised, "{step}");
        assert_eq!(version(&db), 28, "{step}");
        assert_eq!(holds(&db), before(), "{step}");
        // And the next try raises it whole.
        drop(SqliteStore::open(&db).unwrap());
        assert_eq!(
            (version(&db), holds(&db)),
            (SCHEMA_VERSION, before()),
            "{step}"
        );
        assert!(!beside(&db, RAISING).exists(), "{step}");
    }
}

/// Going back that is itself stopped: the next open, also the release before's, finds the old database, whole and without the other's log.
#[test]
fn a_way_back_that_is_stopped_is_ended_by_the_next_open() {
    for step in ["undo-begun", "undo-aside"] {
        let (_d, db) = folder(step);
        version_28(&db);
        let new = SqliteStore::open(&db).unwrap();
        new.set_setting("k", b"after").unwrap();
        drop(new);
        std::fs::write(db.with_file_name("stop-at"), step).unwrap();
        let path = db.clone();
        assert!(std::thread::spawn(move || undo(&path)).join().is_err());
        crate::store::settle(&db).unwrap();
        // What the release before finds: a database it knows, or still the raised one with the way back open.
        if step == "undo-aside" {
            assert_eq!((version(&db), holds(&db)), (28, before()));
            assert!(!undo(&db).unwrap());
        } else {
            assert!(undo(&db).unwrap());
        }
        assert_eq!((version(&db), holds(&db)), (28, before()), "{step}");
        assert!(read(&db).is_none());
    }
}

/// A hub that ends with an error while some of its tasks still have the store: it leaves the database, and the old one goes back.
#[test]
fn a_hub_whose_tasks_still_run_can_go_back() {
    let (_d, db) = folder("leave");
    version_28(&db);
    let held = std::sync::Arc::new(SqliteStore::open(&db).unwrap());
    let leave = Leave::of(&held);
    assert!(undo(&db).is_err());
    leave.now().unwrap();
    assert!(undo(&db).unwrap());
    // The task that still runs reaches neither database.
    assert!(held.set_setting("k", b"late").is_err());
    assert_eq!((version(&db), holds(&db)), (28, before()));
}

/// What the supervisor does for a hub that was killed at any step: the old database is there, no half copy is left, and only a copy that
/// was not finished counts as one that took too long.
#[test]
fn a_supervisor_finds_the_database_of_before_after_any_kill() {
    for (step, cut) in [("copied", true), ("before-move", false), ("moved", false)] {
        let (_d, db) = folder(&format!("back-{step}"));
        version_28(&db);
        std::fs::write(db.with_file_name("stop-at"), step).unwrap();
        let path = db.clone();
        assert!(
            std::thread::spawn(move || SqliteStore::open(&path).map(drop))
                .join()
                .is_err()
        );
        let first = if cut { Back::Unfinished } else { Back::Ready };
        assert_eq!(go_back(&db, "2.0.0", false).unwrap(), first, "{step}");
        assert_eq!((version(&db), holds(&db)), (28, before()), "{step}");
        assert_eq!(go_back(&db, "2.0.0", false).unwrap(), Back::Ready, "{step}");
        assert_eq!(
            names(&db)
                .into_iter()
                .filter(|n| n.contains("rais"))
                .collect::<Vec<_>>(),
            Vec::<String>::new(),
            "{step}"
        );
    }
}

/// Once a hub said it is up, nothing puts the old database back by itself; the kept one goes after its time.
#[test]
fn a_raise_a_hub_is_up_on_stands_and_its_copy_goes_after_a_week() {
    let (_d, db) = folder("stands");
    version_28(&db);
    let s = SqliteStore::open(&db).unwrap();
    assert!(undo(&db).is_err(), "undone under an open database");
    stands(&db, "2.0.0").unwrap();
    s.set_setting("k", b"after").unwrap();
    drop(s);
    assert!(!undo(&db).unwrap());
    assert_eq!(holds(&db).1, b"after");
    let raise = read(&db).unwrap();
    assert!(!sweep(&db, raise.at_ms + KEPT_FOR_MS - 1).unwrap());
    assert!(raise.kept.exists());
    assert_eq!(kept(&db, raise.at_ms), Some((raise.kept.clone(), 7)));
    assert!(sweep(&db, raise.at_ms + KEPT_FOR_MS).unwrap());
    assert_eq!(names(&db), ["hub.db", "hub.db.lock"]);
    assert_eq!(kept(&db, raise.at_ms), None);
    assert!(!sweep(&db, u64::MAX).unwrap());
}

/// A clock set back a little right after the raise does not take the kept database away: its week begins anew.
#[test]
fn a_clock_set_back_keeps_the_copy() {
    let (_d, db) = folder("clock");
    version_28(&db);
    drop(SqliteStore::open(&db).unwrap());
    stands(&db, "2.0.0").unwrap();
    let raise = read(&db).unwrap();
    let earlier = raise.at_ms - 1_000;
    assert!(!sweep(&db, earlier).unwrap());
    assert!(raise.kept.exists());
    assert!(!sweep(&db, earlier + KEPT_FOR_MS - 1).unwrap());
    assert!(sweep(&db, earlier + KEPT_FOR_MS).unwrap());
}

/// A release still under its check whose hub said it is up only to itself: its supervisor puts the database back. Not when it had told
/// its supervisor too, and never the raise of an earlier release.
#[test]
fn only_the_check_of_the_release_that_raised_it_goes_back_after_it_was_up() {
    let (_d, db) = folder("window");
    version_28(&db);
    drop(SqliteStore::open(&db).unwrap());
    stands(&db, "2.0.0").unwrap();
    // A second hub of it, and then one of a later release.
    stands(&db, "2.0.0").unwrap();
    stands(&db, "2.1.0").unwrap();
    assert_eq!(go_back(&db, "2.1.0", false).unwrap(), Back::Ready);
    assert_eq!(version(&db), SCHEMA_VERSION, "another release's");
    assert_eq!(go_back(&db, "2.0.0", true).unwrap(), Back::Stays);
    assert_eq!(version(&db), SCHEMA_VERSION, "it ran");
    assert_eq!(go_back(&db, "2.0.0", false).unwrap(), Back::Ready);
    assert_eq!((version(&db), holds(&db)), (28, before()));
}

/// The database of before was removed by hand: the program of before must not come back to one it cannot open.
#[test]
fn without_the_kept_database_nothing_goes_back() {
    let (_d, db) = folder("gone");
    version_28(&db);
    drop(SqliteStore::open(&db).unwrap());
    std::fs::remove_file(read(&db).unwrap().kept).unwrap();
    for _ in 0..2 {
        assert_eq!(go_back(&db, "2.0.0", false).unwrap(), Back::Stays);
    }
    assert_eq!(version(&db), SCHEMA_VERSION);
}

/// A command raised it and wrote; then a hub that fails for a reason of its own leaves that alone.
#[test]
fn a_failing_hub_leaves_what_a_command_raised() {
    let (_d, db) = folder("command");
    version_28(&db);
    drop(SqliteStore::open(&db).unwrap());
    let mut raise = read(&db).unwrap();
    raise.by += 1;
    raise.write(&db).unwrap();
    assert!(!undo(&db).unwrap());
    assert_eq!(version(&db), SCHEMA_VERSION);
    assert_eq!(go_back(&db, "2.0.0", false).unwrap(), Back::Ready);
    assert_eq!(version(&db), 28);
}

/// A backup from before, put in place by the older program, which knows no note: it is neither undone nor taken for the raised one.
#[test]
fn a_database_restored_since_by_an_older_program_is_not_undone() {
    let (_d, db) = folder("restored");
    version_28(&db);
    drop(SqliteStore::open(&db).unwrap());
    let kept = read(&db).unwrap().kept;
    remove_with_logs(&db).unwrap();
    std::fs::copy(&kept, &db).unwrap();
    Connection::open(&db)
        .unwrap()
        .execute("UPDATE settings SET value = x'6f7572' WHERE key = 'k'", [])
        .unwrap();
    assert!(!undo(&db).unwrap());
    assert_eq!((version(&db), holds(&db).1), (28, b"our".to_vec()));
    drop(SqliteStore::open(&db).unwrap());
    assert_eq!(holds(&db).1, b"our");
    assert_eq!(holds(&read(&db).unwrap().kept).1, b"our");
}

/// Two releases in a row that raise, the first never up: the database that is kept is the one the last hub ran on.
#[test]
fn the_kept_database_is_the_one_a_hub_last_ran_on() {
    let (_d, db) = folder("twice");
    version_28(&db);
    drop(SqliteStore::open(&db).unwrap());
    // As if that program had known two versions less.
    let mut raise = read(&db).unwrap();
    raise.to = 27;
    raise.write(&db).unwrap();
    let c = Connection::open(&db).unwrap();
    c.execute_batch("UPDATE settings SET value = x'00' WHERE key = 'k'; ALTER TABLE plugin_grants DROP COLUMN package_sha256; PRAGMA user_version = 27;").unwrap();
    drop(c);
    drop(SqliteStore::open(&db).unwrap());
    let raise = read(&db).unwrap();
    assert_eq!(raise.from, 28);
    assert_eq!((version(&raise.kept), holds(&raise.kept)), (28, before()));
    assert_eq!((version(&db), holds(&db)), (SCHEMA_VERSION, before()));
}

/// ADR-0135: a new hub wrote events and a replay checkpoint, then went back. The old hub starts from its own events, not from the
/// checkpoint that is left beside them.
#[test]
fn a_replay_checkpoint_of_the_new_hub_is_not_read_by_the_old_one() {
    use crate::hub::{replay_checkpoint, Hub};
    let (_d, db) = folder("checkpoint");
    let online = |hub: &Hub, node: &str| {
        let body = agora_protocol::v1::event::Body::NodeOnline(agora_protocol::v1::NodeOnline {
            node_id: node.into(),
            hostname: node.into(),
            ..Default::default()
        });
        hub.emit_for_test(body, 5).unwrap();
    };
    let hub = Hub::open(SqliteStore::open(&db).unwrap()).unwrap();
    for n in 0..10 {
        online(&hub, &format!("before-{n}"));
    }
    drop(hub);
    Connection::open(&db)
        .unwrap()
        .execute_batch(
            "ALTER TABLE plugin_grants DROP COLUMN package_sha256; PRAGMA user_version = 28;",
        )
        .unwrap();
    let hub = Hub::open(SqliteStore::open(&db).unwrap()).unwrap();
    online(&hub, "after");
    let at = replay_checkpoint::make(hub.store(), &db, &|p, b| std::fs::write(p, b)).unwrap();
    assert_eq!(at, Some(hub.view().1));
    let leave = Leave::of(hub.store());
    drop(hub);
    leave.now().unwrap();
    assert!(undo(&db).unwrap());
    assert!(beside(&db, ".replay.0").exists() || beside(&db, ".replay.1").exists());
    // The event under "hub" is the last one its log has: never the new hub's.
    let last = |hub: &Hub| hub.view().0.nodes["hub"].hostname.clone();
    let hub = Hub::open(SqliteStore::open(&db).unwrap()).unwrap();
    assert_eq!(last(&hub), "before-9");
    // Another event at the position the checkpoint speaks of.
    online(&hub, "other");
    drop(hub);
    let hub = Hub::open(SqliteStore::open(&db).unwrap()).unwrap();
    assert_eq!(last(&hub), "other");
}

/// One not yet served is never swept, however old: it is the way back.
#[test]
fn a_copy_no_hub_was_up_after_is_kept() {
    let (_d, db) = folder("unserved");
    version_28(&db);
    drop(SqliteStore::open(&db).unwrap());
    assert!(!sweep(&db, u64::MAX).unwrap());
    assert!(undo(&db).unwrap());
}

/// A restore after a raise: the raise's way back would bring a third database.
#[test]
fn a_restore_ends_the_way_back() {
    let (_d, db) = folder("restore");
    version_28(&db);
    let s = SqliteStore::open(&db).unwrap();
    s.set_setting("k", b"backup").unwrap();
    let backup = db.with_file_name("backup.db");
    s.backup_to(&backup).unwrap();
    drop(s);
    restore(&backup, &db).unwrap();
    assert!(!undo(&db).unwrap());
    assert_eq!(holds(&db).1, b"backup");
}

/// While the copy is made nobody else writes: a program that knows the lock does not get it, and one from before the lock waits for the
/// open transaction.
#[test]
fn nobody_writes_while_the_copy_is_made() {
    let (_d, db) = folder("others");
    version_28(&db);
    let writer = Connection::open(&db).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let path = db.clone();
    let raising = std::thread::spawn(move || SqliteStore::open(&path).map(drop));
    std::thread::sleep(Duration::from_millis(500));
    assert!(lock_of(&db, false).unwrap().is_none(), "the lock was free");
    // One without the lock, whose write came first: it is in the copy.
    writer
        .execute_batch("UPDATE settings SET value = x'6c617374' WHERE key = 'k'; COMMIT")
        .unwrap();
    drop(writer);
    raising.join().unwrap().unwrap();
    assert_eq!(
        (version(&db), holds(&db).1),
        (SCHEMA_VERSION, b"last".to_vec())
    );
}

/// The power goes while the older database is aside, of a restore or of a raise itself: the next open puts it back and raises it in a copy,
/// with the way back open.
#[test]
fn an_older_database_put_back_after_a_stopped_move_is_raised_in_a_copy() {
    for label in [".before-restore", ".before-raise"] {
        let (_d, db) = folder(&format!("unsettled{label}"));
        version_28(&db);
        if label == ".before-raise" {
            // Stopped with the copy made and the note written, just before the move.
            std::fs::write(db.with_file_name("stop-at"), "before-move").unwrap();
            let path = db.clone();
            assert!(
                std::thread::spawn(move || SqliteStore::open(&path).map(drop))
                    .join()
                    .is_err()
            );
        }
        std::fs::rename(&db, beside(&db, label)).unwrap();
        std::fs::write(beside(&db, MOVING), label).unwrap();
        drop(SqliteStore::open(&db).unwrap());
        assert_eq!((version(&db), holds(&db)), (SCHEMA_VERSION, before()));
        let raise = read(&db).unwrap();
        assert_eq!((raise.from, raise.to, raise.up), (28, SCHEMA_VERSION, None));
        assert_eq!((version(&raise.kept), holds(&raise.kept)), (28, before()));
        assert!(!beside(&db, RAISING).exists(), "{label}");
        assert!(undo(&db).unwrap());
        assert_eq!((version(&db), holds(&db)), (28, before()), "{label}");
    }
}

#[test]
fn too_little_room_changes_nothing() {
    let (_d, db) = folder("room");
    version_28(&db);
    let said = room_for(&db, u64::MAX / 2).unwrap_err().to_string();
    assert!(said.contains("nothing was changed"), "{said}");
    assert_eq!(names(&db), ["hub.db", "hub.db.lock"]);
    assert_eq!(version(&db), 28);
}

/// What a raise takes on a database of a given size: `RAISE_MB=57,1024 cargo test -p agora-hub --release raise_takes -- --ignored`.
#[test]
#[ignore = "a measurement"]
fn how_long_a_raise_takes() {
    for mb in std::env::var("RAISE_MB").unwrap_or("57".into()).split(',') {
        let mb: u64 = mb.parse().unwrap();
        let (_d, db) = folder("size");
        version_28(&db);
        let c = Connection::open(&db).unwrap();
        c.execute(
            "WITH RECURSIVE n(i) AS (SELECT 21 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             INSERT INTO events (producer, seq, at_ms, payload) SELECT 'n1', i, i, randomblob(300) FROM n",
            [i64::try_from(mb * 2900).unwrap()],
        )
        .unwrap();
        drop(c);
        let size = db.metadata().unwrap().len() >> 20;
        let begun = std::time::Instant::now();
        drop(SqliteStore::open(&db).unwrap());
        println!("{size} MB: raised in {:?}", begun.elapsed());
        let begun = std::time::Instant::now();
        assert!(undo(&db).unwrap());
        println!("{size} MB: undone in {:?}", begun.elapsed());
    }
}
