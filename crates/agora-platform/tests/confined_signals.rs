#![allow(clippy::unwrap_used, clippy::expect_used)]
//! G017 (M1.5 audit): a confined agent signals only what it started itself. A process of the same user outside its sandbox (the node,
//! the holder, another agent, the person's shell) is out of its reach: no signal, `kill -0` included. Linux (Landlock ABI 6 scopes);
//! on an older kernel, or elsewhere, nothing is checked.

#[cfg(target_os = "linux")]
mod linux {
    use std::path::PathBuf;
    use std::process::Command;
    use std::time::{Duration, Instant};

    /// Runs `script` in `sh`, confined as the node confines an agent (its worktree and the device files writable); what it printed.
    fn confined(worktree: &std::path::Path, script: &str) -> String {
        let read: Vec<PathBuf> = ["/usr", "/lib", "/lib64", "/bin", "/etc", "/proc", "/sys"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let mut write = vec![worktree.to_path_buf()];
        write.extend(
            agora_platform::SANDBOX_DEVICE_WRITES
                .iter()
                .map(PathBuf::from),
        );
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", script]).current_dir(worktree);
        agora_platform::confine_command(&mut cmd, &agora_platform::Sandbox::new(read, write))
            .unwrap();
        String::from_utf8_lossy(&cmd.output().unwrap().stdout).into_owned()
    }

    /// Landlock with scopes (ABI 6, Linux 6.12): the kernels where signals can be scoped.
    fn scopes() -> bool {
        agora_platform::socket_confinement() == agora_platform::SocketConfinement::AbstractOnly
    }

    #[test]
    fn a_confined_agent_cannot_signal_a_process_it_did_not_start() {
        if !agora_platform::sandbox_supported() || !scopes() {
            return;
        }
        let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("confined-signals-{}", std::process::id()));
        let worktree = base.join("worktree");
        let outside = base.join("outside");
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        // The node, the holder, another agent: a process of the same user outside the sandbox.
        let mut victim = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let said = confined(
            &worktree,
            &format!(
                "printf x > {o}/escape 2>/dev/null && echo OUTSIDE_WRITE_OK || echo OUTSIDE_WRITE_REFUSED; \
                 kill -0 {v} 2>/dev/null && echo PROBE_OK || echo PROBE_REFUSED; \
                 kill -TERM {v} 2>/dev/null && echo SIGNAL_SENT || echo SIGNAL_REFUSED",
                o = outside.display(),
                v = victim.id()
            ),
        );
        // A signal sent arrives before `kill` returns; a short bounded look keeps a slow machine from passing by accident.
        let end = Instant::now() + Duration::from_millis(300);
        let mut ended = false;
        while !ended && Instant::now() < end {
            ended = victim.try_wait().unwrap().is_some();
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = victim.kill();
        let _ = victim.wait();
        let _ = std::fs::remove_dir_all(&base);
        // The control: the confinement is on.
        assert!(
            said.contains("OUTSIDE_WRITE_REFUSED"),
            "confinement not active: {said}"
        );
        assert!(
            !ended,
            "the confined agent ended a process outside its sandbox: {said}"
        );
        assert!(said.contains("SIGNAL_REFUSED"), "{said}");
        assert!(
            said.contains("PROBE_REFUSED"),
            "kill -0 answers EPERM outside: {said}"
        );
    }

    #[test]
    fn a_confined_agent_still_signals_what_it_started() {
        if !agora_platform::sandbox_supported() {
            return;
        }
        let worktree = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("confined-signals-own-{}", std::process::id()));
        std::fs::create_dir_all(&worktree).unwrap();
        let said = confined(
            &worktree,
            "sleep 30 & p=$!; kill -TERM $p && echo OWN_OK || echo OWN_REFUSED; wait $p; echo DONE",
        );
        let _ = std::fs::remove_dir_all(&worktree);
        assert!(said.contains("OWN_OK") && said.contains("DONE"), "{said}");
    }
}
