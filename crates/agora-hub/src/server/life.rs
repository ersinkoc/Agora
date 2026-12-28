//! Whether a window's connection still has someone at its other end (t-13271, F518220; ADR-0072: a window that went silent must not
//! hold a shared terminal at its size). A node pings its hub, so silence alone ends its link ([`super::NODE_SILENCE`]). A window pings
//! too, but a browser slows the timers of a hidden tab to about one a minute, and the terminal client never pinged. So the hub sends a
//! WebSocket ping, which the browser or the library answers by itself, whatever version of the window runs in it.

use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
// `test-util` is a dev-dependency of `agora-hub`, so a released hub runs the same `std` clock.
use tokio::time::Instant;

/// A browser window's connection without a sign of life for this long is ended. Longer than a minute: where something on the way swallows the
/// hub's pings, a hidden tab's own ping, about one a minute, must be enough.
pub const CLIENT_SILENCE: Duration = Duration::from_secs(90);
/// The same for the terminal client and the command line. Until 0.3.93 they read nothing while a question was on
/// the screen (up to 120 s each, and starting an agent asks several), so they answered no ping and were as alive as before; those clients
/// are still installed.
pub const TERMINAL_CLIENT_SILENCE: Duration = Duration::from_secs(600);

/// When the peer last gave a sign of life. Shared between the stream, which notes it, and the conversation, which reads it.
#[derive(Debug, Clone)]
pub(super) struct Life {
    start: Instant,
    /// Milliseconds after `start`.
    heard: Arc<AtomicU64>,
    /// [`CLIENT_SILENCE`] or [`TERMINAL_CLIENT_SILENCE`], shorter in tests.
    limit: Duration,
}

impl Life {
    pub(super) fn new() -> Self {
        Self::within(CLIENT_SILENCE)
    }

    /// The same connection once it is known who it is: a browser's window or a terminal client.
    pub(super) fn of(mut self, browser: bool) -> Self {
        if !browser {
            self.limit = TERMINAL_CLIENT_SILENCE;
        }
        self
    }

    pub(super) fn within(limit: Duration) -> Self {
        Self {
            start: Instant::now(),
            heard: Arc::default(),
            limit,
        }
    }

    pub(super) fn limit(&self) -> Duration {
        self.limit
    }

    fn note(&self) {
        let now = u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.heard.store(now, Ordering::Relaxed);
    }

    /// How long ago the last sign was.
    fn quiet(&self) -> Duration {
        self.start
            .elapsed()
            .saturating_sub(Duration::from_millis(self.heard.load(Ordering::Relaxed)))
    }

    /// A connection quiet for this long is asked (a WebSocket ping), and again after each such span: 15 s, for a terminal client 100 s.
    fn ask_every(&self) -> Duration {
        self.limit / 6
    }

    /// Whether to ask the peer now, when it was last asked at `asked`.
    pub(super) fn ask(&self, asked: Instant) -> bool {
        self.quiet() >= self.ask_every() && asked.elapsed() >= self.ask_every()
    }

    /// Ends once the peer gave no sign of life for the limit. It ends a conversation that waits in a send too, as it runs beside it.
    /// Time in which this hub itself stood still (its process was stopped) says nothing about the peer: the count starts over.
    pub(super) async fn ended(&self) {
        let step = self.limit / 18;
        loop {
            let before = Instant::now();
            tokio::time::sleep(step).await;
            if before.elapsed() > step * 3 {
                self.note();
            } else if self.quiet() >= self.limit {
                return;
            }
        }
    }
}

/// `inner`, noting each sign of life of its peer: bytes that arrived, and bytes it took after the stream had been full. A write that
/// goes through at once is no sign: it only fills this machine's own buffer, also when nobody is there any more.
pub(super) struct Watched<S> {
    inner: S,
    life: Life,
    full: bool,
}

impl<S> Watched<S> {
    pub(super) fn new(inner: S, life: Life) -> Self {
        Self {
            inner,
            life,
            full: false,
        }
    }

