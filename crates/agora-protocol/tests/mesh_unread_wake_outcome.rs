//! ADR-0190 Amendment B (t-11064) schema step: golden fixtures for the bound host wake's outcome
//! (`AgentUnreadChanged.wake_outcome` 6, `AgentSnapshot.unread_wake_outcome` 69, and the `outcome` sender notice shape on
//! `MeshPost.node_notice`) in `schema/fixtures/mesh-unread-wake-outcome/` as `agora.v1.<Message>.<case>.json` plus `.bin`.
//! A fixture is never edited, only added. To create the `.bin` of a new JSON fixture run this test with
//! `AGORA_WRITE_FIXTURES=1`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::borrow::Cow;
use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/mesh-unread-wake-outcome")
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin (set AGORA_WRITE_FIXTURES=1)")
}

/// Each JSON fixture is the message its name says; its binary is the JSON's encoding, and the typed message re-encodes to it.
#[test]
fn the_wake_outcome_fixtures_round_trip() {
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
        if !file.ends_with(".json") {
            continue;
        }
        let message = file.split('.').take(3).collect::<Vec<_>>().join(".");
        let desc = pool
            .get_message_by_name(&message)
            .unwrap_or_else(|| panic!("{file}: no message {message}"));
        let json = std::fs::read_to_string(&path).expect("read json");
        let mut de = serde_json::Deserializer::from_str(&json);
        let from_json = DynamicMessage::deserialize(desc, &mut de).expect("parse json");
        let bin_path = path.with_extension("bin");
        if write && !bin_path.exists() {
            std::fs::write(&bin_path, from_json.encode_to_vec()).expect("write bin");
        }
        let bin = std::fs::read(&bin_path).expect("read bin (set AGORA_WRITE_FIXTURES=1)");
        assert_eq!(
            from_json.encode_to_vec(),
            bin,
            "{path:?}: JSON differs from binary"
        );
        let typed = match message.as_str() {
            "agora.v1.Event" => v1::Event::decode(bin.as_slice()).map(|m| m.encode_to_vec()),
            "agora.v1.Snapshot" => v1::Snapshot::decode(bin.as_slice()).map(|m| m.encode_to_vec()),
            "agora.v1.MeshPost" => v1::MeshPost::decode(bin.as_slice()).map(|m| m.encode_to_vec()),
            other => panic!("{file}: {other} is not a message of this step"),
        }
        .expect("typed decode");
        assert_eq!(typed, bin, "{path:?}: typed re-encode differs");
        seen.push(file);
    }
    seen.sort();
    assert_eq!(
        seen,
        [
            "agora.v1.Event.accepted_waiting.json",
            "agora.v1.Event.started.json",
            "agora.v1.MeshPost.outcome.json",
            "agora.v1.Snapshot.accepted_waiting.json",
        ]
    );
}

