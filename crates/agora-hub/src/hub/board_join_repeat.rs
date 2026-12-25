//! Durable old-to-new IDs for ordinary board joins. The hub stores this setting in the same
//! transaction as the board snapshot and events, so a lost answer can be repeated safely.

use std::collections::{BTreeMap, BTreeSet};

use agora_protocol::v1::{event::Body, BoardJoinResult};
use serde_json::{json, Value};

use crate::store::{EventStore, StoreError};

const VERSION: u64 = 1;
const MAX_ENTRIES: usize = 4096;
const KEEP_MS: u64 = 60 * 24 * 60 * 60 * 1000;

#[derive(Clone)]
struct Mapping {
    shared_id: String,
    last_at_ms: u64,
}

#[derive(Default)]
pub(super) struct RepeatMap {
    entries: BTreeMap<String, Mapping>,
}

fn invalid() -> StoreError {
    StoreError("invalid ordinary board join map".into())
}

fn task_id(id: &str) -> bool {
    id.len() <= 128
        && id.strip_prefix("t-").is_some_and(|number| {
            !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
        })
}

impl RepeatMap {
    /// The caller obtains `node` from the authenticated connection and chooses `project` from
    /// its own shared-project record. Neither value comes from a BoardJoinResult field.
    pub(super) fn key(node: &str, project: &str) -> String {
        format!("board_join_repeat.{}:{node}{project}", node.len())
    }

    pub(super) fn read(
        store: &dyn EventStore,
        node: &str,
        project: &str,
        now_ms: u64,
    ) -> Result<Self, StoreError> {
        let Some(bytes) = store.setting(&Self::key(node, project))? else {
            return Ok(Self::default());
        };
        Self::decode(&bytes, now_ms)
    }

    fn decode(bytes: &[u8], now_ms: u64) -> Result<Self, StoreError> {
        let value: Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        let object = value.as_object().ok_or_else(invalid)?;
        if object.len() != 2 || object.get("version").and_then(Value::as_u64) != Some(VERSION) {
            return Err(invalid());
        }
        let rows = object
            .get("entries")
            .and_then(Value::as_object)
            .ok_or_else(invalid)?;
        if rows.len() > MAX_ENTRIES {
            return Err(invalid());
        }
        let mut entries = BTreeMap::new();
        for (old, value) in rows {
            let pair = value.as_array().ok_or_else(invalid)?;
            if pair.len() != 2 || !task_id(old) {
                return Err(invalid());
            }
            let shared_id = pair[0].as_str().ok_or_else(invalid)?;
            let last_at_ms = pair[1].as_u64().ok_or_else(invalid)?;
            if !task_id(shared_id) || last_at_ms == 0 {
                return Err(invalid());
            }
            if now_ms.saturating_sub(last_at_ms) < KEEP_MS {
                entries.insert(
                    old.clone(),
                    Mapping {
                        shared_id: shared_id.to_owned(),
                        last_at_ms,
                    },
                );
            }
        }
        Ok(Self { entries })
    }

    pub(super) fn known(&self) -> BTreeMap<String, String> {
        self.entries
            .iter()
            .map(|(old, mapping)| (old.clone(), mapping.shared_id.clone()))
            .collect()
    }

    /// Refuse a whole answer before creating any card if every new source ID could not fit.
    /// Existing entries are never dropped to make room.
    pub(super) fn has_room(&self, work: &BoardJoinResult) -> bool {
        let all: BTreeSet<_> = work
            .tasks
            .iter()
            .map(|task| task.task_id.as_str())
            .collect();
        if all.len() != work.tasks.len() || all.iter().any(|id| !task_id(id)) {
            return false;
        }
        let incoming: BTreeSet<_> = all
            .into_iter()
            .filter(|id| !self.entries.contains_key(*id))
            .collect();
        self.entries.len().saturating_add(incoming.len()) <= MAX_ENTRIES
    }

