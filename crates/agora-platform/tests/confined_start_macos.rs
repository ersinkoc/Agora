//! ADR-0160 Amendment A decision 3 (t-6584 step 7): the holder's start of a confined terminal agent on macOS, the check of its
//! descriptors, and the node's check that the process the holder answered for is sandboxed. Real terminals, real processes.
#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Read;
use std::os::fd::{FromRawFd, OwnedFd};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use agora_platform::{
    confined_as_planned, confined_descriptors_fit, start_confined_in_holder, ProcessLimits,
    TerminalHandle,
};

const PROFILE: &str = "(version 1)(allow default)";

fn pty() -> (OwnedFd, OwnedFd) {
    let (mut m, mut s) = (-1, -1);
    // SAFETY: out-pointers are valid; null name, termios and window size are allowed.
    let r = unsafe {
        libc::openpty(
            &mut m,
            &mut s,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(r, 0);
    // SAFETY: `openpty` made two fresh descriptors nothing else owns.
    unsafe { (OwnedFd::from_raw_fd(m), OwnedFd::from_raw_fd(s)) }
}

fn handle(fd: &OwnedFd) -> TerminalHandle {
    TerminalHandle::from_owned_fd(fd.try_clone().unwrap())
}

fn folder(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("agora-cs-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}

fn dir_handle(d: &std::path::Path) -> TerminalHandle {
    TerminalHandle::from_owned_fd(OwnedFd::from(std::fs::File::open(d).unwrap()))
}

fn read_until(master: &OwnedFd, end: &str) -> String {
    let mut f = std::fs::File::from(master.try_clone().unwrap());
    let until = Instant::now() + Duration::from_secs(15);
    let mut out = String::new();
    let mut buf = [0u8; 4096];
    while !out.contains(end) {
        assert!(Instant::now() < until, "no `{end}` in {out:?}");
        match f.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => out.push_str(&String::from_utf8_lossy(&buf[..n])),
        }
    }
    out
}

fn sleeper(sandboxed: bool) -> Child {
    if sandboxed {
        Command::new("sandbox-exec")
            .args(["-p", PROFILE, "sleep", "30"])
            .spawn()
            .unwrap()
    } else {
        Command::new("sleep").arg("30").spawn().unwrap()
    }
}

#[test]
fn a_descriptor_set_is_fit_only_when_every_one_is_the_kind_and_the_pair_it_must_be() {
    let d = folder("fit");
    let (m, s) = pty();
    let (m2, s2) = pty();
    let fits = |v: Vec<TerminalHandle>, login: bool| confined_descriptors_fit(&v, login);
    assert!(fits(vec![dir_handle(&d), handle(&m), handle(&s)], false));
    // The login's descriptor is the read end of a pipe, and nothing else: a pipe's write end, a file and a terminal are refused.
    let (read, write) = std::io::pipe().unwrap();
    let pipe_end = |fd: OwnedFd| TerminalHandle::from_owned_fd(fd);
    assert!(fits(
        vec![
            dir_handle(&d),
            handle(&m),
            handle(&s),
            pipe_end(OwnedFd::from(read))
        ],
        true
    ));
    assert!(!fits(
        vec![
            dir_handle(&d),
            handle(&m),
            handle(&s),
            pipe_end(OwnedFd::from(write))
        ],
        true
    ));
    assert!(!fits(
        vec![dir_handle(&d), handle(&m), handle(&s), dir_handle(&d)],
        true
    ));
    // Control cases the check must refuse: the wrong count, a master and slave of two terminals, swapped, a file for the folder.
    assert!(!fits(vec![dir_handle(&d), handle(&m), handle(&s)], true));
    assert!(!fits(vec![dir_handle(&d), handle(&m)], false));
    assert!(!fits(vec![dir_handle(&d), handle(&m), handle(&s2)], false));
    assert!(!fits(vec![dir_handle(&d), handle(&s), handle(&m)], false));
    assert!(!fits(vec![handle(&m2), handle(&m), handle(&s)], false));
    let file = d.join("f");
    std::fs::write(&file, b"x").unwrap();
    let not_a_dir =
        TerminalHandle::from_owned_fd(OwnedFd::from(std::fs::File::open(&file).unwrap()));
    assert!(!fits(vec![not_a_dir, handle(&m), handle(&s)], false));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_holder_starts_it_in_the_held_folder_on_the_slave_with_exactly_the_environment_it_was_given()
{
    let d = folder("start");
    let (m, s) = pty();
    // The folder is held, then renamed: the agent is in the folder the descriptor holds, not the one the path now names.
    let held = dir_handle(&d);
    let moved = d.with_extension("moved");
    std::fs::rename(&d, &moved).unwrap();
    std::fs::create_dir_all(&d).unwrap();
    std::env::set_var("AGORA_CS_HOLDERS_OWN", "leak");
    let argv = vec![
        "/bin/sh".to_string(),
        "-c".to_string(),
        // The folder, whether the holder's own variable came, the given one, the descriptors above 2, the terminal, a session of its own.
        "echo \"dir=$(pwd -P)|own=${AGORA_CS_HOLDERS_OWN:-none}|given=$GIVEN|tty=$([ -t 0 ] && echo yes)|pgid=$(ps -o pgid= -p $$ | tr -d ' ')\"; /usr/sbin/lsof -nP -a -p $$ -d 3-200 -Fd | sed 's/^/LSOF:/'; echo END"
            .to_string(),
    ];
    let env = vec![
        ("GIVEN".to_string(), "yes".to_string()),
        ("PATH".to_string(), "/usr/bin:/bin".to_string()),
    ];
    let mut child = start_confined_in_holder(
        &argv,
        &env,
        ProcessLimits::default(),
        vec![held, handle(&m), handle(&s)],
        None,
    )
    .unwrap();
    drop(s);
    let said = read_until(&m, "END");
    let _ = child.wait();
    let line = said
        .lines()
        .find(|l| l.starts_with("dir="))
        .unwrap_or_default();
    assert!(line.contains(&format!("dir={}", moved.display())), "{said}");
    assert!(
        line.contains("own=none"),
        "the holder's own environment came: {said}"
    );
    assert!(line.contains("given=yes"), "{said}");
    assert!(line.contains("tty=yes"), "{said}");
    // No descriptor above 2 is open in the agent: not the held folder's, not the master's, not what the holder had.
    let open: Vec<&str> = said.lines().filter(|l| l.contains("LSOF:f")).collect();
    assert!(open.is_empty(), "open descriptors in the agent: {said}");
    // A session of its own: it leads its process group, which is its process id.
    let pgid = line.split("pgid=").nth(1).unwrap().trim();
    assert_eq!(pgid, child.id().to_string(), "{said}");
    let _ = std::fs::remove_dir_all(&d);
    let _ = std::fs::remove_dir_all(&moved);
}

#[test]
fn a_start_with_the_wrong_descriptors_runs_nothing() {
    let d = folder("wrong");
    let marker = d.join("ran");
    let (m, s) = pty();
    let (_m2, s2) = pty();
    let argv = vec![
        "/bin/sh".to_string(),
        "-c".to_string(),
        format!("touch {}", marker.display()),
    ];
    for wrong in [
        // A slave of another terminal than the master's.
        vec![dir_handle(&d), handle(&m), handle(&s2)],
        // Too few.
        vec![dir_handle(&d), handle(&m)],
    ] {
        let r = start_confined_in_holder(&argv, &[], ProcessLimits::default(), wrong, None);
        assert!(r.is_err());
    }
    // An empty argv.
    let r = start_confined_in_holder(
        &[],
        &[],
        ProcessLimits::default(),
        vec![dir_handle(&d), handle(&m), handle(&s)],
        None,
    );
    assert!(r.is_err());
    std::thread::sleep(Duration::from_millis(300));
    assert!(!marker.exists(), "something ran");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_process_is_confined_as_planned_only_when_it_is_the_holders_child_and_the_system_says_it_is_sandboxed(
) {
    let me = std::process::id();
    let mut boxed = sleeper(true);
    let mut plain = sleeper(false);
    // `sandbox-exec` applies its profile and then runs the program: asked until it has.
    assert!(
        confined_as_planned(boxed.id(), me, false),
        "a sandboxed child"
    );
    // Controls: not its parent, and a process that is not sandboxed (this one waits its few seconds out), and one that is gone.
    assert!(
        !confined_as_planned(boxed.id(), me + 1, false),
        "another parent"
    );
    let began = Instant::now();
    assert!(!confined_as_planned(plain.id(), me, false), "a plain child");
    assert!(began.elapsed() < Duration::from_secs(10));
    let _ = boxed.kill();
    let _ = boxed.wait();
    let _ = plain.kill();
    let _ = plain.wait();
    assert!(
        !confined_as_planned(boxed.id(), me, false),
        "a process that ended"
    );
    // `sandbox_check` says "sandboxed" (1) for a number no process has: never taken for proof. A number no `pid_t` holds is refused too.
    assert!(
        !confined_as_planned(2_000_000_000, me, false),
        "a number no process has"
    );
    assert!(
        !confined_as_planned(u32::MAX, me, false),
        "a number no pid_t holds"
    );
}
