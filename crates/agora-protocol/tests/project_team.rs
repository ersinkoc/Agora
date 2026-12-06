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

#[test]
fn the_supplement_carries_identity_and_preserves_a_nonzero_empty_team() {
    let pool = DescriptorPool::decode(FILE_DESCRIPTOR_SET).expect("descriptor set");
    macro_rules! transfer {
        ($name:literal, $case:literal) => {
            check(
                &pool,
                concat!("agora.v1.", $name),
                include_str!(concat!(
                    "../../../schema/fixtures/team-transfer/agora.v1.",
                    $name,
                    ".",
                    $case,
                    ".json"
                )),
                include_bytes!(concat!(
                    "../../../schema/fixtures/team-transfer/agora.v1.",
                    $name,
                    ".",
                    $case,
                    ".bin"
                )),
            )
        };
    }

    let start: v1::AgentStarted = transfer!("AgentStarted", "resumed");
    let snapshot: v1::Snapshot = transfer!("Snapshot", "owner");
    let agent = &snapshot.agents[0];
    assert_eq!(agent.first_run_id, start.first_run_id);
    assert_eq!(agent.run_id, start.run_id);
    assert_ne!(agent.first_run_id, agent.run_id);
    assert!(snapshot.team.is_empty());
    assert_eq!(agent.team_role(), v1::TeamRole::Unspecified);

    let result: v1::BoardJoinV2Result = transfer!("BoardJoinV2Result", "team");
    assert_eq!(result.tasks[1].reviews.as_deref(), Some("task-1"));
    let team = result.team.expect("frozen team");
    assert_eq!(team.team_version, 9);
    assert!(team.members.is_empty());

    let old = v1::CommandOk::decode(
        include_bytes!("../../../schema/fixtures/board-join-v2/agora.v1.CommandOk.prepared.bin")
            .as_slice(),
    )
    .expect("legacy board join");
    let Some(v1::command_ok::Result::BoardJoinV2(old)) = old.result else {
        panic!("missing legacy board join result");
    };
    assert!(old.team.is_none());
    assert!(old.tasks.iter().all(|task| task.reviews.is_none()));
}

/// ADR-0155 slice 2a-2 supplement: a node's full statement of its local board's team (`TeamChanged.full` = 8) is the whole team at
/// its version with no removals, and a published delta reads as a delta. The `.bin` was written from the JSON once with
/// `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test project_team` (an existing file is never overwritten).
#[test]
fn a_full_statement_is_the_whole_team_and_a_delta_stays_a_delta() {
    let pool = DescriptorPool::decode(FILE_DESCRIPTOR_SET).expect("descriptor set");
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/team-full");
    let json = std::fs::read_to_string(dir.join("agora.v1.Event.full.json")).expect("fixture JSON");
    let bin = dir.join("agora.v1.Event.full.bin");
    if std::env::var_os("AGORA_WRITE_FIXTURES").is_some() && !bin.exists() {
        let descriptor = pool
            .get_message_by_name("agora.v1.Event")
            .expect("descriptor");
        let mut de = serde_json::Deserializer::from_str(&json);
        let form = DynamicMessage::deserialize(descriptor, &mut de).expect("fixture JSON");
        std::fs::write(&bin, form.encode_to_vec()).expect("write bin");
    }
    let wire = std::fs::read(&bin).expect("read bin (run with AGORA_WRITE_FIXTURES=1)");
    let event: v1::Event = check(&pool, "agora.v1.Event", &json, &wire);
    let Some(v1::event::Body::TeamChanged(full)) = event.body else {
        panic!("missing team change");
    };
    assert!(full.full);
    assert_eq!(full.local_board_node_id, event.producer_id);
    assert!(full.removed.is_empty());
    assert_eq!(full.team_version, 7);
    assert_eq!(full.upserted.len(), 2);
    assert_eq!(full.upserted[0].role(), v1::TeamRole::Leader);
    assert!(full.upserted[1].bound_run_id.is_empty());
    let delta: v1::Event = check(
        &pool,
        "agora.v1.Event",
        include_str!("../../../schema/fixtures/project-team/agora.v1.Event.replacement.json"),
        include_bytes!("../../../schema/fixtures/project-team/agora.v1.Event.replacement.bin"),
    );
    let Some(v1::event::Body::TeamChanged(delta)) = delta.body else {
        panic!("missing team change");
    };
    assert!(!delta.full);
}

/// ADR-0155 (the slice 2a-2 supplement's second line): a window that understands the hub's restatements says so in its `Subscribe`
/// (`team_restatements` = 5; a published `Subscribe` reads it false), and the hub's own full `TeamChanged` is a whole team at a version.
/// The `.bin` files were written from the JSON once with `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test project_team`.
#[test]
fn a_window_asks_for_the_hubs_restatements_and_one_is_a_whole_team() {
    let pool = DescriptorPool::decode(FILE_DESCRIPTOR_SET).expect("descriptor set");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/team-restatements");
    let pair = |name: &str| {
        let json =
            std::fs::read_to_string(dir.join(format!("agora.v1.{name}.json"))).expect("JSON");
        let bin = dir.join(format!("agora.v1.{name}.bin"));
        if std::env::var_os("AGORA_WRITE_FIXTURES").is_some() && !bin.exists() {
            let message = name.split('.').next().expect("message name");
            let descriptor = pool
                .get_message_by_name(&format!("agora.v1.{message}"))
                .expect("descriptor");
            let mut de = serde_json::Deserializer::from_str(&json);
            let form = DynamicMessage::deserialize(descriptor, &mut de).expect("fixture JSON");
            std::fs::write(&bin, form.encode_to_vec()).expect("write bin");
        }
        (
            json,
            std::fs::read(&bin).expect("read bin (run with AGORA_WRITE_FIXTURES=1)"),
        )
    };
    let (json, wire) = pair("Subscribe.team-restatements");
    let sub: v1::Subscribe = check(&pool, "agora.v1.Subscribe", &json, &wire);
    assert!(sub.team_restatements && sub.scoped_shared_boards);
    let older = v1::Subscribe::decode(
        include_bytes!(
            "../../../schema/fixtures/scoped-shared-boards/agora.v1.Subscribe.scoped-shared-boards.bin"
        )
        .as_slice(),
    )
    .expect("published Subscribe");
    assert!(!older.team_restatements);
    let (json, wire) = pair("Event.hub-restatement");
    let event: v1::Event = check(&pool, "agora.v1.Event", &json, &wire);
    assert_eq!(event.producer_id, "hub");
    let Some(v1::event::Body::TeamChanged(team)) = event.body else {
        panic!("missing team change");
    };
    assert!(team.full && team.removed.is_empty());
    assert_eq!(
        (
            team.local_board_node_id.as_str(),
            team.team_version,
            team.upserted.len()
        ),
        ("node-a", 9, 1)
    );
}
