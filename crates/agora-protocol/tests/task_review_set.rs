//! ADR-0125 Amendment C (t-6479, the schema step): golden fixtures for the owner's switch of a shared board's Review
//! (`CommandRequest.task_review_set` 224, `TaskReviewSet`) and the hub's `TaskReviewDisabled` (`Event` 139), in
//! `schema/fixtures/task-review-set/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create
//! the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test task_review_set`.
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
        "agora.v1.CommandRequest" => re::<v1::CommandRequest>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_review_switch_fixtures_round_trip_and_decode_in_the_typed_messages() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let mut seen = 0;
    for entry in std::fs::read_dir(dir("task-review-set")).expect("read dir") {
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

/// The typed messages read the cases as the amendment says: on names the project and `enabled`; off leaves `enabled` false (absent on
/// the wire); the hub's event names the project.
#[test]
fn the_cases_read_as_the_amendment_says() {
    let req = |name: &str| {
        let r =
            v1::CommandRequest::decode(bin("task-review-set", name).as_slice()).expect("request");
        assert!(
            r.target_node.is_empty(),
            "{name}: answered by the hub, naming no node"
        );
        match r.command {
            Some(v1::command_request::Command::TaskReviewSet(set)) => set,
            other => panic!("{name}: not a TaskReviewSet: {other:?}"),
        }
    };
    let on = req("agora.v1.CommandRequest.review-on.bin");
    assert_eq!((on.project_id.as_str(), on.enabled), ("demo", true));
    let off = req("agora.v1.CommandRequest.review-off.bin");
    assert_eq!((off.project_id.as_str(), off.enabled), ("demo", false));
    let event =
        v1::Event::decode(bin("task-review-set", "agora.v1.Event.review-disabled.bin").as_slice())
            .expect("event");
    assert_eq!(event.producer_id, "hub");
    match event.body {
        Some(v1::event::Body::TaskReviewDisabled(d)) => assert_eq!(d.project_id, "demo"),
        other => panic!("not a TaskReviewDisabled: {other:?}"),
    }
}
