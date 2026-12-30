//! Golden fixtures: every published message has a binary and a JSON fixture under `schema/fixtures/v1/`.
//!
//! A fixture is never edited, only added (AGENTS.md). The tests check that each stored pair still decodes and
//! re-encodes to the same bytes and the same proto3 JSON, and that every message has a fixture.
//! To create fixtures for new messages: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test golden`
//! (existing files are never overwritten).
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage, MessageDescriptor, Value};
use serde::Serialize;

fn pool() -> DescriptorPool {
    DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set")
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/v1")
}

fn messages(pool: &DescriptorPool) -> Vec<MessageDescriptor> {
    let mut v: Vec<_> = pool
        .all_messages()
        .filter(|m| m.package_name() == "agora.v1" && !m.is_map_entry())
        .collect();
    v.sort_by(|a, b| a.full_name().cmp(b.full_name()));
    v
}

/// Deterministic sample: strings "x", numbers 1, bools true, first enum value that is not zero,
/// bytes [1,2,3], one element per repeated/map field, first arm of every oneof, nesting limited.
fn sample(desc: &MessageDescriptor, depth: u32) -> DynamicMessage {
    use prost_reflect::Kind;
    let mut msg = DynamicMessage::new(desc.clone());
    for field in desc.fields() {
        if let Some(oneof) = field.containing_oneof() {
            // Only the first arm of each oneof gets a value in the sample.
            if oneof.fields().next().map(|f| f.number()) != Some(field.number()) {
                continue;
            }
        }
        let scalar = |kind: &Kind| -> Option<Value> {
            Some(match kind {
                Kind::String => Value::String("x".into()),
                Kind::Bytes => Value::Bytes(vec![1, 2, 3].into()),
                Kind::Bool => Value::Bool(true),
                Kind::Int32 | Kind::Sint32 | Kind::Sfixed32 => Value::I32(1),
                Kind::Int64 | Kind::Sint64 | Kind::Sfixed64 => Value::I64(1),
                Kind::Uint32 | Kind::Fixed32 => Value::U32(1),
                Kind::Uint64 | Kind::Fixed64 => Value::U64(1),
                Kind::Float => Value::F32(1.0),
                Kind::Double => Value::F64(1.0),
                Kind::Enum(e) => Value::EnumNumber(
                    e.values()
                        .map(|v| v.number())
                        .find(|n| *n != 0)
                        .unwrap_or(0),
                ),
                Kind::Message(m) if depth < 4 => Value::Message(sample(m, depth + 1)),
                Kind::Message(_) => return None,
            })
        };
        if field.is_map() {
            if let Kind::Message(entry) = field.kind() {
                let key = entry.map_entry_key_field();
                let val = entry.map_entry_value_field();
                let entry_kv = scalar(&key.kind()).zip(scalar(&val.kind()));
                if let Some((k, v)) = entry_kv {
                    if let Some(k) = k.into_map_key() {
                        let mut m = std::collections::HashMap::new();
                        m.insert(k, v);
                        msg.set_field(&field, Value::Map(m));
                    }
                }
            }
        } else if field.is_list() {
            if let Some(v) = scalar(&field.kind()) {
                msg.set_field(&field, Value::List(vec![v]));
            }
        } else if let Some(v) = scalar(&field.kind()) {
            msg.set_field(&field, v);
        }
    }
    msg
}

fn to_json(msg: &DynamicMessage) -> String {
    let mut out =
        serde_json::Serializer::with_formatter(Vec::new(), serde_json::ser::PrettyFormatter::new());
    msg.serialize(&mut out).expect("json");
    let mut s = String::from_utf8(out.into_inner()).expect("utf8");
    s.push('\n');
    s
}

