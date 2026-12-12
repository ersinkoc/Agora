//! ADR-0163 Amendment A (t-5961, the schema step): golden fixtures for a person's own move of a task to Done or Review
//! (`BoardEdit.finish` 7, `BoardTaskFinish`, `TaskFinishTarget`), the history kinds `MARKED_DONE` 18 and `SENT_TO_REVIEW` 19, and
//! `TaskReview.reported_by_user_id` 7, in `schema/fixtures/board-finish/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is
//! never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test board_finish`. ADR-0163 Amendment B adds the signed finish
//! (`BoardTaskFinish.authorization` 5) and the bytes signed for it (`schema/fixtures/signing/board-finish-v1.json`).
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
fn the_finish_fixtures_round_trip_and_decode_in_the_typed_messages() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let mut seen = 0;
    for entry in std::fs::read_dir(dir("board-finish")).expect("read dir") {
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
    assert_eq!(seen, 6, "one fixture per case");
}

fn finish(name: &str) -> v1::BoardTaskFinish {
    let request =
        v1::CommandRequest::decode(bin("board-finish", name).as_slice()).expect("request");
    let Some(v1::command_request::Command::BoardEdit(edit)) = request.command else {
        panic!("{name}: a board edit");
    };
    let Some(v1::board_edit::Edit::Finish(finish)) = edit.edit else {
        panic!("{name}: a finish");
    };
    finish
}

#[test]
fn the_typed_messages_read_the_move_its_history_and_the_persons_review() {
    use v1::event::Body;
    let done = finish("agora.v1.CommandRequest.mark-done.bin");
    assert_eq!(
        (
            done.task_id.as_str(),
            done.target(),
            done.claim_revision,
            done.reason.as_str()
        ),
        ("t-5", v1::TaskFinishTarget::Done, 3, "Fixed by hand")
    );
    // An open task: no claim was read.
    let review = finish("agora.v1.CommandRequest.send-to-review.bin");
    assert_eq!(
        (review.target(), review.claim_revision),
        (v1::TaskFinishTarget::Review, 0)
    );

    for (name, kind) in [
        (
            "agora.v1.Event.marked-done.bin",
            v1::TaskHistoryKind::MarkedDone,
        ),
        (
            "agora.v1.Event.sent-to-review.bin",
            v1::TaskHistoryKind::SentToReview,
        ),
    ] {
        let event = v1::Event::decode(bin("board-finish", name).as_slice()).expect("event");
        let Some(Body::TaskHistoryRecorded(recorded)) = event.body else {
            panic!("{name}: a history row");
        };
        let entry = recorded.entry.expect("entry");
        assert_eq!(entry.kind(), kind);
        assert_eq!(entry.actor_user_id, "owner");
        assert!(entry.actor_agent_id.is_empty(), "{name}: a person's move");
    }

    let event =
        v1::Event::decode(bin("board-finish", "agora.v1.Event.review-by-person.bin").as_slice())
            .expect("event");
    let Some(Body::TaskReviewChanged(changed)) = event.body else {
        panic!("a review change");
    };
    let review = changed.review.expect("review");
    assert_eq!(review.reported_by_user_id, "owner");
    assert!(review.reporting_agent_id.is_empty());
    assert_eq!(review.state(), v1::TaskReviewState::Pending);
}

/// A window or node from before Amendment A reads an agent's review as it did: the task-review fixture decodes with no person
/// as its reporter.
#[test]
fn an_older_review_has_no_person_as_its_reporter() {
    use v1::event::Body;
    let event = v1::Event::decode(bin("task-review", "agora.v1.Event.pending.bin").as_slice())
        .expect("event");
    let Some(Body::TaskReviewChanged(changed)) = event.body else {
        panic!("a review change");
    };
    let review = changed.review.expect("review");
    assert!(review.reported_by_user_id.is_empty());
    assert_eq!(review.reporting_agent_id, "n/a");
}

