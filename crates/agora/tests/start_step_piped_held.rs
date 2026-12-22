//! ADR-0160 Amendment A (t-6584 step 6): a confined program on pipes (an adapter) whose start asks the holder first
//! (`start_piped_through_holder_with_step`, the real `agora start-step`). The holder is handed the node's image, the step's socket and
//! its ends of the program's three pipes, each of its kind and the right way round. A holder that cannot (`NotHere`) has the same
//! start run the program here, confined as without a holder, with its tree ended as the node's own start's is; an ask that fails runs
//! nothing; an unconfined start is never asked. Every copy of what went beside the ask is closed once the call returns. Linux only
//! (elsewhere it returns). A test binary of its own with one test: it reads this process's descriptors, which no other test changes
//! meanwhile.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_platform::{
    kill_tree, sandbox_supported, start_piped_through_holder_with_step, start_piped_through_step,
    HeldSpawn, PipedConfinedStart, PipedStart, Sandbox, START_STEP_SUPPORTED,
};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn agora() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_agora"))
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agora-piped-held-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::canonicalize(&d).unwrap()
}

/// What the program sees of itself, one fact a line, as `start_step_piped.rs` reads it.
const FACTS: &str = r#"read -r line; echo "in=$line"
read -r stat < /proc/$$/stat; set -- $stat; [ "$5" = "$$" ] && echo own-group || echo "pgrp=$5"; [ "$6" = "$$" ] && echo own-session || echo "session=$6"
printf fds=; ls -m /proc/$$/fd
echo "err=$(readlink /proc/$$/fd/2)"
echo "cwd=$(pwd)"
while read -r l; do case "$l" in NoNewPrivs*) echo "$l";; esac; done < /proc/$$/status
echo x > "$ALLOWED/ok" 2>/dev/null && echo wrote-allowed || echo refused-allowed
(echo x > "$DENIED/no") 2>/dev/null && echo wrote-denied || echo refused-denied
"#;

fn start(dir: &Path, script: &str) -> PipedStart {
    let (allowed, denied) = (dir.join("allowed"), dir.join("denied"));
    std::fs::create_dir_all(&allowed).unwrap();
    std::fs::create_dir_all(&denied).unwrap();
    PipedStart {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), script.into()],
        env: vec![
            ("PATH".into(), "/usr/bin:/bin".into()),
            ("ALLOWED".into(), allowed.clone().into()),
            ("DENIED".into(), denied.into()),
        ],
        cwd: Some(allowed.clone()),
        sandbox: Some(Sandbox {
            read: ["/usr", "/lib", "/lib64", "/bin", "/etc", "/proc"]
                .map(PathBuf::from)
                .to_vec(),
            write: vec![allowed, "/dev".into()],
            ..Default::default()
        }),
        pass: None,
        pipe_stderr: false,
        end_with_parent: false,
        background: false,
        scope: None,
        memory_max: None,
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

/// What `/proc` says of one of this process's descriptors: where it leads, and its access mode (0 read, 1 write, 2 both).
fn described(fd: i32) -> (String, u32) {
    let link = std::fs::read_link(format!("/proc/self/fd/{fd}"))
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{fd}")).unwrap();
    let flags = info
        .lines()
        .find_map(|l| l.strip_prefix("flags:"))
        .map(|f| u32::from_str_radix(f.trim(), 8).unwrap())
        .unwrap();
    (link, flags & 3)
}

/// Where each of this process's descriptors leads now.
fn open_links() -> Vec<String> {
    std::fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|e| std::fs::read_link(e.ok()?.path()).ok())
        .map(|l| l.to_string_lossy().into_owned())
        .collect()
}

