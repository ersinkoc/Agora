//! M2.6 review finding 1 (Windows, where a terminal travels inside the frame): a terminal reference that comes as the answer to
//! `Hello`, before the node checked who serves the endpoint, is never imported. A squatter answering `Hello` with a `TerminalRef`
//! naming two handles the node holds for something else must not make the node take them, and closing them when the answer is
//! refused would close what the node still uses.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::time::Duration;

use agora_node::holder_link::{
    read_frame, write_frame, AgentInfo, AgentState, Client, LinkError, Reply, Request,
    TerminalInfo, LINK_VERSION,
};

#[test]
fn a_terminal_reference_answering_hello_is_refused_and_closes_nothing() {
    // A pipe of this process, one way each end, as a held terminal's are: what a squatter would name.
    let (mut reader, mut writer) = std::io::pipe().unwrap();
    let value = |h: std::os::windows::io::RawHandle| h as usize as u64;
    let mut reference = vec![1u8];
    reference.extend_from_slice(&value(writer.as_raw_handle()).to_be_bytes());
    reference.extend_from_slice(&value(reader.as_raw_handle()).to_be_bytes());

    let dir = std::env::temp_dir().join(format!("agora-hl-hello-ref-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("hold.sock");
    let listener = agora_platform::local_listen(&path).unwrap();
    let serve = std::thread::spawn(move || {
        let mut s = listener.accept().unwrap();
        let (payload, _) = read_frame(&mut s, Duration::from_secs(10))
            .unwrap()
            .unwrap();
        assert!(matches!(
            Request::decode(&payload).unwrap(),
            Request::Hello { .. }
        ));
        let answer = Reply::TerminalRef {
            info: TerminalInfo {
                info: AgentInfo {
                    agent: "a1".into(),
                    pid: std::process::id(),
                    state: AgentState::Running,
                },
                buffer_dropped: false,
                buffer: Vec::new(),
            },
            terminal: reference,
        };
        write_frame(&mut s, &answer.encode(), None).unwrap();
        let _ = read_frame(&mut s, Duration::from_secs(2));
    });

    let got = Client::connect_with_version(&path, LINK_VERSION);
    assert!(
        matches!(got, Err(LinkError::Malformed(_))),
        "{:?}",
        got.err()
    );
    drop(got);
    let _ = serve.join();

    // Both ends are still this test's own: nothing of the refused answer was taken, and nothing was closed.
    writer.write_all(b"still mine").unwrap();
    writer.flush().unwrap();
    let mut buf = [0u8; 10];
    reader.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, b"still mine");
    let _ = std::fs::remove_dir_all(&dir);
}
