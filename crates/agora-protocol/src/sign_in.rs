//! ADR-0092 decision 4, option A (t-606): the bytes of a sign-in method as the node announced it (`agora-agent-sign-in-method-v1`,
//! hashed by the caller with SHA-256) and of the person's signed choice (`agora-agent-sign-in-v1`). One place for the node; the web
//! window builds the same bytes (vectors: `schema/fixtures/signing/agent-sign-in-v1.json`). Pure: no hashing, no I/O.

use crate::v1::SignInMethod;

/// `F(x)`: the decimal byte length of `x`, `:`, then `x`.
fn field(out: &mut Vec<u8>, x: &[u8]) {
    out.extend_from_slice(x.len().to_string().as_bytes());
    out.push(b':');
    out.extend_from_slice(x);
}

/// The bytes a method's hash is taken over: `agora-agent-sign-in-method-v1`, one NUL byte, then `F(id) F(name) F(description) F(kind)`
/// (the enum by its number), `F(count of args)` and each `F(arg)`, `F(count of env names)` and each `F(name)`. Env values are never in
/// it: they stay on the node.
pub fn method_bytes(m: &SignInMethod) -> Vec<u8> {
    let mut out = b"agora-agent-sign-in-method-v1\0".to_vec();
    for x in [&m.id, &m.name, &m.description] {
        field(&mut out, x.as_bytes());
    }
    field(&mut out, m.kind.to_string().as_bytes());
    for list in [&m.args, &m.env_names] {
        field(&mut out, list.len().to_string().as_bytes());
        for x in list {
            field(&mut out, x.as_bytes());
        }
    }
    out
}

/// The signed bytes of an `AgentSignIn`: `agora-agent-sign-in-v1`, one NUL byte, then `F(node_id) F(agent_id) F(method_id)
/// F(hex(method_hash)) F(nonce) F(expires_at_ms)`, the hash in lowercase hex.
pub fn signed_message(
    node_id: &str,
    agent_id: &str,
    method_id: &str,
    method_hash: &[u8],
    nonce: &str,
    expires_at_ms: u64,
) -> Vec<u8> {
    let hash: String = method_hash.iter().map(|b| format!("{b:02x}")).collect();
    let mut out = b"agora-agent-sign-in-v1\0".to_vec();
    for x in [
        node_id,
        agent_id,
        method_id,
        &hash,
        nonce,
        &expires_at_ms.to_string(),
    ] {
        field(&mut out, x.as_bytes());
    }
    out
}
