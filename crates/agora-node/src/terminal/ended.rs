//! ADR-0100 Amendment C: what ended terminal agents left on their screens, kept in this process's memory for a while so that a window
//! that is opened (or reloaded) after the end still shows it. Never written to a file, a log or an event, and never sent anywhere but to
//! a subscription that asks for it.

use super::*;

/// At most this many ended agents are kept, the newest ones.
pub const ENDED_MAX: usize = 16;
/// At most this many bytes in all, counted as they are held (history frames and screens).
pub const ENDED_MAX_BYTES: usize = 8 * 1024 * 1024;
/// An ended agent's output is kept no longer than this.
pub const ENDED_KEEP: Duration = Duration::from_secs(24 * 60 * 60);

/// The kept output of ended agents, oldest end first, by agent id. Under a lock of its own, held only to look up or change an entry:
/// copying and formatting a screen is done without it.
#[derive(Default)]
pub(super) struct EndedTerminals {
    entries: Mutex<Vec<Entry>>,
}

struct Entry {
    agent: String,
    /// The process this is of ([`TerminalHandle::launch`]), so that nothing of an earlier run replaces a later one's.
    launch: u64,
    /// Not while a restart may still follow: a window is then told what it is told today.
    shown: bool,
    /// Both clocks: the steady one may stand still while the machine sleeps, the wall clock may be set back.
    since: (Instant, SystemTime),
    what: What,
}

enum What {
    /// The emulator itself, until it is copied ([`EndedOutput::keep`]).
    Live(Arc<Inner>),
    Kept(Arc<Kept>),
}

/// What a window that asks for history is sent, formatted once.
struct Kept {
    history: Vec<Vec<u8>>,
    snapshot: Snapshot,
}

impl Kept {
    /// Copies the terminal under its lock and formats the copy after it.
    fn of(inner: &Inner) -> Self {
        let (history, repaint) = {
            let mut g = inner.lock();
            let lines = g.term.history_len();
            let history = HistoryCapture::capture(g.term.as_ref(), lines);
            let (seq, exit) = (g.seq, g.exit);
            (history, Repaint::capture(g.term.as_mut(), seq, exit))
        };
        let mut history = history.into_frames();
        for f in &mut history {
            f.shrink_to_fit();
        }
        let mut snapshot = repaint.into_snapshot();
        // Only the bytes a window is sent: the plain rows are for detection.
        snapshot.lines = Vec::new();
        if let Some(r) = &mut snapshot.repaint {
            r.shrink_to_fit();
        }
        Self { history, snapshot }
    }

    fn bytes(&self) -> usize {
        let frames: usize = self.history.iter().map(Vec::capacity).sum();
        let title = self.snapshot.title.as_ref().map_or(0, String::capacity);
        frames + self.snapshot.repaint.as_ref().map_or(0, Vec::capacity) + title
    }

    /// The history frames for a window that asks for `lines` lines. Fewer than are kept: the newest of them, taken from an emulator
    /// that is fed the kept ones as a window is.
    fn history(&self, lines: usize) -> Vec<Vec<u8>> {
        if lines == 0 || self.history.is_empty() {
            return Vec::new();
        }
        if lines >= TerminalOptions::default().scrollback {
            return self.history.clone();
        }
        let mut term = AlacrittyTerminal::with_scrollback(
            self.snapshot.size,
            TerminalOptions::default().scrollback,
        );
        for f in &self.history {
            term.feed(f);
        }
        if term.history_len() <= lines {
            return self.history.clone();
        }
        HistoryCapture::capture(&term, lines).into_frames()
    }
}

/// An ended agent's terminal, held in the list and not copied yet: [`Self::keep`] does it, with no other lock held.
pub struct EndedOutput {
    list: Arc<Terminals>,
    agent: String,
    launch: u64,
    inner: Arc<Inner>,
}

impl Drop for EndedOutput {
    fn drop(&mut self) {
        // If copying unwinds, no one will replace this emulator with the smaller snapshot.
        // Leave the panic to the caller, and leave a newer run or an already saved copy alone.
        if std::thread::panicking() {
            self.list.ended.lock().retain(|e| {
                e.agent != self.agent
                    || e.launch != self.launch
                    || !matches!(&e.what, What::Live(inner) if Arc::ptr_eq(inner, &self.inner))
            });
        }
    }
}

impl EndedOutput {
    /// Copies the screen and history and lets the emulator go. Nothing is kept when the agent runs again or was removed meanwhile.
    pub fn keep(self) {
        self.keep_with(Kept::of);
    }

