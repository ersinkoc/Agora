//! Process inspection through `/proc`.

use std::fs;
use std::io;
use std::path::PathBuf;

pub(crate) const COMMON_PROGRAM_FOLDERS: &[&str] = &[
    "~/.local/bin",
    "~/bin",
    "~/.cargo/bin",
    "~/.npm-global/bin",
    "~/.bun/bin",
    "~/.deno/bin",
    "~/go/bin",
    "~/.volta/bin",
    "/usr/local/bin",
    "/snap/bin",
];

/// ADR-0193: the socket option that caps a TCP socket's unsent bytes in the kernel.
pub(crate) const TCP_NOTSENT_LOWAT: libc::c_int = libc::TCP_NOTSENT_LOWAT;

/// A new terminal pair (master, slave) with both sides close-on-exec from their creation, sized `ws`: `posix_openpt` with
/// `O_CLOEXEC`, and the slave from the master itself (`TIOCGPTPEER`, Linux 4.13), never looked up by its path. `openpty` makes both
/// sides without the flag and they were marked a moment later, under a lock that only terminal starts take: a program another thread
/// started meanwhile with std's `posix_spawn` (a `git`) kept the agent's terminal open for its whole life (t-3337: 62 of 5,000 such
/// starts beside a thread starting terminals). `Ok(None)` when the kernel does not know `TIOCGPTPEER`: the caller makes the pair as
/// before.
pub(crate) fn open_pty(
    ws: &libc::winsize,
) -> io::Result<Option<(std::os::fd::OwnedFd, std::os::fd::OwnedFd)>> {
    use crate::unix::cvt;
    use std::os::fd::{FromRawFd, OwnedFd};
    // SAFETY: a plain call with integer flags; the descriptor is owned at once below.
    let m = cvt(unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC) })?;
    // SAFETY: `posix_openpt` returned a fresh descriptor that nothing else owns.
    let master = unsafe { OwnedFd::from_raw_fd(m) };
    // SAFETY: plain calls on the master this function owns.
    cvt(unsafe { libc::grantpt(m) })?;
    // SAFETY: as above.
    cvt(unsafe { libc::unlockpt(m) })?;
    // SAFETY: an ioctl on the master this function owns, with integer flags.
    let s = unsafe {
        libc::ioctl(
            m,
            libc::TIOCGPTPEER as _,
            libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC,
        )
    };
    if s < 0 {
        let e = io::Error::last_os_error();
        return match e.raw_os_error() {
            Some(libc::ENOTTY) | Some(libc::EINVAL) => Ok(None),
            _ => Err(e),
        };
    }
    // SAFETY: the ioctl returned a fresh descriptor that nothing else owns.
    let slave = unsafe { OwnedFd::from_raw_fd(s) };
    // SAFETY: an ioctl on the master with a valid pointer to `ws`, which outlives the call.
    cvt(unsafe { libc::ioctl(m, libc::TIOCSWINSZ as _, ws) })?;
    Ok(Some((master, slave)))
}

/// See [`crate::command`]: the file `execvp` would run for the bare name `program` with `path` as its `PATH`, when that is certain
/// here. Like `execvp`, a folder of that name, a file this process may not run, and a folder that is missing or not open to it are
/// passed over. `None` for a name with a slash, for a folder that is not absolute (the child's own folder decides it), for a file
/// `execvp` would hand to `/bin/sh` (neither `#!` nor ELF), for any other refusal, and when no folder has it: the caller then starts
/// the name as before, and a missing program fails as before.
pub(crate) fn program_on_path(program: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    use std::io::Read;
    use std::os::unix::ffi::OsStrExt;
    if program.is_empty() || program.contains('/') {
        return None;
    }
    for dir in std::env::split_paths(path) {
        if !dir.is_absolute() {
            return None;
        }
        let file = dir.join(program);
        match fs::metadata(&file) {
            Ok(meta) if meta.is_file() => {}
            Ok(_) => continue,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound
                        | io::ErrorKind::NotADirectory
                        | io::ErrorKind::PermissionDenied
                ) =>
            {
                continue
            }
            Err(_) => return None,
        }
        let c = std::ffi::CString::new(file.as_os_str().as_bytes()).ok()?;
        // SAFETY: a valid NUL-terminated path; `access` only reads it.
        if unsafe { libc::access(c.as_ptr(), libc::X_OK) } != 0 {
            continue;
        }
        let mut head = [0u8; 4];
        let read = fs::File::open(&file)
            .and_then(|mut f| f.read(&mut head))
            .ok()?;
        let head = &head[..read];
        return (head.starts_with(b"#!") || head == b"\x7fELF").then_some(file);
    }
    None
}

pub(crate) fn stats(pid: u32) -> io::Result<crate::ProcessStats> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "unexpected /proc format");
    // statm: size resident shared ... (in pages)
    let statm = fs::read_to_string(format!("/proc/{pid}/statm"))?;
    let pages: u64 = statm
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .ok_or_else(bad)?;
    // SAFETY: sysconf has no preconditions.
    let page = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).unwrap_or(4096);
    let ticks_per_s = u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).unwrap_or(100);
    // stat: after the last ')': state ppid pgrp session tty tpgid flags minflt cminflt majflt cmajflt utime stime
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let rest = &stat[stat.rfind(')').ok_or_else(bad)? + 1..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    let ticks: u64 = [11, 12]
        .iter()
        .map(|i| f.get(*i).and_then(|v| v.parse::<u64>().ok()))
        .sum::<Option<u64>>()
        .ok_or_else(bad)?;
    Ok(crate::ProcessStats {
        rss_bytes: pages * page,
        cpu_seconds: ticks as f64 / ticks_per_s.max(1) as f64,
    })
}

/// The CPU time in microseconds of process `pid` and of every process below it that ended and was collected (`cutime`, `cstime`: a parent
/// takes over what its child used and had taken over itself). One that ended and is not collected yet still answers.
pub(crate) fn cpu_with_ended_usec(pid: u32) -> io::Result<u64> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "malformed /proc stat");
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    // After the last ')', as in `stats`: utime stime cutime cstime are 11 to 14.
    let rest = &stat[stat.rfind(')').ok_or_else(bad)? + 1..];
    let ticks: u64 = rest
        .split_whitespace()
        .skip(11)
        .take(4)
        .map(|v| v.parse::<u64>().ok())
        .sum::<Option<u64>>()
        .ok_or_else(bad)?;
    // SAFETY: sysconf has no preconditions.
    let per_s = u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).unwrap_or(100);
    Ok(ticks.saturating_mul(1_000_000) / per_s.max(1))
}

pub(crate) fn name(pid: u32) -> io::Result<String> {
    let comm = fs::read_to_string(format!("/proc/{pid}/comm"))?;
    Ok(comm.trim_end_matches('\n').to_string())
}

/// ADR-0196 D2: the arguments of a process, from `/proc/<pid>/cmdline`, which holds them and never the environment (that is
/// `/proc/<pid>/environ`, never opened here). Reads at most what [`crate::browsers::MAX_ARGS`] strings of [`crate::browsers::MAX_ARG_BYTES`]
/// need.
pub(crate) fn arguments(pid: u32) -> io::Result<Vec<String>> {
    use std::io::Read as _;
    let limit = (crate::browsers::MAX_ARGS * (crate::browsers::MAX_ARG_BYTES + 1)) as u64;
    let mut raw = Vec::new();
    fs::File::open(format!("/proc/{pid}/cmdline"))?
        .take(limit)
        .read_to_end(&mut raw)?;
    Ok(crate::browsers::split_cmdline(&raw))
}

pub(crate) fn cwd(pid: u32) -> io::Result<PathBuf> {
    fs::read_link(format!("/proc/{pid}/cwd"))
}

/// Parent pid from `/proc/<pid>/stat`: the field after the last `)` (the name may contain parentheses).
/// See [`crate::descends_from`]: the parent of a process, from `/proc/<pid>/stat`.
pub(crate) fn parent(pid: u32) -> Option<u32> {
    ppid(pid)
}

fn ppid(pid: u32) -> Option<u32> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_whitespace().nth(1)?.parse().ok()
}

pub(crate) fn children(pid: u32) -> io::Result<Vec<u32>> {
    let mut out = Vec::new();
    for entry in fs::read_dir("/proc")? {
        let Ok(entry) = entry else { continue };
        let Some(child) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        if ppid(child) == Some(pid) {
            out.push(child);
        }
    }
    out.sort_unstable();
    Ok(out)
}

/// t-11228: every process's children from one pass over `/proc`, each `/proc/<pid>/stat` read once ([`crate::ProcessTable`]).
pub(crate) struct Table(std::collections::HashMap<u32, Vec<u32>>);

pub(crate) fn table() -> io::Result<Table> {
    let mut kids: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    for entry in fs::read_dir("/proc")? {
        let Ok(entry) = entry else { continue };
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        if let Some(parent) = ppid(pid) {
            kids.entry(parent).or_default().push(pid);
        }
    }
    for k in kids.values_mut() {
        k.sort_unstable();
    }
    Ok(Table(kids))
}

/// See [`crate::process_clock`]: the clock and the unit `/proc/<pid>/stat` gives a start time in.
pub(crate) fn clock() -> Option<u64> {
    // SAFETY: an all-zero timespec is a valid buffer for the kernel to fill.
    let mut now: libc::timespec = unsafe { std::mem::zeroed() };
    // SAFETY: a live timespec; `sysconf` takes a name and touches no memory.
    let (r, hz) = unsafe {
        (
            libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut now),
            libc::sysconf(libc::_SC_CLK_TCK),
        )
    };
    let hz = u64::try_from(hz).ok().filter(|h| r == 0 && *h > 0)?;
    let (secs, nanos) = (
        u64::try_from(now.tv_sec).ok()?,
        u64::try_from(now.tv_nsec).ok()?,
    );
    Some(secs * hz + nanos * hz / 1_000_000_000)
}

/// See [`crate::sleep_counting_ms`].
pub(crate) fn sleep_counting_ms() -> Option<u64> {
    // SAFETY: an all-zero timespec is a valid buffer for the kernel to fill.
    let mut now: libc::timespec = unsafe { std::mem::zeroed() };
    // SAFETY: a live timespec.
    if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut now) } != 0 {
        return None;
    }
    let (secs, nanos) = (
        u64::try_from(now.tv_sec).ok()?,
        u64::try_from(now.tv_nsec).ok()?,
    );
    Some(secs * 1_000 + nanos / 1_000_000)
}

impl Table {
    /// Every process of the reading.
    pub(crate) fn pids(&self) -> impl Iterator<Item = u32> + '_ {
        self.0.values().flatten().copied()
    }

    /// [`children`] as the reading found them.
    pub(crate) fn children(&self, pid: u32) -> io::Result<Vec<u32>> {
        Ok(self.0.get(&pid).cloned().unwrap_or_default())
    }
}

// ---- Landlock (ADR-0047): file-system confinement the kernel enforces on a process and everything it starts ----

const SYS_LANDLOCK_CREATE_RULESET: libc::c_long = 444;
const SYS_LANDLOCK_ADD_RULE: libc::c_long = 445;
const SYS_LANDLOCK_RESTRICT_SELF: libc::c_long = 446;
const CREATE_RULESET_VERSION: libc::c_ulong = 1;
const RULE_PATH_BENEATH: libc::c_int = 1;
/// The first version's rights: execute, write/read file, read dir, remove, make (char, dir, reg, sock, fifo, block, sym).
const ALL_FS: u64 = (1 << 13) - 1;
const READ_FILE_FS: u64 = 1 << 2;
const READ_FS: u64 = 1 | READ_FILE_FS | (1 << 3);
/// Moving or linking a file into another folder (ABI 2). Not handled, every such move is refused, even inside `write`.
const REFER_FS: u64 = 1 << 13;
/// `truncate(2)` and opening with `O_TRUNC` (ABI 3). Not handled, a file anywhere can be cut to nothing.
const TRUNCATE_FS: u64 = 1 << 14;
/// `LANDLOCK_ACCESS_FS_RESOLVE_UNIX` (ABI 9, Linux 7.1): connecting or sending to a unix socket by its path, when its server was made
/// outside the process's own domain (ADR-0083). Granted only below [`crate::Sandbox::sockets`], never by a read or write grant.
const RESOLVE_UNIX_FS: u64 = 1 << 16;
/// The first Landlock version that has [`RESOLVE_UNIX_FS`].
const ABI_RESOLVE_UNIX: libc::c_long = 9;
/// What applies to a file rather than a directory: execute, write, read and truncate.
const FILE_FS: u64 = 1 | (1 << 1) | (1 << 2) | TRUNCATE_FS;

/// `LANDLOCK_SCOPE_ABSTRACT_UNIX_SOCKET` (ABI 6): no connecting to an abstract unix socket made outside the domain.
const SCOPE_ABSTRACT_UNIX_SOCKET: u64 = 1;
/// `LANDLOCK_SCOPE_SIGNAL` (ABI 6): no signal to a process outside the domain. Set on every confined start, whatever its sockets: a
/// confined agent signals only what it started itself, never the node, the holder, another agent or the person's processes (G017).
const SCOPE_SIGNAL: u64 = 2;
/// The first Landlock version that has scopes.
const ABI_SCOPES: libc::c_long = 6;
/// `LANDLOCK_ACCESS_NET_BIND_TCP` and `LANDLOCK_ACCESS_NET_CONNECT_TCP` (ABI 4): listening on and connecting to a TCP port. Handled with
/// no port rule, every port is refused, this machine's (localhost) too: the kernel's rules name ports, never addresses (t-10728).
const NET_BIND_TCP: u64 = 1;
const NET_CONNECT_TCP: u64 = 1 << 1;
/// The first Landlock version that has network rights.
const ABI_NET: libc::c_long = 4;

/// The kernel's attribute: file rights, network rights (ABI 4, handled for `worktree-offline`) and scopes (ABI 6). The kernel takes a
/// shorter struct from an older program, so only the fields this start sets are passed: up to the network rights on ABI 4 and 5.
#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
    handled_access_net: u64,
    scoped: u64,
}

#[repr(C, packed)]
struct PathBeneath {
    allowed_access: u64,
    parent_fd: i32,
}

/// The kernel's Landlock version (ABI), or a value below 1 when Landlock is off.
fn abi_version() -> libc::c_long {
    // SAFETY: the version query takes a null attribute and size 0.
    unsafe {
        libc::syscall(
            SYS_LANDLOCK_CREATE_RULESET,
            std::ptr::null::<RulesetAttr>(),
            0usize,
            CREATE_RULESET_VERSION,
        )
    }
}

/// True when the running kernel has Landlock switched on.
pub(crate) fn sandbox_supported() -> bool {
    abi_version() >= 1
}

/// The rights to files a ruleset handles on a kernel with Landlock version `abi`: the ones a later version added only where the kernel
/// knows them, and [`RESOLVE_UNIX_FS`] only for a start that confines its sockets (handled and not granted, a right is refused).
fn handled_fs(abi: libc::c_long, confine_sockets: bool) -> u64 {
    let mut all = ALL_FS;
    if abi >= 2 {
        all |= REFER_FS;
    }
    if abi >= 3 {
        all |= TRUNCATE_FS;
    }
    if abi >= ABI_RESOLVE_UNIX && confine_sockets {
        all |= RESOLVE_UNIX_FS;
    }
    all
}

/// True when the kernel can refuse connecting to a unix socket by its path (Landlock ABI 9, Linux 7.1).
pub(crate) fn refuses_path_sockets() -> bool {
    abi_version() >= ABI_RESOLVE_UNIX
}

/// True when the kernel can refuse connecting to an abstract unix socket made outside a sandbox (Landlock ABI 6, Linux 6.12). Sockets
/// that are files need a newer one ([`refuses_path_sockets`]).
pub(crate) fn scopes_abstract_sockets() -> bool {
    abi_version() >= ABI_SCOPES
}

/// t-10728, t-12328: true when this machine can keep a confined process off the network as `worktree-offline` asks: Landlock refuses
/// every TCP connection and every port the process binds with `bind` (ABI 4, Linux 6.7; a socket that listens without `bind` still gets a port),
/// and a seccomp filter of this build's architecture refuses every other network socket ([`offline_filter`]), with the two answers
/// it gives available. Unix and netlink sockets stay.
pub(crate) fn refuses_network() -> bool {
    abi_version() >= ABI_NET && offline_filter().is_some() && seccomp_answers()
}

/// See [`crate::open_files_of`].
pub(crate) fn open_files_of(pid: u32) -> Option<(u64, u64)> {
    let limits = std::fs::read_to_string(format!("/proc/{pid}/limits")).ok()?;
    let line = limits
        .lines()
        .find_map(|l| l.strip_prefix("Max open files"))?;
    let soft = match line.split_whitespace().next()? {
        "unlimited" => u64::MAX,
        n => n.parse().ok()?,
    };
    let open = std::fs::read_dir(format!("/proc/{pid}/fd")).ok()?.count();
    Some((open as u64, soft))
}

/// Whether the kernel takes a seccomp filter that ends a process or refuses a call (`SECCOMP_GET_ACTION_AVAIL`, Linux 4.14). A kernel
/// without seccomp filters, or a process an outer filter keeps from asking, answers no: `worktree-offline` is then refused.
fn seccomp_answers() -> bool {
    [libc::SECCOMP_RET_KILL_PROCESS, libc::SECCOMP_RET_ERRNO]
        .iter()
        .all(|action| {
            // SAFETY: the action is read through a valid pointer to a u32 for the call; nothing is installed.
            unsafe {
                libc::syscall(
                    libc::SYS_seccomp,
                    libc::SECCOMP_GET_ACTION_AVAIL as libc::c_ulong,
                    0 as libc::c_ulong,
                    action as *const u32,
                ) == 0
            }
        })
}

/// t-12328: the audit architecture of the programs this build runs, which a seccomp filter must check before it reads a syscall
/// number (another architecture's numbers mean other calls).
#[cfg(target_arch = "x86_64")]
const AUDIT_ARCH_NATIVE: u32 = 0xC000_003E;
#[cfg(target_arch = "aarch64")]
const AUDIT_ARCH_NATIVE: u32 = 0xC000_00B7;

/// t-12328 (ADR-0047 `worktree-offline`): Landlock refuses TCP only (ABI 4; up to ABI 8 it has no right for any other socket), so an
/// offline start also gets this seccomp program. It refuses, with `EACCES` as Landlock does (TCP Fast Open included: measured on
/// Linux 7.0, Landlock refuses `sendto(MSG_FASTOPEN)` and `TCP_FASTOPEN_CONNECT` as it refuses `connect`):
/// - (ending the process instead, `SECCOMP_RET_KILL_PROCESS`) every call of another architecture (a 32-bit program, whose socket
///   calls have other numbers), and on x86_64 every x32 call;
/// - `io_uring_setup`, as an io_uring makes sockets (`IORING_OP_SOCKET`) that the filter never sees;
/// - `socket` and `socketpair` of any family but unix, netlink, IPv4 and IPv6, and an IPv4 or IPv6 one that is not a TCP stream
///   (UDP, ICMP, raw, SCTP, multipath TCP): what stays is a TCP socket, which Landlock refuses every connection and every port bound with `bind`, unix
///   sockets (the agent's own mesh socket, a local model's) and netlink (this machine's addresses and routes).
///
/// Every other call is allowed. `None` on an architecture this filter is not written for: the start is then refused.
fn offline_filter() -> Option<Vec<libc::sock_filter>> {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    {
        // `struct seccomp_data`: nr (u32) at 0, arch (u32) at 4, ip (u64) at 8, args (u64 each) from 16. Both architectures are
        // little-endian, so an argument's low 32 bits (an int: family, type, protocol) are at its own offset.
        const NR: u32 = 0;
        const ARCH: u32 = 4;
        const fn arg(i: u32) -> u32 {
            16 + 8 * i
        }
        fn op(code: u32, k: u32, jt: u8, jf: u8) -> libc::sock_filter {
            libc::sock_filter {
                // Every BPF opcode fits in 16 bits.
                code: code as u16,
                jt,
                jf,
                k,
            }
        }
        let load = |at: u32| op(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, at, 0, 0);
        let is =
            |k: u32, jt: u8, jf: u8| op(libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K, k, jt, jf);
        let allow = op(libc::BPF_RET | libc::BPF_K, libc::SECCOMP_RET_ALLOW, 0, 0);
        let deny = op(
            libc::BPF_RET | libc::BPF_K,
            libc::SECCOMP_RET_ERRNO | (libc::EACCES as u32 & libc::SECCOMP_RET_DATA),
            0,
            0,
        );
        // agent-249: a refused `exit_group` could leave a program spinning, so another architecture's calls end the process.
        let kill = op(
            libc::BPF_RET | libc::BPF_K,
            libc::SECCOMP_RET_KILL_PROCESS,
            0,
            0,
        );
        let mut p = vec![load(ARCH), is(AUDIT_ARCH_NATIVE, 1, 0), kill, load(NR)];
        #[cfg(target_arch = "x86_64")]
        {
            // `__X32_SYSCALL_BIT`: an x32 call carries the same architecture with this bit set in its number.
            p.push(op(
                libc::BPF_JMP | libc::BPF_JGE | libc::BPF_K,
                0x4000_0000,
                0,
                1,
            ));
            p.push(kill);
        }
        p.extend([
            is(libc::SYS_io_uring_setup as u32, 0, 1),
            deny,
            is(libc::SYS_socket as u32, 2, 0),
            is(libc::SYS_socketpair as u32, 1, 0),
            allow,
            // The family.
            load(arg(0)),
            is(libc::AF_UNIX as u32, 0, 1),
            allow,
            is(libc::AF_NETLINK as u32, 0, 1),
            allow,
            is(libc::AF_INET as u32, 2, 0),
            is(libc::AF_INET6 as u32, 1, 0),
            deny,
            // The type, without SOCK_NONBLOCK and SOCK_CLOEXEC (`SOCK_TYPE_MASK`).
            load(arg(1)),
            op(libc::BPF_ALU | libc::BPF_AND | libc::BPF_K, 0xf, 0, 0),
            is(libc::SOCK_STREAM as u32, 1, 0),
            deny,
            // The protocol: the stream's default (TCP) or TCP by name.
            load(arg(2)),
            is(0, 1, 0),
            is(libc::IPPROTO_TCP as u32, 0, 1),
            allow,
            deny,
        ]);
        Some(p)
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        None
    }
}

/// A ruleset made before the fork, so the child only has to apply it (async-signal-safe calls only).
pub(crate) struct Ruleset {
    fd: std::os::fd::OwnedFd,
    /// t-12328: under `worktree-offline`, the seccomp program that refuses every network socket but a TCP one ([`offline_filter`]).
    filter: Option<Vec<libc::sock_filter>>,
    pub(crate) git_config: Option<PathBuf>,
    /// The file rights this ruleset handles (a rule may grant only these).
    handled: u64,
}

/// `folder`: the folder a start holds (F1012). Entries at or below its path are opened through the held folder, never by the path, so
/// they name the folder the process starts in even when the path led elsewhere for a moment while the rules were made (F1022).
/// `spelled`: the caller's own spelling of that folder's path (the start's `cwd`), when it named the folder through a link (an alias
/// the hold resolved): entries at or below that spelling are the held folder's too (Codex review of F1022).
pub(crate) fn ruleset(
    sb: &crate::Sandbox,
    folder: Option<&crate::HeldFolder>,
    spelled: Option<&std::path::Path>,
) -> io::Result<Ruleset> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let abi = abi_version();
    if abi < 1 {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this kernel has no Landlock",
        ));
    }
    // The rights later versions added are handled where the kernel knows them, so `write` alone may truncate and move files.
    let all = handled_fs(abi, sb.confine_sockets);
    // ADR-0083: a socket is reached only through `sockets`; a write grant (`/tmp`, where a tmux server listens) does not give it.
    let write = all & !RESOLVE_UNIX_FS;
    let sockets: &[PathBuf] = if all & RESOLVE_UNIX_FS != 0 {
        &sb.sockets
    } else {
        &[]
    };
    // t-10728 (ADR-0047 `worktree-offline`): no TCP at all, never a start that only seems offline on a kernel without the rights.
    if sb.offline && abi < ABI_NET {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this kernel cannot refuse network connections (Landlock ABI 4)",
        ));
    }
    // t-12328: and no other network socket, which Landlock has no right for; never an offline start that only refuses TCP.
    let filter = match offline_filter() {
        Some(filter) if sb.offline && seccomp_answers() => Some(filter),
        _ if sb.offline => {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "this machine cannot refuse network sockets other than TCP (seccomp)",
            ))
        }
        _ => None,
    };
    let scope = sb.confine_sockets && abi >= ABI_SCOPES;
    let attr = RulesetAttr {
        handled_access_fs: all,
        handled_access_net: if sb.offline {
            NET_BIND_TCP | NET_CONNECT_TCP
        } else {
            0
        },
        scoped: if scope { SCOPE_ABSTRACT_UNIX_SOCKET } else { 0 }
            | if abi >= ABI_SCOPES { SCOPE_SIGNAL } else { 0 },
    };
    let attr_size = if abi >= ABI_SCOPES {
        std::mem::size_of::<RulesetAttr>()
    } else if sb.offline {
        2 * std::mem::size_of::<u64>()
    } else {
        std::mem::size_of::<u64>()
    };
    // SAFETY: a valid attribute pointer and its size; the result is a new descriptor (close-on-exec) or -1.
    let fd = unsafe {
        libc::syscall(
            SYS_LANDLOCK_CREATE_RULESET,
            &attr as *const RulesetAttr,
            attr_size,
            0 as libc::c_ulong,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the kernel returned a fresh descriptor that nothing else owns.
    let set = unsafe { OwnedFd::from_raw_fd(fd as i32) };
    let closed = closed_places(&sb.closed, &sb.closed_links_ok)?;
    let git_config = sb.git_config_file();
    let mut granted_git_config = None;
    for (paths, rights) in [
        (sb.read.as_slice(), READ_FS),
        (sb.write.as_slice(), write),
        (sockets, RESOLVE_UNIX_FS),
        (git_config.as_slice(), READ_FILE_FS),
    ] {
        for p in paths {
            let file_only = rights == READ_FILE_FS;
            let below = folder.and_then(|h| {
                // The most specific spelling: one that lies inside the held folder (a link there) is resolved by the hold, never
                // opened again below the folder.
                let rel = [Some(h.path.as_path()), spelled]
                    .into_iter()
                    .flatten()
                    .filter_map(|at| p.strip_prefix(at).ok())
                    .min_by_key(|rel| rel.components().count())?;
                Some((h, rel))
            });
            let opened = match below {
                _ if file_only => {
                    use std::os::unix::fs::OpenOptionsExt;
                    std::fs::OpenOptions::new()
                        .read(true)
                        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                        .open(p)
                }
                Some((held, rel)) => open_below(held, rel),
                None => {
                    use std::os::unix::fs::OpenOptionsExt;
                    std::fs::OpenOptions::new()
                        .read(true)
                        .custom_flags(libc::O_PATH)
                        .open(p)
                }
            };
            // A path that does not exist on this machine confines nothing; skip it.
            let Ok(f) = opened else {
                continue;
            };
            let metadata = match f.metadata() {
                Ok(m) => m,
                Err(_) if file_only => continue,
                Err(e) => return Err(e),
            };
            // #1150: what is checked is the descriptor the rule is made from, wherever its path led when it was opened.
            {
                use std::os::unix::fs::MetadataExt;
                if closed.around.contains(&(metadata.dev(), metadata.ino())) {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        crate::SandboxRefusal::ProtectedPathReachable,
                    ));
                }
            }
            // #1146: and one below a closed folder must be spelled there (or lie where a user may link to).
            led_below(&f, metadata.is_dir(), p, &closed)?;
            if file_only {
                use std::os::unix::fs::MetadataExt;
                if !metadata.is_file() || metadata.nlink() != 1 {
                    continue;
                }
            }
            let rights = if metadata.is_dir() {
                rights
            } else {
                rights & (FILE_FS | RESOLVE_UNIX_FS)
            };
            let rule = PathBeneath {
                allowed_access: rights,
                parent_fd: f.as_raw_fd(),
            };
            // SAFETY: valid ruleset descriptor, rule type and a pointer to a live rule.
            let r = unsafe {
                libc::syscall(
                    SYS_LANDLOCK_ADD_RULE,
                    set.as_raw_fd(),
                    RULE_PATH_BENEATH,
                    &rule as *const PathBeneath,
                    0 as libc::c_uint,
                )
            };
            if r < 0 {
                if file_only {
                    continue;
                }
                return Err(io::Error::last_os_error());
            }
            if file_only {
                granted_git_config = Some(p.clone());
            }
        }
    }
    Ok(Ruleset {
        fd: set,
        filter,
        git_config: granted_git_config,
        handled: all,
    })
}

/// #1150: the places no grant may be, as (device, inode): each of `closed`, and every folder above it as it is spelled (a link on the
/// way included), each where it leads now; then every folder above where it really is and above its name's folder (a link in its
/// place), up to `/`. A path that does not exist yet counts from its nearest existing folder. The node checked the grants by name
/// before the start; [`ruleset`] compares the descriptor each rule is made from with these, so a grant swapped for a link in between
/// (into the node's folder) refuses the start instead of granting where the link leads. Folders are climbed with `..` from an opened
/// folder; only a file's own folder is opened again, by the path its descriptor names (`/proc/self/fd`). Anything but a missing
/// component (no access, a loop of links, a file on the way, a climb that does not end) refuses the start: it fails closed.
/// Also each closed folder where it leads now with its two spellings (as given and where it really is), and where each of
/// `links_ok` leads now (one that cannot be opened, or that is a closed path or a folder above one, is no exception), for
/// [`led_below`].
fn closed_places(closed: &[PathBuf], links_ok: &[PathBuf]) -> io::Result<Closed> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let unresolved = || {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            crate::SandboxRefusal::ProtectedPathUnresolved,
        )
    };
    // `None`: the path does not exist (only that); any other failure is an error.
    let open = |p: &std::path::Path| -> io::Result<Option<std::fs::File>> {
        match std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_CLOEXEC)
            .open(p)
        {
            Ok(f) => Ok(Some(f)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(unresolved()),
        }
    };
    let id = |f: &std::fs::File| -> io::Result<(u64, u64, bool)> {
        let m = f.metadata().map_err(|_| unresolved())?;
        Ok((m.dev(), m.ino(), m.is_dir()))
    };
    let mut out: Vec<(u64, u64)> = Vec::new();
    let mut folders: Vec<((u64, u64), [PathBuf; 2])> = Vec::new();
    let record = |out: &mut Vec<(u64, u64)>, place: (u64, u64)| {
        if !out.contains(&place) {
            out.push(place);
        }
    };
    for p in closed {
        // A relative path (a `--data` given so) is taken from the node's folder, as everything else the node opens by it.
        let p = std::path::absolute(p).map_err(|_| unresolved())?;
        // By name: the path and every folder above it as spelled (the node's check compares names too).
        for a in p.ancestors() {
            if let Some(f) = open(a)? {
                let (dev, ino, _) = id(&f)?;
                record(&mut out, (dev, ino));
            }
        }
        // A folder: what lies below it must be spelled there (#1146).
        if let Some(f) = open(&p)? {
            let (dev, ino, dir) = id(&f)?;
            if dir {
                let real = opened_path(&f).map_err(|_| unresolved())?;
                folders.push(((dev, ino), [p.clone(), real]));
            }
        }
        // Where it leads: from the path, and from its name's folder, climbed to `/`.
        for start in std::iter::once(p.as_path()).chain(p.parent()) {
            let mut found = None;
            for a in start.ancestors() {
                if let Some(f) = open(a)? {
                    found = Some(f);
                    break;
                }
            }
            let mut at = found.ok_or_else(unresolved)?;
            let (dev, ino, dir) = id(&at)?;
            if !dir {
                // A file (the control token): itself, then the folder it really is in.
                record(&mut out, (dev, ino));
                let real = opened_path(&at).map_err(|_| unresolved())?;
                let parent = real.parent().ok_or_else(unresolved)?;
                at = open(parent)?.ok_or_else(unresolved)?;
            }
            // Bounded: a path of at most PATH_MAX bytes has fewer folders than that. A climb that does not reach `/` refuses.
            let mut top = false;
            for _ in 0..libc::PATH_MAX {
                let (dev, ino, _) = id(&at)?;
                record(&mut out, (dev, ino));
                let up = open_dotdot(&at).map_err(|_| unresolved())?;
                let (up_dev, up_ino, _) = id(&up)?;
                if (up_dev, up_ino) == (dev, ino) {
                    top = true;
                    break;
                }
                at = up;
            }
            if !top {
                return Err(unresolved());
            }
        }
    }
    let links_ok = links_ok
        .iter()
        .filter_map(|p| {
            let f = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC)
                .open(p)
                .ok()?;
            let m = f.metadata().ok()?;
            // One that is a closed path or a folder above one (`--worktrees` set to the node's home) is no exception: it would
            // open the whole closed folder to a link.
            Some((m.dev(), m.ino())).filter(|place| !out.contains(place))
        })
        .collect();
    Ok(Closed {
        around: out,
        folders,
        links_ok,
    })
}

/// See [`closed_places`].
struct Closed {
    /// Each closed path and every folder above it: no grant may be one of these.
    around: Vec<(u64, u64)>,
    /// Each closed folder, with its path as given and where it really is.
    folders: Vec<((u64, u64), [PathBuf; 2])>,
    /// The folders below a closed one a grant may lead into through a link (`Sandbox::closed_links_ok`).
    links_ok: Vec<(u64, u64)>,
}

/// #1146: refuses a grant whose opened file or folder lies below one of the closed folders unless its path (`spelled`) is spelled
/// below that folder, as given or where it really is (the node names its own openings there by their own path), or what was opened
/// lies in one of the folders a user may link into. The node checked the same by name before the start; this compares what was
/// opened, so a grant swapped for a link into the node's folders in between refuses the start. Climbed with `..` from the opened
/// folder (a file: from the folder it really is in, `/proc/self/fd`); a climb that fails or does not end refuses: it fails closed.
/// Spellings are compared as written (a `..` in a grant's path is not folded), so a grant spelled `<data>/../worktrees/x` counts
/// as spelled elsewhere: refused, never let through. A file outside that is a second name (hard link) of one below a closed folder
/// is judged by the name `/proc` gives; a confined agent cannot make one (Landlock's refer right is missing there).
fn led_below(
    f: &std::fs::File,
    dir: bool,
    spelled: &std::path::Path,
    closed: &Closed,
) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    if closed.folders.is_empty() {
        return Ok(());
    }
    let unresolved = || {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            crate::SandboxRefusal::ProtectedPathUnresolved,
        )
    };
    let id = |f: &std::fs::File| -> io::Result<(u64, u64)> {
        let m = f.metadata().map_err(|_| unresolved())?;
        Ok((m.dev(), m.ino()))
    };
    let spelled = std::path::absolute(spelled).map_err(|_| unresolved())?;
    let mut at = if dir {
        f.try_clone().map_err(|_| unresolved())?
    } else {
        let real = opened_path(f).map_err(|_| unresolved())?;
        let parent = real.parent().ok_or_else(unresolved)?;
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC)
            .open(parent)
            .map_err(|_| unresolved())?
    };
    // Bounded as in `closed_places`.
    for _ in 0..libc::PATH_MAX {
        let here = id(&at)?;
        if closed.links_ok.contains(&here) {
            return Ok(());
        }
        if let Some((_, names)) = closed.folders.iter().find(|(place, _)| *place == here) {
            let spelled_below = names.iter().any(|name| {
                spelled.strip_prefix(name).is_ok_and(|rest| {
                    !rest
                        .components()
                        .any(|c| matches!(c, std::path::Component::ParentDir))
                })
            });
            if !spelled_below {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    crate::SandboxRefusal::ProtectedPathReachable,
                ));
            }
        }
        let up = open_dotdot(&at).map_err(|_| unresolved())?;
        if id(&up)? == here {
            return Ok(());
        }
        at = up;
    }
    Err(unresolved())
}

/// The folder above `dir` (`..` opened from its descriptor, as a place only).
fn open_dotdot(dir: &std::fs::File) -> io::Result<std::fs::File> {
    use std::os::fd::{AsRawFd, FromRawFd};
    // SAFETY: a live directory descriptor and a NUL-terminated name; the result is a new descriptor or -1.
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            c"..".as_ptr(),
            libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the kernel returned a fresh descriptor that nothing else owns.
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

/// F1022: `rel` (empty: the folder itself) opened from the held folder's handle, as a place only (`O_PATH`, which Landlock takes and
/// which needs no read permission on it).
fn open_below(held: &crate::HeldFolder, rel: &std::path::Path) -> io::Result<std::fs::File> {
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;
    if rel.as_os_str().is_empty() {
        return held.dir.try_clone();
    }
    let name = std::ffi::CString::new(rel.as_os_str().as_bytes())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: a live directory descriptor and a NUL-terminated relative name; the result is a new descriptor or -1.
    let fd = unsafe {
        libc::openat(
            held.dir.as_raw_fd(),
            name.as_ptr(),
            libc::O_PATH | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the kernel returned a fresh descriptor that nothing else owns.
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

/// See [`crate::HeldFolder::open`]: the folder opened as a place only (`O_PATH|O_DIRECTORY`). That needs search permission on the
/// folders above it and none on the folder itself, so a folder the user may enter but not list can be held too (Codex review of
/// F1021); everything a held folder is used for works on it: `fchdir`, `/proc/self/fd`, `openat` below it, and Landlock rules.
pub(crate) fn open_held_dir(path: &std::path::Path) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_DIRECTORY)
        .open(path)
}

/// t-12328: the bit of the handled rights a start step's plan carries (ADR-0160) that says the ruleset is an offline one, so the step
/// installs [`offline_filter`] too. Landlock's file rights end far below it (bit 16 at ABI 9), and the plan is private to one binary
/// and the step it starts, so an existing plan's bytes are unchanged.
const OFFLINE_PART: u64 = 1 << 63;

impl Ruleset {
    /// ADR-0160: a ruleset made in the node, as the start step receives it: its descriptor and the rights it handles, with
    /// [`OFFLINE_PART`] when it is an offline one. The generated Git file travels in the agent's environment, not here.
    pub(crate) fn from_parts(fd: std::os::fd::OwnedFd, handled: u64) -> io::Result<Self> {
        let filter = if handled & OFFLINE_PART != 0 {
            // The node checked the same before it sent the plan; a step that cannot filter refuses rather than start online.
            Some(
                offline_filter()
                    .filter(|_| seccomp_answers())
                    .ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::Unsupported,
                            "this machine cannot refuse network sockets other than TCP (seccomp)",
                        )
                    })?,
            )
        } else {
            None
        };
        Ok(Self {
            fd,
            filter,
            git_config: None,
            handled: handled & !OFFLINE_PART,
        })
    }

    /// The descriptor and the handled rights, as [`Self::from_parts`] takes them back.
    pub(crate) fn parts(&self) -> (std::os::fd::BorrowedFd<'_>, u64) {
        use std::os::fd::AsFd;
        let offline = if self.filter.is_some() {
            OFFLINE_PART
        } else {
            0
        };
        (self.fd.as_fd(), self.handled | offline)
    }

    /// G014: lets the confined process read and write one terminal, `fd` (its own, the program side of the PTY it starts on), by that
    /// terminal itself and not a path: it can open it again by name (`/dev/stdout`, `/dev/stderr`, `/proc/self/fd/1`) and no other
    /// terminal of the user.
    pub(crate) fn allow_terminal(&self, fd: std::os::fd::RawFd) -> io::Result<()> {
        use std::os::fd::AsRawFd;
        let rule = PathBeneath {
            allowed_access: (READ_FILE_FS | (1 << 1) | TRUNCATE_FS) & self.handled,
            parent_fd: fd,
        };
        // SAFETY: valid ruleset descriptor, rule type and a pointer to a live rule.
        let r = unsafe {
            libc::syscall(
                SYS_LANDLOCK_ADD_RULE,
                self.fd.as_raw_fd(),
                RULE_PATH_BENEATH,
                &rule as *const PathBeneath,
                0 as libc::c_uint,
            )
        };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// ADR-0151: after [`enter_namespaces`] the paths `/dev/shm` and, for `terminals`, `/dev/pts` (the private devpts, t-4050) lead
    /// to new mounts, which the rules made before the fork (for what those paths led to then) do not name. They are granted again by
    /// the path that now leads to the new mounts: `/dev/shm` and the private `/dev/pts` whole, `/dev/ptmx` (which opens the private
    /// instance) as a file. The machine's `/dev/pts` is never granted (F2423): such a start's rules were made without the grants that
    /// reach it, and it is hidden here. Only async-signal-safe calls, between the mounts and [`Self::enforce`].
    pub(crate) fn allow_mounted(&self, terminals: bool) -> io::Result<()> {
        let write = self.handled & !RESOLVE_UNIX_FS;
        self.allow_path(c"/dev/shm", write)?;
        if terminals {
            self.allow_path(PRIVATE_PTS, write)?;
            self.allow_path(PTMX, (READ_FILE_FS | (1 << 1) | TRUNCATE_FS) & self.handled)?;
        }
        Ok(())
    }

    /// Grants `rights` below `path`, opened now (`O_PATH`). Async-signal-safe.
    fn allow_path(&self, path: &std::ffi::CStr, rights: u64) -> io::Result<()> {
        use std::os::fd::AsRawFd;
        // SAFETY: plain system calls on a NUL-terminated path, a descriptor opened here and closed before returning, and a live rule.
        unsafe {
            let fd = libc::open(path.as_ptr(), libc::O_PATH | libc::O_CLOEXEC);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            let rule = PathBeneath {
                allowed_access: rights,
                parent_fd: fd,
            };
            let r = libc::syscall(
                SYS_LANDLOCK_ADD_RULE,
                self.fd.as_raw_fd(),
                RULE_PATH_BENEATH,
                &rule as *const PathBeneath,
                0 as libc::c_uint,
            );
            let saved = *libc::__errno_location();
            libc::close(fd);
            if r < 0 {
                return Err(io::Error::from_raw_os_error(saved));
            }
        }
        Ok(())
    }

    /// Confines the calling process for good. Only async-signal-safe calls, so it may run between fork and exec.
    pub(crate) fn enforce(&self) -> io::Result<()> {
        use std::os::fd::AsRawFd;
        // SAFETY: plain prctl calls and the restrict call on a descriptor this value owns. The seccomp program points into a vector
        // this value owns and keeps unchanged for the call; the kernel copies it before the call returns.
        unsafe {
            if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            if let Some(filter) = &self.filter {
                let prog = libc::sock_fprog {
                    // At most a few dozen instructions (`offline_filter`), far below u16::MAX.
                    len: filter.len() as libc::c_ushort,
                    filter: filter.as_ptr().cast_mut(),
                };
                if libc::prctl(
                    libc::PR_SET_SECCOMP,
                    libc::SECCOMP_MODE_FILTER as libc::c_ulong,
                    &prog as *const libc::sock_fprog as libc::c_ulong,
                    0 as libc::c_ulong,
                    0 as libc::c_ulong,
                ) != 0
                {
                    return Err(io::Error::last_os_error());
                }
            }
            if libc::syscall(
                SYS_LANDLOCK_RESTRICT_SELF,
                self.fd.as_raw_fd(),
                0 as libc::c_uint,
            ) != 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
}
/// See [`crate::opened_path`]: the descriptor's link in `/proc/self/fd`.
pub(crate) fn opened_path(file: &std::fs::File) -> io::Result<PathBuf> {
    use std::os::fd::AsRawFd;
    fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

/// See [`crate::boot_id`]: made anew by the kernel at each boot; the same in every container of the machine.
pub(crate) fn boot_uuid() -> io::Result<String> {
    Ok(fs::read_to_string("/proc/sys/kernel/random/boot_id")?
        .trim()
        .to_string())
}

/// Process group and start time (clock ticks after boot, `/proc/<pid>/stat` field 22) of a running process.
pub(crate) fn identity(pid: u32) -> io::Result<crate::ProcessIdentity> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "unexpected /proc format");
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    // After the last ')': state(0) ppid(1) pgrp(2) ... starttime(19).
    let rest = &stat[stat.rfind(')').ok_or_else(bad)? + 1..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    if f.first() == Some(&"Z") {
        return Err(io::Error::new(io::ErrorKind::NotFound, "zombie"));
    }
    let group = f.get(2).and_then(|v| v.parse().ok()).ok_or_else(bad)?;
    let started = f.get(19).and_then(|v| v.parse().ok()).ok_or_else(bad)?;
    let boot = boot_uuid()?;
    Ok(crate::ProcessIdentity {
        pid,
        group,
        started,
        boot,
        name: name(pid)?,
    })
}

/// See [`crate::process_start_time`]: field 22 of `/proc/<pid>/stat` (clock ticks after boot); a zombie counts as ended.
pub(crate) fn start_time(pid: u32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = &stat[stat.rfind(')')? + 1..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    if f.first() == Some(&"Z") || f.first() == Some(&"X") {
        return None;
    }
    // Fields after the name start at field 3 (state), so field 22 is index 19.
    f.get(19)?.parse().ok()
}

/// See [`crate::end_with_parent`]. The child itself gets `SIGTERM` from the kernel when this process ends (`PR_SET_PDEATHSIG`). What
/// the child starts in its own process group ([`crate::own_process_group`]; `npx` runs the real server as its child) is not told by
/// that, so, as on macOS, a watcher process is forked off in the child just before `exec` (twice, so it is not the child's own child
/// and no zombie waits on it). It keeps none of the child's descriptors, and waits on a pidfd of this process and one of the child
/// (`pidfd_open`, Linux 5.3; a pidfd becomes readable when its process has ended). When this process ends first, the watcher sends
/// `SIGTERM` to the child's process group when the child leads one, and to the child alone otherwise; when the child ends first, the
/// watcher stays up to 2 s while the group still has a member (exiting at once if the group empties), and longer while this process is
/// on its way out ([`is_ending`]), so a multi-threaded parent's teardown still ends the group, however long it takes. Without pidfds (an older kernel) or when the watcher cannot be made, the child alone is bound, as
/// before.
pub(crate) fn end_with_parent(cmd: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    let Ok(parent) = libc::pid_t::try_from(std::process::id()) else {
        return;
    };
    // SAFETY: runs in the child between fork and exec, which is what `bind_to_parent` asks.
    unsafe {
        cmd.pre_exec(move || bind_to_parent(parent));
    }
}

/// [`end_with_parent`]'s part in the child, for the process `parent` (this process's own parent: the node, also when the start step
/// runs it, t-10811). Sets the parent-death signal, ends this process at once when `parent` already ended (it was reparented), and
/// forks the watcher off.
///
/// # Safety
/// Only in a process about to `exec`, single-threaded there: it and the watcher call only async-signal-safe system calls (`prctl`,
/// `getppid`, `getpid`, `raise`, `fork`, `waitpid`, `_exit`, `open`, `read`, `close`, `syscall` for `close_range` and `pidfd_open`,
/// `poll`, `kill`)
/// and touch no memory but copied integers and stack values.
pub(crate) unsafe fn bind_to_parent(parent: libc::pid_t) -> io::Result<()> {
    // SAFETY: the caller's contract.
    unsafe {
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
        if libc::getppid() != parent {
            libc::raise(libc::SIGTERM);
            return Ok(());
        }
        let child = libc::getpid();
        // t-17072 (Bug A): open both pidfds BEFORE the double fork (O_CLOEXEC by default, so `exec` never leaks them into the job,
        // and the watcher inherits live descriptors instead of racing `pidfd_open(child)` after `child` may already be reaped).
        let child_fd = libc::syscall(libc::SYS_pidfd_open, child, 0u32) as libc::c_int;
        let (parent_fd, child_fd) = if child_fd >= 0 {
            let parent_fd = libc::syscall(libc::SYS_pidfd_open, parent, 0u32) as libc::c_int;
            if parent_fd < 0 {
                let err = *libc::__errno_location();
                if err == libc::ESRCH {
                    libc::kill(-child, libc::SIGTERM);
                    libc::kill(child, libc::SIGTERM);
                    libc::close(child_fd);
                    return Ok(());
                }
                if err == libc::EMFILE || err == libc::ENFILE {
                    libc::close(child_fd);
                    (-1, -1)
                } else {
                    libc::close(child_fd);
                    return Ok(());
                }
            } else {
                (parent_fd, child_fd)
            }
        } else {
            let err = *libc::__errno_location();
            if err == libc::EMFILE || err == libc::ENFILE {
                // At the open-file limit: let the watcher close inherited descriptors first, then open both pidfds itself.
                (-1, -1)
            } else {
                return Ok(());
            }
        };
        let middle = libc::fork();
        if middle == 0 {
            if libc::fork() == 0 {
                watch_parent_for(parent, child, parent_fd, child_fd);
            }
            libc::_exit(0);
        }
        if middle > 0 {
            let mut status = 0;
            while libc::waitpid(middle, &mut status, 0) < 0
                && *libc::__errno_location() == libc::EINTR
            {}
        }
        // Closed here too (O_CLOEXEC also closes them on `exec`), so `child` itself does not hold them while running.
        if parent_fd >= 0 {
            libc::close(parent_fd);
        }
        if child_fd >= 0 {
            libc::close(child_fd);
        }
    }
    Ok(())
}

/// `ioprio_set`'s "a process" (`IOPRIO_WHO_PROCESS`).
const IOPRIO_WHO_PROCESS: libc::c_int = 1;
/// The idle I/O class (`IOPRIO_CLASS_IDLE`, 3) in the class bits (`IOPRIO_CLASS_SHIFT`, 13), with no level: the disk serves it only
/// when no one else asks.
pub(crate) const IOPRIO_IDLE: libc::c_int = 3 << 13;

/// ADR-0197 (a job, t-11275): this process at the lowest CPU priority (nice 19) and in the idle I/O class; what it starts inherits
/// both. Lowering one's own CPU priority needs no privilege, so its failure is a real error and the start fails with it. The I/O class
/// is tolerated when the system refuses it (a node under seccomp or in a container may refuse `ioprio_set` while `nice` works): the
/// job runs at the CPU priority promised, and its starter reads the class back ([`io_priority_idle`]) to say the I/O one was not.
///
/// # Safety
/// Only in a process about to `exec`: `setpriority` and the `ioprio_set` system call are async-signal-safe and touch no memory.
pub(crate) unsafe fn lower_priority() -> io::Result<()> {
    // SAFETY: the caller's contract.
    unsafe { lower_priority_as(IOPRIO_WHO_PROCESS) }
}

/// [`lower_priority`] with the I/O call's `who` given, so a test can make that call fail.
///
/// # Safety
/// As [`lower_priority`].
unsafe fn lower_priority_as(io_who: libc::c_int) -> io::Result<()> {
    // SAFETY: the caller's contract; `who` 0 is this process.
    if unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 19) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the caller's contract; a kind of target, a process (0: this one) and a class value, all integers, passed at the width
    // of the system call's registers. Its failure is tolerated (above).
    let _ = unsafe {
        libc::syscall(
            libc::SYS_ioprio_set,
            libc::c_long::from(io_who),
            libc::c_long::from(0_u8),
            libc::c_long::from(IOPRIO_IDLE),
        )
    };
    Ok(())
}

/// [`crate::io_priority_idle`] on Linux: `ioprio_get` of the process, its class compared with the idle one.
pub(crate) fn io_priority_idle(pid: u32) -> Option<bool> {
    let pid = libc::pid_t::try_from(pid).ok()?;
    // SAFETY: `ioprio_get` reads a number for a process id; it touches no memory of this process.
    let got = unsafe {
        libc::syscall(
            libc::SYS_ioprio_get,
            libc::c_long::from(IOPRIO_WHO_PROCESS),
            libc::c_long::from(pid),
        )
    };
    (got >= 0).then_some(got >> 13 == 3)
}

/// How long the watcher of [`end_with_parent`] waits, after the child ended, to learn whether this process is ending too
/// (t-17072: checked in `PARENT_GRACE_STEP_MS` steps while the group still has a member; exits at once if the group empties).
const PARENT_GRACE_MS: libc::c_int = 2000;
const PARENT_GRACE_STEP_MS: libc::c_int = 25;

/// Close every file descriptor except `keep_a` and `keep_b` (async-signal-safe).
///
/// # Safety
/// Only in a freshly forked watcher process.
unsafe fn close_all_except(keep_a: libc::c_int, keep_b: libc::c_int) {
    let (lo, hi) = if keep_a < keep_b {
        (keep_a, keep_b)
    } else {
        (keep_b, keep_a)
    };
    let mut ranged = true;
    unsafe {
        if lo > 0 && libc::syscall(libc::SYS_close_range, 0u32, (lo - 1) as u32, 0u32) != 0 {
            ranged = false;
        }
        if hi > lo + 1
            && libc::syscall(
                libc::SYS_close_range,
                (lo + 1) as u32,
                (hi - 1) as u32,
                0u32,
            ) != 0
        {
            ranged = false;
        }
        if libc::syscall(libc::SYS_close_range, (hi + 1) as u32, u32::MAX, 0u32) != 0 {
            ranged = false;
        }
        if !ranged {
            let mut limit: libc::rlimit = std::mem::zeroed();
            let top = if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) == 0 {
                limit.rlim_cur.min(65_536)
            } else {
                1024
            };
            for fd in 0..top {
                let fd = fd as libc::c_int;
                if fd != lo && fd != hi {
                    libc::close(fd);
                }
            }
        }
    }
}

/// Whether `/proc/<pid>/stat`'s text says that its process is on its way out: its first thread has begun its exit (`PF_EXITING` in the
/// `flags`), or was sent a `SIGKILL` it has not taken yet (in the pending `signal`s, while it waits on a disk). A process has ended only
/// when its last thread is out.
fn stat_says_ending(stat: &[u8]) -> bool {
    const PF_EXITING: u64 = 0x4;
    // The program's name may hold anything, a `)` too: the fields begin after the last one, with the state.
    let Some(name_end) = stat.iter().rposition(|b| *b == b')') else {
        return false;
    };
    let field = |n: usize| -> u64 {
        let text = stat.get(name_end + 2..).unwrap_or_default();
        let digits = text.split(|b| *b == b' ').nth(n).unwrap_or_default();
        digits.iter().fold(0, |v: u64, b| {
            v.wrapping_mul(10)
                .wrapping_add(u64::from(b.wrapping_sub(b'0')))
        })
    };
    field(6) & PF_EXITING != 0 || field(28) & (1 << (libc::SIGKILL - 1)) != 0
}

/// Whether the process `pid` is on its way out ([`stat_says_ending`]); `false` when that cannot be read.
///
/// # Safety
/// None of its own; it calls only async-signal-safe system calls and touches only stack values, as a freshly forked process must.
unsafe fn is_ending(pid: libc::pid_t) -> bool {
    // "/proc/<pid>/stat", ended by a zero, written from the back.
    let mut path = [0_u8; 32];
    let mut at = path.len() - 1;
    let mut put = |b: u8| {
        at -= 1;
        path[at] = b;
    };
    b"/stat".iter().rev().for_each(|b| put(*b));
    let mut left = pid.unsigned_abs();
    loop {
        put(b'0' + (left % 10) as u8);
        left /= 10;
        if left == 0 {
            break;
        }
    }
    b"/proc/".iter().rev().for_each(|b| put(*b));
    let mut stat = [0_u8; 1024];
    // SAFETY: a path on the stack that ends in a zero, and a buffer on the stack of the length given.
    let read = unsafe {
        let fd = libc::open(path[at..].as_ptr().cast(), libc::O_RDONLY | libc::O_CLOEXEC);
        if fd < 0 {
            return false;
        }
        let read = libc::read(fd, stat.as_mut_ptr().cast(), stat.len());
        libc::close(fd);
        read
    };
    usize::try_from(read).is_ok_and(|n| stat_says_ending(stat.get(..n).unwrap_or_default()))
}

/// The watcher of [`end_with_parent`], in a process of its own forked before `exec`: it never returns.
/// `parent_fd` and `child_fd` were opened by `bind_to_parent` before the double fork (t-17072, Bug A).
///
/// # Safety
/// Only in a freshly forked process: it closes every descriptor except `parent_fd` and `child_fd` and calls only
/// async-signal-safe system calls.
unsafe fn watch_parent_for(
    parent: libc::pid_t,
    child: libc::pid_t,
    parent_fd: libc::c_int,
    child_fd: libc::c_int,
) -> ! {
    // SAFETY: the caller's contract (a freshly forked process); every call below is a plain system call on integers or on stack
    // values.
    unsafe {
        // Every inherited descriptor goes except `parent_fd` and `child_fd` (when opened before the fork).
        let (parent_fd, child_fd) = if parent_fd >= 0 && child_fd >= 0 {
            close_all_except(parent_fd, child_fd);
            (parent_fd, child_fd)
        } else {
            // EMFILE/ENFILE fallback: close everything first so `pidfd_open` has room.
            if libc::syscall(libc::SYS_close_range, 0u32, u32::MAX, 0u32) != 0 {
                let mut limit: libc::rlimit = std::mem::zeroed();
                let top = if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) == 0 {
                    limit.rlim_cur.min(65_536)
                } else {
                    1024
                };
                for fd in 0..top {
                    libc::close(fd as libc::c_int);
                }
            }
            let pidfd =
                |pid: libc::pid_t| libc::syscall(libc::SYS_pidfd_open, pid, 0u32) as libc::c_int;
            let cfd = pidfd(child);
            if cfd < 0 {
                libc::_exit(0);
            }
            let pfd = pidfd(parent);
            if pfd < 0 {
                if *libc::__errno_location() == libc::ESRCH {
                    libc::kill(-child, libc::SIGTERM);
                    libc::kill(child, libc::SIGTERM);
                }
                libc::_exit(0);
            }
            (pfd, cfd)
        };
        // The child's group, then the child. Whether the child leads a group cannot be asked when it matters: the kernel ends the
        // child as soon as this process ends (`PR_SET_PDEATHSIG`), and a group outlives its leader while any member runs; nor in
        // `pre_exec`, which runs before the group is made. So `-child` is signalled as it is: a group of that id exists only when the
        // child made it (no other process can have the child's id while it is in use, and an id is not given out again while a
        // group uses it); otherwise the call finds none (`ESRCH`) and touches nothing.
        let end_child = || {
            libc::kill(-child, libc::SIGTERM);
            libc::kill(child, libc::SIGTERM);
        };
        let mut fds = [
            libc::pollfd {
                fd: parent_fd,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: child_fd,
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        loop {
            let n = libc::poll(fds.as_mut_ptr(), 2, -1);
            if n < 0 {
                if *libc::__errno_location() == libc::EINTR {
                    continue;
                }
                libc::_exit(1);
            }
            if fds[0].revents != 0 {
                end_child();
                libc::_exit(0);
            }
            if fds[1].revents != 0 {
                // t-17072 (Bug B): `PR_SET_PDEATHSIG` fires when the spawning thread exits, which in a multi-threaded node can
                // precede the process's own pidfd by more than 200 ms. Check every `PARENT_GRACE_STEP_MS` (up to `PARENT_GRACE_MS`)
                // whether the group still has a member (`kill(-child, 0)`): if the group is empty once, exit at once and signal
                // nothing; if the parent exits while the group has stayed non-empty, signal `-child`.
                let mut waited = 0;
                while waited < PARENT_GRACE_MS {
                    if libc::kill(-child, 0) != 0 && *libc::__errno_location() == libc::ESRCH {
                        libc::_exit(0);
                    }
                    let step = (PARENT_GRACE_MS - waited).min(PARENT_GRACE_STEP_MS);
                    let mut last = [libc::pollfd {
                        fd: parent_fd,
                        events: libc::POLLIN,
                        revents: 0,
                    }];
                    let r = libc::poll(last.as_mut_ptr(), 1, step);
                    if r > 0 && last[0].revents != 0 {
                        // Only `-child`: `child` already exited, so signalling `child` directly could hit a reused pid.
                        libc::kill(-child, libc::SIGTERM);
                        libc::_exit(0);
                    }
                    if r < 0 && *libc::__errno_location() == libc::EINTR {
                        continue;
                    }
                    waited += step;
                    // t-17318: a killed process whose last thread still waits on a slow disk is told by its pidfd only then, however
                    // long that takes. The child ended with the thread that started it, so this one waits on for the end that comes.
                    if waited >= PARENT_GRACE_MS && is_ending(parent) {
                        waited = 0;
                    }
                }
                libc::_exit(0);
            }
        }
    }
}

/// See [`crate::end_with_supervisor`]: `SIGTERM` when the supervisor ends (`PR_SET_PDEATHSIG`), and at once when it ended before the
/// watch was set (this process was handed to another parent already).
pub(crate) fn end_with(supervisor: u32) {
    // SAFETY: plain system calls with no pointers.
    unsafe {
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
        if u32::try_from(libc::getppid()).ok() != Some(supervisor) {
            libc::raise(libc::SIGTERM);
        }
    }
}

// `agora service` on Linux (ADR-0062 item 6): a systemd user unit, for this user only and never with root, sudo or `loginctl`.
//
// - The unit runs the supervisor in the foreground (`Type=simple`); `KillMode=control-group` ends everything the role started when the
//   unit stops, after `TimeoutStopSec=25`; the node's unit has `KillMode=process` (see `unit_text`) so its holder and agents stay. `Restart=on-failure` (when the spec asks for a restart) starts again
//   a supervisor that crashed, was killed by a signal (an OOM kill) or timed out. Under a service (`--log`) its planned ends (give-up,
//   refusal, lost lock, clean stop) exit 0 and are never restarted (decision `2026-11-18-1100-linux-563`). Nothing else restarts.
// - The unit file is written owner-only (0600) and atomically into `$XDG_CONFIG_HOME/systemd/user` (`~/.config/systemd/user`),
//   never through a link at its own place. `ExecStart` is quoted for systemd itself (no shell): every word in double quotes, `\` and
//   `"` escaped, `%` written `%%` (a specifier) and `$` written `$$` (a variable). Only `PATH` goes into `Environment=`.
// - `systemctl` is run with `LC_ALL=C`, so its answers can be read; the reason of a failure is passed on, never parsed further.

/// The first line of every unit Agora writes. A unit at the same place without it (written by hand, by another tool) is never
/// replaced, disabled or deleted: [`crate::ServiceProblem::NotOurs`].
const UNIT_MARKER: &str = "# Login service (ADR-0062 item 6): written and removed by its own service command; edits are not kept.\n";

/// See [`crate::desktop_notify`]: `notify-send` (libnotify), found in a full-path folder of `PATH` and run by that path.
pub(crate) fn desktop_notify(title: &str, body: &str) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let program = std::env::var_os("PATH")
        .and_then(|p| {
            std::env::split_paths(&p)
                .filter(|d| d.is_absolute())
                .map(|d| d.join("notify-send"))
                .find(|p| {
                    fs::metadata(p)
                        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                })
        })
        .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
    let status = std::process::Command::new(program)
        // The application name is the title the caller gave (from `locales/`), never a product name written here.
        .arg(format!("--app-name={title}"))
        .args(["--", title, body])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("notify-send: {status}")))
    }
}

/// See [`crate::services_available`]: an executable `systemctl` in a full-path folder of `PATH`.
pub(crate) fn services_available() -> bool {
    std::env::var_os("PATH").is_some_and(|p| systemctl_in(&p).is_some())
}

/// The first executable `systemctl` in the full-path folders of `path`, by its full path. Empty and relative entries are skipped, so
/// a `systemctl` planted in whatever folder Agora runs from is never run; every call uses this path, never the bare name.
fn systemctl_in(path: &std::ffi::OsStr) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::split_paths(path)
        .filter(|d| d.is_absolute())
        .map(|d| d.join("systemctl"))
        .find(|p| fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

/// The systemctl to run and the folder of user units; tests give a fake systemctl and a scratch folder.
struct Systemd {
    systemctl: PathBuf,
    unit_dir: PathBuf,
}

impl Systemd {
    /// `systemctl` from `PATH`, and the user unit folder systemd reads first: `$XDG_CONFIG_HOME/systemd/user` when that is a full
    /// path (the XDG rule), otherwise `$HOME/.config/systemd/user`.
    fn from_env() -> io::Result<Self> {
        // SAFETY: plain call.
        let euid = unsafe { libc::geteuid() };
        let unit_dir = unit_dir_for(
            euid,
            std::env::var_os("XDG_CONFIG_HOME"),
            std::env::var_os("HOME"),
        )?;
        let systemctl = std::env::var_os("PATH")
            .and_then(|p| systemctl_in(&p))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "systemctl"))?;
        Ok(Systemd {
            systemctl,
            unit_dir,
        })
    }

    /// `systemctl --user show` of the unit: the file systemd loaded it from (empty when it found none) and its drop-ins.
    fn loaded_from(&self, name: &str) -> io::Result<(Option<PathBuf>, Vec<PathBuf>)> {
        let out = self.run(&[
            "show",
            "-p",
            "FragmentPath",
            "-p",
            "DropInPaths",
            &unit_name(name),
        ])?;
        if !out.status.success() {
            return Err(failure(&out));
        }
        Ok(read_show(&String::from_utf8_lossy(&out.stdout)))
    }

    /// Whether systemd runs exactly the unit at `path`: loaded from that file, with no drop-in (`<name>.service.d/`, `agora-.service.d/`,
    /// `service.d/`, `/etc/systemd/user`, …) that could change what it runs. `Err` names what else it reads.
    fn runs_only(&self, name: &str, path: &std::path::Path) -> io::Result<()> {
        let (fragment, drop_ins) = self.loaded_from(name)?;
        let Some(fragment) = fragment else {
            return Err(io::Error::other(crate::ServiceProblem::NotLoaded(
                path.to_path_buf(),
            )));
        };
        let same = |a: &std::path::Path, b: &std::path::Path| {
            a == b
                || fs::canonicalize(a)
                    .ok()
                    .is_some_and(|a| fs::canonicalize(b).ok() == Some(a))
        };
        let mut others = drop_ins;
        if !same(&fragment, path) {
            others.insert(0, fragment);
        }
        if others.is_empty() {
            Ok(())
        } else {
            Err(io::Error::other(crate::ServiceProblem::Overridden(others)))
        }
    }

    /// See [`crate::service_drop_ins`].
    fn drop_ins(&self, name: &str) -> io::Result<Vec<PathBuf>> {
        check_name(name)?;
        let (fragment, mut others) = self.loaded_from(name)?;
        let path = self.unit_path(name);
        if let Some(f) = fragment {
            if f != path && fs::canonicalize(&f).ok() != fs::canonicalize(&path).ok() {
                others.insert(0, f);
            }
        }
        Ok(others)
    }

    /// See [`crate::service_unit_differs`]: the text Agora would write now is not the text in its unit file.
    fn differs(&self, spec: &crate::ServiceSpec) -> io::Result<bool> {
        use std::io::Read;
        use std::os::unix::fs::OpenOptionsExt;
        check_name(&spec.name)?;
        let mut spec = spec.clone();
        if let Ok(real) = fs::canonicalize(&spec.work_dir) {
            spec.work_dir = real;
        }
        let text = unit_text(&spec)?;
        let path = self.unit_path(&spec.name);
        let mut f = match fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(true),
            Err(e) => return Err(e),
        };
        let mut was = Vec::new();
        f.read_to_end(&mut was)?;
        Ok(was != text.as_bytes())
    }

    fn unit_path(&self, name: &str) -> PathBuf {
        self.unit_dir.join(unit_name(name))
    }

    fn run(&self, args: &[&str]) -> io::Result<std::process::Output> {
        std::process::Command::new(&self.systemctl)
            .arg("--user")
            .args(args)
            .env("LC_ALL", "C")
            .env("SYSTEMD_PAGER", "")
            .stdin(std::process::Stdio::null())
            .output()
    }

    /// Runs `systemctl --user <args>`; its own words become the error when it fails.
    fn checked(&self, args: &[&str]) -> io::Result<()> {
        let out = self.run(args)?;
        if out.status.success() {
            return Ok(());
        }
        Err(failure(&out))
    }

    fn status(&self, name: &str) -> io::Result<crate::ServiceState> {
        check_name(name)?;
        let out = self.run(&["is-enabled", &unit_name(name)])?;
        read_is_enabled(&out)
    }

    fn install(&self, spec: &crate::ServiceSpec) -> io::Result<()> {
        check_name(&spec.name)?;
        // systemd reads `WorkingDirectory=` only in its plain form (no `..`): the folder's real path, which is the same folder.
        let mut spec = spec.clone();
        if let Ok(real) = fs::canonicalize(&spec.work_dir) {
            spec.work_dir = real;
        }
        let text = unit_text(&spec)?;
        let path = self.unit_path(&spec.name);
        let before = write_unit(&self.unit_dir, &path, &text)?;
        // Enabled only once systemd is seen to run exactly this file: a drop-in or another unit file of the same name would change
        // what it runs, and is named instead.
        let registered = self
            .checked(&["daemon-reload"])
            .and_then(|()| self.runs_only(&spec.name, &path))
            .and_then(|()| self.checked(&["enable", &unit_name(&spec.name)]));
        if registered.is_err() {
            // Leave nothing half-registered behind: what was there before is put back (nothing, or Agora's earlier unit).
            match &before {
                Before::Absent => {
                    let _ = fs::remove_file(&path);
                }
                Before::Other(was) => {
                    let _ = crate::write_private(&path, was);
                }
                Before::Same => {}
            }
            if !matches!(before, Before::Same) {
                let _ = self.checked(&["daemon-reload"]);
            }
        }
        registered
    }

    /// See [`crate::service_foreign`]: the unit is registered but its file in the unit folder is not one Agora wrote (no marker, a
    /// link, not a plain file), or it is registered from another folder.
    fn foreign(&self, name: &str) -> io::Result<Option<PathBuf>> {
        let state = self.status(name)?;
        Ok(self.foreign_of(state, name))
    }

    fn foreign_of(&self, state: crate::ServiceState, name: &str) -> Option<PathBuf> {
        if state == crate::ServiceState::NotInstalled {
            return None;
        }
        let path = self.unit_path(name);
        match ours(&path) {
            Ok(true) => None,
            Ok(false) => Some(path),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Some(PathBuf::from(unit_name(name))),
            Err(_) => Some(path),
        }
    }

    fn start(&self, name: &str) -> io::Result<()> {
        check_name(name)?;
        self.checked(&["start", &unit_name(name)])
    }

    fn remove(&self, name: &str) -> io::Result<bool> {
        check_name(name)?;
        let state = self.status(name)?;
        let path = self.unit_path(name);
        let file = fs::symlink_metadata(&path).ok();
        if state == crate::ServiceState::NotInstalled && file.is_none() {
            return Ok(false);
        }
        // Only a unit Agora wrote is turned off and deleted; one written by hand under the same name is left exactly as it is.
        if let Some(theirs) = self.foreign_of(state, name) {
            return Err(not_ours(theirs));
        }
        if file.is_some() && !ours(&path).unwrap_or(false) {
            return Err(not_ours(path));
        }
        if state != crate::ServiceState::NotInstalled {
            // Stops it too, if it still runs (the caller stopped the role through its lock already).
            let out = self.run(&["disable", "--now", &unit_name(name)])?;
            if !out.status.success() && !not_found(&out) {
                return Err(failure(&out));
            }
        }
        match fs::symlink_metadata(&path) {
            Ok(m) if m.is_file() => fs::remove_file(&path)?,
            // A link or a folder there was not written by Agora: left alone and named.
            Ok(_) => return Err(in_the_way(path)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        self.checked(&["daemon-reload"])?;
        Ok(true)
    }
}

/// What was at the unit's place before [`write_unit`].
enum Before {
    Absent,
    /// The same text: nothing was written.
    Same,
    /// An earlier unit Agora wrote, with other text.
    Other(Vec<u8>),
}

/// The user unit folder systemd reads first: `$XDG_CONFIG_HOME/systemd/user` when that is a full path (the XDG rule), otherwise
/// `$HOME/.config/systemd/user`. Refused for root ([`crate::ServiceProblem::Root`]): `sudo` would register root's own service, or
/// leave root's files in the user's folder.
fn unit_dir_for(
    euid: u32,
    xdg: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> io::Result<PathBuf> {
    if euid == 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            crate::ServiceProblem::Root,
        ));
    }
    xdg.map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            home.map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|h| h.join(".config"))
        })
        .map(|c| c.join("systemd").join("user"))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                crate::ServiceProblem::NoConfigFolder,
            )
        })
}

/// `FragmentPath=` and `DropInPaths=` of `systemctl show` (the drop-ins separated by spaces).
fn read_show(text: &str) -> (Option<PathBuf>, Vec<PathBuf>) {
    let mut fragment = None;
    let mut drop_ins = Vec::new();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("FragmentPath=") {
            fragment = (!v.trim().is_empty()).then(|| PathBuf::from(v.trim()));
        } else if let Some(v) = line.strip_prefix("DropInPaths=") {
            drop_ins = split_drop_ins(v);
        }
    }
    (fragment, drop_ins)
}

/// `DropInPaths=` separates its paths by spaces, and a path may hold one: every drop-in ends in `.conf`, so words are joined until one
/// does (a last word without it is kept as it is).
fn split_drop_ins(v: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in v.split(' ') {
        if word.is_empty() && cur.is_empty() {
            continue;
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
        if word.ends_with(".conf") {
            out.push(PathBuf::from(std::mem::take(&mut cur)));
        }
    }
    let rest = cur.trim();
    if !rest.is_empty() {
        out.push(PathBuf::from(rest));
    }
    out
}

pub(crate) fn service_precheck() -> io::Result<()> {
    Systemd::from_env().map(|_| ())
}

pub(crate) fn service_unit_differs(spec: &crate::ServiceSpec) -> io::Result<bool> {
    Systemd::from_env()?.differs(spec)
}

pub(crate) fn service_drop_ins(name: &str) -> io::Result<Vec<PathBuf>> {
    Systemd::from_env()?.drop_ins(name)
}

fn unit_name(name: &str) -> String {
    format!("{name}.service")
}

/// A unit name Agora gives (`agora-node`): letters, digits and `-_.:` only, so it is one plain word for systemctl and the file system.
fn check_name(name: &str) -> io::Result<()> {
    if name.is_empty()
        || name.starts_with('.')
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
    {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    Ok(())
}

fn not_ours(path: PathBuf) -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        crate::ServiceProblem::NotOurs(path),
    )
}

/// Whether the unit file at `path` is one Agora wrote: a plain file (opened without following a link) that starts with the marker.
fn ours(path: &std::path::Path) -> io::Result<bool> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    if !fs::symlink_metadata(path)?.is_file() {
        return Ok(false);
    }
    let f = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    let mut head = Vec::with_capacity(UNIT_MARKER.len());
    f.take(UNIT_MARKER.len() as u64).read_to_end(&mut head)?;
    Ok(head == UNIT_MARKER.as_bytes())
}

fn in_the_way(path: PathBuf) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        crate::ServiceProblem::InTheWay(path),
    )
}

/// systemctl's message when it could not reach the user's service manager (with `LC_ALL=C`).
fn no_user_manager(said: &str) -> bool {
    [
        "Failed to connect to bus",
        "Failed to connect to user scope bus",
        "Failed to get D-Bus connection",
        "not been booted with systemd",
        "XDG_RUNTIME_DIR",
    ]
    .iter()
    .any(|m| said.contains(m))
}

/// systemctl's message for a unit it does not know (with `LC_ALL=C`; newer versions print `not-found` instead).
fn not_found(out: &std::process::Output) -> bool {
    let said = String::from_utf8_lossy(&out.stderr);
    said.contains("No such file or directory")
        || said.contains("does not exist")
        || said.contains("not found")
        || String::from_utf8_lossy(&out.stdout).trim() == "not-found"
}

fn failure(out: &std::process::Output) -> io::Error {
    let said = String::from_utf8_lossy(if out.stderr.is_empty() {
        &out.stdout
    } else {
        &out.stderr
    })
    .trim()
    .to_string();
    if no_user_manager(&said) {
        return io::Error::new(
            io::ErrorKind::NotConnected,
            crate::ServiceProblem::NoUserManager,
        );
    }
    if said.is_empty() {
        return io::Error::other(format!("systemctl: {}", out.status));
    }
    io::Error::other(said)
}

/// `systemctl --user is-enabled <unit>`: its word on standard output, or "not found" from a failure; any other failure (no bus, a
/// broken manager) is an error, never "not installed".
fn read_is_enabled(out: &std::process::Output) -> io::Result<crate::ServiceState> {
    use crate::ServiceState::{Installed, NotInstalled};
    let said = String::from_utf8_lossy(&out.stderr);
    if no_user_manager(&said) {
        return Err(failure(out));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    match stdout.lines().next().map(str::trim).unwrap_or("") {
        // Only an enabled unit starts at login.
        "enabled" | "enabled-runtime" => Ok(Installed { enabled: true }),
        // Present, but it does not start at login by its own `[Install]`: turned off (`disable`, `mask`), linked in by hand, or a
        // unit Agora would not have made (static, indirect, generated, an alias, transient).
        "disabled" | "linked" | "linked-runtime" | "masked" | "masked-runtime" | "bad"
        | "static" | "indirect" | "generated" | "alias" | "transient" => {
            Ok(Installed { enabled: false })
        }
        "not-found" => Ok(NotInstalled),
        "" if !out.status.success() && not_found(out) => Ok(NotInstalled),
        _ => Err(failure(out)),
    }
}

/// See [`crate::service_refusal`]: a systemd unit is UTF-8 and read line by line; the program and the folder are full paths, and the
/// folder has no space at either end (systemd would drop it).
pub(crate) fn service_refusal(
    spec: &crate::ServiceSpec,
) -> Option<(std::ffi::OsString, crate::ServiceRefusal)> {
    use crate::ServiceRefusal::{CannotCarry, ControlCharacter, NotAbsolute};
    fn text(s: &std::ffi::OsStr) -> Result<&str, crate::ServiceRefusal> {
        match s.to_str() {
            None => Err(CannotCarry),
            Some(t) if t.chars().any(char::is_control) => Err(ControlCharacter),
            Some(t) => Ok(t),
        }
    }
    let path = |p: &std::path::Path, folder: bool| {
        let t = text(p.as_os_str())?;
        if !p.is_absolute() {
            return Err(NotAbsolute);
        }
        // systemd refuses an executable whose path holds a quote or a backslash ("Executable path contains special characters",
        // measured with `systemd-analyze verify`, systemd 259).
        if !folder && t.contains(['"', '\'', '\\']) {
            return Err(crate::ServiceRefusal::ProgramCharacter);
        }
        if folder && t != t.trim() {
            return Err(CannotCarry);
        }
        // `WorkingDirectory=` is not quoted: a `\` at a line's end joins the next line, and no other use of it is relied on.
        if folder && t.contains('\\') {
            return Err(crate::ServiceRefusal::Backslash);
        }
        if folder && p.components().any(|c| c == std::path::Component::ParentDir) {
            return Err(CannotCarry);
        }
        Ok(())
    };
    let named = |s: &std::ffi::OsStr, why| Some((s.to_owned(), why));
    if let Err(why) = path(&spec.program, false) {
        return named(spec.program.as_os_str(), why);
    }
    for a in &spec.args {
        if let Err(why) = text(a) {
            return named(a, why);
        }
    }
    if let Err(why) = path(&spec.work_dir, true) {
        return named(spec.work_dir.as_os_str(), why);
    }
    None
}

/// The executable, the first word of `ExecStart=`: in double quotes with `%` as `%%`. systemd expands no variable there and does not
/// undo `$$` (measured), so `$` stays as it is; quotes and backslashes are refused before ([`service_refusal`]).
fn exec_program(s: &str) -> String {
    format!("\"{}\"", s.replace('%', "%%"))
}

/// An argument of `ExecStart=`: in double quotes, with `\` and `"` escaped (systemd unescapes C style), `%` as `%%` (a specifier) and
/// `$` as `$$` (a variable). No shell reads it.
fn exec_word(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '%' => out.push_str("%%"),
            '$' => out.push_str("$$"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A value of `Environment=` (one quoted assignment): `\` and `"` escaped, `%` as `%%`. systemd does not expand `$` there.
fn env_word(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '%' => out.push_str("%%"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The unit file for `spec` (see the notes above); `InvalidInput` for what [`service_refusal`] refuses.
fn unit_text(spec: &crate::ServiceSpec) -> io::Result<String> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
    if service_refusal(spec).is_some() {
        return Err(invalid());
    }
    let work_dir = spec.work_dir.to_str().ok_or_else(invalid)?;
    if spec
        .work_dir
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        return Err(invalid());
    }
    let mut exec = exec_program(spec.program.to_str().ok_or_else(invalid)?);
    for a in &spec.args {
        exec.push(' ');
        exec.push_str(&exec_word(a.to_str().ok_or_else(invalid)?));
    }
    let description: String = spec
        .description
        .chars()
        .map(|c| if c.is_control() || c == '\\' { ' ' } else { c })
        .collect::<String>()
        .trim()
        .replace('%', "%%");
    let mut unit = format!(
        "{UNIT_MARKER}[Unit]\nDescription={description}\n\n[Service]\nType=simple\nExecStart={exec}\nWorkingDirectory={}\n",
        work_dir.replace('%', "%%")
    );
    if let Some(path) = crate::service_path_variable(&spec.env) {
        unit.push_str(&format!(
            "Environment={}\n",
            env_word(&format!("PATH={path}"))
        ));
    }
    // `control-group` (systemd's default) signals every process in the unit's cgroup when it stops, which would end the terminal holder
    // and the agents it keeps (ADR-0079). `process` signals only the main process, the supervisor. That is enough: the supervisor
    // catches `SIGTERM` and passes it on to the node (the path `agora down` uses); a supervisor killed outright (`SIGKILL` after
    // `TimeoutStopSec`) still ends the node, which sets `PR_SET_PDEATHSIG` (`end_with`). The holder and the agents are each in a
    // session of their own (`setsid`) and are not the supervisor's children, so nothing signals them and they keep running. The next
    // start is a new supervisor and node, which attach to the holder that is still there. systemd logs "left-over process" for them:
    // expected. The hub keeps `control-group`: it has no such children.
    let kill_mode = if spec.keep_children_on_stop {
        "process"
    } else {
        "control-group"
    };
    unit.push_str(&format!("KillMode={kill_mode}\nTimeoutStopSec=25\n"));
    if spec.restart_supervisor_on_failure {
        unit.push_str("Restart=on-failure\n");
    }
    unit.push_str("\n[Install]\nWantedBy=default.target\n");
    Ok(unit)
}

/// Writes the unit at `path` in `dir` (made 0700 when missing), owner-only and atomically, and says what was there. A link, anything
/// but a plain file, or a unit Agora did not write at `path` is refused, never followed or replaced.
fn write_unit(dir: &std::path::Path, path: &std::path::Path, text: &str) -> io::Result<Before> {
    use std::io::Read;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    match fs::symlink_metadata(path) {
        Ok(m) if !m.is_file() => return Err(in_the_way(path.to_path_buf())),
        Ok(_) => {
            let mut f = fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(path)
                .map_err(|e| match e.raw_os_error() {
                    Some(libc::ELOOP) => in_the_way(path.to_path_buf()),
                    _ => e,
                })?;
            let mut was = Vec::new();
            f.read_to_end(&mut was)?;
            if was == text.as_bytes() {
                return Ok(Before::Same);
            }
            // A unit Agora did not write is never replaced.
            if !was.starts_with(UNIT_MARKER.as_bytes()) {
                return Err(not_ours(path.to_path_buf()));
            }
            crate::write_private(path, text.as_bytes())?;
            return Ok(Before::Other(was));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    // Written beside it (exclusive, 0600 from its creation) and renamed over it: `rename` replaces the name, never a link's target.
    crate::write_private(path, text.as_bytes())?;
    Ok(Before::Absent)
}

pub(crate) fn service_install(spec: &crate::ServiceSpec) -> io::Result<()> {
    Systemd::from_env()?.install(spec)
}

pub(crate) fn service_foreign(name: &str) -> io::Result<Option<PathBuf>> {
    Systemd::from_env()?.foreign(name)
}

pub(crate) fn service_start(name: &str) -> io::Result<()> {
    Systemd::from_env()?.start(name)
}

pub(crate) fn service_remove(name: &str) -> io::Result<bool> {
    Systemd::from_env()?.remove(name)
}

pub(crate) fn service_status(name: &str) -> io::Result<crate::ServiceState> {
    Systemd::from_env()?.status(name)
}

/// t-6046: the program the login service `name` runs, the first word of `ExecStart=` in the unit file Agora wrote for it. A unit that
/// does not start with Agora's marker is not Agora's and says nothing (`None`), as does a missing one.
pub(crate) fn service_program(name: &str) -> Option<PathBuf> {
    exec_start_program(&agora_unit_text(name)?)
}

/// t-10452: the Agora folder the login service `name` runs: the `WorkingDirectory=` of the unit Agora wrote for it, which [`unit_text`]
/// sets to the same absolute folder it passes as `--home`. `None` for a unit that is missing or not Agora's.
pub(crate) fn service_home(name: &str) -> Option<PathBuf> {
    working_directory(&agora_unit_text(name)?)
}

/// The text of the unit Agora wrote for the login service `name`; `None` when it is missing or does not start with Agora's marker.
fn agora_unit_text(name: &str) -> Option<String> {
    check_name(name).ok()?;
    // SAFETY: plain call.
    let euid = unsafe { libc::geteuid() };
    let dir = unit_dir_for(
        euid,
        std::env::var_os("XDG_CONFIG_HOME"),
        std::env::var_os("HOME"),
    )
    .ok()?;
    let text = fs::read_to_string(dir.join(unit_name(name))).ok()?;
    text.starts_with(UNIT_MARKER).then_some(text)
}

/// The folder of a `WorkingDirectory=` line [`unit_text`] wrote: unquoted, with `%` as `%%`; only an absolute one.
fn working_directory(unit: &str) -> Option<PathBuf> {
    let line = unit
        .lines()
        .find_map(|l| l.strip_prefix("WorkingDirectory="))?;
    let folder = PathBuf::from(line.replace("%%", "%"));
    folder.is_absolute().then_some(folder)
}

/// The program of an `ExecStart=` line [`unit_text`] wrote: its first word, in double quotes with `%` as `%%` ([`exec_program`]; a
/// program with a quote or backslash is refused before it is written).
fn exec_start_program(unit: &str) -> Option<PathBuf> {
    let line = unit.lines().find_map(|l| l.strip_prefix("ExecStart="))?;
    let rest = line.strip_prefix('"')?;
    let end = rest.find('"')?;
    let program = rest[..end].replace("%%", "%");
    (!program.is_empty()).then(|| PathBuf::from(program))
}

/// t-6046: the command that restarts these login services, to say to a person: `systemctl --user restart <units>`.
pub(crate) fn service_restart_command(names: &[String]) -> Option<String> {
    if names.is_empty() || names.iter().any(|n| check_name(n).is_err()) {
        return None;
    }
    let units: Vec<String> = names.iter().map(|n| unit_name(n)).collect();
    Some(format!("systemctl --user restart {}", units.join(" ")))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod confined_check_tests {
    /// ADR-0160 Amendment A (t-6584 step 4): the node trusts the holder's answer only for a process whose parent is the holder,
    /// with `NoNewPrivs` set, and with namespaces of its own when they were planned. This test process stands for the holder.
    #[test]
    fn only_the_holders_child_with_no_new_privileges_checks_out() {
        use std::os::unix::process::CommandExt;
        let me = std::process::id();
        let mut plain = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let mut command = std::process::Command::new("/bin/sleep");
        command.arg("30");
        // SAFETY: `prctl` is async-signal-safe and touches no memory.
        unsafe {
            command.pre_exec(|| {
                if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut confined = command.spawn().unwrap();
        let ok = super::confined_as_planned(confined.id(), me, false);
        let wrong_parent = super::confined_as_planned(confined.id(), me + 1, false);
        let unprivileged = super::confined_as_planned(plain.id(), me, false);
        // It shares this process's namespaces, so a start that planned its own does not check out.
        let shared_namespaces = super::confined_as_planned(confined.id(), me, true);
        let gone = 4_000_000_000u32;
        let nothing = super::confined_as_planned(gone, me, false);
        for c in [&mut plain, &mut confined] {
            let _ = c.kill();
            let _ = c.wait();
        }
        assert!(ok, "the holder's child with no new privileges");
        assert!(!wrong_parent, "another process's child");
        assert!(!unprivileged, "a child without no-new-privileges");
        assert!(!shared_namespaces, "namespaces planned but shared");
        assert!(!nothing, "no such process");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod service_program_tests {
    use super::*;

    #[test]
    fn the_program_is_read_back_from_the_unit_agora_wrote() {
        let mut spec = crate::ServiceSpec {
            name: "agora-node".into(),
            description: "d".into(),
            program: PathBuf::from("/usr/libexec/agora-step/agora"),
            args: vec!["supervise".into(), "node".into()],
            env: Vec::new(),
            work_dir: PathBuf::from("/home/u/.agora"),
            restart_supervisor_on_failure: true,
            keep_children_on_stop: true,
        };
        let text = unit_text(&spec).unwrap();
        assert_eq!(
            exec_start_program(&text),
            Some(PathBuf::from("/usr/libexec/agora-step/agora"))
        );
        // A `%` is written `%%` and read back as one; a space stays inside the quotes.
        spec.program = PathBuf::from("/opt/my apps/50%/agora");
        let text = unit_text(&spec).unwrap();
        assert_eq!(
            exec_start_program(&text),
            Some(PathBuf::from("/opt/my apps/50%/agora"))
        );
    }

    #[test]
    fn a_unit_without_a_quoted_program_says_nothing() {
        assert_eq!(exec_start_program("[Service]\nExecStart=/bin/true\n"), None);
        assert_eq!(exec_start_program("[Service]\nType=simple\n"), None);
        assert_eq!(exec_start_program("ExecStart=\"\" \"x\"\n"), None);
    }

    /// t-10452: the folder a login service runs is read back from the unit Agora wrote, `%` included; a relative one says nothing.
    #[test]
    fn the_agora_folder_is_read_back_from_the_unit_agora_wrote() {
        let mut spec = crate::ServiceSpec {
            name: "agora-node".into(),
            description: "d".into(),
            program: PathBuf::from("/usr/libexec/agora-step/agora"),
            args: vec!["supervise".into(), "node".into()],
            env: Vec::new(),
            work_dir: PathBuf::from("/home/u/.agora"),
            restart_supervisor_on_failure: true,
            keep_children_on_stop: true,
        };
        let text = unit_text(&spec).unwrap();
        assert_eq!(
            working_directory(&text),
            Some(PathBuf::from("/home/u/.agora"))
        );
        spec.work_dir = PathBuf::from("/home/u/my 50% agora");
        let text = unit_text(&spec).unwrap();
        assert_eq!(
            working_directory(&text),
            Some(PathBuf::from("/home/u/my 50% agora"))
        );
        assert_eq!(working_directory("[Service]\nType=simple\n"), None);
        assert_eq!(working_directory("WorkingDirectory=.agora\n"), None);
    }

    #[test]
    fn the_restart_names_every_unit_and_refuses_a_name_agora_never_gives() {
        assert_eq!(
            service_restart_command(&["agora-node".into(), "agora-standby".into()]).as_deref(),
            Some("systemctl --user restart agora-node.service agora-standby.service")
        );
        assert_eq!(service_restart_command(&[]), None);
        assert_eq!(service_restart_command(&["a b".into()]), None);
    }
}

/// [`crate::rename_no_replace`] on Linux: `renameat2(RENAME_NOREPLACE)`, made as a system call (a C library older than glibc 2.28
/// has no wrapper). `ENOSYS` (a kernel before 3.15) and `EINVAL` (a file system without the flag) are `Unsupported`.
pub(crate) fn rename_no_replace(from: &std::path::Path, to: &std::path::Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &std::path::Path| {
        std::ffi::CString::new(p.as_os_str().as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
    };
    let (from, to) = (c(from)?, c(to)?);
    // SAFETY: two NUL-terminated paths that outlive the call; relative ones resolve against the working folder (`AT_FDCWD`).
    let r = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if r == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    match e.raw_os_error() {
        Some(libc::ENOSYS) | Some(libc::EINVAL) => Err(io::Error::from(io::ErrorKind::Unsupported)),
        _ => Err(e),
    }
}

/// Best effort. Walking glibc's arenas can take milliseconds, so never do it on
/// the caller's thread. A node too busy to start the worker can skip this turn.
#[cfg(target_env = "gnu")]
pub(crate) fn release_idle_memory() {
    let _ = std::thread::Builder::new()
        .name("agora-trim".into())
        .spawn(|| {
            // SAFETY: glibc synchronizes its allocator. The argument is a byte count.
            unsafe { libc::malloc_trim(0) };
        });
}

/// See [`crate::machine_stats`]: `/proc/stat`'s first line and its `cpuN` lines, `/proc/meminfo`'s `MemTotal` and `MemAvailable`.
pub(crate) fn machine_stats() -> io::Result<crate::MachineStats> {
    let stat = std::fs::read_to_string("/proc/stat")?;
    let mem = std::fs::read_to_string("/proc/meminfo")?;
    let bad = || io::Error::from(io::ErrorKind::InvalidData);
    let (cpu_count, cpu_busy_ticks, cpu_total_ticks) = parse_cpu(&stat).ok_or_else(bad)?;
    let (memory_total_bytes, memory_available_bytes) = parse_meminfo(&mem).ok_or_else(bad)?;
    Ok(crate::MachineStats {
        cpu_count,
        cpu_busy_ticks,
        cpu_total_ticks,
        memory_total_bytes,
        memory_available_bytes,
    })
}

/// `(logical CPUs, busy ticks, all ticks)` from `/proc/stat`: the `cpu` line's first eight counters (user nice system idle iowait irq
/// softirq steal; guest time is already in user), idle and iowait being the idle part.
fn parse_cpu(text: &str) -> Option<(u32, u64, u64)> {
    let mut lines = text.lines();
    let first = lines.next()?;
    let mut f = first.split_whitespace();
    if f.next()? != "cpu" {
        return None;
    }
    let v: Vec<u64> = f.take(8).map(|x| x.parse().unwrap_or(0)).collect();
    if v.len() < 5 {
        return None;
    }
    let total: u64 = v.iter().sum();
    let idle = v[3].saturating_add(v[4]);
    let count = text
        .lines()
        .filter(|l| {
            l.strip_prefix("cpu")
                .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
        })
        .count();
    Some((
        u32::try_from(count).unwrap_or(u32::MAX).max(1),
        total.saturating_sub(idle),
        total,
    ))
}

/// `(total, available)` bytes from `/proc/meminfo` (its figures are in kB).
fn parse_meminfo(text: &str) -> Option<(u64, u64)> {
    let field = |name: &str| {
        text.lines().find_map(|l| {
            let rest = l.strip_prefix(name)?.strip_prefix(':')?;
            rest.split_whitespace().next()?.parse::<u64>().ok()
        })
    };
    let total = field("MemTotal")?;
    let available = field("MemAvailable").unwrap_or(0);
    Some((total.saturating_mul(1024), available.saturating_mul(1024)))
}

/// File system types that hold data on a local device.
const DATA_FILE_SYSTEMS: &[&str] = &[
    "ext2", "ext3", "ext4", "xfs", "btrfs", "zfs", "f2fs", "jfs", "reiserfs", "bcachefs", "nilfs2",
    "ntfs", "ntfs3", "fuseblk", "vfat", "exfat", "hfsplus",
];

/// A firmware boot partition (`/boot`, `/boot/efi`, `/efi`): small by design and holding no data, so never a disk to watch.
fn is_boot_mount(mount: &str) -> bool {
    mount == "/boot" || mount == "/efi" || mount.starts_with("/boot/")
}

/// The mounts of `/proc/self/mountinfo` that hold data (not a boot partition), as `(mount point, source)`, octal escapes (`\040` for a space) decoded.
fn parse_mountinfo(text: &str) -> Vec<(String, String)> {
    let unescape = |s: &str| {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'\\'
                && i + 3 < b.len()
                && (b'0'..=b'3').contains(&b[i + 1])
                && b[i + 2..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
            {
                out.push((b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0'));
                i += 4;
            } else {
                out.push(b[i]);
                i += 1;
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    text.lines()
        .filter_map(|l| {
            let (left, right) = l.split_once(" - ")?;
            let mount = left.split_whitespace().nth(4)?;
            let mut r = right.split_whitespace();
            let fstype = r.next()?;
            let source = r.next().unwrap_or("");
            let mount = unescape(mount);
            (DATA_FILE_SYSTEMS.contains(&fstype) && !is_boot_mount(&mount))
                .then(|| (mount, unescape(source)))
        })
        .collect()
}

/// The data mounts, one per source device (the shortest mount point stands for it), each with the `marks` that lie under one of
/// that device's mount points (the longest matching mount point decides), ordered as [`crate::disks`] says.
fn group_mounts(
    mounts: &[(String, String)],
    marks: &[std::path::PathBuf],
) -> Vec<(String, Vec<usize>)> {
    use std::path::Path;
    let mut groups: Vec<(String, String, Vec<usize>)> = Vec::new(); // (source, shortest mount, marks)
    for (mount, source) in mounts {
        match groups.iter_mut().find(|g| &g.0 == source) {
            Some(g) if mount.len() < g.1.len() => g.1 = mount.clone(),
            Some(_) => {}
            None => groups.push((source.clone(), mount.clone(), Vec::new())),
        }
    }
    for (k, mark) in marks.iter().enumerate() {
        let best = mounts
            .iter()
            .filter(|(m, _)| mark.starts_with(Path::new(m)))
            .max_by_key(|(m, _)| Path::new(m).components().count());
        if let Some((_, source)) = best {
            if let Some(g) = groups.iter_mut().find(|g| &g.0 == source) {
                g.2.push(k);
            }
        }
    }
    groups.sort_by(|a, b| {
        let rank = |g: &(String, String, Vec<usize>)| (g.1 != "/", g.2.is_empty());
        rank(a).cmp(&rank(b)).then_with(|| a.1.cmp(&b.1))
    });
    groups.into_iter().take(8).map(|(_, m, h)| (m, h)).collect()
}

/// See [`crate::disks`].
pub(crate) fn disks(marks: &[&std::path::Path]) -> io::Result<Vec<crate::DiskSpace>> {
    let text = std::fs::read_to_string("/proc/self/mountinfo")?;
    let marks: Vec<std::path::PathBuf> = marks
        .iter()
        .map(|m| std::fs::canonicalize(m).unwrap_or_else(|_| m.to_path_buf()))
        .collect();
    Ok(group_mounts(&parse_mountinfo(&text), &marks)
        .into_iter()
        .filter_map(|(mount, holds)| {
            let (total_bytes, free_bytes) =
                crate::unix::disk_space(std::path::Path::new(&mount)).ok()?;
            (total_bytes > 0).then_some(crate::DiskSpace {
                mount,
                total_bytes,
                free_bytes,
                holds,
            })
        })
        .collect())
}

/// See [`crate::terminate_if_started`]: a pidfd first, then the start time compared, then `SIGTERM` through the pidfd.
pub(crate) fn terminate_if_started(pid: u32, start: u64) -> io::Result<()> {
    signal_if_started(pid, start, libc::SIGTERM)
}

/// [`terminate_if_started`] with the signal given.
pub(crate) fn signal_if_started(pid: u32, start: u64, signal: libc::c_int) -> io::Result<()> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let gone = || io::Error::from(io::ErrorKind::NotFound);
    let raw =
        libc::pid_t::try_from(pid).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: pidfd_open takes a pid and flags and returns a new descriptor or -1.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, raw, 0u32) };
    if fd < 0 {
        let e = io::Error::last_os_error();
        return match e.raw_os_error() {
            Some(libc::ESRCH) => Err(gone()),
            // No pidfds on this kernel: the check, then the signal.
            Some(libc::ENOSYS) => {
                if crate::process_start_time(pid) != Some(start) {
                    return Err(gone());
                }
                // SAFETY: a plain signal to a positive pid number (0 never has a start time).
                if unsafe { libc::kill(raw, signal) } == 0 {
                    Ok(())
                } else {
                    Err(io::Error::last_os_error())
                }
            }
            _ => Err(e),
        };
    }
    // SAFETY: a descriptor pidfd_open just returned, owned from here on.
    let fd = unsafe { OwnedFd::from_raw_fd(fd as libc::c_int) };
    // The pidfd names one process from here on: the start time read now is that process's, or the pid's next owner's (then it differs,
    // or the signal below finds the pidfd's process gone).
    if crate::process_start_time(pid) != Some(start) {
        return Err(gone());
    }
    // SAFETY: a live pidfd, a signal number, no siginfo, no flags.
    let r = unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            fd.as_raw_fd(),
            signal,
            std::ptr::null::<libc::siginfo_t>(),
            0u32,
        )
    };
    if r < 0 {
        let e = io::Error::last_os_error();
        return Err(if e.raw_os_error() == Some(libc::ESRCH) {
            gone()
        } else {
            e
        });
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod machine_tests {
    use super::*;

    #[test]
    fn cpu_and_memory_are_read_from_proc() {
        let stat = "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 50 0 25 400 25 0 0 0 0 0\ncpu1 50 0 25 400 25 0 0 0 0 0\nintr 1 2\n";
        assert_eq!(parse_cpu(stat), Some((2, 150, 1000)));
        assert_eq!(parse_cpu("intr 1\n"), None);
        let mem = "MemTotal:       32000000 kB\nMemFree:  100 kB\nMemAvailable:   20000000 kB\n";
        assert_eq!(
            parse_meminfo(mem),
            Some((32_000_000 * 1024, 20_000_000 * 1024))
        );
        assert_eq!(parse_meminfo("MemFree: 1 kB\n"), None);
    }

    #[test]
    fn only_data_file_systems_count_once_per_device_with_their_marks() {
        let info = "\
29 1 259:6 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p6 rw
30 29 0:5 / /proc rw - proc proc rw
31 29 259:1 / /boot/efi rw - vfat /dev/nvme0n1p1 rw
32 29 0:30 / /run rw - tmpfs tmpfs rw
33 29 259:7 /@home /home rw - btrfs /dev/sdb1 rw
34 29 259:7 /@data /mnt/my\\040disk rw - btrfs /dev/sdb1 rw
35 29 0:40 / /snap/x ro - squashfs /dev/loop0 ro
36 29 259:2 / /boot rw - ext4 /dev/nvme0n1p2 rw
37 29 259:3 / /efi rw - vfat /dev/nvme0n1p3 rw
";
        let mounts = parse_mountinfo(info);
        assert_eq!(
            mounts.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>(),
            ["/", "/home", "/mnt/my disk"]
        );
        let marks = [
            std::path::PathBuf::from("/home/me/.agora"),
            std::path::PathBuf::from("/srv/work"),
        ];
        assert_eq!(
            group_mounts(&mounts, &marks),
            [("/".to_string(), vec![1]), ("/home".to_string(), vec![0]),]
        );
    }

    #[test]
    fn this_machine_reports_its_figures() {
        let m = machine_stats().unwrap();
        assert!(
            m.cpu_count >= 1 && m.cpu_total_ticks >= m.cpu_busy_ticks && m.memory_total_bytes > 0
        );
        let here = std::env::temp_dir();
        let d = disks(&[here.as_path()]).unwrap();
        assert!(!d.is_empty() && d.iter().all(|x| x.total_bytes >= x.free_bytes));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod service_tests {
    use super::*;
    use crate::{ServiceProblem, ServiceRefusal, ServiceSpec, ServiceState};
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::Path;

    /// A fake `systemctl` that records its arguments and answers from files beside it: `units/` is the unit folder, `enabled-<unit>`
    /// marks an enabled unit, `mode` holds `bus` (no user bus), `broken` (another failure), `new` (systemd's `not-found` word) or
    /// `failenable`. The real systemctl is never run.
    const FAKE: &str = r#"#!/bin/sh
d=$(dirname "$0")
printf '%s\n' "$*" >> "$d/log"
mode=$(cat "$d/mode" 2>/dev/null)
case "$mode" in
  bus) echo "Failed to connect to bus: No medium found" >&2; exit 1;;
  broken) echo "Access denied" >&2; exit 1;;
esac
[ "$1" = --user ] || { echo "not --user" >&2; exit 99; }
shift
case "$1" in
  probe) exit 0;;
  is-enabled)
    if [ -f "$d/units/$2" ]; then
      if [ -e "$d/enabled-$2" ]; then echo enabled; exit 0; fi
      echo disabled; exit 1
    fi
    if [ "$mode" = new ]; then echo not-found; exit 4; fi
    echo "Failed to get unit file state for $2: No such file or directory" >&2; exit 1;;
  enable)
    if [ "$mode" = failenable ]; then echo "Failed to enable unit: boom" >&2; exit 1; fi
    touch "$d/enabled-$2";;
  disable) [ "$2" = --now ] && shift; rm -f "$d/enabled-$2";;
  show)
    u="$6"; f=""
    [ -f "$d/units/$u" ] && f="$d/units/$u"
    [ "$mode" = elsewhere ] && f=""
    echo "FragmentPath=$f"
    di=""
    for x in "$d/units/$u.d/"*.conf "$d/units/agora-.service.d/"*.conf; do [ -e "$x" ] && di="$di $x"; done
    echo "DropInPaths=${di# }";;
  daemon-reload|start) ;;
  *) exit 98;;
esac
"#;

    struct Fake {
        dir: PathBuf,
        systemd: Systemd,
    }

    impl Fake {
        fn new(tag: &str) -> Fake {
            let dir =
                std::env::temp_dir().join(format!("agora-systemd-{}-{tag}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let script = dir.join("systemctl");
            fs::write(&script, FAKE).unwrap();
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
            let systemd = Systemd {
                systemctl: script,
                unit_dir: dir.join("units"),
            };
            // A test thread forking at the moment the script was written can hold it open for a moment (ETXTBSY): wait it out.
            for _ in 0..100 {
                if systemd.run(&["probe"]).is_ok() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            fs::write(dir.join("log"), "").unwrap();
            Fake { dir, systemd }
        }
        fn mode(&self, m: &str) {
            fs::write(self.dir.join("mode"), m).unwrap();
        }
        fn log(&self) -> String {
            fs::read_to_string(self.dir.join("log")).unwrap()
        }
        fn unit(&self) -> PathBuf {
            self.dir.join("units").join("agora-node.service")
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn spec(home: &Path) -> ServiceSpec {
        ServiceSpec {
            name: "agora-node".into(),
            description: "Starts the Agora node when you log in (it keeps it running).".into(),
            program: PathBuf::from("/opt/agora/bin/agora"),
            args: vec![
                "supervise".into(),
                "node".into(),
                "--home".into(),
                home.as_os_str().to_owned(),
                "--log".into(),
            ],
            env: vec![("PATH".into(), "/usr/local/bin:/usr/bin".into())],
            work_dir: home.to_path_buf(),
            restart_supervisor_on_failure: true,
            keep_children_on_stop: false,
        }
    }

    #[test]
    fn the_unit_runs_the_supervisor_in_the_foreground_and_restarts_it_only_after_a_failure() {
        let text = unit_text(&spec(Path::new("/home/u/.agora"))).unwrap();
        assert_eq!(
            text,
            "# Login service (ADR-0062 item 6): written and removed by its own service command; edits are not kept.\n\
             [Unit]\nDescription=Starts the Agora node when you log in (it keeps it running).\n\n[Service]\nType=simple\n\
             ExecStart=\"/opt/agora/bin/agora\" \"supervise\" \"node\" \"--home\" \"/home/u/.agora\" \"--log\"\n\
             WorkingDirectory=/home/u/.agora\nEnvironment=\"PATH=/usr/local/bin:/usr/bin\"\nKillMode=control-group\n\
             TimeoutStopSec=25\nRestart=on-failure\n\n[Install]\nWantedBy=default.target\n"
        );
        let mut s = spec(Path::new("/home/u/.agora"));
        s.restart_supervisor_on_failure = false;
        assert!(!unit_text(&s).unwrap().contains("Restart="));
    }

    #[test]
    fn only_a_unit_that_keeps_its_children_uses_kill_mode_process() {
        let mut s = spec(Path::new("/home/u/.agora"));
        let hub = unit_text(&s).unwrap();
        assert!(hub.contains("KillMode=control-group\nTimeoutStopSec=25\n"));
        assert!(!hub.contains("KillMode=process"));
        s.keep_children_on_stop = true;
        let node = unit_text(&s).unwrap();
        assert!(node.contains("KillMode=process\nTimeoutStopSec=25\n"));
        assert!(!node.contains("control-group"));
        // Only that line differs: the quoting and the rest are the same.
        assert_eq!(
            node.replace("KillMode=process", "KillMode=control-group"),
            hub
        );
    }

    #[test]
    fn tricky_paths_are_quoted_for_systemd_without_a_shell() {
        let home = Path::new("/home/u/my \"q\" 'x' 50% $HOME ${X} ö ş/");
        let mut s = spec(home);
        // A backslash is refused in the folder, but an argument carries it escaped inside its quotes.
        s.args[3] = "/home/u/my \"q\" 'x' 50% $HOME ${X} ö\\ ş/".into();
        s.program = PathBuf::from("/opt/my apps/agora");
        s.description = "100%\nsure".into();
        let text = unit_text(&s).unwrap();
        assert!(
            text.contains(
                "ExecStart=\"/opt/my apps/agora\" \"supervise\" \"node\" \"--home\" \
                 \"/home/u/my \\\"q\\\" 'x' 50%% $$HOME $${X} ö\\\\ ş/\" \"--log\"\n"
            ),
            "{text}"
        );
        assert!(
            text.contains("WorkingDirectory=/home/u/my \"q\" 'x' 50%% $HOME ${X} ö ş/\n"),
            "{text}"
        );
        assert!(text.contains("Description=100%% sure\n"), "{text}");
        // One line per setting: nothing a value holds starts a new one.
        assert_eq!(text.lines().count(), 15, "{text}");
    }

    #[test]
    fn a_line_break_a_nul_a_relative_path_or_bytes_that_are_not_utf8_are_refused() {
        let base = spec(Path::new("/home/u/.agora"));
        let refused = |s: &ServiceSpec| {
            assert_eq!(
                unit_text(s).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
            service_refusal(s).unwrap().1
        };
        let mut s = base.clone();
        s.args[3] = "/home/u/a\nExecStartPre=/bin/evil".into();
        assert_eq!(refused(&s), ServiceRefusal::ControlCharacter);
        let mut s = base.clone();
        s.args[3] = OsString::from_vec(b"/home/u/a\0b".to_vec());
        assert_eq!(refused(&s), ServiceRefusal::ControlCharacter);
        let mut s = base.clone();
        s.program = PathBuf::from("agora");
        assert_eq!(refused(&s), ServiceRefusal::NotAbsolute);
        let mut s = base.clone();
        s.work_dir = PathBuf::from("rel/home");
        assert_eq!(refused(&s), ServiceRefusal::NotAbsolute);
        let mut s = base.clone();
        s.work_dir = PathBuf::from("/home/u/trailing ");
        assert_eq!(refused(&s), ServiceRefusal::CannotCarry);
        let mut s = base.clone();
        s.args[3] = OsString::from_vec(b"/home/u/\xff".to_vec());
        assert_eq!(refused(&s), ServiceRefusal::CannotCarry);
        assert_eq!(service_refusal(&base), None);
        // `%` is written `%%` here, not refused (Windows refuses it).
        let mut s = base;
        s.args[3] = "/home/u/50%".into();
        assert_eq!(service_refusal(&s), None);
    }

    #[test]
    fn only_full_path_entries_of_path_go_into_the_unit_in_their_order() {
        let mut s = spec(Path::new("/h"));
        s.env = vec![
            ("HOME".into(), "/elsewhere".into()),
            (
                "PATH".into(),
                "/usr/bin::relative:./x:/a b/%x:/c\"d:/e$F:".into(),
            ),
            ("SECRET".into(), "token".into()),
        ];
        let text = unit_text(&s).unwrap();
        assert!(
            text.contains("Environment=\"PATH=/usr/bin:/a b/%%x:/c\\\"d:/e$F\"\n"),
            "{text}"
        );
        assert_eq!(text.matches("Environment=").count(), 1, "{text}");
        assert!(!text.contains("SECRET") && !text.contains("/elsewhere"));
        s.env = vec![("PATH".into(), ":relative:".into())];
        assert!(!unit_text(&s).unwrap().contains("Environment="));
    }

    #[test]
    fn a_unit_agora_wrote_is_rewritten_when_its_text_changed_and_one_it_did_not_write_never() {
        let f = Fake::new("rewrite");
        let mut s = spec(&f.dir);
        f.systemd.install(&s).unwrap();
        let unit = f.unit();
        // Same text: nothing differs and the file is not rewritten.
        assert!(!f.systemd.differs(&s).unwrap());
        let inode = fs::metadata(&unit).unwrap().ino();
        f.systemd.install(&s).unwrap();
        assert_eq!(fs::metadata(&unit).unwrap().ino(), inode);
        // A newer setting: the file Agora wrote is replaced (owner-only) and systemd reloaded, never restarted.
        s.keep_children_on_stop = true;
        assert!(f.systemd.differs(&s).unwrap());
        f.systemd.install(&s).unwrap();
        let text = fs::read_to_string(&unit).unwrap();
        assert!(text.contains("KillMode=process\n"), "{text}");
        assert_eq!(fs::metadata(&unit).unwrap().mode() & 0o777, 0o600);
        assert!(!f.systemd.differs(&s).unwrap());
        assert!(f.log().ends_with("--user enable agora-node.service\n"));
        assert!(!f.log().contains("restart"));
        // A file without Agora's first line is refused and left as it is.
        fs::write(&unit, "[Service]\nExecStart=/bin/true\n").unwrap();
        s.keep_children_on_stop = false;
        let e = f.systemd.install(&s).unwrap_err();
        assert_eq!(
            crate::service_problem(&e),
            Some(&ServiceProblem::NotOurs(unit.clone()))
        );
        assert_eq!(
            fs::read_to_string(&unit).unwrap(),
            "[Service]\nExecStart=/bin/true\n"
        );
    }

    #[test]
    fn install_writes_a_private_unit_once_and_registers_it_without_starting_it() {
        let f = Fake::new("install");
        let s = spec(&f.dir);
        f.systemd.install(&s).unwrap();
        let unit = f.unit();
        assert_eq!(fs::metadata(&unit).unwrap().mode() & 0o777, 0o600);
        assert_eq!(
            fs::metadata(f.dir.join("units")).unwrap().mode() & 0o777,
            0o700
        );
        assert!(fs::read_to_string(&unit).unwrap().contains("ExecStart="));
        assert_eq!(
            f.log(),
            "--user daemon-reload\n--user show -p FragmentPath -p DropInPaths agora-node.service\n\
             --user enable agora-node.service\n"
        );
        assert_eq!(
            f.systemd.status("agora-node").unwrap(),
            ServiceState::Installed { enabled: true }
        );
        // The same unit again: the file is not rewritten.
        let inode = fs::metadata(&unit).unwrap().ino();
        f.systemd.install(&s).unwrap();
        assert_eq!(fs::metadata(&unit).unwrap().ino(), inode);
        f.systemd.start("agora-node").unwrap();
        assert!(f.log().ends_with("--user start agora-node.service\n"));
        assert!(!f.log().contains("--now"));
    }

    #[test]
    fn a_link_at_the_units_place_is_refused_and_its_target_left_alone() {
        let f = Fake::new("link");
        fs::create_dir_all(f.dir.join("units")).unwrap();
        let target = f.dir.join("target");
        fs::write(&target, "mine").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&target, f.unit()).unwrap();
        let e = f.systemd.install(&spec(&f.dir)).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(
            crate::service_problem(&e),
            Some(&ServiceProblem::InTheWay(f.unit()))
        );
        assert_eq!(fs::read_to_string(&target).unwrap(), "mine");
        assert_eq!(fs::metadata(&target).unwrap().mode() & 0o777, 0o644);
        assert!(fs::symlink_metadata(f.unit())
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(!f.log().contains("enable"));
    }

    #[test]
    fn a_failed_registration_takes_its_new_unit_back() {
        let f = Fake::new("rollback");
        f.mode("failenable");
        let e = f.systemd.install(&spec(&f.dir)).unwrap_err();
        assert!(e.to_string().contains("boom"), "{e}");
        assert!(!f.unit().exists());
    }

    #[test]
    fn remove_twice_or_after_the_unit_was_deleted_by_hand_is_safe() {
        let f = Fake::new("remove");
        assert!(!f.systemd.remove("agora-node").unwrap());
        f.systemd.install(&spec(&f.dir)).unwrap();
        fs::write(f.dir.join("log"), "").unwrap();
        assert!(f.systemd.remove("agora-node").unwrap());
        assert!(!f.unit().exists());
        assert_eq!(
            f.log(),
            "--user is-enabled agora-node.service\n--user disable --now agora-node.service\n--user daemon-reload\n"
        );
        assert!(!f.systemd.remove("agora-node").unwrap());
        assert_eq!(
            f.systemd.status("agora-node").unwrap(),
            ServiceState::NotInstalled
        );
        // Deleted by hand: nothing registered is found, and nothing is touched.
        f.systemd.install(&spec(&f.dir)).unwrap();
        fs::remove_file(f.unit()).unwrap();
        assert!(!f.systemd.remove("agora-node").unwrap());
    }

    #[test]
    fn status_tells_not_found_from_a_missing_user_bus_and_other_failures() {
        let f = Fake::new("status");
        assert_eq!(
            f.systemd.status("agora-node").unwrap(),
            ServiceState::NotInstalled
        );
        f.mode("new");
        assert_eq!(
            f.systemd.status("agora-node").unwrap(),
            ServiceState::NotInstalled
        );
        f.mode("");
        f.systemd.install(&spec(&f.dir)).unwrap();
        fs::remove_file(f.dir.join("enabled-agora-node.service")).unwrap();
        assert_eq!(
            f.systemd.status("agora-node").unwrap(),
            ServiceState::Installed { enabled: false }
        );
        f.mode("bus");
        let e = f.systemd.status("agora-node").unwrap_err();
        assert_eq!(
            crate::service_problem(&e),
            Some(&ServiceProblem::NoUserManager)
        );
        // A failing manager is never taken for "not installed", and remove/install stop there too.
        assert!(f.systemd.remove("agora-node").is_err());
        assert!(f.unit().exists());
        f.mode("broken");
        let e = f.systemd.status("agora-node").unwrap_err();
        assert_eq!(crate::service_problem(&e), None);
        assert!(e.to_string().contains("Access denied"), "{e}");
    }

    /// A unit of the same name written by hand (as on the maintainer's own machine) is never replaced, turned off or deleted.
    #[test]
    fn a_unit_agora_did_not_write_is_left_as_it_is() {
        let f = Fake::new("theirs");
        fs::create_dir_all(f.dir.join("units")).unwrap();
        let theirs = "[Unit]\nDescription=Local agent node\n\n[Service]\nExecStart=/usr/bin/agora node run\n";
        fs::write(f.unit(), theirs).unwrap();
        fs::write(f.dir.join("enabled-agora-node.service"), "").unwrap();
        assert_eq!(f.systemd.foreign("agora-node").unwrap(), Some(f.unit()));
        let e = f.systemd.remove("agora-node").unwrap_err();
        assert_eq!(
            crate::service_problem(&e),
            Some(&ServiceProblem::NotOurs(f.unit()))
        );
        let e = f.systemd.install(&spec(&f.dir)).unwrap_err();
        assert_eq!(
            crate::service_problem(&e),
            Some(&ServiceProblem::NotOurs(f.unit()))
        );
        assert_eq!(fs::read_to_string(f.unit()).unwrap(), theirs);
        assert!(f.dir.join("enabled-agora-node.service").exists());
        assert!(!f.log().contains("disable") && !f.log().contains("daemon-reload"));
        // Registered from another folder: foreign too, named by the unit.
        fs::remove_file(f.unit()).unwrap();
        assert_eq!(f.systemd.foreign("agora-node").unwrap(), None);
        f.systemd.install(&spec(&f.dir)).unwrap();
        assert_eq!(f.systemd.foreign("agora-node").unwrap(), None);
    }

    /// A drop-in left from a hand-made unit (`agora-node.service.d/`, `agora-.service.d/`) would change what Agora's unit runs: the
    /// install is refused and taken back, nothing is enabled; `drop_ins` names them for `remove`.
    #[test]
    fn a_drop_in_or_another_unit_file_refuses_the_install_and_takes_it_back() {
        for dir in ["agora-node.service.d", "agora-.service.d"] {
            let f = Fake::new(&format!("dropin-{dir}"));
            let d = f.dir.join("units").join(dir);
            fs::create_dir_all(&d).unwrap();
            fs::write(
                d.join("10-local-build.conf"),
                "[Service]\nExecStart=\nExecStart=/x\n",
            )
            .unwrap();
            let e = f.systemd.install(&spec(&f.dir)).unwrap_err();
            assert_eq!(
                crate::service_problem(&e),
                Some(&ServiceProblem::Overridden(vec![
                    d.join("10-local-build.conf")
                ]))
            );
            assert!(!f.unit().exists(), "the unit was not taken back");
            assert!(!f.log().contains("enable"), "{}", f.log());
            assert!(f.log().ends_with("--user daemon-reload\n"), "{}", f.log());
            assert_eq!(
                f.systemd.drop_ins("agora-node").unwrap(),
                vec![d.join("10-local-build.conf")]
            );
        }
        // systemd reads its units from another folder: refused, named, taken back.
        let f = Fake::new("elsewhere");
        f.mode("elsewhere");
        let e = f.systemd.install(&spec(&f.dir)).unwrap_err();
        assert_eq!(
            crate::service_problem(&e),
            Some(&ServiceProblem::NotLoaded(f.unit()))
        );
        assert!(!f.unit().exists());
    }

    /// The executable is the first word: systemd expands no variable there and does not undo `$$`, so `$` stays as it is; `%` is still
    /// a specifier; a quote or a backslash makes systemd refuse it, so Agora refuses it first.
    #[test]
    fn the_program_path_is_written_as_systemd_runs_it() {
        let mut s = spec(Path::new("/home/u/h"));
        s.program = PathBuf::from("/opt/d$X/p%q/my apps/agora");
        s.args[1] = "n$o%de".into();
        let text = unit_text(&s).unwrap();
        assert!(
            text.contains("ExecStart=\"/opt/d$X/p%%q/my apps/agora\" \"supervise\" \"n$$o%%de\" "),
            "{text}"
        );
        for bad in ["/opt/q\"x/agora", "/opt/a'b/agora", "/opt/b\\c/agora"] {
            let mut s = spec(Path::new("/home/u/h"));
            s.program = PathBuf::from(bad);
            assert_eq!(
                service_refusal(&s).unwrap().1,
                ServiceRefusal::ProgramCharacter,
                "{bad}"
            );
            assert!(unit_text(&s).is_err());
        }
    }

    /// The same unit checked by systemd itself, offline (`systemd-analyze verify` in a scratch folder: it loads the file and starts
    /// nothing). Skipped, with a note, where systemd-analyze is not installed.
    #[test]
    fn systemd_itself_accepts_the_unit_with_odd_paths() {
        let Some(analyze) = std::env::var_os("PATH").and_then(|p| {
            std::env::split_paths(&p)
                .filter(|d| d.is_absolute())
                .map(|d| d.join("systemd-analyze"))
                .find(|p| p.is_file())
        }) else {
            eprintln!("note: systemd-analyze not found; the unit was not checked by systemd");
            return;
        };
        let f = Fake::new("analyze");
        let bin = f.dir.join("d$X p%q");
        fs::create_dir_all(&bin).unwrap();
        let program = bin.join("agora");
        fs::write(&program, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let home = f.dir.join("home 50% $HOME 'q' \"d\"");
        fs::create_dir_all(&home).unwrap();
        let mut s = spec(&home);
        s.program = program;
        s.env = vec![("PATH".into(), "/usr/bin:/a b/%x:/c\"d".into())];
        let unit = f.dir.join("agora-analyze.service");
        fs::write(&unit, unit_text(&s).unwrap()).unwrap();
        let scratch = f.dir.join("scratch");
        fs::create_dir_all(&scratch).unwrap();
        let out = std::process::Command::new(analyze)
            .args(["verify", "--man=no", "--generators=no"])
            .arg(&unit)
            .env_clear()
            .env("HOME", &scratch)
            .env("XDG_CONFIG_HOME", scratch.join("cfg"))
            .env("XDG_RUNTIME_DIR", scratch.join("run"))
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.status.success(), "{said}");
        assert!(
            !said.contains("not executable") && !said.contains("special characters"),
            "{said}"
        );
    }

    #[test]
    fn a_drop_in_path_with_a_space_stays_whole() {
        assert_eq!(
            split_drop_ins("/x/my dir/a.conf /y/b.conf /z/two  spaces.conf"),
            vec![
                PathBuf::from("/x/my dir/a.conf"),
                PathBuf::from("/y/b.conf"),
                PathBuf::from("/z/two  spaces.conf")
            ]
        );
        assert!(split_drop_ins("").is_empty());
    }

    #[test]
    fn show_is_read_by_its_keys() {
        assert_eq!(
            read_show("DropInPaths=/a/x.conf /b/y.conf\nFragmentPath=/u/agora-node.service\n"),
            (
                Some(PathBuf::from("/u/agora-node.service")),
                vec![PathBuf::from("/a/x.conf"), PathBuf::from("/b/y.conf")]
            )
        );
        assert_eq!(
            read_show("FragmentPath=\nDropInPaths=\n"),
            (None, Vec::new())
        );
    }

    /// Only `enabled` starts at login; every other state systemctl can answer is present but not starting by itself.
    #[test]
    fn each_is_enabled_answer_maps_to_one_state() {
        use std::os::unix::process::ExitStatusExt;
        let out = |word: &str, code: i32, err: &str| std::process::Output {
            status: std::process::ExitStatus::from_raw(code << 8),
            stdout: if word.is_empty() {
                Vec::new()
            } else {
                format!("{word}\n").into_bytes()
            },
            stderr: err.as_bytes().to_vec(),
        };
        for w in ["enabled", "enabled-runtime"] {
            assert_eq!(
                read_is_enabled(&out(w, 0, "")).unwrap(),
                ServiceState::Installed { enabled: true },
                "{w}"
            );
        }
        for w in [
            "disabled",
            "static",
            "indirect",
            "generated",
            "alias",
            "transient",
            "masked",
            "masked-runtime",
            "linked",
            "linked-runtime",
            "bad",
        ] {
            let code = if w == "disabled" || w.starts_with("masked") || w == "bad" {
                1
            } else {
                0
            };
            assert_eq!(
                read_is_enabled(&out(w, code, "")).unwrap(),
                ServiceState::Installed { enabled: false },
                "{w}"
            );
        }
        assert_eq!(
            read_is_enabled(&out("not-found", 4, "")).unwrap(),
            ServiceState::NotInstalled
        );
        assert_eq!(
            read_is_enabled(&out(
                "",
                1,
                "Failed to get unit file state for x.service: No such file or directory"
            ))
            .unwrap(),
            ServiceState::NotInstalled
        );
        let e =
            read_is_enabled(&out("", 1, "Failed to connect to bus: No medium found")).unwrap_err();
        assert_eq!(
            crate::service_problem(&e),
            Some(&ServiceProblem::NoUserManager)
        );
        assert!(read_is_enabled(&out("", 1, "Access denied")).is_err());
        assert!(read_is_enabled(&out("something-new", 0, "")).is_err());
    }

    /// A folder with a backslash is refused (`WorkingDirectory=` is unquoted; a trailing one would join the next line).
    #[test]
    fn a_backslash_in_the_folder_is_refused() {
        for home in ["/home/u/home\\", "/home/u/a\\b"] {
            let s = spec(Path::new(home));
            assert_eq!(
                service_refusal(&s).unwrap().1,
                ServiceRefusal::Backslash,
                "{home}"
            );
            assert_eq!(
                unit_text(&s).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
        // In an argument, inside its quotes, it is escaped.
        let mut s = spec(Path::new("/home/u/h"));
        s.args[1] = "a\\b".into();
        assert!(unit_text(&s).unwrap().contains(" \"a\\\\b\" "));
    }

    /// Root (`sudo`) is refused before anything is written, and so is a missing HOME, each with its own problem.
    #[test]
    fn root_and_a_missing_home_are_refused() {
        let e = unit_dir_for(0, Some("/h/.config".into()), Some("/h".into())).unwrap_err();
        assert_eq!(crate::service_problem(&e), Some(&ServiceProblem::Root));
        let e = unit_dir_for(1000, None, None).unwrap_err();
        assert_eq!(
            crate::service_problem(&e),
            Some(&ServiceProblem::NoConfigFolder)
        );
        let e = unit_dir_for(1000, Some("rel".into()), Some("also-rel".into())).unwrap_err();
        assert_eq!(
            crate::service_problem(&e),
            Some(&ServiceProblem::NoConfigFolder)
        );
        assert_eq!(
            unit_dir_for(1000, Some("rel".into()), Some("/h".into())).unwrap(),
            PathBuf::from("/h/.config/systemd/user")
        );
        assert_eq!(
            unit_dir_for(1000, Some("/x".into()), Some("/h".into())).unwrap(),
            PathBuf::from("/x/systemd/user")
        );
    }

    /// `systemctl` is run by the full path found in a full-path folder of `PATH`: empty, `.` and relative entries are skipped.
    #[test]
    fn systemctl_is_found_only_in_full_path_folders() {
        let f = Fake::new("lookup");
        let planted = f.dir.join("rel");
        fs::create_dir_all(&planted).unwrap();
        fs::copy(f.dir.join("systemctl"), planted.join("systemctl")).unwrap();
        // Relative entries first: only the full-path folder counts.
        let path = std::env::join_paths([
            PathBuf::from(""),
            PathBuf::from("."),
            PathBuf::from("rel"),
            f.dir.clone(),
        ])
        .unwrap();
        assert_eq!(systemctl_in(&path), Some(f.dir.join("systemctl")));
        let only_relative =
            std::env::join_paths([PathBuf::from("rel"), PathBuf::from("")]).unwrap();
        assert_eq!(systemctl_in(&only_relative), None);
        // A file that is not executable is not taken.
        let plain = f.dir.join("plain");
        fs::create_dir_all(&plain).unwrap();
        fs::write(plain.join("systemctl"), "").unwrap();
        assert_eq!(systemctl_in(plain.as_os_str()), None);
    }

    #[test]
    fn a_unit_name_is_one_plain_word() {
        let f = Fake::new("name");
        for bad in ["", "../x", "a b", "a/b", ".hidden", "a\nb"] {
            assert_eq!(
                f.systemd.status(bad).unwrap_err().kind(),
                io::ErrorKind::InvalidInput,
                "{bad:?}"
            );
        }
        assert_eq!(f.log(), "");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod held_folder_rule_tests {
    use std::os::unix::process::CommandExt;
    use std::path::{Path, PathBuf};

    /// F1022: a rule for the held folder, or for a path below it, names the held folder even while its path leads to another
    /// folder (swapped for a link while the rules are made, swapped back before the start). The process is confined with those
    /// rules and tries to write in both folders.
    #[test]
    fn rules_at_or_below_the_held_folder_name_it_whatever_its_path_leads_to() {
        if !super::sandbox_supported() {
            eprintln!("skipped: no Landlock on this machine");
            return;
        }
        let base = std::env::temp_dir().join(format!("agora-held-rules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        let (own, other) = (base.join("own/x"), base.join("other/x"));
        for d in [&own, &other] {
            std::fs::create_dir_all(d.join("sub")).unwrap();
        }
        let system: Vec<PathBuf> = ["/usr", "/bin", "/lib", "/lib64", "/etc"]
            .iter()
            .map(PathBuf::from)
            .collect();
        // Codex review: the folder named through a link to `base` (the spelling a start was given; the hold resolved it).
        let alias = base.join("alias");
        std::os::unix::fs::symlink(&base, &alias).unwrap();
        let spelled = alias.join("own/x");
        // Whether a confined `sh` may write `file`: one process per file, so nothing it did before decides.
        let writes = |write: &Path, file: &Path| {
            let held = crate::HeldFolder::open(&own).unwrap();
            std::fs::rename(&own, own.with_file_name("x.old")).unwrap();
            std::os::unix::fs::symlink(&other, &own).unwrap();
            let sb = crate::Sandbox::new(system.clone(), vec![write.to_path_buf()]);
            let rules = super::ruleset(&sb, Some(&held), Some(&spelled)).unwrap();
            std::fs::remove_file(&own).unwrap();
            std::fs::rename(own.with_file_name("x.old"), &own).unwrap();
            let mut cmd = std::process::Command::new("/bin/sh");
            cmd.args(["-c", "echo x > \"$1\"", "sh"]).arg(file);
            // SAFETY: the closure only applies a ruleset made before the fork (async-signal-safe calls).
            unsafe { cmd.pre_exec(move || rules.enforce()) };
            let ok = cmd.status().unwrap().success();
            let _ = std::fs::remove_file(file);
            ok
        };
        for write in [
            own.clone(),
            own.join("sub"),
            spelled.clone(),
            spelled.join("sub"),
        ] {
            assert!(writes(&write, &own.join("sub/f")), "{write:?}");
            assert!(!writes(&write, &other.join("sub/f")), "{write:?}");
        }
        // A spelling inside the held folder (a link there to the folder itself), retargeted while the rules are made: entries below
        // it are the held folder's, not what the link leads to by then.
        let inner = own.join("self");
        std::os::unix::fs::symlink(&own, &inner).unwrap();
        let held = crate::HeldFolder::open(&own).unwrap();
        std::fs::remove_file(&inner).unwrap();
        std::os::unix::fs::symlink(&other, &inner).unwrap();
        let sb = crate::Sandbox::new(system.clone(), vec![inner.join("sub")]);
        let rules = super::ruleset(&sb, Some(&held), Some(&inner)).unwrap();
        let mut cmd = std::process::Command::new("/bin/sh");
        cmd.args(["-c", "echo x > \"$1\" && echo x > \"$2\"", "sh"])
            .arg(own.join("sub/f"))
            .arg(other.join("sub/f"));
        // SAFETY: the closure only applies a ruleset made before the fork (async-signal-safe calls).
        unsafe { cmd.pre_exec(move || rules.enforce()) };
        assert!(!cmd.status().unwrap().success());
        assert!(own.join("sub/f").exists(), "the held folder's own rule");
        assert!(!other.join("sub/f").exists(), "the retargeted link's rule");
        let _ = std::fs::remove_dir_all(base);
    }

    /// Codex review of F1021: a folder the user may enter but not list (search permission only) can be held, is in place, and a
    /// process started in it runs there.
    #[test]
    fn a_folder_that_can_be_entered_but_not_listed_can_be_held_and_started_in() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("agora-held-search-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("x")).unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        let (dir, out) = (base.join("x"), base.join("out"));
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o300)).unwrap();
        let held = crate::HeldFolder::open(&dir);
        let mut ran = String::new();
        if let Ok(held) = &held {
            assert!(held.in_place());
            let mut cfg = crate::PtyConfig::new(vec![
                "/bin/sh".into(),
                "-c".into(),
                format!("pwd -P > '{}'", out.display()),
            ]);
            cfg.cwd = Some(dir.clone());
            let mut pty = crate::spawn_in(&cfg, held).unwrap();
            let _ = pty.wait();
            ran = std::fs::read_to_string(&out).unwrap_or_default();
        }
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let _ = std::fs::remove_dir_all(&base);
        assert!(held.is_ok(), "{held:?}");
        assert_eq!(ran.trim(), dir.to_str().unwrap());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod closed_grant_tests {
    use std::path::{Path, PathBuf};

    /// The refusal a ruleset was made with, if any (`None`: it was made).
    fn refusal(sb: &crate::Sandbox, held: Option<&crate::HeldFolder>) -> Option<String> {
        match super::ruleset(sb, held, None) {
            Ok(_) => None,
            Err(e) => Some(
                crate::sandbox_refusal(&e)
                    .map_or_else(|| format!("not a refusal: {e}"), |r| r.token().to_string()),
            ),
        }
    }

    fn grant(write: &Path, closed: &[PathBuf]) -> crate::Sandbox {
        let mut sb = crate::Sandbox::new(vec![], vec![write.to_path_buf()]);
        sb.closed = closed.to_vec();
        sb
    }

    /// #1150: the node checks the grants by name before the start, then Landlock opens them again. A grant that is a link by then
    /// (swapped in a place another agent may write) into the node's folder, to its data folder or to its control token is refused
    /// on what was opened; a link elsewhere, a real folder and a folder below a closed one (the agent's worktree) are granted. #1146:
    /// a link below a closed folder is refused too, but where a user may link to (`closed_links_ok`).
    #[test]
    fn a_grant_that_leads_to_or_above_a_closed_path_when_opened_is_refused() {
        if !super::sandbox_supported() {
            eprintln!("skipped: no Landlock on this machine");
            return;
        }
        let base = std::env::temp_dir().join(format!("agora-closed-grant-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        let (home, data, worktree, shared, elsewhere) = (
            base.join("node"),
            base.join("node/data"),
            base.join("node/worktrees/w"),
            base.join("shared"),
            base.join("elsewhere"),
        );
        for d in [&data, &worktree, &shared, &elsewhere] {
            std::fs::create_dir_all(d).unwrap();
        }
        let token = home.join("control.token");
        std::fs::write(&token, "t").unwrap();
        let closed = vec![
            token.clone(),
            home.clone(),
            data.clone(),
            base.join("node/missing/deeper"),
        ];
        let link = shared.join("grant");
        let point = |to: &Path| {
            let _ = std::fs::remove_file(&link);
            let _ = std::fs::remove_dir(&link);
            std::os::unix::fs::symlink(to, &link).unwrap();
        };
        let refused = Some("protected_path_reachable".to_string());
        for to in [&home, &data, &token, &base] {
            point(to);
            assert_eq!(refusal(&grant(&link, &closed), None), refused, "{to:?}");
        }
        // Only the missing path closed: it counts from its nearest existing folder.
        point(&home);
        let missing = vec![base.join("node/missing/deeper")];
        assert_eq!(refusal(&grant(&link, &missing), None), refused);
        // A link elsewhere, a real folder and a folder below a closed one are granted, as before.
        point(&elsewhere);
        assert_eq!(refusal(&grant(&link, &closed), None), None);
        assert_eq!(refusal(&grant(&shared, &closed), None), None);
        assert_eq!(refusal(&grant(&worktree, &closed), None), None);
        // A relative closed path (here a missing one) counts from the current folder.
        let cwd = std::env::current_dir().unwrap();
        let local = cwd.join(format!("agora-closed-local-{}", std::process::id()));
        point(&cwd);
        assert_eq!(
            refusal(&grant(&link, &[local.file_name().unwrap().into()]), None),
            refused,
            "a missing relative path counts from the current folder"
        );
        // Nothing closed: nothing is compared.
        point(&home);
        assert_eq!(refusal(&grant(&link, &[]), None), None);
        // An entry below the held folder is opened through its handle (F1022) and compared the same way.
        let held = crate::HeldFolder::open(&shared).unwrap();
        assert_eq!(refusal(&grant(&link, &closed), Some(&held)), refused);
        // A closed path spelled through a link on the way (`spelled/via/data`, `via` a link to `elsewhere`): the folder above it by
        // name (`spelled`) is refused too, as the node's own check compares names, and so is where it leads.
        let spelled = base.join("spelled");
        std::fs::create_dir_all(&spelled).unwrap();
        std::os::unix::fs::symlink(&elsewhere, spelled.join("via")).unwrap();
        std::fs::create_dir_all(elsewhere.join("data")).unwrap();
        let through = vec![spelled.join("via/data")];
        for to in [&spelled, &elsewhere] {
            point(to);
            assert_eq!(refusal(&grant(&link, &through), None), refused, "{to:?}");
        }
        // A closed path that cannot be looked at (a loop of links on the way, not a missing name) refuses the start: it never
        // counts from a folder further up.
        let ring = base.join("ring");
        std::os::unix::fs::symlink(&ring, &ring).unwrap();
        point(&elsewhere);
        assert_eq!(
            refusal(&grant(&link, &[ring.join("data")]), None),
            Some("protected_path_unresolved".to_string())
        );
        // #1146: a grant spelled elsewhere that leads below a closed folder (swapped after the node's check) is refused on what was
        // opened, a folder or a file, and through the held folder too; one that leads where a user may link to (the worktrees) is
        // granted, and so is one spelled below the closed folder where it really is.
        let secrets = data.join("secrets");
        std::fs::create_dir_all(&secrets).unwrap();
        std::fs::write(secrets.join("key"), "k").unwrap();
        let mut ok = grant(&link, &closed);
        ok.closed_links_ok = vec![base.join("node/worktrees"), base.join("node/missing")];
        for to in [&secrets, &secrets.join("key"), &worktree] {
            point(to);
            assert_eq!(refusal(&grant(&link, &closed), None), refused, "{to:?}");
            assert_eq!(
                refusal(&grant(&link, &closed), Some(&held)),
                refused,
                "{to:?}"
            );
        }
        point(&secrets);
        assert_eq!(refusal(&ok, None), refused, "not where a user may link to");
        point(&worktree);
        assert_eq!(refusal(&ok, None), None, "where a user may link to");
        assert_eq!(refusal(&ok, Some(&held)), None);
        let mut read = crate::Sandbox::new(vec![link.clone()], vec![]);
        read.closed = closed.clone();
        point(&secrets);
        assert_eq!(refusal(&read, None), refused, "a read grant the same");
        // The closed folder named through a link of the node's own (`alias` -> `node`): a grant spelled below either spelling is the
        // node's opening; spelled elsewhere it is refused.
        let alias = base.join("alias");
        std::os::unix::fs::symlink(&home, &alias).unwrap();
        let aliased = vec![alias.clone()];
        assert_eq!(refusal(&grant(&worktree, &aliased), None), None);
        assert_eq!(
            refusal(&grant(&alias.join("worktrees/w"), &aliased), None),
            None
        );
        point(&worktree);
        assert_eq!(refusal(&grant(&link, &aliased), None), refused);
        // A place a user may link to that is a closed folder or above one (`--worktrees` set to the node's home) is no exception.
        let keys = home.join("link");
        std::fs::create_dir_all(&keys).unwrap();
        for wide in [&home, &base] {
            let mut sb = grant(&link, &closed);
            sb.closed_links_ok = vec![wide.clone()];
            point(&keys);
            assert_eq!(refusal(&sb, None), refused, "{wide:?}");
        }
        // The node's generated Git file (an exact file below its data folder) is still read.
        let git = data.join("gitconfig");
        std::fs::write(&git, "").unwrap();
        let mut sb = grant(&worktree, &closed);
        sb.git_config = Some(git.clone());
        assert_eq!(
            super::ruleset(&sb, None, None).unwrap().git_config,
            Some(git)
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn ruleset_does_not_block_on_fifo_in_read_or_write() {
        let dir = std::env::temp_dir().join(format!("agora-linux-fifo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fifo = dir.join("myfifo");
        assert!(std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success());
        let sb = crate::Sandbox::new(vec![fifo.clone()], vec![fifo]);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = super::ruleset(&sb, None, None);
            let _ = tx.send(());
        });
        assert!(
            rx.recv_timeout(std::time::Duration::from_millis(500))
                .is_ok(),
            "ruleset blocked on FIFO"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_grant_with_dotdot_leaving_a_closed_folder_is_refused_f2740() {
        if !super::sandbox_supported() {
            eprintln!("skipped: no Landlock on this machine");
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-f2740-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let base = std::fs::canonicalize(&dir).unwrap();
        let node = base.join("node");
        let data = node.join("data");
        let secrets = data.join("secrets");
        let shared = base.join("shared");
        for d in [&secrets, &shared] {
            std::fs::create_dir_all(d).unwrap();
        }
        let link = shared.join("link");
        std::os::unix::fs::symlink(&secrets, &link).unwrap();
        let closed = vec![node, data.clone()];
        let dotdot = data.join("..").join("..").join("shared").join("link");
        assert_eq!(
            refusal(&grant(&dotdot, &closed), None).as_deref(),
            Some("protected_path_reachable")
        );
        // A direct spelling below data without `..` is still allowed.
        assert_eq!(refusal(&grant(&secrets, &closed), None), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod held_output_tests {
    use std::time::{Duration, Instant};

    use crate::{HeldBuffer, HeldTerminal, ProcessLimits, PtyConfig};

    /// A program that writes `bye` and ends at once, collected by the holder before anything read its terminal.
    fn ended_unread() -> HeldTerminal {
        let mut t = HeldTerminal::start(&PtyConfig {
            argv: vec!["printf".into(), "bye".into()],
            cwd: None,
            env: vec![("PATH".into(), std::env::var("PATH").unwrap_or_default())],
            cols: 80,
            rows: 24,
            limits: ProcessLimits {
                cpu_seconds: None,
                memory_bytes: None,
            },
            sandbox: None,
            identity: None,
            env_remove: Vec::new(),
            pass: None,
            spawned: None,
        })
        .unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while t.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end, "it did not end");
            std::thread::sleep(Duration::from_millis(1));
        }
        t
    }

    /// Drains until the terminal's end, as the holder does on each tick: a process another test spawns with a plain `Command` (not
    /// under the spawn lock) can inherit the terminal's program side and hold it open a while, so one drain may find the output but
    /// not yet the end.
    fn drain_to_end(t: &HeldTerminal, b: &mut HeldBuffer) {
        let end = Instant::now() + Duration::from_secs(10);
        while !t.drain(b).unwrap() {
            assert!(Instant::now() < end, "the drain never saw the end");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The holder may collect an agent's end before it reads the agent's last output: Linux keeps that output readable on the master
    /// after the last close of the terminal's program side, so it is kept whichever way it is read (the holder's reader to the end;
    /// a drain alone; a reader ended at once, then a drain, as `attach` does). macOS keeps it only 0.6 s (holder-link.md decision 5),
    /// so this holds on Linux only.
    #[test]
    fn output_left_by_a_collected_agent_is_read_in_every_order() {
        for _ in 0..30 {
            let t = ended_unread();
            let r = t.start_reader().unwrap();
            let end = Instant::now() + Duration::from_secs(10);
            while !r.ended() {
                assert!(Instant::now() < end, "the reader never saw the end");
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(r.end().buffer.into_vec(), b"bye", "reader");

            let t = ended_unread();
            let mut b = HeldBuffer::default();
            drain_to_end(&t, &mut b);
            assert_eq!(b.into_vec(), b"bye", "drain");

            let t = ended_unread();
            let c = t.start_reader().unwrap().end();
            let mut b = c.buffer;
            if !c.ended {
                drain_to_end(&t, &mut b);
            }
            assert_eq!(b.into_vec(), b"bye", "reader ended at once, then a drain");
        }
    }
}

/// Whether `systemd-run --user --scope` works for this process: not known yet, being checked, yes, or no.
static SCOPES: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(SCOPES_UNKNOWN);
const SCOPES_UNKNOWN: u8 = 0;
const SCOPES_CHECKING: u8 = 1;
const SCOPES_YES: u8 = 2;
const SCOPES_NO: u8 = 3;
/// Yes, and being checked again: still a yes until the check says no.
const SCOPES_AGAIN: u8 = 4;
/// A user manager that has not answered by then is taken as missing (systemd-run itself waits up to 25 s for D-Bus).
const SCOPES_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);
/// How long a no holds before a start asks again: it may only have been a busy machine, as at login, or a user manager that came back.
const SCOPES_NO_HOLDS: std::time::Duration = std::time::Duration::from_secs(60);
/// When the present no was first met by a question, or last asked again.
static SCOPES_NO_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Whether agents start in scopes of their own now. Never waits: the first call starts the check on a thread of its own, and until it
/// answers agents start as before (a slow or wedged user manager never holds up a start, which runs under the supervisor's lock). A yes
/// that is checked again stays one meanwhile: one agent that fails at once leaves the others their scopes. A no is asked again, beside the
/// start that asks, at most once in [`SCOPES_NO_HOLDS`].
pub(crate) fn user_scopes() -> bool {
    scopes_or_again(&SCOPES, &SCOPES_NO_AT, SCOPES_NO_HOLDS, || {
        probe_scopes(SCOPES_PROBE_TIMEOUT)
    })
}

fn scopes_or_again(
    state: &'static std::sync::atomic::AtomicU8,
    no_at: &std::sync::Mutex<Option<std::time::Instant>>,
    holds: std::time::Duration,
    probe: fn() -> bool,
) -> bool {
    if scopes_now(state, probe) {
        return true;
    }
    if state.load(std::sync::atomic::Ordering::Acquire) == SCOPES_NO {
        let mut at = no_at.lock().unwrap_or_else(|e| e.into_inner());
        let ask = at.is_some_and(|t| t.elapsed() >= holds);
        if at.is_none() || ask {
            *at = Some(std::time::Instant::now());
        }
        if ask {
            start_probe(state, SCOPES_NO, SCOPES_CHECKING, probe);
        }
    }
    false
}

/// A no that may come now is a new one: it holds its whole time.
fn forget_scopes_no() {
    *SCOPES_NO_AT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn scopes_now(state: &'static std::sync::atomic::AtomicU8, probe: fn() -> bool) -> bool {
    use std::sync::atomic::Ordering;
    match state.load(Ordering::Acquire) {
        SCOPES_YES | SCOPES_AGAIN => true,
        SCOPES_UNKNOWN => {
            start_probe(state, SCOPES_UNKNOWN, SCOPES_CHECKING, probe);
            false
        }
        _ => false,
    }
}

/// Whether [`put_in_job_scope`] works for this process, as [`SCOPES`]. An answer of its own (t-13310): `systemd-run` reaches the user's
/// manager over the manager's own socket, a confined job's scope is asked for over the user's bus, and a machine can have the one without
/// the other (a server without a user bus, a container).
static JOB_SCOPES: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(SCOPES_UNKNOWN);

/// [`crate::confined_job_scopes`] on Linux. Never waits, as [`user_scopes`]. After a no each call asks again beside itself, so a bus that
/// came or came back is found by a later job and not only by the node's next start.
pub(crate) fn job_scopes() -> bool {
    job_scopes_now(&JOB_SCOPES, probe_job_scopes)
}

fn job_scopes_now(state: &'static std::sync::atomic::AtomicU8, probe: fn() -> bool) -> bool {
    scopes_now(state, probe) || {
        start_probe(state, SCOPES_NO, SCOPES_CHECKING, probe);
        false
    }
}

/// [`crate::recheck_confined_job_scopes`] on Linux.
pub(crate) fn recheck_job_scopes() -> bool {
    start_probe(&JOB_SCOPES, SCOPES_YES, SCOPES_CHECKING, probe_job_scopes)
}

/// Puts a program that only waits in a capped job scope, by the very way a confined job takes, within its time limit. Its unit is named as
/// this process's jobs are, so one that a manager kept although it answered too late is cleared with theirs.
fn probe_job_scopes() -> bool {
    static ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let asked = ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let Ok(mut child) = std::process::Command::new("cat")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return false;
    };
    let scope = crate::JobScope {
        unit: job_unit_of(&format!("agora-job-check-{asked}-{}", std::process::id())),
        memory_max: Some(64 << 20),
    };
    let made = put_in_job_scope(child.id(), &scope).is_ok();
    drop(child.stdin.take()); // its input ends, and it with it
    let _ = child.kill();
    let _ = child.wait();
    made
}

/// [`crate::own_scopes`] on Linux.
pub(crate) fn own_scopes() -> bool {
    user_scopes()
}

/// [`crate::detached_outlives_service`] on Linux. A cgroup file that cannot be read counts as a service's.
pub(crate) fn detached_outlives_service() -> bool {
    match std::fs::read_to_string("/proc/self/cgroup") {
        Ok(text) if !in_service(&text) => true,
        _ => own_scopes(),
    }
}

/// Whether `/proc/self/cgroup` puts this process in a systemd service of its own (a `….service` below the user manager's own
/// `user@N.service`, or one of the system's).
pub(crate) fn in_service(cgroup: &str) -> bool {
    cgroup
        .lines()
        .filter_map(|l| l.splitn(3, ':').nth(2))
        .any(|path| {
            path.split('/')
                .any(|s| s.ends_with(".service") && !s.starts_with("user@"))
        })
}

/// [`crate::prepare_own_scopes`] on Linux.
pub(crate) fn prepare_own_scopes() {
    let _ = user_scopes();
    let _ = job_scopes();
}

/// The agents' own scopes the user manager still lists although nothing runs in them any more: a program that ends in the moment its
/// scope is made can leave the cgroup empty before systemd watches it, and systemd then keeps the scope "running" for good (seen on
/// blackview, 2026-11-28: 162 empty `agora-agent-*` scopes, the oldest a day old). A job's scope can stay so too (seen on gmktec,
/// 2026-12-22: one of the check for them, [`probe_job_scopes`]). Only a scope of this naming (`in_own_scope`'s `agora-agent-…`, a job's
/// `agora-job-…`), whose cgroup says `populated 0` and is older than [`SCOPE_SETTLE`] (one being made right now is left alone).
pub(crate) fn empty_agent_scopes(
    app_slice: &std::path::Path,
    now: std::time::SystemTime,
) -> Vec<String> {
    let Ok(dir) = std::fs::read_dir(app_slice) else {
        return Vec::new();
    };
    let mut out: Vec<String> = dir
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            if !(name.starts_with("agora-agent-") && name.ends_with(".scope") || job_unit(&name)) {
                return None;
            }
            let path = e.path();
            let old = path
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| now.duration_since(t).is_ok_and(|d| d >= SCOPE_SETTLE));
            let empty = std::fs::read_to_string(path.join("cgroup.events"))
                .is_ok_and(|s| s.lines().any(|l| l.trim() == "populated 0"));
            (old && empty).then_some(name)
        })
        .collect();
    out.sort();
    out.truncate(MAX_SCOPES_COLLECTED);
    out
}

/// [`crate::agent_scope_usage`] on Linux: the cgroup of the agent scope `pid` runs in (`agora-agent-*.scope`, from `/proc/<pid>/cgroup`'s
/// unified line), read from `/sys/fs/cgroup`. `None` when `pid` is in no such scope (no user manager, an older start, a process that left
/// it), or a file cannot be read.
pub(crate) fn agent_scope_usage(pid: u32) -> Option<crate::ScopeUsage> {
    let cgroup = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let path = scope_of(&cgroup)?;
    let mut usage =
        scope_usage_at(&std::path::Path::new("/sys/fs/cgroup").join(path.trim_start_matches('/')))?;
    usage.unit = path.rsplit('/').next().unwrap_or_default().to_owned();
    Some(usage)
}

/// [`crate::stands_in_scope`] on Linux, from `/proc/<pid>/cgroup`'s unified line.
pub(crate) fn stands_in_scope(pid: u32, unit: &str) -> Option<bool> {
    let cgroup = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let path = cgroup.lines().find_map(|l| l.strip_prefix("0::"))?.trim();
    Some(path.split('/').any(|part| part == unit))
}

/// [`crate::agent_scope_named`] on Linux (t-11702): the scope `pid` runs in, only when it is the one a node named for `agent`
/// (`agora-<agent>-<nanos>-<node pid>-<n>.scope`) under this user's own manager (`user@<uid>.service/app.slice`): never another
/// agent's, a service or a shared unit.
pub(crate) fn agent_scope_named(pid: u32, agent: &str) -> Option<crate::AgentScope> {
    use std::os::unix::fs::MetadataExt;
    let cgroup = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let path = scope_of(&cgroup)?;
    let uid = std::fs::metadata("/proc/self").ok()?.uid();
    let unit = named_for(path, agent, uid)?;
    Some(crate::AgentScope {
        dir: std::path::Path::new("/sys/fs/cgroup").join(path.trim_start_matches('/')),
        unit: unit.to_owned(),
    })
}

/// The unit name of the cgroup `path` when it is `agent`'s own scope under `uid`'s manager: its last part is
/// `agora-<agent>-<digits>-<digits>-<digits>.scope` and its parent `user@<uid>.service/app.slice`.
fn named_for<'a>(path: &'a str, agent: &str, uid: u32) -> Option<&'a str> {
    let (parent, unit) = path.rsplit_once('/')?;
    let rest = unit
        .strip_suffix(".scope")?
        .strip_prefix("agora-")?
        .strip_prefix(agent)?
        .strip_prefix('-')?;
    let parts: Vec<&str> = rest.split('-').collect();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let ours = parent.ends_with(&format!("/user@{uid}.service/app.slice"));
    (!agent.is_empty() && parts.len() == 3 && parts.iter().all(|p| digits(p)) && ours)
        .then_some(unit)
}

/// [`crate::oldest_in_scope`] on Linux.
pub(crate) fn oldest_in_scope(pid: u32, scope: &crate::AgentScope) -> Option<bool> {
    let listed = std::fs::read_to_string(scope.dir.join("cgroup.procs")).ok()?;
    let listed: Vec<u32> = listed
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect();
    oldest_of(pid, &listed, began, |p| {
        std::path::Path::new(&format!("/proc/{p}")).exists()
    })
}

/// When `pid` started, whatever its state is ([`start_time`] says nothing of one that is dead): a program whose first thread has ended
/// reads as dead while its others run, and one that ended just now is there until it is collected.
fn began(pid: u32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_whitespace().nth(19)?.parse().ok()
}

/// Whether none of `listed` started before `pid`, one of them. One of the same hundredth of a second, as the agent's first child may be,
/// is not older; one that ended since the list was read does not count; one that is `there` without a start leaves it unknown,
/// and so does a 0: the system's word for one outside this process's own pid namespace (a node in a container sees such).
fn oldest_of(
    pid: u32,
    listed: &[u32],
    started: impl Fn(u32) -> Option<u64>,
    there: impl Fn(u32) -> bool,
) -> Option<bool> {
    if !listed.contains(&pid) {
        return None;
    }
    let began = started(pid)?;
    let mut unknown = false;
    for p in listed {
        match started(*p) {
            Some(t) if t < began => return Some(false),
            Some(_) => {}
            None => unknown |= *p == 0 || there(*p),
        }
    }
    (!unknown).then_some(true)
}

/// [`crate::end_agent_scope`] on Linux (t-11702): waits up to `grace` for the scope to empty by itself, then ends what is left in it at
/// once: `1` written to its `cgroup.kill` (Linux 5.14 on), else `systemctl --user kill --signal=SIGKILL <unit>`. Returns how many
/// processes were left after the grace (0: it emptied by itself, or was gone).
pub(crate) fn end_agent_scope(scope: &crate::AgentScope, grace: std::time::Duration) -> usize {
    let left = || {
        std::fs::read_to_string(scope.dir.join("cgroup.procs"))
            .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
            .unwrap_or(0)
    };
    let until = std::time::Instant::now() + grace;
    let mut n = left();
    while n > 0 && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(100));
        n = left();
    }
    if n == 0 {
        return 0;
    }
    if std::fs::write(scope.dir.join("cgroup.kill"), "1").is_err() {
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "kill", "--signal=SIGKILL", "--", &scope.unit])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    n
}

/// [`crate::load_average_1m`] on Linux: the first figure of `/proc/loadavg`.
pub(crate) fn load_average_1m() -> Option<f64> {
    load_average_of(&std::fs::read_to_string("/proc/loadavg").ok()?)
}

fn load_average_of(text: &str) -> Option<f64> {
    text.split_whitespace()
        .next()?
        .parse::<f64>()
        .ok()
        .filter(|l| l.is_finite() && *l >= 0.0)
}

/// The unified (`0::`) cgroup path of a `/proc/<pid>/cgroup` text when its last part is an agent scope.
fn scope_of(cgroup: &str) -> Option<&str> {
    let path = cgroup.lines().find_map(|l| l.strip_prefix("0::"))?.trim();
    let name = path.rsplit('/').next()?;
    (name.starts_with("agora-agent-") && name.ends_with(".scope")).then_some(path)
}

/// The figures of the cgroup at `dir`: its CPU time (`cpu.stat`'s `usage_usec`), memory now and at most (`memory.current`,
/// `memory.peak`, the latter 0 where the kernel has none), and the processes in it (`cgroup.procs`).
fn scope_usage_at(dir: &std::path::Path) -> Option<crate::ScopeUsage> {
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).ok();
    let cpu_usec = read("cpu.stat")?
        .lines()
        .find_map(|l| l.strip_prefix("usage_usec "))?
        .trim()
        .parse()
        .ok()?;
    let memory_bytes = read("memory.current")?.trim().parse().ok()?;
    let memory_peak_bytes = read("memory.peak")
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    let pids = read("cgroup.procs")?
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect();
    Some(crate::ScopeUsage {
        unit: String::new(),
        cpu_usec,
        memory_bytes,
        memory_peak_bytes,
        pids,
    })
}

/// A scope younger than this is never collected: its program may not be in it yet.
const SCOPE_SETTLE: std::time::Duration = std::time::Duration::from_secs(30);
/// The most scopes one collection stops (the rest wait for the next).
const MAX_SCOPES_COLLECTED: usize = 256;

/// [`crate::collect_empty_scopes`] on Linux: the empty agent scopes of this user's manager are stopped (`systemctl --user stop
/// --no-block`), on a thread of its own. Only where agents get scopes (`in_own_scope`); nothing that runs is touched.
pub(crate) fn collect_empty_scopes() {
    let late = take_late_job_units(std::time::Instant::now(), LATE_JOB_AGE);
    let empty = if user_scopes() {
        // SAFETY: getuid cannot fail.
        let uid = unsafe { libc::getuid() };
        let app = std::path::PathBuf::from(format!(
            "/sys/fs/cgroup/user.slice/user-{uid}.slice/user@{uid}.service/app.slice"
        ));
        empty_agent_scopes(&app, std::time::SystemTime::now())
    } else {
        Vec::new()
    };
    if empty.is_empty() && late.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("agora-scope-collect".into())
        .spawn(move || {
            if !empty.is_empty() {
                let _ = std::process::Command::new("systemctl")
                    .args(["--user", "stop", "--no-block", "--"])
                    .args(&empty)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
            reset_failed_job_units(&late);
        });
}

fn reset_failed_job_units(units: &[String]) {
    for unit in units {
        reset_failed_job_unit(unit);
    }
}

/// Clears only timed-out job scope records at least `min_age` old (`reset-failed` only, never `stop`).
#[cfg(test)]
fn collect_late_job_units(min_age: std::time::Duration) {
    reset_failed_job_units(&take_late_job_units(std::time::Instant::now(), min_age));
}

/// [`crate::recheck_own_scopes`] on Linux: a scoped start that ended at once may mean the user manager went away (a session ended,
/// D-Bus restarted). Until the check answers the scopes stay on, and a no turns them off.
pub(crate) fn recheck_own_scopes() -> bool {
    forget_scopes_no();
    start_probe(&SCOPES, SCOPES_YES, SCOPES_AGAIN, || {
        probe_scopes(SCOPES_PROBE_TIMEOUT)
    })
}

/// [`crate::own_scopes_checked_again`] on Linux.
pub(crate) fn own_scopes_checked_again() -> bool {
    SCOPES.load(std::sync::atomic::Ordering::Acquire) == SCOPES_AGAIN
}

/// [`crate::own_scopes_now`] on Linux: the probe, run here and waited for, its answer kept.
pub(crate) fn own_scopes_now() -> bool {
    use std::sync::atomic::Ordering;
    let ok = probe_scopes(SCOPES_PROBE_TIMEOUT);
    forget_scopes_no();
    SCOPES.store(if ok { SCOPES_YES } else { SCOPES_NO }, Ordering::Release);
    ok
}

/// Checks (again) with `probe`, on a thread, when `state` is still `from`; it is `meanwhile` until the answer. `true` when this call
/// started the check.
fn start_probe(
    state: &'static std::sync::atomic::AtomicU8,
    from: u8,
    meanwhile: u8,
    probe: fn() -> bool,
) -> bool {
    use std::sync::atomic::Ordering;
    if state
        .compare_exchange(from, meanwhile, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return false;
    }
    let started = std::thread::Builder::new()
        .name("scope-probe".into())
        .spawn(move || {
            let ok = probe();
            state.store(if ok { SCOPES_YES } else { SCOPES_NO }, Ordering::Release);
        });
    if started.is_err() {
        state.store(SCOPES_NO, Ordering::Release);
    }
    true
}

/// Runs a program that does nothing in a scope of its own; a user manager that does not answer within `timeout` is a no (the probe is
/// ended and reaped).
fn probe_scopes(timeout: std::time::Duration) -> bool {
    let child = std::process::Command::new("systemd-run")
        .args([
            "--user",
            "--scope",
            "--quiet",
            "--collect",
            "--expand-environment=no",
            "--",
            "true",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    child.is_ok_and(|child| child_success_before(child, timeout))
}

fn child_success_before(mut child: std::process::Child, timeout: std::time::Duration) -> bool {
    let end = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if std::time::Instant::now() < end => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// [`crate::in_own_scope`] on Linux.
/// A program that cannot be found is left as it is: started through systemd-run it would start and then fail, where on its own the
/// start fails at once and says so.
pub(crate) fn in_own_scope(argv: Vec<String>, name: &str) -> Vec<String> {
    let found = argv.first().is_some_and(|p| runnable(p));
    scoped(argv, name, found && user_scopes(), None)
}

/// [`crate::in_job_scope`] on Linux: as [`in_own_scope`], with the memory cap, and kept when it fails so its end can be read; the
/// scope's unit (`<name>.scope`, the name as systemd takes it) when it was put in one.
pub(crate) fn in_job_scope(
    argv: Vec<String>,
    name: &str,
    memory_max: Option<u64>,
) -> (Vec<String>, Option<String>) {
    let found = argv.first().is_some_and(|p| runnable(p));
    // Not while a yes is checked again: a job has no second start, as an agent does, should the answer be no.
    let available = found
        && user_scopes()
        && !own_scopes_checked_again()
        && !argv.is_empty()
        && !name.is_empty();
    let base = job_unit_base(name);
    let unit = available.then(|| job_unit_of(name));
    (scoped(argv, &base, available, Some(memory_max)), unit)
}

/// The unit of a job's scope named `name` ([`crate::JobScope`]).
pub(crate) fn job_unit_of(name: &str) -> String {
    format!("{}.scope", job_unit_base(name))
}

/// How long the user manager may take to have a confined job's step in its scope with the cap in force.
const SCOPE_MADE_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);

/// How long a timed-out job scope waits before `collect_empty_scopes` runs `reset-failed` on it (a queued request may still finish).
const LATE_JOB_AGE: std::time::Duration = std::time::Duration::from_secs(60);

/// t-16201: job scope units whose `put_in_job_scope` timed out and may be recorded as `failed` later by the user manager.
/// Cleared with `reset-failed` only (never `stop`), so nothing that runs in a unit is touched.
static LATE_JOB_UNITS: std::sync::Mutex<Vec<(String, std::time::Instant)>> =
    std::sync::Mutex::new(Vec::new());

fn note_late_job_unit(unit: &str, at: std::time::Instant) {
    if !job_unit(unit) {
        return;
    }
    let mut late = LATE_JOB_UNITS.lock().unwrap_or_else(|e| e.into_inner());
    if late.len() < 64 && !late.iter().any(|(u, _)| u == unit) {
        late.push((unit.to_owned(), at));
    }
}

fn take_late_job_units(now: std::time::Instant, min_age: std::time::Duration) -> Vec<String> {
    let mut late = LATE_JOB_UNITS.lock().unwrap_or_else(|e| e.into_inner());
    let mut due = Vec::new();
    let mut keep = Vec::new();
    for (unit, at) in late.drain(..) {
        if now.saturating_duration_since(at) >= min_age {
            due.push(unit);
        } else {
            keep.push((unit, at));
        }
    }
    *late = keep;
    due
}

fn reset_failed_job_unit(unit: &str) {
    if !job_unit(unit) {
        return;
    }
    let _ = std::process::Command::new("systemctl")
        .args(["--user", "reset-failed", "--", unit])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// ADR-0197 Amendment A (t-12772): puts process `pid`, a start step that waits for its plan, into `scope` and returns once the kernel
/// says that it is there, with the cap in force; [`SCOPE_MADE_WITHIN`] bounds all of it once connected. The step is this process's
/// child and not collected, so its number is no other's. After a time-out the request may still wait in the manager's queue while the
/// caller ends and collects the step: systemd holds the process by pidfd where it can, an older one by its number.
pub(crate) fn put_in_job_scope(pid: u32, scope: &crate::JobScope) -> io::Result<()> {
    put_in_job_scope_within(pid, scope, SCOPE_MADE_WITHIN)
}

fn put_in_job_scope_within(
    pid: u32,
    scope: &crate::JobScope,
    within: std::time::Duration,
) -> io::Result<()> {
    let until = std::time::Instant::now() + within;
    let made = std::os::unix::net::UnixStream::connect(user_bus_path())
        .and_then(|bus| logind::start_scope(bus, until, &scope.unit, pid, scope.memory_max));
    made.and_then(|()| loop {
        if job_scope_named(pid, &scope.unit).is_some_and(|s| cap_is(&s.dir, scope.memory_max)) {
            return Ok(());
        }
        if std::time::Instant::now() >= until {
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    })
    .map_err(|e| {
        // On a Unix socket a read/write timeout is `WouldBlock` (`os error 11`), or `TimedOut`. Only note it here:
        // never block the bounded start on `systemctl`; `collect_empty_scopes` clears it later with `reset-failed` only.
        if matches!(
            e.kind(),
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
        ) {
            note_late_job_unit(&scope.unit, std::time::Instant::now());
        }
        io::Error::other(crate::ScopeNotMade(e))
    })
}

/// Whether the control group at `dir` has exactly the cap asked for (its files are there to read when there is none).
fn cap_is(dir: &std::path::Path, cap: Option<u64>) -> bool {
    std::fs::read_to_string(dir.join("memory.max"))
        .is_ok_and(|max| cap.is_none_or(|cap| max.trim() == cap.to_string()))
}

/// The user's bus, as `systemd-run --user` finds it: `DBUS_SESSION_BUS_ADDRESS`, else `bus` in the user's runtime folder.
fn user_bus_path() -> PathBuf {
    std::env::var("DBUS_SESSION_BUS_ADDRESS")
        .ok()
        .and_then(|a| unix_path_of(&a))
        .unwrap_or_else(|| {
            // SAFETY: getuid cannot fail.
            let uid = unsafe { libc::getuid() };
            std::env::var_os("XDG_RUNTIME_DIR")
                .map_or_else(|| format!("/run/user/{uid}").into(), PathBuf::from)
                .join("bus")
        })
}

/// A job scope's unit name without `.scope`: `name` in systemd's characters, `agora-job-` put before it when it does not start so (a
/// unit the later look-ups would not take is never made), cut to 200 characters before `.scope` is added.
fn job_unit_base(name: &str) -> String {
    let base = scope_unit_name(name);
    if base.starts_with("agora-job-") {
        base
    } else {
        scope_unit_name(&format!("agora-job-{base}"))
    }
}

/// Whether `unit` is a job's scope unit named in systemd's own characters only: never a glob (`*`, `?`, `[`) or an escape that
/// `systemctl` would read as a pattern matching other units.
fn job_unit(unit: &str) -> bool {
    unit.starts_with("agora-job-")
        && unit.ends_with(".scope")
        && unit
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

/// [`crate::job_scope_named`] on Linux: the scope `pid` runs in, only when it is exactly `unit` (as [`in_job_scope`] gave it), a
/// job's, under this user's own manager (`user@<uid>.service/app.slice`).
pub(crate) fn job_scope_named(pid: u32, unit: &str) -> Option<crate::AgentScope> {
    use std::os::unix::fs::MetadataExt;
    if !job_unit(unit) {
        return None;
    }
    let cgroup = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let path = cgroup.lines().find_map(|l| l.strip_prefix("0::"))?.trim();
    let uid = std::fs::metadata("/proc/self").ok()?.uid();
    let (parent, name) = path.rsplit_once('/')?;
    let ours = parent.ends_with(&format!("/user@{uid}.service/app.slice"));
    (ours && name == unit).then(|| crate::AgentScope {
        dir: std::path::Path::new("/sys/fs/cgroup").join(path.trim_start_matches('/')),
        unit: name.to_owned(),
    })
}

/// The scope a flow check of this process runs in ([`crate::flow_check_scope`]); `None` for one started without.
fn check_scope(pid: u32) -> Option<crate::AgentScope> {
    let cgroup = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let unit = cgroup
        .lines()
        .find_map(|l| l.strip_prefix("0::"))?
        .trim()
        .rsplit('/')
        .next()?;
    let ours = unit.starts_with("agora-job-flow-check-")
        && job_unit_node(unit) == Some(std::process::id());
    ours.then(|| job_scope_named(pid, unit)).flatten()
}

/// The most descendants of one check kept without a scope.
const MAX_CHECK_CHILDREN: usize = 256;

/// [`crate::CheckChildren`] on Linux.
pub(crate) struct CheckChildren {
    root: (u32, Option<u64>),
    scope: Option<crate::AgentScope>,
    /// Without a scope: the pid and start time of each descendant seen below the check, or below one of these.
    seen: std::collections::BTreeSet<(u32, u64)>,
}

impl CheckChildren {
    pub(crate) fn new(root: u32) -> Self {
        Self {
            root: (root, start_time(root)),
            scope: check_scope(root),
            seen: std::collections::BTreeSet::new(),
        }
    }

    pub(crate) fn observe(&mut self) {
        if self.scope.is_some() {
            return;
        }
        self.seen
            .retain(|&(pid, birth)| start_time(pid) == Some(birth));
        // One that outlived its parent may have started more since the last look: each one seen is walked, not the check alone.
        let mut pending: Vec<(u32, u64)> = self.seen.iter().copied().collect();
        if let (root, Some(birth)) = self.root {
            if start_time(root) == Some(birth) {
                pending.push((root, birth));
            }
        }
        if pending.is_empty() {
            return;
        }
        let Ok(table) = table() else { return };
        let mut walked = std::collections::BTreeSet::new();
        while let Some((parent, birth)) = pending.pop() {
            if !walked.insert((parent, birth)) {
                continue;
            }
            for pid in table.children(parent).unwrap_or_default() {
                let Some(started) = start_time(pid) else {
                    continue;
                };
                // Read again after the table: still this parent's child, and the parent still the one meant. A number given out again
                // in between is then no child of it.
                let known = pid > 1
                    && pid != std::process::id()
                    && ppid(pid) == Some(parent)
                    && start_time(parent) == Some(birth);
                if !known {
                    continue;
                }
                if self.seen.len() >= MAX_CHECK_CHILDREN && !self.seen.contains(&(pid, started)) {
                    return;
                }
                self.seen.insert((pid, started));
                pending.push((pid, started));
            }
        }
    }

    pub(crate) fn end(self) {
        if let Some(scope) = &self.scope {
            end_agent_scope(scope, std::time::Duration::ZERO);
            return;
        }
        for (pid, started) in self.seen {
            // Through a pidfd: a number that is another process's by now gets nothing.
            let _ = signal_if_started(pid, started, libc::SIGKILL);
        }
    }
}

/// [`crate::scope_usage`] on Linux.
pub(crate) fn scope_usage(scope: &crate::AgentScope) -> Option<crate::ScopeUsage> {
    let mut usage = scope_usage_at(&scope.dir)?;
    usage.unit.clone_from(&scope.unit);
    Some(usage)
}

/// The node process a job scope's unit names (`agora-job-<agent>-<job>-<node pid>.scope`); `None` for a unit that is not a job's.
fn job_unit_node(unit: &str) -> Option<u32> {
    if !job_unit(unit) {
        return None;
    }
    unit.strip_suffix(".scope")?
        .rsplit('-')
        .next()?
        .parse()
        .ok()
}

/// Whether node process `pid` still holds a job scope whose members are `members`: it runs, and started no later than the oldest of
/// them (a process number used again by a later process is not that node). Both starts are clock ticks since boot
/// (`/proc/<pid>/stat`), one clock that a step of the wall clock never moves. Where a member's start cannot be told, whose it is cannot
/// either, and it counts as held: one that is there without a start, and a 0, the system's word for one outside this process's own pid
/// namespace. So does a scope whose members have all ended since: nothing is left to end.
fn node_holds(pid: u32, members: &[u32]) -> bool {
    if pid == std::process::id() {
        return true;
    }
    let mut oldest = None;
    for m in members {
        match began(*m) {
            Some(t) => oldest = Some(oldest.map_or(t, |o: u64| o.min(t))),
            None if *m == 0 || std::path::Path::new(&format!("/proc/{m}")).exists() => return true,
            None => {}
        }
    }
    let Some(oldest) = oldest else {
        return true;
    };
    start_time(pid).is_some_and(|node| node <= oldest)
}

/// [`crate::end_orphan_job_scopes`] on Linux: each running job scope whose node no longer holds it has what is left in it ended at
/// once; then each failed job scope's record whose node is gone is cleared. This is for the whole user on purpose, whatever home the dead
/// node had: no job is meant to outlive its node (ADR-0197), so a neighbour only ends it earlier. Another live node's scopes (a second
/// node of this user, a test's) are never touched. The look-up of failed units passes systemctl one fixed pattern, never a name from elsewhere.
pub(crate) fn end_orphan_job_scopes() -> usize {
    if !user_scopes() {
        return 0;
    }
    // SAFETY: getuid cannot fail.
    let uid = unsafe { libc::getuid() };
    let app = std::path::PathBuf::from(format!(
        "/sys/fs/cgroup/user.slice/user-{uid}.slice/user@{uid}.service/app.slice"
    ));
    let mut ended = 0;
    if let Ok(dir) = std::fs::read_dir(&app) {
        // Job scopes only, then at most so many: an app slice holds every other scope of the user too, in no order.
        let jobs = dir.filter_map(Result::ok).filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let node = job_unit_node(&name)?;
            Some((e, name, node))
        });
        for (e, name, node) in jobs.take(MAX_SCOPES_COLLECTED) {
            // A scope with nothing in it has nothing to end (its record, if it failed, is the second step's).
            let members: Vec<u32> = std::fs::read_to_string(e.path().join("cgroup.procs"))
                .map(|t| t.lines().filter_map(|l| l.trim().parse().ok()).collect())
                .unwrap_or_default();
            if members.is_empty() || node_holds(node, &members) {
                continue;
            }
            let scope = crate::AgentScope {
                dir: e.path(),
                unit: name,
            };
            if end_agent_scope(&scope, std::time::Duration::ZERO) > 0 {
                ended += 1;
            }
        }
    }
    let failed = std::process::Command::new("systemctl")
        .args([
            "--user",
            "list-units",
            "--all",
            "--state=failed",
            "--plain",
            "--no-legend",
            "--",
            "agora-job-*.scope",
        ])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    if let Ok(out) = failed {
        for line in String::from_utf8_lossy(&out.stdout)
            .lines()
            .take(MAX_SCOPES_COLLECTED)
        {
            let Some(unit) = line.split_whitespace().next() else {
                continue;
            };
            // A failed unit has no cgroup left to date it by: its node is gone only when no process has its number.
            match job_unit_node(unit) {
                Some(node) if node != std::process::id() && start_time(node).is_none() => {
                    let _ = std::process::Command::new("systemctl")
                        .args(["--user", "reset-failed", "--", unit])
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status();
                }
                _ => {}
            }
        }
    }
    ended
}

/// [`crate::job_scope_ended_by_memory`] on Linux: the job scope's result as the user manager keeps it (a scope that failed stays
/// loaded, since a job's is made without `--collect`), cleared after it is read. Measured on gmktec (systemd 259, 2026-12-20): a
/// scope over its `MemoryMax` stays `failed` with `Result=oom-kill` until `reset-failed`; one that ended well is gone at once.
pub(crate) fn job_scope_ended_by_memory(unit: &str, settle: std::time::Duration) -> bool {
    // systemctl reads its unit arguments as patterns: a name with a glob would read, and clear, another job's record.
    if !job_unit(unit) {
        return false;
    }
    let systemctl = |args: &[&str]| {
        std::process::Command::new("systemctl")
            .arg("--user")
            .args(args)
            .arg("--")
            .arg(unit)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
    };
    let read = || {
        systemctl(&["show", "--property=Result", "--value"])
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default()
    };
    let until = std::time::Instant::now() + settle;
    let mut result = read();
    while result != "oom-kill" && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(100));
        result = read();
    }
    if !result.is_empty() && result != "success" {
        let _ = systemctl(&["reset-failed"]);
    }
    result == "oom-kill"
}

/// [`crate::own_scope_env`] on Linux: the variables `systemd-run --user` reads to find the user's manager, as the node has them.
pub(crate) fn own_scope_env() -> Vec<(String, String)> {
    crate::OWN_SCOPE_VARIABLES
        .iter()
        .filter_map(|k| std::env::var(k).ok().map(|v| ((*k).to_string(), v)))
        .collect()
}

/// Whether `program` names an executable file: a path as it is, a bare name in a `PATH` directory (the lookup `execvp` does).
fn runnable(program: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let exec = |p: &std::path::Path| {
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if program.contains('/') {
        return exec(std::path::Path::new(program));
    }
    !program.is_empty()
        && std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|d| exec(&d.join(program))))
}

/// A scope's unit name from `name`, in systemd's own characters (anything else becomes `-`), at most 200 of them (before `.scope` is
/// added): the one source of the name, so the scope is made and found by the same one.
fn scope_unit_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':') {
                c
            } else {
                '-'
            }
        })
        .take(200)
        .collect()
}

/// `argv` behind `systemd-run --user --scope` when `available`; the unit name is kept to systemd's characters (anything else becomes
/// `-`), `--expand-environment=no` keeps systemd-run from replacing `$NAME` in the program's arguments (measured on systemd 259: by
/// default it does, and a prompt or a path with `$` would change; a systemd without the option fails the check above and runs agents
/// as before), and `--` ends systemd-run's own options so the program's arguments are never read as its. `job` is a job's scope
/// (ADR-0197): not collected when it fails, so its result can be read, and capped at `MemoryMax` with no swap when a cap is given.
fn scoped(argv: Vec<String>, name: &str, available: bool, job: Option<Option<u64>>) -> Vec<String> {
    if !available || argv.is_empty() || name.is_empty() {
        return argv;
    }
    let unit = scope_unit_name(name);
    let mut out = vec![
        "systemd-run".to_string(),
        "--user".into(),
        "--scope".into(),
        "--quiet".into(),
    ];
    match job {
        None => out.push("--collect".into()),
        Some(Some(max)) => out.extend([
            format!("--property=MemoryMax={max}"),
            "--property=MemorySwapMax=0".into(),
        ]),
        Some(None) => {}
    }
    out.extend([
        "--expand-environment=no".into(),
        format!("--unit={unit}.scope"),
        "--".into(),
    ]);
    out.extend(argv);
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod scope_tests {
    use super::*;

    /// t-19510: an older process that lives makes it another's scope; one of the same tick, a younger one and one that ended do not.
    #[test]
    fn an_agent_is_the_oldest_of_its_own_scope() {
        let ask = |pid, listed: &[u32]| {
            let started = |p| {
                [(1, 50), (2, 50), (3, 70), (4, 40)]
                    .into_iter()
                    .find(|(q, _)| *q == p)
                    .map(|(_, t)| t)
            };
            // 5 ended since the list was read; 6 is there and says no start.
            oldest_of(pid, listed, started, |p| p == 6)
        };
        assert_eq!(ask(1, &[1]), Some(true));
        assert_eq!(ask(1, &[3, 2, 1, 5]), Some(true));
        assert_eq!(ask(3, &[1, 3]), Some(false));
        assert_eq!(ask(1, &[1, 4, 6]), Some(false));
        assert_eq!(ask(1, &[1, 6]), None);
        assert_eq!(ask(1, &[1, 0]), None, "one outside this pid namespace");
        assert_eq!(ask(1, &[2, 3]), None, "it stands there no more");
        assert_eq!(ask(5, &[5]), None);
    }

    /// t-19510: one that is dead and not collected, as a program whose first thread has ended reads too, still says when it started.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_dead_process_still_says_when_it_began() {
        let mut child = std::process::Command::new("sleep")
            .arg("600")
            .spawn()
            .unwrap();
        let pid = child.id();
        let alive = began(pid);
        child.kill().unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while start_time(pid).is_some() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let dead = (start_time(pid), began(pid));
        child.wait().unwrap();
        assert!(alive.is_some());
        assert_eq!(dead, (None, alive));
        assert_eq!(began(pid), None, "collected");
    }

    /// ADR-0086 Amendment E (t-3558 S6b): a process in a service of its own (a user unit, or the system's), never the user manager's
    /// own `user@N.service`, a scope, a session or the slices around them.
    #[test]
    fn a_service_of_its_own_is_told_from_the_user_manager_and_scopes() {
        let user = "/user.slice/user-1000.slice/user@1000.service";
        assert!(in_service(&format!(
            "0::{user}/app.slice/agora-standby.service\n"
        )));
        assert!(in_service("0::/system.slice/agora.service\n"));
        assert!(in_service(&format!(
            "1:name=systemd:{user}/app.slice/agora-standby.service\n0::/\n"
        )));
        assert!(!in_service(&format!(
            "0::{user}/app.slice/agora-takeover-1-2.scope\n"
        )));
        assert!(!in_service(&format!("0::{user}/init.scope\n")));
        assert!(!in_service(
            "0::/user.slice/user-1000.slice/session-4.scope\n"
        ));
        assert!(!in_service(""));
    }

    /// t-11702: a stop ends only the scope a node named for that very agent under this user's own manager.
    #[test]
    fn only_the_agents_own_named_scope_is_ended() {
        let app = "/user.slice/user-1000.slice/user@1000.service/app.slice";
        let own = format!("{app}/agora-agent-7-1797000000000000000-4242-3.scope");
        assert_eq!(
            named_for(&own, "agent-7", 1000),
            Some("agora-agent-7-1797000000000000000-4242-3.scope")
        );
        assert_eq!(
            named_for(&own, "agent-7", 1001),
            None,
            "another user's manager"
        );
        assert_eq!(named_for(&own, "agent-71", 1000), None, "another agent");
        assert_eq!(
            named_for(&own, "agent", 1000),
            None,
            "a shorter id that prefixes it"
        );
        assert_eq!(named_for(&own, "", 1000), None);
        for other in [
            format!("{app}/agora-agent-7-x-4242-3.scope"),
            format!("{app}/agora-agent-7-1797-4242.scope"),
            format!("{app}/agora-agent-7-1797-4242-3.service"),
            format!("{app}/run-u123.scope"),
            "/user.slice/user-1000.slice/user@1000.service/session.slice/agora-agent-7-1-2-3.scope"
                .to_owned(),
            "/system.slice/agora-agent-7-1-2-3.scope".to_owned(),
        ] {
            assert_eq!(named_for(&other, "agent-7", 1000), None, "{other}");
        }
    }

    /// ADR-0197 (`machine_load`): the 1-minute load average is `/proc/loadavg`'s first figure; anything else is none.
    #[test]
    fn the_load_average_is_the_first_figure() {
        assert_eq!(load_average_of("2.35 1.10 0.80 3/1200 4567\n"), Some(2.35));
        assert_eq!(load_average_of(""), None);
        assert_eq!(load_average_of("x 1 2"), None);
        assert_eq!(load_average_of("-1 0 0"), None);
        if std::path::Path::new("/proc/loadavg").exists() {
            assert!(load_average_1m().is_some(), "this Linux keeps one");
        }
    }

    /// ADR-0197: an agent scope's figures come from its cgroup files; a process in no agent scope has none.
    #[test]
    fn an_agent_scopes_figures_are_read_from_its_cgroup() {
        let cgroup =
            "0::/user.slice/user-1000.slice/user@1000.service/app.slice/agora-agent-7-1797.scope\n";
        assert_eq!(
            scope_of(cgroup),
            Some(
                "/user.slice/user-1000.slice/user@1000.service/app.slice/agora-agent-7-1797.scope"
            )
        );
        assert_eq!(
            scope_of("0::/user.slice/user-1000.slice/session-2.scope\n"),
            None
        );
        assert_eq!(scope_of("1:name=systemd:/x\n"), None);
        let dir = std::env::temp_dir().join(format!("agora-scope-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("cpu.stat"),
            "usage_usec 1500000\nuser_usec 1000000\n",
        )
        .unwrap();
        std::fs::write(dir.join("memory.current"), "2147483648\n").unwrap();
        std::fs::write(dir.join("cgroup.procs"), "41\n42\n").unwrap();
        let u = scope_usage_at(&dir).unwrap();
        assert_eq!(
            (u.cpu_usec, u.memory_bytes, u.memory_peak_bytes),
            (1_500_000, 2_147_483_648, 0)
        );
        assert_eq!(u.pids, [41, 42]);
        std::fs::write(dir.join("memory.peak"), "3221225472\n").unwrap();
        assert_eq!(
            scope_usage_at(&dir).unwrap().memory_peak_bytes,
            3_221_225_472
        );
        std::fs::remove_file(dir.join("cpu.stat")).unwrap();
        assert!(scope_usage_at(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-16201: a job scope whose `put_in_job_scope` times out (1 ms) is noted for late cleanup and cleared by
    /// `collect_late_job_units` (`reset-failed` only, never `stop`), touching no other unit.
    #[test]
    fn a_timed_out_job_scope_clears_its_failed_record() {
        if !own_scopes_now() {
            eprintln!("SKIP: no user scopes on this machine");
            return;
        }
        let mut child = std::process::Command::new("cat")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let unit = job_unit_of(&format!("agora-job-t16201-{}", std::process::id()));
        let scope = crate::JobScope {
            unit: unit.clone(),
            memory_max: Some(64 << 20),
        };
        let res = put_in_job_scope_within(child.id(), &scope, std::time::Duration::from_millis(1));
        drop(child.stdin.take());
        let _ = child.kill();
        let _ = child.wait();
        if res.is_ok() {
            eprintln!("SKIP: scope finished within 1 ms ({unit})");
            return;
        }
        let listed = || {
            let out = std::process::Command::new("systemctl")
                .args([
                    "--user",
                    "list-units",
                    "--all",
                    "--plain",
                    "--no-legend",
                    "--",
                ])
                .arg(&unit)
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        // Wait until the unit is listed as `failed` before checking that collection clears it.
        let appear = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !listed().contains("failed") && std::time::Instant::now() < appear {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if !listed().contains("failed") {
            eprintln!("SKIP: timed-out scope never appeared as failed ({unit})");
            return;
        }
        // Not due yet while `min_age` has not elapsed.
        collect_late_job_units(LATE_JOB_AGE);
        assert!(
            !listed().is_empty(),
            "unit cleared before min_age elapsed ({unit})"
        );
        // Once due, `collect_late_job_units` clears the failed record for this unit only.
        collect_late_job_units(std::time::Duration::ZERO);
        let left = listed();
        reset_failed_job_unit(&unit);
        assert!(left.is_empty(), "failed job unit stayed behind: {left}");
    }

    /// Only an empty scope of an agent or a job, old enough, is collected: one something runs in, one just made, and another program's
    /// scope are left.
    #[test]
    fn only_empty_settled_scopes_of_agents_and_jobs_are_collected() {
        let app = std::env::temp_dir().join(format!("agora-scopes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&app);
        for (name, events) in [
            ("agora-agent-1-11.scope", "populated 0\nfrozen 0\n"),
            ("agora-agent-2-22.scope", "populated 1\nfrozen 0\n"),
            ("other-1.scope", "populated 0\n"),
            ("agora-agent-3-33.service", "populated 0\n"),
            ("agora-job-check-0-44.scope", "populated 0\n"),
            ("agora-job-agent-1-j-5-44.scope", "populated 1\n"),
        ] {
            std::fs::create_dir_all(app.join(name)).unwrap();
            std::fs::write(app.join(name).join("cgroup.events"), events).unwrap();
        }
        let later = std::time::SystemTime::now() + SCOPE_SETTLE + std::time::Duration::from_secs(1);
        assert_eq!(
            empty_agent_scopes(&app, later),
            ["agora-agent-1-11.scope", "agora-job-check-0-44.scope"]
        );
        // Just made: left alone.
        assert!(empty_agent_scopes(&app, std::time::SystemTime::now()).is_empty());
        // No such folder (no user manager): nothing.
        assert!(empty_agent_scopes(&app.join("missing"), later).is_empty());
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn an_agent_runs_in_a_scope_of_its_own_only_where_one_is_offered() {
        let argv = vec!["claude".to_string(), "--resume".into(), "x y".into()];
        assert_eq!(
            scoped(argv.clone(), "agora-agent-1", false, None),
            argv,
            "no user manager: unchanged"
        );
        let s = scoped(argv.clone(), "agora/agent 1", true, None);
        assert_eq!(
            &s[..8],
            [
                "systemd-run",
                "--user",
                "--scope",
                "--quiet",
                "--collect",
                "--expand-environment=no",
                "--unit=agora-agent-1.scope",
                "--"
            ]
        );
        assert_eq!(
            &s[8..],
            &argv[..],
            "the program's arguments untouched, after --"
        );
        assert!(scoped(Vec::new(), "x", true, None).is_empty());
    }

    /// ADR-0197: a job's scope is the agent's form without `--collect` (its failure stays to be read), with its memory cap and no swap
    /// when one is given.
    #[test]
    fn a_jobs_scope_keeps_its_failure_and_carries_its_cap() {
        let argv = vec!["cargo".to_string(), "test".into()];
        let s = scoped(
            argv.clone(),
            "agora-job-agent-1-ab",
            true,
            Some(Some(6 << 30)),
        );
        assert_eq!(
            &s[..],
            [
                "systemd-run",
                "--user",
                "--scope",
                "--quiet",
                "--property=MemoryMax=6442450944",
                "--property=MemorySwapMax=0",
                "--expand-environment=no",
                "--unit=agora-job-agent-1-ab.scope",
                "--",
                "cargo",
                "test"
            ]
        );
        let s = scoped(argv.clone(), "agora-job-agent-1-ab", true, Some(None));
        assert!(
            !s.iter()
                .any(|a| a == "--collect" || a.starts_with("--property")),
            "{s:?}"
        );
        assert_eq!(&s[s.len() - 3..], ["--", "cargo", "test"]);
        assert_eq!(
            scoped(argv.clone(), "agora-job-x", false, Some(Some(1))),
            argv
        );
    }

    /// ADR-0197, where this machine has a user manager: a job's program is in a scope found by the one unit name `in_job_scope` gives
    /// (here from a name holding `/` and a space, which systemd's characters turn into `-`), capped as asked; one that goes over its cap
    /// is told as ended at its memory cap (once: the record is cleared), where one that ended by itself is not; and a name with a glob
    /// never reads or clears another job's record.
    #[test]
    fn a_job_over_its_cap_is_told_from_one_that_ended_by_itself() {
        if !wait_for_probe() {
            return;
        }
        let name = |tag: &str| {
            // The node's number last, as a node names its jobs' scopes (this test process stands for the node), so a sweep of a gone
            // node's scopes running beside it never takes these for one.
            format!(
                "agora-job-test/{tag} {}-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos()),
                std::process::id()
            )
        };
        let (argv, unit) = in_job_scope(
            vec!["sh".into(), "-c".into(), "read -r _ || :".into()],
            &name("quiet"),
            Some(64 << 20),
        );
        let quiet = unit.unwrap();
        assert!(
            quiet.starts_with("agora-job-test-quiet-") && quiet.ends_with(".scope"),
            "{quiet}"
        );
        let mut child = std::process::Command::new(&argv[0])
            .args(&argv[1..])
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let scope = loop {
            if let Some(s) = job_scope_named(pid, &quiet) {
                break s;
            }
            assert!(std::time::Instant::now() < until, "never in its scope");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(scope.unit, quiet);
        let read = |f: &str| std::fs::read_to_string(scope.dir.join(f)).unwrap();
        assert_eq!(read("memory.max").trim(), (64u64 << 20).to_string());
        assert_eq!(read("memory.swap.max").trim(), "0");
        assert!(scope_usage(&scope).unwrap().pids.contains(&pid));
        assert!(job_scope_named(pid, "agora-job-test-other.scope").is_none());
        assert!(job_scope_named(pid, &quiet.replace("agora-job-", "agora-agent-")).is_none());
        assert!(job_scope_named(pid, &quiet.replace("quiet", "q*")).is_none());
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
        assert!(!job_scope_ended_by_memory(
            &quiet,
            std::time::Duration::from_millis(300)
        ));

        // The shell keeps 200 MB of output in a variable, over a 32 MiB cap.
        let (argv, unit) = in_job_scope(
            vec![
                "sh".into(),
                "-c".into(),
                "x=$(head -c 200000000 /dev/zero | tr '\\0' a); echo ${#x}".into(),
            ],
            &name("greedy"),
            Some(32 << 20),
        );
        let greedy = unit.unwrap();
        let status = std::process::Command::new(&argv[0])
            .args(&argv[1..])
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(!status.success());
        // A pattern that matches it (`*`, `?`, `[…]`) reads nothing and clears nothing: systemctl would take it as a glob.
        let stem = greedy.trim_end_matches(".scope");
        for glob in [
            format!("{}*.scope", &stem[..stem.len() - 3]),
            format!("{}?.scope", &stem[..stem.len() - 1]),
            format!("{}[0-9].scope", &stem[..stem.len() - 1]),
        ] {
            assert!(
                !job_scope_ended_by_memory(&glob, std::time::Duration::from_millis(300)),
                "{glob}"
            );
        }
        assert!(job_scope_ended_by_memory(
            &greedy,
            std::time::Duration::from_secs(5)
        ));
        assert!(
            !job_scope_ended_by_memory(&greedy, std::time::Duration::ZERO),
            "the record is cleared once read"
        );
    }

    /// t-15710: what a flow check left in a session of its own, its parent long gone, ends with the check's scope; a process beside it
    /// goes on. The check here is a shell that waits until it is in the scope, as the start step does.
    #[test]
    fn a_checks_scope_ends_what_left_its_session_and_nothing_else() {
        use std::io::{BufRead, Write};
        if !probe_job_scopes() {
            return;
        }
        let scope = crate::JobScope {
            unit: job_unit_of(&format!("flow-check-t{}-{0}", std::process::id())),
            memory_max: None,
        };
        let script = "read x; (setsid sleep 60 >/dev/null 2>&1 & echo $!)";
        let mut check = std::process::Command::new("sh")
            .args(["-c", script])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut beside = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .unwrap();
        put_in_job_scope(check.id(), &scope).unwrap();
        let children = CheckChildren::new(check.id());
        assert!(children.scope.is_some(), "the check's own scope is found");
        assert!(
            CheckChildren::new(beside.id()).scope.is_none(),
            "a process in no check's scope has none"
        );
        check.stdin.take().unwrap().write_all(b"go\n").unwrap();
        let mut line = String::new();
        std::io::BufReader::new(check.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let left: u32 = line.trim().parse().unwrap();
        let born = start_time(left).unwrap();
        assert!(check.wait().unwrap().success());
        assert_eq!(start_time(left), Some(born), "it outlives the check");
        children.end();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while start_time(left) == Some(born) && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let ended = start_time(left) != Some(born);
        let goes_on = beside.try_wait().unwrap().is_none();
        let _ = beside.kill();
        let _ = beside.wait();
        assert!(ended, "what the check left goes on");
        assert!(goes_on, "a process beside the check was ended");
    }

    /// ADR-0197: a node holds a job scope only when it started no later than the scope's oldest member, read in one clock (ticks
    /// since boot): a number used again by a process that started after the member is not that node. One without a member counts as
    /// held: nothing is left to end.
    #[test]
    fn a_node_holds_a_scope_only_when_it_started_before_its_members() {
        let sleep = || {
            std::process::Command::new("sleep")
                .arg("30")
                .spawn()
                .unwrap()
        };
        // A tick is 10 ms at the usual 100 Hz: 50 ms apart keeps the starts apart.
        let mut first = sleep();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let mut member = sleep();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let mut later = sleep();
        assert!(node_holds(first.id(), &[member.id()]));
        assert!(!node_holds(later.id(), &[member.id()]));
        assert!(!node_holds(4_194_399, &[member.id()]));
        assert!(node_holds(first.id(), &[]));
        assert!(
            node_holds(std::process::id(), &[]),
            "this node always holds its own"
        );
        for c in [&mut first, &mut member, &mut later] {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    /// ADR-0197: at a node's start, a job scope left by a node that is gone is ended, helpers and all, and a failed one's record is
    /// cleared; this node's own scopes and another live node's are never touched.
    ///
    /// The clean-up is for the whole user, so another copy of this test, or a node that starts meanwhile, may end the orphan first.
    /// Nothing can be said of such a round, and it is played again; an orphan that lives on after the call fails at once.
    #[test]
    fn a_gone_nodes_job_scopes_are_ended_and_a_live_ones_kept() {
        if !wait_for_probe() {
            return;
        }
        assert!(
            (0..20).any(gone_nodes_round),
            "another clean-up was first in every round"
        );
    }

    /// One round; false when another clean-up ended the orphan before this one's call.
    fn gone_nodes_round(round: u32) -> bool {
        // A node number no process can have (over the kernel's largest), and this process standing for a live node.
        let gone = 4_194_399u32;
        let unit = |node: u32, tag: &str| {
            format!(
                "agora-job-agent-1-{tag}{round}r{}-{node}",
                std::process::id()
            )
        };
        let start = |name: &str, script: &str| {
            let (argv, unit) =
                in_job_scope(vec!["sh".into(), "-c".into(), script.into()], name, None);
            let child = std::process::Command::new(&argv[0])
                .args(&argv[1..])
                .spawn()
                .unwrap();
            (child, unit.unwrap())
        };
        let (mut orphan, orphan_unit) = start(&unit(gone, "orphan"), "sleep 60");
        let (mut mine, mine_unit) = start(&unit(std::process::id(), "mine"), "sleep 60");
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while (job_scope_named(orphan.id(), &orphan_unit).is_none()
            || job_scope_named(mine.id(), &mine_unit).is_none())
            && std::time::Instant::now() < until
        {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // A failed scope of the gone node: over a tiny cap at once.
        let (argv, failed_unit) = in_job_scope(
            vec![
                "sh".into(),
                "-c".into(),
                "x=$(head -c 50000000 /dev/zero | tr '\\0' a)".into(),
            ],
            &unit(gone, "failed"),
            Some(8 << 20),
        );
        let _ = std::process::Command::new(&argv[0])
            .args(&argv[1..])
            .status();
        let failed_unit = failed_unit.unwrap();
        let state = |u: &str| {
            let out = std::process::Command::new("systemctl")
                .args([
                    "--user",
                    "show",
                    "--property=LoadState,ActiveState",
                    "--",
                    u,
                ])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !state(&failed_unit).contains("ActiveState=failed")
            && std::time::Instant::now() < until
        {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let first = orphan.try_wait().unwrap().is_none();
        let ended = end_orphan_job_scopes();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut status = orphan.try_wait().unwrap();
        while status.is_none() && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(20));
            status = orphan.try_wait().unwrap();
        }
        if status.is_none() {
            for c in [&mut orphan, &mut mine] {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
        assert!(
            status.is_some_and(|s| s.code().is_none()),
            "the orphan's job was ended"
        );
        assert!(
            mine.try_wait().unwrap().is_none(),
            "this node's own job runs on"
        );
        assert!(
            state(&failed_unit).contains("LoadState=not-found"),
            "{}",
            state(&failed_unit)
        );
        let _ = mine.kill();
        let _ = mine.wait();
        let _ = job_scope_ended_by_memory(&mine_unit, std::time::Duration::ZERO);
        first && ended >= 1
    }

    /// t-19518: what cannot be told is not an orphan: a member outside this pid namespace (0), and members that have all ended since.
    #[test]
    fn a_job_scope_whose_members_cannot_be_told_is_left_alone() {
        // Above the largest pid Linux gives: no such process, so a node that is gone.
        let gone = (1 << 22) + 1;
        let me = std::process::id();
        assert!(!node_holds(gone, &[me]), "control: an orphan's job");
        assert!(node_holds(gone, &[me, 0]));
        assert!(node_holds(gone, &[0]));
        assert!(node_holds(gone, &[gone]), "nothing left to end");
    }

    /// ADR-0197: a job's unit is always one the look-ups take: `agora-job-` put before a name without it, cut to 200 characters before
    /// `.scope`, in systemd's characters.
    #[test]
    fn a_jobs_unit_is_always_one_it_can_be_found_by() {
        assert_eq!(job_unit_base("build-3"), "agora-job-build-3");
        assert_eq!(job_unit_base("agora-job-a/b c"), "agora-job-a-b-c");
        let long = job_unit_base(&"x".repeat(300));
        assert_eq!(long.len(), 200);
        assert!(job_unit(&format!("{long}.scope")));
        for name in ["build-3", "agora-job-a/b c", "a*b?[c]"] {
            assert!(
                job_unit(&format!("{}.scope", job_unit_base(name))),
                "{name}"
            );
        }
        if wait_for_probe() {
            let (argv, unit) = in_job_scope(vec!["sh".into()], "build-3", None);
            assert_eq!(unit.as_deref(), Some("agora-job-build-3.scope"));
            assert!(
                argv.contains(&"--unit=agora-job-build-3.scope".to_string()),
                "{argv:?}"
            );
        }
    }

    /// ADR-0197: a start whose I/O class the system refuses still runs, at the CPU priority promised, and the refusal can be read back.
    #[test]
    fn a_refused_io_class_leaves_the_job_running_at_the_lowest_cpu_priority() {
        use std::os::unix::process::CommandExt;
        let mut cmd = std::process::Command::new("sh");
        cmd.args([
            "-c",
            "read -r stat < /proc/$$/stat; set -- $stat; echo ${19}; read -r _ || :",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped());
        // SAFETY: runs between fork and exec; `lower_priority_as` makes two integer system calls. `who` -1 is no kind of target, so
        // the I/O call fails (EINVAL).
        unsafe {
            cmd.pre_exec(|| lower_priority_as(-1));
        }
        let mut child = cmd.spawn().unwrap();
        assert_eq!(
            io_priority_idle(child.id()),
            io_priority_idle(std::process::id()),
            "the I/O class is the starter's"
        );
        drop(child.stdin.take());
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "19");
    }

    /// The probe's answer, waited for (it runs on a thread of its own).
    fn wait_for_probe() -> bool {
        use std::sync::atomic::Ordering;
        prepare_own_scopes();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while SCOPES.load(Ordering::Acquire) == SCOPES_CHECKING && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        user_scopes()
    }

    /// The check never holds up a start: a program that does not answer in time is a no, and is ended.
    #[test]
    fn a_probe_that_does_not_answer_in_time_is_a_no() {
        let at = std::time::Instant::now();
        let _ = probe_scopes(std::time::Duration::ZERO);
        assert!(
            at.elapsed() < std::time::Duration::from_secs(1),
            "{:?}",
            at.elapsed()
        );
    }

    fn settle(state: &std::sync::atomic::AtomicU8) -> u8 {
        use std::sync::atomic::Ordering;
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while matches!(
            state.load(Ordering::Acquire),
            SCOPES_CHECKING | SCOPES_AGAIN
        ) && std::time::Instant::now() < end
        {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        state.load(Ordering::Acquire)
    }

    /// Starts are never scoped while the first check runs; a later one leaves them scoped until it says no. A user manager that goes
    /// away later (a start that failed at once, checked again) turns the scopes off, and one that answers again turns them back on.
    #[test]
    fn scopes_follow_the_check_and_a_recheck_can_turn_them_off() {
        use std::sync::atomic::{AtomicU8, Ordering};
        static WORKS: AtomicU8 = AtomicU8::new(SCOPES_UNKNOWN);
        assert!(
            !scopes_now(&WORKS, || {
                std::thread::sleep(std::time::Duration::from_millis(50));
                true
            }),
            "not while checking"
        );
        assert!(
            !scopes_now(&WORKS, || unreachable!()),
            "one check at a time"
        );
        assert_eq!(settle(&WORKS), SCOPES_YES);
        assert!(scopes_now(&WORKS, || unreachable!()));
        assert!(
            start_probe(&WORKS, SCOPES_YES, SCOPES_AGAIN, || {
                std::thread::sleep(std::time::Duration::from_millis(300));
                false
            }),
            "a recheck starts"
        );
        assert!(scopes_now(&WORKS, || unreachable!()), "a yes until the no");
        assert!(
            !start_probe(&WORKS, SCOPES_YES, SCOPES_AGAIN, || unreachable!()),
            "and only one"
        );
        assert_eq!(settle(&WORKS), SCOPES_NO);
        assert!(
            !scopes_now(&WORKS, || unreachable!()),
            "off after a failed recheck"
        );
        assert!(
            !start_probe(&WORKS, SCOPES_YES, SCOPES_AGAIN, || true),
            "a no is not rechecked"
        );
        WORKS.store(SCOPES_NO, Ordering::Release);
    }

    /// A no is no last word: a check that took too long on a busy machine, as at login, left every later agent without a scope.
    #[test]
    fn a_no_for_agents_scopes_is_asked_again_after_a_while() {
        use std::sync::atomic::AtomicU8;
        use std::time::Duration;
        static WORKS: AtomicU8 = AtomicU8::new(SCOPES_UNKNOWN);
        let at = std::sync::Mutex::new(None);
        let hour = Duration::from_secs(3600);
        assert!(!scopes_or_again(&WORKS, &at, hour, || false));
        assert_eq!(settle(&WORKS), SCOPES_NO);
        for _ in 0..3 {
            assert!(!scopes_or_again(&WORKS, &at, hour, || unreachable!()));
            assert_eq!(settle(&WORKS), SCOPES_NO, "it holds for its time");
        }
        assert!(
            !scopes_or_again(&WORKS, &at, Duration::ZERO, || true),
            "the start that asks again does not wait"
        );
        assert_eq!(settle(&WORKS), SCOPES_YES);
        assert!(scopes_or_again(&WORKS, &at, hour, || unreachable!()));
    }

    /// t-13310: a confined job's scopes are off after a no, and each later question asks again beside itself, one at a time.
    #[test]
    fn a_no_for_confined_jobs_scopes_is_asked_again() {
        use std::sync::atomic::{AtomicU8, Ordering};
        static WORKS: AtomicU8 = AtomicU8::new(SCOPES_UNKNOWN);
        assert!(!job_scopes_now(&WORKS, || false), "not while checking");
        assert_eq!(settle(&WORKS), SCOPES_NO);
        assert!(!job_scopes_now(&WORKS, || true), "still the old answer");
        assert_eq!(settle(&WORKS), SCOPES_YES);
        assert!(job_scopes_now(&WORKS, || unreachable!()));
        assert_eq!(WORKS.load(Ordering::Acquire), SCOPES_YES);
    }

    /// A program that is not there is never wrapped: its start must fail at once, not start systemd-run and fail inside it.
    #[test]
    fn a_missing_program_is_left_to_fail_on_its_own() {
        let argv = vec!["/no/such/program-agora".to_string()];
        assert_eq!(in_own_scope(argv.clone(), "agora-x"), argv);
        let argv = vec!["no-such-program-agora-x".to_string()];
        assert_eq!(in_own_scope(argv.clone(), "agora-x"), argv);
        assert!(runnable("sh") && runnable("/bin/sh"));
        assert!(!runnable("") && !runnable("/etc/hostname-agora-none"));
    }

    /// Where this machine has a user manager, a process in its own scope is in that scope's cgroup and keeps its process id.
    #[test]
    fn a_scoped_process_is_in_its_own_cgroup() {
        if !wait_for_probe() {
            return;
        }
        let name = format!(
            "agora-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        // `$HOME` in an argument reaches the program as written (systemd-run would replace it by default), and the program runs in
        // place, under the process id it was started with.
        let argv = in_own_scope(
            vec![
                "sh".into(),
                "-c".into(),
                "echo \"$0\"; echo $$; cat /proc/self/cgroup".into(),
                "$HOME".into(),
            ],
            &name,
        );
        let child = std::process::Command::new(&argv[0])
            .args(&argv[1..])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id();
        let out = child.wait_with_output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{text}");
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("$HOME"), "{text}");
        assert_eq!(
            lines.next(),
            Some(pid.to_string().as_str()),
            "the same process: {text}"
        );
        assert!(text.contains(&format!("{name}.scope")), "{text}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod end_with_parent_tests {
    use std::io::{BufRead, Read};
    use std::time::{Duration, Instant};

    fn gone_within(pid: u32, limit: Duration) -> bool {
        let end = Instant::now() + limit;
        while crate::process_exists(pid) {
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        true
    }

    /// A child started with `end_with_parent` in a process group of its own ends, with what it started, when its parent is killed
    /// outright (it never ran its own clean-up), as a shared MCP server and `npx`'s child do when their launcher is: `PR_SET_PDEATHSIG`
    /// reaches only the child, the watcher the whole group (t-573).
    #[test]
    fn a_child_and_its_group_end_when_the_parent_is_killed() {
        let mut middle = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "linux::end_with_parent_tests::starts_a_bound_group_and_waits",
                "--ignored",
                "--nocapture",
            ])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = std::io::BufReader::new(middle.stdout.take().unwrap()).lines();
        let mut pid_after = |prefix: &str| -> u32 {
            lines
                .by_ref()
                .map_while(Result::ok)
                .find_map(|l| {
                    crate::child_output::after_prefix(&l, prefix)
                        .and_then(|p| p.trim().parse().ok())
                })
                .expect("the middle process names its child and grandchild")
        };
        let child = pid_after("child ");
        let grandchild = pid_after("grandchild ");
        assert!(crate::process_exists(child) && crate::process_exists(grandchild));
        // SAFETY: a signal to the process this test started.
        unsafe {
            libc::kill(i32::try_from(middle.id()).unwrap(), libc::SIGKILL);
        }
        let _ = middle.wait();
        assert!(
            gone_within(child, Duration::from_secs(10)),
            "the bound child outlived its parent"
        );
        assert!(
            gone_within(grandchild, Duration::from_secs(10)),
            "the child's own child outlived the parent"
        );
    }

    /// Not a test: the middle process of the test above. It starts a bound shell in a group of its own that starts a `sleep` (which
    /// ignores nothing and is not told by the kernel), says both ids and waits to be killed.
    #[test]
    #[ignore = "a helper process, started by a_child_and_its_group_end_when_the_parent_is_killed"]
    fn starts_a_bound_group_and_waits() {
        let mut cmd = std::process::Command::new("/bin/sh");
        cmd.args(["-c", "sleep 600 </dev/null >/dev/null 2>&1 & echo $!; wait"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        crate::own_process_group(&mut cmd);
        crate::end_with_parent(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let mut first = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut first)
            .unwrap();
        println!("child {}", child.id());
        println!("grandchild {}", first.trim());
        std::thread::sleep(Duration::from_secs(600));
        let _ = child.wait();
    }

    /// The watcher does not outlive a child that ends by itself: nothing is left in the child's group (the watcher is in it).
    #[test]
    fn the_watcher_ends_with_a_child_that_ends_by_itself() {
        let mut cmd = std::process::Command::new("/bin/sleep");
        cmd.arg("0.3");
        crate::own_process_group(&mut cmd);
        crate::end_with_parent(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let group = i32::try_from(child.id()).unwrap();
        child.wait().unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        // SAFETY: signal 0 only asks whether the group has a member.
        while unsafe { libc::killpg(group, 0) } == 0 {
            assert!(Instant::now() < end, "the watcher outlived its child");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The watcher keeps none of the child's descriptors: a child that closes its output while it runs gives its reader the end at
    /// once, not when the watcher ends.
    #[test]
    fn the_watcher_does_not_hold_the_childs_output_open() {
        let mut cmd = std::process::Command::new("/bin/sh");
        cmd.args(["-c", "exec >&-; sleep 3"])
            .stdout(std::process::Stdio::piped());
        crate::end_with_parent(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let started = Instant::now();
        let mut out = Vec::new();
        child.stdout.take().unwrap().read_to_end(&mut out).unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "the output stayed open for {:?}",
            started.elapsed()
        );
        child.wait().unwrap();
    }

    /// t-17072 (Bug B, forced without load): when the spawning thread exits and the process finishes exiting 500 ms later (past the
    /// old 200 ms grace window), the child dies to `PR_SET_PDEATHSIG` first, and the watcher must still end the grandchild in its
    /// group once the parent exits.
    #[test]
    fn a_group_member_ends_when_the_spawning_thread_exits_500ms_before_the_parent() {
        let exe = std::env::current_exe().unwrap();
        let out = std::process::Command::new(exe)
            .args([
                "--exact",
                "linux::end_with_parent_tests::spawns_bound_group_on_worker_thread_then_parent_sleeps",
                "--ignored",
                "--nocapture",
            ])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let stdout = String::from_utf8_lossy(&out.stdout);
        let grand: i32 = stdout
            .lines()
            .find_map(|l| l.strip_prefix("grandchild "))
            .expect("grandchild pid")
            .trim()
            .parse()
            .unwrap();
        let end = Instant::now() + Duration::from_secs(3);
        // SAFETY: signal 0 only asks whether the process exists.
        while unsafe { libc::kill(grand, 0) } == 0 {
            if Instant::now() >= end {
                // SAFETY: clean up the leaked sleep so the test leaves nothing behind.
                unsafe { libc::kill(grand, libc::SIGKILL) };
                panic!("grandchild {grand} survived after parent exited");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    #[test]
    #[ignore = "helper for a_group_member_ends_when_the_spawning_thread_exits_500ms_before_the_parent"]
    // Deliberately does not wait on `child`: the worker thread exits immediately so `PR_SET_PDEATHSIG` fires before the parent exits.
    #[allow(clippy::zombie_processes)]
    fn spawns_bound_group_on_worker_thread_then_parent_sleeps() {
        let grand = std::thread::spawn(|| {
            let mut cmd = std::process::Command::new("/bin/sh");
            cmd.args(["-c", "sleep 60 </dev/null >/dev/null 2>&1 & echo $!; wait"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null());
            crate::own_process_group(&mut cmd);
            crate::end_with_parent(&mut cmd);
            let mut child = cmd.spawn().unwrap();
            let mut first = String::new();
            std::io::BufReader::new(child.stdout.take().unwrap())
                .read_line(&mut first)
                .unwrap();
            first.trim().to_string()
        })
        .join()
        .unwrap();
        println!("\ngrandchild {grand}");
        // Wait past the old 200 ms grace window while the spawning thread is already gone.
        std::thread::sleep(Duration::from_millis(500));
    }

    /// t-17318: what `/proc/<pid>/stat` says of a process that runs, that is on its way out, and that waits on a disk with its end sent.
    #[test]
    fn a_process_on_its_way_out_is_known_by_its_stat() {
        let of = |name: &str, flags: u64, signals: u64| {
            let line = format!(
                "7 ({name}) D 1 7 7 0 -1 {flags} 9 9 9 9 9 9 9 9 20 0 3 0 99 99 99 99 1 1 0 0 0 {signals} 0 0 0 0\n"
            );
            super::stat_says_ending(line.as_bytes())
        };
        assert!(!of("agora", 0x40_0040, 0));
        assert!(of("agora", 0x40_0044, 0), "exiting");
        assert!(of("a) Z 4 (b", 0x40_0040, 256), "SIGKILL waits");
        assert!(!of("a) Z 4 (b", 0x40_0040, 1 << 14), "SIGTERM waits");
        for cut in ["", "7 (agora", "7 (agora)", "7 (agora) D 1"] {
            assert!(!super::stat_says_ending(cut.as_bytes()), "{cut:?}");
        }
        // SAFETY: reads this process's own file.
        assert!(!unsafe { super::is_ending(libc::getpid()) }, "it runs");
        let mut ended = std::process::Command::new("/bin/true").spawn().unwrap();
        let pid = i32::try_from(ended.id()).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        // SAFETY: as above, of a child not waited for yet.
        while !unsafe { super::is_ending(pid) } {
            assert!(Instant::now() < until, "an ended child is not seen as such");
            std::thread::sleep(Duration::from_millis(5));
        }
        ended.wait().unwrap();
        // SAFETY: as above; there is no such process any more.
        assert!(!unsafe { super::is_ending(pid) });
    }

    /// t-17318: a killed process has ended only when its last thread is out, and a thread that waits on a slow disk can take longer than
    /// [`PARENT_GRACE_MS`]. The child ends with the thread that started it, so the watcher has to wait on for a process that is on its way
    /// out: what the child started ends too. The slow thread is held at its exit by this test, its process's parent.
    #[test]
    fn a_group_member_ends_when_the_killed_parent_takes_longer_than_the_grace() {
        const PTRACE_SEIZE: libc::c_uint = 0x4206;
        const PTRACE_O_TRACEEXIT: usize = 0x40;
        let mut middle = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "linux::end_with_parent_tests::starts_a_bound_group_beside_a_slow_thread",
                "--ignored",
                "--nocapture",
            ])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = std::io::BufReader::new(middle.stdout.take().unwrap()).lines();
        let mut pid_after = |prefix: &str| -> u32 {
            lines
                .by_ref()
                .map_while(Result::ok)
                .find_map(|l| {
                    crate::child_output::after_prefix(&l, prefix)
                        .and_then(|p| p.trim().parse().ok())
                })
                .expect("the middle process names its thread, child and grandchild")
        };
        let slow = i32::try_from(pid_after("slow ")).unwrap();
        let child = pid_after("child ");
        let grandchild = pid_after("grandchild ");
        // SAFETY: plain calls on a thread and a process this test started; the options are an integer.
        unsafe {
            let held = libc::ptrace(PTRACE_SEIZE, slow, 0usize, PTRACE_O_TRACEEXIT);
            assert_eq!(held, 0, "{}", std::io::Error::last_os_error());
            assert_eq!(
                libc::kill(i32::try_from(middle.id()).unwrap(), libc::SIGKILL),
                0
            );
        }
        // Ended, though not read by its parent, which has not ended itself.
        let ended = || {
            std::fs::read_to_string(format!("/proc/{child}/stat"))
                .map_or(true, |s| s.contains(") Z "))
        };
        let until = Instant::now() + Duration::from_secs(10);
        while !ended() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let child_ended = ended();
        std::thread::sleep(Duration::from_millis(super::PARENT_GRACE_MS as u64 + 1000));
        let still_ending = middle.try_wait().unwrap().is_none();
        // SAFETY: waits for the stop of the held thread, lets it go on and waits for its end.
        unsafe {
            let mut status = 0;
            libc::waitpid(slow, &mut status, libc::__WALL);
            libc::ptrace(libc::PTRACE_CONT, slow, 0usize, 0usize);
            // Its end is this test's to read too, before the process can be waited for.
            libc::waitpid(slow, &mut status, libc::__WALL);
        }
        let _ = middle.wait();
        let gone = gone_within(grandchild, Duration::from_secs(5));
        if !gone {
            // SAFETY: a signal to what this test's own process started.
            unsafe { libc::kill(i32::try_from(grandchild).unwrap(), libc::SIGKILL) };
        }
        assert!(child_ended, "the bound child outlived its parent's thread");
        assert!(still_ending, "the parent was not slow to end");
        assert!(gone, "the child's own child outlived the parent");
    }

    /// Not a test: the middle process of the test above, [`starts_a_bound_group_and_waits`] beside one more thread, which it names.
    #[test]
    #[ignore = "a helper process, started by a_group_member_ends_when_the_killed_parent_takes_longer_than_the_grace"]
    fn starts_a_bound_group_beside_a_slow_thread() {
        let (say, said) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: a plain system call: this thread's id.
            say.send(unsafe { libc::syscall(libc::SYS_gettid) })
                .unwrap();
            std::thread::sleep(Duration::from_secs(600));
        });
        println!("slow {}", said.recv().unwrap());
        starts_a_bound_group_and_waits();
    }

    /// t-17072 (Bug A): checks the kernel property that the order in `bind_to_parent` rests on — a pidfd opened before the child exits
    /// still reports `POLLIN` after the child is reaped (where opening `pidfd_open(child)` after the fork would fail with `ESRCH`).
    /// This test passes without the patch as well; Bug A itself is closed by opening both pidfds before the double fork.
    #[test]
    fn an_early_child_pidfd_still_ends_a_group_member_after_the_child_was_reaped() {
        let mut cmd = std::process::Command::new("/bin/sh");
        cmd.args([
            "-c",
            "sleep 60 </dev/null >/dev/null 2>&1 & echo $!; exit 0",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
        crate::own_process_group(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let child_pid = i32::try_from(child.id()).unwrap();
        // Open both pidfds BEFORE `child` exits (same contract as `bind_to_parent`).
        // SAFETY: plain pidfd_open syscalls on live pids.
        let child_fd =
            unsafe { libc::syscall(libc::SYS_pidfd_open, child_pid, 0u32) } as libc::c_int;
        assert!(child_fd >= 0);
        let parent_fd =
            unsafe { libc::syscall(libc::SYS_pidfd_open, libc::getpid(), 0u32) } as libc::c_int;
        assert!(parent_fd >= 0);
        let mut line = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let grand: i32 = line.trim().parse().unwrap();
        // Wait and reap `child`: `child_pid` is now gone, only `grand` remains in group `-child_pid`.
        child.wait().unwrap();
        // Opening a fresh `pidfd_open(child_pid)` would fail with ESRCH here; polling our early `child_fd` still sees POLLIN.
        let mut pfd = libc::pollfd {
            fd: child_fd,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: valid pollfd for our open `child_fd`.
        let ready = unsafe { libc::poll(&mut pfd, 1, 100) };
        assert!(
            ready > 0 && pfd.revents != 0,
            "early child_fd must report exit"
        );
        // SAFETY: signal 0 checks the group is still held by `grand`.
        assert_eq!(
            unsafe { libc::kill(-child_pid, 0) },
            0,
            "group held by grand"
        );
        // SAFETY: clean up `grand` and close our test pidfds.
        unsafe {
            libc::kill(-child_pid, libc::SIGTERM);
            libc::close(child_fd);
            libc::close(parent_fd);
        }
        let end = Instant::now() + Duration::from_secs(3);
        while unsafe { libc::kill(grand, 0) } == 0 {
            assert!(Instant::now() < end, "grandchild {grand} survived");
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// A child started with `end_with_parent` ends when its parent is killed outright (it never ran its own clean-up), as a shared
    /// MCP server does when its launcher is (follow-up of the review of 36ded6a8).
    #[test]
    fn a_child_bound_to_its_parent_ends_when_the_parent_is_killed() {
        let mut middle = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "linux::end_with_parent_tests::starts_a_bound_child_and_waits",
                "--ignored",
                "--nocapture",
            ])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let out = std::io::BufReader::new(middle.stdout.take().unwrap());
        let child: u32 = out
            .lines()
            .map_while(Result::ok)
            .find_map(|l| {
                crate::child_output::after_prefix(&l, "child ").and_then(|p| p.trim().parse().ok())
            })
            .expect("the middle process names its child");
        assert!(crate::process_exists(child));
        // SAFETY: a signal to the process this test started.
        unsafe {
            libc::kill(i32::try_from(middle.id()).unwrap(), libc::SIGKILL);
        }
        let _ = middle.wait();
        let end = Instant::now() + Duration::from_secs(10);
        while crate::process_exists(child) {
            assert!(Instant::now() < end, "the bound child outlived its parent");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Not a test: the middle process of the test above, which starts a bound `sleep`, says its id and waits to be killed.
    #[test]
    #[ignore = "a helper process, started by a_child_bound_to_its_parent_ends_when_the_parent_is_killed"]
    fn starts_a_bound_child_and_waits() {
        let mut cmd = std::process::Command::new("sleep");
        // Not on this process's output: a child left behind by a failing run must not hold the test's pipe open.
        cmd.arg("600")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        crate::end_with_parent(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        println!("child {}", child.id());
        std::thread::sleep(Duration::from_secs(600));
        let _ = child.wait();
    }

    #[test]
    fn f399_linux_service_refusal_rejects_parent_dir() {
        let spec = crate::ServiceSpec {
            name: "agora".into(),
            description: "Agora".into(),
            program: "/usr/bin/agora".into(),
            args: vec![],
            env: vec![],
            work_dir: "/home/user/../work".into(),
            restart_supervisor_on_failure: true,
            keep_children_on_stop: false,
        };
        assert!(crate::linux::service_refusal(&spec).is_some());
        assert!(crate::linux::unit_text(&spec).is_err());
    }
}

// K19 (2026-12-03): logind's shutdown notice. The node takes a delay lock (`Inhibit("shutdown", …, "delay")`) on the system bus and
// hears `PrepareForShutdown(true)` before systemd signals anything; it writes its state while the lock holds the shutdown back, then
// lets go. A sleep is not held back: it ends no agent. The bus is spoken here directly (four calls: `Hello`, `AddMatch`, `Inhibit`,
// and the signal), so no D-Bus library is needed.

/// An OS shutdown was announced and not called off ([`os_shutdown_coming`]).
static SHUTDOWN_COMING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How long a watch whose bus connection ended waits before it connects again.
const BUS_RETRY: std::time::Duration = std::time::Duration::from_secs(30);

/// How long the node may write its state once a shutdown is announced: the lock goes then, whether or not it is done (logind waits at
/// most `InhibitDelayMaxSec`, 5 s by default, and a slow disk must not hold the machine's shutdown back).
const NOTICE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(3);

/// How long the connection's set-up (authentication and the three calls) may take before it is given up.
const BUS_SETUP_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Whether logind announced a shutdown that was not called off since ([`watch_os_shutdown`]).
pub(crate) fn os_shutdown_coming() -> bool {
    SHUTDOWN_COMING.load(std::sync::atomic::Ordering::Acquire)
}

/// On a thread of its own (the caller is not held up): connects to the system bus, takes logind's delay lock as `who` for the reason
/// `why` (both shown by `systemd-inhibit --list`), and runs `on_notice` when a shutdown is announced, letting the lock go once it
/// returned or [`NOTICE_DEADLINE`] passed. A connection that cannot be made (the bus not up yet, logind refusing the lock) or that ends
/// is tried again every [`BUS_RETRY`], with a new lock; [`os_shutdown_coming`] is cleared whenever a connection ends. An error only when
/// the thread cannot start.
pub(crate) fn watch_os_shutdown(
    who: &str,
    why: &str,
    on_notice: Box<dyn Fn() + Send + Sync>,
) -> io::Result<()> {
    let on_notice: std::sync::Arc<dyn Fn() + Send + Sync> = std::sync::Arc::from(on_notice);
    let (who, why) = (who.to_string(), why.to_string());
    let path = system_bus_path();
    std::thread::Builder::new()
        .name("agora-shutdown-notice".into())
        .spawn(move || loop {
            if let Ok(mut w) = logind::Watch::connect(&path, &who, &why) {
                let _ended = w.run(&SHUTDOWN_COMING, &on_notice, NOTICE_DEADLINE);
                // The old lock goes with its connection before a new one is made.
                drop(w);
            }
            std::thread::sleep(BUS_RETRY);
        })?;
    Ok(())
}

/// How long `agora doctor` waits, in all, for the system bus to say whether logind is there (a hung bus never holds the doctor up).
const PROBE_WAIT: std::time::Duration = std::time::Duration::from_millis(800);

/// See [`crate::shutdown_notice_available`]: whether logind's name has an owner on the system bus, asked on a thread of its own and
/// waited for at most [`PROBE_WAIT`] (no answer by then is no).
pub(crate) fn shutdown_notice_available() -> bool {
    let path = system_bus_path();
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("agora-logind-probe".into())
        .spawn(move || {
            let present = std::os::unix::net::UnixStream::connect(&path)
                .and_then(|s| logind::present_over(s, PROBE_WAIT))
                .unwrap_or(false);
            let _ = tx.send(present);
        });
    spawned.is_ok() && rx.recv_timeout(PROBE_WAIT).unwrap_or(false)
}

/// The system bus's socket: `DBUS_SYSTEM_BUS_ADDRESS` when it names a `unix:path=`, else the standard path.
fn system_bus_path() -> PathBuf {
    bus_path_of(std::env::var("DBUS_SYSTEM_BUS_ADDRESS").ok().as_deref())
}

/// [`system_bus_path`] of an address in D-Bus's form (`unix:path=/x;…`): its first `unix:path=`, else the standard path (an abstract
/// or TCP address is not used).
fn bus_path_of(address: Option<&str>) -> PathBuf {
    address
        .and_then(unix_path_of)
        .unwrap_or_else(|| PathBuf::from("/run/dbus/system_bus_socket"))
}

/// The first `unix:path=` of an address in D-Bus's form.
fn unix_path_of(address: &str) -> Option<PathBuf> {
    address.split(';').find_map(|one| {
        one.strip_prefix("unix:")?
            .split(',')
            .find_map(|kv| kv.strip_prefix("path=").map(PathBuf::from))
    })
}

/// The little of D-Bus the shutdown notice and a confined job's scope need (the wire format of the D-Bus specification, little-endian out, both in).
mod logind {
    use std::collections::VecDeque;
    use std::io::{self, Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// The largest message read (logind's are a few hundred bytes); a longer one ends the connection.
    pub(super) const MAX_MESSAGE: usize = 1 << 20;

    const METHOD_CALL: u8 = 1;
    const METHOD_RETURN: u8 = 2;
    const ERROR: u8 = 3;
    const SIGNAL: u8 = 4;

    const BUS: &str = "org.freedesktop.DBus";
    const BUS_PATH: &str = "/org/freedesktop/DBus";
    const LOGIND: &str = "org.freedesktop.login1";
    const LOGIND_PATH: &str = "/org/freedesktop/login1";
    const MANAGER: &str = "org.freedesktop.login1.Manager";

    fn bad(what: &str) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, what.to_string())
    }

    /// One message as read: what the notice needs of its header, its body and the descriptors that came with it.
    #[derive(Debug, Default)]
    pub(super) struct Message {
        pub kind: u8,
        /// The sender's number for it (what a reply names); only the tests' fake bus answers calls.
        #[cfg_attr(not(test), allow(dead_code))]
        pub serial: u32,
        pub reply_serial: Option<u32>,
        pub path: Option<String>,
        pub interface: Option<String>,
        pub member: Option<String>,
        pub error_name: Option<String>,
        /// The bus's unique name of the sender (the bus writes it; a client cannot choose it).
        pub sender: Option<String>,
        pub signature: String,
        pub big_endian: bool,
        pub body: Vec<u8>,
        pub fds: Vec<OwnedFd>,
    }

    impl Message {
        /// The body's first `b`, when the body starts with one.
        pub fn first_bool(&self) -> Option<bool> {
            if !self.signature.starts_with('b') || self.body.len() < 4 {
                return None;
            }
            Some(read_u32(&self.body, 0, self.big_endian)? != 0)
        }

        /// The body's first `s`, when the body starts with one.
        pub fn first_string(&self) -> Option<String> {
            self.strings(1)?.pop()
        }

        /// The body's first `n` values, when they are all `s`.
        pub fn strings(&self, n: usize) -> Option<Vec<String>> {
            if self.signature.len() < n || !self.signature.bytes().take(n).all(|c| c == b's') {
                return None;
            }
            let mut out = Vec::with_capacity(n);
            let mut at = 0usize;
            for _ in 0..n {
                at = align(at, 4);
                let len = read_u32(&self.body, at, self.big_endian)? as usize;
                let start = at.checked_add(4)?;
                let end = start.checked_add(len)?;
                out.push(String::from_utf8(self.body.get(start..end)?.to_vec()).ok()?);
                at = end.checked_add(1)?;
            }
            Some(out)
        }
    }

    fn read_u32(b: &[u8], at: usize, big: bool) -> Option<u32> {
        let x: [u8; 4] = b.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if big {
            u32::from_be_bytes(x)
        } else {
            u32::from_le_bytes(x)
        })
    }

    fn align(n: usize, to: usize) -> usize {
        n.div_ceil(to) * to
    }

    /// Writes values aligned from the start of the message, as the wire format counts.
    #[derive(Default)]
    pub(super) struct Out(pub Vec<u8>);

    impl Out {
        fn pad(&mut self, to: usize) {
            let n = align(self.0.len(), to);
            self.0.resize(n, 0);
        }
        fn u8(&mut self, v: u8) {
            self.0.push(v);
        }
        fn u32(&mut self, v: u32) {
            self.pad(4);
            self.0.extend_from_slice(&v.to_le_bytes());
        }
        pub fn string(&mut self, s: &str) {
            self.u32(s.len() as u32);
            self.0.extend_from_slice(s.as_bytes());
            self.0.push(0);
        }
        fn signature(&mut self, s: &str) {
            self.u8(s.len() as u8);
            self.0.extend_from_slice(s.as_bytes());
            self.0.push(0);
        }
        /// One header field: its code and a variant of the type `sig` (`o`, `s`, `g` or `u`).
        fn field(&mut self, code: u8, sig: &str, value: &FieldValue<'_>) {
            self.pad(8);
            self.u8(code);
            self.signature(sig);
            match value {
                FieldValue::Str(s) if sig == "g" => self.signature(s),
                FieldValue::Str(s) => self.string(s),
                FieldValue::U32(v) => self.u32(*v),
            }
        }
    }

    enum FieldValue<'a> {
        Str(&'a str),
        U32(u32),
    }

    /// A whole message: `body` is already marshalled with `sig` from an 8-aligned start (as every body starts).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn message(
        kind: u8,
        serial: u32,
        dest: Option<&str>,
        path: Option<&str>,
        interface: Option<&str>,
        member: Option<&str>,
        reply_serial: Option<u32>,
        sender: Option<&str>,
        sig: &str,
        unix_fds: u32,
        body: &[u8],
    ) -> Vec<u8> {
        let mut fields = Out(vec![0; 16]);
        if let Some(p) = path {
            fields.field(1, "o", &FieldValue::Str(p));
        }
        if let Some(i) = interface {
            fields.field(2, "s", &FieldValue::Str(i));
        }
        if let Some(m) = member {
            fields.field(3, "s", &FieldValue::Str(m));
        }
        if let Some(r) = reply_serial {
            fields.field(5, "u", &FieldValue::U32(r));
        }
        if let Some(d) = dest {
            fields.field(6, "s", &FieldValue::Str(d));
        }
        if let Some(from) = sender {
            fields.field(7, "s", &FieldValue::Str(from));
        }
        if !sig.is_empty() {
            fields.field(8, "g", &FieldValue::Str(sig));
        }
        if unix_fds > 0 {
            fields.field(9, "u", &FieldValue::U32(unix_fds));
        }
        let fields_len = (fields.0.len() - 16) as u32;
        let mut m = fields.0;
        m[0] = b'l';
        m[1] = kind;
        m[2] = 0;
        m[3] = 1;
        m[4..8].copy_from_slice(&(body.len() as u32).to_le_bytes());
        m[8..12].copy_from_slice(&serial.to_le_bytes());
        m[12..16].copy_from_slice(&fields_len.to_le_bytes());
        let body_at = align(m.len(), 8);
        m.resize(body_at, 0);
        m.extend_from_slice(body);
        m
    }

    /// The length of the message that starts `buf`, once its fixed part is there; an error for one that is not D-Bus or too long.
    pub(super) fn message_len(buf: &[u8]) -> io::Result<Option<usize>> {
        if buf.len() < 16 {
            return Ok(None);
        }
        let big = match buf[0] {
            b'l' => false,
            b'B' => true,
            _ => return Err(bad("endianness")),
        };
        let body = read_u32(buf, 4, big).ok_or_else(|| bad("header"))? as usize;
        let fields = read_u32(buf, 12, big).ok_or_else(|| bad("header"))? as usize;
        let total = align(16usize.saturating_add(fields), 8).saturating_add(body);
        if total > MAX_MESSAGE {
            return Err(bad("message too long"));
        }
        Ok(Some(total))
    }

    /// Reads one whole message (`buf` holds exactly it).
    pub(super) fn parse(buf: &[u8]) -> io::Result<Message> {
        let total = message_len(buf)?.ok_or_else(|| bad("short"))?;
        if buf.len() != total {
            return Err(bad("length"));
        }
        let big = buf[0] == b'B';
        let mut m = Message {
            kind: buf[1],
            serial: read_u32(buf, 8, big).ok_or_else(|| bad("header"))?,
            big_endian: big,
            ..Message::default()
        };
        let fields_end = 16 + read_u32(buf, 12, big).ok_or_else(|| bad("header"))? as usize;
        let mut at = 16;
        let str_at = |at: &mut usize| -> io::Result<String> {
            *at = align(*at, 4);
            let n = read_u32(buf, *at, big).ok_or_else(|| bad("string"))? as usize;
            let end = at
                .checked_add(4)
                .and_then(|x| x.checked_add(n))
                .ok_or_else(|| bad("string"))?;
            let s = buf.get(*at + 4..end).ok_or_else(|| bad("string"))?;
            *at = end + 1;
            String::from_utf8(s.to_vec()).map_err(|_| bad("string"))
        };
        let sig_at = |at: &mut usize| -> io::Result<String> {
            let n = *buf.get(*at).ok_or_else(|| bad("signature"))? as usize;
            let s = buf
                .get(*at + 1..*at + 1 + n)
                .ok_or_else(|| bad("signature"))?;
            *at += 1 + n + 1;
            String::from_utf8(s.to_vec()).map_err(|_| bad("signature"))
        };
        while at < fields_end {
            at = align(at, 8);
            if at >= fields_end {
                break;
            }
            let code = *buf.get(at).ok_or_else(|| bad("field"))?;
            at += 1;
            let sig = sig_at(&mut at)?;
            match sig.as_str() {
                "s" | "o" => {
                    let v = str_at(&mut at)?;
                    match code {
                        1 => m.path = Some(v),
                        2 => m.interface = Some(v),
                        3 => m.member = Some(v),
                        4 => m.error_name = Some(v),
                        7 => m.sender = Some(v),
                        _ => {}
                    }
                }
                "g" => {
                    let v = sig_at(&mut at)?;
                    if code == 8 {
                        m.signature = v;
                    }
                }
                "u" => {
                    at = align(at, 4);
                    let v = read_u32(buf, at, big).ok_or_else(|| bad("field"))?;
                    at += 4;
                    if code == 5 {
                        m.reply_serial = Some(v);
                    }
                }
                _ => return Err(bad("field type")),
            }
        }
        if at > fields_end {
            return Err(bad("fields"));
        }
        let body_at = align(fields_end, 8);
        m.body = buf.get(body_at..).ok_or_else(|| bad("body"))?.to_vec();
        Ok(m)
    }

    /// A connection to the bus, authenticated, with descriptors passed.
    pub(super) struct Conn {
        stream: UnixStream,
        buf: Vec<u8>,
        /// Descriptors received, each with where in the stream the bytes it came with begin: a message takes those that came within
        /// it, as many as its `UNIX_FDS` says, and the rest that came within it are closed.
        fds: VecDeque<(u64, OwnedFd)>,
        /// Bytes of the stream taken as whole messages so far.
        consumed: u64,
        /// Messages read while a reply was awaited, for [`Conn::read`] to give next (at most [`MAX_PENDING`]).
        pending: VecDeque<Message>,
        serial: u32,
        /// When every read must be done, however little comes at a time; `None`: only the stream's own time-out, each read by itself.
        until: Option<Instant>,
    }

    /// The most messages kept while a reply is awaited; beyond it the oldest go (logind sends a few signals at most).
    const MAX_PENDING: usize = 64;

    impl Conn {
        /// Authenticates as this process's user (`EXTERNAL`) and asks for descriptor passing; the stream is already connected.
        pub fn open(stream: UnixStream) -> io::Result<Self> {
            Self::open_until(stream, None)
        }

        /// [`Conn::open`], with one moment by which all of the connection's reads are over (`TimedOut` after it).
        pub fn open_until(stream: UnixStream, until: Option<Instant>) -> io::Result<Self> {
            let mut c = Conn {
                stream,
                buf: Vec::new(),
                fds: VecDeque::new(),
                consumed: 0,
                pending: VecDeque::new(),
                serial: 0,
                until,
            };
            // SAFETY: getuid has no preconditions and cannot fail.
            let uid = unsafe { libc::getuid() };
            let hex: String = uid
                .to_string()
                .bytes()
                .map(|b| format!("{b:02x}"))
                .collect();
            c.stream
                .write_all(format!("\0AUTH EXTERNAL {hex}\r\n").as_bytes())?;
            if !c.line()?.starts_with("OK ") {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "bus refused authentication",
                ));
            }
            c.stream.write_all(b"NEGOTIATE_UNIX_FD\r\n")?;
            if !c.line()?.starts_with("AGREE_UNIX_FD") {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "bus passes no descriptors",
                ));
            }
            c.stream.write_all(b"BEGIN\r\n")?;
            Ok(c)
        }

        /// Before a read: gives it what is left until [`Conn::until`].
        fn bound(&self) -> io::Result<()> {
            let Some(until) = self.until else {
                return Ok(());
            };
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.stream.set_read_timeout(Some(left))
        }

        /// One line of the authentication exchange (the bus says nothing else until `BEGIN`).
        fn line(&mut self) -> io::Result<String> {
            let mut line = Vec::new();
            let mut b = [0u8; 1];
            while !line.ends_with(b"\r\n") {
                if line.len() > 512 {
                    return Err(bad("auth line"));
                }
                self.bound()?;
                if self.stream.read(&mut b)? == 0 {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                line.push(b[0]);
            }
            String::from_utf8(line).map_err(|_| bad("auth line"))
        }

        /// Sends a method call; its serial.
        pub fn call(
            &mut self,
            dest: &str,
            path: &str,
            iface: &str,
            member: &str,
            sig: &str,
            body: &[u8],
        ) -> io::Result<u32> {
            self.serial += 1;
            let m = message(
                METHOD_CALL,
                self.serial,
                Some(dest),
                Some(path),
                Some(iface),
                Some(member),
                None,
                None,
                sig,
                0,
                body,
            );
            self.stream.write_all(&m)?;
            Ok(self.serial)
        }

        /// The next message (one kept while a reply was awaited first), with the descriptors it carries.
        pub fn read(&mut self) -> io::Result<Message> {
            if let Some(m) = self.pending.pop_front() {
                return Ok(m);
            }
            self.read_wire()
        }

        /// The next message from the stream.
        fn read_wire(&mut self) -> io::Result<Message> {
            loop {
                if let Some(n) = message_len(&self.buf)? {
                    if self.buf.len() >= n {
                        let rest = self.buf.split_off(n);
                        let whole = std::mem::replace(&mut self.buf, rest);
                        let end = self.consumed + n as u64;
                        self.consumed = end;
                        let mut m = parse(&whole)?;
                        let want = unix_fds(&whole).unwrap_or(0) as usize;
                        while m.fds.len() < want {
                            match self.fds.pop_front() {
                                Some((at, fd)) if at < end => m.fds.push(fd),
                                _ => return Err(bad("descriptor missing")),
                            }
                        }
                        // Any more that came within this message are not its: closed, so none pairs with a later one.
                        while self.fds.front().is_some_and(|(at, _)| *at < end) {
                            drop(self.fds.pop_front());
                        }
                        return Ok(m);
                    }
                }
                self.fill()?;
            }
        }

        /// The reply to `serial`: its body and descriptors, or the bus's error as `PermissionDenied` (logind's refusal) or `Other`.
        /// Signals and other messages that come first are kept for [`Conn::read`].
        pub fn reply(&mut self, serial: u32) -> io::Result<Message> {
            loop {
                let m = self.read_wire()?;
                match m.kind {
                    METHOD_RETURN if m.reply_serial == Some(serial) => return Ok(m),
                    ERROR if m.reply_serial == Some(serial) => {
                        let name = m.error_name.unwrap_or_default();
                        let kind = if name.ends_with("AccessDenied")
                            || name.ends_with("InteractiveAuthorizationRequired")
                        {
                            io::ErrorKind::PermissionDenied
                        } else {
                            io::ErrorKind::Other
                        };
                        return Err(io::Error::new(kind, name));
                    }
                    _ => {
                        if self.pending.len() == MAX_PENDING {
                            self.pending.pop_front();
                        }
                        self.pending.push_back(m);
                    }
                }
            }
        }

        /// Reads more bytes, and any descriptors that came with them (`recvmsg`, close-on-exec).
        fn fill(&mut self) -> io::Result<()> {
            self.bound()?;
            let mut data = [0u8; 4096];
            // Room for a few descriptors: the bus sends one with the lock.
            let mut control = [0u64; 8];
            let mut iov = libc::iovec {
                iov_base: data.as_mut_ptr().cast(),
                iov_len: data.len(),
            };
            // SAFETY: an all-zero msghdr is valid; its pointers are set below to live buffers.
            let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
            msg.msg_iov = &mut iov;
            msg.msg_iovlen = 1;
            msg.msg_control = control.as_mut_ptr().cast();
            msg.msg_controllen = std::mem::size_of_val(&control) as _;
            let n = loop {
                // SAFETY: the socket is open and every buffer in `msg` lives for the call.
                let r = unsafe {
                    libc::recvmsg(self.stream.as_raw_fd(), &mut msg, libc::MSG_CMSG_CLOEXEC)
                };
                if r >= 0 {
                    break r as usize;
                }
                let e = io::Error::last_os_error();
                if e.kind() != io::ErrorKind::Interrupted {
                    return Err(e);
                }
            };
            let at = self.consumed + self.buf.len() as u64;
            // SAFETY: the control buffer was filled by recvmsg; the CMSG macros walk it within msg_controllen.
            unsafe {
                let mut c = libc::CMSG_FIRSTHDR(&msg);
                while !c.is_null() {
                    if (*c).cmsg_level == libc::SOL_SOCKET && (*c).cmsg_type == libc::SCM_RIGHTS {
                        let data = libc::CMSG_DATA(c).cast::<libc::c_int>();
                        let count = ((*c).cmsg_len as usize - libc::CMSG_LEN(0) as usize)
                            / std::mem::size_of::<libc::c_int>();
                        for i in 0..count {
                            self.fds.push_back((
                                at,
                                OwnedFd::from_raw_fd(std::ptr::read_unaligned(data.add(i))),
                            ));
                        }
                    }
                    c = libc::CMSG_NXTHDR(&msg, c);
                }
            }
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.buf.extend_from_slice(&data[..n]);
            if self.buf.len() > MAX_MESSAGE {
                return Err(bad("message too long"));
            }
            Ok(())
        }
    }

    /// The `UNIX_FDS` header field of a whole message.
    fn unix_fds(buf: &[u8]) -> Option<u32> {
        let big = buf.first()? == &b'B';
        let fields_end = 16 + read_u32(buf, 12, big)? as usize;
        let mut at = 16;
        while at < fields_end {
            at = align(at, 8);
            if at >= fields_end {
                break;
            }
            let code = *buf.get(at)?;
            let n = *buf.get(at + 1)? as usize;
            let sig = buf.get(at + 2..at + 2 + n)?;
            at += 2 + n + 1;
            match sig {
                b"u" => {
                    at = align(at, 4);
                    let v = read_u32(buf, at, big)?;
                    at += 4;
                    if code == 9 {
                        return Some(v);
                    }
                }
                b"s" | b"o" => {
                    at = align(at, 4);
                    at += 4 + read_u32(buf, at, big)? as usize + 1;
                }
                b"g" => at += 1 + *buf.get(at)? as usize + 1,
                _ => return None,
            }
        }
        None
    }

    /// The shutdown watch: a bus connection that listens for logind's `PrepareForShutdown` and, while no shutdown is announced, holds
    /// logind's delay lock (the descriptor; closing it lets the lock go).
    pub(super) struct Watch {
        conn: Conn,
        lock: Option<OwnedFd>,
        /// logind's unique name on the bus: only its `PrepareForShutdown` counts.
        owner: Option<String>,
        /// Who takes the lock and why, as `systemd-inhibit --list` shows them (the caller's words).
        who: String,
        why: String,
    }

    /// ADR-0197 Amendment A: asks the user's service manager, over `stream`, for a scope `unit` that holds process `pid`, capped at
    /// `memory_max` with no swap when given (what `systemd-run --scope` asks for), all by `until`. `Ok` once it took the request.
    pub fn start_scope(
        stream: UnixStream,
        until: Instant,
        unit: &str,
        pid: u32,
        memory_max: Option<u64>,
    ) -> io::Result<()> {
        // The few small messages fit the socket's buffer; a bus that takes none of them ends here too.
        stream.set_write_timeout(Some(Duration::from_secs(1)))?;
        let mut c = Conn::open_until(stream, Some(until))?;
        let hello = c.call(BUS, BUS_PATH, BUS, "Hello", "", &[])?;
        c.reply(hello)?;
        let asked = c.call(
            "org.freedesktop.systemd1",
            "/org/freedesktop/systemd1",
            "org.freedesktop.systemd1.Manager",
            "StartTransientUnit",
            "ssa(sv)a(sa(sv))",
            &scope_body(unit, pid, memory_max),
        )?;
        c.reply(asked).map(|_| ())
    }

    /// The body of that call: the unit, `fail` (never in the place of another), its properties and no auxiliary units.
    pub(super) fn scope_body(unit: &str, pid: u32, memory_max: Option<u64>) -> Vec<u8> {
        let mut out = Out::default();
        out.string(unit);
        out.string("fail");
        let mut props = Out::default(); // starts on 8 bytes, as the array's first struct does
        props.string("PIDs");
        props.signature("au");
        props.u32(4);
        props.u32(pid);
        for (name, value) in [
            ("MemoryMax", memory_max),
            ("MemorySwapMax", memory_max.map(|_| 0)),
        ] {
            if let Some(v) = value {
                props.pad(8);
                props.string(name);
                props.signature("t");
                props.pad(8);
                props.0.extend_from_slice(&v.to_le_bytes());
            }
        }
        out.u32(props.0.len() as u32);
        out.pad(8);
        out.0.extend_from_slice(&props.0);
        out.u32(0);
        out.pad(8);
        out.0
    }

    /// Whether logind's name has an owner on the bus over `stream` (`agora doctor`'s probe): authentication, `Hello`, `GetNameOwner`,
    /// each read and write bounded by `wait`. The bus's `NameHasNoOwner` is no; any other failure an error.
    pub fn present_over(stream: UnixStream, wait: Duration) -> io::Result<bool> {
        stream.set_read_timeout(Some(wait))?;
        stream.set_write_timeout(Some(wait))?;
        let mut conn = Conn::open(stream)?;
        let hello = conn.call(BUS, BUS_PATH, BUS, "Hello", "", &[])?;
        conn.reply(hello)?;
        let mut name = Out(Vec::new());
        name.string(LOGIND);
        let serial = conn.call(BUS, BUS_PATH, BUS, "GetNameOwner", "s", &name.0)?;
        match conn.reply(serial) {
            Ok(m) => Ok(m.first_string().is_some_and(|owner| !owner.is_empty())),
            Err(e) if e.to_string().ends_with(".NameHasNoOwner") => Ok(false),
            Err(e) => Err(e),
        }
    }

    impl Watch {
        /// Connects to the system bus at `path` and sets the watch up.
        pub fn connect(path: &Path, who: &str, why: &str) -> io::Result<Self> {
            Self::over(UnixStream::connect(path)?, who, why)
        }

        /// Sets the watch up over a connected stream: authentication, `Hello`, the match for the signal, then the lock. The set-up has
        /// [`super::BUS_SETUP_WAIT`]; once it is done the watch waits as long as it takes.
        pub fn over(stream: UnixStream, who: &str, why: &str) -> io::Result<Self> {
            stream.set_read_timeout(Some(super::BUS_SETUP_WAIT))?;
            let mut conn = Conn::open(stream)?;
            let hello = conn.call(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "Hello",
                "",
                &[],
            )?;
            conn.reply(hello)?;
            // logind's notice, and logind's name changing hands (it started again: its old lock means nothing then).
            for r in [
                format!("type='signal',sender='{LOGIND}',path='{LOGIND_PATH}',interface='{MANAGER}',member='PrepareForShutdown'"),
                format!("type='signal',sender='{BUS}',path='{BUS_PATH}',interface='{BUS}',member='NameOwnerChanged',arg0='{LOGIND}'"),
            ] {
                let mut rule = Out(Vec::new());
                rule.string(&r);
                let m = conn.call(BUS, BUS_PATH, BUS, "AddMatch", "s", &rule.0)?;
                conn.reply(m)?;
            }
            let mut w = Watch {
                conn,
                lock: None,
                owner: None,
                who: who.to_string(),
                why: why.to_string(),
            };
            w.ask_owner()?;
            w.take_lock()?;
            w.conn.stream.set_read_timeout(None)?;
            Ok(w)
        }

        /// Asks the bus which connection owns logind's name now.
        fn ask_owner(&mut self) -> io::Result<()> {
            let mut name = Out(Vec::new());
            name.string(LOGIND);
            let serial = self.conn.call(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "GetNameOwner",
                "s",
                &name.0,
            )?;
            self.owner = Some(
                self.conn
                    .reply(serial)?
                    .first_string()
                    .ok_or_else(|| bad("GetNameOwner"))?,
            );
            Ok(())
        }

        /// Whether `m` is logind's `PrepareForShutdown`: its sender is the owner of logind's name (asked again once, when logind may
        /// have started again since), its path and interface logind's.
        fn is_logind_notice(&mut self, m: &Message) -> io::Result<bool> {
            if m.kind != SIGNAL
                || m.member.as_deref() != Some("PrepareForShutdown")
                || m.interface.as_deref() != Some(MANAGER)
                || m.path.as_deref() != Some(LOGIND_PATH)
                || m.sender.is_none()
            {
                return Ok(false);
            }
            if m.sender != self.owner {
                self.ask_owner()?;
            }
            Ok(m.sender == self.owner)
        }

        /// Asks logind for the delay lock and keeps its descriptor.
        fn take_lock(&mut self) -> io::Result<()> {
            let mut body = Out(Vec::new());
            for s in ["shutdown", self.who.as_str(), self.why.as_str(), "delay"] {
                body.string(s);
            }
            let serial =
                self.conn
                    .call(LOGIND, LOGIND_PATH, MANAGER, "Inhibit", "ssss", &body.0)?;
            let mut r = self.conn.reply(serial)?;
            if r.signature != "h" || r.fds.is_empty() {
                return Err(bad("Inhibit gave no descriptor"));
            }
            self.lock = Some(r.fds.remove(0));
            Ok(())
        }

        /// Whether the lock is held now.
        #[cfg(test)]
        pub fn holds_lock(&self) -> bool {
            self.lock.is_some()
        }

        /// Waits for logind's signals until the connection ends (its error); `coming` is cleared then, as a notice that can no longer
        /// be called off must not count for ever. A shutdown announced: `coming` is set, `on_notice` runs on a thread of its own while
        /// the lock still holds the shutdown back, and the lock goes once it returned or `deadline` passed. Called off: `coming` is
        /// cleared and the lock taken again. logind's name changing hands: its old lock is let go and one taken from the new owner.
        pub fn run(
            &mut self,
            coming: &AtomicBool,
            on_notice: &Arc<dyn Fn() + Send + Sync>,
            deadline: Duration,
        ) -> io::Result<()> {
            let ended = self.listen(coming, on_notice, deadline);
            coming.store(false, Ordering::Release);
            ended
        }

        /// logind's name changed hands (`NameOwnerChanged` from the bus itself, for logind's name): its new owner, empty when gone.
        fn new_logind_owner(m: &Message) -> Option<String> {
            if m.kind != SIGNAL
                || m.member.as_deref() != Some("NameOwnerChanged")
                || m.interface.as_deref() != Some(BUS)
                || m.sender.as_deref() != Some(BUS)
            {
                return None;
            }
            let v = m.strings(3)?;
            (v[0] == LOGIND).then(|| v[2].clone())
        }

        fn listen(
            &mut self,
            coming: &AtomicBool,
            on_notice: &Arc<dyn Fn() + Send + Sync>,
            deadline: Duration,
        ) -> io::Result<()> {
            loop {
                let m = self.conn.read()?;
                if let Some(owner) = Self::new_logind_owner(&m) {
                    drop(self.lock.take());
                    self.owner = (!owner.is_empty()).then_some(owner);
                    if self.owner.is_some() && !coming.load(Ordering::Acquire) {
                        self.take_lock()?;
                    }
                    continue;
                }
                if !self.is_logind_notice(&m)? {
                    continue;
                }
                match m.first_bool() {
                    Some(true) => {
                        coming.store(true, Ordering::Release);
                        let (done, wait) = std::sync::mpsc::channel();
                        let notice = Arc::clone(on_notice);
                        let started = std::thread::Builder::new()
                            .name("agora-shutdown-write".into())
                            .spawn(move || {
                                notice();
                                let _ = done.send(());
                            })
                            .is_ok();
                        if started {
                            let _ = wait.recv_timeout(deadline);
                        }
                        drop(self.lock.take());
                    }
                    Some(false) => {
                        coming.store(false, Ordering::Release);
                        if self.lock.is_none() {
                            self.take_lock()?;
                        }
                    }
                    None => {}
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod shutdown_notice_tests {
    use super::logind::{self, Message, Out, Watch};
    use std::io::{Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    const RETURN: u8 = 2;
    const ERROR: u8 = 3;
    const SIGNAL: u8 = 4;
    /// logind's unique name on the fake bus, and the one it gets when it starts again.
    const LOGIND_NAME: &str = ":1.7";
    const LOGIND_NEW: &str = ":1.8";
    /// The caller's words for the hold.
    const WHO: &str = "rm-who";
    const WHY: &str = "rm reason";

    /// ADR-0197 Amendment A: the call that makes a confined job's scope, laid out as the D-Bus specification says. That systemd takes it
    /// is the job tests' to show (`crates/agora/tests/confined_job_scope.rs`).
    #[test]
    fn a_scopes_call_names_the_process_and_its_cap() {
        let body = logind::scope_body("agora-job-a.scope", 0x0102_0304, Some(1 << 28));
        let mut want = Vec::new();
        want.extend_from_slice(b"\x11\0\0\0agora-job-a.scope\0\0\0");
        want.extend_from_slice(b"\x04\0\0\0fail\0\0\0\0");
        want.extend_from_slice(b"\x58\0\0\0"); // the properties' length, from the first one's start
        want.resize(want.len().div_ceil(8) * 8, 0);
        let at = want.len();
        want.extend_from_slice(b"\x04\0\0\0PIDs\0\x02au\0\0\0\0\x04\0\0\0\x04\x03\x02\x01");
        want.resize(at + (want.len() - at).div_ceil(8) * 8, 0);
        want.extend_from_slice(b"\x09\0\0\0MemoryMax\0\x01t\0\0\0\0\0\0\0\0");
        want.extend_from_slice(&(1u64 << 28).to_le_bytes());
        want.extend_from_slice(b"\x0d\0\0\0MemorySwapMax\0\x01t\0\0\0\0");
        want.extend_from_slice(&0u64.to_le_bytes());
        want.extend_from_slice(&[0; 8]); // no auxiliary units, and the array's own padding
        assert_eq!(body, want);
    }

    fn pipe() -> (OwnedFd, OwnedFd) {
        let mut fds = [0; 2];
        // SAFETY: a valid array of two descriptors.
        assert_eq!(unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) }, 0);
        // SAFETY: both were just opened and are owned here only.
        unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) }
    }

    /// `poll` on the pipe's read end: whether it has reached its end (every write end closed), waiting at most `ms`.
    fn ended(read: &OwnedFd, ms: i32) -> bool {
        let mut p = libc::pollfd {
            fd: read.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid pollfd.
        let n = unsafe { libc::poll(&mut p, 1, ms) };
        n == 1 && (p.revents & libc::POLLHUP) != 0
    }

    /// Sends `bytes` with `fd` beside them (`SCM_RIGHTS`), as the bus sends the lock.
    fn send_with_fd(sock: &UnixStream, bytes: &[u8], fd: &OwnedFd) {
        let mut iov = libc::iovec {
            iov_base: bytes.as_ptr() as *mut _,
            iov_len: bytes.len(),
        };
        let mut control = [0u64; 4];
        // SAFETY: zeroed msghdr, then pointers to live buffers; one descriptor in one SCM_RIGHTS message.
        unsafe {
            let mut msg: libc::msghdr = std::mem::zeroed();
            msg.msg_iov = &mut iov;
            msg.msg_iovlen = 1;
            msg.msg_control = control.as_mut_ptr().cast();
            msg.msg_controllen = libc::CMSG_SPACE(4) as _;
            let c = libc::CMSG_FIRSTHDR(&msg);
            (*c).cmsg_level = libc::SOL_SOCKET;
            (*c).cmsg_type = libc::SCM_RIGHTS;
            (*c).cmsg_len = libc::CMSG_LEN(4) as _;
            std::ptr::write_unaligned(libc::CMSG_DATA(c).cast::<libc::c_int>(), fd.as_raw_fd());
            assert_eq!(
                libc::sendmsg(sock.as_raw_fd(), &msg, 0),
                bytes.len() as isize
            );
        }
    }

    fn strings(values: &[&str]) -> Vec<u8> {
        let mut o = Out(Vec::new());
        for v in values {
            o.string(v);
        }
        o.0
    }

    /// The fake bus: one end of a socket pair that answers the watch's calls.
    struct Bus {
        s: UnixStream,
        buf: Vec<u8>,
    }

    impl Bus {
        fn read_msg(&mut self) -> Option<Message> {
            loop {
                if let Some(n) = logind::message_len(&self.buf).unwrap() {
                    if self.buf.len() >= n {
                        let rest = self.buf.split_off(n);
                        let whole = std::mem::replace(&mut self.buf, rest);
                        return Some(logind::parse(&whole).unwrap());
                    }
                }
                let mut b = [0u8; 1024];
                let n = self.s.read(&mut b).ok()?;
                if n == 0 {
                    return None;
                }
                self.buf.extend_from_slice(&b[..n]);
            }
        }

        fn line(&mut self) -> String {
            let mut l = Vec::new();
            let mut b = [0u8; 1];
            while !l.ends_with(b"\r\n") {
                self.s.read_exact(&mut b).unwrap();
                l.push(b[0]);
            }
            String::from_utf8(l).unwrap()
        }

        fn ret(&mut self, serial: u32, sig: &str, body: &[u8]) {
            let m = logind::message(
                RETURN,
                1000 + serial,
                None,
                None,
                None,
                None,
                Some(serial),
                None,
                sig,
                0,
                body,
            );
            self.s.write_all(&m).unwrap();
        }

        /// Answers one `GetNameOwner` for logind's name with `owner`.
        fn answer_owner_with(&mut self, owner: &str) {
            let m = self.read_msg().unwrap();
            assert_eq!(m.member.as_deref(), Some("GetNameOwner"));
            assert_eq!(m.first_string().as_deref(), Some("org.freedesktop.login1"));
            self.ret(m.serial, "s", &strings(&[owner]));
        }

        fn answer_owner(&mut self) {
            self.answer_owner_with(LOGIND_NAME);
        }

        /// Answers one `Inhibit`, checking it, with `lock` as the descriptor.
        fn answer_inhibit(&mut self, lock: &OwnedFd) {
            let m = self.read_msg().unwrap();
            assert_eq!(m.member.as_deref(), Some("Inhibit"));
            assert_eq!(m.signature, "ssss");
            assert_eq!(
                m.strings(4).unwrap(),
                ["shutdown", WHO, WHY, "delay"],
                "a shutdown delay lock in the caller's words; a sleep is not held back"
            );
            let r = logind::message(
                RETURN,
                2000 + m.serial,
                None,
                None,
                None,
                None,
                Some(m.serial),
                None,
                "h",
                1,
                &0u32.to_le_bytes(),
            );
            send_with_fd(&self.s, &r, lock);
        }

        /// Authentication and `Hello`, as every connection starts.
        fn greet(&mut self) {
            let auth = self.line();
            assert!(auth.starts_with("\0AUTH EXTERNAL "), "{auth:?}");
            self.s.write_all(b"OK 0123456789abcdef\r\n").unwrap();
            assert_eq!(self.line(), "NEGOTIATE_UNIX_FD\r\n");
            self.s.write_all(b"AGREE_UNIX_FD\r\n").unwrap();
            assert_eq!(self.line(), "BEGIN\r\n");
            let hello = self.read_msg().unwrap();
            assert_eq!(hello.member.as_deref(), Some("Hello"));
            self.ret(hello.serial, "s", &strings(&[":1.42"]));
        }

        /// The watch's set-up, up to its first lock.
        fn set_up(&mut self, lock: &OwnedFd) {
            self.greet();
            let add = self.read_msg().unwrap();
            let rule = add.first_string().unwrap();
            assert!(
                rule.contains("sender='org.freedesktop.login1'")
                    && rule.contains("path='/org/freedesktop/login1'"),
                "{rule}"
            );
            assert!(rule.contains("member='PrepareForShutdown'"), "{rule}");
            self.ret(add.serial, "", &[]);
            let add = self.read_msg().unwrap();
            let rule = add.first_string().unwrap();
            assert!(
                rule.contains("sender='org.freedesktop.DBus'")
                    && rule.contains("member='NameOwnerChanged'"),
                "{rule}"
            );
            assert!(rule.contains("arg0='org.freedesktop.login1'"), "{rule}");
            self.ret(add.serial, "", &[]);
            self.answer_owner();
            self.answer_inhibit(lock);
        }

        fn prepare_bytes(on: bool, from: &str) -> Vec<u8> {
            logind::message(
                SIGNAL,
                7,
                None,
                Some("/org/freedesktop/login1"),
                Some("org.freedesktop.login1.Manager"),
                Some("PrepareForShutdown"),
                None,
                Some(from),
                "b",
                0,
                &u32::from(on).to_le_bytes(),
            )
        }

        fn prepare(&mut self, on: bool, from: &str) {
            self.s.write_all(&Self::prepare_bytes(on, from)).unwrap();
        }

        /// The bus says logind's name changed hands.
        fn owner_changed(&mut self, old: &str, new: &str) {
            let m = logind::message(
                SIGNAL,
                8,
                None,
                Some("/org/freedesktop/DBus"),
                Some("org.freedesktop.DBus"),
                Some("NameOwnerChanged"),
                None,
                Some("org.freedesktop.DBus"),
                "sss",
                0,
                &strings(&["org.freedesktop.login1", old, new]),
            );
            self.s.write_all(&m).unwrap();
        }
    }

    fn pair() -> (UnixStream, Bus) {
        let (client, s) = UnixStream::pair().unwrap();
        (client, Bus { s, buf: Vec::new() })
    }

    type Notice = Arc<dyn Fn() + Send + Sync>;

    /// A notice that says it began and then waits for the test's word before it returns.
    fn gated() -> (Notice, mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (entered_tx, entered) = mpsc::channel::<()>();
        let (go, go_rx) = mpsc::channel::<()>();
        let entered_tx = std::sync::Mutex::new(entered_tx);
        let go_rx = std::sync::Mutex::new(go_rx);
        let notice: Notice = Arc::new(move || {
            entered_tx.lock().unwrap().send(()).unwrap();
            let _ = go_rx.lock().unwrap().recv();
        });
        (notice, entered, go)
    }

    /// A notice that only counts.
    fn counted() -> (Notice, Arc<std::sync::atomic::AtomicUsize>) {
        let n = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let c = Arc::clone(&n);
        (
            Arc::new(move || {
                c.fetch_add(1, Ordering::AcqRel);
            }),
            n,
        )
    }

    #[test]
    fn a_message_reads_back_as_written() {
        let m = logind::message(
            1,
            5,
            Some("org.freedesktop.login1"),
            Some("/org/freedesktop/login1"),
            Some("org.freedesktop.login1.Manager"),
            Some("Inhibit"),
            Some(3),
            Some(":1.9"),
            "ss",
            1,
            &strings(&["hello", "two"]),
        );
        assert_eq!(logind::message_len(&m).unwrap(), Some(m.len()));
        assert_eq!(logind::message_len(&m[..15]).unwrap(), None);
        let p = logind::parse(&m).unwrap();
        assert_eq!((p.kind, p.serial, p.reply_serial), (1, 5, Some(3)));
        assert_eq!(p.path.as_deref(), Some("/org/freedesktop/login1"));
        assert_eq!(
            p.interface.as_deref(),
            Some("org.freedesktop.login1.Manager")
        );
        assert_eq!(p.member.as_deref(), Some("Inhibit"));
        assert_eq!(p.sender.as_deref(), Some(":1.9"));
        assert_eq!(p.signature, "ss");
        assert_eq!(p.first_string().as_deref(), Some("hello"));
        assert_eq!(p.strings(2).unwrap(), ["hello", "two"]);
        assert_eq!(p.strings(3), None, "only two");
        assert_eq!(p.first_bool(), None, "not a b");
        let on = logind::message(
            SIGNAL,
            1,
            None,
            None,
            None,
            None,
            None,
            None,
            "b",
            0,
            &1u32.to_le_bytes(),
        );
        assert_eq!(logind::parse(&on).unwrap().first_bool(), Some(true));
        let off = logind::message(
            SIGNAL,
            1,
            None,
            None,
            None,
            None,
            None,
            None,
            "b",
            0,
            &0u32.to_le_bytes(),
        );
        assert_eq!(logind::parse(&off).unwrap().first_bool(), Some(false));
    }

    /// K19 review (2): what comes from the bus is untrusted. Every cut of real messages, and garbage, is refused or read; nothing
    /// panics and nothing reads past what it was given.
    #[test]
    fn cut_or_garbage_frames_are_refused_without_a_panic() {
        let samples = [
            logind::message(
                1,
                5,
                Some("d"),
                Some("/p"),
                Some("i.f"),
                Some("M"),
                Some(3),
                Some(":1.1"),
                "sss",
                1,
                &strings(&["a", "bc", ""]),
            ),
            logind::message(
                SIGNAL,
                7,
                None,
                Some("/p"),
                Some("i.f"),
                Some("M"),
                None,
                Some(":1.7"),
                "b",
                0,
                &1u32.to_le_bytes(),
            ),
        ];
        let read_all = |p: &Message| (p.first_bool(), p.first_string(), p.strings(3));
        for m in &samples {
            for cut in 0..m.len() {
                let part = &m[..cut];
                let _ = logind::message_len(part);
                assert!(
                    logind::parse(part).is_err(),
                    "a cut at {cut} is not a whole message"
                );
            }
            for i in 0..m.len() {
                for v in [0u8, 0x7f, 0xff] {
                    let mut x = m.clone();
                    x[i] = v;
                    let _ = logind::message_len(&x);
                    let _ = logind::parse(&x).map(|p| read_all(&p));
                }
            }
        }
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..2000 {
            let len = 16 + (next() % 200) as usize;
            let mut x: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            x[0] = b'l';
            let _ = logind::message_len(&x);
            let _ = logind::parse(&x).map(|p| read_all(&p));
        }
        let mut m = samples[1].clone();
        m[4..8].copy_from_slice(&(logind::MAX_MESSAGE as u32).to_le_bytes());
        assert!(logind::message_len(&m).is_err(), "too long");
        let mut m = samples[1].clone();
        m[0] = b'x';
        assert!(logind::message_len(&m).is_err(), "not D-Bus");
    }

    #[test]
    fn the_bus_address_names_its_socket() {
        let std_path = std::path::PathBuf::from("/run/dbus/system_bus_socket");
        assert_eq!(super::bus_path_of(None), std_path);
        assert_eq!(
            super::bus_path_of(Some("unix:path=/tmp/bus")),
            std::path::PathBuf::from("/tmp/bus")
        );
        assert_eq!(
            super::bus_path_of(Some("tcp:host=x,port=1;unix:guid=1,path=/run/x")),
            std::path::PathBuf::from("/run/x")
        );
        assert_eq!(super::bus_path_of(Some("unix:abstract=/x")), std_path);
    }

    /// K19: the lock is held until the node has written its state (`on_notice` returned), then let go; a shutdown called off takes it
    /// again. Gated: the notice waits on the test before it returns, so the order is forced, never timed.
    #[test]
    fn the_shutdown_waits_for_the_notice_then_the_lock_goes_and_a_call_off_takes_it_again() {
        let (client, mut bus) = pair();
        let (lock1_r, lock1_w) = pipe();
        let (lock2_r, lock2_w) = pipe();
        let (to_bus, bus_rx) = mpsc::channel::<&'static str>();
        let (bus_done, from_bus) = mpsc::channel::<&'static str>();
        let fake = std::thread::spawn(move || {
            bus.set_up(&lock1_w);
            drop(lock1_w);
            assert_eq!(bus_rx.recv().unwrap(), "announce");
            bus.prepare(true, LOGIND_NAME);
            assert_eq!(bus_rx.recv().unwrap(), "call off");
            bus.prepare(false, LOGIND_NAME);
            bus.answer_inhibit(&lock2_w);
            drop(lock2_w);
            bus_done.send("locked again").unwrap();
            assert_eq!(bus_rx.recv().unwrap(), "end");
        });
        let mut watch = Watch::over(client, WHO, WHY).unwrap();
        assert!(watch.holds_lock());
        let coming = Arc::new(AtomicBool::new(false));
        let (notice, entered, go) = gated();
        let c = Arc::clone(&coming);
        let runner = std::thread::spawn(move || {
            let r = watch.run(&c, &notice, Duration::from_secs(60));
            (r, watch)
        });
        assert!(!ended(&lock1_r, 0), "the lock is held from the start");
        to_bus.send("announce").unwrap();
        entered.recv().unwrap();
        assert!(coming.load(Ordering::Acquire), "set before the notice runs");
        assert!(!ended(&lock1_r, 50), "the lock holds while the node writes");
        go.send(()).unwrap();
        assert!(
            ended(&lock1_r, 5000),
            "the lock goes once the notice returned"
        );
        to_bus.send("call off").unwrap();
        assert_eq!(from_bus.recv().unwrap(), "locked again");
        assert!(
            !ended(&lock2_r, 0),
            "a shutdown called off takes the lock again"
        );
        to_bus.send("end").unwrap();
        fake.join().unwrap();
        let (r, watch) = runner.join().unwrap();
        assert!(r.is_err(), "the bus's end ends the watch");
        assert!(watch.holds_lock());
        drop(watch);
        assert!(ended(&lock2_r, 5000), "the watch's end lets its lock go");
    }

    /// K19 review (1) and (2): a notice that does not return (a slow disk) does not hold the shutdown: the lock goes at the deadline while
    /// the notice still runs. And the bus ending after the announcement, with no call-off, clears the flag.
    #[test]
    fn a_notice_that_does_not_return_lets_the_lock_go_at_its_deadline() {
        let (client, mut bus) = pair();
        let (lock_r, lock_w) = pipe();
        let (to_bus, bus_rx) = mpsc::channel::<&'static str>();
        let fake = std::thread::spawn(move || {
            bus.set_up(&lock_w);
            drop(lock_w);
            assert_eq!(bus_rx.recv().unwrap(), "announce");
            bus.prepare(true, LOGIND_NAME);
            assert_eq!(bus_rx.recv().unwrap(), "end");
        });
        let mut watch = Watch::over(client, WHO, WHY).unwrap();
        let coming = Arc::new(AtomicBool::new(false));
        let (notice, entered, go) = gated();
        let c = Arc::clone(&coming);
        let runner = std::thread::spawn(move || watch.run(&c, &notice, Duration::from_millis(200)));
        to_bus.send("announce").unwrap();
        entered.recv().unwrap();
        // The notice is still blocked (it has not been told to go): the lock goes all the same.
        assert!(ended(&lock_r, 5000), "the lock goes at the deadline");
        assert!(coming.load(Ordering::Acquire));
        to_bus.send("end").unwrap();
        fake.join().unwrap();
        assert!(runner.join().unwrap().is_err());
        assert!(
            !coming.load(Ordering::Acquire),
            "a connection that ends clears the flag"
        );
        go.send(()).unwrap();
    }

    /// K19 review (3): a `PrepareForShutdown` from anyone but the owner of logind's name is not a notice (the owner is asked again
    /// once, as logind may have started again), and the lock stays. Review (5): logind's real notice, arriving while the watch waits
    /// for that answer, is kept, not lost.
    #[test]
    fn a_shutdown_signal_from_another_sender_is_ignored_and_one_that_comes_meanwhile_is_kept() {
        let (client, mut bus) = pair();
        let (lock_r, lock_w) = pipe();
        let (to_bus, bus_rx) = mpsc::channel::<&'static str>();
        let (bus_done, from_bus) = mpsc::channel::<&'static str>();
        let fake = std::thread::spawn(move || {
            bus.set_up(&lock_w);
            drop(lock_w);
            assert_eq!(bus_rx.recv().unwrap(), "forge");
            bus.prepare(true, ":1.99");
            // The watch asks who owns logind's name; logind's own notice comes before the answer.
            let ask = bus.read_msg().unwrap();
            assert_eq!(ask.member.as_deref(), Some("GetNameOwner"));
            bus.prepare(true, LOGIND_NAME);
            bus.ret(ask.serial, "s", &strings(&[LOGIND_NAME]));
            bus_done.send("answered").unwrap();
            assert_eq!(bus_rx.recv().unwrap(), "end");
        });
        let mut watch = Watch::over(client, WHO, WHY).unwrap();
        let coming = Arc::new(AtomicBool::new(false));
        let (notice, count) = counted();
        let c = Arc::clone(&coming);
        let runner = std::thread::spawn(move || {
            let r = watch.run(&c, &notice, Duration::from_secs(60));
            (r, watch)
        });
        to_bus.send("forge").unwrap();
        assert_eq!(from_bus.recv().unwrap(), "answered");
        assert!(
            ended(&lock_r, 5000),
            "logind's own notice, kept while the answer was awaited, let the lock go"
        );
        assert_eq!(
            count.load(Ordering::Acquire),
            1,
            "one notice: the forged one did not count"
        );
        to_bus.send("end").unwrap();
        fake.join().unwrap();
        let (r, _watch) = runner.join().unwrap();
        assert!(r.is_err());
    }

    /// K19 review (4): logind started again (its name changed hands): the old lock goes and one is taken from the new logind, whose
    /// notices count from then on.
    #[test]
    fn a_restarted_logind_gets_a_new_lock() {
        let (client, mut bus) = pair();
        let (lock1_r, lock1_w) = pipe();
        let (lock2_r, lock2_w) = pipe();
        let (to_bus, bus_rx) = mpsc::channel::<&'static str>();
        let (bus_done, from_bus) = mpsc::channel::<&'static str>();
        let fake = std::thread::spawn(move || {
            bus.set_up(&lock1_w);
            drop(lock1_w);
            assert_eq!(bus_rx.recv().unwrap(), "restart");
            bus.owner_changed(LOGIND_NAME, "");
            bus.owner_changed("", LOGIND_NEW);
            bus.answer_inhibit(&lock2_w);
            drop(lock2_w);
            bus_done.send("locked by the new one").unwrap();
            assert_eq!(bus_rx.recv().unwrap(), "announce");
            bus.prepare(true, LOGIND_NEW);
            assert_eq!(bus_rx.recv().unwrap(), "end");
        });
        let mut watch = Watch::over(client, WHO, WHY).unwrap();
        let coming = Arc::new(AtomicBool::new(false));
        let (notice, count) = counted();
        let c = Arc::clone(&coming);
        let runner = std::thread::spawn(move || watch.run(&c, &notice, Duration::from_secs(60)));
        to_bus.send("restart").unwrap();
        assert_eq!(from_bus.recv().unwrap(), "locked by the new one");
        assert!(ended(&lock1_r, 5000), "the old logind's lock is let go");
        assert!(!ended(&lock2_r, 0), "the new one is held");
        to_bus.send("announce").unwrap();
        assert!(ended(&lock2_r, 5000), "the new logind's notice counts");
        assert_eq!(count.load(Ordering::Acquire), 1);
        to_bus.send("end").unwrap();
        fake.join().unwrap();
        assert!(runner.join().unwrap().is_err());
    }

    /// K19 review (6): a descriptor that comes with a message whose `UNIX_FDS` is 0 is closed, never kept for a later message.
    #[test]
    fn a_descriptor_on_a_message_without_one_is_closed() {
        let (client, mut bus) = pair();
        let (lock_r, lock_w) = pipe();
        let (stray_r, stray_w) = pipe();
        let (to_bus, bus_rx) = mpsc::channel::<&'static str>();
        let fake = std::thread::spawn(move || {
            bus.set_up(&lock_w);
            drop(lock_w);
            assert_eq!(bus_rx.recv().unwrap(), "stray");
            // A signal that says it carries no descriptor, sent with one; then a real call-off-free notice to read past it.
            let m = logind::message(
                SIGNAL,
                9,
                None,
                Some("/x"),
                Some("x.y"),
                Some("Z"),
                None,
                Some(":1.5"),
                "",
                0,
                &[],
            );
            send_with_fd(&bus.s, &m, &stray_w);
            drop(stray_w);
            bus.prepare(true, LOGIND_NAME);
            assert_eq!(bus_rx.recv().unwrap(), "end");
        });
        let mut watch = Watch::over(client, WHO, WHY).unwrap();
        let coming = Arc::new(AtomicBool::new(false));
        let (notice, _count) = counted();
        let c = Arc::clone(&coming);
        let runner = std::thread::spawn(move || watch.run(&c, &notice, Duration::from_secs(60)));
        to_bus.send("stray").unwrap();
        assert!(ended(&lock_r, 5000), "the notice after it was read");
        assert!(ended(&stray_r, 5000), "the stray descriptor was closed");
        to_bus.send("end").unwrap();
        fake.join().unwrap();
        assert!(runner.join().unwrap().is_err());
    }

    /// logind refusing the lock (its policy) is an error for the caller, not a watch that holds nothing.
    #[test]
    fn a_refused_lock_is_an_error() {
        let (client, mut bus) = pair();
        let fake = std::thread::spawn(move || {
            bus.line();
            bus.s.write_all(b"OK 0123\r\n").unwrap();
            bus.line();
            bus.s.write_all(b"AGREE_UNIX_FD\r\n").unwrap();
            bus.line();
            for _ in 0..3 {
                let m = bus.read_msg().unwrap();
                bus.ret(m.serial, "", &[]);
            }
            bus.answer_owner();
            let m = bus.read_msg().unwrap();
            assert_eq!(m.member.as_deref(), Some("Inhibit"));
            let e = error_reply(m.serial, "org.freedesktop.DBus.Error.AccessDenied");
            bus.s.write_all(&e).unwrap();
        });
        let e = Watch::over(client, WHO, WHY).err().expect("refused");
        assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied);
        fake.join().unwrap();
    }

    /// K19 (`agora doctor`): the probe says yes when logind's name has an owner, no on the bus's `NameHasNoOwner`, and gives up on a
    /// bus that does not answer within its wait instead of holding the doctor up.
    #[test]
    fn the_doctor_probe_says_whether_logind_is_on_the_bus_and_gives_up_on_a_silent_one() {
        for (owner, expected) in [(Some(":1.7"), true), (None, false)] {
            let (client, mut bus) = pair();
            let fake = std::thread::spawn(move || {
                bus.greet();
                let m = bus.read_msg().unwrap();
                assert_eq!(m.member.as_deref(), Some("GetNameOwner"));
                assert_eq!(m.first_string().as_deref(), Some("org.freedesktop.login1"));
                match owner {
                    Some(owner) => bus.ret(m.serial, "s", &strings(&[owner])),
                    None => bus
                        .s
                        .write_all(&error_reply(
                            m.serial,
                            "org.freedesktop.DBus.Error.NameHasNoOwner",
                        ))
                        .unwrap(),
                }
            });
            assert_eq!(
                logind::present_over(client, Duration::from_secs(5)).unwrap(),
                expected,
                "{owner:?}"
            );
            fake.join().unwrap();
        }
        // Another error is not a no: the probe does not know.
        let (client, mut bus) = pair();
        let fake = std::thread::spawn(move || {
            bus.greet();
            let m = bus.read_msg().unwrap();
            bus.s
                .write_all(&error_reply(
                    m.serial,
                    "org.freedesktop.DBus.Error.AccessDenied",
                ))
                .unwrap();
        });
        assert!(logind::present_over(client, Duration::from_secs(5)).is_err());
        fake.join().unwrap();
        // A bus that never answers: given up after the wait.
        let (client, _silent) = pair();
        let started = std::time::Instant::now();
        assert!(logind::present_over(client, Duration::from_millis(200)).is_err());
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
    }

    /// An error reply with its name (field 4) and reply serial (field 5), no body.
    fn error_reply(serial: u32, name: &str) -> Vec<u8> {
        let mut f = Out(vec![0; 16]);
        f.0.extend_from_slice(&[4, 1, b's', 0]);
        f.string(name);
        while !f.0.len().is_multiple_of(8) {
            f.0.push(0);
        }
        f.0.extend_from_slice(&[5, 1, b'u', 0]);
        f.0.extend_from_slice(&serial.to_le_bytes());
        let fields_len = (f.0.len() - 16) as u32;
        let mut m = f.0;
        m[0] = b'l';
        m[1] = ERROR;
        m[3] = 1;
        m[8..12].copy_from_slice(&77u32.to_le_bytes());
        m[12..16].copy_from_slice(&fields_len.to_le_bytes());
        while !m.len().is_multiple_of(8) {
            m.push(0);
        }
        m
    }
}

// ---- ADR-0151: a user and mount namespace of its own for each confined agent ----

/// What a confined child does, before Landlock, to get a `/dev/shm` of its own and, when it may make terminals, a terminal space of
/// its own (a `devpts` instance with its own `ptmx`). Made before the fork, so the child only makes system calls on what it holds.
pub(crate) struct NamespacePlan {
    /// `<uid> <uid> 1`: the agent's own id maps to itself, never to 0, so it is no one more inside and `execve` drops the
    /// namespace's capabilities (no setuid or file-capability program gains anything).
    uid_map: Vec<u8>,
    gid_map: Vec<u8>,
    /// The tmpfs's options: `mode=1777,size=<bytes>`.
    shm_options: std::ffi::CString,
    terminals: bool,
}

impl NamespacePlan {
    /// Whether the agent gets a terminal space of its own (it may make terminals: a grant reaching `/dev/pts`).
    pub(crate) fn terminals(&self) -> bool {
        self.terminals
    }

    /// ADR-0160: the plan's bytes, for the start step, which makes none of its own.
    pub(crate) fn parts(&self) -> crate::linuxstep::NamespaceParts {
        crate::linuxstep::NamespaceParts {
            uid_map: self.uid_map.clone(),
            gid_map: self.gid_map.clone(),
            shm_options: self.shm_options.as_bytes().to_vec(),
            terminals: self.terminals,
        }
    }

    /// The plan the node made, back from [`Self::parts`]. `None` for options with a NUL (a decoded plan has none).
    pub(crate) fn from_parts(parts: crate::linuxstep::NamespaceParts) -> Option<Self> {
        Some(Self {
            uid_map: parts.uid_map,
            gid_map: parts.gid_map,
            shm_options: std::ffi::CString::new(parts.shm_options).ok()?,
            terminals: parts.terminals,
        })
    }

    pub(crate) fn new(terminals: bool) -> Self {
        // SAFETY: getuid and getgid cannot fail.
        let (uid, gid) = unsafe { (libc::getuid(), libc::getgid()) };
        Self {
            uid_map: format!("{uid} {uid} 1\n").into_bytes(),
            gid_map: format!("{gid} {gid} 1\n").into_bytes(),
            // Digits and plain characters only, so it holds no NUL.
            shm_options: std::ffi::CString::new(format!("mode=1777,size={}", shm_size()))
                .unwrap_or_default(),
            terminals,
        }
    }
}

/// The private `/dev/shm`'s size: a quarter of the machine's memory, at most 1 GiB (256 MiB when the system does not say).
fn shm_size() -> u64 {
    const GIB: u64 = 1 << 30;
    // SAFETY: sysinfo fills the struct it is given and touches nothing else.
    let mut info: libc::sysinfo = unsafe { std::mem::zeroed() };
    if unsafe { libc::sysinfo(&mut info) } != 0 {
        return GIB / 4;
    }
    // `c_ulong` is `u64` here but `u32` on 32-bit targets.
    #[allow(clippy::useless_conversion)]
    let total = u64::from(info.totalram).saturating_mul(u64::from(info.mem_unit).max(1));
    (total / 4).clamp(16 << 20, GIB)
}

/// Where an agent's own terminal space (its `devpts` instance) is mounted: on `/dev/pts`, so the kernel finds it from `/dev/ptmx`
/// (t-4050: with the instance elsewhere and `/dev/ptmx` bound to its `ptmx`, `TIOCGPTPEER` answered `ENODEV`, because the kernel
/// walks a single-file bind up to `/dev` and looks for `pts` there). The agent's own terminal is made in it ([`make_own_terminal`]),
/// so it keeps its name (F2423).
const PRIVATE_PTS: &std::ffi::CStr = c"/dev/pts";
const PTMX: &std::ffi::CStr = c"/dev/ptmx";

/// The steps of [`enter_namespaces`], in order; the probe reports the one that failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NamespaceStep {
    Unshare,
    Setgroups,
    UidMap,
    GidMap,
    Private,
    Shm,
    Devpts,
    Ptmx,
}

const NAMESPACE_STEPS: [NamespaceStep; 8] = [
    NamespaceStep::Unshare,
    NamespaceStep::Setgroups,
    NamespaceStep::UidMap,
    NamespaceStep::GidMap,
    NamespaceStep::Private,
    NamespaceStep::Shm,
    NamespaceStep::Devpts,
    NamespaceStep::Ptmx,
];

/// Enters a user and a mount namespace of its own and mounts what `plan` says: the agent's own ids mapped to themselves, every mount
/// made private (nothing mounted here reaches the user's namespace), a tmpfs on `/dev/shm`, and with `terminals` a `devpts` instance
/// on [`PRIVATE_PTS`], which `/dev/ptmx` then opens. Only async-signal-safe system calls on values made before the fork, so it may
/// run between fork and exec; it must run before Landlock, which then refuses the agent any mount of its own.
pub(crate) fn enter_namespaces(plan: &NamespacePlan) -> Result<(), (NamespaceStep, i32)> {
    fn errno() -> i32 {
        // SAFETY: errno is thread-local and always readable.
        unsafe { *libc::__errno_location() }
    }
    let null = std::ptr::null::<libc::c_char>();
    // SAFETY: every pointer is a NUL-terminated constant or a CString of `plan`, alive for the call.
    unsafe {
        if libc::unshare(libc::CLONE_NEWUSER | libc::CLONE_NEWNS) != 0 {
            return Err((NamespaceStep::Unshare, errno()));
        }
        for (step, path, bytes) in [
            (
                NamespaceStep::Setgroups,
                c"/proc/self/setgroups",
                b"deny".as_slice(),
            ),
            (NamespaceStep::UidMap, c"/proc/self/uid_map", &plan.uid_map),
            (NamespaceStep::GidMap, c"/proc/self/gid_map", &plan.gid_map),
        ] {
            if !write_whole(path, bytes) {
                return Err((step, errno()));
            }
        }
        if libc::mount(
            null,
            c"/".as_ptr(),
            null,
            libc::MS_REC | libc::MS_PRIVATE,
            std::ptr::null(),
        ) != 0
        {
            return Err((NamespaceStep::Private, errno()));
        }
        if libc::mount(
            c"tmpfs".as_ptr(),
            c"/dev/shm".as_ptr(),
            c"tmpfs".as_ptr(),
            libc::MS_NOSUID | libc::MS_NODEV,
            plan.shm_options.as_ptr().cast(),
        ) != 0
        {
            return Err((NamespaceStep::Shm, errno()));
        }
        if plan.terminals {
            // t-4050: on /dev/pts itself, where the kernel looks for the instance of a master opened by `/dev/ptmx`. The agent's
            // own terminal, a pty of the machine's devpts, has no name here: it is replaced by one of this instance
            // ([`make_own_terminal`], F2423). At most 64 terminals, so one agent cannot use up the machine's (`kernel.pty.max`
            // counts every instance).
            if libc::mount(
                c"devpts".as_ptr(),
                PRIVATE_PTS.as_ptr(),
                c"devpts".as_ptr(),
                libc::MS_NOSUID | libc::MS_NOEXEC,
                c"newinstance,ptmxmode=0666,mode=0620,max=64"
                    .as_ptr()
                    .cast(),
            ) != 0
            {
                return Err((NamespaceStep::Devpts, errno()));
            }
        }
    }
    Ok(())
}

/// The byte that carries the master of an agent's own terminal back to the node ([`make_own_terminal`]), its descriptor attached.
pub(crate) const OWN_TERMINAL: u8 = 0x7e;
/// The byte that says no terminal space was entered (a refused `unshare`): the node's own pair stays the agent's terminal. Sent with
/// no descriptor; the node never takes silence for it (t-4050, agora-ac's D1).
pub(crate) const NODE_PAIR: u8 = 0x7d;

/// Which terminal a start with a terminal space of its own ended up on, as its child said ([`OWN_TERMINAL`] or [`NODE_PAIR`]).
#[derive(Debug)]
pub(crate) enum StartTerminal {
    /// No terminal space was entered: the node's own pair.
    NodePair,
    /// The master of the agent's own terminal, made in its terminal space.
    Own(std::os::fd::OwnedFd),
}

/// Reads what the child said about its terminal: exactly [`NODE_PAIR`] with no descriptor, or exactly [`OWN_TERMINAL`] with one
/// descriptor that is a pty's master. Anything else (another byte, no or more descriptors, a descriptor that is no master) is refused,
/// and every descriptor that came is closed.
pub(crate) fn start_terminal(
    byte: u8,
    mut fds: Vec<std::os::fd::OwnedFd>,
) -> io::Result<StartTerminal> {
    use std::os::fd::AsRawFd;
    let refused = || io::Error::from(io::ErrorKind::InvalidData);
    match (byte, fds.len()) {
        (NODE_PAIR, 0) => Ok(StartTerminal::NodePair),
        (OWN_TERMINAL, 1) => {
            let fd = fds.pop().ok_or_else(refused)?;
            let mut n: libc::c_uint = 0;
            // SAFETY: an ioctl on a descriptor this function owns, with a pointer to a live integer: only a pty's master answers it.
            if unsafe { libc::ioctl(fd.as_raw_fd(), libc::TIOCGPTN as _, &mut n) } != 0 {
                return Err(refused());
            }
            Ok(StartTerminal::Own(fd))
        }
        _ => Err(refused()),
    }
}

/// A new terminal of the private instance, opened through `/dev/ptmx`: its master (close-on-exec) and its slave taken from that
/// master (`TIOCGPTPEER`, without close-on-exec: it becomes the agent's 0, 1 and 2). Async-signal-safe.
fn open_private_pair() -> io::Result<(libc::c_int, libc::c_int)> {
    // SAFETY: plain calls on a NUL-terminated constant and on the master opened here, which is closed on every failure.
    unsafe {
        let m = libc::open(
            PTMX.as_ptr(),
            libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC,
        );
        if m < 0 {
            return Err(io::Error::last_os_error());
        }
        let unlock: libc::c_int = 0;
        let s = if libc::ioctl(m, libc::TIOCSPTLCK as _, &unlock) == 0 {
            libc::ioctl(m, libc::TIOCGPTPEER as _, libc::O_RDWR | libc::O_NOCTTY)
        } else {
            -1
        };
        if s < 0 {
            let e = io::Error::last_os_error();
            libc::close(m);
            return Err(e);
        }
        Ok((m, s))
    }
}

/// t-4050: makes the agent's own terminal in its private `devpts` (mounted by [`enter_namespaces`] with `terminals`), so it has a
/// name there (`tty`, `ttyname`; F2423): a new pair of the size of the terminal on descriptor 0 (the one the node made), its slave on
/// 0, 1 and 2, and its master sent to the node on `back` (one [`OWN_TERMINAL`] byte, the master attached). The node's own pair then
/// serves nothing and is closed by the node. Only async-signal-safe calls, after the namespaces and before `setsid`.
///
/// # Safety
/// Only in a process about to `exec`, whose descriptor 0 is its terminal; `back` is an open unix socket.
pub(crate) unsafe fn make_own_terminal(back: libc::c_int) -> io::Result<()> {
    use crate::unix::cvt;
    // SAFETY: the caller's contract; every call takes descriptors this function holds or a live local.
    unsafe {
        let mut ws: libc::winsize = std::mem::zeroed();
        let sized = libc::ioctl(0, libc::TIOCGWINSZ as _, &mut ws) == 0;
        let (m, s) = open_private_pair()?;
        let result = (|| {
            if sized {
                cvt(libc::ioctl(m, libc::TIOCSWINSZ as _, &ws))?;
            }
            for fd in 0..3 {
                cvt(libc::dup2(s, fd))?;
            }
            send_descriptor(back, OWN_TERMINAL, m)
        })();
        if s > 2 {
            libc::close(s);
        }
        libc::close(m);
        result
    }
}

/// Tells the node, on `back`, that no terminal space was entered ([`NODE_PAIR`]). Async-signal-safe.
pub(crate) fn say_node_pair(back: libc::c_int) -> io::Result<()> {
    // SAFETY: send of one byte from a live value on a descriptor the caller holds.
    if unsafe { libc::send(back, [NODE_PAIR].as_ptr().cast(), 1, libc::MSG_NOSIGNAL) } != 1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Sends `byte` on the unix socket `socket` with `fd` attached (`SCM_RIGHTS`). Async-signal-safe: no allocation.
fn send_descriptor(socket: libc::c_int, byte: u8, fd: libc::c_int) -> io::Result<()> {
    let mut control = [0u64; 4];
    let data = [byte];
    // SAFETY: the header, the byte and the control buffer live for the call; CMSG_* compute within the buffer, which is larger than
    // CMSG_SPACE of one descriptor.
    unsafe {
        let mut iov = libc::iovec {
            iov_base: data.as_ptr() as *mut libc::c_void,
            iov_len: 1,
        };
        let mut header: libc::msghdr = std::mem::zeroed();
        header.msg_iov = &mut iov;
        header.msg_iovlen = 1;
        header.msg_control = control.as_mut_ptr().cast();
        header.msg_controllen = libc::CMSG_SPACE(std::mem::size_of::<libc::c_int>() as u32) as _;
        let cmsg = libc::CMSG_FIRSTHDR(&header);
        (*cmsg).cmsg_level = libc::SOL_SOCKET;
        (*cmsg).cmsg_type = libc::SCM_RIGHTS;
        (*cmsg).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<libc::c_int>() as u32) as _;
        std::ptr::write_unaligned(libc::CMSG_DATA(cmsg).cast::<libc::c_int>(), fd);
        if libc::sendmsg(socket, &header, libc::MSG_NOSIGNAL) != 1 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// One `recvmsg` on `socket` with `flags`: how many bytes it put in `buf`, and the descriptors that came with them (close-on-exec,
/// owned). 0 bytes: the other end closed.
pub(crate) fn receive_some(
    socket: libc::c_int,
    buf: &mut [u8],
    flags: libc::c_int,
) -> io::Result<(usize, Vec<std::os::fd::OwnedFd>)> {
    use std::os::fd::{FromRawFd, OwnedFd};
    let mut control = [0u64; 8];
    let mut fds = Vec::new();
    // SAFETY: the header, `buf` and the control buffer live for the call; the descriptors read back are fresh ones the kernel gave
    // this process, never past the control buffer.
    unsafe {
        let mut iov = libc::iovec {
            iov_base: buf.as_mut_ptr().cast(),
            iov_len: buf.len(),
        };
        let mut header: libc::msghdr = std::mem::zeroed();
        header.msg_iov = &mut iov;
        header.msg_iovlen = 1;
        header.msg_control = control.as_mut_ptr().cast();
        header.msg_controllen = std::mem::size_of_val(&control) as _;
        let n = loop {
            let n = libc::recvmsg(socket, &mut header, flags | libc::MSG_CMSG_CLOEXEC);
            if n < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            break n;
        };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut cmsg = libc::CMSG_FIRSTHDR(&header);
        while !cmsg.is_null() {
            if (*cmsg).cmsg_level == libc::SOL_SOCKET && (*cmsg).cmsg_type == libc::SCM_RIGHTS {
                let data = libc::CMSG_DATA(cmsg) as *const libc::c_int;
                let end = (control.as_ptr() as usize + std::mem::size_of_val(&control))
                    .min(cmsg as usize + (*cmsg).cmsg_len as usize);
                let len = end.saturating_sub(data as usize);
                for i in 0..len / std::mem::size_of::<libc::c_int>() {
                    fds.push(OwnedFd::from_raw_fd(std::ptr::read_unaligned(data.add(i))));
                }
            }
            cmsg = libc::CMSG_NXTHDR(&header, cmsg);
        }
        // Descriptors were cut off: refused, and those that came are closed (dropped).
        if header.msg_flags & libc::MSG_CTRUNC != 0 {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        Ok((usize::try_from(n).unwrap_or(0), fds))
    }
}

/// What the child of a fork-path start with a terminal space of its own said on `socket` before its `exec` (exactly one byte, see
/// [`start_terminal`]): read without waiting, once the start returned (the `exec` succeeded, so the message is there and the child's
/// end, close-on-exec, is closed). One read: nothing, more than one byte or anything refused is a failed start (D1, D3).
pub(crate) fn take_start_terminal(socket: libc::c_int) -> io::Result<StartTerminal> {
    let mut buf = [0u8; 2];
    match receive_some(socket, &mut buf, libc::MSG_DONTWAIT)? {
        (1, fds) => start_terminal(buf[0], fds),
        _ => Err(io::Error::from(io::ErrorKind::InvalidData)),
    }
}

/// Writes `bytes` to `path` in one write (a `/proc` map file takes its whole content at once). Async-signal-safe; the error is left
/// in errno.
///
/// # Safety
/// `path` is NUL-terminated (a `CStr`).
unsafe fn write_whole(path: &std::ffi::CStr, bytes: &[u8]) -> bool {
    // SAFETY: plain system calls on a NUL-terminated path and a live buffer; errno is kept across the close.
    unsafe {
        let fd = libc::open(path.as_ptr(), libc::O_WRONLY | libc::O_CLOEXEC);
        if fd < 0 {
            return false;
        }
        let n = libc::write(fd, bytes.as_ptr().cast(), bytes.len());
        let saved = *libc::__errno_location();
        libc::close(fd);
        *libc::__errno_location() = saved;
        usize::try_from(n).is_ok_and(|n| n == bytes.len())
    }
}

/// A probe child's exit code for a failed step: 1 + the step's place × 30 + errno (at most 29), so 0 stays "every step worked".
fn step_code(step: NamespaceStep, errno: i32) -> i32 {
    let place = NAMESPACE_STEPS.iter().position(|s| *s == step).unwrap_or(0);
    1 + i32::try_from(place).unwrap_or(0) * 30 + errno.clamp(0, 29)
}

/// [`step_code`] read back: `None` for 0 (every step worked), the step and errno otherwise.
fn code_step(code: i32) -> Option<(NamespaceStep, i32)> {
    let c = usize::try_from(code.checked_sub(1)?).ok()?;
    let step = *NAMESPACE_STEPS.get(c / 30)?;
    Some((step, i32::try_from(c % 30).unwrap_or(0)))
}

/// What the kernel's settings say about unprivileged user namespaces (absent where the kernel has no such setting).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct UsernsSettings {
    /// `kernel.apparmor_restrict_unprivileged_userns` (Ubuntu 24.04 and later: 1).
    pub(crate) apparmor_restrict: Option<u64>,
    /// `kernel.unprivileged_userns_clone` (Debian's older switch).
    pub(crate) unprivileged_clone: Option<u64>,
    /// `user.max_user_namespaces`.
    pub(crate) max_user_namespaces: Option<u64>,
}

impl UsernsSettings {
    fn read() -> Self {
        let read = |p: &str| {
            fs::read_to_string(p)
                .ok()
                .and_then(|s| s.trim().parse().ok())
        };
        Self {
            apparmor_restrict: read("/proc/sys/kernel/apparmor_restrict_unprivileged_userns"),
            unprivileged_clone: read("/proc/sys/kernel/unprivileged_userns_clone"),
            max_user_namespaces: read("/proc/sys/user/max_user_namespaces"),
        }
    }
}

/// Why the probe's step failed, from the step, its errno and the kernel's settings. Ubuntu's restriction lets `unshare` succeed and
/// refuses what follows (the map, then every mount) with `EPERM`; Debian's switch and a zero namespace limit refuse `unshare` itself.
pub(crate) fn classify_namespaces(
    failed: Option<(NamespaceStep, i32)>,
    s: UsernsSettings,
) -> crate::NamespaceSupport {
    use crate::NamespaceSupport as N;
    let Some((step, errno)) = failed else {
        return N::Yes;
    };
    if s.max_user_namespaces == Some(0) || (step == NamespaceStep::Unshare && errno == libc::ENOSPC)
    {
        return N::MaxUserNamespaces;
    }
    if s.unprivileged_clone == Some(0) {
        return N::UsernsDisabled;
    }
    if s.apparmor_restrict == Some(1) {
        return N::UsernsRestricted;
    }
    match step {
        NamespaceStep::Private
        | NamespaceStep::Shm
        | NamespaceStep::Devpts
        | NamespaceStep::Ptmx => N::MountRefused,
        _ => N::Unavailable,
    }
}

/// [`crate::probe_agent_namespaces`] on Linux: a child forked for the purpose enters namespaces as a confined agent would (both mounts
/// and the terminal space, with a terminal made in it) and ends saying which step failed, if any; the calling process never enters
/// one.
pub(crate) fn probe_agent_namespaces() -> crate::NamespaceSupport {
    let plan = NamespacePlan::new(true);
    // SAFETY: the child only makes async-signal-safe system calls on `plan`, made before the fork, and ends with `_exit`.
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        return crate::NamespaceSupport::Unavailable;
    }
    if pid == 0 {
        // t-4050: and a terminal made there, as each such agent's own terminal is: a kernel where `/dev/ptmx` does not reach the
        // private instance must not start agents that then have no terminal.
        let code = match enter_namespaces(&plan) {
            Ok(()) => match open_private_pair() {
                Ok(_) => 0,
                Err(e) => step_code(NamespaceStep::Ptmx, e.raw_os_error().unwrap_or(0)),
            },
            Err((step, errno)) => step_code(step, errno),
        };
        // SAFETY: ends the forked child at once, running nothing of the parent's.
        unsafe { libc::_exit(code) }
    }
    let mut status = 0;
    loop {
        // SAFETY: waits for the child this call forked.
        let r = unsafe { libc::waitpid(pid, &mut status, 0) };
        if r == pid {
            break;
        }
        if r < 0 && io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
            return crate::NamespaceSupport::Unavailable;
        }
    }
    if !libc::WIFEXITED(status) {
        return crate::NamespaceSupport::Unavailable;
    }
    let code = libc::WEXITSTATUS(status);
    classify_namespaces(code_step(code), UsernsSettings::read())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod namespace_tests {
    use super::*;
    use crate::NamespaceSupport as N;

    /// A pty master (its slave dropped) and a pipe's end, for the intake tests.
    fn a_master() -> std::os::fd::OwnedFd {
        let ws = libc::winsize {
            ws_row: 24,
            ws_col: 80,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        open_pty(&ws).unwrap().expect("TIOCGPTPEER").0
    }

    fn a_pipe_end() -> std::os::fd::OwnedFd {
        std::io::pipe().unwrap().0.into()
    }

    /// Sends `bytes` with `fds` attached, as many as asked (more than the node's control buffer holds, to cut them off).
    fn send_with(socket: &std::os::fd::OwnedFd, bytes: &[u8], fds: &[libc::c_int]) {
        use std::os::fd::AsRawFd;
        let mut control = vec![0u64; 64];
        // SAFETY: the header, bytes and control buffer live for the call; the buffer holds CMSG_SPACE of up to 100 descriptors.
        unsafe {
            let mut iov = libc::iovec {
                iov_base: bytes.as_ptr() as *mut libc::c_void,
                iov_len: bytes.len(),
            };
            let mut header: libc::msghdr = std::mem::zeroed();
            header.msg_iov = &mut iov;
            header.msg_iovlen = 1;
            if !fds.is_empty() {
                let len = std::mem::size_of_val(fds) as u32;
                header.msg_control = control.as_mut_ptr().cast();
                header.msg_controllen = libc::CMSG_SPACE(len) as _;
                let cmsg = libc::CMSG_FIRSTHDR(&header);
                (*cmsg).cmsg_level = libc::SOL_SOCKET;
                (*cmsg).cmsg_type = libc::SCM_RIGHTS;
                (*cmsg).cmsg_len = libc::CMSG_LEN(len) as _;
                std::ptr::copy_nonoverlapping(
                    fds.as_ptr(),
                    libc::CMSG_DATA(cmsg).cast::<libc::c_int>(),
                    fds.len(),
                );
            }
            assert_eq!(
                libc::sendmsg(socket.as_raw_fd(), &header, 0),
                bytes.len() as isize
            );
        }
    }

    /// t-4050 (agora-ac's D3): the node takes exactly "the node's pair" with no descriptor, or exactly "its own terminal" with one
    /// descriptor that is a pty's master; anything else is refused.
    #[test]
    fn the_node_takes_only_a_well_formed_word_about_the_agents_terminal() {
        assert!(matches!(
            start_terminal(NODE_PAIR, vec![]),
            Ok(StartTerminal::NodePair)
        ));
        assert!(matches!(
            start_terminal(OWN_TERMINAL, vec![a_master()]),
            Ok(StartTerminal::Own(_))
        ));
        for (byte, fds, what) in [
            (OWN_TERMINAL, vec![], "own terminal, no descriptor"),
            (
                OWN_TERMINAL,
                vec![a_master(), a_master()],
                "own terminal, two descriptors",
            ),
            (OWN_TERMINAL, vec![a_pipe_end()], "own terminal, not a pty"),
            (NODE_PAIR, vec![a_master()], "node's pair with a descriptor"),
            (0, vec![], "another byte"),
            (0, vec![a_master()], "another byte with a master"),
        ] {
            assert!(start_terminal(byte, fds).is_err(), "{what} was taken");
        }
    }

    /// t-4050 (D1, D3): on the fork path the node reads one message without waiting: a master sent the way a child sends it is
    /// taken; silence, two bytes, and cut-off descriptors are failed starts.
    #[test]
    fn the_fork_path_intake_reads_one_message_and_fails_closed() {
        use std::os::fd::AsRawFd;
        let (ours, theirs) = crate::linuxstep::socket_pair().unwrap();
        let master = a_master();
        send_descriptor(theirs.as_raw_fd(), OWN_TERMINAL, master.as_raw_fd()).unwrap();
        assert!(matches!(
            take_start_terminal(ours.as_raw_fd()),
            Ok(StartTerminal::Own(_))
        ));

        let (ours, theirs) = crate::linuxstep::socket_pair().unwrap();
        say_node_pair(theirs.as_raw_fd()).unwrap();
        assert!(matches!(
            take_start_terminal(ours.as_raw_fd()),
            Ok(StartTerminal::NodePair)
        ));

        let (ours, _theirs) = crate::linuxstep::socket_pair().unwrap();
        assert!(take_start_terminal(ours.as_raw_fd()).is_err(), "silence");

        let (ours, theirs) = crate::linuxstep::socket_pair().unwrap();
        drop(theirs);
        assert!(
            take_start_terminal(ours.as_raw_fd()).is_err(),
            "closed with nothing said"
        );

        let (ours, theirs) = crate::linuxstep::socket_pair().unwrap();
        send_with(&theirs, &[NODE_PAIR, NODE_PAIR], &[]);
        assert!(take_start_terminal(ours.as_raw_fd()).is_err(), "two bytes");

        let (ours, theirs) = crate::linuxstep::socket_pair().unwrap();
        let many: Vec<_> = (0..40).map(|_| a_pipe_end()).collect();
        let raw: Vec<_> = many.iter().map(|f| f.as_raw_fd()).collect();
        send_with(&theirs, &[OWN_TERMINAL], &raw);
        assert!(
            take_start_terminal(ours.as_raw_fd()).is_err(),
            "descriptors cut off"
        );
    }

    /// The agent's own ids map to themselves, never to 0; the tmpfs is world-writable with the sticky bit and a bounded size.
    #[test]
    fn the_plan_maps_the_agents_own_ids_to_themselves() {
        // SAFETY: getuid and getgid cannot fail.
        let (uid, gid) = unsafe { (libc::getuid(), libc::getgid()) };
        let plan = NamespacePlan::new(false);
        assert_eq!(plan.uid_map, format!("{uid} {uid} 1\n").into_bytes());
        assert_eq!(plan.gid_map, format!("{gid} {gid} 1\n").into_bytes());
        let opts = plan.shm_options.to_str().unwrap();
        let size: u64 = opts
            .strip_prefix("mode=1777,size=")
            .unwrap()
            .parse()
            .unwrap();
        assert!((16 << 20..=1 << 30).contains(&size), "{size}");
        assert!(!plan.terminals);
    }

    /// Every step and errno survive the probe child's exit code, and 0 says every step worked.
    #[test]
    fn a_failed_step_survives_the_exit_code() {
        assert_eq!(code_step(0), None);
        for step in NAMESPACE_STEPS {
            for errno in [0, libc::EPERM, libc::EACCES, libc::EINVAL, libc::ENOSPC, 99] {
                let code = step_code(step, errno);
                assert!((1..=255).contains(&code), "{step:?} {errno}");
                assert_eq!(
                    code_step(code),
                    Some((step, errno.min(29))),
                    "{step:?} {errno}"
                );
            }
        }
    }

    /// Why a probe failed, by step, errno and the kernel's settings.
    #[test]
    fn a_failed_probe_says_why() {
        let ubuntu = UsernsSettings {
            apparmor_restrict: Some(1),
            unprivileged_clone: Some(1),
            max_user_namespaces: Some(100_000),
        };
        let open = UsernsSettings {
            apparmor_restrict: None,
            unprivileged_clone: None,
            max_user_namespaces: Some(100_000),
        };
        assert_eq!(classify_namespaces(None, ubuntu), N::Yes);
        assert_eq!(
            classify_namespaces(Some((NamespaceStep::UidMap, libc::EPERM)), ubuntu),
            N::UsernsRestricted
        );
        assert_eq!(
            classify_namespaces(Some((NamespaceStep::Shm, libc::EPERM)), ubuntu),
            N::UsernsRestricted
        );
        assert_eq!(
            classify_namespaces(
                Some((NamespaceStep::Unshare, libc::EPERM)),
                UsernsSettings {
                    unprivileged_clone: Some(0),
                    ..open
                }
            ),
            N::UsernsDisabled
        );
        assert_eq!(
            classify_namespaces(
                Some((NamespaceStep::Unshare, libc::ENOSPC)),
                UsernsSettings {
                    max_user_namespaces: Some(0),
                    ..open
                }
            ),
            N::MaxUserNamespaces
        );
        assert_eq!(
            classify_namespaces(Some((NamespaceStep::Unshare, libc::ENOSPC)), open),
            N::MaxUserNamespaces
        );
        assert_eq!(
            classify_namespaces(Some((NamespaceStep::Devpts, libc::EPERM)), open),
            N::MountRefused
        );
        assert_eq!(
            classify_namespaces(Some((NamespaceStep::Unshare, libc::EINVAL)), open),
            N::Unavailable
        );
    }

    /// Where the probe says yes: a child that entered the namespaces sees an empty `/dev/shm` of its own, and what it makes there
    /// never reaches the machine's; with `terminals` it has a `devpts` of its own on `/dev/pts` holding only its `ptmx`, and
    /// `/dev/ptmx` makes terminals there. Skipped, saying why, where the probe says no.
    #[test]
    fn a_child_in_its_namespaces_has_a_dev_shm_and_terminals_of_its_own() {
        use std::os::unix::process::CommandExt;
        let answer = probe_agent_namespaces();
        if answer != N::Yes {
            eprintln!(
                "skipped: no namespaces for confined agents here ({})",
                answer.code()
            );
            return;
        }
        let name = format!("agora-ns-test-{}", std::process::id());
        let plan = NamespacePlan::new(true);
        let mut cmd = std::process::Command::new("/bin/sh");
        cmd.args([
            "-c",
            // Its own /dev/shm starts empty, and its /dev/pts is its own devpts, holding only its `ptmx` (the machine's lists every
            // open terminal).
            "test -z \"$(ls -A /dev/shm)\" && test \"$(ls /dev/pts)\" = ptmx && touch /dev/shm/$1 && test -e /dev/shm/$1",
            "sh",
            &name,
        ]);
        // SAFETY: the closure only makes async-signal-safe system calls on `plan`, made before the fork.
        unsafe {
            cmd.pre_exec(move || {
                enter_namespaces(&plan)
                    .map_err(|(_, errno)| io::Error::from_raw_os_error(errno))?;
                // t-4050: `/dev/ptmx` makes a terminal of that devpts, its slave taken from the master (ENODEV on kernel 7.0 when the
                // devpts sat elsewhere with `/dev/ptmx` bound to its `ptmx`).
                let (m, s) = open_private_pair()?;
                libc::close(m);
                libc::close(s);
                Ok(())
            })
        };
        assert!(
            cmd.status().unwrap().success(),
            "inside: an empty /dev/shm of its own, a devpts with its own ptmx that /dev/ptmx opens"
        );
        assert!(
            !std::path::Path::new("/dev/shm").join(&name).exists(),
            "nothing reached the machine's /dev/shm"
        );
    }

    /// The real probe answers without entering anything in this process; where Ubuntu's restriction is on (and no profile lets this
    /// program have user namespaces), it says so.
    #[test]
    fn the_probe_answers_and_names_ubuntus_restriction() {
        let before = fs::read_link("/proc/self/ns/user").unwrap();
        let answer = probe_agent_namespaces();
        eprintln!("namespace probe on this machine: {}", answer.code());
        assert_eq!(
            fs::read_link("/proc/self/ns/user").unwrap(),
            before,
            "the probe left this process as it was"
        );
        let s = UsernsSettings::read();
        if answer != N::Yes && s.apparmor_restrict == Some(1) {
            assert_eq!(answer, N::UsernsRestricted);
        }
    }
}

// ---- ADR-0151 decision 4: the one-time root step on Ubuntu (an AppArmor profile that lets this program have user namespaces) ----

/// Where AppArmor reads its profiles.
const APPARMOR_DIR: &str = "/etc/apparmor.d";
/// The profile language version that has the `userns` rule (AppArmor 4, Ubuntu 24.04 and later).
const APPARMOR_ABI: &str = "abi/4.0";

/// The profile `enable-namespaces` writes for `program` under the profile name `name`: unconfined (it confines nothing, as Ubuntu's
/// own profiles for browsers do) with the `userns` rule only, so this program, and only it, may make user namespaces. `None` for a name
/// that is not one plain word or a program path the profile language could not hold as written: a control character, `"` or `\`, or
/// what AppArmor reads as a pattern in an attachment (`*`, `?`, `[`, `]`, `{`, `}`, `@` for its `@{VAR}`), which would give the
/// profile to every program that matches it, not only the root-owned one checked (F2426).
pub(crate) fn namespaces_profile(name: &str, program: &std::path::Path) -> Option<String> {
    let name_ok = !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    let path = program.to_str()?;
    let path_ok = program.is_absolute()
        && path.chars().all(|c| {
            !c.is_control() && !matches!(c, '"' | '\\' | '*' | '?' | '[' | ']' | '{' | '}' | '@')
        });
    (name_ok && path_ok).then(|| {
        format!(
            "# Written by `{name} confinement enable-namespaces` (ADR-0151): lets {path} give each confined agent a user and mount\n\
             # namespace of its own. It changes nothing else; `{name} confinement disable-namespaces` removes it.\n\
             abi <{APPARMOR_ABI}>,\n\
             include <tunables/global>\n\
             \n\
             profile {name} \"{path}\" flags=(unconfined) {{\n  userns,\n\n  include if exists <local/{name}>\n}}\n"
        )
    })
}

/// The program a profile written by [`namespaces_profile`] names, read from `dir/name`; `None` when there is none or it is not one. A file
/// is one only when it is, byte for byte, the profile [`namespaces_profile`] writes for the program it names (F2427): a profile someone
/// else wrote under that name, for the same program or not, is never taken for this command's.
pub(crate) fn profile_program_in(dir: &std::path::Path, name: &str) -> Option<PathBuf> {
    let text = crate::read_small_regular_file_no_follow(&dir.join(name), 64 * 1024).ok()?;
    let text = String::from_utf8(text).ok()?;
    let head = format!("profile {name} \"");
    let line = text.lines().find(|l| l.starts_with(&head))?;
    let rest = line.strip_prefix(&head)?;
    let program = PathBuf::from(&rest[..rest.find('"')?]);
    (namespaces_profile(name, &program).as_deref() == Some(text.as_str())).then_some(program)
}

/// [`crate::namespaces_profile_program`] on Linux.
pub(crate) fn namespaces_profile_program(name: &str) -> Option<PathBuf> {
    profile_program_in(std::path::Path::new(APPARMOR_DIR), name)
}

/// [`crate::root_owned_program`] on Linux: each component read without following a link.
pub(crate) fn root_owned_program(program: &std::path::Path) -> bool {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    if !program.is_absolute() || fs::canonicalize(program).ok().as_deref() != Some(program) {
        return false;
    }
    let root_only = |m: &fs::Metadata| m.uid() == 0 && m.permissions().mode() & 0o022 == 0;
    let Ok(file) = fs::symlink_metadata(program) else {
        return false;
    };
    file.is_file()
        && root_only(&file)
        && program
            .ancestors()
            .skip(1)
            .all(|dir| fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && root_only(&m)))
}

/// `apparmor_parser`, looked for in the system's own folders only (this runs as root: never a `PATH` someone else set).
fn apparmor_parser() -> Option<PathBuf> {
    ["/usr/sbin/apparmor_parser", "/sbin/apparmor_parser"]
        .iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

/// Runs `parser` with `op` (`-r` load or replace, `-R` unload) on `file`, with none of the caller's environment (this runs as root
/// under `sudo`): only the system's own `PATH` and the C locale. Whether it succeeded, with its exit code.
fn run_parser(
    parser: &std::path::Path,
    op: &str,
    file: &std::path::Path,
) -> io::Result<std::process::ExitStatus> {
    std::process::Command::new(parser)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("LANG", "C")
        .args([op, "--"])
        .arg(file)
        .stdin(std::process::Stdio::null())
        .status()
}

/// Whether this process runs as root.
fn is_root() -> bool {
    // SAFETY: geteuid cannot fail.
    unsafe { libc::geteuid() == 0 }
}

/// [`crate::enable_agent_namespaces`] on Linux: as root only, writes the profile for `program` (the file replaced whole, never half
/// written) and loads it; the path of the file it wrote.
pub(crate) fn enable_agent_namespaces(
    name: &str,
    program: &std::path::Path,
) -> Result<PathBuf, crate::ProfileRefusal> {
    use crate::ProfileRefusal as R;
    if !is_root() {
        return Err(R::NotRoot);
    }
    let dir = std::path::Path::new(APPARMOR_DIR);
    let parser = apparmor_parser().ok_or(R::NoAppArmor)?;
    if !dir.is_dir() || !dir.join(APPARMOR_ABI).is_file() {
        return Err(R::NoAppArmor);
    }
    let text = namespaces_profile(name, program).ok_or(R::BadProgram)?;
    // A program its user (or anyone but root) can replace would hand user namespaces to whatever is put there.
    if !root_owned_program(program) {
        return Err(R::ProgramWritable);
    }
    install_profile(dir, name, &text, &parser)
}

pub(crate) fn verify_root_release_signature(
    key: &std::path::Path,
    signature: &std::path::Path,
    program: &std::path::Path,
) -> io::Result<bool> {
    use std::process::{Command, Stdio};

    let program = crate::open_read_no_follow(program)?;
    if !program.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // The pin is an OpenSSH allowed-signers line with principal `agora-release` and no options.
    Command::new("/usr/bin/ssh-keygen")
        .env_clear()
        .current_dir("/")
        .args(["-Y", "verify", "-f"])
        .arg(key)
        .args(["-I", "agora-release", "-n", "file", "-s"])
        .arg(signature)
        .stdin(program)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|child| child_success_before(child, std::time::Duration::from_secs(8)))
}

fn root_update_name(name: &str) -> io::Result<std::ffi::CString> {
    if name.is_empty()
        || name.starts_with('.')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    std::ffi::CString::new(name).map_err(|_| io::ErrorKind::InvalidInput.into())
}

/// A release asset the updater may copy into or install from its stage: a valid name that starts `agora-`. The stage also holds
/// the root's own `install-state.json`, `release-key.pub` and `settings.json`, which no inbox file may replace.
fn root_update_asset_name(name: &str) -> io::Result<std::ffi::CString> {
    if !name.starts_with("agora-") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    root_update_name(name)
}

fn root_update_open_at(dir: &fs::File, name: &std::ffi::CStr, flags: i32) -> io::Result<fs::File> {
    use std::os::fd::{AsRawFd, FromRawFd};

    // SAFETY: the directory and name are live, and no caller supplies O_CREAT.
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a successful openat returns a fresh descriptor owned by the caller.
    Ok(unsafe { fs::File::from_raw_fd(fd) })
}

fn root_update_dir(path: &std::path::Path) -> io::Result<fs::File> {
    root_update_dir_for(path, 0)
}

fn root_update_dir_for(path: &std::path::Path, owner: u32) -> io::Result<fs::File> {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    use std::path::Component;

    let mut parts = path.components();
    if parts.next() != Some(Component::RootDir) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut dir = fs::File::open("/")?;
    for part in parts {
        let Component::Normal(name) = part else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let name =
            std::ffi::CString::new(name.as_bytes()).map_err(|_| io::ErrorKind::InvalidInput)?;
        dir = root_update_open_at(&dir, &name, libc::O_RDONLY | libc::O_DIRECTORY)?;
        let meta = dir.metadata()?;
        if (meta.uid() != 0 && meta.uid() != owner) || meta.mode() & 0o022 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(dir)
}

pub(crate) fn require_root_update_pin(path: &std::path::Path) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;

    let dir = root_update_dir(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let name = path
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .ok_or(io::ErrorKind::InvalidInput)?;
    let pin = root_update_open_at(&dir, &root_update_name(name)?, libc::O_PATH)?;
    let meta = pin.metadata()?;
    if !meta.is_file() || meta.uid() != 0 || meta.mode() & 0o7022 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

fn root_update_account(uid: u32) -> io::Result<()> {
    if matches!(uid, 0 | 65535 | u32::MAX) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // SAFETY: geteuid has no arguments or pointer dereferences.
    if unsafe { libc::geteuid() } != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

pub(crate) fn prepare_root_update(
    destination: &std::path::Path,
    inbox: &std::path::Path,
    uid: u32,
) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

    root_update_account(uid)?;
    // Establish the two private directories without following an existing link. A retry leaves
    // a correctly owned directory as it is and refuses one owned by another user.
    let destination_dir = destination.parent().ok_or(io::ErrorKind::InvalidInput)?;
    root_update_dir(destination_dir)?;
    require_root_update_pin(destination)?;
    let stage = destination_dir.join(".root-update");
    create_root_update_dir(&stage, 0o700)?;
    if root_update_dir(&stage)?.metadata()?.mode() & 0o7777 != 0o700 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let inbox_parent = inbox.parent().ok_or(io::ErrorKind::InvalidInput)?;
    root_update_dir(inbox_parent.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    create_root_update_dir(inbox_parent, 0o755)?;
    let parent = root_update_dir(inbox_parent)?;
    if parent.metadata()?.mode() & 0o001 == 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let created = match fs::DirBuilder::new().mode(0o700).create(inbox) {
        Ok(()) => true,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => false,
        Err(error) => return Err(error),
    };
    let name = inbox
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .ok_or(io::ErrorKind::InvalidInput)?;
    let dir = root_update_open_at(
        &parent,
        &root_update_name(name)?,
        libc::O_RDONLY | libc::O_DIRECTORY,
    )?;
    if created {
        dir.set_permissions(fs::Permissions::from_mode(0o700))?;
    }
    let meta = dir.metadata()?;
    if meta.mode() & 0o7777 != 0o700 || (meta.uid() != 0 && meta.uid() != uid) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    if created || meta.uid() == 0 {
        // SAFETY: dir pins the private root-created inode; -1 preserves its group.
        if unsafe { libc::fchown(dir.as_raw_fd(), uid, libc::gid_t::MAX) } != 0 {
            return Err(io::Error::last_os_error());
        }
        dir.sync_all()?;
        parent.sync_all()?;
    }
    Ok(())
}

fn create_root_update_dir(path: &std::path::Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    match fs::DirBuilder::new().mode(mode).create(path) {
        Ok(()) => {
            let directory = root_update_dir(path)?;
            directory.set_permissions(fs::Permissions::from_mode(mode))?;
            directory.sync_all()?;
            fs::File::open(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?.sync_all()
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

pub(crate) fn open_root_update_files(
    destination: &std::path::Path,
    inbox: &std::path::Path,
    submitter: u32,
) -> io::Result<crate::RootUpdateFiles> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::MetadataExt;

    root_update_account(submitter)?;
    let parent = destination.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let parent_dir = root_update_dir(parent)?;
    let program = root_update_open_at(&parent_dir, c"agora", libc::O_PATH)?;
    let installed = program.metadata()?;
    if destination.file_name() != Some(std::ffi::OsStr::new("agora"))
        || !installed.is_file()
        || installed.uid() != 0
        || installed.mode() & 0o7022 != 0
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let staging = parent.join(".root-update");
    let stage_lock = root_update_dir(&staging)?;
    let stage_meta = stage_lock.metadata()?;
    if stage_meta.mode() & 0o7777 != 0o700 || stage_meta.dev() != parent_dir.metadata()?.dev() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // SAFETY: flock operates on the open directory and does not dereference pointers.
    if unsafe { libc::flock(stage_lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let inbox_parent = root_update_dir(inbox.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let inbox_name = inbox
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .ok_or(io::ErrorKind::InvalidInput)?;
    let inbox = root_update_open_at(
        &inbox_parent,
        &root_update_name(inbox_name)?,
        libc::O_RDONLY | libc::O_DIRECTORY,
    )?;
    let meta = inbox.metadata()?;
    if meta.uid() != submitter || meta.mode() & 0o077 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(crate::RootUpdateFiles {
        staging,
        destination: destination.to_owned(),
        inbox,
        submitter,
        stage_lock,
    })
}

pub(crate) fn open_user_root_update_inbox(path: &std::path::Path) -> io::Result<fs::File> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::MetadataExt;

    if path.file_name() != Some(std::ffi::OsStr::new("inbox")) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let parent = root_update_dir(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let inbox = root_update_open_at(&parent, c"inbox", libc::O_RDONLY | libc::O_DIRECTORY)?;
    let meta = inbox.metadata()?;
    // SAFETY: geteuid has no arguments or pointer dereferences.
    let uid = unsafe { libc::geteuid() };
    if uid == 0 || meta.uid() != uid || meta.mode() & 0o7777 != 0o700 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // SAFETY: the inbox descriptor and the fixed C string are valid.
    if unsafe {
        libc::faccessat(
            inbox.as_raw_fd(),
            c".".as_ptr(),
            libc::W_OK | libc::X_OK,
            libc::AT_EACCESS,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(inbox)
}

fn root_update_publisher_idle(directory: &std::path::Path) -> io::Result<()> {
    match fs::symlink_metadata(directory.join("processing")) {
        Ok(_) => Err(io::ErrorKind::WouldBlock.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// t-8317: whether a claimed submission still waits in the inbox, which makes every publisher refuse (`WouldBlock`). This is the
/// publisher's own check, so doctor's advice matches what `agora update` meets.
pub(crate) fn root_update_submission_waiting(inbox: &fs::File) -> io::Result<bool> {
    use std::os::fd::AsRawFd;

    let directory = std::path::PathBuf::from(format!("/proc/self/fd/{}", inbox.as_raw_fd()));
    match root_update_publisher_idle(&directory) {
        Ok(()) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(true),
        Err(error) => Err(error),
    }
}

/// F519250: whether the inbox holds the marker of a published release (`ready`), which the updater removes when it claims it.
pub(crate) fn root_update_release_unclaimed(inbox: &fs::File) -> io::Result<bool> {
    use std::os::fd::AsRawFd;

    let marker = format!("/proc/self/fd/{}/ready", inbox.as_raw_fd());
    match fs::symlink_metadata(marker) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// t-8317: remove the stages publishers stopped before their cleanup left in the inbox, named by `unique_tmp_suffix` for another
/// process. The caller holds the publish lock, so none of them belongs to a publisher still running. A link is removed, never
/// followed, and `remove_dir_all` does not follow the links inside a stage. Best effort: what stays is never read.
fn remove_stopped_root_update_stages(directory: &std::path::Path) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let own = std::process::id();
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name
            .to_str()
            .and_then(super::split_temporary)
            .is_some_and(|(base, pid)| base.is_empty() && pid != own)
        {
            continue;
        }
        let _ = match entry.file_type() {
            Ok(kind) if kind.is_dir() => fs::remove_dir_all(entry.path()),
            Ok(_) => fs::remove_file(entry.path()),
            Err(_) => continue,
        };
    }
}

pub(crate) fn publish_root_update_assets(
    inbox: &fs::File,
    source: &std::path::Path,
    assets: &[(String, u64)],
) -> io::Result<()> {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};

    struct PublishLock<'a>(&'a fs::File);

    impl Drop for PublishLock<'_> {
        fn drop(&mut self) {
            // SAFETY: this is the locked descriptor. Explicit unlock also covers copies inherited
            // by another thread's child between fork and exec.
            unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
        }
    }

    // This advisory lock serializes publishers. The root service coordinates through the markers.
    let fd = inbox.as_raw_fd();
    // SAFETY: fd is an open directory descriptor. Never wait on another publisher.
    if unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let _lock = PublishLock(inbox);
    let directory = std::path::PathBuf::from(format!("/proc/self/fd/{fd}"));
    root_update_publisher_idle(&directory)?;
    remove_stopped_root_update_stages(&directory);
    let stage = directory.join(super::unique_tmp_suffix());
    fs::DirBuilder::new().mode(0o700).create(&stage)?;
    let result = (|| {
        for (name, max) in assets {
            root_update_asset_name(name)?;
            let input = fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(source.join(name))?;
            if !input.metadata()?.is_file() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut output = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(stage.join(name))?;
            if io::copy(&mut input.take(max.saturating_add(1)), &mut output)? > *max {
                return Err(io::ErrorKind::InvalidData.into());
            }
            output.sync_all()?;
        }
        let marker = stage.join("ready");
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&marker)?
            .sync_all()?;
        match fs::remove_file(directory.join("ready")) {
            Ok(()) => inbox.sync_all()?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        // With ready withdrawn, a new claim cannot start until every file is in place.
        root_update_publisher_idle(&directory)?;
        for (name, _) in assets {
            fs::rename(stage.join(name), directory.join(name))?;
        }
        inbox.sync_all()?;
        fs::rename(marker, directory.join("ready"))?;
        inbox.sync_all()
    })();
    let _ = fs::remove_dir_all(stage);
    result
}

pub(crate) fn read_root_update_status(
    path: &std::path::Path,
    max: u64,
) -> io::Result<(Vec<u8>, std::time::SystemTime)> {
    use std::io::Read;
    use std::os::unix::fs::MetadataExt;

    if path.file_name() != Some(std::ffi::OsStr::new("status.json")) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let parent = root_update_dir(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let input = open_root_update_input(&parent, "status.json", 0, max)?;
    let meta = input.metadata()?;
    if meta.mode() & 0o7777 != 0o644 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut bytes = Vec::new();
    input.take(max.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // The updater replaces the record whole, so its modification time is when this report was written.
    Ok((bytes, meta.modified()?))
}

pub(crate) fn write_root_update_status(path: &std::path::Path, contents: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    // SAFETY: geteuid has no arguments or pointer dereferences.
    if unsafe { libc::geteuid() } != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    root_update_dir(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    if path.file_name() != Some(std::ffi::OsStr::new("status.json")) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    super::write_private_with(path, contents, true, |temporary, path| {
        let file = super::open_read_no_follow(temporary)?;
        file.set_permissions(fs::Permissions::from_mode(0o644))?;
        file.sync_all()?;
        super::rename_replace_durable(temporary, path)
    })
}

fn open_root_update_input(
    inbox: &fs::File,
    name: &str,
    submitter: u32,
    max: u64,
) -> io::Result<fs::File> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::MetadataExt;

    // Inspect the inode through O_PATH before opening it for reading, which could otherwise
    // call a device driver or block on a FIFO. The descriptor pins the checked inode.
    let file = root_update_open_at(inbox, &root_update_name(name)?, libc::O_PATH)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != submitter || meta.nlink() != 1 || meta.len() > max {
        return Err(io::ErrorKind::InvalidData.into());
    }
    fs::File::open(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

fn root_update_stage_destination(
    files: &crate::RootUpdateFiles,
    path: &std::path::Path,
) -> io::Result<fs::File> {
    if path != files.staging() && path.parent() != Some(files.staging()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    root_update_dir(path)
}

pub(crate) fn copy_root_update_asset(
    files: &crate::RootUpdateFiles,
    stage: &std::path::Path,
    name: &str,
    max: u64,
) -> io::Result<()> {
    let destination = root_update_stage_destination(files, stage)?;
    let source = open_root_update_input(&files.inbox, name, files.submitter, max)?;
    copy_root_update_file(source, stage, &destination, name, max)
}

pub(crate) fn copy_root_update_baseline(
    files: &crate::RootUpdateFiles,
    source: &std::path::Path,
    scratch: &std::path::Path,
    assets: &[(String, u64)],
) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;

    let destination = root_update_stage_destination(files, scratch)?;
    let source = root_update_dir_for(source, files.submitter)?;
    let owner = source.metadata()?.uid();
    for (name, max) in assets {
        let input = open_root_update_input(&source, name, owner, *max)?;
        copy_root_update_file(input, scratch, &destination, name, *max)?;
    }
    Ok(())
}

pub(crate) fn claim_root_update_submission(files: &crate::RootUpdateFiles) -> io::Result<bool> {
    use std::os::fd::AsRawFd;

    match open_root_update_input(&files.inbox, "ready", files.submitter, 0) {
        Ok(_) => {
            let fd = files.inbox.as_raw_fd();
            // SAFETY: fd pins the inbox directory and both names are fixed C strings.
            if unsafe { libc::renameat(fd, c"ready".as_ptr(), fd, c"processing".as_ptr()) } != 0 {
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::NotFound {
                    return Err(error);
                }
            } else {
                files.inbox.sync_all()?;
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    match open_root_update_input(&files.inbox, "processing", files.submitter, 0) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub(crate) fn finish_root_update_submission(files: &crate::RootUpdateFiles) -> io::Result<()> {
    use std::os::fd::AsRawFd;

    // SAFETY: the inbox descriptor and the fixed C string are valid. No link is followed.
    if unsafe { libc::unlinkat(files.inbox.as_raw_fd(), c"processing".as_ptr(), 0) } == 0 {
        return files.inbox.sync_all();
    }
    let error = io::Error::last_os_error();
    if error.kind() == io::ErrorKind::NotFound {
        Ok(())
    } else {
        Err(error)
    }
}

fn copy_root_update_file(
    source: fs::File,
    directory: &std::path::Path,
    destination: &fs::File,
    name: &str,
    max: u64,
) -> io::Result<()> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;

    root_update_asset_name(name)?;
    let partial = directory.join(".copying");
    // The stage is private and locked. An interrupted write leaves only this known partial.
    match fs::remove_file(&partial) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut copy = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&partial)?;
    let result = (|| {
        if io::copy(&mut source.take(max.saturating_add(1)), &mut copy)? > max {
            return Err(io::ErrorKind::InvalidData.into());
        }
        copy.sync_all()?;
        fs::rename(&partial, directory.join(name))?;
        destination.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

pub(crate) fn install_root_update_asset(
    files: &crate::RootUpdateFiles,
    name: &str,
) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    root_update_asset_name(name)?;
    let staged = files.staging.join(name);
    let file = crate::open_read_no_follow(&staged)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != 0 || meta.mode() & 0o7022 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    file.set_permissions(fs::Permissions::from_mode(0o755))?;
    file.sync_all()?;
    let destination_dir = fs::File::open(
        files
            .destination
            .parent()
            .ok_or(io::ErrorKind::InvalidInput)?,
    )?;
    fs::rename(&staged, &files.destination)?;
    destination_dir.sync_all()?;
    files.stage_lock.sync_all()
}

const ROOT_UPDATE_APPLY_UNIT: &str = "agora-root-step.service";
const ROOT_UPDATE_WATCH_UNIT: &str = "agora-root-step.path";
const ROOT_UPDATE_LOGIN_UNIT: &str = "agora-root-step-login.service";

/// The root updater dispatches a system unit whose ExecStart runs as the login UID.
fn root_update_restart_command() -> std::process::Command {
    use std::process::{Command, Stdio};

    let mut command = Command::new("/usr/bin/systemctl");
    command
        .env_clear()
        .current_dir("/")
        .args([
            "--system",
            "--no-ask-password",
            "start",
            ROOT_UPDATE_LOGIN_UNIT,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

fn root_update_units(uid: u32) -> io::Result<[(&'static str, String); 3]> {
    if matches!(uid, 0 | 65535 | u32::MAX) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let apply = format!(
        "[Unit]\n\
        Description=Verify and apply a signed Agora release\n\
        After=local-fs.target\n\
        StartLimitIntervalSec=30s\n\
        StartLimitBurst=5\n\n\
        [Service]\n\
        Type=oneshot\n\
        ExecStart=/usr/libexec/agora-step/agora root-step apply\n\
        NoNewPrivileges=yes\n\
        ProtectSystem=strict\n\
        ProtectHome=yes\n\
        PrivateTmp=yes\n\
        PrivateDevices=yes\n\
        RestrictAddressFamilies=AF_UNIX\n\
        ReadWritePaths=/usr/libexec/agora-step /var/lib/agora-root-update\n\
        UMask=0077\n\
        TimeoutStartSec={}s\n\n\
        [Install]\n\
        WantedBy=multi-user.target\n",
        crate::ROOT_UPDATE_APPLY_TIMEOUT_SECS
    );
    let watch = "[Unit]\n\
        Description=Watch for a submitted signed Agora release\n\n\
        [Path]\n\
        PathChanged=/var/lib/agora-root-update/inbox/ready\n\
        TriggerLimitIntervalSec=30s\n\
        TriggerLimitBurst=5\n\
        Unit=agora-root-step.service\n\n\
        [Install]\n\
        WantedBy=paths.target\n";
    // The exact-name globs skip optional units absent from this login manager.
    let login = format!("[Unit]\n\
        Description=Restart the existing Agora login services\n\n\
        [Service]\n\
        Type=oneshot\n\
        User={uid}\n\
        Environment=XDG_RUNTIME_DIR=/run/user/{uid}\n\
        Environment=DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus\n\
        ExecStart=/usr/bin/systemctl --user --no-ask-password try-restart agora-node[.]service agora-standby[.]service\n\
        NoNewPrivileges=yes\n\
        ProtectSystem=strict\n\
        PrivateDevices=yes\n\
        RestrictAddressFamilies=AF_UNIX\n\
        TimeoutStartSec=45s\n");
    Ok([
        (ROOT_UPDATE_APPLY_UNIT, apply),
        (ROOT_UPDATE_WATCH_UNIT, watch.into()),
        (ROOT_UPDATE_LOGIN_UNIT, login),
    ])
}

pub(crate) fn enable_root_update_units(uid: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    root_update_account(uid)?;
    let directory = std::path::Path::new("/etc/systemd/system");
    root_update_dir(directory)?;
    for (name, body) in root_update_units(uid)? {
        let path = directory.join(name);
        match require_root_update_pin(&path) {
            Ok(()) => {
                let current = crate::read_small_regular_file_no_follow(&path, 8192)?;
                if current != body.as_bytes() {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                crate::write_private_durable(&path, body.as_bytes())?;
            }
            Err(error) => return Err(error),
        }
        let file = crate::open_read_no_follow(&path)?;
        file.set_permissions(fs::Permissions::from_mode(0o644))?;
        file.sync_all()?;
    }
    root_update_systemctl(&["daemon-reload"])?;
    root_update_systemctl(&["enable", ROOT_UPDATE_APPLY_UNIT, ROOT_UPDATE_WATCH_UNIT])?;
    root_update_systemctl(&["start", ROOT_UPDATE_WATCH_UNIT])
}

fn root_update_systemctl_command() -> std::process::Command {
    use std::process::{Command, Stdio};

    let mut command = Command::new("/usr/bin/systemctl");
    command
        .env_clear()
        .current_dir("/")
        .args(["--system", "--no-ask-password"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

pub(crate) fn root_update_watcher_active() -> bool {
    root_update_systemctl_command()
        .args(["is-active", "--quiet", ROOT_UPDATE_WATCH_UNIT])
        .spawn()
        .is_ok_and(|child| child_success_before(child, std::time::Duration::from_secs(2)))
}

fn root_update_systemctl(args: &[&str]) -> io::Result<()> {
    let child = root_update_systemctl_command().args(args).spawn()?;
    if child_success_before(child, std::time::Duration::from_secs(60)) {
        Ok(())
    } else {
        Err(io::ErrorKind::Other.into())
    }
}

pub(crate) fn restart_root_updated_services() -> io::Result<()> {
    // The restart's fixed system unit starts a non-root systemctl with the login bus and UID.
    let child = root_update_restart_command().spawn()?;
    if child_success_before(child, std::time::Duration::from_secs(50)) {
        Ok(())
    } else {
        Err(io::ErrorKind::Other.into())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod root_update_tests {
    use super::*;
    use std::io::Read;
    use std::os::unix::fs::{symlink, DirBuilderExt, MetadataExt};

    #[test]
    fn root_updater_restart_uses_a_fixed_service_and_unprivileged_account() {
        let [(apply, service), (watch_path, watch), (login, handoff)] =
            root_update_units(1000).unwrap();
        assert_eq!(apply, ROOT_UPDATE_APPLY_UNIT);
        // Doctor dates a stopped run from this timeout (managed::APPLYING_EXPIRES).
        assert!(service.contains(&format!(
            "TimeoutStartSec={}s\n",
            crate::ROOT_UPDATE_APPLY_TIMEOUT_SECS
        )));
        assert!(!service.contains("TimeoutStopSec"));
        assert_eq!(watch_path, ROOT_UPDATE_WATCH_UNIT);
        assert_eq!(login, ROOT_UPDATE_LOGIN_UNIT);
        assert!(watch.contains("PathChanged=/var/lib/agora-root-update/inbox/ready\n"));
        assert!(handoff.contains("User=1000\n"));
        assert!(handoff.contains("DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus\n"));
        assert_eq!(handoff.lines().filter(|l| l.starts_with("ExecStart=")).collect::<Vec<_>>(), [
            "ExecStart=/usr/bin/systemctl --user --no-ask-password try-restart agora-node[.]service agora-standby[.]service",
        ]);
        assert_eq!(
            root_update_restart_command().get_args().collect::<Vec<_>>(),
            [
                "--system",
                "--no-ask-password",
                "start",
                ROOT_UPDATE_LOGIN_UNIT,
            ]
        );
        for uid in [0, 65535, u32::MAX] {
            assert!(root_update_units(uid).is_err());
        }
    }

    #[test]
    fn the_signature_verifiers_child_deadline_ends_a_slow_process() {
        use std::time::{Duration, Instant};

        let child = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let began = Instant::now();
        assert!(!child_success_before(child, Duration::from_millis(20)));
        assert!(began.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_replaced_inbox_name_does_not_change_the_open_input() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("agora-root-inbox-{}-{unique}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let dir_handle = fs::File::open(&dir).unwrap();
        let user = dir_handle.metadata().unwrap().uid();
        let name = dir.join("asset");
        fs::write(&name, b"first file").unwrap();
        let mut input = open_root_update_input(&dir_handle, "asset", user, 32).unwrap();
        fs::rename(&name, dir.join("previous")).unwrap();
        fs::write(&name, b"new file").unwrap();
        let mut copied = Vec::new();
        input.read_to_end(&mut copied).unwrap();
        assert_eq!(copied, b"first file");
        assert!(open_root_update_input(&dir_handle, "asset", user, 1).is_err());
        symlink(&name, dir.join("link")).unwrap();
        assert!(open_root_update_input(&dir_handle, "link", user, 32).is_err());
        fs::create_dir(dir.join("folder")).unwrap();
        assert!(open_root_update_input(&dir_handle, "folder", user, 32).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn publisher_prepares_every_asset_before_exposing_ready() {
        let path = std::env::temp_dir().join(format!(
            "agora-root-publish-{}{}",
            std::process::id(),
            super::super::unique_tmp_suffix()
        ));
        let source = path.join("source");
        let inbox = path.join("inbox");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir(&inbox).unwrap();
        let first = "agora-fixture";
        let last = "agora-fixture.sig";
        fs::write(source.join(first), b"binary").unwrap();
        let assets = [(first.to_owned(), 8), (last.to_owned(), 8)];
        let publish =
            || publish_root_update_assets(&fs::File::open(&inbox).unwrap(), &source, &assets);
        assert!(publish().is_err());
        assert!(!inbox.join("ready").exists());
        assert!(!inbox.join(first).exists());
        fs::write(source.join(last), b"signature too long").unwrap();
        assert!(publish().is_err());
        assert!(!inbox.join("ready").exists());
        symlink(source.join(first), source.join("linked")).unwrap();
        fs::remove_file(source.join(last)).unwrap();
        fs::rename(source.join("linked"), source.join(last)).unwrap();
        assert!(publish().is_err());
        assert!(!inbox.join("ready").exists());
        fs::remove_file(source.join(last)).unwrap();
        let fifo = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(
            source.join(last).as_os_str(),
        ))
        .unwrap();
        // SAFETY: fifo is a NUL-terminated path in this test's scratch directory.
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        assert!(publish().is_err());
        assert!(!inbox.join("ready").exists());
        fs::remove_file(source.join(last)).unwrap();
        fs::write(source.join(last), b"signed").unwrap();

        fs::write(inbox.join("processing"), []).unwrap();
        assert_eq!(publish().unwrap_err().kind(), io::ErrorKind::WouldBlock);
        assert!(!inbox.join(first).exists());
        fs::remove_file(inbox.join("processing")).unwrap();
        fs::create_dir(inbox.join("ready")).unwrap();
        assert!(publish().is_err());
        assert!(!inbox.join(first).exists());
        fs::remove_dir(inbox.join("ready")).unwrap();

        let untouched = path.join("untouched");
        fs::write(&untouched, b"unchanged").unwrap();
        symlink(&untouched, inbox.join("ready")).unwrap();
        publish().unwrap();
        assert_eq!(fs::read(untouched).unwrap(), b"unchanged");
        assert_eq!(fs::read(inbox.join(first)).unwrap(), b"binary");
        assert_eq!(fs::read(inbox.join(last)).unwrap(), b"signed");
        assert_eq!(fs::metadata(inbox.join("ready")).unwrap().len(), 0);
        // A concurrent fork can retain a copy of this open file description until exec.
        let original = fs::File::open(&inbox).unwrap();
        let inherited = original.try_clone().unwrap();
        publish_root_update_assets(&original, &source, &assets).unwrap();
        drop(original);
        fs::write(source.join(first), b"new").unwrap();
        publish().unwrap();
        drop(inherited);
        assert_eq!(fs::read(inbox.join(first)).unwrap(), b"new");
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn a_retried_publish_removes_what_an_interrupted_one_left_in_the_inbox() {
        let path = std::env::temp_dir().join(format!(
            "agora-root-retry-{}{}",
            std::process::id(),
            super::super::unique_tmp_suffix()
        ));
        let source = path.join("source");
        let inbox = path.join("inbox");
        let outside = path.join("outside");
        fs::create_dir_all(&source).unwrap();
        fs::DirBuilder::new().mode(0o700).create(&inbox).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("kept"), b"unchanged").unwrap();
        let first = "agora-fixture";
        let last = "agora-fixture.sig";
        fs::write(source.join(first), b"binary").unwrap();
        fs::write(source.join(last), b"signed").unwrap();
        let assets = [(first.to_owned(), 8), (last.to_owned(), 8)];

        // A publisher killed before its cleanup leaves its private stage: a partly copied asset, a link to a folder
        // outside the inbox inside it, and a stage name that is itself such a link.
        let other = std::process::id().wrapping_add(1);
        let stale = inbox.join(format!(".tmp-{other}-3"));
        fs::DirBuilder::new().mode(0o700).create(&stale).unwrap();
        fs::write(stale.join(first), b"bin").unwrap();
        symlink(&outside, stale.join("linked")).unwrap();
        symlink(&outside, inbox.join(format!(".tmp-{other}-4"))).unwrap();
        // A name no publisher makes is not the publisher's to remove.
        fs::write(inbox.join("notes"), b"left alone").unwrap();

        publish_root_update_assets(&fs::File::open(&inbox).unwrap(), &source, &assets).unwrap();
        let mut names: Vec<String> = fs::read_dir(&inbox)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, [first, last, "notes", "ready"]);
        assert_eq!(fs::read(inbox.join(first)).unwrap(), b"binary");
        assert_eq!(fs::read(inbox.join(last)).unwrap(), b"signed");
        assert_eq!(fs::read(outside.join("kept")).unwrap(), b"unchanged");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);

        // A run stopped after its claim leaves `processing`: doctor sees what the publisher meets, a link included.
        let handle = fs::File::open(&inbox).unwrap();
        assert!(!root_update_submission_waiting(&handle).unwrap());
        fs::rename(inbox.join("ready"), inbox.join("processing")).unwrap();
        assert!(root_update_submission_waiting(&handle).unwrap());
        assert_eq!(
            publish_root_update_assets(&handle, &source, &assets)
                .unwrap_err()
                .kind(),
            io::ErrorKind::WouldBlock
        );
        fs::remove_file(inbox.join("processing")).unwrap();
        symlink(&outside, inbox.join("processing")).unwrap();
        assert!(root_update_submission_waiting(&handle).unwrap());
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    #[ignore = "requires root in an isolated container and a private AGORA_ROOT_UPDATE_TEST_DIR"]
    fn linux_root_update_copies_privately_and_replaces_the_fixed_program() {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::PermissionsExt;

        let dir = PathBuf::from(std::env::var_os("AGORA_ROOT_UPDATE_TEST_DIR").unwrap());
        let status = dir.join("status.json");
        assert_eq!(
            read_root_update_status(&status, 128).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        write_root_update_status(&status, b"authenticated fixture report").unwrap();
        assert_eq!(
            read_root_update_status(&status, 128).unwrap().0,
            b"authenticated fixture report"
        );
        fs::remove_file(&status).unwrap();
        symlink("/dev/null", &status).unwrap();
        assert!(read_root_update_status(&status, 128).is_err());
        let inbox = dir.join("requests/inbox");
        assert_eq!(
            open_user_root_update_inbox(&inbox).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        let installed = dir.join("agora");
        let submitter = 65534;
        fs::write(&installed, b"old synthetic release").unwrap();
        prepare_root_update(&installed, &inbox, submitter).unwrap();
        prepare_root_update(&installed, &inbox, submitter).unwrap();
        assert!(prepare_root_update(&installed, &inbox, 65533).is_err());
        assert_eq!(
            open_user_root_update_inbox(&inbox).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        let submitted = inbox.join("agora-test-asset");
        fs::write(&submitted, b"new synthetic release").unwrap();
        let path = std::ffi::CString::new(submitted.as_os_str().as_bytes()).unwrap();
        // SAFETY: path points to a NUL-terminated name in the isolated test directory.
        assert_eq!(
            unsafe { libc::chown(path.as_ptr(), submitter, submitter) },
            0
        );
        let files = crate::RootUpdateFiles::open(&installed, &inbox, submitter).unwrap();
        assert!(crate::RootUpdateFiles::open(&installed, &inbox, submitter).is_err());
        let baseline_assets = [("agora-test-asset".into(), 64)];
        let outside = files
            .copy_baseline(&inbox, &dir, &baseline_assets)
            .unwrap_err();
        assert_eq!(outside.kind(), io::ErrorKind::InvalidInput);
        assert!(!dir.join("agora-test-asset").exists());
        let publish_ready = || {
            let marker = inbox.join("ready");
            fs::write(&marker, []).unwrap();
            let path = std::ffi::CString::new(marker.as_os_str().as_bytes()).unwrap();
            // SAFETY: path points to a NUL-terminated name in the isolated test directory.
            assert_eq!(
                unsafe { libc::chown(path.as_ptr(), submitter, submitter) },
                0
            );
        };
        assert!(!files.claim_submission().unwrap());
        publish_ready();
        assert!(files.claim_submission().unwrap());
        assert!(!inbox.join("ready").exists());
        assert!(files.claim_submission().unwrap()); // Return after an interrupted service run.
        publish_ready();
        files.finish_submission().unwrap();
        assert!(inbox.join("ready").exists());
        assert!(files.claim_submission().unwrap());
        files.finish_submission().unwrap();
        assert!(!files.claim_submission().unwrap());
        files.copy_asset("agora-test-asset", 64).unwrap();
        let staged = files.staging().join("agora-test-asset");
        assert_eq!(fs::read(&staged).unwrap(), b"new synthetic release");
        assert_eq!(
            fs::metadata(&staged).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(fs::read(&installed).unwrap(), b"old synthetic release");
        // The stage also holds the root's own files; no inbox file may replace one, and none may be installed as the program.
        let own = files.staging().join("install-state.json");
        fs::write(&own, b"root state").unwrap();
        let hostile = inbox.join("install-state.json");
        fs::write(&hostile, b"forged").unwrap();
        let path = std::ffi::CString::new(hostile.as_os_str().as_bytes()).unwrap();
        // SAFETY: path points to a NUL-terminated name in the isolated test directory.
        assert_eq!(
            unsafe { libc::chown(path.as_ptr(), submitter, submitter) },
            0
        );
        assert!(files.copy_asset("install-state.json", 64).is_err());
        assert_eq!(fs::read(&own).unwrap(), b"root state");
        assert!(files.install_verified_asset("install-state.json").is_err());
        assert_eq!(fs::read(&installed).unwrap(), b"old synthetic release");
        fs::write(&submitted, b"different bytes after staging").unwrap();
        files.install_verified_asset("agora-test-asset").unwrap();
        assert_eq!(fs::read(&installed).unwrap(), b"new synthetic release");
        assert_eq!(
            fs::metadata(&installed).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
}

/// Writes `text` as `dir/name` and loads it with `parser` (the part of [`enable_agent_namespaces`] after its checks).
/// - A file already there under that name that is not this command's ([`profile_program_in`]) is left as it is (`ProfileExists`): it
///   may be a profile someone wrote to confine the program, which this would turn into an unconfined one (F2427).
/// - The new text goes to `.name.part` (no link followed) and replaces the file whole by a rename in the same folder; a write that fails
///   removes the part.
/// - The file it replaces is kept as `.name.prev` until the profile loads: when the parser refuses it (or cannot be run), the previous
///   file is put back, or the new one removed when there was none, so the folder holds what the kernel still has loaded.
fn install_profile(
    dir: &std::path::Path,
    name: &str,
    text: &str,
    parser: &std::path::Path,
) -> Result<PathBuf, crate::ProfileRefusal> {
    use crate::ProfileRefusal as R;
    let file = dir.join(name);
    let part = dir.join(format!(".{name}.part"));
    let prev = dir.join(format!(".{name}.prev"));
    let had = match fs::symlink_metadata(&file) {
        Ok(_) if profile_program_in(dir, name).is_none() => return Err(R::ProfileExists),
        Ok(_) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(R::Write(e.kind())),
    };
    let written = (|| {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o644)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&part)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&part);
        return Err(R::Write(e.kind()));
    }
    if had {
        let _ = fs::remove_file(&prev);
        if let Err(e) = fs::hard_link(&file, &prev) {
            let _ = fs::remove_file(&part);
            return Err(R::Write(e.kind()));
        }
    }
    if let Err(e) = fs::rename(&part, &file) {
        let _ = fs::remove_file(&part);
        let _ = fs::remove_file(&prev);
        return Err(R::Write(e.kind()));
    }
    let refused = match run_parser(parser, "-r", &file) {
        Ok(status) if status.success() => None,
        Ok(status) => Some(R::Parser(status.code())),
        Err(e) => Some(R::Write(e.kind())),
    };
    if let Some(refusal) = refused {
        if had {
            let _ = fs::rename(&prev, &file);
        } else {
            let _ = fs::remove_file(&file);
        }
        return Err(refusal);
    }
    let _ = fs::remove_file(&prev);
    Ok(file)
}

/// [`crate::disable_agent_namespaces`] on Linux: as root only, unloads the profile and removes its file; `false` when there was none.
pub(crate) fn disable_agent_namespaces(name: &str) -> Result<bool, crate::ProfileRefusal> {
    use crate::ProfileRefusal as R;
    if !is_root() {
        return Err(R::NotRoot);
    }
    remove_profile(
        std::path::Path::new(APPARMOR_DIR),
        name,
        apparmor_parser().as_deref(),
    )
}

/// Unloads `dir/name` with `parser` and removes it, only when it is this command's own file ([`profile_program_in`]: byte for byte the
/// profile it writes); anything else under that name is left alone (`false`).
fn remove_profile(
    dir: &std::path::Path,
    name: &str,
    parser: Option<&std::path::Path>,
) -> Result<bool, crate::ProfileRefusal> {
    use crate::ProfileRefusal as R;
    if profile_program_in(dir, name).is_none() {
        return Ok(false);
    }
    let file = dir.join(name);
    if let Some(parser) = parser {
        // A profile that is not loaded any more refuses `-R`; the file still goes.
        let _ = run_parser(parser, "-R", &file);
    }
    fs::remove_file(&file).map_err(|e| R::Write(e.kind()))?;
    Ok(true)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod namespace_profile_tests {
    use super::*;

    /// The profile allows user namespaces to the named program only, confines nothing else, and reads back to the same program.
    #[test]
    fn the_profile_names_the_program_and_allows_only_user_namespaces() {
        let text = namespaces_profile("agora", std::path::Path::new("/home/a b/.local/bin/agora"))
            .unwrap();
        assert!(text.contains("abi <abi/4.0>,"));
        assert!(text.contains("profile agora \"/home/a b/.local/bin/agora\" flags=(unconfined) {"));
        let rules: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| {
                !l.is_empty()
                    && !l.starts_with('#')
                    && !l.starts_with("abi")
                    && !l.starts_with("include")
                    && !l.starts_with("profile")
                    && *l != "}"
            })
            .collect();
        assert_eq!(rules, ["userns,"], "nothing but the userns rule");
        let dir = std::env::temp_dir().join(format!("agora-apparmor-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("agora"), &text).unwrap();
        assert_eq!(
            profile_program_in(&dir, "agora"),
            Some(PathBuf::from("/home/a b/.local/bin/agora"))
        );
        fs::write(dir.join("other"), "profile other /usr/bin/x {}\n").unwrap();
        assert_eq!(
            profile_program_in(&dir, "other"),
            None,
            "not one this command wrote"
        );
        assert_eq!(profile_program_in(&dir, "missing"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    /// A name that is not one plain word, or a program path the profile could not hold as written, writes nothing.
    #[test]
    fn an_odd_name_or_path_gets_no_profile() {
        let p = std::path::Path::new("/usr/bin/agora");
        for name in ["", "Agora", "a/b", "a b", "a\nb", "../x"] {
            assert_eq!(namespaces_profile(name, p), None, "{name:?}");
        }
        for path in [
            "relative/agora",
            "/a\"b/agora",
            "/a\\b/agora",
            "/a\nb/agora",
        ] {
            assert_eq!(
                namespaces_profile("agora", std::path::Path::new(path)),
                None,
                "{path:?}"
            );
        }
    }

    /// Only a root-owned install: a program this user owns (or a folder above it this user can write) is refused, a link in the path
    /// too; a system program whose every folder is root's and closed to others passes.
    #[test]
    fn only_a_root_owned_install_passes_the_check() {
        let system = fs::canonicalize("/usr/bin/true").unwrap();
        assert!(root_owned_program(&system), "{system:?}");
        if fs::symlink_metadata("/usr/bin/true")
            .unwrap()
            .file_type()
            .is_symlink()
        {
            assert!(
                !root_owned_program(std::path::Path::new("/usr/bin/true")),
                "a link in the path"
            );
        }
        let dir = std::env::temp_dir().join(format!("agora-owned-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mine = fs::canonicalize(&dir).unwrap().join("agora");
        fs::write(&mine, "#!/bin/sh\n").unwrap();
        if !is_root() {
            assert!(!root_owned_program(&mine), "this user's own program");
        }
        assert!(!root_owned_program(std::path::Path::new("relative/agora")));
        assert!(!root_owned_program(&dir.join("missing")));
        let _ = fs::remove_dir_all(&dir);
    }

    /// F2426: AppArmor reads `*`, `?`, `[...]`, `{a,b}` and `@{VAR}` in a quoted attachment as patterns (the system's `apparmor_parser`
    /// compiles `/var/*/agora` to `/var/[^/\x00][^/\x00]*/agora`, which also attaches to `/var/tmp/agora`), so a program path holding one
    /// is not held as written and gets no profile. What the parser reads as written (`#`, `^`, `,`, `+`, a space) stays allowed.
    #[test]
    fn a_program_path_the_profile_would_read_as_a_pattern_gets_no_profile() {
        for path in [
            "/var/*/agora",
            "/opt/agora?/agora",
            "/opt/agora-[12]/agora",
            "/opt/{x,tmp}/agora",
            "/@{HOME}/agora",
            "/opt/a@b/agora",
        ] {
            assert_eq!(
                namespaces_profile("agora", std::path::Path::new(path)),
                None,
                "{path:?}"
            );
        }
        for path in [
            "/opt/a#b/agora",
            "/opt/a^b/agora",
            "/opt/a,b/agora",
            "/opt/a+b/agora",
        ] {
            assert!(
                namespaces_profile("agora", std::path::Path::new(path)).is_some(),
                "{path:?}"
            );
        }
    }

    /// F2427: a file counts as this command's own only when it is, byte for byte, the profile it writes for the program it names. A
    /// profile someone wrote for the same program under the same name, with rules of its own, is not: `disable-namespaces` leaves it,
    /// `enable-namespaces` does not replace it, and the doctor does not read it as Agora's.
    #[test]
    fn only_the_exact_profile_this_command_writes_counts_as_its_own() {
        let dir = std::env::temp_dir().join(format!("agora-apparmor-own-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let program = std::path::Path::new("/usr/local/bin/agora");
        let ours = namespaces_profile("agora", program).unwrap();
        fs::write(dir.join("agora"), &ours).unwrap();
        assert_eq!(profile_program_in(&dir, "agora").as_deref(), Some(program));
        let site = "# Site policy: confine the agora node\nabi <abi/4.0>,\ninclude <tunables/global>\n\
                    profile agora \"/usr/local/bin/agora\" {\n  /usr/local/bin/agora mr,\n  deny network raw,\n}\n";
        let widened = ours.replace("  userns,\n", "  userns,\n  capability sys_admin,\n");
        let pattern = ours.replace("/usr/local/bin/agora", "/var/*/agora");
        for (what, text) in [
            ("a site's own profile", site),
            ("ours with a rule added", widened.as_str()),
            ("ours naming a pattern", pattern.as_str()),
        ] {
            fs::write(dir.join("agora"), text).unwrap();
            assert_eq!(profile_program_in(&dir, "agora"), None, "{what}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// What `enable-namespaces` and `disable-namespaces` do in the folder, with stand-in parsers (`true` loads, `false` refuses) and a
    /// folder of the test's own: a profile someone else wrote is neither replaced nor removed (F2427); a refused load puts the previous
    /// file back, or leaves none when there was none, and nothing is left beside the profile; replacing this command's own profile for a
    /// new program stays allowed; the parser runs with none of the caller's environment.
    #[test]
    fn the_profile_folder_keeps_what_is_not_ours_and_what_the_kernel_still_has() {
        let dir = std::env::temp_dir().join(format!("agora-apparmor-dir-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("agora");
        let listing = || {
            let mut names: Vec<String> = fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        let (loads, refuses) = (
            std::path::Path::new("/usr/bin/true"),
            std::path::Path::new("/usr/bin/false"),
        );
        let ours =
            namespaces_profile("agora", std::path::Path::new("/usr/local/bin/agora")).unwrap();
        let moved = namespaces_profile("agora", std::path::Path::new("/opt/agora/agora")).unwrap();
        assert_eq!(
            install_profile(&dir, "agora", &ours, loads),
            Ok(file.clone())
        );
        assert_eq!(listing(), ["agora"]);
        assert_eq!(
            install_profile(&dir, "agora", &moved, refuses),
            Err(crate::ProfileRefusal::Parser(Some(1)))
        );
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            ours,
            "the previous profile is back"
        );
        assert_eq!(listing(), ["agora"], "nothing left beside it");
        assert_eq!(
            install_profile(&dir, "agora", &moved, loads),
            Ok(file.clone())
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), moved);
        assert_eq!(listing(), ["agora"]);
        fs::remove_file(&file).unwrap();
        assert!(install_profile(&dir, "agora", &ours, refuses).is_err());
        assert!(listing().is_empty(), "a refused first load leaves no file");
        // Someone else's profile under the name: not replaced, not removed.
        let site = "profile agora \"/usr/local/bin/agora\" {\n  /usr/local/bin/agora mr,\n}\n";
        fs::write(&file, site).unwrap();
        assert_eq!(
            install_profile(&dir, "agora", &ours, loads),
            Err(crate::ProfileRefusal::ProfileExists)
        );
        assert_eq!(remove_profile(&dir, "agora", Some(loads)), Ok(false));
        assert_eq!(fs::read_to_string(&file).unwrap(), site);
        assert_eq!(listing(), ["agora"]);
        // This command's own: removed.
        fs::write(&file, &ours).unwrap();
        assert_eq!(remove_profile(&dir, "agora", Some(loads)), Ok(true));
        assert!(listing().is_empty());
        assert_eq!(remove_profile(&dir, "agora", Some(loads)), Ok(false));
        // The parser sees the system's PATH and the C locale, nothing of the caller's environment.
        let seen = dir.join("env");
        let parser = dir.join("parser");
        fs::write(&parser, format!("#!/bin/sh\nenv > '{}'\n", seen.display())).unwrap();
        fs::set_permissions(&parser, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        assert!(crate::busy::retry(|| run_parser(&parser, "-r", &file))
            .unwrap()
            .success());
        let env = fs::read_to_string(&seen).unwrap();
        assert!(
            env.lines()
                .any(|l| l == "PATH=/usr/sbin:/usr/bin:/sbin:/bin"),
            "{env}"
        );
        assert!(env.lines().any(|l| l == "LANG=C"), "{env}");
        assert!(!env.lines().any(|l| l.starts_with("HOME=")), "{env}");
        let _ = fs::remove_dir_all(&dir);
    }

    /// Not as root, both commands refuse before touching anything.
    #[test]
    fn without_root_nothing_is_written() {
        if is_root() {
            eprintln!("skipped: running as root");
            return;
        }
        assert_eq!(
            enable_agent_namespaces("agora-test-never", std::path::Path::new("/usr/bin/true")),
            Err(crate::ProfileRefusal::NotRoot)
        );
        assert_eq!(
            disable_agent_namespaces("agora-test-never"),
            Err(crate::ProfileRefusal::NotRoot)
        );
        assert!(!std::path::Path::new(APPARMOR_DIR)
            .join("agora-test-never")
            .exists());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod program_on_path_tests {
    use super::program_on_path;
    use std::ffi::OsStr;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agora-pop-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn file(path: &Path, body: &[u8], mode: u32) {
        std::fs::write(path, body).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    fn path_of(dirs: &[&Path]) -> std::ffi::OsString {
        std::env::join_paths(dirs).unwrap()
    }

    /// As `execvp`: a folder of that name and a file this process may not run are passed over, a missing folder too, and the first
    /// file it may run is the one; ELF and `#!` both count.
    #[test]
    fn the_first_file_execvp_would_run_is_found() {
        let (a, b, c) = (folder("a"), folder("b"), folder("c"));
        std::fs::create_dir(a.join("tool")).unwrap();
        file(&b.join("tool"), b"#!/bin/sh\necho no\n", 0o644);
        file(&c.join("tool"), b"#!/bin/sh\necho yes\n", 0o755);
        let missing = a.join("nowhere");
        let path = path_of(&[&missing, &a, &b, &c]);
        assert_eq!(program_on_path("tool", &path), Some(c.join("tool")));
        let elf = std::fs::read("/bin/true").unwrap();
        file(&b.join("tool"), &elf, 0o755);
        assert_eq!(program_on_path("tool", &path), Some(b.join("tool")));
        for d in [a, b, c] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// Whatever is not certain here is left to the start as before: a name with a slash, a folder that is not absolute before the
    /// file (empty means the child's own folder), a file `execvp` would hand to `/bin/sh`, no file at all.
    #[test]
    fn what_is_not_certain_is_left_as_it_is() {
        let d = folder("d");
        file(&d.join("tool"), b"#!/bin/sh\necho yes\n", 0o755);
        file(&d.join("bare"), b"echo through sh\n", 0o755);
        let at = path_of(&[&d]);
        assert_eq!(program_on_path("tool", &at), Some(d.join("tool")));
        assert_eq!(program_on_path("./tool", &at), None);
        assert_eq!(program_on_path("", &at), None);
        assert_eq!(program_on_path("bare", &at), None);
        assert_eq!(program_on_path("absent", &at), None);
        for before in [OsStr::new(""), OsStr::new("rel")] {
            let mut p = before.to_os_string();
            p.push(":");
            p.push(&d);
            assert_eq!(program_on_path("tool", &p), None, "{before:?}");
        }
        // A folder that is not absolute after the file found does not matter: `execvp` stops at the first.
        let mut p = d.clone().into_os_string();
        p.push(":rel");
        assert_eq!(program_on_path("tool", &p), Some(d.join("tool")));
        let _ = std::fs::remove_dir_all(d);
    }

    /// The command keeps the bare name as the program's `argv[0]` and runs the file found.
    #[test]
    fn the_command_keeps_the_name_as_argv0() {
        let path = path_of(&[Path::new("/usr/bin"), Path::new("/bin")]);
        let out = crate::command("cat", Some(&path))
            .arg("/proc/self/cmdline")
            .env_clear()
            .env("PATH", &path)
            .output()
            .unwrap();
        assert_eq!(out.stdout, b"cat\0/proc/self/cmdline\0");
        assert!(program_on_path("cat", &path).is_some());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod open_pty_tests {
    use std::os::fd::AsRawFd;

    /// Both sides are close-on-exec from their creation, the slave is the master's own terminal, and it has the size asked for.
    #[test]
    fn a_new_pair_is_close_on_exec_from_its_creation_and_sized() {
        let ws = crate::unix::winsize(132, 43);
        let (master, slave) = super::open_pty(&ws).unwrap().expect("TIOCGPTPEER");
        for fd in [&master, &slave] {
            // SAFETY: plain fcntl on a descriptor the test owns.
            let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFD) };
            assert_eq!(flags & libc::FD_CLOEXEC, libc::FD_CLOEXEC);
        }
        // SAFETY: plain query on a descriptor the test owns.
        assert_eq!(unsafe { libc::isatty(slave.as_raw_fd()) }, 1);
        let mut got = crate::unix::winsize(0, 0);
        // SAFETY: an ioctl on the test's slave with a valid out pointer.
        assert_eq!(
            unsafe { libc::ioctl(slave.as_raw_fd(), libc::TIOCGWINSZ as _, &mut got) },
            0
        );
        assert_eq!((got.ws_col, got.ws_row), (132, 43));
        // What is written on the slave is read on the master: they are one terminal.
        // SAFETY: plain write and read on the test's descriptors with valid buffers.
        unsafe {
            assert_eq!(libc::write(slave.as_raw_fd(), b"x".as_ptr().cast(), 1), 1);
            let mut b = [0u8; 8];
            assert!(libc::read(master.as_raw_fd(), b.as_mut_ptr().cast(), b.len()) >= 1);
            assert_eq!(b[0], b'x');
        }
    }
}

/// ADR-0048 Amendment F: where [`crate::find_desktop_app`] looks on Linux, from the environment (`HOME`, `XDG_DATA_HOME`, `XDG_DATA_DIRS`,
/// `PATH`), so the tests can give their own.
pub(crate) struct DesktopAppPlaces {
    pub home: Option<PathBuf>,
    pub data_home: Option<PathBuf>,
    pub data_dirs: Option<std::ffi::OsString>,
    pub path: Option<std::ffi::OsString>,
}

impl DesktopAppPlaces {
    pub(crate) fn from_env() -> Self {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
        DesktopAppPlaces {
            home: var("HOME").map(PathBuf::from),
            data_home: var("XDG_DATA_HOME").map(PathBuf::from),
            data_dirs: var("XDG_DATA_DIRS"),
            path: var("PATH"),
        }
    }
}

/// The names the app's `.desktop` entry has: the `.deb`'s (named for the app), the app's identifier, and the one an AppImage
/// integration writes (`appimagekit_<hash>-Agora.desktop`).
fn is_app_entry_name(name: &str) -> bool {
    matches!(
        name,
        "Agora.desktop" | "agora-desktop.desktop" | "dev.agora.desktop.desktop"
    ) || (name.starts_with("appimagekit_") && name.ends_with("-Agora.desktop"))
}

/// The installed desktop app (ADR-0048 Amendment F): the newest `Agora*.AppImage` in `~/.local/bin`, then in `~/Applications`, then the
/// program a `.desktop` entry named for the app starts (in `XDG_DATA_HOME`, then each of `XDG_DATA_DIRS`, the `.deb`'s included). Only a
/// file this process may run counts; a bare `Exec` name is looked up on `PATH`. The `agora` command itself is never taken for the app.
pub(crate) fn find_desktop_app(at: &DesktopAppPlaces) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let runnable = |p: &std::path::Path| {
        fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if let Some(home) = &at.home {
        for dir in [home.join(".local/bin"), home.join("Applications")] {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            let newest = entries
                .flatten()
                .filter(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    (name.starts_with("Agora") || name.starts_with("agora-desktop"))
                        && name.ends_with(".AppImage")
                })
                .map(|e| e.path())
                .filter(|p| runnable(p))
                .max_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok());
            if newest.is_some() {
                return newest;
            }
        }
    }
    let data_home = at
        .data_home
        .clone()
        .filter(|p| p.is_absolute())
        .or_else(|| at.home.as_ref().map(|h| h.join(".local/share")));
    let data_dirs = at
        .data_dirs
        .clone()
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let dirs = data_home
        .into_iter()
        .chain(std::env::split_paths(&data_dirs).filter(|p| p.is_absolute()))
        .map(|d| d.join("applications"));
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut names: Vec<_> = entries
            .flatten()
            .filter(|e| is_app_entry_name(&e.file_name().to_string_lossy()))
            .map(|e| e.path())
            .collect();
        names.sort();
        for entry in names {
            let Some(program) = fs::read_to_string(&entry)
                .ok()
                .and_then(|text| desktop_entry_program(&text))
            else {
                continue;
            };
            let file = if program.starts_with('/') {
                Some(PathBuf::from(&program)).filter(|p| runnable(p))
            } else {
                at.path
                    .as_deref()
                    .and_then(|path| program_on_path(&program, path))
            };
            if let Some(file) = file.filter(|f| f.file_name() != Some("agora".as_ref())) {
                return Some(file);
            }
        }
    }
    None
}

/// The program of a `.desktop` file's `[Desktop Entry]` `Exec` line: its first word, unquoted. `None` for an entry without one, and for
/// an `env VAR=… program` or a field code (`%U`) in its place, which `agora` does not try to read.
fn desktop_entry_program(text: &str) -> Option<String> {
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        let Some(exec) = line.strip_prefix("Exec=").filter(|_| in_entry) else {
            continue;
        };
        let exec = exec.trim_start();
        let program = match exec.strip_prefix('"') {
            Some(rest) => rest.split('"').next()?,
            None => exec.split_whitespace().next()?,
        };
        if program.is_empty() || program.starts_with('%') || program == "env" {
            return None;
        }
        return Some(program.to_string());
    }
    None
}

/// The most of a dpkg file list or of its status file read here: a status file is a few MiB on a desktop system.
const DPKG_LIST_MAX: u64 = 4 << 20;
const DPKG_STATUS_MAX: u64 = 64 << 20;

/// A version as a release names it (`0.3.61`, `0.4.0-rc.1`): it starts with a digit and holds only letters, digits, `.`, `-` and `+`.
fn plain_version(v: &str) -> Option<String> {
    let plain = (1..=32).contains(&v.len())
        && v.starts_with(|c: char| c.is_ascii_digit())
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'));
    plain.then(|| v.to_string())
}

/// t-4396 on Linux: the installed desktop app's version, where it says one. An AppImage named as Tauri builds it
/// (`Agora_0.3.61_amd64.AppImage` or `agora-desktop_0.3.61_amd64.AppImage`) has it in its name. The release's own name
/// (`agora-desktop-linux-x86_64.AppImage`) has none, and its
/// packed `.desktop` entry would need its squashfs opened, so it gives nothing. A program the `.deb` installed gives the version dpkg
/// (at `dpkg`, `/var/lib/dpkg`) records for the installed package (`agora` or `agora-desktop`) whose file list holds that program.
/// Nothing on any doubt: `agora update` then names the installer as it did before.
pub(crate) fn desktop_app_version(app: &std::path::Path, dpkg: &std::path::Path) -> Option<String> {
    use std::io::{BufRead, Read};
    let name = app.file_name()?.to_str()?;
    if let Some(stem) = name.strip_suffix(".AppImage") {
        let rest = stem
            .strip_prefix("Agora_")
            .or_else(|| stem.strip_prefix("agora-desktop_"))?;
        return plain_version(rest.split('_').next()?);
    }
    let program = app.to_str()?;
    let lists = |package: &str| {
        let info = dpkg.join("info");
        let names = [
            format!("{package}.list"),
            format!("{package}:{}.list", dpkg_arch()),
        ];
        names.into_iter().any(|n| {
            fs::File::open(info.join(n)).is_ok_and(|f| {
                io::BufReader::new(f.take(DPKG_LIST_MAX))
                    .split(b'\n')
                    .map_while(Result::ok)
                    .any(|l| l == program.as_bytes())
            })
        })
    };
    let package = ["agora", "agora-desktop"].into_iter().find(|p| lists(p))?;
    let status = fs::File::open(dpkg.join("status")).ok()?;
    // One stanza at a time: its package, whether it is installed, and its version.
    let (mut this, mut installed, mut version) = (false, false, None::<String>);
    // Read as bytes: a package's description may hold text that is not UTF-8, and the fields read here are ASCII.
    for line in io::BufReader::new(status.take(DPKG_STATUS_MAX)).split(b'\n') {
        let line = line.ok()?;
        let line = String::from_utf8_lossy(&line);
        if line.is_empty() {
            if this {
                break;
            }
            (installed, version) = (false, None);
            continue;
        }
        if let Some(p) = line.strip_prefix("Package: ") {
            this = p.trim() == package;
        } else if let Some(st) = line.strip_prefix("Status: ") {
            installed = st.trim() == "install ok installed";
        } else if let Some(v) = line.strip_prefix("Version: ") {
            version = Some(v.trim().to_string());
        }
    }
    if !(this && installed) {
        return None;
    }
    // An epoch (`1:`) is dpkg's ordering only; the release's version is what follows it.
    let v = version?;
    plain_version(v.split_once(':').map_or(v.as_str(), |(_, rest)| rest))
}

/// dpkg's name for this machine's architecture, as a multi-arch file list carries it (`agora:amd64.list`).
fn dpkg_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "i386",
        other => other,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod desktop_app_tests {
    use super::{desktop_entry_program, find_desktop_app, DesktopAppPlaces};
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    fn dir(tag: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("agora-desktop-app-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn program(path: &Path, mode: u32) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"\x7fELF and the rest").unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    fn places(home: &Path) -> DesktopAppPlaces {
        DesktopAppPlaces {
            home: Some(home.to_path_buf()),
            data_home: None,
            data_dirs: Some(home.join("share").into_os_string()),
            path: Some(home.join("bin").into_os_string()),
        }
    }

    #[test]
    fn the_appimage_in_the_home_folder_comes_first_and_the_newest_of_them() {
        let home = dir("appimage");
        assert_eq!(find_desktop_app(&places(&home)), None);
        let old = home.join(".local/bin/Agora_0.3.59_amd64.AppImage");
        program(&old, 0o755);
        std::thread::sleep(std::time::Duration::from_millis(20));
        let new = home.join(".local/bin/Agora_0.3.60_amd64.AppImage");
        program(&new, 0o755);
        // One that may not be run, and a file of another name, are passed over.
        program(&home.join(".local/bin/Agora_0.3.61_amd64.AppImage"), 0o644);
        program(&home.join(".local/bin/Other.AppImage"), 0o755);
        assert_eq!(find_desktop_app(&places(&home)), Some(new.clone()));
        // ~/Applications only when ~/.local/bin has none.
        program(&home.join("Applications/Agora.AppImage"), 0o755);
        assert_eq!(find_desktop_app(&places(&home)), Some(new));
        std::fs::remove_dir_all(home.join(".local/bin")).unwrap();
        assert_eq!(
            find_desktop_app(&places(&home)),
            Some(home.join("Applications/Agora.AppImage"))
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_desktop_entry_named_for_the_app_names_its_program() {
        let home = dir("entry");
        let apps = home.join("share/applications");
        std::fs::create_dir_all(&apps).unwrap();
        // The .deb's entry starts a bare name, looked up on PATH.
        std::fs::write(
            apps.join("Agora.desktop"),
            "[Desktop Entry]\nName=Agora\nExec=agora-desktop %U\n",
        )
        .unwrap();
        assert_eq!(find_desktop_app(&places(&home)), None, "not on PATH yet");
        program(&home.join("bin/agora-desktop"), 0o755);
        assert_eq!(
            find_desktop_app(&places(&home)),
            Some(home.join("bin/agora-desktop"))
        );
        // The user's own entry (XDG_DATA_HOME, else ~/.local/share) comes before the system's, with a quoted absolute path.
        let mine = home.join("opt/Agora App/agora");
        program(&home.join("opt/Agora App/agora-desktop"), 0o755);
        std::fs::create_dir_all(home.join(".local/share/applications")).unwrap();
        std::fs::write(
            home.join(".local/share/applications/agora-desktop.desktop"),
            format!(
                "[Desktop Entry]\nExec=\"{}\" --safe\n",
                home.join("opt/Agora App/agora-desktop").display()
            ),
        )
        .unwrap();
        assert_eq!(
            find_desktop_app(&places(&home)),
            Some(home.join("opt/Agora App/agora-desktop"))
        );
        // An entry that starts the `agora` command itself is never the app.
        program(&mine, 0o755);
        std::fs::write(
            home.join(".local/share/applications/agora-desktop.desktop"),
            format!("[Desktop Entry]\nExec={} desktop\n", mine.display()),
        )
        .unwrap();
        assert_eq!(
            find_desktop_app(&places(&home)),
            Some(home.join("bin/agora-desktop"))
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn only_the_desktop_entry_section_s_exec_is_read() {
        assert_eq!(
            desktop_entry_program("[Desktop Entry]\nExec=/opt/a b\n").as_deref(),
            Some("/opt/a")
        );
        assert_eq!(
            desktop_entry_program("[Desktop Action new]\nExec=/x\n[Desktop Entry]\nName=A\n"),
            None
        );
        assert_eq!(
            desktop_entry_program("[Desktop Entry]\nExec=env A=1 /x\n"),
            None
        );
        assert_eq!(desktop_entry_program("[Desktop Entry]\nExec=%U\n"), None);
        assert_eq!(
            desktop_entry_program("[Desktop Entry]\nExec=\"/opt/My App/app\" %U\n").as_deref(),
            Some("/opt/My App/app")
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod desktop_app_version_tests {
    use super::desktop_app_version;
    use std::path::{Path, PathBuf};

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "agora-desktop-version-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("info")).unwrap();
        d
    }

    #[test]
    fn an_appimage_gives_the_version_in_its_name_and_only_a_plain_one() {
        let none = Path::new("/nonexistent-dpkg");
        let at =
            |name: &str| desktop_app_version(&Path::new("/home/u/.local/bin").join(name), none);
        assert_eq!(at("Agora_0.3.61_amd64.AppImage").as_deref(), Some("0.3.61"));
        assert_eq!(
            at("Agora_0.4.0-rc.1_amd64.AppImage").as_deref(),
            Some("0.4.0-rc.1")
        );
        // find_desktop_app accepts this prefix too; its Tauri name holds the version.
        assert_eq!(
            at("agora-desktop_0.3.61_amd64.AppImage").as_deref(),
            Some("0.3.61")
        );
        assert_eq!(
            at("agora-desktop_0.4.0-rc.1_amd64.AppImage").as_deref(),
            Some("0.4.0-rc.1")
        );
        // The release's own name carries none, nor does a name with no version or an odd one.
        for name in [
            "agora-desktop-linux-x86_64.AppImage",
            "Agora_amd64.AppImage",
            "Agora__amd64.AppImage",
            "Agora_0.3.61;rm_amd64.AppImage",
            "Agora_v0.3.61_amd64.AppImage",
        ] {
            assert_eq!(at(name), None, "{name}");
        }
    }

    // The .deb's program: the version dpkg records for the installed package whose file list holds the program.
    const STATUS: &str = "Package: zlib1g\nStatus: install ok installed\nVersion: 1:1.3.dfsg-3\n\nPackage: agora\nStatus: install ok installed\nPriority: optional\nArchitecture: amd64\nVersion: 0.3.60\nDescription: Agora\n continued line\n\nPackage: other\nStatus: install ok installed\nVersion: 9.9.9\n";

    #[test]
    fn a_deb_program_gives_the_installed_version_of_the_package_that_lists_it() {
        let dpkg = dir("deb");
        let app = Path::new("/usr/bin/agora-desktop");
        assert_eq!(desktop_app_version(app, &dpkg), None, "no status, no lists");
        std::fs::write(dpkg.join("status"), STATUS).unwrap();
        assert_eq!(
            desktop_app_version(app, &dpkg),
            None,
            "no package lists the program"
        );
        std::fs::write(
            dpkg.join("info/agora.list"),
            "/.\n/usr\n/usr/bin\n/usr/bin/agora-desktop\n",
        )
        .unwrap();
        assert_eq!(desktop_app_version(app, &dpkg).as_deref(), Some("0.3.60"));
        // Another package's description in Latin-1 (not UTF-8) does not stop the read.
        let mut latin1 =
            b"Package: old\nStatus: install ok installed\nDescription: caf\xe9\n\n".to_vec();
        latin1.extend_from_slice(STATUS.as_bytes());
        std::fs::write(dpkg.join("status"), &latin1).unwrap();
        assert_eq!(
            desktop_app_version(app, &dpkg).as_deref(),
            Some("0.3.60"),
            "latin-1"
        );
        std::fs::write(dpkg.join("status"), STATUS).unwrap();
        // Another program of a package by that name is not the app's.
        assert_eq!(
            desktop_app_version(Path::new("/usr/bin/other"), &dpkg),
            None
        );
        // A package removed but for its settings is not installed.
        std::fs::write(
            dpkg.join("status"),
            STATUS.replace(
                "Package: agora\nStatus: install ok installed",
                "Package: agora\nStatus: deinstall ok config-files",
            ),
        )
        .unwrap();
        assert_eq!(desktop_app_version(app, &dpkg), None, "removed");
        // The multi-arch list name, the app's own package name, an epoch, and an odd version.
        std::fs::remove_file(dpkg.join("info/agora.list")).unwrap();
        std::fs::write(
            dpkg.join("info/agora-desktop:amd64.list"),
            "/usr/bin/agora-desktop\n",
        )
        .unwrap();
        std::fs::write(
            dpkg.join("status"),
            STATUS
                .replace("Package: agora\n", "Package: agora-desktop\n")
                .replace("Version: 0.3.60", "Version: 1:0.3.61"),
        )
        .unwrap();
        assert_eq!(desktop_app_version(app, &dpkg).as_deref(), Some("0.3.61"));
        std::fs::write(
            dpkg.join("status"),
            STATUS
                .replace("Package: agora\n", "Package: agora-desktop\n")
                .replace("Version: 0.3.60", "Version: 0.3.61 $(x)"),
        )
        .unwrap();
        assert_eq!(desktop_app_version(app, &dpkg), None, "odd");
        let _ = std::fs::remove_dir_all(&dpkg);
    }
}

/// t-4575: what `/proc/<pid>/exe` says about the program a process runs. `link` is the link's text; `running` the device and inode the
/// link leads to (the image the process runs, still there when its file was unlinked); `at_path` the device and inode of the path the
/// link names now, or `None` when nothing is there. Replaced: the path holds another file than the image, or nothing while the kernel
/// marks the link " (deleted)". Anything unknown is not a replacement.
pub(crate) fn exe_replaced(
    link: &str,
    running: Option<(u64, u64)>,
    at_path: Option<(u64, u64)>,
) -> bool {
    match (running, at_path) {
        (Some(r), Some(p)) => r != p,
        (Some(_), None) => link.ends_with(" (deleted)"),
        (None, _) => false,
    }
}

/// The path a `/proc/<pid>/exe` link names, without the kernel's " (deleted)" mark.
fn exe_path(link: &str) -> &str {
    link.strip_suffix(" (deleted)").unwrap_or(link)
}

/// [`crate::forbid_core_dumps`] on Linux: `prctl(PR_SET_DUMPABLE, 0)`.
pub(crate) fn forbid_core_dumps() -> bool {
    // SAFETY: prctl with PR_SET_DUMPABLE takes plain integers and changes only this process's flag.
    unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) == 0 }
}

/// [`crate::process_program`]: `/proc/<pid>/exe`'s target, without the kernel's ` (deleted)` mark.
pub(crate) fn process_program(pid: u32) -> Option<PathBuf> {
    let link = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    Some(PathBuf::from(exe_path(link.to_str()?)))
}

/// t-4575: whether process `pid` runs a program whose file was replaced since it started ([`crate::program_replaced`]).
pub(crate) fn program_replaced(pid: u32) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let exe = PathBuf::from(format!("/proc/{pid}/exe"));
    let Ok(link) = std::fs::read_link(&exe) else {
        return false;
    };
    let Some(link) = link.to_str() else {
        return false;
    };
    let id = |m: std::fs::Metadata| (m.dev(), m.ino());
    let running = std::fs::metadata(&exe).ok().map(id);
    let at_path = std::fs::metadata(exe_path(link)).ok().map(id);
    exe_replaced(link, running, at_path)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod program_replaced_tests {
    use super::{exe_path, exe_replaced};

    #[test]
    fn a_program_is_replaced_when_its_path_holds_another_file_or_nothing_while_marked_deleted() {
        let (old, new) = (Some((1, 10)), Some((1, 11)));
        // The same file: not replaced, also when its name happens to end like the mark.
        assert!(!exe_replaced("/usr/local/bin/agora", old, old));
        assert!(!exe_replaced("/x/agora (deleted)", old, old));
        // An update renamed a new file over it: another inode at the path, and the kernel marks the old one deleted.
        assert!(exe_replaced("/usr/local/bin/agora (deleted)", old, new));
        // The file was removed and nothing put back.
        assert!(exe_replaced("/usr/local/bin/agora (deleted)", old, None));
        // Missing but not marked (a path the node cannot see from its namespace): not said.
        assert!(!exe_replaced("/usr/local/bin/agora", old, None));
        // The process itself cannot be read: not said.
        assert!(!exe_replaced("/usr/local/bin/agora (deleted)", None, new));
        assert_eq!(exe_path("/a/b (deleted)"), "/a/b");
        assert_eq!(exe_path("/a/b"), "/a/b");
    }

    /// The real case without root: a copy of a shell runs (waiting on its input; a shell keeps working under any name, where a
    /// multi-call program such as uutils' `sleep` does not), then a new copy is renamed over its path, as an update does.
    #[test]
    fn a_running_copy_is_replaced_once_a_new_file_is_renamed_over_its_path() {
        let dir = std::env::temp_dir().join(format!("agora-replaced-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let prog = dir.join("prog");
        std::fs::copy("/bin/sh", &prog).unwrap();
        let mut child = crate::busy::retry(|| {
            std::process::Command::new(&prog)
                .args(["-c", "read x"])
                .stdin(std::process::Stdio::piped())
                .spawn()
        })
        .unwrap();
        let pid = child.id();
        // Its exe link can lag the exec for an instant.
        let wait = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::fs::read_link(format!("/proc/{pid}/exe")).map_or(true, |l| l != prog) {
            assert!(std::time::Instant::now() < wait, "the copy never ran");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!crate::program_replaced(pid), "before the update");
        let next = dir.join("prog.new");
        std::fs::copy("/bin/sh", &next).unwrap();
        std::fs::rename(&next, &prog).unwrap();
        assert!(
            crate::program_replaced(pid),
            "after a new file took its path"
        );
        // A pid that runs nothing is not said to be replaced.
        let _ = child.kill();
        let _ = child.wait();
        assert!(!crate::program_replaced(pid));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ----- ADR-0160 Amendment A (t-6584 step 2): the holder starts the confining step from the node's image -----

/// Whether `fd` may be run as the step: a regular file with an execute bit (the `exec` decides the rest).
pub(crate) fn step_image(fd: std::os::fd::RawFd) -> bool {
    // SAFETY: an all-zero `stat` is a valid value for `fstat` to fill.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `fstat` on a descriptor the caller holds, into a live `stat`.
    let ok = unsafe { libc::fstat(fd, &mut st) } == 0;
    ok && st.st_mode & libc::S_IFMT == libc::S_IFREG && st.st_mode & 0o111 != 0
}

/// Whether `fd` is a pseudo-terminal master: only a master answers `TIOCGPTN`.
pub(crate) fn pty_master(fd: std::os::fd::RawFd) -> bool {
    let mut n: libc::c_uint = 0;
    // SAFETY: `TIOCGPTN` writes one `c_uint` into a live one; on anything but a master it fails and writes nothing.
    unsafe { libc::ioctl(fd, libc::TIOCGPTN as _, &mut n) == 0 }
}

/// A FIFO's end: `Some(true)` open for writing only, `Some(false)` for reading only, `None` for anything else.
pub(crate) fn fifo_end(fd: std::os::fd::RawFd) -> Option<bool> {
    // SAFETY: an all-zero `stat` is a valid value for `fstat` to fill.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `fstat` on a descriptor the caller holds, into a live `stat`.
    if unsafe { libc::fstat(fd, &mut st) } != 0 || st.st_mode & libc::S_IFMT != libc::S_IFIFO {
        return None;
    }
    // SAFETY: F_GETFL on a descriptor the caller holds.
    match unsafe { libc::fcntl(fd, libc::F_GETFL) } {
        f if f < 0 => None,
        f if f & libc::O_ACCMODE == libc::O_WRONLY => Some(true),
        f if f & libc::O_ACCMODE == libc::O_RDONLY => Some(false),
        _ => None,
    }
}

/// Starts `agora start-step` from `image`, the node's own program sent as a descriptor, with `socket` as its standard input, an empty
/// environment (but for [`crate::unix::pass_given_files`]), and its standard output and error on `/dev/null`, as the node's own start runs the step ([`crate::linuxstep::start`]).
/// It runs by the path `/proc/self/fd/N`: std's spawn then returns the `Child` and reports an `exec` that failed, and AppArmor's
/// profile attaches by the file as it does to an `execveat` of it (measured on gmktec, 2026-12-16). Every descriptor from 3 is marked
/// close-on-exec in the child, so the step gets 0, 1 and 2 only; the step makes its own session in both modes, so none is made here. Like a held terminal (ADR-0079 decision 8) it gets `SIGHUP` when the thread that started it ends: call this from the
/// holder's own thread. A holder that ended before the signal was set is caught by `getppid`.
pub(crate) fn start_step_from_image(
    image: std::os::fd::RawFd,
    socket: std::os::fd::OwnedFd,
) -> io::Result<std::process::Child> {
    use std::os::unix::process::CommandExt;
    let path = format!("/proc/self/fd/{image}");
    // SAFETY: `getpid` has no preconditions.
    let parent = unsafe { libc::getpid() };
    let mut cmd = std::process::Command::new(path);
    cmd.arg0("agora")
        .arg(crate::START_STEP_ARG)
        .env_clear()
        .stdin(std::process::Stdio::from(socket))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // SAFETY: runs between fork and exec and calls only the descriptor marking (fcntl), `prctl` and `getppid`, all
    // async-signal-safe; it touches no memory.
    unsafe {
        cmd.pre_exec(move || {
            // Whatever a careless starter left open in the holder (not close-on-exec) never reaches the step; the image is run by
            // its `/proc/self/fd` path, which `exec` resolves before it closes anything.
            crate::unix::cloexec_from(3);
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGHUP, 0, 0, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::getppid() != parent {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
    crate::unix::pass_given_files(&mut cmd);
    cmd.spawn()
}

/// ADR-0160 Amendment A (t-6584 step 4): whether the process `pid` the holder (`holder`) answered for a confined start is that start's
/// agent, confined as planned, before the node reports it confined: its parent is the holder, `NoNewPrivs` is set, and, when
/// `namespaces` were planned, its user and mount namespaces are not this process's. Its start time is read before and after every
/// other read, so a process number reused meanwhile is caught.
pub(crate) fn confined_as_planned(pid: u32, holder: u32, namespaces: bool) -> bool {
    let Some(start) = start_time(pid) else {
        return false;
    };
    let Ok(status) = fs::read_to_string(format!("/proc/{pid}/status")) else {
        return false;
    };
    let field = |name: &str| {
        status
            .lines()
            .find_map(|l| l.strip_prefix(name))
            .map(str::trim)
    };
    if field("PPid:").and_then(|p| p.parse::<u32>().ok()) != Some(holder)
        || field("NoNewPrivs:") != Some("1")
    {
        return false;
    }
    if namespaces {
        for ns in ["user", "mnt"] {
            let theirs = fs::read_link(format!("/proc/{pid}/ns/{ns}"));
            let ours = fs::read_link(format!("/proc/self/ns/{ns}"));
            match (theirs, ours) {
                (Ok(t), Ok(o)) if t != o => {}
                _ => return false,
            }
        }
    }
    start_time(pid) == Some(start)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod offline_tests {
    use std::path::PathBuf;
    use std::process::Command;

    /// The system's folders, so a confined shell and Python can run; nothing is writable.
    fn sandbox(offline: bool) -> crate::Sandbox {
        crate::Sandbox {
            read: ["/usr", "/bin", "/lib", "/lib64", "/etc"]
                .into_iter()
                .map(PathBuf::from)
                .collect(),
            offline,
            ..Default::default()
        }
    }

    /// Whether `argv` run under `sb` exits 0.
    fn runs(sb: &crate::Sandbox, argv: &[&str]) -> bool {
        let mut cmd = Command::new(argv[0]);
        cmd.args(&argv[1..]);
        crate::confine_command(&mut cmd, sb).unwrap();
        cmd.stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    }

    /// t-10728 (ADR-0047 `worktree-offline`): on Landlock ABI 4 or newer a confined process connects to no TCP port, this machine's
    /// included (the kernel's rules name ports, not addresses), and binds none; without `offline` the same process connects. A socket
    /// that listens without `bind` is given a port without Landlock's check (measured on Linux 7.0): the residual T8 names.
    /// Other sockets are refused by a seccomp filter (below). Skipped below ABI 4, where the level is refused.
    #[test]
    fn an_offline_process_connects_to_and_binds_no_tcp_port() {
        if !super::refuses_network() {
            eprintln!("skipped: this kernel has no Landlock network rights (ABI 4)");
            assert!(super::ruleset(&sandbox(true), None, None).is_err());
            return;
        }
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let connect = format!("exec 3<>/dev/tcp/127.0.0.1/{port}");
        let connect = ["/bin/bash", "-c", connect.as_str()];
        assert!(
            runs(&sandbox(false), &connect),
            "a confined process without offline connects (the control)"
        );
        assert!(
            !runs(&sandbox(true), &connect),
            "an offline process connected to localhost"
        );
        // Listening needs a program that makes sockets itself.
        let Some(python) = python() else {
            eprintln!("partly skipped: no python3 to try listening");
            return;
        };
        let listen = [
            python,
            "-c",
            "import socket; socket.socket().bind(('127.0.0.1', 0))",
        ];
        assert!(runs(&sandbox(false), &listen));
        assert!(
            !runs(&sandbox(true), &listen),
            "an offline process listened on a port"
        );
    }

    /// Python where there is one: these probes make sockets themselves.
    fn python() -> Option<&'static str> {
        ["/usr/bin/python3", "/bin/python3"]
            .into_iter()
            .find(|p| std::path::Path::new(p).exists())
    }

    /// t-12328: Landlock has no right for any socket but TCP, so `worktree-offline` also refuses, through a seccomp filter, every
    /// network socket that is not a TCP one, and `io_uring` (which makes sockets the filter never sees). Each probe runs without
    /// `offline` first, the control: a kind this machine cannot make at all (no SCTP or vsock module, io_uring switched off, ICMP
    /// sockets not allowed to this group) is skipped rather than counted.
    #[test]
    fn an_offline_process_makes_no_network_socket_but_a_tcp_one() {
        if !super::refuses_network() {
            eprintln!("skipped: this kernel has no Landlock network rights (ABI 4)");
            return;
        }
        let Some(python) = python() else {
            eprintln!("skipped: no python3 to make sockets");
            return;
        };
        let probes = [
            (
                "UDP over IPv4",
                "import socket; socket.socket(socket.AF_INET, socket.SOCK_DGRAM).sendto(b'x', ('127.0.0.1', 9))",
            ),
            (
                "UDP over IPv6",
                "import socket; socket.socket(socket.AF_INET6, socket.SOCK_DGRAM)",
            ),
            (
                "a UDP socket asked for by its protocol",
                "import socket; socket.socket(socket.AF_INET, socket.SOCK_DGRAM, socket.IPPROTO_UDP)",
            ),
            (
                "an ICMP (ping) socket",
                "import socket; socket.socket(socket.AF_INET, socket.SOCK_DGRAM, socket.IPPROTO_ICMP)",
            ),
            (
                "a raw socket",
                "import socket; socket.socket(socket.AF_INET, socket.SOCK_RAW, socket.IPPROTO_ICMP)",
            ),
            (
                "a stream socket of another protocol (SCTP)",
                "import socket; socket.socket(socket.AF_INET, socket.SOCK_STREAM, 132)",
            ),
            (
                "a multipath TCP socket",
                "import socket; socket.socket(socket.AF_INET, socket.SOCK_STREAM, 262)",
            ),
            (
                "a packet socket",
                "import socket; socket.socket(17, socket.SOCK_DGRAM, 0)",
            ),
            (
                "a vsock socket (to a virtual machine's host)",
                "import socket; socket.socket(40, socket.SOCK_STREAM)",
            ),
            (
                "a UDP socket whose family has other bits above the low 32",
                "import ctypes, os, socket; l = ctypes.CDLL(None, use_errno=True); \
                 nr = {'x86_64': 41, 'aarch64': 198}[os.uname().machine]; \
                 fd = l.syscall(ctypes.c_long(nr), ctypes.c_long((7 << 32) | socket.AF_INET), \
                 ctypes.c_long(socket.SOCK_DGRAM), ctypes.c_long(0)); \
                 assert fd >= 0, os.strerror(ctypes.get_errno())",
            ),
            (
                "an io_uring",
                "import ctypes, os; l = ctypes.CDLL(None, use_errno=True); p = ctypes.create_string_buffer(120); \
                 fd = l.syscall(425, 1, p); assert fd >= 0, os.strerror(ctypes.get_errno())",
            ),
        ];
        let mut tried = 0;
        for (what, code) in probes {
            let argv = [python, "-c", code];
            if !runs(&sandbox(false), &argv) {
                eprintln!("not tried: {what} cannot be made on this machine");
                continue;
            }
            tried += 1;
            assert!(
                !runs(&sandbox(true), &argv),
                "an offline process made {what}"
            );
        }
        assert!(tried >= 3, "only {tried} probes could be tried");
        // What stays: a TCP socket (Landlock refuses its connection and its port), unix sockets (the agent's own mesh socket, a
        // local model's) and netlink (the machine's addresses and routes; it reaches no other machine).
        for (what, code) in [
            (
                "a TCP socket",
                "import socket; socket.socket(socket.AF_INET, socket.SOCK_STREAM, socket.IPPROTO_TCP); \
                 socket.socket(socket.AF_INET6, socket.SOCK_STREAM)",
            ),
            (
                "a unix socket pair and datagram",
                "import socket; socket.socketpair(); socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)",
            ),
            (
                "a netlink socket",
                "import socket; socket.socket(socket.AF_NETLINK, socket.SOCK_RAW, 0)",
            ),
            (
                // glibc sorts the answers through a UDP socket it connects; refused, it must fall back, not fail.
                "a lookup of localhost",
                "import socket; assert socket.getaddrinfo('localhost', 80, type=socket.SOCK_STREAM)",
            ),
        ] {
            assert!(
                runs(&sandbox(true), &[python, "-c", code]),
                "an offline process could not make {what}"
            );
        }
    }

    /// t-12328 (agent-249's S2): the filter's answer for each call, read by a small classic-BPF interpreter over `seccomp_data` (no
    /// kernel, no rights), so the kinds this machine cannot make (raw and packet sockets need a capability) are checked too.
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    fn verdict(prog: &[libc::sock_filter], arch: u32, nr: u32, args: [u64; 3]) -> u32 {
        let mut data = Vec::new();
        data.extend(nr.to_le_bytes());
        data.extend(arch.to_le_bytes());
        data.extend(0u64.to_le_bytes());
        for a in args.into_iter().chain([0, 0, 0]) {
            data.extend(a.to_le_bytes());
        }
        let (mut pc, mut acc) = (0usize, 0u32);
        loop {
            let i = prog[pc];
            let code = u32::from(i.code);
            pc += 1;
            match code {
                c if c == libc::BPF_LD | libc::BPF_W | libc::BPF_ABS => {
                    let at = i.k as usize;
                    acc = u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
                }
                c if c == libc::BPF_ALU | libc::BPF_AND | libc::BPF_K => acc &= i.k,
                c if c == libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K => {
                    pc += usize::from(if acc == i.k { i.jt } else { i.jf });
                }
                c if c == libc::BPF_JMP | libc::BPF_JGE | libc::BPF_K => {
                    pc += usize::from(if acc >= i.k { i.jt } else { i.jf });
                }
                c if c == libc::BPF_RET | libc::BPF_K => return i.k,
                other => panic!("an instruction the filter should not hold: {other:#x}"),
            }
        }
    }

    #[test]
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    fn the_offline_filter_answers_every_kind_of_call_as_decided() {
        let prog = super::offline_filter().expect("a filter for this architecture");
        let native = super::AUDIT_ARCH_NATIVE;
        let allow = libc::SECCOMP_RET_ALLOW;
        let deny = libc::SECCOMP_RET_ERRNO | libc::EACCES as u32;
        let kill = libc::SECCOMP_RET_KILL_PROCESS;
        let socket = libc::SYS_socket as u32;
        let pair = libc::SYS_socketpair as u32;
        let (inet, inet6, unix) = (
            libc::AF_INET as u64,
            libc::AF_INET6 as u64,
            libc::AF_UNIX as u64,
        );
        let (stream, dgram, raw) = (
            libc::SOCK_STREAM as u64,
            libc::SOCK_DGRAM as u64,
            libc::SOCK_RAW as u64,
        );
        let flags = (libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC) as u64;
        let high = 7u64 << 32;
        let cases: &[(&str, u32, u32, [u64; 3], u32)] = &[
            ("a TCP socket", native, socket, [inet, stream, 0], allow),
            (
                "a TCP socket by name, with flags",
                native,
                socket,
                [inet6, stream | flags, 6],
                allow,
            ),
            (
                "a TCP socket with high bits in every argument",
                native,
                socket,
                [inet | high, stream | high, high],
                allow,
            ),
            ("a unix socket", native, socket, [unix, stream, 0], allow),
            (
                "a unix socket with high bits",
                native,
                socket,
                [unix | high, dgram, 0],
                allow,
            ),
            (
                "a netlink socket",
                native,
                socket,
                [libc::AF_NETLINK as u64, raw, 0],
                allow,
            ),
            ("a unix socket pair", native, pair, [unix, stream, 0], allow),
            ("UDP", native, socket, [inet, dgram, 0], deny),
            (
                "UDP over IPv6 with flags",
                native,
                socket,
                [inet6, dgram | flags, 17],
                deny,
            ),
            (
                "UDP hidden behind high bits",
                native,
                socket,
                [inet | high, dgram, 0],
                deny,
            ),
            ("ICMP", native, socket, [inet, dgram, 1], deny),
            ("raw", native, socket, [inet, raw, 1], deny),
            ("SCTP", native, socket, [inet, stream, 132], deny),
            ("multipath TCP", native, socket, [inet6, stream, 262], deny),
            (
                "TCP asked for with UDP's number",
                native,
                socket,
                [inet, stream, 17],
                deny,
            ),
            (
                "a sequenced-packet IP socket",
                native,
                socket,
                [inet, libc::SOCK_SEQPACKET as u64, 0],
                deny,
            ),
            (
                "a packet socket",
                native,
                socket,
                [libc::AF_PACKET as u64, raw, 0],
                deny,
            ),
            (
                "a vsock socket",
                native,
                socket,
                [libc::AF_VSOCK as u64, stream, 0],
                deny,
            ),
            (
                "a bluetooth socket",
                native,
                socket,
                [libc::AF_BLUETOOTH as u64, stream, 0],
                deny,
            ),
            ("an IP socket pair", native, pair, [inet, dgram, 0], deny),
            (
                "io_uring",
                native,
                libc::SYS_io_uring_setup as u32,
                [1, 0, 0],
                deny,
            ),
            (
                "any other call",
                native,
                libc::SYS_getpid as u32,
                [0, 0, 0],
                allow,
            ),
            (
                "another architecture's call",
                native ^ 0x8000_0000,
                libc::SYS_getpid as u32,
                [0, 0, 0],
                kill,
            ),
            (
                "another architecture's socket",
                native ^ 0x8000_0000,
                socket,
                [inet, stream, 0],
                kill,
            ),
        ];
        for (what, arch, nr, args, want) in cases {
            assert_eq!(verdict(&prog, *arch, *nr, *args), *want, "{what}");
        }
        #[cfg(target_arch = "x86_64")]
        for nr in [
            0x4000_0000 | socket,
            0x4000_0000 | libc::SYS_getpid as u32,
            u32::MAX,
        ] {
            assert_eq!(
                verdict(&prog, native, nr, [inet, stream, 0]),
                kill,
                "x32 call {nr:#x}"
            );
        }
        // Every jump lands inside the program, and it ends in an answer.
        for (at, i) in prog
            .iter()
            .enumerate()
            .filter(|(_, i)| u32::from(i.code) & 0x07 == libc::BPF_JMP)
        {
            assert!(
                at + 1 + usize::from(i.jt.max(i.jf)) < prog.len(),
                "jump at {at}"
            );
        }
        assert_eq!(
            u32::from(prog[prog.len() - 1].code),
            libc::BPF_RET | libc::BPF_K
        );
    }

    /// t-12328: an offline ruleset handed to the start step (ADR-0160) as its parts comes back with its socket filter, and a ruleset
    /// that is not offline without one, with the same file rights either way.
    #[test]
    fn an_offline_ruleset_keeps_its_socket_filter_through_the_start_steps_plan() {
        if !super::refuses_network() {
            eprintln!("skipped: this machine cannot keep a process off the network");
            return;
        }
        for offline in [true, false] {
            let made = super::ruleset(&sandbox(offline), None, None).unwrap();
            assert_eq!(made.filter.is_some(), offline);
            let (fd, handled) = made.parts();
            let back =
                super::Ruleset::from_parts(fd.try_clone_to_owned().unwrap(), handled).unwrap();
            assert_eq!(back.filter.is_some(), offline);
            assert_eq!(back.handled, made.handled);
            assert_eq!(back.parts().1, handled);
        }
    }

    /// t-12328 (agent-249): an x32 call (x86_64 only; most kernels have no x32 and answer it `ENOSYS`) ends an offline process,
    /// rather than being refused, so a program of another ABI cannot spin on refused calls; without `offline` it is only answered.
    #[test]
    #[cfg(target_arch = "x86_64")]
    fn an_offline_process_that_makes_an_x32_call_is_ended() {
        if !super::refuses_network() {
            eprintln!("skipped: this machine cannot keep a process off the network");
            return;
        }
        let Some(python) = python() else {
            eprintln!("skipped: no python3 to make the call");
            return;
        };
        let code = "import ctypes; ctypes.CDLL(None).syscall(ctypes.c_long(0x40000000 | 39))";
        assert!(runs(&sandbox(false), &[python, "-c", code]));
        let mut cmd = Command::new(python);
        cmd.args(["-c", code]);
        crate::confine_command(&mut cmd, &sandbox(true)).unwrap();
        let status = cmd.status().unwrap();
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(libc::SIGSYS), "{status:?}");
    }

    /// t-12834 (ADR-0083): the right to reach a unix socket by its path is handled from Landlock ABI 9 and only for a start that
    /// confines its sockets; before that a ruleset is what it was.
    #[test]
    fn path_sockets_are_confined_from_landlock_9_and_only_when_asked() {
        let ten_abis = |confine| (1..=10).map(move |abi| super::handled_fs(abi, confine));
        let first = super::ALL_FS;
        let moved = first | super::REFER_FS;
        let cut = moved | super::TRUNCATE_FS;
        let old = [first, moved, cut, cut, cut, cut, cut, cut];
        let with = cut | super::RESOLVE_UNIX_FS;
        assert_eq!(
            ten_abis(true).collect::<Vec<_>>(),
            [old.as_slice(), &[with, with]].concat()
        );
        assert_eq!(
            ten_abis(false).collect::<Vec<_>>(),
            [old.as_slice(), &[cut, cut]].concat()
        );
        assert_eq!(super::RESOLVE_UNIX_FS, 0x1_0000);
    }

    /// t-12834: on such a kernel a confined process reaches a socket file below `sockets` and one it made itself, and not another one,
    /// though it may write in that one's folder. Elsewhere it reaches all three.
    #[test]
    fn a_write_grant_does_not_open_the_sockets_in_it() {
        if !super::sandbox_supported() {
            eprintln!("skipped: no Landlock");
            return;
        }
        let Some(python) = python() else {
            eprintln!("skipped: no python3 to make sockets");
            return;
        };
        let dir = std::env::temp_dir().join(format!("agora-path-sockets-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("given")).unwrap();
        let listen = |p: &str| std::os::unix::net::UnixListener::bind(dir.join(p)).unwrap();
        let (_given, _other) = (listen("given/s"), listen("other"));
        let mut sb = sandbox(false);
        sb.confine_sockets = true;
        sb.write = vec![dir.clone()];
        sb.sockets = vec![dir.join("given")];
        let connects = |before: &str, p: &str| {
            let code = format!(
                "import socket\n{before}\nsocket.socket(socket.AF_UNIX).connect({:?})",
                dir.join(p).to_str().unwrap()
            );
            runs(&sb, &[python, "-c", code.as_str()])
        };
        let own = format!(
            "l = socket.socket(socket.AF_UNIX); l.bind({:?}); l.listen()",
            dir.join("own").to_str().unwrap()
        );
        assert!(connects("", "given/s"));
        assert!(connects(&own, "own"));
        assert_eq!(connects("", "other"), !super::refuses_path_sockets());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// t-12328: a unix socket that a process outside listens on stays reachable offline when the start does not confine its sockets
    /// (and on a kernel before Landlock ABI 9 always). This is the residual the threat model names.
    #[test]
    fn an_offline_process_still_connects_to_a_unix_socket() {
        if !super::refuses_network() {
            eprintln!("skipped: this kernel has no Landlock network rights (ABI 4)");
            return;
        }
        let Some(python) = python() else {
            eprintln!("skipped: no python3 to make sockets");
            return;
        };
        let dir = tempfile_dir();
        let path = dir.join("s");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let code = format!(
            "import socket; s = socket.socket(socket.AF_UNIX); s.connect({:?})",
            path.to_str().unwrap()
        );
        assert!(runs(&sandbox(true), &[python, "-c", code.as_str()]));
        drop(listener);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn tempfile_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("agora-offline-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
