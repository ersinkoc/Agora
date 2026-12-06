#![allow(clippy::expect_used)] // expect is allowed in tests

use std::process::Command;

fn run(script: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_agora-fake-agent"))
        .args(["--script", script])
        .output()
        .expect("spawn fake agent")
}

#[test]
fn reproduces_working_blocked_idle() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let out = run(&format!("{dir}/fixtures/working-blocked-idle.toml"));
    assert!(out.status.success());
    let s = String::from_utf8_lossy(&out.stdout);
    let working = s.find("Thinking...").expect("working frame");
    let blocked = s.find("Allow Bash").expect("blocked frame");
    let idle = s.find("Done.").expect("idle frame");
    assert!(working < blocked && blocked < idle);
}

#[test]
fn missing_script_fails() {
    let out = run("/nonexistent.toml");
    assert_eq!(out.status.code(), Some(1));
}

/// t-3688: the probe (`--probe-directory`) stays up reading its input whatever bytes arrive, one that is not UTF-8 included, and ends
/// only at the end of its input. It read lines into a `String`, which fails on such a byte, and then ended with success: a parent agent
/// that exits on its own, as in the agent_spawn flake (`docs/backlog/follow-ups.md`).
#[test]
fn the_probe_stays_up_on_input_that_is_not_utf8() {
    use std::io::Write;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    struct Folder(std::path::PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = Folder(std::env::temp_dir().join(format!("agora-fake-probe-{}", std::process::id())));
    std::fs::create_dir_all(&dir.0).expect("folder");
    let mut probe = Command::new(env!("CARGO_BIN_EXE_agora-fake-agent"))
        .arg("--probe-directory")
        .arg(dir.0.join("probe-{pid}.json"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn fake agent");
    let report = dir.0.join(format!("probe-{}.json", probe.id()));
    let end = Instant::now() + Duration::from_secs(30);
    while !report.exists() {
        assert!(Instant::now() < end, "the probe never wrote its report");
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut input = probe.stdin.take().expect("stdin");
    // A line of text (the control), then one holding bytes that are not UTF-8.
    input.write_all(b"text\n").expect("write");
    input.write_all(b"\xff\xfe\x80 not utf-8\n").expect("write");
    input.flush().expect("flush");
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        if let Some(status) = probe.try_wait().expect("try_wait") {
            panic!("the probe ended on input that is not UTF-8 ({status}), before the end of its input");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    // The end of its input ends it, with success.
    drop(input);
    assert!(probe.wait().expect("wait").success());
}
