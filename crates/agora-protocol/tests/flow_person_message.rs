//! ADR-0169 Amendment B's schema step (t-6526): golden fixtures for a node's flow message to the person (`FlowPersonMessage`, Event
//! 140) and the person's page that carries it (`PersonalNoticesPageResult.flow_messages` = 3, `FlowPersonNotice`), in
//! `schema/fixtures/flow-person-message/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create
//! the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test flow_person_message`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::handshake;
use agora_protocol::v1::{self, command_ok, event};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/flow-person-message")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin (run with AGORA_WRITE_FIXTURES=1)")
}

/// The fixture's JSON with every number in its proto3 JSON string form, as `tests/flow.rs` reads its own (serde_json's
/// `arbitrary_precision` in a workspace build).
fn numbers_as_strings(json: &str) -> String {
    fn walk(v: serde_json::Value) -> serde_json::Value {
        use serde_json::Value;
        match v {
            Value::Number(n) => Value::String(n.to_string()),
            Value::Array(a) => Value::Array(a.into_iter().map(walk).collect()),
            Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, walk(v))).collect()),
            other => other,
        }
    }
    walk(serde_json::from_str(json).expect("json")).to_string()
}

#[test]
fn the_flow_person_message_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
        let json = numbers_as_strings(&std::fs::read_to_string(&path).expect("read json"));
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
            "agora.v1.Event" => v1::Event::decode(bin.as_slice())
                .expect("typed")
                .encode_to_vec(),
            "agora.v1.CommandOk" => v1::CommandOk::decode(bin.as_slice())
                .expect("typed")
                .encode_to_vec(),
            other => panic!("{file}: unexpected message {other}"),
        };
        assert_eq!(typed, bin, "{path:?}: typed re-encode differs");
        seen.push(file);
    }
    seen.sort();
    assert_eq!(
        seen,
        [
            "agora.v1.CommandOk.personal_notices_page.json",
            "agora.v1.Event.flow_person_message.json",
        ]
    );
}

#[test]
fn the_event_names_the_step_and_the_page_carries_both_lists() {
    let ev = v1::Event::decode(fixture("agora.v1.Event.flow_person_message.bin").as_slice())
        .expect("event");
    match ev.body {
        Some(event::Body::FlowPersonMessage(m)) => {
            // The step, never its text or a recipient: the hub reads both from the statement in force.
            assert_eq!(
                (
                    m.project_id.as_str(),
                    m.task_id.as_str(),
                    m.step_id.as_str()
                ),
                ("github.com/acme/shop", "t-12", "tell-person")
            );
            assert_eq!((m.flow_sha256.len(), m.at_ms), (32, 1_796_900_002_950));
        }
        other => panic!("not a flow message: {other:?}"),
    }
    let ok =
        v1::CommandOk::decode(fixture("agora.v1.CommandOk.personal_notices_page.bin").as_slice())
            .expect("page");
    match ok.result {
        Some(command_ok::Result::PersonalNoticesPage(page)) => {
            assert_eq!((page.notices.len(), page.more), (1, true));
            assert_eq!(page.notices[0].task_id, "t-9");
            let [m] = page.flow_messages.as_slice() else {
                panic!("one flow message: {:?}", page.flow_messages)
            };
            assert_eq!(
                (m.flow_name.as_str(), m.text.as_str(), m.created_ms),
                (
                    "lead-dev-review",
                    "Task t-12 is waiting for your look.",
                    1_796_900_003_000
                )
            );
        }
        other => panic!("not a notices page: {other:?}"),
    }
}

/// The numbers the amendment fixed (`Event.flow_person_message` = 140, `PersonalNoticesPageResult.flow_messages` = 3, the notice's six
/// fields), read from the descriptor so a renumbering cannot pass.
#[test]
fn the_numbers_are_the_amendments() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = |message: &str, field: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(field)
            .expect("field")
            .number()
    };
    assert_eq!(number("agora.v1.Event", "flow_person_message"), 140);
    assert_eq!(
        number("agora.v1.PersonalNoticesPageResult", "flow_messages"),
        3
    );
    let fields = [
        ("project_id", 1),
        ("flow_sha256", 2),
        ("task_id", 3),
        ("step_id", 4),
        ("at_ms", 5),
    ];
    for (f, n) in fields {
        assert_eq!(number("agora.v1.FlowPersonMessage", f), n, "{f}");
    }
    let fields = [
        ("notice_id", 1),
        ("project_id", 2),
        ("task_id", 3),
        ("flow_name", 4),
        ("text", 5),
        ("created_ms", 6),
    ];
    for (f, n) in fields {
        assert_eq!(number("agora.v1.FlowPersonNotice", f), n, "{f}");
    }
    assert!(handshake::NAMED.contains(&handshake::FLOW_PERSON_MESSAGE_V1));
    // An older hub would refuse the arm: a node sends its body only on a link that agreed.
    assert!(agora_protocol::gated_events::GATED.contains(&(140, handshake::FLOW_PERSON_MESSAGE_V1)));
    assert_eq!(handshake::FLOW_PERSON_MESSAGE_V1, "flow.person_message.v1");
}
