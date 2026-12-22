//! Reading keys from the input thread: plain keys, text keys, escapes, resizes, and waiting for a view.

use super::*;

thread_local! {
    /// t-13411: the connection to the hub that is read while a question waits for its key ([`wait_key`]). One per console, whose questions
    /// are asked on the thread that reads the keys; it holds nothing of a session that ended.
    static PULSE: std::cell::RefCell<Option<agora_tui::client::Pulse>> =
        const { std::cell::RefCell::new(None) };
}

/// From here on a question that waits for a key reads `session`'s connection meanwhile.
pub(super) fn read_between_keys(session: &Session) {
    PULSE.with(|p| *p.borrow_mut() = Some(session.pulse()));
}

/// The next byte the person types within `wait`. The hub is read between the keys, as `agora pair` does, so it does not take a person
/// who thinks about a question for gone.
pub(super) fn wait_key(
    rx: &mpsc::Receiver<u8>,
    wait: Duration,
) -> Result<u8, mpsc::RecvTimeoutError> {
    let start = Instant::now();
    loop {
        PULSE.with(|p| {
            if let Some(pulse) = p.borrow_mut().as_mut() {
                pulse.beat();
            }
        });
        let left = wait.saturating_sub(start.elapsed());
        match rx.recv_timeout(left.min(agora_tui::client::PULSE_EVERY)) {
            Err(mpsc::RecvTimeoutError::Timeout) if start.elapsed() < wait => {}
            got => return got,
        }
    }
}

/// One key of the folder picker, `ESC [ x` sequences read as the arrows they are; `None` when nothing came in `wait`.
pub(super) fn read_key(rx: &mpsc::Receiver<u8>, wait: Duration) -> Option<u8> {
    let k = wait_key(rx, wait).ok()?;
    if k != 0x1b {
        return Some(k);
    }
    escape_key(rx)
}

/// [`read_key`] for a typed line: an arrow (or any other `ESC [` sequence) is skipped, never read as the letter or key it stands for
/// in a list.
pub(super) fn read_text_key(rx: &mpsc::Receiver<u8>, wait: Duration) -> Option<u8> {
    let start = Instant::now();
    loop {
        let k = wait_key(rx, wait.saturating_sub(start.elapsed())).ok()?;
        if k != 0x1b {
            return Some(k);
        }
        if let Some(k) = escape_text_key(rx) {
            return Some(k);
        }
    }
}

/// The rest of a key that began with ESC, for a typed line: Esc alone (or with one more byte) is Esc; an `ESC [` sequence is no key.
pub(super) fn escape_text_key(rx: &mpsc::Receiver<u8>) -> Option<u8> {
    let next = || rx.recv_timeout(Duration::from_millis(15)).ok();
    match next() {
        None => return Some(0x1b),
        Some(b'[') => {}
        Some(b'O') => {
            let _ = next();
            return None;
        }
        Some(_) => return Some(0x1b),
    }
    for _ in 0..32 {
        match next() {
            Some(0x40..=0x7e) | None => return None,
            Some(_) => {}
        }
    }
    None
}

/// Like [`read_key`], but says when the keys are gone for good (the terminal closed): `Err`.
pub(super) fn read_key_or_gone(rx: &mpsc::Receiver<u8>, wait: Duration) -> Result<Option<u8>, ()> {
    match wait_key(rx, wait) {
        Ok(k) if k != 0x1b => Ok(Some(k)),
        Ok(_) => Ok(escape_key(rx)),
        Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(()),
    }
}

/// The rest of a key that began with ESC, read whole: `ESC [ … A/B/D/C` (with xterm modifiers too) as k / j / ⌫ / Enter, any other
/// `ESC [` sequence (Page Down, a click or the wheel, which the review and the files still receive) as no key, so it never reads as
/// Esc nor leaves its tail to be read as typed keys; ESC with anything else, or alone for 15 ms, as Esc.
pub(super) fn escape_key(rx: &mpsc::Receiver<u8>) -> Option<u8> {
    let next = || rx.recv_timeout(Duration::from_millis(15)).ok();
    match next() {
        None => return Some(0x1b),
        Some(b'[') => {}
        Some(b'O') => {
            return match next() {
                Some(b'A') => Some(b'k'),
                Some(b'B') => Some(b'j'),
                Some(b'D') => Some(0x7f),
                Some(b'C') => Some(b'\r'),
                Some(0x40..=0x7e) => None,
                Some(_) | None => Some(0x1b),
            };
        }
        Some(_) => return Some(0x1b),
    }
    // Parameters up to the final byte; one longer than `input`'s longest is not a key and is dropped.
    for _ in 0..32 {
        match next() {
            Some(b'A') => return Some(b'k'),
            Some(b'B') => return Some(b'j'),
            Some(b'D') => return Some(0x7f),
            Some(b'C') => return Some(b'\r'),
            Some(0x40..=0x7e) => return None,
            Some(_) => {}
            None => return Some(0x1b),
        }
    }
    None
}

