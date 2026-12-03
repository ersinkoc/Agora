//! ADR-0150: golden fixtures for the fields appended for "Copy last reply": `CommandRequest.agent_last_reply` (178),
//! `CommandOk.agent_last_reply` (78) and `AgentKind.last_reply` (10). The new messages' own fixtures are in `schema/fixtures/v1`; these
//! live in `schema/fixtures/last-reply/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To
//! create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test last_reply`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/last-reply")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.CommandRequest" => re::<v1::CommandRequest>(bin),
        "agora.v1.CommandOk" => re::<v1::CommandOk>(bin),
        "agora.v1.AgentKind" => re::<v1::AgentKind>(bin),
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
    assert_eq!(seen, 3, "one fixture per case");
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

#[test]
fn the_typed_messages_read_the_last_reply_fields() {
    use v1::command_request::Command;
    let req =
        v1::CommandRequest::decode(bin("agora.v1.CommandRequest.agent_last_reply.bin").as_slice())
            .expect("request");
    let Some(Command::AgentLastReply(q)) = req.command else {
        panic!("a last reply request");
    };
    assert_eq!(q.agent_id, "agent-1");
    let ok = v1::CommandOk::decode(bin("agora.v1.CommandOk.agent_last_reply.bin").as_slice())
        .expect("ok");
    let Some(v1::command_ok::Result::AgentLastReply(r)) = ok.result else {
        panic!("a last reply");
    };
    assert!(r.text.contains("src/parser.rs") && !r.cut && r.at_ms == 1_700_000_020_000);
    let kind =
        v1::AgentKind::decode(bin("agora.v1.AgentKind.last_reply.bin").as_slice()).expect("kind");
    assert!(kind.last_reply);
}
