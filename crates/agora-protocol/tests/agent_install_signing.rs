//! ADR-0142: `agent_install::action_bytes` and `signed_message` build exactly the bytes of `schema/fixtures/signing/agent-install-v1.json`
//! and, for an `archive-tree` plan (Amendment C), `agent-install-v2.json`, which a separate implementation wrote from the ADR's layout.
#![allow(clippy::expect_used)] // expect is allowed in tests

use agora_protocol::agent_install::{action_bytes, signed_message};
use agora_protocol::v1::{AgentInstallAction, AgentInstallFile};
use std::path::PathBuf;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

/// The action a vector names: every field of `AgentInstallAction`, the tree's (ADR-0142 Amendment C) when the case has them.
fn action_of(a: &serde_json::Value) -> AgentInstallAction {
    let s = |k: &str| a[k].as_str().expect(k).to_string();
    AgentInstallAction {
        node_id: s("node_id"),
        name: s("name"),
        display: s("display"),
        version: s("version"),
        installed_version: s("installed_version"),
        change: i32::try_from(a["change"].as_i64().expect("change")).expect("enum"),
        installer: s("installer"),
        platform: s("platform"),
        url: s("url"),
        sha256: s("sha256"),
        archive_path: s("archive_path"),
        publisher: s("publisher"),
        publisher_key: s("publisher_key"),
        signature_key: s("signature_key"),
        target_dir: s("target_dir"),
        launcher: s("launcher"),
        list_version: a["list_version"].as_u64().expect("list_version"),
        verify_args: a["verify_args"]
            .as_array()
            .expect("verify_args")
            .iter()
            .map(|v| v.as_str().expect("arg").to_string())
            .collect(),
        archive_root: a["archive_root"].as_str().unwrap_or_default().to_string(),
        files: a["files"]
            .as_array()
            .map(|files| {
                files
                    .iter()
                    .map(|f| AgentInstallFile {
                        path: f["path"].as_str().expect("path").to_string(),
                        exec: f["exec"].as_bool().expect("exec"),
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// Each case of `schema/fixtures/signing/<file>`: the action's bytes and the signed bytes over its hash.
fn check_vectors(file: &str, at_least: usize) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/signing")
        .join(file);
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON");
    let cases = doc["cases"].as_array().expect("cases");
    assert!(cases.len() >= at_least);
    for c in cases {
        let action = action_of(&c["action"]);
        let name = c["name"].as_str().expect("name");
        assert_eq!(
            hex(&action_bytes(&action)),
            c["action_bytes_hex"].as_str().expect("hex"),
            "{name}"
        );
        let hash = unhex(c["action_hash"].as_str().expect("hash"));
        let signed = signed_message(
            &action.node_id,
            &action.name,
            &action.version,
            &hash,
            c["nonce"].as_str().expect("nonce"),
            c["expires_at_ms"].as_u64().expect("expires"),
        );
        assert_eq!(
            hex(&signed),
            c["signed_hex"].as_str().expect("signed"),
            "{name}"
        );
    }
}

#[test]
fn agent_install_v1_vectors_follow_the_documented_layout() {
    check_vectors("agent-install-v1.json", 3);
}

/// ADR-0142 Amendment C: an `archive-tree` plan's bytes are `agent-install-action-v2`, and a `binary-download` plan keeps v1 byte for
/// byte.
#[test]
fn agent_install_v2_vectors_follow_the_documented_layout() {
    check_vectors("agent-install-v2.json", 3);
}

/// ADR-0142 Amendment C: a tree's files are bound into its bytes (a moved, added or re-flagged file signs different bytes), and only a
/// tree plan carries them: a `binary-download` plan's bytes ignore the tree fields, as an older node's always did.
#[test]
fn a_trees_files_are_in_its_bytes_and_only_a_trees() {
    let tree = |root: &str, files: &[(&str, bool)]| AgentInstallAction {
        installer: agora_protocol::agent_install::ARCHIVE_TREE.into(),
        archive_root: root.into(),
        files: files
            .iter()
            .map(|(path, exec)| AgentInstallFile {
                path: (*path).into(),
                exec: *exec,
            })
            .collect(),
        ..Default::default()
    };
    let one = action_bytes(&tree("r", &[("bin/a", true)]));
    assert!(one.starts_with(b"agent-install-action-v2\0"));
    assert_ne!(one, action_bytes(&tree("r", &[("bin/a", false)])));
    assert_ne!(
        one,
        action_bytes(&tree("r", &[("bin/a", true), ("b", false)]))
    );
    assert_ne!(one, action_bytes(&tree("r/bin", &[("a", true)])));
    assert_ne!(
        action_bytes(&tree("r", &[("ab", true)])),
        action_bytes(&tree("r", &[("a", true), ("b", true)]))
    );
    let plain = AgentInstallAction {
        installer: "binary-download".into(),
        ..tree("r", &[("bin/a", true)])
    };
    assert_eq!(
        action_bytes(&plain),
        action_bytes(&AgentInstallAction {
            installer: "binary-download".into(),
            ..Default::default()
        })
    );
    assert!(action_bytes(&plain).starts_with(b"agent-install-action-v1\0"));
}

/// Fields that would join the same under plain concatenation (one field's end moved into the next) sign different bytes.
#[test]
fn moving_text_between_fields_changes_the_bytes() {
    let a = AgentInstallAction {
        name: "ab".into(),
        display: "c".into(),
        ..Default::default()
    };
    let b = AgentInstallAction {
        name: "a".into(),
        display: "bc".into(),
        ..Default::default()
    };
    assert_ne!(action_bytes(&a), action_bytes(&b));
    let args = |v: &[&str]| AgentInstallAction {
        verify_args: v.iter().map(|s| (*s).to_string()).collect(),
        ..Default::default()
    };
    assert_ne!(
        action_bytes(&args(&["ab"])),
        action_bytes(&args(&["a", "b"]))
    );
}

/// agent-224: tree fields only on a tree, and a tree only with files.
#[test]
fn an_actions_tree_fields_must_agree_with_its_installer() {
    use agora_protocol::agent_install::{tree_fields_agree, ARCHIVE_TREE};
    let file = || AgentInstallFile {
        path: "bin/codex".into(),
        exec: true,
    };
    let plain = |root: &str, files: Vec<AgentInstallFile>| AgentInstallAction {
        installer: "binary-download".into(),
        archive_root: root.into(),
        files,
        ..Default::default()
    };
    assert!(tree_fields_agree(&plain("", vec![])));
    assert!(
        !tree_fields_agree(&plain("r", vec![])),
        "a root on a binary plan"
    );
    assert!(
        !tree_fields_agree(&plain("", vec![file()])),
        "files on a binary plan"
    );
    let tree = |files: Vec<AgentInstallFile>| AgentInstallAction {
        installer: ARCHIVE_TREE.into(),
        archive_root: "r".into(),
        files,
        ..Default::default()
    };
    assert!(tree_fields_agree(&tree(vec![file()])));
    assert!(!tree_fields_agree(&tree(vec![])), "a tree with no files");
    let kept = AgentInstallAction {
        installer: "kept".into(),
        files: vec![file()],
        ..Default::default()
    };
    assert!(!tree_fields_agree(&kept), "files on a kept plan");
}
