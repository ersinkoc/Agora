//! ADR-0164 wire and canonical signing fixtures.
#![allow(clippy::unwrap_used)] // unwrap is allowed in tests

use agora_protocol::clipboard::signed_bytes;
use agora_protocol::v1::{
    clipboard_command::Operation, command_request::Command, CommandOk, CommandRequest,
};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

const PUT: &[u8] =
    include_bytes!("../../../schema/fixtures/clipboard/agora.v1.CommandRequest.clip-put.bin");
const LIST: &[u8] =
    include_bytes!("../../../schema/fixtures/clipboard/agora.v1.CommandOk.clip-list.bin");

#[test]
fn clipboard_wire_fixtures_match_json_and_round_trip() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).unwrap();
    for (name, json, bin) in [
        (
            "CommandRequest",
            include_str!(
                "../../../schema/fixtures/clipboard/agora.v1.CommandRequest.clip-put.json"
            ),
            PUT,
        ),
        (
            "CommandOk",
            include_str!("../../../schema/fixtures/clipboard/agora.v1.CommandOk.clip-list.json"),
            LIST,
        ),
    ] {
        let desc = pool
            .get_message_by_name(&format!("agora.v1.{name}"))
            .unwrap();
        let mut reader = serde_json::Deserializer::from_str(json);
        let message = DynamicMessage::deserialize(desc, &mut reader).unwrap();
        assert_eq!(message.encode_to_vec(), bin);
    }
    assert_eq!(CommandRequest::decode(PUT).unwrap().encode_to_vec(), PUT);
    assert_eq!(CommandOk::decode(LIST).unwrap().encode_to_vec(), LIST);
}

#[test]
fn put_proof_covers_the_content_and_each_unique_recipient() {
    let request = CommandRequest::decode(PUT).unwrap();
    let Some(Command::Clipboard(mut clipboard)) = request.command else {
        panic!("expected clipboard command")
    };
    let expected: serde_json::Value = serde_json::from_str(include_str!(
        "../../../schema/fixtures/signing/clipboard-v1.json"
    ))
    .unwrap();
    let signed = signed_bytes(&clipboard).unwrap();
    let hex = signed
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(hex, expected["signed_hex"].as_str().unwrap());

    let Some(Operation::Put(put)) = &mut clipboard.operation else {
        panic!("expected put")
    };
    put.recipients.reverse();
    assert_eq!(signed_bytes(&clipboard).unwrap(), signed);

    let Some(Operation::Put(put)) = &mut clipboard.operation else {
        panic!("expected put")
    };
    put.sealed_body[0] ^= 0x80;
    assert_ne!(signed_bytes(&clipboard).unwrap(), signed);

    let Some(Operation::Put(put)) = &mut clipboard.operation else {
        panic!("expected put")
    };
    put.recipients.push(put.recipients[0].clone());
    assert!(signed_bytes(&clipboard).is_none());
}

/// ADR-0164 Amendment B (t-10571): a remove and its answer on the wire, and the bytes its proof signs (the tag 11, then the item id).
#[test]
fn a_remove_round_trips_and_its_proof_covers_the_item() {
    const REMOVE: &[u8] = include_bytes!(
        "../../../schema/fixtures/clipboard/agora.v1.CommandRequest.clip-remove.bin"
    );
    const REMOVED: &[u8] =
        include_bytes!("../../../schema/fixtures/clipboard/agora.v1.CommandOk.clip-removed.bin");
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).unwrap();
    for (name, json, bin) in [
        (
            "CommandRequest",
            include_str!(
                "../../../schema/fixtures/clipboard/agora.v1.CommandRequest.clip-remove.json"
            ),
            REMOVE,
        ),
        (
            "CommandOk",
            include_str!("../../../schema/fixtures/clipboard/agora.v1.CommandOk.clip-removed.json"),
            REMOVED,
        ),
    ] {
        let desc = pool
            .get_message_by_name(&format!("agora.v1.{name}"))
            .unwrap();
        let mut reader = serde_json::Deserializer::from_str(json);
        let message = DynamicMessage::deserialize(desc, &mut reader).unwrap();
        assert_eq!(message.encode_to_vec(), bin, "{name}");
    }
    assert_eq!(
        CommandRequest::decode(REMOVE).unwrap().encode_to_vec(),
        REMOVE
    );
    assert_eq!(CommandOk::decode(REMOVED).unwrap().encode_to_vec(), REMOVED);

    let Some(Command::Clipboard(mut clipboard)) = CommandRequest::decode(REMOVE).unwrap().command
    else {
        panic!("expected clipboard command")
    };
    let expected: serde_json::Value = serde_json::from_str(include_str!(
        "../../../schema/fixtures/signing/clipboard-v1-remove.json"
    ))
    .unwrap();
    let signed = signed_bytes(&clipboard).unwrap();
    let hex = signed
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(hex, expected["signed_hex"].as_str().unwrap());
    let Some(Operation::Remove(remove)) = &mut clipboard.operation else {
        panic!("expected remove")
    };
    remove.item_id[0] ^= 1;
    assert_ne!(signed_bytes(&clipboard).unwrap(), signed);
}
