//! ADR-0086 step 2 (M3.9): the bytes an owner's device signs for a hub record (`agora-hub-record-v1`). One place for the hub and the
//! node; the window builds the same bytes (vectors: `schema/fixtures/signing/hub-record-v1.json`). Pure: no hashing, no I/O; the
//! record's hash is SHA-256 of these bytes, taken by whoever has a hash at hand.

use crate::v1::HubRecord;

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
