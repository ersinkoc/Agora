//! The read end of a pipe whose bytes are taken only when some are already waiting, so a read of it never blocks (t-12371).
//!
//! An agent's stderr is read by a thread of its own while another thread wants everything written before some moment (an ACP turn's
//! answer). A thread blocked in `read` cannot say whether it is waiting for bytes or holds bytes it has not yet passed on, so no wait
//! makes the second thread sure. With [`QuietPipe`] every read is a [`QuietPipe::take`] made under the caller's own lock, and the
//! waiting thread waits on a [`PipeWatch`] (a duplicate of the same pipe, of its own) outside that lock: no byte is ever in flight
//! between the pipe and what the lock guards.
//!
//! - Unix: the read end is made non-blocking (`O_NONBLOCK`, on this process's end only: the writer's end is another open file
//!   description). A take reads until the pipe would block; `PipeWatch::wait` is `poll` for `POLLIN`, with no timeout, so it wakes
//!   nobody while nothing comes.
//! - Windows: a take asks `PeekNamedPipe` how many bytes wait and reads at most that many, which the pipe hands over at once.
//!   Windows has no `poll` for a pipe, so `PipeWatch::wait` peeks with a backoff from 5 ms to 250 ms while nothing comes: a watcher of
//!   an idle pipe wakes every 250 ms for as long as it waits, the price of having no `poll`. A caller that needs every byte up to a
//!   moment takes under its lock and never relies on the watcher being prompt.

use std::io::{self, Read};
#[cfg(windows)]
use std::time::Duration;

#[cfg(unix)]
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
#[cfg(windows)]
use std::os::windows::io::{AsHandle, AsRawHandle, OwnedHandle};

/// A pipe's read end this crate can watch: a file descriptor on Unix, a handle on Windows (`ChildStderr`, `std::io::PipeReader`).
#[cfg(unix)]
pub trait PipeEnd: Read + AsFd {}
#[cfg(unix)]
impl<T: Read + AsFd> PipeEnd for T {}
/// A pipe's read end this crate can watch: a file descriptor on Unix, a handle on Windows (`ChildStderr`, `std::io::PipeReader`).
#[cfg(windows)]
pub trait PipeEnd: Read + AsHandle {}
#[cfg(windows)]
impl<T: Read + AsHandle> PipeEnd for T {}

/// What one [`QuietPipe::take`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    /// This many bytes were read into the start of the buffer.
    Bytes(usize),
    /// Nothing waits now; the writer may still write.
    Nothing,
    /// The writer closed its end and every byte was taken.
    Closed,
}

/// The read end of a pipe, read only when bytes are already waiting (module docs).
pub struct QuietPipe<R: PipeEnd> {
    r: R,
}

/// A duplicate of a [`QuietPipe`]'s read end that only waits for bytes, owned (and closed) by whoever holds it: the pipe it watches
/// stays open for it whatever happens to the `QuietPipe`, so a wait never touches a descriptor or handle that was closed and reused.
pub struct PipeWatch {
    #[cfg(unix)]
    end: OwnedFd,
    #[cfg(windows)]
    end: OwnedHandle,
}

