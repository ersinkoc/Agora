//! ADR-0164's in-memory ciphertext shelf. The command boundary must authenticate the person and
//! device and supply the current, verified membership. This store holds no enrollment keys.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use agora_protocol::v1::{
    self, clipboard_command::Operation, clipboard_result::Result as Reply, ClipboardEntry,
    ClipboardListResult, ClipboardPut, ClipboardPutResult,
};
use agora_protocol::{Error, ErrorCode};
use prost::Message;
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::Connection;

const TTL_MS: u64 = 15 * 60 * 1000;
const MAX_ITEMS: usize = 10;
const MAX_RECENT_IDS: usize = 4096;
const MAX_ACCOUNTS: usize = 64;
const MAX_RECIPIENTS: usize = 12;
const MAX_BODY_BYTES: usize = 64 * 1024 + 128;
const MAX_PREVIEW_BYTES: usize = 4 * 1024 + 28;
const MAX_KEY_BYTES: usize = 1024;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ShelfError {
    Capacity,
    InvalidItem,
    StaleClear,
    StaleMembership,
}

struct Item {
    id: Vec<u8>,
    created_ms: u64,
    expires_ms: u64,
    preview: Vec<u8>,
    body: Vec<u8>,
    keys: BTreeMap<String, Vec<u8>>,
}

impl Item {
    fn for_device(&self, device: &str, body: bool) -> Option<ClipboardEntry> {
        Some(ClipboardEntry {
            item_id: self.id.clone(),
            created_at_ms: self.created_ms,
            expires_at_ms: self.expires_ms,
            sealed_preview: self.preview.clone(),
            sealed_key: self.keys.get(device)?.clone(),
            sealed_body: if body { self.body.clone() } else { Vec::new() },
        })
    }
}

struct Account {
    generation: u64,
    last_seen_ms: u64,
    items: VecDeque<Item>,
    recent_ids: BTreeMap<Vec<u8>, (u64, ring::digest::Digest)>,
}

/// A checked server-side snapshot of the person's currently enrolled devices.
pub(crate) struct Membership<'a> {
    pub(crate) revision: u64,
    pub(crate) devices: &'a BTreeSet<String>,
}

#[derive(Default)]
pub(crate) struct Shelf {
    accounts: BTreeMap<String, Account>,
    generation: u64,
}

const MAX_COMMAND_BYTES: usize = MAX_BODY_BYTES + MAX_PREVIEW_BYTES + 16 * 1024;
const MAX_NONCES: usize = 16_384;
const MAX_PENDING: usize = MAX_RECIPIENTS * 2;
const PROOF_TTL_MS: u64 = 120_000;
const CLOCK_SKEW_MS: u64 = 30_000;

#[derive(Default)]
struct Live {
    shelf: Shelf,
    nonces: BTreeMap<(String, Vec<u8>), u64>,
}

pub(crate) struct Clipboard {
    live: Mutex<Live>,
    audience: OnceLock<Option<[u8; 32]>>,
    rates: crate::dispatch::WriteRates,
}

impl Default for Clipboard {
    fn default() -> Self {
        Self {
            live: Mutex::default(),
            audience: OnceLock::new(),
            rates: crate::dispatch::WriteRates::new(120, Duration::from_secs(60)),
        }
    }
}

fn invalid(field: &'static str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

fn forbidden() -> Error {
    Error::new(ErrorCode::AuthForbidden).with("action", "clipboard")
}

fn internal() -> Error {
    Error::new(ErrorCode::Internal).with("incident_id", "clipboard")
}

fn shelf_error(error: ShelfError) -> Error {
    match error {
        ShelfError::Capacity => Error::new(ErrorCode::NodeResourceLimit)
            .with("resource", "clipboard_accounts")
            .with("limit", MAX_ACCOUNTS as i64),
        ShelfError::InvalidItem => invalid("clipboard.item"),
        ShelfError::StaleClear => invalid("clipboard.clear_generation"),
        ShelfError::StaleMembership => invalid("clipboard.membership_revision"),
    }
}

fn directory(conn: &Connection, user: &str) -> Result<v1::ClipboardDevicesResult, Error> {
    let mut statement = conn.prepare(
        "SELECT m.device_id, m.public_key, m.approved, m.certificate
         FROM clipboard_members m JOIN user_devices d ON d.device_id = m.device_id AND d.user_id = m.user_id AND d.public_key = m.signing_key
         WHERE m.user_id = ?1 AND d.revoked_ms = 0 ORDER BY m.device_id",
    ).map_err(|_| internal())?;
    let rows = statement
        .query_map([user], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Vec<u8>>(1)?,
                row.get::<_, bool>(2)?,
                row.get::<_, Vec<u8>>(3)?,
            ))
        })
        .map_err(|_| internal())?;
    let mut devices = Vec::new();
    let mut revision = ring::digest::Context::new(&ring::digest::SHA256);
    for row in rows {
        let (device_id, encryption_public_key, enrolled, certificate) =
            row.map_err(|_| internal())?;
        let (approval, approval_proof) = if certificate.is_empty() {
            (None, None)
        } else {
            let command =
                v1::ClipboardCommand::decode(certificate.as_slice()).map_err(|_| internal())?;
            let Some(Operation::Approve(approval)) = command.operation else {
                return Err(internal());
            };
            (Some(approval), command.proof)
        };
        if enrolled {
            revision.update(&(device_id.len() as u64).to_be_bytes());
            revision.update(device_id.as_bytes());
            revision.update(&(encryption_public_key.len() as u64).to_be_bytes());
            revision.update(&encryption_public_key);
        }
        devices.push(v1::ClipboardDevice {
            device_id,
            encryption_public_key,
            enrolled,
            approval,
            approval_proof,
        });
    }
    let digest = revision.finish();
    let prefix = digest.as_ref()[..8].try_into().map_err(|_| internal())?;
    Ok(v1::ClipboardDevicesResult {
        devices,
        membership_revision: u64::from_be_bytes(prefix),
    })
}

