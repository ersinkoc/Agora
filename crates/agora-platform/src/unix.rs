//! PTY on Unix (Linux and macOS) via `openpty`.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::{ExitStatus, Pty, PtyConfig};

/// ADR-0193: sets an `IPPROTO_TCP` option that takes an integer, on a connected TCP socket. The option's number is the caller's
/// (it differs between Linux and macOS).
pub(crate) fn set_tcp_option(
    socket: std::os::fd::BorrowedFd<'_>,
    option: libc::c_int,
    value: u32,
) -> io::Result<()> {
    let value =
        libc::c_int::try_from(value).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: the descriptor is borrowed for the call, and the option's value is a `c_int` whose size is passed with it.
    let r = unsafe {
        libc::setsockopt(
            socket.as_raw_fd(),
            libc::IPPROTO_TCP,
            option,
            (&value as *const libc::c_int).cast(),
            std::mem::size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    if r == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Reads back what [`set_tcp_option`] set (tests).
#[cfg(test)]
pub(crate) fn tcp_option(
    socket: std::os::fd::BorrowedFd<'_>,
    option: libc::c_int,
) -> io::Result<u32> {
    let mut value: libc::c_int = 0;
    let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: as above; the kernel writes at most `len` bytes into `value`.
    let r = unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::IPPROTO_TCP,
            option,
            (&mut value as *mut libc::c_int).cast(),
            &mut len,
        )
    };
    if r == 0 {
        u32::try_from(value).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
    } else {
        Err(io::Error::last_os_error())
    }
}

/// ADR-0171 (t-6112): `renameat` that never replaces what is at `to` (`EEXIST`): Linux `renameat2(RENAME_NOREPLACE)` (the system
/// call itself, so no C library version is needed), macOS `renameatx_np(RENAME_EXCL)`. Neither follows a link at either name. A
/// system without it fails (`ENOSYS`, `EINVAL`, `ENOTSUP`), and the caller decides.
pub(crate) fn rename_noreplace_at(
    from_dir: &File,
    from: &std::ffi::CStr,
    to_dir: &File,
    to: &std::ffi::CStr,
) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    // SAFETY: two live directory descriptors and NUL-terminated names; the call takes no other memory.
    let r = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            from_dir.as_raw_fd(),
            from.as_ptr(),
            to_dir.as_raw_fd(),
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    #[cfg(target_os = "macos")]
    // SAFETY: as above.
    let r = unsafe {
        libc::renameatx_np(
            from_dir.as_raw_fd(),
            from.as_ptr(),
            to_dir.as_raw_fd(),
            to.as_ptr(),
            libc::RENAME_EXCL,
        )
    };
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let r: i32 = {
        let _ = (from_dir, from, to_dir, to);
        return Err(io::Error::from_raw_os_error(libc::ENOSYS));
    };
    if r < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(crate) fn open_file_identity(file: &std::fs::File) -> io::Result<crate::OpenFileIdentity> {
    use std::os::unix::fs::MetadataExt;
    let m = file.metadata()?;
    Ok(crate::OpenFileIdentity(
        m.dev(),
        m.ino(),
        Some((m.ctime(), m.ctime_nsec())),
    ))
}

pub(crate) fn directory_identity(path: &std::path::Path) -> io::Result<crate::DirectoryIdentity> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    Ok(crate::DirectoryIdentity(meta.dev(), u128::from(meta.ino())))
}

/// See [`crate::open_read_beneath_no_follow`]: `dir` is opened as a folder, each of `folders` from the one before it with
/// `O_DIRECTORY | O_NOFOLLOW`, and `file` from the last with `O_NOFOLLOW | O_NONBLOCK | O_NOCTTY`. A link anywhere is refused
/// (`ELOOP`, or `ENOTDIR` for a folder on some systems).
pub(crate) fn open_read_beneath_no_follow(
    dir: &std::path::Path,
    folders: &[&std::ffi::OsStr],
    file: &std::ffi::OsStr,
) -> io::Result<File> {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::OpenOptionsExt;
    fn open_at(at: &OwnedFd, name: &std::ffi::OsStr, flags: libc::c_int) -> io::Result<OwnedFd> {
        let name = std::ffi::CString::new(name.as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: `at` is an open descriptor and `name` a NUL-terminated string, both alive for the call.
        let fd = unsafe {
            libc::openat(
                at.as_raw_fd(),
                name.as_ptr(),
                flags | libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` was just opened here and nothing else owns it.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
    let mut at: OwnedFd = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY)
        .open(dir)?
        .into();
    for name in folders {
        at = open_at(&at, name, libc::O_DIRECTORY)?;
    }
    Ok(File::from(open_at(
        &at,
        file,
        libc::O_NONBLOCK | libc::O_NOCTTY,
    )?))
}

pub(crate) fn is_public_directory(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    // SAFETY: plain call, no arguments.
    let me = unsafe { libc::geteuid() };
    // Another user's folder that everyone may write (/tmp, /var/tmp, a shared drop folder). A mount that reports every folder as
    // writable by all (WSL's /mnt/c, vboxsf, FAT with umask=000) shows the user's own folders that way and is not public.
    // A sticky one (/var/tmp, /dev/shm) is public whoever owns it: a node run as root owns them too.
    let mode = meta.permissions().mode();
    meta.is_dir() && mode & 0o002 != 0 && (meta.uid() != me || mode & 0o1000 != 0)
}

pub(crate) const NULL_DEVICE: &str = "/dev/null";

pub(crate) fn rename_replace_durable(
    from: &std::path::Path,
    to: &std::path::Path,
) -> io::Result<()> {
    let parent = to
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let dir = File::open(parent)?;
    std::fs::rename(from, to)?;
    dir.sync_all()
}

const CHUNK: usize = 16 * 1024;
/// Bounded queue between the reader thread and the consumer: backpressure reaches the process.
const QUEUE: usize = 64;

struct UnixPty {
    child: Child,
    writer: File,
    output: Receiver<Vec<u8>>,
    reader: Option<JoinHandle<()>>,
    exited: bool,
    /// Set once the child is reaped; shared with [`UnixControl`] so a late `kill` cannot hit a recycled pid.
    reaped: Arc<AtomicBool>,
    /// The input writer the program's end interrupts ([`WriterSlot`]); shared with every [`UnixControl`] and the reader.
    slot: Arc<WriterSlot>,
}

/// [`crate::PtyControl`] over duplicated master descriptors.
struct UnixControl {
    /// Serializes concurrent input writes; `resize` and `kill` do not take it.
    input: Mutex<File>,
    master: File,
    pid: u32,
    reaped: Arc<AtomicBool>,
    slot: Arc<WriterSlot>,
}

/// The signal that ends an input write blocked on a terminal whose program is gone: `SIGURG`, whose default action is to ignore it,
/// which nothing in Agora or its dependencies uses (no out-of-band socket data, no `F_SETOWN`, no `O_ASYNC`), with a handler that does
/// nothing, installed **without `SA_RESTART`** so the blocked `write(2)` returns (with the count written, or `EINTR`) instead of being
/// restarted. It is only ever sent with `pthread_kill` to the thread recorded in a [`WriterSlot`]. One sent to the whole process
/// (`kill -URG`) reaches some thread, whose interrupted system call returns `EINTR`: std's `read_exact`/`write_all` and Agora's own loops
/// retry it, and `poll` callers here treat it as a wakeup with nothing ready.
pub(crate) const INTERRUPT_SIGNAL: libc::c_int = libc::SIGURG;

extern "C" fn on_interrupt(_: libc::c_int) {}

/// Installs the no-op [`INTERRUPT_SIGNAL`] handler once (on the first terminal started).
pub(crate) fn install_interrupt_handler() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: a zeroed sigaction is valid to fill; the handler is an `extern "C"` function that touches nothing (async-signal-safe);
        // no SA_RESTART on purpose (see INTERRUPT_SIGNAL).
        unsafe {
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = on_interrupt as extern "C" fn(libc::c_int) as *const () as usize;
            libc::sigemptyset(&mut sa.sa_mask);
            sa.sa_flags = 0;
            libc::sigaction(INTERRUPT_SIGNAL, &sa, std::ptr::null_mut());
        }
    });
}

/// The input writer of one terminal, which the end of its program interrupts (the t-814 follow-up, measured on Linux 7.0): a write
/// blocked on a full PTY master is **not** woken when the program ends (nor by closing the master, a `SIGHUP` to the session or a
/// flush): the kernel wakes it before the slave's count drops, it sees the slave still open and sleeps again, forever. Only a signal
/// to the writing thread ends it. (macOS ends such a write with `EIO` by itself, measured; the signal is harmless there.) So a write records its thread here; when the program ends ([`Self::end`]: the reader saw the end,
/// or the child was reaped) a later write fails at once and a write in progress is interrupted until it has left.
///
/// Hot path (every keystroke): two atomic stores and one atomic load around the write, one load per `write(2)`; no lock, no
/// allocation. The thread id is cleared before the writer leaves and the writer then waits for a signal being sent to it to be done
/// (`sending`), so a signal never targets a thread that may have ended (`SeqCst` on both sides: a store then a load each).
#[derive(Default)]
pub(crate) struct WriterSlot {
    /// `pthread_self()` of the thread inside [`Self::write`], or 0.
    thread: std::sync::atomic::AtomicUsize,
    /// A signal is being sent to the recorded thread.
    sending: AtomicBool,
    /// The program ended: no write goes through any more.
    ended: AtomicBool,
}

impl WriterSlot {
    /// Writes all of `bytes` to `f`, unless the program ends first: then `BrokenPipe`. Call with the terminal's input lock held, so one
    /// thread at a time is inside.
    pub(crate) fn write(&self, f: &mut File, mut bytes: &[u8]) -> io::Result<()> {
        // SAFETY: pthread_self has no preconditions.
        let me = unsafe { libc::pthread_self() } as usize;
        self.thread.store(me, Ordering::SeqCst);
        let result = loop {
            if bytes.is_empty() {
                break Ok(());
            }
            if self.ended.load(Ordering::SeqCst) {
                break Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "the terminal's program ended",
                ));
            }
            match f.write(bytes) {
                Ok(0) => break Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => bytes = &bytes[n..],
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => break Err(e),
            }
        };
        self.thread.store(0, Ordering::SeqCst);
        while self.sending.load(Ordering::SeqCst) {
            std::hint::spin_loop();
        }
        result
    }

    /// The program ended: later writes fail at once, and a write in progress is interrupted (every 20 ms, from a thread of its own, up to
    /// 5 s) until it has left. Idempotent.
    pub(crate) fn end(self: &Arc<Self>) {
        if self.ended.swap(true, Ordering::SeqCst) || self.thread.load(Ordering::SeqCst) == 0 {
            return;
        }
        let slot = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("agora-pty-unstick".into())
            .spawn(move || {
                let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while std::time::Instant::now() < until {
                    if !slot.interrupt() {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            });
    }

    /// Sends [`INTERRUPT_SIGNAL`] to the thread inside [`Self::write`]; false when there is none.
    fn interrupt(&self) -> bool {
        self.sending.store(true, Ordering::SeqCst);
        let t = self.thread.load(Ordering::SeqCst);
        if t != 0 {
            // SAFETY: `t` is a live thread: it clears `thread` and then waits while `sending` is set before it leaves `write`, and
            // `sending` was set before `t` was read.
            unsafe {
                libc::pthread_kill(t as libc::pthread_t, INTERRUPT_SIGNAL);
            }
        }
        self.sending.store(false, Ordering::SeqCst);
        t != 0
    }
}

impl crate::PtyControlOps for UnixControl {
    fn write_input(&self, bytes: &[u8]) -> io::Result<()> {
        let mut f = self.input.lock().unwrap_or_else(|e| e.into_inner());
        self.slot.write(&mut f, bytes)
    }

    fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let ws = winsize(cols, rows);
        // SAFETY: valid master fd and a pointer to a live winsize.
        cvt(unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ as _, &ws) }).map(|_| ())
    }

    fn kill(&self) -> io::Result<()> {
        if self.reaped.load(Ordering::Acquire) {
            return Ok(());
        }
        // Collected by whoever waits for it while this was asked: ended all the same.
        kill_group(self.pid).or_else(|e| {
            if self.reaped.load(Ordering::Acquire) {
                Ok(())
            } else {
                Err(e)
            }
        })
    }

    fn foreground_pid(&self) -> io::Result<u32> {
        // SAFETY: valid master fd.
        let pgid = cvt(unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) })?;
        Ok(pgid as u32)
    }

    fn pid(&self) -> u32 {
        self.pid
    }
}

fn kill_group(pid: u32) -> io::Result<()> {
    // SAFETY: signalling a process group we created with setsid.
    let r = unsafe { libc::killpg(pid as libc::pid_t, libc::SIGKILL) };
    if r < 0 {
        let e = io::Error::last_os_error();
        let leader = || {
            crate::unixhold::child_state(pid as libc::pid_t)
                .is_ok_and(|s| s == crate::unixhold::ChildState::Ended)
        };
        if !group_is_gone(&e, leader) {
            return Err(e);
        }
    }
    Ok(())
}

/// Whether the refusal `e` of a signal to a group means that there is nothing left to end: no such group; or, t-18793, macOS's `EPERM`
/// for a group whose members have all ended while its leader, a child of this process, is not collected yet (`leader_ended`). Any other
/// `EPERM` is a real refusal. A member of another user that outlives an ended leader cannot be told from that; no signal reached it
/// before either.
fn group_is_gone(e: &io::Error, leader_ended: impl FnOnce() -> bool) -> bool {
    match e.raw_os_error() {
        Some(libc::ESRCH) => true,
        Some(libc::EPERM) => leader_ended(),
        _ => false,
    }
}

pub(crate) fn winsize(cols: u16, rows: u16) -> libc::winsize {
    libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

/// `ELOOP`: too many levels of symbolic links (a link to itself, or a ring of links), or a link refused by `O_NOFOLLOW`.
pub(crate) fn link_loop(e: &io::Error) -> bool {
    e.raw_os_error() == Some(libc::ELOOP)
}

pub(crate) fn cvt(r: libc::c_int) -> io::Result<libc::c_int> {
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(r)
    }
}

/// Set a soft and hard limit for the calling process. Async-signal-safe.
fn set_limit(resource: u32, value: u64) -> io::Result<()> {
    let lim = libc::rlimit {
        rlim_cur: value as libc::rlim_t,
        rlim_max: value as libc::rlim_t,
    };
    // SAFETY: `lim` is a valid rlimit; the resource constant comes from libc.
    cvt(unsafe { libc::setrlimit(resource as _, &lim) }).map(|_| ())
}

pub(crate) fn local_listen(path: &std::path::Path) -> io::Result<crate::LocalListener> {
    use std::os::unix::fs::FileTypeExt;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    let not_a_socket = || {
        io::Error::new(
            io::ErrorKind::AlreadyExists,
            "the socket path exists and is not a socket",
        )
    };
    // Checked before the lock too, so a mistyped `--socket` leaves no lock file behind.
    if std::fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_socket()) {
        return Err(not_a_socket());
    }
    // Held for as long as the listener lives: a refused connection does not prove a socket stale (a live server whose queue is full
    // refuses at once on macOS), this lock does.
    let lock = lock_beside(path)?;
    // A socket file nobody serves is left over from a crash: replace it. A live one is an error, and so is anything that is
    // not a socket at all (a mistyped `--socket` must not delete somebody's file).
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if !meta.file_type().is_socket() {
            return Err(not_a_socket());
        }
        match UnixStream::connect(path) {
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    "socket is in use by another process",
                ))
            }
            Err(_) => std::fs::remove_file(path)?,
        }
    }
    let inner = UnixListener::bind(path)?;
    // Only the owner may connect: the control socket can start and stop agents.
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(crate::LocalListener {
        inner,
        path: path.to_path_buf(),
        _lock: lock,
    })
}

/// `<path>.lock`, locked (`flock`) by the listener serving `path`; `AddrInUse` while another process holds it. The file is left in
/// place when the listener ends: removing it would let two starters lock two different files.
fn lock_beside(path: &std::path::Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(name)?;
    // SAFETY: flock on a descriptor we own.
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() == Some(libc::EWOULDBLOCK) {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                "socket is in use by another process",
            ));
        }
        return Err(e);
    }
    Ok(lock)
}

/// Waits up to `timeout` until `fd` is readable (for a listening socket: a client is waiting to be accepted). False when the time
/// ran out or a signal interrupted the wait: the caller looks again, so an interruption costs one more pass, never a lost client.
pub(crate) fn wait_readable(fd: &impl AsRawFd, timeout: std::time::Duration) -> io::Result<bool> {
    let mut p = libc::pollfd {
        fd: fd.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    poll_once(std::slice::from_mut(&mut p), timeout)
}

/// One `poll` of `fds`: whether any is ready. False when the time ran out or a signal interrupted it.
fn poll_once(fds: &mut [libc::pollfd], timeout: std::time::Duration) -> io::Result<bool> {
    // Rounded up, so a wait shorter than a millisecond still waits instead of spinning; capped at what poll takes.
    let ms = timeout
        .as_nanos()
        .div_ceil(1_000_000)
        .min(libc::c_int::MAX as u128) as libc::c_int;
    // SAFETY: valid pollfds, as many as the slice holds, that live through the call.
    let r = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, ms) };
    if r < 0 {
        let e = io::Error::last_os_error();
        return if e.kind() == io::ErrorKind::Interrupted {
            Ok(false)
        } else {
            Err(e)
        };
    }
    Ok(r > 0)
}

/// The stop of one accept loop: a pipe that gets a byte once and is never read, so a stop before the wait stays visible to it. Both
/// ends live as long as any clone, so the byte's write never meets a closed pipe.
#[derive(Clone)]
pub(crate) struct AcceptStop(Arc<StopPipe>);

struct StopPipe {
    read: OwnedFd,
    write: File,
    told: AtomicBool,
}

impl AcceptStop {
    pub(crate) fn new() -> io::Result<Self> {
        let (read, write) = crate::unixhold::wake_pipe()?;
        Ok(Self(Arc::new(StopPipe {
            read,
            write: File::from(write),
            told: AtomicBool::new(false),
        })))
    }

    pub(crate) fn signal(&self) {
        // One byte into an empty pipe never blocks; `write_all` goes on after a signal's interruption.
        if !self.0.told.swap(true, Ordering::AcqRel) {
            let _ = (&self.0.write).write_all(&[1]);
        }
    }
}

/// A wake that can be given again and again: a pipe whose ends never block. A signal before the wait stays in it.
pub(crate) struct Wake {
    read: File,
    write: File,
}

impl Wake {
    pub(crate) fn new() -> io::Result<Self> {
        let (read, write) = crate::unixhold::wake_pipe()?;
        for end in [&read, &write] {
            // SAFETY: plain fcntl calls on a descriptor owned here.
            let flags = cvt(unsafe { libc::fcntl(end.as_raw_fd(), libc::F_GETFL) })?;
            // SAFETY: as above.
            cvt(unsafe { libc::fcntl(end.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) })?;
        }
        Ok(Self {
            read: File::from(read),
            write: File::from(write),
        })
    }

    /// Never blocks: a full pipe already holds a signal.
    pub(crate) fn signal(&self) {
        let _ = (&self.write).write(&[1]);
    }

    /// Waits up to `timeout` until `fd` is readable or hung up, or this was signalled. The signals so far are taken before it returns,
    /// so one that comes while the caller looks at what it was woken for is still there for the next wait.
    pub(crate) fn wait(
        &self,
        fd: &impl AsRawFd,
        timeout: std::time::Duration,
    ) -> io::Result<crate::WakeWait> {
        let watch = |fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let mut fds = [watch(self.read.as_raw_fd()), watch(fd.as_raw_fd())];
        if !poll_once(&mut fds, timeout)? {
            return Ok(crate::WakeWait::TimedOut);
        }
        if fds[0].revents == 0 {
            return Ok(crate::WakeWait::Readable);
        }
        let mut taken = [0u8; 64];
        while matches!((&self.read).read(&mut taken), Ok(n) if n == taken.len()) {}
        Ok(crate::WakeWait::Signalled)
    }
}

/// Waits up to `timeout` for a client of `listener`: true when one waits. False when `stop` was signalled (it wins over a client that
/// waits too), when the time ran out, or when a signal interrupted the wait.
pub(crate) fn wait_client(
    listener: &impl AsRawFd,
    stop: &AcceptStop,
    timeout: std::time::Duration,
) -> io::Result<bool> {
    let watch = |fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let mut fds = [watch(stop.0.read.as_raw_fd()), watch(listener.as_raw_fd())];
    Ok(poll_once(&mut fds, timeout)? && fds[0].revents == 0)
}

pub(crate) fn local_connect(path: &std::path::Path) -> io::Result<crate::LocalStream> {
    Ok(crate::LocalStream {
        inner: std::os::unix::net::UnixStream::connect(path)?,
    })
}

pub(crate) fn enable_raw_mode() -> io::Result<crate::RawMode> {
    // SAFETY: an all-zero termios is a valid buffer for tcgetattr to fill.
    let mut saved: libc::termios = unsafe { std::mem::zeroed() };
    // SAFETY: fd 0 is stdin; `saved` is a valid out-pointer.
    cvt(unsafe { libc::tcgetattr(0, &mut saved) })?;
    let mut raw = saved;
    // SAFETY: `raw` is a valid termios.
    unsafe { libc::cfmakeraw(&mut raw) };
    // SAFETY: fd 0 is stdin; `raw` is a valid termios.
    cvt(unsafe { libc::tcsetattr(0, libc::TCSANOW, &raw) })?;
    Ok(crate::RawMode { saved })
}

/// What a stop signal puts back: the settings the terminal had before raw mode, and the bytes to write first (see
/// [`restore_terminal_on_stop`]). Read by the signal handler, so both are lock-free: a `OnceLock` read is one atomic load.
static STOP_SAVED: std::sync::OnceLock<libc::termios> = std::sync::OnceLock::new();
static STOP_RESET: std::sync::OnceLock<&'static [u8]> = std::sync::OnceLock::new();

extern "C" fn on_stop_restore(sig: libc::c_int) {
    // Only async-signal-safe calls: `write`, `tcsetattr`, `raise`. The disposition went back to the default when the handler was
    // entered (`SA_RESETHAND`), so the `raise` below, delivered when the handler returns, ends the process by this signal as before.
    if let Some(reset) = STOP_RESET.get() {
        // SAFETY: a valid buffer; fd 1 is stdout; a short or failed write cannot be helped here.
        unsafe { libc::write(1, reset.as_ptr().cast(), reset.len()) };
    }
    if let Some(saved) = STOP_SAVED.get() {
        // SAFETY: restoring settings previously read from fd 0.
        unsafe { libc::tcsetattr(0, libc::TCSANOW, saved) };
    }
    // SAFETY: plain system call.
    unsafe { libc::raise(sig) };
}

/// See [`crate::restore_terminal_on_stop`].
pub(crate) fn restore_terminal_on_stop(
    saved: &libc::termios,
    reset: &'static [u8],
) -> io::Result<()> {
    let _ = STOP_SAVED.set(*saved);
    let _ = STOP_RESET.set(reset);
    for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: an all-zero sigaction is valid; the handler only calls async-signal-safe functions.
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = on_stop_restore as extern "C" fn(libc::c_int) as libc::sighandler_t;
        action.sa_flags = libc::SA_RESETHAND;
        // SAFETY: valid pointers to a filled action; the old action is not wanted.
        unsafe { libc::sigemptyset(&mut action.sa_mask) };
        // SAFETY: as above.
        cvt(unsafe { libc::sigaction(sig, &action, std::ptr::null_mut()) })?;
    }
    Ok(())
}

pub(crate) fn restore_mode(saved: &libc::termios) {
    // SAFETY: restoring settings previously read from the same fd.
    unsafe { libc::tcsetattr(0, libc::TCSANOW, saved) };
}

/// Terminal settings for typing a secret: no echo, no line editing by the terminal and no signals (Ctrl-C arrives as a byte, so the
/// reader can restore the settings before it stops). Restored when dropped, on every path. With `discard_pending`, input that is
/// waiting unread is dropped as the settings change (`TCSAFLUSH`), so what was typed before the prompt never joins the secret.
pub(crate) struct SecretMode(libc::termios);

impl Drop for SecretMode {
    fn drop(&mut self) {
        restore_mode(&self.0);
    }
}

pub(crate) fn secret_mode(discard_pending: bool) -> io::Result<SecretMode> {
    // SAFETY: an all-zero termios is a valid buffer for tcgetattr to fill.
    let mut saved: libc::termios = unsafe { std::mem::zeroed() };
    // SAFETY: fd 0 is stdin; `saved` is a valid out-pointer. Fails (ENOTTY) when stdin is not a terminal.
    if unsafe { libc::tcgetattr(0, &mut saved) } != 0 {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "stdin is not a terminal",
        ));
    }
    let mut quiet = saved;
    quiet.c_lflag &= !(libc::ECHO | libc::ICANON | libc::ISIG);
    quiet.c_cc[libc::VMIN] = 1;
    quiet.c_cc[libc::VTIME] = 0;
    let when = if discard_pending {
        libc::TCSAFLUSH
    } else {
        libc::TCSANOW
    };
    // SAFETY: fd 0 is stdin; `quiet` is a valid termios.
    cvt(unsafe { libc::tcsetattr(0, when, &quiet) })?;
    Ok(SecretMode(saved))
}

/// The bytes of the keys that arrive on the terminal on stdin within `wait` (`crate::read_confirmation_until`): `None` when none came
/// or a signal interrupted the wait, empty at the end of input. Read from fd 0 directly, never through `std::io::stdin`'s buffer.
pub(crate) fn terminal_key(wait: std::time::Duration) -> io::Result<Option<Vec<u8>>> {
    if !wait_readable(&io::stdin(), wait)? {
        return Ok(None);
    }
    let mut buf = [0u8; 64];
    // SAFETY: fd 0 is stdin; `buf` is valid for writes of its length.
    let n = unsafe { libc::read(0, buf.as_mut_ptr().cast(), buf.len()) };
    if n < 0 {
        let e = io::Error::last_os_error();
        return match e.kind() {
            io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock => Ok(None),
            _ => Err(e),
        };
    }
    Ok(Some(buf[..n.unsigned_abs()].to_vec()))
}

pub(crate) fn terminal_size() -> Option<(u16, u16)> {
    // SAFETY: an all-zero winsize is a valid out-buffer.
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    // SAFETY: fd 1 is stdout; `ws` is a valid out-pointer.
    let r = unsafe { libc::ioctl(1, libc::TIOCGWINSZ as _, &mut ws) };
    (r == 0 && ws.ws_col > 0 && ws.ws_row > 0).then_some((ws.ws_col, ws.ws_row))
}

pub(crate) fn status(s: std::process::ExitStatus) -> ExitStatus {
    ExitStatus {
        code: s.code(),
        signal: s.signal(),
    }
}

/// Serializes making descriptors that are not close-on-exec from their creation (`openpty` where the pair cannot be made with the
/// flag, a `pipe` where `pipe2` is missing) with the starts that take it: until the flag is set, and for a terminal until the parent
/// has closed its copy of the slave, a process started meanwhile would inherit them and keep this terminal open forever (its output
/// would never reach end-of-file). A start with std's `Command` alone does not take it; on Linux a terminal pair is made with the flag
/// in one step ([`crate::linux::open_pty`]) and needs it no more (t-3337).
pub(crate) static SPAWN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Marks every open descriptor from `first` up close-on-exec. Async-signal-safe (system calls only): it runs between fork and exec.
pub(crate) fn cloexec_from(first: libc::c_int) {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        // CLOSE_RANGE_CLOEXEC (Linux 5.11): the whole range in one call.
        // SAFETY: plain system call with integer arguments.
        let r = unsafe {
            libc::syscall(
                libc::SYS_close_range,
                first as libc::c_uint,
                libc::c_uint::MAX,
                4 as libc::c_uint,
            )
        };
        if r == 0 {
            return;
        }
    }
    // t-4600: macOS has no `close_range`, and the loop below calls `fcntl` on every number up to the soft limit (65,533 calls for a
    // node started from a shell, about 5 ms while the child holds the node's descriptors); only the open ones are marked instead.
    #[cfg(target_os = "macos")]
    {
        // SAFETY: an all-zero `proc_fdinfo` is a valid value of the plain C struct the call fills.
        let mut listed: [libc::proc_fdinfo; crate::macos::LISTED_FDS] =
            unsafe { std::mem::zeroed() };
        // SAFETY: the caller's contract: a process about to `exec`; `cloexec_listed` makes system calls only.
        if unsafe { crate::macos::cloexec_listed(first, &mut listed) } {
            return;
        }
    }
    for fd in first..descriptor_limit() {
        // SAFETY: plain fcntl; a descriptor that is not open is `EBADF`, which is ignored.
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
}

/// ADR-0162 (b): the one descriptor a start passes stays open across the `exec` that every other one from 3 is closed at
/// ([`cloexec_from`] first, then this). The number is the one this process holds: a fork keeps numbers, and nothing is moved, so std's
/// own pipe that reports a failed `exec` is never touched (it was made while this descriptor was already open, so it has another
/// number).
///
/// # Safety
/// Only in a process about to `exec`: one `fcntl`, async-signal-safe.
pub(crate) unsafe fn keep_passed(fd: libc::c_int) -> io::Result<()> {
    if fd < 3 {
        return Err(io::Error::from_raw_os_error(libc::EBADF));
    }
    // SAFETY: plain fcntl on a descriptor number; a closed one is `EBADF`, which fails the start.
    cvt(unsafe { libc::fcntl(fd, libc::F_SETFD, 0) }).map(drop)
}

/// ADR-0162 (b): the read end of a pipe that holds `bytes`, whose write end is already closed, so no other start of ours inherits
/// either end. `std::io::pipe` (stable since Rust 1.87; the toolchain pin is 1.99.1) makes both ends close-on-exec. On Linux that is
/// atomic (`pipe2(O_CLOEXEC)`); on macOS it is `pipe()` and then `FD_CLOEXEC` on each end (std 1.99.1, `library/std/src/sys/pipe/
/// unix.rs`, the `_ =>` arm). Here that runs under [`SPAWN_LOCK`], which keeps our own terminal starts out of the gap. A program the
/// node starts with std's `Command` (git and the like, never an agent) does not take that lock: one started in those microseconds
/// inherits both ends, so it could read the bytes, and the agent's read reaches the end only once that program exits (T29 names it).
/// The write end does not block: bytes the pipe cannot take at once are refused (`Full`), never waited on.
pub(crate) fn pipe_holding(bytes: &[u8]) -> io::Result<OwnedFd> {
    let (read, write) = {
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let _guard = SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (read, write) = std::io::pipe()?;
        (OwnedFd::from(read), OwnedFd::from(write))
    };
    for fd in [&read, &write] {
        // SAFETY: plain fcntl on a descriptor we own (std made both close-on-exec already; this states it here).
        cvt(unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) })?;
    }
    // SAFETY: plain fcntl calls on the write end we own.
    let flags = cvt(unsafe { libc::fcntl(write.as_raw_fd(), libc::F_GETFL) })?;
    cvt(unsafe { libc::fcntl(write.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) })?;
    let mut rest = bytes;
    while !rest.is_empty() {
        // SAFETY: write from a live slice of the length given.
        let n = unsafe { libc::write(write.as_raw_fd(), rest.as_ptr().cast(), rest.len()) };
        if n < 0 {
            let e = io::Error::last_os_error();
            match e.kind() {
                io::ErrorKind::Interrupted => continue,
                io::ErrorKind::WouldBlock => return Err(crate::PassRefused::Full.into()),
                _ => return Err(e),
            }
        }
        rest = &rest[n as usize..];
    }
    drop(write);
    Ok(read)
}

/// See [`crate::keep_only_standard_streams`].
pub(crate) fn keep_only_standard_streams(cmd: &mut Command) {
    keep_standard_streams_and(cmd, None);
}

/// Every descriptor from 3 close-on-exec, but `pass` (ADR-0162 (b), [`keep_passed`]).
pub(crate) fn keep_standard_streams_and(cmd: &mut Command, pass: Option<libc::c_int>) {
    // SAFETY: runs between fork and exec and only makes system calls (getrlimit, fcntl, close_range; on macOS proc_info), which are
    // async-signal-safe.
    unsafe {
        cmd.pre_exec(move || {
            cloexec_from(3);
            if let Some(fd) = pass {
                keep_passed(fd)?;
            }
            Ok(())
        })
    };
}

/// Closes every descriptor from `first` up, for good. Only where nothing else of this process uses them (its own start).
pub(crate) fn close_from(first: libc::c_int) {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        // SAFETY: plain system call with integer arguments.
        let r = unsafe {
            libc::syscall(
                libc::SYS_close_range,
                first as libc::c_uint,
                libc::c_uint::MAX,
                0 as libc::c_uint,
            )
        };
        if r == 0 {
            return;
        }
    }
    for fd in first..descriptor_limit() {
        // SAFETY: plain close; a descriptor that is not open is `EBADF`, which is ignored.
        unsafe { libc::close(fd) };
    }
}

/// What the system answers when it has no terminal left to give (t-14133). macOS, openpty(3): `ENXIO` at the limit
/// `kern.tty.ptmx_max`, `EAGAIN` with none available.
#[cfg(target_os = "macos")]
const NO_TERMINAL_LEFT: &[libc::c_int] = &[libc::ENXIO, libc::EAGAIN];
/// Linux, fs/devpts/inode.c `devpts_new_index`: `ENOSPC` at `kernel.pty.max`, less the reserve outside the first mount, and at a
/// mount's own `max=`. A full `/dev` cannot be meant: opening `ptmx` makes no file there but the terminal's.
#[cfg(target_os = "linux")]
const NO_TERMINAL_LEFT: &[libc::c_int] = &[libc::ENOSPC];
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
const NO_TERMINAL_LEFT: &[libc::c_int] = &[];

/// `e`, a new terminal's failure, as the error [`crate::out_of_terminals`] knows when it says that none is left; else as it was.
fn terminal_refused(e: io::Error) -> io::Error {
    match e.raw_os_error() {
        Some(n) if NO_TERMINAL_LEFT.contains(&n) => io::Error::other(crate::NoTerminalLeft(e)),
        _ => e,
    }
}

/// See [`crate::terminals_limit`].
pub(crate) fn terminals_limit() -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        crate::macos::terminals_limit()
    }
    #[cfg(target_os = "linux")]
    {
        let max = std::fs::read_to_string("/proc/sys/kernel/pty/max").ok()?;
        max.trim().parse().ok()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

/// The most open files this process asks for: far more than any number of agents needs, and what macOS takes at most (`OPEN_MAX`).
const OPEN_FILES: u64 = 10_240;

/// The soft limit on open files this process was given, once it raised its own (0: not raised). Every agent, adapter, job and helper
/// gets it back ([`give_files_back`]).
static GIVEN_FILES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The start step's own copy of [`GIVEN_FILES`]: the step is a program of its own, started with an empty environment but for this.
#[cfg(target_os = "linux")]
const GIVEN_FILES_VAR: &str = "AGORA_GIVEN_FILES";

/// The soft and hard limit on open files. Async-signal-safe.
fn file_limits() -> io::Result<libc::rlimit> {
    let mut lim = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: a valid out pointer.
    cvt(unsafe { libc::getrlimit(libc::RLIMIT_NOFILE as _, &mut lim) })?;
    Ok(lim)
}

/// See [`crate::raise_open_files`].
pub(crate) fn raise_open_files() -> io::Result<(u64, u64)> {
    let mut lim = file_limits()?;
    let given = lim.rlim_cur;
    let want = lim.rlim_max.min(OPEN_FILES as libc::rlim_t);
    if want <= given {
        return Ok((given as u64, given as u64));
    }
    lim.rlim_cur = want;
    // SAFETY: a valid rlimit; only the soft limit changes, to at most the hard one.
    cvt(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE as _, &lim) })?;
    GIVEN_FILES.store(given as u64, Ordering::SeqCst);
    Ok((given as u64, want as u64))
}

