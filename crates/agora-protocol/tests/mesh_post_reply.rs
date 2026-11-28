//! ADR-0074: `MeshPost.message_id`, `reply_to` and `reply_to_node` are additive. The published fixture (written before the fields
//! existed, never edited) decodes with all three empty, and the new fields round-trip.
#![allow(clippy::unwrap_used)]

use agora_protocol::v1;
use prost::Message;

#[test]
fn an_older_post_answers_nothing_and_the_new_fields_round_trip() {
    let old = std::fs::read(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/v1/agora.v1.MeshPost.bin"),
    )
    .unwrap();
    let post = v1::MeshPost::decode(old.as_slice()).unwrap();
    assert!(
        post.message_id.is_empty() && post.reply_to.is_empty() && post.reply_to_node.is_empty()
    );
    let post = v1::MeshPost {
        to: "win/agent-5".into(),
        body: "pong".into(),
        from_agent: "agent-2".into(),
        message_id: "m-12".into(),
        reply_to: "m-6".into(),
        reply_to_node: "mac".into(),
        ..Default::default()
    };
    assert_eq!(
        v1::MeshPost::decode(post.encode_to_vec().as_slice()).unwrap(),
        post
    );
}