/// The fixture's JSON with every number in its proto3 JSON string form (allowed for every numeric type). In a workspace build agora-hub
/// turns on serde_json's `arbitrary_precision`, which hands a number to a `double` field as a map (as replica.rs, 27300f819); a string
/// reads the same either way, and the fixture itself stays as published.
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
fn every_message_has_binary_and_json_fixtures_that_round_trip() {
    let pool = pool();
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    std::fs::create_dir_all(dir()).expect("mkdir");
    let mut missing = Vec::new();
    for desc in messages(&pool) {
        let name = desc.full_name().to_string();
        let (bin_path, json_path) = (
            dir().join(format!("{name}.bin")),
            dir().join(format!("{name}.json")),
        );
        if !bin_path.exists() || !json_path.exists() {
            if write && !bin_path.exists() && !json_path.exists() {
                let m = sample(&desc, 0);
                std::fs::write(&bin_path, m.encode_to_vec()).expect("write bin");
                std::fs::write(&json_path, to_json(&m)).expect("write json");
            } else {
                missing.push(name);
                continue;
            }
        }
        let bin = std::fs::read(&bin_path).expect("read bin");
        let json = std::fs::read_to_string(&json_path).expect("read json");

        let decoded = DynamicMessage::decode(desc.clone(), bin.as_slice()).expect("decode bin");
        assert_eq!(
            decoded.encode_to_vec(),
            bin,
            "{name}: binary re-encode differs"
        );
        assert_eq!(
            to_json(&decoded),
            json,
            "{name}: JSON of the binary fixture differs from the JSON fixture"
        );

        let parsed = numbers_as_strings(&json);
        let mut de = serde_json::Deserializer::from_str(&parsed);
        let from_json = DynamicMessage::deserialize(desc.clone(), &mut de).expect("parse json");
        assert_eq!(
            from_json.encode_to_vec(),
            bin,
            "{name}: JSON fixture encodes to different bytes"
        );
    }
    assert!(
        missing.is_empty(),
        "missing fixtures (run with AGORA_WRITE_FIXTURES=1): {missing:?}"
    );
}

#[test]
fn no_orphan_fixtures() {
    let names: Vec<String> = messages(&pool())
        .iter()
        .map(|m| m.full_name().to_string())
        .collect();
    for entry in std::fs::read_dir(dir()).expect("read dir") {
        let file = entry
            .expect("entry")
            .file_name()
            .to_string_lossy()
            .into_owned();
        let stem = file.rsplit_once('.').map_or(file.as_str(), |(s, _)| s);
        assert!(
            names.iter().any(|n| n == stem),
            "fixture without a message: {file}"
        );
    }
}

#[test]
fn local_review_subscription_is_an_additive_opt_in() {
    use agora_protocol::v1::Subscribe;

    let legacy = std::fs::read(dir().join("agora.v1.Subscribe.bin")).expect("legacy Subscribe");
    assert!(
        !Subscribe::decode(legacy.as_slice())
            .expect("decode legacy Subscribe")
            .local_review_boards
    );

    let bytes =
        include_bytes!("../../../schema/fixtures/local-review/agora.v1.Subscribe.local-review.bin");
    let json =
        include_str!("../../../schema/fixtures/local-review/agora.v1.Subscribe.local-review.json");
    let modern = Subscribe::decode(bytes.as_slice()).expect("decode local Review Subscribe");
    assert!(modern.local_review_boards);
    assert_eq!(modern.encode_to_vec(), bytes);

    let desc = pool()
        .get_message_by_name("agora.v1.Subscribe")
        .expect("Subscribe");
    let mut de = serde_json::Deserializer::from_str(json);
    let dynamic = DynamicMessage::deserialize(desc, &mut de).expect("parse local Review Subscribe");
    assert_eq!(dynamic.encode_to_vec(), bytes);
    assert_eq!(to_json(&dynamic), json);
}

