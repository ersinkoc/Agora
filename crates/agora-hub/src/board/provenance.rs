//! ADR-0155 (t-2931 slice 3d-1): a shared board's review provenance in the hub's stored board: the task a review task reviews
//! (`reviews`), every agent that held a task (`holders`) and, for a review task, the reviewed task's holders when the link was made
//! (`authors`). A hub restart that forgot them would let a former holder review. Stored as the node's own board stores them
//! (`{"agents": [...], "overflow": bool}`); an older hub ignores the keys. A value that is not one this hub writes refuses the board,
//! as a damaged task does: a dropped holder list would let a holder review.

use agora_core::{AgentId, TaskId};
use agora_mesh::broker::{Holders, MAX_TASK_HOLDERS};
use serde_json::{json, Value};

/// The stored board's key that says it keeps provenance (agora-ac's F1 on 3d-1). A board stored before it forgot who held its
/// cards: each is then taken as held by unknown agents (nobody may review it), as a node takes a version 1 store's cards.
pub(crate) const MARKER: &str = "provenance";

/// Whether `stored` (a whole stored board) keeps provenance.
pub(crate) fn marked(stored: &Value) -> bool {
    stored.get(MARKER).and_then(Value::as_u64) == Some(1)
}

/// A board stored before provenance, as it is merged: each task's holders unknown, the board marked.
pub(crate) fn close_unmarked(stored: &mut Value) {
    if marked(stored) {
        return;
    }
    if let Some(tasks) = stored["tasks"].as_array_mut() {
        for task in tasks {
            task["holders"] = json!({"agents": [], "overflow": true});
        }
    }
    stored[MARKER] = json!(1);
}

/// A hub-wide agent id (`node/agent`) as the board keeps them.
pub(crate) fn qualified(id: &str) -> bool {
    id.split_once('/').is_some_and(|(node, agent)| {
        !node.is_empty()
            && crate::projection::plain_agent_id(agent)
            && !node.chars().any(char::is_control)
    })
}

/// `holders` as stored, or `None` when it holds nobody and did not overflow.
pub(crate) fn holders_json(holders: &Holders) -> Option<Value> {
    let agents: Vec<&str> = holders.agents().map(AgentId::as_str).collect();
    (!agents.is_empty() || holders.overflow())
        .then(|| json!({"agents": agents, "overflow": holders.overflow()}))
}

/// The holders a stored task keeps under `key`: nobody when the key is absent (a board an older hub stored), `None` when the value is
/// not one this hub writes.
pub(crate) fn holders_of(task: &Value, key: &str) -> Option<Holders> {
    let Some(value) = task.get(key).filter(|v| !v.is_null()) else {
        return Some(Holders::default());
    };
    let agents = value["agents"].as_array()?;
    let overflow = value["overflow"].as_bool()?;
    if agents.len() > MAX_TASK_HOLDERS {
        return None;
    }
    let ids = agents
        .iter()
        .map(|a| a.as_str().filter(|id| qualified(id)).map(AgentId::new))
        .collect::<Option<Vec<_>>>()?;
    let count = ids.len();
    let holders = Holders::new(ids, overflow);
    // The same agent twice is not a list this hub wrote.
    (holders.agents().count() == count).then_some(holders)
}

/// The task a stored task reviews: none when absent, `None` when the value is not a task id.
pub(crate) fn reviews_of(task: &Value) -> Option<Option<TaskId>> {
    match task.get("reviews") {
        None | Some(Value::Null) => Some(None),
        Some(v) => {
            let id = v.as_str()?;
            super::promotion::task_number(id)?;
            Some(Some(TaskId::new(id)))
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn holders_and_links_come_back_as_stored_and_a_damaged_value_is_refused() {
        let held = Holders::new([AgentId::new("n1/a"), AgentId::new("n2/b")], false);
        let task = json!({"holders": holders_json(&held).unwrap(), "authors": holders_json(&Holders::new([], true)).unwrap(),
                          "reviews": "t-4"});
        assert_eq!(holders_of(&task, "holders"), Some(held));
        assert_eq!(holders_of(&task, "authors"), Some(Holders::new([], true)));
        assert_eq!(reviews_of(&task), Some(Some(TaskId::new("t-4"))));
        assert!(holders_json(&Holders::default()).is_none());
        // An older hub's task: no link, nobody held it.
        assert_eq!(holders_of(&json!({}), "holders"), Some(Holders::default()));
        assert_eq!(reviews_of(&json!({})), Some(None));
        for bad in [
            json!({"holders": {"agents": ["a"], "overflow": false}}),
            json!({"holders": {"agents": ["n1/a", "n1/a"], "overflow": false}}),
            json!({"holders": {"agents": ["n1/a\u{7}"], "overflow": false}}),
            json!({"holders": {"agents": [], "overflow": "no"}}),
            json!({"holders": ["n1/a"]}),
        ] {
            assert!(holders_of(&bad, "holders").is_none(), "{bad}");
        }
        assert!(reviews_of(&json!({"reviews": "four"})).is_none());
        assert!(reviews_of(&json!({"reviews": 4})).is_none());
    }
}
