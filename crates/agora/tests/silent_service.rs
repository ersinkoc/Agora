//! F518976 and F518977: a local service that runs and answers nothing (its table of open files is full, or it hangs) is not called
//! stopped, since the advice to start one would bring a second, and no command waits for it without end.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "support/login_stand_in.rs"]
mod login_stand_in;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn home(tag: &str) -> Home {
    let home = std::env::temp_dir().join(format!("agora-si-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("data")).unwrap();
    fake_agent_bin::hide_installed_host(&home, &home.join("manifests"));
    std::fs::write(
        home.join("machine.toml"),
        "roles = [\"node\"]\nui = \"none\"\n",
    )
    .unwrap();
    Home(home)
}

/// Whether the command ended with success, and what it said. One that does not come back in a minute is ended and named.
fn run(home: &Path, words: &[&str]) -> (bool, String) {
    let out = home.join(format!("said-{}", words.join("-")));
    let file = std::fs::File::create(&out).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_agora"))
        .args(words)
        .env("AGORA_HOME", home)
        .envs(login_stand_in::env())
        .env("AGORA_LANG", "en")
        .stdin(Stdio::null())
        .stdout(file.try_clone().unwrap())
        .stderr(file)
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(60);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            panic!("agora {words:?} did not come back");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    (status.success(), std::fs::read_to_string(out).unwrap())
}

/// The lock a running service holds on its data folder.
fn held(home: &Path) -> std::fs::File {
    let lock = agora_platform::open_lock_private(&home.join("data/data.lock")).unwrap();
    lock.try_lock().unwrap();
    lock
}

#[test]
fn status_and_doctor_tell_a_silent_service_from_none() {
    let home = home("said");
    let home = &home.0;
    let (_, none) = run(home, &["status"]);
    assert!(none.contains("The local service is not running"), "{none}");
    let (_, none) = run(home, &["doctor"]);
    assert!(none.contains("No local service is running"), "{none}");

    let _lock = held(home);
    // On Unix one that takes the connection and never looks at it.
    #[cfg(unix)]
    let _socket = std::os::unix::net::UnixListener::bind(home.join("node.sock")).unwrap();
    let (_, status) = run(home, &["status"]);
    assert!(status.contains("The local service is running"), "{status}");
    assert!(status.contains("It does not answer right now"), "{status}");
    let (ok, doctor) = run(home, &["doctor"]);
    assert!(!ok, "a silent service is a failure: {doctor}");
    assert!(
        doctor.contains("The local service is running, but it does not answer"),
        "{doctor}"
    );
    assert!(!doctor.contains("No local service"), "{doctor}");
    assert!(!doctor.contains("Everything Agora needs"), "{doctor}");
}

#[test]
fn a_command_gives_a_silent_service_up_and_changes_nothing() {
    let home = home("give");
    let home: &Path = &home.0;
    let attempts = home.join("data/github-action-attempts.json");
    let _lock = held(home);
    #[cfg(unix)]
    let _socket = std::os::unix::net::UnixListener::bind(home.join("node.sock")).unwrap();
    // At the same time: each waits its whole limit.
    std::thread::scope(|s| {
        for words in [
            &["agent", "list"][..],
            &["agent", "prompt", "agent-1", "hello"][..],
        ] {
            s.spawn(move || {
                let (ok, said) = run(home, words);
                assert!(!ok, "{words:?}: {said}");
                assert!(
                    said.contains("The local service is running, but it does not answer"),
                    "{words:?}: {said}"
                );
            });
        }
    });
    // The service's own file is not touched beside it.
    std::fs::write(&attempts, "[]").unwrap();
    let (ok, said) = run(
        home,
        &[
            "node",
            "github",
            "forget",
            "00112233445566778899aabbccddeeff",
        ],
    );
    assert!(!ok, "{said}");
    assert!(said.contains("Stop it first"), "{said}");
}
