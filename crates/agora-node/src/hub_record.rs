//! ADR-0086 step 2 (M3.9): the hub record at the node. The hub offers the record in force (`HubRecordOffer`); the node takes it only
//! when one of the owner's own devices it trusts now signed it ([`crate::device_trust::DeviceTrust::owner_signer`]), it names a CA this
//! node pins, it is of this node's group, and it is newer than the one kept. It is kept in the node's data folder, states its epoch in
//! the node's `Hello` (fencing), and gives the node more addresses to dial its hub at. Nothing here is on an agent's path.
//!
//! ADR-0086 step 3 (`docs/design/hub-takeover.md`): a record of a higher epoch than the kept one may name another CA (a takeover made
//! a new one). The node then pins that CA alone in its link folder (the one before is kept as `ca.pem.before-<epoch>`, which is never
//! read for trust), dials the record's addresses first, and refuses any hub whose `Welcome.hub_epoch` is below the epoch it follows.
//! The order is: verify the record, keep it (durable), pin its CA (atomic), then dial; a crash between keeping and pinning is finished
//! by [`reconcile`] before the next dial, so the link folder never pins a CA without the record that names it.

use std::path::{Path, PathBuf};

use agora_protocol::hub_record::{is_newer, signed_message, MAX_ADDRESSES};
use agora_protocol::v1::HubRecord;
use agora_protocol::{Error, ErrorCode};
use prost::Message;

/// The capability of a node that keeps a hub record.
pub const CAPABILITY: &str = "hub.record";
/// The record this node took, in its data folder (protobuf, owner-only, written whole).
pub const FILE: &str = "hub-record";
/// ADR-0086 step 3: the record this node followed before a takeover's (kept when the takeover's record moved the pin): the old hub's
/// addresses, which the proof-only notify ([`crate::hub_notify`]) dials.
pub const BEFORE_FILE: &str = "hub-record.before";

/// The record this node followed before the takeover it follows now, if it kept one.
pub fn read_before(dir: &Path) -> Option<HubRecord> {
    let bytes =
        agora_platform::read_small_regular_file_no_follow(&dir.join(BEFORE_FILE), MAX_FILE).ok()?;
    HubRecord::decode(bytes.as_slice()).ok()
}
/// Which CA this node pinned when it took [`FILE`] (`<record hash> <fingerprint>`), written before the record: whether a kept record that
/// names another CA than the pinned one is a follow that stopped halfway ([`reconcile`] finishes it) or the record of an Agora this
/// machine has left ([`leave_strange`]). Without one that names the kept record (a version before this took it), [`stands`] says how it
/// is told.
pub const FROM_FILE: &str = "hub-record.from";

/// How a kept record set aside for another Agora is named: `hub-record.left-<fingerprint>.<unix_secs>` ([`set_aside`]).
pub const LEFT: &str = "left-";

/// The last offer this node refused because another record of the same pair, or a record of another Agora, was offered
/// (`<code> <epoch> <serial> <signer> <at ms>`): what `agora status` shows the owner. Other refusals (stale, untrusted, malformed) are
/// in the node's log and its device-trust log only.
pub const REFUSED_FILE: &str = "hub-record-refused";
/// The last offer refused because its signer is not one of the owner's devices this node trusts (`hub.record_untrusted`), in the same
/// shape: kept apart from [`REFUSED_FILE`] (it comes back at every connection and must not hide a conflict) and removed when a record
/// is taken, so `agora status` and `agora doctor` can say this machine would not follow a takeover (white/agent-73, 0.3.52).
pub const UNTRUSTED_FILE: &str = "hub-record-untrusted";
/// t-2416: the record of that refusal itself (protobuf, owner-only), so the node judges it again as soon as it trusts another device
/// ([`Retake`]) instead of waiting for the hub to offer it at the next connection. Removed with [`UNTRUSTED_FILE`].
pub const OFFERED_FILE: &str = "hub-record-offered";
/// The largest record file read.
const MAX_FILE: u64 = 64 * 1024;
const MAX_NAME: usize = 64;
const MAX_ADDRESS: usize = 255;

/// Where the record is kept, the CA (or CAs) this node pins now, and (ADR-0086 step 3) the link folder that can pin another one.
#[derive(Clone)]
pub struct Place {
    pub dir: PathBuf,
    pub ca_pem: String,
    pub pin: Option<std::sync::Arc<dyn crate::uplink_client::CertSource>>,
}

impl std::fmt::Debug for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Place")
            .field("dir", &self.dir)
            .field("pin", &self.pin.is_some())
            .finish_non_exhaustive()
    }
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

/// F2415: whether `pem` is exactly one certificate, the one `fingerprint` names. The fingerprint is all the owner signs of a record's CA
/// (`signed_message`), so anything beside it (a second certificate, which the pin and the dial would trust as a root too, or any other
/// block) is refused, never pinned. The blocks are counted in the text, since the certificate reader passes over a block of a kind it
/// does not know.
pub fn sole_ca(pem: &str, fingerprint: &str) -> bool {
    pem.matches("-----BEGIN ").count() == 1 && fingerprints(pem) == [fingerprint]
}

/// The CA a pinned PEM stands for: its first certificate (F2415: a PEM pinned before records had to hold exactly one may hold more; the
/// first is the one the owner signed, as [`check`] has always required).
fn pins(pinned_ca_pem: &str, fingerprint: &str) -> bool {
    fingerprints(pinned_ca_pem).first().map(String::as_str) == Some(fingerprint)
}

/// The fingerprint [`pins`] goes by, as [`FROM_FILE`] writes it.
fn pinned_as(pinned_ca_pem: &str) -> String {
    let first = fingerprints(pinned_ca_pem).into_iter().next();
    first.unwrap_or_else(|| "none".into())
}

/// The note of the CA `r` was taken from ([`FROM_FILE`]), for the caller to write before the record.
fn from_note(r: &HubRecord, pinned_ca_pem: &str) -> String {
    format!("{} {}\n", record_hash(r), pinned_as(pinned_ca_pem))
}

/// The fingerprint of the CA pinned when `r` was taken, when the note beside it is `r`'s.
fn came_from(dir: &Path, r: &HubRecord) -> Option<String> {
    let bytes =
        agora_platform::read_small_regular_file_no_follow(&dir.join(FROM_FILE), 256).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let (hash, from) = text.trim().split_once(' ')?;
    (hash == record_hash(r)).then(|| from.to_string())
}

/// The record this node keeps, or `None` (none taken, or a file that is not one: too large, a link, not a record).
pub fn read(dir: &Path) -> Option<HubRecord> {
    let bytes =
        agora_platform::read_small_regular_file_no_follow(&dir.join(FILE), MAX_FILE).ok()?;
    HubRecord::decode(bytes.as_slice()).ok()
}

/// [`read`] for a decision about another record: an error while the kept one cannot be read (rights, too many open files), when what this
/// node follows is not known. A file that is no record is none, as in [`read`], so the owner's next record repairs it.
fn read_kept(dir: &Path) -> std::io::Result<Option<HubRecord>> {
    let bytes = crate::if_there::none_if_missing(
        agora_platform::read_small_regular_file_no_follow(&dir.join(FILE), MAX_FILE),
    )?;
    Ok(bytes.and_then(|b| HubRecord::decode(b.as_slice()).ok()))
}

/// The last record [`follows`] read from each data folder.
static FOLLOWED: std::sync::Mutex<std::collections::BTreeMap<PathBuf, HubRecord>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// The record this node follows, for its link: the kept one, or while its file cannot be read the last one this process read from it. An
/// error with neither: a hub behind the one this node follows could not be told, so no link is opened until the file can be read. A
/// missing file is no record.
pub(crate) fn follows(dir: &Path) -> std::io::Result<Option<HubRecord>> {
    let mut last = FOLLOWED.lock().unwrap_or_else(|e| e.into_inner());
    match read_kept(dir) {
        Ok(Some(r)) => {
            last.insert(dir.to_path_buf(), r.clone());
            Ok(Some(r))
        }
        Ok(None) => {
            last.remove(dir);
            Ok(None)
        }
        Err(e) => last.get(dir).cloned().map(Some).ok_or(e),
    }
}

/// ADR-0086 step 3: a record file handed to this machine (`agora node follow FILE`): `None` when it is not one (too large, a link,
/// not a record).
pub fn read_file(path: &Path) -> Option<HubRecord> {
    let bytes = agora_platform::read_small_regular_file_no_follow(path, MAX_FILE).ok()?;
    HubRecord::decode(bytes.as_slice()).ok()
}

/// ADR-0086 step 3: keeps `r` as this node's record (written whole, durable, owner-only), for `agora node follow` after its checks; a
/// record kept before it is kept as the one before when `r` moves the pin (its addresses, for the proof-only notify). First of all it notes
/// the CA pinned now ([`FROM_FILE`]), so a follow that stops anywhere after this is finished by the node itself ([`reconcile`]).
pub fn keep(dir: &Path, r: &HubRecord, pinned_ca_pem: &str) -> std::io::Result<()> {
    keep_with(
        dir,
        r,
        pinned_ca_pem,
        &agora_platform::write_private_durable,
    )
}

/// [`keep`], writing with `write`: for the tests of a stop between two writes.
pub fn keep_with(
    dir: &Path,
    r: &HubRecord,
    pinned_ca_pem: &str,
    write: &dyn Fn(&Path, &[u8]) -> std::io::Result<()>,
) -> std::io::Result<()> {
    write(&dir.join(FROM_FILE), from_note(r, pinned_ca_pem).as_bytes())?;
    if let Some(k) = read(dir).filter(|k| k.epoch < r.epoch) {
        write(&dir.join(BEFORE_FILE), &k.encode_to_vec())?;
    }
    write(&dir.join(FILE), &r.encode_to_vec())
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
    /// Newer than the one kept (or the first): keep it. `gap`: it does not chain to the one kept (this node missed one). `new_ca`: it
    /// is a takeover's (a higher epoch) and names a CA this node does not pin yet, which it pins once the record is kept.
    New { gap: bool, new_ca: bool },
    /// The one kept, offered again.
    Same,
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::HubRecordInvalid).with("field", field)
}