/// ADR-0049 Amendment B addendum (t-945): `Subscribe.scoped_shared_boards`, `TaskSnapshot.owner_redacted` and
/// `TaskChanged.owner_redacted` are additive: the published messages decode with each false, and the new fixtures say each true.
#[test]
fn scoped_shared_boards_and_hidden_owners_are_additive() {
    use agora_protocol::v1::{event::Body, Event, Snapshot, Subscribe, TaskChanged, TaskSnapshot};
    let legacy = |name: &str| std::fs::read(dir().join(name)).expect("published fixture");
    assert!(
        !Subscribe::decode(legacy("agora.v1.Subscribe.bin").as_slice())
            .expect("Subscribe")
            .scoped_shared_boards
    );
    assert!(
        !TaskSnapshot::decode(legacy("agora.v1.TaskSnapshot.bin").as_slice())
            .expect("TaskSnapshot")
            .owner_redacted
    );
    assert!(
        !TaskChanged::decode(legacy("agora.v1.TaskChanged.bin").as_slice())
            .expect("TaskChanged")
            .owner_redacted
    );

    let root = dir().join("../scoped-shared-boards");
    let name = "agora.v1.Subscribe.scoped-shared-boards";
    let json = std::fs::read_to_string(root.join(format!("{name}.json"))).expect("JSON");
    let desc = pool()
        .get_message_by_name("agora.v1.Subscribe")
        .expect("Subscribe");
    let mut de = serde_json::Deserializer::from_str(&json);
    let bytes = DynamicMessage::deserialize(desc, &mut de)
        .expect("fixture")
        .encode_to_vec();
    let bin = root.join(format!("{name}.bin"));
    if std::env::var_os("AGORA_WRITE_FIXTURES").is_some() && !bin.exists() {
        std::fs::write(&bin, &bytes).expect("new fixture");
    }
    assert_eq!(std::fs::read(&bin).expect("binary fixture"), bytes);
    let sub = Subscribe::decode(bytes.as_slice()).expect("typed Subscribe");
    assert!(sub.scoped_shared_boards && sub.local_review_boards && sub.relay_credits);
    assert_eq!(sub.encode_to_vec(), bytes);

    let event = Event::decode(
        std::fs::read(root.join("agora.v1.Event.hidden-owner.bin"))
            .expect("event")
            .as_slice(),
    )
    .expect("typed event");
    assert!(
        matches!(event.body, Some(Body::TaskChanged(c)) if c.owner_redacted && c.claimed_by_agent_id.is_empty())
    );
    let snapshot = Snapshot::decode(
        std::fs::read(root.join("agora.v1.Snapshot.hidden-owner.bin"))
            .expect("snapshot")
            .as_slice(),
    )
    .expect("typed snapshot");
    let hidden: Vec<(&str, bool)> = snapshot
        .tasks
        .iter()
        .map(|t| (t.task_id.as_str(), t.owner_redacted))
        .collect();
    assert_eq!(hidden, [("t-5", false), ("t-6", false), ("t-7", true)]);
}

#[test]
fn legacy_agent_snapshot_has_no_run_identity() {
    let bytes = std::fs::read(dir().join("agora.v1.AgentSnapshot.bin")).expect("legacy agent");
    let agent = agora_protocol::v1::AgentSnapshot::decode(bytes.as_slice()).expect("decode agent");
    assert!(agent.run_id.is_empty());
    assert_eq!(agent.encode_to_vec(), bytes);
}

#[test]
fn node_startup_with_retained_agent_run_matches_fixture() {
    let fixture = dir().join("../retained-agent-run/agora.v1.Event.retained-agent-run");
    let json =
        std::fs::read_to_string(fixture.with_extension("retained-agent-run.json")).expect("JSON");
    let desc = pool().get_message_by_name("agora.v1.Event").expect("Event");
    let mut de = serde_json::Deserializer::from_str(&json);
    let bytes = DynamicMessage::deserialize(desc, &mut de)
        .expect("retained run fixture")
        .encode_to_vec();
    let bin = fixture.with_extension("retained-agent-run.bin");
    if std::env::var_os("AGORA_WRITE_FIXTURES").is_some() && !bin.exists() {
        std::fs::write(&bin, &bytes).expect("new fixture");
    }
    assert_eq!(std::fs::read(bin).expect("binary fixture"), bytes);
    let event = agora_protocol::v1::Event::decode(bytes.as_slice()).expect("typed event");
    assert_eq!(event.encode_to_vec(), bytes);
    assert!(
        matches!(event.body, Some(agora_protocol::v1::event::Body::NodeOnline(online))
        if online.retained_agent_runs.len() == 1 && online.retained_agent_runs[0].run_id.len() == 16)
    );
}

