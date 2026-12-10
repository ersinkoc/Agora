//! ADR-0171: `repo_clone::folder_create_message` and `repo_clone_message` build exactly the bytes of
//! `schema/fixtures/signing/folder-create-v1.json` and `repo-clone-v1.json`, which a separate implementation wrote from the layout.
//! Also the step's fixed names: the frame kind of `RepoCloneProgress` and the two capabilities.
#![allow(clippy::expect_used)] // expect is allowed in tests

use agora_protocol::frame::kinds;
use agora_protocol::handshake;
use agora_protocol::repo_clone::{folder_create_message, repo_clone_message, CloneRequest};
use std::path::PathBuf;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn cases(file: &str) -> Vec<serde_json::Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/signing")
        .join(file);
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON");
    let cases = doc["cases"].as_array().expect("cases").clone();
    assert!(cases.len() >= 3, "{file}");
    cases
}

fn s<'a>(c: &'a serde_json::Value, k: &str) -> &'a str {
    c[k].as_str().expect(k)
}

#[test]
fn folder_create_v1_vectors_follow_the_documented_layout() {
    for c in cases("folder-create-v1.json") {
        let bytes = folder_create_message(
            s(&c, "node_id"),
            s(&c, "parent"),
            s(&c, "folder"),
            s(&c, "nonce"),
            c["expires_at_ms"].as_u64().expect("expires_at_ms"),
        );
        assert_eq!(hex(&bytes), s(&c, "signed_hex"), "{}", s(&c, "name"));
    }
}

#[test]
fn repo_clone_v1_vectors_follow_the_documented_layout() {
    for c in cases("repo-clone-v1.json") {
        let request = CloneRequest {
            node_id: s(&c, "node_id"),
            address: s(&c, "address"),
            parent: s(&c, "parent"),
            name: s(&c, "folder"),
            branch: s(&c, "branch"),
            submodules: c["submodules"].as_bool().expect("submodules"),
        };
        let bytes = repo_clone_message(
            &request,
            s(&c, "nonce"),
            c["expires_at_ms"].as_u64().expect("expires_at_ms"),
        );
        assert_eq!(hex(&bytes), s(&c, "signed_hex"), "{}", s(&c, "name"));
    }
}

#[test]
fn the_progress_frame_and_the_capabilities_are_named() {
    assert_eq!(kinds::REPO_CLONE_PROGRESS, 9);
    assert_eq!(handshake::FILES_FOLDER_CREATE_V1, "files.folder_create.v1");
    assert_eq!(handshake::GIT_CLONE_V1, "git.clone.v1");
    assert!(handshake::NAMED.contains(&handshake::FILES_FOLDER_CREATE_V1));
    assert!(handshake::NAMED.contains(&handshake::GIT_CLONE_V1));
}
