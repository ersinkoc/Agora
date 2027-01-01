//! ADR-0086 step 2 (M3.9): the hub record at the hub. The hub never signs one (the owner's device does); it makes the draft its owner
//! signs, checks a signed record against this hub's own facts and the owner's devices it knows, and keeps the one in force as an event
//! of its log (`HubRecordPublished`), so a rebuilt view, an export and the owner's snapshot all hold it. Nodes decide for themselves
//! (docs/specs/protocol.md "The hub record").

use std::collections::BTreeMap;

use agora_core::auto_takeover::{TakeoverMember, TakeoverPart};
use agora_core::ids::NodeId;
use agora_protocol::hub_record::{signed_message, takeover_signed_message, MAX_ADDRESSES};
use agora_protocol::v1::HubRecord;
use agora_protocol::{Error, ErrorCode};

/// `settings` key of this installation's group id (32 lowercase hex), made once.
pub const GROUP_KEY: &str = "hub.group_id";
/// `settings` key the hub writes when a machine said it follows a newer epoch than this hub's (`hub.superseded`): `<epoch> <node>`. One
/// machine's claim, which the hub cannot check: shown as "machine <node> says it follows a newer hub (epoch N)", never as this hub being
/// superseded.
pub const NEWER_EPOCH_CLAIM_KEY: &str = "hub.newer_epoch_claim";
/// Longest hub name and address.
pub const MAX_NAME: usize = 64;
pub const MAX_ADDRESS: usize = 255;

/// What the hub knows of itself for a record: its name, the `host:port` it serves on (names in its certificate, nodes try them in this
/// order) and its CA certificate. Given by the program that runs the hub (`agora hub run`), which holds the listener and the leaf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub name: String,
    pub addresses: Vec<String>,
    pub ca_pem: String,
}

/// Lowercase hex of `bytes`.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 of a record's signed bytes, lowercase hex: what the next record names as `previous_record_hash`.
pub fn record_hash(r: &HubRecord) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, &signed_message(r)).as_ref())
}

/// A record carries one certificate with the matching fingerprint.
fn sole_ca(pem: &str, fingerprint: &str) -> bool {
    let pem = pem.trim_ascii();
    if pem.lines().next() != Some("-----BEGIN CERTIFICATE-----")
        || pem.lines().next_back() != Some("-----END CERTIFICATE-----")
    {
        return false;
    }
    let Ok((rest, block)) = x509_parser::pem::parse_x509_pem(pem.as_bytes()) else {
        return false;
    };
    rest.is_empty()
        && block.label == "CERTIFICATE"
        && hex(ring::digest::digest(&ring::digest::SHA256, &block.contents).as_ref()) == fingerprint
}

/// SHA-256 of the DER of the first certificate in `pem`, lowercase hex; `None` when it does not parse.
pub fn ca_fingerprint(pem: &str) -> Option<String> {
    let (_, der) = x509_parser::pem::parse_x509_pem(pem.as_bytes()).ok()?;
    Some(hex(ring::digest::digest(
        &ring::digest::SHA256,
        &der.contents,
    )
    .as_ref()))
}

/// Whether `s` is 64 lowercase hex.
pub(crate) fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Whether `s` is a group id: 32 lowercase hex.
pub fn is_group_id(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A new group id: 16 random bytes as hex.
pub fn new_group_id() -> Option<String> {
    use ring::rand::SecureRandom;
    let mut b = [0u8; 16];
    ring::rand::SystemRandom::new().fill(&mut b).ok()?;
    Some(hex(&b))
}

/// The record this hub would publish next, unsigned: its group, the next `(epoch, serial)` (`(1, 1)` first; ADR-0086 step 2 never
/// starts another epoch), its name and addresses, its CA and the current record's hash. `issued_at_ms` is the hub's clock, which the
/// signer may replace (it is shown only).
pub fn draft(
    group_id: &str,
    facts: &Facts,
    current: Option<&HubRecord>,
    now_ms: u64,
) -> Option<HubRecord> {
    let ca_fingerprint = ca_fingerprint(&facts.ca_pem)?;
    let (epoch, serial, previous_record_hash) = match current {
        None => (1, 1, String::new()),
        Some(c) => (c.epoch, c.serial.saturating_add(1), record_hash(c)),
    };
    // ADR-0086 Amendment E: a takeover part of the record in force that has not ended is carried into the draft (not its signature),
    // so a new serial for another reason (an address) keeps automatic takeover when the owner signs it again; an ended one is not.
    let carried = current.filter(|c| has_takeover_part(c) && c.auto_takeover_until_ms > now_ms);
    Some(HubRecord {
        group_id: group_id.to_string(),
        epoch,
        serial,
        hub_name: facts.name.chars().take(MAX_NAME).collect(),
        addresses: facts
            .addresses
            .iter()
            .filter(|a| !a.is_empty() && a.len() <= MAX_ADDRESS)
            .take(MAX_ADDRESSES)
            .cloned()
            .collect(),
        ca_fingerprint,
        ca_cert_pem: facts.ca_pem.clone(),
        previous_record_hash,
        issued_at_ms: now_ms,
        signer_device_id: String::new(),
        signature: Vec::new(),
        // ADR-0086 Amendment E: the owner's window adds or changes the list and the end, and makes the second signature.
        takeover_members: carried.map_or_else(Vec::new, |c| c.takeover_members.clone()),
        auto_takeover_until_ms: carried.map_or(0, |c| c.auto_takeover_until_ms),
        takeover_signature: Vec::new(),
        takeover_hub_node_id: carried.map_or_else(String::new, |c| c.takeover_hub_node_id.clone()),
    })
}

/// ADR-0086 Amendment E: the most machines a takeover part lists.
pub const MAX_TAKEOVER_MEMBERS: usize = 16;
/// How far ahead the hub takes a takeover part's end: 90 days (agent-224's S3 answer 4). The window offers 7 or 30.
pub const MAX_TAKEOVER_AHEAD_MS: u64 = 90 * 86_400_000;

/// SHA-256 of a record's takeover part's signed bytes (`agora-hub-record-takeover-v1`), lowercase hex: the record hash a vote names.
pub fn takeover_hash(r: &HubRecord) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, &takeover_signed_message(r)).as_ref())
}

/// Whether the record carries any of the takeover part's fields (in force or not).
pub fn has_takeover_part(r: &HubRecord) -> bool {
    !r.takeover_members.is_empty()
        || r.auto_takeover_until_ms != 0
        || !r.takeover_signature.is_empty()
        || !r.takeover_hub_node_id.is_empty()
}