/// ADR-0039 Amendment D: a node's startup names its process run (field 11 of `NodeOnline`).
#[test]
fn node_startup_with_a_process_run_matches_fixture() {
    let fixture = dir().join("../process-run/agora.v1.Event.process-run");
    let json = std::fs::read_to_string(fixture.with_extension("process-run.json")).expect("JSON");
    let desc = pool().get_message_by_name("agora.v1.Event").expect("Event");
    let mut de = serde_json::Deserializer::from_str(&json);
    let bytes = DynamicMessage::deserialize(desc, &mut de)
        .expect("process run fixture")
        .encode_to_vec();
    let bin = fixture.with_extension("process-run.bin");
    if std::env::var_os("AGORA_WRITE_FIXTURES").is_some() && !bin.exists() {
        std::fs::write(&bin, &bytes).expect("new fixture");
    }
    assert_eq!(std::fs::read(bin).expect("binary fixture"), bytes);
    let event = agora_protocol::v1::Event::decode(bytes.as_slice()).expect("typed event");
    assert_eq!(event.encode_to_vec(), bytes);
    assert!(
        matches!(event.body, Some(agora_protocol::v1::event::Body::NodeOnline(online))
        if online.process_run_id == "0123456789abcdef0123456789abcdef")
    );
}

#[test]
fn project_metadata_matches_additive_fixtures() {
    let pool = pool();
    for (folder, ty, case) in [
        ("chat-earlier-history", "CommandRequest", "page"),
        ("chat-earlier-history", "CommandResponse", "page"),
        ("task-review", "Event", "pending"),
        ("task-review", "Event", "returned-note"),
        ("task-review", "Snapshot", "accepted"),
        ("task-review", "CommandRequest", "return"),
        ("task-subtasks", "Event", "child"),
        ("task-subtasks", "Snapshot", "family"),
        ("task-acceptance-notice", "CommandRequest", "notice"),
        ("task-acceptance-notice", "CommandResponse", "receipt"),
        ("project-github", "Event", "summary"),
        ("project-github", "CommandRequest", "refresh"),
        ("project-github", "CommandRequest", "node-poll"),
        ("project-github", "CommandRequest", "investigate"),
        ("project-github", "CommandResponse", "project"),
        // ADR-0019 Amendment A (t-645): a node's release target and update channel, as it starts and in a snapshot.
        ("node-update", "Event", "online"),
        ("node-update", "Snapshot", "node"),
        // ADR-0019 Amendment A decision 9 (t-645): the node the hub's own home enrolled, marked by the hub in a snapshot.
        ("node-update", "Snapshot", "node-hub-local"),
        // ADR-0019 Amendment A decision 4 (t-645 step 4): a node's `update.auto` and why it does nothing, and an update by policy.
        ("update-auto", "Event", "online"),
        ("update-auto", "Event", "progress"),
        ("update-auto", "Snapshot", "node"),
        // ADR-0065 decision 5 (M7.5): the owner's devices in an approved pairing result.
        ("pair-devices", "CommandResponse", "result"),
        // ADR-0065 decision 4 (M7.5): an answer to an `AGORA-DISCO2` request carries the hub's addresses.
        ("discovery-v2", "HubAnnouncement", "addresses"),
        // ADR-0134 decision 4 (M3.10): a kind that can use accounts, the owner's list, a launch in one account, the account a run
        // started with.
        ("agent-accounts", "CommandResponse", "kinds"),
        ("agent-accounts", "CommandRequest", "list"),
        ("agent-accounts", "CommandResponse", "list"),
        ("agent-accounts", "CommandRequest", "launch"),
        ("agent-accounts", "Event", "started"),
        // ADR-0134 decision 4 (M3.10, step 2): the account in an owner's snapshot.
        ("agent-accounts", "Snapshot", "agent"),
        // ADR-0086 step 2 (M3.9): the hub record asked for, published, offered and kept; the epochs of the handshake.
        ("hub-record", "CommandRequest", "draft"),
        ("hub-record", "CommandRequest", "publish"),
        ("hub-record", "CommandRequest", "offer"),
        ("hub-record", "Event", "published"),
        ("hub-record", "Snapshot", "record"),
        ("hub-record", "Hello", "epoch"),
        ("hub-record", "Welcome", "epoch"),
        // ADR-0086 step 3 (M3.9): a machine's record in its Hello (the proof a hub behind steps down on), and the answer to an
        // `AGORA-FIND1` request with the hub's epoch.
        ("hub-takeover", "Hello", "record"),
        ("hub-takeover", "HubAnnouncement", "find"),
        // ADR-0142 Amendment B (t-948): a node's `ReleaseListResult` with the first-party agent list on its newest entry.
        ("agent-list-hub", "CommandResponse", "release-list"),
        // ADR-0117 Amendment A step S4 (t-3857): a node's `ReleaseListResult` with the signed detection-rule list on its newest entry.
        ("rules-list-hub", "CommandResponse", "release-list"),
        ("task-anchor", "CommandRequest", "claim"),
        ("task-anchor", "CommandRequest", "conversation"),
        ("task-anchor", "Event", "capture"),
        ("task-anchor", "Snapshot", "capture"),
        ("preview-feedback", "CommandRequest", "submit"),
        ("preview-feedback", "CommandRequest", "status"),
        ("preview-feedback", "CommandResponse", "receipt"),
        ("preview-feedback", "Snapshot", "run"),
        // ADR-0049 Amendment B addendum (t-945): a task held by an agent a scoped window cannot see, live and in a snapshot.
        ("scoped-shared-boards", "Event", "hidden-owner"),
        ("scoped-shared-boards", "Snapshot", "hidden-owner"),
    ] {
        let path = dir().join("..").join(folder);
        let name = format!("agora.v1.{ty}");
        let json = std::fs::read_to_string(path.join(format!("{name}.{case}.json"))).expect("JSON");
        let desc = pool.get_message_by_name(&name).expect("descriptor");
        let mut de = serde_json::Deserializer::from_str(&json);
        let bytes = DynamicMessage::deserialize(desc, &mut de)
            .expect("fixture")
            .encode_to_vec();
        let bin = path.join(format!("{name}.{case}.bin"));
        if std::env::var_os("AGORA_WRITE_FIXTURES").is_some() && !bin.exists() {
            std::fs::write(&bin, &bytes).expect("new fixture");
        }
        assert_eq!(std::fs::read(bin).expect("binary fixture"), bytes);
        use agora_protocol::v1;
        let round_trip = match ty {
            "Event" => v1::Event::decode(bytes.as_slice()).map(|e| e.encode_to_vec()),
            "Snapshot" => v1::Snapshot::decode(bytes.as_slice()).map(|s| s.encode_to_vec()),
            "HubAnnouncement" => {
                v1::HubAnnouncement::decode(bytes.as_slice()).map(|a| a.encode_to_vec())
            }
            "Hello" => v1::Hello::decode(bytes.as_slice()).map(|h| h.encode_to_vec()),
            "Welcome" => v1::Welcome::decode(bytes.as_slice()).map(|w| w.encode_to_vec()),
            "CommandResponse" => {
                v1::CommandResponse::decode(bytes.as_slice()).map(|r| r.encode_to_vec())
            }
            _ => v1::CommandRequest::decode(bytes.as_slice()).map(|r| r.encode_to_vec()),
        };
        assert_eq!(round_trip.expect("typed fixture"), bytes);
    }
}