/// Checks an offered record as docs/specs/protocol.md "The hub record" says: its shape; its CA, which must be one this node pins,
/// except (ADR-0086 step 3) in a record of a higher epoch than the kept one, of the kept one's group; its group, which must be the kept
/// record's; its signer, one of the owner's own devices trusted here now, not limited, not revoked, with a signature over its bytes;
/// and its order after the kept one (same pair and same hash: nothing new; another hash: a conflict; lower: stale). With no record
/// kept nothing anchors a new CA to this node's group: a first record must name a pinned CA (`agora node follow` asks the person).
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
    if !sole_ca(&r.ca_cert_pem, &r.ca_fingerprint) {
        return Err(invalid("ca_cert_pem"));
    }
    if !(r.previous_record_hash.is_empty() || is_hash(&r.previous_record_hash)) {
        return Err(invalid("previous_record_hash"));
    }
    if r.signature.len() != 64 {
        return Err(invalid("signature"));
    }
    // Bound to what this node joined: a CA it pins. The first record taken fixes the group; later ones must be of it. A takeover's
    // record (a higher epoch, of the kept record's group) may name a new CA: the owner's signature moves the pin.
    if kept.is_some_and(|k| k.group_id != r.group_id) {
        return Err(Error::new(ErrorCode::HubRecordOtherGroup));
    }
    let pinned = pins(pinned_ca_pem, &r.ca_fingerprint);
    let takeover = kept.is_some_and(|k| r.epoch > k.epoch);
    if !pinned && !takeover {
        return Err(Error::new(ErrorCode::HubRecordOtherGroup));
    }
    let untrusted =
        || Error::new(ErrorCode::HubRecordUntrusted).with("device_id", r.signer_device_id.as_str());
    let key = match devices.owner_signer_checked(&r.signer_device_id, now_ms) {
        Ok(key) => key,
        // t-11955: the owner's device signed it, but whether that device was revoked here cannot be known (the revocations file
        // cannot be read whole): refused naming the file, and only for a record whose signature verifies (agent-249's M1).
        Err(crate::device_trust::OwnerSignerRefusal::TrustFileUnreadable {
            key, error, ..
        }) if crate::device_trust::verifies(&key, &signed_message(r), &r.signature) => {
            return Err(error);
        }
        Err(_) => return Err(untrusted()),
    };
    if !crate::device_trust::verifies(&key, &signed_message(r), &r.signature) {
        return Err(untrusted());
    }
    let Some(k) = kept else {
        return Ok(Taken::New {
            gap: false,
            new_ca: false,
        });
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
        new_ca: !pinned,
    })
}

/// ADR-0086 step 3, `agora node follow FILE`: checks a record handed to this machine by hand, as [`check`] does, except that with no
/// record kept a CA this machine does not pin is not refused: the person at the machine confirms its fingerprint (the caller asks)
/// where a kept record would anchor it. Its shape, its signer (one of the owner's own devices trusted here now) and its signature are
/// checked all the same.
pub fn check_follow(
    r: &HubRecord,
    kept: Option<&HubRecord>,
    pinned_ca_pem: &str,
    devices: &crate::device_trust::DeviceTrust,
    now_ms: u64,
) -> Result<Taken, Error> {
    if kept.is_none() && !pins(pinned_ca_pem, &r.ca_fingerprint) {
        check(r, None, &r.ca_cert_pem, devices, now_ms)?;
        return Ok(Taken::New {
            gap: true,
            new_ca: true,
        });
    }
    check(r, kept, pinned_ca_pem, devices, now_ms)
}

/// One record checked and taken at a time on this node.
static TAKING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// t-15663: the lock every writer of the kept record holds, from its last look at the kept one to its last write: this node's process,
/// `agora node follow` and a join. [`TAKING`] holds only one process's threads apart. One order for everybody, so nobody waits for
/// another in a circle: [`TAKING`], this lock, the link folder's guard (this node asks for that guard to pin a CA while it holds this
/// one). A lock whose process died is free at once: it is the open file's, on every system.
pub const LOCK_FILE: &str = "hub-record.lock";
/// How long this node, a follow and a takeover wait for [`LOCK_FILE`].
pub const LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// The kept record's lock, let go when dropped (or when its process ends).
#[derive(Debug)]
pub struct Held(#[allow(dead_code)] std::fs::File);

/// Holds the kept record of `dir` against every other process, waiting at most `wait`: `TimedOut` when another one held it all that
/// time, any other error at once when the lock cannot be had here at all.
pub fn hold(dir: &Path, wait: std::time::Duration) -> std::io::Result<Held> {
    use std::io::ErrorKind as K;
    let end = std::time::Instant::now() + wait;
    loop {
        let late = std::time::Instant::now() >= end;
        // On Windows another program (a virus scanner) can keep the file from being opened for a moment.
        match agora_platform::open_lock_private(&dir.join(LOCK_FILE)) {
            Ok(file) => match file.try_lock() {
                Ok(()) => return Ok(Held(file)),
                Err(std::fs::TryLockError::WouldBlock) if late => return Err(K::TimedOut.into()),
                Err(std::fs::TryLockError::WouldBlock) => {}
                Err(std::fs::TryLockError::Error(e)) => return Err(e),
            },
            Err(e)
                if matches!(
                    e.kind(),
                    K::NotFound
                        | K::PermissionDenied
                        | K::ReadOnlyFilesystem
                        | K::InvalidInput
                        | K::Unsupported
                ) =>
            {
                return Err(e)
            }
            Err(_) if late => return Err(K::TimedOut.into()),
            Err(_) => {}
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Whether an error from [`hold`] means the file system cannot hold a lock at all (so no node can hold it either).
/// Linux `flock` maps `EOPNOTSUPP` and `ENOSYS` to `ErrorKind::Unsupported`; `ENOLCK` (NFS without a lock service) has no stable
/// `ErrorKind` and therefore still stops.
fn no_lock_possible(dir: &Path, kind: std::io::ErrorKind) -> bool {
    use std::io::ErrorKind as K;
    match kind {
        K::ReadOnlyFilesystem | K::Unsupported => true,
        // Whether it is there must be known: a folder that cannot be looked into says neither.
        K::NotFound | K::PermissionDenied => {
            std::fs::symlink_metadata(dir.join(LOCK_FILE)).is_err_and(|e| e.kind() == K::NotFound)
        }
        _ => false,
    }
}

/// [`hold`] for a takeover, which only reads the kept record: `None` where no process can hold it, as the lock file is not there and
/// cannot be made (no data folder, or one that cannot be written), the disk is read-only, or the file system does not support file
/// locks (`ErrorKind::Unsupported`). The node holds the same lock to take a record (`offer`, `leave_strange`, `reconcile`),
/// so it takes none there either, and such a machine can still bring the hub back. A lock file that is there and cannot be opened is
/// an error: it may be another user's, whose node can still hold it.
pub fn hold_if_any(dir: &Path, wait: std::time::Duration) -> std::io::Result<Option<Held>> {
    let e = match hold(dir, wait) {
        Ok(held) => return Ok(Some(held)),
        Err(e) => e,
    };
    if no_lock_possible(dir, e.kind()) {
        Ok(None)
    } else {
        Err(e)
    }
}

/// t-15663: per data folder, the record offered while another process held the kept one: judged again at the link's next look
/// ([`Retake::look`]), as the hub offers a record only when it is published and at a connection.
static MISSED: std::sync::Mutex<std::collections::BTreeMap<PathBuf, HubRecord>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

fn missed() -> std::sync::MutexGuard<'static, std::collections::BTreeMap<PathBuf, HubRecord>> {
    MISSED.lock().unwrap_or_else(|e| e.into_inner())
}

/// The hub's `HubRecordOffer`: checked ([`check`]) and, when newer, kept (written whole, owner-only, before the answer). Returns what
/// was decided; the caller answers the hub with it.
pub fn offer(
    place: &Place,
    devices: &crate::device_trust::DeviceTrust,
    r: &HubRecord,
    now_ms: u64,
) -> Result<Taken, Error> {
    let _one = TAKING.lock().unwrap_or_else(|p| p.into_inner());
    let look = || {
        // An older record must not take the place of a kept one that cannot be read now: the hub offers its record again.
        let kept = read_kept(&place.dir).map_err(|e| {
            crate::log_line!("hub record: the kept one cannot be read ({e}); nothing taken");
            Error::new(ErrorCode::Internal).with("incident_id", "hub-record-read")
        })?;
        let taken = check(r, kept.as_ref(), &place.ca_pem, devices, now_ms);
        Ok::<_, Error>((kept, taken))
    };
    let (mut kept, mut taken) = look()?;
    // t-15663: one to take is judged again under the lock, on what is kept then: a person's `agora node follow` may have kept a newer
    // one since. Held until the pin below is done.
    let mut _held = None;
    if matches!(taken, Ok(Taken::New { .. })) {
        match hold(&place.dir, LOCK_WAIT) {
            Ok(h) => _held = Some(h),
            Err(e) => {
                // Said once, however often it is tried.
                if missed().insert(place.dir.clone(), r.clone()).as_ref() != Some(r) {
                    crate::log_line!(
                        "hub record: the kept one is held by another process ({e}); epoch {} serial {} is judged again soon",
                        r.epoch,
                        r.serial
                    );
                }
                return Err(Error::new(ErrorCode::Internal).with("incident_id", "hub-record-lock"));
            }
        }
        (kept, taken) = look()?;
    }
    {
        let mut missed = missed();
        if missed.get(&place.dir) == Some(r) {
            missed.remove(&place.dir);
        }
    }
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
        let note_file = match e.code {
            ErrorCode::HubRecordConflict | ErrorCode::HubRecordOtherGroup => Some(REFUSED_FILE),
            // t-11955: a record refused because this machine cannot read its revocations file is noted as one refused for its signer
            // (with its own code, which `agora status` and `agora doctor` say apart), and its offer kept to be judged again.
            ErrorCode::HubRecordUntrusted | ErrorCode::DeviceTrustFileUnreadable => {
                Some(UNTRUSTED_FILE)
            }
            _ => None,
        };
        if let Some(note_file) = note_file {
            let note = format!(
                "{code} {} {} {} {now_ms}\n",
                r.epoch,
                r.serial,
                crate::device_trust::shown(&r.signer_device_id, 64)
                    .replace(char::is_whitespace, "?")
            );
            // The same refusal again (a hub offers its record at every connection): kept as it is, with when it was first seen,
            // and no durable write per connection (agent-86's review).
            let same = refusal_note(&place.dir.join(note_file)).is_some_and(|(c, e, n, d, _)| {
                (c.as_str(), e, n, d.as_str())
                    == (
                        code,
                        r.epoch,
                        r.serial,
                        crate::device_trust::shown(&r.signer_device_id, 64)
                            .replace(char::is_whitespace, "?")
                            .as_str(),
                    )
            });
            if !same {
                let _ = agora_platform::write_private_durable(
                    &place.dir.join(note_file),
                    note.as_bytes(),
                );
            }
        }
        // t-2416: the record refused for its signer, kept to be judged again when this node trusts another device (written only when it
        // changed: the hub offers its record at every connection).
        if matches!(
            e.code,
            ErrorCode::HubRecordUntrusted | ErrorCode::DeviceTrustFileUnreadable
        ) {
            let bytes = r.encode_to_vec();
            let path = place.dir.join(OFFERED_FILE);
            if agora_platform::read_small_regular_file_no_follow(&path, MAX_FILE).ok()
                != Some(bytes.clone())
            {
                let _ = agora_platform::write_private(&path, &bytes);
            }
        }
    }
    let taken = taken?;
    // A record taken (or the kept one confirmed): this node trusts its signer now, so an older untrusted refusal no longer stands.
    let _ = std::fs::remove_file(place.dir.join(UNTRUSTED_FILE));
    let _ = std::fs::remove_file(place.dir.join(OFFERED_FILE));
    if let Taken::New { gap, new_ca } = taken {
        // A new CA can only be followed where the link folder can pin it; refused before anything is kept.
        let pin = match (new_ca, &place.pin) {
            (true, None) => {
                return Err(Error::new(ErrorCode::Internal).with("incident_id", "hub-record-pin"))
            }
            (true, Some(pin)) => Some(pin),
            (false, _) => None,
        };
        agora_platform::write_private_durable(
            &place.dir.join(FROM_FILE),
            from_note(r, &place.ca_pem).as_bytes(),
        )
        .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "hub-record"))?;
        // A takeover's record: the one before is kept for its addresses (the proof-only notify dials them).
        if let (true, Some(k)) = (new_ca, &kept) {
            let _ = agora_platform::write_private_durable(
                &place.dir.join(BEFORE_FILE),
                &k.encode_to_vec(),
            );
        }
        // Durable: a torn file would read as no record and drop the epoch this node states (the fencing) to 0.
        agora_platform::write_private_durable(&place.dir.join(FILE), &r.encode_to_vec())
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "hub-record"))?;
        crate::log_line!(
            "hub record taken: epoch {} serial {}{}",
            r.epoch,
            r.serial,
            if gap { " (after a gap)" } else { "" }
        );
        // Then the pin: a crash between the two is finished by `reconcile` before the next dial.
        if let Some(pin) = pin {
            pin.pin_ca(&r.ca_cert_pem, r.epoch, first_url(r).as_deref())
                .map_err(|_| {
                    Error::new(ErrorCode::Internal).with("incident_id", "hub-record-pin")
                })?;
            crate::log_line!(
                "hub record: following epoch {} at a new certificate authority",
                r.epoch
            );
        }
    }
    Ok(taken)
}

