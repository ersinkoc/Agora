//! t-17238: shared-board flows' owed notices to leaders/agents, kept in the hub's existing `settings` KV table under [`KEY`] in the
//! same SQLite transaction as `store_board`. Each commit with a new notice rewrites the full envelope (bounded by [`MAX_OWED`] = 256).
//!
//! No new table, no schema or migration change: an older hub ignores [`KEY`] cleanly, and standby hubs receive it automatically via
//! `settings` replication.
//!
//! Identity: every row gets a monotonic `id: u64` from `Envelope::next_id`, persisted in the same row/transaction and never reused even
//! when the queue empties, cap 256 drops oldest rows, or the hub restarts. `Owed::id` and `Owed::superseded_ids` carry exact ids through
//! `Standing::posts` so ACK removes only its own id and the concrete earlier ids coalesced into it.
//!
//! Delivery is **at-least-once** across a hub restart or standby takeover: a `MeshPost` carries no client id. Never log notice text here.

use std::collections::BTreeSet;

use agora_mesh::flow_drive::Notice;
use agora_mesh::flow_stand::{Owed, OWED_MS};
use serde_json::{json, Value};

use crate::store::{EventStore, SqliteStore};

/// Key in the hub's existing `settings` table.
pub(super) const KEY: &str = "flow.owed_notices";
/// Maximum owed notices persisted hub-wide (oldest dropped first, matching `flow_stand::MAX_OWED`).
pub(super) const MAX_OWED: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Envelope {
    pub(super) next_id: u64,
    pub(super) rows: Vec<StoredOwed>,
}

impl Default for Envelope {
    fn default() -> Self {
        Self {
            next_id: 1,
            rows: Vec::new(),
        }
    }
}

#[derive(Default)]
pub(super) struct OwedMirror {
    pub(super) loaded: bool,
    pub(super) read_err_logged: bool,
    pub(super) next_id: u64,
    pub(super) list: Vec<StoredOwed>,
    /// Loaded rows whose project board is not yet in memory (unverified); kept in `list` and deferred until the board loads.
    pub(super) deferred: Vec<StoredOwed>,
}

impl OwedMirror {
    /// Builds the next envelope without mutating `self` (applied only after `store_board` succeeds).
    /// Returns `None` if `notices` is empty or if `u64` ids are exhausted (never wraps or reuses an id).
    pub(super) fn prepare_commit(
        &self,
        project: &str,
        flow_sha256: [u8; 32],
        notices: &[Notice],
        is_leader: impl Fn(&Notice) -> bool,
        now_ms: u64,
    ) -> Option<PreparedCommit> {
        if notices.is_empty() {
            return None;
        }
        let sha = hex32(&flow_sha256);
        let mut next_id = self.next_id.max(1);
        let mut added = Vec::with_capacity(notices.len());
        for n in notices {
            let id = next_id;
            next_id = next_id.checked_add(1)?;
            added.push(StoredOwed {
                id,
                project: project.to_string(),
                flow_sha256: sha.clone(),
                to: n.to.as_str().to_string(),
                node: n.node.as_str().to_string(),
                flow: n.flow.clone(),
                task: n.task.clone(),
                text: n.text.clone(),
                to_leader: is_leader(n),
                at_ms: now_ms,
            });
        }
        let mut rows = Vec::with_capacity(self.list.len() + added.len());
        rows.extend(self.list.iter().cloned());
        rows.extend(added.iter().cloned());
        let dropped = rows.len().saturating_sub(MAX_OWED);
        if dropped > 0 {
            rows.drain(..dropped);
        }
        let bytes = encode_envelope(next_id, &rows)?;
        Some(PreparedCommit {
            next_id,
            rows,
            added,
            dropped,
            setting: (KEY.to_string(), bytes),
        })
    }

    pub(super) fn apply_commit(&mut self, committed: PreparedCommit) {
        self.next_id = committed.next_id;
        self.list = committed.rows;
        if committed.dropped > 0 {
            let kept_ids: BTreeSet<u64> = self.list.iter().map(|r| r.id).collect();
            self.deferred.retain(|r| kept_ids.contains(&r.id));
            crate::log_line!(
                "flow: owed notices cap ({MAX_OWED}) reached; dropped {} oldest row(s)",
                committed.dropped
            );
        }
    }
}

