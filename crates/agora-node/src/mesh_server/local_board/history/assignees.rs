//! Recipients of newly recorded local Give lines. The legacy history file stays readable by older releases.
//!
//! A record names a task and position in one exact history snapshot. Identical history bytes keep the same recipients even when
//! an older writer changes the board alone; a changed snapshot never receives earlier names. This metadata is advisory; a missing,
//! corrupt or inaccessible file only omits names, never history or board data.

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{History, Line, StoredHistory, MAX_FILE_BYTES, MAX_TOTAL_LINES};

const FILE: &str = "local-task-board-history-agents.json";
const VERSION: u8 = 1;
/// Same bound as the local flow runtime's given_agent.
const MAX_AGENT_BYTES: usize = 256;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Agent {
    task: String,
    line: usize,
    agent: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u8,
    history_sha256: Vec<u8>,
    agents: Vec<Agent>,
}

pub(super) fn valid_agent(agent: &str) -> bool {
    (1..=MAX_AGENT_BYTES).contains(&agent.len())
        && !agent.contains('/')
        && !agent.chars().any(char::is_control)
}

pub(super) fn given(line: &Line) -> bool {
    !line.reopened
        && line.text.split(" · ").nth(1) == Some(agora_mesh::flow_word::StepWord::Given.as_str())
}

/// Reads independently of the history reader. Validate the entire join before applying any name.
pub(super) fn restore(board: &Path, bytes: &[u8], history: &mut History) -> Option<[u8; 32]> {
    let Ok(raw) = agora_platform::read_small_regular_file_no_follow(
        &board.with_file_name(FILE),
        MAX_FILE_BYTES,
    ) else {
        return None;
    };
    let Ok(file) = serde_json::from_slice::<File>(&raw) else {
        return None;
    };
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    if file.version != VERSION
        || file.history_sha256.as_slice() != digest.as_ref()
        || file.agents.len() > MAX_TOTAL_LINES
    {
        return None;
    }
    let mut seen = BTreeSet::new();
    for row in &file.agents {
        if !valid_agent(&row.agent)
            || !seen.insert((row.task.clone(), row.line))
            || !history
                .get(&row.task)
                .and_then(|lines| lines.get(row.line))
                .is_some_and(given)
        {
            return None;
        }
    }
    for row in file.agents {
        if let Some(line) = history
            .get_mut(&row.task)
            .and_then(|lines| lines.get_mut(row.line))
        {
            line.assignee = Some(row.agent);
        }
    }
    Some(digest_of(&raw))
}

/// Called only after the exact legacy snapshot was successfully written, using its same retained cards and line limits.
pub(super) fn keep(
    board: &Path,
    bytes: &[u8],
    stored: &[StoredHistory],
    saved: &mut Option<[u8; 32]>,
) {
    let agents: Vec<Agent> = stored
        .iter()
        .flat_map(|card| {
            card.lines.iter().enumerate().filter_map(|(index, line)| {
                let agent = line.assignee.as_deref()?;
                (given(line) && valid_agent(agent)).then(|| Agent {
                    task: card.task.clone(),
                    line: index,
                    agent: agent.to_owned(),
                })
            })
        })
        .collect();
    let written = if agents.is_empty() {
        // The empty digest represents a successfully absent sidecar, not an unknown/failed write.
        Ok(Vec::new())
    } else {
        let file = File {
            version: VERSION,
            history_sha256: ring::digest::digest(&ring::digest::SHA256, bytes)
                .as_ref()
                .to_vec(),
            agents,
        };
        serde_json::to_vec(&file).map_err(std::io::Error::other)
    };
    let written = written.and_then(|bytes| {
        let digest = digest_of(&bytes);
        if *saved == Some(digest) {
            return Ok(());
        }
        let path = board.with_file_name(FILE);
        if bytes.is_empty() {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        } else {
            agora_platform::write_private_durable(&path, &bytes)?;
        }
        *saved = Some(digest);
        Ok(())
    });
    if let Err(error) = written {
        // Even a durability failure after replacement cannot leave an older cached value trusted.
        *saved = None;
        crate::log_line!("local board: history agents not kept: {error}");
    }
}