/// A key within `wait` (`Some(Some(k))`), or the window resized meanwhile (`Some(None)`: draw again for the new size), or nothing:
/// no key in time, or the terminal is gone (`None`). For the screens a question draws itself (the folder picker, the reader).
pub(super) fn key_or_resize(rx: &mpsc::Receiver<u8>, wait: Duration) -> Option<Option<u8>> {
    let start = Instant::now();
    let area = window_area();
    while start.elapsed() < wait {
        match read_key_or_gone(rx, Duration::from_millis(50)) {
            Ok(Some(k)) => return Some(Some(k)),
            Err(()) => return None,
            Ok(None) if window_area() != area => return Some(None),
            Ok(None) => {}
        }
    }
    None
}

/// Why a full-screen view (the diff, the files) wakes: a key, or a reason to draw again.
pub(super) enum Wake {
    Key(u8),
    /// The window was resized, or something the view shows changed (a request arrived: see [`ViewWait::banner`]).
    Redraw,
    /// The terminal closed, the link to the hub went, or nothing happened for ten minutes: the view ends.
    Gone,
}

/// A full-screen view's wait, as event-driven as the console's (the TUI review): keys, a resized window, and the hub's events,
/// which keep being read meanwhile so the snapshot stays current and a new request is said in the view's footer.
pub(super) struct ViewWait {
    pub(super) area: Area,
    pub(super) idle_until: Instant,
    /// What the view says in its footer for something that wants the user meanwhile; empty when nothing does.
    pub(super) banner: String,
}

impl ViewWait {
    /// A request that already waits when the view opens is said from the start, not only one that arrives meanwhile.
    pub(super) fn new(say: &Say, ask: &mut Over<'_>) -> Self {
        // The view takes the screen over the console, as a question does (`Console::asked`): the rest of the console's batch was typed
        // before it was seen and must not act after it closes (a `y` among them would answer a request on a console not drawn again).
        ask.c.asked = true;
        let waiting = ask
            .c
            .snapshot
            .as_ref()
            .is_some_and(|s| !s.approvals.is_empty());
        Self {
            area: window_area(),
            idle_until: Instant::now() + Duration::from_secs(600),
            banner: if waiting {
                say.text(key!("tui-view-asked"), &[])
            } else {
                String::new()
            },
        }
    }

    pub(super) fn wait(&mut self, say: &Say, ask: &mut Over<'_>, session: &mut Session) -> Wake {
        loop {
            match read_key_or_gone(ask.rx, Duration::from_millis(50)) {
                Ok(Some(k)) => {
                    self.idle_until = Instant::now() + Duration::from_secs(600);
                    return Wake::Key(k);
                }
                Err(()) => return Wake::Gone,
                Ok(None) => {}
            }
            let now = window_area();
            if now != self.area {
                self.area = now;
                let _ = ask.c.window.resized();
                return Wake::Redraw;
            }
            match session.next(Duration::ZERO) {
                Update::Snapshot(s) => {
                    ask.c.give_lacking.settle(&s);
                    ask.c.snapshot = Some(*s);
                    ask.c.quotas = session.quotas().to_vec();
                }
                Update::Changed => ask.c.stale = true,
                Update::Closed => return Wake::Gone,
                Update::Quiet => {}
            }
            // t-13411: the console looks at what changed (alerts) when the view closes: `Alerts::look` compares with its last look.
            if let Some(s) = ask.c.snapshot.as_mut() {
                ask.c.stale |= session.apply_live(s).changed;
            }
            if session.take_asked() {
                self.banner = say.text(key!("tui-view-asked"), &[]);
                return Wake::Redraw;
            }
            // ADR-0090: an agent's config options changed (the picker's "does not ask" mark may have).
            if session.take_configs_changed() {
                return Wake::Redraw;
            }
            if Instant::now() >= self.idle_until {
                return Wake::Gone;
            }
        }
    }
}

pub(super) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}
