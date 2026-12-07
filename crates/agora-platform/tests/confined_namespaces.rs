//! ADR-0151: a confined agent gets a user and mount namespace of its own where the machine allows it (the probe says yes): a
//! `/dev/shm` of its own that no other agent and not the machine sees, no capability at all, and no way to mount anything back.
//! Where the probe says no, a confined agent starts as before and shares the machine's `/dev/shm` (the fallback, never a refusal).
//! The namespace tests skip, saying why, where the probe says no (stock Ubuntu 24.04 and later, until
//! `sudo agora confinement enable-namespaces`); CI runs them on a runner whose AppArmor restriction is switched off.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_platform::{
    prepare_agent_namespaces, sandbox_supported, spawn, NamespaceSupport, PtyConfig, Sandbox,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Runs `script` in a confined `sh` that may write `dir` and `/dev/shm`; returns everything it printed.
fn confined(dir: &Path, script: &str) -> String {
    confined_with(dir, script, false)
}

/// [`confined`], with `terminals` also granting `/dev/pts` and `/dev/ptmx` (a terminal space of its own, where namespaces apply).
fn confined_with(dir: &Path, script: &str, terminals: bool) -> String {
    let read: Vec<PathBuf> = ["/usr", "/bin", "/lib", "/lib64", "/etc", "/proc", "/dev"]
        .iter()
        .map(PathBuf::from)
        .collect();
    let mut write = vec![
        dir.to_path_buf(),
        PathBuf::from("/dev/shm"),
        PathBuf::from("/dev/null"),
    ];
    if terminals {
        write.push(PathBuf::from("/dev/pts"));
        write.push(PathBuf::from("/dev/ptmx"));
    }
    let mut cfg = PtyConfig::new(vec!["/bin/sh".into(), "-c".into(), script.into()]);
    cfg.sandbox = Some(Sandbox::new(read, write));
    let pty = spawn(&cfg).unwrap();
    let mut out = Vec::new();
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        match pty.output().recv_timeout(Duration::from_millis(100)) {
            Ok(b) => out.extend(b),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agora-ns-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::canonicalize(d).unwrap()
}

/// `Some(reason)` when the namespace tests cannot run here.
fn skip() -> Option<String> {
    if !sandbox_supported() {
        return Some("this machine cannot confine".into());
    }
    match prepare_agent_namespaces() {
        NamespaceSupport::Yes => None,
        other => Some(format!(
            "no namespaces for confined agents here ({})",
            other.code()
        )),
    }
}

/// Two confined agents: what one makes in /dev/shm the other never sees, nor the machine; each sees its own.
#[test]
fn confined_agents_do_not_share_dev_shm() {
    if let Some(why) = skip() {
        eprintln!("skipped: {why}");
        return;
    }
    let dir = scratch("shm");
    let name = format!("agora-ns-shm-{}", std::process::id());
    let a = confined(
        &dir,
        &format!("touch /dev/shm/{name} && ls /dev/shm && echo A-DONE"),
    );
    assert!(
        a.contains(&name) && a.contains("A-DONE"),
        "A sees what it made: {a}"
    );
    let b = confined(
        &dir,
        &format!("ls -A /dev/shm; test -e /dev/shm/{name} && echo SEEN || echo NOT-SEEN"),
    );
    assert!(b.contains("NOT-SEEN"), "B never sees A's object: {b}");
    assert!(
        !Path::new("/dev/shm").join(&name).exists(),
        "nor does the machine"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The agent's ids map to themselves, never to 0: after `execve` it has no capability at all (effective, permitted and ambient
/// empty), and `no_new_privs` stays set.
#[test]
fn a_confined_agent_in_its_namespace_has_no_capability() {
    if let Some(why) = skip() {
        eprintln!("skipped: {why}");
        return;
    }
    let dir = scratch("caps");
    let out = confined(
        &dir,
        "grep -E '^(CapEff|CapPrm|CapAmb|NoNewPrivs):' /proc/self/status; id -u",
    );
    for line in [
        "CapEff:\t0000000000000000",
        "CapPrm:\t0000000000000000",
        "CapAmb:\t0000000000000000",
        "NoNewPrivs:\t1",
    ] {
        assert!(out.contains(line), "{line:?} in {out}");
    }
    // SAFETY: getuid cannot fail.
    let uid = unsafe { libc::getuid() };
    assert!(
        out.lines().any(|l| l.trim() == uid.to_string()),
        "its own id inside: {out}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Landlock comes after the mounts: the agent cannot unmount its /dev/shm, mount another over it, or make a new mount anywhere.
#[test]
fn a_confined_agent_cannot_mount_or_unmount_its_dev_shm() {
    if let Some(why) = skip() {
        eprintln!("skipped: {why}");
        return;
    }
    let dir = scratch("mount");
    let out = confined(
        &dir,
        "umount /dev/shm 2>/dev/null && echo DID-UMOUNT; mount -t tmpfs none /dev/shm 2>/dev/null && echo DID-MOUNT; \
         unshare -m --map-current-user mount -t tmpfs none /dev/shm 2>/dev/null && echo DID-NESTED-MOUNT; echo TRIED",
    );
    assert!(out.contains("TRIED"), "{out}");
    for done in ["DID-UMOUNT", "DID-MOUNT", "DID-NESTED-MOUNT"] {
        assert!(!out.contains(done), "{done} in {out}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Where the probe says no, a confined agent starts as before: it runs, and its /dev/shm is the machine's.
#[test]
fn without_namespaces_a_confined_agent_starts_as_before() {
    if !sandbox_supported() {
        eprintln!("skipped: this machine cannot confine");
        return;
    }
    if prepare_agent_namespaces() == NamespaceSupport::Yes {
        eprintln!("skipped: this machine gives confined agents namespaces of their own");
        return;
    }
    let dir = scratch("fallback");
    let name = format!("agora-ns-fallback-{}", std::process::id());
    let out = confined(&dir, &format!("touch /dev/shm/{name} && echo STARTED"));
    assert!(out.contains("STARTED"), "{out}");
    let shared = Path::new("/dev/shm").join(&name);
    assert!(shared.exists(), "the machine's /dev/shm, as before");
    let _ = std::fs::remove_file(shared);
    let _ = std::fs::remove_dir_all(dir);
}

/// F2423 (blackview/agent-182's proof, promoted): with a terminal grant the agent's own terminal keeps its name, as without the
/// namespace: `tty` names it and exits 0.
#[test]
fn with_a_terminal_space_of_its_own_the_agents_terminal_keeps_its_name() {
    if let Some(why) = skip() {
        eprintln!("skipped: {why}");
        return;
    }
    let dir = scratch("tty");
    let script = "tty; echo \"TTY-RC=$?\"; echo T-DONE";
    let control = confined_with(&dir, script, false);
    assert!(control.contains("TTY-RC=0"), "control: {control}");
    let out = confined_with(&dir, script, true);
    assert!(out.contains("T-DONE"), "{out}");
    assert!(
        out.contains("TTY-RC=0") && out.contains("/dev/pts/"),
        "tty names the agent's own terminal: {out}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// With a terminal space of its own the agent makes terminals (openpty, and TIOCGPTPEER on /dev/ptmx, t-4050) that are not the
/// machine's, and it cannot open another terminal of the machine's by name, even one that exists and is open.
#[test]
fn a_terminal_space_of_its_own_makes_terminals_and_reaches_no_other() {
    if let Some(why) = skip() {
        eprintln!("skipped: {why}");
        return;
    }
    if std::process::Command::new("python3")
        .arg("-c")
        .arg("pass")
        .status()
        .map_or(true, |s| !s.success())
    {
        eprintln!("skipped: no python3 to call openpty with");
        return;
    }
    // A terminal of the machine's, open in this process while the agent runs.
    let (mut master, mut slave) = (0, 0);
    // SAFETY: openpty fills two descriptors; the name, termios and window size are not asked for.
    let r = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    assert_eq!(r, 0, "openpty");
    let other = std::fs::read_link(format!("/proc/self/fd/{slave}")).unwrap();
    let dir = scratch("pts");
    let script = format!(
        "python3 -c 'import os; m, s = os.openpty(); print(\"NEW-\" + (\"TTY\" if os.isatty(s) else \"NOT-A-TTY\"))'; \
         python3 -c 'import os, fcntl, struct; m = os.open(\"/dev/ptmx\", os.O_RDWR | os.O_NOCTTY); \
         fcntl.ioctl(m, 0x40045431, struct.pack(\"i\", 0)); p = fcntl.ioctl(m, 0x5441, os.O_RDWR | os.O_NOCTTY); \
         print(\"PEER-\" + (\"TTY\" if os.isatty(p) else \"NOT-A-TTY\"))'; \
         ls /dev/pts | tr \"\\n\" \" \" | sed \"s/^/PRIVATE: /\"; echo; \
         (exec 3<>{other}) 2>/dev/null && echo OPENED-OTHER || echo OTHER-REFUSED; echo P-DONE",
        other = other.display()
    );
    let out = confined_with(&dir, &script, true);
    // SAFETY: closes the two descriptors openpty gave.
    unsafe {
        libc::close(master);
        libc::close(slave);
    }
    assert!(out.contains("P-DONE"), "{out}");
    // The markers are built from parts: a failing python prints its source line, which must not pass for one.
    assert!(out.contains("NEW-TTY"), "a new terminal was made: {out}");
    assert!(
        out.contains("PEER-TTY"),
        "its /dev/ptmx hands out the peer (TIOCGPTPEER): {out}"
    );
    assert!(
        out.contains("OTHER-REFUSED") && !out.contains("OPENED-OTHER"),
        "{} refused: {out}",
        other.display()
    );
    let _ = std::fs::remove_dir_all(dir);
}
