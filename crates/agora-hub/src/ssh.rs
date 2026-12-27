//! Machines reachable only by SSH (ADR-0032). The hub keeps a reverse tunnel open to each one, so the node on that machine
//! dials the hub exactly like any other node (mTLS, events, acks, routed commands) through `wss://localhost:<port>/`.
//! Nothing about the protocol changes: this module only supervises `ssh -N -R ...` processes.
//!
//! The system `ssh` is used, so keys, agents, `ProxyJump` and `~/.ssh/config` work as the user already set them up. The hub
//! never prompts (`BatchMode`) and never trusts an unknown host key (`StrictHostKeyChecking=yes`).

use std::io::{Read, Write};
use std::process::{ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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

/// What the tunnel runs on the far machine (ADR-0032 Amendment A, t-15502), so a session whose line was cut frees its port: when no line
/// came from the hub for five looks it ends its own parent, the `sshd` process of this session. It looks for no process, is given nothing
/// from outside, and leaves at once (93) unless that parent is an `sshd` of the same user. `LOOK` is the seconds between two looks.
///
/// Plain `sh`: `read` has no limit there, so a second process counts and each line sets its count back (`USR1`). A `sleep` rather than a
/// clock: after the machine slept, a line that is alive has the other looks left. The end of the input ends both and touches nothing. It
/// goes to the account's own shell as one line in single quotes, so it holds no single quote, backslash or line break.
const GUARD: &str = "p=$PPID; g(){ [ \"$(ps -o ppid= -p $$ 2>/dev/null|tr -d \" \")\" = \"$p\" ]||return 1; [ \"$(ps -o uid= -p \"$p\" \
2>/dev/null|tr -d \" \")\" = \"$(id -u)\" ]||return 1; c=$(ps -o comm= -p \"$p\" 2>/dev/null); c=${c%%:*}; c=${c##*/}; [ \
\"$c\" = sshd ]||[ \"$c\" = sshd-session ]; }; k(){ kill $s 2>/dev/null; exit 0; }; g||exit 93; ( n=0; r=0; s=; trap \
\"r=1\" USR1; trap k TERM; echo agora-tunnel-guard; exec >/dev/null 2>&1 </dev/null; while [ $n -lt 5 ]; do sleep LOOK & \
s=$!; wait $s; if [ $r = 1 ]; then r=0; n=0; kill $s 2>/dev/null; else n=$((n+1)); fi; done; g&&kill \"$p\" ) & w=$!; \
while read -r x; do kill -USR1 $w 2>/dev/null; done; kill $w 2>/dev/null; wait $w; exit 0";
const GUARD_READY: &str = "agora-tunnel-guard";
/// `ssh`'s own exit status when the connection, and not the command, failed.
const SSH_FAILED: i32 = 255;

/// How often the hub sends the guard an empty line, and how far apart the guard's looks are.
const LOOK: Duration = Duration::from_secs(15);

/// The arguments of the tunnel's `ssh` process. `hub` is the address the hub listens on, as reachable from the hub itself. With `guard`
/// it runs [`GUARD`] with that many seconds between two looks, else no command.
pub fn ssh_args(m: &Machine, hub: &str, guard: Option<u64>) -> Vec<String> {
    let mut a: Vec<String> = [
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
    if guard.is_none() {
        a.push("-N".into());
    }
    a.push("--".into());
    a.push(m.destination.clone());
    if let Some(look_s) = guard {
        let script = GUARD.replace("LOOK", &look_s.to_string());
        a.push(format!("exec sh -c '{script}'"));
    }
    a
}

/// Why a tunnel is dialed without [`GUARD`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoGuard {
    /// The account runs no command for us. Kept until the hub starts again; the settings are still asked for at each dial.
    Account,
    /// The person's `ssh` settings for this machine share one connection between sessions (`ControlPath`), so the far process belongs to
    /// their other sessions too and is not ours to end; or they set a command or an input of their own, which leaves ours no place.
    Settings,
    /// `ssh -G` did not say what the settings are.
    Unknown,
}

impl NoGuard {
    pub fn word(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Settings => "settings",
            Self::Unknown => "unknown",
        }
    }
}

/// How long `ssh -G` may take: a `Match exec` of the person's settings runs a program of theirs.
const SETTINGS_WAIT: Duration = Duration::from_secs(10);

/// Runs `program` with closed input and returns what it printed, once it ended well. `None` when it failed, took more than `limit` (it is
/// then ended), or `stop` was set meanwhile.
fn asked(
    program: &str,
    args: &[String],
    limit: Duration,
    stop: Option<&AtomicBool>,
) -> Option<Vec<u8>> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let (tell, said) = std::sync::mpsc::channel();
    if let Some(mut out) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = out.read_to_end(&mut text);
            tell.send(text)
        });
    }
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None)
                if started.elapsed() < limit && !stop.is_some_and(|s| s.load(Ordering::SeqCst)) =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    said.recv_timeout(SAID_WAIT).ok()
}

