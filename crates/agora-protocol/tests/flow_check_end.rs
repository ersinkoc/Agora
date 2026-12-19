//! ADR-0191's schema step (t-11005): the golden fixture for the writer's end of a check it no longer waits for
//! (`CommandRequest.flow_check_end`, `FlowCheckEnd`) in `schema/fixtures/flow-check-end/` as `agora.v1.<Message>.<case>.json` plus
//! `.bin`. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test flow_check_end`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::handshake;
use agora_protocol::v1::{self, command_request};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/flow-check-end")
}

#[test]
fn the_check_end_fixture_round_trips_and_decodes_in_the_typed_message() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let mut seen = Vec::new();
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
        let decoded = DynamicMessage::decode(desc, bin.as_slice()).expect("decode bin");
        assert_eq!(decoded.encode_to_vec(), bin, "{path:?}: re-encode differs");
        let typed = match message.as_str() {
            "agora.v1.CommandRequest" => v1::CommandRequest::decode(bin.as_slice())
                .expect("typed")
                .encode_to_vec(),
            other => panic!("{file}: unexpected message {other}"),
        };
        assert_eq!(typed, bin, "{path:?}: typed re-encode differs");
        seen.push(file);
    }
    seen.sort();
    assert_eq!(seen, ["agora.v1.CommandRequest.check_end.json"]);
}

/// The ADR's numbers: the request arm 233 and the message's fields 1 to 3, with the `FlowCheckRun` fixture's flow and run id; and the
/// capability word, named and offered by nobody yet.
#[test]
fn the_check_end_reads_as_the_arm_and_fields_the_adr_gives() {
    let bin = std::fs::read(dir().join("agora.v1.CommandRequest.check_end.bin")).expect("bin");
    let req = v1::CommandRequest::decode(bin.as_slice()).expect("decode");
    let Some(command_request::Command::FlowCheckEnd(end)) = req.command else {
        panic!("{:?}", req.command);
    };
    assert_eq!(end.project_id, "github.com/acme/shop");
    assert_eq!(end.flow_sha256.len(), 32);
    assert_eq!(end.run_id, (0x10..0x20).collect::<Vec<u8>>());
    // The `FlowCheckRun` fixture names the same flow and run.
    let run =
        std::fs::read(dir().join("../flow/agora.v1.CommandRequest.check_run.bin")).expect("run");
    let Some(command_request::Command::FlowCheckRun(run)) =
        v1::CommandRequest::decode(run.as_slice())
            .expect("decode run")
            .command
    else {
        panic!("check run fixture");
    };
    assert_eq!(
        (&end.flow_sha256, &end.run_id),
        (&run.flow_sha256, &run.run_id)
    );

    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let arm = pool
        .get_message_by_name("agora.v1.CommandRequest")
        .expect("request")
        .get_field_by_name("flow_check_end")
        .expect("arm");
    assert_eq!(arm.number(), 233);
    let msg = pool
        .get_message_by_name("agora.v1.FlowCheckEnd")
        .expect("message");
    let fields: Vec<(String, u32)> = msg
        .fields()
        .map(|f| (f.name().to_string(), f.number()))
        .collect();
    assert_eq!(
        fields,
        [
            ("project_id".to_string(), 1),
            ("flow_sha256".to_string(), 2),
            ("run_id".to_string(), 3)
        ]
    );
    assert_eq!(handshake::FLOW_CHECK_END_V1, "flow.check_end.v1");
    assert!(handshake::NAMED.contains(&handshake::FLOW_CHECK_END_V1));
}
