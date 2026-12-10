//! ADR-0171's schema step (t-5890): golden fixtures for `FolderCreate`, `RepoClone` and `RepoCloneCancel` (CommandRequest 209 to 211),
//! their answers `FolderCreateResult` / `RepoCloneStarted` (CommandOk 98 / 99), the memory-only `RepoCloneProgress` (events frame kind
//! 9) and `RepoCloneFinished` (Event 131) in `schema/fixtures/repo-clone/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture
//! is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test repo_clone`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/repo-clone")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin (run with AGORA_WRITE_FIXTURES=1)")
}

#[test]
fn the_clone_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
            "agora.v1.RepoCloneProgress" => v1::RepoCloneProgress::decode(bin.as_slice())
                .expect("typed decode")
                .encode_to_vec(),
            "agora.v1.Event" => v1::Event::decode(bin.as_slice())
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
            "agora.v1.CommandOk.clone_started.json",
            "agora.v1.CommandOk.folder_created.json",
            "agora.v1.CommandRequest.clone_branch_submodules.json",
            "agora.v1.CommandRequest.clone_cancel.json",
            "agora.v1.CommandRequest.clone_short.json",
            "agora.v1.CommandRequest.folder_create.json",
            "agora.v1.CommandRequest.folder_create_local.json",
            "agora.v1.Event.clone_auth.json",
            "agora.v1.Event.clone_cancelled.json",
            "agora.v1.Event.clone_finished.json",
            "agora.v1.RepoCloneProgress.line.json",
            "agora.v1.RepoCloneProgress.unknown_percent.json",
        ]
    );
}

#[test]
fn the_commands_and_answers_read_as_the_new_arms() {
    use v1::command_ok::Result as Ok_;
    use v1::command_request::Command;
    let req = |name: &str| v1::CommandRequest::decode(fixture(name).as_slice()).expect(name);

    let folder = req("agora.v1.CommandRequest.folder_create.bin");
    assert_eq!(folder.target_node, "laptop");
    let Some(Command::FolderCreate(f)) = folder.command else {
        panic!("not a new folder: {folder:?}")
    };
    assert_eq!(
        (f.parent.as_str(), f.name.as_str()),
        ("/home/a", "new-project")
    );
    assert_eq!(f.authorization.expect("signed").signature.len(), 64);
    // On the node's own control socket a new folder needs no signature.
    let local = req("agora.v1.CommandRequest.folder_create_local.bin");
    let Some(Command::FolderCreate(f)) = local.command else {
        panic!("not a new folder: {local:?}")
    };
    assert!(f.authorization.is_none() && local.target_node.is_empty());
    assert_eq!(f.name, "çalışma");

    let short = req("agora.v1.CommandRequest.clone_short.bin");
    let Some(Command::RepoClone(c)) = short.command else {
        panic!("not a clone: {short:?}")
    };
    // An empty name is the repository's, an empty branch the remote's default; submodules are off unless asked for.
    assert_eq!(c.address, "owner/repo");
    assert!(c.name.is_empty() && c.branch.is_empty() && !c.submodules);
    let full = req("agora.v1.CommandRequest.clone_branch_submodules.bin");
    let Some(Command::RepoClone(c)) = full.command else {
        panic!("not a clone: {full:?}")
    };
    assert_eq!((c.branch.as_str(), c.submodules), ("release/1.2", true));
    let cancel = req("agora.v1.CommandRequest.clone_cancel.bin");
    assert!(matches!(cancel.command, Some(Command::RepoCloneCancel(c)) if c.clone_id == "cl-4"));

    let ok = |name: &str| v1::CommandOk::decode(fixture(name).as_slice()).expect(name);
    assert!(matches!(ok("agora.v1.CommandOk.folder_created.bin").result,
        Some(Ok_::FolderCreate(r)) if r.path == "/home/a/new-project"));
    let started = ok("agora.v1.CommandOk.clone_started.bin");
    let Some(Ok_::RepoCloneStarted(s)) = started.result else {
        panic!("not a started clone: {started:?}")
    };
    assert_eq!(s.address, "https://github.com/owner/repo.git");

    let line =
        v1::RepoCloneProgress::decode(fixture("agora.v1.RepoCloneProgress.line.bin").as_slice())
            .expect("progress");
    assert_eq!((line.seq, line.percent), (3, 42));
    assert!(line.line.len() <= 200);
}

#[test]
fn the_outcome_reads_as_the_clone_finished_event() {
    use v1::event::Body;
    let finished = |name: &str| {
        let e = v1::Event::decode(fixture(name).as_slice()).expect(name);
        match e.body {
            Some(Body::RepoCloneFinished(f)) => f,
            other => panic!("{name}: not a finished clone: {other:?}"),
        }
    };
    let ok = finished("agora.v1.Event.clone_finished.bin");
    assert!(ok.error_code.is_empty() && ok.exit_code == 0);
    let auth = finished("agora.v1.Event.clone_auth.bin");
    assert_eq!(
        (auth.error_code.as_str(), auth.exit_code),
        ("git.clone_auth", 128)
    );
    let cancelled = finished("agora.v1.Event.clone_cancelled.bin");
    assert_eq!(
        (cancelled.error_code.as_str(), cancelled.detail.as_str()),
        ("git.clone_failed", "cancelled")
    );
    // The audit never holds a user:password part.
    for f in [ok, auth, cancelled] {
        assert!(
            !f.address.contains('@') || f.address.starts_with("git@"),
            "{f:?}"
        );
    }
}
