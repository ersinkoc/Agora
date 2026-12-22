//! ADR-0160 option (c): the plan a confined terminal start hands to `agora start-step`, and the descriptors that travel with it.
//!
//! The node starts the step with `posix_spawn` (no fork of the node) and sends, on a unix stream socket that is the step's standard
//! input, one message: a 4-byte length, then the plan's bytes, with the descriptors attached by `SCM_RIGHTS` (the terminal's slave
//! first, then the held folder and the Landlock ruleset when the plan says so). The step applies [`crate::unix::TerminalSteps`] and
//! `exec`s the agent. It answers [`ACCEPTED`] once it has taken the plan; a failure before the agent's `exec` is reported after that
//! on the same socket ([`Report`]), and a socket that closes after [`ACCEPTED`] alone means the agent's `exec` succeeded. With a terminal
//! space of its own (ADR-0151, t-4050) the step sends one more byte before that `exec`, [`crate::linux::OWN_TERMINAL`], with the
//! master of the agent's own terminal attached.
//!
//! The encoding is private to one agora binary and the step it starts (the same file on disk), never a published message: a plan of
//! another version is refused, never guessed at. Its bytes are pinned by `fixtures/start-step-plan-v1.bin`; a change of them is a new
//! version. Version 2 (ADR-0162 (b)) is version 1 with one more descriptor, a login the agent reads instead of its environment, and the
//! name of the variable the step sets to its number: a plan that passes none is still written, byte for byte, as version 1
//! (`fixtures/start-step-plan-pass-v2.bin` pins the other).
use std::ffi::OsString;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;

const MAGIC: &[u8; 4] = b"AGSP";
/// The plan's version when it passes no descriptor: the step refuses any version but this and [`VERSION_PASS`].
pub(crate) const VERSION: u8 = 1;
/// ADR-0162 (b): the version of a plan that passes one descriptor ([`PASS`]), and only of one that does.
pub(crate) const VERSION_PASS: u8 = 2;
/// A plan longer than this is refused unread (the kernel's own limit on a program's arguments and environment is far below it).
pub(crate) const MAX_PLAN: usize = 16 << 20;
/// The descriptors a plan may carry: the slave, the held folder and the ruleset; or a program's three standard streams and the
/// ruleset; then the passed one (ADR-0162 (b)).
pub(crate) const MAX_FDS: usize = 5;

const HELD: u32 = 1 << 0;
const DIE_WITH_PARENT: u32 = 1 << 1;
const NAMESPACES: u32 = 1 << 2;
const NS_TERMINALS: u32 = 1 << 3;
const RULESET: u32 = 1 << 4;
const CPU: u32 = 1 << 5;
const MEMORY: u32 = 1 << 6;
const CWD: u32 = 1 << 7;
/// A program on three standard streams of its own (an adapter's pipes), not a terminal: none of a terminal agent's steps.
const PIPES: u32 = 1 << 8;
/// ADR-0162 (b): one more descriptor travels last, and the plan ends with the variable that names it.
const PASS: u32 = 1 << 9;
/// ADR-0197 (a job, t-11275): a program on pipes at the lowest CPU priority and in the idle I/O class (`linux::lower_priority`).
const BACKGROUND: u32 = 1 << 10;
const KNOWN: u32 = HELD
    | DIE_WITH_PARENT
    | NAMESPACES
    | NS_TERMINALS
    | RULESET
    | CPU
    | MEMORY
    | CWD
    | PIPES
    | PASS
    | BACKGROUND;
/// What a program on pipes never has: its steps are the ruleset, close-on-exec from 3 and, when it is bound to the node
/// (`DIE_WITH_PARENT`, t-10811), the node's watcher only.
const TERMINAL_ONLY: u32 = HELD | NAMESPACES | NS_TERMINALS | CPU | MEMORY;

/// ADR-0151's namespace plan as it travels: the bytes [`crate::linux::NamespacePlan`] holds, made by the node, never again by the step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NamespaceParts {
    pub(crate) uid_map: Vec<u8>,
    pub(crate) gid_map: Vec<u8>,
    pub(crate) shm_options: Vec<u8>,
    pub(crate) terminals: bool,
}

/// What the step does, all of it decided by the node: the step computes nothing of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plan {
    pub(crate) program: OsString,
    pub(crate) args: Vec<OsString>,
    /// The agent's whole environment: the step itself is started with none (a variable of the agent's, such as `LD_PRELOAD`, never
    /// reaches the unconfined step).
    pub(crate) env: Vec<(OsString, OsString)>,
    /// The folder by its path, only when no held folder travels.
    pub(crate) cwd: Option<PathBuf>,
    /// A held folder travels as the second descriptor (F1012).
    pub(crate) held: bool,
    /// A terminal agent: `SIGHUP` when the node's starting thread ends. A program on pipes (t-10811, a flow check): bound to the node
    /// as [`crate::end_with_parent`] binds it on the fork path, the node being the process at the other end of the step's socket.
    pub(crate) die_with_parent: bool,
    pub(crate) limits: crate::ProcessLimits,
    pub(crate) namespaces: Option<NamespaceParts>,
    /// The ruleset's handled rights, when a ruleset travels as the last descriptor.
    pub(crate) ruleset_handled: Option<u64>,
    /// A program on its own standard input, output and error, which travel as the first three descriptors, instead of a terminal
    /// (ADR-0160 step 4, an adapter): no held folder, namespaces or limits; only the ruleset, a session of its own, the binding to
    /// the node when `die_with_parent` says so, and every descriptor from 3 close-on-exec, as the fork path does.
    pub(crate) pipes: bool,
    /// ADR-0162 (b): the variable the step sets to the number of the descriptor that travels last, which stays open in the agent.
    pub(crate) pass: Option<OsString>,
    /// ADR-0197 (a job): the program on pipes runs at the lowest CPU and I/O priority, which all it starts inherits. Pipes only.
    pub(crate) background: bool,
}

/// Why a plan was refused. Each has an exit code of its own, so a refusal is told apart from the agent's own exit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Not a plan, or of another version.
    Version,
    /// Shorter or longer than its own fields say, or over [`MAX_PLAN`].
    Length,
    /// A field that cannot be: an unknown flag, a NUL inside a string, an empty program.
    Malformed,
    /// Not the descriptors the plan names.
    Descriptors,
    /// Standard input is not a unix stream socket: the step was not started by a node.
    NotASocket,
}

impl Refused {
    /// The step's exit code for it, distinct from 127 (a failed step or `exec`) and from the shell's own codes.
    pub(crate) fn exit_code(self) -> u8 {
        match self {
            Self::Version => 120,
            Self::Length => 121,
            Self::Malformed => 122,
            Self::Descriptors => 123,
            Self::NotASocket => 124,
        }
    }
}