/// See [`crate::open_files_limit`].
pub(crate) fn open_files_limit() -> Option<u64> {
    file_limits().ok().map(|l| l.rlim_cur)
}

/// See [`crate::out_of_open_files`].
pub(crate) fn out_of_open_files(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(libc::EMFILE | libc::ENFILE))
}

/// In a process about to `exec` a program that is not Agora's: the soft limit on open files is again the one Agora was given, since
/// a program that uses `select` breaks on a descriptor past 1023. Last of a start's steps: a fork of a process with more files open
/// than that could open none in between. Lowering cannot fail, and a start never ends over it. Async-signal-safe.
pub(crate) fn give_files_back() {
    let given = GIVEN_FILES.load(Ordering::SeqCst);
    if given == 0 {
        return;
    }
    if let Ok(mut lim) = file_limits() {
        lim.rlim_cur = lim.rlim_max.min(given as libc::rlim_t);
        // SAFETY: a valid rlimit.
        unsafe { libc::setrlimit(libc::RLIMIT_NOFILE as _, &lim) };
    }
}

/// Tells the start step `cmd` runs what to give back ([`take_given_files`]).
#[cfg(target_os = "linux")]
pub(crate) fn pass_given_files(cmd: &mut Command) {
    let given = GIVEN_FILES.load(Ordering::SeqCst);
    if given != 0 {
        cmd.env(GIVEN_FILES_VAR, given.to_string());
    }
}

/// The start step's half of [`pass_given_files`]: nothing said, or no number, leaves the limit as it is.
#[cfg(target_os = "linux")]
pub(crate) fn take_given_files() {
    let given = std::env::var(GIVEN_FILES_VAR).ok();
    if let Some(given) = given.and_then(|v| v.parse().ok()) {
        GIVEN_FILES.store(given, Ordering::SeqCst);
    }
}

/// One past the highest descriptor number worth trying: the soft limit, at most 65536 (a limit of millions would take seconds).
fn descriptor_limit() -> libc::c_int {
    let mut lim = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: a valid out pointer.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE as _, &mut lim) } == 0 {
        lim.rlim_cur.min(65536) as libc::c_int
    } else {
        1024
    }
}

/// The lock that serializes starting programs (see [`SPAWN_LOCK`]), for code that makes descriptors outside a spawn.
#[allow(dead_code)] // used only where `pipe2` is missing
pub(crate) fn spawn_lock() -> std::sync::MutexGuard<'static, ()> {
    SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// See [`crate::free_space`].
pub(crate) fn free_space(path: &std::path::Path) -> io::Result<u64> {
    disk_space(path).map(|(_, free)| free)
}

/// See [`crate::disks`]: the size of the file system that holds `path` and what this user may still use there.
pub(crate) fn disk_space(path: &std::path::Path) -> io::Result<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // F517802: macOS counts a `statvfs` in 32 bits (a 20 TB volume read as 4.4 TB) and a `statfs` in 64, which the types hold to here.
    #[cfg(target_os = "macos")]
    let (blocks, avail, size): (u64, u64, u64) = {
        // SAFETY: an all-zero `statfs` is a valid value of the plain C struct the call fills.
        let mut st: libc::statfs = unsafe { std::mem::zeroed() };
        // SAFETY: a NUL-terminated path and a struct that outlive the call.
        cvt(unsafe { libc::statfs(c.as_ptr(), &mut st) })?;
        (st.f_blocks, st.f_bavail, u64::from(st.f_bsize))
    };
    #[cfg(not(target_os = "macos"))]
    let (blocks, avail, size) = {
        // SAFETY: an all-zero `statvfs` is a valid value of the plain C struct the call fills.
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: a NUL-terminated path and a struct that outlive the call.
        cvt(unsafe { libc::statvfs(c.as_ptr(), &mut st) })?;
        // The field widths differ between systems (32 bits on some); widened, never truncated.
        #[allow(clippy::unnecessary_cast)]
        (st.f_blocks as u64, st.f_bavail as u64, st.f_frsize as u64)
    };
    Ok((blocks.saturating_mul(size), avail.saturating_mul(size)))
}

