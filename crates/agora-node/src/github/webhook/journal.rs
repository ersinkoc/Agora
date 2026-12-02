//! A bounded receipt journal. Accepting or forwarding one delivery changes one
//! durable slot. A forwarded slot past retention can be reused.

use std::{
    io,
    path::{Path, PathBuf},
};

use agora_protocol::v1::GitHubDeliveryObserved;
use prost::Message;
use serde::Deserialize;

pub(super) const MAX_RECEIPTS: usize = 2048;
pub(super) const RETENTION_MS: u64 = 30 * 24 * 60 * 60 * 1000;
const MAX_INBOX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_SLOT_BYTES: u64 = MAX_INBOX_BYTES / MAX_RECEIPTS as u64;
const DIRECT: &str = "github-webhook-inbox-v1";
const READY: &str = "github-webhook-inbox-v1.ready";
const LEGACY: &str = "github-webhook-inbox.json";
const VERSION: &[u8] = b"1\n";
const HEADER_BYTES: usize = 9;

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct LegacyEntry {
    receipt: Vec<u8>,
    forwarded: bool,
}

struct Slot {
    sequence: u64,
    receipt: GitHubDeliveryObserved,
    forwarded: bool,
}

impl Slot {
    fn read(path: &Path) -> io::Result<Self> {
        let bytes = agora_platform::read_small_regular_file_no_follow(path, MAX_SLOT_BYTES)?;
        let (header, receipt) = bytes.split_at_checked(HEADER_BYTES).ok_or_else(invalid)?;
        let sequence = u64::from_le_bytes(header[..8].try_into().map_err(|_| invalid())?);
        let forwarded = match header[8] {
            0 => false,
            1 => true,
            _ => return Err(invalid()),
        };
        Ok(Self {
            sequence,
            receipt: GitHubDeliveryObserved::decode(receipt).map_err(io::Error::other)?,
            forwarded,
        })
    }

    fn persist(&self, path: &Path, forwarded: bool) -> io::Result<()> {
        let mut bytes = Vec::with_capacity(HEADER_BYTES + self.receipt.encoded_len());
        bytes.extend(self.sequence.to_le_bytes());
        bytes.push(u8::from(forwarded));
        self.receipt.encode(&mut bytes).map_err(io::Error::other)?;
        if bytes.len() as u64 > MAX_SLOT_BYTES {
            return Err(io::Error::from(io::ErrorKind::StorageFull));
        }
        agora_platform::write_private_durable(path, &bytes)
    }

    fn expired(&self, now: u64) -> bool {
        self.forwarded
            && self
                .receipt
                .fact
                .as_ref()
                .is_some_and(|fact| now.saturating_sub(fact.received_at_ms) > RETENTION_MS)
    }

    fn matches(&self, receipt: &GitHubDeliveryObserved) -> bool {
        self.receipt.repository_id == receipt.repository_id
            && self.receipt.installation_id == receipt.installation_id
            && (self.receipt.delivery_id == receipt.delivery_id
                || self.receipt.body_sha256 == receipt.body_sha256)
    }
}

fn invalid() -> io::Error {
    io::Error::from(io::ErrorKind::InvalidData)
}

fn slot_path(dir: &Path, index: usize) -> PathBuf {
    dir.join(format!("{index:04}.receipt"))
}

fn migrate(data: &Path, dir: &Path, ready: &Path) -> io::Result<()> {
    let entries = match agora_platform::read_small_regular_file_no_follow(
        &data.join(LEGACY),
        MAX_INBOX_BYTES,
    ) {
        Ok(bytes) => {
            serde_json::from_slice::<Vec<LegacyEntry>>(&bytes).map_err(io::Error::other)?
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error),
    };
    if entries.len() > MAX_RECEIPTS {
        return Err(invalid());
    }
    for (index, entry) in entries.into_iter().enumerate() {
        let slot = Slot {
            sequence: index as u64,
            receipt: GitHubDeliveryObserved::decode(entry.receipt.as_slice())
                .map_err(io::Error::other)?,
            forwarded: entry.forwarded,
        };
        slot.persist(&slot_path(dir, index), slot.forwarded)?;
    }
    // The old snapshot remains a migration source until every slot is durable.
    // Publishing the marker in the data directory also syncs the new directory's name.
    agora_platform::write_private_durable(ready, VERSION)
}