impl Plan {
    /// How many descriptors travel with the plan: the slave (or the three standard streams), then the held folder and the ruleset
    /// when present.
    pub(crate) fn descriptors(&self) -> usize {
        let streams = if self.pipes { 3 } else { 1 };
        streams
            + usize::from(self.held)
            + usize::from(self.ruleset_handled.is_some())
            + usize::from(self.pass.is_some())
    }

    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut flags = 0u32;
        let mut set = |on: bool, bit: u32| {
            if on {
                flags |= bit;
            }
        };
        set(self.held, HELD);
        set(self.die_with_parent, DIE_WITH_PARENT);
        set(self.namespaces.is_some(), NAMESPACES);
        set(
            self.namespaces.as_ref().is_some_and(|n| n.terminals),
            NS_TERMINALS,
        );
        set(self.ruleset_handled.is_some(), RULESET);
        set(self.limits.cpu_seconds.is_some(), CPU);
        set(self.limits.memory_bytes.is_some(), MEMORY);
        set(self.cwd.is_some(), CWD);
        set(self.pipes, PIPES);
        set(self.pass.is_some(), PASS);
        set(self.background, BACKGROUND);
        let mut out = Vec::with_capacity(256);
        out.extend_from_slice(MAGIC);
        out.push(if self.pass.is_some() {
            VERSION_PASS
        } else {
            VERSION
        });
        out.extend_from_slice(&flags.to_le_bytes());
        for value in [
            self.limits.cpu_seconds,
            self.limits.memory_bytes,
            self.ruleset_handled,
        ]
        .into_iter()
        .flatten()
        {
            out.extend_from_slice(&value.to_le_bytes());
        }
        if let Some(n) = &self.namespaces {
            bytes(&mut out, &n.uid_map);
            bytes(&mut out, &n.gid_map);
            bytes(&mut out, &n.shm_options);
        }
        if let Some(cwd) = &self.cwd {
            bytes(&mut out, cwd.as_os_str().as_bytes());
        }
        bytes(&mut out, self.program.as_bytes());
        count(&mut out, self.args.len());
        for a in &self.args {
            bytes(&mut out, a.as_bytes());
        }
        count(&mut out, self.env.len());
        for (k, v) in &self.env {
            bytes(&mut out, k.as_bytes());
            bytes(&mut out, v.as_bytes());
        }
        if let Some(name) = &self.pass {
            bytes(&mut out, name.as_bytes());
        }
        out
    }

    /// Reads a whole plan, refusing anything it does not take in full.
    pub(crate) fn decode(input: &[u8]) -> Result<Self, Refused> {
        if input.len() > MAX_PLAN {
            return Err(Refused::Length);
        }
        let mut r = Reader(input);
        if r.take(4)? != MAGIC {
            return Err(Refused::Version);
        }
        let version = r.take(1)?[0];
        if version != VERSION && version != VERSION_PASS {
            return Err(Refused::Version);
        }
        let flags = u32::from_le_bytes(r.array()?);
        // A descriptor is passed in version 2 and only there: each version reads exactly as it is written.
        if (flags & PASS != 0) != (version == VERSION_PASS) {
            return Err(Refused::Malformed);
        }
        // A folder travels either held or by its path, never both: the step does not choose.
        if flags & !KNOWN != 0
            || (flags & NS_TERMINALS != 0 && flags & NAMESPACES == 0)
            || (flags & HELD != 0 && flags & CWD != 0)
            || (flags & PIPES != 0 && flags & TERMINAL_ONLY != 0)
            || (flags & BACKGROUND != 0 && flags & PIPES == 0)
        {
            return Err(Refused::Malformed);
        }
        let on = |bit: u32| flags & bit != 0;
        let mut u64_if = |bit: u32| -> Result<Option<u64>, Refused> {
            Ok(if on(bit) {
                Some(u64::from_le_bytes(r.array()?))
            } else {
                None
            })
        };
        let cpu_seconds = u64_if(CPU)?;
        let memory_bytes = u64_if(MEMORY)?;
        let ruleset_handled = u64_if(RULESET)?;
        let namespaces = if on(NAMESPACES) {
            Some(NamespaceParts {
                uid_map: r.bytes()?.to_vec(),
                gid_map: r.bytes()?.to_vec(),
                shm_options: r.string()?.to_vec(),
                terminals: on(NS_TERMINALS),
            })
        } else {
            None
        };
        let cwd = if on(CWD) {
            Some(PathBuf::from(OsString::from_vec(r.string()?.to_vec())))
        } else {
            None
        };
        let program = r.string()?;
        if program.is_empty() {
            return Err(Refused::Malformed);
        }
        let program = OsString::from_vec(program.to_vec());
        let argc = r.count()?;
        let mut args = Vec::with_capacity(argc.min(4096));
        for _ in 0..argc {
            args.push(OsString::from_vec(r.string()?.to_vec()));
        }
        let envc = r.count()?;
        let mut env = Vec::with_capacity(envc.min(4096));
        for _ in 0..envc {
            let k = r.string()?;
            if k.is_empty() || k.contains(&b'=') {
                return Err(Refused::Malformed);
            }
            let k = OsString::from_vec(k.to_vec());
            env.push((k, OsString::from_vec(r.string()?.to_vec())));
        }
        let pass = if on(PASS) {
            let name = r.string()?;
            if name.is_empty() || name.contains(&b'=') {
                return Err(Refused::Malformed);
            }
            Some(OsString::from_vec(name.to_vec()))
        } else {
            None
        };
        if !r.0.is_empty() {
            return Err(Refused::Length);
        }
        Ok(Self {
            program,
            args,
            env,
            cwd,
            held: on(HELD),
            die_with_parent: on(DIE_WITH_PARENT),
            limits: crate::ProcessLimits {
                cpu_seconds,
                memory_bytes,
            },
            namespaces,
            ruleset_handled,
            pipes: on(PIPES),
            pass,
            background: on(BACKGROUND),
        })
    }
}

fn bytes(out: &mut Vec<u8>, b: &[u8]) {
    count(out, b.len());
    out.extend_from_slice(b);
}

fn count(out: &mut Vec<u8>, n: usize) {
    // A plan over `MAX_PLAN` is refused by the reader, so no length here comes near `u32::MAX`.
    out.extend_from_slice(&u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes());
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Refused> {
        if self.0.len() < n {
            return Err(Refused::Length);
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Refused> {
        let mut a = [0u8; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }
    fn count(&mut self) -> Result<usize, Refused> {
        let n = u32::from_le_bytes(self.array()?) as usize;
        // Every counted item takes at least its own 4-byte length: a count the rest cannot hold is a lie, refused before any
        // allocation is sized by it.
        if n > self.0.len() / 4 + 1 {
            return Err(Refused::Length);
        }
        Ok(n)
    }
    fn bytes(&mut self) -> Result<&'a [u8], Refused> {
        let n = u32::from_le_bytes(self.array()?) as usize;
        self.take(n)
    }
    /// Bytes that become a C string at `exec`: no NUL inside.
    fn string(&mut self) -> Result<&'a [u8], Refused> {
        let b = self.bytes()?;
        if b.contains(&0) {
            return Err(Refused::Malformed);
        }
        Ok(b)
    }
}

/// A unix stream socket pair, both ends close-on-exec from their creation.
pub(crate) fn socket_pair() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0 as RawFd; 2];
    // SAFETY: socketpair fills the two-element array it is given.
    if unsafe {
        libc::socketpair(
            libc::AF_UNIX,
            libc::SOCK_STREAM | libc::SOCK_CLOEXEC,
            0,
            fds.as_mut_ptr(),
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: both descriptors were just made and are owned by no one else.
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
}

/// Sends `plan` with `fds` attached to its first byte (`SCM_RIGHTS`): a 4-byte little-endian length, then the plan.
pub(crate) fn send(socket: &OwnedFd, plan: &[u8], fds: &[RawFd]) -> io::Result<()> {
    if plan.len() > MAX_PLAN || fds.is_empty() || fds.len() > MAX_FDS {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let mut message = Vec::with_capacity(4 + plan.len());
    count(&mut message, plan.len());
    message.extend_from_slice(plan);
    let mut control = [0u64; 8];
    let fd_bytes = std::mem::size_of_val(fds);
    // SAFETY: the header and its control buffer live for the call; CMSG_* compute within the buffer, which is larger than
    // CMSG_SPACE of three descriptors (checked below).
    unsafe {
        let space = libc::CMSG_SPACE(fd_bytes as u32) as usize;
        if space > std::mem::size_of_val(&control) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        let mut sent = 0usize;
        while sent < message.len() {
            let mut iov = libc::iovec {
                iov_base: message[sent..].as_ptr() as *mut libc::c_void,
                iov_len: message.len() - sent,
            };
            let mut header: libc::msghdr = std::mem::zeroed();
            header.msg_iov = &mut iov;
            header.msg_iovlen = 1;
            if sent == 0 {
                header.msg_control = control.as_mut_ptr().cast();
                header.msg_controllen = space as _;
                let cmsg = libc::CMSG_FIRSTHDR(&header);
                (*cmsg).cmsg_level = libc::SOL_SOCKET;
                (*cmsg).cmsg_type = libc::SCM_RIGHTS;
                (*cmsg).cmsg_len = libc::CMSG_LEN(fd_bytes as u32) as _;
                std::ptr::copy_nonoverlapping(
                    fds.as_ptr(),
                    libc::CMSG_DATA(cmsg).cast::<RawFd>(),
                    fds.len(),
                );
            }
            let n = libc::sendmsg(socket.as_raw_fd(), &header, libc::MSG_NOSIGNAL);
            if n < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e);
            }
            sent += n as usize;
        }
    }
    Ok(())
}

