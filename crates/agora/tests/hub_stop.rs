//! K14: `agora hub run` stops cleanly on a stop request (SIGTERM on Unix, the stop event on Windows, as `agora down` asks): it writes the
//! audit trail's open minutes, ends its tunnels and exits 0 within about 2 s, instead of being killed by the signal. A scratch hub only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn a_stop_request_ends_the_hub_cleanly_and_quickly() {
    let root = std::env::temp_dir().join(format!("agora-hub-stop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("home")).unwrap();
    let mut hub = Command::new(env!("CARGO_BIN_EXE_agora"))
        .args(["hub", "run", "--listen", "127.0.0.1:0", "--hub-dir"])
        .arg(root.join("hub"))
        .env("AGORA_HOME", root.join("home"))
        .env("AGORA_LANG", "en")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(hub.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert!(line.contains("running on"), "{line}");
    std::thread::spawn(move || std::io::copy(&mut out, &mut std::io::sink()));
    // Give the runtime a moment to be waiting in its loop, as a long-running hub is.
    std::thread::sleep(Duration::from_millis(300));
    let asked = Instant::now();
    agora_platform::terminate_process(hub.id()).unwrap();
    let status = loop {
        if let Some(s) = hub.try_wait().unwrap() {
            break s;
        }
        assert!(
            asked.elapsed() < Duration::from_secs(5),
            "the hub did not end within 5 s of the stop request"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    let took = asked.elapsed();
    assert!(
        status.success(),
        "a clean stop exits 0, not by the signal: {status:?}"
    );
    assert!(took < Duration::from_secs(3), "{took:?}");
    let _ = std::fs::remove_dir_all(&root);
}
