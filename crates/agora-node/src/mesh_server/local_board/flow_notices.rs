//! t-17166: a flow's owed notices to agents on this node's own board, kept beside the store ([`FILE`]) so a node ending right after a
//! step's commit does not lose them.
//!
//! The original file keeps its strict format. A second file lists committed notice IDs.
//! A crash after the board commit but before the ID write is recovered by matching the
//! original post-step digest against the opening board. Older nodes know only that rule.
//! Replay uses the original recipient, body and time for inbox deduplication.
//! While a file is unreadable, new notices wait in memory and are retried on later passes.

use std::collections::BTreeSet;
use std::path::Path;

use agora_mesh::flow_drive::Notice;
use serde::{Deserialize, Serialize};

use super::flows::{self, FlowRuntime, StoredFlow};

/// The file's name, beside the board's store.
pub(super) const FILE: &str = "local-task-board-flow-notices.json";
/// Sibling file holding IDs of notices whose step committed, so an older node still reads [`FILE`] strictly.
pub(super) const COMMITTED_FILE: &str = "local-task-board-flow-notices-committed.json";
/// Safety cap on the sidecar file size.
const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Maximum number of owed notices kept beside the store (oldest dropped first, matching `flow_stand::MAX_OWED`).
const MAX_OWED: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::mesh_server) struct OwedNotice {
    /// Unique key bound to the step, recipient, index and time.
    pub(in crate::mesh_server) id: String,
    /// SHA-256 hex of the post-commit `StoredFlow` that owes this notice.
    pub(in crate::mesh_server) flow_digest: String,
    pub(in crate::mesh_server) to: String,
    pub(in crate::mesh_server) flow: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::mesh_server) task: Option<String>,
    pub(in crate::mesh_server) text: String,
    pub(in crate::mesh_server) at_ms: u64,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    owed: Vec<OwedNotice>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CommittedFile {
    ids: Vec<String>,
}

/// A transient read error defers both writes. A successfully read but
/// malformed file cannot be recovered by retrying the same bytes.
fn read_file<T: serde::de::DeserializeOwned + Default>(store: &Path, name: &str) -> Option<T> {
    let path = store.with_file_name(name);
    match agora_platform::read_small_regular_file_no_follow(&path, MAX_FILE_BYTES) {
        Ok(bytes) => Some(serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            crate::log_line!("flow: ignoring malformed {name}");
            T::default()
        })),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(T::default()),
        Err(e) => {
            crate::log_line!("flow: {name} could not be read: {e}");
            None
        }
    }
}

fn read_committed(store: &Path) -> Option<BTreeSet<String>> {
    let file: CommittedFile = read_file(store, COMMITTED_FILE)?;
    Some(file.ids.into_iter().collect())
}

fn write_or_remove_committed(store: &Path, ids: &BTreeSet<String>) -> bool {
    let path = store.with_file_name(COMMITTED_FILE);
    if ids.is_empty() {
        if let Err(e) = std::fs::remove_file(&path) {
            if e.kind() != std::io::ErrorKind::NotFound {
                crate::log_line!("flow: committed owed notice IDs could not be removed: {e}");
                return false;
            }
        }
        return true;
    }
    let file = CommittedFile {
        ids: ids.iter().cloned().collect(),
    };
    let Ok(bytes) = serde_json::to_vec(&file) else {
        return false;
    };
    if let Err(e) = agora_platform::write_private_durable(&path, &bytes) {
        crate::log_line!("flow: committed owed notice IDs could not be kept: {e}");
        return false;
    }
    true
}

/// Only committed rows are visible between board operations. A step stages
/// its rows under the board lock, then confirms, hides or removes them before unlock.
#[derive(Default)]
pub(super) struct Pending {
    rows: Vec<OwedNotice>,
    // Still part of the bounded file, but only a new opening snapshot can settle these.
    unsettled: BTreeSet<String>,
    // Match against the board as it was opened, even if a later step has run
    // by the time the unread file becomes available.
    unread: Option<BTreeSet<String>>,
    dirty: bool,
}