/// Receives one plan and its descriptors, each close-on-exec from its arrival (`MSG_CMSG_CLOEXEC`). Refuses a plan over
/// [`MAX_PLAN`], a cut-off one, and descriptors that did not all fit (`MSG_CTRUNC`: those that did are closed).
pub(crate) fn receive(socket: &OwnedFd) -> Result<(Vec<u8>, Vec<OwnedFd>), Refused> {
    let mut head = [0u8; 4];
    let mut control = [0u64; 8];
    let mut fds = Vec::new();
    // SAFETY: the header points at buffers that live for the call; descriptors are taken from the control data only for the
    // length the kernel reports, and owned at once.
    let got = unsafe {
        let mut iov = libc::iovec {
            iov_base: head.as_mut_ptr().cast(),
            iov_len: head.len(),
        };
        let mut header: libc::msghdr = std::mem::zeroed();
        header.msg_iov = &mut iov;
        header.msg_iovlen = 1;
        header.msg_control = control.as_mut_ptr().cast();
        header.msg_controllen = std::mem::size_of_val(&control) as _;
        let n = loop {
            let n = libc::recvmsg(
                socket.as_raw_fd(),
                &mut header,
                libc::MSG_CMSG_CLOEXEC | libc::MSG_WAITALL,
            );
            if n < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            break n;
        };
        // Nothing was received: no control data to look at.
        if n < 0 {
            return Err(Refused::Length);
        }
        let mut cmsg = libc::CMSG_FIRSTHDR(&header);
        while !cmsg.is_null() {
            if (*cmsg).cmsg_level == libc::SOL_SOCKET && (*cmsg).cmsg_type == libc::SCM_RIGHTS {
                let data = libc::CMSG_DATA(cmsg) as *const RawFd;
                // Never past the control buffer, whatever the header says.
                let end = (control.as_ptr() as usize + std::mem::size_of_val(&control))
                    .min(cmsg as usize + (*cmsg).cmsg_len as usize);
                let len = end.saturating_sub(data as usize);
                for i in 0..len / std::mem::size_of::<RawFd>() {
                    fds.push(OwnedFd::from_raw_fd(std::ptr::read_unaligned(data.add(i))));
                }
            }
            cmsg = libc::CMSG_NXTHDR(&header, cmsg);
        }
        if header.msg_flags & libc::MSG_CTRUNC != 0 {
            return Err(Refused::Descriptors);
        }
        n
    };
    if got != 4 {
        return Err(Refused::Length);
    }
    let len = u32::from_le_bytes(head) as usize;
    if len > MAX_PLAN {
        return Err(Refused::Length);
    }
    let mut plan = vec![0u8; len];
    let mut stream = std::fs::File::from(socket.try_clone().map_err(|_| Refused::NotASocket)?);
    stream.read_exact(&mut plan).map_err(|_| Refused::Length)?;
    Ok((plan, fds))
}

/// The descriptors of a taken plan, each checked to be what the plan says it is.
pub(crate) struct Descriptors {
    pub(crate) streams: Streams,
    pub(crate) held: Option<OwnedFd>,
    pub(crate) ruleset: Option<OwnedFd>,
    /// ADR-0162 (b): the descriptor the agent keeps.
    pub(crate) pass: Option<OwnedFd>,
}

/// What the program's standard streams are: a terminal's slave on all three, or three descriptors of their own (input, output,
/// error).
pub(crate) enum Streams {
    Terminal(OwnedFd),
    Pipes([OwnedFd; 3]),
}

impl Streams {
    fn raw(&self) -> Vec<RawFd> {
        match self {
            Self::Terminal(slave) => vec![slave.as_raw_fd()],
            Self::Pipes(fds) => fds.iter().map(AsRawFd::as_raw_fd).collect(),
        }
    }
}

/// Takes a received plan and its descriptors, or refuses them: exactly as many descriptors as the plan names
/// ([`Plan::descriptors`]), the first a terminal (or, for a program on pipes, three open descriptors), the held folder (when it
/// travels) a folder. The ruleset's kind is the kernel's to check: anything else fails its `enforce`, and the agent then does not run.
pub(crate) fn take(bytes: &[u8], fds: Vec<OwnedFd>) -> Result<(Plan, Descriptors), Refused> {
    let plan = Plan::decode(bytes)?;
    if fds.len() != plan.descriptors() {
        return Err(Refused::Descriptors);
    }
    let mut fds = fds.into_iter();
    let streams = if plan.pipes {
        let mut next = || fds.next().ok_or(Refused::Descriptors);
        Streams::Pipes([next()?, next()?, next()?])
    } else {
        let slave = fds.next().ok_or(Refused::Descriptors)?;
        // SAFETY: isatty on a live descriptor.
        if unsafe { libc::isatty(slave.as_raw_fd()) } != 1 {
            return Err(Refused::Descriptors);
        }
        Streams::Terminal(slave)
    };
    let held = if plan.held {
        let fd = fds.next().ok_or(Refused::Descriptors)?;
        // SAFETY: fstat fills the struct it is given.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(fd.as_raw_fd(), &mut st) } != 0
            || st.st_mode & libc::S_IFMT != libc::S_IFDIR
        {
            return Err(Refused::Descriptors);
        }
        Some(fd)
    } else {
        None
    };
    let ruleset = if plan.ruleset_handled.is_some() {
        Some(fds.next().ok_or(Refused::Descriptors)?)
    } else {
        None
    };
    let pass = if plan.pass.is_some() {
        Some(fds.next().ok_or(Refused::Descriptors)?)
    } else {
        None
    };
    Ok((
        plan,
        Descriptors {
            streams,
            held,
            ruleset,
            pass,
        },
    ))
}

/// Whether `fd` is a unix stream socket (the step's standard input when a node started it).
pub(crate) fn is_unix_stream(fd: RawFd) -> bool {
    // SAFETY: getsockopt and getsockname write only into the values given, of the sizes given.
    unsafe {
        let mut kind: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
        if libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_TYPE,
            (&mut kind as *mut libc::c_int).cast(),
            &mut len,
        ) != 0
            || kind != libc::SOCK_STREAM
        {
            return false;
        }
        let mut addr: libc::sockaddr_storage = std::mem::zeroed();
        let mut len = std::mem::size_of::<libc::sockaddr_storage>() as libc::socklen_t;
        libc::getsockname(
            fd,
            (&mut addr as *mut libc::sockaddr_storage).cast(),
            &mut len,
        ) == 0
            && i32::from(addr.ss_family) == libc::AF_UNIX
    }
}

/// What the step tells the node when it stops before the agent's `exec`: a 1-byte stage and the `errno`, 5 bytes in all, after
/// [`ACCEPTED`] when the plan was taken. [`ACCEPTED`] alone, then the socket's end, means the agent's `exec` succeeded (the step's
/// copy of the socket is close-on-exec).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Report {
    pub(crate) stage: Stage,
    pub(crate) errno: i32,
}

/// Where the step stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// The plan or its descriptors were refused.
    Refused(Refused),
    /// A confinement step or the agent's `exec` failed (`errno` says which error, as the fork path's `spawn` would).
    Start,
}

impl Report {
    pub(crate) fn encode(self) -> [u8; 5] {
        let stage = match self.stage {
            Stage::Start => 0,
            Stage::Refused(r) => r.exit_code(),
        };
        let e = self.errno.to_le_bytes();
        [stage, e[0], e[1], e[2], e[3]]
    }

    /// `None` for bytes that are no report (a node then refuses the start: it never takes an unknown answer for success).
    pub(crate) fn decode(b: &[u8]) -> Option<Self> {
        let [stage, e0, e1, e2, e3] = *b else {
            return None;
        };
        let stage = match stage {
            0 => Stage::Start,
            120 => Stage::Refused(Refused::Version),
            121 => Stage::Refused(Refused::Length),
            122 => Stage::Refused(Refused::Malformed),
            123 => Stage::Refused(Refused::Descriptors),
            124 => Stage::Refused(Refused::NotASocket),
            _ => return None,
        };
        Some(Self {
            stage,
            errno: i32::from_le_bytes([e0, e1, e2, e3]),
        })
    }
}

/// The node's half: starts `step` (the agora binary) as `start-step` with `posix_spawn` (no `pre_exec`, an absolute path and an empty
/// environment, so std forks nothing) and sends it `plan` with the slave (or the program's three streams), the held folder and the
/// ruleset. Returns once the agent's
/// `exec` has happened (the socket closed with no report), as std's own `spawn` returns once its child has `exec`ed; a report ends the
/// start, the step is reaped, and nothing ran. The child is the step's process, which became the agent: the node's own child.
/// ADR-0160 Amendment A (t-6584 step 3): [`spawn`] and [`converse`], the halves a start through the holder uses apart (the holder
/// spawns, the node converses).
/// t-10976: `spawned` is told the step's pid (the agent's, once it `exec`s) after the step exists and before its plan is sent: the
/// step runs nothing without its plan, so a node killed before `spawned` returned leaves a step that reads the end of its socket and
/// ends, never an agent of no record.
/// ADR-0197 Amendment A: a `scope` is made in the same moment; without it the step is ended and nothing ran.
#[allow(clippy::too_many_arguments)] // what the step is sent, and the two things done between its start and its plan
pub(crate) fn start(
    step: &std::path::Path,
    plan: &Plan,
    streams: Streams,
    held: Option<RawFd>,
    ruleset: Option<&crate::linux::Ruleset>,
    pass: Option<RawFd>,
    spawned: Option<&crate::SpawnedHook>,
    scope: Option<&crate::JobScope>,
) -> io::Result<(std::process::Child, Option<OwnedFd>)> {
    if descriptors(&streams, held, ruleset, pass).len() != plan.descriptors() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let (ours, theirs) = socket_pair()?;
    let mut child = spawn(step, theirs)?;
    if let Some(hook) = spawned {
        (hook.0)(child.id());
    }
    let scoped = scope.map_or(Ok(()), |s| crate::linux::put_in_job_scope(child.id(), s));
    match scoped.and_then(|()| converse(&ours, plan, streams, held, ruleset, pass)) {
        Ok(own) => Ok((child, own)),
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(e)
        }
    }
}

