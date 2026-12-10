//! ADR-0086 step 2 (M3.9): the bytes an owner's device signs for a hub record (`agora-hub-record-v1`). One place for the hub and the
//! node; the window builds the same bytes (vectors: `schema/fixtures/signing/hub-record-v1.json`). Pure: no hashing, no I/O; the
//! record's hash is SHA-256 of these bytes, taken by whoever has a hash at hand.

use crate::v1::{HubRecord, TakeoverVote, TakeoverVoteRequest};

/// The longest address list a record may carry.
pub const MAX_ADDRESSES: usize = 8;

/// `F(x)`: the decimal byte length of `x`, `:`, then `x`.
fn field(out: &mut Vec<u8>, x: &[u8]) {
    out.extend_from_slice(x.len().to_string().as_bytes());
    out.push(b':');
    out.extend_from_slice(x);
}

/// The signed bytes of a `HubRecord`: `agora-hub-record-v1`, one NUL byte, then `F(group_id) F(epoch) F(serial) F(hub_name)
/// F(count of addresses)`, `F(address)` for each in order, then `F(ca_fingerprint) F(previous_record_hash) F(issued_at_ms)
/// F(signer_device_id)`; numbers as canonical decimals. The CA certificate's PEM is not signed as text (its fingerprint is), and the
/// signature itself is not part of them.
pub fn signed_message(r: &HubRecord) -> Vec<u8> {
    let mut out = b"agora-hub-record-v1\0".to_vec();
    field(&mut out, r.group_id.as_bytes());
    field(&mut out, r.epoch.to_string().as_bytes());
    field(&mut out, r.serial.to_string().as_bytes());
    field(&mut out, r.hub_name.as_bytes());
    field(&mut out, r.addresses.len().to_string().as_bytes());
    for a in &r.addresses {
        field(&mut out, a.as_bytes());
    }
    field(&mut out, r.ca_fingerprint.as_bytes());
    field(&mut out, r.previous_record_hash.as_bytes());
    field(&mut out, r.issued_at_ms.to_string().as_bytes());
    field(&mut out, r.signer_device_id.as_bytes());
    out
}

/// ADR-0086 Amendment E: the bytes the owner's device signs a second time for a record's takeover part (`takeover_signature`):
/// `agora-hub-record-takeover-v1`, one NUL byte, then `F(signed_message(r))` (the v1 bytes as one field), `F(takeover_hub_node_id)`,
/// `F(count of members)`, `F(node_id) F(1 or 0)` for each member in order (1: candidate), then `F(auto_takeover_until_ms)`; numbers as
/// canonical decimals (vectors: `schema/fixtures/signing/hub-record-takeover-v1.json`). The hash a vote names (`record_hash`) is
/// SHA-256 of these bytes, so two records of one serial with another list or end never share it.
pub fn takeover_signed_message(r: &HubRecord) -> Vec<u8> {
    let mut out = b"agora-hub-record-takeover-v1\0".to_vec();
    field(&mut out, &signed_message(r));
    field(&mut out, r.takeover_hub_node_id.as_bytes());
    field(&mut out, r.takeover_members.len().to_string().as_bytes());
    for m in &r.takeover_members {
        field(&mut out, m.node_id.as_bytes());
        field(&mut out, if m.candidate { b"1" } else { b"0" });
    }
    field(&mut out, r.auto_takeover_until_ms.to_string().as_bytes());
    out
}

/// ADR-0086 Amendment E: the bytes a candidate signs with its node certificate's key for a `TakeoverVoteRequest`:
/// `agora-takeover-vote-request-v1`, one NUL byte, then `F(group_id) F(epoch) F(candidate_node_id) F(nonce as 32 lowercase hex)
/// F(record_hash)` (vectors: `schema/fixtures/signing/takeover-vote-request-v1.json`). The group and the nonce are not in the body: the
/// group is known to both sides, the nonce is the datagram's.
pub fn vote_request_signed_message(
    group_id: &str,
    nonce: &[u8; NONCE_LEN],
    q: &TakeoverVoteRequest,
) -> Vec<u8> {
    let mut out = b"agora-takeover-vote-request-v1\0".to_vec();
    field(&mut out, group_id.as_bytes());
    field(&mut out, q.epoch.to_string().as_bytes());
    field(&mut out, q.candidate_node_id.as_bytes());
    field(&mut out, hex(nonce).as_bytes());
    field(&mut out, q.record_hash.as_bytes());
    out
}

