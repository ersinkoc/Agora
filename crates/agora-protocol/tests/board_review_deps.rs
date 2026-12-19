//! ADR-0195 (t-10995, the schema step): golden fixtures for `TaskFields.waits_on_review` 11, in `schema/fixtures/board-review-deps/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`: a task whose dependencies wait in Review (it can be started, not accepted), and the
//! same task once one of them is returned (it waits again, `waits`). A fixture is never edited, only added. To create the `.bin` of a
//! new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test board_review_deps`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/board-review-deps")
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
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
fn the_review_dependency_fixtures_round_trip_and_decode_in_the_typed_messages() {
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

/// The field is 11 and a plain bool: startable but not acceptable, and `waits` clear.
#[test]
fn a_task_whose_dependencies_wait_in_review_says_so_and_does_not_wait() {
    let event = v1::Event::decode(bin("agora.v1.Event.fields.bin").as_slice()).expect("event");
    let Some(v1::event::Body::TaskFieldsChanged(change)) = event.body else {
        panic!("not a TaskFieldsChanged");
    };
    let fields = change.fields.expect("fields");
    assert!(fields.waits_on_review);
    assert!(!fields.waits);
    let returned =
        v1::Event::decode(bin("agora.v1.Event.fields-waits.bin").as_slice()).expect("event");
    let Some(v1::event::Body::TaskFieldsChanged(change)) = returned.body else {
        panic!("not a TaskFieldsChanged");
    };
    let fields = change.fields.expect("fields");
    assert!(fields.waits && !fields.waits_on_review);
}