/// Whether the connection that `args` make is a session of its own that runs our command, asked of `ssh` itself (`-G` prints the settings
/// in force and connects to nothing). With it the `ControlPath` in force, where there is one.
fn own_session(
    program: &str,
    args: &[String],
    stop: &AtomicBool,
) -> (Result<(), NoGuard>, Option<String>) {
    let mut ask = vec!["-G".to_string()];
    ask.extend_from_slice(args);
    let Some(said) = asked(program, &ask, SETTINGS_WAIT, Some(stop)) else {
        return (Err(NoGuard::Unknown), None);
    };
    let said = String::from_utf8_lossy(&said);
    let path = setting(&said, "controlpath").filter(|p| !p.eq_ignore_ascii_case("none"));
    (settings_leave_it_ours(&said), path.map(str::to_string))
}

/// One setting of what `ssh -G` printed: one a line, its name in small letters first. One that is not there has its default.
fn setting<'a>(said: &'a str, name: &str) -> Option<&'a str> {
    said.lines().find_map(|l| {
        let (n, v) = l.trim().split_once(' ')?;
        n.eq_ignore_ascii_case(name).then(|| v.trim())
    })
}

/// How long a question to the shared connection may take: it is answered on this machine, by the `ssh` that holds it.
const SHARED_WAIT: Duration = Duration::from_secs(2);

/// The arguments that ask the shared connection at `path` to do `what` (`check`, `cancel`) about this tunnel's forward: the dial's own, on
/// that connection. The person's settings are not read (`-F none`): a `cancel` takes away every forward its command line AND the
/// settings name, so with them it would end the person's own too. `None` for a path `ssh` would read as something else.
fn shared_args(m: &Machine, hub: &str, path: &str, what: &str) -> Option<Vec<String>> {
    if path.contains(['"', '\\', '\n']) || path.contains("${") {
        return None;
    }
    let mut a: Vec<String> = ["-F", "none", "-o"].map(str::to_string).into();
    a.push(format!("ControlPath=\"{}\"", path.replace('%', "%%")));
    a.extend(["-O".to_string(), what.to_string()]);
    a.extend(ssh_args(m, hub, None));
    Some(a)
}

/// Something a [`Dialer`] that goes waits for.
struct Counted<'a>(&'a AtomicUsize);

impl<'a> Counted<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        Self(count)
    }
}

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A forward of ours on a connection the person's settings share: a dial that asked for it ended well, which leaves it with the shared
/// connection. Counted until it is taken away.
struct Held<'a> {
    path: String,
    m: &'a Machine,
    program: &'a str,
    hub: &'a str,
    /// Let go after [`Held`]'s own end.
    _counted: Counted<'a>,
}

impl Drop for Held<'_> {
    /// Takes away this one forward. The connection is the person's and stays.
    fn drop(&mut self) {
        if let Some(args) = shared_args(self.m, self.hub, &self.path, "cancel") {
            let _ = asked(self.program, &args, SHARED_WAIT, None);
        }
    }
}

/// Reads what `ssh -G` printed.
fn settings_leave_it_ours(said: &str) -> Result<(), NoGuard> {
    let value = |name: &str| setting(said, name);
    // Every `ssh -G` prints the host's name; without it this was not its answer.
    if value("hostname").is_none() {
        return Err(NoGuard::Unknown);
    }
    let is =
        |name: &str, default: &str| value(name).is_none_or(|v| v.eq_ignore_ascii_case(default));
    if is("controlpath", "none")
        && is("remotecommand", "none")
        && is("stdinnull", "no")
        && is("sessiontype", "default")
    {
        Ok(())
    } else {
        Err(NoGuard::Settings)
    }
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
    /// This tunnel is dialed without [`GUARD`]. Said again only when the reason is another one.
    Unguarded(NoGuard),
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
    /// How often the far machine is sent a line, and how far apart its looks are (whole seconds).
    pub look: Duration,
}

impl Default for Backoff {
    fn default() -> Self {
        Self {
            initial: Duration::from_secs(1),
            max: Duration::from_secs(60),
            healthy: Duration::from_secs(60),
            settle: Duration::from_secs(3),
            look: LOOK,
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
    /// How many tunnels are held by a connection the person's settings share, or may be: a dial on one runs, or is being asked about.
    held: Arc<AtomicUsize>,
}

impl Drop for Dialer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // An own `ssh` ends with its tunnel; a forward on a shared connection stays unless it is taken away, so that is waited for.
        let started = Instant::now();
        // The end of a dial, the question whether that connection answers, and the taking away.
        let limit = SAID_WAIT + 2 * SHARED_WAIT;
        while self.held.load(Ordering::SeqCst) > 0 && started.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(10));
        }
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
        let held = Arc::new(AtomicUsize::new(0));
        for m in machines {
            let (stop, held, on_state, on_child) = (
                Arc::clone(&stop),
                Arc::clone(&held),
                Arc::clone(&on_state),
                Arc::clone(&on_child),
            );
            let (hub, program) = (hub.to_string(), program.to_string());
            std::thread::spawn(move || {
                supervise(
                    &m, &program, &hub, backoff, &stop, &held, &*on_state, &*on_child,
                )
            });
        }
        Self { stop, held }
    }
}

