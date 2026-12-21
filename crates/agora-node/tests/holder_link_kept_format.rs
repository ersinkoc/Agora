//! Golden fixtures of the kept confined start (ADR-0160 Amendment D, link version 8, `docs/specs/holder-link.md`, "Kept confined
//! start"). As for the first fixtures (`holder_link_format.rs`): a fixture is the hex of one frame's payload, a published one is never
//! edited, only added. Set `AGORA_NEW_FIXTURES=1` to write the files that are missing (it never overwrites one).
//!
//! The round trip alone would agree with itself whatever the order of the fields, so each request is also composed by hand from the
//! published fixture of the start it mirrors (`start-agent`, `start-pipe`), and each reply from its fields.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_node::holder_link::{
    kept_job_name_fits, KeptStart, LinkError, Reply, Request, StartPipeRequest, StartRequest,
    KEPT_JOB_PREFIX, LINK_VERSION_KEPT, MAX_AGENT_ID,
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

fn published(name: &str) -> Vec<u8> {
    unhex(&std::fs::read_to_string(fixture(name)).unwrap())
}

/// The start of the published `start-agent` fixture (`holder_link_pass_format.rs`).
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

/// The start of the published `start-pipe` fixture (`holder_link_pipes_format.rs`).
fn start_pipe() -> StartPipeRequest {
    StartPipeRequest {
        agent: "a1".into(),
        argv: vec!["agora".into(), "acp".into()],
        cwd: Some("/work".into()),
        env: vec![("PATH".into(), "/usr/bin".into())],
    }
}

const TOKEN: u64 = 0x0000_0000_0000_02a4;

/// A reference as Windows makes one (a version byte and two handle values), as `holder_link_ref_format.rs`'s.
fn reference() -> Vec<u8> {
    let mut r = vec![1u8];
    r.extend_from_slice(&0x12cu64.to_be_bytes());
    r.extend_from_slice(&0x130u64.to_be_bytes());
    r
}

const JOB_NAME: &str = "Local\\agora-keep-0123456789abcdef0123456789abcdef";

fn spawned(terminal: Vec<u8>) -> Reply {
    Reply::SpawnedKept {
        agent: "a1".into(),
        pid: 4242,
        process: 0x2b4,
        job: 0x2b8,
        job_name: JOB_NAME.into(),
        terminal,
    }
}

/// tag 78, `agent`, `pid`, `process`, `job`, `job_name`, `terminal`, written out field by field.
fn spawned_by_hand(terminal: &[u8]) -> Vec<u8> {
    let mut b = vec![78u8];
    b.extend_from_slice(&2u32.to_be_bytes());
    b.extend_from_slice(b"a1");
    b.extend_from_slice(&4242u32.to_be_bytes());
    b.extend_from_slice(&0x2b4u64.to_be_bytes());
    b.extend_from_slice(&0x2b8u64.to_be_bytes());
    b.extend_from_slice(&(JOB_NAME.len() as u32).to_be_bytes());
    b.extend_from_slice(JOB_NAME.as_bytes());
    b.extend_from_slice(&(terminal.len() as u32).to_be_bytes());
    b.extend_from_slice(terminal);
    b
}

#[test]
fn the_kept_start_requests_match_their_fixtures_and_mirror_the_published_starts() {
    let hello = Request::Hello {
        version: LINK_VERSION_KEPT,
    };
    assert_eq!(stored("hello-v8", &hello.encode()), vec![1, 0, 8]);
    assert_eq!(Request::decode(&hello.encode()).unwrap(), hello);
    let cases = [
        (
            "start-kept-terminal",
            KeptStart::Terminal {
                start: start(),
                pass_env: None,
            },
            "start-agent",
            0u8,
        ),
        (
            "start-kept-pipes",
            KeptStart::Pipes(start_pipe()),
            "start-pipe",
            1u8,
        ),
    ];
    for (name, start, mirrored, mode) in cases {
        let request = Request::StartKept {
            start,
            token: TOKEN,
        };
        let now = request.encode();
        assert_eq!(stored(name, &now), now, "{name}: encoding changed");
        assert_eq!(Request::decode(&now).unwrap(), request, "{name}");
        // tag 21, the mode, the mirrored start's body (its fixture without its tag), the token.
        let mut by_hand = vec![21u8, mode];
        by_hand.extend_from_slice(&published(mirrored)[1..]);
        by_hand.extend_from_slice(&TOKEN.to_be_bytes());
        assert_eq!(now, by_hand, "{name}");
        for n in 0..now.len() {
            assert!(Request::decode(&now[..n]).is_err(), "{name} cut at {n}");
        }
        let mut longer = now.clone();
        longer.push(0);
        assert!(
            Request::decode(&longer).is_err(),
            "{name} with a trailing byte"
        );
        let mut other_mode = now.clone();
        other_mode[1] = 2;
        assert!(
            matches!(Request::decode(&other_mode), Err(LinkError::Malformed(_))),
            "{name}: mode 2"
        );
    }
}

