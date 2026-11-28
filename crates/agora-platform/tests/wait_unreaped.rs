//! `wait_unreaped` returns only once the child has ended, on every system (M2.6): the supervisor passes a stop request on to its child
//! by pid while it waits there, so the wait must last as long as the child does. The child is this test binary run again, sleeping.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const ROLE: &str = "AGORA_WAIT_UNREAPED_TEST_ROLE";

/// Not a test: run by the test below in a fresh process. Sleeps a while, then ends.
#[test]
fn sleeping_child() {
    if std::env::var(ROLE).is_err() {
        return;
    }
    std::thread::sleep(Duration::from_millis(800));
    std::process::exit(0);
}

#[test]
fn it_returns_only_once_the_child_has_ended() {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "sleeping_child", "--test-threads=1"])
        .env(ROLE, "1")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let began = Instant::now();
    agora_platform::wait_unreaped(&child).unwrap();
    assert!(
        began.elapsed() >= Duration::from_millis(600),
        "returned after {:?}, before the child could have ended",
        began.elapsed()
    );
    // Ended, and its status is still there to be taken.
    let status = child.wait().unwrap();
    assert!(status.success(), "{status:?}");
}
