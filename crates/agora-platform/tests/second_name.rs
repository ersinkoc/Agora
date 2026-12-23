//! ADR-0188 (S3): the program started by its second name `wing` gives other processes, and updates, its own name `agora`. This test
//! binary stands in for the program: it is copied as `agora` into a folder of its own, given the second name beside it (a symlink on
//! Unix, a hard link, as on Windows), and started by that name in a helper mode that prints what `own_program` says.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::path::{Path, PathBuf};
use std::process::Command;

const HELPER: &str = "AGORA_SECOND_NAME_HELPER";

/// The helper: run by the test below through the second name, it prints `own_program()` and nothing else.
#[test]
fn helper_entry() {
    if std::env::var_os(HELPER).is_none() {
        return;
    }
    println!("OWN={}", agora_platform::own_program().unwrap().display());
}

fn own_program_when_started_as(program: &Path) -> PathBuf {
    let out = Command::new(program)
        .args(["--exact", "helper_entry", "--nocapture", "--test-threads=1"])
        .env(HELPER, "1")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text
        .lines()
        .find_map(|l| l.split_once("OWN=").map(|(_, rest)| rest.trim()))
        .unwrap_or_else(|| panic!("no answer from {}: {text}", program.display()));
    PathBuf::from(line)
}

fn same_file(a: &Path, b: &Path) -> bool {
    std::fs::canonicalize(a).ok() == std::fs::canonicalize(b).ok()
}

#[test]
fn a_program_started_as_wing_names_its_agora() {
    let dir = std::env::temp_dir().join(format!("agora-second-name-exec-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let exe = std::env::consts::EXE_SUFFIX;
    let agora = dir.join(format!("agora{exe}"));
    std::fs::copy(std::env::current_exe().unwrap(), &agora).unwrap();

    // Started as itself: itself.
    assert!(same_file(&own_program_when_started_as(&agora), &agora));

    // A hard link beside it (Windows' form; Linux names the link it was started by too).
    let hard = dir.join(format!("wing{exe}"));
    std::fs::hard_link(&agora, &hard).unwrap();
    let own = own_program_when_started_as(&hard);
    assert!(
        agora_platform::file_named(&own, "agora") && same_file(&own, &agora),
        "{}",
        own.display()
    );
    std::fs::remove_file(&hard).unwrap();

    // A symlink beside it (the Unix form; macOS names the link it was started by).
    #[cfg(unix)]
    {
        let link = dir.join("wing");
        std::os::unix::fs::symlink(format!("agora{exe}"), &link).unwrap();
        let own = own_program_when_started_as(&link);
        assert!(
            agora_platform::file_named(&own, "agora") && same_file(&own, &agora),
            "{}",
            own.display()
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