pub(super) struct Inbox {
    dir: PathBuf,
    slots: Vec<Slot>,
    next_sequence: u64,
}

impl Inbox {
    pub(super) fn open(data: &Path) -> io::Result<Self> {
        let dir = data.join(DIRECT);
        agora_platform::ensure_private_dir(&dir)?;
        let ready = data.join(READY);
        match agora_platform::read_small_regular_file_no_follow(&ready, 16) {
            Ok(bytes) if bytes == VERSION => {}
            Ok(_) => return Err(invalid()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => migrate(data, &dir, &ready)?,
            Err(error) => return Err(error),
        }
        let mut slots = Vec::new();
        let mut sequences = std::collections::BTreeSet::new();
        for index in 0..MAX_RECEIPTS {
            match Slot::read(&slot_path(&dir, index)) {
                Ok(slot) if slots.len() == index && sequences.insert(slot.sequence) => {
                    slots.push(slot);
                }
                Ok(_) => return Err(invalid()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        let next_sequence = sequences
            .last()
            .map_or(Some(0), |seq| seq.checked_add(1))
            .ok_or_else(invalid)?;
        Ok(Self {
            dir,
            slots,
            next_sequence,
        })
    }

    pub(super) fn enqueue(&mut self, receipt: GitHubDeliveryObserved, now: u64) -> io::Result<()> {
        let mut expired = None;
        for (index, slot) in self.slots.iter().enumerate() {
            if slot.expired(now) {
                expired.get_or_insert(index);
            } else if slot.matches(&receipt) {
                return Ok(());
            }
        }
        let index = if self.slots.len() < MAX_RECEIPTS {
            self.slots.len()
        } else {
            expired.ok_or_else(|| io::Error::from(io::ErrorKind::StorageFull))?
        };
        let next_sequence = self.next_sequence.checked_add(1).ok_or_else(invalid)?;
        let slot = Slot {
            sequence: self.next_sequence,
            receipt,
            forwarded: false,
        };
        slot.persist(&slot_path(&self.dir, index), false)?;
        if index == self.slots.len() {
            self.slots.push(slot);
        } else {
            self.slots[index] = slot;
        }
        self.next_sequence = next_sequence;
        Ok(())
    }

    pub(super) fn forward_one(
        &mut self,
        forward: impl FnOnce(GitHubDeliveryObserved) -> io::Result<()>,
    ) -> io::Result<bool> {
        let Some((index, slot)) = self
            .slots
            .iter_mut()
            .enumerate()
            .filter(|(_, slot)| !slot.forwarded)
            .min_by_key(|(_, slot)| slot.sequence)
        else {
            return Ok(false);
        };
        forward(slot.receipt.clone())?;
        slot.persist(&slot_path(&self.dir, index), true)?;
        slot.forwarded = true;
        Ok(true)
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.slots.len()
    }
}

#[cfg(test)]
pub(super) fn write_legacy_fixture(
    data: &Path,
    entries: impl Iterator<Item = (GitHubDeliveryObserved, bool)>,
) -> io::Result<usize> {
    let entries: Vec<_> = entries
        .map(|(receipt, forwarded)| LegacyEntry {
            receipt: receipt.encode_to_vec(),
            forwarded,
        })
        .collect();
    let bytes = serde_json::to_vec(&entries).map_err(io::Error::other)?;
    agora_platform::write_private_durable(&data.join(LEGACY), &bytes)?;
    Ok(bytes.len())
}
