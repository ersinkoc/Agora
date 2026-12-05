//! ADR-0086 Amendment C (t-2320): golden fixtures for the hub CLI writers' flush (`CommandRequest.standby_flush` 184,
//! `CommandOk.standby_flush_result` 82, the enums `StandbyFlushAction` and `StandbyFlushOutcome`) in `schema/fixtures/standby-flush/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test standby_flush`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/standby-flush")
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
fn the_flush_round_trips_and_decodes_in_the_typed_message() {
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
    assert_eq!(seen, 5, "one fixture per case");
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

#[test]
fn the_typed_messages_read_the_flush_fields() {
    use v1::command_request::Command;
    for (file, action) in [
        (
            "agora.v1.CommandRequest.standby_flush.bin",
            v1::StandbyFlushAction::UserRemove,
        ),
        (
            "agora.v1.CommandRequest.standby_flush_device_forget.bin",
            v1::StandbyFlushAction::DeviceForget,
        ),
    ] {
        let req = v1::CommandRequest::decode(bin(file).as_slice()).expect("request");
        let Some(Command::StandbyFlush(f)) = req.command else {
            panic!("a standby flush");
        };
        assert_eq!(f.action(), action);
    }
    for (case, outcome) in [
        ("replicated", v1::StandbyFlushOutcome::Replicated),
        ("no_standby", v1::StandbyFlushOutcome::NoStandby),
        ("not_replicated", v1::StandbyFlushOutcome::NotReplicated),
    ] {
        let ok = v1::CommandOk::decode(
            bin(&format!("agora.v1.CommandOk.standby_flush_{case}.bin")).as_slice(),
        )
        .expect("ok");
        let Some(v1::command_ok::Result::StandbyFlushResult(r)) = ok.result else {
            panic!("a flush result");
        };
        assert_eq!(r.outcome(), outcome);
    }
}

/// The numbers ADR-0086 Amendment C gives: an arm moved or renumbered would break every hub CLI writer that asks an older or newer hub.
#[test]
fn the_flush_arms_have_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let field = |message: &str, name: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(name)
            .expect("field")
            .number()
    };
    assert_eq!(field("agora.v1.CommandRequest", "standby_flush"), 184);
    assert_eq!(field("agora.v1.CommandOk", "standby_flush_result"), 82);
    assert_eq!(field("agora.v1.ReplicaHello", "last_event_hash"), 8);
    assert_eq!(field("agora.v1.ReplicaEvents", "head_pos"), 2);
}
