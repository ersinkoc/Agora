//! ADR-0199 (t-11671, the schema step): golden fixtures for attach.proto in `schema/fixtures/attach/` as `agora.v1.<Message>.<case>.json`
//! plus `.bin`: a chunk of an image (`CommandRequest.agent_attach` 238), its two answers (`CommandOk.agent_attach` 114) and a prompt that names
//! two uploaded images (`AgentPrompt.attachment_ids` 3), and the kinds' `paste_image` (`AgentKind` 17, 18). Amendment A adds a person's chat entry
//! that names the two images sent with it (`ChatEntry.attachments` 22). A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test attach`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/attach")
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.Event" => re::<v1::Event>(bin),
        "agora.v1.CommandRequest" => re::<v1::CommandRequest>(bin),
        "agora.v1.CommandResponse" => re::<v1::CommandResponse>(bin),
        "agora.v1.ChatEntry" => re::<v1::ChatEntry>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_attach_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
    assert_eq!(seen, 6, "one fixture per case");
}

/// The arms carry what they say: a chunk's image id, place and size, the first answer (not complete, no file), the last answer (the file's
/// name and path) and a prompt's two image ids.
#[test]
fn the_attach_messages_decode_to_their_arms() {
    let chunk =
        v1::CommandRequest::decode(bin("agora.v1.CommandRequest.agent-attach.bin").as_slice())
            .expect("request");
    let Some(v1::command_request::Command::AgentAttach(a)) = chunk.command else {
        panic!("not an AgentAttach");
    };
    assert_eq!(
        (a.agent_id.as_str(), a.attachment_id.len(), a.index, a.total),
        ("agent-7", 16, 0, 2)
    );
    assert_eq!((a.mime.as_str(), a.size), ("image/png", 786_432));
    let more = v1::CommandResponse::decode(
        bin("agora.v1.CommandResponse.agent-attach-more.bin").as_slice(),
    )
    .expect("response");
    assert!(matches!(
        more.result,
        Some(v1::command_response::Result::Ok(v1::CommandOk { result: Some(v1::command_ok::Result::AgentAttach(r)) })) if !r.complete && r.path.is_empty()
    ));
    let done = v1::CommandResponse::decode(
        bin("agora.v1.CommandResponse.agent-attach-done.bin").as_slice(),
    )
    .expect("response");
    assert!(matches!(
        done.result,
        Some(v1::command_response::Result::Ok(v1::CommandOk { result: Some(v1::command_ok::Result::AgentAttach(r)) })) if r.complete && r.name == "k3x9q2.png" && r.path.ends_with("/agent-7/k3x9q2.png")
    ));
    let prompt = v1::CommandRequest::decode(
        bin("agora.v1.CommandRequest.agent-prompt-with-images.bin").as_slice(),
    )
    .expect("request");
    assert!(matches!(
        prompt.command,
        Some(v1::command_request::Command::AgentPrompt(p)) if p.attachment_ids.len() == 2 && p.attachment_ids.iter().all(|i| i.len() == 16)
    ));
}

/// ADR-0199: a kind says how it takes an image, and the answer of a node that does not say reads as empty.
#[test]
fn a_kind_says_how_it_takes_an_image() {
    let kinds = v1::CommandResponse::decode(
        bin("agora.v1.CommandResponse.agent-kinds-paste.bin").as_slice(),
    )
    .expect("response");
    let Some(v1::command_response::Result::Ok(v1::CommandOk {
        result: Some(v1::command_ok::Result::AgentKinds(k)),
    })) = kinds.result
    else {
        panic!("not AgentKinds");
    };
    let said: Vec<_> = k
        .kinds
        .iter()
        .map(|k| {
            (
                k.kind.as_str(),
                k.paste_image.as_str(),
                k.paste_image_prefix.as_str(),
            )
        })
        .collect();
    assert_eq!(
        said,
        [("claude-code", "path", ""), ("wrongstack-acp", "acp", "")]
    );
    // A kind that an older node sent (no fields 17 and 18) says nothing.
    let old = v1::AgentKind::decode(&b"\x0a\x01x"[..]).expect("decode");
    assert!(old.paste_image.is_empty() && old.paste_image_prefix.is_empty());
}

/// An old prompt (the published fixture) has no image ids: the field is additive.
#[test]
fn an_old_prompt_decodes_with_no_images() {
    let old = std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/v1/agora.v1.AgentPrompt.bin"),
    )
    .expect("read");
    let p = v1::AgentPrompt::decode(old.as_slice()).expect("decode");
    assert!(p.attachment_ids.is_empty());
    assert_eq!(p.encode_to_vec(), old);
}

/// ADR-0199 Amendment A: a person's entry names the images sent with it, by the id the window uploaded each under, the node's type and the size;
/// no path and no file name ride in it.
#[test]
fn a_persons_chat_entry_names_the_images_sent_with_it() {
    let e = v1::ChatEntry::decode(bin("agora.v1.ChatEntry.user-with-images.bin").as_slice())
        .expect("decode");
    assert_eq!(e.role, v1::ChatRole::User as i32);
    assert_eq!(e.text, "What is wrong in this screenshot?");
    let got: Vec<_> = e
        .attachments
        .iter()
        .map(|a| (a.attachment_id.clone(), a.mime.as_str(), a.size))
        .collect();
    assert_eq!(
        got,
        vec![
            ((0u8..16).collect::<Vec<_>>(), "image/png", 245_760),
            ((16u8..32).collect::<Vec<_>>(), "image/jpeg", 1_048_576),
        ]
    );
    assert!(e.path.is_empty());
}

/// The published entry (an agent's, before Amendment A) decodes with no attachments and re-encodes to the same bytes: the field is additive.
#[test]
fn an_old_chat_entry_decodes_with_no_attachments() {
    let old = std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/v1/agora.v1.ChatEntry.bin"),
    )
    .expect("read");
    let e = v1::ChatEntry::decode(old.as_slice()).expect("decode");
    assert!(e.attachments.is_empty());
    assert_eq!(e.encode_to_vec(), old);
}
