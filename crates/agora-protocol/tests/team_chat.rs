//! t-3741's schema step (docs/reviews/2026-12-07-team-chat-composer-schema-supplement.md): golden fixtures for `TeamChatPost` 202,
//! `CommandOk.team_chat_posted` 93, `Event.person_message_posted` 128 and `MeshPost.from_person` 9 / `from_person_name` 10 in
//! `schema/fixtures/team-chat/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the
//! `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test team_chat`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::handshake;
use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/team-chat")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin (run with AGORA_WRITE_FIXTURES=1)")
}

#[test]
fn the_team_chat_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
            "agora.v1.CommandOk.posted.json",
            "agora.v1.CommandOk.posted_nobody.json",
            "agora.v1.CommandRequest.post_everyone.json",
            "agora.v1.CommandRequest.post_one.json",
            "agora.v1.Event.person_message.json",
            "agora.v1.Event.person_message_one.json",
            "agora.v1.MeshPost.person_channel.json",
            "agora.v1.MeshPost.person_direct.json",
        ]
    );
}

#[test]
fn the_typed_messages_read_a_post_its_answer_its_record_and_its_delivery() {
    let request = |name: &str| match v1::CommandRequest::decode(fixture(name).as_slice())
        .expect("request")
        .command
    {
        Some(v1::command_request::Command::TeamChatPost(post)) => post,
        other => panic!("{name}: {other:?}"),
    };
    let everyone = request("agora.v1.CommandRequest.post_everyone.bin");
    assert!(everyone.to_agent_id.is_empty());
    assert_eq!(
        everyone.project_id,
        "id:7c9e6679-7425-40de-944b-e07fc1f90ae7"
    );
    let one = request("agora.v1.CommandRequest.post_one.bin");
    assert_eq!(one.to_agent_id, "laptop/agent-3");
    assert_eq!(one.body, "Run the tests before you push.");

    let posted = |name: &str| match v1::CommandOk::decode(fixture(name).as_slice())
        .expect("ok")
        .result
    {
        Some(v1::command_ok::Result::TeamChatPosted(posted)) => posted,
        other => panic!("{name}: {other:?}"),
    };
    let three = posted("agora.v1.CommandOk.posted.bin");
    assert_eq!((three.message_id.as_str(), three.delivered_to), ("p-12", 3));
    // A channel with no reachable agent is still recorded: its answer says nobody got it.
    assert_eq!(
        posted("agora.v1.CommandOk.posted_nobody.bin").delivered_to,
        0
    );

    let event = v1::Event::decode(fixture("agora.v1.Event.person_message_one.bin").as_slice())
        .expect("event");
    assert_eq!(event.producer_id, "hub");
    match event.body {
        Some(v1::event::Body::PersonMessagePosted(m)) => {
            assert_eq!(m.message_id, "p-13");
            assert_eq!(m.person_id, "person-2");
            assert_eq!(m.person_name, "Deniz");
            assert_eq!(m.to_agent_id, "laptop/agent-3");
            assert_eq!(m.delivered_to, 1);
        }
        other => panic!("{other:?}"),
    }

    let post = v1::MeshPost::decode(fixture("agora.v1.MeshPost.person_channel.bin").as_slice())
        .expect("post");
    assert_eq!(post.origin, "hub");
    assert!(post.from_agent.is_empty());
    assert_eq!(post.from_person, "person:person-2");
    assert_eq!(post.from_person_name, "Deniz");
    assert!(post.body.starts_with("[#login-fix] "));

    // A post written before the fields (the golden fixture) has no person: an agent's post, as today.
    let older = v1::MeshPost::decode(
        include_bytes!("../../../schema/fixtures/v1/agora.v1.MeshPost.bin").as_slice(),
    )
    .expect("older post");
    assert!(older.from_person.is_empty() && older.from_person_name.is_empty());
}

/// The numbers and the capability the supplement gives: one moved would break every peer of another version.
#[test]
fn the_team_chat_numbers_and_capability_are_fixed() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = |msg: &str, field: &str| {
        pool.get_message_by_name(msg)
            .expect("message")
            .get_field_by_name(field)
            .expect("field")
            .number()
    };
    assert_eq!(number("agora.v1.CommandRequest", "team_chat_post"), 202);
    assert_eq!(number("agora.v1.CommandOk", "team_chat_posted"), 93);
    assert_eq!(number("agora.v1.Event", "person_message_posted"), 128);
    assert_eq!(number("agora.v1.MeshPost", "from_person"), 9);
    assert_eq!(number("agora.v1.MeshPost", "from_person_name"), 10);
    let fields =
        |msg: &str, names: &[&str]| -> Vec<u32> { names.iter().map(|f| number(msg, f)).collect() };
    assert_eq!(
        fields(
            "agora.v1.TeamChatPost",
            &["project_id", "to_agent_id", "body"]
        ),
        [1, 2, 3]
    );
    assert_eq!(
        fields("agora.v1.TeamChatPosted", &["message_id", "delivered_to"]),
        [1, 2]
    );
    assert_eq!(
        fields(
            "agora.v1.PersonMessagePosted",
            &[
                "message_id",
                "project_id",
                "person_id",
                "person_name",
                "to_agent_id",
                "body",
                "delivered_to"
            ]
        ),
        [1, 2, 3, 4, 5, 6, 7]
    );
    assert_eq!(handshake::TEAM_CHAT_POST_V1, "team_chat.post.v1");
    assert!(handshake::NAMED.contains(&handshake::TEAM_CHAT_POST_V1));
}
