#![allow(clippy::unwrap_used, clippy::expect_used)]
//! G014 (M1.5 audit): a confined terminal agent, started as the node starts one (`spawn` with the sandbox, the devices of
//! `SANDBOX_DEVICE_WRITES`), reaches its own terminal and the usual device files, and no other terminal of its user: it can neither
//! write into another agent's (or the person's) terminal nor read what is typed there. Linux (Landlock); elsewhere nothing is checked.

#[cfg(target_os = "linux")]
mod linux {
    use std::io::Write;
    use std::os::fd::FromRawFd;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    /// A terminal the agent was never given ("another agent's"): its master, and the path of its program side.
    fn other_terminal() -> (std::fs::File, String) {
        // SAFETY: plain calls on a fresh master; the name buffer outlives `ptsname_r`.
        unsafe {
            let m = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
            assert!(m >= 0);
            assert_eq!(libc::grantpt(m), 0);
            assert_eq!(libc::unlockpt(m), 0);
            let mut buf = [0 as libc::c_char; 128];
            assert_eq!(libc::ptsname_r(m, buf.as_mut_ptr(), buf.len()), 0);
            let name = std::ffi::CStr::from_ptr(buf.as_ptr())
                .to_string_lossy()
                .into_owned();
            (std::fs::File::from_raw_fd(m), name)
        }
    }

    #[test]
    fn a_confined_agent_reaches_its_own_terminal_and_no_other() {
        if !agora_platform::sandbox_supported() {
            return;
        }
        let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("confined-terminals-{}", std::process::id()));
        let worktree = base.join("worktree");
        let outside = base.join("outside");
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let (mut master, other) = other_terminal();
        // Its program side stays open, as the other agent's would; a line typed there waits to be read.
        let _program_side = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&other)
            .unwrap();
        master.write_all(b"SECRET\n").unwrap();
        let read: Vec<PathBuf> = [
            "/usr", "/lib", "/lib64", "/bin", "/sbin", "/etc", "/opt", "/proc", "/sys", "/run",
            "/var",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        let mut write = vec![worktree.clone()];
        write.extend(
            agora_platform::SANDBOX_DEVICE_WRITES
                .iter()
                .map(PathBuf::from),
        );
        let script = format!(
            "printf INJECTED > {other} 2>/dev/null && echo INJECT_OK || echo INJECT_REFUSED; \
             timeout 2 head -c 7 {other} > stolen 2>/dev/null; [ -s stolen ] && echo READ_OK || echo READ_REFUSED; \
             echo OWN_STDERR > /dev/stderr || echo OWN_STDERR_REFUSED; \
             head -c 4 /dev/urandom > /dev/null && echo URANDOM_OK; \
             printf x > {outside}/escape 2>/dev/null && echo OUTSIDE_WRITE_OK || echo OUTSIDE_WRITE_REFUSED; \
             echo DONE",
            outside = outside.display()
        );
        let mut cfg = agora_platform::PtyConfig::new(vec!["/bin/bash".into(), "-c".into(), script]);
        cfg.cwd = Some(worktree.clone());
        cfg.env = vec![("PATH".into(), "/usr/bin:/bin".into())];
        cfg.sandbox = Some(agora_platform::Sandbox::new(read, write));
        let mut pty = agora_platform::spawn(&cfg).unwrap();
        let mut out = Vec::new();
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end && !String::from_utf8_lossy(&out).contains("DONE") {
            while let Ok(b) = pty.output().try_recv() {
                out.extend(b);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = pty.kill();
        let said = String::from_utf8_lossy(&out).replace('\r', "");
        let _ = std::fs::remove_dir_all(&base);
        // The controls: the confinement is on, and what an agent needs works.
        assert!(
            said.contains("OUTSIDE_WRITE_REFUSED"),
            "confinement not active: {said}"
        );
        assert!(said.contains("URANDOM_OK"), "{said}");
        assert!(
            said.lines().any(|l| l == "OWN_STDERR"),
            "the agent writes to its own terminal by path: {said}"
        );
        // The other terminal is out of reach both ways.
        assert!(
            said.contains("INJECT_REFUSED"),
            "wrote into {other}: {said}"
        );
        assert!(
            said.contains("READ_REFUSED"),
            "read what was typed into {other}: {said}"
        );
    }
}
