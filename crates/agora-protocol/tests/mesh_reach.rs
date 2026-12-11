//! ADR-0175 decision 6's schema step (t-6332): golden fixtures for how mail reaches an agent (`AgentReachChanged`, Event 137;
//! `AgentSnapshot.mesh_reach` 65 and `mesh_reach_reason` 66) and for a node's notice about its own agent (`MeshPost.node_notice` 12),
//! in `schema/fixtures/mesh-reach/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create
//! the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test mesh_reach`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/mesh-reach")
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin (run with AGORA_WRITE_FIXTURES=1)")
}

/// Each JSON fixture is the message its name says; its binary is the JSON's encoding, and the typed message re-encodes to it.
#[test]
fn the_reach_fixtures_round_trip() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let mut seen = Vec::new();
    for entry in std::fs::read_dir(dir()).expect("read dir") {
        let path = entry.expect("entry").path();
        let file = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        if !file.ends_with(".json") {
            continue;
        }
        let message = file.split('.').take(3).collect::<Vec<_>>().join(".");
        let desc = pool
            .get_message_by_name(&message)
            .unwrap_or_else(|| panic!("{file}: no message {message}"));
        let json = std::fs::read_to_string(&path).expect("read json");
        let mut de = serde_json::Deserializer::from_str(&json);
        let from_json = DynamicMessage::deserialize(desc, &mut de).expect("parse json");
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
        let typed = match message.as_str() {
            "agora.v1.Event" => v1::Event::decode(bin.as_slice()).map(|m| m.encode_to_vec()),
            "agora.v1.AgentSnapshot" => {
                v1::AgentSnapshot::decode(bin.as_slice()).map(|m| m.encode_to_vec())
            }
            "agora.v1.MeshPost" => v1::MeshPost::decode(bin.as_slice()).map(|m| m.encode_to_vec()),
            other => panic!("{file}: {other} is not a message of this step"),
        }
        .expect("typed decode");
        assert_eq!(typed, bin, "{path:?}: typed re-encode differs");
        seen.push(file);
    }
    seen.sort();
    assert_eq!(
        seen,
        [
            "agora.v1.AgentSnapshot.none.json",
            "agora.v1.Event.none.json",
            "agora.v1.Event.wake.json",
            "agora.v1.MeshPost.unread.json",
        ]
    );
}

/// An agent no mail reaches, with why; one a typed wake reaches, with no reason; the snapshot keeps the words; a node's notice names
/// its own agent and holds only words.
#[test]
fn the_reach_fixtures_read_as_the_new_fields() {
    use v1::event::Body;
    let none = v1::Event::decode(bin("agora.v1.Event.none.bin").as_slice()).expect("decode");
    let Some(Body::AgentReachChanged(r)) = none.body else {
        panic!("not a reach: {none:?}")
    };
    assert_eq!(
        (r.agent_id.as_str(), r.reach.as_str(), r.reason.as_str()),
        ("agent-44", "none", "no_mesh_tool")
    );
    let wake = v1::Event::decode(bin("agora.v1.Event.wake.bin").as_slice()).expect("decode");
    let Some(Body::AgentReachChanged(w)) = wake.body else {
        panic!("not a reach: {wake:?}")
    };
    assert_eq!((w.reach.as_str(), w.reason.as_str()), ("wake", ""));

    let agent = v1::AgentSnapshot::decode(bin("agora.v1.AgentSnapshot.none.bin").as_slice())
        .expect("decode");
    assert_eq!(
        (agent.mesh_reach.as_str(), agent.mesh_reach_reason.as_str()),
        ("none", "no_mesh_tool")
    );

    let notice =
        v1::MeshPost::decode(bin("agora.v1.MeshPost.unread.bin").as_slice()).expect("decode");
    assert_eq!(
        (notice.from_agent.as_str(), notice.node_notice.as_str()),
        ("agent-40", "unread")
    );
    assert!(notice
        .body
        .split(' ')
        .all(|w| w.split_once('=').is_some_and(|(k, v)| !k.is_empty()
            && !v.is_empty()
            && (k.bytes().chain(v.bytes()))
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'))));
}

/// The numbers the maintainer approved (72190654a): an arm or field moved would break every window and node of another version.
#[test]
fn the_reach_fields_have_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let field = |message: &str, name: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(name)
            .expect("field")
            .number()
    };
    assert_eq!(field("agora.v1.Event", "agent_reach_changed"), 137);
    assert_eq!(field("agora.v1.AgentReachChanged", "agent_id"), 1);
    assert_eq!(field("agora.v1.AgentReachChanged", "reach"), 2);
    assert_eq!(field("agora.v1.AgentReachChanged", "reason"), 3);
    assert_eq!(field("agora.v1.AgentSnapshot", "mesh_reach"), 65);
    assert_eq!(field("agora.v1.AgentSnapshot", "mesh_reach_reason"), 66);
    assert_eq!(field("agora.v1.MeshPost", "node_notice"), 12);
    assert_eq!(agora_protocol::handshake::MESH_REACH_V1, "mesh.reach.v1");
    assert_eq!(agora_protocol::handshake::MESH_NOTICE_V1, "mesh.notice.v1");
    assert!(agora_protocol::handshake::NAMED.contains(&"mesh.reach.v1"));
    assert!(agora_protocol::handshake::NAMED.contains(&"mesh.notice.v1"));
    // A node sends the event's body only on a link that agreed on `mesh.reach.v1`.
    assert!(agora_protocol::gated_events::GATED.contains(&(137, "mesh.reach.v1")));
}
