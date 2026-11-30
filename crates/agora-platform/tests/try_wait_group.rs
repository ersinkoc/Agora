//! `try_wait_group` ends what a group leader left in its group once the leader ends, before the leader is collected (Unix): a shared
//! server's launcher (`agora mcp-launch`) uses it so an `npx` server's own child does not outlive it, and so the group is never
//! signalled after its number could belong to another process.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[cfg(unix)]
#[test]
fn a_leader_that_ended_takes_what_it_left_in_its_group_with_it() {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let dir = std::env::temp_dir().join(format!("agora-try-wait-group-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let left = dir.join("left.pid");
    // The leader starts a child in its group, says its pid, and ends at once.
    let mut cmd = Command::new("sh");
    cmd.arg("-c")
        .arg(format!("sleep 30 & echo $! > '{}'; exit 3", left.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    agora_platform::own_process_group(&mut cmd);
    let mut child = cmd.spawn().unwrap();
    let began = Instant::now();
    let status = loop {
        if let Some(s) = agora_platform::try_wait_group(&mut child).unwrap() {
            break s;
        }
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "the leader never ended"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(status.code(), Some(3));
    let pid: libc::pid_t = std::fs::read_to_string(&left)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    // The child it left was killed (and, its parent gone, collected by the system), well before its 30 s.
    let gone = Instant::now();
    // SAFETY: signal 0 only asks whether the process exists.
    while unsafe { libc::kill(pid, 0) } == 0 {
        assert!(
            gone.elapsed() < Duration::from_secs(10),
            "the process the leader left in its group still runs"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    // Collected once: a second call answers the same status and signals nothing.
    assert_eq!(
        agora_platform::try_wait_group(&mut child)
            .unwrap()
            .and_then(|s| s.code()),
        Some(3)
    );
    let _ = std::fs::remove_dir_all(&dir);
}
