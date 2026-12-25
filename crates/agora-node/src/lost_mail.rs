//! t-13886: the unread mail a node's start deletes with the inbox file of a run nobody takes up (a machine's restart ended the keeper
//! too, so no run of it is taken up). Each sender is told once, `notice=gone count=<n> route=none reason=deleted_at_restart`: the items
//! are gone and must be sent again if they still matter. The notices are planned from the files and written here, in
//! `<data>/inbox-lost.json`, before any file goes, and each leaves this list only once it was filed (a sender of this node) or the hub
//! took it (a sender on another machine): a start that ends in between tells again at worst, never nobody.
//!
//! Bounded as the hub's untold notices are: at most [`MAX`] (the oldest go first), the newest per recipient and sender, each for
//! [`KEEP_MS`]. A file that cannot be read is set aside with a log line and never stops the start.

use std::path::{Path, PathBuf};

use agora_mesh::broker::{Overdue, RemoteId};
use serde::{Deserialize, Serialize};

pub(crate) const FILE: &str = "inbox-lost.json";
/// The most notices kept.
pub(crate) const MAX: usize = 256;
/// How long a notice is kept for a sender that cannot be told yet.
pub(crate) const KEEP_MS: u64 = 24 * 60 * 60 * 1000;
/// The notice's words: no way to the agent was tried for these items, which the machine's start removed.
pub(crate) const ROUTE: &str = "none";
pub(crate) const REASON: &str = "deleted_at_restart";
/// ADR-0211 point 5: the words of the notice that items wait unread in an inbox kept for its agent's resume.
pub(crate) const KEPT_ROUTE: &str = "resume";
pub(crate) const KEPT_REASON: &str = "interrupted";

/// One notice to one sender about one recipient's deleted items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Lost {
    pub recipient: String,
    /// The recipient's node, kind and project, as its notice names it ([`agora_mesh::broker::Provenance`]).
    pub recipient_node: String,
    pub recipient_kind: String,
    pub project: String,
    /// The sender as the items' provenance names it (`agent-3` of this node, or the agent of `sender_node`).
    pub sender: String,
    pub sender_node: String,
    pub local: bool,
    pub count: usize,
    pub newest: u64,
    pub newest_id: String,
    /// The newest item as its sender's machine knows it: what the notice to that machine answers.
    pub newest_remote: Option<(String, String)>,
    /// When it was planned.
    pub at_ms: u64,
    /// ADR-0211: the items wait unread in a kept inbox (`notice=unread route=resume reason=interrupted`); otherwise they were deleted.
    /// Absent in a list from before: deleted.
    #[serde(default)]
    pub unread: bool,
}

impl Lost {
    pub(crate) fn of(
        o: &Overdue,
        node: &str,
        recipient_kind: &str,
        project: &str,
        at_ms: u64,
    ) -> Self {
        Self {
            recipient: o.recipient.as_str().to_string(),
            recipient_node: node.to_string(),
            recipient_kind: recipient_kind.to_string(),
            project: project.to_string(),
            sender: o.sender.as_str().to_string(),
            sender_node: o.sender_node.clone(),
            local: o.local,
            count: o.count,
            newest: o.newest,
            newest_id: o.newest_id.clone(),
            newest_remote: o
                .newest_remote
                .as_ref()
                .map(|r| (r.node.clone(), r.id.clone())),
            at_ms,
            unread: false,
        }
    }

    /// The notice this one says: its word, route and reason.
    pub(crate) fn notice(&self) -> Option<agora_mesh::broker::WaitNotice> {
        use agora_mesh::broker::{WaitNotice, WaitWord};
        if self.unread {
            WaitNotice::new(WaitWord::Unread, self.count, KEPT_ROUTE, KEPT_REASON)
        } else {
            WaitNotice::new(WaitWord::Gone, self.count, ROUTE, REASON)
        }
    }

    pub(crate) fn overdue(&self) -> Overdue {
        Overdue {
            recipient: agora_core::AgentId::new(self.recipient.clone()),
            local: self.local,
            sender: agora_core::AgentId::new(self.sender.clone()),
            sender_node: self.sender_node.clone(),
            count: self.count,
            newest: self.newest,
            newest_id: self.newest_id.clone(),
            newest_remote: self.newest_remote.as_ref().map(|(node, id)| RemoteId {
                node: node.clone(),
                id: id.clone(),
            }),
            told_before: 0,
        }
    }

