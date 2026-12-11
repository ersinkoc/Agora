//! ADR-0173's schema step (t-5974): golden fixtures for `WorkspaceHeldChanged` (Event 133) in `schema/fixtures/workspace-held/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test workspace_held`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/workspace-held")
}

fn event(name: &str) -> v1::Event {
    let bin = std::fs::read(dir().join(name)).expect("read bin (run with AGORA_WRITE_FIXTURES=1)");
    v1::Event::decode(bin.as_slice()).expect(name)
}

#[test]
fn the_held_fixtures_round_trip_and_decode_in_the_typed_event() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let desc = pool.get_message_by_name("agora.v1.Event").expect("message");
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
        assert!(
            file.starts_with("agora.v1.Event."),
            "{file}: only events here"
        );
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
        let typed = v1::Event::decode(bin.as_slice()).expect("typed decode");
        assert_eq!(
            typed.encode_to_vec(),
            bin,
            "{path:?}: typed re-encode differs"
        );
        seen.push(file);
    }
    seen.sort();
    assert_eq!(
        seen,
        ["agora.v1.Event.cleared.json", "agora.v1.Event.held.json"]
    );
}

#[test]
fn a_folder_that_holds_work_and_one_that_no_longer_does_read_as_the_new_arm() {
    use v1::event::Body;
    let held = event("agora.v1.Event.held.bin");
    let Some(Body::WorkspaceHeldChanged(h)) = held.body else {
        panic!("not a held folder: {held:?}")
    };
    assert_eq!(h.workspace_id, "directory:/home/a/src/shop");
    // More paths held than listed: the first 10, sorted, by bytes (a non-ASCII name sorts last).
    assert_eq!((h.held_paths, h.first_paths.len()), (12, 10));
    let mut sorted = h.first_paths.clone();
    sorted.sort();
    assert_eq!(sorted, h.first_paths);
    // Ages are the event's own time minus the node-clock times: 2 h 40 min held, 2 h 13 min ahead, past a 2 h threshold.
    assert_eq!(held.at_ms - h.oldest_held_ms, 9_600_000);
    assert_eq!(held.at_ms - h.ahead_since_ms, 8_000_000);
    assert_eq!((h.ahead_commits, h.threshold_ms), (3, 7_200_000));
    assert_eq!(h.agent_ids, ["agent-4", "agent-7"]);

    // All zero: the folder holds nothing any more (the agents working there are still named).
    let cleared = event("agora.v1.Event.cleared.bin");
    let Some(Body::WorkspaceHeldChanged(c)) = cleared.body else {
        panic!("not a held folder: {cleared:?}")
    };
    assert_eq!((c.held_paths, c.ahead_commits), (0, 0));
    assert!(c.first_paths.is_empty() && c.oldest_held_ms == 0 && c.ahead_since_ms == 0);
    assert_eq!(c.agent_ids, ["agent-4"]);
}
