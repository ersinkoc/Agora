//! ADR-0147 Amendment A (t-2314): golden fixtures for an agent's unread Team chat count (`Event.agent_unread_changed` 124,
//! `AgentUnreadChanged`, `AgentSnapshot.unread_messages` 57 and `unread_since_ms` 58) in `schema/fixtures/mesh-unread/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test mesh_unread`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/mesh-unread")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.Event" => re::<v1::Event>(bin),
        "agora.v1.Snapshot" => re::<v1::Snapshot>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_unread_count_round_trips_and_decodes_in_the_typed_message() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let mut seen = 0;
    for entry in std::fs::read_dir(dir()).expect("read dir") {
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
    assert_eq!(seen, 3, "one fixture per case");
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

#[test]
fn the_typed_messages_read_the_unread_fields() {
    use v1::event::Body;
    let event = |file: &str| {
        let e = v1::Event::decode(bin(file).as_slice()).expect("event");
        let Some(Body::AgentUnreadChanged(u)) = e.body else {
            panic!("an unread change");
        };
        u
    };
    let two = event("agora.v1.Event.agent_unread_changed.bin");
    assert_eq!(
        (two.agent_id.as_str(), two.count, two.oldest_at_ms),
        ("agent-1", 2, 1_796_479_700_000)
    );
    // A drop to 0 carries no time; both are absent on the wire.
    let zero = event("agora.v1.Event.agent_unread_changed_zero.bin");
    assert_eq!((zero.count, zero.oldest_at_ms), (0, 0));
    let snapshot =
        v1::Snapshot::decode(bin("agora.v1.Snapshot.unread.bin").as_slice()).expect("snapshot");
    let agent = snapshot.agents.first().expect("an agent");
    assert_eq!(
        (agent.unread_messages, agent.unread_since_ms),
        (2, 1_796_479_700_000)
    );
}

/// The numbers ADR-0147 Amendment A gives: an arm or field moved would break every window and node of another version.
#[test]
fn the_unread_fields_have_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let field = |message: &str, name: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(name)
            .expect("field")
            .number()
    };
    assert_eq!(field("agora.v1.Event", "agent_unread_changed"), 124);
    assert_eq!(field("agora.v1.AgentUnreadChanged", "agent_id"), 1);
    assert_eq!(field("agora.v1.AgentUnreadChanged", "count"), 2);
    assert_eq!(field("agora.v1.AgentUnreadChanged", "oldest_at_ms"), 3);
    assert_eq!(field("agora.v1.AgentSnapshot", "unread_messages"), 57);
    assert_eq!(field("agora.v1.AgentSnapshot", "unread_since_ms"), 58);
    assert_eq!(agora_protocol::handshake::MESH_UNREAD_V1, "mesh.unread.v1");
}
