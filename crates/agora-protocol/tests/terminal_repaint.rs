//! ADR-0100 Amendment A (t-4606): `TerminalRepaint`, the client's request for a screen on a terminal stream it subscribed (frame kind
//! `TERMINAL_REPAINT`). Its kind is none of the node's own on that stream (0 to 4, and 255 to close) nor a preview's or a release's,
//! and the message is empty today: its published fixture is zero bytes, and a field added later is skipped by a reader that does not
//! know it.
#![allow(clippy::unwrap_used)]

use agora_protocol::frame::{kinds, STREAM_CLOSE};
use agora_protocol::handshake;
use agora_protocol::v1;
use prost::Message;

#[test]
fn the_repaint_request_has_a_kind_of_its_own_and_an_empty_payload() {
    // The node's frames on a terminal stream: data, snapshot, size, exit, history (protocol.md, "Terminal relay").
    assert!(!(0..=4).contains(&kinds::TERMINAL_REPAINT));
    assert_ne!(kinds::TERMINAL_REPAINT, STREAM_CLOSE);
    // Nor any other kind a dynamic stream carries: a relayed preview connection's and a release fetch's.
    for other in [
        kinds::PREVIEW_DATA,
        kinds::PREVIEW_CREDIT,
        kinds::PREVIEW_END,
        kinds::RELEASE_DATA,
        kinds::RELEASE_CREDIT,
        kinds::RELEASE_END,
    ] {
        assert_ne!(kinds::TERMINAL_REPAINT, other);
    }
    assert_eq!(handshake::TERMINAL_REPAINT_V1, "terminal.repaint.v1");

    let fixture = std::fs::read(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/v1/agora.v1.TerminalRepaint.bin"),
    )
    .unwrap();
    assert!(fixture.is_empty());
    let request = v1::TerminalRepaint::decode(fixture.as_slice()).unwrap();
    assert!(request.encode_to_vec().is_empty());
    // A later field (any number) is skipped by today's reader, so a newer client's request still reads as a request.
    let later = [0x08, 0x01];
    assert_eq!(
        v1::TerminalRepaint::decode(later.as_slice()).unwrap(),
        v1::TerminalRepaint::default()
    );
}