/// Where `cp` is looked for, by absolute path, as on Linux and macOS.
const CP_PATHS: [&str; 2] = ["/bin/cp", "/usr/bin/cp"];

/// See [`crate::copy_to_new_file_in_child`]: `cp -- SRC DST`, with `cp` by absolute path (`/bin/cp`, else `/usr/bin/cp`, as on Linux
/// and macOS), an empty environment and no input or output. A failed copy leaves no `dst` behind. On a system with neither (NixOS), on
/// Linux, the copy goes through this process's own image, `agora copy-step` ([`copy_step`]), which the agora binary answers first thing
/// in `main`: the same child, the same empty environment.
pub(crate) fn copy_in_child(src: &std::path::Path, dst: &std::path::Path) -> io::Result<()> {
    copy_in_child_with(&CP_PATHS, own_image(), src, dst)
}

/// This process's own image where it can run a copy step: Linux's `/proc/self/exe`.
fn own_image() -> Option<&'static std::path::Path> {
    #[cfg(target_os = "linux")]
    {
        Some(std::path::Path::new(OWN_IMAGE))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// [`copy_in_child`] with the places `cp` may be and the image of the copy step given (a test names a root with no `cp`).
pub(crate) fn copy_in_child_with(
    cp_paths: &[&str],
    image: Option<&std::path::Path>,
    src: &std::path::Path,
    dst: &std::path::Path,
) -> io::Result<()> {
    let mut cmd = match cp_paths
        .iter()
        .map(std::path::Path::new)
        .find(|p| p.is_file())
    {
        Some(cp) => {
            let mut c = Command::new(cp);
            c.arg("--");
            c
        }
        None => {
            let image = image.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "cp"))?;
            let mut c = Command::new(image);
            c.arg(crate::COPY_STEP_ARG).arg("--");
            c
        }
    };
    let status = cmd
        .arg(src)
        .arg(dst)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    match status.code() {
        Some(0) => Ok(()),
        // The step is not there (the image says so): no copier here, as when there was no `cp`.
        Some(c) if c == i32::from(crate::COPY_STEP_UNSUPPORTED) => {
            let _ = std::fs::remove_file(dst);
            Err(io::Error::new(io::ErrorKind::NotFound, "cp"))
        }
        _ => {
            let _ = std::fs::remove_file(dst);
            Err(io::Error::other("cp failed"))
        }
    }
}

/// See [`crate::copy_step`]: the child's side of the copy, with a new file only (`O_EXCL`, so an existing file or link is never written
/// through) and its permissions as the source has them, as `cp` makes it.
pub(crate) fn copy_step(src: &std::path::Path, dst: &std::path::Path) -> io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut from = std::fs::File::open(src)?;
    let mode = from.metadata()?.permissions().mode() & 0o777;
    let mut to = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(dst)?;
    let copied = std::io::copy(&mut from, &mut to).and_then(|_| to.sync_all());
    if copied.is_err() {
        drop(to);
        let _ = std::fs::remove_file(dst);
    }
    copied
}

#[cfg(test)]
pub(crate) fn spawn(config: &PtyConfig) -> io::Result<Box<dyn Pty>> {
    spawn_in(config, None)
}

/// See [`crate::spawn`] (no `folder`) and [`crate::spawn_in`].
pub(crate) fn spawn_in(
    config: &PtyConfig,
    folder: Option<&crate::HeldFolder>,
) -> io::Result<Box<dyn Pty>> {
    #[cfg(target_os = "linux")]
    let step = THROUGH_STEP
        .load(std::sync::atomic::Ordering::SeqCst)
        .then(|| std::path::Path::new(OWN_IMAGE));
    #[cfg(not(target_os = "linux"))]
    let step = None;
    spawn_via(config, folder, step)
}

/// Set once by [`use_start_step`]: this process's terminal starts go through the start step (ADR-0160).
#[cfg(target_os = "linux")]
static THROUGH_STEP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The start step this process runs: its own image, the program it was started from even when an update has since replaced that
/// file, so the plan and the step are always one version.
#[cfg(target_os = "linux")]
const OWN_IMAGE: &str = "/proc/self/exe";

/// What a program on pipes (an adapter, a flow check, a job) has applied before its program runs, on the fork path and in the start
/// step alike (ADR-0160 step 4): Landlock, a session of its own, bound to `parent` when given ([`crate::end_with_parent`], t-10811),
/// the lowest CPU and I/O priority when `background` says so (a job, ADR-0197), then every descriptor from 3 close-on-exec
/// (`confine_command`, then `keep_only_standard_streams`), but the one a start passes (ADR-0162 (b)).
///
/// # Safety
/// Only in a process about to `exec`: async-signal-safe calls only (the Landlock calls, setsid, fcntl, close_range, getrlimit,
/// [`crate::linux::bind_to_parent`]'s and [`crate::linux::lower_priority`]'s).
#[cfg(target_os = "linux")]
pub(crate) unsafe fn apply_command_steps(
    ruleset: Option<&crate::linux::Ruleset>,
    pass: Option<libc::c_int>,
    parent: Option<libc::pid_t>,
    background: bool,
) -> io::Result<()> {
    if let Some(r) = ruleset {
        r.enforce()?;
    }
    // t-5326: a program on pipes (an adapter) leads a session and a process group of its own, so what it starts stays in that group
    // when the adapter ends and its children are reparented, and the node ends the group as one ([`crate::try_wait_group`],
    // [`crate::kill_process_tree`]).
    // SAFETY: the caller's contract: a process about to `exec` (a fresh fork, never a group leader); `setsid` is async-signal-safe.
    cvt(unsafe { libc::setsid() })?;
    // t-10811: after the session, so the watcher is in the program's group and ends with it, as on the fork path of t-10418.
    if let Some(p) = parent {
        // SAFETY: the caller's contract: a process about to `exec`.
        unsafe { crate::linux::bind_to_parent(p)? };
    }
    // t-11275: after the session and the binding, so the watcher keeps the node's priority; all the program starts inherits it.
    if background {
        // SAFETY: the caller's contract: a process about to `exec`.
        unsafe { crate::linux::lower_priority()? };
    }
    cloexec_from(3);
    if let Some(fd) = pass {
        // SAFETY: the caller's contract: a process about to `exec`.
        unsafe { keep_passed(fd)? };
    }
    give_files_back();
    Ok(())
}

/// See [`crate::start_piped`]: through `step` (Linux) when given, else as the fork path always did.
pub(crate) fn start_piped(
    s: &crate::PipedStart,
    step: Option<&std::path::Path>,
) -> io::Result<Child> {
    // ADR-0162 (b): taken first, so this process's copy closes when this returns, on every path.
    let passed = s.pass.as_ref().map(|p| p.take()).transpose()?;
    #[cfg(target_os = "linux")]
    if let Some(step) = step {
        return match start_piped_through(s, step, passed, None)? {
            Started::Child(child) => Ok(child),
            // Only a start with a holder to ask is held.
            Started::Held(_) => Err(io::Error::other("held start without a holder")),
        };
    }
    #[cfg(not(target_os = "linux"))]
    let _ = step;
    // Only the start step waits long enough to be put in a scope.
    if s.scope.is_some() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let pass_fd = passed.as_ref().map(AsRawFd::as_raw_fd);
    let mut cmd = Command::new(&s.program);
    cmd.args(&s.args);
    // Linux: the steps as one function, the same the start step applies. macOS: confined first, as it rewrites the command, which
    // must happen before the streams are set.
    #[cfg(target_os = "linux")]
    let git_config = {
        let mut ruleset = s.sandbox.as_ref().map(confined_ruleset).transpose()?;
        let git_config = ruleset.as_mut().and_then(|r| r.git_config.take());
        let parent = if s.end_with_parent {
            libc::pid_t::try_from(std::process::id()).ok()
        } else {
            None
        };
        let background = s.background;
        // SAFETY: runs between fork and exec; the ruleset was made before the fork.
        unsafe {
            cmd.pre_exec(move || apply_command_steps(ruleset.as_ref(), pass_fd, parent, background))
        };
        git_config
    };
    #[cfg(not(target_os = "linux"))]
    let git_config = {
        let git_config = s
            .sandbox
            .as_ref()
            .map(|sb| crate::confine_command(&mut cmd, sb))
            .transpose()?
            .flatten();
        keep_standard_streams_and(&mut cmd, pass_fd);
        // t-5326: a session and a process group of its own, as on Linux (`apply_command_steps`).
        // SAFETY: `setsid` is async-signal-safe and touches no memory of the parent; the child is a fresh fork, never a group leader.
        unsafe {
            cmd.pre_exec(|| cvt(libc::setsid()).map(|_| ()));
        }
        // After the confinement, which makes a new command on macOS (as `crate::end_with_parent` asks), and after the session.
        if s.end_with_parent {
            crate::end_with_parent(&mut cmd);
        }
        // ADR-0197 (t-11275 b1): a job's priority, inherited by all it starts. Last, so the confinement's own steps keep the node's.
        #[cfg(target_os = "macos")]
        if s.background {
            // SAFETY: runs between fork and exec; two system calls on integers.
            unsafe { cmd.pre_exec(|| crate::macos::lower_priority()) };
        }
        // SAFETY: runs between fork and exec; two system calls on a value of its own stack.
        unsafe {
            cmd.pre_exec(|| {
                give_files_back();
                Ok(())
            })
        };
        git_config
    };
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if s.pipe_stderr {
            Stdio::piped()
        } else {
            Stdio::inherit()
        })
        .env_clear()
        .envs(s.env.iter().map(|(k, v)| (k, v)));
    if let Some(file) = git_config {
        cmd.envs(crate::git_config_env(&file));
    }
    if let (Some(p), Some(fd)) = (&s.pass, pass_fd) {
        cmd.env(p.env(), fd.to_string());
    }
    if let Some(dir) = &s.cwd {
        cmd.current_dir(dir);
    }
    let child = cmd.spawn();
    drop(passed);
    child
}

/// A program's Landlock ruleset for `sb`, or `Unsupported` where this machine cannot enforce it (never an unconfined start by
/// accident), as `confine_command` refuses.
#[cfg(target_os = "linux")]
fn confined_ruleset(sb: &crate::Sandbox) -> io::Result<crate::linux::Ruleset> {
    if !crate::enforceable(sb) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this machine cannot confine a process",
        ));
    }
    crate::linux::ruleset(sb, None, None)
}

/// ADR-0160 Amendment A (t-6584 step 6): [`start_piped`] of a confined program through the start step `step`, asking `ask` (the node's
/// holder link) to run the step first: see [`start_piped_through`].
#[cfg(target_os = "linux")]
pub(crate) fn start_piped_held(
    s: &crate::PipedStart,
    step: &std::path::Path,
    ask: HolderAsk<'_>,
) -> io::Result<Started> {
    // t-10811: a held program's parent is the holder, which outlives the node: never one bound to its parent.
    if s.end_with_parent || s.scope.is_some() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    // ADR-0162 (b): taken once, here, so the fallback below can never be a second start of its own.
    let passed = s.pass.as_ref().map(|p| p.take()).transpose()?;
    start_piped_through(s, step, passed, Some(ask))
}

/// [`start_piped`] through the start step: the node makes the two pipes and hands the step their far ends with its own standard
/// error; the returned child (the step, become the program) carries the near ends as its `stdin` and `stdout`.
///
/// ADR-0160 Amendment A (t-6584 step 6): when `holder` is given it first asks the holder to run the step, with the node's own image,
/// the step's end of its socket and the holder's ends of three new pipes (the agent's standard input to write, its output and its
/// error to read) beside the request, in that order. On `Spawned` this process converses with the step on its own end, handing it the
/// agent's ends, and returns the agent's process id: the holder reads and writes it from then on. On `NotHere` nothing ran and those
/// pipes are dropped unused; the step is started here with the same plan, as without a holder.
#[cfg(target_os = "linux")]
fn start_piped_through(
    s: &crate::PipedStart,
    step: &std::path::Path,
    passed: Option<OwnedFd>,
    holder: Option<HolderAsk<'_>>,
) -> io::Result<Started> {
    let mut ruleset = s.sandbox.as_ref().map(confined_ruleset).transpose()?;
    let git_config = ruleset.as_mut().and_then(|r| r.git_config.take());
    let mut env: std::collections::BTreeMap<std::ffi::OsString, std::ffi::OsString> =
        s.env.iter().cloned().collect();
    if let Some(file) = git_config {
        for (k, v) in crate::git_config_env(&file) {
            env.insert(k.into(), v.into());
        }
    }
    let plan = crate::linuxstep::Plan {
        program: s.program.clone().into_os_string(),
        args: s.args.clone(),
        env: env.into_iter().collect(),
        cwd: s.cwd.clone(),
        held: false,
        // t-10811: on pipes, the step binds the program to the node ([`apply_command_steps`]).
        die_with_parent: s.end_with_parent,
        limits: crate::ProcessLimits::default(),
        namespaces: None,
        ruleset_handled: ruleset.as_ref().map(|r| r.parts().1),
        pipes: true,
        pass: s.pass.as_ref().map(|p| p.env().into()),
        background: s.background,
    };
    if let Some(ask) = holder {
        let (ours, theirs) = crate::linuxstep::socket_pair()?;
        let image: OwnedFd = File::open(OWN_IMAGE)?.into();
        // Each made close-on-exec: the holder's ends go beside the request, the agent's to the step.
        let (input, to_input) = std::io::pipe()?;
        let (from_output, output) = std::io::pipe()?;
        let (from_error, error) = std::io::pipe()?;
        let beside = [
            crate::TerminalHandle { fd: image },
            crate::TerminalHandle { fd: theirs },
            crate::TerminalHandle {
                fd: to_input.into(),
            },
            crate::TerminalHandle {
                fd: from_output.into(),
            },
            crate::TerminalHandle {
                fd: from_error.into(),
            },
        ];
        let asked = ask(&beside.iter().collect::<Vec<_>>(), None)?;
        // What went beside the request is the holder's now: this side's copies would keep the step's socket and the agent's pipes
        // open, so neither the step's answer nor the agent's end would ever be seen.
        drop(beside);
        if let crate::HeldSpawn::Spawned(pid) = asked {
            crate::linuxstep::converse(
                &ours,
                &plan,
                crate::linuxstep::Streams::Pipes([input.into(), output.into(), error.into()]),
                None,
                ruleset.as_ref(),
                passed.as_ref().map(AsRawFd::as_raw_fd),
            )?;
            return Ok(Started::Held(pid));
        }
        // `NotHere`: nothing ran; the node's own start below, with the same plan.
    }
    let (input, to_input) = std::io::pipe()?;
    let (from_output, output) = std::io::pipe()?;
    let (from_error, error) = if s.pipe_stderr {
        let (from, to) = std::io::pipe()?;
        (Some(from), to.into())
    } else {
        (
            None,
            std::os::fd::AsFd::as_fd(&std::io::stderr()).try_clone_to_owned()?,
        )
    };
    let (mut child, _) = crate::linuxstep::start(
        step,
        &plan,
        crate::linuxstep::Streams::Pipes([input.into(), output.into(), error]),
        None,
        ruleset.as_ref(),
        passed.as_ref().map(AsRawFd::as_raw_fd),
        None,
        s.scope.as_ref(),
    )?;
    drop(passed);
    child.stdin = Some(std::process::ChildStdin::from(std::os::fd::OwnedFd::from(
        to_input,
    )));
    child.stdout = Some(std::process::ChildStdout::from(std::os::fd::OwnedFd::from(
        from_output,
    )));
    child.stderr =
        from_error.map(|e| std::process::ChildStderr::from(std::os::fd::OwnedFd::from(e)));
    Ok(Started::Child(child))
}

/// The start step this process's terminal and piped starts go through, once [`use_start_step`] was called: its own image.
pub(crate) fn own_step() -> Option<&'static std::path::Path> {
    #[cfg(target_os = "linux")]
    if THROUGH_STEP.load(std::sync::atomic::Ordering::SeqCst) {
        return Some(std::path::Path::new(OWN_IMAGE));
    }
    None
}

/// See [`crate::start_terminals_through_step`].
pub(crate) fn use_start_step() {
    #[cfg(target_os = "linux")]
    THROUGH_STEP.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// [`spawn_in`], through the start step `step` on Linux when given (ADR-0160): the node forks nothing for it.
pub(crate) fn spawn_via(
    config: &PtyConfig,
    folder: Option<&crate::HeldFolder>,
    step: Option<&std::path::Path>,
) -> io::Result<Box<dyn Pty>> {
    let (child, writer) = start_child(config, folder, false, false, step)?;
    start_reader(child, writer)
}

/// A new terminal pair for [`start_child`], both sides close-on-exec, and the guard of [`SPAWN_LOCK`] when the pair had to be made
/// without the flag and marked after: then it is held until the start is done, as before. Linux makes the pair with the flag in one step
/// and needs no guard (t-3337), unless its kernel cannot.
#[allow(clippy::type_complexity)] // the pair and the guard the caller keeps for the start
fn new_pty(
    ws: &mut libc::winsize,
) -> io::Result<(OwnedFd, OwnedFd, Option<std::sync::MutexGuard<'static, ()>>)> {
    // Debug builds only: the system's own refusal of a terminal, for a test that must not use up the machine's (t-14133).
    #[cfg(debug_assertions)]
    if let Some(n) = std::env::var_os("AGORA_TEST_PTY_REFUSED") {
        let full = NO_TERMINAL_LEFT.first().copied().filter(|_| n == "full");
        return Err(io::Error::from_raw_os_error(full.unwrap_or(libc::EIO)));
    }
    #[cfg(target_os = "linux")]
    if let Some((master, slave)) = crate::linux::open_pty(ws)? {
        return Ok((master, slave, None));
    }
    let guard = SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut master, mut slave) = (-1, -1);
    // SAFETY: the out-pointers are valid; null name/termios are allowed; `ws` outlives the call. The
    // pointer mutability of the last three parameters differs between Linux (`*const`) and macOS (`*mut`),
    // so mutable pointers are passed, which coerce to both.
    #[allow(clippy::unnecessary_mut_passed)] // required by the macOS signature, see above
    let r = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            ws,
        )
    };
    cvt(r)?;
    // SAFETY: openpty returned two fresh descriptors that nothing else owns.
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    // Neither side may leak into unrelated processes. The child gets the slave as stdin/stdout/stderr
    // (duplicated by `Command`, which clears the flag on those copies).
    for fd in [&master, &slave] {
        // SAFETY: plain fcntl on a descriptor we own.
        cvt(unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) })?;
    }
    Ok((master, slave, Some(guard)))
}

/// What a terminal agent's own process does before its program runs, made before it starts so that applying it takes system calls
/// only: [`start_child`] applies it between fork and exec (ADR-0160: a start step of its own applies the same, in the same order).
pub(crate) struct TerminalSteps {
    /// The held folder to move into (F1012), never by its path.
    pub(crate) held: Option<libc::c_int>,
    /// ADR-0151: the agent's own user and mount namespace.
    #[cfg(target_os = "linux")]
    pub(crate) namespaces: Option<crate::linux::NamespacePlan>,
    /// t-4050: where a terminal space of its own was entered, the socket that takes the master of the agent's own terminal, made
    /// there ([`crate::linux::make_own_terminal`]) in place of the node's pair.
    #[cfg(target_os = "linux")]
    pub(crate) own_terminal: Option<libc::c_int>,
    /// ADR-0079 decision 8: `SIGHUP` when the process that started it ends (Linux).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) die_with_parent: bool,
    pub(crate) limits: crate::ProcessLimits,
    /// ADR-0162 (b): the one descriptor from 3 that stays open across the `exec` ([`keep_passed`]).
    pub(crate) pass: Option<libc::c_int>,
    /// ADR-0047: the Landlock rules, made with the grants opened and checked (#1150, #1146).
    #[cfg(target_os = "linux")]
    pub(crate) ruleset: Option<crate::linux::Ruleset>,
}

