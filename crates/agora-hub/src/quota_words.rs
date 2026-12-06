//! ADR-0156 slice 2 (t-2870 step 2): the owner's quota group words, as each machine took them. The hub routes every `QuotaGroupSet`
//! and `QuotaGroupClear` to the machine it names; once the machine answers ok, the hub records the word here, the way the machine keeps
//! it (`agora_node::quota_groups`): one word per (kind, account), the newest signature wins, a clear stays as that word. Kept in the
//! hub's settings (one row per machine), not in its view, so a rebuild of the view reads the same words; they reach a standby with the
//! settings and move with an export.
//!
//! What the words decide (white/agent-73's Q3 rule, applied failing closed): a route reading names no account, so a reading of group
//! `G` for kind `K` on machine `M` counts only while some word in force on (`M`, `K`) names `G`, and only if it was observed at or after
//! the newest word the hub recorded for (`M`, `K`) of any account: a set, a change of group or a clear on that machine and kind first
//! drops every reading it could have changed. That moment is the later of the word's signature (the owner device's clock) and the
//! hub's clock when the machine's ok was recorded (agora-ac's S1): a device clock running behind never lets a reading from before the
//! word count. Residual: the reading's time is the node's clock, bounded by the hub's plus `QUOTA_SKEW_MS`, so a node clock that far
//! ahead can still place a reading from just before the word after it. Residuals: a word the hub did not record (signed before this version, or one whose answer
//! the hub never saw: the owner's window sends it again, the machine answers the same word ok, and it is recorded then) leaves that
//! group's readings out until it is; an older group's reading never counts for a newer one.
//!
//! The account ids in these words are the machine's (`acct-` and 16 hex, as an agent's start names its own); they never leave the hub
//! in anything the project view returns.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::store::{EventStore, SqliteStore, StoreError};

/// The settings rows' prefix: `quota.groups.<node>`.
pub(crate) const PREFIX: &str = "quota.groups.";

/// At most this many (kind, account) words per machine, as a machine keeps (`agora_node::quota_groups::MAX_ENTRIES`). Past it the
/// oldest clear goes first, then the oldest word: a dropped word only leaves readings out.
pub(crate) const MAX_WORDS: usize = 256;

/// The owner's newest word for one kind and one account (empty: the default login) on one machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Word {
    pub kind: String,
    pub account: String,
    /// `None`: cleared.
    pub group: Option<String>,
    /// When the owner's device signed it (its clock).
    pub signed_at_ms: u64,
}

impl Word {
    /// The word a group command states, when it has the shape a machine takes (the machine checked the signature and answers ok
    /// only then; this keeps the record to labels whatever it was sent).
    pub(crate) fn of(command: &agora_protocol::v1::command_request::Command) -> Option<Self> {
        use agora_protocol::v1::command_request::Command;
        let word = match command {
            Command::QuotaGroupSet(q) => Word {
                kind: q.kind.clone(),
                account: q.account.clone(),
                group: Some(q.group.clone()),
                signed_at_ms: q.signed_at_ms,
            },
            Command::QuotaGroupClear(q) => Word {
                kind: q.kind.clone(),
                account: q.account.clone(),
                group: None,
                signed_at_ms: q.signed_at_ms,
            },
            _ => return None,
        };
        let label = |s: &str| {
            s.len() <= 64
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        (!word.kind.is_empty()
            && label(&word.kind)
            && label(&word.account)
            && word
                .group
                .as_deref()
                .is_none_or(agora_protocol::quota_share::is_group_name))
        .then_some(word)
    }
}

/// One machine's words.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Machine {
    words: Vec<Word>,
    /// Per kind: the newest moment a word was recorded for it (its signature or the hub's clock then, the later), kept when its word is
    /// dropped.
    since: BTreeMap<String, u64>,
}

impl Machine {
    /// Whether a reading of `group` for `kind` observed at `observed_at_ms` counts (the Q3 rule above).
    pub(crate) fn counts(&self, kind: &str, group: &str, observed_at_ms: u64) -> bool {
        self.words
            .iter()
            .any(|w| w.kind == kind && w.group.as_deref() == Some(group))
            && self
                .since
                .get(kind)
                .is_some_and(|since| observed_at_ms >= *since)
    }

    /// The group in force for `kind` and `account` on this machine, if any.
    pub(crate) fn group_of(&self, kind: &str, account: &str) -> Option<&str> {
        self.words
            .iter()
            .find(|w| w.kind == kind && w.account == account)
            .and_then(|w| w.group.as_deref())
    }

    /// Every word kept, clears included.
    pub(crate) fn words(&self) -> &[Word] {
        &self.words
    }