impl Clipboard {
    pub(crate) fn expire(&self, now_ms: u64) {
        if let Ok(mut live) = self.live.try_lock() {
            live.shelf.expire(now_ms);
            live.nonces.retain(|_, expiry| *expiry >= now_ms);
        }
    }

    pub(crate) fn command(
        &self,
        store: &crate::store::SqliteStore,
        user: &str,
        request: &v1::ClipboardCommand,
        now_ms: u64,
    ) -> Result<Option<Reply>, Error> {
        if self.rates.admit(user, Instant::now()) != crate::dispatch::Admit::Yes {
            return Err(Error::new(ErrorCode::RateLimited).with("limit", self.rates.max() as i64));
        }
        let audience = self
            .audience
            .get_or_init(|| {
                let mut value = [0; 32];
                SystemRandom::new().fill(&mut value).ok().map(|()| value)
            })
            .as_ref()
            .ok_or_else(internal)?;
        let operation = request
            .operation
            .as_ref()
            .ok_or_else(|| invalid("clipboard.operation"))?;
        if matches!(operation, Operation::Challenge(_)) {
            return Ok(Some(Reply::Challenge(v1::ClipboardChallengeResult {
                audience: audience.to_vec(),
            })));
        }
        let proof = request.proof.as_ref().ok_or_else(forbidden)?;
        if proof.audience.as_slice() != audience
            || !crate::devices::valid_device_id(&proof.device_id)
            || proof.issued_at_ms > now_ms.saturating_add(CLOCK_SKEW_MS)
            || proof.issued_at_ms.saturating_add(PROOF_TTL_MS) < now_ms
            || request.encoded_len() > MAX_COMMAND_BYTES
        {
            return Err(forbidden());
        }
        let bytes = agora_protocol::clipboard::signed_bytes(request).ok_or_else(forbidden)?;
        let mut conn = store.lock().map_err(|_| internal())?;
        let public_key: Vec<u8> = conn.query_row(
            "SELECT public_key FROM user_devices WHERE user_id = ?1 AND device_id = ?2 AND revoked_ms = 0",
            rusqlite::params![user, proof.device_id], |row| row.get(0),
        ).map_err(|_| forbidden())?;
        if !crate::devices::verifies(&public_key, &bytes, &proof.signature) {
            return Err(forbidden());
        }
        let mut live = self.live.lock().map_err(|_| internal())?;
        live.nonces.retain(|_, expiry| *expiry >= now_ms);
        let nonce_key = (proof.device_id.clone(), proof.nonce.clone());
        if live.nonces.len() >= MAX_NONCES || live.nonces.contains_key(&nonce_key) {
            return Err(forbidden());
        }
        live.nonces
            .insert(nonce_key, proof.issued_at_ms.saturating_add(PROOF_TTL_MS));

        let known = directory(&conn, user)?;
        let enrolled: BTreeSet<_> = known
            .devices
            .iter()
            .filter(|d| d.enrolled)
            .map(|d| d.device_id.clone())
            .collect();
        if let Operation::Enroll(enroll) = operation {
            if enroll.encryption_public_key.is_empty()
                || enroll.encryption_public_key.len() > MAX_KEY_BYTES
            {
                return Err(invalid("clipboard.encryption_public_key"));
            }
            if let Some(prior) = known
                .devices
                .iter()
                .find(|d| d.device_id == proof.device_id)
            {
                if prior.encryption_public_key == enroll.encryption_public_key {
                    return Ok(Some(Reply::Devices(known)));
                }
                return Err(invalid("clipboard.encryption_public_key"));
            }
            if known.devices.len() >= MAX_PENDING {
                return Err(forbidden());
            }
            let tx = crate::store::write_tx(&mut conn).map_err(|_| internal())?;
            let first = tx
                .execute(
                    "INSERT INTO clipboard_identities (user_id) VALUES (?1) ON CONFLICT DO NOTHING",
                    [user],
                )
                .map_err(|_| internal())?
                == 1;
            tx.execute(
                "INSERT INTO clipboard_members (user_id, device_id, public_key, signing_key, approved, certificate) VALUES (?1, ?2, ?3, ?4, ?5, X'')",
                rusqlite::params![user, proof.device_id, enroll.encryption_public_key, public_key, first],
            ).map_err(|_| internal())?;
            tx.commit().map_err(|_| internal())?;
            return Ok(Some(Reply::Devices(directory(&conn, user)?)));
        }
        if matches!(operation, Operation::Devices(_))
            && known.devices.iter().any(|d| d.device_id == proof.device_id)
        {
            return Ok(Some(Reply::Devices(known)));
        }
        if !enrolled.contains(&proof.device_id) {
            return Err(forbidden());
        }
        match operation {
            Operation::Approve(approve) => {
                if enrolled.len() >= MAX_RECIPIENTS {
                    return Err(forbidden());
                }
                let updated = conn.execute(
                    "UPDATE clipboard_members SET approved = 1, certificate = ?1 WHERE user_id = ?2
                     AND device_id = ?3 AND public_key = ?4 AND approved = 0
                     AND EXISTS (SELECT 1 FROM user_devices d WHERE d.user_id = ?2 AND d.device_id = ?3 AND d.revoked_ms = 0)",
                    rusqlite::params![request.encode_to_vec(), user, approve.device_id, approve.encryption_public_key],
                ).map_err(|_| internal())?;
                if updated != 1 {
                    return Err(invalid("clipboard.device_id"));
                }
                Ok(Some(Reply::Devices(directory(&conn, user)?)))
            }
            Operation::Revoke(revoke) => {
                conn.execute(
                    "DELETE FROM clipboard_members WHERE user_id = ?1 AND device_id = ?2",
                    rusqlite::params![user, revoke.device_id],
                )
                .map_err(|_| internal())?;
                if let Some(account) = live.shelf.accounts.get_mut(user) {
                    for item in &mut account.items {
                        item.keys.remove(&revoke.device_id);
                    }
                }
                Ok(Some(Reply::Devices(directory(&conn, user)?)))
            }
            Operation::Put(put) => live
                .shelf
                .put(
                    user,
                    put.clone(),
                    &Membership {
                        revision: known.membership_revision,
                        devices: &enrolled,
                    },
                    now_ms,
                )
                .map(Reply::Put)
                .map(Some)
                .map_err(shelf_error),
            Operation::List(_) => live
                .shelf
                .list(user, &proof.device_id, now_ms)
                .map(Reply::List)
                .map(Some)
                .map_err(shelf_error),
            Operation::Take(take) => live
                .shelf
                .take(user, &proof.device_id, &take.item_id, now_ms)
                .map(Reply::Take)
                .map(Some)
                .ok_or_else(|| invalid("clipboard.item_id")),
            Operation::Clear(_) => live
                .shelf
                .clear(user, now_ms)
                .map(|()| None)
                .map_err(shelf_error),
            // ADR-0164 Amendment B: one item off every device; idempotent, so a retry after a lost answer is never a failure.
            Operation::Remove(remove) => Ok(Some(Reply::Remove(v1::ClipboardRemoveResult {
                removed: live.shelf.remove(user, &remove.item_id, now_ms),
            }))),
            Operation::Challenge(_) | Operation::Devices(_) | Operation::Enroll(_) => {
                Err(forbidden())
            }
        }
    }
}

