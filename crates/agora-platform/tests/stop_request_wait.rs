//! t-13895: a wait for a stop request sleeps until the signal comes. In a program of its own: the request is the whole process's.
#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::os::unix::process::CommandExt;
use std::time::{Duration, Instant};

/// This process's CPU time so far.
fn cpu() -> Duration {
    // SAFETY: an all-zero rusage is valid to be written into.
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: a valid pointer to a rusage.
    assert_eq!(unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) }, 0);
    let of = |t: libc::timeval| {
        Duration::from_secs(t.tv_sec as u64) + Duration::from_micros(t.tv_usec as u64)
    };
    of(u.ru_utime) + of(u.ru_stime)
}

#[test]
fn a_wait_sleeps_until_this_process_is_asked_to_stop() {
    agora_platform::catch_stop_requests_once().unwrap();
    assert!(!agora_platform::wait_stop_request(Duration::from_millis(
        50
    )));

    // A child asked to stop between its fork and its exec runs the same handler on the same pipe: that is no request to this process,
    // and the byte it left does not keep the next wait awake.
    let mut child = std::process::Command::new("/usr/bin/true");
    // SAFETY: `raise` is async-signal-safe.
    unsafe {
        child.pre_exec(|| {
            libc::raise(libc::SIGTERM);
            Ok(())
        });
    }
    child.status().unwrap();
    let (from, before) = (Instant::now(), cpu());
    assert!(!agora_platform::wait_stop_request(Duration::from_millis(
        700
    )));
    assert!(from.elapsed() >= Duration::from_millis(700));
    let used = cpu().saturating_sub(before);
    assert!(used < Duration::from_millis(200), "awake for {used:?}");

    // Every waiter hears the request, long before its limit.
    let waiters: Vec<_> = (0..3)
        .map(|_| {
            std::thread::spawn(|| {
                let asked = agora_platform::wait_stop_request(Duration::from_secs(60));
                (asked, Instant::now())
            })
        })
        .collect();
    std::thread::sleep(Duration::from_millis(100));
    let from = Instant::now();
    agora_platform::terminate_process(std::process::id()).unwrap();
    for w in waiters {
        let (asked, at) = w.join().unwrap();
        assert!(asked);
        assert!(at.saturating_duration_since(from) < Duration::from_secs(10));
    }
    // And whoever asks later.
    assert!(agora_platform::wait_stop_request(Duration::from_secs(60)));
}