    /// Notes how a write or flush went.
    fn wrote<T>(&mut self, r: Poll<io::Result<T>>) -> Poll<io::Result<T>> {
        match &r {
            Poll::Pending => self.full = true,
            Poll::Ready(Ok(_)) if std::mem::take(&mut self.full) => self.life.note(),
            Poll::Ready(_) => {}
        }
        r
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Watched<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let r = Pin::new(&mut self.inner).poll_read(cx, buf);
        if buf.filled().len() > before {
            self.life.note();
        }
        r
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Watched<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let r = Pin::new(&mut self.inner).poll_write(cx, buf);
        self.wrote(r)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let r = Pin::new(&mut self.inner).poll_write_vectored(cx, bufs);
        self.wrote(r)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let r = Pin::new(&mut self.inner).poll_flush(cx);
        self.wrote(r)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A terminal client with a question on its screen reads nothing: it has longer than any of its questions waits.
    #[test]
    fn a_terminal_client_has_longer_than_a_window() {
        assert_eq!(Life::new().of(true).limit, CLIENT_SILENCE);
        assert_eq!(Life::new().of(false).limit, TERMINAL_CLIENT_SILENCE);
        assert_eq!(CLIENT_SILENCE.as_secs(), 90);
        assert!(TERMINAL_CLIENT_SILENCE >= Duration::from_secs(300) * 2);
    }

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const LIMIT: Duration = Duration::from_millis(900);

    /// A peer that takes nothing: the write never goes through, and the watch beside it ends.
    #[tokio::test(start_paused = true)]
    async fn a_write_nobody_takes_is_given_up() {
        let life = Life::within(LIMIT);
        let (ours, _theirs) = tokio::io::duplex(16);
        let mut ours = Watched::new(ours, life.clone());
        let at = Instant::now();
        tokio::select! {
            r = ours.write_all(&[0; 4096]) => panic!("taken by nobody: {r:?}"),
            () = life.ended() => {}
        }
        assert!(at.elapsed() >= LIMIT && at.elapsed() < LIMIT * 4);
    }

    /// Writes that go through at once only fill our own buffer: they keep no dead connection open.
    #[tokio::test(start_paused = true)]
    async fn bytes_we_only_buffered_are_no_sign_of_life() {
        let life = Life::within(LIMIT);
        let (ours, _theirs) = tokio::io::duplex(1 << 20);
        let mut ours = Watched::new(ours, life.clone());
        let writing = async {
            loop {
                ours.write_all(b"ping").await.unwrap();
                tokio::time::sleep(LIMIT / 10).await;
            }
        };
        tokio::select! {
            () = writing => {}
            r = tokio::time::timeout(LIMIT * 4, life.ended()) => r.unwrap(),
        }
    }

    /// A peer on a slow line takes a long first snapshot bit by bit and cannot answer a ping behind it: it is alive.
    #[tokio::test(start_paused = true)]
    async fn a_slow_peer_that_still_takes_bytes_is_kept() {
        let life = Life::within(LIMIT);
        let (ours, mut theirs) = tokio::io::duplex(16);
        let mut ours = Watched::new(ours, life.clone());
        let slowly = async {
            let mut some = [0; 16];
            for _ in 0..12 {
                tokio::time::sleep(LIMIT / 4).await;
                theirs.read_exact(&mut some).await.unwrap();
            }
        };
        tokio::select! {
            r = ours.write_all(&[0; 4096]) => panic!("too fast: {r:?}"),
            () = life.ended() => panic!("a live peer was given up"),
            () = slowly => {}
        }
    }

    /// This hub stood still for longer than the limit: the peer had no way to be heard, so its time starts over.
    #[tokio::test(start_paused = true)]
    async fn the_hubs_own_standstill_is_not_the_peers_silence() {
        let life = Life::within(LIMIT);
        let mut watch = std::pin::pin!(life.ended());
        tokio::select! {
            biased;
            () = tokio::time::sleep(LIMIT / 9) => {}
            () = &mut watch => panic!("ended before the standstill"),
        }
        // Not polled while the clock jumps: the same as a stopped process where nothing ran.
        tokio::time::advance(LIMIT * 2).await;
        tokio::select! {
            biased;
            () = tokio::time::sleep(LIMIT / 2) => {}
            () = &mut watch => panic!("ended within half a limit after the standstill"),
        }
        tokio::time::timeout(LIMIT * 2, watch).await.unwrap();
    }
}