impl<R: PipeEnd> QuietPipe<R> {
    /// Takes over `r`, the read end of a pipe (on Unix it is made non-blocking).
    pub fn new(r: R) -> io::Result<Self> {
        #[cfg(unix)]
        {
            let fd = r.as_fd().as_raw_fd();
            // SAFETY: `fd` is `r`'s, open for as long as `r` is borrowed here; F_GETFL and F_SETFL only read and set its status
            // flags (of this process's open file description: the pipe's writer has its own).
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
            if flags < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: as above.
            if unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(Self { r })
    }

    /// A watcher of this pipe of its own (a duplicate of the read end).
    pub fn watch(&self) -> io::Result<PipeWatch> {
        #[cfg(unix)]
        let end = self.r.as_fd().try_clone_to_owned()?;
        #[cfg(windows)]
        let end = self.r.as_handle().try_clone_to_owned()?;
        Ok(PipeWatch { end })
    }

    /// Reads what already waits in the pipe, at most `buf.len()` bytes, without ever waiting for more.
    pub fn take(&mut self, buf: &mut [u8]) -> io::Result<Taken> {
        if buf.is_empty() {
            return Ok(Taken::Nothing);
        }
        #[cfg(unix)]
        loop {
            // Non-blocking (`new`): this returns at once with what waits, `WouldBlock`, or 0 once the writer closed and all was read.
            match self.r.read(buf) {
                Ok(0) => return Ok(Taken::Closed),
                Ok(n) => return Ok(Taken::Bytes(n)),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(Taken::Nothing),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        #[cfg(windows)]
        {
            let waiting = match peek(self.r.as_handle().as_raw_handle()) {
                Ok(0) => return Ok(Taken::Nothing),
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::BrokenPipe => return Ok(Taken::Closed),
                Err(e) => return Err(e),
            };
            // At most what waits: the pipe hands that over without waiting (nothing else reads this end; the watcher only peeks).
            let want = buf.len().min(waiting);
            match self.r.read(&mut buf[..want]) {
                Ok(0) => Ok(Taken::Closed),
                Ok(n) => Ok(Taken::Bytes(n)),
                Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(Taken::Closed),
                Err(e) => Err(e),
            }
        }
    }
}

/// The longest a Windows watcher sleeps between two peeks while nothing comes (module docs).
#[cfg(windows)]
const WINDOWS_IDLE_MAX: Duration = Duration::from_millis(250);

impl PipeWatch {
    /// Returns once bytes may be waiting in the pipe or its writer closed it. It may return with nothing to take (someone else took
    /// it first): the caller takes, and waits again on [`Taken::Nothing`].
    pub fn wait(&self) -> io::Result<()> {
        #[cfg(unix)]
        loop {
            let mut fd = libc::pollfd {
                fd: self.end.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one `pollfd` for this watcher's own descriptor, open for as long as `self` lives.
            let n = unsafe { libc::poll(&mut fd, 1, -1) };
            if n >= 0 {
                // POLLIN, POLLHUP or POLLERR: a take says which (bytes are taken before a hang-up is seen as the end).
                return Ok(());
            }
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
        #[cfg(windows)]
        {
            let mut idle = Duration::from_millis(5);
            loop {
                // Bytes wait, or the writer closed it (a take tells which).
                if !matches!(peek(self.end.as_raw_handle()), Ok(0)) {
                    return Ok(());
                }
                std::thread::sleep(idle);
                idle = (idle * 2).min(WINDOWS_IDLE_MAX);
            }
        }
    }
}

/// How many bytes wait in the pipe `h`, without taking any. `BrokenPipe` once its writer closed it and nothing is left.
#[cfg(windows)]
fn peek(h: std::os::windows::io::RawHandle) -> io::Result<usize> {
    use windows_sys::Win32::System::Pipes::PeekNamedPipe;
    let mut waiting: u32 = 0;
    // SAFETY: `h` is a live pipe handle the caller owns or borrows for this call; only the count of waiting bytes is asked for.
    let ok = unsafe {
        PeekNamedPipe(
            h as _,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut waiting,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(waiting as usize)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    /// Waits until `p` gives what it has, as a caller that was woken would.
    fn take_all(p: &mut QuietPipe<std::io::PipeReader>, want: usize) -> (Vec<u8>, Taken) {
        let mut got = Vec::new();
        let mut buf = [0u8; 7];
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            match p.take(&mut buf).unwrap() {
                Taken::Bytes(n) => got.extend_from_slice(&buf[..n]),
                t => {
                    if got.len() >= want || t == Taken::Closed || Instant::now() > until {
                        return (got, t);
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
        }
    }

    #[test]
    fn a_take_never_waits_and_gives_exactly_what_waits() {
        let (r, mut w) = std::io::pipe().unwrap();
        let mut p = QuietPipe::new(r).unwrap();
        let mut buf = [0u8; 64];
        // Nothing written, the writer open: a take returns at once with nothing (a blocking read would hang this test).
        assert_eq!(p.take(&mut buf).unwrap(), Taken::Nothing);
        // Exactly 10 bytes wait and the writer stays open: they are all given, then nothing, without waiting for more.
        w.write_all(b"0123456789").unwrap();
        let (got, t) = take_all(&mut p, 10);
        assert_eq!(got, b"0123456789");
        assert_eq!(t, Taken::Nothing);
        assert_eq!(p.take(&mut buf).unwrap(), Taken::Nothing);
        // A take never gives more than its buffer.
        w.write_all(b"abcdefghij").unwrap();
        let mut small = [0u8; 3];
        let first = loop {
            match p.take(&mut small).unwrap() {
                Taken::Nothing => std::thread::sleep(Duration::from_millis(1)),
                t => break t,
            }
        };
        assert_eq!(first, Taken::Bytes(3));
        assert_eq!(&small, b"abc");
        let (rest, _) = take_all(&mut p, 7);
        assert_eq!(rest, b"defghij");
        drop(w);
    }

    #[test]
    fn what_was_written_before_the_writer_closed_is_taken_before_the_end() {
        let (r, mut w) = std::io::pipe().unwrap();
        let mut p = QuietPipe::new(r).unwrap();
        w.write_all(b"last words").unwrap();
        drop(w);
        let (got, t) = take_all(&mut p, usize::MAX);
        assert_eq!(got, b"last words");
        assert_eq!(t, Taken::Closed);
        assert_eq!(p.take(&mut [0u8; 4]).unwrap(), Taken::Closed);
    }

    #[test]
    fn a_watcher_wakes_for_bytes_and_for_the_end() {
        let (r, mut w) = std::io::pipe().unwrap();
        let mut p = QuietPipe::new(r).unwrap();
        let watch = p.watch().unwrap();
        let (tx, rx) = mpsc::channel();
        let waiter = std::thread::spawn(move || {
            watch.wait().unwrap();
            tx.send(()).unwrap();
            watch
        });
        // Nothing written: the watcher still waits.
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        w.write_all(b"x").unwrap();
        rx.recv_timeout(Duration::from_secs(10))
            .expect("woken by a byte");
        let watch = waiter.join().unwrap();
        assert_eq!(take_all(&mut p, 1).0, b"x");
        // The end wakes it too.
        let (tx, rx) = mpsc::channel();
        let waiter = std::thread::spawn(move || {
            watch.wait().unwrap();
            tx.send(()).unwrap();
        });
        drop(w);
        rx.recv_timeout(Duration::from_secs(10))
            .expect("woken by the end");
        waiter.join().unwrap();
        assert_eq!(take_all(&mut p, 0).1, Taken::Closed);
    }

    /// The watcher owns its own duplicate: the `QuietPipe` dropped while it waits closes nothing it uses, and it still wakes when the
    /// writer ends (a descriptor opened meanwhile, which may reuse the closed one's number, is never what it waits on).
    #[test]
    fn a_watcher_outlives_the_pipe_it_was_made_from() {
        let (r, w) = std::io::pipe().unwrap();
        let p = QuietPipe::new(r).unwrap();
        let watch = p.watch().unwrap();
        let (tx, rx) = mpsc::channel();
        let waiter = std::thread::spawn(move || {
            let r = watch.wait();
            tx.send(r.is_ok()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        drop(p);
        // Something else opens a pipe now, which may take the closed end's number.
        let (_r2, _w2) = std::io::pipe().unwrap();
        assert!(
            rx.recv_timeout(Duration::from_millis(300)).is_err(),
            "still waiting on its own end"
        );
        drop(w);
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)), Ok(true));
        waiter.join().unwrap();
    }
}
