//! ADR-0095 Amendment A (t-2315): golden fixtures for a dispatch bound to a node-local Review board's writer
//! (`TaskDispatch.local_board_node_id` 6, capability `task.dispatch.local_writer.v1`) in `schema/fixtures/task-dispatch-local/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test task_dispatch_local`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/task-dispatch-local")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.TaskDispatch" => re::<v1::TaskDispatch>(bin),
        "agora.v1.CommandRequest" => re::<v1::CommandRequest>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_bound_dispatch_round_trips_and_decodes_in_the_typed_message() {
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
    assert_eq!(seen, 2, "one fixture per case");
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

#[test]
fn the_typed_messages_read_the_writer() {
    let d = v1::TaskDispatch::decode(bin("agora.v1.TaskDispatch.local_writer.bin").as_slice())
        .expect("dispatch");
    assert_eq!(
        (
            d.project_id.as_str(),
            d.task_id.as_str(),
            d.local_board_node_id.as_str()
        ),
        ("folder:3f9a2c", "t-7", "laptop")
    );
    let r = v1::CommandRequest::decode(
        bin("agora.v1.CommandRequest.task_dispatch_local_writer.bin").as_slice(),
    )
    .expect("request");
    let Some(v1::command_request::Command::TaskDispatch(d)) = r.command else {
        panic!("a task dispatch");
    };
    assert_eq!(
        (r.target_node.as_str(), d.local_board_node_id.as_str()),
        ("laptop", "laptop")
    );
}

/// An absent writer keeps today's dispatch: the shared fixture of before this field decodes with it empty, and a dispatch without it
/// encodes to the same bytes as before (the field is never written when empty).
#[test]
fn an_absent_writer_is_the_dispatch_of_before() {
    let old = std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/v1/agora.v1.TaskDispatch.bin"),
    )
    .expect("read the v1 fixture");
    let d = v1::TaskDispatch::decode(old.as_slice()).expect("dispatch");
    assert!(d.local_board_node_id.is_empty());
    assert_eq!(d.encode_to_vec(), old);
}

/// The numbers ADR-0095 Amendment A gives: a field moved would break every window and node of another version.
#[test]
fn the_writer_field_has_its_number() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = pool
        .get_message_by_name("agora.v1.TaskDispatch")
        .expect("message")
        .get_field_by_name("local_board_node_id")
        .expect("field")
        .number();
    assert_eq!(number, 6);
    assert_eq!(
        agora_protocol::handshake::TASK_DISPATCH_LOCAL_WRITER_V1,
        "task.dispatch.local_writer.v1"
    );
    assert!(agora_protocol::handshake::NAMED
        .contains(&agora_protocol::handshake::TASK_DISPATCH_LOCAL_WRITER_V1));
}
