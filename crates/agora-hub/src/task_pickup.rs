//! ADR-0131 (with Amendment A): an idle agent's automatic pickup. The owner's per-project settings (on or off, and the allow-list of
//! node ids and agent kinds) kept in the hub's settings store, unsigned since a node keeps its own opt-in; the limits on requests; and
//! the outcome row each run's latest request leaves (its sequence and result), keyed by the project, the node of the link and the run,
//! so a node speaks only for its own runs.

use std::collections::BTreeMap;

use agora_protocol::v1;
use prost::Message;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::store::{EventStore, SqliteStore, StoreError};

const SETTINGS_PREFIX: &str = "task_pickup.settings.";
const OUTCOME_PREFIX: &str = "task_pickup.outcome.";
/// The board tool an idle agent calls.
pub const TOOL: &str = "task_take_next";
/// The rule a pickup names (`TaskPickedUp.rule`).
pub const RULE: &str = "take_next";
/// Requests taken per second: per run, per node, per project.
pub const PER_RUN: u32 = 1;
pub const PER_NODE: u32 = 5;
pub const PER_PROJECT: u32 = 20;
/// The most entries of each allow-list, and the longest entry.
pub const LIST_MAX: usize = 32;
pub const ENTRY_MAX: usize = 64;

/// An allow-list entry (a node id or an agent kind): 1 to 64 of `[A-Za-z0-9._-]`.
pub fn valid_entry(entry: &str) -> bool {
    (1..=ENTRY_MAX).contains(&entry.len())
        && entry
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn settings_key(project: &str) -> String {
    format!("{SETTINGS_PREFIX}{project}")
}

/// The owner's settings for `project`; off with empty lists when none were saved. `active` and `inactive_reason` are the caller's.
pub fn settings(store: &SqliteStore, project: &str) -> Result<v1::TaskPickupSettings, StoreError> {
    // ADR-0189: a setting saved before the project's repository moved is read under its new id.
    let saved = crate::store::project_setting(store, SETTINGS_PREFIX, project)?
        .and_then(|b| v1::TaskPickupSettings::decode(b.as_slice()).ok())
        .unwrap_or_default();
    Ok(v1::TaskPickupSettings {
        project_id: project.to_string(),
        enabled: saved.enabled,
        node_ids: saved.node_ids,
        agent_kinds: saved.agent_kinds,
        active: false,
        inactive_reason: String::new(),
    })
}

/// A list as kept: each entry checked, duplicates dropped, sorted. `None` when the list is too long or holds an entry that is not one.
fn kept(list: &[String]) -> Option<Vec<String>> {
    if list.len() > LIST_MAX || !list.iter().all(|e| valid_entry(e)) {
        return None;
    }
    let mut out = list.to_vec();
    out.sort();
    out.dedup();
    Some(out)
}

/// Saves the owner's settings for `project`. `Err(field)` for a list that is too long or holds an entry that is not a node id or kind.
pub fn set_settings(
    store: &SqliteStore,
    set: &v1::TaskPickupSettingsSet,
    project: &str,
) -> Result<Result<(), &'static str>, StoreError> {
    let Some(node_ids) = kept(&set.node_ids) else {
        return Ok(Err("node_ids"));
    };
    let Some(agent_kinds) = kept(&set.agent_kinds) else {
        return Ok(Err("agent_kinds"));
    };
    let saved = v1::TaskPickupSettings {
        project_id: project.to_string(),
        enabled: set.enabled,
        node_ids,
        agent_kinds,
        active: false,
        inactive_reason: String::new(),
    };
    store.set_setting(&settings_key(project), &saved.encode_to_vec())?;
    Ok(Ok(()))
}

/// The requests of the current second, per node, run and project. A request over a limit is refused and not counted. The node's is
/// charged before the run is checked ([`Rate::admit_node`]), the run's and the project's only for a run the hub knows
/// ([`Rate::admit_run`]), so made-up run ids cost their node alone and never the project's share.
#[derive(Debug, Default)]
pub struct Rate {
    second: u64,
    runs: BTreeMap<String, u32>,
    nodes: BTreeMap<String, u32>,
    projects: BTreeMap<String, u32>,
}