    /// The key a notice is known by while the hub has it.
    pub(crate) fn key(&self) -> String {
        format!(
            "{}\n{}\n{}\n{}{}",
            self.recipient,
            self.sender_node,
            self.sender,
            self.newest_id,
            if self.unread { "\nunread" } else { "" }
        )
    }

    /// The same recipient, sender and kind: one notice for them, the newest (an "unread" and a later "deleted" are two).
    fn same(&self, other: &Self) -> bool {
        self.recipient == other.recipient
            && self.sender == other.sender
            && self.sender_node == other.sender_node
            && self.unread == other.unread
    }
}

pub(crate) fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE)
}

/// The list as it is kept: none when there is no file. One that cannot be read or does not parse is moved aside (`.bad`) with a log
/// line, and the start goes on with none.
pub(crate) fn load(path: &Path) -> Vec<Lost> {
    match crate::if_there::bytes(path) {
        Ok(None) => Vec::new(),
        Ok(Some(bytes)) => match serde_json::from_slice::<Vec<Lost>>(&bytes) {
            Ok(list) => list,
            Err(e) => set_aside(path, &e.to_string()),
        },
        Err(e) => set_aside(path, &e.to_string()),
    }
}

fn set_aside(path: &Path, why: &str) -> Vec<Lost> {
    let aside = path.with_extension("json.bad");
    let _ = std::fs::rename(path, &aside);
    // Operational log, not UI text.
    crate::log_line!(
        "mesh: {} could not be read ({why}); set aside",
        path.display()
    );
    Vec::new()
}

/// `list` bounded: the newest per recipient and sender, none older than [`KEEP_MS`] at `now_ms`, at most [`MAX`] (the oldest go).
pub(crate) fn bounded(mut list: Vec<Lost>, now_ms: u64) -> Vec<Lost> {
    list.retain(|l| now_ms.saturating_sub(l.at_ms) < KEEP_MS);
    list.sort_by_key(|l| l.at_ms);
    let mut out: Vec<Lost> = Vec::with_capacity(list.len());
    for l in list.into_iter().rev() {
        if !out.iter().any(|o| o.same(&l)) {
            out.push(l);
        }
    }
    out.truncate(MAX);
    out.reverse();
    out
}

/// Writes `list` (private, whole; an empty list removes the file).
pub(crate) fn save(path: &Path, list: &[Lost]) -> std::io::Result<()> {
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

    fn lost(recipient: &str, sender: &str, at_ms: u64) -> Lost {
        Lost {
            recipient: recipient.into(),
            recipient_node: "n".into(),
            recipient_kind: "k".into(),
            project: "p".into(),
            sender: sender.into(),
            sender_node: "n".into(),
            local: true,
            count: 1,
            newest: at_ms,
            newest_id: format!("m-{at_ms}"),
            newest_remote: None,
            at_ms,
            unread: false,
        }
    }

    #[test]
    fn the_list_keeps_the_newest_per_pair_for_a_day_and_at_most_its_bound() {
        let day = KEEP_MS;
        let list = vec![
            lost("a", "s", 10),
            lost("a", "s", 20),
            lost("b", "s", 5),
            lost("c", "s", 1),
        ];
        let kept = bounded(list, day + 2);
        // `c`'s is a day old; `a`'s older one goes for its newer.
        assert_eq!(
            kept.iter()
                .map(|l| (l.recipient.as_str(), l.at_ms))
                .collect::<Vec<_>>(),
            [("b", 5), ("a", 20)]
        );
        let many: Vec<Lost> = (0..(MAX as u64 + 10))
            .map(|i| lost(&format!("r{i}"), "s", i + 1))
            .collect();
        let kept = bounded(many, 1_000);
        assert_eq!(kept.len(), MAX);
        assert_eq!(kept[0].at_ms, 11, "the oldest go first");
    }

    #[test]
    fn a_list_that_does_not_read_is_set_aside_and_the_start_goes_on() {
        let dir = std::env::temp_dir().join(format!("agora-lost-mail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = path(&dir);
        assert!(load(&p).is_empty(), "no file: none");
        save(&p, &[lost("a", "s", 1)]).unwrap();
        assert_eq!(load(&p), [lost("a", "s", 1)]);
        std::fs::write(&p, b"not json").unwrap();
        assert!(load(&p).is_empty());
        assert!(!p.exists() && p.with_extension("json.bad").exists());
        save(&p, &[]).unwrap();
        save(&p, &[]).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
