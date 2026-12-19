//! ADR-0169 Amendment D's schema step (t-11088): several flows per project. `FlowStatement.replaces_flow_sha256` (14) is read only
//! under `agora-flow-enable-v2`, whose bytes `flow::message_v2_of` builds exactly as `schema/fixtures/signing/flow-enable-v2.json`
//! (written by a separate implementation from the documented layout); `flow::enables` takes a statement's meaning from the domain its
//! signature holds in, so a hub cannot turn a replacement into an addition or back, nor add a hash to a v1 statement; `Subscribe.many_flows` (6) asks for every flow in
//! force of a board. Fixtures in `schema/fixtures/flow-many/`; to write the `.bin` of a new JSON fixture once:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test flow_many`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::flow::{
    enables, message_of, message_v2_of, shape, Enables, FlowShape, MAX_FLOWS_IN_FORCE,
};
use agora_protocol::v1::{self, command_request, flow_role_binding};
use agora_protocol::v1::{FlowBudget, FlowRoleBinding, FlowStatement, TeamAgentIdentity, TeamRole};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn binding(b: &serde_json::Value) -> FlowRoleBinding {
    let to = if let Some(role) = b["role"].as_str() {
        flow_role_binding::To::Role(TeamRole::from_str_name(role).expect("role") as i32)
    } else {
        let a = &b["agent"];
        flow_role_binding::To::Agent(TeamAgentIdentity {
            node_id: a["node_id"].as_str().expect("node").into(),
            agent_id: a["agent_id"].as_str().expect("agent").into(),
            first_run_id: unhex(a["first_run_hex"].as_str().expect("run")),
        })
    };
    FlowRoleBinding {
        slot: b["slot"].as_str().expect("slot").into(),
        to: Some(to),
    }
}

fn vectors() -> Vec<(FlowStatement, String, String)> {
    let doc: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root().join("signing/flow-enable-v2.json")).expect("vectors"),
    )
    .expect("JSON");
    doc["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|c| {
            let s = |k: &str| c[k].as_str().expect(k).to_string();
            let n = |k: &str| c[k].as_u64().expect(k);
            let budget = c.get("budget").map(|b| {
                let limit = |k: &str| u32::try_from(b[k].as_u64().expect(k)).expect(k);
                FlowBudget {
                    tasks: limit("tasks"),
                    steps_per_task: limit("steps_per_task"),
                    checks_per_hour: limit("checks_per_hour"),
                }
            });
            let statement = FlowStatement {
                project_id: s("project_id"),
                name: s("name"),
                flow: Vec::new(), // Signed through its hash.
                flow_sha256: unhex(&s("flow_sha256_hex")),
                bindings: c["bindings"]
                    .as_array()
                    .expect("bindings")
                    .iter()
                    .map(binding)
                    .collect(),
                budget,
                include_skip_permissions: c["include_skip_permissions"].as_bool().expect("skip"),
                team_version: n("team_version"),
                issued_at_ms: n("issued_at_ms"),
                expires_at_ms: n("expires_at_ms"),
                nonce: s("nonce"),
                signer_device_id: s("signer_device_id"),
                signature: vec![7; 64], // Not part of the signed bytes.
                replaces_flow_sha256: unhex(&s("replaces_flow_sha256_hex")),
            };
            (statement, s("signed_hex"), s("case"))
        })
        .collect()
}

#[test]
fn flow_enable_v2_vectors_follow_the_documented_layout() {
    let cases = vectors();
    assert!(cases.len() >= 4);
    assert!(cases
        .iter()
        .any(|(s, ..)| s.replaces_flow_sha256.is_empty()));
    assert!(cases
        .iter()
        .any(|(s, ..)| s.replaces_flow_sha256.len() == 32));
    for (statement, signed, case) in &cases {
        assert_eq!(&hex(&message_v2_of(statement)), signed, "{case}");
        // The v1 bytes never read the field, and the two domains never sign the same bytes.
        let mut without = statement.clone();
        without.replaces_flow_sha256.clear();
        assert_eq!(message_of(statement), message_of(&without), "{case}");
        assert_ne!(message_of(statement), message_v2_of(statement), "{case}");
    }
}

/// A signature over exactly `signed`: what an owner's device signed, as the writer's and the node's check sees it.
fn signed_over(signed: Vec<u8>) -> impl FnMut(&[u8]) -> bool {
    move |m| m == signed.as_slice()
}