/// t-2416: judges again the record this node last refused for its signer, once the devices it trusts change. The hub offers its record
/// at every connection, so before this a device trusted afterwards (`agora node trust --from-hub`, the usual order of the guides) left
/// the record refused, and `agora status` and `agora doctor` advising that same trust, until the node was restarted.
///
/// The kept offer is checked exactly as an offer from the hub is ([`offer`]): nothing about it is believed for having been kept. It is
/// judged again only when the trust files changed since the last look while a refusal for an untrusted signer stands, so a refusal that
/// stands writes and logs nothing more. The link looks every few seconds, starting before the hub's first offer.
#[derive(Default)]
pub struct Retake {
    /// The trust files as they were at the last look.
    seen: Option<Vec<Option<(u64, std::time::SystemTime)>>>,
}

impl Retake {
    /// Judges the kept offer again if trust changed since the last look, and one that came while another process held the kept record
    /// (t-15663) at every look but the first; `None` when nothing was judged.
    pub fn look(
        &mut self,
        place: &Place,
        devices: &crate::device_trust::DeviceTrust,
        now_ms: u64,
    ) -> Option<Result<Taken, Error>> {
        let stamp = trust_stamp(devices);
        let changed = self.seen.as_ref().is_some_and(|seen| *seen != stamp);
        let again = missed().get(&place.dir).cloned();
        if let Some(r) = again.filter(|_| self.seen.is_some()) {
            // A change of trust since the last look stays for the next one.
            return Some(offer(place, devices, &r, now_ms));
        }
        self.seen = Some(stamp);
        if !changed || !place.dir.join(UNTRUSTED_FILE).exists() {
            return None;
        }
        let r = read_offered(&place.dir)?;
        Some(offer(place, devices, &r, now_ms))
    }
}

/// The record last refused for its signer, if one is kept.
fn read_offered(dir: &Path) -> Option<HubRecord> {
    let bytes =
        agora_platform::read_small_regular_file_no_follow(&dir.join(OFFERED_FILE), MAX_FILE)
            .ok()?;
    HubRecord::decode(bytes.as_slice()).ok()
}

/// The length and modification time of each file that decides whether a device may sign a hub record here (the trusted-devices file,
/// its owners file, the revocations): every change writes one of them whole. It is not exact: a rewrite of the same length within one
/// tick of a coarse file clock goes unseen, and then the hub's next offer (at the next connection) is judged as usual.
fn trust_stamp(
    devices: &crate::device_trust::DeviceTrust,
) -> Vec<Option<(u64, std::time::SystemTime)>> {
    crate::device_trust::trust_files(devices.file())
        .iter()
        .map(|path| {
            let m = std::fs::symlink_metadata(path).ok()?;
            Some((m.len(), m.modified().ok()?))
        })
        .collect()
}

/// What a kept record is to the CA this machine pins now ([`stands`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stands {
    /// It names that CA.
    Here,
    /// A takeover of the hub with that CA, whose own CA is not pinned yet: the follow stopped halfway.
    Unfinished,
    /// Neither: this machine has since been joined to another Agora.
    Left,
}

/// What the kept record `r` is to the CA pinned now. [`FROM_FILE`] says it for certain. A record a version before this took has no such
/// note; then the record kept before it says it, and where that says nothing, whether this node ever reached a hub at `r`'s epoch
/// ([`connected`]): once it did, the follow was finished, and another CA pinned now is a join's. Only a node that never reached one is
/// taken as unfinished, as it always was.
fn stands(dir: &Path, r: &HubRecord, pinned_ca_pem: &str) -> Stands {
    if pins(pinned_ca_pem, &r.ca_fingerprint) {
        return Stands::Here;
    }
    let pinned = pinned_as(pinned_ca_pem);
    let unfinished = r.epoch >= 2
        && match came_from(dir, r) {
            Some(from) => from == pinned,
            None => {
                read_before(dir).is_some_and(|b| {
                    b.group_id == r.group_id && b.epoch < r.epoch && b.ca_fingerprint == pinned
                }) || connected(dir).is_none_or(|e| e < r.epoch)
            }
        };
    if unfinished {
        Stands::Unfinished
    } else {
        Stands::Left
    }
}

/// A join to another Agora: the kept record, when it does not name the CA `ca_pem` of the hub joined now, is set aside
/// ([`set_aside`]) before the new link is saved, so that Agora's CA is never pinned again by it and its epoch never told to the new hub.
/// Joining the same hub again keeps it. A file that is no record goes too: it says nothing of this hub. One that cannot be read just now
/// (its rights, the disk) is an error and nothing moves: it may be this hub's, with the epoch this node must not forget. Returns where
/// the record is now. `held` is the caller's hold on the kept record since before it took the link folder's guard (t-15663); without one,
/// as before there is a data folder, a record found here all the same is not touched.
pub fn leave_for(
    dir: &Path,
    ca_pem: &str,
    unix_secs: u64,
    held: Option<&Held>,
) -> std::io::Result<Option<PathBuf>> {
    let kept_here = BESIDE.iter().any(|n| {
        !std::fs::symlink_metadata(dir.join(n))
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    });
    match held {
        _ if !kept_here => return Ok(None),
        None => return Err(std::io::ErrorKind::WouldBlock.into()),
        Some(_) => {}
    }
    let kept = match read_kept(dir) {
        Ok(kept) => kept,
        // A folder, a link, far too long: no record, whatever its rights.
        Err(_)
            if std::fs::symlink_metadata(dir.join(FILE))
                .is_ok_and(|m| !m.is_file() || m.len() > MAX_FILE) =>
        {
            None
        }
        Err(e) => return Err(e),
    };
    if kept.is_some_and(|r| pins(ca_pem, &r.ca_fingerprint)) {
        return Ok(None);
    }
    set_aside(dir, unix_secs)
}

/// Before a dial: a kept record that names neither the CA `pinned_ca_pem` the link folder holds now nor a takeover of its hub is the
/// record of an Agora this machine has left (joined to another one by a version before [`leave_for`], or offered once more by the old hub
/// during the join). It is set aside, never deleted, and said in the log and by `agora doctor`. Never on a hub's word.
pub fn leave_strange(dir: &Path, pinned_ca_pem: &str, unix_secs: u64) {
    let _one = TAKING.lock().unwrap_or_else(|p| p.into_inner());
    let strange = || read(dir).filter(|r| stands(dir, r, pinned_ca_pem) == Stands::Left);
    if strange().is_none() {
        return;
    }
    // t-15663: looked at again under the lock; not to be had, the next dial looks again.
    let Ok(_held) = hold(dir, LOCK_WAIT) else {
        return;
    };
    let Some(r) = strange() else {
        return;
    };
    match set_aside(dir, unix_secs) {
        Ok(to) => crate::log_line!(
            "hub record: the one kept (epoch {}) is of another Agora than the one this machine is joined to; kept as {}",
            r.epoch,
            to.unwrap_or_default().display()
        ),
        Err(e) => crate::log_line!(
            "hub record: the one kept (epoch {}) is of another Agora and cannot be set aside: {e}",
            r.epoch
        ),
    }
}