pub(super) struct PreparedCommit {
    next_id: u64,
    rows: Vec<StoredOwed>,
    pub(super) added: Vec<StoredOwed>,
    pub(super) dropped: usize,
    pub(super) setting: (String, Vec<u8>),
}

pub(super) enum LoadOutcome {
    Loaded(Envelope),
    ReadError,
    Corrupt,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct StoredOwed {
    pub(super) id: u64,
    pub(super) project: String,
    /// Lowercase hex SHA-256 of the flow that produced this notice (used to drop entries when the flow is replaced or deleted on start).
    pub(super) flow_sha256: String,
    pub(super) to: String,
    pub(super) node: String,
    pub(super) flow: String,
    pub(super) task: Option<String>,
    pub(super) text: String,
    pub(super) to_leader: bool,
    pub(super) at_ms: u64,
}

impl StoredOwed {
    pub(super) fn to_owed(&self) -> Owed {
        let mut owed = Owed::new(
            Notice {
                to: agora_core::AgentId::new(&self.to),
                node: agora_core::NodeId::new(&self.node),
                flow: self.flow.clone(),
                task: self.task.clone(),
                text: self.text.clone(),
            },
            self.at_ms,
        );
        owed.project = self.project.clone();
        owed.to_leader = self.to_leader;
        owed.id = Some(self.id);
        owed
    }

    fn to_json(&self) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("id".into(), json!(self.id));
        map.insert("project".into(), json!(self.project));
        map.insert("flow_sha256".into(), json!(self.flow_sha256));
        map.insert("to".into(), json!(self.to));
        map.insert("node".into(), json!(self.node));
        map.insert("flow".into(), json!(self.flow));
        if let Some(task) = &self.task {
            map.insert("task".into(), json!(task));
        }
        map.insert("text".into(), json!(self.text));
        map.insert("to_leader".into(), json!(self.to_leader));
        map.insert("at_ms".into(), json!(self.at_ms));
        Value::Object(map)
    }

    fn from_json(v: &Value) -> Option<Self> {
        let obj = v.as_object()?;
        let task = match obj.get("task") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => return None,
        };
        let to_leader = match obj.get("to_leader") {
            None => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => return None,
        };
        Some(Self {
            id: obj.get("id")?.as_u64()?,
            project: obj.get("project")?.as_str()?.to_string(),
            flow_sha256: obj.get("flow_sha256")?.as_str()?.to_string(),
            to: obj.get("to")?.as_str()?.to_string(),
            node: obj.get("node")?.as_str()?.to_string(),
            flow: obj.get("flow")?.as_str()?.to_string(),
            task,
            text: obj.get("text")?.as_str()?.to_string(),
            to_leader,
            at_ms: obj.get("at_ms")?.as_u64()?,
        })
    }
}

fn encode_envelope(next_id: u64, rows: &[StoredOwed]) -> Option<Vec<u8>> {
    let val = json!({
        "next_id": next_id.max(1),
        "rows": rows.iter().map(StoredOwed::to_json).collect::<Vec<_>>(),
    });
    serde_json::to_vec(&val).ok()
}

