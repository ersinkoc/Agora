//! ADR-0160 step 4: a program on pipes (an adapter) started through `agora start-step` (the real binary) gets what the fork path
//! gives it: a process group and a session of its own (t-5326), its input and output on the pipes and its
//! error on the starter's, only its three standard streams, the folder, the environment it was given and nothing else, and Landlock
//! where it is confined. A program that is not there fails the start as the fork path's does. Linux only (elsewhere it returns).
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "support/download.rs"]
mod scratch_folder;

#[path = "../../agora-fake-agent/support/child_output.rs"]
mod child_output;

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
read -r stat < /proc/$$/stat; set -- $stat; [ "$5" = "$$" ] && echo own-group || echo "pgrp=$5"; [ "$6" = "$$" ] && echo own-session || echo "session=$6"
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
        // t-5326: a program on pipes leads a process group and a session of its own, by either path.
        assert!(has("own-group") && has("own-session"), "{stepped:?}");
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

/// What a program and a program it starts run at: their nice values (`/proc/<pid>/stat`'s 19th field) and the program's I/O class as
/// `ionice` reads it ("none" where there is no `ionice`).
const PRIORITY: &str = r#"read -r stat < /proc/$$/stat; set -- $stat; echo "nice=${19}"
sh -c 'read -r stat < /proc/$$/stat; set -- $stat; echo "child=${19}"'
if command -v ionice >/dev/null; then echo "io=$(ionice -p $$ | cut -d: -f1)"; else echo io=none; fi
"#;