impl TerminalSteps {
    /// Applies the steps to the calling process, whose descriptor 0 is its terminal: the held folder, every descriptor from 3
    /// close-on-exec, the namespaces (with a terminal space, the agent's own terminal made in it), the parent-death signal, a session of its own with the terminal as its controlling one, the
    /// limits and Landlock, in that order.
    ///
    /// # Safety
    /// Only in a process about to `exec` (between fork and exec, or a start step): it calls async-signal-safe functions only (fchdir,
    /// fcntl, getrlimit, setsid, ioctl, setrlimit; on Linux also unshare, open, write, close, mount and the Landlock calls).
    pub(crate) unsafe fn apply(&self) -> io::Result<()> {
        // SAFETY: the caller's contract above: a process about to `exec`, async-signal-safe calls only.
        unsafe {
            if let Some(fd) = self.held {
                cvt(libc::fchdir(fd))?;
            }
            // The agent keeps the terminal (0, 1, 2) and nothing else: not what this process was handed at its start (a pipe of
            // its starter, a log), and not a descriptor another thread of this process has open without close-on-exec at this
            // moment. Where a pipe is not made close-on-exec in one step (macOS: std makes it, then marks it), a pipe another thread
            // was making (a `git` whose output the node reads, another start's `exec` report) stayed open in the agent for its whole
            // life, and whoever waited for that pipe's end waited as long (#1011). Marked here, not closed, so std's own pipe that
            // reports a failed `exec` to the parent still works; it all closes at `exec`.
            cloexec_from(3);
            // ADR-0162 (b): but the descriptor the start passes.
            if let Some(fd) = self.pass {
                keep_passed(fd)?;
            }
            // ADR-0151: before the parent-death signal (set after any change of credentials) and long before Landlock, which then
            // refuses the agent every mount. A refused `unshare` changed nothing, so the agent starts as before; a step after it
            // failing ends the start (the process would be half in a namespace).
            #[cfg(target_os = "linux")]
            let entered = match &self.namespaces {
                Some(plan) => match crate::linux::enter_namespaces(plan) {
                    Ok(()) => Some(plan.terminals()),
                    Err((crate::linux::NamespaceStep::Unshare, _)) => None,
                    Err((_, errno)) => return Err(io::Error::from_raw_os_error(errno)),
                },
                None => None,
            };
            // t-4050: the node's terminal has no name in a terminal space of its own (F2423): the agent gets one of that space, and
            // the node its master. Before `setsid`, so that terminal becomes the controlling one. Where `unshare` was refused the
            // node is told so, never left to guess from silence; any failure here ends the start.
            #[cfg(target_os = "linux")]
            if let Some(back) = self.own_terminal {
                match entered {
                    Some(true) => crate::linux::make_own_terminal(back)?,
                    _ => crate::linux::say_node_pair(back)?,
                }
            }
            #[cfg(target_os = "linux")]
            if self.die_with_parent {
                cvt(libc::prctl(
                    libc::PR_SET_PDEATHSIG,
                    libc::SIGHUP as libc::c_ulong,
                ))?;
            }
            // New session so the child leads its own process group, then make the PTY its controlling terminal.
            cvt(libc::setsid())?;
            cvt(libc::ioctl(0, libc::TIOCSCTTY as _, 0))?;
            if let Some(secs) = self.limits.cpu_seconds {
                set_limit(libc::RLIMIT_CPU as _, secs)?;
            }
            #[cfg(target_os = "linux")]
            if let Some(bytes) = self.limits.memory_bytes {
                set_limit(libc::RLIMIT_AS as _, bytes)?;
            }
            #[cfg(target_os = "linux")]
            if let Some(r) = &self.ruleset {
                if let Some(terminals) = entered {
                    r.allow_mounted(terminals)?;
                }
                r.enforce()?;
            }
            give_files_back();
            Ok(())
        }
    }
}

/// Starts `config` on a new PTY in a session of its own and returns the child and the master. `die_with_parent` (Linux only,
/// ADR-0079 decision 8): the child's first process gets `SIGHUP` when the process that started it ends; the kernel ties this to the
/// *thread* that forked, so the caller starts from a thread that lives as long as the process. `clear_env`: the child gets exactly
/// `config.env` (plus a default `TERM`) and nothing of this process's own environment. `step` (Linux only, ADR-0160): the agora binary
/// to start as `agora start-step` with `posix_spawn`, which applies the same [`TerminalSteps`] and becomes the agent, so this process
/// forks nothing; `None` forks and applies them in the child, as the holder does.
pub(crate) fn start_child(
    config: &PtyConfig,
    folder: Option<&crate::HeldFolder>,
    die_with_parent: bool,
    clear_env: bool,
    step: Option<&std::path::Path>,
) -> io::Result<(Child, File)> {
    match start_child_with(config, folder, die_with_parent, clear_env, step, None)? {
        (Started::Child(child), master) => Ok((child, master)),
        // Only a start with a holder to ask is held.
        (Started::Held(_), _) => Err(io::Error::other("held start without a holder")),
    }
}

/// ADR-0160 Amendment A (t-6584 step 4): asks the machine's holder to run the confining step, with the node's own image, the step's
/// end of its socket and a copy of the master beside the request, in that order.
pub(crate) type HolderAsk<'a> = crate::HeldAsk<'a>;

/// What [`start_child_with`] started: the node's own child, or (ADR-0160 Amendment A) an agent the holder runs, by its process id.
pub(crate) enum Started {
    Child(Child),
    /// Only Linux and macOS start through the holder (ADR-0160 Amendment A); elsewhere this is never made.
    #[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
    Held(u32),
}

/// [`start_child`], and (Linux, a confined start through the step, ADR-0160 Amendment A) when `holder` is given it first asks the
/// holder to run the step: on `Spawned` this process converses with it on its own end of the socket and returns the agent's process
/// id and its final master; on `NotHere` it starts the step itself with the same plan and descriptors, as without a holder (the login
/// a start passes is taken once, so the fallback cannot be a second start of its own).
pub(crate) fn start_child_with(
    config: &PtyConfig,
    folder: Option<&crate::HeldFolder>,
    die_with_parent: bool,
    clear_env: bool,
    step: Option<&std::path::Path>,
    holder: Option<HolderAsk<'_>>,
) -> io::Result<(Started, File)> {
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let _ = holder;
    // ADR-0162 (b): taken first, so this process's copy closes when this returns, on every path.
    let passed = config.pass.as_ref().map(|p| p.take()).transpose()?;
    let mut ws = winsize(config.cols, config.rows);
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let (master, slave, mut _guard) = new_pty(&mut ws).map_err(terminal_refused)?;

    let Some((program, args)) = config.argv.split_first() else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "argv is empty"));
    };
    #[cfg(target_os = "macos")]
    let (program, args, git_config) = match &config.sandbox {
        Some(sb) => {
            let a: Vec<std::ffi::OsString> = args.iter().map(Into::into).collect();
            // G014: the agent's own terminal by its name, and no other.
            let own = crate::macos::terminal_name(slave.as_raw_fd());
            crate::macos::wrap(sb, program.as_ref(), &a, own.as_deref())?
        }
        None => (
            program.into(),
            args.iter()
                .map(Into::into)
                .collect::<Vec<std::ffi::OsString>>(),
            None,
        ),
    };
    let mut cmd = Command::new(program);
    cmd.args(args);
    // F1012: in a held folder the child moves into the folder the handle holds (below), never by its path.
    let held = folder.map(|f| f.dir.as_raw_fd());
    if let (Some(cwd), None) = (&config.cwd, held) {
        cmd.current_dir(cwd);
    }
    if clear_env {
        cmd.env_clear();
    } else {
        for (name, _) in std::env::vars_os() {
            if crate::env_removed(&name, &config.env_remove) {
                cmd.env_remove(name);
            }
        }
    }
    if !config.env.iter().any(|(k, _)| k == "TERM") {
        cmd.env("TERM", "xterm-256color");
    }
    cmd.envs(config.env.iter().map(|(k, v)| (k, v)));
    // ADR-0151: a confined agent gets a user and mount namespace of its own (a private /dev/shm, and its own terminal space when a
    // grant reaches /dev/pts) where the node's probe at start said yes; elsewhere it starts as before.
    #[cfg(target_os = "linux")]
    let namespaces = config
        .sandbox
        .as_ref()
        .filter(|_| crate::agent_namespaces() == crate::NamespaceSupport::Yes)
        .map(|sb| {
            crate::linux::NamespacePlan::new(sb.write.iter().any(|p| crate::reaches_terminals(p)))
        });
    // Made before the fork: the child only applies it. F2423: an agent given a terminal space of its own gets no grant on the
    // machine's /dev/pts (it stays visible, so the agent's own terminal keeps its name, and a pty of the private devpts and one of the
    // machine's with the same number cannot be mixed up into a reach): the grants that reach it are left out of its rules.
    #[cfg(target_os = "linux")]
    let ruleset = config
        .sandbox
        .as_ref()
        .map(|sb| {
            if namespaces.as_ref().is_some_and(|plan| plan.terminals()) {
                let mut narrowed = sb.clone();
                narrowed.write.retain(|p| !crate::reaches_terminals(p));
                crate::linux::ruleset(&narrowed, folder, config.cwd.as_deref())
            } else {
                crate::linux::ruleset(sb, folder, config.cwd.as_deref())
            }
        })
        .transpose()?;
    // G014: the agent's own terminal, granted by itself (no other terminal of the user is in its grants).
    #[cfg(target_os = "linux")]
    if let Some(r) = &ruleset {
        r.allow_terminal(slave.as_raw_fd())?;
    }
    let limits = config.limits;
    #[cfg(target_os = "linux")]
    let git_config = ruleset.as_ref().and_then(|r| r.git_config.as_deref());
    #[cfg(target_os = "macos")]
    let git_config = git_config.as_deref();
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(file) = git_config {
        cmd.envs(crate::git_config_env(file));
    }
    #[cfg(target_os = "linux")]
    if let Some(step) = step {
        // F1012: as below, checked last.
        if folder.is_some_and(|f| !f.in_place()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::FolderMoved,
            ));
        }
        let plan = crate::linuxstep::Plan {
            program: cmd.get_program().to_owned(),
            args: cmd.get_args().map(ToOwned::to_owned).collect(),
            env: final_env(&cmd, clear_env),
            cwd: cmd.get_current_dir().map(Into::into),
            held: held.is_some(),
            die_with_parent,
            limits,
            namespaces: namespaces.as_ref().map(|n| n.parts()),
            ruleset_handled: ruleset.as_ref().map(|r| r.parts().1),
            pipes: false,
            pass: config.pass.as_ref().map(|p| p.env().into()),
            background: false,
        };
        if let Some(ask) = holder {
            let (ours, theirs) = crate::linuxstep::socket_pair()?;
            let image: OwnedFd = File::open(OWN_IMAGE)?.into();
            let beside = [
                crate::TerminalHandle { fd: image },
                crate::TerminalHandle { fd: theirs },
                crate::TerminalHandle {
                    fd: master.try_clone()?,
                },
            ];
            let asked = ask(&beside.iter().collect::<Vec<_>>(), None)?;
            // What went beside the request is the holder's now: this side's copies would keep the step's socket open, so its
            // answer would never end.
            drop(beside);
            if let crate::HeldSpawn::Spawned(pid) = asked {
                let own = crate::linuxstep::converse(
                    &ours,
                    &plan,
                    crate::linuxstep::Streams::Terminal(slave),
                    held,
                    ruleset.as_ref(),
                    passed.as_ref().map(AsRawFd::as_raw_fd),
                )?;
                // t-4050: the master of the agent's own terminal, when the step made one in its terminal space.
                return Ok((Started::Held(pid), File::from(own.unwrap_or(master))));
            }
            // `NotHere`: nothing ran; the node's own start below, with the same plan.
        }
        let (child, own) = crate::linuxstep::start(
            step,
            &plan,
            crate::linuxstep::Streams::Terminal(slave),
            held,
            ruleset.as_ref(),
            passed.as_ref().map(AsRawFd::as_raw_fd),
            config.spawned.as_ref(),
            None,
        )?;
        // t-4050: the master of the agent's own terminal, when the step made one in its terminal space.
        return Ok((Started::Child(child), File::from(own.unwrap_or(master))));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = step;
    // ADR-0160 Amendment A decision 3 (t-6584 step 7): a confined start asks the holder to run the program the node built (the
    // Seatbelt profile is in its argv), with the held folder, the terminal pair and the login beside the request.
    #[cfg(target_os = "macos")]
    if let (Some(ask), Some(f), Some(_)) = (holder, folder, &config.sandbox) {
        let plan = held_plan(&cmd, clear_env, config, limits);
        if let Some(plan) = plan {
            // F1012: as below, checked last, with the profile already made from the paths.
            if !f.in_place() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    crate::FolderMoved,
                ));
            }
            let mut beside = vec![
                crate::TerminalHandle {
                    fd: f.dir.try_clone()?.into(),
                },
                crate::TerminalHandle {
                    fd: master.try_clone()?,
                },
                crate::TerminalHandle {
                    fd: slave.try_clone()?,
                },
            ];
            if let Some(p) = &passed {
                beside.push(crate::TerminalHandle { fd: p.try_clone()? });
            }
            // Not under the spawn lock: receiving the holder's answer takes it (the descriptors that come back are marked
            // close-on-exec under it here), and a thread that holds it while asking would wait for itself.
            drop(_guard.take());
            let asked = ask(&beside.iter().collect::<Vec<_>>(), Some(&plan))?;
            // What went beside the request is the holder's now: this side's copies would keep the terminal open after the agent ends.
            drop(beside);
            if let crate::HeldSpawn::Spawned(pid) = asked {
                return Ok((Started::Held(pid), File::from(master)));
            }
            // `NotHere`: nothing ran; the node's own start below, as without a holder, under the lock again.
            _guard = Some(SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner()));
        }
    }
    let pass_fd = passed.as_ref().map(AsRawFd::as_raw_fd);
    if let (Some(p), Some(fd)) = (&config.pass, pass_fd) {
        cmd.env(p.env(), fd.to_string());
    }
    cmd.stdin(Stdio::from(slave.try_clone()?));
    cmd.stdout(Stdio::from(slave.try_clone()?));
    cmd.stderr(Stdio::from(slave));
    // t-4050: with a terminal space of its own the child sends back the master of the terminal it makes there.
    #[cfg(target_os = "linux")]
    let back = match &namespaces {
        Some(plan) if plan.terminals() => Some(crate::linuxstep::socket_pair()?),
        _ => None,
    };
    let steps = TerminalSteps {
        held,
        #[cfg(target_os = "linux")]
        own_terminal: back.as_ref().map(|(_, theirs)| theirs.as_raw_fd()),
        #[cfg(target_os = "linux")]
        namespaces,
        die_with_parent,
        limits,
        pass: pass_fd,
        #[cfg(target_os = "linux")]
        ruleset,
    };
    // SAFETY: runs between fork and exec, and `apply` only calls async-signal-safe functions on values made before the fork. `held`
    // is a descriptor of `folder`, which the caller keeps open until `spawn` returns.
    unsafe {
        cmd.pre_exec(move || steps.apply());
    }
    // F1012: checked last, with the confinement already made from the paths, so a folder swapped since it was held is not started in.
    if folder.is_some_and(|f| !f.in_place()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            crate::FolderMoved,
        ));
    }
    let child = cmd.spawn();
    drop(passed);
    let child = child?;
    drop(cmd); // closes the parent's copies of the slave side, so EOF/EIO reaches the reader on exit
               // The `exec` succeeded, so what the child said about its terminal is already there: the master of its own (the node's pair is
               // then closed here), or that it stays on the node's pair (a refused `unshare`). Anything else is a failed start.
    #[cfg(target_os = "linux")]
    if let Some((ours, theirs)) = back {
        drop(theirs);
        match crate::linux::take_start_terminal(ours.as_raw_fd()) {
            Ok(crate::linux::StartTerminal::Own(own)) => {
                return Ok((Started::Child(child), File::from(own)))
            }
            Ok(crate::linux::StartTerminal::NodePair) => {}
            Err(e) => {
                let mut child = child;
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        }
    }

    Ok((Started::Child(child), File::from(master)))
}

/// ADR-0160 Amendment A decision 3 (t-6584 step 7): what the node asks its holder to run for a confined start `cmd` (argv with the
/// profile in it, and the whole environment the start gives). `None` when any of it is not UTF-8, which the link cannot carry: the
/// node starts the agent itself.
#[cfg(target_os = "macos")]
fn held_plan(
    cmd: &Command,
    cleared: bool,
    config: &PtyConfig,
    limits: crate::ProcessLimits,
) -> Option<crate::HeldStartPlan> {
    let text = |s: &std::ffi::OsStr| s.to_str().map(str::to_string);
    let mut argv = vec![text(cmd.get_program())?];
    for a in cmd.get_args() {
        argv.push(text(a)?);
    }
    let mut env = Vec::new();
    for (k, v) in final_env(cmd, cleared) {
        env.push((text(&k)?, text(&v)?));
    }
    Some(crate::HeldStartPlan {
        argv,
        env,
        cols: config.cols,
        rows: config.rows,
        cpu_seconds: limits.cpu_seconds,
        memory_bytes: limits.memory_bytes,
        pass_env: config.pass.as_ref().map(|p| p.env().to_string()),
    })
}

/// ADR-0160 Amendment A decision 3 (t-6584 step 7): the holder's start of a confined terminal agent, see
/// [`crate::start_confined_in_holder`]. The steps are the ones every terminal agent's own process takes ([`TerminalSteps`]): the held
/// folder by descriptor, every descriptor from 3 close-on-exec (but the login's), a session of its own with `slave` as its
/// controlling terminal, the limits. Nothing of this process's environment is passed on.
#[cfg(target_os = "macos")]
pub(crate) fn start_confined_in_holder(
    argv: &[String],
    env: &[(String, String)],
    limits: crate::ProcessLimits,
    held: OwnedFd,
    slave: OwnedFd,
    login: Option<(&str, OwnedFd)>,
) -> io::Result<Child> {
    let Some((program, args)) = argv.split_first() else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "argv is empty"));
    };
    // As every start: no other start of ours is between making a descriptor and marking it close-on-exec while this one forks.
    let _guard = SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cmd = Command::new(program);
    cmd.args(args);
    cmd.env_clear();
    cmd.envs(env.iter().map(|(k, v)| (k, v)));
    let pass = login.as_ref().map(|(_, fd)| fd.as_raw_fd());
    if let (Some((name, _)), Some(fd)) = (&login, pass) {
        cmd.env(name, fd.to_string());
    }
    cmd.stdin(Stdio::from(slave.try_clone()?));
    cmd.stdout(Stdio::from(slave.try_clone()?));
    cmd.stderr(Stdio::from(slave.try_clone()?));
    let steps = TerminalSteps {
        held: Some(held.as_raw_fd()),
        die_with_parent: false,
        limits,
        pass,
    };
    // SAFETY: runs between fork and exec, and `apply` only calls async-signal-safe functions on values made before the fork. `held` is
    // a descriptor this function keeps open until `spawn` returns.
    unsafe {
        cmd.pre_exec(move || steps.apply());
    }
    let child = cmd.spawn();
    drop(login);
    drop(held);
    drop(slave);
    child
}