fn ids(rows: &[OwedNotice]) -> BTreeSet<String> {
    rows.iter().map(|n| n.id.clone()).collect()
}

fn trim(rows: &mut Vec<OwedNotice>) {
    rows.drain(..rows.len().saturating_sub(MAX_OWED));
}

impl Pending {
    pub(super) fn open(store: &Path, stored: &[StoredFlow]) -> Self {
        let live = stored
            .iter()
            .flat_map(StoredFlow::each_card)
            .filter_map(|flow| digest(&flow))
            .chain(stored.iter().filter_map(finished_digest))
            .collect();
        let mut pending = Self {
            unread: Some(live),
            ..Self::default()
        };
        pending.retry(store);
        pending
    }

    fn confirmed_ids(&self, rows: &[OwedNotice]) -> BTreeSet<String> {
        rows.iter()
            .filter(|n| !self.unsettled.contains(&n.id))
            .map(|n| n.id.clone())
            .collect()
    }

    fn retry(&mut self, store: &Path) {
        let Some(live) = &self.unread else {
            if self.dirty {
                self.save(store);
            }
            return;
        };
        let Some(File { owed: mut rows }) = read_file(store, FILE) else {
            return;
        };
        let Some(committed) = read_committed(store) else {
            return;
        };
        let before = rows.len();
        rows.retain(|n| {
            let keep = self.unsettled.contains(&n.id)
                || committed.contains(&n.id)
                || live.contains(&n.flow_digest);
            if !keep {
                crate::log_line!("flow: dropping notice {} of an uncommitted step", n.id);
            }
            keep
        });
        // A retry can see a successful main write whose marker write failed.
        // Do not append the same in-memory rows twice.
        let mut seen = ids(&rows);
        let mut changed = before != rows.len() || rows.len() > MAX_OWED;
        for n in &self.rows {
            if seen.insert(n.id.clone()) {
                rows.push(n.clone());
                changed = true;
            }
        }
        trim(&mut rows);
        if changed && !write_or_remove(store, &rows) {
            return;
        }
        // Promote rows proven by the opening snapshot before it advances.
        let kept = self.confirmed_ids(&rows);
        if kept != committed && !write_or_remove_committed(store, &kept) {
            return;
        }
        self.rows = rows;
        self.unread = None;
        self.dirty = false;
    }

    pub(super) fn pending(&mut self, store: &Path) -> Vec<OwedNotice> {
        self.retry(store);
        self.rows
            .iter()
            .filter(|n| !self.unsettled.contains(&n.id))
            .cloned()
            .collect()
    }

    fn save(&mut self, store: &Path) {
        // Never retire a marker until the new main file is on disk.
        self.dirty = self.unread.is_some()
            || !write_or_remove(store, &self.rows)
            || !write_or_remove_committed(store, &self.confirmed_ids(&self.rows));
    }

    pub(super) fn committed(&mut self, store: &Path) {
        // Stage already wrote the main file. A failed stage needs both
        // writes retried on the next pass, not just the marker update.
        if self.unread.is_none() && !self.dirty {
            self.dirty = !write_or_remove_committed(store, &self.confirmed_ids(&self.rows));
        }
    }

    pub(super) fn defer(&mut self, ids: &[String]) {
        self.unsettled.extend(ids.iter().cloned());
    }

