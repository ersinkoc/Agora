//! The schema step of 2026-12-29 (docs/reviews/2026-12-29-schema-step-supplement.md): golden fixtures in `schema/fixtures/decisions-1229/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`, the numbers the table gives, what an older reader makes of the new parts, and the signed
//! bytes of `schema/fixtures/signing/local-task-review-v2.json`, which a separate implementation wrote from the layout. A fixture is never
//! edited, only added. To create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test
//! decisions_1229`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::handshake as cap;
use agora_protocol::local_review::{
    return_note_ok, signed_message, signed_message_v2, RETURN_NOTE_MAX_BYTES,
};
use agora_protocol::v1::{self, command_request::Command, event::Body, TaskReviewDecision};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/decisions-1229")
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.ChatEntry" => re::<v1::ChatEntry>(bin),
        "agora.v1.Event" => re::<v1::Event>(bin),
        "agora.v1.CommandRequest" => re::<v1::CommandRequest>(bin),
        "agora.v1.CommandResponse" => re::<v1::CommandResponse>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
    assert_eq!(seen, 10, "one fixture per case");
}

fn command(case: &str) -> Command {
    let file = bin(&format!("agora.v1.CommandRequest.{case}.bin"));
    let request = v1::CommandRequest::decode(file.as_slice()).expect("request");
    request.command.expect("command")
}

/// `message` without the fields an older program does not know, as that program reads it.
fn without(message: &str, bytes: &[u8], unknown: &[u32]) -> Vec<u8> {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let desc = pool.get_message_by_name(message).expect("message");
    let mut m = DynamicMessage::decode(desc, bytes).expect("decode");
    for n in unknown {
        m.clear_field_by_number(*n);
    }
    m.encode_to_vec()
}

/// An older hub takes the decision and never sees the words: why a window sends them only where `board.review_note.v1` is stated.
#[test]
fn an_older_reader_does_not_see_a_returns_words() {
    let Command::TaskReviewDecide(whole) = command("review-return-words") else {
        panic!("a decision");
    };
    assert_eq!(whole.return_note, "The test for an empty list is missing.");
    let old = without("agora.v1.TaskReviewDecide", &whole.encode_to_vec(), &[5]);
    let old = v1::TaskReviewDecide::decode(old.as_slice()).expect("old");
    assert!(old.return_note.is_empty());
    assert_eq!(old.decision(), TaskReviewDecision::Return);
}

/// Words are signed under a domain of their own; the bytes of v1 never stand for a request that has them, nor the other way round.
#[test]
fn a_returns_words_are_never_outside_the_signature() {
    let Command::LocalTaskReviewDecide(whole) = command("local-review-return-words") else {
        panic!("a decision");
    };
    assert_eq!(signed_message("laptop", &whole), None);
    let with = signed_message_v2("laptop", &whole).expect("v2");
    let mut plain = whole.clone();
    plain.return_note.clear();
    assert_eq!(signed_message_v2("laptop", &plain), None);
    let v1 = signed_message("laptop", &plain).expect("v1");
    assert!(v1.starts_with(b"agora-local-task-review-v1\0"));
    assert!(with.starts_with(b"agora-local-task-review-v2\0"));
    let mut accept = whole;
    accept.decision = TaskReviewDecision::Accept as i32;
    assert_eq!(signed_message_v2("laptop", &accept), None);
}

#[test]
fn which_words_a_return_may_have() {
    let back = TaskReviewDecision::Return;
    let most = "a".repeat(RETURN_NOTE_MAX_BYTES);
    assert!(return_note_ok("", back) && return_note_ok("", TaskReviewDecision::Accept));
    assert!(return_note_ok("one\ntwo ☕", back) && return_note_ok(&most, back));
    assert!(!return_note_ok(&format!("{most}a"), back));
    // Bytes, not letters.
    assert!(!return_note_ok(&"☕".repeat(400), back));
    for bad in ["\u{1b}[2J", "a\rb", "a\tb", "a\0", "\u{85}"] {
        assert!(!return_note_ok(bad, back), "{bad:?}");
    }
    assert!(!return_note_ok("words", TaskReviewDecision::Accept));
    assert!(!return_note_ok("words", TaskReviewDecision::Unspecified));
}

