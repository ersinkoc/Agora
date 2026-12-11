//! ADR-0151 Amendment A: golden fixtures for the one root step left after an update (`NodeOnline.root_step_build` 13 and
//! `root_step_command` 14, `NodeSnapshot` 32 and 33) in `schema/fixtures/root-step/` as `agora.v1.<Message>.<case>.json` plus `.bin`.
//! A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test root_step`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/root-step")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.Event" => re::<v1::Event>(bin),
        "agora.v1.NodeSnapshot" => re::<v1::NodeSnapshot>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_root_step_round_trips_and_decodes_in_the_typed_message() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let mut seen = 0;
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
        seen += 1;
        let message = file.split('.').take(3).collect::<Vec<_>>().join(".");
        let desc = pool.get_message_by_name(&message).expect("message");
        let json = std::fs::read_to_string(&path).expect("read json");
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
        let decoded = DynamicMessage::decode(desc.clone(), bin.as_slice()).expect("decode bin");
        assert_eq!(decoded.encode_to_vec(), bin, "{path:?}: re-encode differs");
        assert_eq!(
            typed_reencode(&message, &bin),
            bin,
            "{path:?}: typed re-encode differs"
        );
    }
    assert_eq!(seen, 2, "one fixture per case");
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

const COMMAND: &str =
    "sudo install -o root -g root -m 0755 /home/fixture/.local/bin/agora /usr/libexec/agora-step/agora";

#[test]
fn the_typed_messages_read_the_step_and_an_older_start_reads_none() {
    let ev = v1::Event::decode(bin("agora.v1.Event.node_online_root_step.bin").as_slice())
        .expect("event");
    let Some(v1::event::Body::NodeOnline(start)) = ev.body else {
        panic!("a node start");
    };
    assert_eq!(
        (start.build.as_str(), start.root_step_build.as_str()),
        ("0.3.65", "0.3.66")
    );
    assert_eq!(start.root_step_command, COMMAND);
    let node = v1::NodeSnapshot::decode(bin("agora.v1.NodeSnapshot.root_step.bin").as_slice())
        .expect("node");
    assert_eq!(node.root_step_build, "0.3.66");
    assert_eq!(node.root_step_command, COMMAND);

    // A start written before the fields (ADR-0039 Amendment D's fixture) reads them empty: no step left, today's behaviour.
    let older = v1::Event::decode(
        include_bytes!("../../../schema/fixtures/process-run/agora.v1.Event.process-run.bin")
            .as_slice(),
    )
    .expect("older start");
    let Some(v1::event::Body::NodeOnline(start)) = older.body else {
        panic!("an older node start");
    };
    assert!(start.root_step_build.is_empty() && start.root_step_command.is_empty());
}

/// The numbers the amendment gives: a field moved would break every peer of another version.
#[test]
fn the_root_step_fields_have_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let field = |message: &str, name: &str| {
        let f = pool
            .get_message_by_name(message)
            .expect("message")
            .get_field_by_name(name)
            .expect("field");
        (f.number(), f.is_list())
    };
    assert_eq!(field("agora.v1.NodeOnline", "root_step_build"), (13, false));
    assert_eq!(
        field("agora.v1.NodeOnline", "root_step_command"),
        (14, false)
    );
    assert_eq!(
        field("agora.v1.NodeSnapshot", "root_step_build"),
        (32, false)
    );
    assert_eq!(
        field("agora.v1.NodeSnapshot", "root_step_command"),
        (33, false)
    );
}

