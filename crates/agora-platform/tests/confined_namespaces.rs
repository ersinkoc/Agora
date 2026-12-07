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
use std::os::unix::fs::MetadataExt;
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
/// machine's, and it cannot open another terminal of the machine's, even one that exists and is open.
///
/// The machine's terminal is known by its devpts instance and inode (`st_dev`, `st_ino`), never by its path or its device number:
/// since t-4050 the agent's own devpts sits on `/dev/pts` and numbers its terminals from 0 too, so inside, the machine's
/// `/dev/pts/0` names the agent's own terminal, and both have the same `st_rdev` (the slave's index is per instance). The agent
/// opens the machine's path and every terminal its `/dev/pts` lists and says which of them is the machine's; it also says whether its
/// `/dev/pts` or its own terminal is of the machine's devpts, and whether the machine's devpts is mounted anywhere but under its own
/// on `/dev/pts`. The same check run outside, where that terminal is reachable, must find it, so a check that could never fire does
/// not pass for a refusal.
#[test]
fn a_terminal_space_of_its_own_makes_terminals_and_reaches_no_other() {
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
    // SAFETY: `st` is plain data that fstat fills for a descriptor this process holds.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { libc::fstat(slave, &mut st) }, 0, "fstat");
    let dir = scratch("pts");
    // Says HIT for each way to the machine's terminal or its devpts: a name given (`other`, and the routes through this process's /proc
    // entries: the agent has no PID namespace of its own), or a terminal /dev/pts lists, that opens as the machine's terminal (its
    // instance and inode); a /dev/pts, or a terminal on fd 0, of the machine's devpts; a mount of the machine's devpts
    // anywhere but /dev/pts (where the agent's own instance covers it). Opening a terminal of the agent's own instance is fine.
    // The markers are built from parts: a failing python prints its source line, which must not pass for one.
    let pts_dev = std::fs::metadata("/dev/pts").unwrap().dev();
    std::fs::write(
        dir.join("reach.py"),
        "import os, sys\n\
         dev, ino, pts = int(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3])\n\
         hits = []\n\
         for p in sys.argv[4:] + ['/dev/pts/' + n for n in sorted(os.listdir('/dev/pts')) if n != 'ptmx']:\n\
         \x20   try:\n\
         \x20       fd = os.open(p, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)\n\
         \x20   except OSError as e:\n\
         \x20       print('SHUT', p, e.errno); continue\n\
         \x20   s = os.fstat(fd); os.close(fd)\n\
         \x20   print('OPEN', p, s.st_dev, s.st_ino)\n\
         \x20   if (s.st_dev, s.st_ino) == (dev, ino): hits.append(p)\n\
         here = os.stat('/dev/pts').st_dev\n\
         print('PTS', here)\n\
         if here == pts: hits.append('/dev/pts')\n\
         if os.isatty(0):\n\
         \x20   s = os.fstat(0); print('OWN', s.st_dev, s.st_ino)\n\
         \x20   if s.st_dev == pts: hits.append('fd0')\n\
         for line in open('/proc/self/mountinfo'):\n\
         \x20   f = line.split(); t = f[f.index('-') + 1]\n\
         \x20   if t != 'devpts': continue\n\
         \x20   major, minor = map(int, f[2].split(':')); print('MOUNT', f[4], f[2])\n\
         \x20   if os.makedev(major, minor) == pts and f[4] != '/dev/pts': hits.append('mount:' + f[4])\n\
         for h in hits: print('HIT', h)\n\
         print('REACHED-' + ('OTHER' if hits else 'NONE'))\n",
    )
    .unwrap();
    // The same terminal by this process's descriptor and by its root (blackview/agent-113's review): only the confinement keeps
    // these from the agent, which sees this process in /proc.
    let pid = std::process::id();
    let by_fd = format!("/proc/{pid}/fd/{slave}");
    let by_root = format!("/proc/{pid}/root{}", other.display());
    let reach = format!(
        "python3 {py} {dev} {ino} {pts_dev} {other} {by_fd} {by_root}",
        py = dir.join("reach.py").display(),
        dev = st.st_dev,
        ino = st.st_ino,
        other = other.display()
    );
    // The check itself: outside, the machine's terminal is reachable, and it says so.
    let outside = std::process::Command::new("sh")
        .arg("-c")
        .arg(&reach)
        .output()
        .unwrap();
    let outside = String::from_utf8_lossy(&outside.stdout).into_owned();
    // By its identity: outside, each name given opens as the machine's terminal.
    for name in [other.display().to_string(), by_fd, by_root] {
        assert!(
            outside.contains(&format!("HIT {name}\n")) && outside.contains("REACHED-OTHER"),
            "outside, the check finds the machine's terminal by {name}: {outside}"
        );
    }
    if let Some(why) = skip() {
        // SAFETY: closes the two descriptors openpty gave.
        unsafe {
            libc::close(master);
            libc::close(slave);
        }
        let _ = std::fs::remove_dir_all(dir);
        eprintln!("skipped: {why}");
        return;
    }
    let script = format!(
        "python3 -c 'import os; m, s = os.openpty(); print(\"NEW-\" + (\"TTY\" if os.isatty(s) else \"NOT-A-TTY\"))'; \
         python3 -c 'import os, fcntl, struct; m = os.open(\"/dev/ptmx\", os.O_RDWR | os.O_NOCTTY); \
         fcntl.ioctl(m, 0x40045431, struct.pack(\"i\", 0)); p = fcntl.ioctl(m, 0x5441, os.O_RDWR | os.O_NOCTTY); \
         print(\"PEER-\" + (\"TTY\" if os.isatty(p) else \"NOT-A-TTY\"))'; \
         ls /dev/pts | tr \"\\n\" \" \" | sed \"s/^/PRIVATE: /\"; echo; \
         {reach}; echo P-DONE"
    );
    let out = confined_with(&dir, &script, true);
    // SAFETY: closes the two descriptors openpty gave.
    unsafe {
        libc::close(master);
        libc::close(slave);
    }
    assert!(out.contains("P-DONE"), "{out}");
    assert!(out.contains("NEW-TTY"), "a new terminal was made: {out}");
    assert!(
        out.contains("PEER-TTY"),
        "its /dev/ptmx hands out the peer (TIOCGPTPEER): {out}"
    );
    // Its own terminal is on fd 0 and was checked (the fd 0 check is silent where fd 0 is no terminal).
    assert!(
        out.contains("OWN "),
        "the agent's own terminal is on fd 0: {out}"
    );
    assert!(
        out.contains("REACHED-NONE") && !out.contains("REACHED-OTHER"),
        "{} (devpts {}, inode {}) and the machine's devpts are out of reach: {out}",
        other.display(),
        st.st_dev,
        st.st_ino
    );
    let _ = std::fs::remove_dir_all(dir);
}
