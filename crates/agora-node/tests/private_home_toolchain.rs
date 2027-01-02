//! t-17803: a test that moves its home first still builds the fake agent from the developer's own cargo and rustup folders, so it
//! needs no network. One test alone in this file: it changes the variables of its whole process.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "private_home/mod.rs"]
mod private_home;
use std::path::PathBuf;

#[test]
fn a_moved_home_leaves_cargo_and_rustup_where_they_were() {
    let person =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("person-{}", std::process::id()));
    for folder in [".cargo", ".rustup"] {
        std::fs::create_dir_all(person.join(folder)).unwrap();
    }
    // As a test program finds it that was started by nothing of cargo's: on Windows with the person's profile alone.
    for name in [
        "AGORA_TEST_REAL_HOME",
        "CARGO_HOME",
        "RUSTUP_HOME",
        "HOME",
        "USERPROFILE",
    ] {
        std::env::remove_var(name);
    }
    let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::set_var(home, &person);

    let own = private_home::init();

    assert_ne!(own, &person);
    assert_eq!(
        std::env::var_os("HOME").map(PathBuf::from).as_ref(),
        Some(own)
    );
    for (name, folder) in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")] {
        assert_eq!(
            std::env::var_os(name).map(PathBuf::from),
            Some(person.join(folder)),
            "{name}"
        );
    }
    let _ = std::fs::remove_dir_all(&person);
}