/// agent-224's review: the command a person pastes into a root shell is never free text. Only the one install of one absolute path
/// over another is kept, whole; a chained, substituted or second command, a relative or dotted path, other modes or owners, and a build
/// that is not a version are not kept at all.
#[test]
fn only_the_one_install_command_is_kept() {
    assert_eq!(
        agora_protocol::root_step_paths(COMMAND),
        Some((
            "/home/fixture/.local/bin/agora",
            "/usr/libexec/agora-step/agora"
        ))
    );
    assert_eq!(
        agora_protocol::root_step_kept("0.3.66-rc.1+linux", COMMAND),
        Some(("0.3.66-rc.1+linux".into(), COMMAND.into()))
    );
    let to = agora_protocol::ROOT_STEP_PROGRAM;
    assert_eq!(to, "/usr/libexec/agora-step/agora");
    for command in [
        format!("{COMMAND}; rm -rf ~"),
        format!("{COMMAND} && id"),
        format!("{COMMAND}$(id)"),
        format!("{COMMAND}`id`"),
        format!("{COMMAND}\nrm -rf ~"),
        format!("{COMMAND} "),
        format!(" {COMMAND}"),
        format!("sudo install -o root -g root -m 0755 /home/a  {to}"),
        format!("sudo install -o root -g root -m 0755 ~/agora {to}"),
        format!("sudo install -o root -g root -m 0755 agora {to}"),
        format!("sudo install -o root -g root -m 0755 /home/a/../../tmp/x {to}"),
        format!("sudo install -o root -g root -m 0755 /home/a/./agora {to}"),
        format!("sudo install -o root -g root -m 0755 /home//agora {to}"),
        format!("sudo install -o root -g root -m 0755 /home/a/ {to}"),
        format!("sudo install -o root -g root -m 0755 / {to}"),
        format!("sudo install -o root -g root -m 0755 /home/a b {to}"),
        format!("sudo install -o root -g root -m 0755 /home/ä/agora {to}"),
        format!("sudo install -o root -g root -m 4755 /home/a/agora {to}"),
        format!("sudo install -o eda -g root -m 0755 /home/a/agora {to}"),
        format!("sudo cp /home/a/agora {to}"),
        format!("sudo rm -rf / {to}"),
        // agent-224's review: nothing but the one root copy is overwritten, and only by a program of that name.
        "sudo install -o root -g root -m 0755 /home/a/agora /usr/bin/sudo".to_string(),
        "sudo install -o root -g root -m 0755 /home/a/agora /etc/sudoers".to_string(),
        "sudo install -o root -g root -m 0755 /home/a/agora /usr/libexec/agora-step/agora2"
            .to_string(),
        "sudo install -o root -g root -m 0755 /home/a/agora /usr/libexec/agora-step/../../bin/sudo"
            .to_string(),
        "sudo install -o root -g root -m 0755 /home/a/agora /usr/libexec/agora-step/agora/"
            .to_string(),
        format!("sudo install -o root -g root -m 0755 /home/u/x {to}"),
        format!("sudo install -o root -g root -m 0755 /home/u/agora.sh {to}"),
        format!("sudo install -o root -g root -m 0755 /home/u/agora/ {to}"),
        format!("sudo install -o root -g root -m 0755 /home/u/myagora {to}"),
        "sudo install -o root -g root -m 0755 /home/a/agora".to_string(),
        String::new(),
    ] {
        assert_eq!(
            agora_protocol::root_step_paths(&command),
            None,
            "{command:?}"
        );
        assert_eq!(
            agora_protocol::root_step_kept("0.3.66", &command),
            None,
            "{command:?}"
        );
    }
    for build in [
        "",
        "0.3.66; id",
        "0.3.66\u{1b}[2J",
        "0.3.66 ",
        "v/0.3",
        &"9".repeat(65),
    ] {
        assert_eq!(
            agora_protocol::root_step_kept(build, COMMAND),
            None,
            "{build:?}"
        );
    }
    let long = format!(
        "sudo install -o root -g root -m 0755 /{}/agora {to}",
        "a".repeat(agora_protocol::MAX_ROOT_STEP_BYTES)
    );
    assert!(agora_protocol::root_step_paths(&long).is_some());
    assert_eq!(agora_protocol::root_step_kept("0.3.66", &long), None);
}