/// Asks with `answer`, checking what went beside the ask, and returns the result with the socket and pipes that went (by what they
/// lead to, which names each one's inode).
fn ask_with(
    s: &PipedStart,
    answer: impl Fn() -> std::io::Result<HeldSpawn>,
) -> (std::io::Result<PipedConfinedStart>, Vec<String>) {
    let mut handed = Vec::new();
    let started = start_piped_through_holder_with_step(s, agora(), &mut |beside| {
        assert_eq!(beside.len(), 5, "the image, the step's socket, three pipes");
        let d: Vec<(String, u32)> = beside.iter().map(|h| described(h.raw_fd())).collect();
        assert_eq!(
            std::fs::canonicalize(&d[0].0).unwrap(),
            std::fs::canonicalize("/proc/self/exe").unwrap(),
            "the node's own image first"
        );
        assert!(d[1].0.starts_with("socket:"), "the step's socket: {d:?}");
        for (i, mode) in [(2, 1), (3, 0), (4, 0)] {
            assert!(d[i].0.starts_with("pipe:"), "{d:?}");
            // The holder writes the program's input and reads its output and its error.
            assert_eq!(d[i].1, mode, "pipe {i} the wrong way round: {d:?}");
        }
        handed = d[1..].iter().map(|(l, _)| l.clone()).collect();
        answer()
    });
    (started, handed)
}

#[test]
fn a_confined_piped_start_asks_the_holder_with_its_pipes_and_runs_here_when_it_cannot() {
    if !START_STEP_SUPPORTED || !sandbox_supported() {
        return;
    }
    let dir = scratch("facts");
    let s = start(&dir, FACTS);
    let stepped = facts(start_piped_through_step(&s, agora()).unwrap());
    let _ = std::fs::remove_file(dir.join("allowed/ok"));

    // `NotHere`: run here by the same start, as the node's own start through the step runs it, and nothing of the ask is left open.
    let (started, handed) = ask_with(&s, || Ok(HeldSpawn::NotHere));
    let PipedConfinedStart::Here(child, _tree) = started.unwrap() else {
        panic!("NotHere was kept by no holder");
    };
    let open = open_links();
    assert!(
        handed.iter().all(|h| !open.contains(h)),
        "a copy of what went beside the ask is still open: {handed:?}"
    );
    let here = facts(child);
    assert_eq!(here, stepped);
    let has = |l: &str| here.iter().any(|x| x == l);
    assert!(
        has("in=hello") && has("own-group") && has("own-session"),
        "{here:?}"
    );
    assert!(has("fds=0, 1, 2"), "{here:?}");
    assert!(
        has("wrote-allowed") && has("refused-denied") && has("NoNewPrivs:\t1"),
        "{here:?}"
    );

    // An ask that fails runs nothing and closes everything that went beside it.
    let ran = dir.join("allowed/ran");
    let s = start(&dir, &format!("echo x > {}", ran.display()));
    let (started, handed) = ask_with(&s, || Err(std::io::Error::other("the link failed")));
    assert!(started.is_err());
    let open = open_links();
    assert!(handed.iter().all(|h| !open.contains(h)), "{handed:?}");
    std::thread::sleep(Duration::from_millis(300));
    assert!(!ran.exists(), "a program ran after the ask failed");

    // One start only, and its tree ended as the node's own start's is: what the program started below it ends with it.
    let s = start(&dir, "sleep 60 & echo $!; read -r x");
    let (started, _) = ask_with(&s, || Ok(HeldSpawn::NotHere));
    let PipedConfinedStart::Here(mut child, tree) = started.unwrap() else {
        panic!("NotHere was kept by no holder");
    };
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let below: u32 = line.trim().parse().unwrap();
    let alive = |pid: u32| {
        std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| {
            !s.rsplit(')')
                .next()
                .unwrap_or("")
                .trim_start()
                .starts_with('Z')
        })
    };
    assert!(alive(below));
    kill_tree(&mut child, &tree);
    let end = Instant::now() + Duration::from_secs(5);
    while alive(below) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !alive(below),
        "the process below the program outlived its tree's end"
    );

    // Not confined: never asked, nothing started.
    let mut s = start(&dir, &format!("echo x > {}", ran.display()));
    s.sandbox = None;
    let mut asked = false;
    let plain = start_piped_through_holder_with_step(&s, agora(), &mut |_| {
        asked = true;
        Ok(HeldSpawn::NotHere)
    });
    assert_eq!(
        plain.err().map(|e| e.kind()),
        Some(std::io::ErrorKind::Unsupported)
    );
    assert!(!asked);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!ran.exists());
    let _ = std::fs::remove_dir_all(dir);
}
