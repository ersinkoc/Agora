//! Machines reachable only by SSH (ADR-0032). The hub keeps a reverse tunnel open to each one, so the node on that machine
//! dials the hub exactly like any other node (mTLS, events, acks, routed commands) through `wss://localhost:<port>/`.
//! Nothing about the protocol changes: this module only supervises `ssh -N -R ...` processes.
//!
//! The system `ssh` is used, so keys, agents, `ProxyJump` and `~/.ssh/config` work as the user already set them up. The hub
//! never prompts (`BatchMode`) and never trusts an unknown host key (`StrictHostKeyChecking=yes`).

use std::io::Read;
use std::process::{ChildStderr, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The port a tunnel opens on the machine unless its line says otherwise.
pub const DEFAULT_PORT: u16 = 17443;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    /// A short name for lists and the status file.
    pub name: String,
    /// What `ssh` is given: `host`, `user@host` or an alias from `~/.ssh/config`.
    pub destination: String,
    /// The loopback port opened on the machine; the node there dials `wss://localhost:<port>/`.
    pub port: u16,
}

fn name_ok(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// A destination cannot become an `ssh` option: no leading `-`, no whitespace or control characters.
fn destination_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && !s.starts_with('-')
        && !s.chars().any(|c| c.is_whitespace() || c.is_control())
}

impl Machine {
    pub fn new(name: &str, destination: &str, port: u16) -> Option<Self> {
        (name_ok(name) && destination_ok(destination) && port != 0).then(|| Self {
            name: name.to_string(),
            destination: destination.to_string(),
            port,
        })
    }

    /// The line this machine has in the file.
    pub fn line(&self) -> String {
        format!("{} {} {}", self.name, self.destination, self.port)
    }
}

/// Reads `<hub dir>/ssh-machines`: `<name> <destination> [port]` per line. Blank lines and `#` comments are skipped; lines
/// that do not parse (or repeat a name) are counted, not guessed at.
pub fn parse_machines(text: &str) -> (Vec<Machine>, usize) {
    let (mut out, mut skipped): (Vec<Machine>, usize) = (Vec::new(), 0);
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let f: Vec<&str> = line.split_whitespace().collect();
        let machine = match f.as_slice() {
            [n, d] => Machine::new(n, d, DEFAULT_PORT),
            [n, d, p] => p.parse().ok().and_then(|p| Machine::new(n, d, p)),
            _ => None,
        };
        match machine {
            Some(m) if !out.iter().any(|o| o.name == m.name) => out.push(m),
            _ => skipped += 1,
        }
    }
    (out, skipped)
}

/// The arguments of the tunnel's `ssh` process. `hub` is the address the hub listens on, as reachable from the hub itself.
pub fn ssh_args(m: &Machine, hub: &str) -> Vec<String> {
    let mut a: Vec<String> = [
        "-N",
        "-T",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "ExitOnForwardFailure=yes",
        "-o",
        "ServerAliveInterval=15",
        "-o",
        "ServerAliveCountMax=3",
        "-R",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect();
    a.push(format!("127.0.0.1:{}:{hub}", m.port));
    a.push("--".into());
    a.push(m.destination.clone());
    a
}

/// Why a tunnel is not up, from what `ssh` said when it ended. The words are kept in `ssh-status`, so they never change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// The far machine refused the forward. `ssh` says the same for a port in use (a session of ours that was cut keeps it until the
    /// far `sshd` gives it up) and for an `sshd` that forbids forwarding.
    PortHeld,
    SigninRefused,
    /// The machine's key is not in `known_hosts`, or it is another one than before.
    HostKey,
    Unreachable,
    Other,
}