impl Rate {
    fn roll(&mut self, now_ms: u64) {
        let second = now_ms / 1000;
        if second != self.second {
            self.second = second;
            self.runs.clear();
            self.nodes.clear();
            self.projects.clear();
        }
    }

    /// Takes one request of `node`, or says its limit (per second).
    pub fn admit_node(&mut self, now_ms: u64, node: &str) -> Result<(), u32> {
        self.roll(now_ms);
        let n = self.nodes.entry(node.to_string()).or_default();
        if *n >= PER_NODE {
            return Err(PER_NODE);
        }
        *n += 1;
        Ok(())
    }

    /// Takes one request of a known run of `node` in `project`, or says the limit it would pass (per second).
    pub fn admit_run(
        &mut self,
        now_ms: u64,
        project: &str,
        node: &str,
        run: &str,
    ) -> Result<(), u32> {
        self.roll(now_ms);
        let run_key = format!("{node}\u{0}{run}");
        if self.runs.get(&run_key).copied().unwrap_or(0) >= PER_RUN {
            return Err(PER_RUN);
        }
        if self.projects.get(project).copied().unwrap_or(0) >= PER_PROJECT {
            return Err(PER_PROJECT);
        }
        *self.runs.entry(run_key).or_default() += 1;
        *self.projects.entry(project.to_string()).or_default() += 1;
        Ok(())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The start of the SHA-256 of length-prefixed parts, as hex: no part's text can run into another's.
fn digest(parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    for part in parts {
        h.update((part.len() as u64).to_be_bytes());
        h.update(part);
    }
    hex(&h.finalize()[..16])
}

/// The prefix of one project's outcome rows.
fn outcomes_prefix(project: &str) -> String {
    format!("{OUTCOME_PREFIX}{}.", digest(&[project.as_bytes()]))
}

/// The settings key of the outcome row of `run` of `node` in `project`.
pub fn outcome_key(project: &str, node: &str, run: &[u8; 16]) -> String {
    format!(
        "{}{}",
        outcomes_prefix(project),
        digest(&[node.as_bytes(), run])
    )
}

/// A run's latest committed request: its sequence and the result it got (the tool's JSON, without the MCP wrapping).
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub project: String,
    pub node: String,
    pub agent: String,
    pub run: [u8; 16],
    pub seq: u64,
    pub result: Value,
}

impl Outcome {
    pub fn encode(&self) -> Vec<u8> {
        json!({"project": self.project, "node": self.node, "agent": self.agent, "run": hex(&self.run), "seq": self.seq, "result": self.result})
            .to_string()
            .into_bytes()
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(bytes).ok()?;
        let run_hex = v["run"].as_str()?;
        let mut run = [0u8; 16];
        if run_hex.len() != 32 {
            return None;
        }
        for (i, b) in run.iter_mut().enumerate() {
            *b = u8::from_str_radix(run_hex.get(2 * i..2 * i + 2)?, 16).ok()?;
        }
        Some(Self {
            project: v["project"].as_str()?.to_string(),
            node: v["node"].as_str()?.to_string(),
            agent: v["agent"].as_str()?.to_string(),
            run,
            seq: v["seq"].as_u64()?,
            result: v["result"].clone(),
        })
    }
}

/// The outcome row at `key`; none when there is none or it is not one the hub wrote.
pub fn outcome(store: &SqliteStore, key: &str) -> Result<Option<Outcome>, StoreError> {
    Ok(store.setting(key)?.and_then(|b| Outcome::decode(&b)))
}

/// Drops every project's outcome rows whose run is not running now (the hub's periodic sweep, so a project that stops taking keeps
/// none of an ended run's).
fn prune_prefix(
    store: &SqliteStore,
    prefix: &str,
    keep: impl Fn(&Outcome) -> bool,
) -> Result<(), StoreError> {
    let mut conn = store.lock()?;
    let tx = crate::store::write_tx(&mut conn)?;
    let mut st = tx.prepare("SELECT key, value FROM settings WHERE key >= ?1 AND key < ?2")?;
    let end = format!("{prefix}\u{10ffff}");
    let rows = st.query_map(rusqlite::params![prefix, end], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
    })?;
    let entries: Vec<(String, Vec<u8>)> = rows.collect::<Result<_, _>>()?;
    drop(st);
    for (key, bytes) in entries {
        let Some(o) = Outcome::decode(&bytes) else {
            continue;
        };
        if !keep(&o) {
            tx.execute("DELETE FROM settings WHERE key = ?1", [&key])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn prune_all(
    store: &SqliteStore,
    running: impl Fn(&str, &str, &str, &[u8; 16]) -> bool,
) -> Result<(), StoreError> {
    prune_prefix(store, OUTCOME_PREFIX, |o| {
        running(&o.project, &o.node, &o.agent, &o.run)
    })
}

/// Drops the outcome rows of `project` whose run is not running now (`running(node, agent, run)` says), so the rows are bounded by
/// the project's running runs.
pub fn prune(
    store: &SqliteStore,
    project: &str,
    running: impl Fn(&str, &str, &[u8; 16]) -> bool,
) -> Result<(), StoreError> {
    prune_prefix(store, &outcomes_prefix(project), |o| {
        running(&o.node, &o.agent, &o.run)
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// ADR-0189: the owner's settings saved before the project's repository moved are read under its new id.
    #[test]
    fn pickup_settings_saved_under_a_moved_projects_old_id_read_back_under_its_new_one() {
        let store = SqliteStore::open_in_memory().unwrap();
        let saved = v1::TaskPickupSettings {
            enabled: true,
            ..Default::default()
        };
        store
            .set_setting(
                &settings_key("github.com/ersinkoc/agora#0123456789abcdef0123456789abcdef01234567"),
                &saved.encode_to_vec(),
            )
            .unwrap();
        let read = settings(
            &store,
            "github.com/agorawing/agora#0123456789abcdef0123456789abcdef01234567",
        )
        .unwrap();
        assert!(read.enabled);
        assert_eq!(
            read.project_id,
            "github.com/agorawing/agora#0123456789abcdef0123456789abcdef01234567"
        );
        // A2: once the new id has its own, it wins; the old record is never merged in.
        store
            .set_setting(
                &settings_key(NEW_ID),
                &v1::TaskPickupSettings::default().encode_to_vec(),
            )
            .unwrap();
        assert!(!settings(&store, NEW_ID).unwrap().enabled);
    }

    const NEW_ID: &str = "github.com/agorawing/agora#0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn the_owners_lists_are_checked_kept_sorted_and_read_back() {
        let path = std::env::temp_dir().join(format!("agora-pickup-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let store = SqliteStore::open(&path).unwrap();
        assert!(
            !settings(&store, "p").unwrap().enabled,
            "off until the owner turns it on"
        );
        let set = v1::TaskPickupSettingsSet {
            project_id: "p".into(),
            enabled: true,
            node_ids: vec!["n2".into(), "n1".into(), "n2".into()],
            agent_kinds: vec!["claude-code".into()],
        };
        assert_eq!(set_settings(&store, &set, "p").unwrap(), Ok(()));
        let s = settings(&store, "p").unwrap();
        assert!(s.enabled);
        assert_eq!(s.node_ids, ["n1", "n2"]);
        assert_eq!(s.agent_kinds, ["claude-code"]);
        assert!(!settings(&store, "q").unwrap().enabled, "per project");

        for (field, bad) in [
            (
                "node_ids",
                v1::TaskPickupSettingsSet {
                    node_ids: vec!["a b".into()],
                    ..set.clone()
                },
            ),
            (
                "node_ids",
                v1::TaskPickupSettingsSet {
                    node_ids: vec![String::new()],
                    ..set.clone()
                },
            ),
            (
                "agent_kinds",
                v1::TaskPickupSettingsSet {
                    agent_kinds: vec!["k".repeat(65)],
                    ..set.clone()
                },
            ),
            (
                "agent_kinds",
                v1::TaskPickupSettingsSet {
                    agent_kinds: (0..33).map(|i| format!("k{i}")).collect(),
                    ..set.clone()
                },
            ),
        ] {
            assert_eq!(set_settings(&store, &bad, "p").unwrap(), Err(field));
        }
        assert_eq!(
            settings(&store, "p").unwrap().node_ids,
            ["n1", "n2"],
            "a refused write changes nothing"
        );
        drop(store);
        let _ = std::fs::remove_file(&path);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod more_tests {
    use super::*;

    #[test]
    fn requests_are_limited_per_node_then_per_run_and_project_each_second() {
        let mut r = Rate::default();
        assert_eq!(r.admit_node(1_000, "n1"), Ok(()));
        assert_eq!(r.admit_run(1_000, "p", "n1", "r1"), Ok(()));
        assert_eq!(r.admit_node(1_500, "n1"), Ok(()));
        assert_eq!(
            r.admit_run(1_500, "p", "n1", "r1"),
            Err(PER_RUN),
            "one per run per second"
        );
        for _ in 3..=5 {
            assert_eq!(r.admit_node(1_500, "n1"), Ok(()));
        }
        assert_eq!(
            r.admit_node(1_600, "n1"),
            Err(PER_NODE),
            "made-up runs cost their node alone"
        );
        for n in 2..=20 {
            assert_eq!(r.admit_node(1_700, &format!("n{n}")), Ok(()));
            let _ = r.admit_run(1_700, "p", &format!("n{n}"), "r");
        }
        assert_eq!(r.admit_run(1_800, "p", "n21", "r"), Err(PER_PROJECT));
        assert_eq!(r.admit_run(1_800, "q", "n21", "r"), Ok(()), "per project");
        assert_eq!(r.admit_node(2_000, "n1"), Ok(()), "a new second");
        assert_eq!(r.admit_run(2_000, "p", "n1", "r1"), Ok(()));
    }

    #[test]
    fn outcome_rows_are_the_runs_own_and_go_with_the_run() {
        let path =
            std::env::temp_dir().join(format!("agora-pickup-rows-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let store = SqliteStore::open(&path).unwrap();
        let row = |node: &str, run: u8| Outcome {
            project: "p".into(),
            node: node.into(),
            agent: "a".into(),
            run: [run; 16],
            seq: 2,
            result: json!({"outcome": "empty", "request_seq": 2}),
        };
        assert_ne!(
            outcome_key("p", "n1", &[1; 16]),
            outcome_key("p", "n2", &[1; 16]),
            "another node's run is another row"
        );
        assert_ne!(
            outcome_key("p", "n1", &[1; 16]),
            outcome_key("p/x", "n1", &[1; 16])
        );
        for o in [row("n1", 1), row("n2", 1)] {
            store
                .set_setting(&outcome_key("p", &o.node, &o.run), &o.encode())
                .unwrap();
        }
        assert_eq!(
            outcome(&store, &outcome_key("p", "n1", &[1; 16])).unwrap(),
            Some(row("n1", 1))
        );
        prune(&store, "p", |node, _, _| node == "n1").unwrap();
        assert!(outcome(&store, &outcome_key("p", "n1", &[1; 16]))
            .unwrap()
            .is_some());
        assert!(
            outcome(&store, &outcome_key("p", "n2", &[1; 16]))
                .unwrap()
                .is_none(),
            "an ended run's row is dropped"
        );
        prune_all(&store, |project, node, _, _| project == "p" && node != "n1").unwrap();
        assert!(
            outcome(&store, &outcome_key("p", "n1", &[1; 16]))
                .unwrap()
                .is_none(),
            "the sweep drops it too"
        );
        drop(store);
        let _ = std::fs::remove_file(&path);
    }
}
