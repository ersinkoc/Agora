//! ADR-0067 Amendment B: the bytes a person's device signs to turn the public name of a proxy in front of the hub on or off
//! (`agora-remote-proxy-v1`). One place for the node; the window builds the same bytes (vectors:
//! `schema/fixtures/signing/remote-proxy-v1.json`). Pure: no hashing, no I/O.

use crate::signing::field;

/// The word the signature carries for an operation (`proxy-on`, `proxy-off`), `None` for `REMOTE_PROXY_OP_UNSPECIFIED` or a number this
/// build does not know.
pub fn operation_word(operation: i32) -> Option<&'static str> {
    match crate::v1::RemoteProxyOp::try_from(operation).ok()? {
        crate::v1::RemoteProxyOp::On => Some("proxy-on"),
        crate::v1::RemoteProxyOp::Off => Some("proxy-off"),
        crate::v1::RemoteProxyOp::Unspecified => None,
    }
}

/// What a `RemoteProxy` asks for. The node fills in its own id, so a request for one machine never acts on another.
#[derive(Debug, Clone, Copy)]
pub struct ProxyRequest<'a> {
    pub node_id: &'a str,
    pub signer_device_id: &'a str,
    /// [`operation_word`].
    pub operation: &'a str,
    pub header: &'a str,
    pub host: &'a str,
    pub expires_at_ms: u64,
    /// The 16 bytes as 32 lowercase hex characters.
    pub nonce: &'a str,
}

/// The signed bytes: `agora-remote-proxy-v1`, one NUL byte, then `F(node_id) F(signer_device_id) F(operation) F(header) F(host)
/// F(expires_at_ms) F(nonce)`, the end time as a canonical decimal.
pub fn signed_message(r: &ProxyRequest<'_>) -> Vec<u8> {
    let mut out = b"agora-remote-proxy-v1\0".to_vec();
    for x in [
        r.node_id,
        r.signer_device_id,
        r.operation,
        r.header,
        r.host,
        &r.expires_at_ms.to_string(),
        r.nonce,
    ] {
        field(&mut out, x.as_bytes());
    }
    out
}
