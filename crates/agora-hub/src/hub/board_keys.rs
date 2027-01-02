//! ADR-0208: a new task is made once, however often its request is sent. The hub's board keeps the request's idempotency key, for the
//! person and the project it came with, beside the new task's id: written in the transaction that writes the card, and known for a day.
//! Only the hash of the three is kept, so a key never shows whose it was, and never reads another person's or project's card.

use agora_protocol::{Error, ErrorCode};
use sha2::{Digest, Sha256};

use super::*;

/// The longest idempotency key a board keeps.
pub(super) const MAX_KEY: usize = 128;
/// How long a key answers with the task it made.
pub(super) const KEPT_MS: u64 = 24 * 60 * 60 * 1000;
/// The kept keys are looked over at most this often.
const PRUNE_EVERY_MS: u64 = 60 * 1000;
/// Never `board.`, which names a board's own record (`crate::board_cards`).
const PREFIX: &str = "board_create.key.";

/// Where the key is kept.
pub(super) fn setting(user: &str, project: &str, key: &str) -> String {
    let mut h = Sha256::new();
    for part in [user, project, key] {
        h.update((part.len() as u64).to_be_bytes());
        h.update(part.as_bytes());
    }
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    format!("{PREFIX}{hex}")
}

pub(super) fn record(at_ms: u64, task: &str) -> Vec<u8> {
    let mut out = at_ms.to_be_bytes().to_vec();
    out.extend_from_slice(task.as_bytes());
    out
}

fn read(bytes: &[u8], now_ms: u64) -> Option<String> {
    let (at, task) = bytes.split_first_chunk::<8>()?;
    if now_ms.saturating_sub(u64::from_be_bytes(*at)) >= KEPT_MS || task.is_empty() {
        return None;
    }
    String::from_utf8(task.to_vec()).ok()
}

impl Hub {
    /// The task the request kept at `at` made, if it is still known.
    pub(super) fn board_task_made(&self, at: &str, now_ms: u64) -> Result<Option<String>, Error> {
        match self.store.setting(at) {
            Ok(kept) => Ok(kept.and_then(|bytes| read(&bytes, now_ms))),
            Err(_) => Err(Error::new(ErrorCode::Internal).with("incident_id", "board.request-key")),
        }
    }

