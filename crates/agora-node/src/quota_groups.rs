//! ADR-0156 slice 1 (t-2154): the owner's quota groups for this machine (decision 3), as the owner's devices signed them
//! (`QuotaGroupSet`, `QuotaGroupClear`; checked by [`crate::grants::Grants::quota_group_action`]). One word per (kind, account): the
//! newest one the owner signed. A clear is kept as that word, so an older set cannot come back. The account id stays on this machine;
//! only the group leaves it, in a `QuotaRouteObserved`. Kept in `<data>/quota-groups.json`, private to the node's user. Only a node
//! whose policy has `quota.share_to_projects` on holds one (the command is a missing capability otherwise).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use agora_protocol::error::{Error, ErrorCode};
use agora_protocol::v1;
use serde::{Deserialize, Serialize};

/// The file, in the node's data folder.
pub const FILE: &str = "quota-groups.json";

/// At most this many (kind, account) words. When it is full, a word for a new pair first drops the clears older than the signature
/// window (no older set could pass that window any more, so the clear has nothing left to hold back); with none, it is refused
/// (`node.resource_limit`).
pub const MAX_ENTRIES: usize = 256;

/// The owner's newest word for one kind and one account (empty: the default login).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub kind: String,
    pub account: String,
    /// `None`: cleared.
    pub group: Option<String>,
    /// When the owner's device signed it (its clock).
    pub signed_at_ms: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    entries: Vec<Entry>,
}

/// The node's quota groups.
pub struct QuotaGroups {
    file: PathBuf,
    grants: Arc<crate::grants::Grants>,
    entries: Mutex<Vec<Entry>>,
}

/// What the store did with a word the signature check let through.
#[derive(Debug, PartialEq, Eq)]
pub enum Applied {
    /// It is now the word in force.
    Changed,
    /// The same word was in force already (a retry): nothing changed.
    Same,
}

impl QuotaGroups {
    /// Reads `<data>/quota-groups.json`. A missing file is no group; a file that cannot be read or parsed is no group too, written to
    /// the node's log: every reading is then `mixed` or the machine's own entry, never a guessed group (the owner signs the groups again).
    pub fn open(data_dir: &Path, grants: Arc<crate::grants::Grants>) -> Self {
        let file = data_dir.join(FILE);
        let entries = match std::fs::read(&file) {
            Ok(bytes) => match serde_json::from_slice::<Saved>(&bytes) {
                Ok(s) => s.entries,
                Err(e) => {
                    crate::log_line!(
                        "{}: not read ({e}); no quota group is in force",
                        file.display()
                    );
                    Vec::new()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                crate::log_line!(
                    "{}: not read ({e}); no quota group is in force",
                    file.display()
                );
                Vec::new()
            }
        };
        Self {
            file,
            grants,
            entries: Mutex::new(entries),
        }
    }

    /// Applies a `QuotaGroupSet` after its signature is checked.
    pub fn set(&self, q: &v1::QuotaGroupSet, now: u64) -> Result<Applied, Error> {
        self.grants.quota_group_action(
            &q.kind,
            &q.account,
            Some(&q.group),
            q.signed_at_ms,
            &q.nonce,
            &q.signer_device_id,
            &q.signature,
            now,
        )?;
        self.apply(
            Entry {
                kind: q.kind.clone(),
                account: q.account.clone(),
                group: Some(q.group.clone()),
                signed_at_ms: q.signed_at_ms,
            },
            now,
        )
    }

    /// Applies a `QuotaGroupClear` after its signature is checked.
    pub fn clear(&self, q: &v1::QuotaGroupClear, now: u64) -> Result<Applied, Error> {
        self.grants.quota_group_action(
            &q.kind,
            &q.account,
            None,
            q.signed_at_ms,
            &q.nonce,
            &q.signer_device_id,
            &q.signature,
            now,
        )?;
        self.apply(
            Entry {
                kind: q.kind.clone(),
                account: q.account.clone(),
                group: None,
                signed_at_ms: q.signed_at_ms,
            },
            now,
        )
    }

    /// The newest word wins. An older one than the word in force is refused (`protocol.invalid_message`, `field: signed_at_ms`); the
    /// same word again is a retry and changes nothing; another word signed at the same moment is refused too (one moment, one word).
    /// The file is written before the word is in force here: a word that could not be kept is refused (`internal`).
    fn apply(&self, entry: Entry, now: u64) -> Result<Applied, Error> {
        let stale = || Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "signed_at_ms");
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let at = entries
            .iter()
            .position(|e| e.kind == entry.kind && e.account == entry.account);
        if let Some(i) = at {
            let current = &entries[i];
            if *current == entry {
                return Ok(Applied::Same);
            }
            if entry.signed_at_ms <= current.signed_at_ms {
                return Err(stale());
            }
        } else if entries.len() >= MAX_ENTRIES
            && !entries.iter().any(|e| {
                e.group.is_none()
                    && e.signed_at_ms
                        .saturating_add(crate::grants::QUOTA_GROUP_WINDOW_MS)
                        < now
            })
        {
            return Err(Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", "quota_groups")
                .with("limit", i64::try_from(MAX_ENTRIES).unwrap_or(i64::MAX)));
        }
        let mut next = entries.clone();
        match at {
            Some(i) => next[i] = entry,
            None => {
                if next.len() >= MAX_ENTRIES {
                    next.retain(|e| {
                        e.group.is_some()
                            || e.signed_at_ms
                                .saturating_add(crate::grants::QUOTA_GROUP_WINDOW_MS)
                                >= now
                    });
                }
                next.push(entry);
            }
        }
        let bytes = serde_json::to_vec_pretty(&Saved {
            entries: next.clone(),
        })
        .map_err(|_| Error::new(ErrorCode::Internal))?;
        agora_platform::write_private_durable(&self.file, &bytes)
            .map_err(|_| Error::new(ErrorCode::Internal))?;
        *entries = next;
        Ok(Applied::Changed)
    }

    /// The group in force for one kind and account (empty: the default login), with when the owner signed it, or `None` (no group, or
    /// cleared). What a reading is pinned to when it is observed (implementation note 9).
    pub fn group_of(&self, kind: &str, account: &str) -> Option<(String, u64)> {
        let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries
            .iter()
            .find(|e| e.kind == kind && e.account == account)
            .and_then(|e| e.group.clone().map(|g| (g, e.signed_at_ms)))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // unwrap and expect are allowed in tests
mod tests;
