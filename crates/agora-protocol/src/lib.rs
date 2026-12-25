//! Generated protocol types (from schema/), codecs, handshake and capability negotiation. See docs/specs/protocol.md.

/// Serialized `FileDescriptorSet` of the schema, for reflection (golden fixtures, debug JSON).
pub const FILE_DESCRIPTOR_SET: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/agora_descriptor.bin"));

pub mod agent_install;
pub mod agent_self_update;
pub mod board_finish;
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
pub mod pause;
pub mod quota_share;
pub mod release;
pub mod remote_access;
pub mod remote_proxy;
pub mod repo_clone;
pub mod share;
pub mod sign_in;
pub mod signing;
#[cfg(feature = "sshsig")]
pub mod sshsig;
pub mod standby_grant;
pub mod start_grant;
pub mod team_grant;
#[cfg(feature = "tls-bootstrap")]
pub mod tls_bootstrap;
#[cfg(feature = "ws")]
pub mod ws;

pub use error::{board_limit, Error, ErrorCode, ParamValue};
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

/// ADR-0151 Amendment A: the most bytes the root step a machine reports may hold (`NodeOnline.root_step_build` and
/// `root_step_command` together), as the note `agora update` leaves may.
pub const MAX_ROOT_STEP_BYTES: usize = 4096;
/// ADR-0151 Amendment A: the only command a root step may be, before its two paths (the person's program, then the root-owned copy).
pub const ROOT_STEP_INSTALL: &str = "sudo install -o root -g root -m 0755 ";
/// ADR-0151 Amendment A (agent-224's review): the one place a root step installs to, the root-owned copy the recipes, CI and the
/// machines that took the step use (`docs/security/sandbox-recipes.md`). A root copy elsewhere still gets `agora update`'s lines, but
/// no window shows a root command whose target is not pinned here.
pub const ROOT_STEP_PROGRAM: &str = "/usr/libexec/agora-step/agora";
/// ADR-0151 Amendment A: the last part of the path a root step installs from: the updated program, by its file name.
pub const ROOT_STEP_FROM_NAME: &str = "agora";
/// ADR-0151 Amendment A: the longest version a root step names.
pub const MAX_ROOT_STEP_BUILD_BYTES: usize = 64;

/// ADR-0151 Amendment A (agent-224's review): the two paths of a root step's command, which a person pastes into a shell as
/// administrator, so it is never free text: exactly [`ROOT_STEP_INSTALL`] then two absolute paths made only of `[A-Za-z0-9._/-]`,
/// separated by one space, with no empty, `.` or `..` part; the first one's last part is [`ROOT_STEP_FROM_NAME`] and the second is
/// exactly [`ROOT_STEP_PROGRAM`], so it can overwrite nothing else as root. `None` for anything else.
pub fn root_step_paths(command: &str) -> Option<(&str, &str)> {
    let path = |p: &str| {
        p.strip_prefix('/').is_some_and(|rest| {
            !rest.is_empty()
                && rest.split('/').all(|part| {
                    !part.is_empty()
                        && part != "."
                        && part != ".."
                        && part
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
                })
        })
    };
    let (from, to) = command.strip_prefix(ROOT_STEP_INSTALL)?.split_once(' ')?;
    let named = from.rsplit('/').next() == Some(ROOT_STEP_FROM_NAME);
    (path(from) && named && to == ROOT_STEP_PROGRAM).then_some((from, to))
}

/// ADR-0151 Amendment A: a machine's root step as a peer keeps it: both the build and the command, or neither. The build is 1 to
/// [`MAX_ROOT_STEP_BUILD_BYTES`] of `[A-Za-z0-9.+-]`, the command is [`root_step_paths`]'s, and together they hold at most
/// [`MAX_ROOT_STEP_BYTES`].
pub fn root_step_kept(build: &str, command: &str) -> Option<(String, String)> {
    let version = !build.is_empty()
        && build.len() <= MAX_ROOT_STEP_BUILD_BYTES
        && build
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'));
    (version
        && build.len() + command.len() <= MAX_ROOT_STEP_BYTES
        && root_step_paths(command).is_some())
    .then(|| (build.to_string(), command.to_string()))
}

/// ADR-0151 (t-10724): the most bytes of `NodeOnline.agent_namespaces` (a code).
pub const MAX_AGENT_NAMESPACES_BYTES: usize = 32;
/// ADR-0151 (t-10724): the command, before its two paths (the program, twice), that writes the AppArmor profile which gives confined
/// agents their namespaces (`agora confinement enable-namespaces`, ADR-0151 point 4).
pub const ENABLE_NAMESPACES: &str = " confinement enable-namespaces ";

/// ADR-0151 (t-10724): a machine's word on its confined agents' namespaces as a peer keeps it: the code (`NodeOnline.agent_namespaces`)
/// when it is 1 to [`MAX_AGENT_NAMESPACES_BYTES`] of `[a-z_]` (a newer node's code included), else none; and the fix only with a code
/// other than `on`, and only when it is one of the two commands a window may offer an administrator to paste, never free text:
/// `sudo <program> confinement enable-namespaces <program>`, the same absolute path twice whose last part is
/// [`ROOT_STEP_FROM_NAME`], or the root step's install ([`root_step_paths`]), at most [`MAX_ROOT_STEP_BYTES`]. Anything else is
/// dropped.
pub fn agent_namespaces_kept(code: &str, fix: &str) -> (String, String) {
    let code_ok = !code.is_empty()
        && code.len() <= MAX_AGENT_NAMESPACES_BYTES
        && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    if !code_ok {
        return (String::new(), String::new());
    }
    let enable = fix
        .strip_prefix("sudo ")
        .and_then(|rest| rest.split_once(ENABLE_NAMESPACES))
        .is_some_and(|(program, again)| {
            program == again
                && root_step_paths(&format!("{ROOT_STEP_INSTALL}{program} {ROOT_STEP_PROGRAM}"))
                    .is_some()
        });
    let fix_ok = code != "on"
        && fix.len() <= MAX_ROOT_STEP_BYTES
        && (enable || root_step_paths(fix).is_some());
    (
        code.to_string(),
        if fix_ok {
            fix.to_string()
        } else {
            String::new()
        },
    )
}

/// t-13310: the words `JobChanged.reason` may be. A reader takes any other as none.
pub const JOB_REASONS: [&str; 8] = [
    "time_limit",
    "memory_cap",
    "node_restart",
    "agent_gone",
    "not_started_checkout",
    "not_started_confinement",
    "not_started_start",
    "memory_cap_not_set",
];

/// What a machine says confinement really closes there, as a peer keeps it: `NodeOnline.confinement_sockets` (ADR-0083 Amendment B) and
/// `confinement_offline` (t-10728), each only as one of its words, else empty (not known), so nothing a reader does not understand is
/// ever shown as more than it is.
pub fn machine_confinement_kept(sockets: &str, offline: &str) -> (String, String) {
    let one_of = |word: &str, known: &[&str]| {
        if known.contains(&word) {
            word.to_string()
        } else {
            String::new()
        }
    };
    (
        one_of(sockets, &["full", "abstract_only", "none"]),
        one_of(offline, &["full", "no_ip", "none"]),
    )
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
