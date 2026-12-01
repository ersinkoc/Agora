//! ADR-0019 Amendment A (t-601): the bytes a person's device signs to update a node from the hub (`agora-node-update-v1`). One place for
//! the node; the window builds the same bytes (vectors: `schema/fixtures/signing/node-update-v1.json`). Pure: no hashing, no I/O.

/// `F(x)`: the decimal byte length of `x`, `:`, then `x`.
fn field(out: &mut Vec<u8>, x: &[u8]) {
    out.extend_from_slice(x.len().to_string().as_bytes());
    out.push(b':');
    out.extend_from_slice(x);
}

/// The signed bytes of a `NodeUpdate`: `agora-node-update-v1`, one NUL byte, then `F(node_id) F(version) F(channel) F(target)
/// F(manifest_sha256) F(binary_sha256) F(expires_at_ms) F(nonce)`, the hashes as the message carries them (64 lowercase hex), the expiry
/// as a canonical decimal.
#[allow(clippy::too_many_arguments)] // the fields the signature binds, each on its own
pub fn signed_message(
    node_id: &str,
    version: &str,
    channel: &str,
    target: &str,
    manifest_sha256: &str,
    binary_sha256: &str,
    expires_at_ms: u64,
    nonce: &str,
) -> Vec<u8> {
    let mut out = b"agora-node-update-v1\0".to_vec();
    for x in [
        node_id,
        version,
        channel,
        target,
        manifest_sha256,
        binary_sha256,
        &expires_at_ms.to_string(),
        nonce,
    ] {
        field(&mut out, x.as_bytes());
    }
    out
}