/// ADR-0086 Amendment E: the bytes a member signs with its node certificate's key for a `TakeoverVote`: `agora-takeover-vote-v1`, one
/// NUL byte, then `F(group_id) F(epoch) F(candidate_node_id) F(voter_node_id) F(granted as 1 or 0) F(refusal) F(nonce as 32 lowercase
/// hex) F(record_hash)` (vectors: `schema/fixtures/signing/takeover-vote-v1.json`). The nonce is the request's, which the vote echoes;
/// `None` when the vote's `nonce` is not [`NONCE_LEN`] bytes, so such a vote never verifies. The record hash is the request's.
pub fn vote_signed_message(group_id: &str, record_hash: &str, v: &TakeoverVote) -> Option<Vec<u8>> {
    let nonce: &[u8; NONCE_LEN] = v.nonce.as_slice().try_into().ok()?;
    let mut out = b"agora-takeover-vote-v1\0".to_vec();
    field(&mut out, group_id.as_bytes());
    field(&mut out, v.epoch.to_string().as_bytes());
    field(&mut out, v.candidate_node_id.as_bytes());
    field(&mut out, v.voter_node_id.as_bytes());
    field(&mut out, if v.granted { b"1" } else { b"0" });
    field(&mut out, v.refusal.as_bytes());
    field(&mut out, hex(nonce).as_bytes());
    field(&mut out, record_hash.as_bytes());
    Some(out)
}

/// Whether `(epoch, serial)` of `next` comes after `current`'s: the only order between records (never their times).
pub fn is_newer(next: &HubRecord, current: &HubRecord) -> bool {
    (next.epoch, next.serial) > (current.epoch, current.serial)
}

/// ADR-0086 step 3 (M3.9): the first bytes of an `AGORA-FIND1` request (`docs/specs/pairing.md`).
pub const FIND_PREFIX: &[u8] = b"AGORA-FIND1";
/// An `AGORA-FIND1` request is padded to this many bytes; a reply is never larger.
pub const FIND_REQUEST_LEN: usize = 512;
/// The random nonce of a find request or a record fetch, and the HMAC-SHA256 tag over it.
pub const NONCE_LEN: usize = 16;
pub const TAG_LEN: usize = 32;
/// The path prefix of the gated record fetch: `<prefix><nonce hex>/<tag hex>`.
pub const RECORD_PATH: &str = "/.well-known/agora/hub-record/";

/// The HMAC key of a group: the 16 bytes its id's 32 lowercase hex digits encode; `None` for anything else.
pub fn group_key(group_id: &str) -> Option<[u8; 16]> {
    let b = group_id.as_bytes();
    if b.len() != 32 || !b.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, o) in out.iter_mut().enumerate() {
        *o = (nibble(b[2 * i])? << 4) | nibble(b[2 * i + 1])?;
    }
    Some(out)
}

fn nibble(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    }
}

/// What a find request's tag is the HMAC-SHA256 of, under the group key: `agora-find1` and the nonce.
pub fn find_tag_message(nonce: &[u8; NONCE_LEN]) -> Vec<u8> {
    [b"agora-find1".as_slice(), nonce].concat()
}

/// What a record fetch's tag is the HMAC-SHA256 of, under the group key: `agora-record` and the nonce.
pub fn record_tag_message(nonce: &[u8; NONCE_LEN]) -> Vec<u8> {
    [b"agora-record".as_slice(), nonce].concat()
}

/// An `AGORA-FIND1` request: the prefix, the nonce, the tag, then zero bytes to [`FIND_REQUEST_LEN`].
pub fn find_request(nonce: &[u8; NONCE_LEN], tag: &[u8; TAG_LEN]) -> Vec<u8> {
    let mut out = [FIND_PREFIX, nonce, tag].concat();
    out.resize(FIND_REQUEST_LEN, 0);
    out
}

/// The nonce and tag of an `AGORA-FIND1` request, or `None` when it is not one: another prefix, or shorter than [`FIND_REQUEST_LEN`].
pub fn parse_find_request(b: &[u8]) -> Option<([u8; NONCE_LEN], [u8; TAG_LEN])> {
    if b.len() < FIND_REQUEST_LEN || !b.starts_with(FIND_PREFIX) {
        return None;
    }
    let rest = &b[FIND_PREFIX.len()..];
    Some((
        rest.get(..NONCE_LEN)?.try_into().ok()?,
        rest.get(NONCE_LEN..NONCE_LEN + TAG_LEN)?.try_into().ok()?,
    ))
}

/// ADR-0086 Amendment E: the first bytes of an `AGORA-VOTE1` request and of its answer (`docs/specs/pairing.md`).
pub const VOTE_PREFIX: &[u8] = b"AGORA-VOTE1";
pub const VOTE_ANSWER_PREFIX: &[u8] = b"AGORA-VOTE1A";
/// An `AGORA-VOTE1` request is padded to this many bytes; an answer is never larger.
pub const VOTE_REQUEST_LEN: usize = 1200;
/// The prefix, the nonce, the tag and the 2-byte body length before a request's body.
const VOTE_REQUEST_HEAD: usize = 11 + NONCE_LEN + TAG_LEN + 2;
/// The longest `TakeoverVoteRequest` body a request carries.
pub const VOTE_REQUEST_MAX_BODY: usize = VOTE_REQUEST_LEN - VOTE_REQUEST_HEAD;
/// The longest `TakeoverVote` body an answer carries: the answer is the 12-byte prefix, a 2-byte length and the body.
pub const VOTE_ANSWER_MAX_BODY: usize = VOTE_REQUEST_LEN - 12 - 2;

