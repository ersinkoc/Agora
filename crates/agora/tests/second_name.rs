//! ADR-0188 (S3): the program started by its second name `wing` (a hard link, Windows' form, and on Unix a symlink, as the installers
//! make them) reads `wing run` as `agora wing run` and says `wing` in its help. The links live in a folder beside the built program, on
//! its own file system, and are removed at the end.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

fn run(program: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(program)
        .args(args)
        .env("AGORA_HOME", home)
        .env("AGORA_LANG", "en")
        .output()
        .unwrap()
}

fn check(wing: &Path, home: &Path) {
    let version = run(wing, home, &["--version"]);
    assert!(version.status.success(), "{version:?}");
    let help = String::from_utf8_lossy(&run(wing, home, &["--help"]).stdout).into_owned();
    assert!(help.contains("  wing run [--socket PATH]"), "{help}");
    assert!(help.contains("  wing hub run"), "{help}");
    assert!(!help.contains("  agora "), "{help}");
    // `wing run --help` is `agora wing run --help`: the run lines, and where the whole page is.
    let narrowed =
        String::from_utf8_lossy(&run(wing, home, &["run", "--help"]).stdout).into_owned();
    assert!(
        narrowed.contains("  wing run [--socket PATH]"),
        "{narrowed}"
    );
    assert!(!narrowed.contains("wing hub run"), "{narrowed}");
    assert!(narrowed.contains("wing --help"), "{narrowed}");
    // A mistyped wing command: the usage error, in `wing`'s words.
    let bad = run(wing, home, &["trust", "--bogus"]);
    assert_eq!(bad.status.code(), Some(2), "{bad:?}");
    let err = String::from_utf8_lossy(&bad.stderr);
    assert!(err.contains("  wing trust DEVICE_ID"), "{err}");
}

#[test]
fn the_second_name_reads_wing_run_and_says_wing() {
    let agora = PathBuf::from(AGORA);
    let dir = agora
        .parent()
        .unwrap()
        .join(format!("second-name-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let home = dir.join("home");
    let exe = std::env::consts::EXE_SUFFIX;
    // Started as `agora`, nothing changes.
    let plain = String::from_utf8_lossy(&run(&agora, &home, &["--help"]).stdout).into_owned();
    assert!(plain.contains("  agora wing run"), "{plain}");
    let hard = dir.join(format!("wing{exe}"));
    std::fs::hard_link(&agora, &hard).unwrap();
    check(&hard, &home);
    std::fs::remove_file(&hard).unwrap();
    #[cfg(unix)]
    {
        let link = dir.join("wing");
        std::os::unix::fs::symlink(&agora, &link).unwrap();
        check(&link, &home);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
