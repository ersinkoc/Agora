//! Only a hub or node service installs a writer. Commands still write their answers directly.
use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, OnceLock, RwLock};
use std::time::{Duration, Instant};

// Two reports per link for 100 machines with the writer stalled. See the burst test below.
const CAPACITY: usize = 256;
const DRAIN_WAIT: Duration = Duration::from_secs(2);
const ERROR_WAIT: Duration = Duration::from_millis(200);
static ACTIVE: OnceLock<Arc<Queue>> = OnceLock::new();

struct Queue {
    // Held only over try_send. The only exclusive access takes the sender away at shutdown.
    send: RwLock<Option<mpsc::SyncSender<String>>>,
    dropped: AtomicUsize,
    pending: AtomicUsize,
}

/// Drop at service exit, before a stop or update that bypasses Rust destructors.
#[must_use]
pub struct LogWriter {
    queue: Arc<Queue>,
    drained: mpsc::Receiver<()>,
}

impl Queue {
    fn push(&self, line: String) {
        let Ok(send) = self.send.try_read() else {
            return;
        };
        let Some(send) = send.as_ref() else { return };
        self.pending.fetch_add(1, Ordering::Relaxed);
        if send.try_send(line).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            self.pending.fetch_sub(1, Ordering::Release);
        }
    }

    fn report_losses(&self, to: &mut impl Write) {
        let n = self.dropped.swap(0, Ordering::Relaxed);
        if n != 0 {
            let line = super::formatted_line(format_args!("log: lines dropped: {n}"));
            if write_line(to, &line).is_err() {
                self.dropped.fetch_add(n, Ordering::Relaxed);
            }
        }
    }

    fn before_error(&self, limit: Duration) {
        let until = Instant::now() + limit;
        while self.pending.load(Ordering::Acquire) != 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl LogWriter {
    fn start(mut to: impl Write + Send + 'static, capacity: usize) -> io::Result<Self> {
        let (send, receive) = mpsc::sync_channel::<String>(capacity);
        let queue = Arc::new(Queue {
            send: RwLock::new(Some(send)),
            dropped: AtomicUsize::new(0),
            pending: AtomicUsize::new(0),
        });
        let q = Arc::clone(&queue);
        let (done, drained) = mpsc::channel();
        std::thread::Builder::new()
            .name("agora-log".into())
            .spawn(move || {
                for line in receive {
                    if write_line(&mut to, &line).is_err() {
                        q.dropped.fetch_add(1, Ordering::Relaxed);
                    } else {
                        q.report_losses(&mut to);
                    }
                    q.pending.fetch_sub(1, Ordering::Release);
                }
                q.report_losses(&mut to);
                let _ = to.flush();
                let _ = done.send(());
            })?;
        Ok(Self { queue, drained })
    }
}

impl Drop for LogWriter {
    fn drop(&mut self) {
        self.queue
            .send
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if !std::thread::panicking() {
            // The hub has no stop watchdog. A stalled log must not strand a stop or update.
            let _ = self.drained.recv_timeout(DRAIN_WAIT);
        }
    }
}

/// Start the process's service log once. A duplicate lets an urgent error bypass the writer even while it is
/// waiting on its own write. If the thread cannot start, retain the previous synchronous logging.
pub fn start_log_writer() -> Option<LogWriter> {
    #[cfg(unix)]
    let file = crate::unix::log_file();
    #[cfg(windows)]
    let file = crate::windows::log_file();
    #[cfg(not(any(unix, windows)))]
    let file: io::Result<std::fs::File> = Err(io::ErrorKind::Unsupported.into());
    let writer = match file {
        Ok(file) if !io::stderr().is_terminal() => LogWriter::start(file, CAPACITY),
        // Preserve the console's Unicode conversion on Windows.
        _ => LogWriter::start(io::stderr(), CAPACITY),
    }
    .ok()?;
    ACTIVE.set(Arc::clone(&writer.queue)).ok()?;
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        before_log_error();
        previous(info);
    }));
    Some(writer)
}

/// Only for a direct diagnostic, never for a link. Give earlier lines a short head start even when the queue is full.
pub fn before_log_error() {
    if let Some(q) = ACTIVE.get() {
        q.before_error(ERROR_WAIT);
    }
}

/// Best effort only. A stop deadline cannot wait for the synchronous fallback.
pub fn log_deadline(line: std::fmt::Arguments<'_>) {
    if let Some(q) = ACTIVE.get() {
        q.push(super::formatted_line(line));
    }
}

pub(super) fn write_line(to: &mut impl Write, line: &str) -> io::Result<()> {
    to.write_all(line.as_bytes())
}

