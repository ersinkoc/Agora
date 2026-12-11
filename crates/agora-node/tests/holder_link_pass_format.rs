//! Golden fixtures of the holder link's passing and terminal agent starts (`docs/specs/holder-link.md`). As for the first
//! fixtures (`holder_link_format.rs`): a fixture is the hex of one frame's payload, a published one is never edited, only added. Set
//! `AGORA_NEW_FIXTURES=1` to write the files that are missing (it never overwrites one). The descriptor travels beside the frame, so
//! it is in no fixture.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_node::holder_link::{
    version_spoken, Request, StartPipeRequest, StartRequest, LINK_VERSION_PASS,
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

/// The same values as the published `start` and `start-pipe` fixtures.
fn start() -> StartRequest {
    StartRequest {
        agent: "a1".into(),
        argv: vec!["claude".into(), "--resume".into()],
        cwd: Some("/work".into()),
        env: vec![("TERM".into(), "xterm".into())],
        env_remove: vec!["CLAUDE_CODE_*".into()],
        cols: 120,
        rows: 40,
        cpu_seconds: Some(60),
        memory_bytes: None,
    }
}

fn start_pipe() -> StartPipeRequest {
    StartPipeRequest {
        agent: "a1".into(),
        argv: vec!["agora".into(), "acp".into()],
        cwd: Some("/work".into()),
        env: vec![("PATH".into(), "/usr/bin".into())],
    }
}

#[test]
fn version_4_is_spoken_and_its_hello_keeps_the_frozen_form() {
    assert!(version_spoken(LINK_VERSION_PASS));
    let hello = Request::Hello {
        version: LINK_VERSION_PASS,
    };
    let now = hello.encode();
    assert_eq!(stored("hello-v4", &now), now, "hello-v4");
}

/// A passing start is the published start's bytes under its own tag, then the variable's name: nothing of version 3 changes.
#[test]
fn the_passing_starts_keep_their_published_form() {
    let cases = [
        (
            "start-passing",
            "start",
            Request::StartPassing {
                start: start(),
                pass_env: "AGORA_LOGIN_FD".into(),
            },
            14u8,
        ),
        (
            "start-pipe-passing",
            "start-pipe",
            Request::StartPipePassing {
                start: start_pipe(),
                pass_env: "AGORA_LOGIN_FD".into(),
            },
            15u8,
        ),
    ];
    for (name, plain, request, tag) in cases {
        let now = request.encode();
        assert_eq!(stored(name, &now), now, "{name}");
        assert_eq!(Request::decode(&now).unwrap(), request, "{name}");
        let published = unhex(&std::fs::read_to_string(fixture(plain)).unwrap());
        let name_bytes = b"AGORA_LOGIN_FD";
        let mut expected = vec![tag];
        expected.extend_from_slice(&published[1..]);
        expected.extend_from_slice(&(name_bytes.len() as u32).to_be_bytes());
        expected.extend_from_slice(name_bytes);
        assert_eq!(now, expected, "{name} is {plain} plus the name");
        // Cut anywhere, or one byte more: refused.
        for n in 0..now.len() {
            assert!(Request::decode(&now[..n]).is_err(), "{name} cut at {n}");
        }
        let mut long = now.clone();
        long.push(0);
        assert!(Request::decode(&long).is_err(), "{name} with a byte more");
    }
}

#[test]
fn the_terminal_agent_start_keeps_its_published_form_with_or_without_a_descriptor() {
    for (name, pass_env) in [
        ("start-agent", None),
        ("start-agent-passing", Some("AGORA_LOGIN_FD".into())),
    ] {
        let request = Request::StartAgent {
            start: start(),
            pass_env,
        };
        let now = request.encode();
        assert_eq!(stored(name, &now), now, "{name}");
        assert_eq!(Request::decode(&now).unwrap(), request);
        for n in 0..now.len() {
            assert!(Request::decode(&now[..n]).is_err(), "{name} cut at {n}");
        }
        let mut long = now;
        long.push(0);
        assert!(Request::decode(&long).is_err(), "{name} with a byte more");
    }
}
