//! ADR-0086 step 2 (M3.9): the hub record at the node. The hub offers the record in force (`HubRecordOffer`); the node takes it only
//! when one of the owner's own devices it trusts now signed it ([`crate::device_trust::DeviceTrust::owner_signer`]), it names a CA this
//! node pins, it is of this node's group, and it is newer than the one kept. It is kept in the node's data folder, states its epoch in
//! the node's `Hello` (fencing), and gives the node more addresses to dial its hub at. Nothing here is on an agent's path.

use std::path::{Path, PathBuf};

use agora_protocol::hub_record::{is_newer, signed_message, MAX_ADDRESSES};
use agora_protocol::v1::HubRecord;
use agora_protocol::{Error, ErrorCode};
use prost::Message;

/// The capability of a node that keeps a hub record.
pub const CAPABILITY: &str = "hub.record";
/// The record this node took, in its data folder (protobuf, owner-only, written whole).
pub const FILE: &str = "hub-record";
/// The last offer this node refused because another record of the same pair, or a record of another Agora, was offered
/// (`<code> <epoch> <serial> <signer> <at ms>`): what `agora status` shows the owner. Other refusals (stale, untrusted, malformed) are
/// in the node's log and its device-trust log only.
pub const REFUSED_FILE: &str = "hub-record-refused";
/// The largest record file read.
const MAX_FILE: u64 = 64 * 1024;
const MAX_NAME: usize = 64;
const MAX_ADDRESS: usize = 255;

/// Where the record is kept, and the CA (or CAs) this node pinned when it joined.
#[derive(Debug, Clone)]
pub struct Place {
    pub dir: PathBuf,
    pub ca_pem: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
}

/// SHA-256 of a record's signed bytes: what the next one names as `previous_record_hash`.
pub fn record_hash(r: &HubRecord) -> String {
    sha256_hex(&signed_message(r))
}

/// The fingerprints (SHA-256 of the DER) of every certificate in `pem`, in order; empty when none parses.
pub fn fingerprints(pem: &str) -> Vec<String> {
    use rustls::pki_types::pem::PemObject;
    rustls::pki_types::CertificateDer::pem_slice_iter(pem.as_bytes())
        .filter_map(Result::ok)
        .map(|der| sha256_hex(der.as_ref()))
        .collect()
}

/// The record this node keeps, or `None` (none taken, or a file that is not one: too large, a link, not a record).
pub fn read(dir: &Path) -> Option<HubRecord> {
    let bytes =
        agora_platform::read_small_regular_file_no_follow(&dir.join(FILE), MAX_FILE).ok()?;
    HubRecord::decode(bytes.as_slice()).ok()
}

/// The epoch of the record this node keeps (0: none): what its `Hello` states.
pub fn epoch(dir: &Path) -> u64 {
    read(dir).map_or(0, |r| r.epoch)
}

fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_group_id(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// What [`check`] decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken {
    /// Newer than the one kept (or the first): keep it. `gap`: it does not chain to the one kept (this node missed one).
    New { gap: bool },
    /// The one kept, offered again.
    Same,
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::HubRecordInvalid).with("field", field)
}

/// Checks an offered record as docs/specs/protocol.md "The hub record" says: its shape; its CA, which must be one this node pins (no
/// other CA until ADR-0086 step 3); its group, which must be the kept record's; its signer, one of the owner's own devices trusted
/// here now, not limited, not revoked, with a signature over its bytes; and its order after the kept one (same pair and same hash:
/// nothing new; another hash: a conflict; lower: stale).
pub fn check(
    r: &HubRecord,
    kept: Option<&HubRecord>,
    pinned_ca_pem: &str,
    devices: &crate::device_trust::DeviceTrust,
    now_ms: u64,
) -> Result<Taken, Error> {
    if !is_group_id(&r.group_id) {
        return Err(invalid("group_id"));
    }
    if r.hub_name.chars().count() > MAX_NAME || r.hub_name.chars().any(char::is_control) {
        return Err(invalid("hub_name"));
    }
    if r.addresses.len() > MAX_ADDRESSES
        || r.addresses.iter().any(|a| {
            a.is_empty()
                || a.len() > MAX_ADDRESS
                || a.chars()
                    .any(|c| c.is_control() || c.is_whitespace() || c == '/')
        })
    {
        return Err(invalid("addresses"));
    }
    if !is_hash(&r.ca_fingerprint) {
        return Err(invalid("ca_fingerprint"));
    }
    if fingerprints(&r.ca_cert_pem).first() != Some(&r.ca_fingerprint) {
        return Err(invalid("ca_cert_pem"));
    }
    if !(r.previous_record_hash.is_empty() || is_hash(&r.previous_record_hash)) {
        return Err(invalid("previous_record_hash"));
    }
    if r.signature.len() != 64 {
        return Err(invalid("signature"));
    }
    // Bound to what this node joined: a CA it pins. The first record taken fixes the group; later ones must be of it.
    if !fingerprints(pinned_ca_pem).contains(&r.ca_fingerprint) {
        return Err(Error::new(ErrorCode::HubRecordOtherGroup));
    }
    if kept.is_some_and(|k| k.group_id != r.group_id) {
        return Err(Error::new(ErrorCode::HubRecordOtherGroup));
    }
    let untrusted =
        || Error::new(ErrorCode::HubRecordUntrusted).with("device_id", r.signer_device_id.as_str());
    let key = devices
        .owner_signer(&r.signer_device_id, now_ms)
        .map_err(|_| untrusted())?;
    if !crate::device_trust::verifies(&key, &signed_message(r), &r.signature) {
        return Err(untrusted());
    }
    let Some(k) = kept else {
        return Ok(Taken::New { gap: false });
    };
    let at = |code: ErrorCode| {
        Error::new(code)
            .with("epoch", k.epoch.to_string().as_str())
            .with("serial", k.serial.to_string().as_str())
    };
    if (r.epoch, r.serial) == (k.epoch, k.serial) {
        return if record_hash(r) == record_hash(k) {
            Ok(Taken::Same)
        } else {
            Err(at(ErrorCode::HubRecordConflict))
        };
    }
    if !is_newer(r, k) {
        return Err(at(ErrorCode::HubRecordStale));
    }
    Ok(Taken::New {
        gap: r.previous_record_hash != record_hash(k),
    })
}