    /// The (kind, group) of every word in force that names a group.
    pub(crate) fn groups(&self) -> impl Iterator<Item = (&str, &str)> {
        self.words
            .iter()
            .filter_map(|w| Some((w.kind.as_str(), w.group.as_deref()?)))
    }

    /// Records `word` when it is newer than the word in force for its (kind, account), at the hub's `now_ms`; whether anything changed.
    fn record(&mut self, word: Word, now_ms: u64) -> bool {
        let at = self
            .words
            .iter()
            .position(|w| w.kind == word.kind && w.account == word.account);
        if at.is_some_and(|i| self.words[i].signed_at_ms >= word.signed_at_ms) {
            return false;
        }
        let since = self.since.entry(word.kind.clone()).or_default();
        *since = (*since).max(word.signed_at_ms).max(now_ms);
        match at {
            Some(i) => self.words[i] = word,
            None => {
                if self.words.len() >= MAX_WORDS {
                    let oldest = |clears_only: bool| {
                        self.words
                            .iter()
                            .enumerate()
                            .filter(|(_, w)| !clears_only || w.group.is_none())
                            .min_by_key(|(_, w)| w.signed_at_ms)
                            .map(|(i, _)| i)
                    };
                    if let Some(i) = oldest(true).or_else(|| oldest(false)) {
                        self.words.remove(i);
                    }
                }
                self.words.push(word);
            }
        }
        true
    }

    /// The row's bytes: `{"words":[{"kind","account","group" (null: cleared),"signed_at_ms"}],"since":{kind: ms}}`.
    fn to_json(&self) -> Vec<u8> {
        let words: Vec<Value> = self
            .words
            .iter()
            .map(|w| {
                json!({
                    "kind": w.kind,
                    "account": w.account,
                    "group": w.group,
                    "signed_at_ms": w.signed_at_ms,
                })
            })
            .collect();
        json!({ "words": words, "since": self.since })
            .to_string()
            .into_bytes()
    }