/// The descriptors that travel with `plan`, in its order: the slave (or the program's three streams), the held folder, the ruleset,
/// the passed one.
fn descriptors(
    streams: &Streams,
    held: Option<RawFd>,
    ruleset: Option<&crate::linux::Ruleset>,
    pass: Option<RawFd>,
) -> Vec<RawFd> {
    let mut fds = streams.raw();
    fds.extend(held);
    fds.extend(ruleset.map(|r| r.parts().0.as_raw_fd()));
    fds.extend(pass);
    fds
}

/// The spawn half of [`start`]: `step start-step` by `posix_spawn` with an empty environment (but for the limit on open files the
/// agent gets back, [`crate::unix::pass_given_files`]), `theirs` (the step's end of its
/// socket) as its standard input and nothing on its output. This process keeps no copy of `theirs`.
pub(crate) fn spawn(step: &std::path::Path, theirs: OwnedFd) -> io::Result<std::process::Child> {
    let mut cmd = std::process::Command::new(step);
    cmd.arg(crate::START_STEP_ARG)
        .env_clear()
        .stdin(std::process::Stdio::from(theirs))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    crate::unix::pass_given_files(&mut cmd);
    let child = cmd.spawn()?;
    drop(cmd); // this process's copy of the step's end: the step's own copies are all that keep it open now
    Ok(child)
}

/// The conversation half of [`start`], over `ours`, this side of the step's socket, whoever started the step (this process, or the
/// holder: ADR-0160 Amendment A): sends `plan` with its descriptors and reads the step's whole answer. `Ok` once the agent's `exec`
/// happened, with the master of its own terminal when the plan gave it a terminal space of its own; `Err` with the step's report, or
/// the send's or the read's error, when nothing ran. It ends no process: the caller ends the step on an error.
pub(crate) fn converse(
    ours: &OwnedFd,
    plan: &Plan,
    streams: Streams,
    held: Option<RawFd>,
    ruleset: Option<&crate::linux::Ruleset>,
    pass: Option<RawFd>,
) -> io::Result<Option<OwnedFd>> {
    let fds = descriptors(&streams, held, ruleset, pass);
    if fds.len() != plan.descriptors() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let bytes = plan.encode();
    let sent = send(ours, &bytes, &fds);
    drop(streams);
    if sent.is_err() {
        // The step reads the plan to its stated length: our end closed for writing, a cut-off plan ends in its refusal report
        // instead of a step that waits for the rest while we wait for its answer.
        // SAFETY: `ours` is an open socket of this process; `shutdown` changes no memory.
        unsafe { libc::shutdown(ours.as_raw_fd(), libc::SHUT_WR) };
    }
    let (read, answer, fds) = read_answer(ours);
    // t-4050: a plan with a terminal space of its own is answered with one more byte (D1, D2): the agent's own terminal, its master
    // attached, or that it stays on the node's pair. Without it, the start failed.
    let terminals = plan.namespaces.as_ref().is_some_and(|n| n.terminals);
    if sent.is_ok() && read.is_ok() {
        if let Some(started) = started(&answer, fds, terminals) {
            return started;
        }
    }
    // Accepted, then a step or the `exec` failed; or refused before that. The step's own report says why, also when our send failed
    // because it ended early; without one, the send's or the read's error. An answer that is neither, or none (a program that is no
    // start step of this version: an older agora on disk ends at its unknown command), is a refused start, never a success.
    let report = read
        .is_ok()
        .then(|| {
            let rest = answer.strip_prefix(&[ACCEPTED]).unwrap_or(&answer);
            let rest = match rest {
                [crate::linux::OWN_TERMINAL | crate::linux::NODE_PAIR, report @ ..]
                    if terminals =>
                {
                    report
                }
                _ => rest,
            };
            Report::decode(rest)
        })
        .flatten();
    Err(match (report, sent, read) {
        (
            Some(Report {
                stage: Stage::Start,
                errno,
            }),
            _,
            _,
        ) => io::Error::from_raw_os_error(errno),
        (
            Some(Report {
                stage: Stage::Refused(r),
                ..
            }),
            _,
            _,
        ) => io::Error::other(StepRefused(r)),
        (None, Err(e), _) | (None, Ok(()), Err(e)) => e,
        (None, Ok(()), Ok(_)) => io::Error::other(StepRefused(Refused::Version)),
    })
}

/// A whole answer that says the agent started: [`ACCEPTED`] alone with no descriptor, or, for a plan with a terminal space of its own
/// (`terminals`), [`ACCEPTED`] and the byte that says which terminal it has ([`crate::linux::start_terminal`]: the master of its own,
/// or the node's pair). `Some(Err)` for such an answer whose terminal is refused; `None` for any other answer (a report, a refusal,
/// [`ACCEPTED`] alone on a terminals plan): a failed start, never a success. Descriptors not taken are closed.
fn started(
    answer: &[u8],
    fds: Vec<OwnedFd>,
    terminals: bool,
) -> Option<io::Result<Option<OwnedFd>>> {
    match (answer, terminals) {
        ([ACCEPTED], false) if fds.is_empty() => Some(Ok(None)),
        ([ACCEPTED, said], true) => {
            Some(crate::linux::start_terminal(*said, fds).map(|t| match t {
                crate::linux::StartTerminal::Own(own) => Some(own),
                crate::linux::StartTerminal::NodePair => None,
            }))
        }
        _ => None,
    }
}

/// The step's whole answer, read to its end (the agent's `exec` closes the step's socket): at most 64 bytes, and every descriptor
/// that came with them (t-4050: the master of the agent's own terminal; the caller checks there is exactly one, and where it belongs).
/// Cut-off descriptors are an error (every one that came is closed).
fn read_answer(socket: &OwnedFd) -> (io::Result<()>, Vec<u8>, Vec<OwnedFd>) {
    let mut answer = Vec::new();
    let mut fds = Vec::new();
    let mut buf = [0u8; 64];
    loop {
        match crate::linux::receive_some(socket.as_raw_fd(), &mut buf, 0) {
            Ok((0, _)) => return (Ok(()), answer, fds),
            Ok((n, more)) => {
                fds.extend(more);
                answer.extend_from_slice(&buf[..n]);
                if answer.len() > 64 {
                    return (Ok(()), answer, fds);
                }
            }
            Err(e) => return (Err(e), answer, fds),
        }
    }
}

/// A start the step refused: the plan or its descriptors were not what this binary takes (another version of agora on disk).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StepRefused(pub(crate) Refused);

impl std::fmt::Display for StepRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the start step refused its plan: {:?}", self.0)
    }
}

impl std::error::Error for StepRefused {}

/// The step's half, `agora start-step`: reads the plan and its descriptors from standard input (a node's socket), applies
/// [`crate::unix::TerminalSteps`] through std's own `exec` (the same order as the fork path's child: the terminal on 0, 1 and 2, the
/// folder, `SIGPIPE` back to its default, the steps, then `execvp` on the agent's `PATH`), and becomes the agent. Returns only when it
/// did not: the exit code, after a report on the socket where there is one. Prints nothing and starts no thread.
pub(crate) fn run() -> u8 {
    if !is_unix_stream(0) {
        return Refused::NotASocket.exit_code();
    }
    // SAFETY: duplicates descriptor 0, close-on-exec, to 3 or above, so the report socket never ends up in the agent.
    let fd = unsafe { libc::fcntl(0, libc::F_DUPFD_CLOEXEC, 3) };
    if fd < 0 {
        return FAILED;
    }
    // SAFETY: just made, owned by no one else.
    let socket = unsafe { OwnedFd::from_raw_fd(fd) };
    let report = become_agent(&socket);
    let bytes = report.encode();
    // SAFETY: send of a live buffer on a live socket; a node that is gone is no one to tell.
    unsafe {
        libc::send(
            socket.as_raw_fd(),
            bytes.as_ptr().cast(),
            bytes.len(),
            libc::MSG_NOSIGNAL,
        );
    }
    match report.stage {
        Stage::Refused(r) => r.exit_code(),
        Stage::Start => FAILED,
    }
}

/// What the step says once it has taken the plan and its descriptors, before it applies anything: the agent's `exec` then closes the
/// socket with nothing more, and a failure before it is reported after this byte.
const ACCEPTED: u8 = 0xa5;