    /// Drops the keys kept longer than a day, at most once a minute; best effort, since an old one answers nothing any more.
    pub(super) fn forget_old_board_keys(&self, now_ms: u64) {
        use std::sync::atomic::Ordering;
        let last = self.board_keys_pruned_ms.load(Ordering::Relaxed);
        if (last != 0 && now_ms.saturating_sub(last) < PRUNE_EVERY_MS)
            || self
                .board_keys_pruned_ms
                .compare_exchange(last, now_ms.max(1), Ordering::Relaxed, Ordering::Relaxed)
                .is_err()
        {
            return;
        }
        let Ok(kept) = self.store.settings_with_prefix_keyed(PREFIX) else {
            return;
        };
        for (key, bytes) in kept {
            if read(&bytes, now_ms).is_none() {
                let _ = self.store.remove_setting(&key);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::{board_edit::Edit, BoardEdit, BoardTaskChange, BoardTaskCreate};

    const T: u64 = 1_000_000;

    fn create(project: &str, title: &str) -> BoardEdit {
        BoardEdit {
            project_id: project.into(),
            edit: Some(Edit::Create(BoardTaskCreate {
                title: title.into(),
                ..Default::default()
            })),
        }
    }

    /// Two machines hold projects `p` and `q`, so both have a board on the hub.
    fn store_at(path: Option<&std::path::Path>) -> SqliteStore {
        let store = match path {
            Some(path) => SqliteStore::open(path).unwrap(),
            None => SqliteStore::open_in_memory().unwrap(),
        };
        for node in ["alpha", "beta"] {
            for (seq, project) in [(1, "p"), (2, "q")] {
                let checkout = Event {
                    producer_id: node.into(),
                    seq,
                    at_ms: 10,
                    body: Some(Body::CheckoutDiscovered(v1::CheckoutDiscovered {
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
        store
    }

    fn opened(store: SqliteStore) -> Hub {
        let hub = Hub::open(store).unwrap();
        for node in ["alpha", "beta"] {
            let _ = hub.node_link_opened(node, Vec::new(), 20).unwrap();
        }
        hub
    }

    fn titles(hub: &Hub, project: &str) -> Vec<String> {
        let (view, pos) = hub.view();
        crate::server::snapshot_of(&view, pos)
            .tasks
            .into_iter()
            .filter(|t| t.project_id == project)
            .map(|t| t.title)
            .collect()
    }

    /// The key's row is there with its card or not at all: with the card's write refused, the same request makes the card later.
    #[test]
    fn a_task_asked_for_again_is_the_one_already_made() {
        let hub = opened(store_at(None));
        let send = |user: &str, project: &str, key: &str, at| {
            hub.board_edit_once(user, create(project, "Fix the lamp"), key, at)
                .unwrap()
        };
        hub.store()
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER refuse_edit BEFORE INSERT ON settings WHEN NEW.key = 'board.p' BEGIN SELECT RAISE(ABORT, 'disk'); END;",
            )
            .unwrap();
        assert!(hub
            .board_edit_once("owner", create("p", "Fix the lamp"), "k", T)
            .is_err());
        hub.store()
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER refuse_edit")
            .unwrap();
        assert!(hub
            .store
            .settings_with_prefix_keyed(PREFIX)
            .unwrap()
            .is_empty());

        let (first, again) = send("owner", "p", "k", T);
        assert!(!again);
        let events = hub.view().1;
        assert_eq!(send("owner", "p", "k", T + 1), (first.clone(), true));
        assert_eq!(titles(&hub, "p"), ["Fix the lamp"]);
        assert_eq!(hub.view().1, events, "a repeat tells nobody anything");

        // Another key, person or project is another task.
        assert!(!send("owner", "p", "k2", T + 2).1);
        assert!(!send("second", "p", "k", T + 3).1);
        assert!(!send("owner", "q", "k", T + 4).1);
        // And a request without one makes a task each time, as before.
        assert!(!send("owner", "p", "", T + 5).1);
        assert!(!send("owner", "p", "", T + 6).1);
        assert_eq!((titles(&hub, "p").len(), titles(&hub, "q").len()), (5, 1));
    }

    /// Only a new task keeps its key: an edit under the key of a task already made is made.
    #[test]
    fn an_edit_under_a_known_key_is_still_an_edit() {
        let hub = opened(store_at(None));
        let (id, _) = hub
            .board_edit_once("owner", create("p", "one"), "k", T)
            .unwrap();
        let change = BoardEdit {
            project_id: "p".into(),
            edit: Some(Edit::Change(BoardTaskChange {
                task_id: id,
                title: Some("two".into()),
                ..Default::default()
            })),
        };
        assert!(!hub.board_edit_once("owner", change, "k", T + 1).unwrap().1);
        assert_eq!(titles(&hub, "p"), ["two"]);
    }

    #[test]
    fn a_key_outlives_a_restart_and_lasts_a_day() {
        let dir = std::env::temp_dir().join(format!("board-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.db");
        let send = |hub: &Hub, key: &str, at| {
            hub.board_edit_once("owner", create("p", "one"), key, at)
                .unwrap()
        };
        let hub = opened(store_at(Some(&path)));
        let (first, _) = send(&hub, "k", T);
        drop(hub);
        let hub = opened(SqliteStore::open(&path).unwrap());
        assert_eq!(send(&hub, "k", T + KEPT_MS - 1), (first.clone(), true));
        let (later, again) = send(&hub, "k", T + KEPT_MS);
        assert!(!again && later != first);
        // The day's old ones go when another task is made.
        send(&hub, "other", T + 2 * KEPT_MS + PRUNE_EVERY_MS);
        assert_eq!(
            hub.store.settings_with_prefix_keyed(PREFIX).unwrap().len(),
            1
        );
        drop(hub);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_key_too_long_makes_nothing() {
        let hub = opened(store_at(None));
        let e = hub
            .board_edit_once("owner", create("p", "one"), &"k".repeat(MAX_KEY + 1), T)
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::ProtocolInvalidMessage);
        assert!(titles(&hub, "p").is_empty());
        assert!(hub
            .board_edit_once("owner", create("p", "one"), &"k".repeat(MAX_KEY), T)
            .is_ok());
    }

    /// t-19419: after its first write a board is written by what changed, and `Hub::assert_board_rows` finds the rows to be the whole
    /// record after every one of these. A write beside the hub's own, or one that failed, makes the next a whole one.
    #[test]
    fn a_board_is_written_by_what_changed_since_its_rows_were() {
        use agora_protocol::v1::{BoardTaskArchive, BoardTaskFinish, BoardTaskPlace};
        let hub = opened(store_at(None));
        // A person's edits are counted by the minute: each of these comes a minute after the one before.
        let clock = std::cell::Cell::new(T);
        let at = || {
            clock.set(clock.get() + 60_000);
            clock.get()
        };
        let made = |title: &str| hub.board_edit("owner", create("p", title), at()).unwrap();
        let writes = || hub.lock().board_writes;
        let ids: Vec<String> = (0..12).map(|n| made(&format!("card {n}"))).collect();
        assert_eq!(writes(), (1, 11));
        let edit = |edit: Edit| {
            let edit = BoardEdit {
                project_id: "p".into(),
                edit: Some(edit),
            };
            let _ = hub.board_edit("owner", edit, at());
        };
        // A walk that is the same each time, over every kind of change a person makes, some of them refused.
        let mut x = 7u32;
        let mut next = |n: usize| {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (x >> 16) as usize % n
        };
        for step in 0..300 {
            let task_id = ids[next(ids.len())].clone();
            match next(5) {
                0 => edit(Edit::Change(BoardTaskChange {
                    task_id,
                    detail: Some(format!("{}\u{1f980}\"", next(3))),
                    ..Default::default()
                })),
                1 => edit(Edit::Archive(BoardTaskArchive {
                    task_id,
                    archived: next(2) == 0,
                })),
                2 => edit(Edit::Place(BoardTaskPlace {
                    task_id,
                    before_task_id: ids[next(ids.len())].clone(),
                })),
                3 => edit(Edit::Finish(BoardTaskFinish {
                    task_id,
                    ..Default::default()
                })),
                _ => edit(create("p", &format!("more {step}")).edit.unwrap()),
            }
        }
        let (whole, by_change) = writes();
        assert_eq!(whole, 1);
        assert!(by_change > 150, "{by_change}");

        // Someone else writes the board's rows.
        let record = hub.store.setting("board.p").unwrap().unwrap();
        hub.store.set_setting("board.p", &record).unwrap();
        let said = || hub.lock().board_whole_logs.clone();
        assert!(said().is_empty());
        made("after another's write");
        made("and then");
        assert_eq!(writes(), (2, by_change + 1));
        // The log says why, and again only an hour later.
        use crate::board_cards::NotTaken::WrittenHere;
        assert_eq!(said(), [WrittenHere]);
        hub.store.set_setting("board.p", &record).unwrap();
        made("whole again");
        assert_eq!(said(), [WrittenHere]);
        clock.set(clock.get() + 60 * 60 * 1000);
        let record = hub.store.setting("board.p").unwrap().unwrap();
        hub.store.set_setting("board.p", &record).unwrap();
        made("an hour later");
        assert_eq!(said(), [WrittenHere; 2]);
        // A write the store refuses.
        let fault = |sql: &str| hub.store.lock().unwrap().execute_batch(sql).unwrap();
        fault("CREATE TRIGGER no BEFORE INSERT ON settings WHEN NEW.key LIKE 'board-card.%' BEGIN SELECT RAISE(FAIL, 'test'); END;");
        hub.board_edit("owner", create("p", "refused"), at())
            .unwrap_err();
        fault("DROP TRIGGER no;");
        let (whole, by_change) = writes();
        made("after the fault");
        made("and then");
        assert_eq!(writes(), (whole + 1, by_change + 1));
        // The other project's board is its own.
        hub.board_edit("owner", create("q", "q's"), at()).unwrap();
        made("still by what changed");
        assert_eq!(writes(), (whole + 2, by_change + 2));
        // A failed write and a first one are whole without a word.
        assert_eq!(said().len(), 2);
    }
}
