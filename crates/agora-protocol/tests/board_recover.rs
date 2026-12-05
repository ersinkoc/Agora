//! ADR-0039 Amendment E (t-2319): golden fixtures for the owner's board recovery (`CommandRequest.board_recover` 185,
//! `CommandOk.board_recover` 83, the enum `BoardRecoverAction` with its note's STATUS) in `schema/fixtures/board-recover/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test board_recover`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/board-recover")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.CommandRequest" => re::<v1::CommandRequest>(bin),
        "agora.v1.CommandOk" => re::<v1::CommandOk>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_recovery_round_trips_and_decodes_in_the_typed_message() {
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
    assert_eq!(seen, 6, "one fixture per case");
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

#[test]
fn the_typed_messages_read_the_recovery_fields() {
    use v1::command_request::Command;
    const SHA: &str = "5c1c2d1f0e3b4a5968778695a4b3c2d1e0f1a2b3c4d5e6f708192a3b4c5d6e7f";
    for (case, action) in [
        ("export", v1::BoardRecoverAction::Export),
        ("reset", v1::BoardRecoverAction::Reset),
        ("status", v1::BoardRecoverAction::Status),
    ] {
        let req = v1::CommandRequest::decode(
            bin(&format!("agora.v1.CommandRequest.board_recover_{case}.bin")).as_slice(),
        )
        .expect("request");
        let Some(Command::BoardRecover(r)) = req.command else {
            panic!("a board recovery");
        };
        assert_eq!(
            (r.action(), r.project_id.as_str()),
            (action, "github.com/acme/app")
        );
        match action {
            v1::BoardRecoverAction::Export => assert_eq!(r.offset, 524_288),
            v1::BoardRecoverAction::Reset => assert_eq!(r.expected_sha256, SHA),
            _ => assert_eq!((r.offset, r.expected_sha256.as_str()), (0, "")),
        }
    }
    let ok = |case: &str| {
        let ok = v1::CommandOk::decode(
            bin(&format!("agora.v1.CommandOk.board_recover_{case}.bin")).as_slice(),
        )
        .expect("ok");
        let Some(v1::command_ok::Result::BoardRecover(r)) = ok.result else {
            panic!("a recovery result");
        };
        r
    };
    let export = ok("export");
    assert_eq!(
        (
            export.total_bytes,
            export.sha256.as_str(),
            export.chunk.as_slice(),
            export.next_offset
        ),
        (524_298, SHA, br#"{"next":2}"#.as_slice(), 0)
    );
    let reset = ok("reset");
    assert_eq!(
        (reset.kept_copies, reset.set_aside_at_ms),
        (3, 1_796_490_000_000)
    );
    let status = ok("status");
    assert_eq!(
        (
            status.total_bytes,
            status.sha256.as_str(),
            status.chunk.len()
        ),
        (524_298, SHA, 0)
    );
}

/// The numbers ADR-0039 Amendment E gives: an arm moved or renumbered would break every window that recovers a board on another hub.
#[test]
fn the_recovery_arms_have_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let message = |name: &str| pool.get_message_by_name(name).expect("message");
    let field = |m: &str, name: &str| message(m).get_field_by_name(name).expect("field").number();
    assert_eq!(field("agora.v1.CommandRequest", "board_recover"), 185);
    assert_eq!(field("agora.v1.CommandOk", "board_recover"), 83);
    for (name, number) in [
        ("project_id", 1),
        ("action", 2),
        ("offset", 3),
        ("expected_sha256", 4),
    ] {
        assert_eq!(field("agora.v1.BoardRecover", name), number);
    }
    for (name, number) in [
        ("total_bytes", 1),
        ("sha256", 2),
        ("chunk", 3),
        ("next_offset", 4),
        ("kept_copies", 5),
        ("set_aside_at_ms", 6),
    ] {
        assert_eq!(field("agora.v1.BoardRecoverResult", name), number);
    }
    let action = pool
        .get_enum_by_name("agora.v1.BoardRecoverAction")
        .expect("enum");
    for (name, number) in [
        ("BOARD_RECOVER_ACTION_UNSPECIFIED", 0),
        ("BOARD_RECOVER_ACTION_EXPORT", 1),
        ("BOARD_RECOVER_ACTION_RESET", 2),
        ("BOARD_RECOVER_ACTION_STATUS", 3),
    ] {
        assert_eq!(
            action.get_value_by_name(name).expect("value").number(),
            number
        );
    }
}
