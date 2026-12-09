//! ADR-0160 step 4: a program on pipes (an adapter) started through `agora start-step` (the real binary) gets what the fork path
//! gives it: the same process group and session as its starter (no session of its own), its input and output on the pipes and its
//! error on the starter's, only its three standard streams, the folder, the environment it was given and nothing else, and Landlock
//! where it is confined. A program that is not there fails the start as the fork path's does. Linux only (elsewhere it returns).
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_platform::{
    sandbox_supported, start_piped_forked, start_piped_through_step, PipedStart, Sandbox,
    START_STEP_SUPPORTED,
};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

fn agora() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_agora"))
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agora-piped-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::canonicalize(&d).unwrap()
}

/// What the program sees of itself, one fact a line: read from its own `/proc` entry with the shell's builtins (no other process),
/// except its descriptors. Those are listed by one plain `ls` the shell waits on (t-4747): under a pipeline (`ls … | sort`) or a
/// redirection the shell holds a pipe end or a saved stream of its own while `ls` reads, and a busy CI runner listed that as an extra
/// "3" (run 48187713427; `strace -f -e inject=clone:delay_exit=…` shows it every time). A plain command holds nothing extra.
const FACTS: &str = r#"read -r line; echo "in=$line"
read -r stat < /proc/$$/stat; set -- $stat; echo "pgrp=$5 session=$6"
printf fds=; ls -m /proc/$$/fd
echo "err=$(readlink /proc/$$/fd/2)"
echo "cwd=$(pwd)"
echo "umask=$(umask)"
while read -r l; do case "$l" in NoNewPrivs*) echo "$l";; esac; done < /proc/$$/status
env | sort | grep -v '^_=' | sed 's/^/env /'
echo x > "$ALLOWED/ok" 2>/dev/null && echo wrote-allowed || echo refused-allowed
(echo x > "$DENIED/no") 2>/dev/null && echo wrote-denied || echo refused-denied
"#;

fn start(dir: &Path, confined: bool) -> PipedStart {
    let (allowed, denied) = (dir.join("allowed"), dir.join("denied"));
    std::fs::create_dir_all(&allowed).unwrap();
    std::fs::create_dir_all(&denied).unwrap();
    PipedStart {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), FACTS.into()],
        env: vec![
            ("PATH".into(), "/usr/bin:/bin".into()),
            ("ALLOWED".into(), allowed.clone().into()),
            ("DENIED".into(), denied.into()),
            ("AGORA_PIPED_MARK".into(), "x y".into()),
        ],
        cwd: Some(allowed.clone()),
        sandbox: confined.then(|| Sandbox {
            read: ["/usr", "/lib", "/lib64", "/bin", "/etc", "/proc"]
                .map(PathBuf::from)
                .to_vec(),
            write: vec![allowed, "/dev".into()],
            ..Default::default()
        }),
        pass: None,
    }
}

/// Sends one line, then reads everything the program writes until it ends.
fn facts(mut child: std::process::Child) -> Vec<String> {
    let mut input = child.stdin.take().unwrap();
    input.write_all(b"hello\n").unwrap();
    drop(input);
    let mut out = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    assert!(child.wait().unwrap().success(), "{out}");
    out.lines().map(str::to_string).collect()
}

fn own_stat() -> (String, String) {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
    // After the name's closing parenthesis: state, ppid, pgrp, session.
    let rest: Vec<&str> = stat
        .rsplit_once(')')
        .unwrap()
        .1
        .split_whitespace()
        .collect();
    (rest[2].to_string(), rest[3].to_string())
}

#[test]
fn a_piped_program_gets_from_the_step_what_the_fork_gives_it() {
    if !START_STEP_SUPPORTED {
        return;
    }
    let mut cases = vec![false];
    if sandbox_supported() {
        cases.push(true);
    } else {
        eprintln!("this machine cannot confine: the confined case is skipped");
    }
    let (pgrp, session) = own_stat();
    let err = std::fs::read_link("/proc/self/fd/2").unwrap();
    for confined in cases {
        let dir = scratch(if confined { "confined" } else { "open" });
        let s = start(&dir, confined);
        let forked = facts(start_piped_forked(&s).unwrap());
        let _ = std::fs::remove_file(dir.join("allowed/ok"));
        let stepped = facts(start_piped_through_step(&s, agora()).unwrap());
        assert_eq!(stepped, forked, "confined: {confined}");
        let has = |l: &str| stepped.iter().any(|x| x == l);
        assert!(has("in=hello"), "{stepped:?}");
        assert!(
            has(&format!("pgrp={pgrp} session={session}")),
            "{stepped:?}"
        );
        assert!(has("fds=0, 1, 2"), "{stepped:?}");
        assert!(has(&format!("err={}", err.display())), "{stepped:?}");
        assert!(
            has(&format!("cwd={}", dir.join("allowed").display())),
            "{stepped:?}"
        );
        assert!(has("env AGORA_PIPED_MARK=x y"), "{stepped:?}");
        assert!(has("wrote-allowed"), "{stepped:?}");
        assert_eq!(has("refused-denied"), confined, "{stepped:?}");
        assert_eq!(has("NoNewPrivs:\t1"), confined, "{stepped:?}");
        // Nothing of the test's own environment.
        assert!(
            !stepped.iter().any(|l| l.starts_with("env CARGO")),
            "{stepped:?}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn a_piped_program_that_is_not_there_fails_as_a_fork_would() {
    if !START_STEP_SUPPORTED {
        return;
    }
    let dir = scratch("missing");
    let mut s = start(&dir, false);
    s.program = "/nonexistent/agora-piped-program".into();
    let forked = start_piped_forked(&s).err().unwrap();
    let stepped = start_piped_through_step(&s, agora()).err().unwrap();
    assert_eq!(stepped.kind(), forked.kind());
    assert_eq!(stepped.raw_os_error(), forked.raw_os_error());
    let mut s = start(&dir, false);
    s.cwd = Some("/nonexistent/agora-piped-folder".into());
    let forked = start_piped_forked(&s).err().unwrap();
    let stepped = start_piped_through_step(&s, agora()).err().unwrap();
    assert_eq!(stepped.raw_os_error(), forked.raw_os_error());
    let _ = std::fs::remove_dir_all(dir);
}
