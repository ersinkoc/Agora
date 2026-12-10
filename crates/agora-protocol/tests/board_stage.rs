//! ADR-0163 (t-5512, the schema step): golden fixtures for To do (`TaskStage`, `TaskFields.stage` 9, `BoardTaskCreate.stage` 6,
//! `BoardTaskChange.stage` 7), Blocked (`TaskFields.waits` 10), Reopen (`BoardEdit.reopen` 6, `BoardTaskReopen`) and the history kinds
//! `STAGED` 16 and `REOPENED` 17, in `schema/fixtures/board-stage/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never
//! edited, only added. To create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test board_stage`.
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
        "agora.v1.CommandRequest" => re::<v1::CommandRequest>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_stage_fixtures_round_trip_and_decode_in_the_typed_messages() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let mut seen = 0;
    for entry in std::fs::read_dir(dir("board-stage")).expect("read dir") {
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
    assert_eq!(seen, 8, "one fixture per case");
}

fn edit(name: &str) -> v1::board_edit::Edit {
    let request = v1::CommandRequest::decode(bin("board-stage", name).as_slice()).expect("request");
    let Some(v1::command_request::Command::BoardEdit(edit)) = request.command else {
        panic!("{name}: a board edit");
    };
    edit.edit.expect("an edit")
}

#[test]
fn the_typed_messages_read_the_stage_waits_and_reopen() {
    use v1::board_edit::Edit;
    use v1::event::Body;
    let todo = v1::TaskStage::Todo as i32;
    let Edit::Create(create) = edit("agora.v1.CommandRequest.create-todo.bin") else {
        panic!("a create");
    };
    assert_eq!(create.stage, todo);
    let Edit::Change(change) = edit("agora.v1.CommandRequest.stage.bin") else {
        panic!("a change");
    };
    assert_eq!(change.stage, Some(todo));
    assert!(change.title.is_none() && change.priority.is_none() && !change.set_labels);
    // Back to the Backlog is the unspecified stage sent explicitly: `optional` tells it from "not changed".
    let Edit::Change(back) = edit("agora.v1.CommandRequest.to-backlog.bin") else {
        panic!("a change");
    };
    assert_eq!(back.stage, Some(0));
    let Edit::Reopen(reopen) = edit("agora.v1.CommandRequest.reopen.bin") else {
        panic!("a reopen");
    };
    assert_eq!((reopen.task_id.as_str(), reopen.stage), ("t-4", todo));

    let event = v1::Event::decode(bin("board-stage", "agora.v1.Event.fields.bin").as_slice())
        .expect("event");
    let Some(Body::TaskFieldsChanged(changed)) = event.body else {
        panic!("a fields change");
    };
    let fields = changed.fields.expect("fields");
    assert_eq!(
        (fields.stage, fields.waits, fields.waits_on_archived),
        (todo, true, false)
    );
    for (name, kind) in [
        ("agora.v1.Event.reopened.bin", v1::TaskHistoryKind::Reopened),
        ("agora.v1.Event.staged.bin", v1::TaskHistoryKind::Staged),
    ] {
        let event = v1::Event::decode(bin("board-stage", name).as_slice()).expect("event");
        let Some(Body::TaskHistoryRecorded(recorded)) = event.body else {
            panic!("{name}: a history row");
        };
        assert_eq!(recorded.entry.expect("entry").kind(), kind);
    }
    let snapshot =
        v1::Snapshot::decode(bin("board-stage", "agora.v1.Snapshot.fields.bin").as_slice())
            .expect("snapshot");
    let fields = snapshot.tasks[0].fields.clone().expect("fields");
    assert_eq!((fields.stage, fields.waits), (todo, true));
}

/// A window or node from before ADR-0163 reads the board as it did: the fields fixture of the board edit step decodes with the
/// Backlog stage and no wait, and the older one in this step decodes in it unchanged (unknown fields aside).
#[test]
fn older_fields_read_as_the_backlog_and_not_waiting() {
    use v1::event::Body;
    let event =
        v1::Event::decode(bin("board-edit", "agora.v1.Event.archived-dependency.bin").as_slice())
            .expect("event");
    let Some(Body::TaskFieldsChanged(changed)) = event.body else {
        panic!("a fields change");
    };
    let fields = changed.fields.expect("fields");
    assert_eq!((fields.stage, fields.waits), (0, false));
    assert!(fields.waits_on_archived);
}

/// The numbers ADR-0163's schema step reserves: a field moved would break every window and node of another version.
#[test]
fn the_stage_fields_have_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let field = |message: &str, name: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(name)
            .expect("field")
            .number()
    };
    assert_eq!(field("agora.v1.TaskFields", "stage"), 9);
    assert_eq!(field("agora.v1.TaskFields", "waits"), 10);
    assert_eq!(field("agora.v1.BoardTaskCreate", "stage"), 6);
    assert_eq!(field("agora.v1.BoardTaskChange", "stage"), 7);
    assert_eq!(field("agora.v1.BoardEdit", "reopen"), 6);
    assert_eq!(field("agora.v1.BoardTaskReopen", "task_id"), 1);
    assert_eq!(field("agora.v1.BoardTaskReopen", "stage"), 2);
    assert_eq!(v1::TaskStage::Todo as i32, 1);
    assert_eq!(v1::TaskHistoryKind::Staged as i32, 16);
    assert_eq!(v1::TaskHistoryKind::Reopened as i32, 17);
    assert_eq!(agora_protocol::handshake::BOARD_STAGE_V1, "board.stage.v1");
    assert!(agora_protocol::handshake::NAMED.contains(&"board.stage.v1"));
}
