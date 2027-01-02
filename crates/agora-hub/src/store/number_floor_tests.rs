use std::path::PathBuf;

use agora_protocol::v1::{
    board_edit::Edit, event::Body, BoardEdit, BoardTaskCreate, CheckoutDiscovered, Event,
};
use prost::Message;

use super::*;
use crate::hub::Hub;
use crate::store::{restore, EventStore, SqliteStore};

const T: u64 = 1_000_000;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agora-floor-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A hub database at `path` on which two machines hold projects `p` and `q`, so both have a shared board.
fn made(path: &Path) {
    let store = SqliteStore::open(path).unwrap();
    for node in ["alpha", "beta"] {
        for (seq, project) in [(1, "p"), (2, "q")] {
            let checkout = Event {
                producer_id: node.into(),
                seq,
                at_ms: 10,
                body: Some(Body::CheckoutDiscovered(CheckoutDiscovered {
                    project_id: project.into(),
                    checkout_id: project.into(),
                    node_id: node.into(),
                    path: format!("/{project}"),
                })),
            };
            store
                .append(node, seq, 10, &checkout.encode_to_vec())
                .unwrap();
        }
    }
}

/// The numbers `count` new cards of `project` get from a hub opened on `path`.
fn cards(path: &Path, project: &str, count: usize) -> Vec<u64> {
    let hub = Hub::open(SqliteStore::open(path).unwrap()).unwrap();
    for node in ["alpha", "beta"] {
        let _ = hub.node_link_opened(node, Vec::new(), 20).unwrap();
    }
    (0..count)
        .map(|_| {
            let edit = BoardEdit {
                project_id: project.into(),
                edit: Some(Edit::Create(BoardTaskCreate {
                    title: "a card".into(),
                    ..Default::default()
                })),
            };
            let (id, _) = hub.board_edit_once("owner", edit, "", T).unwrap();
            id.strip_prefix("t-").unwrap().parse().unwrap()
        })
        .collect()
}

fn backup(from: &Path, to: &Path) {
    SqliteStore::open(from).unwrap().backup_to(to).unwrap();
}

