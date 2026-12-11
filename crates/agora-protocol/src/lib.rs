//! Generated protocol types (from schema/), codecs, handshake and capability negotiation. See docs/specs/protocol.md.

/// Serialized `FileDescriptorSet` of the schema, for reflection (golden fixtures, debug JSON).
pub const FILE_DESCRIPTOR_SET: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/agora_descriptor.bin"));

pub mod agent_install;
pub mod agent_self_update;
pub mod bound_prompt;
pub mod clipboard;
pub mod dial;
pub mod error;
pub mod flow;
pub mod frame;
pub mod gated_events;
pub mod github_action;
pub mod github_connect;
pub mod handshake;
pub mod hub_record;
pub mod jsonrpc;
pub mod local_review;
pub mod node_restart;
pub mod node_update;
pub mod quota_share;
pub mod release;
pub mod repo_clone;
pub mod share;
pub mod sign_in;
pub mod signing;
#[cfg(feature = "sshsig")]
pub mod sshsig;
pub mod standby_grant;
pub mod start_grant;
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

/// ADR-0147 Amendment B: the most keys an `AgentUnreadChanged` carries (`keys`), and so the most an agent's snapshot keeps.
pub const MAX_UNREAD_KEYS: usize = 64;

/// ADR-0147 Amendment B: an agent's unread keys as a peer keeps them: the first [`MAX_UNREAD_KEYS`] in order, and no more than `count`
/// (an agent has no more keys than unread items), so a window's count never goes below what the agents' counts say.
pub fn unread_keys_kept(count: u32, keys: &[u64]) -> Vec<u64> {
    let most = usize::try_from(count).map_or(MAX_UNREAD_KEYS, |c| c.min(MAX_UNREAD_KEYS));
    keys.iter().take(most).copied().collect()
}

/// ADR-0147 Amendment B: whether `id` is a channel post's id as the hub writes it (`MeshPost.post_id`): 32 lowercase hex characters.
pub fn is_post_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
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

    /// ADR-0147 Amendment B: at most 64 keys and never more than the count, in the order sent.
    #[test]
    fn unread_keys_are_kept_up_to_the_count_and_sixty_four() {
        let keys: Vec<u64> = (1..=70).collect();
        assert_eq!(super::unread_keys_kept(70, &keys), keys[..64]);
        assert_eq!(super::unread_keys_kept(2, &keys), [1, 2]);
        assert!(super::unread_keys_kept(0, &keys).is_empty());
        assert_eq!(super::unread_keys_kept(5, &[9, 8]), [9, 8]);
    }

    /// ADR-0147 Amendment B: a post id is exactly 32 lowercase hex characters.
    #[test]
    fn a_post_id_is_thirty_two_lowercase_hex_characters() {
        assert!(super::is_post_id("5f0c2a9e7d3b41c8a6e1f4b2d9c07a13"));
        for not in [
            "",
            "5f0c2a9e7d3b41c8a6e1f4b2d9c07a1",
            "5f0c2a9e7d3b41c8a6e1f4b2d9c07a133",
            "5F0C2A9E7D3B41C8A6E1F4B2D9C07A13",
            "5f0c2a9e7d3b41c8a6e1f4b2d9c07a1g",
            "m-12",
        ] {
            assert!(!super::is_post_id(not), "{not}");
        }
    }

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
