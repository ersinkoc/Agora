//! t-2555: agents whose input box still holds a notice of waiting mesh messages that an older node typed and never entered.
//!
//! Before 0.3.57 the notice carried a count (and before 0.3.55 the senders), so a notice left in a box without its Enter never matched
//! the next one: every later notice was skipped as not ready, for good. The node never types into or enters such a box (it is not
//! exactly the node's own current notice, ADR-0147). It only notes the agent here, so `agora status` and `agora doctor` can name it and
//! the person can press Enter there or clear the box. The note holds agent ids and times, never any text of the screen.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use agora_core::AgentId;

/// `<data_dir>/`[`FILE`]: one line per agent, `<agent id> <ms since the epoch it was first seen>`. Removed when no agent is left.
pub const FILE: &str = "mesh-notice-left";

/// The most agents the note keeps, and the most bytes it is read at.
const MAX_AGENTS: usize = 64;
/// Holds what [`Left::mark`] can write: [`MAX_AGENTS`] lines of an id of [`MAX_ID`] bytes, a space, up to 20 digits and a newline.
const MAX_BYTES: u64 = (MAX_AGENTS * (MAX_ID + 22)) as u64;
/// The longest agent id kept (a node's ids are far shorter).
const MAX_ID: usize = 128;

/// The words of the notices nodes before 0.3.57 typed, whitespace taken out (a box wraps its text over lines as it likes).
const HEAD: &str = "[Agora]";
const COUNTED: &str = "newmessage(s)";
/// 0.3.55 and 0.3.56: `[Agora] <n> new message(s) are waiting in your inbox. Read them with the agora-mesh inbox tool.`
const WAITING: &str = "arewaitinginyourinbox.";
/// 0.3.53 and 0.3.54: `[Agora] <n> new message(s) for you from agents on this project (from: <ids>). Read them with the agora-mesh
/// inbox tool.`
const FROM: &str = "foryoufromagentsonthisproject(from:";
const FROM_END: &str = ").";
const TAIL: &str = "Readthemwiththeagora-meshinboxtool.";

/// Whether `text`, an input box as the kind's `input_box` rule reads it, is exactly one of the counted notices an older node typed:
/// nothing before or after it, whitespace aside. A person's draft that merely quotes one is not.
pub fn is_old_notice(text: &str) -> bool {
    let t: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let Some(rest) = t.strip_prefix(HEAD) else {
        return false;
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 9 {
        return false;
    }
    let Some(rest) = rest[digits..].strip_prefix(COUNTED) else {
        return false;
    };
    let Some(rest) = rest.strip_suffix(TAIL) else {
        return false;
    };
    if rest == WAITING {
        return true;
    }
    rest.strip_prefix(FROM)
        .and_then(|r| r.strip_suffix(FROM_END))
        .is_some_and(|ids| !ids.is_empty() && !ids.contains(')'))
}

/// t-6321: whether `text`, an input box as the kind's `input_box` rule reads it, is exactly `notice` (the node's own current notice),
/// whitespace aside (a box wraps its text over lines as it likes). Nothing before or after it: a person's draft that quotes it is not.
pub fn is_own_notice(text: &str, notice: &str) -> bool {
    let squash = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let t = squash(text);
    !t.is_empty() && t == squash(notice)
}

/// An agent id as the note may hold it: what an audit line takes, and not too long.
fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'))
}

/// The node's note of agents with an old notice left in their box, kept in memory and written whole whenever it changes.
#[derive(Debug, Default)]
pub struct Left {
    path: Option<PathBuf>,
    agents: BTreeMap<AgentId, u64>,
}

impl Left {
    /// The note in `data_dir`, empty: one a node before this start wrote is removed (its agents are looked at again).
    pub fn at(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        let _ = std::fs::remove_file(&path);
        Self {
            path: Some(path),
            agents: BTreeMap::new(),
        }
    }

    /// `agent`'s box holds an old notice, seen at `now_ms`. Kept with the first time it was seen.
    pub fn mark(&mut self, agent: &AgentId, now_ms: u64) {
        if self.agents.contains_key(agent)
            || !id_ok(agent.as_str())
            || self.agents.len() >= MAX_AGENTS
        {
            return;
        }
        self.agents.insert(agent.clone(), now_ms);
        self.write();
    }

    /// Keeps only the agents `keep` says still may have it left (running, between turns, with messages waiting).
    pub fn keep(&mut self, keep: impl Fn(&AgentId) -> bool) {
        let before = self.agents.len();
        self.agents.retain(|id, _| keep(id));
        if self.agents.len() != before {
            self.write();
        }
    }

    /// `agent`'s box no longer holds it (a notice reached it, or its box reads otherwise now).
    pub fn clear(&mut self, agent: &AgentId) {
        if self.agents.remove(agent).is_some() {
            self.write();
        }
    }

    pub fn holds(&self, agent: &AgentId) -> bool {
        self.agents.contains_key(agent)
    }

    /// Best effort, as the audit: a full disk does not stop a notice. Replaced whole (owner-only), or removed when empty.
    fn write(&self) {
        let Some(path) = &self.path else {
            return;
        };
        if self.agents.is_empty() {
            let _ = std::fs::remove_file(path);
            return;
        }
        let text: String = self
            .agents
            .iter()
            .map(|(id, at)| format!("{} {at}\n", id.as_str()))
            .collect();
        let _ = agora_platform::write_private(path, text.as_bytes());
    }
}

