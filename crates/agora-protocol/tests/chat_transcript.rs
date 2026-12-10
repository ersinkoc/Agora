//! ADR-0168: golden fixtures for a terminal agent's Chat view: the appended field `AgentKind.transcript` (13), and the
//! `CHAT_KIND_NOTICE` entry with the new code `agent.transcript_unavailable` that the view shows when the agent's session file cannot
//! be read. They live in `schema/fixtures/chat-transcript/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never
//! edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test chat_transcript`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/chat-transcript")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.AgentKind" => re::<v1::AgentKind>(bin),
        "agora.v1.ChatEntry" => re::<v1::ChatEntry>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_new_shapes_round_trip_and_decode_in_the_typed_message() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let mut seen = 0;
    for entry in std::fs::read_dir(dir()).expect("read dir") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        seen += 1;
        let file = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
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
fn the_typed_messages_read_the_transcript_fields() {
    let kind =
        v1::AgentKind::decode(bin("agora.v1.AgentKind.transcript.bin").as_slice()).expect("kind");
    assert!(kind.transcript && kind.last_reply);
    let notice =
        v1::ChatEntry::decode(bin("agora.v1.ChatEntry.transcript_unavailable.bin").as_slice())
            .expect("entry");
    assert_eq!(notice.kind, v1::ChatKind::Notice as i32);
    assert_eq!(notice.code, "agent.transcript_unavailable");
    let code = agora_protocol::error::ErrorCode::parse(&notice.code);
    assert_eq!(
        code,
        agora_protocol::error::ErrorCode::AgentTranscriptUnavailable
    );
    assert_eq!(code.params(), &["reason"]);
    // The id is a position (ADR-0168 decision 2): the run's first bound file (ordinal 1) at byte 0.
    assert_eq!(notice.entry_id, 1 << 40);
    assert_eq!(
        notice.params.get("reason").map(String::as_str),
        Some("gone")
    );
}