pub(super) fn write(line: String) {
    if let Some(q) = ACTIVE.get() {
        q.push(line);
    } else {
        let _ = write_line(&mut io::stderr(), &line);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn slow_log_writes_do_not_hold_up_links() {
        struct Slow;
        impl std::io::Write for Slow {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                std::thread::sleep(Duration::from_secs(2));
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let log = LogWriter::start(Slow, CAPACITY).unwrap();
        let start = Instant::now();
        for link in 0..3 {
            log.queue
                .push(crate::formatted_line(format_args!("node silent: {link}")));
        }
        let took = start.elapsed();
        log.queue.before_error(Duration::from_secs(12));
        assert_eq!(log.queue.pending.load(Ordering::Acquire), 0);
        assert!(start.elapsed() >= Duration::from_secs(6));
        eprintln!("three offers {took:?}");
        assert!(took < Duration::from_secs(1), "links waited {took:?}");
    }

    #[derive(Clone, Default)]
    struct Capture(Arc<std::sync::Mutex<Vec<String>>>);
    impl Write for Capture {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0
                .lock()
                .unwrap()
                .push(String::from_utf8(b.to_vec()).unwrap());
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    struct Held {
        out: Capture,
        gate: Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>,
    }
    impl Write for Held {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            if let Some((started, release)) = self.gate.take() {
                started.send(()).unwrap();
                release.recv_timeout(Duration::from_secs(10)).unwrap();
            }
            self.out.write(b)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn stalled(cap: usize) -> (LogWriter, Capture, mpsc::Sender<()>) {
        let out = Capture::default();
        let (started, ready) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let writer = LogWriter::start(
            Held {
                out: out.clone(),
                gate: Some((started, wait)),
            },
            cap,
        )
        .unwrap();
        writer.queue.push("held\n".into());
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        (writer, out, release)
    }

    #[test]
    fn burst_while_the_writer_is_stalled() {
        for cap in [64, 128, CAPACITY] {
            let (writer, out, release) = stalled(cap);
            let q = &writer.queue;
            let start = Instant::now();
            std::thread::scope(|s| {
                for lane in 0..4 {
                    s.spawn(move || {
                        for i in (lane..100).step_by(4) {
                            q.push(crate::formatted_line(format_args!("node silent: m-{i}")));
                            q.push(crate::formatted_line(format_args!(
                                "node link ended: m-{i}"
                            )));
                        }
                    });
                }
            });
            let losses = q.dropped.load(Ordering::Relaxed);
            eprintln!(
                "capacity {cap}: 200 offers in {:?}, lost {losses}",
                start.elapsed()
            );
            release.send(()).unwrap();
            drop(writer);
            assert_eq!(losses, 200usize.saturating_sub(cap));
            let lines = out.0.lock().unwrap();
            assert_eq!(lines[0], "held\n");
            assert_eq!(lines.len(), 1 + 200 - losses + usize::from(losses > 0));
            if losses > 0 {
                assert_eq!(lines[1], format!("log: lines dropped: {losses}\n"));
            } else {
                for i in 0..100 {
                    let pos = |text: String| lines.iter().position(|l| *l == text).unwrap();
                    assert!(
                        pos(format!("node silent: m-{i}\n"))
                            < pos(format!("node link ended: m-{i}\n"))
                    );
                }
            }
        }
        const { assert!(CAPACITY >= 200) };
    }

    #[test]
    fn failed_write_and_failed_loss_notice_are_counted_on_recovery() {
        struct Intermittent(Capture, usize);
        impl Write for Intermittent {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                self.1 += 1;
                if matches!(self.1, 1 | 3) {
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
                self.0.write(b)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let out = Capture::default();
        let writer = LogWriter::start(Intermittent(out.clone(), 0), 3).unwrap();
        for line in ["lost\n", "second\n", "third\n"] {
            writer.queue.push(line.into());
        }
        drop(writer);
        assert_eq!(
            *out.0.lock().unwrap(),
            ["second\n", "third\n", "log: lines dropped: 1\n"]
        );
    }

    #[test]
    fn a_stalled_writer_cannot_keep_the_service_alive() {
        let (writer, _out, release) = stalled(1);
        writer.queue.push("queued\n".into());
        let (done, stopped) = mpsc::channel();
        let service = std::thread::spawn(move || {
            drop(writer);
            let _ = done.send(());
        });
        let result = stopped.recv_timeout(Duration::from_secs(3));
        release.send(()).unwrap();
        service.join().unwrap();
        assert!(result.is_ok(), "service still waiting on disk after 3s");
    }

    #[test]
    fn full_queue_does_not_swallow_or_hold_a_direct_error() {
        let (writer, mut out, release) = stalled(1);
        writer.queue.push("queued\n".into());
        writer.queue.push("overflow\n".into());
        let start = Instant::now();
        writer.queue.before_error(Duration::from_millis(20));
        write_line(&mut out, "fatal\n").unwrap();
        assert!(start.elapsed() < Duration::from_secs(1));
        release.send(()).unwrap();
        drop(writer);
        assert_eq!(
            *out.0.lock().unwrap(),
            ["fatal\n", "held\n", "log: lines dropped: 1\n", "queued\n"]
        );
    }

    #[test]
    fn earlier_lines_precede_a_direct_error_or_panic() {
        const CHILD: &str = "AGORA_TEST_LOG_EXIT";
        if let Ok(case) = std::env::var(CHILD) {
            let _guard = start_log_writer().unwrap();
            crate::log_line(format_args!("first marker"));
            if case == "panic" {
                panic!("panic marker");
            }
            before_log_error();
            eprintln!("error marker");
            crate::log_line(format_args!("return marker"));
            return;
        }
        for case in ["error", "panic"] {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "log_writer::tests::earlier_lines_precede_a_direct_error_or_panic",
                    "--nocapture",
                ])
                .env(CHILD, case)
                .output()
                .unwrap();
            assert_eq!(result.status.success(), case == "error");
            let log = String::from_utf8_lossy(&result.stderr);
            let first = log.find("first marker").unwrap();
            let last = log.find(&format!("{case} marker")).unwrap();
            assert!(first < last, "{log}");
            if case == "error" {
                assert!(last < log.find("return marker").unwrap());
            }
        }
    }
}
