//! ADR-0211: the inbox files a node's start keeps for agents that may resume the same conversation (an interrupted agent whose process
//! is gone: `agora down --agents`, a machine's restart). Each is listed in `<data>/inbox-kept.json` with the conversation it belongs to
//! and the time that conversation's mail was first kept, so a later start keeps that time and the mail waits at most [`KEEP_MS`]. The
//! files go to the agent's next run only if that run continues the conversation ([`crate::mesh_server::MeshServer::adopt_kept`]);
//! otherwise they are dropped and their senders are told (t-13886).
//!
//! An agent can have more than one kept file of the same conversation: a run that took the mail and ended before its own file held it
//! (a crash in that moment) leaves the earlier file listed beside its own, so the next resume gets the items again rather than none.
//!
//! A list that cannot be read is set aside with a log line and read as none: the files it named are then swept as any other, with
//! their senders told, never left lying unlisted.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub(crate) const FILE: &str = "inbox-kept.json";
/// How long kept mail waits for its agent's resume, from the first start that kept it.
pub(crate) const KEEP_MS: u64 = 24 * 60 * 60 * 1000;
/// ADR-0211 point 5: how long kept mail waits unread before its senders are told so, once (as a dormant agent's mail, t-6459).
pub(crate) const UNREAD_NOTICE_MS: u64 = 10 * 60 * 1000;

/// One kept inbox: the agent, the run whose file it is, the conversation it belongs to, and when that conversation's mail was first kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Kept {
    pub agent: String,
    pub run: String,
    pub session: String,
    pub kept_at_ms: u64,
    /// Its senders were told that its items wait unread ([`UNREAD_NOTICE_MS`]); never twice. Absent in a list from before: not yet.
    #[serde(default)]
    pub told_unread: bool,
}

impl Kept {
    pub(crate) fn run(&self) -> Option<[u8; 16]> {
        crate::ledger::hex_run(&self.run)
    }
}

/// What a start knows of an agent whose mail it keeps: its id, its last run, and its conversation (with the one it was forked from).
pub(crate) struct Keepable {
    pub agent: String,
    pub run: [u8; 16],
    pub session: String,
    pub fork_of: Option<String>,
}

impl Keepable {
    pub(crate) fn of(e: &crate::ledger::Entry) -> Option<Self> {
        Some(Self {
            agent: e.agent_id.clone(),
            run: e.run?,
            session: e.session_id.clone(),
            fork_of: e.fork_of().map(str::to_string),
        })
    }

    /// Whether `kept` is mail of this agent's conversation: the same one, or the one the node forked it from.
    pub(crate) fn same_conversation(&self, kept: &Kept) -> bool {
        kept.agent == self.agent
            && !kept.session.is_empty()
            && (kept.session == self.session
                || self.fork_of.as_deref() == Some(kept.session.as_str()))
    }
}

/// ADR-0211 point 5: until when mail first kept at `kept_at_ms` waits. The one place its end is decided (ADR-0210's pause adds its arm
/// here).
pub(crate) fn kept_until(kept_at_ms: u64) -> u64 {
    kept_at_ms.saturating_add(KEEP_MS)
}

/// ADR-0211 point 1: whether a start keeps `e`'s inbox file: an interrupted agent (no end, no stop asked) whose process is surely gone,
/// with a run, a native conversation to continue, and a kind that can resume one. A process that may still run is spared by the
/// ordinary rule (t-13655) and is not listed here.
pub(crate) fn keeps(e: &crate::ledger::Entry, resumable: &dyn Fn(&str) -> bool) -> bool {
    e.interrupted()
        && !e.stop_asked
        && e.run.is_some()
        && !e.session_id.is_empty()
        && resumable(&e.kind)
        && e.process_gone()
}

/// The new list at a start, for the agents `now` names: each one's last run, and the earlier lines of the same conversation whose file
/// is still there (`there`). All lines of a conversation keep the time its mail was first kept; a conversation past [`kept_until`] at
/// `now_ms` keeps none (its files go, with their senders told).
pub(crate) fn merged(
    earlier: &[Kept],
    now: &[Keepable],
    now_ms: u64,
    there: &dyn Fn(&[u8; 16]) -> bool,
) -> Vec<Kept> {
    let mut out = Vec::new();
    for k in now {
        let own = crate::ledger::run_hex(&k.run);
        let before: Vec<&Kept> = earlier
            .iter()
            .filter(|e| k.same_conversation(e))
            .filter(|e| e.run == own || e.run().is_some_and(|r| there(&r)))
            .collect();
        let first = before.iter().map(|e| e.kept_at_ms).min().unwrap_or(now_ms);
        if now_ms >= kept_until(first) {
            continue;
        }
        for e in before.iter().filter(|e| e.run != own) {
            out.push(Kept {
                kept_at_ms: first,
                ..(*e).clone()
            });
        }
        let told_unread = before.iter().any(|e| e.run == own && e.told_unread);
        out.push(Kept {
            agent: k.agent.clone(),
            run: own,
            session: k.session.clone(),
            kept_at_ms: first,
            told_unread,
        });
    }
    out
}

