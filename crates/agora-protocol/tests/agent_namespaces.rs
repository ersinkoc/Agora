//! ADR-0151 (t-10724, the maintainer's OK 2026-12-18): golden fixtures for a machine's word on its confined agents' namespaces
//! (`NodeOnline.agent_namespaces` 15 and `agent_namespaces_fix` 16, `NodeSnapshot` 34 and 35) in `schema/fixtures/agent-namespaces/`
//! as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test agent_namespaces`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/agent-namespaces")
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
fn the_namespaces_word_round_trips_and_decodes_in_the_typed_message() {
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

const PROGRAM: &str = "/usr/libexec/agora-step/agora";

fn enable(program: &str) -> String {
    format!("sudo {program} confinement enable-namespaces {program}")
}

#[test]
fn the_typed_messages_read_the_word_and_an_older_start_reads_none() {
    let ev = v1::Event::decode(bin("agora.v1.Event.node_online_agent_namespaces.bin").as_slice())
        .expect("event");
    let Some(v1::event::Body::NodeOnline(start)) = ev.body else {
        panic!("a node start");
    };
    assert_eq!(start.agent_namespaces, "profile_moved");
    assert_eq!(start.agent_namespaces_fix, enable(PROGRAM));
    let node =
        v1::NodeSnapshot::decode(bin("agora.v1.NodeSnapshot.agent_namespaces.bin").as_slice())
            .expect("node");
    assert_eq!(node.agent_namespaces, "userns_restricted");
    assert_eq!(node.agent_namespaces_fix, enable(PROGRAM));
    // A start written before the fields (ADR-0039 Amendment D's fixture) reads them empty: not known, today's behaviour.
    let older = v1::Event::decode(
        include_bytes!("../../../schema/fixtures/process-run/agora.v1.Event.process-run.bin")
            .as_slice(),
    )
    .expect("older start");
    let Some(v1::event::Body::NodeOnline(start)) = older.body else {
        panic!("an older node start");
    };
    assert!(start.agent_namespaces.is_empty() && start.agent_namespaces_fix.is_empty());
}

/// The numbers the maintainer accepted: a field moved would break every peer of another version.
#[test]
fn the_namespaces_fields_have_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let field = |message: &str, name: &str| {
        let f = pool
            .get_message_by_name(message)
            .expect("message")
            .get_field_by_name(name)
            .expect("field");
        (f.number(), f.is_list())
    };
    assert_eq!(
        field("agora.v1.NodeOnline", "agent_namespaces"),
        (15, false)
    );
    assert_eq!(
        field("agora.v1.NodeOnline", "agent_namespaces_fix"),
        (16, false)
    );
    assert_eq!(
        field("agora.v1.NodeSnapshot", "agent_namespaces"),
        (34, false)
    );
    assert_eq!(
        field("agora.v1.NodeSnapshot", "agent_namespaces_fix"),
        (35, false)
    );
}

/// The fix is pasted into a root shell, so it is never free text: only `sudo <program> confinement enable-namespaces <program>` (one
/// safe absolute path named `agora`, twice) or the root step's one install is kept, and only beside a code other than `on`; a code is
/// 1 to 32 of `[a-z_]` (a newer node's code is kept), else nothing is.
#[test]
fn only_a_code_and_the_two_commands_are_kept() {
    let kept = |code: &str, fix: &str| agora_protocol::agent_namespaces_kept(code, fix);
    let install =
        format!("sudo install -o root -g root -m 0755 /home/fixture/.local/bin/agora {PROGRAM}");
    let user = enable("/home/fixture/.local/bin/agora");
    assert_eq!(
        kept("profile_moved", &enable(PROGRAM)),
        ("profile_moved".into(), enable(PROGRAM))
    );
    assert_eq!(
        kept("profile_moved", &install),
        ("profile_moved".into(), install.clone())
    );
    assert_eq!(
        kept("userns_restricted", &user),
        ("userns_restricted".into(), user.clone())
    );
    assert_eq!(
        kept("a_newer_code", ""),
        ("a_newer_code".into(), String::new())
    );
    // `on` needs no fix: one is dropped.
    assert_eq!(kept("on", &enable(PROGRAM)), ("on".into(), String::new()));
    for code in [
        "",
        "On",
        "userns-restricted",
        "on;id",
        "on\n",
        &"a".repeat(33),
    ] {
        assert_eq!(
            kept(code, &enable(PROGRAM)),
            (String::new(), String::new()),
            "{code:?}"
        );
    }
    let other = "/home/fixture/other/agora";
    for fix in [
        format!("{}; rm -rf ~", enable(PROGRAM)),
        format!("{} && id", enable(PROGRAM)),
        format!("{}$(id)", enable(PROGRAM)),
        format!("{}`id`", enable(PROGRAM)),
        format!("{}\nid", enable(PROGRAM)),
        format!(" {}", enable(PROGRAM)),
        format!("{} ", enable(PROGRAM)),
        format!("sudo {PROGRAM} confinement enable-namespaces {other}"),
        format!("sudo {PROGRAM} confinement disable-namespaces {PROGRAM}"),
        format!("sudo {PROGRAM} confinement enable-namespaces"),
        format!("{PROGRAM} confinement enable-namespaces {PROGRAM}"),
        enable("/home/fixture/x"),
        enable("~/agora"),
        enable("agora"),
        enable("/home/a/../../usr/bin/agora"),
        enable("/home/a b/agora"),
        enable("/home/ä/agora"),
        enable(&format!(
            "/{}/agora",
            "a".repeat(agora_protocol::MAX_ROOT_STEP_BYTES)
        )),
        "sudo install -o root -g root -m 0755 /home/a/agora /usr/bin/sudo".to_string(),
        "sudo rm -rf /".to_string(),
        "anything".to_string(),
    ] {
        assert_eq!(
            kept("profile_moved", &fix),
            ("profile_moved".into(), String::new()),
            "{fix:?}"
        );
    }
}
