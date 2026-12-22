//! ADR-0197 (t-11275 b1, macOS): a program started with `PipedStart::background` runs at the lowest CPU priority, and so does a program
//! it starts; one that is not a job keeps its starter's. The fork path is the only one on macOS. The disk policy is read back where
//! it is set, in `agora-platform`'s own test (macOS reads only its own process's).
#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_platform::{start_piped_forked, PipedStart};
use std::io::Read;

fn run(background: bool) -> String {
    let mut s = PipedStart {
        program: "/bin/sh".into(),
        args: vec![
            "-c".into(),
            "echo nice=$(/bin/ps -o nice= -p $$ | tr -d ' ')\n\
             /bin/sh -c 'echo child=$(/bin/ps -o nice= -p $$ | tr -d \" \")'"
                .into(),
        ],
        env: vec![("PATH".into(), "/usr/bin:/bin".into())],
        cwd: None,
        sandbox: None,
        pass: None,
        pipe_stderr: false,
        end_with_parent: false,
        background: false,
        scope: None,
        memory_max: None,
    };
    s.background = background;
    let mut child = start_piped_forked(&s).unwrap();
    drop(child.stdin.take());
    let mut out = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    assert!(child.wait().unwrap().success(), "{out}");
    out
}

fn field(text: &str, key: &str) -> String {
    text.lines()
        .find_map(|l| l.strip_prefix(key))
        .map(str::to_string)
        .unwrap_or_default()
}

#[test]
fn a_background_program_and_what_it_starts_run_at_nice_19() {
    let own = String::from_utf8(
        std::process::Command::new("/bin/ps")
            .args(["-o", "nice=", "-p", &std::process::id().to_string()])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();
    let job = run(true);
    assert_eq!(field(&job, "nice="), "19", "{job}");
    assert_eq!(field(&job, "child="), "19", "{job}");
    let plain = run(false);
    assert_eq!(field(&plain, "nice="), own, "{plain}");
    assert_eq!(field(&plain, "child="), own, "{plain}");
}