impl Shelf {
    pub(crate) fn expire(&mut self, now_ms: u64) {
        self.accounts.retain(|_, account| {
            account.items.retain(|item| item.expires_ms > now_ms);
            account
                .recent_ids
                .retain(|_, (expires, _)| expires.saturating_add(TTL_MS) > now_ms);
            !account.recent_ids.is_empty() || account.last_seen_ms.saturating_add(TTL_MS) > now_ms
        });
    }

    fn next_generation(&mut self) -> Result<u64, ShelfError> {
        self.generation = self.generation.checked_add(1).ok_or(ShelfError::Capacity)?;
        Ok(self.generation)
    }

    fn account(&mut self, user: &str, now_ms: u64) -> Result<&mut Account, ShelfError> {
        self.expire(now_ms);
        if !self.accounts.contains_key(user) {
            if self.accounts.len() >= MAX_ACCOUNTS {
                return Err(ShelfError::Capacity);
            }
            let generation = self.next_generation()?;
            self.accounts.insert(
                user.to_owned(),
                Account {
                    generation,
                    last_seen_ms: now_ms,
                    items: VecDeque::new(),
                    recent_ids: BTreeMap::new(),
                },
            );
        }
        let account = self.accounts.get_mut(user).ok_or(ShelfError::Capacity)?;
        account.last_seen_ms = now_ms;
        Ok(account)
    }

    pub(crate) fn list(
        &mut self,
        user: &str,
        device: &str,
        now_ms: u64,
    ) -> Result<ClipboardListResult, ShelfError> {
        let account = self.account(user, now_ms)?;
        Ok(ClipboardListResult {
            items: account
                .items
                .iter()
                .filter_map(|item| item.for_device(device, false))
                .collect(),
            clear_generation: account.generation,
        })
    }

    pub(crate) fn take(
        &mut self,
        user: &str,
        device: &str,
        id: &[u8],
        now_ms: u64,
    ) -> Option<ClipboardEntry> {
        self.expire(now_ms);
        self.accounts
            .get(user)?
            .items
            .iter()
            .find(|item| item.id == id)?
            .for_device(device, true)
    }