/// The record's takeover part as the rules read it, its second signature checked against `signer_key` (the record's signer, the
/// owner's device not revoked; `None` when it is none); `None` when the record has no part.
pub fn takeover_part(r: &HubRecord, signer_key: Option<&[u8]>) -> Option<TakeoverPart> {
    if !has_takeover_part(r) {
        return None;
    }
    let signature_verified = r.takeover_signature.len() == 64
        && signer_key.is_some_and(|key| {
            crate::devices::verifies(key, &takeover_signed_message(r), &r.takeover_signature)
        });
    Some(TakeoverPart {
        members: r
            .takeover_members
            .iter()
            .map(|m| TakeoverMember {
                node_id: NodeId::new(m.node_id.as_str()),
                candidate: m.candidate,
            })
            .collect(),
        until_ms: r.auto_takeover_until_ms,
        signature_verified,
    })
}

/// The record's takeover part when it is in force at `now_ms` (this machine's wall clock): automatic takeover is on. Anything else,
/// a stripped, unsigned, ended or malformed part included, is off, never an error.
pub fn takeover_in_force(
    r: &HubRecord,
    signer_key: Option<&[u8]>,
    now_ms: u64,
) -> Option<TakeoverPart> {
    takeover_part(r, signer_key)
        .filter(|p| p.in_force(&NodeId::new(r.takeover_hub_node_id.as_str()), now_ms))
}

/// ADR-0086 Amendment E (t-3558 S4): the part the hub's lease counts, when `r`'s takeover part is in force and names this hub's own
/// machine (`local_node`). A part that names another machine, or a hub with no machine of its own, enforces nothing here.
pub fn lease_part(
    r: &HubRecord,
    local_node: Option<&str>,
    signer_key: Option<&[u8]>,
    now_ms: u64,
) -> Option<TakeoverPart> {
    let local = local_node.filter(|n| !n.is_empty())?;
    if r.takeover_hub_node_id != local {
        return None;
    }
    takeover_in_force(r, signer_key, now_ms)
}

/// What the hub knows of a machine a takeover part lists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemberFacts {
    /// It holds a standby grant in force (Amendment B).
    pub grant_in_force: bool,
    /// Its standby's last replication `Hello` stated `hub.auto_takeover.v1`.
    pub stated: bool,
    /// It runs Windows: only a voter until ADR-0077 signing is live.
    pub windows: bool,
}

/// What [`check_publish`] checks a takeover part against: this hub's own machine (`None`: it has none, so it takes no part), the
/// machines it knows by node id, and its clock.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TakeoverFacts {
    pub hub_node: Option<String>,
    pub members: BTreeMap<String, MemberFacts>,
    pub now_ms: u64,
}

