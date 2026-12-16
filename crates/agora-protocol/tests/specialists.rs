//! ADR-0185. A specialist statement cannot be replayed as a broader v1 enable.
#![allow(clippy::unwrap_used)] // Test fixtures.
use agora_protocol::{
    flow::{
        decode_record, message_of, specialist_message, specialist_record, FlowShape, StoredFlow,
    },
    v1::*,
};

use prost::Message;

fn pinned() -> SpecialistFlowEnable {
    SpecialistFlowEnable {
        expected_team_version: 6,
        statement: Some(FlowStatement {
            project_id: "p".into(),
            name: "test".into(),
            flow: vec![1],
            flow_sha256: vec![1; 32],
            bindings: vec![FlowRoleBinding {
                slot: "design".into(),
                to: Some(flow_role_binding::To::Agent(TeamAgentIdentity {
                    node_id: "n".into(),
                    agent_id: "a".into(),
                    first_run_id: vec![1; 16],
                })),
            }],
            team_version: 7,
            issued_at_ms: 1000,
            expires_at_ms: 3000,
            nonce: "a".repeat(32),
            signer_device_id: "device".into(),
            signature: vec![0; 64],
            ..Default::default()
        }),
        pins: vec![SpecialistFlowBinding {
            slot: "design".into(),
            role: Some(SpecialistRevision { id: 2, revision: 4 }),
            run_id: vec![3; 16],
        }],
    }
}

// The window reads the same bytes in flowEnable.test.ts. This is the signing input, not a protobuf encoding.
#[test]
fn the_window_and_writer_sign_the_same_specialist_message() {
    let bytes = specialist_message(&pinned(), 1000).unwrap();
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, include_str!("specialist-enable.hex").trim());
}

#[test]
fn the_signature_covers_the_exact_revision_slot_agent_and_run() {
    let mut e = pinned();
    let original = specialist_message(&e, 1000).unwrap();
    assert_ne!(original, message_of(e.statement.as_ref().unwrap()));
    e.pins[0].role.as_mut().unwrap().revision = 5;
    assert_ne!(original, specialist_message(&e, 1000).unwrap());
    e = pinned();
    e.pins[0].run_id[0] = 4;
    assert_ne!(original, specialist_message(&e, 1000).unwrap());
    e = pinned();
    e.statement.as_mut().unwrap().bindings[0].to =
        Some(flow_role_binding::To::Role(TeamRole::Developer as i32));
    assert_eq!(specialist_message(&e, 1000), Err(FlowShape::Invalid));
}

#[test]
fn refuses_missing_stale_future_or_unknown_pins_before_verification() {
    let invalid =
        |e: &SpecialistFlowEnable| assert_eq!(specialist_message(e, 1000), Err(FlowShape::Invalid));
    let mut e = pinned();
    e.pins.clear();
    invalid(&e);
    e = pinned();
    e.expected_team_version = 4;
    invalid(&e);
    e = pinned();
    e.pins[0].role.as_mut().unwrap().revision = 7;
    invalid(&e);
    e = pinned();
    e.pins[0].slot = "other".into();
    invalid(&e);
    e = pinned();
    e.pins[0].run_id.pop();
    invalid(&e);
    assert_eq!(specialist_message(&pinned(), 3000), Err(FlowShape::Expired));
}

