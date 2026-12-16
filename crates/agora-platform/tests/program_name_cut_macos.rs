//! t-8837: macOS's `proc_name` cuts a file name at 31 bytes, so a program listed with a longer name was never matched by
//! `same_program_name` (the agent in a plain terminal was not recognized, its state never shown). A real process is run under each name,
//! from a deep folder (the name is the file's, never the path's).
#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;

#[test]
fn a_program_with_a_name_macos_cuts_matches_the_name_its_manifest_lists() {
    let dir = std::env::temp_dir()
        .join(format!("audit-procname-{}", std::process::id()))
        .join("d".repeat(80));
    std::fs::create_dir_all(&dir).unwrap();
    let mut checked = Vec::new();
    for listed in ["corust-agent-acp", "corust-agent-acp-with-a-long-name-x"] {
        let copy = dir.join(listed);
        std::fs::copy("/bin/sleep", &copy).unwrap();
        std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o755)).unwrap();
        // A copy of a system program loses its signature's validity on this chip: signed again ad hoc.
        std::process::Command::new("codesign")
            .args(["-f", "-s", "-"])
            .arg(&copy)
            .output()
            .unwrap();
        let mut child = std::process::Command::new(&copy).arg("30").spawn().unwrap();
        let mut name = String::new();
        for _ in 0..100 {
            name = agora_platform::process_name(child.id()).unwrap_or_default();
            if name.starts_with("corust") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let matches = agora_platform::same_program_name(&name, listed);
        let _ = child.kill();
        let _ = child.wait();
        println!(
            "listed {listed:?} ({} bytes): the system says {name:?}: matches = {matches}",
            listed.len()
        );
        checked.push((listed, name, matches));
    }
    let _ = std::fs::remove_dir_all(
        std::env::temp_dir().join(format!("audit-procname-{}", std::process::id())),
    );
    assert!(checked[0].2, "control: {:?}", checked[0]);
    assert!(
        checked[1].2,
        "EXPECTED: matches\nACTUAL: the system says {:?} for {:?}, no match",
        checked[1].1, checked[1].0
    );
}