/// A takeover part the owner's window signed, as this hub accepts it: all four fields, the list of [`agora_core::auto_takeover`]'s
/// shape naming only machines that may be listed, this hub's own machine, an end ahead, and the second signature by the record's signer.
fn check_takeover_part(
    r: &HubRecord,
    facts: &TakeoverFacts,
    signer_key: Option<&[u8]>,
) -> Result<(), Error> {
    let hub_node = facts.hub_node.as_deref().filter(|n| !n.is_empty());
    if hub_node != Some(r.takeover_hub_node_id.as_str()) {
        return Err(invalid("takeover_hub_node_id"));
    }
    let count = r.takeover_members.len();
    // At least one machine on the list may take over: a list of voters only could never move the hub.
    if !(agora_core::auto_takeover::MIN_MEMBERS..=MAX_TAKEOVER_MEMBERS).contains(&count)
        || !r.takeover_members.iter().any(|m| m.candidate)
    {
        return Err(invalid("takeover_members"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for m in &r.takeover_members {
        let known = facts.members.get(&m.node_id).copied().unwrap_or_default();
        if m.node_id == r.takeover_hub_node_id
            || !seen.insert(m.node_id.as_str())
            || !known.grant_in_force
        {
            return Err(invalid("takeover_members"));
        }
        // Its standby has not said, since this hub started, that it takes part: refused until it has connected again (fail closed).
        if !known.stated {
            return Err(invalid("takeover_member_standby"));
        }
        // ADR-0086 Amendment E, answer 5: Windows only votes until ADR-0077 signing is live.
        if m.candidate && known.windows {
            return Err(invalid("takeover_member_windows"));
        }
    }
    // An end ahead, and at most MAX_TAKEOVER_AHEAD_MS ahead: a permission that never ends is what a stolen signature must not buy.
    if r.auto_takeover_until_ms <= facts.now_ms
        || r.auto_takeover_until_ms > facts.now_ms.saturating_add(MAX_TAKEOVER_AHEAD_MS)
    {
        return Err(invalid("auto_takeover_until_ms"));
    }
    if takeover_in_force(r, signer_key, facts.now_ms).is_none() {
        return Err(invalid("takeover_signature"));
    }
    Ok(())
}

/// What [`check_publish`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Publish {
    /// A newer record: keep it and offer it to the nodes.
    New,
    /// The record in force, sent again: nothing changes.
    Same,
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::HubRecordInvalid).with("field", field)
}

/// Checks a record the owner's window signed, as a node would and against this hub's own facts: its shape, this hub's group, CA and
/// addresses, the order after the record in force (this hub never starts another epoch in ADR-0086 step 2), the chain, and a signature
/// by `signer_key` (the publishing owner's own device, not revoked, looked up by the caller; `None` when it is not one).
pub fn check_publish(
    r: &HubRecord,
    group_id: &str,
    facts: &Facts,
    current: Option<&HubRecord>,
    signer_key: Option<&[u8]>,
) -> Result<Publish, Error> {
    check_publish_with_takeover(
        r,
        group_id,
        facts,
        current,
        signer_key,
        &TakeoverFacts::default(),
    )
}

/// [`check_publish`] with what this hub knows for a takeover part (ADR-0086 Amendment E). Without a machine of its own
/// ([`TakeoverFacts::default`]) every record with a part is refused.
pub fn check_publish_with_takeover(
    r: &HubRecord,
    group_id: &str,
    facts: &Facts,
    current: Option<&HubRecord>,
    signer_key: Option<&[u8]>,
    takeover: &TakeoverFacts,
) -> Result<Publish, Error> {
    check_shape(r)?;
    if r.group_id != group_id {
        return Err(Error::new(ErrorCode::HubRecordOtherGroup));
    }
    // This hub's own: its CA, and only addresses it serves on (names in its certificate), at least one: a record that names nowhere to
    // find the hub (the draft of a hub on loopback only, t-5296) is never published.
    if ca_fingerprint(&facts.ca_pem).as_deref() != Some(r.ca_fingerprint.as_str()) {
        return Err(invalid("ca_fingerprint"));
    }
    if r.addresses.is_empty() || r.addresses.iter().any(|a| !facts.addresses.contains(a)) {
        return Err(invalid("addresses"));
    }
    signed_by(r, signer_key)?;
    // ADR-0086 Amendment E: a takeover part is checked whole; a record without one is published as before.
    if has_takeover_part(r) {
        check_takeover_part(r, takeover, signer_key)?;
    }
    publish_order(r, current)
}

/// A record's own shape: its group id, name, addresses, CA certificate and fingerprint, previous hash and signature length.
fn check_shape(r: &HubRecord) -> Result<(), Error> {
    if !is_group_id(&r.group_id) {
        return Err(invalid("group_id"));
    }
    if r.hub_name.chars().count() > MAX_NAME || r.hub_name.chars().any(char::is_control) {
        return Err(invalid("hub_name"));
    }
    if r.addresses.len() > MAX_ADDRESSES
        || r.addresses
            .iter()
            .any(|a| a.is_empty() || a.len() > MAX_ADDRESS || a.chars().any(char::is_control))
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
    Ok(())
}

/// The record's signature, by `signer_key` (the owner's device the record names, not revoked; `None` when it is none).
fn signed_by(r: &HubRecord, signer_key: Option<&[u8]>) -> Result<(), Error> {
    let untrusted =
        || Error::new(ErrorCode::HubRecordUntrusted).with("device_id", r.signer_device_id.as_str());
    let key = signer_key.ok_or_else(untrusted)?;
    if !crate::devices::verifies(key, &signed_message(r), &r.signature) {
        return Err(untrusted());
    }
    Ok(())
}

/// ADR-0086 step 3: a machine's proof that this hub was taken over (`Hello.hub_record`): a record of this hub's group, of a higher
/// epoch than this hub's own, its CA certificate hashing to its fingerprint, signed by one of the owner's own devices this hub knows
/// (`signer_key`, not revoked). Only such a record makes the hub step down; an epoch alone is a claim (step 2).
pub fn check_proof(
    r: &HubRecord,
    group_id: &str,
    own_epoch: u64,
    signer_key: Option<&[u8]>,
) -> Result<(), Error> {
    check_shape(r)?;
    if r.group_id != group_id {
        return Err(Error::new(ErrorCode::HubRecordOtherGroup));
    }
    if r.epoch <= own_epoch {
        return Err(Error::new(ErrorCode::HubRecordStale)
            .with("epoch", own_epoch.to_string().as_str())
            .with("serial", "0"));
    }
    signed_by(r, signer_key)
}

/// ADR-0086 step 3: a takeover's record, made on the machine taking over (`agora hub takeover`), checked against its own facts and the
/// record it takes over from (`current`, the export's): this group, the next epoch with serial 1, chained to `current`, a new CA (this
/// hub's own, not the one before), only addresses this hub serves on, signed by one of the hub owner's own devices (`signer_key`).
pub fn check_takeover(
    r: &HubRecord,
    group_id: &str,
    facts: &Facts,
    current: &HubRecord,
    signer_key: Option<&[u8]>,
) -> Result<(), Error> {
    check_shape(r)?;
    if r.group_id != group_id {
        return Err(Error::new(ErrorCode::HubRecordOtherGroup));
    }
    if ca_fingerprint(&facts.ca_pem).as_deref() != Some(r.ca_fingerprint.as_str())
        || r.ca_fingerprint == current.ca_fingerprint
    {
        return Err(invalid("ca_fingerprint"));
    }
    if r.addresses.iter().any(|a| !facts.addresses.contains(a)) {
        return Err(invalid("addresses"));
    }
    if (r.epoch, r.serial) != (current.epoch.saturating_add(1), 1) {
        return Err(invalid("epoch"));
    }
    if r.previous_record_hash != record_hash(current) {
        return Err(invalid("previous_record_hash"));
    }
    signed_by(r, signer_key)
}

/// `settings` key of the record this hub stepped down for (protobuf): from then on it serves nobody (`hub.superseded`), also after a
/// restart, until a takeover back.
pub const SUPERSEDED_KEY: &str = "hub.superseded";

/// Read only the persisted step-down decision for status. A peer's claim of a newer epoch is insufficient.
pub fn stepped_down_for(dir: &std::path::Path) -> Option<HubRecord> {
    let reader = crate::store::open_reader(&dir.join("hub.db")).ok()?;
    reader.busy_timeout(std::time::Duration::ZERO).ok()?;
    let record: Vec<u8> = reader
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            [SUPERSEDED_KEY],
            |row| row.get(0),
        )
        .ok()?;
    decode(&record)
}

/// ADR-0086 step 3: `settings` keys of a hub that took over: the CA of the record it took over from (PEM), and when (ms).
pub const PREVIOUS_CA_KEY: &str = "hub.previous_ca";
pub const TAKEOVER_AT_KEY: &str = "hub.takeover_at_ms";
/// How long after a takeover the machines' certificates of the CA before are taken (as known (serial, key) pairs): their lifetime.
pub const OLD_CA_TRUST_MS: u64 = 90 * 24 * 3600 * 1000;

/// ADR-0086 step 3: the CA of the record a hub took over from, kept for good, and when it took over (`None` when the time kept cannot
/// be read). Which CA signed a certificate is decided with it at any time; whether such a certificate is still taken, by
/// [`Self::trusted_at`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviousCa {
    pub pem: String,
    pub takeover_at_ms: Option<u64>,
}

impl PreviousCa {
    /// Whether its machines' certificates are still taken at `now_ms` (each as a known (serial, key) pair): within
    /// [`OLD_CA_TRUST_MS`] of the takeover. A takeover time that cannot be read takes none.
    pub fn trusted_at(&self, now_ms: u64) -> bool {
        self.takeover_at_ms
            .is_some_and(|at| now_ms.saturating_sub(at) < OLD_CA_TRUST_MS)
    }

    /// When they stop being taken (ms), when the takeover time is known.
    pub fn trusted_until_ms(&self) -> Option<u64> {
        self.takeover_at_ms
            .map(|at| at.saturating_add(OLD_CA_TRUST_MS))
    }
}