/// One record checked and taken at a time on this node.
static TAKING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The hub's `HubRecordOffer`: checked ([`check`]) and, when newer, kept (written whole, owner-only, before the answer). Returns what
/// was decided; the caller answers the hub with it.
pub fn offer(
    place: &Place,
    devices: &crate::device_trust::DeviceTrust,
    r: &HubRecord,
    now_ms: u64,
) -> Result<Taken, Error> {
    let _one = TAKING.lock().unwrap_or_else(|p| p.into_inner());
    let kept = read(&place.dir);
    let taken = check(r, kept.as_ref(), &place.ca_pem, devices, now_ms);
    // Every refusal goes to the node's device-trust log; a conflicting record or one of another Agora also to `agora status`.
    if let Err(e) = &taken {
        let code = e.code.as_str();
        crate::log_line!(
            "hub record refused: {code} epoch {} serial {}",
            r.epoch,
            r.serial
        );
        crate::device_trust::audit(
            &devices
                .file()
                .with_file_name(crate::device_trust::AUDIT_FILE),
            now_ms,
            "hub_record",
            &r.signer_device_id,
            "hub",
            &format!("{code}.e{}.s{}", r.epoch, r.serial),
        );
        if matches!(
            e.code,
            ErrorCode::HubRecordConflict | ErrorCode::HubRecordOtherGroup
        ) {
            let note = format!(
                "{code} {} {} {} {now_ms}\n",
                r.epoch,
                r.serial,
                crate::device_trust::shown(&r.signer_device_id, 64)
                    .replace(char::is_whitespace, "?")
            );
            let _ = agora_platform::write_private_durable(
                &place.dir.join(REFUSED_FILE),
                note.as_bytes(),
            );
        }
    }
    let taken = taken?;
    if let Taken::New { gap } = taken {
        // Durable: a torn file would read as no record and drop the epoch this node states (the fencing) to 0.
        agora_platform::write_private_durable(&place.dir.join(FILE), &r.encode_to_vec())
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "hub-record"))?;
        crate::log_line!(
            "hub record taken: epoch {} serial {}{}",
            r.epoch,
            r.serial,
            if gap { " (after a gap)" } else { "" }
        );
    }
    Ok(taken)
}

/// The last conflicting or other-Agora offer this node refused: `(code, epoch, serial, signer, at ms)`.
pub fn last_refused(dir: &Path) -> Option<(String, u64, u64, String, u64)> {
    let bytes =
        agora_platform::read_small_regular_file_no_follow(&dir.join(REFUSED_FILE), 1024).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let mut w = text.split_whitespace();
    let code = w.next()?.to_string();
    let epoch = w.next()?.parse().ok()?;
    let serial = w.next()?.parse().ok()?;
    let signer = w.next()?.to_string();
    let at = w.next()?.parse().ok()?;
    Some((code, epoch, serial, signer, at))
}