pub(crate) fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE)
}

/// The list as it is kept: none when there is no file. One that cannot be read or does not parse is moved aside (`.bad`) with a log
/// line and is `Err`: that start keeps nothing, so the files it named are swept with their senders told.
pub(crate) fn load(path: &Path) -> Result<Vec<Kept>, ()> {
    match crate::if_there::bytes(path) {
        Ok(None) => Ok(Vec::new()),
        Ok(Some(bytes)) => match serde_json::from_slice::<Vec<Kept>>(&bytes) {
            Ok(list) => Ok(list),
            Err(e) => {
                set_aside(path, &e.to_string());
                Err(())
            }
        },
        Err(e) => {
            set_aside(path, &e.to_string());
            Err(())
        }
    }
}

fn set_aside(path: &Path, why: &str) {
    let aside = path.with_extension("json.bad");
    let _ = std::fs::rename(path, &aside);
    // Operational log, not UI text.
    crate::log_line!(
        "mesh: {} could not be read ({why}); set aside, its inboxes are swept",
        path.display()
    );
}

/// Writes `list` (private, whole; an empty list removes the file).
pub(crate) fn save(path: &Path, list: &[Kept]) -> std::io::Result<()> {
    if list.is_empty() {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let bytes = serde_json::to_vec(list).map_err(std::io::Error::other)?;
    agora_platform::write_private(path, &bytes)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn agent(run: u8, session: &str, fork_of: Option<&str>) -> Keepable {
        Keepable {
            agent: "a".into(),
            run: [run; 16],
            session: session.into(),
            fork_of: fork_of.map(str::to_string),
        }
    }

    #[test]
    fn a_second_start_keeps_the_first_time_and_a_day_ends_it() {
        let all = |_: &[u8; 16]| true;
        let first = merged(&[], &[agent(1, "c", None)], 1_000, &all);
        assert_eq!(first[0].kept_at_ms, 1_000);
        let second = merged(&first, &[agent(1, "c", None)], 5_000, &all);
        assert_eq!(second, first, "the time of the first keep stays");
        assert!(
            merged(&first, &[agent(1, "c", None)], kept_until(1_000), &all).is_empty(),
            "a day after the first keep it goes"
        );
    }

    /// A run took the mail and ended before its own file held it: the next start keeps the earlier file beside the new run's, with the
    /// first time, so the items come again rather than never. Another conversation's file, or one that is gone, is not kept.
    #[test]
    fn an_earlier_file_of_the_same_conversation_stays_beside_the_new_run() {
        let first = merged(&[], &[agent(1, "c", None)], 1_000, &|_| true);
        let again = merged(&first, &[agent(9, "c", None)], 5_000, &|_| true);
        assert_eq!(
            again
                .iter()
                .map(|k| (k.run(), k.kept_at_ms))
                .collect::<Vec<_>>(),
            [(Some([1; 16]), 1_000), (Some([9; 16]), 1_000)]
        );
        // The node's fork of that conversation is the same conversation.
        let forked = merged(&first, &[agent(9, "d", Some("c"))], 5_000, &|_| true);
        assert_eq!(forked.len(), 2);
        // A new conversation, or an earlier file that is gone, is not.
        let other = merged(&first, &[agent(9, "d", None)], 5_000, &|_| true);
        assert_eq!(
            other.iter().map(|k| k.run()).collect::<Vec<_>>(),
            [Some([9; 16])]
        );
        assert_eq!(other[0].kept_at_ms, 5_000);
        let gone = merged(&first, &[agent(9, "c", None)], 5_000, &|r| *r != [1; 16]);
        assert_eq!(gone.len(), 1);
    }

    #[test]
    fn a_list_that_does_not_read_is_set_aside_and_read_as_none() {
        let dir = std::env::temp_dir().join(format!("agora-inbox-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = path(&dir);
        assert_eq!(load(&p), Ok(Vec::new()));
        let list = merged(&[], &[agent(1, "c", None)], 7, &|_| true);
        save(&p, &list).unwrap();
        assert_eq!(load(&p), Ok(list.clone()));
        assert_eq!(load(&p).unwrap()[0].run(), Some([1; 16]));
        std::fs::write(&p, b"not json").unwrap();
        assert_eq!(load(&p), Err(()));
        assert!(!p.exists() && p.with_extension("json.bad").exists());
        save(&p, &[]).unwrap();
        save(&p, &[]).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