pub(super) fn hex32(bytes: &[u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn parse_setting(bytes: &[u8]) -> LoadOutcome {
    let val = match serde_json::from_slice::<Value>(bytes) {
        Ok(val) => val,
        Err(e) => {
            // Log only structural error details so corrupt notice text never leaks into logs.
            crate::log_line!(
                "flow: owed notices setting is corrupt ({:?} at {}:{}); starting empty",
                e.classify(),
                e.line(),
                e.column()
            );
            return LoadOutcome::Corrupt;
        }
    };
    let parsed = (|| {
        let obj = val.as_object()?;
        let next_id = obj.get("next_id")?.as_u64()?;
        let rows = match obj.get("rows") {
            None => Vec::new(),
            Some(Value::Array(items)) => items
                .iter()
                .map(StoredOwed::from_json)
                .collect::<Option<Vec<_>>>()?,
            Some(_) => return None,
        };
        let max_seen = rows.iter().map(|r| r.id).max().unwrap_or(0);
        let next_id = next_id.max(max_seen.checked_add(1)?).max(1);
        Some(Envelope { next_id, rows })
    })();
    match parsed {
        Some(env) => LoadOutcome::Loaded(env),
        None => {
            crate::log_line!("flow: owed notices setting has invalid shape; starting empty");
            LoadOutcome::Corrupt
        }
    }
}

pub(super) fn load(store: &SqliteStore, read_err_logged: &mut bool) -> LoadOutcome {
    match store.setting(KEY) {
        Ok(None) => {
            *read_err_logged = false;
            LoadOutcome::Loaded(Envelope::default())
        }
        Ok(Some(bytes)) => {
            *read_err_logged = false;
            parse_setting(&bytes)
        }
        Err(e) => {
            if !*read_err_logged {
                *read_err_logged = true;
                crate::log_line!("flow: owed notices setting could not be read: {e}");
            }
            LoadOutcome::ReadError
        }
    }
}

pub(super) fn save(store: &SqliteStore, next_id: u64, list: &[StoredOwed]) {
    // Always keep the envelope row so `next_id` never resets or gets reused after the queue empties.
    let Some(bytes) = encode_envelope(next_id, list) else {
        return;
    };
    if let Err(e) = store.set_setting(KEY, &bytes) {
        crate::log_line!("flow: owed notices setting could not be saved: {e}");
    }
}

pub(super) fn prune_expired(list: &mut Vec<StoredOwed>, now_ms: u64) -> bool {
    let before = list.len();
    list.retain(|s| now_ms.saturating_sub(s.at_ms) < OWED_MS);
    list.len() != before
}

/// Removes only the exact ids carried by `done` (`Owed::id` and `Owed::superseded_ids`).
pub(super) fn remove_ids(list: &mut Vec<StoredOwed>, done: &[Owed]) -> bool {
    let ids: BTreeSet<u64> = done.iter().flat_map(Owed::acked_ids).collect();
    if ids.is_empty() {
        return false;
    }
    let before = list.len();
    list.retain(|s| !ids.contains(&s.id));
    list.len() != before
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn notice(task: Option<&str>, text: &str) -> Notice {
        Notice {
            to: agora_core::AgentId::new("a"),
            node: agora_core::NodeId::new("n1"),
            flow: "f".into(),
            task: task.map(str::to_string),
            text: text.into(),
        }
    }

    #[test]
    fn empty_notices_write_nothing_and_cap_drops_oldest_with_count() {
        let mut mirror = OwedMirror {
            loaded: true,
            next_id: 1,
            ..Default::default()
        };
        assert!(mirror
            .prepare_commit("p", [1; 32], &[], |_| true, 10)
            .is_none());

        let many: Vec<Notice> = (0..(MAX_OWED + 5))
            .map(|i| notice(Some("t-1"), &format!("m{i}")))
            .collect();
        let prep = mirror
            .prepare_commit("p", [1; 32], &many, |_| true, 10)
            .unwrap();
        assert_eq!(prep.dropped, 5);
        assert_eq!(prep.rows.len(), MAX_OWED);
        assert_eq!(prep.rows[0].text, "m5");
        assert_eq!(prep.rows[0].id, 6);
        assert_eq!(prep.rows[MAX_OWED - 1].id, (MAX_OWED + 5) as u64);
        assert_eq!(prep.next_id, (MAX_OWED + 6) as u64);
        mirror.apply_commit(prep);

        // Next id never resets even if all rows are removed.
        mirror.list.clear();
        let next = mirror
            .prepare_commit("p", [1; 32], &[notice(None, "after")], |_| true, 20)
            .unwrap();
        assert_eq!(next.added[0].id, (MAX_OWED + 6) as u64);
    }

    #[test]
    fn remove_ids_handles_aba_unsent_and_task_none_distinctly() {
        let mirror = OwedMirror {
            loaded: true,
            next_id: 1,
            ..Default::default()
        };
        let prep = mirror
            .prepare_commit(
                "p",
                [2; 32],
                &[
                    notice(Some("t-1"), "A"),
                    notice(Some("t-1"), "B"),
                    notice(Some("t-1"), "A"),
                    notice(Some("t-1"), "A"), // unsent newer copy
                ],
                |_| true,
                20,
            )
            .unwrap();
        let mut list = prep.rows.clone();
        // Simulate Standing::posts coalescing ids 1, 2 into id 3 while leaving id 4 unsent.
        let mut acked = list[2].to_owed();
        acked.superseded_ids = vec![list[0].id, list[1].id];
        assert!(remove_ids(&mut list, &[acked]));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, 4);

        // task: None same-text notices stay independent.
        let mut none_list = vec![
            StoredOwed {
                id: 10,
                task: None,
                ..list[0].clone()
            },
            StoredOwed {
                id: 11,
                task: None,
                ..list[0].clone()
            },
        ];
        let first_none = none_list[0].to_owed();
        assert!(remove_ids(&mut none_list, &[first_none]));
        assert_eq!(none_list.len(), 1);
        assert_eq!(none_list[0].id, 11);
    }

    #[test]
    fn remove_ids_ignores_stale_id_and_rerouted_leader_still_matches() {
        let mirror = OwedMirror {
            loaded: true,
            next_id: 10,
            ..Default::default()
        };
        let prep = mirror
            .prepare_commit("p", [3; 32], &[notice(Some("t-1"), "msg")], |_| true, 30)
            .unwrap();
        let mut list = prep.rows;
        let mut stale = list[0].to_owed();
        stale.id = Some(9);
        assert!(!remove_ids(&mut list, &[stale]));
        assert_eq!(list.len(), 1);

        let mut rerouted = list[0].to_owed();
        rerouted.notice.to = agora_core::AgentId::new("new-leader");
        rerouted.notice.node = agora_core::NodeId::new("n2");
        assert!(remove_ids(&mut list, &[rerouted]));
        assert!(list.is_empty());
    }

    #[test]
    fn prune_expired_drops_only_aged_rows() {
        let mirror = OwedMirror {
            loaded: true,
            next_id: 1,
            ..Default::default()
        };
        let mut list = mirror
            .prepare_commit("p", [4; 32], &[notice(None, "old")], |_| true, 1_000)
            .unwrap()
            .rows;
        list.push(StoredOwed {
            id: 2,
            at_ms: 1_000 + OWED_MS,
            ..list[0].clone()
        });
        assert!(prune_expired(&mut list, 1_000 + OWED_MS));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, 2);
    }

    #[test]
    fn parse_setting_distinguishes_corrupt_json() {
        assert!(matches!(parse_setting(b"{not-json"), LoadOutcome::Corrupt));
        assert!(matches!(
            parse_setting(br#"{"next_id":"SECRET","rows":[]}"#),
            LoadOutcome::Corrupt
        ));
        assert!(matches!(
            parse_setting(br#"{"next_id":7,"rows":[]}"#),
            LoadOutcome::Loaded(env) if env.next_id == 7 && env.rows.is_empty()
        ));
    }

    #[test]
    fn id_exhaustion_refuses_wrap_and_apply_commit_prunes_evicted_deferred() {
        let mirror = OwedMirror {
            loaded: true,
            next_id: u64::MAX,
            ..Default::default()
        };
        assert!(mirror
            .prepare_commit("p", [5; 32], &[notice(None, "max")], |_| true, 10)
            .is_none());

        let mut capped = OwedMirror {
            loaded: true,
            next_id: 1,
            ..Default::default()
        };
        let first = capped
            .prepare_commit("ghost", [6; 32], &[notice(None, "evict")], |_| true, 10)
            .unwrap();
        let evicted = first.added[0].clone();
        capped.apply_commit(first);
        capped.deferred.push(evicted);
        let fill: Vec<Notice> = (0..MAX_OWED)
            .map(|i| notice(Some("t-1"), &format!("f{i}")))
            .collect();
        let second = capped
            .prepare_commit("p", [6; 32], &fill, |_| true, 20)
            .unwrap();
        capped.apply_commit(second);
        assert!(
            capped.deferred.is_empty(),
            "cap-evicted deferred row must be removed"
        );
    }
}