/// The whole environment `cmd` gives its child, as std makes it at the start (a `BTreeMap`, so in the same order): this process's own
/// unless `cleared`, then the command's changes. The start step gets it in its plan and starts the agent with exactly it.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn final_env(cmd: &Command, cleared: bool) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    let mut env: std::collections::BTreeMap<std::ffi::OsString, std::ffi::OsString> = if cleared {
        std::collections::BTreeMap::new()
    } else {
        std::env::vars_os().collect()
    };
    for (k, v) in cmd.get_envs() {
        match v {
            Some(v) => env.insert(k.to_owned(), v.to_owned()),
            None => env.remove(k),
        };
    }
    env.into_iter().collect()
}

/// The consumer-side reader thread of an ordinary [`UnixPty`].
pub(crate) fn start_reader(child: Child, writer: File) -> io::Result<Box<dyn Pty>> {
    install_interrupt_handler();
    let mut read_side = writer.try_clone()?;
    let (tx, output) = sync_channel::<Vec<u8>>(QUEUE);
    let mut child = child;
    let slot = Arc::new(WriterSlot::default());
    let ends = Arc::clone(&slot);
    let reader = std::thread::Builder::new()
        .name("agora-pty-reader".into())
        .spawn(move || {
            let mut buf = vec![0u8; CHUNK];
            // EIO (Linux) or 0 (macOS) means the slave side closed: the process is gone.
            loop {
                match read_side.read(&mut buf) {
                    Ok(n) if n > 0 && tx.send(buf[..n].to_vec()).is_ok() => {}
                    // A signal (ours, or one sent to the whole process) is not the end.
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Ok(0) | Err(_) => break,
                    // Nobody takes the output any more (the terminal was dropped): not the program's end.
                    Ok(_) => return,
                }
            }
            // Nothing can read the terminal's input any more: a write blocked on it never ends by itself.
            ends.end();
        })
        .inspect_err(|_| {
            // The child is already running: do not leave it behind (or as a zombie) when the reader cannot start.
            let _ = child.kill();
            let _ = child.wait();
        })?;
    Ok(Box::new(UnixPty {
        child,
        writer,
        output,
        reader: Some(reader),
        exited: false,
        reaped: Arc::new(AtomicBool::new(false)),
        slot,
    }))
}

impl Pty for UnixPty {
    fn output(&self) -> &Receiver<Vec<u8>> {
        &self.output
    }

    fn write_input(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.slot.write(&mut self.writer, bytes)
    }

    fn resize(&mut self, cols: u16, rows: u16) -> io::Result<()> {
        let ws = winsize(cols, rows);
        // SAFETY: valid master fd and a pointer to a live winsize.
        cvt(unsafe { libc::ioctl(self.writer.as_raw_fd(), libc::TIOCSWINSZ as _, &ws) }).map(|_| ())
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn kill(&mut self) -> io::Result<()> {
        if self.exited {
            return Ok(());
        }
        kill_group(self.child.id())
    }

    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let s = self.child.try_wait()?.map(status);
        if s.is_some() {
            self.exited = true;
            self.reaped.store(true, Ordering::Release);
            self.slot.end();
        }
        Ok(s)
    }

    fn wait(&mut self) -> io::Result<ExitStatus> {
        let s = status(self.child.wait()?);
        self.exited = true;
        self.reaped.store(true, Ordering::Release);
        self.slot.end();
        Ok(s)
    }

    fn control(&self) -> io::Result<crate::PtyControl> {
        Ok(crate::PtyControl {
            inner: Arc::new(UnixControl {
                input: Mutex::new(self.writer.try_clone()?),
                master: self.writer.try_clone()?,
                pid: self.child.id(),
                reaped: Arc::clone(&self.reaped),
                slot: Arc::clone(&self.slot),
            }),
        })
    }

    fn foreground_pid(&self) -> io::Result<u32> {
        // SAFETY: valid master fd.
        let pgid = cvt(unsafe { libc::tcgetpgrp(self.writer.as_raw_fd()) })?;
        Ok(pgid as u32)
    }
}

impl Drop for UnixPty {
    fn drop(&mut self) {
        let _ = self.kill();
        // Release our ends of the master before waiting. A child blocked writing into a full terminal
        // cannot finish dying (macOS) until the master is drained or closed, so waiting first would hang.
        // Dropping the receiver makes the reader thread exit and close its duplicate of the master. F517805: a [`crate::PtyControl`]
        // someone still has keeps the master open, so what comes is read away until the child is collected.
        let _reading = crate::unixhold::ReadAway::start(&self.writer);
        self.output = sync_channel(1).1;
        if let Ok(null) = File::open(NULL_DEVICE) {
            drop(std::mem::replace(&mut self.writer, null));
        }
        let _ = self.child.wait();
        self.reaped.store(true, Ordering::Release);
        self.slot.end();
        // Do not join the reader: a descendant that outlived the group could keep the PTY open.
        drop(self.reader.take());
    }
}

/// See [`crate::open_dir`]: `open(O_DIRECTORY)`, close-on-exec as every std open.
pub(crate) fn open_dir(path: &std::path::Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY)
        .open(path)
}

/// See [`crate::visit_dir`]: `fdopendir` on a duplicate of the handle, `readdir`, and `fstatat(AT_SYMLINK_NOFOLLOW)` for each name, so
/// every entry is described from the folder the handle holds and no link is followed.
pub(crate) fn visit_dir(
    dir: &File,
    visitor: &mut dyn FnMut(crate::DirItem) -> std::ops::ControlFlow<()>,
) -> io::Result<()> {
    use std::ffi::{CStr, OsStr};
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: duplicating a live descriptor we own; the copy is owned by the `DIR` below and closed with it.
    let fd = unsafe { libc::fcntl(dir.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is a fresh descriptor of a directory; on success `fdopendir` takes it over.
    let stream = unsafe { libc::fdopendir(fd) };
    if stream.is_null() {
        let e = io::Error::last_os_error();
        // SAFETY: `fdopendir` failed, so `fd` is still ours to close.
        unsafe { libc::close(fd) };
        return Err(e);
    }
    struct Stream(*mut libc::DIR);
    impl Drop for Stream {
        fn drop(&mut self) {
            // SAFETY: a stream from `fdopendir`, closed once (with its descriptor).
            unsafe { libc::closedir(self.0) };
        }
    }
    let stream = Stream(stream);
    // A duplicate shares its position with the original: start from the first entry whatever was read before.
    // SAFETY: a live stream.
    unsafe { libc::rewinddir(stream.0) };
    loop {
        // `readdir` tells a failure from the end of the folder only through errno, so it is cleared first.
        let checked = clear_errno();
        // SAFETY: a live stream; the entry stays valid until the next `readdir` on it, and is copied before that.
        let entry = unsafe { libc::readdir(stream.0) };
        if entry.is_null() {
            let e = io::Error::last_os_error();
            if checked && e.raw_os_error().is_some_and(|code| code != 0) {
                return Err(e);
            }
            break;
        }
        // SAFETY: `d_name` is a NUL-terminated name inside the entry just returned.
        let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) };
        if name.to_bytes() == b"." || name.to_bytes() == b".." {
            continue;
        }
        // SAFETY: zeroed `stat` is a valid out-buffer.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: the stream's descriptor, a name from it, a live out-buffer; links are described, not followed.
        let r = unsafe {
            libc::fstatat(
                libc::dirfd(stream.0),
                name.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if r != 0 {
            // Gone since `readdir` returned it: like `DirEntry::metadata` failing, it is left out.
            continue;
        }
        let modified = u64::try_from(st.st_mtime)
            .ok()
            .map_or(std::time::UNIX_EPOCH, |s| {
                std::time::UNIX_EPOCH
                    + std::time::Duration::new(s, u32::try_from(st.st_mtime_nsec).unwrap_or(0))
            });
        let item = crate::DirItem {
            name: OsStr::from_bytes(name.to_bytes()).to_os_string(),
            is_dir: st.st_mode & libc::S_IFMT == libc::S_IFDIR,
            len: u64::try_from(st.st_size).unwrap_or(0),
            modified,
        };
        if visitor(item).is_break() {
            break;
        }
    }
    Ok(())
}

/// Sets this thread's errno to 0 (std has no setter); false where that is not known how, and errno must then not be trusted.
fn clear_errno() -> bool {
    #[cfg(target_os = "linux")]
    // SAFETY: the calling thread's own errno slot, always valid.
    unsafe {
        *libc::__errno_location() = 0;
    }
    #[cfg(target_os = "macos")]
    // SAFETY: the calling thread's own errno slot, always valid.
    unsafe {
        *libc::__error() = 0;
    }
    cfg!(any(target_os = "linux", target_os = "macos"))
}

/// Makes `cmd` start in a session of its own (`setsid` in the child before `exec`), detached from this process's terminal: see
/// [`crate::spawn_detached`].
pub(crate) fn detach(cmd: &mut Command) {
    // SAFETY: `setsid` and `cloexec_from`'s system calls are async-signal-safe and touch no memory of the parent; the child is a fresh
    // fork here.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            // Only standard input, output and error (already redirected) reach the daemon: any other descriptor this process got from
            // its own caller without close-on-exec (a pipe a script reads to its end) is closed at exec, so the caller is never kept
            // waiting. Marked rather than closed, so the runtime's own exec-error pipe still works. t-2936: in one call on Linux; a
            // call per descriptor up to the limit took the child 21 ms longer before its `exec` under a soft limit of 65,536 or more.
            cloexec_from(3);
            // The holder and the hub raise their own.
            give_files_back();
            Ok(())
        });
    }
}

/// The child a caught stop request is passed on to (0: none), and whether one was caught: see [`crate::catch_stop_requests`].
static STOP_TARGET: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static STOP_CAUGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The first stop request's signal (0: none yet), for [`end_as_stopped`].
static STOP_SIGNAL: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
/// See [`catch_stop_requests_once`]: a second request ends the process at once.
static STOP_ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// When the first stop request came (the monotonic clock, in ms), for [`STOP_ECHO_MS`].
static STOP_AT_MS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// The end of [`stop_pipe`] the handler writes to, once somebody waits (-1: nobody yet).
static STOP_WAKE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

/// #1119 item 4: with [`catch_stop_requests_once`], a request less than this long after the first is the same stop reaching the process
/// again, not a second one: Ctrl-C on a foreground `agora supervise node` signals the node and its supervisor (one process group), and
/// the supervisor passes its own on; a service manager may signal the whole group as well as the supervisor. A deliberate second request
/// comes later than this.
const STOP_ECHO_MS: i64 = 1000;

/// The monotonic clock in ms (`clock_gettime` is async-signal-safe).
// `time_t` and `c_long` are 32 bits wide on some Unix targets: the conversions are not useless there.
#[allow(clippy::useless_conversion)]
fn monotonic_ms() -> i64 {
    // SAFETY: an all-zero timespec is valid to be written into.
    let mut ts: libc::timespec = unsafe { std::mem::zeroed() };
    // SAFETY: a valid pointer to a timespec; `CLOCK_MONOTONIC` exists on every Unix this builds for.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    i64::from(ts.tv_sec)
        .saturating_mul(1000)
        .saturating_add(i64::from(ts.tv_nsec) / 1_000_000)
}

/// This thread's errno, for a signal handler, which must leave it as it found it; `None` where it is not known how.
fn errno_slot() -> Option<*mut libc::c_int> {
    #[cfg(target_os = "linux")]
    // SAFETY: only gives the address of the calling thread's own errno; async-signal-safe.
    return Some(unsafe { libc::__errno_location() });
    #[cfg(target_os = "macos")]
    // SAFETY: as above.
    return Some(unsafe { libc::__error() });
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    None
}

extern "C" fn on_stop_request(sig: libc::c_int) {
    // SAFETY: the calling thread's own errno slot, always valid.
    let errno = errno_slot().map(|slot| (slot, unsafe { *slot }));
    stop_requested_by(sig);
    if let Some((slot, was)) = errno {
        // SAFETY: as above, the same thread.
        unsafe { *slot = was };
    }
}

fn stop_requested_by(sig: libc::c_int) {
    use std::sync::atomic::Ordering::SeqCst;
    // Only lock-free atomics, `clock_gettime`, `kill`, `signal`, `raise` and `write`, all async-signal-safe.
    if STOP_ONCE.load(SeqCst) && STOP_CAUGHT.load(SeqCst) {
        if monotonic_ms().saturating_sub(STOP_AT_MS.load(SeqCst)) < STOP_ECHO_MS {
            // The first request again (see STOP_ECHO_MS): the clean stop goes on.
            return;
        }
        // SAFETY: async-signal-safe calls on this process: the default action of `sig`, then `sig` itself, which ends it.
        unsafe {
            libc::signal(sig, libc::SIG_DFL);
            libc::raise(sig);
        }
        return;
    }
    let _ = STOP_SIGNAL.compare_exchange(0, sig, SeqCst, SeqCst);
    // Before the request is said caught, so a handler that sees it caught also sees when.
    let _ = STOP_AT_MS.compare_exchange(0, monotonic_ms(), SeqCst, SeqCst);
    STOP_CAUGHT.store(true, SeqCst);
    // After the store: who is woken by this sees it. Never blocks (the pipe is non-blocking; a full one has woken already).
    let wake = STOP_WAKE.load(SeqCst);
    if wake >= 0 {
        // SAFETY: one byte from a valid buffer to a descriptor this process never closes.
        unsafe { libc::write(wake, b"s".as_ptr().cast(), 1) };
    }
    let pid = STOP_TARGET.load(SeqCst);
    if pid > 0 {
        // SAFETY: plain system call on a pid number.
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
}

/// See [`crate::catch_stop_requests_once`].
pub(crate) fn catch_stop_requests_once() -> io::Result<()> {
    STOP_ONCE.store(true, std::sync::atomic::Ordering::SeqCst);
    for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // A signal ignored on entry (`nohup`, a background job of a shell without job control) stays ignored, as it was before.
        // SAFETY: an all-zero sigaction is valid to be written into.
        let mut old: libc::sigaction = unsafe { std::mem::zeroed() };
        // SAFETY: a null new action only reads the current one into `old`, a valid pointer.
        cvt(unsafe { libc::sigaction(sig, std::ptr::null(), &mut old) })?;
        if old.sa_sigaction == libc::SIG_IGN {
            continue;
        }
        catch_one(sig)?;
    }
    Ok(())
}

/// See [`crate::catch_stop_requests`]. A child started after this gets the default actions back at `exec` (caught signals are reset).
pub(crate) fn catch_stop_requests() -> io::Result<()> {
    for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        catch_one(sig)?;
    }
    Ok(())
}

fn catch_one(sig: libc::c_int) -> io::Result<()> {
    // SAFETY: an all-zero sigaction is valid; the handler only calls async-signal-safe functions.
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = on_stop_request as extern "C" fn(libc::c_int) as libc::sighandler_t;
    action.sa_flags = libc::SA_RESTART;
    // SAFETY: valid pointers to a filled action; the old action is not wanted.
    unsafe { libc::sigemptyset(&mut action.sa_mask) };
    // SAFETY: as above.
    cvt(unsafe { libc::sigaction(sig, &action, std::ptr::null_mut()) })?;
    Ok(())
}

pub(crate) fn others_can_read(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o044 != 0
}

/// For [`crate::open_append_owner_created`]: a file these options create is the user's only (0600).
pub(crate) fn owner_only_on_create(options: &mut std::fs::OpenOptions) {
    std::os::unix::fs::OpenOptionsExt::mode(options, 0o600);
}

/// For [`crate::close_to_others`]: clears the group and other bits, keeps the owner's (and the special) bits as they are. A folder
/// others may write in (sticky, or other-writable) is shared on purpose: `InvalidInput`, unchanged.
pub(crate) fn close_to_others(path: &std::path::Path, meta: &std::fs::Metadata) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = meta.permissions().mode() & 0o7777;
    if meta.is_dir() && mode & (0o1000 | 0o002) != 0 {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let closed = mode & !0o077;
    if closed == mode {
        return Ok(());
    }
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(closed))
}