    pub(super) fn remove(&mut self, store: &Path, drop_ids: &[String]) {
        let before = self.rows.len();
        self.rows
            .retain(|n| self.unsettled.contains(&n.id) || !drop_ids.contains(&n.id));
        if self.rows.len() != before {
            self.save(store);
        }
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let hash = ring::digest::digest(&ring::digest::SHA256, bytes);
    hash.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn digest(flow: &StoredFlow) -> Option<String> {
    let bytes = serde_json::to_vec(flow).ok()?;
    Some(sha256_hex(&bytes))
}

// Distinguish the whole post-step flow from a single card of a larger flow.
// In particular, B alone after A finishes must not match B in the old A+B.
fn finished_digest(flow: &StoredFlow) -> Option<String> {
    let bytes = serde_json::to_vec(&("finished", flow)).ok()?;
    Some(sha256_hex(&bytes))
}

fn write_or_remove(store: &Path, owed: &[OwedNotice]) -> bool {
    let path = store.with_file_name(FILE);
    if owed.is_empty() {
        if let Err(e) = std::fs::remove_file(&path) {
            if e.kind() != std::io::ErrorKind::NotFound {
                crate::log_line!("flow: owed notices file could not be removed: {e}");
                return false;
            }
        }
        return true;
    }
    let file = File {
        owed: owed.to_vec(),
    };
    let Ok(bytes) = serde_json::to_vec(&file) else {
        return false;
    };
    if let Err(e) = agora_platform::write_private_durable(&path, &bytes) {
        crate::log_line!("flow: owed notices could not be kept: {e}");
        return false;
    }
    true
}

/// Stage only the original file. The board decides the step under the same lock.
pub(super) fn stage(
    store: &Path,
    pending: &mut Pending,
    project: &str,
    runtime: &FlowRuntime,
    finished: Option<&StoredFlow>,
    notices: &[Notice],
    now_ms: u64,
) -> Vec<OwedNotice> {
    if notices.is_empty() {
        return Vec::new();
    }
    pending.retry(store);
    let held = &mut pending.rows;
    let bound = match finished {
        Some(flow) => finished_digest(flow),
        None => digest(&flows::store_one(project, runtime)),
    };
    let Some(flow_digest) = bound else {
        return Vec::new();
    };
    let mut next_ms = held
        .iter()
        .map(|n| n.at_ms.saturating_add(1))
        .fold(now_ms, u64::max);
    let mut added = Vec::with_capacity(notices.len());
    for (idx, n) in notices.iter().enumerate() {
        let key_src = format!("{flow_digest}\0{}\0{idx}\0{next_ms}", n.to.as_str());
        let id = sha256_hex(key_src.as_bytes());
        let entry = OwedNotice {
            id,
            flow_digest: flow_digest.clone(),
            to: n.to.as_str().to_string(),
            flow: n.flow.clone(),
            task: n.task.clone(),
            text: n.text.clone(),
            at_ms: next_ms,
        };
        next_ms = next_ms.saturating_add(1);
        added.push(entry);
    }
    held.extend(added.iter().cloned());
    trim(held);
    pending.dirty = pending.unread.is_some() || !write_or_remove(store, held);
    added
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_core::{AgentId, NodeId};

    fn flow(sha: u8, tasks_taken: u32) -> FlowRuntime {
        let mut rt = FlowRuntime::enabled([sha; 32]);
        rt.used.tasks_taken = tasks_taken;
        rt
    }

    fn notice(text: &str) -> Notice {
        Notice {
            to: AgentId::new("leader"),
            node: NodeId::new("n1"),
            flow: "f1".into(),
            task: Some("t-1".into()),
            text: text.into(),
        }
    }

    fn finish_one_of_two(committed: bool) {
        use super::super::LocalBoards;
        use agora_mesh::flow_runs::FlowRuns;
        let dir =
            std::env::temp_dir().join(format!("agora-18338-{}-{committed}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("local-task-boards.json");
        let mut board = LocalBoards::empty(path.clone(), "n", BTreeSet::from(["p".to_string()]));
        let free = flow(1, 2);
        let mut first = free.clone();
        first.task = Some("t-1".into());
        let mut second = free.clone();
        second.task = Some("t-2".into());
        let runs = FlowRuns::of_cards(first.clone(), &[second]).unwrap();
        board
            .flows
            .entry("p".into())
            .or_default()
            .insert(free.sha256, runs.clone());
        let pending =
            board.stage_flow_notices("p", &first, &free, &[notice("finished first")], 1000);
        assert_eq!(pending.len(), 1);
        if committed {
            let after = runs.step(&first, &free).unwrap();
            assert_eq!(after.cards(), 1);
            board.flows.get_mut("p").unwrap().insert(free.sha256, after);
        }
        let restored = restore(&path, &flows::store(&board.flows));
        board.clear_flow_notices(std::slice::from_ref(&pending[0].id));
        let _ = std::fs::remove_dir(&dir);
        if committed {
            assert_eq!(restored, pending);
        } else {
            assert!(restored.is_empty(), "notice before commit: {restored:?}");
        }
    }

    #[test]
    fn t18338_notice_after_commit_with_one_card_left() {
        finish_one_of_two(true);
    }

    #[test]
    fn t18338_no_notice_before_commit_with_two_cards() {
        finish_one_of_two(false);
    }

    #[test]
    fn t18437_committed_notice_survives_next_step_and_restart() {
        let (path, mut board) = fixture("commit");
        let first = send(&mut board, "first", 1);
        // No matching step remains. Even an old reader can decode the original file.
        let bytes = std::fs::read(path.with_file_name(FILE)).unwrap();
        let parsed: File = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(parsed.owed, std::slice::from_ref(&first));
        assert_eq!(restore(&path, &[]), std::slice::from_ref(&first));
        board.clear_flow_notices(&[first.id]);
        assert!(!path.with_file_name(COMMITTED_FILE).exists());
        assert!(!path.with_file_name(FILE).exists());
    }

    #[test]
    fn t18437_orphan_committed_file_removed_when_main_missing_or_empty() {
        let (path, _) = fixture("orphan");
        for empty in [false, true] {
            assert!(write_or_remove_committed(
                &path,
                &BTreeSet::from(["old".to_owned()])
            ));
            if empty {
                std::fs::write(path.with_file_name(FILE), br#"{"owed":[]}"#).unwrap();
            }
            assert!(restore(&path, &[]).is_empty());
            assert!(!path.with_file_name(COMMITTED_FILE).exists());
        }
    }

    fn restore(path: &Path, stored: &[StoredFlow]) -> Vec<OwedNotice> {
        let pending = Pending::open(path, stored);
        assert!(pending.unread.is_none());
        pending.rows
    }

    fn fixture(tag: &str) -> (std::path::PathBuf, super::super::LocalBoards) {
        let dir = std::env::temp_dir().join(format!("agora-18437-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("local-task-boards.json");
        for name in [FILE, COMMITTED_FILE] {
            let _ = std::fs::remove_file(dir.join(name));
        }
        let board =
            super::super::LocalBoards::empty(path.clone(), "n", BTreeSet::from(["p".to_string()]));
        (path, board)
    }

    fn send(board: &mut super::super::LocalBoards, text: &str, at: u64) -> OwedNotice {
        let free = flow(1, 0);
        let mut rt = free.clone();
        rt.task = Some("t-1".into());
        let staged = board.stage_flow_notices("p", &free, &rt, &[notice(text)], at);
        board.mark_flow_notices_committed();
        staged.into_iter().next().unwrap()
    }

    #[test]
    fn t18437_recover_unread_before_and_after_another_commit() {
        for file in [FILE, COMMITTED_FILE] {
            for during in [true, false] {
                let (path, mut board) = fixture(&format!("{file}-{during}"));
                let first = send(&mut board, "first", 1);
                let blocked = path.with_file_name(file);
                let saved = path.with_file_name("aside");
                std::fs::rename(&blocked, &saved).unwrap();
                std::fs::create_dir(&blocked).unwrap();
                board.flow_notices = Pending::open(&path, &[]);
                assert!(board.flow_notices.unread.is_some());
                let unblock = || {
                    std::fs::remove_dir(&blocked).unwrap();
                    std::fs::rename(&saved, &blocked).unwrap();
                };
                if !during {
                    unblock();
                }
                let next = send(&mut board, "next", 2);
                if during {
                    unblock();
                }
                let expected = vec![first, next];
                assert_eq!(board.pending_flow_notices(), expected);
                // No leader yet, and no further step to force a write.
                assert_eq!(restore(&path, &[]), expected, "{file} during={during}");
            }
        }
    }

    #[test]
    fn t18437_malformed_json_does_not_block_new_notices() {
        for file in [FILE, COMMITTED_FILE] {
            let (path, mut board) = fixture(&format!("malformed-{file}"));
            send(&mut board, "old", 1);
            std::fs::write(path.with_file_name(file), b"{").unwrap();
            board.flow_notices = Pending::open(&path, &[]);
            assert!(board.flow_notices.unread.is_none(), "{file}");
            let next = send(&mut board, "next", 2);
            assert_eq!(restore(&path, &[]), [next]);
        }
    }

    #[test]
    fn t18437_failed_overflow_write_preserves_previous_marks() {
        let (path, mut board) = fixture("overflow");
        let first = send(&mut board, "first", 1);
        let main = path.with_file_name(FILE);
        let saved = path.with_file_name("aside");
        std::fs::rename(&main, &saved).unwrap();
        std::fs::create_dir(&main).unwrap();
        let free = flow(1, 0);
        let mut rt = free.clone();
        rt.task = Some("t-1".into());
        let batch = (0..MAX_OWED).map(|_| notice("later")).collect::<Vec<_>>();
        let staged = board.stage_flow_notices("p", &free, &rt, &batch, 2);
        let ids: Vec<_> = staged.iter().map(|n| n.id.clone()).collect();
        board.mark_flow_notices_committed();
        let marks = read_committed(&path).unwrap();
        std::fs::remove_dir(&main).unwrap();
        std::fs::rename(&saved, &main).unwrap();
        assert_eq!(marks, BTreeSet::from([first.id]));
        assert_eq!(board.pending_flow_notices().len(), MAX_OWED);
        assert_eq!(read_committed(&path).unwrap(), ids.into_iter().collect());
        assert_eq!(restore(&path, &[]), staged);
    }

    #[test]
    fn t18437_failed_main_write_does_not_prune_committed_file() {
        let (path, mut board) = fixture("clear");
        let first = send(&mut board, "first", 1);
        let main = path.with_file_name(FILE);
        let saved = path.with_file_name("aside");
        std::fs::rename(&main, &saved).unwrap();
        std::fs::create_dir(&main).unwrap();
        board.clear_flow_notices(std::slice::from_ref(&first.id));
        assert!(read_committed(&path).unwrap().contains(&first.id));
        std::fs::remove_dir(&main).unwrap();
        std::fs::rename(&saved, &main).unwrap();
        assert!(board.pending_flow_notices().is_empty());
        assert!(!main.exists());
        assert!(!path.with_file_name(COMMITTED_FILE).exists());
    }

    #[test]
    fn t18872_frozen_board_keeps_an_unsettled_notice_through_another_delivery() {
        use agora_mesh::flow_runs::FlowRuns;

        for landed in [false, true] {
            let (path, mut board) = fixture(&format!("frozen-{landed}"));
            let delivered = send(&mut board, "earlier", 1);
            let before = flow(2, 0);
            let mut after = before.clone();
            after.task = Some("t-2".into());
            let staged = board.stage_flow_notices("p", &before, &after, &[notice("later")], 2);
            assert_eq!(staged.len(), 1);

            // Model both possible disk images when the writer cannot establish the outcome.
            // A second handle installs the image without updating the first handle's receipt.
            let mut disk = super::super::LocalBoards::empty(
                path.clone(),
                "n",
                BTreeSet::from(["p".to_string()]),
            );
            if landed {
                disk.flows.entry("p".into()).or_default().insert(
                    after.sha256,
                    FlowRuns::of_cards(after.clone(), &[]).unwrap(),
                );
            }
            disk.commit_rows(1, Vec::new()).unwrap();
            drop(disk);
            board.fail_store_write = true;
            assert!(board.commit_rows(1, Vec::new()).is_err());
            assert!(board.is_failed());
            board.forget_flow_notices_in_memory(std::slice::from_ref(&staged[0].id));
            assert_eq!(board.pending_flow_notices(), vec![delivered.clone()]);
            board.clear_flow_notices(std::slice::from_ref(&delivered.id));
            assert!(board.pending_flow_notices().is_empty());
            drop(board);

            let stored: super::super::Stored =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let expected = if landed { staged } else { Vec::new() };
            assert_eq!(restore(&path, &stored.flows), expected, "landed={landed}");
        }
    }

    #[test]
    fn t18872_delivery_between_unsettled_notices_never_confirms_either() {
        let (path, mut board) = fixture("between");
        let first = send(&mut board, "deliver first", 1);
        let last = send(&mut board, "deliver last", 2);
        let stage = |board: &mut super::super::LocalBoards, sha, at| {
            let before = flow(sha, 0);
            let mut after = before.clone();
            after.task = Some("t-2".into());
            let rows = board.stage_flow_notices("p", &before, &after, &[notice("held")], at);
            board.forget_flow_notices_in_memory(std::slice::from_ref(&rows[0].id));
            (flows::store_one("p", &after), rows[0].clone())
        };
        let (landed, owed) = stage(&mut board, 2, 3);
        board.clear_flow_notices(&[first.id]);
        let _ = stage(&mut board, 3, 4);
        assert_eq!(board.pending_flow_notices(), vec![last.clone()]);
        board.clear_flow_notices(&[last.id]);
        assert!(board.pending_flow_notices().is_empty());
        assert!(read_committed(&path).unwrap().is_empty());
        assert_eq!(restore(&path, &[landed]), vec![owed]);
    }

    #[test]
    fn t18437_digest_proven_notice_promoted_on_restore() {
        let (path, mut board) = fixture("promote");
        let free = flow(1, 0);
        let mut rt = free.clone();
        rt.task = Some("t-1".into());
        let stored = [flows::store_one("p", &rt)];
        let staged = board.stage_flow_notices("p", &free, &rt, &[notice("A")], 1);
        // Crash after the board write, before the marker. At the second restart the flow has advanced.
        assert_eq!(restore(&path, &stored), staged);
        assert_eq!(restore(&path, &[]), staged);
        let second = board.stage_flow_notices("p", &free, &rt, &[notice("A")], 2);
        assert_ne!(staged[0].id, second[0].id);
        assert_eq!(restore(&path, &[]), staged, "uncommitted second step");
    }

    #[test]
    fn empty_notices_write_no_file_and_restore_keeps_only_live_step() {
        let dir = std::env::temp_dir().join(format!("agora-17166-notices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = dir.join("local-task-board.json");
        let sidecar = dir.join(FILE);

        // Limit 1: empty notices do not create the sidecar file.
        let mut held = Pending::default();
        let rt1 = flow(1, 1);
        assert!(stage(&store, &mut held, "p", &rt1, None, &[], 1_000).is_empty());
        assert!(!sidecar.exists());

        // Stage for committed step rt1, and simulate a restart where rt1 IS still stored.
        let added1 = stage(
            &store,
            &mut held,
            "p",
            &rt1,
            None,
            &[notice("hello")],
            1_000,
        );
        assert_eq!(added1.len(), 1);
        assert!(sidecar.exists());
        let restored = restore(&store, &[flows::store_one("p", &rt1)]);
        assert_eq!(restored, added1);

        // Limit 3: same text on a later step gets a distinct id and at_ms.
        let rt2 = flow(1, 2);
        let added2 = stage(
            &store,
            &mut held,
            "p",
            &rt2,
            None,
            &[notice("hello")],
            1_000,
        );
        assert_eq!(added2.len(), 1);
        assert_ne!(added1[0].id, added2[0].id);
        assert_ne!(added1[0].at_ms, added2[0].at_ms);

        std::fs::remove_file(dir.join(COMMITTED_FILE)).unwrap();
        // Limit 2: if an older release moved the flow on to rt2, rt1's entry is dropped on restore.
        let after_older = restore(&store, &[flows::store_one("p", &rt2)]);
        assert_eq!(after_older, added2);

        // Clearing the last entry removes the sidecar file.
        let mut held_now = Pending::open(&store, &[]);
        held_now.remove(&store, std::slice::from_ref(&added2[0].id));
        assert!(held_now.rows.is_empty());
        assert!(!sidecar.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
