//! ADR-0079 W2 step 1: the Unix primitives of the terminal holder, the process that owns the agents' PTY masters so they outlive their
//! node. Each part is tested by itself; the holder (`agora hold`), its link and the node's use of it are built on these:
//! - a program on a new PTY in a session of its own, whose master the holder keeps ([`HeldTerminal`]);
//! - the master as one passable thing: [`TerminalHandle`], sent over a unix socket with `SCM_RIGHTS` ([`crate::LocalStream`]);
//! - the peer of a unix socket ([`crate::Peer`]: pid and user);
//! - watching another process end ([`ProcessWatch`]: a pidfd on Linux, `kqueue` on macOS, the start time elsewhere);
//! - reading a terminal into a bounded buffer while no node is attached, on a loop that can be ended before a handover
//!   ([`TerminalReader`]).
//!
//! The holder never sets `O_NONBLOCK` on a master: the flag belongs to the open file description, which the node's copy shares, and the
//! node reads its copy with blocking reads. The reader waits with `poll` and reads only what `poll` said is there.
#![allow(dead_code)] // `agora hold` and the node call these; the platform tests also do.

use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::process::Child;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::held::{Collected, HeldBuffer, HeldControl, HeldSignal};
use crate::unix::{cvt, status, winsize};
use crate::{ExitStatus, PtyConfig};

fn signal_number(signal: HeldSignal) -> libc::c_int {
    match signal {
        HeldSignal::Interrupt => libc::SIGINT,
        HeldSignal::Terminate => libc::SIGTERM,
        HeldSignal::Kill => libc::SIGKILL,
        HeldSignal::Hangup => libc::SIGHUP,
    }
}

// ----- poll -----

fn poll(fds: &mut [libc::pollfd], timeout_ms: libc::c_int) -> io::Result<usize> {
    loop {
        // SAFETY: a valid slice of pollfd for the length given.
        let r = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout_ms) };
        if r >= 0 {
            return Ok(r as usize);
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

fn pollfd(fd: RawFd) -> libc::pollfd {
    libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    }
}

/// One read of a master that `poll` said is ready: `Ok(None)` at the end of the terminal (the slave closed: `EIO` on Linux, 0 on macOS).
fn read_ready(master: &mut File, buf: &mut [u8]) -> io::Result<Option<usize>> {
    loop {
        match master.read(buf) {
            Ok(0) => return Ok(None),
            Ok(n) => return Ok(Some(n)),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) if e.raw_os_error() == Some(libc::EIO) => return Ok(None),
            Err(e) => return Err(e),
        }
    }
}

// ----- the terminal -----

/// The master of a terminal as one thing that can be sent to another process (`SCM_RIGHTS`) and read and written there.
#[derive(Debug)]
pub struct TerminalHandle {
    pub(crate) fd: OwnedFd,
}

impl TerminalHandle {
    /// Any descriptor as the handle a frame brings beside it, for tests of what a receiver does with the wrong kind.
    #[doc(hidden)]
    pub fn from_owned_fd(fd: OwnedFd) -> Self {
        Self { fd }
    }

    /// The descriptor's number, for tests that look at what goes beside a frame (its kind and its direction, in `/proc`).
    #[doc(hidden)]
    pub fn raw_fd(&self) -> RawFd {
        self.fd.as_raw_fd()
    }

    /// The master as a file: blocking reads and writes, as the node uses it.
    pub fn into_file(self) -> io::Result<File> {
        Ok(File::from(self.fd))
    }

    /// Windows only (M2.6): on Unix the master travels beside the frame (`SCM_RIGHTS`), never in it ([`crate::TERMINAL_IN_BAND`]).
    pub fn export_to<'a>(&self, _peer: &'a ProcessWatch) -> io::Result<ExportedTerminal<'a>> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }

    /// Windows only (M2.6), as [`Self::export_to`].
    pub fn import(_reference: &[u8]) -> io::Result<TerminalHandle> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// A terminal handed to the node inside a frame (Windows only, M2.6); never made on Unix.
pub struct ExportedTerminal<'a>(std::marker::PhantomData<&'a ()>);

impl ExportedTerminal<'_> {
    pub fn bytes(&self) -> &[u8] {
        &[]
    }
    pub fn delivered(self) {}
}

/// A program on a PTY the holder owns: its master, its child (so its exit status) and nothing else. The holder is the child's parent.
#[derive(Debug)]
pub struct HeldTerminal {
    master: File,
    child: Child,
    exit: Option<ExitStatus>,
    end_session: bool,
}

impl HeldTerminal {
    /// Starts `config` in a session of its own, with exactly the environment in `config` (the holder's own is a stale snapshot of
    /// whoever started it, so none of it is passed on). On Linux the first process gets `SIGHUP` when the holder ends (ADR-0079 decision 8,
    /// with no node attached): call this from a thread that lives as long as the holder, for the kernel ties the signal to the
    /// thread that forked.
    pub fn start(config: &PtyConfig) -> io::Result<Self> {
        Self::start_with_cleanup(config, false)
    }

    /// Starts an agent's held terminal. A person's Shell uses [`Self::start`], leaving its background jobs to the person.
    pub fn start_agent(config: &PtyConfig) -> io::Result<Self> {
        Self::start_with_cleanup(config, true)
    }

    fn start_with_cleanup(config: &PtyConfig, end_session: bool) -> io::Result<Self> {
        let (child, master) = crate::unix::start_child(config, None, true, true, None)?;
        Ok(Self {
            master,
            child,
            exit: None,
            end_session: end_session && cfg!(any(target_os = "linux", target_os = "macos")),
        })
    }

    /// ADR-0160 Amendment A (t-6584 step 2): a terminal agent the holder started through the confining step, which the node
    /// checked: `master` is its final master (the step may have made the agent a terminal of its own) and `child` the step's process,
    /// which became the agent and leads its own session. Its session is ended with it, as for [`Self::start_agent`].
    pub(crate) fn adopt(master: TerminalHandle, child: Child) -> Self {
        Self {
            master: File::from(master.fd),
            child,
            exit: None,
            end_session: cfg!(any(target_os = "linux", target_os = "macos")),
        }
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Ends the process group with `SIGKILL` and reaps its leader. For an agent this also ends the rest of the session.
    pub fn kill_and_reap(&mut self) {
        if self.exit.is_some() {
            return;
        }
        let _ = self.signal(HeldSignal::Kill);
        let _reading = ReadAway::start(&self.master);
        reap_killed(&mut self.child, self.end_session);
        self.exit = Some(ExitStatus {
            code: None,
            signal: Some(libc::SIGKILL),
        });
    }

    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let ws = winsize(cols, rows);
        // SAFETY: a valid master and a pointer to a live winsize.
        cvt(unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ as _, &ws) }).map(|_| ())
    }

    /// Sends `signal` to the agent's process group. Nothing once the leader's end was collected ([`Self::try_wait`]): its process
    /// number may belong to another process then.
    pub fn signal(&self, signal: HeldSignal) -> io::Result<()> {
        if self.exit.is_some() {
            return Ok(());
        }
        // SAFETY: signalling the group this child leads (setsid), whose leader is not reaped yet.
        cvt(unsafe { libc::killpg(self.child.id() as libc::pid_t, signal_number(signal)) })
            .map(|_| ())
    }

    /// The agent's exit status once it ended, kept from then on.
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        if self.exit.is_none() {
            self.exit = if self.end_session {
                try_wait_and_end_session(&mut self.child)?
            } else {
                self.child.try_wait()?.map(status)
            };
        }
        Ok(self.exit)
    }

    /// A duplicate of the master for the node (`SCM_RIGHTS`); the holder keeps its own.
    pub fn handle(&self) -> io::Result<TerminalHandle> {
        Ok(TerminalHandle {
            fd: self.master.try_clone()?.into(),
        })
    }

    /// Starts reading this terminal into a bounded buffer (ADR-0079 decision 4).
    pub fn start_reader(&self) -> io::Result<TerminalReader> {
        TerminalReader::start(self.master.try_clone()?)
    }

    /// Reads what is waiting now into `buf`, never blocking. `true` at the end of the terminal. Only with no reader running.
    pub fn drain(&self, buf: &mut HeldBuffer) -> io::Result<bool> {
        let mut master = self.master.try_clone()?;
        let mut chunk = [0u8; 16 * 1024];
        loop {
            let mut fds = [pollfd(master.as_raw_fd())];
            if poll(&mut fds, 0)? == 0 {
                return Ok(false);
            }
            match read_ready(&mut master, &mut chunk)? {
                Some(n) => buf.push(&chunk[..n]),
                None => return Ok(true),
            }
        }
    }
}

impl Drop for HeldTerminal {
    fn drop(&mut self) {
        // A holder that lets go of an agent that still runs ends it, as the master closing would; and its leader is not left a zombie.
        if self.exit.is_none() {
            self.kill_and_reap();
        }
    }
}

/// F517804: reads a terminal and throws away what comes, on a thread of its own, until dropped. macOS keeps a killed program in the
/// exiting state while its terminal holds output nobody reads (seen for 21 s, a line is enough), so whoever waits for it without reading
/// waits for good. A no-op on other systems, where it ends all the same.
pub(crate) struct ReadAway(Arc<std::sync::atomic::AtomicBool>);

impl ReadAway {
    pub(crate) fn start(master: &File) -> Self {
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        if cfg!(target_os = "macos") {
            if let Ok(mut master) = master.try_clone() {
                let done = Arc::clone(&done);
                // Never waited for: another reader of the same terminal may take the bytes between the look and the read, which then
                // blocks until the terminal ends: the last program on it closes it, or this process ends. Until then this thread and
                // its copy of the terminal stay, which is no leak that grows.
                let _ = std::thread::Builder::new()
                    .name("agora-held-discard".into())
                    .spawn(move || {
                        let mut chunk = [0u8; 4096];
                        while !done.load(std::sync::atomic::Ordering::Acquire) {
                            let mut fds = [pollfd(master.as_raw_fd())];
                            match poll(&mut fds, 20) {
                                Ok(0) => continue,
                                Ok(_) => {}
                                Err(_) => break,
                            }
                            if !matches!(read_ready(&mut master, &mut chunk), Ok(Some(_))) {
                                break;
                            }
                        }
                    });
            }
        }
        Self(done)
    }
}

impl Drop for ReadAway {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
}

// ----- the reader -----

struct Shared {
    buffer: HeldBuffer,
    ended: bool,
}

/// One thread reading one terminal into a bounded buffer. [`TerminalReader::end`] stops it and waits for it, so no read is in flight
/// when the buffer is handed over: a line read just then would otherwise be in neither the buffer nor the terminal.
pub struct TerminalReader {
    shared: Arc<Mutex<Shared>>,
    wake: File,
    thread: Option<JoinHandle<()>>,
}

impl TerminalReader {
    fn start(master: File) -> io::Result<Self> {
        let (wake_r, wake_w) = wake_pipe()?;
        let shared = Arc::new(Mutex::new(Shared {
            buffer: HeldBuffer::default(),
            ended: false,
        }));
        let theirs = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("agora-held-reader".into())
            .spawn(move || read_loop(master, wake_r, &theirs))?;
        Ok(Self {
            shared,
            wake: File::from(wake_w),
            thread: Some(thread),
        })
    }

    /// Whether the terminal ended while being read.
    pub fn ended(&self) -> bool {
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).ended
    }

    /// Bytes kept so far.
    pub fn buffered(&self) -> usize {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .buffer
            .len()
    }

    /// Ends the read and waits until it has ended, then returns what it kept. Output not read yet stays in the terminal.
    pub fn end(mut self) -> Collected {
        self.stop();
        let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        Collected {
            buffer: std::mem::take(&mut s.buffer),
            ended: s.ended,
        }
    }

    fn stop(&mut self) {
        let Some(thread) = self.thread.take() else {
            return;
        };
        // A full pipe cannot happen (one byte, once); a failed write only means the thread is gone already.
        let _ = io::Write::write(&mut &self.wake, &[1]);
        let _ = thread.join();
    }
}

impl Drop for TerminalReader {
    fn drop(&mut self) {
        self.stop();
    }
}

/// A pipe that no program this process starts can inherit: made close-on-exec in one step where the system allows, and otherwise under
/// the lock that serializes starting programs.
pub(crate) fn wake_pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut ends = [0 as libc::c_int; 2];
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        // SAFETY: a valid out array of two descriptors.
        cvt(unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC) })?;
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let _guard = crate::unix::spawn_lock();
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        // SAFETY: a valid out array of two descriptors.
        cvt(unsafe { libc::pipe(ends.as_mut_ptr()) })?;
    }
    // SAFETY: pipe returned two fresh descriptors that nothing else owns.
    let (r, w) = unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    for fd in [&r, &w] {
        // SAFETY: plain fcntl on a descriptor we own.
        cvt(unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) })?;
    }
    Ok((r, w))
}

fn read_loop(mut master: File, wake: OwnedFd, shared: &Mutex<Shared>) {
    let mut chunk = vec![0u8; 16 * 1024];
    loop {
        let mut fds = [pollfd(master.as_raw_fd()), pollfd(wake.as_raw_fd())];
        if poll(&mut fds, -1).is_err() {
            break;
        }
        // The stop request wins over output that is waiting: that output stays in the terminal for the node.
        if fds[1].revents != 0 {
            break;
        }
        if fds[0].revents == 0 {
            continue;
        }
        match read_ready(&mut master, &mut chunk) {
            Ok(Some(n)) => shared
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .buffer
                .push(&chunk[..n]),
            Ok(None) | Err(_) => {
                shared.lock().unwrap_or_else(|e| e.into_inner()).ended = true;
                break;
            }
        }
    }
}

