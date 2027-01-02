//! The only crate allowed to contain OS-specific code: PTY/ConPTY, process tree, cwd, local sockets and pipes, resource limits.
//!
//! The crate root exposes platform-neutral types and traits; each OS implements them in `src/<os>.rs`.
//! No `#[cfg(target_os)]` or `#[cfg(unix)]` is allowed outside this crate (AGENTS.md).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

#[cfg(test)]
#[path = "../../agora-fake-agent/support/child_output.rs"]
mod child_output;

mod boot;
pub use boot::{boot_id, restarted_since};
mod confined;
#[cfg(windows)]
mod conpty;
pub mod firewall;
pub use confined::{
    not_confined, portable_component, valid_component, ConfinedDir, Entry, EntryKind, NotConfined,
    MAX_TREE_DEPTH,
};
mod prepfolder;
pub use prepfolder::{
    confined_folder_state, fit_confined_folder, folder_label_refused, kept_places,
    prepare_refused_place, restore_confined_folder, FolderState, KeptPlaces, PrepareRefusal,
};
pub mod browsers;
mod held;
#[cfg(any(windows, test))]
mod hook_acl;
#[cfg(any(windows, test))]
mod hook_grant_record;
mod listeners;
mod log_writer;
pub use log_writer::{before_log_error, log_deadline, start_log_writer, LogWriter};
#[cfg(not(unix))]
mod nohold;
#[cfg(not(windows))]
mod nokeep;
mod quiet_pipe;
#[cfg(any(windows, test))]
mod session_hook;
#[cfg(unix)]
mod unix;
#[cfg(unix)]
mod unixhold;
#[cfg(windows)]
mod winconfine;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod wingit;
#[cfg(windows)]
mod winhold;
#[cfg(windows)]
mod winjob;
#[cfg(windows)]
mod winkeep;
#[cfg(windows)]
mod winmenu;
#[cfg(windows)]
mod winproc;
pub use listeners::{Listener, ListenerScan, Reach};
pub use quiet_pipe::{PipeEnd, PipeWatch, QuietPipe, Taken};
#[cfg(windows)]
mod winservice;
#[cfg(windows)]
use winproc as procinfo;

#[cfg(target_os = "linux")]
mod gtkclip;
#[cfg(target_os = "linux")]
mod gtkmenu;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod linuxstep;
#[cfg(target_os = "linux")]
#[doc(hidden)]
pub use linuxstep::HeldStepTest;
#[cfg(target_os = "macos")]
mod macgit;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macservice;
#[cfg(target_os = "linux")]
use linux as procinfo;
#[cfg(target_os = "macos")]
use macos as procinfo;

/// ADR-0196 D2: true where [`browsers::arguments`] reads a process's command line (the node then notices browsers in an agent's tree).
pub const BROWSERS_SUPPORTED: bool = cfg!(any(target_os = "linux", target_os = "macos", windows));

/// True where [`local_listen`] and [`local_connect`] work (Unix domain sockets; Windows named pipes, ADR-0045). Callers and tests
/// use this instead of any `cfg`.
pub const LOCAL_SOCKETS_SUPPORTED: bool = cfg!(any(unix, windows));

/// True where [`spawn`] can start a PTY.
pub const PTY_SUPPORTED: bool = cfg!(any(unix, windows));

/// True where the PTY itself turns focus reporting (DECSET 1004) on for every program at its start: a Windows pseudo console says
/// `ESC[?1004h` before the program writes anything. Elsewhere nothing stands between the program and the node, so a 1004 the node
/// sees is the program's own (t-12310).
pub const PTY_SETS_FOCUS_REPORTING: bool = cfg!(windows);

/// True where [`confine_command`] can confine a plain process (not a PTY): Linux (Landlock) and macOS (Seatbelt), when
/// [`sandbox_supported`] also holds. Windows confines PTY processes only (its restricted token is given at process creation, which
/// `std::process::Command` cannot do), so adapter and ACP agents are refused there before they start (#897).
pub const COMMAND_CONFINEMENT_SUPPORTED: bool = cfg!(any(target_os = "linux", target_os = "macos"));

/// The user's shell, for the node's built-in `shell` kind: on Unix `$SHELL` when it names an existing file, else `sh`; on Windows
/// `%ComSpec%` when set, else `cmd.exe`.
pub fn default_shell() -> String {
    #[cfg(windows)]
    {
        std::env::var("ComSpec")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "cmd.exe".to_string())
    }
    #[cfg(not(windows))]
    {
        std::env::var("SHELL")
            .ok()
            .filter(|s| std::path::Path::new(s).is_file())
            .unwrap_or_else(|| "sh".to_string())
    }
}

/// A preferred interactive shell on Windows, when the caller uses the built-in Shell and confinement is off.
/// If there is no preference, the caller keeps the ordinary default shell.
pub fn preferred_interactive_shell(_confined: bool) -> Option<Vec<String>> {
    #[cfg(windows)]
    {
        windows::interactive_powershell(_confined, windows::find_powershell)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub use held::{
    Collected, HeldBuffer, HeldControl, HeldLines, HeldSignal, LineChunk, LineWriter, PipeLines,
    QueueError, HELD_BUFFER, HELD_LINE_MAX, LINE_COST, LINE_QUEUE,
};
#[cfg(not(unix))]
pub use nohold::{
    held_pty, ExportedTerminal, HeldProcess, HeldTerminal, ProcessWatch, TerminalHandle,
    TerminalReader,
};
#[cfg(not(windows))]
pub use nokeep::{
    handle_is_open_for_tests, holder_keeps_start, kept_agent_sid, kept_job_ended, kept_jobs_sids,
    kept_ledgers_owned_by, kept_take_up_check, take_back_kept_ledger, token_for_tests,
    ExportedKept, HolderToken, KeptConfinement, KeptCopies, KeptGrant, KeptToken, PushedToken,
    Resumed, SuspendedStart,
};
#[cfg(unix)]
pub use unixhold::{
    held_pty, ExportedTerminal, HeldProcess, HeldTerminal, ProcessWatch, TerminalHandle,
    TerminalReader,
};
#[cfg(windows)]
pub use winkeep::{
    handle_is_open_for_tests, holder_keeps_start, kept_agent_sid, kept_job_ended, kept_jobs_sids,
    kept_ledgers_owned_by, kept_take_up_check, same_object_for_tests, take_back_kept_ledger,
    token_for_tests, ExportedKept, HolderToken, KeptConfinement, KeptCopies, KeptGrant, KeptToken,
    PushedToken, Resumed, SuspendedStart,
};

/// ADR-0160 Amendment A (t-6584 step 2): whether the descriptors of a `StartStep` are what they must be before anything runs. In
/// terminal mode: the image (a regular file with an execute bit), the step's socket (a Unix stream socket) and a pseudo-terminal
/// master. In pipes mode: the image, the socket, then the agent's stdin end open for writing and its stdout and stderr ends open for
/// reading (FIFOs). Any other count or kind is `false`. Linux only: every other system has no confined start through its holder.
pub fn step_descriptors_fit(terminal: bool, beside: &[TerminalHandle]) -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        let fd = |i: usize| beside[i].fd.as_raw_fd();
        let head =
            beside.len() >= 2 && linux::step_image(fd(0)) && linuxstep::is_unix_stream(fd(1));
        head && if terminal {
            beside.len() == 3 && linux::pty_master(fd(2))
        } else {
            beside.len() == 5
                && linux::fifo_end(fd(2)) == Some(true)
                && linux::fifo_end(fd(3)) == Some(false)
                && linux::fifo_end(fd(4)) == Some(false)
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (terminal, beside);
        false
    }
}

/// ADR-0160 Amendment A (t-6584 step 4): what the holder answered when asked to run a confined start's step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldSpawn {
    /// The step runs as the holder's child, this process.
    Spawned(u32),
    /// The holder cannot do it here (full, or another system's start): nothing ran.
    NotHere,
}

/// ADR-0160 Amendment A decision 3 (t-6584 step 7, macOS): what a confined start asks the holder to run, in the node's own words:
/// the argv the node built (the Seatbelt profile is inside it), the whole environment, the terminal's size and the limits. The
/// held folder, the terminal pair and the login's pipe go beside the frame. `None` for Linux's step, whose plan travels by the step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldStartPlan {
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cols: u16,
    pub rows: u16,
    pub cpu_seconds: Option<u64>,
    pub memory_bytes: Option<u64>,
    /// The variable that names the login's descriptor in the agent, when a login comes beside the frame (the fourth descriptor).
    pub pass_env: Option<String>,
}

/// ADR-0160 Amendment A: asks the node's holder to run a confined start, with the descriptors that go beside the request (Linux: the
/// node's image, the step's socket, the master; macOS: the held folder, the master, the slave, the login) and, on macOS, what to run
/// ([`HeldStartPlan`]).
pub type HeldAsk<'a> =
    &'a mut dyn FnMut(&[&TerminalHandle], Option<&HeldStartPlan>) -> io::Result<HeldSpawn>;

/// ADR-0160 Amendment A (t-6584 step 4): a confined terminal start that asked the holder first.
pub enum ConfinedStart {
    /// The holder runs the agent: its process id and its final master. The node checks it ([`confined_as_planned`]) and keeps it.
    Held { pid: u32, master: TerminalHandle },
    /// The holder could not (`NotHere`): the node started it itself, as without a holder.
    Here(Box<dyn Pty>),
}

/// ADR-0160 Amendment A (t-6584 step 4): [`spawn_in`] of a confined terminal agent through the start step, asking `ask` (the node's
/// holder link) to run the step first; see [`ConfinedStart`]. On macOS (step 7) the holder runs the program itself (see
/// [`HeldStartPlan`]) when a folder is held. `Unsupported`, with nothing started, where the node does not start terminals through the
/// holder (not Linux or macOS, or the node never chose it) or `config` is not confined: the caller starts it as before.
pub fn spawn_confined_through_holder(
    config: &PtyConfig,
    folder: Option<&HeldFolder>,
    ask: HeldAsk<'_>,
) -> io::Result<ConfinedStart> {
    #[cfg(target_os = "linux")]
    {
        let step = unix::own_step().ok_or_else(|| io::Error::from(io::ErrorKind::Unsupported))?;
        spawn_confined_through_holder_with_step(config, folder, step, ask)
    }
    #[cfg(target_os = "macos")]
    {
        if config.sandbox.is_none() {
            return Err(io::Error::from(io::ErrorKind::Unsupported));
        }
        check_start(config)?;
        held_start(config, folder, None, ask)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (config, folder, ask);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// [`spawn_confined_through_holder`]'s start, where the holder is asked (Linux with `step`, macOS with none).
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn held_start(
    config: &PtyConfig,
    folder: Option<&HeldFolder>,
    step: Option<&std::path::Path>,
    ask: HeldAsk<'_>,
) -> io::Result<ConfinedStart> {
    match unix::start_child_with(config, folder, false, false, step, Some(ask))? {
        (unix::Started::Held(pid), master) => Ok(ConfinedStart::Held {
            pid,
            master: TerminalHandle { fd: master.into() },
        }),
        (unix::Started::Child(child), master) => {
            Ok(ConfinedStart::Here(unix::start_reader(child, master)?))
        }
    }
}

/// [`spawn_confined_through_holder`] with the step's program given (the tests of the agora crate run as another program than
/// agora). `Unsupported` where [`START_STEP_SUPPORTED`] is false or `config` is not confined.
#[doc(hidden)]
pub fn spawn_confined_through_holder_with_step(
    config: &PtyConfig,
    folder: Option<&HeldFolder>,
    step: &std::path::Path,
    ask: HeldAsk<'_>,
) -> io::Result<ConfinedStart> {
    #[cfg(target_os = "linux")]
    {
        if config.sandbox.is_none() {
            return Err(io::Error::from(io::ErrorKind::Unsupported));
        }
        check_start(config)?;
        held_start(config, folder, Some(step), ask)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (config, folder, step, ask);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// ADR-0160 Amendment A: whether a confined start of `config` plans namespaces of its own (ADR-0151), as [`spawn_in`] decides it.
pub fn namespaces_planned(config: &PtyConfig) -> bool {
    config.sandbox.is_some() && agent_namespaces() == NamespaceSupport::Yes
}

/// ADR-0160 Amendment A (t-6584 step 4): whether `pid`, which the holder `holder` answered for a confined start, is that agent and
/// confined as planned: its parent is the holder, `NoNewPrivs` is set, and with `namespaces` its user and mount namespaces are its
/// own. Its start time is read before and after, so a reused process number is never trusted. On macOS (step 7): its parent is the holder and
/// the system says it is sandboxed. `false` on every other system.
pub fn confined_as_planned(pid: u32, holder: u32, namespaces: bool) -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::confined_as_planned(pid, holder, namespaces)
    }
    #[cfg(target_os = "macos")]
    {
        // Seatbelt has no namespaces (t-6584 step 7): its check is that the system says the process is sandboxed.
        let _ = namespaces;
        macos::confined_as_planned(pid, holder)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (pid, holder, namespaces);
        false
    }
}

/// ADR-0160 Amendment A (t-6584 step 2): whether this system's holder starts the confining step itself (`StartStep`): Linux. Every
/// other holder answers it `NotHere`.
pub const HOLDER_RUNS_STEP: bool = cfg!(target_os = "linux");

/// ADR-0160 Amendment A (t-6584 steps 2 and 7): whether this system's holder starts a confined terminal agent for the node: Linux
/// through the step (`StartStep`), macOS itself from the node's argv (`StartConfined`). Confined adapters go only where
/// [`HOLDER_RUNS_STEP`] is true. Every other system's holder answers `NotHere`.
pub const CONFINED_START_THROUGH_HOLDER: bool = cfg!(any(target_os = "linux", target_os = "macos"));

/// t-11636 slice 4b: the word a node's ledger records for a kept confined start (Windows: the holder started it under the node's
/// token). Not [`CONFINED_BY`]: until slice 5, a take-up does not count such a record as confined.
pub const CONFINED_BY_TOKEN: &str = "token";

/// t-6584 step 7: the word a node's ledger records for how a held agent was confined, on this system: the start step (`step`,
/// Linux) or Seatbelt (`seatbelt`, macOS). A record of the other kind is never taken up as confined.
pub const CONFINED_BY: &str = if cfg!(target_os = "macos") {
    "seatbelt"
} else {
    "step"
};

/// t-11636 slice 5 (ADR-0160 Amendment C decision 5): why a kept agent a node takes up does not check out. The agent runs on with the
/// token it has (Windows never widens a running token); the node counts it as unconfined (Amendment A decision 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeptTakeUpRefusal {
    /// The process, its token, the ledger folder or the job could not be read, or the pid is the holder's or this process's own.
    Unreadable,
    /// The restricting SIDs are not one agent SID, this machine's program readers SID at most, `Everyone` and `Users`.
    RestrictingSids,
    /// Not Low integrity.
    Integrity,
    /// A privilege beyond what `DISABLE_MAX_PRIVILEGE` leaves.
    Privileges,
    /// Another user than the node's.
    User,
    /// Another logon session than the node's.
    Logon,
    /// Another Terminal Services session than the node's.
    Session,
    /// Normal groups other than the node's.
    Groups,
    /// Not a primary token.
    NotPrimary,
    /// No ACL ledger in the node's folder names the agent's SID with this holder as its owner.
    NoLedger,
    /// A ledger of the agent lists an entry the node would not make for it now.
    Wider,
    /// Not in the job its record names.
    NotInJob,
    /// That job is not kill-on-close, or allows breakaway.
    JobLimits,
    /// The process read first is not the one read last (its start time changed).
    StartTime,
}

/// What a kept agent's take-up found when it checked out ([`kept_take_up_check`]): its SID, which its mesh endpoint is made again for
/// (the token still holds it), and its ACL ledgers, which the node takes back once its job is over ([`take_back_kept_ledger`]). Holds
/// no job name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptTakeUp {
    pub sid: String,
    pub ledgers: Vec<std::path::PathBuf>,
}

/// ADR-0160 Amendment A: ends a step the holder started that was never kept (the node did not send `Keep`, or the link closed first):
/// `SIGKILL` to the group it leads (the step makes its own session in both modes), then its leader is reaped, so no zombie is left.
pub fn end_started_step(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        if matches!(child.try_wait(), Ok(None)) {
            // SAFETY: signalling the group this unreaped child leads; nothing else can have its number while it is unreaped.
            unsafe { libc::killpg(child.id() as libc::pid_t, libc::SIGKILL) };
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// ADR-0160 Amendment A: whether `handle` is a pseudo-terminal master (the one `Keep` hands over). Linux only.
pub fn is_pty_master(handle: &TerminalHandle) -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        linux::pty_master(handle.fd.as_raw_fd())
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        macos::pty_master(handle.fd.as_raw_fd())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = handle;
        false
    }
}

/// ADR-0160 Amendment A decision 3 (t-6584 step 7, macOS): whether the descriptors of a `StartConfined` are what they must be before
/// anything runs: the held folder (a directory), the master of a pseudo-terminal, its slave (the very terminal the master belongs
/// to), and with `login` the login's pipe. Any other count or kind is `false`. Every other system: `false`.
pub fn confined_descriptors_fit(beside: &[TerminalHandle], login: bool) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        if beside.len() != 3 + usize::from(login) {
            return false;
        }
        let fd = |i: usize| beside[i].fd.as_raw_fd();
        // SAFETY: an all-zero `stat` is a valid buffer; `fstat` only reads a descriptor number.
        let dir = unsafe {
            let mut st: libc::stat = std::mem::zeroed();
            libc::fstat(fd(0), &mut st) == 0 && (st.st_mode & libc::S_IFMT) == libc::S_IFDIR
        };
        dir && macos::pty_master(fd(1))
            && macos::pty_slave(fd(2))
            && macos::same_terminal(fd(1), fd(2))
            && (!login || macos::pipe_read_end(fd(3)))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (beside, login);
        false
    }
}

/// ADR-0160 Amendment A decision 3 (t-6584 step 7): three descriptors that are none of what a `StartConfined` needs, for the node's
/// probe of whether its holder runs the start at all (a holder from before step 7 answers it `NotHere`, one that does answers
/// `BadRequest`: nothing ever runs). macOS only; every other system: `Unsupported`.
pub fn confined_probe_descriptors() -> io::Result<Vec<TerminalHandle>> {
    #[cfg(target_os = "macos")]
    {
        (0..3)
            .map(|_| {
                Ok(TerminalHandle {
                    fd: std::os::fd::OwnedFd::from(std::fs::File::open("/dev/null")?),
                })
            })
            .collect()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// ADR-0160 Amendment A decision 3 (t-6584 step 7, macOS): the holder's start of a confined terminal agent: runs `argv` (the node's,
/// with the Seatbelt profile in it) with exactly `env`, in the held folder (by its descriptor), on the slave as its terminal and its
/// controlling one, in a session of its own, with the limits; `beside` is what [`confined_descriptors_fit`] checked. The agent's
/// parent is the caller. Returns once the program was started (a start that fails reports it here: nothing runs). Other systems:
/// `Unsupported`.
pub fn start_confined_in_holder(
    argv: &[String],
    env: &[(String, String)],
    limits: ProcessLimits,
    beside: Vec<TerminalHandle>,
    pass_env: Option<&str>,
) -> io::Result<std::process::Child> {
    #[cfg(target_os = "macos")]
    {
        if !confined_descriptors_fit(&beside, pass_env.is_some()) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        let mut beside = beside.into_iter();
        let (Some(held), Some(_master), Some(slave)) =
            (beside.next(), beside.next(), beside.next())
        else {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        };
        let pass = beside.next().map(|p| p.fd);
        unix::start_confined_in_holder(argv, env, limits, held.fd, slave.fd, pass_env.zip(pass))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (argv, env, limits, beside, pass_env);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// ADR-0160 Amendment A (t-6584 step 2): the holder's start of `agora start-step` from `image`, the node's own program, with `socket`
/// as its standard input (see `linux::start_step_from_image`). Returns once the step's `exec` happened. Every other system:
/// `Unsupported`.
pub fn start_step_from_image(
    image: &TerminalHandle,
    socket: TerminalHandle,
) -> io::Result<std::process::Child> {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        linux::start_step_from_image(image.fd.as_raw_fd(), socket.fd)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (image, socket);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// ADR-0160 Amendment A: a step's terminal agent the node checked becomes a held terminal: its final `master` and the step's
/// process, which became the agent. Unix; every other system: `Unsupported`. On any error the process is ended and reaped first,
/// so nothing is left that the holder no longer keeps.
pub fn keep_step_terminal(
    master: TerminalHandle,
    child: std::process::Child,
) -> io::Result<HeldTerminal> {
    #[cfg(unix)]
    {
        Ok(HeldTerminal::adopt(master, child))
    }
    #[cfg(not(unix))]
    {
        let mut child = child;
        end_started_step(&mut child);
        let _ = master;
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// ADR-0160 Amendment A: a step's pipe agent the node checked becomes a held pipe agent: its process and the holder's ends of its
/// stdin, stdout and stderr (what it writes on stderr goes to the holder's own, as a pipe agent the holder starts does). Unix only.
/// On any error the process is ended and reaped first, so nothing is left that the holder no longer keeps.
pub fn keep_step_pipes(
    child: std::process::Child,
    stdin: TerminalHandle,
    stdout: TerminalHandle,
    stderr: TerminalHandle,
) -> io::Result<HeldProcess> {
    #[cfg(unix)]
    {
        HeldProcess::adopt(child, stdin.fd, stdout.fd, stderr.fd)
    }
    #[cfg(not(unix))]
    {
        let mut child = child;
        end_started_step(&mut child);
        let _ = (stdin, stdout, stderr);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// ADR-0079 decision 2: makes this process the leader of a session of its own, so nothing that ends its starter's session or group
/// ends it. A process that already leads one is left as it is.
pub fn start_new_session() -> io::Result<()> {
    #[cfg(unix)]
    {
        unixhold::start_new_session()
    }
    #[cfg(not(unix))]
    {
        nohold::start_new_session()
    }
}

/// ADR-0079: closes every descriptor this process was handed at its start but 0, 1 and 2, so nothing of its starter reaches what it
/// starts. Call it first thing in a process that starts agents on someone's behalf. Does nothing on Windows (handles are not
/// inherited unless named).
pub fn close_inherited_descriptors() {
    #[cfg(unix)]
    unixhold::close_inherited_descriptors();
    #[cfg(not(unix))]
    nohold::close_inherited_descriptors();
}

/// The process at the other end of a local connection and whether it runs as this user, as the system recorded them when it
/// connected (ADR-0079 decision 5: the holder compares the pid and start time with the role lock's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Peer {
    pub pid: u32,
    pub same_user: bool,
}

/// A connected local (same-machine) stream, used for the node's control socket.
pub struct LocalStream {
    #[cfg(unix)]
    inner: std::os::unix::net::UnixStream,
    #[cfg(windows)]
    inner: windows::Stream,
}

/// What [`LocalStream::set_read_timeout_or_closed`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadTimeout {
    /// The read timeout is set.
    Set,
    /// The system refused a new timeout because the connection is shut (macOS answers `EINVAL` once the peer has closed it), and the
    /// stream is seen to be hung up. A receive on it returns what is buffered or the end at once, so it cannot wait; the timeout is
    /// not set.
    PeerClosed,
}

/// Tells the peer-closed answer of a `set_read_timeout` apart from a real failure: an `InvalidInput` answer is the peer having
/// closed only when `hung_up` confirms the connection is shut; otherwise (or when the check fails) it is returned as it came.
fn read_timeout_result(
    r: io::Result<()>,
    hung_up: impl FnOnce() -> io::Result<bool>,
) -> io::Result<ReadTimeout> {
    match r {
        Ok(()) => Ok(ReadTimeout::Set),
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => match hung_up() {
            Ok(true) => Ok(ReadTimeout::PeerClosed),
            Ok(false) | Err(_) => Err(e),
        },
        Err(e) => Err(e),
    }
}

/// A listening local socket. Removes its socket file when dropped.
pub struct LocalListener {
    #[cfg(unix)]
    inner: std::os::unix::net::UnixListener,
    #[cfg(unix)]
    path: PathBuf,
    /// `<path>.lock`, held while this listener serves the socket (see `unix::local_listen`).
    #[cfg(unix)]
    _lock: std::fs::File,
    #[cfg(windows)]
    inner: windows::Listener,
}

#[cfg(not(unix))]
fn unsupported_io(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        format!("{what} is not implemented on this platform yet"),
    )
}

/// ADR-0193: what a link between a node and the hub keeps unsent in the kernel, on each end. A command, a keystroke or an echo
/// written after a preview's bytes waits for at most this much of them, whatever the number of preview connections, and a preview
/// still has the link's full rate (measured over 10 Mbit/s in `agora-hub`'s `preview_priority` test).
pub const LINK_UNSENT_BYTES: u32 = 16 * 1024;

/// A socket [`limit_unsent`] takes: on Unix anything with a file descriptor, on Windows anything with a socket handle (tokio's
/// and std's `TcpStream` on both).
#[cfg(unix)]
pub trait SocketHandle: std::os::fd::AsFd {}
#[cfg(unix)]
impl<T: std::os::fd::AsFd> SocketHandle for T {}
/// A socket [`limit_unsent`] takes: on Unix anything with a file descriptor, on Windows anything with a socket handle (tokio's
/// and std's `TcpStream` on both).
#[cfg(windows)]
pub trait SocketHandle: std::os::windows::io::AsSocket {}
#[cfg(windows)]
impl<T: std::os::windows::io::AsSocket> SocketHandle for T {}

/// ADR-0193: caps the bytes a connected TCP socket keeps unsent in the kernel at `bytes` (`TCP_NOTSENT_LOWAT`), so that what is
/// written after a burst waits behind at most that much. Returns whether the cap was set: `false` where the system has no such
/// option (Windows), and the socket keeps the kernel's own buffer.
pub fn limit_unsent(socket: &impl SocketHandle, bytes: u32) -> io::Result<bool> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        unix::set_tcp_option(socket.as_fd(), procinfo::TCP_NOTSENT_LOWAT, bytes)?;
        Ok(true)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (socket, bytes);
        Ok(false)
    }
}

/// Whether `path` is short enough for [`local_listen`]: a Unix socket's address has 108 bytes on Linux and 104 on macOS, the end mark
/// included; a Windows pipe's name is made from the path and always fits.
pub fn local_socket_fits(path: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        // SAFETY: a plain C struct of numbers, for which all zeroes is a value.
        let address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
        path.as_os_str().as_bytes().len() < address.sun_path.len()
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        true
    }
}

/// Listen on a local socket at `path`, readable and writable only by the current user. A stale socket file
/// left by a crashed process is replaced; one that another process still serves is an error
/// (`AddrInUse`).
pub fn local_listen(path: &std::path::Path) -> io::Result<LocalListener> {
    #[cfg(unix)]
    {
        unix::local_listen(path)
    }
    #[cfg(windows)]
    {
        Ok(LocalListener {
            inner: windows::listen(path)?,
        })
    }
}

/// `argv` run in a memory scope of its own where the system offers one (Linux with a systemd user manager: `systemd-run --user --scope
/// --collect --quiet --unit=<name>`, which runs the program in place, so its process id, terminal and descriptors are its own). Memory
/// pressure then ends that one agent, never the node and the other agents with it (blackview, 2026-11-26: systemd-oomd ended the node's
/// whole unit, node, holder and every agent, at 21.7 GB). `name` is a unit name, made unique by the caller. Unchanged where there is no
/// such scope (macOS, Windows, a Linux without a user manager); whether there is one is checked off the start path (see
/// [`prepare_own_scopes`]), and until the check answers agents start unchanged.
pub fn in_own_scope(argv: Vec<String>, name: &str) -> Vec<String> {
    #[cfg(target_os = "linux")]
    {
        linux::in_own_scope(argv, name)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = name;
        argv
    }
}

/// Whether this platform can offer [`in_job_scope`] at all. The user manager may still be unavailable.
pub const JOB_SCOPES_SUPPORTED: bool = cfg!(target_os = "linux");

/// ADR-0197 (a job, t-11275): `argv` in a scope of its own as [`in_own_scope`] makes one, capped at `memory_max` bytes with no swap
/// when given, and kept by the system when it fails, so [`job_scope_ended_by_memory`] can read how it ended; with the scope's unit
/// (`<name>.scope`, `name` in systemd's characters), the one name to find it and read its end by. `argv` unchanged and no unit where
/// there is no such scope: the job then has no scope and no cap, and its starter says so.
pub fn in_job_scope(
    argv: Vec<String>,
    name: &str,
    memory_max: Option<u64>,
) -> (Vec<String>, Option<String>) {
    #[cfg(target_os = "linux")]
    {
        linux::in_job_scope(argv, name, memory_max)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (name, memory_max);
        (argv, None)
    }
}

/// ADR-0197 Amendment A (t-12772): a scope the node makes for a confined job, from outside its confinement, while the start step still
/// waits for its plan ([`PipedStart::scope`]): the step's process is in it, with the cap read back, before anything of the job runs.
/// Only [`confined_job_scope`] makes one, so none exists where a start could not honour it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobScope {
    unit: String,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    memory_max: Option<u64>,
}

impl JobScope {
    /// Its unit (`<name>.scope`), the one name [`job_scope_named`] and [`job_scope_ended_by_memory`] know it by.
    pub fn unit(&self) -> &str {
        &self.unit
    }
}

/// ADR-0197 Amendment A (t-12772): the scope a confined job named `name` is to run in, capped at `memory_max` as [`in_job_scope`]'s, for
/// a caller that [`confined_job_scopes`] told yes. Not asked again here: a user manager gone since refuses the start
/// ([`scope_not_made`]). `None` on another system, for a process that does not start through the start step, and with no name.
pub fn confined_job_scope(name: &str, memory_max: Option<u64>) -> Option<JobScope> {
    #[cfg(target_os = "linux")]
    {
        (unix::own_step().is_some() && !name.is_empty()).then(|| JobScope {
            unit: linux::job_unit_of(name),
            memory_max,
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (name, memory_max);
        None
    }
}

/// Whether a confined job started now is to get a scope of its own: the user's bus gave one when it was last asked
/// ([`recheck_confined_job_scopes`]), and a start through the start step. Not [`own_scopes`]' answer, which a machine without a user bus
/// can give too (t-13310).
pub fn confined_job_scopes() -> bool {
    #[cfg(target_os = "linux")]
    {
        unix::own_step().is_some() && linux::job_scopes()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Whether a start failed because its [`PipedStart::scope`] was refused, or was not in force in time: nothing of the program ran.
pub fn scope_not_made(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|e| e.is::<ScopeNotMade>())
}

/// See [`scope_not_made`].
#[derive(Debug)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
struct ScopeNotMade(io::Error);

impl std::fmt::Display for ScopeNotMade {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the job's scope was not made: {}", self.0)
    }
}

impl std::error::Error for ScopeNotMade {}

/// ADR-0197: whether process `pid` is in the idle I/O class (a job's, [`PipedStart::background`]), for its starter to say when the
/// system refused it. `None` where it cannot be read and on other systems.
pub fn io_priority_idle(pid: u32) -> Option<bool> {
    #[cfg(target_os = "linux")]
    {
        linux::io_priority_idle(pid)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        None
    }
}

/// ADR-0197: the scope process `pid` runs in when it is exactly the job scope `unit` (as [`in_job_scope`] gave it) under this user's
/// own manager; never another. `None` on other systems, and until the job's program is in its scope.
pub fn job_scope_named(pid: u32, unit: &str) -> Option<AgentScope> {
    #[cfg(target_os = "linux")]
    {
        linux::job_scope_named(pid, unit)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (pid, unit);
        None
    }
}

/// ADR-0197: [`ScopeUsage`] of a scope found by [`job_scope_named`] or [`agent_scope_named`]; `None` once it is gone.
pub fn scope_usage(scope: &AgentScope) -> Option<ScopeUsage> {
    #[cfg(target_os = "linux")]
    {
        linux::scope_usage(scope)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = scope;
        None
    }
}

/// ADR-0197: at a node's start, ends what is left in the job scopes of a node that is gone (helpers of jobs that ran when it ended,
/// still holding memory) and clears the failed ones' records; another live node's are never touched. How many were ended; 0 on other
/// systems.
pub fn end_orphan_job_scopes() -> usize {
    #[cfg(target_os = "linux")]
    {
        linux::end_orphan_job_scopes()
    }
    #[cfg(not(target_os = "linux"))]
    {
        0
    }
}

/// ADR-0197: after a job in its own scope ended, whether the system ended it at its memory cap, asked for up to `settle` (the manager
/// records it a moment after the job's end); the system's record of a failed scope is cleared once read. `unit` is the one
/// [`in_job_scope`] gave; any other name (one with a glob, which the system would read as a pattern) is `false`. Ask it only for a job
/// a signal ended: one that ended by itself waits out `settle`. `false` on other systems.
pub fn job_scope_ended_by_memory(unit: &str, settle: std::time::Duration) -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::job_scope_ended_by_memory(unit, settle)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (unit, settle);
        false
    }
}

/// The variables [`own_scope_env`] hands on (t-11894): a start whose own environment already sets one of them reaches the user's service
/// manager, if at all, its own way, which the node's check of the scopes does not tell. Empty where there are no such scopes.
pub const OWN_SCOPE_VARIABLES: &[&str] = if cfg!(target_os = "linux") {
    &["XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"]
} else {
    &[]
};

/// t-11732: what a program started through [`in_own_scope`] needs of the node's own environment to reach the user's service manager
/// (Linux: `XDG_RUNTIME_DIR` and `DBUS_SESSION_BUS_ADDRESS`, those the node has), for a start that does not inherit the node's
/// environment (an adapter's clean one). Neither is a secret: they name the user's own runtime folder and session bus, which any
/// process of the user reaches at their usual paths. Empty where there are no such scopes.
pub fn own_scope_env() -> Vec<(String, String)> {
    #[cfg(target_os = "linux")]
    {
        linux::own_scope_env()
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

/// Starts checking, off the caller's thread, whether [`in_own_scope`] can give agents scopes of their own here, so the first agent a
/// node starts already gets one. Nothing where there are no such scopes.
pub fn prepare_own_scopes() {
    #[cfg(target_os = "linux")]
    linux::prepare_own_scopes();
}

/// Stops the agents' own scopes ([`in_own_scope`]) and jobs' ([`confined_job_scope`]) that nothing runs in any more but the system still
/// keeps (a program that ended in the moment its scope was made). Never one something runs in; off the caller's thread; nothing where there are no such scopes.
pub fn collect_empty_scopes() {
    #[cfg(target_os = "linux")]
    linux::collect_empty_scopes();
}

/// ADR-0151: whether a confined agent gets a user and mount namespace of its own (a private `/dev/shm`, its own terminal space) on this
/// machine, and if not, why. Where it does not, confined agents start as before (never refused for it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamespaceSupport {
    Yes,
    /// Ubuntu 24.04 and later: unprivileged user namespaces only under an AppArmor profile that allows them
    /// (`sudo agora confinement enable-namespaces`).
    UsernsRestricted,
    /// `kernel.unprivileged_userns_clone = 0`.
    UsernsDisabled,
    /// `user.max_user_namespaces` is 0, or the limit is reached.
    MaxUserNamespaces,
    /// The namespace was made but a mount in it was refused.
    MountRefused,
    /// Anything else, and every system other than Linux.
    Unavailable,
}

impl NamespaceSupport {
    /// A stable code (for `agora doctor` and logs; the words live in the locales).
    pub fn code(self) -> &'static str {
        match self {
            Self::Yes => "yes",
            Self::UsernsRestricted => "userns_restricted",
            Self::UsernsDisabled => "userns_disabled",
            Self::MaxUserNamespaces => "max_user_namespaces",
            Self::MountRefused => "mount_refused",
            Self::Unavailable => "unavailable",
        }
    }
}

/// Why `confinement enable-namespaces` or `disable-namespaces` did not do it (ADR-0151 decision 4); stable tokens for the locales.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileRefusal {
    /// It runs only as root (`sudo`); it never asks for a password itself.
    NotRoot,
    /// Not Linux.
    NotLinux,
    /// No AppArmor here (no `/etc/apparmor.d`, no `apparmor_parser`, or no profile language with the `userns` rule).
    NoAppArmor,
    /// The program's path cannot be written into a profile as it is.
    BadProgram,
    /// The program, or a folder above it, is not root's or can be written by others than root: anyone who can write it could put any
    /// program there and get user namespaces, which is what Ubuntu's restriction prevents. Only a root-owned install gets the profile.
    ProgramWritable,
    /// `/etc/apparmor.d/<name>` is there and is not the profile this command writes (F2427): it may be one someone wrote to confine the
    /// program, which this would replace with an unconfined one, so it is left as it is for the person to look at.
    ProfileExists,
    /// The profile could not be written or removed.
    Write(std::io::ErrorKind),
    /// `apparmor_parser` refused it (its exit code).
    Parser(Option<i32>),
}

impl ProfileRefusal {
    pub fn token(self) -> &'static str {
        match self {
            Self::NotRoot => "not_root",
            Self::NotLinux => "not_linux",
            Self::NoAppArmor => "no_apparmor",
            Self::BadProgram => "bad_program",
            Self::ProgramWritable => "program_writable",
            Self::ProfileExists => "profile_exists",
            Self::Write(_) => "write_failed",
            Self::Parser(_) => "parser_failed",
        }
    }
}

/// ADR-0151 decision 4 (Ubuntu): writes and loads the AppArmor profile `/etc/apparmor.d/<name>` that lets `program`, and only it, make
/// user namespaces (the `userns` rule, nothing confined). As root only; it never runs `sudo` itself. The file it wrote.
pub fn enable_agent_namespaces(
    name: &str,
    program: &std::path::Path,
) -> Result<std::path::PathBuf, ProfileRefusal> {
    #[cfg(target_os = "linux")]
    {
        linux::enable_agent_namespaces(name, program)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (name, program);
        Err(ProfileRefusal::NotLinux)
    }
}

/// Unloads and removes the profile [`enable_agent_namespaces`] wrote (only a file of that shape); `false` when there was none. As root
/// only.
pub fn disable_agent_namespaces(name: &str) -> Result<bool, ProfileRefusal> {
    #[cfg(target_os = "linux")]
    {
        linux::disable_agent_namespaces(name)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = name;
        Err(ProfileRefusal::NotLinux)
    }
}

/// Whether `program` is a root-owned install: its path is its own real path (no link in it), and it and every folder above it up to `/`
/// belong to root and cannot be written by its group or anyone else. Only such a program gets the profile of [`enable_agent_namespaces`].
pub fn root_owned_program(program: &std::path::Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::root_owned_program(program)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = program;
        false
    }
}

/// The program the profile [`enable_agent_namespaces`] wrote names, when there is one: `agora doctor` says to run the step again
/// when it names another program than the one running (an update moved it).
pub fn namespaces_profile_program(name: &str) -> Option<std::path::PathBuf> {
    #[cfg(target_os = "linux")]
    {
        linux::namespaces_profile_program(name)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = name;
        None
    }
}

/// [`namespaces_profile_program`] read from `dir` instead of the system's profile folder (t-5157: tests use a temporary one).
pub fn namespaces_profile_program_in(
    dir: &std::path::Path,
    name: &str,
) -> Option<std::path::PathBuf> {
    #[cfg(target_os = "linux")]
    {
        linux::profile_program_in(dir, name)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (dir, name);
        None
    }
}

/// The text of the profile [`enable_agent_namespaces`] writes for `program` under `name` (t-5157: tests write one in a temporary
/// folder); `None` where there is no such profile (not Linux) or for a program it refuses.
pub fn namespaces_profile_text(name: &str, program: &std::path::Path) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        linux::namespaces_profile(name, program)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (name, program);
        None
    }
}

/// ADR-0048 Amendment F: the Agora desktop app installed on this machine, as `agora --ui desktop` finds it ([`find_desktop_app`]):
/// the program to start (on macOS, the `.app` bundle).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopApp {
    pub path: PathBuf,
}

/// The installed desktop app, if there is one. Windows: the per-user install (`%LOCALAPPDATA%\Agora`), then one for every user
/// (`%ProgramFiles%\Agora`), a program with a version resource only (the command-line program has none). macOS: `Agora.app` in `/Applications`, then in `~/Applications`. Linux: the AppImage
/// in `~/.local/bin` or `~/Applications`, then the program of a `.desktop` entry named for the app. Nothing is installed or downloaded.
pub fn find_desktop_app() -> Option<DesktopApp> {
    #[cfg(target_os = "linux")]
    let found = linux::find_desktop_app(&linux::DesktopAppPlaces::from_env());
    #[cfg(target_os = "macos")]
    let found = macos::find_desktop_app(std::env::var_os("HOME").map(PathBuf::from));
    #[cfg(windows)]
    let found = windows::find_desktop_app(
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
        std::env::var_os("ProgramFiles").map(PathBuf::from),
    );
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    let found: Option<PathBuf> = None;
    found.map(|path| DesktopApp { path })
}

/// The installed desktop app's version, where this system can read it (t-4396): on macOS its bundle's `CFBundleShortVersionString`; on
/// Linux the version in a Tauri-named AppImage's name, or the one dpkg records for the `.deb` that installed the program; on Windows the
/// program's product version (its `VS_FIXEDFILEINFO`, [`fixed_file_version`]); nothing when it cannot be read.
pub fn desktop_app_version(app: &DesktopApp) -> Option<String> {
    #[cfg(target_os = "macos")]
    let version = macos::desktop_app_version(&app.path);
    #[cfg(target_os = "linux")]
    let version = linux::desktop_app_version(&app.path, std::path::Path::new("/var/lib/dpkg"));
    #[cfg(windows)]
    let version = windows::desktop_app_version(&app.path);
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    let version = {
        let _ = app;
        None
    };
    version
}

/// A Windows program's product version as a release names it, from its `VS_FIXEDFILEINFO` (t-4396): the signature must be the
/// structure's own (`0xFEEF04BD`), and the four 16-bit parts `major.minor.patch.build` must end in a zero build, as Tauri writes a
/// release's `X.Y.Z` (`0.3.61` → `0.3.61.0`). `None` on anything else, so `agora update` words its link "if it is older than" as before.
/// Pure, so it is tested on every system; `windows.rs` reads the structure.
// Called by windows.rs only; elsewhere its test is its one user.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn fixed_file_version(
    signature: u32,
    version_ms: u32,
    version_ls: u32,
) -> Option<String> {
    if signature != 0xFEEF_04BD || version_ls & 0xFFFF != 0 || (version_ms == 0 && version_ls == 0)
    {
        return None;
    }
    Some(format!(
        "{}.{}.{}",
        version_ms >> 16,
        version_ms & 0xFFFF,
        version_ls >> 16
    ))
}

#[cfg(test)]
mod fixed_file_version_tests {
    use super::fixed_file_version;

    #[test]
    fn a_programs_product_version_is_read_as_x_y_z_only_when_it_is_plain() {
        const SIG: u32 = 0xFEEF_04BD;
        // 0.3.61.0, as Tauri writes 0.3.61.
        assert_eq!(
            fixed_file_version(SIG, 3, 61 << 16).as_deref(),
            Some("0.3.61")
        );
        assert_eq!(
            fixed_file_version(SIG, (1 << 16) | 2, 3 << 16).as_deref(),
            Some("1.2.3")
        );
        assert_eq!(
            fixed_file_version(SIG, 0xFFFF_FFFF, 0xFFFF_0000).as_deref(),
            Some("65535.65535.65535")
        );
        // A build part is not a release's: nothing.
        assert_eq!(fixed_file_version(SIG, 3, (61 << 16) | 7), None);
        // Not the structure's signature, or no version at all: nothing.
        assert_eq!(fixed_file_version(0, 3, 61 << 16), None);
        assert_eq!(fixed_file_version(SIG, 0, 0), None);
    }
}

/// Starts `app` with `args` on its command line and does not wait for it: the app runs on after `agora` ends. On macOS through
/// `open -a <bundle> --args …` (an app already running is brought forward and keeps its hub; the arguments reach a new one only),
/// elsewhere the program itself, its output going nowhere.
pub fn start_desktop_app(app: &DesktopApp, args: &[std::ffi::OsString]) -> io::Result<()> {
    use std::process::{Command, Stdio};
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("/usr/bin/open");
        c.arg("-a").arg(&app.path).arg("--args");
        c
    };
    #[cfg(not(target_os = "macos"))]
    let mut cmd = Command::new(&app.path);
    let mut child = cmd
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Reaped from a thread, so no ended child is left behind while `agora` still runs.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

static AGENT_NAMESPACES: std::sync::OnceLock<NamespaceSupport> = std::sync::OnceLock::new();

/// Probes [`NamespaceSupport`] once for this process and keeps the answer: the node calls it at start, before any agent starts, and
/// `agora doctor` to say which applies. Later calls return the kept answer.
pub fn prepare_agent_namespaces() -> NamespaceSupport {
    *AGENT_NAMESPACES.get_or_init(probe_agent_namespaces)
}

/// The answer [`prepare_agent_namespaces`] kept, or [`NamespaceSupport::Unavailable`] when it was never called: a start never probes
/// (it runs under the supervisor's lock), so a process that did not prepare starts its confined agents as before.
pub fn agent_namespaces() -> NamespaceSupport {
    AGENT_NAMESPACES
        .get()
        .copied()
        .unwrap_or(NamespaceSupport::Unavailable)
}

/// Probes [`NamespaceSupport`] now: on Linux a child forked for the purpose tries what a confined agent's start would do and reports
/// back; this process never enters a namespace. Not kept (see [`prepare_agent_namespaces`]).
pub fn probe_agent_namespaces() -> NamespaceSupport {
    #[cfg(target_os = "linux")]
    {
        linux::probe_agent_namespaces()
    }
    #[cfg(not(target_os = "linux"))]
    {
        NamespaceSupport::Unavailable
    }
}

/// Whether an agent started now gets a scope of its own ([`in_own_scope`]); `false` while that is being checked.
pub fn own_scopes() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::own_scopes()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Whether a process started now with [`spawn_detached`], in [`in_own_scope`], outlives a stop of the login service this process may run
/// under (ADR-0086 Amendment E, t-3558 S6b: the automatic takeover stops the standby that starts it). Linux: when this process is in no
/// systemd service of its own (a stop ends every process of the service's cgroup, and a new session does not leave it), or when the
/// scopes work (proven on blackview, 2026-12-10: a scoped child of a stopped `KillMode=control-group` user unit runs on in its own
/// scope; a plain one ends with it). macOS: a stop of a launchd job ends its process group, which a new session leaves (proven on the
/// mac, 2026-12-10, macOS 27.2: after `launchctl remove`, a setsid child of the job runs on, a plain one ends with it). Windows: no
/// (a task ends its job, and Windows never takes over automatically).
pub fn detached_outlives_service() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::detached_outlives_service()
    }
    #[cfg(target_os = "macos")]
    {
        true
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        false
    }
}

/// t-11854: whether [`in_own_scope`] can give agents scopes of their own here now, checked at once and waited for (at most about two
/// seconds), not the answer kept from the last check; the answer is kept for the next starts too. For a start's failure path only,
/// where waiting is fine: never call it under a lock others wait on. `false` where there are no such scopes.
pub fn own_scopes_now() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::own_scopes_now()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// An agent started in its own scope ended at once, which may mean the scopes stopped working (the user manager went away): checks
/// again, off the caller's thread; agents keep getting scopes until the check says no. `true` when this call started a check.
pub fn recheck_own_scopes() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::recheck_own_scopes()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Whether that check still runs: an agent that ended at once in its own scope is started again only after its answer.
pub fn own_scopes_checked_again() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::own_scopes_checked_again()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// A confined job's scope could not be made ([`scope_not_made`]): as [`recheck_own_scopes`], for [`confined_job_scopes`].
pub fn recheck_confined_job_scopes() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::recheck_job_scopes()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Whether a process named `name` is still [`in_own_scope`]'s helper, which becomes the agent's own program a moment later (it runs it in
/// place): a process identity read in that moment is not the agent's yet, and is read again (`systemd-run` on Linux; never elsewhere).
pub fn is_scope_helper(name: &str) -> bool {
    cfg!(target_os = "linux") && name == "systemd-run"
}

/// A fresh identity for one agent that is about to be confined (ADR-0050 Amendment B on Windows: a random SID, used both for its
/// process and its mesh endpoint), or `None` where agents are not confined that way or confinement is off. Make it before the
/// agent's endpoint, and pass it to [`local_listen_agent`] and [`PtyConfig::identity`].
pub fn new_agent_identity() -> Option<String> {
    #[cfg(windows)]
    if winconfine::enabled() {
        return winconfine::random_sid_string().ok();
    }
    None
}

/// Like [`local_listen`], for one agent's own channel (its mesh endpoint). With an `identity` from [`new_agent_identity`] (Windows,
/// ADR-0050 Amendment B), the confined agent holding exactly that identity may connect too, and no other confined agent can: the
/// mesh binds an agent's identity to the connection it comes in on. Without one, or on other systems, the same as [`local_listen`].
pub fn local_listen_agent(
    path: &std::path::Path,
    identity: Option<&str>,
) -> io::Result<LocalListener> {
    #[cfg(unix)]
    {
        let _ = identity;
        unix::local_listen(path)
    }
    #[cfg(windows)]
    {
        Ok(LocalListener {
            inner: windows::listen_agent(path, identity)?,
        })
    }
}

/// The system name of the endpoint [`local_listen`] serves for `path` (`\\.\pipe\...` on Windows), for tests and diagnostics; `None`
/// where the endpoint is the path itself (Unix sockets).
pub fn local_endpoint_name(path: &std::path::Path) -> Option<String> {
    #[cfg(windows)]
    {
        Some(windows::pipe_name_text(path))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

/// Renames `from` to `to` only when nothing has the name `to` (a file, a folder, or a link, which is never followed): never replaces.
/// `AlreadyExists` when the name is taken; `Unsupported` where the system or the file system cannot (the caller falls back). Linux
/// `renameat2(RENAME_NOREPLACE)`, macOS `renamex_np(RENAME_EXCL)`, Windows `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`. For a
/// file written whole beside its place and moved there in one step, never with two names (#1150).
pub fn rename_no_replace(from: &std::path::Path, to: &std::path::Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        linux::rename_no_replace(from, to)
    }
    #[cfg(target_os = "macos")]
    {
        macos::rename_no_replace(from, to)
    }
    #[cfg(windows)]
    {
        windows::rename_no_replace(from, to)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = (from, to);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// Whether something in the folder `dir`, or the folder itself, is in use in a way that keeps it from being removed whole (t-19520): on
/// Windows a file in it open in any program (with delete sharing too) or a program's working folder in it. Asked by renaming the folder to
/// the name it has, which Windows refuses then, as it refuses one that may not be renamed here; nothing is changed by the question. `false`
/// on other systems, where a file in use can be removed. True only for that moment.
///
/// On a network share Windows accepts that name whatever is open below (tried on a share of this machine): `false` there.
///
/// Ask once, right before a removal, never in a loop: a program that starts in `dir` in the very moment of a question runs as it should,
/// but without holding its folder, and no later question sees it (measured). Agents are kept from starting in a workspace that is being
/// removed (the clean-up's claim), so that is only a person's own shell or editor.
pub fn folder_in_use(dir: &std::path::Path) -> bool {
    #[cfg(windows)]
    {
        windows::folder_in_use(dir)
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        false
    }
}

/// ADR-0136: the whole machine's CPU time counters (since boot; two readings give the busy share between them) and memory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MachineStats {
    /// Logical CPUs.
    pub cpu_count: u32,
    /// CPU time spent busy and in all, in the system's ticks, summed over every CPU.
    pub cpu_busy_ticks: u64,
    pub cpu_total_ticks: u64,
    pub memory_total_bytes: u64,
    /// What the system can give without swapping.
    pub memory_available_bytes: u64,
}

/// ADR-0197: what an agent's own scope holds on Linux (its cgroup): CPU time in microseconds, memory now and at most (0 where the system
/// keeps no peak), and every process in it, including those that left the agent's process tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeUsage {
    /// The scope's unit name (`agora-agent-7-….scope`), for the caller to tell its agent's own scope from one it only runs inside.
    pub unit: String,
    pub cpu_usec: u64,
    pub memory_bytes: u64,
    pub memory_peak_bytes: u64,
    pub pids: Vec<u32>,
}

/// ADR-0197: [`ScopeUsage`] of the agent scope process `pid` runs in, read in a few small files whatever its number of processes.
/// `None` where `pid` is in no agent scope (Linux without a user manager, an older start) and on every other system, whose callers
/// sum the agent's process tree instead.
pub fn agent_scope_usage(pid: u32) -> Option<ScopeUsage> {
    #[cfg(target_os = "linux")]
    {
        linux::agent_scope_usage(pid)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        None
    }
}

/// t-19502: whether process `pid` stands in the scope `unit` or in a group below it, by the system's own word for that one process:
/// the scope's list leaves out one that started since, one in a group below and one that ended and was not collected yet. `None` where the process is
/// gone or the system has no such groups.
pub fn stands_in_scope(pid: u32, unit: &str) -> Option<bool> {
    #[cfg(target_os = "linux")]
    {
        linux::stands_in_scope(pid, unit)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (pid, unit);
        None
    }
}

/// t-19502: [`stands_in_scope`] for the process that started `pid` (its parent now). `None` also where that parent cannot be told.
pub fn starter_stands_in_scope(pid: u32, unit: &str) -> Option<bool> {
    #[cfg(target_os = "linux")]
    {
        linux::stands_in_scope(linux::parent(pid)?, unit)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (pid, unit);
        None
    }
}

/// t-11702: an agent's own scope on Linux, as [`agent_scope_named`] found it: its cgroup folder and its unit name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentScope {
    pub dir: std::path::PathBuf,
    pub unit: String,
}

/// t-11702: the scope process `pid` runs in when it is the one a node named for `agent` under this user's own manager; read before the
/// agent's stop, while its process lives. `None` on other systems (Windows ends an agent's whole job; macOS has no scope) and for any
/// other scope.
pub fn agent_scope_named(pid: u32, agent: &str) -> Option<AgentScope> {
    #[cfg(target_os = "linux")]
    {
        linux::agent_scope_named(pid, agent)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (pid, agent);
        None
    }
}

/// t-19510: whether no process that lives in `scope` is older than `pid`, which stands in it. An agent is the oldest in a scope of its own:
/// the helper that made the scope became the agent, and all else in it was started after. One that stands in the scope of an agent around
/// it is not, whoever started it and whether that one still lives. `None` where it cannot be told, and on other systems.
pub fn oldest_in_scope(pid: u32, scope: &AgentScope) -> Option<bool> {
    #[cfg(target_os = "linux")]
    {
        linux::oldest_in_scope(pid, scope)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (pid, scope);
        None
    }
}

/// t-11702: after an agent's stop, what is left in its own scope (helpers that left its process group) gets `grace` to end by itself and
/// is then ended; returns how many processes were left. 0 on other systems.
pub fn end_agent_scope(scope: &AgentScope, grace: std::time::Duration) -> usize {
    #[cfg(target_os = "linux")]
    {
        linux::end_agent_scope(scope, grace)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (scope, grace);
        0
    }
}

/// ADR-0197 (`machine_load`): the system's 1-minute load average, where it keeps one (Linux's `/proc/loadavg`); `None` elsewhere, and
/// where it cannot be read.
pub fn load_average_1m() -> Option<f64> {
    #[cfg(target_os = "linux")]
    {
        linux::load_average_1m()
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// ADR-0136: the machine's CPU counters and memory. `Unsupported` where this platform has no reader.
pub fn machine_stats() -> io::Result<MachineStats> {
    #[cfg(target_os = "linux")]
    {
        linux::machine_stats()
    }
    #[cfg(target_os = "macos")]
    {
        macos::machine_stats()
    }
    #[cfg(windows)]
    {
        windows::machine_stats()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// ADR-0136: one local file system that holds data.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiskSpace {
    /// Where it is mounted (or the drive), as the system names it.
    pub mount: String,
    pub total_bytes: u64,
    /// What this user may still use.
    pub free_bytes: u64,
    /// The indexes of the `marks` given to [`disks`] that lie on it.
    pub holds: Vec<usize>,
}

/// ADR-0136: the machine's local file systems that hold data (no pseudo, memory or network file systems), one per device, at most 8:
/// the root first, then those holding one of `marks`, then the rest by mount point. Each says which `marks` lie on it.
/// `Unsupported` where this platform has no reader yet.
pub fn disks(marks: &[&std::path::Path]) -> io::Result<Vec<DiskSpace>> {
    #[cfg(target_os = "linux")]
    {
        linux::disks(marks)
    }
    #[cfg(target_os = "macos")]
    {
        macos::disks(marks)
    }
    #[cfg(windows)]
    {
        windows::disks(marks)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = marks;
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// The bytes free for this user on the file system that holds `path` (ADR-0064: the node refuses to make a worktree when too little is
/// left). Unix `statvfs` (`f_bavail`, the blocks an unprivileged user may still use, times `f_frsize`), Windows `GetDiskFreeSpaceExW`
/// (the caller's quota included). `path` must exist.
pub fn free_space(path: &std::path::Path) -> io::Result<u64> {
    #[cfg(unix)]
    {
        unix::free_space(path)
    }
    #[cfg(windows)]
    {
        windows::free_space(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// Puts a freshly downloaded program in place of the one at `target` (which may be running): the new file is made executable and
/// renamed over it. Windows cannot replace a running program, so the old one is moved aside to `<target>.old` first; when that name is
/// still taken by a program an earlier update moved aside and that still runs (a node not restarted since), to `<target>.old-<pid>`.
pub fn replace_executable(new: &std::path::Path, target: &std::path::Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(new, std::fs::Permissions::from_mode(0o755))?;
        std::fs::rename(new, target)
    }
    #[cfg(not(unix))]
    {
        let aside = |suffix: &str| {
            let mut old = target.as_os_str().to_owned();
            old.push(suffix);
            std::path::PathBuf::from(old)
        };
        let mut old = aside(".old");
        if std::fs::remove_file(&old).is_err() && old.exists() {
            // The program an earlier update moved aside still runs (or a virus scanner still holds a file it just saw): take the first
            // free name instead, never one that is still held (renaming over a held file fails with a sharing violation).
            let pid = std::process::id();
            old = (0..100)
                .map(|n| aside(&format!(".old-{pid}-{n}")))
                .find(|p| std::fs::remove_file(p).is_ok() || !p.exists())
                .ok_or_else(|| io::Error::from(io::ErrorKind::AlreadyExists))?;
        }
        // A file just written or renamed is often held for a moment by a virus scanner or the search indexer (a sharing violation,
        // error 32): wait for it briefly instead of failing the update.
        let rename = |from: &std::path::Path, to: &std::path::Path| {
            let mut tries = 0;
            loop {
                match std::fs::rename(from, to) {
                    Err(e) if e.raw_os_error() == Some(32) && tries < 40 => {
                        tries += 1;
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                    r => return r,
                }
            }
        };
        rename(target, &old)?;
        rename(new, target).inspect_err(|_| {
            let _ = rename(&old, target);
        })
    }
}

/// F2451: copies the file `src` to `dst`, which must not exist (neither a file nor a link: a new file only), so that this process
/// never holds a descriptor open for writing on `dst`. Any thread of this process that forks while a file is open for writing gives the
/// child a copy of that descriptor until the child execs, and a program that is open for writing anywhere cannot be run ("text file
/// busy"); a program written here and then run (an agent install's verify, a kind started right after it) failed that way under load.
/// On Unix the copy is made by a child process (`cp`, found by absolute path, with an empty environment; on Linux, where there is no `cp` (NixOS),
/// this program's own image run as `agora copy-step`, [`copy_step`]), whose descriptor ends with it;
/// on Windows, which has no such failure, it is made here. `dst` is checked to be a plain file afterwards.
///
/// **A failed copy removes `dst`** (the parent does, after the child failed), as it did with `cp`: so a caller names a fresh temporary
/// file, never one that matters. A `dst` that is there before the call is refused at once as `AlreadyExists` and left as it was (the
/// child is not even started); the one case where a file that was not this call's is removed is a file made at `dst` by someone else in
/// the moment between that check and the child's `O_EXCL` refusal, which no caller's temporary name meets.
pub fn copy_to_new_file_in_child(src: &std::path::Path, dst: &std::path::Path) -> io::Result<()> {
    if std::fs::symlink_metadata(dst).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    #[cfg(unix)]
    {
        unix::copy_in_child(src, dst)?;
    }
    #[cfg(windows)]
    {
        windows::copy_to_new_file(src, dst)?;
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = src;
        return Err(io::ErrorKind::Unsupported.into());
    }
    if !std::fs::symlink_metadata(dst)?.file_type().is_file() {
        let _ = std::fs::remove_file(dst);
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not a plain file",
        ));
    }
    Ok(())
}

/// The agora binary's first argument that makes it the copy step (`agora copy-step -- SRC DST`), run by [`copy_to_new_file_in_child`] on a
/// system with no `cp` (NixOS), never typed by a person.
pub const COPY_STEP_ARG: &str = "copy-step";

/// The exit code the agora binary gives as `copy-step` where there is no such step (not on Unix): the copy then reports that there is
/// no copier, as when there was no `cp`. A program that is not the agora binary does not know the argument and fails in its own way,
/// which the copy reports as a failed copy.
pub const COPY_STEP_UNSUPPORTED: u8 = 125;

/// `agora copy-step -- SRC DST`, called first thing in the agora binary's `main`: copies `SRC` to the new file `DST` (an existing file
/// or link is never written through), prints nothing, and ends with 0 or 1. Not on Windows, which makes the copy in its own process.
pub fn copy_step(args: &[std::ffi::OsString]) -> std::process::ExitCode {
    #[cfg(unix)]
    {
        // `copy-step -- SRC DST`: exactly these, so a stray argument is refused, never copied.
        if let [dashes, src, dst] = args {
            if dashes == "--" {
                return match unix::copy_step(std::path::Path::new(src), std::path::Path::new(dst)) {
                    Ok(()) => std::process::ExitCode::SUCCESS,
                    Err(_) => std::process::ExitCode::from(1),
                };
            }
        }
        std::process::ExitCode::from(2)
    }
    #[cfg(not(unix))]
    {
        let _ = args;
        std::process::ExitCode::from(COPY_STEP_UNSUPPORTED)
    }
}

/// Sets or clears the execute bits of an unpacked file (`agora adapter install`). Elsewhere than Unix a file runs by its name, so this does nothing.
pub fn set_executable(path: &std::path::Path, executable: bool) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if executable { 0o700 } else { 0o600 };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
    }
    #[cfg(not(unix))]
    {
        let _ = (path, executable);
        Ok(())
    }
}

/// True where a shell script with a `#!` line can be the program an agent entry names (tests of the agent installer use a script as
/// a fake agent and skip themselves elsewhere).
pub const SHELL_SCRIPTS_RUN: bool = cfg!(unix);

/// True where a file lock (`File::lock`, `File::try_lock`) keeps every other handle from reading or writing the locked file and a file
/// open through [`open_lock_private`] can be neither renamed nor removed (Windows: `LockFileEx` is mandatory and the file is not
/// shared for delete). Elsewhere a lock is advisory: the file can be read, renamed and removed while it is held.
pub const LOCK_FILES_MANDATORY: bool = cfg!(windows);

/// What a program's file name ends with here: `.exe` on Windows, nothing elsewhere.
pub const EXECUTABLE_SUFFIX: &str = if cfg!(windows) { ".exe" } else { "" };

/// The device name to pass to programs that take an output path when the output should be discarded.
pub const NULL_DEVICE: &str = {
    #[cfg(unix)]
    {
        unix::NULL_DEVICE
    }
    #[cfg(windows)]
    {
        windows::NULL_DEVICE
    }
};

/// The platform key of the signed agent list (`<os>-<arch>[-musl]`: `linux-x86_64`, `darwin-aarch64`, `windows-x86_64`,
/// `linux-aarch64-musl`), or `None` for a system the list has no keys for.
pub fn platform_key() -> Option<String> {
    let os = if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(windows) {
        "windows"
    } else {
        return None;
    };
    let arch = if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        return None;
    };
    let musl = if cfg!(target_env = "musl") {
        "-musl"
    } else {
        ""
    };
    Some(format!("{os}-{arch}{musl}"))
}

/// The number of the next temporary name this process takes beside a file it replaces.
static NEXT_TMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A temporary name no other write of this process uses at the same time. A process killed half-way leaves its name behind,
/// and a later process may get the same pid (a container's first process always does), so the caller clears that name first.
fn unique_tmp_suffix() -> String {
    let seq = NEXT_TMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!(".tmp-{}-{seq}", std::process::id())
}

/// The file a temporary name of [`write_private`] stands for and the pid of the process that made it: `<base>.tmp-<pid>-<seq>`, or
/// `<base>.tmp-<pid>` as earlier versions named it (digits only). Anything else is `None`, so a sweeper never takes a stranger's file.
pub fn split_temporary(name: &str) -> Option<(&str, u32)> {
    let (base, tail) = name.rsplit_once(".tmp-")?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let pid = match tail.split_once('-') {
        Some((pid, seq)) if digits(pid) && digits(seq) => pid,
        None if digits(tail) => tail,
        _ => return None,
    };
    Some((base, pid.parse().ok()?))
}

/// Puts a launcher for the program `real` at `link`, replacing what is there in one step, never by editing in place: a symbolic
/// link on Unix (pointing at `relative`, the path from the link's folder, so the folder can move), a copy of the program on Windows
/// (a symbolic link needs a privilege there). The new launcher is made beside `link` under a temporary name and renamed over it.
pub fn install_launcher(
    real: &std::path::Path,
    relative: &std::path::Path,
    link: &std::path::Path,
) -> io::Result<()> {
    let mut tmp = link.as_os_str().to_owned();
    tmp.push(unique_tmp_suffix());
    let tmp = PathBuf::from(tmp);
    let _ = std::fs::remove_file(&tmp);
    let made = {
        #[cfg(unix)]
        {
            let _ = real;
            std::os::unix::fs::symlink(relative, &tmp)
        }
        #[cfg(not(unix))]
        {
            let _ = relative;
            std::fs::copy(real, &tmp).map(|_| ())
        }
    };
    made.and_then(|()| std::fs::rename(&tmp, link))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
}

/// A `PATH` for a program started with an empty environment: the system's own program folders only (nothing of the user's).
pub fn safe_search_path() -> String {
    if cfg!(windows) {
        std::env::var("SystemRoot").map_or_else(|_| String::new(), |r| format!("{r}\\System32;{r}"))
    } else {
        "/usr/bin:/bin".to_string()
    }
}

/// Whether a process with this id exists (a lock file's owner). Only "no such process" (on Windows also: a process that has ended,
/// even while some handle keeps it queryable) says no; any other answer (access denied, a system that cannot tell) says yes, so a lock
/// is never broken on a guess.
pub fn process_exists(pid: u32) -> bool {
    #[cfg(unix)]
    {
        let Ok(p) = i32::try_from(pid) else {
            return true;
        };
        if p <= 0 {
            return true;
        }
        // SAFETY: signal 0 only checks that the process exists and may be signalled; nothing is sent.
        if unsafe { libc::kill(p, 0) } == 0 {
            return true;
        }
        // ESRCH is the one answer that means "no such process" (EPERM: it exists, owned by someone else). This is the same on every
        // Unix, unlike the name lookups, whose error for a dead pid differs (macOS leaves a stale errno).
        io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
    }
    #[cfg(windows)]
    {
        winproc::exists(pid)
    }
    #[cfg(not(any(unix, windows)))]
    {
        match process_name(pid) {
            Ok(_) => true,
            Err(e) => e.kind() != io::ErrorKind::NotFound,
        }
    }
}

/// Opens `path` for reading without waiting on it: on Unix with `O_NONBLOCK` (a FIFO or a device swapped in for a file would
/// otherwise block the open until a writer appears; regular files read as usual) and `O_NOCTTY`. Check what was opened on the handle
/// (`metadata().is_file()`, [`opened_path`]).
pub fn open_read(path: &std::path::Path) -> io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
            .open(path)
    }
    #[cfg(not(unix))]
    {
        std::fs::File::open(path)
    }
}

/// [`open_read`], but a link at the last component is opened as itself, never followed (Unix `O_NOFOLLOW`, which refuses it; Windows
/// `FILE_FLAG_OPEN_REPARSE_POINT`, whose handle is then not a regular file). For a file that must be the one a check just looked at:
/// check `metadata().is_file()` on the handle.
pub fn open_read_no_follow(path: &std::path::Path) -> io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY | libc::O_NOFOLLOW)
            .open(path)
    }
    #[cfg(windows)]
    {
        windows::open_read_no_follow(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        std::fs::File::open(path)
    }
}

/// [`open_read_no_follow`] for the file `rel` beneath the folder `dir`, with no link followed at any of `rel`'s components: on Unix
/// each folder of `rel` is opened from the one before it (`openat` with `O_DIRECTORY | O_NOFOLLOW`), so a folder swapped for a link
/// while this runs is refused as the file is, and the file itself is opened from its folder as [`open_read_no_follow`] opens it. On
/// Windows each folder and the file are opened from the folder before them by its handle (`NtOpenFile` with `FILE_OPEN_REPARSE_POINT`),
/// a reparse point (junction, symbolic link) is refused, and the folders are held, not shared for delete, until the file is open, so
/// none can be renamed meanwhile; a name with a stream (`f:s`) is refused. `dir` itself is opened as it is named (a link to it is
/// followed). `rel` must be one or more plain names (no root, `.` or `..`), else `InvalidInput`. For files in a folder the program
/// keeps (a hub's kept releases): check `metadata().is_file()` on the handle.
pub fn open_read_beneath_no_follow(
    dir: &std::path::Path,
    rel: &std::path::Path,
) -> io::Result<std::fs::File> {
    let mut names = Vec::new();
    for c in rel.components() {
        match c {
            std::path::Component::Normal(name) => names.push(name),
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        }
    }
    let Some((file, folders)) = names.split_last() else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    #[cfg(unix)]
    {
        unix::open_read_beneath_no_follow(dir, folders, file)
    }
    #[cfg(windows)]
    {
        windows::open_read_beneath_no_follow(dir, folders, file)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (folders, file);
        open_read_no_follow(&dir.join(rel))
    }
}

/// Read a previously private file only while its open handle still has the expected owner,
/// a single name and private access. Never repair permissions on an exposed key to reuse it.
pub fn read_private_file(path: &std::path::Path, max: u64) -> io::Result<Vec<u8>> {
    let file = open_read_no_follow(path)?;
    #[cfg(unix)]
    let private = unix::private_file(&file)?;
    #[cfg(windows)]
    let private = windows::private_file(&file)?;
    #[cfg(not(any(unix, windows)))]
    let private = false;
    if !private {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    read_bounded_file(file, max)
}

/// The contents of the regular file at `path`, at most `max` bytes, opened once with [`open_read_no_follow`]: a link at the last
/// component, a FIFO, a device or a folder there is refused (checked on the open handle, so a swap after a look at the path does not
/// matter), never waited on, and a file longer than `max` (a sparse file costs no disk) is refused without being read past `max`.
/// For small files another user or an agent may write, such as git's link files.
pub fn read_small_regular_file_no_follow(path: &std::path::Path, max: u64) -> io::Result<Vec<u8>> {
    read_bounded_file(open_read_no_follow(path)?, max)
}

/// Verify the `file` SSH signature of a staged Linux root update. All three paths must be
/// controlled by the updater for the duration of the check.
pub fn verify_root_release_signature(
    key: &std::path::Path,
    signature: &std::path::Path,
    program: &std::path::Path,
) -> io::Result<bool> {
    #[cfg(target_os = "linux")]
    return linux::verify_root_release_signature(key, signature, program);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (key, signature, program);
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Require a regular root-owned release pin under root-controlled ancestors.
pub fn require_root_update_pin(path: &std::path::Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    return linux::require_root_update_pin(path);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = path;
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// A Linux update inbox pinned to its directory inode. Opening also checks the fixed root-owned parent.
pub struct RootUpdateInbox(std::fs::File);

impl RootUpdateInbox {
    pub fn open(path: &std::path::Path) -> io::Result<Self> {
        #[cfg(target_os = "linux")]
        return linux::open_user_root_update_inbox(path).map(Self);
        #[cfg(not(target_os = "linux"))]
        {
            let _ = path;
            Err(io::ErrorKind::Unsupported.into())
        }
    }

    /// Whether a submission the updater claimed still waits here: until it goes, every publish is refused as busy.
    pub fn submission_waiting(&self) -> io::Result<bool> {
        #[cfg(target_os = "linux")]
        return linux::root_update_submission_waiting(&self.0);
        #[cfg(not(target_os = "linux"))]
        {
            let _ = &self.0;
            Err(io::ErrorKind::Unsupported.into())
        }
    }

    /// Whether a published release lies here that the updater has not claimed yet: its watcher takes it within a moment, or, when the
    /// watcher is dead, nothing does (F519250).
    pub fn release_unclaimed(&self) -> io::Result<bool> {
        #[cfg(target_os = "linux")]
        return linux::root_update_release_unclaimed(&self.0);
        #[cfg(not(target_os = "linux"))]
        {
            let _ = &self.0;
            Err(io::ErrorKind::Unsupported.into())
        }
    }

    /// Publish this release after all its files have been verified or retained for root verification.
    pub fn publish(self, source: &std::path::Path, assets: &[(String, u64)]) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        return linux::publish_root_update_assets(&self.0, source, assets);
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (&self.0, source, assets);
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

/// Check whether the installed Linux updater watcher can receive a new submission.
pub fn root_update_watcher_active() -> bool {
    #[cfg(target_os = "linux")]
    return linux::root_update_watcher_active();
    #[cfg(not(target_os = "linux"))]
    false
}

/// `TimeoutStartSec` of the root updater's apply unit (ADR-0151 Amendment B): systemd stops a run that takes longer.
pub const ROOT_UPDATE_APPLY_TIMEOUT_SECS: u64 = 90;

/// Read the fixed small status file through its protected parent, without following a link, with the time it was written.
pub fn read_root_update_status(
    path: &std::path::Path,
    max: u64,
) -> io::Result<(Vec<u8>, std::time::SystemTime)> {
    #[cfg(target_os = "linux")]
    return linux::read_root_update_status(path, max);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (path, max);
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Publish a root-owned status record for the local node. The caller serializes root updates.
pub fn write_root_update_status(path: &std::path::Path, bytes: &[u8]) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    return linux::write_root_update_status(path, bytes);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (path, bytes);
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// A locked Linux root update directory. The private stage and installed program share the
/// destination filesystem. The inbox is the only directory writable by the service account.
pub struct RootUpdateFiles {
    staging: std::path::PathBuf,
    destination: std::path::PathBuf,
    inbox: std::fs::File,
    submitter: u32,
    stage_lock: std::fs::File,
}

impl RootUpdateFiles {
    /// `destination` and `inbox` come from administrator setup. The helper uses only its
    /// fixed installed-program path and cannot take either path from an update submission.
    pub fn open(
        destination: &std::path::Path,
        inbox: &std::path::Path,
        submitter: u32,
    ) -> io::Result<Self> {
        #[cfg(target_os = "linux")]
        return linux::open_root_update_files(destination, inbox, submitter);
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (destination, inbox, submitter);
            Err(io::ErrorKind::Unsupported.into())
        }
    }

    pub fn staging(&self) -> &std::path::Path {
        &self.staging
    }

    pub fn destination(&self) -> &std::path::Path {
        &self.destination
    }

    /// Copy one fixed asset from its open inbox inode to the private stage, at most `max` bytes.
    pub fn copy_asset(&self, name: &str, max: u64) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        return linux::copy_root_update_asset(self, self.staging(), name, max);
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (&self.inbox, &self.stage_lock, self.submitter, name, max);
            Err(io::ErrorKind::Unsupported.into())
        }
    }

    /// Copy an asset into a private preview folder below the locked stage.
    pub fn copy_asset_for_preview(
        &self,
        preview: &std::path::Path,
        name: &str,
        max: u64,
    ) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        return linux::copy_root_update_asset(self, preview, name, max);
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (preview, name, max);
            Err(io::ErrorKind::Unsupported.into())
        }
    }

    /// Copy an administrator-selected baseline into the stage or private scratch.
    pub fn copy_baseline(
        &self,
        source: &std::path::Path,
        scratch: &std::path::Path,
        assets: &[(String, u64)],
    ) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        return linux::copy_root_update_baseline(self, source, scratch, assets);
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (source, scratch, assets);
            Err(io::ErrorKind::Unsupported.into())
        }
    }

    /// Claim the fixed nonprivileged marker before reading the submission. A claimed marker can
    /// be retried after interruption without consuming a newer marker.
    pub fn claim_submission(&self) -> io::Result<bool> {
        #[cfg(target_os = "linux")]
        return linux::claim_root_update_submission(self);
        #[cfg(not(target_os = "linux"))]
        Err(io::ErrorKind::Unsupported.into())
    }

    /// Remove only the marker claimed by this service, leaving any newer notification in place.
    pub fn finish_submission(&self) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        return linux::finish_root_update_submission(self);
        #[cfg(not(target_os = "linux"))]
        Err(io::ErrorKind::Unsupported.into())
    }

    /// Replace the installed program with an already verified asset in this locked stage.
    /// The caller records the pending transaction durably before calling this method.
    pub fn install_verified_asset(&self, name: &str) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        return linux::install_root_update_asset(self, name);
        #[cfg(not(target_os = "linux"))]
        {
            let _ = name;
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

/// Create the root-owned work directories and the one account's submission inbox.
pub fn prepare_root_update(
    destination: &std::path::Path,
    inbox: &std::path::Path,
    uid: u32,
) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    return linux::prepare_root_update(destination, inbox, uid);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (destination, inbox, uid);
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Install the fixed Linux root updater units, then register the watcher with systemd.
pub fn enable_root_update_units(uid: u32) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    return linux::enable_root_update_units(uid);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = uid;
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Hand the restart to the fixed service that runs as the configured login user.
pub fn restart_root_updated_services() -> io::Result<()> {
    #[cfg(target_os = "linux")]
    return linux::restart_root_updated_services();
    #[cfg(not(target_os = "linux"))]
    Err(io::ErrorKind::Unsupported.into())
}

fn read_bounded_file(file: std::fs::File, max: u64) -> io::Result<Vec<u8>> {
    use std::io::Read;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    if meta.len() > max {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "file too long"));
    }
    let mut out = Vec::new();
    // Grown since the look at its length: one byte past `max` says so.
    file.take(max.saturating_add(1)).read_to_end(&mut out)?;
    if out.len() as u64 > max {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "file too long"));
    }
    Ok(out)
}

/// Whether a file could have been changed by someone other than this user (ADR-0087 item 3): on Unix it belongs to another user or is
/// writable by its group or by everyone. Elsewhere `false`: the Windows install folder is protected by its owner-only ACL.
pub fn others_can_write(meta: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // SAFETY: plain call, no arguments.
        let me = unsafe { libc::geteuid() };
        meta.uid() != me || meta.permissions().mode() & 0o022 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        false
    }
}

/// Whether the Unix mode lets a file's group or other users read it. The check is unavailable on other platforms.
pub fn others_can_read(meta: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        unix::others_can_read(meta)
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        false
    }
}

/// Whether a file's owner may run it, as git records it (`100755`): the owner's execute bit on Unix; elsewhere never.
pub fn is_executable(meta: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o100 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        false
    }
}

/// ADR-0069 Amendment B: diagnostic locations, expressed as fixed display names. They are never added to the launch PATH.
pub fn common_program_folders() -> &'static [&'static str] {
    #[cfg(target_os = "linux")]
    {
        linux::COMMON_PROGRAM_FOLDERS
    }
    #[cfg(target_os = "macos")]
    {
        macos::COMMON_PROGRAM_FOLDERS
    }
    #[cfg(windows)]
    {
        windows::COMMON_PROGRAM_FOLDERS
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        &[]
    }
}

/// Does this exact folder contain a runnable file for a bare program name? Only file metadata is inspected.
pub fn runnable_program_in(folder: &std::path::Path, program: &str) -> bool {
    if std::path::Path::new(program).file_name() != Some(std::ffi::OsStr::new(program)) {
        return false;
    }
    #[cfg(windows)]
    {
        windows::runnable_program_in(folder, program)
    }
    #[cfg(not(windows))]
    {
        std::fs::metadata(folder.join(program)).is_ok_and(|m| m.is_file() && is_executable(&m))
    }
}

/// Makes a folder usable by the current user only (the folder of installed adapters): `0700` on Unix; on Windows a protected ACL for
/// the user and SYSTEM, passed on to everything below. A no-op elsewhere.
pub fn restrict_to_owner(path: &std::path::Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
    }
    #[cfg(windows)]
    {
        windows::set_owner_only(path, true)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Ok(())
    }
}

/// Takes every other user's access away from `path` without giving its owner anything new (issue #877: node files an older version
/// left open): Unix clears the group and other mode bits, so a folder kept `0555` stays read-only and a `0000` one stays shut;
/// Windows sets the owner-only ACL of [`restrict_to_owner`] (passed on to what inherits, for a folder). `InvalidInput` for a link, so
/// a link planted at one of the node's paths never closes some other folder, and for a Unix folder others may write in (sticky or
/// other-writable, such as a shared socket folder): it is shared on purpose and is left as it is. A path another user owns fails as
/// the system says. The link check and the change are two steps: whoever could swap the path between them can already write in the
/// node's home. Not covered: macOS extended ACL entries (`chmod +a`), which mode bits do not remove.
pub fn close_to_others(path: &std::path::Path) -> io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    #[cfg(unix)]
    {
        unix::close_to_others(path, &meta)
    }
    #[cfg(windows)]
    {
        windows::set_owner_only(path, meta.is_dir())
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = meta;
        Ok(())
    }
}

/// Writes `contents` to `path` readable and writable only by the current user (private keys and tokens), replacing any
/// existing file: `0600` on Unix; on Windows a protected ACL for the user and SYSTEM, so a folder that lets other users in
/// (a data volume's default ACL) does not reach the file.
pub fn write_private(path: &std::path::Path, contents: &[u8]) -> io::Result<()> {
    write_private_with(path, contents, true, |temporary, path| {
        std::fs::rename(temporary, path)?;
        sync_parent_dir(path);
        Ok(())
    })
}

/// Whether replacing a file failed only because another program holds it open now, as a virus scanner, an indexer or a backup does on
/// Windows for a moment: worth another try. Windows says "access denied" also for a place that is read-only for good, so a caller sets an
/// end to its tries. Elsewhere an open file is no obstacle, and this is `false`.
pub fn file_held(e: &io::Error) -> bool {
    #[cfg(windows)]
    {
        // ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION.
        matches!(e.raw_os_error(), Some(5 | 32 | 33))
    }
    #[cfg(not(windows))]
    {
        let _ = e;
        false
    }
}

/// Creates a new, empty file private from its first byte. SQLite's `VACUUM INTO` can fill an
/// existing empty file; pre-creating it avoids exposing a hub backup under the caller's umask.
pub fn create_private_new(path: &std::path::Path) -> io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true).mode(0o600);
        options.open(path)
    }
    #[cfg(windows)]
    {
        windows::create_private_new(path, 0)
    }
    #[cfg(not(any(unix, windows)))]
    {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
    }
}

/// t-10976: [`write_private`] without its syncs: private and whole in the same way (written beside `path` and renamed over it), but
/// neither the file nor its folder is synced, so it costs a fraction of a millisecond, not a disk's flush. What it wrote survives the
/// writing process being killed (the kernel has it), not a power loss or a hard reset, which may leave the old file, an empty one or
/// none: only for a record nothing outlives such a loss to need, and whose reader takes an empty or garbled file as nothing recorded.
pub fn write_private_quick(path: &std::path::Path, contents: &[u8]) -> io::Result<()> {
    write_private_with(path, contents, false, |temporary, path| {
        std::fs::rename(temporary, path)
    })
}

/// Retries `rename(temporary, path)` every 50 ms until `until` while [`file_held`] reports another program holding `path`.
fn retry_rename_if_held(
    temporary: &std::path::Path,
    path: &std::path::Path,
    until: std::time::Instant,
    mut rename: impl FnMut(&std::path::Path, &std::path::Path) -> io::Result<()>,
) -> io::Result<()> {
    loop {
        match rename(temporary, path) {
            Err(e) if file_held(&e) => {
                let left = until.saturating_duration_since(std::time::Instant::now());
                if left.is_zero() {
                    return Err(e);
                }
                std::thread::sleep(left.min(std::time::Duration::from_millis(50)));
            }
            r => return r,
        }
    }
}

/// t-17026: how long [`write_private_durable`] waits on Windows when another program (scanner, indexer) holds the target for a moment.
#[cfg(windows)]
const DURABLE_HELD_PATIENCE: std::time::Duration = std::time::Duration::from_millis(500);

/// t-15520: [`write_private`] for a file another program may hold open for a moment (on Windows a reader that does not share delete,
/// a virus scanner or an indexer: [`file_held`]). The private temporary is written once; only renaming it over `path` is tried again,
/// 50 ms apart, until `until`. When that time is gone the temporary is removed, `path` is left as it was (whole, its old content) and
/// the last error is returned as it came. `path` itself is never opened, changed or removed here, so it is never less private in
/// between. Elsewhere `file_held` is false: one try, as [`write_private`]. It sleeps: call it outside any lock, with one `until` for a
/// round of files.
pub fn write_private_patient(
    path: &std::path::Path,
    contents: &[u8],
    until: std::time::Instant,
) -> io::Result<()> {
    write_private_with(path, contents, true, |temporary, path| {
        retry_rename_if_held(temporary, path, until, |from, to| std::fs::rename(from, to))?;
        sync_parent_dir(path);
        Ok(())
    })
}

/// Atomically replaces a private file and reports failure to make the name durable.
/// Use before an external effect that must never outlive its local intent record.
///
/// On Windows, retries the rename every 50 ms for up to `DURABLE_HELD_PATIENCE` (500 ms) when [`file_held`] reports a transient holder
/// (virus scanner, indexer). Note that a permanently read-only target also returns error 5 and waits up to 500 ms before failing.
pub fn write_private_durable(path: &std::path::Path, contents: &[u8]) -> io::Result<()> {
    #[cfg(unix)]
    {
        write_private_with(path, contents, true, unix::rename_replace_durable)
    }
    #[cfg(windows)]
    {
        write_private_with(path, contents, true, |temporary, path| {
            retry_rename_if_held(
                temporary,
                path,
                std::time::Instant::now() + DURABLE_HELD_PATIENCE,
                windows::rename_replace_durable,
            )
        })
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (path, contents);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// Renames `from` over `to`, replacing it, and makes the new name durable before returning: on Unix a `rename` and then an `fsync` of
/// the folder; on Windows `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`. Both must be in the same folder (or
/// at least on the same volume). ADR-0086 step 4: a standby installs a snapshot over its copy this way.
pub fn rename_replace_durable(from: &std::path::Path, to: &std::path::Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        unix::rename_replace_durable(from, to)
    }
    #[cfg(windows)]
    {
        windows::rename_replace_durable(from, to)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (from, to);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

fn write_private_with(
    path: &std::path::Path,
    contents: &[u8],
    sync_file: bool,
    publish: impl FnOnce(&std::path::Path, &std::path::Path) -> io::Result<()>,
) -> io::Result<()> {
    #[cfg(any(unix, windows))]
    {
        use std::io::Write;
        // Written beside the target and renamed over it: a full disk or an interruption leaves the old file whole, never
        // a half-written key or token. The temporary name is exclusive (`create_new`), so a planted link is never followed.
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(unique_tmp_suffix());
        let tmp = std::path::PathBuf::from(tmp);
        let _ = std::fs::remove_file(&tmp);
        let result = (|| {
            #[cfg(unix)]
            let mut f = {
                let mut options = std::fs::OpenOptions::new();
                options.write(true).create_new(true);
                std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
                options.open(&tmp)?
            };
            // Private from its creation on, not made private just after it (#320), and not shared while it is written.
            #[cfg(windows)]
            let mut f = windows::create_private_new(&tmp, 0)?;
            f.write_all(contents)?;
            if sync_file {
                f.sync_all()?;
            }
            // Windows cannot rename a file that is still open.
            drop(f);
            publish(&tmp, path)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result
    }
    #[cfg(not(any(unix, windows)))]
    {
        {
            let _ = (publish, sync_file);
            std::fs::write(path, contents)
        }
    }
}

/// Makes a rename or a new name in `path`'s folder last through a power loss or a hard reset: Unix syncs the folder itself (a file's
/// own `sync_all` does not cover the name that points at it). Windows records the name with the rename, and there this does nothing.
/// Best effort: a folder that cannot be opened or synced does not undo what was done in it. For a file replaced whole by hand (written
/// to a temporary, synced, renamed over it); [`write_private`] already does this.
pub fn sync_parent_dir(path: &std::path::Path) {
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        let dir = if dir.as_os_str().is_empty() {
            std::path::Path::new(".")
        } else {
            dir
        };
        if let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Moves a saved file that could not be read out of the way, keeping it for a person to look at, so the program starts with a fresh one
/// instead of losing it or refusing to start: `path` becomes `<path>.<tag>` in the same folder (`-2`, `-3`, ... added when that name is
/// taken; an existing file is never replaced), and the rename is synced ([`sync_parent_dir`]). `tag` is reduced to `[A-Za-z0-9._-]`
/// (others become `_`, at most 64 characters). Returns the new path. `NotFound` when there is no file at `path`.
pub fn set_aside(path: &std::path::Path, tag: &str) -> io::Result<std::path::PathBuf> {
    let tag: String = tag
        .chars()
        .take(64)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let tag = if tag.is_empty() { "_".to_string() } else { tag };
    std::fs::symlink_metadata(path)?;
    let named = |n: u32| {
        let mut name = path.as_os_str().to_owned();
        name.push(".");
        name.push(&tag);
        if n > 1 {
            name.push(format!("-{n}"));
        }
        std::path::PathBuf::from(name)
    };
    let mut n = 1;
    let mut aside = named(n);
    // The names a person may have kept from earlier times stay theirs. Checked, then renamed: the folder is the program's own.
    while std::fs::symlink_metadata(&aside).is_ok() {
        n += 1;
        if n > 1000 {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists));
        }
        aside = named(n);
    }
    std::fs::rename(path, &aside)?;
    sync_parent_dir(&aside);
    Ok(aside)
}

/// `std::fs::canonicalize`, spelled the way programs expect: on Windows without the verbatim `\\?\` prefix whenever the ordinary
/// spelling names the same file (`cmd.exe` cannot start in a verbatim folder and silently uses `C:\Windows` instead). Use it for any
/// path a process is started in or that is shown to people. Elsewhere it is `std::fs::canonicalize`.
pub fn canonicalize_plain(path: &std::path::Path) -> io::Result<std::path::PathBuf> {
    Ok(plain_spelling(std::fs::canonicalize(path)?))
}

/// A path `std::fs::canonicalize` returned, spelled as [`canonicalize_plain`] spells it, with no file system lookup: on Windows the
/// verbatim `\\?\` prefix goes whenever the ordinary spelling names the same file (a long path, a trailing dot or space, a device name
/// or a `/` keeps it). Elsewhere the path as it is.
pub fn plain_spelling(canonical: std::path::PathBuf) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        windows::plain_path(canonical)
    }
    #[cfg(not(windows))]
    {
        canonical
    }
}

/// Whether two paths, as written, name the same place as this system compares names, with no file system lookup (t-2808): on Windows
/// a name compares without case, as NTFS and the shell do by default (`d:\work` is `D:\Work`), elsewhere byte for byte. Separators
/// and the prefix's form compare as [`std::path::Path`]'s `==` does (a verbatim `\\?\C:\…` is not the plain `C:\…`).
pub fn same_path_text(a: &std::path::Path, b: &std::path::Path) -> bool {
    if a == b {
        return true;
    }
    if !cfg!(windows) {
        return false;
    }
    let folded = |p: &std::path::Path| -> Vec<String> {
        p.components()
            .map(|c| {
                c.as_os_str()
                    .to_string_lossy()
                    .chars()
                    .flat_map(char::to_lowercase)
                    .collect()
            })
            .collect()
    };
    folded(a) == folded(b)
}

/// Whether `path` is `root` or lies inside it, compared as this system compares names, with no file system lookup: on Windows without
/// case, with `/` as `\`, and a verbatim `\\?\C:\…` (or `\\?\UNC\…`) the same as its plain `C:\…` spelling, since `std::fs::canonicalize`
/// gives one and [`canonicalize_plain`] the other. Elsewhere [`std::path::Path::starts_with`]. For a check that keeps paths out of a
/// folder (ADR-0052's refusals): a spelling difference must never let one in.
pub fn path_within(path: &std::path::Path, root: &std::path::Path) -> bool {
    if !cfg!(windows) {
        return path.starts_with(root);
    }
    match (path.to_str(), root.to_str()) {
        (Some(p), Some(r)) => windows_text_within(p, r),
        // A name that is not Unicode: compared as the paths are, never refused or let in by a lossy spelling.
        _ => path.starts_with(root),
    }
}

/// [`path_within`]'s Windows comparison, on text so every system's tests check it: both spellings brought to one form (no verbatim
/// prefix, `\` separators, lower case, no trailing separator except a root's own), then compared on whole parts.
fn windows_text_within(path: &str, root: &str) -> bool {
    fn one_form(text: &str) -> String {
        let text = text.replace('/', "\\");
        let text = if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{rest}")
        } else if let Some(rest) = text.strip_prefix(r"\\?\") {
            let b = rest.as_bytes();
            if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
                rest.to_owned()
            } else {
                text
            }
        } else {
            text
        };
        let mut text: String = text.chars().flat_map(char::to_lowercase).collect();
        while text.len() > 3 && text.ends_with('\\') {
            text.pop();
        }
        text
    }
    let (p, r) = (one_form(path), one_form(root));
    if r.is_empty() {
        return false;
    }
    p == r
        || (r.ends_with('\\') && p.starts_with(&r))
        || (p.starts_with(&r) && p[r.len()..].starts_with('\\'))
}

/// Identity of an open file, including its change time where the filesystem reports it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct OpenFileIdentity(u64, u64, Option<(i64, i64)>);

/// Compare handles across a possible replacement by rename.
pub fn open_file_identity(file: &std::fs::File) -> io::Result<OpenFileIdentity> {
    #[cfg(unix)]
    {
        unix::open_file_identity(file)
    }
    #[cfg(windows)]
    {
        windows::open_file_identity(file)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = file;
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Filesystem identity used to compare two observations of a directory.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DirectoryIdentity(u64, u128);

impl DirectoryIdentity {
    /// A machine-local spelling for persisting an identity and comparing it after a restart.
    pub fn record_key(self) -> String {
        format!("{:016x}{:032x}", self.0, self.1)
    }

    /// Whether both directories belong to the same filesystem.
    pub fn same_volume(self, other: Self) -> bool {
        self.0 == other.0
    }
}

/// Filesystem identity of a plain directory, without following a link in its final component.
pub fn directory_identity(path: &std::path::Path) -> io::Result<DirectoryIdentity> {
    #[cfg(unix)]
    {
        unix::directory_identity(path)
    }
    #[cfg(windows)]
    {
        windows::directory_identity(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Whether an ancestor directory is another user's that everyone may write, on Unix (such as the system temp directory).
pub fn is_public_directory(meta: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        unix::is_public_directory(meta)
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        false
    }
}

/// Whether `e` says a path never resolves because of its symbolic links: a link to itself or a ring of links ("too many levels of
/// symbolic links"). Rust has no stable `ErrorKind` for it, so the system's own code is compared. False on systems without links.
pub fn link_loop(e: &io::Error) -> bool {
    #[cfg(unix)]
    {
        unix::link_loop(e)
    }
    #[cfg(windows)]
    {
        windows::link_loop(e)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = e;
        false
    }
}

/// Creates a symbolic link at `link` pointing to `target`. Only Unix for now (Windows links need privileges and a file
/// or directory flavour); elsewhere it returns `Unsupported`, which tests that need a link use to skip themselves.
pub fn symlink(target: &std::path::Path, link: &std::path::Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(not(unix))]
    {
        let _ = (target, link);
        Err(unsupported_io("symbolic links"))
    }
}

/// Creates a symbolic link at `link` to the file `target`. Unlike [`symlink`] this works on Windows too, where creating one needs
/// Developer Mode or an elevated process: without either it fails, and a test that needs such a link skips itself (t-6703).
pub fn symlink_file(target: &std::path::Path, link: &std::path::Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(windows)]
    {
        windows::symlink_file(target, link)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (target, link);
        Err(unsupported_io("symbolic links"))
    }
}

/// Whether `m` (from `symlink_metadata`) is a reparse point: a Windows junction or symbolic link. Always false on other systems, where
/// [`std::fs::FileType::is_symlink`] says it.
pub fn is_reparse_point(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        std::os::windows::fs::MetadataExt::file_attributes(m) & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        let _ = m;
        false
    }
}

/// Whether `path` is a Windows App Execution Alias, the file a Microsoft Store app puts on `PATH` (under
/// `%LOCALAPPDATA%\Microsoft\WindowsApps`). A program started through one runs in its package's own job, outside a terminal's job and
/// its limits (docs/design/resource-limits.md, the Store limit); `agora doctor` says so. Read only; always false elsewhere.
pub fn is_app_execution_alias(path: &std::path::Path) -> bool {
    #[cfg(windows)]
    {
        windows::is_app_execution_alias(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// Creates a link at `link` to the folder `target` that any user may make: a symbolic link on Unix, a junction on Windows (where a
/// symbolic link needs a privilege). Tests that swap a folder for a link use it, so they run on every system instead of skipping.
pub fn link_dir(target: &std::path::Path, link: &std::path::Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(windows)]
    {
        windows::junction(target, link)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (target, link);
        Err(unsupported_io("folder links"))
    }
}

/// The path of the file `file` has open, as the kernel knows it now, with every link resolved (spelled as `std::fs::canonicalize`
/// spells it). Checking a path and then opening it are two steps another process can change in between (a folder or the file
/// itself swapped for a link); checking where the open handle really is happens after the open, so nothing can change it.
pub fn opened_path(file: &std::fs::File) -> io::Result<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        macos::opened_path(file)
    }
    #[cfg(target_os = "linux")]
    {
        linux::opened_path(file)
    }
    #[cfg(windows)]
    {
        windows::opened_path(file)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = file;
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// One entry of a folder listed with [`list_dir`], described without following links (as `DirEntry::file_type` and
/// `DirEntry::metadata` describe it): a link is neither a folder nor its target's size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirItem {
    pub name: std::ffi::OsString,
    pub is_dir: bool,
    pub len: u64,
    pub modified: std::time::SystemTime,
}

/// Opens the folder at `path` for [`list_dir`] (following links, as any open does: check where it is with [`opened_path`]).
pub fn open_dir(path: &std::path::Path) -> io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        unix::open_dir(path)
    }
    #[cfg(windows)]
    {
        windows::open_dir(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// A folder held open from the moment a start checked it (ADR-0052): [`spawn_in`] starts the process in exactly this folder, never in
/// what its path names by then. Between the check and the start, whoever can write beside the folder (another agent of the project)
/// could swap it, or a folder above it, for a link to another project's folder, and a start by path would follow that link (F1012).
#[derive(Debug)]
pub struct HeldFolder {
    dir: std::fs::File,
    path: PathBuf,
}

/// The error inside an [`io::Error`] from [`HeldFolder::open`] or [`spawn_in`]: the path no longer names the held folder (it was moved,
/// replaced by a link, or a folder above it was), so nothing was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FolderMoved;

impl std::fmt::Display for FolderMoved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("folder_moved")
    }
}

impl std::error::Error for FolderMoved {}

/// The error inside an [`io::Error`] from [`spawn`] on Windows: an argument to a batch file (`.bat`, `.cmd`) holds a line break or a NUL,
/// which `cmd.exe` cannot carry without ending the command, so nothing was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatchArgumentRefused;

impl std::fmt::Display for BatchArgumentRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("batch_argument_refused")
    }
}

impl std::error::Error for BatchArgumentRefused {}

/// Whether `e` (from [`spawn`]) says an argument to a batch file could not be carried to it.
pub fn batch_argument_refused(e: &io::Error) -> bool {
    e.get_ref()
        .is_some_and(|inner| inner.is::<BatchArgumentRefused>())
}

/// Whether `e` (from [`HeldFolder::open`] or [`spawn_in`]) says the folder was no longer at its path.
pub fn folder_moved(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|inner| inner.is::<FolderMoved>())
}

impl HeldFolder {
    /// Opens the folder at `path`, an absolute path spelled as [`canonicalize_plain`] spells it (the spelling a check records), and
    /// keeps it only when the opened folder is at exactly that path: a link swapped in anywhere along it leads elsewhere, so it is
    /// refused ([`folder_moved`]), never followed. On Windows the folder is held without delete sharing, so it can be neither renamed
    /// nor removed while it is held.
    pub fn open(path: &std::path::Path) -> io::Result<Self> {
        // Linux: held as a place only, so a folder the user may enter but not list can be held (and started in) too.
        #[cfg(target_os = "linux")]
        let dir = linux::open_held_dir(path)?;
        #[cfg(all(unix, not(target_os = "linux")))]
        let dir = unix::open_dir(path)?;
        #[cfg(windows)]
        let dir = windows::open_dir_held(path)?;
        let held = Self {
            dir,
            path: path.to_path_buf(),
        };
        if !held.in_place() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, FolderMoved));
        }
        Ok(held)
    }

    /// The path the folder was held at.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Whether the path still names the held folder: it was not moved or removed, and neither it nor a folder above it was swapped for
    /// a link (where the open handle really is, as the kernel knows it now, is compared with the path).
    pub fn in_place(&self) -> bool {
        let Ok(now) = opened_path(&self.dir) else {
            return false;
        };
        #[cfg(windows)]
        let now = windows::plain_path(now);
        now == self.path
    }
}

/// The entries of the folder `dir` holds open (from [`open_dir`]), read through that handle: `std::fs::read_dir` takes a path and
/// opens it again, so a folder swapped for a link after its handle was checked would be listed instead. `.` and `..` are left out.
pub fn list_dir(dir: &std::fs::File) -> io::Result<Vec<DirItem>> {
    let mut items = Vec::new();
    visit_dir(dir, |item| {
        items.push(item);
        std::ops::ControlFlow::Continue(())
    })?;
    Ok(items)
}

/// Visits entries through the open directory handle. Returning [`std::ops::ControlFlow::Break`] stops enumeration before
/// reading metadata for any later entry. Unlike [`list_dir`], this never collects the entire directory first.
pub fn visit_dir(
    dir: &std::fs::File,
    mut visitor: impl FnMut(DirItem) -> std::ops::ControlFlow<()>,
) -> io::Result<()> {
    #[cfg(unix)]
    {
        unix::visit_dir(dir, &mut visitor)
    }
    #[cfg(windows)]
    {
        windows::visit_dir(dir, &mut visitor)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (dir, visitor);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// [`local_connect`] that gives up waiting at `until` (t-12343). On Windows a client that finds every instance of the node's pipe busy
/// waits for a free one, up to its own limit (#974); here no longer than `until`, so a command with a budget (`agora agent
/// report`, `agora agent ask`) keeps it when the node's endpoint is not accepting. A deadline already past still tries once. Elsewhere
/// a connect does not wait for the server, and this is [`local_connect`].
pub fn local_connect_until(
    path: &std::path::Path,
    until: std::time::Instant,
) -> io::Result<LocalStream> {
    #[cfg(unix)]
    {
        let _ = until;
        unix::local_connect(path)
    }
    #[cfg(windows)]
    {
        Ok(LocalStream {
            inner: windows::connect_until(path, until)?,
        })
    }
}

/// Connect to a local socket.
pub fn local_connect(path: &std::path::Path) -> io::Result<LocalStream> {
    #[cfg(unix)]
    {
        unix::local_connect(path)
    }
    #[cfg(windows)]
    {
        Ok(LocalStream {
            inner: windows::connect(path)?,
        })
    }
}

/// Wakes a thread that waits for bytes of a [`LocalStream`] ([`LocalStream::wait_read`]), any number of times.
pub struct LocalWake {
    #[cfg(unix)]
    inner: unix::Wake,
    #[cfg(windows)]
    inner: windows::Wake,
}

impl LocalWake {
    /// Costs two descriptors on Unix and one event on Windows. `None` when they cannot be had: the caller then looks at intervals.
    pub fn new() -> Option<Self> {
        #[cfg(unix)]
        {
            unix::Wake::new().ok().map(|inner| Self { inner })
        }
        #[cfg(windows)]
        {
            windows::Wake::new().ok().map(|inner| Self { inner })
        }
    }

    /// Wakes the wait, also one that starts later. It never blocks.
    pub fn signal(&self) {
        self.inner.signal();
    }
}

/// What ended a [`LocalStream::wait_read`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeWait {
    /// Bytes, or the end of the stream, can be read.
    Readable,
    /// The wake was signalled; bytes may be there too.
    Signalled,
    /// The time ran out, or a signal of the system interrupted the wait.
    TimedOut,
}

/// A stop signal for a local listener that can wait for both a client and a stop.
#[derive(Clone)]
pub struct LocalAcceptStop {
    #[cfg(unix)]
    inner: unix::AcceptStop,
    #[cfg(windows)]
    inner: windows::AcceptStop,
}

impl LocalAcceptStop {
    /// Wakes the wait, also one that starts later. It never blocks.
    pub fn signal(&self) {
        self.inner.signal();
    }
}

impl LocalListener {
    /// Where available, a signal that interrupts an idle accept without opening a connection. On Unix it costs two descriptors;
    /// `None` when they cannot be had, and the caller then looks for its stop at intervals.
    pub fn accept_stop(&self) -> io::Result<Option<LocalAcceptStop>> {
        #[cfg(windows)]
        {
            Ok(Some(LocalAcceptStop {
                inner: windows::AcceptStop::new()?,
            }))
        }
        #[cfg(unix)]
        {
            Ok(unix::AcceptStop::new()
                .ok()
                .map(|inner| LocalAcceptStop { inner }))
        }
    }

    /// Like `accept_timeout`, returning `None` also when the stop signal wakes the wait.
    /// A client may race the stop. Check the stop flag before serving it.
    pub fn accept_until_stop(
        &self,
        timeout: std::time::Duration,
        stop: &LocalAcceptStop,
    ) -> io::Result<Option<LocalStream>> {
        #[cfg(windows)]
        {
            self.inner
                .accept_until_stop(timeout, Some(&stop.inner))
                .map(|s| s.map(|inner| LocalStream { inner }))
        }
        #[cfg(unix)]
        {
            if !unix::wait_client(&self.inner, &stop.inner, timeout)? {
                return Ok(None);
            }
            self.accept_waiting()
        }
    }

    /// Wait for the next client. The stream it returns blocks (its reads wait, up to their timeout), whether or not this listener
    /// does.
    pub fn accept(&self) -> io::Result<LocalStream> {
        #[cfg(unix)]
        {
            // macOS and the BSDs hand an accepted socket the listener's O_NONBLOCK (Linux does not). A listener made non-blocking
            // for its accept loop must not make every connection non-blocking: a read with a timeout would return WouldBlock at
            // once, and a loop that waits on it spins a core (seen on macOS: each idle control connection at 100% CPU).
            let (inner, _) = self.inner.accept()?;
            inner.set_nonblocking(false)?;
            Ok(LocalStream { inner })
        }
        #[cfg(windows)]
        {
            self.inner.accept().map(|inner| LocalStream { inner })
        }
    }

    /// Wait up to `timeout` for the next client, and return it as soon as it connects (a readiness wait, not a sleep between tries);
    /// `None` when none came in that time. For an accept loop that must also notice a stop: the client is served at once and the
    /// stop is seen within `timeout`. Make the listener non-blocking first ([`set_nonblocking`](Self::set_nonblocking)) so a client
    /// that leaves between the wait and the accept cannot leave this waiting past `timeout` on Unix.
    pub fn accept_timeout(&self, timeout: std::time::Duration) -> io::Result<Option<LocalStream>> {
        #[cfg(unix)]
        {
            if !unix::wait_readable(&self.inner, timeout)? {
                return Ok(None);
            }
            self.accept_waiting()
        }
        #[cfg(windows)]
        {
            self.inner
                .accept_timeout(timeout)
                .map(|s| s.map(|inner| LocalStream { inner }))
        }
    }

    /// The client a wait found; `None` when it left before it was accepted.
    #[cfg(unix)]
    fn accept_waiting(&self) -> io::Result<Option<LocalStream>> {
        match self.accept() {
            Ok(s) => Ok(Some(s)),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Make [`accept`](Self::accept) return `WouldBlock` instead of waiting.
    pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        #[cfg(unix)]
        {
            self.inner.set_nonblocking(nonblocking)
        }
        #[cfg(windows)]
        {
            self.inner.set_nonblocking(nonblocking);
            Ok(())
        }
    }
}

#[cfg(unix)]
impl Drop for LocalListener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl LocalStream {
    pub fn try_clone(&self) -> io::Result<Self> {
        #[cfg(unix)]
        {
            Ok(Self {
                inner: self.inner.try_clone()?,
            })
        }
        #[cfg(windows)]
        {
            Ok(Self {
                inner: self.inner.try_clone()?,
            })
        }
    }

    pub fn set_read_timeout(&self, timeout: Option<std::time::Duration>) -> io::Result<()> {
        #[cfg(unix)]
        {
            self.inner.set_read_timeout(timeout)
        }
        #[cfg(windows)]
        {
            self.inner.set_read_timeout(timeout)
        }
    }

    /// [`Self::set_read_timeout`] for a caller that can go on without the timeout once the peer has shut the connection: that case
    /// (an `InvalidInput` answer, macOS, on a stream that is seen to be hung up: `poll(2)` on Unix) is `Ok(ReadTimeout::PeerClosed)`;
    /// every other failure is returned, an `InvalidInput` on a stream still open too. Windows never refuses a read timeout.
    pub fn set_read_timeout_or_closed(
        &self,
        timeout: Option<std::time::Duration>,
    ) -> io::Result<ReadTimeout> {
        // std refuses a zero timeout with InvalidInput; that is an error of the caller, not the peer having closed.
        if timeout.is_some_and(|t| t.is_zero()) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        read_timeout_result(self.set_read_timeout(timeout), || self.hung_up())
    }

    /// Whether the connection is shut in both directions (see [`Self::set_read_timeout_or_closed`]).
    fn hung_up(&self) -> io::Result<bool> {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            unixhold::hung_up(self.inner.as_raw_fd())
        }
        #[cfg(windows)]
        {
            Ok(false)
        }
    }

    /// Waits up to `timeout` until a read of this stream would not wait, or `wake` is signalled. Bytes a buffer around the stream
    /// holds already are not seen: ask it first.
    pub fn wait_read(
        &self,
        wake: &LocalWake,
        timeout: std::time::Duration,
    ) -> io::Result<WakeWait> {
        #[cfg(unix)]
        {
            wake.inner.wait(&self.inner, timeout)
        }
        #[cfg(windows)]
        {
            self.inner.wait_read(&wake.inner, timeout)
        }
    }

    /// Waits until a send would not block, at most `timeout`; `Ok(false)` when the time ran out first. Unix: `poll(2)` for
    /// writability (an error or hang-up counts as ready, so the send itself reports it). Windows: pipe writes are not polled, so
    /// this returns `Ok(true)` at once and the send is bounded by its write timeout ([`Self::set_write_timeout`]).
    pub fn wait_writable(&self, timeout: std::time::Duration) -> io::Result<bool> {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            unixhold::wait_writable(self.inner.as_raw_fd(), timeout)
        }
        #[cfg(windows)]
        {
            let _ = timeout;
            Ok(true)
        }
    }

    /// How long a send may wait for the peer to take what it sent (`None`: for ever). Past it the send fails with `WouldBlock` or
    /// `TimedOut`, having sent nothing, so it can be tried again. A zero timeout is refused (`InvalidInput`). Windows: the pending
    /// pipe write is cancelled at the timeout, and while a timeout is set one send writes at most 16 KiB, because only a write no
    /// larger than the pipe's buffer is sure to have sent nothing when it is cancelled (measured, #1089).
    pub fn set_write_timeout(&self, timeout: Option<std::time::Duration>) -> io::Result<()> {
        #[cfg(unix)]
        {
            self.inner.set_write_timeout(timeout)
        }
        #[cfg(windows)]
        {
            self.inner.set_write_timeout(timeout)
        }
    }

    /// Asks for room for `bytes` sent and not yet read by the peer, so that a frame of that size goes out whole while the peer reads
    /// nothing. Not asked where there is as much already, and best effort: a system may grant less, and the send then waits as before. Unix:
    /// `SO_SNDBUF`, the sender's limit alone. Windows: nothing, the pipe's buffers are set where it is made.
    pub fn grow_send_buffer(&self, bytes: usize) {
        #[cfg(unix)]
        unixhold::grow_send_buffer(std::os::fd::AsRawFd::as_raw_fd(&self.inner), bytes);
        #[cfg(windows)]
        let _ = bytes;
    }

    /// The process at the other end (on a listener's accepted stream: the client that connected).
    pub fn peer(&self) -> io::Result<Peer> {
        #[cfg(unix)]
        {
            unixhold::peer_of(std::os::fd::AsRawFd::as_raw_fd(&self.inner))
        }
        #[cfg(windows)]
        {
            // A pipe made owner-only admits only this user.
            Ok(Peer {
                pid: self.inner.client_pid()?,
                same_user: true,
            })
        }
    }

    /// On a connection this process made, the process serving the other end and whether it runs as this user (M2.6). Unix: the
    /// kernel's peer credentials, as [`Self::peer`] (the holder's socket is in an owner-only folder anyway). Windows: the pipe's server
    /// process (`GetNamedPipeServerProcessId`) and its token's user: a pipe name is global, so another user could have created it
    /// first.
    pub fn server(&self) -> io::Result<Peer> {
        #[cfg(unix)]
        {
            unixhold::peer_of(std::os::fd::AsRawFd::as_raw_fd(&self.inner))
        }
        #[cfg(windows)]
        {
            let pid = self.inner.server_pid()?;
            Ok(Peer {
                pid,
                same_user: winconfine::process_runs_as_this_user(pid),
            })
        }
    }

    /// One send of `bytes` with `terminal` (a master from [`HeldTerminal::handle`]) attached when given; returns how many bytes went.
    /// The terminal goes with the first byte that does: send the rest with `write`. Unix `SCM_RIGHTS`.
    pub fn send_with_terminal(
        &mut self,
        bytes: &[u8],
        terminal: Option<&TerminalHandle>,
    ) -> io::Result<usize> {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            unixhold::send_with_fd(
                self.inner.as_raw_fd(),
                bytes,
                terminal.map(|t| t.fd.as_raw_fd()),
            )
        }
        // Windows (M2.6): a terminal travels inside the frame ([`TERMINAL_IN_BAND`]), so the bytes go plainly and one beside them
        // is refused.
        #[cfg(not(unix))]
        {
            match terminal {
                None => std::io::Write::write(self, bytes),
                Some(_) => Err(unsupported_io("passing a terminal")),
            }
        }
    }

    /// [`Self::send_with_terminal`] with several descriptors beside the bytes, in one `SCM_RIGHTS` message (ADR-0160 Amendment A:
    /// a confined start sends its image, its step's socket and its terminal or pipes). A [`TerminalHandle`] is the platform's owned
    /// descriptor whatever it names. At most [`MAX_BESIDE`]; more, or any on Windows (nothing travels beside the bytes there), is
    /// an error before anything is sent.
    pub fn send_with_descriptors(
        &mut self,
        bytes: &[u8],
        beside: &[&TerminalHandle],
    ) -> io::Result<usize> {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let fds: Vec<std::os::fd::RawFd> = beside.iter().map(|t| t.fd.as_raw_fd()).collect();
            unixhold::send_with_fds(self.inner.as_raw_fd(), bytes, &fds)
        }
        #[cfg(not(unix))]
        {
            if beside.is_empty() {
                std::io::Write::write(self, bytes)
            } else {
                Err(unsupported_io("passing descriptors"))
            }
        }
    }

    /// [`Self::recv_with_terminal`] keeping every descriptor that came with the bytes, in the order sent, each close-on-exec. The
    /// caller counts them and closes (drops) what it did not expect. Windows: none ever comes.
    pub fn recv_with_descriptors(
        &mut self,
        buf: &mut [u8],
    ) -> io::Result<(usize, Vec<TerminalHandle>)> {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let (n, fds) = unixhold::recv_with_fds(self.inner.as_raw_fd(), buf)?;
            Ok((n, fds.into_iter().map(|fd| TerminalHandle { fd }).collect()))
        }
        #[cfg(not(unix))]
        {
            std::io::Read::read(self, buf).map(|n| (n, Vec::new()))
        }
    }

    /// One receive into `buf` that also takes a terminal sent with the bytes. Read a message in exact sizes, so a terminal is never
    /// taken for another message.
    pub fn recv_with_terminal(
        &mut self,
        buf: &mut [u8],
    ) -> io::Result<(usize, Option<TerminalHandle>)> {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let (n, fd) = unixhold::recv_with_fd(self.inner.as_raw_fd(), buf)?;
            Ok((n, fd.map(|fd| TerminalHandle { fd })))
        }
        // Windows (M2.6): nothing comes beside the bytes; a terminal is a reference inside the frame ([`TERMINAL_IN_BAND`]).
        #[cfg(not(unix))]
        {
            std::io::Read::read(self, buf).map(|n| (n, None))
        }
    }

    /// Close both directions, waking a thread blocked reading this stream.
    pub fn shutdown(&self) -> io::Result<()> {
        #[cfg(unix)]
        {
            self.inner.shutdown(std::net::Shutdown::Both)
        }
        #[cfg(windows)]
        {
            self.inner.shutdown()
        }
    }
}

impl io::Read for LocalStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        #[cfg(unix)]
        {
            io::Read::read(&mut self.inner, buf)
        }
        #[cfg(windows)]
        {
            self.inner.read(buf)
        }
    }
}

impl io::Write for LocalStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        #[cfg(unix)]
        {
            io::Write::write(&mut self.inner, buf)
        }
        #[cfg(windows)]
        {
            self.inner.write(buf)
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        #[cfg(unix)]
        {
            io::Write::flush(&mut self.inner)
        }
        #[cfg(windows)]
        {
            Ok(())
        }
    }
}

/// Puts the controlling terminal (stdin) into raw mode and restores it when dropped. For `terminal attach`.
pub struct RawMode {
    #[cfg(unix)]
    saved: libc::termios,
    #[cfg(windows)]
    saved_in: u32,
    #[cfg(windows)]
    saved_out: Option<u32>,
}

impl RawMode {
    /// Fails when stdin is not a terminal.
    pub fn enable() -> io::Result<Self> {
        #[cfg(unix)]
        {
            unix::enable_raw_mode()
        }
        #[cfg(windows)]
        {
            windows::enable_raw_mode()
        }
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        // Restores the saved terminal settings.
        #[cfg(unix)]
        unix::restore_mode(&self.saved);
        #[cfg(windows)]
        windows::restore_mode(self);
    }
}

/// For a full-screen program that has put the terminal into `raw` mode: from now on `SIGTERM`, `SIGINT` and `SIGHUP` first write
/// `reset` to standard output and put the terminal's settings back, and then end the process by that signal, as they did before (so
/// no loop of the program has to poll for them). On Windows there is no such signal for a console program and this does nothing.
pub fn restore_terminal_on_stop(raw: &RawMode, reset: &'static [u8]) -> io::Result<()> {
    #[cfg(unix)]
    {
        unix::restore_terminal_on_stop(&raw.saved, reset)
    }
    #[cfg(not(unix))]
    {
        let _ = (raw, reset);
        Ok(())
    }
}

/// Reads one line from the terminal on stdin without showing what is typed (a password), without its line ending. Fails with
/// `Unsupported` when stdin is not a terminal (a secret is never read from a pipe or a file by accident) and with `Interrupted` on
/// Ctrl-C; the terminal's settings are restored on every path, Ctrl-C included. A caller that shows a prompt should use
/// [`read_secret_line_with_prompt`]: a prompt printed before this call can be answered before echo is off, and that answer is shown.
pub fn read_secret_line() -> io::Result<String> {
    read_secret(None)
}

/// [`read_secret_line`] that writes `prompt` (and a line break) to stderr only once echo is off, so nothing typed or pasted in answer
/// to it is ever shown. On Unix, input that arrived before the prompt (typed ahead, and already shown by the terminal as it came) is
/// discarded when echo is switched off, so it never becomes part of the secret; the person types it again after the prompt.
pub fn read_secret_line_with_prompt(prompt: &str) -> io::Result<String> {
    read_secret(Some(prompt))
}

fn read_secret(prompt: Option<&str>) -> io::Result<String> {
    #[cfg(unix)]
    let mode = unix::secret_mode(prompt.is_some())?;
    #[cfg(windows)]
    let mode = windows::secret_mode()?;
    #[cfg(not(any(unix, windows)))]
    let mode: () = return Err(unsupported_io("reading a password"));
    if let Some(prompt) = prompt {
        use std::io::Write;
        let mut err = io::stderr().lock();
        // A prompt that cannot be shown does not stop the read: the terminal is still the one typed into.
        let _ = writeln!(err, "{prompt}");
        let _ = err.flush();
    }
    let line = secret_from(&mut io::stdin().lock());
    drop(mode);
    // The Enter (or Ctrl-C) that ended it was not echoed.
    eprintln!();
    line
}

/// The line editing [`read_secret_line`] does itself, with the terminal's own switched off: Enter ends the line, Backspace removes the
/// last character, Ctrl-U the whole line, Ctrl-C is `Interrupted`, Ctrl-D on an empty line is `UnexpectedEof`; other control bytes
/// are dropped.
pub fn secret_from(input: &mut impl io::Read) -> io::Result<String> {
    let mut line: Vec<u8> = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        if input.read(&mut byte)? == 0 {
            if line.is_empty() {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            break;
        }
        match byte[0] {
            b'\r' | b'\n' => break,
            0x03 => return Err(io::ErrorKind::Interrupted.into()),
            0x04 if line.is_empty() => return Err(io::ErrorKind::UnexpectedEof.into()),
            0x15 => line.clear(),
            0x08 | 0x7f => {
                // One character, however many bytes it took.
                while line.pop().is_some_and(|b| (0x80..0xc0).contains(&b)) {}
            }
            b if b < 0x20 => {}
            b => line.push(b),
        }
    }
    String::from_utf8(line).map_err(|_| io::ErrorKind::InvalidData.into())
}

/// Reads one answer line from the **terminal** on stdin, for a decision that must come from a person at the keyboard (ADR-0065: the
/// owner comparing two numbers). It refuses what a program can feed:
/// - stdin that is not a terminal (a pipe, a file) is `Unsupported`, never read;
/// - the input typed, held or sent before now is discarded when the call starts (`tcflush` on Unix, `FlushConsoleInputBuffer` on
///   Windows), so what was queued cannot answer;
/// - if the first key arrives sooner than `min_wait` after that, the answer is `Ok(None)`: a held or scripted key, not someone who
///   read the screen. Nothing more is read then;
/// - the line is at most 256 bytes, so a key held without Enter cannot grow it.
///
/// Nothing is echoed; the terminal's settings are restored on every path.
pub fn read_confirmation(min_wait: std::time::Duration) -> io::Result<Option<String>> {
    use std::io::Read;
    #[cfg(unix)]
    let mode = unix::secret_mode(true)?;
    #[cfg(windows)]
    let mode = {
        let m = windows::secret_mode()?;
        windows::flush_input();
        m
    };
    #[cfg(not(any(unix, windows)))]
    let mode: () = return Err(unsupported_io("reading an answer"));
    let start = std::time::Instant::now();
    let mut stdin = io::stdin().lock();
    let line = (|| {
        let mut first = [0u8; 1];
        if stdin.read(&mut first)? == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        if start.elapsed() < min_wait {
            return Ok(None);
        }
        let mut rest = io::Cursor::new(first).chain((&mut stdin).take(255));
        secret_from(&mut rest).map(Some)
    })();
    drop(mode);
    line
}

/// What [`read_confirmation_until`] got.
#[derive(Debug, PartialEq, Eq)]
pub enum Confirmation {
    /// A line, ended with Enter.
    Line(String),
    /// The first key came sooner than the minimum wait: a held or scripted key, not an answer. Nothing more was read.
    TooSoon,
    /// The caller's check said the question is over (it was answered somewhere else) before a line was ended. Nothing typed counts.
    Stopped,
}

/// How long [`read_confirmation_until`] waits for a key before it asks its caller again whether to go on.
const KEY_WAIT: std::time::Duration = std::time::Duration::from_millis(50);

/// [`read_confirmation`] that can be ended from outside (#942): `stop` is called before each wait for a key, at least every
/// `KEY_WAIT` (50 ms), and when it returns true the read ends with [`Confirmation::Stopped`], whatever was typed so far. The question
/// itself is unchanged: the terminal only (a pipe or a file is `Unsupported`), what was typed before the call is discarded, a first
/// key sooner than `min_wait` is [`Confirmation::TooSoon`], the line is at most 256 bytes, nothing is echoed and the terminal's
/// settings are restored on every path. The keys are read from the terminal directly (not through the buffer of `std::io::stdin`),
/// so nothing read here is left behind for a later read, and a key that arrives is never hidden from the wait.
pub fn read_confirmation_until(
    min_wait: std::time::Duration,
    stop: &mut dyn FnMut() -> bool,
) -> io::Result<Confirmation> {
    #[cfg(unix)]
    let mode = unix::secret_mode(true)?;
    #[cfg(windows)]
    let mode = {
        let m = windows::secret_mode()?;
        windows::flush_input();
        m
    };
    #[cfg(not(any(unix, windows)))]
    let mode: () = return Err(unsupported_io("reading an answer"));
    let start = std::time::Instant::now();
    #[cfg(unix)]
    let mut key = unix::terminal_key;
    #[cfg(windows)]
    let mut key = windows::terminal_key;
    let got = confirmation_from(&mut key, start, min_wait, stop);
    drop(mode);
    got
}

/// The keys of a terminal as a reader: waits for the next key in steps of [`KEY_WAIT`], asking `stop` before each step.
struct Keys<'a> {
    /// The bytes of the keys that came within the wait (`None` when none came; empty at the end of input).
    key: &'a mut dyn FnMut(std::time::Duration) -> io::Result<Option<Vec<u8>>>,
    stop: &'a mut dyn FnMut() -> bool,
    stopped: bool,
    held: std::collections::VecDeque<u8>,
}

impl io::Read for Keys<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(out) = buf.first_mut() else {
            return Ok(0);
        };
        loop {
            if let Some(b) = self.held.pop_front() {
                *out = b;
                return Ok(1);
            }
            if (self.stop)() {
                self.stopped = true;
                return Err(io::Error::other("the question was answered elsewhere"));
            }
            match (self.key)(KEY_WAIT)? {
                None => {}
                Some(k) if k.is_empty() => return Ok(0),
                Some(k) => self.held.extend(k),
            }
        }
    }
}

/// The rules of [`read_confirmation_until`] over any source of keys, so they are tested without a terminal. `start` is when the
/// question was shown (after the typed-ahead input was discarded).
fn confirmation_from(
    key: &mut dyn FnMut(std::time::Duration) -> io::Result<Option<Vec<u8>>>,
    start: std::time::Instant,
    min_wait: std::time::Duration,
    stop: &mut dyn FnMut() -> bool,
) -> io::Result<Confirmation> {
    use std::io::Read;
    let mut keys = Keys {
        key,
        stop,
        stopped: false,
        held: Default::default(),
    };
    let got = (|| {
        let mut first = [0u8; 1];
        if keys.read(&mut first)? == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        if start.elapsed() < min_wait {
            return Ok(Confirmation::TooSoon);
        }
        let mut rest = io::Cursor::new(first).chain((&mut keys).take(255));
        secret_from(&mut rest).map(Confirmation::Line)
    })();
    match got {
        Err(_) if keys.stopped => Ok(Confirmation::Stopped),
        other => other,
    }
}

/// Size of the terminal on stdout as `(cols, rows)`, or `None` when stdout is not a terminal.
pub fn terminal_size() -> Option<(u16, u16)> {
    #[cfg(unix)]
    {
        unix::terminal_size()
    }
    #[cfg(windows)]
    {
        windows::terminal_size()
    }
}

/// Per-process OS limits, applied to the child before it starts. `None` means unlimited.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProcessLimits {
    /// CPU time in seconds (`RLIMIT_CPU`); the process is killed by the OS when it is exhausted.
    pub cpu_seconds: Option<u64>,
    /// Address space in bytes (`RLIMIT_AS`). Enforced on Linux only: macOS ignores it, so it is not applied
    /// there. Runtimes such as Node reserve large virtual ranges, so leave this unset unless needed.
    pub memory_bytes: Option<u64>,
}

/// How to start a process in a new pseudo-terminal.
#[derive(Debug, Clone)]
pub struct PtyConfig {
    /// Program and arguments; must not be empty.
    pub argv: Vec<String>,
    pub cwd: Option<PathBuf>,
    /// Extra environment variables. `TERM` defaults to `xterm-256color` unless set here.
    pub env: Vec<(String, String)>,
    pub cols: u16,
    pub rows: u16,
    pub limits: ProcessLimits,
    /// Confine the process to these paths (ADR-0047). `spawn` refuses, rather than ignores it, where this cannot be enforced.
    pub sandbox: Option<Sandbox>,
    /// The agent's own identity under confinement, from [`new_agent_identity`]: the confined process runs with it, and its mesh endpoint
    /// ([`local_listen_agent`]) admits exactly it. `None` makes a fresh one (or means nothing where agents are not confined this way).
    pub identity: Option<String>,
    /// Inherited environment variables the process must not get: exact names, or a prefix ending in `*` (`CLAUDE_CODE_*`). Variables
    /// in `env` are set whatever this says.
    pub env_remove: Vec<String>,
    /// ADR-0162 (b): bytes the process reads from one inherited descriptor, whose number its variable names ([`pass_bytes`]).
    pub pass: Option<PassedFd>,
    /// t-10976: told the process's pid once it exists and before the program `argv` names runs, where a start can tell it then.
    pub spawned: Option<SpawnedHook>,
}

/// t-10976: what a start calls with its process's pid in the instant between that process's creation and its program's run, so the
/// caller writes the process down before anything of the program's runs: a caller that is killed before it is done leaves a
/// process that never runs it. Called only where the start can (Linux through the start step: the step exists, and waits for its
/// plan, which is sent once this returns); elsewhere never, and the caller learns the pid when the start returns, as before. Called at
/// most once, on the starting thread. A start that fails after it was called has a process that ran nothing and was ended.
#[derive(Clone)]
pub struct SpawnedHook(pub std::sync::Arc<dyn Fn(u32) + Send + Sync>);

impl std::fmt::Debug for SpawnedHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SpawnedHook")
    }
}

/// ADR-0162 (b): the most bytes [`pass_bytes`] takes, a login's size (ADR-0084's `MAX_VALUE`), well below every system's pipe buffer, so
/// writing them never waits on the reader.
pub const MAX_PASSED: usize = 8192;

/// ADR-0162 (b): bytes a started process reads from one descriptor it inherits, instead of from its environment, where on macOS any
/// process of the same user can read them (`KERN_PROCARGS2`, F1802). Made by [`pass_bytes`]: the read end of a pipe that already holds
/// the bytes and whose write end is closed, so the process reads exactly them, then the end of the file. The start sets the variable
/// to the descriptor's number in the started process; the number is no secret.
///
/// One start only: the start that gets it takes the descriptor out ([`PassedFd::take`]), whether it starts or fails, so this process's
/// copy is closed when the start returns however long its caller keeps the config; a second start with the same value is refused
/// ([`PassRefused::Spent`]). Clones share that one descriptor.
#[derive(Clone)]
pub struct PassedFd {
    env: String,
    #[cfg(unix)]
    fd: std::sync::Arc<std::sync::Mutex<Option<std::os::fd::OwnedFd>>>,
}

impl std::fmt::Debug for PassedFd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PassedFd")
            .field("env", &self.env)
            .finish_non_exhaustive()
    }
}

impl PassedFd {
    /// The variable that names the descriptor in the started process.
    pub fn env(&self) -> &str {
        &self.env
    }

    /// The descriptor, taken out for the start that uses it (see the type). `Spent` when a start already took it.
    #[cfg(unix)]
    pub(crate) fn take(&self) -> io::Result<std::os::fd::OwnedFd> {
        self.fd
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .ok_or_else(|| PassRefused::Spent.into())
    }

    /// A copy of the descriptor to send to the holder (ADR-0162 (b) step 1b), close-on-exec; this value keeps its own. A start the
    /// holder refuses never touched the pipe, so the node's own start can still pass it; once one has started, [`PassedFd::close`].
    pub fn share(&self) -> io::Result<TerminalHandle> {
        #[cfg(unix)]
        {
            let guard = self.fd.lock().unwrap_or_else(|e| e.into_inner());
            let fd = guard.as_ref().ok_or(PassRefused::Spent)?;
            Ok(TerminalHandle {
                fd: fd.try_clone()?,
            })
        }
        #[cfg(not(unix))]
        {
            Err(PassRefused::Unsupported.into())
        }
    }

    /// Closes this process's copy: a start used it, or no start may (an ambiguous one). Later starts with it are `Spent`.
    pub fn close(&self) {
        #[cfg(unix)]
        drop(self.fd.lock().unwrap_or_else(|e| e.into_inner()).take());
    }
}

/// A variable's name: not empty, no `=`, no NUL.
fn variable_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('=') && !name.contains('\0')
}

/// Overwrites `bytes` with zeros (best effort: copies made before are not reached).
fn zero(bytes: &mut [u8]) {
    for b in bytes.iter_mut() {
        // SAFETY: a write of one byte of `bytes` in place; volatile so it is not dropped as dead.
        unsafe { std::ptr::write_volatile(b, 0) };
    }
}

/// ADR-0162 (b) step 1b, the holder's side: the descriptor that came beside a node's passing start, as a [`PassedFd`] for its start.
/// Only the read end of a pipe is taken (`fstat` says a FIFO, the access mode read-only); anything else is `Kind`, and the name must
/// be a variable's (`Name`). A refused descriptor is closed when this returns.
pub fn pass_received(env: &str, handle: TerminalHandle) -> io::Result<PassedFd> {
    if !variable_name(env) {
        return Err(PassRefused::Name.into());
    }
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let fd = handle.fd;
        // SAFETY: fstat fills the struct it is given; fcntl(F_GETFL) only reads flags.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        let fifo = unsafe { libc::fstat(fd.as_raw_fd(), &mut st) } == 0
            && st.st_mode & libc::S_IFMT == libc::S_IFIFO;
        let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) };
        if !fifo || flags < 0 || flags & libc::O_ACCMODE != libc::O_RDONLY {
            return Err(PassRefused::Kind.into());
        }
        Ok(PassedFd {
            env: env.to_string(),
            fd: std::sync::Arc::new(std::sync::Mutex::new(Some(fd))),
        })
    }
    #[cfg(not(unix))]
    {
        let _ = handle;
        Err(PassRefused::Unsupported.into())
    }
}

/// Why bytes were not passed, the error inside an [`io::Error`] from [`pass_bytes`] or a start given [`PassedFd`]. A start refused
/// for one of these started nothing; it never falls back to the environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassRefused {
    /// Over [`MAX_PASSED`], or empty.
    Size,
    /// The pipe took fewer bytes than were given without waiting: a pipe buffer smaller than [`MAX_PASSED`], which macOS can hand
    /// out under kernel memory pressure. Refused, never cut short.
    Full,
    /// The variable's name is empty or holds `=` or NUL.
    Name,
    /// A start already took this descriptor.
    Spent,
    /// What came beside a passing start is not the read end of a pipe (the holder's check, step 1b).
    Kind,
    /// This system passes none: Windows, where a confined agent is refused `OpenProcess` on the others and so cannot read their
    /// environment (t-4728); a login stays in the environment there.
    Unsupported,
}

impl std::fmt::Display for PassRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Size => "pass_size",
            Self::Full => "pass_full",
            Self::Name => "pass_name",
            Self::Spent => "pass_spent",
            Self::Kind => "pass_kind",
            Self::Unsupported => "pass_unsupported",
        })
    }
}

impl std::error::Error for PassRefused {}

impl From<PassRefused> for io::Error {
    fn from(r: PassRefused) -> Self {
        let kind = match r {
            PassRefused::Unsupported => io::ErrorKind::Unsupported,
            _ => io::ErrorKind::InvalidInput,
        };
        io::Error::new(kind, r)
    }
}

/// ADR-0162 (b): `bytes` in a pipe for one start to pass as an inherited descriptor named by the variable `env` ([`PassedFd`]). The
/// pipe is close-on-exec here, so no other start of this process inherits it; the bytes are written whole and the write end closed
/// before this returns. `bytes` is overwritten with zeros once written (best effort: copies the allocator or the caller made before
/// are not reached). Refused, never truncated, over [`MAX_PASSED`].
pub fn pass_bytes(env: &str, mut bytes: Vec<u8>) -> io::Result<PassedFd> {
    let made = pass_checked(env, &bytes);
    zero(&mut bytes);
    made
}

fn pass_checked(env: &str, bytes: &[u8]) -> io::Result<PassedFd> {
    if !variable_name(env) {
        return Err(PassRefused::Name.into());
    }
    if bytes.is_empty() || bytes.len() > MAX_PASSED {
        return Err(PassRefused::Size.into());
    }
    #[cfg(unix)]
    {
        Ok(PassedFd {
            env: env.to_string(),
            fd: std::sync::Arc::new(std::sync::Mutex::new(Some(unix::pipe_holding(bytes)?))),
        })
    }
    #[cfg(not(unix))]
    {
        Err(PassRefused::Unsupported.into())
    }
}

/// Whether an inherited variable `name` is one [`PtyConfig::env_remove`] leaves out (on Windows names compare without case).
pub fn env_removed(name: &std::ffi::OsStr, patterns: &[String]) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    let eq = |a: &str, b: &str| {
        if cfg!(windows) {
            a.eq_ignore_ascii_case(b)
        } else {
            a == b
        }
    };
    patterns.iter().any(|p| match p.strip_suffix('*') {
        Some(prefix) => {
            name.len() >= prefix.len()
                && name.is_char_boundary(prefix.len())
                && eq(&name[..prefix.len()], prefix)
        }
        None => eq(name, p),
    })
}

/// ADR-0050 Amendment D (t-10581): one node-written hook settings file a confined Windows run may read. The node names its protected
/// hooks folder and the file below it; the platform opens both by handle without following a reparse point, gives the run's restricting
/// SID read access to the file and traversal on the folders on the way (never listing, writing, renaming or changing them), records
/// that in `journal` before any change, and takes it back once the run's job has ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HookSettings {
    /// The node's own hooks folder (owner-only), opened from its parent by handle.
    pub root: PathBuf,
    /// Below `root`, one name per step: folders, then the file (for the node: `["<agent>.json"]`).
    pub names: Vec<String>,
    /// The owner-only folder of the grant journal, in the node's home and apart from `root`; made owner-only when missing.
    pub journal: PathBuf,
}

/// t-11636 slice 4b: `e`, a hook settings grant that failed, as the error [`hook_grant_refused`] recognises: the node's own start
/// (conpty) and the kept start (`KeptConfinement::grant_hook_settings`) both answer it, so a start whose grant was refused is made once
/// more without its hooks file in either case.
pub fn hook_grant_refusal(e: io::Error) -> io::Error {
    io::Error::other(HookGrantRefused(e))
}

/// Whether a start failed because its [`HookSettings`] grant could not be made (Windows): nothing of the program ran, and the caller
/// may start it again without the settings file (ADR-0050 Amendment D, "the launch uses screen detection without the settings
/// argument"). `false` for every other failure, and always elsewhere.
pub fn hook_grant_refused(e: &io::Error) -> bool {
    e.get_ref()
        .is_some_and(|inner| inner.is::<HookGrantRefused>())
}

/// t-10581 S3: one record the hook settings grant journal keeps ([`hook_grants_kept`]): the agent's SID, the process holding its
/// job where the record names one, and why it is kept, as a stable code: `holder-running` (that process still runs: a live run of the
/// node, or an older node still ending), `awaiting-sweep` (it is gone; the next start of the node takes the grant back),
/// `objects-changed` (its job is over but its file or folder is not the one granted any more), `version-1` (a record that names no
/// holder, never proven over) or `unreadable`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptHookGrant {
    pub sid: String,
    pub holder: Option<u32>,
    pub reason: &'static str,
}

/// t-10581 S3 (ADR-0050 Amendment D): the records the hook settings grant journal in `journal` keeps, read only, for `agora doctor`.
/// Empty where there is no journal, and elsewhere than Windows.
pub fn hook_grants_kept(journal: &std::path::Path) -> Vec<KeptHookGrant> {
    #[cfg(windows)]
    {
        winconfine::hook_grants_kept(journal)
    }
    #[cfg(not(windows))]
    {
        let _ = journal;
        Vec::new()
    }
}

/// ADR-0050 Amendment F: one program tree the program readers file keeps ([`program_reads_kept`]); `complete` is false for a grant
/// that was started and not seen through (granted again at the next confined start that reads it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptProgramRead {
    pub path: PathBuf,
    pub complete: bool,
}

/// ADR-0050 Amendment F: the program trees the program readers file `file` keeps open to every confined agent, read only, for
/// `agora doctor`. Empty where there is no file, and elsewhere than Windows.
pub fn program_reads_kept(file: &std::path::Path) -> io::Result<Vec<KeptProgramRead>> {
    #[cfg(windows)]
    {
        winconfine::program_reads_kept(file)
    }
    #[cfg(not(windows))]
    {
        let _ = file;
        Ok(Vec::new())
    }
}

/// What [`forget_program_reads`] did with each tree on the list: its entry taken off, the folder gone (dropped from the list), another
/// folder now under the recorded name (dropped, left alone), or the entry could not be taken off (kept on the list).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ProgramReadsForgotten {
    pub forgotten: Vec<PathBuf>,
    pub gone: Vec<PathBuf>,
    pub replaced: Vec<PathBuf>,
    pub failed: Vec<PathBuf>,
}

/// ADR-0050 Amendment F, 4 (`agora confinement forget-programs`): takes the program readers SID's entry off every tree the file
/// `file` lists, each opened as itself and checked to be the folder recorded. Refused with `WouldBlock` while a confined agent of a
/// running node may still read them. Nothing to do elsewhere than Windows.
pub fn forget_program_reads(file: &std::path::Path) -> io::Result<ProgramReadsForgotten> {
    #[cfg(windows)]
    {
        winconfine::forget_program_reads(file)
    }
    #[cfg(not(windows))]
    {
        let _ = file;
        Ok(ProgramReadsForgotten::default())
    }
}

/// What [`sweep_hook_grants`] did: the grants it took back, and the records it kept.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct HookSweep {
    pub cleaned: usize,
    pub kept: usize,
}

/// ADR-0050 Amendment D (t-10581 S2): the node's startup sweep of its hook settings grants (Windows; nothing elsewhere). Called once
/// at start, before any confined launch, with the node's hooks folder and grant journal ([`HookSettings`]). A grant whose run's job is
/// proven over (its holding process is gone) is taken back from exactly the recorded objects; everything not proven or not the same
/// object any more is kept, and its SID gets no new grant.
pub fn sweep_hook_grants(
    root: &std::path::Path,
    journal: &std::path::Path,
) -> io::Result<HookSweep> {
    #[cfg(windows)]
    {
        winconfine::sweep_hook_grants(root, journal)
    }
    #[cfg(not(windows))]
    {
        let _ = (root, journal);
        Ok(HookSweep::default())
    }
}

/// The inner error of a start refused for its hook settings grant ([`hook_grant_refused`]): why, as the system said it.
#[derive(Debug)]
pub struct HookGrantRefused(pub io::Error);

impl std::fmt::Display for HookGrantRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "hook settings grant refused: {}", self.0)
    }
}

impl std::error::Error for HookGrantRefused {}

/// File-system confinement for a process and everything it starts: it may read (and run programs from) `read` and `write`, and
/// create, change and remove files only below `write`. Everything else is denied. Paths that do not exist on this machine are skipped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sandbox {
    pub read: Vec<PathBuf>,
    pub write: Vec<PathBuf>,
    /// No network but the loopback interface and the unix sockets below `sockets` and `write` (ADR-0047 `worktree-offline`), as
    /// [`offline_confinement`] says for this machine (Linux: no TCP at all, loopback included, and UDP left open).
    /// Refused where [`offline_supported`] is false.
    pub offline: bool,
    /// The agent's own unix sockets (its mesh socket; offline, also its private temp folder): reachable even below `deny`, and the
    /// only ones reachable when `offline`.
    pub sockets: Vec<PathBuf>,
    /// ADR-0083: the confined process may connect to unix sockets only below `sockets` (and the system's name resolver where the OS
    /// has one), not to an ssh-agent, a session bus, a docker daemon or a tmux server of the user. Where [`socket_confinement`] says
    /// `Full` (macOS; Linux with Landlock ABI 9 or newer; Windows while its confinement is on, where the restricted token refuses every pipe and socket not granted to the
    /// agent, and an AF_UNIX socket file in `sockets` is granted for the run, ADR-0083 Amendment A) every other pathname and abstract
    /// socket is refused; `AbstractOnly` (Linux with Landlock ABI 6 to 8) refuses abstract sockets made outside the agent's own
    /// domain and leaves pathname sockets as they are; `None` (older kernels, Windows with its confinement off) enforces nothing, and
    /// the caller must not pretend it does.
    pub confine_sockets: bool,
    /// The node's own folders and files (its data, identity, logs, control socket, other agents' mesh sockets): never read or written,
    /// and no unix socket below them connected to, even when they sit below an allowed folder (a node home under `/tmp`), except
    /// `sockets` and the dedicated generated Git file, including paths that do not exist yet when the agent starts.
    /// Enforced on macOS only (Seatbelt can say "except");
    /// Linux and Windows ignore it, so there a node home below an allowed folder stays reachable by file rights: on Linux the node
    /// refuses to start an agent whose grants contain the control token file (ADR-0082) or any of these paths
    /// ([`PROTECTED_PATHS_BY_REFUSAL`], #1114), and the platform checks the grants it opens against them again (`closed`, #1150); Windows keeps the files out by its own ACLs (see `docs/security/threat-model.md`, T16).
    pub deny: Vec<PathBuf>,
    /// Where [`PROTECTED_PATHS_BY_REFUSAL`] holds (Linux): the paths the node checked no `read` or `write` grant reaches before the
    /// start (its control token, its folder of stored secrets, the paths it keeps closed and its data folder). Checked again on each
    /// grant as it is opened for the kernel (#1150): a grant whose opened file or folder is one of them, or a folder above one, refuses
    /// the start ([`SandboxRefusal::ProtectedPathReachable`]), so a grant swapped for a link after the node's check cannot reach them.
    /// Ignored elsewhere. A grant whose opened file or folder lies below one of these folders refuses the start too, unless its own
    /// path is spelled below that folder (the node's openings there: the agent's worktree, its runner folder, its hooks file) or what
    /// was opened lies in one of [`Self::closed_links_ok`] (#1146): a grant spelled elsewhere and swapped for a link into the node's
    /// folders after the node's check is refused on what was opened.
    pub closed: Vec<PathBuf>,
    /// The folders below `closed` a grant spelled elsewhere may lead into through a user's own link (the node's installed agents and
    /// its worktrees, #1146). Linux only, as `closed`.
    pub closed_links_ok: Vec<PathBuf>,
    /// The folders below `deny` the agent may use after all (the worktree the node made for it). Each is reopened only while it is a
    /// real folder whose own name is not a symbolic link: an agent that swapped its worktree for a link to the node's home would
    /// otherwise have the home opened at its next start. A `read` or `write` entry that resolves below `deny` is never opened.
    /// macOS only, as `deny`.
    pub reopen: Vec<PathBuf>,
    /// The node-generated Git configuration (ADR-0098). This grant reads an exact file, including
    /// under a protected directory. Unlike a worktree exception, it grants no writes or listing.
    pub git_config: Option<PathBuf>,
    /// ADR-0050 Amendment D (t-10581): the run's own hook settings file, read only, granted by handle for as long as the run's job
    /// lives. Windows only (Linux and macOS read it through `read`, ADR-0118 decision 8); ignored elsewhere. A grant that cannot be made
    /// fails the start with [`hook_grant_refused`] before the program runs anything, so the caller can start it without the file.
    pub hook_settings: Option<HookSettings>,
    /// Of `read`, the paths the node itself named for this agent (its shared servers' file and skills folder, its hooks file, its mesh
    /// configuration): files and folders it wrote below its own folders. macOS reopens each after `deny`, read only (contents and
    /// metadata, with the metadata of the folders on the way), as it does `git_config`, while the walk to it meets no link the agent
    /// could have made; any other `read` entry below `deny` stays left out (#545). Elsewhere `read` grants them already.
    pub node_reads: Vec<PathBuf>,
    /// Folders read on themselves and their direct files only, never below (a bare-named program's own folder). Windows grants each of
    /// these objects an entry of its own, without walking a tree: a folder holding a large tree (npm's global folder) would otherwise
    /// cost a walk of that tree at every start and stop. Ignored elsewhere, where bare names add no folder ([`program_file`]).
    pub read_here: Vec<PathBuf>,
    /// Of `read`, the program trees (a program named by path: its folder; an npm command shim: the one package it runs), which the
    /// node has judged as a program's own folder. ADR-0050 Amendment F: Windows grants each to the machine's program readers SID once
    /// and keeps it ([`Self::program_readers`]), so its tree is walked at the first confined start only; one that cannot be kept (a
    /// folder at, below or above a `write` grant, a link, a tree the user may not change) is granted to the run as any `read` is.
    /// Ignored elsewhere, where `read` grants them.
    pub programs: Vec<PathBuf>,
    /// ADR-0050 Amendment F: the node's owner-only file holding the machine's program readers SID and the trees granted to it, made at
    /// the first confined start that keeps one. `None` grants `programs` to the run, as before. Windows only.
    pub program_readers: Option<PathBuf>,
}

impl Sandbox {
    /// Files only: read `read`, write below `write`; the network is not restricted.
    pub fn new(read: Vec<PathBuf>, write: Vec<PathBuf>) -> Self {
        Self {
            read,
            write,
            ..Self::default()
        }
    }

    /// The file that can be named in the sandbox and in the launch environment.
    pub fn git_config_file(&self) -> Option<PathBuf> {
        let path = self.git_config.as_deref()?;
        path.to_str()?;
        if !path.is_absolute() || !std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
        {
            return None;
        }
        #[cfg(target_os = "macos")]
        {
            macos::git_config_path(path)
        }
        #[cfg(windows)]
        {
            // Git for Windows ignores verbatim paths in GIT_CONFIG_GLOBAL. If the same
            // file has no ordinary spelling, the generated configuration is optional.
            let plain = canonicalize_plain(path).ok()?;
            if matches!(plain.components().next(), Some(std::path::Component::Prefix(p)) if p.kind().is_verbatim())
            {
                return None;
            }
            Some(plain)
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            Some(path.to_path_buf())
        }
    }
}

/// The settings copied by the node take precedence over ambient Git environment overrides.
pub fn git_config_env(file: &std::path::Path) -> [(String, String); 4] {
    [
        ("GIT_CONFIG_COUNT".into(), "0".into()),
        ("GIT_CONFIG_PARAMETERS".into(), String::new()),
        (
            "GIT_CONFIG_GLOBAL".into(),
            file.to_string_lossy().into_owned(),
        ),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
    ]
}

/// True where a [`Sandbox`] is enforced by per-agent folder permissions (Windows, ADR-0050) rather than by a rule list the kernel
/// reads. There the node hands an agent only its worktree, its own Git admin folder, the shared `objects/` and `refs/`, and a private
/// temp folder, and leaves the rest of the shared Git folder (config, hooks) read-only. Callers use this instead of a `cfg`.
pub const NARROW_GIT_WRITES: bool = cfg!(windows);

/// How long the node's read-only look for a task's checkpoint in a checkout may take, all its Git starts together (one per commit, the
/// branch, the remotes). Windows starts a process far more slowly: on a loaded Windows 11 machine (measured 2026-12-24) one `git rev-parse` took
/// about 1.8 s through Git for Windows' `cmd\git.exe`, so three starts ran out of 3 s. Capped by the hub's wait for this look on a
/// shared board (`PROBE_WAIT` in agora-hub `server/task_transfer.rs`, 5 s, which a hub not yet updated keeps): past it the person
/// hears "machine silent" instead of why. [`GIT_LOOK_DEADLINE_LONGEST`] is what a hub's wait has to cover.
pub const GIT_LOOK_DEADLINE: std::time::Duration = if cfg!(windows) {
    GIT_LOOK_DEADLINE_LONGEST
} else {
    std::time::Duration::from_secs(3)
};
/// [`GIT_LOOK_DEADLINE`] on the operating system where it is longest (Windows).
pub const GIT_LOOK_DEADLINE_LONGEST: std::time::Duration = std::time::Duration::from_secs(4);
/// How long a hand-on's fetch of a missing checkpoint may take (`task.checkpoint_fetch`, ADR-0156 slice 3), its ten or so Git starts
/// and the network together. Capped by the hub's wait for the node's answer to a routed command (`COMMAND_DEADLINE` in agora-hub
/// `server/client.rs`, 30 s), which holds a look, this fetch and a second look ([`GIT_FETCH_DEADLINE_LONGEST`]).
pub const GIT_FETCH_DEADLINE: std::time::Duration = if cfg!(windows) {
    GIT_FETCH_DEADLINE_LONGEST
} else {
    std::time::Duration::from_secs(3)
};
/// [`GIT_FETCH_DEADLINE`] on the operating system where it is longest (Windows).
pub const GIT_FETCH_DEADLINE_LONGEST: std::time::Duration = std::time::Duration::from_secs(10);

/// Git for Windows needs core.longpaths to reach the same checkout paths as the node.
pub const GIT_NEEDS_LONG_PATHS: bool = cfg!(windows);

/// True where a confined agent may write only the parts of its checkout's shared Git folder a commit needs (`objects`, `refs`,
/// `logs/refs`, its own worktree admin folder; on macOS also `packed-refs` and its `packed-refs.*` siblings) and not `config`, `hooks`
/// or `info`: a planted config or hook would run in the user's own git and the node's. Everywhere confinement exists since G018 (Linux
/// gave the whole shared folder before). On Linux a new file cannot be granted in a folder without the folder's tree, so git's
/// `packed-refs.lock` cannot be made there and a confined agent cannot delete a branch or tag. Callers use this instead of a `cfg`.
pub const GIT_CONFIG_READ_ONLY: bool = cfg!(any(windows, target_os = "macos", target_os = "linux"));

/// True where the node's control socket needs a token because the system gives a confined agent no other barrier to it (ADR-0082):
/// Linux, whose Landlock rules do not restrict connecting to a pathname socket. macOS closes the node's home in the Seatbelt profile
/// and Windows refuses the pipe to a restricted token. Callers use this instead of a `cfg`.
pub const CONTROL_TOKEN_REQUIRED: bool = cfg!(target_os = "linux");

/// True where [`Sandbox::deny`] is kept only by the node refusing the start (#1114): Linux, whose Landlock rules can only allow, so a
/// node path below a folder an agent is given (a `--data` under `/tmp`, `/var` or `/opt`) would be open to it. There the node refuses
/// to start a confined agent whose read or write grants reach one of its own paths, and the platform checks each grant again as it
/// opens it for Landlock ([`Sandbox::closed`], #1150). macOS enforces `deny` in the Seatbelt profile. On
/// Windows the check does not run either: there the node's files are out of reach when their ACLs leave the agent's restricted token
/// out (the default folders under the user's profile; a data folder that `Users` may read is not checked, #1114). Callers use this
/// instead of a `cfg`.
pub const PROTECTED_PATHS_BY_REFUSAL: bool = cfg!(target_os = "linux");

/// T16: whether a confined process can have the system open a URL (a browser) for it. Not on macOS, whose Seatbelt profile denies
/// `lsopen`, so a confined agent's own browser sign-in cannot work there (the node offers only terminal sign-in methods then, t-606).
/// Linux and Windows do not close it. Callers use this instead of a `cfg`.
pub const CONFINED_OPENS_URLS: bool = !cfg!(target_os = "macos");

/// ADR-0133 decision 4: the system's own `curl`, looked for in fixed places only (never through `PATH`, which an agent's tool may
/// have extended with a project's folders): `/usr/bin`, `/bin`, `/usr/local/bin`, `/opt/homebrew/bin` on Unix, the system folder on
/// Windows. `None` when it is in none of them.
pub fn system_curl() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    let places = windows::system_dir()
        .map(|d| d.join("curl.exe"))
        .into_iter()
        .collect::<Vec<_>>();
    #[cfg(not(windows))]
    let places = [
        "/usr/bin/curl",
        "/bin/curl",
        "/usr/local/bin/curl",
        "/opt/homebrew/bin/curl",
    ]
    .iter()
    .map(std::path::PathBuf::from)
    .collect::<Vec<_>>();
    places.into_iter().find(|p| p.is_file())
}

/// ADR-0133 decision 4: the whole environment a system program started with a cleared one needs to work: nothing on Unix; on Windows
/// `SystemRoot` (its sockets need it), taken from the system itself, not from the inherited environment.
pub fn system_env() -> Vec<(String, String)> {
    #[cfg(windows)]
    {
        windows::system_dir()
            .and_then(|d| d.parent().map(|r| r.display().to_string()))
            .map(|root| vec![("SystemRoot".to_string(), root)])
            .unwrap_or_default()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// What a flow's check gets on top of [`system_env`] and `PATH`/`HOME` in its otherwise cleared environment (ADR-0169 decision 4): on
/// Windows the node's own `USERPROFILE`, `APPDATA`, `LOCALAPPDATA`, `PATHEXT`, `COMSPEC`, `CARGO_HOME`, `RUSTUP_HOME`, `SystemDrive`,
/// `windir`, the program folders (`ProgramData`, `ProgramFiles`, `ProgramFiles(x86)`, `ProgramW6432`) and, unless the check is
/// `confined`, `TEMP` and `TMP`. Without them a check cannot work with `cargo` (no temporary folder: it falls back to `C:\Windows` and is
/// denied; no way to find the MSVC linker), `rustup`, `.cmd` shims or anything that starts `COMSPEC`. A confined process is never pointed
/// at the node's own temporary folder. Values come from the node's own environment, never from an agent or a flow; a name the node does
/// not have is left out. Nothing on Unix.
pub fn check_env(confined: bool) -> Vec<(String, std::ffi::OsString)> {
    #[cfg(windows)]
    {
        windows::check_env(confined)
    }
    #[cfg(not(windows))]
    {
        let _ = confined;
        Vec::new()
    }
}

/// ADR-0118 decision 8: whether a confined agent can be given one exact file the node wrote below its own folders, read only (its hooks
/// file): Linux, where a Landlock grant below a closed folder opens just that file (the node refuses only a grant at or above one of its
/// folders, #1114), and macOS, where the Seatbelt profile reopens the node's own grants ([`Sandbox::node_reads`]) after the deny on its
/// folders (measured on macOS 27.2.1 with a confined agent's hooks file). Windows grants it by handle instead
/// ([`HOOK_SETTINGS_BY_HANDLE`]).
/// Callers use this instead of a `cfg`.
pub const NODE_FILE_GRANT_WHEN_CONFINED: bool = cfg!(any(target_os = "linux", target_os = "macos"));

/// ADR-0050 Amendment D (t-10581 S3): whether a confined agent is given its hooks file through [`Sandbox::hook_settings`], granted by
/// handle for as long as its run lives: Windows. A start whose grant is refused fails with [`hook_grant_refused`], and the caller
/// starts it once more without the file.
pub const HOOK_SETTINGS_BY_HANDLE: bool = cfg!(windows);

/// ADR-0118 step 4: whether a hooks file's commands, quoted for a POSIX shell, are run by one here: Unix. On Windows a hooks file is
/// written only for a kind whose manifest says the tool runs its hooks in Git Bash (`[hooks] windows_shell = "git_bash"`, t-5183),
/// and only when the node finds that Git Bash as it does for the status line ([`status_line_shell`]).
pub const HOOK_COMMANDS_POSIX: bool = cfg!(unix);

/// t-2847: the TLS library a confined agent's git is told to use (`http.sslBackend` in the configuration the node writes for it,
/// ADR-0078), or `None` to leave git's own choice. Windows: `openssl`. Git for Windows uses Windows' own TLS (schannel) by default, and
/// schannel refuses every caller with a restricted token (its package lacks `SECPKG_FLAG_RESTRICTED_TOKENS`, unlike NTLM and
/// Kerberos), so a confined agent's `git fetch` over HTTPS failed with `SEC_E_NO_CREDENTIALS`. Git for Windows ships OpenSSL beside
/// it, which needs nothing from the token; it trusts Git's own CA bundle, not the Windows certificate store. Elsewhere git has one TLS
/// library and works confined. A git without OpenSSL refuses HTTPS only, as it did; its local commands are unaffected.
pub const CONFINED_GIT_SSL_BACKEND: Option<&str> =
    if cfg!(windows) { Some("openssl") } else { None };

/// ADR-0118 step 5 (t-2569): the shell a tool runs a command hook in, so the node quotes the hook's command for it: a POSIX shell,
/// Git Bash on Windows (POSIX quoting, the program's path written with `/` and without `\\?\`; t-5183), or PowerShell (single quotes,
/// started with `&`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookShell {
    Posix,
    GitBash,
    PowerShell,
}

/// The shell a tool will run such a hook in here: [`HookShell::Posix`] on Unix. On Windows only when the kind's manifest says the tool
/// runs its hooks in PowerShell when it finds one (`windows_powershell`, `[hooks] windows_shell = "powershell"`) and one is there where
/// Codex 0.174.0 looks (`pwsh.exe`, then `powershell.exe`, each on `PATH` and then in its standard folder); else `None`, as the tool
/// would fall back to `cmd.exe`, which reads neither quoting.
pub fn hook_shell(windows_powershell: bool) -> Option<HookShell> {
    if HOOK_COMMANDS_POSIX {
        let _ = windows_powershell;
        return Some(HookShell::Posix);
    }
    if !windows_powershell {
        return None;
    }
    #[cfg(windows)]
    {
        windows::hook_powershell_found().then_some(HookShell::PowerShell)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// ADR-0091 step 4 (t-823): the shell a tool runs its status line command in, so the node quotes the command for it and the reporter
/// runs the person's own chained status line in the same kind of shell. Unix: a POSIX `sh`. Windows: Git Bash when the tool would
/// find one, else PowerShell (each with the full path of its program).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusLineShell {
    Posix,
    GitBash(std::path::PathBuf),
    PowerShell(std::path::PathBuf),
}

impl StatusLineShell {
    /// The person's own status line `script`, started in this kind of shell as the tool would have started it: `sh -c` or `bash -c`
    /// with the script as one argument, or PowerShell's `-EncodedCommand`, so no second shell reads the script's quoting. `None` for
    /// PowerShell off Windows.
    pub fn chain_command(&self, script: &str) -> Option<std::process::Command> {
        let shell = match self {
            Self::Posix => std::path::Path::new("sh"),
            Self::GitBash(exe) => exe.as_path(),
            Self::PowerShell(exe) => {
                #[cfg(windows)]
                {
                    return Some(windows::status_line_powershell(exe, script));
                }
                #[cfg(not(windows))]
                {
                    let _ = exe;
                    return None;
                }
            }
        };
        let mut cmd = std::process::Command::new(shell);
        cmd.args(["-c", script]);
        Some(cmd)
    }
}

/// What a program file says of itself in its version information (t-19338), read from the file: nothing is started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramVersion {
    pub product: String,
    /// Major, minor and patch.
    pub version: [u32; 3],
}

/// [`ProgramVersion`] of the file `program`; `None` where it has none, cannot be read, or anywhere but on Windows.
pub fn program_version(program: &std::path::Path) -> Option<ProgramVersion> {
    #[cfg(windows)]
    {
        windows::program_version(program)
    }
    #[cfg(not(windows))]
    {
        let _ = program;
        None
    }
}

/// The shell a tool will run a status line command in here: [`StatusLineShell::Posix`] on Unix. On Windows only when the kind's
/// manifest says how the tool picks its Git Bash (`windows_enabled`, `[status_line] windows_bash_env`): the program that variable names
/// (`bash_override`, when it is an absolute path to a `bash` or `sh` program; any other value gives `None`, as the tool's own choice
/// is then not known), else Git for Windows, else PowerShell; `None` when none is found.
pub fn status_line_shell(
    windows_enabled: bool,
    bash_override: Option<&std::ffi::OsStr>,
) -> Option<StatusLineShell> {
    if HOOK_COMMANDS_POSIX {
        let _ = bash_override;
        return Some(StatusLineShell::Posix);
    }
    if !windows_enabled {
        return None;
    }
    #[cfg(windows)]
    {
        windows::status_line_shell(bash_override)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Whether this build has the terminal holder (ADR-0079): Unix, and Windows since M2.6 (the terminal travels inside the link frame,
/// [`TERMINAL_IN_BAND`]). Where it is `false` nothing starts one, and the node runs its agents itself.
pub const HOLDER_BUILT: bool = cfg!(any(unix, windows));

/// Whether a held terminal travels to the node inside a holder-link frame (M2.6, the link's `StartedRef`/`TerminalRef`): on Windows,
/// as a reference to handles the holder duplicated into the node ([`TerminalHandle::export_to`], [`TerminalHandle::import`]). On Unix
/// the master travels beside the frame (`SCM_RIGHTS`) and those tags are never sent.
pub const TERMINAL_IN_BAND: bool = cfg!(windows);

/// ADR-0160 Amendment D (t-11636 slice 3): whether this system's holder makes a kept confined start (`StartKept`): Windows. Where it is
/// `false` the holder answers `StartKept` `NotHere`, and [`SuspendedStart`] refuses with `Unsupported`.
pub const HOLDER_KEEPS_START: bool = cfg!(windows);

/// ADR-0162 (b): whether a descriptor can travel to the holder beside a holder-link frame (`SCM_RIGHTS`), so a held start can pass a
/// login on one ([`PassedFd::share`]). Unix: yes. Windows: no (t-4728), so a held start there keeps the login in the environment
/// whatever link version the holder speaks.
pub const PASSES_DESCRIPTORS: bool = cfg!(unix);

/// ADR-0160 Amendment A: the most descriptors one message carries beside its bytes ([`LocalStream::send_with_descriptors`]): a
/// confined pipe start's image, step socket, stdin, stdout and stderr.
pub const MAX_BESIDE: usize = 5;

/// ADR-0137: whether the node takes only a holder that proves it holds the key in the owner-only `run` folder (holder link version 3).
/// Windows: yes, since a pipe name is global and nothing else proves who serves it. Unix: a holder of an older version is still taken
/// up for one release, the socket being in that folder already.
pub const HOLDER_PROOF_REQUIRED: bool = cfg!(windows);

/// The most bytes a terminal reference in a holder-link frame may have (M2.6). Its layout is the platform's own; a longer one is
/// refused before it is read.
pub const TERMINAL_REF_MAX: usize = 64;

/// ADR-0134 Amendment A: a confined agent can be granted its own account folder (Linux: one more Landlock path; macOS: a write reopened
/// after the deny on the node's home; Windows: an entry for the agent's SID, recorded in the confinement ledger before it is added and
/// taken back when the agent ends, as for its worktree). `false` elsewhere: a confined launch with an account is refused there.
pub const ACCOUNT_FOLDER_GRANT: bool = cfg!(any(target_os = "linux", target_os = "macos", windows));

/// The device files a confined agent may write (and so read), as the node grants them every agent. Linux (G014): only these, never all of
/// `/dev`: a grant that reaches `/dev/pts` opens every terminal of the user to the agent (another agent's, the person's own shells), to
/// read what is typed there and write into it. The agent's own terminal is granted by itself at its start (a rule made from the PTY,
/// not a path), so `/dev/stdout` and `/dev/stderr` work; a program that makes a terminal of its own (`script`, `tmux`, `expect`)
/// needs `/dev/pts` granted by the owner (`sandbox.write = /dev/pts`, [`reaches_terminals`]), which reopens them all to that agent.
/// macOS: `/dev` as before (its Seatbelt profile is checked on its own).
#[cfg(target_os = "linux")]
pub const SANDBOX_DEVICE_WRITES: &[&str] = &[
    "/dev/null",
    "/dev/zero",
    "/dev/full",
    "/dev/random",
    "/dev/urandom",
    "/dev/tty",
    "/dev/ptmx",
    "/dev/shm",
];
#[cfg(not(target_os = "linux"))]
pub const SANDBOX_DEVICE_WRITES: &[&str] = &["/dev"];

/// Whether the confined agents of one user share POSIX shared memory (`/dev/shm` in [`SANDBOX_DEVICE_WRITES`]): one can then read or
/// replace another's shared-memory objects (`agora doctor`, `confined-shared-shm`; ADR-0151 proposes a private one per agent).
pub fn confined_agents_share_shm() -> bool {
    SANDBOX_DEVICE_WRITES.contains(&"/dev/shm")
}

/// G014: whether a confinement grant at `path` reaches the terminals of the user (on Linux `/dev/pts`, a folder above it, or a terminal
/// in it), which lets a confined agent read and write every other terminal of the user. `false` where [`SANDBOX_DEVICE_WRITES`] grants
/// `/dev` whole anyway.
pub fn reaches_terminals(path: &std::path::Path) -> bool {
    let pts = std::path::Path::new("/dev/pts");
    if cfg!(target_os = "linux") {
        pts.starts_with(path) || path.starts_with(pts)
    } else if cfg!(target_os = "macos") {
        // macOS has no `/dev/pts`: the line is the owner's opt-in, the same words as on Linux, and the profile then leaves its
        // terminals open (`macos.rs`, `TTY_DENY`). `/dev` alone is narrowed to its device files there, so it reaches none.
        path.starts_with(pts)
    } else {
        false
    }
}

/// True where a confined agent gets a temp folder of its own (`TMPDIR`, `TEMP`, `TMP` point at it): on macOS the per-user temp folder
/// is private to the sandbox and on Windows the profile's is out of reach, so without one compilers and `mktemp` fail. On Linux the
/// shared `/tmp` is writable to the agent instead. Callers use this instead of a `cfg`.
pub const PRIVATE_TEMP: bool = cfg!(any(windows, target_os = "macos"));

/// The folder the private temp folders of confined agents are made in ([`PRIVATE_TEMP`]): the node's own temp folder. On macOS every
/// confined agent may also write the whole of `/tmp`, so a node whose temp folder lies there takes the system's folder for this user
/// instead. `None` when there is no such folder: an agent then gets no private temp folder, rather than one the others can open.
pub fn private_temp_base() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    {
        macos::private_temp_base(std::env::temp_dir(), macos::user_temp_dir)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Some(std::env::temp_dir())
    }
}

/// True when this machine can enforce a [`Sandbox`] (Linux with Landlock). `agora doctor` and the node ask before starting anything.
pub fn sandbox_supported() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::sandbox_supported()
    }
    #[cfg(target_os = "macos")]
    {
        macos::sandbox_supported()
    }
    #[cfg(windows)]
    {
        winconfine::enabled()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        false
    }
}

/// What [`Sandbox::offline`] (ADR-0047 `worktree-offline`) keeps a confined process from on this machine. `agora doctor` says it;
/// the caller may not claim more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfflineConfinement {
    /// Every network connection but to this machine (loopback) and to the unix sockets the process was given (macOS, Seatbelt).
    Full,
    /// t-10728, t-12328: every IP socket but a TCP one (UDP, so the process's own DNS queries and QUIC; ICMP, raw, SCTP, packet and
    /// vsock sockets, and io_uring) is refused, and so is every TCP connection and every port the process binds with `bind`, this machine's
    /// (localhost) too, since the kernel's rules name ports and not addresses. Unix and netlink sockets stay, unix ones as reachable as
    /// [`socket_confinement`] says (a local name service's included), and a TCP socket that listens without `bind` still gets a port
    /// (Linux, Landlock ABI 4 or newer and a seccomp filter; a 32-bit program cannot run).
    NoIp,
    /// Nothing: `worktree-offline` is refused here (Windows, a Linux kernel below Landlock ABI 4 or without seccomp filters, an
    /// architecture other than x86_64 and aarch64, other systems).
    None,
}

/// What [`Sandbox::offline`] can do here ([`OfflineConfinement`]).
pub fn offline_confinement() -> OfflineConfinement {
    #[cfg(target_os = "macos")]
    {
        if macos::sandbox_supported() {
            return OfflineConfinement::Full;
        }
    }
    #[cfg(target_os = "linux")]
    {
        if linux::refuses_network() {
            return OfflineConfinement::NoIp;
        }
    }
    OfflineConfinement::None
}

/// True when this machine can also keep a confined process off the network ([`Sandbox::offline`], as [`offline_confinement`] says):
/// macOS (Seatbelt, loopback and the listed unix sockets stay reachable) and Linux with Landlock ABI 4 or newer and seccomp (no IP
/// socket but a TCP one, and no TCP connection or port). Windows
/// does not, so `worktree-offline` is refused there.
pub fn offline_supported() -> bool {
    offline_confinement() != OfflineConfinement::None
}

/// What [`Sandbox::confine_sockets`] does on this machine (ADR-0083).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocketConfinement {
    /// Every unix socket outside the allow-list is refused (macOS, Seatbelt; Windows, the restricted token, ADR-0083 Amendment A; Linux
    /// with Landlock ABI 9 or newer, where a socket the agent's own processes made stays reachable).
    Full,
    /// Only abstract unix sockets made outside the agent's own sandbox are refused (Linux, Landlock ABI 6 to 8): the X11 abstract
    /// socket, `unix:abstract=` D-Bus. Pathname sockets (an ssh-agent, the session bus, docker, tmux) stay reachable.
    AbstractOnly,
    /// Nothing is refused (older kernels, Windows with its confinement off, other systems).
    None,
}

/// What [`Sandbox::confine_sockets`] can do here. `agora doctor` says it; the caller may not claim more.
pub fn socket_confinement() -> SocketConfinement {
    #[cfg(target_os = "macos")]
    {
        // Measured on a real Mac (macOS 27.2.1, 2026-11-17): own socket open, another closed, the resolver open.
        if macos::sandbox_supported() {
            return SocketConfinement::Full;
        }
    }
    #[cfg(target_os = "linux")]
    {
        // Landlock ABI 9 (Linux 7.1): sockets that are files too, with the scope for abstract ones that ABI 6 brought.
        if linux::refuses_path_sockets() {
            return SocketConfinement::Full;
        }
        if linux::scopes_abstract_sockets() {
            return SocketConfinement::AbstractOnly;
        }
    }
    // ADR-0083 Amendment A, measured on WHITE (2026-12-01): a confined agent's restricted token at Low integrity is refused the user's
    // named pipes, Docker's pipe and an AF_UNIX socket outside its grants, and reaches a socket in its worktree. A connection asks for
    // write access, which the token gets only where a restricting SID may write and the object is labelled Low (the node's grants).
    #[cfg(windows)]
    {
        if winconfine::enabled() {
            return SocketConfinement::Full;
        }
    }
    SocketConfinement::None
}

/// Whether a confined process's rules name the file of a unix socket it may reach, and not its path (Linux, Landlock ABI 9), so a socket
/// bound again at the same path is another one to them: the caller gives the folder it lies in where the socket may be made again.
pub fn socket_rule_names_file() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::refuses_path_sockets()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Whether `path` names a named pipe that the owner's `sandbox.sockets` cannot grant (ADR-0083 Amendment A: Windows grants an AF_UNIX
/// socket file, never another program's pipe). `false` on other systems, which have no such names.
pub fn pipe_path(path: &std::path::Path) -> bool {
    #[cfg(windows)]
    {
        winconfine::pipe_path(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// Whether `sb` can be enforced here as asked: confinement at all, and the network part when it asks for it.
fn enforceable(sb: &Sandbox) -> bool {
    sandbox_supported() && (!sb.offline || offline_supported())
}

/// Why a confined start was refused before the agent ran (ADR-0050 Amendment B). Carried inside the `PermissionDenied` error that
/// [`spawn`] returns, read back with [`sandbox_refusal`]; `token` is the stable `reason` parameter of `agent.sandbox_unavailable`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxRefusal {
    /// A folder the agent would be given (or something below it) lets `Users` or `Everyone` write.
    BroadWriteGrant,
    /// A folder the agent would write could not be labelled for confined agents.
    LabelFailed,
    /// One of the node's own paths it must keep closed (`Sandbox::deny`) is relative or cannot be resolved (macOS; Linux: one of
    /// `Sandbox::closed`, or a folder above it, could not be looked at, #1150).
    ProtectedPathUnresolved,
    /// A file or folder the agent may read or write is, as opened for the kernel, one of the node's own paths (`Sandbox::closed`) or a
    /// folder above one (Linux, #1150: a grant swapped for a link after the node checked it).
    ProtectedPathReachable,
    /// The agent's worktree (`Sandbox::reopen`) is no longer a plain folder: a link, or something else, is in its place (macOS).
    WorktreeNotFolder,
    /// A file or folder the agent may write or read is reached through a symbolic link inside a folder it may write, which it could
    /// have made itself to be given where the link points at its next start (#545, macOS).
    WritableIsLink,
    /// A file the agent may write also has another name elsewhere (a hard link made outside confinement), so writing it would change
    /// that other place too (#571). Windows: a regular file in the agent's worktree, outside `node_modules`, `target` and `.git`, whose
    /// links are made on purpose by package stores and git.
    WritableHasLinks,
    /// Windows (t-817): the agent's SID could not be given its entry on the window station or desktop it would start on (or this
    /// process has none), so its programs that load user32 could not start.
    WindowStationRefused,
    /// Windows (ADR-0050 Amendment F): a folder the agent would write lies in, or holds, a program folder kept open to every confined
    /// agent ([`Sandbox::program_readers`]): what it wrote there would be read by them all, or the programs they run changed.
    ProgramFolderOverlap,
}

impl SandboxRefusal {
    pub fn token(self) -> &'static str {
        match self {
            Self::BroadWriteGrant => "broad_write_grant",
            Self::LabelFailed => "label_failed",
            Self::ProtectedPathUnresolved => "protected_path_unresolved",
            Self::ProtectedPathReachable => "protected_path_reachable",
            Self::WorktreeNotFolder => "worktree_not_folder",
            Self::WritableIsLink => "writable_is_link",
            Self::WritableHasLinks => "writable_has_links",
            Self::WindowStationRefused => "window_station_refused",
            Self::ProgramFolderOverlap => "program_folder_overlap",
        }
    }
}

impl std::fmt::Display for SandboxRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.token())
    }
}

impl std::error::Error for SandboxRefusal {}

/// t-12416: a refusal with the file or folder the check found it at (Windows: [`SandboxRefusal::LabelFailed`] and
/// [`SandboxRefusal::BroadWriteGrant`]). Its `Display` is the reason's token alone, so a log line that prints the error names no path.
#[derive(Clone, PartialEq, Eq)]
pub struct SandboxRefusedAt {
    pub why: SandboxRefusal,
    pub path: PathBuf,
}

/// Never the path, as `Display` (agent-305's S1 of the t-12416 read): a log line printing `{e:?}` names only the reason.
impl std::fmt::Debug for SandboxRefusedAt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SandboxRefusedAt({:?}, ..)", self.why)
    }
}

impl std::fmt::Display for SandboxRefusedAt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.why.fmt(f)
    }
}

impl std::error::Error for SandboxRefusedAt {}

/// The refusal inside an error from [`spawn`], if that is what it was.
pub fn sandbox_refusal(e: &io::Error) -> Option<SandboxRefusal> {
    let inner = e.get_ref()?;
    inner
        .downcast_ref::<SandboxRefusal>()
        .copied()
        .or_else(|| inner.downcast_ref::<SandboxRefusedAt>().map(|r| r.why))
}

/// t-12416: the file or folder a refusal inside an error from [`spawn`] was found at, when the check says (Windows).
pub fn sandbox_refusal_path(e: &io::Error) -> Option<&Path> {
    e.get_ref()?
        .downcast_ref::<SandboxRefusedAt>()
        .map(|r| r.path.as_path())
}

/// Checks, before anything starts, that `sandbox` can be enforced as promised (ADR-0050 Amendment B, 4): on Windows a writable folder,
/// or anything below it, that lets `Users` or `Everyone` write would let every confined agent in, so it is refused and the first such
/// path is returned. Always `Ok` elsewhere, and on Windows while confinement is off.
pub fn sandbox_preflight(sandbox: &Sandbox) -> Result<(), PathBuf> {
    #[cfg(windows)]
    if winconfine::enabled() {
        return winconfine::preflight(sandbox).map_err(|(path, _)| path);
    }
    let _ = sandbox;
    Ok(())
}

/// Undoes the folder permissions a crashed node left behind for a confined agent (Windows, ADR-0050). Nothing to do elsewhere.
/// Call it once when a node starts.
pub fn recover_sandbox_leftovers() {
    // In the background: undoing a permission walks every file below the folder, which can take minutes, and the node must not wait
    // for it. A ledger of a node that is still running is left alone.
    #[cfg(windows)]
    let _ = std::thread::Builder::new()
        .name("agora-acl-recovery".into())
        .spawn(winconfine::recover_stale);
}

/// Confines `cmd` (and what it starts) the same way [`PtyConfig::sandbox`] does a PTY process. Fails with `Unsupported` where that
/// cannot be enforced, so the caller never runs the command unconfined by accident. Returns the
/// generated Git file if the confinement grants read access to it.
pub fn confine_command(
    cmd: &mut std::process::Command,
    sandbox: &Sandbox,
) -> io::Result<Option<PathBuf>> {
    if !enforceable(sandbox) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this machine cannot confine a process",
        ));
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        let mut ruleset = linux::ruleset(sandbox, None, None)?;
        let git_config = ruleset.git_config.take();
        // SAFETY: the closure only applies a ruleset made before the fork (async-signal-safe calls).
        unsafe { cmd.pre_exec(move || ruleset.enforce()) };
        Ok(git_config)
    }
    #[cfg(target_os = "macos")]
    {
        // The command becomes `sandbox-exec -p <profile> -- <program> <args>`. Environment and folder carry over; standard streams do
        // not (std cannot read them back), so callers confine first and set the streams after.
        let (program, args, git_config) = {
            let a: Vec<_> = cmd.get_args().map(ToOwned::to_owned).collect();
            macos::wrap(sandbox, cmd.get_program(), &a, None)?
        };
        let mut wrapped = std::process::Command::new(program);
        wrapped.args(args);
        if let Some(dir) = cmd.get_current_dir() {
            wrapped.current_dir(dir);
        }
        for (k, v) in cmd.get_envs() {
            match v {
                Some(v) => wrapped.env(k, v),
                None => wrapped.env_remove(k),
            };
        }
        *cmd = wrapped;
        Ok(git_config)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (cmd, sandbox);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "no confinement here",
        ))
    }
}

impl PtyConfig {
    pub fn new(argv: Vec<String>) -> Self {
        Self {
            argv,
            cwd: None,
            env: Vec::new(),
            cols: 80,
            rows: 24,
            limits: ProcessLimits::default(),
            sandbox: None,
            identity: None,
            env_remove: Vec::new(),
            pass: None,
            spawned: None,
        }
    }
}

/// How a process ended. Exactly one of the fields is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitStatus {
    /// Exit code when the process exited normally.
    pub code: Option<i32>,
    /// Signal number when it was terminated by a signal (Unix).
    pub signal: Option<i32>,
}

impl ExitStatus {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

/// Operations on a running PTY that do not need exclusive access to it, so they can be used from any thread
/// while another thread reads its output. Input never waits behind output processing, and `kill` never waits
/// behind a blocked input write (ADR-0013: input outranks output).
#[derive(Clone)]
pub struct PtyControl {
    inner: std::sync::Arc<dyn PtyControlOps>,
}

pub(crate) trait PtyControlOps: Send + Sync {
    fn write_input(&self, bytes: &[u8]) -> io::Result<()>;
    fn resize(&self, cols: u16, rows: u16) -> io::Result<()>;
    fn kill(&self) -> io::Result<()>;
    fn foreground_pid(&self) -> io::Result<u32>;
    fn pid(&self) -> u32;
    /// ADR-0079: the node stops and leaves a held agent running: its terminal stops being read and `kill` does nothing from now on.
    fn detach(&self) {}
    fn detach_draining(&self) {
        self.detach();
    }
    /// Whether a held terminal's child has exited according to its holder: `None` for a direct
    /// terminal (whose own pipe closure already proves the child cannot take Enter), `Some(true)`
    /// only when the holder explicitly reports exit, `Some(false)` while running, detached, timed
    /// out, or unreachable.
    fn held_child_exited(&self) -> Option<bool> {
        None
    }
}

impl PtyControl {
    /// Send input to the process. Blocks while the process is not reading and the terminal's input queue is
    /// full; `resize` and `kill` are unaffected.
    pub fn write_input(&self, bytes: &[u8]) -> io::Result<()> {
        self.inner.write_input(bytes)
    }
    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.inner.resize(cols, rows)
    }
    /// Kill the child and its process group. A no-op once the child has been reaped.
    pub fn kill(&self) -> io::Result<()> {
        self.inner.kill()
    }
    pub fn foreground_pid(&self) -> io::Result<u32> {
        self.inner.foreground_pid()
    }
    pub fn pid(&self) -> u32 {
        self.inner.pid()
    }
    /// ADR-0079: lets go of a held agent without ending it (the node is stopping): the read of its terminal ends and its copy of the
    /// master closes. A terminal the node owns outright ignores this (dropping it kills the agent, as before).
    pub fn detach(&self) {
        self.inner.detach();
    }
    /// Stop the reader while a live consumer drains its output through disconnection.
    pub fn detach_draining(&self) {
        self.inner.detach_draining();
    }
    /// Read-only exit check for held terminals (`None` for direct terminals).
    pub fn held_child_exited(&self) -> Option<bool> {
        self.inner.held_child_exited()
    }
}

/// A process running in a PTY.
///
/// Output is read on a dedicated OS thread and delivered through a bounded channel in chunks of at most
/// 16 KiB, so a busy terminal cannot starve the async runtime or queue ahead of input (ADR-0013). The channel
/// closes when the process side of the terminal is gone.
pub trait Pty: Send {
    /// Bytes the process wrote to the terminal.
    fn output(&self) -> &Receiver<Vec<u8>>;
    /// Send input to the process.
    fn write_input(&mut self, bytes: &[u8]) -> io::Result<()>;
    fn resize(&mut self, cols: u16, rows: u16) -> io::Result<()>;
    /// Process id of the child (also its process group id).
    fn pid(&self) -> u32;
    /// Kill the child and everything in its process group.
    fn kill(&mut self) -> io::Result<()>;
    /// Non-blocking: `Some` once the child has exited.
    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>>;
    /// Block until the child exits.
    fn wait(&mut self) -> io::Result<ExitStatus>;
    /// Process id of the terminal's foreground process group leader (what the user sees running).
    fn foreground_pid(&self) -> io::Result<u32>;
    /// A cloneable handle for input, resize and kill that works while another thread owns this `Pty` and
    /// reads its output.
    fn control(&self) -> io::Result<PtyControl>;
}

/// One process in a tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessInfo {
    pub pid: u32,
    pub ppid: u32,
    /// Executable name (the kernel's short name; may be truncated).
    pub name: String,
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "process inspection is not implemented on this platform",
    )
}

/// Short executable name of a process.
pub fn process_name(pid: u32) -> io::Result<String> {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    {
        procinfo::name(pid)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = pid;
        Err(unsupported())
    }
}

/// The most bytes of a file name the system's short process name holds, so a longer name is only ever seen cut: Linux's
/// `/proc/<pid>/comm` (`TASK_COMM_LEN` 16, with its NUL) and macOS's `proc_name` (`2 * MAXCOMLEN` 32, with its NUL).
#[cfg(target_os = "macos")]
const COMM_BYTES: usize = 31;
#[cfg(not(target_os = "macos"))]
const COMM_BYTES: usize = 15;

/// ADR-0094: whether a process's short name (from [`process_name`]) is the program name a manifest lists. Windows file names keep
/// their case but do not tell it apart (`CLAUDE.EXE` is `claude.exe`), so there the names are compared ignoring ASCII case; elsewhere
/// they are compared exactly, as the system does. Linux's short name is the kernel's `comm`, which cuts a file name at 15 bytes (a
/// registry kind's `corust-agent-acp` is seen as `corust-agent-ac`), and macOS's `proc_name` cuts at 31, so on those a listed name
/// longer than that is also matched by its cut form: a process whose name is exactly that cut. A name that fits is compared exactly,
/// as before.
pub fn same_program_name(process: &str, listed: &str) -> bool {
    if cfg!(windows) {
        process.eq_ignore_ascii_case(listed)
    } else {
        process == listed
            || (cfg!(any(target_os = "linux", target_os = "macos"))
                && listed.len() > COMM_BYTES
                && process.len() == COMM_BYTES
                && listed.as_bytes().starts_with(process.as_bytes()))
    }
}

/// What tells a running process apart from a later one that got the same pid (ADR-0060): its process group, its start time in a
/// unit of the system's own (compared, never shown), the boot it started in (Linux `boot_id`; empty where the start time already
/// tells boots apart) and its program's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessIdentity {
    pub pid: u32,
    pub group: u32,
    pub started: u64,
    pub boot: String,
    pub name: String,
}

/// The [`ProcessIdentity`] of a running process. Windows (M2.6): the agents a node runs itself are in a job object that ends them with
/// the node, so none of them can outlive it to be found again; one the holder keeps is, and a held agent's run id is made from it.
pub fn process_identity(pid: u32) -> io::Result<ProcessIdentity> {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    {
        procinfo::identity(pid)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = pid;
        Err(unsupported())
    }
}

/// Now, in the unit of [`ProcessIdentity::started`]: a process started from here on has at least this start time (Linux: clock ticks since
/// the boot; macOS: wall-clock microseconds). `None` on other systems.
pub fn process_clock() -> Option<u64> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        procinfo::clock()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

/// Milliseconds on a clock that goes on while the machine sleeps, which `Instant` does not on Linux and macOS, and that setting the wall
/// clock does not move. Its start means nothing: compare two readings of one boot. `None` when it cannot be read.
pub fn sleep_counting_ms() -> Option<u64> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        procinfo::sleep_counting_ms()
    }
    #[cfg(windows)]
    {
        windows::sleep_counting_ms()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        None
    }
}

/// t-14364: how long this process's machine has been awake since this process first asked, for a limit that measures WORK: a job's
/// time limit and the duration it reports, a flow check's limit, an agent package's check. Time asleep is not time worked, so it does
/// not count. `Instant` already stands still in a sleep on Linux and macOS; on Windows it is `QueryPerformanceCounter`, which counts
/// sleep, hibernation and connected standby, so a job given an hour that ran five minutes before a night's sleep ended at the wake as
/// "timed out". There the unbiased interrupt time is read, which Microsoft documents as leaving out sleep and hibernation (whether a
/// Modern Standby's low-power idle counts as sleep there is not measured; follow-ups). If it cannot be read, `Instant` is, as before.
/// Never goes back within a process.
///
/// Which clock goes where: this one only for limits on work. Approvals, grants and leases keep the wall clock with an `Instant` limit
/// beside it; link silence and waits between dials keep `Instant` (a sleep there should be noticed at once); waits of hours keep
/// `agora_core::steady_clock::LongWait`; [`sleep_counting_ms`] is for a watch that must see a sleep.
pub fn awake() -> std::time::Duration {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};
    static FIRST: std::sync::OnceLock<(Instant, Option<Duration>)> = std::sync::OnceLock::new();
    static LAST_NANOS: AtomicU64 = AtomicU64::new(0);
    let (anchor, counter_at_anchor) = *FIRST.get_or_init(|| (Instant::now(), awake_counter()));
    let now = match (counter_at_anchor, awake_counter()) {
        (Some(first), Some(now)) if now >= first => now - first,
        _ => anchor.elapsed(),
    };
    let nanos = u64::try_from(now.as_nanos()).unwrap_or(u64::MAX);
    Duration::from_nanos(LAST_NANOS.fetch_max(nanos, Ordering::Relaxed).max(nanos))
}

/// A counter of time awake, from any start, where the system has one `Instant` does not already give (Windows); `None` elsewhere or
/// when it cannot be read.
fn awake_counter() -> Option<std::time::Duration> {
    #[cfg(windows)]
    {
        windows::unbiased_interrupt_time()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The processes now in session `session` (the pid of the process that made it), but those that cannot be read (ended, or another
/// user's). `Unsupported` where there are no sessions.
pub fn session_members(session: u32) -> io::Result<Vec<ProcessIdentity>> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let sid = i32::try_from(session)
            .ok()
            .filter(|s| *s > 0)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: a plain system call with an integer argument; a process that is gone is an error (-1, never `sid`).
        let inside = |pid: u32| unsafe { libc::getsid(pid as libc::pid_t) } == sid;
        Ok(procinfo::table()?
            .pids()
            .filter(|pid| *pid > 1 && inside(*pid))
            .filter_map(|pid| process_identity(pid).ok())
            // Read again: the pid named the same process as its identity was read, or one of this session all the same.
            .filter(|id| inside(id.pid))
            .collect())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = session;
        Err(unsupported())
    }
}

/// Whether process `pid` made the session it is in, which then has its number. `false` when it is gone and where there are no sessions.
pub fn leads_session(pid: u32) -> bool {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        // SAFETY: a plain system call with an integer argument; a process that is gone is an error (-1, never a pid).
        i32::try_from(pid).is_ok_and(|p| p > 0 && unsafe { libc::getsid(p) } == p)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = pid;
        false
    }
}

/// The numbers of all sessions that have a process now, by one reading of the process table. `Unsupported` where there are none.
pub fn sessions() -> io::Result<std::collections::HashSet<u32>> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        // SAFETY: a plain system call with an integer argument; a process that is gone is an error (-1).
        let of = |pid: u32| u32::try_from(unsafe { libc::getsid(pid as libc::pid_t) }).ok();
        Ok(procinfo::table()?.pids().filter_map(of).collect())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        Err(unsupported())
    }
}

/// The processes now in process group `group`, but those that cannot be read (ended, or another user's). `Unsupported` where there are
/// no process groups (Windows).
pub fn group_members(group: u32) -> io::Result<Vec<ProcessIdentity>> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        // Never "every process" (0) nor the group of the system's first one.
        let gid = i32::try_from(group)
            .ok()
            .filter(|g| *g > 1)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: a plain system call with an integer argument; a process that is gone is an error (-1, never `gid`).
        let inside = |pid: u32| unsafe { libc::getpgid(pid as libc::pid_t) } == gid;
        Ok(procinfo::table()?
            .pids()
            .filter(|pid| *pid > 1 && inside(*pid))
            .filter_map(|pid| process_identity(pid).ok())
            // Its group as it was read with its start time.
            .filter(|id| id.group == group)
            .collect())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = group;
        Err(unsupported())
    }
}

/// Whether the process `id` names still runs: the same pid with the same start time, in the same boot, running the same program (a
/// reused pid is not it, and neither is a record that names nothing: an empty name never matches).
pub fn process_still_running(id: &ProcessIdentity) -> bool {
    id.pid > 1
        && !id.name.is_empty()
        && process_identity(id.pid).is_ok_and(|now| {
            now.started == id.started && now.boot == id.boot && now.name == id.name
        })
}

/// Ends the one process `id` names by force, never its group, only if it is still the process that started then. Linux: through a
/// pidfd, as [`terminate_if_started`]. `NotFound` when that process no longer runs.
pub fn kill_one_if_same(id: &ProcessIdentity) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        linux::signal_if_started(id.pid, id.started, libc::SIGKILL)
    }
    #[cfg(not(target_os = "linux"))]
    {
        // No group: this process alone.
        let one = ProcessIdentity {
            group: 0,
            ..id.clone()
        };
        if kill_process_if_same(&one)? {
            Ok(())
        } else {
            Err(io::Error::from(io::ErrorKind::NotFound))
        }
    }
}

/// Ends the process `id` names (ADR-0060), and with it its process group when it leads one (an agent's terminal does), only if it
/// still runs with the same start time: a pid that was given to another process is never touched. `Ok(false)` when it was not
/// running. Never this process's own group. Windows (no process groups): the process itself, checked and ended through one handle;
/// what it started lives on until the job it is in closes.
pub fn kill_process_if_same(id: &ProcessIdentity) -> io::Result<bool> {
    #[cfg(windows)]
    {
        procinfo::kill_if_same(id)
    }
    // macOS (t-12071): a process that leads no group of its own is ended through its audit token, taken before the identity check.
    #[cfg(target_os = "macos")]
    if let Ok(pid) = i32::try_from(id.pid) {
        let group = i32::try_from(id.group).unwrap_or(0);
        if let Some(done) = procinfo::kill_process_if_same(pid, group, || process_still_running(id))
        {
            return done;
        }
    }
    #[cfg(not(windows))]
    if !process_still_running(id) {
        return Ok(false);
    }
    #[cfg(unix)]
    {
        let pid =
            i32::try_from(id.pid).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: getpgrp has no preconditions.
        let own = unsafe { libc::getpgrp() };
        let group = i32::try_from(id.group).unwrap_or(0);
        // SAFETY: plain signals to a process group, or a process, checked to be the recorded one just above.
        let r = if group == pid && group > 1 && group != own {
            unsafe { libc::killpg(group, libc::SIGKILL) }
        } else {
            unsafe { libc::kill(pid, libc::SIGKILL) }
        };
        if r != 0 {
            let e = io::Error::last_os_error();
            // It ended between the check and the signal: macOS refuses a group of which only ended members are left (`EPERM`).
            if !process_still_running(id) {
                return Ok(false);
            }
            return Err(e);
        }
        Ok(true)
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(unsupported())
    }
}

/// Current working directory of a process.
pub fn process_cwd(pid: u32) -> io::Result<PathBuf> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        procinfo::cwd(pid)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = pid;
        Err(unsupported())
    }
}

/// Memory and CPU use of a process, for footprint measurement and resource reporting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProcessStats {
    /// Resident set size in bytes.
    pub rss_bytes: u64,
    /// CPU time used so far (user + system) in seconds.
    pub cpu_seconds: f64,
}

/// Current memory and CPU use of process `pid` (use `std::process::id()` for this process).
pub fn process_stats(pid: u32) -> io::Result<ProcessStats> {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    {
        procinfo::stats(pid)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = pid;
        Err(unsupported())
    }
}

/// ADR-0197: the memory of process `root` and all it started, in bytes, summed over its tree as one reading of the process table finds
/// it: the resident size, and on macOS the physical footprint (`ri_phys_footprint`, the system's own accounting, which keeps counting
/// pages it compressed or swapped under memory pressure, where a resident size falls). Where no cgroup or job object holds a job's
/// memory (macOS), this is the number a job's runner compares with the job's limit, ending the tree when it is over
/// ([`kill_process_tree`]): a bound by monitoring, not one the system enforces, so a program that grows faster than the runner reads
/// can pass it for a moment (`RLIMIT_AS`, `RLIMIT_DATA` and `RLIMIT_RSS` are refused with `EINVAL` on macOS 27.2 and a 1 GiB allocation
/// went through: measured 2026-12-20). A member that ended between the table and its reading counts for nothing; a tree that is gone
/// entirely is `NotFound`.
pub fn tree_memory_bytes(root: u32) -> io::Result<u64> {
    tree_used(root).map(|used| used.memory_bytes)
}

/// What a process tree uses, by one reading of the process table ([`tree_used`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TreeUsed {
    /// As [`tree_memory_bytes`] says it.
    pub memory_bytes: u64,
    /// The CPU time of its members, and on macOS and Linux of those that ended below one of them and were collected (a build's compilers). One whose
    /// parent ended first is counted no more, so a later reading can say less.
    pub cpu_usec: u64,
}

/// The CPU time in microseconds of process `pid`, on macOS and Linux with that of the processes below it that ended.
pub fn process_cpu_usec(pid: u32) -> io::Result<u64> {
    #[cfg(target_os = "macos")]
    {
        macos::cpu_with_ended_usec(pid)
    }
    #[cfg(target_os = "linux")]
    {
        linux::cpu_with_ended_usec(pid)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        process_stats(pid).map(|s| (s.cpu_seconds * 1e6) as u64)
    }
}

/// The memory ([`tree_memory_bytes`]) and CPU time of `root` and all below it.
pub fn tree_used(root: u32) -> io::Result<TreeUsed> {
    used_by(&process_tree(root)?)
}

/// [`tree_used`] of a tree already read ([`process_tree`]), for a caller that needs its processes too.
pub fn used_by(tree: &[ProcessInfo]) -> io::Result<TreeUsed> {
    let mut used = TreeUsed::default();
    let mut read_any = false;
    for p in tree {
        #[cfg(target_os = "macos")]
        let one = macos::footprint(p.pid).or_else(|_| process_stats(p.pid).map(|s| s.rss_bytes));
        #[cfg(not(target_os = "macos"))]
        let one = process_stats(p.pid).map(|s| s.rss_bytes);
        if let Ok(bytes) = one {
            used.memory_bytes = used.memory_bytes.saturating_add(bytes);
            read_any = true;
        }
        if let Ok(usec) = process_cpu_usec(p.pid) {
            used.cpu_usec = used.cpu_usec.saturating_add(usec);
        }
    }
    if read_any {
        Ok(used)
    } else {
        Err(io::Error::from(io::ErrorKind::NotFound))
    }
}

/// Direct children of a process.
pub fn process_children(pid: u32) -> io::Result<Vec<u32>> {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    {
        procinfo::children(pid)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = pid;
        Err(unsupported())
    }
}

/// ADR-0118 (T80): how many parents [`descends_from`] climbs at most when the node asks whether a state report came from inside an
/// agent's process tree. A hook runs a few processes below the agent (the tool, a shell, the reporter): 64 is far above any real chain
/// and bounds the walk.
pub const ANCESTRY_DEPTH: usize = 64;

/// ADR-0118 (T80): whether process `pid` is `root` or runs below it, found by climbing from `pid` through at most `max_depth` parents
/// (never by listing the tree). A process whose parent ended before it was asked about was reparented (to init or a subreaper) and is
/// not found below `root`. A parent that cannot be read ends the walk as `false`, and where parents cannot be read at all the answer
/// is always `false`: callers refuse what they cannot place.
pub fn descends_from(pid: u32, root: u32, max_depth: usize) -> bool {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        climbs_to(pid, root, max_depth, procinfo::parent)
    }
    #[cfg(windows)]
    {
        procinfo::descends_from(pid, root, max_depth)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = (pid, root, max_depth);
        false
    }
}

/// ADR-0118 B and C: attribute a session change to the terminal's own hook.
/// The Windows wrappers may add parents, so verify their command as well.
pub fn primary_session_hook(pid: u32, root: u32, commands: &[String]) -> bool {
    #[cfg(windows)]
    {
        procinfo::primary_session_hook(pid, root, commands)
    }
    #[cfg(not(windows))]
    {
        let _ = commands;
        pid != root && descends_from(pid, root, 1)
    }
}

/// [`descends_from`] over `parent` (a process's parent, `None` when it cannot be read): `true` once the walk reaches `root` within
/// `max_depth` steps up; `false` at a parent that is unknown, 0 or the process itself, or when the steps run out.
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", windows)),
    allow(dead_code)
)]
fn climbs_to(
    pid: u32,
    root: u32,
    max_depth: usize,
    mut parent: impl FnMut(u32) -> Option<u32>,
) -> bool {
    let mut at = pid;
    for _ in 0..max_depth {
        if at == root {
            return true;
        }
        match parent(at) {
            Some(up) if up != 0 && up != at => at = up,
            _ => return false,
        }
    }
    at == root
}

/// Makes a helper program the node runs for itself (git, and the like) start with no window of its own. The node has no console
/// (it runs detached, ADR-0062), and on Windows every console program started by a process without one gets a new console window:
/// each `git` behind a diff flashed a window and took the focus. Windows: `CREATE_NO_WINDOW`, so the helper gets a console with no
/// window, which the programs it starts share. Elsewhere nothing changes. Not for agents: they run on a terminal of their own.
pub fn no_console_window(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(cmd, winproc::NO_WINDOW_FLAGS);
    cmd
}

/// Every `git` the node runs for itself starts here, with no window of its own ([`no_console_window`]). On a Mac without Apple's
/// command-line tools `/usr/bin/git` is a stand-in that opens a dialog on each call (t-13694): there the command names a git that is not
/// installed, so its start fails with `NotFound`, as on a machine without git.
pub fn git_command() -> std::process::Command {
    #[cfg(target_os = "macos")]
    let program = macgit::this_mac().program(std::env::var_os("PATH").as_deref());
    #[cfg(not(target_os = "macos"))]
    let program = "git";
    let mut cmd = std::process::Command::new(program);
    no_console_window(&mut cmd);
    cmd
}

/// A Git process whose stdout is read separately from its exit status.
#[cfg(windows)]
pub use wingit::GitReader;
#[cfg(not(windows))]
pub type GitReader = std::process::Child;

/// Git for Windows can forward a command to another executable that inherits the output pipe.
/// Timed Windows reads require the bare `git` from [`git_command`]. They replace stdio with
/// NUL stdin (never prompt), piped stdout and NUL stderr. Keep the
/// job through the wait. Unix and untimed readers use the standard library as before.
pub fn spawn_git_reader(
    cmd: &mut std::process::Command,
    timed: bool,
) -> io::Result<(GitReader, Option<ChildTree>)> {
    #[cfg(windows)]
    {
        if timed {
            return wingit::spawn(cmd);
        }
        cmd.spawn().map(|child| (GitReader::from(child), None))
    }
    #[cfg(not(windows))]
    {
        let _ = timed;
        cmd.spawn().map(|child| (child, None))
    }
}

/// Whether `git` on the `PATH` is only Apple's stand-in for tools that are not installed (see [`git_command`]). Never elsewhere.
pub fn git_is_stand_in() -> bool {
    #[cfg(target_os = "macos")]
    return macgit::this_mac().is_stand_in(std::env::var_os("PATH").as_deref());
    #[cfg(not(target_os = "macos"))]
    false
}

/// The program to give [`std::process::Command::new`] for an agent's `argv[0]`. On Windows, `Command` adds only `.exe` to a bare
/// name, so a tool installed as a `.cmd` shim (`npx`, most npm global commands) would not be found: a bare name with no extension
/// and no `<name>.exe` anywhere becomes the full path of the first `.com`, `.bat` or `.cmd` of that name, looked up where `Command`
/// looks (`child_path`, the child's own `PATH` when it sets one, then this program's folder, the system folders and this process's
/// `PATH`; never a current folder). `Command` then runs a `.bat`/`.cmd` through `cmd.exe` with its own safe quoting. Anything
/// else, and every name elsewhere, comes back unchanged.
pub fn program_path(program: &str, child_path: Option<&std::ffi::OsStr>) -> PathBuf {
    #[cfg(windows)]
    {
        windows::program_path(program, child_path)
    }
    #[cfg(not(windows))]
    {
        let _ = child_path;
        PathBuf::from(program)
    }
}

/// The [`std::process::Command`] for a helper program the caller starts with `child_path` as the child's own `PATH` (a probe of an
/// agent's program, run with a cleared environment): [`program_path`]'s program everywhere but Linux. Linux (t-2936): std starts a
/// bare name with a `PATH` of its own by forking this whole process, and the child holds copies of every descriptor of it until it
/// `exec`s, about 3 ms at the node's size against 0.3 ms for std's other way (`posix_spawn`, no copy of the memory); so a bare name
/// that `execvp` would find on `child_path` is started by the full path of the file found there, with `program` still its `argv[0]`.
/// A name it may not find the same way (a folder of `child_path` that is not absolute, so it depends on the child's own folder; a
/// file it would run through `/bin/sh`) is left as it is, started as before.
pub fn command(program: &str, child_path: Option<&std::ffi::OsStr>) -> std::process::Command {
    #[cfg(target_os = "linux")]
    if let Some(found) = child_path.and_then(|path| linux::program_on_path(program, path)) {
        let mut cmd = std::process::Command::new(found);
        std::os::unix::process::CommandExt::arg0(&mut cmd, program);
        return cmd;
    }
    std::process::Command::new(program_path(program, child_path))
}

/// This program's own path, as another process (a holder, an agent's hook or MCP bridge, a service file) should be given it. Linux
/// names a program whose file was replaced while it runs (`agora update`, an install) `<path> (deleted)`: a path that no longer exists,
/// which every agent then failed to run (`/bin/sh: ... agora (deleted): not found`). The path without that word, where the replacement
/// now is, is given instead when a file is there; anything else as the system says it.
///
/// ADR-0188 decision 4 (S3): the program's name is `agora`; `wing` is a second name for it (a symlink, or a hard link on Windows), and a
/// file of that name is never what another process is given or what an update replaces. Linux names the file a symlink leads to, but
/// macOS and Windows name the file the program was started by, so a program started as `wing` is given by its `agora` beside it
/// ([`by_program_name`]). One started by any other name, `agora` itself through a link included, is given as before.
pub fn own_program() -> io::Result<PathBuf> {
    let exe = std::env::current_exe().map(undeleted)?;
    if !file_named(&exe, SECOND_NAME) {
        return Ok(exe);
    }
    // Started as the second name: the answer compares two files' bytes (`by_program_name`), so it is found once a run, and the program
    // keeps one answer even when an update replaces the file beside it meanwhile.
    static SECOND: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    Ok(SECOND.get_or_init(|| by_program_name(exe)).clone())
}

/// ADR-0188 decision 4: the program's own name, the one updates replace and other processes are given.
pub const PROGRAM_NAME: &str = "agora";
/// ADR-0188 decision 4: the program's second name, installed beside it.
pub const SECOND_NAME: &str = "wing";
/// ADR-0188 (S3): whether the installer makes the second name a symlink to the program (Linux, macOS), which follows it by itself;
/// elsewhere (Windows) it is a hard link or a copy, renewed with the program, so a `wing` file of other bytes beside it is a stale copy.
/// Where it is a symlink, a plain file named `wing` is another program by construction.
pub const SECOND_NAME_IS_LINK: bool = cfg!(unix);

/// ADR-0188 (S3): what the second name beside a program is.
#[derive(Debug, PartialEq, Eq)]
pub enum SecondName {
    /// None there, or a symlink (it follows the program's rename by itself; another program's link was named by the installer).
    Absent,
    /// A file with the program's bytes (a hard link, or a copy: Windows' forms): renewed with the program.
    Ours(PathBuf),
    /// [`SecondName::Ours`], but it could not be renewed with the program ([`replace_program`]): it is the older program now.
    NotRenewed(PathBuf),
    /// A file with other bytes: an earlier version's copy that was not renewed, or another program. Never run to ask which.
    Other(PathBuf),
}

/// ADR-0188 (S3): the second name beside `program`, compared by its bytes (never executed).
pub fn second_name_beside(program: &std::path::Path) -> SecondName {
    let second = program.with_file_name(format!("{}{}", SECOND_NAME, std::env::consts::EXE_SUFFIX));
    match std::fs::symlink_metadata(&second) {
        Ok(meta) if meta.is_file() => {
            if same_bytes(&second, program) {
                SecondName::Ours(second)
            } else {
                SecondName::Other(second)
            }
        }
        _ => SecondName::Absent,
    }
}

/// ADR-0188 (S3): [`replace_executable`] for this program itself: `new` in the place of `program`, and with it the second name beside it
/// when that is a file of the program (Windows' hard link, or a copy). Every update and every put-back of an update goes through here,
/// or `wing.exe` would stay the program of before. Says what the second name is; it never fails the replacement.
pub fn replace_program(new: &std::path::Path, program: &std::path::Path) -> io::Result<SecondName> {
    let second = second_name_beside(program);
    replace_executable(new, program)?;
    Ok(match second {
        SecondName::Ours(file) if renew_second_name(program, &file).is_err() => {
            SecondName::NotRenewed(file)
        }
        second => second,
    })
}

/// ADR-0188 (S3): `second` made the program at `program` again: a hard link of it (a copy where the folder has none) put in its place
/// the way the program itself was (a running one is moved aside on Windows).
fn renew_second_name(program: &std::path::Path, second: &std::path::Path) -> std::io::Result<()> {
    let mut beside = second.as_os_str().to_owned();
    beside.push(".new");
    let beside = PathBuf::from(beside);
    let _ = std::fs::remove_file(&beside);
    std::fs::hard_link(program, &beside)
        .or_else(|_| std::fs::copy(program, &beside).map(|_| ()))?;
    replace_executable(&beside, second)
}

/// ADR-0188 (S3): renews the second name beside `program` when it is one of `before`, the programs that updates moved aside: the installer
/// put `wing.exe` beside a release that did not know it, and that release's own update left it the program of before. Compared by its
/// bytes (their sizes first), so another program's is never touched; no link is followed. Whether it was renewed.
pub fn renew_second_name_left_behind(
    program: &std::path::Path,
    before: &[PathBuf],
) -> io::Result<bool> {
    let SecondName::Other(second) = second_name_beside(program) else {
        return Ok(false);
    };
    let plain = |old: &PathBuf| std::fs::symlink_metadata(old).is_ok_and(|m| m.is_file());
    if !before
        .iter()
        .any(|old| plain(old) && same_bytes(old, &second))
    {
        return Ok(false);
    }
    renew_second_name(program, &second).map(|()| true)
}

/// ADR-0188 (S3): makes the second name beside `program`, where nothing of that name is: a symlink on Unix, elsewhere a hard link, or a
/// copy where the folder has none. Whatever is there already is never written over (an error says so).
pub fn make_second_name(program: &std::path::Path) -> io::Result<PathBuf> {
    let second = program.with_file_name(format!("{SECOND_NAME}{}", std::env::consts::EXE_SUFFIX));
    #[cfg(unix)]
    {
        let name = program
            .file_name()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        std::os::unix::fs::symlink(name, &second)?;
    }
    #[cfg(not(unix))]
    if let Err(e) = std::fs::hard_link(program, &second) {
        if e.kind() == io::ErrorKind::AlreadyExists {
            return Err(e);
        }
        let mut from = std::fs::File::open(program)?;
        let mut to = std::fs::File::create_new(&second)?;
        if let Err(e) = io::copy(&mut from, &mut to) {
            // Ours: `create_new` made it just now.
            drop(to);
            let _ = std::fs::remove_file(&second);
            return Err(e);
        }
    }
    Ok(second)
}

/// Whether `path` is a file named `name`: without the system's program suffix, or with `.exe`, letter case aside.
pub fn file_named(path: &std::path::Path, name: &str) -> bool {
    path.file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case(name))
        && path
            .extension()
            .is_none_or(|e| e.to_str().is_some_and(|e| e.eq_ignore_ascii_case("exe")))
}

/// [`own_program`]'s path for a program started as [`SECOND_NAME`]: the [`PROGRAM_NAME`] file beside it when that file is this program
/// (the same bytes: a hard link, a copy, or what a link leads to), else the file its links lead to when that one has the program's name;
/// anything else as it is. Another program's `agora` beside a `wing` is never given: an update or a service would act on that file.
fn by_program_name(path: PathBuf) -> PathBuf {
    if !file_named(&path, SECOND_NAME) {
        return path;
    }
    let beside = path.with_file_name(format!("{PROGRAM_NAME}{}", std::env::consts::EXE_SUFFIX));
    if beside.is_file() && same_bytes(&path, &beside) {
        return beside;
    }
    match std::fs::canonicalize(&path) {
        Ok(real) if file_named(&real, PROGRAM_NAME) => real,
        _ => path,
    }
}

/// ADR-0188 (S3): whether the files at `a` and `b` (links followed) hold the same bytes: the same length, then compared a block at a time.
/// A file that cannot be read is not the same.
pub fn same_bytes(a: &std::path::Path, b: &std::path::Path) -> bool {
    use std::io::Read;
    let (Ok(mut a), Ok(mut b)) = (std::fs::File::open(a), std::fs::File::open(b)) else {
        return false;
    };
    match (a.metadata(), b.metadata()) {
        (Ok(x), Ok(y)) if x.is_file() && y.is_file() && x.len() == y.len() => {}
        _ => return false,
    }
    let (mut x, mut y) = (vec![0u8; 64 * 1024], vec![0u8; 64 * 1024]);
    loop {
        let Ok(n) = a.read(&mut x) else {
            return false;
        };
        if n == 0 {
            // Equal lengths: `b` must end here too.
            return b.read(&mut y[..1]).is_ok_and(|m| m == 0);
        }
        if b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return false;
        }
    }
}

/// `path` without the ` (deleted)` Linux adds to a replaced program's path, when a file is at the path without it.
fn undeleted(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|p| p.strip_suffix(" (deleted)")) {
        Some(base) if std::path::Path::new(base).is_file() => PathBuf::from(base),
        _ => path,
    }
}

/// The file an agent's bare program name starts from, so a confinement can open its folder (follow-ups, "Windows confinement with real
/// agents"). Windows: the `<name>.exe`, or else the `.com`, `.bat` or `.cmd`, that the start itself finds, in [`program_path`]'s order
/// (`child_path` first). `None` for a name with a path or an extension, for one no folder has, and on every other system, where the
/// system folders are open already and `exec` finds the rest.
pub fn program_file(program: &str, child_path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        windows::exe_path(program, child_path).or_else(|| {
            let file = windows::program_path(program, child_path);
            (file.as_os_str() != std::ffi::OsStr::new(program)).then_some(file)
        })
    }
    #[cfg(not(windows))]
    {
        let _ = (program, child_path);
        None
    }
}

/// The package folder an npm command shim runs from (`<shim folder>\node_modules\<pkg>` or `...\@scope\pkg`), so a confinement can
/// open just that package's tree beside the shim's own folder. Parsed strictly from the shim's `"%dp0%\node_modules\...` paths: every
/// one must name the same package with plain components, and the package and each folder on the way to it must be a real folder, not a
/// link or junction, lying in the shim's folder where it really is. `None` for anything else, and on every system but Windows.
pub fn npm_package(shim: &std::path::Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        windows::npm_package(shim)
    }
    #[cfg(not(windows))]
    {
        let _ = shim;
        None
    }
}

/// Makes a long-lived child of this process (an adapter agent) start with standard input, output and error and no other descriptor
/// of this process, not even one another thread has open without close-on-exec at that moment. Where a pipe is not made close-on-exec
/// in one step (macOS: std makes it, then marks it), a pipe another thread was making as the child started (a `git` whose output the
/// node reads, a terminal agent's start waiting for its `exec` report) stayed open in the child for its whole life, and whoever waited
/// for that pipe's end waited as long: three nodes in one test process hung on it until the CI step's limit (#1011). Unix: every other
/// descriptor is marked close-on-exec between fork and exec. Elsewhere nothing changes.
pub fn keep_only_standard_streams(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(unix)]
    unix::keep_only_standard_streams(cmd);
    cmd
}

/// Makes `cmd` start as the leader of a process group of its own (Unix), so [`kill_process_tree`] ends it and everything it started.
/// Windows: nothing changes.
pub fn own_process_group(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(cmd, 0);
    cmd
}

/// [`std::process::Child::try_wait`] for a child started with [`own_process_group`] that, once the child has ended, first ends
/// whatever is left in its group (Unix, `SIGKILL`): the group is signalled while the ended child is not collected yet (`waitid` with
/// `WNOWAIT`), so its number, the child's pid, cannot belong to another process by then; only then is the child collected. Windows:
/// a plain `try_wait` (what the child started goes with its job).
pub fn try_wait_group(
    child: &mut std::process::Child,
) -> io::Result<Option<std::process::ExitStatus>> {
    #[cfg(unix)]
    if let Ok(pid) = libc::pid_t::try_from(child.id()) {
        match unixhold::child_state(pid)? {
            unixhold::ChildState::Ended => {
                // SAFETY: the group this child leads (`own_process_group`), whose leader has ended but is not collected: the number
                // is still its own. An error (no member left) is the usual case.
                let _ = unsafe { libc::killpg(pid, libc::SIGKILL) };
                return child.try_wait();
            }
            // t-5326 (review): not ended when looked at. A plain `try_wait` now could collect an end that came in between, without the
            // signal to its group: it is collected at the next look instead.
            unixhold::ChildState::Running => return Ok(None),
            // Collected before (by this function): its kept status.
            unixhold::ChildState::Collected => {}
        }
    }
    child.try_wait()
}

/// Ends a child started with [`own_process_group`] and, on Unix, every process left in its group (a helper program's own
/// background children), so none of them keeps a pipe of this process open. Also reaps the child. A child already collected (a plain
/// `try_wait` reaped it) gets no group signal: its number may belong to another process by then (t-582); to end what an ended child
/// left in its group, wait with [`try_wait_group`], which signals before it collects.
pub fn kill_process_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    if let Ok(pid) = i32::try_from(child.id()) {
        if !unixhold::collected(pid) {
            // SAFETY: a signal to the process group that `own_process_group` made for this child, whose id is `pid` and which is not
            // collected yet (checked just above), so the number is still its own; a group already gone answers an error that is ignored.
            unsafe { libc::killpg(pid, libc::SIGKILL) };
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// A Windows job that covers the child and its descendants from launch. On Unix, [`kill_process_tree`] and [`try_wait_group`]
/// end the child's process group.
pub struct ChildTree {
    #[cfg(windows)]
    job: winhold::JobHandle,
    /// t-11956: a capped tree's watch on the system's memory-limit messages.
    #[cfg(windows)]
    memory: Option<winjob::MemoryWatch>,
}

/// Starts a helper in its own process tree. On Windows it starts without a console window and can only run once its job is
/// assigned. If the job cannot be created or assigned, spawning returns an error. On Unix the helper leads a new process group.
pub fn spawn_bounded_child(
    cmd: &mut std::process::Command,
) -> io::Result<(std::process::Child, ChildTree)> {
    #[cfg(windows)]
    {
        let (child, job, memory) = windows::spawn_bounded_child(cmd, winjob::JobLimits::default())?;
        Ok((child, ChildTree { job, memory }))
    }
    #[cfg(not(windows))]
    {
        Ok((own_process_group(cmd).spawn()?, ChildTree {}))
    }
}

impl ChildTree {
    /// Ends every process still in the job on Windows. Dropping the job has the same effect.
    pub fn end(&self) {
        #[cfg(windows)]
        self.job.terminate();
    }

    /// ADR-0197 (t-11956): the memory cap in force on the tree, read back from its job object (Windows). `None` without one, and on
    /// other systems, whose cap is a scope's.
    pub fn memory_cap(&self) -> Option<u64> {
        #[cfg(windows)]
        {
            winjob::memory_cap(self.job.raw())
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    /// ADR-0197 (t-11956): the tree's figures from its job object (Windows): CPU of every process that was ever in it, its committed
    /// memory now and at its peak, its processes. `None` on other systems.
    pub fn usage(&self) -> Option<ScopeUsage> {
        #[cfg(windows)]
        {
            // The port holds every message of the job (each process's start and end too) until it is read: read it at each reading,
            // so a long build's queue stays small.
            if let Some(memory) = &self.memory {
                memory.heard();
            }
            winjob::usage(self.job.raw())
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    /// ADR-0197 (t-11956): the processes in the tree's job now (Windows); empty on other systems.
    pub fn pids(&self) -> Vec<u32> {
        #[cfg(windows)]
        {
            winjob::pids(self.job.raw())
        }
        #[cfg(not(windows))]
        {
            Vec::new()
        }
    }

    /// ADR-0197 (t-11956): whether the system said the tree reached its memory cap (Windows, a tree started with
    /// [`PipedStart::memory_max`]). Windows ends nothing at the cap: an allocation over it fails, so a job that then ended with an error
    /// ended at its cap. `false` without a cap and on other systems.
    pub fn ended_by_memory(&self) -> bool {
        #[cfg(windows)]
        {
            self.memory.as_ref().is_some_and(winjob::MemoryWatch::heard)
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

/// Starts `cmd` detached from this process, its terminal and its session (ADR-0062): it survives the terminal closing, the SSH session
/// ending and this process being killed. Standard input is empty; standard output and error are appended to `log` (created readable by
/// the user only). Unix: a new session (`setsid`), so no terminal hangup or Ctrl-C reaches it; Windows: `DETACHED_PROCESS` and
/// `CREATE_NEW_PROCESS_GROUP`. Returns its process id. A thread of this process reaps it if it ends while this process still runs,
/// so it never lingers as a zombie. Nothing else of this process is inherited: no other descriptor or handle (a caller reading this
/// process's output to its end is never kept waiting by the daemon).
///
/// On Windows the process also leaves this process's job (`CREATE_BREAKAWAY_FROM_JOB`), so closing the terminal that started it does
/// not end it; when the job forbids that, it is started inside the job and [`Detached::in_job`] says so.
pub fn spawn_detached(
    cmd: &mut std::process::Command,
    log: &std::path::Path,
) -> io::Result<Detached> {
    // The log is opened as the supervisor's own is: against its folder, never through a link or a second name, private from its
    // creation (#556). `InvalidInput` / `PermissionDenied` when it refuses.
    let out = open_append_private(log)?;
    #[cfg(windows)]
    {
        winproc::spawn_detached(cmd, &out)
    }
    #[cfg(not(windows))]
    {
        cmd.stdin(std::process::Stdio::null())
            .stdout(out.try_clone()?)
            .stderr(out);
        #[cfg(unix)]
        unix::detach(cmd);
        let mut child = cmd.spawn()?;
        let pid = child.id();
        let _ = std::thread::Builder::new()
            .name("agora-reap".into())
            .spawn(move || {
                let _ = child.wait();
            });
        Ok(Detached { pid, in_job: false })
    }
}

/// [`spawn_detached`] for the terminal holder (ADR-0079 decision 2): never started inside a kill-on-close job it could not leave, where it
/// would die with its starter (the supervisor), which is what it exists to survive. On Windows, when this process's job refuses the
/// breakaway, nothing is started and the error is `PermissionDenied` (the node then runs its agents itself). A breakaway from the
/// supervisor's job into Task Scheduler's (which neither kills on close nor is ended by a stop of the task) is fine (ADR-0079, clarified
/// 2026-11-27). Unix: the same as [`spawn_detached`].
pub fn spawn_detached_unbound(
    cmd: &mut std::process::Command,
    log: &std::path::Path,
) -> io::Result<Detached> {
    #[cfg(windows)]
    {
        winhold::start_holder(cmd, log).map(|pid| Detached { pid, in_job: false })
    }
    #[cfg(not(windows))]
    {
        spawn_detached(cmd, log)
    }
}

/// A process started by [`spawn_detached`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Detached {
    pub pid: u32,
    /// Windows only: the caller's job forbade leaving it, so the process still ends when that job is closed.
    pub in_job: bool,
}

/// ADR-0197 section 1 on Windows (t-11529): one reading of an agent's job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentJobReading {
    /// User and kernel time of every process that was ever in the job, ended ones included, in microseconds.
    pub cpu_usec: u64,
    /// The processes in the job now.
    pub pids: Vec<u32>,
    /// Their working sets, summed.
    pub memory_bytes: u64,
}

/// The agent whose process is `pid`, read from the job Agora made for it (on Windows, by the holder or by this process), or `None`:
/// no such job on this system, an older holder, a process that ended or that is not in it. Then the caller reads the agent from its
/// process tree. Keeps no handle: a job lives until its last handle closes, so the reading must never keep an agent's processes running.
pub fn agent_job_reading(pid: u32) -> Option<AgentJobReading> {
    #[cfg(windows)]
    {
        conpty::read_job(pid).map(|r| AgentJobReading {
            cpu_usec: r.cpu_usec,
            pids: r.pids,
            memory_bytes: r.memory_bytes,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        None
    }
}

/// When process `pid` started, in a unit of the system's own (only compared for equality), or `None` when no such process runs (an
/// ended one that was not reaped yet counts as ended). A pid with the same start time is the same process, not a recycled pid: what
/// lock files compare. Where the start time cannot be read, a live process reports 0.
pub fn process_start_time(pid: u32) -> Option<u64> {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    {
        procinfo::start_time(pid)
    }
    #[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
    {
        unix::alive(pid).then_some(0)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
        None
    }
}

/// ADR-0118 Amendment E: makes this process not dumpable where the system allows it (Linux `PR_SET_DUMPABLE`), so a crash writes no
/// core with what it keeps in memory (the holder's report tokens). A child gets its own setting back when it runs its program
/// (`execve`), so the agents the holder starts are not changed. `false` where nothing was changed (every other system, or a refusal).
pub fn forbid_core_dumps() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::forbid_core_dumps()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// The path of the program process `pid` runs (as it was when it started: a file an update replaced since is named by its path):
/// Linux only, where the namespaces profile is. `None` on every other system, and when the process cannot be read.
pub fn process_program(pid: u32) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        linux::process_program(pid)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        None
    }
}

/// t-4575: whether the program process `pid` runs was replaced on disk since it started (an update put a new file at its path):
/// Linux only. A node in that state is still the old image, which an AppArmor profile naming that path may no longer cover, so its
/// confined starts can lose their namespaces until it restarts (ADR-0151, ADR-0160 step 3). `false` on every other system, and when
/// anything about the process or the path cannot be read.
pub fn program_replaced(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::program_replaced(pid)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        false
    }
}

/// Asks process `pid` to end: `SIGTERM` on Unix. Windows: its stop event when it has one ([`catch_stop_requests`]: a supervisor, a node,
/// the holder), `TerminateProcess` when it has none.
pub fn terminate_process(pid: u32) -> io::Result<()> {
    // Pid 0 is no process of ours on any platform (on Unix it would signal the caller's whole process group).
    if pid == 0 {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    #[cfg(unix)]
    {
        unix::terminate(pid)
    }
    #[cfg(windows)]
    {
        if windows::request_stop(pid) {
            return Ok(());
        }
        winproc::terminate(pid)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// Asks process `pid` to end, as [`terminate_process`] does, only when it is still the process that started at `start` (as
/// [`process_start_time`] reads it, the value a pid file or a lock records with the pid). `NotFound` when no such process runs (it ended,
/// or its pid now belongs to another process), and nothing is sent then.
///
/// Linux: a pidfd is opened first, which names that one process for good; the start time is then read and compared, and the signal is
/// sent through the pidfd (`pidfd_send_signal`), so a pid handed to another process between the check and the signal is never signalled
/// (the pidfd's own process has ended: `ESRCH`). On a kernel without pidfds (before 5.3) it falls back to the check, then the signal.
/// Windows: one handle, on which the start time is read, held while the process is asked to stop or ended. macOS: the check, then [`terminate_process`]: a few
/// microseconds remain between them, in which the process would have to end and its pid be given to another process for that one to be
/// signalled.
pub fn terminate_if_started(pid: u32, start: u64) -> io::Result<()> {
    if pid == 0 {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    #[cfg(target_os = "linux")]
    {
        linux::terminate_if_started(pid, start)
    }
    #[cfg(windows)]
    {
        winproc::terminate_if_started(pid, start)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        if process_start_time(pid) != Some(start) {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        terminate_process(pid)
    }
}

/// The variable through which [`spawn_bound`] tells a child (on Unix) which process it must end with; [`end_with_supervisor`] reads
/// and removes it.
const SUPERVISOR_VAR: &str = "AGORA_SUPERVISOR_PID";

/// Starts `cmd` bound to this process: the child ends when this process ends, however it ends (stopped, killed, crashed), so a
/// supervisor never leaves its child behind (ADR-0062 item 8).
///
/// Windows: the first call puts this process into a job of its own that ends every process in it when it is closed
/// (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`); only this process holds the job, so it closes when this process ends. The child starts
/// inside it, so there is no moment when it runs unbound. Processes in the job may still leave it on purpose
/// (`JOB_OBJECT_LIMIT_BREAKAWAY_OK`), as [`spawn_detached`] does. When this process may not join a job, the child starts unbound
/// and [`Bound::bound`] says so.
///
/// Unix: the child learns this process's id from its environment and must call [`end_with_supervisor`] first thing (Linux:
/// `PR_SET_PDEATHSIG`; macOS: a `kqueue` exit watch), which ends it with `SIGTERM` when this process ends. Spawn and wait from
/// the same thread, one that lives as long as the child: Linux ties the signal to the thread that started the child.
pub fn spawn_bound(cmd: &mut std::process::Command) -> io::Result<Bound> {
    #[cfg(windows)]
    {
        let bound = winproc::join_kill_on_close_job();
        // As `spawn_detached` started it before: no console of its own (a console-less parent's child would get a new one, a
        // window whose closing would end it) and out of any Ctrl-C group.
        std::os::windows::process::CommandExt::creation_flags(cmd, winproc::DETACHED_FLAGS);
        Ok(Bound {
            child: cmd.spawn()?,
            bound,
        })
    }
    #[cfg(not(windows))]
    {
        cmd.env(SUPERVISOR_VAR, std::process::id().to_string());
        Ok(Bound {
            child: cmd.spawn()?,
            bound: cfg!(any(target_os = "linux", target_os = "macos")),
        })
    }
}

/// Whether [`spawn_bound`] can bind a child here: a supervisor asks before starting anything, and refuses to start a child that could
/// outlive it. Windows: joins the job (once) and says whether that worked; Linux and macOS: yes; other systems: no.
pub fn children_can_be_bound() -> bool {
    #[cfg(windows)]
    {
        winproc::join_kill_on_close_job()
    }
    #[cfg(not(windows))]
    {
        cfg!(any(target_os = "linux", target_os = "macos"))
    }
}

/// A child started by [`spawn_bound`].
#[derive(Debug)]
pub struct Bound {
    pub child: std::process::Child,
    /// False when the child does not end with this process (Windows: this process could not join a job; a Unix system without a
    /// parent-exit watch).
    pub bound: bool,
}

/// For a child that is not this project's own program (it never calls [`end_with_supervisor`]): a supervisor killed outright does not
/// leave it, or what it started in a process group of its own ([`own_process_group`]; `npx` runs the real server as its child),
/// running. Linux makes the kernel send the child `SIGTERM` when this process ends (`PR_SET_PDEATHSIG`, set in the child before it
/// runs; and at once when this process ended before that; spawn from a thread that lives as long as the child, since Linux ties the
/// signal to the thread that started it), and, as on macOS, a small watcher forked off the child before it runs sends `SIGTERM` to the
/// child's process group (the child alone when it leads none) once this process has ended, and ends with the child otherwise (Linux:
/// pidfds, 5.3 and later; without them the child alone is told). macOS, which has no parent-death signal, has only the watcher.
/// After the child's own end it looks on for 2 s at most while the group has a member, and ends that too when this process goes in that
/// time (t-17072, macOS t-19521). Elsewhere it does nothing.
///
/// The child's whole group ends on *any* end of this process, a clean one included. Its callers are the shared MCP server launcher
/// (`crates/agora/src/mcplaunch.rs`) and the node's flow checks (`agora-node/src/flow_checks.rs`, t-10418: a node that dies outright
/// has no clean-up of its own to end a check's shell); agents and the terminal holder, which must outlive the node, never use it.
///
/// Its watcher is forked in the child before `exec`, so the child holds copies of every descriptor of this process for two more
/// forks and a wait. In the small launcher that is about 1.5 ms; at the node's size (measured on blackview, 120 MB resident, 35
/// threads) it is about 15 ms per spawn, 31 to 36 ms at p99, against about 6.5 ms for a plain fork. That is too much for the node's
/// hot paths (agent starts, terminals), so those never use it. A flow check is bound through [`PipedStart::end_with_parent`]: on
/// Linux the start step binds it, so the node forks nothing for it (t-10811: on gmktec at the node's shape the fork path held the
/// node's descriptors 15 ms at the median and stalled another thread's 1 MiB mapping up to 4 ms at p99).
///
/// Called after a confinement is put on the child (on macOS that makes a new command): on Linux the watcher then runs inside the
/// child's Landlock domain, which limits files and nothing the watcher calls; on macOS it is forked before `sandbox-exec`, so
/// unconfined. It sends `SIGTERM` only: a child that traps or ignores it survives the end of this process. A flow check
/// interrupted by the node's end is simply not answered.
pub fn end_with_parent(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(target_os = "linux")]
    linux::end_with_parent(cmd);
    #[cfg(target_os = "macos")]
    macos::end_with_parent(cmd);
    cmd
}

/// In a child started by [`spawn_bound`]: arranges for this process to end when its supervisor ends, and removes the variable that
/// named it so nothing this process starts inherits it. Does nothing in a process started any other way. Call it at the very start
/// of `main`, before any other thread exists (it changes the environment).
///
/// Whether what else the environment says of a supervisor can be this process's own (t-19541): on Unix only when that variable was
/// there, which no process started by this one inherits; on Windows, where a supervisor does not name itself, always.
pub fn end_with_supervisor() -> bool {
    let Some(value) = std::env::var_os(SUPERVISOR_VAR) else {
        return cfg!(windows);
    };
    std::env::remove_var(SUPERVISOR_VAR);
    let parent = value.to_str().and_then(|v| v.parse::<u32>().ok());
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(parent) = parent {
        procinfo::end_with(parent);
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let _ = parent;
    true
}

/// Waits until `child` has ended without reaping it (Unix `waitid` with `WNOWAIT`): its pid stays its own, so a stop request passed
/// on by pid between this and the reaping [`std::process::Child::wait`] cannot reach a process that got the pid again. Windows: waits
/// on the child's process handle, which `child` keeps open, so its pid is not given to another process meanwhile either.
pub fn wait_unreaped(child: &std::process::Child) -> io::Result<()> {
    #[cfg(unix)]
    {
        unix::wait_unreaped(child.id())
    }
    #[cfg(windows)]
    {
        windows::wait_child(child)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = child;
        Ok(())
    }
}

/// The signal that ended a process, where there are signals (Unix); `None` for an exit with a code.
pub fn exit_signal(status: &std::process::ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    {
        std::os::unix::process::ExitStatusExt::signal(status)
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        None
    }
}

/// For a supervisor, and for `agora node`, which stops cleanly on them (ADR-0104 O2): from now on `SIGTERM`, `SIGINT` and `SIGHUP` do
/// not end this process; they set [`stop_requested`] and are passed on as `SIGTERM` to the process named by [`forward_stop_to`] (none
/// unless it is set). Windows (M2.6): an event named for this process is the request instead (what [`terminate_process`] sets, as
/// `agora down` does), set into [`stop_requested`] and passed on the same way; so are Ctrl-C and Ctrl-Break in its console.
pub fn catch_stop_requests() -> io::Result<()> {
    #[cfg(unix)]
    {
        unix::catch_stop_requests()
    }
    #[cfg(windows)]
    {
        windows::catch_console_keys();
        windows::catch_stop_event()
    }
    #[cfg(not(any(unix, windows)))]
    {
        Ok(())
    }
}

/// [`catch_stop_requests`] for a process that stops cleanly on the first request (ADR-0104 O2: `agora node`): a signal that was ignored
/// when this is called stays ignored (`nohup`, a background job), and a second request ends the process at once, as the signal would
/// have without the catch. A request less than a second after the first is that first one reaching the process again, not a second
/// (#1119 item 4: Ctrl-C on a foreground `agora supervise node` signals the node and its supervisor, which passes its own on), and is
/// not acted on. Windows: the session's end (a log off, a shutdown, a restart) and the console's closing are the stop
/// request, and the system is held off while the process stops (a few seconds at most); so is the event [`catch_stop_requests`] makes
/// (M2.6: `agora down` asks the node to stop through its supervisor, as on Unix), and so are Ctrl-C and Ctrl-Break in the process's
/// console (t-19321), of which a second one ends the process at once.
pub fn catch_stop_requests_once() -> io::Result<()> {
    #[cfg(unix)]
    {
        unix::catch_stop_requests_once()
    }
    #[cfg(windows)]
    {
        windows::stop_once();
        windows::catch_console_keys();
        windows::catch_session_end()?;
        windows::catch_stop_event()
    }
    #[cfg(not(any(unix, windows)))]
    {
        Ok(())
    }
}

/// t-13371: asks to hear the end of the session before the agents do, for `agora node run` only (never another `agora` command,
/// never an agent or the holder; its supervisor asks for the opposite, [`end_with_session_last`]). Windows tells a session's
/// processes of a log off, a shutdown or a restart in the order of their shutdown level, highest first, console control events
/// included (`SetProcessShutdownParameters`, documented); every process starts at the default level, so the node and the agents it
/// runs had no fixed order, and an agent that Windows ended before the node heard of it could be recorded as ended (not offered to
/// Resume). The level is the process's own: a child started afterwards starts at the default again (shown by the test). What
/// Windows does at a real log off was not seen: it rests on that documentation. Elsewhere nothing to do: `Ok`. An error is the
/// caller's to log; the start goes on.
pub fn hear_session_end_first() -> io::Result<()> {
    #[cfg(windows)]
    {
        windows::hear_session_end_first()
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

/// t-13371: the node's supervisor asks to be ended last at a log off, a shutdown or a restart (Windows): it hears no session end
/// of its own and holds the node in a job that ends with it, so ended before the node it would end the node before the node had
/// heard. The order is Windows' documented one (see [`hear_session_end_first`]); not seen at a real log off. Elsewhere nothing to
/// do: `Ok`.
pub fn end_with_session_last() -> io::Result<()> {
    #[cfg(windows)]
    {
        windows::end_with_session_last()
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

/// The process a stop request caught by [`catch_stop_requests`] is passed on to (`None`: no one, between children).
pub fn forward_stop_to(pid: Option<u32>) {
    #[cfg(unix)]
    unix::forward_stop_to(pid);
    #[cfg(windows)]
    windows::forward_stop_to(pid);
    #[cfg(not(any(unix, windows)))]
    let _ = pid;
}

/// Whether [`catch_stop_requests_once`] catches anything here: Unix (the signals), and Windows (the session's end, and the stop event
/// [`terminate_process`] sets).
pub const STOP_REQUESTS_CAUGHT: bool = cfg!(any(unix, windows));

/// Ends this process as the stop request caught by [`catch_stop_requests`] would have ended it without the catch (Unix: that signal,
/// with its default action again; `SIGTERM` when none was caught), so whoever waits for it (a supervisor, a shell, a service manager)
/// sees the same end as before. For a process that stopped cleanly after the request (ADR-0104 O2: `agora node`). Other threads are not
/// waited for. Windows: exit code 1 after a stop event (what `TerminateProcess` gave it before, M2.6), so a supervisor that was not asked
/// itself starts it again as it does after `SIGTERM` on Unix; 0 after the session's end. Elsewhere: exit code 0.
pub fn end_as_stopped() -> ! {
    #[cfg(unix)]
    {
        unix::end_as_stopped()
    }
    #[cfg(windows)]
    {
        windows::end_as_stopped()
    }
    #[cfg(not(any(unix, windows)))]
    {
        std::process::exit(0)
    }
}

/// How often [`wait_stop_request`] looks where nothing can wake it.
const STOP_LOOK: std::time::Duration = std::time::Duration::from_millis(100);

/// Waits until a stop request was caught ([`stop_requested`]), `limit` at most; whether one was. Unix: asleep until the signal, however
/// many threads wait. Elsewhere it looks every 100 ms.
pub fn wait_stop_request(limit: std::time::Duration) -> bool {
    #[cfg(unix)]
    {
        unix::wait_stop_request(limit)
    }
    #[cfg(not(unix))]
    {
        poll_stop_request(limit)
    }
}

fn poll_stop_request(limit: std::time::Duration) -> bool {
    let from = std::time::Instant::now();
    while !stop_requested() {
        let left = limit.saturating_sub(from.elapsed());
        if left.is_zero() {
            return false;
        }
        std::thread::sleep(left.min(STOP_LOOK));
    }
    true
}

/// t-15523: whether the operating system's session end was heard and is certain, since [`catch_stop_requests_once`]: on Windows a
/// `WM_ENDSESSION` that says the session ends, or a log off or shutdown reaching the console handler; never a query still to be called
/// off, a console's closing or another process's stop request. Elsewhere `false`: their order at a shutdown is another one.
pub fn os_session_ended() -> bool {
    #[cfg(windows)]
    {
        windows::session_ended()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Whether a stop request was caught since [`catch_stop_requests`] or [`catch_stop_requests_once`] (Windows: the session's end).
pub fn stop_requested() -> bool {
    #[cfg(unix)]
    {
        unix::stop_requested()
    }
    #[cfg(windows)]
    {
        windows::session_ending()
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

/// K19 (shutdown safety): hears an OS shutdown before anything is signalled, so the caller writes its state first. Linux: logind's
/// delay lock on the system bus (`PrepareForShutdown`), taken as `who` for the reason `why` (both shown to the person by
/// `systemd-inhibit --list`, so the caller's own words); `on_notice` runs on a thread of its own when a shutdown is announced, the
/// shutdown waits until it returns or 3 s passed (logind waits at most its `InhibitDelayMaxSec`, 5 s by default), and
/// [`os_shutdown_coming`] is true from just before it runs until the shutdown is called off or the bus connection ends. The bus is
/// tried until it answers, off the caller's thread. An error where there is no such notice (`Unsupported`: macOS and Windows, whose
/// session end is already a stop request, [`catch_stop_requests_once`]) or its thread cannot start.
pub fn watch_os_shutdown(
    who: &str,
    why: &str,
    on_notice: Box<dyn Fn() + Send + Sync>,
) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        linux::watch_os_shutdown(who, why, on_notice)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (who, why, on_notice);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// K19 (`agora doctor`): whether this machine announces a shutdown to the node ([`watch_os_shutdown`] can take its lock): on Linux,
/// whether logind answers on the system bus within a second (`Some(false)`: no logind, as in a container or a distribution without
/// systemd, so a shutdown is not announced and the node writes its state only when it is signalled). `None` off Linux, where there is
/// no such notice to miss.
pub fn shutdown_notice_available() -> Option<bool> {
    #[cfg(target_os = "linux")]
    {
        Some(linux::shutdown_notice_available())
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Writes one line to this process's log (stderr); a log that takes none is no error. The line is put together first and goes in one
/// write: stderr is not buffered, so each part of a formatted line was a write of its own, each waited for a slow disk, and the lock
/// on stderr was held over all of them, with every other thread that had a line to say behind it (t-13529). A service's line starts
/// with its time ([`time_log_lines`]). With [`start_log_writer`] the caller only offers it to a bounded queue.
pub fn log_line(line: std::fmt::Arguments<'_>) {
    log_writer::write(formatted_line(line));
}

fn formatted_line(line: std::fmt::Arguments<'_>) -> String {
    let at = LOG_TIMES
        .load(std::sync::atomic::Ordering::Relaxed)
        .then(std::time::SystemTime::now);
    format_at(at, line)
}

static LOG_TIMES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// From here on each [`log_line`] of this process starts with its moment ([`log_time`]): for a service, whose log is read days later.
/// Only where the log needs it ([`log_needs_time`]), and never for a command, whose error output is an answer.
pub fn time_log_lines() {
    LOG_TIMES.store(log_needs_time(), std::sync::atomic::Ordering::Relaxed);
}

/// Whether what this process writes to its error output is read later without a time: not on a terminal, where a person reads it as it
/// comes, nor in the systemd journal, which keeps the time of each line itself. The services Agora sets up write to files
/// (`supervise --log`); a unit of the person's own that runs `agora node run` or `agora hub run` writes to the journal.
pub fn log_needs_time() -> bool {
    !io::IsTerminal::is_terminal(&io::stderr()) && !stderr_is_the_journal()
}

/// Whether this process's error output is the journal's stream: `JOURNAL_STREAM` names the device and inode of the one systemd gave it.
/// A child whose output was sent elsewhere still has the variable, so the numbers are compared (systemd.exec(5)).
fn stderr_is_the_journal() -> bool {
    #[cfg(unix)]
    {
        use std::os::fd::AsFd;
        use std::os::unix::fs::MetadataExt;
        let Some(named) = std::env::var_os("JOURNAL_STREAM") else {
            return false;
        };
        io::stderr()
            .as_fd()
            .try_clone_to_owned()
            .and_then(|fd| std::fs::File::from(fd).metadata())
            .is_ok_and(|m| names_stream(&named.to_string_lossy(), m.dev(), m.ino()))
    }
    #[cfg(not(unix))]
    {
        false
    }
}

/// Whether `JOURNAL_STREAM`'s value (`device:inode`, decimal) names this stream.
#[cfg(unix)]
fn names_stream(value: &str, dev: u64, ino: u64) -> bool {
    value
        .split_once(':')
        .is_some_and(|(d, i)| d.parse() == Ok(dev) && i.parse() == Ok(ino))
}

fn format_at(at: Option<std::time::SystemTime>, line: std::fmt::Arguments<'_>) -> String {
    let mut text = at.map_or_else(String::new, |at| log_time(at) + " ");
    let _ = std::fmt::Write::write_fmt(&mut text, line);
    text.push('\n');
    text
}

/// A log line's moment, `2026-12-24T06:52:03Z`: UTC, so the logs of two machines can be laid side by side. It is the machine's clock,
/// which can be set back: a line's place in the file is its order, not its time.
pub fn log_time(at: std::time::SystemTime) -> String {
    let secs = at
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (y, mo, d) = utc_date(secs);
    let (h, m, s) = (secs % 86_400 / 3600, secs % 3600 / 60, secs % 60);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

/// The UTC year, month and day of a moment in seconds since 1970-01-01 (Howard Hinnant's algorithm).
pub fn utc_date(secs: u64) -> (i64, i64, i64) {
    let z = i64::try_from(secs / 86_400).unwrap_or(0) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(mo <= 2), mo, d)
}

/// Whether [`watch_os_shutdown`] heard an OS shutdown announced and not called off since; `false` where there is no such notice.
pub fn os_shutdown_coming() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::os_shutdown_coming()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Opens `path` to append (creating it) for a best-effort log in a folder its caller already keeps private, such as the node's
/// `<data>/device-trust.log`: a new file is the user's only on Unix (`0o600`); on Windows it inherits the folder's ACL. Unlike
/// [`open_append_private`] it follows a link and accepts an existing file of any owner, so a data folder reached through a link, or
/// a log an elevated command created, keeps being written.
pub fn open_append_owner_created(path: &std::path::Path) -> io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    unix::owner_only_on_create(&mut options);
    options.open(path)
}

/// Opens `path` to append for a log a process writes for itself (`agora supervise --log`), so that nothing planted in the Agora folder
/// can redirect what is written or change another file's permissions (`InvalidInput` when it refuses):
/// - the folder it is in is opened as itself, never through a link or junction, and the log is opened against that folder (Unix
///   `openat`; Windows: the folder is held so it can be neither renamed nor removed, and the log is checked to be inside it);
/// - a new log is created exclusively, readable and writable by the user only (never executable) from its creation on;
/// - an existing log is opened without following a link and refused when it is a link, not a regular file, has another name (a hard
///   link) or (Unix) belongs to another user; it is then made the user's only through its own handle.
///
/// The folders above the log's own (the Agora folder and its parents) are the user's choice and are not checked.
pub fn open_append_private(path: &std::path::Path) -> io::Result<std::fs::File> {
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    #[cfg(unix)]
    {
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        unix::open_private(dir, name, true)
    }
    #[cfg(windows)]
    {
        windows::open_private(dir, path, true)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = dir;
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    }
}

/// Checks, before a caller replaces `path` with a new file renamed over it, that what is there now is a plain file of this user's with
/// one name, or nothing at all (agora-ac's N3 on t-3740: `agora node typing` rewrites the node's policy file). `Ok` when nothing is
/// there; `InvalidInput` for a link (Windows: any reparse point), a second name or anything that is not a plain file; `PermissionDenied`
/// for a file another user owns. The name is looked at as itself, never through a link, and nothing about the file changes.
pub fn check_own_file(path: &std::path::Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        unix::check_own_file(path)
    }
    #[cfg(windows)]
    {
        windows::check_own_file(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Ok(())
    }
}

/// Refusals: `InvalidInput` for a link, a second name or not a plain file or folder; `PermissionDenied` for one another user owns.
///
/// Opens (creating it) a lock file a process takes with `File::lock`, with every check of [`open_append_private`]: its folder opened as
/// itself, never through a link; a new file private from its creation (mode 0600, an owner-only ACL); an existing one a regular file
/// with one name and (Unix) this user's, made private through its handle. Read and write, never truncated. Another local user can then
/// neither open it to hold the lock nor plant a link that makes the lock land on another file. On Windows the file is not shared for
/// delete: while any process has it open it can be neither renamed nor removed ([`LOCK_FILES_MANDATORY`]).
pub fn open_lock_private(path: &std::path::Path) -> io::Result<std::fs::File> {
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    #[cfg(unix)]
    {
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        unix::open_private(dir, name, false)
    }
    #[cfg(windows)]
    {
        windows::open_private(dir, path, false)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = dir;
        std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)
    }
}

/// Makes `to` a symbolic link with the same target as the link `from` (the target is copied as written, never followed or resolved).
/// Used when a folder is copied across file systems (ADR-0134 Amendment A, an account folder's move). `Unsupported` where links need a
/// privilege the node does not ask for (Windows): the caller then keeps the folder where it was.
pub fn copy_link(from: &std::path::Path, to: &std::path::Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(std::fs::read_link(from)?, to)
    }
    #[cfg(not(unix))]
    {
        let _ = (from, to);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// Whether [`ensure_private_dir`]'s `PermissionDenied` means the folder is another user's, or one this user cannot open to check (t-5219
/// F2560). True on Unix, where the owner is one uid. Windows also counts as this user's what an elevated run of theirs made (owned by
/// the Administrators group) only while running elevated, so a folder the person still uses gives the same answer when they are not.
pub const PRIVATE_DIR_OWNER_IS_EXACT: bool = cfg!(unix);

/// Creates a new private directory. Fails if the name is already taken, including by a link.
pub fn create_private_dir_new(dir: &std::path::Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(dir)
    }
    #[cfg(windows)]
    {
        windows::create_dir_owner_only(dir)
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(unsupported_io("creating a private directory"))
    }
}

/// Makes `dir` exist as a folder only its user can enter (Unix 0700; Windows an owner-only ACL inherited by what it holds), creating it
/// when missing, private from its creation (never open to what its parent passes on, not even for a moment). `InvalidInput` when it is a link or not a folder; `PermissionDenied` when it belongs to another user (see [`PRIVATE_DIR_OWNER_IS_EXACT`]): a private folder is never reached
/// through a link, and is checked and changed through one handle of the folder itself.
pub fn ensure_private_dir(dir: &std::path::Path) -> io::Result<()> {
    if std::fs::symlink_metadata(dir).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
        }
        #[cfg(windows)]
        {
            if let Some(parent) = dir.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            match windows::create_dir_owner_only(dir) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                _ => {}
            }
        }
        #[cfg(not(any(unix, windows)))]
        std::fs::create_dir_all(dir)?;
    }
    // Checked and made private through one handle of the folder itself: never through a link, and only when it is this user's.
    #[cfg(unix)]
    {
        unix::ensure_private_dir(dir)
    }
    #[cfg(windows)]
    {
        windows::ensure_private_dir(dir)
    }
    #[cfg(not(any(unix, windows)))]
    {
        restrict_to_owner(dir)
    }
}

/// What a folder's access allows other users, as [`folder_access`] reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderAccess {
    /// There is no folder at that path.
    Missing,
    /// Only its user can enter it (Windows: besides the system and the Administrators group, which can anyway).
    OwnerOnly,
    /// Another user can enter or list it, or it belongs to another user.
    OpenToOthers,
}

/// Whether users other than this one can enter `dir`, read only: nothing is created or changed (`agora doctor`, for the folder agents'
/// copies of the person's projects go in, which [`ensure_private_dir`] closes at each start where it can). Unix: another owner, or any
/// group or other permission bit, unless a folder above it prevents traversal (a closed home). On macOS an ACL may also grant
/// listing or traversal to another user or a group, including traversal through a mode-closed parent.
/// Windows: an access list (no list at all included) that lets anyone but this user, the system,
/// Administrators or the owner's own entry read or list it; entries only passed on to what the folder will hold are not its own access.
/// An error when the folder's access cannot be read: that is no answer either way.
pub fn folder_access(dir: &std::path::Path) -> io::Result<FolderAccess> {
    #[cfg(unix)]
    {
        unix::folder_access(dir)
    }
    #[cfg(windows)]
    {
        windows::folder_access(dir)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = dir;
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// True where this build has a way to register a program to start at the user's login (ADR-0062 item 6): Windows (a logon task),
/// Linux (a systemd user unit) and macOS (a LaunchAgent). Whether this machine can use it is [`services_available`], asked at run time.
pub const SERVICES_SUPPORTED: bool = cfg!(any(windows, target_os = "linux", target_os = "macos"));

/// True where a login service starts only while the user is logged in unless the system is told otherwise, which Agora never does
/// itself (Linux: a systemd user manager runs from boot only with `loginctl enable-linger`). The caller says so after installing.
pub const SERVICES_NEED_LINGER_FOR_BOOT: bool = cfg!(target_os = "linux");

/// True where sending to the local network needs a per-program permission the person gives (macOS: System Settings > Privacy & Security >
/// Local Network): what a refused send is then told as ([`send_refused_by_privacy`]).
pub const NETWORK_SEND_NEEDS_PERMISSION: bool = cfg!(target_os = "macos");

/// What Windows Firewall's stored rules say about inbound `ports` (protocol number, local port: 6 TCP, 17 UDP) to a program, per
/// network profile ([`firewall`]): the program of the live process `pid` (a running hub), else this one. `None` on other systems,
/// and when the rules cannot be read. Returns the program it weighed, for the sentence.
pub fn firewall_reach(pid: Option<u32>, ports: &[(u8, u16)]) -> Option<(PathBuf, firewall::Reach)> {
    #[cfg(windows)]
    {
        // ADR-0188 (S3): a hub started as `wing.exe` is asked about as that file: Windows judges the program that runs, and a rule for
        // `agora.exe` says nothing of it.
        let program = pid
            .and_then(|p| winproc::image_path(p).ok())
            .or_else(|| std::env::current_exe().ok())?;
        let reach = windows::firewall_reach(&program, ports).ok()?;
        Some((program, reach))
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, ports);
        None
    }
}

/// Whether a send to the local network failed because the system refused it (macOS's Local Network privacy answers `EHOSTUNREACH` to
/// every multicast and broadcast send of a program it has not allowed; a firewall rule answers `EPERM`), not because the network is
/// down. Discovery says so instead of finding nothing.
pub fn send_refused_by_privacy(e: &io::Error) -> bool {
    #[cfg(unix)]
    {
        unix::send_refused_by_privacy(e)
    }
    #[cfg(windows)]
    {
        windows::send_refused_by_privacy(e)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = e;
        false
    }
}

/// Whether a connection (a TCP dial) failed because the system refused it rather than because the other side is not there: a refusal
/// [`send_refused_by_privacy`] names, except that "no route to host" counts only where sending to the local network needs a permission
/// ([`NETWORK_SEND_NEEDS_PERMISSION`], macOS, whose Local Network privacy answers a dial to the LAN that way). Elsewhere it is what a
/// machine that is off answers, so only "not permitted" (a firewall rule) counts there.
pub fn connect_refused_by_system(e: &io::Error) -> bool {
    send_refused_by_privacy(e)
        && (NETWORK_SEND_NEEDS_PERMISSION || e.kind() == io::ErrorKind::PermissionDenied)
}

/// True where a program replaced by an update must be allowed onto the local network again before a login service can reach a hub
/// on another machine (macOS: Privacy & Security > Local Network keeps the permission per binary; measured with 0.3.12 → 0.3.13,
/// unsigned builds). The caller says so after an update when a service is registered.
pub const SERVICES_NEED_NETWORK_PERMISSION_AFTER_UPDATE: bool = cfg!(target_os = "macos");

/// Whether this machine can register a login service now: [`SERVICES_SUPPORTED`], and on Linux a `systemctl` (systemd's per-user
/// services) found on `PATH`, on macOS a login session (`launchctl print gui/<uid>`; none over SSH while nobody is logged in at the
/// screen). Asked at run time, not when Agora was built: one Linux binary runs with and without systemd.
pub fn services_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::services_available()
    }
    #[cfg(target_os = "macos")]
    {
        macservice::available()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        SERVICES_SUPPORTED
    }
}

/// Why a path or argument of a [`ServiceSpec`] cannot go into this system's service entry as it is (see [`service_refusal`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceRefusal {
    /// The system would read part of it as a variable (Windows expands `%VAR%` in a task's command line).
    Expands,
    /// Not valid Unicode, or a form the entry cannot carry (systemd drops spaces at the start or end of a folder).
    CannotCarry,
    /// A line break, a NUL or another control character (a systemd unit is read line by line).
    ControlCharacter,
    /// Not a full path: the program and the working directory must start at the root.
    NotAbsolute,
    /// A backslash in the working directory (systemd writes it unquoted, and a `\` at a line's end joins the next line).
    Backslash,
    /// A quote (`"`, `'`) or a backslash in the program's path: systemd refuses to run such an executable.
    ProgramCharacter,
}

/// The first path or argument of `spec` this system's service entry cannot carry as it is, and why; `None` when all can. The caller
/// asks before saying what it registers; [`service_install`] refuses the same ones with `InvalidInput`.
pub fn service_refusal(spec: &ServiceSpec) -> Option<(std::ffi::OsString, ServiceRefusal)> {
    #[cfg(target_os = "linux")]
    {
        linux::service_refusal(spec)
    }
    #[cfg(target_os = "macos")]
    {
        macservice::refusal(spec)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        // A Windows task: `%` expands, and every value must be Unicode without XML-forbidden control chars.
        let xml_forbidden = |c: char| {
            matches!(
                c as u32,
                0x00..=0x08 | 0x0B | 0x0C | 0x0E..=0x1F | 0xFFFE | 0xFFFF | 0xFDD0..=0xFDEF
            )
        };
        std::iter::once(spec.program.as_os_str())
            .chain(spec.args.iter().map(std::ffi::OsString::as_os_str))
            .chain(std::iter::once(spec.work_dir.as_os_str()))
            .find_map(|a| match a.to_str() {
                None => Some((a.to_owned(), ServiceRefusal::CannotCarry)),
                Some(t) if t.contains('%') => Some((a.to_owned(), ServiceRefusal::Expands)),
                Some(t) if t.chars().any(xml_forbidden) => {
                    Some((a.to_owned(), ServiceRefusal::ControlCharacter))
                }
                Some(_) => None,
            })
            .or_else(|| {
                spec.description.chars().any(xml_forbidden).then(|| {
                    (
                        std::ffi::OsString::from(&spec.description),
                        ServiceRefusal::ControlCharacter,
                    )
                })
            })
    }
}

/// A service failure the caller words itself (carried inside the `io::Error` the `service_*` functions return; see
/// [`service_problem`]). Its English `Display` is for logs only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceProblem {
    /// The user's service manager cannot be reached from this session (systemd: no user bus, as in an SSH session without a user
    /// manager, or no systemd at all).
    NoUserManager,
    /// Something Agora did not write is at the service file's place (a link, a folder), and Agora does not replace it.
    InTheWay(PathBuf),
    /// A service of the same name is registered, but Agora did not write it (a unit made by hand): it is neither replaced, stopped
    /// nor removed. The path is its file, or its name when it is registered from elsewhere.
    NotOurs(PathBuf),
    /// Run as root (`sudo`): a login service is the user's own, and root would leave its files in the user's folder. Nothing is done.
    Root,
    /// Neither `XDG_CONFIG_HOME` nor `HOME` names a full path, so there is no folder for the user's service files.
    NoConfigFolder,
    /// After reloading, the service manager did not find the service file that was just written (it reads another folder).
    NotLoaded(PathBuf),
    /// The service manager would also read these files (drop-ins, or another file of the same name), which can change what the service
    /// runs; nothing was registered.
    Overridden(Vec<PathBuf>),
    /// Turned off by the user in the system's own settings (macOS: System Settings > General > Login Items & Extensions, "Allow in
    /// the Background"), which Agora cannot turn on: only the user can, there. Nothing was registered.
    TurnedOffInSettings,
}

impl std::fmt::Display for ServiceProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ServiceProblem::NoUserManager => {
                f.write_str("the user's service manager cannot be reached")
            }
            ServiceProblem::InTheWay(p) => write!(f, "{} is not a plain file", p.display()),
            ServiceProblem::NotOurs(p) => {
                write!(f, "{} was not written by this program", p.display())
            }
            ServiceProblem::Root => f.write_str("refused as root"),
            ServiceProblem::NoConfigFolder => {
                f.write_str("neither XDG_CONFIG_HOME nor HOME is set")
            }
            ServiceProblem::NotLoaded(p) => write!(f, "{} was not loaded", p.display()),
            ServiceProblem::Overridden(ps) => write!(f, "also read: {ps:?}"),
            ServiceProblem::TurnedOffInSettings => f.write_str("turned off in the system settings"),
        }
    }
}

impl std::error::Error for ServiceProblem {}

/// Whether `agora service` may act in this process at all; an error with a [`ServiceProblem`] when not (Linux: run as root, or no
/// folder for the user's units; macOS: run as root). The caller asks before writing anything.
pub fn service_precheck() -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        linux::service_precheck()
    }
    #[cfg(target_os = "macos")]
    {
        macservice::precheck()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        Ok(())
    }
}

/// The files the service manager reads for the service `name` besides Agora's own (Linux: its drop-ins, and the unit file it loaded
/// when that is not Agora's), which can change what it runs. `status` and a repeated `install` name them; [`service_remove`] does not
/// delete them, and the caller names those still there afterwards. Empty elsewhere (launchd reads one file per job: a job of the
/// same label loaded from another file is [`service_foreign`]).
pub fn service_drop_ins(name: &str) -> io::Result<Vec<PathBuf>> {
    #[cfg(target_os = "linux")]
    {
        linux::service_drop_ins(name)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = name;
        Ok(Vec::new())
    }
}

/// Whether the service's file differs from what [`service_install`] would write now (Linux: the unit text; a changed setting of a newer
/// Agora). [`service_install`] then rewrites a file Agora wrote, and refuses one it did not. `false` elsewhere.
pub fn service_unit_differs(spec: &ServiceSpec) -> io::Result<bool> {
    #[cfg(target_os = "linux")]
    {
        linux::service_unit_differs(spec)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = spec;
        Ok(false)
    }
}

/// `Some(file)` when the service `name` is registered but was not written by Agora (Linux: a user unit of the same name made by hand
/// or by another tool): the caller leaves it alone, neither stopping, replacing nor removing it. `None` when it is Agora's own or not
/// registered (Windows: a task of the name without Agora's marker, named by its place in Task Scheduler, `\<name>`; macOS: a file at
/// the LaunchAgent's place without Agora's marker, or the job loaded from another file).
pub fn service_foreign(name: &str) -> io::Result<Option<PathBuf>> {
    #[cfg(target_os = "linux")]
    {
        linux::service_foreign(name)
    }
    #[cfg(target_os = "macos")]
    {
        macservice::foreign(name)
    }
    #[cfg(windows)]
    {
        winservice::foreign(name)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = name;
        Ok(None)
    }
}

/// The `PATH` a login service gets: the spec's, keeping the order but only full paths an entry can carry (an empty or relative entry
/// would mean "the folder the service manager runs it from", which is not the installing shell's; a control character or a Unicode
/// noncharacter cannot go into a unit or a property list). No other variable of the installing shell goes into the entry.
/// Shared by the systemd unit and the LaunchAgent (Windows applies no variables).
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn service_path_variable(env: &[(String, std::ffi::OsString)]) -> Option<String> {
    let (_, value) = env.iter().find(|(k, _)| k == "PATH")?;
    let kept: Vec<String> = std::env::split_paths(value)
        .filter(|p| p.is_absolute())
        .filter_map(|p| p.to_str().map(str::to_owned))
        .filter(|p| !p.chars().any(|c| c.is_control() || is_noncharacter(c)))
        .collect();
    (!kept.is_empty()).then(|| kept.join(":"))
}

/// A Unicode noncharacter (U+FDD0..U+FDEF, and the last two code points of every plane, U+FFFE and U+FFFF among them): XML 1.0
/// cannot carry U+FFFE and U+FFFF, and none of them is ever meant in a path.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn is_noncharacter(c: char) -> bool {
    let n = u32::from(c);
    (0xFDD0..=0xFDEF).contains(&n) || n & 0xFFFE == 0xFFFE
}

/// The [`ServiceProblem`] inside an error a `service_*` function returned, if it is one.
pub fn service_problem(e: &io::Error) -> Option<&ServiceProblem> {
    e.get_ref()?.downcast_ref::<ServiceProblem>()
}

/// A program registered to start when the user logs in, for this user only and without administrator rights (ADR-0062 item 6). The
/// caller (the `agora service` command) builds it; each system writes it in its own form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceSpec {
    /// The service's name in the system (a task, a unit, a launchd label): one name per role, from one constant of the caller.
    pub name: String,
    /// A sentence the system's own lists show.
    pub description: String,
    /// The program, by its full path.
    pub program: PathBuf,
    pub args: Vec<std::ffi::OsString>,
    /// Variables to set for it (the installing shell's `PATH` until ADR-0062 item 5 captures the login environment). Windows ignores
    /// them: a logon task gets the user's own environment.
    pub env: Vec<(String, std::ffi::OsString)>,
    /// Its working directory (the Agora folder); system files the registration needs for a moment are written there, owner-only.
    pub work_dir: PathBuf,
    /// Start the program again when it failed: killed by a signal or an exit with a non-zero code (systemd `Restart=on-failure`, launchd
    /// `KeepAlive = { SuccessfulExit = false }`). The supervisor exits 0 for every end it decided itself under a service (a give-up, a
    /// refusal, a clean stop), so only a crash of the supervisor itself is restarted. Windows has no such setting: ignored.
    pub restart_supervisor_on_failure: bool,
    /// Stopping or restarting the service ends only its supervisor (and, through it, the role); processes the role started in a session
    /// of their own (the terminal holder and its agents, ADR-0079) keep running. systemd: `KillMode=process` instead of
    /// `control-group`. macOS already leaves them (`AbandonProcessGroup` false, and each agent is in its own session, measured) and
    /// Windows does too (the holder breaks away from the supervisor's job, and the logon task's job ends nothing when the task stops,
    /// measured for M2.6): both ignore it.
    pub keep_children_on_stop: bool,
}

/// Whether a service is registered (see [`ServiceSpec`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceState {
    NotInstalled,
    /// Registered; `enabled` is false when it was turned off outside Agora (a disabled task, Login Items, a policy).
    Installed {
        enabled: bool,
    },
}

/// Registers `spec` to start at this user's login (it does not start it: [`service_start`]). `Unsupported` where
/// [`SERVICES_SUPPORTED`] is false; `InvalidInput` for a path or argument the system would change on the way or cannot carry (see
/// [`service_refusal`]). Linux: an owner-only systemd user unit, then `systemctl --user daemon-reload` and `enable`; a unit that is
/// already there with the same text is not written again. macOS: an owner-only LaunchAgent in `~/Library/LaunchAgents`, turned on
/// again (`launchctl enable`) when it was turned off.
pub fn service_install(spec: &ServiceSpec) -> io::Result<()> {
    #[cfg(windows)]
    {
        winservice::install(spec)
    }
    #[cfg(target_os = "linux")]
    {
        linux::service_install(spec)
    }
    #[cfg(target_os = "macos")]
    {
        macservice::install(spec)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = spec;
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// Starts the registered service `name` now, as the system would at login.
pub fn service_start(name: &str) -> io::Result<()> {
    #[cfg(windows)]
    {
        winservice::start(name)
    }
    #[cfg(target_os = "linux")]
    {
        linux::service_start(name)
    }
    #[cfg(target_os = "macos")]
    {
        macservice::start(name)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = name;
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// Unregisters the service `name`; `Ok(false)` when it was not registered. It does not stop what the service started: the caller
/// stops the role through its lock first (ending a Windows task ends only its `conhost`).
pub fn service_remove(name: &str) -> io::Result<bool> {
    #[cfg(windows)]
    {
        winservice::remove(name)
    }
    #[cfg(target_os = "linux")]
    {
        linux::service_remove(name)
    }
    #[cfg(target_os = "macos")]
    {
        macservice::remove(name)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = name;
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// Whether the service `name` is registered, and enabled. An error when the system could not say (access denied, a broken scheduler,
/// no user service manager in this session: [`ServiceProblem::NoUserManager`]): never reported as "not registered".
pub fn service_status(name: &str) -> io::Result<ServiceState> {
    #[cfg(windows)]
    {
        winservice::status(name)
    }
    #[cfg(target_os = "linux")]
    {
        linux::service_status(name)
    }
    #[cfg(target_os = "macos")]
    {
        macservice::status(name)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = name;
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// t-6046: the program the registered login service `name` runs, as its registration says. Linux reads it back from the unit Agora
/// wrote; elsewhere it is not read yet (`None`), and callers say only what holds without it.
pub fn service_program(name: &str) -> Option<std::path::PathBuf> {
    #[cfg(target_os = "linux")]
    {
        linux::service_program(name)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = name;
        None
    }
}

/// t-10452: the Agora folder the registered login service `name` runs, as its registration says. Linux reads it back from the unit Agora
/// wrote, macOS from the job file Agora wrote (t-13285), Windows from the task Agora wrote (F518610).
pub fn service_home(name: &str) -> Option<std::path::PathBuf> {
    #[cfg(target_os = "linux")]
    {
        linux::service_home(name)
    }
    #[cfg(target_os = "macos")]
    {
        macservice::service_home(name)
    }
    #[cfg(windows)]
    {
        winservice::service_home(name)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = name;
        None
    }
}

/// F518611: whether another program has `path` open in a way that keeps it from being renamed or removed (Windows: an open of it that
/// shares nothing is refused with a sharing violation). `Ok(false)` for a file that is not there, and where an open file can be renamed
/// (Unix). Only asks: nothing is changed, and the open it makes to ask is closed at once.
pub fn held_open_elsewhere(path: &Path) -> io::Result<bool> {
    #[cfg(windows)]
    {
        windows::held_open_elsewhere(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(false)
    }
}

/// t-6046: the command a person runs to restart these registered login services, when this system has one to name (Linux:
/// `systemctl --user restart …`); `None` elsewhere.
pub fn service_restart_command(names: &[String]) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        linux::service_restart_command(names)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = names;
        None
    }
}

/// Removes the app's own notifications the system still lists (the desktop shell, before it shows its next one, t-395 F6). On macOS
/// each listed notification keeps a wait for its click (a thread, and a poll of the list on the main run loop) until it is clicked or
/// removed: fifty cost about a fifth of a core, ten about 3 % (measured on macOS 27.2). The shell's newest notification stands for
/// what waited, so the earlier ones go. Call it on the main thread. Elsewhere there is nothing to remove: a Windows toast's wait ends
/// when it leaves the screen, and on Linux the plugin keeps one connection for all of them.
pub fn clear_app_notifications() {
    #[cfg(target_os = "macos")]
    macos::clear_app_notifications();
}

/// Shows one notification of the system's own, with `title` and `body` (ADR-0048 decision 5: the desktop shell tells the user that
/// approvals wait while its window is out of sight). No library: the system's own notifier is run by its full path with a fixed
/// argument list, and the words travel as separate arguments (Linux `notify-send`) or as
/// environment variables (Windows PowerShell), never inside a script, so no text can change what runs. The words come from
/// `locales/` (the caller's). Waits for the notifier; `NotFound` where there is none (Linux without `notify-send`),
/// `PermissionDenied` where the user turned notifications off (Windows), `Unsupported` on macOS for now (see `macos.rs`).
pub fn desktop_notify(title: &str, body: &str) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        macos::desktop_notify(title, body)
    }
    #[cfg(target_os = "linux")]
    {
        linux::desktop_notify(title, body)
    }
    #[cfg(windows)]
    {
        winservice::desktop_notify(title, body)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = (title, body);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// This machine's name (`gethostname` on Unix, `COMPUTERNAME` on Windows), if it has one.
pub fn hostname() -> Option<String> {
    #[cfg(unix)]
    {
        unix::hostname()
    }
    #[cfg(windows)]
    {
        std::env::var("COMPUTERNAME")
            .ok()
            .filter(|n| !n.trim().is_empty())
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

/// One address of one network interface of this machine (see [`interface_addresses`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceAddr {
    /// The interface's name as the system gives it (`eth0`, `en0`; an adapter GUID on Windows). For messages only.
    pub name: String,
    pub ip: std::net::IpAddr,
    /// The length of the network prefix (24 for 192.168.1.20/24). 0 when the system gave none.
    pub prefix_len: u8,
    /// The interface is up.
    pub up: bool,
    pub loopback: bool,
    /// An IPv6 address the system marks temporary (privacy address) or deprecated: it changes or goes away on its own, so it is not
    /// an address to name in a certificate. Known on Linux (`/proc/net/if_inet6`) and Windows (suffix origin and lifetime); macOS does
    /// not say through `getifaddrs`, so it is `false` there.
    pub transient: bool,
    /// The interface's index (what an IPv6 link-local or multicast address needs as its scope: `if_nametoindex` on Linux and macOS,
    /// the adapter's IPv6 or IPv4 interface index on Windows). 0 when the system gave none.
    pub index: u32,
}

/// A UDP socket bound to `addr` that carries IPv6 only (`IPV6_V6ONLY` set before the bind), so it can share a port with an IPv4
/// socket on every system (Linux and macOS make an IPv6 socket dual-stack by default). For IPv6 discovery (ADR-0065, M7.5). `Unsupported`
/// where it is not built yet (Windows, for now).
pub fn bind_udp_v6only(addr: std::net::SocketAddrV6) -> io::Result<std::net::UdpSocket> {
    #[cfg(unix)]
    {
        unix::bind_udp_v6only(addr)
    }
    #[cfg(windows)]
    {
        windows::bind_udp_v6only(addr)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = addr;
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// Every unicast IPv4 and IPv6 address of this machine's network interfaces, up or down (std has no way to list them). The caller
/// decides which are worth using. An error means the system refused to list them (the caller must not guess). Linux and macOS:
/// `getifaddrs`; Windows: `GetAdaptersAddresses`.
pub fn interface_addresses() -> io::Result<Vec<InterfaceAddr>> {
    #[cfg(unix)]
    {
        unix::interface_addresses()
    }
    #[cfg(windows)]
    {
        windows::interface_addresses()
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "listing network interfaces is not supported on this system",
        ))
    }
}

/// A TCP listener on `127.0.0.1:port` (0 picks a free port) that no other socket, of this user or another, can bind beside while it
/// is open: `SO_EXCLUSIVEADDRUSE` on Windows (where a `SO_REUSEADDR` binder could otherwise share it), and on Linux and macOS a socket
/// without `SO_REUSEPORT` (checked, not assumed). For a fixed, predictable loopback port such as the panel's (threat model T27). It
/// does not keep the port while nothing is bound to it: that is the caller's to say.
pub fn bind_loopback_exclusive(port: u16) -> io::Result<std::net::TcpListener> {
    #[cfg(unix)]
    {
        unix::bind_loopback_exclusive(port)
    }
    #[cfg(windows)]
    {
        windows::bind_loopback_exclusive(port)
    }
    #[cfg(not(any(unix, windows)))]
    {
        std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
    }
}

/// Whether `url` may be handed to the system's opener: `http://` or `https://` (any case), a host, no `@` in the host part (no
/// credentials), at most 2048 bytes, and only the bytes of `url_byte_ok` (RFC 3986 characters minus `^ " ( ) ! < > |`, with `%` only before two hex digits). Platform-neutral
/// so it is tested everywhere.
pub fn is_openable_url(url: &str) -> bool {
    if url.is_empty() || url.len() > 2048 {
        return false;
    }
    if !url_bytes_ok(url) {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty() && !authority.contains('@') && !authority.starts_with(':')
}

/// The bytes an address may hold: the RFC 3986 unreserved and reserved characters, minus `% ^ " ( ) ! < > |` (`cmd.exe` and shells
/// act on those; `%` is allowed only as a percent-encoding (`%` and two hex digits, see `url_bytes_ok`); the Windows developer measured that `rundll32` leaves `%NAME%` literal, but a `%NAME%` shape is still refused as defence in depth; `&` is allowed: no shell and no `cmd.exe` reads the address, it is one argument to `rundll32` on Windows and `open` and `xdg-open` are exec'd directly, and links with a query string need it). Letters and digits, and `-._~:/?#[]@$'*+,;=&`.
/// Nothing else: no space, control character, backtick, brace, backslash or non-ASCII byte.
fn url_byte_ok(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~:/?#[]@$'*+,;=&".contains(&b)
}

/// Whether every byte of `url` is allowed: the bytes of `url_byte_ok`, and a `%` only as the start of a percent-encoding (`%` and two hex
/// digits). So `%20` passes, while `%NAME%`, `%1` and a lone `%` do not.
fn url_bytes_ok(url: &str) -> bool {
    let b = url.as_bytes();
    b.iter().enumerate().all(|(i, &c)| {
        if c == b'%' {
            b.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
                && b.get(i + 2).is_some_and(u8::is_ascii_hexdigit)
        } else {
            url_byte_ok(c)
        }
    })
}

/// Where `rundll32.exe` is: under `system_root` (the `SystemRoot` of the environment this process was started in) `\System32`, or
/// the default Windows folder when there is none; never found through `PATH`.
#[cfg_attr(not(windows), allow(dead_code))]
fn rundll32_path(system_root: Option<&str>) -> String {
    let root = system_root
        .map(|r| r.trim_end_matches(['\\', '/']))
        .filter(|r| !r.is_empty())
        .unwrap_or("C:\\Windows");
    format!("{root}\\System32\\rundll32.exe")
}

/// ADR-0196: whether this process has a graphical session for a local browser.
pub fn graphical_session() -> bool {
    #[cfg(target_os = "linux")]
    {
        ["DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .any(|key| std::env::var_os(key).is_some_and(|v| !v.is_empty()))
    }
    #[cfg(target_os = "macos")]
    {
        macos::graphical_session()
    }
    #[cfg(windows)]
    {
        windows::graphical_session()
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        false
    }
}

/// ADR-0196: the one BROWSER program and the command names intercepted on an agent's PATH.
/// Only this private directory goes first on PATH, never the node's whole bin directory.
pub struct BrowserLauncher {
    pub browser: PathBuf,
    pub shims: Option<PathBuf>,
    pub files: Vec<PathBuf>,
}

impl BrowserLauncher {
    /// The Windows copy accepts only an address, before parsing any CLI command or option.
    pub fn running() -> bool {
        cfg!(windows)
            && std::env::args_os().next().is_some_and(|arg| {
                std::path::Path::new(&arg)
                    .file_stem()
                    .is_some_and(|name| name.eq_ignore_ascii_case("agora-browser"))
            })
    }

    pub fn install(home: &std::path::Path, program: &std::path::Path) -> io::Result<Self> {
        let bin = home.join("bin");
        #[cfg(windows)]
        let was = windows::FileFacts::of(&bin.join("agora-browser.exe"));
        ensure_private_dir(&bin)?;
        let mut files = vec![program.to_path_buf()];
        #[cfg(windows)]
        let browser = {
            // An untrusted URL must never go through a command interpreter.
            let path = bin.join("agora-browser.exe");
            windows::place_browser_launcher(program, &path, was)?;
            files.push(path.clone());
            path
        };
        #[cfg(not(windows))]
        let mut write = |path: PathBuf, script: &str| -> io::Result<()> {
            if !is_launcher(&path, script) {
                write_private(&path, script.as_bytes())?;
                set_executable(&path, true)?;
            }
            files.push(path);
            Ok(())
        };
        #[cfg(not(windows))]
        let browser = {
            let program_name = program.to_str().ok_or(io::ErrorKind::InvalidInput)?;
            let path = bin.join("agora-browser");
            let exe = program_name.replace('\'', "'\\''");
            write(
                path.clone(),
                &format!("#!/bin/sh\nexec '{exe}' open-url \"$@\"\n"),
            )?;
            path
        };
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let shims = {
            let dir = bin.join("openers");
            ensure_private_dir(&dir)?;
            #[cfg(target_os = "linux")]
            let names = [
                "xdg-open",
                "sensible-browser",
                "x-www-browser",
                "www-browser",
            ];
            #[cfg(target_os = "macos")]
            let names = ["open"];
            let launcher = browser
                .to_str()
                .ok_or(io::ErrorKind::InvalidInput)?
                .replace('\'', "'\\''");
            let start = format!(
                r#"#!/bin/sh
if [ "$#" -eq 1 ]; then
    case "$1" in
        [Hh][Tt][Tt][Pp]://*|[Hh][Tt][Tt][Pp][Ss]://*) exec '{launcher}' "$1" ;;
    esac
fi
"#
            );
            #[cfg(target_os = "macos")]
            let fallback = "exec /usr/bin/open \"$@\"\n";
            #[cfg(target_os = "linux")]
            let fallback = r#"rest=$PATH:
while [ -n "$rest" ]; do
    dir=${rest%%:*}
    rest=${rest#*:}
    real=${dir:-.}/${0##*/}
    if [ -f "$real" ] && [ -x "$real" ] && ! [ "$real" -ef "$0" ]; then
        exec "$real" "$@"
    fi
done
exit 127
"#;
            let script = start + fallback;
            for name in names {
                write(dir.join(name), &script)?;
            }
            Some(dir)
        };
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let shims = None;
        Ok(Self {
            browser,
            shims,
            files,
        })
    }
}

/// Whether `path` already is the launcher `install` would write: a plain file (not a link) with exactly this script and mode. Then a
/// start leaves it, because each write waits for the disk twice (t-13860).
#[cfg(not(windows))]
fn is_launcher(path: &std::path::Path, script: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::symlink_metadata(path).is_ok_and(|m| {
        m.is_file() && m.permissions().mode() & 0o7777 == 0o700 && m.len() == script.len() as u64
    }) && std::fs::read(path).is_ok_and(|now| now == script.as_bytes())
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
#[test]
fn a_browser_launcher_is_written_again_only_when_it_differs() {
    use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
    let root = std::env::temp_dir().join(format!("browser-again-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let exe = root.join("agora");
    let install = || BrowserLauncher::install(&root, &exe).unwrap();
    let first = install();
    let opener = first.shims.unwrap().join("xdg-open");
    let good = std::fs::read(&opener).unwrap();
    // A write replaces the file, so the same inode is a file that was left alone.
    let inode = |p: &std::path::Path| std::fs::symlink_metadata(p).unwrap().ino();
    let (browser_was, opener_was) = (inode(&first.browser), inode(&opener));
    install();
    assert_eq!(
        inode(&first.browser),
        browser_was,
        "written again unchanged"
    );
    assert_eq!(inode(&opener), opener_was, "written again unchanged");
    let right = |what: &str| {
        let m = std::fs::symlink_metadata(&opener).unwrap();
        assert!(m.is_file(), "{what}: not a plain file");
        assert_eq!(m.permissions().mode() & 0o7777, 0o700, "{what}");
        assert_eq!(std::fs::read(&opener).unwrap(), good, "{what}");
    };
    // The same length, one byte changed.
    let mut other = good.clone();
    *other.last_mut().unwrap() = b' ';
    std::fs::write(&opener, &other).unwrap();
    install();
    right("another script");
    std::fs::set_permissions(&opener, std::fs::Permissions::from_mode(0o755)).unwrap();
    install();
    right("another mode");
    // A link to a file with the right script and mode is not the launcher.
    let aside = root.join("aside");
    std::fs::rename(&opener, &aside).unwrap();
    symlink(&aside, &opener).unwrap();
    install();
    right("a link");
    std::fs::remove_file(&opener).unwrap();
    install();
    right("missing");
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
#[test]
fn browser_launcher_only_routes_single_web_addresses_and_never_reenters_its_folder() {
    use std::{fs, process::Command};
    let root = std::env::temp_dir().join(format!("browser 'launch {}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let real = root.join("real");
    fs::create_dir_all(&real).unwrap();
    let exe = root.join("fake cli");
    fs::write(&exe, "#!/bin/sh\nprintf 'cli:%s\\n' \"$@\"\n").unwrap();
    set_executable(&exe, true).unwrap();
    let launcher = BrowserLauncher::install(&root, &exe).unwrap();
    let shims = launcher.shims.unwrap();
    let alias = root.join("also here");
    std::os::unix::fs::symlink(&shims, &alias).unwrap();
    let path = std::env::join_paths([&shims, &alias, &real]).unwrap();
    for name in [
        "xdg-open",
        "www-browser",
        "sensible-browser",
        "x-www-browser",
    ] {
        let other = real.join(name);
        fs::write(&other, "#!/bin/sh\nprintf 'real:%s\\n' \"$@\"\n").unwrap();
        set_executable(&other, true).unwrap();
        let run = |args: &[&str]| {
            let out = Command::new(shims.join(name))
                .args(args)
                .env("PATH", &path)
                .output()
                .unwrap();
            assert!(out.status.success());
            String::from_utf8(out.stdout).unwrap()
        };
        let url = "https://example.test/a?x=1&b=$HOME";
        assert_eq!(run(&[url]), format!("cli:open-url\ncli:{url}\n"));
        assert_eq!(
            run(&["http://example.test"]),
            "cli:open-url\ncli:http://example.test\n"
        );
        assert_eq!(run(&["file with spaces"]), "real:file with spaces\n");
        assert_eq!(run(&["mailto:a@b"]), "real:mailto:a@b\n");
        assert_eq!(
            run(&[url, "--other"]),
            format!("real:{url}\nreal:--other\n")
        );
    }
    fs::remove_dir_all(root).unwrap();
}

/// Opens `url` in the user's browser: `open` on macOS, `rundll32 url.dll,FileProtocolHandler` on Windows (the address is one argument
/// of a program, never read by `cmd.exe`), `xdg-open` elsewhere. A `url` that [`is_openable_url`] refuses is not passed to anything
/// (`InvalidInput`). An error means no browser could be asked (the caller then shows the address); a helper still running after a few
/// seconds counts as success.
pub fn open_url(url: &str) -> io::Result<()> {
    use std::process::{Command, Stdio};
    if !is_openable_url(url) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("open");
    #[cfg(windows)]
    let mut cmd = {
        let root = std::env::var("SystemRoot").ok();
        let mut c = Command::new(rundll32_path(root.as_deref()));
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let mut cmd = Command::new("xdg-open");
    let mut child = cmd
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other("no browser opened the address"))
            };
        }
        if std::time::Instant::now() > end {
            // Still working (some helpers wait for the browser): leave it be, and reap it from a thread.
            let _ = std::thread::Builder::new().spawn(move || {
                let _ = child.wait();
            });
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// An item of the app's own at the end of a window's system menu, after a separator (Windows: the menu of Alt+Space and of a
/// right-click on the title bar; t-3979, the desktop app's **Open in Safe Mode**). The system draws and runs that menu in the window's
/// process, so the item answers while the window's web content does not. `window` is the window's native handle (`HWND`), `command`
/// the item's `WM_SYSCOMMAND` id (see [`system_menu_command_ok`]), and `picked` runs on the window's thread when the item is chosen.
/// Call it once per window and command, on the window's thread. Other systems have no such menu: nothing is added. Whether it was added.
pub fn add_system_menu_item(
    window: *mut std::ffi::c_void,
    command: usize,
    label: &str,
    picked: Box<dyn Fn()>,
) -> bool {
    if !system_menu_command_ok(command) {
        return false;
    }
    #[cfg(windows)]
    {
        winmenu::add(window, command, label, picked)
    }
    #[cfg(not(windows))]
    {
        let _ = (window, label, picked);
        false
    }
}

/// One item of the app's own for a frame menu or the title bar's menu: its id (the `WM_SYSCOMMAND` id on Windows, the rename key on
/// Linux), its words, and what it runs.
pub type MenuItemSpec = (usize, String, Box<dyn Fn()>);

/// The app's own items at the end of a window's system menu, after one separator (Windows: the menu of Alt+Space and of a right-click
/// on the title bar; t-3979): the commands the Mac's Help menu holds, reachable where the system draws no menu bar. The system draws
/// and runs that menu in the window's process, so the items answer while the window's web content does not. Every command is checked
/// ([`system_menu_command_ok`]) before anything is added, so a refused command adds nothing; each `picked` runs on the window's
/// thread when its item is chosen. Call it once per window, on the window's thread. Other systems have no such menu: nothing is
/// added. Whether the items were added.
pub fn add_system_menu_group(window: *mut std::ffi::c_void, items: Vec<MenuItemSpec>) -> bool {
    #[cfg(windows)]
    {
        winmenu::add_group(window, items)
    }
    #[cfg(not(windows))]
    {
        let _ = (window, items);
        false
    }
}

/// A message the person must read before the app ends, in the system's own box (t-4394: the desktop app that could not open its
/// window). Windows: a modal box with an error icon, brought forward, shown until it is closed. Other systems: nothing (the caller writes
/// to standard error). Whether it was shown.
pub fn show_error_message(title: &str, text: &str) -> bool {
    #[cfg(windows)]
    {
        windows::error_message(title, text)
    }
    #[cfg(not(windows))]
    {
        let _ = (title, text);
        false
    }
}

/// The words of an item [`add_system_menu_item`] added, after the language changed. Other systems: nothing.
pub fn rename_system_menu_item(window: *mut std::ffi::c_void, command: usize, label: &str) {
    #[cfg(windows)]
    {
        winmenu::rename(window, command, label);
    }
    #[cfg(not(windows))]
    {
        let _ = (window, command, label);
    }
}

/// The app's own items in the menu at the start of the window's title bar (Linux: the GTK application's menu, which GTK shows there
/// where it draws the title bar itself, as under GNOME on Wayland; ADR-0048 Amendment E item 7, t-4131): the commands the Mac's Help
/// menu holds, reachable where the system draws no menu bar. They are drawn and run by the app's own process, so they answer while
/// the window's web content does not. Each item is its `id` (which [`rename_title_bar_menu_item`] renames by) with its `label` and
/// what it runs; `picked` runs on the GTK main thread when its item is chosen. Call it once per process, after the window is made:
/// where the window manager draws the frame, the in-window menu bar of the windows there now is turned off and nothing appears (a
/// window made later would show it). In a process without GTK 3 (a node, a test) and on other systems nothing is added. Whether the
/// items were added.
///
/// # Safety
/// Call it on the GTK main thread only: GTK and GObject are not thread-safe, and `picked` (not `Send`) is called on that thread.
pub unsafe fn add_title_bar_menu_items(items: Vec<MenuItemSpec>) -> bool {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: on the GTK main thread, the caller's contract.
        unsafe { gtkmenu::add(items) }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = items;
        false
    }
}

/// The words of the item [`add_title_bar_menu_items`] added with `id`, after the language changed. Otherwise nothing.
///
/// # Safety
/// Call it on the GTK main thread only, as [`add_title_bar_menu_items`].
pub unsafe fn rename_title_bar_menu_item(id: usize, label: &str) {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: on the GTK main thread, the caller's contract.
        unsafe { gtkmenu::rename(id, label) };
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (id, label);
    }
}

/// A command an app may give its own system-menu item: not 0, below the system's own (`0xF000` and up), with the low four bits clear,
/// as the system uses those itself.
pub const fn system_menu_command_ok(command: usize) -> bool {
    command != 0 && command < 0xF000 && command & 0xF == 0
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod open_url_tests {
    use super::{is_openable_url, open_url, rundll32_path};

    #[test]
    fn rundll32_is_found_under_the_system_root_never_through_the_path() {
        assert_eq!(
            rundll32_path(Some("D:\\WINNT")),
            "D:\\WINNT\\System32\\rundll32.exe"
        );
        assert_eq!(
            rundll32_path(Some("C:\\Windows\\")),
            "C:\\Windows\\System32\\rundll32.exe"
        );
        assert_eq!(rundll32_path(None), "C:\\Windows\\System32\\rundll32.exe");
        assert_eq!(
            rundll32_path(Some("")),
            "C:\\Windows\\System32\\rundll32.exe"
        );
    }

    #[test]
    fn only_plain_web_addresses_may_be_opened() {
        for ok in [
            "http://a.test",
            "https://a.test/x?y=1#z",
            "HTTPS://A.TEST/",
            "https://localhost:8443/#code=abc123",
            "http://127.0.0.1:8080/p",
            "https://a.test/?x=1&y=2&calc.exe",
            "https://a.test/a%20b%E2%80%93c",
        ] {
            assert!(is_openable_url(ok), "{ok}");
        }
        for bad in [
            "",
            "javascript:alert(1)",
            "javascript:a.test/x",
            "file:///etc/passwd",
            "ftp://a.test",
            "calc.exe",
            "https://",
            "https://user:pw@a.test/",
            "https://a.test/%GITHUB_TOKEN%",
            "https://a.test/%4",
            "https://a.test/%41%",
            "https://a.test/%zz",
            "https://a.test/^x",
            "https://a.test/\"x",
            "https://a.test/a(b)",
            "https://a.test/!x",
            "https://a.test/<x>",
            "https://a.test/a|b",
            "https://a.test/a b",
            "https://a.test/a\tb",
            "https://a.test/a\nb",
            "https://a.test/\u{e9}",
            "https://a.test/`x`",
            "https://a.test/{x}",
            "https://a.test/\\x",
            "https://a.test/\u{7f}",
        ] {
            assert!(!is_openable_url(bad), "{bad:?}");
        }
        assert!(!is_openable_url(&format!(
            "https://a.test/{}",
            "x".repeat(2048)
        )));
    }

    #[test]
    fn a_refused_address_is_never_handed_to_a_program() {
        let e = open_url("https://a.test/?x=%TOKEN%").unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput);
    }
}

#[cfg(test)]
mod path_within_tests {
    use super::windows_text_within as within;

    #[test]
    fn a_verbatim_and_a_plain_spelling_of_one_folder_are_the_same_folder() {
        // Either side verbatim (std::fs::canonicalize) and the other plain (canonicalize_plain): agent-224, 0.3.66.
        assert!(within(r"D:\a\node\x", r"\\?\D:\a\node"));
        assert!(within(r"\\?\D:\a\node\x", r"D:\a\node"));
        assert!(within(r"\\?\D:\a\node", r"D:\a\node"));
        assert!(within(
            r"\\server\share\node\x",
            r"\\?\UNC\server\share\node"
        ));
        assert!(within(
            r"\\?\UNC\server\share\node",
            r"\\server\share\node\"
        ));
    }

    #[test]
    fn names_compare_without_case_and_with_either_separator() {
        assert!(within(r"d:\A\Node\x", r"D:\a\node"));
        assert!(within("D:/a/node/x", r"D:\a\node"));
        assert!(within(r"D:\a\node\", r"d:\A\NODE"));
        assert!(within(r"D:\x", r"D:\"));
    }

    #[test]
    fn only_whole_parts_count_and_other_folders_stay_outside() {
        assert!(!within(r"D:\a\nodes", r"D:\a\node"));
        assert!(!within(r"D:\a", r"D:\a\node"));
        assert!(!within(r"E:\a\node", r"D:\a\node"));
        assert!(!within(r"\\?\GLOBALROOT\a\node", r"D:\a\node"));
        assert!(!within(r"D:\a\node", ""));
    }

    #[test]
    fn elsewhere_it_is_paths_own_starts_with() {
        if cfg!(windows) {
            return;
        }
        use std::path::Path;
        assert!(super::path_within(
            Path::new("/a/node/x"),
            Path::new("/a/node")
        ));
        assert!(!super::path_within(
            Path::new("/a/nodes"),
            Path::new("/a/node")
        ));
        assert!(!super::path_within(
            Path::new("/A/node"),
            Path::new("/a/node")
        ));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod detached_tests {
    #[test]
    fn a_live_process_keeps_its_start_time_and_an_ended_one_has_none() {
        let me = std::process::id();
        let first = super::process_start_time(me);
        assert!(first.is_some());
        assert_eq!(super::process_start_time(me), first);
        if !cfg!(any(unix, windows)) {
            return;
        }
        let exe = std::env::current_exe().unwrap();
        let mut child = std::process::Command::new(exe)
            .arg("--list")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        child.wait().unwrap();
        assert_eq!(super::process_start_time(pid), None);
        assert!(super::hostname().is_some_and(|h| !h.is_empty()));
    }
}

/// The process and all its descendants, parents before children. Processes that exit while the tree is
/// being walked are skipped. Each call reads the process table once ([`ProcessTable`]): to walk several trees in one round, read a
/// table once and ask it for each.
pub fn process_tree(root: u32) -> io::Result<Vec<ProcessInfo>> {
    ProcessTable::read()?.tree(root)
}

/// t-11228: one reading of the machine's process table, which walks any number of process trees ([`ProcessTable::tree`]).
///
/// Linux and Windows can only list a process's children by going through every process, so a tree walked one member at a time cost
/// a pass over the whole table per member: 273 ms for one agent of 20 processes and 3.4 s for ten, on a machine with 800 to 1,000
/// processes. A reading is one pass: one `/proc/<pid>/stat` per process on Linux, one process snapshot on Windows, one
/// process list and one parent read per process on macOS (t-11530: its one-call child list costs about 50 µs on a machine of 1,000
/// processes, so a walk member by member was quadratic there too).
///
/// A process that starts after the reading is not in it, so read a new one for each round.
pub struct ProcessTable {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    table: procinfo::Table,
}

impl ProcessTable {
    /// Reads the table now.
    pub fn read() -> io::Result<Self> {
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        {
            Ok(Self {
                table: procinfo::table()?,
            })
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
        {
            Err(unsupported())
        }
    }

    /// [`process_tree`] from this reading: `root` and all its descendants, parents before children. A process that has ended since
    /// the reading is skipped, and an ended `root` is an error. A parent and child relation is as old as the reading, so a caller that
    /// ends the processes it finds reads its table right before (agent-249's read: a pid reused within those milliseconds would name
    /// another program).
    pub fn tree(&self, root: u32) -> io::Result<Vec<ProcessInfo>> {
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        {
            walk_tree(root, process_name, |pid| self.table.children(pid))
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
        {
            let _ = root;
            Err(unsupported())
        }
    }
}

/// [`process_tree`] over any process table. Each process is visited once: on Windows a process keeps the id of a parent that ended,
/// and ids are reused, so a stale parent id can name one of the root's own descendants. The table then has a cycle, and a walk
/// without this check never ended (a Windows CI run hung in `a_child_is_found_under_its_parent_and_in_the_tree`; the node walks
/// the same tree on every tick).
fn walk_tree(
    root: u32,
    mut name_of: impl FnMut(u32) -> io::Result<String>,
    mut children_of: impl FnMut(u32) -> io::Result<Vec<u32>>,
) -> io::Result<Vec<ProcessInfo>> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::from([root]);
    let mut queue = std::collections::VecDeque::from([(root, 0u32)]);
    while let Some((pid, ppid)) = queue.pop_front() {
        let Ok(name) = name_of(pid) else {
            if pid == root {
                return Err(io::Error::new(io::ErrorKind::NotFound, "process not found"));
            }
            continue;
        };
        out.push(ProcessInfo { pid, ppid, name });
        if let Ok(kids) = children_of(pid) {
            queue.extend(
                kids.into_iter()
                    .filter(|k| seen.insert(*k))
                    .map(|k| (k, pid)),
            );
        }
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod walk_tree_tests {
    use super::*;

    #[test]
    fn a_cycle_in_the_process_table_is_walked_once() {
        // 10 → 11 → 12, and 12 is listed as the parent of 10 (a stale parent id reused by a descendant), and 12 of itself again
        // through 13 → 11.
        let table: &[(u32, &[u32])] = &[(10, &[11]), (11, &[12]), (12, &[10, 13]), (13, &[11])];
        let children = |pid: u32| {
            Ok(table
                .iter()
                .find(|(p, _)| *p == pid)
                .map_or(Vec::new(), |(_, k)| k.to_vec()))
        };
        let tree = walk_tree(10, |pid| Ok(format!("p{pid}")), children).unwrap();
        let pids: Vec<u32> = tree.iter().map(|p| p.pid).collect();
        assert_eq!(pids, [10, 11, 12, 13]);
        assert_eq!(tree[0].ppid, 0);
        assert_eq!(tree[3].ppid, 12);
    }

    #[test]
    fn a_child_that_ended_during_the_walk_is_skipped_and_a_missing_root_is_an_error() {
        let children = |pid: u32| Ok(if pid == 1 { vec![2, 3] } else { vec![] });
        let name = |pid: u32| {
            if pid == 2 {
                Err(io::Error::from(io::ErrorKind::NotFound))
            } else {
                Ok(String::from("x"))
            }
        };
        let pids: Vec<u32> = walk_tree(1, name, children)
            .unwrap()
            .iter()
            .map(|p| p.pid)
            .collect();
        assert_eq!(pids, [1, 3]);
        assert!(walk_tree(2, name, children).is_err());
    }
}

/// Start a process in a new PTY.
pub fn spawn(config: &PtyConfig) -> io::Result<Box<dyn Pty>> {
    spawn_checked(config, None)
}

/// [`spawn`] in the folder `folder` holds; `config.cwd` is not where it starts: when given it is the caller's spelling of that folder's
/// path (it may name it through a link), and on Linux confinement entries at or below either spelling are made from the held folder.
/// Refused ([`folder_moved`]) when, with everything else made for the start (the confinement too), the path no longer names that
/// folder. Unix: the process is moved into the held folder itself (`fchdir` on the open handle) before it runs, so a swap even after
/// that last check is not followed. Windows: it is started by the path, which the handle keeps from being renamed or removed.
pub fn spawn_in(config: &PtyConfig, folder: &HeldFolder) -> io::Result<Box<dyn Pty>> {
    spawn_checked(config, Some(folder))
}

/// ADR-0160: the agora binary's first argument that makes it the start step (`agora start-step`), never typed by a person.
pub const START_STEP_ARG: &str = "start-step";

/// True where a terminal start can go through the start step instead of a fork of the starting process (Linux).
pub const START_STEP_SUPPORTED: bool = cfg!(target_os = "linux");

/// The exit code of [`start_step`] where there is no start step (every OS but Linux): nothing is read and nothing runs.
pub const START_STEP_UNSUPPORTED: u8 = 125;

/// ADR-0160: `agora start-step`. The agora binary calls it first thing in `main`, before anything reads or changes its environment,
/// when its first argument is [`START_STEP_ARG`]. On Linux it reads a node's plan and descriptors from its standard input, applies
/// the terminal agent's steps (held folder, namespaces, session and controlling terminal, limits, Landlock) and becomes the agent;
/// it returns only when it refused the plan or a step failed (after telling the node), with an exit code of its own. Elsewhere it
/// refuses at once ([`START_STEP_UNSUPPORTED`]): macOS and Windows confine without it. It prints nothing.
pub fn start_step() -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    {
        std::process::ExitCode::from(linuxstep::run())
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::process::ExitCode::from(START_STEP_UNSUPPORTED)
    }
}

/// Ask the allocator to return unused pages after a quiet spell, where supported.
pub fn release_idle_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    linux::release_idle_memory();
}

/// t-13471: raises this process's soft limit on open files to its hard one, at most 10,240, and answers the limit it was given and
/// the one it has now; `None` where there is no such limit (Windows). The node, the holder, the hub and its standby call it once, first thing: a
/// login gives 1,024 on Linux and may give 256 on macOS, and a node needs about ten for each agent and three for its connection.
///
/// Agents, adapters, checks, jobs, the holder and what else is started detached get the limit back that this process was given. What
/// this process runs for itself and waits for (Git, `gh`, `curl`, `systemctl`, a version check) keeps the raised one: giving it back
/// would fork this process for each, where std starts them without.
pub fn raise_open_files() -> io::Result<Option<(u64, u64)>> {
    #[cfg(unix)]
    {
        unix::raise_open_files().map(Some)
    }
    #[cfg(not(unix))]
    {
        Ok(None)
    }
}

/// This process's soft limit on open files; `None` where there is no such limit (Windows).
pub fn open_files_limit() -> Option<u64> {
    #[cfg(unix)]
    {
        unix::open_files_limit()
    }
    #[cfg(not(unix))]
    {
        None
    }
}

/// How many files the process `pid` has open and its soft limit on them. `None` where another process's limit cannot be read (every
/// system but Linux), or for a process that is gone or not this user's.
pub fn open_files_of(pid: u32) -> Option<(u64, u64)> {
    #[cfg(target_os = "linux")]
    {
        linux::open_files_of(pid)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        None
    }
}

/// After a failed start, the length of an existing directory and the Windows path limit (including the terminator).
/// Never used to reject a path before trying it.
pub fn start_path_limit(dir: &std::path::Path, e: &io::Error) -> Option<(i64, i64)> {
    #[cfg(windows)]
    {
        windows::start_path_limit(dir, e)
    }
    #[cfg(not(windows))]
    {
        let _ = (dir, e);
        None
    }
}

/// Whether `e` says that this process, or the whole machine, has no room for one more open file. Never on Windows.
pub fn out_of_open_files(e: &io::Error) -> bool {
    #[cfg(unix)]
    {
        unix::out_of_open_files(e)
    }
    #[cfg(not(unix))]
    {
        let _ = e;
        false
    }
}

/// The inner error of a start that failed because the machine has no terminal left to give ([`out_of_terminals`]), with what the system
/// said.
#[derive(Debug)]
pub struct NoTerminalLeft(pub io::Error);

impl std::fmt::Display for NoTerminalLeft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no terminal left on this machine: {}", self.0)
    }
}

impl std::error::Error for NoTerminalLeft {}

/// t-14133: whether a start ([`spawn`], [`spawn_in`]) failed because the machine has no terminal left to give: macOS allows 511 and
/// Linux 4,096 for every program together. `false` for every other failure, and always on Windows: a ConPTY has no such limit.
pub fn out_of_terminals(e: &io::Error) -> bool {
    e.get_ref()
        .is_some_and(|inner| inner.is::<NoTerminalLeft>())
}

/// How many terminals this machine gives to all its programs together; `None` where there is no such limit (Windows) or it cannot be
/// read.
pub fn terminals_limit() -> Option<u64> {
    #[cfg(unix)]
    {
        unix::terminals_limit()
    }
    #[cfg(not(unix))]
    {
        None
    }
}

/// Whether `n` more files can be open at once right now: asked after something failed that does not say why. It tries, and closes them.
pub fn room_for_open_files(n: usize) -> bool {
    #[cfg(unix)]
    {
        let mut held = Vec::with_capacity(n);
        for _ in 0..n {
            match std::fs::File::open("/dev/null") {
                Ok(f) => held.push(f),
                Err(e) => return !out_of_open_files(&e),
            }
        }
        true
    }
    #[cfg(not(unix))]
    {
        let _ = n;
        true
    }
}

/// ADR-0160: from now on this process starts its terminal agents ([`spawn`], [`spawn_in`]) through the start step, its own image
/// run as `agora start-step` with `posix_spawn`, never by a fork of itself. The agora binary's node calls it once, before it starts
/// anything; never the holder (it keeps its fork: small, and it outlives the node's updates) and never a process that is not the agora
/// binary (a test's own image has no start step). A refused or silent step is a failed start, never a fork instead: with the node's
/// own image it would be a bug to see, not to hide. Does nothing off Linux.
pub fn start_terminals_through_step() {
    #[cfg(unix)]
    unix::use_start_step();
}

/// A program started on pipes of its own (an adapter, a flow check): its standard input and output are pipes to this process, its
/// standard error is this process's (or a pipe, `pipe_stderr`), and it gets exactly `env` (nothing of this process's environment is
/// inherited).
#[derive(Debug, Clone)]
pub struct PipedStart {
    pub program: PathBuf,
    pub args: Vec<std::ffi::OsString>,
    pub env: Vec<(std::ffi::OsString, std::ffi::OsString)>,
    pub cwd: Option<PathBuf>,
    /// Confined as [`confine_command`] does (and refused as it refuses where this machine cannot confine), plus the Git file the
    /// confinement grants read access to, in the program's environment ([`git_config_env`]).
    pub sandbox: Option<Sandbox>,
    /// ADR-0162 (b): as [`PtyConfig::pass`].
    pub pass: Option<PassedFd>,
    /// t-10811: its standard error is a pipe too ([`std::process::Child::stderr`] is set).
    pub pipe_stderr: bool,
    /// t-10811: ends with this process as [`end_with_parent`] makes it (a flow check, t-10418). On Linux through the start step the
    /// step binds it, so this process forks nothing for it. Refused for a start the holder runs ([`start_piped_through_holder`]):
    /// the holder outlives this process.
    pub end_with_parent: bool,
    /// ADR-0197 (a job, t-11275): the program runs at the lowest CPU priority (nice 19) and in the idle I/O class, which all it starts
    /// inherits; on Linux, by either start path; on macOS, nice 19 and the throttled disk policy, on the fork path (the only one
    /// there); on Windows, `BELOW_NORMAL_PRIORITY_CLASS` held by its job object (no process in the tree can raise it) and the very
    /// low memory and I/O priorities, which what it starts inherits ([`start_piped_tree`] only, t-11956).
    pub background: bool,
    /// ADR-0197 Amendment A (a confined job on Linux, t-12772): the scope it gets before anything of it runs ([`confined_job_scope`]).
    pub scope: Option<JobScope>,
    /// ADR-0197 (a job, t-11956): on Windows, the job object's cap on the committed memory of the whole tree, in force from the first
    /// instruction ([`start_piped_tree`] only); read back with [`ChildTree::memory_cap`], and an end at it told by
    /// [`ChildTree::ended_by_memory`]. `None` is no cap. Ignored on Linux and macOS, where the cap is [`in_job_scope`]'s (or none).
    pub memory_max: Option<u64>,
}

/// ADR-0197 (t-11956): whether [`PipedStart::memory_max`] caps a [`start_piped_tree`] here (Windows, through the tree's job object). Where
/// it is false, a job's cap is a scope's ([`in_job_scope`]) or there is none.
pub const TREE_CAPS_MEMORY: bool = cfg!(windows);

/// ADR-0197 section 2 (t-12690): whether a job's runner has to watch its memory here ([`tree_memory_bytes`]) and end it over its limit,
/// because the system offers neither a scope nor a job object to hold it (macOS).
pub const TREE_MEMORY_WATCHED: bool = cfg!(target_os = "macos");

/// Starts `s` with its standard input and output piped ([`std::process::Child::stdin`] and `stdout` are set), keeping only its
/// standard streams (every other descriptor of this process is closed at its `exec`), with no console window on Windows. On Linux,
/// once [`start_terminals_through_step`] was called, it goes through the start step as a terminal start does (ADR-0160 step 4): the
/// node forks nothing, and the returned child is the step become the program.
pub fn start_piped(s: &PipedStart) -> io::Result<std::process::Child> {
    #[cfg(unix)]
    {
        unix::start_piped(s, unix::own_step())
    }
    #[cfg(not(unix))]
    {
        piped_command(s)?.spawn()
    }
}

/// [`start_piped`] with what the child starts kept with it: on Windows the child is in a kill-on-close job from its first
/// instruction (it starts suspended and is resumed once assigned), so [`try_wait_tree`] and [`kill_tree`] end everything it started,
/// wherever its parent is by then (t-5326). Unix: [`start_piped`] as it is (its steps make the child lead a process group of its own),
/// with an empty [`ChildTree`].
pub fn start_piped_tree(s: &PipedStart) -> io::Result<(std::process::Child, ChildTree)> {
    #[cfg(unix)]
    {
        Ok((start_piped(s)?, ChildTree {}))
    }
    #[cfg(not(unix))]
    {
        let limits = winjob::JobLimits {
            background: s.background,
            memory_max: s.memory_max,
        };
        let (child, job, memory) = windows::spawn_bounded_child(&mut piped_command(s)?, limits)?;
        Ok((child, ChildTree { job, memory }))
    }
}

/// ADR-0160 Amendment A (t-6584 step 6): a confined piped start that asked the holder first.
pub enum PipedConfinedStart {
    /// The holder runs the program: its process id. The holder keeps the program's ends of its pipes; the node checks it
    /// ([`confined_as_planned`]), keeps it and reads it through the holder.
    Held { pid: u32 },
    /// The holder could not (`NotHere`): the node started it itself, as [`start_piped_tree`] does.
    Here(std::process::Child, ChildTree),
}

/// ADR-0160 Amendment A (t-6584 step 6): [`start_piped_tree`] of a confined program through the start step, asking `ask` (the node's
/// holder link) to run the step first; see [`PipedConfinedStart`]. `Unsupported`, with nothing started and `ask` never called, where
/// the node does not start through the step (not Linux, or the node never chose it) or `s` is not confined: the caller starts it as
/// before.
pub fn start_piped_through_holder(
    s: &PipedStart,
    ask: &mut dyn FnMut(&[&TerminalHandle]) -> io::Result<HeldSpawn>,
) -> io::Result<PipedConfinedStart> {
    #[cfg(target_os = "linux")]
    {
        let step = unix::own_step().ok_or_else(|| io::Error::from(io::ErrorKind::Unsupported))?;
        start_piped_through_holder_with_step(s, step, ask)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (s, ask);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// [`start_piped_through_holder`] with the step's program given (the tests of the agora crate run as another program than agora).
/// `Unsupported` where [`START_STEP_SUPPORTED`] is false or `s` is not confined.
#[doc(hidden)]
pub fn start_piped_through_holder_with_step(
    s: &PipedStart,
    step: &std::path::Path,
    ask: &mut dyn FnMut(&[&TerminalHandle]) -> io::Result<HeldSpawn>,
) -> io::Result<PipedConfinedStart> {
    #[cfg(target_os = "linux")]
    {
        if s.sandbox.is_none() {
            return Err(io::Error::from(io::ErrorKind::Unsupported));
        }
        // A confined adapter never goes through a macOS holder (ADR-0160 Amendment A): this ask takes no plan.
        let mut plain = |beside: &[&TerminalHandle], _: Option<&HeldStartPlan>| ask(beside);
        Ok(match unix::start_piped_held(s, step, &mut plain)? {
            unix::Started::Held(pid) => PipedConfinedStart::Held { pid },
            unix::Started::Child(child) => PipedConfinedStart::Here(child, ChildTree {}),
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (s, step, ask);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// What one flow check started that may outlive its process group. The caller still uses `try_wait_tree` and `kill_tree` for the
/// process group or Windows job. Linux: all that is in the scope of its own the check was started in ([`flow_check_scope`]); without
/// one, as on macOS, the descendants seen while they could be told for the check's.
pub struct CheckChildren {
    #[cfg(target_os = "linux")]
    inner: linux::CheckChildren,
    #[cfg(target_os = "macos")]
    inner: macos::CheckChildren,
}

impl CheckChildren {
    /// Start tracking while the check is still our unreaped child.
    pub fn new(_child: &std::process::Child) -> Self {
        Self {
            #[cfg(target_os = "linux")]
            inner: linux::CheckChildren::new(_child.id()),
            #[cfg(target_os = "macos")]
            inner: macos::CheckChildren::new(_child.id()),
        }
    }

    /// Read the check and its known descendants, including any that outlived it. Reads nothing where its scope holds them.
    pub fn observe(&mut self) {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.inner.observe();
    }

    /// Finish the descendants identified while the check was running, or all that is left in its scope.
    pub fn end(self) {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.inner.end();
    }
}

/// t-15710: the scope a flow check started now runs in, for [`PipedStart::scope`], with no cap: what the check starts stays in it whatever
/// session or parent it gets, so [`CheckChildren::end`] finds it. Named as this process's jobs are, so what a node that was killed left in
/// one is ended at the next node's start ([`end_orphan_job_scopes`]). `None` where [`confined_job_scopes`] says no.
pub fn flow_check_scope() -> Option<JobScope> {
    static CHECKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if !confined_job_scopes() {
        return None;
    }
    let n = CHECKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    confined_job_scope(&format!("flow-check-{n}-{}", std::process::id()), None)
}

/// [`try_wait_group`] for a child of [`start_piped_tree`]: once it has ended, what is left of its tree is ended too (Windows: the
/// job; Unix: its process group, before it is collected).
pub fn try_wait_tree(
    child: &mut std::process::Child,
    tree: &ChildTree,
) -> io::Result<Option<std::process::ExitStatus>> {
    let status = try_wait_group(child)?;
    if status.is_some() {
        tree.end();
    }
    Ok(status)
}

/// [`kill_process_tree`] for a child of [`start_piped_tree`]: ends its whole tree (Windows: the job, then the child) and reaps it.
pub fn kill_tree(child: &mut std::process::Child, tree: &ChildTree) {
    tree.end();
    kill_process_tree(child);
}

/// The command [`start_piped`] runs on Windows.
#[cfg(not(unix))]
fn piped_command(s: &PipedStart) -> io::Result<std::process::Command> {
    // ADR-0162 (b): none passed on Windows (t-4728), as in `check_start`.
    if s.pass.is_some() {
        return Err(PassRefused::Unsupported.into());
    }
    let mut cmd = std::process::Command::new(&s.program);
    cmd.args(&s.args);
    let git_config = s
        .sandbox
        .as_ref()
        .map(|sb| confine_command(&mut cmd, sb))
        .transpose()?
        .flatten();
    no_console_window(&mut cmd);
    keep_only_standard_streams(&mut cmd);
    // `end_with_parent` does nothing here: on Windows the job [`start_piped_tree`] puts it in ends it.
    cmd.stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(if s.pipe_stderr {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::inherit()
        })
        .env_clear()
        .envs(s.env.iter().map(|(k, v)| (k, v)));
    if let Some(file) = git_config {
        cmd.envs(git_config_env(&file));
    }
    if let Some(dir) = &s.cwd {
        cmd.current_dir(dir);
    }
    Ok(cmd)
}

/// [`start_piped`] through the start step `step` (the agora binary), for the tests of the agora crate. `Unsupported` where
/// [`START_STEP_SUPPORTED`] is false.
#[doc(hidden)]
pub fn start_piped_through_step(
    s: &PipedStart,
    step: &std::path::Path,
) -> io::Result<std::process::Child> {
    if !START_STEP_SUPPORTED {
        return Err(io::Error::from(io::ErrorKind::Unsupported));
    }
    #[cfg(unix)]
    {
        unix::start_piped(s, Some(step))
    }
    #[cfg(not(unix))]
    {
        let _ = (s, step);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// [`start_piped`] by the fork path, whatever this process chose: what the start step is compared with in the tests.
#[doc(hidden)]
pub fn start_piped_forked(s: &PipedStart) -> io::Result<std::process::Child> {
    #[cfg(unix)]
    {
        unix::start_piped(s, None)
    }
    #[cfg(not(unix))]
    {
        start_piped(s)
    }
}

/// [`spawn`] / [`spawn_in`] through the start step `step` (the agora binary), for the tests of the agora crate: what a node's own
/// terminal starts do once it uses the step (ADR-0160). `Unsupported` where [`START_STEP_SUPPORTED`] is false.
#[doc(hidden)]
pub fn spawn_through_step(
    config: &PtyConfig,
    folder: Option<&HeldFolder>,
    step: &std::path::Path,
) -> io::Result<Box<dyn Pty>> {
    if !START_STEP_SUPPORTED {
        return Err(io::Error::from(io::ErrorKind::Unsupported));
    }
    check_start(config)?;
    #[cfg(unix)]
    {
        unix::spawn_via(config, folder, Some(step))
    }
    #[cfg(not(unix))]
    {
        let _ = (folder, step);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

fn check_start(config: &PtyConfig) -> io::Result<()> {
    if config.argv.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "argv is empty"));
    }
    // ADR-0162 (b): no descriptor is passed on Windows (t-4728: a confined agent cannot open the others to read their environment);
    // `pass_bytes` makes none there, and a start never drops one it was given.
    if cfg!(not(unix)) && config.pass.is_some() {
        return Err(PassRefused::Unsupported.into());
    }
    if config.sandbox.as_ref().is_some_and(|sb| !enforceable(sb)) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this machine cannot confine a process",
        ));
    }
    Ok(())
}

fn spawn_checked(config: &PtyConfig, folder: Option<&HeldFolder>) -> io::Result<Box<dyn Pty>> {
    check_start(config)?;
    #[cfg(unix)]
    {
        unix::spawn_in(config, folder)
    }
    #[cfg(windows)]
    {
        match folder {
            Some(f) => {
                let mut config = config.clone();
                config.cwd = Some(f.path.clone());
                if !f.in_place() {
                    return Err(io::Error::new(io::ErrorKind::InvalidInput, FolderMoved));
                }
                conpty::spawn(&config)
            }
            None => conpty::spawn(config),
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)] // expect is allowed in tests
mod list_dir_tests {
    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new() -> Self {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT: AtomicU64 = AtomicU64::new(0);
            loop {
                let path = std::env::temp_dir().join(format!(
                    "agora-visitdir-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                match std::fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("create fixture: {e}"),
                }
            }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn listing_keeps_the_open_folder_after_its_path_is_replaced() {
        let folder = Folder::new();
        let original = folder.0.join("original");
        let moved = folder.0.join("moved");
        let outside = folder.0.join("outside");
        std::fs::create_dir(&original).expect("original");
        std::fs::create_dir(&outside).expect("outside");
        std::fs::write(original.join("own.txt"), "own").expect("own file");
        std::fs::write(outside.join("outside.txt"), "outside").expect("outside file");
        let handle = super::open_dir(&original).expect("open original");
        std::fs::rename(&original, &moved).expect("move original");
        #[cfg(windows)]
        {
            // Junctions need no symbolic-link privilege: this coverage must run on an ordinary Windows CI account.
            let result = std::process::Command::new("cmd.exe")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(&original)
                .arg(&outside)
                .output()
                .expect("junction command");
            assert!(result.status.success(), "{result:?}");
        }
        #[cfg(not(windows))]
        super::symlink(&outside, &original).expect("replace path");
        let items = super::list_dir(&handle).expect("held directory");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "own.txt");
        let replaced = super::open_dir(&original).expect("replacement directory");
        let items = super::list_dir(&replaced).expect("replacement listing");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "outside.txt");
    }

    #[test]
    fn visiting_a_folder_reads_metadata_lazily_and_stops_early() {
        use std::ops::ControlFlow;
        let folder = Folder::new();
        let names = ["a", "b", "c"];
        for name in names {
            std::fs::write(folder.0.join(name), "x").expect("file");
        }
        let handle = super::open_dir(&folder.0).expect("open");
        let mut visited = 0;
        super::visit_dir(&handle, |item| {
            if visited == 0 {
                assert_eq!(item.len, 1);
                // Directory order is irrelevant: change every other file after the first callback.
                // An eager Vec would already contain stale metadata for those entries.
                for name in names {
                    if item.name != name {
                        std::fs::write(folder.0.join(name), "changed").expect("update");
                    }
                }
            } else {
                assert_eq!(
                    item.len, 7,
                    "later metadata was read before the first callback"
                );
            }
            visited += 1;
            ControlFlow::Continue(())
        })
        .expect("visit");
        assert_eq!(visited, names.len());

        let mut stopped = 0;
        super::visit_dir(&handle, |_| {
            stopped += 1;
            ControlFlow::Break(())
        })
        .expect("stop");
        assert_eq!(stopped, 1);
        // Early return closes only the enumeration's duplicate; the caller can list the handle again.
        assert_eq!(
            super::list_dir(&handle).expect("list after stop").len(),
            names.len()
        );
    }

    #[test]
    fn a_folder_lists_through_its_handle_without_following_links() {
        let d = std::env::temp_dir().join(format!("agora-listdir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).expect("dir");
        std::fs::write(d.join("f.txt"), "abc").expect("file");
        let linked = super::symlink(&d.join("sub"), &d.join("link")).is_ok();
        let handle = super::open_dir(&d).expect("open");
        let mut items = super::list_dir(&handle).expect("list");
        items.sort_by(|a, b| a.name.cmp(&b.name));
        let names: Vec<_> = items
            .iter()
            .map(|i| i.name.to_string_lossy().into_owned())
            .collect();
        let mut want = vec!["f.txt", "sub"];
        if linked {
            want.insert(1, "link");
        }
        assert_eq!(names, want);
        let get = |n: &str| items.iter().find(|i| i.name == n).expect("item");
        assert!(get("sub").is_dir && !get("f.txt").is_dir);
        assert_eq!(get("f.txt").len, 3);
        if linked {
            assert!(!get("link").is_dir, "a link to a folder is not a folder");
        }
        // Listing twice through the same handle gives the same entries.
        assert_eq!(super::list_dir(&handle).expect("again").len(), items.len());
        // A file is not a folder.
        assert!(super::open_dir(&d.join("f.txt")).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)] // expect is allowed in tests
mod opened_path_tests {
    #[test]
    fn an_open_file_reports_where_it_really_is_even_through_a_link() {
        let d = std::env::temp_dir().join(format!("agora-opened-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("real")).expect("dir");
        std::fs::write(d.join("real/f.txt"), "x").expect("file");
        let real = std::fs::canonicalize(d.join("real/f.txt")).expect("canonical");
        let direct = std::fs::File::open(d.join("real/f.txt")).expect("open");
        assert_eq!(super::opened_path(&direct).expect("path"), real);
        if super::symlink(&d.join("real"), &d.join("link")).is_ok() {
            let through = std::fs::File::open(d.join("link/f.txt")).expect("open");
            assert_eq!(super::opened_path(&through).expect("path"), real);
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod procinfo_tests {
    use super::*;

    /// F518960: it goes on with `Instant` while the machine is awake (that it counts sleep is the systems' word: no test sleeps a machine).
    #[test]
    fn the_clock_that_counts_sleep_goes_on() {
        let (a, at) = (
            crate::sleep_counting_ms().unwrap(),
            std::time::Instant::now(),
        );
        std::thread::sleep(std::time::Duration::from_millis(60));
        let (b, passed) = (
            crate::sleep_counting_ms().unwrap(),
            at.elapsed().as_millis(),
        );
        // A tick of 16 ms on Windows.
        assert!(
            b - a >= 40 && u128::from(b - a) <= passed + 1_000,
            "{a} {b} {passed}"
        );
    }

    #[test]
    fn own_process_stats_are_plausible_and_cpu_time_grows() {
        let a = process_stats(std::process::id()).expect("stats");
        assert!(a.rss_bytes > 100_000, "{a:?}");
        // Burn a little CPU; cpu_seconds must not go backwards (and normally goes up).
        let mut x = 0u64;
        let t = std::time::Instant::now();
        while t.elapsed() < Duration::from_millis(300) {
            x = x.wrapping_mul(31).wrapping_add(1);
        }
        std::hint::black_box(x);
        let b = process_stats(std::process::id()).expect("stats");
        assert!(b.cpu_seconds >= a.cpu_seconds, "{a:?} {b:?}");
        assert!(process_stats(u32::MAX - 1).is_err());
    }
    use std::time::{Duration, Instant};

    fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            if f() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("timed out waiting for {what}");
    }

    #[test]
    fn reports_cwd_foreground_and_tree() {
        let mut p = spawn(&PtyConfig::new(vec!["sh".into()])).expect("spawn");
        p.write_input(b"cd / && sleep 30\n").expect("write");
        let shell = p.pid();

        wait_until("sleep in the foreground", || {
            p.foreground_pid()
                .ok()
                .and_then(|pid| process_name(pid).ok())
                .is_some_and(|n| n == "sleep")
        });
        let fg = p.foreground_pid().expect("fg");
        assert_ne!(fg, shell);
        assert_eq!(process_cwd(fg).expect("cwd"), PathBuf::from("/"));

        let tree = process_tree(shell).expect("tree");
        assert_eq!(tree[0].pid, shell);
        assert!(tree
            .iter()
            .any(|i| i.pid == fg && i.name == "sleep" && i.ppid == shell));

        // t-11228: one reading walks several trees: the shell's, and this test's own, which holds the shell and its `sleep`.
        let table = ProcessTable::read().expect("table");
        let own = table.tree(std::process::id()).expect("own tree");
        assert_eq!(own[0].pid, std::process::id());
        assert!(own.iter().any(|i| i.pid == shell));
        assert!(own.iter().any(|i| i.pid == fg && i.ppid == shell));
        let again = table.tree(shell).expect("shell's tree");
        assert!(again.iter().any(|i| i.pid == fg && i.ppid == shell));
        assert!(table.tree(u32::MAX - 1).is_err());

        p.kill().expect("kill");
        p.wait().expect("wait");
    }

    #[test]
    fn missing_process_is_an_error() {
        assert!(process_name(u32::MAX - 1).is_err());
        assert!(process_tree(u32::MAX - 1).is_err());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod secret_tests {
    use super::secret_from;
    use std::io::ErrorKind;

    fn read(bytes: &[u8]) -> std::io::Result<String> {
        secret_from(&mut &bytes[..])
    }

    #[test]
    fn a_secret_line_is_edited_here_and_ctrl_c_stops_it() {
        assert_eq!(read(b"open sesame\r").unwrap(), "open sesame");
        assert_eq!(read(b"abx\x7fc\n").unwrap(), "abc");
        assert_eq!(read("güz\u{e7}\x7f\x7fel\r".as_bytes()).unwrap(), "güel");
        assert_eq!(read(b"junk\x15ok\r").unwrap(), "ok");
        assert_eq!(read(b"a\x1bb\r").unwrap(), "ab");
        assert_eq!(
            read(b"secr\x03et\r").unwrap_err().kind(),
            ErrorKind::Interrupted
        );
        assert_eq!(read(b"\x04").unwrap_err().kind(), ErrorKind::UnexpectedEof);
        assert_eq!(read(b"").unwrap_err().kind(), ErrorKind::UnexpectedEof);
        assert_eq!(read(b"\xff\r").unwrap_err().kind(), ErrorKind::InvalidData);
    }

    use super::{confirmation_from, Confirmation};
    use std::time::{Duration, Instant};

    /// A terminal that gives `keys` one wait after another (`None` is a wait in which no key came), then no more keys.
    fn answer(
        keys: Vec<Option<&'static [u8]>>,
        min_wait: Duration,
        stop_after: Option<usize>,
    ) -> (std::io::Result<Confirmation>, usize) {
        let mut keys = keys.into_iter();
        let mut key = move |_: Duration| -> std::io::Result<Option<Vec<u8>>> {
            Ok(keys.next().flatten().map(<[u8]>::to_vec))
        };
        let mut asked = 0;
        let mut stop = || {
            asked += 1;
            stop_after.is_some_and(|n| asked > n)
        };
        let got = confirmation_from(&mut key, Instant::now(), min_wait, &mut stop);
        (got, asked)
    }

    /// #942: the owner's question at `agora pair open` ends when it was answered in a window, before or while a line is typed; what
    /// was typed then counts for nothing. Otherwise the rules of `read_confirmation` hold.
    #[test]
    fn a_confirmation_ends_when_the_caller_says_it_was_answered_elsewhere() {
        let z = Duration::ZERO;
        // A line, with waits in which nothing came; the caller is asked before every wait.
        let (got, asked) = answer(vec![None, Some(b"y"), None, Some(b"\r")], z, None);
        assert_eq!(got.unwrap(), Confirmation::Line("y".into()));
        assert_eq!(asked, 4);
        // Several keys in one read.
        let (got, _) = answer(vec![Some(b"yes\rmore")], z, None);
        assert_eq!(got.unwrap(), Confirmation::Line("yes".into()));
        // Answered elsewhere before any key, and in the middle of a line.
        let (got, asked) = answer(vec![None, None, Some(b"y\r")], z, Some(2));
        assert_eq!(got.unwrap(), Confirmation::Stopped);
        assert_eq!(asked, 3);
        let (got, _) = answer(vec![Some(b"y"), None, Some(b"\r")], z, Some(2));
        assert_eq!(got.unwrap(), Confirmation::Stopped);
        // A first key before the minimum wait is not an answer, and nothing more is read.
        let (got, asked) = answer(vec![Some(b"y\r")], Duration::from_secs(3600), None);
        assert_eq!(got.unwrap(), Confirmation::TooSoon);
        assert_eq!(asked, 1);
        // The end of input and Ctrl-C are not answers, and a line stops at 256 bytes.
        let (got, _) = answer(vec![Some(b"")], z, None);
        assert_eq!(got.unwrap_err().kind(), ErrorKind::UnexpectedEof);
        let (got, _) = answer(vec![Some(b"y\x03\r")], z, None);
        assert_eq!(got.unwrap_err().kind(), ErrorKind::Interrupted);
        let long: &'static [u8] = Box::leak(vec![b'y'; 300].into_boxed_slice());
        let (got, _) = answer(vec![Some(long), Some(b"\r")], z, None);
        assert_eq!(got.unwrap(), Confirmation::Line("y".repeat(256)));
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod process_group_tests {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// The state letters `ps` gives for a process, empty when there is none.
    fn state(pid: &str) -> String {
        let out = Command::new("ps")
            .args(["-o", "stat=", "-p", pid])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn dead(pid: &str) -> bool {
        let end = Instant::now() + Duration::from_secs(3);
        loop {
            let s = state(pid);
            if s.is_empty() || s.starts_with('Z') {
                return true;
            }
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn the_child_leads_a_group_of_its_own_and_killing_it_ends_what_it_started() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "sleep 60 & echo $!; wait"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        super::own_process_group(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let mut out = child.stdout.take().unwrap();
        let mut pid = String::new();
        let mut b = [0u8; 1];
        while out.read(&mut b).unwrap() == 1 && b[0] != b'\n' {
            pid.push(b[0] as char);
        }
        assert!(!dead_now(&pid), "the background process runs");
        // The child is the leader of its own group (not ours).
        let group = Command::new("ps")
            .args(["-o", "pgid=", "-p", &child.id().to_string()])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&group.stdout).trim(),
            child.id().to_string()
        );
        super::kill_process_tree(&mut child);
        assert!(dead(&pid), "the process the child started is ended with it");
        assert!(child.try_wait().unwrap().is_some(), "the child is reaped");
    }

    /// t-582: once the child was collected (a plain `try_wait` reaped it), its pid may have been given to another process, so
    /// `kill_process_tree` sends no group signal for it: a process that leads a group with that number may be someone else's (the
    /// pid-reuse race itself cannot be made to happen here without root; this is its observable half). A caller that wants what the
    /// child left in its group ended uses `try_wait_group`, which signals before collecting. Before, the leftover here was killed
    /// through the collected child's old number.
    #[test]
    fn a_collected_childs_old_group_number_is_not_signalled() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "sleep 60 & echo $!; exit 0"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        super::own_process_group(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let mut out = child.stdout.take().unwrap();
        let mut pid = String::new();
        let mut b = [0u8; 1];
        while out.read(&mut b).unwrap() == 1 && b[0] != b'\n' {
            pid.push(b[0] as char);
        }
        // Collected by a plain `try_wait`, as `tailscale.rs` did.
        let end = Instant::now() + Duration::from_secs(5);
        while child.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end, "the child did not end");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!dead_now(&pid), "the leftover runs");
        super::kill_process_tree(&mut child);
        std::thread::sleep(Duration::from_millis(300));
        let left_alone = !dead_now(&pid);
        let _ = Command::new("kill").args(["-9", &pid]).status();
        assert!(
            left_alone,
            "the collected child's old group number was signalled"
        );
    }

    fn dead_now(pid: &str) -> bool {
        let s = state(pid);
        s.is_empty() || s.starts_with('Z')
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod rename_no_replace_tests {
    use super::rename_no_replace;
    use std::io::ErrorKind;

    /// #1150: a name that is taken (a file, a folder, a link to nothing) is refused and left as it was, and the file stays under its
    /// old name; a free name takes it in one step.
    #[test]
    fn a_taken_name_is_refused_and_never_replaced() {
        let dir = std::env::temp_dir().join(format!("agora-rename-excl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder")).unwrap();
        let (from, taken) = (dir.join("new"), dir.join("taken"));
        std::fs::write(&from, b"new").unwrap();
        std::fs::write(&taken, b"old").unwrap();
        match rename_no_replace(&from, &taken) {
            // A file system without it: nothing was moved.
            Err(e) if e.kind() == ErrorKind::Unsupported => {
                assert_eq!(std::fs::read(&from).unwrap(), b"new");
                assert_eq!(std::fs::read(&taken).unwrap(), b"old");
                let _ = std::fs::remove_dir_all(&dir);
                return;
            }
            Err(e) => assert_eq!(e.kind(), ErrorKind::AlreadyExists, "{e}"),
            Ok(()) => panic!("replaced a file"),
        }
        assert_eq!(std::fs::read(&taken).unwrap(), b"old");
        assert_eq!(std::fs::read(&from).unwrap(), b"new");
        let folder = rename_no_replace(&from, &dir.join("folder")).unwrap_err();
        assert_eq!(folder.kind(), ErrorKind::AlreadyExists, "{folder}");
        assert!(dir.join("folder").is_dir());
        #[cfg(unix)]
        {
            let dangling = dir.join("dangling");
            std::os::unix::fs::symlink(dir.join("nowhere"), &dangling).unwrap();
            let e = rename_no_replace(&from, &dangling).unwrap_err();
            assert_eq!(e.kind(), ErrorKind::AlreadyExists, "{e}");
            assert!(!dir.join("nowhere").exists(), "the link is not followed");
            assert!(std::fs::symlink_metadata(&dangling)
                .unwrap()
                .file_type()
                .is_symlink());
        }
        let free = dir.join("free");
        rename_no_replace(&from, &free).unwrap();
        assert!(!from.exists());
        assert_eq!(std::fs::read(&free).unwrap(), b"new");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// ADR-0085 (Tests): a certificate renewal replaces `cert.pem` and `key.pem` with [`write_private`], which renames a temporary file over
/// the existing one. On Unix that is one atomic step; on Windows it is the same rename over an existing file. These tests run on
/// Linux, macOS and Windows in CI.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod atomic_replace_tests {
    use super::{set_aside, sync_parent_dir, write_private};

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("agora-plat-repl-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_file_that_exists_is_replaced_whole_each_time_and_no_temporary_is_left() {
        let d = dir("over");
        let cert = d.join("cert.pem");
        let key = d.join("key.pem");
        for round in 0..5 {
            let c = format!("certificate {round} {}", "c".repeat(round * 700));
            let k = format!("key {round} {}", "k".repeat(round * 300));
            write_private(&cert, c.as_bytes()).unwrap();
            write_private(&key, k.as_bytes()).unwrap();
            assert_eq!(std::fs::read_to_string(&cert).unwrap(), c);
            assert_eq!(std::fs::read_to_string(&key).unwrap(), k);
        }
        let mut names: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["cert.pem", "key.pem"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_replace_that_cannot_happen_leaves_what_was_there_untouched_and_no_temporary() {
        let d = dir("fail");
        // A folder where the file should go: the rename over it fails on every platform, as a full disk or a vanished folder would.
        let target = d.join("cert.pem");
        std::fs::create_dir_all(target.join("inside")).unwrap();
        assert!(write_private(&target, b"new").is_err());
        assert!(target.join("inside").is_dir());
        assert_eq!(
            std::fs::read_dir(&d).unwrap().count(),
            1,
            "a temporary file stayed behind"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Shutdown safety: a process killed in the middle of a replace (here: its temporary file written half, as a kill or a power cut leaves
    /// it) leaves the old file whole, and the next replace is not stopped by what was left.
    #[test]
    fn a_replace_killed_half_way_leaves_the_old_file_whole_and_the_next_one_goes_through() {
        let d = dir("killed");
        let ledger = d.join("ledger.json");
        write_private(&ledger, b"{\"entries\":[1,2,3]}").unwrap();
        // What an earlier process with this pid left under the names this process takes next (a restarted container's first
        // process has the same pid and counts from 0 again). The margin covers other tests of this run taking names meanwhile.
        let next = super::NEXT_TMP.load(std::sync::atomic::Ordering::Relaxed);
        let left: Vec<std::path::PathBuf> = (next..next + 1024)
            .map(|seq| {
                let mut name = ledger.as_os_str().to_owned();
                name.push(format!(".tmp-{}-{seq}", std::process::id()));
                std::path::PathBuf::from(name)
            })
            .collect();
        for l in &left {
            std::fs::write(l, b"{\"entries\":[1,2").unwrap();
        }
        assert_eq!(std::fs::read(&ledger).unwrap(), b"{\"entries\":[1,2,3]}");
        write_private(&ledger, b"{\"entries\":[4]}").unwrap();
        assert_eq!(std::fs::read(&ledger).unwrap(), b"{\"entries\":[4]}");
        // The name the replace took was cleared and renamed over the file; the others are still there.
        assert_eq!(left.iter().filter(|l| l.exists()).count(), left.len() - 1);
        sync_parent_dir(&ledger);
        sync_parent_dir(std::path::Path::new("relative-name-in-the-current-folder"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Shutdown safety: a saved file that cannot be read is moved aside, never deleted and never over another one set aside before.
    #[test]
    fn a_file_set_aside_keeps_its_bytes_and_never_replaces_an_earlier_one() {
        let d = dir("aside");
        let file = d.join("events.log");
        std::fs::write(&file, b"one").unwrap();
        let first = set_aside(&file, "unreadable-7").unwrap();
        assert_eq!(first, d.join("events.log.unreadable-7"));
        assert!(!file.exists());
        std::fs::write(&file, b"two").unwrap();
        let second = set_aside(&file, "unreadable-7").unwrap();
        assert_eq!(second, d.join("events.log.unreadable-7-2"));
        assert_eq!(std::fs::read(&first).unwrap(), b"one");
        assert_eq!(std::fs::read(&second).unwrap(), b"two");
        // A tag is reduced to a plain name: it never leaves the folder.
        std::fs::write(&file, b"three").unwrap();
        let third = set_aside(&file, "../x y").unwrap();
        assert_eq!(third, d.join("events.log..._x_y"));
        assert_eq!(
            set_aside(&d.join("missing"), "x").unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod read_timeout_tests {
    use super::*;

    fn never_asked() -> io::Result<bool> {
        panic!("the hang-up is checked only for an InvalidInput answer")
    }

    #[test]
    fn invalid_input_on_a_hung_up_stream_is_the_peer_closed_answer_and_others_are_errors() {
        assert_eq!(
            read_timeout_result(Ok(()), never_asked).unwrap(),
            ReadTimeout::Set
        );
        let invalid = || Err(io::Error::from(io::ErrorKind::InvalidInput));
        let closed = read_timeout_result(invalid(), || Ok(true));
        assert_eq!(closed.unwrap(), ReadTimeout::PeerClosed);
        for kind in [
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::BrokenPipe,
            io::ErrorKind::Other,
        ] {
            let e = read_timeout_result(Err(io::Error::from(kind)), never_asked).unwrap_err();
            assert_eq!(e.kind(), kind);
        }
    }

    /// Issue #830: an `InvalidInput` answer on a stream that is still open (or whose state cannot be read) is a failure, not a
    /// closed peer.
    #[test]
    fn invalid_input_on_an_open_stream_is_an_error() {
        let invalid = || Err(io::Error::from(io::ErrorKind::InvalidInput));
        let open = read_timeout_result(invalid(), || Ok(false)).unwrap_err();
        assert_eq!(open.kind(), io::ErrorKind::InvalidInput);
        let unknown = read_timeout_result(invalid(), || Err(io::Error::from(io::ErrorKind::Other)))
            .unwrap_err();
        assert_eq!(unknown.kind(), io::ErrorKind::InvalidInput);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod accept_timeout_tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// The socket's path; its `.lock` beside it (which a listener leaves on purpose, see `unix::local_listen`) goes when the test
    /// ends. Before, every run left `agora-at-*.lock` files in the temp folder.
    struct Sock(PathBuf);

    impl std::ops::Deref for Sock {
        type Target = PathBuf;
        fn deref(&self) -> &PathBuf {
            &self.0
        }
    }

    impl AsRef<std::path::Path> for Sock {
        fn as_ref(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for Sock {
        fn drop(&mut self) {
            let mut lock = self.0.as_os_str().to_owned();
            lock.push(".lock");
            let _ = std::fs::remove_file(&self.0);
            let _ = std::fs::remove_file(lock);
        }
    }

    fn listener(name: &str) -> (Sock, LocalListener) {
        // Short: Unix socket paths are limited to about 100 bytes.
        let path =
            Sock(std::env::temp_dir().join(format!("agora-at-{}-{name}", std::process::id())));
        let l = local_listen(&path).expect("listen");
        l.set_nonblocking(true).expect("nonblocking");
        (path, l)
    }

    #[test]
    fn without_a_client_it_waits_the_timeout_and_says_none() {
        if !LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let (_path, l) = listener("none");
        let start = Instant::now();
        assert!(l
            .accept_timeout(Duration::from_millis(60))
            .unwrap()
            .is_none());
        let waited = start.elapsed();
        // It waited (no spin), and not much longer than asked; generous for a loaded runner.
        assert!(
            waited >= Duration::from_millis(50),
            "returned after {waited:?}"
        );
        assert!(waited < Duration::from_secs(5), "returned after {waited:?}");
    }

    #[test]
    fn a_client_is_returned_as_soon_as_it_connects_not_when_the_timeout_ends() {
        // #958: the control socket's accept loop slept 100 ms between tries, so each new connection waited up to that long.
        if !LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let (path, l) = listener("soon");
        let (tx, rx) = std::sync::mpsc::channel::<Instant>();
        let server = std::thread::spawn(move || {
            for _ in 0..20 {
                let s = loop {
                    if let Some(s) = l.accept_timeout(Duration::from_secs(30)).unwrap() {
                        break s;
                    }
                };
                tx.send(Instant::now()).unwrap();
                drop(s);
            }
        });
        let mut slowest = Duration::ZERO;
        for _ in 0..20 {
            // Let the server reach its wait first, so the client arrives in the middle of it.
            std::thread::sleep(Duration::from_millis(5));
            let sent = Instant::now();
            let c = local_connect(&path).expect("connect");
            let got = rx.recv_timeout(Duration::from_secs(20)).expect("accepted");
            slowest = slowest.max(got.saturating_duration_since(sent));
            drop(c);
        }
        server.join().unwrap();
        // A 30 s wait that returns within a second of every connect returned because of it.
        assert!(
            slowest < Duration::from_secs(1),
            "slowest accept {slowest:?}"
        );
    }

    #[test]
    fn a_stop_wakes_a_waiting_accept_and_one_that_comes_before_the_wait_is_kept() {
        if !LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let (path, l) = listener("stop");
        let stop = l.accept_stop().unwrap().expect("a stop signal");
        let wake = stop.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            tx.send(()).unwrap();
            for _ in 0..2 {
                // The second wait starts after the signal.
                assert!(l
                    .accept_until_stop(Duration::from_secs(30), &stop)
                    .unwrap()
                    .is_none());
            }
        });
        rx.recv_timeout(Duration::from_secs(20)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let start = Instant::now();
        wake.signal();
        wake.signal();
        server.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(5));
        // The listener went with its thread: the name is free. A program another test starts just now holds a copy of the listener's lock
        // until its own program runs, so this may take a moment.
        let end = Instant::now() + Duration::from_secs(10);
        while let Err(e) = local_listen(&path) {
            assert!(Instant::now() < end, "listen again: {e}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// t-13368: a wait for bytes ends by a wake (one given before it too, and as often as it is given), by bytes, by the end of the
    /// stream, or by its time; it takes no byte, and signals nobody waited for never block the one who gives them.
    #[test]
    fn a_wait_for_bytes_ends_by_a_wake_by_bytes_by_the_end_or_by_its_time() {
        use std::io::{Read, Write};
        if !LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        const LONG: Duration = Duration::from_secs(30);
        let (path, l) = listener("wake");
        let mut client = local_connect(&path).expect("connect");
        let mut served = l.accept().expect("accept");
        let wake = std::sync::Arc::new(LocalWake::new().expect("a wake"));
        let start = Instant::now();
        let nothing = served.wait_read(&wake, Duration::from_millis(60)).unwrap();
        assert_eq!(nothing, WakeWait::TimedOut);
        assert!(start.elapsed() >= Duration::from_millis(50));
        // More than a pipe holds, with nobody waiting.
        for _ in 0..70_000 {
            wake.signal();
        }
        assert_eq!(served.wait_read(&wake, LONG).unwrap(), WakeWait::Signalled);
        let after = served.wait_read(&wake, Duration::from_millis(20)).unwrap();
        assert_eq!(after, WakeWait::TimedOut, "taken by the wait before");
        for _ in 0..3 {
            let giver = {
                let wake = std::sync::Arc::clone(&wake);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(30));
                    wake.signal();
                })
            };
            assert_eq!(served.wait_read(&wake, LONG).unwrap(), WakeWait::Signalled);
            giver.join().unwrap();
        }
        client.write_all(b"x").unwrap();
        for _ in 0..2 {
            assert_eq!(served.wait_read(&wake, LONG).unwrap(), WakeWait::Readable);
        }
        let mut one = [0u8; 4];
        assert_eq!(served.read(&mut one).unwrap(), 1, "the wait took nothing");
        drop(client);
        assert_eq!(served.wait_read(&wake, LONG).unwrap(), WakeWait::Readable);
        assert_eq!(served.read(&mut one).unwrap(), 0);
        assert!(start.elapsed() < LONG);
    }

    #[test]
    fn a_stop_wins_over_a_client_that_waits_with_it() {
        if !LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let (path, l) = listener("both");
        let stop = l.accept_stop().unwrap().expect("a stop signal");
        assert!(l.accept_timeout(Duration::ZERO).unwrap().is_none());
        let client = local_connect(&path).expect("connect");
        stop.signal();
        assert!(l
            .accept_until_stop(Duration::from_secs(30), &stop)
            .unwrap()
            .is_none());
        drop(l);
        drop(client);
    }

    #[test]
    fn a_wait_with_a_stop_signal_times_out_and_then_takes_the_next_two_clients() {
        if !LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let (path, l) = listener("two");
        let stop = l.accept_stop().unwrap().expect("a stop signal");
        let start = Instant::now();
        assert!(l
            .accept_until_stop(Duration::from_millis(60), &stop)
            .unwrap()
            .is_none());
        assert!(start.elapsed() >= Duration::from_millis(50));
        for _ in 0..2 {
            let _client = local_connect(&path).expect("connect");
            assert!(l
                .accept_until_stop(Duration::from_secs(20), &stop)
                .unwrap()
                .is_some());
        }
    }

    #[test]
    fn a_temporary_name_is_split_only_in_the_forms_write_private_makes() {
        assert_eq!(split_temporary("key.pem.tmp-12-3"), Some(("key.pem", 12)));
        assert_eq!(split_temporary("key.pem.tmp-12"), Some(("key.pem", 12)));
        for other in [
            "key.pem.tmp-",
            "key.pem.tmp-12x",
            "key.pem.tmp-12-",
            "key.pem.tmp--3",
            "key.pem.tmp-1-2-3",
            "key.pem",
        ] {
            assert_eq!(split_temporary(other), None, "{other}");
        }
    }

    /// t-832: a process is asked to end only while it is the one that started at the given time; a wrong start time sends nothing,
    /// and a pid whose process ended (and was collected) is refused. Each `SIGTERM` the child gets is a line in its file, so a refused
    /// call that sent one anyway would show as a second line.
    #[cfg(unix)]
    #[test]
    fn terminate_if_started_signals_only_the_process_that_started_then() {
        let dir = std::env::temp_dir().join(format!("agora-term-started-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let got = dir.join("got");
        let ready = dir.join("ready");
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg(
                "trap 'echo term >> \"$1\"; exit 0' TERM; : > \"$2\"; while :; do sleep 0.02; done",
            )
            .arg("sh")
            .arg(&got)
            .arg(&ready)
            .spawn()
            .unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !ready.exists() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let pid = child.id();
        let start = process_start_time(pid).expect("a live child has a start time");
        // A wrong start time: refused, nothing sent.
        let err = terminate_if_started(pid, start.wrapping_add(1)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert!(child.try_wait().unwrap().is_none());
        // The right one: the child gets exactly one SIGTERM.
        terminate_if_started(pid, start).unwrap();
        let status = child.wait().unwrap();
        assert!(status.success(), "{status:?}");
        assert_eq!(std::fs::read_to_string(&got).unwrap(), "term\n");
        // Ended and collected: refused (no process has that pid and start time).
        let err = terminate_if_started(pid, start).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert_eq!(
            terminate_if_started(0, start).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn terminate_rejects_pid_zero() {
        let err = terminate_process(0).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        #[cfg(unix)]
        assert!(!unix::alive(0));
    }

    #[test]
    fn write_private_concurrent_threads_do_not_race() {
        let dir = std::env::temp_dir().join(format!("agora-wp-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("shared.txt");
        std::thread::scope(|s| {
            let mut handles = Vec::new();
            for i in 0..4 {
                let p = target.clone();
                handles.push(s.spawn(move || {
                    for j in 0..20 {
                        write_private(&p, format!("{i}-{j}").as_bytes()).unwrap();
                    }
                }));
            }
            for h in handles {
                h.join().unwrap();
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod small_file_tests {
    use super::read_small_regular_file_no_follow as read;

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("agora-small-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_small_regular_file_is_read_and_a_longer_one_is_refused() {
        let d = dir("len");
        let f = d.join("f");
        std::fs::write(&f, b"../..\n").unwrap();
        assert_eq!(read(&f, 16).unwrap(), b"../..\n");
        assert_eq!(read(&f, 6).unwrap(), b"../..\n");
        assert!(read(&f, 5).is_err());
        assert!(read(&d, 4096).is_err(), "a folder");
        assert!(read(&d.join("missing"), 4096).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_link_is_not_followed() {
        let d = dir("link");
        let target = d.join("target");
        std::fs::write(&target, b"x").unwrap();
        if crate::symlink(&target, &d.join("link")).is_ok() {
            assert!(read(&d.join("link"), 4096).is_err());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A sparse file uses no disk and is still refused without being read. Unix only: NTFS allocates the length unless the file is
    /// marked sparse.
    #[cfg(unix)]
    #[test]
    fn a_huge_sparse_file_is_refused_unread() {
        let d = dir("sparse");
        let f = d.join("f");
        std::fs::write(&f, b"x").unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&f)
            .unwrap()
            .set_len(1 << 36)
            .unwrap();
        assert!(read(&f, 4096).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_fifo_is_refused_without_waiting() {
        let d = dir("fifo");
        let p = d.join("p");
        let c = std::ffi::CString::new(p.to_str().unwrap()).unwrap();
        // SAFETY: a valid NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let (tx, rx) = std::sync::mpsc::channel();
        let q = p.clone();
        std::thread::spawn(move || tx.send(read(&q, 4096).is_err()).unwrap());
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)), Ok(true));
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// Test support: running a program a test has just written (its callers are the unix tests, so the module is unix only).
#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod busy {
    use std::io;
    use std::time::{Duration, Instant};

    /// A script or program a test has just written can still be open for writing in a sibling test thread's forked child, until that child
    /// execs; running it then fails with ETXTBSY (`ExecutableFileBusy`, "Text file busy") for an instant. `run` is tried again for up to
    /// two seconds while it fails that way, as `agora-node`'s `doctor.rs` and `agora-adapters`' `agent_install.rs` do; any other result,
    /// and a busy one past the limit, is returned as it is.
    pub(crate) fn retry<T>(mut run: impl FnMut() -> io::Result<T>) -> io::Result<T> {
        let limit = Instant::now() + Duration::from_secs(2);
        loop {
            match run() {
                Err(e)
                    if e.kind() == io::ErrorKind::ExecutableFileBusy && Instant::now() < limit =>
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                other => return other,
            }
        }
    }

    /// The kernel's rule, held open on purpose: a script open for writing cannot be run, and `retry` waits until it is let go. (The
    /// flake this closes: three tests that wrote a script and ran it at once failed one run in four on a loaded machine.)
    #[cfg(target_os = "linux")]
    #[test]
    fn a_script_open_for_writing_is_run_once_it_is_let_go() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("agora-busy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("run.sh");
        std::fs::write(&script, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let held = std::fs::OpenOptions::new()
            .write(true)
            .open(&script)
            .unwrap();
        // Control: while it is open for writing, running it is refused ("Text file busy").
        let refused = std::process::Command::new(&script).status().unwrap_err();
        assert_eq!(
            refused.kind(),
            io::ErrorKind::ExecutableFileBusy,
            "{refused}"
        );
        // Let go after a moment; the retry runs it as soon as it can.
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        let started = Instant::now();
        let status = retry(|| std::process::Command::new(&script).status()).unwrap();
        assert!(status.success());
        assert!(
            started.elapsed() >= Duration::from_millis(200),
            "it waited for the release"
        );
        release.join().unwrap();
        // A busy file that is never let go is returned as busy, once the two seconds are out.
        let held = std::fs::OpenOptions::new()
            .write(true)
            .open(&script)
            .unwrap();
        let limit = Instant::now();
        let e = retry(|| std::process::Command::new(&script).status()).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::ExecutableFileBusy);
        assert!(limit.elapsed() >= Duration::from_secs(2));
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod program_name_tests {
    use super::same_program_name;

    /// ADR-0094: Windows names are compared ignoring ASCII case, every other system's exactly.
    #[test]
    fn a_program_name_is_compared_as_the_system_compares_file_names() {
        assert!(same_program_name("claude", "claude"));
        assert!(!same_program_name("claude", "codex"));
        assert!(!same_program_name("claude-x", "claude"));
        assert_eq!(same_program_name("CLAUDE", "claude"), cfg!(windows));
        assert_eq!(same_program_name("Codex", "codex"), cfg!(windows));
    }

    /// Evidence audit T70: Linux cuts a file name at 15 bytes, so a listed name longer than that is matched by its cut form, and only by
    /// exactly that: not a shorter prefix, not another name, and a name that fits is still compared exactly.
    #[test]
    fn a_listed_name_the_kernel_cuts_is_matched_by_its_cut_form_on_linux_only() {
        let linux = cfg!(target_os = "linux");
        assert_eq!(
            same_program_name("corust-agent-ac", "corust-agent-acp"),
            linux
        );
        assert!(same_program_name("corust-agent-acp", "corust-agent-acp"));
        // Not shorter prefixes (a different program), nor another name that happens to start alike, nor a longer one.
        assert!(!same_program_name("corust-agent", "corust-agent-acp"));
        assert!(!same_program_name("corust-agent-ax", "corust-agent-acp"));
        assert!(!same_program_name("corust-agent-acx", "corust-agent-acp"));
        // A name that fits (15 bytes or less) is compared exactly: no prefix of it, and no cut applies to it.
        assert!(!same_program_name("corust-agent-a", "corust-agent-ac"));
        assert!(!same_program_name("corust-agent-ac", "corust-agent-aX"));
        assert!(same_program_name("corust-agent-ac", "corust-agent-ac"));
        assert!(!same_program_name("claud", "claude"));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod own_program_tests {
    use super::{
        by_program_name, file_named, replace_program, second_name_beside, undeleted, SecondName,
    };
    use std::path::PathBuf;

    /// ADR-0188 (S3): a program started as `wing` is given by its `agora` beside it, or the `agora` its link leads to; `agora`, and
    /// any other name, as before.
    #[test]
    fn a_program_started_by_its_second_name_is_given_by_its_own() {
        let dir = std::env::temp_dir().join(format!("agora-second-name-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::create_dir_all(dir.join("alone")).unwrap();
        let exe = std::env::consts::EXE_SUFFIX;
        let agora = dir.join("bin").join(format!("agora{exe}"));
        std::fs::write(&agora, b"program").unwrap();
        // The program itself, and a name that is neither.
        assert_eq!(by_program_name(agora.clone()), agora);
        let other = dir.join("bin").join(format!("other{exe}"));
        std::fs::write(&other, b"x").unwrap();
        assert_eq!(by_program_name(other.clone()), other);
        // A hard link beside it (Windows' form), in any letter case: the program beside it.
        let wing = dir.join("bin").join(format!("wing{exe}"));
        std::fs::hard_link(&agora, &wing).unwrap();
        assert_eq!(by_program_name(wing.clone()), agora);
        let upper = dir.join("bin").join(format!("WING{}", exe.to_uppercase()));
        // (The same file on a system whose names ignore letter case; a link of its own elsewhere, as its bytes are compared.)
        if !upper.exists() {
            std::fs::hard_link(&agora, &upper).unwrap();
        }
        assert_eq!(by_program_name(upper), agora);
        // A copy of it (where the folder has no hard links): the program beside it.
        let copies = dir.join("copies");
        std::fs::create_dir_all(&copies).unwrap();
        let (copied, copy) = (
            copies.join(format!("agora{exe}")),
            copies.join(format!("wing{exe}")),
        );
        std::fs::write(&copied, b"program").unwrap();
        std::fs::write(&copy, b"program").unwrap();
        assert_eq!(by_program_name(copy), copied);
        // Another program's `agora` beside a `wing` (other bytes, or another length): never given; the `wing` stays itself.
        let foreign = dir.join("foreign");
        std::fs::create_dir_all(&foreign).unwrap();
        let wing_copy = foreign.join(format!("wing{exe}"));
        std::fs::write(&wing_copy, b"program").unwrap();
        for bytes in [&b"progrAm"[..], b"another program", b""] {
            std::fs::write(foreign.join(format!("agora{exe}")), bytes).unwrap();
            assert_eq!(by_program_name(wing_copy.clone()), wing_copy, "{bytes:?}");
        }
        // A `wing` that is no link of it and has no program beside it stays itself.
        let alone = dir.join("alone").join(format!("wing{exe}"));
        std::fs::write(&alone, b"another program").unwrap();
        assert_eq!(by_program_name(alone.clone()), alone);
        assert!(file_named(&agora, "agora") && file_named(&wing, "WING"));
        assert!(!file_named(&dir.join("agora.sh"), "agora"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0188 (S3): a `wing` that is a file of the program is found and renewed with it; another program's `wing`, a symlink, or
    /// none is left alone.
    #[test]
    fn the_second_name_is_renewed_only_when_it_is_the_program() {
        let dir = std::env::temp_dir().join(format!("agora-update-second-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = std::env::consts::EXE_SUFFIX;
        let program = dir.join(format!("agora{exe}"));
        let second = dir.join(format!("wing{exe}"));
        std::fs::write(&program, b"old program").unwrap();
        assert_eq!(
            second_name_beside(&program),
            SecondName::Absent,
            "no second name"
        );
        std::fs::hard_link(&program, &second).unwrap();
        assert_eq!(
            second_name_beside(&program),
            SecondName::Ours(second.clone()),
            "a hard link"
        );
        std::fs::remove_file(&second).unwrap();
        std::fs::copy(&program, &second).unwrap();
        assert_eq!(
            second_name_beside(&program),
            SecondName::Ours(second.clone()),
            "a copy"
        );
        // The update put a new program in place: the second name is made it again.
        let update = dir.join("agora.new");
        std::fs::write(&update, b"new program").unwrap();
        assert_eq!(
            replace_program(&update, &program).unwrap(),
            SecondName::Ours(second.clone())
        );
        assert_eq!(std::fs::read(&second).unwrap(), b"new program");
        // (A hard link now: a file of its own is written in its place, so the program stays as it is.)
        std::fs::remove_file(&second).unwrap();
        std::fs::write(&second, b"another program").unwrap();
        assert_eq!(
            second_name_beside(&program),
            SecondName::Other(second.clone()),
            "another program's"
        );
        assert_eq!(std::fs::read(&program).unwrap(), b"new program");
        // An earlier version's copy the update could not renew: not this program any more, so it is named (and never renewed over).
        std::fs::write(&second, b"old program").unwrap();
        assert_eq!(
            second_name_beside(&program),
            SecondName::Other(second.clone()),
            "a stale copy"
        );
        // A symlink is none: it follows the program by itself.
        #[cfg(unix)]
        {
            std::fs::remove_file(&second).unwrap();
            std::os::unix::fs::symlink("agora", &second).unwrap();
            assert_eq!(second_name_beside(&program), SecondName::Absent, "a link");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0188 (S3): a second name that an update by a release that did not know it left behind is the new program again; another
    /// program's is left as it is.
    #[test]
    fn a_second_name_an_update_left_behind_is_renewed() {
        let dir = std::env::temp_dir().join(format!("agora-second-left-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = std::env::consts::EXE_SUFFIX;
        let program = dir.join(format!("agora{exe}"));
        let old = dir.join(format!("agora{exe}.old"));
        let second = dir.join(format!("wing{exe}"));
        std::fs::write(&program, b"release 2").unwrap();
        std::fs::write(&old, b"release 1").unwrap();
        let renew =
            |before: &[PathBuf]| super::renew_second_name_left_behind(&program, before).unwrap();
        assert!(!renew(std::slice::from_ref(&old)), "none there: none made");
        assert!(!second.exists());
        std::fs::write(&second, b"release 1").unwrap();
        assert!(!renew(&[]), "nothing says it was the program");
        assert!(renew(&[dir.join("gone"), old.clone()]));
        assert_eq!(std::fs::read(&second).unwrap(), b"release 2");
        assert!(!renew(std::slice::from_ref(&old)), "the program already");
        std::fs::remove_file(&second).unwrap();
        std::fs::write(&second, b"another p").unwrap();
        assert!(!renew(&[old]));
        assert_eq!(std::fs::read(&second).unwrap(), b"another p");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0188 (S3): the second name is made only where nothing has it, and is the program.
    #[test]
    fn the_second_name_is_made_and_never_written_over() {
        let dir = std::env::temp_dir().join(format!("agora-second-made-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = std::env::consts::EXE_SUFFIX;
        let agora = dir.join(format!("agora{exe}"));
        std::fs::write(&agora, b"program").unwrap();
        let made = super::make_second_name(&agora).unwrap();
        assert_eq!(made, dir.join(format!("wing{exe}")));
        assert_eq!(std::fs::read(&made).unwrap(), b"program");
        assert_eq!(by_program_name(made.clone()), agora);
        std::fs::remove_file(&made).unwrap();
        std::fs::write(&made, b"another program").unwrap();
        assert!(super::make_second_name(&agora).is_err());
        assert_eq!(std::fs::read(&made).unwrap(), b"another program");
        assert_eq!(std::fs::read(&agora).unwrap(), b"program");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0188 (S3), Unix: `wing` is a symlink. Beside the program, or in another folder, it is given by the program; one that leads to
    /// another program stays itself.
    #[cfg(unix)]
    #[test]
    fn a_second_name_that_is_a_symlink_is_given_by_the_program_it_leads_to() {
        use std::os::unix::fs::symlink;
        let dir = std::env::temp_dir().join(format!("agora-second-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["bin", "elsewhere", "foreign"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let agora = dir.join("bin/agora");
        std::fs::write(&agora, b"program").unwrap();
        symlink("agora", dir.join("bin/wing")).unwrap();
        assert_eq!(by_program_name(dir.join("bin/wing")), agora);
        symlink(&agora, dir.join("elsewhere/wing")).unwrap();
        let real = std::fs::canonicalize(&agora).unwrap();
        assert_eq!(by_program_name(dir.join("elsewhere/wing")), real);
        std::fs::write(dir.join("foreign/ide"), b"another program").unwrap();
        symlink("ide", dir.join("foreign/wing")).unwrap();
        assert_eq!(
            by_program_name(dir.join("foreign/wing")),
            dir.join("foreign/wing")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A program whose file was replaced while it ran is given by the path where the replacement is (Linux says `<path> (deleted)`);
    /// a path without the word, or one whose plain path has no file, stays as it is.
    #[test]
    fn a_replaced_program_is_given_by_its_path_without_deleted() {
        let dir = std::env::temp_dir().join(format!("agora-own-program-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("agora");
        std::fs::write(&program, b"new").unwrap();
        let deleted = PathBuf::from(format!("{} (deleted)", program.display()));
        assert_eq!(undeleted(deleted), program);
        assert_eq!(undeleted(program.clone()), program);
        let gone = PathBuf::from(format!("{} (deleted)", dir.join("gone").display()));
        assert_eq!(undeleted(gone.clone()), gone);
        assert!(super::own_program().unwrap().is_absolute());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod ancestry_tests {
    use super::{climbs_to, descends_from, ANCESTRY_DEPTH};
    use std::collections::HashMap;

    fn table(pairs: &[(u32, u32)]) -> impl FnMut(u32) -> Option<u32> {
        let map: HashMap<u32, u32> = pairs.iter().copied().collect();
        move |pid| map.get(&pid).copied()
    }

    #[test]
    fn the_walk_climbs_parents_to_the_root_and_no_further_than_its_bound() {
        // 40 -> 30 -> 20 -> 10 -> 1
        let chain = [(40, 30), (30, 20), (20, 10), (10, 1)];
        assert!(
            climbs_to(10, 10, 4, table(&chain)),
            "the root itself is inside"
        );
        assert!(climbs_to(40, 10, 3, table(&chain)));
        assert!(
            !climbs_to(40, 10, 2, table(&chain)),
            "three steps up need a bound of three"
        );
        assert!(
            !climbs_to(10, 40, 64, table(&chain)),
            "a parent is not below its child"
        );
        // A sibling tree, an unknown parent, a parent of 0 and a process that names itself all end the walk.
        assert!(!climbs_to(50, 10, 64, table(&[(50, 1)])));
        assert!(!climbs_to(60, 10, 64, table(&[])));
        assert!(!climbs_to(70, 10, 64, table(&[(70, 0)])));
        assert!(!climbs_to(80, 10, 64, table(&[(80, 80)])));
        // A loop is cut by the bound.
        let mut asked = 0;
        let mut looping = table(&[(90, 91), (91, 90)]);
        assert!(!climbs_to(90, 10, 64, |p| {
            asked += 1;
            looping(p)
        }));
        assert_eq!(asked, 64);
    }

    #[test]
    fn a_child_descends_from_this_process_and_not_the_other_way() {
        // Elsewhere parents are not read, and the answer is always `false`.
        if !cfg!(any(target_os = "linux", target_os = "macos", windows)) {
            return;
        }
        let me = std::process::id();
        assert!(descends_from(me, me, ANCESTRY_DEPTH));
        // Windows: `ping` itself, not `cmd /C ping ...`: ending the `cmd` left its `ping` running for 30 s, a process of this test that
        // outlived the run.
        let (program, args): (&str, &[&str]) = if cfg!(windows) {
            ("ping", &["-n", "30", "127.0.0.1"])
        } else {
            ("sh", &["-c", "sleep 30"])
        };
        let Ok(mut child) = std::process::Command::new(program)
            .args(args)
            .stdout(std::process::Stdio::null())
            .spawn()
        else {
            return;
        };
        let pid = child.id();
        let below = descends_from(pid, me, ANCESTRY_DEPTH);
        let above = descends_from(me, pid, ANCESTRY_DEPTH);
        let _ = child.kill();
        let _ = child.wait();
        assert!(below, "a child is below its parent");
        assert!(!above, "a parent is not below its child");
        assert!(!descends_from(u32::MAX - 1, me, ANCESTRY_DEPTH));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod rename_replace_tests {
    /// `rename_replace_durable` replaces a file that exists, leaves the new content under the old name and nothing under the new one,
    /// and also takes a name nothing holds yet.
    #[test]
    fn it_replaces_an_existing_file_with_the_new_content() {
        let dir = std::env::temp_dir().join(format!("agora-rename-replace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("copy.db.incoming"), dir.join("copy.db"));
        std::fs::write(&to, b"old").unwrap();
        std::fs::write(&from, b"new").unwrap();
        super::rename_replace_durable(&from, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"new");
        assert!(!from.exists());
        let fresh = dir.join("fresh.db");
        std::fs::write(&from, b"first").unwrap();
        super::rename_replace_durable(&from, &fresh).unwrap();
        assert_eq!(std::fs::read(&fresh).unwrap(), b"first");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod copy_to_new_file_tests {
    /// t-6733: on a system with no `cp` (NixOS) the copy runs through the image of the copy step, as `<image> copy-step -- SRC DST`, in
    /// an empty environment; with no `cp` and no image it is `NotFound`, as it always was; and an image that fails leaves no `dst`.
    #[cfg(unix)]
    #[test]
    fn with_no_cp_the_copy_goes_through_the_copy_step() {
        use std::os::unix::fs::PermissionsExt;
        const MARKER: &str = "AGORA_COPY_STEP_TEST_MARKER";
        let d = std::env::temp_dir().join(format!("agora-copy-step-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let src = d.join("program.part");
        std::fs::write(&src, b"bytes").unwrap();
        let none = ["/nonexistent-dir/cp", "/nonexistent-dir-2/cp"];
        // No cp and no image: NotFound.
        let dst = d.join("a");
        let e = super::unix::copy_in_child_with(&none, None, &src, &dst).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
        // An image that records how it was run and its environment, and copies as the copy step does.
        let image = d.join("image.sh");
        std::fs::write(
            &image,
            "#!/bin/sh\n{ echo \"$1\"; echo \"$2\"; env; } > \"$(dirname \"$0\")/ran\"\n/bin/cat \"$3\" > \"$4\"\n",
        )
        .unwrap();
        // A variable only this test's own environment holds: it must never reach the child (a shell adds a few of its own, which differ by
        // system: PWD, and on macOS SHLVL, `_` and others, so the child's variables are not counted, they are named).
        std::env::set_var(MARKER, "leaked");
        std::fs::set_permissions(&image, std::fs::Permissions::from_mode(0o755)).unwrap();
        let dst = d.join("b");
        crate::busy::retry(|| super::unix::copy_in_child_with(&none, Some(&image), &src, &dst))
            .unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), b"bytes");
        let ran = std::fs::read_to_string(d.join("ran")).unwrap();
        let lines: Vec<&str> = ran.lines().collect();
        assert_eq!(lines[0], super::COPY_STEP_ARG);
        assert_eq!(lines[1], "--");
        // The child's environment is its shell's own and nothing of the parent's: neither the marker nor any other variable the parent
        // holds (HOME, PATH, the marker's neighbours...) reaches it, whatever else the system's shell adds.
        let shells_own = ["PWD", "OLDPWD", "SHLVL", "_"];
        let child: Vec<&str> = lines[2..]
            .iter()
            .filter_map(|l| l.split_once('=').map(|(name, _)| name))
            .collect();
        assert!(
            !child.contains(&MARKER),
            "the marker reached the child: {child:?}"
        );
        for (name, _) in std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v))) {
            assert!(
                shells_own.contains(&name.as_str()) || !child.contains(&name.as_str()),
                "{name} reached the child: {child:?}"
            );
        }
        std::env::remove_var(MARKER);
        // An image that fails: an error, and nothing left at `dst`.
        let failing = d.join("failing.sh");
        std::fs::write(&failing, "#!/bin/sh\necho x > \"$4\"\nexit 1\n").unwrap();
        std::fs::set_permissions(&failing, std::fs::Permissions::from_mode(0o755)).unwrap();
        let dst = d.join("c");
        assert!(crate::busy::retry(|| super::unix::copy_in_child_with(
            &none,
            Some(&failing),
            &src,
            &dst
        ))
        .is_err());
        assert!(!dst.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// F2451: the copy makes a new plain file with the same bytes, and refuses a `dst` that is already there, a file or a link (which
    /// it leaves as it was), without writing through it.
    #[test]
    fn a_copy_makes_a_new_file_only() {
        let d = std::env::temp_dir().join(format!("agora-copy-new-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let src = d.join("program.part");
        std::fs::write(&src, b"#!/bin/sh\necho hi\n").unwrap();
        let dst = d.join("program");
        super::copy_to_new_file_in_child(&src, &dst).unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), b"#!/bin/sh\necho hi\n");
        assert!(std::fs::symlink_metadata(&dst)
            .unwrap()
            .file_type()
            .is_file());
        // There already: refused, and left as it was.
        std::fs::write(&dst, b"kept").unwrap();
        let e = super::copy_to_new_file_in_child(&src, &dst).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&dst).unwrap(), b"kept");
        // A link, even one to nothing: refused, and its target never made.
        let target = d.join("elsewhere");
        let link = d.join("linked");
        if super::symlink(&target, &link).is_ok() {
            let e = super::copy_to_new_file_in_child(&src, &link).unwrap_err();
            assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
            assert!(!target.exists());
        }
        // A source that is not there: an error, and no destination left behind.
        let none = d.join("none");
        assert!(super::copy_to_new_file_in_child(&d.join("missing"), &none).is_err());
        assert!(std::fs::symlink_metadata(&none).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod limit_unsent_tests {
    /// ADR-0193: where the system has the option, a capped socket reads back the cap; elsewhere nothing is set and the call says so.
    #[test]
    fn a_link_socket_keeps_at_most_the_cap_unsent() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let socket = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let set = super::limit_unsent(&socket, super::LINK_UNSENT_BYTES).unwrap();
        assert_eq!(set, cfg!(any(target_os = "linux", target_os = "macos")));
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            use std::os::fd::AsFd;
            let read = super::unix::tcp_option(socket.as_fd(), super::procinfo::TCP_NOTSENT_LOWAT)
                .unwrap();
            assert_eq!(read, super::LINK_UNSENT_BYTES);
        }
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tree_memory_tests {
    use super::*;

    /// ADR-0197: a job's tree is read as the sum of its members' resident memory (what a runner compares with the job's limit where no
    /// cgroup does), and a tree that is gone is `NotFound`, never zero.
    #[test]
    fn a_tree_is_the_sum_of_what_its_members_hold() {
        let mut command = std::process::Command::new("/bin/sh");
        command
            .args(["-c", "sleep 30 & sleep 30; wait"])
            .stdin(std::process::Stdio::null());
        crate::own_process_group(&mut command);
        let mut child = command.spawn().expect("spawn");
        let root = child.id();
        // The shell and both sleeps, once the shell has forked.
        let mut members = Vec::new();
        for _ in 0..100 {
            members = process_tree(root).unwrap_or_default();
            if members.len() >= 3 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(members.len() >= 3, "{}", members.len());
        let children: Vec<_> = members
            .iter()
            .filter(|member| member.pid != root)
            .map(|member| process_identity(member.pid).expect("child identity"))
            .collect();
        let total = tree_memory_bytes(root).expect("tree");
        let own = process_stats(root).expect("root").rss_bytes;
        assert!(total > own, "{total} {own}");
        assert!(total < 4 << 30, "{total}");
        crate::kill_process_tree(&mut child);
        let _ = child.wait();
        // The shell can be collected before its two sleeps finish ending. None of this test's children may outlive the test.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        for old in &children {
            while process_identity(old.pid)
                .as_ref()
                .is_ok_and(|now| now == old)
            {
                assert!(
                    std::time::Instant::now() < deadline,
                    "child {} still runs",
                    old.pid
                );
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        let err = tree_memory_bytes(root).expect_err("gone");
        assert!(
            matches!(
                err.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidInput
            ),
            "{err:?}"
        );
    }
}

/// t-12005: a tree's CPU time counts what ended in it, as a build's compilers do one after another.
#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
#[allow(clippy::unwrap_used)]
mod tree_cpu_tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_trees_cpu_time_counts_the_processes_that_ended_in_it() {
        // The work is done two levels below the root, and its parent ends too.
        let spin = "i=0; while [ $i -lt 200000 ]; do i=$((i+1)); done";
        let mut child = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                &format!(
                    "/bin/sh -c '/bin/sh -c \"{}\"; :'; echo; read x; exit 0",
                    spin.replace('$', "\\$")
                ),
            ])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let before = children_cpu();
        std::io::Read::read_exact(child.stdout.as_mut().unwrap(), &mut [0]).unwrap();
        let root = child.id();
        assert_eq!(process_tree(root).unwrap().len(), 1, "all others ended");
        let used = tree_used(root).unwrap();
        drop(child.stdin.take());
        // Ended and not collected yet: still told.
        let until = Instant::now() + Duration::from_secs(5);
        while process_identity(root).is_ok() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        let last = process_cpu_usec(root).unwrap();
        child.wait().unwrap();
        let system = children_cpu() - before;
        assert!(used.cpu_usec > 50_000, "{used:?}");
        assert!(last >= used.cpu_usec, "{last} {used:?}");
        // The system's own sum for this child, in another unit: other tests' children may add to it, never take away.
        assert!(last <= system + 1_000, "{last} {system}");
    }

    /// What this process's collected children used, as `getrusage` says it.
    fn children_cpu() -> u64 {
        // SAFETY: an all-zero rusage is a valid out-buffer, and the call only fills it.
        let mut u: libc::rusage = unsafe { std::mem::zeroed() };
        // SAFETY: as above.
        assert_eq!(unsafe { libc::getrusage(libc::RUSAGE_CHILDREN, &mut u) }, 0);
        [u.ru_utime, u.ru_stime]
            .iter()
            .map(|t| t.tv_sec as u64 * 1_000_000 + t.tv_usec as u64)
            .sum()
    }

    /// Not a test: what a reading of a job's tree costs (`--ignored --nocapture`).
    #[test]
    #[ignore = "prints a measurement"]
    fn cost_of_reading_a_tree() {
        let mut child = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                "for i in 1 2 3 4 5 6 7 8 9 10; do sleep 30 & done; wait",
            ])
            .spawn()
            .unwrap();
        while process_tree(child.id()).map_or(0, |t| t.len()) < 11 {
            std::thread::sleep(Duration::from_millis(20));
        }
        for _ in 0..3 {
            let began = Instant::now();
            for _ in 0..200 {
                tree_used(child.id()).unwrap();
            }
            let tree = began.elapsed() / 200;
            let began = Instant::now();
            for _ in 0..10_000 {
                process_cpu_usec(child.id()).unwrap();
            }
            println!(
                "{tree:?} a tree of 11, {:?} its root",
                began.elapsed() / 10_000
            );
        }
        kill_process_tree(&mut child);
        let _ = child.wait();
    }
}

/// t-12071: `kill_process_if_same` on scratch processes only (macOS: the path that signals by audit token).
#[cfg(all(test, target_os = "macos"))]
#[allow(clippy::unwrap_used)]
mod kill_if_same_tests {
    use super::*;
    use std::os::unix::process::{CommandExt, ExitStatusExt};

    /// Kills and reaps the scratch process however the test ends.
    struct Scratch(std::process::Child);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn scratch(own_group: bool) -> Scratch {
        // A shell with a child of its own: for a group leader the child is a member the whole group's end must reach.
        let mut command = std::process::Command::new("/bin/sh");
        command.args(["-c", "sleep 60 & echo $! ; wait"]);
        command.stdout(std::process::Stdio::piped());
        if own_group {
            command.process_group(0);
        }
        Scratch(command.spawn().unwrap())
    }

    /// The member the shell started, read from its first line.
    fn member_of(scratch: &mut Scratch) -> libc::pid_t {
        use std::io::BufRead;
        let out = scratch.0.stdout.take().unwrap();
        let mut line = String::new();
        std::io::BufReader::new(out).read_line(&mut line).unwrap();
        line.trim().parse().unwrap()
    }

    fn alive(pid: libc::pid_t) -> bool {
        // SAFETY: signal 0 only tests that the process exists.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    #[test]
    fn another_identity_is_left_alone_and_the_recorded_one_ends() {
        for own_group in [false, true] {
            let mut scratch = scratch(own_group);
            let member = member_of(&mut scratch);
            let child = &mut scratch.0;
            let mut id = process_identity(child.id()).unwrap();
            let real = id.clone();
            id.started += 1; // a reused pid has another start time
            assert!(!kill_process_if_same(&id).unwrap(), "group {own_group}");
            assert!(child.try_wait().unwrap().is_none(), "group {own_group}");
            assert!(kill_process_if_same(&real).unwrap(), "group {own_group}");
            assert_eq!(
                child.wait().unwrap().signal(),
                Some(libc::SIGKILL),
                "group {own_group}"
            );
            // A leader's whole group ends with it; for a process in another's group only the process itself ends.
            let began = std::time::Instant::now();
            while alive(member) != !own_group {
                assert!(
                    began.elapsed() < std::time::Duration::from_secs(5),
                    "group {own_group}: the member's state is wrong"
                );
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            // SAFETY: the test's own leftover.
            unsafe { libc::kill(member, libc::SIGKILL) };
            // Ended and collected: nothing is left to end.
            assert!(!kill_process_if_same(&real).unwrap(), "group {own_group}");
        }
    }
}

#[cfg(test)]
mod log_line_tests {
    /// t-13529: a line with several values in it is one write, so a slow disk is waited for once.
    #[test]
    fn a_log_line_is_one_write() {
        #[derive(Default)]
        struct Writes(Vec<Vec<u8>>);
        impl std::io::Write for Writes {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.push(b.to_vec());
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut to = Writes::default();
        let line = super::format_at(
            None,
            format_args!("node refused: {} {} {:?}", "n1", 7, ["x", "y"]),
        );
        assert!(super::log_writer::write_line(&mut to, &line).is_ok());
        assert_eq!(to.0, [b"node refused: n1 7 [\"x\", \"y\"]\n".to_vec()]);
        // With its time it is still one write.
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(951_868_799);
        let line = super::format_at(Some(at), format_args!("node silent: {}", "n1"));
        assert!(super::log_writer::write_line(&mut to, &line).is_ok());
        assert_eq!(
            to.0[1..],
            [b"2000-02-29T23:59:59Z node silent: n1\n".to_vec()]
        );
    }

    #[cfg(unix)]
    #[test]
    fn only_the_stream_the_journal_named_is_the_journal() {
        assert!(super::names_stream("8:1234", 8, 1234));
        for other in ["8:1235", "9:1234", "8", "", "8:1234:5", "a:b"] {
            assert!(!super::names_stream(other, 8, 1234), "{other:?}");
        }
    }

    #[test]
    fn a_log_time_is_utc_to_the_second() {
        let at = |s| super::log_time(std::time::UNIX_EPOCH + std::time::Duration::from_secs(s));
        assert_eq!(at(0), "1970-01-01T00:00:00Z");
        assert_eq!(at(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(at(1_798_761_599), "2026-12-31T23:59:59Z");
        assert_eq!(at(1_798_761_600), "2027-01-01T00:00:00Z");
        // A clock before 1970 writes a line all the same.
        let before = std::time::UNIX_EPOCH - std::time::Duration::from_secs(5);
        assert_eq!(super::log_time(before), "1970-01-01T00:00:00Z");
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod awake_tests {
    /// t-14364: the time awake moves on with the time a running process sees and never goes back, also read from many threads.
    #[test]
    fn the_time_awake_moves_on_and_never_goes_back() {
        let first = super::awake();
        std::thread::sleep(std::time::Duration::from_millis(120));
        let later = super::awake();
        assert!(
            later >= first + std::time::Duration::from_millis(80),
            "{first:?} then {later:?}"
        );
        let readers: Vec<_> = (0..4)
            .map(|_| {
                std::thread::spawn(|| {
                    let mut last = super::awake();
                    for _ in 0..2000 {
                        let now = super::awake();
                        assert!(now >= last, "{last:?} then {now:?}");
                        last = now;
                    }
                })
            })
            .collect();
        for r in readers {
            r.join().expect("a reader");
        }
    }
}

/// What [`read_clipboard_png`] found.
#[derive(Clone, PartialEq, Eq)]
pub enum ClipboardPng {
    /// The image's bytes: a PNG by its header, not decoded.
    Png(Vec<u8>),
    /// Nothing, something else, or text beside an image; which of them is not said.
    None,
    /// An image over the caller's limit.
    TooLarge,
}

/// Never the bytes: a clipboard is not for a log.
impl std::fmt::Debug for ClipboardPng {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ClipboardPng::Png(_) => "Png",
            ClipboardPng::None => "None",
            ClipboardPng::TooLarge => "TooLarge",
        })
    }
}

/// Tells `told` of the image key, Alt+V alone, in the application's windows there are now (Linux with GTK 3; ADR-0204): `true` when
/// it goes down, again for each repeat of a held key, and `false` when V comes up, each with the event's own time in milliseconds. A
/// key the page made nothing of is told a second time, with the same time: WebKitGTK hands it back to the window. A key another
/// program sent to the window is not told, and the page gets every key as before. Whether anything is watched: false in a process without GTK 3 and on other systems.
///
/// # Safety
/// Call it on the GTK main thread only; `told` (not `Send`) is called on that thread.
pub unsafe fn watch_image_key(told: Box<dyn Fn(bool, u32)>) -> bool {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: on the GTK main thread, the caller's contract.
        unsafe { gtkclip::watch(told) }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = told;
        false
    }
}

/// Reads one PNG of at most `max` bytes from the clipboard and hands it to `done` (Linux with GTK 3; ADR-0204). The formats the
/// clipboard offers are asked for first: with plain text among them nothing is read. `done` may come late, or not before the program
/// that holds the clipboard answers. Elsewhere it gets [`ClipboardPng::None`] at once.
///
/// # Safety
/// Call it on the GTK main thread only.
pub unsafe fn read_clipboard_png(max: usize, done: Box<dyn FnOnce(ClipboardPng) + Send>) {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: on the GTK main thread, the caller's contract.
        unsafe { gtkclip::read(max, done) }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = max;
        done(ClipboardPng::None);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod patient_write_tests {
    use super::{write_private, write_private_patient};
    use std::time::{Duration, Instant};

    fn dir(name: &str) -> std::path::PathBuf {
        let d =
            std::env::temp_dir().join(format!("agora-plat-patient-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn names(d: &std::path::Path) -> Vec<String> {
        let mut n: Vec<_> = std::fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        n.sort();
        n
    }

    /// The test's own reader, holding `path` as a virus scanner or an indexer may: on Windows shared for read only, so it can be
    /// neither replaced nor removed meanwhile (a plain `std::fs::File` shares delete and keeps nobody out).
    fn hold(path: &std::path::Path) -> std::fs::File {
        let mut open = std::fs::OpenOptions::new();
        open.read(true);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut open, 1);
        open.open(path).unwrap()
    }

    /// t-15520: a file held for a moment is replaced once it is let go, and nothing is left beside it.
    #[test]
    fn a_file_held_for_a_moment_is_replaced_once_it_is_let_go() {
        let d = dir("moment");
        let f = d.join("answer");
        write_private(&f, b"old").unwrap();
        let held = hold(&f);
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        write_private_patient(&f, b"new", Instant::now() + Duration::from_secs(5)).unwrap();
        letting_go.join().unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "new");
        assert_eq!(names(&d), ["answer"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-15520: held past its time, the old file stays whole, the error is the one renaming gave, and no temporary is left. On Windows
    /// [`write_private`] fails the same way at once: the case this helper is for.
    #[test]
    fn a_file_held_past_its_time_stays_whole_and_the_error_comes_back() {
        let d = dir("past");
        let f = d.join("answer");
        write_private(&f, b"old").unwrap();
        let held = hold(&f);
        let once = write_private(&f, b"new");
        let start = Instant::now();
        let patient = write_private_patient(&f, b"newer", start + Duration::from_millis(400));
        let took = start.elapsed();
        drop(held);
        if cfg!(windows) {
            let once = once.unwrap_err();
            let patient = patient.unwrap_err();
            assert!(super::file_held(&once), "{once:?}");
            assert_eq!(patient.raw_os_error(), once.raw_os_error(), "{patient:?}");
            assert!(took >= Duration::from_millis(400), "{took:?}");
            assert!(took < Duration::from_secs(10), "{took:?}");
            assert_eq!(std::fs::read_to_string(&f).unwrap(), "old");
        } else {
            once.unwrap();
            patient.unwrap();
            assert_eq!(std::fs::read_to_string(&f).unwrap(), "newer");
        }
        assert_eq!(names(&d), ["answer"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-17026: on Windows, a durable file held open for a moment (100 ms) is replaced once let go instead of failing at once.
    /// Red before on Windows only (elsewhere `file_held` is false and the rename succeeds without waiting).
    #[test]
    fn a_durable_file_held_for_a_moment_is_replaced_once_let_go() {
        let d = dir("durable-moment");
        let f = d.join("answer");
        super::write_private_durable(&f, b"old").unwrap();
        let held = hold(&f);
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            drop(held);
        });
        super::write_private_durable(&f, b"new").unwrap();
        letting_go.join().unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "new");
        assert_eq!(names(&d), ["answer"]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
