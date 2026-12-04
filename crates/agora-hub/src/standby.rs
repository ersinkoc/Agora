//! ADR-0086 Amendment B (t-947): the owner's permission for a machine to keep a standby copy of the hub (a standby grant), and its
//! withdrawal. The hub never signs one: it drafts the grant it would take next (its group, the next serial for the machine, its time),
//! the owner's device signs it, and the hub checks the signed grant here before it takes it. A taken grant is one event of the hub's log
//! (`StandbyGrantChanged`), written in one append: the view rebuilt from the log is the only place it is kept ([`Kept`]), so an export
//! and a takeover carry it, and a crash leaves it either taken or not.
//!
//! A grant is **in force** only while it allows, its signer is still one of the owner's own devices that is not revoked, and the machine
//! has held a node certificate of this hub without a gap since the hub took the grant ([`in_force`]): removing the owner's device that
//! signed it ends it, and so does revoking the machine (a machine enrolled again under the same name needs a new grant; a certificate
//! renewal, ADR-0085, overlaps the old one and leaves no gap). The owner grants again from a device they still hold. The replication
//! server checks this each time it serves a standby (step 4). The serial is the only guard against a replayed grant: `issued_at_ms` is
//! shown, never checked.

use agora_protocol::standby_grant::signed_message;
use agora_protocol::v1::StandbyGrant;
use agora_protocol::{Error, ErrorCode};

use crate::store::{SqliteStore, StoreError};

/// Longest node id and signer device id taken.
pub const MAX_ID: usize = 128;

/// A machine's grant as the hub took it: the grant, and when the hub took it (its event's time, the hub's clock), from which the
/// machine's certificates must cover every moment for the grant to be in force.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub grant: StandbyGrant,
    pub taken_at_ms: u64,
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::HubStandbyInvalid).with("field", field)
}

fn plain_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_ID && !s.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// The serial after `last` (1 for a machine's first grant); `None` past the last serial there is.
pub fn next_serial(last: Option<&StandbyGrant>) -> Option<u64> {
    match last {
        None => Some(1),
        Some(l) => l.serial.checked_add(1),
    }
}

/// The grant the hub would take next for `node_id`: its group, the next serial for the machine, its time, `allowed` as asked, and no
/// signer or signature yet (the owner's device fills and signs them). Refused when no serial is left.
pub fn draft(
    group_id: &str,
    node_id: &str,
    allowed: bool,
    last: Option<&StandbyGrant>,
    now_ms: u64,
) -> Result<StandbyGrant, Error> {
    Ok(StandbyGrant {
        group_id: group_id.to_string(),
        node_id: node_id.to_string(),
        allowed,
        serial: next_serial(last).ok_or_else(|| invalid("serial"))?,
        issued_at_ms: now_ms,
        signer_device_id: String::new(),
        signature: Vec::new(),
    })
}

/// Checks a signed grant against this hub: its shape, this hub's group, a machine this hub has enrolled and not revoked (`enrolled`),
/// the next serial after `last` (the one taken for the machine), and a signature by `signer_key` (the owner's own device the grant
/// names, not revoked, looked up by the caller; `None` when it is not one).
pub fn check(
    g: &StandbyGrant,
    group_id: &str,
    enrolled: bool,
    last: Option<&StandbyGrant>,
    signer_key: Option<&[u8]>,
) -> Result<(), Error> {
    if !crate::hub_record::is_group_id(&g.group_id) {
        return Err(invalid("group_id"));
    }
    if !plain_id(&g.node_id) {
        return Err(invalid("node_id"));
    }
    if !plain_id(&g.signer_device_id) {
        return Err(invalid("signer_device_id"));
    }
    if g.signature.len() != 64 {
        return Err(invalid("signature"));
    }
    if g.group_id != group_id {
        return Err(Error::new(ErrorCode::HubStandbyOtherGroup));
    }
    if !enrolled {
        return Err(
            Error::new(ErrorCode::HubStandbyUnknownMachine).with("node_id", g.node_id.as_str())
        );
    }
    let next = next_serial(last).ok_or_else(|| invalid("serial"))?;
    if g.serial != next {
        return Err(
            Error::new(ErrorCode::HubStandbyStale).with("serial", next.to_string().as_str())
        );
    }
    let untrusted = || {
        Error::new(ErrorCode::HubStandbyUntrusted).with("device_id", g.signer_device_id.as_str())
    };
    let key = signer_key.ok_or_else(untrusted)?;
    if !crate::devices::verifies(key, &signed_message(g), &g.signature) {
        return Err(untrusted());
    }
    Ok(())
}