    fn keep_with(self, copy: impl FnOnce(&Inner) -> Kept) {
        let kept = Arc::new(copy(&self.inner));
        let mut entries = self.list.ended.lock();
        if let Some(e) = entries
            .iter_mut()
            .find(|e| e.agent == self.agent && e.launch == self.launch)
        {
            e.what = What::Kept(kept);
        }
        trim(&mut entries);
    }

    /// [`Self::keep`] on a thread of its own, for a caller that holds the supervisor's lock. Without a thread the emulator is let go
    /// uncopied, and the agent's output with it.
    pub fn keep_soon(self) {
        let (list, agent, launch) = (Arc::clone(&self.list), self.agent.clone(), self.launch);
        let started = std::thread::Builder::new()
            .name("agora-ended-screen".into())
            .spawn(move || self.keep());
        if started.is_err() {
            list.ended
                .lock()
                .retain(|e| e.agent != agent || e.launch != launch);
        }
    }
}

/// Lets the oldest go while there are too many or they hold too much.
fn trim(entries: &mut Vec<Entry>) {
    let held = |e: &Entry| match &e.what {
        What::Live(_) => 0,
        What::Kept(k) => k.bytes(),
    };
    let mut bytes: usize = entries.iter().map(held).sum();
    while entries.len() > ENDED_MAX || bytes > ENDED_MAX_BYTES {
        bytes -= held(&entries.remove(0));
    }
}

impl EndedTerminals {
    fn lock(&self) -> MutexGuard<'_, Vec<Entry>> {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn remove(&self, agent: &str) {
        self.lock().retain(|e| e.agent != agent);
    }
}

impl Terminals {
    /// The process of `agent`'s terminal ended (or, with `shown`, is being ended for good): its screen stays reachable from now on, so a
    /// window that asks between this and the copy finds it too. Call before the handle is let go, then [`EndedOutput::keep`] or
    /// [`EndedOutput::keep_soon`].
    pub fn hold_ended(
        self: &Arc<Self>,
        agent: &str,
        t: &TerminalHandle,
        shown: bool,
    ) -> EndedOutput {
        let mut entries = self.ended.lock();
        entries.retain(|e| e.agent != agent);
        entries.push(Entry {
            agent: agent.to_string(),
            launch: t.launch,
            shown,
            since: (Instant::now(), SystemTime::now()),
            what: What::Live(Arc::clone(&t.inner)),
        });
        trim(&mut entries);
        EndedOutput {
            list: Arc::clone(self),
            agent: agent.to_string(),
            launch: t.launch,
            inner: Arc::clone(&t.inner),
        }
    }

    /// Shows the output of the agents that ended and for which no restart is planned any more (`waits` says of whom one is), and lets
    /// go what is older than [`ENDED_KEEP`]. Called at every tick of the supervisor; with nothing kept it is one uncontended lock.
    pub fn settle_ended(&self, waits: impl Fn(&str) -> bool) {
        self.settle_ended_at(Instant::now(), SystemTime::now(), waits);
    }

    fn settle_ended_at(&self, now: Instant, wall: SystemTime, waits: impl Fn(&str) -> bool) {
        let mut entries = self.ended.lock();
        entries.retain(|e| {
            now.saturating_duration_since(e.since.0) < ENDED_KEEP
                && wall.duration_since(e.since.1).unwrap_or_default() < ENDED_KEEP
        });
        for e in entries.iter_mut().filter(|e| !e.shown) {
            e.shown = !waits(&e.agent);
        }
    }

    /// The agent was removed from the list: what it left goes with it (ADR-0100 Amendment C).
    pub fn forget_ended(&self, agent: &str) {
        self.ended.remove(agent);
    }

