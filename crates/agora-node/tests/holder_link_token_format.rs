//! Golden fixtures of the holder link's report token frames (ADR-0118 Amendment E, link version 9, `docs/specs/holder-link.md`). As
//! for the first fixtures (`holder_link_format.rs`): a fixture is the hex of one frame's payload, a published one is never edited,
//! only added. Set `AGORA_NEW_FIXTURES=1` to write the files that are missing (it never overwrites one).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_node::holder_link::{
    version_spoken, Reply, ReportToken, Request, LINK_VERSION_KEPT, LINK_VERSION_TOKEN,
};

fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/holder-link")
        .join(format!("{name}.hex"))
}

fn hex(bytes: &[u8]) -> String {
    let mut s: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    s.push('\n');
    s
}

fn unhex(text: &str) -> Vec<u8> {
    let t: Vec<char> = text.trim().chars().collect();
    t.chunks(2)
        .map(|c| u8::from_str_radix(&c.iter().collect::<String>(), 16).expect("hex"))
        .collect()
}

fn stored(name: &str, now: &[u8]) -> Vec<u8> {
    let path = fixture(name);
    if !path.exists() && std::env::var_os("AGORA_NEW_FIXTURES").is_some() {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(&path, hex(now)).expect("write fixture");
    }
    unhex(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("fixture {name}: {e}")))
}

/// Fixed bytes, so the fixtures stay the same.
fn bytes() -> [u8; 32] {
    std::array::from_fn(|i| 0x40 + i as u8)
}

fn token() -> ReportToken {
    ReportToken::from_bytes(bytes())
}

/// The frame composed by hand from the spec: the tag, the agent as text (`u32` length and UTF-8), the pid (`u32`), the 32 bytes.
fn by_hand(tag: u8, agent: &str, pid: u32) -> Vec<u8> {
    let mut v = vec![tag];
    v.extend_from_slice(&(agent.len() as u32).to_be_bytes());
    v.extend_from_slice(agent.as_bytes());
    v.extend_from_slice(&pid.to_be_bytes());
    v.extend_from_slice(&bytes());
    v
}

#[test]
fn the_token_frames_keep_their_published_form() {
    assert_eq!(LINK_VERSION_TOKEN, 9);
    assert!(version_spoken(LINK_VERSION_TOKEN) && version_spoken(LINK_VERSION_KEPT));

    let hello = Request::Hello {
        version: LINK_VERSION_TOKEN,
    };
    let now = hello.encode();
    assert_eq!(stored("hello-v9", &now), now, "hello-v9");
    assert_eq!(Request::decode(&now).unwrap(), hello);

    let give = Request::RunToken {
        agent: "agent-7".into(),
        pid: 4242,
        token: token(),
    };
    let now = give.encode();
    assert_eq!(now, by_hand(22, "agent-7", 4242), "run-token by hand");
    assert_eq!(stored("run-token", &now), now, "run-token");
    assert_eq!(Request::decode(&now).unwrap(), give);
    assert_eq!(give.version_needed(), LINK_VERSION_TOKEN);

    let back = Reply::TerminalToken {
        agent: "agent-7".into(),
        pid: 4242,
        token: token(),
    };
    let now = back.encode();
    assert_eq!(now, by_hand(79, "agent-7", 4242), "terminal-token by hand");
    assert_eq!(stored("terminal-token", &now), now, "terminal-token");
    assert_eq!(Reply::decode(&now).unwrap(), back);
}

#[test]
fn a_cut_or_long_token_frame_is_refused() {
    let full = by_hand(22, "agent-7", 4242);
    assert!(Request::decode(&full[..full.len() - 1]).is_err(), "cut");
    let mut long = full.clone();
    long.push(0);
    assert!(Request::decode(&long).is_err(), "a byte left over");
    let back = by_hand(79, "agent-7", 4242);
    assert!(Reply::decode(&back[..back.len() - 1]).is_err(), "cut reply");
    assert!(
        Request::decode(&by_hand(22, "", 1)).is_err(),
        "an empty agent id"
    );
}

#[test]
fn a_token_is_never_printed_and_reads_back_from_its_hex() {
    let hex_now = token().to_hex();
    assert_eq!(hex_now.len(), 64);
    assert_eq!(ReportToken::from_hex(&hex_now), Some(token()));
    assert_eq!(
        ReportToken::from_hex(&hex_now.to_uppercase()),
        Some(token())
    );
    for bad in [
        "",
        "00",
        &hex_now[1..],
        &format!("{hex_now}0"),
        &format!("{}zz", &hex_now[..62]),
    ] {
        assert_eq!(ReportToken::from_hex(bad), None, "{bad:?}");
    }
    let printed = format!(
        "{:?} {:?} {:?}",
        token(),
        Request::RunToken {
            agent: "agent-7".into(),
            pid: 1,
            token: token()
        },
        Reply::TerminalToken {
            agent: "agent-7".into(),
            pid: 1,
            token: token()
        }
    );
    assert!(!printed.contains(&hex_now), "{printed}");
    assert!(!printed.contains("64, 65"), "no byte list: {printed}");
    assert!(printed.contains("ReportToken(..)"), "{printed}");
}
