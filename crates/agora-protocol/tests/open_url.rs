//! ADR-0196's schema step (t-11156): the golden fixtures for a program's open offered in the window and for a browser in an agent's
//! tree, in `schema/fixtures/open-url/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To
//! create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test open_url`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::handshake;
use agora_protocol::v1::{self, command_ok, command_request, event};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/open-url")
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("bin")
}

#[test]
fn the_open_url_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
                .expect("typed")
                .encode_to_vec(),
            "agora.v1.CommandOk" => v1::CommandOk::decode(bin.as_slice())
                .expect("typed")
                .encode_to_vec(),
            "agora.v1.Event" => v1::Event::decode(bin.as_slice())
                .expect("typed")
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
            "agora.v1.CommandOk.open-url-taken.json",
            "agora.v1.CommandRequest.browser-close.json",
            "agora.v1.CommandRequest.open-url-take.json",
            "agora.v1.Event.browser-gone.json",
            "agora.v1.Event.browser-seen-allow-origins.json",
            "agora.v1.Event.browser-seen.json",
            "agora.v1.Event.open-url-offered-loopback.json",
            "agora.v1.Event.open-url-offered.json",
        ]
    );
}

/// The fixtures read as the arms and fields the ADR gives: an offer names no query (its code stays on the node), and the take's
/// answer is the only place the full address is.
#[test]
fn the_fixtures_read_as_the_adr_says() {
    let Some(event::Body::OpenUrlOffered(offer)) =
        v1::Event::decode(bin("agora.v1.Event.open-url-offered.bin").as_slice())
            .expect("decode")
            .body
    else {
        panic!("offer");
    };
    assert_eq!(
        (offer.agent_id.as_str(), offer.offer_id.as_str()),
        ("agent-7", "o-3")
    );
    assert_eq!(
        (offer.scheme.as_str(), offer.host.as_str(), offer.port),
        ("https", "auth.example.com", 443)
    );
    assert_eq!(offer.path, "/oauth/authorize");
    assert!(!offer.loopback);
    assert_eq!(offer.callback_port, 1455);
    let Some(event::Body::OpenUrlOffered(local)) =
        v1::Event::decode(bin("agora.v1.Event.open-url-offered-loopback.bin").as_slice())
            .expect("decode")
            .body
    else {
        panic!("loopback offer");
    };
    assert!(local.loopback);
    assert_eq!(
        (local.host.as_str(), local.port, local.callback_port),
        ("localhost", 5173, 0)
    );

    let Some(command_request::Command::OpenUrlTake(take)) =
        v1::CommandRequest::decode(bin("agora.v1.CommandRequest.open-url-take.bin").as_slice())
            .expect("decode")
            .command
    else {
        panic!("take");
    };
    assert_eq!(
        (take.agent_id, take.offer_id),
        (offer.agent_id.clone(), offer.offer_id)
    );
    let Some(command_ok::Result::OpenUrlTaken(taken)) =
        v1::CommandOk::decode(bin("agora.v1.CommandOk.open-url-taken.bin").as_slice())
            .expect("decode")
            .result
    else {
        panic!("taken");
    };
    assert!(taken
        .url
        .starts_with("https://auth.example.com/oauth/authorize?"));

    let Some(event::Body::BrowserSeen(seen)) =
        v1::Event::decode(bin("agora.v1.Event.browser-seen.bin").as_slice())
            .expect("decode")
            .body
    else {
        panic!("seen");
    };
    assert_eq!(seen.kind(), v1::BrowserKind::Chromium);
    assert!(seen.headed);
    assert_eq!(seen.devtools_port, 9222);
    assert_eq!(seen.allow_origins, "", "an older node says nothing");
    let Some(event::Body::BrowserSeen(open)) =
        v1::Event::decode(bin("agora.v1.Event.browser-seen-allow-origins.bin").as_slice())
            .expect("decode")
            .body
    else {
        panic!("seen with allow-origins");
    };
    assert_eq!(
        (open.devtools_port, open.allow_origins.as_str()),
        (9222, "*")
    );
    let Some(event::Body::BrowserGone(gone)) =
        v1::Event::decode(bin("agora.v1.Event.browser-gone.bin").as_slice())
            .expect("decode")
            .body
    else {
        panic!("gone");
    };
    let Some(command_request::Command::BrowserClose(close)) =
        v1::CommandRequest::decode(bin("agora.v1.CommandRequest.browser-close.bin").as_slice())
            .expect("decode")
            .command
    else {
        panic!("close");
    };
    assert_eq!(
        (&gone.agent_id, &gone.browser_id),
        (&seen.agent_id, &seen.browser_id)
    );
    assert_eq!(
        (&close.agent_id, &close.browser_id),
        (&seen.agent_id, &seen.browser_id)
    );
}

fn fields(pool: &DescriptorPool, message: &str) -> Vec<(String, u32)> {
    pool.get_message_by_name(message)
        .expect("message")
        .fields()
        .map(|f| (f.name().to_string(), f.number()))
        .collect()
}

fn arm(pool: &DescriptorPool, message: &str, field: &str) -> u32 {
    pool.get_message_by_name(message)
        .expect("message")
        .get_field_by_name(field)
        .expect("arm")
        .number()
}

/// The numbers agent-224 reserved (ADR-0196's build notes), the messages' fields, and the capability words, named and offered by
/// nobody yet.
#[test]
fn the_arms_and_fields_are_the_reserved_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    assert_eq!(arm(&pool, "agora.v1.Event", "open_url_offered"), 143);
    assert_eq!(arm(&pool, "agora.v1.Event", "browser_seen"), 144);
    assert_eq!(arm(&pool, "agora.v1.Event", "browser_gone"), 145);
    assert_eq!(arm(&pool, "agora.v1.CommandRequest", "open_url_take"), 234);
    assert_eq!(arm(&pool, "agora.v1.CommandRequest", "browser_close"), 235);
    assert_eq!(arm(&pool, "agora.v1.CommandOk", "open_url_taken"), 112);
    let s = |v: &[(&str, u32)]| {
        v.iter()
            .map(|(n, i)| ((*n).to_string(), *i))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        fields(&pool, "agora.v1.OpenUrlOffered"),
        s(&[
            ("agent_id", 1),
            ("offer_id", 2),
            ("scheme", 3),
            ("host", 4),
            ("port", 5),
            ("path", 6),
            ("loopback", 7),
            ("callback_port", 8),
            ("expires_at_ms", 9)
        ])
    );
    assert_eq!(
        fields(&pool, "agora.v1.OpenUrlTake"),
        s(&[("agent_id", 1), ("offer_id", 2)])
    );
    assert_eq!(fields(&pool, "agora.v1.OpenUrlTaken"), s(&[("url", 1)]));
    assert_eq!(
        fields(&pool, "agora.v1.BrowserSeen"),
        s(&[
            ("agent_id", 1),
            ("browser_id", 2),
            ("kind", 3),
            ("headed", 4),
            ("devtools_port", 5),
            ("allow_origins", 6)
        ])
    );
    for m in ["agora.v1.BrowserGone", "agora.v1.BrowserClose"] {
        assert_eq!(
            fields(&pool, m),
            s(&[("agent_id", 1), ("browser_id", 2)]),
            "{m}"
        );
    }
    assert_eq!(handshake::OPEN_URL_V1, "open_url.v1");
    assert_eq!(handshake::BROWSER_SEEN_V1, "browser.seen.v1");
    assert!(handshake::NAMED.contains(&handshake::OPEN_URL_V1));
    assert!(handshake::NAMED.contains(&handshake::BROWSER_SEEN_V1));
}