    /// What a window that watches the ended `agent` is sent: the history it asks for, the last screen, and a subscription that only
    /// says how the process ended. `None` when nothing is kept of it.
    pub fn subscribe_ended(
        &self,
        agent: &str,
        lines: usize,
    ) -> Option<(Vec<Vec<u8>>, Snapshot, OutputSubscription)> {
        let found = {
            let entries = self.ended.lock();
            let e = entries.iter().find(|e| e.agent == agent && e.shown)?;
            match &e.what {
                What::Live(inner) => Err(Arc::clone(inner)),
                What::Kept(k) => Ok(Arc::clone(k)),
            }
        };
        let kept = match found {
            Ok(k) => k,
            Err(inner) => return Some(TerminalWatch { inner }.subscribe_with_history(lines)),
        };
        // The sender goes with this function, so the subscription ends after the exit, or without one when it is not known.
        let (tx, rx) = sync_channel(1);
        if let Some(st) = kept.snapshot.exit {
            let _ = tx.try_send(Output::Exited(st));
        }
        Some((
            kept.history(lines),
            kept.snapshot.clone(),
            OutputSubscription {
                rx,
                lagged: Arc::default(),
                terminal: Weak::new(),
                pending: Arc::default(),
                closed: Arc::default(),
                let_go: Arc::default(),
            },
        ))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn inner(size: Size, lines: usize, exit: Option<ExitStatus>) -> Arc<Inner> {
        let mut term =
            AlacrittyTerminal::with_scrollback(size, TerminalOptions::default().scrollback);
        for i in 0..lines {
            term.feed(
                format!(
                    "\x1b[3{}mline {i} \x1b[0mof what it said, long enough to wrap\r\n",
                    i % 8
                )
                .as_bytes(),
            );
        }
        Arc::new(Inner {
            draining: AtomicBool::new(false),
            drained: AtomicBool::new(false),
            let_go: Arc::default(),
            shared: Mutex::new(Shared {
                term: Box::new(term),
                seq: 1,
                exit,
                subscribers: Vec::new(),
                waiters: 0,
            }),
            changed: Condvar::new(),
            exit_wake: std::sync::OnceLock::new(),
        })
    }

    const SIZE: Size = Size { cols: 30, rows: 6 };

    fn ended(code: i32) -> Option<ExitStatus> {
        Some(ExitStatus {
            code: Some(code),
            signal: None,
        })
    }

    fn hold(
        list: &Arc<Terminals>,
        agent: &str,
        launch: u64,
        shown: bool,
        inner: &Arc<Inner>,
    ) -> EndedOutput {
        let mut entries = list.ended.lock();
        entries.retain(|e| e.agent != agent);
        entries.push(Entry {
            agent: agent.into(),
            launch,
            shown,
            since: (Instant::now(), SystemTime::now()),
            what: What::Live(Arc::clone(inner)),
        });
        EndedOutput {
            list: Arc::clone(list),
            agent: agent.into(),
            launch,
            inner: Arc::clone(inner),
        }
    }

    fn agents(list: &Terminals) -> Vec<String> {
        list.ended.lock().iter().map(|e| e.agent.clone()).collect()
    }

    /// The copy gives a window the same bytes as the terminal gave it at its end, for any number of lines, and the exit after them.
    #[test]
    fn the_copy_sends_what_the_terminal_sent_at_its_end() {
        let list = Arc::new(Terminals::default());
        let live = inner(SIZE, 300, ended(3));
        let output = hold(&list, "a", 1, true, &live);
        let watch = TerminalWatch {
            inner: Arc::clone(&live),
        };
        output.keep();
        for lines in [0, 1, 7, 200, 2000, 20_000] {
            let (history, screen, _sub) = watch.subscribe_with_history(lines);
            let (kept, last, sub) = list.subscribe_ended("a", lines).unwrap();
            assert_eq!(kept, history, "{lines} lines");
            assert_eq!(kept.is_empty(), lines == 0);
            assert_eq!(last.to_ansi(), screen.to_ansi());
            assert_eq!(last.size, SIZE);
            assert!(
                matches!(sub.recv_timeout(Duration::ZERO), Ok(Output::Exited(st)) if st.code == Some(3))
            );
            assert_eq!(
                sub.recv_timeout(Duration::ZERO),
                Err(RecvTimeoutError::Disconnected)
            );
        }
        // The emulator is not kept beside the copy.
        drop(watch);
        assert_eq!(Arc::strong_count(&live), 1);
    }

    /// Nothing is shown while a restart may follow; it is once none does.
    #[test]
    fn a_restart_that_may_follow_hides_it() {
        let list = Arc::new(Terminals::default());
        hold(&list, "a", 1, false, &inner(SIZE, 3, ended(1))).keep();
        list.settle_ended(|_| true);
        assert!(list.subscribe_ended("a", 0).is_none());
        list.settle_ended(|_| false);
        assert!(list.subscribe_ended("a", 0).is_some());
    }

    #[test]
    fn a_panicking_copy_releases_only_its_own_emulator() {
        let list = Arc::new(Terminals::default());
        let fail = |out: EndedOutput| {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                out.keep_with(|_| panic!("copy failed"));
            }));
            assert!(result.is_err());
        };
        let live = inner(SIZE, 3, ended(0));
        fail(hold(&list, "a", 1, true, &live));
        assert_eq!(Arc::strong_count(&live), 1);
        assert!(agents(&list).is_empty());

        let late = hold(&list, "a", 2, true, &live);
        let next = hold(&list, "a", 3, true, &inner(SIZE, 0, ended(7)));
        fail(late);
        next.keep();
        let (_, screen, _) = list.subscribe_ended("a", 0).unwrap();
        assert_eq!(screen.exit, ended(7));
    }

    /// A copy that is ready only after the agent ran again or was removed is not put back.
    #[test]
    fn a_late_copy_of_an_earlier_run_is_dropped() {
        let list = Arc::new(Terminals::default());
        let late = hold(&list, "a", 1, true, &inner(SIZE, 3, ended(0)));
        list.forget_ended("a");
        late.keep();
        assert!(agents(&list).is_empty());
        let late = hold(&list, "a", 1, true, &inner(SIZE, 3, ended(0)));
        let second = hold(&list, "a", 2, true, &inner(SIZE, 0, ended(7)));
        late.keep();
        second.keep();
        let (_, screen, _) = list.subscribe_ended("a", 0).unwrap();
        assert_eq!(screen.exit, ended(7));
    }

    #[test]
    fn the_oldest_go_past_sixteen_agents_or_eight_mebibytes() {
        let list = Arc::new(Terminals::default());
        for i in 0..=ENDED_MAX {
            hold(&list, &i.to_string(), 1, true, &inner(SIZE, 3, ended(0))).keep();
        }
        let left: Vec<String> = (1..=ENDED_MAX).map(|i| i.to_string()).collect();
        assert_eq!(agents(&list), left);

        let mut entries = Vec::new();
        for i in 0..4 {
            let mut kept = Kept::of(&inner(SIZE, 0, ended(0)));
            kept.history = vec![vec![b'x'; ENDED_MAX_BYTES / 3]];
            entries.push(Entry {
                agent: i.to_string(),
                launch: 1,
                shown: true,
                since: (Instant::now(), SystemTime::now()),
                what: What::Kept(Arc::new(kept)),
            });
        }
        trim(&mut entries);
        let left: Vec<&str> = entries.iter().map(|e| e.agent.as_str()).collect();
        assert_eq!(
            left,
            ["2", "3"],
            "three thirds and their screens are too much"
        );
    }

    /// A day by either clock: the steady one stands still while a machine sleeps.
    #[test]
    fn it_goes_after_a_day() {
        let day = ENDED_KEEP;
        let almost = day - Duration::from_secs(60);
        for (steady, wall, left) in [
            (almost, almost, 1),
            (day, Duration::ZERO, 0),
            (Duration::ZERO, day + Duration::from_secs(1), 0),
        ] {
            let list = Arc::new(Terminals::default());
            hold(&list, "a", 1, true, &inner(SIZE, 1, ended(0))).keep();
            list.settle_ended_at(Instant::now() + steady, SystemTime::now() + wall, |_| false);
            assert_eq!(agents(&list).len(), left, "{steady:?} {wall:?}");
        }
    }

    /// What sixteen busy agents hold, and what one copy costs: `cargo test -p agora-node --lib -- --ignored --nocapture sixteen_busy`.
    #[test]
    #[ignore = "a measurement"]
    fn sixteen_busy_agents() {
        let size = Size {
            cols: 120,
            rows: 40,
        };
        let list = Arc::new(Terminals::default());
        let (mut slowest, mut emulators) = (Duration::ZERO, 0);
        for i in 0..ENDED_MAX {
            let live = inner(size, 3000, ended(0));
            emulators += live.lock().term.history_len();
            let output = hold(&list, &i.to_string(), 1, true, &live);
            let t = Instant::now();
            output.keep();
            slowest = slowest.max(t.elapsed());
        }
        let entries = list.ended.lock();
        let bytes: Vec<usize> = entries
            .iter()
            .map(|e| match &e.what {
                What::Kept(k) => k.bytes(),
                What::Live(_) => 0,
            })
            .collect();
        println!(
            "{} agents, {emulators} lines in all, {} bytes held ({} the largest), slowest copy {slowest:?}",
            bytes.len(),
            bytes.iter().sum::<usize>(),
            bytes.iter().max().unwrap()
        );
        assert_eq!(bytes.len(), ENDED_MAX);
        assert!(bytes.iter().sum::<usize>() <= ENDED_MAX_BYTES);
        drop(entries);
        let t = Instant::now();
        for _ in 0..1000 {
            list.settle_ended(|_| false);
        }
        println!("one look a tick: {:?}", t.elapsed() / 1000);
        let t = Instant::now();
        let (h, _, _) = list.subscribe_ended("3", 1000).unwrap();
        println!(
            "the newest 1000 lines of one: {} frames in {:?}",
            h.len(),
            t.elapsed()
        );
    }
}
