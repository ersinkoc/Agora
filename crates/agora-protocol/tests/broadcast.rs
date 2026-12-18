//! ADR-0192's schema step (t-10592): golden fixtures for the owner's message to every agent (`BroadcastPost`, its answer
//! `BroadcastPosted`, the record `Event.broadcast_posted` and a copy marked `MeshPost.broadcast`) in `schema/fixtures/broadcast/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test broadcast`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::handshake;
use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/broadcast")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin (run with AGORA_WRITE_FIXTURES=1)")
}

#[test]
fn the_broadcast_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
        if !file.starts_with("agora.v1.") || !file.ends_with(".json") {
            continue;
        }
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
        let decoded = DynamicMessage::decode(desc, bin.as_slice()).expect("decode bin");
        assert_eq!(decoded.encode_to_vec(), bin, "{path:?}: re-encode differs");
        let typed = match message.as_str() {
            "agora.v1.CommandRequest" => v1::CommandRequest::decode(bin.as_slice())
                .expect("typed decode")
                .encode_to_vec(),
            "agora.v1.CommandOk" => v1::CommandOk::decode(bin.as_slice())
                .expect("typed decode")
                .encode_to_vec(),
            "agora.v1.Event" => v1::Event::decode(bin.as_slice())
                .expect("typed decode")
                .encode_to_vec(),
            "agora.v1.MeshPost" => v1::MeshPost::decode(bin.as_slice())
                .expect("typed decode")
                .encode_to_vec(),
            other => panic!("{file}: unexpected message {other}"),
        };
        assert_eq!(typed, bin, "{path:?}: typed re-encode differs");
        seen.push(file);
    }
    seen.sort();
    assert_eq!(
        seen,
        [
            "agora.v1.CommandOk.broadcast-posted.json",
            "agora.v1.CommandRequest.broadcast-post-all.json",
            "agora.v1.CommandRequest.broadcast-post.json",
            "agora.v1.Event.broadcast-posted.json",
            "agora.v1.MeshPost.broadcast-copy.json",
        ]
    );
}

/// The arms and fields sit at the numbers ADR-0192 section 9 gave them, and an empty scope is "all" (three empty lists).
#[test]
fn the_broadcast_messages_decode_at_the_adrs_numbers() {
    use v1::command_request::Command;
    let request = v1::CommandRequest::decode(
        fixture("agora.v1.CommandRequest.broadcast-post.bin").as_slice(),
    )
    .expect("decode");
    let Some(Command::BroadcastPost(post)) = request.command else {
        panic!("not a BroadcastPost");
    };
    let scope = post.scope.expect("scope");
    assert_eq!(scope.node_ids, ["laptop", "gmktec"]);
    assert_eq!(scope.kinds, ["claude-code", "codex"]);
    assert!(post.wake);
    assert_eq!(post.deadline_ms, 1_700_003_600_000);
    // CommandRequest.broadcast_post = 232: tag (232 << 3) | 2 as a varint.
    assert!(fixture("agora.v1.CommandRequest.broadcast-post.bin")
        .windows(2)
        .any(|w| w == [0xc2, 0x0e]));

    let all = v1::CommandRequest::decode(
        fixture("agora.v1.CommandRequest.broadcast-post-all.bin").as_slice(),
    )
    .expect("decode");
    let Some(Command::BroadcastPost(post)) = all.command else {
        panic!("not a BroadcastPost");
    };
    assert_eq!(post.scope, Some(v1::BroadcastScope::default()));
    assert!(!post.wake);
    assert_eq!(post.deadline_ms, 0);

    let ok = v1::CommandOk::decode(fixture("agora.v1.CommandOk.broadcast-posted.bin").as_slice())
        .expect("decode");
    let Some(v1::command_ok::Result::BroadcastPosted(posted)) = ok.result else {
        panic!("not BroadcastPosted");
    };
    assert_eq!(
        (
            posted.broadcast_id.len(),
            posted.delivered_to,
            posted.waiting_nodes
        ),
        (32, 23, 1)
    );

    let event = v1::Event::decode(fixture("agora.v1.Event.broadcast-posted.bin").as_slice())
        .expect("decode");
    let Some(v1::event::Body::BroadcastPosted(record)) = event.body else {
        panic!("not a BroadcastRecord");
    };
    assert_eq!(record.person_name, "Ada");
    assert_eq!(record.delivered_to, 23);
    assert!(record.wake);

    let copy = v1::MeshPost::decode(fixture("agora.v1.MeshPost.broadcast-copy.bin").as_slice())
        .expect("decode");
    assert_eq!(copy.origin, "hub");
    let mark = copy.broadcast.expect("mark");
    assert_eq!(mark.broadcast_id, posted.broadcast_id);
    assert!(mark.wake);
    // A post without the mark (every post before this step) decodes with none.
    assert_eq!(v1::MeshPost::default().broadcast, None);
}

/// Named in the schema step, offered by nobody yet.
#[test]
fn the_capability_is_named() {
    assert_eq!(handshake::MESH_BROADCAST_V1, "mesh.broadcast.v1");
    assert!(handshake::NAMED.contains(&handshake::MESH_BROADCAST_V1));
}