/// What an older sender does not say reads as "not said"; a reason an older reader does not know reads as the general one.
#[test]
fn what_is_not_said_is_not_known() {
    let read = |case: &str| {
        let file = bin(&format!("agora.v1.Event.{case}.bin"));
        v1::Event::decode(file.as_slice()).expect("event").body
    };
    let Some(Body::TaskChanged(card)) = read("task-reviews") else {
        panic!("a card");
    };
    assert_eq!(card.reviews.as_deref(), Some("t-30"));
    assert_eq!(v1::TaskChanged::default().reviews, None);
    // A machine's own board says it in its row: its cards reach a window in no other message.
    let Some(Body::LocalTaskBoardChanged(board)) = read("local-task-reviews") else {
        panic!("a machine's own card");
    };
    let Some(v1::local_task_board_changed::Task::Upsert(row)) = board.task else {
        panic!("a row");
    };
    assert_eq!(row.reviews.as_deref(), Some("t-2"));
    assert_eq!(v1::LocalTaskBoardRow::default().reviews, None);
    let Some(Body::TaskHistoryRecorded(h)) = read("task-not-delivered") else {
        panic!("a history row");
    };
    let mut row = h.entry.expect("entry");
    assert_eq!(row.reason(), v1::DispatchFailureReason::NotDelivered);
    row.reason = 6;
    assert_eq!(row.reason(), v1::DispatchFailureReason::Unspecified);
}

#[test]
fn the_fields_have_the_numbers_the_table_gives_them() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    for (message, field, number) in [
        ("TaskChanged", "reviews", 8),
        ("LocalTaskBoardRow", "reviews", 13),
        ("TaskReviewDecide", "return_note", 5),
        ("LocalTaskReviewDecide", "return_note", 6),
        ("CommandRequest", "agent_image_read", 245),
        ("CommandOk", "agent_image_read", 120),
        ("AgentImageRead", "agent_id", 1),
        ("AgentImageRead", "attachment_id", 2),
        ("AgentImageRead", "index", 3),
        ("AgentImageReadResult", "mime", 1),
        ("AgentImageReadResult", "size", 2),
        ("AgentImageReadResult", "total", 3),
        ("AgentImageReadResult", "data", 4),
    ] {
        let name = format!("agora.v1.{message}");
        let message = pool.get_message_by_name(&name).expect("message");
        let found = message.get_field_by_name(field).expect(field).number();
        assert_eq!(found, number, "{name}.{field}");
    }
    assert_eq!(v1::DispatchFailureReason::NotDelivered as i32, 5);
    // Held for ADR-0206, which is not decided; and `TaskReview` keeps no words of a Return (the maintainer has not answered).
    for (message, number) in [
        ("CommandRequest", 239),
        ("CommandOk", 115),
        ("TaskReview", 8),
    ] {
        let message = pool
            .get_message_by_name(&format!("agora.v1.{message}"))
            .expect("message");
        assert!(message.get_field(number).is_none(), "{number}");
    }
    for (word, name) in [
        (cap::BOARD_REVIEW_NOTE_V1, "board.review_note.v1"),
        (cap::CHAT_IMAGE_READ_V1, "chat.image_read.v1"),
        (cap::FLOW_STOP_TASK_V1, "flow.stop_task.v1"),
        (cap::TASK_NOT_DELIVERED_V1, "task.not_delivered.v1"),
    ] {
        assert_eq!(word, name);
        assert!(cap::NAMED.contains(&word), "{word}");
    }
}

#[test]
fn the_signed_bytes_follow_the_documented_layout() {
    let path = dir().join("../signing/local-task-review-v2.json");
    let text = std::fs::read_to_string(path).expect("fixture");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    let cases = doc["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 2);
    for c in cases {
        let s = |k: &str| c[k].as_str().expect(k).to_string();
        assert_eq!(s("decision"), "return");
        let request = v1::LocalTaskReviewDecide {
            project_id: s("project"),
            task_id: s("task"),
            report_revision: s("report_revision").parse().expect("revision"),
            decision: TaskReviewDecision::Return as i32,
            authorization: Some(v1::DirectoryAuthorization {
                device_id: s("device"),
                nonce: s("nonce"),
                expires_at_ms: s("expires_at_ms").parse().expect("expiry"),
                signature: Vec::new(),
            }),
            return_note: s("return_note"),
        };
        let bytes = signed_message_v2(&s("writer"), &request).expect("bytes");
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, s("hex"), "{}", s("name"));
    }
}
