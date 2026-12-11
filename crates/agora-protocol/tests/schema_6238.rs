//! t-6238 schema step (the maintainer's decisions 4, 7 and 17 of 2026-12-11): golden fixtures for a machine board's `team_only`
//! (`LocalTaskBoardChanged` 6, `LocalReviewBoardSnapshot` 5) and the hub's `EventRefused` (events stream kind 17, code
//! `hub.event_divergent`) in `schema/fixtures/schema-6238/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited,
//! only added. To create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test schema_6238`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/schema-6238")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.Event" => re::<v1::Event>(bin),
        "agora.v1.LocalReviewBoardSnapshot" => re::<v1::LocalReviewBoardSnapshot>(bin),
        "agora.v1.EventRefused" => re::<v1::EventRefused>(bin),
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
    assert_eq!(seen, 4, "one fixture per case");
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

/// The fields, the frame kind, the capability and the code are numbered and named as posted for t-6238.
#[test]
fn the_new_fields_keep_their_numbers_and_names() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = |message: &str, field: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(field)
            .map(|f| f.number())
    };
    assert_eq!(
        number("agora.v1.LocalTaskBoardChanged", "team_only"),
        Some(6)
    );
    assert_eq!(
        number("agora.v1.LocalReviewBoardSnapshot", "team_only"),
        Some(5)
    );
    assert_eq!(number("agora.v1.EventRefused", "seq"), Some(1));
    assert_eq!(number("agora.v1.EventRefused", "error"), Some(2));
    assert_eq!(agora_protocol::frame::kinds::EVENT_REFUSED, 17);
    // Stream 2's other kinds, so a frame is never read as two messages.
    {
        use agora_protocol::frame::kinds;
        for other in [
            kinds::EVENT,
            kinds::EVENT_ACK,
            kinds::SUBSCRIBE,
            kinds::SNAPSHOT,
            kinds::POSITIONED_EVENT,
            kinds::PAIR_REQUESTED,
            kinds::PAIR_DECIDED,
            kinds::AGENT_ACTIVITY,
            kinds::AGENT_SELF_UPDATE_OUTPUT,
            kinds::REPO_CLONE_PROGRESS,
            kinds::REPLICA_HELLO,
            kinds::REPLICA_WELCOME,
            kinds::REPLICA_REFUSED,
            kinds::REPLICA_EVENTS,
            kinds::REPLICA_SNAPSHOT_CHUNK,
            kinds::REPLICA_TABLE,
            kinds::REPLICA_ACK,
        ] {
            assert_ne!(other, kinds::EVENT_REFUSED);
        }
    }
    assert!(!agora_protocol::frame::kinds::is_replica(
        agora_protocol::frame::kinds::EVENT_REFUSED
    ));
    assert_eq!(
        agora_protocol::handshake::EVENTS_REFUSED_V1,
        "events.refused.v1"
    );
    let code = agora_protocol::ErrorCode::HubEventDivergent;
    assert_eq!(code.as_str(), "hub.event_divergent");
}

/// The typed messages read a team-only board, a board of an older node (no flag: a Review board, as before), the hub's copy of a
/// team-only board, and the hub's refusal with its code and `seq`.
#[test]
fn the_typed_messages_read_the_flag_and_the_refusal() {
    let board = |name: &str| match v1::Event::decode(bin(name).as_slice()).expect("event").body {
        Some(v1::event::Body::LocalTaskBoardChanged(b)) => b,
        other => panic!("not a board change: {other:?}"),
    };
    let team = board("agora.v1.Event.board_team_only.bin");
    assert!(team.team_only);
    assert_eq!(team.state, v1::LocalTaskBoardState::Writable as i32);
    assert!(!board("agora.v1.Event.board_review.bin").team_only);
    let copy = v1::LocalReviewBoardSnapshot::decode(
        bin("agora.v1.LocalReviewBoardSnapshot.team_only.bin").as_slice(),
    )
    .expect("snapshot");
    assert!(copy.team_only);
    assert_eq!(copy.node_id, "laptop");
    let refused = v1::EventRefused::decode(bin("agora.v1.EventRefused.divergent.bin").as_slice())
        .expect("refused");
    assert_eq!(refused.seq, 57);
    let error = refused.error.expect("error");
    assert_eq!(error.code, "hub.event_divergent");
    assert_eq!(
        error.params.get("seq").and_then(|p| p.value.clone()),
        Some(v1::param_value::Value::Int(57))
    );
}