#[test]
fn signed_enable_and_its_owner_event_keep_the_same_pin() {
    use prost_reflect::{DescriptorPool, DynamicMessage};
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures");
    for (name, field, tag) in [
        ("CommandRequest", "specialist_flow_enable", 231),
        ("FlowChanged", "specialist_pins", 9),
    ] {
        let desc = pool
            .get_message_by_name(&format!("agora.v1.{name}"))
            .unwrap();
        let added = desc.get_field_by_name(field).unwrap();
        assert_eq!(added.number(), tag);
        let old = std::fs::read(root.join(format!("v1/agora.v1.{name}.bin"))).unwrap();
        assert!(!DynamicMessage::decode(desc.clone(), old.as_slice())
            .unwrap()
            .has_field(&added));
        let path = root.join("specialist-flow").join(name);
        let json = std::fs::read_to_string(path.with_extension("json")).unwrap();
        let bytes =
            DynamicMessage::deserialize(desc, &mut serde_json::Deserializer::from_str(&json))
                .unwrap()
                .encode_to_vec();
        let bin = path.with_extension("bin");
        if std::env::var_os("AGORA_WRITE_FIXTURES").is_some() && !bin.exists() {
            std::fs::write(&bin, &bytes).unwrap();
        }
        assert_eq!(std::fs::read(bin).unwrap(), bytes);
        let pins = if name == "CommandRequest" {
            let req = CommandRequest::decode(bytes.as_slice()).unwrap();
            let Some(command_request::Command::SpecialistFlowEnable(enable)) = req.command else {
                panic!("wrong command")
            };
            assert_eq!(enable.expected_team_version, 6);
            enable.pins
        } else {
            FlowChanged::decode(bytes.as_slice())
                .unwrap()
                .specialist_pins
        };
        assert_eq!(pins, pinned().pins);
    }
}

#[test]
fn stored_flow_keeps_the_entire_signed_enable_and_legacy_statements() {
    let enable = pinned();
    let statement = enable.statement.clone().unwrap();
    let legacy = statement.encode_to_vec();
    assert_eq!(
        decode_record(&legacy),
        Some(StoredFlow::Ordinary(statement))
    );
    let stored = specialist_record(&enable);
    assert_eq!(decode_record(&stored), Some(StoredFlow::Specialist(enable)));
}

#[test]
fn record_readers_keep_the_pins_only_for_complete_specialist_records() {
    use agora_protocol::flow::{record_parts, record_pins};
    let enable = pinned();
    let statement = enable.statement.clone().unwrap();
    let mut stored = specialist_record(&enable);
    assert_eq!(
        record_parts(&stored),
        Some((statement.clone(), Some(enable.clone())))
    );
    assert_eq!(record_pins(&stored), enable.pins);
    assert!(record_pins(&statement.encode_to_vec()).is_empty());
    stored.pop();
    assert_eq!(record_parts(&stored), None);
    assert!(record_pins(&stored).is_empty());
}

#[test]
fn record_limit_counts_even_fields_skipped_by_the_ordinary_decoder() {
    let statement = pinned().statement.unwrap();
    let limit = agora_protocol::flow::MAX_FLOW_BYTES + 16 * 1024;
    for size in [limit, limit + 1] {
        let mut record = statement.encode_to_vec();
        // An unknown bytes field keeps the decoded statement identical at both sizes.
        // Field 1000 takes two bytes and the length at this size takes three.
        let padding = vec![0_u8; size - record.len() - 5];
        prost::encoding::bytes::encode(1000, &padding, &mut record);
        assert_eq!(record.len(), size);
        assert_eq!(FlowStatement::decode(record.as_slice()).unwrap(), statement);
        assert_eq!(
            decode_record(&record),
            (size == limit).then(|| StoredFlow::Ordinary(statement.clone()))
        );
    }
}

#[test]
fn stored_flow_refuses_partial_or_unknown_records() {
    let mut enable = pinned();
    let mut record = specialist_record(&enable);
    for end in 0..record.len() {
        assert!(decode_record(&record[..end]).is_none(), "prefix {end}");
    }
    record[1] = 2;
    assert!(decode_record(&record).is_none());
    let mut duplicate = specialist_record(&enable);
    duplicate.extend_from_slice(&[0x18, 6]); // second expected_team_version
    assert!(decode_record(&duplicate).is_none());
    enable.pins.clear();
    assert!(decode_record(&specialist_record(&enable)).is_none());
    let mut legacy = enable.statement.unwrap();
    legacy.signature.clear();
    assert!(decode_record(&legacy.encode_to_vec()).is_none());
    assert!(decode_record(&vec![
        1;
        agora_protocol::flow::MAX_FLOW_BYTES + 16 * 1024 + 1
    ])
    .is_none());
}