    /// A row as [`Self::to_json`] writes it; `None` for anything else (the caller keeps no word then).
    fn from_json(bytes: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(bytes).ok()?;
        let text = |w: &Value, k: &str| w.get(k)?.as_str().map(str::to_string);
        let words = v
            .get("words")?
            .as_array()?
            .iter()
            .map(|w| {
                Some(Word {
                    kind: text(w, "kind")?,
                    account: text(w, "account")?,
                    group: match w.get("group")? {
                        Value::Null => None,
                        g => Some(g.as_str()?.to_string()),
                    },
                    signed_at_ms: w.get("signed_at_ms")?.as_u64()?,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let since = v
            .get("since")?
            .as_object()?
            .iter()
            .map(|(k, at)| Some((k.clone(), at.as_u64()?)))
            .collect::<Option<BTreeMap<_, _>>>()?;
        Some(Machine { words, since })
    }
}

fn key(node: &str) -> String {
    format!("{PREFIX}{node}")
}

/// `node`'s words as the hub recorded them; none when none were, or the row does not read (then no reading counts for a group).
pub(crate) fn machine(store: &SqliteStore, node: &str) -> Result<Machine, StoreError> {
    Ok(store
        .setting(&key(node))?
        .and_then(|b| Machine::from_json(&b))
        .unwrap_or_default())
}

/// Records a word `node` took (it answered the command ok) at the hub's `now_ms`; whether it changed what is kept. The caller holds
/// the hub's lock, so two answers never write over each other.
pub(crate) fn record(
    store: &SqliteStore,
    node: &str,
    word: Word,
    now_ms: u64,
) -> Result<bool, StoreError> {
    let mut kept = machine(store, node)?;
    if !kept.record(word, now_ms) {
        return Ok(false);
    }
    store.set_setting(&key(node), &kept.to_json())?;
    Ok(true)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn set(kind: &str, account: &str, group: &str, at: u64) -> Word {
        Word {
            kind: kind.into(),
            account: account.into(),
            group: Some(group.into()),
            signed_at_ms: at,
        }
    }

    fn clear(kind: &str, account: &str, at: u64) -> Word {
        Word {
            kind: kind.into(),
            account: account.into(),
            group: None,
            signed_at_ms: at,
        }
    }

    #[test]
    fn a_reading_counts_only_for_a_group_in_force_and_after_the_newest_word() {
        let store = SqliteStore::open_in_memory().unwrap();
        let cc = "claude-code";
        // Nothing recorded: no group reading counts.
        assert!(!machine(&store, "n1").unwrap().counts(cc, "team-max", 500));
        assert!(record(&store, "n1", set(cc, "acct-1", "team-max", 100), 0).unwrap());
        let m = machine(&store, "n1").unwrap();
        assert!(m.counts(cc, "team-max", 100));
        assert!(!m.counts(cc, "team-max", 99), "observed before the word");
        assert!(!m.counts(cc, "solo", 200), "a group no word names");
        assert!(!m.counts("codex", "team-max", 200), "another kind");
        assert!(
            !machine(&store, "n2").unwrap().counts(cc, "team-max", 200),
            "another machine"
        );
        assert_eq!(m.group_of(cc, "acct-1"), Some("team-max"));
        // The same word again, and an older one, change nothing.
        assert!(!record(&store, "n1", set(cc, "acct-1", "team-max", 100), 0).unwrap());
        assert!(!record(&store, "n1", set(cc, "acct-1", "solo", 50), 0).unwrap());
        // A second account joins the group: readings from before that word stop counting until a newer one.
        assert!(record(&store, "n1", set(cc, "acct-2", "team-max", 300), 0).unwrap());
        let m = machine(&store, "n1").unwrap();
        assert!(!m.counts(cc, "team-max", 200));
        assert!(m.counts(cc, "team-max", 300));
        // A clear of one account keeps the other's group, from the clear's time.
        assert!(record(&store, "n1", clear(cc, "acct-1", 400), 0).unwrap());
        let m = machine(&store, "n1").unwrap();
        assert!(!m.counts(cc, "team-max", 350));
        assert!(m.counts(cc, "team-max", 400));
        assert_eq!(m.group_of(cc, "acct-1"), None);
        // The last account moves to another group: the old group no longer counts at all.
        assert!(record(&store, "n1", set(cc, "acct-2", "solo", 500), 0).unwrap());
        let m = machine(&store, "n1").unwrap();
        assert!(!m.counts(cc, "team-max", 600));
        assert!(m.counts(cc, "solo", 500) && !m.counts(cc, "solo", 499));
        // A device clock behind the hub's: the word counts from when the hub recorded it, never from its earlier signature.
        assert!(record(&store, "n4", set(cc, "acct-1", "team-max", 100), 1_000).unwrap());
        let m = machine(&store, "n4").unwrap();
        assert!(!m.counts(cc, "team-max", 999) && m.counts(cc, "team-max", 1_000));
        // A row that does not read is no word.
        store.set_setting("quota.groups.n3", b"{").unwrap();
        assert_eq!(machine(&store, "n3").unwrap(), Machine::default());
    }

    #[test]
    fn a_machine_keeps_a_bounded_number_of_words_and_never_loses_its_newest_time() {
        let mut m = Machine::default();
        let cc = "claude-code";
        m.record(clear(cc, "acct-old", 1), 0);
        for i in 0..MAX_WORDS as u64 {
            m.record(set(cc, &format!("acct-{i}"), "team-max", 10 + i), 0);
        }
        assert_eq!(m.words.len(), MAX_WORDS);
        assert!(
            m.words.iter().all(|w| w.group.is_some()),
            "the clear went first"
        );
        m.record(set(cc, "acct-new", "solo", 5_000), 0);
        assert_eq!(m.words.len(), MAX_WORDS);
        assert_eq!(m.group_of(cc, "acct-0"), None, "then the oldest word");
        assert!(!m.counts(cc, "team-max", 4_999));
        assert!(m.counts(cc, "team-max", 5_000));
    }

    #[test]
    fn only_a_group_command_with_labels_is_a_word() {
        use agora_protocol::v1::command_request::Command;
        use agora_protocol::v1::{QuotaGroupClear, QuotaGroupSet, TerminalResize};
        let sent = QuotaGroupSet {
            kind: "claude-code".into(),
            account: "acct-0123456789abcdef".into(),
            group: "team-max".into(),
            signed_at_ms: 7,
            ..Default::default()
        };
        assert_eq!(
            Word::of(&Command::QuotaGroupSet(sent.clone())),
            Some(set("claude-code", "acct-0123456789abcdef", "team-max", 7))
        );
        let cleared = QuotaGroupClear {
            kind: "claude-code".into(),
            signed_at_ms: 8,
            ..Default::default()
        };
        assert_eq!(
            Word::of(&Command::QuotaGroupClear(cleared)),
            Some(clear("claude-code", "", 8))
        );
        for bad in [
            QuotaGroupSet {
                group: "Team Max".into(),
                ..sent.clone()
            },
            QuotaGroupSet {
                kind: String::new(),
                ..sent.clone()
            },
            QuotaGroupSet {
                account: "a@b.c".into(),
                ..sent.clone()
            },
        ] {
            assert_eq!(Word::of(&Command::QuotaGroupSet(bad)), None);
        }
        assert_eq!(
            Word::of(&Command::TerminalResize(TerminalResize::default())),
            None
        );
    }
}
