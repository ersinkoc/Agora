//! ADR-0130 Amendment B: `TaskDispatch.dispatch_ref` and `BoardCall.dispatch_ref` are additive. The published fixtures (written before the
//! fields existed, never edited) decode with no reference, and the new fields and messages round-trip.
#![allow(clippy::unwrap_used)]

use agora_protocol::v1;
use prost::Message;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../schema/fixtures/v1/agora.v1.{name}.bin")),
    )
    .unwrap()
}

#[test]
fn older_dispatches_and_board_calls_carry_no_reference_and_the_new_fields_round_trip() {
    assert!(v1::TaskDispatch::decode(fixture("TaskDispatch").as_slice())
        .unwrap()
        .dispatch_ref
        .is_empty());
    assert!(v1::BoardCall::decode(fixture("BoardCall").as_slice())
        .unwrap()
        .dispatch_ref
        .is_empty());
    let d = v1::TaskDispatch {
        leader_transfer: None,
        flow_give: None,
        leader_give: None,
        replace_claim_revision: 0,
        local_board_node_id: String::new(),
        project_id: "p".into(),
        task_id: "t1".into(),
        agent_id: "a".into(),
        by_user: "u".into(),
        dispatch_ref: vec![9; 24],
    };
    assert_eq!(
        v1::TaskDispatch::decode(d.encode_to_vec().as_slice()).unwrap(),
        d
    );
    let c = v1::BoardCall {
        project_id: "p".into(),
        tool: "task_claim".into(),
        arguments_json: "{\"task_id\":\"t1\"}".into(),
        from_agent: "a".into(),
        from_run_id: vec![7; 16],
        dispatch_ref: vec![9; 24],
        ..Default::default()
    };
    assert_eq!(
        v1::BoardCall::decode(c.encode_to_vec().as_slice()).unwrap(),
        c
    );
    let page = v1::PersonalNoticesPageResult {
        notices: vec![v1::PersonalNotice {
            notice_id: "n1".into(),
            project_id: "p".into(),
            task_id: "t1".into(),
            report_revision: 2,
            accepted_ms: 10,
            created_ms: 11,
            by_leader: false,
        }],
        more: false,
        flow_messages: Vec::new(),
    };
    assert_eq!(
        v1::PersonalNoticesPageResult::decode(page.encode_to_vec().as_slice()).unwrap(),
        page
    );
}