// ----- watching a process -----

/// Another process (the node, or the holder), watched for its end. Opened once and checked against its start time on that handle.
pub struct ProcessWatch {
    pid: u32,
    started: u64,
    #[cfg(target_os = "linux")]
    pidfd: Option<OwnedFd>,
    #[cfg(target_os = "macos")]
    kq: Option<OwnedFd>,
}

impl ProcessWatch {
    /// Watches process `pid`, which must have started at `started` ([`crate::process_start_time`]); `NotFound` when no such process
    /// runs or another one has its pid now. The check follows the opening of the handle, so the two cannot name two processes.
    pub fn open(pid: u32, started: u64) -> io::Result<Self> {
        #[allow(unused_mut)]
        let mut watch = Self {
            pid,
            started,
            #[cfg(target_os = "linux")]
            pidfd: None,
            #[cfg(target_os = "macos")]
            kq: None,
        };
        #[cfg(target_os = "linux")]
        {
            // SAFETY: pidfd_open takes a pid and flags and returns a new descriptor or -1.
            let r = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::pid_t, 0) };
            if r >= 0 {
                // SAFETY: a fresh descriptor that nothing else owns.
                let fd = unsafe { OwnedFd::from_raw_fd(r as RawFd) };
                // SAFETY: plain fcntl on a descriptor we own.
                cvt(unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) })?;
                watch.pidfd = Some(fd);
            } else {
                let e = io::Error::last_os_error();
                // No such process; any other failure (an old kernel, a seccomp filter) falls back to the start-time poll.
                if e.raw_os_error() == Some(libc::ESRCH) {
                    return Err(io::Error::from(io::ErrorKind::NotFound));
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            watch.kq = register_exit(pid)?;
        }
        if crate::process_start_time(pid) != Some(started) {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        Ok(watch)
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Whether the watched process may pass for this user's own (T79). Unix: yes. The holder's socket is in the owner-only `run`
    /// folder that confined agents cannot reach, and the kernel's peer credentials already said this user serves it
    /// (`LocalStream::server`).
    pub fn runs_as_this_user(&self) -> bool {
        true
    }

    /// Whether the process has ended (an ended one nobody reaped yet counts), without waiting.
    pub fn ended(&self) -> bool {
        #[cfg(target_os = "linux")]
        if let Some(fd) = &self.pidfd {
            let mut fds = [pollfd(fd.as_raw_fd())];
            return poll(&mut fds, 0).is_ok_and(|n| n > 0);
        }
        #[cfg(target_os = "macos")]
        if let Some(kq) = &self.kq {
            if exit_seen(kq.as_raw_fd()) {
                return true;
            }
        }
        crate::process_start_time(self.pid) != Some(self.started)
    }

    /// Waits up to `timeout` for the process to end.
    pub fn wait(&self, timeout: Duration) -> bool {
        let end = std::time::Instant::now().checked_add(timeout);
        loop {
            if self.ended() {
                return true;
            }
            let sleep = match end {
                Some(end) => {
                    let left = end.saturating_duration_since(std::time::Instant::now());
                    if left.is_zero() {
                        return false;
                    }
                    left.min(Duration::from_millis(10))
                }
                None => Duration::from_millis(10),
            };
            std::thread::sleep(sleep);
        }
    }
}

#[cfg(target_os = "macos")]
fn register_exit(pid: u32) -> io::Result<Option<OwnedFd>> {
    // SAFETY: plain system call.
    let kq = unsafe { libc::kqueue() };
    if kq < 0 {
        return Ok(None);
    }
    // SAFETY: a fresh descriptor that nothing else owns.
    let kq = unsafe { OwnedFd::from_raw_fd(kq) };
    // SAFETY: an all-zero kevent64_s is a valid value.
    let mut ev: libc::kevent64_s = unsafe { std::mem::zeroed() };
    ev.ident = u64::from(pid);
    ev.filter = libc::EVFILT_PROC;
    ev.flags = libc::EV_ADD | libc::EV_ONESHOT;
    ev.fflags = libc::NOTE_EXIT;
    // SAFETY: valid kqueue and one valid change; no event list requested.
    let r = unsafe {
        libc::kevent64(
            kq.as_raw_fd(),
            &ev,
            1,
            std::ptr::null_mut(),
            0,
            libc::KEVENT_FLAG_NONE,
            std::ptr::null(),
        )
    };
    if r < 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() == Some(libc::ESRCH) {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        // Registering can fail for a process of another user; the start-time poll still works.
        return Ok(None);
    }
    Ok(Some(kq))
}

/// Whether the watched process was seen to end. t-19500: by `kevent64`, whose `KEVENT_FLAG_IMMEDIATE` only looks; a `kevent` with a time
/// of 0 counts as one wake-up of the computer each time, and the node looks here dozens of times a second. A kqueue set up by the one
/// call refuses the other, so [`register_exit`] uses `kevent64` too. Only the end itself is an end; anything else, an error too, says
/// "not seen", and the caller then compares the start time.
#[cfg(target_os = "macos")]
fn exit_seen(kq: RawFd) -> bool {
    // SAFETY: an all-zero kevent64_s is a valid out-buffer.
    let mut ev: libc::kevent64_s = unsafe { std::mem::zeroed() };
    // SAFETY: no changes, one valid out event, and no time to wait, which the flag says; a bad descriptor is an error.
    let r = unsafe {
        libc::kevent64(
            kq,
            std::ptr::null(),
            0,
            &mut ev,
            1,
            libc::KEVENT_FLAG_IMMEDIATE,
            std::ptr::null(),
        )
    };
    r == 1
        && ev.filter == libc::EVFILT_PROC
        && ev.fflags & libc::NOTE_EXIT != 0
        && ev.flags & libc::EV_ERROR == 0
}

// ----- sessions and peers -----

/// Closes every descriptor this process was handed at its start but 0, 1 and 2 (a pipe of its starter, another program's log). The holder
/// calls it first thing, before it opens anything of its own.
pub(crate) fn close_inherited_descriptors() {
    crate::unix::close_from(3);
}

/// Makes this process the leader of a session of its own (no terminal, not in the starter's group), so what ends the starter's session
/// or group does not end it. Already a session leader is fine. A process that leads a process group cannot call `setsid` (`EPERM`):
/// that is an error here, never ignored, for a holder left in its starter's session would end with it. Whoever starts the holder
/// must make sure it is not a group leader (start it detached, or fork once).
pub(crate) fn start_new_session() -> io::Result<()> {
    // SAFETY: plain system calls.
    unsafe {
        if libc::getsid(0) == libc::getpid() {
            return Ok(());
        }
        cvt(libc::setsid()).map(|_| ())
    }
}

/// The process and user at the other end of a connected unix socket, as the kernel recorded them when it connected.
pub(crate) fn peer_of(sock: RawFd) -> io::Result<crate::Peer> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let mut cred: libc::ucred = libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: a valid out buffer and its length.
        cvt(unsafe {
            libc::getsockopt(
                sock,
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&mut cred as *mut libc::ucred).cast(),
                &mut len,
            )
        })?;
        // SAFETY: plain system call.
        let mine = unsafe { libc::geteuid() };
        Ok(crate::Peer {
            pid: cred.pid as u32,
            same_user: cred.uid == mine,
        })
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        let (mut uid, mut gid): (libc::uid_t, libc::gid_t) = (0, 0);
        // SAFETY: valid out pointers.
        cvt(unsafe { libc::getpeereid(sock, &mut uid, &mut gid) })?;
        let mut pid: libc::pid_t = 0;
        let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
        // SAFETY: a valid out buffer and its length.
        cvt(unsafe {
            libc::getsockopt(
                sock,
                libc::SOL_LOCAL,
                libc::LOCAL_PEERPID,
                (&mut pid as *mut libc::pid_t).cast(),
                &mut len,
            )
        })?;
        // SAFETY: plain system call.
        let mine = unsafe { libc::geteuid() };
        Ok(crate::Peer {
            pid: pid as u32,
            same_user: uid == mine,
        })
    }
}

// ----- descriptors over a unix socket -----

#[cfg(any(target_os = "linux", target_os = "android"))]
const SEND_FLAGS: libc::c_int = libc::MSG_NOSIGNAL;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const SEND_FLAGS: libc::c_int = 0;

/// Room for one `SCM_RIGHTS` message, aligned for `cmsghdr`: 64 bytes, enough for [`crate::MAX_BESIDE`] descriptors sent (and for
/// more received: a peer that sends more is answered by the caller, which counts what came, never by a cut-off message).
const CONTROL_WORDS: usize = 8;

