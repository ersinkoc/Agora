//! A bounded receipt journal. Accepting or forwarding one delivery changes one
//! durable slot. A forwarded slot past retention can be reused.

use std::{
    fs, io,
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
const ARCHIVE: &str = "github-webhook-inbox.json.migrated";
const VERSION: &[u8] = b"1\n";
const MIGRATED: &[u8] = b"1 migrated\n";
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

fn remove_temporaries(dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let base = name
            .to_str()
            .and_then(agora_platform::split_temporary)
            .and_then(|(base, _)| base.strip_suffix(".receipt"));
        if base.is_some_and(|index| {
            index.len() == 4
                && index.bytes().all(|byte| byte.is_ascii_digit())
                && index
                    .parse::<usize>()
                    .is_ok_and(|index| index < MAX_RECEIPTS)
        }) {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

fn archive_legacy(data: &Path, migrated: bool) -> io::Result<()> {
    let legacy = data.join(LEGACY);
    match fs::symlink_metadata(&legacy) {
        Ok(meta) if !meta.is_file() || meta.file_type().is_symlink() || !migrated => {
            crate::log_line!("github.webhook_legacy_inbox_reappeared");
            return Err(invalid());
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    let archive = data.join(ARCHIVE);
    if let Err(error) = agora_platform::rename_no_replace(&legacy, &archive) {
        if error.kind() == io::ErrorKind::AlreadyExists {
            crate::log_line!("github.webhook_legacy_inbox_reappeared");
        }
        return Err(error);
    }
    agora_platform::sync_parent_dir(&archive);
    Ok(())
}

fn migrate(data: &Path, dir: &Path, ready: &Path) -> io::Result<bool> {
    let (entries, migrated) = match agora_platform::read_small_regular_file_no_follow(
        &data.join(LEGACY),
        MAX_INBOX_BYTES,
    ) {
        Ok(bytes) => (
            serde_json::from_slice::<Vec<LegacyEntry>>(&bytes).map_err(io::Error::other)?,
            true,
        ),
        Err(error) if error.kind() == io::ErrorKind::NotFound => (Vec::new(), false),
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
    let marker = if migrated { MIGRATED } else { VERSION };
    agora_platform::write_private_durable(ready, marker)?;
    Ok(migrated)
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
        remove_temporaries(&dir)?;
        let ready = data.join(READY);
        let migrated = match agora_platform::read_small_regular_file_no_follow(&ready, 16) {
            Ok(bytes) if bytes == VERSION => false,
            Ok(bytes) if bytes == MIGRATED => true,
            Ok(_) => return Err(invalid()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => migrate(data, &dir, &ready)?,
            Err(error) => return Err(error),
        };
        let mut slots = Vec::new();
        let mut sequences = std::collections::BTreeSet::new();
        for index in 0..MAX_RECEIPTS {
            match Slot::read(&slot_path(&dir, index)) {
                Ok(slot) if slots.len() == index && sequences.insert(slot.sequence) => {
                    slots.push(slot);
                }
                Ok(_) => {
                    crate::log_line!("github.webhook_inbox_damaged: slot {index}");
                    return Err(invalid());
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        let next_sequence = sequences
            .last()
            .map_or(Some(0), |seq| seq.checked_add(1))
            .ok_or_else(invalid)?;
        archive_legacy(data, migrated)?;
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

#[cfg(test)]
fn fixture(index: usize) -> GitHubDeliveryObserved {
    GitHubDeliveryObserved {
        repository_id: 14,
        installation_id: 25,
        delivery_id: format!("fixture-{index}"),
        body_sha256: index.to_le_bytes().to_vec(),
        fact: Some(agora_protocol::v1::GitHubDeliveryFact {
            received_at_ms: 1,
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
impl Inbox {
    pub(super) fn full_of_pending_fixtures(data: &Path) -> Self {
        let mut inbox = Self::open(data).unwrap();
        // Exercise capacity without issuing 2,048 durable writes in the unit test.
        inbox.slots.extend((0..MAX_RECEIPTS).map(|index| Slot {
            sequence: index as u64,
            receipt: fixture(index),
            forwarded: false,
        }));
        inbox.next_sequence = MAX_RECEIPTS as u64;
        inbox
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "agora-webhook-journal-{}-{name}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn webhook_journal_reuses_only_expired_forwarded_slots() {
        let data = test_dir("retention");
        let mut inbox = Inbox::full_of_pending_fixtures(&data);
        let arriving = fixture(MAX_RECEIPTS);
        let now = RETENTION_MS + 2;
        assert_eq!(
            inbox.enqueue(arriving.clone(), now).unwrap_err().kind(),
            io::ErrorKind::StorageFull
        );
        assert_eq!(inbox.slots[0].receipt, fixture(0));
        assert!(inbox.forward_one(|_| Ok(())).unwrap());
        assert_eq!(
            inbox
                .enqueue(arriving.clone(), RETENTION_MS)
                .unwrap_err()
                .kind(),
            io::ErrorKind::StorageFull
        );
        inbox.enqueue(arriving.clone(), now).unwrap();
        assert_eq!(inbox.len(), MAX_RECEIPTS);
        assert_eq!(inbox.slots[1].receipt, fixture(1));
        let replaced = Slot::read(&slot_path(&inbox.dir, 0)).unwrap();
        assert_eq!(replaced.receipt, arriving);
        assert!(!replaced.forwarded);
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn webhook_journal_resumes_migration_and_archives_the_source() {
        let data = test_dir("interrupted");
        write_legacy_fixture(&data, [(fixture(0), false), (fixture(1), true)].into_iter()).unwrap();
        let dir = data.join(DIRECT);
        agora_platform::ensure_private_dir(&dir).unwrap();
        let partial = Slot {
            sequence: 0,
            receipt: fixture(0),
            forwarded: false,
        };
        partial.persist(&slot_path(&dir, 0), false).unwrap();
        let temp = dir.join("0001.receipt.tmp-999-1");
        fs::write(&temp, b"partial temporary").unwrap();
        assert!(!data.join(READY).exists());
        let inbox = Inbox::open(&data).unwrap();
        assert!(!temp.exists());
        assert!(data.join(ARCHIVE).exists());
        assert!(!data.join(LEGACY).exists());
        // Also recover when the ready marker survived but archiving had not happened.
        fs::rename(data.join(ARCHIVE), data.join(LEGACY)).unwrap();
        drop(inbox);
        let mut inbox = Inbox::open(&data).unwrap();
        assert!(data.join(ARCHIVE).exists());
        assert!(!data.join(LEGACY).exists());
        assert!(inbox
            .forward_one(|receipt| {
                assert_eq!(receipt, fixture(0));
                Ok(())
            })
            .unwrap());
        assert!(!inbox.forward_one(|_| panic!("already forwarded")).unwrap());

        write_legacy_fixture(&data, [(fixture(2), false)].into_iter()).unwrap();
        assert!(Inbox::open(&data).is_err());
        assert!(data.join(LEGACY).exists());
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn webhook_journal_replays_when_the_forwarding_mark_was_not_saved() {
        let data = test_dir("unmarked");
        let mut inbox = Inbox::open(&data).unwrap();
        inbox.enqueue(fixture(0), 1).unwrap();
        // Interrupt the mark after the sink has accepted the receipt.
        inbox.dir = data.join("unavailable");
        let mut forwarded = Vec::new();
        assert!(inbox
            .forward_one(|receipt| {
                forwarded.push(receipt);
                Ok(())
            })
            .is_err());
        drop(inbox);
        let mut inbox = Inbox::open(&data).unwrap();
        assert!(inbox
            .forward_one(|receipt| {
                forwarded.push(receipt);
                Ok(())
            })
            .unwrap());
        assert_eq!(forwarded, [fixture(0), fixture(0)]);
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn webhook_journal_refuses_a_gap_and_preserves_later_slots() {
        let data = test_dir("gap");
        let mut inbox = Inbox::open(&data).unwrap();
        inbox.enqueue(fixture(0), 1).unwrap();
        inbox.enqueue(fixture(1), 1).unwrap();
        fs::remove_file(slot_path(&inbox.dir, 0)).unwrap();
        assert!(Inbox::open(&data).is_err());
        assert_eq!(
            Slot::read(&slot_path(&inbox.dir, 1)).unwrap().receipt,
            fixture(1)
        );
        fs::remove_dir_all(data).unwrap();
    }
}