    pub(crate) fn clear(&mut self, user: &str, now_ms: u64) -> Result<(), ShelfError> {
        let generation = self.next_generation()?;
        let account = self.account(user, now_ms)?;
        account.items.clear();
        account.generation = generation;
        Ok(())
    }

    /// ADR-0164 Amendment B: takes `id` out of `user`'s items, `true` when it was there. The id stays in `recent_ids` (a put of it is
    /// answered with its first expiry and never listed again), and the clear generation stays as it is (other devices' puts in flight are
    /// not refused because of it).
    pub(crate) fn remove(&mut self, user: &str, id: &[u8], now_ms: u64) -> bool {
        self.expire(now_ms);
        let Some(account) = self.accounts.get_mut(user) else {
            return false;
        };
        let before = account.items.len();
        account.items.retain(|item| item.id != id);
        account.items.len() != before
    }

    pub(crate) fn put(
        &mut self,
        user: &str,
        put: ClipboardPut,
        members: &Membership<'_>,
        now_ms: u64,
    ) -> Result<ClipboardPutResult, ShelfError> {
        if put.expected_membership_revision != members.revision {
            return Err(ShelfError::StaleMembership);
        }
        if put.item_id.len() != 16
            || put.sealed_body.is_empty()
            || put.sealed_body.len() > MAX_BODY_BYTES
            || put.sealed_preview.is_empty()
            || put.sealed_preview.len() > MAX_PREVIEW_BYTES
            || put.recipients.is_empty()
            || put.recipients.len() > MAX_RECIPIENTS
            || put
                .recipients
                .iter()
                .any(|r| r.sealed_key.is_empty() || r.sealed_key.len() > MAX_KEY_BYTES)
        {
            return Err(ShelfError::InvalidItem);
        }
        let count = put.recipients.len();
        let keys: BTreeMap<_, _> = put
            .recipients
            .into_iter()
            .map(|r| (r.device_id, r.sealed_key))
            .collect();
        if keys.len() != count || !keys.keys().eq(members.devices.iter()) {
            return Err(ShelfError::InvalidItem);
        }
        let account = self.account(user, now_ms)?;
        if put.expected_clear_generation != account.generation {
            return Err(ShelfError::StaleClear);
        }
        let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
        let mut field = |bytes: &[u8]| {
            digest.update(&(bytes.len() as u64).to_be_bytes());
            digest.update(bytes);
        };
        field(&put.sealed_preview);
        field(&put.sealed_body);
        for (device, key) in &keys {
            field(device.as_bytes());
            field(key);
        }
        let digest = digest.finish();
        if let Some((expires_ms, previous)) = account.recent_ids.get(&put.item_id) {
            if now_ms >= *expires_ms || previous.as_ref() != digest.as_ref() {
                return Err(ShelfError::InvalidItem);
            }
            return Ok(ClipboardPutResult {
                item_id: put.item_id,
                expires_at_ms: *expires_ms,
            });
        }
        if account.recent_ids.len() >= MAX_RECENT_IDS {
            return Err(ShelfError::Capacity);
        }
        let expires_ms = now_ms.saturating_add(TTL_MS);
        let item_id = put.item_id;
        account
            .recent_ids
            .insert(item_id.clone(), (expires_ms, digest));
        account.items.push_front(Item {
            id: item_id.clone(),
            created_ms: now_ms,
            expires_ms,
            preview: put.sealed_preview,
            body: put.sealed_body,
            keys,
        });
        account.items.truncate(MAX_ITEMS);
        Ok(ClipboardPutResult {
            item_id,
            expires_at_ms: expires_ms,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{
        devices::{tests::Key, Devices},
        store::SqliteStore,
    };

    const NOW: u64 = 1_767_000_000_000;

    fn signed(
        key: &Key,
        device_id: &str,
        audience: &[u8],
        nonce: u8,
        operation: Operation,
    ) -> v1::ClipboardCommand {
        let mut request = v1::ClipboardCommand {
            operation: Some(operation),
            proof: Some(v1::ClipboardProof {
                device_id: device_id.into(),
                issued_at_ms: NOW,
                audience: audience.to_vec(),
                nonce: vec![nonce; 16],
                signature: vec![],
            }),
        };
        let bytes = agora_protocol::clipboard::signed_bytes(&request).unwrap();
        request.proof.as_mut().unwrap().signature = key.sign(&bytes);
        request
    }

    fn envelope(revision: u64, generation: u64, recipients: &[&str]) -> ClipboardPut {
        ClipboardPut {
            item_id: vec![1; 16],
            expected_membership_revision: revision,
            expected_clear_generation: generation,
            sealed_body: vec![3; 30],
            sealed_preview: vec![4; 29],
            recipients: recipients
                .iter()
                .enumerate()
                .map(|(index, id)| v1::ClipboardRecipient {
                    device_id: (*id).into(),
                    sealed_key: vec![index as u8; 384],
                })
                .collect(),
        }
    }

    #[test]
    fn only_a_persons_enrolled_devices_get_their_own_wrapped_key() {
        let store = SqliteStore::open_in_memory().unwrap();
        let clipboard = Clipboard::default();
        let first = Key::new();
        let second = Key::new();
        let other = Key::new();
        let devices = Devices::new(&store);
        for (person, id, key) in [
            ("alice", "first", &first),
            ("alice", "second", &second),
            ("bob", "other", &other),
        ] {
            devices
                .register(person, &key.register(id, id, NOW), NOW)
                .unwrap();
        }
        let challenge = v1::ClipboardCommand {
            operation: Some(Operation::Challenge(v1::ClipboardChallenge {})),
            proof: None,
        };
        let Some(Reply::Challenge(challenge)) =
            clipboard.command(&store, "alice", &challenge, NOW).unwrap()
        else {
            panic!("challenge")
        };
        let call = |user, key, id, nonce, operation| {
            clipboard.command(
                &store,
                user,
                &signed(key, id, &challenge.audience, nonce, operation),
                NOW,
            )
        };
        let enroll = |byte| {
            Operation::Enroll(v1::ClipboardEnroll {
                encryption_public_key: vec![byte; 422],
            })
        };
        let Some(Reply::Devices(first_directory)) =
            call("alice", &first, "first", 1, enroll(1)).unwrap()
        else {
            panic!("directory")
        };
        assert!(first_directory.devices[0].enrolled);
        assert!(call(
            "bob",
            &first,
            "first",
            2,
            Operation::List(v1::ClipboardList {})
        )
        .is_err());
        assert!(call(
            "alice",
            &second,
            "second",
            1,
            Operation::List(v1::ClipboardList {})
        )
        .is_err());

        let Some(Reply::Devices(pending)) = call("alice", &second, "second", 2, enroll(2)).unwrap()
        else {
            panic!("directory")
        };
        assert!(
            !pending
                .devices
                .iter()
                .find(|row| row.device_id == "second")
                .unwrap()
                .enrolled
        );
        let approve = v1::ClipboardApprove {
            device_id: "second".into(),
            encryption_public_key: vec![2; 422],
        };
        assert!(call(
            "alice",
            &second,
            "second",
            3,
            Operation::Approve(approve.clone())
        )
        .is_err());
        assert!(call(
            "alice",
            &first,
            "first",
            3,
            Operation::Approve(v1::ClipboardApprove {
                encryption_public_key: vec![3; 422],
                ..approve.clone()
            })
        )
        .is_err());
        let Some(Reply::Devices(approved)) =
            call("alice", &first, "first", 4, Operation::Approve(approve)).unwrap()
        else {
            panic!("directory")
        };
        assert_ne!(
            approved.membership_revision,
            first_directory.membership_revision
        );
        let Some(Reply::List(empty)) = call(
            "alice",
            &first,
            "first",
            5,
            Operation::List(v1::ClipboardList {}),
        )
        .unwrap() else {
            panic!("list")
        };
        let put = envelope(
            approved.membership_revision,
            empty.clear_generation,
            &["first", "second"],
        );
        let request = signed(
            &first,
            "first",
            &challenge.audience,
            6,
            Operation::Put(put.clone()),
        );
        clipboard.command(&store, "alice", &request, NOW).unwrap();
        assert!(clipboard.command(&store, "alice", &request, NOW).is_err());

        let Some(Reply::List(listed)) = call(
            "alice",
            &second,
            "second",
            4,
            Operation::List(v1::ClipboardList {}),
        )
        .unwrap() else {
            panic!("list")
        };
        assert_eq!(listed.items.len(), 1);
        assert!(listed.items[0].sealed_body.is_empty());
        assert_eq!(listed.items[0].sealed_key, put.recipients[1].sealed_key);
        let take = Operation::Take(v1::ClipboardTake {
            item_id: put.item_id,
        });
        let Some(Reply::Take(item)) = call("alice", &second, "second", 5, take.clone()).unwrap()
        else {
            panic!("take")
        };
        assert_eq!(item.sealed_body, put.sealed_body);
        call("bob", &other, "other", 1, enroll(3)).unwrap();
        assert!(call("bob", &other, "other", 2, take.clone()).is_err());
        call(
            "alice",
            &first,
            "first",
            7,
            Operation::Revoke(v1::ClipboardRevoke {
                device_id: "second".into(),
            }),
        )
        .unwrap();
        assert!(call("alice", &second, "second", 6, take).is_err());
        call(
            "alice",
            &first,
            "first",
            8,
            Operation::Revoke(v1::ClipboardRevoke {
                device_id: "first".into(),
            }),
        )
        .unwrap();
        let Some(Reply::Devices(no_bootstrap)) =
            call("alice", &second, "second", 7, enroll(2)).unwrap()
        else {
            panic!("directory")
        };
        assert!(!no_bootstrap.devices.iter().any(|device| device.enrolled));
        assert!(call(
            "alice",
            &second,
            "second",
            8,
            Operation::List(v1::ClipboardList {})
        )
        .is_err());
    }

    /// t-6788 (ADR-0164 "Verification before enabling"): each way a clipboard command is refused, seen at the command itself (the
    /// signed proof, the person, the device, the size, the shelf's two guards), and after all of them the person's shelf is as it was:
    /// no item, the same clear generation, the same membership.
    #[test]
    fn every_refusal_is_seen_at_the_command_and_leaves_the_shelf_as_it_was() {
        let store = SqliteStore::open_in_memory().unwrap();
        let clipboard = Clipboard::default();
        let (first, stranger, other, gone) = (Key::new(), Key::new(), Key::new(), Key::new());
        let devices = Devices::new(&store);
        for (person, id, key) in [
            ("alice", "first", &first),
            ("alice", "stranger", &stranger),
            ("alice", "gone", &gone),
            ("bob", "other", &other),
        ] {
            devices
                .register(person, &key.register(id, id, NOW), NOW)
                .unwrap();
        }
        // A device the person revoked (its row is kept, marked): its signature is no longer taken.
        store
            .lock()
            .unwrap()
            .execute(
                "UPDATE user_devices SET revoked_ms = ?1 WHERE device_id = 'gone'",
                [NOW as i64],
            )
            .unwrap();
        let ask = |user: &str, request: &v1::ClipboardCommand, now| {
            clipboard.command(&store, user, request, now)
        };
        let Some(Reply::Challenge(challenge)) = ask(
            "alice",
            &v1::ClipboardCommand {
                operation: Some(Operation::Challenge(v1::ClipboardChallenge {})),
                proof: None,
            },
            NOW,
        )
        .unwrap() else {
            panic!("challenge")
        };
        let audience = challenge.audience;
        let signed_at = |key: &Key, id: &str, audience: &[u8], at: u64, nonce: u8, op| {
            let mut request = signed(key, id, audience, nonce, op);
            if let Some(proof) = request.proof.as_mut() {
                proof.issued_at_ms = at;
            }
            let bytes = agora_protocol::clipboard::signed_bytes(&request).unwrap();
            request.proof.as_mut().unwrap().signature = key.sign(&bytes);
            request
        };
        let list = || Operation::List(v1::ClipboardList {});
        let Some(Reply::Devices(directory)) = ask(
            "alice",
            &signed(
                &first,
                "first",
                &audience,
                1,
                Operation::Enroll(v1::ClipboardEnroll {
                    encryption_public_key: vec![1; 422],
                }),
            ),
            NOW,
        )
        .unwrap() else {
            panic!("directory")
        };
        let Some(Reply::List(before)) =
            ask("alice", &signed(&first, "first", &audience, 2, list()), NOW).unwrap()
        else {
            panic!("list")
        };
        assert!(before.items.is_empty());
        let put = envelope(
            directory.membership_revision,
            before.clear_generation,
            &["first"],
        );
        let refused = |name: &str, result: Result<Option<Reply>, Error>, code: ErrorCode| {
            let error = result
                .err()
                .unwrap_or_else(|| panic!("{name} was accepted"));
            assert_eq!(error.code, code, "{name}");
        };
        let forbid = || ErrorCode::AuthForbidden;
        let invalid = || ErrorCode::ProtocolInvalidMessage;

        // The proof: another hub's audience, too old, from the future, no proof at all.
        refused(
            "another hub's audience",
            ask("alice", &signed(&first, "first", &[7; 32], 3, list()), NOW),
            forbid(),
        );
        refused(
            "an old proof",
            ask(
                "alice",
                &signed_at(&first, "first", &audience, NOW, 4, list()),
                NOW + PROOF_TTL_MS + 1,
            ),
            forbid(),
        );
        refused(
            "a proof from the future",
            ask(
                "alice",
                &signed_at(
                    &first,
                    "first",
                    &audience,
                    NOW + CLOCK_SKEW_MS + 1,
                    5,
                    list(),
                ),
                NOW,
            ),
            forbid(),
        );
        refused(
            "no proof",
            ask(
                "alice",
                &v1::ClipboardCommand {
                    operation: Some(list()),
                    proof: None,
                },
                NOW,
            ),
            forbid(),
        );
        // Who signs: a device that is not the person's (a hub administrator, or any other person, is a person whose devices these are
        // not), another device's key under this device's name, a device never enrolled.
        refused(
            "another person's device",
            ask("bob", &signed(&first, "first", &audience, 6, list()), NOW),
            forbid(),
        );
        refused(
            "another device's key under this device's name",
            ask("alice", &signed(&other, "first", &audience, 7, list()), NOW),
            forbid(),
        );
        refused(
            "a registered device that was never enrolled",
            ask(
                "alice",
                &signed(&stranger, "stranger", &audience, 8, list()),
                NOW,
            ),
            forbid(),
        );
        refused(
            "a revoked device",
            ask("alice", &signed(&gone, "gone", &audience, 30, list()), NOW),
            forbid(),
        );
        // The size of the whole command, before anything is read.
        let mut huge = put.clone();
        huge.sealed_body = vec![0; MAX_COMMAND_BYTES];
        refused(
            "an oversized command",
            ask(
                "alice",
                &signed(&first, "first", &audience, 9, Operation::Put(huge)),
                NOW,
            ),
            forbid(),
        );
        // The shelf's own guards, through the command: a preview, a key and a recipient list over their limits, a stale membership and
        // a stale clear generation.
        let mut big_preview = put.clone();
        big_preview.sealed_preview = vec![0; MAX_PREVIEW_BYTES + 1];
        let mut big_key = put.clone();
        big_key.recipients[0].sealed_key = vec![0; MAX_KEY_BYTES + 1];
        let mut many = put.clone();
        many.recipients = (0..=MAX_RECIPIENTS)
            .map(|i| v1::ClipboardRecipient {
                device_id: format!("d{i}"),
                sealed_key: vec![1; 8],
            })
            .collect();
        for (n, (name, bad)) in [
            ("an oversized preview", big_preview),
            ("an oversized key", big_key),
            ("too many recipients", many),
        ]
        .into_iter()
        .enumerate()
        {
            refused(
                name,
                ask(
                    "alice",
                    &signed(
                        &first,
                        "first",
                        &audience,
                        10 + n as u8,
                        Operation::Put(bad),
                    ),
                    NOW,
                ),
                invalid(),
            );
        }
        let stale_membership = ClipboardPut {
            expected_membership_revision: put.expected_membership_revision + 1,
            ..put.clone()
        };
        refused(
            "a stale membership",
            ask(
                "alice",
                &signed(
                    &first,
                    "first",
                    &audience,
                    20,
                    Operation::Put(stale_membership),
                ),
                NOW,
            ),
            invalid(),
        );
        let stale_clear = ClipboardPut {
            expected_clear_generation: put.expected_clear_generation + 1,
            ..put.clone()
        };
        refused(
            "a stale clear generation",
            ask(
                "alice",
                &signed(&first, "first", &audience, 21, Operation::Put(stale_clear)),
                NOW,
            ),
            invalid(),
        );
        // A signed command is spent once: the same bytes again are refused, and an unsigned item id nobody put is not found.
        let list_once = signed(&first, "first", &audience, 22, list());
        ask("alice", &list_once, NOW).unwrap();
        refused(
            "a replayed command",
            ask("alice", &list_once, NOW),
            forbid(),
        );

        // After all of it: nothing was put, nothing cleared, nobody enrolled or removed.
        let Some(Reply::List(after)) = ask(
            "alice",
            &signed(&first, "first", &audience, 23, list()),
            NOW,
        )
        .unwrap() else {
            panic!("list")
        };
        assert!(after.items.is_empty());
        assert_eq!(after.clear_generation, before.clear_generation);
        let Some(Reply::Devices(now)) = ask(
            "alice",
            &signed(
                &first,
                "first",
                &audience,
                24,
                Operation::Devices(v1::ClipboardDevices {}),
            ),
            NOW,
        )
        .unwrap() else {
            panic!("directory")
        };
        assert_eq!(now.membership_revision, directory.membership_revision);
        // And the item that was well formed is accepted, so the refusals above were not a shelf that takes nothing.
        ask(
            "alice",
            &signed(&first, "first", &audience, 25, Operation::Put(put)),
            NOW,
        )
        .unwrap();
    }

    /// ADR-0164 Amendment B (t-10571): an enrolled device of the person takes one item off every device; nobody else can, a retried put
    /// of the removed id never lists it again, the clear generation stays, and a second remove says the item was already gone.
    #[test]
    fn a_remove_takes_one_item_off_every_device_and_only_the_persons_enrolled_devices_may() {
        let store = SqliteStore::open_in_memory().unwrap();
        let clipboard = Clipboard::default();
        let (first, second, third, other) = (Key::new(), Key::new(), Key::new(), Key::new());
        let devices = Devices::new(&store);
        for (person, id, key) in [
            ("alice", "first", &first),
            ("alice", "second", &second),
            ("alice", "third", &third),
            ("bob", "other", &other),
        ] {
            devices
                .register(person, &key.register(id, id, NOW), NOW)
                .unwrap();
        }
        let challenge = v1::ClipboardCommand {
            operation: Some(Operation::Challenge(v1::ClipboardChallenge {})),
            proof: None,
        };
        let Some(Reply::Challenge(challenge)) =
            clipboard.command(&store, "alice", &challenge, NOW).unwrap()
        else {
            panic!("challenge")
        };
        let call = |user, key, id, nonce, operation| {
            clipboard.command(
                &store,
                user,
                &signed(key, id, &challenge.audience, nonce, operation),
                NOW,
            )
        };
        let enroll = |byte| {
            Operation::Enroll(v1::ClipboardEnroll {
                encryption_public_key: vec![byte; 422],
            })
        };
        let list = || Operation::List(v1::ClipboardList {});
        call("alice", &first, "first", 1, enroll(1)).unwrap();
        call("alice", &second, "second", 1, enroll(2)).unwrap();
        // `third` asks to join and is never let in.
        call("alice", &third, "third", 1, enroll(4)).unwrap();
        let Some(Reply::Devices(approved)) = call(
            "alice",
            &first,
            "first",
            2,
            Operation::Approve(v1::ClipboardApprove {
                device_id: "second".into(),
                encryption_public_key: vec![2; 422],
            }),
        )
        .unwrap() else {
            panic!("directory")
        };
        call("bob", &other, "other", 1, enroll(3)).unwrap();
        let Some(Reply::List(empty)) = call("alice", &first, "first", 3, list()).unwrap() else {
            panic!("list")
        };
        let put = envelope(
            approved.membership_revision,
            empty.clear_generation,
            &["first", "second"],
        );
        call("alice", &first, "first", 4, Operation::Put(put.clone())).unwrap();
        let remove = || {
            Operation::Remove(v1::ClipboardRemove {
                item_id: put.item_id.clone(),
            })
        };
        let listed = |key, id, nonce| {
            let Some(Reply::List(l)) = call("alice", key, id, nonce, list()).unwrap() else {
                panic!("list")
            };
            l
        };

        // Another person's device removes nothing of hers (its own buffer has no such item), and a device of hers that is not
        // enrolled is refused.
        let Some(Reply::Remove(theirs)) = call("bob", &other, "other", 2, remove()).unwrap() else {
            panic!("remove")
        };
        assert!(!theirs.removed);
        assert!(call("alice", &third, "third", 2, remove()).is_err());
        assert_eq!(listed(&second, "second", 2).items.len(), 1);

        // The second device removes the first device's item: gone for both.
        let Some(Reply::Remove(done)) = call("alice", &second, "second", 3, remove()).unwrap()
        else {
            panic!("remove")
        };
        assert!(done.removed);
        let after = listed(&first, "first", 5);
        assert!(after.items.is_empty());
        assert!(listed(&second, "second", 4).items.is_empty());
        assert_eq!(after.clear_generation, empty.clear_generation);
        assert!(call(
            "alice",
            &second,
            "second",
            5,
            Operation::Take(v1::ClipboardTake {
                item_id: put.item_id.clone()
            })
        )
        .is_err());

        // A retry of the put (a fresh proof, the same item) is answered and not listed again; a second remove finds nothing.
        call("alice", &first, "first", 6, Operation::Put(put.clone())).unwrap();
        assert!(listed(&first, "first", 7).items.is_empty());
        let Some(Reply::Remove(again)) = call("alice", &first, "first", 8, remove()).unwrap()
        else {
            panic!("remove")
        };
        assert!(!again.removed);

        // A revoked device can no longer remove.
        call(
            "alice",
            &first,
            "first",
            9,
            Operation::Revoke(v1::ClipboardRevoke {
                device_id: "second".into(),
            }),
        )
        .unwrap();
        assert!(call("alice", &second, "second", 6, remove()).is_err());
    }

    #[test]
    fn replay_after_eviction_preserves_the_original_lifetime() {
        let mut shelf = Shelf::default();
        let members = BTreeSet::from(["first".into()]);
        let membership = Membership {
            revision: 1,
            devices: &members,
        };
        let generation = shelf.list("alice", "first", NOW).unwrap().clear_generation;
        let item = envelope(1, generation, &["first"]);
        let first = shelf.put("alice", item.clone(), &membership, NOW).unwrap();
        for index in 2..=(MAX_ITEMS + 1) {
            let next = ClipboardPut {
                item_id: vec![index as u8; 16],
                ..item.clone()
            };
            shelf.put("alice", next, &membership, NOW).unwrap();
        }
        assert!(shelf.take("alice", "first", &item.item_id, NOW).is_none());
        let again = shelf
            .put("alice", item.clone(), &membership, NOW + 100)
            .unwrap();
        assert_eq!(again.expires_at_ms, first.expires_at_ms);
        assert!(shelf
            .take("alice", "first", &item.item_id, NOW + 100)
            .is_none());
    }

    #[test]
    fn expiry_and_clear_are_independent_of_client_clock_and_retries() {
        let mut shelf = Shelf::default();
        let people = &BTreeSet::from(["first".into()]);
        let membership = Membership {
            revision: 1,
            devices: people,
        };
        let generation = shelf.list("alice", "first", NOW).unwrap().clear_generation;
        let item = envelope(1, generation, &["first"]);
        let admitted = shelf.put("alice", item.clone(), &membership, NOW).unwrap();
        let retry = shelf
            .put("alice", item.clone(), &membership, NOW + 100)
            .unwrap();
        assert_eq!(retry.expires_at_ms, admitted.expires_at_ms);
        assert!(shelf
            .take("alice", "first", &item.item_id, NOW + TTL_MS - 1)
            .is_some());
        assert!(shelf
            .take("alice", "first", &item.item_id, NOW + TTL_MS)
            .is_none());
        assert_eq!(
            shelf.put("alice", item.clone(), &membership, NOW + TTL_MS),
            Err(ShelfError::InvalidItem)
        );
        shelf.clear("alice", NOW + TTL_MS).unwrap();
        assert_eq!(
            shelf.put("alice", item.clone(), &membership, NOW + TTL_MS),
            Err(ShelfError::StaleClear)
        );
        let generation = shelf
            .list("alice", "first", NOW + TTL_MS)
            .unwrap()
            .clear_generation;
        let too_large = ClipboardPut {
            expected_clear_generation: generation,
            sealed_body: vec![0; MAX_BODY_BYTES + 1],
            ..item
        };
        assert_eq!(
            shelf.put("alice", too_large, &membership, NOW + TTL_MS),
            Err(ShelfError::InvalidItem)
        );
    }
}