#[test]
fn the_domain_the_signature_holds_in_says_what_an_enable_does() {
    let (added, ..) = vectors().remove(0);
    let (replacing, ..) = vectors().remove(1);
    let target: [u8; 32] = replacing
        .replaces_flow_sha256
        .as_slice()
        .try_into()
        .expect("32 bytes");

    assert_eq!(
        enables(&added, signed_over(message_v2_of(&added))),
        Some(Enables::AddsBeside)
    );
    assert_eq!(
        enables(&replacing, signed_over(message_v2_of(&replacing))),
        Some(Enables::Replaces(target))
    );
    // Today's statement keeps today's meaning without the field; a v1 signature beside a replaced hash means the hash was added after
    // signing (no v1 signer sets it): refused, so no unsigned hash is kept or shown as the owner's.
    assert_eq!(
        enables(&added, signed_over(message_of(&added))),
        Some(Enables::ReplacesAll)
    );
    assert_eq!(
        enables(&replacing, signed_over(message_of(&replacing))),
        None
    );

    // A replacement stripped of its hash would keep the flow the owner meant to end: it holds in neither domain.
    let mut stripped = replacing.clone();
    stripped.replaces_flow_sha256.clear();
    assert_eq!(
        enables(&stripped, signed_over(message_v2_of(&replacing))),
        None
    );
    // An addition rewritten as a replacement, or a replacement pointed at another flow.
    let mut rewritten = added.clone();
    rewritten.replaces_flow_sha256 = target.to_vec();
    assert_eq!(
        enables(&rewritten, signed_over(message_v2_of(&added))),
        None
    );
    let mut other = replacing.clone();
    other.replaces_flow_sha256[0] ^= 1;
    assert_eq!(
        enables(&other, signed_over(message_v2_of(&replacing))),
        None
    );
    // A signature in one domain checked as the other's bytes (the domain is part of the signed bytes).
    assert_eq!(
        enables(&added, |m| m.starts_with(b"agora-flow-enable-v3\0")),
        None
    );
    let mut no_body = message_v2_of(&added);
    no_body.truncate(b"agora-flow-enable-v2\0".len());
    assert_eq!(enables(&added, signed_over(no_body)), None);
}

#[test]
fn a_replaced_hash_is_empty_or_32_bytes_before_anything_else() {
    let (mut s, ..) = vectors().remove(1);
    s.flow = b"name = \"dev-tests\"".to_vec();
    let now = s.issued_at_ms;
    assert_eq!(shape(&s, now), Ok(()));
    s.replaces_flow_sha256.clear();
    assert_eq!(shape(&s, now), Ok(()));
    for len in [1, 16, 31, 33, 64] {
        s.replaces_flow_sha256 = vec![9; len];
        assert_eq!(shape(&s, now), Err(FlowShape::Invalid), "{len} bytes");
        // Not even the v1 reading is offered to a statement of that shape: the shape is checked first, as the writer and node do.
    }
    assert_eq!(MAX_FLOWS_IN_FORCE, 8);
}

fn check<M: Message + Default>(pool: &DescriptorPool, name: &str, json: &str, wire: &[u8]) -> M {
    let descriptor = pool.get_message_by_name(name).expect("message descriptor");
    let mut de = serde_json::Deserializer::from_str(json);
    let form = DynamicMessage::deserialize(descriptor.clone(), &mut de).expect("fixture JSON");
    assert_eq!(form.encode_to_vec(), wire, "{name}: JSON encoding");
    let dynamic = DynamicMessage::decode(descriptor, wire).expect("decode fixture");
    assert_eq!(dynamic, form, "{name}: dynamic decoding");
    let typed = M::decode(wire).expect("typed fixture");
    assert_eq!(typed.encode_to_vec(), wire, "{name}: typed encoding");
    typed
}

#[test]
fn the_fixtures_carry_the_replaced_flow_and_the_windows_ask() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let dir = root().join("flow-many");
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

    let (json, wire) = pair("CommandRequest.enable-replacing");
    let req: v1::CommandRequest = check(&pool, "agora.v1.CommandRequest", &json, &wire);
    let Some(command_request::Command::FlowEnable(enable)) = req.command else {
        panic!("not a FlowEnable");
    };
    let s = enable.statement.expect("statement");
    assert_eq!(
        hex(&s.replaces_flow_sha256),
        "ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100"
    );
    assert_eq!((enable.expected_team_version, s.team_version), (7, 8));
    // A published enable reads no replaced flow.
    let published = v1::CommandRequest::decode(
        include_bytes!("../../../schema/fixtures/flow/agora.v1.CommandRequest.enable.bin")
            .as_slice(),
    )
    .expect("published enable");
    let Some(command_request::Command::FlowEnable(old)) = published.command else {
        panic!("not a FlowEnable");
    };
    assert!(old
        .statement
        .expect("statement")
        .replaces_flow_sha256
        .is_empty());

    let (json, wire) = pair("Subscribe.many-flows");
    let sub: v1::Subscribe = check(&pool, "agora.v1.Subscribe", &json, &wire);
    assert!(sub.many_flows && sub.team_restatements);
    let older = v1::Subscribe::decode(
        include_bytes!(
            "../../../schema/fixtures/team-restatements/agora.v1.Subscribe.team-restatements.bin"
        )
        .as_slice(),
    )
    .expect("published Subscribe");
    assert!(!older.many_flows);
}

/// The numbers the maintainer's OK named (ADR-0169 Amendment D, 3), by reflection.
#[test]
fn the_new_fields_have_the_numbers_the_adr_names() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = |message: &str, field: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(field)
            .expect("field")
            .number()
    };
    assert_eq!(number("agora.v1.FlowStatement", "replaces_flow_sha256"), 14);
    assert_eq!(number("agora.v1.Subscribe", "many_flows"), 6);
    assert_eq!(agora_protocol::handshake::FLOW_MANY_V1, "flow.many.v1");
}