#[test]
fn a_legacy_task_snapshot_ignores_the_parent_link() {
    #[derive(Clone, PartialEq, Message)]
    struct LegacyTaskSnapshot {
        #[prost(string, tag = "1")]
        task_id: String,
        #[prost(string, tag = "3")]
        title: String,
    }

    let current = agora_protocol::v1::TaskSnapshot {
        task_id: "t-2".into(),
        title: "Draft changes".into(),
        parent_task_id: Some("t-1".into()),
        ..Default::default()
    };
    let legacy = LegacyTaskSnapshot::decode(current.encode_to_vec().as_slice())
        .expect("legacy task snapshot");
    assert_eq!(legacy.task_id, current.task_id);
    assert_eq!(legacy.title, current.title);
}

#[test]
fn an_old_hub_cannot_decode_an_earlier_request_as_current_history() {
    #[derive(Clone, PartialEq, Message)]
    struct OldRequest {
        #[prost(oneof = "OldCommand", tags = "166")]
        command: Option<OldCommand>,
    }
    #[derive(Clone, PartialEq, prost::Oneof)]
    enum OldCommand {
        #[prost(message, tag = "166")]
        ChatHistory(agora_protocol::v1::ChatHistory),
    }
    use agora_protocol::v1::{command_request::Command, ChatEarlierHistory, CommandRequest};
    let bytes = CommandRequest {
        command: Some(Command::ChatEarlierHistory(ChatEarlierHistory::default())),
        ..Default::default()
    }
    .encode_to_vec();
    let old = OldRequest::decode(bytes.as_slice()).expect("legacy request");
    assert!(old.command.is_none());
}