/// The event names the host outcome and its stall reason, the snapshot keeps the outcome, and the notice carries words only.
#[test]
fn the_wake_outcome_fixtures_read_as_the_new_fields() {
    use v1::event::Body;
    let started = v1::Event::decode(bin("agora.v1.Event.started.bin").as_slice()).expect("event");
    let Some(Body::AgentUnreadChanged(u)) = started.body else {
        panic!("not an unread change: {started:?}");
    };
    assert_eq!(u.wake_outcome(), v1::UnreadWakeOutcome::Started);
    assert_eq!(u.wake_reason(), v1::UnreadWakeReason::Busy);

    let waiting =
        v1::Event::decode(bin("agora.v1.Event.accepted_waiting.bin").as_slice()).expect("event");
    let Some(Body::AgentUnreadChanged(w)) = waiting.body else {
        panic!("not an unread change: {waiting:?}");
    };
    assert_eq!(w.wake_outcome(), v1::UnreadWakeOutcome::AcceptedWaiting);
    assert_eq!(w.wake_reason(), v1::UnreadWakeReason::Unspecified);

    let snapshot = v1::Snapshot::decode(bin("agora.v1.Snapshot.accepted_waiting.bin").as_slice())
        .expect("snapshot");
    let agent = snapshot.agents.first().expect("an agent");
    assert_eq!(
        agent.unread_wake_outcome(),
        v1::UnreadWakeOutcome::AcceptedWaiting
    );
    assert_eq!(agent.unread_wake_reason(), v1::UnreadWakeReason::Busy);

    let notice =
        v1::MeshPost::decode(bin("agora.v1.MeshPost.outcome.bin").as_slice()).expect("post");
    assert_eq!(
        (
            notice.from_agent.as_str(),
            notice.node_notice.as_str(),
            notice.reply_to.as_str()
        ),
        ("agent-40", "outcome", "m-42")
    );
    assert_eq!(notice.body, "notice=started count=2 route=host reason=ok");
    assert!(notice
        .body
        .split(' ')
        .all(|w| w.split_once('=').is_some_and(|(k, v)| !k.is_empty()
            && !v.is_empty()
            && (k.bytes().chain(v.bytes()))
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'))));
}

/// The accepted numbers and capability words; a moved field, enum value or missing NAMED entry fails here.
#[test]
fn the_wake_outcome_fields_and_capabilities_have_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let field = |message: &str, name: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(name)
            .expect("field")
            .number()
    };
    assert_eq!(field("agora.v1.AgentUnreadChanged", "wake_outcome"), 6);
    assert_eq!(field("agora.v1.AgentSnapshot", "unread_wake_outcome"), 69);
    let outcome = pool
        .get_enum_by_name("agora.v1.UnreadWakeOutcome")
        .expect("enum");
    let values: Vec<(String, i32)> = outcome
        .values()
        .map(|v| (v.name().to_string(), v.number()))
        .collect();
    assert_eq!(
        values,
        [
            ("UNREAD_WAKE_OUTCOME_UNSPECIFIED".to_string(), 0),
            ("UNREAD_WAKE_OUTCOME_STARTED".to_string(), 1),
            ("UNREAD_WAKE_OUTCOME_ACCEPTED_WAITING".to_string(), 2),
        ]
    );
    assert_eq!(
        agora_protocol::handshake::MESH_UNREAD_WAKE_OUTCOME_V1,
        "mesh.unread_wake_outcome.v1"
    );
    assert_eq!(
        agora_protocol::handshake::MESH_WAKE_NOTICE_V1,
        "mesh.wake_notice.v1"
    );
    assert!(agora_protocol::handshake::NAMED.contains(&"mesh.unread_wake_outcome.v1"));
    assert!(agora_protocol::handshake::NAMED.contains(&"mesh.wake_notice.v1"));
}

/// The outcome is sent only on a link that agreed on `mesh.unread_wake_outcome.v1`; the count and wake reason stay.
#[test]
fn an_unread_count_carries_its_outcome_only_on_a_link_that_agreed_on_it() {
    let raw = v1::Event {
        body: Some(v1::event::Body::AgentUnreadChanged(
            v1::AgentUnreadChanged {
                agent_id: "agent-1".into(),
                count: 2,
                oldest_at_ms: 1,
                wake_reason: v1::UnreadWakeReason::Busy as i32,
                wake_outcome: v1::UnreadWakeOutcome::Started as i32,
                ..Default::default()
            },
        )),
        ..Default::default()
    }
    .encode_to_vec();
    let agreed = [
        agora_protocol::handshake::MESH_UNREAD_V1,
        agora_protocol::handshake::MESH_UNREAD_WAKE_V1,
        agora_protocol::handshake::MESH_UNREAD_WAKE_OUTCOME_V1,
    ];
    assert!(matches!(
        agora_protocol::gated_events::for_link(&raw, &agreed),
        Cow::Borrowed(b) if b == raw.as_slice()
    ));
    let older = [
        agora_protocol::handshake::MESH_UNREAD_V1,
        agora_protocol::handshake::MESH_UNREAD_WAKE_V1,
    ];
    let stripped = agora_protocol::gated_events::for_link(&raw, &older);
    let ev = v1::Event::decode(stripped.as_ref()).expect("event");
    let Some(v1::event::Body::AgentUnreadChanged(u)) = ev.body else {
        panic!("lost the body");
    };
    assert_eq!(u.wake_outcome(), v1::UnreadWakeOutcome::Unspecified);
    assert_eq!(u.wake_reason(), v1::UnreadWakeReason::Busy);
    // The outcome capability alone does not admit the ungated arm.
    let only_outcome = [agora_protocol::handshake::MESH_UNREAD_WAKE_OUTCOME_V1];
    let ev =
        v1::Event::decode(agora_protocol::gated_events::for_link(&raw, &only_outcome).as_ref())
            .expect("event");
    assert!(ev.body.is_none());
}
