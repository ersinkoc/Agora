//! t-13496: what the uplink writes to disk is written beside its thread. That thread answers the hub's pings: while it waited for a busy
//! disk (two syncs per acknowledgement, two for the link's note), the link looked like a machine that had slept and was dropped.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::daemon::EventSink;

/// Writes the hub's acknowledgements one at a time. Those that come while one is written are one: the newest covers them.
#[derive(Clone, Default)]
pub(crate) struct Acks(Arc<Wanted>);

#[derive(Default)]
struct Wanted {
    seq: AtomicU64,
    writing: AtomicBool,
}

impl Acks {
    /// The hub has everything up to `seq`. Called on the runtime; never waits.
    pub(crate) fn take(&self, sink: &Arc<EventSink>, seq: u64) {
        // As far as there are events now: a number past them must not acknowledge one recorded later.
        self.0
            .seq
            .fetch_max(seq.min(sink.last_seq()), Ordering::SeqCst);
        if self.0.writing.swap(true, Ordering::SeqCst) {
            return;
        }
        let (wanted, sink, life) = (Arc::clone(&self.0), Arc::clone(sink), sink.life());
        tokio::task::spawn_blocking(move || loop {
            let seq = wanted.seq.load(Ordering::SeqCst);
            sink.ack_of(life, seq);
            wanted.writing.store(false, Ordering::SeqCst);
            // One that came after the load saw a writer at work and left it to this one.
            if wanted.seq.load(Ordering::SeqCst) == seq
                || wanted.writing.swap(true, Ordering::SeqCst)
            {
                return;
            }
        });
    }
}

/// A write of the link's note (whether it was kept), and how soon one that was not kept is written again.
type Note = (Arc<dyn Fn() -> bool + Send + Sync>, Option<Duration>);

/// Writes the link's notes in their order, one at a time. One not yet begun gives way to a newer one.
pub(crate) struct Notes {
    to: tokio::sync::mpsc::UnboundedSender<Note>,
    writer: tokio::task::JoinHandle<()>,
}

impl Notes {
    /// On the runtime the caller runs on.
    pub(crate) fn start() -> Self {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Note>();
        let writer = tokio::spawn(async move {
            let mut next = rx.recv().await;
            while let Some((write, again)) = next {
                if let Ok(newer) = rx.try_recv() {
                    next = Some(newer);
                    continue;
                }
                let now = Arc::clone(&write);
                let kept = tokio::task::spawn_blocking(move || now()).await;
                next = match again.filter(|_| matches!(kept, Ok(false))) {
                    Some(after) => match tokio::time::timeout(after, rx.recv()).await {
                        Ok(newer) => newer,
                        Err(_) => Some((write, again)),
                    },
                    None => rx.recv().await,
                };
            }
        });
        Self { to: tx, writer }
    }

    /// The last note given is tried once more if need be, and none after it: a node that stops leaves the state it had
    /// (`agora node reset-buffer` reads a refusal then; everything else reads it only while a node runs).
    /// As long as that one write takes: the link's thread made it itself before, and a stop waited for it the same way.
    pub(crate) async fn end(self) {
        drop(self.to);
        let _ = self.writer.await;
    }

    /// With `again`, a note the disk did not take is written again after that long, until it is kept or a newer one comes: for a state
    /// that lasts (a link that is up), which nothing else would write once there is room (t-13343).
    pub(crate) fn write(
        &self,
        again: Option<Duration>,
        write: impl Fn() -> bool + Send + Sync + 'static,
    ) {
        let _ = self.to.send((Arc::new(write), again));
    }
}