impl Cause {
    pub const ALL: [Self; 5] = [
        Self::PortHeld,
        Self::SigninRefused,
        Self::HostKey,
        Self::Unreachable,
        Self::Other,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Self::PortHeld => "port_held",
            Self::SigninRefused => "signin_refused",
            Self::HostKey => "host_key",
            Self::Unreachable => "unreachable",
            Self::Other => "other",
        }
    }

    pub fn of_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.word() == word)
    }

    /// `said` is the end of what `ssh` wrote to its standard error. Each line is looked at alone, the last one that says something
    /// first: a machine's own greeting comes before it. The messages are OpenSSH's own, which it does not translate.
    fn of(said: &str) -> Self {
        said.lines()
            .rev()
            .find_map(|line| {
                let line = line.trim().to_ascii_lowercase();
                let has = |words: &[&str]| words.iter().any(|w| line.contains(w));
                if has(&["remote port forwarding failed for listen port"]) {
                    Some(Self::PortHeld)
                } else if has(&["host key verification failed"]) {
                    Some(Self::HostKey)
                } else if has(&["permission denied (", "too many authentication failures"]) {
                    Some(Self::SigninRefused)
                } else if has(&[
                    "could not resolve hostname",
                    "connection refused",
                    "connection timed out",
                    "operation timed out",
                    "no route to host",
                    "network is unreachable",
                    "host is down",
                    "not responding",
                    "connection reset by",
                    "connection closed by",
                    "broken pipe",
                ]) {
                    Some(Self::Unreachable)
                } else {
                    None
                }
            })
            .unwrap_or(Self::Other)
    }
}

/// How long the end of `ssh`'s words is waited for once it has ended.
const SAID_WAIT: Duration = Duration::from_secs(1);

/// How much of what `ssh` says is kept: its last words name why it ended.
const SAID_BYTES: usize = 4096;

/// Reads `from` to its end, so `ssh` never waits for a reader, and keeps the last [`SAID_BYTES`].
fn last_words(mut from: ChildStderr) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut buf = [0u8; 1024];
    while let Ok(n @ 1..) = from.read(&mut buf) {
        kept.extend_from_slice(&buf[..n]);
        let over = kept.len().saturating_sub(SAID_BYTES);
        kept.drain(..over);
    }
    kept
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Connecting,
    /// The process has stayed up long enough to have opened its forward.
    Up,
    /// The process ended (or could not start); it is tried again after `retry_ms`.
    Down {
        cause: Cause,
        reason: String,
        retry_ms: u64,
    },
}

/// How restarts are paced.
#[derive(Debug, Clone, Copy)]
pub struct Backoff {
    pub initial: Duration,
    pub max: Duration,
    /// A process that lived this long counts as having worked: the next wait starts from `initial` again.
    pub healthy: Duration,
    /// How long a process must live before the tunnel is called `Up` (`ExitOnForwardFailure` ends failures quickly).
    pub settle: Duration,
}

impl Default for Backoff {
    fn default() -> Self {
        Self {
            initial: Duration::from_secs(1),
            max: Duration::from_secs(60),
            healthy: Duration::from_secs(60),
            settle: Duration::from_secs(3),
        }
    }
}

/// Hears every state change of every tunnel (machine name, state).
pub type OnState = Arc<dyn Fn(&str, &State) + Send + Sync>;

/// Hears each tunnel's `ssh` process: its id when it was started, `None` once it ended or was ended (mac/agent-40, RM-08: a hub ended
/// by a signal never drops its [`Dialer`], so the caller records the ids and ends what a hub before it left running).
pub type OnChild = Arc<dyn Fn(&str, Option<u32>) + Send + Sync>;

/// Runs one supervised tunnel per machine until dropped.
pub struct Dialer {
    stop: Arc<AtomicBool>,
}

impl Drop for Dialer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Dialer {
    /// Starts a thread per machine. `program` is the `ssh` to run; `on_state` hears every change.
    pub fn start(
        machines: Vec<Machine>,
        hub: &str,
        program: &str,
        backoff: Backoff,
        on_state: OnState,
    ) -> Self {
        Self::start_watched(
            machines,
            hub,
            program,
            backoff,
            on_state,
            Arc::new(|_, _| {}),
        )
    }

    /// [`Self::start`], with `on_child` told of each `ssh` process started and ended.
    pub fn start_watched(
        machines: Vec<Machine>,
        hub: &str,
        program: &str,
        backoff: Backoff,
        on_state: OnState,
        on_child: OnChild,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        for m in machines {
            let (stop, on_state, on_child) = (
                Arc::clone(&stop),
                Arc::clone(&on_state),
                Arc::clone(&on_child),
            );
            let (args, program) = (ssh_args(&m, hub), program.to_string());
            std::thread::spawn(move || {
                supervise(&m, &program, &args, backoff, &stop, &*on_state, &*on_child)
            });
        }
        Self { stop }
    }
}

