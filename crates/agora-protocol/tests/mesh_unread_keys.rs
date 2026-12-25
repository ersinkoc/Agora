//! ADR-0147 Amendment B (t-3966): golden fixtures for the keys of an agent's unread items (`AgentUnreadChanged.keys` 4,
//! `AgentSnapshot.unread_keys` 64) and a channel post's shared id (`MeshPost.post_id` 11) in `schema/fixtures/mesh-unread-keys/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test mesh_unread_keys`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures")
        .join(name)
}

fn bin(fixtures: &str, name: &str) -> Vec<u8> {
    std::fs::read(dir(fixtures).join(name)).expect("read bin")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.Event" => re::<v1::Event>(bin),
        "agora.v1.Snapshot" => re::<v1::Snapshot>(bin),
        "agora.v1.MeshPost" => re::<v1::MeshPost>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

/// The key of a post's copies (ADR-0147 Amendment B point 2), as the fixtures carry it: the first 8 bytes, big-endian, of SHA-256
/// over `agora-unread\0post\0` and the fixture's `post_id`.
const POST_KEY: u64 = 10_719_116_073_732_949_677;
/// Another unread item's key, salted by its node.
const ITEM_KEY: u64 = 13_825_523_379_788_608_688;
const POST_ID: &str = "5f0c2a9e7d3b41c8a6e1f4b2d9c07a13";

#[test]
fn the_unread_keys_round_trip_and_decode_in_the_typed_messages() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let mut seen = 0;
    for entry in ["mesh-unread-keys", "mesh-unread-wake"]
        .into_iter()
        .flat_map(|name| std::fs::read_dir(dir(name)).expect("read dir"))
    {
        let path = entry.expect("entry").path();
        let file = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        if !file.starts_with("agora.v1.") || !file.ends_with(".json") {
            continue;
        }
        seen += 1;
        let message = file.split('.').take(3).collect::<Vec<_>>().join(".");
        let desc = pool.get_message_by_name(&message).expect("message");
        let json = std::fs::read_to_string(&path).expect("read json");
        let mut de = serde_json::Deserializer::from_str(&json);
        let from_json = DynamicMessage::deserialize(desc.clone(), &mut de).expect("parse json");
        let bin_path = path.with_extension("bin");
        if write && !bin_path.exists() {
            std::fs::write(&bin_path, from_json.encode_to_vec()).expect("write bin");
        }
        let bin = std::fs::read(&bin_path).expect("read bin (run with AGORA_WRITE_FIXTURES=1)");
        assert_eq!(
            from_json.encode_to_vec(),
            bin,
            "{path:?}: JSON differs from binary"
        );
        let decoded = DynamicMessage::decode(desc.clone(), bin.as_slice()).expect("decode bin");
        assert_eq!(decoded.encode_to_vec(), bin, "{path:?}: re-encode differs");
        assert_eq!(
            typed_reencode(&message, &bin),
            bin,
            "{path:?}: typed re-encode differs"
        );
    }
    assert_eq!(seen, 5, "one fixture per case");
}

#[test]
fn the_typed_messages_read_the_keys_and_the_post_id() {
    use v1::event::Body;
    let event = v1::Event::decode(
        bin(
            "mesh-unread-keys",
            "agora.v1.Event.agent_unread_changed_keys.bin",
        )
        .as_slice(),
    )
    .expect("event");
    let Some(Body::AgentUnreadChanged(u)) = event.body else {
        panic!("an unread change");
    };
    // The count stays the full count; the keys name the newest items only.
    assert_eq!((u.count, u.keys.as_slice()), (3, &[POST_KEY, ITEM_KEY][..]));

    let snapshot = v1::Snapshot::decode(
        bin("mesh-unread-keys", "agora.v1.Snapshot.unread_keys.bin").as_slice(),
    )
    .expect("snapshot");
    let keys: Vec<_> = snapshot
        .agents
        .iter()
        .map(|a| (a.unread_messages, a.unread_keys.clone()))
        .collect();
    // Two agents on two machines hold copies of one post: the same key in both.
    assert_eq!(
        keys,
        vec![(3, vec![POST_KEY, ITEM_KEY]), (1, vec![POST_KEY])]
    );

    let post = v1::MeshPost::decode(
        bin("mesh-unread-keys", "agora.v1.MeshPost.channel_copy.bin").as_slice(),
    )
    .expect("post");
    assert_eq!(post.post_id, POST_ID);
    assert!(post.message_id.is_empty() && post.reply_to.is_empty());
}