fn nap(total: Duration, stop: &AtomicBool) {
    let start = Instant::now();
    while start.elapsed() < total && !stop.load(Ordering::SeqCst) {
        let left = total.saturating_sub(start.elapsed());
        std::thread::sleep(Duration::from_millis(20).min(left));
    }
}

/// Once the far side says [`GUARD_READY`] (the flag), an empty line every `look` until the returned end is dropped. Whatever else the far side says
/// is read and forgotten. A line that cannot be written ends it: whether the connection is dead is `ssh`'s own to say.
fn keep_guard(
    mut to: ChildStdin,
    mut from: ChildStdout,
    look: Duration,
) -> (std::sync::mpsc::Sender<()>, Arc<AtomicBool>) {
    let (ready, is_ready) = std::sync::mpsc::channel();
    let guarding = Arc::new(AtomicBool::new(false));
    let said = Arc::clone(&guarding);
    std::thread::spawn(move || {
        let (mut line, mut buf) = (Vec::new(), [0u8; 1024]);
        while let Ok(n @ 1..) = from.read(&mut buf) {
            for b in &buf[..n] {
                if *b != b'\n' {
                    // One more than the word is enough to know another line.
                    if line.len() <= GUARD_READY.len() {
                        line.push(*b);
                    }
                    continue;
                }
                if line == GUARD_READY.as_bytes() {
                    said.store(true, Ordering::SeqCst);
                    let _ = ready.send(());
                }
                line.clear();
            }
        }
    });
    let (tunnel, ended) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        use std::sync::mpsc::RecvTimeoutError::Timeout;
        if is_ready.recv().is_err() {
            return;
        }
        while to.write_all(b"\n").and_then(|()| to.flush()).is_ok()
            && ended.recv_timeout(look) == Err(Timeout)
        {}
    });
    (tunnel, guarding)
}

