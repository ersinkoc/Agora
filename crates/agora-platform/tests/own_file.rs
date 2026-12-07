//! `check_own_file` (agora-ac's N3 on t-3740): before `agora node typing ask|free` replaces the node's policy file, the file that is
//! there must be a plain file of this user's with one name, or no file at all. A link, a second name or (Unix) another user's file is
//! refused and left as it was. Links that need a privilege to make (Windows symbolic links) are skipped where they cannot be made.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agora-ownfile-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[cfg(unix)]
fn symlink_file(target: &Path, link: &Path) -> bool {
    std::os::unix::fs::symlink(target, link).is_ok()
}
#[cfg(windows)]
fn symlink_file(target: &Path, link: &Path) -> bool {
    std::os::windows::fs::symlink_file(target, link).is_ok()
}

#[test]
fn a_missing_file_and_a_plain_file_of_this_user_pass() {
    let d = tmp("plain");
    let file = d.join("policy");
    agora_platform::check_own_file(&file).unwrap();
    std::fs::write(&file, "signed_commands = terminal.input\n").unwrap();
    agora_platform::check_own_file(&file).unwrap();
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_link_a_second_name_and_a_folder_are_refused_and_left_as_they_were() {
    let d = tmp("refused");
    let target = d.join("elsewhere");
    std::fs::write(&target, "keep\n").unwrap();

    let link = d.join("policy-link");
    if symlink_file(&target, &link) {
        let e = agora_platform::check_own_file(&link).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::InvalidInput, "{e}");
        assert!(std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
    }

    let second = d.join("policy-second-name");
    std::fs::hard_link(&target, &second).unwrap();
    let e = agora_platform::check_own_file(&second).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::InvalidInput, "{e}");

    let folder = d.join("policy-folder");
    std::fs::create_dir_all(&folder).unwrap();
    let e = agora_platform::check_own_file(&folder).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::InvalidInput, "{e}");

    assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep\n");
    let _ = std::fs::remove_dir_all(d);
}