/// The numbers Amendment A's schema step reserves: a field moved would break every window and node of another version.
#[test]
fn the_finish_fields_have_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let field = |message: &str, name: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(name)
            .expect("field")
            .number()
    };
    assert_eq!(field("agora.v1.BoardEdit", "finish"), 7);
    assert_eq!(field("agora.v1.BoardTaskFinish", "task_id"), 1);
    assert_eq!(field("agora.v1.BoardTaskFinish", "target"), 2);
    assert_eq!(field("agora.v1.BoardTaskFinish", "claim_revision"), 3);
    assert_eq!(field("agora.v1.BoardTaskFinish", "reason"), 4);
    assert_eq!(field("agora.v1.TaskReview", "reported_by_user_id"), 7);
    assert_eq!(v1::TaskFinishTarget::Done as i32, 1);
    assert_eq!(v1::TaskFinishTarget::Review as i32, 2);
    assert_eq!(v1::TaskHistoryKind::MarkedDone as i32, 18);
    assert_eq!(v1::TaskHistoryKind::SentToReview as i32, 19);
    assert_eq!(
        agora_protocol::handshake::BOARD_FINISH_V1,
        "board.finish.v1"
    );
    assert!(agora_protocol::handshake::NAMED.contains(&"board.finish.v1"));
}

/// ADR-0163 Amendment B: a finish carries the person's device signature (5), and an older finish decodes with none.
#[test]
fn a_signed_finish_carries_its_authorization_and_an_older_one_none() {
    let signed = finish("agora.v1.CommandRequest.mark-done-signed.bin");
    let authorization = signed.authorization.clone().expect("authorization");
    assert_eq!(
        (
            authorization.device_id.as_str(),
            authorization.nonce.as_str(),
            authorization.expires_at_ms,
            authorization.signature.len()
        ),
        (
            "web-1",
            "00112233445566778899aabbccddeeff",
            1_796_327_000_000,
            64
        )
    );
    assert_eq!(
        (
            signed.task_id.as_str(),
            signed.target(),
            signed.claim_revision
        ),
        ("t-5", v1::TaskFinishTarget::Done, 3)
    );
    assert!(finish("agora.v1.CommandRequest.mark-done.bin")
        .authorization
        .is_none());
}

/// ADR-0163 Amendment B: the bytes signed for a finish equal the shared vectors (the node, the terminal client and the window check the
/// same file); with no authorization or no known target there is nothing to sign.
#[test]
fn the_bytes_signed_for_a_finish_equal_the_shared_vectors() {
    let text =
        std::fs::read_to_string(dir("signing").join("board-finish-v1.json")).expect("vectors");
    let vectors: serde_json::Value = serde_json::from_str(&text).expect("json");
    let cases = vectors["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 3);
    let field = |case: &serde_json::Value, key: &str| case[key].as_str().expect(key).to_owned();
    for case in cases {
        let target = match field(case, "target").as_str() {
            "done" => v1::TaskFinishTarget::Done,
            "review" => v1::TaskFinishTarget::Review,
            other => panic!("target {other}"),
        };
        let finish = v1::BoardTaskFinish {
            task_id: field(case, "task"),
            target: target as i32,
            claim_revision: field(case, "claim_revision").parse().expect("revision"),
            reason: field(case, "reason"),
            authorization: Some(v1::DirectoryAuthorization {
                device_id: field(case, "device"),
                nonce: field(case, "nonce"),
                expires_at_ms: field(case, "expires_at_ms").parse().expect("expiry"),
                signature: Vec::new(),
            }),
        };
        let bytes = agora_protocol::board_finish::signed_message(
            &field(case, "writer"),
            &field(case, "project"),
            &finish,
        )
        .expect("bytes");
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, field(case, "hex"), "{}", field(case, "name"));
    }
    let unsigned = v1::BoardTaskFinish {
        task_id: "t-1".into(),
        target: v1::TaskFinishTarget::Done as i32,
        ..Default::default()
    };
    assert!(agora_protocol::board_finish::signed_message("n", "p", &unsigned).is_none());
    let unknown = v1::BoardTaskFinish {
        target: v1::TaskFinishTarget::Unspecified as i32,
        authorization: Some(v1::DirectoryAuthorization::default()),
        ..unsigned
    };
    assert!(agora_protocol::board_finish::signed_message("n", "p", &unknown).is_none());
}