#[allow(clippy::too_many_arguments)]
fn supervise(
    m: &Machine,
    program: &str,
    hub: &str,
    b: Backoff,
    stop: &AtomicBool,
    count: &AtomicUsize,
    on_state: &(dyn Fn(&str, &State) + Send + Sync),
    on_child: &(dyn Fn(&str, Option<u32>) + Send + Sync),
) {
    let mut wait = b.initial;
    let (mut runs_commands, mut told) = (true, None);
    let mut held: Option<Held> = None;
    'dial: while !stop.load(Ordering::SeqCst) {
        let mut args = ssh_args(m, hub, Some(b.look.as_secs()));
        // Asked before every dial: the settings are a file the person may change while the hub runs.
        // An account that runs no command is asked about too: a shared connection takes its forward over as well.
        let (ours, shared) = own_session(program, &args, stop);
        let no_guard = if runs_commands {
            ours.err()
        } else {
            Some(NoGuard::Account)
        };
        // Counted from before the dial, and before the look at `stop`: a hub that stops while the dial runs, or while its end is asked
        // about, waits for what this dial left with the shared connection.
        let mut asking = shared.is_some().then(|| Counted::new(count));
        if stop.load(Ordering::SeqCst) {
            return;
        }
        // The settings name another connection now: the forward on the old one would keep the port from the new one.
        if held
            .as_ref()
            .is_some_and(|h| shared.as_ref() != Some(&h.path))
        {
            held = None;
        }
        let guarded = no_guard.is_none();
        if guarded {
            // As the settings say already; written out, a change of the file in between cannot put us on a shared connection.
            args.splice(0..0, ["-o".to_string(), "ControlPath=none".to_string()]);
        } else {
            args = ssh_args(m, hub, None);
        }
        if let Some(why) = no_guard.filter(|_| no_guard != told) {
            on_state(&m.name, &State::Unguarded(why));
        }
        told = no_guard;
        let (stdin, stdout) = if guarded {
            (Stdio::piped(), Stdio::piped())
        } else {
            (Stdio::null(), Stdio::null())
        };
        // While a shared connection holds the forward, the dial only asks for it again: nothing changed until it says so.
        if held.is_none() {
            on_state(&m.name, &State::Connecting);
        }
        let started = Instant::now();
        let (cause, reason) = match Command::new(program)
            .args(&args)
            .stdin(stdin)
            .stdout(stdout)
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
                let lines = child
                    .stdin
                    .take()
                    .zip(child.stdout.take())
                    .map(|(to, from)| keep_guard(to, from, b.look));
                let mut up = held.is_some();
                let mut stopped: Option<Instant> = None;
                loop {
                    // A dial on a shared connection ends by itself in an instant, and only its end says whether it left a forward there. One
                    // that stays is a connection of its own, and its forward ends with it.
                    if stop.load(Ordering::SeqCst)
                        && (up
                            || asking.is_none()
                            || stopped.get_or_insert_with(Instant::now).elapsed() >= SAID_WAIT)
                    {
                        let _ = child.kill();
                        let _ = child.wait();
                        on_child(&m.name, None);
                        return;
                    }
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            on_child(&m.name, None);
                            // The far side ended our command and not the connection: this account runs none for us, or it cannot be a
                            // guard there. Without a command, at once.
                            let was_guard = lines
                                .as_ref()
                                .is_some_and(|(_, guarding)| guarding.load(Ordering::SeqCst));
                            if guarded
                                && !was_guard
                                && status.code().is_some_and(|c| c != SSH_FAILED)
                            {
                                runs_commands = false;
                                continue 'dial;
                            }
                            // On a shared connection `ssh` hands the forward over and ends well at once (ADR-0032 Amendment A). Up rests on
                            // both: the dial that asked for the forward ended well, and that connection answers.
                            if let Some(path) = shared.filter(|_| status.success() && !guarded) {
                                let there = shared_args(m, hub, &path, "check")
                                    .and_then(|a| asked(program, &a, SHARED_WAIT, None))
                                    .is_some();
                                if there {
                                    if held.is_none() {
                                        held = Some(Held {
                                            path,
                                            m,
                                            program,
                                            hub,
                                            _counted: asking
                                                .take()
                                                .unwrap_or_else(|| Counted::new(count)),
                                        });
                                        if !up && !stop.load(Ordering::SeqCst) {
                                            on_state(&m.name, &State::Up);
                                        }
                                    }
                                    wait = b.initial;
                                    nap(b.look, stop);
                                    continue 'dial;
                                }
                            }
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
        // Refused, or the shared connection is gone: what it held for us is not there any more, or is asked for anew.
        held = None;
        drop(asking);
        if stop.load(Ordering::SeqCst) {
            return;
        }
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
        let a = ssh_args(&m, "127.0.0.1:7443", None);
        assert!(a.contains(&"-N".to_string()));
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
        // With the guard the command is one word more, fixed but for the seconds, and safe in the account's own shell.
        let g = ssh_args(&m, "127.0.0.1:7443", Some(15));
        assert!(!g.contains(&"-N".to_string()));
        assert_eq!(&g[g.len() - 3..g.len() - 1], ["--", "u@h"]);
        let script = g.last().unwrap();
        let inner = script
            .strip_prefix("exec sh -c '")
            .and_then(|s| s.strip_suffix('\''))
            .unwrap();
        assert!(!inner.contains(['\'', '\\', '\n']) && inner.contains("sleep 15 &"));
        assert!(!inner.contains("17443") && !inner.contains("LOOK"));
    }

    /// The lines are those of `ssh -G` of OpenSSH 10.2; a `ControlPath` of none is left out there, older ones print it.
    #[test]
    fn the_settings_that_leave_the_session_ours() {
        let common = "host box\nhostname 10.0.0.1\nport 22\ncontrolmaster false\n";
        for (more, want) in [
            ("", Ok(())),
            (
                "sessiontype default\nstdinnull no\ncontrolpersist no\n",
                Ok(()),
            ),
            ("controlpath none\nremotecommand none\n", Ok(())),
            (
                "controlpath /home/u/.ssh/cm-e1513645\n",
                Err(NoGuard::Settings),
            ),
            ("remotecommand tmux attach\n", Err(NoGuard::Settings)),
            ("stdinnull yes\n", Err(NoGuard::Settings)),
            ("sessiontype none\n", Err(NoGuard::Settings)),
        ] {
            assert_eq!(
                settings_leave_it_ours(&format!("{common}{more}")),
                want,
                "{more}"
            );
        }
        assert_eq!(settings_leave_it_ours(""), Err(NoGuard::Unknown));
    }

    /// `-O cancel` takes away the settings' forwards too, so they are not read; a path `ssh` would read otherwise is not asked at all.
    #[test]
    fn a_shared_connection_is_asked_by_its_path_alone() {
        let m = Machine::new("box", "u@h", 17443).unwrap();
        let a = shared_args(&m, "127.0.0.1:7443", "/home/a b/cm-u@h%22", "check").unwrap();
        assert_eq!(
            a[..5],
            [
                "-F",
                "none",
                "-o",
                "ControlPath=\"/home/a b/cm-u@h%%22\"",
                "-O"
            ]
        );
        assert_eq!(a[5], "check");
        assert_eq!(a[6..], ssh_args(&m, "127.0.0.1:7443", None));
        for odd in ["/a\"b", "/a\\b", "/${HOME}/cm"] {
            assert_eq!(shared_args(&m, "127.0.0.1:7443", odd, "cancel"), None);
        }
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

        /// `body` is the tunnel; asked for the settings (`-G`), it says that nothing is shared.
        fn fake(dir: &std::path::Path, body: &str) -> String {
            fake_with(dir, "echo hostname h", body)
        }

        fn fake_with(dir: &std::path::Path, settings: &str, body: &str) -> String {
            use std::os::unix::fs::PermissionsExt;
            let body = format!("if [ \"$1\" = -G ]; then {settings}; exit; fi\n{body}");
            let p = dir.join("ssh");
            // Written by a shell: a file this process had open for writing can be held by a sibling test's fork for an instant, and running
            // it then fails with ETXTBSY ("Text file busy").
            let wrote = std::process::Command::new("/bin/sh")
                .args(["-c", "printf '%s' \"$1\" > \"$0\""])
                .arg(&p)
                .arg(format!("#!/bin/sh\n{body}\n"))
                .status()
                .unwrap();
            assert!(wrote.success());
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p.display().to_string()
        }

        fn quick() -> Backoff {
            Backoff {
                initial: Duration::from_millis(20),
                max: Duration::from_millis(80),
                healthy: Duration::from_secs(60),
                settle: Duration::from_millis(100),
                look: Duration::from_secs(1),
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

        /// ADR-0032 Amendment A: an account that runs no command gets the tunnel without one, at once and for good.
        #[test]
        fn an_account_that_runs_no_command_gets_the_plain_tunnel_and_is_not_asked_again() {
            let dir = tmp("plain");
            let log = dir.join("log");
            let program = fake(
                &dir,
                &format!(
                    "case \"$*\" in *{GUARD_READY}*) echo guard >> {log}; echo 'This account is not available.'; exit 1;; esac\necho \"$@\" >> {log}\nexit 255",
                    log = log.display()
                ),
            );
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
            let said = loop {
                let said = std::fs::read_to_string(&log).unwrap_or_default();
                if said.lines().count() >= 4 {
                    break said;
                }
                assert!(t0.elapsed() < Duration::from_secs(10), "{said}");
                std::thread::sleep(Duration::from_millis(20));
            };
            let lines: Vec<&str> = said.lines().collect();
            assert_eq!(lines[0], "guard");
            assert!(
                lines[1..].iter().all(|l| l.ends_with("-N -- u@h")),
                "{said}"
            );
            let seen = seen.lock().unwrap();
            assert_eq!(
                seen[..3],
                [
                    State::Connecting,
                    State::Unguarded(NoGuard::Account),
                    State::Connecting
                ]
            );
            let unguarded = |s: &&State| matches!(s, State::Unguarded(_));
            assert_eq!(seen.iter().filter(unguarded).count(), 1);
        }

        /// t-15662: a shared connection the person turns on later is used, also by the tunnel of an account that runs no command.
        #[test]
        fn an_account_that_runs_no_command_follows_a_shared_connection_turned_on_later() {
            let dir = tmp("later");
            let (log, on) = (dir.join("log"), dir.join("on"));
            let program = fake_with(
                &dir,
                &format!(
                    "echo hostname h; if [ -e {} ]; then echo 'controlpath /home/u/.ssh/cm'; fi",
                    on.display()
                ),
                &format!(
                    "case \"$*\" in *{GUARD_READY}*) exit 1;; esac\necho \"$*\" >> {}\ncase \"$*\" in *'-O '*) exit 0;; esac\n[ -e {} ] && exit 0\nexit 255",
                    log.display(),
                    on.display()
                ),
            );
            let seen: Arc<Mutex<Vec<State>>> = Arc::default();
            let s = Arc::clone(&seen);
            let d = Dialer::start(
                vec![Machine::new("box", "u@h", 17443).unwrap()],
                "127.0.0.1:7443",
                &program,
                quick(),
                Arc::new(move |_, st| s.lock().unwrap().push(st.clone())),
            );
            until("a plain dial", || dials(&log) >= 1);
            assert!(!seen.lock().unwrap().contains(&State::Up));
            std::fs::write(&on, "").unwrap();
            until("up", || seen.lock().unwrap().contains(&State::Up));
            drop(d);
            let said = std::fs::read_to_string(&log).unwrap();
            assert_eq!(said.matches("-O cancel").count(), 1, "{said}");
            let unguarded = |s: &&State| matches!(s, State::Unguarded(_));
            assert_eq!(seen.lock().unwrap().iter().filter(unguarded).count(), 1);
        }

        /// t-15662: a hub that stops while the dial runs, or while the shared connection is asked about it, still takes its forward away. The
        /// fake goes on only once the stop was asked for.
        #[test]
        fn a_stop_in_the_middle_leaves_no_forward_on_the_shared_connection() {
            for (tag, slow_dial) in [("dial", true), ("check", false)] {
                let dir = tmp(&format!("mid{tag}"));
                let (at, go) = (dir.join("at"), dir.join("go"));
                let slow = format!(
                    "echo > {}; while [ ! -e {} ]; do sleep 0.01; done; exit 0",
                    at.display(),
                    go.display()
                );
                let (dial, check) = if slow_dial {
                    (slow.as_str(), "exit 0")
                } else {
                    ("exit 0", slow.as_str())
                };
                let (d, seen, log) = on_a_shared_connection(&dir, dial, check);
                until(tag, || at.exists());
                let stop = Arc::clone(&d.stop);
                let gone = std::thread::spawn(move || drop(d));
                until("the stop", || stop.load(Ordering::SeqCst));
                std::fs::write(&go, "").unwrap();
                gone.join().unwrap();
                let said = std::fs::read_to_string(&log).unwrap();
                assert_eq!(said.matches("-O cancel").count(), 1, "{tag}: {said}");
                assert!(!seen.lock().unwrap().contains(&State::Up), "{tag}");
            }
        }

        /// What the tunnels of a hub said and what their `ssh` was asked, on a connection the settings share. `dial` and `check` are what a
        /// dial and `-O check` do in the fake.
        fn on_a_shared_connection(
            dir: &std::path::Path,
            dial: &str,
            check: &str,
        ) -> (Dialer, Arc<Mutex<Vec<State>>>, std::path::PathBuf) {
            let log = dir.join("log");
            let program = fake_with(
                dir,
                "echo hostname h; echo 'controlpath /home/u/.ssh/cm-u%1'",
                &format!(
                    "echo \"$*\" >> {}\ncase \"$*\" in\n*'-O check'*) {check};;\n*'-O '*) exit 0;;\n*) {dial};;\nesac",
                    log.display()
                ),
            );
            let seen: Arc<Mutex<Vec<State>>> = Arc::default();
            let s = Arc::clone(&seen);
            let d = Dialer::start(
                vec![Machine::new("box", "u@h", 17443).unwrap()],
                "127.0.0.1:7443",
                &program,
                Backoff {
                    look: Duration::from_millis(50),
                    // A dial still going after `settle` counts as a connection of its own; on a busy machine these live longer than `quick`'s.
                    settle: Duration::from_secs(60),
                    ..quick()
                },
                Arc::new(move |_, st| s.lock().unwrap().push(st.clone())),
            );
            (d, seen, log)
        }

        fn until(what: &str, mut there: impl FnMut() -> bool) {
            let t0 = Instant::now();
            while !there() {
                assert!(t0.elapsed() < Duration::from_secs(20), "never: {what}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn dials(log: &std::path::Path) -> usize {
            let said = std::fs::read_to_string(log).unwrap_or_default();
            said.lines().filter(|l| !l.contains("-O ")).count()
        }

        /// Up once, and nothing more is said while the same dial is made again; the stop takes away this one forward and never ends the
        /// person's connection.
        #[test]
        fn a_forward_the_shared_connection_holds_is_up_and_only_it_is_taken_away() {
            let dir = tmp("held");
            let (d, seen, log) = on_a_shared_connection(&dir, "exit 0", "exit 0");
            until("four dials", || dials(&log) >= 4);
            drop(d);
            // The drop waited for it.
            let said = std::fs::read_to_string(&log).unwrap();
            assert_eq!(
                *seen.lock().unwrap(),
                [
                    State::Unguarded(NoGuard::Settings),
                    State::Connecting,
                    State::Up
                ]
            );
            let cancels: Vec<&str> = said.lines().filter(|l| l.contains("-O cancel")).collect();
            assert_eq!(cancels.len(), 1, "{said}");
            assert!(
                cancels[0]
                    .starts_with("-F none -o ControlPath=\"/home/u/.ssh/cm-u%%1\" -O cancel ")
                    && cancels[0].ends_with("-R 127.0.0.1:17443:127.0.0.1:7443 -N -- u@h"),
                "{said}"
            );
            assert!(
                !said.contains("-O exit") && !said.contains("-O stop"),
                "{said}"
            );
        }

        /// A dial that ends well is not enough: `ssh` without shared connections (Windows) stays down as before, and nothing is taken away.
        #[test]
        fn without_an_answer_of_the_shared_connection_it_stays_down() {
            let dir = tmp("nocheck");
            let (d, seen, log) = on_a_shared_connection(&dir, "exit 0", "exit 255");
            until("two dials", || dials(&log) >= 2);
            drop(d);
            assert!(!seen.lock().unwrap().contains(&State::Up));
            let said = std::fs::read_to_string(&log).unwrap();
            assert!(!said.contains("-O cancel"), "{said}");
        }

        /// The answer of the connection is not enough either: a port somebody else holds is said, and nothing is taken away.
        #[test]
        fn a_port_held_by_another_is_said_on_a_shared_connection_too() {
            let dir = tmp("other");
            let (d, seen, log) = on_a_shared_connection(
                &dir,
                "echo 'Error: remote port forwarding failed for listen port 17443' >&2; exit 255",
                "exit 0",
            );
            until("two dials", || dials(&log) >= 2);
            drop(d);
            let seen = seen.lock().unwrap();
            assert!(!seen.contains(&State::Up));
            assert!(seen.iter().any(|s| matches!(
                s,
                State::Down {
                    cause: Cause::PortHeld,
                    ..
                }
            )));
            let said = std::fs::read_to_string(&log).unwrap();
            assert!(!said.contains("-O "), "{said}");
        }

        /// The shared connection goes away: down with its cause, and up again once it is back.
        #[test]
        fn a_shared_connection_that_goes_away_and_comes_back_is_said() {
            let dir = tmp("gone");
            let gone = dir.join("gone");
            let (d, seen, _) = on_a_shared_connection(
                &dir,
                &format!(
                    "if [ -e {} ]; then echo 'connect to host h port 22: Connection refused' >&2; exit 255; fi; exit 0",
                    gone.display()
                ),
                "exit 0",
            );
            until("up", || seen.lock().unwrap().contains(&State::Up));
            std::fs::write(&gone, "").unwrap();
            until("down", || {
                seen.lock().unwrap().iter().any(|s| {
                    matches!(
                        s,
                        State::Down {
                            cause: Cause::Unreachable,
                            ..
                        }
                    )
                })
            });
            std::fs::remove_file(&gone).unwrap();
            until("up again", || {
                let seen = seen.lock().unwrap();
                seen.iter().filter(|s| **s == State::Up).count() == 2
            });
            drop(d);
        }

        /// The same with OpenSSH itself: an `sshd` on loopback with keys of its own, and a person's connection that has a forward of its own.
        /// Run by hand: `cargo test -p agora-hub --lib ssh:: -- --ignored`.
        #[test]
        #[ignore = "runs a real sshd on loopback"]
        fn with_openssh_the_forward_works_and_the_persons_own_stays() {
            use std::io::{Read as _, Write as _};
            use std::net::{TcpListener, TcpStream};
            struct Ended(std::process::Child);
            impl Drop for Ended {
                fn drop(&mut self) {
                    let _ = self.0.kill();
                    let _ = self.0.wait();
                }
            }
            let run = |program: &str, args: &[&str]| {
                std::process::Command::new(program)
                    .args(args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .unwrap()
                    .success()
            };
            // A socket's path has little room: the temporary folder's is too long on macOS.
            let dir = Tmp(std::path::PathBuf::from(format!(
                "/tmp/agssh-{}",
                std::process::id()
            )));
            std::fs::create_dir(&*dir).unwrap();
            let at = |name: &str| dir.join(name).display().to_string();
            // The hub's stand-in answers each connection with one letter.
            let hub = TcpListener::bind("127.0.0.1:0").unwrap();
            let hub_at = hub.local_addr().unwrap();
            std::thread::spawn(move || {
                for c in hub.incoming().flatten() {
                    let _ = (&c).write_all(b"a");
                }
            });
            let free = || {
                let l = TcpListener::bind("127.0.0.1:0").unwrap();
                l.local_addr().unwrap().port()
            };
            let (sshd, ours, theirs) = (free(), free(), free());
            for key in ["k", "h"] {
                assert!(run(
                    "ssh-keygen",
                    &["-q", "-t", "ed25519", "-N", "", "-f", &at(key)]
                ));
            }
            let user = std::process::Command::new("id")
                .arg("-un")
                .output()
                .unwrap();
            let user = String::from_utf8(user.stdout).unwrap();
            let host_key = std::fs::read_to_string(at("h.pub")).unwrap();
            std::fs::write(at("known"), format!("[127.0.0.1]:{sshd} {host_key}")).unwrap();
            std::fs::write(
                at("sshd.conf"),
                format!(
                    "Port {sshd}\nListenAddress 127.0.0.1\nHostKey {}\nAuthorizedKeysFile {}\nStrictModes no\nUsePAM no\nPidFile none\n",
                    at("h"),
                    at("k.pub")
                ),
            )
            .unwrap();
            std::fs::write(
                at("conf"),
                format!(
                    "Host t\nHostName 127.0.0.1\nPort {sshd}\nUser {}\nIdentityFile {}\nIdentitiesOnly yes\nUserKnownHostsFile {}\nControlPath {}\nLocalForward 127.0.0.1:{theirs} {hub_at}\n",
                    user.trim(),
                    at("k"),
                    at("known"),
                    at("cm-%r%%x")
                ),
            )
            .unwrap();
            let _sshd = Ended(
                std::process::Command::new("/usr/sbin/sshd")
                    .args(["-D", "-f", &at("sshd.conf"), "-E", &at("sshd.log")])
                    .spawn()
                    .unwrap(),
            );
            let answers = |port: u16| {
                TcpStream::connect(("127.0.0.1", port)).is_ok_and(|mut c| {
                    let _ = c.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut b = [0u8; 1];
                    c.read_exact(&mut b).is_ok()
                })
            };
            until("sshd", || TcpStream::connect(("127.0.0.1", sshd)).is_ok());
            let _person = Ended(
                std::process::Command::new("ssh")
                    .args(["-F", &at("conf"), "-M", "-N", "t"])
                    .stdin(Stdio::null())
                    .spawn()
                    .unwrap(),
            );
            until("the person's own forward", || answers(theirs));
            // The hub's `ssh` with the person's settings.
            let program = fake_with(
                &dir,
                &format!("exec ssh -F {} \"$@\"", at("conf")),
                &format!("exec ssh -F {} \"$@\"", at("conf")),
            );
            let seen: Arc<Mutex<Vec<State>>> = Arc::default();
            let s = Arc::clone(&seen);
            let d = Dialer::start(
                vec![Machine::new("box", "t", ours).unwrap()],
                &hub_at.to_string(),
                &program,
                quick(),
                Arc::new(move |_, st| s.lock().unwrap().push(st.clone())),
            );
            until("up", || seen.lock().unwrap().contains(&State::Up));
            assert!(answers(ours));
            // Asked for again meanwhile, and nothing is said about it.
            std::thread::sleep(Duration::from_millis(2500));
            assert!(answers(ours));
            assert_eq!(seen.lock().unwrap().last(), Some(&State::Up));
            drop(d);
            assert!(!answers(ours), "our forward was left there");
            assert!(answers(theirs), "the person's own forward was ended");
        }

        /// agent-305's review: on a connection the person's settings share, the far `sshd` carries their other sessions too, so no guard
        /// is ever sent there and the shared connection is used as before. The same when `ssh -G` fails.
        #[test]
        fn only_a_connection_of_its_own_gets_the_guard() {
            for (tag, settings, want) in [
                ("own", "echo hostname h; echo controlpath none", None),
                (
                    "shared",
                    "echo hostname h; echo controlpath /home/u/.ssh/cm-1",
                    Some(NoGuard::Settings),
                ),
                (
                    "failed",
                    "echo hostname h; exit 255",
                    Some(NoGuard::Unknown),
                ),
            ] {
                let dir = tmp(tag);
                let log = dir.join("log");
                let program = fake_with(
                    &dir,
                    settings,
                    &format!("echo \"$*\" >> {}\nexit 255", log.display()),
                );
                let seen: Arc<Mutex<Vec<State>>> = Arc::default();
                let s = Arc::clone(&seen);
                let d = Dialer::start(
                    vec![Machine::new("box", "u@h", 17443).unwrap()],
                    "127.0.0.1:7443",
                    &program,
                    quick(),
                    Arc::new(move |_, st| s.lock().unwrap().push(st.clone())),
                );
                let t0 = Instant::now();
                let said = loop {
                    let said = std::fs::read_to_string(&log).unwrap_or_default();
                    if said.matches("-R 127.0.0.1").count() >= 3 {
                        break said;
                    }
                    assert!(t0.elapsed() < Duration::from_secs(10), "{tag}: {said}");
                    std::thread::sleep(Duration::from_millis(20));
                };
                drop(d);
                assert_eq!(said.contains(GUARD_READY), want.is_none(), "{tag}: {said}");
                assert_eq!(
                    said.contains("ControlPath=none"),
                    want.is_none(),
                    "{tag}: a shared connection is left to the settings: {said}"
                );
                let told: Vec<NoGuard> = seen
                    .lock()
                    .unwrap()
                    .iter()
                    .filter_map(|s| match s {
                        State::Unguarded(why) => Some(*why),
                        _ => None,
                    })
                    .collect();
                assert_eq!(told, want.into_iter().collect::<Vec<_>>(), "{tag}: once");
            }
        }

        /// A stand-in for the session's `sshd`: a shell under that name, so the guard finds the parent it looks for.
        #[cfg(target_os = "linux")]
        fn session(dir: &std::path::Path, name: &str) -> String {
            let p = dir.join(name);
            if !p.exists() {
                std::os::unix::fs::symlink("/bin/bash", &p).unwrap();
            }
            p.display().to_string()
        }

        /// ADR-0032 Amendment A: a session that hears nothing for five looks ends itself and nothing else; under any other parent there
        /// is no guard; the end of the input ends the guard alone.
        #[cfg(target_os = "linux")]
        #[test]
        fn the_guard_ends_only_its_own_silent_session() {
            let dir = tmp("guard");
            let command = ssh_args(&Machine::new("box", "h", 1).unwrap(), "x", Some(1));
            let run = |name: &str| {
                Command::new(session(&dir, name))
                    .args([
                        "-c",
                        &format!(
                            "{}; exit $?",
                            command.last().unwrap().strip_prefix("exec ").unwrap()
                        ),
                    ])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .spawn()
                    .unwrap()
            };
            let mut other = run("sshdx");
            assert_eq!(other.wait().unwrap().code(), Some(93), "no guard");
            let silent = ["sshd", "sshd-session"].map(run);
            let mut closed = run("sshd");
            let mut word = [0u8; 18];
            closed
                .stdout
                .as_mut()
                .unwrap()
                .read_exact(&mut word)
                .unwrap();
            assert_eq!(word, *b"agora-tunnel-guard");
            drop(closed.stdin.take());
            assert_eq!(closed.wait().unwrap().code(), Some(0), "a clean close");
            let t0 = Instant::now();
            for mut child in silent {
                let status = loop {
                    if let Some(s) = child.try_wait().unwrap() {
                        break s;
                    }
                    assert!(
                        t0.elapsed() < Duration::from_secs(20),
                        "the port stays held"
                    );
                    std::thread::sleep(Duration::from_millis(20));
                };
                assert_eq!(status.code(), None, "ended by the guard's signal");
            }
        }

        /// The supervisor's lines keep a session alive past the time a silent one would end.
        #[cfg(target_os = "linux")]
        #[test]
        fn the_lines_sent_keep_a_living_session() {
            let dir = tmp("lines");
            let sshd = session(&dir, "sshd");
            let log = dir.join("log");
            let program = fake(
                &dir,
                &format!(
                    "for last; do :; done\necho start >> {}\nexec {sshd} -c \"${{last#exec }}; exit \\$?\"",
                    log.display()
                ),
            );
            let seen: Arc<Mutex<Vec<State>>> = Arc::default();
            let s = Arc::clone(&seen);
            let _d = Dialer::start(
                vec![Machine::new("box", "h", 17443).unwrap()],
                "127.0.0.1:7443",
                &program,
                quick(),
                Arc::new(move |_, st| s.lock().unwrap().push(st.clone())),
            );
            std::thread::sleep(Duration::from_secs(8));
            assert_eq!(*seen.lock().unwrap(), [State::Connecting, State::Up]);
            assert_eq!(std::fs::read_to_string(&log).unwrap(), "start\n");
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