/// A key is fixed64, so every key is 8 bytes on the wire whatever its value: 64 of them stay within the amendment's 512 bytes.
#[test]
fn sixty_four_keys_cost_at_most_512_bytes_more() {
    let without = v1::AgentUnreadChanged {
        agent_id: "agent-1".into(),
        count: 70,
        oldest_at_ms: 1_796_479_700_000,
        keys: Vec::new(),
        wake_reason: 0,
        wake_outcome: 0,
        wake_turn: 0,
        r#box: 0,
    };
    let with = v1::AgentUnreadChanged {
        keys: vec![u64::MAX; 64],
        ..without.clone()
    };
    // A packed repeated field: one tag, its length (2 bytes for 512) and 64 × 8 bytes.
    assert_eq!(with.encoded_len() - without.encoded_len(), 1 + 2 + 512);
}

/// An event and a snapshot from before the amendment (`schema/fixtures/mesh-unread/`) read as having no keys: the window then counts
/// that agent's whole `unread_messages`, as before.
#[test]
fn an_older_event_and_snapshot_have_no_keys() {
    use v1::event::Body;
    let event =
        v1::Event::decode(bin("mesh-unread", "agora.v1.Event.agent_unread_changed.bin").as_slice())
            .expect("event");
    let Some(Body::AgentUnreadChanged(u)) = event.body else {
        panic!("an unread change");
    };
    assert_eq!((u.count, u.keys.len()), (2, 0));
    let snapshot =
        v1::Snapshot::decode(bin("mesh-unread", "agora.v1.Snapshot.unread.bin").as_slice())
            .expect("snapshot");
    let agent = snapshot.agents.first().expect("an agent");
    assert_eq!((agent.unread_messages, agent.unread_keys.len()), (2, 0));
}

/// The numbers ADR-0147 Amendment B gives: a field moved would break every window and node of another version.
#[test]
fn the_unread_key_fields_have_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let field = |message: &str, name: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(name)
            .expect("field")
            .number()
    };
    assert_eq!(field("agora.v1.MeshPost", "post_id"), 11);
    assert_eq!(field("agora.v1.AgentUnreadChanged", "keys"), 4);
    assert_eq!(field("agora.v1.AgentSnapshot", "unread_keys"), 64);
    assert_eq!(
        agora_protocol::handshake::MESH_UNREAD_KEYS_V1,
        "mesh.unread_keys.v1"
    );
    assert!(agora_protocol::handshake::NAMED.contains(&"mesh.unread_keys.v1"));
}

#[test]
fn wake_reasons_and_keys_negotiate_independently() {
    use agora_protocol::handshake::{MESH_UNREAD_KEYS_V1, MESH_UNREAD_V1, MESH_UNREAD_WAKE_V1};
    let raw = v1::Event {
        body: Some(v1::event::Body::AgentUnreadChanged(
            v1::AgentUnreadChanged {
                count: 3,
                keys: vec![7],
                wake_reason: v1::UnreadWakeReason::NoLeader as i32,
                ..Default::default()
            },
        )),
        ..Default::default()
    }
    .encode_to_vec();
    for keys in [false, true] {
        for wake in [false, true] {
            let mut caps = vec![MESH_UNREAD_V1];
            if keys {
                caps.push(MESH_UNREAD_KEYS_V1);
            }
            if wake {
                caps.push(MESH_UNREAD_WAKE_V1);
            }
            let bytes = agora_protocol::gated_events::for_link(&raw, &caps);
            let ev = v1::Event::decode(bytes.as_ref()).expect("unread event");
            let Some(v1::event::Body::AgentUnreadChanged(u)) = ev.body else {
                panic!("missing unread count")
            };
            assert_eq!(u.count, 3);
            assert_eq!(!u.keys.is_empty(), keys);
            assert_eq!(
                u.wake_reason(),
                if wake {
                    v1::UnreadWakeReason::NoLeader
                } else {
                    v1::UnreadWakeReason::Unspecified
                }
            );
        }
    }
}