#[test]
fn the_kept_start_replies_match_their_fixtures_where_they_decode() {
    for (name, terminal) in [
        ("spawned-kept-terminal", reference()),
        ("spawned-kept-pipes", Vec::new()),
    ] {
        let reply = spawned(terminal.clone());
        let now = reply.encode();
        assert_eq!(stored(name, &now), now, "{name}: encoding changed");
        assert_eq!(now, spawned_by_hand(&terminal), "{name}");
        if agora_platform::TERMINAL_IN_BAND {
            assert_eq!(Reply::decode(&now).unwrap(), reply, "{name}");
            for n in 0..now.len() {
                assert!(Reply::decode(&now[..n]).is_err(), "{name} cut at {n}");
            }
        } else {
            assert!(
                matches!(Reply::decode(&now), Err(LinkError::Malformed(_))),
                "{name}: a node whose terminals travel beside the frame refuses it"
            );
        }
    }
}

/// The bounds are checked where the reply decodes at all (Windows); elsewhere every such frame is `Malformed` anyway. A job name is
/// exactly the holder's form (agent-249's N2): any other name, which might open another object, is refused at decode.
#[test]
fn a_kept_reply_past_its_bounds_or_with_another_name_is_refused() {
    let with = |agent: String, job_name: String, terminal: Vec<u8>| Reply::SpawnedKept {
        agent,
        pid: 1,
        process: 4,
        job: 8,
        job_name: job_name.into(),
        terminal,
    };
    let fine = || JOB_NAME.to_string();
    let hex32 = "0123456789abcdef0123456789abcdef";
    let names = [
        String::new(),
        format!("{KEPT_JOB_PREFIX}{}", &hex32[1..]),
        format!("{KEPT_JOB_PREFIX}{hex32}0"),
        format!("{KEPT_JOB_PREFIX}{}", hex32.to_uppercase()),
        format!("{KEPT_JOB_PREFIX}0123456789abcdef0123456789abcdeg"),
        format!("Global\\agora-keep-{hex32}"),
        format!("Local\\agora-job--{hex32}"),
    ];
    for name in &names {
        assert!(!kept_job_name_fits(name), "{name}");
    }
    assert!(kept_job_name_fits(JOB_NAME));
    let mut bad: Vec<Reply> = names
        .into_iter()
        .map(|n| with("a1".into(), n, Vec::new()))
        .collect();
    bad.extend([
        with(String::new(), fine(), Vec::new()),
        with("a".repeat(MAX_AGENT_ID + 1), fine(), Vec::new()),
        with(
            "a1".into(),
            fine(),
            vec![7u8; agora_platform::TERMINAL_REF_MAX + 1],
        ),
    ]);
    for bad in bad {
        assert!(
            matches!(Reply::decode(&bad.encode()), Err(LinkError::Malformed(_))),
            "{bad:?}"
        );
    }
    if agora_platform::TERMINAL_IN_BAND {
        let at_bounds = with(
            "a".repeat(MAX_AGENT_ID),
            fine(),
            vec![7u8; agora_platform::TERMINAL_REF_MAX],
        );
        assert_eq!(Reply::decode(&at_bounds.encode()).unwrap(), at_bounds);
    }
}

/// A kept start for an id the holder would not take is malformed, as `StartStep`'s.
#[test]
fn a_kept_start_for_an_id_too_long_or_empty_is_refused() {
    for agent in [String::new(), "a".repeat(MAX_AGENT_ID + 1)] {
        let mut s = start_pipe();
        s.agent = agent;
        let frame = Request::StartKept {
            start: KeptStart::Pipes(s),
            token: TOKEN,
        }
        .encode();
        assert!(matches!(
            Request::decode(&frame),
            Err(LinkError::Malformed(_))
        ));
    }
}

/// agent-249's S1 of the slice 4b read: a `SpawnedKept` printed with `{:?}` (a log line) never shows the kept job's name.
#[test]
fn a_kept_reply_printed_for_a_log_names_no_job() {
    let shown = format!("{:?}", spawned(vec![1, 2, 3]));
    assert!(!shown.contains("agora-keep"), "{shown}");
    assert!(shown.contains("LinkJobName(..)"), "{shown}");
    let Reply::SpawnedKept { job_name, .. } = spawned(Vec::new()) else {
        unreachable!("spawned makes a SpawnedKept")
    };
    assert_eq!(job_name.as_str(), JOB_NAME, "the name is still carried");
}
