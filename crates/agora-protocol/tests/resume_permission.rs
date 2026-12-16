//! ADR-0060 Amendment B: a successful resume can explain why it omitted a saved permission choice.
#![allow(clippy::expect_used)]

use agora_protocol::v1::{AgentSnapshot, AgentStarted};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

const START: &[u8] =
    include_bytes!("../../../schema/fixtures/resume-permission/agora.v1.AgentStarted.policy.bin");
const SNAPSHOT: &[u8] =
    include_bytes!("../../../schema/fixtures/resume-permission/agora.v1.AgentSnapshot.policy.bin");

#[test]
fn permission_resume_reason_round_trips_in_the_start_and_snapshot() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    for (name, json, bin) in [
        (
            "agora.v1.AgentStarted",
            include_str!(
                "../../../schema/fixtures/resume-permission/agora.v1.AgentStarted.policy.json"
            ),
            START,
        ),
        (
            "agora.v1.AgentSnapshot",
            include_str!(
                "../../../schema/fixtures/resume-permission/agora.v1.AgentSnapshot.policy.json"
            ),
            SNAPSHOT,
        ),
    ] {
        let desc = pool.get_message_by_name(name).expect("message");
        let mut reader = serde_json::Deserializer::from_str(json);
        let msg = DynamicMessage::deserialize(desc, &mut reader).expect("fixture JSON");
        assert_eq!(msg.encode_to_vec(), bin);
    }

    let start = AgentStarted::decode(START).expect("start");
    assert_eq!(
        start.resume_permission_reason.as_deref(),
        Some("policy_forbids")
    );
    assert!(!start.skips_permissions);
    assert_eq!(start.encode_to_vec(), START);

    let snapshot = AgentSnapshot::decode(SNAPSHOT).expect("snapshot");
    assert_eq!(
        snapshot.resume_permission_reason,
        start.resume_permission_reason
    );
    assert!(!snapshot.skips_permissions);
    assert_eq!(snapshot.encode_to_vec(), SNAPSHOT);
}