#[test]
fn board_promotion_wrapper_tags_match_the_fixtures() {
    let root = dir().join("../board-join-v2");
    let pool = pool();
    for (message, variant, tag) in [
        ("CommandRequest", "prepare", 174),
        ("CommandRequest", "commit", 175),
        ("CommandOk", "prepared", 77),
    ] {
        let name = format!("agora.v1.{message}");
        let json =
            std::fs::read_to_string(root.join(format!("{name}.{variant}.json"))).expect("JSON");
        let desc = pool.get_message_by_name(&name).expect("message");
        let field = desc.get_field(tag).expect("union tag");
        let mut reader = serde_json::Deserializer::from_str(&json);
        let value =
            DynamicMessage::deserialize(desc.clone(), &mut reader).expect("promotion fixture");
        assert!(value.has_field(&field));
        let bytes = value.encode_to_vec();
        let file = root.join(format!("{name}.{variant}.bin"));
        if std::env::var_os("AGORA_WRITE_FIXTURES").is_some() && !file.exists() {
            std::fs::write(&file, &bytes).expect("new fixture");
        }
        assert_eq!(std::fs::read(file).expect("binary fixture"), bytes);
        let wire = DynamicMessage::decode(desc, bytes.as_slice()).expect("decode fixture");
        assert!(wire.has_field(&field));
    }
}

#[test]
fn board_edit_wrapper_fixtures_use_the_reserved_tags() {
    use prost_reflect::ReflectMessage;

    let root = dir().join("../board-edit");
    let pool = pool();
    for (message, variant, fields) in [
        ("CommandRequest", "create", &[179][..]),
        ("CommandRequest", "change", &[179][..]),
        ("CommandRequest", "place", &[179][..]),
        ("CommandRequest", "archive", &[179][..]),
        ("CommandResponse", "created", &[2, 79][..]),
        ("Event", "released", &[119][..]),
        ("Event", "archived-dependency", &[119, 3][..]),
        ("Event", "archive-purged", &[119][..]),
        ("Snapshot", "fields", &[8, 12][..]),
    ] {
        let name = format!("agora.v1.{message}");
        let stem = format!("{name}.{variant}");
        let json = std::fs::read_to_string(root.join(format!("{stem}.json"))).expect("JSON");
        let desc = pool.get_message_by_name(&name).expect("message");
        let mut reader = serde_json::Deserializer::from_str(&json);
        let value = DynamicMessage::deserialize(desc.clone(), &mut reader).expect("board fixture");
        let mut item = value.clone();
        for tag in fields {
            let field = item.descriptor().get_field(*tag).expect("field tag");
            assert!(item.has_field(&field), "{stem}: missing tag {tag}");
            let value = item.get_field(&field);
            item = match value.as_ref() {
                Value::Message(inner) => inner.clone(),
                Value::List(items) => match items.as_slice() {
                    [Value::Message(inner)] => inner.clone(),
                    _ => panic!("{stem}: expected one nested message"),
                },
                _ => panic!("{stem}: expected a message at tag {tag}"),
            };
        }
        let bytes = value.encode_to_vec();
        let file = root.join(format!("{stem}.bin"));
        assert_eq!(
            std::fs::read(file).expect("binary fixture"),
            bytes,
            "{stem}"
        );
        let decoded = DynamicMessage::decode(desc, bytes.as_slice()).expect("binary board fixture");
        assert_eq!(decoded, value, "{stem}");
    }
}