/// The step's exit when a step or the agent's `exec` failed (as a shell's "cannot run").
const FAILED: u8 = 127;

fn become_agent(socket: &OwnedFd) -> Report {
    use std::os::unix::process::CommandExt;
    crate::unix::take_given_files();
    let refused = |r| Report {
        stage: Stage::Refused(r),
        errno: 0,
    };
    let (bytes, fds) = match receive(socket) {
        Ok(got) => got,
        Err(r) => return refused(r),
    };
    let (
        plan,
        Descriptors {
            streams,
            held,
            ruleset,
            pass,
        },
    ) = match take(&bytes, fds) {
        Ok(taken) => taken,
        Err(r) => return refused(r),
    };
    // t-12328: an offline ruleset the step cannot add its socket filter to is reported once the plan is taken, as a start failure.
    let ruleset = ruleset
        .zip(plan.ruleset_handled)
        .map(|(fd, handled)| crate::linux::Ruleset::from_parts(fd, handled))
        .transpose();
    let namespaces = match plan.namespaces {
        Some(parts) => match crate::linux::NamespacePlan::from_parts(parts) {
            Some(n) => Some(n),
            None => return refused(Refused::Malformed),
        },
        None => None,
    };
    let start = |e: io::Error| Report {
        stage: Stage::Start,
        errno: e.raw_os_error().unwrap_or(libc::EINVAL),
    };
    // SAFETY: send of one byte from a live value on a live socket.
    if unsafe {
        libc::send(
            socket.as_raw_fd(),
            [ACCEPTED].as_ptr().cast(),
            1,
            libc::MSG_NOSIGNAL,
        )
    } != 1
    {
        return start(io::Error::last_os_error());
    }
    let ruleset = match ruleset {
        Ok(r) => r,
        Err(e) => return start(e),
    };
    let mut cmd = std::process::Command::new(&plan.program);
    cmd.args(&plan.args)
        .env_clear()
        .envs(plan.env.iter().map(|(k, v)| (k, v)));
    // ADR-0162 (b): the variable names the descriptor by its number here, in the step, which the agent keeps.
    let pass_fd = pass.as_ref().map(AsRawFd::as_raw_fd);
    if let (Some(name), Some(fd)) = (&plan.pass, pass_fd) {
        cmd.env(name, fd.to_string());
    }
    if let Some(cwd) = &plan.cwd {
        cmd.current_dir(cwd);
    }
    let [input, output, error] = match streams {
        Streams::Terminal(slave) => match (slave.try_clone(), slave.try_clone()) {
            (Ok(o), Ok(e)) => [slave, o, e],
            (Err(e), _) | (_, Err(e)) => return start(e),
        },
        Streams::Pipes(fds) => fds,
    };
    cmd.stdin(std::process::Stdio::from(input))
        .stdout(std::process::Stdio::from(output))
        .stderr(std::process::Stdio::from(error));
    if plan.pipes {
        // t-10811: the node is the process that made this step's socket (its peer). Read here, before the program runs: a node gone
        // by then is caught in the program by `getppid`, which is no longer the node.
        let parent = if plan.die_with_parent {
            match crate::unixhold::peer_of(socket.as_raw_fd())
                .ok()
                .and_then(|p| libc::pid_t::try_from(p.pid).ok())
            {
                Some(p) => Some(p),
                None => return refused(Refused::NotASocket),
            }
        } else {
            None
        };
        let background = plan.background;
        // SAFETY: this process is about to `exec` and has one thread; `apply_command_steps` makes async-signal-safe calls only.
        unsafe {
            cmd.pre_exec(move || {
                crate::unix::apply_command_steps(ruleset.as_ref(), pass_fd, parent, background)
            });
        }
    } else {
        let steps = crate::unix::TerminalSteps {
            held: held.as_ref().map(|h| h.as_raw_fd()),
            // t-4050: the master of a terminal made in the agent's terminal space goes back on the step's socket, before the `exec`
            // closes it.
            own_terminal: namespaces
                .as_ref()
                .filter(|n| n.terminals())
                .map(|_| socket.as_raw_fd()),
            namespaces,
            die_with_parent: plan.die_with_parent,
            limits: plan.limits,
            pass: pass_fd,
            ruleset,
        };
        // SAFETY: this process is about to `exec` (std's `exec` runs the step right before `execvp`), it has one thread, and `held`
        // lives until `exec` returns.
        unsafe {
            cmd.pre_exec(move || steps.apply());
        }
    }
    let e = cmd.exec();
    drop(held);
    drop(pass);
    start(e)
}

/// Test only (ADR-0160 Amendment A, t-6584 step 2): the node's half of a confined start through the holder, with no confinement in
/// the plan, so a test can drive a real holder's `StartStep` and `Keep` before the node's own half exists (step 4). It holds what goes
/// beside `StartStep`, in its order (this process's image, the holder's end of the step's socket, then the master or the holder's ends
/// of the agent's stdin, stdout and stderr), and after the holder answered `Spawned` it sends the step a plan made by [`Plan`]'s own
/// encoder, so the bytes are the real format.
#[doc(hidden)]
pub struct HeldStepTest {
    pub beside: Vec<crate::TerminalHandle>,
    ours: OwnedFd,
    /// The agent's ends: the slave, or its stdin, stdout and stderr.
    far: Vec<OwnedFd>,
    master: Option<OwnedFd>,
    terminal: bool,
}

