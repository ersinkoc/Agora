//! F518976: a local service that runs and takes no connection (its table of open files is full) is not called stopped. The advice to
//! start one would bring a second.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::{Command, Stdio};

#[test]
fn status_and_doctor_tell_a_silent_service_from_none() {
    let home = std::env::temp_dir().join(format!("agora-silent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("data")).unwrap();
    std::fs::write(
        home.join("machine.toml"),
        "roles = [\"node\"]\nui = \"none\"\n",
    )
    .unwrap();
    let run = |word: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_agora"))
            .arg(word)
            .env("AGORA_HOME", &home)
            .env("AGORA_LANG", "en")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let said = [out.stdout, out.stderr].concat();
        (
            out.status.success(),
            String::from_utf8_lossy(&said).into_owned(),
        )
    };
    let (_, none) = run("status");
    assert!(none.contains("The local service is not running"), "{none}");
    let (_, none) = run("doctor");
    assert!(none.contains("No local service is running"), "{none}");

    // The lock a running service holds, and nothing that answers.
    let lock = agora_platform::open_lock_private(&home.join("data/data.lock")).unwrap();
    lock.try_lock().unwrap();
    // On Unix one that takes the connection and never looks at it: neither command waits for it without end.
    #[cfg(unix)]
    let _socket = std::os::unix::net::UnixListener::bind(home.join("node.sock")).unwrap();
    let (_, status) = run("status");
    assert!(status.contains("The local service is running"), "{status}");
    assert!(status.contains("It does not answer right now"), "{status}");
    let (ok, doctor) = run("doctor");
    assert!(!ok, "a silent service is a failure: {doctor}");
    assert!(
        doctor.contains("The local service is running, but it does not answer"),
        "{doctor}"
    );
    assert!(!doctor.contains("No local service"), "{doctor}");
    assert!(!doctor.contains("Everything Agora needs"), "{doctor}");
    drop(lock);
    let _ = std::fs::remove_dir_all(&home);
}