/// The URLs a node dials its hub at, in order: the link's own, then each address of the record it keeps (`wss://host:port`), each
/// once. Every one is still checked against the pinned CA and the certificate's names, as the link's own is.
pub fn dial_urls(link_url: &str, dir: Option<&Path>) -> Vec<String> {
    let mut out = vec![link_url.to_string()];
    if !link_url.starts_with("wss://") {
        return out;
    }
    if let Some(r) = dir.and_then(read) {
        for a in r.addresses.iter().take(MAX_ADDRESSES) {
            let url = format!("wss://{a}");
            if !out.contains(&url) {
                out.push(url);
            }
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

    fn key() -> EcdsaKeyPair {
        let rng = SystemRandom::new();
        let pk = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pk.as_ref(), &rng).unwrap()
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agora-hubrec-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A CA certificate (PEM) made for the test, and its fingerprint.
    fn ca() -> (String, String) {
        let key = rcgen::KeyPair::generate().unwrap();
        let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        let pem = params.self_signed(&key).unwrap().pem();
        let fp = fingerprints(&pem)[0].clone();
        (pem, fp)
    }

    fn record(ca: &(String, String), epoch: u64, serial: u64, prev: &str) -> HubRecord {
        HubRecord {
            group_id: "0123456789abcdef0123456789abcdef".into(),
            epoch,
            serial,
            hub_name: "hub".into(),
            addresses: vec!["hub.local:7443".into(), "192.168.1.20:7443".into()],
            ca_fingerprint: ca.1.clone(),
            ca_cert_pem: ca.0.clone(),
            previous_record_hash: prev.into(),
            issued_at_ms: 1,
            ..Default::default()
        }
    }

    fn sign(k: &EcdsaKeyPair, mut r: HubRecord, device: &str) -> HubRecord {
        r.signer_device_id = device.into();
        r.signature = k
            .sign(&SystemRandom::new(), &signed_message(&r))
            .unwrap()
            .as_ref()
            .to_vec();
        r
    }

    /// Taken from the owner's own device for a pinned CA, kept and stated as the epoch; refused for another signer (not marked,
    /// another person's, revoked), another CA or group, a replay, a conflict, a malformed field; a newer one that does not chain is
    /// taken with the gap noted.
    #[test]
    fn a_node_takes_a_record_only_from_the_owners_device_for_its_pinned_ca_and_newer() {
        let d = dir("offer");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let (mine, theirs, old) = (key(), key(), key());
        crate::device_trust::confirm(&file, "web-mine", mine.public_key().as_ref(), true).unwrap();
        crate::device_trust::confirm(&file, "web-eda", theirs.public_key().as_ref(), false)
            .unwrap();
        crate::device_trust::confirm(&file, "web-old", old.public_key().as_ref(), false).unwrap();
        let devices = crate::device_trust::DeviceTrust::new("laptop", &file);
        let pinned = ca();
        let place = Place {
            dir: d.clone(),
            ca_pem: pinned.0.clone(),
        };
        let now = crate::grants::now_ms();
        let code = |r: Result<Taken, Error>| r.unwrap_err().code;
        let first = sign(&mine, record(&pinned, 1, 1, ""), "web-mine");
        // Another person's device, a device without the mark, an unknown one: untrusted, nothing kept.
        for (k, id) in [(&theirs, "web-eda"), (&old, "web-old"), (&mine, "web-none")] {
            let r = sign(k, record(&pinned, 1, 1, ""), id);
            assert_eq!(
                code(offer(&place, &devices, &r, now)),
                ErrorCode::HubRecordUntrusted
            );
        }
        assert_eq!(read(&d), None);
        assert_eq!(epoch(&d), 0);
        // Another CA (not pinned here): another installation.
        let other = ca();
        let foreign = sign(&mine, record(&other, 1, 1, ""), "web-mine");
        assert_eq!(
            code(offer(&place, &devices, &foreign, now)),
            ErrorCode::HubRecordOtherGroup
        );
        // The owner's own device, the pinned CA: kept.
        assert_eq!(
            offer(&place, &devices, &first, now),
            Ok(Taken::New { gap: false })
        );
        assert_eq!(read(&d), Some(first.clone()));
        assert_eq!(epoch(&d), 1);
        assert_eq!(offer(&place, &devices, &first, now), Ok(Taken::Same));
        // The next one chains; the first again is stale; another record of the same pair is a conflict, and the kept one stays.
        let second = sign(
            &mine,
            record(&pinned, 1, 2, &record_hash(&first)),
            "web-mine",
        );
        assert_eq!(
            offer(&place, &devices, &second, now),
            Ok(Taken::New { gap: false })
        );
        let stale = offer(&place, &devices, &first, now).unwrap_err();
        assert_eq!(stale.code, ErrorCode::HubRecordStale);
        assert_eq!(stale.params.get("serial"), Some(&"2".into()));
        let mut twin = record(&pinned, 1, 2, &record_hash(&first));
        twin.hub_name = "other".into();
        let twin = sign(&mine, twin, "web-mine");
        assert_eq!(
            code(offer(&place, &devices, &twin, now)),
            ErrorCode::HubRecordConflict
        );
        assert_eq!(read(&d), Some(second.clone()));
        // The owner is told: the conflict is in the node's device-trust log and in what `agora status` reads.
        let (c, e, s, signer, _) = last_refused(&d).unwrap();
        assert_eq!(
            (c.as_str(), e, s, signer.as_str()),
            ("hub.record_conflict", 1, 2, "web-mine")
        );
        let log = std::fs::read_to_string(d.join(crate::device_trust::AUDIT_FILE)).unwrap();
        assert!(
            log.contains("hub_record web-mine by=hub hub.record_conflict.e1.s2"),
            "{log}"
        );
        // Another group, same CA: refused.
        let mut group = record(&pinned, 1, 3, &record_hash(&second));
        group.group_id = "fedcba9876543210fedcba9876543210".into();
        let group = sign(&mine, group, "web-mine");
        assert_eq!(
            code(offer(&place, &devices, &group, now)),
            ErrorCode::HubRecordOtherGroup
        );
        assert_eq!(last_refused(&d).unwrap().0, "hub.record_other_group");
        // A newer one that does not chain (this node missed one): taken, the gap noted.
        let fourth = sign(
            &mine,
            record(&pinned, 1, 4, &record_hash(&first)),
            "web-mine",
        );
        assert_eq!(
            offer(&place, &devices, &fourth, now),
            Ok(Taken::New { gap: true })
        );
        // Malformed: a PEM that is not its fingerprint's, a short signature, an address with a path, too many addresses.
        let mut pem = record(&pinned, 1, 5, &record_hash(&fourth));
        pem.ca_cert_pem = other.0.clone();
        assert_eq!(
            code(offer(&place, &devices, &sign(&mine, pem, "web-mine"), now)),
            ErrorCode::HubRecordInvalid
        );
        let mut short = sign(
            &mine,
            record(&pinned, 1, 5, &record_hash(&fourth)),
            "web-mine",
        );
        short.signature.truncate(10);
        assert_eq!(
            code(offer(&place, &devices, &short, now)),
            ErrorCode::HubRecordInvalid
        );
        let mut path = record(&pinned, 1, 5, &record_hash(&fourth));
        path.addresses = vec!["evil.example/x".into()];
        assert_eq!(
            code(offer(&place, &devices, &sign(&mine, path, "web-mine"), now)),
            ErrorCode::HubRecordInvalid
        );
        let mut many = record(&pinned, 1, 5, &record_hash(&fourth));
        many.addresses = (0..9).map(|i| format!("h{i}:1")).collect();
        assert_eq!(
            code(offer(&place, &devices, &sign(&mine, many, "web-mine"), now)),
            ErrorCode::HubRecordInvalid
        );
        // The owner's device revoked: nothing new from it.
        let revocation = {
            let mut r = agora_protocol::v1::DeviceRevocation {
                device_id: "web-mine".into(),
                issued_at_ms: now,
                revoker_device_id: "web-mine".into(),
                ..Default::default()
            };
            r.signature = mine
                .sign(
                    &SystemRandom::new(),
                    &crate::device_trust::revoke_message(&r),
                )
                .unwrap()
                .as_ref()
                .to_vec();
            r
        };
        devices.revoke(&revocation, now).unwrap();
        let after = sign(
            &mine,
            record(&pinned, 1, 9, &record_hash(&fourth)),
            "web-mine",
        );
        assert_eq!(
            code(offer(&place, &devices, &after, now)),
            ErrorCode::HubRecordUntrusted
        );
        assert_eq!(read(&d), Some(fourth), "the kept record stays");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The link's own address first, then the record's, each once; a plain `ws://` link (a local test hub) only itself.
    #[test]
    fn a_node_dials_its_link_then_the_records_addresses() {
        let d = dir("dial");
        assert_eq!(
            dial_urls("wss://hub.local:7443", Some(&d)),
            ["wss://hub.local:7443"]
        );
        let pinned = ca();
        let r = record(&pinned, 1, 1, "");
        agora_platform::write_private(&d.join(FILE), &r.encode_to_vec()).unwrap();
        assert_eq!(
            dial_urls("wss://hub.local:7443", Some(&d)),
            ["wss://hub.local:7443", "wss://192.168.1.20:7443"]
        );
        assert_eq!(
            dial_urls("ws://127.0.0.1:1", Some(&d)),
            ["ws://127.0.0.1:1"]
        );
        // A file that is not a record is no record.
        std::fs::write(d.join(FILE), b"not a record \xff\xff").unwrap();
        assert_eq!(dial_urls("wss://hub.local:7443", Some(&d)).len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