/// t-11275 (ADR-0197): a job starts at the lowest CPU priority and in the idle I/O class by either path, and what it starts inherits
/// both; a program that is not a job keeps its starter's. Run outside `nice`/`ionice` to see it fail without the step's priority.
#[test]
fn a_background_program_runs_at_the_lowest_priority_by_either_path() {
    if !START_STEP_SUPPORTED {
        return;
    }
    let dir = scratch("background");
    let own = {
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", PRIORITY])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let field = |text: &str, key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .map(str::to_string)
            .unwrap_or_default()
    };
    let run = |background: bool, stepped: bool| {
        let mut s = start(&dir, false);
        s.args = vec!["-c".into(), PRIORITY.into()];
        s.background = background;
        let mut child = if stepped {
            start_piped_through_step(&s, agora()).unwrap()
        } else {
            start_piped_forked(&s).unwrap()
        };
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
    };
    for stepped in [false, true] {
        let job = run(true, stepped);
        assert_eq!(field(&job, "nice="), "19", "stepped: {stepped}: {job}");
        assert_eq!(field(&job, "child="), "19", "stepped: {stepped}: {job}");
        let io = field(&job, "io=");
        assert!(io == "idle" || io == "none", "stepped: {stepped}: {job}");
        let plain = run(false, stepped);
        assert_eq!(
            field(&plain, "nice="),
            field(&own, "nice="),
            "stepped: {stepped}: {plain}"
        );
        assert_eq!(
            field(&plain, "io="),
            field(&own, "io="),
            "stepped: {stepped}: {plain}"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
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

/// Whether a process of this machine is in the process group `group` (its `/proc` stat's fifth field).
fn group_has_members(group: u32) -> bool {
    std::fs::read_dir("/proc").unwrap().flatten().any(|e| {
        std::fs::read_to_string(e.path().join("stat"))
            .ok()
            .is_some_and(|stat| {
                // The name (second field) is in parentheses and may hold spaces: the fields after it start at its last ')'.
                stat.rsplit_once(')')
                    .and_then(|(_, rest)| rest.split_whitespace().nth(2).map(str::to_string))
                    .is_some_and(|g| g == group.to_string())
            })
    })
}

fn gone_within(pid: u32, limit: std::time::Duration) -> bool {
    let end = std::time::Instant::now() + limit;
    while Path::new(&format!("/proc/{pid}")).exists() {
        if std::time::Instant::now() > end {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    true
}

/// t-10811: a program bound to its starter (a flow check, t-10418) started through the step ends with what it started when the
/// starter is killed outright, as the fork path's `end_with_parent` makes it: the step sets the parent-death signal and forks the
/// watcher, and the starter forks nothing. The starter is a middle process (this binary again, the helper below) killed here. The
/// program outlives the start's own return on the thread that started it (the parent-death signal follows that thread).
#[test]
fn a_bound_program_and_its_group_end_when_its_starter_is_killed() {
    if !START_STEP_SUPPORTED {
        return;
    }
    use std::io::BufRead;
    // The process we kill cannot reliably remove its own working folder.
    let dir = scratch_folder::Folder::new();
    let mut middle = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "starts_a_bound_group_through_the_step_and_waits",
            "--ignored",
            "--nocapture",
        ])
        .env(MIDDLE, dir.as_os_str())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = std::io::BufReader::new(middle.stdout.take().unwrap()).lines();
    let mut after = |prefix: &str| -> String {
        lines
            .by_ref()
            .map_while(Result::ok)
            .find_map(|l| child_output::after_prefix(&l, prefix).map(|p| p.trim().to_string()))
            .expect("the middle process says what it started")
    };
    let child: u32 = after("child ").parse().unwrap();
    let grandchild: u32 = after("grandchild ").parse().unwrap();
    assert_eq!(after("after the start "), "alive");
    assert!(Path::new(&format!("/proc/{grandchild}")).exists());
    // SIGKILL: the starter never runs a clean-up of its own.
    middle.kill().unwrap();
    let _ = middle.wait();
    let limit = std::time::Duration::from_secs(10);
    assert!(
        gone_within(child, limit),
        "the bound program outlived its starter"
    );
    assert!(
        gone_within(grandchild, limit),
        "what it started outlived the starter"
    );
}

/// The variable that tells [`starts_a_bound_group_through_the_step_and_waits`] it is the middle process of the test above.
const MIDDLE: &str = "AGORA_TEST_BOUND_MIDDLE";

/// Not a test: the middle process of the test above. It starts, through the step, a shell bound to it that starts a `sleep`, says
/// both ids, that the shell still runs 300 ms after the start returned, and waits to be killed. Run any other way
/// (`--include-ignored`), without [`MIDDLE`], it returns at once.
#[test]
#[ignore = "a helper process, started by a_bound_program_and_its_group_end_when_its_starter_is_killed"]
fn starts_a_bound_group_through_the_step_and_waits() {
    use std::io::BufRead;
    let Some(dir) = std::env::var_os(MIDDLE).map(PathBuf::from) else {
        return;
    };
    let mut s = start(&dir, false);
    s.args = vec![
        "-c".into(),
        "sleep 600 </dev/null >/dev/null 2>&1 & echo $!; exec sleep 600".into(),
    ];
    s.end_with_parent = true;
    s.pipe_stderr = true;
    let mut child = start_piped_through_step(&s, agora()).unwrap();
    let mut first = String::new();
    std::io::BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut first)
        .unwrap();
    println!("child {}", child.id());
    println!("grandchild {}", first.trim());
    std::thread::sleep(std::time::Duration::from_millis(300));
    let alive = child.try_wait().unwrap().is_none();
    println!("after the start {}", if alive { "alive" } else { "ended" });
    std::thread::sleep(std::time::Duration::from_secs(600));
    let _ = child.wait();
}

/// t-10811: a bound program that ends by itself leaves nothing in its group (the watcher is in it and ends with it), and its standard
/// error comes on a pipe of its own when asked (`pipe_stderr`), by the step and by the fork alike.
#[test]
fn a_bound_program_that_ends_leaves_nothing_and_its_error_comes_on_a_pipe() {
    if !START_STEP_SUPPORTED {
        return;
    }
    let dir = scratch("bound-ends");
    let mut s = start(&dir, false);
    s.args = vec!["-c".into(), "echo out; echo err >&2; sleep 0.3".into()];
    s.end_with_parent = true;
    s.pipe_stderr = true;
    for stepped in [true, false] {
        let mut child = if stepped {
            start_piped_through_step(&s, agora()).unwrap()
        } else {
            start_piped_forked(&s).unwrap()
        };
        drop(child.stdin.take());
        let group = child.id();
        let (mut out, mut err) = (String::new(), String::new());
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut err)
            .unwrap();
        assert!(child.wait().unwrap().success());
        assert_eq!(
            (out.as_str(), err.as_str()),
            ("out\n", "err\n"),
            "stepped: {stepped}"
        );
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while group_has_members(group) {
            assert!(
                std::time::Instant::now() < end,
                "the watcher outlived its program (stepped: {stepped})"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// t-10811: a start the holder would run is never bound to the node (the holder outlives it): refused before the holder is asked.
#[test]
fn a_held_start_is_never_bound_to_its_starter() {
    if !START_STEP_SUPPORTED {
        return;
    }
    let dir = scratch("bound-held");
    let mut s = start(&dir, true);
    s.end_with_parent = true;
    let mut asked = false;
    let r = agora_platform::start_piped_through_holder_with_step(&s, agora(), &mut |_| {
        asked = true;
        Err(std::io::Error::other("never"))
    });
    assert_eq!(
        r.err().map(|e| e.kind()),
        Some(std::io::ErrorKind::InvalidInput)
    );
    assert!(!asked);
    let _ = std::fs::remove_dir_all(dir);
}
