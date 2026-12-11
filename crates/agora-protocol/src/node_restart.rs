//! ADR-0019 Amendment D (t-6172): the bytes a person's device signs to restart a machine's Agora without an update
//! (`agora-node-restart-v1`). One place for the node; the window builds the same bytes (vectors:
//! `schema/fixtures/signing/node-restart-v1.json`). Pure: no hashing, no I/O.

use crate::signing::field;

/// The signed bytes of a `NodeRestart`: `agora-node-restart-v1`, one NUL byte, then `F(node_id) F(expires_at_ms) F(nonce)`, the expiry
/// as a canonical decimal. The node fills in its own id, so a decision for one machine never restarts another.
pub fn signed_message(node_id: &str, expires_at_ms: u64, nonce: &str) -> Vec<u8> {
    let mut out = b"agora-node-restart-v1\0".to_vec();
    for x in [node_id, &expires_at_ms.to_string(), nonce] {
        field(&mut out, x.as_bytes());
    }
    out
}