/// Whether a taken grant lets its machine keep a standby copy now: it allows, its signer is still one of the owner's own devices that is
/// not revoked (`signer_key`, looked up now) whose signature verifies, and the machine's certificates (`certificates`, each `(enrolled_ms,
/// revoked_ms)`) cover every moment from when the hub took it to now with no gap.
pub fn in_force(
    k: &Kept,
    signer_key: Option<&[u8]>,
    certificates: &[(u64, Option<u64>)],
    now_ms: u64,
) -> bool {
    k.grant.allowed
        && signer_key.is_some_and(|key| {
            crate::devices::verifies(key, &signed_message(&k.grant), &k.grant.signature)
        })
        && covered(certificates, k.taken_at_ms, now_ms)
}

/// Whether the intervals `[enrolled_ms, revoked_ms)` (an open end for a certificate not revoked) cover every moment of `[from, to]`.
pub fn covered(certificates: &[(u64, Option<u64>)], from: u64, to: u64) -> bool {
    let mut at = from;
    loop {
        // The furthest any certificate valid at `at` reaches.
        let reach = certificates
            .iter()
            .filter(|(start, end)| *start <= at && end.is_none_or(|e| e > at))
            .map(|(_, end)| end.unwrap_or(u64::MAX))
            .max();
        match reach {
            None => return false,
            Some(u64::MAX) => return true,
            Some(end) if end > to => return true,
            Some(end) => at = end,
        }
    }
}

/// Whether `node_id` holds a node certificate of this hub that is not revoked.
pub fn enrolled(store: &SqliteStore, node_id: &str) -> Result<bool, StoreError> {
    Ok(certificates(store, node_id)?
        .iter()
        .any(|(_, revoked)| revoked.is_none()))
}

