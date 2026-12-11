//! ADR-0172's schema step (t-6009): golden fixtures for `ProjectGitHubConnectPlan`, `ProjectGitHubConnect` and
//! `ProjectGitHubDisconnect` (CommandRequest 217 to 219), their answers `ProjectGitHubConnectPlanResult` / `ProjectGitHubConnected`
//! (CommandOk 104 / 105), `ProjectGitHubResult.read_only` (11), the node step's `GitHubStateReported.read_only` (10) and
//! `GitHubPollState::Unauthorized` (6), in
//! `schema/fixtures/github-gh/` as `agora.v1.<Message>.<case>.json` plus `.bin`; the signed bytes `project-github-connect-v1` against `schema/fixtures/signing/project-github-connect-v1.json`; and the
//! step's fixed names. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test github_connect`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::github_connect::project_github_connect_message;
use agora_protocol::{handshake, v1, ErrorCode};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/github-gh")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin (run with AGORA_WRITE_FIXTURES=1)")
}

#[test]
fn the_gh_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
        let decoded = DynamicMessage::decode(desc, bin.as_slice()).expect("decode bin");
        assert_eq!(decoded.encode_to_vec(), bin, "{path:?}: re-encode differs");
        let typed = match message.as_str() {
            "agora.v1.CommandRequest" => v1::CommandRequest::decode(bin.as_slice())
                .expect("typed decode")
                .encode_to_vec(),
            "agora.v1.CommandOk" => v1::CommandOk::decode(bin.as_slice())
                .expect("typed decode")
                .encode_to_vec(),
            "agora.v1.ProjectGitHubResult" => v1::ProjectGitHubResult::decode(bin.as_slice())
                .expect("typed decode")
                .encode_to_vec(),
            "agora.v1.GitHubStateReported" => v1::GitHubStateReported::decode(bin.as_slice())
                .expect("typed decode")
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
            "agora.v1.CommandOk.connect_plan.json",
            "agora.v1.CommandOk.connected.json",
            "agora.v1.CommandRequest.connect.json",
            "agora.v1.CommandRequest.connect_local.json",
            "agora.v1.CommandRequest.connect_plan.json",
            "agora.v1.CommandRequest.disconnect.json",
            "agora.v1.GitHubStateReported.read_only.json",
            "agora.v1.ProjectGitHubResult.read_only.json",
            "agora.v1.ProjectGitHubResult.unauthorized.json",
        ]
    );
}

#[test]
fn the_commands_and_answers_read_as_the_new_arms() {
    use v1::command_ok::Result as Ok_;
    use v1::command_request::Command;
    let req = |name: &str| v1::CommandRequest::decode(fixture(name).as_slice()).expect(name);

    let plan = req("agora.v1.CommandRequest.connect_plan.bin");
    assert_eq!(plan.target_node, "laptop");
    assert!(
        matches!(plan.command, Some(Command::ProjectGithubConnectPlan(p)) if p.project_id.starts_with("id:"))
    );
    let connect = req("agora.v1.CommandRequest.connect.bin");
    let Some(Command::ProjectGithubConnect(c)) = connect.command else {
        panic!("not a connect: {connect:?}")
    };
    assert_eq!(c.repository, "owner/repo");
    assert_eq!(c.authorization.expect("signed").signature.len(), 64);
    // On the node's own control socket a connect needs no signature.
    let local = req("agora.v1.CommandRequest.connect_local.bin");
    let Some(Command::ProjectGithubConnect(c)) = local.command else {
        panic!("not a connect: {local:?}")
    };
    assert!(c.authorization.is_none() && local.target_node.is_empty());
    let disconnect = req("agora.v1.CommandRequest.disconnect.bin");
    assert!(matches!(
        disconnect.command,
        Some(Command::ProjectGithubDisconnect(_))
    ));

    let ok = |name: &str| v1::CommandOk::decode(fixture(name).as_slice()).expect(name);
    let planned = ok("agora.v1.CommandOk.connect_plan.bin");
    let Some(Ok_::ProjectGithubConnectPlan(p)) = planned.result else {
        panic!("not a plan: {planned:?}")
    };
    assert_eq!(
        (p.repository.as_str(), p.repository_id, p.private),
        ("owner/repo", 123_456_789, true)
    );
    let connected = ok("agora.v1.CommandOk.connected.bin");
    let Some(Ok_::ProjectGithubConnected(c)) = connected.result else {
        panic!("not connected: {connected:?}")
    };
    // A public repository: `private` is absent on the wire.
    assert_eq!(
        (c.repository.as_str(), c.repository_id, c.private),
        ("Acme/Tools", 42, false)
    );

    let read = v1::ProjectGitHubResult::decode(
        fixture("agora.v1.ProjectGitHubResult.read_only.bin").as_slice(),
    )
    .expect("result");
    assert!(read.read_only && read.can_refresh && !read.can_prepare_action);
    assert_eq!(read.node_id, "laptop");
    // The node step: a gh binding's report says it reads only; the hub copies it to `ProjectGitHubResult.read_only`.
    let reported = v1::GitHubStateReported::decode(
        fixture("agora.v1.GitHubStateReported.read_only.bin").as_slice(),
    )
    .expect("report");
    assert!(reported.read_only);
    assert_eq!(reported.repository_id, 123_456_789);
    // ADR-0172 decision 2: a logged-out `gh` reads as its own state, not "unavailable".
    let unauthorized = v1::ProjectGitHubResult::decode(
        fixture("agora.v1.ProjectGitHubResult.unauthorized.bin").as_slice(),
    )
    .expect("result");
    assert_eq!(
        unauthorized.summary.expect("summary").state(),
        v1::GitHubPollState::Unauthorized
    );
}

#[test]
fn project_github_connect_v1_vectors_follow_the_documented_layout() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/signing/project-github-connect-v1.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON");
    let cases = doc["cases"].as_array().expect("cases");
    assert!(cases.len() >= 3);
    let s = |c: &serde_json::Value, k: &str| c[k].as_str().expect(k).to_string();
    for c in cases {
        let bytes = project_github_connect_message(
            &s(c, "node_id"),
            &s(c, "project_id"),
            &s(c, "repository"),
            &s(c, "nonce"),
            c["expires_at_ms"].as_u64().expect("expires_at_ms"),
        );
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, s(c, "signed_hex"), "{}", s(c, "name"));
    }
}

#[test]
fn the_capability_and_the_codes_are_named() {
    assert_eq!(handshake::GITHUB_GH_READ_V1, "github.gh_read.v1");
    assert!(handshake::NAMED.contains(&handshake::GITHUB_GH_READ_V1));
    for (code, text, params) in [
        (
            ErrorCode::GithubBindingReadOnly,
            "github.binding_read_only",
            &[][..],
        ),
        (ErrorCode::GithubGhMissing, "github.gh_missing", &[]),
        (ErrorCode::GithubGhLoggedOut, "github.gh_logged_out", &[]),
        (
            ErrorCode::GithubRemoteNotGithub,
            "github.remote_not_github",
            &["reason", "host"],
        ),
        (
            ErrorCode::GithubRepositoryMismatch,
            "github.repository_mismatch",
            &["repository"],
        ),
    ] {
        assert_eq!(code.as_str(), text);
        assert_eq!(code.params(), params, "{text}");
    }
}