/// Renames the kept record and what is noted beside it to free names; the record first, since without its notes it could be read as a
/// follow that stopped halfway. A stop before the rest leaves notes that name no kept record. Returns where the record went.
fn set_aside(dir: &Path, unix_secs: u64) -> std::io::Result<Option<PathBuf>> {
    let label = read(dir)
        .map(|r| r.ca_fingerprint)
        .filter(|f| is_hash(f))
        .unwrap_or_else(|| "unknown".into());
    let mut end = format!("{LEFT}{label}.{unix_secs}");
    let taken = |end: &str| {
        BESIDE
            .iter()
            .any(|n| std::fs::symlink_metadata(dir.join(format!("{n}.{end}"))).is_ok())
    };
    let mut n = 1;
    while taken(&end) {
        n += 1;
        end = format!("{LEFT}{label}.{unix_secs}-{n}");
    }
    let mut went = None;
    for name in BESIDE {
        let to = dir.join(format!("{name}.{end}"));
        let moved = std::fs::rename(dir.join(name), &to);
        if crate::if_there::none_if_missing(moved)?.is_some() && name == FILE {
            went = Some(to);
        }
    }
    // This is only an address-order hint. A stale copy would fail its record-hash
    // check anyway; failing to remove it must not block joining another hub.
    let _ = std::fs::remove_file(dir.join(crate::uplink_client::LAST_DIAL_FILE));
    Ok(went)
}

/// The kept record and every file about it, in the order [`set_aside`] renames them.
const BESIDE: [&str; 7] = [
    FILE,
    FROM_FILE,
    BEFORE_FILE,
    CONNECTED_FILE,
    REFUSED_FILE,
    UNTRUSTED_FILE,
    OFFERED_FILE,
];

/// The records [`set_aside`] kept in `dir`, by name, for `agora doctor`.
pub fn left(dir: &Path) -> Vec<PathBuf> {
    let prefix = format!("{FILE}.{LEFT}");
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
        .map(|e| e.path())
        .collect();
    found.sort();
    found
}

/// ADR-0086 step 3: before a dial, finishes a follow that stopped between keeping a takeover's record and pinning its CA (a crash, a
/// full disk). The kept record is checked again (its signer one of the owner's own devices trusted here now, the signature over its
/// bytes, its CA certificate hashing to its fingerprint) before its CA is pinned; a record that no longer passes pins nothing.
/// Only the hub whose takeover it is ([`stands`]) is left for it: a machine since joined to another Agora stays there.
/// Returns the CA pinned, when it pinned one.
pub fn reconcile(
    dir: &Path,
    pinned_ca_pem: &str,
    devices: &crate::device_trust::DeviceTrust,
    pin: &dyn crate::uplink_client::CertSource,
    now_ms: u64,
) -> Option<String> {
    let _one = TAKING.lock().unwrap_or_else(|p| p.into_inner());
    let unfinished = || read(dir).filter(|r| stands(dir, r, pinned_ca_pem) == Stands::Unfinished);
    unfinished()?;
    // t-15663: looked at again under the lock; not to be had, the next dial finishes it.
    let _held = hold(dir, LOCK_WAIT).ok()?;
    let r = unfinished()?;
    if !takeover_passes(&r, devices, now_ms) {
        return None;
    }
    pin.pin_ca(&r.ca_cert_pem, r.epoch, first_url(&r).as_deref())
        .ok()?;
    crate::log_line!(
        "hub record: finished following epoch {} (its certificate authority pinned)",
        r.epoch
    );
    Some(r.ca_cert_pem)
}

/// The checks a kept takeover record passes before this node trusts its CA, the same for [`reconcile`] (which pins it) and
/// [`followed_ca`] (which reads the address beside it): a record of epoch 2 or more, its CA exactly the one certificate its fingerprint
/// names ([`sole_ca`], F2415: a kept record with a certificate appended pins and serves nothing), signed by one of the owner's own devices
/// trusted here now.
fn takeover_passes(r: &HubRecord, devices: &crate::device_trust::DeviceTrust, now_ms: u64) -> bool {
    r.epoch >= 2
        && sole_ca(&r.ca_cert_pem, &r.ca_fingerprint)
        && devices
            .owner_signer(&r.signer_device_id, now_ms)
            .is_ok_and(|key| crate::device_trust::verifies(&key, &signed_message(r), &r.signature))
}

/// t-966: the CA of the takeover record this node keeps, when it still passes [`reconcile`]'s checks here: besides the CA a process
/// started with, the only CA a running node pins in its link folder.
pub fn followed_ca(
    dir: &Path,
    devices: &crate::device_trust::DeviceTrust,
    now_ms: u64,
) -> Option<String> {
    let _one = TAKING.lock().unwrap_or_else(|p| p.into_inner());
    let r = read(dir)?;
    takeover_passes(&r, devices, now_ms).then_some(r.ca_cert_pem)
}

/// ADR-0212: whether the owner signed that the hub whose CA's fingerprint is `from` went on as the hub whose CA is `to_pem`: the kept
/// record passes [`reconcile`]'s checks here, names `to_pem`, and is the takeover of `from`. That last is said by the note of the CA it was
/// taken from ([`FROM_FILE`]), by the record this node followed before it or, when it followed none (`agora node follow`, where the
/// person confirmed the CA), by the CA the link folder pinned before that epoch. A kept record that only names `to_pem` is not enough: a
/// machine that followed a takeover, joined another Agora and came back may still keep it.
pub fn followed_from(
    dir: &Path,
    from: &str,
    to_pem: &str,
    devices: &crate::device_trust::DeviceTrust,
    pin: Option<&dyn crate::uplink_client::CertSource>,
    now_ms: u64,
) -> bool {
    let _one = TAKING.lock().unwrap_or_else(|p| p.into_inner());
    let Some(r) = read(dir) else {
        return false;
    };
    if !pins(to_pem, &r.ca_fingerprint) || !takeover_passes(&r, devices, now_ms) {
        return false;
    }
    if came_from(dir, &r).is_some_and(|f| f == from && !pins(to_pem, &f)) {
        return true;
    }
    match read_before(dir) {
        Some(b) => b.group_id == r.group_id && b.epoch < r.epoch && b.ca_fingerprint == from,
        None => pin
            .and_then(|p| p.previous_ca(r.epoch))
            .is_some_and(|(pem, _)| pins(&pem, from)),
    }
}

/// t-966: the link folder's address for the next dial (whoever wrote it: the folder is this node's own), when the folder still holds
/// this node's enrollment and a CA it trusts: the one the process started with or, after a takeover it followed, the kept record's
/// ([`followed_ca`]). A new hub that moved its listener is then followed without a restart. Read off the runtime, once per dial.
pub fn link_url(
    source: &dyn crate::uplink_client::CertSource,
    started_ca_pem: &str,
    dir: Option<&Path>,
    devices: Option<&crate::device_trust::DeviceTrust>,
    now_ms: u64,
) -> Option<String> {
    source.current_url(started_ca_pem).or_else(|| {
        let ca = followed_ca(dir?, devices?, now_ms)?;
        source.current_url(&ca)
    })
}

/// ADR-0086 step 3: the `wss://` URL of a record's first address: what the link folder's own address becomes when a takeover's
/// record moves the pin.
pub fn first_url(r: &HubRecord) -> Option<String> {
    r.addresses
        .first()
        .map(|a| format!("wss://{}", agora_protocol::dial::url_authority(a)))
}

/// ADR-0086 step 3: the epoch of the hub this node last completed a handshake with (`Welcome.hub_epoch`), in its data folder, so
/// `agora status` can say a node follows an epoch it has not reached yet.
pub const CONNECTED_FILE: &str = "hub-record-connected";

/// Notes the epoch of the hub this node just reached (written only when it changed).
pub fn note_connected(dir: &Path, epoch: u64) {
    if connected(dir) != Some(epoch) {
        let _ =
            agora_platform::write_private(&dir.join(CONNECTED_FILE), epoch.to_string().as_bytes());
    }
}

/// The epoch of the hub this node last reached, when known.
pub fn connected(dir: &Path) -> Option<u64> {
    let bytes =
        agora_platform::read_small_regular_file_no_follow(&dir.join(CONNECTED_FILE), 32).ok()?;
    String::from_utf8(bytes).ok()?.trim().parse().ok()
}

/// The last conflicting or other-Agora offer this node refused: `(code, epoch, serial, signer, at ms)`.
pub fn last_refused(dir: &Path) -> Option<(String, u64, u64, String, u64)> {
    refusal_note(&dir.join(REFUSED_FILE))
}

/// The last offer refused for an untrusted signer ([`UNTRUSTED_FILE`]) since a record was last taken: `(code, epoch, serial, signer,
/// at ms)`.
pub fn last_untrusted(dir: &Path) -> Option<(String, u64, u64, String, u64)> {
    refusal_note(&dir.join(UNTRUSTED_FILE))
}