/// See [`crate::open_append_private`] (`append`) and [`crate::open_lock_private`] (read and write): the folder is opened as itself (`O_DIRECTORY|O_NOFOLLOW`) and the log is created or opened
/// relative to that descriptor (`openat` with `O_NOFOLLOW`), so neither can be swapped for a link between a check and the open. A new
/// log is created exclusively with mode 0600; an existing one must be a regular file with one name, owned by this user, and is made
/// 0600 through its descriptor when others could read it.
pub(crate) fn open_private(
    dir: &std::path::Path,
    name: &std::ffi::OsStr,
    append: bool,
) -> io::Result<std::fs::File> {
    use std::os::unix::ffi::OsStrExt;
    let cdir = std::ffi::CString::new(dir.as_os_str().as_bytes())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: a NUL-terminated path; the descriptor is owned below.
    let dfd = cvt(unsafe {
        libc::open(
            cdir.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    })
    .map_err(|e| match e.raw_os_error() {
        Some(libc::ELOOP) | Some(libc::ENOTDIR) => {
            io::Error::new(io::ErrorKind::InvalidInput, "a link")
        }
        _ => e,
    })?;
    // SAFETY: a descriptor this call just opened and nothing else owns.
    let dir_fd = unsafe { OwnedFd::from_raw_fd(dfd) };
    open_private_at(&dir_fd, name, append)
}

/// [`open_private`] relative to a folder already held open (`dir`, a directory descriptor): the same checks on `name`, no path looked
/// up (#1000, [`crate::ConfinedDir::open_lock`]).
pub(crate) fn open_private_at(
    dir_fd: &impl AsRawFd,
    name: &std::ffi::OsStr,
    append: bool,
) -> io::Result<std::fs::File> {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let refuse = || io::Error::new(io::ErrorKind::InvalidInput, "a link");
    let link_error = |e: io::Error| match e.raw_os_error() {
        Some(libc::ELOOP) | Some(libc::ENOTDIR) => refuse(),
        _ => e,
    };
    let cname = std::ffi::CString::new(name.as_bytes())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    if name.as_bytes().contains(&b'/') {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let access = if append {
        libc::O_WRONLY | libc::O_APPEND
    } else {
        libc::O_RDWR
    };
    let flags = access | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    // SAFETY: a live directory descriptor and a NUL-terminated name.
    let created = unsafe {
        libc::openat(
            dir_fd.as_raw_fd(),
            cname.as_ptr(),
            flags | libc::O_CREAT | libc::O_EXCL,
            0o600 as libc::c_uint,
        )
    };
    if created >= 0 {
        // SAFETY: a descriptor this call just opened.
        return Ok(unsafe { std::fs::File::from_raw_fd(created) });
    }
    let e = io::Error::last_os_error();
    if e.raw_os_error() != Some(libc::EEXIST) {
        return Err(link_error(e));
    }
    // SAFETY: as above.
    // O_NONBLOCK: a FIFO (or a device) planted under the log's name must not hold the open until someone reads it; it is refused below,
    // and a FIFO without a reader is refused at once (ENXIO).
    let fd =
        cvt(unsafe { libc::openat(dir_fd.as_raw_fd(), cname.as_ptr(), flags | libc::O_NONBLOCK) })
            .map_err(|e| match e.raw_os_error() {
                Some(libc::ENXIO) => refuse(),
                _ => link_error(e),
            })?;
    // SAFETY: a descriptor this call just opened.
    let file = unsafe { std::fs::File::from_raw_fd(fd) };
    let m = file.metadata()?;
    // SAFETY: plain call.
    let me = unsafe { libc::geteuid() };
    if !m.is_file() || m.nlink() > 1 {
        return Err(refuse());
    }
    if m.uid() != me {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    // A regular file of this user's: writes block as usual again.
    // SAFETY: plain calls on a descriptor `file` owns.
    unsafe {
        let fl = libc::fcntl(file.as_raw_fd(), libc::F_GETFL);
        if fl < 0 || libc::fcntl(file.as_raw_fd(), libc::F_SETFL, fl & !libc::O_NONBLOCK) < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    if m.mode() & 0o077 != 0 {
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

pub(crate) fn private_file(file: &File) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok(meta.is_file()
        && meta.nlink() == 1
        && meta.mode() & 0o077 == 0
        && !crate::others_can_write(&meta))
}

/// `folder_access` reads, and changes nothing: group or other bits make a folder open to others, 0700 makes it its user's only.
#[test]
fn a_folder_others_may_enter_is_told_and_a_closed_one_is_not() -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    // Under /tmp, which everyone may pass through: a temporary folder under a closed parent (macOS) would be unreachable anyway.
    let dir = std::path::Path::new("/tmp").join(format!("agora-access-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755))?;
    let open = crate::folder_access(&dir)?;
    let mode_after = dir.metadata()?.permissions().mode() & 0o777;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    let closed = crate::folder_access(&dir)?;
    // Open inside a folder nobody else may pass through: unreachable, so its user's only.
    let inner = dir.join("inner");
    std::fs::create_dir(&inner)?;
    std::fs::set_permissions(&inner, std::fs::Permissions::from_mode(0o755))?;
    let behind_closed = crate::folder_access(&inner)?;
    std::fs::remove_dir_all(&dir)?;
    assert_eq!(behind_closed, crate::FolderAccess::OwnerOnly);
    assert_eq!(open, crate::FolderAccess::OpenToOthers);
    assert_eq!(mode_after, 0o755, "reading closed nothing");
    assert_eq!(closed, crate::FolderAccess::OwnerOnly);
    assert_eq!(crate::folder_access(&dir)?, crate::FolderAccess::Missing);
    Ok(())
}

#[test]
fn a_readable_private_cache_is_discarded_without_changing_its_mode() -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::temp_dir().join(format!("owner-read-{}", std::process::id()));
    crate::write_private(&path, b"example")?;
    assert_eq!(crate::read_private_file(&path, 8)?, b"example");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
    assert!(crate::read_private_file(&path, 8).is_err());
    assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o644);
    std::fs::remove_file(path)?;
    Ok(())
}

/// See [`crate::check_own_file`].
pub(crate) fn check_own_file(path: &std::path::Path) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    // `lstat`: a link is looked at as itself.
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if !meta.file_type().is_file() || meta.nlink() > 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a plain file with one name",
        ));
    }
    // SAFETY: plain call.
    if meta.uid() != unsafe { libc::geteuid() } {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
use crate::macos::acl_allows_others;

#[cfg(not(target_os = "macos"))]
fn acl_allows_others(_: &std::path::Path, _: bool) -> io::Result<bool> {
    Ok(false)
}

/// See [`crate::folder_access`].
pub(crate) fn folder_access(dir: &std::path::Path) -> io::Result<crate::FolderAccess> {
    use std::os::unix::fs::MetadataExt;
    let meta = match std::fs::metadata(dir) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(crate::FolderAccess::Missing),
        Err(e) => return Err(e),
    };
    // SAFETY: plain call.
    if meta.uid() != unsafe { libc::geteuid() } {
        return Ok(crate::FolderAccess::OpenToOthers);
    }
    if meta.mode() & 0o077 == 0 && !acl_allows_others(dir, false)? {
        return Ok(crate::FolderAccess::OwnerOnly);
    }
    // Open bits do not reach anyone past a folder above that neither its group nor others may pass through (a closed home).
    let full = std::fs::canonicalize(dir)?;
    for above in full.ancestors().skip(1) {
        if std::fs::metadata(above)?.mode() & 0o011 == 0 && !acl_allows_others(above, true)? {
            return Ok(crate::FolderAccess::OwnerOnly);
        }
    }
    Ok(crate::FolderAccess::OpenToOthers)
}

/// See [`crate::ensure_private_dir`]: the folder (created by the caller when missing) is opened as itself (`O_DIRECTORY|O_NOFOLLOW`),
/// must be owned by this user, and is made 0700 through that descriptor when others could enter it.
pub(crate) fn ensure_private_dir(dir: &std::path::Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let refuse = || io::Error::new(io::ErrorKind::InvalidInput, "a link");
    let cdir = std::ffi::CString::new(dir.as_os_str().as_bytes())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: a NUL-terminated path; the descriptor is owned below.
    let fd = cvt(unsafe {
        libc::open(
            cdir.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    })
    .map_err(|e| match e.raw_os_error() {
        Some(libc::ELOOP) | Some(libc::ENOTDIR) => refuse(),
        _ => e,
    })?;
    // SAFETY: a descriptor this call just opened and nothing else owns.
    let held = unsafe { OwnedFd::from_raw_fd(fd) };
    // SAFETY: an all-zero stat is a valid out-buffer; a live descriptor.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    cvt(unsafe { libc::fstat(held.as_raw_fd(), &mut st) })?;
    // SAFETY: plain call.
    if st.st_uid != unsafe { libc::geteuid() } {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    if st.st_mode & 0o077 != 0 {
        // SAFETY: a live descriptor of this user's folder.
        cvt(unsafe { libc::fchmod(held.as_raw_fd(), 0o700) })?;
    }
    Ok(())
}

/// See [`crate::wait_unreaped`].
pub(crate) fn wait_unreaped(pid: u32) -> io::Result<()> {
    let id = libc::id_t::from(pid);
    loop {
        // SAFETY: an all-zero siginfo_t is a valid out-buffer.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: a valid out-pointer; WNOWAIT leaves the child to be reaped by its owner.
        let r = unsafe { libc::waitid(libc::P_PID, id, &mut info, libc::WEXITED | libc::WNOWAIT) };
        if r == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

pub(crate) fn forward_stop_to(pid: Option<u32>) {
    let pid = pid.and_then(|p| i32::try_from(p).ok()).unwrap_or(0);
    STOP_TARGET.store(pid, std::sync::atomic::Ordering::SeqCst);
}

pub(crate) fn stop_requested() -> bool {
    STOP_CAUGHT.load(std::sync::atomic::Ordering::SeqCst)
}

/// The pipe [`on_stop_request`] writes to, made at the first wait and never closed; its reading end. `None` when it could not be made.
fn stop_pipe() -> Option<std::os::fd::RawFd> {
    use std::os::fd::{AsRawFd, IntoRawFd};
    static READ: std::sync::OnceLock<Option<std::os::fd::RawFd>> = std::sync::OnceLock::new();
    *READ.get_or_init(|| {
        let (read, write) = crate::unixhold::wake_pipe().ok()?;
        for fd in [&read, &write] {
            // SAFETY: plain fcntl on a descriptor we own, whose only other flag is none.
            cvt(unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) }).ok()?;
        }
        STOP_WAKE.store(write.into_raw_fd(), std::sync::atomic::Ordering::SeqCst);
        Some(read.into_raw_fd())
    })
}

/// See [`crate::wait_stop_request`].
pub(crate) fn wait_stop_request(limit: std::time::Duration) -> bool {
    let Some(read) = stop_pipe() else {
        return crate::poll_stop_request(limit);
    };
    let until = std::time::Instant::now() + limit;
    loop {
        // Looked at after the pipe is known to the handler, so a request before that is seen here and a later one ends the wait below.
        if stop_requested() {
            return true;
        }
        let left = until.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return false;
        }
        let mut fd = libc::pollfd {
            fd: read,
            events: libc::POLLIN,
            revents: 0,
        };
        let ms =
            libc::c_int::try_from(left.as_millis().saturating_add(1)).unwrap_or(libc::c_int::MAX);
        // SAFETY: one valid pollfd; an interrupted or failed wait only looks again.
        let ready = unsafe { libc::poll(&mut fd, 1, ms) };
        if ready > 0 && !stop_requested() {
            // Not this process's request: a child it forked had one before its `exec`, with the parent's handler and pipe. The bytes are
            // taken out, or every later wait would end at once. When it was this process's, they stay and wake every waiter.
            let mut bytes = [0u8; 16];
            // SAFETY: a valid buffer and a non-blocking descriptor this process never closes.
            if unsafe { libc::read(read, bytes.as_mut_ptr().cast(), bytes.len()) } <= 0 {
                std::thread::sleep(crate::STOP_LOOK);
            }
            // This process's own byte may have come since that look and gone with the others: put back for the other waiters.
            let wake = STOP_WAKE.load(std::sync::atomic::Ordering::SeqCst);
            if stop_requested() && wake >= 0 {
                // SAFETY: one byte from a valid buffer to a non-blocking descriptor this process never closes.
                unsafe { libc::write(wake, b"s".as_ptr().cast(), 1) };
            }
        } else if ready < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            std::thread::sleep(crate::STOP_LOOK);
        }
    }
}

pub(crate) fn log_file() -> std::io::Result<std::fs::File> {
    use std::os::fd::AsFd;
    std::io::stderr()
        .as_fd()
        .try_clone_to_owned()
        .map(std::fs::File::from)
}

/// See [`crate::end_as_stopped`]: the caught signal (or `SIGTERM`) with its default action again, raised at this process.
pub(crate) fn end_as_stopped() -> ! {
    let sig = match STOP_SIGNAL.load(std::sync::atomic::Ordering::SeqCst) {
        0 => libc::SIGTERM,
        s => s,
    };
    // SAFETY: an all-zero sigaction with `SIG_DFL` is valid; plain system calls on this process.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = libc::SIG_DFL;
        libc::sigemptyset(&mut action.sa_mask);
        libc::sigaction(sig, &action, std::ptr::null_mut());
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, sig);
        libc::pthread_sigmask(libc::SIG_UNBLOCK, &set, std::ptr::null_mut());
        libc::raise(sig);
    }
    // Not reached: the default action of each caught signal ends the process. The shell's code for an end by that signal otherwise.
    std::process::exit(128 + sig)
}

/// `SIGTERM` to one process (not its group): see [`crate::terminate_process`].
pub(crate) fn terminate(pid: u32) -> io::Result<()> {
    if pid == 0 {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let pid =
        libc::pid_t::try_from(pid).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: plain system call on a positive pid number.
    cvt(unsafe { libc::kill(pid, libc::SIGTERM) }).map(|_| ())
}

/// Whether a process with this pid exists (one owned by another user counts).
#[allow(dead_code)] // used only on the Unix systems without a start-time reader
pub(crate) fn alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: signal 0 checks existence and permission only on a positive pid.
    let r = unsafe { libc::kill(pid, 0) };
    r == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// See [`crate::hostname`].
pub(crate) fn hostname() -> Option<String> {
    let mut buf = [0u8; 256];
    // SAFETY: the buffer is valid for `buf.len()` bytes; the result may be unterminated when truncated, handled below.
    if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } != 0 {
        return None;
    }
    let len = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    let name = String::from_utf8_lossy(&buf[..len]).trim().to_string();
    (!name.is_empty()).then_some(name)
}

/// See [`crate::interface_addresses`].
pub(crate) fn interface_addresses() -> io::Result<Vec<crate::InterfaceAddr>> {
    use std::ffi::CStr;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: `head` is a valid out pointer; on success the list it receives is released with `freeifaddrs` below, after the last use.
    if unsafe { libc::getifaddrs(&mut head) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut out = Vec::new();
    let mut cur = head;
    while !cur.is_null() {
        // SAFETY: `cur` is a node of the list `getifaddrs` returned, which stays valid until `freeifaddrs`.
        let ifa = unsafe { &*cur };
        cur = ifa.ifa_next;
        if ifa.ifa_addr.is_null() {
            continue;
        }
        // SAFETY: `ifa_addr` is non-null and points to a `sockaddr` whose family says which larger structure it is the start of.
        let family = i32::from(unsafe { (*ifa.ifa_addr).sa_family });
        let ip = if family == libc::AF_INET {
            // SAFETY: the family is AF_INET, so the address is a `sockaddr_in`.
            let a = unsafe { &*ifa.ifa_addr.cast::<libc::sockaddr_in>() };
            IpAddr::V4(Ipv4Addr::from(u32::from_be(a.sin_addr.s_addr)))
        } else if family == libc::AF_INET6 {
            // SAFETY: the family is AF_INET6, so the address is a `sockaddr_in6`.
            let a = unsafe { &*ifa.ifa_addr.cast::<libc::sockaddr_in6>() };
            IpAddr::V6(Ipv6Addr::from(a.sin6_addr.s6_addr))
        } else {
            continue;
        };
        let prefix_len = if ifa.ifa_netmask.is_null() {
            0
        } else {
            netmask_prefix(ifa.ifa_netmask, family)
        };
        let name = if ifa.ifa_name.is_null() {
            String::new()
        } else {
            // SAFETY: `ifa_name` is a NUL-terminated string owned by the list.
            unsafe { CStr::from_ptr(ifa.ifa_name) }
                .to_string_lossy()
                .into_owned()
        };
        let flags = ifa.ifa_flags as libc::c_int;
        let index = if ifa.ifa_name.is_null() {
            0
        } else {
            // SAFETY: `ifa_name` is a NUL-terminated string owned by the list; `if_nametoindex` only reads it (0 when unknown).
            unsafe { libc::if_nametoindex(ifa.ifa_name) }
        };
        out.push(crate::InterfaceAddr {
            name,
            ip,
            prefix_len,
            up: flags & libc::IFF_UP != 0 && flags & libc::IFF_RUNNING != 0,
            loopback: flags & libc::IFF_LOOPBACK != 0,
            transient: false,
            index,
        });
    }
    // SAFETY: `head` came from a successful `getifaddrs` and nothing borrowed from the list is used after this point.
    unsafe { libc::freeifaddrs(head) };
    mark_transient(&mut out);
    Ok(out)
}

/// A UDP socket bound to `addr` that carries IPv6 only (`IPV6_V6ONLY` set before the bind), so a port an IPv4 socket of this process
/// already holds can be bound for IPv6 too (Linux makes an IPv6 socket dual-stack by default, which would collide). Close-on-exec.
pub(crate) fn bind_udp_v6only(addr: std::net::SocketAddrV6) -> io::Result<std::net::UdpSocket> {
    // SAFETY: plain socket creation; the descriptor is owned by the `OwnedFd` right after and closed on every early return.
    let fd = unsafe { libc::socket(libc::AF_INET6, libc::SOCK_DGRAM, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is a fresh descriptor this function owns.
    let owned = unsafe { OwnedFd::from_raw_fd(fd) };
    // SAFETY: `fd` is open; F_SETFD with FD_CLOEXEC only sets a flag.
    cvt(unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) })?;
    let one: libc::c_int = 1;
    // SAFETY: `one` lives across the call and its size is passed.
    cvt(unsafe {
        libc::setsockopt(
            fd,
            libc::IPPROTO_IPV6,
            libc::IPV6_V6ONLY,
            (&one as *const libc::c_int).cast(),
            std::mem::size_of::<libc::c_int>() as libc::socklen_t,
        )
    })?;
    // SAFETY: an all-zero `sockaddr_in6` is valid; the fields that matter are set below.
    let mut sa: libc::sockaddr_in6 = unsafe { std::mem::zeroed() };
    sa.sin6_family = libc::AF_INET6 as libc::sa_family_t;
    sa.sin6_port = addr.port().to_be();
    sa.sin6_flowinfo = addr.flowinfo();
    sa.sin6_addr = libc::in6_addr {
        s6_addr: addr.ip().octets(),
    };
    sa.sin6_scope_id = addr.scope_id();
    #[cfg(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd"
    ))]
    {
        sa.sin6_len = std::mem::size_of::<libc::sockaddr_in6>() as u8;
    }
    // SAFETY: `sa` is a whole `sockaddr_in6` and its size is passed.
    cvt(unsafe {
        libc::bind(
            fd,
            (&sa as *const libc::sockaddr_in6).cast(),
            std::mem::size_of::<libc::sockaddr_in6>() as libc::socklen_t,
        )
    })?;
    Ok(std::net::UdpSocket::from(owned))
}

/// The prefix length of a netmask `sockaddr` without reading past what the system says it holds: the bytes it declares (`sa_len` on
/// macOS and the BSDs, where a netmask can be shorter than a full `sockaddr_in`; the full structure elsewhere) are copied into a zeroed
/// buffer and the address is read from there, so missing bytes count as zero bits.
fn netmask_prefix(mask: *const libc::sockaddr, family: i32) -> u8 {
    let (offset, len) = if family == libc::AF_INET {
        (std::mem::offset_of!(libc::sockaddr_in, sin_addr), 4)
    } else {
        (std::mem::offset_of!(libc::sockaddr_in6, sin6_addr), 16)
    };
    let full = if family == libc::AF_INET {
        std::mem::size_of::<libc::sockaddr_in>()
    } else {
        std::mem::size_of::<libc::sockaddr_in6>()
    };
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    // SAFETY: `mask` is non-null (checked by the caller) and every `sockaddr` starts with its length byte on these systems.
    let declared = usize::from(unsafe { (*mask).sa_len }).min(full);
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "freebsd")))]
    let declared = full;
    let mut buf = [0u8; 32];
    let n = declared.min(buf.len());
    // SAFETY: `declared` bytes at `mask` belong to the structure the system gave us (the full size where it does not say otherwise);
    // `buf` holds at least `n` bytes and does not overlap.
    unsafe { std::ptr::copy_nonoverlapping(mask.cast::<u8>(), buf.as_mut_ptr(), n) };
    buf.get(offset..offset + len)
        .map_or(0, |b| b.iter().map(|x| x.count_ones()).sum::<u32>() as u8)
}

