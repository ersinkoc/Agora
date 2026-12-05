//! ADR-0155: new wire shapes in existing envelopes. Published fixtures remain independent of these cases.
#![allow(clippy::expect_used)]

use agora_protocol::{v1, FILE_DESCRIPTOR_SET};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn check<M: Message + Default>(pool: &DescriptorPool, name: &str, json: &str, wire: &[u8]) -> M {
    let descriptor = pool.get_message_by_name(name).expect("message descriptor");
    let mut json = serde_json::Deserializer::from_str(json);
    let form = DynamicMessage::deserialize(descriptor.clone(), &mut json).expect("fixture JSON");
    assert_eq!(form.encode_to_vec(), wire, "{name}: JSON encoding");
    let dynamic = DynamicMessage::decode(descriptor, wire).expect("decode fixture");
    assert_eq!(dynamic, form, "{name}: dynamic decoding");
    let typed = M::decode(wire).expect("typed fixture");
    assert_eq!(typed.encode_to_vec(), wire, "{name}: typed encoding");
    typed
}

#[test]
fn team_envelopes_keep_versions_run_ids_and_the_review_link() {
    let pool = DescriptorPool::decode(FILE_DESCRIPTOR_SET).expect("descriptor set");
    macro_rules! fixture {
        ($name:literal, $case:literal) => {
            check(
                &pool,
                concat!("agora.v1.", $name),
                include_str!(concat!(
                    "../../../schema/fixtures/project-team/agora.v1.",
                    $name,
                    ".",
                    $case,
                    ".json"
                )),
                include_bytes!(concat!(
                    "../../../schema/fixtures/project-team/agora.v1.",
                    $name,
                    ".",
                    $case,
                    ".bin"
                )),
            )
        };
    }

    let assign: v1::CommandRequest = fixture!("CommandRequest", "leader");
    let Some(v1::command_request::Command::TeamRoleSet(assign)) = assign.command else {
        panic!("missing team role set");
    };
    assert_eq!(assign.expected_run_id.len(), 16);
    assert_eq!(assign.agent.expect("identity").first_run_id.len(), 16);
    assert_eq!(
        assign.change,
        Some(v1::team_role_set::Change::Role(v1::TeamRole::Leader as i32))
    );

    let unbind: v1::CommandRequest = fixture!("CommandRequest", "unbind");
    let Some(v1::command_request::Command::TeamUnbind(unbind)) = unbind.command else {
        panic!("missing team unbind");
    };
    assert_eq!(unbind.expected_bound_run_id.len(), 16);

    let result: v1::CommandOk = fixture!("CommandOk", "team");
    let Some(v1::command_ok::Result::Team(team)) = result.result else {
        panic!("missing team result");
    };
    let event: v1::Event = fixture!("Event", "replacement");
    let Some(v1::event::Body::TeamChanged(delta)) = event.body else {
        panic!("missing team change");
    };
    assert_eq!(delta.team_version, 9_007_199_254_740_993);
    assert_eq!(delta.team_version, team.team_version);
    assert_eq!(delta.upserted, team.members);
    assert_ne!(
        delta.removed.first(),
        team.members
            .first()
            .and_then(|member| member.agent.as_ref())
    );

    let snapshot: v1::Snapshot = fixture!("Snapshot", "team");
    let projected = &snapshot.team[0];
    assert_eq!(projected.team_version, team.team_version);
    assert_eq!(&projected.members[..1], team.members);
    assert_eq!(snapshot.agents[0].team_role(), v1::TeamRole::Leader);
    let unassigned = &projected.members[1];
    let identity = unassigned.agent.as_ref().expect("unassigned identity");
    let active = &snapshot.agents[1];
    let former = &delta.removed[0];
    assert_eq!(identity.node_id, former.node_id);
    assert_eq!(identity.agent_id, former.agent_id);
    assert_ne!(identity.first_run_id, former.first_run_id);
    assert_ne!(identity.first_run_id, active.run_id);
    assert_eq!(identity.first_run_id.len(), 16);
    assert_eq!(active.run_id.len(), 16);
    assert_eq!(unassigned.role(), v1::TeamRole::Unspecified);
    assert!(unassigned.bound_run_id.is_empty());
    assert_eq!(projected.members.len(), 2, "unverified identity is absent");
    assert_eq!(snapshot.agents[2].agent_id, "node-old/agent-2");
    assert_eq!(snapshot.tasks[1].reviews.as_deref(), Some("task-1"));
}