fn floor_of(path: &Path) -> u64 {
    read(
        SqliteStore::open(path)
            .unwrap()
            .setting(KEY)
            .unwrap()
            .as_deref(),
    )
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// The cards made after the backup are gone with the old database, or with its disk; the next ones do not take their numbers, on any
/// board: not on one whose first card came after the backup either.
#[test]
fn after_a_restore_new_cards_start_beyond_the_lost_ones() {
    for old_is_there in [true, false] {
        let dir = folder(&format!("lost-{old_is_there}"));
        let (db, file) = (dir.join("hub.db"), dir.join("backup.db"));
        made(&db);
        cards(&db, "p", 2);
        backup(&db, &file);
        let mut lost = cards(&db, "p", 2);
        lost.extend(cards(&db, "q", 3));
        if !old_is_there {
            std::fs::remove_file(&db).unwrap();
        }
        restore(&file, &db).unwrap();
        let highest = *lost.iter().max().unwrap();
        for project in ["p", "q"] {
            let new = cards(&db, project, 2);
            assert!(new[0] > highest, "{project}: {new:?} after {lost:?}");
            assert_eq!(new[1], new[0] + 1, "{project}: and on from there");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// An old database far ahead of the backup holds the next ones up as well.
#[test]
fn the_replaced_database_says_how_far_it_was() {
    let dir = folder("far");
    let (db, file) = (dir.join("hub.db"), dir.join("backup.db"));
    made(&db);
    cards(&db, "p", 1);
    backup(&db, &file);
    SqliteStore::open(&db)
        .unwrap()
        .set_setting(KEY, b"70000")
        .unwrap();
    let lost = cards(&db, "p", 1)[0];
    assert_eq!(lost, 70_000);
    restore(&file, &db).unwrap();
    assert_eq!(cards(&db, "q", 1), [72_000]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two restores in a row: a backup made after the first does not know the cards of the jump's far side either.
#[test]
fn a_second_restore_passes_the_first_ones_cards() {
    let dir = folder("twice");
    let (db, first, second) = (
        dir.join("hub.db"),
        dir.join("first.db"),
        dir.join("second.db"),
    );
    made(&db);
    cards(&db, "p", 1);
    backup(&db, &first);
    restore(&first, &db).unwrap();
    backup(&db, &second);
    let lost = cards(&db, "p", 2);
    std::fs::remove_file(&db).unwrap();
    restore(&second, &db).unwrap();
    let new = cards(&db, "p", 1);
    assert!(new[0] > lost[1], "{new:?} after {lost:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same file put in place again, as after a stop half-way, does not climb; and a database that knows less does not bring the floor
/// down with it.
#[test]
fn the_same_file_again_keeps_the_floor_and_a_lower_one_does_not_lower_it() {
    let dir = folder("again");
    let (db, file) = (dir.join("hub.db"), dir.join("backup.db"));
    made(&db);
    cards(&db, "p", 2);
    backup(&db, &file);
    restore(&file, &db).unwrap();
    let floor = floor_of(&db);
    assert!(floor > 0);
    for _ in 0..3 {
        restore(&file, &db).unwrap();
        assert_eq!(floor_of(&db), floor);
    }
    SqliteStore::open(&db)
        .unwrap()
        .set_setting(KEY, b"9000")
        .unwrap();
    restore(&file, &db).unwrap();
    assert_eq!(floor_of(&db), 9000);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What is replaced may be no database at all: the restore goes on, and leaves beside it only what it kept.
#[test]
fn an_old_database_that_cannot_be_read_does_not_hold_a_restore_up() {
    let dir = folder("unreadable");
    let (db, file) = (dir.join("hub.db"), dir.join("backup.db"));
    made(&db);
    let last = cards(&db, "p", 2)[1];
    backup(&db, &file);
    std::fs::write(&db, "not a database").unwrap();
    restore(&file, &db).unwrap();
    assert!(cards(&db, "p", 1)[0] > last);
    assert!(dir.join("hub.db.before-restore").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A look at the database that is replaced leaves no log beside it that the old hub did not leave, and none of the copy's.
#[test]
fn a_restore_leaves_only_the_kept_database_behind() {
    let dir = folder("files");
    let (db, file) = (dir.join("hub.db"), dir.join("backup.db"));
    made(&db);
    backup(&db, &file);
    let before = names(&dir);
    restore(&file, &db).unwrap();
    let mut expected = before;
    expected.push("hub.db.before-restore".into());
    expected.sort();
    assert_eq!(names(&dir), expected);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A board's record in any form it was ever kept in counts; a damaged one, or one with a number no board counted up to, does not.
#[test]
fn records_whole_by_card_and_damaged() {
    let dir = folder("records");
    let path = dir.join("hub.db");
    drop(SqliteStore::open(&path).unwrap());
    let conn = Connection::open(&path).unwrap();
    let put = |key: &str, value: &[u8]| {
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            params![key, value],
        )
        .unwrap();
        known(&conn).unwrap().next
    };
    assert_eq!(put("board.whole", br#"{"next":12,"tasks":[]}"#), 12);
    let by_card = [HEADER_MARK, br#"{"next":40,"tasks":[]}"#].concat();
    assert_eq!(put("board.by.card", &by_card), 40);
    assert_eq!(put("board.damaged", br#"{"next":99,"ta"#), 40);
    assert_eq!(put("board.end", br#"{"next":18446744073709551615}"#), 40);
    assert_eq!(put("board-card.70.t-77", br#"{"next":77}"#), 40);
    assert_eq!(put("board-set-aside.p", br#"{"next":88}"#), 40);
    for (kept, floor) in [
        (&b"2000"[..], 2000),
        (b"", 0),
        (b"x", 0),
        (b"18446744073709551615", 0),
    ] {
        assert_eq!(read(Some(kept)), floor);
    }
    assert_eq!((beyond(0), beyond(11), beyond(1000)), (1000, 2000, 2000));
    drop(conn);
    let _ = std::fs::remove_dir_all(&dir);
}
