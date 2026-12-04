//! ADR-0086 Amendment B (t-947): the bytes an owner's device signs for a standby grant or its withdrawal (`agora-standby-grant-v1`). One
//! place for the hub, the command line and later the standby; the window builds the same bytes (vectors:
//! `schema/fixtures/standby-grant/signing-v1.json`). Pure: no hashing, no I/O.

use crate::v1::StandbyGrant;

/// `F(x)`: the decimal byte length of `x`, `:`, then `x`.
fn field(out: &mut Vec<u8>, x: &[u8]) {
    out.extend_from_slice(x.len().to_string().as_bytes());
    out.push(b':');
    out.extend_from_slice(x);
}

/// The signed bytes of a `StandbyGrant`: `agora-standby-grant-v1`, one NUL byte, then `F(group_id) F(node_id) F(allowed) F(serial)
/// F(issued_at_ms) F(signer_device_id)`, with `allowed` as `1` or `0` and numbers as canonical decimals. The signature itself is not part
/// of them.
pub fn signed_message(g: &StandbyGrant) -> Vec<u8> {
    let mut out = b"agora-standby-grant-v1\0".to_vec();
    field(&mut out, g.group_id.as_bytes());
    field(&mut out, g.node_id.as_bytes());
    field(&mut out, if g.allowed { b"1" } else { b"0" });
    field(&mut out, g.serial.to_string().as_bytes());
    field(&mut out, g.issued_at_ms.to_string().as_bytes());
    field(&mut out, g.signer_device_id.as_bytes());
    out
}
