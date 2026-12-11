//! ADR-0157 Amendment B (t-6195): golden fixtures for the owner's forgetting of a machine's known folder (`CommandRequest`
//! `known_folder_forget` 223, `KnownFolderForget`; `Event` `known_folder_forgotten` 136, `KnownFolderForgotten`) in
//! `schema/fixtures/known-folder-forget/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To
//! create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test known_folder_forget`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/known-folder-forget")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.CommandRequest" => re::<v1::CommandRequest>(bin),
        "agora.v1.Event" => re::<v1::Event>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_forget_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
fn the_typed_messages_read_the_machine_and_the_folder_as_spelled() {
    let req = v1::CommandRequest::decode(bin("agora.v1.CommandRequest.forget.bin").as_slice())
        .expect("command");
    let Some(v1::command_request::Command::KnownFolderForget(f)) = req.command else {
        panic!("a forget");
    };
    assert_eq!(
        (f.node_id.as_str(), f.path.as_str()),
        ("laptop", "/Users/fixture/code/moved-away")
    );
    let req =
        v1::CommandRequest::decode(bin("agora.v1.CommandRequest.forget_windows.bin").as_slice())
            .expect("command");
    let Some(v1::command_request::Command::KnownFolderForget(f)) = req.command else {
        panic!("a forget");
    };
    assert_eq!(
        f.path, "D:\\Code\\old-project",
        "a Windows path as the machine spelled it"
    );
    let ev = v1::Event::decode(bin("agora.v1.Event.forgotten.bin").as_slice()).expect("event");
    assert_eq!(ev.producer_id, "hub");
    let Some(v1::event::Body::KnownFolderForgotten(e)) = ev.body else {
        panic!("forgotten");
    };
    assert_eq!(
        (e.node_id.as_str(), e.path.as_str()),
        ("laptop", "/Users/fixture/code/moved-away")
    );
}

/// The numbers the amendment gives: a field moved would break every peer of another version.
#[test]
fn the_forget_arms_have_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = |message: &str, field: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(field)
            .expect("field")
            .number()
    };
    assert_eq!(
        number("agora.v1.CommandRequest", "known_folder_forget"),
        223
    );
    assert_eq!(number("agora.v1.Event", "known_folder_forgotten"), 136);
    for message in [
        "agora.v1.KnownFolderForget",
        "agora.v1.KnownFolderForgotten",
    ] {
        assert_eq!(
            (number(message, "node_id"), number(message, "path")),
            (1, 2)
        );
    }
}