    /// Record the cards actually accepted by the board. A repeat refreshes the 60-day window,
    /// including when its shared card has since changed or been removed by a person.
    pub(super) fn accepted(
        &mut self,
        node: &str,
        project: &str,
        work: &BoardJoinResult,
        events: &[Body],
        now_ms: u64,
    ) {
        for task in &work.tasks {
            if let Some(mapping) = self.entries.get_mut(&task.task_id) {
                mapping.last_at_ms = now_ms.max(1);
            }
        }
        for event in events {
            if let Body::LegacyTaskRetired(retired) = event {
                if retired.source_node_id == node
                    && retired.project_id == project
                    && task_id(&retired.source_task_id)
                    && task_id(&retired.shared_task_id)
                {
                    self.entries
                        .entry(retired.source_task_id.clone())
                        .or_insert_with(|| Mapping {
                            shared_id: retired.shared_task_id.clone(),
                            last_at_ms: now_ms.max(1),
                        });
                }
            }
        }
    }

    pub(super) fn bytes(&self) -> Result<Vec<u8>, StoreError> {
        let entries: BTreeMap<_, _> = self
            .entries
            .iter()
            .map(|(old, mapping)| {
                (
                    old.as_str(),
                    (mapping.shared_id.as_str(), mapping.last_at_ms),
                )
            })
            .collect();
        serde_json::to_vec(&json!({"version": VERSION, "entries": entries})).map_err(|_| invalid())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::{BoardJoinTask, LegacyTaskRetired};

    #[test]
    fn accepted_ids_survive_a_repeat_and_expire_only_after_the_retention_window() {
        let work = BoardJoinResult {
            tasks: vec![BoardJoinTask {
                task_id: "t-1".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut map = RepeatMap::default();
        assert!(map.has_room(&work));
        map.accepted(
            "n",
            "p",
            &work,
            &[Body::LegacyTaskRetired(LegacyTaskRetired {
                project_id: "p".into(),
                source_node_id: "n".into(),
                source_task_id: "t-1".into(),
                shared_task_id: "t-9".into(),
            })],
            1000,
        );
        let mut loaded = RepeatMap::decode(&map.bytes().unwrap(), 1001).unwrap();
        assert_eq!(loaded.known()["t-1"], "t-9");
        loaded.accepted("n", "p", &work, &[], 2000);
        assert_eq!(
            RepeatMap::decode(&loaded.bytes().unwrap(), 2000 + KEEP_MS - 1)
                .unwrap()
                .known()["t-1"],
            "t-9"
        );
        assert!(RepeatMap::decode(&loaded.bytes().unwrap(), 2000 + KEEP_MS)
            .unwrap()
            .known()
            .is_empty());
    }

    #[test]
    fn a_full_map_refuses_a_new_id_without_evicting_an_old_one() {
        let mut map = RepeatMap::default();
        for i in 1..=MAX_ENTRIES {
            map.entries.insert(
                format!("t-{i}"),
                Mapping {
                    shared_id: format!("t-{i}"),
                    last_at_ms: 1000,
                },
            );
        }
        let work = BoardJoinResult {
            tasks: vec![BoardJoinTask {
                task_id: format!("t-{}", MAX_ENTRIES + 1),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(!map.has_room(&work));
        assert_eq!(map.entries.len(), MAX_ENTRIES);
        assert!(map.has_room(&BoardJoinResult {
            tasks: vec![BoardJoinTask {
                task_id: "t-1".into(),
                ..Default::default()
            }],
            ..Default::default()
        }));
        assert!(!map.has_room(&BoardJoinResult {
            tasks: vec![
                BoardJoinTask {
                    task_id: "t-1".into(),
                    ..Default::default()
                },
                BoardJoinTask {
                    task_id: "t-1".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }));
    }

    #[test]
    fn an_unknown_or_damaged_map_is_refused_whole() {
        for bytes in [
            br#"{"version":2,"entries":{}}"#.as_slice(),
            br#"{"version":1,"entries":{"t-1":["t-9",0]}}"#,
            br#"{"version":1,"entries":{"t-1":["bad",1000]}}"#,
            b"not json",
        ] {
            assert!(RepeatMap::decode(bytes, 1001).is_err());
        }
    }
}