#[test]
fn task_history_uses_additive_command_and_event_fields() {
    let root = dir().join("../board-task-history");
    let pool = pool();
    for (message, variant, field, tag) in [
        ("CommandRequest", "read", "task_read", 182),
        ("CommandRequest", "take-back", "task_take_back", 183),
        ("CommandOk", "detail", "task_read", 81),
        ("TaskDispatch", "replace", "replace_claim_revision", 7),
        ("Event", "recorded", "task_history_recorded", 122),
    ] {
        let name = format!("agora.v1.{message}");
        let stem = format!("{name}.{variant}");
        let desc = pool.get_message_by_name(&name).expect("message");
        let field = desc.get_field_by_name(field).expect("field");
        assert_eq!(field.number(), tag);
        let json = std::fs::read_to_string(root.join(format!("{stem}.json"))).expect("JSON");
        let mut reader = serde_json::Deserializer::from_str(&json);
        let value = DynamicMessage::deserialize(desc.clone(), &mut reader).expect("fixture");
        assert!(value.has_field(&field));
        let bytes = value.encode_to_vec();
        let file = root.join(format!("{stem}.bin"));
        if std::env::var_os("AGORA_WRITE_FIXTURES").is_some() && !file.exists() {
            std::fs::write(&file, &bytes).expect("write fixture");
        }
        assert_eq!(std::fs::read(file).expect("binary fixture"), bytes);
        assert_eq!(
            DynamicMessage::decode(desc, bytes.as_slice()).expect("decode"),
            value
        );
    }
}

#[test]
fn agent_board_metadata_uses_additive_fields() {
    let root = dir().join("../agent-board-metadata");
    let pool = pool();
    for (message, tag) in [
        ("LocalTaskBoardRow", 8),
        ("BoardJoinTask", 6),
        ("BoardJoinTaskV2", 14),
    ] {
        let name = format!("agora.v1.{message}");
        let desc = pool.get_message_by_name(&name).expect("message");
        let field = desc.get_field_by_name("fields").expect("metadata");
        assert_eq!(field.number(), tag);
        let json = std::fs::read_to_string(root.join(format!("{name}.json"))).expect("JSON");
        let mut reader = serde_json::Deserializer::from_str(&json);
        let value = DynamicMessage::deserialize(desc.clone(), &mut reader).expect("fixture");
        assert!(value.has_field(&field));
        let bytes = value.encode_to_vec();
        let file = root.join(format!("{name}.bin"));
        if std::env::var_os("AGORA_WRITE_FIXTURES").is_some() && !file.exists() {
            std::fs::write(&file, &bytes).expect("write fixture");
        }
        assert_eq!(std::fs::read(file).expect("binary fixture"), bytes);
        assert_eq!(
            DynamicMessage::decode(desc, bytes.as_slice()).expect("decode"),
            value
        );
    }
}

#[test]
fn changed_path_numstat_preserves_a_known_zero() {
    let descriptor = pool()
        .get_message_by_name("agora.v1.ChangedPath")
        .expect("ChangedPath");
    let fixture = dir().join("../changed-path/agora.v1.ChangedPath.numstat");
    let json =
        std::fs::read_to_string(fixture.with_extension("numstat.json")).expect("JSON fixture");
    let bytes = std::fs::read(fixture.with_extension("numstat.bin")).expect("binary fixture");
    let mut reader = serde_json::Deserializer::from_str(&json);
    let value = DynamicMessage::deserialize(descriptor, &mut reader).expect("fixture");
    assert_eq!(value.encode_to_vec(), bytes);
    let typed = agora_protocol::v1::ChangedPath::decode(bytes.as_slice()).expect("ChangedPath");
    assert_eq!((typed.added, typed.removed), (Some(0), Some(3)));
    let old = std::fs::read(dir().join("agora.v1.ChangedPath.bin")).expect("original fixture");
    let typed = agora_protocol::v1::ChangedPath::decode(old.as_slice()).expect("old ChangedPath");
    assert_eq!((typed.added, typed.removed), (None, None));
}