fn digest_of(bytes: &[u8]) -> [u8; 32] {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    let mut value = [0; 32];
    value.copy_from_slice(digest.as_ref());
    value
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::mesh_server::local_board::tests::fresh_dir;

    fn line(agent: &str, at_ms: u64) -> Line {
        Line {
            at_ms,
            flow: "triage".into(),
            text: "give · given · went back 0".into(),
            reopened: false,
            assignee: Some(agent.into()),
        }
    }

    fn snapshot_bytes(stored: &[StoredHistory]) -> Vec<u8> {
        serde_json::to_vec(&super::super::File {
            history: stored.to_vec(),
        })
        .unwrap()
    }

    fn without_names(bytes: &[u8]) -> History {
        let file: super::super::File = serde_json::from_slice(bytes).unwrap();
        super::super::restore(file.history, |_| true)
    }

    /// Two otherwise identical Give lines retain distinct recipients; another step never inherits one.
    #[test]
    fn identical_lines_join_by_their_exact_positions_and_only_gives_are_named() {
        let dir = fresh_dir("hist-assignee-positions");
        let board = dir.join("local-task-boards.json");
        let mut other = line("c", 7);
        other.text = "wait · held · went back 0".into();
        let history = History::from([("t-1".into(), vec![line("a", 7), line("b", 7), other])]);
        let stored = super::super::store(&history, |_| true);
        let bytes = snapshot_bytes(&stored);
        keep(&board, &bytes, &stored, &mut None);
        let mut restored = without_names(&bytes);
        assert!(restore(&board, &bytes, &mut restored).is_some());
        let names: Vec<_> = restored["t-1"]
            .iter()
            .map(|line| line.assignee.as_deref())
            .collect();
        assert_eq!(names, [Some("a"), Some("b"), None]);
    }

    /// An ambiguous or invalid join cannot partially apply otherwise valid names.
    #[test]
    fn duplicate_or_invalid_records_leave_all_history_visible_without_names() {
        for duplicate in [false, true] {
            let dir = fresh_dir(&format!("hist-assignee-invalid-{duplicate}"));
            let board = dir.join("local-task-boards.json");
            let history = History::from([("t-1".into(), vec![line("a", 7), line("b", 8)])]);
            let stored = super::super::store(&history, |_| true);
            let bytes = snapshot_bytes(&stored);
            keep(&board, &bytes, &stored, &mut None);
            let file = board.with_file_name(FILE);
            let mut value: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            if duplicate {
                let row = value["agents"][0].clone();
                value["agents"].as_array_mut().unwrap().push(row);
            } else {
                value["agents"][1]["line"] = serde_json::json!(32);
            }
            std::fs::write(&file, serde_json::to_vec(&value).unwrap()).unwrap();
            let mut restored = without_names(&bytes);
            let before = restored.clone();
            assert!(restore(&board, &bytes, &mut restored).is_none());
            assert_eq!(restored, before);
        }
    }

    /// The metadata keeps exactly the legacy snapshot's globally retained lines, not its larger in-memory history.
    #[test]
    fn metadata_is_pruned_to_the_same_global_history_limit() {
        let dir = fresh_dir("hist-assignee-limit");
        let board = dir.join("local-task-boards.json");
        let mut history = History::new();
        for card in 0..129u64 {
            history.insert(
                format!("t-{card}"),
                (0..32).map(|i| line("a", card * 32 + i)).collect(),
            );
        }
        let stored = super::super::store(&history, |_| true);
        let bytes = snapshot_bytes(&stored);
        keep(&board, &bytes, &stored, &mut None);
        let file: File =
            serde_json::from_slice(&std::fs::read(board.with_file_name(FILE)).unwrap()).unwrap();
        assert_eq!(file.agents.len(), MAX_TOTAL_LINES);
        assert!(file.agents.iter().all(|row| row.task != "t-0"));
        let mut restored = without_names(&bytes);
        assert!(restore(&board, &bytes, &mut restored).is_some());
        assert_eq!(
            restored.values().map(Vec::len).sum::<usize>(),
            MAX_TOTAL_LINES
        );
        assert!(restored
            .values()
            .flatten()
            .all(|line| line.assignee.as_deref() == Some("a")));
        let remaining = super::super::store(&history, |task| task == "t-1");
        keep(&board, &snapshot_bytes(&remaining), &remaining, &mut None);
        let file: File =
            serde_json::from_slice(&std::fs::read(board.with_file_name(FILE)).unwrap()).unwrap();
        assert_eq!(file.agents.len(), 32);
        assert!(file.agents.iter().all(|row| row.task == "t-1"));
    }
}
