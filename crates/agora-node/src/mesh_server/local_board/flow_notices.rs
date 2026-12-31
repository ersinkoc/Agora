//! t-17166: a flow's owed notices to agents on this node's own board, kept beside the store ([`FILE`]) so a node ending right after a
//! step's commit does not lose them.
//!
//! Never stored in `StoredFlow` (`#[serde(deny_unknown_fields)]`): an older release ignores this file and reads the store and the
//! monotonic `m-<n>` inbox messages unchanged. Written only when a step produces a notice (a step without one costs no filesystem I/O).
//!
//! Exactly-once across a restart:
//! - Before `write_flow_taken` commits, each notice is saved here with the SHA-256 of the post-commit `StoredFlow` and a unique `at_ms`.
//! - If the node ends before the commit (or an older release runs in between and moves the step on), [`restore`] sees that `flow_digest`
//!   is no longer in the store and drops the entry without sending it.
//! - On replay, `Mesh::flow_notice_once` skips the push if the inbox already holds `(kind="flow", body, at_ms)`, then `flush_inboxes()`
//!   persists the inbox before the entry is removed here.
//!
//! Best effort like [`super::pauses`]: a failed write or remove of this file is logged and retried on a later step.

use std::collections::BTreeSet;
use std::path::Path;

use agora_mesh::flow_drive::Notice;
use serde::{Deserialize, Serialize};

use super::flows::{self, FlowRuntime, StoredFlow};

/// The file's name, beside the board's store.
pub(super) const FILE: &str = "local-task-board-flow-notices.json";
/// Safety cap on the sidecar file size.
const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Maximum number of owed notices kept beside the store (oldest dropped first, matching `flow_stand::MAX_OWED`).
const MAX_OWED: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::mesh_server) struct OwedNotice {
    /// Unique key bound to `(flow_digest, to, index_in_step)`.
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

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    owed: Vec<OwedNotice>,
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

fn write_or_remove(store: &Path, owed: &[OwedNotice]) {
    let path = store.with_file_name(FILE);
    if owed.is_empty() {
        if let Err(e) = std::fs::remove_file(&path) {
            if e.kind() != std::io::ErrorKind::NotFound {
                crate::log_line!("flow: owed notices file could not be removed: {e}");
            }
        }
        return;
    }
    let file = File {
        owed: owed.to_vec(),
    };
    let Ok(bytes) = serde_json::to_vec(&file) else {
        return;
    };
    if let Err(e) = agora_platform::write_private_durable(&path, &bytes) {
        crate::log_line!("flow: owed notices could not be kept: {e}");
    }
}

/// Loads owed notices beside `store`, dropping any whose `flow_digest` is not in `stored` (uncommitted crash or older release ran in
/// between).
pub(super) fn restore(store: &Path, stored: &[StoredFlow]) -> Vec<OwedNotice> {
    let path = store.with_file_name(FILE);
    let raw = match agora_platform::read_small_regular_file_no_follow(&path, MAX_FILE_BYTES) {
        Ok(bytes) => match serde_json::from_slice::<File>(&bytes) {
            Ok(file) => file.owed,
            Err(_) => return Vec::new(),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(_) => return Vec::new(),
    };
    if raw.is_empty() {
        return Vec::new();
    }
    let live: BTreeSet<String> = stored
        .iter()
        .flat_map(StoredFlow::each_card)
        .filter_map(|flow| digest(&flow))
        .chain(stored.iter().filter_map(finished_digest))
        .collect();
    let before = raw.len();
    let kept: Vec<OwedNotice> = raw
        .into_iter()
        .filter(|n| live.contains(&n.flow_digest))
        .collect();
    if kept.len() != before {
        write_or_remove(store, &kept);
    }
    kept
}

/// Stages `notices` for `runtime` before `write_flow_taken` commits. Does no filesystem I/O when `notices` is empty.
pub(super) fn stage(
    store: &Path,
    held: &mut Vec<OwedNotice>,
    project: &str,
    runtime: &FlowRuntime,
    finished: Option<&StoredFlow>,
    notices: &[Notice],
    now_ms: u64,
) -> Vec<OwedNotice> {
    if notices.is_empty() {
        return Vec::new();
    }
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
        let key_src = format!("{flow_digest}\0{}\0{idx}", n.to.as_str());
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
    if held.len() > MAX_OWED {
        let drop_n = held.len() - MAX_OWED;
        held.drain(..drop_n);
    }
    write_or_remove(store, held);
    added
}

/// Removes entries by `id` (used both when a commit fails and after `flush_inboxes` persists delivered notices).
pub(super) fn remove_ids(store: &Path, held: &mut Vec<OwedNotice>, ids: &[String]) {
    if ids.is_empty() || held.is_empty() {
        return;
    }
    let drop_set: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
    let before = held.len();
    held.retain(|n| !drop_set.contains(n.id.as_str()));
    if held.len() != before {
        write_or_remove(store, held);
    }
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
        remove_ids(&path, &mut board.flow_notices, &[pending[0].id.clone()]);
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
    fn empty_notices_write_no_file_and_restore_keeps_only_live_step() {
        let dir = std::env::temp_dir().join(format!("agora-17166-notices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = dir.join("local-task-board.json");
        let sidecar = dir.join(FILE);

        // Limit 1: empty notices do not create the sidecar file.
        let mut held = Vec::new();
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

        // Limit 2: if an older release moved the flow on to rt2, rt1's entry is dropped on restore.
        let after_older = restore(&store, &[flows::store_one("p", &rt2)]);
        assert_eq!(after_older, added2);

        // Clearing the last entry removes the sidecar file.
        let mut held_now = after_older;
        remove_ids(&store, &mut held_now, &[added2[0].id.clone()]);
        assert!(held_now.is_empty());
        assert!(!sidecar.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