impl HeldStepTest {
    pub fn new(image: &std::path::Path, terminal: bool) -> io::Result<Self> {
        let image: OwnedFd = std::fs::File::open(image)?.into();
        let (ours, theirs) = socket_pair()?;
        let mut beside = vec![
            crate::TerminalHandle { fd: image },
            crate::TerminalHandle { fd: theirs },
        ];
        let (far, master) = if terminal {
            let ws = crate::unix::winsize(80, 24);
            let (master, slave) = crate::linux::open_pty(&ws)?
                .ok_or_else(|| io::Error::from(io::ErrorKind::Unsupported))?;
            beside.push(crate::TerminalHandle {
                fd: master.try_clone()?,
            });
            (vec![slave], Some(master))
        } else {
            let pipe = || -> io::Result<(OwnedFd, OwnedFd)> {
                let mut fds = [0 as RawFd; 2];
                // SAFETY: `fds` is a valid array of two descriptors for `pipe2` to fill.
                if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
                    return Err(io::Error::last_os_error());
                }
                // SAFETY: `pipe2` just made both; each is owned once.
                Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
            };
            let (in_r, in_w) = pipe()?;
            let (out_r, out_w) = pipe()?;
            let (err_r, err_w) = pipe()?;
            beside.push(crate::TerminalHandle { fd: in_w });
            beside.push(crate::TerminalHandle { fd: out_r });
            beside.push(crate::TerminalHandle { fd: err_r });
            (vec![in_r, out_w, err_w], None)
        };
        Ok(Self {
            beside,
            ours,
            far,
            master,
            terminal,
        })
    }

    /// A copy of the master for `Keep` (terminal mode).
    pub fn master(&self) -> io::Result<crate::TerminalHandle> {
        let fd = self
            .master
            .as_ref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?
            .try_clone()?;
        Ok(crate::TerminalHandle { fd })
    }

    /// Sends the step a plan that runs `argv` (no folder, limits, namespaces or ruleset) with `PATH=/usr/bin:/bin`, and reads its
    /// whole answer: `true` when the agent's `exec` happened (the accepted byte alone, then the socket closed).
    pub fn send_plan(&mut self, argv: &[&str]) -> io::Result<bool> {
        let Some((program, args)) = argv.split_first() else {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        };
        let plan = Plan {
            program: (*program).into(),
            args: args.iter().map(|a| (*a).into()).collect(),
            env: vec![("PATH".into(), "/usr/bin:/bin".into())],
            cwd: None,
            held: false,
            die_with_parent: false,
            limits: crate::ProcessLimits::default(),
            namespaces: None,
            ruleset_handled: None,
            pipes: !self.terminal,
            pass: None,
            background: false,
        };
        // What went beside `StartStep` is the holder's now: this side's copies would keep the step's socket (and a pipe agent's
        // stdin) open, so the answer would never end.
        self.beside.clear();
        let fds: Vec<RawFd> = self.far.iter().map(AsRawFd::as_raw_fd).collect();
        send(&self.ours, &plan.encode(), &fds)?;
        // The step has its own copies now; the agent's ends are not kept here.
        self.far.clear();
        let (read, answer, _) = read_answer(&self.ours);
        read?;
        Ok(answer == [ACCEPTED])
    }

    /// Closes this side of the step's socket without a plan: the step refuses and ends.
    pub fn hang_up(&mut self) {
        self.beside.clear();
        // SAFETY: `ours` is an open socket of this process; `shutdown` changes no memory.
        unsafe { libc::shutdown(self.ours.as_raw_fd(), libc::SHUT_RDWR) };
        self.far.clear();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::io::Write;

    /// t-4050 (agora-ac's D2): a plan with a terminal space of its own starts only on [`ACCEPTED`] and the byte saying which terminal
    /// the agent has; [`ACCEPTED`] alone (no master after an acceptance) is a failed start, as is a master for a plan without one.
    #[test]
    fn a_terminals_plan_starts_only_when_the_step_says_which_terminal() {
        use crate::linux::{NODE_PAIR, OWN_TERMINAL};
        let master = || {
            let ws = libc::winsize {
                ws_row: 24,
                ws_col: 80,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            crate::linux::open_pty(&ws).unwrap().expect("TIOCGPTPEER").0
        };
        assert!(matches!(
            started(&[ACCEPTED], vec![], false),
            Some(Ok(None))
        ));
        assert!(matches!(
            started(&[ACCEPTED, OWN_TERMINAL], vec![master()], true),
            Some(Ok(Some(_)))
        ));
        assert!(matches!(
            started(&[ACCEPTED, NODE_PAIR], vec![], true),
            Some(Ok(None))
        ));
        assert!(
            started(&[ACCEPTED], vec![], true).is_none(),
            "no word after an acceptance"
        );
        assert!(
            started(&[ACCEPTED], vec![master()], false).is_none(),
            "a master for a plan without a terminal space"
        );
        assert!(matches!(
            started(&[ACCEPTED, OWN_TERMINAL], vec![], true),
            Some(Err(_))
        ));
        assert!(started(&[ACCEPTED, OWN_TERMINAL, 0], vec![master()], true).is_none());
    }

    /// A terminal plan with no held folder, ruleset or pass: one descriptor (the slave) travels.
    fn one_slave_plan() -> Plan {
        Plan {
            program: "/bin/true".into(),
            args: Vec::new(),
            env: Vec::new(),
            cwd: None,
            held: false,
            die_with_parent: false,
            limits: crate::ProcessLimits::default(),
            namespaces: None,
            ruleset_handled: None,
            pipes: false,
            pass: None,
            background: false,
        }
    }

    fn a_pipe_end() -> OwnedFd {
        let mut fds = [0 as RawFd; 2];
        // SAFETY: `fds` is a valid array of two descriptors for `pipe2` to fill.
        assert_eq!(unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) }, 0);
        // SAFETY: `pipe2` just made both; the write end is closed at once, the read end owned once.
        unsafe {
            libc::close(fds[1]);
            OwnedFd::from_raw_fd(fds[0])
        }
    }

    /// ADR-0160 Amendment A (t-6584 step 3): the conversation half alone, with no process: a step played by a thread takes the plan
    /// and its descriptor, then answers. Accepted-then-closed is a start; a report is that report's error; a plan whose descriptors
    /// do not match it is refused before anything is sent.
    #[test]
    fn the_conversation_reads_the_steps_answer_whoever_started_the_step() {
        let step = |answer: Vec<u8>| {
            let (ours, theirs) = socket_pair().unwrap();
            let played = std::thread::spawn(move || {
                let (bytes, fds) = receive(&theirs).expect("the plan");
                assert_eq!(Plan::decode(&bytes).unwrap(), one_slave_plan());
                assert_eq!(fds.len(), 1, "the slave travelled with it");
                io::Write::write_all(&mut std::fs::File::from(theirs), &answer).unwrap();
            });
            (ours, played)
        };
        let (ours, played) = step(vec![ACCEPTED]);
        let got = converse(
            &ours,
            &one_slave_plan(),
            Streams::Terminal(a_pipe_end()),
            None,
            None,
            None,
        );
        played.join().unwrap();
        assert!(matches!(got, Ok(None)), "{got:?}");

        let refused = Report {
            stage: Stage::Refused(Refused::Descriptors),
            errno: 0,
        }
        .encode();
        let mut answer = vec![ACCEPTED];
        answer.extend_from_slice(&refused);
        let (ours, played) = step(answer);
        let got = converse(
            &ours,
            &one_slave_plan(),
            Streams::Terminal(a_pipe_end()),
            None,
            None,
            None,
        );
        played.join().unwrap();
        let e = got.expect_err("a report is no start");
        assert_eq!(
            e.get_ref().and_then(|e| e.downcast_ref::<StepRefused>()),
            Some(&StepRefused(Refused::Descriptors))
        );

        // One descriptor too many for the plan: nothing is sent, and the step (whoever runs it) is left to its caller.
        let (ours, theirs) = socket_pair().unwrap();
        let got = converse(
            &ours,
            &one_slave_plan(),
            Streams::Terminal(a_pipe_end()),
            Some(a_pipe_end().as_raw_fd()),
            None,
            None,
        );
        assert_eq!(got.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        drop(ours);
        let mut b = [0u8; 1];
        assert_eq!(
            io::Read::read(&mut std::fs::File::from(theirs), &mut b).unwrap(),
            0,
            "nothing was sent"
        );
    }

    fn full() -> Plan {
        Plan {
            program: "claude".into(),
            args: vec![
                "--model".into(),
                "x y".into(),
                OsString::from_vec(vec![0xff, b'a']),
            ],
            env: vec![
                ("PATH".into(), "/usr/bin:/bin".into()),
                ("EMPTY".into(), "".into()),
            ],
            cwd: None,
            held: true,
            die_with_parent: true,
            limits: crate::ProcessLimits {
                cpu_seconds: Some(60),
                memory_bytes: Some(1 << 30),
            },
            namespaces: Some(NamespaceParts {
                uid_map: b"1000 1000 1\n".to_vec(),
                gid_map: b"1000 1000 1\n".to_vec(),
                shm_options: b"mode=1777,size=268435456".to_vec(),
                terminals: true,
            }),
            ruleset_handled: Some(0x1fff),
            pipes: false,
            pass: None,
            background: false,
        }
    }

    fn bare() -> Plan {
        Plan {
            program: "/bin/sh".into(),
            args: Vec::new(),
            env: Vec::new(),
            cwd: Some("/work/wt".into()),
            held: false,
            die_with_parent: false,
            limits: crate::ProcessLimits::default(),
            namespaces: None,
            ruleset_handled: None,
            pipes: false,
            pass: None,
            background: false,
        }
    }

    /// An adapter's plan (ADR-0160 step 4): its three streams and a ruleset, nothing of a terminal's.
    fn piped() -> Plan {
        Plan {
            program: "/usr/bin/codex-acp".into(),
            args: vec!["--stdio".into()],
            env: vec![
                ("HOME".into(), "/home/u".into()),
                ("PATH".into(), "/usr/bin:/bin".into()),
            ],
            cwd: Some("/work/wt".into()),
            held: false,
            die_with_parent: false,
            limits: crate::ProcessLimits::default(),
            namespaces: None,
            ruleset_handled: Some(0x1fff),
            pipes: true,
            pass: None,
            background: false,
        }
    }

    #[test]
    fn a_plan_comes_back_as_it_was_sent() {
        for plan in [full(), bare(), piped()] {
            assert_eq!(Plan::decode(&plan.encode()), Ok(plan.clone()));
        }
        assert_eq!(full().descriptors(), 3);
        assert_eq!(bare().descriptors(), 1);
    }

    /// The bytes of version 1 are fixed: a change of the encoding is a new version, never a silent one.
    #[test]
    fn version_one_is_pinned_by_its_fixture() {
        let fixture = include_bytes!("../fixtures/start-step-plan-v1.bin");
        assert_eq!(full().encode(), fixture);
        assert_eq!(Plan::decode(fixture), Ok(full()));
    }

    #[test]
    fn anything_not_taken_in_full_is_refused() {
        let good = full().encode();
        // Another version, or no plan at all.
        let mut other = good.clone();
        other[4] = VERSION_PASS + 1;
        assert_eq!(Plan::decode(&other), Err(Refused::Version));
        assert_eq!(Plan::decode(b"#!/bin/sh\n"), Err(Refused::Version));
        // Every cut-off length, and a byte too many.
        for n in 0..good.len() {
            assert!(
                Plan::decode(&good[..n]).is_err(),
                "a plan cut at {n} was taken"
            );
        }
        let mut long = good.clone();
        long.push(0);
        assert_eq!(Plan::decode(&long), Err(Refused::Length));
        // An unknown flag, and terminals without namespaces.
        let mut flag = good.clone();
        flag[5 + 3] |= 0x80;
        assert_eq!(Plan::decode(&flag), Err(Refused::Malformed));
        let mut ns = bare();
        ns.namespaces = None;
        let mut b = ns.encode();
        b[5] |= NS_TERMINALS as u8;
        assert_eq!(Plan::decode(&b), Err(Refused::Malformed));
        // A NUL inside an argument, an empty program, a variable name with `=`.
        let mut nul = bare();
        nul.args = vec!["a\0b".into()];
        assert_eq!(Plan::decode(&nul.encode()), Err(Refused::Malformed));
        let mut empty = bare();
        empty.program = OsString::new();
        assert_eq!(Plan::decode(&empty.encode()), Err(Refused::Malformed));
        let mut eq = bare();
        eq.env = vec![("A=B".into(), "c".into())];
        assert_eq!(Plan::decode(&eq.encode()), Err(Refused::Malformed));
        // A count the rest cannot hold is refused before anything is sized by it.
        let mut lie = bare().encode();
        let at = lie.len() - 8;
        lie[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(Plan::decode(&lie), Err(Refused::Length));
        assert_eq!(Plan::decode(&vec![0u8; MAX_PLAN + 1]), Err(Refused::Length));
    }

    #[test]
    fn a_report_reads_back_and_no_unknown_answer_is_taken() {
        for stage in [
            Stage::Start,
            Stage::Refused(Refused::Version),
            Stage::Refused(Refused::Length),
            Stage::Refused(Refused::Malformed),
            Stage::Refused(Refused::Descriptors),
            Stage::Refused(Refused::NotASocket),
        ] {
            let r = Report {
                stage,
                errno: libc::EACCES,
            };
            assert_eq!(Report::decode(&r.encode()), Some(r));
        }
        assert_eq!(Report::decode(&[1, 0, 0, 0, 0]), None);
        assert_eq!(Report::decode(&[0, 0, 0, 0]), None);
        assert_eq!(Report::decode(&[0, 0, 0, 0, 0, 0]), None);
    }

    fn cloexec(fd: RawFd) -> bool {
        // SAFETY: F_GETFD on a live descriptor.
        unsafe { libc::fcntl(fd, libc::F_GETFD) & libc::FD_CLOEXEC != 0 }
    }

    /// The descriptors arrive with the plan, each close-on-exec from its arrival, and name what was sent.
    #[test]
    fn descriptors_travel_with_the_plan_and_arrive_close_on_exec() {
        let (node, step) = socket_pair().unwrap();
        assert!(cloexec(node.as_raw_fd()) && cloexec(step.as_raw_fd()));
        assert!(is_unix_stream(step.as_raw_fd()));
        let dir = std::env::temp_dir();
        let held = std::fs::File::open(&dir).unwrap();
        let (r, mut w) = {
            let (a, b) = socket_pair().unwrap();
            (a, std::fs::File::from(b))
        };
        // A plan larger than one socket buffer, so it arrives in parts after its descriptors.
        let mut plan = bare();
        plan.env = (0..4000)
            .map(|i| (format!("V{i}").into(), "x".repeat(100).into()))
            .collect();
        let bytes = plan.encode();
        assert!(bytes.len() > 300_000);
        let sender = {
            let bytes = bytes.clone();
            let fds = [r.as_raw_fd(), held.as_raw_fd()];
            let node = node.try_clone().unwrap();
            let held = held.try_clone().unwrap();
            let r = r.try_clone().unwrap();
            std::thread::spawn(move || {
                let _keep = (held, r);
                send(&node, &bytes, &fds).unwrap();
            })
        };
        let (got, fds) = receive(&step).unwrap();
        sender.join().unwrap();
        assert_eq!(got, bytes);
        assert_eq!(fds.len(), 2);
        assert!(fds.iter().all(|f| cloexec(f.as_raw_fd())));
        // The first is the socket's other end: what is written here comes out there.
        w.write_all(b"ping").unwrap();
        let mut back = [0u8; 4];
        std::fs::File::from(fds[0].try_clone().unwrap())
            .read_exact(&mut back)
            .unwrap();
        assert_eq!(&back, b"ping");
        // The second is the same folder.
        let same = |a: RawFd, b: RawFd| {
            // SAFETY: fstat fills the struct it is given.
            let (mut x, mut y): (libc::stat, libc::stat) =
                unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
            unsafe {
                libc::fstat(a, &mut x) == 0
                    && libc::fstat(b, &mut y) == 0
                    && (x.st_dev, x.st_ino) == (y.st_dev, y.st_ino)
            }
        };
        assert!(same(fds[1].as_raw_fd(), held.as_raw_fd()));
    }

    /// More descriptors than the receiver takes: refused, and none of them left open in the receiver.
    #[test]
    fn descriptors_that_did_not_fit_are_refused() {
        let (node, step) = socket_pair().unwrap();
        // A file of this test's own, so the count below is not another test's (the tests run in threads of one process).
        let mark = std::env::temp_dir().join(format!("agora-step-ctrunc-{}", std::process::id()));
        std::fs::write(&mark, b"").unwrap();
        let file = std::fs::File::open(&mark).unwrap();
        let open = || {
            std::fs::read_dir("/proc/self/fd")
                .unwrap()
                .filter_map(|e| std::fs::read_link(e.ok()?.path()).ok())
                .filter(|p| *p == mark)
                .count()
        };
        // 30 descriptors overflow the receiver's control buffer (room for a few).
        let fds: Vec<RawFd> = (0..30).map(|_| file.as_raw_fd()).collect();
        let mut message = Vec::new();
        count(&mut message, 1);
        message.push(7);
        // SAFETY: as in `send`, with a control buffer sized for the 30 descriptors.
        unsafe {
            let mut control = vec![0u64; 64];
            let mut iov = libc::iovec {
                iov_base: message.as_ptr() as *mut libc::c_void,
                iov_len: message.len(),
            };
            let mut header: libc::msghdr = std::mem::zeroed();
            header.msg_iov = &mut iov;
            header.msg_iovlen = 1;
            header.msg_control = control.as_mut_ptr().cast();
            header.msg_controllen = libc::CMSG_SPACE((fds.len() * 4) as u32) as _;
            let cmsg = libc::CMSG_FIRSTHDR(&header);
            (*cmsg).cmsg_level = libc::SOL_SOCKET;
            (*cmsg).cmsg_type = libc::SCM_RIGHTS;
            (*cmsg).cmsg_len = libc::CMSG_LEN((fds.len() * 4) as u32) as _;
            std::ptr::copy_nonoverlapping(
                fds.as_ptr(),
                libc::CMSG_DATA(cmsg).cast::<RawFd>(),
                fds.len(),
            );
            assert!(libc::sendmsg(node.as_raw_fd(), &header, 0) > 0);
        }
        // Those that did arrive are closed: only this test's own descriptor of the file is left.
        assert_eq!(receive(&step).err(), Some(Refused::Descriptors));
        assert_eq!(open(), 1);
        let _ = std::fs::remove_file(&mark);
    }

    /// Exactly the descriptors the plan names, of the kinds it names, or nothing is taken.
    #[test]
    fn only_the_descriptors_the_plan_names_are_taken() {
        let pty = crate::linux::open_pty(&libc::winsize {
            ws_row: 24,
            ws_col: 80,
            ws_xpixel: 0,
            ws_ypixel: 0,
        })
        .unwrap()
        .expect("this kernel makes terminal pairs");
        let slave = || pty.1.try_clone().unwrap();
        let folder = || OwnedFd::from(std::fs::File::open(std::env::temp_dir()).unwrap());
        let file = || OwnedFd::from(std::fs::File::open("/dev/null").unwrap());
        let mut plan = bare();
        plan.cwd = None;
        plan.held = true;
        plan.ruleset_handled = Some(1);
        let bytes = plan.encode();
        assert_eq!(plan.descriptors(), 3);
        let taken = take(&bytes, vec![slave(), folder(), file()]).unwrap();
        assert!(taken.1.held.is_some() && taken.1.ruleset.is_some());
        // Two for three, four for three.
        assert_eq!(
            take(&bytes, vec![slave(), folder()]).err(),
            Some(Refused::Descriptors)
        );
        assert_eq!(
            take(&bytes, vec![slave(), folder(), file(), file()]).err(),
            Some(Refused::Descriptors)
        );
        // Not a terminal first; not a folder second.
        assert_eq!(
            take(&bytes, vec![file(), folder(), file()]).err(),
            Some(Refused::Descriptors)
        );
        assert_eq!(
            take(&bytes, vec![slave(), file(), file()]).err(),
            Some(Refused::Descriptors)
        );
    }

    #[test]
    fn a_plan_on_pipes_is_pinned_by_its_fixture_and_has_none_of_a_terminals_steps() {
        let fixture = include_bytes!("../fixtures/start-step-plan-pipes-v1.bin");
        assert_eq!(piped().encode(), fixture);
        assert_eq!(Plan::decode(fixture), Ok(piped()));
        assert_eq!(piped().descriptors(), 4);
        let mut no_rules = piped();
        no_rules.ruleset_handled = None;
        assert_eq!(no_rules.descriptors(), 3);
        // A held folder, namespaces or limits never travel with pipes (the binding to the node does, t-10811: the test below).
        let mut held = piped();
        held.cwd = None;
        held.held = true;
        let mut ns = piped();
        ns.namespaces = full().namespaces;
        let mut cpu = piped();
        cpu.limits.cpu_seconds = Some(1);
        let mut memory = piped();
        memory.limits.memory_bytes = Some(1);
        for plan in [held, ns, cpu, memory] {
            assert_eq!(
                Plan::decode(&plan.encode()),
                Err(Refused::Malformed),
                "{plan:?}"
            );
        }
    }

    /// t-11275: a job (ADR-0197) is the pipes plan with `BACKGROUND`, still version 1, pinned by a fixture of its own (one flag bit more
    /// than the pipes fixture). Never with a terminal's plan.
    #[test]
    fn a_background_plan_on_pipes_is_pinned_by_its_fixture_and_never_a_terminals() {
        let fixture = include_bytes!("../fixtures/start-step-plan-pipes-background-v1.bin");
        let mut job = piped();
        job.background = true;
        assert_eq!(job.encode(), fixture);
        assert_eq!(Plan::decode(fixture), Ok(job));
        assert_eq!(fixture[MAGIC.len()], VERSION);
        let plain = include_bytes!("../fixtures/start-step-plan-pipes-v1.bin");
        let flags =
            |b: &[u8]| u32::from_le_bytes(b[MAGIC.len() + 1..MAGIC.len() + 5].try_into().unwrap());
        assert_eq!(flags(fixture), flags(plain) | BACKGROUND);
        let mut terminal = bare();
        terminal.background = true;
        assert_eq!(Plan::decode(&terminal.encode()), Err(Refused::Malformed));
    }

    /// t-10811: a program on pipes bound to the node (a flow check) is the pipes plan with `DIE_WITH_PARENT`, still version 1, pinned
    /// by a fixture of its own; before t-10811 the step refused that flag with pipes. Still never with a held folder, namespaces or
    /// limits.
    #[test]
    fn a_plan_on_pipes_bound_to_the_node_is_pinned_by_its_fixture() {
        let fixture = include_bytes!("../fixtures/start-step-plan-pipes-parent-v1.bin");
        let mut bound = piped();
        bound.die_with_parent = true;
        assert_eq!(bound.encode(), fixture);
        assert_eq!(Plan::decode(fixture), Ok(bound.clone()));
        assert_eq!(fixture[MAGIC.len()], VERSION);
        // The one flag more than the plain pipes plan.
        let plain = include_bytes!("../fixtures/start-step-plan-pipes-v1.bin");
        let flags =
            |b: &[u8]| u32::from_le_bytes(b[MAGIC.len() + 1..MAGIC.len() + 5].try_into().unwrap());
        assert_eq!(flags(fixture), flags(plain) | DIE_WITH_PARENT);
        let mut ns = bound.clone();
        ns.namespaces = full().namespaces;
        let mut cpu = bound;
        cpu.limits.cpu_seconds = Some(1);
        for plan in [ns, cpu] {
            assert_eq!(
                Plan::decode(&plan.encode()),
                Err(Refused::Malformed),
                "{plan:?}"
            );
        }
    }

    #[test]
    fn a_plan_on_pipes_takes_three_streams_and_a_terminal_plan_still_wants_a_terminal() {
        let file = || OwnedFd::from(std::fs::File::open("/dev/null").unwrap());
        let bytes = piped().encode();
        let taken = take(&bytes, vec![file(), file(), file(), file()]).unwrap();
        assert!(matches!(taken.1.streams, Streams::Pipes(_)) && taken.1.ruleset.is_some());
        assert_eq!(
            take(&bytes, vec![file(), file(), file()]).err(),
            Some(Refused::Descriptors)
        );
        assert_eq!(
            take(&bytes, vec![file(), file(), file(), file(), file()]).err(),
            Some(Refused::Descriptors)
        );
        // The same descriptors for a terminal plan: the first is no terminal.
        let mut terminal = bare();
        terminal.ruleset_handled = Some(1);
        assert_eq!(
            take(&terminal.encode(), vec![file(), file()]).err(),
            Some(Refused::Descriptors)
        );
    }

    #[test]
    fn four_descriptors_travel_with_a_plan() {
        let (node, step) = socket_pair().unwrap();
        let files: Vec<OwnedFd> = (0..4)
            .map(|_| OwnedFd::from(std::fs::File::open("/dev/null").unwrap()))
            .collect();
        let raw: Vec<RawFd> = files.iter().map(AsRawFd::as_raw_fd).collect();
        send(&node, &piped().encode(), &raw).unwrap();
        let (bytes, fds) = receive(&step).unwrap();
        assert_eq!(bytes, piped().encode());
        assert_eq!(fds.len(), 4);
    }

    /// ADR-0162 (b): a plan that passes a descriptor is version 2, pinned by its own fixture (version 1 with the flag and the name);
    /// one that passes none is still version 1, byte for byte.
    #[test]
    fn a_passing_plan_is_version_two_and_pinned_by_its_fixture() {
        let fixture = include_bytes!("../fixtures/start-step-plan-pass-v2.bin");
        let mut passing = full();
        passing.pass = Some("AGORA_TEST_LOGIN_FD".into());
        assert_eq!(passing.encode(), fixture);
        assert_eq!(passing.encode()[4], VERSION_PASS);
        assert_eq!(Plan::decode(fixture), Ok(passing.clone()));
        assert_eq!(passing.descriptors(), full().descriptors() + 1);
        assert_eq!(
            full().encode(),
            include_bytes!("../fixtures/start-step-plan-v1.bin")
        );
        let mut piped_passing = piped();
        piped_passing.pass = Some("X".into());
        assert_eq!(piped_passing.descriptors(), 5);
        assert_eq!(Plan::decode(&piped_passing.encode()), Ok(piped_passing));
    }

    /// The flag and the version say the same thing, and the name is a variable's name: anything else is refused.
    #[test]
    fn a_pass_flag_without_its_version_or_a_bad_name_is_refused() {
        let mut passing = bare();
        passing.pass = Some("LOGIN_FD".into());
        let good = passing.encode();
        let mut as_v1 = good.clone();
        as_v1[4] = VERSION;
        assert_eq!(Plan::decode(&as_v1), Err(Refused::Malformed));
        let mut v2_no_flag = bare().encode();
        v2_no_flag[4] = VERSION_PASS;
        assert_eq!(Plan::decode(&v2_no_flag), Err(Refused::Malformed));
        for name in ["", "A=B", "A\0B"] {
            let mut bad = bare();
            bad.pass = Some(name.into());
            assert!(Plan::decode(&bad.encode()).is_err(), "{name:?} was taken");
        }
        for n in 0..good.len() {
            assert!(Plan::decode(&good[..n]).is_err(), "cut at {n} was taken");
        }
    }

    /// The passed descriptor travels last and is taken as such; one short or one too many is refused.
    #[test]
    fn the_passed_descriptor_is_taken_last() {
        let file = || OwnedFd::from(std::fs::File::open("/dev/null").unwrap());
        let mut plan = piped();
        plan.pass = Some("LOGIN_FD".into());
        let bytes = plan.encode();
        let last = file();
        let raw = last.as_raw_fd();
        let taken = take(&bytes, vec![file(), file(), file(), file(), last]).unwrap();
        assert_eq!(taken.1.pass.as_ref().map(AsRawFd::as_raw_fd), Some(raw));
        assert!(taken.1.ruleset.is_some());
        assert_eq!(
            take(&bytes, vec![file(), file(), file(), file()]).err(),
            Some(Refused::Descriptors)
        );
        let (node, step) = socket_pair().unwrap();
        let five: Vec<OwnedFd> = (0..5).map(|_| file()).collect();
        let raw: Vec<RawFd> = five.iter().map(AsRawFd::as_raw_fd).collect();
        send(&node, &bytes, &raw).unwrap();
        let (got, fds) = receive(&step).unwrap();
        assert_eq!((got, fds.len()), (bytes, 5));
    }

    #[test]
    fn a_folder_travels_held_or_by_its_path_never_both() {
        let mut both = bare();
        both.held = true;
        assert!(both.cwd.is_some());
        assert_eq!(Plan::decode(&both.encode()), Err(Refused::Malformed));
    }

    #[test]
    fn a_pipe_or_a_file_is_not_a_node_socket() {
        let file = std::fs::File::open("/dev/null").unwrap();
        assert!(!is_unix_stream(file.as_raw_fd()));
        let (r, _w) = std::io::pipe().unwrap();
        assert!(!is_unix_stream(r.as_raw_fd()));
    }
}