/// A record's protobuf bytes, to keep or hand over (`agora hub takeover` writes the file `agora node follow` reads).
pub fn encode(r: &HubRecord) -> Option<Vec<u8>> {
    use prost::Message;
    Some(r.encode_to_vec())
}

/// A record's protobuf bytes as kept (`settings`), or `None` when they are not one.
pub fn decode(bytes: &[u8]) -> Option<HubRecord> {
    use prost::Message;
    HubRecord::decode(bytes).ok()
}

/// ADR-0086 step 3: the gate of `GET /.well-known/agora/hub-record/<nonce>/<tag>` (`docs/specs/pairing.md`): a rate limit per
/// source and for the whole hub (as DISCO's), and the nonces already answered (the last [`RECENT_NONCES`]), so a captured URL is
/// answered once. Memory only: a restarted hub forgets them, and a nonce is random.
#[derive(Default)]
pub struct RecordGate {
    inner: std::sync::Mutex<GateInner>,
}

#[derive(Default)]
struct GateInner {
    nonces: std::collections::VecDeque<[u8; agora_protocol::hub_record::NONCE_LEN]>,
    seen: std::collections::HashSet<[u8; agora_protocol::hub_record::NONCE_LEN]>,
    /// Per source: the times of its last tries (at most [`PER_SOURCE`] within [`SOURCE_WINDOW`]); at most [`SOURCES`] sources.
    sources: std::collections::HashMap<
        Option<std::net::IpAddr>,
        std::collections::VecDeque<std::time::Instant>,
    >,
    /// The hub's last tries (at most [`PER_HUB`] within a second).
    all: std::collections::VecDeque<std::time::Instant>,
}

/// The nonces a hub keeps as answered.
pub const RECENT_NONCES: usize = 4096;
const PER_SOURCE: usize = 3;
const SOURCE_WINDOW: std::time::Duration = std::time::Duration::from_secs(10);
const PER_HUB: usize = 10;
const SOURCES: usize = 32;

impl RecordGate {
    /// Whether one more try from `source` is within the limits (counted when it is).
    fn admit(&self, source: Option<std::net::IpAddr>, now: std::time::Instant) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let second = std::time::Duration::from_secs(1);
        while g
            .all
            .front()
            .is_some_and(|t| now.duration_since(*t) >= second)
        {
            g.all.pop_front();
        }
        if g.all.len() >= PER_HUB {
            return false;
        }
        if !g.sources.contains_key(&source) && g.sources.len() >= SOURCES {
            // A full table first forgets the sources whose window has passed (t-832), as DISCO's does; then, still full, it drops the
            // new source instead of forgetting a live one, so a flood from many addresses cannot reset anyone's count; it can only make a
            // new machine wait while the flood keeps the table full.
            g.sources.retain(|_, tries| {
                tries
                    .back()
                    .is_some_and(|t| now.duration_since(*t) < SOURCE_WINDOW)
            });
            if g.sources.len() >= SOURCES {
                return false;
            }
        }
        let tries = g.sources.entry(source).or_default();
        while tries
            .front()
            .is_some_and(|t| now.duration_since(*t) >= SOURCE_WINDOW)
        {
            tries.pop_front();
        }
        if tries.len() >= PER_SOURCE {
            return false;
        }
        tries.push_back(now);
        g.all.push_back(now);
        true
    }

    /// Takes `nonce` as answered; false when it was already.
    fn first_use(&self, nonce: [u8; agora_protocol::hub_record::NONCE_LEN]) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if !g.seen.insert(nonce) {
            return false;
        }
        g.nonces.push_back(nonce);
        if g.nonces.len() > RECENT_NONCES {
            if let Some(old) = g.nonces.pop_front() {
                g.seen.remove(&old);
            }
        }
        true
    }
}

/// ADR-0086 step 3: the answer to `GET <path>` from `source`: the record in force (protobuf) when the path is
/// `/.well-known/agora/hub-record/<nonce>/<tag>` with the tag of this hub's group over that nonce, within the rate limits, and the nonce
/// not answered before; `None` (a plain 404) for anything else, the same whatever was wrong.
pub fn record_for_path(
    path: &str,
    group_id: &str,
    record: Option<&HubRecord>,
    gate: &RecordGate,
    source: Option<std::net::IpAddr>,
    now: std::time::Instant,
) -> Option<Vec<u8>> {
    use agora_protocol::hub_record::{group_key, parse_record_path, record_tag_message};
    use prost::Message;
    if !path.starts_with(agora_protocol::hub_record::RECORD_PATH) {
        return None;
    }
    // The limits first, before any other work.
    if !gate.admit(source, now) {
        return None;
    }
    let (nonce, tag) = parse_record_path(path)?;
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &group_key(group_id)?);
    // Constant time.
    ring::hmac::verify(&key, &record_tag_message(&nonce), &tag).ok()?;
    let record = record?;
    gate.first_use(nonce).then(|| record.encode_to_vec())
}