/// Marks IPv6 addresses the system flags temporary or deprecated. Linux lists them in `/proc/net/if_inet6` (address, index, prefix,
/// scope, flags, name; `IFA_F_TEMPORARY` 0x01, `IFA_F_DEPRECATED` 0x20); other Unix systems are not asked (`getifaddrs` does not carry
/// the flags), so nothing is marked there.
fn mark_transient(list: &mut [crate::InterfaceAddr]) {
    #[cfg(target_os = "linux")]
    {
        let Ok(text) = std::fs::read_to_string("/proc/net/if_inet6") else {
            return;
        };
        for v6 in transient_addrs(&text) {
            let ip = std::net::IpAddr::V6(v6);
            for a in list.iter_mut().filter(|a| a.ip == ip) {
                a.transient = true;
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = list;
}

/// The addresses `/proc/net/if_inet6` flags temporary (0x01) or deprecated (0x20).
#[cfg(target_os = "linux")]
fn transient_addrs(text: &str) -> Vec<std::net::Ipv6Addr> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut f = line.split_whitespace();
        let (Some(addr), Some(_), Some(_), Some(_), Some(flags)) =
            (f.next(), f.next(), f.next(), f.next(), f.next())
        else {
            continue;
        };
        let (Ok(addr), Ok(flags)) = (
            u128::from_str_radix(addr, 16),
            u32::from_str_radix(flags, 16),
        ) else {
            continue;
        };
        if flags & (0x01 | 0x20) != 0 {
            out.push(std::net::Ipv6Addr::from(addr));
        }
    }
    out
}

/// A listener on `127.0.0.1:port` that no other socket can share while it is open (threat model T27). The standard library binds with
/// `SO_REUSEADDR` (so a fixed port can be bound again at once after a run whose connections are still in `TIME_WAIT`; on Linux and
/// macOS that never lets a second socket bind a port that a socket is *listening* on) and without `SO_REUSEPORT`, the option that
/// would let another socket of the same user bind the same address beside it. That is checked here rather than assumed: a listener
/// with `SO_REUSEPORT` on is turned off before it is handed out, and one whose option cannot be read is refused.
pub(crate) fn bind_loopback_exclusive(port: u16) -> io::Result<std::net::TcpListener> {
    let l = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))?;
    if reuse_port(&l)? {
        let off: libc::c_int = 0;
        // SAFETY: a valid socket of this process, an int option of the size given.
        let rc = unsafe {
            libc::setsockopt(
                l.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_REUSEPORT,
                (&off as *const libc::c_int).cast(),
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        if rc != 0 || reuse_port(&l)? {
            return Err(io::Error::from(io::ErrorKind::AddrInUse));
        }
    }
    Ok(l)
}

/// Whether `SO_REUSEPORT` is on for `l`.
fn reuse_port(l: &std::net::TcpListener) -> io::Result<bool> {
    let mut v: libc::c_int = 0;
    let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: a valid socket of this process; `v` and `len` outlive the call and `len` is the size of `v`.
    let rc = unsafe {
        libc::getsockopt(
            l.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_REUSEPORT,
            (&mut v as *mut libc::c_int).cast(),
            &mut len,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(v != 0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod exclusive_bind_tests {
    use std::os::fd::AsRawFd;

    /// A socket bound with both reuse options on, as a squatter would make it.
    fn squat(port: u16) -> std::io::Result<()> {
        // SAFETY: plain socket calls on a socket this test owns and closes; the option values outlive each call.
        unsafe {
            let fd = libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0);
            assert!(fd >= 0);
            let on: libc::c_int = 1;
            for opt in [libc::SO_REUSEADDR, libc::SO_REUSEPORT] {
                let rc = libc::setsockopt(
                    fd,
                    libc::SOL_SOCKET,
                    opt,
                    (&on as *const libc::c_int).cast(),
                    std::mem::size_of::<libc::c_int>() as libc::socklen_t,
                );
                assert_eq!(rc, 0);
            }
            let mut sa: libc::sockaddr_in = std::mem::zeroed();
            sa.sin_family = libc::AF_INET as libc::sa_family_t;
            sa.sin_port = port.to_be();
            sa.sin_addr.s_addr = u32::from(std::net::Ipv4Addr::LOCALHOST).to_be();
            let rc = libc::bind(
                fd,
                (&sa as *const libc::sockaddr_in).cast(),
                std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
            );
            let err = std::io::Error::last_os_error();
            let rc = if rc == 0 { libc::listen(fd, 1) } else { rc };
            let err = if rc == 0 { None } else { Some(err) };
            libc::close(fd);
            err.map_or(Ok(()), Err)
        }
    }

    #[test]
    fn the_panel_port_cannot_be_shared_while_it_is_open_and_is_free_again_after() {
        // The claim holds on every attempt. The negative control (the port binds again once closed) needs one attempt where no other
        // test of the run took the freed port in between: an ephemeral port another test's bind(0) picks is in use for a moment.
        let mut freed = None;
        for _ in 0..5 {
            let l = super::bind_loopback_exclusive(0).unwrap();
            let port = l.local_addr().unwrap().port();
            assert!(l.local_addr().unwrap().ip().is_loopback());
            assert!(!super::reuse_port(&l).unwrap());
            // A second socket with SO_REUSEADDR and SO_REUSEPORT cannot bind beside it.
            let e = squat(port).unwrap_err();
            assert_eq!(e.kind(), std::io::ErrorKind::AddrInUse, "{e}");
            // Neither can a second exclusive bind.
            assert!(super::bind_loopback_exclusive(port).is_err());
            drop(l);
            // Negative control: the same squatter binds once the port is closed, and so does the next run.
            match squat(port) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => continue,
                Err(e) => panic!("{e}"),
            }
            let Ok(again) = super::bind_loopback_exclusive(port) else {
                continue;
            };
            freed = Some(again);
            break;
        }
        assert!(
            freed.is_some_and(|again| again.as_raw_fd() >= 0),
            "a closed port never bound again in 5 attempts"
        );
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)] // expect is allowed in tests
mod tests {
    /// t-14133: only the system's own words for "no terminal left" are read as that; any other failure of a terminal stays what it is.
    #[test]
    fn only_a_machine_without_terminals_is_said_to_have_none() {
        let read = |n| {
            let e = super::terminal_refused(std::io::Error::from_raw_os_error(n));
            (crate::out_of_terminals(&e), e)
        };
        for &n in super::NO_TERMINAL_LEFT {
            let (none_left, e) = read(n);
            assert!(none_left, "{n}");
            assert!(e.to_string().contains(&format!("os error {n}")), "{e}");
        }
        for n in [
            libc::EMFILE,
            libc::ENFILE,
            libc::EIO,
            libc::EACCES,
            libc::ENOMEM,
            libc::ENOENT,
        ] {
            let (none_left, e) = read(n);
            assert!(!none_left, "{n}");
            assert_eq!(e.raw_os_error(), Some(n));
        }
        assert!(crate::terminals_limit().is_some_and(|n| n > 0));
    }

    /// A descriptor this process left without close-on-exec (as a `pipe` or `socket` on macOS is, until its flag is set) reaches a
    /// program started with no step, and never one started with [`super::keep_only_standard_streams`] (t-4600: on macOS through the
    /// listed open descriptors, elsewhere through `close_range` or the loop).
    #[test]
    fn a_descriptor_without_close_on_exec_never_reaches_a_child_with_the_step() {
        let null = std::fs::File::open("/dev/null").expect("open /dev/null");
        // SAFETY: `F_DUPFD` makes a new descriptor at 300 or above, without close-on-exec; this test closes it below.
        let leaked =
            unsafe { libc::fcntl(std::os::fd::AsRawFd::as_raw_fd(&null), libc::F_DUPFD, 300) };
        assert!(leaked >= 300, "{}", std::io::Error::last_os_error());
        let seen = |step: bool| {
            let mut cmd = std::process::Command::new("/bin/sh");
            cmd.args(["-c", &format!("[ -e /dev/fd/{leaked} ]")]);
            if step {
                super::keep_only_standard_streams(&mut cmd);
            }
            cmd.status().expect("run sh").success()
        };
        let (without, with) = (seen(false), seen(true));
        // SAFETY: closes the descriptor this test made.
        unsafe { libc::close(leaked) };
        assert!(
            without,
            "the test's own premise: with no step the descriptor reaches the child"
        );
        assert!(
            !with,
            "the step must keep descriptor {leaked} out of the child"
        );
    }

    #[test]
    fn a_log_opened_owner_created_is_the_users_only_and_appends() {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        // A fresh folder this test made itself (create_dir fails on one that exists), owner-only, in the shared temp folder.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "agora-owner-created-{}-{nanos}",
            std::process::id()
        ));
        std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
            .create(&dir)
            .expect("a fresh folder, private from its creation");
        let log = dir.join("x.log");
        for line in ["a\n", "b\n"] {
            let mut f = crate::open_append_owner_created(&log).expect("open");
            f.write_all(line.as_bytes()).expect("write");
        }
        assert_eq!(std::fs::read_to_string(&log).expect("read"), "a\nb\n");
        let mode = std::fs::metadata(&log).expect("meta").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closing_to_others_takes_group_and_other_away_and_adds_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("agora-close-{}-{nanos}", std::process::id()));
        std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
            .create(&dir)
            .expect("a fresh folder, private from its creation");
        let mode = |p: &std::path::Path| {
            std::fs::symlink_metadata(p)
                .expect("meta")
                .permissions()
                .mode()
                & 0o777
        };
        let set = |p: &std::path::Path, m: u32| {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).expect("chmod");
        };
        let (open, read_only, file) = (dir.join("open"), dir.join("read-only"), dir.join("file"));
        std::fs::create_dir(&open).expect("dir");
        std::fs::create_dir(&read_only).expect("dir");
        std::fs::write(&file, "x").expect("file");
        set(&open, 0o755);
        set(&read_only, 0o555);
        set(&file, 0o644);
        for p in [&open, &read_only, &file] {
            crate::close_to_others(p).expect("close");
        }
        assert_eq!(mode(&open), 0o700);
        assert_eq!(mode(&read_only), 0o500, "the owner is given no write");
        assert_eq!(mode(&file), 0o600);
        // A link is refused and what it points at is left as it is.
        let target = dir.join("target");
        std::fs::create_dir(&target).expect("dir");
        set(&target, 0o755);
        let link = dir.join("link");
        std::os::unix::fs::symlink(&target, &link).expect("link");
        assert_eq!(
            crate::close_to_others(&link).map_err(|e| e.kind()),
            Err(std::io::ErrorKind::InvalidInput)
        );
        assert_eq!(mode(&target), 0o755);
        // A folder shared on purpose (sticky or other-writable, a shared socket folder) is left as it is.
        let shared = dir.join("shared");
        std::fs::create_dir(&shared).expect("dir");
        for m in [0o1777, 0o777] {
            set(&shared, m);
            assert_eq!(
                crate::close_to_others(&shared).map_err(|e| e.kind()),
                Err(std::io::ErrorKind::InvalidInput)
            );
            assert_eq!(
                std::fs::metadata(&shared)
                    .expect("meta")
                    .permissions()
                    .mode()
                    & 0o7777,
                m
            );
        }
        set(&read_only, 0o700);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn if_inet6_lines_flag_temporary_and_deprecated_addresses_only() {
        let text = "\
20010db8000000000000000000000001 02 40 00 80 eth0
20010db8000000000000000000000002 02 40 00 01 eth0
20010db8000000000000000000000003 02 40 00 20 eth0
20010db8000000000000000000000004 02 40 00 81 eth0
fe800000000000000000000000000001 02 40 20 80 eth0
short line
zz10db8000000000000000000000005 02 40 00 01 eth0
20010db8000000000000000000000006 02 40 00 xx eth0
";
        let got = transient_addrs(text);
        let v6 = |s: &str| s.parse::<std::net::Ipv6Addr>().expect("address");
        // 0x01 temporary, 0x20 deprecated, 0x81 (permanent + temporary) all count; 0x80 (permanent) does not; bad lines are skipped.
        assert_eq!(
            got,
            [v6("2001:db8::2"), v6("2001:db8::3"), v6("2001:db8::4")]
        );
    }

    fn v4_mask(octets: [u8; 4], declared_len: Option<u8>) -> libc::sockaddr_in {
        // SAFETY: an all-zero `sockaddr_in` is a valid value.
        let mut m: libc::sockaddr_in = unsafe { std::mem::zeroed() };
        m.sin_family = libc::AF_INET as libc::sa_family_t;
        m.sin_addr.s_addr = u32::from_ne_bytes(octets);
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
        {
            m.sin_len = declared_len.unwrap_or(std::mem::size_of::<libc::sockaddr_in>() as u8);
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "freebsd")))]
        let _ = declared_len;
        m
    }

    #[test]
    fn a_netmask_becomes_its_prefix_length() {
        let p = |m: &libc::sockaddr_in| {
            netmask_prefix((m as *const libc::sockaddr_in).cast(), libc::AF_INET)
        };
        assert_eq!(p(&v4_mask([255, 255, 255, 0], None)), 24);
        assert_eq!(p(&v4_mask([255, 255, 255, 255], None)), 32);
        assert_eq!(p(&v4_mask([255, 255, 128, 0], None)), 17);
        assert_eq!(p(&v4_mask([0, 0, 0, 0], None)), 0);
        // IPv6.
        // SAFETY: an all-zero `sockaddr_in6` is a valid value.
        let mut m6: libc::sockaddr_in6 = unsafe { std::mem::zeroed() };
        m6.sin6_family = libc::AF_INET6 as libc::sa_family_t;
        m6.sin6_addr.s6_addr[..8].fill(0xff);
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
        {
            m6.sin6_len = std::mem::size_of::<libc::sockaddr_in6>() as u8;
        }
        assert_eq!(
            netmask_prefix((&m6 as *const libc::sockaddr_in6).cast(), libc::AF_INET6),
            64
        );
    }

    /// Where the system says how long the netmask is (`sa_len`), nothing past that is read: a trimmed mask counts the missing bytes as
    /// zero bits, whatever lies after it in memory.
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    #[test]
    fn a_trimmed_netmask_is_read_only_as_far_as_it_declares() {
        // Declared length 0: no address bytes at all, so no bits, although the memory holds 255s.
        let m = v4_mask([255, 255, 255, 255], Some(0));
        assert_eq!(
            netmask_prefix((&m as *const libc::sockaddr_in).cast(), libc::AF_INET),
            0
        );
    }

    use std::time::{Duration, Instant};

    use super::*;

    fn run(argv: &[&str]) -> Box<dyn Pty> {
        spawn(&PtyConfig::new(
            argv.iter().map(|s| s.to_string()).collect(),
        ))
        .expect("spawn")
    }

    /// Collect output until it contains `needle` or the timeout passes.
    fn read_until(pty: &dyn Pty, needle: &str) -> String {
        let mut seen = String::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline && !seen.contains(needle) {
            if let Ok(chunk) = pty.output().recv_timeout(Duration::from_millis(100)) {
                seen.push_str(&String::from_utf8_lossy(&chunk));
            }
        }
        seen
    }

    #[test]
    fn child_output_arrives_and_exit_code_is_reported() {
        let mut p = run(&["sh", "-c", "echo hello; exit 3"]);
        assert!(read_until(&*p, "hello").contains("hello"));
        assert_eq!(
            p.wait().expect("wait"),
            ExitStatus {
                code: Some(3),
                signal: None
            }
        );
    }

    #[test]
    fn input_reaches_the_child_and_the_tty_echoes_it() {
        let mut p = run(&["cat"]);
        p.write_input(b"ping\n").expect("write");
        let seen = read_until(&*p, "ping\r\nping");
        assert!(seen.contains("ping"), "{seen:?}");
        p.kill().expect("kill");
    }

    #[test]
    fn resize_changes_the_window_size_the_child_sees() {
        let mut p = run(&["sh"]);
        p.resize(100, 30).expect("resize");
        p.write_input(b"stty size\n").expect("write");
        let seen = read_until(&*p, "30 100");
        assert!(seen.contains("30 100"), "{seen:?}");
        p.kill().expect("kill");
    }

    #[test]
    fn initial_size_comes_from_the_config() {
        let mut cfg = PtyConfig::new(vec!["sh".into(), "-c".into(), "stty size".into()]);
        cfg.cols = 91;
        cfg.rows = 17;
        let p = spawn(&cfg).expect("spawn");
        assert!(read_until(&*p, "17 91").contains("17 91"));
    }

    /// A test socket's path; the socket and the `.lock` beside it (which a listener leaves on purpose, see `local_listen`) go when
    /// the test ends. Each test binds it before its listener. Before, every run left `agora-sock-*.lock` files in the temp folder.
    struct Sock(std::path::PathBuf);

    impl std::ops::Deref for Sock {
        type Target = std::path::PathBuf;
        fn deref(&self) -> &std::path::PathBuf {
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

    fn sock_path(name: &str) -> Sock {
        Sock(std::env::temp_dir().join(format!("agora-sock-{}-{name}", std::process::id())))
    }

    #[test]
    fn local_sockets_carry_bytes_both_ways_and_are_owner_only() {
        use std::io::{Read, Write};
        use std::os::unix::fs::PermissionsExt;
        let path = sock_path("rt");
        let listener = crate::local_listen(&path).expect("listen");
        assert_eq!(
            std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777,
            0o600
        );
        let server = std::thread::spawn(move || {
            let mut s = listener.accept().expect("accept");
            let mut buf = [0u8; 5];
            s.read_exact(&mut buf).expect("read");
            s.write_all(&buf.map(|b| b.to_ascii_uppercase()))
                .expect("write");
        });
        let mut c = crate::local_connect(&path).expect("connect");
        c.write_all(b"hello").expect("write");
        let mut out = [0u8; 5];
        c.read_exact(&mut out).expect("read");
        assert_eq!(&out, b"HELLO");
        server.join().expect("server");
        assert!(!path.exists(), "socket file is removed with the listener");
    }

    #[test]
    fn a_stale_socket_file_is_replaced_but_a_live_one_is_not() {
        let path = sock_path("stale");
        // Simulate a crash: bind, then leave the file behind without cleanup.
        let dead = std::os::unix::net::UnixListener::bind(&path).expect("bind");
        drop(dead);
        assert!(path.exists());
        // A PTY test running in parallel can fork before our fd is closed and briefly keep the dead
        // listener alive in its child (until exec), so retry for a moment.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let live = loop {
            match crate::local_listen(&path) {
                Ok(l) => break l,
                Err(e)
                    if e.kind() == io::ErrorKind::AddrInUse && std::time::Instant::now() < end =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(e) => panic!("stale socket not replaced: {e}"),
            }
        };
        let err = crate::local_listen(&path)
            .err()
            .expect("second listener refused");
        assert_eq!(err.kind(), io::ErrorKind::AddrInUse);
        drop(live);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_live_socket_whose_queue_is_full_is_not_taken_over() {
        // macOS refuses a connection to a full queue at once, as if nobody listened (F202). Linux would block instead.
        let path = sock_path("full");
        let live = crate::local_listen(&path).expect("listen");
        let mut pending = Vec::new();
        loop {
            match std::os::unix::net::UnixStream::connect(&path) {
                Ok(s) if pending.len() < 4096 => pending.push(s),
                Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => break,
                other => panic!("queue never filled: {other:?}"),
            }
        }
        let err = crate::local_listen(&path).err().expect("refused");
        assert_eq!(err.kind(), io::ErrorKind::AddrInUse);
        assert!(path.exists(), "the live server's socket file is kept");
        drop((pending, live));
    }

    #[test]
    fn raw_mode_and_size_need_a_terminal() {
        // Test runners do not give stdin/stdout a terminal; both must fail cleanly rather than misbehave.
        if crate::terminal_size().is_none() {
            assert!(
                crate::RawMode::enable().is_err()
                    || std::io::IsTerminal::is_terminal(&std::io::stdin())
            );
        }
    }

    #[test]
    fn process_limits_are_applied_to_the_child() {
        let mut cfg = PtyConfig::new(vec![
            "sh".into(),
            "-c".into(),
            "ulimit -t; ulimit -v".into(),
        ]);
        cfg.limits = crate::ProcessLimits {
            cpu_seconds: Some(3600),
            memory_bytes: Some(8 << 30),
        };
        let p = spawn(&cfg).expect("spawn");
        let mut out = String::new();
        while let Ok(chunk) = p.output().recv_timeout(std::time::Duration::from_secs(5)) {
            out.push_str(&String::from_utf8_lossy(&chunk));
        }
        let lines: Vec<&str> = out.lines().map(str::trim).collect();
        assert_eq!(lines.first().copied(), Some("3600"), "output: {out:?}");
        #[cfg(target_os = "linux")]
        assert_eq!(lines.get(1).copied(), Some("8388608"), "output: {out:?}"); // KiB
    }

    #[test]
    fn concurrent_spawns_do_not_keep_each_others_terminals_open() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        // A thread spawns long-lived processes while we spawn short-lived ones. Before the fix, a long-lived
        // process inherited a short-lived terminal's slave and its output never ended. They are kept until the end,
        // so a leaked descriptor outlives the wait below. A fixed number: each holds a terminal, and churning through
        // them used to exhaust the machine's terminals on a busy macOS runner (`openpty` then fails with ENXIO).
        // On Linux this catches the leak; on macOS the kernel revokes a terminal when its session leader exits, so a
        // leaked descriptor cannot hold it open and the test only shows that concurrent spawns work.
        const LONG_LIVED: usize = 24;
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = Arc::clone(&stop);
        let spawner = std::thread::spawn(move || {
            let mut keep = Vec::new();
            while !stop2.load(Ordering::Relaxed) && keep.len() < LONG_LIVED {
                if let Ok(p) = spawn(&PtyConfig::new(vec!["sleep".into(), "30".into()])) {
                    keep.push(p);
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            keep
        });
        for i in 0..40 {
            let p = spawn(&PtyConfig::new(vec![
                "sh".into(),
                "-c".into(),
                "echo hi".into(),
            ]))
            .expect("spawn");
            let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                match p
                    .output()
                    .recv_timeout(std::time::Duration::from_millis(100))
                {
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                        if std::time::Instant::now() > end =>
                    {
                        panic!("terminal {i} never reached end-of-file: its descriptors leaked")
                    }
                    _ => {}
                }
            }
        }
        stop.store(true, Ordering::Relaxed);
        drop(spawner.join().expect("spawner"));
    }

    #[test]
    fn control_works_from_another_thread_while_output_is_read_elsewhere() {
        let mut p = spawn(&PtyConfig::new(vec![
            "sh".into(),
            "-c".into(),
            "stty size; cat".into(),
        ]))
        .expect("spawn");
        let control = p.control().expect("control");
        assert_eq!(control.pid(), p.pid());
        // Input, resize and kill all go through the control while `p` is only read.
        control.resize(97, 31).expect("resize");
        control.write_input(b"ping\n").expect("write");
        let mut out = String::new();
        let end = Instant::now() + Duration::from_secs(5);
        while !out.contains("ping") && Instant::now() < end {
            if let Ok(c) = p.output().recv_timeout(Duration::from_millis(100)) {
                out.push_str(&String::from_utf8_lossy(&c));
            }
        }
        assert!(out.contains("ping"), "{out:?}");
        assert!(control.foreground_pid().is_ok());
        control.kill().expect("kill");
        p.wait().expect("wait");
        // After the child is reaped, a late kill is a harmless no-op (it must not signal a recycled pid).
        control.kill().expect("late kill");
    }

    #[test]
    fn dropping_a_pty_whose_output_nobody_reads_does_not_hang() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let p = spawn(&PtyConfig::new(vec![
                "sh".into(),
                "-c".into(),
                "yes".into(),
            ]))
            .expect("spawn");
            // Let the child fill the terminal buffer and the output queue so it blocks on write.
            std::thread::sleep(std::time::Duration::from_millis(500));
            drop(p);
            let _ = tx.send(());
        });
        assert!(
            rx.recv_timeout(std::time::Duration::from_secs(10)).is_ok(),
            "drop hung with a child blocked on write"
        );
    }

    /// F517805: the same while someone still has a control of it (input being typed into it), which keeps the terminal open. On macOS the
    /// drop came back only once that was let go.
    #[test]
    fn dropping_a_pty_whose_control_is_still_held_does_not_hang() {
        let p = spawn(&PtyConfig::new(vec![
            "sh".into(),
            "-c".into(),
            "yes".into(),
        ]))
        .expect("spawn");
        let control = p.control().expect("control");
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            drop(p);
            let _ = tx.send(());
        });
        let back = rx.recv_timeout(std::time::Duration::from_secs(10)).is_ok();
        drop(control);
        assert!(back, "drop hung while a control was held");
    }

    #[test]
    fn kill_takes_down_the_whole_process_group_quickly() {
        // sh starts a background sleep in the same group; killing the group must end both.
        let mut p = run(&["sh", "-c", "sleep 60 & wait"]);
        std::thread::sleep(Duration::from_millis(200));
        let started = Instant::now();
        p.kill().expect("kill");
        let status = p.wait().expect("wait");
        assert_eq!(status.signal, Some(libc::SIGKILL));
        assert!(started.elapsed() < Duration::from_secs(5));
        // The output channel closes once every holder of the PTY is gone.
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match p.output().recv_timeout(Duration::from_millis(100)) {
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                _ if Instant::now() > deadline => panic!("output channel never closed"),
                _ => {}
            }
        }
    }

    /// t-18793: a program that ended by itself and is not collected yet is ended: macOS answers `EPERM` to a signal for its group.
    #[test]
    fn ending_a_program_that_has_just_ended_by_itself_is_no_error() {
        let mut p = run(&["sh", "-c", "exit 7"]);
        let pid = p.pid() as libc::pid_t;
        let deadline = Instant::now() + Duration::from_secs(10);
        while crate::unixhold::child_state(pid).expect("state")
            != crate::unixhold::ChildState::Ended
        {
            assert!(Instant::now() < deadline, "the program never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        p.control()
            .expect("control")
            .kill()
            .expect("by its control");
        p.kill().expect("by its own handle");
        // It was not collected for that, and its own end is still told.
        assert_eq!(p.wait().expect("wait").code, Some(7));
    }

    #[test]
    fn a_refused_signal_is_an_error_unless_our_own_leader_has_ended() {
        let e = std::io::Error::from_raw_os_error;
        for (errno, ended, gone) in [
            (libc::ESRCH, false, true),
            (libc::EPERM, true, true),
            (libc::EPERM, false, false),
            (libc::EINVAL, true, false),
        ] {
            assert_eq!(
                super::group_is_gone(&e(errno), || ended),
                gone,
                "{errno} {ended}"
            );
        }
    }

    /// A descriptor of this process left without close-on-exec, as std's pipes are on macOS between making them and marking them
    /// (#1011): a number high enough that the shell below opens nothing there itself. Closed when the result is dropped.
    fn left_open() -> (File, OwnedFd) {
        let file = File::open("/dev/null").expect("open");
        // SAFETY: plain fcntl on a descriptor we own; F_DUPFD makes a copy without close-on-exec.
        let fd = cvt(unsafe { libc::fcntl(file.as_raw_fd(), libc::F_DUPFD, 100) }).expect("dup");
        // SAFETY: fcntl just returned this fresh descriptor, which nothing else owns.
        (file, unsafe { OwnedFd::from_raw_fd(fd) })
    }

    /// A shell command that says whether descriptor `fd` reached it.
    fn says_whether_it_got(fd: &OwnedFd) -> Vec<String> {
        let n = fd.as_raw_fd();
        vec![
            "sh".into(),
            "-c".into(),
            format!("if [ -e /dev/fd/{n} ]; then echo GOT-IT; else echo NOT-GOT; fi"),
        ]
    }

    #[test]
    fn a_terminal_agent_never_gets_a_descriptor_another_thread_left_open() {
        // #1011: the agent kept such a pipe for its whole life, so whoever waited for the pipe's end (another start's `exec` report,
        // a `git` whose output was read) waited as long.
        let (_file, fd) = left_open();
        let p = spawn(&PtyConfig::new(says_whether_it_got(&fd))).expect("spawn");
        let out = read_until(&*p, "GOT");
        assert!(out.contains("NOT-GOT"), "output: {out:?}");
    }

    #[test]
    fn a_child_kept_to_its_standard_streams_never_gets_a_descriptor_another_thread_left_open() {
        // #1011: an adapter agent, started with std's `Command`, kept one the same way.
        let (_file, fd) = left_open();
        let argv = says_whether_it_got(&fd);
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..]);
        let out = crate::keep_only_standard_streams(&mut cmd)
            .output()
            .expect("run");
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "NOT-GOT");
        // Without it the same command does get it, so the check above proves something.
        let out = Command::new(&argv[0])
            .args(&argv[1..])
            .output()
            .expect("run");
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "GOT-IT");
    }

    #[test]
    fn a_detached_daemon_never_gets_a_descriptor_this_process_left_open() {
        // `detach`: a pipe a script reads to its end would otherwise wait for the daemon's whole life (t-2936 kept this, in one call).
        let (_file, fd) = left_open();
        let dir = std::env::temp_dir().join(format!("agora-detach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("io");
        let log = dir.join("daemon.log");
        let argv = says_whether_it_got(&fd);
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..]);
        crate::spawn_detached(&mut cmd, &log).expect("spawn");
        let deadline = Instant::now() + Duration::from_secs(5);
        let said = loop {
            let said = std::fs::read_to_string(&log).unwrap_or_default();
            if said.contains("GOT") || Instant::now() > deadline {
                break said;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(said.trim(), "NOT-GOT");
    }

    #[test]
    fn try_wait_is_none_while_running_and_cwd_and_env_apply() {
        let mut cfg = PtyConfig::new(vec![
            "sh".into(),
            "-c".into(),
            // Waits for the test's newline, not for a short sleep: a test thread stalled past a timer would find the child ended.
            "pwd; echo $AGORA_X; read _".into(),
        ]);
        cfg.cwd = Some(std::env::temp_dir());
        cfg.env.push(("AGORA_X".into(), "yes".into()));
        let mut p = spawn(&cfg).expect("spawn");
        assert_eq!(p.try_wait().expect("try_wait"), None);
        let seen = read_until(&*p, "yes");
        assert!(seen.contains("yes"), "{seen:?}");
        p.write_input(b"\n").expect("write");
        assert!(p.wait().expect("wait").success());
        assert!(p.try_wait().expect("try_wait").is_some());
    }

    #[test]
    fn inherited_variables_named_in_env_remove_are_left_out_and_set_ones_kept() {
        // A name no other test uses: set for this process, so every child inherits it unless it is removed.
        std::env::set_var("AGORA_TEST_DROP_ME_1", "inherited");
        std::env::set_var("AGORA_TEST_KEEP_ME", "kept");
        let mut cfg = PtyConfig::new(vec![
            "sh".into(),
            "-c".into(),
            "echo \"[${AGORA_TEST_DROP_ME_1:-gone}|$AGORA_TEST_KEEP_ME|$AGORA_TEST_DROP_SET]\"; sleep 0.2".into(),
        ]);
        cfg.env_remove = vec!["AGORA_TEST_DROP_*".into()];
        cfg.env.push(("AGORA_TEST_DROP_SET".into(), "set".into()));
        let mut p = spawn(&cfg).expect("spawn");
        let seen = read_until(&*p, "]");
        assert!(seen.contains("[gone|kept|set]"), "{seen:?}");
        let _ = p.wait();
    }

    /// F1012: the held folder decides where the process starts (moved into through its handle, whatever `cwd` says), a folder
    /// swapped for a link after it was held is refused rather than followed, and a folder is never held through a link.
    #[test]
    fn a_held_folder_is_where_the_process_starts_and_a_swapped_one_is_refused() {
        let base = std::env::temp_dir().join(format!("agora-plat-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("io");
        let base = std::fs::canonicalize(&base).expect("io");
        let (held_dir, elsewhere) = (base.join("held"), base.join("elsewhere"));
        std::fs::create_dir_all(&held_dir).expect("io");
        std::fs::create_dir_all(&elsewhere).expect("io");
        let pwd = |folder: &crate::HeldFolder| {
            let mut cfg = PtyConfig::new(vec!["sh".into(), "-c".into(), "pwd -P".into()]);
            cfg.cwd = Some(elsewhere.clone());
            crate::spawn_in(&cfg, folder).map(|mut p| {
                let seen = read_until(&*p, &held_dir.display().to_string());
                let _ = p.wait();
                seen
            })
        };
        let folder = crate::HeldFolder::open(&held_dir).expect("held");
        let seen = pwd(&folder).expect("spawn_in");
        assert!(seen.contains(&held_dir.display().to_string()), "{seen:?}");
        std::fs::rename(&held_dir, base.join("held.old")).expect("io");
        std::os::unix::fs::symlink(&elsewhere, &held_dir).expect("io");
        let refused = pwd(&folder)
            .map(|_| ())
            .expect_err("a swapped folder is not started in");
        assert!(crate::folder_moved(&refused), "{refused:?}");
        let through_link = crate::HeldFolder::open(&held_dir).map(|_| ());
        assert!(
            matches!(&through_link, Err(e) if crate::folder_moved(e)),
            "{through_link:?}"
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn spawning_a_missing_program_is_an_error() {
        let err = spawn(&PtyConfig::new(vec!["/definitely/not/a/program".into()]));
        assert!(err.is_err());
        assert!(spawn(&PtyConfig::new(vec![])).is_err());
    }

    #[test]
    fn a_socket_path_that_is_a_regular_file_is_refused_and_the_file_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("agora-plat-sock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("io");
        let file = dir.join("precious");
        std::fs::write(&file, "keep me").expect("io");
        assert!(crate::local_listen(&file).is_err());
        assert_eq!(std::fs::read_to_string(&file).expect("io"), "keep me");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn write_private_replaces_the_file_whole_keeps_it_private_and_leaves_no_temporary_behind() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("agora-plat-priv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("io");
        let f = dir.join("key");
        crate::write_private(&f, b"one").expect("io");
        crate::write_private(&f, b"two-longer").expect("io");
        assert_eq!(std::fs::read(&f).expect("io"), b"two-longer");
        assert_eq!(
            std::fs::metadata(&f).expect("io").permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(std::fs::read_dir(&dir).expect("io").count(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod identity_tests {
    use crate::{kill_process_if_same, process_identity, process_still_running};

    #[test]
    fn a_process_is_known_by_its_start_and_a_reused_pid_is_never_killed() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let id = process_identity(child.id()).unwrap();
        assert!(process_still_running(&id));
        // The same pid with another start time is another process: left alone.
        // Another start time, another boot, another program, or no program named: another process, left alone.
        let others = [
            crate::ProcessIdentity {
                started: id.started + 1,
                ..id.clone()
            },
            crate::ProcessIdentity {
                boot: format!("{}x", id.boot),
                ..id.clone()
            },
            crate::ProcessIdentity {
                name: "victim".into(),
                ..id.clone()
            },
            crate::ProcessIdentity {
                name: String::new(),
                ..id.clone()
            },
        ];
        for other in &others {
            assert!(!process_still_running(other), "{other:?}");
            assert!(!kill_process_if_same(other).unwrap(), "{other:?}");
        }
        assert!(child.try_wait().unwrap().is_none());
        // Its own group is the test's: only the process itself is ended.
        assert!(kill_process_if_same(&id).unwrap());
        assert!(!child.wait().unwrap().success());
        assert!(!process_still_running(&id));
    }
}

/// See `crate::send_refused_by_privacy`: `EHOSTUNREACH` (macOS Local Network privacy) or `EPERM` (a firewall rule).
pub(crate) fn send_refused_by_privacy(e: &io::Error) -> bool {
    matches!(
        e.raw_os_error(),
        Some(libc::EHOSTUNREACH) | Some(libc::EPERM)
    )
}

#[cfg(test)]
mod refused_tests {
    use std::io;

    /// Review of b3580ada9: a dial "not permitted" is the system's refusal everywhere; "no route to host" only where the local network
    /// needs a permission (macOS), since elsewhere it is what a machine that is off answers; "refused" is a hub that is not listening.
    #[test]
    fn a_dial_the_system_refused_is_told_apart_from_a_hub_that_is_not_there() {
        let raw = io::Error::from_raw_os_error;
        assert!(crate::connect_refused_by_system(&raw(libc::EPERM)));
        assert_eq!(
            crate::connect_refused_by_system(&raw(libc::EHOSTUNREACH)),
            crate::NETWORK_SEND_NEEDS_PERMISSION
        );
        assert!(crate::send_refused_by_privacy(&raw(libc::EHOSTUNREACH)));
        for other in [libc::ECONNREFUSED, libc::ETIMEDOUT, libc::ENETUNREACH] {
            assert!(!crate::connect_refused_by_system(&raw(other)), "{other}");
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod writer_slot_tests {
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    use crate::PtyConfig;

    /// 270 KB of 100-byte lines: past every system's terminal input buffer, in lines so even a terminal in line mode keeps them.
    fn lines() -> Vec<u8> {
        let mut line = vec![b'x'; 99];
        line.push(b'\n');
        line.repeat(2700)
    }

    fn sleeper() -> PtyConfig {
        PtyConfig {
            argv: vec!["sh".into(), "-c".into(), "exec sleep 600".into()],
            cwd: None,
            env: vec![("PATH".into(), "/usr/bin:/bin".into())],
            cols: 80,
            rows: 24,
            limits: crate::ProcessLimits::default(),
            sandbox: None,
            identity: None,
            env_remove: Vec::new(),
            pass: None,
            spawned: None,
        }
    }

    /// The t-814 follow-up: a write blocked on a terminal whose program never reads is not woken by the kernel when the program ends.
    /// The terminal's end interrupts it: the write returns an error, within a bound, and a later write fails at once. Before that, a
    /// signal that is not the end (one sent to the whole process lands on the writer, say) is retried and changes nothing.
    #[test]
    fn a_write_blocked_on_a_terminal_ends_when_its_program_ends() {
        let mut pty = super::spawn(&sleeper()).unwrap();
        let control = pty.control().unwrap();
        let (tid_tx, tid_rx) = channel();
        let (done_tx, done_rx) = channel();
        let writer = control.clone();
        std::thread::spawn(move || {
            // SAFETY: pthread_self has no preconditions.
            let _ = tid_tx.send(unsafe { libc::pthread_self() } as usize);
            let _ = done_tx.send(writer.write_input(&lines()));
        });
        let tid = tid_rx.recv().unwrap();
        assert!(
            done_rx.recv_timeout(Duration::from_millis(500)).is_err(),
            "the write is blocked while the program does not read"
        );
        // A stray signal on the writer while the program lives: retried, still blocked.
        // SAFETY: the writer thread is alive (it has not sent its result).
        unsafe { libc::pthread_kill(tid as libc::pthread_t, super::INTERRUPT_SIGNAL) };
        assert!(
            done_rx.recv_timeout(Duration::from_millis(300)).is_err(),
            "a signal that is not the end is retried"
        );
        // The program ends: the write returns, an error.
        let started = Instant::now();
        pty.kill().unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        while pty.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end, "never reaped");
            std::thread::sleep(Duration::from_millis(10));
        }
        let result = done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the blocked write ended with its program");
        assert!(result.is_err(), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
        // A later write fails at once.
        let t = Instant::now();
        assert!(control.write_input(b"after").is_err());
        // At once, not after the 5 s the writer was given: a margin that a stalled machine does not use up.
        assert!(t.elapsed() < Duration::from_secs(5));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod beneath_tests {
    use std::io::Read;
    use std::path::{Path, PathBuf};

    use crate::{open_read_beneath_no_follow, open_read_no_follow};

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("agora-beneath-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn text(mut f: std::fs::File) -> String {
        let mut s = String::new();
        f.read_to_string(&mut s).unwrap();
        s
    }

    /// The file beneath the folder is read; a link at any component of `rel` (a folder or the file) is refused, where
    /// [`open_read_no_follow`] on the joined path follows a folder link; `rel` is only plain names.
    #[test]
    fn a_link_at_any_component_beneath_the_folder_is_refused() {
        let base = temp("walk");
        let (dir, outside) = (base.join("kept"), base.join("outside"));
        for at in [&dir, &outside] {
            std::fs::create_dir_all(at.join("a").join("b")).unwrap();
        }
        std::fs::write(dir.join("a/b/f"), "inside").unwrap();
        std::fs::write(outside.join("a/b/f"), "outside").unwrap();
        assert_eq!(
            text(open_read_beneath_no_follow(&dir, Path::new("a/b/f")).unwrap()),
            "inside"
        );

        // The first folder, then the second, swapped for a link to the same tree outside.
        for swapped in ["a", "a/b"] {
            let real = dir.join(format!("{swapped}.real"));
            std::fs::rename(dir.join(swapped), &real).unwrap();
            std::os::unix::fs::symlink(outside.join(swapped), dir.join(swapped)).unwrap();
            assert_eq!(
                text(open_read_no_follow(&dir.join("a/b/f")).unwrap()),
                "outside",
                "a no-follow open of the joined path goes through {swapped}"
            );
            assert!(
                open_read_beneath_no_follow(&dir, Path::new("a/b/f")).is_err(),
                "{swapped} is a link"
            );
            std::fs::remove_file(dir.join(swapped)).unwrap();
            std::fs::rename(&real, dir.join(swapped)).unwrap();
        }
        // The file itself a link.
        std::fs::remove_file(dir.join("a/b/f")).unwrap();
        std::os::unix::fs::symlink(outside.join("a/b/f"), dir.join("a/b/f")).unwrap();
        assert!(open_read_beneath_no_follow(&dir, Path::new("a/b/f")).is_err());

        // Only plain names.
        for rel in [
            "",
            "/etc/passwd",
            "../outside/a/b/f",
            "a/../a/b/f",
            "./a/b/f",
        ] {
            assert_eq!(
                open_read_beneath_no_follow(&dir, Path::new(rel))
                    .unwrap_err()
                    .kind(),
                std::io::ErrorKind::InvalidInput,
                "{rel:?}"
            );
        }
        // A FIFO is opened without waiting (and is not a regular file).
        let fifo = dir.join("a/b/fifo");
        let name = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a NUL-terminated path, alive for the call.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        let f = open_read_beneath_no_follow(&dir, Path::new("a/b/fifo")).unwrap();
        assert!(!f.metadata().unwrap().is_file());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