/// What a vote request's tag is the HMAC-SHA256 of, under the group key: `AGORA-VOTE1`, the nonce, the body's length (2 bytes, big
/// endian) and the body. `None` when the body is longer than [`VOTE_REQUEST_MAX_BODY`].
pub fn vote_tag_message(nonce: &[u8; NONCE_LEN], body: &[u8]) -> Option<Vec<u8>> {
    if body.len() > VOTE_REQUEST_MAX_BODY {
        return None;
    }
    let len = u16::try_from(body.len()).ok()?.to_be_bytes();
    Some([VOTE_PREFIX, nonce, &len, body].concat())
}

/// An `AGORA-VOTE1` request: the prefix, the nonce, the tag, the body's length (2 bytes, big endian), the `TakeoverVoteRequest` body,
/// then zero bytes to [`VOTE_REQUEST_LEN`]. `None` when the body is longer than [`VOTE_REQUEST_MAX_BODY`].
pub fn vote_request(nonce: &[u8; NONCE_LEN], tag: &[u8; TAG_LEN], body: &[u8]) -> Option<Vec<u8>> {
    if body.len() > VOTE_REQUEST_MAX_BODY {
        return None;
    }
    let len = u16::try_from(body.len()).ok()?.to_be_bytes();
    let mut out = [VOTE_PREFIX, nonce, tag, &len, body].concat();
    out.resize(VOTE_REQUEST_LEN, 0);
    Some(out)
}

/// The nonce, the tag and the body of an `AGORA-VOTE1` request, or `None` when it is not one: another prefix (an answer's included),
/// another length than [`VOTE_REQUEST_LEN`], or a body length past the end.
pub fn parse_vote_request(b: &[u8]) -> Option<([u8; NONCE_LEN], [u8; TAG_LEN], &[u8])> {
    if b.len() != VOTE_REQUEST_LEN
        || !b.starts_with(VOTE_PREFIX)
        || b.starts_with(VOTE_ANSWER_PREFIX)
    {
        return None;
    }
    let rest = &b[VOTE_PREFIX.len()..];
    let nonce = rest.get(..NONCE_LEN)?.try_into().ok()?;
    let tag = rest.get(NONCE_LEN..NONCE_LEN + TAG_LEN)?.try_into().ok()?;
    let len = rest.get(NONCE_LEN + TAG_LEN..NONCE_LEN + TAG_LEN + 2)?;
    let len = usize::from(u16::from_be_bytes([len[0], len[1]]));
    let body = rest.get(NONCE_LEN + TAG_LEN + 2..)?.get(..len)?;
    Some((nonce, tag, body))
}

/// An `AGORA-VOTE1` answer: the 12-byte prefix, the body's length (2 bytes, big endian) and the `TakeoverVote` body. `None` when it
/// would be larger than the request ([`VOTE_ANSWER_MAX_BODY`]): such an answer is not sent.
pub fn vote_answer(body: &[u8]) -> Option<Vec<u8>> {
    if body.len() > VOTE_ANSWER_MAX_BODY {
        return None;
    }
    let len = u16::try_from(body.len()).ok()?.to_be_bytes();
    Some([VOTE_ANSWER_PREFIX, &len, body].concat())
}

/// The body of an `AGORA-VOTE1` answer, or `None` when it is not one: another prefix, larger than [`VOTE_REQUEST_LEN`], or a length
/// that is not the rest of the datagram.
pub fn parse_vote_answer(b: &[u8]) -> Option<&[u8]> {
    if b.len() > VOTE_REQUEST_LEN || !b.starts_with(VOTE_ANSWER_PREFIX) {
        return None;
    }
    let rest = &b[VOTE_ANSWER_PREFIX.len()..];
    let len = rest.get(..2)?;
    let len = usize::from(u16::from_be_bytes([len[0], len[1]]));
    let body = &rest[2..];
    (body.len() == len).then_some(body)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The gated record fetch's path: [`RECORD_PATH`], the nonce and the tag in lowercase hex.
pub fn record_path(nonce: &[u8; NONCE_LEN], tag: &[u8; TAG_LEN]) -> String {
    format!("{RECORD_PATH}{}/{}", hex(nonce), hex(tag))
}

/// The nonce and tag of a record fetch's path, or `None` for any other path (another prefix, upper case, a wrong length, more parts).
pub fn parse_record_path(path: &str) -> Option<([u8; NONCE_LEN], [u8; TAG_LEN])> {
    let (nonce, tag) = path.strip_prefix(RECORD_PATH)?.split_once('/')?;
    Some((unhex(nonce)?, unhex(tag)?))
}

fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    let b = s.as_bytes();
    if b.len() != 2 * N {
        return None;
    }
    let mut out = [0u8; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = (nibble(b[2 * i])? << 4) | nibble(b[2 * i + 1])?;
    }
    Some(out)
}
