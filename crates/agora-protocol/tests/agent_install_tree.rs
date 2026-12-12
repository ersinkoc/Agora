//! ADR-0142 Amendment C (the schema step): golden fixtures for an installer that writes a folder of files: a window's
//! `AgentPackageList.tree` (1) and `AgentInstallPlan.tree` (3), a tree plan's `AgentInstallAction.archive_root` (19) and `files` (20,
//! `AgentInstallFile`), and the release's second list `ReleaseEntry.agent_list_2` (12) and `agent_list_2_sig` (13), in
//! `schema/fixtures/agent-install-tree/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create
//! the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test agent_install_tree`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/agent-install-tree")
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.CommandRequest" => re::<v1::CommandRequest>(bin),
        "agora.v1.CommandOk" => re::<v1::CommandOk>(bin),
        "agora.v1.ReleaseEntry" => re::<v1::ReleaseEntry>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_tree_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
        seen.push(file);
    }
    seen.sort();
    assert_eq!(
        seen,
        [
            "agora.v1.CommandOk.plan-result-tree.json",
            "agora.v1.CommandRequest.package-list-tree.json",
            "agora.v1.CommandRequest.plan-tree.json",
            "agora.v1.ReleaseEntry.with-list-2.json",
        ]
    );
}

/// The fields land where the amendment numbers them, read typed; an older request or entry reads none of them.
#[test]
fn the_tree_fields_read_as_numbered_and_an_older_message_has_none() {
    let request = |name: &str| {
        v1::CommandRequest::decode(bin(name).as_slice())
            .expect("request")
            .command
            .expect("command")
    };
    let Some(v1::command_request::Command::AgentPackageList(list)) =
        Some(request("agora.v1.CommandRequest.package-list-tree.bin"))
    else {
        panic!("not a package list");
    };
    assert!(list.tree);
    let Some(v1::command_request::Command::AgentInstallPlan(plan)) =
        Some(request("agora.v1.CommandRequest.plan-tree.bin"))
    else {
        panic!("not a plan");
    };
    assert_eq!((plan.name.as_str(), plan.tree), ("codex", true));
    let ok = v1::CommandOk::decode(bin("agora.v1.CommandOk.plan-result-tree.bin").as_slice())
        .expect("ok");
    let Some(v1::command_ok::Result::AgentInstallPlan(result)) = ok.result else {
        panic!("not a plan result");
    };
    let action = result.action.expect("action");
    assert_eq!(
        action.installer,
        agora_protocol::agent_install::ARCHIVE_TREE
    );
    assert_eq!(
        action.archive_root,
        "package/vendor/x86_64-unknown-linux-musl"
    );
    assert_eq!(
        action
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.exec))
            .collect::<Vec<_>>(),
        [
            ("bin/codex", true),
            ("codex-path/rg", true),
            ("codex-package.json", false)
        ]
    );
    let entry = v1::ReleaseEntry::decode(bin("agora.v1.ReleaseEntry.with-list-2.bin").as_slice())
        .expect("entry");
    assert_eq!(entry.agent_list_2, br#"{"format":2}"#);
    assert!(entry.agent_list_2_sig.contains("BBBB"));
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    for (message, field, number) in [
        ("agora.v1.AgentPackageList", "tree", 1),
        ("agora.v1.AgentInstallPlan", "tree", 3),
        ("agora.v1.AgentInstallAction", "archive_root", 19),
        ("agora.v1.AgentInstallAction", "files", 20),
        ("agora.v1.AgentInstallFile", "path", 1),
        ("agora.v1.AgentInstallFile", "exec", 2),
        ("agora.v1.ReleaseEntry", "agent_list_2", 12),
        ("agora.v1.ReleaseEntry", "agent_list_2_sig", 13),
    ] {
        let f = pool
            .get_message_by_name(message)
            .and_then(|m| m.get_field_by_name(field))
            .unwrap_or_else(|| panic!("{message}.{field}"));
        assert_eq!(f.number(), number, "{message}.{field}");
    }
    // A request, a plan and an entry from before the amendment read no tree.
    let older = v1::AgentInstallPlan {
        name: "codex".into(),
        ..Default::default()
    };
    assert!(
        !v1::AgentInstallPlan::decode(older.encode_to_vec().as_slice())
            .expect("plan")
            .tree
    );
    let older = v1::ReleaseEntry {
        version: "0.3.69".into(),
        ..Default::default()
    };
    let read = v1::ReleaseEntry::decode(older.encode_to_vec().as_slice()).expect("entry");
    assert!(read.agent_list_2.is_empty() && read.agent_list_2_sig.is_empty());
}