/// The agents the running node noted in `data_dir`, with when each was first seen, in id order; empty when there is no note or it
/// cannot be read. Lines that are not an agent id and a time are left out.
pub fn read(data_dir: &Path) -> Vec<(String, u64)> {
    let Ok(bytes) =
        agora_platform::read_small_regular_file_no_follow(&data_dir.join(FILE), MAX_BYTES)
    else {
        return Vec::new();
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|l| {
            let mut w = l.split(' ');
            let (id, at, none) = (w.next()?, w.next()?.parse().ok()?, w.next());
            (none.is_none() && id_ok(id)).then(|| (id.to_string(), at))
        })
        .take(MAX_AGENTS)
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {

    /// t-6321: the node's own notice, whitespace aside, is its own; anything before or after it, another notice or an empty box is not.
    #[test]
    fn the_nodes_own_notice_is_known_in_a_box_whatever_its_wrapping() {
        let notice = "[Agora] New messages are waiting in your inbox. Read them with the agora-mesh inbox tool.";
        assert!(super::is_own_notice(notice, notice));
        assert!(super::is_own_notice(
            "[Agora] New messages are waiting in your inbox. Read them with the agora-mesh\n  inbox tool.",
            notice
        ));
        for other in ["", "  ", "ok [Agora] New messages are waiting in your inbox. Read them with the agora-mesh inbox tool.",
            "[Agora] New messages are waiting in your inbox. Read them with the agora-mesh inbox tool. and more",
            "[Agora] 1 new message(s) are waiting in your inbox. Read them with the agora-mesh inbox tool."]
        {
            assert!(!super::is_own_notice(other, notice), "{other}");
        }
    }
    use super::*;

    #[test]
    fn the_counted_notices_of_older_nodes_are_known_and_nothing_else() {
        // 0.3.55-0.3.56, wrapped as a box may show it.
        assert!(is_old_notice(
            "[Agora] 1 new message(s) are waiting in your inbox. Read them with the agora-mesh inbox tool."
        ));
        assert!(is_old_notice(
            "[Agora] 12 new message(s) are waiting in your\n  inbox. Read them with the agora-mesh\n  inbox tool."
        ));
        // 0.3.53-0.3.54, with its senders.
        assert!(is_old_notice(
            "[Agora] 2 new message(s) for you from agents on this project (from: agent-4, mac/agent-40). Read them with the agora-mesh inbox tool."
        ));
        // The current notice is the node's own: t-2542 enters it, so it is not noted here.
        assert!(!is_old_notice(
            "[Agora] New messages are waiting in your inbox. Read them with the agora-mesh inbox tool."
        ));
        // Anything more or less than exactly one: a person's draft around it, a cut-off copy, no count, a count too long to be one.
        for other in [
            "",
            "fix the tests",
            "see [Agora] 1 new message(s) are waiting in your inbox. Read them with the agora-mesh inbox tool.",
            "[Agora] 1 new message(s) are waiting in your inbox. Read them with the agora-mesh inbox tool. and then",
            "[Agora] 1 new message(s) are waiting in your inbox.",
            "[Agora] new message(s) are waiting in your inbox. Read them with the agora-mesh inbox tool.",
            "[Agora] 1234567890 new message(s) are waiting in your inbox. Read them with the agora-mesh inbox tool.",
            "[Agora] 1 new message(s) for you from agents on this project (from: ). Read them with the agora-mesh inbox tool.",
            "[Agora] 1 new message(s) for you from agents on this project (from: a) b). Read them with the agora-mesh inbox tool.",
        ] {
            assert!(!is_old_notice(other), "{other:?}");
        }
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agora-nb-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_note_is_written_whole_read_back_and_gone_when_empty() {
        let d = dir("note");
        std::fs::write(d.join(FILE), "agent-9 1\n").unwrap();
        let mut left = Left::at(&d);
        // A node's start drops what the node before it wrote.
        assert!(read(&d).is_empty());
        let (a, b) = (AgentId::new("agent-2"), AgentId::new("mac/agent-40"));
        left.mark(&a, 1_700_000_000_000);
        left.mark(&b, 1_700_000_001_000);
        // Seen again: the first time stays.
        left.mark(&a, 1_700_000_009_000);
        assert_eq!(
            read(&d),
            vec![
                ("agent-2".to_string(), 1_700_000_000_000),
                ("mac/agent-40".to_string(), 1_700_000_001_000)
            ]
        );
        left.keep(|id| id == &a);
        assert_eq!(read(&d), vec![("agent-2".to_string(), 1_700_000_000_000)]);
        left.clear(&a);
        assert!(!left.holds(&a));
        assert!(!d.join(FILE).exists());
        // An id the audit would not take is never noted.
        left.mark(&AgentId::new("agent 2\nx"), 1);
        assert!(!d.join(FILE).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_note_with_other_lines_gives_only_its_agents() {
        let d = dir("read");
        std::fs::write(
            d.join(FILE),
            "agent-3 5\nnot a line\nagent-4 x\n../x/y\0 1\nagent-5 6 7\nagent-6 8\n",
        )
        .unwrap();
        assert_eq!(
            read(&d),
            vec![("agent-3".to_string(), 5), ("agent-6".to_string(), 8)]
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
