//! Registered devices (ADR-0061): the browsers and terminal clients each person signs with, and the endorsements and revocations the
//! hub carries to machines.
//!
//! The hub's list is only a list of candidates. A machine never trusts a device because it is listed here: its owner says yes on the
//! machine, or a device the machine already trusts signs an endorsement, which the machine verifies itself. So nothing in this module
//! can widen what a machine trusts; at worst a lying hub offers a candidate the owner then refuses after comparing fingerprints.

use agora_protocol::v1::{
    DeviceAskApproval, DeviceEndorsement, DeviceInfo, DeviceRegister, DeviceRevocation,
};
use agora_protocol::{Error, ErrorCode};
use prost::Message;
use rusqlite::{params, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::store::{SqliteStore, StoreError};

/// The longest an endorsement may last from when it was signed (ADR-0061: 90 days, renewed on the machine by use).
pub const MAX_ENDORSEMENT_MS: u64 = 90 * 24 * 60 * 60 * 1000;
/// Most machines one endorsement may name.
pub const MAX_SCOPE: usize = 64;
/// Most devices one person may have registered and not revoked (a browser profile made per visit must not fill the hub).
pub const MAX_DEVICES_PER_USER: usize = 64;
/// Most revocations kept per person.
pub const MAX_REVOCATIONS_PER_USER: usize = 256;
/// A revocation is kept this long, then forgotten: every endorsement signed before it has long expired (at most 90 days), so
/// forgetting it cannot bring a device back.
pub const REVOCATION_KEPT_MS: u64 = 400 * 24 * 60 * 60 * 1000;
/// Forgets the revocations older than that by the clock at `now_ms`; none until the clock is `confirmed` (F518959), for a record gone by
/// one look at a clock that reads ahead never comes back, and one kept longer only goes on refusing its device.
fn drop_old_revocations(
    tx: &rusqlite::Connection,
    now_ms: u64,
    confirmed: bool,
) -> Result<(), Error> {
    if confirmed {
        tx.execute(
            "DELETE FROM device_revocations WHERE issued_ms < ?1",
            [to_i64(now_ms.saturating_sub(REVOCATION_KEPT_MS))],
        )
        .map_err(|e| store_error(e.into()))?;
    }
    Ok(())
}

/// How far a registration's `signed_at_ms` may be from the hub's clock, and an ask's.
const REGISTER_SKEW_MS: u64 = 10 * 60 * 1000;
const ASK_SKEW_MS: u64 = 5 * 60 * 1000;

/// What people compare: the first 12 bytes (96 bits) of the SHA-256 of the 65-byte public key, lowercase hex in groups of 4 hex
/// digits joined by `-` (`f947-3cb5-e304-81be-ecf2-64cd`). Vectors: `schema/fixtures/signing/device-trust-v1.json`.
pub fn fingerprint(public_key: &[u8]) -> String {
    let digest = Sha256::digest(public_key);
    let hex: Vec<String> = digest
        .get(..12)
        .unwrap_or_default()
        .chunks(2)
        .map(|pair| pair.iter().map(|b| format!("{b:02x}")).collect())
        .collect();
    hex.join("-")
}

/// A device id: what a node's trusted-devices file can hold (`[A-Za-z0-9._-]{1,64}`).
pub fn valid_device_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// A name a person reads: at most 64 characters, no control, format, bidi or other hidden characters (agora-core's list, ADR-0057).
pub fn valid_name(name: &str) -> bool {
    name.chars().count() <= 64
        && !name
            .chars()
            .any(|c| c.is_control() || agora_core::text::is_hidden(c))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn field(out: &mut Vec<u8>, x: &[u8]) {
    out.extend_from_slice(x.len().to_string().as_bytes());
    out.push(b':');
    out.extend_from_slice(x);
}

/// The bytes a device signs to register itself (proof of possession; docs/specs/protocol.md "Devices").
pub fn register_message(
    device_id: &str,
    name: &str,
    public_key: &[u8],
    signed_at_ms: u64,
) -> Vec<u8> {
    let mut m = b"agora-device-register-v1\0".to_vec();
    field(&mut m, device_id.as_bytes());
    field(&mut m, name.as_bytes());
    field(&mut m, hex(public_key).as_bytes());
    field(&mut m, signed_at_ms.to_string().as_bytes());
    m
}

/// The bytes a device signs to ask another device of its person to approve it.
pub fn ask_message(device_id: &str, signed_at_ms: u64) -> Vec<u8> {
    let mut m = b"agora-device-ask-v1\0".to_vec();
    field(&mut m, device_id.as_bytes());
    field(&mut m, signed_at_ms.to_string().as_bytes());
    m
}

/// The bytes an endorser signs (the node's `device_trust::endorse_message`).
pub fn endorse_message(e: &DeviceEndorsement) -> Vec<u8> {
    let mut m = b"agora-device-endorse-v1\0".to_vec();
    field(&mut m, e.device_id.as_bytes());
    field(&mut m, hex(&e.public_key).as_bytes());
    field(&mut m, e.name.as_bytes());
    field(&mut m, e.nodes.len().to_string().as_bytes());
    for n in &e.nodes {
        field(&mut m, n.as_bytes());
    }
    field(&mut m, e.issued_at_ms.to_string().as_bytes());
    field(&mut m, e.expires_at_ms.to_string().as_bytes());
    field(&mut m, e.endorser_device_id.as_bytes());
    m
}

/// The bytes a revoker signs.
pub fn revoke_message(r: &DeviceRevocation) -> Vec<u8> {
    let mut m = b"agora-device-revoke-v1\0".to_vec();
    field(&mut m, r.device_id.as_bytes());
    field(&mut m, r.issued_at_ms.to_string().as_bytes());
    field(&mut m, r.revoker_device_id.as_bytes());
    m
}

/// ES256 (r || s) by `key` over `message`.
pub fn verifies(key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    ring::signature::UnparsedPublicKey::new(&ring::signature::ECDSA_P256_SHA256_FIXED, key)
        .verify(message, signature)
        .is_ok()
}

fn valid_key(key: &[u8]) -> bool {
    key.len() == 65 && key.first() == Some(&4)
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

fn store_error(e: StoreError) -> Error {
    crate::log_line!("devices: {e}");
    Error::new(ErrorCode::Internal).with("incident_id", "devices")
}

fn to_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

fn to_u64(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

/// A registration's shape and its proof of possession, checked before anything is stored or shown: only the holder of the key can
/// make one, and no hub can invent one (ADR-0061). Also used for the device a browser sends with its sign-in request (ADR-0067
/// Amendment A5.2).
pub fn check_registration(r: &DeviceRegister, now_ms: u64) -> Result<(), Error> {
    if !valid_device_id(&r.device_id) {
        return Err(invalid("device_id"));
    }
    if !valid_name(&r.name) {
        return Err(invalid("name"));
    }
    if !valid_key(&r.public_key) {
        return Err(invalid("public_key"));
    }
    if r.signed_at_ms.abs_diff(now_ms) > REGISTER_SKEW_MS
        || !verifies(
            &r.public_key,
            &register_message(&r.device_id, &r.name, &r.public_key, r.signed_at_ms),
            &r.signature,
        )
    {
        return Err(
            Error::new(ErrorCode::DeviceSignatureInvalid).with("device_id", r.device_id.as_str())
        );
    }
    Ok(())
}

pub struct Devices<'a> {
    store: &'a SqliteStore,
}

impl<'a> Devices<'a> {
    pub fn new(store: &'a SqliteStore) -> Self {
        Self { store }
    }

    /// Registers (or touches) `r` under `user`. A device id is bound to its key and its person for good.
    pub fn register(&self, user: &str, r: &DeviceRegister, now_ms: u64) -> Result<(), Error> {
        self.register_on(user, None, r, now_ms)
    }

    /// As [`Self::register`], on the session the request came in on: the hub remembers every device a sign-in registered, in the same
    /// transaction (ADR-0203). A session that ended meanwhile registers nothing.
    pub fn register_on(
        &self,
        user: &str,
        session: Option<&crate::users::SessionKey>,
        r: &DeviceRegister,
        now_ms: u64,
    ) -> Result<(), Error> {
        check_registration(r, now_ms)?;
        self.store_registration(user, session, r, now_ms)
    }

    fn store_registration(
        &self,
        user: &str,
        session: Option<&crate::users::SessionKey>,
        r: &DeviceRegister,
        now_ms: u64,
    ) -> Result<(), Error> {
        let mut conn = self.store.lock().map_err(store_error)?;
        let tx = crate::store::write_tx(&mut conn).map_err(|e| store_error(e.into()))?;
        Self::register_in(&tx, user, r, now_ms)?;
        if let Some(session) = session {
            Self::pair_in(&tx, user, session, &r.device_id, now_ms)?;
        }
        tx.commit().map_err(|e| store_error(e.into()))
    }

    /// Remembers that this live session of `user` registered the device. Every one is kept, not only the last: otherwise a second key
    /// registered on a phone would keep its session when the first is removed.
    fn pair_in(
        tx: &rusqlite::Transaction<'_>,
        user: &str,
        session: &crate::users::SessionKey,
        device_id: &str,
        now_ms: u64,
    ) -> Result<(), Error> {
        // The owner's sessions name nobody.
        let live = tx
            .query_row(
                "SELECT 1 FROM sessions WHERE token_hash = ?1 AND expires_ms > ?2 AND COALESCE(user_id, 'owner') = ?3",
                params![session.as_bytes(), to_i64(now_ms), user],
                |_| Ok(()),
            )
            .optional()
            .map_err(|e| store_error(e.into()))?
            .is_some();
        if !live {
            return Err(Error::new(ErrorCode::AuthUnauthenticated));
        }
        tx.execute(
            "INSERT OR IGNORE INTO session_devices (token_hash, device_id) VALUES (?1, ?2)",
            params![session.as_bytes(), device_id],
        )
        .map_err(|e| store_error(e.into()))?;
        Ok(())
    }

    /// The writes of a registration inside the caller's transaction, which the caller commits (dropping it undoes them).
    fn register_in(
        tx: &rusqlite::Transaction<'_>,
        user: &str,
        r: &DeviceRegister,
        now_ms: u64,
    ) -> Result<(), Error> {
        let existing: Option<(String, Vec<u8>, i64)> = tx
            .query_row(
                "SELECT user_id, public_key, revoked_ms FROM user_devices WHERE device_id = ?1",
                [&r.device_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|e| store_error(e.into()))?;
        match existing {
            Some((_, _, revoked_ms)) if revoked_ms != 0 => {
                Err(Error::new(ErrorCode::DeviceUnknown).with("device_id", r.device_id.as_str()))
            }
            Some((owner, key, _)) if owner != user || key != r.public_key => {
                Err(Error::new(ErrorCode::DeviceKeyMismatch)
                    .with("device_id", r.device_id.as_str()))
            }
            Some(_) => {
                tx.execute(
                    "UPDATE user_devices SET name = ?2, last_used_ms = ?3, signed_at_ms = ?4, signature = ?5 WHERE device_id = ?1",
                    params![r.device_id, r.name, to_i64(now_ms), to_i64(r.signed_at_ms), r.signature],
                )
                .map_err(|e| store_error(e.into()))?;
                Ok(())
            }
            None => {
                let revoked_before: bool = tx
                    .query_row(
                        "SELECT 1 FROM device_revocations WHERE device_id = ?1 LIMIT 1",
                        [&r.device_id],
                        |_| Ok(()),
                    )
                    .optional()
                    .map_err(|e| store_error(e.into()))?
                    .is_some();
                if revoked_before {
                    return Err(Error::new(ErrorCode::DeviceUnknown)
                        .with("device_id", r.device_id.as_str()));
                }
                let count: i64 = tx
                    .query_row(
                        "SELECT COUNT(*) FROM user_devices WHERE user_id = ?1 AND revoked_ms = 0",
                        [user],
                        |row| row.get(0),
                    )
                    .map_err(|e| store_error(e.into()))?;
                if usize::try_from(count).unwrap_or(usize::MAX) >= MAX_DEVICES_PER_USER {
                    return Err(Error::new(ErrorCode::NodeResourceLimit)
                        .with("resource", "devices")
                        .with("limit", MAX_DEVICES_PER_USER as i64));
                }
                tx.execute(
                    "INSERT INTO user_devices (device_id, user_id, name, public_key, created_ms, last_used_ms, signed_at_ms, signature)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, ?7)",
                    params![r.device_id, user, r.name, r.public_key, to_i64(now_ms), to_i64(r.signed_at_ms), r.signature],
                )
                .map_err(|e| store_error(e.into()))?;
                Ok(())
            }
        }
    }

    fn rows(&self, user: Option<&str>) -> Result<Vec<DeviceInfo>, Error> {
        let conn = self.store.lock().map_err(store_error)?;
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| store_error(e.into()))?;
        Self::rows_in(&tx, user)
    }

    fn rows_in(conn: &rusqlite::Connection, user: Option<&str>) -> Result<Vec<DeviceInfo>, Error> {
        let mut stmt = conn
            .prepare(
                "SELECT device_id, name, public_key, created_ms, last_used_ms, user_id, approval_asked_ms, revoked_ms, signed_at_ms, signature
                 FROM user_devices WHERE ?1 IS NULL OR user_id = ?1 ORDER BY created_ms, rowid",
            )
            .map_err(|e| store_error(e.into()))?;
        let mut out: Vec<DeviceInfo> = stmt
            .query_map([user], |row| {
                Ok(DeviceInfo {
                    device_id: row.get(0)?,
                    name: row.get(1)?,
                    public_key: row.get(2)?,
                    created_ms: to_u64(row.get(3)?),
                    last_used_ms: to_u64(row.get(4)?),
                    user_id: row.get(5)?,
                    approval_asked_ms: to_u64(row.get(6)?),
                    endorsed_by: Vec::new(),
                    revoked_ms: to_u64(row.get(7)?),
                    signed_at_ms: to_u64(row.get(8)?),
                    registration_signature: row.get(9)?,
                    sign_ins: None,
                    same_sign_in: Vec::new(),
                })
            })
            .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
            .map_err(|e| store_error(e.into()))?;
        let mut endorsers = conn
            .prepare(
                "SELECT endorser FROM device_endorsements WHERE device_id = ?1 ORDER BY id DESC",
            )
            .map_err(|e| store_error(e.into()))?;
        for d in &mut out {
            let by: Vec<String> = endorsers
                .query_map([&d.device_id], |row| row.get(0))
                .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
                .map_err(|e| store_error(e.into()))?;
            for e in by {
                if !d.endorsed_by.contains(&e) {
                    d.endorsed_by.push(e);
                }
            }
        }
        Ok(out)
    }

    /// The devices of one person as their window is shown them: with how many live sign-ins registered each and their other
    /// devices on those, the sign-in that asks left out: what removing the device would end (ADR-0203).
    pub fn list_for_window(
        &self,
        user: &str,
        asking: Option<&crate::users::SessionKey>,
        now_ms: u64,
    ) -> Result<Vec<DeviceInfo>, Error> {
        let conn = self.store.lock().map_err(store_error)?;
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| store_error(e.into()))?;
        let mut devices = Self::rows_in(&tx, Some(user))?;
        let pairs: Vec<(Vec<u8>, String)> = tx
            .prepare(
                "SELECT s.token_hash, d.device_id FROM session_devices d JOIN sessions s ON s.token_hash = d.token_hash
                 WHERE COALESCE(s.user_id, 'owner') = ?1 AND s.token_hash IS NOT ?2 AND s.expires_ms > ?3",
            )
            .and_then(|mut stmt| {
                stmt.query_map(
                    params![user, asking.map(crate::users::SessionKey::as_bytes), to_i64(now_ms)],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?
                .collect()
            })
            .map_err(|e| store_error(e.into()))?;
        let mut of_session: std::collections::HashMap<&[u8], Vec<&str>> = Default::default();
        for (session, device) in &pairs {
            of_session.entry(session).or_default().push(device);
        }
        let kept: std::collections::BTreeSet<String> = devices
            .iter()
            .filter(|d| d.revoked_ms == 0)
            .map(|d| d.device_id.clone())
            .collect();
        for d in &mut devices {
            let mut count = 0;
            let mut same: std::collections::BTreeSet<&str> = Default::default();
            for on in of_session
                .values()
                .filter(|on| on.contains(&d.device_id.as_str()))
            {
                count += 1;
                same.extend(
                    on.iter()
                        .filter(|o| **o != d.device_id && kept.contains(**o)),
                );
            }
            d.sign_ins = Some(count);
            d.same_sign_in = same.into_iter().map(ToString::to_string).collect();
        }
        Ok(devices)
    }

    /// The devices of one person.
    pub fn list_for(&self, user: &str) -> Result<Vec<DeviceInfo>, Error> {
        self.rows(Some(user))
    }

    /// The devices a machine is offered (enrollment, `agora node trust --from-hub`): those of the people who may act on `node`, the
    /// hub's owner (sessions without a person, and people with the owner role) and every person with a grant on a project of that node
    /// (ADR-0049). Other people's devices are never sent to it.
    pub fn list_for_node(&self, node: &str) -> Result<Vec<DeviceInfo>, Error> {
        let conn = self.store.lock().map_err(store_error)?;
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| store_error(e.into()))?;
        let mut relevant: Vec<String> = vec!["owner".to_string()];
        {
            let mut st = tx
                .prepare("SELECT id, role FROM users")
                .map_err(|e| store_error(e.into()))?;
            let rows = st
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map_err(|e| store_error(e.into()))?;
            for row in rows {
                let (id, role) = row.map_err(|e| store_error(e.into()))?;
                if role == "owner" {
                    relevant.push(id);
                }
            }
        }
        {
            let mut st = tx
                .prepare("SELECT DISTINCT user_id FROM grants WHERE node = ?1")
                .map_err(|e| store_error(e.into()))?;
            let rows = st
                .query_map([node], |r| r.get::<_, String>(0))
                .map_err(|e| store_error(e.into()))?;
            for row in rows {
                let id = row.map_err(|e| store_error(e.into()))?;
                if !relevant.contains(&id) {
                    relevant.push(id);
                }
            }
        }
        Ok(Self::rows_in(&tx, None)?
            .into_iter()
            .filter(|d| d.user_id.is_empty() || relevant.contains(&d.user_id))
            .collect())
    }

    /// Every registered device: `agora hub devices`.
    pub fn list_all(&self) -> Result<Vec<DeviceInfo>, Error> {
        self.rows(None)
    }

    /// ADR-0169 Amendment B: the person a live (not revoked) device `id` belongs to on this hub, and its key; `None` for a device this hub
    /// does not know or that was revoked. Never the person a machine names.
    pub(crate) fn live_owner_of(&self, id: &str) -> Result<Option<(String, Vec<u8>)>, Error> {
        let conn = self.store.lock().map_err(store_error)?;
        let row: Option<(String, Vec<u8>, i64)> = conn
            .query_row(
                "SELECT user_id, public_key, revoked_ms FROM user_devices WHERE device_id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|e| store_error(e.into()))?;
        Ok(row
            .filter(|(_, _, revoked_ms)| *revoked_ms == 0)
            .map(|(user, key, _)| (user, key)))
    }

    pub(crate) fn trusted_key_of(&self, user: &str, id: &str) -> Result<Vec<u8>, Error> {
        let conn = self.store.lock().map_err(store_error)?;
        Self::own_in(&conn, user, id, true)
    }

    fn own_in(
        conn: &rusqlite::Connection,
        user: &str,
        id: &str,
        live_only: bool,
    ) -> Result<Vec<u8>, Error> {
        let row: Option<(String, Vec<u8>, i64)> = conn
            .query_row(
                "SELECT user_id, public_key, revoked_ms FROM user_devices WHERE device_id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|e| store_error(e.into()))?;
        match row {
            Some((owner, key, revoked_ms)) if owner == user && (!live_only || revoked_ms == 0) => {
                Ok(key)
            }
            _ => Err(Error::new(ErrorCode::DeviceUnknown).with("device_id", id)),
        }
    }

    /// This device of `user` asks another device of theirs to approve it; the ask is signed by the device itself, just now.
    pub fn ask_approval(
        &self,
        user: &str,
        a: &DeviceAskApproval,
        now_ms: u64,
    ) -> Result<(), Error> {
        let id = a.device_id.as_str();
        let mut conn = self.store.lock().map_err(store_error)?;
        let tx = crate::store::write_tx(&mut conn).map_err(|e| store_error(e.into()))?;
        let row: Option<(String, Vec<u8>, i64)> = tx
            .query_row(
                "SELECT user_id, public_key, revoked_ms FROM user_devices WHERE device_id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|e| store_error(e.into()))?;
        let key = match row {
            Some((owner, key, 0)) if owner == user => key,
            _ => return Err(Error::new(ErrorCode::DeviceUnknown).with("device_id", id)),
        };
        if a.signed_at_ms.abs_diff(now_ms) > ASK_SKEW_MS
            || !verifies(&key, &ask_message(id, a.signed_at_ms), &a.signature)
        {
            return Err(Error::new(ErrorCode::DeviceSignatureInvalid).with("device_id", id));
        }
        tx.execute(
            "UPDATE user_devices SET approval_asked_ms = ?2 WHERE device_id = ?1 AND user_id = ?3 AND revoked_ms = 0",
            params![id, to_i64(now_ms), user],
        )
        .map_err(|e| store_error(e.into()))?;
        tx.commit().map_err(|e| store_error(e.into()))?;
        Ok(())
    }

    /// The shape of an endorsement and its dates, before any store is touched.
    fn check_endorsement(e: &DeviceEndorsement, now_ms: u64) -> Result<(), Error> {
        if !valid_device_id(&e.device_id) {
            return Err(invalid("device_id"));
        }
        if !valid_device_id(&e.endorser_device_id) || e.endorser_device_id == e.device_id {
            return Err(invalid("endorser_device_id"));
        }
        if !valid_name(&e.name) {
            return Err(invalid("name"));
        }
        if e.signature.len() != 64 {
            return Err(invalid("signature"));
        }
        if e.nodes.len() > MAX_SCOPE || e.nodes.iter().any(|n| n.is_empty() || n.len() > 64) {
            return Err(invalid("nodes"));
        }
        if e.issued_at_ms > now_ms.saturating_add(ASK_SKEW_MS)
            || e.expires_at_ms <= now_ms
            || e.expires_at_ms <= e.issued_at_ms
            || e.expires_at_ms - e.issued_at_ms > MAX_ENDORSEMENT_MS
        {
            return Err(Error::new(ErrorCode::DeviceEndorsementExpired)
                .with("device_id", e.device_id.as_str()));
        }
        Ok(())
    }

    /// Checks what the hub can check of an endorsement `user` sends (both devices theirs, the key the one registered, a sane shape)
    /// and keeps it for the machines. The signature is the machine's to verify: the hub cannot, and need not, vouch for it.
    pub fn record_endorsement(
        &self,
        user: &str,
        e: &DeviceEndorsement,
        now_ms: u64,
    ) -> Result<(), Error> {
        Self::check_endorsement(e, now_ms)?;
        let mut conn = self.store.lock().map_err(store_error)?;
        let tx = crate::store::write_tx(&mut conn).map_err(|e| store_error(e.into()))?;
        Self::endorse_in(&tx, user, e)?;
        tx.commit().map_err(|e| store_error(e.into()))
    }

    /// Registers `r` under `user` and keeps `e`, their endorsement of it, in ONE transaction: both are written or neither is. A device
    /// whose endorsement is refused is not left registered (a registered device of the person is authority by itself: it may sign
    /// for the owner), which is what trusting a browser's device in the same press as allowing it (ADR-0067 Amendment A5.2) needs.
    pub fn register_endorsed(
        &self,
        user: &str,
        r: &DeviceRegister,
        e: &DeviceEndorsement,
        now_ms: u64,
    ) -> Result<(), Error> {
        check_registration(r, now_ms)?;
        Self::check_endorsement(e, now_ms)?;
        let mut conn = self.store.lock().map_err(store_error)?;
        let tx = crate::store::write_tx(&mut conn).map_err(|e| store_error(e.into()))?;
        Self::register_in(&tx, user, r, now_ms)?;
        Self::endorse_in(&tx, user, e)?;
        tx.commit().map_err(|e| store_error(e.into()))
    }

    fn endorse_in(
        tx: &rusqlite::Transaction<'_>,
        user: &str,
        e: &DeviceEndorsement,
    ) -> Result<(), Error> {
        let key = Self::own_in(tx, user, &e.device_id, true)?;
        if key != e.public_key {
            return Err(
                Error::new(ErrorCode::DeviceKeyMismatch).with("device_id", e.device_id.as_str())
            );
        }
        let endorser = Self::own_in(tx, user, &e.endorser_device_id, true)?;
        // Verified before it is stored or carried: the hub keeps only what the endorser's registered key signed.
        if !verifies(&endorser, &endorse_message(e), &e.signature) {
            return Err(Error::new(ErrorCode::DeviceSignatureInvalid)
                .with("device_id", e.device_id.as_str()));
        }
        // The same signed endorsement again is kept once.
        tx.execute(
            "INSERT OR IGNORE INTO device_endorsements (device_id, endorser, issued_ms, expires_ms, signature, payload) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                e.device_id,
                e.endorser_device_id,
                to_i64(e.issued_at_ms),
                to_i64(e.expires_at_ms),
                e.signature,
                e.encode_to_vec()
            ],
        )
        .map_err(|e| store_error(e.into()))?;
        tx.execute(
            "UPDATE user_devices SET approval_asked_ms = 0 WHERE device_id = ?1",
            [&e.device_id],
        )
        .map_err(|e| store_error(e.into()))?;
        Ok(())
    }

    /// Keeps a revocation `user` sends (of one of their devices, signed by one of their devices) for the machines.
    pub fn record_revocation(
        &self,
        user: &str,
        r: &DeviceRevocation,
        now_ms: u64,
    ) -> Result<(), Error> {
        self.remove(user, None, r, now_ms).map(|_| ())
    }

    /// As [`Self::record_revocation`], and ends every sign-in of `user` that registered the device, in the same transaction (ADR-0203):
    /// both happen or neither. `asking`, the session the request came in on, is never ended by its own request. Returns the short ids of
    /// the live sign-ins that ended, for the audit trail.
    pub fn remove(
        &self,
        user: &str,
        asking: Option<&crate::users::SessionKey>,
        r: &DeviceRevocation,
        now_ms: u64,
    ) -> Result<Vec<String>, Error> {
        if !valid_device_id(&r.device_id) {
            return Err(invalid("device_id"));
        }
        if !valid_device_id(&r.revoker_device_id) {
            return Err(invalid("revoker_device_id"));
        }
        if r.signature.len() != 64 {
            return Err(invalid("signature"));
        }
        // Never dated ahead of this clock (beyond the usual skew): a record from the future would outlive every bound.
        if r.issued_at_ms > now_ms.saturating_add(ASK_SKEW_MS) {
            return Err(invalid("issued_at_ms"));
        }
        let confirmed = self.store.clock_confirmed(now_ms);
        let mut conn = self.store.lock().map_err(store_error)?;
        let tx = crate::store::write_tx(&mut conn).map_err(|e| store_error(e.into()))?;
        Self::own_in(&tx, user, &r.device_id, false)?;
        let revoker = Self::own_in(&tx, user, &r.revoker_device_id, true)?;
        if !verifies(&revoker, &revoke_message(r), &r.signature) {
            return Err(Error::new(ErrorCode::DeviceSignatureInvalid)
                .with("device_id", r.device_id.as_str()));
        }
        drop_old_revocations(&tx, now_ms, confirmed)?;
        let kept: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM device_revocations r JOIN user_devices d ON d.device_id = r.device_id WHERE d.user_id = ?1",
                [user],
                |row| row.get(0),
            )
            .map_err(|e| store_error(e.into()))?;
        if usize::try_from(kept).unwrap_or(usize::MAX) >= MAX_REVOCATIONS_PER_USER {
            return Err(Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", "revocations")
                .with("limit", MAX_REVOCATIONS_PER_USER as i64));
        }
        tx.execute(
            "INSERT OR IGNORE INTO device_revocations (device_id, revoker, issued_ms, signature, payload) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                r.device_id,
                r.revoker_device_id,
                to_i64(r.issued_at_ms),
                r.signature,
                r.encode_to_vec()
            ],
        )
        .map_err(|e| store_error(e.into()))?;
        tx.execute(
            "UPDATE user_devices SET revoked_ms = CASE revoked_ms WHEN 0 THEN ?2 ELSE revoked_ms END, approval_asked_ms = 0 WHERE device_id = ?1",
            params![r.device_id, to_i64(now_ms)],
        )
        .map_err(|e| store_error(e.into()))?;
        let ended = Self::end_sign_ins_in(&tx, user, asking, &r.device_id, now_ms)
            .map_err(|e| store_error(e.into()))?;
        tx.commit().map_err(|e| store_error(e.into()))?;
        Ok(ended)
    }

    /// A takeover's copy came table by table: it can hold a removal whose sign-ins the copy had not ended yet (the hub it came from had
    /// not said it was done). Ends every sign-in that registered a removed device, before the new hub serves anyone (ADR-0203).
    pub(crate) fn end_removed_sign_ins(&self) -> Result<usize, StoreError> {
        let mut conn = self.store.lock()?;
        let tx = crate::store::write_tx(&mut conn)?;
        let ended = tx.execute(
            "DELETE FROM sessions WHERE token_hash IN (
                 SELECT d.token_hash FROM session_devices d WHERE d.device_id IN (
                     SELECT device_id FROM user_devices WHERE revoked_ms > 0 UNION SELECT device_id FROM device_revocations))",
            [],
        )?;
        crate::signin::drop_ended_pairs(&tx)?;
        tx.commit()?;
        Ok(ended)
    }

    fn end_sign_ins_in(
        tx: &rusqlite::Transaction<'_>,
        user: &str,
        asking: Option<&crate::users::SessionKey>,
        device_id: &str,
        now_ms: u64,
    ) -> rusqlite::Result<Vec<String>> {
        // The owner's sessions name nobody. `IS NOT`: with no asking session every one of them ends.
        let found: Vec<(Vec<u8>, i64)> = tx
            .prepare(
                "SELECT s.token_hash, s.expires_ms FROM sessions s JOIN session_devices d ON d.token_hash = s.token_hash
                 WHERE d.device_id = ?1 AND COALESCE(s.user_id, 'owner') = ?2 AND s.token_hash IS NOT ?3
                 ORDER BY s.created_ms, s.token_hash",
            )?
            .query_map(
                params![device_id, user, asking.map(crate::users::SessionKey::as_bytes)],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?
            .collect::<Result<_, _>>()?;
        for (hash, _) in &found {
            tx.execute("DELETE FROM sessions WHERE token_hash = ?1", [hash])?;
        }
        if !found.is_empty() {
            crate::signin::drop_ended_pairs(tx)?;
        }
        Ok(found
            .iter()
            .filter(|(_, expires_ms)| *expires_ms > to_i64(now_ms))
            .map(|(hash, _)| crate::audit::session_id(hash))
            .collect())
    }

    /// Deletes a revoked device from the hub's list (`agora hub devices forget ID`). Its revocations stay, so machines keep refusing
    /// it. `Ok(false)`: no such device, or it is not revoked.
    pub fn forget(&self, id: &str) -> Result<bool, Error> {
        let mut conn = self.store.lock().map_err(store_error)?;
        let tx = crate::store::write_tx(&mut conn).map_err(|e| store_error(e.into()))?;
        let n = tx
            .execute(
                "DELETE FROM user_devices WHERE device_id = ?1 AND revoked_ms > 0",
                [id],
            )
            .map_err(|e| store_error(e.into()))?;
        if n > 0 {
            tx.execute("DELETE FROM clipboard_members WHERE device_id = ?1", [id])
                .map_err(|e| store_error(e.into()))?;
        }
        // Only a device that was forgotten loses its endorsements: a live one keeps them for the machines that connect later.
        if n > 0 {
            tx.execute("DELETE FROM device_endorsements WHERE device_id = ?1", [id])
                .map_err(|e| store_error(e.into()))?;
        }
        tx.commit().map_err(|e| store_error(e.into()))?;
        Ok(n > 0)
    }

    /// What a machine that connects is given again: every revocation, and every endorsement that has not expired, oldest first. The
    /// machine ignores what it already applied.
    pub fn for_machines(
        &self,
        now_ms: u64,
    ) -> Result<(Vec<DeviceEndorsement>, Vec<DeviceRevocation>), Error> {
        let confirmed = self.store.clock_confirmed(now_ms);
        let mut conn = self.store.lock().map_err(store_error)?;
        let tx = crate::store::write_tx(&mut conn).map_err(|e| store_error(e.into()))?;
        tx.execute(
            "DELETE FROM device_endorsements WHERE expires_ms <= ?1",
            [to_i64(now_ms)],
        )
        .map_err(|e| store_error(e.into()))?;
        drop_old_revocations(&tx, now_ms, confirmed)?;
        let endorsements = tx
            .prepare("SELECT payload FROM device_endorsements ORDER BY id")
            .and_then(|mut s| {
                s.query_map([], |row| row.get::<_, Vec<u8>>(0))
                    .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
            })
            .map_err(|e| store_error(e.into()))?;
        let revocations = tx
            .prepare("SELECT payload FROM device_revocations ORDER BY id")
            .and_then(|mut s| {
                s.query_map([], |row| row.get::<_, Vec<u8>>(0))
                    .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
            })
            .map_err(|e| store_error(e.into()))?;
        tx.commit().map_err(|e| store_error(e.into()))?;
        Ok((
            endorsements
                .iter()
                .filter_map(|b| DeviceEndorsement::decode(b.as_slice()).ok())
                .collect(),
            revocations
                .iter()
                .filter_map(|b| DeviceRevocation::decode(b.as_slice()).ok())
                .collect(),
        ))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod tests {
    use super::*;
    use crate::enroll::Lockout;
    use crate::signin::SignIn;
    use crate::users::SessionKey;
    use ring::rand::SystemRandom;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
    use std::sync::Arc;

    /// A device key for tests, and what it signs.
    pub struct Key(EcdsaKeyPair);

    impl Key {
        pub fn new() -> Self {
            let rng = SystemRandom::new();
            let pkcs8 =
                EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
            Key(
                EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
                    .unwrap(),
            )
        }
        pub fn public(&self) -> Vec<u8> {
            self.0.public_key().as_ref().to_vec()
        }
        pub fn sign(&self, m: &[u8]) -> Vec<u8> {
            self.0
                .sign(&SystemRandom::new(), m)
                .unwrap()
                .as_ref()
                .to_vec()
        }
        pub fn register(&self, id: &str, name: &str, at: u64) -> DeviceRegister {
            DeviceRegister {
                device_id: id.into(),
                name: name.into(),
                public_key: self.public(),
                signed_at_ms: at,
                signature: self.sign(&register_message(id, name, &self.public(), at)),
            }
        }
        pub fn ask(&self, id: &str, at: u64) -> DeviceAskApproval {
            DeviceAskApproval {
                device_id: id.into(),
                signed_at_ms: at,
                signature: self.sign(&ask_message(id, at)),
            }
        }
        pub fn endorse(
            &self,
            by: &str,
            device: &str,
            key: &[u8],
            issued: u64,
            ttl: u64,
        ) -> DeviceEndorsement {
            let mut e = DeviceEndorsement {
                device_id: device.into(),
                public_key: key.to_vec(),
                name: "New".into(),
                nodes: vec![],
                issued_at_ms: issued,
                expires_at_ms: issued + ttl,
                endorser_device_id: by.into(),
                signature: Vec::new(),
            };
            e.signature = self.sign(&endorse_message(&e));
            e
        }
        pub fn revoke(&self, by: &str, device: &str, issued: u64) -> DeviceRevocation {
            let mut r = DeviceRevocation {
                device_id: device.into(),
                issued_at_ms: issued,
                revoker_device_id: by.into(),
                signature: Vec::new(),
            };
            r.signature = self.sign(&revoke_message(&r));
            r
        }
    }

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn signed_bytes_and_fingerprints_match_the_shared_vectors() {
        let v: serde_json::Value = serde_json::from_str(include_str!(
            "../../../schema/fixtures/signing/device-trust-v1.json"
        ))
        .unwrap();
        let key = unhex(v["endorser_public_key"].as_str().unwrap());
        for f in v["fingerprints"].as_array().unwrap() {
            assert_eq!(
                fingerprint(&unhex(f["public_key"].as_str().unwrap())),
                f["fingerprint"].as_str().unwrap()
            );
        }
        for c in v["registrations"].as_array().unwrap() {
            let m = register_message(
                c["device_id"].as_str().unwrap(),
                c["name"].as_str().unwrap(),
                &unhex(c["public_key"].as_str().unwrap()),
                c["signed_at_ms"].as_u64().unwrap(),
            );
            assert_eq!(hex(&m), c["hex"].as_str().unwrap());
            assert!(verifies(&key, &m, &unhex(c["signature"].as_str().unwrap())));
        }
        for c in v["asks"].as_array().unwrap() {
            let m = ask_message(
                c["device_id"].as_str().unwrap(),
                c["signed_at_ms"].as_u64().unwrap(),
            );
            assert_eq!(hex(&m), c["hex"].as_str().unwrap());
            assert!(verifies(&key, &m, &unhex(c["signature"].as_str().unwrap())));
        }
        for c in v["endorsements"].as_array().unwrap() {
            let e = DeviceEndorsement {
                device_id: c["device_id"].as_str().unwrap().into(),
                public_key: unhex(c["public_key"].as_str().unwrap()),
                name: c["name"].as_str().unwrap().into(),
                nodes: c["nodes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|n| n.as_str().unwrap().to_string())
                    .collect(),
                issued_at_ms: c["issued_at_ms"].as_u64().unwrap(),
                expires_at_ms: c["expires_at_ms"].as_u64().unwrap(),
                endorser_device_id: c["endorser_device_id"].as_str().unwrap().into(),
                signature: unhex(c["signature"].as_str().unwrap()),
            };
            assert_eq!(hex(&endorse_message(&e)), c["hex"].as_str().unwrap());
        }
    }

    #[test]
    fn a_device_id_stays_bound_to_its_key_and_its_person_and_needs_its_key_to_register() {
        let store = SqliteStore::open_in_memory().unwrap();
        let d = Devices::new(&store);
        let (k1, k2) = (Key::new(), Key::new());
        d.register("owner", &k1.register("web-1", "Browser", 10), 10)
            .unwrap();
        d.register("owner", &k1.register("web-1", "Firefox", 20), 20)
            .unwrap();
        let list = d.list_for("owner").unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(
            (
                list[0].name.as_str(),
                list[0].created_ms,
                list[0].last_used_ms
            ),
            ("Firefox", 10, 20)
        );
        assert!(!list[0].registration_signature.is_empty());
        for (user, k) in [("owner", &k2), ("eda", &k1)] {
            assert_eq!(
                d.register(user, &k.register("web-1", "x", 30), 30)
                    .unwrap_err()
                    .code,
                ErrorCode::DeviceKeyMismatch
            );
        }
        // A key nobody signed for (the hub or a client inventing one), a stale proof, a name with hidden characters: refused.
        let mut forged = k1.register("web-9", "x", 40);
        forged.public_key = k2.public();
        assert_eq!(
            d.register("owner", &forged, 40).unwrap_err().code,
            ErrorCode::DeviceSignatureInvalid
        );
        assert_eq!(
            d.register("owner", &k2.register("web-9", "x", 0), REGISTER_SKEW_MS + 1)
                .unwrap_err()
                .code,
            ErrorCode::DeviceSignatureInvalid
        );
        for name in ["a\u{7}b", "a\u{202e}b", "a\u{200b}b"] {
            assert_eq!(
                d.register("owner", &k2.register("web-9", name, 40), 40)
                    .unwrap_err()
                    .code,
                ErrorCode::ProtocolInvalidMessage
            );
        }
    }

    #[test]
    fn endorsements_and_revocations_are_verified_kept_once_and_bounded() {
        let store = SqliteStore::open_in_memory().unwrap();
        let d = Devices::new(&store);
        let (old, new, eda, stranger) = (Key::new(), Key::new(), Key::new(), Key::new());
        d.register("owner", &old.register("web-old", "Old", 1), 1)
            .unwrap();
        d.register("owner", &new.register("web-new", "New", 2), 2)
            .unwrap();
        d.register("eda", &eda.register("web-eda", "Eda", 3), 3)
            .unwrap();
        // Only the device itself can ask, and only now.
        assert_eq!(
            d.ask_approval("owner", &stranger.ask("web-new", 5), 5)
                .unwrap_err()
                .code,
            ErrorCode::DeviceSignatureInvalid
        );
        assert_eq!(
            d.ask_approval("owner", &new.ask("web-new", 5), 5 + ASK_SKEW_MS + 1)
                .unwrap_err()
                .code,
            ErrorCode::DeviceSignatureInvalid
        );
        assert_eq!(
            d.ask_approval("eda", &new.ask("web-new", 5), 5)
                .unwrap_err()
                .code,
            ErrorCode::DeviceUnknown
        );
        d.ask_approval("owner", &new.ask("web-new", 5), 5).unwrap();
        assert_eq!(d.list_for("owner").unwrap()[1].approval_asked_ms, 5);
        let day = 86_400_000;
        assert_eq!(
            d.record_endorsement(
                "owner",
                &eda.endorse("web-eda", "web-new", &new.public(), 1_000, day),
                10
            )
            .unwrap_err()
            .code,
            ErrorCode::DeviceUnknown
        );
        // Signed by someone other than the endorser it names: never stored.
        assert_eq!(
            d.record_endorsement(
                "owner",
                &stranger.endorse("web-old", "web-new", &new.public(), 1_000, day),
                10
            )
            .unwrap_err()
            .code,
            ErrorCode::DeviceSignatureInvalid
        );
        assert_eq!(
            d.record_endorsement(
                "owner",
                &old.endorse("web-old", "web-new", &stranger.public(), 1_000, day),
                10
            )
            .unwrap_err()
            .code,
            ErrorCode::DeviceKeyMismatch
        );
        assert_eq!(
            d.record_endorsement(
                "owner",
                &old.endorse(
                    "web-old",
                    "web-new",
                    &new.public(),
                    1_000,
                    MAX_ENDORSEMENT_MS + 1
                ),
                10
            )
            .unwrap_err()
            .code,
            ErrorCode::DeviceEndorsementExpired
        );
        let e = old.endorse("web-old", "web-new", &new.public(), 1_000, day);
        d.record_endorsement("owner", &e, 10).unwrap();
        d.record_endorsement("owner", &e, 11).unwrap();
        assert_eq!(
            d.for_machines(11).unwrap().0.len(),
            1,
            "the same signed endorsement is kept once"
        );
        assert_eq!(d.list_for("owner").unwrap()[1].endorsed_by, ["web-old"]);
        assert_eq!(d.list_for("owner").unwrap()[1].approval_asked_ms, 0);
        assert_eq!(
            d.record_revocation("owner", &stranger.revoke("web-old", "web-new", 20), 20)
                .unwrap_err()
                .code,
            ErrorCode::DeviceSignatureInvalid
        );
        let r = old.revoke("web-old", "web-new", 20);
        d.record_revocation("owner", &r, 20).unwrap();
        d.record_revocation("owner", &r, 21).unwrap();
        assert_eq!(d.for_machines(21).unwrap().1.len(), 1);
        assert_eq!(d.list_for("owner").unwrap()[1].revoked_ms, 20);
        store.confirm_clock(true);
        // Forgotten after 400 days; a revoked device can be deleted from the list, a live one cannot.
        assert!(d
            .for_machines(21 + REVOCATION_KEPT_MS)
            .unwrap()
            .1
            .is_empty());
        assert!(!d.forget("web-old").unwrap());
        assert!(d.forget("web-new").unwrap());
        assert_eq!(d.list_for("owner").unwrap().len(), 1);
    }

    #[test]
    fn f388_an_expired_endorsement_cannot_return_after_clock_rollback() {
        let store = SqliteStore::open_in_memory().unwrap();
        let devices = Devices::new(&store);
        let (old, new) = (Key::new(), Key::new());
        devices
            .register("owner", &old.register("old", "Old", 1), 1)
            .unwrap();
        devices
            .register("owner", &new.register("new", "New", 1), 1)
            .unwrap();
        let endorsement = old.endorse("old", "new", &new.public(), 10, 90);
        devices
            .record_endorsement("owner", &endorsement, 10)
            .unwrap();
        assert_eq!(devices.for_machines(99).unwrap().0.len(), 1);
        println!("CONTROL OK");

        assert!(devices.for_machines(100).unwrap().0.is_empty());
        let actual = devices.for_machines(99).unwrap().0.len();
        println!("EXPECTED: 0");
        println!("ACTUAL: {actual}");
        if actual == 0 {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, 0);
    }

    #[test]
    fn verifies_f388_endorsement_expiry_boundaries() {
        fn endorsed_store() -> SqliteStore {
            let store = SqliteStore::open_in_memory().unwrap();
            let devices = Devices::new(&store);
            let (old, new) = (Key::new(), Key::new());
            devices
                .register("owner", &old.register("old", "Old", 1), 1)
                .unwrap();
            devices
                .register("owner", &new.register("new", "New", 1), 1)
                .unwrap();
            devices
                .record_endorsement(
                    "owner",
                    &old.endorse("old", "new", &new.public(), 10, 90),
                    10,
                )
                .unwrap();
            store
        }

        let before_store = endorsed_store();
        assert_eq!(
            Devices::new(&before_store)
                .for_machines(99)
                .unwrap()
                .0
                .len(),
            1
        );

        let exact_store = endorsed_store();
        let exact = Devices::new(&exact_store);
        assert!(exact.for_machines(100).unwrap().0.is_empty());
        assert!(exact.for_machines(99).unwrap().0.is_empty());

        let late_store = endorsed_store();
        let late = Devices::new(&late_store);
        assert!(late.for_machines(500).unwrap().0.is_empty());
        assert!(late.for_machines(99).unwrap().0.is_empty());
        println!("FIX VERIFIED");
    }

    #[test]
    fn f389_a_forgotten_revocation_cannot_return_after_clock_rollback() {
        let store = SqliteStore::open_in_memory().unwrap();
        let devices = Devices::new(&store);
        let (old, new) = (Key::new(), Key::new());
        devices
            .register("owner", &old.register("old", "Old", 1), 1)
            .unwrap();
        devices
            .register("owner", &new.register("new", "New", 1), 1)
            .unwrap();
        devices
            .record_revocation("owner", &old.revoke("old", "new", 10), 10)
            .unwrap();
        let boundary = 10 + REVOCATION_KEPT_MS;
        assert_eq!(devices.for_machines(boundary).unwrap().1.len(), 1);
        // F518959: one look at a clock that is not confirmed forgets nothing.
        assert_eq!(devices.for_machines(boundary + 1).unwrap().1.len(), 1);
        store.confirm_clock(true);
        println!("CONTROL OK");

        assert!(devices.for_machines(boundary + 1).unwrap().1.is_empty());
        let actual = devices.for_machines(boundary).unwrap().1.len();
        println!("EXPECTED: 0");
        println!("ACTUAL: {actual}");
        if actual == 0 {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, 0);
    }

    #[test]
    fn verifies_f389_revocation_retention_boundaries() {
        fn revoked_store() -> SqliteStore {
            let store = SqliteStore::open_in_memory().unwrap();
            let devices = Devices::new(&store);
            let (old, new) = (Key::new(), Key::new());
            devices
                .register("owner", &old.register("old", "Old", 1), 1)
                .unwrap();
            devices
                .register("owner", &new.register("new", "New", 1), 1)
                .unwrap();
            devices
                .record_revocation("owner", &old.revoke("old", "new", 10), 10)
                .unwrap();
            store.confirm_clock(true);
            store
        }

        let boundary = 10 + REVOCATION_KEPT_MS;
        let exact_store = revoked_store();
        assert_eq!(
            Devices::new(&exact_store)
                .for_machines(boundary)
                .unwrap()
                .1
                .len(),
            1
        );

        let after_store = revoked_store();
        let after = Devices::new(&after_store);
        assert!(after.for_machines(boundary + 1).unwrap().1.is_empty());
        assert!(after.for_machines(boundary).unwrap().1.is_empty());

        let late_store = revoked_store();
        let late = Devices::new(&late_store);
        assert!(late.for_machines(boundary + 500).unwrap().1.is_empty());
        assert!(late.for_machines(boundary).unwrap().1.is_empty());
        println!("FIX VERIFIED");
    }

    /// The pairs the hub keeps (ADR-0203), as (is it this session, device), by device.
    fn pairs(store: &SqliteStore, key: &SessionKey) -> Vec<(bool, String)> {
        let conn = store.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT token_hash, device_id FROM session_devices ORDER BY device_id, rowid")
            .unwrap();
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get(1)?)))
            .unwrap();
        rows.map(|r| r.map(|(h, d)| (h == key.as_bytes(), d)).unwrap())
            .collect()
    }

    #[test]
    fn a_sign_in_keeps_every_device_it_registered() {
        let store = SqliteStore::open_in_memory().unwrap();
        let d = Devices::new(&store);
        let signin = SignIn::new(&store, Arc::new(Lockout::new()));
        let session = |now| {
            let token = signin.start_session(now).unwrap();
            signin.access(&token, now).unwrap().session_key.unwrap()
        };
        let (phone, second, desk) = (Key::new(), Key::new(), Key::new());
        let (one, two) = (session(1), session(1));
        // A session from before this was kept has no pair, and gets it the next time its window registers.
        d.register("owner", &phone.register("phone", "Phone", 1), 1)
            .unwrap();
        assert!(pairs(&store, &one).is_empty());
        for at in [2, 3] {
            d.register_on(
                "owner",
                Some(&one),
                &phone.register("phone", "Phone", at),
                at,
            )
            .unwrap();
        }
        assert_eq!(pairs(&store, &one), [(true, "phone".to_string())]);
        // A second key on the same sign-in, and the same device on a second sign-in.
        d.register_on(
            "owner",
            Some(&one),
            &second.register("second", "Phone", 4),
            4,
        )
        .unwrap();
        d.register_on("owner", Some(&two), &phone.register("phone", "Phone", 5), 5)
            .unwrap();
        assert_eq!(
            pairs(&store, &one),
            [
                (true, "phone".to_string()),
                (false, "phone".to_string()),
                (true, "second".to_string())
            ]
        );
        // A refused registration pairs nothing.
        assert!(d
            .register_on("owner", Some(&two), &desk.register("phone", "Phone", 6), 6)
            .is_err());
        assert_eq!(pairs(&store, &one).len(), 3);
    }

    fn count(store: &SqliteStore, sql: &str) -> i64 {
        store
            .lock()
            .unwrap()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }

    /// ADR-0203: a removal ends the person's sign-ins that ever registered the device, and nobody else's.
    #[test]
    fn removing_a_device_ends_the_sign_ins_that_registered_it() {
        let store = SqliteStore::open_in_memory().unwrap();
        let d = Devices::new(&store);
        let signin = SignIn::new(&store, Arc::new(Lockout::new()));
        let users = crate::users::Users::new(&store);
        let eda = users.add("Eda", crate::users::Role::Member, 1).unwrap().id;
        let session = |user: Option<&str>| {
            let token = signin.start_session_for(user, 1).unwrap();
            let key = signin.access(&token, 1).unwrap().session_key.unwrap();
            (token, key)
        };
        let (desk, phone, second) = (Key::new(), Key::new(), Key::new());
        let (asking, away, away_too, old, hers) = (
            session(None),
            session(None),
            session(None),
            session(None),
            session(Some(&eda)),
        );
        let on = |s: &SessionKey, r: &DeviceRegister| {
            d.register_on("owner", Some(s), r, 1).unwrap();
        };
        // The phone is on two sign-ins, one of which registered a second key later; the asking one has it as well.
        on(&asking.1, &desk.register("desk", "Desk", 1));
        on(&asking.1, &phone.register("phone", "Phone", 1));
        on(&away.1, &phone.register("phone", "Phone", 1));
        on(&away.1, &second.register("second", "Phone", 1));
        on(&away_too.1, &phone.register("phone", "Phone", 1));
        // Another person's sign-in with the same device id cannot be made by a registration; it stays even so.
        store
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO session_devices (token_hash, device_id) VALUES (?1, 'phone')",
                [hers.1.as_bytes()],
            )
            .unwrap();
        let live = |s: &(String, SessionKey)| signin.access(&s.0, 2).is_some();

        // What the asking window is told: its own sign-in is not counted, hers neither, and the phone's other key is named.
        let told =
            |asking: Option<&SessionKey>, user: &str| -> Vec<(String, Option<u32>, Vec<String>)> {
                d.list_for_window(user, asking, 2)
                    .unwrap()
                    .into_iter()
                    .map(|x| (x.device_id, x.sign_ins, x.same_sign_in))
                    .collect()
            };
        let row = |id: &str, n: u32, same: &[&str]| {
            (
                id.to_string(),
                Some(n),
                same.iter().map(ToString::to_string).collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            told(Some(&asking.1), "owner"),
            [
                row("desk", 0, &[]),
                row("phone", 2, &["second"]),
                row("second", 1, &["phone"])
            ]
        );
        assert_eq!(
            told(None, "owner"),
            [
                row("desk", 1, &["phone"]),
                row("phone", 3, &["desk", "second"]),
                row("second", 1, &["phone"])
            ]
        );
        // A list for a machine says nothing of sign-ins.
        assert!(d
            .list_all()
            .unwrap()
            .iter()
            .all(|x| x.sign_ins.is_none() && x.same_sign_in.is_empty()));

        // A refused removal ends nothing.
        assert!(d
            .remove(
                "owner",
                Some(&asking.1),
                &second.revoke("desk", "phone", 2),
                2
            )
            .is_err());
        assert!(live(&away) && live(&away_too));

        let ended = d
            .remove(
                "owner",
                Some(&asking.1),
                &desk.revoke("desk", "phone", 2),
                2,
            )
            .unwrap();
        let mut want: Vec<String> = [&away, &away_too]
            .map(|s| crate::audit::session_id(s.1.as_bytes()))
            .into();
        want.sort();
        let mut got = ended.clone();
        got.sort();
        assert_eq!(got, want);
        assert!(!live(&away) && !live(&away_too));
        assert!(live(&asking) && live(&old) && live(&hers));
        assert_eq!(
            count(
                &store,
                "SELECT COUNT(*) FROM session_devices WHERE token_hash NOT IN (SELECT token_hash FROM sessions)"
            ),
            0
        );
        // The removed phone is no longer named beside the desk, though the asking sign-in registered it once.
        assert_eq!(
            told(None, "owner"),
            [
                row("desk", 1, &[]),
                row("phone", 1, &["desk"]),
                row("second", 0, &[])
            ]
        );
        // Again: still a success, with nothing left to end. A device on no sign-in is removed the same way.
        for device in ["phone", "second"] {
            assert_eq!(
                d.remove("owner", Some(&asking.1), &desk.revoke("desk", device, 3), 3),
                Ok(Vec::new()),
                "{device}"
            );
        }
        assert!(d.list_for("owner").unwrap()[2].revoked_ms > 0);
    }

    /// Two people one after the other in one browser: neither list says a word of the other's devices or sign-ins.
    #[test]
    fn a_list_names_no_device_or_sign_in_of_another_person() {
        let store = SqliteStore::open_in_memory().unwrap();
        let d = Devices::new(&store);
        let signin = SignIn::new(&store, Arc::new(Lockout::new()));
        let eda = crate::users::Users::new(&store)
            .add("Eda", crate::users::Role::Member, 1)
            .unwrap()
            .id;
        let session = |user: Option<&str>| {
            let token = signin.start_session_for(user, 1).unwrap();
            signin.access(&token, 1).unwrap().session_key.unwrap()
        };
        let (mine, hers) = (session(None), session(Some(&eda)));
        let (browser, new) = (Key::new(), Key::new());
        d.register_on(
            "owner",
            Some(&mine),
            &browser.register("browser", "B", 1),
            1,
        )
        .unwrap();
        // The browser's key is bound to the first person: the second one's registration of it is refused and pairs nothing.
        assert!(d
            .register_on(&eda, Some(&hers), &browser.register("browser", "B", 1), 1)
            .is_err());
        d.register_on(&eda, Some(&hers), &new.register("browser-2", "B", 1), 1)
            .unwrap();
        let listed = |user: &str| -> Vec<(String, Option<u32>, Vec<String>)> {
            d.list_for_window(user, None, 2)
                .unwrap()
                .into_iter()
                .map(|x| (x.device_id, x.sign_ins, x.same_sign_in))
                .collect()
        };
        let want = [("owner", "browser"), (eda.as_str(), "browser-2")]
            .map(|(user, id)| (user, vec![(id.to_string(), Some(1), Vec::new())]));
        for (user, rows) in &want {
            assert_eq!(&listed(user), rows);
        }
        // Even with each other's device on both sign-ins, which no registration can make, nothing crosses.
        store
            .lock()
            .unwrap()
            .execute_batch(
                "INSERT OR IGNORE INTO session_devices SELECT s.token_hash, d.device_id FROM sessions s, user_devices d;",
            )
            .unwrap();
        for (user, rows) in &want {
            assert_eq!(&listed(user), rows);
        }
    }

    /// The program of before was put back for a while (ADR-0203): it signs people in and out and removes devices without knowing the
    /// pairs. What it left ends no sign-in and is told of as it is.
    #[test]
    fn what_an_older_hub_left_signs_nobody_out() {
        let dir = std::env::temp_dir().join(format!("agora-older-hub-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.db");
        let (phone, laptop) = (Key::new(), Key::new());
        {
            let store = SqliteStore::open(&path).unwrap();
            let d = Devices::new(&store);
            let signin = SignIn::new(&store, Arc::new(Lockout::new()));
            for (id, key) in [("phone", &phone), ("laptop", &laptop)] {
                let token = signin.start_session_for(None, 1).unwrap();
                let session = signin.access(&token, 1).unwrap().session_key.unwrap();
                d.register_on("owner", Some(&session), &key.register(id, id, 1), 1)
                    .unwrap();
            }
            // As 0.3.100 does it: the phone is removed and nothing else, the laptop signs out, a third browser signs in.
            store
                .lock()
                .unwrap()
                .execute_batch(
                    "UPDATE user_devices SET revoked_ms = 5 WHERE device_id = 'phone';
                     DELETE FROM sessions WHERE token_hash IN (SELECT token_hash FROM session_devices WHERE device_id = 'laptop');
                     INSERT INTO sessions (token_hash, created_ms, expires_ms) VALUES (x'aa', 1, 9999999999999);",
                )
                .unwrap();
        }
        let store = SqliteStore::open(&path).unwrap();
        let left: i64 = store
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 2, "the phone's sign-in and the third browser's");
        let mut told: Vec<(String, Option<u32>)> = Devices::new(&store)
            .list_for_window("owner", None, 2)
            .unwrap()
            .into_iter()
            .map(|x| (x.device_id, x.sign_ins))
            .collect();
        told.sort();
        assert_eq!(
            told,
            [
                ("laptop".to_string(), Some(0)),
                ("phone".to_string(), Some(1))
            ]
        );
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The first key of a sign-in removed: the sign-in ends, though it has registered another since.
    #[test]
    fn a_second_key_does_not_keep_the_sign_in_of_the_first() {
        let store = SqliteStore::open_in_memory().unwrap();
        let d = Devices::new(&store);
        let signin = SignIn::new(&store, Arc::new(Lockout::new()));
        let token = signin.start_session(1).unwrap();
        let phone = signin.access(&token, 1).unwrap().session_key.unwrap();
        let (desk, first, second) = (Key::new(), Key::new(), Key::new());
        d.register("owner", &desk.register("desk", "Desk", 1), 1)
            .unwrap();
        for (key, id) in [(&first, "first"), (&second, "second")] {
            d.register_on("owner", Some(&phone), &key.register(id, "Phone", 1), 1)
                .unwrap();
        }
        let ended = d
            .remove("owner", None, &desk.revoke("desk", "first", 2), 2)
            .unwrap();
        assert_eq!(ended, [crate::audit::session_id(phone.as_bytes())]);
        assert!(signin.access(&token, 2).is_none());
        assert_eq!(count(&store, "SELECT COUNT(*) FROM session_devices"), 0);
    }

    /// Both or neither: a store that cannot end the sign-ins keeps the device too, and says so.
    #[test]
    fn a_removal_the_store_cannot_finish_changes_nothing() {
        let store = SqliteStore::open_in_memory().unwrap();
        let d = Devices::new(&store);
        let signin = SignIn::new(&store, Arc::new(Lockout::new()));
        let token = signin.start_session(1).unwrap();
        let phone = signin.access(&token, 1).unwrap().session_key.unwrap();
        let (desk, key) = (Key::new(), Key::new());
        d.register("owner", &desk.register("desk", "Desk", 1), 1)
            .unwrap();
        d.register_on("owner", Some(&phone), &key.register("phone", "Phone", 1), 1)
            .unwrap();
        store
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TEMP TRIGGER no_end BEFORE DELETE ON sessions BEGIN SELECT RAISE(ABORT, 'full'); END;",
            )
            .unwrap();
        let e = d
            .remove("owner", None, &desk.revoke("desk", "phone", 2), 2)
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::Internal);
        let said = format!("{e:?}");
        assert!(
            !said.contains(&crate::signin::session_key(&token)),
            "{said}"
        );
        assert_eq!(d.list_for("owner").unwrap()[1].revoked_ms, 0);
        assert_eq!(count(&store, "SELECT COUNT(*) FROM device_revocations"), 0);
        assert!(signin.access(&token, 2).is_some());
    }

    #[test]
    fn a_session_that_is_over_or_another_persons_registers_nothing() {
        let store = SqliteStore::open_in_memory().unwrap();
        let d = Devices::new(&store);
        let signin = SignIn::new(&store, Arc::new(Lockout::new()));
        let token = signin.start_session(1).unwrap();
        let session = signin.access(&token, 1).unwrap().session_key.unwrap();
        let key = Key::new();
        let refused = |user: &str, now: u64| {
            let e = d
                .register_on(
                    user,
                    Some(&session),
                    &key.register("phone", "Phone", now),
                    now,
                )
                .unwrap_err();
            assert_eq!(e.code, ErrorCode::AuthUnauthenticated);
            assert!(e.params.is_empty(), "{e:?}");
            assert!(pairs(&store, &session).is_empty());
            assert!(d.list_for(user).unwrap().is_empty(), "{user}");
        };
        refused("eda", 2);
        refused("owner", crate::signin::SESSION_TTL_MS + 1);
        assert!(signin.end(&token).unwrap());
        refused("owner", 2);
    }

    #[test]
    fn only_devices_not_revoked_count_toward_the_limit() {
        let store = SqliteStore::open_in_memory().unwrap();
        let d = Devices::new(&store);
        let keeper = Key::new();
        d.register("owner", &keeper.register("keep", "k", 1), 1)
            .unwrap();
        for i in 1..MAX_DEVICES_PER_USER {
            let k = Key::new();
            d.register("owner", &k.register(&format!("d{i}"), "x", 1), 1)
                .unwrap();
            if i == 1 {
                d.record_revocation("owner", &keeper.revoke("keep", "d1", 2), 2)
                    .unwrap();
            }
        }
        // 64 registered, one of them revoked: one more fits, then the limit holds.
        d.register("owner", &Key::new().register("more", "x", 3), 3)
            .unwrap();
        assert_eq!(
            d.register("owner", &Key::new().register("over", "x", 3), 3)
                .unwrap_err()
                .code,
            ErrorCode::NodeResourceLimit
        );
    }

    #[test]
    fn a_machine_is_offered_only_the_devices_of_people_who_work_on_it() {
        use crate::users::{Role, Users};
        let store = SqliteStore::open_in_memory().unwrap();
        let d = Devices::new(&store);
        let users = Users::new(&store);
        let eda = users.add("Eda", Role::Member, 1).unwrap();
        let ali = users.add("Ali", Role::Member, 1).unwrap();
        let boss = users.add("Boss", Role::Owner, 1).unwrap();
        users.grant(&eda.id, "laptop", "web").unwrap();
        users.grant(&ali.id, "vps", "api").unwrap();
        for (user, id) in [
            ("owner", "o"),
            (eda.id.as_str(), "e"),
            (ali.id.as_str(), "a"),
            (boss.id.as_str(), "b"),
        ] {
            d.register(user, &Key::new().register(id, "x", 1), 1)
                .unwrap();
        }
        let ids = |node: &str| -> Vec<String> {
            d.list_for_node(node)
                .unwrap()
                .into_iter()
                .map(|x| x.device_id)
                .collect()
        };
        assert_eq!(ids("laptop"), ["o", "e", "b"]);
        assert_eq!(ids("vps"), ["o", "a", "b"]);
        assert_eq!(ids("pi"), ["o", "b"]);
    }

    #[test]
    fn records_dated_in_the_future_are_refused() {
        let store = SqliteStore::open_in_memory().unwrap();
        let d = Devices::new(&store);
        let (a, b) = (Key::new(), Key::new());
        d.register("owner", &a.register("a", "A", 1), 1).unwrap();
        d.register("owner", &b.register("b", "B", 1), 1).unwrap();
        let far = u64::MAX / 2;
        assert_eq!(
            d.record_revocation("owner", &a.revoke("a", "b", far), 10)
                .unwrap_err()
                .code,
            ErrorCode::ProtocolInvalidMessage
        );
        assert!(d.for_machines(10).unwrap().1.is_empty());
        let e = a.endorse("a", "b", &b.public(), 10 + ASK_SKEW_MS + 1, 86_400_000);
        assert!(d.record_endorsement("owner", &e, 10).is_err());
    }

    #[test]
    fn revoked_and_forgotten_device_cannot_re_register_f2778() {
        let store = SqliteStore::open_in_memory().unwrap();
        let d = Devices::new(&store);
        let (k1, k2) = (Key::new(), Key::new());
        d.register("owner", &k1.register("dev-1", "Phone", 10), 10)
            .unwrap();
        d.register("owner", &k2.register("dev-2", "Laptop", 10), 10)
            .unwrap();
        d.record_revocation("owner", &k1.revoke("dev-1", "dev-2", 20), 20)
            .unwrap();
        assert!(d.forget("dev-2").unwrap());
        assert_eq!(
            d.register("owner", &k2.register("dev-2", "Laptop", 30), 30)
                .unwrap_err()
                .code,
            ErrorCode::DeviceUnknown
        );
    }
}