/// The order of a publish after the record in force (`current`).
fn publish_order(r: &HubRecord, current: Option<&HubRecord>) -> Result<Publish, Error> {
    match current {
        None => {
            if (r.epoch, r.serial) != (1, 1) || !r.previous_record_hash.is_empty() {
                return Err(invalid("epoch"));
            }
            Ok(Publish::New)
        }
        Some(c) => {
            let kept = (c.epoch, c.serial);
            let at = |e: ErrorCode| {
                Error::new(e)
                    .with("epoch", c.epoch.to_string().as_str())
                    .with("serial", c.serial.to_string().as_str())
            };
            if (r.epoch, r.serial) == kept {
                // The same record again, its takeover part included: one serial with another list or end is a conflict, never kept
                // silently as the one in force (ADR-0086 Amendment E).
                let same_part = takeover_hash(r) == takeover_hash(c)
                    && r.takeover_signature.is_empty() == c.takeover_signature.is_empty();
                return if record_hash(r) == record_hash(c) && same_part {
                    Ok(Publish::Same)
                } else {
                    Err(at(ErrorCode::HubRecordConflict))
                };
            }
            if (r.epoch, r.serial) < kept {
                return Err(at(ErrorCode::HubRecordStale));
            }
            // ADR-0086 step 2: the same hub, so the same epoch; another epoch is a takeover (step 3).
            if r.epoch != c.epoch {
                return Err(invalid("epoch"));
            }
            if r.previous_record_hash != record_hash(c) {
                return Err(invalid("previous_record_hash"));
            }
            Ok(Publish::New)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// t-832 (agent-113's audit of the gated GET): a full table of sources forgets the ones whose window has passed, as DISCO's does,
    /// so 32 addresses that once asked (machines over weeks, or one host with many IPv6 addresses) do not shut the record out for
    /// every later machine until the hub restarts. Sources still within their window are kept, and their counts still hold.
    #[test]
    fn a_full_source_table_lets_a_new_source_in_once_the_old_ones_window_passed() {
        let gate = RecordGate::default();
        let start = std::time::Instant::now();
        let source = |i: usize| {
            Some(std::net::IpAddr::from([
                10,
                9,
                (i / 250) as u8,
                (i % 250) as u8,
            ]))
        };
        // Fill the table, a few a second (never at the hub-wide rate).
        for i in 0..SOURCES {
            let at = start + std::time::Duration::from_millis(150 * i as u64);
            assert!(gate.admit(source(i), at), "{i}");
        }
        let filled = start + std::time::Duration::from_millis(150 * SOURCES as u64);
        // Full, and every source within its window: a new one waits.
        assert!(
            !gate.admit(source(1000), filled),
            "a full table of live sources"
        );
        // Once their windows have passed, a new source is let in.
        let later = filled + SOURCE_WINDOW;
        assert!(
            gate.admit(source(1001), later),
            "the old sources were forgotten"
        );
        // A source still within its window keeps its count: three tries, then no more.
        let busy = source(1002);
        for k in 0..PER_SOURCE {
            assert!(gate.admit(
                busy,
                later + std::time::Duration::from_millis(200 + 150 * k as u64)
            ));
        }
        assert!(!gate.admit(busy, later + std::time::Duration::from_secs(1)));
    }
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

    fn key() -> EcdsaKeyPair {
        let rng = ring::rand::SystemRandom::new();
        let pk = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pk.as_ref(), &rng).unwrap()
    }

    fn sign(k: &EcdsaKeyPair, mut r: HubRecord, device: &str) -> HubRecord {
        r.signer_device_id = device.into();
        r.signature = k
            .sign(&ring::rand::SystemRandom::new(), &signed_message(&r))
            .unwrap()
            .as_ref()
            .to_vec();
        r
    }

    fn facts() -> Facts {
        let ca = crate::ca::Ca::generate("test hub").unwrap();
        Facts {
            name: "blackview".into(),
            addresses: vec!["blackview.local:7443".into(), "192.168.1.20:7443".into()],
            ca_pem: ca.cert_pem().to_string(),
        }
    }

    #[test]
    fn hub_record_shape_accepts_one_certificate_and_refuses_a_duplicate() {
        let facts = facts();
        let group = new_group_id().unwrap();
        let mut record = draft(&group, &facts, None, 5).unwrap();
        // This exercises record shape alone. Signature verification is separate.
        record.signature = vec![0; 64];
        assert_eq!(check_shape(&record), Ok(()));
        record.ca_cert_pem = format!("{}\n{}", facts.ca_pem, facts.ca_pem);
        assert_eq!(check_shape(&record), Err(invalid("ca_cert_pem")));
    }

    /// The vectors' hashes (`schema/fixtures/signing/hub-record-v1.json`), which the protocol crate does not compute.
    #[test]
    fn the_shared_vectors_hashes_match() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/signing/hub-record-v1.json");
        let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        for c in doc["cases"].as_array().unwrap() {
            let s = |k: &str| c[k].as_str().unwrap().to_string();
            let r = HubRecord {
                group_id: s("group_id"),
                epoch: c["epoch"].as_u64().unwrap(),
                serial: c["serial"].as_u64().unwrap(),
                hub_name: s("hub_name"),
                addresses: c["addresses"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|a| a.as_str().unwrap().to_string())
                    .collect(),
                ca_fingerprint: s("ca_fingerprint"),
                previous_record_hash: s("previous_record_hash"),
                issued_at_ms: c["issued_at_ms"].as_u64().unwrap(),
                signer_device_id: s("signer_device_id"),
                ..Default::default()
            };
            assert_eq!(record_hash(&r), s("hash"), "{}", s("name"));
        }
    }

    /// The first record, the next serial, a resend, and every refusal: another group, another CA or address, a bad signature or an
    /// unknown signer, a replay, a conflict, a new epoch, a broken chain, a malformed field.
    #[test]
    fn a_published_record_is_checked_against_this_hub_and_the_one_in_force() {
        let f = facts();
        let group = new_group_id().unwrap();
        let k = key();
        let pk = k.public_key().as_ref().to_vec();
        let first = sign(&k, draft(&group, &f, None, 5).unwrap(), "browser-1");
        assert_eq!((first.epoch, first.serial), (1, 1));
        assert_eq!(
            check_publish(&first, &group, &f, None, Some(&pk)),
            Ok(Publish::New)
        );
        assert_eq!(
            check_publish(&first, &group, &f, Some(&first), Some(&pk)),
            Ok(Publish::Same)
        );
        let code = |r: Result<Publish, Error>| r.unwrap_err().code;
        // Unknown signer (not the owner's, or revoked: the caller found no key) and a signature over other bytes.
        assert_eq!(
            code(check_publish(&first, &group, &f, None, None)),
            ErrorCode::HubRecordUntrusted
        );
        let other = key();
        assert_eq!(
            code(check_publish(
                &first,
                &group,
                &f,
                None,
                Some(other.public_key().as_ref())
            )),
            ErrorCode::HubRecordUntrusted
        );
        let mut changed = first.clone();
        changed.addresses.reverse();
        assert_eq!(
            code(check_publish(&changed, &group, &f, None, Some(&pk))),
            ErrorCode::HubRecordUntrusted
        );
        // Another installation, another CA, an address this hub does not serve on.
        let elsewhere = new_group_id().unwrap();
        assert_eq!(
            code(check_publish(&first, &elsewhere, &f, None, Some(&pk))),
            ErrorCode::HubRecordOtherGroup
        );
        let mut other_ca = f.clone();
        other_ca.ca_pem = crate::ca::Ca::generate("another")
            .unwrap()
            .cert_pem()
            .to_string();
        assert_eq!(
            code(check_publish(&first, &group, &other_ca, None, Some(&pk))),
            ErrorCode::HubRecordInvalid
        );
        let mut far = f.clone();
        far.addresses.push("attacker.example:7443".into());
        let bad = sign(&k, draft(&group, &far, None, 5).unwrap(), "browser-1");
        assert_eq!(
            code(check_publish(&bad, &group, &f, None, Some(&pk))),
            ErrorCode::HubRecordInvalid
        );
        // The next serial chains to the first; a replay of the first is stale; another record of the same pair is a conflict.
        let mut moved = f.clone();
        moved.addresses = vec!["192.168.1.21:7443".into()];
        let second = sign(
            &k,
            draft(&group, &moved, Some(&first), 9).unwrap(),
            "browser-1",
        );
        assert_eq!((second.epoch, second.serial), (1, 2));
        assert_eq!(second.previous_record_hash, record_hash(&first));
        assert_eq!(
            check_publish(&second, &group, &moved, Some(&first), Some(&pk)),
            Ok(Publish::New)
        );
        let stale = check_publish(&first, &group, &f, Some(&second), Some(&pk)).unwrap_err();
        assert_eq!(stale.code, ErrorCode::HubRecordStale);
        assert_eq!(stale.params.get("serial"), Some(&"2".into()));
        let mut twin = draft(&group, &f, Some(&first), 9).unwrap();
        twin.hub_name = "other name".into();
        let twin = sign(&k, twin, "browser-1");
        assert_eq!(
            code(check_publish(&twin, &group, &f, Some(&second), Some(&pk))),
            ErrorCode::HubRecordConflict
        );
        // A new epoch is a takeover (step 3); a broken chain; a first record that is not (1, 1).
        let mut takeover = draft(&group, &f, Some(&second), 9).unwrap();
        takeover.epoch = 2;
        takeover.serial = 1;
        let takeover = sign(&k, takeover, "browser-1");
        assert_eq!(
            code(check_publish(
                &takeover,
                &group,
                &f,
                Some(&second),
                Some(&pk)
            )),
            ErrorCode::HubRecordInvalid
        );
        let mut unchained = draft(&group, &f, Some(&second), 9).unwrap();
        unchained.previous_record_hash = record_hash(&first);
        let unchained = sign(&k, unchained, "browser-1");
        assert_eq!(
            code(check_publish(
                &unchained,
                &group,
                &f,
                Some(&second),
                Some(&pk)
            )),
            ErrorCode::HubRecordInvalid
        );
        let mut late = draft(&group, &f, None, 5).unwrap();
        late.serial = 4;
        let late = sign(&k, late, "browser-1");
        assert_eq!(
            code(check_publish(&late, &group, &f, None, Some(&pk))),
            ErrorCode::HubRecordInvalid
        );
        // Malformed: a PEM that does not hash to the fingerprint, a short signature, too many addresses, a control character.
        let mut pem = first.clone();
        pem.ca_cert_pem = other_ca.ca_pem.clone();
        assert_eq!(
            code(check_publish(&pem, &group, &f, None, Some(&pk))),
            ErrorCode::HubRecordInvalid
        );
        let mut short = first.clone();
        short.signature.truncate(10);
        assert_eq!(
            code(check_publish(&short, &group, &f, None, Some(&pk))),
            ErrorCode::HubRecordInvalid
        );
        let mut many = first.clone();
        many.addresses = (0..9).map(|i| format!("h{i}:1")).collect();
        assert_eq!(
            code(check_publish(&many, &group, &f, None, Some(&pk))),
            ErrorCode::HubRecordInvalid
        );
        let mut ctl = first.clone();
        ctl.hub_name = "a\u{1b}[2J".into();
        assert_eq!(
            code(check_publish(&ctl, &group, &f, None, Some(&pk))),
            ErrorCode::HubRecordInvalid
        );
    }

    /// t-5296: a hub that listens on loopback only drafts a record with no address (a record never carries a loopback one). Signed
    /// all the same (a window from before the change, or any owner client), it names nowhere to find the hub, so it is refused
    /// before the signature is looked at, as a record with an address this hub does not serve on is.
    #[test]
    fn a_record_with_no_address_is_never_published() {
        let mut loopback = facts();
        loopback.addresses.clear();
        let group = new_group_id().unwrap();
        let k = key();
        let pk = k.public_key().as_ref().to_vec();
        let empty = sign(&k, draft(&group, &loopback, None, 5).unwrap(), "browser-1");
        assert!(empty.addresses.is_empty());
        let refused = check_publish(&empty, &group, &loopback, None, Some(&pk)).unwrap_err();
        assert_eq!(refused.code, ErrorCode::HubRecordInvalid);
        assert_eq!(refused.to_string(), invalid("addresses").to_string());
        // The same hub on the network: its record is published.
        let f = facts();
        let lan = sign(&k, draft(&group, &f, None, 6).unwrap(), "browser-1");
        assert_eq!(
            check_publish(&lan, &group, &f, None, Some(&pk)),
            Ok(Publish::New)
        );
    }

    #[test]
    fn a_group_id_is_32_lowercase_hex_and_new_each_time() {
        let a = new_group_id().unwrap();
        assert!(is_group_id(&a));
        assert_ne!(a, new_group_id().unwrap());
        assert!(!is_group_id(&a.to_uppercase()));
        assert!(!is_group_id("short"));
    }

    /// ADR-0086 Amendment E: the record hash a vote names is SHA-256 of the takeover part's signed bytes, as the shared vectors say
    /// (`schema/fixtures/signing/hub-record-takeover-v1.json`).
    #[test]
    fn the_takeover_vectors_hashes_match() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/signing/hub-record-takeover-v1.json");
        let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let cases = doc["cases"].as_array().unwrap();
        assert!(!cases.is_empty());
        for c in cases {
            let s = |k: &str| c[k].as_str().unwrap().to_string();
            let r = HubRecord {
                group_id: s("group_id"),
                epoch: c["epoch"].as_u64().unwrap(),
                serial: c["serial"].as_u64().unwrap(),
                hub_name: s("hub_name"),
                addresses: c["addresses"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|a| a.as_str().unwrap().to_string())
                    .collect(),
                ca_fingerprint: s("ca_fingerprint"),
                previous_record_hash: s("previous_record_hash"),
                issued_at_ms: c["issued_at_ms"].as_u64().unwrap(),
                signer_device_id: s("signer_device_id"),
                takeover_hub_node_id: s("takeover_hub_node_id"),
                takeover_members: c["takeover_members"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|m| agora_protocol::v1::TakeoverMember {
                        node_id: m["node_id"].as_str().unwrap().to_string(),
                        candidate: m["candidate"].as_bool().unwrap(),
                    })
                    .collect(),
                auto_takeover_until_ms: c["auto_takeover_until_ms"].as_u64().unwrap(),
                ..Default::default()
            };
            assert_eq!(takeover_hash(&r), s("record_hash"), "{}", s("name"));
        }
    }

    const NOW: u64 = 1_800_000_000_000;
    const DAY: u64 = 86_400_000;

    fn member(node: &str, candidate: bool) -> agora_protocol::v1::TakeoverMember {
        agora_protocol::v1::TakeoverMember {
            node_id: node.into(),
            candidate,
        }
    }

    /// The record `r` with a takeover part for hub machine `hub_node`, signed twice by `k` as `device`.
    fn with_part(
        k: &EcdsaKeyPair,
        mut r: HubRecord,
        hub_node: &str,
        members: Vec<agora_protocol::v1::TakeoverMember>,
        until_ms: u64,
    ) -> HubRecord {
        r.takeover_hub_node_id = hub_node.into();
        r.takeover_members = members;
        r.auto_takeover_until_ms = until_ms;
        let mut r = sign(k, r, "browser-1");
        r.takeover_signature = k
            .sign(
                &ring::rand::SystemRandom::new(),
                &takeover_signed_message(&r),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        r
    }

    fn takeover_facts() -> TakeoverFacts {
        let able = MemberFacts {
            grant_in_force: true,
            stated: true,
            windows: false,
        };
        TakeoverFacts {
            hub_node: Some("node-blackview".into()),
            members: [
                ("node-gmktec".to_string(), able),
                ("node-mac".to_string(), able),
                (
                    "node-white".to_string(),
                    MemberFacts {
                        windows: true,
                        ..able
                    },
                ),
                (
                    "node-old".to_string(),
                    MemberFacts {
                        stated: false,
                        ..able
                    },
                ),
                (
                    "node-gone".to_string(),
                    MemberFacts {
                        grant_in_force: false,
                        ..able
                    },
                ),
            ]
            .into_iter()
            .collect(),
            now_ms: NOW,
        }
    }

    fn three() -> Vec<agora_protocol::v1::TakeoverMember> {
        vec![
            member("node-gmktec", true),
            member("node-mac", true),
            member("node-white", false),
        ]
    }

    /// ADR-0086 Amendment E: a part is in force only whole, signed by the record's signer and not ended; anything else reads as off,
    /// never as an error, and a stripped part only turns automatic takeover off.
    #[test]
    fn a_takeover_part_is_in_force_only_signed_whole_and_before_its_end() {
        let (f, group, k) = (facts(), new_group_id().unwrap(), key());
        let pk = k.public_key().as_ref().to_vec();
        let base = draft(&group, &f, None, NOW).unwrap();
        let r = with_part(&k, base.clone(), "node-blackview", three(), NOW + DAY);
        let part = takeover_in_force(&r, Some(&pk), NOW).unwrap();
        assert_eq!((part.machines(), part.majority()), (4, 3));
        assert_eq!(
            part.candidate_rank(&NodeId::new("node-mac")),
            Some(1),
            "the owner's order"
        );
        // Ended on this machine's clock, at the end itself too.
        assert!(takeover_in_force(&r, Some(&pk), NOW + DAY).is_none());
        // Stripped of its second signature, or checked against another key or no signer: off.
        let mut stripped = r.clone();
        stripped.takeover_signature.clear();
        assert!(takeover_in_force(&stripped, Some(&pk), NOW).is_none());
        assert!(takeover_in_force(&r, Some(key().public_key().as_ref()), NOW).is_none());
        assert!(takeover_in_force(&r, None, NOW).is_none());
        // A list changed after signing; one member; the hub listed; a machine twice.
        let mut changed = r.clone();
        changed.takeover_members[2].candidate = true;
        assert!(takeover_in_force(&changed, Some(&pk), NOW).is_none());
        for members in [
            vec![member("node-gmktec", true)],
            vec![member("node-gmktec", true), member("node-blackview", false)],
            vec![member("node-gmktec", true), member("node-gmktec", false)],
        ] {
            let r = with_part(&k, base.clone(), "node-blackview", members, NOW + DAY);
            assert!(takeover_in_force(&r, Some(&pk), NOW).is_none());
        }
        // No part at all.
        let plain = sign(&k, base, "browser-1");
        assert!(!has_takeover_part(&plain));
        assert!(takeover_part(&plain, Some(&pk)).is_none());
    }

    /// ADR-0086 Amendment E (S4): the lease counts a part only while it is in force and names this hub's own machine.
    #[test]
    fn the_lease_counts_a_part_in_force_that_names_this_hubs_machine() {
        let (f, group, k) = (facts(), new_group_id().unwrap(), key());
        let pk = k.public_key().as_ref().to_vec();
        let base = draft(&group, &f, None, NOW).unwrap();
        let r = with_part(&k, base.clone(), "node-blackview", three(), NOW + DAY);
        let part = lease_part(&r, Some("node-blackview"), Some(&pk), NOW).unwrap();
        assert_eq!(part.machines(), 4);
        // Another machine's part, a hub with no machine of its own (or an empty name): nothing to enforce.
        assert!(lease_part(&r, Some("node-mac"), Some(&pk), NOW).is_none());
        assert!(lease_part(&r, None, Some(&pk), NOW).is_none());
        assert!(lease_part(&r, Some(""), Some(&pk), NOW).is_none());
        // Ended, or its signer revoked (no key): off, so the hub serves again.
        assert!(lease_part(&r, Some("node-blackview"), Some(&pk), NOW + DAY).is_none());
        assert!(lease_part(&r, Some("node-blackview"), None, NOW).is_none());
        // No part.
        let plain = sign(&k, base, "browser-1");
        assert!(lease_part(&plain, Some("node-blackview"), Some(&pk), NOW).is_none());
    }

    /// ADR-0086 Amendment E: the hub takes a part only for its own machine, listing machines that may be listed (a standby grant in
    /// force, the capability stated, Windows only as a voter), with an end ahead and the second signature; each refusal names its field.
    #[test]
    fn the_hub_takes_a_takeover_part_only_for_machines_that_may_be_listed() {
        let (f, group, k) = (facts(), new_group_id().unwrap(), key());
        let pk = k.public_key().as_ref().to_vec();
        let base = draft(&group, &f, None, NOW).unwrap();
        let t = takeover_facts();
        let publish = |r: &HubRecord, t: &TakeoverFacts| {
            check_publish_with_takeover(r, &group, &f, None, Some(&pk), t)
        };
        let field = |r: Result<Publish, Error>| {
            let e = r.unwrap_err();
            assert_eq!(e.code, ErrorCode::HubRecordInvalid);
            match e.params.get("field") {
                Some(agora_protocol::error::ParamValue::Str(f)) => f.clone(),
                other => format!("{other:?}"),
            }
        };
        let good = with_part(&k, base.clone(), "node-blackview", three(), NOW + DAY);
        assert_eq!(publish(&good, &t), Ok(Publish::New));
        // Without a machine of its own (and through check_publish, which knows none) the hub takes no part.
        assert_eq!(
            field(publish(&good, &TakeoverFacts::default())),
            "takeover_hub_node_id"
        );
        assert_eq!(
            field(check_publish(&good, &group, &f, None, Some(&pk))),
            "takeover_hub_node_id"
        );
        let other_hub = with_part(&k, base.clone(), "node-mac", three(), NOW + DAY);
        assert_eq!(field(publish(&other_hub, &t)), "takeover_hub_node_id");
        // Members: Windows as a candidate; a machine whose standby did not state the capability (since this hub started); one without a
        // grant in force, one the hub does not know, the hub itself, one twice, only one, too many, none that may take over.
        let windows_candidate = vec![member("node-gmktec", true), member("node-white", true)];
        let too_many: Vec<_> = (0..=MAX_TAKEOVER_MEMBERS)
            .map(|i| member(&format!("node-{i}"), i == 0))
            .collect();
        let mut many = t.clone();
        for m in &too_many {
            many.members
                .insert(m.node_id.clone(), t.members["node-mac"]);
        }
        let r = with_part(
            &k,
            base.clone(),
            "node-blackview",
            windows_candidate,
            NOW + DAY,
        );
        assert_eq!(field(publish(&r, &t)), "takeover_member_windows");
        let unstated = vec![member("node-gmktec", true), member("node-old", false)];
        let r = with_part(&k, base.clone(), "node-blackview", unstated, NOW + DAY);
        assert_eq!(field(publish(&r, &t)), "takeover_member_standby");
        for (members, facts) in [
            (
                vec![member("node-gmktec", true), member("node-gone", false)],
                &t,
            ),
            (
                vec![member("node-gmktec", true), member("node-nobody", false)],
                &t,
            ),
            (
                vec![member("node-gmktec", true), member("node-blackview", false)],
                &t,
            ),
            (
                vec![member("node-gmktec", true), member("node-gmktec", false)],
                &t,
            ),
            (vec![member("node-gmktec", true)], &t),
            (too_many, &many),
            (
                vec![member("node-gmktec", false), member("node-mac", false)],
                &t,
            ),
        ] {
            let r = with_part(
                &k,
                base.clone(),
                "node-blackview",
                members.clone(),
                NOW + DAY,
            );
            assert_eq!(field(publish(&r, facts)), "takeover_members", "{members:?}");
        }
        // Windows as a voter is fine.
        let windows_voter = vec![member("node-gmktec", true), member("node-white", false)];
        let r = with_part(&k, base.clone(), "node-blackview", windows_voter, NOW + DAY);
        assert_eq!(publish(&r, &t), Ok(Publish::New));
        // A second signature over other bytes or missing.
        // An end not ahead, or more than 90 days ahead (90 days itself is taken).
        let ended = with_part(&k, base.clone(), "node-blackview", three(), NOW);
        assert_eq!(field(publish(&ended, &t)), "auto_takeover_until_ms");
        let far = NOW + MAX_TAKEOVER_AHEAD_MS;
        let longest = with_part(&k, base.clone(), "node-blackview", three(), far);
        assert_eq!(publish(&longest, &t), Ok(Publish::New));
        let too_far = with_part(&k, base.clone(), "node-blackview", three(), far + 1);
        assert_eq!(field(publish(&too_far, &t)), "auto_takeover_until_ms");
        let mut forged = good.clone();
        forged.takeover_signature = key()
            .sign(
                &ring::rand::SystemRandom::new(),
                &takeover_signed_message(&good),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        assert_eq!(field(publish(&forged, &t)), "takeover_signature");
        let mut unsigned = good.clone();
        unsigned.takeover_signature.clear();
        assert_eq!(field(publish(&unsigned, &t)), "takeover_signature");
    }

    /// ADR-0086 Amendment E: one serial with another takeover part is a conflict, never kept silently; a part that has not ended is
    /// carried into the next draft (without its signature), an ended one is not.
    #[test]
    fn a_takeover_part_changes_only_with_a_new_serial_and_is_carried_into_the_draft() {
        let (f, group, k) = (facts(), new_group_id().unwrap(), key());
        let pk = k.public_key().as_ref().to_vec();
        let t = takeover_facts();
        let base = draft(&group, &f, None, NOW).unwrap();
        let plain = sign(&k, base.clone(), "browser-1");
        let part = with_part(&k, base.clone(), "node-blackview", three(), NOW + DAY);
        let publish = |r: &HubRecord, current: &HubRecord| {
            check_publish_with_takeover(r, &group, &f, Some(current), Some(&pk), &t)
        };
        assert_eq!(publish(&part, &part), Ok(Publish::Same));
        let other_end = with_part(&k, base.clone(), "node-blackview", three(), NOW + 2 * DAY);
        for (r, current) in [(&part, &plain), (&other_end, &part)] {
            assert_eq!(
                publish(r, current).unwrap_err().code,
                ErrorCode::HubRecordConflict
            );
        }
        // Carried into the next serial's draft, to be signed again.
        let next = draft(&group, &f, Some(&part), NOW + 1).unwrap();
        assert_eq!(next.serial, 2);
        assert_eq!(
            (
                next.takeover_members.clone(),
                next.auto_takeover_until_ms,
                next.takeover_hub_node_id.as_str()
            ),
            (three(), NOW + DAY, "node-blackview")
        );
        assert!(next.takeover_signature.is_empty());
        assert!(
            takeover_in_force(&next, Some(&pk), NOW + 1).is_none(),
            "unsigned until the owner signs it"
        );
        let resigned = with_part(&k, next, "node-blackview", three(), NOW + DAY);
        assert_eq!(publish(&resigned, &part), Ok(Publish::New));
        // An ended part is not carried; turning it off is a new serial without one.
        let after = draft(&group, &f, Some(&part), NOW + DAY).unwrap();
        assert!(!has_takeover_part(&after));
        let off = sign(
            &k,
            draft(&group, &f, Some(&part), NOW + 1)
                .map(|mut d| {
                    d.takeover_members.clear();
                    d.auto_takeover_until_ms = 0;
                    d.takeover_hub_node_id.clear();
                    d
                })
                .unwrap(),
            "browser-1",
        );
        assert_eq!(publish(&off, &part), Ok(Publish::New));
    }
}