/// Every node certificate this hub issued `node_id`, as `(enrolled_ms, revoked_ms)`.
pub fn certificates(
    store: &SqliteStore,
    node_id: &str,
) -> Result<Vec<(u64, Option<u64>)>, StoreError> {
    let conn = store.lock()?;
    let mut st =
        conn.prepare_cached("SELECT enrolled_ms, revoked_ms FROM devices WHERE node_id = ?1")?;
    let rows = st.query_map([node_id], |r| {
        let start: i64 = r.get(0)?;
        let end: Option<i64> = r.get(1)?;
        Ok((
            u64::try_from(start).unwrap_or(0),
            end.map(|e| u64::try_from(e).unwrap_or(0)),
        ))
    })?;
    rows.collect::<Result<_, _>>().map_err(Into::into)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::hub::Hub;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

    /// Now, for "in force": later than every time the tests write.
    const NOW: u64 = 1_000_000;

    struct Device {
        id: String,
        key: EcdsaKeyPair,
    }

    fn device(store: &SqliteStore, id: &str, user: &str) -> Device {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
            .unwrap();
        store
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO user_devices (device_id, user_id, name, public_key, created_ms, last_used_ms) VALUES (?1, ?2, 'd', ?3, 1, 1)",
                rusqlite::params![id, user, key.public_key().as_ref().to_vec()],
            )
            .unwrap();
        Device { id: id.into(), key }
    }

    fn enrol(store: &SqliteStore, node: &str, serial: &str, at: u64) {
        store
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO devices (serial, node_id, enrolled_ms) VALUES (?1, ?2, ?3)",
                rusqlite::params![serial, node, i64::try_from(at).unwrap()],
            )
            .unwrap();
    }

    fn sign(d: &Device, mut g: StandbyGrant) -> StandbyGrant {
        g.signer_device_id = d.id.clone();
        g.signature = d
            .key
            .sign(&ring::rand::SystemRandom::new(), &signed_message(&g))
            .unwrap()
            .as_ref()
            .to_vec();
        g
    }

    fn code(r: Result<(), Error>) -> String {
        r.unwrap_err().code.as_str().to_string()
    }

    /// The owner drafts, signs and sets a grant, then withdraws it: each one event of the log (the view holds it as taken), each
    /// audited, in force only while it allows; the drafts count the serial on, and a hub opened again on the same log keeps it.
    #[test]
    fn the_owner_grants_and_withdraws_and_each_is_kept_and_audited() {
        let dir = std::env::temp_dir().join(format!("agora-standby-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
        let owner = device(hub.store(), "browser-1", "owner");
        enrol(hub.store(), "laptop", "s-1", 1);
        assert!(!hub.standby_in_force("laptop", NOW));
        let first = hub.standby_draft("laptop", true, 10).unwrap();
        assert_eq!(
            (first.serial, first.allowed, first.issued_at_ms),
            (1, true, 10)
        );
        assert_eq!(first.group_id, hub.group_id().unwrap());
        let first = sign(&owner, first);
        hub.standby_set(&first, "owner", "a1b2c3", 11).unwrap();
        assert!(hub.standby_in_force("laptop", NOW));
        assert_eq!(
            hub.standby_kept("laptop"),
            Some(Kept {
                grant: first.clone(),
                taken_at_ms: 11
            })
        );
        let off = hub.standby_draft("laptop", false, 20).unwrap();
        assert_eq!(off.serial, 2);
        hub.standby_set(&sign(&owner, off), "owner", "a1b2c3", 21)
            .unwrap();
        assert!(!hub.standby_in_force("laptop", NOW));
        assert_eq!(hub.standby_grants().len(), 1);
        assert!(!hub.standby_grants()[0].grant.allowed);
        let rows = crate::audit::Audit::new(hub.store())
            .list(0, None, 10)
            .unwrap();
        let actions: Vec<(&str, &str)> = rows
            .iter()
            .map(|r| (r.action.as_str(), r.node.as_str()))
            .collect();
        assert!(
            actions.contains(&("standby.allow[device=browser-1]", "laptop")),
            "{actions:?}"
        );
        assert!(
            actions.contains(&("standby.withdraw[device=browser-1]", "laptop")),
            "{actions:?}"
        );
        // The log is the only place: a hub opened again on it has the same.
        drop(hub);
        let again = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
        assert_eq!(again.standby_kept("laptop").unwrap().grant.serial, 2);
        assert_eq!(again.standby_draft("laptop", true, 30).unwrap().serial, 3);
        // A machine this hub has not enrolled has no draft.
        assert_eq!(
            again
                .standby_draft("ghost", true, 30)
                .unwrap_err()
                .code
                .as_str(),
            "hub.standby_unknown_machine"
        );
        drop(again);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What is refused, each with its own code, and nothing is taken: a replayed grant (the serial), another person's device, a revoked
    /// owner device, an altered grant, another group, an unknown or revoked machine, a malformed one.
    #[test]
    fn a_grant_that_does_not_hold_is_refused_with_its_reason() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let owner = device(hub.store(), "browser-1", "owner");
        let member = device(hub.store(), "browser-2", "ayla");
        enrol(hub.store(), "laptop", "s-1", 1);
        let grant = sign(&owner, hub.standby_draft("laptop", true, 1).unwrap());
        hub.standby_set(&grant, "owner", "", 2).unwrap();
        // The same grant again: the next serial is 2.
        assert_eq!(
            code(hub.standby_set(&grant, "owner", "", 3)),
            "hub.standby_stale"
        );
        let next = hub.standby_draft("laptop", false, 4).unwrap();
        assert_eq!(
            code(hub.standby_set(&sign(&member, next.clone()), "owner", "", 5)),
            "hub.standby_untrusted"
        );
        let mut altered = sign(&owner, next.clone());
        altered.allowed = true;
        assert_eq!(
            code(hub.standby_set(&altered, "owner", "", 5)),
            "hub.standby_untrusted"
        );
        let mut other = next.clone();
        other.group_id = "ffffffffffffffffffffffffffffffff".into();
        assert_eq!(
            code(hub.standby_set(&sign(&owner, other), "owner", "", 5)),
            "hub.standby_other_group"
        );
        let mut bad = sign(&owner, next.clone());
        bad.signature.truncate(10);
        assert_eq!(
            code(hub.standby_set(&bad, "owner", "", 5)),
            "hub.standby_invalid"
        );
        let mut ghost = next.clone();
        ghost.node_id = "ghost".into();
        assert_eq!(
            code(hub.standby_set(&sign(&owner, ghost), "owner", "", 5)),
            "hub.standby_unknown_machine"
        );
        // The owner's device revoked: its signature no longer counts, and the grant it signed is no longer in force.
        assert!(hub.standby_in_force("laptop", NOW));
        hub.store()
            .lock()
            .unwrap()
            .execute(
                "UPDATE user_devices SET revoked_ms = 7 WHERE device_id = 'browser-1'",
                [],
            )
            .unwrap();
        assert!(!hub.standby_in_force("laptop", NOW));
        assert_eq!(
            code(hub.standby_set(&sign(&owner, next), "owner", "", 8)),
            "hub.standby_untrusted"
        );
        // The machine revoked: no grant of it is taken.
        let again = device(hub.store(), "browser-3", "owner");
        let renewed = sign(&again, hub.standby_draft("laptop", true, 9).unwrap());
        hub.store()
            .lock()
            .unwrap()
            .execute(
                "UPDATE devices SET revoked_ms = 9 WHERE node_id = 'laptop'",
                [],
            )
            .unwrap();
        assert_eq!(
            code(hub.standby_set(&renewed, "owner", "", 10)),
            "hub.standby_unknown_machine"
        );
        // Through all of it only the first grant was taken.
        assert_eq!(
            hub.standby_grants()
                .iter()
                .map(|k| k.grant.clone())
                .collect::<Vec<_>>(),
            vec![grant]
        );
    }

    /// agent-113's review: a machine revoked and enrolled again under the same name does not bring its old grant back (a gap in its
    /// certificates since the grant), while a certificate renewal (the new one issued before the old one is revoked) keeps it.
    #[test]
    fn a_machine_enrolled_again_needs_a_new_grant_and_a_renewal_does_not() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let owner = device(hub.store(), "browser-1", "owner");
        enrol(hub.store(), "laptop", "s-1", 1);
        hub.standby_set(
            &sign(&owner, hub.standby_draft("laptop", true, 10).unwrap()),
            "owner",
            "",
            11,
        )
        .unwrap();
        // A renewal: the new certificate at 40, the old one revoked at 45.
        enrol(hub.store(), "laptop", "s-2", 40);
        hub.store()
            .lock()
            .unwrap()
            .execute(
                "UPDATE devices SET revoked_ms = 45 WHERE serial = 's-1'",
                [],
            )
            .unwrap();
        assert!(hub.standby_in_force("laptop", NOW));
        // Revoked at 50, enrolled again at 60: the grant taken at 11 is no longer in force, though the machine is enrolled.
        hub.store()
            .lock()
            .unwrap()
            .execute(
                "UPDATE devices SET revoked_ms = 50 WHERE serial = 's-2'",
                [],
            )
            .unwrap();
        enrol(hub.store(), "laptop", "s-3", 60);
        assert!(enrolled(hub.store(), "laptop").unwrap());
        assert!(!hub.standby_in_force("laptop", NOW));
        // A new grant, taken after the new enrolment, is.
        hub.standby_set(
            &sign(&owner, hub.standby_draft("laptop", true, 70).unwrap()),
            "owner",
            "",
            71,
        )
        .unwrap();
        assert!(hub.standby_in_force("laptop", NOW));
    }

    /// agent-113's review: the event is the one write. When the store refuses it, nothing is taken and nothing is audited as taken, and
    /// the same grant is taken once the store writes again (it is not "stale").
    #[test]
    fn a_grant_the_log_does_not_take_is_not_taken() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let owner = device(hub.store(), "browser-1", "owner");
        enrol(hub.store(), "laptop", "s-1", 1);
        let grant = sign(&owner, hub.standby_draft("laptop", true, 10).unwrap());
        hub.store()
            .lock()
            .unwrap()
            .execute_batch("CREATE TRIGGER refuse BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'disk full'); END;")
            .unwrap();
        assert_eq!(code(hub.standby_set(&grant, "owner", "", 11)), "internal");
        assert_eq!(hub.standby_kept("laptop"), None);
        assert!(!hub.standby_in_force("laptop", NOW));
        let rows = crate::audit::Audit::new(hub.store())
            .list(0, None, 10)
            .unwrap();
        assert!(
            rows.iter().all(|r| !r.action.starts_with("standby.allow")),
            "{rows:?}"
        );
        hub.store()
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER refuse;")
            .unwrap();
        hub.standby_set(&grant, "owner", "", 12).unwrap();
        assert!(hub.standby_in_force("laptop", NOW));
    }

    /// No serial past the last: refused, never the same serial again.
    #[test]
    fn the_last_serial_has_no_next() {
        let last = StandbyGrant {
            serial: u64::MAX,
            ..Default::default()
        };
        assert_eq!(next_serial(Some(&last)), None);
        assert_eq!(
            draft("g", "n", true, Some(&last), 1)
                .unwrap_err()
                .code
                .as_str(),
            "hub.standby_invalid"
        );
        assert_eq!(next_serial(None), Some(1));
    }

    #[test]
    fn certificates_cover_a_span_only_without_a_gap() {
        assert!(covered(&[(1, None)], 5, 100));
        assert!(covered(&[(1, Some(50)), (40, None)], 5, 100));
        assert!(covered(&[(1, Some(50)), (50, None)], 5, 100));
        assert!(!covered(&[(1, Some(50)), (60, None)], 5, 100));
        assert!(!covered(&[(10, None)], 5, 100));
        assert!(!covered(&[(1, Some(50))], 5, 100));
        assert!(covered(&[(1, Some(500))], 5, 100));
        assert!(!covered(&[], 5, 100));
    }
}
