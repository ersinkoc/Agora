//! ADR-0162 (b): bytes a start passes on one inherited descriptor ([`agora_platform::pass_bytes`]). The started process is this test
//! binary again, in the reader role below: it reads the descriptor its variable names to the end, and says which descriptors from 3 it
//! had open. Every test here takes one lock, because it counts this process's own descriptors.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::OsString;
use std::io::{self, Read};
use std::os::fd::FromRawFd;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use agora_platform::{
    pass_bytes, spawn, start_piped, PassRefused, PassedFd, PipedStart, PtyConfig, MAX_PASSED,
};

const ROLE: &str = "AGORA_PASS_TEST_ROLE";
const VAR: &str = "AGORA_PASS_TEST_FD";
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

/// This process's open descriptors from 3.
fn open_fds() -> Vec<i32> {
    (3..4096)
        // SAFETY: F_GETFD on a number only asks whether it is open.
        .filter(|&fd| unsafe { libc::fcntl(fd, libc::F_GETFD) } != -1)
        .collect()
}

/// Waits until this process holds no terminal any more. The threads that read one let go of their copy as they end, which can be after
/// the terminal itself was dropped, and the next test would count it as open.
fn terminals_let_go() {
    let end = Instant::now() + Duration::from_secs(5);
    // SAFETY: isatty on a number only asks.
    while open_fds()
        .iter()
        .any(|&fd| unsafe { libc::isatty(fd) } == 1)
    {
        assert!(Instant::now() < end, "a terminal stays open");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Not a test: the reader. Prints the descriptors it holds from 3, then reads the passed one to its end (which returns only once
/// every write end is closed) and prints what it read.
#[test]
fn reader_helper() {
    match std::env::var(ROLE).as_deref() {
        Ok("reader") => {}
        Ok("plain") => {
            println!(
                "RESULT open={:?} var={:?}",
                open_fds(),
                std::env::var(VAR).ok()
            );
            return;
        }
        _ => return,
    }
    let open = open_fds();
    let n: i32 = std::env::var(VAR).unwrap().parse().unwrap();
    assert!(n >= 3, "the passed descriptor is never a standard stream");
    // SAFETY: the start passed this descriptor to this process, which owns it from here.
    let mut f = unsafe { std::fs::File::from_raw_fd(n) };
    let mut got = Vec::new();
    f.read_to_end(&mut got).unwrap();
    println!("RESULT fd={n} open={open:?} hex={}", hex(&got));
}

fn me() -> String {
    std::env::current_exe().unwrap().display().to_string()
}

fn helper_args() -> Vec<String> {
    [
        "--exact",
        "reader_helper",
        "--nocapture",
        "--test-threads=1",
    ]
    .map(String::from)
    .to_vec()
}

fn piped(role: &str, pass: Option<PassedFd>) -> PipedStart {
    PipedStart {
        program: me().into(),
        args: helper_args().into_iter().map(OsString::from).collect(),
        env: vec![(ROLE.into(), role.into())],
        cwd: None,
        sandbox: None,
        pass,
        pipe_stderr: false,
        end_with_parent: false,
        background: false,
        scope: None,
        memory_max: None,
    }
}

/// What a piped start printed after `RESULT `, once it ended.
fn piped_result(s: &PipedStart) -> io::Result<String> {
    let child = start_piped(s)?;
    let out = child.wait_with_output()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    Ok(text
        .lines()
        .find_map(|l| l.split_once("RESULT ").map(|(_, r)| r.to_string()))
        .unwrap_or_else(|| panic!("no result in {text:?}")))
}

fn terminal(role: &str, pass: Option<PassedFd>) -> PtyConfig {
    let mut argv = vec![me()];
    argv.extend(helper_args());
    let mut cfg = PtyConfig::new(argv);
    cfg.env = vec![(ROLE.into(), role.into())];
    cfg.pass = pass;
    cfg
}

/// What a terminal start printed after `RESULT `, once its terminal ended.
fn terminal_result(cfg: &PtyConfig) -> io::Result<String> {
    let mut pty = spawn(cfg)?;
    let mut out = Vec::new();
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        match pty.output().recv_timeout(Duration::from_millis(100)) {
            Ok(b) => out.extend(b),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
    }
    let _ = pty.wait();
    drop(pty);
    terminals_let_go();
    let text = String::from_utf8_lossy(&out).into_owned();
    Ok(text
        .lines()
        .find_map(|l| {
            l.trim_end_matches('\r')
                .split_once("RESULT ")
                .map(|(_, r)| r.to_string())
        })
        .unwrap_or_else(|| panic!("no result in {text:?}")))
}

fn refused(e: &io::Error) -> Option<PassRefused> {
    e.get_ref()?.downcast_ref::<PassRefused>().copied()
}

/// Every byte value, and the largest login taken.
fn payloads() -> [Vec<u8>; 2] {
    let every: Vec<u8> = (0..=255u8).chain(0..=255u8).collect();
    let largest: Vec<u8> = (0..MAX_PASSED).map(|i| (i * 7 % 251) as u8).collect();
    [every, largest]
}

/// The process reads exactly the bytes, then the end of the file; the descriptor's number is at least 3, and it is the only one
/// from 3 the process holds.
#[test]
fn a_piped_start_reads_exactly_the_bytes_then_the_end() {
    let _l = lock();
    for bytes in payloads() {
        let pass = pass_bytes(VAR, bytes.clone()).unwrap();
        let got = piped_result(&piped("reader", Some(pass))).unwrap();
        let fd = got.split_once(' ').unwrap().0.strip_prefix("fd=").unwrap();
        assert_eq!(got, format!("fd={fd} open=[{fd}] hex={}", hex(&bytes)));
    }
}

#[test]
fn a_terminal_start_reads_exactly_the_bytes_then_the_end() {
    let _l = lock();
    let bytes = payloads()[0].clone();
    let pass = pass_bytes(VAR, bytes.clone()).unwrap();
    let got = terminal_result(&terminal("reader", Some(pass))).unwrap();
    let fd = got.split_once(' ').unwrap().0.strip_prefix("fd=").unwrap();
    assert_eq!(got, format!("fd={fd} open=[{fd}] hex={}", hex(&bytes)));
}

/// Bytes made for one start reach no other start of this process, made before it is used: the pipe is close-on-exec here.
#[test]
fn another_start_inherits_nothing_passed() {
    let _l = lock();
    let waiting = pass_bytes(VAR, b"not yours".to_vec()).unwrap();
    assert_eq!(
        piped_result(&piped("plain", None)).unwrap(),
        "open=[] var=None"
    );
    assert_eq!(
        terminal_result(&terminal("plain", None)).unwrap(),
        "open=[] var=None"
    );
    let got = piped_result(&piped("reader", Some(waiting))).unwrap();
    assert!(
        got.ends_with(&format!("hex={}", hex(b"not yours"))),
        "{got}"
    );
}

/// One start per value: the second is refused (`Spent`) and starts nothing.
#[test]
fn a_passed_descriptor_serves_one_start() {
    let _l = lock();
    let pass = pass_bytes(VAR, b"once".to_vec()).unwrap();
    let s = piped("reader", Some(pass.clone()));
    piped_result(&s).unwrap();
    let e = start_piped(&s).unwrap_err();
    assert_eq!(refused(&e), Some(PassRefused::Spent));
    let e = spawn(&terminal("reader", Some(pass))).err().unwrap();
    assert_eq!(refused(&e), Some(PassRefused::Spent));
}

/// Over the cap, empty, or under a name no variable can have: refused, never cut short.
#[test]
fn too_much_or_a_bad_name_is_refused() {
    let _l = lock();
    let base = open_fds();
    let cases: [(&str, Vec<u8>, PassRefused); 5] = [
        (VAR, vec![1; MAX_PASSED + 1], PassRefused::Size),
        (VAR, Vec::new(), PassRefused::Size),
        ("", b"x".to_vec(), PassRefused::Name),
        ("A=B", b"x".to_vec(), PassRefused::Name),
        ("A\0B", b"x".to_vec(), PassRefused::Name),
    ];
    for (name, bytes, why) in cases {
        let e = pass_bytes(name, bytes).unwrap_err();
        assert_eq!(refused(&e), Some(why), "{name:?}");
    }
    assert_eq!(open_fds(), base);
}

/// This process's copy closes on every path: started, failed to start, refused as spent, or never used.
#[test]
fn every_start_leaves_this_process_as_it_was() {
    let _l = lock();
    // Warm up anything made once (std's own descriptors), then count.
    piped_result(&piped(
        "reader",
        Some(pass_bytes(VAR, b"w".to_vec()).unwrap()),
    ))
    .unwrap();
    let base = open_fds();
    for _ in 0..10 {
        let ok = pass_bytes(VAR, b"ok".to_vec()).unwrap();
        piped_result(&piped("reader", Some(ok.clone()))).unwrap();
        assert_eq!(
            refused(&start_piped(&piped("reader", Some(ok))).unwrap_err()),
            Some(PassRefused::Spent)
        );

        let mut missing = piped("reader", Some(pass_bytes(VAR, b"x".to_vec()).unwrap()));
        missing.program = "/nonexistent/agora-pass-test".into();
        assert!(start_piped(&missing).is_err());
        drop(missing);

        let mut no_program = terminal("reader", Some(pass_bytes(VAR, b"x".to_vec()).unwrap()));
        no_program.argv[0] = "/nonexistent/agora-pass-test".into();
        assert!(spawn(&no_program).is_err());
        drop(no_program);

        terminal_result(&terminal(
            "reader",
            Some(pass_bytes(VAR, b"t".to_vec()).unwrap()),
        ))
        .unwrap();

        drop(pass_bytes(VAR, b"never used".to_vec()).unwrap());
    }
    // A terminal's reader thread lets go of its descriptors as it ends.
    let end = Instant::now() + Duration::from_secs(5);
    while open_fds() != base && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(open_fds(), base);
}

/// A confined process (Seatbelt on macOS, Landlock on Linux) reads its passed descriptor: the confinement checks paths at open, and
/// this descriptor is already open.
#[test]
fn a_confined_start_reads_its_bytes() {
    let _l = lock();
    if !agora_platform::sandbox_supported() {
        eprintln!("skipped: this machine cannot confine");
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let mut read: Vec<std::path::PathBuf> = [
        "/usr", "/lib", "/lib64", "/bin", "/etc", "/dev", "/proc", "/System", "/Library",
    ]
    .map(Into::into)
    .to_vec();
    read.push(exe.parent().unwrap().to_path_buf());
    let sb = agora_platform::Sandbox {
        read,
        write: vec!["/dev".into()],
        ..Default::default()
    };
    let bytes = payloads()[0].clone();
    let mut s = piped("reader", Some(pass_bytes(VAR, bytes.clone()).unwrap()));
    s.sandbox = Some(sb.clone());
    let got = piped_result(&s).unwrap();
    assert!(got.ends_with(&format!("hex={}", hex(&bytes))), "{got}");
    let mut cfg = terminal("reader", Some(pass_bytes(VAR, bytes.clone()).unwrap()));
    cfg.sandbox = Some(sb);
    let got = terminal_result(&cfg).unwrap();
    assert!(got.ends_with(&format!("hex={}", hex(&bytes))), "{got}");
}

/// Step 1b: a held start (the holder's own) passes the descriptor as a node start does.
#[test]
fn a_held_start_reads_its_bytes() {
    let _l = lock();
    let bytes = payloads()[0].clone();
    let cfg = terminal("reader", Some(pass_bytes(VAR, bytes.clone()).unwrap()));
    let t = agora_platform::HeldTerminal::start(&cfg).unwrap();
    let r = t.start_reader().unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end && !r.ended() {
        std::thread::sleep(Duration::from_millis(50));
    }
    let text = String::from_utf8_lossy(&r.end().buffer.into_vec()).into_owned();
    let got = text
        .lines()
        .find_map(|l| {
            l.trim_end_matches('\r')
                .split_once("RESULT ")
                .map(|(_, r)| r.to_string())
        })
        .unwrap_or_else(|| panic!("no result in {text:?}"));
    assert!(got.ends_with(&format!("hex={}", hex(&bytes))), "{got}");
    drop(t);
    terminals_let_go();
}

/// What the node sends the holder is a copy; its own stays until it closes it, and a start after `close` is `Spent`.
#[test]
fn a_shared_copy_leaves_the_bytes_for_the_next_start() {
    let _l = lock();
    let pass = pass_bytes(VAR, b"shared".to_vec()).unwrap();
    // A start that never read (what a holder's refusal is): the copy is dropped, the bytes are all still there.
    drop(pass.share().unwrap());
    let got = piped_result(&piped("reader", Some(pass.clone()))).unwrap();
    assert!(got.ends_with(&format!("hex={}", hex(b"shared"))), "{got}");
    let other = pass_bytes(VAR, b"x".to_vec()).unwrap();
    other.close();
    assert_eq!(
        refused(&other.share().err().unwrap()),
        Some(PassRefused::Spent)
    );
    let e = start_piped(&piped("reader", Some(other))).unwrap_err();
    assert_eq!(refused(&e), Some(PassRefused::Spent));
}

/// The holder takes only the read end of a pipe, under a variable's name; anything else is refused and closed.
#[test]
fn only_a_pipes_read_end_is_received() {
    let _l = lock();
    let base = open_fds();
    let handle = |pass: &PassedFd| pass.share().unwrap();
    let good = pass_bytes(VAR, b"ok".to_vec()).unwrap();
    let taken = agora_platform::pass_received("LOGIN_FD", handle(&good)).unwrap();
    assert_eq!(taken.env(), "LOGIN_FD");
    drop((good, taken));
    let bad_name = pass_bytes(VAR, b"ok".to_vec()).unwrap();
    let e = agora_platform::pass_received("A=B", handle(&bad_name))
        .err()
        .unwrap();
    assert_eq!(refused(&e), Some(PassRefused::Name));
    drop(bad_name);
    // A write end, a file and a socket, sent the way the link sends them.
    for wrong in wrong_kinds() {
        let e = agora_platform::pass_received("LOGIN_FD", wrong)
            .err()
            .unwrap();
        assert_eq!(refused(&e), Some(PassRefused::Kind));
    }
    assert_eq!(open_fds(), base);
}

/// A pipe's write end, a file and a unix socket, each as the handle a frame brings.
fn wrong_kinds() -> Vec<agora_platform::TerminalHandle> {
    let (r, w) = std::io::pipe().unwrap();
    drop(r);
    let file = std::fs::File::open("/dev/null").unwrap();
    let (a, _b) = std::os::unix::net::UnixStream::pair().unwrap();
    [std::os::fd::OwnedFd::from(w), file.into(), a.into()]
        .into_iter()
        .map(agora_platform::TerminalHandle::from_owned_fd)
        .collect()
}