fn refusal_note(path: &Path) -> Option<(String, u64, u64, String, u64)> {
    let bytes = agora_platform::read_small_regular_file_no_follow(path, 1024).ok()?;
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
/// once; after a takeover (a record of epoch 2 or more) the record's addresses first, since the link's own is the old hub's. Every one
/// is still checked against the pinned CA and the certificate's names, as the link's own is.
pub fn dial_urls(link_url: &str, dir: Option<&Path>) -> Vec<String> {
    dial_urls_with_record(link_url, dir).0
}

/// [`dial_urls`], together with the hash of the hub record read for it (t-18252), from the same read so the list and the hash match.
pub(crate) fn dial_urls_with_record(
    link_url: &str,
    dir: Option<&Path>,
) -> (Vec<String>, Option<String>) {
    if !link_url.starts_with("wss://") {
        return (vec![link_url.to_string()], None);
    }
    let record = dir.and_then(|d| follows(d).ok().flatten());
    let hash = record.as_ref().map(record_hash);
    let mut out = Vec::new();
    let takeover = record.as_ref().is_some_and(|r| r.epoch >= 2);
    if !takeover {
        out.push(link_url.to_string());
    }
    if let Some(r) = &record {
        for a in r.addresses.iter().take(MAX_ADDRESSES) {
            let url = format!("wss://{}", agora_protocol::dial::url_authority(a));
            if !out.contains(&url) {
                out.push(url);
            }
        }
    }
    if takeover && !out.iter().any(|u| u == link_url) {
        out.push(link_url.to_string());
    }
    (out, hash)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

    pub(crate) fn key() -> EcdsaKeyPair {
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
    pub(crate) fn ca() -> (String, String) {
        let key = rcgen::KeyPair::generate().unwrap();
        let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        let pem = params.self_signed(&key).unwrap().pem();
        let fp = fingerprints(&pem)[0].clone();
        (pem, fp)
    }

    pub(crate) fn record(ca: &(String, String), epoch: u64, serial: u64, prev: &str) -> HubRecord {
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

    pub(crate) fn sign(k: &EcdsaKeyPair, mut r: HubRecord, device: &str) -> HubRecord {
        r.signer_device_id = device.into();
        r.signature = k
            .sign(&SystemRandom::new(), &signed_message(&r))
            .unwrap()
            .as_ref()
            .to_vec();
        r
    }

    /// F2415: a record's CA PEM is exactly the one certificate its fingerprint names. A second certificate (which the pin and the dial
    /// would trust as a root too) or any other block beside it, of a kind the certificate reader knows or not, is refused on every path:
    /// an offer and `agora node follow` ([`check`], [`check_follow`]), and a kept record that [`reconcile`] would pin or [`followed_ca`]
    /// would serve ([`takeover_passes`]).
    #[test]
    fn a_record_whose_ca_pem_holds_anything_beside_its_certificate_is_refused_everywhere() {
        let d = dir("sole-ca");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let mine = key();
        crate::device_trust::confirm(&file, "web-mine", mine.public_key().as_ref(), true).unwrap();
        let devices = crate::device_trust::DeviceTrust::new("laptop", &file);
        let (old, new, rogue) = (ca(), ca(), ca());
        let now = crate::grants::now_ms();
        let kept = sign(&mine, record(&old, 1, 1, ""), "web-mine");
        let signed = sign(&mine, record(&new, 2, 1, ""), "web-mine");
        // Controls: the record as signed passes each path.
        assert!(sole_ca(&signed.ca_cert_pem, &signed.ca_fingerprint));
        assert!(check(&signed, Some(&kept), &old.0, &devices, now).is_ok());
        assert!(check_follow(&signed, None, &old.0, &devices, now).is_ok());
        assert!(takeover_passes(&signed, &devices, now));
        let key_block = "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n";
        let unknown = "-----BEGIN FOO-----\nAAAA\n-----END FOO-----\n";
        for (case, pem) in [
            ("a second certificate", format!("{}{}", new.0, rogue.0)),
            ("a certificate before it", format!("{}{}", rogue.0, new.0)),
            ("a key block", format!("{}{key_block}", new.0)),
            ("a block of an unknown kind", format!("{}{unknown}", new.0)),
            ("the certificate twice", format!("{}{}", new.0, new.0)),
        ] {
            let mut r = signed.clone();
            r.ca_cert_pem = pem;
            assert!(!sole_ca(&r.ca_cert_pem, &r.ca_fingerprint), "{case}");
            let refused = |got: Result<Taken, Error>| {
                got.is_err_and(|e| {
                    e.code == ErrorCode::HubRecordInvalid
                        && e.params.get("field")
                            == Some(&agora_protocol::ParamValue::Str("ca_cert_pem".into()))
                })
            };
            assert!(
                refused(check(&r, Some(&kept), &old.0, &devices, now)),
                "{case}: offer"
            );
            assert!(
                refused(check_follow(&r, None, &old.0, &devices, now)),
                "{case}: follow"
            );
            assert!(!takeover_passes(&r, &devices, now), "{case}: kept record");
            // Kept before the fix: neither pinned by reconcile nor served as the followed CA.
            keep(&d, &r, "").unwrap();
            assert_eq!(followed_ca(&d, &devices, now), None, "{case}");
        }
        // A pinned PEM stands for its first certificate only: a bundle pinned before the fix does not make its second one "pinned".
        let bundle = format!("{}{}", new.0, rogue.0);
        assert!(pins(&bundle, &new.1));
        assert!(!pins(&bundle, &rogue.1));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-11955: a record the owner's device signed, offered to a machine that cannot read its revocations file whole, is refused
    /// naming the file (not as an untrusted signer, and nothing is kept); one whose signature does not verify is untrusted as before
    /// and says nothing of the file (agent-249's M1).
    #[test]
    fn a_record_on_a_machine_that_cannot_read_its_revocations_names_the_file_only_when_it_verifies()
    {
        let d = dir("offer-unreadable-revocations");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let mine = key();
        crate::device_trust::confirm(&file, "web-mine", mine.public_key().as_ref(), true).unwrap();
        std::fs::write(
            d.join(crate::device_trust::REVOCATIONS_FILE),
            b"dev-gone 1\n\xff\xfe\n",
        )
        .unwrap();
        let devices = crate::device_trust::DeviceTrust::new("laptop", &file);
        let pinned = ca();
        let place = Place {
            dir: d.clone(),
            ca_pem: pinned.0.clone(),
            pin: None,
        };
        let now = crate::grants::now_ms();
        let good = sign(&mine, record(&pinned, 1, 1, ""), "web-mine");
        let mut bad = good.clone();
        bad.signature[5] ^= 1;
        assert_eq!(
            offer(&place, &devices, &bad, now).map_err(|e| e.code),
            Err(ErrorCode::HubRecordUntrusted)
        );
        assert_eq!(
            offer(&place, &devices, &good, now),
            Err(Error::new(ErrorCode::DeviceTrustFileUnreadable)
                .with("node_id", "laptop")
                .with("file", crate::device_trust::REVOCATIONS_FILE))
        );
        assert_eq!(read(&d), None, "nothing was kept");
        // Noted with its own code, so `agora status` and `agora doctor` say what to fix (the file, not the signer).
        assert_eq!(
            last_untrusted(&d).map(|n| n.0),
            Some("device.trust_file_unreadable".to_string())
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Takes every right off `path`, or gives the owner's back.
    #[cfg(unix)]
    fn seal(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// F517906 (the link's side of F517890): the record last read stands while its file cannot be read; with none read before it is an
    /// error, never "no record"; a missing file is none.
    #[cfg(unix)]
    #[test]
    fn the_record_followed_stands_while_its_file_cannot_be_read() {
        let base = std::env::temp_dir().join(format!("agora-follows-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let r = HubRecord {
            epoch: 2,
            serial: 1,
            ..Default::default()
        };
        let kept = |name: &str| {
            let d = base.join(name);
            std::fs::create_dir_all(&d).unwrap();
            keep(&d, &r, "").unwrap();
            d
        };
        let d = kept("seen");
        assert_eq!(follows(&d).unwrap(), Some(r.clone()));
        seal(&d.join(FILE), 0o000);
        assert_eq!(follows(&d).unwrap(), Some(r.clone()), "the last one read");
        std::fs::remove_file(d.join(FILE)).unwrap();
        assert_eq!(follows(&d).unwrap(), None, "gone is none");
        let d = kept("never-seen");
        seal(&d.join(FILE), 0o000);
        assert!(follows(&d).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// F517890: while the kept record cannot be read, an older one the owner signed is not taken in its place.
    #[cfg(unix)]
    #[test]
    fn an_older_record_is_not_taken_while_the_kept_one_cannot_be_read() {
        let d = dir("kept-unreadable");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let mine = key();
        crate::device_trust::confirm(&file, "web-mine", mine.public_key().as_ref(), true).unwrap();
        let devices = crate::device_trust::DeviceTrust::new("laptop", &file);
        let pinned = ca();
        let place = Place {
            dir: d.clone(),
            ca_pem: pinned.0.clone(),
            pin: None,
        };
        let now = crate::grants::now_ms();
        let first = sign(&mine, record(&pinned, 1, 1, ""), "web-mine");
        let next = record(&pinned, 2, 1, &record_hash(&first));
        let next = sign(&mine, next, "web-mine");
        offer(&place, &devices, &first, now).unwrap();
        offer(&place, &devices, &next, now).unwrap();
        assert_eq!(epoch(&d), 2);
        seal(&d.join(FILE), 0o000);
        let got = offer(&place, &devices, &first, now);
        seal(&d.join(FILE), 0o600);
        assert_eq!(epoch(&d), 2, "{got:?}");
        assert!(got.is_err(), "{got:?}");
        let _ = std::fs::remove_dir_all(&d);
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
            pin: None,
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
        // The untrusted refusal is noted apart for `agora status` and `agora doctor` (the last one), never as a conflict.
        let untrusted = last_untrusted(&d).expect("an untrusted refusal is noted");
        assert_eq!(
            (untrusted.0.as_str(), untrusted.3.as_str()),
            ("hub.record_untrusted", "web-none")
        );
        // The same refusal again keeps the note as it was, with when it was first seen.
        let again = sign(&mine, record(&pinned, 1, 1, ""), "web-none");
        assert_eq!(
            code(offer(&place, &devices, &again, now + 60_000)),
            ErrorCode::HubRecordUntrusted
        );
        assert_eq!(last_untrusted(&d), Some(untrusted));
        assert_eq!(last_refused(&d), None);
        let other = ca();
        let foreign = sign(&mine, record(&other, 1, 1, ""), "web-mine");
        assert_eq!(
            code(offer(&place, &devices, &foreign, now)),
            ErrorCode::HubRecordOtherGroup
        );
        // The owner's own device, the pinned CA: kept.
        assert_eq!(
            offer(&place, &devices, &first, now),
            Ok(Taken::New {
                gap: false,
                new_ca: false
            })
        );
        assert_eq!(read(&d), Some(first.clone()));
        assert_eq!(epoch(&d), 1);
        // A record taken: its signer is trusted, so the untrusted note no longer stands.
        assert_eq!(last_untrusted(&d), None);
        assert_eq!(offer(&place, &devices, &first, now), Ok(Taken::Same));
        // The next one chains; the first again is stale; another record of the same pair is a conflict, and the kept one stays.
        let second = sign(
            &mine,
            record(&pinned, 1, 2, &record_hash(&first)),
            "web-mine",
        );
        assert_eq!(
            offer(&place, &devices, &second, now),
            Ok(Taken::New {
                gap: false,
                new_ca: false
            })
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
            Ok(Taken::New {
                gap: true,
                new_ca: false
            })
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

    /// t-966, RFC 6874: a record's scoped address (kept, and signed, as the system writes it: `[v6%zone]:port`) becomes a URL with
    /// the delimiter written `%25`; every other address is the URL it always was.
    #[test]
    fn a_records_scoped_address_becomes_a_url_with_an_encoded_zone() {
        let mut r = HubRecord {
            addresses: vec!["[fe80::1%2]:7443".into()],
            ..Default::default()
        };
        assert_eq!(first_url(&r).as_deref(), Some("wss://[fe80::1%252]:7443"));
        assert_eq!(
            r.addresses,
            ["[fe80::1%2]:7443"],
            "the signed record is not touched"
        );
        for plain in [
            "hub.local:7443",
            "192.168.1.20:7443",
            "[fd00::5]:7443",
            "[::1]:7443",
        ] {
            r.addresses = vec![plain.into()];
            assert_eq!(first_url(&r), Some(format!("wss://{plain}")));
        }
    }

    /// t-966: a node that followed a takeover reads the link folder's address before each dial, now that the folder's CA is the
    /// record's (a new hub that moved its listener is followed without a restart). It is the CA the started process had, or the CA of
    /// the kept takeover record that still passes reconcile's checks here; never a third CA, and never another machine's enrollment.
    /// The address is read whoever wrote it: the folder is this node's own and trusted.
    #[test]
    fn a_node_that_followed_a_takeover_reads_its_folders_new_address() {
        let d = dir("followed-url");
        let state = d.join("state");
        let link = d.join("link");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&link).unwrap();
        let file = state.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let (mine, theirs) = (key(), key());
        crate::device_trust::confirm(&file, "web-mine", mine.public_key().as_ref(), true).unwrap();
        crate::device_trust::confirm(&file, "web-eda", theirs.public_key().as_ref(), false)
            .unwrap();
        let devices = crate::device_trust::DeviceTrust::new("m", &file);
        let (started, followed, third) = (ca(), ca(), ca());
        let renewer = crate::link_renewal::Renewer::new(
            link.clone(),
            || None,
            || Ok(Box::new(()) as Box<dyn std::any::Any + Send>),
        );
        renewer.set_running_id("m");
        let put = |name: &str, text: &str| std::fs::write(link.join(name), text).unwrap();
        put("node-id", "m");
        put("ca.pem", &started.0);
        put("url", "wss://localhost:7443");
        let now = crate::grants::now_ms();
        let url = || {
            link_url(
                renewer.as_ref(),
                &started.0,
                Some(&state),
                Some(&devices),
                now,
            )
        };
        // Before any takeover: the started CA's folder.
        assert_eq!(url().as_deref(), Some("wss://localhost:7443"));
        // A takeover pinned the record's CA; the new hub then moved its listener.
        keep(
            &state,
            &sign(&mine, record(&followed, 2, 1, ""), "web-mine"),
            &started.0,
        )
        .unwrap();
        put("ca.pem", &followed.0);
        put("url", "wss://localhost:7445");
        assert_eq!(url().as_deref(), Some("wss://localhost:7445"));
        // An address the frontdoor never wrote is read too: the folder is this node's own.
        put("url", "wss://hand-written.local:7446");
        assert_eq!(url().as_deref(), Some("wss://hand-written.local:7446"));
        // Not another machine's enrollment.
        put("node-id", "other");
        assert_eq!(url(), None);
        put("node-id", "m");
        // Not a third CA (a re-enrollment to some other hub).
        put("ca.pem", &third.0);
        assert_eq!(url(), None);
        put("ca.pem", &followed.0);
        // Not a record reconcile would refuse: epoch 1, a CA that is not its fingerprint's, another person's device, a bad signature.
        for bad in [
            sign(&mine, record(&followed, 1, 1, ""), "web-mine"),
            sign(
                &mine,
                HubRecord {
                    ca_fingerprint: third.1.clone(),
                    ..record(&followed, 2, 1, "")
                },
                "web-mine",
            ),
            sign(&theirs, record(&followed, 2, 1, ""), "web-eda"),
            HubRecord {
                signature: vec![0; 64],
                ..sign(&mine, record(&followed, 2, 1, ""), "web-mine")
            },
        ] {
            agora_platform::write_private(&state.join(FILE), &bad.encode_to_vec()).unwrap();
            assert_eq!(url(), None, "{}/{}", bad.epoch, bad.signer_device_id);
        }
        // Without a state folder or devices there is no followed CA: only the started one counts.
        assert_eq!(
            link_url(renewer.as_ref(), &started.0, None, None, now),
            None
        );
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

    /// A link folder that keeps what was pinned, for the tests of a takeover.
    #[derive(Default)]
    struct Pins(std::sync::Mutex<Vec<(String, u64)>>);

    impl crate::uplink_client::CertSource for Pins {
        fn current(&self) -> Option<(String, String)> {
            None
        }
        fn welcomed(&self, _capabilities: &[String]) {}
        fn accepted(&self, _cert_pem: &str) {}
        fn current_ca(&self) -> Option<String> {
            self.0.lock().unwrap().last().map(|(pem, _)| pem.clone())
        }
        fn pin_ca(&self, ca_pem: &str, epoch: u64, _url: Option<&str>) -> std::io::Result<()> {
            self.0.lock().unwrap().push((ca_pem.to_string(), epoch));
            Ok(())
        }
    }

    /// ADR-0086 step 3: a record of a higher epoch, of the kept one's group, signed by the owner's own device, may name a new CA: the
    /// node keeps it, then pins that CA (only where the link folder can, else nothing is kept). A new CA is refused at the same epoch,
    /// in a first record (nothing anchors it), and from another group; after a crash between keeping and pinning, `reconcile` pins
    /// it, but only for a record that still passes; and the record's addresses are dialled before the old hub's link.
    #[test]
    fn a_takeovers_record_moves_the_pin_only_from_a_kept_record_and_a_higher_epoch() {
        let d = dir("takeover");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let (mine, theirs) = (key(), key());
        crate::device_trust::confirm(&file, "web-mine", mine.public_key().as_ref(), true).unwrap();
        crate::device_trust::confirm(&file, "web-eda", theirs.public_key().as_ref(), false)
            .unwrap();
        let devices = crate::device_trust::DeviceTrust::new("laptop", &file);
        let (old_ca, new_ca) = (ca(), ca());
        let pins = std::sync::Arc::new(Pins::default());
        let pin: std::sync::Arc<dyn crate::uplink_client::CertSource> = pins.clone();
        let place = Place {
            dir: d.clone(),
            ca_pem: old_ca.0.clone(),
            pin: Some(pin),
        };
        let now = crate::grants::now_ms();
        let code = |r: Result<Taken, Error>| r.unwrap_err().code;
        // No record kept: a new CA is another installation's, whatever the epoch.
        let early = sign(&mine, record(&new_ca, 2, 1, ""), "web-mine");
        assert_eq!(
            code(offer(&place, &devices, &early, now)),
            ErrorCode::HubRecordOtherGroup
        );
        let first = sign(&mine, record(&old_ca, 1, 1, ""), "web-mine");
        offer(&place, &devices, &first, now).unwrap();
        // The same epoch with a new CA: refused (only a takeover moves the pin).
        let same = sign(
            &mine,
            record(&new_ca, 1, 2, &record_hash(&first)),
            "web-mine",
        );
        assert_eq!(
            code(offer(&place, &devices, &same, now)),
            ErrorCode::HubRecordOtherGroup
        );
        // Another person's device cannot move it.
        let forged = sign(
            &theirs,
            record(&new_ca, 2, 1, &record_hash(&first)),
            "web-eda",
        );
        assert_eq!(
            code(offer(&place, &devices, &forged, now)),
            ErrorCode::HubRecordUntrusted
        );
        // Where the link folder cannot pin, nothing is kept.
        let takeover = sign(
            &mine,
            record(&new_ca, 2, 1, &record_hash(&first)),
            "web-mine",
        );
        let nowhere = Place {
            pin: None,
            ..place.clone()
        };
        assert_eq!(
            code(offer(&nowhere, &devices, &takeover, now)),
            ErrorCode::Internal
        );
        assert_eq!(read(&d), Some(first.clone()));
        assert!(pins.0.lock().unwrap().is_empty());
        // The owner's takeover: kept, then the new CA pinned alone, at its epoch.
        assert_eq!(
            offer(&place, &devices, &takeover, now),
            Ok(Taken::New {
                gap: false,
                new_ca: true
            })
        );
        assert_eq!(read(&d), Some(takeover.clone()));
        assert_eq!(*pins.0.lock().unwrap(), [(new_ca.0.clone(), 2)]);
        // The record before is kept for the old hub's addresses (the proof-only notify).
        assert_eq!(read_before(&d), Some(first.clone()));
        // Its addresses are dialled first; the link's own (the old hub's) last.
        assert_eq!(
            dial_urls("wss://old.local:7443", Some(&d)),
            [
                "wss://hub.local:7443",
                "wss://192.168.1.20:7443",
                "wss://old.local:7443"
            ]
        );
        // A crash between keeping and pinning: reconcile pins the kept record's CA, once; nothing when it is pinned already.
        pins.0.lock().unwrap().clear();
        assert_eq!(
            reconcile(&d, &old_ca.0, &devices, pins.as_ref(), now),
            Some(new_ca.0.clone())
        );
        assert_eq!(*pins.0.lock().unwrap(), [(new_ca.0.clone(), 2)]);
        assert_eq!(reconcile(&d, &new_ca.0, &devices, pins.as_ref(), now), None);
        // A kept record that no longer passes (its signature broken on disk) pins nothing.
        let mut broken = takeover.clone();
        broken.signature[0] ^= 1;
        agora_platform::write_private_durable(&d.join(FILE), &broken.encode_to_vec()).unwrap();
        pins.0.lock().unwrap().clear();
        assert_eq!(reconcile(&d, &old_ca.0, &devices, pins.as_ref(), now), None);
        assert!(pins.0.lock().unwrap().is_empty());
        // The epoch this node last reached, for `agora status`.
        assert_eq!(connected(&d), None);
        note_connected(&d, 2);
        assert_eq!(connected(&d), Some(2));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0212: only a kept record of the owner that is the takeover of the very hub the log belongs to says the log goes on. A machine
    /// that followed a takeover, joined another Agora and came back still keeps the record, which then says nothing of that other one.
    #[test]
    fn a_kept_takeover_speaks_only_for_the_hub_it_took_over() {
        let d = dir("followed-from");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let mine = key();
        crate::device_trust::confirm(&file, "web-mine", mine.public_key().as_ref(), true).unwrap();
        let devices = crate::device_trust::DeviceTrust::new("laptop", &file);
        let (old, new, other) = (ca(), ca(), ca());
        let now = crate::grants::now_ms();
        let said = |from: &str, to: &str| followed_from(&d, from, to, &devices, None, now);
        assert!(!said(&old.1, &new.0), "no record");
        let first = sign(&mine, record(&old, 1, 1, ""), "web-mine");
        keep(&d, &first, &old.0).unwrap();
        assert!(!said(&other.1, &old.0), "a first record is no takeover");
        let takeover = sign(&mine, record(&new, 2, 1, &record_hash(&first)), "web-mine");
        keep(&d, &takeover, &old.0).unwrap();
        assert!(said(&old.1, &new.0));
        assert!(!said(&other.1, &new.0), "back from another Agora");
        assert!(!said(&old.1, &other.0), "the record names another CA");
        assert!(!said(&new.1, &old.0), "never backwards");
        // A record that no longer passes says nothing.
        let mut broken = takeover.clone();
        broken.signature[0] ^= 1;
        agora_platform::write_private_durable(&d.join(FILE), &broken.encode_to_vec()).unwrap();
        assert!(!said(&old.1, &new.0));
        // `agora node follow` where no record was kept: the CA the link folder pinned before says whose it was.
        struct Before(String);
        impl crate::uplink_client::CertSource for Before {
            fn current(&self) -> Option<(String, String)> {
                None
            }
            fn welcomed(&self, _capabilities: &[String]) {}
            fn accepted(&self, _cert_pem: &str) {}
            fn previous_ca(&self, epoch: u64) -> Option<(String, std::time::SystemTime)> {
                (epoch == 2).then(|| (self.0.clone(), std::time::SystemTime::now()))
            }
        }
        std::fs::remove_file(d.join(BEFORE_FILE)).unwrap();
        agora_platform::write_private_durable(&d.join(FILE), &takeover.encode_to_vec()).unwrap();
        assert!(said(&old.1, &new.0), "the note of the CA it was taken from");
        assert!(!said(&other.1, &new.0));
        std::fs::remove_file(d.join(FROM_FILE)).unwrap();
        assert!(!said(&old.1, &new.0), "nothing says whose takeover it is");
        let pin = Before(old.0.clone());
        let by_folder = |from: &str| followed_from(&d, from, &new.0, &devices, Some(&pin), now);
        assert!(by_folder(&old.1));
        assert!(!by_folder(&other.1));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-15485: whether a kept record that names another CA than the pinned one is a follow to finish or an Agora this machine left. The
    /// note of the CA it was taken from says it; without one (a version before this took the record) the record before it, then whether a
    /// hub at its epoch was ever reached. A record left is set aside whole, under a free name, once.
    #[test]
    fn a_kept_record_of_an_agora_this_machine_left_moves_nothing_and_is_set_aside() {
        let base = dir("left");
        let file = base.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let mine = key();
        crate::device_trust::confirm(&file, "web-mine", mine.public_key().as_ref(), true).unwrap();
        let devices = crate::device_trust::DeviceTrust::new("laptop", &file);
        let (old, new, other) = (ca(), ca(), ca());
        let now = crate::grants::now_ms();
        let first = sign(&mine, record(&old, 1, 1, ""), "web-mine");
        let takeover = sign(&mine, record(&new, 2, 1, &record_hash(&first)), "web-mine");
        // What is on disk, the CA pinned now, and whether the follow is finished (else: the record is left).
        type Case<'a> = (&'a str, bool, bool, Option<u64>, &'a (String, String), bool);
        let cases: [Case; 9] = [
            ("noted, unfinished", true, true, None, &old, true),
            (
                "noted, joined elsewhere",
                true,
                true,
                Some(2),
                &other,
                false,
            ),
            (
                "noted, never reached, joined",
                true,
                true,
                None,
                &other,
                false,
            ),
            ("noted, no record before", true, false, None, &old, true),
            ("old version, unfinished", false, true, None, &old, true),
            (
                "old version, joined elsewhere",
                false,
                true,
                Some(2),
                &other,
                false,
            ),
            (
                "old version, no record before",
                false,
                false,
                None,
                &old,
                true,
            ),
            (
                "old version, once elsewhere",
                false,
                false,
                Some(1),
                &old,
                true,
            ),
            (
                "old version, reached, joined",
                false,
                false,
                Some(2),
                &other,
                false,
            ),
        ];
        for (i, (what, noted, before, reached, pinned, finishes)) in cases.into_iter().enumerate() {
            let d = base.join(i.to_string());
            std::fs::create_dir_all(&d).unwrap();
            let hint = d.join(crate::uplink_client::LAST_DIAL_FILE);
            agora_platform::write_private(&hint, b"advisory hint").unwrap();
            if before {
                keep(&d, &first, &old.0).unwrap();
            }
            keep(&d, &takeover, &old.0).unwrap();
            if !noted {
                std::fs::remove_file(d.join(FROM_FILE)).unwrap();
            }
            if let Some(epoch) = reached {
                note_connected(&d, epoch);
            }
            let pins = Pins::default();
            leave_strange(&d, &pinned.0, 7);
            let moved = reconcile(&d, &pinned.0, &devices, &pins, now);
            assert_eq!(
                hint.exists(),
                finishes,
                "{what}: leaving also clears the hint"
            );
            assert_eq!(moved.is_some(), finishes, "{what}");
            assert_eq!(epoch(&d), if finishes { 2 } else { 0 }, "{what}");
            let names = |suffix: &str| {
                BESIDE
                    .iter()
                    .filter(|n| d.join(format!("{n}{suffix}")).exists())
                    .count()
            };
            let end = format!(".{LEFT}{}.7", new.1);
            if finishes {
                assert!(left(&d).is_empty(), "{what}");
            } else {
                assert_eq!(left(&d), [d.join(format!("{FILE}{end}"))], "{what}");
                assert_eq!(names(""), 0, "{what}");
                assert_eq!(
                    names(&end),
                    1 + usize::from(noted) + usize::from(before) + usize::from(reached.is_some()),
                    "{what}"
                );
            }
        }
        // Pinned as it should be: nothing moves. A join to the same hub keeps the record; one to another sets it aside, and a second
        // record left in the same second gets a name of its own.
        let d = base.join("join");
        std::fs::create_dir_all(&d).unwrap();
        let leave = |ca: &str, secs: u64| {
            let held = hold(&d, LOCK_WAIT).unwrap();
            leave_for(&d, ca, secs, Some(&held))
        };
        assert_eq!(leave(&other.0, 7).unwrap(), None, "none kept");
        keep(&d, &takeover, &old.0).unwrap();
        leave_strange(&d, &new.0, 7);
        assert_eq!(leave(&new.0, 7).unwrap(), None);
        assert_eq!(epoch(&d), 2);
        let one = leave(&other.0, 7).unwrap().unwrap();
        assert_eq!(epoch(&d), 0);
        assert_eq!(read_file(&one), Some(takeover.clone()));
        keep(&d, &takeover, &old.0).unwrap();
        let two = leave(&other.0, 7).unwrap().unwrap();
        assert_ne!(one, two);
        assert_eq!(read_file(&two), Some(takeover.clone()));
        // The old hub, still connected during the join, offers its record once more: it is left at the next dial.
        let place = Place {
            dir: d.clone(),
            ca_pem: new.0.clone(),
            pin: None,
        };
        offer(&place, &devices, &takeover, now).unwrap();
        assert_eq!(
            reconcile(&d, &other.0, &devices, &Pins::default(), now),
            None
        );
        leave_strange(&d, &other.0, 8);
        assert_eq!((epoch(&d), left(&d).len()), (0, 3));
        // A file that is no record says nothing of the hub joined now, so it goes too.
        std::fs::write(d.join(FILE), b"not a record").unwrap();
        let odd = leave(&other.0, 9).unwrap().unwrap();
        assert!(odd.ends_with(format!("{FILE}.{LEFT}unknown.9")));
        std::fs::create_dir_all(d.join(FILE)).unwrap();
        assert!(leave(&other.0, 10).unwrap().is_some());
        // One that cannot be read just now may be this very hub's: nothing moves.
        #[cfg(unix)]
        {
            keep(&d, &takeover, &old.0).unwrap();
            seal(&d.join(FILE), 0o000);
            // The administrator reads every file.
            if std::fs::read(d.join(FILE)).is_err() {
                leave(&new.0, 11).unwrap_err();
                leave(&other.0, 11).unwrap_err();
            }
            seal(&d.join(FILE), 0o600);
            assert_eq!(epoch(&d), 2);
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// t-2416: the browser signs the record before the machine trusts it (the guides' order). The refusal stands while trust does not
    /// change; once the owner's device is trusted the kept offer is judged again at the next look and taken, with no restart and no new
    /// offer from the hub, and `agora status` and `agora doctor` no longer read a refusal. The kept offer is checked as an offer is: a
    /// device trusted without the owner's mark still signs nothing, and the record of another Agora is not taken for being kept.
    #[test]
    fn a_record_refused_for_its_signer_is_taken_once_the_machine_trusts_that_device() {
        let d = dir("retake");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let (browser, other) = (key(), key());
        crate::device_trust::confirm(&file, "web-other", other.public_key().as_ref(), true)
            .unwrap();
        let devices = crate::device_trust::DeviceTrust::new("laptop", &file);
        let pinned = ca();
        let place = Place {
            dir: d.clone(),
            ca_pem: pinned.0.clone(),
            pin: None,
        };
        let now = crate::grants::now_ms();
        let mut retake = Retake::default();
        // The link looks before the hub's first offer.
        assert_eq!(retake.look(&place, &devices, now), None);
        let r = sign(&browser, record(&pinned, 1, 1, ""), "web-browser");
        assert_eq!(
            offer(&place, &devices, &r, now).unwrap_err().code,
            ErrorCode::HubRecordUntrusted
        );
        assert!(last_untrusted(&d).is_some());
        // Nothing changed: nothing is judged again (no log line or audit line per look).
        assert_eq!(retake.look(&place, &devices, now), None);
        // Trusted, but not as one of the owner's own devices: judged again and still refused, the note kept.
        crate::device_trust::confirm(&file, "web-browser", browser.public_key().as_ref(), false)
            .unwrap();
        assert_eq!(
            retake
                .look(&place, &devices, now)
                .map(|t| t.unwrap_err().code),
            Some(ErrorCode::HubRecordUntrusted)
        );
        assert_eq!(read(&d), None);
        assert!(last_untrusted(&d).is_some());
        assert_eq!(retake.look(&place, &devices, now), None);
        // `agora node trust --from-hub` marks it as the owner's: taken at the next look.
        std::thread::sleep(std::time::Duration::from_millis(20));
        crate::device_trust::confirm(&file, "web-browser", browser.public_key().as_ref(), true)
            .unwrap();
        assert_eq!(
            retake.look(&place, &devices, now),
            Some(Ok(Taken::New {
                gap: false,
                new_ca: false
            }))
        );
        assert_eq!(read(&d), Some(r.clone()));
        assert_eq!(epoch(&d), 1);
        assert_eq!(
            last_untrusted(&d),
            None,
            "status and doctor read no refusal"
        );
        assert!(!d.join(OFFERED_FILE).exists());
        // With no refusal standing, a later change of trust judges nothing.
        crate::device_trust::confirm(&file, "web-later", key().public_key().as_ref(), true)
            .unwrap();
        assert_eq!(retake.look(&place, &devices, now), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-15663: while another process holds the kept record, an offer writes nothing, and the link's next look takes it once it is let
    /// go; a join gives up after its wait and moves nothing.
    #[test]
    fn a_kept_record_another_process_holds_is_not_written_and_the_offer_is_judged_again() {
        let d = dir("held");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let browser = key();
        crate::device_trust::confirm(&file, "web-browser", browser.public_key().as_ref(), true)
            .unwrap();
        let devices = crate::device_trust::DeviceTrust::new("laptop", &file);
        let pinned = ca();
        let place = Place {
            dir: d.clone(),
            ca_pem: pinned.0.clone(),
            pin: None,
        };
        let now = crate::grants::now_ms();
        let first = sign(&browser, record(&pinned, 1, 1, ""), "web-browser");
        offer(&place, &devices, &first, now).unwrap();
        let mut retake = Retake::default();
        assert_eq!(retake.look(&place, &devices, now), None);
        // Another handle of the same file is held apart as another process is.
        let held = hold(&d, LOCK_WAIT).unwrap();
        let next = sign(&browser, record(&pinned, 1, 2, ""), "web-browser");
        let refused = offer(&place, &devices, &next, now).unwrap_err();
        assert_eq!(refused.code, ErrorCode::Internal);
        assert_eq!(
            refused.params.get("incident_id"),
            Some(&agora_protocol::ParamValue::Str("hub-record-lock".into()))
        );
        assert_eq!(read(&d), Some(first.clone()));
        // The same record again needs no lock: nothing would be written.
        assert_eq!(offer(&place, &devices, &first, now), Ok(Taken::Same));
        let late = hold(&d, std::time::Duration::from_millis(50)).unwrap_err();
        assert_eq!(late.kind(), std::io::ErrorKind::TimedOut);
        let left = leave_for(&d, "", 1, None).unwrap_err();
        assert_eq!(left.kind(), std::io::ErrorKind::WouldBlock);
        assert_eq!(read(&d), Some(first));
        drop(held);
        assert!(matches!(
            retake.look(&place, &devices, now),
            Some(Ok(Taken::New { .. }))
        ));
        assert_eq!(read(&d), Some(next));
        assert_eq!(retake.look(&place, &devices, now), None, "judged once");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-15663: a takeover goes on without the lock only where nobody can have it. Held by another, or there and not to be opened (a
    /// folder of that name; another user's file, here one without any right), it is an error.
    #[test]
    fn a_takeover_goes_without_the_lock_only_where_none_can_be_made() {
        let wait = std::time::Duration::from_millis(50);
        let d = dir("lock-if-any");
        let held = hold_if_any(&d, wait).unwrap();
        assert!(held.is_some());
        let late = hold_if_any(&d, wait).unwrap_err();
        assert_eq!(late.kind(), std::io::ErrorKind::TimedOut);
        drop(held);
        let lock = d.join(LOCK_FILE);
        std::fs::remove_file(&lock).unwrap();
        std::fs::create_dir(&lock).unwrap();
        assert!(hold_if_any(&d, wait).is_err());
        std::fs::remove_dir(&lock).unwrap();
        assert!(hold_if_any(&d.join("none"), wait).unwrap().is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path, m| {
                std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap()
            };
            mode(&d, 0o500);
            // As root nothing is refused, so there is nothing to see.
            if std::fs::write(d.join("probe"), b"").is_err() {
                assert!(hold_if_any(&d, wait).unwrap().is_none());
                mode(&d, 0o700);
                std::fs::write(&lock, b"").unwrap();
                mode(&lock, 0o000);
                for folder in [0o700, 0o500, 0o000] {
                    mode(&d, folder);
                    let refused = hold_if_any(&d, wait).unwrap_err();
                    let kind = refused.kind();
                    assert_eq!(kind, std::io::ErrorKind::PermissionDenied, "{folder:o}");
                }
            }
            mode(&d, 0o700);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-2416: a kept offer is judged as an offer is: trusting another of the owner's devices changes trust, and the record signed by a
    /// device still not trusted stays refused, with nothing kept.
    #[test]
    fn a_kept_offer_gains_nothing_for_having_been_kept() {
        let d = dir("retake-other");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let browser = key();
        let devices = crate::device_trust::DeviceTrust::new("laptop", &file);
        let pinned = ca();
        let place = Place {
            dir: d.clone(),
            ca_pem: pinned.0.clone(),
            pin: None,
        };
        let now = crate::grants::now_ms();
        let mut retake = Retake::default();
        assert_eq!(retake.look(&place, &devices, now), None);
        let r = sign(&browser, record(&pinned, 1, 1, ""), "web-browser");
        assert_eq!(
            offer(&place, &devices, &r, now).unwrap_err().code,
            ErrorCode::HubRecordUntrusted
        );
        crate::device_trust::confirm(&file, "web-phone", key().public_key().as_ref(), true)
            .unwrap();
        assert_eq!(
            retake
                .look(&place, &devices, now)
                .map(|t| t.unwrap_err().code),
            Some(ErrorCode::HubRecordUntrusted)
        );
        assert_eq!(read(&d), None);
        assert!(last_untrusted(&d).is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-2416: the owner's mark added by hand to the owners file (docs/manual/files.md) is a change of trust too.
    #[test]
    fn an_owner_mark_added_by_hand_gets_the_kept_offer_judged_again() {
        let d = dir("retake-owners");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let browser = key();
        let devices = crate::device_trust::DeviceTrust::new("laptop", &file);
        let pinned = ca();
        let place = Place {
            dir: d.clone(),
            ca_pem: pinned.0.clone(),
            pin: None,
        };
        let now = crate::grants::now_ms();
        crate::device_trust::confirm(&file, "web-browser", browser.public_key().as_ref(), false)
            .unwrap();
        let mut retake = Retake::default();
        assert_eq!(retake.look(&place, &devices, now), None);
        let r = sign(&browser, record(&pinned, 1, 1, ""), "web-browser");
        assert_eq!(
            offer(&place, &devices, &r, now).unwrap_err().code,
            ErrorCode::HubRecordUntrusted
        );
        assert_eq!(retake.look(&place, &devices, now), None);
        let owners =
            file.with_file_name(format!("{}.owners", crate::approvals::TRUSTED_DEVICES_FILE));
        std::fs::write(
            &owners,
            format!("web-browser {}\n", hex(browser.public_key().as_ref())),
        )
        .unwrap();
        assert_eq!(
            retake.look(&place, &devices, now),
            Some(Ok(Taken::New {
                gap: false,
                new_ca: false
            }))
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-15663: a file system that reports Unsupported for file locks lets a takeover go on; TimedOut and Other still stop it.
    #[test]
    fn unsupported_file_locks_allow_takeover_while_busy_or_unknown_errors_stop_it() {
        use std::io::ErrorKind as K;
        let dir = std::env::temp_dir().join(format!("agora-lock-fs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(no_lock_possible(&dir, K::Unsupported));
        assert!(no_lock_possible(&dir, K::ReadOnlyFilesystem));
        assert!(!no_lock_possible(&dir, K::TimedOut));
        assert!(!no_lock_possible(&dir, K::WouldBlock));
        assert!(!no_lock_possible(&dir, K::Other));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