/// Whether `sock`'s connection is shut in both directions, by the peer closing it or by a shutdown of this end: `poll(2)` with no
/// wait reports a hang-up (Linux: both directions shut; macOS: the end of the stream, `EV_EOF`), also while bytes the peer sent are
/// still to be read. This is the state in which macOS refuses a new socket timeout with `EINVAL`.
pub(crate) fn hung_up(sock: RawFd) -> io::Result<bool> {
    let mut p = libc::pollfd {
        fd: sock,
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        // SAFETY: one valid pollfd that lives through the call; a zero timeout never blocks.
        let r = unsafe { libc::poll(&mut p, 1, 0) };
        if r >= 0 {
            return Ok(r > 0 && p.revents & libc::POLLHUP != 0);
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

/// Raises `sock`'s `SO_SNDBUF` to `bytes`, or to the largest half of it the system takes; not asked when it has as much. Linux
/// grants at most `net.core.wmem_max` without saying so (less than there was only where `wmem_default` is set above it),
/// macOS refuses what is over `kern.ipc.maxsockbuf`.
pub(crate) fn grow_send_buffer(sock: RawFd, bytes: usize) {
    let mut now: libc::c_int = 0;
    let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: `now` and `len` outlive the call and `len` is the size of `now`; a bad descriptor is an error, not undefined.
    let read = unsafe {
        libc::getsockopt(
            sock,
            libc::SOL_SOCKET,
            libc::SO_SNDBUF,
            (&mut now as *mut libc::c_int).cast(),
            &mut len,
        )
    };
    if read != 0 {
        return;
    }
    // Linux keeps, and answers with, twice what was set (`socket(7)`): half of it is what was asked for.
    let have = if cfg!(any(target_os = "linux", target_os = "android")) {
        now / 2
    } else {
        now
    };
    let mut want = libc::c_int::try_from(bytes).unwrap_or(libc::c_int::MAX);
    while want > have {
        // SAFETY: `want` outlives the call and its size is passed.
        let set = unsafe {
            libc::setsockopt(
                sock,
                libc::SOL_SOCKET,
                libc::SO_SNDBUF,
                (&want as *const libc::c_int).cast(),
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        if set == 0 {
            return;
        }
        want /= 2;
    }
}

/// Waits until `sock` is writable (or in error or hung up), at most `timeout`. `Ok(false)` on the time running out.
pub(crate) fn wait_writable(sock: RawFd, timeout: std::time::Duration) -> io::Result<bool> {
    wait_writable_polling(sock, timeout, libc::c_int::MAX)
}

/// [`wait_writable`], with each `poll(2)` waiting at most `max_poll_ms` (its argument is an `int` of milliseconds).
fn wait_writable_polling(
    sock: RawFd,
    timeout: std::time::Duration,
    max_poll_ms: libc::c_int,
) -> io::Result<bool> {
    // A timeout past what an `Instant` can hold (`Duration::MAX`) has no end: it waits until writable.
    let end = std::time::Instant::now().checked_add(timeout);
    loop {
        let left = end.map_or(timeout, |end| {
            end.saturating_duration_since(std::time::Instant::now())
        });
        // Rounded up to a whole millisecond, so the wait never ends before the time given.
        let ms = left.as_nanos().div_ceil(1_000_000).min(max_poll_ms as u128) as libc::c_int;
        let mut p = libc::pollfd {
            fd: sock,
            events: libc::POLLOUT,
            revents: 0,
        };
        // SAFETY: one valid pollfd that lives through the call.
        let r = unsafe { libc::poll(&mut p, 1, ms) };
        if r > 0 {
            return Ok(true);
        }
        if r == 0 {
            // One poll waits at most `max_poll_ms`: the time has run out only at the wait's own end (never, with no end).
            if end.is_some_and(|end| std::time::Instant::now() >= end) {
                return Ok(false);
            }
            continue;
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

/// One `sendmsg` of `bytes`, with `fd` attached to them when given. Returns how many bytes went; the descriptor went with them
/// when that is more than 0.
pub(crate) fn send_with_fd(sock: RawFd, bytes: &[u8], fd: Option<RawFd>) -> io::Result<usize> {
    send_with_fds(sock, bytes, fd.as_slice())
}

/// One `sendmsg` of `bytes`, with `fds` attached to them in one `SCM_RIGHTS` message (ADR-0160 Amendment A: a confined start sends
/// several). At most [`crate::MAX_BESIDE`]; more is refused before anything is sent. Returns how many bytes went; the descriptors
/// went with them when that is more than 0.
pub(crate) fn send_with_fds(sock: RawFd, bytes: &[u8], fds: &[RawFd]) -> io::Result<usize> {
    if fds.len() > crate::MAX_BESIDE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "too many descriptors for one message",
        ));
    }
    let mut iov = libc::iovec {
        iov_base: bytes.as_ptr() as *mut libc::c_void,
        iov_len: bytes.len(),
    };
    let mut control = [0u64; CONTROL_WORDS];
    // SAFETY: an all-zero msghdr is a valid value.
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    if !fds.is_empty() {
        let data = std::mem::size_of_val(fds) as u32;
        // SAFETY: CMSG_SPACE/CMSG_LEN are pure size computations.
        let space = unsafe { libc::CMSG_SPACE(data) } as usize;
        debug_assert!(space <= std::mem::size_of_val(&control));
        msg.msg_control = control.as_mut_ptr().cast();
        msg.msg_controllen = space as _;
        // SAFETY: msg_control points at a zeroed, aligned buffer of `space` bytes (at most MAX_BESIDE descriptors fit, checked
        // above), so the first header and its data fit.
        unsafe {
            let c = libc::CMSG_FIRSTHDR(&msg);
            (*c).cmsg_level = libc::SOL_SOCKET;
            (*c).cmsg_type = libc::SCM_RIGHTS;
            (*c).cmsg_len = libc::CMSG_LEN(data) as _;
            std::ptr::copy_nonoverlapping(
                fds.as_ptr().cast::<u8>(),
                libc::CMSG_DATA(c),
                data as usize,
            );
        }
    }
    loop {
        // SAFETY: `msg` and everything it points at live through the call.
        let r = unsafe { libc::sendmsg(sock, &msg, SEND_FLAGS) };
        if r >= 0 {
            return Ok(r as usize);
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

/// One `recvmsg` into `buf` that also collects a descriptor sent with the bytes (at most one is kept; any more are closed). Callers
/// read a message in exact sizes, so a descriptor sent with its first byte is never mixed up with the next message's.
pub(crate) fn recv_with_fd(sock: RawFd, buf: &mut [u8]) -> io::Result<(usize, Option<OwnedFd>)> {
    let (n, fds) = recv_with_fds(sock, buf)?;
    // The first is kept; the others are closed as they are dropped here.
    Ok((n, fds.into_iter().next()))
}

/// [`recv_with_fd`] keeping every descriptor that came, in the order sent, each marked close-on-exec (ADR-0160 Amendment A). The
/// caller counts them: one that expected fewer closes the rest by dropping them.
pub(crate) fn recv_with_fds(sock: RawFd, buf: &mut [u8]) -> io::Result<(usize, Vec<OwnedFd>)> {
    let mut iov = libc::iovec {
        iov_base: buf.as_mut_ptr().cast(),
        iov_len: buf.len(),
    };
    let mut control = [0u64; CONTROL_WORDS];
    // SAFETY: an all-zero msghdr is a valid value.
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = control.as_mut_ptr().cast();
    msg.msg_controllen = std::mem::size_of_val(&control) as _;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let flags = libc::MSG_CMSG_CLOEXEC;
    // No MSG_CMSG_CLOEXEC here: a descriptor that comes is marked close-on-exec just after `recvmsg` installs it. A start of this
    // process in between would inherit it (ADR-0162 (b): a login's pipe). In the holder none can: it receives and starts on one
    // thread, and every program it starts marks every descriptor from 3 close-on-exec before its `exec` (`cloexec_from(3)`). The
    // receive and the mark also run under [`SPAWN_LOCK`], which keeps out a terminal start of another thread of a caller that has
    // one. A blocking wait under that lock would hold every such start back, so first wait for a byte by peeking with no room for
    // descriptors (nothing is installed by it), then take the lock and receive without waiting.
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let (flags, _guard) = {
        let mut one = [0u8; 1];
        loop {
            // SAFETY: a one-byte peek into a live buffer; no control buffer, so no descriptor is installed.
            let r = unsafe { libc::recv(sock, one.as_mut_ptr().cast(), 1, libc::MSG_PEEK) };
            if r >= 0 {
                break;
            }
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
        let guard = crate::unix::SPAWN_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        (libc::MSG_DONTWAIT, guard)
    };
    let n = loop {
        // SAFETY: `msg` and everything it points at live through the call.
        let r = unsafe { libc::recvmsg(sock, &mut msg, flags) };
        if r >= 0 {
            break r as usize;
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    };
    let mut got: Vec<OwnedFd> = Vec::new();
    // SAFETY: the kernel filled `msg_control` with well-formed headers; each data area holds `cmsg_len - CMSG_LEN(0)` bytes.
    unsafe {
        let mut c = libc::CMSG_FIRSTHDR(&msg);
        while !c.is_null() {
            if (*c).cmsg_level == libc::SOL_SOCKET && (*c).cmsg_type == libc::SCM_RIGHTS {
                let bytes = (*c).cmsg_len as usize - libc::CMSG_LEN(0) as usize;
                let data = libc::CMSG_DATA(c);
                for i in 0..bytes / std::mem::size_of::<RawFd>() {
                    let mut fd: RawFd = -1;
                    std::ptr::copy_nonoverlapping(
                        data.add(i * std::mem::size_of::<RawFd>()),
                        (&mut fd as *mut RawFd).cast::<u8>(),
                        std::mem::size_of::<RawFd>(),
                    );
                    // Owned first, so every descriptor that came is closed on any way out below.
                    got.push(OwnedFd::from_raw_fd(fd));
                }
            }
            c = libc::CMSG_NXTHDR(&msg, c);
        }
    }
    if msg.msg_flags & libc::MSG_CTRUNC != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "descriptors were cut off",
        ));
    }
    // Each is marked close-on-exec before the caller can use it: macOS has no MSG_CMSG_CLOEXEC (this runs under SPAWN_LOCK there);
    // on Linux this only repeats it. A mark that fails is an error, and every descriptor that came is closed as `got` is dropped
    // (agent-246's read of t-6584 step 1: the mark's result was not checked).
    for fd in &got {
        // SAFETY: F_SETFD on a descriptor this function owns.
        if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok((n, got))
}

// ----- a held agent's terminal, on the node's side -----

/// The node's side of a held agent (ADR-0079 decision 3): the master the holder handed over, read and written by the node itself, as
/// [`crate::unix`] does for an agent the node started. Nothing passes through the holder per byte. What only the agent's parent knows
/// (its exit status, a signal to its group) is asked of the holder through [`HeldControl`].
struct HeldPty {
    master: File,
    pid: u32,
    control: Arc<dyn HeldControl>,
    output: std::sync::mpsc::Receiver<Vec<u8>>,
    shared: Arc<HeldShared>,
    reader: Option<JoinHandle<()>>,
    status: Option<ExitStatus>,
}

/// What a [`HeldPty`] and its [`crate::PtyControl`] share.
struct HeldShared {
    /// The node is stopping and leaves the agent running: nothing ends it from here on.
    detached: std::sync::atomic::AtomicBool,
    /// The input writer the agent's end (or the node letting go) interrupts, as for an agent the node started
    /// ([`crate::unix::WriterSlot`]).
    slot: Arc<crate::unix::WriterSlot>,
    /// Ends the reader's wait (the write end of a pipe the reader polls with the master).
    wake: File,
}

impl HeldShared {
    fn detach(&self) {
        self.detached
            .store(true, std::sync::atomic::Ordering::Release);
        // One byte once; a full pipe cannot happen, and a failed write only means the reader is gone already.
        let _ = io::Write::write(&mut &self.wake, &[1]);
    }

    fn detached(&self) -> bool {
        self.detached.load(std::sync::atomic::Ordering::Acquire)
    }
}

const HELD_CHUNK: usize = 16 * 1024;
const HELD_QUEUE: usize = 64;

/// The end of an agent whose holder is gone: nothing is known of how it ended.
const LOST: ExitStatus = ExitStatus {
    code: None,
    signal: None,
};

/// Wraps the master the holder handed over as a [`crate::Pty`] of the node's terminal actor. The reader waits with `poll` on the master
/// and a wake pipe, so that [`crate::PtyControl::detach`] and dropping it end the read (a node that lets go must not take output meant
/// for the next one); it reads the master blocking and in the same chunks as an agent the node started.
pub fn held_pty(
    master: TerminalHandle,
    pid: u32,
    control: Arc<dyn HeldControl>,
) -> io::Result<Box<dyn crate::Pty>> {
    crate::unix::install_interrupt_handler();
    let master = master.into_file()?;
    let (wake_r, wake_w) = wake_pipe()?;
    let mut read_side = master.try_clone()?;
    let (tx, output) = std::sync::mpsc::sync_channel::<Vec<u8>>(HELD_QUEUE);
    let slot = Arc::new(crate::unix::WriterSlot::default());
    let ends = Arc::clone(&slot);
    let reader = std::thread::Builder::new()
        .name("agora-held-pty-reader".into())
        .spawn(move || {
            let mut buf = vec![0u8; HELD_CHUNK];
            loop {
                let mut fds = [pollfd(read_side.as_raw_fd()), pollfd(wake_r.as_raw_fd())];
                if poll(&mut fds, -1).is_err() || fds[1].revents != 0 {
                    break;
                }
                if fds[0].revents == 0 {
                    continue;
                }
                match read_ready(&mut read_side, &mut buf) {
                    Ok(Some(n)) => {
                        if tx.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                    Ok(None) | Err(_) => break,
                }
            }
            // The agent's terminal ended, or the node lets go of it: a write blocked on it never ends by itself.
            ends.end();
        })?;
    Ok(Box::new(HeldPty {
        master,
        pid,
        control,
        output,
        shared: Arc::new(HeldShared {
            detached: std::sync::atomic::AtomicBool::new(false),
            slot,
            wake: File::from(wake_w),
        }),
        reader: Some(reader),
        status: None,
    }))
}

fn kill_through_holder(shared: &HeldShared, control: &dyn HeldControl) -> io::Result<()> {
    if shared.detached() {
        return Ok(());
    }
    control.signal(HeldSignal::Kill)
}

impl crate::Pty for HeldPty {
    fn output(&self) -> &std::sync::mpsc::Receiver<Vec<u8>> {
        &self.output
    }

    fn write_input(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.shared.slot.write(&mut self.master, bytes)
    }

    fn resize(&mut self, cols: u16, rows: u16) -> io::Result<()> {
        let ws = winsize(cols, rows);
        // SAFETY: a valid master and a pointer to a live winsize.
        cvt(unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ as _, &ws) }).map(|_| ())
    }

    fn pid(&self) -> u32 {
        self.pid
    }

    fn kill(&mut self) -> io::Result<()> {
        if self.status.is_some() {
            return Ok(());
        }
        kill_through_holder(&self.shared, self.control.as_ref())
    }

    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        if self.status.is_none() {
            if self.shared.detached() {
                // The node lets go: this ends the actor, and is not an end of the agent (nothing is reported of it).
                return Ok(Some(LOST));
            }
            self.status = match self.control.exit_status() {
                Ok(s) => s,
                // The holder is gone: the agent's own end cannot be known.
                Err(_) => Some(LOST),
            };
            if self.status.is_some() {
                self.shared.slot.end();
            }
        }
        Ok(self.status)
    }

    fn wait(&mut self) -> io::Result<ExitStatus> {
        loop {
            if let Some(s) = self.try_wait()? {
                return Ok(s);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn foreground_pid(&self) -> io::Result<u32> {
        // SAFETY: a valid master.
        let pgid = cvt(unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) })?;
        Ok(pgid as u32)
    }

    fn control(&self) -> io::Result<crate::PtyControl> {
        Ok(crate::PtyControl {
            inner: Arc::new(HeldControlOps {
                input: Mutex::new(self.master.try_clone()?),
                master: self.master.try_clone()?,
                pid: self.pid,
                control: Arc::clone(&self.control),
                shared: Arc::clone(&self.shared),
            }),
        })
    }
}

impl Drop for HeldPty {
    fn drop(&mut self) {
        // Ends the read first, so that no copy of the master outlives this value (a copy that kept reading would take output meant for
        // the next node). Does not end the agent: that is `kill`, which the terminal's own drop calls first and which does nothing once
        // detached.
        self.output = std::sync::mpsc::sync_channel(1).1;
        self.shared.detach();
        if let Some(r) = self.reader.take() {
            let _ = r.join();
        }
    }
}

/// [`crate::PtyControl`] of a held agent: input and size on the node's own copy of the master, a kill through the holder.
struct HeldControlOps {
    input: Mutex<File>,
    master: File,
    pid: u32,
    control: Arc<dyn HeldControl>,
    shared: Arc<HeldShared>,
}

impl crate::PtyControlOps for HeldControlOps {
    fn write_input(&self, bytes: &[u8]) -> io::Result<()> {
        let mut f = self.input.lock().unwrap_or_else(|e| e.into_inner());
        self.shared.slot.write(&mut f, bytes)
    }

    fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let ws = winsize(cols, rows);
        // SAFETY: a valid master and a pointer to a live winsize.
        cvt(unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ as _, &ws) }).map(|_| ())
    }

    fn kill(&self) -> io::Result<()> {
        kill_through_holder(&self.shared, self.control.as_ref())
    }

    fn foreground_pid(&self) -> io::Result<u32> {
        // SAFETY: a valid master.
        let pgid = cvt(unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) })?;
        Ok(pgid as u32)
    }

    fn pid(&self) -> u32 {
        self.pid
    }

    fn detach(&self) {
        self.shared.detach();
    }

    fn held_child_exited(&self) -> Option<bool> {
        if self.shared.detached() {
            return Some(false);
        }
        Some(matches!(self.control.is_exited(), Ok(true)))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::held::HELD_BUFFER;

    /// Whether process `pid` is gone or ended (a zombie waiting to be collected counts as ended).
    #[cfg(target_os = "linux")]
    fn ended(pid: libc::pid_t) -> bool {
        match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            // The state follows the command's closing parenthesis.
            Ok(stat) => stat
                .rsplit_once(')')
                .is_some_and(|(_, rest)| rest.trim_start().starts_with(['Z', 'X'])),
            Err(_) => true,
        }
    }

    #[cfg(target_os = "macos")]
    fn ended(pid: libc::pid_t) -> bool {
        // gone (ESRCH) or a zombie
        crate::procinfo::start_time(pid as u32).is_none()
    }

    /// F517804: a child that does not end though it was told to is let go after [`REAP_WAIT`], and still collected when it ends, with the
    /// rest of its session. (It is not signalled here, as one that runs as another user would not be.)
    #[test]
    fn a_child_that_does_not_end_is_collected_later() {
        use std::os::unix::process::CommandExt;
        let mut cmd = std::process::Command::new("/bin/bash");
        cmd.args(["-c", "set -m; sleep 600 & echo $!; exec sleep 600"])
            .stdout(std::process::Stdio::piped());
        // SAFETY: between fork and exec; `setsid` is a plain, async-signal-safe system call.
        unsafe { cmd.pre_exec(|| cvt(libc::setsid()).map(drop)) };
        let mut child = cmd.spawn().unwrap();
        let pid = child.id() as libc::pid_t;
        let mut line = String::new();
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        std::io::BufRead::read_line(&mut out, &mut line).unwrap();
        let member: libc::pid_t = line.trim().parse().unwrap();
        let began = std::time::Instant::now();
        reap_killed(&mut child, true);
        let took = began.elapsed();
        let (running, member_runs) = (child_state(pid).unwrap(), !ended(member));
        // SAFETY: this test's own child, not collected yet.
        unsafe { libc::kill(pid, libc::SIGKILL) };
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while !(collected(pid) && ended(member)) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let (gone, member_gone) = (collected(pid), ended(member));
        if !member_gone {
            // SAFETY: the process this test's own child started and named.
            unsafe { libc::kill(member, libc::SIGKILL) };
        }
        assert!(took >= REAP_WAIT && took < REAP_WAIT * 2, "{took:?}");
        assert_eq!((running, member_runs), (ChildState::Running, true));
        assert!(gone, "never collected");
        assert!(member_gone, "the rest of its session was left");
    }

    /// F517804: an agent whose terminal holds output nobody has read is killed and collected all the same. On macOS `kill_and_reap` never
    /// came back for one line of it.
    #[test]
    fn a_killed_agent_with_unread_output_is_collected() {
        for (script, end_session) in [
            ("echo up; sleep 600", true),
            ("yes", true),
            ("echo up; sleep 600", false),
        ] {
            let config = PtyConfig {
                argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
                cwd: None,
                env: vec![("PATH".into(), "/usr/bin:/bin".into())],
                cols: 80,
                rows: 24,
                limits: Default::default(),
                sandbox: None,
                identity: None,
                env_remove: Vec::new(),
                pass: None,
                spawned: None,
            };
            let mut term = HeldTerminal::start_with_cleanup(&config, end_session).unwrap();
            let mut master = term.master.try_clone().unwrap();
            // Its output is there, and nobody takes it.
            assert_eq!(poll(&mut [pollfd(master.as_raw_fd())], 10_000).unwrap(), 1);
            let (tx, rx) = std::sync::mpsc::channel();
            let killing = std::thread::spawn(move || {
                term.kill_and_reap();
                let _ = tx.send(());
            });
            let ended = rx.recv_timeout(Duration::from_secs(10)).is_ok();
            // Read here when it did not, so the test itself ends.
            while !ended && !killing.is_finished() {
                if poll(&mut [pollfd(master.as_raw_fd())], 10).unwrap() > 0 {
                    let _ = read_ready(&mut master, &mut [0u8; 4096]);
                }
            }
            killing.join().unwrap();
            assert!(ended, "{script}: the kill did not end it");
        }
    }

    /// F2453: `kill_and_reap` (what dropping a held pipe agent does, `agora down --agents` once its SIGTERM went unanswered) ends the
    /// agent's session whole, as `try_wait` does: a member job control moved into a group of its own is ended too, and a process in
    /// another session is left alone. Before, it killed the group and collected the leader without the session walk.
    #[test]
    fn kill_and_reap_ends_the_rest_of_a_pipe_agents_session() {
        use std::time::{Duration, Instant};
        let file = std::env::temp_dir().join(format!("agora-kill-reap-{}", std::process::id()));
        let _ = std::fs::remove_file(&file);
        // bash, not sh: job control (`set -m`) without a terminal gives the background job a group of its own only in bash. The leader
        // ignores SIGTERM, as an agent that does not answer `agora down` would.
        let script = format!(
            "set -m; sleep 600 & echo $! > '{}'; set +m; trap '' TERM; while :; do sleep 1; done",
            file.display()
        );
        let mut agent = HeldProcess::start(
            &["/bin/bash".into(), "-c".into(), script],
            None,
            &[("PATH".into(), "/usr/bin:/bin".into())],
        )
        .unwrap();
        let mut outsider = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let began = Instant::now();
        let member: libc::pid_t = loop {
            if let Some(pid) = std::fs::read_to_string(&file)
                .ok()
                .and_then(|t| t.trim().parse().ok())
            {
                break pid;
            }
            assert!(
                began.elapsed() < Duration::from_secs(10),
                "the member never started"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        let _ = std::fs::remove_file(&file);
        // SAFETY: plain system calls with integer arguments.
        let (sid, pgid) = unsafe { (libc::getsid(member), libc::getpgid(member)) };
        assert_eq!(
            sid as u32,
            agent.pid(),
            "the member is in the agent's session"
        );
        assert_ne!(
            pgid as u32,
            agent.pid(),
            "the member is in a group of its own"
        );

        agent.kill_and_reap();

        let began = Instant::now();
        while !ended(member) {
            if began.elapsed() > Duration::from_secs(5) {
                // SAFETY: the test's own leftover.
                unsafe { libc::kill(member, libc::SIGKILL) };
                panic!("the member in a group of its own outlived the agent");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            agent.try_wait().unwrap().and_then(|s| s.signal),
            Some(libc::SIGKILL)
        );
        assert!(
            outsider.try_wait().unwrap().is_none(),
            "a process outside the session was signalled"
        );
        let _ = outsider.kill();
        let _ = outsider.wait();
        // An agent whose own end was collected before keeps its own status.
        let mut done = HeldProcess::start(
            &["/bin/sh".into(), "-c".into(), "exit 3".into()],
            None,
            &[("PATH".into(), "/usr/bin:/bin".into())],
        )
        .unwrap();
        let began = Instant::now();
        while done.try_wait().unwrap().is_none() {
            assert!(began.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
        }
        done.kill_and_reap();
        assert_eq!(done.try_wait().unwrap().and_then(|s| s.code), Some(3));
    }

    /// The follow-up "The rest of a pipe agent's session is ended by pid number": a session with several members (one in the leader's
    /// group, two that job control moved into groups of their own) is ended whole, through pidfds and through the old path the pidfd
    /// path falls back to; a process outside the session is left alone.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_rest_of_a_session_is_ended_whole_by_pidfd_and_by_number() {
        use std::os::unix::process::CommandExt;
        use std::time::{Duration, Instant};
        for pidfds in [true, false] {
            let dir = std::env::temp_dir().join(format!(
                "agora-session-kill-{}-{pidfds}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let pids = dir.join("pids");
            // bash, not sh: job control (`set -m`) without a terminal gives each background job a group of its own only in bash.
            let mut leader = std::process::Command::new("bash");
            leader
                .arg("-c")
                .arg(format!(
                    "set -m; sleep 60 & echo $! >> '{p}'; sleep 60 & echo $! >> '{p}'; set +m; sleep 60 & echo $! >> '{p}'; \
                     echo ready > '{p}.ready'; wait",
                    p = pids.display()
                ))
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            // SAFETY: only setsid, async-signal-safe, between fork and exec.
            unsafe { leader.pre_exec(start_new_session) };
            let mut leader = leader.spawn().unwrap();
            let mut outsider = std::process::Command::new("sleep")
                .arg("60")
                .spawn()
                .unwrap();
            let sid = leader.id() as libc::pid_t;
            let began = Instant::now();
            while !dir.join("pids.ready").exists() {
                assert!(
                    began.elapsed() < Duration::from_secs(20),
                    "the session never started"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
            let members: Vec<libc::pid_t> = std::fs::read_to_string(&pids)
                .unwrap()
                .lines()
                .map(|l| l.trim().parse().unwrap())
                .collect();
            assert_eq!(members.len(), 3, "{members:?}");
            // SAFETY: plain system calls with integer arguments.
            let (sessions, groups): (Vec<_>, Vec<_>) = members
                .iter()
                .map(|&m| unsafe { (libc::getsid(m), libc::getpgid(m)) })
                .unzip();
            assert!(
                sessions.iter().all(|&s| s == sid),
                "all in the session: {sessions:?}"
            );
            assert!(
                groups.iter().filter(|&&g| g != sid).count() >= 2,
                "two members are in groups of their own, out of the leader's: {groups:?}"
            );

            kill_rest_of_session_with(sid, pidfds);

            let status = leader.wait().unwrap();
            assert_eq!(
                std::os::unix::process::ExitStatusExt::signal(&status),
                Some(libc::SIGKILL),
                "pidfds {pidfds}: the leader"
            );
            for &m in &members {
                let began = Instant::now();
                while !ended(m) {
                    assert!(
                        began.elapsed() < Duration::from_secs(10),
                        "pidfds {pidfds}: member {m} still runs"
                    );
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            assert!(
                outsider.try_wait().unwrap().is_none(),
                "pidfds {pidfds}: a process outside the session was signalled"
            );
            let _ = outsider.kill();
            let _ = outsider.wait();
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// F517801: members that keep starting children leave none behind. A session was looked through once, and a child started
    /// between that look and its parent's signal ran on (35 of 60 ends on Linux, with a member that starts one each millisecond).
    #[cfg(target_os = "linux")]
    #[test]
    fn members_that_keep_starting_children_leave_none_behind() {
        use std::os::unix::process::CommandExt;
        use std::time::{Duration, Instant};
        let running = |sid: libc::pid_t| -> usize {
            std::fs::read_dir("/proc")
                .unwrap()
                .flatten()
                .filter_map(|e| e.file_name().to_str()?.parse().ok())
                // SAFETY: a plain system call with an integer argument.
                .filter(|&p| p != sid && unsafe { libc::getsid(p) } == sid && !ended(p))
                .count()
        };
        let mut left = Vec::new();
        for end in 0..16 {
            // Alternately through pidfds and through the path they fall back to.
            let pidfds = end % 2 == 0;
            let mut leader = std::process::Command::new("bash");
            leader
                .args([
                    "-c",
                    "set -m; for i in 1 2 3; do (while :; do sleep 60 & sleep 0.001; done) & done; wait",
                ])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            // SAFETY: only setsid, async-signal-safe, between fork and exec.
            unsafe { leader.pre_exec(start_new_session) };
            let mut leader = leader.spawn().unwrap();
            let sid = leader.id() as libc::pid_t;
            let began = Instant::now();
            let mut started = running(sid);
            while started < 30 && began.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(10));
                started = running(sid);
            }

            kill_rest_of_session_with(sid, pidfds);

            // Time to end for those signalled; a child that was missed sleeps for a minute.
            let began = Instant::now();
            while running(sid) > 0 && began.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(10));
            }
            left.push(running(sid));
            // Nothing of the test's own stays, whatever the result.
            for _ in 0..50 {
                kill_rest_of_session_with(sid, pidfds);
            }
            let _ = leader.wait();
            assert!(started >= 30, "the members started only {started} children");
        }
        assert_eq!(left, [0; 16], "members left running, by end");
    }

    /// t-19521: a shell that starts its `sleep` anew whenever it is ended: every look finds one it has not met.
    #[cfg(target_os = "linux")]
    fn end_of_one_that_is_replaced_at_every_look() {
        use std::os::unix::process::CommandExt;
        use std::time::{Duration, Instant};
        let mut shell = std::process::Command::new("sh");
        shell
            .args(["-c", "while :; do sleep 60; done"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        // SAFETY: only setsid, async-signal-safe, between fork and exec.
        unsafe { shell.pre_exec(start_new_session) };
        let mut shell = shell.spawn().unwrap();
        let sid = shell.id() as libc::pid_t;
        let next_to = |was: libc::pid_t| {
            let began = Instant::now();
            loop {
                let other = std::fs::read_dir("/proc")
                    .unwrap()
                    .flatten()
                    .filter_map(|e| e.file_name().to_str()?.parse::<libc::pid_t>().ok())
                    // SAFETY: a plain system call with an integer argument.
                    .any(|p| {
                        p != sid && p != was && unsafe { libc::getsid(p) } == sid && !ended(p)
                    });
                if other {
                    return;
                }
                assert!(began.elapsed() < Duration::from_secs(20), "no member");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        next_to(0);
        // The shell itself is left alone, and one member is ended a look: the next may be listed in the same look.
        let (mut looks, mut done) = (0, 0);
        let more = end_session_members(sid, |pid| {
            // SAFETY: a plain system call with an integer argument.
            if pid == sid {
                looks += 1;
            } else if unsafe { libc::getsid(pid) } == sid && done < looks {
                done = looks;
                kill_if_in_session(pid, sid);
                next_to(pid);
                return true;
            }
            false
        });
        // SAFETY: the shell is not collected, so the number is its own; nothing of the session is left after this.
        unsafe { libc::kill(sid, libc::SIGKILL) };
        kill_rest_of_session(sid);
        let _ = shell.wait();
        assert_eq!((looks, more), (SESSION_LOOKS, true));
    }

    /// F517801: a running member that refuses the signal costs one look, not all of them; one that lets it through beside it costs one
    /// more. The refusal is played by the test: a real one needs a process of another user.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_member_that_refuses_the_signal_does_not_cost_every_look() {
        use std::os::unix::process::CommandExt;
        use std::time::{Duration, Instant};
        let mut refuses = std::process::Command::new("sleep");
        refuses.arg("60");
        // SAFETY: only setsid, async-signal-safe, between fork and exec.
        unsafe { refuses.pre_exec(start_new_session) };
        let mut refuses = refuses.spawn().unwrap();
        let sid = refuses.id() as libc::pid_t;
        let mut looks = 0;
        let more = end_session_members(sid, |pid| {
            looks += usize::from(pid == sid);
            pid != sid
        });
        assert_eq!((looks, more), (1, false), "only a member that refuses");
        // One that lets it through and is there at every look, as a large one is while the system takes its memory back.
        let mut looks = 0;
        let more = end_session_members(sid, |pid| {
            looks += usize::from(pid == sid);
            true
        });
        assert_eq!((looks, more), (SESSION_LOOKS, false));
        end_of_one_that_is_replaced_at_every_look();
        // A member beside it that is ended by the first look; the shell is in the session from its start.
        let _ = refuses.kill();
        let _ = refuses.wait();
        let mut shell = std::process::Command::new("sh");
        shell
            .args(["-c", "sleep 60 & wait"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        // SAFETY: only setsid, async-signal-safe, between fork and exec.
        unsafe { shell.pre_exec(start_new_session) };
        let mut shell = shell.spawn().unwrap();
        let sid = shell.id() as libc::pid_t;
        let others = || -> Vec<libc::pid_t> {
            std::fs::read_dir("/proc")
                .unwrap()
                .flatten()
                .filter_map(|e| e.file_name().to_str()?.parse().ok())
                // SAFETY: a plain system call with an integer argument.
                .filter(|&p| p != sid && unsafe { libc::getsid(p) } == sid && !ended(p))
                .collect()
        };
        let began = Instant::now();
        while others().is_empty() {
            assert!(began.elapsed() < Duration::from_secs(20), "no member");
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut looks = 0;
        let more = end_session_members(sid, |pid| {
            if pid == sid {
                looks += 1;
                return false;
            }
            let let_through = kill_if_in_session(pid, sid);
            let began = Instant::now();
            // SAFETY: a plain system call with an integer argument.
            while unsafe { libc::getsid(pid) } == sid && !ended(pid) {
                assert!(began.elapsed() < Duration::from_secs(20), "{pid} runs on");
                std::thread::sleep(Duration::from_millis(1));
            }
            let_through
        });
        let left = others();
        let _ = shell.kill();
        let _ = shell.wait();
        assert_eq!(
            (looks, more),
            (2, false),
            "one that was ended stood beside it"
        );
        assert_eq!(left, Vec::<libc::pid_t>::new());
    }

    /// Linux answers with twice what was set (`socket(7)`): a buffer of half the size asked for reads as if it had it.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_send_buffer_of_half_the_size_is_raised_and_a_larger_one_is_left() {
        use std::os::fd::AsRawFd;
        use std::os::unix::net::UnixStream;
        fn size(s: &UnixStream) -> usize {
            let (mut n, mut len): (libc::c_int, _) = (0, 4 as libc::socklen_t);
            // SAFETY: `n` and `len` outlive the call and `len` is the size of `n`.
            let r = unsafe {
                libc::getsockopt(
                    s.as_raw_fd(),
                    libc::SOL_SOCKET,
                    libc::SO_SNDBUF,
                    (&mut n as *mut libc::c_int).cast(),
                    &mut len,
                )
            };
            assert_eq!(r, 0);
            n as usize
        }
        fn set(s: &UnixStream, n: libc::c_int) {
            // SAFETY: `n` outlives the call and its size is passed.
            let r = unsafe {
                libc::setsockopt(
                    s.as_raw_fd(),
                    libc::SOL_SOCKET,
                    libc::SO_SNDBUF,
                    (&n as *const libc::c_int).cast(),
                    4,
                )
            };
            assert_eq!(r, 0);
        }
        // Well below the 208 KiB every system takes unless its owner lowered `net.core.wmem_max`.
        const ASKED: usize = 64 * 1024;
        let (a, _b) = UnixStream::pair().unwrap();
        set(&a, (ASKED / 2) as libc::c_int);
        assert_eq!(size(&a), ASKED, "half of it, read back doubled");
        grow_send_buffer(a.as_raw_fd(), ASKED);
        assert_eq!(size(&a), 2 * ASKED, "raised to what was asked for");
        set(&a, (3 * ASKED / 2) as libc::c_int);
        grow_send_buffer(a.as_raw_fd(), ASKED);
        assert_eq!(size(&a), 3 * ASKED, "a larger one is left as it is");
    }

    /// A bounded wait longer than one poll may last keeps polling until its own deadline (F78 review): with `poll(2)` capped
    /// at 20 ms, a 200 ms wait on a full socket still takes the whole 200 ms.
    #[test]
    fn a_wait_longer_than_one_poll_lasts_until_its_deadline() {
        use std::io::Write;
        use std::os::fd::AsRawFd;
        use std::os::unix::net::UnixStream;
        let (mut a, _b) = UnixStream::pair().unwrap();
        a.set_nonblocking(true).unwrap();
        let chunk = vec![0u8; 64 << 10];
        while a.write(&chunk).is_ok() {}
        let want = std::time::Duration::from_millis(200);
        let began = std::time::Instant::now();
        assert!(!wait_writable_polling(a.as_raw_fd(), want, 20).unwrap());
        let took = began.elapsed();
        assert!(took >= want, "ended early: {took:?}");
    }

    /// Issue #830: the probe behind `LocalStream::set_read_timeout_or_closed` tells a connection shut in both directions apart from
    /// one that is open, with or without bytes to read.
    #[test]
    fn a_hang_up_is_seen_only_once_the_connection_is_shut() {
        use std::io::Write;
        use std::os::fd::AsRawFd;
        use std::os::unix::net::UnixStream;
        // A sibling test's forked child holds a copy of every descriptor open at the fork until it execs, so a peer this test closed can
        // still look open for an instant: what a closed peer shows is waited for (two seconds), never asserted at once.
        let eventually = |fd: i32, what: &str| {
            let limit = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while !hung_up(fd).unwrap() {
                assert!(std::time::Instant::now() < limit, "{what}");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        let (a, mut b) = UnixStream::pair().unwrap();
        assert!(!hung_up(a.as_raw_fd()).unwrap(), "open and idle");
        b.write_all(b"buffered").unwrap();
        assert!(!hung_up(a.as_raw_fd()).unwrap(), "open with bytes to read");
        drop(b);
        eventually(a.as_raw_fd(), "the peer closed, bytes still to read");
        let (c, d) = UnixStream::pair().unwrap();
        drop(d);
        eventually(c.as_raw_fd(), "the peer closed");
        let (e, _f) = UnixStream::pair().unwrap();
        e.shutdown(std::net::Shutdown::Write).unwrap();
        assert!(
            !hung_up(e.as_raw_fd()).unwrap(),
            "only this end's writing shut"
        );
        // A fresh pair: macOS refuses a second shutdown of a half-shut socket (`ENOTCONN`).
        let (g, _h) = UnixStream::pair().unwrap();
        g.shutdown(std::net::Shutdown::Both).unwrap();
        assert!(hung_up(g.as_raw_fd()).unwrap(), "this end shut both ways");
    }

    /// Why `a_hang_up_is_seen_only_once_the_connection_is_shut` waits: a peer another process still holds open (a forked child, until it
    /// execs) is not a hang-up, and is one the moment that process lets go. Held here on purpose by a child that keeps the socket as its
    /// standard input for a moment.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_peer_another_process_still_holds_is_no_hang_up_until_it_lets_go() {
        use std::os::fd::AsRawFd;
        use std::os::unix::net::UnixStream;
        let (c, d) = UnixStream::pair().unwrap();
        let mut holder = std::process::Command::new("sleep")
            .arg("0.4")
            .stdin(std::process::Stdio::from(std::os::fd::OwnedFd::from(d)))
            .spawn()
            .unwrap();
        // This end's copy is closed (the `Stdio` took it); the child's is not.
        assert!(!hung_up(c.as_raw_fd()).unwrap(), "held open by the child");
        holder.wait().unwrap();
        assert!(hung_up(c.as_raw_fd()).unwrap(), "the child let go");
    }

    #[test]
    fn the_buffer_drops_the_oldest_first() {
        let mut b = HeldBuffer::with_capacity(8);
        b.push(b"abcd");
        b.push(b"efgh");
        assert!(!b.dropped());
        assert_eq!(b.clone().into_vec(), b"abcdefgh");
        b.push(b"ij");
        assert!(b.dropped());
        assert_eq!(b.clone().into_vec(), b"cdefghij");
        // A write bigger than the bound keeps its own tail.
        b.push(b"0123456789AB");
        assert_eq!(b.into_vec(), b"456789AB");
    }

    #[test]
    fn the_buffer_is_one_megabyte() {
        let mut b = HeldBuffer::default();
        b.push(&vec![7u8; HELD_BUFFER]);
        assert!(!b.dropped());
        b.push(b"x");
        assert!(b.dropped());
        assert_eq!(b.len(), HELD_BUFFER);
    }

    #[test]
    fn a_descriptor_travels_with_its_bytes_and_no_other_message_gets_it() {
        use std::os::unix::net::UnixStream;
        let (a, b) = UnixStream::pair().unwrap();
        let file = tempfile_like();
        // Two messages in a row: only the first carries a descriptor.
        assert_eq!(
            send_with_fd(a.as_raw_fd(), b"one!", Some(file.as_raw_fd())).unwrap(),
            4
        );
        assert_eq!(send_with_fd(a.as_raw_fd(), b"two!", None).unwrap(), 4);
        let mut buf = [0u8; 4];
        let (n, fd) = recv_with_fd(b.as_raw_fd(), &mut buf).unwrap();
        assert_eq!((n, &buf), (4, b"one!"));
        let fd = fd.expect("the descriptor");
        let (n, none) = recv_with_fd(b.as_raw_fd(), &mut buf).unwrap();
        assert_eq!((n, &buf), (4, b"two!"));
        assert!(none.is_none());
        // It is the same open file: what the sender wrote through its end is read through the copy.
        let mut copy = File::from(fd);
        let mut text = String::new();
        io::Seek::seek(&mut copy, io::SeekFrom::Start(0)).unwrap();
        copy.read_to_string(&mut text).unwrap();
        assert_eq!(text, "shared");
    }

    /// A pipe whose read end is returned with one marker byte waiting in it; the write end is returned too.
    fn marked_pipe(mark: u8) -> (OwnedFd, OwnedFd) {
        // Close-on-exec: another test's program must not keep an end for as long as it runs.
        let (r, w) = io::pipe().unwrap();
        let (r, w) = (OwnedFd::from(r), OwnedFd::from(w));
        // SAFETY: one byte from a live buffer into the pipe's write end.
        assert_eq!(
            unsafe { libc::write(w.as_raw_fd(), [mark].as_ptr().cast(), 1) },
            1
        );
        (r, w)
    }

    fn read_mark(fd: &OwnedFd) -> u8 {
        let mut b = [0u8; 1];
        // SAFETY: one byte into a live buffer.
        assert_eq!(
            unsafe { libc::read(fd.as_raw_fd(), b.as_mut_ptr().cast(), 1) },
            1
        );
        b[0]
    }

    fn close_on_exec(fd: &OwnedFd) -> bool {
        // SAFETY: F_GETFD on a live descriptor.
        let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFD) };
        flags >= 0 && flags & libc::FD_CLOEXEC != 0
    }

    /// Whether every read end of the pipe whose write end is `w` is closed: a write then fails with `EPIPE` (Rust ignores `SIGPIPE`).
    /// Looked at again for a while: a program another test of this process starts holds a copy between its fork and its exec.
    fn readers_gone(w: &OwnedFd) -> bool {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            // SAFETY: one byte from a live buffer.
            let r = unsafe { libc::write(w.as_raw_fd(), [0u8].as_ptr().cast(), 1) };
            if r < 0 {
                return io::Error::last_os_error().raw_os_error() == Some(libc::EPIPE);
            }
            if std::time::Instant::now() >= until {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// ADR-0160 Amendment A: up to MAX_BESIDE descriptors go with one message, come back in the order sent and close-on-exec; more is
    /// refused before anything is sent; and the one-descriptor receive keeps the first and closes the others.
    #[test]
    fn several_descriptors_travel_in_order_and_the_single_receive_closes_the_rest() {
        use std::os::unix::net::UnixStream;
        let (a, b) = UnixStream::pair().unwrap();
        for count in [3usize, crate::MAX_BESIDE] {
            let pipes: Vec<(OwnedFd, OwnedFd)> =
                (0..count).map(|i| marked_pipe(b'a' + i as u8)).collect();
            let raw: Vec<RawFd> = pipes.iter().map(|(r, _)| r.as_raw_fd()).collect();
            assert_eq!(send_with_fds(a.as_raw_fd(), b"many", &raw).unwrap(), 4);
            let mut buf = [0u8; 4];
            let (n, got) = recv_with_fds(b.as_raw_fd(), &mut buf).unwrap();
            assert_eq!((n, &buf), (4, b"many"));
            assert_eq!(got.len(), count);
            for (i, fd) in got.iter().enumerate() {
                assert!(close_on_exec(fd), "descriptor {i} is not close-on-exec");
                assert_eq!(read_mark(fd), b'a' + i as u8, "descriptor {i} out of order");
            }
        }
        // One more than MAX_BESIDE is refused, and nothing went.
        let pipes: Vec<(OwnedFd, OwnedFd)> =
            (0..=crate::MAX_BESIDE).map(|_| marked_pipe(b'x')).collect();
        let raw: Vec<RawFd> = pipes.iter().map(|(r, _)| r.as_raw_fd()).collect();
        let err = send_with_fds(a.as_raw_fd(), b"six!", &raw).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        b.set_nonblocking(true).unwrap();
        let mut buf = [0u8; 4];
        assert_eq!(
            recv_with_fds(b.as_raw_fd(), &mut buf).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        b.set_nonblocking(false).unwrap();
        // Two sent, the single receive keeps the first: the second's only copy here is closed.
        let (r1, _w1) = marked_pipe(b'1');
        let (r2, w2) = marked_pipe(b'2');
        assert_eq!(
            send_with_fds(a.as_raw_fd(), b"two!", &[r1.as_raw_fd(), r2.as_raw_fd()]).unwrap(),
            4
        );
        drop((r1, r2));
        let (n, first) = recv_with_fd(b.as_raw_fd(), &mut buf).unwrap();
        assert_eq!(n, 4);
        assert_eq!(read_mark(&first.expect("the first")), b'1');
        assert!(readers_gone(&w2), "the second descriptor was kept open");
    }

    fn tempfile_like() -> File {
        // A memfd-free stand-in that works on every Unix: an unlinked file in the temp folder.
        let path = std::env::temp_dir().join(format!(
            "agora-fd-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let mut f = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        std::fs::remove_file(&path).unwrap();
        io::Write::write_all(&mut f, b"shared").unwrap();
        f
    }

    #[test]
    fn the_peer_is_this_process() {
        use std::os::unix::net::UnixStream;
        let (a, _b) = UnixStream::pair().unwrap();
        let p = peer_of(a.as_raw_fd()).unwrap();
        assert_eq!(p.pid, std::process::id());
        assert!(p.same_user);
    }

    #[test]
    fn a_watch_sees_a_process_end_and_refuses_a_wrong_start_time() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let started = crate::process_start_time(child.id()).unwrap();
        assert!(ProcessWatch::open(child.id(), started + 1).is_err());
        let w = ProcessWatch::open(child.id(), started).unwrap();
        assert!(!w.ended());
        child.kill().unwrap();
        assert!(w.wait(Duration::from_secs(5)));
        let _ = child.wait();
        assert!(w.ended());
        assert!(ProcessWatch::open(child.id(), started).is_err());
    }

    #[test]
    fn process_watch_wait_does_not_panic_on_duration_max() {
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg("sleep 0.05")
            .spawn()
            .unwrap();
        let started = crate::process_start_time(child.id()).unwrap();
        let w = ProcessWatch::open(child.id(), started).unwrap();
        assert!(w.wait(Duration::MAX));
        let _ = child.wait();
    }

    #[test]
    fn an_agent_the_holder_starts_sees_no_descriptor_it_was_handed() {
        // Two descriptors that are not close-on-exec: what a starter's pipes look like to a process it started.
        let mut ends = [0 as libc::c_int; 2];
        // SAFETY: a valid out array of two descriptors.
        assert_eq!(unsafe { libc::pipe(ends.as_mut_ptr()) }, 0);
        let script = format!(
            "for f in {} {}; do if [ -e /dev/fd/$f ]; then echo OPEN$f; fi; done; echo DONE; sleep 30",
            ends[0], ends[1]
        );
        let cfg = PtyConfig {
            argv: vec!["sh".into(), "-c".into(), script],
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
        };
        let t = HeldTerminal::start(&cfg).unwrap();
        let r = t.start_reader().unwrap();
        // An `OPEN` line comes before `DONE`, so it is read with it or fails the first check below.
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while r.buffered() < "DONE".len() && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        let text = String::from_utf8_lossy(&r.end().buffer.into_vec()).into_owned();
        assert!(text.contains("DONE"), "the script did not run: {text:?}");
        assert!(
            !text.contains("OPEN"),
            "the agent was handed a descriptor: {text:?}"
        );
        t.signal(HeldSignal::Kill).unwrap();
    }

    #[test]
    fn a_reader_buffers_and_what_it_ends_with_is_all_it_read() {
        let cfg = PtyConfig {
            argv: vec!["sh".into(), "-c".into(), "printf one; sleep 30".into()],
            cwd: None,
            env: Vec::new(),
            cols: 80,
            rows: 24,
            limits: crate::ProcessLimits::default(),
            sandbox: None,
            identity: None,
            env_remove: Vec::new(),
            pass: None,
            spawned: None,
        };
        let t = HeldTerminal::start(&cfg).unwrap();
        let r = t.start_reader().unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while r.buffered() < 3 && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        let c = r.end();
        assert_eq!(c.buffer.into_vec(), b"one");
        assert!(!c.ended);
        t.signal(HeldSignal::Kill).unwrap();
    }

    /// A holder-side stand-in for a node's [`HeldControl`]: it answers nothing about the agent's end and refuses every signal (so a test sees one that should not have been sent).
    struct Quiet;

    impl HeldControl for Quiet {
        fn signal(&self, _: HeldSignal) -> io::Result<()> {
            Err(io::Error::other("asked to signal"))
        }
        fn exit_status(&self) -> io::Result<Option<ExitStatus>> {
            Ok(None)
        }
    }

    fn sh_config(script: &str) -> PtyConfig {
        PtyConfig {
            argv: vec!["sh".into(), "-c".into(), script.into()],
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

    #[cfg(target_os = "linux")]
    #[test]
    fn held_terminal_ends_jobs_only_for_an_agent() {
        use std::time::Instant;

        struct Job(crate::ProcessIdentity);
        impl Drop for Job {
            fn drop(&mut self) {
                let _ = crate::kill_process_if_same(&self.0);
            }
        }

        for (agent, force) in [(true, false), (true, true), (false, true)] {
            let path = std::env::temp_dir().join(format!(
                "agora-held-terminal-jobs-{}-{agent}-{force}",
                std::process::id()
            ));
            // The first two jobs are in distinct process groups in the terminal's session. A real setsid escapes that
            // session and is a negative control. Turn job control off for its launch so setsid can use the reported pid.
            let mut cfg = sh_config(
                "set -m; sleep 60 </dev/null >/dev/null 2>&1 & first=$!; \
                 nohup sleep 60 </dev/null >/dev/null 2>&1 & second=$!; disown \"$second\"; \
                 set +m; setsid sleep 60 </dev/null >/dev/null 2>&1 & detached=$!; \
                 printf '%s %s %s\n' \"$first\" \"$second\" \"$detached\" > \"$1\"; read -r done; exit 7",
            );
            cfg.argv[0] = "/bin/bash".into();
            cfg.argv
                .extend(["bash".into(), path.to_str().unwrap().into()]);
            let mut term = if agent {
                HeldTerminal::start_agent(&cfg)
            } else {
                HeldTerminal::start(&cfg)
            }
            .unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            let jobs: Vec<_> = loop {
                let jobs: Vec<_> = std::fs::read_to_string(&path)
                    .unwrap_or_default()
                    .split_whitespace()
                    .filter_map(|s| crate::process_identity(s.parse().ok()?).ok())
                    .filter(|id| id.name == "sleep")
                    .collect();
                if jobs.len() == 3 {
                    break jobs.into_iter().map(Job).collect();
                }
                assert!(Instant::now() < deadline, "the terminal jobs did not start");
                std::thread::sleep(Duration::from_millis(10));
            };
            std::fs::remove_file(path).unwrap();
            for job in &jobs[..2] {
                // SAFETY: getsid takes an integer pid.
                assert_eq!(
                    unsafe { libc::getsid(job.0.pid as libc::pid_t) },
                    term.pid() as libc::pid_t
                );
                assert_ne!(job.0.group, term.pid());
            }
            let detached = jobs[2].0.pid as libc::pid_t;
            // SAFETY: getsid takes an integer pid.
            assert_eq!(unsafe { libc::getsid(detached) }, detached);

            let deadline = Instant::now() + Duration::from_secs(5);
            if force {
                term.kill_and_reap();
                assert_eq!(
                    term.try_wait().unwrap().unwrap().signal,
                    Some(libc::SIGKILL)
                );
            } else {
                io::Write::write_all(&mut term.master, b"done\n").unwrap();
                loop {
                    if let Some(status) = term.try_wait().unwrap() {
                        assert_eq!(status.code, Some(7));
                        break;
                    }
                    assert!(Instant::now() < deadline, "the agent terminal did not exit");
                    std::thread::sleep(Duration::from_millis(10));
                }
            }

            for job in &jobs[..2] {
                let pid = job.0.pid as libc::pid_t;
                if agent {
                    while !ended(pid) {
                        assert!(Instant::now() < deadline, "terminal job {pid} survived");
                        std::thread::sleep(Duration::from_millis(10));
                    }
                } else {
                    assert!(!ended(pid), "the person's shell job {pid} was killed");
                }
            }
            assert!(!ended(detached), "the detached session was killed");
        }
    }

    /// A held terminal as the node reads and writes it: its output arrives, its input reaches the program, and the end of the terminal
    /// closes the output channel.
    #[test]
    fn a_held_terminal_reads_and_writes_like_one_the_node_started() {
        let t = HeldTerminal::start(&sh_config("echo first; read x; echo got-$x")).unwrap();
        let mut pty = held_pty(t.handle().unwrap(), t.pid(), Arc::new(Quiet)).unwrap();
        let mut seen = Vec::new();
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while !String::from_utf8_lossy(&seen).contains("first") {
            assert!(std::time::Instant::now() < end, "{seen:?}");
            if let Ok(c) = pty.output().recv_timeout(Duration::from_millis(50)) {
                seen.extend(c);
            }
        }
        pty.write_input(b"abc\n").unwrap();
        while !String::from_utf8_lossy(&seen).contains("got-abc") {
            assert!(
                std::time::Instant::now() < end,
                "{:?}",
                String::from_utf8_lossy(&seen)
            );
            if let Ok(c) = pty.output().recv_timeout(Duration::from_millis(50)) {
                seen.extend(c);
            }
        }
        // The program ended: the channel closes.
        while pty.output().recv_timeout(Duration::from_millis(50))
            != Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        {
            assert!(std::time::Instant::now() < end);
        }
    }

    /// The t-814 follow-up, held mode: a write blocked on a held terminal whose program never reads ends when the program does (the
    /// node's reader sees the end), though the holder still has its own copy of the master.
    #[test]
    fn a_write_blocked_on_a_held_terminal_ends_when_its_program_ends() {
        let mut line = vec![b'x'; 99];
        line.push(b'\n');
        let lines = line.repeat(2700);
        let mut t = HeldTerminal::start(&sh_config("exec sleep 600")).unwrap();
        let pty = held_pty(t.handle().unwrap(), t.pid(), Arc::new(Quiet)).unwrap();
        let control = pty.control().unwrap();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = done_tx.send(control.write_input(&lines));
        });
        assert!(
            done_rx.recv_timeout(Duration::from_millis(500)).is_err(),
            "the write is blocked while the program does not read"
        );
        // SAFETY: a plain kill of this test's own child's group.
        unsafe { libc::kill(-(t.pid() as libc::pid_t), libc::SIGKILL) };
        // The output is taken as the node's terminal actor takes it, until the terminal's end closes it.
        let end = std::time::Instant::now() + Duration::from_secs(5);
        let mut closed = false;
        while std::time::Instant::now() < end {
            if let Err(std::sync::mpsc::RecvTimeoutError::Disconnected) =
                pty.output().recv_timeout(Duration::from_millis(50))
            {
                closed = true;
                break;
            }
        }
        assert!(closed, "the held terminal's output ended");
        let result = done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the blocked write ended with its program");
        assert!(result.is_err(), "{result:?}");
        let _ = t.try_wait();
        drop(pty);
    }

    /// Letting go of a held terminal ends its read and closes the node's copy of the master (a copy that kept reading would take output
    /// A pipe agent that is stopped (`SIGSTOP`) has not ended: the holder neither reports an end nor ends its group (review of #1108).
    #[test]
    fn a_stopped_pipe_agent_is_not_taken_for_ended() {
        let mut p = HeldProcess::start(
            &["sleep".to_string(), "30".to_string()],
            None,
            &[(
                "PATH".to_string(),
                std::env::var("PATH").unwrap_or_default(),
            )],
        )
        .unwrap();
        let pid = p.pid() as libc::pid_t;
        // SAFETY: plain system calls on a child of this test.
        unsafe { libc::kill(pid, libc::SIGSTOP) };
        let end = std::time::Instant::now() + Duration::from_millis(500);
        while std::time::Instant::now() < end {
            assert!(
                p.try_wait().unwrap().is_none(),
                "a stopped agent was taken for ended"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        // SAFETY: as above.
        assert_eq!(
            unsafe { libc::kill(pid, libc::SIGCONT) },
            0,
            "the stopped agent was ended"
        );
        p.kill_and_reap();
    }

    /// meant for the next node), and ends nothing: the agent runs on and its terminal can be read again.
    #[test]
    fn letting_go_of_a_held_terminal_ends_the_read_and_not_the_agent() {
        let mut t =
            HeldTerminal::start(&sh_config("while :; do echo tick; sleep 0.05; done")).unwrap();
        let pty = held_pty(t.handle().unwrap(), t.pid(), Arc::new(Quiet)).unwrap();
        let ctl = pty.control().unwrap();
        ctl.detach();
        // A kill after the node let go is nothing.
        ctl.kill().unwrap();
        drop(pty);
        assert!(t.try_wait().unwrap().is_none(), "the agent ended");
        // A new reader gets the output: nothing of it was taken by the one that let go (it is no longer reading).
        let mut again = held_pty(t.handle().unwrap(), t.pid(), Arc::new(Quiet)).unwrap();
        let c = again.output().recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(String::from_utf8_lossy(&c).contains("tick"));
        let _ = again.kill();
        t.signal(HeldSignal::Kill).unwrap();
    }

    /// ADR-0022: reading a terminal the node took over costs what reading one it started costs. Run with
    /// `cargo test -p agora-platform --release held_terminal_throughput -- --ignored --nocapture`; the numbers are in the PR.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn held_terminal_throughput_matches_a_terminal_the_node_started() {
        const MIB: usize = 64;
        let script = format!("head -c {} /dev/zero | tr '\\0' x", MIB << 20);
        let drain = |pty: &mut dyn crate::Pty| -> (usize, Duration) {
            let began = std::time::Instant::now();
            let mut n = 0;
            while let Ok(c) = pty.output().recv_timeout(Duration::from_secs(20)) {
                n += c.len();
            }
            (n, began.elapsed())
        };
        let mut rows = Vec::new();
        for round in 0..5 {
            let mut own = crate::spawn(&sh_config(&script)).unwrap();
            let (n_own, t_own) = drain(own.as_mut());
            let t = HeldTerminal::start(&sh_config(&script)).unwrap();
            let mut held = held_pty(t.handle().unwrap(), t.pid(), Arc::new(Quiet)).unwrap();
            let (n_held, t_held) = drain(held.as_mut());
            let mib = |n: usize, d: Duration| n as f64 / (1 << 20) as f64 / d.as_secs_f64();
            println!(
                "round {round}: node-started {n_own} bytes {:.0} MiB/s; held {n_held} bytes {:.0} MiB/s",
                mib(n_own, t_own),
                mib(n_held, t_held)
            );
            rows.push((mib(n_own, t_own), mib(n_held, t_held)));
        }
        let mean = |f: fn(&(f64, f64)) -> f64| rows.iter().map(f).sum::<f64>() / rows.len() as f64;
        println!(
            "mean: node-started {:.0} MiB/s, held {:.0} MiB/s",
            mean(|r| r.0),
            mean(|r| r.1)
        );
    }
}

// ----- a program on pipes (ADR-0093) -----

/// A program the holder runs on a pair of pipes instead of a terminal (a structured agent: an adapter or an ACP bridge): its input,
/// its output, its child (so its exit status) and nothing else. It leads a session and so a process group of its own, like a terminal
/// agent. Its stderr is the holder's own (the holder's log). The holder is the child's parent.
#[derive(Debug)]
pub struct HeldProcess {
    child: Child,
    io: Option<(std::process::ChildStdin, std::process::ChildStdout)>,
    exit: Option<ExitStatus>,
}

impl HeldProcess {
    /// Starts `argv` with exactly `env` (the holder's own environment is a stale snapshot of whoever started it and is never passed
    /// on), in `cwd` when given. Every descriptor the holder was handed beyond 0, 1 and 2 is closed on exec.
    pub fn start(
        argv: &[String],
        cwd: Option<&std::path::Path>,
        env: &[(String, String)],
    ) -> io::Result<Self> {
        Self::start_with(argv, cwd, env, None)
    }

    /// [`Self::start`] whose program reads `pass` from the one descriptor from 3 it keeps (ADR-0162 (b), as
    /// [`crate::PipedStart::pass`]): taken first, so the holder's copy closes when this returns.
    pub fn start_with(
        argv: &[String],
        cwd: Option<&std::path::Path>,
        env: &[(String, String)],
        pass: Option<&crate::PassedFd>,
    ) -> io::Result<Self> {
        let passed = pass.map(crate::PassedFd::take).transpose()?;
        let pass_fd = passed.as_ref().map(std::os::fd::AsRawFd::as_raw_fd);
        let Some((program, args)) = argv.split_first() else {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "argv is empty"));
        };
        let mut cmd = std::process::Command::new(program);
        cmd.args(args);
        if let Some(cwd) = cwd {
            cmd.current_dir(cwd);
        }
        cmd.env_clear();
        cmd.envs(env.iter().map(|(k, v)| (k, v)));
        if let (Some(p), Some(fd)) = (pass, pass_fd) {
            cmd.env(p.env(), fd.to_string());
        }
        cmd.stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::inherit());
        // SAFETY: runs between fork and exec and only calls async-signal-safe functions (the descriptor marking, fcntl, setsid).
        unsafe {
            std::os::unix::process::CommandExt::pre_exec(&mut cmd, move || {
                crate::unix::cloexec_from(3);
                if let Some(fd) = pass_fd {
                    crate::unix::keep_passed(fd)?;
                }
                cvt(libc::setsid())?;
                crate::unix::give_files_back();
                Ok(())
            });
        }
        let child = cmd.spawn();
        drop(passed);
        let mut child = child?;
        let io = child.stdin.take().zip(child.stdout.take());
        let Some(io) = io else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("pipes missing"));
        };
        Ok(Self {
            child,
            io: Some(io),
            exit: None,
        })
    }

    /// ADR-0160 Amendment A (t-6584 step 2): a pipe agent the holder started through the confining step, which the node checked:
    /// `child` is the step's process, which became the agent, and the rest are the holder's ends of its pipes. What it writes on its
    /// stderr is copied to the holder's own, as for a pipe agent [`Self::start_with`] starts (there it inherits it).
    pub(crate) fn adopt(
        mut child: Child,
        stdin: OwnedFd,
        stdout: OwnedFd,
        stderr: OwnedFd,
    ) -> io::Result<Self> {
        let mut from = File::from(stderr);
        let copying = std::thread::Builder::new()
            .name("held-stderr".into())
            .spawn(move || {
                let _ = io::copy(&mut from, &mut io::stderr());
            });
        if let Err(e) = copying {
            // Never kept: ended and reaped here, so no process is left that nobody can find (agent-246's read of t-6584 step 2).
            crate::end_started_step(&mut child);
            return Err(e);
        }
        Ok(Self {
            child,
            io: Some((
                std::process::ChildStdin::from(stdin),
                std::process::ChildStdout::from(stdout),
            )),
            exit: None,
        })
    }

    /// The pipes, once: the agent's input and output.
    pub fn take_io(&mut self) -> Option<(std::process::ChildStdin, std::process::ChildStdout)> {
        self.io.take()
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Sends `signal` to the agent's process group. Nothing once the leader's end was collected ([`Self::try_wait`]).
    pub fn signal(&self, signal: HeldSignal) -> io::Result<()> {
        if self.exit.is_some() {
            return Ok(());
        }
        // SAFETY: signalling the group this child leads (setsid), whose leader is not reaped yet.
        cvt(unsafe { libc::killpg(self.child.id() as libc::pid_t, signal_number(signal)) })
            .map(|_| ())
    }

    /// The agent's exit status once it ended, kept from then on. **When the leader has ended, whatever else it left in its group (and,
    /// on Linux, in the rest of its session) is ended with it** (`SIGKILL`, at once, in this call): an adapter that ended or crashed must
    /// not leave processes the holder can no longer name, which would also hold its output open for good. They are signalled while the
    /// leader has ended but is **not yet collected** (`waitid` with `WNOWAIT`): until then its pid, which is also the number of its group
    /// and its session, cannot be given to any other process, so nothing outside the agent can be signalled. Only then is the leader
    /// collected, and the holder never signals it again afterwards ([`Self::signal`] does nothing once the end is collected).
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        if self.exit.is_none() {
            self.exit = try_wait_and_end_session(&mut self.child)?;
        }
        Ok(self.exit)
    }

    /// Signals the agent's group with `SIGKILL` and reaps its leader. While the leader is ended and still owns the
    /// session number, the holder ends the jobs it left there, including jobs in their own process groups (F2453).
    /// A leader that has yet to exit after five seconds is collected later ([`reap_killed`]). An exit
    /// collected before this call retains its status.
    pub fn kill_and_reap(&mut self) {
        if self.exit.is_none() {
            let _ = self.signal(HeldSignal::Kill);
            reap_killed(&mut self.child, true);
            // Ended by this call's SIGKILL (or at the same moment): recorded so, as before.
            self.exit = Some(ExitStatus {
                code: None,
                signal: Some(libc::SIGKILL),
            });
        }
    }
}

/// Ends the group and the rest of the session before collecting an ended leader, while its PID still names that session.
fn try_wait_and_end_session(child: &mut Child) -> io::Result<Option<ExitStatus>> {
    let pid = child.id() as libc::pid_t;
    match child_state(pid)? {
        // An exit after a live observation is handled on the next poll. Polling Child now could reap it before cleanup.
        ChildState::Running => return Ok(None),
        ChildState::Ended => {
            // SAFETY: the ended leader has not been collected, so the group number is still its own.
            let _ = unsafe { libc::killpg(pid, libc::SIGKILL) };
            kill_rest_of_session(pid);
        }
        ChildState::Collected => {}
    }
    Ok(child.try_wait()?.map(status))
}

/// How long [`reap_killed`] waits itself.
const REAP_WAIT: Duration = Duration::from_secs(5);

/// Collects a child that was just sent `SIGKILL`, and with `end_session` ends the rest of its session first. F517804: one that has not
/// ended after [`REAP_WAIT`] (it runs as another user and the signal was refused, or it sits in a system call that does not end) is
/// collected the same way by a thread of its own, so it never holds up the holder, whose one thread serves every agent. `child` is not
/// used again after this.
fn reap_killed(child: &mut Child, end_session: bool) {
    let Ok(pid) = libc::pid_t::try_from(child.id()) else {
        return;
    };
    // `Some`: nothing is left to wait for; `true` when the child has ended and is still to be collected.
    let look = move || match child_state(pid) {
        Ok(ChildState::Running) => None,
        Ok(ChildState::Ended) => {
            if end_session {
                // SAFETY: the ended leader has not been collected, so the group number is still its own.
                let _ = unsafe { libc::killpg(pid, libc::SIGKILL) };
                kill_rest_of_session(pid);
            }
            Some(true)
        }
        // Collected already, or it cannot be asked for (an interrupted call is asked again there): nothing of it may be signalled, and a
        // wait for it could have no end.
        Ok(ChildState::Collected) | Err(_) => Some(false),
    };
    let began = std::time::Instant::now();
    while began.elapsed() < REAP_WAIT {
        if let Some(ended) = look() {
            if ended {
                let _ = child.wait();
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // Operational log, not UI text: it is counted as ended from here on, so this is the one place that says it is not.
    eprintln!(
        "agora-platform: process {pid} has not ended {} s after SIGKILL and is left behind",
        REAP_WAIT.as_secs()
    );
    // With no thread it stays a zombie until this process ends.
    let _ = std::thread::Builder::new()
        .name("agora-held-reap".into())
        .spawn(move || {
            let ended = loop {
                match look() {
                    Some(ended) => break ended,
                    None => std::thread::sleep(Duration::from_millis(500)),
                }
            };
            if ended {
                // SAFETY: a child of this process that has ended and that nothing else collects; no status is wanted.
                unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) };
            }
        });
}

/// `siginfo_t.si_code` of a child that ended: exited, killed by a signal, killed with a core dump (the same values on Linux and macOS,
/// which the `libc` crate names on Linux only).
const CLD_EXITED: libc::c_int = 1;
const CLD_KILLED: libc::c_int = 2;
const CLD_DUMPED: libc::c_int = 3;

/// What one `waitid` (`WEXITED | WNOHANG | WNOWAIT`) says of a child without collecting it.
/// An ended child stays a zombie, so its pid and the group and session it led remain its own until it is collected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChildState {
    /// It has not ended (or was only stopped).
    Running,
    /// It has ended and is not collected: its pid, group and session are still its own.
    Ended,
    /// It was collected already (`ECHILD`), or its number is not a pid: nothing of it may be signalled.
    Collected,
}

pub(crate) fn child_state(pid: libc::pid_t) -> io::Result<ChildState> {
    let Ok(id) = libc::id_t::try_from(pid) else {
        return Ok(ChildState::Collected);
    };
    loop {
        // SAFETY: an all-zero siginfo_t is a valid out-buffer.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: a valid out-pointer; WNOWAIT leaves the child to be collected by `Child::try_wait`.
        let r = unsafe {
            libc::waitid(
                libc::P_PID,
                id,
                &mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            )
        };
        if r == 0 {
            // SAFETY: filled in by a successful waitid; zero when the child has not ended (WNOHANG).
            let pid = unsafe { info.si_pid() };
            // Only an end counts: a child that was stopped (`SIGSTOP`, a debugger) is never taken for ended, whatever a system's
            // `waitid` reports (with only `WEXITED` neither Linux nor macOS reports another state: a defence, which costs nothing).
            return Ok(
                if pid != 0 && [CLD_EXITED, CLD_KILLED, CLD_DUMPED].contains(&info.si_code) {
                    ChildState::Ended
                } else {
                    ChildState::Running
                },
            );
        }
        let e = io::Error::last_os_error();
        match e.raw_os_error() {
            Some(libc::EINTR) => continue,
            // Already collected (only `Child::try_wait` below does that): there is nothing left to signal safely.
            Some(libc::ECHILD) => return Ok(ChildState::Collected),
            _ => return Err(e),
        }
    }
}

/// t-582: whether the child `pid` of this process was already collected (`waitid` answers `ECHILD`), so its number may belong to
/// another process by now and must not be signalled. A child that runs, or has ended and is not collected yet, is not.
pub(crate) fn collected(pid: libc::pid_t) -> bool {
    let Ok(id) = libc::id_t::try_from(pid) else {
        return true;
    };
    loop {
        // SAFETY: an all-zero siginfo_t is a valid out-buffer.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: a valid out-pointer; WNOWAIT collects nothing.
        let r = unsafe {
            libc::waitid(
                libc::P_PID,
                id,
                &mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            )
        };
        if r == 0 {
            return false;
        }
        match io::Error::last_os_error().raw_os_error() {
            Some(libc::EINTR) => continue,
            Some(libc::ECHILD) => return true,
            _ => return false,
        }
    }
}

/// Sends `SIGKILL` to every process still in the agent's session. Its leader has exited and remains uncollected,
/// so its PID still names that session. The walk reaches other process groups within the session, including jobs
/// that would otherwise keep the agent's output open. It runs on Linux using `/proc` and on macOS using `libproc`. A process that created a different session with `setsid` stays outside the walk.
///
///
/// Linux: each process is named by a pidfd before its session is read (`pidfd_open`), and the signal goes through that pidfd
/// (`pidfd_send_signal`): a member that ends between the read and the signal, its pid at once given to another process, is never
/// mistaken for that process (the signal finds the pidfd's process gone, `ESRCH`, and the pid is read again, as it may now hold another
/// member). Where a pidfd cannot be had (`ENOSYS` before Linux 5.3, `EPERM`, or any other error) the pid is read and signalled as before,
/// with that microsecond window: the kill is never skipped.
///
/// The list of processes is read before the first signal goes out, so a child that a member starts in between is not in it. Linux
/// therefore looks again until a look finds no running member that it can end ([`SESSION_LOOKS`]).
fn kill_rest_of_session(sid: libc::pid_t) {
    #[cfg(target_os = "linux")]
    kill_rest_of_session_with(sid, true);
    #[cfg(target_os = "macos")]
    crate::procinfo::kill_session_members(sid);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let _ = sid;
}

/// How often a session is looked through for members still running, [`SESSION_LOOK_PAUSE`] apart. A member that was signalled starts
/// nothing more, so each look leaves only what was started during it; one or two are the rule.
#[cfg(target_os = "linux")]
const SESSION_LOOKS: usize = 8;
#[cfg(target_os = "linux")]
const SESSION_LOOK_PAUSE: Duration = Duration::from_millis(1);

/// [`kill_rest_of_session`] on Linux; `pidfds` false takes the old path for every process (the fallback, also what a test runs).
#[cfg(target_os = "linux")]
fn kill_rest_of_session_with(sid: libc::pid_t, pidfds: bool) {
    let more = end_session_members(sid, |pid| {
        if pidfds {
            kill_if_in_session(pid, sid)
        } else {
            kill_by_number_if_in_session(pid, sid)
        }
    });
    if more {
        eprintln!("agora-platform: a session still had members after {SESSION_LOOKS} looks, one may be left");
    }
}

/// Looks through session `sid` and hands each listed pid to `kill`, which says whether the signal was let through; again while a look
/// met a running member that let it through. One that refuses it (what `sudo` started) stays whatever is done, so it alone is no reason
/// for another look. Whether even the last look signalled one that no earlier look had: a member that lives shorter than a look and
/// leaves its successor behind (t-19521). One that takes its time to go after the signal (57 ms at 600 MB) is no such member.
#[cfg(target_os = "linux")]
fn end_session_members(sid: libc::pid_t, mut kill: impl FnMut(libc::pid_t) -> bool) -> bool {
    let (mut met, mut new) = (Vec::new(), false);
    for look in 0..SESSION_LOOKS {
        if look > 0 {
            std::thread::sleep(SESSION_LOOK_PAUSE);
        }
        let Ok(dir) = std::fs::read_dir("/proc") else {
            return false;
        };
        let mut again = false;
        new = false;
        for entry in dir.flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|n| n.parse::<libc::pid_t>().ok())
            else {
                continue;
            };
            // SAFETY: a plain system call with an integer argument; a process that is gone is `ESRCH` (-1, never `sid`).
            let running = unsafe { libc::getsid(pid) } == sid && !ended_uncollected(pid);
            let let_through = kill(pid);
            if running && let_through {
                again = true;
                new |= !met.contains(&pid);
                met.push(pid);
            }
        }
        if !again {
            return false;
        }
    }
    new
}

/// Whether `pid` has ended: gone, or waiting only to be collected (as the session's leader is during [`kill_rest_of_session`]).
#[cfg(target_os = "linux")]
fn ended_uncollected(pid: libc::pid_t) -> bool {
    match std::fs::read(format!("/proc/{pid}/stat")) {
        // The state follows the command's closing parenthesis; the command itself may hold any byte.
        Ok(stat) => stat
            .iter()
            .rposition(|&b| b == b')')
            .and_then(|at| stat.get(at + 2))
            .is_some_and(|state| matches!(state, b'Z' | b'X')),
        Err(_) => true,
    }
}

/// How often one pid is read again when the process its pidfd named ended between the session's read and the signal (the pid may
/// then hold another member, or nothing). More than a few in a row would take a process ending and its pid being reused each time.
#[cfg(target_os = "linux")]
const SESSION_KILL_TRIES: usize = 4;

/// `SIGKILL` to the process `pid` names, through a pidfd, when it is in session `sid` (see [`kill_rest_of_session`]).
/// False only when the signal was refused.
#[cfg(target_os = "linux")]
fn kill_if_in_session(pid: libc::pid_t, sid: libc::pid_t) -> bool {
    for _ in 0..SESSION_KILL_TRIES {
        // SAFETY: pidfd_open takes a pid and flags and returns a new descriptor or -1.
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0u32) };
        if fd < 0 {
            match io::Error::last_os_error().raw_os_error() {
                // No process has this pid any more.
                Some(libc::ESRCH) => return true,
                // No pidfd for it (an older kernel, a refusal, no descriptor left): as before, never skipped.
                _ => return kill_by_number_if_in_session(pid, sid),
            }
        }
        // SAFETY: a descriptor pidfd_open just returned, owned from here on (closed when this pass ends).
        let fd = unsafe { OwnedFd::from_raw_fd(fd as libc::c_int) };
        // The pidfd names one process from here on. The session read now is that process's, or, if it ended meanwhile, the pid's next
        // owner's: then the signal below finds the pidfd's process gone and the pid is read again.
        // SAFETY: a plain system call with an integer argument; a process that is gone is `ESRCH` (-1, never `sid`).
        if unsafe { libc::getsid(pid) } != sid {
            return true;
        }
        // SAFETY: a live pidfd, a signal number, no siginfo, no flags.
        let r = unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                fd.as_raw_fd(),
                libc::SIGKILL,
                std::ptr::null::<libc::siginfo_t>(),
                0u32,
            )
        };
        if r == 0 {
            return true;
        }
        match io::Error::last_os_error().raw_os_error() {
            // The pidfd's process ended after the read: the pid may already be another member's, so it is read again.
            Some(libc::ESRCH) => continue,
            // The signal could not go through the pidfd (no `pidfd_send_signal`, a refusal): as before, never skipped.
            _ => return kill_by_number_if_in_session(pid, sid),
        }
    }
    true
}

/// The old path: `getsid(pid)`, then `kill(pid, SIGKILL)`. A member that ends between the two calls, its pid given at once to another
/// process, would have that process signalled; used only where a pidfd cannot be had. False only when the signal was refused.
#[cfg(target_os = "linux")]
fn kill_by_number_if_in_session(pid: libc::pid_t, sid: libc::pid_t) -> bool {
    // SAFETY: plain system calls with integer arguments; a process that is gone is `ESRCH`, which is no refusal.
    if unsafe { libc::getsid(pid) } != sid || unsafe { libc::kill(pid, libc::SIGKILL) } == 0 {
        return true;
    }
    io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

impl Drop for HeldProcess {
    fn drop(&mut self) {
        if self.exit.is_none() {
            self.kill_and_reap();
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
#[allow(clippy::expect_used)] // expect is allowed in tests
mod exit_watch_tests {
    use super::*;
    use std::process::{Child, Command};

    fn sleeper() -> (Child, ProcessWatch) {
        let child = Command::new("sleep").arg("60").spawn().expect("sleep");
        let started = crate::process_start_time(child.id()).expect("its start");
        let watch = ProcessWatch::open(child.id(), started).expect("a watch");
        (child, watch)
    }

    fn kqueue_of(w: &ProcessWatch) -> RawFd {
        w.kq.as_ref().expect("a kqueue").as_raw_fd()
    }

    /// t-19500: looking whether a process ended wakes nothing. The count is this whole test program's, so the quietest of a few tries tells.
    #[test]
    fn looking_for_an_end_wakes_nothing() {
        let (mut child, watch) = sleeper();
        let wakes = || {
            crate::macos::rusage(std::process::id())
                .expect("rusage")
                .ri_interrupt_wkups
        };
        let looks = 2_000;
        let added = (0..5)
            .map(|_| {
                let before = wakes();
                assert!((0..looks).all(|_| !watch.ended()), "it lives");
                wakes() - before
            })
            .min();
        let _ = child.kill();
        let _ = child.wait();
        assert!(added < Some(looks / 4), "{added:?} for {looks} looks");
    }

    /// t-19500: a killed process counts as ended before it is collected, by the kqueue itself, and after.
    #[test]
    fn a_killed_process_is_seen_before_and_after_it_is_collected() {
        let (mut child, watch) = sleeper();
        let (mut other, later) = sleeper();
        assert!(!exit_seen(kqueue_of(&watch)) && !watch.ended());
        assert!(!watch.wait(Duration::from_millis(30)));
        child.kill().expect("kill");
        let end = std::time::Instant::now() + Duration::from_secs(10);
        let mut seen = false;
        while !seen && std::time::Instant::now() < end {
            seen = exit_seen(kqueue_of(&watch));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(seen, "the kqueue says so, nobody has collected it");
        assert!(watch.ended(), "said once, it stays so");
        child.wait().expect("collect");
        assert!(watch.ended(), "and after it is collected");
        assert!(!later.ended(), "the other one lives");
        other.kill().expect("kill");
        other.wait().expect("collect");
        assert!(later.ended(), "first looked at after it was collected");
    }

    /// t-19500: what ended before it is watched is not found, and another event of the process than its end is not an end.
    #[test]
    fn only_an_end_of_a_running_process_is_one() {
        let (mut child, mut watch) = sleeper();
        let kq = register_exit(child.id()).expect("register").expect("one");
        // SAFETY: an all-zero kevent64_s is a valid value.
        let mut ev: libc::kevent64_s = unsafe { std::mem::zeroed() };
        ev.filter = libc::EVFILT_USER;
        ev.flags = libc::EV_ADD;
        ev.fflags = libc::NOTE_TRIGGER;
        let (none, flag) = (std::ptr::null_mut(), libc::KEVENT_FLAG_NONE);
        // SAFETY: a valid kqueue and one valid change.
        cvt(unsafe { libc::kevent64(kq.as_raw_fd(), &ev, 1, none, 0, flag, std::ptr::null()) })
            .expect("another event");
        watch.kq = Some(kq);
        let lived = (exit_seen(kqueue_of(&watch)), watch.ended());
        child.kill().expect("kill");
        child.wait().expect("collect");
        assert_eq!(lived, (false, false));
        let gone = ProcessWatch::open(watch.pid, watch.started);
        assert_eq!(gone.err().map(|e| e.kind()), Some(io::ErrorKind::NotFound));
    }

    /// t-19500: a look that fails is not an end: the start time decides, as where there is no kqueue.
    #[test]
    fn a_look_that_fails_is_not_an_end() {
        let (mut child, mut watch) = sleeper();
        // A kqueue set up by `kevent` refuses `kevent64`; a file is none at all.
        // SAFETY: plain system call; the descriptor is fresh.
        let old = unsafe { OwnedFd::from_raw_fd(cvt(libc::kqueue()).expect("kqueue")) };
        // SAFETY: an all-zero kevent is a valid value.
        let mut ev: libc::kevent = unsafe { std::mem::zeroed() };
        ev.ident = child.id() as libc::uintptr_t;
        ev.filter = libc::EVFILT_PROC;
        ev.flags = libc::EV_ADD;
        ev.fflags = libc::NOTE_EXIT;
        let none = std::ptr::null_mut();
        // SAFETY: a valid kqueue and one valid change.
        cvt(unsafe { libc::kevent(old.as_raw_fd(), &ev, 1, none, 0, std::ptr::null()) })
            .expect("register");
        let file = OwnedFd::from(File::open("/dev/null").expect("open"));
        let mut lived = Vec::new();
        for bad in [old, file] {
            watch.kq = Some(bad);
            lived.push((exit_seen(kqueue_of(&watch)), watch.ended()));
        }
        child.kill().expect("kill");
        child.wait().expect("collect");
        assert_eq!(lived, [(false, false); 2]);
        assert!(watch.ended(), "the start time says it");
    }
}
