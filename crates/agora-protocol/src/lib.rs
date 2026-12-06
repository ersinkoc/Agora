//! Generated protocol types (from schema/), codecs, handshake and capability negotiation. See docs/specs/protocol.md.

/// Serialized `FileDescriptorSet` of the schema, for reflection (golden fixtures, debug JSON).
pub const FILE_DESCRIPTOR_SET: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/agora_descriptor.bin"));

pub mod agent_install;
pub mod bound_prompt;
pub mod dial;
pub mod error;
pub mod frame;
pub mod gated_events;
pub mod github_action;
pub mod handshake;
pub mod hub_record;
pub mod jsonrpc;
pub mod local_review;
pub mod node_update;
pub mod quota_share;
pub mod release;
pub mod share;
pub mod sign_in;
#[cfg(feature = "sshsig")]
pub mod sshsig;
pub mod standby_grant;
pub mod team_grant;
#[cfg(feature = "ws")]
pub mod ws;

pub use error::{Error, ErrorCode, ParamValue};
pub use frame::{Decoder, Frame};

/// ADR-0124: maximum number of retained runs in a node's startup announcement.
pub const MAX_RETAINED_AGENT_RUNS: usize = 1024;
/// ADR-0124: maximum byte length of a retained run's node-local agent ID.
pub const MAX_RETAINED_AGENT_ID_BYTES: usize = 256;

/// ADR-0157 Amendment A: the most folders `NodeOnline.missing_projects` lists, and the longest one, in bytes.
pub const MAX_MISSING_PROJECTS: usize = 64;
pub const MAX_MISSING_PROJECT_BYTES: usize = 4096;

/// ADR-0157 Amendment A: a machine's missing project folders as a peer keeps them: the first [`MAX_MISSING_PROJECTS`] in order, of
/// which an empty one or one longer than [`MAX_MISSING_PROJECT_BYTES`] is dropped.
pub fn missing_projects_kept<S: AsRef<str>>(folders: &[S]) -> Vec<String> {
    folders
        .iter()
        .take(MAX_MISSING_PROJECTS)
        .map(AsRef::as_ref)
        .filter(|f| !f.is_empty() && f.len() <= MAX_MISSING_PROJECT_BYTES)
        .map(str::to_string)
        .collect()
}

/// ADR-0074: the longest `MeshPost.message_id`, `reply_to` or `reply_to_node` the hub forwards (a node id is at most 64 bytes too).
pub const MAX_MESH_MESSAGE_ID_BYTES: usize = 64;

/// Messages of protocol generation 1, generated from `schema/agora/v1/*.proto`.
#[allow(clippy::all, clippy::pedantic, missing_docs)]
pub mod v1 {
    include!(concat!(env!("OUT_DIR"), "/agora.v1.rs"));
}

#[cfg(test)]
mod tests {
    use super::v1::{Ping, Pong};
    use prost::Message;

    #[test]
    fn ping_round_trips() {
        let ping = Ping { nonce: 42 };
        let bytes = ping.encode_to_vec();
        assert_eq!(Ping::decode(bytes.as_slice()).map(|p| p.nonce), Ok(42));
    }

    #[test]
    fn ping_and_pong_share_wire_layout() {
        // Field 1, varint 42: the numbers in the schema are the compatibility contract.
        assert_eq!(Ping { nonce: 42 }.encode_to_vec(), vec![0x08, 42]);
        assert_eq!(Pong { nonce: 42 }.encode_to_vec(), vec![0x08, 42]);
    }
}
