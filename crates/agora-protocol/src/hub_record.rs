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