fn nap(total: Duration, stop: &AtomicBool) {
    let start = Instant::now();
    while start.elapsed() < total && !stop.load(Ordering::SeqCst) {
        let left = total.saturating_sub(start.elapsed());
        std::thread::sleep(Duration::from_millis(20).min(left));
    }
}

fn supervise(
    m: &Machine,
    program: &str,
    args: &[String],
    b: Backoff,
    stop: &AtomicBool,
    on_state: &(dyn Fn(&str, &State) + Send + Sync),
    on_child: &(dyn Fn(&str, Option<u32>) + Send + Sync),
) {
    let mut wait = b.initial;
    while !stop.load(Ordering::SeqCst) {
        on_state(&m.name, &State::Connecting);
        let started = Instant::now();
        let (cause, reason) = match Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
        {
            Err(e) => (Cause::Other, e.to_string()),
            Ok(mut child) => {
                on_child(&m.name, Some(child.id()));
                let (tell, said) = std::sync::mpsc::channel();
                if let Some(err) = child.stderr.take() {
                    std::thread::spawn(move || tell.send(last_words(err)));
                }
                let mut up = false;
                loop {
                    if stop.load(Ordering::SeqCst) {
                        let _ = child.kill();
                        let _ = child.wait();
                        on_child(&m.name, None);
                        return;
                    }
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            on_child(&m.name, None);
                            // A program `ssh` left behind (a `ProxyCommand`, a shared connection) may keep the pipe open: only its
                            // last words are then missing.
                            let said = said.recv_timeout(SAID_WAIT).unwrap_or_default();
                            break (
                                Cause::of(&String::from_utf8_lossy(&said)),
                                format!("ssh ended ({status})"),
                            );
                        }
                        Err(e) => {
                            let _ = child.kill();
                            let _ = child.wait();
                            on_child(&m.name, None);
                            break (Cause::Other, e.to_string());
                        }
                        Ok(None) => {}
                    }
                    if !up && started.elapsed() >= b.settle {
                        up = true;
                        on_state(&m.name, &State::Up);
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        };
        if started.elapsed() >= b.healthy {
            wait = b.initial;
        }
        on_state(
            &m.name,
            &State::Down {
                cause,
                reason,
                retry_ms: u64::try_from(wait.as_millis()).unwrap_or(u64::MAX),
            },
        );
        nap(wait, stop);
        wait = wait.saturating_mul(2).min(b.max);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_parsed_strictly_and_a_destination_can_never_be_an_option() {
        let (m, skipped) = parse_machines(
            "# mine\nbox user@box.example\nvps vps 2222\n\n-evil host\nopt -oProxyCommand=x\nbox again\nbad host notaport\nslash a b c d\n",
        );
        assert_eq!(
            m,
            vec![
                Machine {
                    name: "box".into(),
                    destination: "user@box.example".into(),
                    port: DEFAULT_PORT
                },
                Machine {
                    name: "vps".into(),
                    destination: "vps".into(),
                    port: 2222
                },
            ]
        );
        assert_eq!(skipped, 5, "a leading dash, an option-looking destination, a repeated name, a bad port, too many words");
        assert!(Machine::new("a", "x y", 1).is_none());
        assert!(Machine::new("a", "x", 0).is_none());
    }

    #[test]
    fn the_command_line_is_fixed_safe_and_ends_with_the_destination_after_dashes() {
        let m = Machine::new("box", "u@h", 17443).unwrap();
        let a = ssh_args(&m, "127.0.0.1:7443");
        assert!(a.windows(2).any(|w| w == ["-o", "BatchMode=yes"]));
        assert!(a
            .windows(2)
            .any(|w| w == ["-o", "StrictHostKeyChecking=yes"]));
        assert!(a
            .windows(2)
            .any(|w| w == ["-o", "ExitOnForwardFailure=yes"]));
        assert!(a
            .windows(2)
            .any(|w| w == ["-R", "127.0.0.1:17443:127.0.0.1:7443"]));
        assert_eq!(&a[a.len() - 2..], ["--", "u@h"]);
    }

    /// t-15502: the messages are those of OpenSSH 9 and 10.
    #[test]
    fn what_ssh_said_last_becomes_one_fixed_word() {
        for (said, cause) in [
            (
                "Error: remote port forwarding failed for listen port 17443\r\n",
                Cause::PortHeld,
            ),
            ("u@h: Permission denied (publickey,password).", Cause::SigninRefused),
            (
                "Received disconnect from 10.0.0.1 port 22:2: Too many authentication failures",
                Cause::SigninRefused,
            ),
            (
                "No ED25519 host key is known for h and you have requested strict checking.\nHost key verification failed.",
                Cause::HostKey,
            ),
            (
                "ssh: Could not resolve hostname h: Name or service not known",
                Cause::Unreachable,
            ),
            ("ssh: connect to host h port 22: Connection refused", Cause::Unreachable),
            ("ssh: connect to host h port 22: Connection timed out", Cause::Unreachable),
            ("ssh: connect to host h port 22: No route to host", Cause::Unreachable),
            ("Timeout, server h not responding.", Cause::Unreachable),
            // A greeting that speaks of the same things does not count over what ssh itself said last.
            (
                "Connection refused? Call us.\nWarning: remote port forwarding failed for listen port 1",
                Cause::PortHeld,
            ),
            ("something else", Cause::Other),
            ("", Cause::Other),
        ] {
            assert_eq!(Cause::of(said), cause, "{said}");
        }
        for c in Cause::ALL {
            assert_eq!(Cause::of_word(c.word()), Some(c));
        }
        assert_eq!(Cause::of_word("connecting"), None);
    }

    #[cfg(unix)]
    mod with_a_fake_ssh {
        use super::*;
        use std::sync::Mutex;

        fn fake(dir: &std::path::Path, body: &str) -> String {
            use std::os::unix::fs::PermissionsExt;
            let p = dir.join("ssh");
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p.display().to_string()
        }

        fn quick() -> Backoff {
            Backoff {
                initial: Duration::from_millis(20),
                max: Duration::from_millis(80),
                healthy: Duration::from_secs(60),
                settle: Duration::from_millis(100),
            }
        }

        /// A test's folder, removed when the test ends (before, every run left one `agora-ssh-*` folder per test). Each test binds
        /// it before its dialer, so the dialer and its tunnel program have ended by then.
        struct Tmp(std::path::PathBuf);

        impl std::ops::Deref for Tmp {
            type Target = std::path::PathBuf;
            fn deref(&self) -> &std::path::PathBuf {
                &self.0
            }
        }

        impl Drop for Tmp {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        fn tmp(name: &str) -> Tmp {
            let d = std::env::temp_dir().join(format!("agora-ssh-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Tmp(d)
        }

        #[test]
        fn a_tunnel_that_keeps_failing_is_retried_with_growing_waits() {
            let dir = tmp("fail");
            let log = dir.join("log");
            let program = fake(&dir, &format!("echo \"$@\" >> {}\nexit 255", log.display()));
            let seen: Arc<Mutex<Vec<State>>> = Arc::default();
            let s = Arc::clone(&seen);
            let _d = Dialer::start(
                vec![Machine::new("box", "u@h", 17443).unwrap()],
                "127.0.0.1:7443",
                &program,
                quick(),
                Arc::new(move |_, st| s.lock().unwrap().push(st.clone())),
            );
            let t0 = Instant::now();
            while std::fs::read_to_string(&log).map_or(0, |l| l.lines().count()) < 3 {
                assert!(t0.elapsed() < Duration::from_secs(10), "no restarts");
                std::thread::sleep(Duration::from_millis(20));
            }
            let first = std::fs::read_to_string(&log).unwrap();
            assert!(first
                .lines()
                .all(|l| l.contains("-R 127.0.0.1:17443:127.0.0.1:7443 -- u@h")));
            let waits: Vec<u64> = seen
                .lock()
                .unwrap()
                .iter()
                .filter_map(|s| match s {
                    State::Down { retry_ms, .. } => Some(*retry_ms),
                    _ => None,
                })
                .collect();
            assert!(
                waits.len() >= 2 && waits[0] == 20 && waits[1] == 40,
                "{waits:?}"
            );
        }

        /// t-15502: the word comes from the end of what ssh said, however much it said, and a program that keeps its pipe open does
        /// not hold the next dial up.
        #[test]
        fn the_cause_is_read_from_the_last_words_and_a_pipe_left_open_holds_nothing_up() {
            for (tag, body, want) in [
                (
                    "said",
                    "head -c 300000 /dev/zero | tr '\\0' 'x' >&2\necho >&2\necho 'Error: remote port forwarding failed for listen port 17443' >&2\nexit 255",
                    Cause::PortHeld,
                ),
                ("open", "sleep 20 &\nexit 255", Cause::Other),
            ] {
                let dir = tmp(tag);
                let program = fake(&dir, body);
                let (tell, heard) = std::sync::mpsc::channel();
                let tell = Mutex::new(tell);
                let _d = Dialer::start(
                    vec![Machine::new("box", "h", 17443).unwrap()],
                    "127.0.0.1:7443",
                    &program,
                    quick(),
                    Arc::new(move |_, st| {
                        if let State::Down { cause, .. } = st {
                            let _ = tell.lock().unwrap().send(*cause);
                        }
                    }),
                );
                assert_eq!(heard.recv_timeout(Duration::from_secs(10)), Ok(want), "{tag}");
            }
        }

        /// mac/agent-40 (RM-08): the caller hears each ssh process's id when it starts and `None` once it was ended.
        #[test]
        fn the_ssh_process_is_announced_when_started_and_when_ended() {
            let dir = tmp("child");
            let program = fake(&dir, "exec sleep 30");
            let heard: Arc<Mutex<Vec<Option<u32>>>> = Arc::default();
            let h = Arc::clone(&heard);
            let d = Dialer::start_watched(
                vec![Machine::new("box", "h", 17443).unwrap()],
                "127.0.0.1:7443",
                &program,
                quick(),
                Arc::new(|_, _| {}),
                Arc::new(move |_, pid| h.lock().unwrap().push(pid)),
            );
            let t0 = Instant::now();
            while heard.lock().unwrap().is_empty() {
                assert!(t0.elapsed() < Duration::from_secs(10), "never started");
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(heard.lock().unwrap()[0].is_some());
            drop(d);
            let t0 = Instant::now();
            while heard.lock().unwrap().last() != Some(&None) {
                assert!(t0.elapsed() < Duration::from_secs(10), "end not heard");
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        #[test]
        fn a_tunnel_that_stays_up_is_reported_up_and_stopped_when_the_dialer_is_dropped() {
            let dir = tmp("up");
            let pid = dir.join("pid");
            let program = fake(&dir, &format!("echo $$ > {}\nexec sleep 30", pid.display()));
            let seen: Arc<Mutex<Vec<State>>> = Arc::default();
            let s = Arc::clone(&seen);
            let d = Dialer::start(
                vec![Machine::new("box", "h", 17443).unwrap()],
                "127.0.0.1:7443",
                &program,
                quick(),
                Arc::new(move |_, st| s.lock().unwrap().push(st.clone())),
            );
            let t0 = Instant::now();
            while !seen.lock().unwrap().contains(&State::Up) {
                assert!(t0.elapsed() < Duration::from_secs(10), "never up");
                std::thread::sleep(Duration::from_millis(20));
            }
            // `Up` can be reported before the fake ssh has written its pid file.
            let t1 = Instant::now();
            let pid: String = loop {
                let text = std::fs::read_to_string(&pid).unwrap_or_default();
                if text.trim().parse::<u32>().is_ok() {
                    break text.trim().to_string();
                }
                assert!(t1.elapsed() < Duration::from_secs(10), "no pid file");
                std::thread::sleep(Duration::from_millis(20));
            };
            let alive = |p: &str| std::path::Path::new(&format!("/proc/{p}")).exists();
            drop(d);
            // The supervisor kills its child; on systems without /proc the check is skipped.
            if std::path::Path::new("/proc/self").exists() {
                let t0 = Instant::now();
                while alive(&pid) {
                    assert!(
                        t0.elapsed() < Duration::from_secs(10),
                        "ssh was left running"
                    );
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
    }
}
